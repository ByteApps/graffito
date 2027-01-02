//! The contact cards of a notebook (docs/NOTE-FORMAT.md 7 and 9): the own card is made and
//! recorded, and handed over; a card that comes in is checked and compared; and the chain of a
//! contact is followed for the next card.
//!
//! **The own card.** [`record_card`] makes the transaction with the parts of
//! [`crate::notebook_send`]. The card gets into the book with the journal entry, in
//! [`PreparedCard::send`], never before or after. [`hand_over`] gives the pointer or the file once
//! the record is in a block, and says before what is still waited for. [`record_first`] says
//! whether a card has to be recorded before that, or before a private note.
//!
//! **A card of somebody else.** [`look_at_card`] makes every check of 7.4 and 7.7 and compares the
//! card with all that is held. Nothing is stored here, and an answer that is not whole gives no
//! card at all: only [`Takes`] and [`Asks`] have one, and only they put it to a contact. The rule
//! about who follows whom is that of `notes_core::note_format::contact`, for the contact who
//! looks and for the owner who asks what contacts will see ([`PreparedCard::contacts_see`]).
//! That a card is the next one on a chain is not enough: what a card says of the next one is a
//! hash that its owner chose. So each card that nobody is asked about passes the same checks
//! against all other cards ([`NotTaken`]), here and in a refresh.
//!
//! **What none of this says is WHOSE a card is.** That a card is on the chain says that somebody
//! with the key of that chain put it there. The name in it is what that person typed. Everybody can
//! copy a card that is public into a chain of their own, with the same name and keys, and only the
//! code is another one then. So the eight words are compared before a contact counts as compared.
//!
//! What the CALLER does:
//!
//! 1. Runs all of it on a worker, with a session that was just refreshed. For a new card it
//!    empties the mailboxes and pays the one of the card before when a [`NoCard`] says so.
//!    Before a private note, and before the card is handed over, it asks [`record_first`], and
//!    records the card again when that says so.
//! 2. Shows the facts, the name and the promise of a card before it is sent, and
//!    [`PreparedCard::contacts_see`]. When [`ToHandOver::made_here`] is `false` it warns, and the
//!    owner looks at name and promise first. The names in [`Refusal`], [`NoCard`] and [`NotAccepted`] are
//!    for the program: none has a name or a part of a card.
//! 3. Shows all eight words with every card that it hands over or asks about, says that they are
//!    not a recovery phrase, and marks a contact who was not compared ([`Contact::is_compared`]).
//!    It says so when the next card of a contact was not accepted ([`NotTaken`]).
//! 4. Saves the contacts, each with its cards and its [`Trust`] in one write, after
//!    [`Takes::put`], [`Asks::by_hand`] and [`Contact::code_was_compared`], and first puts to them what the last refresh took over
//!    ([`NotebookState::take_over`]).
//! 5. Drops [`CardWalks`] at the lock and saves it nowhere.

use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use notes_core::note_format::build::{Draft, FeeRate};
use notes_core::note_format::card::{short_code_words, Card, CardError, CardHash};
use notes_core::note_format::card_record::{CardRecord, Present, Recorded, WrittenCard};
use notes_core::note_format::coins::{note_input, Cards, NoteInput, OpenChain};
use notes_core::note_format::contact::{replacement, taken_over, PlacedCard, Replacement};
use notes_core::note_format::hand_over::{CardPointer, HandOverError};
use notes_core::note_format::hint::{backward, Back, Hint};
use notes_core::note_format::own_cards::{OwnCard, OwnCards};
use notes_core::note_format::parse::{split_outpoint, ParsedTx, Txid};
use notes_core::note_format::walk::{
    forward, Block, ChainSource, Checked, Fetched, InBlock, Next, Saved, Spenders, Walk, WalkEnd, STEPS,
};
use notes_core::note_format::BuildError;
use notes_core::tx::TxOut;

use crate::chain::{ChainClient, Transport};
use crate::notebook_account::{AddressBook, CardGap};
use crate::notebook_confirm::{Facts, Meant, MeantBehind, Paid};
use crate::notebook_keys::NotebookKeys;
use crate::notebook_pay::{empty_mailboxes, After, Moving, Stays};
use crate::notebook_scan::NotebookScan;
use crate::notebook_send::{enough_for_each, next_card, waits, Finishing, Known, Prepared, Refusal, Writer};
use crate::notebook_state::{
    Answers, CardList, CardsNotKnown, Contact, ContactChain, GoesOn, HeldCard, NotebookState, Place, Raw, WhyNew,
};
use crate::notebook_store::{Agreed, Book, StoreError, ToSend};

// --- the own card: what goes in ---

/// A card to record. No `Debug`: it has the name.
#[derive(Clone, Copy)]
pub struct NewCard<'a> {
    pub which: Which,
    /// Anybody who gets the card reads it, and nothing proves it. It can be empty.
    pub name: &'a str,
    pub record: RecordAs<'a>,
    pub proof: SenderProof,
    /// The cards of [`Book::gone_cards`] that the owner saw and said yes to all the same. If the
    /// book has one that is not here, there is no card.
    pub despite_gone: &'a [CardHash],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// The first card, or the one after the present one: another mailbox and other keys.
    Next,
    /// The present card once more, with the same mailbox and keys: after the chain broke or
    /// ended, to turn the sender proof on or off, or with another name.
    ///
    /// Also when the newest own card cannot be named any more ([`CardsNotKnown::CannotName`]).
    /// Then it is the highest card that the app does know, or the first one (7.8).
    Again,
}

/// What stands on the chain, for everybody to read.
#[derive(Clone, Copy)]
pub enum RecordAs<'a> {
    /// The whole card. It is handed over as a short pointer.
    Whole,
    /// Only its hash. The card is handed over as a file or a link, and nobody else sees it.
    Hash,
    /// The hash behind a public text, which costs less than a transaction of its own.
    HashBehind { text: &'a str, to: &'a [Paid] },
}

/// Whether the card promises the sender proof (7.8). It has to be what [`Book::proof`] says, so
/// a card without the promise takes two answers of the owner: the setting, and this.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SenderProof {
    #[default]
    On,
    /// The owner turned it off with [`Book::set_proof`], after the app said what is lost.
    Off,
}

// --- why not ---

/// Why no card was made or handed over. Nothing was given out. It holds no name and no card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoCard {
    /// As for every other transaction of the notebook.
    Refused(Refusal),
    /// It is not known which own cards there are.
    CardsNotKnown(CardsNotKnown),
    /// A card is gone and may still arrive, and the owner was not told of it. Its number could be
    /// used twice. [`Book::told_of_cards`], or a yes in [`NewCard::despite_gone`].
    GoneCardNotTold,
    /// The setting of the notebook and [`NewCard::proof`] do not say the same.
    ProofSetting,
    /// This receive index is paid first, at least 294 sats, or the scan of an ordinary wallet
    /// would stop before the new mailbox (3.1).
    PayMailboxFirst(u32),
    /// The payment to this receive index is not in a block yet.
    PaymentWaits(u32),
    /// The name is too long or not on one line, or the keys do not make a card.
    Card(CardError),
    /// The notebook has no card.
    NoCardYet,
    /// The present card is of no use to a contact now: it is recorded again first.
    RecordFirst(WhyRecord),
    /// The card that was read back is not the present one: an error of the program.
    NotThisCard,
}

/// Why the own card has to be recorded again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyRecord {
    /// Its chain was broken or has ended, so no contact could check a note by it.
    ChainIsNotOpen,
    /// It lacks the promise although the sender proof is on: somebody else may have recorded it.
    WithoutProof,
    /// The newest own card cannot be named, and a private note has to name it.
    CannotName,
}

impl core::fmt::Display for NoCard {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            NoCard::Refused(why) => return why.fmt(f),
            NoCard::CardsNotKnown(_) => "it is not known which own cards there are",
            NoCard::GoneCardNotTold => "an own card is gone and may still arrive",
            NoCard::ProofSetting => "the setting of the sender proof says something else",
            NoCard::PayMailboxFirst(_) => "the mailbox of the card before has to be paid first",
            NoCard::PaymentWaits(_) => "a payment to the notebook is not in a block yet",
            NoCard::Card(why) => return why.fmt(f),
            NoCard::NoCardYet => "the notebook has no contact card",
            NoCard::RecordFirst(_) => "the own card has to be recorded again first",
            NoCard::NotThisCard => "the card on the chain is not the own one",
        })
    }
}

impl std::error::Error for NoCard {}

impl From<Refusal> for NoCard {
    fn from(why: Refusal) -> Self {
        NoCard::Refused(why)
    }
}

impl From<BuildError> for NoCard {
    fn from(why: BuildError) -> Self {
        NoCard::Refused(why.into())
    }
}

impl From<StoreError> for NoCard {
    fn from(why: StoreError) -> Self {
        NoCard::Refused(why.into())
    }
}

// --- the own card: what comes out ---

