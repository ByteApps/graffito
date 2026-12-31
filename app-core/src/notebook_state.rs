//! What a notebook of the new note format shows, from a scan, its book and the unlocked keys
//! (docs/NOTE-FORMAT.md 7.6, 8.7, 8.10, 9): which chain goes on, its own cards, its notes, and
//! what can be said of who sent each.
//!
//! [`Session::refresh`] is asked after each scan. It asks the server for what a scan does not
//! have: the place of transactions that share a block, the steps of a contact's chain (9.3), and
//! the transaction before a first note of a contact. An answer that does not come makes a result
//! weaker, never wrong: [`NoAnswer`], [`NotSure`], [`Closed::NotYet`]. Within one refresh each
//! question is asked once, so all results rest on the same answers, and the same input gives the
//! same result.
//!
//! **What a server can do** is in 9.5. Whose a transaction is and what spends a coin counts only
//! with a signature: for the notebook's own chain [`NotebookScan`] checks it, for that of a
//! contact [`walk`](notes_core::note_format::walk).
//!
//! **In memory only.** A [`Session`] holds the opened texts and the pair keys (8.10). It is made
//! after the unlock and dropped at the lock; that wipes both. Nothing here writes them anywhere,
//! and no error and no `Debug` shows a text, an address or an id.
//!
//! **Limits on work.** Anybody can pay a mailbox and so bring notes that no key opens. Each of
//! them costs a try with all 256 cards. A session remembers what it tried:
//!
//! - a note that no card opens is not tried again, unless more of its recipients turn out to be
//!   addresses of the notebook;
//! - neither is a damaged one, and one with a password only when a password is typed for it;
//! - a note under a pair key is tried once with each key;
//! - one refresh makes about [`TRIES`] tries for received notes, the newest notes first. The rest
//!   are [`Closed::NotYet`], and [`NotebookState::unfinished`] says that the next refresh goes on;
//! - one refresh asks for at most [`PLACES`] places, own transactions first.
//!
//! What the CALLER does: it saves nothing of [`Session::text`], it drops the session when the
//! wallet is locked, and it runs a refresh on a worker, never on the main thread.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use notes_core::note_format::card::CardHash;
use notes_core::note_format::card_record::{
    in_order, own_card_records, CardRecord, OwnCardRecords, Present, Recorded, WrittenCards,
};
use notes_core::note_format::coins::{
    as_input_0, newest_coin, AsInput0, ChainState, Coin, Facts, OpenChain, Spend, STEPS_BACK,
};
use notes_core::note_format::contact::{tag_still_counts, taken_over, PlacedCard, Standing};
use notes_core::note_format::contact_note::{
    count_open_received_note, open_received_note, open_sent_note, OpenError, SealedNote, SentNote,
};
use notes_core::note_format::inner::Content;
use notes_core::note_format::own_cards::{AfterRestore, OwnCards};
use notes_core::note_format::pair_note::{
    open_received_pair_note, open_sent_pair_note, sender_again, ReceivedSetup, SealedPairNote, SentPairNote,
    SentSetup,
};
use notes_core::note_format::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use notes_core::note_format::read::Note;
use notes_core::note_format::record::Trailer;
use notes_core::note_format::self_note::{open_self_note, OpenError as SelfError, PrivateText};
use notes_core::note_format::sender::{KnownCard, PairSender, ReceivedNote, Sender as TagSender, ShownSender};
use notes_core::note_format::shape::{classify, passes_on_to, shape, Class, Shape};
use notes_core::note_format::signed::Signed;
use notes_core::note_format::walk::{
    forward, Block, ChainSource, Checked, Fetched, InBlock, Next, Saved, Spenders, Walk, WalkEnd,
};
use notes_core::note_format::BuildError;
use zeroize::Zeroizing;

use crate::chain::places::{txid_hex, Spender, TxPlace};
use crate::chain::{ChainClient, Transport};
use crate::notebook_account::{Notebook, CHANGE, GAP, RECEIVE};
use crate::notebook_cards::{Checks, NotTaken, OtherNotebooks, Over, Seen, Trust};
use crate::notebook_keys::NotebookKeys;
use crate::notebook_scan::{NotebookScan, ScannedTx, Whose};
use crate::notebook_store::{Book, Entry, GoneCard, Marks, Settled, StoreError, FINAL};
use crate::Error;

/// About how many tries of a card on a recipient output one refresh makes for received notes,
/// also for those that open or need a password. A note that no card opens takes 256 for each of
/// its outputs that pay the notebook.
pub const TRIES: usize = 32 * 256;
/// For how many transactions one refresh asks the place in their block.
pub const PLACES: usize = 200;

// --- what comes out ---

/// Why it is not known which chain goes on, or which own cards there are. NOTHING is written in
/// the notebook until a later refresh has an answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoAnswer {
    /// A transaction of the journal is not in the scan: scan again. If the server never has it,
    /// the way out is that of the journal, [`Book::give_up`].
    NotInScan,
    /// Two transactions spend one coin of the notebook, both in blocks or both waiting. It ends
    /// when one is in a block.
    TwoSpends,
    /// A transaction that may be an own one came without a right signature. The next scan asks
    /// for it again.
    NotSigned,
    /// Two transactions that decide are in one block, and the server did not say in which order.
    PlaceNotKnown,
    /// The scan does not have all it should, for example a card of the book, a step that was final
    /// once or what an own transaction spends: search the whole notebook again.
    ScanIncomplete,
}

impl core::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            NoAnswer::NotInScan => "a transaction that was sent is not found yet",
            NoAnswer::TwoSpends => "two transactions spend the same coin",
            NoAnswer::NotSigned => "the server gave a transaction without a right signature",
            NoAnswer::PlaceNotKnown => "the order of two transactions is not known",
            NoAnswer::ScanIncomplete => "the notebook has to be searched again",
        })
    }
}

impl std::error::Error for NoAnswer {}

/// Which chain goes on (9.7). "There is none" and "it is not known" are not the same: after the
/// first the next note starts a chain, after the second nothing may be written. This compiles:
///
/// ```
/// use app_core::notebook_state::{GoesOn, NoAnswer};
/// use notes_core::note_format::coins::OpenChain;
/// fn chain(found: &GoesOn) -> Result<OpenChain, NoAnswer> {
///     found.for_writing()
/// }
/// ```
///
/// and this does not, since only this module says which coin is the newest one:
///
/// ```compile_fail,E0423
/// use app_core::notebook_state::{GoesOn, NewestCoin};
/// fn picked(coin: [u8; 36]) -> GoesOn {
///     GoesOn::At(NewestCoin(coin))
/// }
/// ```
#[derive(Clone, Copy, PartialEq, Eq)]
#[must_use]
pub enum GoesOn {
    /// The next note spends this coin.
    At(NewestCoin),
    /// No own chain is open, for this reason: the next note starts one. Before that the owner is
    /// told of a chain that was broken or passed on (9.7).
    NewChain(WhyNew),
    NoAnswer(NoAnswer),
}

/// Why no own chain is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyNew {
    /// There was none before, and the book does not know of one either.
    First,
    /// An end record: the notebook was closed.
    Ended,
    /// Another wallet used the newest coin.
    Broken,
    /// The change went to somebody else.
    PassedOn,
}

/// The newest coin of the chain that goes on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct NewestCoin(Outpoint);

impl NewestCoin {
    pub fn outpoint(&self) -> &Outpoint {
        &self.0
    }
}

impl GoesOn {
    /// What the builder takes ([`note_input`](notes_core::note_format::coins::note_input)).
    pub fn for_writing(&self) -> Result<OpenChain, NoAnswer> {
        match self {
            GoesOn::At(coin) => Ok(OpenChain::At(coin.0)),
            GoesOn::NewChain(_) => Ok(OpenChain::None),
            GoesOn::NoAnswer(why) => Err(*why),
        }
    }
}

/// The state of a chain that the owner is told (9.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    Open,
    /// An end record.
    Ended,
    /// Another wallet used the newest coin. Contacts need the new card.
    Broken,
    /// The change went to somebody else, and with it the chain. The owner is told at once.
    PassedOn,
}

/// The own chain with the latest card record, open or not.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Latest {
    pub stands: Stands,
    /// The transaction that made it so; for an open one the last step.
    pub by: Txid,
    /// `by` is in no block. As long as that holds, the owner can still replace it.
    pub waits: bool,
}

/// What is known of the notebook's own cards after a refresh. The list itself is
/// [`Book::cards`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardList {
    /// The book has them all.
    Known,
    /// The list was made again from the chain, and the newest card is known. The owner is shown
    /// the restored ones ([`WrittenCard::Restored`](notes_core::note_format::card_record::WrittenCard)).
    MadeAgain,
    /// Nothing is sealed to contacts before the newest card is known.
    NotKnown(CardsNotKnown),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CardsNotKnown {
    NoAnswer(NoAnswer),
    /// The newest record is a hash that fits no card. The owner is asked for the name that the
    /// card had, for `typed` of [`Session::refresh`], or records a card again.
    CannotName,
    /// The scan lacks a card that the book has. The list was not changed: a server that hides a
    /// card must not take it out. Search the whole notebook again
    /// ([`search_notebook`](crate::notebook_scan::search_notebook)). If the card was in no final
    /// block and that does not find it either, it goes to [`NotebookState::gone_cards`]. If
    /// another transaction that waits is in its place, it ends when one of the two is in a block.
    LacksOne,
    /// The book was not written. [`StoreError::Waits`]: a card in the journal is not in the scan.
    Store(StoreError),
}

/// Where a transaction is, on the word of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In no block: a private note with a right tag is one that waits, too (9.6).
    Waiting,
    /// `None`: the server did not say how long the chain is.
    InBlock { height: u64, confirmations: Option<u32> },
    /// With [`FINAL`] confirmations or more.
    Final { height: u64 },
}

/// What a note is. No `Debug`: it has the text.
#[derive(Clone, PartialEq, Eq)]
pub enum What {
    Public { text: String, trailer: Option<Trailer> },
    /// The text is in [`Session::text`].
    Private { password: bool, closed: Option<Closed> },
    /// An own card, or its hash.
    Card,
    /// The end of the notebook.
    End,
    /// "A note this version cannot read."
    CannotRead,
}

/// Why a private note is not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Closed {
    /// The wallet is locked.
    Locked,
    /// [`Session::open_with_password`].
    PasswordNeeded,
    /// It is under a pair key, and the first note that brings the key was not found or not
    /// opened yet. It is tried again with every new key.
    NoPairKeyYet,
    /// A key fits, or it is an own one, and it cannot be read.
    Damaged,
    /// No card of this notebook opens it.
    NotForUs,
    /// Not tried in this refresh: see [`TRIES`].
    NotYet,
}

/// What the app can say of who sent a note, by the rows of 9.6. A number is that of a
/// [`Contact`]. Only [`Self::Contact`] says who it is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sender {
    /// The notebook itself.
    Myself,
    Contact { contact: u32, by: By },
    /// "Sent from [contact]'s notebook. The sender cannot be checked."
    NotebookOf(u32),
    /// "Says it is from … The sender cannot be checked."
    SaysItIsFrom(u32),
    Unknown,
    /// A private note that is not open: what it says of its sender is not known yet. The contact
    /// is the one on whose chain it is.
    NotOpen { notebook_of: Option<u32> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// The sender proof, for a note under a pair key together with the chain.
    Tag,
    /// The chain alone (1.3).
    Chain {
        /// Shown with a warning. A reply goes to the contact's card, never to the named one.
        names_another_card: bool,
    },
}

/// Why [`Sender`] says no more. The first that fits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSure {
    /// The note is in no block, or the first note, whose tag speaks for this one (8.10), is in
    /// none. The only reason that can come with a [`Sender::Contact`].
    Waiting,
    /// The chain of a contact is not checked to its end, or the server gave no answer.
    NotChecked,
    /// "Not proven. The server's answers do not fit together."
    ServerContradictsItself,
    /// The chain of the contact that the note names was broken: ask for the new card.
    ChainBroken,
    ChainEnded,
    /// The chain, or the card that the note names, fits more than one contact. Which of them it
    /// is cannot be told.
    SeveralContacts,
    /// It is on no chain of a contact.
    NotOnChain,
}

