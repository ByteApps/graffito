//! The shape of a transaction (4.4), and with the payloads what it is to the
//! format: a payment, a step of a chain (4.2), or not a note.

use super::output::{read_output, DataOutput};
use super::parse::{Outpoint, ParsedTx};
use super::read::{read_note, Note};
use super::record::END_RECORD;
use crate::tx::TxOut;

/// What 4.4 finds, before any look at a text or a kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shape<'a> {
    /// No data output. It has no change in the sense of the format.
    Payment,
    NotANote,
    /// The layout of 4.1.
    WithChange {
        recipients: &'a [TxOut],
        /// The index of the change.
        change: usize,
        payloads: Vec<&'a [u8]>,
        /// The change of an outside payer, behind the data outputs.
        payer_change: Option<&'a TxOut>,
    },
    /// The first payload ends the notebook (6.3). There is no change.
    End {
        payouts: &'a [TxOut],
        payloads: Vec<&'a [u8]>,
    },
}

/// `00 14` and 20 bytes.
pub fn is_p2wpkh(script: &[u8]) -> bool {
    script.len() == 22 && script.starts_with(&[0, 20])
}

pub fn shape(tx: &ParsedTx) -> Shape<'_> {
    let outputs = tx.outputs();
    let is_data = |o: &TxOut| read_output(&o.script_pubkey) != DataOutput::Other;
    let Some(first) = outputs.iter().position(is_data) else {
        return Shape::Payment;
    };
    let (before, rest) = outputs.split_at(first);
    let (data, after) = rest.split_at(rest.iter().take_while(|o| is_data(o)).count());
    if after.iter().any(is_data) {
        return Shape::NotANote;
    }
    let mut payloads = Vec::with_capacity(data.len());
    for output in data {
        match read_output(&output.script_pubkey) {
            DataOutput::Payload(p) if output.value == 0 => payloads.push(p),
            _ => return Shape::NotANote,
        }
    }

    if payloads[0].starts_with(&END_RECORD) {
        return if before.is_empty() || !after.is_empty() {
            Shape::NotANote
        } else {
            Shape::End {
                payouts: before,
                payloads,
            }
        };
    }
    if after.len() > usize::from(tx.inputs().len() > 1) {
        return Shape::NotANote;
    }
    match before.split_last() {
        Some((change, recipients)) if is_p2wpkh(&change.script_pubkey) => Shape::WithChange {
            recipients,
            change: recipients.len(),
            payloads,
            payer_change: after.first(),
        },
        _ => Shape::NotANote,
    }
}

/// What a whole transaction is (4.4, then 6.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Class {
    /// No data output. It breaks a chain whose newest coin it spends.
    Payment,
    /// An ordinary payment too, whatever its data outputs hold.
    NotANote,
    /// A step that passes the chain on to its change. [`Note::Payment`] is shown as
    /// an ordinary payment, [`Note::CannotRead`] as a note that cannot be read.
    Step { note: Note, change: usize },
    /// A step that ends the chain, also when the note is [`Note::CannotRead`].
    End { note: Note },
}

impl Class {
    /// Whether the transaction is a step of a chain (4.2).
    pub fn is_step(&self) -> bool {
        matches!(self, Class::Step { .. } | Class::End { .. })
    }
}

pub fn classify(tx: &ParsedTx) -> Class {
    let (to, payloads, change) = match shape(tx) {
        Shape::Payment => return Class::Payment,
        Shape::NotANote => return Class::NotANote,
        Shape::WithChange {
            recipients,
            change,
            payloads,
            ..
        } => (recipients, payloads, Some(change)),
        Shape::End { payouts, payloads } => (payouts, payloads, None),
    };
    let to: Vec<&[u8]> = to.iter().map(|o| o.script_pubkey.as_slice()).collect();
    match (read_note(&payloads, &to), change) {
        (Note::NotANote, _) => Class::NotANote,
        (note, Some(change)) => Class::Step { note, change },
        (note, None) => Class::End { note },
    }
}

/// Where the chain goes on: the change of a step (4.2). `None` for what is no
/// step, and for an end.
pub fn passes_on_to(tx: &ParsedTx) -> Option<Outpoint> {
    match classify(tx) {
        Class::Step { change, .. } => tx.outpoint(change),
        _ => None,
    }
}
