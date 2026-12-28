//! The forward walk from a contact's card to a note (9.3): the proof that a note is on
//! the chain of the card.
//!
//! Nothing here asks a server. [`forward`] and every answer give a [`Next`]: what has to
//! be asked now, or the result. The source is not trusted. It can hold back, repeat,
//! invent and answer with something else, and gets at most "not proven" or "not checked
//! yet" with that. What stays open is 9.5: that a transaction is in a block is taken on
//! the word of the source. No header and no merkle proof is looked at, so a source can
//! claim a block for a transaction that the owner signed and replaced later.
//!
//! One check asks for at most [`STEPS`] steps and looks at [`MAX_SPENDERS`] transactions
//! for each. What is kept of a step is its id and its card record. So what a source can
//! make this grow by is bounded for each check, and only with steps the owner signed.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::num::NonZeroU32;

use sha2::{Digest, Sha256};

use super::card::CardHash;
use super::card_record::CardRecord;
use super::contact::PlacedCard;
use super::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use super::shape::{classify, passes_on_to};
use super::signed::{fetched, Signed};
use super::BuildError;

/// The most steps of one check, not counting the one it starts from (9.3).
pub const STEPS: usize = 200;
/// The most different spenders of one coin that are looked at. A real source names one,
/// or a few that wait. With more there is no answer.
pub const MAX_SPENDERS: usize = 100;
/// From so many confirmations on a block is not asked for again (9.3).
pub const SETTLED: u32 = 6;

/// How the forward walk ended (9.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WalkEnd {
    /// At the transaction that was asked for.
    Proven(Proof),
    WaitingForConfirmation,
    /// After [`STEPS`] steps, or the source gave no answer.
    NotChecked,
    NotProven,
    /// Not proven, because two spends of one coin are said to be in blocks, or a step in
    /// a block before that of the step it spends. The app says so. Nothing is kept.
    SourceContradictsItself,
    ChainBroken,
    ChainEnded,
}

/// That a walk reached a transaction. Only the walk makes one. This compiles:
///
/// ```
/// use notes_core::note_format::walk::{Checked, WalkEnd};
/// fn end(checked: &Checked) -> WalkEnd {
///     checked.end()
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0423
/// use notes_core::note_format::walk::{Proof, WalkEnd};
/// fn end() -> WalkEnd {
///     WalkEnd::Proven(Proof([7; 32]))
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Proof(Txid);

impl Proof {
    /// The transaction that is proven, and no other one.
    pub fn transaction(&self) -> &Txid {
        &self.0
    }
}

impl WalkEnd {
    pub fn is_proven(&self) -> bool {
        matches!(self, WalkEnd::Proven(_))
    }

    /// Whether it proves this transaction. The proof of another one does not.
    pub fn proves(&self, txid: &Txid) -> bool {
        matches!(self, WalkEnd::Proven(proof) if proof.0 == *txid)
    }

    /// The proof of the transaction with the id 0.
    #[cfg(test)]
    pub(super) fn proven_for_test() -> Self {
        WalkEnd::Proven(Proof([0; 32]))
    }
}

/// What is kept of a proven transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Step {
    txid: Txid,
    /// `None` if it has none that counts (7.6).
    record: Option<CardRecord>,
}

impl Step {
    fn of(tx: &ParsedTx, network: crate::Network) -> Self {
        Step {
            txid: tx.txid(),
            record: CardRecord::of(tx, network),
        }
    }
}

/// A forward walk (9.3) from the carrier of a card. Only [`Checked::walk`] gives one, so
/// every step in it is signed, in a block, and spends the change of the one before. This
/// compiles:
///
/// ```
/// use notes_core::note_format::walk::{Checked, Walk};
/// fn walked(checked: &Checked) -> Walk<'_> {
///     checked.walk()
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0451
/// use notes_core::note_format::walk::{Walk, WalkEnd};
/// fn made_by_hand(end: WalkEnd) -> Walk<'static> {
///     Walk { steps: Default::default(), end }
/// }
/// ```
#[derive(Debug, Clone)]
pub struct Walk<'a> {
    /// From the carrier on.
    steps: Cow<'a, [Step]>,
    end: WalkEnd,
}

