use super::*;
use graffito_shell::{Action, ComposeAction, DiceMode, DiceWarningKind, HomeAction, ImportFeedbackKind, ImportQuestion, Modal, Route, UiAction};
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
fn dice_and_import_question_fixtures_cross_the_bridge() {
    use graffito_shell::copy;
    let dice = |name: &str| {
        let a = GraffitoApp::new_fixture(name.into()).unwrap();
        assert_eq!(a.route(), Route::Dice, "{name}");
        (a.dice(), a.ui())
    };
    for (name, count) in [("dice-mixed-empty", 0), ("dice-mixed", 12)] {
        let (d, u) = dice(name);
        assert_eq!((d.dice_mode, u.dice_count, d.dice_goal, d.dice_missing), (DiceMode::Mixed, count, 99, 0), "{name}");
        assert!(d.dice_ready && d.dice_warning.is_empty(), "{name}");
        assert!(u.dice_hash.is_empty() && d.dice_hash2.is_empty(), "{name}: no fingerprint");
    }
    let (d, u) = dice("dice-only");
    assert_eq!((d.dice_mode, u.dice_count, d.dice_goal, d.dice_missing), (DiceMode::DiceOnly, 46, 99, 53));
    assert!(!d.dice_ready && d.dice_warning_kind == DiceWarningKind::None && !u.dice_hash.is_empty());
    let (d, _) = dice("dice-only-pattern");
    assert!(d.dice_ready && d.dice_warning_kind == DiceWarningKind::Pattern && d.dice_warning == copy::DICE_PATTERN);
    // A client that never asks for the other mode has the dice only.
    assert_eq!(dice("dice").0.dice_mode, DiceMode::DiceOnly);

    for (name, question, title) in [
        ("modal-import-question", ImportQuestion::PublishedPhrase, copy::IMPORT_PUBLISHED_TITLE),
        ("import-question-repeated", ImportQuestion::RepeatedWords, copy::IMPORT_REPEATED_TITLE),
        ("import-question-replace", ImportQuestion::ReplaceKey, copy::SAVED_WALLET_REPLACE_TITLE),
    ] {
        let a = GraffitoApp::new_fixture(name.into()).unwrap();
        let u = a.ui();
        assert_eq!((a.route(), u.import_question, u.import_question_title.as_str()), (Route::ImportKey, question, title));
        assert!(!u.import_question_text.is_empty() && !a.import_key().import_text.is_empty(), "{name}");
        assert_eq!(a.open_modals(), vec![Modal::ImportQuestion], "{name}");
    }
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
        assert_eq!(app.nbk_list(), v.nbk_list, "{name}: nbk_list");
        assert_eq!(app.nbk(), v.nbk, "{name}: nbk");
        assert_eq!(app.nbk_add_bitcoin(), v.nbk_add_bitcoin, "{name}: nbk_add_bitcoin");
        assert_eq!(app.nbk_write(), v.nbk_write, "{name}: nbk_write");
        assert_eq!(app.nbk_review(), *v.nbk_review, "{name}: nbk_review");
        assert_eq!(app.nbk_sent(), v.nbk_sent, "{name}: nbk_sent");
        assert_eq!(app.nbk_faster(), *v.nbk_faster, "{name}: nbk_faster");
        assert_eq!(app.nbk_own_card(), *v.nbk_own_card, "{name}: nbk_own_card");
        assert_eq!(app.nbk_record_card(), *v.nbk_record_card, "{name}: nbk_record_card");
        assert_eq!(app.nbk_card_settings(), *v.nbk_card_settings, "{name}: nbk_card_settings");
        assert_eq!(app.nbk_contacts(), v.nbk_contacts, "{name}: nbk_contacts");
        assert_eq!(app.nbk_add_contact(), *v.nbk_add_contact, "{name}: nbk_add_contact");
        assert_eq!(app.nbk_contact(), *v.nbk_contact, "{name}: nbk_contact");
        assert_eq!(app.nbk_compare(), v.nbk_compare, "{name}: nbk_compare");
        assert_eq!(app.nbk_note_page(), *v.nbk_note_page, "{name}: nbk_note_page");
        assert_eq!(app.nbk_close(), *v.nbk_close, "{name}: nbk_close");
        assert_eq!(app.nbk_step_review(), *v.nbk_step_review, "{name}: nbk_step_review");
        assert_eq!(app.nbk_bitcoin(), v.nbk_bitcoin, "{name}: nbk_bitcoin");
        assert_eq!(app.nbk_received_sats(), *v.nbk_received_sats, "{name}: nbk_received_sats");
        assert_eq!(app.nbk_phrase(), v.nbk_phrase, "{name}: nbk_phrase");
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
    assert_eq!(contract_version(), 2);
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
