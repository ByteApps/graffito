//! What a signed transaction of a [`Notebook`] is, for the confirm screen of the new note
//! format (docs/NOTE-FORMAT.md): typed facts, read from the bytes. The screens add the
//! words. The older notes use [`crate::confirm`].
//!
//! The bytes decide what the transaction is, whom it pays and what it costs. The caller
//! gives [`Lookups`] (what a script or a coin is to this person) and what the person
//! [`Meant`]. That is only compared: every difference is a [`Problem`]. What a caller says
//! of its coins is not believed either. The script of a coin is derived again from the
//! notebook, and the signature commits to its amount (BIP-143), so a wrong amount is a
//! problem and never a wrong fee.
//!
//! What the CALLER does:
//!
//! 1. Make [`Meant`] from what the compose screen showed when the person tapped Send, not
//!    from the transaction or its draft. The one exception is `keeps_chain`, which nobody
//!    chooses.
//! 2. Call [`Signed::read`](crate::notebook_tx::Signed::read) with the [`Unsigned`] that was
//!    signed. [`read`] is the same for bytes from elsewhere; external
//!    signers are not in the first version.
//! 3. Show the [`Facts`], among them ALWAYS [`Facts::fee`] and [`Facts::leaving`], and for
//!    an end what `rest_to` gets: nobody meant these amounts, so no problem names them.
//!    Show the [`Facts::warnings`] too. A problem is an error of the program or of a
//!    signer. It is no question to the person, and nothing is sent in another form
//!    instead (6.4).
//! 4. Send what [`Book::save_send`](crate::notebook_store::Book::save_send) gives for the
//!    facts, and nothing else: no other copy of the bytes, not those that went into step 2. If the bytes are made again (another fee,
//!    another signature), start again at step 1: the id does not cover the signatures.
//!
//! **An outside payer is refused, on purpose.** 4.1 allows inputs and a change of another
//! wallet. The builder makes no such transaction, and here every input that is not a coin
//! of the notebook is a [`Problem::NotOurCoin`].
//!
//! What the bytes do NOT show:
//!
//! - whether a private note brings the recipient a key for later notes (8.10). That stands
//!   inside the sealed part, and this module takes no key, so it is no fact here;
//! - whether what stands where a sealed part belongs is sealed. Only the builder knows, so
//!   [`read`] compares with it: anything else is [`Problem::NotWhatWasBuilt`];
//! - which coin is the newest of the chain (4.1). An [`Unsigned`] does not prove it either:
//!   the builder takes the word of its caller for the newest coin and looks only whether it
//!   lies on an own chain, and `pay_to_notebook` takes any coin. So [`Lookups::chain`] is
//!   asked again. If no chain is open, the builder has looked that input 0 of a note may
//!   start one.

use bitcoin::hashes::Hash;
use bitcoin::secp256k1::{Message, Secp256k1, VerifyOnly};
use bitcoin::sighash::{EcdsaSighashType, SighashCache};
use bitcoin::{Address, Amount, CompressedPublicKey, Script, ScriptBuf, Transaction};
use notes_core::note_format::build::Unsigned;
use notes_core::note_format::card::{Card, CardHash};
use notes_core::note_format::coins::{Coin, OpenChain, Place};
use notes_core::note_format::output::{read_output, DataOutput};
use notes_core::note_format::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use notes_core::note_format::read::{CannotRead, Note};
use notes_core::note_format::record::{Trailer, MARKER};
use notes_core::note_format::shape::{classify, shape, Class, Shape};
use notes_core::note_format::text::clean_text;
use notes_core::note_format::MAX_OUTPUT_BYTES;

use crate::derive::btc_network;
use crate::notebook_account::{Notebook, CHANGE};
use crate::Error;

/// From this fee rate on there is a [`Warning::HighFee`], in sats for 1,000 vB.
/// [judgement: 500 sat/vB is far above usual rates. There was no such limit before.]
pub const HIGH_FEE_PER_KVB: u64 = 500_000;

// --- what the caller gives ---

/// Finds the notebook of a script, and the place in it.
pub type FindOwn<'a> = dyn Fn(&[u8]) -> Option<(&'a Notebook, Place)> + 'a;

