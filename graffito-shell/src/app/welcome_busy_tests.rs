//! Welcome busy (2026-12-20): the shell owns Welcome's busy state
//! (`OnboardingView::welcome_busy`) and refuses competing Welcome actions
//! while it is set, so clients grey out Welcome from that flag alone.
//!
//! One test per cell of the transition table in
//! `docs/plans/native-ui-contracts.md`, "Welcome busy". Each test is named
//! `<action>_x_<state>`: actions `create_door`, `import`, `restore`, `back`,
//! `boot_answer` (plus the extra row `pick`); states `idle`, `busy_create`,
//! `busy_restore`, `held`, `off_welcome`, `boot_pending`.
//!
//! "Refused" means a no-op: the view, `welcome_answers`, the busy state and
//! any held create are exactly as before, and for the restore no keychain
//! read starts (`begin_restore_saved_key` returns false, and the driver arm
//! starts its worker only on true: the source check at the end, and
//! `graffito-shell/tests/restore_busy_refused.rs` through a real driver).
//! Every navigation and exit is driven through the real action
//! (`dispatch_onboarding`, `nav_back`, the boot answers), never by setting
//! the route, except the forced busy(create) state, which exists only while
//! a synchronous Welcome action runs and is entered from inside one.

use super::*;
use crate::{Action, EntropySourceAction, OnboardingAction as O, TestHost};
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const STALE: &str = "a status from before";

