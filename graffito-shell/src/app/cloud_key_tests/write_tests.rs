//! The writes, the clears and the choices, against the platform's own Block Store
//! code over a store in memory, through the driver's own dispatch.

use super::super::cloud_key::write::{next_job, unbound, Job as Due, Look};
use super::block_store::CallError;
use super::block_store_mem::{MemCall, StoreMode};
use super::*;
use Availability::*;

const NO_ANSWER: CallError = CallError::TimedOut;

fn on(text: &str) -> BackupFields {
    BackupFields { key_backup_id: Some(id(text)), key_cloud_backup: Some(true), key_backup_written_here: Some(id(text)), ..Default::default() }
}

fn record(text: &str) -> Vec<u8> {
    keychain::key_record(text).unwrap().1.to_vec()
}

/// What is in Block Store: the bytes and the cloud flag.
fn holds(mem: &MemBlockStore, text: &str) -> bool {
    mem.entry() == Some((record(text), true))
}

fn is_cleared(mem: &MemBlockStore) -> bool {
    mem.entry() == Some((keychain::tombstone().to_vec(), false))
}

fn stores(mem: &MemBlockStore) -> Vec<MemCall> {
    mem.take_calls().into_iter().filter(|c| matches!(c, MemCall::Store { .. })).collect()
}

const WRITE: MemCall = MemCall::Store { cloud: true, tombstone: false };
const CLEAR: MemCall = MemCall::Store { cloud: false, tombstone: true };

impl Phone {
    /// A phone with a real Block Store, not asked yet.
    fn real(local: Option<&str>, fields: BackupFields) -> (Phone, MemBlockStore) {
        let mem = MemBlockStore::new();
        let p = Phone::new(Kind::BlockStore, local, fields);
        p.backup.at().mem = Some(mem.clone());
        (p, mem)
    }

    /// Settings, with the wallet of `text` opened from the key store.
    fn open(text: &str, fields: BackupFields, prepare: impl FnOnce(&MemBlockStore)) -> (Phone, MemBlockStore) {
        let (mut p, mem) = Phone::real(Some(text), fields);
        prepare(&mem);
        p.st.apply_unlock_result(Ok(Some(text.to_string().into())));
        p.st.view.ui.screen = Route::Settings;
        p.probe();
        (p, mem)
    }

    /// The app is back on the screen.
    fn resume(&mut self) {
        self.tap(UiAction::RefreshCloudBackup);
        self.work();
    }

    fn switch(&mut self, on: bool) {
        self.tap(UiAction::SetIcloudBackup(on));
        self.work();
    }

    fn note(&self) -> &str {
        &self.st.view.ui.cloud_backup_note
    }

    /// Both taps, up to the look at the saved key.
    fn confirm_erase(&mut self) {
        self.tap(UiAction::OpenResetConfirm);
        assert!(self.st.view.ui.show_reset_confirm);
        self.tap(ModalsAction::ResetIdentity);
    }

    fn erase(&mut self) {
        self.confirm_erase();
        assert!(self.st.ident.is_some(), "nothing goes before the look");
        let job = self.ask_next();
        assert_eq!(self.calls().last(), Some(&"opens"));
        self.apply(job);
    }

    /// What the check says from now on, and the app has asked.
    fn check_says(&mut self, mem: &MemBlockStore, availability: Availability) {
        mem.set_screen_lock(Ok(availability != NoScreenLock));
        mem.set_end_to_end(if availability == Unknown { Err(NO_ANSWER) } else { Ok(availability == Available) });
        self.resume();
        assert_eq!(self.backup.stamp().availability, availability);
    }
}

// ---- the policy ----

/// Every row of the plan's table: at most one store, and which.
#[test]
fn one_look_gives_at_most_one_store() {
    let (x, y) = (id(X), id(Y));
    let (live_x, live_y) = (Entry::Live(x), Entry::Live(y));
    let base = BackupFields { key_backup_id: Some(x), ..Default::default() };
    let on = on(X);
    let fresh_on = BackupFields { key_backup_written_here: None, ..on.clone() };
    let off = BackupFields { key_cloud_backup: Some(false), ..base.clone() };
    let asked = BackupFields { key_backup_ask: Some(x), ..off.clone() };
    let listed = |f: &BackupFields| BackupFields { key_backup_removed: vec![y], ..f.clone() };
    let marked = |f: &BackupFields, m| BackupFields { key_backup_unsettled: Some(m), ..f.clone() };
    let write = Some(Due::Write { id: x, ack: None });
    let clear = |id, why, anyway| Some(Due::Clear { id, why, anyway });
    let due = |f: &BackupFields, availability, state, tweak: &dyn Fn(&mut Look)| {
        let mut look = Look {
            fields: f, stamp: stamp(availability, state), verified: Some(x), shut: false, inherited: false, ack: None, gave_up: false,
        };
        tweak(&mut look);
        next_job(&look)
    };
    let plain = |f: &BackupFields, availability, state| due(f, availability, state, &|_| ());

    // Nothing without an answer, and nothing about an entry nobody has read.
    for f in [&on, &fresh_on, &off, &listed(&off), &marked(&off, Unsettled::Clear(x))] {
        for state in [live_x, live_y, Entry::None, Entry::Unread] {
            assert_eq!(due(f, Unknown, state, &|l| l.inherited = true), None, "{f:?} {state:?}");
            assert_eq!(due(f, NoPlayServices, state, &|l| l.inherited = true), None, "{f:?} {state:?}");
        }
        assert_eq!(plain(f, Available, Entry::Unread), None);
    }
    // On: stored while the check says yes, and only then.
    for state in [Entry::None, Entry::Cleared] {
        assert_eq!(plain(&on, Available, state), write, "{state:?}");
        assert_eq!(plain(&on, NotReady, state), None);
        assert_eq!(plain(&on, NoScreenLock, state), None);
    }
    assert_eq!(plain(&on, Available, live_x), None, "done");
    assert_eq!(plain(&fresh_on, Available, live_x), write, "a restored record is stored again");
    assert_eq!(plain(&on, NotReady, live_x), None, "not ready: the copy stays");
    assert_eq!(plain(&on, NoScreenLock, live_x), clear(x, ClearFor::LockGone, false));
    assert_eq!(due(&on, Available, Entry::None, &|l| l.verified = None), None, "a key nobody opened");
    assert_eq!(due(&on, Available, Entry::None, &|l| l.gave_up = true), None);
    // Another key's record goes only with a yes.
    assert_eq!(plain(&on, Available, live_y), None);
    assert_eq!(due(&on, Available, live_y, &|l| l.ack = Some(y)), Some(Due::Write { id: x, ack: Some(y) }));
    assert_eq!(due(&on, Available, live_y, &|l| l.ack = Some(id("z"))), None);
    assert_eq!(plain(&listed(&on), Available, live_y), write, "one store does both");
    assert_eq!(plain(&listed(&on), NotReady, live_y), clear(y, ClearFor::Removed, false), "asked for by the user");
    // Off, by choice alone.
    for availability in [Available, NotReady, NoScreenLock] {
        assert_eq!(plain(&off, availability, live_x), clear(x, ClearFor::TurnedOff, false));
        assert_eq!(plain(&off, availability, live_y), None);
        assert_eq!(plain(&off, availability, Entry::None), None);
        for nobodys in [&base, &asked] {
            assert_eq!(plain(nobodys, availability, live_x), None, "nobody chose");
        }
    }
    // A key that does not open: its copy may be the only one.
    for f in [&on, &off, &marked(&off, Unsettled::Clear(x))] {
        for availability in ALL {
            assert_eq!(due(f, availability, live_x, &|l| (l.shut, l.inherited) = (true, true)), None);
        }
    }
    // What an earlier process sent may still land: done once more, over nothing too.
    let late = |l: &mut Look| l.inherited = true;
    assert_eq!(due(&marked(&off, Unsettled::Write(x)), Available, Entry::None, &late), clear(x, ClearFor::TurnedOff, true));
    assert_eq!(due(&marked(&on, Unsettled::Clear(x)), Available, live_x, &late), write);
    assert_eq!(due(&marked(&on, Unsettled::Write(x)), NoScreenLock, Entry::None, &late), clear(x, ClearFor::LockGone, true));
    assert_eq!(due(&marked(&listed(&base), Unsettled::Clear(y)), Available, Entry::None, &late), clear(y, ClearFor::Removed, true));
    assert_eq!(plain(&marked(&listed(&base), Unsettled::Clear(y)), Available, Entry::Cleared), None);
}

// ---- turning it on and off ----

/// On, off and on again in Settings: one store each, the record with the cloud flag and
/// the tombstone without. The marker is on disk before the store and gone after it.
#[test]
fn the_switch_stores_and_clears() {
    let (mut p, mem) = Phone::open(X, BackupFields { key_backup_id: Some(id(X)), ..Default::default() }, |_| ());
    assert!(stores(&mem).is_empty());
    assert_eq!(p.note(), copy::GOOGLE_OFF_NEVER);

    p.tap(UiAction::SetIcloudBackup(true));
    let f = p.fields();
    assert_eq!((f.key_cloud_backup, f.key_backup_unsettled), (Some(true), Some(Unsettled::Write(id(X)))), "saved first");
    assert!(stores(&mem).is_empty() && !p.st.view.ui.icloud_backup, "not on before it is there");
    assert_eq!(p.note(), copy::GOOGLE_SAVING);
    p.work();
    assert!(holds(&mem, X));
    assert_eq!(stores(&mem), [WRITE]);
    assert_eq!(p.fields(), on(X));
    assert!(p.st.view.ui.icloud_backup);
    assert_eq!(p.note(), copy::GOOGLE_ON_SETTINGS);
    assert_eq!(p.saved().as_deref(), Some(X));

    p.tap(UiAction::SetIcloudBackup(false));
    assert_eq!(p.fields().key_backup_unsettled, Some(Unsettled::Clear(id(X))));
    assert!(!p.st.view.ui.icloud_backup);
    assert_eq!(p.note(), copy::GOOGLE_REMOVING);
    p.work();
    assert!(is_cleared(&mem));
    assert_eq!(stores(&mem), [CLEAR]);
    assert_eq!(p.note(), copy::GOOGLE_REMOVED);
    let off = BackupFields { key_backup_id: Some(id(X)), key_cloud_backup: Some(false), key_backup_cleared_here: Some(id(X)), ..Default::default() };
    assert_eq!(p.fields(), off);
    p.resume();
    assert!(stores(&mem).is_empty(), "and that is the end of it");

    p.switch(true);
    assert!(holds(&mem, X) && p.fields() == on(X));
}

