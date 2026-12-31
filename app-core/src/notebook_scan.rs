//! Everything on the chain that belongs to one notebook, and which notebooks of
//! a phrase exist (docs/NOTE-FORMAT.md 3.3, 4.4). Only public data: no private
//! key, no phrase, no opened note. Nothing is kept unless the whole scan
//! succeeded, so a server that fails halfway never makes a notebook look empty.
//!
//! [`Reach`] says which addresses to ask. Coins, spends and whose a transaction
//! is all come from the transactions of the addresses that were asked, now or
//! for the result before, so any other address counts as a stranger's.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::hashes::{hash160, Hash};
use notes_core::note_format::coins::{Coin, Place, Spend};
use notes_core::note_format::parse::{Outpoint, ParsedTx, Txid};
use notes_core::note_format::shape::{classify, shape, Class, Shape};
use notes_core::note_format::signed::Signed;
use notes_core::Network;
use serde::{Deserialize, Serialize};

use crate::chain::places::{txid_from_hex, txid_hex};
use crate::chain::{AddrStats, ChainClient, EsploraTx, Transport};
use crate::funding::DerivedAddr;
use crate::notebook_account::{
    mailbox_index, next_notebook_to_restore, AddressBook, History, Notebook, RestoreScan, CHANGE, GAP, RECEIVE,
};
use crate::Error;

/// The version of the saved result that this code reads and writes. Version 1, which
/// no released app wrote, had the address of every mailbox and is refused. No app wrote version 2
/// without the time of the blocks, so that came without a new one.
pub const SCAN_VERSION: u32 = 2;

/// A server that reports history on every address would keep a scan going for
/// ever. No notebook needs this many.
const MOST_ADDRESSES: usize = 10_000;

/// What a scan asks a chain source. [`ChainClient`] answers all of it for every
/// backend. The answers to a list come one for each, in the order asked: a list
/// goes to the server at once where the backend can do that.
pub trait NotebookSource {
    fn stats(&self, addresses: &[&str]) -> Result<Vec<AddrStats>, Error>;
    fn history(&self, address: &str) -> Result<Vec<EsploraTx>, Error>;
    fn raw_txs(&self, txids: &[&str]) -> Result<Vec<String>, Error>;
}

impl<T: Transport> NotebookSource for ChainClient<T> {
    fn stats(&self, addresses: &[&str]) -> Result<Vec<AddrStats>, Error> {
        self.address_stats_many(addresses)
    }
    fn history(&self, address: &str) -> Result<Vec<EsploraTx>, Error> {
        self.full_history(address)
    }
    fn raw_txs(&self, txids: &[&str]) -> Result<Vec<String>, Error> {
        self.fetch_tx_hex_many(txids)
    }
}

/// How far a scan looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    /// Both chains with the gap, and every mailbox: a restore, or "search again".
    Everything,
    /// Only what can have changed since the last result. `cards` is how many card
    /// numbers the owner has used, 0 to 256; the mailbox one further is asked too.
    ///
    /// Not found until [`Reach::Everything`]: a payment from outside to a mailbox
    /// above `cards`, to a change address without a coin, or to an unused address
    /// past the next ones. A block that was undone is not seen on an address that
    /// is not asked, and a kept height can then be old until
    /// [`Reach::Everything`].
    Refresh { cards: u16 },
}

/// Whose a transaction is (4.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    /// Input 0 spends a coin of the notebook and passes 9.2: a source without
    /// keys cannot make one up.
    Own,
    /// Not own, and it pays a receive address: as a recipient of a note, or with
    /// any output of an ordinary payment.
    Received,
    /// Anything else, as a stranger's change that lands on the notebook.
    Other,
}

/// One transaction of the notebook. The bytes are kept: opening a private note
/// needs them later.
#[derive(Debug, Clone)]
pub struct ScannedTx {
    pub raw: Vec<u8>,
    pub tx: ParsedTx,
    /// `None`: waiting.
    pub height: Option<u64>,
    /// The time in the header of its block, in seconds since 1970, if the server says it with the
    /// history. A miner sets it.
    pub time: Option<u64>,
    pub whose: Whose,
    pub class: Class,
}

/// A coin that no confirmed transaction has spent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScannedCoin {
    pub coin: Coin,
    /// A waiting transaction that spends it: not free for a new one.
    pub spent_by: Option<Txid>,
}

/// An address that was asked, used or not, and its last answer.
#[derive(Debug, Clone)]
struct Asked {
    place: Place,
    stats: AddrStats,
    txids: BTreeSet<Txid>,
}

/// The numbers of an address without any history.
const UNUSED: AddrStats = AddrStats {
    chain_tx_count: 0,
    chain_funded: 0,
    chain_spent: 0,
    mempool_tx_count: 0,
    mempool_funded: 0,
    mempool_spent: 0,
};

impl Asked {
    /// The card whose mailbox this is, if the answer was that nothing ever paid it.
    fn unused_mailbox(&self) -> Option<u8> {
        let card = u8::try_from(self.place.index / 2).ok()?;
        let is_mailbox = self.place.chain == RECEIVE as u32 && self.place.index == mailbox_index(card);
        (is_mailbox && self.stats == UNUSED && self.txids.is_empty()).then_some(card)
    }
}