/// One note, for a list. No `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct NoteRow {
    pub txid: Txid,
    pub place: Place,
    pub what: What,
    pub sender: Sender,
    pub not_sure: Option<NotSure>,
    /// From the book; without any while the wallet is locked.
    pub marks: Marks,
}

/// How the chain of a contact's present card stands (9.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactChain {
    /// Checked to its last step.
    Checked,
    Waiting,
    NotChecked,
    /// The transaction of the card does not have it: the card is refused (7.7).
    NotRecorded,
    ServerContradictsItself,
    /// "New notes from this notebook cannot be checked. Ask for the new card."
    Broken,
    /// "This notebook was closed."
    Ended,
}

/// What a refresh found about a contact. No `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct ContactState {
    pub contact: u32,
    pub chain: ContactChain,
    /// The transaction of the card in use does not have it. `taken` can have the card that is there
    /// instead: then `chain` is of that one, and until it is saved the gone one is in use.
    pub in_use_is_gone: bool,
    /// Cards taken over without asking (7.6, 7.8) that [`Contact::cards`] does not have yet, in
    /// order. Only [`NotebookState::take_over`] adds them.
    pub taken: Vec<PlacedCard>,
    /// Why the card after these was not taken over: "the next card of this contact was not
    /// accepted". The card before it stays in use.
    pub not_taken: Option<NotTaken>,
}

/// All that a refresh gives. No `Debug`: it has public texts of the owner.
#[derive(Clone, PartialEq, Eq)]
pub struct NotebookState {
    pub goes_on: GoesOn,
    /// `None`: there is no own chain yet, or no answer.
    pub latest: Option<Latest>,
    pub cards: CardList,
    /// Own card records that the book does not have even now: "a card you did not make here"
    /// (7.6).
    pub not_made_here: Vec<CardRecord>,
    /// In the order of 9.7, the latest last. Where the server did not say how two notes of one
    /// block stand, one that spends from the other comes after it, and then the larger id.
    pub notes: Vec<NoteRow>,
    pub contacts: Vec<ContactState>,
    /// Own cards that were in no final block, and that the search of the whole notebook did not
    /// find any more ([`Book::gone_cards`]). The screen names them and says that each may still
    /// arrive, then [`Book::told_of_cards`].
    pub gone_cards: Vec<GoneCard>,
    /// Some received notes were not tried yet, or a key could not be collected: refresh again.
    pub unfinished: bool,
    /// The contacts it was made with.
    pub(crate) of: Seen,
}

// --- what goes in ---

/// A card that was accepted for a contact.
#[derive(Clone)]
pub struct HeldCard {
    pub card: PlacedCard,
    /// Accepted by the user: a first card, or a stranger's card (7.6). `false` for one that was
    /// taken over without asking. The first card of a contact counts as accepted by hand.
    pub by_hand: bool,
}

impl HeldCard {
    /// Out of a saved form. Where that does not say how the card was accepted, it was by hand:
    /// then its own code has to be compared ([`Contact::is_compared`]).
    pub fn from_saved(card: PlacedCard, by_hand: Option<bool>) -> Self {
        HeldCard { card, by_hand: by_hand.unwrap_or(true) }
    }
}

/// Somebody whose cards the user accepted. The cards and the trust are saved in one write: one is
/// wrong without the other.
#[derive(Clone)]
pub struct Contact {
    /// The caller's own number for the contact. Each one once.
    pub number: u32,
    /// Every card that was ever accepted for the contact, the oldest first (8.7).
    pub cards: Vec<HeldCard>,
    /// Whether the code was compared. A new contact starts with the default.
    pub trust: Trust,
}

/// What there is while the wallet is unlocked, all of one notebook.
pub struct Unlocked<'a> {
    pub keys: &'a NotebookKeys,
    pub own: &'a OwnCards,
    pub book: &'a mut Book,
    /// For the next card of a contact: it is not taken over if it has something of these.
    pub others: OtherNotebooks<'a>,
}

/// Why [`Session::open_with_password`] did not open a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasswordError {
    /// Wrong, or the note is damaged: that cannot be told apart.
    Wrong,
    OutOfMemory,
    /// The password is not what is missing.
    Closed(Closed),
    /// No such private note in this notebook.
    NoSuchNote,
}

impl core::fmt::Display for PasswordError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            PasswordError::Wrong => "wrong password",
            PasswordError::OutOfMemory => "not enough memory for the password",
            PasswordError::Closed(_) => "the password does not open this note",
            PasswordError::NoSuchNote => "there is no such private note",
        })
    }
}

impl std::error::Error for PasswordError {}

// --- the server, asked once for each thing ---

pub(crate) enum Raw {
    Bytes(Vec<u8>),
    NotThere,
    NoAnswer,
}

/// The answers of one refresh.
pub(crate) struct Answers<'n, T: Transport> {
    net: &'n ChainClient<T>,
    tip: Option<u32>,
    raws: BTreeMap<Txid, Raw>,
    /// `None`: no answer.
    spenders: BTreeMap<Outpoint, Option<Vec<Txid>>>,
    places: BTreeMap<Txid, TxPlace>,
    /// Nothing more is asked.
    quiet: bool,
}

impl<'n, T: Transport> Answers<'n, T> {
    pub(crate) fn new(net: &'n ChainClient<T>) -> Self {
        let tip = net.tip_height().ok().and_then(|tip| u32::try_from(tip).ok());
        let (raws, spenders, places) = Default::default();
        Answers { net, tip, raws, spenders, places, quiet: false }
    }

    pub(crate) fn raw(&mut self, id: &Txid) -> &Raw {
        if !self.raws.contains_key(id) {
            if self.quiet {
                return &Raw::NoAnswer;
            }
            let raw = match self.net.fetch_tx_hex(&txid_hex(id)) {
                Ok(text) => hex::decode(text).map_or(Raw::NoAnswer, Raw::Bytes),
                Err(Error::Http(why)) if why.trim_start().starts_with("404") => Raw::NotThere,
                Err(_) => Raw::NoAnswer,
            };
            self.raws.insert(*id, raw);
        }
        &self.raws[id]
    }

    /// The same transactions at once; those that the list does not give, one by one.
    fn fetch(&mut self, ids: &BTreeSet<Txid>) {
        let missing: Vec<_> = ids.iter().filter(|id| !self.raws.contains_key(*id)).copied().collect();
        let names: Vec<_> = missing.iter().map(txid_hex).collect();
        let names: Vec<_> = names.iter().map(String::as_str).collect();
        match self.net.fetch_tx_hex_many(&names) {
            Ok(texts) if texts.len() == missing.len() => {
                for (id, text) in missing.into_iter().zip(texts) {
                    self.raws.insert(id, hex::decode(text).map_or(Raw::NoAnswer, Raw::Bytes));
                }
            }
            _ => missing.iter().take(PLACES).for_each(|id| _ = self.raw(id)),
        }
    }

    fn transaction(&self, id: &Txid) -> Option<ParsedTx> {
        match self.raws.get(id) {
            Some(Raw::Bytes(raw)) => ParsedTx::parse(raw).ok().filter(|tx| tx.txid() == *id),
            _ => None,
        }
    }

    fn spenders(&mut self, coin: &Outpoint) -> Option<&[Txid]> {
        if !self.spenders.contains_key(coin) {
            if self.quiet {
                return None;
            }
            let named = match self.net.who_spent(&[*coin]).ok().and_then(|mut found| found.pop()) {
                Some(Spender::Transaction { txid, raw }) => {
                    self.raws.entry(txid).or_insert(Raw::Bytes(raw));
                    Some(vec![txid])
                }
                Some(Spender::Nobody) => Some(Vec::new()),
                Some(Spender::NotKnown) | None => None,
            };
            self.spenders.insert(*coin, named);
        }
        self.spenders[coin].as_deref()
    }

    fn ask_places(&mut self, ids: &[Txid]) {
        let missing: Vec<_> = ids.iter().filter(|id| !self.places.contains_key(*id)).copied().collect();
        if missing.is_empty() || self.quiet {
            return;
        }
        let found = self.net.tx_places(&missing).unwrap_or_default();
        let found = found.into_iter().chain(std::iter::repeat(TxPlace::NotKnown));
        self.places.extend(missing.into_iter().zip(found));
    }

    fn place(&mut self, id: &Txid) -> TxPlace {
        self.ask_places(&[*id]);
        self.places.get(id).copied().unwrap_or(TxPlace::NotKnown)
    }

    /// For the walk. Without the height of the chain it is not known how final a block is.
    fn block(&mut self, id: &Txid) -> InBlock {
        match (self.place(id), self.tip) {
            (TxPlace::Waiting, _) => InBlock::No,
            (TxPlace::InBlock(at), Some(tip)) => InBlock::Yes(Block {
                hash: at.hash,
                height: at.height,
                confirmations: NonZeroU32::MIN.saturating_add(tip.saturating_sub(at.height)),
            }),
            _ => InBlock::NoAnswer,
        }
    }

    /// One check of 9.3. `seen` gets every transaction that was looked at: no other one can be
    /// proven by this walk.
    pub(crate) fn walk(
        &mut self,
        source: ChainSource,
        held: &PlacedCard,
        to: &Txid,
        saved: Option<Saved>,
        seen: &mut BTreeSet<Txid>,
    ) -> Checked {
        let mut next = forward(source, held, to, saved);
        loop {
            next = match next {
                Next::Transaction(ask) => {
                    seen.insert(*ask.txid());
                    let answer = match self.raw(ask.txid()) {
                        Raw::Bytes(raw) => Fetched::Raw(raw),
                        Raw::NotThere => Fetched::NotThere,
                        Raw::NoAnswer => Fetched::NoAnswer,
                    };
                    ask.answer(answer)
                }
                Next::Spenders(ask) => {
                    let answer = self.spenders(ask.coin()).map_or(Spenders::NoAnswer, Spenders::Named);
                    ask.answer(answer)
                }
                Next::Block(ask) => {
                    let answer = self.block(ask.txid());
                    ask.answer(answer)
                }
                Next::Done(checked) => return checked,
            };
        }
    }
}

// --- the notebook's own transactions ---

/// A scan without the transactions that cannot get into a block any more, or that the app
/// replaced itself.
struct OwnTxs<'s> {
    scan: &'s NotebookScan,
    left_out: BTreeSet<Txid>,
    /// The places in their blocks, as far as they were asked and answered.
    indexes: BTreeMap<Txid, u32>,
}

/// An own chain, from its first step.
struct OwnChain {
    /// The latest last. With the end record, without a transaction that broke it.
    steps: Vec<Txid>,
    state: ChainState,
    /// See [`Latest::by`].
    by: Txid,
}

/// Where an own card of the book is, by the scan.
#[derive(Clone, Copy, PartialEq, Eq)]
enum OnChain {
    There,
    /// Another transaction took its place, in a block, or one before it did. If the card was final
    /// once, [`OwnTxs::lacks`] comes first.
    Replaced,
    /// Another transaction that waits is in its place.
    Contested,
    /// Nothing says why it is not there: a server hides it, the scan is not whole, or it was in
    /// no final block and is gone.
    Missing,
}

pub(crate) fn spends_the_same(a: &ParsedTx, b: &ParsedTx) -> bool {
    a.inputs().iter().any(|i| b.inputs().iter().any(|j| i.spends == j.spends))
}

fn no_answer(e: BuildError) -> NoAnswer {
    match e {
        BuildError::SeveralSpends => NoAnswer::TwoSpends,
        BuildError::NoAnswer => NoAnswer::NotSigned,
        _ => NoAnswer::ScanIncomplete,
    }
}

