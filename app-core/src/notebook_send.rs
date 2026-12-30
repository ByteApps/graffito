//! Writes one note of a notebook in the new note format (docs/NOTE-FORMAT.md 4, 5 and 8): a
//! public one, a private one to contacts, one to yourself, or the newest one again with a higher
//! fee. It chooses the coins, seals, signs, and reads the finished bytes again.
//!
//! The result is a [`Prepared`]: the [`Facts`] of the confirm screen, read from the bytes, and
//! what else the screen says. The bytes come out of [`Prepared::send`] alone, which writes the
//! journal entry first ([`Book::save_send`]). Nothing here is sent.
//!
//! **Nothing is sealed or signed** unless [`GoesOn`](crate::notebook_state::GoesOn) says which
//! step the note follows. Every reason is a [`Refusal`]. A private note is never made public
//! instead: a contact without a card is [`Refusal::NoContactCard`], and the person decides.
//!
//! What the CALLER does:
//!
//! 1. [`Session::refresh`] with a scan made now; [`write`] or [`speed_up`] with that session,
//!    state and scan, on a worker: the server is asked, and Argon2 can run.
//! 2. Show the facts as [`crate::notebook_confirm`] says, [`Prepared::input_waits`],
//!    [`Prepared::starts_chain`], and for a private note that it uses a pair key again (8.10).
//! 3. [`Prepared::send_agreed`] when the person confirms, with what they said yes to, or
//!    [`Prepared::send`] if nothing was asked; [`Prepared::discard`] when not. After an error
//!    of either nothing is sent. [`StoreError::Refused`] is shown, and never answered with a restore.
//!
//! [`crate::notebook_pay`] makes what carries no text with the same parts. [`send_again`], [`cost`] and
//! the text that is read out of the signed bytes are in `notebook_again.rs`.
//!
//! The random bytes of a sealing are drawn in `notes_core::note_format` and nowhere else.

use std::cell::Cell;
use std::collections::BTreeMap;

use notes_core::note_format::build::{dust_limit, Draft, FeeRate, Unsigned};
use notes_core::note_format::card::{Card, CardHash};
use notes_core::note_format::card_record::{CardRecord, Present, PresentCard, Recorded, WrittenCards};
use notes_core::note_format::coins::{
    as_input_0, note_input, replacement_input, AsInput0, Cards, Coin, Facts as ChainFacts, FirstInput, NoteInput,
    OpenChain, STEPS_BACK,
};
use notes_core::note_format::contact::Standing;
use notes_core::note_format::inner::{Introduce, SenderCard};
use notes_core::note_format::own_cards::OwnCard;
use notes_core::note_format::pair_note::{usable_pair_key, PlacedSetup, RENEW_AFTER};
use notes_core::note_format::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use notes_core::note_format::read::Note;
use notes_core::note_format::record::Trailer;
use notes_core::note_format::self_note::SealError;
use notes_core::note_format::shape::{classify, shape, Class, Shape};
use notes_core::note_format::BuildError;
use notes_core::pq::PwCost;
use notes_core::tx::TxOut;

use crate::chain::places::txid_hex;
use crate::chain::{ChainClient, Transport};
use crate::identity::KeyMaterial;
use crate::notebook_account::{AddressBook, CHANGE, RECEIVE};
use crate::notebook_confirm::{Facts, FindOwn, Lookups, Meant, MeantBehind, Paid, Problem};
use crate::notebook_keys::NotebookKeys;
use crate::notebook_pay::{After, Stays};
use crate::notebook_scan::{FullScan, NotebookScan};
use crate::notebook_state::{
    coins_to_spend, lacking, spends_the_same, CardList, CardsNotKnown, GoesOn, NoAnswer, NotebookState, Session,
    WhyNew,
};
use crate::notebook_store::{Agreed, Book, Change, Entry, Missing, Moment, SentAs, StoreError, ToSend};
use crate::notebook_tx::{sign, signed_vsize};

/// What a replacement pays for each 1,000 vB more than the old one. Nodes ask for no more than
/// this (BIP-125, rules 3 and 4).
const MORE_PER_KVB: u64 = 1_000;

// --- what goes in ---

/// What the note is written with, all of one notebook and one refresh.
pub struct Writer<'a, T: Transport> {
    pub net: &'a ChainClient<T>,
    pub material: &'a KeyMaterial,
    pub keys: &'a NotebookKeys,
    pub session: &'a Session,
    pub state: &'a NotebookState,
    pub scan: &'a NotebookScan,
    /// As [`Lookups::own`].
    pub own: &'a FindOwn<'a>,
    /// As [`Lookups::contact`].
    pub contact: &'a dyn Fn(&[u8]) -> Option<String>,
}

/// A note as the compose screen has it. No `Debug`: it has the text and the password. The first
/// of these compiles, the second does not:
///
/// ```
/// fn copied<T: Copy>() {}
/// copied::<app_core::notebook_send::NewNote>();
/// ```
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<app_core::notebook_send::NewNote>();
/// ```
#[derive(Clone, Copy)]
pub enum NewNote<'a> {
    /// Anyone can read it.
    Public { text: &'a str, to: &'a [Paid] },
    /// Only these contacts and the owner can read it.
    Private {
        text: &'a str,
        to: &'a [To<'a>],
        password: Option<(&'a str, PwCost)>,
        /// A recipient may not know the own card yet: the note brings it (8.5). It changes
        /// nothing for a notebook that never made a card.
        introduce: bool,
    },
    /// Only the owner can read it.
    Myself { text: &'a str, password: Option<(&'a str, PwCost)> },
}

/// A recipient of a private note.
#[derive(Clone, Copy)]
pub struct To<'a> {
    /// The contact's present card. `None`: there is none, and nothing is sealed.
    pub card: Option<&'a Card>,
    pub sats: u64,
}

// --- why not ---

