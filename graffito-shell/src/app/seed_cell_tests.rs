//! The session's one copy of the seed: where it came from for every way a
//! wallet opens, what empties it, what happens when it is missing, and that a
//! late answer of the key store never fills it for the wrong wallet.

use super::*;
use crate::{Action, TestHost};
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::sync::Arc;
use SeedOrigin::{KeyStore, SessionOnly};

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const OTHER: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
const TPUB: &str = "tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX";

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn stub() -> State {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    st.data_dir = std::env::temp_dir().join(format!(
        "graffito-seed-cell-tests-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&st.data_dir).unwrap();
    st.view.ui.screen = Route::Onboarding;
    st
}

/// Run one action the way the driver does: the handler, then its effects.
fn run(st: &mut State, a: impl Into<Action>) {
    st.dispatch_for_test(a.into());
    for e in std::mem::take(&mut st.effects) {
        let crate::Effect::Invoke(a) = e;
        st.dispatch_for_test(a);
    }
}

fn import(text: &str) -> State {
    let mut st = stub();
    import_into(&mut st, text);
    st
}

fn import_into(st: &mut State, text: &str) {
    run(st, crate::OnboardingAction::DoorImport);
    run(st, crate::ImportKeyAction::ImportConfirm(crate::Secret::from(text)));
    assert!(st.keys.material.holds(text), "imported");
}

/// Import while an answer of the key store is awaited: Welcome's door is shut
/// then, so only the confirm is sent.
fn import_over(st: &mut State, text: &str) {
    run(st, crate::ImportKeyAction::ImportConfirm(crate::Secret::from(text)));
}

fn answer(text: &str) -> Result<Option<Zeroizing<String>>, String> {
    Ok(Some(text.to_string().into()))
}

fn booted(text: &str) -> State {
    let mut st = stub();
    st.auto_unlock = true;
    st.begin_boot_saved_key_check();
    st.apply_unlock_result(answer(text));
    st
}

fn restored(text: &str) -> State {
    let mut st = stub();
    assert!(st.begin_restore_saved_key());
    st.finish_restore(answer(text));
    st
}

fn created() -> State {
    let mut st = stub();
    run(&mut st, crate::OnboardingAction::DoorCreateDevice(12));
    run(&mut st, crate::BackupWordsAction::BackupContinue);
    let phrase = st.keys.pending_mnemonic.clone().expect("a staged phrase");
    let words: Vec<&str> = st.quiz_indices.iter().map(|i| phrase.split(' ').nth(*i).unwrap()).collect();
    let words = Zeroizing::new(words.join(" "));
    run(&mut st, crate::QuizAction::QuizSubmit(crate::Secret::from(words.as_str())));
    st
}

/// What `boot_identity_from_env` does with an `APP_KEY`.
fn app_key(text: &str) -> State {
    let mut st = stub();
    st.activate(text, false).expect("activate");
    st
}

#[test]
fn the_origin_follows_the_way_the_wallet_opened() {
    for (way, st, want) in [
        ("boot", booted(ABANDON), KeyStore),
        ("Welcome unlock", restored(ABANDON), KeyStore),
        ("create", created(), KeyStore),
        ("import", import(ABANDON), KeyStore),
        ("APP_KEY", app_key(ABANDON), SessionOnly),
        ("watch-only import", import(TPUB), SessionOnly),
        ("watch-only boot", booted(TPUB), SessionOnly),
        ("watch-only unlock", restored(TPUB), SessionOnly),
    ] {
        assert_eq!(st.keys.material.origin(), Some(want), "{way}");
    }
    // `app_key` above stands for this line; the environment is not touched here.
    assert!(include_str!("boot_keys.rs").contains("app_key_env().map(|m| st.activate(&m, false))"));
}

/// Another notebook, account or network opens from the copy in hand: the
/// origin stays, both ways.
#[test]
fn a_switch_inside_the_wallet_keeps_the_origin() {
    for (mut st, want) in [(import(ABANDON), KeyStore), (app_key(ABANDON), SessionOnly)] {
        run(&mut st, crate::NotebooksAction::OpenNotebook(0));
        assert_eq!((st.view.ui.screen, st.keys.material.origin()), (Route::Home, Some(want)), "notebook");
        run(&mut st, crate::SettingsAction::OpenAccountPicker);
        run(&mut st, crate::AccountPickerAction::PickAccount(1));
        assert_eq!((st.account, st.keys.material.origin()), (1, Some(want)), "account");
        run(&mut st, crate::SettingsAction::SetNetwork("signet".into()));
        assert_eq!((st.network, st.keys.material.origin()), (Network::Signet, Some(want)), "network");
        // Text from outside is not the seed that was saved.
        st.activate(OTHER, false).unwrap();
        assert_eq!(st.keys.material.origin(), Some(SessionOnly), "other text");
    }
}

/// The iCloud switch writes the key store; watch-only text stays what it is.
#[test]
fn storing_the_key_makes_it_readable_but_never_watch_only_text() {
    for (text, want) in [(ABANDON, KeyStore), (TPUB, SessionOnly)] {
        let mut st = app_key(text);
        st.on_set_icloud_backup(false);
        assert_eq!(st.view.ui.status, "iCloud backup off", "stored");
        assert_eq!(st.keys.material.origin(), Some(want));
    }
}

/// A reveal never fills the cell or makes its seed readable; it can only prove
/// that the seed cannot be read back.
#[test]
fn a_reveal_only_ever_lowers_the_origin() {
    let lost = || Err(keychain::KEY_LOST.to_string());
    for (what, result, want) in [
        ("the same key", answer(ABANDON), KeyStore),
        ("cancelled", Err("cancelled".to_string()), KeyStore),
        ("another error", Err("busy".to_string()), KeyStore),
        ("another key", answer(OTHER), SessionOnly),
        ("no key", Ok(None), SessionOnly),
        ("key lost", lost(), SessionOnly),
    ] {
        let mut st = import(ABANDON);
        st.apply_reveal_private(result);
        assert_eq!(st.keys.material.origin(), Some(want), "{what}");
        assert!(st.keys.material.holds(ABANDON), "{what}: the wallet keeps working");
    }
    let mut st = app_key(ABANDON);
    st.apply_reveal_private(answer(ABANDON));
    assert_eq!(st.keys.material.origin(), Some(SessionOnly), "APP_KEY");
    let mut st = stub();
    st.apply_reveal_private(answer(ABANDON));
    assert!(!st.has_material(), "a reveal fills nothing");
}

/// A reset empties the cell itself, so a handle held elsewhere is empty too.
#[test]
fn a_reset_empties_the_cell_for_every_handle() {
    let mut st = import(ABANDON);
    let handle = st.keys.material.clone();
    assert!(handle.is_present());
    st.on_open_reset_confirm();
    run(&mut st, crate::ModalsAction::ResetIdentity);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert!(!handle.is_present() && !st.has_material() && handle.origin().is_none());
}

/// The boot read or Welcome's restore answers after the wallet it was asked
/// for was reset: nothing opens, and Welcome is usable again.
#[test]
fn a_late_answer_after_a_reset_is_dropped() {
    let mut boot = stub();
    boot.begin_boot_saved_key_check();
    boot.on_open_reset_confirm();
    run(&mut boot, crate::ModalsAction::ResetIdentity);
    boot.apply_unlock_result(answer(ABANDON));
    let mut door = stub();
    assert!(door.begin_restore_saved_key());
    door.on_open_reset_confirm();
    run(&mut door, crate::ModalsAction::ResetIdentity);
    door.finish_restore(answer(ABANDON));
    assert_eq!(door.welcome_answers, 1, "the tap was answered");
    for (way, st) in [("boot", &mut boot), ("door", &mut door)] {
        assert!(!st.has_material() && st.ident.is_none() && !st.auto_unlock, "{way}: opened a wallet that was reset");
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{way}");
        assert!(!st.create_replaces_saved(), "{way}: nothing is saved any more");
        st.settle_create_guard();
        assert!(!st.view.onboarding.welcome_busy, "{way}: Welcome stayed busy");
        // The next answer, asked for after the reset, is accepted.
        assert!(st.begin_restore_saved_key());
        st.finish_restore(answer(OTHER));
        assert!(st.keys.material.holds(OTHER), "{way}: the next restore");
    }
}

/// The same when another wallet was opened meanwhile, whatever the answer.
#[test]
fn a_late_answer_never_touches_another_open_wallet() {
    for late in [answer(ABANDON), Ok(None), Err(keychain::KEY_LOST.to_string()), Err("busy".into())] {
        let what = format!("{:?}", late.as_ref().map(|k| k.is_some()));
        let mut boot = stub();
        boot.begin_boot_saved_key_check();
        import_over(&mut boot, OTHER);
        boot.apply_unlock_result(late.clone());
        let mut door = stub();
        assert!(door.begin_restore_saved_key());
        import_over(&mut door, OTHER);
        door.finish_restore(late);
        for st in [boot, door] {
            assert!(st.keys.material.holds(OTHER), "{what}");
            assert_eq!(st.keys.material.origin(), Some(KeyStore), "{what}");
            assert!(st.saved_key_present && !st.boot_check_pending && !st.view.onboarding.key_lost, "{what}");
        }
    }
}

/// With a wallet open and no seed in memory, a tap that failed silently says
/// so and changes nothing.
#[test]
fn a_tap_that_needs_the_missing_seed_says_unlock_needed() {
    let taps: [(&str, Action); 5] = [
        ("open", crate::NotebooksAction::OpenNotebook(0).into()),
        ("account picker", crate::SettingsAction::OpenAccountPicker.into()),
        ("switch account", crate::AccountPickerAction::PickAccount(1).into()),
        ("network", crate::SettingsAction::SetNetwork("signet".into()).into()),
        ("iCloud", crate::UiAction::SetIcloudBackup(true).into()),
    ];
    for (what, tap) in taps {
        let mut st = import(ABANDON);
        st.view.account_picker.account_pick_mode = "switch".into();
        st.icloud_backup = false;
        st.view.ui.icloud_backup = what == "iCloud"; // the switch the user just moved
        let (route, address) = (st.view.ui.screen, st.ident.as_ref().unwrap().address.clone());
        st.keys.material.clear();
        run(&mut st, tap);
        assert_eq!(st.view.ui.status, crate::copy::UNLOCK_NEEDED, "{what}");
        assert_eq!((st.view.ui.screen, st.account), (route, 0), "{what}");
        assert_eq!(st.ident.as_ref().unwrap().address, address, "{what}");
        assert!(!st.icloud_backup && !st.view.ui.icloud_backup, "{what}: the switch shows what is stored");
    }
    // No wallet, so no seed is missing: the Import screen's switch is a choice
    // for the next save, and a network change says nothing.
    let mut st = stub();
    st.on_set_icloud_backup(true);
    run(&mut st, crate::SettingsAction::SetNetwork("signet".into()));
    assert!(st.icloud_backup);
    assert_eq!(st.view.ui.status, "");
}

/// Without the seed a network change changes nothing: not the network, not the
/// notebook, not the saved config. With no wallet open it works as ever.
#[test]
fn a_network_change_without_the_seed_changes_nothing() {
    let mut st = import(ABANDON);
    st.nb_index = 1;
    st.save_config();
    let saved = |st: &State| std::fs::read(st.data_dir.join("config.json")).unwrap();
    let before = saved(&st);
    st.keys.material.clear();
    run(&mut st, crate::SettingsAction::SetNetwork("signet".into()));
    assert_eq!(st.view.ui.status, crate::copy::UNLOCK_NEEDED);
    assert_eq!((st.network, st.nb_index), (Network::Regtest, 1));
    assert!(saved(&st) == before, "the saved config changed");
    let mut st = stub();
    st.save_config();
    let before = saved(&st);
    run(&mut st, crate::SettingsAction::SetNetwork("signet".into()));
    assert_eq!(st.network, Network::Signet);
    assert!(saved(&st) != before, "no wallet: the choice is saved");
}

fn fail_next_store() {
    FAIL_NEXT_SEED_STORE.with(|f| f.set(true));
}

/// After a failed store nobody knows what the key store holds, so the open
/// wallet's seed no longer counts as readable; a store that works mends it.
#[test]
fn a_failed_store_makes_the_seed_session_only() {
    let mut st = import(ABANDON);
    fail_next_store();
    import_over(&mut st, OTHER);
    assert!(st.keys.material.holds(ABANDON), "the import failed");
    assert_eq!(st.keys.material.origin(), Some(SessionOnly), "import");

    let mut st = import(ABANDON);
    let was = st.icloud_backup;
    fail_next_store();
    run(&mut st, crate::UiAction::SetIcloudBackup(!was));
    assert_eq!((st.icloud_backup, st.view.ui.icloud_backup), (was, was), "the switch went back");
    assert_eq!(st.keys.material.origin(), Some(SessionOnly), "iCloud switch");
    run(&mut st, crate::UiAction::SetIcloudBackup(!was));
    assert_eq!(st.keys.material.origin(), Some(KeyStore), "the next try worked");
}

/// A read asked for before a store failed may show what is no longer there; one
/// asked for after it shows what is.
#[test]
fn a_read_asked_for_before_a_failed_store_proves_nothing() {
    let ask = |st: &mut State, boot: bool| match boot {
        true => st.begin_boot_saved_key_check(),
        false => assert!(st.begin_restore_saved_key()),
    };
    let reply = |st: &mut State, boot: bool| match boot {
        true => st.apply_unlock_result(answer(ABANDON)),
        false => st.finish_restore(answer(ABANDON)),
    };
    for boot in [true, false] {
        for (failed_after, want) in [(true, SessionOnly), (false, KeyStore)] {
            let mut st = stub();
            if failed_after {
                ask(&mut st, boot);
            }
            fail_next_store();
            import_over(&mut st, OTHER);
            assert!(!st.has_material(), "the import failed");
            if !failed_after {
                ask(&mut st, boot);
            }
            reply(&mut st, boot);
            assert!(st.keys.material.holds(ABANDON));
            assert_eq!(st.keys.material.origin(), Some(want), "boot={boot} failed_after={failed_after}");
        }
    }
}

/// Two questions, a failed write between them, and the first answer: the second
/// question does not make it good. Neither does the first answer the second.
#[test]
fn a_second_question_does_not_hide_a_failed_store() {
    for cancelled_first in [false, true] {
        let mut st = stub();
        st.note_unlock_asked();
        fail_next_store();
        import_over(&mut st, OTHER);
        st.note_unlock_asked();
        if cancelled_first {
            assert!(!st.unlock_is_late(), "the first one was cancelled");
        }
        assert!(!st.unlock_is_late());
        st.activate_restored(ABANDON.to_string().into(), true);
        assert_eq!(st.keys.material.origin(), Some(SessionOnly), "cancelled_first={cancelled_first}");
    }
}

/// `ur:` in any case, and never a panic on a letter that ends past byte 3.
#[test]
fn a_ur_is_told_by_its_first_three_bytes() {
    for (text, want) in [("ur:x", true), ("UR:X", true), ("uR:", true), ("ur", false), ("", false), ("ab\u{20ac}", false), ("tr(ur:", false)] {
        assert_eq!(is_ur(text), want, "{text}");
        assert_eq!(text.to_lowercase().starts_with("ur:"), want, "{text}: as before");
    }
}

/// A panic while the lock is held does not take the app down, another thread
/// can empty the cell, and `Debug` prints no content.
#[test]
fn the_cell_survives_a_poisoned_lock_and_prints_no_content() {
    let cell = SeedCell::default();
    cell.set(ABANDON.to_string().into(), KeyStore);
    let shown = format!("{cell:?}");
    assert_eq!(shown, "SeedCell(Some(KeyStore))");
    let other = cell.clone();
    std::thread::spawn(move || other.poison_for_test()).join().unwrap_err();
    assert!(cell.holds(ABANDON));
    let other = cell.clone();
    std::thread::spawn(move || other.clear()).join().unwrap();
    assert!(!cell.is_present() && cell.copy().is_none());
}

/// No other field of the app state holds the seed text: these are all the
/// fields of the shell's state code with a wiping string in them, and the
/// screens hold none of it once a wallet is open.
#[test]
fn no_other_field_holds_the_seed() {
    const LISTED: &[(&str, &str)] = &[
        ("key_state.rs", "dice_rolls"),
        ("key_state.rs", "pending_import"),   // an import waiting for its account
        ("key_state.rs", "pending_mnemonic"), // a new phrase before it is confirmed
        ("key_state.rs", "pq_passphrase_generated"),
        ("mod.rs", "text"), // a note's text
        ("person.rs", "text"), // an import stopped at a question
        ("screens/settings.rs", "creds"),
        ("seed_cell.rs", "text"),
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");
    let (mut found, mut cells) = (std::collections::BTreeSet::new(), Vec::new());
    for dir in ["", "screens/"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") {
                continue;
            }
            let mut in_struct = false;
            for line in std::fs::read_to_string(root.join(dir).join(&name)).unwrap().lines() {
                let code = line.split("//").next().unwrap().trim();
                let head = code.trim_start_matches("pub(in crate::app) ").split(['{', '(']).next().unwrap();
                if code.ends_with('{') && (head.contains("struct ") || head.contains("enum ")) {
                    in_struct = true;
                } else if line.starts_with('}') {
                    in_struct = false;
                }
                let Some((field, ty)) = code.split_once(": ").filter(|_| in_struct) else { continue };
                let field = field.rsplit(' ').next().unwrap().to_string();
                if ty.contains("Zeroizing<String>") {
                    found.insert((format!("{dir}{name}"), field));
                } else if ty.contains("SeedCell") {
                    cells.push((format!("{dir}{name}"), field));
                }
            }
        }
    }
    let listed: std::collections::BTreeSet<_> = LISTED.iter().map(|(f, n)| (f.to_string(), n.to_string())).collect();
    assert_eq!(found, listed);
    assert_eq!(cells, [("key_state.rs".to_string(), "material".to_string())]);
    for st in [import(ABANDON), booted(ABANDON), restored(ABANDON)] {
        assert!(!format!("{:?}", st.view).contains("abandon"));
        let k = &st.keys;
        assert!(k.pending_import.is_none() && k.pending_mnemonic.is_none() && k.reveal_formats.is_none());
    }
}

/// `extract_descriptor` finds the whole descriptor, as a slice of its input.
#[test]
fn a_pasted_descriptor_is_found_without_a_copy() {
    let d = format!("tr([73c5da0a/86'/1'/0']{TPUB}/<0;1>/*)");
    for (input, want) in [
        (String::new(), ""),
        (format!(" {TPUB}\n"), TPUB),
        (format!("  {d} \n"), &*d),
        (format!("{{\"desc\":\"wpkh({TPUB}/0/*)\",\"x\":1}}"), &*format!("wpkh({TPUB}/0/*)")),
        ("a wpkh(A) b tr(B), c".into(), "tr(B)"), // taproot first
    ] {
        let got = extract_descriptor(&input);
        assert_eq!(got, want);
        assert!(input.as_bytes().as_ptr_range().contains(&got.as_ptr()) || got.is_empty(), "a slice of the input");
    }
}

/// A watch-only notebook with a script tree imports and opens again; only
/// adding an external wallet refuses one.
#[test]
fn a_watch_only_notebook_with_a_script_tree_imports_and_opens_again() {
    let d = format!("tr([73c5da0a/86'/1'/0']{TPUB}/<0;1>/*,pk({TPUB}/<2;3>/*))");
    let want = app_core::funding::FundingSource::parse(&d, Network::Regtest).unwrap().derive(0, 0).unwrap().address;
    for st in [import(&d), booted(&d), restored(&d)] {
        let ident = st.ident.as_ref().expect("open");
        assert!(ident.is_watch());
        assert_eq!(ident.address, want);
    }
}
