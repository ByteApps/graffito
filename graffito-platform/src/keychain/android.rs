//! Android SecretStore backend: the identity material is wrapped with a
//! per-account AES-GCM key that lives in the hardware-backed
//! AndroidKeyStore (never leaves the TEE/StrongBox); the ciphertext blob
//! (`iv || ct`) is written to the app's private internal storage. Reads
//! decrypt through the keystore key, so a stolen file is useless without
//! the device.
//!
//! All calls are JNI into the Android framework via the `jni` crate; the
//! JavaVM comes from `ndk_context`, populated by Slint's android-activity
//! backend at startup (Slint app) or by `graffito-ffi`'s `nativeInit`
//! (native app).
//!
//! `reveal_secret` and `load_secret_gated` now show the system
//! BiometricPrompt first (`user_presence_check`), matching Apple. BOOT STILL
//! DECRYPTS SILENTLY, deliberately — a launch path that waits on a human is
//! what killed iOS builds 42 and 44.
//!
//! This is the APP-LEVEL gate, option (a) of
//! `plans/PLAN-graffito-app-android-biometric.md`. The Keystore key is NOT
//! auth-bound (`setUserAuthenticationRequired`), because that permanently
//! invalidates it when the user removes their screen lock — destroying the
//! wrapped seed for anyone who never wrote the phrase down. So the honest
//! claim is "must satisfy the system prompt", not "the OS enforces it": code
//! already running in this process can skip it. Apple's unentitled builds give
//! exactly the same guarantee through their LAContext fallback.
//!
//! The doc above says the key is hardware-backed; note the code requests
//! neither `setIsStrongBoxBacked` nor verifies `KeyInfo.getSecurityLevel()`,
//! so TEE backing is what devices do in practice, not something asserted here.
//!
//! LOADS NEVER CREATE A KEY (step 0 of
//! `plans/PLAN-graffito-android-keystore-hardening.md`, finding B4). Only
//! `store_secret_protected` may generate one (`get_or_create_key`); every load
//! goes through the get-only `load_key`. "Key lost" must be POSITIVELY
//! established, because its message tells the user to restore and Welcome's
//! create/import then overwrites the blob: only `getKey` returning null
//! (KEY_NOT_FOUND; no `containsAlias` pre-check on loads, since that returns
//! false on ANY keystore error) or a `KeyPermanentlyInvalidatedException` in
//! the cause chain (detected by class) returns the `KEY_LOST` sentinel and
//! logs `cb: keystore key-lost account=<class>`. A bare
//! `UnrecoverableKeyException` (also every transient keystore error) stays a
//! generic failure. The blob is left as it is either way. The decision table
//! is `super::outcome`, which host tests cover; `classify_throwable` runs on
//! real Java throwables in the instrumented `KeystoreFaultClassifierTest`
//! (through the test-hooks-only JNI entry below).

use std::path::PathBuf;

use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::JNIEnv;

use super::outcome::{classify_load, is_key_lost, key_lost_log_line, KeystoreFault, LoadOutcome, KEY_LOST};

// KeyProperties.PURPOSE_ENCRYPT (1) | PURPOSE_DECRYPT (2)
const PURPOSE_ENCRYPT_DECRYPT: i32 = 3;
const ENCRYPT_MODE: i32 = 1;
const DECRYPT_MODE: i32 = 2;
const GCM_TAG_BITS: i32 = 128;

pub fn alias(account: &str) -> String {
    format!("graffito.{account}")
}

/// Where the wrapped blob lives — app-private internal storage, registered by
/// the host (`android::set_host`; the Slint app's `android_main` also seeds
/// `APP_DATA_DIR`, the fallback). A sanitized account keeps it to a
/// single path segment.
pub fn blob_path(account: &str) -> PathBuf {
    let safe: String =
        account.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let base = crate::android::data_dir()
        .or_else(|| std::env::var("APP_DATA_DIR").ok().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join(format!("kc-{safe}.bin"))
}

/// `.l()?` yields a `JObject`; reinterpret it as a byte array for
/// `convert_byte_array` (jbyteArray and jobject share the sys handle).
fn as_byte_array<'e>(obj: JObject<'e>) -> JByteArray<'e> {
    unsafe { JByteArray::from_raw(obj.into_raw()) }
}

