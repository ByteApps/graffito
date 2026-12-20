//! A "Restore saved key" worker that panics still answers: Welcome's busy
//! state ends only when `OnboardingView::welcome_answers` rises, so a worker
//! that died without posting left Welcome disabled until the app was killed.
//! The real action is dispatched through a running driver; the panic comes
//! from the `fail_restore_read` seam, before any keychain read. One test in
//! this binary (the driver is one-per-process).
#![cfg(feature = "app")]

use graffito_shell::app::boot::BootOptions;
use graffito_shell::app::driver::{Driver, DriverOptions, KEYCHAIN_WORKER_FAILED};
use graffito_shell::{Action, OnboardingAction, Route, TestHost, TermsAction, Views};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn wait(what: &str, cond: impl Fn() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while !cond() {
        assert!(std::time::Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_panicking_restore_worker_answers_once_with_the_generic_failure() {
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    // The env switch alone is ignored without test hooks (`--release`):
    // force the memory backend and check it, before any keychain call.
    graffito_shell::app::test_keychain::force_memory_keychain();
    assert!(graffito_shell::app::test_keychain::memory_keychain_forced(), "the memory keychain must be active");
    std::env::remove_var("APP_KEY");
    std::env::remove_var("APP_DATA_DIR");
    let dir = std::env::temp_dir().join(format!("graffito-restore-panic-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let latest: Arc<Mutex<Arc<Views>>> = Arc::new(Mutex::new(Arc::new(Views::default())));
    let l2 = latest.clone();
    let on_change: graffito_shell::app::driver::OnChange =
        Arc::new(move |_old, new, _applied| *l2.lock().unwrap() = Arc::new(new.clone()));
    let opts = DriverOptions {
        boot: BootOptions { data_dir: Some(dir.clone()), network: Some("regtest".into()), ..Default::default() },
        offline: true,
        fail_restore_read: true,
        ..Default::default()
    };
    let d = Driver::start(Arc::new(TestHost::new()), opts, on_change, Arc::new(|| {})).expect("start");
    let view = || latest.lock().unwrap().clone();

    wait("terms", || view().ui.screen == Route::Terms);
    d.dispatch(Action::Terms(TermsAction::AcceptTerms));
    wait("welcome", || view().ui.screen == Route::Onboarding && !view().onboarding.create_guard_pending);

    let before = view().onboarding.welcome_answers;
    d.dispatch(Action::Onboarding(OnboardingAction::RestoreSavedKey));
    wait("the restore answered", || view().onboarding.welcome_answers > before);

    // Nothing else is in flight: one round trip through the actor, then the
    // counter is still exactly one higher and the driver is still serving.
    let (tx, rx) = channel();
    assert!(d.call_on_actor(Box::new(move |_, _| {
        let _ = tx.send(());
    })));
    rx.recv_timeout(Duration::from_secs(30)).expect("actor round trip");
    let v = d.views();
    assert_eq!(v.onboarding.welcome_answers, before + 1, "one answer for one restore");
    assert!(d.is_alive() && !d.has_failed(), "the panic stayed on the worker");
    // The generic keychain-error status, never the panic payload.
    assert_eq!(v.ui.status.as_str(), format!("keychain: {KEYCHAIN_WORKER_FAILED}"));
    assert_eq!(v.ui.screen, Route::Onboarding);
    assert!(!v.onboarding.key_lost, "a panic is not a lost key");

    d.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
