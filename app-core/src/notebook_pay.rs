//! The transactions of a notebook that carry no text (docs/NOTE-FORMAT.md 4.2, 4.6, 6.3): a
//! payment, a coin that is paid to the notebook itself, emptying its mailboxes, joining coins
//! before the end, and the end.
//!
//! Every part is that of [`crate::notebook_send`]: the same refusals, the same [`Prepared`] whose
//! bytes come out of [`Prepared::send`] alone, and the same check of the finished bytes against
//! what was meant. Nothing here is sent.
//!
//! What the CALLER does, besides what that module says:
//!
//! 1. Shows [`Prepared::after`] and [`Prepared::stays`] with the facts. For an end it shows what
//!    the address for the rest gets: that amount nobody meant.
//! 2. Makes ONE transaction at a time. After each one is sent: a new scan, [`Session::refresh`],
//!    and then the next question. A second one that was prepared from the same state is late.
//! 3. For an end: [`search_notebook`](crate::notebook_scan::search_notebook) just before. Money
//!    that arrives after it stays in the notebook, so a held end is discarded when a scan has a
//!    coin more, and the notebook is still looked at after its end.
//!
//! A higher fee is [`speed_up`](crate::notebook_send::speed_up), as for a note, but not for an end.
//!
//! [`Session::refresh`]: crate::notebook_state::Session::refresh

use std::collections::BTreeSet;

use notes_core::note_format::build::{
    empty_mailboxes as empty, end as last_one, join_before_end as join, move_again, pay_to_notebook as move_one,
    payment, End, FeeRate, Moves, Payment, Unsigned,
};
use notes_core::note_format::coins::{
    end_input, note_input, Cards, Coin, EndInput, Facts as ChainFacts, LastInput, NoteInput, OpenChain,
};
use notes_core::note_format::parse::Outpoint;
use notes_core::note_format::shape::{classify, shape, Shape};
use notes_core::note_format::BuildError;
use notes_core::tx::TxOut;

use crate::chain::Transport;
use crate::notebook_account::mailbox_index;
use crate::notebook_confirm::{Facts, Meant, Paid};
use crate::notebook_scan::NotebookScan;
use crate::notebook_send::{enough_for_each, next_card, Finishing, InputWaits, Known, Old, Prepared, Refusal, Writer};
use crate::notebook_state::{coins_being_spent, NoAnswer};
use crate::notebook_store::{Book, Change, Moment};

// --- what comes out ---

/// What a transaction does to the chain, and what the caller does when it was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    /// The chain goes on at its change.
    ChainGoesOn,
    /// It spends other coins. The chain is as before, if there is one.
    ChainAsBefore,
    /// It spends the newest coin without a record, because no contact can follow the chain (4.6).
    /// The next note starts a new one. The next refresh says
    /// [`WhyNew::Broken`](crate::notebook_state::WhyNew::Broken), and here no other wallet did it.
    ChainStops,
    /// What this was a step of is asked again after a refresh: what was refused with
    /// [`Refusal::PayToNotebookFirst`], or, for a higher fee, the same [`empty_mailboxes`] or
    /// [`join_before_end`]. An end also waits until this is in a block.
    AskAgain,
    /// [`empty_mailboxes`] is asked again after a refresh, about `more` times. Then the next card
    /// is made.
    ThenCard { more: usize },
    /// Nothing is paid out yet. [`join_before_end`] is asked again after a refresh, about `more`
    /// times. When all joins are in blocks, [`end`] comes.
    ThenEnd { more: usize },
    /// The chain has ended. The next note starts a new one, and contacts get the card again.
    Ended,
}

/// Why a coin stays where it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WhyStays {
    /// It costs more than it brings, or what it leaves does. With a lower fee rate it may go along.
    TooSmall,
    /// It is not in a block yet.
    NotInABlock,
    /// One transaction takes no more coins, and joining these would not pay. With a lower fee rate
    /// they may go along.
    TooMany,
    /// A transaction that waits spends it already. If that one never gets into a block, the coin is
    /// back here, also after the notebook was closed.
    BeingSpent,
    /// It lies on the mailbox of a card that is not the next one. It leaves before that card is made.
    LaterCard,
    /// It lies on an address of a mailbox to which no card belongs. It leaves when the notebook ends.
    OnlyAtTheEnd,
}

