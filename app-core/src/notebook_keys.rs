//! What one notebook of the new note format needs from the phrase (docs/NOTE-FORMAT.md 3),
//! while the wallet is unlocked.
//!
//! | Value | From | How long |
//! |---|---|---|
//! | [`Notebook`]: addresses | the phrase, or [`NotebookKeys::notebook`] | also while locked |
//! | [`NotebookKeys`]: self-notes, sent notes, cards, proofs, the book's file | [`NotebookKeys::from_key`], quick | until the lock |
//! | [`OwnCards`]: the 256 cards | [`CardsToMake::of`], then [`CardsToMake::make`] on a worker | until the lock |
//!
//! What the CALLER does: it drops [`NotebookKeys`], [`CardsToMake`] and [`OwnCards`] when the
//! wallet is locked, and drops the cards of a worker that ends only after that. Each is wiped
//! on drop. None is ever saved: they are made again after the next unlock.
//!
//! The paths and the KDF of the notes are those of `notes_core::note_format`, and the account is
//! that of [`crate::notebook_account`]. Only [`BookKey`] is derived here: it is no part of the
//! note format, and no other app ever needs it.

use bitcoin::bip32::Xpriv;
use hkdf::hmac::{Hmac, KeyInit, Mac};
use hkdf::Hkdf;
use notes_core::bip32::{Xprv, HARDENED};
use notes_core::note_format::contact_note::SentNoteKey;
use notes_core::note_format::own_cards::{AllCardKeys, OwnCards};
use notes_core::note_format::self_note::SelfNoteKey;
use notes_core::pq::{mlkem_network_id, PQ_PURPOSE};
use notes_core::Network;
use sha2::Sha256;
use zeroize::{ZeroizeOnDrop, Zeroizing};

use crate::identity::KeyMaterial;
use crate::notebook_account::{Notebook, RECEIVE};
use crate::Error;

/// The BIP-32 master of a phrase or a master xprv, as notes-core takes it.
fn master(material: &KeyMaterial) -> Result<Xprv, Error> {
    match material {
        KeyMaterial::Mnemonic(words) => {
            let seed = Zeroizing::new(words.to_seed(""));
            Ok(Xprv::from_seed(&*seed)?)
        }
        KeyMaterial::Xprv(key) if key.depth == 0 => Ok(same_master(key)),
        _ => Err(Error::Funding(
            "only a phrase or its master key has the keys of a notebook".into(),
        )),
    }
}

fn same_master(key: &Xpriv) -> Xprv {
    Xprv {
        depth: 0,
        parent_fingerprint: [0; 4],
        child_number: 0,
        chain_code: key.chain_code.to_bytes(),
        key: key.private_key.secret_bytes(),
    }
}

/// Branch `20561'/2'`: the files of the notebooks. `0'` is the ML-KEM receive key and `1'` the
/// note format.
const FILES_BRANCH: u32 = 2;
const BOOK_KEY_SALT: &[u8] = b"graffito/notebook-files/v1";
const BOOK_KEY_INFO: &[u8] = b"book-mac";
/// The first part of what is under a MAC.
const BOOK_MAC_DOMAIN: &[u8] = b"graffito/notebook-book-file/v1";

/// The key that authenticates the book file of one notebook ([`crate::notebook_store`]), and
/// whose it is:
///
/// ```text
/// child = CKDpriv(master, m/20561'/2'/net'/n')     net as in docs/NOTE-FORMAT.md 2.3
/// key   = HKDF-SHA256(salt = "graffito/notebook-files/v1", ikm = child.key, info = "book-mac")
/// ```
///
/// FROZEN with the first book that is written: with another key every saved book counts as
/// damaged. Never saved, and wiped on drop. No `Debug`, no `Clone` and no `Serialize`.
#[derive(ZeroizeOnDrop)]
pub(crate) struct BookKey {
    #[zeroize(skip)]
    network: Network,
    #[zeroize(skip)]
    number: u32,
    /// The fingerprint of the phrase, as [`crate::identity::index_fp8`].
    #[zeroize(skip)]
    phrase: String,
    key: [u8; 32],
}

