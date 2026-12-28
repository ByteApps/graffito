//! Card and card-hash records on the chain: which ones count (7.6), and the list
//! of those this app wrote.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::card::{Card, CardError, CardHash};
use super::coins::Facts;
use super::contact::Standing;
use super::own_cards::{AfterRestore, OwnCard, OwnCards};
use super::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use super::read::Note;
use super::record::Trailer;
use super::shape::{classify, Class};
use super::signed::Signed;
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
/// gives the order (9.7), whatever the order of `txs`. Those that wait come last, in the
/// order of [`waiting_order`].
///
/// Each one is signed at input 0, the coin of the notebook. A source needs no key to make up
/// a transaction that spends an own coin, and could put a card record at the end of the
/// list with it. That holds for one said to be in a block too: only that word is trusted
/// (9.5), not that the owner signed. One that does not pass 9.2 is left out, and here the
/// record of one that was checked at another input: that does not make it an own one (4.4).
/// If the transaction before it is missing it is not left out: then there is no list.
///
/// [`BuildError::MissingTransaction`] if it cannot be told whether one is own.
///
/// ```
/// use notes_core::note_format::{card_record::*, coins::Facts, contact::Standing, signed::Signed};
/// fn list(tx: &Signed, facts: &Facts) {
///     let _ = own_card_records([(tx, Standing::Waiting)], facts);
/// }
/// ```
///
/// ```compile_fail,E0271
/// use notes_core::note_format::{card_record::*, coins::Facts, contact::Standing, parse::ParsedTx};
/// fn list(tx: &ParsedTx, facts: &Facts) {
///     let _ = own_card_records([(tx, Standing::Waiting)], facts);
/// }
/// ```
pub fn own_card_records<'t>(
    txs: impl IntoIterator<Item = (&'t Signed, Standing)>,
    facts: &Facts<'_>,
) -> Result<OwnCardRecords, BuildError> {
    let (mut own, mut waiting) = (Vec::new(), BTreeMap::new());
    let mut waiting_own = BTreeMap::new();
    for (signed, standing) in txs {
        let tx = signed.tx();
        if standing == Standing::Waiting {
            // It may stand between two own ones that wait, whatever input was checked.
            waiting.insert(tx.txid(), tx);
        }
        if signed.input() != 0 {
            continue;
        }
        if let Some(record) = CardRecord::of(tx, facts.cards_written.network) {
            if facts.is_own_transaction(tx)? {
                match standing {
                    Standing::InBlock { .. } => own.push((standing, record)),
                    Standing::Waiting => {
                        waiting_own.insert(tx.txid(), record);
                    }
                }
            }
        }
    }
    own.sort_by_key(|(standing, _)| *standing);
    let mut records: Vec<_> = own.into_iter().map(|(_, record)| record).collect();
    records.extend(waiting_order(&waiting, waiting_own));
    Ok(OwnCardRecords(records))
}

/// The transactions in `chosen` in the order of 9.7, the latest last: those in blocks by where
/// they stand, then those that wait. The order of those that wait depends on which are chosen,
/// so to find the latest of some, only these are given. `waiting` are all transactions that
/// wait: the chosen ones and those that may stand between them. A chosen one that is missing
/// there is left out.
///
/// The caller gives each one once, and no two of one block with the same index: their order is
/// then not known, and what comes out would be that of `chosen`.
pub fn in_order<'t>(
    chosen: impl IntoIterator<Item = (Txid, Standing)>,
    waiting: impl IntoIterator<Item = &'t ParsedTx>,
) -> Vec<Txid> {
    let (mut in_blocks, mut waits) = (Vec::new(), BTreeMap::new());
    for (id, standing) in chosen {
        match standing {
            Standing::InBlock { .. } => in_blocks.push((standing, id)),
            Standing::Waiting => drop(waits.insert(id, id)),
        }
    }
    in_blocks.sort_by_key(|(standing, _)| *standing);
    let mut order: Vec<_> = in_blocks.into_iter().map(|(_, id)| id).collect();
    let waiting: BTreeMap<_, _> = waiting.into_iter().map(|tx| (tx.txid(), tx)).collect();
    order.extend(waiting_order(&waiting, waits));
    order
}

