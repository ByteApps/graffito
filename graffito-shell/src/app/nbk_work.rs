//! What the workers do for the new notebooks: open the files with the keys, scan, and bring the
//! books up to date. Nothing here runs on the shell thread but [`Open::close`].
//!
//! The keys, the cards and the opened notes are only in [`Open`]. It ends with [`Open::close`]: at
//! the lock, at an erase, with another wallet or network. A worker that is still busy then stops
//! at its next step, writes no more and says no more.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::{Deref, DerefMut};
use std::path::PathBuf;
use std::sync::atomic::{fence, AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, TryLockError};
use std::time::Duration;

use app_core::chain::{node_cannot_say, AnyTransport, ChainClient, NoIndex, NotWatched, Spender, Transport, TxLookupStatus, TxPlace};
use app_core::identity::{index_fp8, parse_key_material, KeyMaterial};
use app_core::notebook_account::{next_notebook_to_restore, AddressBook, Notebook};
use app_core::notebook_keys::{CardsToMake, NotebookKeys};
use app_core::notebook_scan::{scan_notebook, search_again, search_notebook, FullScan, NotebookScan, Reach};
use app_core::notebook_send::{what_is_missing, Before};
use app_core::notebook_state::{
    cards_after_restore, CardList, CardsNotKnown, GoesOn, NoAnswer, NotebookState, Session, Unlocked,
};
use app_core::notebook_store::{
    Answer, Book, Contacts, Files, Index, IndexRow, Missing, Opened, Read, Restoring, SeenBlock, SeenBlocks, Slot,
    StoreError, WhyRestore, OF_NOBODY,
};
use app_core::notes_core::note_format::card::Card;
use app_core::notes_core::note_format::own_cards::OwnCards;
use app_core::notes_core::note_format::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use app_core::notes_core::Network;
use app_core::Error;

use super::nbk_facts::{id_text, is_in_a_block, proof_of, sats_of, Facts, NotThere};
use super::pending::{post, Poster};
use super::seed_cell::WeakCell;
use super::State;
use crate::view::{
    NbkCardBehind, NbkNoCard, NbkNodeCannot, NbkNotReadable, NbkRefused, NbkReviewView, NbkSending, NbkStatus, NbkStepReviewView, NbkWhyNoNew,
};

/// What the owner does with a notebook.
#[path = "nbk_acts.rs"]
mod acts;
pub(in crate::app) use acts::{next_number, Act, ActEnd, Did, Given, Shown, What};

/// Writing: what it costs, the signed bytes, and sending them.
#[path = "nbk_send.rs"]
mod send;
pub(in crate::app) use send::{Draft, Make, Priced, Rates, Wanted, Whom};

/// The contacts: their file, and a card that came in.
#[path = "nbk_people.rs"]
mod people;
pub(in crate::app) use people::{CardGiven, CardLook, Given as GivenCard, Known, People, Unsaved};

/// The own card: handed over, and recorded.
#[path = "nbk_own.rs"]
mod own;
pub(in crate::app) use own::{NewCardWanted, OwnCardPage};

/// One note: its password, the card behind it, and the owner's marks.
#[path = "nbk_open.rs"]
mod note;
pub(in crate::app) use note::{Tried, Typed};

/// The end of a notebook, and the sats that came with notes.
#[path = "nbk_steps.rs"]
mod steps;
pub(in crate::app) use steps::{Estimated, Goal, RestTo, StepWanted};

/// How often a scan is made again because the book changed or a card was not found.
const TRIES: usize = 3;
/// How many notebooks searches add before the owner asks for more ([`Index::found`]). A server that
/// makes up payments could add them for ever, and each one stays, with its cards to make at every
/// unlock.
pub(super) const NEW_ONES: u32 = if cfg!(test) { 4 } else { 20 };
/// How often a refresh goes on with the received notes that it did not get to. Then the lane is free for
/// other scans, and the shell starts the next one ([`State::go_on_with_notes`]).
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
    /// The same, after a search that stopped at [`NEW_ONES`]: only the owner asks for this.
    Further,
    /// One notebook; `whole`: all of it again.
    One { number: u32, whole: bool },
    /// A new notebook, with the name in [`Open::says_name`].
    Create,
    /// Its page of writing or of a higher fee is open: what an estimate needs.
    Write(u32),
    /// Signs what [`Open::says_wanted`] has, for the owner to look at.
    Review(u32),
    /// The own card of this notebook, to be handed over.
    OwnCard(u32),
    /// Signs the card of [`Open::says_new_card`], for the owner to look at.
    ReviewCard(u32),
    /// Looks at the card of [`Open::says_card_given`] with this notebook.
    Card(u32),
    /// Opens a note with the password of [`Open::says_password`]. It asks no server.
    Password(u32),
    /// Looks for the card behind the note of [`Open::says_behind`].
    Behind(u32),
    /// What [`Open::says_estimate`] would cost, and signs what [`Open::says_step`] has, for the owner to
    /// look at: closing, or moving the sats that came with notes.
    Step(u32),
}

/// What the app gives to servers. An answer that was asked for before a sending ended can lack what was
/// sent, in the notebook that paid and in the one that was paid. One for all wallets and servers, and kept
/// over a lock: a sending can end after it.
#[derive(Clone, Default)]
pub(in crate::app) struct Sendings(Arc<SendingsNow>);

#[derive(Default)]
struct SendingsNow {
    /// Goes up when one ends. What was asked for before that can have been asked too early.
    count: AtomicU64,
    on_the_way: AtomicU64,
}

impl Sendings {
    /// Read before the first question of a look.
    pub fn count(&self) -> u64 {
        self.0.count.load(Ordering::SeqCst)
    }

    pub fn on_the_way(&self) -> bool {
        self.0.on_the_way.load(Ordering::SeqCst) > 0
    }

    pub fn starts(&self, poster: &Poster) -> Sending {
        self.0.on_the_way.fetch_add(1, Ordering::SeqCst);
        Sending { of: self.clone(), poster: poster.clone() }
    }
}

/// One sending, until the server answered, or did not, or nothing went out.
pub(in crate::app) struct Sending {
    of: Sendings,
    poster: Poster,
}

impl Drop for Sending {
    fn drop(&mut self) {
        // In this order: whoever sees that none is on its way sees the new count too.
        self.of.0.count.fetch_add(1, Ordering::SeqCst);
        self.of.0.on_the_way.fetch_sub(1, Ordering::SeqCst);
        post(&self.poster, |st| st.keys.nbk.sending_ended());
    }
}

/// Why a job, or a part of it, did not end as it should.
pub(in crate::app) enum Trouble {
    /// Locked, erased, or another wallet or network. Nothing is said.
    Over,
    Unreachable,
    Stopped,
    /// The owner's node still searches or loads. These have to be asked for again.
    NodeBusy(Vec<Notebook>),
    NodeCannot(NbkNodeCannot),
    /// What the chain has of this one notebook gives no answer.
    NoAnswer,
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
        match why {
            StoreError::Shut => Trouble::Over,
            why => Trouble::Store(why),
        }
    }
}

impl Trouble {
    /// `None`: it changes nothing.
    pub fn status(&self, own_node: bool) -> Option<NbkStatus> {
        Some(match self {
            Trouble::Over | Trouble::NodeBusy(_) => return None,
            Trouble::Unreachable => NbkStatus::ServerUnreachable { own_node },
            Trouble::Stopped | Trouble::NoAnswer => NbkStatus::SearchStopped { own_node },
            Trouble::NodeCannot(why) => NbkStatus::NodeCannot { why: *why },
            Trouble::Newer => NbkStatus::NotReadable { why: NbkNotReadable::NewerApp },
            Trouble::Store(_) => NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused },
        })
    }

    /// Whether the next notebook would end the same way.
    fn is_of_server(&self) -> bool {
        match self {
            Trouble::Unreachable | Trouble::Stopped | Trouble::NodeBusy(_) | Trouble::NodeCannot(_) => true,
            Trouble::Over | Trouble::NoAnswer | Trouble::Newer | Trouble::Store(_) => false,
        }
    }
}

/// What a worker says, for the shell thread.
pub(in crate::app) enum News {
    /// The files are read. The status is that of the list. An error: they are not, and why.
    Opened(Result<(Vec<Facts>, NbkStatus), NbkStatus>),
    Looking(u32, NbkStatus),
    Seen(Box<Facts>),
    /// [`Facts::lacking`], when a notebook that was out at the last look is back.
    Lacking(BTreeSet<u32>),
    Failed(u32, NbkStatus),
    /// There are more notebooks, and the search stopped at [`NEW_ONES`].
    More,
    /// Nobody saw the owner's node end the search in which no further notebook was found.
    MaybeMore,
    /// What came of [`Job::Create`].
    Made(Result<(), NbkWhyNoNew>),
    /// What came of an [`Act`], if there is something to show.
    Did(Did),
    /// What a fee is now. `None`: the server did not say.
    Rates(Option<Rates>),
    /// An estimate has what it needs.
    CanPrice,
    /// What the draft with this version costs. `None`: not known.
    Priced(u64, Option<Result<Priced, NbkRefused>>),
    /// What the waiting one of the page "Speed up" cost, by the number of that question. `None`: not known.
    Before(u64, Option<Result<Before, NbkRefused>>),
    /// What came of a [`Wanted`], by its number.
    Reviewed(u64, Result<Box<NbkReviewView>, NbkRefused>),
    /// This was not saved, so it was not sent.
    NotSent(String, NbkRefused),
    Sent(String, NbkSending),
    /// The contacts as they are now.
    People(People),
    /// What the owner said of a contact was not saved.
    PeopleNotSaved(NbkNotReadable),
    /// What became of a card that was given, by the number of that look.
    CardLooked(u64, Box<CardLook>),
    CardAdded(u64, u32),
    /// What came of a password, by the number of that try.
    Tried { number: u32, turn: u64, note: Txid, tried: Tried },
    /// With why the owner's node cannot find it, if that is so.
    Behind(u64, NbkCardBehind, Option<NoIndex>),
    /// A mark of the owner was not saved.
    NotMarked,
    OwnCard(u32, Box<OwnCardPage>),
    /// What came of a [`NewCardWanted`], by its number.
    CardReviewed(u64, Result<Box<NbkStepReviewView>, NbkNoCard>),
    /// What a step would do, by the number of that wish.
    Estimated(u64, Result<Box<Estimated>, NbkRefused>),
    /// What came of a [`StepWanted`] that signs, by its number.
    StepReviewed(u64, Result<Box<NbkStepReviewView>, NbkRefused>),
    /// The last word of every [`Act`].
    Acted(Act),
    /// The last word of every job, also of one that never ran. `None`: the status of the list
    /// stays as it was.
    Ended(Job, Option<NbkStatus>),
    /// Instead of that: the owner's node still searches, and the job has to come again.
    Waits(Job),
    /// Now, if this is still what it waits for.
    AskAgain(Job, u64),
}

/// Says that a job ended, however it did.
pub(in crate::app) struct End {
    pub poster: Poster,
    pub id: u64,
    pub job: Job,
    pub list: Option<NbkStatus>,
    pub waits: bool,
}