/// What scripts and coins are to this person. Nothing here says what the transaction is.
pub struct Lookups<'a> {
    /// The notebook that sends.
    pub notebook: &'a Notebook,
    /// Its coins, at least those that are spent.
    pub coins: &'a [Coin],
    /// The index on the note chain that was reserved for the change; for a replacement
    /// that of the old transaction. `None` for an end.
    pub change_index: Option<u32>,
    /// A transaction by its id, as [`crate::notebook_scan::NotebookScan::transaction`]
    /// has it. One with another id counts as an error, `None` as not known.
    pub transaction: &'a dyn Fn(&Txid) -> Option<&'a ParsedTx>,
    /// The notebook of this person that has a script, and where. The script is derived
    /// again, so a wrong answer is no answer.
    pub own: &'a FindOwn<'a>,
    /// The name of the contact who has a script.
    pub contact: &'a dyn Fn(&[u8]) -> Option<String>,
    /// The newest coin of the notebook's open chain, from
    /// [`notes_core::note_format::coins::newest_coin`] now, not what the builder was given.
    /// For a replacement as if the old transaction had not been made.
    pub chain: OpenChain,
    /// Whether the notebook has an own card or card-hash record (3.3). Without one nobody
    /// follows the chain, and a payment may spend its newest coin without a record (4.6).
    pub has_card: bool,
    /// The height of the newest block. `None`: no warning about the lock time.
    pub tip: Option<u32>,
}

/// Somebody who is to be paid.
#[derive(Clone, PartialEq, Eq)]
pub struct Paid {
    pub script: Vec<u8>,
    pub sats: u64,
}

/// What the person meant to send. It holds text, so it has no `Debug`.
///
/// Recipients stand in the order they were chosen in. It counts for
/// [`Meant::ToContacts`] alone: there the first key in the record is for the first
/// recipient (8.6).
pub enum Meant<'a> {
    /// `behind`: the record after the text.
    Public {
        text: &'a str,
        to: &'a [Paid],
        behind: Option<MeantBehind<'a>>,
    },
    /// A private note, to the mailboxes of these contacts.
    ToContacts { to: &'a [Paid], password: bool },
    /// A private note that only the owner can read.
    Myself { password: bool },
    /// The card itself, for everybody to read.
    Card(&'a Card),
    /// Only the hash of the card.
    CardHash(&'a Card),
    /// Without a text. Nobody in `to`: coins move inside the notebook, as in the
    /// emptying step, a join before an end and `pay_to_notebook`.
    ///
    /// `keeps_chain`: with the record of kind 08. True exactly if the payment spends the
    /// newest coin of a chain that a contact may follow (4.6, step 2).
    Payment { to: &'a [Paid], keeps_chain: bool },
    /// `rest_to` gets what is left. How much that is nobody meant, it is only shown.
    End { to: &'a [Paid], rest_to: &'a [u8] },
}

/// The record that is to follow a public text.
#[derive(Clone, Copy)]
pub enum MeantBehind<'a> {
    CardHash(&'a Card),
    CardPointer(Txid),
}

// --- what the bytes say ---

/// A public text, exactly as it is in the bytes. `Debug` shows only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub struct PublicText(String);

impl PublicText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl core::fmt::Debug for PublicText {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "PublicText({} bytes)", self.0.len())
    }
}

/// The hash of a card, and the card if the hash is that of the one that was meant. Then
/// its number, name and promise (7.8) are proven, which the hash alone does not show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HashOfCard {
    pub hash: CardHash,
    pub card: Option<Card>,
}

/// The record after a public text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Behind {
    CardHash(HashOfCard),
    CardPointer(Txid),
}

