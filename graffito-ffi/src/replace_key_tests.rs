//! A saved key is replaced or removed only after a question and the host's
//! check, through the real bridge: what counts is the item in the key store.

use super::*;

/// Another public BIP-39 test vector. Not a real key.
const OTHER_WORDS: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";

struct Phone {
    app: Arc<GraffitoApp>,
    f: Fixture,
}

fn launch_with(f: &Fixture, can_ask: bool, asks_import_questions: bool) -> Arc<GraffitoApp> {
    let config = AppConfig {
        data_dir: f.dir.to_string_lossy().into_owned(),
        network: Some("testnet4".into()),
        block_screenshots_default: false,
        can_ask_to_unlock: can_ask,
        asks_import_questions,
        new_notebooks: false,
    };
    start_app(config, f.host.clone(), RealOpts { offline: true, cancel_boot_unlock: true, ..Default::default() }).expect("launch")
}

impl Phone {
    /// Welcome after a cancelled unlock of the saved [`TEST_WORDS`].
    fn at_the_door(can_ask: bool) -> Phone {
        Phone::at_the_door_with(can_ask, false)
    }

    fn at_the_door_with(can_ask: bool, asks_import_questions: bool) -> Phone {
        let f = Fixture::start(false, false);
        f.wait("terms", |a| a.route() == Route::Terms);
        f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
        f.wait("welcome", |a| on_welcome(a));
        f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportConfirm(Secret::from(TEST_WORDS))));
        f.wait("notebooks", |a| a.route() == Route::Notebooks);
        f.app.shutdown();
        let p = Phone { app: launch_with(&f, can_ask, asks_import_questions), f };
        p.until("the door", |a| on_welcome(a) && a.onboarding().saved_key_present && !a.onboarding().welcome_busy);
        // A boot timer closes the start screen, on its own thread: a fast test
        // was still under it and read `Modal::Splash` in the open modals.
        p.until("the start screen closed", |a| !a.open_modals().contains(&Modal::Splash));
        p
    }

    fn until(&self, what: &str, ok: impl Fn(&GraffitoApp) -> bool) {
        let end = Instant::now() + Duration::from_secs(10);
        while !ok(&self.app) {
            assert!(Instant::now() < end, "{what}: {:?} {:?}", self.app.route(), self.app.ui().status);
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Everything sent before this has been handled.
    fn settled(&self) {
        self.app.dispatch(Action::Ui(UiAction::DiceClear));
        self.until("no rolls", |a| a.ui().dice_count == 0);
        self.app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
        self.until("marker", |a| a.ui().dice_count == 1);
    }

    fn acknowledge(&self) {
        self.app.dispatch(Action::Onboarding(OnboardingAction::CreateAcknowledgeReplace));
    }

    fn import(&self, words: &str) {
        self.app.dispatch(Action::ImportKey(ImportKeyAction::ImportConfirm(Secret::from(words))));
    }

    fn answers(&self, passed: bool) {
        self.f.host.refuses.store(!passed, Ordering::SeqCst);
    }

    fn checks(&self) -> usize {
        self.f.host.count("authenticate")
    }

    fn kept(&self, when: &str) {
        assert!(mem_load_key().as_deref() == Some(TEST_WORDS), "{when}: the saved key changed");
    }

    fn end(self) {
        self.app.shutdown();
        mem_delete_key();
    }
}

#[test]
fn an_import_replaces_the_saved_key_only_after_the_question_and_the_check() {
    let p = Phone::at_the_door(true);
    p.app.dispatch(Action::Onboarding(OnboardingAction::DoorImport));
    p.until("import opens freely", |a| a.route() == Route::ImportKey);
    p.import(OTHER_WORDS);
    p.settled();
    p.kept("not asked");
    assert_eq!((p.app.route(), p.checks()), (Route::ImportKey, 0));

    p.answers(false);
    p.acknowledge();
    p.import(OTHER_WORDS);
    p.until("a line", |a| !a.import_key().import_notice.is_empty() && p.checks() == 1);
    p.settled();
    p.kept("cancelled");
    assert_eq!(p.app.route(), Route::ImportKey);

    p.answers(true);
    p.acknowledge();
    p.import(OTHER_WORDS);
    p.until("the new wallet", |a| a.route() == Route::Notebooks);
    assert_eq!((mem_load_key().as_deref() == Some(OTHER_WORDS), p.checks()), (true, 2));
    p.end();
}

#[test]
fn a_create_asks_before_the_words_are_shown() {
    let p = Phone::at_the_door(true);
    let create = |p: &Phone| {
        p.acknowledge();
        p.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    };
    p.answers(false);
    let said = p.app.onboarding().welcome_answers;
    create(&p);
    p.until("answered", |a| a.onboarding().welcome_answers == said + 1 && !a.onboarding().welcome_busy);
    assert_eq!((p.app.route(), p.checks()), (Route::Onboarding, 1));
    assert!(p.app.onboarding().saved_key_present && !p.app.ui().status.is_empty());

    p.answers(true);
    create(&p);
    p.until("the words", |a| a.route() == Route::BackupWords);
    p.kept("words shown, not confirmed yet");
    let words = p.app.ui().backup_word_list;
    p.app.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue));
    p.until("the quiz", |a| a.route() == Route::Quiz);
    let phrase: Vec<String> = words.iter().map(|w| w.as_str().to_string()).collect();
    let answer: Vec<&str> = p.app.quiz().quiz_positions.iter().map(|i| phrase[*i as usize - 1].as_str()).collect();
    p.app.dispatch(Action::Quiz(QuizAction::QuizSubmit(Secret::from(answer.join(" ").as_str()))));
    p.until("the new wallet", |a| a.route() == Route::Notebooks);
    assert_eq!(p.checks(), 2, "one check for the whole create");
    let saved = mem_load_key().is_some_and(|key| key == phrase.join(" "));
    assert!(saved, "the new key is the saved one");
    p.end();
}

