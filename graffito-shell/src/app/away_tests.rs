//! The app in the background: what leaves memory, what stays, and every way a
//! seed could be lost, or come back while the app is away. The same through
//! the real bridge is in `graffito-ffi/src/away_tests.rs`.

use super::away::{leave, SeedHome};
use super::review_plaintext_tests::funded;
use super::unlock_tests::{armor, asks, key, launched, App};
use super::*;
use crate::app::boot_keys::QuantumAnswer;
use crate::*;
use graffito_platform::keychain::{LoadOutcome, Proofs, SavedItem};
use std::sync::atomic::AtomicUsize;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const OTHER: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
const LONG: Duration = Duration::from_secs(30);

fn open(origin: SeedOrigin) -> State {
    let mut st = funded();
    st.keys.material.set(ABANDON.to_string().into(), origin);
    st.settle_screens();
    st
}

/// The app goes to the background; the key store has every item.
fn go(st: &mut State) {
    let alive = Arc::new(AtomicBool::new(true));
    leave(&st.keys.material, &st.poster, &alive, LONG, |_, _| Ok(true));
    // The worker looks for the quantum key after it has let `leave` go.
    let end = Instant::now() + LONG;
    while !st.keys.material.quantum_checked() {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
    st.settle_screens(); // the driver's step before each publish
}

/// Every field of [`KeyState`], dropped or kept, and why. The pattern has no
/// `..`: a new field does not compile until it has a line here.
#[test]
fn every_secret_field_is_dropped_or_kept_for_a_reason() {
    let mut st = open(SeedOrigin::KeyStore);
    let login = || keychain::RpcLogin { user: "u".into(), pass: "p".to_string().into(), node: None };
    let k = &mut st.keys;
    k.core_rpc_session_creds.insert("regtest".into(), login());
    k.core_rpc_login_dropped.insert("regtest".into(), login());
    k.pq_passphrase_generated = Some("four words".to_string().into());
    k.pq_imported = Some(app_core::notes_core::pq::MlKemKeypair::from_seed(app_core::notes_core::pq::MlKemAlg::MlKem768, &[7; 64]));
    k.pending_import = Some(OTHER.to_string().into());
    k.pending_mnemonic = Some(OTHER.to_string().into());
    k.dice_rolls = "123456".to_string().into();
    k.reveal_formats = app_core::keyexport::export_formats(ABANDON, Network::Regtest, 0, 0).ok();
    let asked = k.pq_look.start(true, st.ident.as_ref().map(|i| i.address.clone()));
    let mut app = App { ctx: crate::driver::Ctx::stub(false, st.poster.clone()), st };
    app.st.keys.material.clear(); // a tap waits for the seed
    app.tap(UiAction::SetIcloudBackup(true));
    let waits = app.st.keys.pending_unlock.is_some();
    app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
    app.st.keys.reveal_asked = true;
    crate::app::boot_keys::SCRIPTED_PERSON.with(|s| *s.borrow_mut() = Some(Vec::new()));
    app.st.ask_person(super::person::PersonFor::EraseKeys, ModalsAction::ResetIdentity.into());
    app.st.pass_person_for_test(super::person::PersonFor::ReplaceKey);
    assert!(app.st.person_passed(super::person::PersonFor::ReplaceKey));
    app.st.set_import_asked_for_test(ABANDON);
    app.st.hold_restore_for_test(ABANDON);
    assert!(app.st.restore_network().is_some());
    go(&mut app.st);

    const DROPPED: bool = false;
    const KEPT: bool = true;
    #[rustfmt::skip]
    let KeyState {
        core_rpc_session_creds, core_rpc_login_dropped, pq_passphrase_generated, pq_imported, pq_look,
        pending_unlock, reveal_asked, material, pending_import, pending_mnemonic, dice_rolls, reveal_formats,
        person_ask, person_pass: _, import_asked, cloud: _,
        nbk: _, // nbk_tests.rs
    } = &app.st.keys;
    #[rustfmt::skip]
    let table = [
        ("material", material.is_present(), DROPPED, "saved: the next tap that needs it asks for it"),
        ("pq_imported", pq_imported.is_some(), DROPPED, "saved: Sign and Quantum keys read it again"),
        ("reveal_formats", reveal_formats.is_some(), DROPPED, "showing a private key again always asks"),
        ("core_rpc_session_creds", !core_rpc_session_creds.is_empty(), KEPT, "typed and not saved; no wallet key"),
        ("core_rpc_login_dropped", !core_rpc_login_dropped.is_empty(), KEPT, "hides the login in a late error"),
        ("pq_passphrase_generated", pq_passphrase_generated.is_some(), KEPT, "belongs to the draft, which stays"),
        ("pq_look", pq_look.ask.is_some() && pq_look.saved == PqSaved::Yes, KEPT, "no secret; Sign must not forget that there is a key"),
        ("pending_unlock", pending_unlock.is_some() == waits, KEPT, "a PIN screen can stop the app; its answer is still to come"),
        ("reveal_asked", *reveal_asked, KEPT, "the same, for a reveal"),
        ("person_ask", person_ask.is_some(), KEPT, "the same, before a key is replaced or removed"),
        ("person_pass", app.st.person_passed(super::person::PersonFor::ReplaceKey), DROPPED, "whoever comes back is asked again"),
        ("import_asked", import_asked.is_some(), DROPPED, "the text is still in its field; Confirm asks again"),
        ("cloud", app.st.restore_network().is_some(), DROPPED, "a restored key that waits: the backup still has it"),
        ("pending_import", pending_import.is_some(), KEPT, "not a saved wallet yet"),
        ("pending_mnemonic", pending_mnemonic.is_some(), KEPT, "a new phrase would make the words written down wrong"),
        ("dice_rolls", !dice_rolls.is_empty(), KEPT, "not saved: the rolls cannot be had again"),
    ];
    assert!(waits);
    for (field, there, want, why) in table {
        assert_eq!(there, want, "{field}: {why}");
    }
    assert!(app.st.keys.pq_look.end(asked).is_some(), "the question still counts");
}

/// Only a seed that is there to be read again goes.
#[test]
fn an_error_no_and_a_session_seed_keep_the_seed() {
    for (origin, r, kept) in [
        (SeedOrigin::KeyStore, Ok(true), false),
        (SeedOrigin::KeyStore, Ok(false), true),
        (SeedOrigin::KeyStore, Err("busy".to_string()), true),
        (SeedOrigin::SessionOnly, Ok(true), true),
    ] {
        let mut st = open(origin);
        let alive = Arc::new(AtomicBool::new(true));
        let answer = r.clone();
        leave(&st.keys.material, &st.poster, &alive, LONG, move |_, _| answer.clone());
        st.settle_screens();
        assert_eq!(st.has_material(), kept, "{origin:?} {r:?}");
        if kept {
            // Opening another notebook meanwhile does not lose it either.
            st.activate(ABANDON, false).unwrap();
            assert_eq!(st.keys.material.origin(), Some(origin), "{origin:?} {r:?}");
        }
    }
    // A check that dies, or a driver that stopped: kept, and no key store call.
    for alive in [true, false] {
        let st = open(SeedOrigin::KeyStore);
        let alive = Arc::new(AtomicBool::new(alive));
        leave(&st.keys.material, &st.poster, &alive, LONG, |_, _| panic!("away test"));
        assert!(st.has_material());
    }
}

/// A slow key store does not hold the caller. Its answer still empties the
/// cell, unless the app came back, or left again, since it was asked.
#[test]
fn a_slow_key_store_blocks_nobody_and_a_late_answer_counts_once() {
    for back in [None, Some(false), Some(true)] {
        let st = open(SeedOrigin::KeyStore);
        let cell = &st.keys.material;
        let alive = Arc::new(AtomicBool::new(true));
        let (go, gate) = std::sync::mpsc::channel::<()>();
        let (gate, asked) = (Mutex::new(gate), Arc::new(AtomicUsize::new(0)));
        let n = asked.clone();
        leave(cell, &st.poster, &alive, Duration::from_millis(20), move |_, _| {
            let _ = gate.lock().unwrap().recv();
            n.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        });
        assert_eq!((cell.is_present(), asked.load(Ordering::SeqCst)), (true, 0), "returned before the answer");
        if let Some(leaves_again) = back {
            cell.come_back();
            if leaves_again {
                leave(cell, &st.poster, &alive, LONG, |_, _| Ok(false));
            }
        }
        drop(go);
        let end = Instant::now() + LONG;
        while asked.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(cell.is_present(), back.is_some(), "back={back:?}");
    }
}

/// A key the store answered with waits for the return, is wiped without one,
/// and is wiped on its way to the shell thread if the app leaves then.
#[test]
fn an_answer_waits_for_the_return_or_is_wiped() {
    let cell = SeedCell::default();
    let take = |a: super::seed_cell::HeldAnswer| a.take().map(|t| t.map(|t| t.to_string()));
    cell.leave();
    assert_eq!(take(cell.hold(key(ABANDON), Duration::from_millis(20))), Err("cancelled".into()));
    assert_eq!(take(cell.hold(Ok(None), LONG)), Ok(None), "nothing to wait for");
    assert_eq!(take(cell.hold(Err("busy".into()), LONG)), Err("busy".into()));

    let (worker, started) = (cell.clone(), std::sync::mpsc::channel());
    let tx = started.0;
    let t = std::thread::spawn(move || {
        tx.send(()).unwrap();
        worker.hold(key(ABANDON), LONG)
    });
    started.1.recv().unwrap();
    std::thread::sleep(Duration::from_millis(20));
    assert!(!t.is_finished(), "it waits");
    cell.come_back();
    assert_eq!(take(t.join().unwrap()), Ok(Some(ABANDON.into())));

    let on_its_way = cell.hold(key(ABANDON), LONG);
    cell.leave();
    cell.come_back();
    assert_eq!(take(on_its_way), Err("cancelled".into()));
}

/// The answer reaches the shell thread just as the app leaves: refused, said
/// once, and the next tap after the return asks once and goes on.
#[test]
fn a_tap_answered_while_away_is_not_run_and_the_next_one_is() {
    let mut app = App::locked(funded());
    app.st.view.ui.screen = Route::Notebooks;
    app.tap(NotebooksAction::OpenNotebook(0));
    app.st.keys.material.leave();
    app.answer(key(ABANDON));
    assert!(!app.st.has_material());
    assert_eq!((app.status(), app.st.view.ui.screen, app.asked()), (copy::UNLOCK_CANCELLED, Route::Notebooks, 1));
    app.st.keys.material.come_back();
    app.tap(NotebooksAction::OpenNotebook(0));
    app.answer(key(ABANDON));
    assert_eq!((app.st.view.ui.screen, app.asked(), app.st.has_material()), (Route::Home, 2, true));
}

/// A handler that copied the seed just before it went must not bring it back
/// as one that can never be dropped.
#[test]
fn a_copy_in_hand_does_not_refill_the_cell() {
    for returned in [false, true] {
        let mut st = open(SeedOrigin::KeyStore);
        let copy = st.seed_for("test").unwrap();
        go(&mut st);
        if returned {
            st.keys.material.come_back();
        }
        st.activate_copy(&copy).unwrap();
        assert_eq!(st.keys.material.origin(), returned.then_some(SeedOrigin::KeyStore), "returned={returned}");
        assert!(st.ident.is_some());
    }
}

/// A write of the key that runs while the app leaves: a good one completes and
/// the seed goes; a failed one keeps what may be the last copy.
#[test]
fn a_store_while_away_completes_or_keeps_the_seed() {
    graffito_platform::force_memory_keychain();
    for fails in [false, true] {
        let mut st = open(SeedOrigin::KeyStore);
        go(&mut st);
        FAIL_NEXT_SEED_STORE.with(|f| f.set(fails));
        assert_eq!(st.store_seed(ABANDON).is_err(), fails);
        assert_eq!(st.keys.material.origin(), fails.then_some(SeedOrigin::SessionOnly), "fails={fails}");
    }
    // Kept so far because the store had no answer; the write settles it.
    let mut st = open(SeedOrigin::KeyStore);
    let alive = Arc::new(AtomicBool::new(true));
    leave(&st.keys.material, &st.poster, &alive, LONG, |_, _| Ok(false));
    assert!(st.has_material());
    st.store_seed(ABANDON).unwrap();
    assert!(!st.has_material());
}

/// The answer to a reveal while away shows nothing.
#[test]
fn a_reveal_answered_while_away_stays_closed() {
    let mut st = open(SeedOrigin::KeyStore);
    st.view.ui.screen = Route::Settings;
    go(&mut st);
    st.apply_reveal_private(key(ABANDON));
    assert!(st.keys.reveal_formats.is_none() && !st.keys.reveal_asked);
    assert_eq!((st.view.ui.screen, st.view.ui.status.as_str()), (Route::Settings, "authentication cancelled"));
}

/// The quantum key goes too, and the next Sign has it read again: the note
/// never loses the layer. One read while away is not taken.
#[test]
fn the_quantum_key_goes_and_sign_reads_it_again() {
    let mut app = launched(false, armor(7));
    app.open_note_to_self();
    app.quantum(0, QuantumAnswer::Read(armor(7)));
    assert!(app.st.keys.pq_imported.is_some());
    app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
    go(&mut app.st);
    assert!(app.st.keys.pq_imported.is_none());
    assert_eq!(app.st.view.compose.pq_mlkem_caption, copy::QUANTUM_KEY_SAVED);
    assert_eq!((app.st.view.ui.screen, app.st.view.compose.compose_text.as_str()), (Route::Compose, "hello"), "the draft stays");
    assert!(!app.st.take_quantum_key(armor(7), true));
    assert_eq!((app.st.keys.pq_imported.is_none(), app.st.keys.pq_look.saved), (true, PqSaved::Yes));
    app.st.keys.material.come_back();
    let before = asks().len();
    app.sign(armor(7));
    assert_eq!((app.sealed_to(), asks().len()), (Some(7), before + 1));
}

/// Quantum keys stays open and true, and its export is read again; an open
/// export closes, and Back goes to Settings as always.
#[test]
fn quantum_keys_after_the_background() {
    let mut app = launched(true, armor(7));
    app.tap(SettingsAction::OpenPqKeys);
    let fp = app.st.view.ui.pq_import_fp.clone();
    assert!(!fp.is_empty());
    let state = |app: &App| {
        let q = &app.st.view.quantum_keys;
        // Export needs the key's line (checked below); its public QR stays too.
        assert!(!q.pq_imported_public_qr.is_empty() && q.pq_import_error.is_empty());
        q.pq_key_state
    };
    for open in [false, true] {
        if open {
            open_export(&mut app);
            assert_eq!(state(&app), QuantumKeyState::Ready);
        }
        app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
        go(&mut app.st);
        app.st.keys.material.come_back();
        assert!(app.st.keys.pq_imported.is_none());
        export_is_closed(&app);
        // As the drop left it: nothing repaints the screen for us here.
        assert_eq!((state(&app), &app.st.view.ui.pq_import_fp), (QuantumKeyState::Saved, &fp));
        app.st.update_pq_keys_screen();
        assert_eq!((state(&app), &app.st.view.ui.pq_import_fp), (QuantumKeyState::Saved, &fp));
    }
    app.tap(UiAction::NavBack);
    assert_eq!(app.st.view.ui.screen, Route::Settings);
}

/// The export of Quantum keys, by its own taps.
fn open_export(app: &mut App) {
    app.tap(UiAction::OpenPqExportPrivateConfirm);
    app.tap(ModalsAction::PqImportedRevealPrivate);
    let m = &app.st.view.modals;
    assert!(!m.pq_imported_private_value.is_empty() && m.pq_imported_private_qr != Default::default());
}

/// On Quantum keys, with nothing of the export or its dialog in the views.
fn export_is_closed(app: &App) {
    let v = &app.st.view;
    assert_eq!(v.ui.screen, Route::QuantumKeys);
    assert!(v.modals == ModalsView::default() && !v.ui.pq_show_export_private_confirm);
}

/// The question before the export closes too, with nothing shown yet and
/// whether or not the key leaves memory; the next one is asked afresh.
#[test]
fn the_question_before_an_export_closes_in_the_background() {
    for saved in [false, true] {
        let mut app = launched(true, armor(7));
        app.tap(SettingsAction::OpenPqKeys);
        app.tap(UiAction::OpenPqExportPrivateConfirm);
        assert!(app.st.view.ui.pq_show_export_private_confirm);
        if saved {
            app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
            go(&mut app.st);
        } else {
            app.st.keys.material.leave();
            app.st.settle_screens();
        }
        export_is_closed(&app);
        app.st.keys.material.come_back();
        open_export(&mut app);
        app.tap(UiAction::NavBack);
        export_is_closed(&app);
        app.tap(UiAction::NavBack);
        assert_eq!(app.st.view.ui.screen, Route::Settings, "saved={saved}");
    }
}

/// The one before the derived key is copied closes the same way.
#[test]
fn the_question_before_a_backup_closes_in_the_background() {
    for saved in [false, true] {
        let mut app = launched(true, armor(7));
        app.tap(SettingsAction::OpenPqKeys);
        app.tap(UiAction::OpenPqBackupConfirm);
        assert!(crate::open_modals(&app.st.view).contains(&crate::Modal::PqBackupConfirm));
        if saved {
            app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
            go(&mut app.st);
        } else {
            app.st.keys.material.leave();
            app.st.settle_screens();
        }
        assert!(!crate::open_modals(&app.st.view).contains(&crate::Modal::PqBackupConfirm), "saved={saved}");
        assert_eq!(app.st.view.ui.screen, Route::QuantumKeys);
        app.st.keys.material.come_back();
        app.tap(UiAction::NavBack);
        assert_eq!(app.st.view.ui.screen, Route::Settings, "saved={saved}");
    }
}

/// Quantum keys opened from a draft: after the background, one Back leads to
/// the draft, with its text and choices, also when the export was open, and also
/// when the key stays in memory.
#[test]
fn back_from_a_closed_export_leads_to_the_draft() {
    for (export, saved) in [(false, true), (true, true), (true, false)] {
        let mut app = launched(false, armor(7));
        app.open_note_to_self();
        app.quantum(0, QuantumAnswer::Read(armor(7)));
        app.tap(ComposeAction::SetFeeTier(2));
        let choices = |app: &App| {
            let c = &app.st.view.compose;
            (c.compose_text.as_str().to_string(), c.fee_tier, c.rate_text.clone(), c.compose_private, app.st.compose_overrides.clone())
        };
        let before = choices(&app);
        assert!(before.0 == "hello" && before.1 == 2 && !before.4.is_empty());
        app.tap(SettingsAction::OpenPqKeys);
        if export {
            open_export(&mut app);
        }
        if saved {
            app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
            go(&mut app.st);
        } else {
            app.st.keys.material.leave();
            app.st.settle_screens();
        }
        export_is_closed(&app);
        assert_eq!(app.st.keys.pq_imported.is_none(), saved);
        app.st.keys.material.come_back();
        app.tap(UiAction::NavBack);
        assert_eq!((app.st.view.ui.screen, choices(&app)), (Route::Compose, before), "export={export} saved={saved}");
    }
}

/// Dropped on a screen that Compose is behind: Compose does not go on saying
/// that the key is in memory.
#[test]
fn compose_behind_another_screen_says_saved_after_the_background() {
    for confirm in [false, true] {
        let mut app = launched(false, armor(7));
        app.open_note_to_self();
        app.quantum(0, QuantumAnswer::Read(armor(7)));
        assert_eq!(app.st.view.compose.pq_key_state, QuantumKeyState::Ready);
        if confirm {
            app.sign(armor(7));
            assert_eq!(app.sealed_to(), Some(7));
        } else {
            app.tap(SettingsAction::OpenPqKeys);
        }
        assert_ne!(app.st.view.ui.screen, Route::Compose);
        app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
        go(&mut app.st);
        app.st.keys.material.come_back();
        app.tap(if confirm { UiAction::ConfirmCancel } else { UiAction::NavBack });
        let c = &app.st.view.compose;
        assert_eq!((app.st.view.ui.screen, c.pq_key_state), (Route::Compose, QuantumKeyState::Saved), "confirm={confirm}");
        assert_eq!(c.pq_mlkem_caption, copy::QUANTUM_KEY_SAVED);
    }
}

/// A boot unlock that ended while away left a wallet open without its seed:
/// accepting the terms leads to it, not to Welcome.
#[test]
fn the_terms_lead_to_the_open_wallet_without_its_seed() {
    let mut app = App::locked(funded());
    app.st.enter_first_run_terms();
    app.tap(TermsAction::AcceptTerms);
    assert_eq!(app.st.view.ui.screen, Route::Notebooks);
}

/// The driver's link does not keep a seed alive, and works before boot.
#[test]
fn the_link_ends_with_the_shell() {
    let home = SeedHome::default();
    let link = home.link();
    let mut st = State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    st.use_seed_home(home);
    st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::SessionOnly);
    assert!(link.holds_seed_for_test());
    drop(st);
    assert!(!link.holds_seed_for_test());
    link.entered_background(&Poster::with_epoch(Arc::new(|| {}), u64::MAX - 12), &Arc::new(AtomicBool::new(true)));
}

