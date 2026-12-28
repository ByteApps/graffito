//! Block Store in memory, for tests of this crate and of the shell, with the ways
//! it was seen to misbehave (`docs/plans/android-cloud-backup.md`, sections 1 and
//! 7). It refuses calls the way Kotlin's `BlockStoreCore` does while a store is
//! held, so that a test of the shell meets the same rule. When the real one reads
//! the array it is given cannot be shown here: `BlockStoreCoreTest.kt` and
//! `BlockStoreBridgeTest.kt` do.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use zeroize::Zeroizing;

use super::backup_record::{peek_record, tombstone, Peek};
use super::backup_state::LateStore;
use super::block_store::{BlockStoreCalls, CallError};

/// How the next store goes, once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StoreMode {
    /// At once, and it says so.
    Well,
    /// No answer in time; it ends after `after` more calls that reach Block Store,
    /// or with [`MemBlockStore::settle`]. It lands then if it `lands`, and `end` is
    /// its late answer. A restart does not stop it.
    Late { after: u32, lands: bool, end: Result<(), CallError> },
    /// Never answered. `read_frees`: until the process makes one read.
    Never { read_frees: bool },
    /// An error, although it may have landed.
    Error { error: CallError, lands: bool },
    /// It says OK and holds something else.
    Wrong(&'static [u8]),
}

/// A call that reached Block Store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemCall {
    EndToEnd,
    Peek,
    Read,
    /// The read of a compare.
    Compare,
    /// The unseen read while a store is held.
    Discarded,
    Store { cloud: bool, tombstone: bool },
}

struct Entry {
    bytes: Zeroizing<Vec<u8>>,
    cloud: bool,
}

struct Waiting {
    entry: Entry,
    after: Option<u32>,
    read_frees: bool,
    lands: bool,
    end: Result<(), CallError>,
}

struct Inner {
    play_services: bool,
    screen_lock: Result<bool, CallError>,
    end_to_end: Result<bool, CallError>,
    entry: Option<Entry>,
    /// Before the last store that landed.
    before: Option<Option<Entry>>,
    stores: VecDeque<StoreMode>,
    reads: VecDeque<CallError>,
    /// In call order, which is the order they land in.
    waiting: VecDeque<Waiting>,
    /// Whether this process waits for the last of `waiting`.
    held: bool,
    /// Whether an unseen read is unanswered.
    discarding: bool,
    keep_discarded: bool,
    late: LateStore,
    calls: Vec<MemCall>,
}

/// A handle; its clones share one store.
#[derive(Clone)]
pub struct MemBlockStore(Arc<Mutex<Inner>>);

impl Default for MemBlockStore {
    fn default() -> Self {
        Self::new()
    }
}

impl MemBlockStore {
    /// Empty, with everything there: [`super::CloudAvailability::Available`].
    pub fn new() -> Self {
        MemBlockStore(Arc::new(Mutex::new(Inner {
            play_services: true,
            screen_lock: Ok(true),
            end_to_end: Ok(true),
            entry: None,
            before: None,
            stores: VecDeque::new(),
            reads: VecDeque::new(),
            waiting: VecDeque::new(),
            held: false,
            discarding: false,
            keep_discarded: false,
            late: LateStore::None,
            calls: Vec::new(),
        })))
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn set_play_services(&self, there: bool) {
        self.inner().play_services = there;
    }

    pub fn set_screen_lock(&self, set: Result<bool, CallError>) {
        self.inner().screen_lock = set;
    }

    pub fn set_end_to_end(&self, answer: Result<bool, CallError>) {
        self.inner().end_to_end = answer;
    }

    pub fn next_store(&self, mode: StoreMode) {
        self.inner().stores.push_back(mode);
    }

    /// The next read, compare or peek fails like this. (The array of one that is
    /// only late never reaches anybody.)
    pub fn next_read_fails(&self, error: CallError) {
        self.inner().reads.push_back(error);
    }

    /// From now on an unseen read stays unanswered.
    pub fn keep_discarded_reads(&self) {
        self.inner().keep_discarded = true;
    }

    /// The bytes and the cloud flag of the entry.
    pub fn entry(&self) -> Option<(Vec<u8>, bool)> {
        self.inner().entry.as_ref().map(|e| (e.bytes.to_vec(), e.cloud))
    }

    /// Put these bytes there, as a restore, another build or a very late store of
    /// an earlier process would. Not a call.
    pub fn put(&self, bytes: &[u8], cloud: bool) {
        self.inner().land(Entry { bytes: Zeroizing::new(bytes.to_vec()), cloud });
    }

    pub fn empty(&self) {
        self.inner().entry = None;
    }

    /// Everything unanswered ends now, in order.
    pub fn settle(&self) {
        let mut i = self.inner();
        while !i.waiting.is_empty() {
            i.end_first();
        }
    }

    /// The app process ends: nothing is held in the next one, and what was sent may
    /// still land there.
    pub fn restart(&self) {
        let mut i = self.inner();
        i.held = false;
        i.discarding = false;
        i.late = LateStore::None;
    }

    /// The whole phone crashes: the last store that landed is taken back, also when
    /// it had been read back.
    pub fn crash_of_the_phone(&self) {
        let mut i = self.inner();
        if let Some(before) = i.before.take() {
            i.entry = before;
        }
        i.waiting.clear();
        drop(i);
        self.restart();
    }

    /// The calls since the last time, and forget them.
    pub fn take_calls(&self) -> Vec<MemCall> {
        std::mem::take(&mut self.inner().calls)
    }

    /// How many of `calls` were stores.
    pub fn stores(calls: &[MemCall]) -> usize {
        calls.iter().filter(|c| matches!(c, MemCall::Store { .. })).count()
    }
}

impl Inner {
    fn land(&mut self, entry: Entry) {
        self.before = Some(self.entry.replace(entry));
    }