/// What the transaction is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    /// Anyone can read this, forever.
    Public {
        text: PublicText,
        behind: Option<Behind>,
    },
    ToContacts {
        recipients: usize,
        password: bool,
        /// Sealed with the key of an earlier note (kinds 05 and 85).
        with_earlier_key: bool,
    },
    Myself {
        password: bool,
    },
    /// A whole card, checked by 7.4. [`Card::has_promise`] says whether it promises the
    /// sender proof.
    Card(Card),
    CardHash(HashOfCard),
    /// `keeps_chain`: with the record of kind 08.
    Payment {
        keeps_chain: bool,
    },
    End,
    /// Not something we may send.
    CannotSend(CannotSend),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CannotSend {
    /// It has data outputs and is not of this format. Whatever they hold is public.
    NotANote,
    /// No reader of this version could read it.
    CannotRead(CannotRead),
    /// The card in it does not pass 7.4.
    BadCard,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputFact {
    pub outpoint: Outpoint,
    /// The address in this notebook. `None`: not a coin of it, or its amount is wrong.
    pub place: Option<Place>,
    /// `None` if it is not known, or did not pass its check.
    pub sats: Option<u64>,
}

/// `Debug` shows of the script and the address only how long they are: the script of a data
/// output holds the text.
#[derive(Clone, PartialEq, Eq)]
pub struct OutputFact {
    pub role: Role,
    pub sats: u64,
    pub script: Vec<u8>,
    /// `None` for data, and for a script that has no address.
    pub address: Option<String>,
}

impl core::fmt::Debug for OutputFact {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("OutputFact")
            .field("role", &self.role)
            .field("sats", &self.sats)
            .field("script_len", &self.script.len())
            .field("address_len", &self.address.as_ref().map(String::len))
            .finish()
    }
}

/// `Debug` shows of a name only how long it is.
#[derive(Clone, PartialEq, Eq)]
pub enum Role {
    /// How many bytes it carries. `None`: it is malformed.
    Data { bytes: Option<usize> },
    /// Somebody who was meant, or a contact. Which it is, the problems say.
    Recipient { name: Option<String> },
    /// Back to this notebook, to the address that was reserved for it.
    Change,
    /// Another address of this person, in this notebook or another one.
    Own { notebook: u32, place: Place },
    /// Nobody knows this address.
    Unknown,
}

impl core::fmt::Debug for Role {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Role::Data { bytes } => write!(f, "Data({bytes:?} bytes)"),
            Role::Recipient { name } => {
                let len = name.as_ref().map(String::len);
                write!(f, "Recipient(name of {len:?} bytes)")
            }
            Role::Change => f.write_str("Change"),
            Role::Own { notebook, place } => write!(f, "Own({notebook}, {place:?})"),
            Role::Unknown => f.write_str("Unknown"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LockTime {
    None,
    /// Not in a block of this height or a lower one.
    Height(u32),
    /// A time in seconds since 1970. This app writes none.
    Time(u32),
}

/// Why the transaction must not go out. The numbers count inputs or outputs from 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// The bytes are not the transaction that was built, or it has another fee. The only
    /// sign of readable bytes where a sealed part belongs.
    NotWhatWasBuilt,
    /// The worst one: anyone could read what was meant to be private.
    PublicNotPrivate,
    /// Any other difference between what it is and what was meant.
    OtherKind,
    /// A payment without its record of kind 08, or with one that was not meant.
    PaymentRecord,
    CannotSend(CannotSend),
    /// With a password although none was meant, or without the one that was.
    Password,
    /// The public text is not the one that was meant.
    Text,
    /// The card, its hash or the pointer to it is not the one that was meant.
    CardRecord,
    /// A data output that is malformed, carries money, or is not cut as 4.5 says.
    DataOutput(usize),
    /// The number is the place in the recipients that were meant; for
    /// [`Meant::End`] `rest_to` comes after `to`.
    RecipientMissing(usize),
    /// An output to an own address or to a contact who was not meant, or was not meant
    /// again.
    NotMeant(usize),
    /// The recipients of a private note stand in another order.
    RecipientOrder,
    /// A recipient gets another amount than was meant.
    RecipientAmount(usize),
    UnknownAddress(usize),
    /// Where the change stands, it does not go to the reserved address.
    Change(usize),
    /// The input spends the coin of an earlier one.
    CoinTwice(usize),
    /// Not a coin of this notebook.
    NotOurCoin(usize),
    AmountUnknown(usize),
    /// The transaction that made the coin says something else than the caller.
    Amount(usize),
    /// The owner of the coin did not sign this transaction with this amount.
    Signature(usize),
    /// The newest coin of the open chain is not input 0 of a note, a payment with the
    /// record or an end, or something else spends it. That breaks the chain (4.1, 4.6).
    NewestCoin,
    /// The outputs have more than the inputs, or more than there can be.
    Amounts,
}

/// What the person is told and may still send.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Warning {
    /// At least [`HIGH_FEE_PER_KVB`].
    HighFee,
    /// No node takes it before the block after this height.
    LockedUntilHeight(u32),
    LockedUntilTime(u32),
}