fn stub() -> State {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!(
        "graffito-welcome-busy-tests-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir;
    st.view.ui.screen = Route::Onboarding;
    st.view.backup_words.entropy_salt = "my own randomness".into();
    st.new_word_count = 24;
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

/// The real back (`UiAction::NavBack`'s handler), then the settle.
fn back(st: &mut State) -> bool {
    let moved = st.nav_back(&AtomicBool::new(false), &mut |_| {});
    st.settle_screens();
    moved
}

/// What the driver's `RestoreSavedKey` arm calls before it starts the
/// keychain read on a worker (it starts none on `false`).
fn restore(st: &mut State) -> bool {
    let accepted = st.begin_restore_saved_key();
    st.settle_screens();
    accepted
}

fn probe(st: &mut State, found: bool) {
    st.apply_saved_key_probe(found);
    st.settle_screens();
}

/// The four create doors, with where each lands once it runs.
fn doors() -> Vec<(&'static str, Action, Route)> {
    vec![
        ("door-create", O::DoorCreate(24).into(), Route::EntropySource),
        ("door-create-device", O::DoorCreateDevice(24).into(), Route::BackupWords),
        ("door-create-dice", O::DoorCreateDice(24).into(), Route::Dice),
        ("door-create-with-salt", O::DoorCreateWithSalt(24).into(), Route::BackupWords),
    ]
}

struct Mark {
    view: crate::Views,
    answers: u64,
    busy: WelcomeBusy,
    held: Vec<HeldCreate>,
    has_phrase: bool,
}

fn mark(st: &State) -> Mark {
    Mark {
        view: st.view.clone(),
        answers: st.welcome_answers,
        busy: st.welcome_busy,
        held: st.held_create.clone(),
        has_phrase: st.pending_mnemonic.is_some(),
    }
}

/// A refused action: nothing changed at all.
fn assert_unchanged(st: &State, m: &Mark, what: &str) {
    assert_eq!(st.welcome_answers, m.answers, "{what}: refused, so not answered");
    assert_eq!(st.welcome_busy, m.busy, "{what}: busy state untouched");
    assert_eq!(st.held_create, m.held, "{what}: hold untouched");
    assert_eq!(st.pending_mnemonic.is_some(), m.has_phrase, "{what}: no phrase staged or dropped");
    assert_eq!(st.view, m.view, "{what}: view (status, route, busy) untouched");
}

fn assert_idle(st: &State, what: &str) {
    assert_eq!(st.welcome_busy, WelcomeBusy::Idle, "{what}");
    assert!(!st.view.onboarding.welcome_busy, "{what}: published not busy");
    assert!(st.held_create.is_empty(), "{what}: nothing held");
}

// ---- the states -------------------------------------------------------------

/// Welcome, nothing in flight, no boot check pending.
fn idle() -> State {
    let st = stub();
    assert_idle(&st, "idle");
    st
}

/// A saved wallet was found and "Continue with saved key" was accepted: its
/// keychain read is in flight.
fn busy_restore() -> State {
    let mut st = stub();
    st.view.onboarding.saved_key_present = true;
    st.settle_screens();
    assert!(restore(&mut st), "the first restore is accepted");
    assert_eq!(st.welcome_busy, WelcomeBusy::Restore);
    assert!(st.view.onboarding.welcome_busy, "published busy");
    st
}

/// The boot check of the saved wallet has not answered (no wallet known).
fn boot_pending() -> State {
    let mut st = stub();
    st.begin_boot_saved_key_check();
    st.settle_screens();
    assert!(st.view.onboarding.create_guard_pending);
    assert_idle(&st, "boot pending");
    st
}

/// A create tapped while the boot check was pending, held by the shell.
fn held() -> State {
    let mut st = boot_pending();
    run(&mut st, O::DoorCreateDevice(24));
    assert_eq!(st.welcome_busy, WelcomeBusy::Held);
    assert_eq!(st.held_create, vec![HeldCreate::Device(24)]);
    assert!(st.view.onboarding.welcome_busy, "published busy");
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    st
}

/// Off Welcome by the real action: a create ran and opened the words.
fn off_welcome() -> State {
    let mut st = idle();
    run(&mut st, O::DoorCreateDevice(24));
    assert_eq!(st.view.ui.screen, Route::BackupWords);
    assert_idle(&st, "off welcome");
    st
}

/// busy(create): exists only while a synchronous Welcome action runs, so `f`
/// runs inside one (an outer create action whose handler is `f`). The outer
/// action is answered once, by itself.
fn in_busy_create(st: &mut State, f: impl FnOnce(&mut State)) {
    let before = st.welcome_answers;
    st.welcome_create("outer", |s| {
        assert_eq!(s.welcome_busy, WelcomeBusy::Running);
        s.settle_screens();
        assert!(s.view.onboarding.welcome_busy);
        f(s)
    });
    st.settle_screens();
    assert_eq!(st.welcome_answers, before + 1, "only the outer action was answered");
    assert_idle(st, "the outer action ended");
}

// ---- row: a create door ---------------------------------------------------------

#[test]
fn create_door_x_idle() {
    for (name, a, lands) in doors() {
        let mut st = idle();
        let before = st.welcome_answers;
        run(&mut st, a);
        assert_eq!(st.view.ui.screen, lands, "{name}: accepted and ran");
        assert_eq!(st.welcome_answers, before + 1, "{name}: answered once");
        assert_idle(&st, name);
    }
}

#[test]
fn create_door_x_busy_create() {
    for (name, a, _) in doors() {
        let mut st = idle();
        in_busy_create(&mut st, |s| {
            let m = mark(s);
            run(s, a);
            assert_unchanged(s, &m, name);
        });
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}");
    }
}

#[test]
fn create_door_x_busy_restore() {
    for (name, a, _) in doors() {
        let mut st = busy_restore();
        st.view.ui.status = STALE.into();
        st.settle_screens();
        let m = mark(&st);
        run(&mut st, a);
        assert_unchanged(&st, &m, name);
        // The restore's own answer still ends busy, once.
        st.finish_restore(Ok(None));
        st.settle_screens();
        assert_eq!(st.welcome_answers, m.answers + 1, "{name}");
        assert_idle(&st, name);
    }
}

#[test]
fn create_door_x_held() {
    for (name, a, _) in doors() {
        let mut st = held();
        let m = mark(&st);
        run(&mut st, a);
        assert_unchanged(&st, &m, name);
        // The first tap is what runs when the check answers.
        probe(&mut st, false);
        assert_eq!(st.view.ui.screen, Route::BackupWords, "{name}: the held DoorCreateDevice ran");
        assert_eq!(st.view.ui.backup_word_list.len(), 24, "{name}");
    }
}

#[test]
fn create_door_x_off_welcome() {
    for (name, a, _) in doors() {
        let mut st = off_welcome();
        let m = mark(&st);
        run(&mut st, a);
        assert_unchanged(&st, &m, name);
    }
}

#[test]
fn create_door_x_boot_pending() {
    for (name, a, _) in doors() {
        let mut st = boot_pending();
        let before = st.welcome_answers;
        run(&mut st, a);
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}: held, not run");
        assert!(st.pending_mnemonic.is_none(), "{name}");
        assert_eq!(st.welcome_busy, WelcomeBusy::Held, "{name}");
        assert!(st.view.onboarding.welcome_busy, "{name}: busy from the tap");
        assert_eq!(st.held_create.len(), 1, "{name}");
        assert_eq!(st.welcome_answers, before, "{name}: answered when released, not at the tap");
    }
}