/// What a contact gets to see who holds the newest card before this one and follows the chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContactsSee {
    /// There was no card before.
    FirstCard,
    /// Nothing: the same card once more. The app of a contact takes the later record by itself.
    NothingNew,
    /// The app takes it over without asking, and "compared" stays. `when_handed_over`: not by
    /// itself, since only the hash is on the chain.
    TakesItsPlace { when_handed_over: bool },
    /// The app asks, as for a stranger's card, and the new code has to be compared.
    Asked(WhyAsked),
    /// It is not known which card contacts have. Expect that they are asked.
    NotKnown,
}

/// Why a card is not taken over without asking (7.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyAsked {
    /// The first card of somebody.
    NewContact,
    /// The server shows that the chain of the card before was broken. A server that hides the
    /// real spend can make it look so, with one that the owner signed and then replaced (9.5). So
    /// a screen says what was found, not that it happened.
    ChainBroken,
    /// As above, for the end of the notebook.
    ChainEnded,
    /// The server does not show it on the chain of the card before. It can also hide a step.
    OtherChain,
    /// The card before promises the sender proof, and this one does not.
    WithoutProof,
    /// It is on the chain, and it is not the next card that the one before allows: a number is
    /// missing, another card took the place, or the name of the present card is another one.
    NotTheNextCard,
    /// It, or a card before it on the chain, fails a check that every card has to pass that
    /// nobody is asked about.
    NotTaken(NotTaken),
}

/// A signed transaction with an own card, not given out yet. As [`Prepared`], and
/// [`Self::send`] is the one way to the bytes and into the book. This compiles:
///
/// ```
/// use app_core::{notebook_cards::PreparedCard, notebook_keys::NotebookKeys};
/// use app_core::notebook_store::{Book, StoreError};
/// fn bytes(card: PreparedCard, book: &mut Book, keys: &NotebookKeys) -> Result<Vec<u8>, StoreError> {
///     Ok(card.send(book, keys)?.into_bytes())
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0616
/// use app_core::{notebook_cards::PreparedCard, notebook_send::Prepared};
/// fn past_the_check(card: PreparedCard) -> Prepared {
///     card.prepared
/// }
/// ```
pub struct PreparedCard {
    prepared: Prepared,
    card: OwnCard,
    sees: ContactsSee,
}

impl core::fmt::Debug for PreparedCard {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PreparedCard").field("contacts_see", &self.sees).finish_non_exhaustive()
    }
}

impl PreparedCard {
    pub fn facts(&self) -> &Facts {
        self.prepared.facts()
    }

    /// For what else the confirm screen says ([`Prepared::input_waits`], [`Prepared::starts_chain`]),
    /// and the coins that stay on the mailboxes ([`Prepared::stays`]).
    pub fn prepared(&self) -> &Prepared {
        &self.prepared
    }

    /// The card, to be shown with its name and promise.
    pub fn card(&self) -> &Card {
        self.card.card()
    }

    pub fn contacts_see(&self) -> ContactsSee {
        self.sees
    }

    /// As [`Prepared::send`]: the book gets the journal entry and the card in one write, and then
    /// there are the bytes. Also [`StoreError::Changed`] if the owner changed the sender proof.
    /// The reach of a wallet needs no second look: an address that was confirmed stays so.
    pub fn send(self, book: &mut Book, keys: &NotebookKeys) -> Result<ToSend, StoreError> {
        self.send_agreed(book, keys, &Agreed::default())
    }

    /// As [`Prepared::send_agreed`].
    pub fn send_agreed(self, book: &mut Book, keys: &NotebookKeys, agreed: &Agreed<'_>) -> Result<ToSend, StoreError> {
        if book.proof().is_on() != self.card.card().has_promise() {
            // If this fails, the next opening of the book frees the address.
            let _ = self.discard(book, keys);
            return Err(StoreError::Changed);
        }
        self.prepared.send_agreed(book, keys, agreed)
    }

    pub fn discard(self, book: &mut Book, keys: &NotebookKeys) -> Result<(), StoreError> {
        self.prepared.discard(book, keys)
    }
}

