//! Card and card-hash records on the chain: which ones count (7.6), and the list
//! of those this app wrote.

use super::card::{Card, CardError, CardHash};
use super::coins::Facts;
use super::own_cards::OwnCard;
use super::parse::{Outpoint, ParsedTx, Txid};
use super::read::Note;
use super::record::Trailer;
use super::shape::{classify, Class};
use super::BuildError;
use crate::Network;

/// A card record (kind 03) or a card-hash record (kind 06) that counts. Only
/// [`Self::of`] makes one, for contacts and for the owner alike, so nobody can show
/// the contacts a record that the owner's app does not report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardRecord {
    pub(super) recorded: Recorded,
    pub(super) origin: Outpoint,
    pub(super) carrier: Txid,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recorded {
    Card(Card),
    /// Which card is behind it only its owner sees, or who has the card.
    Hash(CardHash),
}

impl CardRecord {
    /// The record of a transaction. `None` if it has none, or one in a layout that
    /// cannot be read: that brings no card, no promise and no proof. A card that
    /// fails 7.4 for `network` is such a one.
    pub fn of(tx: &ParsedTx, network: Network) -> Option<Self> {
        let Class::Step { note, .. } = classify(tx) else {
            return None;
        };
        let recorded = match note {
            Note::UncheckedCard(card) => Recorded::Card(card.check(network).ok()?),
            Note::CardHash(hash)
            | Note::Public {
                trailer: Some(Trailer::CardHash(hash)),
                ..
            } => Recorded::Hash(hash),
            _ => return None,
        };
        Some(CardRecord {
            recorded,
            origin: tx.inputs()[0].spends,
            carrier: tx.txid(),
        })
    }

    pub fn recorded(&self) -> &Recorded {
        &self.recorded
    }

    /// What input 0 of the transaction spends (7.2).
    pub fn origin(&self) -> &Outpoint {
        &self.origin
    }

    /// The transaction.
    pub fn carrier(&self) -> &Txid {
        &self.carrier
    }

    pub fn hash(&self) -> CardHash {
        match &self.recorded {
            Recorded::Card(card) => card.hash(&self.origin),
            Recorded::Hash(hash) => *hash,
        }
    }
}

/// The card records of the notebook's own chain (3.3), in the order of `txs`. Every
/// own transaction of the account is asked for, of ended and broken chains too.
/// [`BuildError::MissingTransaction`] if it cannot be told whether one is own.
pub fn own_card_records<'t>(
    txs: impl IntoIterator<Item = &'t ParsedTx>,
    facts: &Facts<'_>,
) -> Result<Vec<CardRecord>, BuildError> {
    let mut own = Vec::new();
    for tx in txs {
        if let Some(record) = CardRecord::of(tx, facts.cards_written.network) {
            if facts.is_own_transaction(tx)? {
                own.push(record);
            }
        }
    }
    Ok(own)
}

/// The cards that this app made and recorded itself (7.6). Only an [`OwnCard`] gets
/// in, so only a card that comes from the phrase and passed 7.4. This compiles:
///
/// ```
/// use notes_core::note_format::{card_record::WrittenCards, own_cards::OwnCard};
/// fn wrote(list: &mut WrittenCards, card: &OwnCard, origin: &[u8; 36]) {
///     list.add(card, origin).unwrap();
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{card::Card, card_record::WrittenCards};
/// fn wrote(list: &mut WrittenCards, card: &Card, origin: &[u8; 36]) {
///     list.add(card, origin).unwrap();
/// }
/// ```
///
/// It cannot be read from a file. What to save for each card is its number, name,
/// promise and origin; [`super::own_cards::OwnCards`] makes the card again, and
/// [`Self::add`] takes it.
#[derive(Debug, Clone)]
pub struct WrittenCards {
    network: Network,
    hashes: Vec<CardHash>,
}

impl WrittenCards {
    /// None yet. Also for a notebook that never has a card (3.1).
    pub fn new(network: Network) -> Self {
        WrittenCards {
            network,
            hashes: Vec::new(),
        }
    }

    /// A hash as the vectors give it, also of what is no card.
    #[cfg(test)]
    pub(super) fn for_test(network: Network, hashes: Vec<CardHash>) -> Self {
        WrittenCards { network, hashes }
    }

    /// `origin` is input 0 of the transaction that carries the card or its hash.
    /// Before that transaction is handed to the network.
    pub fn add(&mut self, card: &OwnCard, origin: &Outpoint) -> Result<(), CardError> {
        if card.card().network() != self.network {
            return Err(CardError::OtherNetwork);
        }
        let hash = card.card().hash(origin);
        if !self.hashes.contains(&hash) {
            self.hashes.push(hash);
        }
        Ok(())
    }

    /// Whether this app wrote the card of an own record. Any other one is shown to
    /// the owner as "a card you did not make here", with its name if it has one.
    pub fn wrote(&self, record: &CardRecord) -> bool {
        self.hashes.contains(&record.hash())
    }

    /// The same for a transaction. A record that does not count is none of ours.
    pub(super) fn wrote_the_card_of(&self, tx: &ParsedTx) -> bool {
        CardRecord::of(tx, self.network).is_some_and(|record| self.wrote(&record))
    }
}
