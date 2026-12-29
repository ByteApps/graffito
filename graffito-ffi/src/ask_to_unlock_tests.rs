//! "Ask to unlock" through the real bridge: what the front end says at launch
//! decides, the app opens as before, and off needs the host's check.

use super::*;
use graffito_shell::copy;

fn launch(dir: &std::path::Path, host: &Arc<RecHost>, cancel_boot_unlock: bool) -> Arc<GraffitoApp> {
    let config = AppConfig {
        data_dir: dir.to_string_lossy().into_owned(),
        network: Some("testnet4".into()),
        block_screenshots_default: false,
        can_ask_to_unlock: true,
        asks_import_questions: false, new_notebooks: false,
    };
    start_app(config, host.clone(), RealOpts { offline: true, cancel_boot_unlock, ..Default::default() }).expect("launch")
}

fn until(what: &str, ok: &dyn Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !ok() {
        assert!(Instant::now() < end, "{what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// An imported wallet, saved, whose app has been closed.
fn saved() -> Fixture {
    let f = Fixture::start(false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("welcome", |a| on_welcome(a));
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportConfirm(Secret::from(TEST_WORDS))));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    // This front end did not say that it can ask.
    assert!(!f.app.settings().ask_to_unlock);
    f.app.shutdown();
    f
}

/// A cancelled prompt: the door, no prompt at a return, and a tap opens it.
#[test]
fn a_cancelled_prompt_leaves_the_door_and_a_tap_on_it_opens_the_wallet() {
    let f = saved();
    let app = launch(&f.dir, &f.host, true);
    let at_the_door = || on_welcome(&app) && app.onboarding().saved_key_present && !app.onboarding().welcome_busy;
    until("cancelled", &|| at_the_door() && app.ui().status.starts_with("Not unlocked."));
    for _ in 0..2 {
        app.entered_background();
        app.entered_foreground();
        let rolls = app.ui().dice_count;
        app.dispatch(Action::Ui(UiAction::DiceRoll(1))); // a marker: queued after the return
        until("marker", &|| app.ui().dice_count == rolls + 1);
        assert!(at_the_door(), "nothing is asked again by itself");
    }
    app.dispatch(Action::Onboarding(OnboardingAction::RestoreSavedKey));
    until("the wallet", &|| app.route() == Route::Notebooks);
    app.shutdown();
    mem_delete_key();
}

#[test]
fn a_saved_wallet_opens_with_it_on_and_off_needs_a_passed_check() {
    let f = saved();
    let checks = || f.host.count("authenticate");
    let set = |a: &GraffitoApp, on| a.dispatch(Action::Settings(SettingsAction::SetAskToUnlock(on)));

    // A wallet from before the setting: on, and it opens by itself.
    let app = launch(&f.dir, &f.host, false);
    until("the wallet", &|| app.route() == Route::Notebooks);
    assert!(app.settings().ask_to_unlock);
    // Away before the first prompt: it comes at the return.
    app.shutdown();
    let app = launch(&f.dir, &f.host, false);
    app.entered_background();
    until("put off", &|| on_welcome(&app) && app.onboarding().saved_key_present);
    assert_eq!(app.ui().status, "");
    app.entered_foreground();
    until("the wallet", &|| app.route() == Route::Notebooks);
    assert_eq!(checks(), 0, "the switch's own check is not part of a launch");

    f.host.refuses.store(true, std::sync::atomic::Ordering::SeqCst);
    set(&app, false);
    until("refused", &|| app.ui().status == copy::ASK_TO_UNLOCK_KEPT);
    assert_eq!((app.settings().ask_to_unlock, checks()), (true, 1));
    f.host.refuses.store(false, std::sync::atomic::Ordering::SeqCst);
    set(&app, false);
    until("off", &|| !app.settings().ask_to_unlock);
    set(&app, true);
    until("on", &|| app.settings().ask_to_unlock);
    assert_eq!(checks(), 2, "on needs no check");
    app.shutdown();
    mem_delete_key();
}

/// The user sets a screen lock while the app is away. The value is sent before
/// the return, and the unlock that runs again for the return goes by it, even
/// when the shell thread was busy and comes to that first.
#[test]
fn a_value_sent_before_the_return_counts_for_it() {
    let f = saved();
    let config = AppConfig {
        data_dir: f.dir.to_string_lossy().into_owned(),
        network: Some("testnet4".into()),
        block_screenshots_default: false,
        can_ask_to_unlock: false,
        asks_import_questions: false, new_notebooks: false,
    };
    let app = start_app(config, f.host.clone(), RealOpts { offline: true, ..Default::default() }).expect("launch");
    app.entered_background();
    until("put off", &|| on_welcome(&app) && app.onboarding().saved_key_present);
    assert!(!app.settings().ask_to_unlock);
    // The shell thread waits in a dialog, and in another one right after what
    // the return queues.
    let park = || {
        let ((entered, is_in), (release, released)) = (channel(), channel());
        *f.host.park.lock().unwrap() = Some((entered, released));
        app.dispatch(Action::ImportSignedPsbt(ImportSignedPsbtAction::PsbtImportFile));
        (is_in, release)
    };
    let wait = |is_in: &std::sync::mpsc::Receiver<()>| is_in.recv_timeout(Duration::from_secs(30)).expect("in the dialog");
    let (first_in, first) = park();
    wait(&first_in);
    app.entered_background(); // queues the wake that the return shares
    let (second_in, second) = park();
    app.dispatch(Action::Ui(UiAction::SetCanAskToUnlock(true)));
    app.entered_foreground();
    first.send(()).unwrap();
    wait(&second_in);
    assert!(app.onboarding().welcome_busy, "the unlock runs again");
    assert!(app.settings().ask_to_unlock, "and it asks");
    second.send(()).unwrap();
    until("the wallet", &|| app.route() == Route::Notebooks);
    assert!(app.settings().ask_to_unlock);
    app.dispatch(Action::Ui(UiAction::SetCanAskToUnlock(false)));
    until("not offered", &|| !app.settings().ask_to_unlock);
    app.shutdown();
    mem_delete_key();
}
