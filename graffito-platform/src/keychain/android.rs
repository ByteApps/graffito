//! Android SecretStore backend: the identity material is wrapped with a
//! per-account AES-GCM key that lives in the AndroidKeyStore (never handed to
//! the app; where it is kept is below); the ciphertext blob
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
//! BiometricPrompt first (`user_presence_check`), matching Apple. What needs no
//! answer comes before the prompt: no blob, or a lost key (`look_for_key`).
//! The boot unlock takes `load_secret_gated` too while "Ask to unlock" is on
//! (the native app); with it off, and in the Slint app, boot decrypts silently
//! (`load_secret_protected`). Either way on a worker, after the first frame: a
//! launch that blocks on a human is what killed iOS builds 42 and 44.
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
//! WHERE THE KEY LIVES (steps 1 and 2 of
//! `plans/PLAN-graffito-android-keystore-hardening.md`; decisions in
//! `super::level`). A NEW key is asked for in StrongBox (API 28+) and made in
//! the TEE when that fails or the new key fails its probe. An existing key is
//! never moved while a blob is saved; with none it protects nothing, so it is
//! probed like a new one. INVARIANT: a StrongBox key can sit next to a blob
//! only after it passed a probe or sealed that blob; so when a blob's key is
//! gone, the next one is made in the TEE only. After each successful store or load the level the OS reports
//! for the key just used (`KeyInfo.getSecurityLevel()`, API 31+) is logged, and `software` for the
//! seed drives `protection_degraded`. The level is self-reported by the OS,
//! and one that cannot be read is `unknown`, never an error. It is read only
//! where a key is already in hand, so the boot probe makes no Keystore call.
//!
//! THE KEY NEEDS THE PHONE UNLOCKED (step 3 of the same plan). A NEW key for
//! the seed or the saved quantum key is asked for with
//! `setUnlockedDeviceRequired(true)` on API 36 and later, and made without it
//! when that fails; `super::level::unlocked_only` decides and has the tables.
//! While the phone is locked Android then refuses to use the key, for sealing
//! as for opening: that is `KEY_LOCKED`, "try again after unlocking", never
//! `KEY_LOST`, and no reason to make, replace or delete a key; only one that this
//! very store made, and that has sealed nothing, goes again
//! (`delete_unused_key`). It covers the
//! key in the Keystore, not a seed already decrypted into this process. Seen on
//! emulators only, not on real secure hardware.
//!
//! LOADS NEVER CREATE A KEY (step 0 of
//! `plans/PLAN-graffito-android-keystore-hardening.md`, finding B4). Only
//! `store_secret_protected` may generate one (`key_for_store`); every load
//! goes through the get-only `load_key`. "Key lost" must be POSITIVELY
//! established, because its message tells the user to restore and Welcome's
//! create/import then overwrites the blob: only `getKey` returning null
//! (KEY_NOT_FOUND; never `containsAlias`, on loads or stores, since that
//! returns false on ANY keystore error) or a `KeyPermanentlyInvalidatedException` in
//! the cause chain (detected by class) returns the `KEY_LOST` sentinel and
//! logs `cb: keystore key-lost account=<class>`. A bare
//! `UnrecoverableKeyException` (also every transient keystore error) stays a
//! generic failure. The blob is left as it is either way. The decision table
//! is `super::outcome`, which host tests cover; `classify_throwable` runs on
//! real Java throwables in the instrumented `KeystoreFaultClassifierTest`
//! (through the test-hooks-only JNI entry below).

use std::path::PathBuf;
use std::time::Instant;

use jni::objects::{IntoAuto as _, JByteArray, JClass, JObject, JString, JThrowable, JValue, JValueOwned};
use jni::signature::MethodSignature;
use jni::strings::JNIStr;
use jni::{jni_sig, jni_str, Env};
use zeroize::Zeroizing;

use super::level::{
    after_probe, blob_dir, blob_saved, create_failed_log_line, create_log_line, level_log_line, plan_key, probe_again,
    tee_fallback, unlocked_only, GenerateFault, KeyPlan, SecurityLevel, SeedLevel, StoreLock, StrongBoxResult, PROBE_TEXT,
    REFUSED_PAUSE,
};
use super::outcome::{
    classify_load, delete_key_then_file, is_key_lost, key_has_to_go, key_locked_log_line, key_lost_log_line,
    load_behind_prompt, KeystoreFault, LoadOutcome, KEY_LOCKED, KEY_LOST,
};
use super::proof::{Proofs, SavedItem};

// KeyProperties.PURPOSE_ENCRYPT (1) | PURPOSE_DECRYPT (2)
const PURPOSE_ENCRYPT_DECRYPT: i32 = 3;
const ENCRYPT_MODE: i32 = 1;
const DECRYPT_MODE: i32 = 2;
const GCM_TAG_BITS: i32 = 128;
/// `KeyGenParameterSpec.Builder.setIsStrongBoxBacked`.
const API_STRONGBOX: i32 = 28;
/// `android.security.KeyStoreException.ERROR_USER_AUTHENTICATION_REQUIRED`.
const NUMERIC_USER_AUTHENTICATION_REQUIRED: i32 = 2;
/// `KeyInfo.getSecurityLevel`.
const API_SECURITY_LEVEL: i32 = 31;

/// The seed key's level, as last reported in this process.
static SEED_LEVEL: SeedLevel = SeedLevel::new();

/// Held for the whole of a store (lookup, key, probe, encrypt, blob write)
/// and of a delete, so that no thread replaces the key another is sealing
/// with. Taken in [`store_secret_protected`] and [`delete_secret`] only, and
/// neither calls the other. Loads, the boot probe and the presence prompt
/// never take it.
static STORE_LOCK: StoreLock = StoreLock::new();

/// What each saved item was last seen to hold, for [`saved_item_is`].
static PROOFS: Proofs = Proofs::new();

pub fn alias(account: &str) -> String {
    format!("graffito.{account}")
}

/// Where the wrapped blob lives — app-private internal storage, registered by
/// the host (`android::set_host`; the Slint app's `android_main` also seeds
/// `APP_DATA_DIR`, the fallback). A sanitized account keeps it to a
/// single path segment.
///
/// For loads and [`identity_exists`]. With no data directory it names a file
/// that is not there; a store, a delete and [`item_present`], which checks one,
/// go through [`store_path`], which fails instead.
pub fn blob_path(account: &str) -> PathBuf {
    crate::android::data_dir().or_else(env_data_dir).unwrap_or_else(|| PathBuf::from(".")).join(blob_name(account))
}

/// [`blob_path`] for a store, a delete or its check: an error when there is no data
/// directory, to be returned before the Keystore is touched.
fn store_path(account: &str) -> Result<PathBuf, String> {
    Ok(blob_dir(crate::android::data_dir(), env_data_dir())?.join(blob_name(account)))
}

fn env_data_dir() -> Option<PathBuf> {
    std::env::var("APP_DATA_DIR").ok().map(PathBuf::from)
}

fn blob_name(account: &str) -> String {
    let safe: String =
        account.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    format!("kc-{safe}.bin")
}

/// `.l()?` yields a `JObject`; reinterpret it as a byte array for
/// `convert_byte_array` (jbyteArray and jobject share the sys handle). Only for
/// the result of a method whose signature says `[B`. Unlike `cast_local` it
/// cannot fail, so nothing comes between a `doFinal` and the wipe of its result.
pub(super) fn as_byte_array<'e>(env: &Env<'e>, obj: JObject<'e>) -> JByteArray<'e> {
    unsafe { JByteArray::from_raw(env, obj.into_raw()) }
}

/// `call_static_method` on a framework class found with JNI's own `FindClass`.
/// (Given the name, the jni crate would ask the thread's context class loader first.)
fn call_static<'e, 's, 'a>(
    env: &mut Env<'e>,
    class: &JNIStr,
    name: &JNIStr,
    sig: impl AsRef<MethodSignature<'s, 'a>>,
    args: &[JValue],
) -> jni::errors::Result<JValueOwned<'e>> {
    let class = env.find_class(class)?.auto();
    env.call_static_method(&class, name, sig, args)
}

/// `new_object` on a framework class, found as in [`call_static`].
fn new_of<'e, 's, 'a>(
    env: &mut Env<'e>,
    class: &JNIStr,
    sig: impl AsRef<MethodSignature<'s, 'a>>,
    args: &[JValue],
) -> jni::errors::Result<JObject<'e>> {
    let class = env.find_class(class)?.auto();
    env.new_object(&class, sig, args)
}

