//! UniFFI bridge. One app object (`app.rs`), one `dispatch(Action)`, one
//! change callback, one snapshot getter per shell view. The shell types
//! themselves cross as UniFFI types (graffito-shell, feature `uniffi`).
//! Contract: `docs/plans/native-ui-contracts.md`.

uniffi::setup_scaffolding!();

mod app;
#[cfg(target_os = "android")]
mod android_log;
pub use app::*;
mod real;
pub use real::*;
mod scan;
pub use scan::*;

/// Crate version plus the bridge name.
#[uniffi::export]
pub fn bridge_version() -> String {
    format!("{} graffito-ffi", env!("CARGO_PKG_VERSION"))
}

/// The accessibility identifiers every front end sets and every flow spec
/// names (sorted; `<n>` / `<key>` mark row patterns). Generated from the
/// shell, see `graffito_shell::ids`.
#[uniffi::export]
pub fn accessibility_ids() -> Vec<String> {
    graffito_shell::accessibility_ids()
}

#[cfg(test)]
mod real_tests;
#[cfg(test)]
mod scan_tests;
#[cfg(test)]
mod shell_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::Duration;

    struct Probe(Mutex<Sender<std::thread::ThreadId>>);
    impl DemoListener for Probe {
        fn changed(&self) {
            let _ = self.0.lock().unwrap().send(thread::current().id());
        }
    }

    fn wait(app: &GraffitoApp, action: DemoAction) {
        let (tx, rx) = channel();
        app.subscribe_demo(Arc::new(Probe(Mutex::new(tx))));
        app.dispatch_demo(action);
        let tid = rx.recv_timeout(Duration::from_secs(5)).expect("changed not called");
        assert_ne!(tid, thread::current().id(), "callback must come from a Rust thread");
    }

    #[test]
    fn actions_apply_in_order() {
        let app = GraffitoApp::new();
        let (tx, rx) = channel();
        app.subscribe_demo(Arc::new(Probe(Mutex::new(tx))));
        for n in 1..=200usize {
            app.dispatch_demo(DemoAction::SetText { text: "a".repeat(n) });
        }
        app.dispatch_demo(DemoAction::SetText { text: "hello".into() });
        for _ in 0..201 {
            rx.recv_timeout(Duration::from_secs(30)).expect("missing notification");
        }
        let d = app.demo();
        assert_eq!(d.text_len, 5);
        assert_eq!(d.detected_format, "unrecognized");
    }

    #[test]
    fn debug_redacts_text() {
        let a = DemoAction::SetText { text: "secretwords".into() };
        let s = format!("{a:?}");
        assert!(!s.contains("secretwords") && s.contains("11"));
    }

    #[test]
    fn version_names_bridge() {
        assert!(bridge_version().ends_with("graffito-ffi"));
    }

    #[test]
    fn increment_notifies_listener() {
        let app = GraffitoApp::new();
        wait(&app, DemoAction::Increment);
        assert_eq!(app.demo().counter, 1);
    }

    #[test]
    fn mnemonic_is_detected() {
        let app = GraffitoApp::new();
        let words = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        wait(&app, DemoAction::SetText { text: words.into() });
        let d = app.demo();
        assert_eq!(d.detected_format, "mnemonic");
        assert_eq!(d.text_len, words.len() as u32);
    }

    #[test]
    fn junk_is_unrecognized() {
        let app = GraffitoApp::new();
        wait(&app, DemoAction::SetText { text: "hello".into() });
        assert_eq!(app.demo().detected_format, "unrecognized");
    }

    /// `test_hooks_enabled()` mirrors the Cargo feature exactly. The
    /// guarantee about shipped artifacts is checked on the built `.so`
    /// (marker scan in `scripts/build-bridge.sh` and the Gradle release
    /// guard), not here.
    #[test]
    fn test_hooks_flag_matches_feature() {
        assert_eq!(test_hooks_enabled(), cfg!(feature = "test-hooks"));
    }

    /// Hooks never act on a host build, whatever the feature set.
    #[test]
    fn hooks_inert_on_host() {
        assert!(storage_probe().is_none());
        assert!(!storage_round_trip("bridge-test-host".into()));
        assert!(!storage_round_trip("identity-key".into()));
    }

    #[cfg(feature = "test-hooks")]
    #[test]
    fn marker_present_with_feature() {
        assert_eq!(&GRAFFITO_FFI_TEST_HOOKS_MARKER[..], b"graffito-ffi:test-hooks=on\0");
    }

    #[test]
    fn round_trip_account_names() {
        assert!(is_test_account("bridge-test-a"));
        assert!(is_test_account("bridge-test-roundtrip-1"));
        for bad in [
            "", "identity-key", "identity_key", "bridge-test-", "bridge-test",
            "bridge_test_a", "Bridge-test-a", "bridge-test-../x", "bridge-test-a/b",
            "xbridge-test-a", "bridge-test-a b", "bridge-probe",
        ] {
            assert!(!is_test_account(bad), "{bad:?} must be rejected");
        }
    }
}