fn jstr<'e>(env: &mut JNIEnv<'e>, s: &str) -> jni::errors::Result<JString<'e>> {
    env.new_string(s)
}

fn string_array1<'e>(env: &mut JNIEnv<'e>, s: &str) -> jni::errors::Result<JObject<'e>> {
    let val = jstr(env, s)?;
    Ok(env.new_object_array(1, "java/lang/String", &val)?.into())
}

/// KeyStore ks = KeyStore.getInstance("AndroidKeyStore"); ks.load(null, null);
fn load_keystore<'e>(env: &mut JNIEnv<'e>) -> jni::errors::Result<JObject<'e>> {
    let provider = jstr(env, "AndroidKeyStore")?;
    let ks = env
        .call_static_method(
            "java/security/KeyStore",
            "getInstance",
            "(Ljava/lang/String;)Ljava/security/KeyStore;",
            &[JValue::Object(&provider)],
        )?
        .l()?;
    env.call_method(
        &ks,
        "load",
        "(Ljava/io/InputStream;[C)V",
        &[JValue::Object(&JObject::null()), JValue::Object(&JObject::null())],
    )?;
    Ok(ks)
}

/// The existing SecretKey for `alias`, or `None` when `getKey` returns null,
/// which (per Keystore2, recalled, not verified against AOSP source) it does
/// only for KEY_NOT_FOUND; every other keystore error, transient ones
/// included, throws `UnrecoverableKeyException`. Deliberately NO
/// `containsAlias` pre-check: that returns false on ANY keystore error, so it
/// cannot establish absence. GET ONLY: it never generates. Exceptions
/// propagate as a pending Java exception.
fn get_key<'e>(
    env: &mut JNIEnv<'e>,
    ks: &JObject,
    alias_str: &str,
) -> jni::errors::Result<Option<JObject<'e>>> {
    let alias_j = jstr(env, alias_str)?;
    let key = env
        .call_method(
            ks,
            "getKey",
            "(Ljava/lang/String;[C)Ljava/security/Key;",
            &[JValue::Object(&alias_j), JValue::Object(&JObject::null())],
        )?
        .l()?;
    Ok(if key.is_null() { None } else { Some(key) })
}

fn contains_alias(env: &mut JNIEnv, ks: &JObject, alias_str: &str) -> jni::errors::Result<bool> {
    let alias_j = jstr(env, alias_str)?;
    env.call_method(ks, "containsAlias", "(Ljava/lang/String;)Z", &[JValue::Object(&alias_j)])?.z()
}

/// STORE PATH ONLY: the existing key for `alias`, or a fresh one generated
/// under it. Never call this from a load: a load that creates a key replaces
/// a lost one with a key that cannot open the blob (B4).
///
/// Generates ONLY when `containsAlias` is false, as before step 0. An entry
/// that exists but whose `getKey` is null is an error here, never a reason to
/// generate over a present alias.
fn get_or_create_key<'e>(
    env: &mut JNIEnv<'e>,
    ks: &JObject,
    alias_str: &str,
) -> jni::errors::Result<JObject<'e>> {
    if !contains_alias(env, ks, alias_str)? {
        return create_key(env, alias_str);
    }
    match get_key(env, ks, alias_str)? {
        Some(key) => Ok(key),
        None => Err(jni::errors::Error::NullPtr("getKey returned null for an existing alias")),
    }
}

/// The key a LOAD decrypts with: get-only. This one line is the step-0 fix;
/// the instrumented test's mutant is `get_or_create_key(env, ks, alias_str).map(Some)`.
fn load_key<'e>(
    env: &mut JNIEnv<'e>,
    ks: &JObject,
    alias_str: &str,
) -> jni::errors::Result<Option<JObject<'e>>> {
    get_key(env, ks, alias_str)
}