impl<'s> OwnTxs<'s> {
    fn new(scan: &'s NotebookScan, journal: &[Entry]) -> Self {
        let mut own = OwnTxs { scan, left_out: BTreeSet::new(), indexes: BTreeMap::new() };
        // Replaced by this app: a later entry spends the same coin.
        for (at, entry) in journal.iter().enumerate() {
            let later = |e: &Entry| spends_the_same(e.transaction(), entry.transaction());
            if own.waits(&entry.txid()) && journal[at + 1..].iter().any(later) {
                own.left_out.insert(entry.txid());
            }
        }
        // One of its coins is spent in a block by another one, or was never made.
        loop {
            let gone = |(id, t): &(&Txid, &ScannedTx)| {
                t.height.is_none() && !own.left_out.contains(*id) && t.tx.inputs().iter().any(|input| {
                    let spends = scan.spends(&input.spends).unwrap_or_default();
                    spends.iter().any(|s| s.confirmed && s.tx.tx().txid() != **id)
                        || own.left_out.contains(&split_outpoint(&input.spends).0)
                })
            };
            let more: Vec<_> = scan.transactions.iter().filter(gone).map(|(id, _)| *id).collect();
            if more.is_empty() {
                return own;
            }
            own.left_out.extend(more);
        }
    }

    fn waits(&self, id: &Txid) -> bool {
        self.scan.transactions.get(id).is_some_and(|t| t.height.is_none())
    }

