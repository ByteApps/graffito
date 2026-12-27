//! The "key lost" state (step 0 of
//! plans/PLAN-graffito-android-keystore-hardening.md): the keychain backend
//! reports `keychain::KEY_LOST` when the wrapped blob is on disk but the
//! phone's key store no longer has its key. The shell sets the PERSISTENT
//! `onboarding.key_lost` state (the Welcome card), hides the "Continue with
//! saved key" door (retrying cannot help), never deletes anything and leaves
//! `auto_unlock` set. The state survives every status update and ends only
//! when a new identity is created or imported and saved. A stub `State` never
//! reaches the real keychain; these feed the results the backend would post.

use super::*;
use crate::copy::{KEYSTORE_KEY_LOST_BODY, KEYSTORE_KEY_LOST_REPLACE_WARNING, KEYSTORE_KEY_LOST_TITLE};
use crate::{Action, TestHost};
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::sync::Arc;

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

fn stub() -> State {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!(
        "graffito-key-lost-tests-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir;
    st
}

/// A booted, opted-in state: what `startup` has when it posts the deferred
/// auto-unlock's result.
fn opted_in() -> State {
    let mut st = stub();
    st.auto_unlock = true;
    st.save_config();
    st.view.ui.screen = Route::Onboarding;
    // What startup does in the opted-in branch before the worker reads the key.
    st.begin_boot_saved_key_check();
    st
}

/// The boot unlock hit key-lost: Welcome with the key-lost card.
fn lost_at_boot() -> State {
    let mut st = opted_in();
    st.apply_unlock_result(Err(keychain::KEY_LOST.to_string()));
    assert_key_lost(&st, "boot");
    st
}

fn config_text(st: &State) -> String {
    std::fs::read_to_string(st.data_dir.join("config.json")).unwrap_or_default()
}

/// Run one action the way the driver does: the handler, then its queued
/// effects.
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
}

fn assert_key_lost(st: &State, ctx: &str) {
    let o = &st.view.onboarding;
    assert!(o.key_lost, "{ctx}: key_lost must be set");
    assert_eq!(o.key_lost_title, KEYSTORE_KEY_LOST_TITLE, "{ctx}");
    assert_eq!(o.key_lost_body, KEYSTORE_KEY_LOST_BODY, "{ctx}");
    assert_eq!(o.key_lost_replace_warning, KEYSTORE_KEY_LOST_REPLACE_WARNING, "{ctx}");
}

fn assert_not_key_lost(st: &State, ctx: &str) {
    let o = &st.view.onboarding;
    assert!(!o.key_lost, "{ctx}: key_lost must be clear");
    assert!(
        o.key_lost_title.is_empty() && o.key_lost_body.is_empty() && o.key_lost_replace_warning.is_empty(),
        "{ctx}: the key-lost copy must be empty"
    );
}

#[test]
fn boot_unlock_key_lost_sets_the_persistent_state_and_keeps_auto_unlock() {
    let mut st = opted_in();
    let before = config_text(&st);
    assert_not_key_lost(&st, "before");
    st.apply_unlock_result(Err(keychain::KEY_LOST.to_string()));
    assert_key_lost(&st, "boot unlock");
    assert!(st.auto_unlock, "auto_unlock must stay set on a key-lost failure");
    assert_eq!(config_text(&st), before, "the config on disk is not rewritten");
    assert!(st.view.ui.status.is_empty(), "the state is the card, not a status line: {:?}", st.view.ui.status);
    assert!(!st.saved_key_present && !st.view.onboarding.saved_key_present, "the retry door is hidden");
    assert!(!st.has_material(), "nothing was unlocked");
    assert_eq!(st.view.ui.screen, Route::Onboarding, "boot stays on Welcome");
}

