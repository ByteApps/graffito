//! Erasing the wallet takes its saved quantum key along, and a delete that
//! fails, there or on Remove, is said. Driven through the driver's dispatch.

use super::unlock_tests::{armor, asks, launched, lost, reads, App, OTHER};
use crate::app::boot_keys::{read_for_boot, read_quantum_key, BootAnswer, QuantumAnswer, SCRIPTED_BOOT, SCRIPTED_PERSON, SCRIPTED_QUANTUM, SEED_KEPT};
use crate::app::{AskOff, State};
use crate::*;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

/// The next deletes of the quantum key leave it in the store.
fn quantum_delete_fails() {
    SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().keeps = true);
}

impl App {
    fn erase(&mut self) {
        self.erase_and(|_| ());
    }

    /// `during` happens while the prompt before it is up, where there is one.
    fn erase_and(&mut self, during: impl FnOnce(&mut State)) {
        assert!(!self.notes_on_disk().is_empty());
        self.tap(UiAction::OpenResetConfirm);
        self.tap(ModalsAction::ResetIdentity);
        during(&mut self.st);
        self.pass_prompt();
        assert_eq!(self.notes_on_disk(), Vec::<String>::new());
        assert_eq!((self.st.view.ui.screen, self.st.ident.is_none()), (Route::Onboarding, true));
    }

    /// The prompt before a key is replaced or removed, if it is up, is passed.
    fn pass_prompt(&mut self) {
        let here = self.st.keys.material.here_after_prompt();
        self.st.finish_person(here);
        self.effects();
    }

    /// The files with the wallet's decrypted notes and its notebook names.
    fn notes_on_disk(&self) -> Vec<String> {
        let names = std::fs::read_dir(&self.st.data_dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap());
        names.filter(|n| n.starts_with("store-") || n.starts_with("notebooks-")).collect()
    }

    /// Create a wallet, with the words written down and asked back.
    fn create(&mut self) {
        self.tap(OnboardingAction::DoorCreateDevice(12));
        self.tap(BackupWordsAction::BackupContinue);
        let phrase = self.st.keys.pending_mnemonic.clone().expect("a staged phrase");
        let words: Vec<&str> = phrase.split(' ').collect();
        let answer: Vec<&str> = self.st.quiz_indices.iter().map(|i| words[*i]).collect();
        self.tap(QuizAction::QuizSubmit(crate::Secret::from(answer.join(" ").as_str())));
        assert!(self.st.ident.is_some(), "{}", self.status());
    }

    fn import(&mut self, phrase: &str) {
        self.tap(OnboardingAction::DoorImport);
        self.tap(OnboardingAction::CreateAcknowledgeReplace);
        self.tap(ImportKeyAction::ImportConfirm(crate::Secret::from(phrase)));
        self.pass_prompt();
        assert!(self.st.ident.is_some(), "{}", self.status());
    }

    /// What Quantum keys shows: the state, the key's line and the message.
    fn quantum_screen(&self) -> (QuantumKeyState, &str, &str) {
        let v = &self.st.view;
        (v.quantum_keys.pq_key_state, &v.ui.pq_import_fp, &v.quantum_keys.pq_import_error)
    }
}

#[test]
fn a_new_wallet_has_no_quantum_key_of_the_erased_one() {
    for (phrase, generated) in [(OTHER, false), (ABANDON, true)] {
        let mut app = launched(true, if generated { Ok(None) } else { armor(7) });
        app.tap(SettingsAction::OpenPqKeys);
        if generated {
            app.tap(QuantumKeysAction::PqGenerate);
        }
        assert_eq!(app.quantum_screen().0, QuantumKeyState::Ready);
        app.erase();
        assert_eq!(app.status(), "", "nothing to say: both are gone");
        assert!(app.st.keys.pq_imported.is_none());
        assert_eq!(app.quantum_screen(), (QuantumKeyState::default(), "", ""));
        app.import(phrase);
        app.tap(SettingsAction::OpenPqKeys);
        assert_eq!(app.quantum_screen(), (QuantumKeyState::None, "", ""), "generated={generated}");
    }
}