/// Coins that stay behind. The app names them with their sum, and those that are
/// [`WhyStays::BeingSpent`] apart from it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stays(Vec<(Coin, WhyStays)>);

impl Stays {
    pub fn coins(&self) -> &[(Coin, WhyStays)] {
        &self.0
    }

    /// Without those that are [`WhyStays::BeingSpent`]: that money leaves with another transaction,
    /// or is in a coin that this one spends or that stands here too.
    pub fn sats(&self) -> u64 {
        let stay = self.0.iter().filter(|(_, why)| *why != WhyStays::BeingSpent);
        stay.fold(0, |sum, (coin, _)| sum.saturating_add(coin.sats))
    }

    /// How many stay for one of these reasons, and their sum.
    pub fn of(&self, which: impl Fn(WhyStays) -> bool) -> (usize, u64) {
        let these = self.0.iter().filter(|(_, why)| which(*why));
        these.fold((0, 0), |(n, sum), (coin, _)| (n + 1, sum.saturating_add(coin.sats)))
    }

    /// Coins that a transaction with this fee rate leaves because of what they are, or because it
    /// has no room for them.
    fn left(coins: Vec<Coin>, beyond: &[Coin], fee_rate: FeeRate) -> Self {
        let beyond: BTreeSet<Outpoint> = beyond.iter().map(|coin| coin.outpoint).collect();
        let why = |coin: &Coin| match coin.confirmed {
            _ if beyond.contains(&coin.outpoint) => WhyStays::TooMany,
            // One that is too small as well stays also when it is in a block.
            false if notes_core::note_format::build::pays_for_itself(coin.sats, fee_rate) => WhyStays::NotInABlock,
            _ => WhyStays::TooSmall,
        };
        Stays(coins.into_iter().map(|coin| (coin, why(&coin))).collect())
    }
}

/// One of several transactions that move coins inside the notebook.
#[derive(Debug)]
pub enum Moving {
    Next(Box<Prepared>),
    /// Nothing is left to move, only these coins stay. What comes after it, the next card or
    /// [`end`], can be asked for now.
    Nothing(Stays),
}

// --- a payment ---

/// Pays one address, without a text (4.6): from other coins if they are enough, otherwise from the
/// newest coin of the chain. Then the record that keeps the chain is in it, unless it is known that
/// no contact can follow the chain. [`Prepared::after`] says which it was.
///
/// Coins on mailboxes are never used, and none that waits but the newest one, so
/// [`BuildError::NotEnoughMoney`] can come although the notebook has more: a smaller amount, or
/// [`end`]. It is a payment of its own: what an earlier one paid is paid again.
pub fn pay<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    to: &Paid,
    fee_rate: FeeRate,
) -> Result<Prepared, Refusal> {
    let mut work = Work::start(from, book)?;
    enough_for_each(core::slice::from_ref(to))?;
    let (chain, has_card) = (work.chain, from.may_have_card(book));
    let output = TxOut { value: to.sats, script_pubkey: to.script.clone() };
    let coins = std::mem::take(&mut work.coins);
    let pay = Payment { to: &output, coins: &coins, cards: work.cards, chain, has_card, keep: &[] };
    let finishing = work.finishing(&coins, fee_rate);
    let known = &mut work.known;
    let ((facts, input_waits, after), change) = from.reserving(book, |book, index| {
        let change = finishing.change(index)?;
        let built = known.ask(|facts| payment(&pay, change.clone(), fee_rate, finishing.lock_time(), facts))?;
        let after = after_payment(&built, chain, has_card);
        let meant = Meant::Payment { to: core::slice::from_ref(to), keeps_chain: after == After::ChainGoesOn };
        let (facts, waits) = read(&finishing, book, known, &built, &meant, Some(index))?;
        Ok((facts, waits, after))
    })?;
    Ok(prepared(facts, change, input_waits, after, Stays::default(), work.of))
}