    fn all(&self) -> impl Iterator<Item = (&'s Txid, &'s ScannedTx)> + '_ {
        self.scan.transactions.iter().filter(|(id, _)| !self.left_out.contains(*id))
    }

    fn own_steps(&self) -> impl Iterator<Item = (&'s Txid, &'s ScannedTx)> + '_ {
        self.all().filter(|(_, t)| t.whose == Whose::Own && t.class.is_step())
    }

    fn spends(&self, coin: &Outpoint) -> Option<Vec<Spend<'s>>> {
        let mut found = self.scan.spends(coin)?;
        found.retain(|s| !self.left_out.contains(&s.tx.tx().txid()));
        Some(found)
    }

    /// Why nothing can be said of the own chains and cards, if so.
    fn trouble(&self, journal: &[Entry]) -> Option<NoAnswer> {
        for (at, entry) in journal.iter().enumerate() {
            let tx = entry.transaction();
            // What replaced it is looked at in its place.
            let replaced = journal[at + 1..].iter().any(|e| spends_the_same(e.transaction(), tx));
            let ended = |input: &Outpoint| self.scan.spends(input).unwrap_or_default().iter().any(|s| s.confirmed);
            let there = self.scan.transactions.contains_key(&entry.txid());
            if !there && !replaced && !tx.inputs().iter().any(|input| ended(&input.spends)) {
                return Some(NoAnswer::NotInScan);
            }
            // Input 0 is an own coin (the book checks that), and the scan has every transaction
            // that paid the notebook. So this one goes on with something hidden, a chain maybe.
            let made_by = split_outpoint(&tx.inputs()[0].spends).0;
            if there && !replaced && self.scan.transaction(&made_by).is_none() {
                return Some(NoAnswer::ScanIncomplete);
            }
        }
        for (_, t) in self.all() {
            for input in t.tx.inputs() {
                let spends = self.spends(&input.spends).unwrap_or_default();
                let in_blocks = spends.iter().filter(|s| s.confirmed).count();
                if in_blocks > 1 || (in_blocks == 0 && spends.len() > 1) {
                    return Some(NoAnswer::TwoSpends);
                }
            }
            // It could start a chain, or have a card record, that would then be missing.
            let coin = &t.tx.inputs()[0].spends;
            let made_by = self.scan.transaction(&split_outpoint(coin).0);
            let output = made_by.and_then(|tx| tx.output_at(coin));
            let spends_ours = output.is_some_and(|o| self.scan.is_own(&o.script_pubkey));
            if t.class.is_step() && spends_ours && t.whose != Whose::Own {
                return Some(NoAnswer::NotSigned);
            }
        }
        None
    }

    fn with_facts<R>(&self, written: &WrittenCards, ask: impl FnOnce(&Facts<'_>) -> R) -> R {
        ask(&Facts {
            transaction: &|id| self.scan.transaction(id),
            is_own: &|script| self.scan.is_own(script),
            cards_written: written,
            checked: &[],
            not_allowed: &[],
        })
    }

    /// [`as_input_0`] for a coin of an own step. The scan has every transaction that pays the
    /// notebook, so it lacks the one before a step only if that step is somebody else's.
    fn input_0(&self, coin: &Outpoint, facts: &Facts<'_>, steps: usize) -> Result<AsInput0, NoAnswer> {
        match as_input_0(coin, facts, steps) {
            Err(BuildError::MissingTransaction(id)) => {
                let after = |t: &&ScannedTx| split_outpoint(&t.tx.inputs()[0].spends).0 == id;
                let mut after = self.scan.transactions.values().filter(after).peekable();
                let theirs = after.peek().is_some() && after.all(|t| t.whose != Whose::Own);
                if theirs { Ok(AsInput0::NotAllowed) } else { Err(NoAnswer::ScanIncomplete) }
            }
            found => found.map_err(no_answer),
        }
    }

    /// Whether the walk back of 4.2 ends well.
    fn ends_well(&self, coin: &Outpoint, facts: &Facts<'_>) -> Result<bool, NoAnswer> {
        let mut coin = *coin;
        loop {
            match self.input_0(&coin, facts, STEPS_BACK)? {
                AsInput0::AskNext(next) => coin = next,
                AsInput0::NotAllowed => return Ok(false),
                AsInput0::StartsAChain | AsInput0::Continues => return Ok(true),
            }
        }
    }

    /// The chain from its first own step to the end. `None` if it is not an own chain.
    fn follow(&self, first: &'s ScannedTx, facts: &Facts<'_>) -> Result<Option<OwnChain>, NoAnswer> {
        let changes = RefCell::new(Vec::new());
        let spends = |coin: &Outpoint| {
            changes.borrow_mut().push(*coin);
            self.spends(coin)
        };
        let state = newest_coin(&first.tx, &|script| self.scan.is_own(script), &spends);
        let changes = changes.into_inner();
        let mut steps: Vec<Txid> = changes.iter().map(|coin| split_outpoint(coin).0).collect();
        // What was found behind the last change: one in a block decides over those that wait.
        let last = changes.last().and_then(|coin| self.spends(coin)?.into_iter().max_by_key(|s| s.confirmed));
        let last = last.map_or(first.tx.txid(), |s| s.tx.tx().txid());
        let by = match state {
            Ok(ChainState::Open(coin)) => split_outpoint(&coin).0,
            _ => last,
        };
        if matches!(state, Ok(ChainState::Ended | ChainState::PassedOn)) {
            steps.push(last);
        }
        let end = steps.last().and_then(|id| self.scan.transaction(id)).ok_or(NoAnswer::ScanIncomplete)?;
        let coin = passes_on_to(end).unwrap_or(end.inputs()[0].spends);
        // No answer about a chain that is none of ours is no matter.
        if !self.ends_well(&coin, facts)? {
            return Ok(None);
        }
        Ok(Some(OwnChain { steps, state: state.map_err(no_answer)?, by }))
    }

    fn chains(&self, notebook: &Notebook, written: &WrittenCards) -> Result<Vec<OwnChain>, NoAnswer> {
        self.with_facts(written, |facts| {
            let mut chains = Vec::new();
            for (_, step) in self.own_steps() {
                // One step back tells a first own step from one that goes on with an own one.
                let before = self.input_0(&step.tx.inputs()[0].spends, facts, 1)?;
                if matches!(before, AsInput0::Continues | AsInput0::AskNext(_)) {
                    continue;
                }
                let Some(chain) = self.follow(step, facts)? else { continue };
                if chain.state == ChainState::PassedOn && self.not_asked(notebook, &chain.by)? {
                    return Err(NoAnswer::ScanIncomplete);
                }
                chains.push(chain);
            }
            Ok(chains)
        })
    }

    /// Whether the change of a step goes to an address of the notebook that no scan has asked:
    /// for the scan that is a stranger's.
    fn not_asked(&self, notebook: &Notebook, step: &Txid) -> Result<bool, NoAnswer> {
        let tx = self.scan.transaction(step).ok_or(NoAnswer::ScanIncomplete)?;
        let Shape::WithChange { change, .. } = shape(tx) else { return Ok(false) };
        let script = &tx.outputs()[change].script_pubkey;
        let mut last = 0;
        for output in self.scan.transactions.values().flat_map(|t| t.tx.outputs()) {
            last = last.max(self.scan.place_of(&output.script_pubkey).map_or(0, |place| place.index));
        }
        for chain in [RECEIVE, CHANGE] {
            for index in 0..=last.saturating_add(2 * GAP) {
                let address = notebook.address(chain, index).map_err(|_| NoAnswer::ScanIncomplete)?;
                if address.spk == *script {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Where these stand, to say which is the latest. `None` if two are in one block and it is
    /// not known in which order.
    fn standings(&self, ids: &BTreeSet<Txid>) -> Option<Vec<(Txid, Standing)>> {
        let mut blocks: BTreeMap<u64, Vec<Txid>> = BTreeMap::new();
        let mut found = Vec::new();
        for id in ids {
            match self.scan.transactions.get(id)?.height {
                Some(height) => blocks.entry(height).or_default().push(*id),
                None => found.push((*id, Standing::Waiting)),
            }
        }
        for (height, ids) in blocks {
            let indexes = self.indexes_of(&ids)?;
            let height = height.try_into().ok()?;
            found.extend(ids.iter().zip(indexes).map(|(id, index)| (*id, Standing::InBlock { height, index })));
        }
        Some(found)
    }

    /// Of transactions in one block. One alone needs none.
    fn indexes_of(&self, ids: &[Txid]) -> Option<Vec<u32>> {
        if let [_] = ids {
            return Some(vec![0]);
        }
        let indexes: Vec<u32> = ids.iter().map(|id| self.indexes.get(id).copied()).collect::<Option<_>>()?;
        let different: BTreeSet<_> = indexes.iter().collect();
        (different.len() == ids.len()).then_some(indexes)
    }

    fn all_waiting(&self) -> impl Iterator<Item = &'s ParsedTx> + '_ {
        self.all().filter(|(_, t)| t.height.is_none()).map(|(_, t)| &t.tx)
    }

    /// The chain with the latest card record. One without a record comes after every one that has
    /// one, and among those the latest last step decides (9.7).
    fn latest<'c>(&self, chains: &[&'c OwnChain]) -> Result<Option<&'c OwnChain>, NoAnswer> {
        let network = self.scan.network();
        let has_record = |id: &&Txid| self.scan.transaction(id).is_some_and(|tx| CardRecord::of(tx, network).is_some());
        let last_card = |chain: &&'c OwnChain| Some((*chain.steps.iter().rev().find(has_record)?, *chain));
        let mut by_last: BTreeMap<Txid, &OwnChain> = chains.iter().filter_map(last_card).collect();
        if by_last.is_empty() {
            by_last = chains.iter().filter_map(|chain| Some((*chain.steps.last()?, *chain))).collect();
        }
        if by_last.len() < 2 {
            return Ok(by_last.into_values().next());
        }
        let standings = self.standings(&by_last.keys().copied().collect()).ok_or(NoAnswer::PlaceNotKnown)?;
        let order = in_order(standings, self.all_waiting());
        Ok(order.last().and_then(|id| by_last.get(id).copied()))
    }

    /// The card records of all own steps (3.3).
    fn records(&self) -> Result<OwnCardRecords, NoAnswer> {
        let network = self.scan.network();
        let has_record = |(_, t): &(&Txid, &ScannedTx)| CardRecord::of(&t.tx, network).is_some();
        let carriers: BTreeSet<Txid> = self.own_steps().filter(has_record).map(|(id, _)| *id).collect();
        let standings = self.standings(&carriers).ok_or(NoAnswer::PlaceNotKnown)?;
        let mut signed = Vec::new();
        for (id, standing) in standings {
            let t = &self.scan.transactions[&id];
            let before = self.scan.transaction(&split_outpoint(&t.tx.inputs()[0].spends).0);
            let before = before.ok_or(NoAnswer::ScanIncomplete)?;
            signed.push((Signed::check(&id, &t.raw, 0, before).map_err(|_| NoAnswer::NotSigned)?, standing));
        }
        // Those that may stand between two of them.
        for (id, t) in self.all().filter(|(id, t)| t.height.is_none() && !carriers.contains(*id)) {
            let ours = t.tx.inputs().iter().find_map(|i| {
                let before = self.scan.transaction(&split_outpoint(&i.spends).0)?;
                Signed::check_spend(id, &t.raw, &i.spends, before).ok()
            });
            signed.extend(ours.map(|signed| (signed, Standing::Waiting)));
        }
        let written = WrittenCards::before_restore(network);
        let list = signed.iter().map(|(tx, standing)| (tx, *standing));
        self.with_facts(&written, |facts| own_card_records(list, facts)).map_err(no_answer)
    }

    /// Whether the scan has a card of the book. A card that was lost, or replaced in the journal,
    /// is not in the book any more.
    fn on_chain(&self, book: &Book, hash: &CardHash, origin: &Outpoint) -> OnChain {
        let Some(carrier) = book.carrier(hash) else { return OnChain::Missing };
        let spends = self.spends(origin).unwrap_or_default();
        let has_it = |s: &Spend<'_>| CardRecord::of(s.tx.tx(), self.scan.network()).is_some_and(|r| r.hash() == *hash);
        match () {
            () if spends.iter().any(has_it) => OnChain::There,
            // Its own answers settle it.
            () if book.journal().iter().any(|entry| entry.txid() == *carrier) => OnChain::There,
            () if spends.iter().any(|s| s.confirmed) || self.left_out.contains(carrier) => OnChain::Replaced,
            () if !spends.is_empty() => OnChain::Contested,
            () => OnChain::Missing,
        }
    }

    /// Whether the scan has nothing at all of a card that is [`OnChain::Missing`]: neither its
    /// transaction nor one that spends from it.
    fn no_trace(&self, carrier: &Txid) -> bool {
        let from_it = |t: &ScannedTx| t.tx.inputs().iter().any(|i| split_outpoint(&i.spends).0 == *carrier);
        !self.scan.transactions.contains_key(carrier) && !self.scan.transactions.values().any(from_it)
    }

    /// The latest own step in a final block, and all own card records in one. Nothing is final if
    /// the server does not say how long the chain is.
    fn settled(&self, tip: Option<u32>) -> Settled {
        let is_final = |t: &ScannedTx| matches!(place_of(t, tip), Place::Final { .. });
        let steps: Vec<_> = self.own_steps().filter(|(_, t)| is_final(t)).collect();
        let record = |(_, t): &(&Txid, &ScannedTx)| CardRecord::of(&t.tx, self.scan.network());
        Settled {
            cards: steps.iter().filter_map(record).map(|record| record.hash()).collect(),
            steps: self.list_order(steps.iter().map(|(id, _)| **id)).pop().into_iter().collect(),
        }
    }

    /// What was final once and is not an own step of the scan.
    fn lacking(&self, before: &Settled) -> Settled {
        let steps: BTreeSet<Txid> = self.own_steps().map(|(id, _)| *id).collect();
        let record = |(_, t): (&Txid, &ScannedTx)| CardRecord::of(&t.tx, self.scan.network());
        let cards: BTreeSet<CardHash> = self.own_steps().filter_map(record).map(|r| r.hash()).collect();
        Settled { steps: &before.steps - &steps, cards: &before.cards - &cards }
    }

    /// Whether it lacks a step, and a card.
    fn lacks(&self, before: &Settled) -> (bool, bool) {
        let lacking = self.lacking(before);
        (!lacking.steps.is_empty(), !lacking.cards.is_empty())
    }

    /// The order of [`NotebookState::notes`].
    fn list_order(&self, ids: impl IntoIterator<Item = Txid>) -> Vec<Txid> {
        // Those that wait come after every block.
        let mut groups: BTreeMap<(bool, Option<u64>), Vec<Txid>> = BTreeMap::new();
        for id in ids {
            let height = self.scan.transactions.get(&id).and_then(|t| t.height);
            groups.entry((height.is_none(), height)).or_default().push(id);
        }
        let mut order = Vec::new();
        for ((waits, height), ids) in groups {
            match self.indexes_of(&ids).filter(|_| !waits) {
                Some(indexes) => {
                    let mut group: Vec<_> = indexes.into_iter().zip(ids).collect();
                    group.sort_unstable();
                    order.extend(group.into_iter().map(|(_, id)| id));
                }
                // By the rule for those that wait: it needs no place.
                None => {
                    let group = self.all().filter(|(_, t)| t.height == height).map(|(_, t)| &t.tx);
                    order.extend(in_order(ids.into_iter().map(|id| (id, Standing::Waiting)), group));
                }
            }
        }
        order
    }

    /// For a tag that names a card replaced by hand (8.7, step 7). A place that is not known
    /// counts as the last of its block, so such a tag never counts because of it.
    fn strict_standing(&self, id: &Txid) -> Standing {
        match self.scan.transactions.get(id).and_then(|t| t.height) {
            Some(height) => Standing::InBlock {
                height: height.try_into().unwrap_or(u32::MAX),
                index: self.indexes.get(id).copied().unwrap_or(u32::MAX),
            },
            None => Standing::Waiting,
        }
    }

    /// The notes among them. Left out are payments, with the record or without, and what lands
    /// on the notebook as somebody else's change (4.4).
    fn notes(&self) -> impl Iterator<Item = (&'s Txid, &'s ScannedTx, &'s Note)> + '_ {
        self.all().filter_map(|(id, t)| match (&t.class, t.whose) {
            (_, Whose::Other) | (Class::Payment | Class::NotANote, _) => None,
            (Class::Step { note: Note::Payment, .. }, _) | (Class::End { note: Note::End }, Whose::Received) => None,
            (Class::Step { note, .. } | Class::End { note }, _) => Some((id, t, note)),
        })
    }
}

/// What a scan lacks of all that the book says was final once. An error while there is another
/// reason why nothing can be said: that one ends first.
pub(crate) fn lacking(scan: &NotebookScan, book: &Book) -> Result<Settled, NoAnswer> {
    lacking_beside(scan, book, book.journal())
}

/// The same as if the journal of the book were `journal`.
pub(crate) fn lacking_beside(scan: &NotebookScan, book: &Book, journal: &[Entry]) -> Result<Settled, NoAnswer> {
    let txs = OwnTxs::new(scan, journal);
    txs.trouble(journal).map_or_else(|| Ok(txs.lacking(book.settled())), Err)
}

/// The coins that a transaction made now can spend, by the rules of [`OwnTxs`]. `replaced`: as if
/// these waiting transactions had not been made. An error if the scan and the journal do not fit
/// together, as after a send that the scan does not have yet.
pub(crate) fn coins_to_spend(
    scan: &NotebookScan,
    book: &Book,
    replaced: &[Txid],
) -> Result<Vec<Coin>, NoAnswer> {
    coins_beside(scan, book.journal(), replaced)
}

/// The same with this journal.
pub(crate) fn coins_beside(
    scan: &NotebookScan,
    journal: &[Entry],
    replaced: &[Txid],
) -> Result<Vec<Coin>, NoAnswer> {
    let mut txs = OwnTxs::new(scan, journal);
    if let Some(why) = txs.trouble(journal) {
        return Err(why);
    }
    txs.left_out.extend(replaced);
    let is_there = |coin: &Coin| !txs.left_out.contains(&split_outpoint(&coin.outpoint).0);
    let is_unspent = |coin: &Coin| txs.spends(&coin.outpoint).is_some_and(|spends| spends.is_empty());
    let coins = scan.coins.iter().map(|found| found.coin);
    Ok(coins.filter(|coin| is_there(coin) && is_unspent(coin)).collect())
}

/// Which chain goes on with this journal, if the scan has all that was final once. `replaced`: as
/// in [`coins_to_spend`]; nothing in the scan may spend from these.
pub(crate) fn chain_beside(
    scan: &NotebookScan,
    notebook: &Notebook,
    book: &Book,
    journal: &[Entry],
    replaced: &[Txid],
) -> Result<GoesOn, NoAnswer> {
    let mut txs = OwnTxs::new(scan, journal);
    txs.left_out.extend(replaced);
    Ok(which_goes_on(&txs, notebook, book.cards())?.0)
}

/// The other coins, by the same rules: each is spent by a transaction that waits, and is free
/// again if that one never gets into a block. One that this app replaced spends nothing.
///
/// `with` are coins that the transaction made now spends. What waits behind them, back to a
/// block, is in a block when that transaction is, so the coins it spends are left out.
pub(crate) fn coins_being_spent(scan: &NotebookScan, book: &Book, with: &[Outpoint]) -> Vec<Coin> {
    let txs = OwnTxs::new(scan, book.journal());
    let mut before = BTreeSet::new();
    let mut to_look: Vec<Txid> = with.iter().map(|coin| split_outpoint(coin).0).collect();
    while let Some(id) = to_look.pop() {
        if let Some(t) = scan.transactions.get(&id).filter(|t| t.height.is_none() && !before.contains(&id)) {
            to_look.extend(t.tx.inputs().iter().map(|input| split_outpoint(&input.spends).0));
            before.insert(id);
        }
    }
    let is_there = |coin: &Coin| !txs.left_out.contains(&split_outpoint(&coin.outpoint).0);
    let is_going = |coin: &Coin| {
        let spends = txs.spends(&coin.outpoint).unwrap_or_default();
        !spends.is_empty() && !spends.iter().any(|s| before.contains(&s.tx.tx().txid()))
    };
    scan.coins.iter().map(|found| found.coin).filter(|coin| is_there(coin) && is_going(coin)).collect()
}

/// What the phrase says of the own card records on the chain, for
/// [`Restoring::finish`](crate::notebook_store::Restoring::finish). `typed` is the name that the
/// owner says a card had. What the scan has in final blocks comes with it, for the same call.
pub fn cards_after_restore<T: Transport>(
    net: &ChainClient<T>,
    scan: &NotebookScan,
    own: &OwnCards,
    typed: Option<&str>,
) -> Result<(AfterRestore, Settled), NoAnswer> {
    let mut txs = OwnTxs::new(scan, &[]);
    if let Some(why) = txs.trouble(&[]) {
        return Err(why);
    }
    let steps: Vec<Txid> = txs.own_steps().map(|(id, _)| *id).collect();
    let mut answers = Answers::new(net);
    txs.indexes = places_in_blocks(&mut answers, scan, &steps, &BTreeSet::new(), &BTreeMap::new());
    Ok((own.after_restore(&txs.records()?, typed), txs.settled(answers.tip)))
}

/// The places of those of `ids` that share a block, or whose block is in `heights`. Those in
/// `before` are not asked. A server that names another block than the scan says nothing.
fn places_in_blocks<T: Transport>(
    answers: &mut Answers<'_, T>,
    scan: &NotebookScan,
    ids: &[Txid],
    heights: &BTreeSet<u64>,
    before: &BTreeMap<Txid, (u64, u32)>,
) -> BTreeMap<Txid, u32> {
    let height = |id: &Txid| scan.transactions.get(id).and_then(|t| t.height);
    let mut in_block: BTreeMap<u64, usize> = BTreeMap::new();
    for height in ids.iter().filter_map(height) {
        *in_block.entry(height).or_default() += 1;
    }
    let mut found = BTreeMap::new();
    let mut ask = Vec::new();
    for id in ids {
        let Some(at) = height(id).filter(|h| in_block[h] > 1 || heights.contains(h)) else { continue };
        match before.get(id) {
            Some((height, index)) if *height == at => drop(found.insert(*id, *index)),
            _ => ask.push(*id),
        }
    }
    ask.truncate(PLACES);
    answers.ask_places(&ask);
    for id in ask {
        if let TxPlace::InBlock(place) = answers.place(&id) {
            if let Some(index) = place.position.filter(|_| height(&id) == Some(place.height.into())) {
                found.insert(id, index);
            }
        }
    }
    found
}

// --- the session ---

/// An open note. Every part wipes itself on drop.
enum Opened {
    Myself(PrivateText),
    Sent(Content),
    SentPair(PrivateText),
    Received(Box<ReceivedNote>),
    /// Under the key of the first note with this id.
    Pair(Zeroizing<String>, Txid),
}

impl Opened {
    fn text(&self) -> &str {
        match self {
            Opened::Myself(text) | Opened::SentPair(text) => text.as_str(),
            Opened::Sent(content) => content.text(),
            Opened::Received(note) => note.content().text(),
            Opened::Pair(text, _) => text.as_str(),
        }
    }
}

/// What became of a note that did not open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tried {
    /// No card fits, with so many recipients that are ours.
    NoCard { ours: usize },
    Damaged,
    PasswordNeeded,
    /// No pair key fits, of those that had arrived.
    NoPairKey { of: usize },
}

/// Why one try did not open a note.
enum Shut {
    Tried(Tried),
    WrongPassword,
    OutOfMemory,
    /// Not a private note of this notebook.
    NotOurs,
}

/// A step on the way to a contact's cards, kept for the next check.
#[derive(Default)]
struct Walked {
    saved: Option<Saved>,
    /// Every transaction that was looked at on the way.
    seen: BTreeSet<Txid>,
}

/// What one notebook has open while the wallet is unlocked, and what was tried. Made after the
/// unlock, dropped at the lock. Never saved.
///
/// The pair keys are in it, each in a box, so that a move copies a pointer and leaves no key
/// behind. They and the texts wipe themselves on drop. No `Debug`, no `Clone` and no
/// `Serialize`:
///
/// ```compile_fail,E0277
/// use app_core::notebook_state::Session;
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<Session>();
/// ```
///
/// ```compile_fail,E0277
/// use app_core::notebook_state::Session;
/// fn copied<T: Clone>() {}
/// copied::<Session>();
/// ```
///
/// ```compile_fail,E0277
/// use app_core::notebook_state::Session;
/// fn saved<T: serde::Serialize>() {}
/// saved::<Session>();
/// ```
pub struct Session {
    notebook: Notebook,
    source: Option<ChainSource>,
    opened: BTreeMap<Txid, Opened>,
    tried: BTreeMap<Txid, Tried>,
    /// In the order in which they arrived. Kept also when the transaction is gone (8.10).
    received_setups: Vec<(Txid, Box<ReceivedSetup>)>,
    sent_setups: Vec<(Txid, Box<SentSetup>)>,
    /// Opened notes that may bring a pair key, while it is not known whose they are.
    to_collect: BTreeSet<Txid>,
    /// By the hash of the card and its transaction.
    walks: BTreeMap<(CardHash, Txid), Walked>,
    /// Places in final blocks: height and index.
    places: BTreeMap<Txid, (u64, u32)>,
    /// How many own card records the last refresh found: where the tries of a card begin.
    own_records: usize,
    /// [`TRIES`]
    tries: usize,
    /// The names that own cards had while the book knew them.
    card_names: BTreeSet<String>,
    /// The records and names that the list of own cards was last made from.
    made_from: Option<(OwnCardRecords, BTreeSet<String>)>,
}

/// The walk from one card that was accepted by hand, or from one taken without asking that no
/// earlier walk brings: the chain has only its hash, its transaction is gone, or the walk is not
/// there yet.
struct Line<'c> {
    contact: u32,
    held: &'c PlacedCard,
    /// The earliest place of a card that was accepted by hand after it.
    instead: Option<Standing>,
    saved: Option<Saved>,
    seen: BTreeSet<Txid>,
    end: WalkEnd,
    /// To its end, not to a note.
    whole: Checked,
    /// [`taken_over`] on it.
    brings: Vec<PlacedCard>,
}