/// The read began before the erase; it answers on Welcome, or once the next
/// wallet, which may be the same one, is open and has its own question out.
#[test]
fn a_quantum_read_that_ends_after_the_erase_changes_nothing() {
    for (phrase, opened) in [(ABANDON, false), (ABANDON, true), (OTHER, true)] {
        let mut app = launched(false, armor(7));
        app.open_note_to_self();
        assert_eq!(asks(), [true]);
        app.erase();
        if !opened {
            app.quantum(0, QuantumAnswer::Read(armor(7)));
            assert!(app.st.keys.pq_imported.is_none());
            assert_eq!((app.st.view.ui.screen, app.status()), (Route::Onboarding, ""));
        }
        app.import(phrase);
        app.open_note_to_self();
        assert_eq!(asks(), [true, true], "the new wallet asks itself");
        if opened {
            app.quantum(0, QuantumAnswer::Read(armor(7)));
            assert!(app.st.keys.pq_imported.is_none());
            assert_eq!(app.st.view.compose.pq_key_state, QuantumKeyState::Checking);
        }
        app.quantum(1, QuantumAnswer::Read(read_quantum_key()));
        assert!(app.st.keys.pq_imported.is_none());
        assert_eq!(app.st.view.compose.pq_key_state, QuantumKeyState::None);
    }
}

#[test]
fn an_erase_that_leaves_a_key_says_which() {
    let probes = [Ok(true), Err("no answer".to_string())];
    for (seed, quantum) in [(true, false), (false, true), (true, true)] {
        for probe in &probes {
            let mut app = launched(true, armor(7));
            app.st.auto_unlock = true;
            if seed {
                SEED_KEPT.with(|s| *s.borrow_mut() = Some(probe.clone()));
            }
            if quantum {
                quantum_delete_fails();
                if let Err(e) = &probe {
                    SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().item = Err(e.clone()));
                }
            }
            app.erase();
            let said = app.status().to_string();
            assert_eq!(said, copy::erase_incomplete(!seed, !quantum));
            assert_eq!((said.contains("wallet key"), said.contains("quantum key")), (seed, quantum), "{said}");
            // A seed that may be there keeps its door and the question before a create.
            assert_eq!((app.st.view.onboarding.saved_key_present, app.st.view.onboarding.create_replaces_saved), (seed, seed));
            assert!(app.st.keys.pq_imported.is_none() && !app.st.has_material() && !app.st.auto_unlock);
        }
    }
    // The saved seed is known to be lost: its card stays, without the door.
    let mut app = launched(true, Ok(None));
    app.st.view.onboarding.set_key_lost();
    SEED_KEPT.with(|s| *s.borrow_mut() = Some(Ok(true)));
    app.erase();
    assert!(app.st.view.onboarding.key_lost && !app.st.view.onboarding.saved_key_present);
}

/// An erase that leaves the quantum key, then each way to a new wallet.
fn a_new_wallet_after_a_left_key(door: usize, deletes_again: bool) -> App {
    let mut app = launched(true, armor(7));
    quantum_delete_fails();
    app.erase();
    SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().keeps = !deletes_again);
    match door {
        0 => app.create(),
        1 => app.import(OTHER),
        _ => app.import(&"11".repeat(32)), // a single key lands on Home
    }
    assert_eq!(app.st.view.ui.screen, if door == 2 { Route::Home } else { Route::Notebooks });
    assert_eq!((reads(), asks().len()), (0, 0), "deleted before it can be read");
    app
}

/// The list of the new notebooks says it too.
#[test]
fn a_left_quantum_key_is_said_over_the_new_list() {
    let mut app = launched(true, armor(7));
    app.st.keys.nbk = crate::app::nbk::Notebooks::new(true);
    quantum_delete_fails();
    app.erase();
    SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().keeps = true);
    app.import(OTHER);
    assert_eq!((app.st.view.ui.screen, app.status()), (Route::NbkList, copy::QUANTUM_KEY_LEFT));
}

#[test]
fn a_new_wallet_deletes_the_quantum_key_an_erase_left() {
    for door in 0..3 {
        let mut app = a_new_wallet_after_a_left_key(door, true);
        assert_ne!(app.status(), copy::QUANTUM_KEY_LEFT);
        assert!(matches!(read_quantum_key(), Ok(None)));
        app.tap(SettingsAction::OpenPqKeys);
        assert_eq!(app.quantum_screen(), (QuantumKeyState::None, "", ""));
    }
}