/// By the coins, not by what the builder wrote: the bytes are held against this.
fn after_payment(built: &Unsigned, chain: OpenChain, has_card: bool) -> After {
    let newest = built.inputs().iter().any(|coin| chain == OpenChain::At(coin.outpoint));
    match (newest, has_card) {
        (true, true) => After::ChainGoesOn,
        (true, false) => After::ChainStops,
        (false, _) => After::ChainAsBefore,
    }
}

// --- a higher fee ---

/// For [`speed_up`](crate::notebook_send::speed_up), which has looked at the place, the block and
/// the least rate: a payment or a move again (4.6). Whom it pays, its coins and its change address
/// come from the journal alone.
pub(crate) fn again<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    old: Old,
    fee_rate: FeeRate,
) -> Result<Prepared, Refusal> {
    let tx = old.entry.transaction().clone();
    let not_replaceable = Refusal::Build(BuildError::NotReplaceable);
    let to = match (shape(&tx), old.entry.change_index()) {
        (Shape::WithChange { recipients, payer_change: None, .. }, Some(_)) => recipients,
        (Shape::Payment, Some(_)) => &tx.outputs()[..tx.outputs().len() - 1],
        (Shape::Payment, None) => tx.outputs(),
        _ => return Err(not_replaceable),
    };
    let is_step = classify(&tx).is_step();
    if to.len() > 1 || (to.is_empty() && is_step) {
        return Err(not_replaceable);
    }
    let spent: Vec<Outpoint> = tx.inputs().iter().map(|input| input.spends).collect();
    let cards = next_card(book);
    let make = |book: &Book, index: u32| {
        let mut known = Known::new(from, book);
        // A step goes on with the coin of its input 0. What is no step left the chain alone, or
        // stopped it: then the chain is open again without it, see below.
        let chain = if is_step { OpenChain::At(spent[0]) } else { old.chain };
        let mut finishing = Finishing { from, chain, coins: &old.coins, cards, tip: from.tip(), fee_rate };
        let (change, lock_time) = (finishing.change(index)?, finishing.lock_time());
        let paid: Vec<Paid> = to.iter().map(|to| Paid { script: to.script_pubkey.clone(), sats: to.value }).collect();
        let (built, after) = match to.first() {
            None => {
                let coin = |spent: &Outpoint| old.coins.iter().find(|coin| coin.outpoint == *spent).copied();
                let coins: Vec<Coin> = spent.iter().map(coin).collect::<Option<_>>().ok_or(BuildError::UnknownCoin)?;
                let ask = |facts: &ChainFacts<'_>| {
                    move_again(chain, &coins, change.clone(), fee_rate, lock_time, facts)
                };
                (known.ask(ask)?, After::AskAgain)
            }
            Some(to) => {
                // A step stays one (8.11).
                let has_card = is_step || from.may_have_card(book);
                let mut ask = |chain| {
                    let pay = Payment { to, coins: &old.coins, cards, chain, has_card, keep: &spent };
                    known.ask(|facts| payment(&pay, change.clone(), fee_rate, lock_time, facts))
                };
                let built = match ask(chain) {
                    Err(Refusal::Build(BuildError::ChainIsOpen(newest))) if spent.contains(&newest) => {
                        finishing.chain = OpenChain::At(newest);
                        ask(finishing.chain)
                    }
                    built => built,
                }?;
                let after = after_payment(&built, finishing.chain, has_card);
                (built, after)
            }
        };
        // The newest coin alone can be one that waits and was not in it.
        if built.inputs().iter().any(|coin| !coin.confirmed && !spent.contains(&coin.outpoint)) {
            return Err(BuildError::NotEnoughMoney.into());
        }
        old.paid.is_enough(&built)?;
        let meant = Meant::Payment { to: &paid, keeps_chain: after == After::ChainGoesOn };
        let (facts, waits) = read(&finishing, book, &mut known, &built, &meant, Some(index))?;
        Ok((facts, waits, after))
    };
    let ((facts, input_waits, after), change) = match old.entry.change_index() {
        Some(index) => (make(book, index)?, Change::AsBefore(index)),
        // It had no change, so its address was given back. With one more coin there can be one.
        None => from.reserving(book, make)?,
    };
    let of = old.of;
    let mut made = prepared(facts, change, input_waits, after, Stays::default(), of);
    made.replaces = Some(tx.txid());
    Ok(made)
}

