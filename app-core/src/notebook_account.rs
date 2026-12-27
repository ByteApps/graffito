//! A notebook as its own BIP-84 account of the phrase: `m/84'/coin'/n'`
//! (docs/NOTE-FORMAT.md 3.1 and 3.3). Addresses, and which index comes next.
//! No network, no transactions, no files. The Taproot notebooks of
//! [`crate::notebooks`] are another model and stay as they are.
//!
//! - Mailbox of card `g`: `…/0/(2g)`. Its place is fixed, used or not.
//! - Top-ups: `…/0/i` with odd `i`. Note chain: `…/1/i`.
//! - "The next unused" is always the LOWEST free index, never one past the
//!   highest used: a mailbox can lie far beyond the gap, and an address after it
//!   would not be found again from the phrase.
//!
//! The derivation is the one of [`crate::spending`]. A private key is derived for
//! one call and wiped on drop; nothing here keeps one. The saved state holds
//! indexes only: the mailboxes of cards that are not published are sensitive
//! (7.3), so neither they nor the account's public key are written.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::bip32::{ChildNumber, Fingerprint, Xpub};
use notes_core::Network;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::derive::{btc_network, coin_type};
use crate::funding::{DerivedAddr, FundingSource};
use crate::identity::KeyMaterial;
use crate::spending::{derive_spending_key, funding_source, SpendingKey};
use crate::Error;

/// The receive chain: mailboxes and top-ups.
pub const RECEIVE: usize = 0;
/// The change chain: the note chain.
pub const CHANGE: usize = 1;
/// How many addresses past the last used one a scan looks.
pub const GAP: u32 = 20;
/// The version of the saved state that this code reads and writes.
pub const BOOK_VERSION: u32 = 1;

/// Non-hardened indexes, and account numbers, end here.
const MAX_INDEX: u32 = (1 << 31) - 1;

fn err(text: &str) -> Error {
    Error::Store(text.into())
}

fn check_place(chain: usize, index: u32) -> Result<(), Error> {
    if chain > CHANGE || index > MAX_INDEX {
        return Err(err("no such address in a notebook"));
    }
    Ok(())
}

/// The receive index of card `g`'s mailbox.
pub fn mailbox_index(card: u8) -> u32 {
    2 * u32::from(card)
}

/// The addresses of one notebook. Holds no private key.
#[derive(Clone)]
pub struct Notebook {
    network: Network,
    number: u32,
    source: FundingSource,
}

impl Notebook {
    /// Notebook `number` of a phrase or a master xprv. Any other key has no
    /// notebooks of this kind.
    pub fn from_key(material: &KeyMaterial, network: Network, number: u32) -> Result<Self, Error> {
        if number > MAX_INDEX {
            return Err(err("no such notebook"));
        }
        Ok(Notebook { network, number, source: funding_source(material, network, number)? })
    }

    /// Read-only, from the public key of the account `m/84'/coin'/n'`; the number
    /// is read from the key. The key does not say its purpose or coin: that it is
    /// a BIP-84 account is for the caller to know. `master` is the master key's
    /// fingerprint, which an external signer needs to recognize its inputs.
    pub fn from_account_xpub(xpub: &Xpub, master: Option<Fingerprint>, network: Network) -> Result<Self, Error> {
        if xpub.network != btc_network(network).into() {
            return Err(Error::XpubNetwork);
        }
        let number = match xpub.child_number {
            ChildNumber::Hardened { index } if xpub.depth == 3 => index,
            _ => return Err(err("not the public key of an account")),
        };
        let origin = master.map(|fp| format!("[{fp}/84'/{}'/{number}']", coin_type(network))).unwrap_or_default();
        let source = FundingSource::parse(&format!("wpkh({origin}{xpub}/<0;1>/*)"), network)?;
        Ok(Notebook { network, number, source })
    }

    pub fn network(&self) -> Network {
        self.network
    }

    /// The notebook's number, `n` in the path.
    pub fn number(&self) -> u32 {
        self.number
    }

    /// `m/84'/coin'/n'`.
    pub fn path(&self) -> String {
        format!("m/84'/{}'/{}'", coin_type(self.network), self.number)
    }

    /// The account as a `wpkh` source, for the coin scan and the PSBT code.
    pub fn source(&self) -> &FundingSource {
        &self.source
    }