/// The saved item must open and be the seed held here. A file whose key is
/// gone, or that holds another wallet, keeps what may be the last copy.
#[test]
fn a_saved_item_that_does_not_open_or_differs_keeps_the_seed() {
    let lost = || Err(keychain::KEY_LOST.to_string());
    for (item, kept) in [(key(ABANDON), false), (key(OTHER), true), (Ok(None), true), (lost(), true), (Err("busy".into()), true)] {
        let st = open(SeedOrigin::KeyStore);
        let alive = Arc::new(AtomicBool::new(true));
        let what = format!("{:?}", item.as_ref().map(|t| t.as_ref().map(|t| t.to_string())));
        let read = Mutex::new(item);
        leave(&st.keys.material, &st.poster, &alive, LONG, move |_, same| {
            read.lock().unwrap().clone().map(|t| t.is_some_and(|t| same(SavedItem::Opened(&t))))
        });
        assert_eq!(st.has_material(), kept, "{what}");
    }
}

/// The same for the quantum key in memory: only the very key that was read back
/// goes.
#[test]
fn only_the_quantum_key_that_was_read_back_goes() {
    for (item, checked, kept) in [(armor(7), true, false), (armor(8), true, true), (key("no key"), false, true)] {
        let mut st = open(SeedOrigin::KeyStore);
        st.keys.pq_imported = Some(app_core::notes_core::pq::MlKemKeypair::from_seed(app_core::notes_core::pq::MlKemAlg::MlKem768, &[7; 64]));
        let alive = Arc::new(AtomicBool::new(true));
        let (done, asked) = std::sync::mpsc::channel();
        let read = Mutex::new(item);
        leave(&st.keys.material, &st.poster, &alive, LONG, move |account, same| {
            if account != PQ_IMPORTED_ACCOUNT {
                return Ok(false);
            }
            let r = read.lock().unwrap().clone().map(|t| t.is_some_and(|t| same(SavedItem::Opened(&t))));
            done.send(()).unwrap();
            r
        });
        asked.recv_timeout(LONG).unwrap();
        let end = Instant::now() + LONG;
        while checked && !st.keys.material.quantum_checked() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        }
        st.settle_screens();
        assert_eq!((st.keys.pq_imported.is_some(), st.keys.material.quantum_checked()), (kept, checked));
    }
}