// ---- row: import ----------------------------------------------------------------

#[test]
fn import_x_idle() {
    let mut st = idle();
    let before = st.welcome_answers;
    run(&mut st, O::DoorImport);
    assert_eq!(st.view.ui.screen, Route::ImportKey);
    assert_eq!(st.welcome_answers, before, "import is not a counted action");
    assert_idle(&st, "import");
}

#[test]
fn import_x_busy_create() {
    let mut st = idle();
    in_busy_create(&mut st, |s| {
        let m = mark(s);
        run(s, O::DoorImport);
        assert_unchanged(s, &m, "import");
    });
}

#[test]
fn import_x_busy_restore() {
    let mut st = busy_restore();
    let m = mark(&st);
    run(&mut st, O::DoorImport);
    assert_unchanged(&st, &m, "import");
}

#[test]
fn import_x_held() {
    let mut st = held();
    let m = mark(&st);
    run(&mut st, O::DoorImport);
    assert_unchanged(&st, &m, "import");
    probe(&mut st, false);
    assert_eq!(st.view.ui.screen, Route::BackupWords, "the hold survived the refused import");
}

#[test]
fn import_x_off_welcome() {
    let mut st = off_welcome();
    let m = mark(&st);
    run(&mut st, O::DoorImport);
    assert_unchanged(&st, &m, "import");
}

#[test]
fn import_x_boot_pending() {
    let mut st = boot_pending();
    let before = st.welcome_answers;
    run(&mut st, O::DoorImport);
    assert_eq!(st.view.ui.screen, Route::ImportKey, "import is never guarded");
    assert_eq!(st.welcome_answers, before);
    assert_idle(&st, "import");
}

// ---- row: RestoreSavedKey -------------------------------------------------------

#[test]
fn restore_x_idle() {
    // Every way the read can end clears busy and answers once, the alert
    // cases (cancelled, an error) included.
    let endings: Vec<(&str, Result<Option<String>, String>)> = vec![
        ("none", Ok(None)),
        ("cancelled", Err("cancelled".into())),
        ("error", Err("boom".into())),
        ("key-lost", Err(keychain::KEY_LOST.to_string())),
        ("ok", Ok(Some(ABANDON.to_string()))),
    ];
    for (name, r) in endings {
        let mut st = stub();
        st.view.onboarding.saved_key_present = true;
        st.view.ui.status = STALE.into();
        st.settle_screens();
        let before = st.welcome_answers;
        assert!(restore(&mut st), "{name}: accepted");
        assert!(st.view.onboarding.welcome_busy, "{name}: busy while the read runs");
        assert_eq!(st.view.ui.status.as_str(), "", "{name}: the status is cleared");
        assert_eq!(st.welcome_answers, before, "{name}: answered by the worker, not yet");
        st.finish_restore(r);
        st.settle_screens();
        assert_eq!(st.welcome_answers, before + 1, "{name}: answered once");
        assert_idle(&st, name);
    }
}

#[test]
fn restore_x_busy_create() {
    let mut st = idle();
    st.view.onboarding.saved_key_present = true;
    st.settle_screens();
    in_busy_create(&mut st, |s| {
        let m = mark(s);
        assert!(!restore(s), "refused");
        assert_unchanged(s, &m, "restore");
    });
}

#[test]
fn restore_x_busy_restore() {
    let mut st = busy_restore();
    st.view.ui.status = STALE.into();
    st.settle_screens();
    let m = mark(&st);
    assert!(!restore(&mut st), "a second tap starts no second keychain read");
    assert_unchanged(&st, &m, "second restore");
    st.finish_restore(Ok(None));
    st.settle_screens();
    assert_eq!(st.welcome_answers, m.answers + 1, "one answer for the one accepted restore");
    assert_idle(&st, "restore");
}

