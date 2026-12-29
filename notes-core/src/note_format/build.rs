//! Unsigned transactions of the note format (4.1, 4.6, 6.3): what is asked for,
//! the coins and the fee rate in, the outputs in the order of the format out.
//!
//! A sealed note opens only with the input 0 it was sealed for (8.1). So a
//! [`Draft`] is made from a [`FirstInput`] and holds it: there is no other way to
//! seal, and none to build a draft with another input 0.
//!
//! All inputs are P2WPKH coins of the notebook. An outside payer, whose coins
//! and change 4.1 allows too, is not built here.

use super::card::Card;
use super::coins::{
    all_different, find, largest_first, none_continues, payment_chain, Cards, Coin, Facts,
    FirstInput, LastInput, OpenChain, PaymentChain,
};
use super::contact_note::{seal_contact_note, seal_setup_note, SentNoteKey};
use super::inner::SenderCard;
use super::output::{public_note, read_output, record_note, DataOutput};
use super::own_cards::OwnCard;
use super::pair_note::{seal_pair_note, UsablePairKey};
use super::parse::{split_outpoint, Outpoint, ParsedTx};
use super::read::Note;
use super::record::{Kind, Trailer, END_RECORD, PAYMENT_RECORD};
use super::self_note::{seal_self_note, SelfNoteKey};
use super::shape::{classify, is_p2wpkh, shape, Class, Shape};
use super::{BuildError, MAX_OUTPUT_BYTES, MAX_SCRIPT_BYTES};
use crate::pq::PwCost;
use crate::tx::{varint_len, Transaction, TxOut, Utxo};
use crate::wpkh::SIGHASH_ALL;

/// The smallest change (4.1): what nodes relay for a P2WPKH output.
pub const MIN_CHANGE: u64 = 294;
/// The largest transaction that common nodes relay (6.5).
pub const MAX_VSIZE: u64 = 100_000;
/// The most inputs of a transaction (4.6). A stranger can pay any number of small
/// coins to a published mailbox.
pub const MAX_INPUTS: usize = 1_000;
/// The sequence number of every input (4.2). [`Transaction`] writes it.
const SEQUENCE: u32 = 0xffff_fffd;
const VERSION: i32 = 2;
/// Witness of a P2WPKH input: two items, a signature of at most 72 bytes with
/// its last byte, and a public key.
const MAX_SIGNATURE: usize = 72;
const PUBLIC_KEY: usize = 33;
const INPUT_WITNESS: u64 = (1 + 1 + MAX_SIGNATURE + 1 + PUBLIC_KEY) as u64;
/// What one more input adds to the size, without the count of the inputs.
const INPUT_VSIZE: u64 = (4 * 41 + INPUT_WITNESS) / 4;

/// A fee rate, in sats for 1,000 vB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeeRate(u64);

impl FeeRate {
    /// The highest rate that is taken. A higher one is a mistake.
    const MAX_PER_KVB: u64 = 10_000_000;

    pub fn per_kvb(sats: u64) -> Option<Self> {
        (1..=Self::MAX_PER_KVB)
            .contains(&sats)
            .then_some(FeeRate(sats))
    }

    pub fn per_vb(sats: u64) -> Option<Self> {
        sats.checked_mul(1000).and_then(Self::per_kvb)
    }

    /// The fee for `vsize`, rounded up. `vsize` is far below what overflows.
    pub fn fee(self, vsize: u64) -> u64 {
        (self.0 * vsize).div_ceil(1000)
    }
}

/// The least that nodes relay to a script: 294 sats for P2WPKH, 330 for P2TR,
/// 546 for P2PKH.
pub fn dust_limit(script: &[u8]) -> u64 {
    let witness_program = matches!(script, [0 | 0x51..=0x60, len @ 2..=40, program @ ..]
        if program.len() == usize::from(*len));
    let spend = if witness_program { 67 } else { 148 };
    3 * (output_size(script) + spend)
}

fn output_size(script: &[u8]) -> u64 {
    (8 + varint_len(script.len()) + script.len()) as u64
}

/// The size with signatures of 72 bytes (10). A signature can be one or two
/// bytes shorter, so the signed transaction is never larger.
fn vsize<'a>(inputs: usize, scripts: impl Iterator<Item = &'a [u8]>) -> u64 {
    let (mut outputs, mut size) = (0, 0);
    for script in scripts {
        outputs += 1;
        size += output_size(script);
    }
    let base = (4 + varint_len(inputs) + 41 * inputs + varint_len(outputs) + 4) as u64 + size;
    let witness = 2 + inputs as u64 * INPUT_WITNESS;
    (4 * base + witness).div_ceil(4)
}

/// The output that takes what is left: the change, or the last payout of an end.
/// It stands behind the recipients and before the data outputs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rest {
    script: Vec<u8>,
    /// Whether the transaction needs it. Otherwise less than the least that is
    /// relayed goes to the fee.
    required: bool,
}