/// What one scan of one notebook found.
#[derive(Debug, Clone)]
pub struct NotebookScan {
    pub number: u32,
    network: Network,
    /// [`Notebook::account_tag`]: tells which notebook of which phrase this is.
    account: String,
    pub transactions: BTreeMap<Txid, ScannedTx>,
    pub coins: Vec<ScannedCoin>,
    /// By script.
    addresses: BTreeMap<Vec<u8>, Asked>,
    /// The signed spends of the notebook's outputs, and whether each is in a block.
    spends: BTreeMap<Outpoint, Vec<(Signed, bool)>>,
    /// Coins of the notebook, each with a transaction that spends it and does not
    /// pass 9.2. Its bytes may be damaged: the id does not cover the signature.
    refused: BTreeSet<(Outpoint, Txid)>,
    /// See [`Self::is_whole`]. It is not saved.
    whole: bool,
}

impl NotebookScan {
    /// Whether the scan that made this searched the whole notebook ([`Reach::Everything`]), and it
    /// was not read from a file. Only then what is not here was not found: a quick look asks only
    /// where something can have changed. The caller uses it at once. Unlike a [`FullScan`] this
    /// can be copied and kept.
    pub fn is_whole(&self) -> bool {
        self.whole
    }

    /// The same, where the server is not known to have searched all of it: then what is not here
    /// was only not found.
    pub fn not_whole(self) -> Self {
        NotebookScan { whole: false, ..self }
    }

    pub fn has_history(&self) -> bool {
        !self.transactions.is_empty()
    }

    /// For [`notes_core::note_format::coins::Facts::transaction`].
    pub fn transaction(&self, txid: &Txid) -> Option<&ParsedTx> {
        self.transactions.get(txid).map(|t| &t.tx)
    }

    /// For [`notes_core::note_format::coins::Facts::is_own`].
    pub fn is_own(&self, script: &[u8]) -> bool {
        self.place_of(script).is_some()
    }

    /// Where in the notebook a script is, used or not. `None` for a stranger's, and for
    /// an address of the notebook that no scan has asked yet: one that the book gave
    /// since the last scan can be that.
    pub fn place_of(&self, script: &[u8]) -> Option<Place> {
        self.addresses.get(script).map(|a| a.place)
    }

    /// What the last answer for an address was, or more if a transaction of this
    /// result pays it; `None` if it was never asked. A refresh does not ask every
    /// address, so the answer can be from an earlier scan.
    pub fn history_of(&self, chain: usize, index: u32) -> Option<History> {
        let at = |a: &(&Vec<u8>, &Asked)| a.1.place.chain as usize == chain && a.1.place.index == index;
        let (spk, asked) = self.addresses.iter().find(at)?;
        let paying = self.transactions.values().filter(|t| t.tx.outputs().iter().any(|o| o.script_pubkey == *spk));
        let paid = paying.map(|t| if t.height.is_some() { History::Confirmed } else { History::Unconfirmed });
        paid.chain([history_in(&asked.stats)]).max()
    }

    /// Every address that this result has as paid, and whether in a block.
    fn paid(&self) -> BTreeMap<(usize, u32), bool> {
        let answered = self.addresses.values().map(|a| (a.place, history_in(&a.stats)));
        let listed = self.transactions.values().flat_map(|t| {
            let known = t.tx.outputs().iter().filter_map(|output| self.place_of(&output.script_pubkey));
            known.map(|place| (place, if t.height.is_some() { History::Confirmed } else { History::Unconfirmed }))
        });
        let mut paid = BTreeMap::new();
        for (place, history) in answered.chain(listed).filter(|(_, history)| *history != History::None) {
            *paid.entry((place.chain as usize, place.index)).or_default() |= history == History::Confirmed;
        }
        paid
    }

    pub(crate) fn network(&self) -> Network {
        self.network
    }

    /// Whether this is a scan of that notebook, of the same phrase.
    pub(crate) fn is_of(&self, notebook: &Notebook) -> Result<bool, Error> {
        Ok((self.number, self.network, &self.account)
            == (notebook.number(), notebook.network(), &notebook.account_tag()?))
    }

    /// The scripts of the addresses that the book can have given and that no scan asked for yet.
    pub(crate) fn not_asked(&self, book: &AddressBook, notebook: &Notebook) -> Result<BTreeSet<Vec<u8>>, Error> {
        let asked: BTreeSet<_> = self.addresses.values().map(|a| (a.place.chain, a.place.index)).collect();
        let given = [RECEIVE, CHANGE].into_iter().flat_map(|chain| {
            book.within_reach(chain).into_iter().map(move |index| (chain, index))
        });
        let missing = given.filter(|(chain, index)| !asked.contains(&(*chain as u32, *index)));
        missing.map(|(chain, index)| Ok(notebook.address(chain, index)?.spk)).collect()
    }

    /// A new book with every address that this result has as used: for a notebook whose book
    /// is lost.
    pub(crate) fn new_address_book(&self, notebook: &Notebook) -> Result<AddressBook, Error> {
        if !self.is_of(notebook)? {
            return Err(Error::Store("the scan of another notebook".into()));
        }
        let mut book = AddressBook::new(notebook)?;
        for a in self.addresses.values() {
            let (chain, index) = (a.place.chain as usize, a.place.index);
            let history = self.history_of(chain, index).unwrap_or(History::None);
            if history != History::None {
                book.mark_used(chain, index, history == History::Confirmed)?;
            }
        }
        Ok(book)
    }

