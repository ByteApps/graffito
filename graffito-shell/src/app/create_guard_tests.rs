//! The saved-wallet create guard (Sal, 2026-12-18): "Create a new key" asks
//! the user to confirm replacing the saved wallet WHENEVER a saved wallet is
//! on the phone, not only once its key is reported lost. The key-lost flag
//! lives in memory only, so after a relaunch with auto-unlock off Welcome
//! offered "Create a new key" next to "Continue with saved key" and a create
//! silently replaced the saved blob; with auto-unlock on the same doors showed
//! until the off-thread unlock answered.
//!
//! The shell refuses every create path while [`State::create_replaces_saved`]
//! holds (the saved file was found, the boot unlock is pending, or key-lost)
//! unless `OnboardingAction::CreateAcknowledgeReplace` came first, and
//! publishes the same predicate as `OnboardingView::create_replaces_saved`
//! so the client's confirmation and the refusal never disagree. While ONLY
//! the boot check guards a create (nothing found yet), a create door is held
//! instead and released when the check answers (the tests at the end). Import is
//! never guarded. Nothing here deletes, re-wraps or generates a key, and a
//! refused create leaves the saved blob and `auto_unlock` untouched.

use super::*;
use crate::copy::{KEYSTORE_KEY_LOST_REPLACE_WARNING, SAVED_WALLET_REPLACE_TITLE, SAVED_WALLET_REPLACE_WARNING};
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
        "graffito-create-guard-tests-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir;
    st.view.ui.screen = Route::Onboarding;
    st
}

/// A relaunch with auto-unlock OFF that found the saved wallet file: the boot
/// probe writes the VIEW field only (`driver.rs` / `src/lib.rs`), exactly as
/// here. No key-lost, no State-side flag.
fn saved_file_found() -> State {
    let mut st = stub();
    st.view.onboarding.saved_key_present = true;
    st.settle_screens();
    st
}

/// A relaunch with auto-unlock ON, before the off-thread unlock answers.
fn unlock_pending() -> State {
    let mut st = stub();
    st.auto_unlock = true;
    st.save_config();
    st.begin_boot_saved_key_check();
    st.settle_screens();
    st
}

/// Run one action the way the driver does: the handler, its queued effects,
/// then the settle that precedes every publish.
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

/// Every create action a client can send, with the route it lands on once
/// allowed (the same list as the key-lost guard's).
fn create_actions() -> Vec<(&'static str, Vec<Action>, Route)> {
    use crate::EntropySourceAction;
    vec![
        ("device-24", vec![O::DoorCreateDevice(24).into()], Route::BackupWords),
        ("device-12", vec![O::DoorCreateDevice(12).into()], Route::BackupWords),
        ("device-18", vec![O::DoorCreateDevice(18).into()], Route::BackupWords),
        ("dice", vec![O::DoorCreateDice(24).into()], Route::Dice),
        ("salt", vec![O::DoorCreateWithSalt(24).into()], Route::BackupWords),
        ("slint-door", vec![O::DoorCreate(24).into()], Route::EntropySource),
        ("pick-device", vec![EntropySourceAction::PickEntropySource("device".into()).into()], Route::BackupWords),
        ("pick-dice", vec![EntropySourceAction::PickEntropySource("dice".into()).into()], Route::Dice),
    ]
}

fn prepare(st: &mut State) {
    st.view.backup_words.entropy_salt = "my own randomness".into();
    st.new_word_count = 24;
}

fn config_text(st: &State) -> String {
    std::fs::read_to_string(st.data_dir.join("config.json")).unwrap_or_default()
}

fn assert_refused(st: &mut State, name: &str, actions: Vec<Action>) {
    let before = st.view.clone();
    let config = config_text(st);
    let auto = st.auto_unlock;
    for a in actions {
        run(st, a);
    }
    assert_eq!(st.view, before, "{name}: a refused create changes nothing");
    assert!(st.pending_mnemonic.is_none(), "{name}: no phrase was generated");
    assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}");
    assert_eq!(st.auto_unlock, auto, "{name}: auto_unlock untouched");
    assert_eq!(config_text(st), config, "{name}: the config is not rewritten");
    assert!(!st.has_material(), "{name}: nothing was activated");
}

fn assert_runs(st: &mut State, name: &str, actions: Vec<Action>, lands: Route) {
    for a in actions {
        run(st, a);
    }
    assert_eq!(st.view.ui.screen, lands, "{name}");
}

// ---- refused with a saved file, no key-lost ----------------------------------

