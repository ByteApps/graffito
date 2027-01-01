//! The files of the notebooks of the new note format, one set for each network and phrase
//! (`fp8` is the phrase's fingerprint, [`crate::identity::index_fp8`]):
//!
//! | File | Holds | Read | OS backup |
//! |---|---|---|---|
//! | `nbk-index-<net>-<fp8>.json` | the list: number, name, archived, last balance and count | while locked | yes |
//! | `nbk-local/nbk-book-<net>-<fp8>-<n>.json` | [`Book`]: addresses, own cards, which own steps and cards were final and what they spend, the highest blocks that servers named, cards that are gone, proof setting, journal, what was lost, marks | unlocked | no: an old copy could name an old card |
//! | `nbk-local/nbk-scan-<net>-<fp8>-<n>.json` | [`NotebookScan`] | while locked | no |
//! | `nbk-local/nbk-cards-<net>-<fp8>.json` | [`Contacts`]: names, every card held, what was compared | unlocked | no |
//! | `nbk-local/nbk.lock` | nothing: who holds it may write | | no |
//!
//! The folder `nbk-local` as a whole is kept out of the backup, and with it every unfinished
//! file and every one that was set aside. Whoever erases the wallet removes the folder.
//!
//! No key, phrase, password or opened private text is in any of them.
//!
//! **What protects a file.** Nothing here is encrypted: who can read a book sees which
//! addresses are used, the names of the own cards, the journal and the marks. The book is
//! AUTHENTICATED, with a key from the phrase that is never saved ([`NotebookKeys`]). Its
//! first line is `graffito-book <version> <mac>`, and the MAC covers the network, the
//! fingerprint, the number, the kind of file, the version and all that follows. It is checked
//! before anything else is read. So nobody without the phrase can change a book or put that
//! of another notebook in its place. An OLDER book of the same notebook passes: only a
//! search of the chain finds that. This line stays the same in every later version, or an
//! older app would take the book for a damaged one. The contacts are authenticated in the same
//! way, with the key of notebook 0 and a kind of their own. The index and the scan are read
//! without the phrase, so they are not authenticated.
//!
//! **Reading** says one of four things: there is no file, it is good, a newer version of the
//! app wrote it (it stays as it is, byte for byte), or it cannot be read. That last file is
//! renamed to `….aside-1`, `-2` and so on, never deleted and never written over. A disk that
//! does not answer is an error and changes nothing.
//!
//! **Writing** replaces the whole file at once ([`write_atomic`]), and only if it still is
//! what this program read or wrote last: a second writer gets [`StoreError::Changed`] and
//! reads again. From that look to the end of the write a lock is held, against other threads
//! and, where the system has file locks, other processes. Rust has none on Android, where the
//! app is one process. Who does not get it soon gets [`StoreError::Busy`]. After ANY other
//! error of a write it is not known which of the two versions is on the disk; both are whole.
//! The one in memory stays the old one. Before a book is written, the reader of the next start
//! reads those bytes. If it would refuse them, nothing is written ([`StoreError::Refused`]).
//!
//! **A book is new or restored.** Only [`Files::new_notebook`] starts one without a search,
//! only with [`NeverUsed`], and only for a number that is in no index and has left no file.
//! If the book of a notebook is missing
//! or was set aside, [`Files::open_book`] gives a [`Restoring`], which gives no address
//! until there is a scan and the own cards of it.
//!
//! **Sending.** [`Book::reserve`] first. After the person confirmed, [`Book::save_send`]
//! writes everything in one step and then gives the bytes; there is no other way to them.
//!
//! **At start,** or after a stop at any place of this:
//!
//! - a reservation that is still pending belongs to a transaction whose bytes nobody got. It
//!   is dropped when the book is opened;
//! - for each [`Book::journal`] entry the caller asks the server and says so with
//!   [`Book::answer`]. Until the server knows the transaction it is not sure that it was
//!   sent ([`Book::not_sure`]), and [`Book::save_send`] takes nothing but a transaction that
//!   spends the same coins again. So only one of the two can ever get into a block, and
//!   nobody is paid twice;
//! - what turned out not to get into a block is in [`Book::lost`], from the same write that takes
//!   it out of the journal. Nothing else is sent until the person has seen it ([`Book::told`]),
//!   and it stays there after that, for the question before the next payment, until the person
//!   has said yes to one ([`Agreed::lost`]) or the server has it after all;
//! - what never gets an answer can be given up by the person ([`Book::give_up`]);
//! - what was sent is not sent again from here: the journal has it without its signatures.
//!
//! **What this does not prevent.** A transaction can wait at other servers while the one that
//! is asked does not see it. If the journal is lost as well, nothing here knows of it any
//! more: its change address counts as free again, and if the person writes the payment again
//! from other coins, both can arrive and it is paid TWICE. So before a payment is made again
//! after a restore, or while it is in [`Book::lost`], the screen says that the earlier one may
//! still arrive.
//!
//! No error and no `Debug` here shows an address, a name, a text or a path.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{File, TryLockError};
use std::io::ErrorKind;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bitcoin::hashes::{hash160, Hash};
use notes_core::note_format::card::CardHash;
use notes_core::note_format::card_record::{CardRecord, Present, SavedCardsError, WrittenCards, SAVED_CARDS_VERSION};
use notes_core::note_format::own_cards::{AfterRestore, OwnCard, OwnCards};
use notes_core::note_format::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use notes_core::note_format::shape::classify;
use notes_core::note_format::signed::Signed;
use notes_core::Network;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::chain::places::{txid_from_hex, txid_hex};
use crate::notebook_account::{
    AddressBook, History, Notebook, Reservation, Settle, BOOK_VERSION as ADDRESSES_VERSION, CHANGE, RECEIVE,
};
use crate::notebook_confirm::{Facts, Role, What, HIGH_FEE_PER_KVB};
use crate::notebook_keys::{BookKey, NotebookKeys};
use crate::notebook_scan::{FullScan, NeverUsed, NotebookScan, SCAN_VERSION};
use crate::notebook_state::{lacking, GoesOn, NoAnswer};
use crate::secret_file::write_atomic;
use crate::Error;

#[path = "notebook_contacts.rs"]
mod contacts;
pub use contacts::{clean_contact_name, Contacts, ContactsKey, CONTACTS_VERSION, MAX_CONTACT_NAME};

/// The versions of the index and of the book that this code reads and writes. A change of
/// any part of a file that an older app must not drop needs a new one.
pub const INDEX_VERSION: u64 = 1;
pub const BOOK_VERSION: u64 = 1;

/// From this many confirmations on a transaction counts as final.
pub const FINAL: u32 = 6;

const LOCAL: &str = "nbk-local";
const LOCK: &str = "nbk.lock";
/// How long a reader or writer waits for the lock.
const PATIENCE: Duration = Duration::from_secs(2);

const BOOK_MARK: &str = "graffito-book ";
const BOOK_KIND: &str = "nbk-book";

/// The transactions of [`StoreError::NotShown`]. `Debug` shows how many.
#[derive(Clone, PartialEq, Eq)]
pub struct NotShown(pub Vec<Txid>);

impl core::fmt::Debug for NotShown {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "NotShown({})", self.0.len())
    }
}

/// Why something was not done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The disk refused, or did not answer.
    Disk(ErrorKind),
    /// Somebody else has the files. Nothing was written; it can be tried again.
    Busy,
    /// The folder of the books could not be kept out of the backup of the system.
    Backup(ErrorKind),
    /// The file is no longer the one that was read: read it again.
    Changed,
    /// The [`Gate`] of the files is shut. Nothing was read or written.
    Shut,
    /// It is not sure whether an earlier transaction of this notebook was sent
    /// ([`Book::not_sure`]). Nothing else is sent before that is known.
    Waits,
    /// The person has not been told yet what was lost ([`Book::lost`], [`Book::told`]).
    TellFirst,
    /// The person was told of something that was lost and would be paid beside, and has not said yes
    /// to this payment beside it, or their yes is about something else than what is lost now
    /// ([`Agreed::lost`]).
    LostNotAgreed,
    /// The fee is at least [`HIGH_FEE_PER_KVB`], and the person has not said yes to it for this very
    /// transaction ([`Agreed::high_fee`]).
    HighFeeNotAgreed,
    /// From [`Book::answer`]: these had an [`Answer::Never`] or [`Answer::CoinNeverMade`] whose
    /// bytes do not show it. All other answers ARE applied and saved.
    NotShown(NotShown),
    /// The caller mixed something up.
    Refused(&'static str),
    /// From the address book.
    Addresses(Error),
}

impl core::fmt::Display for StoreError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            StoreError::Disk(kind) => write!(f, "a notebook file: {kind}"),
            StoreError::Busy => f.write_str("the notebook files are in use"),
            StoreError::Backup(kind) => write!(f, "the notebook files are not kept out of the backup: {kind}"),
            StoreError::Changed => f.write_str("the notebook file was changed meanwhile"),
            StoreError::Shut => f.write_str("the notebook files are closed"),
            StoreError::Waits => f.write_str("it is not known whether an earlier transaction was sent"),
            StoreError::Refused(why) => f.write_str(why),
            StoreError::TellFirst => f.write_str("first see which earlier transactions may not have been sent"),
            StoreError::LostNotAgreed => f.write_str("an earlier transaction may still arrive, and nobody agreed to this one beside it"),
            StoreError::HighFeeNotAgreed => f.write_str("nobody agreed to the high fee"),
            StoreError::NotShown(_) => f.write_str("the server gave no proof of what it says"),
            StoreError::Addresses(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for StoreError {}

fn disk(e: std::io::Error) -> StoreError {
    StoreError::Disk(e.kind())
}

/// Why the text of a file was not taken.
enum Bad {
    Newer,
    Unreadable,
}

/// The state of a file when it was last read or written here. Only with one can the file be
/// written.
pub struct Slot<T> {
    path: PathBuf,
    /// The hash of the whole file, `None` for no file.
    seen: Option<[u8; 32]>,
    of: PhantomData<fn() -> T>,
}

/// What reading a file gave.
pub enum Read<T> {
    /// There is no such file.
    NoneYet(Slot<T>),
    Good(T, Slot<T>),
    /// It could not be read and has another name now. There is no such file any more.
    SetAside(Slot<T>),
    /// A newer version of the app wrote it. It was not touched and cannot be written.
    Newer,
}

/// One notebook in the list. No `Debug`: the name is the owner's.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IndexRow {
    pub number: u32,
    pub name: String,
    pub archived: bool,
    /// As of the last scan, for the list while the wallet is locked.
    pub balance_sats: u64,
    pub notes: u32,
}

/// The list of notebooks. Never a proof of what exists: without a file, or with one that was
/// set aside, the caller searches the chain ([`crate::notebook_scan::find_notebooks`])
/// before it makes a notebook. The names are then lost.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Index {
    pub notebooks: Vec<IndexRow>,
    /// How many of them searches have put here since the owner last asked for more. A server can
    /// make up as many as it likes, so the caller stops at a number of its own.
    pub found: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedIndex {
    version: u64,
    network: String,
    phrase: String,
    notebooks: Vec<IndexRow>,
    found: u32,
}

/// Read alone first: a newer version may have fields that this one refuses.
#[derive(Deserialize)]
struct Version {
    version: u64,
}

fn check_version(text: &str, known: u64) -> Result<(), Bad> {
    match serde_json::from_str(text) {
        Ok(Version { version }) if version > known => Err(Bad::Newer),
        Ok(_) => Ok(()),
        Err(_) => Err(Bad::Unreadable),
    }
}

/// Asked before each read and each write, and what it gives is held until that is done. `None`:
/// nothing more is read or written.
pub type Gate = Arc<dyn Fn() -> Option<MutexGuard<'static, ()>> + Send + Sync>;

/// The files of one phrase on one network. Holds no secret.
#[derive(Clone)]
pub struct Files {
    dir: PathBuf,
    network: Network,
    phrase: String,
    gate: Option<Gate>,
}

/// The folders that a thread of this process works in. One at a time: [`write_atomic`] has one
/// name for its unfinished file.
static BUSY: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());
static FREE: Condvar = Condvar::new();

/// One folder, held against other threads and, by the lock of the file, other processes.
struct Held {
    local: PathBuf,
    /// The lock ends when it is closed.
    file: Option<File>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.file = None;
        BUSY.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.local);
        FREE.notify_all();
    }
}

/// Tries for [`PATIENCE`], so that nobody hangs behind a process that does not go on.
fn hold(local: &Path) -> Result<Held, StoreError> {
    let until = Instant::now() + PATIENCE;
    let left = || until.saturating_duration_since(Instant::now());
    let busy = BUSY.lock().unwrap_or_else(PoisonError::into_inner);
    let waited = FREE.wait_timeout_while(busy, left(), |busy| busy.contains(local));
    let (mut busy, waited) = waited.unwrap_or_else(PoisonError::into_inner);
    if waited.timed_out() {
        return Err(StoreError::Busy);
    }
    busy.insert(local.into());
    drop(busy);
    let mut held = Held { local: local.into(), file: None };

    let file = File::options().write(true).create(true).truncate(false).open(local.join(LOCK)).map_err(disk)?;
    loop {
        match file.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) if left().is_zero() => return Err(StoreError::Busy),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(10)),
            Err(TryLockError::Error(e)) if e.kind() == ErrorKind::Unsupported => break,
            Err(TryLockError::Error(e)) if e.kind() == ErrorKind::Interrupted => {}
            Err(TryLockError::Error(e)) => return Err(disk(e)),
        }
    }
    held.file = Some(file);
    Ok(held)
}