/// A create and an import are stored by themselves, once, and the calls run on workers.
#[test]
fn a_new_key_is_backed_up() {
    for create in [true, false] {
        let (mut p, mem) = Phone::real(None, BackupFields::default());
        p.probe();
        let text = if create {
            p.create()
        } else {
            p.import(X);
            Zeroizing::new(X.to_string())
        };
        assert_eq!(p.saved().as_deref(), Some(text.as_str()));
        p.work();
        assert!(holds(&mem, &text), "create={create}");
        assert_eq!(stores(&mem), [WRITE]);
        assert_eq!(p.fields(), on(&text));
        let here = std::thread::current().id();
        assert!(p.backup.at().calls.iter().all(|(what, thread)| *what == "dead-key" || *what == "item" || *thread != here));
    }
}

/// The choice cannot be saved: nothing is sent, nothing changes, and a line says so.
#[test]
fn nothing_is_sent_before_the_marker_is_on_disk() {
    for turn_on in [true, false] {
        let fields = if turn_on { BackupFields { key_backup_id: Some(id(X)), ..Default::default() } } else { on(X) };
        let (mut p, mem) = Phone::open(X, fields, |mem| if !turn_on { mem.put(&record(X), true) });
        let config = p.config();
        Phone::no_more_saves(&p.dir);
        p.switch(turn_on);
        p.resume();
        assert!(stores(&mem).is_empty());
        assert_eq!(p.st.view.ui.icloud_backup, !turn_on);
        let line = if turn_on { copy::GOOGLE_TURN_ON_FAILED } else { copy::GOOGLE_CHOICE_NOT_SAVED };
        assert_eq!(p.st.view.ui.toast_text, line);
        p.saves_again(&config);
        p.switch(turn_on);
        assert_eq!(stores(&mem).len(), 1);
    }
    // The key is stored and its binding is not: no store before that is on disk.
    let (mut p, mem) = Phone::real(None, BackupFields::default());
    p.probe();
    let (dir, config) = (p.dir.clone(), p.config());
    at_store(move |when| if when == "stored" { Phone::no_more_saves(&dir) });
    p.import(X);
    p.work();
    assert!(stores(&mem).is_empty());
    AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
    p.saves_again(&config);
    p.resume();
    assert!(holds(&mem, X) && p.fields() == on(X));
}

/// Changed one's mind while the worker waited: it sends nothing for the old choice.
#[test]
fn an_overtaken_job_sends_nothing() {
    let (mut p, mem) = Phone::open(X, BackupFields { key_backup_id: Some(id(X)), ..Default::default() }, |_| ());
    p.tap(UiAction::SetIcloudBackup(true));
    p.tap(UiAction::SetIcloudBackup(false));
    p.work();
    assert_eq!(mem.entry(), None);
    assert!(stores(&mem).is_empty());
    assert_eq!(p.fields().key_cloud_backup, Some(false));
    assert_eq!(p.fields().key_backup_unsettled, None);
}

/// The store fails: no choice is left, never an off, and a line says so.
#[test]
fn a_failed_write_is_no_off() {
    for first in [true, false] {
        let (mut p, mem) = match first {
            true => Phone::real(None, BackupFields::default()),
            false => Phone::open(X, BackupFields { key_backup_id: Some(id(X)), ..Default::default() }, |_| ()),
        };
        mem.next_store(StoreMode::Error { error: CallError::Failed(Some(7)), lands: false });
        if first {
            p.probe();
            p.import(X);
            p.work();
        } else {
            p.switch(true);
        }
        assert_eq!(stores(&mem), [WRITE], "once");
        assert_eq!(p.fields().key_cloud_backup, None, "first={first}");
        assert_eq!(p.st.view.ui.toast_text, copy::GOOGLE_TURN_ON_FAILED);
        p.st.view.ui.screen = Route::Settings;
        p.resume();
        assert!(!p.st.view.ui.icloud_backup && stores(&mem).is_empty());
        p.switch(true);
        assert!(holds(&mem, X) && p.fields() == on(X), "and it can be tried again");
    }
}

/// No store is seen to land: it gives up for this process, and says neither that the
/// backup failed nor that it is off, for the record may be there.
#[test]
fn a_store_that_never_reads_back_is_given_up() {
    let cleared = || StoreMode::Wrong(b"graffito-backup-v1\ncleared\n");
    let lost = || StoreMode::Error { error: CallError::Suspended, lands: false };
    for (what, mode) in [("another build clears it", &cleared as &dyn Fn() -> StoreMode), ("the connection is lost", &lost)] {
        let (mut p, mem) = Phone::open(X, on(X), |mem| (0..9).for_each(|_| mem.next_store(mode())));
        for _ in 0..6 {
            assert_ne!(p.st.view.ui.toast_text, copy::GOOGLE_TURN_ON_FAILED, "{what}");
            p.resume();
        }
        assert_eq!(stores(&mem).len(), 3, "{what}");
        assert_eq!((p.note(), p.st.view.ui.icloud_backup), (copy::GOOGLE_NOT_KNOWN, false), "{what}");
        assert_eq!(p.st.view.ui.toast_text, copy::GOOGLE_NOT_KNOWN, "{what}");
        assert_eq!(p.fields().key_cloud_backup, Some(true), "{what}: the choice stands");
        mem.settle();
    }
}

// ---- the check ----

/// A check that was cancelled, failed or timed out is no "false" and no "no lock": it
/// clears nothing and stores nothing, whatever the choice.
#[test]
fn a_check_without_an_answer_changes_nothing() {
    let off = BackupFields { key_cloud_backup: Some(false), ..on(X) };
    for error in [NO_ANSWER, CallError::Failed(None), CallError::Failed(Some(16)), CallError::Suspended] {
        for lock in [true, false] {
            for fields in [on(X), off.clone()] {
                let (mut p, mem) = Phone::open(X, fields.clone(), |mem| {
                    mem.put(&record(X), true);
                    if lock { mem.set_screen_lock(Err(error)) } else { mem.set_end_to_end(Err(error)) }
                });
                p.resume();
                assert_eq!(p.backup.stamp().availability, Unknown);
                assert!(holds(&mem, X) && stores(&mem).is_empty(), "{error:?} lock={lock}");
                assert_eq!(p.fields(), fields);
            }
        }
    }
    // Right before the store: the check of the probe said yes, that of the write none.
    let (mut p, mem) = Phone::open(X, BackupFields { key_backup_id: Some(id(X)), ..Default::default() }, |_| ());
    mem.set_end_to_end(Err(NO_ANSWER));
    p.switch(true);
    assert!(mem.entry().is_none() && stores(&mem).is_empty());
    assert_eq!(p.fields().key_cloud_backup, Some(true), "the choice waits");
    mem.set_end_to_end(Ok(true));
    p.resume();
    assert!(holds(&mem, X));
}

/// With a lock set and the check false nothing is stored and the copy stays. The choice
/// waits, and a user's own off still clears.
#[test]
fn not_ready_stores_nothing_and_clears_nothing() {
    let (mut p, mem) = Phone::open(X, on(X), |mem| {
        mem.put(&record(X), true);
        mem.set_end_to_end(Ok(false));
    });
    p.resume();
    assert!(holds(&mem, X) && stores(&mem).is_empty());
    assert_eq!(p.fields(), on(X));
    assert!(!p.st.view.ui.icloud_backup && !p.st.view.ui.icloud_enabled);
    p.tap(UiAction::KeepCloudBackupOff);
    p.work();
    assert!(is_cleared(&mem));

    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.set_end_to_end(Ok(false)));
    p.resume();
    assert!(mem.entry().is_none() && stores(&mem).is_empty());
    mem.set_end_to_end(Ok(true));
    p.resume();
    assert!(holds(&mem, X));
}

/// Moved on by hand while no backup could be written: kept, and written once one can.
#[test]
fn an_on_by_hand_is_not_forgotten() {
    let (mut p, mem) = Phone::real(None, BackupFields::default());
    mem.set_end_to_end(Ok(false));
    p.probe();
    p.open_import(X);
    p.tap(UiAction::SetIcloudBackup(true));
    p.tap(ImportKeyAction::ImportConfirm(Secret::from(X)));
    p.work();
    let f = p.fields();
    assert_eq!((f.key_cloud_backup, f.key_backup_unsettled, f.key_backup_ask), (Some(true), None, None));
    assert!(stores(&mem).is_empty());
    mem.set_end_to_end(Ok(true));
    p.resume();
    assert!(holds(&mem, X) && p.fields() == on(X));
}

