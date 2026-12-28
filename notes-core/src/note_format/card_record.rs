//! Card and card-hash records on the chain: which ones count (7.6), and the list
//! of those this app wrote.

use super::card::{Card, CardError, CardHash};
use super::coins::Facts;
use super::contact::Standing;
use super::own_cards::{AfterRestore, OwnCard};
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

/// All card records of the notebook's own chain, the oldest first. Only
/// [`own_card_records`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnCardRecords(pub(super) Vec<CardRecord>);

impl core::ops::Deref for OwnCardRecords {
    type Target = [CardRecord];

    fn deref(&self) -> &[CardRecord] {
        &self.0
    }
}

/// The card records of the notebook's own chain (3.3). Every own transaction of the
/// account is asked for, of ended and broken chains too, each with where it stands: that
/// gives the order (9.7), whatever the order of `txs`. Only those that wait stay in the
/// order given, which MUST be that of the chain.
/// [`BuildError::MissingTransaction`] if it cannot be told whether one is own.
pub fn own_card_records<'t>(
    txs: impl IntoIterator<Item = (&'t ParsedTx, Standing)>,
    facts: &Facts<'_>,
) -> Result<OwnCardRecords, BuildError> {
    let mut own = Vec::new();
    for (tx, standing) in txs {
        if let Some(record) = CardRecord::of(tx, facts.cards_written.network) {
            if facts.is_own_transaction(tx)? {
                own.push((standing, record));
            }
        }
    }
    own.sort_by_key(|(standing, _)| *standing);
    let records = own.into_iter().map(|(_, record)| record);
    Ok(OwnCardRecords(records.collect()))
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
/// [`Self::add`] takes it, in the order they were written. After a restore the list comes
/// from [`Self::restored`] instead, and again on every start for as long as
/// [`Self::present`] is [`Present::NotKnown`]: the saved cards do not say that.
#[derive(Debug, Clone)]
pub struct WrittenCards {
    network: Network,
    hashes: Vec<CardHash>,
    newest: Newest,
}

#[derive(Debug, Clone)]
enum Newest {
    /// No card is written.
    None,
    /// There is one, or there may be, and it is not known which.
    NotKnown,
    /// The one added last, with its origin.
    Card(OwnCard, Outpoint),
}

/// What a private note says of the notebook's own card (8.5).
#[derive(Debug, Clone, Copy)]
pub enum Present<'a> {
    /// It names this one.
    Card(PresentCard<'a>),
    /// It names none.
    NoCard(NoCard<'a>),
    /// The newest card is not known. Nothing private is sealed to contacts: the app
    /// records a card again first (7.8).
    NotKnown,
}

/// The notebook's present card with its origin, to be named in a private note (8.5).
/// Only [`WrittenCards::present`] makes one, and the list cannot change while it is held.
#[derive(Debug, Clone, Copy)]
pub struct PresentCard<'a> {
    card: &'a OwnCard,
    origin: &'a Outpoint,
}

impl<'a> PresentCard<'a> {
    pub fn card(&self) -> &'a OwnCard {
        self.card
    }

    pub fn origin(&self) -> &'a Outpoint {
        self.origin
    }
}

/// That the notebook has written no card. Made as [`PresentCard`].
#[derive(Debug, Clone, Copy)]
pub struct NoCard<'a> {
    written: &'a WrittenCards,
}

impl NoCard<'_> {
    pub fn network(&self) -> Network {
        self.written.network
    }
}

impl WrittenCards {
    /// None yet. Only for a notebook made on this device, and for one that never has a
    /// card (3.1). A notebook that comes from a phrase starts with [`Self::before_restore`].
    pub fn new(network: Network) -> Self {
        WrittenCards {
            network,
            hashes: Vec::new(),
            newest: Newest::None,
        }
    }

    /// For the [`Facts`] of [`own_card_records`], until there is an [`AfterRestore`].
    pub fn before_restore(network: Network) -> Self {
        WrittenCards {
            newest: Newest::NotKnown,
            ..Self::new(network)
        }
    }

    /// The own cards that a restore found. A hash that fits none is one the app cannot
    /// name, so after it [`Self::present`] is [`Present::NotKnown`] until a card is found
    /// for a later record or added. It is not taken for written here: [`Self::wrote`]
    /// stays false for it. A card of another phrase is not the notebook's (7.6) and
    /// changes nothing.
    pub fn restored(found: &AfterRestore) -> Self {
        let mut written = Self::new(found.network());
        for (record, own) in found.cards() {
            match (own, &record.recorded) {
                (Some(card), _) => written
                    .add(card, &record.origin)
                    .expect("the cards of one notebook"),
                (None, Recorded::Hash(_)) => written.newest = Newest::NotKnown,
                (None, Recorded::Card(_)) => {}
            }
        }
        written
    }

    /// A hash as the vectors give it, also of what is no card.
    #[cfg(test)]
    pub(super) fn for_test(network: Network, hashes: Vec<CardHash>) -> Self {
        WrittenCards {
            network,
            hashes,
            newest: Newest::NotKnown,
        }
    }

    /// `origin` is input 0 of the transaction that carries the card or its hash.
    /// Before that transaction is handed to the network. The card is the present one from
    /// then on, also while that transaction waits: later notes spend its change. If that
    /// transaction can never get into a block, the list is built again without the card.
    pub fn add(&mut self, card: &OwnCard, origin: &Outpoint) -> Result<(), CardError> {
        if card.card().network() != self.network {
            return Err(CardError::OtherNetwork);
        }
        let hash = card.card().hash(origin);
        if !self.hashes.contains(&hash) {
            self.hashes.push(hash);
        }
        self.newest = Newest::Card(card.clone(), *origin);
        Ok(())
    }

    /// The card that private notes name (8.5): the last one added.
    pub fn present(&self) -> Present<'_> {
        match &self.newest {
            Newest::Card(card, origin) => Present::Card(PresentCard { card, origin }),
            Newest::None => Present::NoCard(NoCard { written: self }),
            Newest::NotKnown => Present::NotKnown,
        }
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