/// Generate a fresh AES-GCM key under `alias` inside the keystore. Key
/// parameters are unchanged by step 0.
fn create_key<'e>(env: &mut JNIEnv<'e>, alias_str: &str) -> jni::errors::Result<JObject<'e>> {
    // new KeyGenParameterSpec.Builder(alias, ENCRYPT|DECRYPT)
    //   .setBlockModes("GCM").setEncryptionPaddings("NoPadding").build()
    let alias_j = jstr(env, alias_str)?;
    let builder = env.new_object(
        "android/security/keystore/KeyGenParameterSpec$Builder",
        "(Ljava/lang/String;I)V",
        &[JValue::Object(&alias_j), JValue::Int(PURPOSE_ENCRYPT_DECRYPT)],
    )?;
    let ret = "([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;";
    let gcm = string_array1(env, "GCM")?;
    let builder = env.call_method(&builder, "setBlockModes", ret, &[JValue::Object(&gcm)])?.l()?;
    let nopad = string_array1(env, "NoPadding")?;
    let builder =
        env.call_method(&builder, "setEncryptionPaddings", ret, &[JValue::Object(&nopad)])?.l()?;
    let spec = env
        .call_method(
            &builder,
            "build",
            "()Landroid/security/keystore/KeyGenParameterSpec;",
            &[],
        )?
        .l()?;

    let aes = jstr(env, "AES")?;
    let provider = jstr(env, "AndroidKeyStore")?;
    let kg = env
        .call_static_method(
            "javax/crypto/KeyGenerator",
            "getInstance",
            "(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;",
            &[JValue::Object(&aes), JValue::Object(&provider)],
        )?
        .l()?;
    env.call_method(
        &kg,
        "init",
        "(Ljava/security/spec/AlgorithmParameterSpec;)V",
        &[JValue::Object(&spec)],
    )?;
    env.call_method(&kg, "generateKey", "()Ljavax/crypto/SecretKey;", &[])?.l()
}

fn encrypt(env: &mut JNIEnv, key: &JObject, plaintext: &[u8]) -> jni::errors::Result<Vec<u8>> {
    let transform = jstr(env, "AES/GCM/NoPadding")?;
    let cipher = env
        .call_static_method(
            "javax/crypto/Cipher",
            "getInstance",
            "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
            &[JValue::Object(&transform)],
        )?
        .l()?;
    env.call_method(
        &cipher,
        "init",
        "(ILjava/security/Key;)V",
        &[JValue::Int(ENCRYPT_MODE), JValue::Object(key)],
    )?;
    let pt = env.byte_array_from_slice(plaintext)?;
    let ct = env.call_method(&cipher, "doFinal", "([B)[B", &[JValue::Object(&pt)])?.l()?;
    let iv = env.call_method(&cipher, "getIV", "()[B", &[])?.l()?;
    let iv = env.convert_byte_array(as_byte_array(iv))?;
    let ct = env.convert_byte_array(as_byte_array(ct))?;
    // Blob = 1-byte IV length | IV | ciphertext+tag.
    let mut blob = Vec::with_capacity(1 + iv.len() + ct.len());
    blob.push(iv.len() as u8);
    blob.extend_from_slice(&iv);
    blob.extend_from_slice(&ct);
    Ok(blob)
}

/// `iv` and `ct` come from `app_core::secret_file::split_wrapped_blob`,
/// which rejects a damaged blob up front (no out-of-range slice panics).
fn decrypt(env: &mut JNIEnv, key: &JObject, iv: &[u8], ct: &[u8]) -> jni::errors::Result<Vec<u8>> {
    let iv_arr = env.byte_array_from_slice(iv)?;
    let gcmp = env.new_object(
        "javax/crypto/spec/GCMParameterSpec",
        "(I[B)V",
        &[JValue::Int(GCM_TAG_BITS), JValue::Object(&iv_arr)],
    )?;
    let transform = jstr(env, "AES/GCM/NoPadding")?;
    let cipher = env
        .call_static_method(
            "javax/crypto/Cipher",
            "getInstance",
            "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
            &[JValue::Object(&transform)],
        )?
        .l()?;
    env.call_method(
        &cipher,
        "init",
        "(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V",
        &[JValue::Int(DECRYPT_MODE), JValue::Object(key), JValue::Object(&gcmp)],
    )?;
    let ct_arr = env.byte_array_from_slice(ct)?;
    let pt = env.call_method(&cipher, "doFinal", "([B)[B", &[JValue::Object(&ct_arr)])?.l()?;
    env.convert_byte_array(as_byte_array(pt))
}

/// Attach the current thread to the JavaVM, run `f`, and surface any
/// pending Java exception as the error string.
fn with_env<T>(f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<T>) -> Result<T, String> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|e| format!("JavaVM: {e}"))?;
    let mut env = vm.attach_current_thread().map_err(|e| format!("attach: {e}"))?;
    match f(&mut env) {
        Ok(v) => Ok(v),
        Err(e) => Err(format!("{e} :: {}", describe_exception(&mut env))),
    }
}