/// What was asked for, kept apart from the outputs made from it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Asked {
    recipients: Vec<TxOut>,
    rest: Rest,
    data: Vec<Vec<u8>>,
    fee_rate: FeeRate,
    ends: bool,
}

/// An unsigned transaction. Only this module makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unsigned {
    asked: Asked,
    inputs: Vec<Coin>,
    /// What the output for the rest has, if it is there.
    rest: Option<u64>,
    fee: u64,
    vsize: u64,
    lock_time: u32,
}

impl Unsigned {
    pub fn inputs(&self) -> &[Coin] {
        &self.inputs
    }

    pub fn fee(&self) -> u64 {
        self.fee
    }

    /// With signatures of 72 bytes. The fee was computed from it.
    pub fn vsize(&self) -> u64 {
        self.vsize
    }

    /// The people who are paid, in order. Without the payout of an end that takes
    /// the rest.
    pub fn recipients(&self) -> &[TxOut] {
        &self.asked.recipients
    }

    /// The change, if there is one. An end has none.
    pub fn change(&self) -> Option<TxOut> {
        self.rest_output().filter(|_| !self.asked.ends)
    }

    fn rest_output(&self) -> Option<TxOut> {
        self.rest.map(|value| TxOut {
            value,
            script_pubkey: self.asked.rest.script.clone(),
        })
    }

    /// The transaction, without witnesses.
    pub fn transaction(&self) -> Transaction {
        let data = self.asked.data.iter().map(|script| TxOut {
            value: 0,
            script_pubkey: script.clone(),
        });
        let mut outputs = self.asked.recipients.clone();
        outputs.extend(self.rest_output());
        outputs.extend(data);
        let input = |coin: &Coin| {
            let (txid, vout) = split_outpoint(&coin.outpoint);
            Utxo {
                txid,
                vout,
                value: coin.sats,
            }
        };
        Transaction {
            version: VERSION,
            lock_time: self.lock_time,
            inputs: self.inputs.iter().map(input).collect(),
            outputs,
            witnesses: Vec::new(),
        }
    }

    /// Reads the finished bytes again and compares them with what was asked for.
    /// To be called on every signed transaction before it leaves the app, whoever
    /// signed it (1.3). Whether the signatures are valid is not looked at.
    pub fn check_signed(&self, raw: &[u8]) -> Result<ParsedTx, BuildError> {
        let differs = |what| Err(BuildError::Differs(what));
        let tx = ParsedTx::parse(raw).map_err(|_| BuildError::Differs("the transaction"))?;
        if tx.version() != VERSION || tx.lock_time() != self.lock_time {
            return differs("the version or the lock time");
        }
        let spent = tx.inputs().iter().map(|i| &i.spends);
        if !spent.eq(self.inputs.iter().map(|c| &c.outpoint)) {
            return differs("the coins");
        }
        for input in tx.inputs() {
            let signed = matches!(input.witness.as_slice(), [signature, key]
                if signature.last() == Some(&SIGHASH_ALL)
                    && signature.len() <= MAX_SIGNATURE
                    && key.len() == PUBLIC_KEY);
            if !signed || input.sequence != SEQUENCE || !input.script_sig.is_empty() {
                return differs("an input");
            }
        }

        let (paid, rest, payloads) = match (shape(&tx), classify(&tx)) {
            (Shape::Payment, _) => {
                let (paid, rest) = tx
                    .outputs()
                    .split_at_checked(self.asked.recipients.len())
                    .ok_or(BuildError::Differs("the recipients"))?;
                (paid, rest, Vec::new())
            }
            (
                Shape::WithChange {
                    change,
                    payloads,
                    payer_change: None,
                    ..
                },
                Class::Step { note, .. },
            ) if !self.asked.ends && !matches!(note, Note::CannotRead(_)) => {
                let (paid, rest) = tx.outputs()[..=change].split_at(change);
                (paid, rest, payloads)
            }
            (Shape::End { payouts, payloads }, Class::End { note: Note::End })
                if self.asked.ends =>
            {
                let (paid, rest) = payouts.split_at(payouts.len() - 1);
                (paid, rest, payloads)
            }
            _ => return differs("the kind"),
        };
        if paid != self.asked.recipients {
            return differs("the recipients");
        }
        if rest != self.rest_output().as_slice() {
            return differs("the change");
        }
        let asked = self.asked.data.iter().map(|s| read_output(s));
        if !payloads.into_iter().map(DataOutput::Payload).eq(asked) {
            return differs("the text or the record");
        }

        let least = self.asked.fee_rate.fee(self.vsize);
        let coins = sum(self.inputs.iter().map(|c| c.sats));
        let paid = sum(tx.outputs().iter().map(|o| o.value));
        let fee = coins.zip(paid).and_then(|(c, p)| c.checked_sub(p));
        let fee_fits = if self.rest.is_some() {
            fee == Some(least)
        } else {
            fee.is_some_and(|fee| fee >= least)
        };
        if fee != Some(self.fee) || !fee_fits {
            return differs("the fee");
        }
        Ok(tx)
    }
}

