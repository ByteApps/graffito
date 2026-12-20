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
    android_log::redirect_stdio_to_logcat();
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

/// Test hooks only (absent from every other build, so no production
/// surface): JNI entry for the instrumented `KeystoreFaultClassifierTest`'s
/// `nativeClassify(Throwable): String`. Runs the keystore backend's
/// exception classifier on a REAL Java throwable and returns the load outcome
/// it leads to (`"key-lost:invalidated"`, `"failed"`, ...), so a misspelt
/// exception class constant cannot silently read as "other".
#[cfg(all(target_os = "android", feature = "test-hooks"))]
#[no_mangle]
pub extern "system" fn Java_com_byteapps_graffito_KeystoreFaultClassifierTest_nativeClassify<'l>(
    mut env: jni::JNIEnv<'l>,
    _class: jni::objects::JClass<'l>,
    throwable: jni::objects::JObject<'l>,
) -> jni::sys::jstring {
    let out = graffito_platform::keychain::test_classify_throwable(&mut env, &throwable);
    match env.new_string(out) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(test)]
mod shell_tests {
    use super::*;
    use graffito_shell::{AccountPickerAction, Action, ComposeAction, HomeAction, ImportFeedbackKind, Modal, OnboardingAction, Route, Secret, UiAction, ViewInput};
    use std::sync::mpsc::{channel, Sender};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    struct Collect(Mutex<Sender<Vec<ViewSection>>>);
    impl AppListener for Collect {
        fn changed(&self, sections: Vec<ViewSection>) {
            let _ = self.0.lock().unwrap().send(sections);
        }
    }

    fn listen(app: &GraffitoApp) -> std::sync::mpsc::Receiver<Vec<ViewSection>> {
        let (tx, rx) = channel();
        app.subscribe(Arc::new(Collect(Mutex::new(tx))));
        rx
    }

