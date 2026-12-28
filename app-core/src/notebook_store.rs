//! The files of the notebooks of the new note format, one set for each network and phrase
//! (`fp8` is the phrase's fingerprint, [`crate::identity::index_fp8`]):
//!
//! | File | Holds | Read | OS backup |
//! |---|---|---|---|
//! | `nbk-index-<net>-<fp8>.json` | the list: number, name, archived, last balance and count | while locked | yes |
//! | `nbk-book-<net>-<fp8>-<n>.json` | [`Book`]: addresses, own cards, proof setting, journal, marks | unlocked | no: an old copy could name an old card |
//! | `nbk-scan-<net>-<fp8>-<n>.json` | [`NotebookScan`] | while locked | no |
//!
//! The contacts file (`nbk-cards-`) is not here yet. No key, phrase, password or opened
//! private text is in any of them.
//!
//! **What protects a file.** Nothing here is encrypted: who can read a book sees which
//! addresses are used, the names of the own cards, the journal and the marks. The book is
//! AUTHENTICATED, with a key from the phrase that is never saved ([`NotebookKeys`]). Its
//! first line is `graffito-book <version> <mac>`, and the MAC covers the network, the
//! fingerprint, the number, the kind of file, the version and all that follows. It is checked
//! before anything else is read. So nobody without the phrase can change a book or put that
//! of another notebook in its place. An OLDER book of the same notebook passes: only a
//! search of the chain finds that. This line stays the same in every later version, or an
//! older app would take the book for a damaged one. The index and the scan are read without
//! the phrase, so they are not authenticated.
//!
//! **Reading** says one of four things: there is no file, it is good, a newer version of the
//! app wrote it (it stays as it is, byte for byte), or it cannot be read. That last file is
//! renamed to `….aside-1`, `-2` and so on, never deleted and never written over. A disk that
//! does not answer is an error and changes nothing.
//!
//! **Writing** replaces the whole file at once ([`write_atomic`]), and only if it still is
//! what this program read or wrote last: a second writer gets [`StoreError::Changed`] and
//! reads again. The lock is one of this process. Two processes that write in the same moment
//! are not kept apart. After ANY error of a write it is not known which of the two versions
//! is on the disk; both are whole. The one in memory stays the old one.
//!
//! **A book is new or restored.** Only [`Files::new_notebook`] starts one without a search,
//! and only for a number that the index does not have. If the book of a notebook is missing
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
//! - the saved bytes are not sent again. An [`Entry`] does not give them.
//!
//! No error and no `Debug` here shows an address, a name, a text or a path.

use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use bitcoin::hashes::{hash160, Hash};
use notes_core::note_format::card::CardHash;
use notes_core::note_format::card_record::{CardRecord, SavedCardsError, WrittenCards, SAVED_CARDS_VERSION};
use notes_core::note_format::own_cards::{AfterRestore, OwnCard, OwnCards};
use notes_core::note_format::parse::{split_outpoint, ParsedTx, Txid};
use notes_core::Network;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::chain::places::{txid_from_hex, txid_hex};
use crate::notebook_account::{AddressBook, Notebook, Reservation, Settle, BOOK_VERSION as ADDRESSES_VERSION, CHANGE};
use crate::notebook_confirm::{Facts, Role, What};
use crate::notebook_keys::{BookKey, NotebookKeys};
use crate::notebook_scan::{NotebookScan, SCAN_VERSION};
use crate::secret_file::write_atomic;
use crate::Error;

/// The versions of the index and of the book that this code reads and writes. A change of
/// any part of a file that an older app must not drop needs a new one.
pub const INDEX_VERSION: u64 = 1;
pub const BOOK_VERSION: u64 = 1;

const BOOK_MARK: &str = "graffito-book ";
const BOOK_KIND: &str = "nbk-book";

/// Why nothing was done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    /// The disk refused, or did not answer.
    Disk(ErrorKind),
    /// The file is no longer the one that was read: read it again.
    Changed,
    /// It is not sure whether an earlier transaction of this notebook was sent
    /// ([`Book::not_sure`]). Nothing else is sent before that is known.
    Waits,
    /// The caller mixed something up.
    Refused(&'static str),
    /// From the address book.
    Addresses(Error),
}