fn jstr<'e>(env: &mut Env<'e>, s: &str) -> jni::errors::Result<JString<'e>> {
    env.new_string(s)
}

fn string_array1<'e>(env: &mut Env<'e>, s: &str) -> jni::errors::Result<JObject<'e>> {
    let val = jstr(env, s)?;
    let class = env.find_class(jni_str!("java/lang/String"))?.auto();
    Ok(env.new_object_array(1, &class, &val)?.into())
}

/// KeyStore ks = KeyStore.getInstance("AndroidKeyStore"); ks.load(null, null);
fn load_keystore<'e>(env: &mut Env<'e>) -> jni::errors::Result<JObject<'e>> {
    let provider = jstr(env, "AndroidKeyStore")?;
    let ks = call_static(
        env,
        jni_str!("java/security/KeyStore"),
        jni_str!("getInstance"),
        jni_sig!("(Ljava/lang/String;)Ljava/security/KeyStore;"),
        &[JValue::Object(&provider)],
    )?
    .l()?;
    env.call_method(
        &ks,
        jni_str!("load"),
        jni_sig!("(Ljava/io/InputStream;[C)V"),
        &[JValue::Object(&JObject::null()), JValue::Object(&JObject::null())],
    )?;
    Ok(ks)
}

/// The existing SecretKey for `alias`, or `None` when `getKey` returns null.
/// On Android 12 and later (Keystore2) it does so only for KEY_NOT_FOUND;
/// every other keystore error, transient ones included, throws
/// `UnrecoverableKeyException`. On API 30 and older `getKey` first asks a
/// yes/no `contains`, so an error can read as absent there; only the Slint
/// app runs on those versions (the native app is API 34+). Deliberately NO
/// `containsAlias` pre-check: that returns false on ANY keystore error, so it
/// cannot establish absence. GET ONLY: it never generates. Exceptions
/// propagate as a pending Java exception.
fn get_key<'e>(
    env: &mut Env<'e>,
    ks: &JObject,
    alias_str: &str,
) -> jni::errors::Result<Option<JObject<'e>>> {
    #[cfg(feature = "ui-test-hooks")]
    test_fault::fail_lookup(env, alias_str)?;
    let alias_j = jstr(env, alias_str)?;
    let key = env
        .call_method(
            ks,
            jni_str!("getKey"),
            jni_sig!("(Ljava/lang/String;[C)Ljava/security/Key;"),
            &[JValue::Object(&alias_j), JValue::Object(&JObject::null())],
        )?
        .l()?;
    Ok(if key.is_null() { None } else { Some(key) })
}

/// STORE PATH ONLY, with [`STORE_LOCK`] held: the key to seal with
/// (`super::level::plan_key` has the table). Never call this from a load: a
/// load that creates a key replaces a lost one with a key that cannot open
/// the blob (B4).
///
/// `generateKey` REPLACES whatever is under the alias, so it runs only when
/// [`get_key`] says there is no key there, or when there is no blob, so that
/// the key protects nothing. On Android 12 and later any keystore error on
/// the lookup throws and fails the store, with alias and blob as they were.
/// On API 30 and older, where only the Slint app runs, an error can read as
/// absent (see [`get_key`]), as it could before. Never decide this with
/// `containsAlias`: a transient error reads as "absent" there, and the live
/// key that opens the saved blob would be replaced.
fn key_for_store<'e>(
    env: &mut Env<'e>,
    ks: &JObject,
    account: &str,
    blob_saved: bool,
    made: &mut bool,
) -> jni::errors::Result<JObject<'e>> {
    let alias_str = &alias(account);
    let existing = get_key(env, ks, alias_str)?;
    let absent = existing.is_none();
    let plan = match plan_key(blob_saved, existing) {
        KeyPlan::Use(key) => return Ok(key),
        KeyPlan::ProbeFirst(key) => {
            let result = match probe_key(env, &key, alias_str) {
                Ok(result) => result,
                Err(locked) => return Err(locked.rethrow(env)), // it says nothing about the key
            };
            if !result.needs_tee_key() {
                return Ok(key);
            }
            NewKey::Tee(result)
        }
        KeyPlan::StrongBoxThenTee => NewKey::StrongBoxThenTee,
        KeyPlan::TeeOnly => NewKey::Tee(StrongBoxResult::SavedBlob),
    };
    SEED_LEVEL.forget(account); // what was read was another key's level
    let sdk = sdk_int(env)?;
    let flag = unlocked_only(account, sdk);
    #[cfg(feature = "ui-test-hooks")]
    let flag = flag || (test_fault::as_seed(alias_str) && unlocked_only("identity-key", sdk));
    let mut generated = false;
    let new = create_key(env, ks, alias_str, plan, flag, &mut generated);
    *made = absent && generated;
    match &new {
        Ok((_, result, flagged)) => eprintln!("{}", create_log_line(account, *result, *flagged)),
        Err(_) => eprintln!("{}", create_failed_log_line(account)),
    }
    new.map(|(key, ..)| key)
}

/// The store failed with `failed` before anything was sealed, so the key it made
/// goes again: next to a file whose own key is lost it would hide that, and a load
/// would say "general failure" from then on.
///
/// ONLY with [`STORE_LOCK`] held, for an alias where [`get_key`] had found none
/// and `generateKey` then succeeded in the same call: what is under it is that
/// key, or a later one from the same call, and none of them has sealed more than
/// the probe text. A delete that fails leaves it, as before.
fn delete_unused_key(env: &mut Env, ks: &JObject, alias_str: &str, failed: jni::errors::Error) -> jni::errors::Error {
    let failed = GenerateFailure::capture(env, failed);
    if delete_entry(env, ks, alias_str).is_err() {
        env.exception_clear();
    }
    failed.rethrow(env)
}

/// The key a LOAD decrypts with: get-only. This one line is the step-0 fix;
/// the instrumented test's mutant is `key_for_store(env, ks, account, true, &mut false).map(Some)`.
fn load_key<'e>(
    env: &mut Env<'e>,
    ks: &JObject,
    alias_str: &str,
) -> jni::errors::Result<Option<JObject<'e>>> {
    get_key(env, ks, alias_str)
}

/// Which new key [`create_key`] makes.
#[derive(Clone, Copy)]
enum NewKey {
    StrongBoxThenTee,
    /// In the TEE, and why.
    Tee(StrongBoxResult),
}

/// Make a NEW key. With `unlocked_only` first as one that needs the phone
/// unlocked; if that fails, for whatever reason but a locked phone, as every
/// earlier build made it, so that a wallet can always be saved. The last value
/// says which it was, `None` when it was not asked for. `generated` is set once a
/// `generateKey` has succeeded, also when the whole then fails.
///
/// ONLY from [`key_for_store`], for an alias that is positively absent or
/// has no blob: whatever a `generateKey` here replaces has sealed nothing but
/// the probe text.
fn create_key<'e>(
    env: &mut Env<'e>,
    ks: &JObject,
    alias_str: &str,
    new: NewKey,
    unlocked_only: bool,
    generated: &mut bool,
) -> jni::errors::Result<(JObject<'e>, StrongBoxResult, Option<bool>)> {
    // Whether a key that failed its probe is under the alias.
    let mut unproven = matches!(new, NewKey::Tee(StrongBoxResult::ProbeFailed));
    if unlocked_only {
        match create_with(env, alias_str, new, true, &mut unproven, generated) {
            Ok((key, result)) => return Ok((key, result, Some(true))),
            Err(failed) if failed.fault == GenerateFault::Locked => return Err(failed.rethrow(env)),
            Err(_) => {} // cleared; the key below replaces what it may have left
        }
    }
    match create_with(env, alias_str, new, false, &mut unproven, generated) {
        Ok((key, result)) => Ok((key, result, unlocked_only.then_some(false))),
        Err(failed) => {
            // Should this delete fail too and there is no blob, the next store
            // probes it again.
            if unproven && failed.fault != GenerateFault::Locked && delete_entry(env, ks, alias_str).is_err() {
                env.exception_clear();
            }
            Err(failed.rethrow(env))
        }
    }
}