impl Drop for End {
    fn drop(&mut self) {
        let (id, job) = (self.id, self.job);
        let news = if self.waits { News::Waits(job) } else { News::Ended(job, self.list) };
        post(&self.poster, move |st| st.notebooks_said(id, news));
    }
}

/// The server of a job.
pub(in crate::app) struct Server<'a> {
    pub net: &'a ChainClient<AnyTransport>,
    /// Has the owner's node watch these notebooks (`ChainClient::register_notebooks`).
    pub watch: &'a dyn Fn(&[&Notebook]) -> Result<(), NotWatched>,
    /// Whether the owner's node searches its chain now, or does not say. Asked after a search of a
    /// whole notebook.
    pub searches: &'a dyn Fn() -> bool,
    /// How long its chain is. `None`: it does not say, or it has not all blocks yet. Asked only
    /// before something counts as not there.
    pub height: &'a dyn Fn() -> Option<u64>,
    /// Whether what a search of the whole notebook did not find can count as not there
    /// (`ChainClient::searched_whole`).
    pub searched_whole: &'a dyn Fn(&Notebook) -> Result<bool, Error>,
    /// Why the owner's node cannot say that a transaction is not there. `None`: it can, or it is
    /// not such a node, or it does not answer. Asked only where that stops something.
    pub no_index: &'a dyn Fn() -> Option<NoIndex>,
    pub own_node: bool,
    /// The owner chose this server: it is not the one that the app comes with.
    pub chosen: bool,
}

/// The server until the job is over: then every question is an error at once.
struct Asked<'a> {
    of: &'a AnyTransport,
    open: &'a Open,
    /// The server answered, and had no word for a transaction or for its block. No call that failed.
    cannot_say: Cell<bool>,
}

impl Asked<'_> {
    fn failed(&self, why: &Error) {
        self.cannot_say.set(self.cannot_say.get() || node_cannot_say(why));
    }

    fn server(&self) -> Result<&AnyTransport, Error> {
        if self.open.is_over() { Err(Error::Store("the job is over".into())) } else { Ok(self.of) }
    }
}

impl Transport for Asked<'_> {
    fn get_text(&self, path: &str) -> Result<String, Error> {
        self.server()?.get_text(path).inspect_err(|why| self.failed(why))
    }
    fn post_text(&self, path: &str, body: String) -> Result<String, Error> {
        self.server()?.post_text(path, body)
    }
    fn get_texts(&self, paths: &[String]) -> Result<Vec<String>, Error> {
        self.server()?.get_texts(paths).inspect_err(|why| self.failed(why))
    }
    fn spenders(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        self.server()?.spenders(coins)
    }
    fn tx_places(&self, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        let places = self.server()?.tx_places(txids).inspect_err(|why| self.failed(why))?;
        self.cannot_say.set(self.cannot_say.get() || places.contains(&TxPlace::NotKnown));
        Ok(places)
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
    /// What the last refresh of this scan and session gave. `None`: a note cannot be written.
    state: Option<NotebookState>,
    /// What the owner looks at now.
    ready: Option<send::Ready>,
    /// Answers of the server that an estimate needs again.
    heard: BTreeMap<String, String>,
    not_there: NotThere,
    blocks: Blocks,
    /// The whole notebook was searched since the unlock.
    searched: bool,
}

/// The blocks that servers named for one transaction of the notebook.
#[derive(Default)]
struct Named {
    /// The last word of a server of the owner.
    chosen: Option<u64>,
    /// Claims: what any other server says on top of that since then, or nobody knows which one. Not only
    /// the last or the highest: one that is made up must not hide one that is true.
    others: BTreeSet<u64>,
}

/// The block of each transaction of the notebook that a server named since the unlock, those of the
/// scan from the file, and the highest ones that the book has: a server whose chain ends below them is
/// behind, and says of what came later that it is not there. A height that a server only claims for
/// its chain is not here, or one that is much too high would shut the way out. One with a transaction
/// can be wrong too. Of a server of the owner it goes when such a server names another block for that
/// one. Of any other server it is a claim, which is weighed at the end of the chain of a server of the
/// owner: [`AHEAD`].
///
/// After a reorganisation a transaction can be in a lower block or in none. The first is named by the
/// next server. In the second case the way out is shut only until the new chain is as long as the old
/// one was: it is a height and not a certain block that a server has to have.
///
/// There are at most [`CLAIMS`] claims, and one of [`OF_NOBODY`]: [`Self::keeps_few`].
#[derive(Default)]
struct Blocks(BTreeMap<Txid, Named>);

/// How many claims are kept as they were named, here and in the book. A server can name other blocks at
/// each look, for ever.
const CLAIMS: usize = 64;

/// How far a claim ([`Named::others`]) can be above the end of the chain of a server of the owner and
/// still count there: about two weeks of blocks. Below that this server can be the one that is behind,
/// and a claim that was made up ends when the chain has grown so far. What is higher counts for nothing
/// there and goes: a server can name any height, and it would shut the way out for good. The price: a
/// server of the owner that is further behind than that shows what only another server had as not there,
/// and what it dropped then is not known again until a server names it.
const AHEAD: u64 = 2016;

fn is_made_up(claim: u64, end: u64) -> bool {
    claim > end.saturating_add(AHEAD)
}

impl Blocks {
    /// What a server of the owner (`chosen`) says last counts. Any other one only adds one: a
    /// wrong lower one would let a server that is behind say that something is gone.
    fn saw(&mut self, of: Txid, height: u64, chosen: bool) {
        let named = self.0.entry(of).or_default();
        if chosen {
            *named = Named { chosen: Some(height), others: BTreeSet::new() };
        } else if Some(height) > named.chosen {
            named.others.insert(height);
        }
    }

    /// The highest [`CLAIMS`] claims stay as they are. In the place of all others there is one, as high as
    /// the highest of them, so a server that lacks what one of them says lacks that height too. It must
    /// protect until then, whatever is said later of the transactions that it stands for: it is of
    /// nobody, no server can name another block for it, and it is never dropped, only lowered
    /// ([`Self::drops_made_up`]).
    ///
    /// The price is paid only after so many claims, and is what one made-up claim costs anyway: at a server
    /// of the owner the way out can be shut until its chain has [`AHEAD`] more blocks. With true claims it
    /// is nothing: these are the oldest ones.
    ///
    /// A book can have several of nobody, and few of all others: the highest stands for them all.
    fn keeps_few(&mut self) {
        if let Some(nobody) = self.0.get_mut(&OF_NOBODY) {
            nobody.others = nobody.others.last().copied().into_iter().collect();
        }
        let mut claims: Vec<(u64, Txid)> = self.claims().filter(|(_, of)| *of != OF_NOBODY).collect();
        claims.sort_unstable();
        claims.truncate(claims.len().saturating_sub(CLAIMS));
        let Some((highest, _)) = claims.last().copied() else { return };
        for (height, of) in claims {
            self.0.entry(of).and_modify(|named| { named.others.remove(&height); });
        }
        let nobody = self.0.entry(OF_NOBODY).or_default();
        nobody.others = nobody.others.last().copied().max(Some(highest)).into_iter().collect();
        self.0.retain(|_, named| named.chosen.is_some() || !named.others.is_empty());
    }

    fn claims(&self) -> impl Iterator<Item = (u64, Txid)> + '_ {
        self.0.iter().flat_map(|(of, named)| named.others.iter().map(|height| (*height, *of)))
    }

    /// The book was read again, and somebody else wrote it: what it says comes to what is known here, and
    /// takes nothing away. Of two last words of a server of the owner the higher one counts.
    fn joins(&mut self, saved: &SeenBlocks) {
        if let Some(SeenBlock { height, of }) = saved.chosen {
            let named = self.0.entry(of).or_default();
            named.chosen = named.chosen.max(Some(height));
            named.others.retain(|claim| Some(*claim) > named.chosen);
        }
        saved.claims.iter().for_each(|claim| self.saw(claim.of, claim.height, false));
        self.keeps_few();
    }

    /// `last` is the scan before `now`: nobody knows any more which server it is of. A quick look
    /// (not `whole`) takes over what it did not ask again, so there only a block that `last` does not
    /// have is of this server.
    fn saw_all(&mut self, saved: &SeenBlocks, last: Option<&NotebookScan>, now: &NotebookScan, whole: bool, chosen: bool) {
        // Those that are new here, found before one of them is put in: two can be of one transaction.
        let all = saved.chosen.iter().map(|block| (*block, true)).chain(saved.claims.iter().map(|block| (*block, false)));
        let new: Vec<_> = all.filter(|(block, _)| !self.0.contains_key(&block.of)).collect();
        new.into_iter().for_each(|(SeenBlock { height, of }, chosen)| self.saw(of, height, chosen));
        let before = |id: &Txid| last.and_then(|last| last.transactions.get(id)?.height);
        for (id, height) in last.into_iter().flat_map(|last| &last.transactions).filter_map(|(id, t)| Some((*id, t.height?))) {
            self.saw(id, height, false);
        }
        for (id, height) in now.transactions.iter().filter_map(|(id, t)| Some((*id, t.height?))) {
            self.saw(id, height, chosen && (whole || before(&id) != Some(height)));
        }
        // Not before: this server can have said of one that `last` has that it is in another block.
        self.keeps_few();
    }

    /// At a server of the owner: the claims that count for nothing there are gone, also for the book. The
    /// one of [`OF_NOBODY`] can stand for a lower one that does count, so it only gets as low as the
    /// highest that can. Whether there were any.
    fn drops_made_up(&mut self, server: &Server<'_>) -> bool {
        // It is asked only if there is a claim above all that a server of the owner named.
        let highest = self.claims().map(|(height, _)| height).max();
        if !server.chosen || highest <= self.0.values().filter_map(|named| named.chosen).max() {
            return false;
        }
        let Some(end) = (server.height)().filter(|end| highest.is_some_and(|claim| is_made_up(claim, *end))) else { return false };
        self.0.retain(|of, named| {
            if *of == OF_NOBODY {
                named.others = named.others.iter().map(|claim| (*claim).min(end.saturating_add(AHEAD))).collect();
            }
            named.others.retain(|claim| !is_made_up(*claim, end));
            named.chosen.is_some() || !named.others.is_empty()
        });
        true
    }

    /// Those for the book, which keeps them over a lock: the highest that a server of the owner named,
    /// and the claims. Not one above the end of the chain of the server that names it: no good server
    /// says such a thing. A saved one goes or gets lower only if a server of the owner said so
    /// ([`Self::saw`], [`Self::drops_made_up`]). After [`Self::saw_all`], which has the saved ones.
    fn to_save(&self, saved: &SeenBlocks, tip: impl FnOnce() -> Result<u64, Error>) -> Result<SeenBlocks, Error> {
        let both = |to: u64| {
            // All that are here, also a lower one or two in one block: a server can name one only to have it
            // go later, and what it hid until then would be lost. The one of nobody always: what it stands
            // for can be lower than the end.
            let known: BTreeSet<_> = saved.claims.iter().map(|b| (b.height, b.of)).collect();
            let claims: BTreeSet<_> = self.claims().filter(|b| b.0 <= to || b.1 == OF_NOBODY || known.contains(b)).collect();
            // A height above the end of a chain can be in the place of the saved one here.
            let stays = saved.chosen.filter(|saved| self.0.get(&saved.of).and_then(|named| named.chosen) >= Some(saved.height));
            let chosen = self.0.iter().filter_map(|(id, named)| Some(SeenBlock { height: named.chosen?, of: *id }));
            let chosen = chosen.filter(|b| b.height <= to).chain(stays);
            SeenBlocks { chosen: chosen.max_by_key(|b| (b.height, Some(*b) == saved.chosen, b.of)), claims: claims.into_iter().rev().map(|(height, of)| SeenBlock { height, of }).collect() }
        };
        let all = both(u64::MAX);
        if all == *saved { Ok(all) } else { Ok(both(tip()?)) }
    }

    /// Whether the server has all of them, so that it can say that something is not there.
    fn are_all_on(&self, server: &Server<'_>) -> bool {
        let Some(end) = (server.height)() else { return false };
        let counts = |(claim, of): &(u64, Txid)| *of == OF_NOBODY || !(server.chosen && is_made_up(*claim, end));
        let claims = self.claims().filter(counts).map(|(claim, _)| claim);
        self.0.values().filter_map(|named| named.chosen).chain(claims).all(|height| height <= end)
    }
}