    /// The spends of an output of the notebook, as
    /// [`notes_core::note_format::coins::newest_coin`] asks for them. `None`: not
    /// known, for an output of another, and for a coin with a spend that does not
    /// pass 9.2. `newest_coin` then gives no answer, where an empty list would say
    /// that the coin is unspent.
    pub fn spends(&self, coin: &Outpoint) -> Option<Vec<Spend<'_>>> {
        let (txid, _) = notes_core::note_format::parse::split_outpoint(coin);
        let output = self.transaction(&txid)?.output_at(coin)?;
        if !self.is_own(&output.script_pubkey) || self.refused.iter().any(|(c, _)| c == coin) {
            return None;
        }
        let found = self.spends.get(coin).into_iter().flatten();
        Some(found.map(|(tx, confirmed)| Spend { tx, confirmed: *confirmed }).collect())
    }
}

/// Scan one notebook and put the addresses found used into its book. `before` is
/// the last result for this notebook. [`Reach::Refresh`] needs it, and looks at
/// everything without it. On an error the book is unchanged.
///
/// An address that the book has as used and that no payment pays any more stays
/// used: [`AddressBook::mark_gone`] is for the caller, who knows what it sent.
///
/// **The book and `before` are two files, and one can be older than the other**: a stop
/// between the two writes, or a write that was refused. A refresh asks what only the book has
/// as used, and the book gets what only `before` has as paid. The caller saves the book first
/// all the same, and no result without its book: until the next scan an older book gives a
/// paid address again.
pub fn scan_notebook(
    source: &impl NotebookSource,
    notebook: &Notebook,
    book: &mut AddressBook,
    before: Option<&NotebookScan>,
    reach: Reach,
) -> Result<NotebookScan, Error> {
    // A copy to work on. Reading it back refuses the book of another notebook.
    let mut marked = AddressBook::from_json(&book.to_json()?, notebook)?;
    if let Some(before) = before {
        if (before.network, &before.account) != (notebook.network(), &notebook.account_tag()?) {
            return Err(Error::Store("the last result belongs to another notebook".into()));
        }
        // One that the book has as used stays as it is: its payment can be gone.
        for ((chain, index), confirmed) in before.paid() {
            if !marked.is_used(chain, index) {
                marked.mark_used(chain, index, confirmed)?;
            }
        }
    }
    let mut walk = Walk::new(source, notebook, before, &[]);
    match (reach, before) {
        (Reach::Refresh { cards }, Some(before)) => walk.refresh(before, &marked, cards)?,
        _ => walk.everything()?,
    }
    walk.mark(&mut marked)?;
    let scan = walk.finish()?;
    *book = marked;
    Ok(scan)
}

/// A result with [`Reach::Everything`] that the server gave just now, never one that was
/// read from a file. Only [`search_notebook`], [`search_again`] and [`find_notebooks`] make one.
///
/// ```compile_fail,E0308
/// use app_core::notebook_scan::{FullScan, NotebookScan};
/// fn as_new(saved: NotebookScan) -> FullScan {
///     saved
/// }
/// ```
pub struct FullScan(NotebookScan);

impl FullScan {
    pub fn into_scan(self) -> NotebookScan {
        self.0
    }

    /// For a new notebook with this number: `None` if it has a history.
    pub fn never_used(&self) -> Option<NeverUsed> {
        let FullScan(scan) = self;
        (!scan.has_history()).then(|| NeverUsed {
            first: false,
            unseen_end: false,
            network: scan.network,
            number: scan.number,
            account: scan.account.clone(),
        })
    }
}

impl core::ops::Deref for FullScan {
    type Target = NotebookScan;

    fn deref(&self) -> &NotebookScan {
        &self.0
    }
}

/// Everything of one notebook, without a last result, and a new book, filled.
pub fn search_notebook(
    source: &impl NotebookSource,
    notebook: &Notebook,
) -> Result<(FullScan, AddressBook), Error> {
    let mut book = AddressBook::new(notebook)?;
    let scan = scan_notebook(source, notebook, &mut book, None, Reach::Everything)?;
    Ok((FullScan(scan), book))
}

/// Everything of a notebook that has a book, again. As [`scan_notebook`] with [`Reach::Everything`],
/// and the result says that it was made like that:
/// `what_is_missing` takes nothing else.
pub fn search_again(
    source: &impl NotebookSource,
    notebook: &Notebook,
    book: &mut AddressBook,
    before: Option<&NotebookScan>,
) -> Result<FullScan, Error> {
    scan_notebook(source, notebook, book, before, Reach::Everything).map(FullScan)
}

/// That a notebook was never used: where the number of a new one comes from. For one
/// notebook, and used up by [`crate::notebook_store::Files::new_notebook`].
pub struct NeverUsed {
    network: Network,
    number: u32,
    account: String,
    /// No chain was asked: only for a phrase without any notebook.
    first: bool,
    /// See [`Self::end_not_seen`].
    unseen_end: bool,
}

impl NeverUsed {
    /// The caller states that this app made the phrase just now, on this device, and that
    /// nobody typed or restored it. Only for notebook 0, the first one. For any other phrase and
    /// every further notebook there is [`find_notebooks`].
    pub fn phrase_just_made(notebook: &Notebook) -> Result<Self, Error> {
        if notebook.number() != 0 {
            return Err(Error::Store("a further notebook comes from a search".into()));
        }
        Self::of(notebook, true)
    }