/// Deletes every notebook file in `dir`, of each phrase and network: the lists, the folder with
/// the books and the scans, what was set aside and what was not finished. A writer that comes
/// later finds no folder, and makes none. An error, with all the rest deleted, if something is
/// left.
///
/// The erase is never refused. Another process that holds the folder is waited for, [`PATIENCE`]
/// at most, and then the files are deleted under it: what it still writes has no folder. If one
/// that it makes in that moment keeps the folder, that is the error, and the owner is told.
pub fn erase_all(dir: &Path) -> Result<(), StoreError> {
    let local = dir.join(LOCAL);
    let held = hold(&local).ok();
    let mut left = Ok(());
    for entry in std::fs::read_dir(dir).map_err(disk)? {
        let entry = match entry {
            Ok(entry) => entry,
            Err(why) => {
                left = Err(disk(why));
                continue;
            }
        };
        if !entry.file_name().to_string_lossy().starts_with("nbk-") {
            continue;
        }
        let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
        let gone = if is_dir { std::fs::remove_dir_all(entry.path()) } else { std::fs::remove_file(entry.path()) };
        if let Err(why) = gone.or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) }) {
            left = Err(disk(why));
        }
    }
    drop(held);
    left
}

impl Files {
    /// `phrase` is the fingerprint of [`crate::identity::index_fp8`]. This makes the folder
    /// `nbk-local` in `dir` if there is none, and `no_backup` takes it out of the backup of the
    /// system, at every start again.
    ///
    /// After an error, [`StoreError::Backup`] among them, there are no files: the caller shows
    /// that the notebooks cannot be opened now, writes nothing, and tries again when the person
    /// asks for it and at the next start. It never goes on without the mark.
    pub fn new(
        dir: &Path,
        network: Network,
        phrase: &str,
        no_backup: impl FnOnce(&Path) -> std::io::Result<()>,
    ) -> Result<Self, StoreError> {
        if phrase.len() != 8 || !phrase.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(StoreError::Refused("not the fingerprint of a phrase"));
        }
        let local = dir.join(LOCAL);
        match std::fs::create_dir(&local) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            made => made.map_err(disk)?,
        }
        no_backup(&local).map_err(|e| StoreError::Backup(e.kind()))?;
        sync_dir(&local)?;
        Ok(Files { dir: dir.into(), network, phrase: phrase.into(), gate: None })
    }

    /// These files, and every book that comes from them, behind `gate`. So a refresh that waits
    /// for a server when the wallet is locked or erased cannot write any more.
    pub fn only_through(self, gate: Gate) -> Self {
        Files { gate: Some(gate), ..self }
    }

    fn enter(&self) -> Result<Option<MutexGuard<'static, ()>>, StoreError> {
        self.gate.as_ref().map(|gate| gate().ok_or(StoreError::Shut)).transpose()
    }

    fn slot<T>(&self, kind: &str, number: Option<u32>) -> Slot<T> {
        let number = number.map(|n| format!("-{n}")).unwrap_or_default();
        let name = format!("{kind}-{}-{}{number}.json", self.network.as_str(), self.phrase);
        let dir = if kind == "nbk-index" { self.dir.clone() } else { self.local() };
        Slot { path: dir.join(name), seen: None, of: PhantomData }
    }

    fn local(&self) -> PathBuf {
        self.dir.join(LOCAL)
    }

    /// Whether a notebook has left a book or a scan, also one that was set aside or not
    /// finished. [`Self::new_notebook`] refuses such a number.
    pub fn has_left(&self, number: u32) -> Result<bool, StoreError> {
        let _entered = self.enter()?;
        let of = |kind| self.slot::<()>(kind, Some(number)).path;
        let names = [of("nbk-book"), of("nbk-scan")];
        for entry in std::fs::read_dir(self.local()).map_err(disk)? {
            let there = entry.map_err(disk)?.file_name();
            let there = there.to_string_lossy();
            if names.iter().filter_map(|path| path.file_name()).any(|n| there.starts_with(&*n.to_string_lossy())) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn check_keys(&self, keys: &NotebookKeys) -> Result<(), StoreError> {
        let same = keys.book_key().phrase() == self.phrase && keys.notebook().network() == self.network;
        same.then_some(()).ok_or(StoreError::Refused("these are the files of another phrase or network"))
    }

    fn read<T>(
        &self,
        mut slot: Slot<T>,
        parse: impl FnOnce(&[u8]) -> Result<T, Bad>,
    ) -> Result<Read<T>, StoreError> {
        let _entered = self.enter()?;
        let _held = hold(&self.local())?;
        let Some(bytes) = read_file(&slot.path)? else {
            return Ok(Read::NoneYet(slot));
        };
        match parse(&bytes) {
            Ok(value) => {
                slot.seen = Some(Sha256::digest(&bytes).into());
                Ok(Read::Good(value, slot))
            }
            Err(Bad::Newer) => Ok(Read::Newer),
            Err(Bad::Unreadable) => {
                set_aside(&slot.path)?;
                Ok(Read::SetAside(slot))
            }
        }
    }

    /// The one way of a notebook file to the disk.
    fn write<T>(&self, slot: &mut Slot<T>, bytes: &[u8]) -> Result<(), StoreError> {
        let _entered = self.enter()?;
        let _held = hold(&self.local())?;
        let there = read_file(&slot.path)?.map(|bytes| <[u8; 32]>::from(Sha256::digest(bytes)));
        if there != slot.seen {
            return Err(StoreError::Changed);
        }
        #[cfg(test)]
        tests::fault(&slot.path, bytes)?;
        write_atomic(&slot.path, bytes).map_err(disk)?;
        #[cfg(test)]
        tests::fault_after()?;
        // `write_atomic` does not say when this fails, and then the old file can come back.
        sync_dir(&slot.path)?;
        slot.seen = Some(Sha256::digest(bytes).into());
        Ok(())
    }

    pub fn read_index(&self) -> Result<Read<Index>, StoreError> {
        self.read(self.slot("nbk-index", None), |bytes| {
            let text = std::str::from_utf8(bytes).map_err(|_| Bad::Unreadable)?;
            check_version(text, INDEX_VERSION)?;
            let saved: SavedIndex = serde_json::from_str(text).map_err(|_| Bad::Unreadable)?;
            let ours = (saved.version, saved.network.as_str(), saved.phrase.as_str())
                == (INDEX_VERSION, self.network.as_str(), self.phrase.as_str());
            let index = Index { notebooks: saved.notebooks, found: saved.found };
            (ours && index.each_once()).then_some(index).ok_or(Bad::Unreadable)
        })
    }

    pub fn write_index(&self, slot: &mut Slot<Index>, index: &Index) -> Result<(), StoreError> {
        if slot.path != self.slot::<Index>("nbk-index", None).path || !index.each_once() {
            return Err(StoreError::Refused("not the list of these notebooks"));
        }
        let saved = SavedIndex {
            version: INDEX_VERSION,
            network: self.network.as_str().into(),
            phrase: self.phrase.clone(),
            notebooks: index.notebooks.clone(),
            found: index.found,
        };
        let text = serde_json::to_string(&saved).map_err(|_| StoreError::Refused("the list cannot be saved"))?;
        self.write(slot, text.as_bytes())
    }

    /// The last scan. Without a good one the caller scans with
    /// [`Reach::Everything`](crate::notebook_scan::Reach::Everything).
    pub fn read_scan(&self, notebook: &Notebook) -> Result<Read<NotebookScan>, StoreError> {
        if notebook.network() != self.network {
            return Err(StoreError::Refused("a notebook of another network"));
        }
        self.read(self.slot("nbk-scan", Some(notebook.number())), |bytes| {
            let text = std::str::from_utf8(bytes).map_err(|_| Bad::Unreadable)?;
            check_version(text, SCAN_VERSION.into())?;
            NotebookScan::from_json(text, notebook).map_err(|_| Bad::Unreadable)
        })
    }

    pub fn write_scan(&self, slot: &mut Slot<NotebookScan>, scan: &NotebookScan) -> Result<(), StoreError> {
        if slot.path != self.slot::<NotebookScan>("nbk-scan", Some(scan.number)).path {
            return Err(StoreError::Refused("the scan of another notebook"));
        }
        let text = scan.to_json().map_err(|_| StoreError::Refused("the scan cannot be saved"))?;
        self.write(slot, text.as_bytes())
    }

    /// Makes a notebook on this device: its row in the index, then its book, without history.
    /// `number` says where the number comes from: a search of the chain made now, or a phrase
    /// that this app has just made. Refused for a number that the index has or that has left a
    /// file, set aside or not: that one existed, and an empty book would give its addresses
    /// again. The caller then puts it into the index if it is not there, and goes on with
    /// [`Self::open_book`]. After a stop between the two writes here the notebook has a row and
    /// no book, and is restored.
    pub fn new_notebook(
        &self,
        keys: &NotebookKeys,
        slot: &mut Slot<Index>,
        index: &mut Index,
        never_used: NeverUsed,
        name: &str,
    ) -> Result<Book, StoreError> {
        self.check_keys(keys)?;
        let notebook = keys.notebook();
        let number = notebook.number();
        if !never_used.is_for(notebook).map_err(StoreError::Addresses)? {
            return Err(StoreError::Refused("another notebook was searched"));
        }
        if never_used.is_first() && !index.notebooks.is_empty() {
            return Err(StoreError::Refused("a further notebook comes from a search"));
        }
        let book = self.slot("nbk-book", Some(number));
        if index.notebooks.iter().any(|row| row.number == number) || self.has_left(number)? {
            return Err(StoreError::Refused("this notebook exists already"));
        }
        let mut more = index.clone();
        more.notebooks.push(IndexRow {
            number,
            name: name.into(),
            archived: false,
            balance_sats: 0,
            notes: 0,
        });
        self.write_index(slot, &more)?;
        *index = more;
        let state = State {
            addresses: AddressBook::new(notebook).map_err(StoreError::Addresses)?,
            cards: WrittenCards::new(self.network),
            carriers: BTreeMap::new(),
            cards_to_find: false,
            settled: Settled::none(),
            final_spends: BTreeMap::new(),
            highest: SeenBlocks::default(),
            gone_cards: Vec::new(),
            proof: Proof::On,
            journal: Vec::new(),
            lost: Vec::new(),
            marks: BTreeMap::new(),
            top_up: None,
            unseen_end: never_used.has_unseen_end(),
        };
        Book::start(self, book, keys, state)
    }

    /// The book of a notebook that exists. `own` are the cards of the same notebook.
    pub fn open_book(&self, keys: &NotebookKeys, own: &OwnCards) -> Result<Opened, StoreError> {
        self.check_keys(keys)?;
        let notebook = keys.notebook();
        // A mix-up of the caller, which must not cost a good file its name.
        if !own.card(0, "", false).is_ok_and(|card| is_ours(notebook, &card)) {
            return Err(StoreError::Refused("the cards of another notebook"));
        }
        let restoring = |slot, why| {
            Box::new(Restoring { files: self.clone(), slot, notebook: notebook.clone(), why, highest: SeenBlocks::default(), unseen_end: false })
        };
        let read = self.read(self.slot("nbk-book", Some(notebook.number())), |bytes| {
            State::read(bytes, keys, |cards| WrittenCards::from_json(cards, own))
        });
        Ok(match read? {
            Read::NoneYet(slot) => Opened::Restore(restoring(slot, WhyRestore::Missing)),
            Read::SetAside(slot) => Opened::Restore(restoring(slot, WhyRestore::SetAside)),
            Read::Newer => Opened::Newer,
            Read::Good(state, slot) => Opened::Good(Box::new(Book {
                files: self.clone(),
                slot,
                notebook: notebook.clone(),
                highest: state.highest.clone(),
                state,
                known: BTreeSet::new(),
                seen: BTreeSet::new(),
                goes_on: None,
                moment: Moment::new(),
            })),
        })
    }
}

impl Index {
    fn each_once(&self) -> bool {
        let numbers: BTreeSet<u32> = self.notebooks.iter().map(|row| row.number).collect();
        numbers.len() == self.notebooks.len()
    }
}

fn read_file(path: &Path) -> Result<Option<Vec<u8>>, StoreError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(disk(e)),
    }
}

/// Makes a rename last through a loss of power. A file system that has no such call is not
/// an error: it would end all sending there.
fn sync_dir(path: &Path) -> Result<(), StoreError> {
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    match File::open(dir).and_then(|dir| dir.sync_all()) {
        Err(e) if !matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => Err(disk(e)),
        _ => Ok(()),
    }
}

