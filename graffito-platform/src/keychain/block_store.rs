//! Writing, clearing and reading the one Block Store entry
//! (`docs/plans/android-cloud-backup.md`, sections 2, 3 and 5), over a
//! [`BlockStoreCalls`] that makes the calls: Kotlin's `BlockStoreBridge` on
//! Android, [`super::block_store_mem`] in tests. No policy: when to write or to
//! clear is the shell's.
//!
//! - A write and a clear are ONE store each, then one read-back of the exact bytes.
//! - A record is replaced only if it is this key's own, damaged, the tombstone, or
//!   one the user agreed to replace.
//! - A clear for this phone's own key opens the saved key right before its store.
//! - A store without an answer is held by the calls, which then refuse everything
//!   else, so no store can land after a later one of the same process.
//! - Key text comes back from one function alone, [`BlockStore::read_verified`].
//! - No id, length or byte of a record is logged or named in an error.

use std::sync::{Mutex, PoisonError};

use zeroize::Zeroizing;

use super::backup_record::{key_record, key_text, tombstone, BackupId, Peek};
use super::backup_state::{
    BackupClear, BackupEntryState, BackupStamp, BackupWrite, ClearFor, CloudAvailability, LateStore,
    BACKUP_DAMAGED, BACKUP_NO_ANSWER,
};

/// The cloud flag of a key record.
const RECORD_TO_CLOUD: bool = true;
/// The cloud flag of the tombstone. On a real phone a tombstone stored without it
/// took the old copy out of the restore, as one with it and `deleteBytes` did, and a
/// later record with the flag came back.
const TOMBSTONE_TO_CLOUD: bool = false;

/// Why a call gave no result. Built from status codes, never from the text of an
/// exception.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallError {
    /// No answer in time. A store is held from then on.
    TimedOut,
    /// Not made: a store is still held.
    Held,
    /// Not made: there are no Play services, or no bridge to them.
    NoPlayServices,
    /// `FEATURE_NOT_SUPPORTED` (40002), which can pass within a minute.
    NotSupported,
    /// Status 20: the connection was lost during the call.
    Suspended,
    /// Any other error, with its status code if it had one.
    Failed(Option<i32>),
}

/// The calls to Block Store, each for the one entry. All of them block, for at most
/// about ten seconds, and refuse the main thread.
pub trait BlockStoreCalls: Send + Sync {
    /// `isDeviceSecure()`: is a screen lock set?
    fn screen_lock(&self) -> Result<bool, CallError>;
    fn end_to_end(&self) -> Result<bool, CallError>;
    /// Reads the entry and says what it is; the bytes are wiped where they were read.
    fn peek(&self) -> Result<Peek, CallError>;
    /// Reads the entry and compares it there; both arrays are wiped.
    fn holds(&self, expected: Zeroizing<Vec<u8>>) -> Result<bool, CallError>;
    fn read(&self) -> Result<Option<Zeroizing<Vec<u8>>>, CallError>;
    fn store(&self, record: Zeroizing<Vec<u8>>, cloud: bool) -> Result<(), CallError>;
    fn late_store(&self) -> LateStore;
    /// While a store is held: one read whose bytes are wiped unseen, because in one
    /// run a held store ended only when the process made another call. Never a
    /// second one while one is unanswered. Does not wait.
    fn nudge(&self);
}

pub struct BlockStore {
    calls: Box<dyn BlockStoreCalls>,
    /// One job at a time, each with all of its calls.
    job: Mutex<()>,
}

impl BlockStore {
    pub fn new(calls: Box<dyn BlockStoreCalls>) -> Self {
        BlockStore { calls, job: Mutex::new(()) }
    }