#[test]
fn every_create_is_refused_with_a_saved_file_and_no_key_lost() {
    for (name, actions, _) in create_actions() {
        let mut st = saved_file_found();
        prepare(&mut st);
        assert!(!st.view.onboarding.key_lost);
        assert_refused(&mut st, name, actions);
    }
}

#[test]
fn every_create_runs_after_the_acknowledgement() {
    for (name, actions, lands) in create_actions() {
        let mut st = saved_file_found();
        prepare(&mut st);
        run(&mut st, O::CreateAcknowledgeReplace);
        assert_eq!(st.create_replace_ack, CreateReplaceAck::SavedWallet, "{name}");
        assert_runs(&mut st, name, actions, lands);
    }
}

/// The key-lost action is kept as an alias: an older client that sends it
/// with a saved file gets the same acknowledgement.
#[test]
fn the_key_lost_action_is_an_alias() {
    let mut st = saved_file_found();
    run(&mut st, O::KeyLostAcknowledgeReplace);
    assert_eq!(st.create_replace_ack, CreateReplaceAck::SavedWallet);
    assert_runs(&mut st, "alias", vec![O::DoorCreateDevice(24).into()], Route::BackupWords);
}

/// Negative control: with no saved file, no pending unlock and no key-lost,
/// nothing is guarded and an acknowledgement is ignored (it cannot pre-open
/// the guard for a saved file found later).
#[test]
fn creates_are_unguarded_without_a_saved_file_and_a_stale_ack_is_ignored() {
    for (name, actions, lands) in create_actions() {
        let mut st = stub();
        prepare(&mut st);
        st.settle_screens();
        assert!(!st.view.onboarding.create_replaces_saved, "{name}");
        assert_runs(&mut st, name, actions, lands);
    }
    let mut st = stub();
    run(&mut st, O::CreateAcknowledgeReplace);
    assert_eq!(st.create_replace_ack, CreateReplaceAck::None, "ignored: nothing to replace");
    st.view.onboarding.saved_key_present = true;
    st.settle_screens();
    run(&mut st, O::DoorCreateDevice(24));
    assert_eq!(st.view.ui.screen, Route::Onboarding, "the stale ack did not open the guard");
}

#[test]
fn import_is_never_blocked_with_a_saved_file_or_a_pending_unlock() {
    for (ctx, mut st) in [("saved file", saved_file_found()), ("pending unlock", unlock_pending())] {
        run(&mut st, O::DoorImport);
        assert_eq!(st.view.ui.screen, Route::ImportKey, "{ctx}");
        run(&mut st, crate::ImportKeyAction::ImportConfirm(crate::Secret::from(ABANDON)));
        assert_eq!(st.view.ui.screen, Route::Notebooks, "{ctx}");
        assert!(st.has_material(), "{ctx}");
    }
}

// ---- the auto-unlock-on relaunch, before the unlock result --------------------

#[test]
fn every_create_is_refused_while_the_boot_unlock_is_pending() {
    for (name, actions, _) in create_actions() {
        let mut st = unlock_pending();
        prepare(&mut st);
        // What the boot leaves before the result: no probe ran, so neither
        // presence field is set. Only the pending unlock guards it.
        assert!(!st.view.onboarding.saved_key_present && !st.saved_key_present);
        assert!(st.view.onboarding.create_replaces_saved, "{name}: published before the result");
        assert!(st.view.onboarding.create_guard_pending, "{name}: clients hold a create until the result");
        assert_refused(&mut st, name, actions);
    }
    // An acknowledgement while only the pending check holds is ignored: the
    // user cannot have seen what a create would replace (Fable note 4).
    let mut st = unlock_pending();
    prepare(&mut st);
    run(&mut st, O::CreateAcknowledgeReplace);
    assert_eq!(st.create_replace_ack, CreateReplaceAck::None, "ack while pending is ignored");
    assert_refused(&mut st, "ack while pending", vec![O::DoorCreateDevice(24).into()]);
}