    #[cfg(test)]
    pub(crate) fn as_if_searched(notebook: &Notebook) -> Self {
        Self::of(notebook, false).unwrap()
    }

    /// The same, where nobody saw the owner's node end that search
    /// ([`searched_whole`](crate::chain::ChainClient::searched_whole)): another device may use this
    /// number, and the new book says that it is not known
    /// ([`Book::unseen_end`](crate::notebook_store::Book::unseen_end)).
    pub fn end_not_seen(self) -> Self {
        NeverUsed { unseen_end: true, ..self }
    }

    pub(crate) fn has_unseen_end(&self) -> bool {
        self.unseen_end
    }

    pub(crate) fn is_first(&self) -> bool {
        self.first
    }

    fn of(notebook: &Notebook, first: bool) -> Result<Self, Error> {
        Ok(NeverUsed {
            first,
            unseen_end: false,
            network: notebook.network(),
            number: notebook.number(),
            account: notebook.account_tag()?,
        })
    }

    pub(crate) fn is_for(&self, notebook: &Notebook) -> Result<bool, Error> {
        Ok((self.network, self.number, &self.account)
            == (notebook.network(), notebook.number(), &notebook.account_tag()?))
    }
}

/// What [`find_notebooks`] found, by number.
pub struct FoundNotebooks(Vec<(FullScan, AddressBook)>);

impl core::ops::Deref for FoundNotebooks {
    type Target = [(FullScan, AddressBook)];

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl FoundNotebooks {
    pub fn into_vec(self) -> Vec<(FullScan, AddressBook)> {
        self.0
    }

    /// For a new notebook: `None` if the number has history, or was not searched.
    pub fn never_used(&self, number: u32) -> Option<NeverUsed> {
        self.0.iter().find(|(scan, _)| scan.number == number)?.0.never_used()
    }
}

/// The notebooks a phrase has, from number 0 until two in a row without history
/// (those two included). `notebook` gives the notebook of a number. The books are
/// new ones, filled.
pub fn find_notebooks(
    source: &impl NotebookSource,
    mut notebook: impl FnMut(u32) -> Result<Notebook, Error>,
) -> Result<FoundNotebooks, Error> {
    let mut found: Vec<(FullScan, AddressBook)> = Vec::new();
    let mut history = Vec::new();
    while let Some(number) = next_notebook_to_restore(&history) {
        let notebook = notebook(number)?;
        let mut walk = Walk::new(source, &notebook, None, &found);
        walk.everything()?;
        let mut book = AddressBook::new(&notebook)?;
        walk.mark(&mut book)?;
        let scan = walk.finish()?;
        history.push(scan.has_history());
        found.push((FullScan(scan), book));
    }
    Ok(FoundNotebooks(found))
}

fn history_in(stats: &AddrStats) -> History {
    if stats.chain_tx_count > 0 {
        History::Confirmed
    } else if stats.mempool_tx_count > 0 {
        History::Unconfirmed
    } else {
        History::None
    }
}

/// The block of a transaction: its height, and its time if the server said it. `None`: it waits.
type Block = Option<(u64, Option<u64>)>;

/// One scan while it runs.
struct Walk<'a, S> {
    source: &'a S,
    notebook: &'a Notebook,
    before: Option<&'a NotebookScan>,
    /// The notebooks scanned just before, whose transactions are not fetched again.
    earlier: &'a [(FullScan, AddressBook)],
    /// By script. In a refresh it starts as the last result has it.
    addresses: BTreeMap<Vec<u8>, Asked>,
    /// An address whose numbers did not move keeps its list: in a refresh only.
    reuse: bool,
    /// The scripts asked in this scan.
    asked: BTreeSet<Vec<u8>>,
    /// What the histories of this scan say of each transaction's block.
    listed: BTreeMap<Txid, Block>,
    fetched: BTreeMap<Txid, (Vec<u8>, ParsedTx)>,
    /// The search of everything came to its end.
    whole: bool,
}

impl<'a, S: NotebookSource> Walk<'a, S> {
    fn new(
        source: &'a S,
        notebook: &'a Notebook,
        before: Option<&'a NotebookScan>,
        earlier: &'a [(FullScan, AddressBook)],
    ) -> Self {
        Walk {
            source,
            notebook,
            before,
            earlier,
            addresses: BTreeMap::new(),
            reuse: false,
            asked: BTreeSet::new(),
            listed: BTreeMap::new(),
            fetched: BTreeMap::new(),
            whole: false,
        }
    }

    fn everything(&mut self) -> Result<(), Error> {
        let mut restore = RestoreScan::new(self.notebook);
        loop {
            let ask = restore.to_ask()?;
            if ask.is_empty() {
                break;
            }
            for (chain, index, history) in self.ask(ask)? {
                restore.answer(chain, index, history)?;
            }
        }
        self.fetch_listed()?;
        self.whole = true;
        Ok(())
    }