impl Walk<'_> {
    #[cfg(test)]
    pub(super) fn for_test(steps: Vec<&ParsedTx>, end: WalkEnd) -> Self {
        let steps = steps
            .into_iter()
            .map(|tx| Step::of(tx, crate::Network::Regtest));
        Walk {
            steps: steps.collect(),
            end,
        }
    }

    /// From `held` over steps with these records to the transaction with the id 0, which has
    /// none: the one of [`WalkEnd::proven_for_test`].
    #[cfg(test)]
    pub(super) fn over_for_test(held: &PlacedCard, records: &[CardRecord], end: WalkEnd) -> Self {
        let first = CardRecord {
            recorded: super::card_record::Recorded::Hash(held.card.hash(&held.origin)),
            origin: held.origin,
            carrier: held.carrier,
        };
        let records = core::iter::once(&first).chain(records);
        let step = |record: &CardRecord| Step {
            txid: record.carrier,
            record: Some(record.clone()),
        };
        let note = Step {
            txid: [0; 32],
            record: None,
        };
        Walk {
            steps: records.map(step).chain([note]).collect(),
            end,
        }
    }

    pub fn end(&self) -> WalkEnd {
        self.end
    }

    /// The hashes of the card records on it, that of the card it starts from included.
    pub(super) fn cards(&self) -> Vec<CardHash> {
        let records = self.steps.iter().filter_map(|step| step.record.as_ref());
        records.map(CardRecord::hash).collect()
    }

    /// The last proven transaction.
    pub(super) fn last(&self) -> Option<&Txid> {
        self.steps.last().map(|step| &step.txid)
    }

    /// The card records of the steps, `None` for a step without one that counts.
    /// [`BuildError::NotThatTransaction`] if the walk is not one from `held`.
    pub(super) fn records(&self, held: &PlacedCard) -> Result<Vec<Option<CardRecord>>, BuildError> {
        let records: Vec<_> = self.steps.iter().map(|step| step.record.clone()).collect();
        match records.first() {
            Some(Some(first)) if held.is(first) => Ok(records),
            _ => Err(BuildError::NotThatTransaction),
        }
    }
}

// --- the source, and what it answers ---

/// Which chain source gave the answers. Results of one say nothing about another (9.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChainSource([u8; 32]);

impl ChainSource {
    /// `name` is the kind of source, its address and the network. Only its hash is kept.
    pub fn named(name: &str) -> Self {
        ChainSource(Sha256::digest(name).into())
    }
}

/// A block of the best chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block {
    pub hash: [u8; 32],
    pub height: u32,
    /// 1 for the newest block. A source that says 0 means "in no block".
    pub confirmations: NonZeroU32,
}

impl Block {
    /// Whether it is not asked for again.
    fn is_settled(&self) -> bool {
        self.confirmations.get() >= SETTLED
    }

    fn is(&self, other: &Block) -> bool {
        (self.hash, self.height) == (other.hash, other.height)
    }

    /// Whether what it holds can spend something from `earlier`. That holds in every
    /// chain of blocks. It is why asking for the block of the last step again is enough:
    /// while that one is there, those of all steps before it are.
    fn can_spend_from(&self, earlier: &Block) -> bool {
        self.height > earlier.height || self.is(earlier)
    }
}

/// The answer to "the transaction with this id".
#[derive(Debug, Clone, Copy)]
pub enum Fetched<'r> {
    /// The bytes with the witnesses, whatever they are.
    Raw(&'r [u8]),
    /// The source answered that it has none.
    NotThere,
    /// No answer: no connection, a time limit, an error.
    NoAnswer,
}

/// The answer to "which transactions spend this coin".
#[derive(Debug, Clone, Copy)]
pub enum Spenders<'r> {
    /// All that the source names, also those that wait. None, if nothing spends it.
    Named(&'r [Txid]),
    /// No answer, or the source cannot say who spent a coin. Never "none" (9.5).
    NoAnswer,
}

/// The answer to "the block of this transaction".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InBlock {
    Yes(Block),
    No,
    NoAnswer,
}