/// The defect an accepted-blind acknowledgement would leave: sent while the
/// boot check is pending, it must not survive an answer that says a wallet is
/// there. The create is still refused until a fresh acknowledgement.
#[test]
fn an_ack_sent_while_pending_does_not_survive_an_answer_that_finds_a_wallet() {
    type Answer = fn(&mut State);
    let answers: [(&str, Answer); 3] = [
        ("unlock cancelled", |st| st.apply_unlock_result(Err("cancelled".into()))),
        ("unlock keystore failure", |st| st.apply_unlock_result(Err("keystore failure".into()))),
        ("probe found", |st| st.apply_saved_key_probe(true)),
    ];
    for (name, answer) in answers {
        let mut st = unlock_pending();
        prepare(&mut st);
        run(&mut st, O::CreateAcknowledgeReplace);
        answer(&mut st);
        st.settle_screens();
        assert!(st.view.onboarding.create_replaces_saved && !st.view.onboarding.create_guard_pending, "{name}");
        assert_refused(&mut st, name, vec![O::DoorCreateDevice(24).into()]);
        run(&mut st, O::CreateAcknowledgeReplace);
        assert_eq!(st.create_replace_ack, CreateReplaceAck::SavedWallet, "{name}: asked after the answer");
        assert_runs(&mut st, name, vec![O::DoorCreateDevice(24).into()], Route::BackupWords);
    }
}

/// The unlock's answer decides it: no saved key ends the guard (an
/// acknowledgement sent meanwhile was ignored); a cancelled or failed unlock keeps it
/// (the saved key is still there); key-lost keeps it with key-lost rules.
#[test]
fn the_unlock_result_replaces_the_pending_guard() {
    let mut st = unlock_pending();
    st.apply_unlock_result(Ok(None));
    st.settle_screens();
    assert!(!st.boot_check_pending && !st.view.onboarding.create_guard_pending);
    assert!(!st.view.onboarding.create_replaces_saved, "no saved key: nothing to replace");
    assert_runs(&mut st, "after none", vec![O::DoorCreateDevice(24).into()], Route::BackupWords);

    for e in ["cancelled", "keystore failure"] {
        let mut st = unlock_pending();
        st.apply_unlock_result(Err(e.into()));
        st.settle_screens();
        assert!(st.view.onboarding.create_replaces_saved, "{e}: the saved key is still there");
        assert!(!st.view.onboarding.create_guard_pending, "{e}: the check answered");
        assert_refused(&mut st, e, vec![O::DoorCreateDevice(24).into()]);
    }

    let mut st = unlock_pending();
    st.apply_unlock_result(Err(keychain::KEY_LOST.to_string()));
    st.settle_screens();
    assert!(st.view.onboarding.key_lost && st.view.onboarding.create_replaces_saved);
    assert_eq!(st.view.onboarding.create_replace_warning, KEYSTORE_KEY_LOST_REPLACE_WARNING);
    assert_refused(&mut st, "key-lost", vec![O::DoorCreateDevice(24).into()]);
}

/// Both boot paths mark the boot check pending in BOTH branches (auto-unlock
/// and presence probe), before the worker that asks the keychain, and the
/// probe callback ends it through `apply_saved_key_probe`. A source check,
/// because the window it closes lasts only until the worker posts, and the
/// stub never boots.
#[test]
fn both_boot_paths_mark_the_boot_check_pending_in_both_branches() {
    for (path, src, opted_in, not_opted_in) in [
        ("graffito-shell/src/app/driver.rs", include_str!("driver.rs"), "} else if st.auto_unlock {", "println!(\"cb: boot auto-unlock=0\");"),
        ("src/lib.rs", include_str!("../../../src/lib.rs"), "} else if s.auto_unlock {", "// Not opted in: we still need to know"),
    ] {
        for (branch, call) in [(opted_in, "load_secret_protected"), (not_opted_in, "identity_exists")] {
            let start = src.find(branch).unwrap_or_else(|| panic!("{path}: no branch {branch:?}"));
            let rest = &src[start..];
            let at = rest.find(call).unwrap_or_else(|| panic!("{path}: no {call} after {branch:?}"));
            assert!(
                rest[..at].contains(".begin_boot_saved_key_check();"),
                "{path}: the branch {branch:?} must call begin_boot_saved_key_check() before {call}"
            );
        }
        let probe = src.find("identity_exists(KEYCHAIN_ACCOUNT)").unwrap();
        let tail = &src[probe..];
        let post = tail.find("saved_key_present = found").map(|i| i as i64).unwrap_or(-1);
        let applied = tail.find("apply_saved_key_probe(found)").map(|i| i as i64).unwrap_or(i64::MAX);
        assert!(post < 0 || post > applied, "{path}: the probe result goes through apply_saved_key_probe");
        assert!(applied != i64::MAX, "{path}: the probe result goes through apply_saved_key_probe");
    }
}