#[derive(Default)]
struct Vault {
    files: Option<Files>,
    index: Index,
    slot: Option<Slot<Index>>,
    people: people::Held,
    /// In boxes: one that is taken out leaves no key bytes behind.
    held: BTreeMap<u32, Box<Held>>,
    /// Those that a job has taken out ([`Open::take`]).
    out: BTreeSet<u32>,
    /// [`Self::lacking`] was asked for while one was out. It is said again when all are back.
    owes_lacking: bool,
}

/// Whether the notebooks are still open: for [`Open`] and for the gate of its files.
struct Alive {
    over: AtomicBool,
    cell: WeakCell,
    /// How many wait for the disk now. Only tests ask. Not `cfg(test)`: the guard of network calls
    /// (`net_thread_contract_tests.rs`) reads a file up to the first one.
    waits: std::sync::atomic::AtomicUsize,
}

impl Alive {
    /// Also from the moment the app leaves the screen, before the shell thread knows.
    fn is_over(&self) -> bool {
        self.over.load(Ordering::SeqCst) || self.cell.upgrade().is_none_or(|cell| cell.is_away())
    }

    /// Held for one step on the disk: an erase comes before it or after it.
    fn gate(&self) -> Option<MutexGuard<'static, ()>> {
        self.waits.fetch_add(1, Ordering::SeqCst);
        let held = hold_disk();
        self.waits.fetch_sub(1, Ordering::SeqCst);
        (!self.is_over()).then_some(held)
    }
}

/// The notebooks of one phrase on one network, from the unlock to the lock.
pub(in crate::app) struct Open {
    pub id: u64,
    pub about: About,
    pub poster: Poster,
    alive: Arc<Alive>,
    dir: PathBuf,
    host: Arc<dyn crate::Host>,
    /// What the last search for notebooks waits for. The next one asks for these first, and does
    /// not look at all the others each time.
    waited: Mutex<Vec<Notebook>>,
    unsaved: Unsaved,
    sendings: Sendings,
    /// For the workers, one at a time.
    vault: Mutex<Vault>,
    /// A notebook is back in the vault.
    back: Condvar,
    said: Mutex<Said>,
}

/// Whoever has the vault. A lock can come meanwhile, and does not wait for this: then the secrets go
/// when this one lets the vault go.
struct Holds<'a> {
    open: &'a Open,
    /// `None` only while it is dropped, and in [`Open::wait_for_a_job`].
    vault: Option<MutexGuard<'a, Vault>>,
}

impl Deref for Holds<'_> {
    type Target = Vault;

    fn deref(&self) -> &Vault {
        self.vault.as_ref().expect("held until the drop")
    }
}

impl DerefMut for Holds<'_> {
    fn deref_mut(&mut self) -> &mut Vault {
        self.vault.as_mut().expect("held until the drop")
    }
}

impl Drop for Holds<'_> {
    fn drop(&mut self) {
        // In this order: a lock that comes before the look is seen by it, and one that comes later
        // finds the vault free.
        drop(self.vault.take());
        fence(Ordering::SeqCst);
        if self.open.is_over() {
            self.open.wipe();
        }
    }
}

/// Names that the owner typed, for the job that comes next. No key of a job has one.
#[derive(Default)]
struct Said {
    /// Of a new notebook.
    new: Option<String>,
    /// Of the newest own card, by notebook.
    cards: BTreeMap<u32, String>,
    /// What to sign, with its text and password.
    wanted: Option<Wanted>,
    /// A card that somebody gave to the owner.
    card: Option<CardGiven>,
    new_card: Option<NewCardWanted>,
    /// The password of a note, only until a job takes it.
    typed: Option<Typed>,
    /// The note whose card is looked for: its notebook, and the number of that look.
    behind: Option<(u32, u64, Txid)>,
    /// A step to look at before it is signed, and one to sign.
    estimate: Option<StepWanted>,
    step: Option<StepWanted>,
}

/// What a scan starts from. Nothing of it is secret.
struct Start {
    notebook: Notebook,
    addresses: Option<AddressBook>,
    scan: Option<NotebookScan>,
    /// Card numbers that the owner has used.
    cards: Option<u16>,
}

/// Looks at most [`ROUNDS`] times. `goes_on` gets what each look found, the last one too, and says
/// whether there is more to look at.
pub(in crate::app) fn in_rounds<S, C>(
    on: &mut C,
    mut look: impl FnMut(&C) -> Result<S, Trouble>,
    mut goes_on: impl FnMut(&S, &mut C) -> Result<bool, Trouble>,
) -> Result<S, Trouble> {
    let mut round = 1;
    loop {
        let found = look(on)?;
        if !goes_on(&found, on)? || round == ROUNDS {
            return Ok(found);
        }
        round += 1;
    }
}

/// What a scan gave.
enum Seen {
    /// `whole`: the same scan, if it was of everything.
    /// `certain`: what it did not find can count as not there ([`Server::searched_whole`]).
    New { scan: NotebookScan, whole: Option<Box<FullScan>>, certain: bool, before: Box<AddressBook>, after: Box<AddressBook> },
    /// For a notebook without a book.
    Search { full: Box<FullScan>, certain: bool },
}

enum Taken<T> {
    Done(T),
    /// The book is another one now, or lacks something that only a whole search can find.
    Again { whole: bool },
}