/// Negative control: any other keychain error keeps today's behaviour (the
/// door stays, the generic status, no key-lost state), so the key-lost arm is
/// not a catch-all.
#[test]
fn a_generic_unlock_error_is_not_key_lost() {
    for e in ["javax.crypto.AEADBadTagException", "cancelled", &format!("x :: {}", keychain::KEY_LOST)] {
        let mut st = opted_in();
        st.apply_unlock_result(Err(e.to_string()));
        assert!(st.auto_unlock);
        assert_not_key_lost(&st, e);
        assert!(!st.view.ui.status.is_empty(), "err={e}: the generic status is shown");
        assert!(st.view.onboarding.saved_key_present, "err={e}: the door stays for a retry");
    }
}

/// The phone was locked: as after a refused prompt, the saved key is offered
/// again, by the boot read, by the door and by a reveal, and nothing is lost.
#[test]
fn a_locked_phone_keeps_the_door_and_the_same_tap_works_after_the_unlock() {
    let locked = || Err(keychain::KEY_LOCKED.to_string());
    let mut st = opted_in();
    st.apply_unlock_result(locked());
    assert_not_key_lost(&st, "boot");
    assert!(st.auto_unlock && st.saved_key_present && st.view.onboarding.saved_key_present);
    assert_eq!(st.view.ui.status.as_str(), crate::copy::NOT_UNLOCKED);
    assert!(st.create_replaces_saved(), "a create still asks first");

    st.view.ui.status = "".into();
    st.finish_restore(locked());
    assert_not_key_lost(&st, "door");
    assert!(st.view.onboarding.saved_key_present && !st.has_material());
    assert_eq!(st.view.ui.status.as_str(), crate::copy::NOT_UNLOCKED);

    st.finish_restore(Ok(Some(ABANDON.to_string().into())));
    assert!(st.has_material() && st.ident.is_some(), "unlocked: the door opens the wallet, with no restart");

    let origin = st.keys.material.origin();
    st.apply_reveal_private(locked());
    assert_not_key_lost(&st, "reveal");
    assert_eq!(st.keys.material.origin(), origin, "it says nothing about the saved key");
    assert_eq!(st.view.ui.status.as_str(), "authentication cancelled");
}

#[test]
fn restore_door_key_lost_hides_the_door_and_sets_the_state() {
    let mut st = stub();
    st.view.onboarding.saved_key_present = true;
    assert!(apply_restore_result(&mut st.view, Err(keychain::KEY_LOST.to_string())).is_none());
    assert!(!st.view.onboarding.saved_key_present);
    assert_key_lost(&st, "restore door");

    // Negative control: a generic failure leaves the door where it was.
    let mut st = stub();
    st.view.onboarding.saved_key_present = true;
    assert!(apply_restore_result(&mut st.view, Err("keystore failure".into())).is_none());
    assert!(st.view.onboarding.saved_key_present);
    assert_not_key_lost(&st, "restore door, generic error");
}

#[test]
fn reveal_key_lost_shows_the_title_and_sets_the_state() {
    let mut st = stub();
    st.apply_reveal_private(Err(keychain::KEY_LOST.to_string()));
    assert_eq!(st.view.ui.status.as_str(), KEYSTORE_KEY_LOST_TITLE);
    assert_key_lost(&st, "reveal");
    let mut st = stub();
    st.apply_reveal_private(Err("boom".into()));
    assert_ne!(st.view.ui.status.as_str(), KEYSTORE_KEY_LOST_TITLE);
    assert_not_key_lost(&st, "reveal, generic error");
}

/// A later status (here a refused create on Welcome, through its real
/// handler) replaces the status line but not the key-lost state.
#[test]
fn the_state_survives_a_later_status_update() {
    let mut st = lost_at_boot();
    run(&mut st, crate::OnboardingAction::KeyLostAcknowledgeReplace);
    run(&mut st, crate::OnboardingAction::DoorCreateDevice(13));
    assert!(!st.view.ui.status.is_empty(), "the refused create wrote a status");
    assert_key_lost(&st, "after a status update");
    st.view.ui.status = "".into();
    assert_key_lost(&st, "after the status was cleared");
}