/// [`hand_over`]
pub enum HandOver {
    Ready(Box<ToHandOver>),
    /// Not yet. All that is waited for.
    Waits(Vec<StillWaits>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StillWaits {
    /// The transaction with the card is in no block. If it is replaced, the card needs a new
    /// record.
    RecordInABlock,
    /// The payment to this receive index is in no block (3.1).
    PaymentInABlock(u32),
}

/// The present own card for a contact. No `Debug`: it has the card.
pub struct ToHandOver {
    pub form: Form,
    /// The card as a file (7.7), also of one that is whole on the chain. It was read back.
    pub file: Vec<u8>,
    pub hash: CardHash,
    /// The card code, all eight words. Not a recovery phrase.
    pub code: [&'static str; 8],
    pub number: u8,
    pub name: String,
    pub has_promise: bool,
    /// `false`: a restore found it. The owner looks at name and promise first: somebody with the
    /// spending key may have recorded it.
    pub made_here: bool,
    /// Where its record is.
    pub place: Place,
}

/// How a card is handed over (7.7).
pub enum Form {
    /// The whole card is on the chain.
    Pointer(String),
    /// Only its hash is there. The file and this link have the card itself.
    File { link: String },
}

// --- the own card ---

/// Makes the transaction that records an own card. The steps of a refusal come in this order, and
/// before all of them those of a note:
///
/// 1. the own cards are known, and the owner knows of each that is gone;
/// 2. the sender proof is as the notebook has it;
/// 3. only for [`Which::Next`]: the new mailbox is within reach ([`CardGap`]), and what lies on
///    the mailboxes up to it was moved ([`Refusal::EmptyMailboxFirst`]).
///
/// The code is not given yet: it is [`hand_over`] that has it.
pub fn record_card<T: Transport>(
    from: &Writer<'_, T>,
    own: &OwnCards,
    book: &mut Book,
    new: &NewCard<'_>,
    fee_rate: FeeRate,
) -> Result<PreparedCard, NoCard> {
    let of = book.moment();
    let (chain, starts_chain, coins) = from.starts(book)?;
    if !are_cards_of(own, from.keys) {
        return Err(Refusal::OtherNotebook.into());
    }
    let present = present_card(from, book, new.which)?;
    if book.gone_cards().any(|gone| !new.despite_gone.contains(&gone.card)) {
        return Err(NoCard::GoneCardNotTold);
    }
    let promise = new.proof == SenderProof::On;
    if promise != book.proof().is_on() {
        return Err(NoCard::ProofSetting);
    }
    let cards = next_card(book);
    let number = match (new.which, cards) {
        (Which::Next, Cards::Next(number)) => number,
        (Which::Next, Cards::AllMade | Cards::Never) => return Err(Refusal::NoMoreCards.into()),
        (Which::Again, _) => again(book, present)?,
    };
    let card = own.card(number, new.name, promise).map_err(NoCard::Card)?;
    let mut stays = Stays::default();
    if new.which == Which::Next {
        within_reach(book, number)?;
        match empty_mailboxes(from, book, fee_rate)? {
            Moving::Nothing(left) => stays = left,
            Moving::Next(move_first) => {
                move_first.discard(book, from.keys)?;
                return Err(Refusal::EmptyMailboxFirst.into());
            }
        }
    }

    let mut known = Known::new(from, book);
    let first = match known.ask(|facts| note_input(chain, &coins, cards, fee_rate, facts))? {
        NoteInput::Use(first) => first,
        NoteInput::PayToNotebookFirst(coin) => return Err(Refusal::PayToNotebookFirst(coin).into()),
        NoteInput::EmptyMailboxFirst => return Err(Refusal::EmptyMailboxFirst.into()),
        NoteInput::AddMoneyFirst => return Err(Refusal::AddMoneyFirst.into()),
        NoteInput::NoCoin => return Err(Refusal::NoCoin.into()),
    };
    let (draft, meant) = match new.record {
        RecordAs::Whole => (Draft::card(first, &card)?, Meant::Card(card.card())),
        RecordAs::Hash => (Draft::card_hash(first, &card)?, Meant::CardHash(card.card())),
        RecordAs::HashBehind { text, to } => {
            enough_for_each(to)?;
            let paid = to.iter().map(|to| TxOut { value: to.sats, script_pubkey: to.script.clone() });
            let draft = Draft::public_with_card(first, paid.collect(), text, &card)?;
            (draft, Meant::Public { text, to, behind: Some(MeantBehind::CardHash(card.card())) })
        }
    };
    let finishing = Finishing { from, chain, coins: &coins, cards, tip: from.tip(), fee_rate };
    let ((facts, sees), change) = from.reserving(book, |book, index| {
        let facts = finishing.finish(book, &known.fetched, &draft, &meant, index)?;
        let sees = contacts_see(from, book, &mut known, chain, &card, &facts)?;
        Ok((facts, sees))
    })?;
    let (after, input_waits) = (After::ChainGoesOn, waits(&first));
    let recorded = Some(card.clone());
    let prepared =
        Prepared { facts, change, card: recorded, input_waits, starts_chain, replaces: None, after, stays, of };
    Ok(PreparedCard { prepared, card, sees })
}

/// Whether the own card has to be recorded ([`Which::Again`]) before a private note is written or
/// the card is handed over. `None` also for a notebook that never made one.
///
/// [`write`](crate::notebook_send::write) refuses a private note itself in each of these cases. This
/// says why, and before the note is written.
pub fn record_first<T: Transport>(from: &Writer<'_, T>, book: &Book) -> Result<Option<WhyRecord>, NoCard> {
    let (chain, ..) = from.starts(book)?;
    let found = match present_card(from, book, Which::Again) {
        Ok(found) => found,
        Err(NoCard::NoCardYet) => return Ok(None),
        Err(why) => return Err(why),
    };
    let Some(present) = found else { return Ok(Some(WhyRecord::CannotName)) };
    let mut known = Known::new(from, book);
    if way_from(&mut known, chain, &present)?.is_none() {
        return Ok(Some(WhyRecord::ChainIsNotOpen));
    }
    let lacks_it = book.proof().is_on() && !present.card.has_promise();
    Ok(lacks_it.then_some(WhyRecord::WithoutProof))
}

/// The present own card in the form of 7.7, only when its record is in a block and the mailbox is
/// within reach. A card whose chain has stopped, or that lacks the promise although the sender
/// proof is on, is not handed over: [`NoCard::RecordFirst`].
pub fn hand_over<T: Transport>(from: &Writer<'_, T>, book: &Book) -> Result<HandOver, NoCard> {
    if let Some(why) = record_first(from, book)? {
        return Err(NoCard::RecordFirst(why));
    }
    let present = present_card(from, book, Which::Again)?.ok_or(NoCard::NoCardYet)?;
    let mut still = Vec::new();
    let recorded = from.scan.transactions.get(&present.carrier).ok_or(Refusal::LookAgain)?;
    if recorded.height.is_none() {
        still.push(StillWaits::RecordInABlock);
    }
    match within_reach(book, present.card.number()) {
        Ok(()) => {}
        Err(NoCard::PaymentWaits(index)) => still.push(StillWaits::PaymentInABlock(index)),
        Err(why) => return Err(why),
    }
    if !still.is_empty() {
        return Ok(HandOver::Waits(still));
    }

    let network = from.keys.notebook().network();
    let record = CardRecord::of(&recorded.tx, network).ok_or(NoCard::NotThisCard)?;
    // Read as the contact will read it.
    let file = present.to_file();
    if PlacedCard::from_file(&file, network).as_ref() != Ok(&present) {
        return Err(NoCard::NotThisCard);
    }
    let (form, read) = match record.recorded() {
        Recorded::Card(_) => {
            let pointer = CardPointer { network, txid: present.carrier }.to_text();
            let read = CardPointer::read(&pointer, network).and_then(|pointer| pointer.card_in(&recorded.tx));
            (Form::Pointer(pointer), read)
        }
        Recorded::Hash(_) => {
            let link = present.to_link();
            let read = PlacedCard::from_link(&link, network);
            let read = read.and_then(|read| read.check_carrier(&recorded.tx).map(|()| read));
            (Form::File { link }, read)
        }
    };
    if read.as_ref() != Ok(&present) {
        return Err(NoCard::NotThisCard);
    }
    let made_here = matches!(book.cards().card_of(&record), Some(WrittenCard::MadeHere(_)));
    let row = from.state.notes.iter().find(|row| row.txid == present.carrier).ok_or(Refusal::LookAgain)?;
    let card = &present.card;
    let hash = card.hash(&present.origin);
    Ok(HandOver::Ready(Box::new(ToHandOver {
        form,
        file,
        hash,
        code: short_code_words(&hash),
        number: card.number(),
        name: card.name().to_owned(),
        has_promise: card.has_promise(),
        made_here,
        place: row.place,
    })))
}

fn are_cards_of(own: &OwnCards, keys: &NotebookKeys) -> bool {
    let first = own.card(0, "", false).ok();
    let mailbox = keys.notebook().mailbox(0).ok();
    own.network() == keys.notebook().network()
        && first.zip(mailbox).is_some_and(|(card, mailbox)| card.card().mailbox_script() == mailbox.spk)
}

/// The newest own card with its place, if the list of own cards is known. `None`: there is none
/// for [`Which::Next`], or none that can be named for [`Which::Again`].
fn present_card<T: Transport>(
    from: &Writer<'_, T>,
    book: &Book,
    which: Which,
) -> Result<Option<PlacedCard>, NoCard> {
    match &from.state.cards {
        // While the list is still to be found, a card would go out and not get into the book.
        _ if book.cards_to_find() => return Err(NoCard::CardsNotKnown(CardsNotKnown::LacksOne)),
        CardList::Known | CardList::MadeAgain => {}
        CardList::NotKnown(CardsNotKnown::CannotName) if which == Which::Again => return Ok(None),
        CardList::NotKnown(why) => return Err(NoCard::CardsNotKnown(why.clone())),
    }
    match (book.cards().present(), which) {
        (Present::NoCard(_), Which::Next) => Ok(None),
        (Present::NoCard(_), Which::Again) => Err(NoCard::NoCardYet),
        (Present::NotKnown, _) => Err(NoCard::CardsNotKnown(CardsNotKnown::CannotName)),
        (Present::Card(card), _) => {
            let (card, origin) = (card.card().card().clone(), *card.origin());
            let carrier = book.carrier(&card.hash(&origin)).copied();
            let carrier = carrier.ok_or(NoCard::CardsNotKnown(CardsNotKnown::LacksOne))?;
            Ok(Some(PlacedCard { card, origin, carrier }))
        }
    }
}

/// The number of the card that is recorded again.
fn again(book: &Book, present: Option<PlacedCard>) -> Result<u8, NoCard> {
    let known = book.cards().cards().map(|card| card.card().card().number());
    Ok(match present {
        Some(present) => present.card.number(),
        // The number of the hidden one is not known. A number that no card had yet could not be
        // told from the next one, so it is one that is known.
        None => known.max().unwrap_or(0),
    })
}

fn within_reach(book: &Book, number: u8) -> Result<(), NoCard> {
    match book.addresses().gap_before_card(number) {
        Ok(CardGap::Ready) => Ok(()),
        Ok(CardGap::PayFirst(index)) => Err(NoCard::PayMailboxFirst(index)),
        Ok(CardGap::WaitFor(index)) => Err(NoCard::PaymentWaits(index)),
        Err(why) => Err(StoreError::Addresses(why).into()),
    }
}

/// The steps from the carrier of a card to the newest coin, the carrier first. `None`: the chain
/// that goes on is not that of the card.
fn way_from<T: Transport>(
    known: &mut Known<'_, T>,
    chain: OpenChain,
    card: &PlacedCard,
) -> Result<Option<Vec<Txid>>, Refusal> {
    let OpenChain::At(newest) = chain else { return Ok(None) };
    let steps = known.ask(|facts| Ok(facts.steps_since(Some(&card.origin), &newest)))?;
    Ok(steps.map(|mut steps| {
        steps.reverse();
        steps
    }))
}

/// Asks the contact's own rule: the walk of 9.3 over the own chain, as if all of it and the new
/// transaction were in a block.
fn contacts_see<T: Transport>(
    from: &Writer<'_, T>,
    book: &Book,
    known: &mut Known<'_, T>,
    chain: OpenChain,
    card: &OwnCard,
    facts: &Facts,
) -> Result<ContactsSee, Refusal> {
    let held = match book.cards().present() {
        Present::NoCard(_) => return Ok(ContactsSee::FirstCard),
        Present::NotKnown => return Ok(ContactsSee::NotKnown),
        Present::Card(held) => held,
    };
    let bytes = facts.bytes_to_send().ok_or(Refusal::NotSigned)?;
    let tx = ParsedTx::parse(bytes).map_err(|_| Refusal::NotSigned)?;
    let to = tx.txid();
    let new = PlacedCard { card: card.card().clone(), origin: tx.inputs()[0].spends, carrier: to };
    // The carrier is the first step of the way: a record that was replaced has another id.
    let mut held = PlacedCard { card: held.card().card().clone(), origin: *held.origin(), carrier: [0; 32] };
    let Some(way) = way_from(known, chain, &held)? else {
        return Ok(ContactsSee::Asked(match from.state.goes_on {
            GoesOn::NewChain(WhyNew::Ended) => WhyAsked::ChainEnded,
            _ => WhyAsked::ChainBroken,
        }));
    };
    held.carrier = *way.first().ok_or(Refusal::LookAgain)?;
    let step = |id: &Txid| from.scan.transactions.get(id);
    let next_of = |coin| {
        let spends = |id: &&Txid| step(id).is_some_and(|t| t.tx.inputs()[0].spends == coin);
        way.iter().find(spends).copied().unwrap_or(to)
    };
    let block = Block { hash: [0; 32], height: 1, confirmations: NonZeroU32::MAX };
    let own_chain = ChainSource::named("the own chain");
    let mut saved = None;
    let mut checked;
    let mut rounds = way.len() / STEPS + 1;
    loop {
        let mut next = forward(own_chain, &held, &to, saved);
        checked = loop {
            next = match next {
                Next::Transaction(ask) => {
                    let raw = if *ask.txid() == to { Some(bytes) } else { step(ask.txid()).map(|t| &t.raw[..]) };
                    ask.answer(raw.map_or(Fetched::NoAnswer, Fetched::Raw))
                }
                Next::Spenders(ask) => {
                    let named = [next_of(*ask.coin())];
                    ask.answer(Spenders::Named(&named))
                }
                Next::Block(ask) => ask.answer(InBlock::Yes(block)),
                Next::Done(checked) => break checked,
            };
        };
        if checked.end() != WalkEnd::NotChecked || rounds == 0 {
            break;
        }
        rounds -= 1;
        saved = checked.into_saved();
    }
    if !checked.end().proves(&to) {
        return Err(Refusal::LookAgain);
    }
    let walk = checked.walk();
    let by_itself = taken_over(&held, &walk)?.last() == Some(&new);
    Ok(match judge(&held, &new, &walk)? {
        // Taken over as well, with its later record, and for the person it is the same card.
        Judged::Takes(_) if new.card == held.card => ContactsSee::NothingNew,
        Judged::Takes(_) => ContactsSee::TakesItsPlace { when_handed_over: !by_itself },
        Judged::Same => ContactsSee::NothingNew,
        Judged::Asks { why, .. } => ContactsSee::Asked(why),
        Judged::Unfinished(_) => return Err(Refusal::LookAgain),
    })
}

// --- a card of somebody else: what goes in ---

/// Who looks at a card, with all that is held.
pub struct Reader<'a, T: Transport> {
    pub net: &'a ChainClient<T>,
    pub keys: &'a NotebookKeys,
    pub own: &'a OwnCards,
    /// The last scan of the notebook: it has the addresses of it that were ever asked for.
    pub scan: &'a NotebookScan,
    /// [`Book::addresses`] as it is now: it can have given one since that scan.
    pub addresses: &'a AddressBook,
    pub contacts: &'a [Contact],
    pub others: OtherNotebooks<'a>,
}

/// Whether a card has a key or an address of ANOTHER notebook of the same phrase
/// ([`has_part_of`]). For a contact it is then as wrong as one with something of this notebook. It
/// is asked during a look at the server, so its owner may not hold a lock meanwhile that it needs.
pub type OtherNotebooks<'a> = &'a dyn Fn(&Card) -> bool;

/// Whether a card has a key or an address of this notebook.
pub fn has_part_of(
    keys: &NotebookKeys,
    own: &OwnCards,
    scan: &NotebookScan,
    addresses: &AddressBook,
    card: &Card,
) -> Result<bool, crate::Error> {
    Ok(Checks::new(keys, own, scan, addresses, &[], &|_| false)?.is_ours(card))
}

/// A card as it came.
#[derive(Clone, Copy)]
pub enum Given<'a> {
    /// A pointer or a link: pasted, or from a QR code.
    Text(&'a str),
    File(&'a [u8]),
    /// The transaction that a private note names for its sender's card (8.5).
    Transaction(Txid),
    /// The whole card out of a private note (8.5), or one of [`card_behind`].
    Card(&'a PlacedCard),
}

/// Whom the person wants to put the card to. The number is that of a [`Contact`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum For {
    /// Nobody has this number yet.
    NewContact(u32),
    Contact(u32),
}

/// How far the chains of contacts were walked: a check that stops after 200 steps goes on from
/// there the next time. In memory only, for one notebook, and dropped at the lock. What another
/// server said does not count. No `Debug`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<app_core::notebook_cards::CardWalks>();
/// ```
#[derive(Default)]
pub struct CardWalks(BTreeMap<(CardHash, Txid), Saved>);

// --- a card of somebody else: what comes out ---

/// What becomes of a card that passed every check, and is in a block. `Debug` shows no card.
pub enum Looked {
    /// A card of this notebook itself.
    YourOwn,
    /// A contact has this card. `in_use`: it is the newest one; otherwise it was replaced, and
    /// nothing goes back to it.
    AlreadyHeld { contact: u32, in_use: bool },
    /// It is not for whom it was given: it has a key of a card of this contact, or it is on this
    /// contact's chain as the one after it. If it were put to somebody else, neither could be
    /// told from the other.
    ///
    /// Anybody can copy the mailbox or a key of a card. So the screen says that one of the two has
    /// copied the other, never which, and offers to remove this contact: then the card is looked
    /// at again.
    OfContact(u32),
    /// The next card of the contact, by 7.6 or 7.8. Nobody is asked.
    Takes(Takes),
    /// A stranger's card: the person decides, after comparing the code.
    Asks(Box<Asks>),
}

impl core::fmt::Debug for Looked {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Looked::YourOwn => f.write_str("YourOwn"),
            Looked::AlreadyHeld { contact, in_use } => write!(f, "AlreadyHeld({contact}, {in_use})"),
            Looked::OfContact(contact) => write!(f, "OfContact({contact})"),
            Looked::Takes(takes) => takes.fmt(f),
            Looked::Asks(asks) => asks.fmt(f),
        }
    }
}

/// The contacts as they were when a card was judged.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Seen(Vec<SeenContact>);

#[derive(Clone, PartialEq, Eq)]
struct SeenContact {
    number: u32,
    cards: Vec<(CardHash, Txid)>,
    stopped: bool,
    over: Option<Over>,
    not_recorded: bool,
}

impl Seen {
    pub(crate) fn of(contacts: &[Contact]) -> Self {
        let seen = |contact: &Contact| SeenContact {
            number: contact.number,
            cards: contact.cards.iter().map(|held| hash_and_place(&held.card)).collect(),
            stopped: contact.trust.stopped,
            over: contact.trust.over,
            not_recorded: contact.trust.not_recorded,
        };
        Seen(contacts.iter().map(seen).collect())
    }
}

fn hash_and_place(card: &PlacedCard) -> (CardHash, Txid) {
    (card.card.hash(&card.origin), card.carrier)
}

/// The contacts have changed since the card was looked at: it is looked at again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Late;

impl core::fmt::Display for Late {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("the contacts have changed since the card was looked at")
    }
}