#[test]
fn restore_x_held() {
    let mut st = held();
    let m = mark(&st);
    assert!(!restore(&mut st), "refused");
    assert_unchanged(&st, &m, "restore");
}

#[test]
fn restore_x_off_welcome() {
    let mut st = off_welcome();
    let m = mark(&st);
    assert!(!restore(&mut st), "refused");
    assert_unchanged(&st, &m, "restore");
}

/// Accepted as before this change (the restore door only shows once the
/// check found a wallet; a client that sends it earlier still gets one
/// read). While it runs, a create is refused, not held.
#[test]
fn restore_x_boot_pending() {
    let mut st = boot_pending();
    assert!(restore(&mut st), "accepted");
    assert_eq!(st.welcome_busy, WelcomeBusy::Restore);
    let m = mark(&st);
    run(&mut st, O::DoorCreateDevice(24));
    assert_unchanged(&st, &m, "create while restoring");
}

// ---- row: Back / leave Welcome --------------------------------------------------

#[test]
fn back_x_idle() {
    let mut st = idle();
    let m = mark(&st);
    assert!(!back(&mut st), "Welcome refuses back (the system leaves the app)");
    assert_unchanged(&st, &m, "back");
}

#[test]
fn back_x_busy_create() {
    let mut st = idle();
    in_busy_create(&mut st, |s| {
        let m = mark(s);
        assert!(!back(s));
        assert_unchanged(s, &m, "back");
    });
}

#[test]
fn back_x_busy_restore() {
    let mut st = busy_restore();
    let m = mark(&st);
    assert!(!back(&mut st));
    assert_unchanged(&st, &m, "back while the read runs");
    st.finish_restore(Err("cancelled".into()));
    st.settle_screens();
    assert_idle(&st, "the answer still ends it");
}

/// Back on Welcome while a create is held: the user is leaving, so the hold
/// is dropped (answered once, busy ends) and never fires when the check
/// answers.
#[test]
fn back_x_held() {
    let mut st = held();
    let before = st.welcome_answers;
    assert!(!back(&mut st), "still Welcome's own back");
    assert_eq!(st.welcome_answers, before + 1, "the held create is answered by the drop");
    assert_idle(&st, "back dropped the hold");
    probe(&mut st, false);
    assert_eq!(st.view.ui.screen, Route::Onboarding, "the dropped create never fires");
    assert!(st.pending_mnemonic.is_none());
    assert_eq!(st.welcome_answers, before + 1);
}

/// The defect of the client-side busy: Back from the recovery words left
/// Welcome greyed out. The shell is not busy on the way back, and the next
/// create is accepted.
#[test]
fn back_x_off_welcome() {
    let mut st = off_welcome();
    assert!(back(&mut st));
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_idle(&st, "back to Welcome");
    let before = st.welcome_answers;
    run(&mut st, O::DoorCreateDevice(12));
    assert_eq!(st.view.ui.screen, Route::BackupWords, "a new create is accepted");
    assert_eq!(st.welcome_answers, before + 1);
}

#[test]
fn back_x_boot_pending() {
    let mut st = boot_pending();
    let m = mark(&st);
    assert!(!back(&mut st));
    assert_unchanged(&st, &m, "back");
}

// ---- row: the boot check answers ------------------------------------------------

#[test]
fn boot_answer_x_idle() {
    let mut st = idle();
    let m = mark(&st);
    probe(&mut st, false);
    assert_unchanged(&st, &m, "an answer with nothing held");
}

#[test]
fn boot_answer_x_busy_create() {
    let mut st = boot_pending();
    in_busy_create(&mut st, |s| {
        let answers = s.welcome_answers;
        probe(s, false);
        assert_eq!(s.welcome_busy, WelcomeBusy::Running, "the answer leaves a running action alone");
        assert_eq!(s.welcome_answers, answers);
    });
}

#[test]
fn boot_answer_x_busy_restore() {
    let mut st = boot_pending();
    assert!(restore(&mut st));
    let answers = st.welcome_answers;
    probe(&mut st, true);
    assert_eq!(st.welcome_busy, WelcomeBusy::Restore, "the restore is still in flight");
    assert!(st.view.onboarding.welcome_busy);
    assert_eq!(st.welcome_answers, answers);
    st.finish_restore(Ok(None));
    st.settle_screens();
    assert_eq!(st.welcome_answers, answers + 1);
    assert_idle(&st, "restore answered");
}

