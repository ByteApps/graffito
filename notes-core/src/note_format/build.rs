//! Unsigned transactions of the note format (4.1, 4.6, 6.3): what is asked for,
//! the coins and the fee rate in, the outputs in the order of the format out.
//!
//! A sealed note opens only with the input 0 it was sealed for (8.1). So a
//! [`Draft`] is made from a [`FirstInput`] and holds it: there is no other way to
//! seal, and none to build a draft with another input 0.
//!
//! All inputs are P2WPKH coins of the notebook. An outside payer, whose coins
//! and change 4.1 allows too, is not built here.

use super::coins::{all_different, find, largest_first, Cards, Coin, FirstInput};
use super::output::{public_note, read_output, record_note, DataOutput};
use super::parse::{split_outpoint, Outpoint, ParsedTx};
use super::read::Note;
use super::record::{Trailer, END_RECORD, PAYMENT_RECORD};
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
/// The sequence number of every input (4.2). [`Transaction`] writes it.
const SEQUENCE: u32 = 0xffff_fffd;
const VERSION: i32 = 2;
/// Witness of a P2WPKH input: two items, a signature of at most 72 bytes with
/// its last byte, and a public key.
const MAX_SIGNATURE: usize = 72;
const PUBLIC_KEY: usize = 33;
const INPUT_WITNESS: u64 = (1 + 1 + MAX_SIGNATURE + 1 + PUBLIC_KEY) as u64;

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
    /// Public text, to nobody or to recipients.
    pub fn public(
        first: FirstInput,
        recipients: Vec<TxOut>,
        text: &str,
        trailer: Option<Trailer>,
    ) -> Result<Self, BuildError> {
        let data = public_note(text, trailer).map_err(BuildError::Text)?;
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

    /// The hash of the own card, in a transaction of its own. The card's origin has
    /// to be the outpoint of `first` (7.2).
    pub fn card_hash(first: FirstInput, hash: [u8; 32]) -> Result<Self, BuildError> {
        let record = Trailer::CardHash(hash).to_bytes();
        let data = record_note(&record).map_err(BuildError::Text)?;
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
    /// recipients and change address. `coins` has every coin the step spends.
    /// Refused for what this version does not write, for an end (use [`end`]
    /// again) and for a payment (use [`payment`] with `keep`).
    pub fn to_replace(step: &ParsedTx, coins: &[Coin]) -> Result<Self, BuildError> {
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
        for input in step.inputs() {
            spent.push(find(coins, &input.spends)?);
        }
        let first = FirstInput::of_own_step(spent.remove(0));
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
    pub chain: PaymentChain,
    /// The coins of the payment that is replaced. All of them stay.
    pub keep: &'a [Outpoint],
}

/// The chain that a payment must not break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaymentChain {
    /// There is no open chain.
    None,
    /// An open chain, and no own card or card-hash record in the notebook, so
    /// nobody can follow it: its newest coin is spent without a record.
    WithoutCard(FirstInput),
    WithCard(FirstInput),
}

/// A payment without a text (4.6): from other coins, without data, when they are
/// enough; otherwise from the newest coin, with the payment record when a contact
/// may follow the chain. The same coins always give the same payment.
///
/// [`BuildError::NotEnoughMoney`]: pay less, or end the notebook. `change` as in
/// [`Draft::build`], also when none turns out to be left.
pub fn payment(
    pay: &Payment<'_>,
    change: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
) -> Result<Unsigned, BuildError> {
    relayed(core::slice::from_ref(pay.to))?;
    plan_payment(pay, change, fee_rate, lock_time)
}

/// [`payment`] without the check of the amount.
pub(super) fn plan_payment(
    pay: &Payment<'_>,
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
    let (newest, record) = match pay.chain {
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
    if !newest.is_some_and(|n| keep.contains(&n)) {
        if let Some(unsigned) = fill(keep.clone(), &more, &asked, lock_time)? {
            return Ok(unsigned);
        }
    }
    let Some(newest) = newest else {
        return Err(BuildError::NotEnoughMoney);
    };
    if record {
        asked.data = record_note(&PAYMENT_RECORD).map_err(BuildError::Text)?;
        asked.rest.required = true;
    }
    let mut inputs = vec![newest];
    inputs.extend(keep.into_iter().filter(|c| *c != newest));
    fill(inputs, &more, &asked, lock_time)?.ok_or(BuildError::NotEnoughMoney)
}

/// Ends the notebook (6.3): every coin of `coins` is spent, `payouts` are paid,
/// and `rest_to` gets what is left.
pub fn end(
    first: FirstInput,
    coins: &[Coin],
    payouts: Vec<TxOut>,
    rest_to: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
) -> Result<Unsigned, BuildError> {
    relayed(&payouts)?;
    let first = find(coins, &first.coin.outpoint)?;
    let mut others = coins.to_vec();
    others.retain(|c| *c != first);
    largest_first(&mut others);
    let inputs = [vec![first], others].concat();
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
    assemble(&inputs, &asked, lock_time)?.ok_or(BuildError::NotEnoughMoney)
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

/// The emptying step before the next card (4.6). `None`: there is nothing on the
/// mailboxes up to that card, or too little to move. The card is then made
/// without it.
pub fn empty_mailboxes(
    coins: &[Coin],
    cards: Cards,
    change: Vec<u8>,
    fee_rate: FeeRate,
    lock_time: u32,
) -> Result<Option<Unsigned>, BuildError> {
    let mut coins = coins.to_vec();
    coins.retain(|c| cards.empties_now(c.place));
    largest_first(&mut coins);
    move_coins(&coins, change, fee_rate, lock_time)
}

/// [`empty_mailboxes`], to know whether there is one.
pub(super) fn emptied(
    coins: &[Coin],
    cards: Cards,
    fee_rate: FeeRate,
) -> Result<Option<Unsigned>, BuildError> {
    let any_change = [&[0, 20][..], &[0; 20]].concat();
    empty_mailboxes(coins, cards, any_change, fee_rate, 0)
}