/// Gives a file the next free name. The name is taken with an empty file first, since a
/// rename replaces whatever is there.
fn set_aside(path: &Path) -> Result<(), StoreError> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    for n in 1..=u32::MAX {
        let aside = path.with_file_name(format!("{name}.aside-{n}"));
        match File::create_new(&aside) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(disk(e)),
            Ok(_) => {}
        }
        let moved = std::fs::rename(path, &aside);
        #[cfg(test)]
        let moved = moved.and_then(|()| tests::late_error());
        if let Err(e) = moved {
            // The empty one goes away again only if the file still has its old name: an error can
            // come after the rename was made. The rename's error counts.
            if path.try_exists().is_ok_and(|there| there) {
                let _ = std::fs::remove_file(&aside);
            }
            return Err(disk(e));
        }
        #[cfg(test)]
        tests::fault_after()?;
        return sync_dir(path);
    }
    Err(StoreError::Disk(ErrorKind::AlreadyExists))
}

/// The version and what follows the first line, if the MAC is right.
fn open_frame<'b>(key: &BookKey, bytes: &'b [u8]) -> Option<(u64, &'b str)> {
    open_frame_of(BOOK_MARK, BOOK_KIND, key, bytes)
}

fn frame(key: &BookKey, version: u64, body: &str) -> Vec<u8> {
    frame_of(BOOK_MARK, BOOK_KIND, key, version, body)
}

fn open_frame_of<'b>(mark: &str, kind: &str, key: &BookKey, bytes: &'b [u8]) -> Option<(u64, &'b str)> {
    let end = bytes.iter().position(|b| *b == b'\n')?;
    let line = std::str::from_utf8(&bytes[..end]).ok()?;
    let (version, mac) = line.strip_prefix(mark)?.split_once(' ')?;
    let mut given = [0; 32];
    hex::decode_to_slice(mac, &mut given).ok()?;
    let body = &bytes[end + 1..];
    if !key.is_mac(&given, kind, version, body) {
        return None;
    }
    Some((version.parse().ok()?, std::str::from_utf8(body).ok()?))
}

fn frame_of(mark: &str, kind: &str, key: &BookKey, version: u64, body: &str) -> Vec<u8> {
    let version = version.to_string();
    let mac = hex::encode(key.mac(kind, &version, body.as_bytes()));
    format!("{mark}{version} {mac}\n{body}").into_bytes()
}

/// Whether the card has the mailbox of its number in this notebook.
fn is_ours(notebook: &Notebook, card: &OwnCard) -> bool {
    let card = card.card();
    notebook.mailbox(card.number()).is_ok_and(|mailbox| mailbox.spk == card.mailbox_script())
}

/// What there is of the book of a notebook that exists.
pub enum Opened {
    Good(Box<Book>),
    /// The notebook is searched on the chain first.
    Restore(Box<Restoring>),
    /// A newer version of the app wrote it. It was not touched. Without it nothing can be
    /// written in this notebook.
    Newer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyRestore {
    Missing,
    /// The file could not be read, or its MAC is not right. It has another name now.
    SetAside,
}

/// A notebook without its book. It gives no address and takes nothing to send.
///
/// ```compile_fail,E0599
/// fn next(book: &app_core::notebook_store::Restoring) {
///     let _ = book.addresses();
/// }
/// ```
pub struct Restoring {
    files: Files,
    slot: Slot<State>,
    notebook: Notebook,
    why: WhyRestore,
    highest: SeenBlocks,
    unseen_end: bool,
}

impl Restoring {
    /// For [`Self::finish`]: as [`Book::saw_block`].
    pub fn saw_block(&mut self, highest: SeenBlocks) {
        self.highest = highest;
    }

    /// For [`Self::finish`]: nobody saw the search end that this is restored from.
    pub fn end_not_seen(&mut self, not_seen: bool) {
        self.unseen_end = not_seen;
    }

    pub fn why(&self) -> WhyRestore {
        self.why
    }

    /// For the search of the own card records: that it is not known which there are.
    pub fn cards(&self) -> WrittenCards {
        WrittenCards::before_restore(self.notebook.network())
    }

    /// Writes the book of what was found. `scan` is of
    /// [`search_notebook`](crate::notebook_scan::search_notebook), made now: the saved one can
    /// be older than the lost book. `found` is what
    /// [`OwnCards::after_restore`] says of its card records, and `settled` what the same scan has
    /// in final blocks: both from
    /// [`cards_after_restore`](crate::notebook_state::cards_after_restore).
    ///
    /// The sender proof is on, and the owner is to be asked once ([`Proof::OnAskOnce`]). An
    /// entry of the lost journal that the server does not know is gone: see the module about
    /// what that can cost.
    pub fn finish(
        &self,
        keys: &NotebookKeys,
        scan: &FullScan,
        found: &AfterRestore,
        settled: &Settled,
    ) -> Result<Book, StoreError> {
        if keys.notebook().number() != self.notebook.number() {
            return Err(StoreError::Refused("the keys of another notebook"));
        }
        self.files.check_keys(keys)?;
        let (cards, carriers) = cards_of(&self.notebook, found)?;
        let state = State {
            addresses: scan.new_address_book(&self.notebook).map_err(StoreError::Addresses)?,
            cards,
            carriers,
            cards_to_find: false,
            settled: settled.clone(),
            final_spends: BTreeMap::new(),
            highest: self.highest.clone(),
            gone_cards: Vec::new(),
            proof: Proof::OnAskOnce,
            journal: Vec::new(),
            lost: Vec::new(),
            marks: BTreeMap::new(),
            top_up: None,
            unseen_end: self.unseen_end,
        };
        let slot = Slot { path: self.slot.path.clone(), seen: self.slot.seen, of: PhantomData };
        Book::start(&self.files, slot, keys, state)
    }
}

type Carriers = BTreeMap<CardHash, Txid>;

/// What was once in a block with [`FINAL`] confirmations. A scan without it is not whole, so
/// nothing is concluded from what else that scan lacks. `Debug` shows how many.
///
/// Only a scan makes one ([`cards_after_restore`](crate::notebook_state::cards_after_restore)):
/// nobody can say that there is nothing, or something else. This compiles:
///
/// ```
/// use app_core::notebook_store::{Book, Settled};
/// fn of(book: &Book) -> &Settled {
///     book.settled()
/// }
/// ```
///
/// and these do not:
///
/// ```compile_fail,E0451
/// use app_core::notebook_store::Settled;
/// fn nothing() -> Settled {
///     Settled { steps: [].into(), cards: [].into() }
/// }
/// ```
///
/// ```compile_fail,E0277
/// fn default<T: Default>() {}
/// default::<app_core::notebook_store::Settled>();
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct Settled {
    /// The latest own step (docs/NOTE-FORMAT.md 4.2). More than one only until a scan says which
    /// of them is the latest: [`Book::answer`] does not know their order.
    pub(crate) steps: BTreeSet<Txid>,
    /// Every own card record, by [`CardRecord::hash`].
    pub(crate) cards: BTreeSet<CardHash>,
}

impl Settled {
    pub(crate) fn none() -> Self {
        Settled { steps: BTreeSet::new(), cards: BTreeSet::new() }
    }
}

/// A block that a server named, by its height, for a transaction of the notebook.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SeenBlock {
    pub height: u64,
    pub of: Txid,
}

/// [`SeenBlock::of`] of a claim that stands for claims of several transactions. None has this id.
pub const OF_NOBODY: Txid = [0; 32];

/// The highest one that a server of the owner named, and what any other server named: those are only
/// claims, and none of them takes the place of the first. There can be more than one, from the highest
/// down: one that is made up must not hide one that is true. How many there can be is for the caller to
/// bound, who puts one of [`OF_NOBODY`] in the place of the others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SeenBlocks {
    pub chosen: Option<SeenBlock>,
    pub claims: Vec<SeenBlock>,
}

/// Without the transaction.
impl core::fmt::Debug for SeenBlock {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "SeenBlock({})", self.height)
    }
}

impl core::fmt::Debug for Settled {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Settled({} steps, {} cards)", self.steps.len(), self.cards.len())
    }
}

/// Own steps and cards that were final once, and that a search of the whole notebook does not
/// find. What was final never leaves the book by itself, so the notebook writes nothing as long
/// as one of them is missing. This is the way out, and only the OWNER takes it: a server can hide
/// them, or have said that they were final when they were not. The screen names them all, says
/// that contacts may need a new card, and then gives back what it named ([`Self::agreed`]).
///
/// Only [`what_is_missing`](crate::notebook_send::what_is_missing) makes one. No `Debug`: it has
/// names.
pub struct Missing {
    steps: BTreeSet<Txid>,
    cards: Vec<MissingCard>,
    /// All that the book had then.
    of: Settled,
}

/// An own card that is missing.
#[derive(Clone, PartialEq, Eq)]
pub struct MissingCard {
    /// [`CardRecord::hash`]
    pub card: CardHash,
    /// Its number and name, if the book knows them.
    pub known: Option<(u8, String)>,
}

impl Missing {
    pub fn steps(&self) -> &BTreeSet<Txid> {
        &self.steps
    }

    pub fn cards(&self) -> &[MissingCard] {
        &self.cards
    }

    /// The owner has seen THESE steps and cards and lets them go. `None` if that is not exactly
    /// what is missing.
    pub fn agreed(self, steps: &[Txid], cards: &[CardHash]) -> Option<MayDrop> {
        let missing: BTreeSet<CardHash> = self.cards.iter().map(|missing| missing.card).collect();
        let same = steps.iter().copied().collect::<BTreeSet<_>>() == self.steps
            && cards.iter().copied().collect::<BTreeSet<_>>() == missing;
        same.then_some(MayDrop { missing: Settled { steps: self.steps, cards: missing }, of: self.of })
    }
}

/// That the owner agreed, for [`Book::drop_missing`]. Used up there. The first of these compiles,
/// the second does not:
///
/// ```
/// use app_core::notebook_store::{MayDrop, Missing};
/// fn asked(missing: Missing, steps: &[[u8; 32]], cards: &[[u8; 32]]) -> Option<MayDrop> {
///     missing.agreed(steps, cards)
/// }
/// ```
///
/// ```compile_fail,E0451
/// use app_core::notebook_store::{MayDrop, Settled};
/// fn without_asking(all: Settled) -> MayDrop {
///     MayDrop { missing: all.clone(), of: all }
/// }
/// ```
pub struct MayDrop {
    missing: Settled,
    of: Settled,
}

/// An own card that was in no final block, and that a search of the whole notebook did not find
/// any more. Its transaction MAY STILL ARRIVE. No `Debug`: it has a name.
#[derive(Clone, PartialEq, Eq)]
pub struct GoneCard {
    /// [`CardRecord::hash`]
    pub card: CardHash,
    pub number: u8,
    pub name: String,
    /// The owner has seen it.
    told: bool,
}

fn cards_of(notebook: &Notebook, found: &AfterRestore) -> Result<(WrittenCards, Carriers), StoreError> {
    let mut carriers = Carriers::new();
    for (record, card) in found.cards() {
        if let Some(card) = card {
            if !is_ours(notebook, card) {
                return Err(StoreError::Refused("the cards of another notebook"));
            }
            carriers.insert(record.hash(), *record.carrier());
        }
    }
    let cards = WrittenCards::restored(found);
    if cards.network() != notebook.network() {
        return Err(StoreError::Refused("the cards of another network"));
    }
    Ok((cards, carriers))
}

/// Whether private notes carry the sender proof (docs/NOTE-FORMAT.md 7.8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Proof {
    On,
    Off,
    /// On, after a restore. The app cannot know whether the owner had turned it off, and
    /// asks once. The answer goes to [`Book::set_proof`].
    OnAskOnce,
}

impl Proof {
    pub fn is_on(self) -> bool {
        self != Proof::Off
    }
}

/// What the owner did with a note. No `Debug`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Marks {
    pub read: bool,
    pub hidden: bool,
    /// The owner says that the sender is right.
    pub verified_by_you: bool,
    /// The card of the contact whom the owner picked as the sender.
    pub sender: Option<CardHash>,
}

/// The address for a payment to the notebook that the owner was shown last, by its index on the
/// receive chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TopUp {
    pub index: u32,
    /// The one shown before it, if that was paid.
    #[serde(deserialize_with = "Option::deserialize")]
    pub before: Option<u32>,
}

/// What a transaction of the journal was meant to be. Whom it pays and a public text are in
/// the transaction; a private text is nowhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SentAs {
    Public,
    ToContacts { password: bool },
    Myself { password: bool },
    Card,
    CardHash,
    Payment,
    End,
}

impl SentAs {
    /// Whether it can be made once more from the same coins while it is not known if it was sent
    /// ([`send_again`](crate::notebook_send::send_again)). What cannot is waited for or given up.
    pub fn can_go_again(self) -> bool {
        match self {
            SentAs::Public | SentAs::ToContacts { .. } | SentAs::Myself { .. } | SentAs::Card | SentAs::CardHash => true,
            SentAs::Payment | SentAs::End => false,
        }
    }

    fn of(what: &What) -> Option<Self> {
        Some(match *what {
            What::Public { .. } => SentAs::Public,
            What::ToContacts { password, .. } => SentAs::ToContacts { password },
            What::Myself { password } => SentAs::Myself { password },
            What::Card(_) => SentAs::Card,
            What::CardHash(_) => SentAs::CardHash,
            What::Payment { .. } => SentAs::Payment,
            What::End => SentAs::End,
            What::CannotSend(_) => return None,
        })
    }
}

