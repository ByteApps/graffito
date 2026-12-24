//! Shared body of the two boot-check panic tests (one driver per process,
//! so one test binary per boot branch).

use graffito_shell::app::boot::BootOptions;
use graffito_shell::app::driver::{Driver, DriverOptions};
use graffito_shell::app::{keychain, KEYCHAIN_ACCOUNT};
use graffito_shell::{Action, OnboardingAction, Route, TermsAction, TestHost, Views};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The BIP-39 test vector: throwaway, never a real wallet.
const SAVED: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

fn wait(what: &str, cond: impl Fn() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while !cond() {
        assert!(std::time::Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A saved wallet is in the (memory) keychain, the boot check of it panics:
/// the check still ends, failing closed (the wallet counts as present), a
/// create is refused pending the acknowledgement, and the saved wallet is
/// untouched. Returns the final views for branch-specific checks.
pub fn a_panicked_boot_check_fails_closed(auto_unlock: bool, tag: &str) -> Arc<Views> {
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    // The env switch alone is ignored without test hooks (`--release`):
    // force the memory backend and check it, before any keychain call.
    graffito_shell::app::test_keychain::force_memory_keychain();
    assert!(graffito_shell::app::test_keychain::memory_keychain_forced(), "the memory keychain must be active");
    std::env::remove_var("APP_KEY");
    std::env::remove_var("APP_DATA_DIR");
    let dir = std::env::temp_dir().join(format!("graffito-boot-panic-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    if auto_unlock {
        std::fs::write(dir.join("config.json"), r#"{"auto_unlock": true}"#).unwrap();
    }
    keychain::store_secret_protected(KEYCHAIN_ACCOUNT, SAVED, false).expect("seed the memory keychain");

    let latest: Arc<Mutex<Arc<Views>>> = Arc::new(Mutex::new(Arc::new(Views::default())));
    let l2 = latest.clone();
    let on_change: graffito_shell::app::driver::OnChange =
        Arc::new(move |_old, new, _applied| *l2.lock().unwrap() = Arc::new(new.clone()));
    let opts = DriverOptions {
        boot: BootOptions { data_dir: Some(dir.clone()), network: Some("regtest".into()), ..Default::default() },
        offline: true,
        fail_boot_key_check: true,
        ..Default::default()
    };
    let d = Driver::start(Arc::new(TestHost::new()), opts, on_change, Arc::new(|| {})).expect("start");
    let view = || latest.lock().unwrap().clone();

    wait("terms", || view().ui.screen == Route::Terms);
    d.dispatch(Action::Terms(TermsAction::AcceptTerms));
    // Without an answer from the panicked worker this never clears.
    wait("the boot check ended", || view().ui.screen == Route::Onboarding && !view().onboarding.create_guard_pending);
    let v = d.views();
    assert!(v.onboarding.create_replaces_saved, "fail closed: the saved wallet counts as present");
    assert!(v.onboarding.saved_key_present, "the door stays up for a restore");

    // A create now asks first: refused pending the acknowledgement.
    d.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    let (tx, rx) = channel();
    assert!(d.call_on_actor(Box::new(move |_, _| {
        let _ = tx.send(());
    })));
    rx.recv_timeout(Duration::from_secs(30)).expect("actor round trip");
    let v = d.views();
    assert_eq!(v.ui.screen, Route::Onboarding, "the create was refused");
    assert!(v.onboarding.create_replaces_saved);
    assert!(d.is_alive() && !d.has_failed(), "the panic stayed on the worker");
    // No wallet was replaced. The route assertion above is the real guard:
    // a create that went ahead would only reach the keychain at the end of
    // the backup flow, so this check cannot fail on its own here; it stays
    // as a backstop for a future create that writes earlier.
    assert_eq!(
        keychain::load_secret_protected(KEYCHAIN_ACCOUNT, "").expect("load").as_ref().map(|s| s.as_str()),
        Some(SAVED),
        "the saved wallet is untouched"
    );

    assert_eq!(graffito_shell::app::test_keychain::real_keychain_calls(), 0, "no real keychain call");
    d.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
    v
}
