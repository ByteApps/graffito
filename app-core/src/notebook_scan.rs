//! Everything on the chain that belongs to one notebook, and which notebooks of
//! a phrase exist (docs/NOTE-FORMAT.md 3.3, 4.4). Only public data: no private
//! key, no phrase, no opened note. Nothing is kept unless the whole scan
//! succeeded, so a server that fails halfway never makes a notebook look empty.
//!
//! [`RestoreScan`] says which addresses to ask. Coins, spends and whose a
//! transaction is all come from the transactions of those addresses, so an
//! address that was not asked counts as a stranger's.

use std::collections::{BTreeMap, BTreeSet};

use notes_core::note_format::coins::{Coin, Place, Spend};
use notes_core::note_format::parse::{Outpoint, ParsedTx, Txid};
use notes_core::note_format::shape::{classify, shape, Class, Shape};
use notes_core::note_format::signed::Signed;

use crate::chain::{AddrStats, ChainClient, EsploraTx, Transport};
use crate::notebook_account::{next_notebook_to_restore, AddressBook, History, Notebook, RestoreScan, RECEIVE};
use crate::Error;

/// A server that reports history on every address would keep a scan going for
/// ever. No notebook needs this many.
const MOST_ADDRESSES: usize = 10_000;

/// What a scan asks a chain source. [`ChainClient`] answers all of it for every
/// backend, except the position in a block.
pub trait NotebookSource {
    fn stats(&self, address: &str) -> Result<AddrStats, Error>;
    fn history(&self, address: &str) -> Result<Vec<EsploraTx>, Error>;
    fn raw_tx(&self, txid: &str) -> Result<String, Error>;
    /// Where in its block a confirmed transaction stands; `None` if the source
    /// does not say.
    fn position(&self, _txid: &str) -> Result<Option<u32>, Error> {
        Ok(None)
    }
}

impl<T: Transport> NotebookSource for ChainClient<T> {
    fn stats(&self, address: &str) -> Result<AddrStats, Error> {
        self.address_stats(address)
    }
    fn history(&self, address: &str) -> Result<Vec<EsploraTx>, Error> {
        self.full_history(address)
    }
    fn raw_tx(&self, txid: &str) -> Result<String, Error> {
        self.fetch_tx_hex(txid)
    }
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
    pub position: Option<u32>,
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

/// An address that was asked, used or not. A refresh compares with it.
#[derive(Debug, Clone)]
struct Asked {
    place: Place,
    stats: AddrStats,
    txids: BTreeSet<Txid>,
}

/// What one scan of one notebook found.
#[derive(Debug, Clone)]
pub struct NotebookScan {
    pub number: u32,
    pub transactions: BTreeMap<Txid, ScannedTx>,
    pub coins: Vec<ScannedCoin>,
    /// By script.
    addresses: BTreeMap<Vec<u8>, Asked>,
    /// The signed spends of the notebook's outputs, and whether each is in a block.
    spends: BTreeMap<Outpoint, Vec<(Signed, bool)>>,
}

impl NotebookScan {
    pub fn has_history(&self) -> bool {
        !self.transactions.is_empty()
    }

    /// For [`notes_core::note_format::coins::Facts::transaction`].
    pub fn transaction(&self, txid: &Txid) -> Option<&ParsedTx> {
        self.transactions.get(txid).map(|t| &t.tx)
    }

    /// For [`notes_core::note_format::coins::Facts::is_own`].
    pub fn is_own(&self, script: &[u8]) -> bool {
        self.addresses.contains_key(script)
    }

    /// The spends of an output of the notebook, as
    /// [`notes_core::note_format::coins::newest_coin`] asks for them. One that
    /// does not pass 9.2 is left out. `None` for an output of another: the scan
    /// does not know its spends.
    pub fn spends(&self, coin: &Outpoint) -> Option<Vec<Spend<'_>>> {
        let (txid, _) = notes_core::note_format::parse::split_outpoint(coin);
        let output = self.transaction(&txid)?.output_at(coin)?;
        if !self.is_own(&output.script_pubkey) {
            return None;
        }
        let found = self.spends.get(coin).into_iter().flatten();
        Some(found.map(|(tx, confirmed)| Spend { tx, confirmed: *confirmed }).collect())
    }
}

/// Scan one notebook and put what was found into its book. `before` is the last
/// result for this notebook: then only addresses that can have changed are asked
/// in full. On an error the book is unchanged.
///
/// An address that the book has as used and that no payment pays any more stays
/// used: [`AddressBook::mark_gone`] is for the caller, who knows what it sent.
pub fn scan_notebook(
    source: &impl NotebookSource,
    notebook: &Notebook,
    book: &mut AddressBook,
    before: Option<&NotebookScan>,
) -> Result<NotebookScan, Error> {
    let (restore, scan) = search(source, notebook, before, &[])?;
    restore.update(book)?;
    Ok(scan)
}

/// The notebooks a phrase has, from number 0 until two in a row without history
/// (those two included). `notebook` gives the notebook of a number. The books are
/// new ones, filled.
pub fn find_notebooks(
    source: &impl NotebookSource,
    mut notebook: impl FnMut(u32) -> Result<Notebook, Error>,
) -> Result<Vec<(NotebookScan, AddressBook)>, Error> {
    let mut found: Vec<(NotebookScan, AddressBook)> = Vec::new();
    let mut history = Vec::new();
    while let Some(number) = next_notebook_to_restore(&history) {
        let notebook = notebook(number)?;
        let (restore, scan) = search(source, &notebook, None, &found)?;
        let mut book = AddressBook::new(&notebook)?;
        restore.update(&mut book)?;
        history.push(scan.has_history());
        found.push((scan, book));
    }
    Ok(found)
}

