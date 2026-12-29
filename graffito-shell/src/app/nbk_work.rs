//! What the workers do for the new notebooks: open the files with the keys, scan, and bring the
//! books up to date. Nothing here runs on the shell thread but [`Open::close`].
//!
//! The keys, the cards and the opened notes are only in [`Open`]. It ends with [`Open::close`]: at
//! the lock, at an erase, with another wallet or network. A worker that is still busy then stops
//! at its next step, writes no more and says no more.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use app_core::chain::{AnyTransport, ChainClient, NotWatched, Spender, Transport, TxPlace};
use app_core::identity::{index_fp8, parse_key_material, KeyMaterial};
use app_core::notebook_account::{next_notebook_to_restore, AddressBook, Notebook};
use app_core::notebook_keys::{CardsToMake, NotebookKeys};
use app_core::notebook_scan::{scan_notebook, search_notebook, FullScan, NotebookScan, Reach};
use app_core::notebook_state::{cards_after_restore, CardList, CardsNotKnown, NotebookState, Session, Unlocked};
use app_core::notebook_store::{
    Answer, Book, Files, Index, IndexRow, Opened, Read, Restoring, Slot, StoreError, WhyRestore,
};
use app_core::notes_core::note_format::own_cards::OwnCards;
use app_core::notes_core::note_format::parse::{Outpoint, Txid};
use app_core::notes_core::Network;
use app_core::Error;

use super::nbk_facts::{sats_of, Facts};
use super::pending::{post, Poster};
use super::seed_cell::WeakCell;
use super::State;
use crate::view::{NbkNodeCannot, NbkNotReadable, NbkStatus};

/// How long a worker waits before it asks a node again that searches or loads.
const ASK_AGAIN: Duration = if cfg!(test) { Duration::from_millis(50) } else { Duration::from_secs(20) };
/// How often a scan is made again because the book changed or a card was not found.
const TRIES: usize = 3;
/// How often a refresh goes on with the received notes that it did not get to.
const ROUNDS: usize = 8;

/// One write of a job, or the erase: whoever has this saw whether the job still counts.
static DISK: Mutex<()> = Mutex::new(());

pub(in crate::app) fn hold_disk() -> MutexGuard<'static, ()> {
    DISK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whose notebooks. The phrase is told by its fingerprint.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::app) struct About {
    pub phrase: String,
    pub network: Network,
}

/// What a worker is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::app) enum Job {
    /// New notes in all notebooks, and notebooks that this device does not have.
    List,
    /// One notebook; `whole`: all of it again.
    One { number: u32, whole: bool },
}

/// Why a job, or a part of it, did not end as it should.
#[derive(Debug)]
pub(in crate::app) enum Trouble {
    /// Locked, erased, or another wallet or network. Nothing is said.
    Over,
    Unreachable,
    Stopped,
    NodeCannot(NbkNodeCannot),
    /// A newer version of the app wrote the file.
    Newer,
    Store(StoreError),
}

impl From<Error> for Trouble {
    fn from(why: Error) -> Self {
        match why {
            Error::Transport(_) => Trouble::Unreachable,
            _ => Trouble::Stopped,
        }
    }
}

impl From<StoreError> for Trouble {
    fn from(why: StoreError) -> Self {
        Trouble::Store(why)
    }
}

impl Trouble {
    /// `None`: it changes nothing.
    pub fn status(&self, own_node: bool) -> Option<NbkStatus> {
        Some(match self {
            Trouble::Over => return None,
            Trouble::Unreachable => NbkStatus::ServerUnreachable { own_node },
            Trouble::Stopped => NbkStatus::SearchStopped { own_node },
            Trouble::NodeCannot(why) => NbkStatus::NodeCannot { why: *why },
            Trouble::Newer => NbkStatus::NotReadable { why: NbkNotReadable::NewerApp },
            Trouble::Store(_) => NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused },
        })
    }

    /// Whether the next notebook would end the same way.
    fn is_of_server(&self) -> bool {
        matches!(self, Trouble::Unreachable | Trouble::Stopped | Trouble::NodeCannot(_))
    }
}