    #[test]
    fn onboarding_mockup_fixtures_carry_the_new_fields_over_the_bridge() {
        let a = GraffitoApp::new_fixture("onboarding-saved-key".into()).unwrap();
        assert!(a.onboarding().saved_key_present);
        assert_eq!(a.route(), Route::Onboarding);
        assert!(a.onboarding().create_replaces_saved, "a saved key: a create replaces it");
        assert_eq!(a.onboarding().create_replace_title, graffito_shell::copy::SAVED_WALLET_REPLACE_TITLE);
        assert_eq!(a.onboarding().create_replace_warning, graffito_shell::copy::SAVED_WALLET_REPLACE_WARNING);
        let none = GraffitoApp::new_fixture("onboarding".into()).unwrap().onboarding();
        assert!(!none.create_replaces_saved && none.create_replace_warning.is_empty());
        assert!(!GraffitoApp::new_fixture("onboarding".into()).unwrap().onboarding().saved_key_present);
        let o = GraffitoApp::new_fixture("onboarding-key-lost".into()).unwrap().onboarding();
        assert!(o.key_lost && !o.saved_key_present);
        assert_eq!(o.key_lost_title, graffito_shell::copy::KEYSTORE_KEY_LOST_TITLE);
        assert_eq!(o.key_lost_body, graffito_shell::copy::KEYSTORE_KEY_LOST_BODY);
        assert_eq!(o.key_lost_replace_warning, graffito_shell::copy::KEYSTORE_KEY_LOST_REPLACE_WARNING);
        let busy = GraffitoApp::new_fixture("onboarding-busy".into()).unwrap();
        assert_eq!(busy.route(), Route::Onboarding);
        assert!(busy.onboarding().welcome_busy && busy.onboarding().saved_key_present);
        for name in ["onboarding", "onboarding-saved-key", "onboarding-key-lost"] {
            assert!(!GraffitoApp::new_fixture(name.into()).unwrap().onboarding().welcome_busy, "{name}");
        }
        assert!(o.create_replaces_saved);
        assert_eq!(o.create_replace_warning, graffito_shell::copy::KEYSTORE_KEY_LOST_REPLACE_WARNING, "key-lost keeps its wording");
        assert!(!GraffitoApp::new_fixture("onboarding".into()).unwrap().onboarding().key_lost);

        let q = GraffitoApp::new_fixture("quiz".into()).unwrap().quiz();
        assert_eq!(q.quiz_positions, vec![3, 7, 11]);
        assert!(!q.quiz_prompt.is_empty() && q.quiz_wrong_positions.is_empty());
        let q = GraffitoApp::new_fixture("quiz-one-wrong".into()).unwrap().quiz();
        assert_eq!(q.quiz_wrong_positions, vec![7]);
        assert_eq!(q.quiz_positions, vec![3, 7, 11]);

        let k = GraffitoApp::new_fixture("import-key-valid".into()).unwrap().import_key();
        assert!(k.import_ready);
        assert_eq!(k.import_feedback_kind, ImportFeedbackKind::Valid("12-word recovery phrase".into()));
        let k = GraffitoApp::new_fixture("import-key-invalid".into()).unwrap().import_key();
        assert!(!k.import_ready && matches!(k.import_feedback_kind, ImportFeedbackKind::Invalid(_)));
        let k = GraffitoApp::new_fixture("import-key-incomplete".into()).unwrap().import_key();
        assert!(!k.import_ready && k.import_feedback_kind == ImportFeedbackKind::Incomplete("3 of 12 words".into()));
        let k = GraffitoApp::new_fixture("import-key".into()).unwrap().import_key();
        assert!(!k.import_ready && k.import_feedback_kind == ImportFeedbackKind::Empty);

        let p = GraffitoApp::new_fixture("account-picker-switch".into()).unwrap().account_picker();
        assert_eq!(p.accounts.len(), 10);
        assert!(p.accounts_can_load_more && !p.accounts_loading);
        let p = GraffitoApp::new_fixture("account-picker-loading".into()).unwrap().account_picker();
        assert!(p.accounts_loading);
    }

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
    fn every_fixture_loads_and_every_getter_equals_the_shell_view() {
        let names = fixture_names();
        // The bridge lists exactly the shell's fixtures, each once (no typed count to bump).
        assert_eq!(names.len(), graffito_shell::fixture_names().len());
        assert_eq!(names.iter().map(String::as_str).collect::<Vec<_>>(), graffito_shell::fixture_names());
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), names.len(), "duplicate fixture name");
        for name in names {
            let app = GraffitoApp::new_fixture(name.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
            let v = graffito_shell::fixture(&name).unwrap();
            assert_eq!(app.ui(), v.ui, "{name}: ui");
            assert_eq!(app.modals(), v.modals, "{name}: modals");
            assert_eq!(app.info(), v.info, "{name}: info");
            assert_eq!(app.terms(), v.terms, "{name}: terms");
            assert_eq!(app.settings(), v.settings, "{name}: settings");
            assert_eq!(app.backup_words(), v.backup_words, "{name}: backup_words");
            assert_eq!(app.import_key(), v.import_key, "{name}: import_key");
            assert_eq!(app.quiz(), v.quiz, "{name}: quiz");
            assert_eq!(app.home(), v.home, "{name}: home");
            assert_eq!(app.note(), v.note, "{name}: note");
            assert_eq!(app.compose(), v.compose, "{name}: compose");
            assert_eq!(app.change(), v.change, "{name}: change");
            assert_eq!(app.pay_from(), v.pay_from, "{name}: pay_from");
            assert_eq!(app.sweep(), v.sweep, "{name}: sweep");
            assert_eq!(app.funding_wallet_screen(), v.funding_wallet_screen, "{name}: funding_wallet_screen");
            assert_eq!(app.export_psbt(), v.export_psbt, "{name}: export_psbt");
            assert_eq!(app.confirm(), v.confirm, "{name}: confirm");
            assert_eq!(app.coins(), v.coins, "{name}: coins");
            assert_eq!(app.account_picker(), v.account_picker, "{name}: account_picker");
            assert_eq!(app.public_keys(), v.public_keys, "{name}: public_keys");
            assert_eq!(app.private_keys(), v.private_keys, "{name}: private_keys");
            assert_eq!(app.quantum_keys(), v.quantum_keys, "{name}: quantum_keys");
            assert_eq!(app.activity(), v.activity, "{name}: activity");
            assert_eq!(app.onboarding(), v.onboarding, "{name}: onboarding");
            assert_eq!(app.dice(), v.dice, "{name}: dice");
            assert_eq!(app.entropy_source(), v.entropy_source, "{name}: entropy_source");
            assert_eq!(app.contacts(), v.contacts, "{name}: contacts");
            assert_eq!(app.funding_wallets(), v.funding_wallets, "{name}: funding_wallets");
            assert_eq!(app.import_signed_psbt(), v.import_signed_psbt, "{name}: import_signed_psbt");
            assert_eq!(app.notebooks(), v.notebooks, "{name}: notebooks");
            assert_eq!(app.route(), v.ui.screen);
            assert_eq!(app.open_modals(), graffito_shell::open_modals(&v), "{name}");
            assert!(app.dispatched().is_empty());
        }
    }

    #[test]
    fn accessibility_ids_match_the_shell() {
        assert_eq!(accessibility_ids(), graffito_shell::accessibility_ids());
        assert!(accessibility_ids().iter().any(|i| i == "screen.home"));
    }

    #[test]
    fn fixture_names_match_the_shell() {
        assert_eq!(fixture_names(), graffito_shell::fixture_names().to_vec());
    }

    #[test]
    fn read_path_fields_cross_the_bridge_in_the_new_fixtures() {
        let app = GraffitoApp::new_fixture("home-only-filter".into()).unwrap();
        assert!(app.home().filter_only_mode);
        assert_eq!(app.home().published_seq, 0);
        // Every listed row's `sender_key` is a shown key of the sender sheet
        // (the notebook's own key included): the key is what the filter takes.
        let shown: Vec<String> = app.ui().senders.iter().filter(|s| !s.excluded).map(|s| s.key.clone()).collect();
        assert_eq!(shown.len(), 2);
        assert!(app.ui().notes.iter().all(|n| shown.contains(&n.sender_key)));
        app.load_fixture("note-sent-two-recipients".into()).unwrap();
        let note = app.note();
        assert_eq!(note.note_recipients.len(), 2);
        assert!(note.note_is_own && note.note_is_directed);
        assert_eq!(note.note_status, graffito_shell::NoteStatus::Confirmed);
        assert!(!note.note_bumpable);
        app.load_fixture("note-own-pending".into()).unwrap();
        assert!(app.note().note_bumpable && app.note().note_can_resend);
        app.load_fixture("note-received-unconfirmed".into()).unwrap();
        assert_eq!(app.note().note_status, graffito_shell::NoteStatus::Pending);
        assert_eq!(app.note().note_time_unix, 0);
        app.load_fixture("home-filtered-empty".into()).unwrap();
        assert_eq!(app.home().notes_total, 0);
        assert!(app.ui().notes.is_empty());
        app.load_fixture("activity".into()).unwrap();
        let kinds: Vec<_> = app.ui().activity.iter().map(|a| a.activity_kind).collect();
        assert!(kinds.contains(&graffito_shell::ActivityKind::Sweep));
        assert!(app.ui().activity.iter().any(|a| a.amount_sats < 0));
    }

    #[test]
    fn unknown_fixture_is_an_error() {
        assert_eq!(
            GraffitoApp::new_fixture("nope".into()).err(),
            Some(GraffitoError::UnknownFixture { name: "nope".into() })
        );
        let app = GraffitoApp::new_fixture("home".into()).unwrap();
        assert_eq!(app.load_fixture("nope".into()), Err(GraffitoError::UnknownFixture { name: "nope".into() }));
        assert_eq!(app.route(), Route::Home, "a failed load changes nothing");
    }

    #[test]
    fn contract_version_is_the_shell_constant() {
        assert_eq!(contract_version(), graffito_shell::CONTRACT_VERSION);
        assert_eq!(contract_version(), 1);
    }

    #[test]
    fn dispatch_records_in_order() {
        let app = GraffitoApp::new_fixture("home".into()).unwrap();
        let sent = vec![
            Action::Home(HomeAction::ComposeOpen),
            Action::Compose(ComposeAction::SetFeeTier(2)),
            Action::Home(HomeAction::OpenNote("n1".into())),
            Action::Ui(UiAction::CopyText("backup-words".into(), "abandon ability".into())),
        ];
        for a in &sent {
            app.dispatch(a.clone());
        }
        assert_eq!(app.dispatched(), sent);
        // Recording alone changes no view.
        assert_eq!(app.route(), Route::Home);
    }

    #[test]
    fn load_fixture_notifies_exactly_the_changed_sections() {
        let app = GraffitoApp::new_fixture("home".into()).unwrap();
        let rx = listen(&app);
        let (a, b) = (graffito_shell::fixture("home").unwrap(), graffito_shell::fixture("compose").unwrap());
        let expected = diff_sections(&a, &b);
        assert!(expected.contains(&ViewSection::Ui) && !expected.is_empty());
        app.load_fixture("compose".into()).unwrap();
        let got = rx.recv_timeout(Duration::from_secs(5)).expect("no notification");
        assert_eq!(got, expected);
        assert_eq!(app.route(), Route::Compose);
        // Loading the same fixture again changes nothing: no notification.
        app.load_fixture("compose".into()).unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn sections_cover_every_view_and_only_differing_ones() {
        let base = graffito_shell::Views::default();
        assert!(diff_sections(&base, &base).is_empty());
        let mut v = base.clone();
        v.home.notes_total = 9;
        v.sweep.sweep_rate_text = "7".into();
        assert_eq!(diff_sections(&base, &v), vec![ViewSection::Home, ViewSection::Sweep]);
    }

    #[test]
    fn nav_back_applies_the_pure_step_and_notifies_only_ui() {
        let app = GraffitoApp::new_fixture("modal-reset-confirm".into()).unwrap();
        assert_eq!(app.open_modals(), vec![Modal::ResetConfirm]);
        let rx = listen(&app);
        app.dispatch(Action::Ui(UiAction::NavBack));
        let got = rx.recv_timeout(Duration::from_secs(5)).expect("no notification");
        assert_eq!(got, vec![ViewSection::Ui]);
        assert!(app.open_modals().is_empty());
        assert_eq!(app.dispatched(), vec![Action::Ui(UiAction::NavBack)]);
    }

    #[test]
    fn listener_runs_off_the_callers_stack_and_may_call_back_in() {
        struct Reentrant {
            app: Mutex<Option<Arc<GraffitoApp>>>,
            tx: Mutex<Sender<(std::thread::ThreadId, Route, usize)>>,
        }
        impl AppListener for Reentrant {
            fn changed(&self, _sections: Vec<ViewSection>) {
                let app = self.app.lock().unwrap().clone().unwrap();
                // Each of these takes the state lock (and one adds a listener):
                // a callback made under the lock would deadlock here.
                let route = app.route();
                app.dispatch(Action::Ui(UiAction::Refresh));
                app.subscribe(Arc::new(Collect(Mutex::new(channel().0))));
                let n = app.dispatched().len();
                let _ = self.tx.lock().unwrap().send((std::thread::current().id(), route, n));
            }
        }
        let app = GraffitoApp::new_fixture("home".into()).unwrap();
        let (tx, rx) = channel();
        let l = Arc::new(Reentrant { app: Mutex::new(Some(Arc::clone(&app))), tx: Mutex::new(tx) });
        app.subscribe(l.clone());
        app.load_fixture("settings".into()).unwrap();
        let (tid, route, n) = rx.recv_timeout(Duration::from_secs(5)).expect("listener deadlocked or never called");
        assert_ne!(tid, std::thread::current().id());
        assert_eq!(route, Route::Settings);
        assert_eq!(n, 1);
        *l.app.lock().unwrap() = None; // break the Arc cycle
    }

    #[test]
    fn app_is_send_and_sync() {
        fn is<T: Send + Sync>() {}
        is::<GraffitoApp>();
    }

    #[test]
    fn dispatch_from_many_threads_loses_nothing() {
        let app = GraffitoApp::new_fixture("home".into()).unwrap();
        let hs: Vec<_> = (0..8)
            .map(|_| {
                let app = Arc::clone(&app);
                std::thread::spawn(move || {
                    for _ in 0..25 {
                        app.dispatch(Action::Ui(UiAction::Refresh));
                    }
                })
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(app.dispatched().len(), 200);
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