/// Every answer releases the hold exactly once, and each held action is
/// answered once: it runs (no wallet), ends at the replace confirmation
/// (a wallet is there; never a silent replace), or is dropped (the unlock
/// opened the saved wallet).
#[test]
fn boot_answer_x_held() {
    // No saved wallet: the held create runs.
    let mut st = held();
    let before = st.welcome_answers;
    probe(&mut st, false);
    assert_eq!(st.view.ui.screen, Route::BackupWords);
    assert_eq!(st.welcome_answers, before + 1);
    assert_idle(&st, "ran");

    // A saved wallet: the confirmation opens for the tapped length.
    let mut st = held();
    let before = st.welcome_answers;
    probe(&mut st, true);
    assert_eq!(st.view.ui.screen, Route::Onboarding, "never a silent replace");
    assert!(st.pending_mnemonic.is_none());
    assert_eq!(st.view.onboarding.pending_create_words, 24, "the confirmation is open");
    assert_eq!(st.welcome_answers, before + 1);
    assert_idle(&st, "confirm");
    // Back closes it and sends no create.
    assert!(back(&mut st));
    assert_eq!(st.view.onboarding.pending_create_words, 0);
    assert!(st.pending_mnemonic.is_none());

    // The auto-unlock opened the saved wallet: dropped.
    let mut st = stub();
    st.auto_unlock = true;
    st.begin_boot_saved_key_check();
    st.settle_screens();
    run(&mut st, O::DoorCreateDevice(24));
    assert_eq!(st.welcome_busy, WelcomeBusy::Held);
    let before = st.welcome_answers;
    st.apply_unlock_result(Ok(Some(ABANDON.to_string())));
    st.settle_screens();
    assert_eq!(st.material_for_test(), Some(ABANDON));
    assert!(st.pending_mnemonic.is_none(), "dropped, not run");
    assert_eq!(st.welcome_answers, before + 1);
    assert_idle(&st, "dropped");

    // A second answer has nothing left to release.
    let mut st = held();
    probe(&mut st, true);
    assert!(back(&mut st));
    let answers = st.welcome_answers;
    probe(&mut st, false);
    assert_eq!(st.view.ui.screen, Route::Onboarding, "nothing replays twice");
    assert!(st.pending_mnemonic.is_none(), "nothing replays twice");
    assert_eq!(st.welcome_answers, answers);
    assert_idle(&st, "second answer");
}

/// The first-run Terms gate is up while the check is pending: a create sent
/// by a client that has not seen the snapshot is refused (not held), so
/// nothing replays after the terms are accepted.
#[test]
fn boot_answer_x_off_welcome() {
    let mut st = stub();
    st.view.ui.screen = Route::Terms; // startup's first-run state, as `boot` sets it
    st.view.ui.terms_accept_mode = true;
    st.begin_boot_saved_key_check();
    st.settle_screens();
    let m = mark(&st);
    run(&mut st, O::DoorCreateDevice(24));
    assert_unchanged(&st, &m, "a create on Terms");
    st.dispatch_terms(crate::TermsAction::AcceptTerms);
    st.settle_screens();
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    probe(&mut st, false);
    assert_eq!(st.view.ui.screen, Route::Onboarding, "nothing replayed");
    assert!(st.pending_mnemonic.is_none());
    assert_idle(&st, "terms");
}

#[test]
fn boot_answer_x_boot_pending() {
    let mut st = boot_pending();
    let answers = st.welcome_answers;
    probe(&mut st, false);
    assert!(!st.view.onboarding.create_guard_pending, "the check ended");
    assert_eq!(st.welcome_answers, answers);
    assert_idle(&st, "no hold");
}

// ---- extra row: the entropy-source pick -------------------------------------------

#[test]
fn pick_x_idle() {
    let mut st = idle();
    let before = st.welcome_answers;
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_eq!(st.view.ui.screen, Route::BackupWords);
    assert_eq!(st.welcome_answers, before + 1);
    assert_idle(&st, "pick");
}