    /// First what can have changed, then what those transactions pay, until
    /// nothing new turns up. A note of another device with the same phrase spends
    /// a coin that is asked about, and so leads to its own change.
    fn refresh(&mut self, before: &NotebookScan, book: &AddressBook, cards: u16) -> Result<(), Error> {
        self.addresses = before.addresses.clone();
        self.reuse = true;
        let mut next = BTreeSet::new();
        for a in before.addresses.values() {
            let used_receive = a.place.chain == RECEIVE as u32 && history_in(&a.stats) != History::None;
            if used_receive || self.waits(&a.txids) {
                next.insert((a.place.chain as usize, a.place.index));
            }
        }
        next.extend(before.coins.iter().map(|c| (c.coin.place.chain as usize, c.coin.place.index)));
        let pending: BTreeSet<u32> = book.pending_change().map(|r| r.index).collect();
        next.extend(pending.iter().map(|&i| (CHANGE, i)));
        next.extend((0..=u8::MAX).take(usize::from(cards) + 1).map(|card| (RECEIVE, mailbox_index(card))));
        let top_ups = (1..).step_by(2).filter(|&i| !book.is_used(RECEIVE, i)).take(2);
        next.extend(top_ups.map(|i| (RECEIVE, i)));
        let change = (0..).find(|i| !book.is_used(CHANGE, *i) && !pending.contains(i));
        next.extend(change.map(|i| (CHANGE, i)));
        // What the app would show now can be an address that is given again.
        next.extend(book.next_top_up().ok().map(|i| (RECEIVE, i)));
        next.extend(book.next_change().ok().map(|i| (CHANGE, i)));
        // What the book has as used is none of these any more. If the last result does not know
        // the payment, that is an older one than the book's, or the payment never came.
        let paid = before.paid();
        next.extend(book.used().filter(|place| !paid.contains_key(place)));

        // Addresses of the notebook, derived here without asking.
        let mut near = BTreeMap::new();
        let mut derived = [0, 0];
        while !next.is_empty() {
            let ask = std::mem::take(&mut next).into_iter();
            self.ask(ask.map(|(chain, index)| self.notebook.address(chain, index)).collect::<Result<_, _>>()?)?;
            self.fetch_listed()?;
            for chain in [RECEIVE, CHANGE] {
                let used = |a: &&Asked| a.place.chain == chain as u32 && history_in(&a.stats) != History::None;
                let last = self.addresses.values().filter(used).map(|a| a.place.index).max();
                let end = last.map_or(GAP, |last| last.saturating_add(GAP + 1));
                for index in derived[chain]..end {
                    near.insert(self.notebook.address(chain, index)?.spk, (chain, index));
                }
                derived[chain] = derived[chain].max(end);
            }
            // A payment that the address's last answer did not list makes that
            // answer old. This also keeps every coin on an asked address.
            for (id, (_, tx)) in &self.fetched {
                for output in tx.outputs() {
                    let spk = &output.script_pubkey;
                    let known = self.addresses.get(spk);
                    if self.asked.contains(spk) || known.is_some_and(|a| a.txids.contains(id)) {
                        continue;
                    }
                    let kept = known.map(|a| (a.place.chain as usize, a.place.index));
                    next.extend(kept.or_else(|| near.get(spk).copied()));
                }
            }
        }
        Ok(())
    }

    fn waits(&self, txids: &BTreeSet<Txid>) -> bool {
        let before = |id| self.before.and_then(|b| b.transactions.get(id));
        txids.iter().any(|id| before(id).is_some_and(|t| t.height.is_none()))
    }

    /// The numbers of these addresses at once, then the lists of those that need
    /// one. The answer is each one's chain, index and history.
    fn ask(&mut self, addresses: Vec<DerivedAddr>) -> Result<Vec<(usize, u32, History)>, Error> {
        if self.asked.len() + addresses.len() > MOST_ADDRESSES {
            return Err(Error::Json("the server reports history on too many addresses".into()));
        }
        let names: Vec<&str> = addresses.iter().map(|a| a.address.as_str()).collect();
        let stats = one_each(self.source.stats(&names)?, &names)?;
        let mut found = Vec::new();
        for (address, stats) in addresses.into_iter().zip(stats) {
            found.push((address.chain, address.index, self.take(address, stats)?));
        }
        Ok(found)
    }

    /// Take the numbers of one address, with its list if there is a new one.
    fn take(&mut self, address: DerivedAddr, mut stats: AddrStats) -> Result<History, Error> {
        let mut again = false;
        let txids = loop {
            // A waiting transaction is asked about again even if the numbers are
            // the same: not every backend's numbers move when it is confirmed.
            // So is a list that was cut.
            let unchanged =
                self.before.filter(|_| self.reuse).and_then(|b| b.addresses.get(&address.spk)).filter(|old| {
                    old.stats == stats && !self.waits(&old.txids) && lists_all(&old.stats, old.txids.len())
                });
            if let Some(old) = unchanged {
                break old.txids.clone();
            }
            if history_in(&stats) == History::None {
                break BTreeSet::new();
            }
            let list = self.list(&address.address, &stats)?;
            // Servers cut long lists of waiting transactions, which a stranger
            // can bring about: that alone is no error. A spend of ours that the
            // list leaves out is one.
            if stats.mempool_spent == 0 || stats.mempool_spent <= self.listed_spend(&list, &address.spk)? {
                let mut ids = BTreeSet::new();
                for (id, height) in list {
                    let known = self.listed.entry(id).or_insert(height);
                    *known = known.or(height);
                    ids.insert(id);
                }
                break ids;
            }
            // A transaction can be confirmed or replaced between the two answers.
            if again {
                return Err(Error::Json("the history of an address leaves out a spend".into()));
            }
            again = true;
            let name = [address.address.as_str()];
            stats = one_each(self.source.stats(&name)?, &name)?.remove(0);
        };
        let history = history_in(&stats);
        let place = Place { chain: address.chain as u32, index: address.index };
        self.asked.insert(address.spk.clone());
        self.addresses.insert(address.spk, Asked { place, stats, txids });
        Ok(history)
    }