#[test]
fn a_new_wallet_says_that_the_old_quantum_key_is_still_there() {
    for door in 0..3 {
        let mut app = a_new_wallet_after_a_left_key(door, false);
        assert_eq!(app.status(), copy::QUANTUM_KEY_LEFT);
        // The scan that starts on landing does not wipe it; its failure shows.
        for (text, shown) in [(copy::SYNCING, copy::QUANTUM_KEY_LEFT), ("", copy::QUANTUM_KEY_LEFT), (copy::SYNC_FAILED, copy::SYNC_FAILED), ("", copy::QUANTUM_KEY_LEFT)] {
            app.st.set_sync_status(text);
            app.effects();
            assert_eq!(app.status(), shown);
        }
        // Quantum keys shows the key; from then on it is known.
        app.tap(SettingsAction::OpenPqKeys);
        assert_eq!((app.quantum_screen().0, app.status()), (QuantumKeyState::Ready, ""));
        app.tap(UiAction::SelectTab(ShellTab::Notes));
        assert_ne!(app.status(), copy::QUANTUM_KEY_LEFT);
    }
}

/// A scan for the same address may still run when the new wallet lands: then no
/// "Syncing" takes the place of what the erase said, and an import does not
/// clear it. Every such line is out of date once a wallet is open.
#[test]
fn what_the_erase_said_does_not_outlive_the_landing() {
    let lines = [(true, false), (false, true), (false, false)].map(|(seed, quantum)| copy::erase_incomplete(seed, quantum));
    for door in 0..3 {
        for deletes_again in [false, true] {
            let mut app = a_new_wallet_after_a_left_key(door, deletes_again);
            for line in lines {
                app.st.view.ui.status = line.into();
                app.effects();
                assert_eq!(app.status(), if deletes_again { "" } else { copy::QUANTUM_KEY_LEFT }, "door {door}: {line}");
            }
            for other in [copy::SYNC_FAILED, "saved public key"] {
                app.st.view.ui.status = other.into();
                app.effects();
                assert_eq!(app.status(), other);
            }
        }
    }
}

/// Only an erase that left a key makes an import delete one, and the wallet that
/// was to be erased keeps its own when it is opened again.
#[test]
fn a_quantum_key_that_no_erase_left_is_kept() {
    let mut app = launched(true, Ok(None));
    app.erase();
    SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().item = armor(7));
    app.import(OTHER);
    assert!(matches!(read_quantum_key(), Ok(Some(_))));

    let mut app = launched(true, armor(7));
    SEED_KEPT.with(|s| *s.borrow_mut() = Some(Ok(true)));
    quantum_delete_fails();
    app.erase();
    app.st.activate_restored(ABANDON.to_string().into(), true);
    app.effects();
    assert!(app.st.ident.is_some() && !app.st.keys.pq_look.left);
    assert_ne!(app.status(), copy::QUANTUM_KEY_LEFT);
    assert!(matches!(read_quantum_key(), Ok(Some(_))));
}

#[test]
fn a_failed_remove_keeps_the_quantum_key_shown() {
    let mut app = launched(true, armor(7));
    app.tap(SettingsAction::OpenPqKeys);
    let line = app.quantum_screen().1.to_string();
    assert!(!line.is_empty());
    quantum_delete_fails();
    for _ in 0..2 {
        app.tap(QuantumKeysAction::PqImportRemove);
        assert_eq!(app.quantum_screen(), (QuantumKeyState::Saved, line.as_str(), copy::QUANTUM_KEY_NOT_REMOVED));
        assert!(app.st.keys.pq_imported.is_none(), "read again before a note is sealed to it");
    }
    // The delete spoiled what it left: that is what is said the next time.
    SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().item = lost());
    app.tap(SettingsAction::OpenPqKeys);
    let shown = (QuantumKeyState::Lost, copy::QUANTUM_KEY_LOST_CARD);
    assert_eq!((app.quantum_screen().0, app.quantum_screen().1), shown);
    app.tap(QuantumKeysAction::PqImportRemove);
    assert_eq!(app.quantum_screen(), (shown.0, shown.1, copy::QUANTUM_KEY_NOT_REMOVED));
    SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().keeps = false);
    app.tap(QuantumKeysAction::PqImportRemove);
    assert_eq!(app.quantum_screen(), (QuantumKeyState::None, "", ""));
}