/// Present in the library only when built with `test-hooks`. `#[used]` +
/// `#[no_mangle]` keep it through release optimisation and `strip = true`;
/// `scripts/build-bridge.sh` and the Android release guard scan the `.so`
/// for these bytes.
#[cfg(feature = "test-hooks")]
#[used]
#[no_mangle]
pub static GRAFFITO_FFI_TEST_HOOKS_MARKER: [u8; 27] = *b"graffito-ffi:test-hooks=on\0";

/// Accounts [`storage_round_trip`] may touch: the reserved prefix
/// `bridge-test-` plus a non-empty lowercase alphanumeric/`-` suffix. Real
/// accounts (`identity-key`, and its `identity_key` alias on disk) never
/// match.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn is_test_account(account: &str) -> bool {
    match account.strip_prefix("bridge-test-") {
        Some(rest) => {
            !rest.is_empty()
                && rest.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        }
        None => false,
    }
}

// --- Platform storage (Android keystore through graffito-platform) ---------

/// Where the keystore backend keeps things, for the host's tests.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct StorageProbe {
    /// App-private data directory the backend is registered with.
    pub data_dir: String,
    /// Wrapped-blob path for the probe account.
    pub blob_path: String,
    /// AndroidKeyStore alias for the probe account.
    pub keystore_alias: String,
}

/// Account used by [`storage_probe`]; never a real identity account.
const PROBE_ACCOUNT: &str = "bridge-probe";

/// Whether this build of the bridge was compiled with the `test-hooks`
/// feature. Only that feature counts (not debug assertions), so a default
/// `scripts/build-bridge.sh --android` build reports `false`.
#[uniffi::export]
pub fn test_hooks_enabled() -> bool {
    cfg!(feature = "test-hooks")
}

/// Test-hook only (the `test-hooks` feature): `None` elsewhere, including
/// non-Android hosts and default builds.
#[uniffi::export]
pub fn storage_probe() -> Option<StorageProbe> {
    #[cfg(target_os = "android")]
    {
        if test_hooks_enabled() {
            let data_dir = graffito_platform::android::data_dir()?;
            return Some(StorageProbe {
                data_dir: data_dir.to_string_lossy().into_owned(),
                blob_path: graffito_platform::keychain::blob_path(PROBE_ACCOUNT)
                    .to_string_lossy()
                    .into_owned(),
                keystore_alias: graffito_platform::keychain::alias(PROBE_ACCOUNT),
            });
        }
    }
    let _ = PROBE_ACCOUNT;
    None
}

/// Test-hook only: stores a fixed non-secret value under `account` through
/// the real keystore backend's plain (non-gated, no biometric) path, loads
/// it back, deletes it, and reports whether the value survived intact.
/// Only accounts named `bridge-test-<suffix>` are accepted, and only when no
/// blob exists for them yet; anything else returns `false` and touches
/// nothing. `false` when the hooks are off or on a non-Android host.
#[uniffi::export]
pub fn storage_round_trip(account: String) -> bool {
    #[cfg(target_os = "android")]
    {
        use graffito_platform::keychain as kc;
        if !test_hooks_enabled() {
            return false;
        }
        if !is_test_account(&account) || kc::blob_path(&account).exists() {
            return false;
        }
        const VALUE: &str = "graffito-bridge-test-value";
        let ok = kc::store_secret_protected(&account, VALUE, false).is_ok()
            && matches!(kc::load_secret_protected(&account, ""), Ok(Some(v)) if v.as_str() == VALUE);
        let deleted = kc::delete_secret(&account).is_ok();
        return ok && deleted;
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = account;
        false
    }
}