/// Why no note was made. Nothing was given out, and what was reserved is free again. It holds
/// no text and no name; a number counts recipients from 0.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// It is not known which step the note follows.
    NoAnswer(NoAnswer),
    /// The state is not of this scan: refresh again.
    LookAgain,
    /// Keys, book, scan and session are not of one notebook.
    OtherNotebook,
    /// This contact has no card, so nothing can be sealed.
    NoContactCard(usize),
    /// It is not known which own card is the newest one, and a private note has to name it.
    OwnCard(CardsNotKnown),
    /// The own card is not on the chain that goes on, so no contact could check who sent the
    /// note: a card is recorded first (8.10).
    RecordCardFirst,
    /// Nodes do not relay less than `least` to this recipient.
    TooLittle { recipient: usize, least: u64 },
    /// No coin may be input 0. This one becomes free when it is paid to the notebook
    /// ([`pay_to_notebook`](crate::notebook_pay::pay_to_notebook)).
    PayToNotebookFirst(Coin),
    /// All coins are on mailboxes: these are emptied
    /// ([`empty_mailboxes`](crate::notebook_pay::empty_mailboxes)), and the next card is made.
    EmptyMailboxFirst,
    /// The coins cannot be used now: too small, not in a block, or of a later card.
    AddMoneyFirst,
    NoCoin,
    /// There is no next card, so no mailbox is emptied. Its coins leave when the notebook ends.
    NoMoreCards,
    /// An end needs a search of the whole notebook, made just now: a quick or a saved scan can lack
    /// coins, and nobody would name them.
    SearchFirst,
    /// More coins than one end takes. They are joined first
    /// ([`join_before_end`](crate::notebook_pay::join_before_end)), and the end comes after that.
    JoinFirst,
    /// The end waits until this coin, which the notebook paid to itself, is in a block. The way out
    /// of a long wait is a higher fee ([`speed_up`]). [`Book::give_up`] is none as long as the
    /// server has the transaction: it refuses what the server has had since the book was opened.
    /// If the server dropped it, it is given up after the book is opened again.
    WaitForABlock(Coin),
    /// Only the newest note can be replaced, only the last version of what was sent, and nothing
    /// that another transaction spends from.
    NotTheNewest,
    /// It is in a block.
    InABlock,
    /// The journal does not have it: another device sent it, or it was sent before a restore.
    NotFromHere,
    /// A replacement needs this rate, in sats for 1,000 vB.
    FeeTooLow { least: u64 },
    /// The server has more behind a coin than the scan of an honest one leaves to ask for. There is
    /// no answer about the coin.
    TooFarBack,
    /// From the note format.
    Build(BuildError),
    /// From the book. [`StoreError::Waits`] and [`StoreError::TellFirst`] come before anything is
    /// signed.
    Store(StoreError),
    /// The note could not be signed.
    NotSigned,
    /// The finished bytes are not what was meant: an error of the program.
    NotWhatWasMeant(Vec<Problem>),
}

impl core::fmt::Display for Refusal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Refusal::NoAnswer(why) => return why.fmt(f),
            Refusal::LookAgain => "the notebook has changed",
            Refusal::OtherNotebook => "the parts are not of one notebook",
            Refusal::NoContactCard(_) => "a contact has no contact card",
            Refusal::OwnCard(_) => "the newest own card is not known",
            Refusal::RecordCardFirst => "the own card has to be recorded again first",
            Refusal::TooLittle { .. } => "the amount is too small",
            Refusal::PayToNotebookFirst(_) => "a coin has to be paid to the notebook first",
            Refusal::EmptyMailboxFirst => "the mailbox has to be emptied first",
            Refusal::AddMoneyFirst => "the money cannot be used yet",
            Refusal::NoCoin => "the notebook has no money",
            Refusal::NoMoreCards => "there is no next card",
            Refusal::SearchFirst => "the whole notebook has to be searched first",
            Refusal::JoinFirst => "the coins have to be joined first",
            Refusal::WaitForABlock(_) => "some money is not in a block yet",
            Refusal::NotTheNewest => "only the newest note can be replaced",
            Refusal::InABlock => "the note is in a block",
            Refusal::NotFromHere => "the note was not sent from this device",
            Refusal::FeeTooLow { .. } => "the fee is too low to replace the note",
            Refusal::TooFarBack => "the server names too many transactions behind a coin",
            Refusal::Build(e) => return e.fmt(f),
            Refusal::Store(e) => return e.fmt(f),
            Refusal::NotSigned => "the note could not be signed",
            Refusal::NotWhatWasMeant(_) => "the finished transaction is not what was meant",
        })
    }
}

impl std::error::Error for Refusal {}

impl From<NoAnswer> for Refusal {
    fn from(why: NoAnswer) -> Self {
        Refusal::NoAnswer(why)
    }
}

impl From<BuildError> for Refusal {
    fn from(why: BuildError) -> Self {
        Refusal::Build(why)
    }
}

impl From<StoreError> for Refusal {
    fn from(why: StoreError) -> Self {
        Refusal::Store(why)
    }
}

// --- what comes out ---

/// A coin that is spent is in no block: input 0, or the coin that is paid to the notebook. If its
/// transaction is replaced, this one is gone too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputWaits {
    /// The notebook made it. It can still rest on a payment of somebody else further back.
    OnOwn,
    /// Somebody else paid it, and can replace that payment. The stronger warning.
    OnOthers,
}