/// Negative control: a failed import (the text does not parse, so nothing is
/// saved) leaves the state set.
#[test]
fn a_failed_import_leaves_the_state_set() {
    let mut st = lost_at_boot();
    run(&mut st, crate::OnboardingAction::DoorImport);
    run(&mut st, crate::ImportKeyAction::ImportConfirm(crate::Secret::from("abandon abandon zzzz")));
    assert!(!st.has_material(), "the import failed");
    assert_key_lost(&st, "after a failed import");
}

#[test]
fn a_successful_import_clears_the_state() {
    let mut st = lost_at_boot();
    run(&mut st, crate::OnboardingAction::DoorImport);
    run(&mut st, crate::ImportKeyAction::ImportConfirm(crate::Secret::from(ABANDON)));
    assert!(st.has_material(), "the import went through");
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert_not_key_lost(&st, "after a successful import");
}

#[test]
fn a_successful_create_clears_the_state() {
    let mut st = lost_at_boot();
    run(&mut st, crate::OnboardingAction::KeyLostAcknowledgeReplace);
    run(&mut st, crate::OnboardingAction::DoorCreateDevice(12));
    run(&mut st, crate::BackupWordsAction::BackupContinue);
    assert_eq!(st.view.ui.screen, Route::Quiz);
    assert_key_lost(&st, "mid-create: nothing saved yet");
    let phrase = st.keys.pending_mnemonic.clone().unwrap();
    let answer: Vec<String> =
        st.quiz_indices.iter().map(|i| phrase.split(' ').nth(*i).unwrap().to_string()).collect();
    run(&mut st, crate::QuizAction::QuizSubmit(crate::Secret::from(answer.join(" ").as_str())));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert_not_key_lost(&st, "after a successful create");
}

/// A re-activation that saves nothing (a notebook / account / network switch
/// or a restore of material already in hand all call `activate(.., false)`)
/// does not end the state: only a saved new identity does.
#[test]
fn an_activate_that_saves_nothing_leaves_the_state_set() {
    let mut st = stub();
    st.apply_reveal_private(Err(keychain::KEY_LOST.to_string()));
    st.activate(ABANDON, false).expect("activate");
    assert_key_lost(&st, "after activate(persist=false)");
    st.activate(ABANDON, true).expect("activate and save");
    assert_not_key_lost(&st, "after activate(persist=true)");
}

/// The log line names the account CLASS; the classes must match the shell's
/// own account constants, or the line lies about which key was lost.
#[test]
fn account_classes_match_the_shell_accounts() {
    assert_eq!(keychain::account_class(KEYCHAIN_ACCOUNT), "seed");
    assert_eq!(keychain::account_class(PQ_IMPORTED_ACCOUNT), "quantum");
    for net in [Network::Mainnet, Network::Testnet4, Network::Signet, Network::Regtest] {
        assert_eq!(keychain::account_class(&format!("rpc-creds-{}", net.as_str())), "rpc");
    }
}

/// The copy fits every import kind, not only recovery phrases.
#[test]
fn the_copy_names_every_backup_kind() {
    for kind in ["recovery phrase", "WIF", "xprv", "hex"] {
        assert!(KEYSTORE_KEY_LOST_BODY.contains(kind), "{kind}");
    }
    assert!(KEYSTORE_KEY_LOST_BODY.contains("Nothing has been deleted."));
    assert!(KEYSTORE_KEY_LOST_BODY.contains("replaces the saved key"));
    assert!(!KEYSTORE_KEY_LOST_BODY.contains("left untouched"), "restoring or creating DOES replace the file");
}

/// Reset deletes the saved blob, so the key-lost state (which is about that
/// blob) ends with it. `erase_tests.rs` has the delete that fails.
#[test]
fn a_reset_that_deletes_the_key_clears_the_state() {
    let mut st = stub();
    st.apply_reveal_private(Err(keychain::KEY_LOST.to_string()));
    assert_key_lost(&st, "after the reveal");
    st.on_open_reset_confirm();
    st.on_reset_identity();
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_not_key_lost(&st, "after a reset that deleted the key");
    assert_eq!(st.create_replace_ack, CreateReplaceAck::None, "the acknowledgement ends with the state");
}

