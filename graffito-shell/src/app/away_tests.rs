//! The app in the background: what leaves memory, what stays, and every way a
//! seed could be lost, or come back while the app is away. The same through
//! the real bridge is in `graffito-ffi/src/away_tests.rs`.

use super::away::{leave, SeedHome};
use super::review_plaintext_tests::funded;
use super::unlock_tests::{armor, asks, key, launched, App};
use super::*;
use crate::app::boot_keys::QuantumAnswer;
use crate::*;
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
    leave(&st.keys.material, &st.poster, &alive, LONG, |_| Ok(true));
    // The worker looks for the quantum key after it has let `leave` go.
    let end = Instant::now() + LONG;
    while !st.keys.material.quantum_must_go() {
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
    go(&mut app.st);

    const DROPPED: bool = false;
    const KEPT: bool = true;
    #[rustfmt::skip]
    let KeyState {
        core_rpc_session_creds, core_rpc_login_dropped, pq_passphrase_generated, pq_imported, pq_look,
        pending_unlock, reveal_asked, material, pending_import, pending_mnemonic, dice_rolls, reveal_formats,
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
        leave(&st.keys.material, &st.poster, &alive, LONG, move |_| answer.clone());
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
        leave(&st.keys.material, &st.poster, &alive, LONG, |_| panic!("away test"));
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
        leave(cell, &st.poster, &alive, Duration::from_millis(20), move |_| {
            let _ = gate.lock().unwrap().recv();
            n.fetch_add(1, Ordering::SeqCst);
            Ok(true)
        });
        assert_eq!((cell.is_present(), asked.load(Ordering::SeqCst)), (true, 0), "returned before the answer");
        if let Some(leaves_again) = back {
            cell.come_back();
            if leaves_again {
                leave(cell, &st.poster, &alive, LONG, |_| Ok(false));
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
        st.activate(&copy, false).unwrap();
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
    leave(&st.keys.material, &st.poster, &alive, LONG, |_| Ok(false));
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
/// export closes.
#[test]
fn quantum_keys_after_the_background() {
    let mut app = launched(true, armor(7));
    app.tap(SettingsAction::OpenPqKeys);
    let fp = app.st.view.ui.pq_import_fp.clone();
    assert!(!fp.is_empty());
    for open in [false, true] {
        if open {
            app.tap(ModalsAction::PqImportedRevealPrivate);
            assert!(!app.st.view.modals.pq_imported_private_value.is_empty(), "read again");
        }
        app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
        go(&mut app.st);
        app.st.keys.material.come_back();
        assert!(app.st.keys.pq_imported.is_none() && app.st.view.modals.pq_imported_private_value.is_empty());
        assert_eq!(app.st.view.ui.screen, if open { Route::Settings } else { Route::QuantumKeys });
        app.st.update_pq_keys_screen();
        assert_eq!(app.st.view.ui.pq_import_fp, fp);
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