    pub fn address(&self, chain: usize, index: u32) -> Result<DerivedAddr, Error> {
        check_place(chain, index)?;
        self.source.derive(chain, index)
    }

    pub fn mailbox(&self, card: u8) -> Result<DerivedAddr, Error> {
        self.address(RECEIVE, mailbox_index(card))
    }

    /// The private key of one address, derived now and wiped on drop. Refused if
    /// `material` is not the key of this notebook.
    pub fn private_key(&self, material: &KeyMaterial, chain: usize, index: u32) -> Result<SpendingKey, Error> {
        let ours = self.address(chain, index)?;
        let key = derive_spending_key(material, self.network, self.number, chain as u32, index)?;
        if key.script_pubkey != ours.spk {
            return Err(err("this key does not belong to the notebook"));
        }
        Ok(key)
    }

    /// Tells accounts apart in a saved state without giving an address or a key.
    fn fingerprint(&self) -> Result<String, Error> {
        Ok(hex::encode(&Sha256::digest(&self.address(CHANGE, 0)?.spk)[..8]))
    }
}

/// The highest used index that a scan with [`GAP`] finds, -1 for none. `used` is
/// ascending. What lies beyond a gap is not found, so this is not the maximum.
fn last_found(used: impl Iterator<Item = u32>) -> i64 {
    let mut last = -1;
    for i in used.map(i64::from) {
        if i > last + i64::from(GAP) {
            break;
        }
        last = i;
    }
    last
}

/// What has to happen before a card is made (3.1, "Within the gap").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardGap {
    /// Nothing: a scan reaches the new mailbox.
    Ready,
    /// The notebook first pays this receive index once, at least 294 sats.
    PayFirst(u32),
    /// That payment is made but not confirmed. The card is not handed over yet,
    /// and nothing is paid a second time.
    WaitFor(u32),
}

/// Which addresses of one notebook are taken.
///
/// An index of the note chain is free, pending (its transaction is built, not
/// broadcast) or used. Only a pending one can become free again. An address of
/// either chain that is used stays used.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressBook {
    network: Network,
    notebook: u32,
    account: String,
    /// Per chain: index, and whether a confirmed transaction pays it.
    used: [BTreeMap<u32, bool>; 2],
    pending: BTreeSet<u32>,
}

impl AddressBook {
    /// The book of a notebook WITHOUT any history. For one that may have some (a
    /// restored phrase, or an account another wallet used) a [`RestoreScan`] has
    /// to fill it before it gives an address. Never the answer to a saved state
    /// that cannot be read.
    pub fn new(notebook: &Notebook) -> Result<Self, Error> {
        Ok(AddressBook {
            network: notebook.network,
            notebook: notebook.number,
            account: notebook.fingerprint()?,
            used: Default::default(),
            pending: BTreeSet::new(),
        })
    }

    /// An address was paid, or its transaction was handed to the network (then
    /// `confirmed` is false). It is never given again. A pending index is settled
    /// by this. `confirmed` is not taken back by a later call.
    pub fn mark_used(&mut self, chain: usize, index: u32, confirmed: bool) -> Result<(), Error> {
        check_place(chain, index)?;
        *self.used[chain].entry(index).or_default() |= confirmed;
        if chain == CHANGE {
            self.pending.remove(&index);
        }
        Ok(())
    }

    pub fn is_used(&self, chain: usize, index: u32) -> bool {
        self.used.get(chain).is_some_and(|used| used.contains_key(&index))
    }

    fn last_confirmed(&self, chain: usize) -> i64 {
        last_found(self.used[chain].iter().filter(|(_, confirmed)| **confirmed).map(|(i, _)| *i))
    }

    /// Coins on an address that a scan of the phrase does not reach would be lost
    /// in a restore, so such an index is refused. Only confirmed payments count:
    /// others may never reach the chain.
    fn within_reach(&self, chain: usize, index: u32) -> Result<u32, Error> {
        if index > MAX_INDEX || i64::from(index) > self.last_confirmed(chain) + i64::from(GAP) {
            return Err(err("too many addresses without a confirmed payment; wait for a confirmation"));
        }
        Ok(index)
    }

    /// The receive index to show for a top-up: the lowest odd one that is not used.
    /// It stays the same until it is paid.
    pub fn next_top_up(&self) -> Result<u32, Error> {
        let free = (1..=MAX_INDEX).step_by(2).find(|i| !self.is_used(RECEIVE, *i));
        self.within_reach(RECEIVE, free.unwrap_or(u32::MAX))
    }

