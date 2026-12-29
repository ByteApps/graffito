//! The cards of a notebook, all from the phrase: keys (3.1, 3.2), the commitments
//! that tie them together (7.3), and the search after a restore (3.3, 7.8).

use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::card::{
    commitment, hash_of_parts, Card, CardError, CardHash, HEAD_LEN, MAILBOX_AT, NEXT_AT,
    PROOF_KEY_AT, RECEIVE_KEY_AT,
};
use super::card_record::{CardRecord, OwnCardRecords, Recorded};
use super::kdf::kdf;
use super::parse::Outpoint;
use super::paths::{network_byte, note_keys, receive_chain, CARD_KEYS, PROOF_KEYS};
use super::xwing::{write_x25519_public, XWingKey};
use crate::bip32::Xprv;
use crate::keys::hash160;
use crate::{Error, Network};

/// The secrets of one card (3.2). Wiped on drop. No `Debug` and no `Clone`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::own_cards::CardKeys>();
/// ```
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct CardKeys {
    /// `card_seed(g)`: opens the notes sealed to the card.
    pub receive: XWingKey,
    pub proof: ProofKey,
}

/// `proof_secret(g)`, for the sender proof (8.5) and nothing else.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::own_cards::ProofKey>();
/// ```
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct ProofKey {
    pub(super) secret: [u8; 32],
}

impl ProofKey {
    /// Writes `proof(g)`, the key in the card. As [`XWingKey::write_public_key`].
    pub fn write_public_key(&self, out: &mut [u8; 32]) {
        write_x25519_public(&self.secret, out);
    }
}

/// `m/20561'/1'/net'/n'/0'` and `…/3'`: the parents of all card and proof keys.
#[derive(ZeroizeOnDrop)]
struct Parents {
    cards: Xprv,
    proofs: Xprv,
}

impl Parents {
    fn of(master: &Xprv, network: Network, notebook: u32) -> Result<Self, Error> {
        let keys = note_keys(master, network, notebook)?;
        Ok(Parents {
            cards: keys.derive_hardened(CARD_KEYS)?,
            proofs: keys.derive_hardened(PROOF_KEYS)?,
        })
    }

    fn keys(&self, number: u8) -> Result<CardKeys, Error> {
        let child = self.cards.derive_hardened(number.into())?;
        let seed = kdf("card-key", &[&child.key], &[b"xwing-seed"]);
        let child = self.proofs.derive_hardened(number.into())?;
        let proof = kdf("proof-key", &[&child.key], &[b"x25519"]);
        Ok(CardKeys {
            receive: XWingKey::from_seed(&seed),
            proof: ProofKey { secret: *proof },
        })
    }
}

impl CardKeys {
    /// From the BIP-32 master of the phrase. `notebook` counts from 0.
    pub fn from_master(
        master: &Xprv,
        network: Network,
        notebook: u32,
        number: u8,
    ) -> Result<Self, Error> {
        Parents::of(master, network, notebook)?.keys(number)
    }
}

/// The secrets of all cards of a notebook, each made when it is asked for: what opens
/// received notes (8.7). Wiped on drop. No `Debug` and no `Clone`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::own_cards::AllCardKeys>();
/// ```
#[derive(ZeroizeOnDrop)]
pub struct AllCardKeys {
    #[zeroize(skip)]
    network: Network,
    parents: Parents,
}

impl AllCardKeys {
    /// From the BIP-32 master of the phrase. `notebook` counts from 0.
    pub fn from_master(master: &Xprv, network: Network, notebook: u32) -> Result<Self, Error> {
        Ok(AllCardKeys {
            network,
            parents: Parents::of(master, network, notebook)?,
        })
    }

    pub fn network(&self) -> Network {
        self.network
    }

    pub fn of_card(&self, number: u8) -> Result<CardKeys, Error> {
        self.parents.keys(number)
    }
}