/// A transaction that was given out to be sent and is in no block yet.
///
/// It is kept without its signatures, so it cannot be sent from here. To send it again it is
/// built, signed and confirmed again from the same coins: [`Self::transaction`] is what the
/// builder asks for.
#[derive(Clone)]
pub struct Entry {
    /// Without witnesses.
    raw: Vec<u8>,
    tx: ParsedTx,
    change: Option<u32>,
    meant: SentAs,
}

impl core::fmt::Debug for Entry {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Entry").field("raw_len", &self.raw.len()).field("meant", &self.meant).finish()
    }
}

impl Entry {
    fn new(signed: &[u8], change: Option<u32>, meant: SentAs) -> Result<Self, StoreError> {
        let bad = || StoreError::Refused("not a transaction");
        let mut tx: bitcoin::Transaction = bitcoin::consensus::deserialize(signed).map_err(|_| bad())?;
        tx.input.iter_mut().for_each(|input| input.witness.clear());
        let raw = bitcoin::consensus::serialize(&tx);
        let tx = ParsedTx::parse(&raw).map_err(|_| bad())?;
        Ok(Entry { raw, tx, change, meant })
    }

    fn to_saved(&self) -> SavedEntry {
        SavedEntry {
            txid: txid_hex(&self.txid()),
            raw: hex::encode(&self.raw),
            change: self.change,
            meant: self.meant,
        }
    }

    fn from_saved(saved: SavedEntry) -> Option<Self> {
        let SavedEntry { txid, raw, change, meant } = saved;
        let raw = hex::decode(raw).ok()?;
        let tx = ParsedTx::parse(&raw).ok()?;
        (txid_hex(&tx.txid()) == txid).then_some(Entry { raw, tx, change, meant })
    }

    pub fn txid(&self) -> Txid {
        self.tx.txid()
    }

    pub fn transaction(&self) -> &ParsedTx {
        &self.tx
    }

    /// The bytes of [`Self::transaction`], without signatures.
    pub(crate) fn unsigned(&self) -> &[u8] {
        &self.raw
    }

    /// The index on the note chain of its change. A transaction that replaces it uses it again.
    pub fn change_index(&self) -> Option<u32> {
        self.change
    }

    pub fn meant(&self) -> SentAs {
        self.meant
    }
}

/// Whether two transactions spend the same coin, so that only one can be in a block.
fn rivals(a: &ParsedTx, b: &ParsedTx) -> bool {
    a.inputs().iter().any(|i| b.inputs().iter().any(|j| i.spends == j.spends))
}

/// A transaction that will not be in a block, by what the server showed. A server that lies
/// about the confirmations can make this up, so the earlier one MAY STILL ARRIVE. The screen
/// says so with it before the person makes the payment again: that is from other coins, and
/// both could be paid.
#[derive(Clone)]
pub struct Lost {
    pub entry: Entry,
    pub why: WhyLost,
    /// The final transaction that ended it. `None` if it was given up.
    by: Option<Txid>,
    /// For [`WhyLost::BuiltOnLost`]: the one whose output it spends.
    parent: Option<Txid>,
    /// The person has seen it.
    told: bool,
}

impl Lost {
    /// The person knows of it ([`Book::told`]). It MAY STILL ARRIVE all the same, so they are
    /// asked before each payment beside it.
    pub fn is_told(&self) -> bool {
        self.told
    }
}

impl core::fmt::Debug for Lost {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Lost").field("entry", &self.entry).field("why", &self.why).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WhyLost {
    /// Another transaction spends one of its coins, with this many confirmations, as the server
    /// says.
    CoinSpent { confirmations: u32 },
    /// The transaction that should have made one of its coins has lost that place to another one,
    /// with this many confirmations, as the server says.
    CoinNeverMade { confirmations: u32 },
    /// It spends an output of one that is lost or was replaced.
    BuiltOnLost,
    /// The person gave it up ([`Book::give_up`]). Nothing says that it cannot arrive.
    GivenUp,
}

/// What the server says of a transaction of the journal.
#[derive(Clone, PartialEq, Eq)]
pub enum Answer {
    /// None. Whatever was known stays.
    NoAnswer,
    /// It does not have the transaction. That does not say that it was never sent.
    NotKnown,
    /// It has it, in no block.
    Waiting,
    /// It is in a block; 1 is the newest one.
    InBlock { confirmations: u32 },
    /// ANOTHER transaction, that is in a block, spends one of its coins. That a server does not
    /// know the transaction does not say this.
    Never {
        /// The bytes of the other one, with its signatures.
        spender: Vec<u8>,
        /// The bytes of the transaction that made this coin: what the signature is checked
        /// against. Its id is in the coin, so it cannot be another one.
        coin_from: Vec<u8>,
        confirmations: u32,
    },
    /// One of its coins does not exist: ANOTHER transaction, that is in a block, spends a coin of
    /// the one that should have made it. For a payment to this notebook that the sender
    /// replaced. One step back only, and only for coins whose signature [`Signed`] can check;
    /// for the rest there is [`Book::give_up`].
    CoinNeverMade {
        /// The bytes of the one that should have made the coin. Its id is in the coin.
        made_by: Vec<u8>,
        /// As in [`Self::Never`], for a coin that `made_by` spends.
        spender: Vec<u8>,
        coin_from: Vec<u8>,
        confirmations: u32,
    },
}

/// What the person said yes to before one send, for [`Book::save_send_agreed`]. The default is
/// nothing. A caller fills in what was ANSWERED, never what the book or the transaction asks for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Agreed<'a> {
    /// The lost ones ([`Lost::is_told`]) beside which they want to pay, although each may still
    /// arrive.
    pub lost: &'a [Txid],
    /// The transaction whose high fee they want to pay. The id is of its coins, outputs and amounts,
    /// so of its fee too: a yes to one says nothing of another version of it.
    pub high_fee: Option<Txid>,
}

/// Where the change of a transaction goes, for [`Book::save_send`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// To an address from [`Book::reserve`]. If a payment turned out to have no change, the
    /// address is free again.
    Reserved(Reservation),
    /// To the address of the transaction that this one replaces, in the journal or lost.
    AsBefore(u32),
    /// An end has none.
    None,
}

/// The bytes for the network. That they exist says that the book with their journal entry is
/// on the disk. Used up when they are taken; `Debug` shows how many there are.
pub struct ToSend(Vec<u8>);

impl core::fmt::Debug for ToSend {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "ToSend({} bytes)", self.0.len())
    }
}

impl ToSend {
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// All that one notebook keeps beside its scan. It has the names of the own cards and the
/// journal, so it is dropped when the wallet is locked. Every change is on the disk when the
/// function returns, or did not happen. No `Debug`.
pub struct Book {
    files: Files,
    slot: Slot<State>,
    notebook: Notebook,
    state: State,
    /// [`Self::saw_block`], for the next write.
    highest: SeenBlocks,
    /// Which transactions of the journal the server has. Not saved: it is asked again at
    /// every start.
    known: BTreeSet<Txid>,
    /// Which the server has had at any time since the book was opened.
    seen: BTreeSet<Txid>,
    /// What the last refresh said. Not saved.
    goes_on: Option<GoesOn>,
    moment: Moment,
}

/// What a transaction is prepared from, as long as nothing of it changes: the journal, what was
/// lost, what was final, the own cards, and which chain goes on. The copies of one are equal, and
/// no other one ever is. So a book that LOOKS as before after a change (a journal that is empty
/// again, for example), or that was opened again, is not the same moment, as it would be if the
/// contents were compared.
#[derive(Debug, Clone)]
pub(crate) struct Moment(Arc<()>);

impl Moment {
    fn new() -> Self {
        Moment(Arc::new(()))
    }
}

impl PartialEq for Moment {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

#[derive(Clone)]
struct State {
    addresses: AddressBook,
    cards: WrittenCards,
    /// The transaction that carries each card.
    carriers: Carriers,
    /// The list was dropped, and is empty and not known until it is made from the chain. A new
    /// card alone would hide that older ones are missing, so it is not added meanwhile.
    cards_to_find: bool,
    settled: Settled,
    /// What each step of `settled`, and the carrier of each card of it, spends.
    final_spends: BTreeMap<Txid, Vec<Outpoint>>,
    highest: SeenBlocks,
    /// [`Book::unseen_end`]
    unseen_end: bool,
    /// Each card once. It stays after the owner was told, for its name.
    gone_cards: Vec<GoneCard>,
    proof: Proof,
    /// The latest at the end.
    journal: Vec<Entry>,
    /// Each stays after the person was told, for the question before the next payment. Nothing is
    /// here and in the journal.
    lost: Vec<Lost>,
    marks: BTreeMap<Txid, Marks>,
    top_up: Option<TopUp>,
}

impl Book {
    fn start(files: &Files, slot: Slot<State>, keys: &NotebookKeys, state: State) -> Result<Self, StoreError> {
        let mut book = Book {
            files: files.clone(),
            slot,
            notebook: keys.notebook().clone(),
            highest: state.highest.clone(),
            state,
            known: BTreeSet::new(),
            seen: BTreeSet::new(),
            goes_on: None,
            moment: Moment::new(),
        };
        book.save(keys, book.state.clone())?;
        Ok(book)
    }

    /// `next` is the state only once it is on the disk. What the next start could not read is
    /// not written.
    fn save(&mut self, keys: &NotebookKeys, mut next: State) -> Result<(), StoreError> {
        next.highest = self.highest.clone();
        self.files.check_keys(keys)?;
        if keys.notebook().number() != self.notebook.number() {
            return Err(StoreError::Refused("the keys of another notebook"));
        }
        let bytes = frame(keys.book_key(), BOOK_VERSION, &next.to_json()?);
        if State::read(&bytes, keys, |cards| next.cards.read_again(cards)).is_err() {
            return Err(StoreError::Refused("the book could not be read again"));
        }
        self.files.write(&mut self.slot, &bytes)?;
        if !next.prepares_the_same(&self.state) {
            self.moment = Moment::new();
        }
        self.state = next;
        Ok(())
    }

    /// For [`Prepared`](crate::notebook_send::Prepared): taken before the first look at the book,
    /// and compared before the transaction goes out.
    pub(crate) fn moment(&self) -> Moment {
        self.moment.clone()
    }

    /// What a refresh says now. What was prepared for another chain is late.
    pub(crate) fn now_goes_on(&mut self, goes_on: GoesOn) {
        if self.goes_on != Some(goes_on) {
            (self.goes_on, self.moment) = (Some(goes_on), Moment::new());
        }
    }

    fn change<T>(
        &mut self,
        keys: &NotebookKeys,
        change: impl FnOnce(&mut State) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        let mut next = self.state.clone();
        let made = change(&mut next)?;
        self.save(keys, next)?;
        Ok(made)
    }

    pub fn addresses(&self) -> &AddressBook {
        &self.state.addresses
    }

    pub fn cards(&self) -> &WrittenCards {
        &self.state.cards
    }

    /// Whether the list of own cards was dropped and has to be made with
    /// [`Self::cards_from_chain`].
    pub fn cards_to_find(&self) -> bool {
        self.state.cards_to_find
    }

    /// Nobody saw the owner's node end the search that this book was made from: what another device
    /// did with the notebook may be missing here. The caller searches the whole notebook again until
    /// it can say [`Self::saw_search_end`]. It stops nothing.
    pub fn unseen_end(&self) -> bool {
        self.state.unseen_end
    }

    /// After a search of the whole notebook that was seen to end, once the book has what it found.
    pub fn saw_search_end(&mut self, keys: &NotebookKeys) -> Result<(), StoreError> {
        if !self.state.unseen_end {
            return Ok(());
        }
        self.change(keys, |state| {
            state.unseen_end = false;
            Ok(())
        })
    }

    /// The transaction that carries an own card, by [`Card::hash`](notes_core::note_format::card::Card::hash).
    pub fn carrier(&self, card: &CardHash) -> Option<&Txid> {
        self.state.carriers.get(card)
    }

    pub fn settled(&self) -> &Settled {
        &self.state.settled
    }

    /// The highest blocks in which something of the notebook was seen, as they were saved: a server
    /// whose chain ends below them is behind, and shows nothing as not there.
    pub fn highest_blocks(&self) -> &SeenBlocks {
        &self.state.highest
    }

    /// The caller says this before it writes what was seen there ([`Self::scanned`],
    /// [`Self::answer`]): it goes into the same write. It can be lower than before, when a server of
    /// the owner names another block for the transaction that it is of.
    pub fn saw_block(&mut self, highest: SeenBlocks) {
        self.highest = highest;
    }

    /// What a step that was final, or the carrier of a card that was, spends: kept until the owner
    /// lets it go. That one of these coins is unspent, or another transaction has it, shows that it
    /// is not there, also on a server that cannot say so itself.
    pub fn final_spends(&self, id: &Txid) -> &[Outpoint] {
        self.state.final_spends.get(id).map_or(&[], Vec::as_slice)
    }

