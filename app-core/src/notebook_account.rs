//! A notebook as its own BIP-84 account of the phrase: `m/84'/coin'/n'`
//! (docs/NOTE-FORMAT.md 3.1 and 3.3). Addresses, and which index comes next.
//! No network, no transactions, no files. The Taproot notebooks of
//! [`crate::notebooks`] are another model and stay as they are.
//!
//! - Mailbox of card `g`: `…/0/(2g)`. Its place is fixed, used or not.
//! - Top-ups: `…/0/i` with odd `i`. Note chain: `…/1/i`.
//! - "The next unused" is always the LOWEST free index, never one past the
//!   highest used: a mailbox can lie far beyond the gap, and an address after it
//!   would not be found again from the phrase. With none free within reach, the
//!   lowest index whose payment is gone is given again.
//!
//! The derivation is the one of [`crate::spending`]. A private key is derived for
//! one call and wiped on drop; nothing here keeps one. The saved state holds
//! indexes, the ids of reservations and a tag of the account that is not made from
//! addresses: the mailboxes of cards that are not published are sensitive (7.3), so
//! neither they nor the account's public key are written.

use std::collections::{BTreeMap, BTreeSet};

use bitcoin::bip32::{ChildNumber, Fingerprint, Xpub};
use miniscript::descriptor::{DescriptorPublicKey, DescriptorXKey};
use miniscript::Descriptor;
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

/// What the account's tag in the saved state is hashed with. Part of that form.
const TAG_DOMAIN: &[u8] = b"graffito/notebook-book/v1";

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
pub const fn mailbox_index(card: u8) -> u32 {
    2 * card as u32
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

    /// Whether this is the mailbox of any card, made or not: only a card gives it. This derives all of
    /// them, so it is not for a thread that must not wait.
    pub fn is_mailbox(&self, script: &[u8]) -> bool {
        (0..=u8::MAX).any(|card| self.mailbox(card).is_ok_and(|mailbox| mailbox.spk == script))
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

    /// The account's extended public key, from the descriptor: the one place both
    /// forms of a notebook have it.
    fn account_key(&self) -> Result<DescriptorXKey<Xpub>, Error> {
        if let Descriptor::Wpkh(wpkh) = self.source.definite(RECEIVE, 0)? {
            if let DescriptorPublicKey::XPub(key) = wpkh.into_inner().into_descriptor_public_key() {
                return Ok(key);
            }
        }
        Err(err("a notebook without an account key"))
    }

    /// Both chains of the account as one descriptor, `wpkh([origin]xpub/<0;1>/*)`, for
    /// a node that watches them. Public, but whoever has it sees every address.
    pub(crate) fn descriptor(&self) -> Result<String, Error> {
        let key = self.account_key()?;
        let origin = key.origin.map(|(master, path)| format!("[{master}/{path}]")).unwrap_or_default();
        Ok(format!("wpkh({origin}{}/<0;1>/*)", key.xkey))
    }

    /// Tells accounts apart in a saved state: a hash of the account's public key
    /// and chain code. The chain shows neither, so a tag cannot be matched with
    /// addresses seen there. Who has the extended public key can compute it. The
    /// phrase and the read-only form give the same tag; the network is not in it.
    pub(crate) fn account_tag(&self) -> Result<String, Error> {
        let key = self.account_key()?.xkey;
        let hash = Sha256::new()
            .chain_update(TAG_DOMAIN)
            .chain_update(key.public_key.serialize())
            .chain_update(key.chain_code.as_bytes())
            .finalize();
        Ok(hex::encode(&hash[..8]))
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
    /// A payment to this receive index is in the book and not confirmed; it, or it
    /// and others after it, bring the new mailbox into reach. The card is not handed
    /// over yet, and nothing is paid on top as long as that payment can confirm. Ask
    /// again once it is confirmed, or once it is gone and [`AddressBook::mark_gone`]
    /// was called: then the answer is no longer to wait for it.
    WaitFor(u32),
}

/// A change index taken for one transaction. The id belongs to this book and is
/// never used twice in it, so it tells two transactions apart that had the same
/// index one after the other. Keep it with the transaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reservation {
    pub id: u64,
    pub index: u32,
}

/// Why an index is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Use {
    /// A payment is on its way, or was handed to the network.
    Unconfirmed,
    /// A confirmed transaction pays it. Final.
    Confirmed,
    /// Its payment is gone: replaced, or dropped by the network.
    Gone,
}