/// A signed note, or another transaction of the notebook, that was not given out. It can be sent
/// once, or discarded; one that is only dropped keeps its change address until the book is opened
/// again.
///
/// This compiles:
///
/// ```
/// use app_core::notebook_keys::NotebookKeys;
/// use app_core::notebook_send::Prepared;
/// use app_core::notebook_store::{Book, StoreError};
/// fn bytes(note: Prepared, book: &mut Book, keys: &NotebookKeys) -> Result<Vec<u8>, StoreError> {
///     Ok(note.send(book, keys)?.into_bytes())
/// }
/// ```
///
/// and these do not: the bytes without the book, and one note sent twice.
///
/// ```compile_fail,E0624
/// use app_core::notebook_send::Prepared;
/// fn bytes(note: &Prepared) -> Option<&[u8]> {
///     note.facts().bytes_to_send()
/// }
/// ```
///
/// ```compile_fail,E0382
/// use app_core::{notebook_keys::NotebookKeys, notebook_send::Prepared, notebook_store::Book};
/// fn twice(note: Prepared, book: &mut Book, keys: &NotebookKeys) {
///     let _ = note.send(book, keys);
///     let _ = note.send(book, keys);
/// }
/// ```
#[derive(Debug)]
pub struct Prepared {
    pub(crate) facts: Facts,
    pub(crate) change: Change,
    /// The own card whose record the transaction has.
    pub(crate) card: Option<OwnCard>,
    pub(crate) input_waits: Option<InputWaits>,
    pub(crate) starts_chain: Option<WhyNew>,
    pub(crate) replaces: Option<Txid>,
    pub(crate) after: After,
    pub(crate) stays: Stays,
    /// All that the book said when it was written.
    pub(crate) of: Moment,
}

impl Prepared {
    /// What the bytes say. There is no problem among it.
    pub fn facts(&self) -> &Facts {
        &self.facts
    }

    /// The person is warned (4.2).
    pub fn input_waits(&self) -> Option<InputWaits> {
        self.input_waits
    }

    /// The note starts a chain, for this reason. A chain that was broken or passed on is told
    /// before the note is sent (9.7).
    pub fn starts_chain(&self) -> Option<WhyNew> {
        self.starts_chain
    }

    /// The one whose place it takes.
    pub fn replaces(&self) -> Option<&Txid> {
        self.replaces.as_ref()
    }

    /// What it does to the chain, and what the caller does next.
    pub fn after(&self) -> After {
        self.after
    }

    /// The coins that stay behind. Always empty for a note, a payment and a higher fee.
    pub fn stays(&self) -> &Stays {
        &self.stays
    }

    /// Writes the note down in the book, and only then gives the bytes. After an error there are
    /// none, nothing may be sent, and the note is made again.
    ///
    /// [`StoreError::Changed`] if the journal, what was final or lost, the own cards or the chain
    /// that goes on have changed since, or the book was opened again. That the transactions share
    /// no coin does not make it right: this one can rest on what another one replaced, or start a
    /// second chain. A refresh that sees nothing new changes nothing.
    ///
    /// [`StoreError::LostNotAgreed`] and [`StoreError::HighFeeNotAgreed`] if it needs a yes: that goes
    /// with [`Self::send_agreed`].
    pub fn send(self, book: &mut Book, keys: &NotebookKeys) -> Result<ToSend, StoreError> {
        self.send_agreed(book, keys, &Agreed::default())
    }

    /// [`Self::send`] with what the person said yes to: paying beside something that was lost and may
    /// still arrive, or a high fee ([`Book::save_send_agreed`]).
    pub fn send_agreed(self, book: &mut Book, keys: &NotebookKeys, agreed: &Agreed<'_>) -> Result<ToSend, StoreError> {
        let sent = if self.of == book.moment() {
            book.save_send_agreed(keys, &self.facts, self.change, self.card.as_ref(), agreed)
        } else {
            Err(StoreError::Changed)
        };
        if sent.is_err() {
            // If this fails too, the next opening of the book frees the address.
            let _ = self.discard(book, keys);
        }
        sent
    }

    /// The person did not confirm: the change address is free again.
    pub fn discard(self, book: &mut Book, keys: &NotebookKeys) -> Result<(), StoreError> {
        match self.change {
            Change::Reserved(reserved) => book.release(keys, reserved),
            Change::AsBefore(_) | Change::None => Ok(()),
        }
    }
}

// --- writing ---

/// Writes a new note. It follows the step that the state says, or starts a chain if the state
/// says that none is open. The change address is reserved in the book.
pub fn write<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    note: &NewNote<'_>,
    fee_rate: FeeRate,
) -> Result<Prepared, Refusal> {
    let of = book.moment();
    let Drafted { draft, recipients, chain, starts_chain, coins, cards, known, first, tip } =
        drafted(from, book, note, fee_rate, false)?;
    let meant = match *note {
        NewNote::Public { text, .. } => Meant::Public { text, to: &recipients, behind: None },
        NewNote::Private { password, .. } => Meant::ToContacts { to: &recipients, password: password.is_some() },
        NewNote::Myself { password, .. } => Meant::Myself { password: password.is_some() },
    };

    let finishing = Finishing { from, chain, coins: &coins, cards, tip, fee_rate };
    let (facts, change) =
        from.reserving(book, |book, index| finishing.finish(book, &known.fetched, &draft, &meant, index))?;
    let (input_waits, after, stays) = (waits(&first), After::ChainGoesOn, Stays::default());
    Ok(Prepared { facts, change, card: None, input_waits, starts_chain, replaces: None, after, stays, of })
}

/// A note that is sealed, and nothing of it signed or reserved.
struct Drafted<'a, T: Transport> {
    draft: Draft,
    recipients: Vec<Paid>,
    chain: OpenChain,
    starts_chain: Option<WhyNew>,
    coins: Vec<Coin>,
    cards: Cards,
    known: Known<'a, T>,
    first: FirstInput,
    tip: Option<u32>,
}