impl BookKey {
    /// `number` was checked by [`Notebook::from_key`].
    fn from_master(master: &Xprv, network: Network, number: u32) -> Result<Self, Error> {
        let path = [PQ_PURPOSE, FILES_BRANCH, mlkem_network_id(network), number];
        let child = master.derive_path(&path.map(|level| level | HARDENED))?;
        let mut made = BookKey {
            network,
            number,
            phrase: master.fingerprint_hex()?,
            key: [0; 32],
        };
        Hkdf::<Sha256>::new(Some(BOOK_KEY_SALT), &child.key)
            .expand(BOOK_KEY_INFO, &mut made.key)
            .expect("32 bytes is a valid HKDF length");
        Ok(made)
    }

    /// For a file that belongs to the phrase and not to one notebook: the contacts, with the key of
    /// notebook 0 and a kind of their own ([`Self::mac`]).
    pub(crate) fn from_key(material: &KeyMaterial, network: Network, number: u32) -> Result<Self, Error> {
        Notebook::from_key(material, network, number)?;
        Self::from_master(&master(material)?, network, number)
    }

    pub(crate) fn is_of(&self, network: Network, phrase: &str) -> bool {
        self.network == network && self.phrase == phrase
    }

    pub(crate) fn phrase(&self) -> &str {
        &self.phrase
    }

    /// HMAC-SHA256 over the domain, the network, the phrase, the number, the kind of file, its
    /// version and its content. Each part comes after its length, 8 bytes big-endian.
    fn over(&self, kind: &str, version: &str, content: &[u8]) -> Hmac<Sha256> {
        let mut mac = Hmac::<Sha256>::new_from_slice(&self.key).expect("HMAC takes a key of any length");
        for part in [
            BOOK_MAC_DOMAIN,
            self.network.as_str().as_bytes(),
            self.phrase.as_bytes(),
            &self.number.to_be_bytes(),
            kind.as_bytes(),
            version.as_bytes(),
            content,
        ] {
            mac.update(&(part.len() as u64).to_be_bytes());
            mac.update(part);
        }
        mac
    }

    pub(crate) fn mac(&self, kind: &str, version: &str, content: &[u8]) -> [u8; 32] {
        self.over(kind, version, content).finalize().into_bytes().into()
    }

    /// In constant time.
    pub(crate) fn is_mac(&self, given: &[u8; 32], kind: &str, version: &str, content: &[u8]) -> bool {
        self.over(kind, version, content).verify_slice(given).is_ok()
    }
}

/// The secrets of one notebook but its spending keys, which
/// [`Notebook::private_key`] derives for one use. Neither the phrase nor its master is kept.
/// Wiped on drop. No `Debug`, no `Clone` and no `Serialize`.
///
/// This compiles:
///
/// ```
/// use app_core::notebook_keys::NotebookKeys;
/// fn wiped<T: zeroize::ZeroizeOnDrop>() {}
/// wiped::<NotebookKeys>();
/// ```
///
/// and these do not:
///
/// ```compile_fail,E0277
/// use app_core::notebook_keys::NotebookKeys;
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<NotebookKeys>();
/// ```
///
/// ```compile_fail,E0277
/// use app_core::notebook_keys::NotebookKeys;
/// fn copied<T: Clone>() {}
/// copied::<NotebookKeys>();
/// ```
///
/// ```compile_fail,E0277
/// use app_core::notebook_keys::NotebookKeys;
/// fn saved<T: serde::Serialize>() {}
/// saved::<NotebookKeys>();
/// ```
#[derive(ZeroizeOnDrop)]
pub struct NotebookKeys {
    #[zeroize(skip)]
    notebook: Notebook,
    self_notes: SelfNoteKey,
    sent_notes: SentNoteKey,
    cards: AllCardKeys,
    book: BookKey,
}

impl NotebookKeys {
    /// Notebook `number` of a phrase or a master xprv. No other key has one of this kind.
    pub fn from_key(material: &KeyMaterial, network: Network, number: u32) -> Result<Self, Error> {
        let notebook = Notebook::from_key(material, network, number)?;
        let master = master(material)?;
        Ok(NotebookKeys {
            notebook,
            self_notes: SelfNoteKey::from_master(&master, network, number)?,
            sent_notes: SentNoteKey::from_master(&master, network, number)?,
            cards: AllCardKeys::from_master(&master, network, number)?,
            book: BookKey::from_master(&master, network, number)?,
        })
    }