/// One new key: in StrongBox, or else in the TEE. A key made in StrongBox
/// is probed before it is used; one that fails is replaced by a TEE key. A TEE
/// key is probed only with `unlocked_only`: there is another kind to fall back to.
/// `unproven` is set when a key that failed its probe is under the alias.
fn create_with<'e>(
    env: &mut Env<'e>,
    alias_str: &str,
    new: NewKey,
    unlocked_only: bool,
    unproven: &mut bool,
    generated: &mut bool,
) -> Result<(JObject<'e>, StrongBoxResult), GenerateFailure<'e>> {
    let sdk = sdk_int(env).map_err(|e| GenerateFailure::capture(env, e))?;
    let result = match new {
        NewKey::Tee(result) => result,
        NewKey::StrongBoxThenTee if sdk < API_STRONGBOX => StrongBoxResult::NotOffered,
        NewKey::StrongBoxThenTee => match strongbox_attempt(env, alias_str, unlocked_only) {
            Ok(Ok(key)) => {
                *generated = true;
                let result = probe_key(env, &key, alias_str)?;
                if !result.needs_tee_key() {
                    return Ok((key, result));
                }
                *unproven = true;
                result
            }
            Ok(Err(failed)) => match tee_fallback(failed.fault) {
                Some(result) => result,
                None => return Err(failed),
            },
            Err(e) => return Err(GenerateFailure::capture(env, e)),
        },
    };
    let key = tee_key(env, alias_str, unlocked_only).map_err(|e| GenerateFailure::capture(env, e))?;
    *generated = true;
    if unlocked_only && probe_key(env, &key, alias_str)?.needs_tee_key() {
        *unproven = true;
        return Err(GenerateFailure::probe());
    }
    Ok((key, result))
}

fn tee_key<'e>(env: &mut Env<'e>, alias_str: &str, unlocked_only: bool) -> jni::errors::Result<JObject<'e>> {
    #[cfg(feature = "ui-test-hooks")]
    test_fault::fail_tee(env, alias_str, unlocked_only)?;
    let kg = key_generator(env, alias_str, false, unlocked_only)?;
    generate_key(env, &kg)
}

fn delete_entry(env: &mut Env, ks: &JObject, alias_str: &str) -> jni::errors::Result<()> {
    let alias_j = jstr(env, alias_str)?;
    env.call_method(ks, jni_str!("deleteEntry"), jni_sig!("(Ljava/lang/String;)V"), &[JValue::Object(&alias_j)])?;
    Ok(())
}

/// Seal and open [`PROBE_TEXT`] with a key that protects nothing yet, through the
/// same [`encrypt`] and [`decrypt`] a secret takes, and the verdict on it. Any
/// failure is cleared, so the caller can go on, and counts against the key,
/// except that the phone is locked: that is the error, and no verdict. A refusal
/// on an unlocked phone counts only when it lasts ([`probe_again`]).
fn probe_key<'e>(env: &mut Env<'e>, key: &JObject, alias_str: &str) -> Result<StrongBoxResult, GenerateFailure<'e>> {
    let start = Instant::now();
    loop {
        let failed = match seal_and_open_probe(env, key, alias_str) {
            Ok(text) => return Ok(after_probe(Some(&text))),
            Err(e) => GenerateFailure::capture(env, e),
        };
        if failed.fault == GenerateFault::Locked {
            return Err(failed);
        }
        if !probe_again(failed.fault, start.elapsed()) {
            return Ok(after_probe(None));
        }
        std::thread::sleep(REFUSED_PAUSE);
    }
}

fn seal_and_open_probe(env: &mut Env, key: &JObject, _alias_str: &str) -> jni::errors::Result<Zeroizing<Vec<u8>>> {
    let blob = encrypt(env, key, &PROBE_TEXT)?;
    #[cfg(feature = "ui-test-hooks")]
    test_fault::fail_probe(env, _alias_str, &blob)?;
    let (iv, ct) = app_core::secret_file::split_wrapped_blob(&blob)
        .map_err(|_| jni::errors::Error::NullPtr("probe blob"))?;
    decrypt(env, key, iv, ct)
}

/// A `generateKey` or a probe that failed: its class, and what is needed to
/// report it as if it had not been caught.
struct GenerateFailure<'e> {
    fault: GenerateFault,
    error: jni::errors::Error,
    throwable: Option<JThrowable<'e>>,
}

impl<'e> GenerateFailure<'e> {
    /// Capture and clear the pending exception, and only then classify it.
    fn capture(env: &mut Env<'e>, error: jni::errors::Error) -> Self {
        let throwable = env.exception_occurred();
        env.exception_clear();
        let fault = match &throwable {
            Some(t) => classify_generate(env, t),
            None => GenerateFault::Other,
        };
        GenerateFailure { fault, error, throwable }
    }

    /// A new key that did not open what it sealed.
    fn probe() -> Self {
        GenerateFailure { fault: GenerateFault::Other, error: jni::errors::Error::NullPtr("probe text"), throwable: None }
    }

    /// Make the exception pending again, so the caller describes it as any other.
    fn rethrow(self, env: &mut Env) -> jni::errors::Error {
        if let Some(t) = self.throwable {
            let _ = env.throw(t); // always an `Err`: `JavaException` once it is pending
        }
        self.error
    }
}

/// One `generateKey` with StrongBox requested. The outer error is a failure
/// before `generateKey` (still pending); the inner one is `generateKey`'s
/// own, captured, cleared, and only then classified (see [`with_env_fault`]).
fn strongbox_attempt<'e>(
    env: &mut Env<'e>,
    alias_str: &str,
    unlocked_only: bool,
) -> jni::errors::Result<Result<JObject<'e>, GenerateFailure<'e>>> {
    let strongbox = true;
    // Emulators have no StrongBox: a TEE key stands in for one there.
    #[cfg(feature = "ui-test-hooks")]
    let strongbox = strongbox && !test_fault::stand_in(alias_str);
    let kg = key_generator(env, alias_str, strongbox, unlocked_only)?;
    Ok(match generate_key(env, &kg) {
        Ok(key) => Ok(key),
        Err(e) => Err(GenerateFailure::capture(env, e)),
    })
}

const STRONGBOX_UNAVAILABLE_CLASS: &JNIStr = jni_str!("android/security/keystore/StrongBoxUnavailableException");
const PROVIDER_CLASS: &JNIStr = jni_str!("java/security/ProviderException");

/// `StrongBoxUnavailableException` is itself a `ProviderException`, so it is
/// tested first. The exception's own class only, not its causes.
///
/// `Locked` and `Refused` before both, when the Keystore says "locked": the phone
/// itself tells them apart.
fn classify_generate(env: &mut Env, t: &JObject) -> GenerateFault {
    if classify_throwable(env, t) == KeystoreFault::Locked {
        if device_locked(env) { GenerateFault::Locked } else { GenerateFault::Refused }
    } else if instance_of(env, t, STRONGBOX_UNAVAILABLE_CLASS) {
        GenerateFault::StrongBoxUnavailable
    } else if instance_of(env, t, PROVIDER_CLASS) {
        GenerateFault::Provider
    } else {
        GenerateFault::Other
    }
}

/// `KeyguardManager.isDeviceLocked()`.
fn device_locked_answer(env: &mut Env) -> jni::errors::Result<bool> {
    let context = ndk_context::android_context().context().cast();
    let context = unsafe { env.as_cast_raw::<JObject>(&context) }?;
    let name = jstr(env, "keyguard")?;
    let keyguard = env
        .call_method(&context, jni_str!("getSystemService"), jni_sig!("(Ljava/lang/String;)Ljava/lang/Object;"), &[JValue::Object(&name)])?
        .l()?;
    env.call_method(&keyguard, jni_str!("isDeviceLocked"), jni_sig!("()Z"), &[])?.z()
}

/// For a new key. No answer counts as locked: a store then fails and can be tried
/// again, instead of making a weaker key.
fn device_locked(env: &mut Env) -> bool {
    device_locked_answer(env).unwrap_or_else(|_| {
        env.exception_clear();
        true
    })
}

/// For what a refused read means ([`Proofs::read`]); `None` without an answer.
fn phone_is_locked() -> Option<bool> {
    with_env(device_locked_answer).ok()
}

/// The level the OS reports for `key`. Never fails: any error is cleared and
/// reads as `Unknown`, so it cannot block the load or store it runs in.
fn key_level(env: &mut Env, key: &JObject) -> SecurityLevel {
    match read_key_level(env, key) {
        Ok(level) => level,
        Err(_) => {
            env.exception_clear();
            SecurityLevel::Unknown
        }
    }
}