/// What a worker says, for the shell thread.
pub(in crate::app) enum News {
    /// The files are read. The status is that of the list. An error: they are not, and why.
    Opened(Result<(Vec<Facts>, NbkStatus), NbkStatus>),
    Looking(u32, NbkStatus),
    Seen(Box<Facts>),
    Failed(u32, NbkStatus),
    /// The last word of every job, also of one that never ran. `None`: the status of the list
    /// stays as it was.
    Ended(Job, Option<NbkStatus>),
}

/// Says that a job ended, however it did.
pub(in crate::app) struct End {
    pub poster: Poster,
    pub id: u64,
    pub job: Job,
    pub list: Option<NbkStatus>,
}

impl Drop for End {
    fn drop(&mut self) {
        let (id, job, list) = (self.id, self.job, self.list);
        post(&self.poster, move |st| st.notebooks_said(id, News::Ended(job, list)));
    }
}

/// The server of a job.
pub(in crate::app) struct Server<'a> {
    pub net: &'a ChainClient<AnyTransport>,
    /// Has the owner's node watch these notebooks (`ChainClient::register_notebooks`).
    pub watch: &'a dyn Fn(&[&Notebook]) -> Result<(), NotWatched>,
    pub own_node: bool,
}

/// The server until the job is over: then every question is an error at once.
struct Asked<'a> {
    of: &'a AnyTransport,
    open: &'a Open,
}

impl Asked<'_> {
    fn server(&self) -> Result<&AnyTransport, Error> {
        if self.open.is_over() { Err(Error::Store("the job is over".into())) } else { Ok(self.of) }
    }
}

impl Transport for Asked<'_> {
    fn get_text(&self, path: &str) -> Result<String, Error> {
        self.server()?.get_text(path)
    }
    fn post_text(&self, path: &str, body: String) -> Result<String, Error> {
        self.server()?.post_text(path, body)
    }
    fn get_texts(&self, paths: &[String]) -> Result<Vec<String>, Error> {
        self.server()?.get_texts(paths)
    }
    fn spenders(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        self.server()?.spenders(coins)
    }
    fn tx_places(&self, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        self.server()?.tx_places(txids)
    }
    fn source_name(&self) -> Option<String> {
        self.of.source_name()
    }
    fn request_count(&self) -> u32 {
        self.of.request_count()
    }
}

enum HeldBook {
    Good(Box<Book>),
    Restore(Box<Restoring>),
    /// Not read: why.
    No(Trouble),
}

/// One notebook, unlocked.
struct Held {
    keys: NotebookKeys,
    own: OwnCards,
    session: Session,
    book: HeldBook,
    scan: Option<NotebookScan>,
    /// `None`: a newer version of the app wrote the file. It is not written.
    slot: Option<Slot<NotebookScan>>,
}

#[derive(Default)]
struct Vault {
    files: Option<Files>,
    index: Index,
    slot: Option<Slot<Index>>,
    held: BTreeMap<u32, Held>,
}

/// The notebooks of one phrase on one network, from the unlock to the lock.
pub(in crate::app) struct Open {
    pub id: u64,
    pub about: About,
    pub poster: Poster,
    over: AtomicBool,
    cell: WeakCell,
    dir: PathBuf,
    host: Arc<dyn crate::Host>,
    /// For the workers, one at a time.
    vault: Mutex<Vault>,
}

/// What a scan starts from. Nothing of it is secret.
struct Start {
    notebook: Notebook,
    addresses: Option<AddressBook>,
    scan: Option<NotebookScan>,
    /// Card numbers that the owner has used.
    cards: Option<u16>,
}

/// What a scan gave.
enum Seen {
    New { scan: NotebookScan, before: Box<AddressBook>, after: Box<AddressBook> },
    /// For a notebook without a book.
    Search(Box<FullScan>),
}