impl Open {
    pub fn new(about: About, poster: Poster, cell: WeakCell, dir: PathBuf, host: Arc<dyn crate::Host>, unsaved: Unsaved, sendings: Sendings) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let alive = Arc::new(Alive {
            over: AtomicBool::new(false),
            cell,
            waits: Default::default(),
        });
        Open {
            id, about, poster, alive, dir, host, unsaved, sendings,
            waited: Mutex::default(), vault: Mutex::default(), back: Condvar::new(), said: Mutex::default(),
        }
    }

    /// Ends it, and never waits. The secrets go now, or, if somebody has the vault, when they let it
    /// go ([`Holds`]). Those of the one notebook that a worker has taken out go when the server has
    /// answered the question that it waits for ([`Self::take`]).
    pub fn close(&self) {
        self.wipe();
        self.back.notify_all();
        *self.says() = Said::default();
    }

    /// It is over for good, and the vault is empty as soon as nobody has it.
    fn wipe(&self) {
        self.alive.over.store(true, Ordering::SeqCst);
        fence(Ordering::SeqCst);
        let mut vault = match self.vault.try_lock() {
            Ok(vault) => vault,
            Err(TryLockError::Poisoned(vault)) => vault.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        *vault = Vault::default();
    }

    fn is_over(&self) -> bool {
        self.alive.is_over()
    }

    fn go_on(&self) -> Result<(), Trouble> {
        if self.is_over() { Err(Trouble::Over) } else { Ok(()) }
    }

    fn vault(&self) -> Result<Holds<'_>, Trouble> {
        let vault = Some(self.vault.lock().unwrap_or_else(PoisonError::into_inner));
        let vault = Holds { open: self, vault };
        self.go_on().map(|()| vault)
    }

    /// Lets the vault go until a job brings its notebook back, or for a moment: the app can leave the
    /// screen without a word to `back`.
    fn wait_for_a_job<'a>(&'a self, mut vault: Holds<'a>) -> Result<Holds<'a>, Trouble> {
        let held = vault.vault.take().ok_or(Trouble::Over)?;
        let waited = self.back.wait_timeout(held, Duration::from_millis(100));
        vault.vault = Some(waited.unwrap_or_else(PoisonError::into_inner).0);
        self.go_on().map(|()| vault)
    }

    fn says(&self) -> MutexGuard<'_, Said> {
        self.said.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// For the next [`Job::Create`].
    pub fn says_name(&self, name: String) {
        self.says().new = Some(name);
    }

    /// The name that the newest own card had, for the next look at this notebook.
    pub fn says_card(&self, number: u32, name: String) {
        self.says().cards.insert(number, name);
    }

    fn say(&self, news: News) {
        let id = self.id;
        post(&self.poster, move |st: &mut State| st.notebooks_said(id, news));
    }

    /// The key of the phrase, for as long as the caller keeps it.
    fn material(&self) -> Result<KeyMaterial, Trouble> {
        self.go_on()?;
        let text = self.alive.cell.upgrade().and_then(|cell| cell.copy()).ok_or(Trouble::Over)?;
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
        let files = {
            let _gate = self.alive.gate().ok_or(Trouble::Over)?;
            Files::new(&self.dir, self.about.network, &self.about.phrase, mark)?
        };
        let alive = self.alive.clone();
        let files = files.only_through(Arc::new(move || alive.gate()));
        let mut list = NbkStatus::NotAsked;
        let (index, slot) = match files.read_index()? {
            Read::NoneYet(slot) => (Index::default(), slot),
            Read::Good(index, slot) => (index, slot),
            Read::SetAside(slot) => {
                list = NbkStatus::NotReadable { why: NbkNotReadable::FileSetAside };
                (Index::default(), slot)
            }
            Read::Newer => return Err(Trouble::Newer),
        };
        vault.people = people::Held::open(&files, &self.material()?, self.about.network, &self.unsaved)?;
        self.say(News::People(vault.people.shown()));
        let mut facts = Vec::new();
        if !index.notebooks.is_empty() {
            let material = self.material()?;
            for row in &index.notebooks {
                let held = self.open_one(&files, &material, row.number)?;
                let mut known = Facts::from_disk(row, held.scan.as_ref(), held.status(), held.unseen_end());
                known.told_lost = held.told_lost();
                if let HeldBook::Good(book) = &held.book {
                    (known.proof, known.own_card) = proof_of(book);
                }
                facts.push(known);
                vault.held.insert(row.number, Box::new(held));
            }
        }
        (vault.files, vault.index, vault.slot) = (Some(files), index, Some(slot));
        Ok((facts, list))
    }

    fn open_one(&self, files: &Files, material: &KeyMaterial, number: u32) -> Result<Held, Trouble> {
        // The list has it, so its keys can be made.
        let keys = NotebookKeys::from_key(material, self.about.network, number).map_err(|_| Trouble::Over)?;
        let own = CardsToMake::of(material, keys.notebook()).and_then(CardsToMake::make).map_err(|_| Trouble::Over)?;
        let FromDisk { book, scan, slot } = FromDisk::read(files, &keys, &own)?;
        Ok(Held {
            session: Session::new(&keys), keys, own, book, scan, slot, state: None, ready: None, heard: BTreeMap::new(),
            not_there: NotThere::default(), blocks: Blocks::default(), searched: false,
        })
    }

    // --- jobs with a server ---

    /// The job, and in `end` how the list stands after it, or that the job has to come again.
    pub fn run(&self, server: &Server<'_>, end: &mut End) {
        let done = match end.job {
            Job::List => self.look_at_list(server),
            Job::Further => self.may_find_more().and_then(|()| self.look_at_list(server)),
            Job::One { number, whole } => self.look_and_say(server, number, whole),
            Job::Write(number) => self.get_ready_to_write(server, number),
            Job::Review(_) => {
                self.review(server);
                return;
            }
            Job::OwnCard(number) => self.own_card(server, number),
            Job::ReviewCard(_) => self.review_card(server),
            Job::Card(number) => self.look_at_cards(server, number),
            Job::Password(number) => self.try_passwords(number),
            Job::Behind(number) => self.look_behind(server, number),
            Job::Step(_) => self.steps(server),
            Job::Create => {
                self.say(News::Made(self.create(server)));
                return;
            }
        };
        end.waits = matches!(done, Err(Trouble::NodeBusy(_)));
        if matches!(end.job, Job::List | Job::Further) {
            end.list = done.map_or_else(|why| why.status(server.own_node), |()| Some(NbkStatus::UpToDate));
        }
    }

    /// There is no server to ask: `why`.
    pub fn no_server(&self, why: Error, own_node: bool, end: &mut End) {
        let why = self.failed(why);
        let status = why.status(own_node);
        match (end.job, status) {
            (Job::Create, _) => self.say(News::Made(Err(acts::no_new(&why)))),
            (Job::List | Job::Further, _) => end.list = status,
            (Job::Review(_), _) => self.no_review(&why),
            (Job::OwnCard(number), _) => self.no_own_card(number),
            (Job::ReviewCard(_), _) => self.no_review_of_card(&why),
            (Job::Card(number), _) => self.no_look_at_card(number),
            (Job::Step(_), _) => self.no_steps(&why),
            (Job::One { number, .. } | Job::Write(number), Some(status)) => self.say(News::Failed(number, status)),
            (Job::One { .. } | Job::Write(_), None) => {}
            (Job::Behind(number), _) => self.no_look_behind(number),
            (Job::Password(_), _) => {} // it asks no server
        }
    }

    fn look_at_list(&self, server: &Server<'_>) -> Result<(), Trouble> {
        let waited = || self.waited.lock().unwrap_or_else(PoisonError::into_inner);
        let first = std::mem::take(&mut *waited());
        let first: Vec<&Notebook> = first.iter().collect();
        let done = self.watched(server, &first).and_then(|()| self.look_at_all(server));
        if let Err(Trouble::NodeBusy(notebooks)) = &done {
            *waited() = notebooks.clone();
        }
        done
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
        let (mut used, mut more, mut maybe_more) = (Vec::new(), false, false);
        while let Some(number) = next_notebook_to_restore(&used) {
            if !rows.contains(&number) {
                let asked = self.sendings.count();
                let (scan, certain) = self.look_for(server, number)?;
                more = scan.has_history() && self.vault()?.index.found >= NEW_ONES;
                if more {
                    break;
                }
                used.push(is_in_a_block(&scan));
                maybe_more |= !certain && !scan.has_history();
                if scan.has_history() {
                    println!("cb: nbk found");
                    self.put_in(server, number, scan, certain, None, asked)?;
                }
                continue;
            }
            if let Some(at) = known.iter().position(|n| *n == number) {
                known.remove(at);
                self.look_and_say(server, number, false)?;
            }
            let vault = self.vault()?;
            let scan = vault.held.get(&number).and_then(|held| held.scan.as_ref());
            // Not known counts as used: then one more is looked for.
            used.push(scan.is_none_or(is_in_a_block));
        }
        // Behind two that are not used: only the list on this device knows them.
        known.into_iter().try_for_each(|number| self.look_and_say(server, number, false))?;
        if more {
            self.say(News::More);
            return Err(Trouble::Stopped);
        }
        if maybe_more {
            self.say(News::MaybeMore);
        }
        Ok(())
    }

    /// The owner wants what is behind [`NEW_ONES`].
    fn may_find_more(&self) -> Result<(), Trouble> {
        let files = self.vault()?.files.clone().ok_or(Trouble::Newer)?;
        self.change_list(&files, |index| index.found = 0)
    }

    /// An error only if it is one of the server, or the job is over or has to come again.
    fn look_and_say(&self, server: &Server<'_>, number: u32, whole: bool) -> Result<(), Trouble> {
        match self.look_at(server, number, whole) {
            Ok(()) => {}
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

    /// Searches notebook `number`, which is not in the list.
    ///
    /// Unlike in [`Self::look_at`] this also takes a search of the owner's node that nobody saw end
    /// ([`Server::searched_whole`]): on a long chain each one ends so, and no notebook could be made or
    /// restored there. The result says whether it was seen, and the book keeps that
    /// ([`Book::unseen_end`]).
    fn look_for(&self, server: &Server<'_>, number: u32) -> Result<(FullScan, bool), Trouble> {
        // The next one with it, so that a node searches its chain once for both.
        let [notebook, next] = {
            let material = self.material()?;
            let of = |number| Notebook::from_key(&material, self.about.network, number).map_err(|_| Trouble::Over);
            [of(number)?, of(number + 1)?]
        };
        self.watched(server, &[&notebook, &next])?;
        let (scan, _) = search_notebook(&self.net(server), &notebook).map_err(|why| self.failed(why))?;
        self.was_whole(server, &notebook)?;
        Ok((scan, (server.searched_whole)(&notebook).map_err(|why| self.failed(why))?))
    }

    /// After a search of the whole notebook, before anything rests on what it did not find: that a
    /// payment is gone, that something can be let go, that a number was never used. A node that
    /// searches its chain by now says "nothing there" too. The scan asks that only once, at its start.
    /// Whether the node searched to the end is another question: [`Server::searched_whole`].
    fn was_whole(&self, server: &Server<'_>, notebook: &Notebook) -> Result<(), Trouble> {
        if (server.searches)() { Err(Trouble::NodeBusy(vec![notebook.clone()])) } else { self.go_on() }
    }

    /// Puts a notebook that exists into the list, and restores it from this search if it has no
    /// book here. `certain`: as in [`Seen`]. `name`: the owner gave it. Without one a search found it, and it counts for
    /// [`NEW_ONES`]. `asked`: [`Sendings::count`] before the search.
    fn put_in(&self, server: &Server<'_>, number: u32, scan: FullScan, certain: bool, name: Option<&str>, asked: u64) -> Result<(), Trouble> {
        let mut row = IndexRow {
            number,
            name: name.map_or_else(|| app_core::notebooks::default_name(number), str::to_owned),
            archived: false,
            balance_sats: sats_of(&scan),
            notes: 0,
        };
        let restore = {
            let files = self.vault()?.files.clone().ok_or(Trouble::Newer)?;
            let new = self.open_one(&files, &self.material()?, number)?;
            self.change_list(&files, |index| match index.notebooks.iter().find(|there| there.number == number) {
                Some(there) => row = there.clone(),
                None => {
                    index.notebooks.push(row.clone());
                    index.found = index.found.saturating_add(u32::from(name.is_none()));
                }
            })?;
            let restore = matches!(new.book, HeldBook::Restore(_));
            let mut facts = Facts::from_disk(&row, None, new.status(), new.unseen_end());
            facts.told_lost = new.told_lost();
            self.vault()?.held.insert(number, Box::new(new));
            facts.set_searching(server.own_node);
            self.say(News::Seen(Box::new(facts)));
            restore
        };
        if !restore {
            // The list was lost and the book was not.
            return self.look_and_say(server, number, true);
        }
        self.take_and_say(server, number, Seen::Search { full: Box::new(scan), certain }, asked)
    }

    /// An error only if [`Self::look_and_say`] would give it.
    fn take_and_say(&self, server: &Server<'_>, number: u32, seen: Seen, asked: u64) -> Result<(), Trouble> {
        match self.take(server, number, seen, asked) {
            Ok(Taken::Done(())) => {}
            Ok(Taken::Again { whole }) => self.look_and_say(server, number, whole)?,
            Err(Trouble::Over) => return Err(Trouble::Over),
            Err(why) => self.say(News::Failed(number, why.status(server.own_node).unwrap_or_default())),
        }
        Ok(())
    }

    /// Puts `change` into the list. If somebody else has written the file, into what it says now.
    fn change_list(&self, files: &Files, mut change: impl FnMut(&mut Index)) -> Result<(), Trouble> {
        let mut vault = self.vault()?;
        let mut read_again = false;
        loop {
            let Vault { index, slot: Some(slot), .. } = &mut *vault else { return Err(Trouble::Newer) };
            let mut more = index.clone();
            change(&mut more);
            if more == *index {
                return Ok(());
            }
            match files.write_index(slot, &more) {
                Ok(()) => {
                    *index = more;
                    return Ok(());
                }
                Err(StoreError::Changed) if !read_again => read_again = true,
                Err(why) => return Err(why.into()),
            }
            vault.read_list(files)?;
        }
    }

    fn net<'a>(&'a self, server: &Server<'a>) -> ChainClient<Asked<'a>> {
        ChainClient::new(Asked { of: &server.net.transport, open: self, cannot_say: Cell::new(false) }, self.about.network)
    }

    fn failed(&self, why: Error) -> Trouble {
        if self.is_over() { Trouble::Over } else { why.into() }
    }

    /// Before every scan: the owner's node says "nothing there" for what it did not search.
    /// While it searches or loads this is [`Trouble::NodeBusy`]. That can take hours, so nothing
    /// waits for it here, on the lane of all scans: the shell sends the job again.
    pub(super) fn watched(&self, server: &Server<'_>, notebooks: &[&Notebook]) -> Result<(), Trouble> {
        self.go_on()?;
        Err(match (server.watch)(notebooks) {
            Ok(()) => return self.go_on(),
            Err(NotWatched::StillSearching | NotWatched::StillLoading) => {
                Trouble::NodeBusy(notebooks.iter().map(|notebook| (*notebook).clone()).collect())
            }
            Err(NotWatched::NodeTooOld) => Trouble::NodeCannot(NbkNodeCannot::TooOld),
            Err(NotWatched::OldBlocksDeleted) => Trouble::NodeCannot(NbkNodeCannot::OldBlocksDeleted),
            Err(NotWatched::SearchStopped(_)) => Trouble::Stopped,
            Err(NotWatched::NoAnswer(why)) => self.failed(why),
        })
    }

    /// Scans a notebook of the list, brings its book up to date and says what is there.
    fn look_at(&self, server: &Server<'_>, number: u32, mut whole: bool) -> Result<(), Trouble> {
        for _ in 0..TRIES {
            let asked = self.sendings.count();
            let start = self.start(number)?;
            let first = start.scan.is_none();
            self.say(News::Looking(number, NbkStatus::Searching { first, own_node: server.own_node }));
            self.watched(server, &[&start.notebook])?;
            let net = self.net(server);
            let seen = match start.addresses {
                None => search_notebook(&net, &start.notebook).map(|(scan, _)| Seen::Search { full: Box::new(scan), certain: true }),
                Some(before) => {
                    let (mut after, last) = (before.clone(), start.scan.as_ref());
                    let scans = match start.cards {
                        Some(cards) if !whole => {
                            scan_notebook(&net, &start.notebook, &mut after, last, Reach::Refresh { cards }).map(|scan| (scan, None))
                        }
                        _ => search_again(&net, &start.notebook, &mut after, last)
                            .map(|all| (NotebookScan::clone(&all), Some(Box::new(all)))),
                    };
                    scans.map(|(scan, whole)| {
                        Seen::New { scan, whole, certain: true, before: Box::new(before), after: Box::new(after) }
                    })
                }
            };
            let mut seen = seen.map_err(|why| self.failed(why))?;
            if !matches!(seen, Seen::New { whole: None, .. }) {
                self.was_whole(server, &start.notebook)?;
            }
            if let Seen::New { whole: Some(_), certain, .. } | Seen::Search { certain, .. } = &mut seen {
                *certain = (server.searched_whole)(&start.notebook).map_err(|why| self.failed(why))?;
            }
            match self.take(server, number, seen, asked)? {
                Taken::Done(()) => return Ok(()),
                Taken::Again { whole: all } => whole |= all,
            }
        }
        Err(Trouble::Store(StoreError::Changed))
    }

    /// The notebook, in the vault. Its book is good, waits for a search, or cannot be read: why.
    fn held<'v>(&self, vault: &'v mut Vault, number: u32) -> Result<&'v mut Held, Trouble> {
        let Vault { files: Some(files), index, held, .. } = vault else { return Err(Trouble::Newer) };
        if !held.contains_key(&number) {
            // Somebody else has put it into the list.
            if !index.notebooks.iter().any(|row| row.number == number) {
                return Err(StoreError::Changed.into());
            }
            held.insert(number, Box::new(self.open_one(files, &self.material()?, number)?));
        }
        let held = held.get_mut(&number).ok_or(Trouble::Over)?;
        // The disk refused before, or the file is another one now: once more.
        if matches!(held.book, HeldBook::No(Trouble::Store(_))) {
            held.read_again(files)?;
        }
        Ok(held)
    }

    fn start(&self, number: u32) -> Result<Start, Trouble> {
        let mut vault = self.vault()?;
        let held = self.held(&mut vault, number)?;
        let (addresses, cards) = match &held.book {
            HeldBook::Good(book) => {
                // Once with each unlock and each server, until it was seen: a node can have searched again.
                let unseen_end = book.unseen_end() && !held.searched;
                let last = book.cards().cards().map(|card| card.card().card().number()).max();
                let cards = last.map_or(0, |n| u16::from(n) + 1);
                (Some(book.addresses().clone()), (!book.cards_to_find() && !unseen_end).then_some(cards))
            }
            HeldBook::Restore(_) => (None, None),
            HeldBook::No(Trouble::Newer) => return Err(Trouble::Newer),
            HeldBook::No(Trouble::Store(why)) => return Err(Trouble::Store(why.clone())),
            HeldBook::No(_) => return Err(Trouble::Over),
        };
        Ok(Start { notebook: held.keys.notebook().clone(), addresses, scan: held.scan.clone(), cards })
    }

    /// What was seen goes into the book, the files and the facts to show, and these are said. `asked`:
    /// [`Sendings::count`] before the first question.
    ///
    /// The notebook is out of the vault meanwhile, because a server is asked with it: so
    /// [`Self::close`] finds all the others, and nothing comes back after it. The facts are said
    /// before anybody else has the notebook again: so what an [`Act`] says later is never older.
    fn take(&self, server: &Server<'_>, number: u32, seen: Seen, asked: u64) -> Result<Taken<()>, Trouble> {
        let (files, mut held) = {
            let mut vault = self.vault()?;
            let files = vault.files.clone().ok_or(Trouble::Newer)?;
            let held = vault.held.remove(&number).ok_or(Trouble::Over)?;
            vault.out.insert(number);
            (files, held)
        };
        let mut taken = self.take_into(&files, server, &mut held, number, seen);
        if matches!(taken, Err(Trouble::Store(StoreError::Changed))) {
            // The next try reads it from the file.
            held.book = HeldBook::No(StoreError::Changed.into());
            taken = Ok(Taken::Again { whole: false });
        }
        let mut vault = self.vault()?;
        self.puts_back(&mut vault, number, held);
        Ok(match taken? {
            Taken::Done(mut facts) => {
                // It can have another name by now.
                if let Some(row) = vault.index.notebooks.iter().find(|row| row.number == number) {
                    facts.name(&row.name, row.archived);
                }
                (facts.asked, facts.lacking) = (asked, Some(vault.lacking()));
                self.say(News::Seen(facts));
                Taken::Done(())
            }
            Taken::Again { whole } => Taken::Again { whole },
        })
    }

    /// After [`Self::take`] or [`Self::outside`] took it out.
    fn puts_back(&self, vault: &mut Vault, number: u32, held: Box<Held>) {
        vault.held.insert(number, held);
        vault.out.remove(&number);
        self.back.notify_all();
        if vault.owes_lacking && vault.out.is_empty() {
            self.say(News::Lacking(vault.lacking()));
        }
    }

    fn take_into(
        &self,
        files: &Files,
        server: &Server<'_>,
        held: &mut Held,
        number: u32,
        seen: Seen,
    ) -> Result<Taken<Box<Facts>>, Trouble> {
        let net = self.net(server);
        let Held { keys, own, session, book, scan: last, slot, not_there, blocks, state: known, searched: once, .. } = held;

        // A file that could not be written. What was seen is shown with it.
        let mut refused = None;
        let (asked_all, saw_end);
        let tip = || net.tip_height();
        let (scan, searched) = match (seen, &mut *book) {
            (Seen::New { scan, whole, certain, before, mut after }, HeldBook::Good(book)) => {
                (asked_all, saw_end) = (whole.is_some(), certain);
                let scan = if certain { scan } else { scan.not_whole() };
                blocks.saw_all(book.highest_blocks(), last.as_ref(), &scan, asked_all, server.chosen);
                if blocks.drops_made_up(server) && !asked_all {
                    return Ok(Taken::Again { whole: true }); // a quick look can have it still
                }
                book.saw_block(blocks.to_save(book.highest_blocks(), tip).map_err(|why| self.failed(why))?);
                book.mark_gone(&scan, &mut after)?;
                or_shown(book.scanned(keys, &before, *after), &mut refused)?;
                after_the_book();
                (scan, whole)
            }
            (Seen::Search { full, certain }, HeldBook::Restore(restoring)) => {
                (asked_all, saw_end) = (true, certain);
                restoring.end_not_seen(!certain);
                let (found, settled) = cards_after_restore(&net, &full, own, None).map_err(|_| self.no_answer())?;
                blocks.saw_all(&SeenBlocks::default(), last.as_ref(), &full, true, server.chosen);
                blocks.drops_made_up(server);
                restoring.saw_block(blocks.to_save(&SeenBlocks::default(), tip).map_err(|why| self.failed(why))?);
                *book = HeldBook::Good(Box::new(restoring.finish(keys, &full, &found, &settled)?));
                after_the_book();
                let scan = full.into_scan();
                (if certain { scan } else { scan.not_whole() }, None)
            }
            _ => return Ok(Taken::Again { whole: true }),
        };
        let HeldBook::Good(book) = book else { return Err(Trouble::Over) };

        // Never without its book: after a restart the older book would give a paid address again.
        // The other way round a refresh asks what only the book has as used.
        if let Some(slot) = slot.as_mut().filter(|_| refused.is_none()) {
            or_shown(files.write_scan(slot, &scan), &mut refused)?;
        }
        // Now, and not at the end: also if something below fails, the next look starts from this one.
        let before = last.replace(scan);
        *known = None; // it is of the scan before
        let Some(scan) = &*last else { return Err(Trouble::Over) };
        not_there.keep_what(before.as_ref(), scan, keys.notebook());
        let Heard { answers, cannot_say } = answers(&net, server, book, scan, before.as_ref(), blocks).map_err(|why| self.failed(why))?;
        book.saw_block(blocks.to_save(book.highest_blocks(), tip).map_err(|why| self.failed(why))?);
        not_there.sent = answers.iter().filter(|(_, answer)| *answer == Answer::NotKnown).map(|(id, _)| *id).collect();
        not_there.cannot_say = cannot_say;
        or_shown(book.answer(keys, &answers), &mut refused)?;
        let typed = self.says().cards.get(&number).cloned();
        let mut contacts = self.people()?;
        let others = |card: &Card| self.is_of_another(number, card);
        let mut refresh = |book: &mut Book, contacts: &Contacts| {
            let unlocked = Unlocked { keys, own, book, others: &others };
            let state = session.refresh(&net, scan, unlocked, contacts.all(), typed.as_deref()).map_err(|_| self.no_answer())?;
            match state.cards {
                CardList::NotKnown(CardsNotKnown::Store(why @ (StoreError::Changed | StoreError::Shut))) => {
                    Err(Trouble::from(why))
                }
                _ => Ok(state),
            }
        };
        let state = in_rounds(&mut contacts, |contacts| refresh(book, contacts), |state, contacts| {
            self.go_on()?;
            // Saved before the facts are said: who sent a note goes by the cards that are held.
            let others = match self.takes_over(state, contacts) {
                Err(Trouble::Store(why)) => { refused = Some(why); false }
                others => others?,
            };
            Ok(state.unfinished || others)
        })?;
        self.go_on()?;
        if lacks_a_card(&state) && !asked_all {
            return Ok(Taken::Again { whole: true });
        }
        *once |= asked_all;
        if asked_all {
            not_there.unseen_end = !saw_end;
            // Also by a server that is not of the owner, as each restore from one is: this lets nothing go.
            // But not by one that is behind, or while the book has not all of it.
            let is_done = book.unseen_end() && saw_end && refused.is_none() && has_all_found(&state.cards, &state.goes_on);
            if is_done && blocks.are_all_on(server) {
                or_shown(book.saw_search_end(keys), &mut refused)?;
            }
        }
        match searched {
            Some(all) => {
                (not_there.settled, not_there.unsure) = (None, None);
                let missing = what_is_missing(keys, &all, book).ok().flatten().filter(|_| server.chosen);
                if let Some(missing) = missing.filter(|_| blocks.are_all_on(server)) {
                    match none_is_there(&net, &missing, book, before.as_ref()) {
                        Proof::Not => {}
                        Proof::Lacks if saw_end => not_there.settled = Some(missing),
                        // Without that end also an index would not help, so this reason is the one that is said.
                        Proof::Lacks | Proof::CannotSay => not_there.unsure = Some(missing),
                    }
                }
            }
            None if state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete) || lacks_a_card(&state) => {}
            None => (not_there.settled, not_there.unsure) = (None, None),
        }
        // Of this server, also for what an earlier one could not say.
        let stops = !not_there.cannot_say.is_empty() || not_there.unsure.is_some();
        not_there.no_index = stops.then(|| (server.no_index)()).flatten();

        let notes = state.notes.iter().filter(|note| !note.marks.hidden).count();
        let mut row = None;
        let saved = self.change_list(files, |index| {
            if let Some(there) = index.notebooks.iter_mut().find(|row| row.number == number) {
                (there.balance_sats, there.notes) = (sats_of(scan), u32::try_from(notes).unwrap_or(u32::MAX));
                row = Some(there.clone());
            }
        });
        match saved {
            Err(Trouble::Store(why)) => refused = Some(why),
            saved => saved?,
        }
        let row = row.ok_or(StoreError::Changed)?;
        if refused.is_none() && tried_the_names(&state.cards) {
            // Not another one that was typed meanwhile.
            let mut said = self.says();
            if said.cards.get(&number) == typed.as_ref() {
                said.cards.remove(&number);
            }
        }
        let facts = Facts::from_state(&row, scan, keys.notebook(), &state, session, book, not_there, refused.as_ref());
        *known = Some(state);
        Ok(Taken::Done(Box::new(facts)))
    }

    /// The engine refused this one notebook. The next one can be all right.
    fn no_answer(&self) -> Trouble {
        if self.is_over() { Trouble::Over } else { Trouble::NoAnswer }
    }
}

