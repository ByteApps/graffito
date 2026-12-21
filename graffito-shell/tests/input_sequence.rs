//! The input sequence (`Driver::set_input` returns a number; `on_change`
//! carries how many inputs the actor has processed). One test in this
//! binary: the driver is one-per-process.
#![cfg(feature = "app")]

use graffito_shell::app::boot::BootOptions;
use graffito_shell::app::driver::{Driver, DriverOptions};
use graffito_shell::{Action, OnboardingAction, Route, Secret, TermsAction, TestHost, ViewInput, Views};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Seen = Arc<Mutex<Vec<(u64, Views)>>>;

fn wait(what: &str, seen: &Seen, cond: impl Fn(&[(u64, Views)]) -> bool) {
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while !cond(&seen.lock().unwrap()) {
        assert!(std::time::Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn inputs_are_numbered_and_every_snapshot_carries_the_count_applied() {
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    // The env switch alone is ignored without test hooks (`--release`):
    // force the memory backend and check it, before any keychain call.
    graffito_shell::app::test_keychain::force_memory_keychain();
    assert!(graffito_shell::app::test_keychain::memory_keychain_forced(), "the memory keychain must be active");
    std::env::remove_var("APP_KEY");
    std::env::remove_var("APP_DATA_DIR");
    let dir = std::env::temp_dir().join(format!("graffito-input-seq-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let seen: Seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    let on_change: graffito_shell::app::driver::OnChange =
        Arc::new(move |_old, new, applied| s2.lock().unwrap().push((applied, new.clone())));
    let opts = DriverOptions {
        boot: BootOptions { data_dir: Some(dir.clone()), network: Some("regtest".into()), ..Default::default() },
        offline: true,
        ..Default::default()
    };
    let d = Driver::start(Arc::new(TestHost::new()), opts, on_change, Arc::new(|| {})).expect("start");

    // Boot publishes with nothing applied.
    wait("boot publish", &seen, |s| !s.is_empty());
    assert_eq!(seen.lock().unwrap()[0].0, 0, "a new driver starts at 0");

    // 1. A shell write publishes at the current count; park the actor so an
    //    input can be queued behind it. The snapshot that carries count 0 is
    //    STALE relative to the input sent next (sent 1 > applied 0).
    //    A create waits for the boot check of the saved wallet first (the
    //    shell refuses one, with a status, meanwhile), as a native client does, and is sent
    //    from Welcome: the shell refuses Welcome's doors anywhere else, so
    //    the first-run Terms gate is accepted first (the real action).
    wait("terms", &seen, |s| s.last().map_or(false, |(_, v)| v.ui.screen == Route::Terms));
    d.dispatch(Action::Terms(TermsAction::AcceptTerms));
    wait("boot check answered on Welcome", &seen, |s| {
        s.last().map_or(false, |(_, v)| v.ui.screen == Route::Onboarding && !v.onboarding.create_guard_pending)
    });
    d.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(0))); // sets ui.status
    wait("status written", &seen, |s| s.iter().any(|(_, v)| v.ui.status.contains("0-word")));
    let (park_tx, park_rx): (_, Receiver<()>) = channel();
    let (in_tx, in_rx) = channel::<()>();
    assert!(d.call_on_actor(Box::new(move |_, _| {
        let _ = in_tx.send(());
        let _ = park_rx.recv();
    })));
    in_rx.recv().unwrap();
    let before = seen.lock().unwrap().len();
    let s1 = d.set_input(ViewInput::ComposeText("typed".into()));
    let s2 = d.set_input(ViewInput::QuizAnswer(Secret::from("apple")));
    assert_eq!((s1, s2), (1, 2), "1-based, in order");
    assert!(
        seen.lock().unwrap().iter().all(|(applied, _)| *applied < s1),
        "every snapshot so far predates the input just sent"
    );
    assert_eq!(seen.lock().unwrap().len(), before);
    park_tx.send(()).unwrap();
    // Accepted inputs are announced with the new count (listeners see no
    // section change for them, but the counter moves with the snapshot).
    wait("inputs applied", &seen, |s| s.last().map_or(false, |(a, _)| *a >= 2));
    {
        let s = seen.lock().unwrap();
        let (a, v) = s.last().unwrap();
        assert_eq!(*a, 2);
        assert_eq!(v.compose.compose_text, "typed");
        assert_eq!(v.quiz.quiz_answer.as_str(), "apple");
    }

    // 2. Rejection: the shell wrote `ui.status` (above) and the UI has not
    //    read it; an input for it loses, still consumes its number, and the
    //    section is re-notified with the shell's value at that count.
    let n = seen.lock().unwrap().len();
    let s3 = d.set_input(ViewInput::Status("my own status".into()));
    assert_eq!(s3, 3);
    wait("rejection announced", &seen, |s| s.len() > n && s.last().map_or(false, |(a, _)| *a == 3));
    {
        let s = seen.lock().unwrap();
        let (_, v) = s.last().unwrap();
        assert!(v.ui.status.contains("0-word"), "the shell's value won: {}", v.ui.status);
    }

    // 3. After shutdown the numbers stop (0 = not queued); a new driver
    //    starts again at 0 (checked in graffito-ffi's real tests, where an
    //    app is restarted).
    d.shutdown();
    assert_eq!(d.set_input(ViewInput::ComposeText("x".into())), 0);
    let _ = std::fs::remove_dir_all(&dir);
}