/// The own card records that wait, the latest last. One whose transaction spends an output
/// of another one comes after it, also through waiting transactions between them; without
/// that the larger id is the later one (9.7).
///
/// The list is made from its end: of the records that no other one left has to come after,
/// the one with the largest id is the last. So the last of all is also the later one of
/// two chains by 9.7, which holds the last record of the one against that of the other.
///
/// The same holds for any other transactions that are chosen instead of those with a record:
/// [`in_order`].
fn waiting_order<T>(waiting: &BTreeMap<Txid, &ParsedTx>, mut records: BTreeMap<Txid, T>) -> Vec<T> {
    let parents = |tx: &ParsedTx| -> Vec<Txid> {
        let spent = tx.inputs().iter().map(|i| split_outpoint(&i.spends).0);
        spent.filter(|id| waiting.contains_key(id)).collect()
    };
    // How many inputs of waiting transactions that are not placed yet spend from each.
    let mut spent_by: BTreeMap<Txid, usize> = waiting.keys().map(|id| (*id, 0)).collect();
    for id in waiting.values().flat_map(|tx| parents(tx)) {
        *spent_by.entry(id).or_default() += 1;
    }
    // Those that nothing left spends from. One without a record is in nobody's way.
    let (mut free, mut free_records) = (Vec::new(), BTreeSet::new());
    let is_free = spent_by.iter().filter(|(_, n)| **n == 0);
    let mut now_free: Vec<Txid> = is_free.map(|(id, _)| *id).collect();
    let mut placed = Vec::new();
    loop {
        for id in now_free.drain(..) {
            if records.contains_key(&id) {
                free_records.insert(id);
            } else {
                free.push(id);
            }
        }
        let Some(id) = free.pop().or_else(|| free_records.pop_last()) else {
            break;
        };
        placed.extend(records.remove(&id));
        for parent in waiting.get(&id).map(|tx| parents(tx)).unwrap_or_default() {
            let left = spent_by.entry(parent).or_default();
            *left = left.saturating_sub(1);
            if *left == 0 {
                now_free.push(parent);
            }
        }
    }
    placed.reverse();
    placed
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
/// [`Self::to_json`] is what the app saves, and [`Self::from_json`] the one way back. After
/// a restore the list comes from [`Self::restored`] instead, and again on every start for as
/// long as [`Self::present`] is [`Present::NotKnown`]; a saved list says that too.
///
/// Which cards were made here and which a restore found, each card says itself:
/// [`WrittenCard`].
#[derive(Debug, Clone)]
pub struct WrittenCards {
    network: Network,
    hashes: Vec<CardHash>,
    /// Each card and origin once, the one written last at the end.
    cards: Vec<Kept>,
    newest: Newest,
}

#[derive(Debug, Clone)]
struct Kept {
    card: OwnCard,
    origin: Outpoint,
    made: Made,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Made {
    Here,
    Restored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Newest {
    /// No card is written.
    None,
    /// There is one, or there may be, and it is not known which.
    NotKnown,
    /// The last one of the list.
    LastCard,
}

/// A card of the list, and whether this app made it on this device. The two are told apart
/// where 7.6 and 7.8 do: whoever has the spending key can record an own card that is known,
/// with another name or without the promise, and a restore finds that one too. So a restored
/// card is shown to the owner with its name and promise, and that it has no promise does not
/// say that the owner turned the proof off.
///
/// Only [`WrittenCards`] makes one. This compiles:
///
/// ```
/// use notes_core::note_format::card_record::WrittenCard;
/// fn turned_off(card: WrittenCard<'_>) -> bool {
///     match card {
///         WrittenCard::MadeHere(made) => !made.owner_chose_promise(),
///         WrittenCard::Restored(_) => false,
///     }
/// }
/// ```
///
/// and these do not: a restored card asked for the choice, and one given as made here.
///
/// ```compile_fail,E0599
/// use notes_core::note_format::card_record::RestoredCard;
/// fn turned_off(card: RestoredCard<'_>) -> bool {
///     !card.owner_chose_promise()
/// }
/// ```
///
/// ```compile_fail,E0308
/// use notes_core::note_format::card_record::{MadeHere, RestoredCard};
/// fn quiet(_: MadeHere<'_>) {}
/// fn show(card: RestoredCard<'_>) {
///     quiet(card);
/// }
/// ```
#[derive(Debug, Clone, Copy)]
pub enum WrittenCard<'a> {
    MadeHere(MadeHere<'a>),
    Restored(RestoredCard<'a>),
}

/// That the card was made and recorded by this app on this device.
#[derive(Debug, Clone, Copy)]
pub struct MadeHere<'a>(&'a Kept);

/// An own card that a restore found on the chain. Who recorded it is not known.
#[derive(Debug, Clone, Copy)]
pub struct RestoredCard<'a>(&'a Kept);

impl<'a> WrittenCard<'a> {
    fn of(kept: &'a Kept) -> Self {
        match kept.made {
            Made::Here => WrittenCard::MadeHere(MadeHere(kept)),
            Made::Restored => WrittenCard::Restored(RestoredCard(kept)),
        }
    }

    pub fn card(&self) -> &'a OwnCard {
        match self {
            WrittenCard::MadeHere(made) => made.card(),
            WrittenCard::Restored(found) => found.card(),
        }
    }

    pub fn origin(&self) -> &'a Outpoint {
        match self {
            WrittenCard::MadeHere(made) => made.origin(),
            WrittenCard::Restored(found) => found.origin(),
        }
    }
}