impl std::error::Error for Late {}

/// Cards that a contact gets without asking. The name that is stored for the contact and
/// "compared" stay. Another name on the card is a proposal, shown beside the stored one.
pub struct Takes {
    contact: u32,
    cards: Vec<PlacedCard>,
    /// The one after these was not accepted.
    stops: bool,
    /// The chain is over after these.
    over: Option<Over>,
    /// Whether the transaction of the card has it, if a server said so.
    is_there: Option<bool>,
    of: Seen,
}

impl core::fmt::Debug for Takes {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Takes({} for {})", self.cards.len(), self.contact)
    }
}

impl Takes {
    pub fn contact(&self) -> u32 {
        self.contact
    }

    /// In order. The last one is the newest. There can be none: then [`Self::put`] only remembers
    /// that the next one was not accepted, that the chain is over, or whether the card is there.
    pub fn cards(&self) -> &[PlacedCard] {
        &self.cards
    }

    pub fn put(self, contacts: &mut [Contact]) -> Result<(), Late> {
        let contact = same_as_before(contacts, &self.of, self.contact)?;
        contact.take(self.cards, self.stops, self.over, self.is_there);
        Ok(())
    }
}

fn same_as_before<'c>(contacts: &'c mut [Contact], of: &Seen, number: u32) -> Result<&'c mut Contact, Late> {
    if Seen::of(contacts) != *of {
        return Err(Late);
    }
    contacts.iter_mut().find(|contact| contact.number == number).ok_or(Late)
}

/// A card that only a person can accept. It says nothing of whose it is.
///
/// Only [`look_at_card`] makes one, so this compiles:
///
/// ```
/// use app_core::{notebook_cards::{Asks, Late}, notebook_state::Contact};
/// fn yes(asks: Asks, contacts: &mut Vec<Contact>) -> Result<(), Late> {
///     asks.by_hand(contacts)
/// }
/// ```
///
/// and this does not: a card that nobody checked, or that waits.
///
/// ```compile_fail,E0451
/// use app_core::notebook_cards::Asks;
/// use notes_core::note_format::contact::PlacedCard;
/// fn unchecked(card: PlacedCard) -> Asks {
///     Asks { whose: todo!(), card, before: vec![], why: todo!(), same_keys: true, of: todo!() }
/// }
/// ```
pub struct Asks {
    whose: For,
    card: PlacedCard,
    /// What the old chain brought before that, without asking.
    before: Vec<PlacedCard>,
    why: WhyAsked,
    same_keys: bool,
    of: Seen,
}

impl core::fmt::Debug for Asks {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Asks({:?}, {:?})", self.whose, self.why)
    }
}

impl Asks {
    pub fn whose(&self) -> For {
        self.whose
    }

    /// Its name is what somebody typed.
    pub fn card(&self) -> &Card {
        &self.card.card
    }

    /// The one whose code [`Self::code`] is, for [`Contact::code_was_compared`].
    pub fn card_hash(&self) -> CardHash {
        self.card.card.hash(&self.card.origin)
    }

    /// The card code, all eight words, to be compared in person or by phone (7.5).
    pub fn code(&self) -> [&'static str; 8] {
        short_code_words(&self.card_hash())
    }

    pub fn why(&self) -> WhyAsked {
        self.why
    }

    /// It has the keys and the mailbox of the card that the contact has. That is NO reason to skip
    /// the code: everybody can record a card that is public on a chain of their own, and public
    /// notes of that chain would then show as those of the contact.
    pub fn same_keys(&self) -> bool {
        self.same_keys
    }