/// The tag of an open note.
enum TagOf {
    Whole(TagSender),
    Pair(PairSender),
}

impl TagOf {
    fn shown(&self, note: &Txid, held: &PlacedCard, walk: &Walk<'_>) -> Result<ShownSender, BuildError> {
        match self {
            TagOf::Whole(sender) => sender.shown(note, held, walk),
            TagOf::Pair(sender) => sender.shown(note, held, walk),
        }
    }
}

fn mixed_up() -> Error {
    Error::Store("the scan, the book and the keys are not of one notebook".into())
}

impl Session {
    pub fn new(keys: &NotebookKeys) -> Self {
        Session {
            notebook: keys.notebook().clone(),
            source: None,
            opened: BTreeMap::new(),
            tried: BTreeMap::new(),
            received_setups: Vec::new(),
            sent_setups: Vec::new(),
            to_collect: BTreeSet::new(),
            walks: BTreeMap::new(),
            places: BTreeMap::new(),
            own_records: 0,
            tries: TRIES,
            card_names: BTreeSet::new(),
            made_from: None,
        }
    }

    /// The text of a private note that is open. It is never written anywhere.
    pub fn text(&self, note: &Txid) -> Option<&str> {
        Some(self.opened.get(note)?.text())
    }

    /// The text of a private note out of the signed bytes that this notebook just made. Nothing of
    /// it is kept here. With a password this runs Argon2. And whether the own contact card is in it.
    pub(crate) fn text_of_own(
        &self,
        scan: &NotebookScan,
        keys: &NotebookKeys,
        raw: &[u8],
        password: Option<&str>,
    ) -> Option<(Zeroizing<String>, bool)> {
        let tx = ParsedTx::parse(raw).ok()?;
        let (id, class) = (tx.txid(), classify(&tx));
        let own = ScannedTx { raw: raw.to_vec(), tx, height: None, time: None, whose: Whose::Own, class };
        let opened = self.open(scan, keys, &id, &own, password, &mut 0).ok()?;
        let with_card = matches!(&opened, Opened::Sent(c) if c.card_transaction().is_some() || c.whole_card().is_some());
        Some((Zeroizing::new(opened.text().to_owned()), with_card))
    }

    /// What the notebook shows now. `typed` is a name that the owner says an own card had
    /// ([`CardsNotKnown::CannotName`]).
    ///
    /// The book is written for what is in final blocks ([`Book::settle`]) and for the list of own
    /// cards ([`Book::cards_from_chain`]): when it is not known which is the newest, when the scan
    /// has an own card that the book lacks, and when a search of the whole notebook
    /// ([`NotebookScan::is_whole`]) does not find one that was never final.
    ///
    /// If another chain goes on now than at the last refresh, or the book changed, a note that is
    /// prepared and not sent is late ([`Prepared::send`](crate::notebook_send::Prepared::send)).
    ///
    /// An error only if scan, book, keys and cards are not of one notebook.
    pub fn refresh<T: Transport>(
        &mut self,
        net: &ChainClient<T>,
        scan: &NotebookScan,
        Unlocked { keys, own, book, others }: Unlocked<'_>,
        contacts: &[Contact],
        typed: Option<&str>,
    ) -> Result<NotebookState, Error> {
        self.check(scan, keys)?;
        // Reading it back refuses the book of another notebook.
        crate::notebook_account::AddressBook::from_json(&book.addresses().to_json()?, &self.notebook)?;
        let first = own.card(0, "", false).map_err(|_| mixed_up())?;
        if first.card().mailbox_script() != self.notebook.mailbox(0)?.spk {
            return Err(mixed_up());
        }
        // Asked once: a server without a name is another one each time.
        let source = net.source();
        if self.source != Some(source) {
            (self.source, self.places) = (Some(source), BTreeMap::new());
        }

        let mut answers = Answers::new(net);
        let mut txs = OwnTxs::new(scan, book.journal());
        let replaced_by_hand = |c: &Contact| {
            let later: Vec<_> = c.cards.iter().skip(1).filter(|c| c.by_hand).map(|c| c.card.carrier).collect();
            later
        };
        let carriers: Vec<Txid> = contacts.iter().flat_map(replaced_by_hand).collect();
        answers.ask_places(&carriers);
        let heights = carriers.iter().filter_map(|id| match answers.place(id) {
            TxPlace::InBlock(at) => Some(at.height.into()),
            _ => None,
        });
        let heights: BTreeSet<u64> = heights.collect();
        let mut ids: Vec<Txid> = txs.own_steps().map(|(id, _)| *id).collect();
        let mut notes: Vec<_> = txs.notes().filter(|(_, t, _)| t.whose != Whose::Own).collect();
        notes.sort_by_key(|(id, t, _)| (std::cmp::Reverse(t.height), **id));
        ids.extend(notes.into_iter().map(|(id, ..)| *id));
        txs.indexes = places_in_blocks(&mut answers, scan, &ids, &heights, &self.places);
        self.keep_places(&txs, answers.tip);

        let trouble = txs.trouble(book.journal());
        if trouble.is_none() {
            let mut now = txs.settled(answers.tip);
            // The latest one takes the place only of steps that are final here, too.
            let is_final = |id: &Txid| matches!(txs.scan.transactions.get(id), Some(t)
                if matches!(place_of(t, answers.tip), Place::Final { .. }));
            if !book.settled().steps.iter().all(is_final) {
                now.steps.clear();
            }
            // Before the list changes. If it cannot be written, the next refresh does it.
            let _ = book.settle(keys, now);
        }
        let (cards, not_made_here) = self.own_cards(&txs, trouble, keys, own, book, typed);
        // Which transaction carries a card is in the book by now. A write that is refused is no harm: without
        // these coins there is less proof that something is gone, and the next refresh tries again.
        let _ = book.keep_final_spends(keys, scan);
        let (goes_on, latest) = match trouble.map_or_else(|| self.goes_on(&txs, book), Err) {
            Ok((goes_on, latest)) => (goes_on, latest),
            Err(why) => (GoesOn::NoAnswer(why), None),
        };
        book.now_goes_on(goes_on);

        self.forget_what_is_gone(scan);
        let not_yet = self.open_all(&txs, keys, &mut answers);
        let lines = self.walk_all(&mut answers, source, contacts);
        let checks = Checks::new(keys, own, scan, book.addresses(), contacts, others)?;
        let states = contact_states(&checks, &lines);
        let known = known_cards(contacts, &lines, &states);
        let listed: BTreeMap<Txid, (&ScannedTx, &Note)> = txs.notes().map(|(id, t, note)| (*id, (t, note))).collect();
        let mut rows = Vec::new();
        for id in txs.list_order(listed.keys().copied()) {
            let (t, note) = listed[&id];
            let what = self.what(&id, t, note, &not_yet);
            let (sender, not_sure) = match t.whose {
                Whose::Own => (Sender::Myself, None),
                _ => self.sender(&id, t, &what, keys, &txs, &lines, &known, &mut answers, source),
            };
            let place = place_of(t, answers.tip);
            rows.push(NoteRow { txid: id, place, what, sender, not_sure, marks: book.marks(&id) });
        }
        Ok(NotebookState {
            goes_on,
            latest,
            cards,
            not_made_here,
            notes: rows,
            contacts: states,
            gone_cards: book.gone_cards().cloned().collect(),
            unfinished: !not_yet.is_empty() || !self.to_collect.is_empty(),
            of: Seen::of(contacts),
        })
    }