/// What comes next: one question to the source, or the result. Each question takes only
/// the answer of its kind.
#[derive(Debug)]
pub enum Next {
    Transaction(AskTransaction),
    Spenders(AskSpenders),
    Block(AskBlock),
    Done(Checked),
}

#[derive(Debug)]
pub struct AskTransaction {
    walker: Walker,
    txid: Txid,
    wanted: Wanted,
}

#[derive(Debug)]
pub struct AskSpenders {
    walker: Walker,
    proven: Proven,
    coin: Outpoint,
}

#[derive(Debug)]
pub struct AskBlock {
    walker: Walker,
    txid: Txid,
    of: BlockOf,
}

/// Why a transaction is asked for.
#[derive(Debug)]
enum Wanted {
    Carrier,
    /// The one that made the coin of the carrier.
    BeforeCarrier(ParsedTx),
    Spender(Box<Spends>),
}

/// Whose block is asked for.
#[derive(Debug)]
enum BlockOf {
    Carrier(Signed),
    Spender(Box<Spends>, Signed),
    /// That of an earlier check, which has to be there still.
    LastProven(Proven),
}

// --- the walk ---

/// What one check is about.
#[derive(Debug)]
struct Walker {
    source: ChainSource,
    held: PlacedCard,
    to: Txid,
    /// How many steps it may still add.
    left: usize,
}

/// The proven part of a chain, from the carrier of a card on. Never empty.
#[derive(Debug, Clone)]
struct Proven {
    steps: Vec<Step>,
    /// The transaction of the last step, and its block.
    last: ParsedTx,
    block: Block,
}

/// The claimed spends of the newest change, while they are looked at.
#[derive(Debug)]
struct Spends {
    /// Up to the transaction with that change.
    proven: Proven,
    coin: Outpoint,
    /// Not looked at yet.
    named: BTreeSet<Txid>,
    /// A signed one waits.
    waiting: bool,
    /// The signed one in a block.
    decides: Option<(Signed, Block)>,
}

/// The proven part of a chain, to go on from later. It belongs to one card and one chain
/// source: [`forward`] takes it for nothing else. Only a check gives one.
#[derive(Debug, Clone)]
pub struct Saved {
    source: ChainSource,
    held: PlacedCard,
    proven: Proven,
}

/// The result of one check.
#[derive(Debug)]
pub struct Checked {
    end: WalkEnd,
    /// How many of the saved steps the walk has: up to the transaction asked for.
    len: usize,
    block: Option<Block>,
    saved: Option<Saved>,
}

impl Checked {
    fn new(walker: Walker, proven: Option<Proven>, end: WalkEnd) -> Self {
        let saved = |proven| Saved {
            source: walker.source,
            held: walker.held,
            proven,
        };
        Checked {
            end,
            len: proven.as_ref().map_or(0, |p| p.steps.len()),
            block: None,
            saved: proven.map(saved),
        }
    }

    pub fn end(&self) -> WalkEnd {
        self.end
    }

    /// The block that the result rests on: of the last proven transaction for proven and
    /// ended, of the one that broke the chain for broken. While it has fewer than
    /// [`SETTLED`] confirmations the result is not final, and [`forward`] is asked again.
    pub fn block(&self) -> Option<Block> {
        self.block
    }

    /// What was proven, and how it ended. Up to the transaction asked for, if that is
    /// proven. Empty if the source gave no answer about the block of the last proven one.
    pub fn walk(&self) -> Walk<'_> {
        let steps = self.saved.as_ref().map_or(&[][..], |s| &s.proven.steps);
        Walk {
            steps: Cow::Borrowed(&steps[..self.len]),
            end: self.end,
        }
    }

    /// To go on from in the next check. `None` if nothing was proven or the source
    /// contradicts itself: then the next one starts at the card.
    pub fn into_saved(self) -> Option<Saved> {
        self.saved
    }
}

/// Starts the check whether `to` is on the chain of the card `held`.
///
/// Without `saved` it starts at the carrier of the card, and nothing goes on before that
/// transaction carries the card, is signed and is in a block. `saved` is dropped if it
/// is of another source or another card, or if the block of its last transaction is gone.
pub fn forward(source: ChainSource, held: &PlacedCard, to: &Txid, saved: Option<Saved>) -> Next {
    forward_within(STEPS, source, held, to, saved)
}