/// Everything the confirm screen shows, and the bytes it was read from. Only [`read`] makes
/// one, and nothing in it can be changed. `Debug` shows of the bytes only how many.
#[derive(Clone, PartialEq, Eq)]
pub struct Facts {
    raw: Vec<u8>,
    txid: String,
    what: What,
    inputs: Vec<InputFact>,
    outputs: Vec<OutputFact>,
    fee: Option<u64>,
    leaving: Option<u64>,
    vsize: u64,
    lock_time: LockTime,
    problems: Vec<Problem>,
    warnings: Vec<Warning>,
}

impl core::fmt::Debug for Facts {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Facts")
            .field("raw_len", &self.raw.len())
            .field("txid", &self.txid)
            .field("what", &self.what)
            .field("inputs", &self.inputs)
            .field("outputs", &self.outputs)
            .field("fee", &self.fee)
            .field("leaving", &self.leaving)
            .field("vsize", &self.vsize)
            .field("lock_time", &self.lock_time)
            .field("problems", &self.problems)
            .field("warnings", &self.warnings)
            .finish()
    }
}

impl Facts {
    /// The one answer to whether the bytes may go to the network.
    pub fn may_be_sent(&self) -> bool {
        self.problems.is_empty()
    }

    /// The bytes these facts were read from. `None` if there is a problem. Only for
    /// [`crate::notebook_store::Book::save_send`], which writes them down before it gives them
    /// out for the network.
    pub(crate) fn bytes_to_send(&self) -> Option<&[u8]> {
        self.may_be_sent().then_some(&self.raw)
    }

    /// As explorers show it.
    pub fn txid(&self) -> &str {
        &self.txid
    }

    pub fn what(&self) -> &What {
        &self.what
    }

    pub fn inputs(&self) -> &[InputFact] {
        &self.inputs
    }

    /// In the order of the transaction.
    pub fn outputs(&self) -> &[OutputFact] {
        &self.outputs
    }

    /// `None` if an input amount is not known or did not pass its check.
    pub fn fee(&self) -> Option<u64> {
        self.fee
    }

    /// Sats for 1,000 vB, rounded down.
    pub fn fee_per_kvb(&self) -> Option<u64> {
        self.fee
            .map(|fee| fee.saturating_mul(1000) / self.vsize.max(1))
    }

    /// What this person has less afterwards: the fee and everything that does not go to
    /// [`Role::Change`] or [`Role::Own`]. `None` as for [`Self::fee`].
    pub fn leaving(&self) -> Option<u64> {
        self.leaving
    }

    pub fn vsize(&self) -> u64 {
        self.vsize
    }

    pub fn lock_time(&self) -> LockTime {
        self.lock_time
    }

    pub fn problems(&self) -> &[Problem] {
        &self.problems
    }

    pub fn warnings(&self) -> &[Warning] {
        &self.warnings
    }
}

/// Reads the raw signed bytes. An error only if they are no transaction that a node would
/// read; the error holds none of them. `built` is what was signed.
pub fn read(
    raw: &[u8],
    built: &Unsigned,
    meant: &Meant<'_>,
    known: &Lookups<'_>,
) -> Result<Facts, Error> {
    facts_of(raw, Some(built), meant, known)
}