/// `((KeyInfo) SecretKeyFactory.getInstance("AES", "AndroidKeyStore")
/// .getKeySpec(key, KeyInfo.class)).getSecurityLevel()`
fn read_key_level(env: &mut Env, key: &JObject) -> jni::errors::Result<SecurityLevel> {
    if sdk_int(env)? < API_SECURITY_LEVEL {
        return Ok(SecurityLevel::Unknown);
    }
    let aes = jstr(env, "AES")?;
    let provider = jstr(env, "AndroidKeyStore")?;
    let factory = call_static(
        env,
        jni_str!("javax/crypto/SecretKeyFactory"),
        jni_str!("getInstance"),
        jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/SecretKeyFactory;"),
        &[JValue::Object(&aes), JValue::Object(&provider)],
    )?
    .l()?;
    let key_info = env.find_class(jni_str!("android/security/keystore/KeyInfo"))?;
    let info = env
        .call_method(
            &factory,
            jni_str!("getKeySpec"),
            jni_sig!("(Ljavax/crypto/SecretKey;Ljava/lang/Class;)Ljava/security/spec/KeySpec;"),
            &[JValue::Object(key), JValue::Object(&key_info)],
        )?
        .l()?;
    Ok(SecurityLevel::from_key_properties(env.call_method(&info, jni_str!("getSecurityLevel"), jni_sig!("()I"), &[])?.i()?))
}

/// Log the level of the key a store or load just used, and keep the seed's.
fn note_level(account: &str, level: SecurityLevel) {
    eprintln!("{}", level_log_line(account, level));
    SEED_LEVEL.record(account, level);
}

/// A `KeyGenerator` for an AES-GCM key under `alias_str`. Apart from the
/// StrongBox request and, with `unlocked_only`, `setUnlockedDeviceRequired(true)`,
/// the key parameters are the ones every earlier build used. Without
/// `unlocked_only` that setter is not called at all.
fn key_generator<'e>(
    env: &mut Env<'e>,
    alias_str: &str,
    strongbox: bool,
    unlocked_only: bool,
) -> jni::errors::Result<JObject<'e>> {
    // new KeyGenParameterSpec.Builder(alias, ENCRYPT|DECRYPT)
    //   .setBlockModes("GCM").setEncryptionPaddings("NoPadding").build()
    let alias_j = jstr(env, alias_str)?;
    let builder = new_of(
        env,
        jni_str!("android/security/keystore/KeyGenParameterSpec$Builder"),
        jni_sig!("(Ljava/lang/String;I)V"),
        &[JValue::Object(&alias_j), JValue::Int(PURPOSE_ENCRYPT_DECRYPT)],
    )?;
    let ret = jni_sig!("([Ljava/lang/String;)Landroid/security/keystore/KeyGenParameterSpec$Builder;");
    let gcm = string_array1(env, "GCM")?;
    let builder = env.call_method(&builder, jni_str!("setBlockModes"), &ret, &[JValue::Object(&gcm)])?.l()?;
    let nopad = string_array1(env, "NoPadding")?;
    let builder =
        env.call_method(&builder, jni_str!("setEncryptionPaddings"), &ret, &[JValue::Object(&nopad)])?.l()?;
    if strongbox {
        env.call_method(
            &builder,
            jni_str!("setIsStrongBoxBacked"),
            jni_sig!("(Z)Landroid/security/keystore/KeyGenParameterSpec$Builder;"),
            &[JValue::Bool(true)],
        )?;
    }
    if unlocked_only {
        env.call_method(
            &builder,
            jni_str!("setUnlockedDeviceRequired"),
            jni_sig!("(Z)Landroid/security/keystore/KeyGenParameterSpec$Builder;"),
            &[JValue::Bool(true)],
        )?;
    }
    let spec = env
        .call_method(
            &builder,
            jni_str!("build"),
            jni_sig!("()Landroid/security/keystore/KeyGenParameterSpec;"),
            &[],
        )?
        .l()?;

    let aes = jstr(env, "AES")?;
    let provider = jstr(env, "AndroidKeyStore")?;
    let kg = call_static(
        env,
        jni_str!("javax/crypto/KeyGenerator"),
        jni_str!("getInstance"),
        jni_sig!("(Ljava/lang/String;Ljava/lang/String;)Ljavax/crypto/KeyGenerator;"),
        &[JValue::Object(&aes), JValue::Object(&provider)],
    )?
    .l()?;
    env.call_method(
        &kg,
        jni_str!("init"),
        jni_sig!("(Ljava/security/spec/AlgorithmParameterSpec;)V"),
        &[JValue::Object(&spec)],
    )?;
    Ok(kg)
}

fn generate_key<'e>(env: &mut Env<'e>, kg: &JObject) -> jni::errors::Result<JObject<'e>> {
    env.call_method(kg, jni_str!("generateKey"), jni_sig!("()Ljavax/crypto/SecretKey;"), &[])?.l()
}

fn encrypt(env: &mut Env, key: &JObject, plaintext: &[u8]) -> jni::errors::Result<Vec<u8>> {
    let transform = jstr(env, "AES/GCM/NoPadding")?;
    let cipher = call_static(
        env,
        jni_str!("javax/crypto/Cipher"),
        jni_str!("getInstance"),
        jni_sig!("(Ljava/lang/String;)Ljavax/crypto/Cipher;"),
        &[JValue::Object(&transform)],
    )?
    .l()?;
    env.call_method(
        &cipher,
        jni_str!("init"),
        jni_sig!("(ILjava/security/Key;)V"),
        &[JValue::Int(ENCRYPT_MODE), JValue::Object(key)],
    )?;
    let pt = env.byte_array_from_slice(plaintext)?;
    let ct = env.call_method(&cipher, jni_str!("doFinal"), jni_sig!("([B)[B"), &[JValue::Object(&pt)]).and_then(|v| v.l());
    wipe_java_bytes(env, &pt);
    let ct = ct?;
    let iv = env.call_method(&cipher, jni_str!("getIV"), jni_sig!("()[B"), &[])?.l()?;
    let iv = env.convert_byte_array(as_byte_array(env, iv))?;
    let ct = env.convert_byte_array(as_byte_array(env, ct))?;
    // Blob = 1-byte IV length | IV | ciphertext+tag.
    let mut blob = Vec::with_capacity(1 + iv.len() + ct.len());
    blob.push(iv.len() as u8);
    blob.extend_from_slice(&iv);
    blob.extend_from_slice(&ct);
    Ok(blob)
}

/// `iv` and `ct` come from `app_core::secret_file::split_wrapped_blob`,
/// which rejects a damaged blob up front (no out-of-range slice panics).
fn decrypt(env: &mut Env, key: &JObject, iv: &[u8], ct: &[u8]) -> jni::errors::Result<Zeroizing<Vec<u8>>> {
    let iv_arr = env.byte_array_from_slice(iv)?;
    let gcmp = new_of(
        env,
        jni_str!("javax/crypto/spec/GCMParameterSpec"),
        jni_sig!("(I[B)V"),
        &[JValue::Int(GCM_TAG_BITS), JValue::Object(&iv_arr)],
    )?;
    let transform = jstr(env, "AES/GCM/NoPadding")?;
    let cipher = call_static(
        env,
        jni_str!("javax/crypto/Cipher"),
        jni_str!("getInstance"),
        jni_sig!("(Ljava/lang/String;)Ljavax/crypto/Cipher;"),
        &[JValue::Object(&transform)],
    )?
    .l()?;
    env.call_method(
        &cipher,
        jni_str!("init"),
        jni_sig!("(ILjava/security/Key;Ljava/security/spec/AlgorithmParameterSpec;)V"),
        &[JValue::Int(DECRYPT_MODE), JValue::Object(key), JValue::Object(&gcmp)],
    )?;
    let ct_arr = env.byte_array_from_slice(ct)?;
    let pt = env.call_method(&cipher, jni_str!("doFinal"), jni_sig!("([B)[B"), &[JValue::Object(&ct_arr)])?.l()?;
    let pt = as_byte_array(env, pt);
    let out = env.convert_byte_array(&pt).map(Zeroizing::new);
    wipe_java_bytes(env, &pt);
    out
}