enum Taken {
    Done(Box<Facts>),
    /// The book is another one now, or lacks something that only a whole search can find.
    Again { whole: bool },
}

impl Open {
    pub fn new(about: About, poster: Poster, cell: WeakCell, dir: PathBuf, host: Arc<dyn crate::Host>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        Open { id, about, poster, over: AtomicBool::new(false), cell, dir, host, vault: Mutex::default() }
    }

    /// Ends it. The secrets go now, or with the step that a worker is in. Never waits.
    pub fn close(&self) {
        self.over.store(true, Ordering::SeqCst);
        if let Ok(mut vault) = self.vault.try_lock() {
            *vault = Vault::default();
        }
    }

    /// Also from the moment the app leaves the screen, before the shell thread knows.
    fn is_over(&self) -> bool {
        self.over.load(Ordering::SeqCst) || self.cell.upgrade().is_none_or(|cell| cell.is_away())
    }

    fn go_on(&self) -> Result<(), Trouble> {
        if self.is_over() { Err(Trouble::Over) } else { Ok(()) }
    }

    fn vault(&self) -> Result<MutexGuard<'_, Vault>, Trouble> {
        let vault = self.vault.lock().unwrap_or_else(PoisonError::into_inner);
        self.go_on().map(|()| vault)
    }

    /// One step on the disk, only while the job counts: an erase comes before it or after it.
    pub(super) fn on_disk<T>(&self, step: impl FnOnce() -> Result<T, StoreError>) -> Result<T, Trouble> {
        let _held = hold_disk();
        self.go_on()?;
        Ok(step()?)
    }

    fn say(&self, news: News) {
        let id = self.id;
        post(&self.poster, move |st: &mut State| st.notebooks_said(id, news));
    }

    /// The key of the phrase, for as long as the caller keeps it.
    fn material(&self) -> Result<KeyMaterial, Trouble> {
        self.go_on()?;
        let text = self.cell.upgrade().and_then(|cell| cell.copy()).ok_or(Trouble::Over)?;
        let material = parse_key_material(&text, self.about.network).map_err(|_| Trouble::Over)?;
        let ours = index_fp8(&material, self.about.network).is_ok_and(|phrase| phrase == self.about.phrase);
        if ours { Ok(material) } else { Err(Trouble::Over) }
    }

    // --- opening ---

    /// Reads the files and makes the keys and cards of every notebook in the list.
    pub fn open_all(&self) {
        let opened = self.open_files();
        println!("cb: nbk open n={:?}", opened.as_ref().ok().map(|(facts, _)| facts.len()));
        // For a job that is over nobody hears it.
        self.say(News::Opened(opened.map_err(|why| why.status(false).unwrap_or_default())));
    }

    fn open_files(&self) -> Result<(Vec<Facts>, NbkStatus), Trouble> {
        let mut vault = self.vault()?;
        let mark = |folder: &std::path::Path| self.host.keep_out_of_backup(folder);
        let files = self.on_disk(|| Files::new(&self.dir, self.about.network, &self.about.phrase, mark))?;
        let mut list = NbkStatus::NotAsked;
        let (index, slot) = match self.on_disk(|| files.read_index())? {
            Read::NoneYet(slot) => (Index::default(), slot),
            Read::Good(index, slot) => (index, slot),
            Read::SetAside(slot) => {
                list = NbkStatus::NotReadable { why: NbkNotReadable::FileSetAside };
                (Index::default(), slot)
            }
            Read::Newer => return Err(Trouble::Newer),
        };
        let mut facts = Vec::new();
        if !index.notebooks.is_empty() {
            let material = self.material()?;
            for row in &index.notebooks {
                let held = self.open_one(&files, &material, row.number)?;
                facts.push(Facts::from_disk(row, held.scan.as_ref(), held.status()));
                vault.held.insert(row.number, held);
            }
        }
        (vault.files, vault.index, vault.slot) = (Some(files), index, Some(slot));
        Ok((facts, list))
    }

    fn open_one(&self, files: &Files, material: &KeyMaterial, number: u32) -> Result<Held, Trouble> {
        // The list has it, so its keys can be made.
        let keys = NotebookKeys::from_key(material, self.about.network, number).map_err(|_| Trouble::Over)?;
        let own = CardsToMake::of(material, keys.notebook()).and_then(CardsToMake::make).map_err(|_| Trouble::Over)?;
        let book = match self.on_disk(|| files.open_book(&keys, &own)) {
            Ok(Opened::Good(book)) => HeldBook::Good(book),
            Ok(Opened::Restore(restoring)) => HeldBook::Restore(restoring),
            Ok(Opened::Newer) => HeldBook::No(Trouble::Newer),
            Err(Trouble::Over) => return Err(Trouble::Over),
            Err(why) => HeldBook::No(why),
        };
        let (scan, slot) = match self.on_disk(|| files.read_scan(keys.notebook())) {
            Ok(Read::Good(scan, slot)) => (Some(scan), Some(slot)),
            // It only saves time: without it the notebook is searched again.
            Ok(Read::NoneYet(slot) | Read::SetAside(slot)) => (None, Some(slot)),
            Ok(Read::Newer) => (None, None),
            Err(Trouble::Over) => return Err(Trouble::Over),
            Err(_) => (None, None),
        };
        Ok(Held { session: Session::new(&keys), keys, own, book, scan, slot })
    }

    // --- jobs with a server ---

    /// The job, and in `end` how the list stands after it.
    pub fn run(&self, server: &Server<'_>, end: &mut End) {
        let status = |r: Result<(), Trouble>| match r {
            Ok(()) => Some(NbkStatus::UpToDate),
            Err(why) => why.status(server.own_node),
        };
        match end.job {
            Job::List => end.list = status(self.look_at_all(server)),
            Job::One { number, whole } => drop(self.look_and_say(server, number, whole)),
        }
    }

    /// There is no server to ask: `why`.
    pub fn no_server(&self, why: Error, own_node: bool, end: &mut End) {
        let status = self.failed(why).status(own_node);
        match (end.job, status) {
            (Job::List, _) => end.list = status,
            (Job::One { number, .. }, Some(status)) => self.say(News::Failed(number, status)),
            (Job::One { .. }, None) => {}
        }
    }

    fn look_at_all(&self, server: &Server<'_>) -> Result<(), Trouble> {
        let (mut known, rows) = {
            let vault = self.vault()?;
            if vault.files.is_none() {
                return Err(Trouble::Store(StoreError::Busy)); // not opened: the list says why
            }
            let known: Vec<u32> = vault.index.notebooks.iter().filter(|row| !row.archived).map(|row| row.number).collect();
            (known, vault.index.notebooks.iter().map(|row| row.number).collect::<Vec<_>>())
        };
        let mut used = Vec::new();
        while let Some(number) = next_notebook_to_restore(&used) {
            if !rows.contains(&number) {
                used.push(self.look_for(server, number)?);
                continue;
            }
            if let Some(at) = known.iter().position(|n| *n == number) {
                known.remove(at);
                self.look_and_say(server, number, false)?;
            }
            let vault = self.vault()?;
            let scan = vault.held.get(&number).and_then(|held| held.scan.as_ref());
            // Not known counts as used: then one more is looked for.
            used.push(scan.is_none_or(|scan| scan.has_history()));
        }
        // Behind two without history: only the list on this device knows them.
        known.into_iter().try_for_each(|number| self.look_and_say(server, number, false))
    }

    /// An error only if it is one of the server, or the job is over.
    fn look_and_say(&self, server: &Server<'_>, number: u32, whole: bool) -> Result<(), Trouble> {
        match self.look_at(server, number, whole) {
            Ok(facts) => self.say(News::Seen(facts)),
            Err(why) => {
                if let Some(status) = why.status(server.own_node) {
                    self.say(News::Failed(number, status));
                }
                if why.is_of_server() || matches!(why, Trouble::Over) {
                    return Err(why);
                }
            }
        }
        Ok(())
    }

    /// Whether notebook `number`, which is not in the list, has a history. If it does, it is put
    /// into the list and restored from this search.
    fn look_for(&self, server: &Server<'_>, number: u32) -> Result<bool, Trouble> {
        // The next one with it, so that a node searches its chain once for both.
        let [notebook, next] = {
            let material = self.material()?;
            let of = |number| Notebook::from_key(&material, self.about.network, number).map_err(|_| Trouble::Over);
            [of(number)?, of(number + 1)?]
        };
        self.watched(server, &[&notebook, &next])?;
        let (scan, _) = search_notebook(&self.net(server), &notebook).map_err(|why| self.failed(why))?;
        if !scan.has_history() {
            return Ok(false);
        }
        println!("cb: nbk found");
        let row = IndexRow {
            number,
            name: app_core::notebooks::default_name(number),
            archived: false,
            balance_sats: sats_of(&scan),
            notes: 0,
        };
        let restore = {
            let mut vault = self.vault()?;
            let Vault { files: Some(files), index, slot: Some(slot), held } = &mut *vault else {
                return Err(Trouble::Newer);
            };
            let new = self.open_one(files, &self.material()?, number)?;
            let mut more = index.clone();
            more.notebooks.push(row.clone());
            self.on_disk(|| files.write_index(slot, &more))?;
            *index = more;
            let restore = matches!(new.book, HeldBook::Restore(_));
            let mut facts = Facts::from_disk(&row, None, new.status());
            held.insert(number, new);
            facts.set_searching(server.own_node);
            self.say(News::Seen(Box::new(facts)));
            restore
        };
        if !restore {
            // The list was lost and the book was not.
            self.look_and_say(server, number, true)?;
            return Ok(true);
        }
        match self.take(server, number, Seen::Search(Box::new(scan))) {
            Ok(Taken::Done(facts)) => self.say(News::Seen(facts)),
            Ok(Taken::Again { whole }) => self.look_and_say(server, number, whole)?,
            Err(Trouble::Over) => return Err(Trouble::Over),
            Err(why) => self.say(News::Failed(number, why.status(server.own_node).unwrap_or_default())),
        }
        Ok(true)
    }

    fn net<'a>(&'a self, server: &Server<'a>) -> ChainClient<Asked<'a>> {
        ChainClient::new(Asked { of: &server.net.transport, open: self }, self.about.network)
    }

    fn failed(&self, why: Error) -> Trouble {
        if self.is_over() { Trouble::Over } else { why.into() }
    }

    /// Before every scan: the owner's node says "nothing there" for what it did not search.
    /// While it searches or loads, this asks again until it is done.
    pub(super) fn watched(&self, server: &Server<'_>, notebooks: &[&Notebook]) -> Result<(), Trouble> {
        loop {
            self.go_on()?;
            return Err(match (server.watch)(notebooks) {
                Ok(()) => return self.go_on(),
                Err(NotWatched::StillSearching | NotWatched::StillLoading) => {
                    let until = std::time::Instant::now() + ASK_AGAIN;
                    while std::time::Instant::now() < until {
                        self.go_on()?;
                        std::thread::sleep(ASK_AGAIN.min(Duration::from_millis(200)));
                    }
                    continue;
                }
                Err(NotWatched::NodeTooOld) => Trouble::NodeCannot(NbkNodeCannot::TooOld),
                Err(NotWatched::OldBlocksDeleted) => Trouble::NodeCannot(NbkNodeCannot::OldBlocksDeleted),
                Err(NotWatched::SearchStopped(_)) => Trouble::Stopped,
                Err(NotWatched::NoAnswer(why)) => self.failed(why),
            });
        }
    }

    /// Scans a notebook of the list and brings its book up to date.
    fn look_at(&self, server: &Server<'_>, number: u32, mut whole: bool) -> Result<Box<Facts>, Trouble> {
        for _ in 0..TRIES {
            let start = self.start(number)?;
            let first = start.scan.is_none();
            self.say(News::Looking(number, NbkStatus::Searching { first, own_node: server.own_node }));
            self.watched(server, &[&start.notebook])?;
            let net = self.net(server);
            let seen = match start.addresses {
                None => search_notebook(&net, &start.notebook).map(|(scan, _)| Seen::Search(Box::new(scan))),
                Some(before) => {
                    let mut after = before.clone();
                    let reach = match start.cards {
                        Some(cards) if !whole => Reach::Refresh { cards },
                        _ => Reach::Everything,
                    };
                    scan_notebook(&net, &start.notebook, &mut after, start.scan.as_ref(), reach)
                        .map(|scan| Seen::New { scan, before: Box::new(before), after: Box::new(after) })
                }
            };
            match self.take(server, number, seen.map_err(|why| self.failed(why))?)? {
                Taken::Done(facts) => return Ok(facts),
                Taken::Again { whole: all } => whole |= all,
            }
        }
        Err(Trouble::Store(StoreError::Changed))
    }

    fn start(&self, number: u32) -> Result<Start, Trouble> {
        let mut vault = self.vault()?;
        let Vault { files, held, .. } = &mut *vault;
        let held = held.get_mut(&number).ok_or(Trouble::Over)?;
        // The disk refused before: once more.
        if let (HeldBook::No(Trouble::Store(_)), Some(files)) = (&held.book, files) {
            *held = self.open_one(files, &self.material()?, number)?;
        }
        let (addresses, cards) = match &held.book {
            HeldBook::Good(book) => {
                let last = book.cards().cards().map(|card| card.card().card().number()).max();
                let cards = last.map_or(0, |n| u16::from(n) + 1);
                (Some(book.addresses().clone()), (!book.cards_to_find()).then_some(cards))
            }
            HeldBook::Restore(_) => (None, None),
            HeldBook::No(Trouble::Newer) => return Err(Trouble::Newer),
            HeldBook::No(Trouble::Store(why)) => return Err(Trouble::Store(why.clone())),
            HeldBook::No(_) => return Err(Trouble::Over),
        };
        Ok(Start { notebook: held.keys.notebook().clone(), addresses, scan: held.scan.clone(), cards })
    }

    /// What was seen goes into the book, the files and the facts to show.
    fn take(&self, server: &Server<'_>, number: u32, seen: Seen) -> Result<Taken, Trouble> {
        let net = self.net(server);
        let mut vault = self.vault()?;
        let Vault { files: Some(files), index, slot: Some(index_slot), held } = &mut *vault else {
            return Err(Trouble::Newer);
        };
        let Held { keys, own, session, book, scan: last, slot } = held.get_mut(&number).ok_or(Trouble::Over)?;

        // A file that could not be written. What was seen is shown with it.
        let mut refused = None;
        let scan = match (seen, &mut *book) {
            (Seen::New { scan, before, after }, HeldBook::Good(book)) => {
                match self.on_disk(|| book.scanned(keys, &before, *after)) {
                    Ok(()) => {}
                    Err(Trouble::Store(StoreError::Changed)) => return Ok(Taken::Again { whole: false }),
                    Err(Trouble::Store(why)) => refused = Some(why),
                    Err(why) => return Err(why),
                }
                scan
            }
            (Seen::Search(full), HeldBook::Restore(restoring)) => {
                let (found, settled) = cards_after_restore(&net, &full, own, None).map_err(|_| self.or_stopped())?;
                let made = self.on_disk(|| restoring.finish(keys, &full, &found, &settled))?;
                *book = HeldBook::Good(Box::new(made));
                full.into_scan()
            }
            _ => return Ok(Taken::Again { whole: true }),
        };
        let HeldBook::Good(book) = book else { return Err(Trouble::Over) };

        let whole = scan.is_whole();
        if let Some(slot) = slot {
            if let Err(why) = self.on_disk(|| files.write_scan(slot, &scan)) {
                refused = Some(only_store(why)?);
            }
        }
        let answers = answers(&net, book).map_err(|why| self.failed(why))?;
        if let Err(why) = self.on_disk(|| book.answer(keys, &answers)) {
            refused = Some(only_store(why)?);
        }
        let mut refresh = |book: &mut Book| {
            let unlocked = Unlocked { keys, own, book };
            session.refresh(&net, &scan, unlocked, &[], None).map_err(|_| self.or_stopped())
        };
        let mut state = refresh(book)?;
        for _ in 1..ROUNDS {
            self.go_on()?;
            if !state.unfinished {
                break;
            }
            state = refresh(book)?;
        }
        self.go_on()?;
        if lacks_a_card(&state) && !whole {
            *last = Some(scan);
            return Ok(Taken::Again { whole: true });
        }

        let mut more = index.clone();
        let Some(row) = more.notebooks.iter_mut().find(|row| row.number == number) else { return Err(Trouble::Over) };
        let notes = state.notes.iter().filter(|note| !note.marks.hidden).count();
        (row.balance_sats, row.notes) = (sats_of(&scan), u32::try_from(notes).unwrap_or(u32::MAX));
        let row = row.clone();
        if more != *index {
            match self.on_disk(|| files.write_index(index_slot, &more)) {
                Ok(()) => *index = more,
                Err(why) => refused = Some(only_store(why)?),
            }
        }
        let facts = Facts::from_state(&row, &scan, keys.notebook(), &state, session, book, refused.as_ref());
        *last = Some(scan);
        Ok(Taken::Done(Box::new(facts)))
    }

    /// For an answer of the engine that has no reason of its own to show.
    fn or_stopped(&self) -> Trouble {
        if self.is_over() { Trouble::Over } else { Trouble::Stopped }
    }
}