fn sum(mut sats: impl Iterator<Item = u64>) -> Option<u64> {
    sats.try_fold(0u64, |sum, s| sum.checked_add(s))
}

/// Whether nodes relay an output to each recipient. The format sets no least
/// amount for them.
fn relayed(recipients: &[TxOut]) -> Result<(), BuildError> {
    let enough = |r: &TxOut| r.value >= dust_limit(&r.script_pubkey);
    if recipients.iter().all(enough) {
        Ok(())
    } else {
        Err(BuildError::Recipient)
    }
}

/// `None`: the coins are not enough.
fn assemble(
    inputs: &[Coin],
    asked: &Asked,
    lock_time: u32,
) -> Result<Option<Unsigned>, BuildError> {
    // Before anything else, so that [`fill`] stops here.
    if inputs.len() > MAX_INPUTS {
        return Err(BuildError::TooLarge);
    }
    all_different(inputs)?;
    // A script that starts with 6A would be read as a data output.
    let payable = |script: &[u8]| !script.is_empty() && read_output(script) == DataOutput::Other;
    if !asked.recipients.iter().all(|r| payable(&r.script_pubkey))
        || (asked.ends && !payable(&asked.rest.script))
    {
        return Err(BuildError::Recipient);
    }
    if !asked.ends && !is_p2wpkh(&asked.rest.script) {
        return Err(BuildError::ChangeScript);
    }
    if asked.data.iter().map(Vec::len).sum::<usize>() > MAX_SCRIPT_BYTES {
        return Err(BuildError::TooLarge);
    }
    let coins = sum(inputs.iter().map(|c| c.sats)).ok_or(BuildError::Amounts)?;
    let to = sum(asked.recipients.iter().map(|r| r.value)).ok_or(BuildError::Amounts)?;
    let Some(left) = coins.checked_sub(to).filter(|_| !inputs.is_empty()) else {
        return Ok(None);
    };

    let scripts = || {
        let to = asked.recipients.iter().map(|r| &r.script_pubkey);
        to.chain(&asked.data).map(Vec::as_slice)
    };
    let with = vsize(
        inputs.len(),
        scripts().chain([asked.rest.script.as_slice()]),
    );
    let without = vsize(inputs.len(), scripts());
    let rest = left
        .checked_sub(asked.fee_rate.fee(with))
        .filter(|rest| *rest >= dust_limit(&asked.rest.script));
    let (rest, fee, vsize) = match rest {
        Some(rest) => (Some(rest), asked.fee_rate.fee(with), with),
        None if !asked.rest.required && left >= asked.fee_rate.fee(without) => {
            (None, left, without)
        }
        None => return Ok(None),
    };
    if vsize > MAX_VSIZE {
        return Err(BuildError::TooLarge);
    }
    Ok(Some(Unsigned {
        asked: asked.clone(),
        inputs: inputs.to_vec(),
        rest,
        fee,
        vsize,
        lock_time,
    }))
}

/// `fixed`, then the fewest of `more` from the front that are enough (4.6).
fn fill(
    fixed: Vec<Coin>,
    more: &[Coin],
    asked: &Asked,
    lock_time: u32,
) -> Result<Option<Unsigned>, BuildError> {
    let mut inputs = fixed;
    let mut more = more.iter();
    loop {
        if let Some(unsigned) = assemble(&inputs, asked, lock_time)? {
            return Ok(Some(unsigned));
        }
        match more.next() {
            Some(coin) => inputs.push(*coin),
            None => return Ok(None),
        }
    }
}

/// The coins that a note or a payment may add, in the order of 4.6: confirmed,
/// not of a mailbox, and none of `taken`. Compared by outpoint: a coin may have
/// been confirmed since it was taken.
fn other_coins(coins: &[Coin], cards: Cards, taken: &[Coin]) -> Vec<Coin> {
    let mut other = coins.to_vec();
    let is_taken = |c: &Coin| taken.iter().any(|t| t.outpoint == c.outpoint);
    other.retain(|c| c.confirmed && !cards.is_mailbox(c.place) && !is_taken(c));
    largest_first(&mut other);
    other
}

/// A note with its input 0. Its bytes do not change any more: what is built from
/// it differs only in the coins behind input 0, the change and the fee, so
/// raising a fee uses the sealed bytes again (8.11). Another text, password,
/// recipient or input 0 is a new draft.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    first: FirstInput,
    recipients: Vec<TxOut>,
    data: Vec<Vec<u8>>,
    replaces: Option<Replaced>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Replaced {
    /// The coins behind input 0. All of them stay.
    coins: Vec<Coin>,
    change: Vec<u8>,
}

impl Draft {
    /// Public text, to nobody or to recipients. A card hash as `trailer` is refused:
    /// only [`Self::public_with_card`] knows its origin.
    pub fn public(
        first: FirstInput,
        recipients: Vec<TxOut>,
        text: &str,
        trailer: Option<Trailer>,
    ) -> Result<Self, BuildError> {
        if matches!(trailer, Some(Trailer::CardHash(_))) {
            return Err(BuildError::CardHashWithoutCard);
        }
        let data = public_note(text, trailer).map_err(BuildError::Text)?;
        Ok(Self::new(first, recipients, data))
    }