/// [`with_env`], but a failure also reports WHICH Java exception it was, by
/// class: the throwable is captured with `ExceptionOccurred` before the
/// exception is cleared, and only then tested with `IsInstanceOf` (JNI does
/// not allow FindClass / IsInstanceOf while an exception is pending; CheckJNI
/// aborts the process on it). Nothing here reads the message text.
fn with_env_fault<T>(
    f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<T>,
) -> Result<T, (KeystoreFault, String)> {
    let ctx = ndk_context::android_context();
    let vm = unsafe { jni::JavaVM::from_raw(ctx.vm().cast()) }
        .map_err(|e| (KeystoreFault::Other, format!("JavaVM: {e}")))?;
    let mut env = vm.attach_current_thread().map_err(|e| (KeystoreFault::Other, format!("attach: {e}")))?;
    match f(&mut env) {
        Ok(v) => Ok(v),
        Err(e) => {
            let (fault, desc) = take_exception(&mut env);
            Err((fault, format!("{e} :: {desc}")))
        }
    }
}

const KPIE_CLASS: &str = "android/security/keystore/KeyPermanentlyInvalidatedException";
const UNRECOVERABLE_CLASS: &str = "java/security/UnrecoverableKeyException";
/// How far down the `getCause()` chain to look for the two classes (a
/// provider can wrap them).
const CAUSE_DEPTH: usize = 4;

/// Capture, clear and classify the pending exception (if any).
fn take_exception(env: &mut JNIEnv) -> (KeystoreFault, String) {
    if !env.exception_check().unwrap_or(false) {
        return (KeystoreFault::Other, "no pending exception".into());
    }
    let t = env.exception_occurred().ok();
    let _ = env.exception_clear();
    let Some(t) = t else { return (KeystoreFault::Other, "java exception".into()) };
    let t: JObject = t.into();
    let fault = classify_throwable(env, &t);
    let desc = throwable_string(env, &t);
    (fault, desc)
}

/// `true` when `obj` is an instance of `class`; any JNI failure (the class
/// missing on this API level, ...) counts as `false` and is cleared.
fn instance_of(env: &mut JNIEnv, obj: &JObject, class: &str) -> bool {
    match env.is_instance_of(obj, class) {
        Ok(b) => b,
        Err(_) => {
            let _ = env.exception_clear();
            false
        }
    }
}

/// The whole cause chain (up to [`CAUSE_DEPTH`]) is searched for
/// `KeyPermanentlyInvalidatedException` FIRST: an `UnrecoverableKeyException`
/// that wraps one is an invalidated key, a bare one is only `Unrecoverable`
/// (which the table treats as a generic failure).
fn classify_throwable(env: &mut JNIEnv, t: &JObject) -> KeystoreFault {
    let mut cur: Option<JObject> = None;
    let mut unrecoverable = false;
    for depth in 0..CAUSE_DEPTH {
        let obj: &JObject = if depth == 0 { t } else { match cur.as_ref() { Some(c) => c, None => break } };
        if obj.is_null() {
            break;
        }
        if instance_of(env, obj, KPIE_CLASS) {
            return KeystoreFault::PermanentlyInvalidated;
        }
        if instance_of(env, obj, UNRECOVERABLE_CLASS) {
            unrecoverable = true;
        }
        let next = match env.call_method(obj, "getCause", "()Ljava/lang/Throwable;", &[]).and_then(|v| v.l()) {
            Ok(n) => n,
            Err(_) => {
                let _ = env.exception_clear();
                break;
            }
        };
        cur = Some(next);
    }
    if unrecoverable { KeystoreFault::Unrecoverable } else { KeystoreFault::Other }
}

/// Test hooks only: run [`classify_throwable`] on a real Java throwable and
/// name the load outcome it leads to (`classify_load(true, true, fault)`):
/// `"key-lost:invalidated"`, `"failed"` or `"decrypted"`. Called only from
/// graffito-ffi's test-hooks JNI entry; compiled out of every other build.
#[cfg(feature = "ui-test-hooks")]
pub fn test_classify_throwable(env: &mut JNIEnv, t: &JObject) -> String {
    match classify_load(true, true, classify_throwable(env, t)) {
        LoadOutcome::KeyLost(r) => format!("key-lost:{}", r.as_str()),
        LoadOutcome::Failed => "failed".into(),
        LoadOutcome::Decrypted => "decrypted".into(),
        LoadOutcome::NotFound => "not-found".into(),
    }
}