    /// The person said yes. The contact counts as not compared until the code was compared, also
    /// if an earlier card was. The card in use can be accepted once more, when its chain counted as
    /// over: it is there once all the same.
    pub fn by_hand(self, contacts: &mut Vec<Contact>) -> Result<(), Late> {
        let new = HeldCard { card: self.card, by_hand: true };
        let trust = Trust::default();
        match self.whose {
            For::Contact(number) => {
                let contact = same_as_before(contacts, &self.of, number)?;
                contact.take(self.before, false, None, None);
                match contact.cards.last_mut().filter(|in_use| in_use.card == new.card) {
                    Some(in_use) => in_use.by_hand = true,
                    None => contact.cards.push(new),
                }
                contact.trust = trust;
            }
            For::NewContact(number) => {
                if Seen::of(contacts) != self.of {
                    return Err(Late);
                }
                contacts.push(Contact { number, cards: vec![new], trust });
            }
        }
        Ok(())
    }
}

// --- what every card has to pass ---

/// Why a card that a chain has as the next one of a contact is not taken over without asking
/// (7.6). `Debug` shows no card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotTaken {
    /// It is a card of this notebook, or has an address or a key of it, or of another own one.
    Ours,
    /// It has a key or the mailbox of a card of this contact, or of the next one on this contact's
    /// chain, also if that one was refused. The screen says and offers the same as for
    /// [`Looked::OfContact`].
    OfContact(u32),
    /// A card that this contact has, or gets now, names the same one as its next. One of the two has
    /// copied it, and it cannot be told which.
    NamedBy(u32),
    /// It has a key or the mailbox of another card that this contact had.
    OldKeys,
    /// One was not accepted before. A person accepts the next one by hand.
    StoppedBefore,
}

/// What each card has to pass against all else that the reader knows, whether a person hands it
/// over or a chain brings it.
pub(crate) struct Checks<'a> {
    own: &'a OwnCards,
    scan: &'a NotebookScan,
    /// Own addresses that the scan does not have: some can have been given since.
    newer: BTreeSet<Vec<u8>>,
    pub(crate) contacts: &'a [Contact],
    others: OtherNotebooks<'a>,
}

impl<'a> Checks<'a> {
    /// All of one notebook.
    pub(crate) fn new(
        keys: &NotebookKeys,
        own: &'a OwnCards,
        scan: &'a NotebookScan,
        addresses: &AddressBook,
        contacts: &'a [Contact],
        others: OtherNotebooks<'a>,
    ) -> Result<Self, crate::Error> {
        Ok(Checks { own, scan, newer: scan.not_asked(addresses, keys.notebook())?, contacts, others })
    }

    fn is_ours(&self, card: &Card) -> bool {
        let mailbox = card.mailbox_script();
        self.own.shares_a_key(card) || self.scan.is_own(&mailbox) || self.newer.contains(&mailbox) || (self.others)(card)
    }

    /// Another contact than `whose` who has or had a card with a key of this one.
    fn holder(&self, card: &Card, whose: u32) -> Option<u32> {
        let has_it = |contact: &&Contact| {
            contact.number != whose && contact.cards.iter().any(|held| share_a_key(&held.card.card, card))
        };
        self.contacts.iter().find(has_it).map(|contact| contact.number)
    }

    /// The newest cards of all other contacts than `whose` that say that this one comes next.
    /// Everybody can copy that, so only the chain of each says whether it is so.
    fn namers(&self, card: &Card, whose: u32) -> BTreeMap<u32, &PlacedCard> {
        let others = self.contacts.iter().filter(|contact| contact.number != whose);
        let newest = others.filter_map(|contact| Some((contact.number, &contact.cards.last()?.card)));
        newest.filter(|(_, held)| card.follows(&held.card)).collect()
    }

    /// The first new card of the contact at `of` that fails. `found` has the new cards of each
    /// contact, and `gets` how many of them it gets. Without a why: the chain counts as over, and no
    /// card of it was judged.
    fn first_not_taken(
        &self,
        of: usize,
        found: &[&mut Vec<PlacedCard>],
        gets: &[usize],
        asked: Option<u32>,
    ) -> Option<(usize, Option<NotTaken>)> {
        let (contact, new) = (&self.contacts[of], &found[of]);
        if contact.trust.stopped && !new.is_empty() {
            return Some((0, Some(NotTaken::StoppedBefore)));
        }
        if contact.trust.over.is_some() && asked != Some(contact.number) && !new.is_empty() {
            return Some((0, None));
        }
        // The smallest number: the order of the contacts decides nothing.
        let other = |is_it: &dyn Fn(usize) -> bool| {
            let others = (0..found.len()).filter(|at| *at != of && is_it(*at));
            others.map(|at| self.contacts[at].number).min()
        };
        let why = |(at, new_one): (usize, &PlacedCard)| {
            let card = &new_one.card;
            let before = contact.cards.iter().map(|held| &held.card).chain(&new[..at]).map(|before| &before.card);
            let names_it = |other: usize| {
                let newest = self.contacts[other].cards.last().map(|held| &held.card);
                newest.into_iter().chain(&found[other][..gets[other]]).any(|theirs| card.follows(&theirs.card))
            };
            // Also the one that the other did not get: whose keys they are is not known.
            let has_it = |other: usize| {
                let held = self.contacts[other].cards.iter().map(|held| &held.card);
                held.chain(found[other].iter().take(gets[other] + 1)).any(|theirs| share_a_key(&theirs.card, card))
            };
            Some((at, Some(match () {
                () if self.is_ours(card) => NotTaken::Ours,
                () if before.clone().any(|before| share_a_key(before, card) && !is_the_same(before, card)) => {
                    NotTaken::OldKeys
                }
                // The card in use with the promise (7.8) brings no other key, so nobody can have
                // copied it into the place of another one.
                () if before.clone().next_back().is_some_and(|now| is_the_same(now, card)) => return None,
                () => match (other(&names_it), other(&has_it)) {
                    (Some(other), _) => NotTaken::NamedBy(other),
                    (None, Some(other)) => NotTaken::OfContact(other),
                    (None, None) => return None,
                },
            })))
        };
        new.iter().enumerate().find_map(why)
    }

    /// Takes away what fails, and all after it, and says why. `found` has the new cards of each
    /// contact, in the order of the contacts, which decides nothing.
    ///
    /// What one gets depends on what the others get. So each is checked against the most that the
    /// others can get, then against what they surely get, until that changes nothing. Where two
    /// stand in each other's way, neither gets the card.
    ///
    /// A chain that counts as over gives nothing without asking. `asked`: the contact about whose card
    /// a person is asked now.
    pub(crate) fn cut_all(&self, mut found: Vec<&mut Vec<PlacedCard>>, asked: Option<u32>) -> Vec<Option<NotTaken>> {
        let round = |gets: &[usize]| -> Vec<_> {
            (0..found.len()).map(|of| self.first_not_taken(of, &found, gets, asked)).collect()
        };
        let ends = |failed: &[Option<(usize, Option<NotTaken>)>]| -> Vec<usize> {
            failed.iter().zip(&found).map(|(failed, new)| failed.map_or(new.len(), |(at, _)| at)).collect()
        };
        let mut most = ends(&vec![None; found.len()]);
        let failed = loop {
            let failed = round(&most);
            let next = ends(&round(&ends(&failed)));
            if next == most {
                break failed;
            }
            most = next;
        };
        let ends = ends(&failed);
        found.iter_mut().zip(ends).for_each(|(new, end)| new.truncate(end));
        failed.into_iter().map(|failed| failed?.1).collect()
    }
}

/// What the reader remembers of a contact beside the cards. In a saved form, what is missing or
/// cannot be read means not compared. No `Debug`.
///
/// ```compile_fail,E0451
/// use app_core::notebook_cards::Trust;
/// let _ = Trust { compared: Some([1; 32]), ..Trust::default() };
/// ```
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Trust {
    /// The card whose code was compared.
    compared: Option<CardHash>,
    /// The next card was not accepted, so none is taken over without asking until a person
    /// accepts one by hand: the reason may be gone the next time, and the card is the same.
    stopped: bool,
    /// A server showed that the chain of the card in use is over. No later answer takes that back,
    /// only a card that a person accepts by hand: another server, or the same one later, may say
    /// nothing of it.
    over: Option<Over>,
    /// The transaction of the card in use does not have it, by the last server that could say. One that
    /// has it takes that back: the block can have gone and come again. No answer does not.
    not_recorded: bool,
}

/// How the chain of a contact came to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    Broken,
    Ended,
}

impl Over {
    pub(crate) fn of(chain: ContactChain) -> Option<Self> {
        match chain {
            ContactChain::Broken => Some(Over::Broken),
            ContactChain::Ended => Some(Over::Ended),
            ContactChain::Checked
            | ContactChain::Waiting
            | ContactChain::NotChecked
            | ContactChain::NotRecorded
            | ContactChain::ServerContradictsItself => None,
        }
    }

    fn why_asked(self) -> WhyAsked {
        match self {
            Over::Broken => WhyAsked::ChainBroken,
            Over::Ended => WhyAsked::ChainEnded,
        }
    }
}