    /// The transactions of an address, each with its block.
    fn list(&self, address: &str, stats: &AddrStats) -> Result<Vec<(Txid, Block)>, Error> {
        let list = self.source.history(address)?;
        // A cut history would hide spends and notes. Some backends only say 1
        // where there are more, none says too many.
        let in_blocks = list.iter().filter(|t| t.status.confirmed).count() as u64;
        if list.is_empty() || in_blocks < stats.chain_tx_count {
            return Err(Error::Json("the history of an address came cut short".into()));
        }
        let mut found = Vec::new();
        for tx in list {
            let height = match (tx.status.confirmed, tx.status.block_height) {
                (false, _) => None,
                (true, Some(height)) => Some((height, tx.status.block_time)),
                (true, None) => return Err(Error::Json("a confirmed transaction without its block".into())),
            };
            found.push((txid_from_hex(&tx.txid)?, height));
        }
        Ok(found)
    }

    /// How much of the address's coins the waiting transactions of a list spend.
    fn listed_spend(&mut self, list: &[(Txid, Block)], spk: &[u8]) -> Result<u64, Error> {
        self.hold(&list.iter().map(|(id, _)| *id).collect())?;
        let mut coins = BTreeMap::new();
        for (id, _) in list.iter().filter(|(_, height)| height.is_none()) {
            for input in self.fetched[id].1.inputs().to_vec() {
                let (made_by, _) = notes_core::note_format::parse::split_outpoint(&input.spends);
                // The list can have cut the transaction that made the coin.
                let key = input.witness.get(1).map(|key| hash160::Hash::hash(key).to_byte_array());
                if key.is_some_and(|key| spk.ends_with(&key)) {
                    self.hold(&BTreeSet::from([made_by]))?;
                }
                let coin = self.fetched.get(&made_by).and_then(|(_, tx)| tx.output_at(&input.spends));
                if let Some(coin) = coin.filter(|coin| coin.script_pubkey == spk) {
                    coins.insert(input.spends, coin.value);
                }
            }
        }
        Ok(coins.values().sum())
    }

    /// The bytes of every listed transaction that is not held yet.
    fn fetch_listed(&mut self) -> Result<(), Error> {
        self.hold(&self.addresses.values().flat_map(|a| &a.txids).copied().collect())
    }

    /// Have the bytes of these transactions. Those of one that was refused as a
    /// spend are asked for again.
    fn hold(&mut self, ids: &BTreeSet<Txid>) -> Result<(), Error> {
        let mut missing = Vec::new();
        for id in ids {
            if self.fetched.contains_key(id) {
                continue;
            }
            let earlier = self.earlier.iter().map(|(scan, _)| &scan.0);
            let good = |scan: &&NotebookScan| !scan.refused.iter().any(|(_, by)| by == id);
            let held = self.before.into_iter().chain(earlier).filter(good).find_map(|scan| scan.transactions.get(id));
            match held {
                Some(t) => drop(self.fetched.insert(*id, (t.raw.clone(), t.tx.clone()))),
                None => missing.push(*id),
            }
        }
        if !missing.is_empty() {
            self.fetched.extend(fetch(self.source, &missing)?);
        }
        Ok(())
    }

    /// The used addresses of this scan's answers, into the book, and those that a
    /// transaction listed now pays: it can have come after its address was asked.
    /// Older answers are left alone: they would undo [`AddressBook::mark_gone`].
    fn mark(&self, book: &mut AddressBook) -> Result<(), Error> {
        for spk in &self.asked {
            let a = &self.addresses[spk];
            let history = history_in(&a.stats);
            if history != History::None {
                book.mark_used(a.place.chain as usize, a.place.index, history == History::Confirmed)?;
            }
        }
        for (id, height) in &self.listed {
            for output in self.fetched.get(id).into_iter().flat_map(|(_, tx)| tx.outputs()) {
                if let Some(a) = self.addresses.get(&output.script_pubkey) {
                    book.mark_used(a.place.chain as usize, a.place.index, height.is_some())?;
                }
            }
        }
        Ok(())
    }

    fn finish(mut self) -> Result<NotebookScan, Error> {
        let mut transactions = BTreeMap::new();
        for id in self.addresses.values().flat_map(|a| &a.txids) {
            // Two addresses can list one transaction: it is taken once.
            let Some((raw, tx)) = self.fetched.remove(id) else {
                continue;
            };
            let block = match self.listed.get(id) {
                Some(block) => *block,
                None => self.before.and_then(|b| b.transactions.get(id)).and_then(|t| Some((t.height?, t.time))),
            };
            transactions.insert(*id, unread(raw, tx, block));
        }
        let mut scan = NotebookScan {
            number: self.notebook.number(),
            network: self.notebook.network(),
            account: self.notebook.account_tag()?,
            transactions,
            coins: Vec::new(),
            addresses: self.addresses,
            spends: BTreeMap::new(),
            refused: BTreeSet::new(),
            whole: self.whole,
        };
        read(&mut scan);
        Ok(scan)
    }
}