/// Fill a Java array that held a secret with zeros, whatever became of the
/// call that used it. JNI allows no array call while an exception is pending,
/// so a pending one is set aside and thrown again: the caller classifies it
/// (key lost or not). A failed wipe is ignored, as the secret was
/// already used or lost by then. The garbage collector may have moved the
/// array before; such an older copy is out of reach.
pub(super) fn wipe_java_bytes(env: &mut Env, array: &JByteArray) {
    let pending = env.exception_occurred();
    env.exception_clear();
    if let Ok(len) = array.len(env) {
        let _ = array.set_region(env, 0, &vec![0; len]);
    }
    env.exception_clear();
    if let Some(t) = pending {
        let _ = env.throw(t);
    }
}

/// Test hooks only: [`wipe_java_bytes`] on `array`, with `pending` thrown
/// first when it is not null; it is still pending when the JNI entry returns.
#[cfg(feature = "ui-test-hooks")]
pub fn test_wipe_java_bytes(env: &mut Env, array: &JByteArray, pending: JThrowable) {
    if !pending.is_null() {
        let _ = env.throw(pending);
    }
    wipe_java_bytes(env, array);
}

/// Run `f` on the current thread, attached to the JavaVM for just that call
/// (a thread that was attached before stays so), in a local reference frame of
/// its own. `f` leaves no exception pending: what it threw has to be described
/// and cleared inside, because the attachment takes away whatever is left.
pub(super) fn attached<T>(f: impl FnOnce(&mut Env) -> T) -> Result<T, String> {
    let vm = ndk_context::android_context().vm();
    if vm.is_null() {
        return Err("JavaVM: null pointer".into());
    }
    let vm = unsafe { jni::JavaVM::from_raw(vm.cast()) };
    vm.attach_current_thread_for_scope(|env| Ok::<_, jni::errors::Error>(f(env))).map_err(|e| format!("attach: {e}"))
}

/// Attach the current thread to the JavaVM, run `f`, and surface any
/// pending Java exception as the error string.
fn with_env<T>(f: impl FnOnce(&mut Env) -> jni::errors::Result<T>) -> Result<T, String> {
    attached(|env| f(env).map_err(|e| format!("{e} :: {}", describe_exception(env))))?
}

/// [`with_env`], but a failure also reports WHICH Java exception it was, by
/// class: the throwable is captured with `ExceptionOccurred` before the
/// exception is cleared, and only then tested with `IsInstanceOf` (JNI does
/// not allow FindClass / IsInstanceOf while an exception is pending; CheckJNI
/// aborts the process on it). Nothing here reads the message text.
fn with_env_fault<T>(
    f: impl FnOnce(&mut Env) -> jni::errors::Result<T>,
) -> Result<T, (KeystoreFault, String)> {
    attached(|env| {
        f(env).map_err(|e| {
            let (fault, desc) = take_exception(env);
            (fault, format!("{e} :: {desc}"))
        })
    })
    .map_err(|e| (KeystoreFault::Other, e))?
}

const KPIE_CLASS: &JNIStr = jni_str!("android/security/keystore/KeyPermanentlyInvalidatedException");
const UNRECOVERABLE_CLASS: &JNIStr = jni_str!("java/security/UnrecoverableKeyException");
const KEYSTORE_EXCEPTION_CLASS: &JNIStr = jni_str!("android/security/KeyStoreException");
/// How far down the `getCause()` chain to look for the three classes (a
/// provider can wrap them).
const CAUSE_DEPTH: usize = 4;

/// Capture, clear and classify the pending exception (if any).
fn take_exception(env: &mut Env) -> (KeystoreFault, String) {
    let Some(t) = env.exception_occurred() else {
        return (KeystoreFault::Other, "no pending exception".into());
    };
    env.exception_clear();
    let t: JObject = t.into();
    let fault = classify_throwable(env, &t);
    let desc = throwable_string(env, &t);
    (fault, desc)
}

/// `true` when `obj` is an instance of `class`; any JNI failure (the class
/// missing on this API level, ...) counts as `false` and is cleared.
fn instance_of(env: &mut Env, obj: &JObject, class: &JNIStr) -> bool {
    match env.find_class(class).and_then(|c| env.is_instance_of(obj, c.auto())) {
        Ok(b) => b,
        Err(_) => {
            env.exception_clear();
            false
        }
    }
}

/// The whole cause chain (up to [`CAUSE_DEPTH`]) is searched for
/// `KeyPermanentlyInvalidatedException` FIRST: an `UnrecoverableKeyException`
/// that wraps one is an invalidated key, a bare one is only `Unrecoverable`
/// (which the table treats as a generic failure). A `KeyStoreException` that
/// asks for the user ([`asks_for_unlock`]) is `Locked`, whatever wraps it:
/// `Cipher.init` throws an `InvalidKeyException` around it.
fn classify_throwable(env: &mut Env, t: &JObject) -> KeystoreFault {
    let mut cur: Option<JObject> = None;
    let (mut unrecoverable, mut locked) = (false, false);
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
        locked |= asks_for_unlock(env, obj);
        let next = match env.call_method(obj, jni_str!("getCause"), jni_sig!("()Ljava/lang/Throwable;"), &[]).and_then(|v| v.l()) {
            Ok(n) => n,
            Err(_) => {
                env.exception_clear();
                break;
            }
        };
        cur = Some(next);
    }
    match (locked, unrecoverable) {
        (true, _) => KeystoreFault::Locked,
        (_, true) => KeystoreFault::Unrecoverable,
        _ => KeystoreFault::Other,
    }
}

/// `android.security.KeyStoreException` with the number for "the user has to
/// unlock or authenticate", which is how Android says DEVICE_LOCKED (-72). The
/// number is public from API 33; below that no key of ours needs it, and the
/// answer is `false`.
fn asks_for_unlock(env: &mut Env, t: &JObject) -> bool {
    #[cfg(feature = "ui-test-hooks")]
    if instance_of(env, t, test_fault::REFUSAL_CLASS) {
        return true;
    }
    if !instance_of(env, t, KEYSTORE_EXCEPTION_CLASS) {
        return false;
    }
    match env.call_method(t, jni_str!("getNumericErrorCode"), jni_sig!("()I"), &[]).and_then(|v| v.i()) {
        Ok(code) => code == NUMERIC_USER_AUTHENTICATION_REQUIRED,
        Err(_) => {
            env.exception_clear();
            false
        }
    }
}

/// Test hooks only: run [`classify_throwable`] on a real Java throwable and
/// name the load outcome it leads to (`classify_load(true, true, fault)`):
/// `"key-lost:invalidated"`, `"locked"`, `"failed"` or `"decrypted"`. Called only from
/// graffito-ffi's test-hooks JNI entry; compiled out of every other build.
#[cfg(feature = "ui-test-hooks")]
pub fn test_classify_throwable(env: &mut Env, t: &JObject) -> String {
    match classify_load(true, true, classify_throwable(env, t)) {
        LoadOutcome::KeyLost(r) => format!("key-lost:{}", r.as_str()),
        LoadOutcome::Locked => "locked".into(),
        LoadOutcome::Failed => "failed".into(),
        LoadOutcome::Decrypted => "decrypted".into(),
        LoadOutcome::NotFound => "not-found".into(),
    }
}

/// Test hooks only: the class [`classify_generate`] gives a real Java
/// throwable, as the `strongbox=` word of the fallback it leads to, or
/// `"failed"` when there is none.
#[cfg(feature = "ui-test-hooks")]
pub fn test_classify_generate(env: &mut Env, t: &JObject) -> String {
    tee_fallback(classify_generate(env, t)).map_or("failed", StrongBoxResult::as_str).into()
}

/// Test hooks only: one [`strongbox_attempt`] for a `bridge-test-` account,
/// with NO fallback, so a test can look at what a failed attempt left behind.
/// `"made"`, `"unavailable"`, `"provider-error"`, `"failed"` or `"refused"`.
#[cfg(feature = "ui-test-hooks")]
pub fn test_strongbox_attempt(env: &mut Env, account: &str) -> String {
    if !account.starts_with("bridge-test-") {
        return "refused".into();
    }
    let word = match strongbox_attempt(env, &alias(account), false) {
        Ok(Ok(_)) => "made",
        Ok(Err(failed)) => tee_fallback(failed.fault).map_or("failed", StrongBoxResult::as_str),
        Err(_) => {
            env.exception_clear();
            "failed"
        }
    };
    word.into()
}