/// `only_the_size`: as if there were no password, so that Argon2 does not run. That is nothing to
/// send: [`cost`] throws it away.
fn drafted<'w, 'n, T: Transport>(
    from: &Writer<'w, T>,
    book: &Book,
    note: &NewNote<'n>,
    fee_rate: FeeRate,
    only_the_size: bool,
) -> Result<Drafted<'w, T>, Refusal> {
    let (chain, starts_chain, coins) = from.starts(book)?;
    let recipients = note.recipients()?;
    let cards = next_card(book);
    let mut known = Known::new(from, book);
    let first = known.ask(|facts| note_input(chain, &coins, cards, fee_rate, facts))?;
    let first = match first {
        NoteInput::Use(first) => first,
        NoteInput::PayToNotebookFirst(coin) => return Err(Refusal::PayToNotebookFirst(coin)),
        NoteInput::EmptyMailboxFirst => return Err(Refusal::EmptyMailboxFirst),
        NoteInput::AddMoneyFirst => return Err(Refusal::AddMoneyFirst),
        NoteInput::NoCoin => return Err(Refusal::NoCoin),
    };
    let tip = from.tip();
    let draft = match *note {
        NewNote::Public { text, .. } => {
            let to = recipients.iter().map(|to| TxOut { value: to.sats, script_pubkey: to.script.clone() });
            Draft::public(first, to.collect(), text, None)?
        }
        NewNote::Private { text, to, password, introduce } => {
            let with_card = |(at, to): (usize, &To<'n>)| Ok((to.card.ok_or(Refusal::NoContactCard(at))?, to.sats));
            let to: Vec<(&Card, u64)> = to.iter().enumerate().map(with_card).collect::<Result<_, Refusal>>()?;
            let sealed = Sealing { from, book, chain, first, tip, text, password, introduce, only_the_size };
            sealed.draft(&known, &to)?
        }
        NewNote::Myself { text, password } => {
            Draft::self_note(first, from.keys.self_notes(), text, password.filter(|_| !only_the_size))?
        }
    };
    Ok(Drafted { draft, recipients, chain, starts_chain, coins, cards, known, first, tip })
}

/// The newest note again with a higher fee: the same bytes of the text, the same recipients, the
/// same input 0 and all other coins of it, the same change address (8.11). So only one of the two
/// can be in a block, and the chain stays one. `note` is the one the person chose.
///
/// Also for a card or card hash that is the newest step, and for what
/// [`crate::notebook_pay`] made: a payment with the same payee and amount, and coins that move
/// inside the notebook (4.6). Not for an end: what is left of it is paid to somebody, and would get
/// less than the person confirmed.
///
/// The caller shows the facts again. [`Prepared::after`] can be another one than before: a
/// payment that needs more coins may now spend the newest one.
pub fn speed_up<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    note: &Txid,
    fee_rate: FeeRate,
) -> Result<Prepared, Refusal> {
    let old = waiting(from, book, note)?;
    old.replaced(from, book, fee_rate)
}

/// The one of [`speed_up`], if it can be replaced.
fn waiting<T: Transport>(from: &Writer<'_, T>, book: &Book, note: &Txid) -> Result<Old, Refusal> {
    let of = book.moment();
    let (chain, _) = from.follows(book)?;
    let coins = coins_to_spend(from.scan, book, &[*note])?;
    let scanned = from.scan.transactions.get(note).ok_or(Refusal::NotTheNewest)?;
    if scanned.height.is_some() {
        return Err(Refusal::InABlock);
    }
    let not_replaceable = Refusal::Build(BuildError::NotReplaceable);
    if matches!(scanned.class, Class::End { .. }) {
        return Err(not_replaceable);
    }
    let is_newest = matches!(chain, OpenChain::At(newest) if split_outpoint(&newest).0 == *note);
    let builds_on_it = |tx: &ParsedTx| tx.inputs().iter().any(|input| split_outpoint(&input.spends).0 == *note);
    // What is no step stands beside the chain, or stopped it.
    let has_its_place = is_newest || !scanned.class.is_step();
    if !has_its_place || from.scan.transactions.values().any(|t| builds_on_it(&t.tx)) {
        return Err(Refusal::NotTheNewest);
    }
    // Never the bytes of the server: these are signed again.
    let at = book.journal().iter().position(|entry| entry.txid() == *note).ok_or(Refusal::NotFromHere)?;
    let entry = book.journal()[at].clone();
    let old = entry.transaction();
    if book.journal()[at + 1..].iter().any(|later| spends_the_same(later.transaction(), old)) {
        return Err(Refusal::NotTheNewest);
    }
    let paid = from.paid(&entry, &coins)?;
    Ok(Old { entry, chain, coins, paid, of })
}