/// What became of the transaction of a reservation, for
/// [`AddressBook::settle_pending`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settle {
    /// Not known (the server gave no answer), or the transaction is still kept, with
    /// an external signer say, and may be broadcast. The index stays pending.
    Keep,
    /// The transaction was handed to the network, or the chain source knows it,
    /// confirmed or not. A payment to the address alone does not say this.
    Used { confirmed: bool },
    /// The caller states that nobody can broadcast the transaction any more, nor any
    /// replacement of it that shares its reservation. That the chain has nothing on the
    /// address does not say this.
    Dropped,
}

/// Which addresses of one notebook are taken.
///
/// An index of the note chain is free, pending (its transaction is built, not
/// handed to the network) or used. Only a pending one can become free again. An
/// address of either chain that is used stays used, also when its payment is gone.
///
/// **Given again:** when no index within reach is free, the lowest one whose payment
/// is gone is next, or payments that never confirm would lock the notebook. Never
/// one that is confirmed, waited for or pending. [`Self::is_used`] is true for such
/// an index when it is given: the app then warns that the address was given before.
///
/// **A reservation is settled** only by its id: [`Self::mark_sent`],
/// [`Self::settle_pending`], [`Self::release_change`]. A payment to the address,
/// confirmed or not, does not settle it: it can be an older one, or one of another
/// device with the same phrase, while the own transaction can still be sent.
///
/// **Before a transaction is handed to the network**, every address of the notebook
/// that it pays is marked used, not confirmed (its change with [`Self::mark_sent`]),
/// and the book is saved. An app that
/// stops in between then never gives such an address again.
///
/// **At every start** each pending index has to be settled with
/// [`Self::settle_pending`]: used if this transaction was handed to the network or
/// the chain source knows this transaction (a payment to the address alone does not
/// count), released if [`Settle::Dropped`] holds. An app that stops
/// while it builds a transaction leaves its index pending, and [`GAP`] such
/// leftovers lock the notebook: no change address is within reach any more.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddressBook {
    network: Network,
    notebook: u32,
    account: String,
    /// Per chain: index, and why it is used.
    used: [BTreeMap<u32, Use>; 2],
    /// Index, and the id of its reservation.
    pending: BTreeMap<u32, u64>,
    /// The id of the next reservation. Only goes up.
    next_id: u64,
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
            account: notebook.account_tag()?,
            used: Default::default(),
            pending: BTreeMap::new(),
            next_id: 0,
        })
    }

    /// An address was paid, or its transaction is about to be handed to the network:
    /// then `confirmed` is false, and the book is saved BEFORE the transaction goes
    /// out. The address is not given again unless the payment is gone. This settles no
    /// reservation; for the change of an own transaction there is [`Self::mark_sent`].
    /// A later call never takes `confirmed` back, and it lifts [`Self::mark_gone`].
    pub fn mark_used(&mut self, chain: usize, index: u32, confirmed: bool) -> Result<(), Error> {
        check_place(chain, index)?;
        let known = self.used[chain].entry(index).or_insert(Use::Unconfirmed);
        if confirmed {
            *known = Use::Confirmed;
        } else if *known == Use::Gone {
            *known = Use::Unconfirmed;
        }
        Ok(())
    }

    /// The payment to a used address is gone: the chain source answered, and knows no
    /// payment to the address any more (it was replaced, or dropped). No answer is not
    /// that. The address stays used and is given again only when no other is free within
    /// reach. Nothing waits for the payment: [`Self::gap_before_card`] goes on as if it
    /// had not been made. A payment seen later is marked with [`Self::mark_used`] as
    /// always. A confirmed address stays confirmed. Refused for an address that is not
    /// used.
    ///
    /// A dropped transaction can come back. If its address was given again by then, the
    /// address is paid twice; both coins are within reach of a restore. So do not call
    /// this for the own change on the first empty answer right after
    /// [`Self::mark_sent`]: the chain source may not know the transaction yet.
    pub fn mark_gone(&mut self, chain: usize, index: u32) -> Result<(), Error> {
        check_place(chain, index)?;
        let known = self.used[chain].get_mut(&index).ok_or_else(|| err("this address is not used"))?;
        if *known == Use::Unconfirmed {
            *known = Use::Gone;
        }
        Ok(())
    }

    /// Whether the address was ever paid, or is the change of a transaction that was
    /// handed to the network. Of an index that [`Self::next_top_up`],
    /// [`Self::next_change`] or [`Self::reserve_change`] has just given, this is true
    /// only if it is given again.
    pub fn is_used(&self, chain: usize, index: u32) -> bool {
        self.used.get(chain).is_some_and(|used| used.contains_key(&index))
    }

    /// Whether a payment to the address is in a block or on its way. Not one that is gone.
    pub fn is_paid(&self, chain: usize, index: u32) -> bool {
        self.used.get(chain).and_then(|used| used.get(&index)).is_some_and(|known| *known != Use::Gone)
    }

    /// Every address of [`Self::is_used`]: chain and index.
    pub(crate) fn used(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        [RECEIVE, CHANGE].into_iter().flat_map(|chain| self.used[chain].keys().map(move |&index| (chain, index)))
    }

    fn last_confirmed(&self, chain: usize) -> i64 {
        last_found(self.used[chain].iter().filter(|(_, u)| **u == Use::Confirmed).map(|(i, _)| *i))
    }

    /// Whether this is the book of that notebook, of the same phrase.
    pub(crate) fn is_of(&self, notebook: &Notebook) -> Result<bool, Error> {
        Ok((self.network, self.notebook, &self.account)
            == (notebook.network, notebook.number, &notebook.account_tag()?))
    }

    /// Every index of a chain that this book has given or can give now, and more.
    pub(crate) fn within_reach(&self, chain: usize) -> BTreeSet<u32> {
        let reach = u32::try_from(self.last_confirmed(chain) + i64::from(GAP)).unwrap_or(MAX_INDEX);
        let pending = self.pending.keys().filter(|_| chain == CHANGE);
        (0..=reach.min(MAX_INDEX)).chain(self.used[chain].keys().chain(pending).copied()).collect()
    }

    /// Whether this is an address of `notebook` that the book has given or can give now, or the
    /// mailbox of any card. `notebook` is that of the book.
    pub(crate) fn gives(&self, notebook: &Notebook, script: &[u8]) -> bool {
        let of = |chain| self.within_reach(chain).into_iter().map(move |index| (chain, index));
        let given = of(RECEIVE).chain(of(CHANGE));
        given.into_iter().any(|(chain, index)| notebook.address(chain, index).is_ok_and(|address| address.spk == script))
            || notebook.is_mailbox(script)
    }

    /// The next index: the lowest free one, else the lowest one whose payment is gone.
    /// Coins on an address that a scan of the phrase does not reach would be lost in a
    /// restore, so an index beyond is refused. Only confirmed payments count for that:
    /// others may never reach the chain. The refusal ends when a waiting payment is
    /// confirmed or gone ([`Self::mark_used`], [`Self::mark_gone`]), or a reservation
    /// is released.
    fn next_of(&self, chain: usize, candidates: impl Iterator<Item = u32> + Clone) -> Result<u32, Error> {
        let reach = self.last_confirmed(chain) + i64::from(GAP);
        let reserved = |i: &u32| chain == CHANGE && self.pending.contains_key(i);
        let open = candidates.take_while(|i| i64::from(*i) <= reach).filter(|i| !reserved(i));
        let free = open.clone().find(|i| !self.is_used(chain, *i));
        free.or_else(|| open.clone().find(|i| self.used[chain].get(i) == Some(&Use::Gone)))
            .ok_or_else(|| err("too many addresses without a confirmed payment; wait for a confirmation"))
    }

    /// The receive index to show for a top-up: the lowest odd one that is not used, or
    /// one given again (see the type). It stays the same until it is paid, or until an
    /// index is free where it was given again. Even ones are mailboxes, never top-ups.
    pub fn next_top_up(&self) -> Result<u32, Error> {
        self.next_of(RECEIVE, (1..=MAX_INDEX).step_by(2))
    }

    /// The index the next transaction leaves its change at; it can be one given again
    /// (see the type). Building one takes it with [`Self::reserve_change`].
    pub fn next_change(&self) -> Result<u32, Error> {
        self.next_of(CHANGE, 0..=MAX_INDEX)
    }

    /// Take the next change index for a transaction that is being built. Save the
    /// book before the transaction leaves the app, to an external signer too. Then
    /// [`Self::mark_sent`], and save, before it is handed to the network, or
    /// [`Self::release_change`] when it is dropped.
    pub fn reserve_change(&mut self) -> Result<Reservation, Error> {
        let index = self.next_change()?;
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or_else(|| err("no more reservations in this notebook"))?;
        self.pending.insert(index, id);
        Ok(Reservation { id, index })
    }

    /// The transaction of a reservation is about to be handed to the network. Its index
    /// is used and no longer pending; the book is saved BEFORE the transaction goes
    /// out. An address that is confirmed stays confirmed. Refused for a reservation that
    /// is not pending.
    pub fn mark_sent(&mut self, id: u64) -> Result<(), Error> {
        let index = self.pending_index(id)?;
        self.mark_used(CHANGE, index, false)?;
        self.pending.remove(&index);
        Ok(())
    }

    fn pending_index(&self, id: u64) -> Result<u32, Error> {
        let found = self.pending_change().find(|r| r.id == id);
        found.map(|r| r.index).ok_or_else(|| err("this address is not reserved"))
    }

    /// Free the index of a transaction that was dropped, and only if nobody can
    /// broadcast it any more, nor any replacement of it that shares its reservation
    /// ([`Settle::Dropped`]). One that was given again goes back to how the payments
    /// to it left it. Refused for a reservation that is not pending: a
    /// second release does nothing to a newer transaction with the same index.
    pub fn release_change(&mut self, id: u64) -> Result<(), Error> {
        let index = self.pending_index(id)?;
        self.pending.remove(&index);
        Ok(())
    }

    /// The reservations of transactions that are built and not handed to the network.
    pub fn pending_change(&self) -> impl Iterator<Item = Reservation> + '_ {
        self.pending.iter().map(|(&index, &id)| Reservation { id, index })
    }

    /// The start-up rule of this type, for every pending index. `became` says what
    /// became of its transaction. Go by the id: what is known of an older reservation
    /// of the same index does not count.
    pub fn settle_pending(&mut self, mut became: impl FnMut(Reservation) -> Settle) -> Result<(), Error> {
        for r in self.pending_change().collect::<Vec<_>>() {
            match became(r) {
                Settle::Keep => {}
                Settle::Used { confirmed } => {
                    self.mark_sent(r.id)?;
                    self.mark_used(CHANGE, r.index, confirmed)?;
                }
                Settle::Dropped => self.release_change(r.id)?,
            }
        }
        Ok(())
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
        let alive = self.used[RECEIVE].iter().filter(|(_, u)| **u != Use::Gone).map(|(i, _)| *i);
        if i64::from(mailbox) <= last_found(alive) + i64::from(GAP) {
            // The notebook's own payment if it made one, else the highest that a scan
            // would find next: if one alone is enough, that one is.
            let waiting = |i: &u32| i64::from(*i) <= reach && self.used[RECEIVE].get(i) == Some(&Use::Unconfirmed);
            let highest = || self.used[RECEIVE].keys().rev().copied().find(|i| waiting(i));
            if let Some(index) = Some(before).filter(waiting).or_else(highest) {
                return Ok(CardGap::WaitFor(index));
            }
        }
        if i64::from(before) > reach {
            return Err(err("the mailbox of the card before is out of reach too"));
        }
        Ok(CardGap::PayFirst(before))
    }

    /// The state to save, as JSON.
    pub fn to_json(&self) -> Result<String, Error> {
        let used = |chain: usize| {
            self.used[chain].iter().map(|(&index, &state)| SavedUse { index, state }).collect()
        };
        let saved = SavedBook {
            version: BOOK_VERSION,
            network: self.network.as_str().into(),
            notebook: self.notebook,
            account: self.account.clone(),
            receive_used: used(RECEIVE),
            change_used: used(CHANGE),
            change_pending: self.pending_change().map(|r| SavedPending { id: r.id, index: r.index }).collect(),
            next_reservation: self.next_id,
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
            for SavedUse { index, state } in list {
                if index > MAX_INDEX || book.used[chain].insert(index, state).is_some() {
                    return Err(unreadable());
                }
            }
        }
        book.next_id = saved.next_reservation;
        // A reservation was within reach when it was made, and the reach never shrinks:
        // confirmed is final, and one more confirmed index only extends it.
        let reach = book.last_confirmed(CHANGE) + i64::from(GAP);
        let mut ids = BTreeSet::new();
        for SavedPending { id, index } in saved.change_pending {
            if index > MAX_INDEX
                || i64::from(index) > reach
                || id >= book.next_id
                || !ids.insert(id)
                || book.pending.insert(index, id).is_some()
            {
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
    change_pending: Vec<SavedPending>,
    next_reservation: u64,
}

#[derive(Serialize, Deserialize)]
struct SavedPending {
    id: u64,
    index: u32,
}

#[derive(Serialize, Deserialize)]
struct SavedUse {
    index: u32,
    state: Use,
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
/// A server that hides history makes the book give a used address again.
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
            || book.account != self.notebook.account_tag()?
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