    /// Opens one note with a password that was typed for it, and for no other one. This runs
    /// Argon2: on a worker. The next [`Self::refresh`] says who the note is from.
    pub fn open_with_password(
        &mut self,
        scan: &NotebookScan,
        keys: &NotebookKeys,
        note: &Txid,
        password: &str,
    ) -> Result<(), PasswordError> {
        self.check(scan, keys).map_err(|_| PasswordError::NoSuchNote)?;
        if self.opened.contains_key(note) {
            return Ok(());
        }
        let t = scan.transactions.get(note).ok_or(PasswordError::NoSuchNote)?;
        let tried = self.tried.get(note).is_some_and(|tried| *tried != Tried::PasswordNeeded);
        if tried && !self.worth_a_try(scan, note, t) {
            return Err(PasswordError::Closed(self.closed(note)));
        }
        match self.open(scan, keys, note, t, Some(password), &mut 0) {
            Ok(opened) => {
                self.keep(*note, opened);
                Ok(())
            }
            Err(Shut::WrongPassword) => Err(PasswordError::Wrong),
            Err(Shut::OutOfMemory) => Err(PasswordError::OutOfMemory),
            Err(Shut::NotOurs) => Err(PasswordError::NoSuchNote),
            Err(Shut::Tried(Tried::PasswordNeeded)) => Err(PasswordError::Closed(Closed::PasswordNeeded)),
            Err(Shut::Tried(tried)) => {
                self.tried.insert(*note, tried);
                Err(PasswordError::Closed(self.closed(note)))
            }
        }
    }

    /// The own first notes with a pair key, each with its transaction, in the order in which they
    /// were opened. That of a note that was replaced is among them.
    pub(crate) fn sent_setups(&self) -> impl Iterator<Item = (&Txid, &SentSetup)> {
        self.sent_setups.iter().map(|(id, setup)| (id, &**setup))
    }

    pub(crate) fn check(&self, scan: &NotebookScan, keys: &NotebookKeys) -> Result<(), Error> {
        let theirs = keys.notebook();
        let same = theirs.network() == self.notebook.network()
            && theirs.number() == self.notebook.number()
            && theirs.account_tag()? == self.notebook.account_tag()?;
        if !same || !scan.is_of(&self.notebook)? {
            return Err(mixed_up());
        }
        Ok(())
    }

    /// Final places are not asked again.
    fn keep_places(&mut self, txs: &OwnTxs<'_>, tip: Option<u32>) {
        for (id, index) in &txs.indexes {
            let t = &txs.scan.transactions[id];
            if let (Place::Final { height }, false) = (place_of(t, tip), self.places.contains_key(id)) {
                self.places.insert(*id, (height, *index));
            }
        }
    }

    /// A chain that the book knows of and the scan does not have is no reason to start one.
    fn goes_on(&self, txs: &OwnTxs<'_>, book: &Book) -> Result<(GoesOn, Option<Latest>), NoAnswer> {
        let mut cards = book.cards().cards().peekable();
        let has_card = cards.peek().is_some();
        let (lacks_step, lacks_card) = txs.lacks(book.settled());
        if lacks_step || lacks_card || cards.any(|c| txs.on_chain(book, &c.card().card().hash(c.origin()), c.origin()) == OnChain::Missing) {
            return Err(NoAnswer::ScanIncomplete);
        }
        match which_goes_on(txs, &self.notebook, book.cards())? {
            (GoesOn::NewChain(WhyNew::First), _) if has_card => Err(NoAnswer::ScanIncomplete),
            found => Ok(found),
        }
    }

    /// See [`Session::refresh`]. The records that the book does not have even then come with it.
    fn own_cards(
        &mut self,
        txs: &OwnTxs<'_>,
        trouble: Option<NoAnswer>,
        keys: &NotebookKeys,
        own: &OwnCards,
        book: &mut Book,
        typed: Option<&str>,
    ) -> (CardList, Vec<CardRecord>) {
        let not_known = |why| (CardList::NotKnown(why), Vec::new());
        let records = match trouble.map_or_else(|| txs.records(), Err) {
            Ok(records) => records,
            Err(why) => return not_known(CardsNotKnown::NoAnswer(why)),
        };
        self.own_records = records.len();
        self.card_names.extend(book.cards().cards().map(|c| c.card().card().name().to_owned()));
        self.card_names.extend(book.gone_names().map(str::to_owned));

        let mut names = self.card_names.clone();
        names.extend(typed.map(str::to_owned));
        let not_in_book = |book: &Book| {
            let missing = records.iter().filter(|record| !book.cards().wrote(record));
            missing.cloned().collect::<Vec<_>>()
        };
        // A whole card of another phrase is none of the notebook's (7.6).
        let may_be_ours = |record: &CardRecord| match record.recorded() {
            Recorded::Card(card) => own.recognise(card).is_some(),
            Recorded::Hash(_) => true,
        };
        let not_present = matches!(book.cards().present(), Present::NotKnown);
        let to_do = not_present || not_in_book(book).iter().any(may_be_ours);
        let is_new = self.made_from.as_ref().is_none_or(|(of, with)| *of != records || *with != names);
        let mut made = false;
        let (lacks_step, mut lacks_card) = txs.lacks(book.settled());
        let (mut replaced, mut gone) = (false, BTreeSet::new());
        for card in book.cards().cards() {
            let hash = card.card().card().hash(card.origin());
            let no_trace = || book.carrier(&hash).is_some_and(|carrier| txs.no_trace(carrier));
            match txs.on_chain(book, &hash, card.origin()) {
                OnChain::There => {}
                OnChain::Replaced => replaced = true,
                OnChain::Missing if txs.scan.is_whole() && !lacks_card && !lacks_step && no_trace() => {
                    gone.insert(hash);
                }
                OnChain::Missing | OnChain::Contested => lacks_card = true,
            }
        }
        if lacks_card {
            return (CardList::NotKnown(CardsNotKnown::LacksOne), not_in_book(book));
        }
        if lacks_step {
            return not_known(CardsNotKnown::NoAnswer(NoAnswer::ScanIncomplete));
        }
        if book.cards_to_find() || replaced || !gone.is_empty() || (to_do && is_new) {
            let found = own.after_restore_with(&records, names.iter().map(String::as_str));
            if let Err(e) = book.cards_from_chain(keys, &found, &gone) {
                return (CardList::NotKnown(CardsNotKnown::Store(e)), not_in_book(book));
            }
            self.made_from = Some((records.clone(), names));
            made = true;
        }
        let list = match book.cards().present() {
            Present::NotKnown => CardList::NotKnown(CardsNotKnown::CannotName),
            Present::Card(_) | Present::NoCard(_) if made => CardList::MadeAgain,
            Present::Card(_) | Present::NoCard(_) => CardList::Known,
        };
        (list, not_in_book(book))
    }

    fn forget_what_is_gone(&mut self, scan: &NotebookScan) {
        let there = |id: &Txid| scan.transactions.contains_key(id);
        self.opened.retain(|id, _| there(id));
        self.tried.retain(|id, _| there(id));
        self.to_collect.retain(there);
        self.places.retain(|id, _| there(id));
    }

    /// Opens what no password locks. The result are the received notes that were left for the
    /// next refresh.
    fn open_all<T: Transport>(
        &mut self,
        txs: &OwnTxs<'_>,
        keys: &NotebookKeys,
        answers: &mut Answers<'_, T>,
    ) -> BTreeSet<Txid> {
        let order = txs.list_order(txs.notes().map(|(id, ..)| *id));
        let is_pair = |t: &ScannedTx| matches!(t.class, Class::Step { note: Note::PairNote { .. }, .. });
        let (mut tries, mut not_yet) = (0, BTreeSet::new());
        for id in order.iter().rev() {
            let t = &txs.scan.transactions[id];
            if is_pair(t) || !self.worth_a_try(txs.scan, id, t) {
                continue;
            }
            if t.whose != Whose::Own && tries >= self.tries {
                not_yet.insert(*id);
                continue;
            }
            let of_this = self.open_once(txs.scan, keys, id, t);
            if t.whose != Whose::Own {
                tries += of_this.max(1);
            }
        }
        self.collect(txs, keys, answers);
        // After every key that could be had, so the order of the transactions does not matter.
        for id in &order {
            let t = &txs.scan.transactions[id];
            if is_pair(t) && self.worth_a_try(txs.scan, id, t) {
                self.open_once(txs.scan, keys, id, t);
            }
        }
        not_yet
    }

    /// Whether a note is private, not open, and something changed since the last try.
    fn worth_a_try(&self, scan: &NotebookScan, id: &Txid, t: &ScannedTx) -> bool {
        let Class::Step { note, .. } = &t.class else { return false };
        let is_private = matches!(note, Note::SelfNote { .. } | Note::ContactNote { .. } | Note::PairNote { .. });
        if !is_private || self.opened.contains_key(id) {
            return false;
        }
        match self.tried.get(id) {
            None => true,
            Some(Tried::NoCard { ours }) => ours_of(scan, &t.tx) != *ours,
            Some(Tried::NoPairKey { of }) => self.pair_keys(t) > *of,
            Some(Tried::Damaged | Tried::PasswordNeeded) => false,
        }
    }

    /// How many keys there are for a note under a pair key.
    fn pair_keys(&self, t: &ScannedTx) -> usize {
        if t.whose == Whose::Own { self.sent_setups.len() } else { self.received_setups.len() }
    }

    /// Gives how many tries of a card on an output it took.
    fn open_once(&mut self, scan: &NotebookScan, keys: &NotebookKeys, id: &Txid, t: &ScannedTx) -> usize {
        let mut tries = 0;
        match self.open(scan, keys, id, t, None, &mut tries) {
            Ok(opened) => self.keep(*id, opened),
            Err(Shut::Tried(tried)) => drop(self.tried.insert(*id, tried)),
            // Neither comes without a password.
            Err(Shut::WrongPassword | Shut::OutOfMemory) => {}
            Err(Shut::NotOurs) => drop(self.tried.insert(*id, Tried::Damaged)),
        }
        tries
    }

    fn keep(&mut self, id: Txid, opened: Opened) {
        self.tried.remove(&id);
        if let Opened::Received(_) = opened {
            self.to_collect.insert(id);
        }
        self.opened.insert(id, opened);
    }