impl Old {
    /// The same with another fee, from the same coins.
    fn replaced<T: Transport>(
        self,
        from: &Writer<'_, T>,
        book: &mut Book,
        fee_rate: FeeRate,
    ) -> Result<Prepared, Refusal> {
        let least = self.paid.least_rate()?;
        // The rate itself: the fee for 1,000 vB.
        if fee_rate.fee(1_000) < least {
            return Err(Refusal::FeeTooLow { least });
        }
        if self.entry.meant() == SentAs::Payment {
            return crate::notebook_pay::again(from, book, self, fee_rate);
        }
        let Old { entry, coins, of, .. } = self;
        let (old, note) = (entry.transaction(), entry.txid());
        let not_replaceable = Refusal::Build(BuildError::NotReplaceable);
        let index = entry.change_index().ok_or(not_replaceable.clone())?;

        let network = from.keys.notebook().network();
        let card = match CardRecord::of(old, network) {
            Some(record) => {
                let card = book.cards().card_of(&record).map(|card| card.card().clone());
                Some(card.ok_or(Refusal::OwnCard(CardsNotKnown::CannotName))?)
            }
            None => None,
        };
        let (Shape::WithChange { recipients, .. }, Class::Step { note: read, .. }) = (shape(old), classify(old)) else {
            return Err(not_replaceable);
        };
        let to: Vec<Paid> =
            recipients.iter().map(|to| Paid { script: to.script_pubkey.clone(), sats: to.value }).collect();
        // What the person confirmed before, as the authenticated book has it.
        let meant = match (entry.meant(), &read, card.as_ref().map(OwnCard::card)) {
            (SentAs::Public, Note::Public { text, trailer }, card) => {
                let behind = match (trailer, card) {
                    (None, _) => None,
                    (Some(Trailer::CardPointer(id)), _) => Some(MeantBehind::CardPointer(*id)),
                    (Some(Trailer::CardHash(_)), Some(card)) => Some(MeantBehind::CardHash(card)),
                    (Some(Trailer::CardHash(_)), None) => return Err(not_replaceable),
                };
                Meant::Public { text, to: &to, behind }
            }
            (SentAs::ToContacts { password }, ..) => Meant::ToContacts { to: &to, password },
            (SentAs::Myself { password }, ..) => Meant::Myself { password },
            (SentAs::Card, _, Some(card)) => Meant::Card(card),
            (SentAs::CardHash, _, Some(card)) => Meant::CardHash(card),
            _ => return Err(not_replaceable),
        };

        let cards = next_card(book);
        let mut known = Known::new(from, book);
        let first = known.ask(|facts| replacement_input(old, &coins, cards, facts))?;
        let draft = Draft::to_replace(old, first, &coins)?;
        // As if the old one had not been made.
        let chain = if first.continues() { OpenChain::At(first.coin().outpoint) } else { OpenChain::None };
        let finishing = Finishing { from, chain, coins: &coins, cards, tip: from.tip(), fee_rate };
        let facts = finishing.finish(book, &known.fetched, &draft, &meant, index)?;
        let (change, input_waits) = (Change::AsBefore(index), waits(&first));
        let (starts_chain, replaces, after, stays) = (None, Some(note), After::ChainGoesOn, Stays::default());
        Ok(Prepared { facts, change, card, input_waits, starts_chain, replaces, after, stays, of })
    }
}

/// What was final once and what `searched`, a search of the whole notebook made just now, does
/// not have: the way out of a notebook that says [`NoAnswer::ScanIncomplete`] after every search.
/// `None`: nothing is missing, and the reason is another one.
///
/// The caller offers it only after a search on a server that the OWNER chose, never by itself,
/// after a change of the server, after a time or after some failures. It shows every step and card
/// of the result and says that contacts may need a new card. What the owner agrees to goes through
/// [`Missing::agreed`] to [`Book::drop_missing`], and then the session is refreshed with a whole
/// search again. An answer of [`NoAnswer::NotInScan`] comes first: a transaction of the journal
/// is missing too, and the person gives that one up ([`Book::give_up`]) or waits for it.
///
/// A saved or a quick scan does not do. The first of these compiles, the second does not:
///
/// ```
/// use app_core::{notebook_keys::NotebookKeys, notebook_scan::FullScan, notebook_store::Book};
/// fn of_a_search(keys: &NotebookKeys, searched: &FullScan, book: &Book) {
///     let _ = app_core::notebook_send::what_is_missing(keys, searched, book);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use app_core::{notebook_keys::NotebookKeys, notebook_scan::NotebookScan, notebook_store::Book};
/// fn of_a_file(keys: &NotebookKeys, saved: &NotebookScan, book: &Book) {
///     let _ = app_core::notebook_send::what_is_missing(keys, saved, book);
/// }
/// ```
pub fn what_is_missing(keys: &NotebookKeys, searched: &FullScan, book: &Book) -> Result<Option<Missing>, Refusal> {
    if !searched.is_of(keys.notebook()).unwrap_or(false) || !is_book_of(book, keys) {
        return Err(Refusal::OtherNotebook);
    }
    Ok(book.missing(searched)?)
}

fn is_book_of(book: &Book, keys: &NotebookKeys) -> bool {
    // Reading it back refuses the book of another notebook.
    let addresses = book.addresses().to_json();
    addresses.and_then(|text| AddressBook::from_json(&text, keys.notebook())).is_ok()
}

pub(crate) fn waits(first: &FirstInput) -> Option<InputWaits> {
    match (first.coin().confirmed, first.waits_on_others()) {
        (true, _) => None,
        (false, true) => Some(InputWaits::OnOthers),
        (false, false) => Some(InputWaits::OnOwn),
    }
}

/// The card that is made next. One that is gone may still arrive, so its number counts.
pub(crate) fn next_card(book: &Book) -> Cards {
    let numbers = book.cards().cards().map(|card| card.card().card().number());
    match numbers.chain(book.gone_cards().map(|gone| gone.number)).max() {
        None => Cards::Next(0),
        Some(last) => last.checked_add(1).map_or(Cards::AllMade, Cards::Next),
    }
}

impl NewNote<'_> {
    /// Who is paid, in order, after the checks that need nothing else.
    fn recipients(&self) -> Result<Vec<Paid>, Refusal> {
        let to = match *self {
            NewNote::Public { to, .. } => to.to_vec(),
            NewNote::Private { to, .. } => {
                let paid = |(at, to): (usize, &To<'_>)| {
                    let card = to.card.ok_or(Refusal::NoContactCard(at))?;
                    Ok(Paid { script: card.mailbox_script(), sats: to.sats })
                };
                to.iter().enumerate().map(paid).collect::<Result<_, Refusal>>()?
            }
            NewNote::Myself { .. } => Vec::new(),
        };
        enough_for_each(&to)?;
        Ok(to)
    }
}

/// Whether nodes relay an output to each of them.
pub(crate) fn enough_for_each(to: &[Paid]) -> Result<(), Refusal> {
    for (recipient, to) in to.iter().enumerate() {
        let least = dust_limit(&to.script);
        if to.sats < least {
            return Err(Refusal::TooLittle { recipient, least });
        }
    }
    Ok(())
}