/// `built` is `None` only for the test vectors, which nobody built here: they are never what
/// was built.
fn facts_of(
    raw: &[u8],
    built: Option<&Unsigned>,
    meant: &Meant<'_>,
    known: &Lookups<'_>,
) -> Result<Facts, Error> {
    let not_one = || Error::Funding("not a transaction".into());
    let tx = ParsedTx::parse(raw).map_err(|_| not_one())?;
    let whole: Transaction = bitcoin::consensus::deserialize(raw).map_err(|_| not_one())?;
    let id = whole.compute_txid();
    if id.to_byte_array() != tx.txid() {
        return Err(not_one());
    }

    let mut problems = Vec::new();
    let what = what(&tx, meant, known);
    compare_what(&what, meant, &mut problems);
    check_data(&tx, &mut problems);
    let outputs = outputs(&tx, &what, meant, known, &mut problems);
    let inputs = inputs(&tx, &whole, known, &mut problems);
    check_chain(&tx, &what, &outputs, known, &mut problems);

    let amounts: Option<Vec<u64>> = inputs.iter().map(|i| i.sats).collect();
    let paid = sum(outputs.iter().map(|o| o.sats));
    let fee = match (amounts, paid) {
        (None, Some(_)) => None,
        (amounts, paid) => {
            let coins = amounts.and_then(|a| sum(a.into_iter()));
            let fee = coins.zip(paid).and_then(|(c, p)| c.checked_sub(p));
            if fee.is_none() {
                problems.push(Problem::Amounts);
            }
            fee
        }
    };
    // Its own fee comes from the amounts the builder was given, this one from checked ones.
    let as_built = |built: &Unsigned| {
        built.check_signed(raw).is_ok() && fee.is_none_or(|fee| fee == built.fee())
    };
    if !built.is_some_and(as_built) {
        problems.insert(0, Problem::NotWhatWasBuilt);
    }
    let away = |o: &&OutputFact| !matches!(o.role, Role::Change | Role::Own { .. });
    let away = sum(outputs.iter().filter(away).map(|o| o.sats));
    let mut facts = Facts {
        raw: raw.to_vec(),
        txid: id.to_string(),
        what,
        inputs,
        outputs,
        fee,
        leaving: fee.zip(away).and_then(|(fee, away)| fee.checked_add(away)),
        vsize: whole.vsize() as u64,
        lock_time: match tx.lock_time() {
            0 => LockTime::None,
            n if n < bitcoin::absolute::LOCK_TIME_THRESHOLD => LockTime::Height(n),
            n => LockTime::Time(n),
        },
        problems,
        warnings: Vec::new(),
    };
    if facts.fee_per_kvb().is_some_and(|r| r >= HIGH_FEE_PER_KVB) {
        facts.warnings.push(Warning::HighFee);
    }
    match facts.lock_time {
        LockTime::Height(h) if known.tip.is_some_and(|tip| h > tip) => {
            facts.warnings.push(Warning::LockedUntilHeight(h));
        }
        LockTime::Time(t) => facts.warnings.push(Warning::LockedUntilTime(t)),
        _ => {}
    }
    Ok(facts)
}

fn sum(mut sats: impl Iterator<Item = u64>) -> Option<u64> {
    sats.try_fold(0u64, |sum, s| sum.checked_add(s))
}

/// Of `meant` only the card is looked at, and only to say whose hash a hash is.
fn what(tx: &ParsedTx, meant: &Meant<'_>, known: &Lookups<'_>) -> What {
    let note = match classify(tx) {
        Class::Payment => return What::Payment { keeps_chain: false },
        Class::NotANote => return What::CannotSend(CannotSend::NotANote),
        Class::Step { note, .. } | Class::End { note } => note,
    };
    // `ParsedTx::parse` refuses a transaction without inputs.
    let origin = &tx.inputs()[0].spends;
    let hash_of = |hash: CardHash| {
        let card = match meant {
            Meant::CardHash(card)
            | Meant::Public {
                behind: Some(MeantBehind::CardHash(card)),
                ..
            } => Some(*card),
            _ => None,
        };
        HashOfCard {
            hash,
            card: card.filter(|card| card.hash(origin) == hash).cloned(),
        }
    };
    match note {
        Note::NotANote => What::CannotSend(CannotSend::NotANote),
        Note::CannotRead(why) => What::CannotSend(CannotSend::CannotRead(why)),
        Note::Public { text, trailer } => What::Public {
            text: PublicText(text),
            behind: trailer.map(|trailer| match trailer {
                Trailer::CardPointer(txid) => Behind::CardPointer(txid),
                Trailer::CardHash(hash) => Behind::CardHash(hash_of(hash)),
            }),
        },
        Note::CardHash(hash) => What::CardHash(hash_of(hash)),
        Note::UncheckedCard(card) => match card.check(known.notebook.network()) {
            Ok(card) => What::Card(card),
            Err(_) => What::CannotSend(CannotSend::BadCard),
        },
        Note::SelfNote { password, .. } => What::Myself { password },
        Note::ContactNote { password, .. } | Note::PairNote { password, .. } => What::ToContacts {
            recipients: recipients(tx).len(),
            password,
            with_earlier_key: matches!(note, Note::PairNote { .. }),
        },
        Note::End => What::End,
        Note::Payment => What::Payment { keeps_chain: true },
    }
}