    /// The index the next transaction leaves its change at. Building one takes it
    /// with [`Self::reserve_change`].
    pub fn next_change(&self) -> Result<u32, Error> {
        let free = (0..=MAX_INDEX).find(|i| !self.is_used(CHANGE, *i) && !self.pending.contains(i));
        self.within_reach(CHANGE, free.unwrap_or(u32::MAX))
    }

    /// Take the next change index for a transaction that is being built. Save the
    /// book before the transaction leaves the app. Then [`Self::mark_used`] when it
    /// is broadcast, or [`Self::release_change`] when it is dropped.
    pub fn reserve_change(&mut self) -> Result<u32, Error> {
        let index = self.next_change()?;
        self.pending.insert(index);
        Ok(index)
    }

    /// Free the index of a transaction that was dropped, once, and only if nobody
    /// can broadcast it any more. Refused for an index that is not pending.
    pub fn release_change(&mut self, index: u32) -> Result<(), Error> {
        if !self.pending.remove(&index) {
            return Err(err("this address is not reserved"));
        }
        Ok(())
    }

    /// The change indexes of transactions that are built and not broadcast.
    pub fn pending_change(&self) -> impl Iterator<Item = u32> + '_ {
        self.pending.iter().copied()
    }

    /// Whether the mailbox of the card before has to be paid before card `card` is
    /// made. Cards are made one after the other; for a number so far ahead that the
    /// payment would not be found either, this is an error.
    pub fn gap_before_card(&self, card: u8) -> Result<CardGap, Error> {
        let reach = self.last_confirmed(RECEIVE) + i64::from(GAP);
        let mailbox = mailbox_index(card);
        if i64::from(mailbox) <= reach {
            return Ok(CardGap::Ready);
        }
        let before = mailbox - 2; // card 0 is always within reach
        if i64::from(before) > reach {
            return Err(err("the mailbox of the card before is out of reach too"));
        }
        Ok(if self.is_used(RECEIVE, before) { CardGap::WaitFor(before) } else { CardGap::PayFirst(before) })
    }

    /// The state to save, as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        let used = |chain: usize| {
            self.used[chain].iter().map(|(&index, &confirmed)| SavedUse { index, confirmed }).collect()
        };
        let saved = SavedBook {
            version: BOOK_VERSION,
            network: self.network.as_str().into(),
            notebook: self.notebook,
            account: self.account.clone(),
            receive_used: used(RECEIVE),
            change_used: used(CHANGE),
            change_pending: self.pending.iter().copied().collect(),
        };
        serde_json::to_string_pretty(&saved).map_err(|_| err("the notebook's addresses cannot be saved"))
    }

    /// Read a saved state of `notebook`. A field this version does not know is
    /// ignored; whatever else is not as written is an ERROR. The caller keeps the
    /// file then and never goes on with [`Self::new`]: an empty book gives used
    /// addresses again. A field that older apps must not drop needs a new version.
    pub fn from_json(text: &str, notebook: &Notebook) -> Result<Self, Error> {
        let unreadable = || err("the notebook's saved addresses cannot be read");
        let value: serde_json::Value = serde_json::from_str(text).map_err(|_| unreadable())?;
        match value.get("version").and_then(|v| v.as_u64()) {
            Some(v) if v == u64::from(BOOK_VERSION) => {}
            Some(v) if v > u64::from(BOOK_VERSION) => {
                return Err(err("the notebook's addresses were saved by a newer version of the app"))
            }
            _ => return Err(unreadable()),
        }
        let saved: SavedBook = serde_json::from_value(value).map_err(|_| unreadable())?;
        let mut book = AddressBook::new(notebook)?;
        if saved.network != book.network.as_str() || saved.notebook != book.notebook || saved.account != book.account {
            return Err(err("these saved addresses belong to another notebook"));
        }
        for (chain, list) in [(RECEIVE, saved.receive_used), (CHANGE, saved.change_used)] {
            for SavedUse { index, confirmed } in list {
                if index > MAX_INDEX || book.used[chain].insert(index, confirmed).is_some() {
                    return Err(unreadable());
                }
            }
        }
        for index in saved.change_pending {
            if index > MAX_INDEX || book.is_used(CHANGE, index) || !book.pending.insert(index) {
                return Err(unreadable());
            }
        }
        Ok(book)
    }
}