const BLOB: &[u8] = b"iv and ciphertext";

/// A key store on a locked phone, with the decision the Android one makes: the
/// file holds `saved`, as this process has seen before, or has not.
fn locked_store(account: &'static str, saved: Option<Zeroizing<String>>) -> Arc<Proofs> {
    let proofs = Arc::new(Proofs::new());
    if let Some(saved) = saved {
        proofs.proven(account, proofs.turn(account), BLOB, &saved);
    }
    proofs
}

fn refused(proofs: &Proofs, account: &str, same: &mut dyn FnMut(SavedItem) -> bool) -> Result<bool, String> {
    let read = || Err(keychain::KEY_LOCKED.to_string());
    proofs.check(account, same, read, || Some(true), || Some(BLOB.to_vec()), || LoadOutcome::Decrypted)
}

/// The power button locks the phone before the app hears of it, so the saved key
/// does not open: the seed goes all the same if it is the one proven before.
#[test]
fn on_a_locked_phone_only_the_proven_seed_goes() {
    for (origin, proven, kept) in [
        (SeedOrigin::KeyStore, Some(ABANDON), false),
        (SeedOrigin::KeyStore, Some(OTHER), true),
        (SeedOrigin::KeyStore, None, true),
        (SeedOrigin::SessionOnly, Some(ABANDON), true),
    ] {
        let st = open(origin);
        let store = locked_store(KEYCHAIN_ACCOUNT, proven.map(|t| t.to_string().into()));
        leave(&st.keys.material, &st.poster, &Arc::new(AtomicBool::new(true)), LONG, move |a, same| refused(&store, a, same));
        assert_eq!(st.has_material(), kept, "{origin:?} {}", proven.is_some());
    }
}

