//! What stands inside a private note to contacts, and the sender proof in it (8.5,
//! 7.8).

use core::ops::Range;

use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::card::CardHash;
use super::contact::PlacedCard;
use super::kdf::kdf;
use super::own_cards::{OwnCard, ProofKey};
use super::parse::{Outpoint, Txid};
use super::read::CannotRead;
use super::self_note::SealError;
use super::text::read_text;
use super::xwing::{x25519_shared, RECEIVE_KEY_LEN, X25519_LEN};
use crate::Network;

/// The types of the items. `03` is for stage 2, so it is refused.
const CARD_TRANSACTION: u8 = 1;
const WHOLE_CARD: u8 = 2;
const TAGS: u8 = 4;
const END_OF_ITEMS: u8 = 0;
const HASH_LEN: usize = 32;
/// The tag of one recipient.
pub(super) const TAG_LEN: usize = 16;
/// Type and length of an item.
const ITEM_HEAD: usize = 3;

/// What a note says of the sender's card, beside its hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Introduce {
    /// Every recipient has the card.
    No,
    /// The card or its hash is in this transaction: 35 bytes.
    ByTransaction(Txid),
    /// The whole card, for one that is not on the chain. Its hash is in this
    /// transaction.
    WholeCard(Txid),
}

/// The sender's present card, as a private note names it, and the sender proof.
///
/// The proof and the promise of the card (7.8) go together: a note without the proof
/// is refused for a card with the promise, and the other way round. So the setting is
/// the promise in the card, and it is off for a card that was made without it.
///
/// Only an [`OwnCard`] can be named. This does not compile:
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{card::Card, inner::{Introduce, SenderCard}};
/// fn name(card: &Card, origin: &[u8; 36]) {
///     let _ = SenderCard::named(card, origin, Introduce::No, None);
/// }
/// ```
pub struct SenderCard<'a> {
    pub(super) hash: CardHash,
    /// `None` when no card is named.
    pub(super) network: Option<Network>,
    /// Items `01` and `02`.
    pub(super) items: Zeroizing<Vec<u8>>,
    pub(super) proof: Option<&'a ProofKey>,
}

impl<'a> SenderCard<'a> {
    /// No card is named: 32 zero bytes. For a notebook that has none. One whose card has
    /// the promise MUST name it, or its contacts see that the sender cannot be checked.
    pub fn none() -> Self {
        SenderCard {
            hash: [0; HASH_LEN],
            network: None,
            items: Zeroizing::default(),
            proof: None,
        }
    }

    /// `origin` is input 0 of the transaction that carries the card or its hash (7.2).
    /// `proof` is the key of the same card number, for a card with the promise and for
    /// no other: else [`SealError::SenderProof`].
    pub fn named(
        card: &OwnCard,
        origin: &Outpoint,
        introduce: Introduce,
        proof: Option<&'a ProofKey>,
    ) -> Result<Self, SealError> {
        let card = card.card();
        if card.has_promise() != proof.is_some() {
            return Err(SealError::SenderProof);
        }
        if let Some(proof) = proof {
            let mut public = [0; X25519_LEN];
            proof.write_public_key(&mut public);
            if public != *card.proof_key() {
                return Err(SealError::SenderProof);
            }
        }
        let items = match introduce {
            Introduce::No => Vec::new(),
            Introduce::ByTransaction(txid) => item(CARD_TRANSACTION, &txid),
            Introduce::WholeCard(carrier) => {
                let placed = PlacedCard {
                    card: card.clone(),
                    origin: *origin,
                    carrier,
                };
                item(WHOLE_CARD, &placed.to_item())
            }
        };
        Ok(SenderCard {
            hash: card.hash(origin),
            network: Some(card.network()),
            items: Zeroizing::new(items),
            proof,
        })
    }

    /// `inner`, with `tags` as the value of item `04` if there is one.
    pub(super) fn inner(&self, tags: Option<&[u8]>, text: &str) -> Zeroizing<Vec<u8>> {
        let len = HASH_LEN
            + self.items.len()
            + tags.map_or(0, |tags| ITEM_HEAD + tags.len())
            + 1
            + text.len();
        // The buffer never grows, so no part of the text stays in an older one.
        let mut inner = Zeroizing::new(Vec::with_capacity(len));
        inner.extend_from_slice(&self.hash);
        inner.extend_from_slice(&self.items);
        if let Some(tags) = tags {
            inner.extend_from_slice(&item_head(TAGS, tags.len()));
            inner.extend_from_slice(tags);
        }
        inner.push(END_OF_ITEMS);
        inner.extend_from_slice(text.as_bytes());
        inner
    }
}

/// No item that a writer makes is longer than 2,048 bytes.
fn item_head(kind: u8, len: usize) -> [u8; ITEM_HEAD] {
    let [high, low] = u16::try_from(len).expect("a short item").to_be_bytes();
    [kind, high, low]
}

fn item(kind: u8, value: &[u8]) -> Vec<u8> {
    [&item_head(kind, value.len()), value].concat()
}

