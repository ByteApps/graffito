//! Welcome busy (2026-12-20): the shell owns Welcome's busy state
//! (`OnboardingView::welcome_busy`) and refuses competing Welcome actions
//! while it is set, so clients grey out Welcome from that flag alone.
//!
//! One test per cell of the transition table in
//! `docs/plans/native-ui-contracts.md`, "Welcome busy". Each test is named
//! `<action>_x_<state>`: actions `create_door`, `import`, `restore`, `back`,
//! `boot_answer` (plus the extra row `pick`); states `idle`, `busy_create`,
//! `busy_restore`, `off_welcome`, `boot_pending`.
//!
//! "Refused" means a no-op: the view, `welcome_answers` and the busy state
//! are exactly as before, and for the restore no keychain read starts
//! (`begin_restore_saved_key` returns false, and the driver arm starts its
//! worker only on true: the source check at the end, and
//! `graffito-shell/tests/restore_busy_refused.rs` through a real driver).
//! The one different refusal is a create while the boot check is pending:
//! refused as before this change, with a status, and answered. Nothing is
//! ever held. Every navigation and exit is driven through the real action
//! (`dispatch_onboarding`, `nav_back`, the boot answers), never by setting
//! the route, except the forced busy(create) state, which exists only while
//! a synchronous Welcome action runs and is entered from inside one.

use super::*;
use crate::{Action, EntropySourceAction, OnboardingAction as O, TestHost};
use app_core::notes_core::Network;
use std::collections::HashMap;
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
    let from = st.view.ui.screen;
    run(st, crate::UiAction::NavBack);
    st.view.ui.screen != from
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
    has_phrase: bool,
}

fn mark(st: &State) -> Mark {
    Mark {
        view: st.view.clone(),
        answers: st.welcome_answers,
        busy: st.welcome_busy,
        has_phrase: st.keys.pending_mnemonic.is_some(),
    }
}

/// A refused action: nothing changed at all.
fn assert_unchanged(st: &State, m: &Mark, what: &str) {
    assert_eq!(st.welcome_answers, m.answers, "{what}: refused, so not answered");
    assert_eq!(st.welcome_busy, m.busy, "{what}: busy state untouched");
    assert_eq!(st.keys.pending_mnemonic.is_some(), m.has_phrase, "{what}: no phrase staged or dropped");
    assert_eq!(st.view, m.view, "{what}: view (status, route, busy) untouched");
}

/// A refusal a client may meet while it still shows Welcome enabled (it does
/// not read `welcome_busy` yet): nothing runs, but the tap is answered once
/// and `status` says why; everything else is as before.
fn assert_refused_answered(st: &State, m: &Mark, status: &str, what: &str) {
    assert_eq!(st.welcome_answers, m.answers + 1, "{what}: refused and answered once");
    assert_eq!(st.welcome_busy, m.busy, "{what}: busy state untouched");
    assert_eq!(st.keys.pending_mnemonic.is_some(), m.has_phrase, "{what}: no phrase staged or dropped");
    assert_eq!(st.view.ui.status.as_str(), status, "{what}: the status says why");
    let mut seen = st.view.clone();
    seen.ui.status = m.view.ui.status.clone();
    assert_eq!(seen, m.view, "{what}: nothing but the status changed");
}