    /// One try. Only an own transaction, which is signed by the notebook, is opened as an own
    /// note (8.7): so nobody else can make Argon2 run with one. `tries` goes up by one for each
    /// try of a card on a recipient output of a received note.
    fn open(
        &self,
        scan: &NotebookScan,
        keys: &NotebookKeys,
        id: &Txid,
        t: &ScannedTx,
        password: Option<&str>,
        tries: &mut usize,
    ) -> Result<Opened, Shut> {
        let Class::Step { note, .. } = &t.class else { return Err(Shut::NotOurs) };
        let (own, tx) = (t.whose == Whose::Own, &t.tx);
        let written = WrittenCards::before_restore(scan.network());
        let facts = Facts {
            transaction: &|id| scan.transaction(id),
            is_own: &|script| scan.is_own(script),
            cards_written: &written,
            checked: &[],
            not_allowed: &[],
        };
        let shut = |e: OpenError, no_key: Tried| match e {
            OpenError::CannotRead(_) => Shut::Tried(Tried::Damaged),
            OpenError::NoKeyFits => Shut::Tried(no_key),
            OpenError::PasswordNeeded => Shut::Tried(Tried::PasswordNeeded),
            OpenError::WrongPassword => Shut::WrongPassword,
            OpenError::OutOfMemory => Shut::OutOfMemory,
        };
        let damaged = Shut::Tried(Tried::Damaged);
        match note {
            Note::SelfNote { password: locked, record } if own => {
                let text = open_self_note(keys.self_notes(), &tx.inputs()[0].spends, record, password);
                text.map(Opened::Myself).map_err(|e| match e {
                    SelfError::CannotRead(_) => Shut::Tried(Tried::Damaged),
                    SelfError::PasswordNeeded => Shut::Tried(Tried::PasswordNeeded),
                    SelfError::CannotOpen if *locked => Shut::WrongPassword,
                    SelfError::CannotOpen => Shut::Tried(Tried::Damaged),
                    SelfError::OutOfMemory => Shut::OutOfMemory,
                })
            }
            Note::ContactNote { .. } if own => {
                let Ok(Some(sent)) = SentNote::of(tx, &facts) else { return Err(damaged) };
                let content = open_sent_note(&sent, keys.sent_notes(), password);
                content.map(Opened::Sent).map_err(|e| shut(e, Tried::Damaged))
            }
            Note::ContactNote { .. } if t.whose == Whose::Received => {
                let sealed = SealedNote::of(tx).ok_or(damaged)?;
                let is_ours = |script: &[u8]| is_receive(scan, script);
                let opened =
                    count_open_received_note(&sealed, keys.cards(), self.own_records, &is_ours, password, tries);
                let opened = opened.map(|note| Opened::Received(Box::new(note)));
                opened.map_err(|e| shut(e, Tried::NoCard { ours: ours_of(scan, tx) }))
            }
            Note::PairNote { .. } if own => {
                let Ok(Some(sent)) = SentPairNote::of(tx, &facts) else { return Err(damaged) };
                for (_, setup) in &self.sent_setups {
                    match open_sent_pair_note(&sent, std::slice::from_ref(&**setup), password) {
                        Err(OpenError::NoKeyFits) => {}
                        // The first one that fits is used, and no other is tried after it (8.10).
                        text => return text.map(Opened::SentPair).map_err(|e| shut(e, Tried::Damaged)),
                    }
                }
                Err(Shut::Tried(Tried::NoPairKey { of: self.sent_setups.len() }))
            }
            Note::PairNote { .. } if t.whose == Whose::Received => {
                let sealed = SealedPairNote::of(tx).ok_or(damaged)?;
                // Each key is tried once.
                let from = match self.tried.get(id) {
                    Some(Tried::NoPairKey { of }) => *of,
                    _ => 0,
                };
                for (first, setup) in self.received_setups.iter().skip(from) {
                    match open_received_pair_note(&sealed, std::slice::from_ref(&**setup), password) {
                        Err(OpenError::NoKeyFits) => {}
                        Err(e) => return Err(shut(e, Tried::Damaged)),
                        // The copy has its length from the start, so it leaves no other one behind.
                        Ok(note) => return Ok(Opened::Pair(Zeroizing::new(note.text().to_owned()), *first)),
                    }
                }
                Err(Shut::Tried(Tried::NoPairKey { of: self.received_setups.len() }))
            }
            _ => Err(Shut::NotOurs),
        }
    }

    /// The pair keys of the notes that were opened (8.10): from own ones for later own ones, from
    /// received ones for later received ones. Whose a received one is, the transaction before it
    /// says; the scan does not have that of a stranger, so it is asked for. Without it the note
    /// stays in the list for the next refresh.
    fn collect<T: Transport>(&mut self, txs: &OwnTxs<'_>, keys: &NotebookKeys, answers: &mut Answers<'_, T>) {
        let scan = txs.scan;
        let written = WrittenCards::before_restore(scan.network());
        for (id, t) in txs.own_steps() {
            let is_new = !self.sent_setups.iter().any(|(first, _)| first == id);
            if is_new && matches!(self.opened.get(id), Some(Opened::Sent(_))) {
                let setup = txs.with_facts(&written, |facts| SentSetup::open(&t.tx, keys.sent_notes(), facts));
                self.sent_setups.extend(setup.ok().flatten().map(|setup| (*id, Box::new(setup))));
            }
        }

        let before = |id: &Txid| split_outpoint(&scan.transactions[id].tx.inputs()[0].spends).0;
        let asked: BTreeSet<Txid> = self.to_collect.iter().map(before).collect();
        let asked: BTreeSet<Txid> = asked.into_iter().filter(|id| scan.transaction(id).is_none()).collect();
        if !asked.is_empty() {
            answers.fetch(&asked);
        }
        let asked: BTreeMap<Txid, ParsedTx> =
            asked.iter().filter_map(|id| Some((*id, answers.transaction(id)?))).collect();
        let facts = Facts {
            transaction: &|id| scan.transaction(id).or_else(|| asked.get(id)),
            is_own: &|script| scan.is_own(script),
            cards_written: &written,
            checked: &[],
            not_allowed: &[],
        };
        // The order of the scan, by id: the same whatever the order of the answers.
        for id in std::mem::take(&mut self.to_collect) {
            let (tx, Some(Opened::Received(note))) = (&scan.transactions[&id].tx, self.opened.get(&id)) else {
                continue;
            };
            if self.received_setups.iter().any(|(first, _)| *first == id) {
                continue;
            }
            // The first note is needed twice. The card that opened it is the first one tried.
            let number = note.opened_with_card().into();
            let is_ours = |script: &[u8]| is_receive(scan, script);
            let again = SealedNote::of(tx)
                .and_then(|sealed| open_received_note(&sealed, keys.cards(), number, &is_ours, None).ok());
            match again.map(|note| ReceivedSetup::of(tx, note, keys.cards(), &facts)) {
                Some(Ok(Some(setup))) => self.received_setups.push((id, Box::new(setup))),
                // It brings none, as every note with a password.
                Some(Ok(None)) | None => {}
                Some(Err(_)) => drop(self.to_collect.insert(id)),
            }
        }
    }

    /// The walks from the cards that were accepted by hand, and from each later one that no walk
    /// since then brings, in the order of the cards, each to the end of its chain. A walk makes at
    /// most [`STEPS`](notes_core::note_format::walk::STEPS) steps, and the next refresh goes on from
    /// there.
    fn walk_all<'c, T: Transport>(
        &mut self,
        answers: &mut Answers<'_, T>,
        source: ChainSource,
        contacts: &'c [Contact],
    ) -> Vec<Line<'c>> {
        let (mut lines, mut kept) = (Vec::new(), BTreeMap::new());
        for contact in contacts {
            // The first line since the last card by hand.
            let mut since = lines.len();
            for (at, HeldCard { card: held, by_hand }) in contact.cards.iter().enumerate() {
                if at == 0 || *by_hand {
                    since = lines.len();
                } else if lines[since..].iter().any(|line: &Line<'_>| line.brings.contains(held)) {
                    continue;
                }
                // The earliest: one that waits, or that came later, takes no limit away.
                let later = contact.cards[at + 1..].iter().filter(|later| later.by_hand);
                let instead = later.map(|later| match answers.place(&later.card.carrier) {
                    TxPlace::Waiting => Standing::Waiting,
                    TxPlace::InBlock(at) => {
                        Standing::InBlock { height: at.height, index: at.position.unwrap_or(0) }
                    }
                    // Not known: no note counts as one from before it.
                    TxPlace::NotKnown => Standing::InBlock { height: 0, index: 0 },
                });
                let instead = instead.min();
                let key = (held.card.hash(&held.origin), held.carrier);
                let before = self.walks.remove(&key).or_else(|| kept.remove(&key));
                let Walked { saved, mut seen } = before.unwrap_or_default();
                // No step can be the transaction before the card, so this goes to the end.
                let to = split_outpoint(&held.origin).0;
                answers.quiet = false;
                let walked = answers.walk(source, held, &to, saved, &mut seen);
                let (end, saved) = (walked.end(), walked.into_saved());
                // Once more, to have both. From here on every answer is one of those before; only
                // when nothing could be kept the walk starts at the card again.
                answers.quiet = saved.is_some();
                let whole = answers.walk(source, held, &to, saved.clone(), &mut seen);
                kept.insert(key, Walked { saved: saved.clone(), seen: seen.clone() });
                let brings = taken_over(held, &whole.walk()).unwrap_or_default();
                lines.push(Line { contact: contact.number, held, instead, saved, seen, end, whole, brings });
            }
        }
        answers.quiet = true;
        self.walks = kept;
        lines
    }

    /// The first note that brought the pair key of `opened_with`. One that was replaced by another
    /// version to the same card brought the same key, and may name another sender. Both keys are
    /// kept (8.10), but only the version that is still there speaks for the sender: the one in a
    /// block before one that waits, then the smaller id.
    fn setup_of(&self, opened_with: &Txid, txs: &OwnTxs<'_>) -> Option<(&Txid, &ReceivedSetup)> {
        let used = self.received_setups.iter().find(|(id, _)| id == opened_with)?;
        let versions = self.received_setups.iter().filter(|(_, setup)| setup.same_key(&used.1));
        let there = |id: &Txid| txs.scan.transactions.contains_key(id) && !txs.left_out.contains(id);
        let first = versions.min_by_key(|(id, _)| (!there(id), txs.waits(id), *id));
        first.map(|(id, setup)| (id, &**setup))
    }

    fn what(&self, id: &Txid, t: &ScannedTx, note: &Note, not_yet: &BTreeSet<Txid>) -> What {
        let private = |password: bool| {
            let closed = (!self.opened.contains_key(id))
                .then(|| if not_yet.contains(id) { Closed::NotYet } else { self.closed(id) });
            What::Private { password, closed }
        };
        what_of(t, note, self.notebook.network(), private)
    }

    fn closed(&self, id: &Txid) -> Closed {
        match self.tried.get(id) {
            None => Closed::NotYet,
            Some(Tried::NoCard { .. }) => Closed::NotForUs,
            Some(Tried::Damaged) => Closed::Damaged,
            Some(Tried::PasswordNeeded) => Closed::PasswordNeeded,
            Some(Tried::NoPairKey { .. }) => Closed::NoPairKeyYet,
        }
    }

    /// The tables of 9.6 for a received note.
    #[allow(clippy::too_many_arguments)]
    fn sender<T: Transport>(
        &self,
        id: &Txid,
        t: &ScannedTx,
        what: &What,
        keys: &NotebookKeys,
        txs: &OwnTxs<'_>,
        lines: &[Line<'_>],
        known: &[(u32, KnownCard)],
        answers: &mut Answers<'_, T>,
        source: ChainSource,
    ) -> (Sender, Option<NotSure>) {
        let standing = txs.strict_standing(id);
        let mut proven: Vec<(&Line<'_>, Checked)> = Vec::new();
        for line in lines.iter().filter(|line| line.seen.contains(id)) {
            let checked = answers.walk(source, line.held, id, line.saved.clone(), &mut BTreeSet::new());
            // A chain whose card the user replaced by hand proves only what stands before the
            // new card (8.10).
            let counts = line.instead.is_none_or(|instead| tag_still_counts(standing, instead));
            if checked.end().proves(id) && counts {
                proven.push((line, checked));
            }
        }
        // A chain that fits two contacts says of neither that the note is theirs, whatever their
        // order. The same for a card that two have.
        let on_chain_of = || one_of(proven.iter().map(|(line, _)| line.contact));
        let named = |card: &CardHash| one_of(known.iter().filter(|(_, k)| k.hash == *card).map(|(of, _)| *of));

        let cards: Vec<KnownCard> = known.iter().map(|(_, card)| *card).collect();
        let mut first_waits = false;
        let tag = match self.opened.get(id) {
            Some(Opened::Received(note)) => note.sender(keys.cards(), &cards, standing).ok().map(TagOf::Whole),
            Some(Opened::Pair(_, first)) => {
                let setup = self.setup_of(first, txs);
                let in_block = |id: &Txid| txs.scan.transactions.get(id).is_some_and(|t| t.height.is_some());
                first_waits = setup.is_some_and(|(id, _)| !in_block(id));
                setup.zip(SealedPairNote::of(&t.tx)).and_then(|((_, setup), note)| {
                    sender_again(&note, setup, keys.cards(), &cards, standing).ok().flatten().map(TagOf::Pair)
                })
            }
            _ => None,
        };
        // `Err`: it is not said to be from one of several.
        let sender = match (what, tag) {
            (What::Private { closed: None, .. }, Some(tag)) => {
                let shown = |line: &Line<'_>, checked: &Checked| {
                    // The tag first, then the answer that says less.
                    Some(match tag.shown(id, line.held, &checked.walk()).ok()? {
                        ShownSender::FromCard(card) => {
                            (0, named(&card)?.map(|contact| Sender::Contact { contact, by: By::Tag }))
                        }
                        ShownSender::OnChainNotChecked => (1, on_chain_of()?.map(Sender::NotebookOf)),
                        ShownSender::FromChain { names_another_card } => {
                            let by = By::Chain { names_another_card };
                            (2, on_chain_of()?.map(|contact| Sender::Contact { contact, by }))
                        }
                        ShownSender::SaysItIsFrom(card) => (3, named(&card)?.map(Sender::SaysItIsFrom)),
                        ShownSender::Unknown => (4, Ok(Sender::Unknown)),
                    })
                };
                let found = proven.iter().filter_map(|(line, checked)| shown(line, checked));
                let found = found.min_by_key(|(rank, _)| *rank);
                // Without a proof no walk has a say, so any of them does.
                let without_proof = || lines.first().and_then(|line| shown(line, &line.whole));
                found.or_else(without_proof).map_or(Ok(Sender::Unknown), |(_, sender)| sender)
            }
            (What::Private { .. }, _) => match on_chain_of() {
                None => Ok(Sender::NotOpen { notebook_of: None }),
                Some(of) => of.map(|contact| Sender::NotOpen { notebook_of: Some(contact) }),
            },
            (What::Public { .. }, _) => {
                let by = By::Chain { names_another_card: false };
                on_chain_of().map_or(Ok(Sender::Unknown), |of| of.map(|contact| Sender::Contact { contact, by }))
            }
            // It may be a private one, so the chain alone does not say who wrote it.
            _ => on_chain_of().map_or(Ok(Sender::Unknown), |of| of.map(Sender::NotebookOf)),
        };
        let several = sender.is_err();
        let sender = sender.unwrap_or(match what {
            What::Private { closed: Some(_), .. } => Sender::NotOpen { notebook_of: None },
            _ => Sender::Unknown,
        });
        let by_first = first_waits && matches!(sender, Sender::Contact { by: By::Tag, .. });
        let not_sure = match sender {
            _ if t.height.is_none() || by_first => Some(NotSure::Waiting),
            _ if several => Some(NotSure::SeveralContacts),
            Sender::Myself | Sender::Contact { .. } | Sender::NotebookOf(_) => None,
            Sender::NotOpen { notebook_of: Some(_) } => None,
            Sender::SaysItIsFrom(contact) => Some(not_sure(lines.iter().filter(|l| l.contact == contact), true)),
            _ => Some(not_sure(lines.iter(), false)),
        };
        (sender, not_sure)
    }
}

