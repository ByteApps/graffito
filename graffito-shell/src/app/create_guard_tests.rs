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
//! so the client's confirmation and the refusal never disagree. Import is
//! never guarded by a saved wallet (it waits only for a pending boot check,
//! like every Welcome action). Nothing here deletes, re-wraps or generates a key, and a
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
        ("pick-device", vec![O::DoorCreate(24).into(), EntropySourceAction::PickEntropySource("device".into()).into()], Route::BackupWords),
        ("pick-dice", vec![O::DoorCreate(24).into(), EntropySourceAction::PickEntropySource("dice".into()).into()], Route::Dice),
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
    assert!(st.keys.pending_mnemonic.is_none(), "{name}: no phrase was generated");
    assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}");
    assert_eq!(st.auto_unlock, auto, "{name}: auto_unlock untouched");
    assert_eq!(config_text(st), config, "{name}: the config is not rewritten");
    assert!(!st.has_material(), "{name}: nothing was activated");
}

/// While ONLY the pending boot check guards it, a create (door or pick) is
/// refused as before, and says why in the status (the "Welcome busy" table):
/// nothing about the create happens, the view changes in `ui.status` alone,
/// and the user action is answered once (a pick sent after its refused door
/// is a silent no-op on Welcome: iOS sends both for one tap).
fn assert_refused_checking(st: &mut State, name: &str, actions: Vec<Action>) {
    let before = st.view.clone();
    let answers = st.welcome_answers;
    for a in actions {
        run(st, a);
    }
    assert_eq!(st.view.ui.status.as_str(), crate::copy::BOOT_CHECK_PENDING_STATUS, "{name}: says it is still checking");
    assert!(st.view.onboarding.welcome_busy, "{name}: Welcome stays busy until the check answers");
    assert_eq!(st.welcome_answers, answers + 1, "{name}: answered once, so no client waits");
    let mut seen = st.view.clone();
    seen.ui.status = before.ui.status.clone();
    assert_eq!(seen, before, "{name}: a refused create changes nothing else");
    assert!(st.keys.pending_mnemonic.is_none(), "{name}: no phrase was generated");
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

/// Import is never blocked by a saved wallet (it is not a create). While the
/// boot unlock is pending it is refused with the status (Welcome is
/// published busy then, and an import would race the unlock); once the
/// unlock answers, here with the wallet still there, it runs.
#[test]
fn import_is_never_blocked_by_a_saved_wallet_and_waits_for_a_pending_unlock() {
    let mut pending = unlock_pending();
    let before = pending.welcome_answers;
    run(&mut pending, O::DoorImport);
    assert_eq!(pending.view.ui.screen, Route::Onboarding, "refused while the unlock is pending");
    assert_eq!(pending.view.ui.status.as_str(), crate::copy::BOOT_CHECK_PENDING_STATUS);
    assert_eq!(pending.welcome_answers, before + 1, "answered");
    pending.apply_unlock_result(Err("cancelled".into()));
    pending.settle_screens();
    assert!(pending.view.onboarding.saved_key_present, "the wallet is still there");
    for (ctx, mut st) in [("saved file", saved_file_found()), ("unlock answered", pending)] {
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
        assert_refused_checking(&mut st, name, actions);
    }
    // An acknowledgement while only the pending check holds is ignored: the
    // user cannot have seen what a create would replace (Fable note 4).
    let mut st = unlock_pending();
    prepare(&mut st);
    run(&mut st, O::CreateAcknowledgeReplace);
    assert_eq!(st.create_replace_ack, CreateReplaceAck::None, "ack while pending is ignored");
    assert_refused_checking(&mut st, "ack while pending", vec![O::DoorCreateDevice(24).into()]);
    assert!(st.create_replace_ack == CreateReplaceAck::None, "still no acknowledgement");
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
    // driver.rs starts each worker through a `boot_keys` entry point: the call
    // stands for the keychain call, which must sit inside that entry point.
    let keys = include_str!("boot_keys.rs");
    for (entry, call) in [("unlock_saved", "load_secret_protected("), ("probe_saved", "identity_exists(")] {
        let at = keys.find(&format!("fn {entry}(ctx: &Ctx) {{")).unwrap_or_else(|| panic!("no entry point {entry}"));
        let body = &keys[at..at + keys[at..].find("\n}\n").expect("its end")];
        assert!(body.contains(call), "{entry} makes the {call} call");
    }
    for (path, src, opted_in, not_opted_in, unlock, probe) in [
        ("graffito-shell/src/app/driver.rs", include_str!("driver.rs"), "} else if st.auto_unlock {", "println!(\"cb: boot auto-unlock=0\");", "boot_keys::unlock_saved(ctx)", "boot_keys::probe_saved(ctx)"),
        ("src/lib.rs", include_str!("../../../src/lib.rs"), "} else if s.auto_unlock {", "// Not opted in: we still need to know", "load_secret_protected", "identity_exists"),
    ] {
        for (branch, call) in [(opted_in, unlock), (not_opted_in, probe)] {
            let start = src.find(branch).unwrap_or_else(|| panic!("{path}: no branch {branch:?}"));
            let rest = &src[start..];
            let at = rest.find(call).unwrap_or_else(|| panic!("{path}: no {call} after {branch:?}"));
            assert!(
                rest[..at].contains(".begin_boot_saved_key_check();"),
                "{path}: the branch {branch:?} must call begin_boot_saved_key_check() before {call}"
            );
        }
    }
    for (path, src) in [("graffito-shell/src/app/boot_keys.rs", keys), ("src/lib.rs", include_str!("../../../src/lib.rs"))] {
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
        assert_refused_checking(&mut st, name, actions);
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
    let Some(phrase) = st.keys.pending_mnemonic.clone() else { return crate::Secret::from("nope nope nope") };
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
    assert!(st.keys.pending_mnemonic.is_none(), "no phrase was minted");
    assert!(!st.has_material(), "nothing was activated over the saved wallet");
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_eq!(config_text(&st), config, "the config is not rewritten");
}

/// DiceContinue stages a phrase: the same sequence from the dice path.
#[test]
fn dice_continue_is_refused_with_a_saved_wallet_and_no_ack() {
    let mut st = saved_file_found();
    st.new_word_count = 12;
    st.keys.dice_rolls = enough_rolls();
    let config = config_text(&st);
    mint_continue_and_pass_the_quiz(&mut st, crate::DiceAction::DiceContinue.into());
    assert!(st.keys.pending_mnemonic.is_none(), "no phrase was staged");
    assert!(!st.has_material(), "nothing was activated over the saved wallet");
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_eq!(config_text(&st), config, "the config is not rewritten");
    assert_eq!(st.keys.dice_rolls.len(), 120, "the rolls stay for a confirmed retry");
}

/// Positive controls (so the refusals above are not vacuous): after the
/// acknowledgement, both mint, and the same sequence activates.
#[test]
fn after_the_ack_regenerate_and_dice_continue_create_as_before() {
    let mut st = saved_file_found();
    run(&mut st, O::CreateAcknowledgeReplace);
    run(&mut st, O::DoorCreateDevice(12));
    assert!(st.keys.pending_mnemonic.is_some(), "the door staged a phrase");
    mint_continue_and_pass_the_quiz(&mut st, crate::BackupWordsAction::RegenerateWords.into());
    assert!(st.has_material(), "regenerate after the ack activates");
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert!(st.keys.pending_mnemonic.is_none());

    let mut st = saved_file_found();
    run(&mut st, O::CreateAcknowledgeReplace);
    st.new_word_count = 12;
    st.keys.dice_rolls = enough_rolls();
    mint_continue_and_pass_the_quiz(&mut st, crate::DiceAction::DiceContinue.into());
    assert!(st.has_material(), "dice continue after the ack activates");
    assert_eq!(st.view.ui.screen, Route::Notebooks);
}

// ---- status cleared when a Welcome restore or create starts ------------------

const STALE: &str = "unlock cancelled, try again";

/// A create that starts clears `ui.status`, so its answer (even a repeat of
/// the text on screen) is a change a client can see.
#[test]
fn a_create_that_starts_clears_the_status() {
    for (name, actions, lands) in create_actions() {
        let mut st = stub();
        prepare(&mut st);
        st.view.ui.status = STALE.into();
        assert_runs(&mut st, name, actions, lands);
        assert_eq!(st.view.ui.status.as_str(), "", "{name}: status cleared when the create started");
    }
}

/// A create the guard refuses for a known saved wallet keeps whatever status
/// stands: it did not start. One refused only because the boot check is
/// pending says so instead ("Welcome busy", 2026-12-20): it slipped past a
/// greyed-out Welcome, and a silent refusal would look like a dead button.
#[test]
fn a_refused_create_keeps_or_explains_the_status() {
    for (name, actions, _) in create_actions() {
        for (pending, mut st) in [(false, saved_file_found()), (true, unlock_pending())] {
            prepare(&mut st);
            st.view.ui.status = STALE.into();
            for a in actions.clone() {
                run(&mut st, a);
            }
            let want = if pending { crate::copy::BOOT_CHECK_PENDING_STATUS } else { STALE };
            assert_eq!(st.view.ui.status.as_str(), want, "{name} pending={pending}: refused create's status");
            assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}");
        }
    }
}

/// `RestoreSavedKey` starts: the driver calls this right before the worker.
#[test]
fn restore_saved_key_start_clears_the_status() {
    let mut st = saved_file_found();
    st.view.ui.status = STALE.into();
    st.on_restore_saved_key_start();
    assert_eq!(st.view.ui.status.as_str(), "");
}

// ---- the Welcome answer counter ---------------------------------------------
//
// `OnboardingView::welcome_answers` rises by exactly 1 when a Welcome create
// or restore action finishes, however it ends, so a front end can end its
// busy state without comparing status text.

fn answers(st: &State) -> u64 {
    st.welcome_answers
}

/// The same create error twice: the status text does not change between the
/// two answers, the counter does, once each.
#[test]
fn welcome_answers_counts_the_same_create_error_twice() {
    let mut st = stub();
    let a0 = answers(&st);
    run(&mut st, O::DoorCreateDevice(13));
    let first = st.view.ui.status.to_string();
    assert!(!first.is_empty(), "the bad word count is an error status");
    assert_eq!(answers(&st), a0 + 1);
    run(&mut st, O::DoorCreateDevice(13));
    assert_eq!(st.view.ui.status.as_str(), first, "same text again");
    assert_eq!(answers(&st), a0 + 2);
}

/// A create the guard refuses changes nothing visible, yet it is answered
/// once (each entry is one user action; a pick after its refused door is
/// silent on Welcome).
#[test]
fn welcome_answers_counts_a_refused_create() {
    for (name, actions, _) in create_actions() {
        let mut st = saved_file_found();
        prepare(&mut st);
        let before = answers(&st);
        for a in actions.clone() {
            run(&mut st, a);
        }
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}: refused");
        assert_eq!(answers(&st), before + 1, "{name}: one answer per refused user action");
    }
}