impl core::fmt::Display for StoreError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            StoreError::Disk(kind) => write!(f, "a notebook file: {kind}"),
            StoreError::Changed => f.write_str("the notebook file was changed meanwhile"),
            StoreError::Waits => f.write_str("it is not known whether an earlier transaction was sent"),
            StoreError::Refused(why) => f.write_str(why),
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
    in_backup: bool,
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
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedIndex {
    version: u64,
    network: String,
    phrase: String,
    notebooks: Vec<IndexRow>,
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

/// The files of one phrase on one network. Holds no secret.
#[derive(Clone)]
pub struct Files {
    dir: PathBuf,
    network: Network,
    phrase: String,
    no_backup: Arc<dyn Fn(&Path) + Send + Sync>,
}

/// One writer at a time: [`write_atomic`] has one name for its unfinished file.
static DISK: Mutex<()> = Mutex::new(());

impl Files {
    /// `phrase` is the fingerprint of [`crate::identity::index_fp8`]. `no_backup` takes a file
    /// out of the backup of the system. That mark is lost with every write, so it is called
    /// after each one, and when a file is read.
    pub fn new(
        dir: &Path,
        network: Network,
        phrase: &str,
        no_backup: impl Fn(&Path) + Send + Sync + 'static,
    ) -> Result<Self, StoreError> {
        if phrase.len() != 8 || !phrase.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return Err(StoreError::Refused("not the fingerprint of a phrase"));
        }
        Ok(Files { dir: dir.into(), network, phrase: phrase.into(), no_backup: Arc::new(no_backup) })
    }

    fn slot<T>(&self, kind: &str, number: Option<u32>) -> Slot<T> {
        let number = number.map(|n| format!("-{n}")).unwrap_or_default();
        let name = format!("{kind}-{}-{}{number}.json", self.network.as_str(), self.phrase);
        Slot { path: self.dir.join(name), seen: None, in_backup: kind == "nbk-index", of: PhantomData }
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
        let _one = DISK.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(bytes) = read_file(&slot.path)? else {
            return Ok(Read::NoneYet(slot));
        };
        match parse(&bytes) {
            Ok(value) => {
                self.keep_out(&slot, &slot.path);
                slot.seen = Some(Sha256::digest(&bytes).into());
                Ok(Read::Good(value, slot))
            }
            Err(Bad::Newer) => Ok(Read::Newer),
            Err(Bad::Unreadable) => {
                let aside = set_aside(&slot.path)?;
                self.keep_out(&slot, &aside);
                Ok(Read::SetAside(slot))
            }
        }
    }

    fn keep_out<T>(&self, slot: &Slot<T>, path: &Path) {
        if !slot.in_backup {
            (self.no_backup)(path);
        }
    }

    /// The one way of a notebook file to the disk.
    fn write<T>(&self, slot: &mut Slot<T>, bytes: &[u8]) -> Result<(), StoreError> {
        let _one = DISK.lock().unwrap_or_else(PoisonError::into_inner);
        let there = read_file(&slot.path)?.map(|bytes| <[u8; 32]>::from(Sha256::digest(bytes)));
        if there != slot.seen {
            return Err(StoreError::Changed);
        }
        #[cfg(test)]
        tests::fault(&slot.path, bytes)?;
        write_atomic(&slot.path, bytes).map_err(disk)?;
        self.keep_out(slot, &slot.path);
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
            let index = Index { notebooks: saved.notebooks };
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
    /// Refused for a number that the index has or that has a book: that one exists, and an
    /// empty book would give its addresses again. After a stop between the two writes the
    /// notebook has a row and no book, and is restored.
    ///
    /// For a phrase that may have been used before, the caller searches the chain first.
    pub fn new_notebook(
        &self,
        keys: &NotebookKeys,
        slot: &mut Slot<Index>,
        index: &mut Index,
        name: &str,
    ) -> Result<Book, StoreError> {
        self.check_keys(keys)?;
        let notebook = keys.notebook();
        let number = notebook.number();
        let book = self.slot("nbk-book", Some(number));
        if index.notebooks.iter().any(|row| row.number == number) || read_file(&book.path)?.is_some() {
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
            proof: Proof::On,
            journal: Vec::new(),
            marks: BTreeMap::new(),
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
            Box::new(Restoring { files: self.clone(), slot, notebook: notebook.clone(), why })
        };
        let read = self.read(self.slot("nbk-book", Some(notebook.number())), |bytes| {
            let (version, body) = open_frame(keys.book_key(), bytes).ok_or(Bad::Unreadable)?;
            if version > BOOK_VERSION {
                return Err(Bad::Newer);
            }
            State::from_json(body, notebook, own)
        });
        Ok(match read? {
            Read::NoneYet(slot) => Opened::Restore(restoring(slot, WhyRestore::Missing)),
            Read::SetAside(slot) => Opened::Restore(restoring(slot, WhyRestore::SetAside)),
            Read::Newer => Opened::Newer,
            Read::Good(state, slot) => Opened::Good(Box::new(Book {
                files: self.clone(),
                slot,
                notebook: notebook.clone(),
                state,
                known: BTreeSet::new(),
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
    #[cfg(test)]
    tests::fault_after()?;
    let Some(dir) = path.parent() else {
        return Ok(());
    };
    match std::fs::File::open(dir).and_then(|dir| dir.sync_all()) {
        Err(e) if !matches!(e.kind(), ErrorKind::Unsupported | ErrorKind::InvalidInput) => Err(disk(e)),
        _ => Ok(()),
    }
}

/// Gives a file the next free name. The name is taken with an empty file first, since a
/// rename replaces whatever is there.
fn set_aside(path: &Path) -> Result<PathBuf, StoreError> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    for n in 1..=u32::MAX {
        let aside = path.with_file_name(format!("{name}.aside-{n}"));
        match std::fs::File::create_new(&aside) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(disk(e)),
            Ok(_) => {}
        }
        if let Err(e) = std::fs::rename(path, &aside) {
            let _ = std::fs::remove_file(&aside); // Our own empty one. The rename's error counts.
            return Err(disk(e));
        }
        sync_dir(path)?;
        return Ok(aside);
    }
    Err(StoreError::Disk(ErrorKind::AlreadyExists))
}

/// The version and what follows the first line, if the MAC is right.
fn open_frame<'b>(key: &BookKey, bytes: &'b [u8]) -> Option<(u64, &'b str)> {
    let end = bytes.iter().position(|b| *b == b'\n')?;
    let line = std::str::from_utf8(&bytes[..end]).ok()?;
    let (version, mac) = line.strip_prefix(BOOK_MARK)?.split_once(' ')?;
    let mut given = [0; 32];
    hex::decode_to_slice(mac, &mut given).ok()?;
    let body = &bytes[end + 1..];
    if !key.is_mac(&given, BOOK_KIND, version, body) {
        return None;
    }
    Some((version.parse().ok()?, std::str::from_utf8(body).ok()?))
}

fn frame(key: &BookKey, version: u64, body: &str) -> Vec<u8> {
    let version = version.to_string();
    let mac = hex::encode(key.mac(BOOK_KIND, &version, body.as_bytes()));
    format!("{BOOK_MARK}{version} {mac}\n{body}").into_bytes()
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
}

impl Restoring {
    pub fn why(&self) -> WhyRestore {
        self.why
    }

    /// For the search of the own card records: that it is not known which there are.
    pub fn cards(&self) -> WrittenCards {
        WrittenCards::before_restore(self.notebook.network())
    }

    /// Writes the book of what was found. `scan` is one with
    /// [`Reach::Everything`](crate::notebook_scan::Reach::Everything), made NOW: not the
    /// saved one, which can be older than the lost book. `found` is what
    /// [`OwnCards::after_restore`] says of its card records.
    ///
    /// The sender proof is on, and the owner is to be asked once ([`Proof::OnAskOnce`]). An
    /// entry of the lost journal that the server does not know is gone: nobody can say any
    /// more that it was meant to be sent.
    pub fn finish(
        &self,
        keys: &NotebookKeys,
        scan: &NotebookScan,
        found: &AfterRestore,
    ) -> Result<Book, StoreError> {
        self.files.check_keys(keys)?;
        let (cards, carriers) = cards_of(&self.notebook, found)?;
        let state = State {
            addresses: scan.new_address_book(&self.notebook).map_err(StoreError::Addresses)?,
            cards,
            carriers,
            proof: Proof::OnAskOnce,
            journal: Vec::new(),
            marks: BTreeMap::new(),
        };
        let slot = Slot { path: self.slot.path.clone(), seen: self.slot.seen, in_backup: false, of: PhantomData };
        Book::start(&self.files, slot, keys, state)
    }
}

type Carriers = BTreeMap<CardHash, Txid>;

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
/// Its bytes stay here. To send it again it is built and confirmed again from the same coins:
/// [`Self::transaction`] is what the builder asks for. This does not compile:
///
/// ```compile_fail,E0616
/// fn again(entry: &app_core::notebook_store::Entry) -> &[u8] {
///     &entry.raw
/// }
/// ```
#[derive(Clone)]
pub struct Entry {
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
    pub fn txid(&self) -> Txid {
        self.tx.txid()
    }

    pub fn transaction(&self) -> &ParsedTx {
        &self.tx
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

/// What the server says of a transaction of the journal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// None. Whatever was known stays.
    NoAnswer,
    /// It does not have the transaction. That does not say that it was never sent.
    NotKnown,
    /// It has it, in no block.
    Waiting,
    InBlock,
    /// The caller states that it can never get into a block: ANOTHER transaction that IS in a
    /// block spends one of its coins. That a server does not know it does not say this.
    Never,
}

/// Where the change of a transaction goes, for [`Book::save_send`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// To an address from [`Book::reserve`]. If a payment turned out to have no change, the
    /// address is free again.
    Reserved(Reservation),
    /// To the address of the transaction that this one replaces.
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
    /// Which transactions of the journal the server has. Not saved: it is asked again at
    /// every start.
    known: BTreeSet<Txid>,
}

#[derive(Clone)]
struct State {
    addresses: AddressBook,
    cards: WrittenCards,
    /// The transaction that carries each card.
    carriers: Carriers,
    proof: Proof,
    /// The latest at the end.
    journal: Vec<Entry>,
    marks: BTreeMap<Txid, Marks>,
}

impl Book {
    fn start(files: &Files, slot: Slot<State>, keys: &NotebookKeys, state: State) -> Result<Self, StoreError> {
        let mut book = Book {
            files: files.clone(),
            slot,
            notebook: keys.notebook().clone(),
            state,
            known: BTreeSet::new(),
        };
        book.save(keys, book.state.clone())?;
        Ok(book)
    }

    /// `next` is the state only once it is on the disk.
    fn save(&mut self, keys: &NotebookKeys, next: State) -> Result<(), StoreError> {
        self.files.check_keys(keys)?;
        if keys.notebook().number() != self.notebook.number() {
            return Err(StoreError::Refused("the keys of another notebook"));
        }
        let bytes = frame(keys.book_key(), BOOK_VERSION, &next.to_json()?);
        self.files.write(&mut self.slot, &bytes)?;
        self.state = next;
        Ok(())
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

    /// The transaction that carries an own card, by [`Card::hash`](notes_core::note_format::card::Card::hash).
    pub fn carrier(&self, card: &CardHash) -> Option<&Txid> {
        self.state.carriers.get(card)
    }

    pub fn proof(&self) -> Proof {
        self.state.proof
    }

    pub fn marks(&self, note: &Txid) -> Marks {
        self.state.marks.get(note).cloned().unwrap_or_default()
    }

    /// All that is in no block, the latest at the end: what the server is asked about.
    pub fn journal(&self) -> &[Entry] {
        &self.state.journal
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

    /// Makes the list of own cards again from the chain, as after a restore: while the newest
    /// one is not known, and when a transaction with a card can never get into a block. The
    /// proof setting stays.
    pub fn cards_from_chain(&mut self, keys: &NotebookKeys, found: &AfterRestore) -> Result<(), StoreError> {
        let (cards, carriers) = cards_of(&self.notebook, found)?;
        self.change(keys, |state| {
            (state.cards, state.carriers) = (cards, carriers);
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

    /// Writes down that a confirmed transaction is about to be sent, all in one step: its
    /// journal entry, its change address and every other address of THIS notebook that it pays
    /// as used, and the new card. Only then it gives the bytes. After an error nothing may be
    /// sent, and nothing was given out.
    ///
    /// `card` is the own card whose record the transaction has, `None` if it has none.
    /// Addresses of another notebook of this person that it pays are marked by the next scan
    /// of that one.
    ///
    /// [`StoreError::Waits`] while there is something in [`Self::not_sure`], unless this
    /// transaction takes its place. What takes the place of an entry spends a coin of it and of
    /// each of its rivals, so that only one of all of them can be in a block.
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
        let raw = facts.bytes_to_send().ok_or(StoreError::Refused("this transaction must not be sent"))?.to_vec();
        let tx = ParsedTx::parse(&raw).map_err(|_| StoreError::Refused("not a transaction"))?;
        let meant = SentAs::of(facts.what()).ok_or(StoreError::Refused("not a transaction of a notebook"))?;
        if !self.spends_ours(facts, &tx) {
            return Err(StoreError::Refused("a transaction of another notebook"));
        }
        self.may_go(&tx)?;

        let mut next = self.state.clone();
        let index = self.take_change(&mut next.addresses, facts, change)?;
        for output in facts.outputs() {
            if let Role::Own { notebook, place } = output.role {
                if notebook == self.notebook.number() {
                    let marked = next.addresses.mark_used(place.chain as usize, place.index, false);
                    marked.map_err(StoreError::Addresses)?;
                }
            }
        }
        match (CardRecord::of(&tx, self.notebook.network()), card) {
            (None, None) => {}
            (Some(record), Some(card))
                if card.card().hash(record.origin()) == record.hash() && is_ours(&self.notebook, card) =>
            {
                let added = next.cards.add(card, record.origin());
                added.map_err(|_| StoreError::Refused("a card of another network"))?;
                next.carriers.insert(record.hash(), tx.txid());
            }
            _ => return Err(StoreError::Refused("not the card of this transaction")),
        }
        next.journal.retain(|entry| entry.txid() != tx.txid());
        next.journal.push(Entry { raw: raw.clone(), tx: tx.clone(), change: index, meant });
        self.save(keys, next)?;
        // Which of the rivals the server has is open again.
        let replaced = self.state.journal.iter().filter(|entry| rivals(&entry.tx, &tx));
        for id in replaced.map(Entry::txid).collect::<Vec<_>>() {
            self.known.remove(&id);
        }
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

    fn may_go(&self, tx: &ParsedTx) -> Result<(), StoreError> {
        let journal = &self.state.journal;
        let replaced: Vec<_> = journal.iter().filter(|entry| rivals(&entry.tx, tx)).collect();
        let theirs = journal.iter().filter(|entry| replaced.iter().any(|r| rivals(&r.tx, &entry.tx)));
        if theirs.into_iter().any(|entry| !rivals(&entry.tx, tx)) {
            return Err(StoreError::Refused("this could be paid beside what it replaces"));
        }
        let mut open = self.not_sure().peekable();
        if open.peek().is_some() && !open.any(|entry| rivals(&entry.tx, tx)) {
            return Err(StoreError::Waits);
        }
        Ok(())
    }

    /// Settles the change address. Gives its index if the transaction has a change.
    fn take_change(
        &self,
        addresses: &mut AddressBook,
        facts: &Facts,
        change: Change,
    ) -> Result<Option<u32>, StoreError> {
        let output = facts.outputs().iter().find(|output| output.role == Role::Change);
        let index = match change {
            Change::Reserved(r) if addresses.pending_change().any(|p| p == r) => r.index,
            // The one before was handed to the network, so its address is used.
            Change::AsBefore(index) if addresses.is_used(CHANGE, index) => index,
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

    /// What the server says of the transactions of the journal, at every start and after each
    /// send. One that is in a block leaves the journal, and with it its rivals and what spends
    /// their outputs: these can never get into one.
    ///
    /// Gives back what will never be in a block and has nothing in its place. The person has
    /// to be told: a note or a payment was not made. If one of these had an own card, the
    /// newest card is not known until [`Self::cards_from_chain`].
    pub fn answer(&mut self, keys: &NotebookKeys, answers: &[(Txid, Answer)]) -> Result<Vec<Entry>, StoreError> {
        let (mut next, mut known) = (self.state.clone(), self.known.clone());
        let mut lost = Vec::new();
        for (id, answer) in answers {
            let Some(at) = next.journal.iter().position(|entry| entry.txid() == *id) else {
                continue;
            };
            match answer {
                Answer::NoAnswer => {}
                Answer::NotKnown => drop(known.remove(id)),
                Answer::Waiting => drop(known.insert(*id)),
                Answer::InBlock => lost.extend(next.in_block(at)?),
                Answer::Never => {
                    let dead = next.journal.remove(at);
                    lost.extend(next.never(vec![dead], None));
                }
            }
        }
        if next.journal.len() != self.state.journal.len() {
            self.save(keys, next)?;
        }
        known.retain(|id| self.state.journal.iter().any(|entry| entry.txid() == *id));
        self.known = known;
        Ok(lost)
    }
}

impl State {
    fn in_block(&mut self, at: usize) -> Result<Vec<Entry>, StoreError> {
        let made = self.journal.remove(at);
        if let Some(index) = made.change {
            self.addresses.mark_used(CHANGE, index, true).map_err(StoreError::Addresses)?;
        }
        self.carried_by(&made);
        let (dead, rest) = std::mem::take(&mut self.journal).into_iter().partition(|e| rivals(&e.tx, &made.tx));
        self.journal = rest;
        Ok(self.never(dead, Some(&made)))
    }

    /// The own card in a transaction has it as its carrier from now on.
    fn carried_by(&mut self, entry: &Entry) {
        let record = CardRecord::of(&entry.tx, self.cards.network());
        if let Some(carrier) = record.and_then(|record| self.carriers.get_mut(&record.hash())) {
            *carrier = entry.txid();
        }
    }

    /// `dead` have left the journal. What spends their outputs leaves it too. Gives those with
    /// nothing in their place.
    fn never(&mut self, mut dead: Vec<Entry>, made: Option<&Entry>) -> Vec<Entry> {
        let mut lost = Vec::new();
        while let Some(entry) = dead.pop() {
            let spends_it = |e: &Entry| e.tx.inputs().iter().any(|i| split_outpoint(&i.spends).0 == entry.txid());
            let (more, rest) = std::mem::take(&mut self.journal).into_iter().partition(spends_it);
            self.journal = rest;
            dead.extend::<Vec<Entry>>(more);

            let others = self.journal.iter().chain(&dead).chain(made);
            let instead: Vec<Entry> = others.filter(|e| rivals(&e.tx, &entry.tx)).cloned().collect();
            if let Some(record) = CardRecord::of(&entry.tx, self.cards.network()) {
                let hash = record.hash();
                if self.carriers.get(&hash) == Some(&entry.txid()) {
                    let has_it = |e: &&Entry| {
                        CardRecord::of(&e.tx, self.cards.network()).is_some_and(|r| r.hash() == hash)
                    };
                    match instead.iter().find(has_it) {
                        Some(other) => self.carried_by(&other.clone()),
                        None => {
                            self.cards = WrittenCards::before_restore(self.cards.network());
                            self.carriers.clear();
                        }
                    }
                }
            }
            if instead.is_empty() {
                lost.push(entry);
            }
        }
        lost
    }

    fn to_json(&self) -> Result<String, StoreError> {
        let failed = || StoreError::Refused("the book cannot be saved");
        let value = |text: String| serde_json::from_str(&text).map_err(|_| failed());
        let carriers = self.cards.cards().map(|card| {
            let carrier = self.carriers.get(&card.card().card().hash(card.origin()));
            carrier.map(txid_hex).ok_or_else(failed)
        });
        let saved = SavedBook {
            addresses: value(self.addresses.to_json().map_err(StoreError::Addresses)?)?,
            cards: value(self.cards.to_json())?,
            carriers: carriers.collect::<Result<_, _>>()?,
            proof: self.proof,
            journal: self
                .journal
                .iter()
                .map(|e| SavedEntry {
                    txid: txid_hex(&e.txid()),
                    raw: hex::encode(&e.raw),
                    change: e.change,
                    meant: e.meant,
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
        };
        serde_json::to_string(&saved).map_err(|_| failed())
    }

    /// After the MAC was checked. Pending reservations are dropped: [`Book::save_send`] settles
    /// one in the write that comes before the bytes.
    fn from_json(text: &str, notebook: &Notebook, own: &OwnCards) -> Result<Self, Bad> {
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
        let cards = WrittenCards::from_json(&cards, own).map_err(|e| match e {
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

        let mut journal: Vec<Entry> = Vec::new();
        for SavedEntry { txid, raw, change, meant } in saved.journal {
            let raw = hex::decode(raw).map_err(no)?;
            let tx = ParsedTx::parse(&raw).map_err(no)?;
            if txid_hex(&tx.txid()) != txid || journal.iter().any(|e| e.txid() == tx.txid()) {
                return Err(Bad::Unreadable);
            }
            journal.push(Entry { raw, tx, change, meant });
        }
        let mut marks = BTreeMap::new();
        for m in saved.marks {
            let sender = m.sender.map(|text| {
                let mut hash = CardHash::default();
                hex::decode_to_slice(text, &mut hash).map(|()| hash)
            });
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
        Ok(State { addresses, cards, carriers, proof: saved.proof, journal, marks })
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
    proof: Proof,
    journal: Vec<SavedEntry>,
    marks: Vec<SavedMarks>,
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