/// Whether a list has as many transactions as the numbers count.
fn lists_all(stats: &AddrStats, listed: usize) -> bool {
    listed as u64 >= stats.chain_tx_count.saturating_add(stats.mempool_tx_count)
}

/// Whose it is needs all transactions: [`read`] fills it in.
fn unread(raw: Vec<u8>, tx: ParsedTx, block: Block) -> ScannedTx {
    let class = classify(&tx);
    let (height, time) = (block.map(|(height, _)| height), block.and_then(|(_, time)| time));
    ScannedTx { raw, tx, height, time, whose: Whose::Other, class }
}

/// A list with an answer missing or too many says nothing about any of them.
fn one_each<T>(answers: Vec<T>, asked: &[&str]) -> Result<Vec<T>, Error> {
    if answers.len() != asked.len() {
        return Err(Error::Json("the server did not answer every question".into()));
    }
    Ok(answers)
}

fn fetch(source: &impl NotebookSource, ids: &[Txid]) -> Result<BTreeMap<Txid, (Vec<u8>, ParsedTx)>, Error> {
    let not_it = || Error::Json("the server's transaction is not the one that was asked for".into());
    let names: Vec<String> = ids.iter().map(txid_hex).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut found = BTreeMap::new();
    for (id, raw) in ids.iter().zip(one_each(source.raw_txs(&names)?, &names)?) {
        let raw = hex::decode(raw).map_err(|_| not_it())?;
        let tx = ParsedTx::parse(&raw).map_err(|_| not_it())?;
        if tx.txid() != *id {
            return Err(not_it());
        }
        found.insert(*id, (raw, tx));
    }
    Ok(found)
}

/// Coins, spends and whose each transaction is, from the transactions alone.
fn read(scan: &mut NotebookScan) {
    let mut outputs = BTreeMap::new();
    for t in scan.transactions.values() {
        for (index, output) in t.tx.outputs().iter().enumerate() {
            let asked = scan.addresses.get(&output.script_pubkey);
            if let (Some(asked), Some(outpoint)) = (asked, t.tx.outpoint(index)) {
                let coin = Coin { outpoint, sats: output.value, place: asked.place, confirmed: t.height.is_some() };
                outputs.insert(outpoint, coin);
            }
        }
    }

    // For each spent output: a waiting spender, or `None` once one is in a block.
    let mut spent: BTreeMap<Outpoint, Option<Txid>> = BTreeMap::new();
    for (id, t) in &scan.transactions {
        for input in t.tx.inputs() {
            if !outputs.contains_key(&input.spends) {
                continue;
            }
            let by = spent.entry(input.spends).or_insert(Some(*id));
            if t.height.is_some() {
                *by = None;
            }
            let (made_by, _) = notes_core::note_format::parse::split_outpoint(&input.spends);
            let Some(before) = scan.transactions.get(&made_by) else {
                continue;
            };
            match Signed::check_spend(id, &t.raw, &input.spends, &before.tx) {
                Ok(signed) => scan.spends.entry(input.spends).or_default().push((signed, t.height.is_some())),
                Err(_) => {
                    scan.refused.insert((input.spends, *id));
                }
            }
        }
    }

    let (addresses, transactions) = (&scan.addresses, &scan.transactions);
    let own: BTreeSet<Txid> = transactions
        .iter()
        .filter(|(id, t)| {
            let (made_by, _) = notes_core::note_format::parse::split_outpoint(&t.tx.inputs()[0].spends);
            let before = transactions.get(&made_by).filter(|_| outputs.contains_key(&t.tx.inputs()[0].spends));
            before.is_some_and(|b| Signed::check(id, &t.raw, 0, &b.tx).is_ok())
        })
        .map(|(id, _)| *id)
        .collect();
    let receives = |o: &notes_core::tx::TxOut| {
        addresses.get(&o.script_pubkey).is_some_and(|a| a.place.chain == RECEIVE as u32)
    };
    for (id, t) in &mut scan.transactions {
        let recipients = match (&t.class, shape(&t.tx)) {
            (Class::Step { .. }, Shape::WithChange { recipients, .. }) => recipients,
            (Class::End { .. }, Shape::End { payouts, .. }) => payouts,
            _ => t.tx.outputs(),
        };
        t.whose = if own.contains(id) {
            Whose::Own
        } else if recipients.iter().any(receives) {
            Whose::Received
        } else {
            Whose::Other
        };
    }

    scan.coins = outputs
        .into_values()
        .filter_map(|coin| match spent.get(&coin.outpoint) {
            Some(None) => None,
            by => Some(ScannedCoin { coin, spent_by: by.copied().flatten() }),
        })
        .collect();
}