/// Test hooks only: a store's or load's error as a word: `"locked"`,
/// `"key-lost"` or `"failed"`.
#[cfg(feature = "ui-test-hooks")]
pub fn test_error_word(e: &str) -> &'static str {
    match e {
        KEY_LOCKED => "locked",
        KEY_LOST => "key-lost",
        _ => "failed",
    }
}

/// Test hooks only (absent from every other build): keystore faults for the
/// instrumented `KeystoreLevelTest`, seen by `bridge-test-` accounts alone.
#[cfg(feature = "ui-test-hooks")]
pub mod test_fault {
    use super::{jni_str, Env, JNIStr, PROVIDER_CLASS, UNRECOVERABLE_CLASS};
    use std::sync::atomic::{AtomicU8, Ordering};
    use std::sync::Mutex;

    const NONE: u8 = 0;
    /// `getKey` throws, as it does on a transient keystore error.
    const LOOKUP: u8 = 1;
    /// A TEE key stands in for the StrongBox one; the probe is the real one.
    const STAND_IN: u8 = 2;
    /// The same, and the probe throws once it has sealed.
    const PROBE: u8 = 3;
    /// The same, and making the TEE key instead throws too.
    const PROBE_AND_TEE: u8 = 4;
    /// No fault: a new key gets the parameters the seed's would.
    const AS_SEED: u8 = 5;
    /// The same, and making a TEE key that needs the phone unlocked throws.
    const AS_SEED_REFUSED: u8 = 6;
    /// The same, and the key that needs it is made but its probe throws.
    const AS_SEED_PROBE: u8 = 7;
    /// The same as [`AS_SEED`], and the first two probes are refused as "locked".
    const AS_SEED_LATE: u8 = 8;
    /// The same, and every probe is.
    const AS_SEED_LOCKED: u8 = 9;

    /// Stands in for the Keystore's own "locked", which an app cannot construct.
    pub(super) const REFUSAL_CLASS: &JNIStr = jni_str!("java/lang/ArithmeticException");

    static FAULT: AtomicU8 = AtomicU8::new(NONE);
    /// The refusals [`AS_SEED_LATE`] has left.
    static REFUSALS: AtomicU8 = AtomicU8::new(0);
    /// What the failed probe sealed with the key that must not be kept.
    static PROBE_BLOB: Mutex<Vec<u8>> = Mutex::new(Vec::new());

    /// `"none"`, `"lookup"`, `"stand-in"`, `"probe"`, `"probe-tee"`,
    /// `"as-seed"`, `"as-seed-refused"`, `"as-seed-probe"`, `"as-seed-late"` or
    /// `"as-seed-locked"`; stays until changed.
    pub fn set(word: &str) -> bool {
        let fault = match word {
            "none" => NONE,
            "lookup" => LOOKUP,
            "stand-in" => STAND_IN,
            "probe" => PROBE,
            "probe-tee" => PROBE_AND_TEE,
            "as-seed" => AS_SEED,
            "as-seed-refused" => AS_SEED_REFUSED,
            "as-seed-probe" => AS_SEED_PROBE,
            "as-seed-late" => AS_SEED_LATE,
            "as-seed-locked" => AS_SEED_LOCKED,
            _ => return false,
        };
        REFUSALS.store(2, Ordering::SeqCst);
        FAULT.store(fault, Ordering::SeqCst);
        true
    }

    pub fn take_probe_blob() -> Vec<u8> {
        PROBE_BLOB.lock().map(|mut b| std::mem::take(&mut *b)).unwrap_or_default()
    }

    fn current(alias: &str) -> u8 {
        if alias.starts_with("graffito.bridge-test-") { FAULT.load(Ordering::SeqCst) } else { NONE }
    }

    /// Always an `Err`: `JavaException` once it is pending.
    fn throw(env: &mut Env, class: &JNIStr) -> jni::errors::Result<()> {
        let class = env.find_class(class)?;
        env.throw_new(class, jni_str!("test fault"))
    }

    pub(super) fn fail_lookup(env: &mut Env, alias: &str) -> jni::errors::Result<()> {
        if current(alias) == LOOKUP { throw(env, UNRECOVERABLE_CLASS) } else { Ok(()) }
    }

    pub(super) fn stand_in(alias: &str) -> bool {
        matches!(current(alias), STAND_IN | PROBE | PROBE_AND_TEE)
    }

    pub(super) fn as_seed(alias: &str) -> bool {
        matches!(current(alias), AS_SEED | AS_SEED_REFUSED | AS_SEED_PROBE | AS_SEED_LATE | AS_SEED_LOCKED)
    }

    pub(super) fn fail_tee(env: &mut Env, alias: &str, unlocked_only: bool) -> jni::errors::Result<()> {
        match current(alias) {
            PROBE_AND_TEE => throw(env, PROVIDER_CLASS),
            AS_SEED_REFUSED if unlocked_only => throw(env, PROVIDER_CLASS),
            _ => Ok(()),
        }
    }

    pub(super) fn fail_probe(env: &mut Env, alias: &str, sealed: &[u8]) -> jni::errors::Result<()> {
        let class = match current(alias) {
            PROBE | PROBE_AND_TEE | AS_SEED_PROBE => PROVIDER_CLASS,
            AS_SEED_LOCKED => REFUSAL_CLASS,
            AS_SEED_LATE if REFUSALS.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1)).is_ok() => REFUSAL_CLASS,
            _ => return Ok(()),
        };
        if let Ok(mut b) = PROBE_BLOB.lock() {
            *b = sealed.to_vec();
        }
        throw(env, class)
    }
}

fn throwable_string(env: &mut Env, t: &JObject) -> String {
    let text = env
        .call_method(t, jni_str!("toString"), jni_sig!("()Ljava/lang/String;"), &[])
        .and_then(|v| v.l())
        .and_then(|o| env.cast_local::<JString>(o))
        .and_then(|s| Ok(String::from(s.mutf8_chars(env)?)));
    text.unwrap_or_else(|_| {
        env.exception_clear();
        "java exception".into()
    })
}

fn describe_exception(env: &mut Env) -> String {
    match env.exception_occurred() {
        Some(t) => {
            env.exception_clear();
            throwable_string(env, &t)
        }
        None => "no pending exception".into(),
    }
}

// ---- public SecretStore surface (mirrors keychain/apple.rs) ----

pub fn store_secret_protected(account: &str, secret: &str, _synced: bool) -> Result<(), String> {
    crate::trace::call();
    let _held = STORE_LOCK.hold();
    let turn = PROOFS.forget(account);
    let path = store_path(account)?;
    let blob_saved = blob_saved(&path).map_err(|e| format!("read blob: {e}"))?;
    let (blob, level) = with_env_fault(|env| {
        let ks = load_keystore(env)?;
        // Whether this call has made a key for an alias that had none.
        let mut made = false;
        let sealed = key_for_store(env, &ks, account, blob_saved, &mut made).and_then(|key| {
            let blob = encrypt(env, &key, secret.as_bytes())?;
            Ok((blob, key_level(env, &key)))
        });
        match sealed {
            Err(e) if made => Err(delete_unused_key(env, &ks, &alias(account), e)),
            sealed => sealed,
        }
    })
    .map_err(|(fault, msg)| if fault == KeystoreFault::Locked { locked_error(account) } else { msg })?;
    // Never overwrite the only copy in place: a cut-off write would leave
    // a truncated blob and lose the wrapped seed.
    app_core::secret_file::write_atomic(&path, &blob).map_err(|e| format!("write blob: {e}"))?;
    PROOFS.proven(account, turn, &blob, secret);
    log_len("store", secret.len());
    note_level(account, level);
    Ok(())
}