    /// Takes them from a scan that has the transactions. Writes only what is new.
    pub(crate) fn keep_final_spends(&mut self, keys: &NotebookKeys, scan: &NotebookScan) -> Result<(), StoreError> {
        let settled = &self.state.settled;
        let carriers = settled.cards.iter().filter_map(|card| self.state.carriers.get(card));
        let ids: BTreeSet<Txid> = settled.steps.iter().chain(carriers).copied().collect();
        let mut spends = self.state.final_spends.clone();
        spends.retain(|id, _| ids.contains(id));
        for id in ids {
            if let Some(tx) = scan.transaction(&id) {
                spends.insert(id, spent_by(tx));
            }
        }
        if spends == self.state.final_spends {
            return Ok(());
        }
        self.change(keys, |state| {
            state.final_spends = spends;
            Ok(())
        })
    }

    /// Adds what a scan has in final blocks. `now.steps` takes the place of the steps here, unless
    /// it is empty: the caller gives the latest one, and only of a scan in which those here are
    /// final, too. No card leaves the list but by [`Self::drop_missing`].
    ///
    /// Only a refresh does this. From outside a step leaves the book with what the owner agreed
    /// to, so the first of these compiles and the second does not:
    ///
    /// ```
    /// use app_core::{notebook_keys::NotebookKeys, notebook_store::{Book, MayDrop, StoreError}};
    /// fn agreed(book: &mut Book, keys: &NotebookKeys, may: MayDrop) -> Result<(), StoreError> {
    ///     book.drop_missing(keys, may)
    /// }
    /// ```
    ///
    /// ```compile_fail,E0624
    /// use app_core::{notebook_keys::NotebookKeys, notebook_store::{Book, Settled, StoreError}};
    /// fn not_asked(book: &mut Book, keys: &NotebookKeys, now: Settled) -> Result<(), StoreError> {
    ///     book.settle(keys, now)
    /// }
    /// ```
    pub(crate) fn settle(&mut self, keys: &NotebookKeys, now: Settled) -> Result<(), StoreError> {
        let mut next = self.state.settled.clone();
        if !now.steps.is_empty() {
            next.steps = now.steps;
        }
        next.cards.extend(now.cards);
        if next == self.state.settled {
            return Ok(());
        }
        self.change(keys, |state| {
            state.settled = next;
            Ok(())
        })
    }

    /// What a search of the whole notebook does not have, for
    /// [`what_is_missing`](crate::notebook_send::what_is_missing). `None`: nothing.
    pub(crate) fn missing(&self, searched: &FullScan) -> Result<Option<Missing>, NoAnswer> {
        let lacking = lacking(searched, self)?;
        let name = |hash: &CardHash| {
            let mut there = self.state.cards.cards();
            let there = there.find(|card| card.card().card().hash(card.origin()) == *hash);
            let there = there.map(|card| (card.card().card().number(), card.card().card().name().to_owned()));
            let gone = || self.state.gone_cards.iter().find(|gone| gone.card == *hash);
            there.or_else(|| gone().map(|gone| (gone.number, gone.name.clone())))
        };
        let cards = lacking.cards.iter().map(|card| MissingCard { card: *card, known: name(card) });
        let missing = Missing { cards: cards.collect(), steps: lacking.steps, of: self.state.settled.clone() };
        Ok((!missing.steps.is_empty() || !missing.cards.is_empty()).then_some(missing))
    }

    /// Takes out of [`Self::settled`] what the owner let go, and nothing else. A card among it
    /// goes to [`Self::gone_cards`] with the next refresh after a search of the whole notebook.
    /// [`StoreError::Changed`] if more was settled since: then it is asked again.
    pub fn drop_missing(&mut self, keys: &NotebookKeys, may: MayDrop) -> Result<(), StoreError> {
        if self.state.settled != may.of {
            return Err(StoreError::Changed);
        }
        self.change(keys, |state| {
            state.settled.steps.retain(|step| !may.missing.steps.contains(step));
            state.settled.cards.retain(|card| !may.missing.cards.contains(card));
            Ok(())
        })
    }

    /// The own cards that are gone and that the owner has not been told of, until
    /// [`Self::told_of_cards`] or until they are found again.
    pub fn gone_cards(&self) -> impl Iterator<Item = &GoneCard> {
        self.state.gone_cards.iter().filter(|gone| !gone.told)
    }

    /// The names of all cards that are gone, also of those that the owner was told of.
    pub fn gone_names(&self) -> impl Iterator<Item = &str> {
        self.state.gone_cards.iter().map(|gone| gone.name.as_str())
    }

    /// The owner has seen that these cards are gone AND that each may still arrive.
    pub fn told_of_cards(&mut self, keys: &NotebookKeys, seen: &[CardHash]) -> Result<(), StoreError> {
        if !self.gone_cards().any(|gone| seen.contains(&gone.card)) {
            return Ok(());
        }
        self.change(keys, |state| {
            state.gone_cards.iter_mut().filter(|gone| seen.contains(&gone.card)).for_each(|gone| gone.told = true);
            Ok(())
        })
    }

    pub fn proof(&self) -> Proof {
        self.state.proof
    }

    pub fn marks(&self, note: &Txid) -> Marks {
        self.state.marks.get(note).cloned().unwrap_or_default()
    }

    /// All that is in no final block, the latest at the end.
    pub fn journal(&self) -> &[Entry] {
        &self.state.journal
    }

    /// What will not be in a block and has nothing in its place, also what the person was told of
    /// ([`Lost::is_told`]). They have to be told, and asked before EACH payment beside it, until
    /// they have said yes to one: see [`Lost`] and [`Self::save_send_agreed`].
    pub fn lost(&self) -> &[Lost] {
        &self.state.lost
    }

    /// The person has seen that these were lost AND that each may still arrive. They stay in
    /// [`Self::lost`].
    pub fn told(&mut self, keys: &NotebookKeys, seen: &[Txid]) -> Result<(), StoreError> {
        let news = |lost: &Lost| !lost.told && seen.contains(&lost.entry.txid());
        if !self.state.lost.iter().any(news) {
            return Ok(());
        }
        self.change(keys, |state| {
            state.lost.iter_mut().filter(|lost| news(lost)).for_each(|lost| lost.told = true);
            Ok(())
        })
    }

    /// The person gives up one of the journal that no answer settles. It goes to [`Self::lost`]
    /// with all other versions of it, and with all that is built on them; they come back from there
    /// if the server has them after all. Refused if the server has had one of them since the
    /// book was opened.
    pub fn give_up(&mut self, keys: &NotebookKeys, id: Txid) -> Result<(), StoreError> {
        let state = self.given_up(id)?;
        self.save(keys, state)?;
        self.known.retain(|id| self.state.journal.iter().any(|entry| entry.txid() == *id));
        Ok(())
    }

    /// What [`Self::give_up`] would give up: this one and all other versions of it. What is built on
    /// them is not said, as no server has that without them. `None`: it would refuse, because the
    /// server has had one of them since the book was opened, or because it is not in the journal.
    ///
    /// That the server has never said to have one is no proof that it lacks it. So a caller offers
    /// this only for those that the server has shown not to have.
    pub fn versions_to_give_up(&self, id: Txid) -> Option<BTreeSet<Txid>> {
        let up = self.given_up(id).ok()?.lost.into_iter().skip(self.state.lost.len());
        Some(up.filter(|lost| lost.why == WhyLost::GivenUp).map(|lost| lost.entry.txid()).collect())
    }

    fn given_up(&self, id: Txid) -> Result<State, StoreError> {
        let mut state = self.state.clone();
        let Some(at) = state.journal.iter().position(|entry| entry.txid() == id) else {
            return Err(StoreError::Refused("not in the journal"));
        };
        let up = |entry| Lost { entry, why: WhyLost::GivenUp, by: None, parent: None, told: false };
        let mut gone = vec![up(state.journal.remove(at))];
        while let Some(at) = state.journal.iter().position(|e| gone.iter().any(|g| rivals(&g.entry.tx, &e.tx))) {
            gone.push(up(state.journal.remove(at)));
        }
        let parent = |e: &Entry| gone.iter().map(|g| g.entry.txid()).find(|id| spends_from(&e.tx, id));
        let mut built = Vec::new();
        while let Some((at, parent)) = state.journal.iter().enumerate().find_map(|(at, e)| {
            let on = built.iter().map(|l: &Lost| l.entry.txid()).find(|id| spends_from(&e.tx, id));
            Some((at, parent(e).or(on)?))
        }) {
            let entry = state.journal.remove(at);
            built.push(Lost { entry, why: WhyLost::BuiltOnLost, by: None, parent: Some(parent), told: false });
        }
        gone.extend(built);
        if gone.iter().any(|lost| self.seen.contains(&lost.entry.txid())) {
            return Err(StoreError::Refused("the server has had it"));
        }
        if gone.iter().any(|lost| state.card_in(&lost.entry).is_some()) {
            state.forget_cards();
        }
        state.lost.extend(gone);
        Ok(state)
    }

    /// Which transactions the server is asked about for [`Self::answer`]: the journal, what was
    /// lost, and what ended that.
    pub fn to_ask(&self) -> BTreeSet<Txid> {
        let lost = self.state.lost.iter().flat_map(|lost| [Some(lost.entry.txid()), lost.by]).flatten();
        self.state.journal.iter().map(Entry::txid).chain(lost).collect()
    }

    pub fn set_proof(&mut self, keys: &NotebookKeys, on: bool) -> Result<(), StoreError> {
        self.change(keys, |state| {
            state.proof = if on { Proof::On } else { Proof::Off };
            Ok(())
        })
    }

    pub fn set_marks(&mut self, keys: &NotebookKeys, note: Txid, marks: Marks) -> Result<(), StoreError> {
        self.change(keys, |state| {
            if marks == Marks::default() {
                state.marks.remove(&note);
            } else {
                state.marks.insert(note, marks);
            }
            Ok(())
        })
    }

    /// Takes the address book that a scan has filled. `before` is the copy that the scan
    /// started from: if the book went on meanwhile, the result is [`StoreError::Changed`], and
    /// the scan is made again.
    pub fn scanned(
        &mut self,
        keys: &NotebookKeys,
        before: &AddressBook,
        after: AddressBook,
    ) -> Result<(), StoreError> {
        if self.state.addresses != *before {
            return Err(StoreError::Changed);
        }
        let ours = after.to_json().and_then(|text| AddressBook::from_json(&text, &self.notebook));
        ours.map_err(StoreError::Addresses)?;
        self.change(keys, |state| {
            state.addresses = after;
            Ok(())
        })
    }

    /// Says in `after`, which the scan has filled, which payments are gone
    /// ([`AddressBook::mark_gone`]): those that a search of the WHOLE notebook has asked for and
    /// did not find. Never the address of something in the journal, which the server may not have
    /// yet, nor of something lost: that may still arrive, also after the owner was told. Any other scan
    /// changes nothing.
    pub fn mark_gone(&self, scan: &NotebookScan, after: &mut AddressBook) -> Result<(), StoreError> {
        if !scan.is_whole() {
            return Ok(());
        }
        let own = self.state.journal.iter().chain(self.state.lost.iter().map(|lost| &lost.entry));
        let paid: BTreeSet<&[u8]> =
            own.flat_map(|entry| entry.tx.outputs()).map(|output| &output.script_pubkey[..]).collect();
        for (chain, index) in after.used().collect::<Vec<_>>() {
            let address = self.notebook.address(chain, index).map_err(StoreError::Addresses)?;
            if scan.history_of(chain, index) == Some(History::None) && !paid.contains(&address.spk[..]) {
                after.mark_gone(chain, index).map_err(StoreError::Addresses)?;
            }
        }
        Ok(())
    }

    /// The address to show for a payment to the notebook ([`AddressBook::next_top_up`]). It is on
    /// the disk as shown before the caller has it, and stays the same until it is paid.
    pub fn top_up(&mut self, keys: &NotebookKeys) -> Result<TopUp, StoreError> {
        let index = self.state.addresses.next_top_up().map_err(StoreError::Addresses)?;
        let last = self.state.top_up;
        let is_paid = |index: &u32| self.state.addresses.is_paid(RECEIVE, *index);
        if let Some(TopUp { before, .. }) = last.filter(|last| last.index == index) {
            return Ok(TopUp { index, before: before.filter(is_paid) }); // that payment can be gone by now
        }
        let now = TopUp { index, before: last.map(|last| last.index).filter(is_paid) };
        self.change(keys, |state| {
            state.top_up = Some(now);
            Ok(now)
        })
    }