/// A write that the disk refused is shown with what was seen. A file that somebody else wrote is
/// read again first.
fn or_shown(written: Result<(), StoreError>, refused: &mut Option<StoreError>) -> Result<(), Trouble> {
    match written.map_err(Trouble::from) {
        Err(Trouble::Store(why)) if why != StoreError::Changed => *refused = Some(why),
        written => written?,
    }
    Ok(())
}

fn lacks_a_card(state: &NotebookState) -> bool {
    state.cards == CardList::NotKnown(CardsNotKnown::LacksOne)
}

/// Whether what a whole search found is in the book, and it lacks nothing that the book has.
fn has_all_found(cards: &CardList, goes_on: &GoesOn) -> bool {
    tried_the_names(cards) && *goes_on != GoesOn::NoAnswer(NoAnswer::ScanIncomplete)
}

/// Whether the refresh got as far as the names of the cards, and what came of it is in the book.
fn tried_the_names(cards: &CardList) -> bool {
    match cards {
        CardList::Known | CardList::MadeAgain | CardList::NotKnown(CardsNotKnown::CannotName) => true,
        CardList::NotKnown(CardsNotKnown::NoAnswer(_) | CardsNotKnown::LacksOne | CardsNotKnown::Store(_)) => false,
    }
}

/// What the files of one notebook say.
struct FromDisk {
    book: HeldBook,
    scan: Option<NotebookScan>,
    slot: Option<Slot<NotebookScan>>,
}

