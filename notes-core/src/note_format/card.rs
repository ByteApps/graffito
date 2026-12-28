//! The contact card (7.1 to 7.5, and the promise of 7.8). An [`UncheckedCard`] is
//! any bytes; only [`UncheckedCard::check`] makes a [`Card`] of them, and nothing
//! else in this module takes the bytes.

use zeroize::Zeroizing;

use super::kdf::tagged_hash;
use super::parse::Outpoint;
use super::paths::network_byte;
use super::text::read_text;
use super::xwing::{ml_kem_half_ok, x25519_half, x25519_key_ok, RECEIVE_KEY_LEN, X25519_LEN};
use crate::address::p2wpkh_script_pubkey;
use crate::bip39::wordlist;
use crate::Network;

// The layout of 7.1: network, number, mailbox, receive key, proof key, next, name
// length, name.
pub(super) const MAILBOX_AT: usize = 2;
pub(super) const RECEIVE_KEY_AT: usize = MAILBOX_AT + 20;
pub(super) const PROOF_KEY_AT: usize = RECEIVE_KEY_AT + RECEIVE_KEY_LEN;
pub(super) const NEXT_AT: usize = PROOF_KEY_AT + X25519_LEN;
/// Everything but the promise and the name: what the card before commits to (7.3).
pub(super) const HEAD_LEN: usize = NEXT_AT + 32;
/// A card without a name. With one it is longer by its bytes.
pub const MIN_CARD_LEN: usize = HEAD_LEN + 1;
/// The most bytes of a name.
pub const MAX_NAME_LEN: usize = 32;
/// Bit 7 of the name length: every private note carries a sender proof (7.8).
const PROMISE: u8 = 0x80;

pub type CardHash = [u8; 32];

/// The bytes of a card that nobody has checked. There is nothing to do with them
/// but [`Self::check`].
#[derive(Clone, PartialEq, Eq)]
pub struct UncheckedCard(Zeroizing<Vec<u8>>);

/// A card that passed 7.4: well formed, for the network it was checked for. Whose
/// it is that does not say (7.5, 9.3). This compiles:
///
/// ```
/// use notes_core::note_format::card::{Card, UncheckedCard};
/// fn name(card: &Card) -> &str { card.name() }
/// fn read(bytes: UncheckedCard) -> bool {
///     bytes.check(notes_core::Network::Regtest).is_ok_and(|card| name(&card) == "Ana")
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0308
/// use notes_core::note_format::card::{Card, UncheckedCard};
/// fn name(card: &Card) -> &str { card.name() }
/// fn read(bytes: UncheckedCard) -> bool {
///     name(&bytes) == "Ana"
/// }
/// ```
///
/// Wiped on drop, since an own card is sensitive before it is published (7.3). Its
/// `Debug` shows no byte of it.
#[derive(Clone, PartialEq, Eq)]
pub struct Card {
    network: Network,
    bytes: Zeroizing<Vec<u8>>,
}

/// Why bytes are not a card (7.4), or why no card was made. Holds none of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardError {
    Length,
    OtherNetwork,
    /// The ML-KEM half of the receive key.
    MlKemKey,
    /// The X25519 half of the receive key.
    X25519Key,
    ProofKey,
    /// The commitment to the next card is there exactly when a next card can be.
    NextCard,
    /// Longer than [`MAX_NAME_LEN`], or not valid text on one line.
    Name,
}

impl core::fmt::Display for CardError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            CardError::Length => "not a whole card",
            CardError::OtherNetwork => "a card for another network",
            CardError::MlKemKey | CardError::X25519Key | CardError::ProofKey => {
                "a key in the card is not valid"
            }
            CardError::NextCard => "what the card says of the next one is not valid",
            CardError::Name => "the name on the card is not valid",
        })
    }
}

impl std::error::Error for CardError {}

impl core::fmt::Debug for UncheckedCard {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "UncheckedCard({} bytes)", self.0.len())
    }
}

impl core::fmt::Debug for Card {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Card(number {})", self.number())
    }
}

impl UncheckedCard {
    pub fn new(bytes: &[u8]) -> Self {
        UncheckedCard(Zeroizing::new(bytes.to_vec()))
    }

    /// The checks of 7.4, in their order, for a reader on `network`.
    pub fn check(self, network: Network) -> Result<Card, CardError> {
        let flags = *self.0.get(HEAD_LEN).ok_or(CardError::Length)?;
        let name_len = usize::from(flags & !PROMISE);
        if name_len > MAX_NAME_LEN || self.0.len() != MIN_CARD_LEN + name_len {
            return Err(CardError::Length);
        }
        if self.0[0] != network_byte(network) {
            return Err(CardError::OtherNetwork);
        }
        // Not given out before the last check.
        let card = Card {
            network,
            bytes: self.0,
        };
        if !ml_kem_half_ok(card.receive_key()) {
            return Err(CardError::MlKemKey);
        }
        // Checks 4 and 5 go key by key here, not check by check as in 7.4. That changes
        // which key an error names, never whether the card is refused.
        if !x25519_key_ok(x25519_half(card.receive_key())) {
            return Err(CardError::X25519Key);
        }
        if !x25519_key_ok(card.proof_key()) {
            return Err(CardError::ProofKey);
        }
        if (card.number() == u8::MAX) != (card.next() == &[0; 32]) {
            return Err(CardError::NextCard);
        }
        if !name_ok(&card.bytes[MIN_CARD_LEN..]) {
            return Err(CardError::Name);
        }
        Ok(card)
    }
}