    fn turn(&self) -> std::sync::MutexGuard<'_, ()> {
        self.job.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn availability(&self) -> CloudAvailability {
        if self.calls.late_store() == LateStore::Pending {
            self.calls.nudge();
            return CloudAvailability::Unknown;
        }
        match self.calls.screen_lock() {
            Ok(false) => CloudAvailability::NoScreenLock,
            Ok(true) => match self.calls.end_to_end() {
                Ok(true) => CloudAvailability::Available,
                Ok(false) => CloudAvailability::NotReady,
                Err(e) => without_answer(e),
            },
            Err(e) => without_answer(e),
        }
    }

    fn entry(&self) -> Result<BackupEntryState, CallError> {
        self.calls.peek().map(|peek| match peek {
            Peek::None => BackupEntryState::None,
            Peek::Key(id) => BackupEntryState::Live(id),
            Peek::Cleared => BackupEntryState::Cleared,
            Peek::Damaged => BackupEntryState::Damaged,
            Peek::Foreign(token) => BackupEntryState::Foreign(token),
        })
    }

    /// The checks, without a read of the entry: what the last read found stays.
    pub fn probe_availability(&self, before: BackupStamp) -> BackupStamp {
        let _turn = self.turn();
        BackupStamp { availability: self.availability(), state: before.state, fresh: true }
    }

    /// The checks and one read of the entry, which does not wait for what they say.
    pub fn probe(&self) -> BackupStamp {
        let _turn = self.turn();
        self.stamp(self.availability())
    }

    fn stamp(&self, availability: CloudAvailability) -> BackupStamp {
        match self.entry() {
            Ok(state) => BackupStamp { availability, state, fresh: true },
            Err(e) => BackupStamp { availability: without_answer(e), state: BackupEntryState::Unread, fresh: true },
        }
    }

    /// Store the record of `material`, with the cloud flag on, and read it back.
    /// Sent only while [`CloudAvailability::Available`], asked anew here. Another
    /// key's or a foreign record is replaced only if it is `ack_replace` or in
    /// `removed`. `wanted` is asked as the last thing before the store: the checks
    /// take seconds, and the user may have decided otherwise. The stamp is what is
    /// known of the entry afterwards.
    pub fn write(
        &self,
        material: &str,
        ack_replace: Option<BackupId>,
        removed: &[BackupId],
        wanted: impl FnOnce() -> bool,
    ) -> (BackupWrite, BackupStamp) {
        let _turn = self.turn();
        let (did, stamp) = self.write_now(material, ack_replace, removed, wanted);
        eprintln!("cb: cloud-backup write {} entry={}", word(did), entry_word(stamp.state));
        (did, stamp)
    }

    fn write_now(
        &self,
        material: &str,
        ack_replace: Option<BackupId>,
        removed: &[BackupId],
        wanted: impl FnOnce() -> bool,
    ) -> (BackupWrite, BackupStamp) {
        let availability = self.availability();
        let now = self.stamp(availability);
        if now.availability != CloudAvailability::Available {
            return (BackupWrite::NotNow(now.availability), now);
        }
        let Some((id, record)) = key_record(material) else { return (BackupWrite::NotAKeyText, now) };
        match now.state {
            BackupEntryState::Live(other) | BackupEntryState::Foreign(other)
                if other != id && ack_replace != Some(other) && !removed.contains(&other) =>
            {
                return (BackupWrite::OtherRecord(other), now);
            }
            BackupEntryState::Unread | BackupEntryState::Synced => {
                return (BackupWrite::NotNow(CloudAvailability::Unknown), now)
            }
            _ => {}
        }
        if !wanted() {
            return (BackupWrite::Overtaken, now);
        }
        let sent = self.calls.store(record.clone(), RECORD_TO_CLOUD);
        match self.after_store(sent, record, BackupEntryState::Live(id), availability) {
            (Ended::ReadBack, stamp) => (BackupWrite::Stored, stamp),
            (Ended::NotReadBack, stamp) => (BackupWrite::NotReadBack, stamp),
            (Ended::Pending, stamp) => (BackupWrite::Pending, stamp),
            (Ended::Unsettled, stamp) => (BackupWrite::Unsettled, stamp),
            (Ended::NotNow(a), stamp) => (BackupWrite::NotNow(a), stamp),
            (Ended::Failed(code), stamp) => (BackupWrite::Failed(code), stamp),
        }
    }