// --- coins that move inside the notebook ---

/// Pays the coin of [`Refusal::PayToNotebookFirst`] to the next address of the notebook, so that it
/// can start a chain (4.2). Only this coin: it is looked again whether a note or an end still asks
/// for it, and if not, the answer is [`Refusal::LookAgain`].
///
/// Not for the newest coin of an open chain: that would break it.
pub fn pay_to_notebook<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    coin: &Outpoint,
    fee_rate: FeeRate,
) -> Result<Prepared, Refusal> {
    let mut work = Work::start(from, book)?;
    let coins = std::mem::take(&mut work.coins);
    let (chain, cards) = (work.chain, work.cards);
    let for_note = work.known.ask(|facts| note_input(chain, &coins, cards, fee_rate, facts))?;
    let for_end = work.known.ask(|facts| end_input(chain, &coins, cards, fee_rate, facts))?;
    let asked = match (for_note, for_end) {
        (NoteInput::PayToNotebookFirst(asked), _) if asked.outpoint == *coin => asked,
        (_, EndInput::PayToNotebookFirst(asked)) if asked.outpoint == *coin => asked,
        _ => return Err(Refusal::LookAgain),
    };
    let finishing = work.finishing(&coins, fee_rate);
    let known = &mut work.known;
    let ((facts, input_waits), change) = from.reserving(book, |book, index| {
        let built = move_one(asked, finishing.change(index)?, fee_rate, finishing.lock_time())?;
        read(&finishing, book, known, &built, &INSIDE, Some(index))
    })?;
    Ok(prepared(facts, change, input_waits, After::AskAgain, Stays::default(), work.of))
}

/// The next transaction of the emptying step (4.6), after which the next card is made: over the
/// coins of the mailboxes up to that of this card that are in blocks and pay for themselves.
/// [`Moving::Nothing`]: the card is made at once.
///
/// [`BuildError::NewestCoin`]: the newest coin of the chain lies on one of them. A note moves it on.
pub fn empty_mailboxes<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    fee_rate: FeeRate,
) -> Result<Moving, Refusal> {
    let Emptying { work, coins, later } = Emptying::start(from, book)?;
    let (chain, cards) = (work.chain, work.cards);
    work.next_move(book, &coins, fee_rate, later, |more| After::ThenCard { more }, |change, lock_time, facts| {
        empty(chain, &coins, cards, change, fee_rate, lock_time, facts)
    })
}

struct Emptying<'a, 'w, T: Transport> {
    work: Work<'a, 'w, T>,
    coins: Vec<Coin>,
    /// What stays and the builder does not name.
    later: Vec<(Coin, WhyStays)>,
}

impl<'a, 'w, T: Transport> Emptying<'a, 'w, T> {
    fn start(from: &'a Writer<'w, T>, book: &Book) -> Result<Self, Refusal> {
        let mut work = Work::start_with_all(from, book)?;
        let coins = std::mem::take(&mut work.coins);
        let cards = work.cards;
        let Cards::Next(card) = cards else {
            return Err(Refusal::NoMoreCards);
        };
        let of_no_card = mailbox_index(u8::MAX);
        let later = coins.iter().filter(|c| cards.is_mailbox(c.place) && c.place.index > mailbox_index(card));
        let why = |c: &Coin| if c.place.index > of_no_card { WhyStays::OnlyAtTheEnd } else { WhyStays::LaterCard };
        // What is moved is in blocks, so nothing waits behind it.
        let going = being_spent(from, book, &[]).filter(|(coin, _)| cards.is_mailbox(coin.place));
        let later = later.map(|coin| (*coin, why(coin))).chain(going).collect();
        Ok(Emptying { work, coins, later })
    }
}