/// The screen lock is gone: the copy goes, with a saved key that opens and is this one,
/// and only then. The choice stays on, so it comes back with a lock.
#[test]
fn a_removed_lock_clears_only_with_the_key_at_hand() {
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    mem.set_screen_lock(Ok(false));
    p.resume();
    assert!(is_cleared(&mem));
    assert_eq!(stores(&mem), [CLEAR]);
    assert_eq!(p.st.view.ui.toast_text, copy::GOOGLE_NO_LOCK_SNACKBAR);
    assert_eq!(p.note(), copy::GOOGLE_REMOVED_NO_LOCK);
    let paused = BackupFields { key_backup_written_here: None, key_backup_cleared_here: Some(id(X)), ..on(X) };
    assert_eq!(p.fields(), paused);
    mem.set_screen_lock(Ok(true));
    mem.set_end_to_end(Ok(false));
    p.resume();
    assert!(is_cleared(&mem), "not ready yet");
    mem.set_end_to_end(Ok(true));
    p.resume();
    assert!(holds(&mem, X) && p.fields() == on(X));
    assert_eq!(p.st.view.ui.toast_text, copy::GOOGLE_BACK_ON);

    // The saved key is gone, or is another one.
    for other in [None, Some(Y)] {
        let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
        keychain::delete_secret(p.account).unwrap();
        if let Some(text) = other {
            keychain::store_secret_protected(p.account, text, false).unwrap();
        }
        mem.set_screen_lock(Ok(false));
        for _ in 0..6 {
            p.resume();
        }
        assert!(holds(&mem, X) && stores(&mem).is_empty(), "{other:?}");
        let tries = p.calls().iter().filter(|c| **c == "clear").count();
        assert!((1..=3).contains(&tries), "{tries} tries");
        // It stays, so no line says that it is going.
        assert_eq!(p.note(), format!("{} {}", copy::GOOGLE_NO_LOCK_SETTINGS, copy::GOOGLE_NOT_READY_COPY_KEPT), "{other:?}");
        assert!(!p.st.view.ui.cloud_backup_removing && p.st.view.ui.cloud_backup_can_set_lock);
    }
}