/// The same with another limit, for the tests.
pub(super) fn forward_within(
    steps: usize,
    source: ChainSource,
    held: &PlacedCard,
    to: &Txid,
    saved: Option<Saved>,
) -> Next {
    let walker = Walker {
        source,
        held: held.clone(),
        to: *to,
        left: steps,
    };
    match saved {
        Some(saved) if saved.source == source && saved.held == *held => {
            if saved.proven.block.is_settled() {
                return walker.go_on(saved.proven);
            }
            Next::Block(AskBlock {
                walker,
                txid: saved.proven.last.txid(),
                of: BlockOf::LastProven(saved.proven),
            })
        }
        _ => walker.start_at_the_card(),
    }
}

impl Walker {
    fn start_at_the_card(self) -> Next {
        Next::Transaction(AskTransaction {
            txid: self.held.carrier,
            walker: self,
            wanted: Wanted::Carrier,
        })
    }

    /// Nothing is proven.
    fn nothing(self, end: WalkEnd) -> Next {
        Next::Done(Checked::new(self, None, end))
    }

    fn stop(self, proven: Proven, end: WalkEnd) -> Next {
        Next::Done(Checked::new(self, Some(proven), end))
    }

    /// The same for a result that rests on a block.
    fn stop_at(self, proven: Proven, end: WalkEnd, block: Block) -> Next {
        let mut done = Checked::new(self, Some(proven), end);
        done.block = Some(block);
        Next::Done(done)
    }

    /// Steps 4 to 6 of 9.3, from the last proven transaction.
    fn go_on(self, proven: Proven) -> Next {
        let block = proven.block;
        if let Some(at) = proven.steps.iter().position(|s| s.txid == self.to) {
            let end = WalkEnd::Proven(Proof(self.to));
            let mut done = Checked::new(self, Some(proven), end);
            done.len = at + 1;
            done.block = Some(block);
            return Next::Done(done);
        }
        let Some(coin) = passes_on_to(&proven.last) else {
            return self.stop_at(proven, WalkEnd::ChainEnded, block);
        };
        if self.left == 0 {
            return self.stop(proven, WalkEnd::NotChecked);
        }
        Next::Spenders(AskSpenders {
            walker: self,
            proven,
            coin,
        })
    }

    /// Step 6 of 9.3: the next claimed spend, or what all of them say.
    fn look_at_spends(self, mut spends: Box<Spends>) -> Next {
        if let Some(txid) = spends.named.pop_first() {
            return Next::Transaction(AskTransaction {
                walker: self,
                txid,
                wanted: Wanted::Spender(spends),
            });
        }
        let Spends {
            proven,
            waiting,
            decides,
            ..
        } = *spends;
        match decides {
            Some((signed, block)) => self.add(proven, signed, block),
            None if waiting => self.stop(proven, WalkEnd::WaitingForConfirmation),
            None => self.stop(proven, WalkEnd::NotProven),
        }
    }

    /// Step 7 of 9.3, for the one spend in a block.
    fn add(mut self, mut proven: Proven, signed: Signed, block: Block) -> Next {
        if signed.input() != 0 || !classify(signed.tx()).is_step() {
            return self.stop_at(proven, WalkEnd::ChainBroken, block);
        }
        let tx = signed.into_tx();
        proven.steps.push(Step::of(&tx, self.held.card.network()));
        proven.last = tx;
        proven.block = block;
        self.left = self.left.saturating_sub(1);
        self.go_on(proven)
    }
}

impl AskTransaction {
    pub fn txid(&self) -> &Txid {
        &self.txid
    }