/// The saved form. No `serde(default)`: a field that is missing is a damaged file.
#[derive(Serialize, Deserialize)]
struct SavedBook {
    version: u32,
    network: String,
    notebook: u32,
    account: String,
    receive_used: Vec<SavedUse>,
    change_used: Vec<SavedUse>,
    change_pending: Vec<u32>,
}

#[derive(Serialize, Deserialize)]
struct SavedUse {
    index: u32,
    confirmed: bool,
}

/// What the chain says about one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum History {
    None,
    Unconfirmed,
    Confirmed,
}

/// The questions a restore asks for one notebook (3.3, step 1), without asking
/// them: both chains with [`GAP`], and in a notebook with history every mailbox.
///
/// Ask for everything in [`Self::to_ask`], give each answer to [`Self::answer`],
/// repeat until nothing is left. No answer from the server is not
/// [`History::None`]: leave it out, and the address is asked for again.
#[derive(Clone)]
pub struct RestoreScan {
    notebook: Notebook,
    answers: [BTreeMap<u32, History>; 2],
}

impl RestoreScan {
    pub fn new(notebook: &Notebook) -> Self {
        RestoreScan { notebook: notebook.clone(), answers: Default::default() }
    }

    fn found(&self, chain: usize) -> impl Iterator<Item = u32> + '_ {
        self.answers[chain].iter().filter(|(_, h)| **h != History::None).map(|(i, _)| *i)
    }

    fn missing(&self) -> [BTreeSet<u32>; 2] {
        let mut ask = [RECEIVE, CHANGE].map(|chain| {
            let end = last_found(self.found(chain)) + i64::from(GAP);
            (0..=MAX_INDEX).take_while(|i| i64::from(*i) <= end).collect::<BTreeSet<u32>>()
        });
        if self.any_found() {
            ask[RECEIVE].extend((0..=u8::MAX).map(mailbox_index));
        }
        for (list, answers) in ask.iter_mut().zip(&self.answers) {
            list.retain(|i| !answers.contains_key(i));
        }
        ask
    }

    fn any_found(&self) -> bool {
        [RECEIVE, CHANGE].into_iter().any(|chain| self.found(chain).next().is_some())
    }

    /// The addresses to ask for now, receive chain first. Empty: the scan is done.
    pub fn to_ask(&self) -> Result<Vec<DerivedAddr>, Error> {
        let mut out = Vec::new();
        for (chain, list) in self.missing().into_iter().enumerate() {
            for index in list {
                out.push(self.notebook.address(chain, index)?);
            }
        }
        Ok(out)
    }

    pub fn answer(&mut self, chain: usize, index: u32, history: History) -> Result<(), Error> {
        check_place(chain, index)?;
        let known = self.answers[chain].entry(index).or_insert(history);
        *known = history.max(*known);
        Ok(())
    }

    /// Whether the notebook has any history; `None` while that is not known yet.
    pub fn has_history(&self) -> Option<bool> {
        if self.any_found() {
            return Some(true);
        }
        self.missing().iter().all(BTreeSet::is_empty).then_some(false)
    }

    /// Put what was found into the notebook's book. What the book knows already,
    /// pending indexes too, stays. Refused while an answer is missing.
    pub fn update(&self, book: &mut AddressBook) -> Result<(), Error> {
        if (book.network, book.notebook) != (self.notebook.network, self.notebook.number)
            || book.account != self.notebook.fingerprint()?
        {
            return Err(err("these addresses belong to another notebook"));
        }
        if !self.missing().iter().all(BTreeSet::is_empty) {
            return Err(err("the search for used addresses is not finished"));
        }
        for (chain, answers) in self.answers.iter().enumerate() {
            for (&index, &history) in answers.iter().filter(|(_, h)| **h != History::None) {
                book.mark_used(chain, index, history == History::Confirmed)?;
            }
        }
        Ok(())
    }
}

/// The notebook a restore looks at next, given whether each of 0, 1, 2, … has
/// history. `None` after two in a row without any.
pub fn next_notebook_to_restore(history: &[bool]) -> Option<u32> {
    if history.ends_with(&[false, false]) {
        return None;
    }
    u32::try_from(history.len()).ok().filter(|n| *n <= MAX_INDEX)
}

#[cfg(test)]
#[path = "notebook_account_tests.rs"]
mod tests;