// ---- the create guard (enforced in the shell, for every client) ---------------

/// Every create action a client can send while key-lost, with the route it
/// lands on once allowed. `PickEntropySource` is reached through
/// `DoorCreate` (Slint), so it is driven from the entropy-source screen.
fn create_actions() -> Vec<(&'static str, Vec<Action>, Route)> {
    use crate::{EntropySourceAction, OnboardingAction as O};
    vec![
        ("device-24", vec![O::DoorCreateDevice(24).into()], Route::BackupWords),
        ("device-12", vec![O::DoorCreateDevice(12).into()], Route::BackupWords),
        ("device-18", vec![O::DoorCreateDevice(18).into()], Route::BackupWords),
        ("dice", vec![O::DoorCreateDice(24).into()], Route::Dice),
        ("dice-mixed", vec![O::DoorCreateDiceMixed.into()], Route::Dice),
        ("salt", vec![O::DoorCreateWithSalt(24).into()], Route::BackupWords),
        ("slint-door", vec![O::DoorCreate(24).into()], Route::EntropySource),
        ("pick-device", vec![O::DoorCreate(24).into(), EntropySourceAction::PickEntropySource("device".into()).into()], Route::BackupWords),
        ("pick-dice", vec![O::DoorCreate(24).into(), EntropySourceAction::PickEntropySource("dice".into()).into()], Route::Dice),
    ]
}

fn with_salt(st: &mut State) {
    st.view.backup_words.entropy_salt = "my own randomness".into();
}

#[test]
fn every_create_is_refused_while_key_lost_without_the_acknowledgement() {
    for (name, actions, _) in create_actions() {
        let mut st = lost_at_boot();
        with_salt(&mut st);
        st.new_word_count = 24;
        let before = st.view.clone();
        for a in actions {
            run(&mut st, a);
        }
        assert_eq!(st.view, before, "{name}: a refused create changes nothing");
        assert!(st.keys.pending_mnemonic.is_none(), "{name}: no phrase was generated");
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}");
    }
}

#[test]
fn every_create_runs_after_the_acknowledgement() {
    for (name, actions, lands) in create_actions() {
        let mut st = lost_at_boot();
        with_salt(&mut st);
        st.new_word_count = 24;
        run(&mut st, crate::OnboardingAction::KeyLostAcknowledgeReplace);
        assert_eq!(st.create_replace_ack, CreateReplaceAck::KeyLost, "{name}");
        for a in actions {
            run(&mut st, a);
        }
        assert_eq!(st.view.ui.screen, lands, "{name}");
        assert_key_lost(&st, name);
    }
}

/// Negative control: without the key-lost state the creates need no
/// acknowledgement, and an acknowledgement sent then is ignored (it cannot
/// pre-open the guard for a later key-lost).
#[test]
fn creates_are_not_guarded_outside_key_lost_and_a_stale_ack_is_ignored() {
    for (name, actions, lands) in create_actions() {
        let mut st = opted_in();
        // The unlock found no saved key: nothing to replace, no guard.
        st.apply_unlock_result(Ok(None));
        with_salt(&mut st);
        st.new_word_count = 24;
        for a in actions {
            run(&mut st, a);
        }
        assert_eq!(st.view.ui.screen, lands, "{name}");
    }
    let mut st = opted_in();
    st.apply_unlock_result(Ok(None));
    run(&mut st, crate::OnboardingAction::KeyLostAcknowledgeReplace);
    assert_eq!(st.create_replace_ack, CreateReplaceAck::None, "ignored outside key-lost");
    st.apply_unlock_result(Err(keychain::KEY_LOST.to_string()));
    run(&mut st, crate::OnboardingAction::DoorCreateDevice(24));
    assert_eq!(st.view.ui.screen, Route::Onboarding, "the stale ack did not open the guard");
}