    /// Makes the list of own cards again from the chain, as after a restore: for
    /// [`Self::cards_to_find`]. The proof setting stays.
    ///
    /// [`StoreError::Waits`] if an entry of the journal has a card that is not in `found`, and
    /// the server has nothing else that takes its place: the list would miss it.
    ///
    /// `gone` are cards of the list that a search of the whole notebook did not find. The same
    /// write puts those that `found` does not have either into [`Self::gone_cards`]. A card
    /// there that is in `found` again leaves it.
    pub fn cards_from_chain(
        &mut self,
        keys: &NotebookKeys,
        found: &AfterRestore,
        gone: &BTreeSet<CardHash>,
    ) -> Result<(), StoreError> {
        let (cards, carriers) = cards_of(&self.notebook, found)?;
        let network = self.notebook.network();
        let record = |entry: &Entry| CardRecord::of(&entry.tx, network).map(|record| record.hash());
        let is_found = |hash: CardHash| found.cards().iter().any(|(record, _)| record.hash() == hash);
        let is_there = |entry: &Entry| self.known.contains(&entry.txid()) || record(entry).is_some_and(is_found);
        let journal = &self.state.journal;
        let missed = |entry: &Entry| {
            let other = |e: &Entry| e.txid() != entry.txid() && rivals(&e.tx, &entry.tx) && is_there(e);
            record(entry).is_some_and(|hash| !is_found(hash)) && !journal.iter().any(other)
        };
        if journal.iter().any(missed) {
            return Err(StoreError::Waits);
        }
        self.change(keys, |state| {
            state.gone_cards.retain(|g| !gone.contains(&g.card));
            for card in state.cards.cards() {
                let (hash, card) = (card.card().card().hash(card.origin()), card.card().card());
                if gone.contains(&hash) {
                    let (number, name) = (card.number(), card.name().to_owned());
                    state.gone_cards.push(GoneCard { card: hash, number, name, told: false });
                }
            }
            (state.cards, state.cards_to_find) = (cards, false);
            state.carriers.clear();
            state.carry(carriers);
            Ok(())
        })
    }

    /// Takes the change address of the next transaction, before it is built.
    pub fn reserve(&mut self, keys: &NotebookKeys) -> Result<Reservation, StoreError> {
        self.change(keys, |state| state.addresses.reserve_change().map_err(StoreError::Addresses))
    }

    /// Gives the address back: the transaction was not made, or was not confirmed.
    pub fn release(&mut self, keys: &NotebookKeys, reserved: Reservation) -> Result<(), StoreError> {
        self.change(keys, |state| state.addresses.release_change(reserved.id).map_err(StoreError::Addresses))
    }

    /// The transactions of which it is not sure that they were sent: the server did not say
    /// that it has them, or a rival of them that was built later or before.
    pub fn not_sure(&self) -> impl Iterator<Item = &Entry> {
        let known = |entry: &&Entry| self.known.contains(&entry.txid());
        let settled = move |entry: &Entry| self.state.journal.iter().filter(known).any(|k| rivals(&k.tx, &entry.tx));
        self.state.journal.iter().filter(move |entry| !settled(entry))
    }

    /// Whether the server has this very transaction of the journal, as it said last. A rival of it
    /// that is there says nothing of this one.
    pub fn server_has(&self, id: &Txid) -> bool {
        self.known.contains(id)
    }

    /// All of the journal that spend a coin of `id`, with itself: only one of them can be in a block.
    pub fn versions_of(&self, id: &Txid) -> Vec<&Entry> {
        let journal = &self.state.journal;
        let of = journal.iter().find(|entry| entry.txid() == *id);
        journal.iter().filter(|entry| of.is_some_and(|of| rivals(&entry.tx, &of.tx))).collect()
    }

    /// Whether `id` is the last version of a transaction that the server has in an older version
    /// only, and that one in no block that `scan` has seen: what was to take its place did not get
    /// there. An older one that is not in the scan counts too: that shows no absence. It is as
    /// unsure as one of [`Self::not_sure`], and [`send_again`](crate::notebook_send::send_again)
    /// is the way out for both.
    pub fn older_one_waits(&self, id: &Txid, scan: &NotebookScan) -> bool {
        let journal = &self.state.journal;
        let Some(at) = journal.iter().position(|entry| entry.txid() == *id) else { return false };
        let version = |entry: &&Entry| rivals(&entry.tx, &journal[at].tx);
        // A server that cannot say, or is behind, can leave it out of the scan and shows no absence.
        let waits = |entry: &Entry| scan.transactions.get(&entry.txid()).is_none_or(|tx| tx.height.is_none());
        !self.server_has(id)
            && !journal[at + 1..].iter().any(|later| version(&later))
            && journal[..at].iter().filter(version).any(|older| self.server_has(&older.txid()) && waits(older))
    }

    /// Writes down that a confirmed transaction is about to be sent, all in one step: its
    /// journal entry, its change address and every other address of THIS notebook that it pays
    /// as used, and the new card. Only then it gives the bytes. After an error nothing may be
    /// sent, and nothing was given out.
    ///
    /// `card` is the own card whose record the transaction has, `None` if it has none. If it
    /// takes the place of one with an own card and does not have that card itself, the list of
    /// own cards is dropped until [`Self::cards_from_chain`], and this card is not in it either.
    /// Addresses of another notebook of this person that it pays are marked by the next scan
    /// of that one.
    ///
    /// [`StoreError::Waits`] while there is something in [`Self::not_sure`], unless this
    /// transaction takes its place. What takes the place of an entry spends a coin of it and of
    /// each of its rivals, so that only one of all of them can be in a block.
    ///
    /// [`StoreError::TellFirst`] while there is something in [`Self::lost`] that the person was not
    /// told of, unless this transaction takes the place of one there with all its versions, or is
    /// that one. [`StoreError::LostNotAgreed`] and [`StoreError::HighFeeNotAgreed`] if it needs a
    /// yes: that goes with [`Self::save_send_agreed`].
    ///
    /// This is the only way to the bytes. This compiles:
    ///
    /// ```
    /// use app_core::chain::{ChainClient, Transport};
    /// use app_core::notebook_confirm::Facts;
    /// use app_core::notebook_keys::NotebookKeys;
    /// use app_core::notebook_store::{Book, Change, StoreError};
    /// fn send<T: Transport>(
    ///     net: &ChainClient<T>,
    ///     book: &mut Book,
    ///     keys: &NotebookKeys,
    ///     facts: &Facts,
    ///     change: Change,
    /// ) -> Result<(), StoreError> {
    ///     let bytes = book.save_send(keys, facts, change, None)?.into_bytes();
    ///     let _ = net.broadcast(&hex::encode(bytes));
    ///     Ok(())
    /// }
    /// ```
    ///
    /// and this does not:
    ///
    /// ```compile_fail,E0624
    /// use app_core::notebook_confirm::Facts;
    /// fn send_first(facts: &Facts) -> Option<&[u8]> {
    ///     facts.bytes_to_send()
    /// }
    /// ```
    pub fn save_send(
        &mut self,
        keys: &NotebookKeys,
        facts: &Facts,
        change: Change,
        card: Option<&OwnCard>,
    ) -> Result<ToSend, StoreError> {
        self.save_send_agreed(keys, facts, change, card, &Agreed::default())
    }

    /// [`Self::save_send`] with what the person said yes to. It is refused, whoever calls:
    ///
    /// - [`StoreError::LostNotAgreed`] unless [`Agreed::lost`] has all that they were told of and that
    ///   both this one and it could be paid. That is not what this one takes the place of, nor what
    ///   was built on that; and a higher fee or the same once more of what is in the journal pays
    ///   nobody anew, also if somebody gets fewer sats by it. Also if one of `agreed` is not lost any more: it may have arrived.
    /// - [`StoreError::HighFeeNotAgreed`] from [`HIGH_FEE_PER_KVB`] on, unless [`Agreed::high_fee`] is
    ///   this very transaction.
    ///
    /// Those of [`Agreed::lost`] leave [`Self::lost`] in the same write, and only here, so a yes to a
    /// payment that was not sent asks again.
    pub fn save_send_agreed(
        &mut self,
        keys: &NotebookKeys,
        facts: &Facts,
        change: Change,
        card: Option<&OwnCard>,
        agreed: &Agreed<'_>,
    ) -> Result<ToSend, StoreError> {
        let raw = facts.bytes_to_send().ok_or(StoreError::Refused("this transaction must not be sent"))?.to_vec();
        let tx = ParsedTx::parse(&raw).map_err(|_| StoreError::Refused("not a transaction"))?;
        let meant = SentAs::of(facts.what()).ok_or(StoreError::Refused("not a transaction of a notebook"))?;
        if !self.spends_ours(facts, &tx) {
            return Err(StoreError::Refused("a transaction of another notebook"));
        }
        self.may_go(&tx)?;
        self.is_agreed(facts, &tx, agreed)?;

        let mut next = self.state.clone();
        let index = self.take_change(&mut next.addresses, facts, &tx, change)?;
        for output in facts.outputs() {
            if let Role::Own { notebook, place } = output.role {
                if notebook == self.notebook.number() {
                    let marked = next.addresses.mark_used(place.chain as usize, place.index, false);
                    marked.map_err(StoreError::Addresses)?;
                }
            }
        }
        let record = CardRecord::of(&tx, self.notebook.network());
        let has_it = |hash: &CardHash| record.as_ref().is_some_and(|record| record.hash() == *hash);
        let mut replaced = next.journal.iter().filter(|entry| rivals(&entry.tx, &tx));
        if replaced.any(|entry| next.card_in(entry).is_some_and(|hash| !has_it(&hash))) {
            next.forget_cards();
        }
        match (record, card) {
            (None, None) => {}
            (Some(record), Some(card))
                if card.card().hash(record.origin()) == record.hash() && is_ours(&self.notebook, card) =>
            {
                if card.card().network() != self.notebook.network() {
                    return Err(StoreError::Refused("a card of another network"));
                }
                if !next.cards_to_find {
                    let added = next.cards.add(card, record.origin());
                    added.map_err(|_| StoreError::Refused("a card of another network"))?;
                    next.carry([(record.hash(), tx.txid())]);
                }
            }
            _ => return Err(StoreError::Refused("not the card of this transaction")),
        }
        next.journal.retain(|entry| entry.txid() != tx.txid());
        next.journal.push(Entry::new(&raw, index, meant)?);
        let done = |lost: &Lost| lost.told && agreed.lost.contains(&lost.entry.txid());
        next.lost.retain(|lost| lost.entry.txid() != tx.txid() && !done(lost));
        self.save(keys, next)?;
        // Which of the rivals the server has is open again, and so is all that spends from them.
        let journal = &self.state.journal;
        let mut open: Vec<_> = journal.iter().filter(|entry| rivals(&entry.tx, &tx)).collect();
        let mut done = BTreeSet::new();
        while let Some(entry) = open.pop() {
            if done.insert(entry.txid()) {
                open.extend(journal.iter().filter(|child| spends_from(&child.tx, &entry.txid())));
            }
        }
        self.known.retain(|id| !done.contains(id));
        Ok(ToSend(raw))
    }

    /// Whether the key of this notebook signed for input 0. That the signature is right and
    /// that each input is a coin of one notebook, the facts say.
    fn spends_ours(&self, facts: &Facts, tx: &ParsedTx) -> bool {
        let place = facts.inputs().first().and_then(|input| input.place);
        let ours = place.and_then(|p| self.notebook.address(p.chain as usize, p.index).ok());
        let key = tx.inputs().first().and_then(|input| input.witness.get(1));
        ours.zip(key).is_some_and(|(ours, key)| {
            ours.spk == [&[0, 20][..], &hash160::Hash::hash(key).to_byte_array()].concat()
        })
    }

    /// What [`Self::save_send`] asks first; a caller can ask it before anything is signed.
    pub(crate) fn may_go(&self, tx: &ParsedTx) -> Result<(), StoreError> {
        let journal = &self.state.journal;
        let replaced: Vec<_> = journal.iter().filter(|entry| rivals(&entry.tx, tx)).collect();
        let theirs = journal.iter().filter(|entry| replaced.iter().any(|r| rivals(&r.tx, &entry.tx)));
        if theirs.into_iter().any(|entry| !rivals(&entry.tx, tx)) {
            return Err(StoreError::Refused("this could be paid beside what it replaces"));
        }
        // Beside one that was lost nothing goes before the person knows of it. What takes the
        // place of one takes that of its other versions too.
        let lost: Vec<&Lost> = self.state.lost.iter().filter(|lost| !lost.told).collect();
        let instead: Vec<_> = lost.iter().filter(|lost| rivals(&lost.entry.tx, tx)).collect();
        let version = |l: &Lost| instead.iter().any(|i| rivals(&i.entry.tx, &l.entry.tx));
        let beside = lost.iter().any(|l| version(l) && !rivals(&l.entry.tx, tx));
        if !lost.is_empty() && (instead.is_empty() || beside) {
            return Err(StoreError::TellFirst);
        }
        let mut open = self.not_sure().peekable();
        if open.peek().is_some() && !open.any(|entry| rivals(&entry.tx, tx)) {
            return Err(StoreError::Waits);
        }
        Ok(())
    }

    /// The two questions of [`Self::save_send_agreed`].
    fn is_agreed(&self, facts: &Facts, tx: &ParsedTx, agreed: &Agreed<'_>) -> Result<(), StoreError> {
        let told = || self.state.lost.iter().filter(|lost| lost.told);
        let is_told = |id: &Txid| told().any(|lost| lost.entry.txid() == *id);
        let asked = |lost: &Lost| agreed.lost.contains(&lost.entry.txid());
        let gone = self.gone_with(tx);
        let beside = !self.pays_nobody_anew(facts, tx) && told().any(|l| !gone.contains(&l.entry.txid()) && !asked(l));
        if beside || !agreed.lost.iter().all(is_told) {
            return Err(StoreError::LostNotAgreed);
        }
        // A fee that is not known is none that anybody agreed to.
        let is_high = facts.fee_per_kvb().is_none_or(|rate| rate >= HIGH_FEE_PER_KVB);
        if is_high && agreed.high_fee != Some(tx.txid()) {
            return Err(StoreError::HighFeeNotAgreed);
        }
        Ok(())
    }