/// Every pair that is not named here is a problem.
fn compare_what(what: &What, meant: &Meant<'_>, problems: &mut Vec<Problem>) {
    let mut must = |holds: bool, problem| {
        if !holds {
            problems.push(problem);
        }
    };
    match (what, meant) {
        (What::CannotSend(why), _) => must(false, Problem::CannotSend(*why)),
        (What::Public { .. }, Meant::ToContacts { .. } | Meant::Myself { .. }) => {
            must(false, Problem::PublicNotPrivate);
        }
        (
            What::Public { text, behind },
            Meant::Public {
                text: meant,
                behind: meant_behind,
                ..
            },
        ) => {
            // A writer changes the line ends and nothing else (5.2).
            let same = clean_text(meant).is_ok_and(|meant| meant == text.0);
            must(same, Problem::Text);
            let same = match (behind, meant_behind) {
                (None, None) => true,
                (Some(Behind::CardPointer(txid)), Some(MeantBehind::CardPointer(meant))) => {
                    txid == meant
                }
                (Some(Behind::CardHash(hash)), Some(MeantBehind::CardHash(_))) => {
                    hash.card.is_some()
                }
                _ => false,
            };
            must(same, Problem::CardRecord);
        }
        (
            What::ToContacts { password, .. },
            Meant::ToContacts {
                password: meant, ..
            },
        )
        | (What::Myself { password }, Meant::Myself { password: meant }) => {
            must(password == meant, Problem::Password);
        }
        (What::Card(card), Meant::Card(meant)) => must(card == *meant, Problem::CardRecord),
        (What::CardHash(hash), Meant::CardHash(_)) => {
            must(hash.card.is_some(), Problem::CardRecord);
        }
        (
            What::Payment { keeps_chain },
            Meant::Payment {
                keeps_chain: meant, ..
            },
        ) => {
            must(keeps_chain == meant, Problem::PaymentRecord);
        }
        (What::End, Meant::End { .. }) => {}
        _ => must(false, Problem::OtherKind),
    }
}

/// What a writer keeps to (4.3, 4.5): no money, one push, at most 80 bytes, and a record
/// in pieces of exactly 80 bytes but for the last.
fn check_data(tx: &ParsedTx, problems: &mut Vec<Problem>) {
    let mut in_record = false;
    let mut data = tx.outputs().iter().enumerate().peekable();
    while let Some((i, output)) = data.next() {
        let good = match read_output(&output.script_pubkey) {
            DataOutput::Other => continue,
            DataOutput::Malformed => false,
            DataOutput::Payload(payload) => {
                in_record |= payload[0] == MARKER;
                let next = data.peek().map(|(_, o)| read_output(&o.script_pubkey));
                let is_last = !matches!(next, Some(DataOutput::Payload(_)));
                payload.len() <= MAX_OUTPUT_BYTES
                    && (!in_record || is_last || payload.len() == MAX_OUTPUT_BYTES)
            }
        };
        if !good || output.value != 0 {
            problems.push(Problem::DataOutput(i));
        }
    }
}

/// Whether the chain goes on at its newest coin (4.1), or is left alone (4.6).
fn check_chain(
    tx: &ParsedTx,
    what: &What,
    outputs: &[OutputFact],
    known: &Lookups<'_>,
    problems: &mut Vec<Problem>,
) {
    let OpenChain::At(newest) = known.chain else {
        return;
    };
    let at = tx.inputs().iter().position(|i| i.spends == newest);
    let good = match what {
        What::CannotSend(_) => return,
        What::Payment { keeps_chain: false } => {
            // Coins that only move never include it, with a card or without.
            let pays = outputs.iter().any(|o| o.role != Role::Change);
            at.is_none() || (pays && !known.has_card)
        }
        _ => at == Some(0),
    };
    if !good {
        problems.push(Problem::NewestCoin);
    }
}

/// The recipients of a note or the payouts of an end (4.4).
fn recipients(tx: &ParsedTx) -> &[notes_core::tx::TxOut] {
    match shape(tx) {
        Shape::WithChange { recipients, .. } => recipients,
        Shape::End { payouts, .. } => payouts,
        Shape::Payment | Shape::NotANote => &[],
    }
}