/// The next join before an end that has more coins than fit into one transaction (6.3). Nothing
/// is paid out by it. [`Moving::Nothing`]: now [`end`], which says itself if it has to wait.
///
/// What stays is an ESTIMATE until the end is made: coins get into blocks meanwhile.
pub fn join_before_end<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    fee_rate: FeeRate,
) -> Result<Moving, Refusal> {
    let mut work = Work::start_with_all(from, book)?;
    let coins = std::mem::take(&mut work.coins);
    let first = work.last_input(&coins, fee_rate)?;
    // The end comes behind this coin, also if it waits.
    let going = being_spent(from, book, &[first.coin().outpoint]).collect();
    work.next_move(book, &coins, fee_rate, going, |more| After::ThenEnd { more }, |change, lock_time, facts| {
        join(first, &coins, change, fee_rate, lock_time, facts)
    })
}

// --- the end ---

/// Ends the notebook (6.3): `payouts` are paid, and `rest_to` gets all that is left. It spends the
/// coins of mailboxes too. [`Prepared::stays`] names every coin that it does not spend, and the
/// spent ones and these are all that the search found, but for the coins that went into a waiting
/// transaction which the end is built on. What another waiting transaction spends is
/// [`WhyStays::BeingSpent`]: no reason to wait, because it may never get into a block.
///
/// The scan is a search of the whole notebook ([`NotebookScan::is_whole`]), otherwise
/// [`Refusal::SearchFirst`]. On the owner's node a search that nobody saw end is not whole
/// ([`NotebookScan::not_whole`]), and one more there does not help: then another server is asked.
/// [`Refusal::JoinFirst`] and [`Refusal::WaitForABlock`] say what comes
/// before it.
pub fn end<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    payouts: &[Paid],
    rest_to: &[u8],
    fee_rate: FeeRate,
) -> Result<Prepared, Refusal> {
    let Ending { mut work, coins, transaction, stays } = Ending::start(from, book, payouts, rest_to, fee_rate)?;
    let finishing = work.finishing(&coins, fee_rate);
    let meant = Meant::End { to: payouts, rest_to };
    let (facts, input_waits) = read(&finishing, book, &mut work.known, &transaction, &meant, None)?;
    Ok(prepared(facts, Change::None, input_waits, After::Ended, stays, work.of))
}

struct Ending<'a, 'w, T: Transport> {
    work: Work<'a, 'w, T>,
    coins: Vec<Coin>,
    /// Not signed.
    transaction: Unsigned,
    stays: Stays,
}

impl<'a, 'w, T: Transport> Ending<'a, 'w, T> {
    fn start(
        from: &'a Writer<'w, T>,
        book: &Book,
        payouts: &[Paid],
        rest_to: &[u8],
        fee_rate: FeeRate,
    ) -> Result<Self, Refusal> {
        let mut work = Work::start_with_all(from, book)?;
        if !from.scan.is_whole() {
            return Err(Refusal::SearchFirst);
        }
        enough_for_each(payouts)?;
        // It would come back to the notebook that is ended by it.
        if payouts.iter().map(|to| to.script.as_slice()).chain([rest_to]).any(|script| book.gives(script)) {
            return Err(BuildError::Recipient.into());
        }
        let coins = std::mem::take(&mut work.coins);
        let first = work.last_input(&coins, fee_rate)?;
        let lock_time = work.finishing(&coins, fee_rate).lock_time();
        let outputs = || payouts.iter().map(|to| TxOut { value: to.sats, script_pubkey: to.script.clone() }).collect();
        let made = work.known.ask(|facts| {
            last_one(first, &coins, outputs(), rest_to.to_vec(), fee_rate, lock_time, facts)
        });
        let End { transaction, left, beyond, .. } = made.map_err(|why| match why {
            Refusal::Build(BuildError::JoinFirst) => Refusal::JoinFirst,
            Refusal::Build(BuildError::NotInABlock(waits)) => {
                coins.iter().find(|coin| coin.outpoint == waits).map_or(why, |coin| Refusal::WaitForABlock(*coin))
            }
            why => why,
        })?;
        let mut stays = Stays::left(left, &beyond, fee_rate);
        let spent: Vec<Outpoint> = transaction.inputs().iter().map(|coin| coin.outpoint).collect();
        stays.0.extend(being_spent(from, book, &spent));
        Ok(Ending { work, coins, transaction, stays })
    }
}