fn assert_idle(st: &State, what: &str) {
    assert_eq!(st.welcome_busy, WelcomeBusy::Idle, "{what}");
    assert!(!st.view.onboarding.welcome_busy, "{what}: published not busy");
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
    assert_eq!(st.welcome_busy, WelcomeBusy::Idle, "no action in flight");
    assert!(st.view.onboarding.welcome_busy, "published busy while the check is pending");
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
    let mut inner = 0;
    st.welcome_create("outer", |s| {
        assert_eq!(s.welcome_busy, WelcomeBusy::Running);
        s.settle_screens();
        assert!(s.view.onboarding.welcome_busy);
        let at = s.welcome_answers;
        f(s);
        inner = s.welcome_answers - at;
    });
    st.settle_screens();
    assert_eq!(st.welcome_answers, before + inner + 1, "the outer action was answered once, after the inner ones");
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
            assert_refused_answered(s, &m, crate::copy::WELCOME_BUSY_STATUS, name);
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
        assert_refused_answered(&st, &m, crate::copy::WELCOME_BUSY_STATUS, name);
        // The restore's own answer still ends busy, once.
        st.finish_restore(Ok(None));
        st.settle_screens();
        assert_eq!(st.welcome_answers, m.answers + 2, "{name}: the refusal, then the restore");
        assert_idle(&st, name);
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

/// A create that slipped past the greyed-out Welcome (a tap before the first
/// snapshot) while the boot check is pending: refused as before, never held,
/// with a status saying why, and answered so no client waits on it. The
/// same tap sent again after the check answers runs.
#[test]
fn create_door_x_boot_pending() {
    for (name, a, lands) in doors() {
        let mut st = boot_pending();
        let before = st.welcome_answers;
        run(&mut st, a.clone());
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}: refused, not run");
        assert!(st.keys.pending_mnemonic.is_none(), "{name}");
        assert_eq!(st.view.ui.status.as_str(), crate::copy::BOOT_CHECK_PENDING_STATUS, "{name}: says why");
        assert_eq!(st.view.onboarding.pending_create_words, 0, "{name}: the shell opens no confirmation");
        assert_eq!(st.welcome_answers, before + 1, "{name}: answered");
        assert_eq!(st.welcome_busy, WelcomeBusy::Idle, "{name}: nothing in flight, nothing held");
        assert!(st.view.onboarding.welcome_busy, "{name}: still busy until the check answers");
        probe(&mut st, false);
        assert_idle(&st, name);
        assert_eq!(st.view.ui.screen, Route::Onboarding, "{name}: nothing replays when the check answers");
        run(&mut st, a);
        assert_eq!(st.view.ui.screen, lands, "{name}: sent again, it runs");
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
        assert_refused_answered(s, &m, crate::copy::WELCOME_BUSY_STATUS, "import");
    });
}

#[test]
fn import_x_busy_restore() {
    let mut st = busy_restore();
    let m = mark(&st);
    run(&mut st, O::DoorImport);
    assert_refused_answered(&st, &m, crate::copy::WELCOME_BUSY_STATUS, "import");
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
    // Refused like a create or a restore (the published busy covers the
    // check, and an import would race the boot unlock), answered with the
    // status; the import opens once the check has answered.
    let mut st = boot_pending();
    let m = mark(&st);
    run(&mut st, O::DoorImport);
    assert_refused_answered(&st, &m, crate::copy::BOOT_CHECK_PENDING_STATUS, "import while checking");
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    probe(&mut st, false);
    assert_eq!(st.view.ui.status.as_str(), "", "the check answered");
    run(&mut st, O::DoorImport);
    assert_eq!(st.view.ui.screen, Route::ImportKey, "accepted once the check answered");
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
        assert_refused_answered(s, &m, crate::copy::WELCOME_BUSY_STATUS, "restore");
    });
}

#[test]
fn restore_x_busy_restore() {
    let mut st = busy_restore();
    st.view.ui.status = STALE.into();
    st.settle_screens();
    let m = mark(&st);
    assert!(!restore(&mut st), "a second tap starts no second keychain read");
    assert_refused_answered(&st, &m, crate::copy::WELCOME_BUSY_STATUS, "second restore");
    st.finish_restore(Ok(None));
    st.settle_screens();
    assert_eq!(st.welcome_answers, m.answers + 2, "the refused tap, then the one accepted restore");
    assert_idle(&st, "restore");
}

#[test]
fn restore_x_off_welcome() {
    let mut st = off_welcome();
    let m = mark(&st);
    assert!(!restore(&mut st), "refused");
    assert_unchanged(&st, &m, "restore");
}

