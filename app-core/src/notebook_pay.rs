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
//! The fee of none of them can be raised yet: [`speed_up`](crate::notebook_send::speed_up) refuses
//! them.
//!
//! [`Session::refresh`]: crate::notebook_state::Session::refresh

use notes_core::note_format::build::{
    empty_mailboxes as empty, end as last_one, join_before_end as join, pay_to_notebook as move_one, payment, End,
    FeeRate, Moves, Payment, Unsigned,
};
use notes_core::note_format::coins::{
    end_input, note_input, Cards, Coin, EndInput, Facts as ChainFacts, LastInput, NoteInput, OpenChain,
};
use notes_core::note_format::parse::Outpoint;
use notes_core::note_format::BuildError;
use notes_core::tx::TxOut;

use crate::chain::Transport;
use crate::notebook_account::mailbox_index;
use crate::notebook_confirm::{Facts, Meant, Paid};
use crate::notebook_scan::NotebookScan;
use crate::notebook_send::{enough_for_each, next_card, Finishing, InputWaits, Known, Prepared, Refusal, Writer};
use crate::notebook_state::NoAnswer;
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
    /// What was refused with [`Refusal::PayToNotebookFirst`] is asked again after a refresh. An end
    /// also waits until this is in a block.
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
    /// It lies on the mailbox of a card that is not the next one. It leaves before that card is made.
    LaterCard,
    /// It lies on an address of a mailbox to which no card belongs. It leaves when the notebook ends.
    OnlyAtTheEnd,
}

/// Coins that stay behind. The app names them with their sum.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Stays(Vec<(Coin, WhyStays)>);

impl Stays {
    pub fn coins(&self) -> &[(Coin, WhyStays)] {
        &self.0
    }

    pub fn sats(&self) -> u64 {
        self.0.iter().fold(0, |sum, (coin, _)| sum.saturating_add(coin.sats))
    }

    /// Coins that a transaction with this fee rate leaves because of what they are.
    fn left(coins: Vec<Coin>, fee_rate: FeeRate) -> Self {
        let why = |coin: &Coin| match coin.confirmed {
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
        // By the coins, not by what the builder wrote: the bytes are held against this.
        let newest = built.inputs().iter().any(|coin| chain == OpenChain::At(coin.outpoint));
        let after = match (newest, has_card) {
            (true, true) => After::ChainGoesOn,
            (true, false) => After::ChainStops,
            (false, _) => After::ChainAsBefore,
        };
        let meant = Meant::Payment { to: core::slice::from_ref(to), keeps_chain: after == After::ChainGoesOn };
        let (facts, waits) = read(&finishing, book, known, &built, &meant, Some(index))?;
        Ok((facts, waits, after))
    })?;
    Ok(prepared(facts, change, input_waits, after, Stays::default(), work.of))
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
    let mut work = Work::start_with_all(from, book)?;
    let coins = std::mem::take(&mut work.coins);
    let (chain, cards) = (work.chain, work.cards);
    let Cards::Next(card) = cards else {
        return Err(Refusal::NoMoreCards);
    };
    let of_no_card = mailbox_index(u8::MAX);
    let later = coins.iter().filter(|c| cards.is_mailbox(c.place) && c.place.index > mailbox_index(card));
    let why = |c: &Coin| if c.place.index > of_no_card { WhyStays::OnlyAtTheEnd } else { WhyStays::LaterCard };
    let later = later.map(|coin| (*coin, why(coin))).collect();
    work.next_move(book, &coins, fee_rate, later, |more| After::ThenCard { more }, |change, lock_time, facts| {
        empty(chain, &coins, cards, change, fee_rate, lock_time, facts)
    })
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
    work.next_move(book, &coins, fee_rate, Vec::new(), |more| After::ThenEnd { more }, |change, lock_time, facts| {
        join(first, &coins, change, fee_rate, lock_time, facts)
    })
}

// --- the end ---

/// Ends the notebook (6.3): `payouts` are paid, and `rest_to` gets all that is left. It spends the
/// coins of mailboxes too. [`Prepared::stays`] names every coin that it does not spend, and the
/// spent ones and these are all that the search found.
///
/// The scan is a search of the whole notebook ([`NotebookScan::is_whole`]), otherwise
/// [`Refusal::SearchFirst`]. [`Refusal::JoinFirst`] and [`Refusal::WaitForABlock`] say what comes
/// before it.
pub fn end<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    payouts: &[Paid],
    rest_to: &[u8],
    fee_rate: FeeRate,
) -> Result<Prepared, Refusal> {
    let mut work = Work::start_with_all(from, book)?;
    if !from.scan.is_whole() {
        return Err(Refusal::SearchFirst);
    }
    enough_for_each(payouts)?;
    let coins = std::mem::take(&mut work.coins);
    let first = work.last_input(&coins, fee_rate)?;
    let finishing = work.finishing(&coins, fee_rate);
    let outputs = || payouts.iter().map(|to| TxOut { value: to.sats, script_pubkey: to.script.clone() }).collect();
    let made = work.known.ask(|facts| {
        last_one(first, &coins, outputs(), rest_to.to_vec(), fee_rate, finishing.lock_time(), facts)
    });
    let End { transaction, left, .. } = made.map_err(|why| match why {
        Refusal::Build(BuildError::JoinFirst) => Refusal::JoinFirst,
        Refusal::Build(BuildError::NotInABlock(waits)) => {
            coins.iter().find(|coin| coin.outpoint == waits).map_or(why, |coin| Refusal::WaitForABlock(*coin))
        }
        why => why,
    })?;
    let meant = Meant::End { to: payouts, rest_to };
    let (facts, input_waits) = read(&finishing, book, &mut work.known, &transaction, &meant, None)?;
    Ok(prepared(facts, Change::None, input_waits, After::Ended, Stays::left(left, fee_rate), work.of))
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
            let mut stays = Stays::left(moves.left, fee_rate);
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
