//! `entered_background` and `entered_foreground` through the real bridge. The
//! seed is looked at past the shell thread, right after the call returns: a
//! wipe that waited its turn would not be done yet.

use super::*;
use graffito_shell::copy;

/// An imported wallet, saved in the memory key store, on the notebook list.
fn opened() -> Fixture {
    let f = Fixture::start(false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("welcome", |a| on_welcome(a));
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportConfirm(Secret::from(TEST_WORDS))));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    assert!(held(&f.app));
    f
}

fn held(a: &GraffitoApp) -> bool {
    a.real.as_ref().unwrap().holds_seed_for_test()
}

/// A tap that needs the seed.
fn open_notebook(f: &Fixture) {
    f.app.dispatch(Action::Notebooks(NotebooksAction::OpenNotebook(0)));
}

#[test]
fn the_seed_goes_at_once_also_behind_a_file_dialog_and_the_next_tap_goes_on() {
    let f = opened();
    for parked in [false, true] {
        let release = parked.then(|| park_in_host(&f));
        f.app.entered_background();
        assert!(!held(&f.app), "parked={parked}: gone when the call returns");
        if let Some(r) = release {
            r.send(()).unwrap();
        }
        f.app.entered_foreground();
        assert!(!held(&f.app), "nothing is asked for the return itself");
        open_notebook(&f);
        f.wait("the notebook", |a| a.route() == Route::Home);
        assert!(held(&f.app));
        f.app.dispatch(Action::Ui(UiAction::OpenNotebooks));
        f.wait("notebooks", |a| a.route() == Route::Notebooks);
    }
    mem_delete_key();
}

#[test]
fn a_late_unlock_is_refused_and_one_with_a_quick_return_goes_on() {
    let f = opened();
    f.app.entered_background();
    open_notebook(&f);
    f.wait("the refusal", |a| a.ui().status == copy::UNLOCK_CANCELLED);
    assert_eq!((f.app.route(), held(&f.app)), (Route::Notebooks, false), "not run, and not tried again");
    open_notebook(&f);
    f.wait("the question", |a| a.ui().status == copy::UNLOCK_WAITING);
    assert!(!held(&f.app));
    f.app.entered_foreground();
    f.wait("the notebook", |a| a.route() == Route::Home);
    assert!(held(&f.app));
    mem_delete_key();
}

#[test]
fn an_import_confirmed_while_leaving_is_saved_and_the_seed_stays_out() {
    let f = Fixture::start(false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("welcome", |a| on_welcome(a));
    let release = park_in_host(&f);
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportConfirm(Secret::from(TEST_WORDS))));
    f.app.entered_background();
    release.send(()).unwrap();
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    assert_eq!((mem_load_key().as_deref(), held(&f.app)), (Some(TEST_WORDS), false));

    // The same wallet at the next launch: the key that the boot unlock, and
    // then the restore door, read while away is not taken into the shell.
    f.app.shutdown();
    let app = relaunch(&f, false);
    app.entered_background();
    let restore = || app.dispatch(Action::Onboarding(OnboardingAction::RestoreSavedKey));
    until("the boot unlock is put off", &|| at_the_door(&app));
    assert_eq!(app.ui().status, "");
    let answers = app.onboarding().welcome_answers;
    restore();
    until("so does the restore", &|| app.onboarding().welcome_answers > answers);
    assert_eq!((app.route(), held(&app)), (Route::Onboarding, false), "no wallet was opened from it");
    app.entered_foreground();
    not_asked_again(&app); // the restore was a choice made meanwhile
    restore();
    until("the wallet", &|| app.route() == Route::Notebooks);
    assert!(held(&app));
    mem_delete_key();
}