/// The body of a JNI entry point: `f` with the `Env` of the calling thread, and
/// its value as it is. An exception `f` leaves pending is thrown in the Java
/// caller when the entry point returns. A panic is not caught here: it cannot
/// leave an `extern "system"` function, so it ends the process.
#[cfg(target_os = "android")]
fn entry<'l, T>(env: &mut jni::EnvUnowned<'l>, f: impl FnOnce(&mut jni::Env<'l>) -> T) -> T {
    match env.with_env_no_catch(|env| Ok::<T, jni::errors::Error>(f(env))).into_outcome() {
        jni::Outcome::Ok(v) => v,
        jni::Outcome::Err(_) | jni::Outcome::Panic(_) => unreachable!("neither is made above"),
    }
}

/// The text of a Java string; an error when it is null.
#[cfg(target_os = "android")]
fn java_text(env: &jni::Env, s: &jni::objects::JString) -> jni::errors::Result<String> {
    Ok(String::from(s.mutf8_chars(env)?))
}

/// A new Java string to return, or null.
#[cfg(all(target_os = "android", feature = "test-hooks"))]
fn java_string(env: &mut jni::Env, s: impl AsRef<str>) -> jni::sys::jstring {
    env.new_string(s).map_or(std::ptr::null_mut(), |s| s.into_raw())
}

/// JNI entry for `com.byteapps.graffito.NativeBridge.nativeInit(Context)`:
/// populates `ndk_context` (the keystore code's JavaVM + context source) and
/// registers the host handles with graffito-platform. `context` must be the
/// Application context; its `getFilesDir()` is the data directory, the same
/// directory NativeActivity's `internal_data_path()` is in the Slint app.
/// Re-callable.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_NativeBridge_nativeInit(
    mut env: jni::EnvUnowned,
    _class: jni::objects::JClass,
    context: jni::objects::JObject,
) {
    use jni::{jni_sig, jni_str};
    android_log::redirect_stdio_to_logcat();
    let dir = entry(&mut env, |env| {
        use std::sync::Once;
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            let vm = env.get_java_vm().expect("java vm");
            // ndk_context keeps the raw pointers for the process lifetime.
            let ctx_ptr = env.new_global_ref(&context).expect("context global ref").into_raw();
            unsafe {
                ndk_context::initialize_android_context(vm.get_raw().cast(), ctx_ptr.cast());
            }
        });
        // Only looks a class up: no call to Google Play services belongs in here.
        #[cfg(feature = "block-store")]
        graffito_platform::keychain::register_block_store_bridge(env);
        let mut dir = || -> jni::errors::Result<String> {
            let f = env.call_method(&context, jni_str!("getFilesDir"), jni_sig!("()Ljava/io/File;"), &[])?.l()?;
            let p = env.call_method(&f, jni_str!("getAbsolutePath"), jni_sig!("()Ljava/lang/String;"), &[])?.l()?;
            let p = env.cast_local::<jni::objects::JString>(p)?;
            java_text(env, &p)
        };
        dir()
    });
    if let Ok(dir) = dir {
        graffito_platform::android::set_host(graffito_platform::android::HostHandles {
            // No Activity in the native app's Application context; the
            // biometric/secure-window paths report unavailable until the
            // native UI registers one.
            activity: std::ptr::null_mut(),
            data_dir: dir.into(),
        });
    }
}

/// Test hooks only (absent from every other build, so no production
/// surface): JNI entry for the instrumented `KeystoreFaultClassifierTest`'s
/// `nativeClassify(Throwable): String`. Runs the keystore backend's
/// exception classifier on a REAL Java throwable and returns the load outcome
/// it leads to (`"key-lost:invalidated"`, `"failed"`, ...), so a misspelt
/// exception class constant cannot silently read as "other".
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreFaultClassifierTest_nativeClassify<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    throwable: jni::objects::JObject<'l>,
) -> jni::sys::jstring {
    entry(&mut env, |env| {
        let out = graffito_platform::keychain::test_classify_throwable(env, &throwable);
        java_string(env, out)
    })
}