/// The saved form: only what cannot be computed. A field that is missing is a
/// damaged file, also one that may be empty.
#[derive(Serialize, Deserialize)]
struct SavedScan {
    version: u32,
    network: String,
    notebook: u32,
    account: String,
    transactions: Vec<SavedTx>,
    /// All that were asked, but for `unused_mailboxes`.
    addresses: Vec<SavedAddress>,
    /// The cards whose mailbox was asked and never used, by number and in order. The
    /// file has neither the address nor the script of such a mailbox: the owner may not
    /// have published it (docs/NOTE-FORMAT.md 7.3).
    unused_mailboxes: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
struct SavedTx {
    raw: String,
    #[serde(deserialize_with = "Option::deserialize")]
    height: Option<u64>,
    #[serde(deserialize_with = "Option::deserialize")]
    time: Option<u64>,
}

#[derive(Serialize, Deserialize)]
struct SavedAddress {
    chain: u32,
    index: u32,
    script: String,
    /// The fields of [`AddrStats`] in their order: confirmed, then waiting.
    stats: [u64; 6],
    txids: Vec<String>,
}

impl NotebookScan {
    /// The result to save, as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        let transactions = self
            .transactions
            .values()
            .map(|t| SavedTx { raw: hex::encode(&t.raw), height: t.height, time: t.time })
            .collect();
        let mut addresses = Vec::new();
        let mut unused_mailboxes = Vec::new();
        for (spk, a) in &self.addresses {
            if let Some(card) = a.unused_mailbox() {
                unused_mailboxes.push(card);
                continue;
            }
            let s = &a.stats;
            addresses.push(SavedAddress {
                chain: a.place.chain,
                index: a.place.index,
                script: hex::encode(spk),
                stats: [
                    s.chain_tx_count,
                    s.chain_funded,
                    s.chain_spent,
                    s.mempool_tx_count,
                    s.mempool_funded,
                    s.mempool_spent,
                ],
                txids: a.txids.iter().map(txid_hex).collect(),
            });
        }
        unused_mailboxes.sort_unstable();
        let saved = SavedScan {
            version: SCAN_VERSION,
            network: self.network.as_str().into(),
            notebook: self.number,
            account: self.account.clone(),
            transactions,
            addresses,
            unused_mailboxes,
        };
        serde_json::to_string(&saved).map_err(|_| Error::Store("the notebook's history cannot be saved".into()))
    }

    /// Read a saved result of `notebook`. Whatever is not as written is an error,
    /// and nothing is taken from the file; a scan with [`Reach::Everything`] and
    /// no last result makes a new one.
    pub fn from_json(text: &str, notebook: &Notebook) -> Result<Self, Error> {
        let unreadable = || Error::Store("the notebook's saved history cannot be read".into());
        let value: serde_json::Value = serde_json::from_str(text).map_err(|_| unreadable())?;
        match value.get("version").and_then(|v| v.as_u64()) {
            Some(v) if v == u64::from(SCAN_VERSION) => {}
            Some(v) if v > u64::from(SCAN_VERSION) => {
                return Err(Error::Store("the notebook's history was saved by a newer version of the app".into()))
            }
            _ => return Err(unreadable()),
        }
        let saved: SavedScan = serde_json::from_value(value).map_err(|_| unreadable())?;
        let account = notebook.account_tag()?;
        let (network, number) = (notebook.network(), notebook.number());
        if (saved.network.as_str(), saved.notebook, &saved.account) != (network.as_str(), number, &account) {
            return Err(Error::Store("this saved history belongs to another notebook".into()));
        }

        let mut transactions = BTreeMap::new();
        for SavedTx { raw, height, time } in saved.transactions {
            let raw = hex::decode(raw).map_err(|_| unreadable())?;
            let tx = ParsedTx::parse(&raw).map_err(|_| unreadable())?;
            if transactions.insert(tx.txid(), unread(raw, tx, height.map(|height| (height, time)))).is_some() {
                return Err(unreadable());
            }
        }

        let mut addresses = BTreeMap::new();
        let mut listed = BTreeSet::new();
        for a in saved.addresses {
            let derived = notebook.address(a.chain as usize, a.index).map_err(|_| unreadable())?;
            if hex::encode(&derived.spk) != a.script {
                return Err(unreadable());
            }
            let mut txids = BTreeSet::new();
            for text in &a.txids {
                let id = txid_from_hex(text).map_err(|_| unreadable())?;
                if !transactions.contains_key(&id) {
                    return Err(unreadable());
                }
                listed.insert(id);
                txids.insert(id);
            }
            let [chain_tx_count, chain_funded, chain_spent, waiting @ ..] = a.stats;
            let [mempool_tx_count, mempool_funded, mempool_spent] = waiting;
            let stats = AddrStats {
                chain_tx_count,
                chain_funded,
                chain_spent,
                mempool_tx_count,
                mempool_funded,
                mempool_spent,
            };
            let place = Place { chain: a.chain, index: a.index };
            if addresses.insert(derived.spk, Asked { place, stats, txids }).is_some() {
                return Err(unreadable());
            }
        }
        for card in saved.unused_mailboxes {
            let mailbox = notebook.mailbox(card)?;
            let place = Place { chain: RECEIVE as u32, index: mailbox.index };
            if addresses.insert(mailbox.spk, Asked { place, stats: UNUSED, txids: BTreeSet::new() }).is_some() {
                return Err(unreadable());
            }
        }
        // A transaction that no address lists was not written by this code.
        if listed.len() != transactions.len() {
            return Err(unreadable());
        }

        let mut scan = NotebookScan {
            number: saved.notebook,
            network: notebook.network(),
            account,
            transactions,
            coins: Vec::new(),
            addresses,
            spends: BTreeMap::new(),
            refused: BTreeSet::new(),
            whole: false,
        };
        read(&mut scan);
        Ok(scan)
    }
}

#[cfg(test)]
#[path = "notebook_scan_tests.rs"]
mod tests;