impl FromDisk {
    /// An error only if the job is over.
    fn read(files: &Files, keys: &NotebookKeys, own: &OwnCards) -> Result<Self, Trouble> {
        let book = match files.open_book(keys, own).map_err(Trouble::from) {
            Ok(Opened::Good(book)) => HeldBook::Good(book),
            Ok(Opened::Restore(restoring)) => HeldBook::Restore(restoring),
            Ok(Opened::Newer) => HeldBook::No(Trouble::Newer),
            Err(Trouble::Over) => return Err(Trouble::Over),
            Err(why) => HeldBook::No(why),
        };
        let (scan, slot) = match files.read_scan(keys.notebook()).map_err(Trouble::from) {
            Ok(Read::Good(scan, slot)) => (Some(scan), Some(slot)),
            // It only saves time: without it the notebook is searched again.
            Ok(Read::NoneYet(slot) | Read::SetAside(slot)) => (None, Some(slot)),
            Ok(Read::Newer) => (None, None),
            Err(Trouble::Over) => return Err(Trouble::Over),
            Err(_) => (None, None),
        };
        Ok(FromDisk { book, scan, slot })
    }
}

/// Whether a transaction pays this notebook, or spends a coin that it has.
fn touches(scan: &NotebookScan, tx: &ParsedTx) -> bool {
    tx.outputs().iter().any(|output| scan.is_own(&output.script_pubkey)) || tx.inputs().iter().any(|input| scan.spends(&input.spends).is_some())
}

impl Vault {
    /// The notebooks whose last answer lacks a transaction of theirs that another one here has, or has given to a
    /// server: the server showed it only later, or not yet. What they have is not sure then.
    ///
    /// One that is out can lack something, and can have what another one lacks. So all count as lacking until it is
    /// back: [`Open::puts_back`] says it again then.
    fn lacking(&mut self) -> BTreeSet<u32> {
        self.owes_lacking = !self.out.is_empty();
        if self.owes_lacking {
            return self.held.keys().chain(&self.out).copied().collect();
        }
        let scans: Vec<_> = self.held.iter().filter_map(|(number, held)| Some((*number, held.scan.as_ref()?))).collect();
        let mut lacking = BTreeSet::new();
        for (number, held) in &self.held {
            let seen = held.scan.iter().flat_map(|scan| &scan.transactions).map(|(id, there)| (*id, &there.tx));
            let book = if let HeldBook::Good(book) = &held.book { Some(book) } else { None };
            let sent = book.into_iter().flat_map(|book| book.not_sure()).map(|entry| (entry.txid(), entry.transaction()));
            for (id, tx) in seen.chain(sent) {
                let lacks = scans.iter().filter(|(other, scan)| other != number && !scan.transactions.contains_key(&id) && touches(scan, tx));
                lacking.extend(lacks.map(|(other, _)| *other));
            }
        }
        lacking
    }

    /// Somebody else wrote the list: what it says now.
    fn read_list(&mut self, files: &Files) -> Result<(), Trouble> {
        match files.read_index()? {
            Read::Good(now, its) => (self.index, self.slot) = (now, Some(its)),
            Read::SetAside(its) => self.slot = Some(its),
            Read::Newer => return Err(Trouble::Newer),
            // Somebody deleted it: it is not made again from here.
            Read::NoneYet(_) => return Err(StoreError::Changed.into()),
        }
        Ok(())
    }
}

impl Held {
    /// The session starts anew with the book: it knows what it has written into the old one.
    fn read_again(&mut self, files: &Files) -> Result<(), Trouble> {
        let FromDisk { book, scan, slot } = FromDisk::read(files, &self.keys, &self.own)?;
        (self.book, self.scan, self.slot, self.session) = (book, scan, slot, Session::new(&self.keys));
        (self.not_there, self.state, self.ready, self.searched) = (NotThere::default(), None, None, false);
        if let HeldBook::Good(book) = &self.book {
            self.blocks.joins(book.highest_blocks());
        }
        Ok(())
    }

    /// [`Book::unseen_end`]
    fn unseen_end(&self) -> bool {
        matches!(&self.book, HeldBook::Good(book) if book.unseen_end())
    }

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

/// What came of [`answers`].
struct Heard {
    answers: Vec<(Txid, Answer)>,
    /// Own ones with [`Answer::NoAnswer`] for no other reason than that the server cannot say
    /// whether it has them.
    cannot_say: BTreeSet<Txid>,
}

/// What the server says of the transactions that the book asks about. `before`: the scan before
/// `scan`. [`Answer::NotKnown`] is only for an own one that the server shows not to have: "Give up"
/// rests on that.
fn answers<T: Transport>(
    net: &ChainClient<T>,
    server: &Server<'_>,
    book: &Book,
    scan: &NotebookScan,
    before: Option<&NotebookScan>,
    blocks: &mut Blocks,
) -> Result<Heard, Error> {
    let mut cannot_say = BTreeSet::new();
    let ids: Vec<Txid> = book.to_ask().into_iter().collect();
    if ids.is_empty() {
        return Ok(Heard { answers: Vec::new(), cannot_say });
    }
    let places = net.tx_places(&ids)?;
    for (id, place) in ids.iter().zip(&places) {
        if let TxPlace::InBlock(at) = place {
            blocks.saw(*id, at.height.into(), server.chosen);
        }
    }
    blocks.keeps_few();
    // Before it is asked who spent the coins: it can get the blocks meanwhile.
    let can_lack = places.contains(&TxPlace::NotKnown) && blocks.are_all_on(server);
    let chain = Chain { net, tip: net.tip_height()?, scan, before, can_lack };
    let mut answers = Vec::new();
    for (id, place) in ids.into_iter().zip(places) {
        let own = book.journal().iter().find(|entry| entry.txid() == id);
        let answer = match (place, own) {
            (TxPlace::InBlock(at), _) => match chain.confirmations(at.height.into()) {
                Some(confirmations) => Answer::InBlock { confirmations },
                None => Answer::NoAnswer,
            },
            (TxPlace::Waiting, _) => Answer::Waiting,
            (TxPlace::NotKnown, Some(entry)) => {
                answers.extend(chain.what_became_of(&id, &coins_of(entry.transaction()), &mut cannot_say));
                continue;
            }
            (TxPlace::NotKnown, None) => Answer::NoAnswer,
        };
        answers.push((id, answer));
    }
    Ok(Heard { answers, cannot_say })
}

fn coins_of(tx: &ParsedTx) -> Vec<Outpoint> {
    tx.inputs().iter().map(|input| input.spends).collect()
}

/// What the server shows of something that a scan did not find.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Proof {
    /// It does not have it.
    Lacks,
    /// It has it, or that was not asked.
    Not,
    /// It gave no place for it, and does not say that it lacks it.
    CannotSay,
}

/// Whether the server shows that it has none of what a search of the whole notebook did not find.
/// The search alone does not say so: a node whose own search was stopped finds nothing either, and
/// the owner would let go what is in the chain. A card without a known carrier cannot be asked for.
/// First [`Blocks::are_all_on`].
fn none_is_there<T: Transport>(
    net: &ChainClient<T>,
    missing: &Missing,
    book: &Book,
    before: Option<&NotebookScan>,
) -> Proof {
    let carriers: Option<Vec<&Txid>> = missing.cards().iter().map(|card| book.carrier(&card.card)).collect();
    let Some(carriers) = carriers else { return Proof::Not };
    let ids: BTreeSet<Txid> = missing.steps().iter().chain(carriers).copied().collect();
    let ids: Vec<Txid> = ids.into_iter().collect();
    let Ok(places) = net.tx_places(&ids) else { return Proof::Not };
    let gone = |id: &Txid| {
        // The scan before can be of a look that did not find it either.
        let coins = match book.final_spends(id) {
            [] => before.and_then(|scan| scan.transaction(id)).map(coins_of).unwrap_or_default(),
            coins => coins.to_vec(),
        };
        lacks(net, id, &spenders(net, &coins))
    };
    if ids.is_empty() || places.iter().any(|place| *place != TxPlace::NotKnown) {
        return Proof::Not;
    }
    let shown: Vec<Proof> = ids.iter().map(gone).collect();
    match () {
        () if shown.contains(&Proof::Not) => Proof::Not,
        () if shown.contains(&Proof::CannotSay) => Proof::CannotSay,
        () => Proof::Lacks,
    }
}