impl<T: Transport> Writer<'_, T> {
    /// [`Self::follows`], and the coins, of which the newest one of the chain is one.
    pub(crate) fn starts(&self, book: &Book) -> Result<(OpenChain, Option<WhyNew>, Vec<Coin>), Refusal> {
        let (chain, why) = self.follows(book)?;
        let coins = coins_to_spend(self.scan, book, &[])?;
        if matches!(chain, OpenChain::At(newest) if !coins.iter().any(|coin| coin.outpoint == newest)) {
            return Err(Refusal::LookAgain);
        }
        Ok((chain, why, coins))
    }

    /// Reserves the change address with this index for what `make` makes. After an error it is
    /// free again.
    pub(crate) fn reserving<R>(
        &self,
        book: &mut Book,
        make: impl FnOnce(&Book, u32) -> Result<R, Refusal>,
    ) -> Result<(R, Change), Refusal> {
        let reserved = book.reserve(self.keys)?;
        match make(book, reserved.index) {
            Ok(made) => Ok((made, Change::Reserved(reserved))),
            Err(why) => {
                // If this fails too, the next opening of the book frees the address.
                let _ = book.release(self.keys, reserved);
                Err(why)
            }
        }
    }

    /// Whether a contact may follow the chain (4.6). Only a notebook that is known to have no own
    /// card has none: the scan can show one that the book does not have yet.
    pub(crate) fn may_have_card(&self, book: &Book) -> bool {
        let list_is_known = matches!(self.state.cards, CardList::Known | CardList::MadeAgain);
        let surely_none = list_is_known && matches!(book.cards().present(), Present::NoCard(_));
        !surely_none
    }

    /// Which chain the note goes on with, and why it starts one if it does. The first question of
    /// all: without an answer nothing is written.
    fn follows(&self, book: &Book) -> Result<(OpenChain, Option<WhyNew>), Refusal> {
        let chain = self.state.goes_on.for_writing()?;
        self.is_one(book)?;
        // The state can be older than the book, which learns of final steps from every refresh.
        let missing = lacking(self.scan, book)?;
        if !missing.steps.is_empty() || !missing.cards.is_empty() {
            return Err(NoAnswer::ScanIncomplete.into());
        }
        let starts = match self.state.goes_on {
            GoesOn::NewChain(why) => Some(why),
            GoesOn::At(_) | GoesOn::NoAnswer(_) => None,
        };
        Ok((chain, starts))
    }

    fn is_one(&self, book: &Book) -> Result<(), Refusal> {
        let one = self.session.check(self.scan, self.keys).is_ok() && is_book_of(book, self.keys);
        // Before anything is sealed: that these are the keys to sign with.
        if !one || self.keys.notebook().private_key(self.material, RECEIVE, 0).is_err() {
            return Err(Refusal::OtherNotebook);
        }
        Ok(())
    }

    /// The height of the newest block, if the server says one that fits the scan. Without one the
    /// lock time is 0 and no pair key is used again.
    ///
    /// Not below the highest block of the scan, which is there. And less than [`RENEW_AFTER`]
    /// blocks, about a year, above it: the scan is new, but its newest transaction is as old as the
    /// last use of the notebook. After a longer rest no pair key could be used again anyway (8.10),
    /// and a lock time is not needed. If nothing in the scan is in a block, nothing bounds the
    /// number, and it is not taken.
    pub(crate) fn tip(&self) -> Option<u32> {
        let in_scan = self.scan.transactions.values().filter_map(|t| t.height).max()?;
        let tip = self.net.tip_height().ok()?.max(in_scan);
        let tip = u32::try_from(tip).ok().filter(|_| tip - in_scan < u64::from(RENEW_AFTER))?;
        (tip < bitcoin::absolute::LOCK_TIME_THRESHOLD).then_some(tip)
    }

    /// What a transaction of this device paid. The size is that of the signatures this device
    /// makes, the same each time: the journal has none, and those of a server can be padded or cut
    /// without another id.
    fn paid(&self, entry: &Entry, coins: &[Coin]) -> Result<FeePaid, Refusal> {
        let old = entry.transaction();
        let spent = old.inputs().iter().map(|input| coins.iter().find(|coin| coin.outpoint == input.spends));
        let spent: Vec<Coin> = spent.map(|coin| coin.copied()).collect::<Option<_>>().ok_or(BuildError::UnknownCoin)?;
        let mut fee = spent.iter().try_fold(0u64, |sum, coin| sum.checked_add(coin.sats));
        for output in old.outputs() {
            fee = fee.and_then(|left| left.checked_sub(output.value));
        }
        let size = signed_vsize(self.keys.notebook(), self.material, entry.unsigned(), &spent);
        let size = size.map_err(|_| Refusal::NotSigned)?;
        Ok(FeePaid { fee: fee.ok_or(BuildError::Amounts)?, size })
    }
}

/// The fee and the size in vB of what is replaced.
#[derive(Clone, Copy)]
pub(crate) struct FeePaid {
    fee: u64,
    size: u64,
}

impl FeePaid {
    /// The least fee rate, in sats for 1,000 vB, with which nodes take a replacement: that of the
    /// old one and [`MORE_PER_KVB`]. For one that is not smaller than the old one its fee is then
    /// higher by what BIP-125 asks for as well; for the others see [`Self::is_enough`].
    fn least_rate(self) -> Result<u64, BuildError> {
        let rate = self.fee.checked_mul(1_000).map(|fee| fee.div_ceil(self.size.max(1)));
        rate.and_then(|rate| rate.checked_add(MORE_PER_KVB)).ok_or(BuildError::Amounts)
    }

    /// Whether the fee is higher by [`MORE_PER_KVB`] for its own size (BIP-125, rules 3 and 4). A
    /// payment that has no change any more is smaller, so a higher rate alone does not say it.
    pub(crate) fn is_enough(self, new: &Unsigned) -> Result<(), Refusal> {
        let more = (MORE_PER_KVB * new.vsize()).div_ceil(1_000);
        let least = self.fee.checked_add(more).ok_or(BuildError::Amounts)?;
        if new.fee() >= least {
            return Ok(());
        }
        let rate = least.checked_mul(1_000).ok_or(BuildError::Amounts)?.div_ceil(new.vsize().max(1));
        Err(Refusal::FeeTooLow { least: rate })
    }
}