/// What is to be paid, `None` for the rest of an end.
fn wanted<'a>(meant: &Meant<'a>) -> Vec<(&'a [u8], Option<u64>)> {
    let (to, rest): (&[Paid], _) = match *meant {
        Meant::Public { to, .. } | Meant::ToContacts { to, .. } | Meant::Payment { to, .. } => {
            (to, None)
        }
        Meant::End { to, rest_to } => (to, Some((rest_to, None))),
        Meant::Myself { .. } | Meant::Card(_) | Meant::CardHash(_) => (&[], None),
    };
    let to = to.iter().map(|p| (p.script.as_slice(), Some(p.sats)));
    to.chain(rest).collect()
}

fn outputs(
    tx: &ParsedTx,
    what: &What,
    meant: &Meant<'_>,
    known: &Lookups<'_>,
    problems: &mut Vec<Problem>,
) -> Vec<OutputFact> {
    let all = tx.outputs();
    let is_data = |i: usize| read_output(&all[i].script_pubkey) != DataOutput::Other;
    let change_script = known
        .change_index
        .and_then(|index| known.notebook.address(CHANGE, index).ok())
        .map(|address| address.spk);
    let is_change = |i: &usize| change_script.as_ref() == Some(&all[*i].script_pubkey);

    // The place says what is a recipient and what is the change (4.4). Only a payment
    // without data has no such places: its change, if there is one, comes last.
    let (to_end, change) = match shape(tx) {
        Shape::WithChange { change, .. } => {
            if !is_change(&change) {
                problems.push(Problem::Change(change));
            }
            (change, Some(change).filter(is_change))
        }
        Shape::End { payouts, .. } => (payouts.len(), None),
        Shape::Payment => (all.len(), all.len().checked_sub(1).filter(is_change)),
        Shape::NotANote => (all.len(), (0..all.len()).find(is_change)),
    };
    let paid: Vec<usize> = (0..to_end)
        .filter(|i| !is_data(*i) && Some(*i) != change)
        .collect();

    // Each output answers one of those who were meant: first who gets just the amount,
    // then the rest of an end, then any with the same script.
    let wanted = wanted(meant);
    let mut answers: Vec<Option<usize>> = vec![None; wanted.len()];
    let fits: [fn(Option<u64>, u64) -> bool; 3] = [
        |meant, sats| meant == Some(sats),
        |meant, _| meant.is_none(),
        |_, _| true,
    ];
    for fits in fits {
        for &i in &paid {
            if answers.contains(&Some(i)) {
                continue;
            }
            let free = (0..wanted.len()).find(|&w| {
                let (script, sats) = wanted[w];
                answers[w].is_none() && script == all[i].script_pubkey && fits(sats, all[i].value)
            });
            if let Some(w) = free {
                answers[w] = Some(i);
            }
        }
    }
    for (w, answer) in answers.iter().enumerate() {
        match *answer {
            None => problems.push(Problem::RecipientMissing(w)),
            Some(i) if wanted[w].1.is_some_and(|sats| sats != all[i].value) => {
                problems.push(Problem::RecipientAmount(i));
            }
            Some(_) => {}
        }
    }
    // Those who are there keep their order if the places only go up.
    let found: Vec<usize> = answers.iter().flatten().copied().collect();
    if matches!(what, What::ToContacts { .. }) && !found.is_sorted() {
        problems.push(Problem::RecipientOrder);
    }

    let network = btc_network(known.notebook.network());
    let mut facts = Vec::with_capacity(all.len());
    for (i, output) in all.iter().enumerate() {
        let script = &output.script_pubkey;
        let was_meant = found.contains(&i);
        let role = match read_output(script) {
            DataOutput::Payload(payload) => Role::Data {
                bytes: Some(payload.len()),
            },
            DataOutput::Malformed => Role::Data { bytes: None },
            DataOutput::Other if Some(i) == change => Role::Change,
            DataOutput::Other => {
                let name = (known.contact)(script);
                if let Some((notebook, place)) = own(script, known) {
                    Role::Own { notebook, place }
                } else if paid.contains(&i) && (was_meant || name.is_some()) {
                    Role::Recipient { name }
                } else {
                    Role::Unknown
                }
            }
        };
        match role {
            Role::Unknown => problems.push(Problem::UnknownAddress(i)),
            Role::Recipient { .. } | Role::Own { .. } if !was_meant => {
                problems.push(Problem::NotMeant(i));
            }
            _ => {}
        }
        let address = Address::from_script(Script::from_bytes(script), network);
        facts.push(OutputFact {
            role,
            sats: output.value,
            script: script.clone(),
            address: address.ok().map(|a| a.to_string()),
        });
    }
    facts
}