/// A phone with no screen lock: the question alone, and it is still needed.
#[test]
fn without_a_screen_lock_nothing_is_checked() {
    let p = Phone::at_the_door(false);
    p.answers(false); // a check would fail there
    p.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    p.settled();
    assert_eq!(p.app.route(), Route::Onboarding, "a create without the question");
    p.acknowledge();
    p.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    p.until("the words", |a| a.route() == Route::BackupWords);
    p.app.dispatch(Action::Ui(UiAction::NavBack));
    p.app.dispatch(Action::Onboarding(OnboardingAction::DoorImport));
    p.until("import", |a| a.route() == Route::ImportKey);
    p.acknowledge();
    p.import(OTHER_WORDS);
    p.until("the new wallet", |a| a.route() == Route::Notebooks);
    assert_eq!(p.checks(), 0);
    p.app.dispatch(Action::Modals(ModalsAction::ResetIdentity));
    p.settled();
    assert_eq!(p.app.route(), Route::Notebooks, "an erase without its question");
    assert!(mem_load_key().as_deref() == Some(OTHER_WORDS));
    p.app.dispatch(Action::Ui(UiAction::OpenResetConfirm));
    p.app.dispatch(Action::Modals(ModalsAction::ResetIdentity));
    p.until("erased", |a| a.route() == Route::Onboarding);
    assert!(mem_load_key().is_none() && p.checks() == 0);
    p.end();
}