/// All 256 cards of a notebook, without names.
///
/// Holds no private key, but it is SENSITIVE: with it somebody who has the spending
/// key could publish the next card before its owner does (7.3). It is never
/// written to a file, a log or a backup, only made again. Wiped on drop; no `Debug`
/// and no `Clone`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::own_cards::OwnCards>();
/// ```
#[derive(ZeroizeOnDrop)]
pub struct OwnCards {
    #[zeroize(skip)]
    network: Network,
    /// The first 1,302 bytes of card 0 to 255.
    heads: Vec<[u8; HEAD_LEN]>,
}

/// A card of the notebook itself. Only [`OwnCards`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnCard(Card);

impl OwnCard {
    pub fn card(&self) -> &Card {
        &self.0
    }
}

/// Whether private notes carry the sender proof, after a restore (7.8). Never off without
/// a question: whoever holds the spending key can record the owner's public card without
/// the promise.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromiseSetting {
    /// An own card has the promise, or there is no own card record: on is the default.
    On,
    /// The owner is asked. The answer set beforehand is on, the safe one.
    Ask,
}

/// What the phrase says about the own card records on the chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AfterRestore {
    network: Network,
    cards: Vec<(CardRecord, Option<OwnCard>)>,
    pub promise: PromiseSetting,
}

impl AfterRestore {
    pub(super) fn network(&self) -> Network {
        self.network
    }

    /// Each record in turn, with the own card it stands for. The owner is shown it with
    /// its name and promise, since somebody with the spending key can record a card
    /// that is known. `None`: not a card of this phrase, or one with a name that nobody
    /// gave. All of it goes into [`super::card_record::WrittenCards::restored`].
    pub fn cards(&self) -> &[(CardRecord, Option<OwnCard>)] {
        &self.cards
    }
}

impl OwnCards {
    /// From the BIP-32 master of the phrase: 256 key pairs and addresses, so not on
    /// the thread that draws the screen.
    pub fn from_master(master: &Xprv, network: Network, notebook: u32) -> Result<Self, Error> {
        let keys = AllCardKeys::from_master(master, network, notebook)?;
        let chain = receive_chain(master, network, notebook)?;
        let mut mailboxes = Zeroizing::new([[0; 20]; 256]);
        for (number, mailbox) in (0..).zip(mailboxes.iter_mut()) {
            let key = Zeroizing::new(chain.derive_normal(2 * number)?.pubkey()?);
            *mailbox = hash160(&*key);
        }
        Self::from_keys(&keys, &mailboxes)
    }

    /// The same without the master: from the card and proof keys of the notebook and the
    /// public key hash of the mailbox of card 0 to 255, `m/84'/coin'/n'/0/(2g)` (3.1).
    /// They must be of the same notebook. This is not checked and cannot be: with other
    /// hashes the notes to these cards go where the notebook does not look for them.
    pub fn from_keys(keys: &AllCardKeys, mailboxes: &[[u8; 20]; 256]) -> Result<Self, Error> {
        let network = keys.network;
        let mut own = OwnCards {
            network,
            heads: vec![[0; HEAD_LEN]; 256],
        };
        // Each card commits to the one after it, so the last one is made first. Its
        // own commitment is c(256), 32 zero bytes.
        let mut next = Zeroizing::new([0; 32]);
        for number in (0..=u8::MAX).rev() {
            let keys = keys.of_card(number)?;
            let head = &mut own.heads[usize::from(number)];
            head[..MAILBOX_AT].copy_from_slice(&[network_byte(network), number]);
            head[MAILBOX_AT..RECEIVE_KEY_AT].copy_from_slice(&mailboxes[usize::from(number)]);
            let receive = &mut head[RECEIVE_KEY_AT..PROOF_KEY_AT];
            let receive = receive.try_into().expect("the length of the key");
            keys.receive.write_public_key(receive);
            let proof = &mut head[PROOF_KEY_AT..NEXT_AT];
            let proof = proof.try_into().expect("the length of the key");
            keys.proof.write_public_key(proof);
            head[NEXT_AT..].copy_from_slice(&*next);
            *next = commitment(head);
        }
        Ok(own)
    }