/// The app is back before the answer, or the seed became the only copy while the
/// check ran (a store of another wallet began): it stays.
#[test]
fn a_proven_seed_stays_when_the_app_is_back_or_a_store_has_begun() {
    for back in [false, true] {
        let st = open(SeedOrigin::KeyStore);
        let cell = st.keys.material.clone();
        let store = locked_store(KEYCHAIN_ACCOUNT, Some(ABANDON.to_string().into()));
        leave(&st.keys.material, &st.poster, &Arc::new(AtomicBool::new(true)), LONG, move |a, same| {
            let r = refused(&store, a, same);
            if a == KEYCHAIN_ACCOUNT {
                assert_eq!(r, Ok(true));
                if back { cell.come_back() } else { cell.set_origin(SeedOrigin::SessionOnly) }
            }
            r
        });
        assert!(st.has_material(), "back={back}");
    }
}

/// The same for the quantum key in memory, in every size. It is compared as the
/// text that is saved for it.
#[test]
fn on_a_locked_phone_only_the_proven_quantum_key_goes() {
    use app_core::passphrase::MlKemLevel::*;
    for (level, proven) in [(MlKem512, "own"), (MlKem768, "own"), (MlKem1024, "own"), (MlKem768, "other"), (MlKem768, "none")] {
        let (kp, own) = app_core::pqkeys::generate_native_private(level, &[]).unwrap();
        let (_, other) = app_core::pqkeys::generate_native_private(level, &[]).unwrap();
        // An import is saved in the same form.
        let parsed = app_core::pgp_import::parse_mlkem_key(&own).unwrap();
        assert!(app_core::pqkeys::import_to_native_private(&parsed).unwrap().1 == own);
        let mut st = open(SeedOrigin::KeyStore);
        st.keys.pq_imported = Some(kp);
        let store = locked_store(PQ_IMPORTED_ACCOUNT, match proven { "own" => Some(own), "other" => Some(other), _ => None });
        let (done, asked) = std::sync::mpsc::channel();
        leave(&st.keys.material, &st.poster, &Arc::new(AtomicBool::new(true)), LONG, move |a, same| {
            let r = refused(&store, a, same);
            if a == PQ_IMPORTED_ACCOUNT {
                done.send(r.is_ok()).unwrap();
            }
            r
        });
        let checked = asked.recv_timeout(LONG).unwrap();
        assert_eq!(checked, proven != "none");
        let end = Instant::now() + LONG;
        while checked && !st.keys.material.quantum_checked() {
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        }
        st.settle_screens();
        assert_eq!(st.keys.pq_imported.is_some(), proven != "own", "{proven}");
    }
}

