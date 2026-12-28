//! The backward walk from a note of an unknown sender (9.4). It is a hint: it checks no
//! signature and no block, so a source can lead it to any card. [`super::walk::forward`]
//! from the card it finds is the proof, and also then the owner of the card is a stranger
//! until the short code is compared.
//!
//! As the forward walk it asks for nothing itself. It keeps one id at a time.

use super::card_record::{CardRecord, Recorded};
use super::contact::PlacedCard;
use super::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use super::shape::passes_on_to;
use super::signed::fetched;
use super::walk::Fetched;
use crate::Network;

/// The most steps back (9.4).
pub const STEPS_BACK: usize = 50;

/// What comes next: a question to the source, or the result.
#[derive(Debug)]
pub enum Back {
    Transaction(AskEarlier),
    Done(Hint),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hint {
    Found(Candidate),
    /// The chain starts behind the last card record there is, or there is none.
    StartOfChain,
    /// A transaction is missing, or there was no card in [`STEPS_BACK`] steps.
    NotChecked,
}

/// The nearest card record before a note. Nothing about it is proven, and it is no
/// [`super::walk::Walk`], which is what says who a note is from. This compiles:
///
/// ```
/// use notes_core::note_format::{contact::PlacedCard, sender::Sender, walk::Walk};
/// fn shown(sender: &Sender, card: &PlacedCard, walk: &Walk) {
///     let _ = sender.shown(&[7; 32], card, walk);
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{contact::PlacedCard, hint::Candidate, sender::Sender};
/// fn shown(sender: &Sender, card: &PlacedCard, found: &Candidate) {
///     let _ = sender.shown(&[7; 32], card, found);
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate(CardRecord);

impl Candidate {
    /// The card of a stranger, to run the forward walk from and to show its short code.
    /// `None` if only its hash is on the chain: then a card exists, and no more is known.
    pub fn strangers_card(&self) -> Option<PlacedCard> {
        match &self.0.recorded {
            Recorded::Card(card) => Some(PlacedCard {
                card: card.clone(),
                origin: self.0.origin,
                carrier: self.0.carrier,
            }),
            Recorded::Hash(_) => None,
        }
    }

    /// The transaction with the card or its hash.
    pub fn carrier(&self) -> &Txid {
        &self.0.carrier
    }
}

/// Asks for the transaction before the one looked at.
#[derive(Debug)]
pub struct AskEarlier {
    network: Network,
    /// What input 0 of the one looked at spends.
    coin: Outpoint,
    left: usize,
}

/// Starts at `note`, which may carry a card record itself.
pub fn backward(note: &ParsedTx, network: Network) -> Back {
    backward_within(STEPS_BACK, note, network)
}

/// The same with another limit, for the tests.
pub(super) fn backward_within(steps: usize, note: &ParsedTx, network: Network) -> Back {
    look_at(note, network, steps)
}

fn look_at(tx: &ParsedTx, network: Network, left: usize) -> Back {
    if let Some(record) = CardRecord::of(tx, network) {
        return Back::Done(Hint::Found(Candidate(record)));
    }
    let Some(left) = left.checked_sub(1) else {
        return Back::Done(Hint::NotChecked);
    };
    Back::Transaction(AskEarlier {
        network,
        coin: tx.inputs()[0].spends,
        left,
    })
}

impl AskEarlier {
    pub fn txid(&self) -> Txid {
        split_outpoint(&self.coin).0
    }

    pub fn answer(self, answer: Fetched<'_>) -> Back {
        let tx = match answer {
            Fetched::Raw(raw) => fetched(&self.txid(), raw),
            Fetched::NotThere | Fetched::NoAnswer => None,
        };
        let Some(tx) = tx else {
            return Back::Done(Hint::NotChecked);
        };
        // Only over a step, and only through its change.
        if passes_on_to(&tx) != Some(self.coin) {
            return Back::Done(Hint::StartOfChain);
        }
        look_at(&tx, self.network, self.left)
    }
}