/// A transaction without a text that is replaced.
pub(crate) struct Old {
    pub(crate) entry: Entry,
    /// With it. [`crate::notebook_pay::again`] goes back from there.
    pub(crate) chain: OpenChain,
    /// As if it had not been made.
    pub(crate) coins: Vec<Coin>,
    pub(crate) paid: FeePaid,
    pub(crate) of: Moment,
}

// --- what the coins rest on ---

pub(crate) type Fetched = BTreeMap<Txid, ParsedTx>;

/// The transactions of the scan, and those the scan does not have because they are of others:
/// what paid a stranger's payment says whose that is (4.2). They are asked of the server and
/// held against their id.
pub(crate) struct Known<'a, T: Transport> {
    net: &'a ChainClient<T>,
    scan: &'a NotebookScan,
    written: WrittenCards,
    pub(crate) fetched: Fetched,
    /// [`ChainFacts::checked`] and [`ChainFacts::not_allowed`].
    checked: Vec<Txid>,
    not_allowed: Vec<Txid>,
    /// How many are fetched at most. The scan has all that pays the notebook, so a walk leaves it
    /// at most once for each coin, to the one transaction before it. As much again as one walk has
    /// steps is for a quick scan, which can lack an old payment.
    most: usize,
}

impl<'a, T: Transport> Known<'a, T> {
    pub(crate) fn new(from: &Writer<'a, T>, book: &Book) -> Self {
        let (fetched, checked, not_allowed) = Default::default();
        let (written, most) = (book.cards().clone(), from.scan.transactions.len() + STEPS_BACK);
        Known { net: from.net, scan: from.scan, written, fetched, checked, not_allowed, most }
    }