/// Whether the transaction of the card has it. `None`: no server said.
pub fn card_is_there(chain: ContactChain) -> Option<bool> {
    match chain {
        ContactChain::NotRecorded => Some(false),
        ContactChain::NotChecked | ContactChain::ServerContradictsItself => None,
        ContactChain::Checked | ContactChain::Waiting | ContactChain::Broken | ContactChain::Ended => Some(true),
    }
}

impl serde::Serialize for Trust {
    fn serialize<S: serde::Serializer>(&self, to: S) -> Result<S::Ok, S::Error> {
        let compared = self.compared.map(hex::encode);
        let over = self.over.map(|over| match over {
            Over::Broken => "broken",
            Over::Ended => "ended",
        });
        serde_json::json!({"compared": compared, "stopped": self.stopped, "over": over, "not_recorded": self.not_recorded}).serialize(to)
    }
}

impl<'de> serde::Deserialize<'de> for Trust {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let saved = serde_json::Value::deserialize(from)?;
        let compared = saved.get("compared").and_then(|hash| hex::decode(hash.as_str()?).ok()?.try_into().ok());
        let is_set = |name| !matches!(saved.get(name), None | Some(serde_json::Value::Bool(false)));
        let (stopped, not_recorded) = (is_set("stopped"), is_set("not_recorded"));
        let over = match saved.get("over") {
            None | Some(serde_json::Value::Null) => None,
            Some(over) if over == "ended" => Some(Over::Ended),
            Some(_) => Some(Over::Broken),
        };
        Ok(Trust { compared, stopped, over, not_recorded })
    }
}

impl Contact {
    /// Whether the person compared the code of a card of this contact, and all since came without
    /// asking. A card by hand is another person's until its own code is compared.
    pub fn is_compared(&self) -> bool {
        let since = self.cards.iter().rposition(|held| held.by_hand).unwrap_or(0);
        let hash = |held: &HeldCard| Some(held.card.card.hash(&held.card.origin));
        self.trust.compared.is_some() && self.cards[since..].iter().any(|held| hash(held) == self.trust.compared)
    }

    /// The person compared all eight words. `card` is the one whose code was on the screen: if it
    /// is not the one in use any more, nothing is remembered.
    pub fn code_was_compared(&mut self, card: &CardHash) -> Result<(), Late> {
        let in_use = self.cards.last().ok_or(Late)?;
        if in_use.card.card.hash(&in_use.card.origin) != *card {
            return Err(Late);
        }
        self.trust.compared = Some(*card);
        Ok(())
    }

    /// The next card of this contact was not accepted: the screen keeps saying so.
    pub fn is_stopped(&self) -> bool {
        self.trust.stopped
    }

    /// The chain of the card in use is over: no private note is sealed for that card, until a person
    /// accepts one by hand.
    pub fn chain_is_over(&self) -> Option<Over> {
        self.trust.over
    }

    /// A server showed it. For a caller who could not save it at once: [`NotebookState::take_over`]
    /// does it for a refresh.
    pub fn set_over(&mut self, over: Over) {
        self.trust.over = Some(over);
    }

    /// The transaction of the card in use does not have it: no private note is sealed for that card,
    /// until a server shows it there, or a person accepts one by hand.
    pub fn is_not_recorded(&self) -> bool {
        self.trust.not_recorded
    }

    /// As [`Self::set_over`].
    pub fn set_not_recorded(&mut self) {
        self.trust.not_recorded = true;
    }

    fn take(&mut self, cards: Vec<PlacedCard>, stops: bool, over: Option<Over>, is_there: Option<bool>) {
        self.cards.extend(cards.into_iter().map(|card| HeldCard { card, by_hand: false }));
        self.trust.stopped |= stops;
        self.trust.over = over.or(self.trust.over);
        self.trust.not_recorded = is_there.map_or(self.trust.not_recorded, |is_there| !is_there);
    }
}

impl NotebookState {
    /// Whether these are the contacts that it was made with. What it says of others is old.
    pub fn is_of(&self, contacts: &[Contact]) -> bool {
        Seen::of(contacts) == self.of
    }

    /// Puts to all contacts what the refresh took over for them, and remembers whose next card was
    /// not accepted, whose chain is over, and whose card its transaction does not have. They have to be as they were then.
    pub fn take_over(&self, contacts: &mut [Contact]) -> Result<(), Late> {
        if !self.is_of(contacts) {
            return Err(Late);
        }
        for (contact, found) in contacts.iter_mut().zip(&self.contacts) {
            // Of an earlier card's chain only a card that is taken over says that it is there.
            let stays_gone = found.in_use_is_gone && found.taken.is_empty();
            let is_there = if stays_gone { Some(false) } else { card_is_there(found.chain) };
            contact.take(found.taken.clone(), found.not_taken.is_some(), Over::of(found.chain), is_there);
        }
        Ok(())
    }
}

/// Why there is no card. Nothing of it is kept. It holds no part of the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotAccepted {
    /// It fails a check of 7.4 or 7.7. It will never be accepted.
    Refused(HandOverError),
    /// Its transaction is not signed by who had the coin, or not in the way of 9.2. The server can
    /// have changed that.
    NotSigned,
    /// It names an address of this notebook as its mailbox, or has a key of it, and it is not a
    /// card of it. Or it has something of another own notebook.
    OwnMailbox,
    /// There is no answer yet: the same card is looked at again later.
    Unfinished(Unfinished),
    /// The number is not that of a contact, or that of one for [`For::NewContact`].
    Number,
    /// The cards and the keys are not of one notebook, or an error of the program.
    MixedUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unfinished {
    /// The server has no such transaction.
    NotFound,
    NoAnswer,
    /// The server gave another transaction than it was asked for.
    WrongAnswer,
    /// The transaction with the card is in no block.
    WaitsForABlock,
    /// The chain of the card before was not checked to its end: ask again, it goes on from there.
    ChainNotChecked,
    /// The next step of that chain is in no block.
    ChainWaits,
    /// The server's answers do not fit together. Nothing of them is kept.
    ServerContradictsItself,
}

impl core::fmt::Display for NotAccepted {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            NotAccepted::Refused(why) => return why.fmt(f),
            NotAccepted::NotSigned => "the transaction of the card is not signed as it has to be",
            NotAccepted::OwnMailbox => "the card names an address of this notebook",
            NotAccepted::Unfinished(Unfinished::WaitsForABlock) => "the card is not in a block yet",
            NotAccepted::Unfinished(Unfinished::ServerContradictsItself) => {
                "the answers of the server do not fit together"
            }
            NotAccepted::Unfinished(_) => "the card could not be checked yet",
            NotAccepted::Number => "no such contact",
            NotAccepted::MixedUp => "the parts are not of one notebook",
        })
    }
}

impl std::error::Error for NotAccepted {}

impl From<BuildError> for NotAccepted {
    fn from(_: BuildError) -> Self {
        NotAccepted::MixedUp
    }
}

impl From<Unfinished> for NotAccepted {
    fn from(why: Unfinished) -> Self {
        NotAccepted::Unfinished(why)
    }
}

// --- a card of somebody else ---

/// The card itself, to name it while it waits for a block. Nothing of it was checked but that a pointer
/// leads to it: [`look_at_card`] does that. A card that came whole asks no server.
pub fn card_given<T: Transport>(
    net: &ChainClient<T>,
    network: notes_core::Network,
    given: Given<'_>,
) -> Result<PlacedCard, NotAccepted> {
    read_given(&mut Answers::new(net), network, given)
}

fn read_given<T: Transport>(
    answers: &mut Answers<'_, T>,
    network: notes_core::Network,
    given: Given<'_>,
) -> Result<PlacedCard, NotAccepted> {
    let by_transaction = |answers: &mut Answers<'_, T>, pointer: CardPointer| {
        let tx = transaction(answers, &pointer.txid)?;
        pointer.card_in(&tx).map_err(NotAccepted::Refused)
    };
    match given {
        Given::Text(text) => match CardPointer::read(text, network) {
            Ok(pointer) => by_transaction(answers, pointer),
            Err(HandOverError::Unreadable) => PlacedCard::from_link(text, network).map_err(NotAccepted::Refused),
            Err(why) => Err(NotAccepted::Refused(why)),
        },
        Given::File(file) => PlacedCard::from_file(file, network).map_err(NotAccepted::Refused),
        Given::Transaction(txid) => by_transaction(answers, CardPointer { network, txid }),
        Given::Card(card) if card.card.network() != network => {
            Err(NotAccepted::Refused(HandOverError::Card(CardError::OtherNetwork)))
        }
        Given::Card(card) => Ok(card.clone()),
    }
}