#[test]
fn import_is_never_blocked_by_the_guard() {
    let mut st = lost_at_boot();
    run(&mut st, crate::OnboardingAction::DoorImport);
    assert_eq!(st.view.ui.screen, Route::ImportKey);
    run(&mut st, crate::ImportKeyAction::ImportConfirm(crate::Secret::from(ABANDON)));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert_not_key_lost(&st, "after the import");
}

/// The acknowledgement dies with the state: after a saved import ends it, a
/// new key-lost needs a new acknowledgement.
#[test]
fn the_acknowledgement_ends_with_the_state() {
    let mut st = lost_at_boot();
    run(&mut st, crate::OnboardingAction::KeyLostAcknowledgeReplace);
    st.activate(ABANDON, true).expect("save a new key");
    assert_eq!(st.create_replace_ack, CreateReplaceAck::None);
    st.view.ui.screen = Route::Onboarding;
    st.apply_reveal_private(Err(keychain::KEY_LOST.to_string()));
    run(&mut st, crate::OnboardingAction::DoorCreateDevice(24));
    assert_eq!(st.view.ui.screen, Route::Onboarding, "refused: the old ack is gone");
}

/// What is wrong with how the Android keychain answers when the file with a
/// saved key cannot be read: only a missing file is "no key", every other error
/// is an `Err` that names its kind and nothing else, and none is "key lost".
fn unread_blob_taken_for_none(src: &str) -> Vec<&'static str> {
    let lines = src.lines().map(str::trim).filter(|l| !l.starts_with("//"));
    let code: String = lines.map(|l| l.to_string() + "\n").collect();
    let body = |name: &str| {
        let start = code.find(&format!("\npub fn {name}(")).expect("the function");
        let rest = &code[start + 1..];
        rest[..rest[1..].find("\npub fn ").map_or(rest.len(), |e| e + 1)].to_string()
    };
    let load = body("load_secret_protected");
    let read = load.find("match std::fs::read(&path) {\n").expect("the read");
    let arms = &load[read..read + load[read..].find("};").expect("the end of the match")];
    let mut bad = Vec::new();
    let want = "match std::fs::read(&path) {\nOk(b) => b,\n\
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),\n\
        Err(e) => return Err(format!(\"read blob: {}\", e.kind())),\n";
    if arms != want {
        bad.push("load_secret_protected");
    }
    if !body("item_present").contains("\nstore_path(account)?.try_exists().map_err(|e| e.kind().to_string())\n") {
        bad.push("item_present");
    }
    if !body("identity_exists").contains("blob_path(account).try_exists().unwrap_or(true)\n") {
        bad.push("identity_exists");
    }
    bad
}

#[test]
fn an_unreadable_android_blob_is_an_error_and_not_no_key() {
    let src = include_str!("../../../graffito-platform/src/keychain/android.rs");
    assert_eq!(unread_blob_taken_for_none(src), Vec::<&str>::new());
    // negative controls
    let swap = |a: &str, b: &str| {
        assert_eq!(src.matches(a).count(), 1, "{a}");
        unread_blob_taken_for_none(&src.replacen(a, b, 1))
    };
    let kind = "format!(\"read blob: {}\", e.kind())";
    assert_eq!(swap("Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None)", "Err(_) => return Ok(None)"), ["load_secret_protected"]);
    assert_eq!(swap(kind, "format!(\"read {path:?}: {e}\")"), ["load_secret_protected"]);
    assert_eq!(swap(kind, "KEY_LOST.to_string()"), ["load_secret_protected"]);
    let probe = "store_path(account)?.try_exists().map_err(|e| e.kind().to_string())";
    assert_eq!(swap(probe, "Ok(store_path(account)?.exists())"), ["item_present"]);
    // Without a data directory it would look in "." and find nothing.
    assert_eq!(swap(probe, "blob_path(account).try_exists().map_err(|e| e.kind().to_string())"), ["item_present"]);
    assert_eq!(swap("blob_path(account).try_exists().unwrap_or(true)", "blob_path(account).exists()"), ["identity_exists"]);
}