/// [`KEY_LOCKED`], with its log line. The key, if there was one, and the blob are
/// as they were.
fn locked_error(account: &str) -> String {
    eprintln!("{}", key_locked_log_line(account));
    KEY_LOCKED.to_string()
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

pub fn load_secret_protected(account: &str, _prompt: &str) -> Result<Option<Zeroizing<String>>, String> {
    PROOFS.read(account, PROOFS.turn(account), || read_item(account, true), phone_is_locked).0
}

/// Does the saved item open, now and without a prompt, and is it the key with this
/// backup id? What a clear of the cloud backup of this phone's own key asks right
/// before it sends anything (the backup turned off, or the screen lock removed):
/// `false`, for whatever reason, means that the backup may be the only copy.
/// The text and the Java array it came in are wiped here.
pub(super) fn saved_key_has_id(account: &str, id: super::BackupId) -> bool {
    matches!(load_secret_quiet(account), Ok(Some(text)) if super::backup_id(&text) == id)
}

/// One read. A refusal as locked is not judged here: [`Proofs::read`] does, and
/// may read once more before. `log`: whether a read that went well leaves its lines.
fn read_item(account: &str, log: bool) -> Result<Option<Zeroizing<String>>, String> {
    crate::trace::call();
    let turn = PROOFS.turn(account);
    let path = blob_path(account);
    // No blob: "not found", exactly as before step 0, with no Keystore call
    // (the table's first row, `classify_load(false, ..) == NotFound`).
    let blob = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        // It may be there: never "no key", and never [`KEY_LOST`].
        Err(e) => return Err(format!("read blob: {}", e.kind())),
    };
    let (outcome, pt, err) = open_blob(account, &blob)?;
    if !matches!(outcome, LoadOutcome::Decrypted | LoadOutcome::Locked) {
        PROOFS.doubted(account, turn);
    }
    let (pt, level) = match outcome {
        LoadOutcome::KeyLost(reason) => {
            eprintln!("{}", key_lost_log_line(account, reason));
            return Err(KEY_LOST.to_string());
        }
        LoadOutcome::Locked => return Err(locked_error(account)),
        LoadOutcome::Failed => return Err(err.unwrap_or_else(|| "keystore failure".into())),
        LoadOutcome::NotFound => return Ok(None), // unreachable: the blob was read above
        LoadOutcome::Decrypted => match pt {
            Some(pt) => pt,
            None => return Err(err.unwrap_or_else(|| "keystore failure".into())),
        },
    };
    let s = super::secret_text(pt)?;
    PROOFS.proven(account, turn, &blob, &s);
    if log {
        log_len("load", s.len());
        note_level(account, level);
    } else {
        SEED_LEVEL.record(account, level);
    }
    Ok(Some(s))
}

/// [`load_secret_protected`] for the jobs of the cloud backup, which run by themselves
/// and often: a read that goes well leaves no line in the log, so not the length either.
pub fn load_secret_quiet(account: &str) -> Result<Option<Zeroizing<String>>, String> {
    PROOFS.read(account, PROOFS.turn(account), || read_item(account, false), phone_is_locked).0
}

/// What came of opening a blob: the outcome, the bytes with the level of the key,
/// and the text of a failure.
type Opened = (LoadOutcome, Option<(Zeroizing<Vec<u8>>, SecurityLevel)>, Option<String>);

fn open_blob(account: &str, blob: &[u8]) -> Result<Opened, String> {
    let (iv, ct) = app_core::secret_file::split_wrapped_blob(blob)?;
    let alias_str = alias(account);
    // Get-only (step 0): a load NEVER creates a key, and it never deletes or
    // rewrites the blob. `Ok(None)` = the lookup found no key.
    let res = with_env_fault(|env| {
        let ks = load_keystore(env)?;
        match load_key(env, &ks, &alias_str)? {
            Some(key) => {
                let pt = decrypt(env, &key, iv, ct)?;
                Ok(Some((pt, key_level(env, &key))))
            }
            None => Ok(None),
        }
    });
    let (alias_present, fault, pt, err) = match res {
        Ok(Some(pt)) => (true, KeystoreFault::None, Some(pt), None),
        Ok(None) => (false, KeystoreFault::None, None, None),
        Err((fault, msg)) => (true, fault, None, Some(msg)),
    };
    Ok((classify_load(true, alias_present, fault), pt, err))
}

/// What can be said about the saved item before anyone is asked for it: is the
/// blob there, and does the key store still have its key? GET ONLY, like a
/// load, and nothing is decrypted and no cipher is made. A key the lookup finds
/// is taken as usable: it is not auth-bound, so the system does not invalidate
/// it, and a cipher opened here would stay open behind the prompt. That the phone
/// is locked shows only at the cipher, so the read after the prompt says it.
fn look_for_key(account: &str) -> LoadOutcome {
    if matches!(blob_path(account).try_exists(), Ok(false)) {
        return classify_load(false, true, KeystoreFault::None);
    }
    let turn = PROOFS.turn(account);
    let alias_str = alias(account);
    let found = with_env_fault(|env| {
        let ks = load_keystore(env)?;
        Ok(load_key(env, &ks, &alias_str)?.is_some())
    });
    let outcome = match found {
        Ok(present) => classify_load(true, present, KeystoreFault::None),
        Err((fault, _)) => classify_load(true, true, fault),
    };
    if matches!(outcome, LoadOutcome::KeyLost(_)) {
        PROOFS.doubted(account, turn);
    }
    outcome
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
fn sdk_int(env: &mut Env) -> jni::errors::Result<i32> {
    let version = env.find_class(jni_str!("android/os/Build$VERSION"))?.auto();
    env.get_static_field(&version, jni_str!("SDK_INT"), jni_sig!(jint))?.i()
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
/// (`reveal_secret`, `load_secret_gated`) runs on a worker
/// thread, the boot unlock included, and posts its result back to the UI thread.
/// Load one class out of the embedded dex (`assets/android/biometric.dex`,
/// every `.java` under android/biometric/) with the activity's own class
/// loader as parent so framework classes resolve.
fn load_dex_class<'l>(env: &mut Env<'l>, activity: &JObject, name: &str) -> jni::errors::Result<JClass<'l>> {
    let act_class = env.call_method(activity, jni_str!("getClass"), jni_sig!("()Ljava/lang/Class;"), &[])?.l()?;
    let parent = env
        .call_method(&act_class, jni_str!("getClassLoader"), jni_sig!("()Ljava/lang/ClassLoader;"), &[])?
        .l()?;
    let buf = unsafe {
        env.new_direct_byte_buffer(BIOMETRIC_DEX.as_ptr() as *mut u8, BIOMETRIC_DEX.len())?
    };
    let loader = new_of(
        env,
        jni_str!("dalvik/system/InMemoryDexClassLoader"),
        jni_sig!("(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V"),
        &[JValue::Object(&buf), JValue::Object(&parent)],
    )?;
    let name = jstr(env, name)?;
    let class = env
        .call_method(
            &loader,
            jni_str!("loadClass"),
            jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"),
            &[JValue::Object(&name)],
        )?
        .l()?;
    env.cast_local::<JClass>(class)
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
        let activity_ptr = activity_ptr.cast();
        let activity = unsafe { env.as_cast_raw::<JObject>(&activity_ptr) }?;
        let class = load_dex_class(env, &activity, "xyz.foundation.graffito.WindowSecure")?;
        let runnable = env.new_object(
            &class,
            jni_sig!("(Landroid/app/Activity;Z)V"),
            &[JValue::Object(&activity), JValue::Bool(secure)],
        )?;
        env.call_method(
            &activity,
            jni_str!("runOnUiThread"),
            jni_sig!("(Ljava/lang/Runnable;)V"),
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

pub(super) fn ask_for_presence(reason: &str) -> Result<(), String> {
    crate::trace::call();
    user_presence_check(reason)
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
        let activity_ptr = activity_ptr.cast();
        let activity = unsafe { env.as_cast_raw::<JObject>(&activity_ptr) }?;

        let class = load_dex_class(env, &activity, "xyz.foundation.graffito.BiometricBridge")?;

        let t = jstr(env, title)?;
        let s = jstr(env, reason)?;
        let n = jstr(env, negative)?;
        let bridge = env.new_object(
            &class,
            jni_sig!("(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V"),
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
            jni_str!("runOnUiThread"),
            jni_sig!("(Ljava/lang/Runnable;)V"),
            &[JValue::Object(&bridge)],
        )?;

        env.call_method(&bridge, jni_str!("await"), jni_sig!("(J)I"), &[JValue::Long(BIOMETRIC_TIMEOUT_MS)])?.i()
    })?;

    match outcome {
        crate::presence::BRIDGE_SUCCEEDED => eprintln!("cb: keychain user-presence ok"),
        crate::presence::BRIDGE_API_TOO_OLD => eprintln!("cb: keychain user-presence unavailable=api<28"),
        other => eprintln!("cb: keychain user-presence denied result={other}"),
    }
    // A refusal reports "cancelled", as Apple's gate does (presence.rs).
    crate::presence::bridge_outcome(outcome)
}