#[test]
fn an_erase_removes_nothing_before_the_check_is_passed() {
    let p = Phone::at_the_door(true);
    p.app.dispatch(Action::Onboarding(OnboardingAction::RestoreSavedKey));
    p.until("the wallet", |a| a.route() == Route::Notebooks);
    p.app.dispatch(Action::Ui(UiAction::SelectTab(ShellTab::Settings)));
    p.until("settings", |a| a.route() == Route::Settings);
    let erase = |p: &Phone| {
        p.app.dispatch(Action::Ui(UiAction::OpenResetConfirm));
        p.app.dispatch(Action::Modals(ModalsAction::ResetIdentity));
    };
    let files = |p: &Phone| {
        let names = std::fs::read_dir(&p.f.dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
        names.filter(|n| n.starts_with("store-") || n.starts_with("notebooks-")).count()
    };
    let before = files(&p);
    assert!(before > 0);
    p.answers(false);
    let checks = p.checks();
    erase(&p);
    p.until("a line", |a| p.checks() == checks + 1 && !a.ui().status.is_empty());
    p.settled();
    p.kept("cancelled");
    assert_eq!((p.app.route(), files(&p)), (Route::Settings, before));

    p.answers(true);
    erase(&p);
    p.until("erased", |a| a.route() == Route::Onboarding);
    assert_eq!((mem_load_key().is_none(), files(&p)), (true, 0));
    p.end();
}

/// Every way the host's check can end, on the worker that waits for it. Only one
/// that passed, with the app on screen or back in a moment, opens the create;
/// each other one is answered once and leaves no check behind.
#[test]
fn a_check_counts_only_when_it_is_passed_with_the_app_there() {
    let p = Phone::at_the_door(true);
    type During = fn(&GraffitoApp) -> bool;
    let ends: [(&str, During, bool); 5] = [
        ("refused", |_| false, false),
        ("it panicked", |_| panic!("host check test seam"), false),
        ("passed, and the app stays away", |a| { a.entered_background(); true }, false),
        ("passed on a screen that stopped the app", |a| { a.entered_background(); a.entered_foreground(); true }, true),
        ("passed", |_| true, true),
    ];
    for (n, (what, during, opens)) in ends.into_iter().enumerate() {
        let app = p.app.clone();
        *p.f.host.during_check.lock().unwrap() = Some(Box::new(move || during(&app)));
        let said = p.app.onboarding().welcome_answers;
        p.acknowledge();
        p.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
        p.until(what, |a| a.onboarding().welcome_answers == said + 1 && !a.onboarding().welcome_busy);
        assert_eq!((p.app.route(), p.checks()), (if opens { Route::BackupWords } else { Route::Onboarding }, n + 1), "{what}");
        p.kept(what);
        p.app.entered_foreground();
        if opens {
            p.app.dispatch(Action::Ui(UiAction::NavBack));
            p.until("back", |a| a.route() == Route::Onboarding);
        } else {
            assert_eq!(p.app.ui().status, graffito_shell::copy::KEY_NOT_REPLACED, "{what}");
            // The passed prompt is not kept for later either.
            p.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
            p.settled();
            assert_eq!((p.app.route(), p.checks()), (Route::Onboarding, n + 1), "{what}: the question again");
        }
    }
    p.end();
}

const QUANTUM_ITEM: &str = "pq-imported";

fn mem_quantum() -> Option<String> {
    memory_keychain();
    graffito_platform::keychain::load_secret_protected(QUANTUM_ITEM, "test").expect("memory keychain").map(|s| s.to_string())
}

/// The quantum key too: replaced after the shell's question and the check,
/// removed after the check, and the item stays through every refusal.
#[test]
fn a_saved_quantum_key_changes_only_after_the_check() {
    let p = Phone::at_the_door(true);
    graffito_platform::keychain::delete_secret(QUANTUM_ITEM).expect("memory keychain");
    p.app.dispatch(Action::Onboarding(OnboardingAction::RestoreSavedKey));
    p.until("the wallet", |a| a.route() == Route::Notebooks);
    p.app.dispatch(Action::Settings(SettingsAction::OpenPqKeys));
    p.until("quantum keys", |a| a.route() == Route::QuantumKeys);
    let before = p.checks();
    let generate = || p.app.dispatch(Action::QuantumKeys(QuantumKeysAction::PqGenerate));
    let remove = || p.app.dispatch(Action::QuantumKeys(QuantumKeysAction::PqImportRemove));
    let replace = || {
        generate();
        p.until("the question", |a| a.ui().pq_show_replace_confirm);
        p.app.dispatch(Action::Ui(UiAction::PqReplaceConfirm));
    };
    p.answers(false);
    generate();
    p.until("the first one", |a| !a.ui().pq_import_fp.is_empty());
    assert_eq!(p.checks(), before, "nothing was saved, so nothing is checked");
    let first = mem_quantum();
    assert!(first.is_some());

    type Change<'a> = (&'a dyn Fn(), &'a str);
    let changes: [Change; 2] = [
        (&replace, graffito_shell::copy::QUANTUM_REPLACE_NOT_CONFIRMED),
        (&remove, graffito_shell::copy::QUANTUM_REMOVE_NOT_CONFIRMED),
    ];
    for (n, (change, line)) in changes.iter().enumerate() {
        change();
        p.until(line, |a| a.quantum_keys().pq_import_error == *line);
        p.settled();
        assert!(mem_quantum() == first && p.checks() == before + n + 1, "{line}");
        assert_eq!(p.app.quantum_keys().pq_import_error_kind, graffito_shell::QuantumMessageKind::Notice, "{line}");
    }
    p.answers(true);
    replace();
    p.until("another one", |_| mem_quantum() != first);
    p.settled();
    assert!(mem_quantum().is_some() && p.app.quantum_keys().pq_import_error.is_empty());
    assert_eq!(p.app.quantum_keys().pq_import_error_kind, graffito_shell::QuantumMessageKind::Failure);
    remove();
    p.until("removed", |a| a.ui().pq_import_fp.is_empty());
    assert!(mem_quantum().is_none() && p.checks() == before + 4);
    p.kept("the wallet's own key");
    p.end();
}

/// A client that says it shows the import questions gets them in order, and the
/// check after both. The one above, which does not say so, never sees one.
#[test]
fn the_import_questions_come_before_the_check() {
    let p = Phone::at_the_door_with(true, true);
    p.app.dispatch(Action::Onboarding(OnboardingAction::DoorImport));
    p.until("import", |a| a.route() == Route::ImportKey);
    let asks = |q: ImportQuestion| p.until("the question", |a| a.ui().import_question == q);
    let yes = |q: ImportQuestion| p.app.dispatch(Action::Ui(UiAction::ImportQuestionAccept(q)));
    p.import(OTHER_WORDS);
    asks(ImportQuestion::PublishedPhrase);
    assert_eq!(p.app.open_modals(), vec![Modal::ImportQuestion]);
    p.app.dispatch(Action::Ui(UiAction::NavBack));
    asks(ImportQuestion::None);
    assert_eq!(p.app.route(), Route::ImportKey);
    p.import(OTHER_WORDS);
    asks(ImportQuestion::PublishedPhrase);
    yes(ImportQuestion::PublishedPhrase);
    yes(ImportQuestion::PublishedPhrase); // a double tap
    asks(ImportQuestion::ReplaceKey);
    p.settled();
    p.kept("two questions, one answer");
    assert_eq!((p.checks(), p.app.ui().import_question), (0, ImportQuestion::ReplaceKey));
    p.answers(true);
    yes(ImportQuestion::ReplaceKey);
    p.until("the new wallet", |a| a.route() == Route::Notebooks);
    assert_eq!((mem_load_key().as_deref() == Some(OTHER_WORDS), p.checks()), (true, 1));
    p.end();
}