/// Looks at a card that was handed over, and says what becomes of it. Nothing is stored.
///
/// The transaction of the card has to be there, to carry this card in a record that counts, to be
/// signed, and to be in a block, also for a new contact (7.7 would let one write before that).
/// For a contact who has a card the chain is walked from there to the new one, at most 200 steps
/// each time: after [`Unfinished::ChainNotChecked`] the same question goes on.
pub fn look_at_card<T: Transport>(
    reader: &Reader<'_, T>,
    walks: &mut CardWalks,
    given: Given<'_>,
    whose: For,
) -> Result<Looked, NotAccepted> {
    let network = reader.keys.notebook().network();
    let (source, checks) = (reader.net.source(), reader.checks()?);
    let contact = |number| reader.contacts.iter().find(|contact| contact.number == number);
    let held = match whose {
        For::NewContact(number) if contact(number).is_some() => return Err(NotAccepted::Number),
        For::NewContact(_) => None,
        For::Contact(number) => {
            let contact = contact(number).ok_or(NotAccepted::Number)?;
            Some((contact, &contact.cards.last().ok_or(NotAccepted::Number)?.card))
        }
    };
    let mut answers = Answers::new(reader.net);
    let new = read_given(&mut answers, network, given)?;

    if reader.own.recognise(&new.card).is_some() {
        return Ok(Looked::YourOwn);
    }
    if checks.is_ours(&new.card) {
        return Err(NotAccepted::OwnMailbox);
    }
    for contact in reader.contacts {
        if let Some(at) = contact.cards.iter().position(|held| held.card == new) {
            let in_use = at + 1 == contact.cards.len();
            let again = in_use && whose == For::Contact(contact.number) && contact.trust.over.is_some();
            if !again {
                return Ok(Looked::AlreadyHeld { contact: contact.number, in_use });
            }
        }
    }
    is_recorded(&mut answers, source, &new)?;
    let (For::NewContact(number) | For::Contact(number)) = whose;
    if let Some(other) = checks.holder(&new.card, number) {
        return Ok(Looked::OfContact(other));
    }
    let is_in_use = held.is_some_and(|(_, held)| is_the_same(&held.card, &new.card));
    let namers = if is_in_use { BTreeMap::new() } else { checks.namers(&new.card, number) };
    // It is the card of the one whose chain has it. Everybody can name it.
    let mut no_answer = None;
    for (other, theirs) in &namers {
        let checked = walks.walk(&mut answers, source, theirs, &new.carrier);
        let end = checked.end();
        walks.keep(theirs, checked);
        no_answer = no_answer.or(match end {
            end if end.proves(&new.carrier) => return Ok(Looked::OfContact(*other)),
            WalkEnd::NotChecked => Some(Unfinished::ChainNotChecked),
            WalkEnd::SourceContradictsItself => Some(Unfinished::ServerContradictsItself),
            // Also a chain whose next step waits: the card is in a block, so it is not after that
            // step. Else a contact who only names the card could hold it up for ever.
            _ => None,
        });
    }
    if let Some(why) = no_answer {
        return Err(why.into());
    }

    let of = Seen::of(reader.contacts);
    let Some((contact, held)) = held else {
        let named_by = namers.keys().next();
        let why = named_by.map_or(WhyAsked::NewContact, |other| WhyAsked::NotTaken(NotTaken::NamedBy(*other)));
        let before = Vec::new();
        return Ok(Looked::Asks(Box::new(Asks { whose, card: new, before, why, same_keys: false, of })));
    };
    // The chain counted as over: then nothing is taken over from it without asking, here as in a
    // refresh ([`Checks::cut_all`]).
    let over = contact.trust.over;
    if let (Some(over), true) = (over, *held == new) {
        // The card in use once more. Not while its chain is over: the next refresh would only say so again.
        return match chain_to_its_end(walks, &mut answers, source, held) {
            WalkEnd::Proven(_) | WalkEnd::NotProven => {
                let (before, why) = (Vec::new(), over.why_asked());
                Ok(Looked::Asks(Box::new(Asks { whose, card: new, before, why, same_keys: true, of })))
            }
            WalkEnd::ChainBroken | WalkEnd::ChainEnded => Ok(Looked::AlreadyHeld { contact: number, in_use: true }),
            WalkEnd::WaitingForConfirmation => Err(Unfinished::ChainWaits.into()),
            WalkEnd::NotChecked => Err(Unfinished::ChainNotChecked.into()),
            WalkEnd::SourceContradictsItself => Err(Unfinished::ServerContradictsItself.into()),
        };
    }
    let checked = walks.walk(&mut answers, source, held, &new.carrier);
    let judged = judge(held, &new, &checked.walk());
    walks.keep(held, checked);
    let (why, mut before) = match (judged?, over) {
        (Judged::Unfinished(why), _) => return Err(why.into()),
        (Judged::Same, None) => return Ok(Looked::AlreadyHeld { contact: number, in_use: true }),
        (Judged::Same, Some(over)) => (Some(over.why_asked()), Vec::new()),
        (Judged::Takes(cards), over) => (over.map(Over::why_asked), cards),
        (Judged::Asks { why, before }, _) => (Some(why), before),
    };
    let why = match (why, cut_beside_others(&checks, source, walks, &mut answers, number, &mut before, Some(number))) {
        (None, None) => return Ok(Looked::Takes(Takes { contact: number, cards: before, stops: false, over: None, is_there: Some(true), of })),
        (_, Some(why)) => WhyAsked::NotTaken(why),
        (Some(why), None) => why,
    };
    before.pop_if(|last| *last == new); // it comes after these, by hand
    let same_keys = same_keys(&held.card, &new.card);
    Ok(Looked::Asks(Box::new(Asks { whose, card: new, before, why, same_keys, of })))
}

/// The walk of [`follow_contact`]: no step can be the transaction before the card, so it goes to the
/// end of the chain.
fn chain_to_its_end<T: Transport>(
    walks: &mut CardWalks,
    answers: &mut Answers<'_, T>,
    source: ChainSource,
    held: &PlacedCard,
) -> WalkEnd {
    let checked = walks.walk(answers, source, held, &split_outpoint(&held.origin).0);
    let end = checked.end();
    walks.keep(held, checked);
    end
}

impl<T: Transport> Reader<'_, T> {
    /// Also whether all of it is of one notebook.
    fn checks(&self) -> Result<Checks<'_>, NotAccepted> {
        let notebook = self.keys.notebook();
        let are_of = |scan: bool, book: bool| scan && book && are_cards_of(self.own, self.keys);
        match (self.scan.is_of(notebook), self.addresses.is_of(notebook)) {
            (Ok(scan), Ok(book)) if are_of(scan, book) => {}
            _ => return Err(NotAccepted::MixedUp),
        }
        Checks::new(self.keys, self.own, self.scan, self.addresses, self.contacts, self.others).map_err(|_| NotAccepted::MixedUp)
    }
}

/// [`Checks::cut_all`] for the new cards of one contact, beside those that the chains of all other
/// contacts have by now. It is remembered how far each was walked. One that gives no answer holds
/// nobody up, as in a refresh.
fn cut_beside_others<T: Transport>(
    checks: &Checks<'_>,
    source: ChainSource,
    walks: &mut CardWalks,
    answers: &mut Answers<'_, T>,
    number: u32,
    new: &mut Vec<PlacedCard>,
    asked: Option<u32>,
) -> Option<NotTaken> {
    if new.is_empty() {
        return None;
    }
    let mut chain_has = |contact: &Contact| {
        let held = &contact.cards.last()?.card;
        let checked = walks.walk(answers, source, held, &split_outpoint(&held.origin).0);
        let theirs = taken_over(held, &checked.walk()).ok();
        walks.keep(held, checked);
        theirs
    };
    let mut all: Vec<Vec<PlacedCard>> = checks.contacts.iter().map(|contact| match contact.number {
        of if of == number => std::mem::take(new),
        _ => chain_has(contact).unwrap_or_default(),
    }).collect();
    let refused = checks.cut_all(all.iter_mut().collect(), asked);
    let of = checks.contacts.iter().position(|contact| contact.number == number)?;
    *new = all.swap_remove(of);
    refused[of]
}

/// What a look along the chain of a contact found.
#[derive(Debug)]
pub struct Followed {
    pub chain: ContactChain,
    /// The cards that came since. `None`: none, or the chain is not checked to its end yet. It is
    /// put to the contact also when it has no card: a refusal is remembered, that the chain is over, and
    /// that the transaction of the card does not have it.
    pub takes: Option<Takes>,
    /// Why the card after these was not taken over: "the next card of this contact was not
    /// accepted".
    pub not_taken: Option<NotTaken>,
}