/// The door shows only once the check found a wallet; sent earlier, it is
/// refused (the check may be the auto-unlock's own read: no second read).
#[test]
fn restore_x_boot_pending() {
    let mut st = boot_pending();
    let m = mark(&st);
    assert!(!restore(&mut st), "refused while the check is pending");
    assert_refused_answered(&st, &m, crate::copy::BOOT_CHECK_PENDING_STATUS, "restore");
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
    assert_unchanged(&st, &m, "an answer with nothing pending");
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

/// A restore cannot start while the check is pending, so an answer during a
/// restore is a late one: it does not end the restore's busy state.
#[test]
fn boot_answer_x_busy_restore() {
    let mut st = busy_restore();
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

/// The first-run Terms gate is up while the check is pending: a create sent
/// by a client that has not seen the snapshot is refused by the route (no
/// answer, no status), and nothing replays after the terms are accepted.
#[test]
fn boot_answer_x_off_welcome() {
    let mut st = stub();
    // Startup's first-run gate, the same call the driver's `startup` makes.
    st.terms_accepted = false;
    st.enter_first_run_terms();
    assert_eq!(st.view.ui.screen, Route::Terms);
    st.begin_boot_saved_key_check();
    st.settle_screens();
    let m = mark(&st);
    run(&mut st, O::DoorCreateDevice(24));
    assert_unchanged(&st, &m, "a create on Terms");
    run(&mut st, crate::TermsAction::AcceptTerms);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert!(st.view.onboarding.welcome_busy, "still checking");
    probe(&mut st, false);
    assert_eq!(st.view.ui.screen, Route::Onboarding, "nothing replayed");
    assert!(st.keys.pending_mnemonic.is_none());
    assert_idle(&st, "terms");
}

#[test]
fn boot_answer_x_boot_pending() {
    for found in [false, true] {
        let mut st = boot_pending();
        let answers = st.welcome_answers;
        probe(&mut st, found);
        assert!(!st.view.onboarding.create_guard_pending, "found={found}: the check ended");
        assert_eq!(st.welcome_answers, answers, "found={found}");
        assert_eq!(st.view.onboarding.pending_create_words, 0, "found={found}: the shell opens no confirmation");
        assert_idle(&st, "the answer ends busy");
    }
}

// ---- extra row: the entropy-source pick -------------------------------------------

/// A pick arriving on Welcome (iOS "Roll dice" sends `DoorCreate` and the
/// pick together; the pick lands on Welcome only when the door was refused,
/// and the door was answered) is a silent no-op: one user action, one answer.
#[test]
fn pick_x_idle() {
    let mut st = idle();
    st.view.ui.status = STALE.into();
    st.settle_screens();
    let m = mark(&st);
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_unchanged(&st, &m, "pick on Welcome");
    assert_idle(&st, "pick on Welcome");
}

/// The pick is accepted on its own screen only.
#[test]
fn pick_on_the_entropy_source_screen_runs() {
    let mut st = idle();
    run(&mut st, O::DoorCreate(24));
    assert_eq!(st.view.ui.screen, Route::EntropySource);
    let before = st.welcome_answers;
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_eq!(st.view.ui.screen, Route::BackupWords);
    assert_eq!(st.welcome_answers, before + 1);
    assert_idle(&st, "pick");
}

#[test]
fn pick_x_busy_create() {
    // On Welcome (the door before it was refused and answered): silent.
    let mut st = idle();
    in_busy_create(&mut st, |s| {
        let m = mark(s);
        run(s, EntropySourceAction::PickEntropySource("device".into()));
        assert_unchanged(s, &m, "pick on Welcome while busy");
    });
    // On its own screen (the outer action opened it): refused, answered,
    // with the busy status.
    let mut st = idle();
    let before = st.welcome_answers;
    st.welcome_create("door", |s| {
        s.on_door_create(24);
        assert_eq!(s.view.ui.screen, Route::EntropySource);
        s.settle_screens();
        let m = mark(s);
        run(s, EntropySourceAction::PickEntropySource("device".into()));
        assert_refused_answered(s, &m, crate::copy::WELCOME_BUSY_STATUS, "pick on its screen while busy");
    });
    st.settle_screens();
    assert_eq!(st.welcome_answers, before + 2, "the refused pick, then the door");
    assert_eq!(st.view.ui.screen, Route::EntropySource, "the refused pick ran nothing");
    assert_idle(&st, "the door ended");
}

#[test]
fn pick_x_busy_restore() {
    // A restore runs on Welcome, so a pick then is off its screen: silent.
    let mut st = busy_restore();
    let m = mark(&st);
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_unchanged(&st, &m, "pick on Welcome while a restore reads");
}

#[test]
fn pick_x_off_welcome() {
    let mut st = off_welcome();
    let m = mark(&st);
    run(&mut st, EntropySourceAction::PickEntropySource("device".into()));
    assert_unchanged(&st, &m, "pick on the words screen");
}

/// iOS "Roll dice" sends `DoorCreate` then the pick together: while the
/// check is pending the door is refused with the status and answered, and
/// the pick (still on Welcome) is a silent no-op: one action, one answer.
/// The pick never turns into a create of its own later, and the status goes
/// once the check answers.
#[test]
fn pick_x_boot_pending() {
    let mut st = boot_pending();
    let before = st.welcome_answers;
    run(&mut st, O::DoorCreate(24));
    run(&mut st, EntropySourceAction::PickEntropySource("dice".into()));
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_eq!(st.view.ui.status.as_str(), crate::copy::BOOT_CHECK_PENDING_STATUS);
    assert_eq!(st.welcome_answers, before + 1, "one answer for the one user action");
    probe(&mut st, false);
    assert_eq!(st.view.ui.screen, Route::Onboarding, "nothing replays");
    assert_eq!(st.view.ui.status.as_str(), "", "the check answered: no stale \"still checking\"");
    assert_idle(&st, "refused picks");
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

    // The boot unlock's outcome panics (an activation that panics on
    // `Ok(Some)`, or a branch whose `println!` panics before it sets the
    // saved-wallet flags). Busy still ends (the check has answered), and the
    // shell fails closed through the State-only guard flag: the view's
    // "Continue with saved key" door does NOT appear, but a create asks for
    // the acknowledgement as with any saved wallet.
    let mut st = stub();
    st.auto_unlock = true;
    st.begin_boot_saved_key_check();
    st.settle_screens();
    assert!(st.view.onboarding.welcome_busy);
    let before = st.welcome_answers;
    crate::app::PANIC_NEXT_UNLOCK_OUTCOME.with(|p| p.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.apply_unlock_result(Ok(Some(ABANDON.to_string())))));
    assert!(r.is_err(), "the panic is passed on");
    assert!(!crate::app::PANIC_NEXT_UNLOCK_OUTCOME.with(|p| p.get()), "the seam fired");
    st.settle_screens();
    assert!(!st.boot_check_pending);
    assert_idle(&st, "unlock outcome panic");
    assert_eq!(st.welcome_answers, before, "nothing was waiting on an answer");
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert!(!st.has_material(), "the activation never ran");
    assert!(!st.view.onboarding.saved_key_present, "no false saved-key door");
    assert!(st.saved_key_present, "the State-only guard flag");
    assert!(st.create_replaces_saved(), "the guard is shut");
    assert!(st.view.onboarding.create_replaces_saved, "published: the client asks first");
    let before = st.welcome_answers;
    run(&mut st, O::DoorCreateDevice(12));
    assert_eq!(st.view.ui.screen, Route::Onboarding, "never a silent replace");
    assert!(st.keys.pending_mnemonic.is_none(), "no phrase without the acknowledgement");
    assert_eq!(st.welcome_answers, before + 1, "the guard refused it and answered");
    run(&mut st, O::CreateAcknowledgeReplace);
    run(&mut st, O::DoorCreateDevice(12));
    assert_eq!(st.view.ui.screen, Route::BackupWords, "acknowledged, the fresh tap ran");
    assert_eq!(st.view.ui.backup_word_list.len(), 12);
}

#[test]
fn a_new_shell_is_not_busy() {
    let st = State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    assert_eq!(st.welcome_busy, WelcomeBusy::Idle);
    assert!(!st.view.onboarding.welcome_busy);
}

/// The driver's `RestoreSavedKey` arm asks `begin_restore_saved_key` first
/// and returns before it starts the keychain worker when refused. A source
/// check: the arm needs a running driver (`tests/restore_busy_refused.rs`
/// drives that).
#[test]
fn the_restore_arm_starts_no_read_when_refused() {
    let src = include_str!("../driver.rs");
    let arm = src.find("Action::Onboarding(OnboardingAction::RestoreSavedKey) => {").expect("the restore arm");
    let rest = &src[arm..];
    let worker = rest.find("boot_keys::unlock_gated(ctx)").expect("the restore worker");
    let gate = rest[..worker].find("if !self.begin_restore_saved_key() {").expect("the gate comes before the worker");
    assert!(rest[gate..worker].contains("return;"), "a refused restore returns before the worker");
    assert!(!rest[..worker].contains("on_restore_saved_key_start"), "the status is cleared only once accepted");
    // The arm's one call is what starts the worker, which makes the read.
    let keys = include_str!("boot_keys.rs");
    let entry = &keys[keys.find("fn unlock_gated(ctx: &Ctx) {").expect("the entry point")..];
    let entry = &entry[..entry.find("\n}\n").expect("its end")];
    let worker = entry.find("off_thread_answered(").expect("the restore worker");
    assert!(entry[worker..].contains("load_secret_gated("), "the gated read runs on the worker");
    assert!(!src.contains("off_thread") && !src.contains("load_secret"), "driver.rs starts no read of its own");
}

// ---- refusal statuses do not outlive what they waited for --------------------

/// Two restore taps: the second is refused with the busy status; the first
/// read then answers key-gone (no status of its own). The busy text goes.
#[test]
fn the_busy_status_goes_when_the_restore_answers() {
    for (name, r) in [
        ("key gone", Ok(None)),
        ("key lost", Err(keychain::KEY_LOST.to_string())),
    ] {
        let mut st = busy_restore();
        assert!(!restore(&mut st), "{name}: the second tap is refused");
        assert_eq!(st.view.ui.status.as_str(), crate::copy::WELCOME_BUSY_STATUS);
        st.finish_restore(r);
        st.settle_screens();
        assert_ne!(st.view.ui.status.as_str(), crate::copy::WELCOME_BUSY_STATUS, "{name}");
        assert_eq!(st.view.ui.status.as_str(), "", "{name}: no status of its own");
        assert_idle(&st, name);
    }
    // A branch with a status of its own still shows it.
    let mut st = busy_restore();
    restore(&mut st);
    st.finish_restore(Err("cancelled".into()));
    assert_eq!(st.view.ui.status.as_str(), "unlock cancelled — tap Restore to try again");
}

/// A create refused while the boot check is pending says "still checking";
/// once the check answers (probe found=false, the unlock's answer on every
/// branch, or a panic in it) that text goes.
#[test]
fn the_boot_check_status_goes_when_the_check_answers() {
    let refused = || {
        let mut st = boot_pending();
        run(&mut st, O::DoorCreateDevice(24));
        assert_eq!(st.view.ui.status.as_str(), crate::copy::BOOT_CHECK_PENDING_STATUS);
        st
    };
    let mut st = refused();
    probe(&mut st, false);
    assert_eq!(st.view.ui.status.as_str(), "", "probe found=false");
    let mut st = refused();
    st.apply_unlock_result(Ok(None));
    st.settle_screens();
    assert_eq!(st.view.ui.status.as_str(), "", "unlock: no wallet");
    let mut st = refused();
    st.apply_unlock_result(Err(keychain::KEY_LOST.to_string()));
    st.settle_screens();
    assert_eq!(st.view.ui.status.as_str(), "", "unlock: key lost");
    assert!(st.view.onboarding.key_lost);
    let mut st = refused();
    crate::app::PANIC_NEXT_UNLOCK_OUTCOME.with(|p| p.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.apply_unlock_result(Err("boom".into()))));
    assert!(r.is_err());
    st.settle_screens();
    assert_eq!(st.view.ui.status.as_str(), "", "unlock: panicked");
    // A branch with a status of its own still shows it.
    let mut st = refused();
    st.apply_unlock_result(Err("cancelled".into()));
    assert_eq!(st.view.ui.status.as_str(), "unlock cancelled — tap Restore to try again");
}