    /// Store the tombstone over the record `target` names, and read it back.
    /// Nothing is sent when the entry is not that record. A damaged entry counts
    /// for this phone's own key alone. `anyway`: also over no entry and over a
    /// tombstone, for a store an earlier process may have left behind. `own_key`
    /// opens the saved key of this phone and says whether it is `target`; it runs
    /// for its own key only, right before the store. `wanted`: as for a write.
    /// [`ClearFor::LockGone`] sends nothing unless the check made here finds no
    /// screen lock.
    pub fn clear(
        &self,
        target: BackupId,
        why: ClearFor,
        anyway: bool,
        own_key: impl FnOnce() -> bool,
        wanted: impl FnOnce() -> bool,
    ) -> (BackupClear, BackupStamp) {
        let _turn = self.turn();
        let (did, stamp) = self.clear_now(target, why, anyway, own_key, wanted);
        eprintln!("cb: cloud-backup clear {} entry={}", clear_word(did), entry_word(stamp.state));
        (did, stamp)
    }

    fn clear_now(
        &self,
        target: BackupId,
        why: ClearFor,
        anyway: bool,
        own_key: impl FnOnce() -> bool,
        wanted: impl FnOnce() -> bool,
    ) -> (BackupClear, BackupStamp) {
        let availability = self.availability();
        let now = self.stamp(availability);
        if !now.availability.answered() {
            return (BackupClear::NotNow(now.availability), now);
        }
        if why == ClearFor::LockGone && now.availability != CloudAvailability::NoScreenLock {
            return (BackupClear::NotNow(now.availability), now);
        }
        let meant = match now.state {
            BackupEntryState::Live(id) | BackupEntryState::Foreign(id) => id == target,
            BackupEntryState::Damaged => why.own_key(),
            BackupEntryState::None | BackupEntryState::Cleared => anyway,
            BackupEntryState::Unread | BackupEntryState::Synced => false,
        };
        if !meant {
            return (BackupClear::NothingToClear, now);
        }
        if why.own_key() && !own_key() {
            return (BackupClear::OwnKeyNotOpen, now);
        }
        if !wanted() {
            return (BackupClear::Overtaken, now);
        }
        let sent = self.send_tombstone();
        match self.after_store(sent, tombstone(), BackupEntryState::Cleared, availability) {
            (Ended::ReadBack, stamp) => (BackupClear::Cleared, stamp),
            (Ended::NotReadBack, stamp) => (BackupClear::NotReadBack, stamp),
            (Ended::Pending, stamp) => (BackupClear::Pending, stamp),
            (Ended::Unsettled, stamp) => (BackupClear::Unsettled, stamp),
            (Ended::NotNow(a), stamp) => (BackupClear::NotNow(a), stamp),
            (Ended::Failed(code), stamp) => (BackupClear::Failed(code), stamp),
        }
    }

    fn send_tombstone(&self) -> Result<(), CallError> {
        self.calls.store(tombstone(), TOMBSTONE_TO_CLOUD)
    }