/// With the open wallet's seed dropped, a text that did not come from the key
/// store does not count as one that can be read again.
#[test]
fn another_text_after_a_drop_is_only_in_memory() {
    let mut st = open(SeedOrigin::KeyStore);
    go(&mut st);
    st.keys.material.come_back();
    st.activate(OTHER, false).unwrap();
    assert_eq!(st.keys.material.origin(), Some(SeedOrigin::SessionOnly));
    go(&mut st);
    assert!(st.has_material(), "nothing else has it");
}

/// Another wallet is not saved over the open one while the open one's seed is
/// only in the key store: Apple's write can lose the old item when it fails.
/// With the seed in memory it is tried, and a failure keeps the seed.
#[test]
fn a_different_wallet_is_not_saved_over_a_dropped_seed() {
    let mut st = open(SeedOrigin::KeyStore);
    go(&mut st);
    st.keys.material.come_back();
    FAIL_NEXT_SEED_STORE.with(|f| f.set(true));
    assert_eq!(st.activate(OTHER, true), Err(copy::UNLOCK_NEEDED.to_string()));
    assert!(FAIL_NEXT_SEED_STORE.with(|f| f.get()), "the key store was not touched");
    st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
    assert_eq!(st.activate(OTHER, true), Err(copy::KEY_NOT_SAVED.to_string()));
    assert!(!FAIL_NEXT_SEED_STORE.with(|f| f.get()));
    assert!(st.keys.material.holds(ABANDON));
    assert_eq!(st.keys.material.origin(), Some(SeedOrigin::SessionOnly));
}