    /// Public text with the hash of the own card behind it. Else as
    /// [`Self::card_hash`].
    pub fn public_with_card(
        first: FirstInput,
        recipients: Vec<TxOut>,
        text: &str,
        card: &OwnCard,
    ) -> Result<Self, BuildError> {
        let hash = Trailer::CardHash(card.card().hash(&first.coin.outpoint));
        let data = public_note(text, Some(hash)).map_err(BuildError::Text)?;
        Ok(Self::new(first, recipients, data))
    }

    /// Seals a private self-note for `first`. If this fails, the text is never
    /// sent in public instead (6.4).
    pub fn self_note(
        first: FirstInput,
        key: &SelfNoteKey,
        text: &str,
        password: Option<(&str, PwCost)>,
    ) -> Result<Self, BuildError> {
        let record =
            seal_self_note(key, &first.coin.outpoint, text, password).map_err(BuildError::Seal)?;
        let data = record_note(&record).map_err(BuildError::Text)?;
        Ok(Self::new(first, Vec::new(), data))
    }

    /// Seals a private note for `first` and for the holders of the cards in `to`, and
    /// pays each of their mailboxes, in the same order. `from` names the own card, with
    /// the sender proof if that card promises it. If this fails, the text is never sent
    /// in public instead (6.4).
    ///
    /// With a password Argon2 runs twice: the finished record is opened again (8.6).
    pub fn contact_note(
        first: FirstInput,
        key: &SentNoteKey,
        to: &[(&Card, u64)],
        from: &SenderCard<'_>,
        text: &str,
        password: Option<(&str, PwCost)>,
    ) -> Result<Self, BuildError> {
        let cards: Vec<&Card> = to.iter().map(|(card, _)| *card).collect();
        let record = seal_contact_note(key, &first.coin.outpoint, &cards, from, text, password)
            .map_err(BuildError::Seal)?;
        let data = record_note(&record).map_err(BuildError::Text)?;
        let pay = |(card, sats): &(&Card, u64)| TxOut {
            value: *sats,
            script_pubkey: card.mailbox_script(),
        };
        Ok(Self::new(first, to.iter().map(pay).collect(), data))
    }

    /// As [`Self::contact_note`], to one person, and with the key for later notes to that
    /// person in it: a setup note (8.10). For when [`super::pair_note::usable_pair_key`]
    /// has none. There is none with a password: that is a [`Self::contact_note`], which
    /// brings no key.
    pub fn setup_note(
        first: FirstInput,
        key: &SentNoteKey,
        (to, sats): (&Card, u64),
        from: &SenderCard<'_>,
        text: &str,
    ) -> Result<Self, BuildError> {
        let record =
            seal_setup_note(key, &first.coin.outpoint, to, from, text).map_err(BuildError::Seal)?;
        Self::to_one(first, to.mailbox_script(), sats, &record)
    }

    /// Seals a private note under the pair key of an earlier note, for the same person,
    /// and pays the same mailbox (8.10). Input 0 is the one that the key was chosen for.
    pub fn pair_note(
        pair: &UsablePairKey<'_>,
        key: &SentNoteKey,
        sats: u64,
        text: &str,
        password: Option<(&str, PwCost)>,
    ) -> Result<Self, BuildError> {
        let record = seal_pair_note(pair, key, text, password).map_err(BuildError::Seal)?;
        Self::to_one(pair.first(), pair.recipient().to_vec(), sats, &record)
    }

    fn to_one(
        first: FirstInput,
        script_pubkey: Vec<u8>,
        value: u64,
        record: &[u8],
    ) -> Result<Self, BuildError> {
        let data = record_note(record).map_err(BuildError::Text)?;
        let to = TxOut {
            value,
            script_pubkey,
        };
        Ok(Self::new(first, vec![to], data))
    }

    /// The hash of the own card, in a transaction of its own. Its origin is the
    /// outpoint of `first` (7.2). The caller adds the card to its
    /// [`super::card_record::WrittenCards`], with that origin.
    pub fn card_hash(first: FirstInput, card: &OwnCard) -> Result<Self, BuildError> {
        let hash = card.card().hash(&first.coin.outpoint);
        Self::alone(first, &Trailer::CardHash(hash).to_bytes())
    }

    /// The own card itself, for everybody to read. Else as [`Self::card_hash`].
    pub fn card(first: FirstInput, card: &OwnCard) -> Result<Self, BuildError> {
        let record = [&Kind::Card.header()[..], card.card().as_bytes()].concat();
        Self::alone(first, &record)
    }

    fn alone(first: FirstInput, record: &[u8]) -> Result<Self, BuildError> {
        let data = record_note(record).map_err(BuildError::Text)?;
        Ok(Self::new(first, Vec::new(), data))
    }

    fn new(first: FirstInput, recipients: Vec<TxOut>, data: Vec<Vec<u8>>) -> Self {
        Draft {
            first,
            recipients,
            data,
            replaces: None,
        }
    }

