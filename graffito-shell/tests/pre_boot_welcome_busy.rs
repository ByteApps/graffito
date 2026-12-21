//! Welcome reads busy from the moment `Driver::start` returns until the boot
//! check of the saved wallet answers. Boot runs on the actor thread after
//! `start` returns; a snapshot seeded with `Views::default()` said Welcome was
//! idle in that window, so a client that waited for `welcome_busy == false`
//! tapped at once and was refused (RealModeFlowTest.f02, `door=import`
//! refused with "boot-check"). The first publish's `old` is exactly what a
//! client could read before it, so asserting on it observes the pre-publish
//! window deterministically. One test in this binary (the driver is
//! one-per-process).
#![cfg(feature = "app")]

use graffito_shell::app::boot::BootOptions;
use graffito_shell::app::driver::{Driver, DriverOptions};
use graffito_shell::{Route, TestHost, Views};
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
fn welcome_is_busy_until_the_boot_check_answers() {
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    graffito_shell::app::test_keychain::force_memory_keychain();
    assert!(graffito_shell::app::test_keychain::memory_keychain_forced(), "the memory keychain must be active");
    std::env::remove_var("APP_KEY");
    std::env::remove_var("APP_DATA_DIR");
    let dir = std::env::temp_dir().join(format!("graffito-pre-boot-busy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    // The `old` of the first publish: what a client read before it.
    let first_old: Arc<Mutex<Option<Views>>> = Arc::new(Mutex::new(None));
    let f2 = first_old.clone();
    let on_change: graffito_shell::app::driver::OnChange = Arc::new(move |old, _new, _applied| {
        let mut f = f2.lock().unwrap();
        if f.is_none() {
            *f = Some(old.clone());
        }
    });
    let opts = DriverOptions {
        boot: BootOptions { data_dir: Some(dir.clone()), network: Some("regtest".into()), ..Default::default() },
        offline: true,
        ..Default::default()
    };
    let d = Driver::start(Arc::new(TestHost::new()), opts, on_change, Arc::new(|| {})).expect("start");

    wait("the first publish", || first_old.lock().unwrap().is_some());
    let pre = first_old.lock().unwrap().clone().unwrap();
    assert!(pre.onboarding.welcome_busy, "before boot publishes, Welcome must read busy");

    // The probe answers (nothing saved): Welcome is idle and on screen.
    wait("the boot check answered", || {
        let v = d.views();
        !v.onboarding.create_guard_pending && !v.onboarding.welcome_busy
    });
    let v = d.views();
    assert!(!v.onboarding.saved_key_present, "nothing is saved");
    assert!(matches!(v.ui.screen, Route::Terms | Route::Onboarding), "boot stays on Welcome's path");

    assert_eq!(graffito_shell::app::test_keychain::real_keychain_calls(), 0, "no real keychain call");
    d.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