/// Copy public key after the background: read again, or said why not.
#[test]
fn copying_the_public_quantum_key_reads_it_again_or_says_why() {
    let lost = || Err(keychain::KEY_LOST.to_string());
    for (item, problem) in [(armor(7), ""), (Err("busy".into()), copy::QUANTUM_KEY_UNREAD_REPLACE), (Ok(None), copy::QUANTUM_KEY_UNREAD_REPLACE), (lost(), copy::QUANTUM_KEY_LOST_REMOVE)] {
        let mut app = launched(true, armor(7));
        app.tap(SettingsAction::OpenPqKeys);
        app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
        go(&mut app.st);
        app.st.keys.material.come_back();
        assert!(app.st.keys.pq_imported.is_none());
        boot_keys::SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().item = item);
        let toasts = app.st.view.ui.toast_nonce;
        app.tap(QuantumKeysAction::PqImportedCopyPublic);
        assert_eq!(app.st.view.quantum_keys.pq_import_error.as_str(), problem);
        assert_eq!(app.st.view.ui.toast_nonce > toasts, problem.is_empty(), "copied: {problem}");
    }
}

/// A refresh of every notebook without the seed: coins and public notes land in
/// the other notebook, a new private note is said to need an unlock and is
/// looked for by the next scan, and the same refresh with the seed reads it.
#[test]
fn a_refresh_without_the_seed_applies_what_needs_no_key_and_says_so() {
    use app_core::notes_core::bundle::{BundleUtxo, OnchainTx, SyncBundle};
    let (public, private) = ("aa".repeat(32), "bb".repeat(32));
    for (secret, on) in [(false, Route::Notebooks), (true, Route::Notebooks), (true, Route::Coins), (true, Route::NbkList)] {
        // From the new list no old notebook can be opened.
        let says = secret && on != Route::NbkList;
        let mut st = super::money_text_tests::wallet(ABANDON, &[50_000], &[], &[]);
        st.view.ui.screen = on;
        let material = parse_key_material(ABANDON, Network::Regtest).unwrap();
        let other = realize(&material, Network::Regtest, 0, 1).unwrap();
        let path = st.store_path_for(&st.nb_addrs[1].2.clone());
        save_store_file(&*st.host, &Store::new(&other.output_x(), Network::Regtest), &path);
        let mut outpoint = [0xcc; 36];
        outpoint[32..].fill(0);
        let sealed = app_core::notes_core::crypt::seal(&other.full().unwrap().enc_key, &outpoint, b"for me").unwrap();
        let note = |private, body: &[u8]| app_core::notes_core::envelope::encode_outputs(if private { app_core::notes_core::envelope::FLAG_PRIVATE } else { 0 }, None, body, 500).unwrap();
        let tx = |txid: &str, payloads: Vec<Vec<u8>>| OnchainTx {
            txid: txid.into(),
            height: Some(5),
            spends_from_self: true,
            pays_self: true,
            payloads: payloads.iter().map(hex::encode).collect(),
            first_input_outpoint: Some(format!("{}:0", "cc".repeat(32))),
            blocktime: None, sender: None, author_candidates: Vec::new(), recipient: None,
            input_prevout_spks: Vec::new(), output_addrs: Vec::new(),
        };
        let mut txs = vec![tx(&public, note(false, b"for all"))];
        if secret {
            txs.push(tx(&private, note(true, &sealed)));
        }
        let coin = BundleUtxo { txid: private.clone(), vout: 1, value: 7_000, height: Some(5), owner_address: None };
        let found = SyncBundle { network: "regtest".into(), full: true, tip_height: 9, utxos: vec![coin], notes_onchain: txs, ..Default::default() };
        let refresh = |st: &mut State| {
            let r = WalletStoresRefreshResult {
                purpose: WalletStoresPurpose::Notebooks,
                fp8: st.notebooks_fp8.clone().unwrap(),
                network: st.network,
                account: st.account,
                current_index: Some(0),
                current_address: st.ident.as_ref().map(|i| i.address.clone()),
                current_statuses: Vec::new(),
                current_dropped_lookup: HashMap::new(),
                current_dropped_unspent: HashMap::new(),
                results: vec![
                    NotebookBundleResult { index: 0, bundle: Ok(SyncBundle { network: "regtest".into(), full: true, tip_height: 9, ..Default::default() }) },
                    NotebookBundleResult { index: 1, bundle: Ok(found.clone()) },
                ],
                change: Ok(Vec::new()),
            };
            st.apply_wallet_stores_refresh_result(r);
        };
        st.keys.material.clear();
        refresh(&mut st);
        let locked = Store::load(&path).unwrap();
        assert_eq!((locked.balance(), locked.notes.len(), locked.addr_stats.is_none()), (7_000, 1, true));
        assert_eq!(locked.notes[0].text.as_deref(), Some("for all"));
        assert_eq!(st.view.ui.status, if says { copy::NOTES_NEED_UNLOCK } else { "" });
        let cursor = scan_cursor(&locked);
        assert!(cursor.known_confirmed.contains(&private), "its coin alone would end the walk");
        assert_eq!(cursor.must_see.contains(&private), secret);
        if on == Route::NbkList {
            // The scan was answered: that ends the failure of an older one, and nothing else.
            let spending = copy::spending_scan_failed(copy::SPENDING_SERVER_ERROR);
            for (before, after) in [(copy::SYNC_FAILED, ""), (spending.as_str(), spending.as_str()), ("Another message", "Another message"), ("", "")] {
                st.view.ui.status = before.into();
                refresh(&mut st);
                assert_eq!(st.view.ui.status, after);
            }
        }
        // The spending scan that follows does not hide it.
        st.show_spending_scan(SpendingScanStart::AfterNotebooks);
        assert_eq!(st.view.ui.status == copy::NOTES_NEED_UNLOCK, says);

        st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
        refresh(&mut st);
        let read = Store::load(&path).unwrap();
        assert_eq!((read.notes.len(), read.sealed_arrivals.is_empty(), st.view.ui.status.as_str()), (1 + usize::from(secret), true, ""));
        assert_eq!(read.notes.iter().any(|n| n.text.as_deref() == Some("for me")), secret);
    }
}