/// The relaunch with auto-unlock OFF, before the presence probe answers: the
/// same guard, ended by the probe's answer.
#[test]
fn every_create_is_refused_while_the_presence_probe_is_pending() {
    for (name, actions, _) in create_actions() {
        let mut st = stub();
        st.begin_boot_saved_key_check();
        st.settle_screens();
        prepare(&mut st);
        assert!(st.view.onboarding.create_replaces_saved, "{name}: published before the probe answers");
        assert!(st.view.onboarding.create_guard_pending, "{name}");
        assert_refused(&mut st, name, actions);
    }
    // No saved wallet: the probe ends the guard.
    let mut st = stub();
    st.begin_boot_saved_key_check();
    st.apply_saved_key_probe(false);
    st.settle_screens();
    assert!(!st.boot_check_pending && !st.view.onboarding.create_replaces_saved);
    assert_runs(&mut st, "probe none", vec![O::DoorCreateDevice(24).into()], Route::BackupWords);
    // A saved wallet: the guard stays, now from the found file.
    let mut st = stub();
    st.begin_boot_saved_key_check();
    st.apply_saved_key_probe(true);
    st.settle_screens();
    assert!(!st.boot_check_pending && st.view.onboarding.saved_key_present);
    assert!(st.view.onboarding.create_replaces_saved && !st.view.onboarding.create_guard_pending, "now ask");
    assert_refused(&mut st, "probe found", vec![O::DoorCreateDevice(24).into()]);
}

// ---- the acknowledgement's lifetime ------------------------------------------

#[test]
fn the_acknowledgement_resets_when_the_saved_file_goes_away() {
    let mut st = saved_file_found();
    run(&mut st, O::CreateAcknowledgeReplace);
    // The restore door finds the item gone (`apply_restore_result` Ok(None)).
    assert!(apply_restore_result(&mut st.view, Ok(None)).is_none());
    st.settle_screens();
    assert_eq!(st.create_replace_ack, CreateReplaceAck::None);
    // A saved file found again later needs a new acknowledgement.
    st.view.onboarding.saved_key_present = true;
    st.settle_screens();
    assert_refused(&mut st, "re-found", vec![O::DoorCreateDevice(24).into()]);
}

#[test]
fn the_acknowledgement_resets_when_an_identity_activates() {
    for persist in [false, true] {
        let mut st = saved_file_found();
        run(&mut st, O::CreateAcknowledgeReplace);
        st.activate(ABANDON, persist).expect("activate");
        assert_eq!(st.create_replace_ack, CreateReplaceAck::None, "persist={persist}");
    }
}

#[test]
fn the_acknowledgement_resets_on_reset() {
    let mut st = saved_file_found();
    st.activate(ABANDON, true).expect("save a key");
    st.view.onboarding.saved_key_present = true;
    run(&mut st, O::CreateAcknowledgeReplace);
    assert_eq!(st.create_replace_ack, CreateReplaceAck::SavedWallet);
    st.on_reset_identity();
    // Cleared by the reset itself (its delete ends the saved wallet), not
    // only by the next settle.
    assert_eq!(st.create_replace_ack, CreateReplaceAck::None);
    st.settle_screens();
    assert!(!st.view.onboarding.create_replaces_saved, "the reset deleted the saved key");
    assert_runs(&mut st, "after reset", vec![O::DoorCreateDevice(24).into()], Route::BackupWords);
}

/// An acknowledgement of the saved-wallet warning does not cover a key-lost
/// state reported afterwards (its warning says something else).
#[test]
fn a_saved_wallet_ack_does_not_cover_a_later_key_lost() {
    let mut st = saved_file_found();
    run(&mut st, O::CreateAcknowledgeReplace);
    // "Continue with saved key" then reports the key lost.
    assert!(apply_restore_result(&mut st.view, Err(keychain::KEY_LOST.to_string())).is_none());
    st.settle_screens();
    assert_refused(&mut st, "key-lost after a saved ack", vec![O::DoorCreateDevice(24).into()]);
    run(&mut st, O::CreateAcknowledgeReplace);
    assert_eq!(st.create_replace_ack, CreateReplaceAck::KeyLost);
    assert_runs(&mut st, "key-lost ack", vec![O::DoorCreateDevice(24).into()], Route::BackupWords);
}

// ---- the published flag and its copy ------------------------------------------