/// Empty, or valid text (5.2) without line feed and tab.
fn name_ok(name: &[u8]) -> bool {
    name.is_empty() || read_text(name).is_some_and(|text| !text.contains(['\n', '\t']))
}

/// The byte before the name: its length, and the promise in bit 7.
fn name_length(name: &str, promise: bool) -> Result<u8, CardError> {
    match u8::try_from(name.len()) {
        Ok(len) if name.len() <= MAX_NAME_LEN => Ok(if promise { len | PROMISE } else { len }),
        _ => Err(CardError::Name),
    }
}

/// [`Card::hash`] of a card that is not made: for the search over many (7.8).
pub(super) fn hash_of_parts(
    head: &[u8; HEAD_LEN],
    name: &str,
    promise: bool,
    origin: &Outpoint,
) -> Result<CardHash, CardError> {
    let len = name_length(name, promise)?;
    let parts = [&head[..], &[len], name.as_bytes(), origin];
    Ok(tagged_hash("card-hash", &parts))
}

/// `c(g)` (7.3) of the card that starts with `head`.
pub(super) fn commitment(head: &[u8; HEAD_LEN]) -> [u8; 32] {
    tagged_hash("next-card", &[head])
}

impl Card {
    /// The card that starts with `head`. It goes through the same checks as one of
    /// somebody else.
    pub(super) fn make(
        network: Network,
        head: &[u8; HEAD_LEN],
        name: &str,
        promise: bool,
    ) -> Result<Self, CardError> {
        let len = name_length(name, promise)?;
        let mut bytes = Zeroizing::new(Vec::with_capacity(MIN_CARD_LEN + name.len()));
        bytes.extend_from_slice(head);
        bytes.push(len);
        bytes.extend_from_slice(name.as_bytes());
        UncheckedCard(bytes).check(network)
    }

    fn at<const N: usize>(&self, start: usize) -> &[u8; N] {
        self.bytes[start..]
            .first_chunk()
            .expect("the length was checked")
    }

    /// The card as 7.1 writes it. On the chain the header of kind 03 comes before it.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn network(&self) -> Network {
        self.network
    }

    pub fn number(&self) -> u8 {
        self.bytes[1]
    }

    /// The script that notes for this card pay.
    pub fn mailbox_script(&self) -> Vec<u8> {
        p2wpkh_script_pubkey(self.at(MAILBOX_AT))
    }

    /// `pk(g)`, the X-Wing key that notes are sealed to.
    pub fn receive_key(&self) -> &[u8; RECEIVE_KEY_LEN] {
        self.at(RECEIVE_KEY_AT)
    }

    pub fn proof_key(&self) -> &[u8; X25519_LEN] {
        self.at(PROOF_KEY_AT)
    }

    /// The commitment to the next card.
    fn next(&self) -> &[u8; 32] {
        self.at(NEXT_AT)
    }

    pub(super) fn head(&self) -> &[u8; HEAD_LEN] {
        self.at(0)
    }

    /// What the owner chose. Nothing proves it.
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.bytes[MIN_CARD_LEN..]).expect("the name was checked")
    }

    /// Whether the owner promises a sender proof in every private note (7.8).
    pub fn has_promise(&self) -> bool {
        self.bytes[HEAD_LEN] & PROMISE != 0
    }

    /// The same card with the promise or without it.
    pub fn with_promise(&self, promise: bool) -> Self {
        let mut card = self.clone();
        let flags = &mut card.bytes[HEAD_LEN];
        *flags = if promise {
            *flags | PROMISE
        } else {
            *flags & !PROMISE
        };
        card
    }

    /// `card_hash` (7.2). `origin` is what input 0 of the transaction spends that
    /// carries the card or its hash.
    pub fn hash(&self, origin: &Outpoint) -> CardHash {
        tagged_hash("card-hash", &[&self.bytes, origin])
    }

    /// Whether this is the card that `old` commits to (7.6, conditions 1 and 2). The
    /// name and the promise are not covered.
    pub fn follows(&self, old: &Card) -> bool {
        self.network == old.network
            && old.number().checked_add(1) == Some(self.number())
            && commitment(self.head()) == *old.next()
    }
}

/// The card code (7.5): eight words of the BIP-39 list, by their place in it. It is
/// not a recovery phrase, and the screen says so. All eight are shown.
pub fn short_code(hash: &CardHash) -> [u16; 8] {
    let v = tagged_hash("short-code", &[hash]);
    // 88 bits from the left, 11 for each word.
    let v = v[..11]
        .iter()
        .fold(0u128, |v, byte| v << 8 | u128::from(*byte));
    core::array::from_fn(|i| (v >> (11 * (7 - i)) & 0x7ff) as u16)
}

pub fn short_code_words(hash: &CardHash) -> [&'static str; 8] {
    let words = wordlist();
    short_code(hash).map(|i| words[usize::from(i)])
}