    /// What cannot be in a block with `tx`: all that spend a coin of it, and what is built on those.
    fn gone_with(&self, tx: &ParsedTx) -> BTreeSet<Txid> {
        let all = || self.state.journal.iter().chain(self.state.lost.iter().map(|lost| &lost.entry));
        let mut gone: BTreeSet<Txid> = all().filter(|entry| rivals(&entry.tx, tx)).map(Entry::txid).collect();
        while let Some(entry) =
            all().find(|e| !gone.contains(&e.txid()) && gone.iter().any(|id| spends_from(&e.tx, id)))
        {
            gone.insert(entry.txid());
        }
        gone
    }

    /// Whether this is an address of the notebook: one that was given, one that can be given now, or
    /// that of any card.
    pub fn gives(&self, script: &[u8]) -> bool {
        self.addresses().gives(&self.notebook, script)
    }

    /// Whether it takes the place of something in the journal and pays nobody more than that one: it
    /// spends all coins of that one, so it keeps out all that that one kept out, and each output to
    /// others is one of the replaced one too, to the same script and with as many sats or fewer. Who
    /// gets the rest of a notebook gets fewer when the fee is raised. The replaced one is what
    /// waits, never what was lost.
    fn pays_nobody_anew(&self, facts: &Facts, tx: &ParsedTx) -> bool {
        let spends = |coin: &Outpoint| tx.inputs().iter().any(|input| input.spends == *coin);
        let is_other = |role: &Role| matches!(role, Role::Recipient { .. } | Role::Unknown);
        let mut now: Vec<_> = facts.outputs().iter().filter(|o| is_other(&o.role)).map(|o| (o.script.as_slice(), o.sats)).collect();
        // The largest first, and each takes the largest that is left to its script: if that is too
        // small, no other way to pair them fits either.
        now.sort_unstable_by(|a, b| b.cmp(a));
        self.state.journal.iter().filter(|entry| entry.tx.inputs().iter().all(|i| spends(&i.spends))).any(|entry| {
            let mut before: Vec<_> = entry.tx.outputs().iter().map(|o| (o.script_pubkey.as_slice(), o.value)).collect();
            before.sort_unstable_by(|a, b| b.cmp(a));
            now.iter().all(|(script, sats)| {
                let at = before.iter().position(|(of, had)| of == script && had >= sats);
                at.map(|at| before.remove(at)).is_some()
            })
        })
    }

    /// Settles the change address. Gives its index if the transaction has a change.
    fn take_change(
        &self,
        addresses: &mut AddressBook,
        facts: &Facts,
        tx: &ParsedTx,
        change: Change,
    ) -> Result<Option<u32>, StoreError> {
        let before = |index| {
            let lost = self.state.lost.iter().map(|lost| &lost.entry);
            self.state.journal.iter().chain(lost).any(|entry| entry.change == Some(index) && rivals(&entry.tx, tx))
        };
        let output = facts.outputs().iter().find(|output| output.role == Role::Change);
        let index = match change {
            Change::Reserved(r) if addresses.pending_change().any(|p| p == r) => r.index,
            Change::AsBefore(index) if before(index) => index,
            Change::None if output.is_none() => return Ok(None),
            _ => return Err(StoreError::Refused("the change address was not reserved")),
        };
        let Some(output) = output else {
            if let Change::Reserved(r) = change {
                addresses.release_change(r.id).map_err(StoreError::Addresses)?;
            }
            return Ok(None);
        };
        if !self.notebook.address(CHANGE, index).is_ok_and(|address| address.spk == output.script) {
            return Err(StoreError::Refused("the change goes to another address"));
        }
        let taken = match change {
            Change::Reserved(r) => addresses.mark_sent(r.id),
            _ => addresses.mark_used(CHANGE, index, false),
        };
        taken.map_err(StoreError::Addresses)?;
        Ok(Some(index))
    }

    /// What the server says of the transactions of [`Self::to_ask`], at every start and after
    /// each send. One that is in a block is known. A block can still be replaced, so only from
    /// [`FINAL`] confirmations on it leaves the journal, and with it its rivals and what spends
    /// their outputs. The same number is needed for [`Answer::Never`] and
    /// [`Answer::CoinNeverMade`], whose bytes are checked here, with the signature. With fewer
    /// confirmations nothing changes, and it is asked again later. If the bytes do not show it,
    /// the result is [`StoreError::NotShown`], AFTER all other answers were applied and saved.
    ///
    /// What will not be in a block and has nothing in its place goes to [`Self::lost`] in the
    /// same write. If one of these had an own card, the newest card is not known until
    /// [`Self::cards_from_chain`].
    ///
    /// **A lost one that the server has after all** ([`Answer::Waiting`] or
    /// [`Answer::InBlock`]) goes back into the journal, with the lost ones whose outputs it
    /// spends, and is treated as every other one there. It stays lost, and nothing changes:
    ///
    /// - until the same `answers` say that the final transaction that ended it, if one did, is not
    ///   final any more. Both cannot be true, and the final one counts;
    /// - if it is in no final block and what it spends from is not here any more. Nothing could
    ///   ever settle it, and the notebook would wait for it for ever.
    ///
    /// **A server that lies** can still make up the confirmations, of the entry and of a
    /// spender that was really signed and never got into a block. It cannot make up a spender.
    pub fn answer(&mut self, keys: &NotebookKeys, answers: &[(Txid, Answer)]) -> Result<(), StoreError> {
        let (mut next, mut known) = (self.state.clone(), self.known.clone());
        for (id, answer) in answers {
            if matches!(answer, Answer::Waiting | Answer::InBlock { confirmations: 1.. }) {
                self.seen.insert(*id);
            }
        }
        let mut not_shown = Vec::new();
        next.take_back(answers);
        for (id, answer) in answers {
            let Some(at) = next.journal.iter().position(|entry| entry.txid() == *id) else {
                continue;
            };
            match answer {
                Answer::NoAnswer => {}
                Answer::NotKnown => drop(known.remove(id)),
                Answer::Waiting => drop(known.insert(*id)),
                Answer::InBlock { confirmations } if *confirmations >= FINAL => {
                    next.in_block(at, *confirmations)?;
                }
                Answer::InBlock { confirmations: 0 } => {}
                Answer::InBlock { .. } => drop(known.insert(*id)),
                Answer::Never { spender, coin_from, confirmations } => {
                    let by = takes_a_coin(spender, coin_from, &next.journal[at].tx);
                    let why = WhyLost::CoinSpent { confirmations: *confirmations };
                    match by {
                        None => not_shown.push(*id),
                        Some(by) if *confirmations >= FINAL => next.ended(at, why, by),
                        Some(_) => {}
                    }
                }
                Answer::CoinNeverMade { made_by, spender, coin_from, confirmations } => {
                    let maker = ParsedTx::parse(made_by).ok();
                    let maker = maker.filter(|maker| spends_from(&next.journal[at].tx, &maker.txid()));
                    let by = maker.and_then(|maker| takes_a_coin(spender, coin_from, &maker));
                    let why = WhyLost::CoinNeverMade { confirmations: *confirmations };
                    match by.filter(|by| by != id) {
                        None => not_shown.push(*id),
                        Some(by) if *confirmations >= FINAL => next.ended(at, why, by),
                        Some(_) => {}
                    }
                }
            }
        }
        if next.ids() != self.state.ids() || self.highest != self.state.highest {
            self.save(keys, next)?;
        }
        known.retain(|id| self.state.journal.iter().any(|entry| entry.txid() == *id));
        self.known = known;
        if not_shown.is_empty() { Ok(()) } else { Err(StoreError::NotShown(NotShown(not_shown))) }
    }
}

fn spent_by(tx: &ParsedTx) -> Vec<Outpoint> {
    tx.inputs().iter().map(|input| input.spends).collect()
}

fn spends_from(tx: &ParsedTx, made_by: &Txid) -> bool {
    tx.inputs().iter().any(|input| split_outpoint(&input.spends).0 == *made_by)
}

/// The id of `spender`, if it is another transaction that spends a coin of `tx` and the owner of
/// the coin signed it.
fn takes_a_coin(spender: &[u8], coin_from: &[u8], tx: &ParsedTx) -> Option<Txid> {
    let (other, before) = (ParsedTx::parse(spender).ok()?, ParsedTx::parse(coin_from).ok()?);
    let id = other.txid();
    let signed = |coin| Signed::check_spend(&id, spender, coin, &before).is_ok();
    (id != tx.txid() && tx.inputs().iter().any(|input| signed(&input.spends))).then_some(id)
}

impl State {
    /// The hash of the own card that the list has from this transaction.
    fn card_in(&self, entry: &Entry) -> Option<CardHash> {
        let hash = CardRecord::of(&entry.tx, self.cards.network())?.hash();
        (self.carriers.get(&hash) == Some(&entry.txid())).then_some(hash)
    }

    /// The only way of a card into `carriers`. One that was gone is there again: recorded again
    /// from the same coin it has the same hash.
    fn carry(&mut self, cards: impl IntoIterator<Item = (CardHash, Txid)>) {
        self.carriers.extend(cards);
        self.gone_cards.retain(|gone| !self.carriers.contains_key(&gone.card));
    }

    /// Which own cards there are is not known until the chain was asked.
    fn forget_cards(&mut self) {
        self.cards = WrittenCards::before_restore(self.cards.network());
        self.carriers.clear();
        self.cards_to_find = true;
    }

    /// What is in the journal, and what was lost, with whether the person was told.
    fn ids(&self) -> (Vec<Txid>, Vec<(Txid, bool)>) {
        let lost = self.lost.iter().map(|lost| (lost.entry.txid(), lost.told));
        (self.journal.iter().map(Entry::txid).collect(), lost.collect())
    }

    /// Whether a transaction that was prepared from one of them can go out with the other. The
    /// addresses are left out: a reservation is checked by itself.
    fn prepares_the_same(&self, other: &Self) -> bool {
        let State { cards_to_find, settled, gone_cards, carriers, .. } = self;
        // `carriers` has each card of the list, by its hash.
        self.ids() == other.ids()
            && (cards_to_find, settled) == (&other.cards_to_find, &other.settled)
            && (gone_cards, carriers) == (&other.gone_cards, &other.carriers)
    }

    /// Puts what was lost and is there after all back into the journal: see [`Book::answer`].
    fn take_back(&mut self, answers: &[(Txid, Answer)]) {
        let said = |id: Txid| answers.iter().filter(move |(of, _)| *of == id).map(|(_, answer)| answer);
        let not_final = |answer: &Answer| match answer {
            Answer::NotKnown | Answer::Waiting => true,
            Answer::InBlock { confirmations } => (1..FINAL).contains(confirmations),
            Answer::NoAnswer | Answer::Never { .. } | Answer::CoinNeverMade { .. } => false,
        };
        let is_final = |answer: &Answer| matches!(answer, Answer::InBlock { confirmations } if *confirmations >= FINAL);
        let open = |lost: &Lost| {
            lost.by.is_none_or(|by| said(by).any(not_final) && !said(by).any(is_final))
        };

        let mut back = BTreeSet::new();
        for lost in self.lost.iter().filter(|lost| open(lost)) {
            let id = lost.entry.txid();
            let in_final = said(id).any(is_final);
            let there = |answer| matches!(answer, &Answer::Waiting | &Answer::InBlock { confirmations: 1.. });
            if !in_final && !said(id).any(there) {
                continue;
            }
            let (mut line, mut parent, mut whole) = (vec![id], lost.parent, true);
            while let Some(id) = parent {
                if self.journal.iter().any(|entry| entry.txid() == id) {
                    break;
                }
                let Some(before) = self.lost.iter().find(|lost| lost.entry.txid() == id && open(lost)) else {
                    whole = false;
                    break;
                };
                line.push(id);
                parent = before.parent;
            }
            if whole {
                back.extend(line);
            } else if in_final {
                back.insert(id);
            }
        }
        // The other versions of one that was given up are as open as it is.
        loop {
            let is_back = |lost: &Lost| back.contains(&lost.entry.txid());
            let version = |lost: &&Lost| {
                let mut there = self.lost.iter().filter(|other| is_back(other));
                lost.why == WhyLost::GivenUp && !is_back(lost) && there.any(|o| rivals(&o.entry.tx, &lost.entry.tx))
            };
            let Some(id) = self.lost.iter().find(version).map(|lost| lost.entry.txid()) else { break };
            back.insert(id);
        }
        let (found, lost): (Vec<_>, _) =
            std::mem::take(&mut self.lost).into_iter().partition(|lost| back.contains(&lost.entry.txid()));
        self.lost = lost;
        for Lost { entry, .. } in found {
            // The list of own cards was made without this one.
            if CardRecord::of(&entry.tx, self.cards.network()).is_some() && self.card_in(&entry).is_none() {
                self.forget_cards();
            }
            self.journal.push(entry);
        }
    }

