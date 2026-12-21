//! Welcome busy through a real driver (cell `restore × busy (restore)` of the
//! "Welcome busy" table, `docs/plans/native-ui-contracts.md`): a second
//! "Continue with saved key" tap while the first one's keychain read is in
//! flight starts no second read; it is answered at once, with a status, as
//! a refusal (a client that does not read `welcome_busy` yet must not see a
//! dead button). The actor is parked
//! while both taps are queued, so the second is handled before the first
//! read can answer (a worker's answer only reaches the actor through the
//! same queue, behind both actions). The read is the `fail_restore_read`
//! seam, which answers at once without touching the keychain, so every
//! started read shows as one answer. Answers alone cannot tell a refusal
//! from a second read (both are +1), so the test also counts the reads: the
//! seam panics with a fixed message, and a panic hook (which runs for
//! caught panics too) counts it. Two taps: two answers, one read, and the
//! refusal's own snapshot carries `copy::WELCOME_BUSY_STATUS`. One test in this binary (the driver is
//! one-per-process).
#![cfg(feature = "app")]

use graffito_shell::app::boot::BootOptions;
use graffito_shell::app::driver::{Driver, DriverOptions};
use graffito_shell::{Action, OnboardingAction, Route, TermsAction, TestHost, Views};
use std::sync::mpsc::channel;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Keychain reads the `fail_restore_read` seam started (one panic each).
static READS: AtomicUsize = AtomicUsize::new(0);
use std::time::Duration;

fn wait(what: &str, cond: impl Fn() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while !cond() {
        assert!(std::time::Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_second_restore_while_the_first_reads_starts_no_read() {
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    // The env switch alone is ignored without test hooks (`--release`):
    // force the memory backend and check it, before any keychain call.
    graffito_shell::app::test_keychain::force_memory_keychain();
    assert!(graffito_shell::app::test_keychain::memory_keychain_forced(), "the memory keychain must be active");
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if info.to_string().contains("fail_restore_read test seam") {
            READS.fetch_add(1, Ordering::SeqCst);
        } else {
            default_hook(info);
        }
    }));
    std::env::remove_var("APP_KEY");
    std::env::remove_var("APP_DATA_DIR");
    let dir = std::env::temp_dir().join(format!("graffito-restore-busy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let latest: Arc<Mutex<Arc<Views>>> = Arc::new(Mutex::new(Arc::new(Views::default())));
    // Every published (busy, answers) pair, in order, and every status.
    let seen: Arc<Mutex<Vec<(bool, u64)>>> = Arc::new(Mutex::new(Vec::new()));
    let statuses: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let st2 = statuses.clone();
    let (l2, s2) = (latest.clone(), seen.clone());
    let on_change: graffito_shell::app::driver::OnChange = Arc::new(move |_old, new, _applied| {
        s2.lock().unwrap().push((new.onboarding.welcome_busy, new.onboarding.welcome_answers));
        st2.lock().unwrap().push(new.ui.status.clone());
        *l2.lock().unwrap() = Arc::new(new.clone());
    });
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
    assert!(!view().onboarding.welcome_busy, "a new shell is not busy");
    let before = view().onboarding.welcome_answers;
    seen.lock().unwrap().clear();

    // Park the actor, queue two taps, release.
    let (park_tx, park_rx) = channel::<()>();
    assert!(d.call_on_actor(Box::new(move |_, _| {
        let _ = park_rx.recv_timeout(Duration::from_secs(30));
    })));
    d.dispatch(Action::Onboarding(OnboardingAction::RestoreSavedKey));
    d.dispatch(Action::Onboarding(OnboardingAction::RestoreSavedKey));
    park_tx.send(()).unwrap();

    wait("both taps answered", || view().onboarding.welcome_answers >= before + 2);
    // Let a second read, had one started, answer too.
    for _ in 0..3 {
        let (tx, rx) = channel();
        assert!(d.call_on_actor(Box::new(move |_, _| {
            let _ = tx.send(());
        })));
        rx.recv_timeout(Duration::from_secs(30)).expect("actor round trip");
        std::thread::sleep(Duration::from_millis(100));
    }
    let v = d.views();
    assert_eq!(READS.load(Ordering::SeqCst), 1, "two taps, one keychain read");
    assert_eq!(v.onboarding.welcome_answers, before + 2, "two taps: one refusal, one keychain read");
    let statuses = statuses.lock().unwrap().clone();
    assert!(
        statuses.iter().any(|s| s == graffito_shell::copy::WELCOME_BUSY_STATUS),
        "the refused tap said why: {statuses:?}"
    );
    assert!(!v.onboarding.welcome_busy, "the answer ended busy");
    assert_eq!(v.ui.screen, Route::Onboarding);
    let seen = seen.lock().unwrap().clone();
    assert!(seen.contains(&(true, before)), "busy was published while the read ran: {seen:?}");
    assert!(d.is_alive() && !d.has_failed());

    d.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