/// The lock was removed while the app was dead, and no wallet is open: the copy goes at
/// the first question of the start, not on the launch itself.
#[test]
fn a_lock_removed_while_the_app_was_dead_is_seen_at_the_start() {
    let (p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    mem.set_screen_lock(Ok(false));
    mem.take_calls();
    let mut p = p.restart();
    assert!(mem.take_calls().is_empty() && !p.calls().contains(&"clear"), "nothing on the launch path");
    p.probe();
    assert!(is_cleared(&mem));
}

// ---- across a restart ----

/// A clear that was sent and never answered: it is on disk, the next process sends it
/// again, and a store that lands late is cleared too.
#[test]
fn a_clear_goes_on_after_a_restart() {
    for lands_late in [false, true] {
        let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
        mem.next_store(StoreMode::Late { after: 100, lands: lands_late, end: Ok(()) });
        p.switch(false);
        assert!(holds(&mem, X));
        assert_eq!(p.fields().key_backup_unsettled, Some(Unsettled::Clear(id(X))));
        assert_eq!(stores(&mem), [CLEAR]);
        let mut p = p.restart();
        assert!(holds(&mem, X), "nothing yet");
        p.probe();
        assert!(is_cleared(&mem), "lands_late={lands_late}");
        assert_eq!((p.fields().key_backup_unsettled, p.fields().key_backup_cleared_here), (None, Some(id(X))));
        mem.settle();
        p.resume();
        assert!(is_cleared(&mem));
    }
}

/// A write of a process that died lands after the user turned the backup off: the
/// marker makes the next one clear, although it found nothing at first.
#[test]
fn an_old_write_that_lands_late_is_cleared() {
    let fields = BackupFields { key_backup_id: Some(id(X)), key_cloud_backup: Some(false), key_backup_unsettled: Some(Unsettled::Write(id(X))), ..Default::default() };
    let (p, mem) = Phone::open(X, fields, |_| ());
    assert!(is_cleared(&mem), "over nothing, so that it is the later store");
    assert_eq!(p.fields().key_backup_unsettled, None);
}

/// A held store: the app looks again by itself, a few times, and then on every return.
#[test]
fn a_held_store_is_looked_for() {
    let (mut p, mem) = Phone::open(X, BackupFields { key_backup_id: Some(id(X)), ..Default::default() }, |_| ());
    mem.next_store(StoreMode::Never { read_frees: false });
    p.tap(UiAction::SetIcloudBackup(true));
    let mut waits = Vec::new();
    while let Some(delay) = p.waiting().first().copied() {
        waits.push(delay.as_secs());
        let job = p.ask_next();
        p.apply(job);
        assert!(waits.len() < 40, "for ever: {waits:?}");
    }
    assert_eq!(waits.into_iter().filter(|s| *s > 0).collect::<Vec<_>>(), [2, 4, 8, 16, 32]);
    assert_eq!((stores(&mem), p.note()), (vec![WRITE], copy::GOOGLE_CHECK_FAILED_SETTINGS));
    mem.settle();
    p.resume();
    assert_eq!(p.fields().key_backup_unsettled, None);
    assert!(p.st.view.ui.cloud_backup_note == copy::GOOGLE_ON_SETTINGS && holds(&mem, X));
}

// ---- another key ----

/// Y takes X's place: X's record goes and Y's never does. Not ready, X's still goes, for
/// the user agreed to that, and Y's comes later.
#[test]
fn a_replaced_key_is_cleared_and_never_the_new_one() {
    for ready in [true, false] {
        let (mut p, mem) = Phone::real(None, BackupFields::default());
        mem.put(&record(X), true);
        mem.set_end_to_end(Ok(ready));
        p.probe();
        assert!(p.st.view.onboarding.saved_key_from_backup);
        p.open_import(Y);
        p.st.on_create_acknowledge_replace();
        p.tap(ImportKeyAction::ImportConfirm(Secret::from(Y)));
        assert_eq!(p.saved().as_deref(), Some(Y));
        assert_eq!(p.fields().key_backup_removed, [id(X)]);
        p.work();
        if ready {
            assert_eq!(stores(&mem), [WRITE]);
        } else {
            assert!(is_cleared(&mem));
            assert_eq!(stores(&mem), [CLEAR]);
            p.tap(UiAction::AnswerCloudBackupAsk(CloudBackupAskAnswer::BackUp)); // not asked yet: nothing
            assert_eq!(p.fields().key_backup_ask, Some(id(Y)));
            mem.set_end_to_end(Ok(true));
            p.resume();
            p.tap(UiAction::AnswerCloudBackupAsk(CloudBackupAskAnswer::BackUp));
            p.work();
        }
        assert!(holds(&mem, Y), "ready={ready}");
        for _ in 0..3 {
            p.resume();
        }
        assert!(holds(&mem, Y));
        // An old record of X comes back on its own (a very late store): it goes again.
        mem.put(&record(X), true);
        let mut p = p.restart();
        p.continue_with_saved();
        p.probe();
        assert!(holds(&mem, Y), "Y's own backup is on, so its record takes the place");
    }
}

/// X's backup was turned off and the clear still waits when Y takes X's place: X's key is
/// gone, so nobody clears its copy, or writes over it, without a yes.
#[test]
fn a_waiting_clear_of_a_replaced_key_leaves_its_copy() {
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    mem.set_end_to_end(Err(NO_ANSWER));
    p.switch(false);
    assert_eq!(p.fields().key_backup_unsettled, Some(Unsettled::Clear(id(X))));
    let mut p = p.restart();
    p.open_import(Y);
    p.st.on_create_acknowledge_replace();
    p.tap(ImportKeyAction::ImportConfirm(Secret::from(Y)));
    assert_eq!(p.saved().as_deref(), Some(Y));
    mem.set_end_to_end(Ok(true));
    p.probe();
    p.resume();
    assert!(holds(&mem, X) && stores(&mem).is_empty(), "{:?}", p.fields());
    p.st.view.ui.screen = Route::Settings;
    p.settle();
    assert!(p.st.view.ui.cloud_backup_other_key);
}

/// Another key's record: nothing is written before a yes, and none is written over
/// another record than the one the question was about.
#[test]
fn another_keys_record_needs_a_yes() {
    let start = || Phone::open(X, BackupFields { key_backup_id: Some(id(X)), ..Default::default() }, |mem| mem.put(&record(Y), true));
    let (mut p, mem) = start();
    assert!(p.st.view.ui.cloud_backup_other_key);
    p.switch(true);
    assert!(p.st.view.ui.show_replace_cloud_backup);
    assert_eq!(p.fields().key_cloud_backup, None, "nothing is saved yet");
    p.tap(UiAction::CancelCloudBackupQuestion);
    p.work();
    assert!(holds(&mem, Y) && !p.st.view.ui.show_replace_cloud_backup);
    p.tap(UiAction::ConfirmReplaceCloudBackup); // no question is open
    p.work();
    assert!(holds(&mem, Y) && p.fields().key_cloud_backup.is_none());
    p.switch(true);
    p.tap(UiAction::ConfirmReplaceCloudBackup);
    p.work();
    assert!(holds(&mem, X) && p.fields() == on(X));

    // A third record came between the question and the store.
    let (mut p, mem) = start();
    p.switch(true);
    let third = b"graffito-backup-v2\nof a newer build";
    mem.put(third, true);
    p.tap(UiAction::ConfirmReplaceCloudBackup);
    p.work();
    assert_eq!(mem.entry().unwrap().0, third);
    assert!(p.st.view.ui.show_replace_cloud_backup, "asked anew");
    assert_eq!(p.fields().key_cloud_backup, None);

    // "Remove it" alone.
    let (mut p, mem) = start();
    p.tap(UiAction::RemoveOtherCloudBackup);
    assert!(p.st.view.ui.show_remove_other_cloud_backup && holds(&mem, Y));
    p.tap(UiAction::ConfirmRemoveOtherCloudBackup);
    p.work();
    assert!(is_cleared(&mem));
    assert_eq!((p.fields().key_backup_removed, p.fields().key_cloud_backup), (vec![id(Y)], None));
    assert!(!p.st.view.ui.cloud_backup_other_key);
}

/// A new key over the one saved on this phone, whose copy is in the backup: the question
/// before it says that the copy stays, the page of the new key that this one is not backed
/// up yet, a line says so once it is open, and Settings has the way out.
#[test]
fn a_new_key_over_a_saved_one_says_what_stays() {
    let off = BackupFields { key_cloud_backup: Some(false), key_backup_unsettled: Some(Unsettled::Clear(id(X))), ..on(X) };
    for (fields, create, read) in [(on(X), true, true), (on(X), false, true), (off, false, true), (on(X), false, false)] {
        let case = format!("on={:?} create={create} read={read}", fields.key_cloud_backup);
        let (mut p, mem) = Phone::real(Some(X), fields);
        mem.put(&record(X), true);
        p.backup.set(stamp(Available, if read { Entry::Live(id(X)) } else { Entry::Unread }));
        p.settle();
        let warning = format!("{}\n\n{}", copy::SAVED_WALLET_REPLACE_WARNING, copy::SAVED_WALLET_COPY_STAYS);
        assert_eq!(p.st.view.onboarding.create_replace_warning, warning, "{case}");
        p.tap(OnboardingAction::CreateAcknowledgeReplace);
        let note = if read { copy::GOOGLE_FIRST_RUN_OTHER_KEY } else { copy::GOOGLE_ON_FIRST_RUN };
        let text = if create {
            p.tap(OnboardingAction::DoorCreateDevice(12));
            assert_eq!(p.note(), note, "{case}");
            assert!(p.st.nav_back(&AtomicBool::new(false), &mut |_| {}));
            p.tap(OnboardingAction::CreateAcknowledgeReplace);
            p.create()
        } else {
            p.open_import(X);
            assert_ne!(p.note(), copy::GOOGLE_FIRST_RUN_OTHER_KEY, "{case}: its own record");
            p.type_key(Y);
            assert_eq!(p.note(), note, "{case}");
            p.st.on_create_acknowledge_replace();
            p.tap(ImportKeyAction::ImportConfirm(Secret::from(Y)));
            Zeroizing::new(Y.to_string())
        };
        assert_eq!(p.saved().as_deref(), Some(text.as_str()), "{case}");
        assert_eq!(p.st.view.ui.toast_text == copy::GOOGLE_NOT_BACKED_UP, read, "{case}");
        p.probe();
        p.resume();
        assert_eq!(p.st.view.ui.toast_text, copy::GOOGLE_NOT_BACKED_UP, "{case}");
        assert!(holds(&mem, X) && stores(&mem).is_empty(), "{case}");
        p.st.view.ui.toast_text.clear();
        p.tap(UiAction::SelectTab(ShellTab::Settings));
        p.work();
        assert_eq!((p.note(), p.st.view.ui.cloud_backup_other_key), (copy::GOOGLE_DIFFERENT_KEY, true), "{case}");
        assert_eq!(p.st.view.ui.toast_text, "", "{case}: once");
        p.tap(UiAction::RemoveOtherCloudBackup);
        p.tap(UiAction::ConfirmRemoveOtherCloudBackup);
        p.work();
        assert!(holds(&mem, &text), "{case}: and then the new key is backed up");
    }
    // Nothing to say where no copy can be, nor without a key of this phone's own.
    let (mut p, _mem) = Phone::real(Some(X), on(X));
    p.knows(Available, Entry::Cleared);
    assert_eq!(p.st.view.onboarding.create_replace_warning, copy::SAVED_WALLET_REPLACE_WARNING);
}

/// Our first line and then something this build does not know: perhaps a key of a later
/// format. It is another key's until the user says otherwise.
#[test]
fn a_record_of_a_later_format_needs_a_yes() {
    let later = b"graffito-backup-v1\nsealed=0123456789";
    for fields in [on(X), BackupFields { key_cloud_backup: Some(false), ..on(X) }] {
        for lock in [true, false] {
            let (mut p, mem) = Phone::open(X, fields.clone(), |mem| {
                mem.put(later, true);
                mem.set_screen_lock(Ok(lock));
            });
            p.resume();
            assert!(mem.entry().unwrap().0 == later && stores(&mem).is_empty(), "{fields:?} lock={lock}");
            assert!(p.st.view.ui.cloud_backup_other_key && !p.st.view.ui.icloud_backup);
            assert_eq!(p.note(), copy::GOOGLE_UNREADABLE, "whose it is, is not known");
        }
    }
    let (mut p, mem) = Phone::open(X, BackupFields { key_backup_id: Some(id(X)), ..Default::default() }, |mem| mem.put(later, true));
    p.switch(true);
    assert!(p.st.view.ui.show_replace_cloud_backup && stores(&mem).is_empty());
    p.tap(UiAction::ConfirmReplaceCloudBackup);
    p.work();
    assert!(holds(&mem, X));

    // And on the page of a new key, and once it is open.
    let (mut p, mem) = Phone::real(None, BackupFields::default());
    mem.put(later, true);
    p.probe();
    p.open_import(X);
    p.type_key(X);
    assert_eq!(p.note(), copy::GOOGLE_FIRST_RUN_UNREADABLE);
    p.tap(ImportKeyAction::ImportConfirm(Secret::from(X)));
    p.work();
    assert_eq!(p.st.view.ui.toast_text, copy::GOOGLE_NOT_BACKED_UP_UNREADABLE);
    assert!(mem.entry().unwrap().0 == later);
}

// ---- a yes that has to wait ----

/// The check changed while the question was open: the yes is kept, nothing is sent, and
/// the write comes once a backup can be made, in a later process too.
#[test]
fn a_yes_waits_for_the_check() {
    for says in [NotReady, Unknown, NoScreenLock] {
        for restart in [false, true] {
            let case = format!("{says:?} restart={restart}");
            let (mut p, mem) = Phone::real(None, BackupFields::default());
            mem.set_end_to_end(Ok(false));
            p.probe();
            p.import(X);
            p.work();
            p.check_says(&mem, Available);
            assert!(p.st.view.ui.show_cloud_backup_ask, "{case}");
            p.check_says(&mem, says);
            p.tap(UiAction::AnswerCloudBackupAsk(CloudBackupAskAnswer::BackUp));
            p.work();
            let waits = BackupFields { key_backup_written_here: None, ..on(X) };
            assert_eq!(p.fields(), waits, "{case}: kept, and no marker for a store that was not sent");
            assert!(stores(&mem).is_empty() && !p.st.view.ui.show_cloud_backup_ask, "{case}");
            if restart {
                p = p.restart();
                p.continue_with_saved();
                p.probe();
            }
            p.check_says(&mem, Available);
            assert!(holds(&mem, X) && p.fields() == on(X), "{case}");
        }

        // "Replace key": the yes is for that one record.
        for third in [false, true] {
            let case = format!("{says:?} third={third}");
            let (mut p, mem) = Phone::open(X, BackupFields { key_backup_id: Some(id(X)), ..Default::default() }, |mem| mem.put(&record(Y), true));
            p.switch(true);
            assert!(p.st.view.ui.show_replace_cloud_backup, "{case}");
            p.check_says(&mem, says);
            p.tap(UiAction::ConfirmReplaceCloudBackup);
            p.work();
            assert_eq!((p.fields().key_cloud_backup, p.fields().key_backup_unsettled), (Some(true), None), "{case}");
            assert!(holds(&mem, Y) && stores(&mem).is_empty(), "{case}");
            assert_ne!(p.st.view.ui.toast_text, copy::GOOGLE_NOT_BACKED_UP, "{case}: the user agreed");
            let other = b"graffito-backup-v2\nof a newer build";
            if third {
                mem.put(other, true);
            }
            p.check_says(&mem, Available);
            assert!(if third { mem.entry().unwrap().0 == other } else { holds(&mem, X) }, "{case}");
            assert!(!p.st.view.ui.show_replace_cloud_backup, "{case}: no question opens by itself");
            assert_eq!(p.fields().key_cloud_backup, Some(true), "{case}");
        }
    }
}

// ---- the one question ----

/// A key made while the check was false: one question on the notebooks list once it is
/// true, and no store before the answer.
#[test]
fn a_key_from_before_the_check_was_true_is_asked_about_once() {
    for (answer, copy_there, intent) in [
        (CloudBackupAskAnswer::BackUp, false, Some(true)),
        (CloudBackupAskAnswer::NoThanks, false, None),
        (CloudBackupAskAnswer::Dismissed, false, None),
        (CloudBackupAskAnswer::NoThanks, true, Some(false)),
        (CloudBackupAskAnswer::Dismissed, true, None),
    ] {
        let case = format!("{answer:?} copy_there={copy_there}");
        let (mut p, mem) = Phone::real(None, BackupFields::default());
        mem.set_end_to_end(Ok(false));
        p.probe();
        p.import(X);
        p.work();
        assert_eq!((p.st.view.ui.screen, p.st.view.ui.show_cloud_backup_ask), (Route::Notebooks, false), "{case}");
        if copy_there {
            mem.put(&record(X), true);
        }
        mem.set_end_to_end(Ok(true));
        let mut p = if copy_there {
            let mut p = p.restart(); // so that the entry is read again
            p.continue_with_saved();
            p.probe();
            p
        } else {
            p.resume();
            p
        };
        assert!(p.st.view.ui.show_cloud_backup_ask, "{case}");
        let body = if copy_there { copy::GOOGLE_ASK_BODY_COPY_THERE } else { copy::GOOGLE_ASK_BODY };
        assert_eq!(p.st.view.ui.cloud_backup_ask_body, body);
        assert!(stores(&mem).is_empty(), "{case}");
        p.tap(UiAction::AnswerCloudBackupAsk(answer));
        p.work();
        assert_eq!((p.fields().key_cloud_backup, p.fields().key_backup_ask), (intent, None), "{case}");
        match intent {
            Some(true) => assert!(holds(&mem, X)),
            Some(false) => assert!(is_cleared(&mem)),
            None => assert_eq!(holds(&mem, X), copy_there),
        }
        let mut p = p.restart();
        p.continue_with_saved();
        p.probe();
        assert!(!p.st.view.ui.show_cloud_backup_ask, "{case}: once");
    }
}

/// The question comes over the list of the new notebooks too, where the app starts with them.
#[test]
fn the_question_comes_over_the_new_list_too() {
    let (mut p, mem) = Phone::real(None, BackupFields::default());
    p.st.keys.nbk = crate::app::nbk::Notebooks::new(true);
    mem.set_end_to_end(Ok(false));
    p.probe();
    p.import(X);
    p.work();
    mem.set_end_to_end(Ok(true));
    p.resume();
    assert_eq!((p.st.view.ui.screen, p.st.view.ui.show_cloud_backup_ask), (Route::NbkList, true));
}

// ---- the erase ----

/// "Use a different key…" removes the copy too, says so until it is gone, and offers
/// the key no more.
#[test]
fn an_erase_removes_the_copy() {
    for availability in [Available, NotReady, NoScreenLock] {
        let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
        assert!(p.st.view.ui.cloud_backup_copy_may_be_there);
        mem.set_screen_lock(Ok(availability != NoScreenLock));
        mem.set_end_to_end(Ok(availability == Available));
        p.erase();
        assert_eq!(p.saved(), None);
        assert_eq!(p.st.view.ui.screen, Route::Onboarding);
        let f = p.fields();
        assert_eq!((f.key_backup_id, f.key_cloud_backup), (None, None));
        assert_eq!((f.key_backup_removed, f.key_backup_unsettled), (vec![id(X)], Some(Unsettled::Clear(id(X)))));
        let o = &p.st.view.onboarding;
        assert!(!o.saved_key_present && !o.saved_key_from_backup);
        assert_eq!(o.saved_key_note, copy::GOOGLE_REMOVING_PREVIOUS);
        p.work();
        assert!(is_cleared(&mem), "{availability:?}");
        assert_eq!(p.st.view.onboarding.saved_key_note, "");
        assert!(!p.st.view.onboarding.saved_key_present);
    }
    // The app dies right after: the next start goes on with it.
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    p.erase();
    let mut p = p.restart();
    p.probe();
    assert!(is_cleared(&mem) && !p.st.view.onboarding.saved_key_present);
}

/// The saved key no longer opens, or is another one, although the wallet is open: the
/// record may be the last copy. The erase still works, says so, and Welcome offers it.
#[test]
fn an_erase_leaves_the_copy_of_a_key_that_does_not_open() {
    let off = BackupFields { key_cloud_backup: Some(false), ..on(X) };
    for (saved, fields) in [(None, on(X)), (Some(Y), on(X)), (None, off)] {
        let case = format!("{} on={:?}", saved.is_some(), fields.key_cloud_backup);
        let was_off = fields.key_cloud_backup == Some(false);
        let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
        keychain::delete_secret(p.account).unwrap();
        if let Some(text) = saved {
            keychain::store_secret_protected(p.account, text, false).unwrap();
        }
        if was_off {
            p.switch(false);
            assert!(holds(&mem, X), "{case}: the clear needs the key as well");
        }
        p.erase();
        let here = std::thread::current().id();
        assert!(p.backup.at().calls.iter().any(|(what, thread)| *what == "opens" && *thread != here), "{case}: on a worker");
        assert!(p.saved().is_none() && p.st.ident.is_none(), "{case}: erased all the same");
        assert_eq!((p.st.view.ui.screen, p.st.view.ui.status.as_str()), (Route::Onboarding, copy::ERASE_LEFT_BACKUP), "{case}");
        let left = BackupFields { key_backup_suspended_off: was_off.then(|| id(X)), ..Default::default() };
        assert_eq!(p.fields(), left, "{case}: listed nowhere");
        p.work();
        p.resume();
        assert!(holds(&mem, X) && p.st.view.onboarding.saved_key_from_backup, "{case}");
        p.continue_with_saved();
        assert!(p.waits(), "{case}: and it can be restored");
    }
    // Nothing is said where no copy can be.
    let (mut p, _mem) = Phone::open(X, BackupFields { key_backup_id: Some(id(X)), ..Default::default() }, |_| ());
    keychain::delete_secret(p.account).unwrap();
    p.erase();
    assert_eq!((p.st.view.ui.screen, p.st.view.ui.status.as_str()), (Route::Onboarding, ""));
}

/// One look for two taps, and its answer counts only where the erase was confirmed.
#[test]
fn a_late_look_erases_nothing() {
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    p.confirm_erase();
    for again in [UiAction::OpenResetConfirm.into(), Action::from(ModalsAction::ResetIdentity)] {
        assert_eq!(p.st.view.ui.status, copy::ERASE_CHECKING);
        p.st.view.ui.status.clear();
        p.tap(again);
        assert!(!p.st.view.ui.show_reset_confirm);
    }
    assert_eq!(p.st.view.ui.status, copy::ERASE_CHECKING, "a tap gets a line");
    assert_eq!(p.waiting(), [Duration::ZERO, Duration::from_secs(10)], "one look and its time limit");
    p.tap(UiAction::SelectTab(ShellTab::Notes));
    p.work();
    assert!(p.st.ident.is_some() && p.saved().as_deref() == Some(X) && holds(&mem, X));
    assert_eq!((p.fields(), p.st.view.ui.status.as_str()), (on(X), ""));
    p.tap(UiAction::SelectTab(ShellTab::Settings));
    p.work();
    p.erase();
    assert!(p.st.ident.is_none() && p.saved().is_none(), "and it can be asked again");
}

/// The key store never answers: nothing is erased, a line says so, and the next try is a
/// look of its own, which neither the late answer nor the old time limit ends.
#[test]
fn a_look_that_never_returns_does_not_block_the_erase() {
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    let take = |i: usize| WORKERS_BY_HAND.with(|w| w.borrow_mut().as_mut().unwrap().remove(i));
    p.confirm_erase();
    let stuck = take(0);
    let limit = p.ask_next();
    p.apply(limit);
    let kept = |p: &Phone| p.st.ident.is_some() && p.saved().as_deref() == Some(X) && p.fields() == on(X) && holds(&mem, X);
    assert!(kept(&p));
    assert_eq!((p.st.view.ui.screen, p.st.view.ui.status.as_str()), (Route::Settings, copy::ERASE_CHECK_TOO_LONG));
    p.settle();
    assert!(p.st.view.ui.status_erase_failed, "an error, by the field");

    p.confirm_erase();
    let (second, second_limit) = (take(0), take(0));
    let late = std::thread::spawn(stuck.run).join().unwrap();
    p.apply(late);
    assert!(kept(&p), "the answer to the first try");
    assert_eq!(p.st.view.ui.status, copy::ERASE_CHECKING);
    p.settle();
    assert!(!p.st.view.ui.status_erase_failed, "a check in progress is none");
    let answer = std::thread::spawn(second.run).join().unwrap();
    p.apply(answer);
    assert!(p.st.ident.is_none() && p.saved().is_none());
    let status = p.st.view.ui.status.clone();
    let limit = std::thread::spawn(second_limit.run).join().unwrap();
    p.apply(limit);
    assert_eq!(p.st.view.ui.status, status, "its time limit comes to nothing");
}

/// Left while the look runs: neither its end nor its time limit puts a line on another
/// page, and "is checking" does not go along.
#[test]
fn a_look_says_nothing_on_another_page() {
    for to in [Route::Contacts, Route::Confirm] {
        for times_out in [false, true] {
            let case = format!("{to:?} times_out={times_out}");
            let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
            // What the Confirm page needs: rates, a node nobody asks, and two coins.
            let net = p.st.network.as_str().to_string();
            p.st.node_urls.insert(net, "http://127.0.0.1:1".into());
            crate::app::unlock_tests::two_spending_coins(&mut p.st);
            p.confirm_erase();
            assert_eq!(p.st.view.ui.status, copy::ERASE_CHECKING, "{case}");
            let take = |i: usize| WORKERS_BY_HAND.with(|w| w.borrow_mut().as_mut().unwrap().remove(i));
            let (look, limit) = (take(0), take(0));
            match to {
                Route::Contacts => p.tap(SettingsAction::OpenContacts),
                _ => {
                    p.tap(UiAction::SelectTab(ShellTab::Wallet));
                    p.tap(CoinsAction::SpendingConsolidateOpen);
                }
            }
            assert_eq!((p.st.view.ui.screen, p.st.view.ui.status.as_str()), (to, ""), "{case}");
            for worker in if times_out { [limit, look] } else { [look, limit] } {
                let answer = std::thread::spawn(worker.run).join().unwrap();
                p.apply(answer);
                assert_eq!((p.st.view.ui.screen, p.st.view.ui.status.as_str()), (to, ""), "{case}");
            }
            assert!(p.st.ident.is_some() && p.saved().as_deref() == Some(X) && holds(&mem, X), "{case}");
            assert!(!p.st.erase_is_waiting(), "{case}: and the wait is over");
        }
    }
    // The page changed without a word about the line.
    let (mut p, _mem) = Phone::open(X, on(X), |_| ());
    p.confirm_erase();
    p.tap(SettingsAction::OpenContacts);
    p.st.view.ui.status = copy::ERASE_CHECKING.into();
    p.settle();
    assert_eq!(p.st.view.ui.status, "");
}

/// The network changed while the look ran: the next erase does not wait for that one's
/// time limit, and the old answer ends neither.
#[test]
fn an_erase_after_a_network_switch_does_not_wait_for_the_look_before() {
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    let take = |i: usize| WORKERS_BY_HAND.with(|w| w.borrow_mut().as_mut().unwrap().remove(i));
    let before = p.st.network;
    p.confirm_erase();
    let (old, old_limit) = (take(0), take(0));
    let to = if before == Network::Signet { "regtest" } else { "signet" };
    p.tap(SettingsAction::SetNetwork(to.into()));
    assert_ne!(p.st.network, before);
    p.tap(UiAction::SelectTab(ShellTab::Settings));
    assert_eq!((p.st.view.ui.screen, p.st.view.ui.status.as_str()), (Route::Settings, ""));
    WORKERS_BY_HAND.with(|w| w.borrow_mut().as_mut().unwrap().clear());
    p.confirm_erase(); // the question opens
    let look = take(0);
    for worker in [old, old_limit] {
        let answer = std::thread::spawn(worker.run).join().unwrap();
        p.apply(answer);
        assert!(p.st.ident.is_some() && p.saved().is_some() && holds(&mem, X) && p.st.view.ui.status == copy::ERASE_CHECKING);
    }
    let answer = std::thread::spawn(look.run).join().unwrap();
    p.apply(answer);
    assert!(p.st.ident.is_none() && p.saved().is_none());
}

/// The saved key does not open for the write: the user who asked for it is told once, and
/// Settings does not say "Saving" for ever.
#[test]
fn a_write_whose_key_does_not_open_says_so() {
    for there in [false, true] {
        let off = BackupFields { key_cloud_backup: None, key_backup_written_here: None, ..on(X) };
        let (mut p, mem) = Phone::open(X, off, |mem| if there { mem.put(&record(X), false) });
        keychain::delete_secret(p.account).unwrap();
        p.switch(true);
        let kept = format!("{} {}", copy::GOOGLE_KEY_NOT_OPEN, copy::GOOGLE_NOT_READY_COPY_KEPT);
        let note = if there { kept.as_str() } else { copy::GOOGLE_KEY_NOT_OPEN };
        assert_eq!((p.note(), p.st.view.ui.toast_text.as_str()), (note, copy::GOOGLE_TURN_ON_FAILED), "there={there}");
        assert!(stores(&mem).is_empty() && p.fields().key_cloud_backup == Some(true), "there={there}: it waits");
        p.st.view.ui.toast_text.clear();
        for _ in 0..3 {
            p.resume();
        }
        assert_eq!((p.note(), p.st.view.ui.toast_text.as_str()), (note, ""), "there={there}: said once");
        // Not the user's: the backup that is on tries by itself, and only Settings says it.
        let (mut p, _mem) = Phone::real(None, on(X));
        p.import(X);
        keychain::delete_secret(p.account).unwrap();
        p.work();
        assert_ne!(p.st.view.ui.toast_text, copy::GOOGLE_TURN_ON_FAILED);
    }
}

/// What must be remembered cannot be saved: nothing is deleted, and a line says so.
#[test]
fn an_erase_that_cannot_be_saved_does_not_start() {
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    Phone::no_more_saves(&p.dir);
    p.erase();
    p.work();
    assert_eq!(p.saved().as_deref(), Some(X));
    assert!(p.st.ident.is_some() && holds(&mem, X));
    assert_eq!((p.st.view.ui.status.as_str(), p.st.view.ui.status_erase_failed), (copy::ERASE_NOT_STARTED, true));
    p.st.view.ui.status = copy::KEYS_NOT_ERASED.into();
    p.settle();
    assert!(!p.st.view.ui.status_erase_failed, "not confirmed is none");
}

/// The key, the quantum key, the copy in the backup, a file of notes and one of the notebooks: whatever
/// stays is told, each with its whole text, and a new wallet takes the line down.
#[cfg(unix)]
#[test]
fn an_erase_tells_everything_that_stays() {
    use std::os::unix::fs::PermissionsExt;
    for n in 0..32 {
        let [seed, quantum, backup, file, notes] = [1, 2, 4, 8, 16].map(|bit| n & bit != 0);
        let case = format!("seed={seed} quantum={quantum} backup={backup} file={file} notes={notes}");
        let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
        let folder = p.dir.join("nbk-local");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("nbk-book-main-00000000-0.json"), "x").unwrap();
        let allow = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
        if seed {
            super::super::boot_keys::SEED_KEPT.with(|s| *s.borrow_mut() = Some(Ok(true)));
        }
        if quantum {
            SCRIPTED_QUANTUM.with(|s| {
                let mut s = s.borrow_mut();
                let q = s.as_mut().unwrap();
                (q.item, q.keeps) = (Ok(Some("a quantum key".to_string().into())), true);
            });
        }
        if backup {
            keychain::delete_secret(p.account).unwrap(); // it does not open for the look
        }
        if file {
            allow(0o555);
        }
        // A folder is not deleted like a file, so the first one stays. The other goes all the same.
        let kept = p.dir.join(if n % 3 == 0 { "store-x.json" } else { "notebooks-x.json.tmp" });
        if notes {
            std::fs::create_dir(&kept).unwrap();
        }
        let other = p.dir.join("store-y.json");
        std::fs::write(&other, "x").unwrap();
        p.erase();
        if file {
            allow(0o755);
        }
        assert_eq!((folder.exists(), kept.exists(), other.exists()), (file, notes, false), "{case}");
        let said = p.st.view.ui.status.clone();
        let keys = match (seed, quantum) {
            (false, false) => "",
            (true, false) => "Your wallet key could not be deleted.",
            (false, true) => "Your quantum key could not be deleted.",
            (true, true) => "Your wallet key and your quantum key could not be deleted.",
        };
        assert!(said.starts_with(keys) && said.contains("could not be deleted") == (seed || quantum), "{case}: {said}");
        for (text, stays) in [(copy::ERASE_LEFT_BACKUP, backup), (copy::NOTE_FILES_LEFT, notes), (copy::NOTEBOOK_FILES_LEFT, file)] {
            assert_eq!(said.matches(text).count(), stays as usize, "{case}: {said}");
        }
        assert_eq!(said.is_empty(), n == 0, "{case}: {said}");
        assert_eq!(copy::is_erase_incomplete(&said), n != 0, "{case}");
        assert!(p.st.ident.is_none() && p.st.view.ui.screen == Route::Onboarding, "{case}");
        // The copy goes, or stays, whatever became of the files.
        p.work();
        assert_eq!((holds(&mem, X), is_cleared(&mem)), (backup, !backup), "{case}");
    }
}