    /// The entry at `at` can never be made, because `by` is final.
    fn ended(&mut self, at: usize, why: WhyLost, by: Txid) {
        let entry = self.journal.remove(at);
        self.never(vec![Lost { entry, why, by: Some(by), parent: None, told: false }], None);
    }

    fn in_block(&mut self, at: usize, confirmations: u32) -> Result<(), StoreError> {
        let made = self.journal.remove(at);
        if let Some(index) = made.change {
            self.addresses.mark_used(CHANGE, index, true).map_err(StoreError::Addresses)?;
        }
        if classify(&made.tx).is_step() {
            self.settled.steps.insert(made.txid());
        }
        let record = CardRecord::of(&made.tx, self.cards.network());
        self.settled.cards.extend(record.iter().map(CardRecord::hash));
        if classify(&made.tx).is_step() || record.is_some() {
            self.final_spends.insert(made.txid(), spent_by(&made.tx));
        }
        if record.is_some_and(|record| !self.carriers.contains_key(&record.hash())) {
            self.forget_cards();
        }
        self.carried_by(&made);
        // What the person gave up has this in its place now.
        self.lost.retain(|lost| lost.by.is_some() || !rivals(&lost.entry.tx, &made.tx));
        let (dead, rest): (Vec<_>, _) =
            std::mem::take(&mut self.journal).into_iter().partition(|e| rivals(&e.tx, &made.tx));
        self.journal = rest;
        let why = WhyLost::CoinSpent { confirmations };
        let ended = |entry| Lost { entry, why, by: Some(made.txid()), parent: None, told: false };
        self.never(dead.into_iter().map(ended).collect(), Some(&made));
        Ok(())
    }

    /// The own card in a transaction has it as its carrier from now on.
    fn carried_by(&mut self, entry: &Entry) {
        let record = CardRecord::of(&entry.tx, self.cards.network());
        if let Some(carrier) = record.and_then(|record| self.carriers.get_mut(&record.hash())) {
            *carrier = entry.txid();
        }
    }

    /// `dead` have left the journal. What spends their outputs leaves it too. Those with nothing
    /// in their place are lost.
    fn never(&mut self, mut dead: Vec<Lost>, made: Option<&Entry>) {
        while let Some(Lost { entry, why, by, parent, told }) = dead.pop() {
            let id = entry.txid();
            let (more, rest): (Vec<_>, _) =
                std::mem::take(&mut self.journal).into_iter().partition(|e| spends_from(&e.tx, &id));
            self.journal = rest;
            let built = |entry| Lost { entry, why: WhyLost::BuiltOnLost, by, parent: Some(id), told: false };
            dead.extend(more.into_iter().map(built));

            let others = self.journal.iter().chain(dead.iter().map(|lost| &lost.entry)).chain(made);
            let instead: Vec<Entry> = others.filter(|e| rivals(&e.tx, &entry.tx)).cloned().collect();
            if let Some(hash) = self.card_in(&entry) {
                let network = self.cards.network();
                let has_it = |e: &&Entry| CardRecord::of(&e.tx, network).is_some_and(|r| r.hash() == hash);
                match instead.iter().find(has_it) {
                    Some(other) => self.carried_by(other),
                    None => self.forget_cards(),
                }
            }
            if instead.is_empty() {
                self.lost.push(Lost { entry, why, by, parent, told });
            }
        }
    }

    fn to_json(&self) -> Result<String, StoreError> {
        let failed = || StoreError::Refused("the book cannot be saved");
        let value = |text: String| serde_json::from_str(&text).map_err(|_| failed());
        let carriers = self.cards.cards().map(|card| {
            let carrier = self.carriers.get(&card.card().card().hash(card.origin()));
            carrier.map(txid_hex).ok_or_else(failed)
        });
        let block = |block: &SeenBlock| SavedBlock { height: block.height, txid: txid_hex(&block.of) };
        let saved = SavedBook {
            addresses: value(self.addresses.to_json().map_err(StoreError::Addresses)?)?,
            cards: value(self.cards.to_json())?,
            carriers: carriers.collect::<Result<_, _>>()?,
            cards_to_find: self.cards_to_find,
            unseen_end: self.unseen_end,
            final_steps: self.settled.steps.iter().map(txid_hex).collect(),
            final_cards: self.settled.cards.iter().map(hex::encode).collect(),
            final_spends: self
                .final_spends
                .iter()
                .map(|(id, coins)| SavedSpends { txid: txid_hex(id), coins: coins.iter().map(hex::encode).collect() })
                .collect(),
            highest: self.highest.chosen.as_ref().map(block),
            claims: Some(self.highest.claims.iter().map(block).collect()),
            gone_cards: self
                .gone_cards
                .iter()
                .map(|gone| SavedGone {
                    card: hex::encode(gone.card),
                    number: gone.number,
                    name: gone.name.clone(),
                    told: gone.told,
                })
                .collect(),
            proof: self.proof,
            journal: self.journal.iter().map(Entry::to_saved).collect(),
            lost: self
                .lost
                .iter()
                .map(|lost| SavedLost {
                    entry: lost.entry.to_saved(),
                    why: lost.why,
                    by: lost.by.as_ref().map(txid_hex),
                    parent: lost.parent.as_ref().map(txid_hex),
                    told: lost.told,
                })
                .collect(),
            marks: self
                .marks
                .iter()
                .map(|(note, m)| SavedMarks {
                    txid: txid_hex(note),
                    read: m.read,
                    hidden: m.hidden,
                    verified_by_you: m.verified_by_you,
                    sender: m.sender.map(hex::encode),
                })
                .collect(),
            top_up: self.top_up,
        };
        serde_json::to_string(&saved).map_err(|_| failed())
    }

    /// The one reader of a book file: at the start, and before each write.
    fn read(
        bytes: &[u8],
        keys: &NotebookKeys,
        read_cards: impl FnOnce(&str) -> Result<WrittenCards, SavedCardsError>,
    ) -> Result<Self, Bad> {
        let (version, body) = open_frame(keys.book_key(), bytes).ok_or(Bad::Unreadable)?;
        if version > BOOK_VERSION {
            return Err(Bad::Newer);
        }
        Self::from_json(body, keys.notebook(), read_cards)
    }

    /// After the MAC was checked. Pending reservations are dropped: [`Book::save_send`] settles
    /// one in the write that comes before the bytes.
    fn from_json(
        text: &str,
        notebook: &Notebook,
        read_cards: impl FnOnce(&str) -> Result<WrittenCards, SavedCardsError>,
    ) -> Result<Self, Bad> {
        fn no<E>(_: E) -> Bad {
            Bad::Unreadable
        }
        let saved: SavedBook = serde_json::from_str(text).map_err(no)?;
        let addresses = saved.addresses.to_string();
        check_version(&addresses, ADDRESSES_VERSION.into())?;
        let mut addresses = AddressBook::from_json(&addresses, notebook).map_err(no)?;
        addresses.settle_pending(|_| Settle::Dropped).map_err(no)?;

        let cards = saved.cards.to_string();
        check_version(&cards, SAVED_CARDS_VERSION)?;
        let cards = read_cards(&cards).map_err(|e| match e {
            SavedCardsError::NewerVersion => Bad::Newer,
            SavedCardsError::Unreadable | SavedCardsError::OtherNotebook => Bad::Unreadable,
        })?;
        if cards.cards().count() != saved.carriers.len() {
            return Err(Bad::Unreadable);
        }
        let mut carriers = Carriers::new();
        for (card, carrier) in cards.cards().zip(&saved.carriers) {
            carriers.insert(card.card().card().hash(card.origin()), txid_from_hex(carrier).map_err(no)?);
        }

        let cards_to_find = saved.cards_to_find;
        if cards_to_find && !matches!(cards.present(), Present::NotKnown) {
            return Err(Bad::Unreadable);
        }
        let mut seen = BTreeSet::new();
        let mut entry = |saved| {
            let entry = Entry::from_saved(saved).ok_or(Bad::Unreadable)?;
            if seen.insert(entry.txid()) { Ok(entry) } else { Err(Bad::Unreadable) }
        };
        let journal = saved.journal.into_iter().map(&mut entry).collect::<Result<_, Bad>>()?;
        let mut lost = Vec::new();
        for SavedLost { entry: saved, why, by, parent, told } in saved.lost {
            let id = |text: Option<String>| text.as_deref().map(txid_from_hex).transpose().map_err(no);
            lost.push(Lost { entry: entry(saved)?, why, by: id(by)?, parent: id(parent)?, told });
        }
        let card_hash = |text: String| {
            let mut hash = CardHash::default();
            hex::decode_to_slice(text, &mut hash).map(|()| hash)
        };
        let mut settled = Settled::none();
        for step in &saved.final_steps {
            if !settled.steps.insert(txid_from_hex(step).map_err(no)?) {
                return Err(Bad::Unreadable);
            }
        }
        for card in saved.final_cards {
            if !settled.cards.insert(card_hash(card).map_err(no)?) {
                return Err(Bad::Unreadable);
            }
        }
        let mut final_spends = BTreeMap::new();
        for SavedSpends { txid, coins } in saved.final_spends {
            let coin = |text: String| {
                let mut coin: Outpoint = [0; 36];
                hex::decode_to_slice(text, &mut coin).map(|()| coin)
            };
            let coins = coins.into_iter().map(coin).collect::<Result<Vec<_>, _>>().map_err(no)?;
            if final_spends.insert(txid_from_hex(&txid).map_err(no)?, coins).is_some() {
                return Err(Bad::Unreadable);
            }
        }
        let block = |SavedBlock { height, txid }| Ok(SeenBlock { height, of: txid_from_hex(&txid).map_err(no)? });
        let highest = saved.highest.map(block).transpose()?;
        let highest = match saved.claims {
            Some(claims) => SeenBlocks { chosen: highest, claims: claims.into_iter().map(block).collect::<Result<_, _>>()? },
            None => SeenBlocks { chosen: None, claims: highest.into_iter().collect() },
        };
        let mut gone_cards: Vec<GoneCard> = Vec::new();
        for SavedGone { card, number, name, told } in saved.gone_cards {
            let card = card_hash(card).map_err(no)?;
            if carriers.contains_key(&card) || gone_cards.iter().any(|gone| gone.card == card) {
                return Err(Bad::Unreadable);
            }
            gone_cards.push(GoneCard { card, number, name, told });
        }
        let mut marks = BTreeMap::new();
        for m in saved.marks {
            let sender = m.sender.map(card_hash);
            let given = Marks {
                read: m.read,
                hidden: m.hidden,
                verified_by_you: m.verified_by_you,
                sender: sender.transpose().map_err(no)?,
            };
            if marks.insert(txid_from_hex(&m.txid).map_err(no)?, given).is_some() {
                return Err(Bad::Unreadable);
            }
        }
        let (proof, top_up) = (saved.proof, saved.top_up);
        // The even ones are mailboxes.
        let shown = top_up.iter().flat_map(|shown| [Some(shown.index), shown.before]).flatten();
        if shown.into_iter().any(|index| index % 2 == 0 || notebook.address(RECEIVE, index).is_err()) {
            return Err(Bad::Unreadable);
        }
        Ok(State { addresses, cards, carriers, cards_to_find, settled, final_spends, highest, gone_cards, proof, journal, lost, marks, top_up, unseen_end: saved.unseen_end })
    }
}

/// The saved form, behind the first line. No `serde(default)`: a field that is missing is a
/// damaged file, also one that may be empty.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedBook {
    /// As [`AddressBook::to_json`] and [`WrittenCards::to_json`] give them, each with a
    /// version of its own.
    addresses: serde_json::Value,
    cards: serde_json::Value,
    /// For each of the cards, in their order.
    carriers: Vec<String>,
    cards_to_find: bool,
    /// [`Settled`]
    final_steps: Vec<String>,
    final_cards: Vec<String>,
    final_spends: Vec<SavedSpends>,
    #[serde(deserialize_with = "Option::deserialize")]
    highest: Option<SavedBlock>,
    /// [`SeenBlocks::claims`]. The one field that may be missing: a file of before does not say who named
    /// its highest block, so that one is only a claim.
    #[serde(default)]
    claims: Option<Vec<SavedBlock>>,
    unseen_end: bool,
    gone_cards: Vec<SavedGone>,
    proof: Proof,
    journal: Vec<SavedEntry>,
    lost: Vec<SavedLost>,
    marks: Vec<SavedMarks>,
    #[serde(deserialize_with = "Option::deserialize")]
    top_up: Option<TopUp>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedEntry {
    txid: String,
    raw: String,
    #[serde(deserialize_with = "Option::deserialize")]
    change: Option<u32>,
    meant: SentAs,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedLost {
    entry: SavedEntry,
    why: WhyLost,
    #[serde(deserialize_with = "Option::deserialize")]
    by: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    parent: Option<String>,
    told: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedSpends {
    txid: String,
    /// As in a transaction: 32 bytes of the id and 4 of the index.
    coins: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedBlock {
    height: u64,
    txid: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedGone {
    card: String,
    number: u8,
    name: String,
    told: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedMarks {
    txid: String,
    read: bool,
    hidden: bool,
    verified_by_you: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    sender: Option<String>,
}

#[cfg(test)]
#[path = "notebook_store_tests.rs"]
mod tests;