fn throwable_string(env: &mut JNIEnv, t: &JObject) -> String {
    if let Ok(msg) = env.call_method(t, "toString", "()Ljava/lang/String;", &[]) {
        if let Ok(obj) = msg.l() {
            if let Ok(s) = env.get_string(&JString::from(obj)) {
                return s.to_string_lossy().into_owned();
            }
        }
    }
    let _ = env.exception_clear();
    "java exception".into()
}

fn describe_exception(env: &mut JNIEnv) -> String {
    if env.exception_check().unwrap_or(false) {
        let t = env.exception_occurred().ok();
        let _ = env.exception_clear();
        if let Some(t) = t {
            if let Ok(msg) = env.call_method(&t, "toString", "()Ljava/lang/String;", &[]) {
                if let Ok(obj) = msg.l() {
                    if let Ok(s) = env.get_string(&JString::from(obj)) {
                        return s.to_string_lossy().into_owned();
                    }
                }
            }
        }
        "java exception".into()
    } else {
        "no pending exception".into()
    }
}

// ---- public SecretStore surface (mirrors keychain/apple.rs) ----

pub fn store_secret_protected(account: &str, secret: &str, _synced: bool) -> Result<(), String> {
    crate::trace::call();
    let alias_str = alias(account);
    let blob = with_env(|env| {
        let ks = load_keystore(env)?;
        let key = get_or_create_key(env, &ks, &alias_str)?;
        encrypt(env, &key, secret.as_bytes())
    })?;
    let path = blob_path(account);
    // Never overwrite the only copy in place: a cut-off write would leave
    // a truncated blob and lose the wrapped seed.
    app_core::secret_file::write_atomic(&path, &blob).map_err(|e| format!("write blob: {e}"))?;
    log_len("store", secret.len());
    Ok(())
}

/// Android Keystore keys are device-bound — never iCloud/Drive synced.
pub fn is_synced(_account: &str) -> bool {
    crate::trace::call();
    false
}

/// No iCloud on Android — the "Back up to iCloud" affordance is Apple-only.
pub fn icloud_available() -> bool {
    crate::trace::call();
    false
}

pub fn load_secret_protected(account: &str, _prompt: &str) -> Result<Option<String>, String> {
    crate::trace::call();
    let path = blob_path(account);
    // No blob: "not found", exactly as before step 0, with no Keystore call
    // (the table's first row, `classify_load(false, ..) == NotFound`).
    let blob = match std::fs::read(&path) {
        Ok(b) => b,
        Err(_) => return Ok(None),
    };
    let (iv, ct) = app_core::secret_file::split_wrapped_blob(&blob)?;
    let alias_str = alias(account);
    // Get-only (step 0): a load NEVER creates a key, and it never deletes or
    // rewrites the blob. `Ok(None)` = the lookup found no key.
    let res = with_env_fault(|env| {
        let ks = load_keystore(env)?;
        match load_key(env, &ks, &alias_str)? {
            Some(key) => decrypt(env, &key, iv, ct).map(Some),
            None => Ok(None),
        }
    });
    let (alias_present, fault, pt, err) = match res {
        Ok(Some(pt)) => (true, KeystoreFault::None, Some(pt), None),
        Ok(None) => (false, KeystoreFault::None, None, None),
        Err((fault, msg)) => (true, fault, None, Some(msg)),
    };
    let pt = match classify_load(true, alias_present, fault) {
        LoadOutcome::KeyLost(reason) => {
            eprintln!("{}", key_lost_log_line(account, reason));
            return Err(KEY_LOST.to_string());
        }
        LoadOutcome::Failed => return Err(err.unwrap_or_else(|| "keystore failure".into())),
        LoadOutcome::NotFound => return Ok(None), // unreachable: the blob was read above
        LoadOutcome::Decrypted => match pt {
            Some(pt) => pt,
            None => return Err(err.unwrap_or_else(|| "keystore failure".into())),
        },
    };
    let s = String::from_utf8(pt).map_err(|_| "decrypted bytes not utf-8".to_string())?;
    log_len("load", s.len());
    Ok(Some(s))
}