/// More than one contact.
struct Several;

/// `None`: no contact.
fn one_of(contacts: impl Iterator<Item = u32>) -> Option<Result<u32, Several>> {
    let all: BTreeSet<u32> = contacts.collect();
    let first = all.first().copied()?;
    Some(if all.len() == 1 { Ok(first) } else { Err(Several) })
}

/// `named`: the note names the contact of these lines, so what became of their chain matters.
fn not_sure<'l, 'c: 'l>(lines: impl Iterator<Item = &'l Line<'c>>, named: bool) -> NotSure {
    let ends: Vec<WalkEnd> = lines.map(|line| line.end).collect();
    let says = |end| ends.contains(&end);
    match () {
        () if says(WalkEnd::NotChecked) => NotSure::NotChecked,
        () if says(WalkEnd::SourceContradictsItself) => NotSure::ServerContradictsItself,
        () if named && says(WalkEnd::ChainBroken) => NotSure::ChainBroken,
        () if named && says(WalkEnd::ChainEnded) => NotSure::ChainEnded,
        () => NotSure::NotOnChain,
    }
}

/// Which chain goes on, and what the owner is told (9.7).
fn which_goes_on(
    txs: &OwnTxs<'_>,
    notebook: &Notebook,
    written: &WrittenCards,
) -> Result<(GoesOn, Option<Latest>), NoAnswer> {
    let chains = txs.chains(notebook, written)?;
    let all: Vec<&OwnChain> = chains.iter().collect();
    let open: Vec<&OwnChain> = chains.iter().filter(|c| matches!(c.state, ChainState::Open(_))).collect();
    let latest = txs.latest(&all)?.map(|chain| Latest {
        stands: match chain.state {
            ChainState::Open(_) => Stands::Open,
            ChainState::Ended => Stands::Ended,
            ChainState::Broken => Stands::Broken,
            ChainState::PassedOn => Stands::PassedOn,
        },
        by: chain.by,
        waits: txs.waits(&chain.by),
    });
    let goes_on = match (txs.latest(&open)?.map(|chain| chain.state), latest.map(|l| l.stands)) {
        (Some(ChainState::Open(coin)), _) => GoesOn::At(NewestCoin(coin)),
        (_, Some(Stands::Ended)) => GoesOn::NewChain(WhyNew::Ended),
        (_, Some(Stands::Broken)) => GoesOn::NewChain(WhyNew::Broken),
        (_, Some(Stands::PassedOn)) => GoesOn::NewChain(WhyNew::PassedOn),
        (_, None | Some(Stands::Open)) => GoesOn::NewChain(WhyNew::First),
    };
    Ok((goes_on, latest))
}

fn is_receive(scan: &NotebookScan, script: &[u8]) -> bool {
    scan.place_of(script).is_some_and(|place| place.chain as usize == RECEIVE)
}

/// How many recipient outputs pay a receive address of the notebook.
fn ours_of(scan: &NotebookScan, tx: &ParsedTx) -> usize {
    let Shape::WithChange { recipients, .. } = shape(tx) else { return 0 };
    recipients.iter().filter(|o| is_receive(scan, &o.script_pubkey)).count()
}

fn place_of(t: &ScannedTx, tip: Option<u32>) -> Place {
    let Some(height) = t.height else { return Place::Waiting };
    // A height above the end of the chain is a scan and a server that do not fit together.
    let after = tip.and_then(|tip| u64::from(tip).checked_sub(height));
    let confirmations = after.and_then(|after| u32::try_from(after + 1).ok());
    match confirmations {
        Some(n) if n >= FINAL => Place::Final { height },
        confirmations => Place::InBlock { height, confirmations },
    }
}

fn what_of(t: &ScannedTx, note: &Note, network: notes_core::Network, private: impl Fn(bool) -> What) -> What {
    match note {
        Note::Public { text, trailer } => What::Public { text: text.clone(), trailer: *trailer },
        Note::SelfNote { password, .. } | Note::ContactNote { password, .. } | Note::PairNote { password, .. } => {
            private(*password)
        }
        // One that fails its checks is a note that cannot be read (6.4, step 5).
        Note::UncheckedCard(_) if CardRecord::of(&t.tx, network).is_none() => What::CannotRead,
        Note::UncheckedCard(_) | Note::CardHash(_) => What::Card,
        Note::End => What::End,
        Note::CannotRead(_) | Note::NotANote | Note::Payment => What::CannotRead,
    }
}

/// Every card that a contact has or had, and those that a walk takes over now.
fn known_cards(contacts: &[Contact], all: &[Line<'_>], states: &[ContactState]) -> Vec<(u32, KnownCard)> {
    let mut known = Vec::new();
    for (contact, state) in contacts.iter().zip(states) {
        // The limit of a card taken by hand is that of the cards after it, too, up to the next one
        // taken by hand (8.7). The lines are in the order of the cards.
        let mut lines = all.iter().filter(|line| line.contact == contact.number);
        let mut taken_instead = None;
        for (at, held) in contact.cards.iter().enumerate() {
            if at == 0 || held.by_hand {
                // Without a line nothing would count.
                let never = Some(Standing::InBlock { height: 0, index: 0 });
                taken_instead = lines.find(|line| *line.held == held.card).map_or(never, |line| line.instead);
            }
            known.push((contact.number, KnownCard { taken_instead, ..KnownCard::in_use(&held.card) }));
        }
        known.extend(state.taken.iter().map(|card| (contact.number, KnownCard::in_use(card))));
    }
    known
}

/// One for each contact, in their order. No card is in it that does not pass the checks.
fn contact_states(checks: &Checks<'_>, lines: &[Line<'_>]) -> Vec<ContactState> {
    let mut states: Vec<_> = checks.contacts.iter().map(|contact| contact_state(contact, lines)).collect();
    let refused = checks.cut_all(states.iter_mut().map(|state| &mut state.taken).collect(), None);
    for (state, why) in states.iter_mut().zip(refused) {
        state.not_taken = why;
        // What came instead was refused, so the gone one stays in use. That a chain is over stays said.
        if state.in_use_is_gone && state.taken.is_empty() && Over::of(state.chain).is_none() {
            state.chain = ContactChain::NotRecorded;
        }
    }
    states
}

/// As the chain has it, before any check of the cards.
fn contact_state(contact: &Contact, lines: &[Line<'_>]) -> ContactState {
    let (contact_number, not_taken) = (contact.number, None);
    // Those since the last card by hand, the newest first.
    let mut lines = lines.iter().rev().filter(|line| line.contact == contact_number && line.instead.is_none());
    let new_of = |line: &Line<'_>| -> Vec<PlacedCard> {
        let is_new = |card: &&PlacedCard| !contact.cards.iter().any(|held| held.card == **card);
        line.brings.iter().filter(is_new).cloned().collect()
    };
    // The line of the card in use.
    let in_use = contact.cards.last().map(|held| &held.card);
    let has_it = |line: &&Line<'_>| in_use.is_some_and(|card| line.held == card || line.brings.contains(card));
    let Some(line) = lines.clone().find(has_it) else {
        let (chain, taken) = (ContactChain::NotChecked, Vec::new());
        return ContactState { contact: contact_number, chain, in_use_is_gone: false, taken, not_taken };
    };
    // The transaction of that card is gone. What came instead of it is behind an earlier card.
    let in_use_is_gone = line.end == WalkEnd::NotProven && line.saved.is_none();
    let instead = in_use_is_gone.then(|| lines.find(|line| !new_of(line).is_empty())).flatten();
    let line = instead.unwrap_or(line);
    let chain = match line.end {
        // The walk went as far as the chain does.
        WalkEnd::Proven(_) => ContactChain::Checked,
        WalkEnd::NotProven if line.saved.is_some() => ContactChain::Checked,
        WalkEnd::NotProven => ContactChain::NotRecorded,
        WalkEnd::WaitingForConfirmation => ContactChain::Waiting,
        WalkEnd::NotChecked => ContactChain::NotChecked,
        WalkEnd::SourceContradictsItself => ContactChain::ServerContradictsItself,
        WalkEnd::ChainBroken => ContactChain::Broken,
        WalkEnd::ChainEnded => ContactChain::Ended,
    };
    ContactState { contact: contact_number, chain, in_use_is_gone, taken: new_of(line), not_taken }
}

/// The list while the wallet is locked: from the saved scan, without a question to a server,
/// without marks, and with every private note closed. Nothing is said of who sent a note.
pub fn while_locked(scan: &NotebookScan) -> Vec<NoteRow> {
    let txs = OwnTxs::new(scan, &[]);
    let listed: BTreeMap<Txid, (&ScannedTx, &Note)> = txs.notes().map(|(id, t, note)| (*id, (t, note))).collect();
    let row = |id: Txid| {
        let (t, note) = listed[&id];
        let locked = |password| What::Private { password, closed: Some(Closed::Locked) };
        let what = what_of(t, note, scan.network(), locked);
        let (sender, not_sure) = match (t.whose, &what) {
            (Whose::Own, _) => (Sender::Myself, None),
            (_, What::Private { .. }) => (Sender::NotOpen { notebook_of: None }, Some(NotSure::NotChecked)),
            _ => (Sender::Unknown, Some(NotSure::NotChecked)),
        };
        NoteRow { txid: id, place: place_of(t, None), what, sender, not_sure, marks: Marks::default() }
    };
    txs.list_order(listed.keys().copied()).into_iter().map(row).collect()
}

#[cfg(test)]
#[path = "notebook_state_tests.rs"]
pub(crate) mod tests;