/// The notebook and the place of an own script, derived again.
fn own(script: &[u8], known: &Lookups<'_>) -> Option<(u32, Place)> {
    let (notebook, place) = (known.own)(script)?;
    let same = notebook.network() == known.notebook.network()
        && script_at(notebook, place).as_deref() == Some(script);
    same.then(|| (notebook.number(), place))
}

fn script_at(notebook: &Notebook, place: Place) -> Option<Vec<u8>> {
    let chain = usize::try_from(place.chain).ok()?;
    Some(notebook.address(chain, place.index).ok()?.spk)
}

fn inputs(
    tx: &ParsedTx,
    whole: &Transaction,
    known: &Lookups<'_>,
    problems: &mut Vec<Problem>,
) -> Vec<InputFact> {
    let secp = Secp256k1::verification_only();
    let mut hashes = SighashCache::new(whole);
    let mut seen = std::collections::BTreeSet::new();
    let mut facts = Vec::with_capacity(tx.inputs().len());
    for (i, input) in tx.inputs().iter().enumerate() {
        let outpoint = input.spends;
        if !seen.insert(outpoint) {
            problems.push(Problem::CoinTwice(i));
        }
        let before = (known.transaction)(&split_outpoint(&outpoint).0);
        // Nothing, if the transaction has another id or no such output.
        let made = before.map(|before| before.output_at(&outpoint));
        let coin = known.coins.iter().find(|c| c.outpoint == outpoint);
        let ours = coin.and_then(|c| Some((c, script_at(known.notebook, c.place)?)));
        let mut fact = InputFact {
            outpoint,
            place: None,
            sats: None,
        };
        match (ours, made) {
            (None, made) => {
                problems.push(Problem::NotOurCoin(i));
                fact.sats = made.flatten().map(|output| output.value);
                if fact.sats.is_none() {
                    problems.push(Problem::AmountUnknown(i));
                }
            }
            (Some(_), Some(None)) => problems.push(Problem::Amount(i)),
            (Some((_, script)), Some(Some(made))) if made.script_pubkey != script => {
                problems.push(Problem::NotOurCoin(i));
            }
            (Some((coin, _)), Some(Some(made))) if made.value != coin.sats => {
                problems.push(Problem::Amount(i));
            }
            (Some((coin, script)), _) => {
                fact.place = Some(coin.place);
                if is_signed(&secp, &mut hashes, i, &script, coin.sats) {
                    fact.sats = Some(coin.sats);
                } else {
                    problems.push(Problem::Signature(i));
                }
            }
        }
        facts.push(fact);
    }
    facts
}

/// Whether the owner of a P2WPKH coin signed all of the transaction with SIGHASH_ALL, as
/// nodes check it. The signature commits to the amount, so with a wrong one it is not
/// valid.
fn is_signed(
    secp: &Secp256k1<VerifyOnly>,
    hashes: &mut SighashCache<&Transaction>,
    index: usize,
    script: &[u8],
    sats: u64,
) -> bool {
    let input = &hashes.transaction().input[index];
    let parts: Vec<&[u8]> = input.witness.iter().collect();
    let ([signature, key], true) = (&parts[..], input.script_sig.is_empty()) else {
        return false;
    };
    let Ok(signature) = bitcoin::ecdsa::Signature::from_slice(signature) else {
        return false;
    };
    let Ok(key) = CompressedPublicKey::from_slice(key) else {
        return false;
    };
    let script = Script::from_bytes(script);
    if signature.sighash_type != EcdsaSighashType::All
        || *ScriptBuf::new_p2wpkh(&key.wpubkey_hash()) != *script
    {
        return false;
    }
    let amount = Amount::from_sat(sats);
    let all = EcdsaSighashType::All;
    let Ok(hash) = hashes.p2wpkh_signature_hash(index, script, amount, all) else {
        return false;
    };
    let message = Message::from_digest(hash.to_byte_array());
    secp.verify_ecdsa(&message, &signature.signature, &key.0)
        .is_ok()
}

#[cfg(test)]
#[path = "notebook_confirm_tests.rs"]
mod tests;