    /// The draft of a waiting own step, to raise its fee: the same bytes, input 0,
    /// recipients and change address. `first` comes from
    /// [`super::coins::replacement_input`] for the same step, and what that says of
    /// `step` holds here: the stored bytes of a transaction this app signed, never
    /// data of a server. `coins` has every coin the step spends.
    ///
    /// Refused for what this version does not write, for an end, and for what has no
    /// text: a payment (use [`payment`] with `keep`) and coins that moved inside the
    /// notebook (use [`move_again`]).
    pub fn to_replace(
        step: &ParsedTx,
        first: FirstInput,
        coins: &[Coin],
    ) -> Result<Self, BuildError> {
        if step.inputs()[0].spends != first.coin.outpoint {
            return Err(BuildError::NotReplaceable);
        }
        let (recipients, change, payloads) = match (shape(step), classify(step)) {
            (
                Shape::WithChange {
                    recipients,
                    change,
                    payloads,
                    payer_change: None,
                },
                Class::Step { note, .. },
            ) if !matches!(note, Note::CannotRead(_) | Note::Payment) => {
                (recipients, change, payloads)
            }
            _ => return Err(BuildError::NotReplaceable),
        };
        if payloads.iter().any(|p| p.len() > MAX_OUTPUT_BYTES) {
            return Err(BuildError::NotReplaceable);
        }
        let mut spent = Vec::new();
        for input in &step.inputs()[1..] {
            spent.push(find(coins, &input.spends)?);
        }
        let data = step.outputs()[change + 1..].iter();
        let mut draft = Self::new(
            first,
            recipients.to_vec(),
            data.map(|o| o.script_pubkey.clone()).collect(),
        );
        draft.replaces = Some(Replaced {
            coins: spent,
            change: step.outputs()[change].script_pubkey.clone(),
        });
        Ok(draft)
    }

    /// Input 0.
    pub fn first_coin(&self) -> &Coin {
        &self.first.coin
    }

    /// The transaction. `change` is the script of the next address of the note
    /// chain, or that of the transaction it replaces. If input 0 is not enough, coins
    /// of `coins` are added in the order of 4.6.
    ///
    /// The caller reserves the change address and saves that before the result
    /// leaves the app. For a replacement it also sees to it that the fee is as much
    /// higher as nodes ask for (BIP-125).
    pub fn build(
        &self,
        coins: &[Coin],
        cards: Cards,
        change: Vec<u8>,
        fee_rate: FeeRate,
        lock_time: u32,
    ) -> Result<Unsigned, BuildError> {
        relayed(&self.recipients)?;
        let mut inputs = vec![self.first.coin];
        if let Some(replaced) = &self.replaces {
            if replaced.change != change {
                return Err(BuildError::ChangeScript);
            }
            inputs.extend(&replaced.coins);
        }
        let asked = Asked {
            recipients: self.recipients.clone(),
            rest: Rest {
                script: change,
                required: true,
            },
            data: self.data.clone(),
            fee_rate,
            ends: false,
        };
        let more = other_coins(coins, cards, &inputs);
        fill(inputs, &more, &asked, lock_time)?.ok_or(BuildError::NotEnoughMoney)
    }
}

/// What a payment without a text needs to know (4.6).
#[derive(Debug, Clone, Copy)]
pub struct Payment<'a> {
    pub to: &'a TxOut,
    /// All coins of the notebook. For a payment that replaces another one, as if
    /// that one had not been made.
    pub coins: &'a [Coin],
    pub cards: Cards,
    /// What [`super::coins::newest_coin`] and 9.7 gave for the notebook.
    pub chain: OpenChain,
    /// Whether the notebook has an own card or card-hash record (3.3). Without one
    /// nobody can follow the chain, and no record is written. Taken as it is said.
    pub has_card: bool,
    /// The coins of the payment that is replaced. All of them stay.
    pub keep: &'a [Outpoint],
}

/// A payment without a text (4.6): from other coins, without data, when they are
/// enough; otherwise from the newest coin, with the payment record when a contact
/// may follow the chain. The same coins always give the same payment.
///
/// If no chain is said to be open, every coin the payment may take is asked for as
/// in [`super::coins::note_input`], and one that continues a chain stops it.
///
/// [`BuildError::NotEnoughMoney`]: pay less, or end the notebook.
/// [`BuildError::TooLarge`]: not within [`MAX_INPUTS`] coins.
/// `change` as in [`Draft::build`], also when none turns out to be left.
pub fn payment(
    pay: &Payment<'_>,
    change: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
    facts: &Facts<'_>,
) -> Result<Unsigned, BuildError> {
    relayed(core::slice::from_ref(pay.to))?;
    let may_take = |c: &&Coin| !pay.cards.is_mailbox(c.place) || pay.keep.contains(&c.outpoint);
    let coins = pay.coins.iter().filter(may_take);
    let chain = payment_chain(pay.chain, pay.has_card, pay.coins, coins, facts)?;
    plan_payment(pay, chain, change, fee_rate, lock_time)
}