/// Test hooks only: `BlockStoreBridgeTest`'s `nativeCalls(String): String`, every
/// call from Rust to the Kotlin bridge once on a real Block Store: the steps that
/// went wrong, or `""`. Like the backup itself it runs on a worker thread.
#[cfg(all(target_os = "android", feature = "test-hooks", feature = "block-store"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_BlockStoreBridgeTest_nativeCalls<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    material: jni::objects::JString<'l>,
) -> jni::sys::jstring {
    entry(&mut env, |env| {
        let Ok(material) = java_text(env, &material) else { return std::ptr::null_mut() };
        // A bare Rust thread, as the backup worker is: it does not see the app's classes itself.
        let bad = std::thread::spawn(move || graffito_platform::keychain::test_block_store_calls(&material)).join();
        java_string(env, bad.unwrap_or_else(|_| "panicked".into()))
    })
}

/// Test hooks only: JNI entry for the instrumented `KeystoreLevelTest`'s
/// `nativeClassifyGenerate(Throwable): String`, the key-generation
/// classifier on a REAL Java throwable.
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreLevelTest_nativeClassifyGenerate<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    throwable: jni::objects::JObject<'l>,
) -> jni::sys::jstring {
    entry(&mut env, |env| {
        let out = graffito_platform::keychain::test_classify_generate(env, &throwable);
        java_string(env, out)
    })
}

/// Test hooks only: JNI entry for `KeystoreLevelTest`'s
/// `nativeStrongBoxAttempt(String): String`, one StrongBox key generation
/// with no fallback, for `bridge-test-` accounts only.
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreLevelTest_nativeStrongBoxAttempt<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    account: jni::objects::JString<'l>,
) -> jni::sys::jstring {
    entry(&mut env, |env| {
        let Ok(account) = java_text(env, &account) else { return std::ptr::null_mut() };
        let out = graffito_platform::keychain::test_strongbox_attempt(env, &account);
        java_string(env, out)
    })
}

/// Test hooks only: `KeystoreLevelTest`'s `nativeSetFault(String): Boolean`,
/// the keystore fault `bridge-test-` accounts see until it is changed.
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreLevelTest_nativeSetFault<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    word: jni::objects::JString<'l>,
) -> jni::sys::jboolean {
    entry(&mut env, |env| java_text(env, &word).is_ok_and(|word| graffito_platform::keychain::test_fault::set(&word)))
}

/// Test hooks only: `KeystoreLevelTest`'s `nativeTakeProbeBlob(): byte[]`,
/// the probe text as the key that failed its probe sealed it.
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreLevelTest_nativeTakeProbeBlob<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
) -> jni::sys::jbyteArray {
    entry(&mut env, |env| {
        let blob = graffito_platform::keychain::test_fault::take_probe_blob();
        env.byte_array_from_slice(&blob).map_or(std::ptr::null_mut(), |a| a.into_raw())
    })
}

/// Test hooks only: `KeystoreLevelTest`'s `nativeWipeBytes(byte[],
/// Throwable?)`, the wipe of a Java array that held a secret. A throwable is
/// pending during the wipe and must reach the caller.
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreLevelTest_nativeWipeBytes<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    array: jni::objects::JByteArray<'l>,
    pending: jni::objects::JThrowable<'l>,
) {
    entry(&mut env, |env| graffito_platform::keychain::test_wipe_java_bytes(env, &array, pending));
}

/// Test hooks only: `KeystoreLevelTest`'s `nativeStore(String, String):
/// Boolean`, the real store, for `bridge-test-` accounts only. Unlike
/// [`storage_round_trip`] it stores over what is there and leaves the result.
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreLevelTest_nativeStore<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    account: jni::objects::JString<'l>,
    value: jni::objects::JString<'l>,
) -> jni::sys::jboolean {
    entry(&mut env, |env| {
        let (Ok(account), Ok(value)) = (java_text(env, &account), java_text(env, &value)) else { return false };
        is_test_account(&account)
            && graffito_platform::keychain::store_secret_protected(&account, &value, false).is_ok()
    })
}