/// What must be remembered of the copy cannot be saved: the notebooks' files stay too.
#[test]
fn an_erase_that_does_not_start_keeps_the_notebooks() {
    let (mut p, _mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    let file = p.dir.join("nbk-index-main-00000000.json");
    std::fs::write(&file, "x").unwrap();
    Phone::no_more_saves(&p.dir);
    p.erase();
    assert_eq!((file.exists(), p.st.view.ui.status.as_str()), (true, copy::ERASE_NOT_STARTED));
}

/// The copy of a lost key may be the only one: erasing lists nothing, and its off is
/// remembered.
#[test]
fn an_erase_of_a_lost_key_keeps_the_copy() {
    let off = BackupFields { key_cloud_backup: Some(false), key_backup_unsettled: Some(Unsettled::Clear(id(X))), ..on(X) };
    let lost = unbound(&off, None);
    assert_eq!(lost, BackupFields { key_backup_suspended_off: Some(id(X)), ..Default::default() });
    let (mut p, mem) = Phone::real(Some(X), on(X));
    mem.put(&record(X), true);
    p.st.view.onboarding.key_lost = true;
    mem.set_screen_lock(Ok(false));
    p.probe();
    p.resume();
    assert!(holds(&mem, X), "not even without a lock");
    assert!(p.st.erase_leaves_copy(false) && p.st.give_up_backup_key(true));
    assert_eq!(p.fields(), BackupFields::default());
}

/// `UiView::cloud_backup_copy_may_be_there`, by what is known: false only where a read
/// showed that there is none, and none was removed on this phone.
#[test]
fn whether_a_copy_can_be_there() {
    let none = BackupFields { key_backup_id: Some(id(X)), ..Default::default() };
    let off = BackupFields { key_cloud_backup: Some(false), ..none.clone() };
    let marked = |fields: &BackupFields, m| BackupFields { key_backup_unsettled: Some(m), ..fields.clone() };
    let removed = |of: &str| BackupFields { key_backup_cleared_here: Some(id(of)), ..off.clone() };
    let paused = BackupFields { key_backup_cleared_here: Some(id(X)), key_backup_written_here: None, ..on(X) };
    let not_asked = BackupStamp { availability: Unknown, state: Entry::None, fresh: false };
    let (x, y, later) = (Entry::Live(id(X)), Entry::Live(id(Y)), Entry::Foreign(id("later")));
    #[rustfmt::skip]
    let table = [
        // state, fields, stamp, the switch shows on, a copy may be there
        ("on", on(X), stamp(Available, x), true, true),
        ("on, not ready", on(X), stamp(NotReady, x), false, true),
        ("on, no Play services", on(X), stamp(NoPlayServices, x), false, true),
        ("on, the check failed", on(X), stamp(Unknown, x), false, true),
        ("on, the lock is gone, not cleared yet", on(X), stamp(NoScreenLock, x), false, true),
        ("paused, cleared, not confirmed", marked(&paused, Unsettled::Clear(id(X))), stamp(NoScreenLock, Entry::Cleared), false, true),
        ("no choice, a copy from before", none.clone(), stamp(Available, x), false, true),
        ("off, not cleared yet", off.clone(), stamp(Unknown, x), false, true),
        ("off, a clear not confirmed", marked(&off, Unsettled::Clear(id(X))), stamp(Unknown, Entry::None), false, true),
        ("a write not confirmed", marked(&on(X), Unsettled::Write(id(X))), stamp(NotReady, Entry::None), false, true),
        ("off, an old write not confirmed", marked(&off, Unsettled::Write(id(X))), stamp(NoPlayServices, y), false, true),
        ("not read", none.clone(), stamp(Available, Entry::Unread), false, true),
        ("unreadable", none.clone(), stamp(Available, later), false, true),
        ("nobody has asked", none.clone(), not_asked, false, true),
        ("off, nothing there", off.clone(), stamp(Available, Entry::None), false, false),
        ("off, removed on this phone", removed(X), stamp(Available, Entry::Cleared), false, true),
        ("off, removed, and nothing there", removed(X), stamp(Available, Entry::None), false, true),
        ("no choice, removed on this phone", BackupFields { key_cloud_backup: None, ..removed(X) }, stamp(Available, Entry::Cleared), false, true),
        ("another key's was removed, this one never had a copy", removed(Y), stamp(Available, Entry::Cleared), false, false),
        ("no choice, another key's was removed", BackupFields { key_cloud_backup: None, ..removed(Y) }, stamp(Available, Entry::Cleared), false, false),
        ("on, not ready, nothing there", on(X), stamp(NotReady, Entry::None), false, false),
        ("paused, removed", paused.clone(), stamp(NoScreenLock, Entry::Cleared), false, true),
        ("a lock again, not ready yet", paused.clone(), stamp(NotReady, Entry::Cleared), false, true),
        ("off after it was paused", BackupFields { key_cloud_backup: Some(false), ..paused.clone() }, stamp(NoScreenLock, Entry::Cleared), false, true),
        ("another key's", none.clone(), stamp(Available, y), false, false),
        ("another key's is being removed", marked(&none, Unsettled::Clear(id(Y))), stamp(Unknown, y), false, false),
    ];
    for (case, fields, says, shows_on, may) in table {
        let mut p = Phone::new(Kind::BlockStore, Some(X), fields);
        p.st.apply_unlock_result(Ok(Some(X.to_string().into())));
        p.st.view.ui.screen = Route::Settings;
        p.backup.set(says);
        p.forget_calls();
        p.settle();
        // Only what is known already: no call to the backup or the key store for it.
        assert_eq!(p.calls(), Vec::<&str>::new(), "{case}");
        let u = &p.st.view.ui;
        assert_eq!((u.icloud_backup, u.cloud_backup_copy_may_be_there), (shows_on, may), "{case}");
    }

    // A lost key: its copy may be the only one, and an erase leaves it alone.
    let (mut p, _mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    p.st.view.onboarding.key_lost = true;
    p.settle();
    assert!(!p.st.view.ui.cloud_backup_copy_may_be_there);

    // A wallet that is not the saved key's own: the erase is about the saved key, whose
    // id is in the config, or nowhere.
    for (fields, entry, may) in [(on(X), x, true), (on(X), y, false), (BackupFields::default(), y, true), (BackupFields::default(), Entry::None, false)] {
        let mut p = Phone::new(Kind::BlockStore, Some(X), fields);
        p.st.activate(X, false).unwrap();
        p.st.view.ui.screen = Route::Settings;
        p.knows(NotReady, entry);
        assert_eq!(p.st.view.ui.cloud_backup_copy_may_be_there, may, "{entry:?}");
    }

    // Without Google's backup, never; nor on Welcome.
    for kind in [Kind::None, Kind::IcloudKeychain, Kind::BlockStore] {
        let mut p = Phone::new(kind, Some(X), on(X));
        p.knows(Available, Entry::Unread);
        assert!(!p.st.view.ui.cloud_backup_copy_may_be_there, "{kind:?}: Welcome");
        p.st.apply_unlock_result(Ok(Some(X.to_string().into())));
        p.st.view.ui.screen = Route::Settings;
        p.settle();
        assert_eq!(p.st.view.ui.cloud_backup_copy_may_be_there, kind == Kind::BlockStore, "{kind:?}");
    }
}

/// The same through a real store: a copy that this phone removed still counts, for the one
/// online goes only with the phone's next backup. A key that never had one never does, and
/// an erase takes the answer with the wallet.
#[test]
fn a_copy_removed_here_still_counts() {
    let may = |p: &Phone| p.st.view.ui.cloud_backup_copy_may_be_there;
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    mem.next_store(StoreMode::Late { after: 100, lands: true, end: Ok(()) });
    p.switch(false);
    assert!(!p.st.view.ui.icloud_backup && holds(&mem, X) && may(&p));
    mem.settle();
    p.resume();
    assert!(is_cleared(&mem) && may(&p) && p.note() == copy::GOOGLE_REMOVED);
    let mut p = p.restart();
    p.st.apply_unlock_result(Ok(Some(X.to_string().into())));
    p.st.view.ui.screen = Route::Settings;
    p.probe();
    assert!(may(&p), "after a restart too");

    // A new wallet with the backup off, over the tombstone of the one before.
    for tombstone in [false, true] {
        let none = BackupFields { key_cloud_backup: Some(false), key_backup_written_here: None, ..on(X) };
        let (p, _mem) = Phone::open(X, none, |mem| if tombstone { mem.put(&keychain::tombstone(), false) });
        assert!(!may(&p), "tombstone={tombstone}: it never had a copy");
    }

    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    mem.set_screen_lock(Ok(false));
    assert!(may(&p));
    p.resume();
    assert!(is_cleared(&mem) && may(&p), "paused: it comes back with a lock");
    p.tap(UiAction::KeepCloudBackupOff);
    p.work();
    assert!(is_cleared(&mem) && may(&p), "off");

    let (mut p, _mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    p.erase();
    assert!(p.st.ident.is_none() && !may(&p));
}

/// An erase removes the copy, and then a key is imported. For the same key it still counts that
/// its copy was removed here, whatever its switch says; for another one it does not.
#[test]
fn a_key_that_comes_back_after_an_erase_keeps_its_mark() {
    let settings = |p: &mut Phone| {
        p.tap(UiAction::SelectTab(ShellTab::Settings));
        p.work();
        assert!(p.st.ident.is_some() && p.st.view.ui.screen == Route::Settings);
        (p.fields().key_backup_cleared_here, p.st.view.ui.cloud_backup_copy_may_be_there)
    };
    let erased = || {
        let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
        p.erase();
        (p, mem)
    };
    for settled_before in [true, false] {
        for (text, cleared, may, note) in [(X, Some(id(X)), true, copy::GOOGLE_REMOVED), (Y, None, false, copy::GOOGLE_OFF_NEVER)] {
            let case = format!("{text}, settled before the import: {settled_before}");
            let (mut p, mem) = erased();
            if settled_before {
                p.work();
                assert!(is_cleared(&mem), "{case}");
                assert_eq!((p.fields().key_backup_cleared_here, p.fields().key_backup_unsettled), (Some(id(X)), None), "{case}");
            }
            p.open_import(text);
            p.tap(UiAction::SetIcloudBackup(false));
            p.tap(ImportKeyAction::ImportConfirm(Secret::from(text)));
            let found = settings(&mut p);
            assert!(is_cleared(&mem), "{case}");
            assert_eq!(p.fields().key_cloud_backup, Some(false), "{case}");
            if !settled_before && text == Y {
                // The clear ended after the import: the mark names the erased key, not this one.
                assert_eq!((found, p.note()), ((Some(id(X)), false), note), "{case}");
                continue;
            }
            assert_eq!((found, p.note()), ((cleared, may), note), "{case}");
            // It is on disk.
            let mut p = p.restart();
            p.st.apply_unlock_result(Ok(Some(text.to_string().into())));
            p.probe();
            assert_eq!((settings(&mut p), p.note()), ((cleared, may), note), "{case}, after a restart");
        }
    }
    // Switched on while no backup can be written: nothing is there, but the one online may be.
    let (mut p, mem) = erased();
    p.work();
    p.check_says(&mem, NotReady);
    p.open_import(X);
    p.tap(UiAction::SetIcloudBackup(true));
    p.tap(ImportKeyAction::ImportConfirm(Secret::from(X)));
    assert_eq!(settings(&mut p), (Some(id(X)), true));
    assert!(is_cleared(&mem) && p.fields().key_cloud_backup == Some(true));
    // Only the copy that is there again takes the mark off.
    p.check_says(&mem, Available);
    assert!(holds(&mem, X) && p.st.view.ui.icloud_backup);
    assert_eq!(p.fields().key_backup_cleared_here, None);
}

/// What runs by itself reads the key without a line in the log: only the load that the
/// user asked for ([`Vault::read_local`]) is the one that writes its length there.
#[test]
fn a_job_reads_the_key_quietly() {
    let src = include_str!("../cloud_key.rs");
    let part = |from: &str| {
        let rest = &src[src.find(from).unwrap()..];
        &rest[..rest.find("\n    }\n").unwrap()]
    };
    for from in ["    fn run(", "    fn opens("] {
        assert!(part(from).contains("keychain::load_secret_quiet(self.account)"), "{from}");
        assert!(!part(from).contains("load_secret_protected"), "{from}");
    }
    assert!(!include_str!("../cloud_key/write.rs").contains("load_secret"));
}

// ---- the words ----

/// The restore turns the backup on, and Welcome sends the owner to Settings for what that
/// means: it is said there also while the switch still shows off.
#[test]
fn after_a_restore_settings_says_the_risk_while_not_ready() {
    let (mut p, mem) = Phone::real(None, BackupFields::default());
    mem.put(&record(X), true);
    mem.set_end_to_end(Ok(false));
    p.probe();
    assert!(p.st.view.onboarding.saved_key_note.ends_with(copy::RESTORE_KEEPS_BACKUP));
    p.continue_with_saved();
    p.tap(UiAction::ConfirmRestore(NET.as_str().into(), "0".into()));
    p.work_past_the_limit();
    p.tap(UiAction::SelectTab(ShellTab::Settings));
    p.work_past_the_limit();
    let u = &p.st.view.ui;
    assert!(!u.icloud_backup && !u.icloud_enabled && u.cloud_backup_copy_may_be_there);
    assert_eq!(p.note(), format!("{} {}", copy::GOOGLE_NOT_READY, copy::GOOGLE_NOT_READY_COPY_KEPT));
    assert_eq!(u.cloud_backup_info, copy::GOOGLE_ON_SETTINGS_DETAIL);
    // Kept off: there is no such copy to warn about. The time limit of the restore still
    // waits, ahead of the clear.
    p.tap(UiAction::KeepCloudBackupOff);
    p.work_past_the_limit();
    assert!(is_cleared(&mem));
    assert_eq!((p.st.view.ui.cloud_backup_info.as_str(), p.st.view.ui.cloud_backup_copy_may_be_there), ("", true));
}

/// The choice is on, no copy was seen, and the switch shows off and can be moved: a tap turns
/// it on, so the detail neither asks to turn it off nor speaks of a copy that is there. Where
/// one was removed on this phone, it does not say that none was ever seen.
#[test]
fn the_detail_of_a_switch_that_shows_off_is_its_own() {
    let mut seen = 0;
    let off = BackupFields { key_cloud_backup: None, key_backup_written_here: None, ..on(X) };
    let (never, before) = (copy::GOOGLE_ON_NOT_THERE_DETAIL, copy::GOOGLE_ON_REMOVED_BEFORE_DETAIL);
    let mut check = |p: &Phone, case: &str, detail: &str| {
        let u = &p.st.view.ui;
        assert!(!u.icloud_backup && u.icloud_enabled, "{case}: {}", p.note());
        assert_eq!(p.fields().key_cloud_backup, Some(true), "{case}");
        assert_eq!(u.cloud_backup_info, detail, "{case}");
        seen += 1;
    };
    // The key does not open for the write.
    let (mut p, _mem) = Phone::open(X, off.clone(), |_| ());
    keychain::delete_secret(p.account).unwrap();
    p.switch(true);
    assert_eq!(p.note(), copy::GOOGLE_KEY_NOT_OPEN);
    check(&p, "not open", never);
    // It is being saved, and nothing was seen yet.
    let (mut p, _mem) = Phone::open(X, off, |_| ());
    p.tap(UiAction::SetIcloudBackup(true));
    assert_eq!(p.note(), copy::GOOGLE_SAVING);
    check(&p, "saving", never);
    p.work();
    assert!(p.st.view.ui.icloud_backup, "{}", p.note());
    assert_eq!(p.st.view.ui.cloud_backup_info, copy::GOOGLE_ON_SETTINGS_DETAIL, "seen");
    // Another key's record is in its place.
    let (p, _mem) = Phone::open(X, on(X), |mem| mem.put(&record(Y), true));
    assert_eq!(p.note(), copy::GOOGLE_DIFFERENT_KEY);
    check(&p, "another key's", never);
    // The same with the removal of another key's copy: nothing of this one was there.
    let (p, _mem) = Phone::open(X, BackupFields { key_backup_cleared_here: Some(id(Y)), ..on(X) }, |mem| mem.put(&record(Y), true));
    check(&p, "another key's was removed", never);
    // Paused for the screen lock, a lock again, and the key does not open: it stays like this.
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    p.check_says(&mem, NoScreenLock);
    assert!(is_cleared(&mem));
    keychain::delete_secret(p.account).unwrap();
    p.check_says(&mem, Available);
    p.resume();
    assert_eq!(p.note(), copy::GOOGLE_KEY_NOT_OPEN);
    check(&p, "paused, then not open", before);
    // Turned off and on again by hand, and nothing was seen yet.
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    p.switch(false);
    assert!(is_cleared(&mem));
    p.tap(UiAction::SetIcloudBackup(true));
    check(&p, "on again, saving", before);
    p.work();
    assert_eq!(p.st.view.ui.cloud_backup_info, copy::GOOGLE_ON_SETTINGS_DETAIL, "seen again");
    assert_eq!(seen, 6);
    for claims in ["turn Google backup off", "turn this off", "Uninstalling Graffito doesn't remove the copy", "Keep Google backup off"] {
        assert!(!never.contains(claims) && !before.contains(claims), "{claims}");
    }
    assert!(before.contains("The copy online goes the next time this phone backs up."));
}

/// With no screen lock the row says that the backup is off, and its switch can't be moved: the
/// detail doesn't ask to turn it off. While the copy goes it says to wait; then
/// that the copy was removed; of a key that never had one, that none was seen; and of a copy
/// that stays because the key doesn't open, why.
#[test]
fn the_detail_without_a_screen_lock_asks_for_no_switch() {
    let check = |p: &Phone, case: &str, note: &str, detail: &str| {
        let u = &p.st.view.ui;
        assert_eq!(p.note(), note, "{case}");
        assert!(!u.icloud_backup && !u.icloud_enabled && u.cloud_backup_can_set_lock, "{case}");
        assert_eq!(p.fields().key_cloud_backup, Some(true), "{case}");
        assert_eq!(u.cloud_backup_info, detail, "{case}");
        assert!(!detail.contains("off first") && !detail.contains("turn this off"), "{case}");
    };
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    p.knows(NoScreenLock, Entry::Live(id(X)));
    check(&p, "removing", copy::GOOGLE_REMOVING_NO_LOCK, copy::GOOGLE_ON_NO_LOCK_DETAIL);
    assert!(p.st.view.ui.cloud_backup_removing && p.st.view.ui.cloud_backup_can_keep_off);
    p.check_says(&mem, NoScreenLock);
    assert!(is_cleared(&mem));
    check(&p, "removed", copy::GOOGLE_REMOVED_NO_LOCK, copy::GOOGLE_ON_REMOVED_BEFORE_DETAIL);
    let (mut p, _mem) = Phone::open(X, on(X), |_| ());
    p.knows(NoScreenLock, Entry::None);
    check(&p, "never there", copy::GOOGLE_NO_LOCK_SETTINGS, copy::GOOGLE_ON_NOT_THERE_DETAIL);
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    keychain::delete_secret(p.account).unwrap();
    p.check_says(&mem, NoScreenLock);
    let kept = format!("{} {}", copy::GOOGLE_NO_LOCK_SETTINGS, copy::GOOGLE_NOT_READY_COPY_KEPT);
    check(&p, "not open", &kept, copy::GOOGLE_ON_NO_LOCK_KEPT_DETAIL);
}

/// Every way that opens a wallet in the app names its key, so the risk is said in Settings
/// for each: an import, a restore, an unlock at the start, and a change of the network.
#[test]
fn every_way_to_a_wallet_says_the_risk() {
    let said = |p: &mut Phone, way: &str| {
        p.st.view.ui.screen = Route::Settings;
        p.settle();
        assert!(p.st.ident.is_some(), "{way}");
        assert_ne!(p.st.view.ui.cloud_backup_info, "", "{way}");
    };
    let (mut p, _mem) = Phone::real(None, BackupFields::default());
    p.probe();
    p.import(X);
    said(&mut p, "import");
    let to = if p.st.network == Network::Signet { "regtest" } else { "signet" };
    p.tap(SettingsAction::SetNetwork(to.into()));
    said(&mut p, "another network");
    let (mut p, _mem) = Phone::real(None, BackupFields::default());
    p.probe();
    let _ = p.create();
    said(&mut p, "create");
    let (mut p, mem) = Phone::real(None, BackupFields::default());
    mem.put(&record(X), true);
    p.probe();
    p.continue_with_saved();
    p.tap(UiAction::ConfirmRestore(NET.as_str().into(), "0".into()));
    said(&mut p, "restore");
    let (mut p, _mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    said(&mut p, "unlock");
}

/// Whoever turns the backup on has read when Google may get the copy as plain text:
/// without a screen lock, and while the check says no.
#[test]
fn every_text_that_turns_it_on_names_both_risks() {
    let ask = [copy::GOOGLE_ASK_BODY, copy::GOOGLE_ASK_BODY_COPY_THERE];
    for text in ask.into_iter().chain([copy::GOOGLE_ON_FIRST_RUN, copy::GOOGLE_ON_SETTINGS_DETAIL, copy::GOOGLE_ON_NO_LOCK_DETAIL, copy::GOOGLE_ON_NO_LOCK_KEPT_DETAIL, copy::GOOGLE_ON_NOT_THERE_DETAIL, copy::GOOGLE_ON_REMOVED_BEFORE_DETAIL]) {
        for part in ["without end-to-end encryption", "remove this phone's screen lock", "while Google backup isn't ready"] {
            assert!(text.contains(part), "{part}: {text}");
        }
    }
    // In the detail it is a paragraph of its own.
    for text in [copy::GOOGLE_ON_SETTINGS_DETAIL, copy::GOOGLE_ON_NO_LOCK_DETAIL, copy::GOOGLE_ON_NO_LOCK_KEPT_DETAIL, copy::GOOGLE_ON_NOT_THERE_DETAIL, copy::GOOGLE_ON_REMOVED_BEFORE_DETAIL] {
        let (_, risk) = text.split_once("\n\n").expect("two paragraphs");
        assert!(risk.starts_with("If you remove this phone's screen lock") && !risk.contains("\n"), "{text}");
    }
    // An erase promises no removal that may not happen.
    let (what, then) = copy::USE_DIFFERENT_KEY_GOOGLE_ADDS.split_once("\n\n").expect("two paragraphs");
    for part in ["if it can", "the online copy goes with the phone's next backup", "can't read stays", "so does the copy of a saved key that doesn't open"] {
        assert!(what.contains(part), "{part}: {what}");
    }
    assert!(what.starts_with("Keep Graffito installed until Welcome"));
    assert_eq!(then, "Your notes and funds stay on the chain. Import the same key to get them back.");
    // The restore turns it on too: a short line that names the page which has the rest.
    assert!(copy::RESTORE_KEEPS_BACKUP.contains("stays on. See Settings"));
    // What an answer removes is the first thing read.
    assert!(copy::GOOGLE_ASK_BODY_COPY_THERE.starts_with("No thanks removes the copy that is already there.\n\n"));
    assert_eq!(copy::GOOGLE_ASK_BODY_COPY_THERE.split_once("\n\n").unwrap().1, copy::GOOGLE_ASK_BODY);
}

// ---- after a panic ----

/// The key is stored and then something panics: Welcome says so, and the door opens the
/// wallet in the same process. After a restore, a create and an import.
#[test]
fn a_panic_after_the_store_leaves_a_way_on() {
    for (what, at) in [("restore", "stored"), ("restore", "bound"), ("create", "stored"), ("import", "bound")] {
        let case = format!("{what} {at}");
        let (mut p, mem) = Phone::real(None, BackupFields::default());
        if what == "restore" {
            mem.put(&record(X), true);
        }
        p.probe();
        at_store(move |when| if when == at { panic!("after the store") });
        let text = match what {
            "restore" => {
                p.continue_with_saved();
                assert!(p.waits());
                p.tap(UiAction::ConfirmRestore(NET.as_str().into(), "0".into()));
                X.to_string()
            }
            "create" => p.create().to_string(),
            _ => {
                p.import(X);
                X.to_string()
            }
        };
        AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
        assert_eq!(p.saved().as_deref(), Some(text.as_str()), "{case}");
        assert!(p.st.ident.is_none() && !p.waits() && p.st.keys.pending_mnemonic.is_none(), "{case}");
        let v = &p.st.view;
        assert_eq!((v.ui.screen, v.ui.status.as_str()), (Route::Onboarding, copy::stored_not_opened()), "{case}");
        assert!(v.onboarding.saved_key_present && !v.onboarding.saved_key_from_backup, "{case}");
        assert!(v.import_key.import_text.is_empty() && !v.ui.show_restore_from_backup, "{case}");
        p.continue_with_saved_only();
        assert!(p.st.ident.is_some(), "{case}: {}", p.st.view.ui.status);
        assert_eq!(p.fields().key_backup_id, Some(id(&text)), "{case}");
    }
}