// --- User-presence gate (app-level, plans/PLAN-graffito-app-android-biometric.md
// option (a)) ------------------------------------------------------------
//
// The dex is EMBEDDED rather than shipped as an asset: `InMemoryDexClassLoader`
// takes a direct ByteBuffer, so there is no AssetManager plumbing and no
// packaging step to forget. Regenerate with `scripts/gen-biometric-dex.sh`
// after editing android/biometric/*.java — it is a committed build artifact,
// like the generated icons.
const BIOMETRIC_DEX: &[u8] = include_bytes!("../../../assets/android/biometric.dex");

/// How long to leave the prompt up before treating silence as refusal. Long
/// enough for a real person to notice and react, short enough that a wedged
/// prompt cannot hang the reveal forever.
const BIOMETRIC_TIMEOUT_MS: i64 = 60_000;

/// `Build.VERSION.SDK_INT`. `BiometricPrompt` is API 28 while this app's
/// min_sdk is 26, so the two-version gap has to be checked at runtime.
fn sdk_int(env: &mut JNIEnv) -> jni::errors::Result<i32> {
    env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()
}

/// Show the system biometric prompt and block until it resolves.
///
/// This is option (a) from the plan: an APP-LEVEL gate over the existing
/// Keystore key. It does NOT make the key itself auth-bound
/// (`setUserAuthenticationRequired`), because that permanently invalidates the
/// key if the user removes their screen lock — losing the wrapped seed for
/// anyone who never wrote the phrase down. So the honest claim is: this raises
/// the bar from "no authentication at all" to "must satisfy the system prompt",
/// and an attacker already executing code in this process can bypass it. That
/// is the same guarantee iOS gives on an unentitled build via its LAContext
/// fallback.
///
/// **Call this from a WORKER thread, never from the slint/android_main
/// thread.** That thread is not the Java main thread, but it IS the thread
/// that drains the NativeActivity input queue, and Android's input watchdog
/// raises "isn't responding" when a touch sits unconsumed for 5 s — which is
/// exactly what happened the first time a finger touched the screen while
/// this was parked in `await` (Sal's Pixel, 2026-09-05; ANR trace:
/// android_main → CountDownLatch.await ← BiometricBridge.await). Every caller
/// (`reveal_secret`, `load_secret_gated`) now runs on `std::thread::spawn`
/// and posts its result back to the UI thread.
/// Load one class out of the embedded dex (`assets/android/biometric.dex`,
/// every `.java` under android/biometric/) with the activity's own class
/// loader as parent so framework classes resolve.
fn load_dex_class<'l>(env: &mut JNIEnv<'l>, activity: &JObject, name: &str) -> jni::errors::Result<JObject<'l>> {
    let act_class = env.call_method(activity, "getClass", "()Ljava/lang/Class;", &[])?.l()?;
    let parent = env
        .call_method(&act_class, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let buf = unsafe {
        env.new_direct_byte_buffer(BIOMETRIC_DEX.as_ptr() as *mut u8, BIOMETRIC_DEX.len())?
    };
    let loader = env.new_object(
        "dalvik/system/InMemoryDexClassLoader",
        "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
        &[JValue::Object(&buf), JValue::Object(&parent)],
    )?;
    let name = jstr(env, name)?;
    env.call_method(
        &loader,
        "loadClass",
        "(Ljava/lang/String;)Ljava/lang/Class;",
        &[JValue::Object(&name)],
    )?
    .l()
}

/// FLAG_SECURE on/off for the activity window (see WindowSecure.java): the
/// window is excluded from screenshots, screen recording and the recents
/// thumbnail while a secret is on screen. Posted to the UI thread; returns
/// as soon as it is queued.
pub fn set_window_secure(secure: bool) -> Result<(), String> {
    with_env(|env| {
        let activity_ptr = crate::android::activity_ptr().ok_or_else(|| {
            jni::errors::Error::JniCall(jni::errors::JniError::Other(-1))
        })?;
        let activity = unsafe { JObject::from_raw(activity_ptr.cast()) };
        let class = load_dex_class(env, &activity, "xyz.foundation.graffito.WindowSecure")?;
        let runnable = env.new_object(
            &JClass::from(class),
            "(Landroid/app/Activity;Z)V",
            &[JValue::Object(&activity), JValue::Bool(u8::from(secure))],
        )?;
        env.call_method(
            &activity,
            "runOnUiThread",
            "(Ljava/lang/Runnable;)V",
            &[JValue::Object(&runnable)],
        )?;
        Ok(())
    })
}