#[test]
fn the_published_flag_and_copy_follow_the_predicate() {
    let st = saved_file_found();
    let o = &st.view.onboarding;
    assert!(o.create_replaces_saved);
    assert_eq!(o.create_replace_title, SAVED_WALLET_REPLACE_TITLE);
    assert_eq!(o.create_replace_warning, SAVED_WALLET_REPLACE_WARNING);

    let mut st = stub();
    st.apply_reveal_private(Err(keychain::KEY_LOST.to_string()));
    st.settle_screens();
    let o = &st.view.onboarding;
    assert!(o.create_replaces_saved);
    assert_eq!(o.create_replace_title, SAVED_WALLET_REPLACE_TITLE);
    assert_eq!(o.create_replace_warning, KEYSTORE_KEY_LOST_REPLACE_WARNING, "key-lost keeps its wording");

    let mut st = stub();
    st.settle_screens();
    let o = &st.view.onboarding;
    assert!(!o.create_replaces_saved);
    assert!(o.create_replace_title.is_empty() && o.create_replace_warning.is_empty());
}

#[test]
fn the_copy_says_what_a_create_does() {
    assert_eq!(SAVED_WALLET_REPLACE_TITLE, "Replace the saved key?");
    assert!(SAVED_WALLET_REPLACE_WARNING.starts_with("This phone already has a saved key."));
    assert!(SAVED_WALLET_REPLACE_WARNING.contains("recovery phrase or key backup"));
}

// ---- the rest of the create flow: regenerate and dice continue ---------------

/// Plenty of rolls for any word count (`dice_min_rolls` is at most 99).
fn enough_rolls() -> Zeroizing<String> {
    Zeroizing::new((0..120).map(|i| char::from(b'1' + (i % 6) as u8)).collect())
}

/// What the quiz expects for the staged phrase, or a wrong answer when
/// nothing was staged (the guarded case). Built from State, as a user who
/// wrote the words down would.
fn quiz_answer(st: &State) -> crate::Secret {
    let Some(phrase) = st.pending_mnemonic.clone() else { return crate::Secret::from("nope nope nope") };
    let words: Vec<&str> = phrase.split(' ').collect();
    crate::Secret::from(st.quiz_indices.iter().map(|i| words[*i]).collect::<Vec<_>>().join(" "))
}

/// Mint (or stage) with `first`, then BackupContinue and a CORRECT quiz
/// answer: the sequence that reaches `activate(&phrase, true)`.
fn mint_continue_and_pass_the_quiz(st: &mut State, first: Action) {
    run(st, first);
    run(st, crate::BackupWordsAction::BackupContinue);
    let answer = quiz_answer(st);
    run(st, crate::QuizAction::QuizSubmit(answer));
}

/// RegenerateWords is a create: from Welcome with a saved wallet and no
/// acknowledgement, Regenerate → BackupContinue → QuizSubmit must not reach
/// activation (Fable round 2, item 1).
#[test]
fn regenerate_words_is_refused_with_a_saved_wallet_and_no_ack() {
    let mut st = saved_file_found();
    let config = config_text(&st);
    mint_continue_and_pass_the_quiz(&mut st, crate::BackupWordsAction::RegenerateWords.into());
    assert!(st.pending_mnemonic.is_none(), "no phrase was minted");
    assert!(!st.has_material(), "nothing was activated over the saved wallet");
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_eq!(config_text(&st), config, "the config is not rewritten");
}

/// DiceContinue stages a phrase: the same sequence from the dice path.
#[test]
fn dice_continue_is_refused_with_a_saved_wallet_and_no_ack() {
    let mut st = saved_file_found();
    st.new_word_count = 12;
    st.dice_rolls = enough_rolls();
    let config = config_text(&st);
    mint_continue_and_pass_the_quiz(&mut st, crate::DiceAction::DiceContinue.into());
    assert!(st.pending_mnemonic.is_none(), "no phrase was staged");
    assert!(!st.has_material(), "nothing was activated over the saved wallet");
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_eq!(config_text(&st), config, "the config is not rewritten");
    assert_eq!(st.dice_rolls.len(), 120, "the rolls stay for a confirmed retry");
}

/// Positive controls (so the refusals above are not vacuous): after the
/// acknowledgement, both mint, and the same sequence activates.
#[test]
fn after_the_ack_regenerate_and_dice_continue_create_as_before() {
    let mut st = saved_file_found();
    run(&mut st, O::CreateAcknowledgeReplace);
    run(&mut st, O::DoorCreateDevice(12));
    assert!(st.pending_mnemonic.is_some(), "the door staged a phrase");
    mint_continue_and_pass_the_quiz(&mut st, crate::BackupWordsAction::RegenerateWords.into());
    assert!(st.has_material(), "regenerate after the ack activates");
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert!(st.pending_mnemonic.is_none());

    let mut st = saved_file_found();
    run(&mut st, O::CreateAcknowledgeReplace);
    st.new_word_count = 12;
    st.dice_rolls = enough_rolls();
    mint_continue_and_pass_the_quiz(&mut st, crate::DiceAction::DiceContinue.into());
    assert!(st.has_material(), "dice continue after the ack activates");
    assert_eq!(st.view.ui.screen, Route::Notebooks);
}

