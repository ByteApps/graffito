//! When a contact's card is replaced (7.6), and how the promise of 7.8 gets to a
//! contact. Decisions only: what the chain says comes in as a [`Walk`].
//!
//! The name that the reader stored for a contact is not here, because no answer
//! changes it. Neither is "compared": it carries over with
//! [`Replacement::Replace`] and with every card of [`taken_over`], and with
//! nothing else.

use super::card::Card;
use super::card_record::{CardRecord, Recorded};
use super::parse::{Outpoint, ParsedTx, Txid};
use super::BuildError;

/// A card with its place on the chain: what a reader holds for a contact, and what
/// comes in as a new card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedCard {
    pub card: Card,
    /// What input 0 of the carrier spends (7.2).
    pub origin: Outpoint,
    /// The transaction with the card or its hash.
    pub carrier: Txid,
}

/// How the forward walk ended (9.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalkEnd {
    /// At the transaction that was asked for.
    Proven,
    WaitingForConfirmation,
    /// After 200 steps, or the source gave no answer.
    NotChecked,
    NotProven,
    ChainBroken,
    ChainEnded,
}

/// A forward walk (9.3) from the carrier of a card. Only the walk itself makes one,
/// and that is not written yet, so today only the tests do.
#[derive(Debug, Clone)]
pub struct Walk<'a> {
    /// The proven transactions, from the carrier on.
    steps: Vec<&'a ParsedTx>,
    end: WalkEnd,
}

impl<'a> Walk<'a> {
    #[cfg(test)]
    pub(super) fn for_test(steps: Vec<&'a ParsedTx>, end: WalkEnd) -> Self {
        Walk { steps, end }
    }

    /// The card records of the steps, `None` for a step without one that counts.
    /// [`BuildError::NotThatTransaction`] if the walk is not one from `held`.
    fn records(&self, held: &PlacedCard) -> Result<Vec<Option<CardRecord>>, BuildError> {
        let network = held.card.network();
        let records = self.steps.iter().map(|tx| CardRecord::of(tx, network));
        let records: Vec<_> = records.collect();
        match records.first() {
            Some(Some(first)) if held.is(first) => Ok(records),
            _ => Err(BuildError::NotThatTransaction),
        }
    }
}

/// What becomes of a new card (7.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replacement {
    /// Accepted without asking. The contact keeps its stored name; another name on
    /// the new card is a proposal.
    Replace,
    /// The app asks, never replaces the contact by itself, and shows the new code.
    Stranger,
    /// The old card stays in use until there is an answer.
    WaitingForConfirmation,
    NotChecked,
}

impl PlacedCard {
    /// Whether `record` is this card, or its hash, in the transaction and with the
    /// origin named here (9.3, step 1).
    pub(super) fn is(&self, record: &CardRecord) -> bool {
        record.carrier == self.carrier
            && record.origin == self.origin
            && record.hash() == self.card.hash(&self.origin)
    }
}

/// Whether `new` takes the place of `held` (7.6). `walk` goes from the carrier of
/// `held` to that of `new`. What stands before `new` is taken over first, as in
/// [`taken_over`], and `new` is judged from the last card taken, so the two agree.
///
/// `held` MUST be the latest card the reader has, not one it held before: judged from
/// an older card, a promise taken over since could go away again.
///
/// THE CALLER COMPARES FIRST: a `new` that equals `held`, or a card of
/// [`taken_over`] on this walk, is one it holds already. Here that is no next card,
/// so the answer would be [`Replacement::Stranger`].
pub fn replacement(
    held: &PlacedCard,
    new: &PlacedCard,
    walk: &Walk<'_>,
) -> Result<Replacement, BuildError> {
    let unproven = match walk.end {
        WalkEnd::Proven => None,
        WalkEnd::WaitingForConfirmation => Some(Replacement::WaitingForConfirmation),
        WalkEnd::NotChecked => Some(Replacement::NotChecked),
        WalkEnd::NotProven | WalkEnd::ChainBroken | WalkEnd::ChainEnded => {
            return Ok(Replacement::Stranger)
        }
    };
    if unproven.is_some() && walk.steps.is_empty() {
        let may = new.card.follows(&held.card);
        return Ok(unproven.filter(|_| may).unwrap_or(Replacement::Stranger));
    }
    let records = walk.records(held)?;
    let before = match unproven {
        Some(_) => &records[..],
        None if walk.steps.last().map(|tx| tx.txid()) != Some(new.carrier) => {
            return Err(BuildError::NotThatTransaction)
        }
        None => &records[..records.len() - 1],
    };
    let (taken, from) = follow(held, before);
    let now = taken.last().unwrap_or(held);
    Ok(if !new.card.follows(&now.card) {
        Replacement::Stranger
    } else if let Some(no_answer) = unproven {
        no_answer
    } else if takes_the_place(now, new, &records[from..]) {
        Replacement::Replace
    } else {
        Replacement::Stranger
    })
}