/// Replaces the Activity-based [`user_presence_check`] when set: `Ok(())`
/// means the user was verified, `Err(msg)` is shown/logged as the refusal.
pub use crate::presence::UserPresenceHook;

static PRESENCE_HOOK: crate::presence::PresenceSlot = crate::presence::PresenceSlot::new();

/// Install the user-presence hook; keep the returned token and pass it to
/// [`clear_user_presence_hook`], which clears only a hook that is still this
/// one. The native-UI bridge has no `NativeActivity` for the JNI path below,
/// so it installs a hook that asks the Kotlin side
/// (`PlatformHost::authenticate`). Unset in the Slint app, which keeps the
/// Activity path exactly as it was.
pub fn install_user_presence_hook(hook: UserPresenceHook) -> UserPresenceHook {
    PRESENCE_HOOK.install(hook)
}

/// Clear the hook if `token` still owns the slot.
pub fn clear_user_presence_hook(token: &UserPresenceHook) -> bool {
    PRESENCE_HOOK.clear_if_owner(token)
}

fn user_presence_check(reason: &str) -> Result<(), String> {
    if let Some(hook) = PRESENCE_HOOK.get() {
        return hook(reason);
    }
    user_presence_check_activity(reason)
}

fn user_presence_check_activity(reason: &str) -> Result<(), String> {
    let title = "Reveal secret";
    let negative = "Cancel";
    let outcome = with_env(|env| {
        if sdk_int(env)? < 28 {
            // Nothing to fall back to that is worth the risk: a
            // KeyguardManager confirm-credential Intent needs an activity
            // result, which NativeActivity does not forward to native code.
            // Report it and let the caller decide, rather than silently
            // pretending the user was verified.
            return Ok(-1i32);
        }
        // MUST be the Activity, not ndk_context's context — that one is the
        // APPLICATION, which has no runOnUiThread and no window for the prompt
        // to attach to. Verified the hard way on the emulator:
        // `NoSuchMethodError: no non-static method
        // "Landroid/app/Application;.runOnUiThread"`. `activity_as_ptr` is the
        // ANativeActivity's own Java object, stashed by android_main.
        let activity_ptr = crate::android::activity_ptr().ok_or_else(|| {
            jni::errors::Error::JniCall(jni::errors::JniError::Other(-1))
        })?;
        let activity = unsafe { JObject::from_raw(activity_ptr.cast()) };

        let class = load_dex_class(env, &activity, "xyz.foundation.graffito.BiometricBridge")?;

        let t = jstr(env, title)?;
        let s = jstr(env, reason)?;
        let n = jstr(env, negative)?;
        let bridge = env.new_object(
            &JClass::from(class),
            "(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(&activity),
                JValue::Object(&t),
                JValue::Object(&s),
                JValue::Object(&n),
            ],
        )?;

        // The prompt must be built and shown on the UI thread.
        env.call_method(
            &activity,
            "runOnUiThread",
            "(Ljava/lang/Runnable;)V",
            &[JValue::Object(&bridge)],
        )?;

        env.call_method(&bridge, "await", "(J)I", &[JValue::Long(BIOMETRIC_TIMEOUT_MS)])?.i()
    })?;

    match outcome {
        1 => {
            eprintln!("cb: keychain user-presence ok");
            Ok(())
        }
        -1 => {
            eprintln!("cb: keychain user-presence unavailable=api<28");
            Err("biometric prompt needs Android 9 or newer".into())
        }
        other => {
            eprintln!("cb: keychain user-presence denied result={other}");
            Err("not authenticated".into())
        }
    }
}

/// Reveal path — gated on the system biometric prompt, like Apple's.
///
/// The gate runs BEFORE the decrypt and a refusal propagates, so a cancelled
/// or failed prompt returns Err and the caller never sees the secret. That
/// ordering is the whole feature: checking afterwards would decrypt the seed
/// into memory first and only then ask.
pub fn reveal_secret(account: &str, prompt: &str) -> Result<Option<String>, String> {
    crate::trace::call();
    user_presence_check(prompt)?;
    load_secret_protected(account, prompt)
}

