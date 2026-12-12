//! UniFFI bridge (M0 spike). Small and coarse on purpose: one app object,
//! one `dispatch(Action)`, one change callback, snapshot getters.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use zeroize::Zeroize;

uniffi::setup_scaffolding!();

/// Crate version plus the bridge name.
#[uniffi::export]
pub fn bridge_version() -> String {
    format!("{} graffito-ffi", env!("CARGO_PKG_VERSION"))
}

#[derive(Clone, uniffi::Enum)]
pub enum Action {
    Increment,
    /// May carry secret key material. UniFFI needs a plain `String` at the
    /// boundary; the worker zeroizes it right after parsing.
    SetText { text: String },
}

/// Redacting `Debug`: never prints the text, only its length.
impl std::fmt::Debug for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Action::Increment => f.write_str("Increment"),
            Action::SetText { text } => write!(f, "SetText {{ text: <redacted, {} bytes> }}", text.len()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DemoView {
    pub counter: u32,
    pub text_len: u32,
    pub detected_format: String,
}

/// Implemented in Swift / Kotlin. Called from a Rust-owned thread.
#[uniffi::export(with_foreign)]
pub trait AppListener: Send + Sync {
    fn changed(&self);
}

#[derive(Default)]
struct State {
    counter: u32,
    text_len: u32,
    detected_format: String,
}

#[derive(uniffi::Object)]
pub struct GraffitoApp {
    state: Arc<Mutex<State>>,
    listeners: Arc<Mutex<Vec<Arc<dyn AppListener>>>>,
    /// Feeds the one worker thread, which applies actions in order. The
    /// worker exits when this sender is dropped with the app.
    tx: Sender<Action>,
}

/// Label the import text using app-core's real parser. The text is never
/// logged or stored. Mnemonic checks are network-independent; xprv is tried
/// on mainnet then testnet.
fn detect_format(text: &str) -> String {
    use notes_core::Network;
    for net in [Network::Mainnet, Network::Testnet4] {
        if let Ok(km) = app_core::identity::parse_key_material(text, net) {
            return km.kind().to_string();
        }
    }
    if text.trim().is_empty() { "empty" } else { "unrecognized" }.to_string()
}

#[uniffi::export]
impl GraffitoApp {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        let state = Arc::new(Mutex::new(State {
            detected_format: "empty".into(),
            ..State::default()
        }));
        let listeners: Arc<Mutex<Vec<Arc<dyn AppListener>>>> = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = channel::<Action>();
        let (w_state, w_listeners) = (Arc::clone(&state), Arc::clone(&listeners));
        thread::spawn(move || {
            // Ends when every sender is dropped (the GraffitoApp is gone).
            for action in rx {
                match action {
                    Action::Increment => w_state.lock().unwrap().counter += 1,
                    Action::SetText { mut text } => {
                        // Parse before taking the lock, then wipe the text.
                        let len = text.chars().count() as u32;
                        let fmt = detect_format(&text);
                        text.zeroize();
                        let mut s = w_state.lock().unwrap();
                        s.text_len = len;
                        s.detected_format = fmt;
                    }
                }
                let snapshot: Vec<_> = w_listeners.lock().unwrap().clone();
                for l in snapshot {
                    l.changed();
                }
            }
        });
        Arc::new(Self { state, listeners, tx })
    }

    /// Returns at once; actions are applied in order on one background
    /// thread, then every listener's `changed()` is called from that thread.
    pub fn dispatch(&self, action: Action) {
        let _ = self.tx.send(action);
    }

    pub fn subscribe(&self, listener: Arc<dyn AppListener>) {
        self.listeners.lock().unwrap().push(listener);
    }

    pub fn demo(&self) -> DemoView {
        let s = self.state.lock().unwrap();
        DemoView {
            counter: s.counter,
            text_len: s.text_len,
            detected_format: s.detected_format.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Sender};
    use std::time::Duration;

    struct Probe(Mutex<Sender<std::thread::ThreadId>>);
    impl AppListener for Probe {
        fn changed(&self) {
            let _ = self.0.lock().unwrap().send(thread::current().id());
        }
    }

    fn wait(app: &GraffitoApp, action: Action) {
        let (tx, rx) = channel();
        app.subscribe(Arc::new(Probe(Mutex::new(tx))));
        app.dispatch(action);
        let tid = rx.recv_timeout(Duration::from_secs(5)).expect("changed not called");
        assert_ne!(tid, thread::current().id(), "callback must come from a Rust thread");
    }

    #[test]
    fn actions_apply_in_order() {
        let app = GraffitoApp::new();
        let (tx, rx) = channel();
        app.subscribe(Arc::new(Probe(Mutex::new(tx))));
        for n in 1..=200usize {
            app.dispatch(Action::SetText { text: "a".repeat(n) });
        }
        app.dispatch(Action::SetText { text: "hello".into() });
        for _ in 0..201 {
            rx.recv_timeout(Duration::from_secs(30)).expect("missing notification");
        }
        let d = app.demo();
        assert_eq!(d.text_len, 5);
        assert_eq!(d.detected_format, "unrecognized");
    }

    #[test]
    fn debug_redacts_text() {
        let a = Action::SetText { text: "secretwords".into() };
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
        wait(&app, Action::Increment);
        assert_eq!(app.demo().counter, 1);
    }

    #[test]
    fn mnemonic_is_detected() {
        let app = GraffitoApp::new();
        let words = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        wait(&app, Action::SetText { text: words.into() });
        let d = app.demo();
        assert_eq!(d.detected_format, "mnemonic");
        assert_eq!(d.text_len, words.len() as u32);
    }

    #[test]
    fn junk_is_unrecognized() {
        let app = GraffitoApp::new();
        wait(&app, Action::SetText { text: "hello".into() });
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
            && matches!(kc::load_secret_protected(&account, ""), Ok(Some(v)) if v == VALUE);
        let deleted = kc::delete_secret(&account).is_ok();
        return ok && deleted;
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = account;
        false
    }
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
    mut env: jni::JNIEnv,
    _class: jni::objects::JClass,
    context: jni::objects::JObject,
) {
    use std::sync::Once;
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let vm = env.get_java_vm().expect("java vm");
        let global = env.new_global_ref(&context).expect("context global ref");
        // ndk_context keeps the raw pointers for the process lifetime.
        let ctx_ptr = global.as_obj().as_raw();
        std::mem::forget(global);
        unsafe {
            ndk_context::initialize_android_context(vm.get_java_vm_pointer().cast(), ctx_ptr.cast());
        }
    });
    let dir = (|| -> jni::errors::Result<String> {
        let f = env.call_method(&context, "getFilesDir", "()Ljava/io/File;", &[])?.l()?;
        let p = env
            .call_method(&f, "getAbsolutePath", "()Ljava/lang/String;", &[])?
            .l()?;
        let js = jni::objects::JString::from(p);
        let s: String = env.get_string(&js)?.into();
        Ok(s)
    })();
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