/// An opened `inner`: the text, and what the note claims about its sender. Nothing in
/// it is proven. Wiped on drop. No `Debug` and no `Clone`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::inner::Content>();
/// ```
#[derive(ZeroizeOnDrop)]
pub struct Content {
    pub(super) inner: Zeroizing<Vec<u8>>,
    card_transaction: Option<Txid>,
    #[zeroize(skip)]
    whole_card: Option<PlacedCard>,
    /// Item `04` with its head.
    #[zeroize(skip)]
    tags: Option<Range<usize>>,
    #[zeroize(skip)]
    text_at: usize,
}

impl Content {
    /// The checks of 8.5 and 5.2, for a note to `count` recipients.
    pub(super) fn read(
        inner: Zeroizing<Vec<u8>>,
        network: Network,
        count: usize,
    ) -> Result<Self, CannotRead> {
        let mut content = Content {
            inner,
            card_transaction: None,
            whole_card: None,
            tags: None,
            text_at: 0,
        };
        content.text_at = content
            .read_items(network, count)
            .ok_or(CannotRead::Inner)?;
        read_text(&content.inner[content.text_at..]).ok_or(CannotRead::Text)?;
        Ok(content)
    }

    /// Where the text begins. `None` if the items break 8.5.
    fn read_items(&mut self, network: Network, count: usize) -> Option<usize> {
        let sender_card: CardHash = *self.inner.first_chunk()?;
        let (mut at, mut before) = (HASH_LEN, 0);
        loop {
            let kind = *self.inner.get(at)?;
            if kind == END_OF_ITEMS {
                return Some(at + 1);
            }
            if kind <= before {
                return None;
            }
            let [_, high, low] = *self.inner[at..].first_chunk::<ITEM_HEAD>()?;
            let end = at + ITEM_HEAD + usize::from(u16::from_be_bytes([high, low]));
            let value = self.inner.get(at + ITEM_HEAD..end)?;
            match kind {
                CARD_TRANSACTION => self.card_transaction = Some(value.try_into().ok()?),
                WHOLE_CARD => {
                    let placed = PlacedCard::from_item(value, network).ok()?;
                    if placed.card.hash(&placed.origin) != sender_card {
                        return None;
                    }
                    self.whole_card = Some(placed);
                }
                TAGS if value.len() == count * TAG_LEN && sender_card != [0; HASH_LEN] => {
                    self.tags = Some(at..end);
                }
                _ => return None,
            }
            (at, before) = (end, kind);
        }
    }

    pub fn text(&self) -> &str {
        core::str::from_utf8(&self.inner[self.text_at..]).expect("the text was checked")
    }

    /// The card the note says it is from. Anybody can write any hash here.
    pub fn claimed_card(&self) -> Option<&CardHash> {
        let hash = self.inner.first_chunk()?;
        (*hash != [0; HASH_LEN]).then_some(hash)
    }

    /// Where the note says that card or its hash is on the chain.
    pub fn card_transaction(&self) -> Option<&Txid> {
        self.card_transaction.as_ref()
    }

    /// The card itself. It passed 7.4 and has the hash the note names; as with a card
    /// file, [`PlacedCard::check_carrier`] has to be asked.
    pub fn whole_card(&self) -> Option<&PlacedCard> {
        self.whole_card.as_ref()
    }

    /// The tag of recipient `index`. `None` for a note without the sender proof.
    pub(super) fn tag(&self, index: usize) -> Option<&[u8]> {
        let tags = &self.inner[self.tags.clone()?][ITEM_HEAD..];
        tags.chunks_exact(TAG_LEN).nth(index)
    }

    /// `items || 00 || text` without item `04`, in two pieces.
    pub(super) fn rest(&self) -> [&[u8]; 2] {
        let tags = self.tags.clone().unwrap_or(HASH_LEN..HASH_LEN);
        [&self.inner[HASH_LEN..tags.start], &self.inner[tags.end..]]
    }
}

/// What the tags of one note are made over, except the keys (8.5).
pub(super) struct Tagged<'a> {
    pub(super) sender_card: &'a CardHash,
    pub(super) ctx: &'a [u8; 32],
    pub(super) commitment: &'a [u8; 32],
    pub(super) rest: &'a [&'a [u8]],
}

/// The keys in the card of a recipient.
#[derive(Zeroize, ZeroizeOnDrop)]
pub(super) struct RecipientKeys {
    pub(super) receive: [u8; RECEIVE_KEY_LEN],
    pub(super) proof: [u8; X25519_LEN],
}

impl Tagged<'_> {
    /// `tag(i)`. The same for both sides: `own` is the own proof key and `theirs` the one
    /// in the other card; `recipient` are always the keys of the recipient. `None` if
    /// X25519 gives zero.
    pub(super) fn tag(
        &self,
        own: &ProofKey,
        theirs: &[u8; X25519_LEN],
        recipient: &RecipientKeys,
    ) -> Option<Zeroizing<[u8; TAG_LEN]>> {
        let shared = x25519_shared(&own.secret, theirs)?;
        let keys: [&[u8]; 5] = [
            self.sender_card,
            &recipient.receive,
            &recipient.proof,
            self.ctx,
            self.commitment,
        ];
        let mac = kdf("sender-proof", &[&*shared], &[&keys, self.rest].concat());
        let mut tag = Zeroizing::new([0; TAG_LEN]);
        tag.copy_from_slice(&mac[..TAG_LEN]);
        Some(tag)
    }
}