/// Apple's counterpart gates a SYNCED (ACL-less) item behind LAContext before
/// a user-initiated restore; Android has no synced shape (`is_synced` is always
/// false), but the restore tap hands over the same seed, so it takes the same
/// prompt.
///
/// TAP PATHS ONLY, exactly as on Apple: never call this from boot. It blocks
/// waiting for a human, and a launch path that blocks on a prompt is what
/// killed iOS builds 42 and 44.
pub fn load_secret_gated(account: &str, prompt: &str) -> Result<Option<String>, String> {
    crate::trace::call();
    user_presence_check(prompt)?;
    load_secret_protected(account, prompt)
}

pub fn delete_secret(account: &str) -> Result<(), String> {
    crate::trace::call();
    let _ = std::fs::remove_file(blob_path(account));
    let alias_str = alias(account);
    let _ = with_env(|env| {
        let ks = load_keystore(env)?;
        let alias_j = jstr(env, &alias_str)?;
        env.call_method(&ks, "deleteEntry", "(Ljava/lang/String;)V", &[JValue::Object(&alias_j)])?;
        Ok(())
    });
    Ok(())
}

fn log_len(op: &str, n: usize) {
    // Matches the no-secrets-in-logs contract: length only.
    eprintln!("cb: keychain {op} bytes={n}");
}

/// Is there a saved identity to restore, without unlocking it? The wrapped
/// blob's presence is the whole answer here — no Keystore round-trip, so no
/// biometric prompt. Mirrors the Apple probe the launch path uses.
pub fn identity_exists(account: &str) -> bool {
    crate::trace::call();
    blob_path(account).exists()
}

/// Android has no equivalent downgrade (audit M2): the blob is wrapped by a
/// hardware-backed AndroidKeyStore key with no software fallback path — if
/// the Keystore is unavailable the store fails outright rather than quietly
/// writing something weaker. Always false.
pub fn protection_degraded() -> bool {
    false
}

// --spike entry points don't run on Android (no CLI), but the shared
// dispatch in run() references them, so they must exist.
pub fn spike() -> Result<(), String> {
    Err("keychain spike is desktop-only".into())
}
pub fn spike_auth() -> Result<(), String> {
    Err("keychain spike is desktop-only".into())
}

// ---- Bitcoin Core RPC credentials (plans/PLAN-graffito-app-core-rpc.md
// §2.4/U6) — mirrors keychain/apple.rs's RPC-credentials section. ----
//
// These are network credentials, not key material, so they get NO
// biometric gate here either — but on Android there is nothing to
// deliberately weaken: `store_secret_protected` above already has no
// UserPresence/BiometricPrompt gate (deferred to the Kotlin layer, per the
// module doc) and is already device-bound (AndroidKeyStore keys never
// leave the TEE/StrongBox, and `is_synced` is always false — no Google
// backup path this needs to opt out of). Reusing it under a DISTINCT
// account namespace (`rpc-creds-<network>`, never `identity-key`) gives
// the same posture the Apple side hand-builds, for free.

fn rpc_account(network: &str) -> String {
    format!("rpc-creds-{network}")
}

fn encode_rpc_creds(user: &str, pass: &str) -> String {
    format!("{user}\n{pass}")
}

fn decode_rpc_creds(blob: &str) -> Option<(String, String)> {
    blob.split_once('\n').map(|(u, p)| (u.to_string(), p.to_string()))
}

pub fn store_rpc_creds(network: &str, user: &str, pass: &str) -> Result<(), String> {
    crate::trace::call();
    store_secret_protected(&rpc_account(network), &encode_rpc_creds(user, pass), false)
}

pub fn load_rpc_creds(network: &str) -> Result<Option<(String, String)>, String> {
    crate::trace::call();
    // A lost key behaves like "no stored credentials" (the load already
    // logged `cb: keystore key-lost account=rpc`): the user retypes them and
    // the next store creates a new key. These are network credentials, not
    // key material, so there is nothing to recover.
    match load_secret_protected(&rpc_account(network), "") {
        Err(e) if is_key_lost(&e) => Ok(None),
        r => Ok(r?.and_then(|v| decode_rpc_creds(&v))),
    }
}

pub fn delete_rpc_creds(network: &str) -> Result<(), String> {
    crate::trace::call();
    delete_secret(&rpc_account(network))
}
