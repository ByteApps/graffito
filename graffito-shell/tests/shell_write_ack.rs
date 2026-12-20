//! A client that follows the documented rule reads the changed section
//! synchronously inside `changed` and then needs nothing more: the shell's
//! write to a UI-written field is acknowledged by that read, and the next
//! input for the field is accepted. One test in this binary (the driver is
//! one-per-process). The `on_change` here is what the bridge does: store the
//! views, then (if `read_inside`) read every section like a getter, which
//! acks via `Driver::ack_section(section, &views_read)`.
#![cfg(feature = "app")]

use graffito_shell::app::boot::BootOptions;
use graffito_shell::app::driver::{Driver, DriverOptions};
use graffito_shell::{Action, BackupWordsAction, OnboardingAction, Route, Secret, TestHost, ViewInput, Views};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

struct Client {
    views: Mutex<Arc<Views>>,
    driver: OnceLock<Arc<Driver>>,
    read_inside: AtomicBool,
    reads: AtomicUsize,
}

fn wait(what: &str, cond: impl Fn() -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while !cond() {
        assert!(std::time::Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_synchronous_read_inside_changed_acknowledges_every_shell_write() {
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    // The env switch alone is ignored without test hooks (`--release`):
    // force the memory backend and check it, before any keychain call.
    graffito_shell::app::test_keychain::force_memory_keychain();
    assert!(graffito_shell::app::test_keychain::memory_keychain_forced(), "the memory keychain must be active");
    std::env::remove_var("APP_KEY");
    std::env::remove_var("APP_DATA_DIR");
    let dir = std::env::temp_dir().join(format!("graffito-ack-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let c = Arc::new(Client {
        views: Mutex::new(Arc::new(Views::default())),
        driver: OnceLock::new(),
        read_inside: AtomicBool::new(false),
        reads: AtomicUsize::new(0),
    });
    let c2 = c.clone();
    let on_change: graffito_shell::app::driver::OnChange = Arc::new(move |_old, new, _applied| {
        *c2.views.lock().unwrap() = Arc::new(new.clone());
        if c2.read_inside.load(Ordering::SeqCst) {
            if let Some(d) = c2.driver.get() {
                for f in ViewInput::snapshot(new) {
                    let section = f.field().split('.').next().unwrap().to_string();
                    d.ack_section(&section, new);
                }
            }
        }
        c2.reads.fetch_add(1, Ordering::SeqCst);
    });
    let opts = DriverOptions {
        boot: BootOptions { data_dir: Some(dir.clone()), network: Some("regtest".into()), ..Default::default() },
        offline: true,
        ..Default::default()
    };
    let host = Arc::new(TestHost::new());
    let d = Arc::new(Driver::start(host.clone(), opts, on_change, Arc::new(|| {})).expect("start"));
    let _ = c.driver.set(d.clone());
    let view = || c.views.lock().unwrap().clone();
    let settle = |from: usize| wait("a notification", || c.reads.load(Ordering::SeqCst) > from);
    wait("terms", || view().ui.screen == Route::Terms);
    d.dispatch(Action::Terms(graffito_shell::TermsAction::AcceptTerms));
    // Welcome once the boot check of the saved wallet has answered: until then
    // the shell refuses a create (a saved wallet may be there).
    wait("onboarding", || view().ui.screen == Route::Onboarding && !view().onboarding.create_guard_pending);

    // 0. A fresh app: the boot publish created no marks, so a client that has
    //    read nothing yet has its first input to any section accepted.
    d.set_input(ViewInput::ComposeText("first".into()));
    wait("first input accepted", || view().compose.compose_text == "first");
    d.set_input(ViewInput::ImportText(Secret::from("x")));
    wait("first import input accepted", || view().import_key.import_text.as_str() == "x");
    c.read_inside.store(true, Ordering::SeqCst);

    // 1. Quiz: the shell clears the answer; the next keystroke is accepted.
    d.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    wait("words", || view().ui.screen == Route::BackupWords);
    d.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue));
    wait("quiz", || view().ui.screen == Route::Quiz);
    let n = d.set_input(ViewInput::QuizAnswer(Secret::from("apple")));
    wait("typed", || view().quiz.quiz_answer.as_str() == "apple" && n > 0);
    let r = c.reads.load(Ordering::SeqCst);
    d.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue)); // a new quiz: the shell clears the answer
    wait("cleared", || view().quiz.quiz_answer.as_str().is_empty());
    settle(r);
    let n = d.set_input(ViewInput::QuizAnswer(Secret::from("x")));
    wait("next input applied", || view().quiz.quiz_answer.as_str() == "x");
    assert!(n > 0);

    // 2. Paste, then one keystroke: accepted.
    let end = std::time::Instant::now() + Duration::from_secs(60);
    while view().ui.screen != Route::Onboarding {
        assert!(std::time::Instant::now() < end, "never got back to Welcome");
        d.dispatch(Action::Ui(graffito_shell::UiAction::NavBack));
        std::thread::sleep(Duration::from_millis(100));
    }
    d.dispatch(Action::Onboarding(OnboardingAction::DoorImport));
    wait("import", || view().ui.screen == Route::ImportKey);
    host.set_clipboard("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about");
    let r = c.reads.load(Ordering::SeqCst);
    d.dispatch(Action::ImportKey(graffito_shell::ImportKeyAction::PasteImport));
    wait("pasted", || view().import_key.import_text.as_str().ends_with("about"));
    settle(r);
    d.set_input(ViewInput::ImportText(Secret::from("abandon")));
    wait("keystroke accepted", || view().import_key.import_text.as_str() == "abandon");

    // 3. A client that never reads is still rejected (the shell's value wins).
    c.read_inside.store(false, Ordering::SeqCst);
    let r = c.reads.load(Ordering::SeqCst);
    d.dispatch(Action::ImportKey(graffito_shell::ImportKeyAction::PasteImport));
    wait("pasted again", || view().import_key.import_text.as_str().ends_with("about"));
    settle(r);
    let n = d.set_input(ViewInput::ImportText(Secret::from("lost")));
    wait("processed", || view().import_key.import_text.as_str().ends_with("about") && n > 0);
    std::thread::sleep(Duration::from_millis(200));
    assert!(view().import_key.import_text.as_str().ends_with("about"), "rejected: the unread shell write wins");
    // A read of an OLDER snapshot acks nothing (the mark was set before its publish).
    let old = Views::default();
    d.ack_section("import_key", &old);
    let n = d.set_input(ViewInput::ImportText(Secret::from("still lost")));
    assert!(n > 0);
    std::thread::sleep(Duration::from_millis(200));
    assert!(view().import_key.import_text.as_str().ends_with("about"), "an old snapshot does not ack");
    // A read that holds the new value does.
    d.ack_section("import_key", &view());
    d.set_input(ViewInput::ImportText(Secret::from("now fine")));
    wait("accepted after a real read", || view().import_key.import_text.as_str() == "now fine");
}