/// iOS "Roll dice" sends `DoorCreate` then the pick together: the pick joins
/// the held door, and each is answered once when the hold runs.
#[test]
fn pick_x_held() {
    let mut st = boot_pending();
    let before = st.welcome_answers;
    run(&mut st, O::DoorCreate(24));
    run(&mut st, EntropySourceAction::PickEntropySource("dice".into()));
    assert_eq!(st.held_create, vec![HeldCreate::Door(24), HeldCreate::Pick("dice".into())]);
    assert_eq!(st.welcome_answers, before);
    // A pick after a held DEVICE door (or a second pick) is refused.
    let m = mark(&st);
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_unchanged(&st, &m, "a second pick");
    probe(&mut st, false);
    assert_eq!(st.view.ui.screen, Route::Dice, "the door, then the pick");
    assert_eq!(st.welcome_answers, before + 2, "one answer per held action");
    assert_idle(&st, "released");

    let mut st = held();
    let m = mark(&st);
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_unchanged(&st, &m, "a pick after a held device door");
}

#[test]
fn pick_x_busy_create() {
    let mut st = idle();
    in_busy_create(&mut st, |s| {
        let m = mark(s);
        run(s, EntropySourceAction::PickEntropySource("device".into()));
        assert_unchanged(s, &m, "pick");
    });
}

#[test]
fn pick_x_busy_restore() {
    let mut st = busy_restore();
    let m = mark(&st);
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_unchanged(&st, &m, "pick");
}

#[test]
fn pick_x_off_welcome() {
    let mut st = off_welcome();
    let m = mark(&st);
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_unchanged(&st, &m, "pick on the words screen");
}

/// A lone pick while the check is pending is not a door: the guard refuses
/// it as before (answered, not held, not busy).
#[test]
fn pick_x_boot_pending() {
    let mut st = boot_pending();
    let before = st.welcome_answers;
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_eq!(st.welcome_answers, before + 1);
    assert_idle(&st, "lone pick");
}

// ---- panics, a new shell, the driver arm -------------------------------------------

/// `answer_welcome` is the panic-safe exit: a create handler that panics
/// still ends busy (and is answered once); so does a restore whose
/// activation panics.
#[test]
fn a_panicking_welcome_action_still_ends_busy() {
    use crate::app::PANIC_NEXT_WELCOME_HANDLER;
    let mut st = idle();
    let before = st.welcome_answers;
    PANIC_NEXT_WELCOME_HANDLER.with(|p| p.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.dispatch_for_test(O::DoorCreateDevice(24).into())));
    assert!(r.is_err());
    st.settle_screens();
    assert_eq!(st.welcome_answers, before + 1);
    assert_idle(&st, "create panic");

    let mut st = busy_restore();
    let before = st.welcome_answers;
    PANIC_NEXT_WELCOME_HANDLER.with(|p| p.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.finish_restore(Ok(Some(ABANDON.to_string())))));
    assert!(r.is_err());
    st.settle_screens();
    assert_eq!(st.welcome_answers, before + 1);
    assert_idle(&st, "restore panic");

    // A held create whose replay panics: answered, busy ends.
    let mut st = held();
    let before = st.welcome_answers;
    PANIC_NEXT_WELCOME_HANDLER.with(|p| p.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.apply_saved_key_probe(false)));
    assert!(r.is_err());
    st.settle_screens();
    assert_eq!(st.welcome_answers, before + 1);
    assert_idle(&st, "held replay panic");

    // The boot unlock's outcome panics (an activation that panics on
    // `Ok(Some)`, or any branch before it sets the saved-wallet flags): the
    // flags cannot be trusted, so a saved wallet counts as present (fail
    // closed) and the held create is DROPPED, never run and never turned
    // into a confirmation; it is answered, busy ends, and the panic carries
    // on.
    let mut st = stub();
    st.auto_unlock = true;
    st.begin_boot_saved_key_check();
    st.settle_screens();
    run(&mut st, O::DoorCreateDevice(24));
    assert_eq!(st.welcome_busy, WelcomeBusy::Held);
    let before = st.welcome_answers;
    crate::app::PANIC_NEXT_UNLOCK_OUTCOME.with(|p| p.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.apply_unlock_result(Ok(Some(ABANDON.to_string())))));
    assert!(r.is_err(), "the panic is passed on");
    assert!(!crate::app::PANIC_NEXT_UNLOCK_OUTCOME.with(|p| p.get()), "the seam fired");
    st.settle_screens();
    assert!(!st.boot_check_pending);
    assert_eq!(st.view.ui.screen, Route::Onboarding, "the held create did not run");
    assert!(st.pending_mnemonic.is_none(), "no phrase was generated");
    assert_eq!(st.view.onboarding.pending_create_words, 0, "no confirmation was opened");
    assert_eq!(st.welcome_answers, before + 1, "the held create was answered, once");
    assert_idle(&st, "unlock outcome panic");
    assert!(!st.has_material(), "the activation never ran");
    // Fail closed, like a boot check that panics: the flags the branch never
    // set count as "a saved wallet is there", so the guard stays shut and a
    // fresh create asks first, exactly as with any saved wallet and no
    // acknowledgement (refused by the guard: answered, nothing runs).
    assert!(st.saved_key_present && st.view.onboarding.saved_key_present);
    assert!(st.create_replaces_saved(), "the guard is shut after the panic");
    assert!(st.view.onboarding.create_replaces_saved, "published: the client asks");
    let before = st.welcome_answers;
    run(&mut st, O::DoorCreateDevice(12));
    assert_eq!(st.view.ui.screen, Route::Onboarding, "never a silent replace");
    assert!(st.pending_mnemonic.is_none(), "no phrase without the acknowledgement");
    assert_eq!(st.welcome_answers, before + 1, "the guard refused it and answered");
    assert_idle(&st, "guard refusal");
    // With the acknowledgement Welcome works without a relaunch.
    run(&mut st, O::CreateAcknowledgeReplace);
    run(&mut st, O::DoorCreateDevice(12));
    assert_eq!(st.view.ui.screen, Route::BackupWords, "acknowledged, the fresh tap ran");
    assert_eq!(st.view.ui.backup_word_list.len(), 12);
}