// --- before it is asked for ---

/// What [`end`] or [`empty_mailboxes`] would do with the coins of now, for the page on which the
/// owner decides. Nothing is signed, reserved or written, so nothing can be sent by it, and what
/// counts is what the signed bytes say later.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Estimate {
    /// The coins that it would spend. Empty: there is nothing to move, and all that follows but
    /// `stays` is 0.
    pub spends: Vec<Coin>,
    pub fee: u64,
    /// What its one output would have: for whom the rest is, or for the notebook itself.
    pub arrives: u64,
    /// How many more follow, as in [`After`].
    pub more: usize,
    pub stays: Stays,
}

impl Estimate {
    /// What the coins that it would spend have.
    pub fn spent(&self) -> u64 {
        self.spends.iter().fold(0, |sum, coin| sum.saturating_add(coin.sats))
    }

    fn of(built: &Unsigned, to: &[u8], more: usize, stays: Stays) -> Self {
        let transaction = built.transaction();
        let arrives = transaction.outputs.iter().filter(|output| output.script_pubkey == to).map(|output| output.value);
        Estimate { spends: built.inputs().to_vec(), fee: built.fee(), arrives: arrives.sum(), more, stays }
    }
}

/// Of [`end`] with the rest alone. The refusals are the same, but for those of the signed bytes.
pub fn estimate_end<T: Transport>(
    from: &Writer<'_, T>,
    book: &Book,
    rest_to: &[u8],
    fee_rate: FeeRate,
) -> Result<Estimate, Refusal> {
    let Ending { transaction, stays, .. } = Ending::start(from, book, &[], rest_to, fee_rate)?;
    Ok(Estimate::of(&transaction, rest_to, 0, stays))
}

/// Of the next [`empty_mailboxes`]. The refusals are the same, but for those of the signed bytes.
pub fn estimate_emptying<T: Transport>(
    from: &Writer<'_, T>,
    book: &Book,
    fee_rate: FeeRate,
) -> Result<Estimate, Refusal> {
    let Emptying { mut work, coins, later } = Emptying::start(from, book)?;
    let (chain, cards) = (work.chain, work.cards);
    // Every address of the notebook has the same size.
    let change = work.finishing(&coins, fee_rate).change(0)?;
    let moves = work.known.ask(|facts| empty(chain, &coins, cards, change.clone(), fee_rate, 0, facts))?;
    let mut stays = Stays::left(moves.left, &moves.beyond, fee_rate);
    stays.0.extend(later);
    Ok(match &moves.next {
        None => Estimate { stays, ..Default::default() },
        Some(built) => Estimate::of(built, &change, moves.then, stays),
    })
}

// --- what they share ---

/// Coins that move inside the notebook, never the newest one of an open chain.
const INSIDE: Meant<'static> = Meant::Payment { to: &[], keeps_chain: false };

/// The answers that all of them need first.
struct Work<'a, 'w, T: Transport> {
    from: &'a Writer<'w, T>,
    of: Moment,
    chain: OpenChain,
    /// Never empty.
    coins: Vec<Coin>,
    cards: Cards,
    known: Known<'w, T>,
}

impl<'a, 'w, T: Transport> Work<'a, 'w, T> {
    fn start(from: &'a Writer<'w, T>, book: &Book) -> Result<Self, Refusal> {
        let of = book.moment();
        let (chain, _, coins) = from.starts(book)?;
        if coins.is_empty() {
            return Err(Refusal::NoCoin);
        }
        Ok(Work { from, of, chain, coins, cards: next_card(book), known: Known::new(from, book) })
    }

    /// For what names the coins that stay: it is known of each one whether it is spent.
    fn start_with_all(from: &'a Writer<'w, T>, book: &Book) -> Result<Self, Refusal> {
        let work = Self::start(from, book)?;
        if a_spend_is_in_doubt(from.scan) {
            return Err(NoAnswer::NotSigned.into());
        }
        Ok(work)
    }