// ---- a create tapped before the boot check answers ---------------------------
//
// The boot check (the presence probe, or the auto-unlock) runs off the main
// thread and lands about 700 ms after launch. A create door tapped inside
// that window is HELD by the shell, never run and never lost: once the check
// answers it runs through the same guard (no saved wallet) or ends at the
// replace confirmation (`pending_create_words`, the dialog's view state;
// never a silent replace). Asserted on published state only.

/// The create doors a client can send from Welcome, with the route each lands
/// on once it runs.
fn door_actions() -> Vec<(&'static str, Action, Route, i32)> {
    vec![
        ("device-24", O::DoorCreateDevice(24).into(), Route::BackupWords, 24),
        ("device-12", O::DoorCreateDevice(12).into(), Route::BackupWords, 12),
        ("dice", O::DoorCreateDice(24).into(), Route::Dice, 24),
        ("salt", O::DoorCreateWithSalt(24).into(), Route::BackupWords, 24),
        ("slint-door", O::DoorCreate(18).into(), Route::EntropySource, 18),
    ]
}

/// A create dispatched while the presence probe is pending: nothing is
/// created yet, and the screen says the check is still running.
fn early_tap(name: &str, a: Action) -> State {
    let mut st = stub();
    st.begin_boot_saved_key_check();
    st.settle_screens();
    prepare(&mut st);
    run(&mut st, a);
    assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}: nothing runs before the check answers");
    assert!(st.pending_mnemonic.is_none(), "{name}: no phrase before the check answers");
    assert!(st.view.onboarding.create_guard_pending, "{name}: the state shows it is waiting");
    assert_eq!(st.view.onboarding.pending_create_words, 0, "{name}: no dialog before the answer");
    st
}

#[test]
fn an_early_create_runs_once_the_probe_finds_no_saved_key() {
    for (name, a, lands, _) in door_actions() {
        let mut st = early_tap(name, a);
        st.apply_saved_key_probe(false);
        st.settle_screens();
        assert_eq!(st.view.ui.screen, lands, "{name}: the held create ran when the probe answered");
        assert_eq!(st.view.onboarding.pending_create_words, 0, "{name}: nothing to confirm");
        assert!(!st.has_material(), "{name}: a create stages words, it activates nothing");
    }
}

#[test]
fn an_early_create_ends_at_the_replace_confirmation_when_the_probe_finds_a_key() {
    for (name, a, _, words) in door_actions() {
        let mut st = early_tap(name, a);
        let config = config_text(&st);
        st.apply_saved_key_probe(true);
        st.settle_screens();
        let o = &st.view.onboarding;
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}: never a silent replace");
        assert!(st.pending_mnemonic.is_none(), "{name}: no phrase generated");
        assert!(!st.has_material(), "{name}: nothing activated");
        assert_eq!(config_text(&st), config, "{name}: config untouched");
        assert!(o.create_replaces_saved && !o.create_guard_pending, "{name}");
        assert_eq!(o.pending_create_words, words, "{name}: the confirmation is open for the tapped length");
        assert_eq!(o.create_replace_warning, SAVED_WALLET_REPLACE_WARNING, "{name}");
        // The dialog's confirm (Slint `confirm-create`): acknowledge, then the
        // create; only now does it run.
        run(&mut st, O::CreateAcknowledgeReplace);
        assert_runs(&mut st, name, vec![O::DoorCreate(words).into()], Route::EntropySource);
        assert_eq!(st.view.onboarding.pending_create_words, 0, "{name}: the dialog belongs to Welcome");
    }
}