/// Welcome after a boot unlock that was dropped because the app was away. The
/// driver is stopped, so nothing here reaches a key store.
fn put_off(st: &mut State, dead: &Arc<AtomicBool>) {
    st.view.ui.screen = Route::Onboarding;
    st.begin_boot_saved_key_check();
    st.keys.material.leave();
    st.boot_unlock_dropped(dead);
    st.settle_screens();
    assert!(!st.boot_check_pending && st.view.onboarding.saved_key_present, "put off");
}

/// A choice made on Welcome before the return ends the second boot unlock,
/// also when the user is back on Welcome by then; and the return can be
/// handled before the dropped answer.
#[test]
fn a_choice_on_welcome_goes_before_the_second_boot_unlock() {
    let dead = Arc::new(AtomicBool::new(false));
    type Choice = fn(&mut State);
    let choices: [(&str, Choice, bool); 4] = [
        ("none", |_| {}, true),
        ("import and back", |st| {
            st.dispatch_onboarding(OnboardingAction::DoorImport);
            st.settle_screens();
            assert!(st.nav_back(&AtomicBool::new(false), &mut |_| {}));
        }, false),
        ("a refused create", |st| st.dispatch_onboarding(OnboardingAction::DoorCreateDevice(12)), false),
        ("the replace question", |st| st.dispatch_onboarding(OnboardingAction::CreateAcknowledgeReplace), false),
    ];
    for (what, choose, again) in choices {
        let mut st = State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        put_off(&mut st, &dead);
        choose(&mut st);
        st.settle_screens();
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{what}");
        st.keys.material.come_back();
        st.unlock_on_return(&dead);
        assert_eq!(st.boot_check_pending, again, "{what}");
        st.boot_check_pending = false;
        st.unlock_on_return(&dead);
        assert!(!st.boot_check_pending, "{what}: once");
    }
    let mut st = State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    st.view.ui.screen = Route::Onboarding;
    st.begin_boot_saved_key_check();
    st.unlock_on_return(&dead);
    st.boot_unlock_dropped(&dead);
    assert!(st.boot_check_pending, "the app is back already");
}