    fn finishing<'c>(&self, coins: &'c [Coin], fee_rate: FeeRate) -> Finishing<'c, 'w, T>
    where
        'a: 'c,
    {
        Finishing { from: self.from, chain: self.chain, coins, cards: self.cards, tip: self.from.tip(), fee_rate }
    }

    fn last_input(&mut self, coins: &[Coin], fee_rate: FeeRate) -> Result<LastInput, Refusal> {
        let (chain, cards) = (self.chain, self.cards);
        match self.known.ask(|facts| end_input(chain, coins, cards, fee_rate, facts))? {
            EndInput::Use(first) => Ok(first),
            EndInput::PayToNotebookFirst(coin) => Err(Refusal::PayToNotebookFirst(coin)),
            EndInput::NoCoin => Err(Refusal::NoCoin),
        }
    }

    /// `later`: coins that stay and that the builder does not name.
    fn next_move(
        mut self,
        book: &mut Book,
        coins: &[Coin],
        fee_rate: FeeRate,
        later: Vec<(Coin, WhyStays)>,
        after: impl FnOnce(usize) -> After,
        ask: impl Fn(Vec<u8>, u32, &ChainFacts<'_>) -> Result<Moves, BuildError>,
    ) -> Result<Moving, Refusal> {
        let finishing = self.finishing(coins, fee_rate);
        let known = &mut self.known;
        let ((made, stays), change) = self.from.reserving(book, |book, index| {
            let change = finishing.change(index)?;
            let moves = known.ask(|facts| ask(change.clone(), finishing.lock_time(), facts))?;
            let mut stays = Stays::left(moves.left, &moves.beyond, fee_rate);
            stays.0.extend(later);
            let Some(built) = moves.next else {
                return Ok((None, stays));
            };
            let (facts, waits) = read(&finishing, book, known, &built, &INSIDE, Some(index))?;
            Ok((Some((facts, waits, after(moves.then))), stays))
        })?;
        match (made, change) {
            (Some((facts, waits, after)), change) => {
                Ok(Moving::Next(Box::new(prepared(facts, change, waits, after, stays, self.of))))
            }
            (None, Change::Reserved(unused)) => {
                book.release(self.from.keys, unused)?;
                Ok(Moving::Nothing(stays))
            }
            (None, Change::AsBefore(_) | Change::None) => Ok(Moving::Nothing(stays)),
        }
    }
}

/// Whether it is not known of a coin if it is spent: a transaction is said to spend it, and its
/// signature is not right. No list of coins has that coin, so it would stay without a word.
fn a_spend_is_in_doubt(scan: &NotebookScan) -> bool {
    scan.coins.iter().any(|found| scan.spends(&found.coin.outpoint).is_none())
}

/// See [`coins_being_spent`].
fn being_spent<T: Transport>(
    from: &Writer<'_, T>,
    book: &Book,
    with: &[Outpoint],
) -> impl Iterator<Item = (Coin, WhyStays)> {
    coins_being_spent(from.scan, book, with).into_iter().map(|coin| (coin, WhyStays::BeingSpent))
}

/// Signs, and reads the finished bytes again. And whether a coin it spends is in no block.
fn read<T: Transport>(
    finishing: &Finishing<'_, '_, T>,
    book: &Book,
    known: &mut Known<'_, T>,
    built: &Unsigned,
    meant: &Meant<'_>,
    change_index: Option<u32>,
) -> Result<(Facts, Option<InputWaits>), Refusal> {
    let waits = known.ask(|facts| {
        let mut waits = None;
        for coin in built.inputs().iter().filter(|coin| !coin.confirmed) {
            if facts.waits_on_others(coin)? {
                return Ok(Some(InputWaits::OnOthers));
            }
            waits = Some(InputWaits::OnOwn);
        }
        Ok(waits)
    })?;
    Ok((finishing.finish_built(book, &known.fetched, built, meant, change_index)?, waits))
}

fn prepared(
    facts: Facts,
    change: Change,
    input_waits: Option<InputWaits>,
    after: After,
    stays: Stays,
    of: Moment,
) -> Prepared {
    Prepared { facts, change, card: None, input_waits, starts_chain: None, replaces: None, after, stays, of }
}

#[cfg(test)]
#[path = "notebook_pay_tests.rs"]
mod tests;