    fn with_facts<R>(&self, ask: impl FnOnce(&ChainFacts<'_>) -> R) -> R {
        ask(&ChainFacts {
            transaction: &|id| self.scan.transaction(id).or_else(|| self.fetched.get(id)),
            is_own: &|script| self.scan.is_own(script),
            cards_written: &self.written,
            checked: &self.checked,
            not_allowed: &self.not_allowed,
        })
    }

    /// Asks, and gets what is missing for the answer: a transaction, or the rest of a walk back
    /// of more than [`STEPS_BACK`] steps. Each is asked for once, and only so many: a server can
    /// always make up one more. After [`Refusal::TooFarBack`] there is no answer at all.
    pub(crate) fn ask<R>(&mut self, ask: impl Fn(&ChainFacts<'_>) -> Result<R, BuildError>) -> Result<R, Refusal> {
        // The transaction that made the coin, and where the walk back from it goes on.
        let walk: Cell<Option<(Txid, Outpoint)>> = Cell::new(None);
        loop {
            let why = match walk.get() {
                Some((made_by, at)) => match self.with_facts(|facts| as_input_0(&at, facts, STEPS_BACK)) {
                    Ok(AsInput0::AskNext(next)) => {
                        walk.set(Some((made_by, next)));
                        continue;
                    }
                    Ok(found) => {
                        let good = found != AsInput0::NotAllowed;
                        if good { &mut self.checked } else { &mut self.not_allowed }.push(made_by);
                        walk.set(None);
                        continue;
                    }
                    Err(why) => why,
                },
                None => match self.with_facts(&ask) {
                    Ok(found) => return Ok(found),
                    Err(why) => why,
                },
            };
            match why {
                BuildError::MissingTransaction(id) if !self.fetched.contains_key(&id) => {
                    if self.fetched.len() >= self.most {
                        return Err(Refusal::TooFarBack);
                    }
                    let raw = self.net.fetch_tx_hex(&txid_hex(&id)).ok().and_then(|text| hex::decode(text).ok());
                    let tx = raw.and_then(|raw| ParsedTx::parse(&raw).ok()).filter(|tx| tx.txid() == id);
                    self.fetched.insert(id, tx.ok_or(why)?);
                }
                BuildError::AskNext { coin, next } => {
                    let made_by = split_outpoint(&coin).0;
                    if self.checked.contains(&made_by) || self.not_allowed.contains(&made_by) {
                        return Err(why.into());
                    }
                    walk.set(Some((made_by, next)));
                }
                why => return Err(why.into()),
            }
        }
    }
}

// --- sealing for contacts ---

struct Sealing<'a, 'w, T: Transport> {
    from: &'a Writer<'w, T>,
    book: &'a Book,
    chain: OpenChain,
    first: FirstInput,
    tip: Option<u32>,
    text: &'a str,
    password: Option<(&'a str, PwCost)>,
    introduce: bool,
    /// See [`drafted`].
    only_the_size: bool,
}

impl<T: Transport> Sealing<'_, '_, T> {
    /// With the present own card in it, or with none only if it is known that there is none.
    fn draft(&self, known: &Known<'_, T>, to: &[(&Card, u64)]) -> Result<Draft, Refusal> {
        if let CardList::NotKnown(why) = &self.from.state.cards {
            return Err(Refusal::OwnCard(why.clone()));
        }
        match self.book.cards().present() {
            Present::NotKnown => Err(Refusal::OwnCard(CardsNotKnown::CannotName)),
            Present::NoCard(none) => self.sealed(known, to, &SenderCard::none(none)),
            Present::Card(card) => {
                let on_chain = match self.chain {
                    OpenChain::At(newest) => {
                        known.with_facts(|facts| facts.steps_since(Some(card.origin()), &newest).is_some())
                    }
                    OpenChain::None => false,
                };
                if !on_chain {
                    return Err(Refusal::RecordCardFirst);
                }
                let own = card.card().card();
                // The note would go out without the proof that the owner wants (7.8).
                if self.book.proof().is_on() && !own.has_promise() {
                    return Err(Refusal::RecordCardFirst);
                }
                let keys = self.from.keys.cards().of_card(own.number());
                let keys = keys.map_err(|_| BuildError::Seal(SealError::SenderProof))?;
                let proof = own.has_promise().then_some(&keys.proof);
                let sender = SenderCard::named(card, self.introduction(card)?, proof).map_err(BuildError::Seal)?;
                self.sealed(known, to, &sender)
            }
        }
    }

    /// The transaction if the whole card is in it, otherwise the card itself (8.5).
    fn introduction(&self, card: PresentCard<'_>) -> Result<Introduce, Refusal> {
        if !self.introduce {
            return Ok(Introduce::No);
        }
        let hash: CardHash = card.card().card().hash(card.origin());
        let carrier = self.book.carrier(&hash).ok_or(Refusal::OwnCard(CardsNotKnown::LacksOne))?;
        let network = self.from.keys.notebook().network();
        let record = self.from.scan.transaction(carrier).and_then(|tx| CardRecord::of(tx, network));
        Ok(match record.as_ref().map(CardRecord::recorded) {
            Some(Recorded::Card(_)) => Introduce::ByTransaction(*carrier),
            Some(Recorded::Hash(_)) | None => Introduce::WholeCard(*carrier),
        })
    }

    /// Under the pair key of an earlier note if there is one that may be used (8.10). A note under
    /// one has no room for the own card.
    fn sealed(
        &self,
        known: &Known<'_, T>,
        to: &[(&Card, u64)],
        sender: &SenderCard<'_>,
    ) -> Result<Draft, Refusal> {
        let (first, key) = (self.first, self.from.keys.sent_notes());
        let password = self.password.filter(|_| !self.only_the_size);
        if let ([(card, sats)], false, Some(tip)) = (to, self.introduce, self.tip) {
            let setups = self.placed_setups();
            let pair = known.with_facts(|facts| usable_pair_key(first, key, card, sender, &setups, tip, facts));
            if let Some(pair) = pair {
                return Ok(Draft::pair_note(&pair, key, *sats, self.text, password)?);
            }
        }
        Ok(match (to, self.password) {
            // The first note to one contact brings the key for the later ones.
            ([to], None) => Draft::setup_note(first, key, *to, sender, self.text)?,
            _ => Draft::contact_note(first, key, to, sender, self.text, password)?,
        })
    }

    /// The own first notes that are on the chain or wait. The place in a block only chooses
    /// between two that are both good.
    fn placed_setups(&self) -> Vec<PlacedSetup<'_>> {
        let placed = |(id, setup)| {
            let standing = match self.from.scan.transactions.get(id)?.height {
                Some(height) => Standing::InBlock { height: height.try_into().ok()?, index: 0 },
                None => Standing::Waiting,
            };
            Some(PlacedSetup { setup, standing })
        };
        self.from.session.sent_setups().filter_map(placed).collect()
    }
}

// --- from the draft to the facts ---

pub(crate) struct Finishing<'a, 'w, T: Transport> {
    pub(crate) from: &'a Writer<'w, T>,
    /// As if a replaced transaction had not been made.
    pub(crate) chain: OpenChain,
    pub(crate) coins: &'a [Coin],
    pub(crate) cards: Cards,
    pub(crate) tip: Option<u32>,
    pub(crate) fee_rate: FeeRate,
}

impl<T: Transport> Finishing<'_, '_, T> {
    /// Not before the block after the newest one, as common wallets do it.
    pub(crate) fn lock_time(&self) -> u32 {
        self.tip.unwrap_or(0)
    }

    pub(crate) fn change(&self, index: u32) -> Result<Vec<u8>, BuildError> {
        let change = self.from.keys.notebook().address(CHANGE, index);
        Ok(change.map_err(|_| BuildError::ChangeScript)?.spk)
    }

    pub(crate) fn finish(
        &self,
        book: &Book,
        fetched: &Fetched,
        draft: &Draft,
        meant: &Meant<'_>,
        change_index: u32,
    ) -> Result<Facts, Refusal> {
        let change = self.change(change_index)?;
        let built = draft.build(self.coins, self.cards, change, self.fee_rate, self.lock_time())?;
        self.finish_built(book, fetched, &built, meant, Some(change_index))
    }

    /// Asks the book whether this may go, signs, and reads the bytes. The only place where a
    /// transaction of a notebook is signed to be sent. `change_index`: `None` for an end.
    pub(crate) fn finish_built(
        &self,
        book: &Book,
        fetched: &Fetched,
        built: &Unsigned,
        meant: &Meant<'_>,
        change_index: Option<u32>,
    ) -> Result<Facts, Refusal> {
        let (from, notebook) = (self.from, self.from.keys.notebook());
        let unsigned = ParsedTx::parse(&built.transaction().serialize_legacy());
        book.may_go(&unsigned.map_err(|_| BuildError::Differs("the transaction"))?)?;

        // Without a change the index is not looked at.
        let index = change_index.unwrap_or(0);
        let signed = sign(notebook, from.material, built, index).map_err(|_| Refusal::NotSigned)?;
        let known = Lookups {
            notebook,
            coins: self.coins,
            change_index,
            transaction: &|id| from.scan.transaction(id).or_else(|| fetched.get(id)),
            own: &|script| (from.own)(script),
            contact: from.contact,
            chain: self.chain,
            has_card: from.may_have_card(book),
            tip: self.tip,
        };
        let facts = signed.read(built, meant, &known).map_err(|_| Refusal::NotSigned)?;
        if !facts.may_be_sent() {
            return Err(Refusal::NotWhatWasMeant(facts.problems().to_vec()));
        }
        Ok(facts)
    }
}

#[path = "notebook_again.rs"]
mod again;
pub use again::{cost, paid_before, send_again, Before, Cost, Inside};

#[cfg(test)]
#[path = "notebook_send_tests.rs"]
pub(crate) mod tests;