    fn end_first(&mut self) {
        let Some(w) = self.waiting.pop_front() else { return };
        if w.lands {
            self.land(w.entry);
        }
        if self.held && self.waiting.is_empty() {
            self.held = false;
            self.late = LateStore::Ended { well: w.end.is_ok() };
        }
    }

    /// What Kotlin's `BlockStoreCore` refuses without a call.
    fn refused(&self) -> Result<(), CallError> {
        match (self.held, self.play_services) {
            (true, _) => Err(CallError::Held),
            (_, false) => Err(CallError::NoPlayServices),
            _ => Ok(()),
        }
    }

    /// A call reached Block Store, after which the first unanswered store may end.
    fn made(&mut self, call: MemCall) {
        self.calls.push(call);
        let read = !matches!(call, MemCall::Store { .. } | MemCall::EndToEnd);
        if let Some(first) = self.waiting.front_mut() {
            let ends = match &mut first.after {
                Some(after) => {
                    *after = after.saturating_sub(1);
                    *after == 0
                }
                None => first.read_frees && read,
            };
            if ends {
                self.end_first();
            }
        }
    }

    fn reads(&mut self, call: MemCall) -> Result<Option<&Entry>, CallError> {
        self.refused()?;
        let failed = self.reads.pop_front();
        self.made(call);
        match failed {
            Some(e) => Err(e),
            None => Ok(self.entry.as_ref()),
        }
    }
}

impl BlockStoreCalls for MemBlockStore {
    fn screen_lock(&self) -> Result<bool, CallError> {
        let i = self.inner();
        i.refused()?;
        i.screen_lock
    }

    fn end_to_end(&self) -> Result<bool, CallError> {
        let mut i = self.inner();
        i.refused()?;
        i.made(MemCall::EndToEnd);
        i.end_to_end
    }

    fn peek(&self) -> Result<Peek, CallError> {
        Ok(self.inner().reads(MemCall::Peek)?.map_or(Peek::None, |e| peek_record(&e.bytes)))
    }

    fn holds(&self, expected: Zeroizing<Vec<u8>>) -> Result<bool, CallError> {
        Ok(self.inner().reads(MemCall::Compare)?.is_some_and(|e| *e.bytes == *expected))
    }

    fn read(&self) -> Result<Option<Zeroizing<Vec<u8>>>, CallError> {
        Ok(self.inner().reads(MemCall::Read)?.map(|e| e.bytes.clone()))
    }

    fn store(&self, record: Zeroizing<Vec<u8>>, cloud: bool) -> Result<(), CallError> {
        let mut i = self.inner();
        i.refused()?;
        let mode = i.stores.pop_front().unwrap_or(StoreMode::Well);
        let call = MemCall::Store { cloud, tombstone: *record == *tombstone() };
        let entry = Entry { bytes: record, cloud };
        i.calls.push(call);
        i.late = LateStore::None;
        // Stores land in the order they were sent: an answered one shows that
        // those before it are over.
        if !matches!(mode, StoreMode::Late { .. } | StoreMode::Never { .. }) {
            while !i.waiting.is_empty() {
                i.end_first();
            }
        }
        let (after, read_frees, lands, end) = match mode {
            StoreMode::Well => {
                i.land(entry);
                return Ok(());
            }
            StoreMode::Wrong(bytes) => {
                i.land(Entry { bytes: Zeroizing::new(bytes.to_vec()), cloud });
                return Ok(());
            }
            StoreMode::Error { error, lands } => {
                if lands {
                    i.land(entry);
                }
                return Err(error);
            }
            StoreMode::Late { after, lands, end } => (Some(after), false, lands, end),
            StoreMode::Never { read_frees } => (None, read_frees, read_frees, Ok(())),
        };
        i.waiting.push_back(Waiting { entry, after, read_frees, lands, end });
        i.held = true;
        i.late = LateStore::Pending;
        Err(CallError::TimedOut)
    }

    fn late_store(&self) -> LateStore {
        self.inner().late
    }

    fn nudge(&self) {
        let mut i = self.inner();
        if !i.held || i.discarding || !i.play_services {
            return;
        }
        i.discarding = i.keep_discarded;
        i.made(MemCall::Discarded);
    }
}