/// [`payment`] without the checks of the amount and of the chain.
pub(super) fn plan_payment(
    pay: &Payment<'_>,
    chain: PaymentChain,
    change: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
) -> Result<Unsigned, BuildError> {
    all_different(pay.coins)?;
    let keep: Vec<Coin> = pay
        .keep
        .iter()
        .map(|o| find(pay.coins, o))
        .collect::<Result<_, _>>()?;
    let (newest, record) = match chain {
        PaymentChain::None => (None, false),
        PaymentChain::WithoutCard(first) => (Some(first), false),
        PaymentChain::WithCard(first) => (Some(first), true),
    };
    if newest.is_some_and(|n| !n.continues()) {
        return Err(BuildError::NotAnOwnChain);
    }
    let newest = newest
        .map(|n| find(pay.coins, &n.coin.outpoint))
        .transpose()?;
    let mut asked = Asked {
        recipients: vec![pay.to.clone()],
        rest: Rest {
            script: change,
            required: false,
        },
        data: Vec::new(),
        fee_rate,
        ends: false,
    };

    let mut taken = keep.clone();
    taken.extend(newest);
    let more = other_coins(pay.coins, pay.cards, &taken);
    let mut why_not = BuildError::NotEnoughMoney;
    if !newest.is_some_and(|n| keep.contains(&n)) {
        match fill(keep.clone(), &more, &asked, lock_time) {
            Ok(Some(unsigned)) => return Ok(unsigned),
            Ok(None) => {}
            // Too many small coins: they do not do, like too few (4.6).
            Err(BuildError::TooLarge) => why_not = BuildError::TooLarge,
            Err(other) => return Err(other),
        }
    }
    let Some(newest) = newest else {
        return Err(why_not);
    };
    if record {
        asked.data = record_note(&PAYMENT_RECORD).map_err(BuildError::Text)?;
        asked.rest.required = true;
    }
    let mut inputs = vec![newest];
    inputs.extend(keep.into_iter().filter(|c| *c != newest));
    fill(inputs, &more, &asked, lock_time)?.ok_or(why_not)
}

/// The end of a notebook.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    pub transaction: Unsigned,
    /// The sats of the coins that it does not spend: too small, or from somebody else
    /// and not in a block yet. The app says how much that is.
    pub stays: u64,
    /// These coins.
    pub left: Vec<Coin>,
    /// Those of them that could go along if there were room: more than [`MAX_INPUTS`],
    /// and joining them does not pay.
    pub beyond: Vec<Coin>,
}

/// Ends the notebook (6.3): `payouts` are paid, and `rest_to` gets what is left.
/// `coins` are all coins of the notebook. Spent are `first` and every other one in a
/// block that brings more than its input costs, those of mailboxes too.
///
/// [`BuildError::JoinFirst`] if that is more than [`MAX_INPUTS`].
/// [`BuildError::NotInABlock`] while a coin of the note chain waits that a transaction
/// of the notebook made; `facts` say whose it is. So also after [`join_before_end`]
/// until all joins are in blocks: nodes refuse an end behind more than 101,000 vB that
/// wait, and a join has up to 68,000. As `first` the chain's newest coin may wait, and
/// one from somebody else.
pub fn end(
    first: LastInput,
    coins: &[Coin],
    payouts: Vec<TxOut>,
    rest_to: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
    facts: &Facts<'_>,
) -> Result<End, BuildError> {
    relayed(&payouts)?;
    let plan = BeforeEnd::plan(coins, &first, fee_rate, facts)?;
    let first = find(coins, &first.coin().outpoint)?;
    if !plan.joins.is_empty() {
        return Err(BuildError::JoinFirst);
    }
    if let Some(coin) = plan.waits {
        return Err(BuildError::NotInABlock(coin));
    }
    let mut inputs = vec![first];
    let mut others = plan.worth.into_iter().filter(|c| *c != first);
    inputs.extend(others.by_ref().take(MAX_INPUTS - 1));
    let beyond: Vec<Coin> = others.collect();
    let left = [plan.left_out, beyond.clone()].concat();
    let asked = Asked {
        recipients: payouts,
        rest: Rest {
            script: rest_to,
            required: true,
        },
        data: record_note(&END_RECORD).map_err(BuildError::Text)?,
        fee_rate,
        ends: true,
    };
    let transaction = assemble(&inputs, &asked, lock_time)?.ok_or(BuildError::NotEnoughMoney)?;
    let stays = worth_of(coins)? - worth_of(&inputs)?;
    Ok(End {
        transaction,
        stays,
        left,
        beyond,
    })
}

/// Whether a coin brings more than its input costs (4.6). Only such coins are moved
/// or go along with an end: a stranger can put any number of others beside them.
pub fn pays_for_itself(sats: u64, fee_rate: FeeRate) -> bool {
    sats > fee_rate.fee(INPUT_VSIZE)
}