/// A key that is refused leaves the open account and notebook, and the network,
/// as they were: import, the quiz, and a network the key does not fit.
#[test]
fn a_refused_key_leaves_the_account_and_the_notebook() {
    for quiz in [false, true] {
        let mut st = open(SeedOrigin::KeyStore);
        (st.account, st.nb_index) = (1, 2);
        let copy = st.keys.material.copy_with_origin().unwrap();
        st.activate_copy(&copy).unwrap();
        let address = st.ident.as_ref().unwrap().address.clone();
        go(&mut st);
        st.keys.material.come_back();
        if quiz {
            st.stage_new_mnemonic(OTHER.to_string().into());
            st.dispatch_backup_words(BackupWordsAction::BackupContinue);
            let words: Vec<&str> = OTHER.split(' ').collect();
            let answer: Vec<&str> = st.quiz_indices.iter().map(|i| words[*i]).collect();
            st.dispatch_quiz(QuizAction::QuizSubmit(Secret::from(answer.join(" "))));
            assert_eq!(st.view.ui.status, copy::UNLOCK_NEEDED);
        } else {
            st.dispatch_import_key(ImportKeyAction::ImportConfirm(Secret::from(OTHER)));
            assert_eq!(st.view.import_key.import_feedback, copy::UNLOCK_NEEDED);
        }
        assert_eq!((st.account, st.nb_index), (1, 2), "quiz={quiz}");
        assert_eq!(st.ident.as_ref().unwrap().address, address);
        assert!(st.wallet_public().is_some(), "the wallet still answers");
    }

    // A testnet WIF does not parse on mainnet.
    let mut st = open(SeedOrigin::KeyStore);
    let wif = app_core::notes_core::export::leaf_wif(&[1; 32], 0, Network::Regtest, 0, 0).unwrap();
    st.activate(&wif, false).unwrap();
    st.dispatch_settings(SettingsAction::SetNetwork("mainnet".into()));
    assert_eq!(st.view.ui.status, copy::NETWORK_NOT_CHANGED);
    assert_eq!((st.network, st.view.settings.settings_network.as_str()), (Network::Regtest, "regtest"));
    assert!(st.wallet_public().is_some());
}