/// Conditions 3 to 5 of 7.6 for a card that opens the commitment. `held` is the last
/// card taken over, and `records` are those of the proven steps from its carrier to
/// the transaction that has to carry `new`. None between them brings the promise, or
/// it would have been taken over.
fn takes_the_place(held: &PlacedCard, new: &PlacedCard, records: &[Option<CardRecord>]) -> bool {
    let Some((Some(last), before)) = records.split_last() else {
        return false;
    };
    if !new.is(last) {
        return false;
    }
    let promised = held.card.has_promise();
    for record in before.iter().skip(1).flatten() {
        match &record.recorded {
            // The held card recorded again takes no place.
            Recorded::Hash(hash) => {
                let same = |p| held.card.with_promise(p).hash(&record.origin) == *hash;
                if !same(true) && !same(false) {
                    return false;
                }
            }
            // One without the promise could not be accepted while it is in force.
            Recorded::Card(card) if promised && !card.has_promise() => {}
            Recorded::Card(card) => {
                if card.follows(&held.card) {
                    return false;
                }
            }
        }
    }
    !promised || new.card.has_promise()
}

/// The held card with the promise, if `record` is that card recorded again with it
/// (7.8). A name in the record may be another one.
fn with_the_promise(held: &Card, record: &CardRecord) -> Option<Card> {
    match &record.recorded {
        Recorded::Hash(hash) => {
            let promised = held.with_promise(true);
            (promised.hash(&record.origin) == *hash).then_some(promised)
        }
        Recorded::Card(card) => {
            (card.has_promise() && card.head() == held.head()).then(|| card.clone())
        }
    }
}

/// The cards that a reader who holds `held` takes over on the way without asking, in
/// order: the same card with the promise (7.8), and the next cards (7.6). The last
/// one is the card held after it; none means that `held` stays. The reader keeps them
/// all, with their carriers: the promise is in force at a note when the last of them
/// at the note or before it has it.
///
/// It takes what `walk` has proven, however it ended.
pub fn taken_over(held: &PlacedCard, walk: &Walk<'_>) -> Result<Vec<PlacedCard>, BuildError> {
    if walk.steps.is_empty() {
        return Ok(Vec::new());
    }
    Ok(follow(held, &walk.records(held)?).0)
}

/// The one rule behind [`replacement`] and [`taken_over`]: the cards taken over on
/// `records`, and the place in them of the card held then. The first record is that
/// of `held`.
fn follow(held: &PlacedCard, records: &[Option<CardRecord>]) -> (Vec<PlacedCard>, usize) {
    let mut taken: Vec<PlacedCard> = Vec::new();
    // Where the card stands that is held now.
    let mut from = 0;
    for (at, record) in records.iter().enumerate().skip(1) {
        let Some(record) = record else { continue };
        let now = taken.last().unwrap_or(held);
        let place = |card| PlacedCard {
            card,
            origin: record.origin,
            carrier: record.carrier,
        };
        let next = match (with_the_promise(&now.card, record), &record.recorded) {
            (Some(card), _) => Some(place(card)),
            (None, Recorded::Card(card)) => Some(place(card.clone())).filter(|new| {
                new.card.follows(&now.card) && takes_the_place(now, new, &records[from..=at])
            }),
            (None, Recorded::Hash(_)) => None,
        };
        if let Some(next) = next {
            taken.push(next);
            from = at;
        }
    }
    (taken, from)
}

/// Where a transaction stands, in the order of 9.7: the lower block, in one block the
/// earlier place, and one that waits after all blocks. "Not known" is none of these;
/// then there is no answer to ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Standing {
    InBlock { height: u32, index: u32 },
    Waiting,
}

/// Whether a right tag still counts that names a card the user replaced BY HAND with
/// a stranger's one (8.7, step 7): only for a note that stands before the transaction
/// of the card taken instead, and never for one that waits. A card replaced without
/// asking has no such limit. Asked again when one of the two changes its place.
pub fn tag_still_counts(note: Standing, taken_instead: Standing) -> bool {
    note < taken_instead
}