/// Walks the chain of a contact from the newest card to its end, for cards that are taken over
/// without asking (7.6, 7.8). At most 200 steps; after [`ContactChain::NotChecked`] the same
/// question goes on from there, and until it has an answer no card is given.
///
/// When there is a new card, the chains of all other contacts are walked too, for what they would
/// get: the answer is the one that a refresh gives. Only a refresh also looks from an earlier card
/// when the transaction of the newest one is gone.
pub fn follow_contact<T: Transport>(
    reader: &Reader<'_, T>,
    walks: &mut CardWalks,
    contact: u32,
) -> Result<Followed, NotAccepted> {
    let checks = reader.checks()?;
    let found = reader.contacts.iter().find(|c| c.number == contact).ok_or(NotAccepted::Number)?;
    let held = &found.cards.last().ok_or(NotAccepted::Number)?.card;
    let (source, mut answers) = (reader.net.source(), Answers::new(reader.net));
    // No step can be the transaction before the card, so this goes to the end.
    let to = split_outpoint(&held.origin).0;
    let checked = walks.walk(&mut answers, source, held, &to);
    let taken = taken_over(held, &checked.walk());
    let end = checked.end();
    let is_there = walks.keep(held, checked);
    let chain = match end {
        WalkEnd::Proven(_) => ContactChain::Checked,
        // The end of what there is, or the card itself was not found.
        WalkEnd::NotProven if is_there => ContactChain::Checked,
        WalkEnd::NotProven => ContactChain::NotRecorded,
        WalkEnd::WaitingForConfirmation => ContactChain::Waiting,
        WalkEnd::NotChecked => ContactChain::NotChecked,
        WalkEnd::SourceContradictsItself => ContactChain::ServerContradictsItself,
        WalkEnd::ChainBroken => ContactChain::Broken,
        WalkEnd::ChainEnded => ContactChain::Ended,
    };
    let no_answer = matches!(end, WalkEnd::NotChecked | WalkEnd::SourceContradictsItself);
    let mut cards = if no_answer { Vec::new() } else { taken? };
    let not_taken = cut_beside_others(&checks, source, walks, &mut answers, contact, &mut cards, None);
    let stops = not_taken.is_some() && !found.trust.stopped;
    let over = Over::of(chain).filter(|over| found.trust.over != Some(*over));
    let is_there = card_is_there(chain).filter(|is_there| found.trust.not_recorded == *is_there);
    let is_new = stops || over.is_some() || is_there.is_some() || !cards.is_empty();
    let takes = is_new.then(|| Takes { contact, cards, stops, over, is_there, of: Seen::of(reader.contacts) });
    Ok(Followed { chain, takes, not_taken })
}

/// The card behind a note of an unknown sender (9.4). Three answers that are never mixed up. Also
/// the owner of a proven one is a stranger until the code is compared; [`look_at_card`] comes next.
pub enum Behind {
    /// Whoever controls the notebook of this card signed the note (9.3).
    Proven(PlacedCard),
    /// The server led to this card, and nothing proves that the note is on its chain.
    Hint(PlacedCard),
    NotCheckable(WhyNot),
}

impl core::fmt::Debug for Behind {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Behind::Proven(_) => f.write_str("Proven"),
            Behind::Hint(_) => f.write_str("Hint"),
            Behind::NotCheckable(why) => write!(f, "NotCheckable({why:?})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyNot {
    /// A card exists, and only its owner can show it.
    OnlyTheHash,
    /// The chain starts without a card.
    NoCard,
    /// A transaction is missing, or there was no card in 50 steps.
    NotChecked,
}

pub fn card_behind<T: Transport>(
    net: &ChainClient<T>,
    note: &ParsedTx,
    network: notes_core::Network,
) -> Behind {
    let mut answers = Answers::new(net);
    let mut back = backward(note, network);
    let found = loop {
        back = match back {
            Back::Done(hint) => break hint,
            Back::Transaction(ask) => {
                let answer = match answers.raw(&ask.txid()) {
                    Raw::Bytes(raw) => Fetched::Raw(raw),
                    Raw::NotThere => Fetched::NotThere,
                    Raw::NoAnswer => Fetched::NoAnswer,
                };
                ask.answer(answer)
            }
        };
    };
    let card = match found {
        Hint::Found(candidate) => match candidate.strangers_card() {
            Some(card) => card,
            None => return Behind::NotCheckable(WhyNot::OnlyTheHash),
        },
        Hint::StartOfChain => return Behind::NotCheckable(WhyNot::NoCard),
        Hint::NotChecked => return Behind::NotCheckable(WhyNot::NotChecked),
    };
    let checked = answers.walk(net.source(), &card, &note.txid(), None, &mut BTreeSet::new());
    if checked.end().proves(&note.txid()) {
        Behind::Proven(card)
    } else {
        Behind::Hint(card)
    }
}

// --- what they share ---

/// What a new card is to who holds `held`, by the walk from its transaction to that of the new one.
enum Judged {
    /// In order. The held card is the last one after it.
    Takes(Vec<PlacedCard>),
    /// The card held then, recorded once more on its own chain.
    Same,
    Asks { why: WhyAsked, before: Vec<PlacedCard> },
    Unfinished(Unfinished),
}

fn judge(held: &PlacedCard, new: &PlacedCard, walk: &Walk<'_>) -> Result<Judged, BuildError> {
    match walk.end() {
        WalkEnd::SourceContradictsItself => {
            return Ok(Judged::Unfinished(Unfinished::ServerContradictsItself));
        }
        // Also for a card that does not follow the held one: another may come in between.
        WalkEnd::NotChecked => return Ok(Judged::Unfinished(Unfinished::ChainNotChecked)),
        _ => {}
    }
    // Compared first: `replacement` calls a card that is taken over on the way a stranger's.
    let mut taken = taken_over(held, walk)?;
    if taken.last() == Some(new) {
        return Ok(Judged::Takes(taken));
    }
    let is_there = walk.end().proves(&new.carrier);
    let now = taken.last().unwrap_or(held);
    Ok(match replacement(held, new, walk)? {
        Replacement::Replace => {
            taken.push(new.clone());
            Judged::Takes(taken)
        }
        Replacement::WaitingForConfirmation => Judged::Unfinished(Unfinished::ChainWaits),
        Replacement::NotChecked => Judged::Unfinished(Unfinished::ChainNotChecked),
        Replacement::Stranger if is_there && now.card == new.card => {
            if taken.is_empty() { Judged::Same } else { Judged::Takes(taken) }
        }
        Replacement::Stranger => {
            let why = match walk.end() {
                WalkEnd::ChainBroken => WhyAsked::ChainBroken,
                WalkEnd::ChainEnded => WhyAsked::ChainEnded,
                _ if !is_there => WhyAsked::OtherChain,
                _ if now.card.has_promise() && !new.card.has_promise() => WhyAsked::WithoutProof,
                _ => WhyAsked::NotTheNextCard,
            };
            Judged::Asks { why, before: taken }
        }
    })
}

/// Whether notes to both are opened with the same keys and go to the same address.
fn same_keys(a: &Card, b: &Card) -> bool {
    a.receive_key() == b.receive_key() && a.proof_key() == b.proof_key() && a.mailbox_script() == b.mailbox_script()
}

/// Whether it is the same card, with another name or promise at most.
fn is_the_same(a: &Card, b: &Card) -> bool {
    a.number() == b.number() && same_keys(a, b)
}

/// Whether one was made from the other, in part at least.
fn share_a_key(a: &Card, b: &Card) -> bool {
    a.receive_key() == b.receive_key() || a.proof_key() == b.proof_key() || a.mailbox_script() == b.mailbox_script()
}

fn transaction<T: Transport>(answers: &mut Answers<'_, T>, id: &Txid) -> Result<ParsedTx, NotAccepted> {
    let raw = match answers.raw(id) {
        Raw::Bytes(raw) => raw,
        Raw::NotThere => return Err(Unfinished::NotFound.into()),
        Raw::NoAnswer => return Err(Unfinished::NoAnswer.into()),
    };
    // The card is not to blame for what a server makes up.
    let tx = ParsedTx::parse(raw).ok().filter(|tx| tx.txid() == *id);
    tx.ok_or(Unfinished::WrongAnswer.into())
}

/// Steps 1 to 4 of 9.3 for the transaction of a card itself.
fn is_recorded<T: Transport>(
    answers: &mut Answers<'_, T>,
    source: ChainSource,
    card: &PlacedCard,
) -> Result<(), NotAccepted> {
    let tx = transaction(answers, &card.carrier)?;
    card.check_carrier(&tx).map_err(NotAccepted::Refused)?;
    transaction(answers, &split_outpoint(&card.origin).0)?;
    let end = answers.walk(source, card, &card.carrier, None, &mut BTreeSet::new()).end();
    match end {
        _ if end.proves(&card.carrier) => Ok(()),
        WalkEnd::WaitingForConfirmation => Err(Unfinished::WaitsForABlock.into()),
        WalkEnd::NotChecked => Err(Unfinished::NoAnswer.into()),
        WalkEnd::SourceContradictsItself => Err(Unfinished::ServerContradictsItself.into()),
        // All else about it was asked above.
        _ => Err(NotAccepted::NotSigned),
    }
}

impl CardWalks {
    pub fn new() -> Self {
        Self::default()
    }

    /// One check of 9.3, from where the last one stopped.
    fn walk<T: Transport>(
        &mut self,
        answers: &mut Answers<'_, T>,
        source: ChainSource,
        held: &PlacedCard,
        to: &Txid,
    ) -> Checked {
        let saved = self.0.remove(&hash_and_place(held));
        answers.walk(source, held, to, saved, &mut BTreeSet::new())
    }

    /// Whether anything was proven.
    fn keep(&mut self, held: &PlacedCard, checked: Checked) -> bool {
        let saved = checked.into_saved();
        let is_there = saved.is_some();
        self.0.extend(saved.map(|saved| (hash_and_place(held), saved)));
        is_there
    }
}

#[cfg(test)]
#[path = "notebook_cards_tests.rs"]
mod tests;