/// A panic while applying `Ok(None)` (the check proved there is no saved
/// wallet) does not shut the guard: a create runs without the
/// acknowledgement. Other outcomes fail closed (see
/// `a_panicking_welcome_action_still_ends_busy`).
#[test]
fn a_panic_on_no_wallet_leaves_the_guard_open() {
    let mut st = stub();
    st.auto_unlock = true;
    st.begin_boot_saved_key_check();
    st.settle_screens();
    crate::app::PANIC_NEXT_UNLOCK_OUTCOME.with(|p| p.set(true));
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.apply_unlock_result(Ok(None))));
    assert!(r.is_err(), "the panic is passed on");
    assert!(!crate::app::PANIC_NEXT_UNLOCK_OUTCOME.with(|p| p.get()), "the seam fired");
    st.settle_screens();
    assert_idle(&st, "no-wallet panic");
    assert!(!st.saved_key_present, "nothing to fail closed on");
    assert!(!st.create_replaces_saved(), "the guard is open");
    assert!(!st.view.onboarding.create_replaces_saved);
    run(&mut st, O::DoorCreateDevice(12));
    assert_eq!(st.view.ui.screen, Route::BackupWords, "created without an acknowledgement");
}

/// A create refuses a nested Welcome action (the busy status is shown while
/// it runs); once the create is answered the busy text goes, for every
/// answered action and not only the restore. A status the handler set of
/// its own stays.
#[test]
fn the_busy_status_goes_when_a_create_answers() {
    let mut st = idle();
    in_busy_create(&mut st, |s| {
        run(s, O::DoorImport);
        assert_eq!(s.view.ui.status.as_str(), crate::copy::WELCOME_BUSY_STATUS, "refused while busy");
    });
    assert_eq!(st.view.ui.status.as_str(), "", "the create answered: no stale \"still working\"");
    let mut st = idle();
    in_busy_create(&mut st, |s| {
        run(s, O::DoorImport);
        s.view.ui.status = STALE.into();
    });
    assert_eq!(st.view.ui.status.as_str(), STALE, "the handler's own status stays");
}