    /// The read after a store, also after one that returned an error: it says what
    /// the entry holds, never what was meant to be there.
    fn after_store(
        &self,
        sent: Result<(), CallError>,
        meant: Zeroizing<Vec<u8>>,
        meant_state: BackupEntryState,
        availability: CloudAvailability,
    ) -> (Ended, BackupStamp) {
        let error = match sent {
            Ok(()) => {
                return match self.calls.holds(meant) {
                    Ok(true) => (Ended::ReadBack, BackupStamp { availability, state: meant_state, fresh: true }),
                    Ok(false) => (Ended::NotReadBack, self.stamp(availability)),
                    Err(e) => {
                        let unread = BackupStamp { availability: without_answer(e), state: BackupEntryState::Unread, fresh: true };
                        (Ended::NotReadBack, unread)
                    }
                }
            }
            Err(e) => e,
        };
        match error {
            // Held: no read can be made, and none would show what is still to land.
            CallError::TimedOut | CallError::Held => {
                let unread = BackupStamp { availability: CloudAvailability::Unknown, state: BackupEntryState::Unread, fresh: true };
                (Ended::Pending, unread)
            }
            CallError::Suspended => (Ended::Unsettled, self.stamp(availability)),
            CallError::NoPlayServices | CallError::NotSupported => {
                let availability = without_answer(error);
                (Ended::NotNow(availability), self.stamp(availability))
            }
            CallError::Failed(code) => (Ended::Failed(code), self.stamp(availability)),
        }
    }

    /// The key text of the record, for a restore the user asked for and has
    /// confirmed to the phone (`presence_gate`). One read. The id is computed anew
    /// from the text; a record that is not whole, the tombstone, a foreign one or
    /// none at all is [`BACKUP_DAMAGED`]. `Ok(None)`: the user has removed this
    /// record, so it is not handed out. Stores nothing.
    pub fn read_verified(&self, removed: &[BackupId]) -> Result<Option<Zeroizing<String>>, String> {
        let _turn = self.turn();
        let record = self.calls.read().map_err(|_| BACKUP_NO_ANSWER)?.ok_or(BACKUP_DAMAGED)?;
        let (id, text) = key_text(record).ok_or(BACKUP_DAMAGED)?;
        Ok((!removed.contains(&id)).then_some(text))
    }

    pub fn late_store(&self) -> LateStore {
        self.calls.late_store()
    }
}

/// What a store came to, for a write and a clear alike.
enum Ended {
    ReadBack,
    NotReadBack,
    Pending,
    Unsettled,
    NotNow(CloudAvailability),
    Failed(Option<i32>),
}

/// A call without a result says nothing about the phone, except that the service is
/// not there.
fn without_answer(e: CallError) -> CloudAvailability {
    match e {
        CallError::NoPlayServices => CloudAvailability::NoPlayServices,
        _ => CloudAvailability::Unknown,
    }
}

/// The words of the log lines: no id, no length.
fn word(did: BackupWrite) -> &'static str {
    match did {
        BackupWrite::Stored => "stored",
        BackupWrite::NotNow(a) => a.as_str(),
        BackupWrite::OtherRecord(_) => "other-record",
        BackupWrite::NotAKeyText => "not-a-key-text",
        BackupWrite::Overtaken => "overtaken",
        BackupWrite::NotReadBack => "not-read-back",
        BackupWrite::Pending => "pending",
        BackupWrite::Unsettled => "unsettled",
        BackupWrite::Failed(_) => "failed",
    }
}

fn clear_word(did: BackupClear) -> &'static str {
    match did {
        BackupClear::Cleared => "cleared",
        BackupClear::NothingToClear => "nothing",
        BackupClear::OwnKeyNotOpen => "own-key-not-open",
        BackupClear::Overtaken => "overtaken",
        BackupClear::NotNow(a) => a.as_str(),
        BackupClear::NotReadBack => "not-read-back",
        BackupClear::Pending => "pending",
        BackupClear::Unsettled => "unsettled",
        BackupClear::Failed(_) => "failed",
    }
}

fn entry_word(state: BackupEntryState) -> &'static str {
    match state {
        BackupEntryState::Unread => "unread",
        BackupEntryState::None => "none",
        BackupEntryState::Live(_) => "key",
        BackupEntryState::Foreign(_) => "foreign",
        BackupEntryState::Cleared => "cleared",
        BackupEntryState::Damaged => "damaged",
        BackupEntryState::Synced => "synced",
    }
}