    pub fn network(&self) -> Network {
        self.network
    }

    /// Card `number`. The name is checked like that of any card (7.4).
    pub fn card(&self, number: u8, name: &str, promise: bool) -> Result<OwnCard, CardError> {
        let head = &self.heads[usize::from(number)];
        Card::make(self.network, head, name, promise).map(OwnCard)
    }

    /// The card as one of ours: its first 1,302 bytes are what the phrase gives for its
    /// number (7.6). Its name and its promise may be somebody else's.
    pub fn recognise(&self, card: &Card) -> Option<OwnCard> {
        (card.head() == &self.heads[usize::from(card.number())]).then(|| OwnCard(card.clone()))
    }

    /// Whether `card` has the mailbox or a key of one of our 256 cards, whatever else is in
    /// it. Nothing is derived for this.
    pub fn shares_a_key(&self, card: &Card) -> bool {
        let theirs = card.head();
        let same = |own: &[u8; HEAD_LEN], from, to| own[from..to] == theirs[from..to];
        self.heads.iter().any(|own| {
            same(own, MAILBOX_AT, RECEIVE_KEY_AT)
                || same(own, RECEIVE_KEY_AT, PROOF_KEY_AT)
                || same(own, PROOF_KEY_AT, NEXT_AT)
        })
    }

    /// The card behind an own card-hash record (7.8): all 256 numbers, with each of
    /// `names`, with the promise and without.
    fn find(&self, hash: &CardHash, origin: &Outpoint, names: &[&str]) -> Option<OwnCard> {
        for number in 0..=u8::MAX {
            let head = &self.heads[usize::from(number)];
            for name in names {
                for promise in [false, true] {
                    if hash_of_parts(head, name, promise, origin) == Ok(*hash) {
                        return self.card(number, name, promise).ok();
                    }
                }
            }
        }
        None
    }

    /// Which own cards `records` stand for, after a restore. `typed` is
    /// the name the owner says a card had.
    pub fn after_restore(&self, records: &OwnCardRecords, typed: Option<&str>) -> AfterRestore {
        self.after_restore_with(records, typed)
    }

    /// The same with several names: those of cards that the app still knows, and the typed one.
    pub fn after_restore_with<'n>(
        &self,
        records: &'n OwnCardRecords,
        known: impl IntoIterator<Item = &'n str>,
    ) -> AfterRestore {
        let mut names = vec![""];
        let published = records.iter().filter_map(|r| match &r.recorded {
            Recorded::Card(card) if self.recognise(card).is_some() => Some(card.name()),
            _ => None,
        });
        for name in published.chain(known) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let (mut promised, mut own_record) = (false, false);
        let mut cards = Vec::with_capacity(records.len());
        for record in records.iter() {
            let own = match &record.recorded {
                Recorded::Card(card) => self.recognise(card),
                Recorded::Hash(hash) => self.find(hash, &record.origin, &names),
            };
            promised |= own.as_ref().is_some_and(|own| own.0.has_promise());
            // A whole card of another phrase is not an own record (7.6). A hash that
            // fits none may be of an own card whose name is not known.
            own_record |= own.is_some() || matches!(record.recorded, Recorded::Hash(_));
            cards.push((record.clone(), own));
        }
        let promise = if promised || !own_record {
            PromiseSetting::On
        } else {
            PromiseSetting::Ask
        };
        AfterRestore {
            network: self.network,
            cards,
            promise,
        }
    }
}

/// The card numbers in the order they are tried on a received note (3.3, step 3):
/// from the number of own card records down to 0, then all others, the lowest first.
/// Only when all 256 fail does no key fit. The count is a shortcut, never a limit.
pub fn numbers_to_try(own_records: usize) -> impl Iterator<Item = u8> {
    let counted = u8::try_from(own_records).unwrap_or(u8::MAX);
    let others = (0..=u8::MAX).filter(move |number| *number > counted);
    (0..=counted).rev().chain(others)
}