impl<'a> MadeHere<'a> {
    pub fn card(&self) -> &'a OwnCard {
        &self.0.card
    }

    pub fn origin(&self) -> &'a Outpoint {
        &self.0.origin
    }

    /// Whether the owner had the sender proof on when the card was made (7.8).
    pub fn owner_chose_promise(&self) -> bool {
        self.0.card.card().has_promise()
    }
}

impl<'a> RestoredCard<'a> {
    /// To be shown with its name and its promise (7.6).
    pub fn card(&self) -> &'a OwnCard {
        &self.0.card
    }

    pub fn origin(&self) -> &'a Outpoint {
        &self.0.origin
    }
}

/// The version of the saved list that this code reads and writes.
pub const SAVED_CARDS_VERSION: u64 = 1;

/// Why a saved list was not read. Holds nothing of it. The app never goes on with
/// [`WrittenCards::new`] then: that says "no card". It searches the chain as after a
/// restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavedCardsError {
    /// A newer version of the app wrote it. The file is kept as it is.
    NewerVersion,
    /// Not a saved list, or a damaged one.
    Unreadable,
    /// A card in it is not the one the phrase gives for this notebook, or its name, number,
    /// promise or origin was changed. Or the list is for another network.
    OtherNotebook,
}

impl core::fmt::Display for SavedCardsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            SavedCardsError::NewerVersion => "the cards were saved by a newer version of the app",
            SavedCardsError::Unreadable => "the saved cards cannot be read",
            SavedCardsError::OtherNotebook => "the saved cards are not those of this notebook",
        })
    }
}

impl std::error::Error for SavedCardsError {}

/// Read alone first: a newer version may have fields that this one refuses.
#[derive(Deserialize)]
struct SavedVersion {
    version: u64,
}

/// The saved form. No `serde(default)`: a field that is missing is a damaged file.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedCards {
    version: u64,
    network: String,
    newest: Newest,
    cards: Vec<SavedCard>,
}