/// An erase that leaves both keys, with "Ask to unlock" on, or neither.
/// `during` happens while its own prompt is up.
fn erased(left: bool, during: impl FnOnce(&mut State)) -> App {
    let mut app = launched(true, armor(7));
    app.st.can_ask_to_unlock = true;
    SCRIPTED_PERSON.with(|s| *s.borrow_mut() = Some(Vec::new()));
    if left {
        SEED_KEPT.with(|s| *s.borrow_mut() = Some(Err("no answer".into())));
        quantum_delete_fails();
    }
    app.erase_and(during);
    app
}

fn door(app: &App) -> (bool, bool) {
    (app.st.view.onboarding.saved_key_present, app.st.view.onboarding.create_replaces_saved)
}

/// The boot check began before the erase and answers after it, whatever it
/// found: Welcome shows what the erase found out, and no prompt follows.
#[test]
fn a_boot_answer_from_before_the_erase_changes_nothing() {
    type Answer = fn(&State) -> BootAnswer;
    let answers: [(&str, Answer); 6] = [
        ("read", |st| read_for_boot(&st.keys.material, true, || super::unlock_tests::key(ABANDON))),
        ("cancelled", |st| read_for_boot(&st.keys.material, true, || Err("cancelled".into()))),
        ("lost", |st| read_for_boot(&st.keys.material, true, lost)),
        ("nothing saved", |st| read_for_boot(&st.keys.material, true, || Ok(None))),
        ("without a prompt", |st| read_for_boot(&st.keys.material, false, || super::unlock_tests::key(ABANDON))),
        ("away, not asked", |_| BootAnswer::NotAsked),
    ];
    for left in [false, true] {
        for (what, answer) in &answers {
            let mut app = erased(left, State::begin_boot_saved_key_check);
            assert!(app.st.view.onboarding.welcome_busy, "{what}: Welcome waits for the answer");
            let said = app.status().to_string();
            assert_eq!(said, copy::erase_incomplete(!left, !left));
            let alive = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
            let r = answer(&app.st);
            SCRIPTED_BOOT.with(|s| *s.borrow_mut() = Some(Vec::new()));
            app.st.apply_boot_answer(Ok(r), &alive);
            app.st.unlock_on_return(&alive);
            app.effects();
            assert_eq!(SCRIPTED_BOOT.with(|s| s.borrow_mut().take()), Some(vec![]), "{what}: no prompt");
            assert!(app.st.ident.is_none() && !app.st.has_material(), "{what}: the wallet stays erased");
            assert_eq!((app.status(), door(&app), app.st.view.onboarding.key_lost), (said.as_str(), (left, left), false), "{what}");
            assert!(!app.st.view.onboarding.welcome_busy, "{what}");
            assert_eq!(app.st.keys.pq_look.left, left, "{what}");
        }
        // The check that only looks, with the setting for automatic unlock off.
        for found in [false, true] {
            let mut app = erased(left, State::begin_boot_saved_key_check);
            app.st.apply_saved_key_probe(found);
            app.effects();
            assert_eq!((door(&app), app.st.view.onboarding.welcome_busy), ((left, left), false), "found={found}");
        }
    }
}

/// The door of a seed that may be left, answered without a key: the quantum key
/// that was left is still remembered, and deleted before the next wallet.
#[test]
fn a_restore_without_a_key_still_remembers_the_left_quantum_key() {
    let ends: [(super::unlock_tests::Answer, bool, bool); 3] =
        [(Err("cancelled".into()), true, false), (lost(), false, true), (Ok(None), false, false)];
    for (answer, door_stays, card) in ends {
        let mut app = erased(true, |_| ());
        assert!(app.st.begin_restore_saved_key());
        app.st.finish_restore(answer);
        app.effects();
        let v = &app.st.view.onboarding;
        assert_eq!((v.saved_key_present, v.key_lost, app.st.keys.pq_look.left), (door_stays, card, true));
        SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().keeps = false);
        app.import(OTHER);
        assert!(matches!(read_quantum_key(), Ok(None)));
        assert!(!app.st.keys.pq_look.left && !app.st.view.onboarding.key_lost);
    }
}

/// The prompt that turns "Ask to unlock" off is still up when the wallet goes:
/// its answer neither changes the setting nor hides that a key may be left.
#[test]
fn the_ask_to_unlock_answer_after_an_erase_changes_nothing() {
    for passed in [false, true] {
        let mut app = erased(true, |st| st.ask_off = AskOff::Asked);
        let said = app.status().to_string();
        assert_eq!(said, copy::erase_incomplete(false, false));
        assert!(app.st.prompt_is_up(), "still up: no second one");
        app.st.finish_ask_off(passed);
        assert_eq!(app.status(), said);
        assert!(app.st.asks_to_unlock() && !app.st.prompt_is_up());
    }
}

