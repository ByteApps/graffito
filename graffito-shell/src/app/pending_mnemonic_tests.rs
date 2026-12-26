//! The staged recovery phrase (`State::pending_mnemonic`) lives only for the
//! create flow it was minted in. A create door stages it; the quiz pass
//! consumes it; and every OTHER way out of onboarding drops it too:
//! importing a key, restoring or auto-unlocking the saved key, an
//! account-picker switch, and an identity reset. Before this, those exits
//! left the phrase in memory as a plain `String`, where a later backup or
//! quiz screen could show or check it against a different identity.
//!
//! Navigation inside the create flow (backup words, quiz, regenerate) keeps
//! it: the positive controls below would fail if a clear ran there.

use super::*;
use crate::{Action, OnboardingAction as O, TestHost};
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::sync::Arc;

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

fn stub() -> State {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!(
        "graffito-pending-mnemonic-tests-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir;
    st.view.ui.screen = Route::Onboarding;
    st
}

/// One action the way the driver runs it: handler, queued effects, settle.
fn run(st: &mut State, a: impl Into<Action>) {
    st.dispatch_for_test(a.into());
    for _ in 0..4 {
        let effects = std::mem::take(&mut st.effects);
        if effects.is_empty() {
            break;
        }
        for e in effects {
            let crate::Effect::Invoke(a) = e;
            st.dispatch_for_test(a);
        }
    }
    st.settle_screens();
}

/// A fresh install on Welcome that tapped "Create a new key": a 12-word
/// phrase is staged and the write-it-down screen is up.
fn staged() -> State {
    let mut st = stub();
    st.settle_screens();
    run(&mut st, O::DoorCreateDevice(12));
    assert_eq!(st.view.ui.screen, Route::BackupWords);
    assert!(st.keys.pending_mnemonic.is_some(), "the door staged a phrase");
    assert_eq!(st.view.ui.backup_word_list.len(), 12, "the grid shows it");
    st
}

/// Back out of the create flow to Welcome with the header chevron: the same
/// `nav_back` the driver's `UiAction::NavBack` arm runs (the test `run`
/// helper does not route Ui actions, and a Driver is one-per-process).
fn back_to_welcome(st: &mut State) {
    assert_eq!(st.view.ui.screen, Route::BackupWords);
    assert!(st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}));
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding);
}

/// Nothing of a staged phrase is left: neither the State copy nor the
/// write-it-down grid's two view copies.
fn assert_no_phrase(st: &State, ctx: &str) {
    assert!(st.keys.pending_mnemonic.is_none(), "{ctx}: the staged phrase is still held");
    assert!(st.pending_mnemonic_for_test().is_none(), "{ctx}");
    assert!(st.view.ui.backup_words.is_empty(), "{ctx}: the word grid still shows the phrase");
    assert!(st.view.ui.backup_word_list.is_empty(), "{ctx}: the word list still holds the phrase");
    assert!(st.view.quiz.quiz_answer.is_empty(), "{ctx}: the quiz answer still holds three words");
}

fn quiz_answer(st: &State) -> crate::Secret {
    let phrase = st.keys.pending_mnemonic.clone().expect("a staged phrase");
    let words: Vec<&str> = phrase.split(' ').collect();
    crate::Secret::from(st.quiz_indices.iter().map(|i| words[*i]).collect::<Vec<_>>().join(" "))
}

// ---- exits that must drop the phrase ----------------------------------------

#[test]
fn importing_a_different_key_drops_the_staged_phrase() {
    // No hop back to Welcome first: that alone drops the phrase now, and
    // this test is about the import's own clear (any route that reaches
    // ImportConfirm with a phrase still staged). The import DOOR is refused
    // off Welcome since `welcome_busy` (2026-12-20), so the confirm is sent
    // straight from the staged state.
    let mut st = staged();
    let route = st.view.ui.screen;
    run(&mut st, O::DoorImport);
    assert_eq!(st.view.ui.screen, route, "the door is refused off Welcome");
    assert!(st.keys.pending_mnemonic.is_some(), "a refused door leaves the phrase staged");
    run(&mut st, crate::ImportKeyAction::ImportConfirm(crate::Secret::from(ABANDON)));
    assert!(st.has_material(), "the import activated");
    assert_eq!(st.material_for_test().as_deref().map(String::as_str), Some(ABANDON));
    assert_no_phrase(&st, "after an import");
}

/// Handler-level control: the import handler clears only after a
/// SUCCESSFUL activate, never before it. A user cannot reach import with a
/// phrase staged any more (back to Welcome drops it), so this sends the
/// failing ImportConfirm straight from the staged state.
#[test]
fn a_failed_import_does_not_clear_before_activating() {
    let mut st = staged();
    let phrase = st.keys.pending_mnemonic.clone();
    run(&mut st, crate::ImportKeyAction::ImportConfirm(crate::Secret::from("abandon abandon zzzz")));
    assert!(!st.has_material());
    assert_eq!(st.keys.pending_mnemonic, phrase, "a failed import leaves the state as it was");
}