#[test]
fn welcome_answers_counts_a_create_that_succeeds() {
    for (name, actions, lands) in create_actions() {
        let mut st = stub();
        prepare(&mut st);
        let before = answers(&st);
        for a in actions.clone() {
            run(&mut st, a);
        }
        assert_eq!(st.view.ui.screen, lands, "{name}");
        assert_eq!(answers(&st), before + actions.len() as u64, "{name}: one answer per action");
    }
}

/// A create handler that panics is still answered, once, and its panic
/// still reaches the caller (the driver's `step` catches and logs it).
#[test]
fn welcome_answers_counts_a_create_whose_handler_panics() {
    use crate::app::PANIC_NEXT_WELCOME_HANDLER;
    for (name, actions, _) in create_actions() {
        let mut st = stub();
        prepare(&mut st);
        let before = answers(&st);
        PANIC_NEXT_WELCOME_HANDLER.with(|p| p.set(true));
        let a = actions[0].clone();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.dispatch_for_test(a)));
        assert!(r.is_err(), "{name}: the panic is passed on");
        assert!(!PANIC_NEXT_WELCOME_HANDLER.with(|p| p.get()), "{name}: the seam fired");
        assert_eq!(answers(&st), before + 1, "{name}: answered once");
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}: the handler never ran");
    }
}