    pub fn answer(self, answer: Fetched<'_>) -> Next {
        let walker = self.walker;
        let raw = match answer {
            Fetched::Raw(raw) => raw,
            Fetched::NotThere => &[],
            Fetched::NoAnswer => {
                return match self.wanted {
                    Wanted::Spender(spends) => walker.stop(spends.proven, WalkEnd::NotChecked),
                    _ => walker.nothing(WalkEnd::NotChecked),
                }
            }
        };
        match self.wanted {
            Wanted::Carrier => {
                let carrier = fetched(&self.txid, raw);
                // Step 1 of 9.3: a step whose record counts and is this card or its hash,
                // and whose input 0 spends the origin.
                match carrier.filter(|tx| walker.held.check_carrier(tx).is_ok()) {
                    Some(tx) => Next::Transaction(AskTransaction {
                        walker,
                        txid: split_outpoint(&tx.inputs()[0].spends).0,
                        wanted: Wanted::BeforeCarrier(tx),
                    }),
                    None => walker.nothing(WalkEnd::NotProven),
                }
            }
            Wanted::BeforeCarrier(carrier) => {
                let before = fetched(&self.txid, raw);
                match before.and_then(|before| Signed::at(carrier, 0, &before).ok()) {
                    Some(signed) => Next::Block(AskBlock {
                        txid: signed.tx().txid(),
                        walker,
                        of: BlockOf::Carrier(signed),
                    }),
                    None => walker.nothing(WalkEnd::NotProven),
                }
            }
            Wanted::Spender(spends) => {
                match Signed::check_spend(&self.txid, raw, &spends.coin, &spends.proven.last) {
                    Ok(signed) => Next::Block(AskBlock {
                        walker,
                        txid: self.txid,
                        of: BlockOf::Spender(spends, signed),
                    }),
                    // Left out, as if it had not been named.
                    Err(_) => walker.look_at_spends(spends),
                }
            }
        }
    }
}

impl AskSpenders {
    pub fn coin(&self) -> &Outpoint {
        &self.coin
    }

    pub fn answer(self, answer: Spenders<'_>) -> Next {
        let mut named = BTreeSet::new();
        let Spenders::Named(ids) = answer else {
            return self.walker.stop(self.proven, WalkEnd::NotChecked);
        };
        for id in ids {
            // One that is named twice is one.
            named.insert(*id);
            if named.len() > MAX_SPENDERS {
                return self.walker.stop(self.proven, WalkEnd::NotChecked);
            }
        }
        let spends = Spends {
            proven: self.proven,
            coin: self.coin,
            named,
            waiting: false,
            decides: None,
        };
        self.walker.look_at_spends(Box::new(spends))
    }
}

impl AskBlock {
    /// The transaction whose block is asked for.
    pub fn txid(&self) -> &Txid {
        &self.txid
    }

    pub fn answer(self, answer: InBlock) -> Next {
        let walker = self.walker;
        match (self.of, answer) {
            (BlockOf::Carrier(_), InBlock::NoAnswer) => walker.nothing(WalkEnd::NotChecked),
            (BlockOf::Carrier(_), InBlock::No) => walker.nothing(WalkEnd::WaitingForConfirmation),
            (BlockOf::Carrier(signed), InBlock::Yes(block)) => {
                let last = signed.into_tx();
                let steps = vec![Step::of(&last, walker.held.card.network())];
                walker.go_on(Proven { steps, last, block })
            }

            (BlockOf::Spender(spends, _), InBlock::NoAnswer) => {
                walker.stop(spends.proven, WalkEnd::NotChecked)
            }
            (BlockOf::Spender(mut spends, _), InBlock::No) => {
                spends.waiting = true;
                walker.look_at_spends(spends)
            }
            (BlockOf::Spender(mut spends, signed), InBlock::Yes(block)) => {
                if spends.decides.is_some() || !block.can_spend_from(&spends.proven.block) {
                    return walker.nothing(WalkEnd::SourceContradictsItself);
                }
                spends.decides = Some((signed, block));
                walker.look_at_spends(spends)
            }

            (BlockOf::LastProven(proven), InBlock::NoAnswer) => {
                let mut done = Checked::new(walker, Some(proven), WalkEnd::NotChecked);
                done.len = 0;
                Next::Done(done)
            }
            (BlockOf::LastProven(mut proven), InBlock::Yes(block)) if block.is(&proven.block) => {
                proven.block = block;
                walker.go_on(proven)
            }
            // The block is gone, and what was proven with it.
            (BlockOf::LastProven(_), _) => walker.start_at_the_card(),
        }
    }
}