/// With auto-unlock on, every answer of the boot unlock releases the held
/// create the same way: none runs it, a failure that leaves the saved wallet
/// (cancelled, an error, key-lost) asks, and an unlock that opens the saved
/// wallet drops it (the user is in the wallet; nothing was created).
#[test]
fn an_early_create_follows_every_answer_of_the_boot_unlock() {
    let tap = |st: &mut State| {
        run(st, O::DoorCreateDevice(24));
        assert_eq!(st.view.ui.screen, Route::Onboarding);
        assert!(st.pending_mnemonic.is_none());
    };
    let mut st = unlock_pending();
    tap(&mut st);
    st.apply_unlock_result(Ok(None));
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::BackupWords, "no saved key: the create ran");

    for (what, r) in [("cancelled", Err("cancelled".to_string())), ("error", Err("boom".to_string()))] {
        let mut st = unlock_pending();
        tap(&mut st);
        st.apply_unlock_result(r);
        st.settle_screens();
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{what}");
        assert!(st.pending_mnemonic.is_none(), "{what}: never a silent replace");
        assert_eq!(st.view.onboarding.pending_create_words, 24, "{what}: the confirmation is open");
    }

    let mut st = unlock_pending();
    tap(&mut st);
    st.apply_unlock_result(Err(keychain::KEY_LOST.to_string()));
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert!(st.pending_mnemonic.is_none());
    assert_eq!(st.view.onboarding.pending_create_words, 24, "key-lost: the confirmation is open");
    assert_eq!(st.view.onboarding.create_replace_warning, KEYSTORE_KEY_LOST_REPLACE_WARNING);

    let mut st = unlock_pending();
    tap(&mut st);
    st.apply_unlock_result(Ok(Some(ABANDON.to_string())));
    st.settle_screens();
    assert_eq!(st.material_for_test(), Some(ABANDON), "the saved wallet opened");
    assert!(st.pending_mnemonic.is_none(), "the held create was dropped, not run");
    assert_ne!(st.view.ui.screen, Route::BackupWords);
    assert_eq!(st.view.onboarding.pending_create_words, 0);
}

/// iOS "Roll dice" sends `DoorCreate(24)` then `PickEntropySource("dice")`:
/// both are held, in order. A pick with no held door is refused as before.
#[test]
fn an_early_door_and_pick_are_held_together() {
    let mut st = early_tap("door", O::DoorCreate(24).into());
    run(&mut st, crate::EntropySourceAction::PickEntropySource("dice".into()));
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    st.apply_saved_key_probe(false);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Dice, "the door, then the pick");

    let mut st = stub();
    st.begin_boot_saved_key_check();
    st.settle_screens();
    run(&mut st, crate::EntropySourceAction::PickEntropySource("device".into()));
    st.apply_saved_key_probe(false);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding, "a lone pick is not held");
    assert!(st.pending_mnemonic.is_none());
}

/// A held create never fires after the user moved on: Import, then back to
/// Welcome before the probe answers, leaves nothing to replay.
#[test]
fn another_door_cancels_an_early_create() {
    let mut st = early_tap("device-24", O::DoorCreateDevice(24).into());
    run(&mut st, O::DoorImport);
    assert_eq!(st.view.ui.screen, Route::ImportKey);
    assert!(st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}));
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    st.apply_saved_key_probe(false);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding, "the import tap cancelled the held create");
    assert!(st.pending_mnemonic.is_none());

    // Still on Import when the probe answers: nothing yanks the user out.
    let mut st = early_tap("device-24", O::DoorCreateDevice(24).into());
    run(&mut st, O::DoorImport);
    st.apply_saved_key_probe(true);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::ImportKey);
    assert_eq!(st.view.onboarding.pending_create_words, 0);
}

/// The latest early tap wins, and it runs once: the probe's answer replays it
/// a single time, and a later answer has nothing left to replay.
#[test]
fn an_early_create_runs_once() {
    let mut st = early_tap("dice", O::DoorCreateDice(24).into());
    run(&mut st, O::DoorCreateDevice(12));
    st.apply_saved_key_probe(false);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::BackupWords, "the latest tap ran");
    assert_eq!(st.view.ui.backup_word_list.len(), 12);

    // A create that ran left Welcome, and that publish alone ends any hold,
    // so "once" is only observable on the path that stays on Welcome: the
    // answer opened the confirmation, the user closed it (the real back),
    // and a second answer then says no saved wallet. A hold the first answer
    // had not consumed would run here, on Welcome, without a new tap.
    let mut st = early_tap("device-24", O::DoorCreateDevice(24).into());
    st.apply_saved_key_probe(true);
    st.settle_screens();
    assert_eq!(st.view.onboarding.pending_create_words, 24);
    assert!(st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}));
    st.settle_screens();
    assert_eq!(st.view.onboarding.pending_create_words, 0, "the user closed the confirmation");
    st.apply_saved_key_probe(false);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding, "nothing replayed twice");
    assert!(st.pending_mnemonic.is_none(), "nothing replayed twice");
}