fn only_store(why: Trouble) -> Result<StoreError, Trouble> {
    match why {
        Trouble::Store(why) => Ok(why),
        why => Err(why),
    }
}

fn lacks_a_card(state: &NotebookState) -> bool {
    state.cards == CardList::NotKnown(CardsNotKnown::LacksOne)
}

impl Held {
    /// Before a server was asked.
    fn status(&self) -> NbkStatus {
        let why = match &self.book {
            HeldBook::Good(_) => return NbkStatus::NotAsked,
            HeldBook::Restore(restoring) => match restoring.why() {
                WhyRestore::Missing => NbkNotReadable::FileMissing,
                WhyRestore::SetAside => NbkNotReadable::FileSetAside,
            },
            HeldBook::No(why) => return why.status(false).unwrap_or_default(),
        };
        NbkStatus::NotReadable { why }
    }
}

/// What the server says of the transactions that the book asks about. One that it does not have,
/// or cannot find, is no answer: it says nothing about what became of it.
fn answers<T: Transport>(net: &ChainClient<T>, book: &Book) -> Result<Vec<(Txid, Answer)>, Error> {
    let ids: Vec<Txid> = book.to_ask().into_iter().collect();
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let places = net.tx_places(&ids)?;
    let tip = net.tip_height()?;
    let answer = |place| match place {
        TxPlace::InBlock(at) => match tip.checked_sub(at.height.into()).map(|n| u32::try_from(n + 1)) {
            Some(Ok(confirmations)) => Answer::InBlock { confirmations },
            _ => Answer::NoAnswer,
        },
        TxPlace::Waiting => Answer::Waiting,
        TxPlace::NotKnown => Answer::NoAnswer,
    };
    Ok(ids.into_iter().zip(places.into_iter().map(answer)).collect())
}