/// What this build offers is known at boot only, so it outlives an erase. The names, notes and
/// addresses of the erased wallet do not.
#[test]
fn an_erase_empties_the_new_notebooks_and_keeps_that_they_are_offered() {
    for offered in [true, false] {
        let mut app = launched(false, Ok(None));
        let full = fixture("nbk-add-bitcoin-used").unwrap();
        let v = &mut app.st.view;
        (v.nbk_list, v.nbk, v.nbk_add_bitcoin) = (full.nbk_list, full.nbk, full.nbk_add_bitcoin);
        let write = fixture("nbk-write-password").unwrap().nbk_write;
        assert!(write.fields == NbkFields::Typing && !write.text.is_empty() && !write.password.is_empty());
        v.nbk_write = write;
        v.nbk_review = fixture("nbk-review").unwrap().nbk_review;
        v.nbk_sent = fixture("nbk-sent").unwrap().nbk_sent;
        v.nbk_faster = fixture("nbk-faster").unwrap().nbk_faster;
        let page = |name: &str| fixture(name).unwrap();
        v.nbk_own_card = page("nbk-own-card").nbk_own_card;
        v.nbk_record_card = page("nbk-record-card").nbk_record_card;
        v.nbk_card_settings = page("nbk-card-settings").nbk_card_settings;
        v.nbk_contacts = page("nbk-contacts").nbk_contacts;
        v.nbk_add_contact = page("nbk-add-contact").nbk_add_contact;
        v.nbk_contact = page("nbk-contact").nbk_contact;
        v.nbk_compare = page("nbk-compare").nbk_compare;
        v.nbk_note_page = page("nbk-note-page").nbk_note_page;
        v.nbk_close = page("nbk-close-address").nbk_close;
        v.nbk_step_review = page("nbk-step-review").nbk_step_review;
        v.nbk_bitcoin = page("nbk-bitcoin").nbk_bitcoin;
        v.nbk_received_sats = page("nbk-received-sats").nbk_received_sats;
        v.nbk_phrase = page("nbk-backup-words").nbk_phrase;
        v.nbk_list.offered = offered;
        assert!(!v.nbk_list.rows.is_empty() && !v.nbk.notes.is_empty() && !v.nbk_add_bitcoin.address.is_empty());
        app.erase();
        let v = &app.st.view;
        assert_eq!(v.nbk_list, NbkListView { offered, ..Default::default() });
        assert!(v.nbk == NbkView::default() && v.nbk_add_bitcoin == NbkAddBitcoinView::default(), "{offered}");
        assert!(v.nbk_write == NbkWriteView::default() && *v.nbk_review == NbkReviewView::default(), "{offered}");
        assert!(v.nbk_sent == NbkSentView::default() && *v.nbk_faster == NbkFasterView::default(), "{offered}");
        assert_eq!(v.nbk_write.fields, NbkFields::Clear, "the client empties what was typed");
        assert!(*v.nbk_own_card == NbkOwnCardView::default() && *v.nbk_record_card == NbkRecordCardView::default(), "{offered}");
        assert!(*v.nbk_card_settings == NbkCardSettingsView::default() && v.nbk_contacts == NbkContactsView::default(), "{offered}");
        assert!(*v.nbk_add_contact == NbkAddContactView::default() && *v.nbk_contact == NbkContactView::default(), "{offered}");
        assert!(v.nbk_compare == NbkCompareView::default() && *v.nbk_note_page == NbkNoteView::default(), "{offered}");
        assert!(*v.nbk_close == NbkCloseView::default() && *v.nbk_step_review == NbkStepReviewView::default(), "{offered}");
        assert!(v.nbk_bitcoin == NbkBitcoinView::default() && *v.nbk_received_sats == NbkReceivedSatsView::default(), "{offered}");
        assert!(v.nbk_phrase == NbkPhraseView::default(), "{offered}");
        let typed = [v.nbk_record_card.fields, v.nbk_add_contact.fields, v.nbk_contact.fields, v.nbk_close.fields];
        assert_eq!(typed, [NbkFields::Clear; 4]);
    }
}