fn worth_of(coins: &[Coin]) -> Result<u64, BuildError> {
    sum(coins.iter().map(|c| c.sats)).ok_or(BuildError::Amounts)
}

/// What has to happen before an end (6.3).
struct BeforeEnd {
    /// The coins that go along, the largest first, without an input 0 that has a place
    /// of its own.
    worth: Vec<Coin>,
    /// The coins of each join. Empty when the end can be made, or has to wait.
    joins: Vec<Vec<Coin>>,
    /// A coin that the notebook paid to itself and that is not in a block yet.
    waits: Option<Outpoint>,
    /// The coins that stay in any case.
    left_out: Vec<Coin>,
    /// Those of `worth` that stay when all joins are made, as far as is known.
    beyond: Vec<Coin>,
}

impl BeforeEnd {
    fn plan(
        coins: &[Coin],
        first: &LastInput,
        fee_rate: FeeRate,
        facts: &Facts<'_>,
    ) -> Result<Self, BuildError> {
        all_different(coins)?;
        let first_coin = find(coins, &first.coin().outpoint)?;
        // Input 0 has a place of its own if it is not one of `worth`: the newest coin,
        // or a small one.
        let apart = first.continues() || !pays_for_itself(first_coin.sats, fee_rate);
        let (mut worth, mut left_out, mut waits) = (Vec::new(), Vec::new(), None);
        for coin in coins {
            let is_first = *coin == first_coin;
            // An own coin stops the end, however small: at a lower fee rate it was worth
            // joining. One that is input 0 and starts a chain can be a join as well. A
            // stranger can pay the note chain too, but must not stop anything.
            let is_newest = is_first && first.continues();
            let not_asked = coin.confirmed || coin.place.is_received() || is_newest;
            let own_waits = !not_asked && !facts.waits_on_others(coin)?;
            if own_waits {
                waits.get_or_insert(coin.outpoint);
            }
            if is_first && apart {
                continue;
            }
            // Somebody else can replace a payment that waits, and the end with it.
            let may_go = coin.confirmed || own_waits || is_first;
            if may_go && pays_for_itself(coin.sats, fee_rate) {
                worth.push(*coin);
            } else {
                left_out.push(*coin);
            }
        }
        largest_first(&mut worth);
        let room = MAX_INPUTS - usize::from(apart);

        let ready: Vec<Coin> = worth.iter().filter(|c| c.confirmed).copied().collect();
        let mut left = worth.len();
        let mut joins = Vec::new();
        for some in ready.chunks(MAX_INPUTS) {
            if left <= room || some.len() == 1 || moved(some, fee_rate)?.is_none() {
                break;
            }
            left -= some.len() - 1;
            joins.push(some.to_vec());
        }
        // What waits may still be joined.
        let beyond = if waits.is_some() {
            0
        } else {
            left.saturating_sub(room)
        };
        Ok(BeforeEnd {
            joins,
            waits,
            left_out,
            beyond: worth[worth.len() - beyond..].to_vec(),
            worth,
        })
    }
}

/// Transactions without data outputs that pay coins to the notebook itself, made one
/// after the other: each to its own next address of the note chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moves {
    /// The next one. When it is sent, take its coins out of the list, add what it
    /// left, and ask again. `None`: nothing is left to do.
    pub next: Option<Unsigned>,
    /// How many follow after it.
    pub then: usize,
    /// The sats of the coins that stay where they are, because they are too small or
    /// not in a block yet. The app says how much that is. Before an end it is an
    /// ESTIMATE: input 0 is chosen again after each join, and coins get into blocks.
    /// What counts is [`End::stays`].
    pub stays: u64,
    /// These coins.
    pub left: Vec<Coin>,
    /// As [`End::beyond`], and as much an estimate. Empty for the emptying step.
    pub beyond: Vec<Coin>,
}

impl Moves {
    fn first_of(
        made: &[Vec<Coin>],
        left_out: Vec<Coin>,
        beyond: Vec<Coin>,
        change: Vec<u8>,
        fee_rate: FeeRate,
        lock_time: u32,
    ) -> Result<Self, BuildError> {
        let left = [left_out, beyond.clone()].concat();
        let next = match made.first() {
            Some(coins) => {
                let next = move_coins(coins, change, fee_rate, lock_time)?;
                Some(next.ok_or(BuildError::NotEnoughMoney)?)
            }
            None => None,
        };
        Ok(Moves {
            next,
            then: made.len().saturating_sub(1),
            stays: worth_of(&left)?,
            left,
            beyond,
        })
    }
}

/// The joins before an end with more coins than fit (6.3). `coins` are all coins of
/// the notebook, and `first` is what [`super::coins::end_input`] chose from them. If
/// that is the chain's newest coin it is never joined, and coins that wait are not
/// either; `facts` as in [`end`]. Ask for `first` again each time. When there is
/// nothing (more) to join, `next` is `None`: then [`end`], which says itself if it has
/// to wait for a block.
pub fn join_before_end(
    first: LastInput,
    coins: &[Coin],
    change: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
    facts: &Facts<'_>,
) -> Result<Moves, BuildError> {
    let plan = BeforeEnd::plan(coins, &first, fee_rate, facts)?;
    Moves::first_of(&plan.joins, plan.left_out, plan.beyond, change, fee_rate, lock_time)
}