/// No answer is [`Spender::NotKnown`].
fn spenders<T: Transport>(net: &ChainClient<T>, coins: &[Outpoint]) -> Vec<Spender> {
    net.who_spent(coins).unwrap_or_else(|_| vec![Spender::NotKnown; coins.len()])
}

/// Whether the server shows that it does not have `id`, for which it gave no place: that alone can
/// mean that it cannot say, as with a node that has no index of all transactions. `spenders`: who
/// spent its coins. One of them that nobody spends, or that another one spends, shows it; and so
/// does an answer that is made only of a transaction that is not there. All of that is also what a
/// server says that is behind: first [`Blocks::are_all_on`].
fn lacks<T: Transport>(net: &ChainClient<T>, id: &Txid, spenders: &[Spender]) -> Proof {
    let is_it = |spender: &Spender| matches!(spender, Spender::Transaction { txid, .. } if txid == id);
    if spenders.iter().any(is_it) {
        return Proof::Not;
    }
    if spenders.iter().any(|spender| *spender != Spender::NotKnown) {
        return Proof::Lacks;
    }
    match net.tx_lookup_status(&id_text(id)) {
        TxLookupStatus::NotFound => Proof::Lacks,
        TxLookupStatus::Unknown => Proof::CannotSay,
        TxLookupStatus::Found(_) => Proof::Not,
    }
}

/// Where to look for what took the place of an own transaction that the server does not have. The
/// book checks the signature of all that is found.
struct Chain<'a, T: Transport> {
    net: &'a ChainClient<T>,
    tip: u64,
    scan: &'a NotebookScan,
    before: Option<&'a NotebookScan>,
    /// [`Blocks::are_all_on`]
    can_lack: bool,
}

/// A transaction in a block that spends a coin, and the one that made this coin.
struct Took {
    spender: Vec<u8>,
    coin_from: Vec<u8>,
    confirmations: u32,
}

impl<T: Transport> Chain<'_, T> {
    fn confirmations(&self, height: u64) -> Option<u32> {
        self.tip.checked_sub(height).and_then(|n| u32::try_from(n + 1).ok())
    }

    /// The own transaction `id`, which spends `coins`, and for which the server gave no place.
    fn what_became_of(&self, id: &Txid, coins: &[Outpoint], cannot_say: &mut BTreeSet<Txid>) -> Vec<(Txid, Answer)> {
        let spenders = spenders(self.net, coins);
        let there = if self.scan.transactions.contains_key(id) {
            // The histories list it, so the server has it. In which block is not taken from them: a
            // quick look does not ask for every history again, and one that was final would be settled.
            Answer::Waiting
        } else {
            match if self.can_lack { lacks(self.net, id, &spenders) } else { Proof::Not } {
                Proof::Lacks => Answer::NotKnown,
                Proof::Not => Answer::NoAnswer,
                Proof::CannotSay => {
                    cannot_say.insert(*id);
                    Answer::NoAnswer
                }
            }
        };
        let ended = self.what_ended(id, coins, &spenders);
        [Some(there), ended].into_iter().flatten().map(|answer| (*id, answer)).collect()
    }

    /// Another transaction took one of its coins, or a coin of the payment that it uses. That one is
    /// only in the scan before: when it is not seen any more this is asked once, and later the way
    /// out is to give the own one up.
    fn what_ended(&self, id: &Txid, coins: &[Outpoint], spenders: &[Spender]) -> Option<Answer> {
        let took = coins.iter().find_map(|coin| self.scanned(coin, id)).or_else(|| self.took(coins, spenders, id));
        if let Some(Took { spender, coin_from, confirmations }) = took {
            return Some(Answer::Never { spender, coin_from, confirmations });
        }
        let gone = coins.iter().map(|coin| split_outpoint(coin).0).filter(|id| self.scan.transaction(id).is_none());
        gone.filter_map(|id| Some((id, self.before?.transactions.get(&id)?))).find_map(|(id, maker)| {
            let its = coins_of(&maker.tx);
            let Took { spender, coin_from, confirmations } = self.took(&its, &self::spenders(self.net, &its), &id)?;
            Some(Answer::CoinNeverMade { made_by: maker.raw.clone(), spender, coin_from, confirmations })
        })
    }

    /// Core without an index says who spent a coin only here. `but`: not this one, whose coin it is
    /// asked about.
    fn scanned(&self, coin: &Outpoint, but: &Txid) -> Option<Took> {
        let coin_from = self.scan.transactions.get(&split_outpoint(coin).0)?.raw.clone();
        self.scan.transactions.iter().filter(|(id, _)| *id != but).find_map(|(_, t)| {
            let confirmations = self.confirmations(t.height?)?;
            let takes = t.tx.inputs().iter().any(|input| input.spends == *coin);
            takes.then(|| Took { spender: t.raw.clone(), coin_from: coin_from.clone(), confirmations })
        })
    }

    /// No answer is nothing found. `but`: as above.
    fn took(&self, coins: &[Outpoint], spenders: &[Spender], but: &Txid) -> Option<Took> {
        coins.iter().zip(spenders).find_map(|(coin, spender)| {
            let Spender::Transaction { txid, raw } = spender else { return None };
            let place = if txid == but { None } else { self.net.tx_places(&[*txid]).ok()?.pop() };
            let Some(TxPlace::InBlock(at)) = place else { return None };
            let coin_from = self.net.fetch_tx_hex(&id_text(&split_outpoint(coin).0)).ok()?;
            Some(Took {
                spender: raw.clone(),
                coin_from: hex::decode(coin_from).ok()?,
                confirmations: self.confirmations(at.height.into())?,
            })
        })
    }
}

/// A test stops the worker here: [`AfterBook`].
#[cfg(not(test))]
fn after_the_book() {}

// Last in the file: the check for network calls on the shell thread reads up to here.
#[cfg(test)]
impl Open {
    /// How many notebooks are in the vault. `None`: somebody holds it.
    pub fn kept(&self) -> Option<usize> {
        self.vault.try_lock().ok().map(|vault| vault.held.len())
    }

    /// While a test has the disk ([`hold_disk`]): a write waits for it now. That nobody can have the
    /// vault does not say so: every action has it for a moment before.
    pub fn waits_for_the_disk(&self) -> bool {
        self.alive.waits.load(Ordering::SeqCst) > 0
    }

    /// How many change addresses are taken for what was not sent.
    pub fn pending_change(&self, number: u32) -> usize {
        let count = |held: &mut Held| match &held.book {
            HeldBook::Good(book) => Ok(book.addresses().pending_change().count()),
            _ => Err(Trouble::NoAnswer),
        };
        self.with_held(number, count).unwrap_or(usize::MAX)
    }

    /// Whether this card counts as one of another own notebook than 0: now, and while a job has `out` out.
    pub fn is_of_another_than_0(&self, card: &Card, out: u32) -> (bool, bool) {
        let meanwhile = self.outside(out, |_| Ok(self.is_of_another(0, card)));
        (self.is_of_another(0, card), meanwhile.unwrap_or_else(|_| panic!("there is no such notebook")))
    }

    /// `meanwhile` runs while a job has notebook `number` out.
    pub fn while_out(&self, number: u32, meanwhile: impl FnOnce()) {
        let done = self.outside(number, |_| {
            meanwhile();
            Ok(())
        });
        assert!(done.is_ok());
    }

    /// What the setting of the sender proof will do.
    pub fn set_proof(&self, number: u32, on: bool) {
        let set = self.with_held(number, |held| {
            let (keys, book) = acts::good_book(held)?;
            Ok(book.set_proof(keys, on)?)
        });
        assert!(set.is_ok());
    }

    /// Signs a note with the coins of a notebook. The book has it as sent, and no server does.
    pub fn signs_a_note(&self, net: &ChainClient<AnyTransport>, number: u32) -> Vec<u8> {
        use app_core::notebook_send::{write, NewNote};
        let note = NewNote::Myself { text: "not sent", password: None };
        self.signs(net, number, |writer, book| write(writer, book, &note, app_core::notes_core::note_format::build::FeeRate::per_vb(3).unwrap()))
    }

    /// The same with a payment, which has a coin of its own if one is there.
    pub fn signs_a_payment(&self, net: &ChainClient<AnyTransport>, number: u32, to: &app_core::notebook_confirm::Paid) -> Vec<u8> {
        self.signs(net, number, |writer, book| app_core::notebook_pay::pay(writer, book, to, app_core::notes_core::note_format::build::FeeRate::per_vb(3).unwrap()))
    }

    /// What closing the notebook now is refused with. Nothing is signed for good.
    pub fn why_not_closed(&self, net: &ChainClient<AnyTransport>, number: u32) -> Option<app_core::notebook_send::Refusal> {
        let (rest, fee) = ([&[0, 20][..], &[9; 20]].concat(), app_core::notes_core::note_format::build::FeeRate::per_vb(3).unwrap());
        self.writes(net, number, |writer, book| app_core::notebook_pay::end(writer, book, &[], &rest, fee).err())
    }