/// The restore's activation panics on the actor: still answered, once, and
/// the panic is passed on.
#[test]
fn welcome_answers_counts_a_restore_whose_activation_panics() {
    use crate::app::PANIC_NEXT_WELCOME_HANDLER;
    let mut st = saved_file_found();
    let before = answers(&st);
    PANIC_NEXT_WELCOME_HANDLER.with(|p| p.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.finish_restore(Ok(Some(ABANDON.to_string())))));
    assert!(r.is_err(), "the panic is passed on");
    assert!(!PANIC_NEXT_WELCOME_HANDLER.with(|p| p.get()), "the seam fired");
    assert_eq!(answers(&st), before + 1, "answered once");
    assert!(!st.has_material(), "the activation never ran");
}

/// The restore finds the key gone (`Ok(None)`): no status, no route change.
#[test]
fn welcome_answers_counts_a_restore_that_finds_no_key() {
    let mut st = saved_file_found();
    let before = answers(&st);
    st.finish_restore(Ok(None));
    assert_eq!(answers(&st), before + 1);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
}

/// The restore gets the key-lost answer: the card, no status.
#[test]
fn welcome_answers_counts_a_restore_that_loses_the_key() {
    let mut st = saved_file_found();
    let before = answers(&st);
    st.finish_restore(Err(keychain::KEY_LOST.to_string()));
    assert!(st.view.onboarding.key_lost);
    assert_eq!(answers(&st), before + 1);
}

#[test]
fn welcome_answers_counts_a_restore_that_succeeds() {
    let mut st = saved_file_found();
    let before = answers(&st);
    st.finish_restore(Ok(Some(ABANDON.to_string())));
    assert!(st.has_material(), "the restored identity is active");
    assert_eq!(answers(&st), before + 1);
}