/// Nothing here is a key. Of the card there is only what its owner chose, and its hash, which
/// gives away nothing of a card that is not published (7.3).
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SavedCard {
    number: u8,
    name: String,
    promise: bool,
    origin: String,
    hash: String,
    made: Made,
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
            cards: Vec::new(),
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
                    .keep(card, &record.origin, Made::Restored)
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
            cards: Vec::new(),
            newest: Newest::NotKnown,
        }
    }

    /// `origin` is input 0 of the transaction that carries the card or its hash.
    /// Before that transaction is handed to the network. The card is the present one from
    /// then on, also while that transaction waits: later notes spend its change. If that
    /// transaction can never get into a block, the list is built again without the card: with
    /// [`Self::restored`], from the own records that are left. Never with this function from
    /// [`Self::cards`]: it would make a restored card one made here, and forget that the newest
    /// one is not known. After [`Self::restored`] every card counts as a restored one, so the
    /// owner is asked once too often and never too little.
    ///
    /// It is one made here ([`MadeHere`]). Only a restored card with the same origin, whose
    /// transaction is replaced, stays a restored one: nobody chose its name and promise here.
    pub fn add(&mut self, card: &OwnCard, origin: &Outpoint) -> Result<(), CardError> {
        self.keep(card, origin, Made::Here)
    }

    fn keep(&mut self, card: &OwnCard, origin: &Outpoint, made: Made) -> Result<(), CardError> {
        if card.card().network() != self.network {
            return Err(CardError::OtherNetwork);
        }
        let hash = card.card().hash(origin);
        if !self.hashes.contains(&hash) {
            self.hashes.push(hash);
        }
        let is_this = |kept: &Kept| kept.card == *card && kept.origin == *origin;
        let known = self.cards.iter().position(is_this);
        let kept = known.map(|at| self.cards.remove(at));
        self.cards.push(kept.unwrap_or(Kept {
            card: card.clone(),
            origin: *origin,
            made,
        }));
        self.newest = Newest::LastCard;
        Ok(())
    }

    /// The card that private notes name (8.5): the last one added.
    pub fn present(&self) -> Present<'_> {
        match (self.newest, self.cards.last()) {
            (Newest::LastCard, Some(Kept { card, origin, .. })) => {
                Present::Card(PresentCard { card, origin })
            }
            (Newest::None, None) => Present::NoCard(NoCard { written: self }),
            _ => Present::NotKnown,
        }
    }

    /// The cards in the order they were written, the last one at the end.
    pub fn cards(&self) -> impl DoubleEndedIterator<Item = WrittenCard<'_>> {
        self.cards.iter().map(WrittenCard::of)
    }

    /// The card of an own record. `None`: not one of the list, as for [`Self::wrote`].
    pub fn card_of(&self, record: &CardRecord) -> Option<WrittenCard<'_>> {
        let hash = record.hash();
        self.cards()
            .find(|own| own.card().card().hash(own.origin()) == hash)
    }

    /// The list to save, as JSON. No key and no card is in it, only what
    /// [`Self::from_json`] needs to find each card again among those of the phrase. It has the
    /// names of the cards. Which notebook it belongs to, the file around it says.
    ///
    /// The text is NOT authenticated. The hash of a card covers public data, so whoever can
    /// write the file can make a fitting one, and it covers neither `made` nor `newest` nor
    /// the order of the cards. The file around it must be authenticated, with a key from the
    /// phrase.
    pub fn to_json(&self) -> String {
        let cards = self.cards.iter().map(|kept| {
            let card = kept.card.card();
            SavedCard {
                number: card.number(),
                name: card.name().to_owned(),
                promise: card.has_promise(),
                origin: hex::encode(kept.origin),
                hash: hex::encode(card.hash(&kept.origin)),
                made: kept.made,
            }
        });
        let saved = SavedCards {
            version: SAVED_CARDS_VERSION,
            network: self.network.as_str().to_owned(),
            newest: self.newest,
            cards: cards.collect(),
        };
        serde_json::to_string(&saved).expect("text and numbers")
    }

    /// Reads a saved list. `own` are the cards of the same notebook: each card is made again
    /// from them and held against the hash it was saved with. Whatever is not as written is
    /// an error, a field that this version does not know too.
    ///
    /// That finds damage and the list of another notebook, not a forger: see
    /// [`Self::to_json`]. The caller first checks the file around `text`, with a key from the
    /// phrase. Every error, of that check or from here, leads to [`Self::before_restore`] and
    /// a search of the chain, never to [`Self::new`], which says that there is no card.
    pub fn from_json(text: &str, own: &OwnCards) -> Result<Self, SavedCardsError> {
        Self::read(text, own.network(), |number, name, promise| own.card(number, name, promise).ok())
    }

    /// Reads a text as [`Self::from_json`] does, but takes the cards from this list, not from the
    /// phrase: to see that what is about to be saved can be read again.
    pub fn read_again(&self, text: &str) -> Result<Self, SavedCardsError> {
        Self::read(text, self.network, |number, name, promise| {
            let same = |card: &&OwnCard| {
                let card = card.card();
                card.number() == number && card.name() == name && card.has_promise() == promise
            };
            self.cards.iter().map(|kept| &kept.card).find(same).cloned()
        })
    }

    fn read(
        text: &str,
        network: Network,
        card_of: impl Fn(u8, &str, bool) -> Option<OwnCard>,
    ) -> Result<Self, SavedCardsError> {
        let unreadable = |_| SavedCardsError::Unreadable;
        let SavedVersion { version } = serde_json::from_str(text).map_err(unreadable)?;
        if version > SAVED_CARDS_VERSION {
            return Err(SavedCardsError::NewerVersion);
        }
        if version != SAVED_CARDS_VERSION {
            return Err(SavedCardsError::Unreadable);
        }
        let saved: SavedCards = serde_json::from_str(text).map_err(unreadable)?;
        if saved.network != network.as_str() {
            return Err(SavedCardsError::OtherNotebook);
        }
        let as_written = match saved.newest {
            Newest::None => saved.cards.is_empty(),
            Newest::LastCard => !saved.cards.is_empty(),
            Newest::NotKnown => true,
        };
        if !as_written {
            return Err(SavedCardsError::Unreadable);
        }
        let mut written = Self::new(network);
        for saved in &saved.cards {
            let unreadable = SavedCardsError::Unreadable;
            let (mut origin, mut hash): (Outpoint, CardHash) = ([0; 36], [0; 32]);
            hex::decode_to_slice(&saved.origin, &mut origin).map_err(|_| unreadable)?;
            hex::decode_to_slice(&saved.hash, &mut hash).map_err(|_| unreadable)?;
            let card = card_of(saved.number, &saved.name, saved.promise).ok_or(unreadable)?;
            if card.card().hash(&origin) != hash {
                return Err(SavedCardsError::OtherNotebook);
            }
            if written.hashes.contains(&hash) {
                return Err(unreadable);
            }
            written
                .keep(&card, &origin, saved.made)
                .map_err(|_| unreadable)?;
        }
        written.newest = saved.newest;
        Ok(written)
    }

    pub fn network(&self) -> Network {
        self.network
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