    fn signs(
        &self,
        net: &ChainClient<AnyTransport>,
        number: u32,
        make: impl FnOnce(&app_core::notebook_send::Writer<'_, AnyTransport>, &mut Book) -> Result<app_core::notebook_send::Prepared, app_core::notebook_send::Refusal>,
    ) -> Vec<u8> {
        self.writes(net, number, |writer, book| {
            let Ok(prepared) = make(writer, book) else { panic!() };
            prepared.send(book, writer.keys).unwrap().into_bytes()
        })
    }

    fn writes<R>(
        &self,
        net: &ChainClient<AnyTransport>,
        number: u32,
        make: impl FnOnce(&app_core::notebook_send::Writer<'_, AnyTransport>, &mut Book) -> R,
    ) -> R {
        use app_core::notebook_send::Writer;
        let Ok(material) = self.material() else { panic!() };
        let Ok(mut vault) = self.vault() else { panic!() };
        let held = &mut **vault.held.get_mut(&number).unwrap();
        let Held { keys, own, session, book: HeldBook::Good(book), scan: Some(scan), .. } = held else { panic!() };
        let state = session.refresh(net, scan, Unlocked { keys, own, book, others: &|_| false }, &[], None).unwrap();
        let is_own = |script: &[u8]| scan.place_of(script).map(|place| (keys.notebook(), place));
        let writer = Writer { net, material: &material, keys, session, state: &state, scan, own: &is_own, contact: &|_| None };
        make(&writer, book)
    }
}

/// Stops a refresh that has written the book, before it writes the scan, until this is dropped.
/// Nothing of the disk is held meanwhile.
#[cfg(test)]
pub(super) struct AfterBook(Arc<AtomicBool>);

#[cfg(test)]
static AFTER_BOOK: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

#[cfg(test)]
fn after_the_book_stop() -> Option<Arc<AtomicBool>> {
    AFTER_BOOK.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

#[cfg(test)]
impl AfterBook {
    pub fn stops() -> Self {
        let there = Arc::new(AtomicBool::new(false));
        *AFTER_BOOK.lock().unwrap_or_else(PoisonError::into_inner) = Some(there.clone());
        AfterBook(there)
    }

    pub fn is_there(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
impl Drop for AfterBook {
    fn drop(&mut self) {
        *AFTER_BOOK.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

#[cfg(test)]
fn after_the_book() {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while let Some(there) = after_the_book_stop().filter(|_| std::time::Instant::now() < end) {
        there.store(true, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[cfg(test)]
pub(in crate::app) use send::{cleaned, is_meant, AfterSave};
#[cfg(test)]
pub(in crate::app) use people::{chain_now, put_earlier, BeforeJudgement};
#[cfg(test)]
pub(in crate::app) use note::WhileOpening;

/// Only a card list that is in the book, and a scan that lacks nothing of it, are all that was found.
#[test]
fn a_card_that_was_not_stored_is_not_all_that_was_found() {
    let ended = GoesOn::NewChain(app_core::notebook_state::WhyNew::Ended);
    for cards in [CardList::Known, CardList::MadeAgain, CardList::NotKnown(CardsNotKnown::CannotName)] {
        assert!(has_all_found(&cards, &ended));
        assert!(!has_all_found(&cards, &GoesOn::NoAnswer(NoAnswer::ScanIncomplete)));
    }
    for why in [CardsNotKnown::Store(StoreError::Busy), CardsNotKnown::LacksOne, CardsNotKnown::NoAnswer(NoAnswer::ScanIncomplete)] {
        assert!(!has_all_found(&CardList::NotKnown(why), &ended));
    }
}

#[cfg(test)]
mod blocks_tests {
    use super::*;

    const TRUE: Txid = [255; 32];

    fn id(n: u64) -> Txid {
        let mut id = [1; 32];
        id[..8].copy_from_slice(&n.to_le_bytes());
        id
    }

    /// A server whose chain ends there.
    fn at<R>(end: u64, chosen: bool, asks: impl FnOnce(&Server<'_>) -> R) -> R {
        static NET: std::sync::OnceLock<ChainClient<AnyTransport>> = std::sync::OnceLock::new();
        let net = NET.get_or_init(|| crate::app::pending::open_client("http://127.0.0.1:1", Network::Regtest, None).unwrap());
        asks(&Server {
            net, watch: &|_| Ok(()), searches: &|| false, height: &|| Some(end),
            searched_whole: &|_| Ok(true), no_index: &|| None, own_node: chosen, chosen,
        })
    }

    fn saves(blocks: &Blocks, saved: &SeenBlocks, tip: u64) -> SeenBlocks {
        let Ok(now) = blocks.to_save(saved, || Ok(tip)) else { panic!() };
        now
    }

    /// What a new unlock has of it.
    fn opens(saved: &SeenBlocks) -> Blocks {
        let mut blocks = Blocks::default();
        blocks.joins(saved);
        blocks
    }

    /// The owner looks with the end of a chain there: whether something can count as not there.
    fn shows_gone(blocks: &mut Blocks, end: u64) -> bool {
        at(end, true, |server| { blocks.drops_made_up(server); blocks.are_all_on(server) })
    }

    /// However often a server names other blocks, also for transactions that it made up.
    #[test]
    fn a_server_cannot_have_more_claims_kept_than_so_many() {
        let (mut blocks, mut saved) = (Blocks::default(), SeenBlocks::default());
        blocks.saw(TRUE, 1_000, false);
        for look in 0..3_000 {
            blocks.saw(id(look), 2_000 + look * 7, false);
            blocks.saw(id(look % 3), 900 - look % 700, false);
            blocks.keeps_few();
            saved = saves(&blocks, &saved, 1_000_000);
            assert!(blocks.claims().count() <= CLAIMS + 1 && blocks.0.len() <= CLAIMS + 1 && saved.claims.len() <= CLAIMS + 1);
        }
        assert_eq!(saved.claims.len(), CLAIMS + 1);
        for mut blocks in [opens(&saved), blocks] {
            assert_eq!(saves(&blocks, &saved, 0), saved, "nothing is lost with a lock");
            assert!(!shows_gone(&mut blocks, 999));
        }
    }

    /// The true claim is one of those that others stand for. It protects also after a server of the owner
    /// has named other blocks for all that the other server used, and at a chain that is far behind first.
    #[test]
    fn a_claim_that_others_stand_for_still_protects() {
        let above = |n: u64| 1_001 + n;
        for (what, first, invented) in [("close", None, 1_001), ("too high at first", Some(900), 2_950), ("no chain has it", None, 1_000_000_000)] {
            let mut blocks = Blocks::default();
            blocks.saw(id(9_999), 990, false);
            blocks.saw(TRUE, 1_000, false);
            (0..2 * CLAIMS as u64).for_each(|n| blocks.saw(id(n), invented - 1_001 + above(n), false));
            blocks.keeps_few();
            assert!(!blocks.0.contains_key(&TRUE), "{what}: it is not kept itself");
            // The server names no end of a chain above them.
            let mut blocks = opens(&saves(&blocks, &SeenBlocks::default(), 995));
            if let Some(end) = first {
                assert!(!shows_gone(&mut blocks, end), "{what}");
            }
            (0..2 * CLAIMS as u64).for_each(|n| blocks.saw(id(n), 500, true));
            for end in [980, 989, 990, 995, 999] {
                assert!(!shows_gone(&mut blocks, end), "{what}: {end}");
            }
            // It ends with a chain that has grown by so much, whatever was made up.
            assert!(shows_gone(&mut blocks, 999 + AHEAD), "{what}");
        }
    }

    /// Up to so many nothing changes: each one goes by itself.
    #[test]
    fn a_few_claims_are_kept_as_they_were_named() {
        let mut blocks = Blocks::default();
        (0..CLAIMS as u64).for_each(|n| blocks.saw(id(n), 1_000 + n, false));
        blocks.keeps_few();
        assert_eq!((blocks.claims().count(), blocks.0.contains_key(&OF_NOBODY)), (CLAIMS, false));
        (0..CLAIMS as u64).for_each(|n| blocks.saw(id(n), 1_000, true));
        assert!(blocks.claims().count() == 0 && shows_gone(&mut blocks, 1_000));
        blocks.saw(id(0), 999, false);
        assert_eq!(blocks.0[&id(0)].others.len(), 0, "a lower one says nothing, and is not kept");
    }

    /// Beside one that keeps every claim: where that one shows nothing as gone, neither does this one.
    #[test]
    fn the_bound_never_opens_a_way_out() {
        let mut state = 7u64;
        let mut any = |below: u64| {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (state >> 33) % below
        };
        let mut stood_for = 0;
        for round in 0..300 {
            let (mut all, mut few) = (Blocks::default(), Blocks::default());
            let (mut all_saved, mut few_saved) = (SeenBlocks::default(), SeenBlocks::default());
            for _ in 0..60 {
                let (what, near) = (any(12), any(6_000));
                match what {
                    0..=5 => {
                        for _ in 0..any(40) {
                            let (of, height) = (id(any(150)), near + any(300));
                            [&mut all, &mut few].into_iter().for_each(|blocks| blocks.saw(of, height, false));
                        }
                        few.keeps_few();
                    }
                    6 | 7 => {
                        for _ in 0..any(20) {
                            let (of, height) = (id(any(150)), any(2_000));
                            [&mut all, &mut few].into_iter().for_each(|blocks| blocks.saw(of, height, true));
                        }
                    }
                    8 => {
                        at(near, true, |server| [&mut all, &mut few].into_iter().for_each(|blocks| { blocks.drops_made_up(server); }));
                    }
                    9 | 10 => {
                        (all_saved, few_saved) = (saves(&all, &all_saved, near), saves(&few, &few_saved, near));
                        assert!(few_saved.claims.len() <= CLAIMS + 1);
                    }
                    _ => {
                        (all_saved, few_saved) = (saves(&all, &all_saved, near), saves(&few, &few_saved, near));
                        // By hand: `joins` would bound the first one too.
                        all = Blocks::default();
                        all_saved.chosen.iter().for_each(|block| all.saw(block.of, block.height, true));
                        all_saved.claims.iter().for_each(|block| all.saw(block.of, block.height, false));
                        few = opens(&few_saved);
                    }
                }
                stood_for += usize::from(few.0.contains_key(&OF_NOBODY));
                for (end, chosen) in [(near, true), (near + 50, false), (any(6_300), true), (any(6_300), false)] {
                    let gone = |blocks: &Blocks| at(end, chosen, |server| blocks.are_all_on(server));
                    assert!(gone(&all) || !gone(&few), "round {round}: {end} {chosen}");
                }
            }
        }
        assert!(stood_for > 1_000, "{stood_for}");
    }

    /// A book with several claims of nobody and few others, as no write of today makes it.
    #[test]
    fn several_claims_of_nobody_in_a_book_become_the_highest() {
        let block = |height, of| SeenBlock { height, of };
        let claims = || vec![block(1_000, TRUE), block(1_200, OF_NOBODY), block(1_500, OF_NOBODY), block(1_100, OF_NOBODY)];
        let mut blocks = Blocks::default();
        blocks.joins(&SeenBlocks { chosen: None, claims: claims() });
        assert_eq!(blocks.claims().collect::<BTreeSet<_>>(), [(1_000, TRUE), (1_500, OF_NOBODY)].into());
        // Also beside one that is known here, and with no other claim at all.
        blocks.joins(&SeenBlocks { chosen: None, claims: vec![block(1_400, OF_NOBODY), block(1_600, OF_NOBODY)] });
        assert_eq!(blocks.claims().collect::<BTreeSet<_>>(), [(1_000, TRUE), (1_600, OF_NOBODY)].into());
        let mut alone = Blocks::default();
        alone.joins(&SeenBlocks { chosen: None, claims: claims().split_off(1) });
        assert_eq!(alone.claims().collect::<Vec<_>>(), [(1_500, OF_NOBODY)]);
    }

    /// What somebody else wrote comes to what is known, and takes nothing of it away.
    #[test]
    fn a_book_that_was_read_again_only_adds() {
        let block = |height, of| SeenBlock { height, of };
        let mut blocks = Blocks::default();
        blocks.saw(TRUE, 103, true);
        blocks.saw(id(1), 104, false);
        blocks.joins(&SeenBlocks { chosen: Some(block(101, TRUE)), claims: vec![block(107, TRUE), block(105, id(1)), block(102, TRUE)] });
        assert_eq!(blocks.0[&TRUE].chosen, Some(103));
        assert_eq!(blocks.claims().collect::<BTreeSet<_>>(), [(104, id(1)), (105, id(1)), (107, TRUE)].into());
        blocks.joins(&SeenBlocks { chosen: Some(block(107, TRUE)), claims: Vec::new() });
        assert_eq!((blocks.0[&TRUE].chosen, blocks.0[&TRUE].others.len()), (Some(107), 0));
    }
}
