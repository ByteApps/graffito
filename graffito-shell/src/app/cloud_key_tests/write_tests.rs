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

    fn erase(&mut self) {
        self.tap(UiAction::OpenResetConfirm);
        assert!(self.st.view.ui.show_reset_confirm);
        self.tap(ModalsAction::ResetIdentity);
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
    for state in [Entry::None, Entry::Cleared, Entry::Damaged] {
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

/// Another build writes over every store: it gives up, and says it is not on.
#[test]
fn a_store_that_never_reads_back_is_given_up() {
    let (mut p, mem) = Phone::open(X, on(X), |mem| {
        for _ in 0..9 {
            mem.next_store(StoreMode::Wrong(b"graffito-backup-v1\nid="));
        }
    });
    for _ in 0..6 {
        p.resume();
    }
    assert_eq!(stores(&mem).len(), 3);
    assert_eq!((p.note(), p.st.view.ui.icloud_backup), (copy::GOOGLE_NOTHING_FOUND, false));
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

// ---- the erase ----

/// "Use a different key…" removes the copy too, says so until it is gone, and offers
/// the key no more.
#[test]
fn an_erase_removes_the_copy() {
    for availability in [Available, NotReady, NoScreenLock] {
        let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
        assert!(p.st.backup_may_hold_this_key());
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

/// What must be remembered cannot be saved: nothing is deleted, and a line says so.
#[test]
fn an_erase_that_cannot_be_saved_does_not_start() {
    let (mut p, mem) = Phone::open(X, on(X), |mem| mem.put(&record(X), true));
    Phone::no_more_saves(&p.dir);
    p.erase();
    p.work();
    assert_eq!(p.saved().as_deref(), Some(X));
    assert!(p.st.ident.is_some() && holds(&mem, X));
    assert_eq!(p.st.view.ui.status, copy::ERASE_NOT_STARTED);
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
    assert!(p.st.give_up_backup_key());
    assert_eq!(p.fields(), BackupFields::default());
}

/// What the question before the erase has to ask.
#[test]
fn whether_a_copy_can_be_there() {
    let (mut p, _mem) = Phone::open(X, on(X), |_| ());
    for (entry, may) in [(Entry::Unread, true), (Entry::Live(id(X)), true), (Entry::Live(id(Y)), false), (Entry::Cleared, false), (Entry::None, false)] {
        p.backup.set(stamp(NoPlayServices, entry));
        assert_eq!(p.st.backup_may_hold_this_key(), may, "{entry:?}");
    }
    p.st.view.onboarding.key_lost = true;
    p.backup.set(stamp(Available, Entry::Live(id(X))));
    assert!(!p.st.backup_may_hold_this_key());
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
        assert_eq!((v.ui.screen, v.ui.status.as_str()), (Route::Onboarding, copy::RESTORE_STORED_NOT_OPENED), "{case}");
        assert!(v.onboarding.saved_key_present && !v.onboarding.saved_key_from_backup, "{case}");
        assert!(v.import_key.import_text.is_empty() && !v.ui.show_restore_from_backup, "{case}");
        p.continue_with_saved_only();
        assert!(p.st.ident.is_some(), "{case}: {}", p.st.view.ui.status);
        assert_eq!(p.fields().key_backup_id, Some(id(&text)), "{case}");
    }
}