/// Back from the write-it-down screen to Welcome: nothing can resume that
/// phrase (every create door stages a new one), so it goes with its grid.
#[test]
fn back_to_welcome_drops_the_staged_phrase() {
    let mut st = staged();
    back_to_welcome(&mut st);
    assert_no_phrase(&st, "after back to Welcome");
}

/// Three words of the now-live seed sat in the quiz answer after the pass.
#[test]
fn the_quiz_pass_wipes_the_typed_answer() {
    let mut st = staged();
    run(&mut st, crate::BackupWordsAction::BackupContinue);
    let answer = quiz_answer(&st);
    crate::ViewInput::QuizAnswer(answer.clone()).apply(&mut st.view);
    assert!(!st.view.quiz.quiz_answer.is_empty());
    run(&mut st, crate::QuizAction::QuizSubmit(answer));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert_no_phrase(&st, "after the quiz pass");
}

#[test]
fn an_identity_reset_drops_the_staged_phrase() {
    let mut st = staged();
    // The confirmed step of Settings' reset (the test `run` helper does not
    // route Modals actions).
    st.on_open_reset_confirm();
    st.dispatch_modals(crate::ModalsAction::ResetIdentity);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_no_phrase(&st, "after a reset");
}

#[test]
fn restoring_the_saved_key_from_the_onboarding_door_drops_the_staged_phrase() {
    // No hop back to Welcome first (that alone drops the phrase now); the
    // restore's own clear is what is under test.
    let mut st = staged();
    // What `RestoreSavedKey`'s worker hands back on success.
    st.activate_restored(ABANDON.to_string().into(), true);
    assert_eq!(st.material_for_test().as_deref().map(String::as_str), Some(ABANDON));
    assert_no_phrase(&st, "after a restore");
}

/// The boot auto-unlock answering late, while the user is already writing
/// down a fresh phrase, is the same exit: the saved key is now live.
#[test]
fn a_late_boot_auto_unlock_drops_the_staged_phrase() {
    let mut st = staged();
    st.apply_unlock_result(Ok(Some(ABANDON.to_string().into())));
    assert_eq!(st.material_for_test().as_deref().map(String::as_str), Some(ABANDON));
    assert_no_phrase(&st, "after the boot unlock");
}

#[test]
fn an_account_picker_switch_drops_the_staged_phrase() {
    let mut st = stub();
    run(&mut st, O::DoorImport);
    run(&mut st, crate::ImportKeyAction::ImportConfirm(crate::Secret::from(ABANDON)));
    assert!(st.has_material());
    // A phrase left staged alongside a live identity (the state the other
    // exits used to leave behind).
    let stale = "stale phrase".to_string();
    set_backup_words(&*st.host, &mut st.view, &stale);
    st.keys.pending_mnemonic = Some(Zeroizing::new(stale));
    st.view.account_picker.account_pick_mode = "switch".into();
    run(&mut st, crate::AccountPickerAction::PickAccount(1));
    assert_eq!(st.account, 1, "the switch activated account 1");
    assert_no_phrase(&st, "after an account switch");
}

// ---- positive controls: the create flow still owns its phrase ---------------

#[test]
fn navigation_inside_the_create_flow_keeps_the_phrase_and_the_quiz_consumes_it() {
    let mut st = staged();
    run(&mut st, crate::BackupWordsAction::RegenerateWords);
    assert!(st.keys.pending_mnemonic.is_some(), "regenerate restages, never clears");
    run(&mut st, crate::BackupWordsAction::BackupContinue);
    assert_eq!(st.view.ui.screen, Route::Quiz);
    assert!(st.keys.pending_mnemonic.is_some(), "the quiz needs the phrase");
    let phrase = st.keys.pending_mnemonic.clone().unwrap();
    // A wrong answer keeps it for the retry.
    run(&mut st, crate::QuizAction::QuizSubmit(crate::Secret::from("zzzz zzzz zzzz")));
    assert_eq!(st.view.ui.screen, Route::Quiz);
    assert_eq!(st.keys.pending_mnemonic.as_ref(), Some(&phrase));
    let answer = quiz_answer(&st);
    run(&mut st, crate::QuizAction::QuizSubmit(answer));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert_eq!(st.material_for_test().as_deref().map(String::as_str), Some(phrase.as_str()), "the quiz activated the staged phrase");
    assert_no_phrase(&st, "after the quiz pass");
}