/// Test hooks only: `KeystoreLevelTest`'s `nativeStoreAnswer(String, String):
/// String`, the same store, which says `"ok"` or the error's word.
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreLevelTest_nativeStoreAnswer<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    account: jni::objects::JString<'l>,
    value: jni::objects::JString<'l>,
) -> jni::sys::jstring {
    use graffito_platform::keychain as kc;
    entry(&mut env, |env| {
        let account = java_text(env, &account).unwrap_or_default();
        let value = java_text(env, &value).unwrap_or_default();
        let out = match is_test_account(&account) {
            true => kc::store_secret_protected(&account, &value, false).map_or_else(|e| kc::test_error_word(&e), |()| "ok"),
            false => "refused",
        };
        java_string(env, out)
    })
}

/// Test hooks only: `KeystoreLevelTest`'s `nativeLoad(String): String`, the
/// real load of a `bridge-test-` account: `"ok:<value>"`, `"not-found"` or
/// the error's word.
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreLevelTest_nativeLoad<'l>(
    mut env: jni::EnvUnowned<'l>,
    _class: jni::objects::JClass<'l>,
    account: jni::objects::JString<'l>,
) -> jni::sys::jstring {
    use graffito_platform::keychain as kc;
    entry(&mut env, |env| {
        let account = java_text(env, &account).unwrap_or_default();
        let out = if is_test_account(&account) {
            match kc::load_secret_protected(&account, "") {
                Ok(Some(v)) => format!("ok:{}", v.as_str()),
                Ok(None) => "not-found".into(),
                Err(e) => kc::test_error_word(&e).into(),
            }
        } else {
            "refused".into()
        };
        java_string(env, out)
    })
}

#[cfg(test)]
mod secret_log_tests {
    use super::*;
    use graffito_shell::{AccountPickerAction, Action, ComposeAction, OnboardingAction, Secret, UiAction, ViewInput};

    #[test]
    fn new_actions_and_secret_input_are_accepted_in_fixture_mode() {
        let a = GraffitoApp::new_fixture("onboarding".into()).unwrap();
        a.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(24)));
        a.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDice(12)));
        a.set_input(ViewInput::EntropySalt(Secret::from("invented")));
        a.dispatch(Action::Onboarding(OnboardingAction::DoorCreateWithSalt(18)));
        a.dispatch(Action::AccountPicker(AccountPickerAction::ShowMoreAccounts));
        let log = a.dispatched();
        assert_eq!(log.len(), 4);
        assert_eq!(log[3], Action::AccountPicker(AccountPickerAction::ShowMoreAccounts));
        assert!(!format!("{log:?}").contains("invented"));
    }

    #[test]
    fn a_plain_app_never_records_dispatched_actions() {
        let app = GraffitoApp::new();
        app.dispatch(Action::Compose(ComposeAction::PqPassphraseChanged("hunter2hunter2".into())));
        app.dispatch(Action::Ui(UiAction::NavBack));
        assert!(app.dispatched().is_empty());
        // load_fixture does not turn recording on.
        app.load_fixture("home".into()).unwrap();
        app.dispatch(Action::Ui(UiAction::Refresh));
        assert!(app.dispatched().is_empty());
    }

    #[test]
    fn the_dispatch_log_keeps_the_newest_256_and_can_be_cleared() {
        let app = GraffitoApp::new_fixture("home".into()).unwrap();
        for i in 0..(DISPATCH_LOG_CAP as i32 + 44) {
            app.dispatch(Action::Ui(UiAction::DiceRoll(i)));
        }
        let log = app.dispatched();
        assert_eq!(log.len(), DISPATCH_LOG_CAP);
        assert_eq!(log[0], Action::Ui(UiAction::DiceRoll(44)));
        assert_eq!(log[DISPATCH_LOG_CAP - 1], Action::Ui(UiAction::DiceRoll(DISPATCH_LOG_CAP as i32 + 43)));
        app.clear_dispatched();
        assert!(app.dispatched().is_empty());
        app.dispatch(Action::Ui(UiAction::Refresh));
        assert_eq!(app.dispatched(), vec![Action::Ui(UiAction::Refresh)]);
    }
}