/// A held `DoorCreateWithSalt` that does not run takes the typed salt with
/// it: dropped (Back on Welcome) or turned into the replace confirmation.
#[test]
fn a_held_salted_create_that_does_not_run_clears_the_salt() {
    let held_salt = || {
        let mut st = boot_pending();
        run(&mut st, O::DoorCreateWithSalt(24));
        assert_eq!(st.held_create, vec![HeldCreate::Salt(24)]);
        assert!(!st.view.backup_words.entropy_salt.as_str().is_empty(), "the salt waits with the hold");
        st
    };
    let mut st = held_salt();
    assert!(!back(&mut st));
    assert_idle(&st, "dropped");
    assert!(st.view.backup_words.entropy_salt.as_str().is_empty(), "dropped: the salt is cleared");

    let mut st = held_salt();
    probe(&mut st, true);
    assert_eq!(st.view.onboarding.pending_create_words, 24, "the confirmation is open");
    assert!(st.view.backup_words.entropy_salt.as_str().is_empty(), "confirmation: the salt is cleared");

    // Negative control: released with no saved wallet, it runs with the salt.
    let mut st = held_salt();
    probe(&mut st, false);
    assert_eq!(st.view.ui.screen, Route::BackupWords, "the salted create ran");
    assert!(!st.view.backup_words.entropy_salt.as_str().is_empty(), "kept while in the create flow");
}

#[test]
fn a_new_shell_is_not_busy() {
    let st = State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    assert_eq!(st.welcome_busy, WelcomeBusy::Idle);
    assert!(!st.view.onboarding.welcome_busy);
    assert!(st.held_create.is_empty());
}

/// The driver's `RestoreSavedKey` arm asks `begin_restore_saved_key` first
/// and returns before it starts the keychain worker when refused. A source
/// check: the arm needs a running driver (`tests/restore_busy_refused.rs`
/// drives that).
#[test]
fn the_restore_arm_starts_no_read_when_refused() {
    let src = include_str!("driver.rs");
    let arm = src.find("Action::Onboarding(OnboardingAction::RestoreSavedKey) => {").expect("the restore arm");
    let rest = &src[arm..];
    let worker = rest.find("off_thread_answered(").expect("the restore worker");
    let gate = rest[..worker].find("if !self.begin_restore_saved_key() {").expect("the gate comes before the worker");
    assert!(rest[gate..worker].contains("return;"), "a refused restore returns before the worker");
    assert!(!rest[..worker].contains("on_restore_saved_key_start"), "the status is cleared only once accepted");
}