fn until(what: &str, ok: &dyn Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(30);
    while !ok() {
        assert!(Instant::now() < end, "{what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// The same data and key store at the next launch, which unlocks on its own.
fn relaunch(f: &Fixture, cancel_boot_unlock: bool) -> Arc<GraffitoApp> {
    f.app.shutdown();
    let config = AppConfig { data_dir: f.dir.to_string_lossy().into_owned(), network: Some("testnet4".into()), block_screenshots_default: false, can_ask_to_unlock: false, asks_import_questions: false, new_notebooks: false };
    start_app(config, f.host.clone(), RealOpts { offline: true, cancel_boot_unlock, ..Default::default() }).expect("relaunch")
}

/// Welcome, the boot check over, with the saved wallet offered.
fn at_the_door(a: &GraffitoApp) -> bool {
    on_welcome(a) && a.onboarding().saved_key_present
}

/// The return has been handled, and no boot unlock runs for it.
fn not_asked_again(a: &GraffitoApp) {
    let rolls = a.ui().dice_count;
    a.dispatch(Action::Ui(UiAction::DiceRoll(1))); // a marker: queued after the return
    until("marker", &|| a.ui().dice_count == rolls + 1);
    assert!(at_the_door(a) && !held(a));
}

/// The boot unlock is answered while the app is away for longer than it waits:
/// each return asks once more, by itself, until one is not dropped.
#[test]
fn a_boot_unlock_dropped_for_being_away_runs_again_at_each_return() {
    let f = opened();
    let app = relaunch(&f, false);
    for _ in 0..2 {
        app.entered_background();
        until("put off", &|| at_the_door(&app));
        assert_eq!((app.ui().status.as_str(), held(&app)), ("", false));
        not_asked_again(&app); // not while away
        app.entered_foreground();
        until("asked again", &|| app.onboarding().welcome_busy);
    }
    until("the wallet", &|| app.route() == Route::Notebooks);
    assert!(held(&app) && !app.ui().status.contains("cancelled"));
    mem_delete_key();
}

/// The key is there and could be read: a repeat would open the wallet.
#[test]
fn a_boot_unlock_the_user_cancelled_is_not_repeated() {
    let f = opened();
    let app = relaunch(&f, true);
    app.entered_background();
    until("cancelled", &|| app.ui().status.starts_with("Not unlocked.") && at_the_door(&app));
    for _ in 0..2 {
        app.entered_foreground();
        not_asked_again(&app);
        app.entered_background();
    }
    mem_delete_key();
}

/// The wallet is erased while that second unlock is owed, away or just before
/// the return. A key is put back in the store, so that an unlock would open it.
#[test]
fn a_boot_unlock_owed_when_the_wallet_is_erased_is_not_asked() {
    let f = opened();
    let app = relaunch(&f, false);
    app.entered_background();
    until("put off", &|| at_the_door(&app));
    app.dispatch(Action::Ui(UiAction::OpenResetConfirm));
    app.dispatch(Action::Modals(ModalsAction::ResetIdentity));
    until("erased", &|| on_welcome(&app) && !app.onboarding().saved_key_present);
    assert!(mem_load_key().is_none());
    mem_store_key(TEST_WORDS);
    for _ in 0..2 {
        app.entered_foreground();
        let rolls = app.ui().dice_count;
        app.dispatch(Action::Ui(UiAction::DiceRoll(1))); // a marker: queued after the return
        until("marker", &|| app.ui().dice_count == rolls + 1);
        assert!(on_welcome(&app) && !app.onboarding().welcome_busy && !held(&app));
        assert_eq!(app.ui().status, "");
        app.entered_background();
    }
    mem_delete_key();
}

#[test]
fn a_new_phrase_and_dice_stay() {
    let (f, _) = welcome();
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    f.wait("backup words", |a| a.route() == Route::BackupWords);
    let words = f.app.ui().backup_words;
    assert!(!words.is_empty());
    f.app.entered_background();
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(1))); // a marker: the cleanup has run
    f.wait("marker", |a| a.ui().dice_count == 1);
    f.app.entered_foreground();
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(2)));
    f.wait("the first roll is still there", |a| a.ui().dice_count == 2);
    assert_eq!((f.app.route(), f.app.ui().backup_words == words), (Route::BackupWords, true));
    f.app.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue));
    f.wait("quiz", |a| a.route() == Route::Quiz);
    // The staged phrase itself, not only its words on screen.
    let positions = f.app.quiz().quiz_positions;
    let list = f.app.ui().backup_word_list;
    let answer: Vec<&str> = positions.iter().map(|p| list.iter().nth(*p as usize - 1).unwrap().as_str()).collect();
    f.app.dispatch(Action::Quiz(QuizAction::QuizSubmit(Secret::from(answer.join(" ")))));
    f.wait("the wallet", |a| a.route() == Route::Notebooks);
    mem_delete_key();
}

#[test]
fn open_private_keys_are_closed_and_wiped() {
    let f = opened();
    f.app.dispatch(Action::Notebooks(NotebooksAction::SettingsOpen));
    f.app.dispatch(Action::Settings(SettingsAction::RevealPrivate));
    f.wait("private keys", |a| a.route() == Route::PrivateKeys);
    f.app.dispatch(Action::PrivateKeys(PrivateKeysAction::PrivateSelect("recovery".into())));
    f.wait("the words", |a| !a.private_keys().reveal_word_list.is_empty());
    f.app.entered_background();
    f.wait("settings", |a| a.route() == Route::Settings);
    assert!(f.app.private_keys() == PrivateKeysView::default());
    mem_delete_key();
}

/// The seed stays when it could not be had again, and when nobody calls.
#[test]
fn a_missing_key_a_session_key_or_no_call_keep_the_seed() {
    let f = opened();
    for _ in 0..2 {
        open_notebook(&f);
        f.wait("the notebook", |a| a.route() == Route::Home);
        f.app.dispatch(Action::Ui(UiAction::OpenNotebooks));
        f.wait("notebooks", |a| a.route() == Route::Notebooks);
        assert!(held(&f.app), "nobody called");
    }
    mem_delete_key();
    f.app.entered_background();
    assert!(held(&f.app), "the key store has no copy");
    f.app.entered_foreground();
    mem_store_key("legal winner thank year wave sausage worth useful legal winner thank yellow");
    f.app.entered_background();
    assert!(held(&f.app), "the key store has another key");
    f.app.entered_foreground();
    mem_store_key(TEST_WORDS);
    f.app.entered_background();
    assert!(!held(&f.app), "the same key");
    mem_delete_key();
    drop(f);

    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    mem_store_key(TEST_WORDS); // of another wallet, for all the session knows
    f.app.entered_background();
    assert!(held(&f.app), "an APP_KEY session");
    mem_delete_key();
}

#[test]
fn quick_changes_end_in_the_last_state() {
    let f = opened();
    for _ in 0..50 {
        f.app.entered_background();
        assert!(!held(&f.app));
        f.app.entered_foreground();
    }
    open_notebook(&f);
    f.wait("the notebook", |a| a.route() == Route::Home);
    f.app.entered_foreground();
    f.app.entered_background();
    f.app.entered_background();
    assert!(!held(&f.app));
    f.app.shutdown();
    f.app.entered_background();
    f.app.entered_foreground();
    mem_delete_key();

    let fixture = GraffitoApp::new_fixture("home".into()).unwrap_or_else(|_| GraffitoApp::new());
    let before = fixture.route();
    fixture.entered_background();
    fixture.entered_foreground();
    assert_eq!(fixture.route(), before);
}