/// Reveal path — gated on the system biometric prompt, like Apple's.
///
/// The gate runs BEFORE the decrypt and a refusal propagates, so a cancelled
/// or failed prompt returns Err and the caller never sees the secret. That
/// ordering is the whole feature: checking afterwards would decrypt the seed
/// into memory first and only then ask.
///
/// No saved item and a lost key are answered without a prompt, as in
/// [`load_secret_gated`].
pub fn reveal_secret(account: &str, prompt: &str) -> Result<Option<Zeroizing<String>>, String> {
    load_secret_gated(account, prompt)
}

/// Apple's counterpart gates a SYNCED (ACL-less) item behind LAContext before
/// a user-initiated restore; Android has no synced shape (`is_synced` is always
/// false), but the restore tap hands over the same seed, so it takes the same
/// prompt.
///
/// WORKER THREADS ONLY: it blocks waiting for a human, and a launch path that
/// blocks on a prompt is what killed iOS builds 42 and 44. The boot unlock
/// calls it while "Ask to unlock" is on, on its worker and after the first
/// frame; other callers are taps.
///
/// Nobody is asked when there is nothing to open: no saved item is `Ok(None)`
/// and a lost key is [`KEY_LOST`], both without the prompt ([`look_for_key`]).
/// A look that gives no clear answer still asks, and the read then says why.
pub fn load_secret_gated(account: &str, prompt: &str) -> Result<Option<Zeroizing<String>>, String> {
    crate::trace::call();
    load_behind_prompt(
        account,
        || look_for_key(account),
        || user_presence_check(prompt),
        || load_secret_protected(account, prompt),
    )
}

/// The key in the Keystore goes first, then the file. When the Keystore does not
/// delete it, that is the error and the file stays, so nothing has changed and the
/// saved key still opens. `deleteEntry` returns normally when there is no such key,
/// so its result alone decides; neither `getKey` nor `containsAlias` is asked. Cut
/// off in between, a file without its key is left: [`KEY_LOST`], which the next
/// store or delete ends.
pub fn delete_secret(account: &str) -> Result<(), String> {
    crate::trace::call();
    let _held = STORE_LOCK.hold();
    PROOFS.forget(account);
    let path = store_path(account)?;
    delete_key_then_file(|| delete_key(account), || std::fs::remove_file(path))
}

/// Only with [`STORE_LOCK`] held. The error says what kind it is and no more: the
/// text of the exception names the alias, and with it the account.
fn delete_key(account: &str) -> Result<(), String> {
    let alias_str = alias(account);
    with_env_fault(|env| {
        let ks = load_keystore(env)?;
        delete_entry(env, &ks, &alias_str)
    })
    .map_err(|(fault, _)| format!("delete key: {fault:?}"))?;
    SEED_LEVEL.forget(account);
    Ok(())
}

/// Before a create, an import or a restore stores over a saved item that is lost
/// for good: a permanently invalidated key is still under its alias, a store next
/// to the file would take it, and it cannot seal. Delete that key, and only that
/// one: the item is opened here, and any answer but
/// "permanently invalidated" (it opens, the phone is locked, an error, no key,
/// nothing saved) deletes nothing. `Ok(true)`: it was deleted. An error: it is
/// still there, so nothing may be stored. The file stays as it is.
pub fn remove_invalidated_key(account: &str) -> Result<bool, String> {
    crate::trace::call();
    let _held = STORE_LOCK.hold();
    let blob = match std::fs::read(store_path(account)?) {
        Ok(blob) => blob,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(format!("read the saved item: {}", e.kind())),
    };
    let Ok((outcome, ..)) = open_blob(account, &blob) else { return Ok(false) };
    if !key_has_to_go(outcome) {
        return Ok(false);
    }
    PROOFS.forget(account);
    delete_key(account).map(|()| true)
}

fn log_len(op: &str, n: usize) {
    // Matches the no-secrets-in-logs contract: length only.
    eprintln!("cb: keychain {op} bytes={n}");
}

/// Is there a saved identity to restore, without unlocking it? The wrapped
/// blob's presence is the whole answer here — no Keystore round-trip, so no
/// biometric prompt. Mirrors the Apple probe the launch path uses. A file
/// system that gives no answer counts as "yes": Welcome must not offer a new
/// wallet as if there were none.
pub fn identity_exists(account: &str) -> bool {
    crate::trace::call();
    blob_path(account).try_exists().unwrap_or(true)
}

/// [`identity_exists`], which also says when there was no answer: from the file
/// system, or because there is no data directory to look in.
pub fn item_present(account: &str) -> Result<bool, String> {
    crate::trace::call();
    store_path(account)?.try_exists().map_err(|e| e.kind().to_string())
}

/// Does the saved item open, now and without a prompt, and is it the secret the
/// caller holds (`same` compares it)? Only `Ok(true)` lets the caller drop its
/// copy, which may be the last one. The file being there is not enough: its key
/// can be gone.
///
/// It reads and decrypts, on a worker of the caller; the text is wiped here.
/// That shows no prompt, because the key is not auth-bound (top of this file).
/// While the phone is locked a key that needs it unlocked gives [`KEY_LOCKED`]. The
/// power button locks it before the app hears that it was left, so then, and only
/// then, a store or load of this process from before counts instead, if the phone
/// says it is locked and the file and its key are still there (`super::proof` has
/// the table). Without that it is an error like any other: the caller keeps its copy.
/// Refused on a phone that says it is not locked, it is read once more.
///
/// FOR AN AUTH-BOUND KEY: this decrypt then fails with
/// `UserNotAuthenticatedException`, so every copy would be kept. The question becomes
/// whether `Cipher.init` finds a usable key. `KeyPermanentlyInvalidatedException`
/// or a key that is not found means the item can never be opened again: the
/// answer must stay an error (keep). Only `UserNotAuthenticatedException` may
/// count as "still there", and whether that is enough without comparing the text has to
/// be decided then. Never show a prompt from here.
pub fn saved_item_is(account: &str, same: &mut dyn FnMut(SavedItem) -> bool) -> Result<bool, String> {
    PROOFS.check(
        account,
        same,
        || read_item(account, true),
        phone_is_locked,
        || std::fs::read(blob_path(account)).ok(),
        || look_for_key(account),
    )
}

/// Does the OS report the seed's key as kept in software, with no secure
/// hardware behind it (audit M2's downgrade warning in Settings)? False until
/// a store or load in this process has read the level, and for a level that
/// was not reported. An atomic read, no Keystore call: this runs on every
/// activate, boot included.
pub fn protection_degraded() -> bool {
    SEED_LEVEL.degraded()
}

/// Where the OS reports the seed's key is kept, as last read by a store or
/// load in this process (`Unknown` before one). No Keystore call.
pub fn seed_security_level() -> SecurityLevel {
    SEED_LEVEL.get()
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
// module doc) and is already device-bound (AndroidKeyStore keys
// never leave the device, and `is_synced` is always false — no Google
// backup path this needs to opt out of). Reusing it under a DISTINCT
// account namespace (`rpc-creds-<network>`, never `identity-key`) gives
// the same posture the Apple side hand-builds, for free.

fn rpc_account(network: &str) -> String {
    format!("rpc-creds-{network}")
}

pub fn store_rpc_creds(network: &str, login: &super::RpcLogin) -> Result<(), String> {
    crate::trace::call();
    store_secret_protected(&rpc_account(network), &super::encode_rpc_creds(login), false)
}

pub fn load_rpc_creds(network: &str) -> Result<Option<super::RpcLogin>, String> {
    crate::trace::call();
    // A lost key behaves like "no stored credentials" (the load already
    // logged `cb: keystore key-lost account=rpc`): the user retypes them and
    // the next store creates a new key. These are network credentials, not
    // key material, so there is nothing to recover.
    match load_secret_protected(&rpc_account(network), "") {
        Err(e) if is_key_lost(&e) => Ok(None),
        r => Ok(r?.and_then(|v| super::decode_rpc_creds(&v))),
    }
}

pub fn delete_rpc_creds(network: &str) -> Result<(), String> {
    crate::trace::call();
    delete_secret(&rpc_account(network))
}