    /// Authenticates the notebook's book file.
    pub(crate) fn book_key(&self) -> &BookKey {
        &self.book
    }

    /// The public part. A copy of it may stay when the wallet is locked.
    pub fn notebook(&self) -> &Notebook {
        &self.notebook
    }

    /// Seals and opens the private self-notes.
    pub fn self_notes(&self) -> &SelfNoteKey {
        &self.self_notes
    }

    /// Seals the notes to contacts and opens them again.
    pub fn sent_notes(&self) -> &SentNoteKey {
        &self.sent_notes
    }

    /// The keys of all 256 card numbers: what opens received notes, and with it the proof key
    /// of each card. Those of one card are made when [`AllCardKeys::of_card`] asks for them.
    pub fn cards(&self) -> &AllCardKeys {
        &self.cards
    }
}

/// The work that gives the 256 cards of a notebook. [`Self::of`] is quick and stays with the
/// caller, [`Self::make`] goes to a worker. On a Mac (2026-12-28) they took 2.5 ms and 56 ms,
/// in a debug build 6 ms and 0.8 s; on a phone nobody has measured them.
///
/// A lock cannot reach the worker, so of the secrets only what the cards of this notebook
/// need goes there: the parents of its card keys and proof keys. Not the phrase or its master,
/// no spending key and no key of another notebook. With them goes a copy of the public
/// [`Notebook`], for the mailboxes. [`Self::make`] uses it all up. The keys are wiped on drop.
/// No `Debug`, no `Clone` and no `Serialize`.
///
/// This compiles:
///
/// ```
/// use app_core::notebook_keys::CardsToMake;
/// use notes_core::note_format::own_cards::OwnCards;
/// fn wiped<T: zeroize::ZeroizeOnDrop>() {}
/// wiped::<CardsToMake>();
/// fn on_a_worker(work: CardsToMake) -> std::thread::JoinHandle<Option<OwnCards>> {
///     std::thread::spawn(move || work.make().ok())
/// }
/// ```
///
/// and these do not:
///
/// ```compile_fail,E0277
/// use app_core::notebook_keys::CardsToMake;
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<CardsToMake>();
/// ```
///
/// ```compile_fail,E0277
/// use app_core::notebook_keys::CardsToMake;
/// fn copied<T: Clone>() {}
/// copied::<CardsToMake>();
/// ```
///
/// ```compile_fail,E0277
/// use app_core::notebook_keys::CardsToMake;
/// fn saved<T: serde::Serialize>() {}
/// saved::<CardsToMake>();
/// ```
#[derive(ZeroizeOnDrop)]
pub struct CardsToMake {
    /// In a box, so that a move to the worker copies a pointer and leaves no keys behind.
    /// `skip`: a box has no wipe of its own, and [`AllCardKeys`] wipes itself on drop.
    #[zeroize(skip)]
    keys: Box<AllCardKeys>,
    /// Public: for the mailboxes.
    #[zeroize(skip)]
    notebook: Notebook,
}

impl CardsToMake {
    /// Refused if `material` is not the key of `notebook`: the mailboxes come from the one and
    /// the keys from the other.
    pub fn of(material: &KeyMaterial, notebook: &Notebook) -> Result<Self, Error> {
        drop(notebook.private_key(material, RECEIVE, 0)?);
        let (network, number) = (notebook.network(), notebook.number());
        let keys = AllCardKeys::from_master(&master(material)?, network, number)?;
        Ok(CardsToMake {
            keys: Box::new(keys),
            notebook: notebook.clone(),
        })
    }

    /// The cards are SENSITIVE until they are published (7.3): see [`OwnCards`].
    pub fn make(self) -> Result<OwnCards, Error> {
        let mut mailboxes = [[0; 20]; 256];
        for (card, hash) in (0..=u8::MAX).zip(mailboxes.iter_mut()) {
            // A P2WPKH script: version 0, then the hash.
            let script = self.notebook.mailbox(card)?.spk;
            *hash = script
                .strip_prefix(&[0, 20])
                .and_then(|hash| hash.try_into().ok())
                .ok_or_else(|| Error::Funding("a mailbox that is no P2WPKH address".into()))?;
        }
        Ok(OwnCards::from_keys(&self.keys, &mailboxes)?)
    }
}

#[cfg(test)]
#[path = "notebook_keys_tests.rs"]
mod tests;