/// Pays coins to the next address of the note chain, without data outputs.
fn move_coins(
    coins: &[Coin],
    change: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
) -> Result<Option<Unsigned>, BuildError> {
    let asked = Asked {
        recipients: Vec::new(),
        rest: Rest {
            script: change,
            required: true,
        },
        data: Vec::new(),
        fee_rate,
        ends: false,
    };
    assemble(coins, &asked, lock_time)
}

/// What a transaction of the emptying step or a join leaves of these coins (4.6).
/// `None`: it is not made, because that is less than 294 sats or does not pay for
/// itself.
fn moved(coins: &[Coin], fee_rate: FeeRate) -> Result<Option<u64>, BuildError> {
    let any_change = [&[0, 20][..], &[0; 20]].concat();
    let left = move_coins(coins, any_change, fee_rate, 0)?.and_then(|t| t.rest);
    Ok(left.filter(|sats| pays_for_itself(*sats, fee_rate)))
}

/// Pays the coin of [`super::coins::NoteInput::PayToNotebookFirst`] to the
/// notebook (4.2). The new coin may start a chain.
pub fn pay_to_notebook(
    coin: Coin,
    change: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
) -> Result<Unsigned, BuildError> {
    move_coins(&[coin], change, fee_rate, lock_time)?.ok_or(BuildError::NotEnoughMoney)
}

/// Coins that moved inside the notebook once more, with a higher fee: for a waiting
/// transaction of [`pay_to_notebook`], [`empty_mailboxes`] or [`join_before_end`] (4.6).
/// `coins` are exactly those that it spends, in the same order, and `change` is its
/// output, so only one of the two can be in a block. Only the amount gets smaller.
///
/// `chain` is as if the old one had not been made; the chain's newest coin is refused here
/// too. [`BuildError::NotEnoughMoney`] if what is left would not pay for itself. What nodes
/// ask of the fee is for the caller, as in [`Draft::build`].
pub fn move_again(
    chain: OpenChain,
    coins: &[Coin],
    change: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
    facts: &Facts<'_>,
) -> Result<Unsigned, BuildError> {
    match chain {
        OpenChain::At(newest) if coins.iter().any(|c| c.outpoint == newest) => {
            return Err(BuildError::NewestCoin(newest));
        }
        OpenChain::At(_) => {}
        OpenChain::None => none_continues(coins, facts)?,
    }
    moved(coins, fee_rate)?.ok_or(BuildError::NotEnoughMoney)?;
    move_coins(coins, change, fee_rate, lock_time)?.ok_or(BuildError::NotEnoughMoney)
}

/// The emptying step before the next card (4.6): one or more transactions, over the
/// coins of the mailboxes up to that card that are in blocks and bring more than their
/// inputs cost. `coins` are all coins of the notebook. Without a transaction the card
/// is made at once.
///
/// If no chain is said to be open, every coin that would be moved is asked for as in
/// [`super::coins::note_input`], and one that continues a chain stops it.
///
/// [`BuildError::NewestCoin`] if there is something to move and the chain's newest
/// coin lies on one of these mailboxes: nothing is moved before that coin has gone.
pub fn empty_mailboxes(
    chain: OpenChain,
    coins: &[Coin],
    cards: Cards,
    change: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
    facts: &Facts<'_>,
) -> Result<Moves, BuildError> {
    all_different(coins)?;
    let (made, stays) = emptying(coins, cards, fee_rate)?;
    match chain {
        OpenChain::At(newest) => {
            let newest = find(coins, &newest)?;
            if !made.is_empty() && cards.empties_now(newest.place) {
                return Err(BuildError::NewestCoin(newest.outpoint));
            }
        }
        OpenChain::None => none_continues(made.iter().flatten(), facts)?,
    }
    Moves::first_of(&made, stays, Vec::new(), change, fee_rate, lock_time)
}

/// The coins of each transaction of the emptying step, and those that stay.
pub(super) fn emptying(
    coins: &[Coin],
    cards: Cards,
    fee_rate: FeeRate,
) -> Result<(Vec<Vec<Coin>>, Vec<Coin>), BuildError> {
    let there = coins.iter().filter(|c| cards.empties_now(c.place));
    let (mut worth, left_out): (Vec<Coin>, Vec<Coin>) =
        there.partition(|c| c.confirmed && pays_for_itself(c.sats, fee_rate));
    largest_first(&mut worth);
    let mut made = Vec::new();
    let mut rest = worth.as_slice();
    // After one that is too small only smaller ones would follow.
    while !rest.is_empty() {
        let (some, more) = rest.split_at(rest.len().min(MAX_INPUTS));
        if moved(some, fee_rate)?.is_none() {
            break;
        }
        made.push(some.to_vec());
        rest = more;
    }
    Ok((made, [rest, &left_out].concat()))
}