/// Back on Welcome closes a confirmation the shell opened for a held create
/// (Android reports any open overlay to the shell's back), sending nothing;
/// the next back is Welcome's own (refused, so the system exits the app).
#[test]
fn back_closes_the_confirmation_for_a_held_create() {
    let mut st = early_tap("device-24", O::DoorCreateDevice(24).into());
    st.apply_saved_key_probe(true);
    st.settle_screens();
    assert!(crate::open_modals(&st.view).contains(&crate::Modal::OnboardingReplaceConfirm));
    let no_cancel = std::sync::atomic::AtomicBool::new(false);
    assert!(st.nav_back(&no_cancel, &mut |_| {}), "back closes the confirmation");
    st.settle_screens();
    assert_eq!(st.view.onboarding.pending_create_words, 0);
    assert!(!crate::open_modals(&st.view).contains(&crate::Modal::OnboardingReplaceConfirm));
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert!(st.pending_mnemonic.is_none(), "closing sends no create");
    assert!(!st.nav_back(&no_cancel, &mut |_| {}), "then back is Welcome's own");
}

/// Any published state off Welcome kills a hold, not only the three named
/// doors. First run: the shell is still on the Terms gate while a native
/// client that has not seen its first snapshot shows Welcome and sends a
/// create; the user then accepts the terms and reaches Welcome before the
/// probe answers. That stale tap must not replay.
#[test]
fn a_hold_dies_with_any_publish_off_welcome() {
    let mut st = stub();
    // Startup's first-run state (driver `startup`): the Terms gate, check pending.
    st.view.ui.screen = Route::Terms;
    st.view.ui.terms_accept_mode = true;
    st.begin_boot_saved_key_check();
    st.settle_screens();
    run(&mut st, O::DoorCreateDevice(24));
    assert_eq!(st.view.ui.screen, Route::Terms);
    st.dispatch_terms(crate::TermsAction::AcceptTerms);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding, "accepted, on Welcome before the answer");
    st.apply_saved_key_probe(false);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding, "the stale tap did not replay");
    assert!(st.pending_mnemonic.is_none());
}

/// A reset drops a hold (it stays on Welcome, so only its own drop does).
#[test]
fn a_reset_drops_a_held_create() {
    let mut st = early_tap("device-24", O::DoorCreateDevice(24).into());
    st.on_reset_identity();
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    st.apply_saved_key_probe(false);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding, "the reset dropped the held create");
    assert!(st.pending_mnemonic.is_none());
}

/// The restore door drops a hold before its worker starts: the door keeps
/// Welcome on screen while the gated read waits on the user, so neither the
/// route nor the answer would. A source check, because the arm lives in the
/// driver, which needs the keychain and a real boot.
#[test]
fn the_restore_door_drops_a_held_create() {
    let src = include_str!("driver.rs");
    let arm = src.find("Action::Onboarding(OnboardingAction::RestoreSavedKey) => {").expect("the restore arm");
    let rest = &src[arm..];
    let worker = rest.find("off_thread(").expect("the restore worker");
    assert!(rest[..worker].contains("self.drop_held_create();"), "the restore arm must drop a held create before its worker");
}

/// With a saved wallet already known while the check is still pending, a
/// create is refused, not held: the client asks first. (Held, it would
/// reopen the confirmation by itself when the probe answers.)
#[test]
fn a_create_with_a_wallet_already_known_is_refused_not_held() {
    let mut st = stub();
    st.begin_boot_saved_key_check();
    st.apply_reveal_private(Err(keychain::KEY_LOST.to_string()));
    st.settle_screens();
    assert!(st.view.onboarding.key_lost && st.view.onboarding.create_guard_pending);
    assert_refused(&mut st, "known while pending", vec![O::DoorCreateDevice(24).into()]);
    st.apply_saved_key_probe(true);
    st.settle_screens();
    assert_eq!(st.view.onboarding.pending_create_words, 0, "nothing was held to release");
    assert!(st.pending_mnemonic.is_none());
}

/// The boot unlock read a key but activating it failed: the saved wallet is
/// still there, so the held create ends at the confirmation.
#[test]
fn an_unlock_whose_activation_fails_ends_at_the_confirmation() {
    let mut st = unlock_pending();
    run(&mut st, O::DoorCreateDevice(24));
    st.apply_unlock_result(Ok(Some("not a recovery phrase".to_string())));
    st.settle_screens();
    assert!(!st.has_material(), "the activation failed");
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert!(st.pending_mnemonic.is_none(), "never a silent replace");
    assert_eq!(st.view.onboarding.pending_create_words, 24, "the confirmation is open");
}