/// The id in the order of the bytes, from the hex that servers write.
fn txid_from_hex(text: &str) -> Result<Txid, Error> {
    let mut id = [0; 32];
    hex::decode_to_slice(text, &mut id).map_err(|_| Error::Json("a transaction id that is none".into()))?;
    id.reverse();
    Ok(id)
}

fn txid_hex(id: &Txid) -> String {
    let mut id = *id;
    id.reverse();
    hex::encode(id)
}

/// `earlier` are the notebooks scanned just before, whose transactions are not
/// fetched again.
fn search(
    source: &impl NotebookSource,
    notebook: &Notebook,
    before: Option<&NotebookScan>,
    earlier: &[(NotebookScan, AddressBook)],
) -> Result<(RestoreScan, NotebookScan), Error> {
    let mut restore = RestoreScan::new(notebook);
    let mut addresses = BTreeMap::new();
    // What the histories of this scan say of each transaction's block.
    let mut listed: BTreeMap<Txid, Option<u64>> = BTreeMap::new();
    let waited = |id: &Txid| before.and_then(|b| b.transactions.get(id)).is_some_and(|t| t.height.is_none());
    loop {
        let ask = restore.to_ask()?;
        if ask.is_empty() {
            break;
        }
        if addresses.len() + ask.len() > MOST_ADDRESSES {
            return Err(Error::Json("the server reports history on too many addresses".into()));
        }
        for address in ask {
            let stats = source.stats(&address.address)?;
            let history = if stats.chain_tx_count > 0 {
                History::Confirmed
            } else if stats.mempool_tx_count > 0 {
                History::Unconfirmed
            } else {
                History::None
            };
            restore.answer(address.chain, address.index, history)?;
            // A waiting transaction is asked about again even if the numbers are
            // the same: not every backend's numbers move when it is confirmed.
            let unchanged = before
                .and_then(|b| b.addresses.get(&address.spk))
                .filter(|old| old.stats == stats && !old.txids.iter().any(waited));
            let txids = match unchanged {
                Some(old) => old.txids.clone(),
                None if history == History::None => BTreeSet::new(),
                None => {
                    let list = source.history(&address.address)?;
                    // A cut history would hide spends and notes. Some backends
                    // only say 1 where there are more, none says too many.
                    let in_blocks = list.iter().filter(|t| t.status.confirmed).count() as u64;
                    if list.is_empty() || in_blocks < stats.chain_tx_count {
                        return Err(Error::Json("the history of an address came cut short".into()));
                    }
                    let mut ids = BTreeSet::new();
                    for tx in list {
                        let height = match (tx.status.confirmed, tx.status.block_height) {
                            (false, _) => None,
                            (true, Some(height)) => Some(height),
                            (true, None) => return Err(Error::Json("a confirmed transaction without its block".into())),
                        };
                        let id = txid_from_hex(&tx.txid)?;
                        let known = listed.entry(id).or_insert(height);
                        *known = known.or(height);
                        ids.insert(id);
                    }
                    ids
                }
            };
            let place = Place { chain: address.chain as u32, index: address.index };
            addresses.insert(address.spk, Asked { place, stats, txids });
        }
    }

    let mut transactions = BTreeMap::new();
    for id in addresses.values().flat_map(|a| &a.txids) {
        if transactions.contains_key(id) {
            continue;
        }
        let old = before.and_then(|b| b.transactions.get(id));
        let held = old.or_else(|| earlier.iter().find_map(|(scan, _)| scan.transactions.get(id)));
        let (raw, tx) = match held {
            Some(t) => (t.raw.clone(), t.tx.clone()),
            None => fetch(source, id)?,
        };
        let height = match listed.get(id) {
            Some(height) => *height,
            None => old.and_then(|t| t.height),
        };
        let position = match old.filter(|t| t.height == height).and_then(|t| t.position) {
            Some(position) => Some(position),
            None if height.is_some() => source.position(&txid_hex(id))?,
            None => None,
        };
        let class = classify(&tx);
        // Whose it is needs all transactions: filled in below.
        transactions.insert(*id, ScannedTx { raw, tx, height, position, whose: Whose::Other, class });
    }

    let mut scan = NotebookScan {
        number: notebook.number(),
        transactions,
        coins: Vec::new(),
        addresses,
        spends: BTreeMap::new(),
    };
    read(&mut scan);
    Ok((restore, scan))
}

fn fetch(source: &impl NotebookSource, id: &Txid) -> Result<(Vec<u8>, ParsedTx), Error> {
    let not_it = || Error::Json("the server's transaction is not the one that was asked for".into());
    let raw = hex::decode(source.raw_tx(&txid_hex(id))?).map_err(|_| not_it())?;
    let tx = ParsedTx::parse(&raw).map_err(|_| not_it())?;
    if tx.txid() != *id {
        return Err(not_it());
    }
    Ok((raw, tx))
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
            if let Ok(signed) = Signed::check_spend(id, &t.raw, &input.spends, &before.tx) {
                scan.spends.entry(input.spends).or_default().push((signed, t.height.is_some()));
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

#[cfg(test)]
#[path = "notebook_scan_tests.rs"]
mod tests;
