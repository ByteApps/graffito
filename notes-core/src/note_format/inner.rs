//! What stands inside a private note to contacts, and the sender proof in it (8.5,
//! 7.8).

use core::ops::Range;

use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::card::CardHash;
use super::card_record::{NoCard, PresentCard};
use super::contact::PlacedCard;
use super::kdf::kdf;
use super::own_cards::ProofKey;
use super::parse::{Outpoint, Txid};
use super::read::CannotRead;
use super::self_note::SealError;
use super::text::read_text;
use super::xwing::{x25519_shared, RECEIVE_KEY_LEN, X25519_LEN};
use crate::Network;

/// The types of the items.
const CARD_TRANSACTION: u8 = 1;
const WHOLE_CARD: u8 = 2;
const PAIR_KEY: u8 = 3;
const TAGS: u8 = 4;
pub(super) const END_OF_ITEMS: u8 = 0;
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
/// What it names comes from [`super::card_record::WrittenCards::present`] alone. This
/// compiles:
///
/// ```
/// use notes_core::note_format::card_record::{Present, WrittenCards};
/// use notes_core::note_format::inner::{Introduce, SenderCard};
/// fn name(written: &WrittenCards) {
///     let _ = match written.present() {
///         Present::Card(card) => SenderCard::named(card, Introduce::No, None),
///         Present::NoCard(no_card) => Ok(SenderCard::none(no_card)),
///         // Nothing to name, so nothing to seal with.
///         Present::NotKnown => return,
///     };
/// }
/// ```
///
/// and these do not: a card picked by the caller, and no card although there is one.
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{inner::{Introduce, SenderCard}, own_cards::OwnCard};
/// fn name(card: &OwnCard) {
///     let _ = SenderCard::named(card, Introduce::No, None);
/// }
/// ```
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{card_record::PresentCard, inner::SenderCard};
/// fn name(card: PresentCard<'_>) {
///     let _ = SenderCard::none(card);
/// }
/// ```
///
/// Nor does an answer that was not looked at, since the newest card may not be known:
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{card_record::WrittenCards, inner::SenderCard};
/// fn name(written: &WrittenCards) {
///     let _ = SenderCard::none(written.present());
/// }
/// ```
///
/// Nor does a card named before the app wrote the next one:
///
/// ```compile_fail,E0502
/// use notes_core::note_format::card_record::{Present, WrittenCards};
/// use notes_core::note_format::{inner::{Introduce, SenderCard}, own_cards::OwnCard};
/// fn name(written: &mut WrittenCards, next: &OwnCard, origin: &[u8; 36]) {
///     let Present::Card(card) = written.present() else { return };
///     let before = SenderCard::named(card, Introduce::No, None);
///     written.add(next, origin).unwrap();
///     drop(before);
/// }
/// ```
pub struct SenderCard<'a> {
    pub(super) hash: CardHash,
    pub(super) network: Network,
    /// Items `01` to `03`.
    pub(super) items: Zeroizing<Vec<u8>>,
    pub(super) proof: Option<&'a ProofKey>,
    /// Where the chain of the named card starts (7.2). `None` if none is named.
    pub(super) origin: Option<Outpoint>,
}

impl<'a> SenderCard<'a> {
    /// No card is named: 32 zero bytes. Only for a notebook that has none (8.5).
    pub fn none(no_card: NoCard<'a>) -> Self {
        SenderCard {
            hash: [0; HASH_LEN],
            network: no_card.network(),
            items: Zeroizing::default(),
            proof: None,
            origin: None,
        }
    }

    /// `proof` is the key of the same card number, for a card with the promise and for
    /// no other: else [`SealError::SenderProof`].
    pub fn named(
        present: PresentCard<'a>,
        introduce: Introduce,
        proof: Option<&'a ProofKey>,
    ) -> Result<Self, SealError> {
        let (card, origin) = (present.card().card(), present.origin());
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
            network: card.network(),
            items: Zeroizing::new(items),
            proof,
            origin: Some(*origin),
        })
    }

    /// The same with item `03`: `key` is `P` of a setup note (8.10). Only for a note of
    /// kind `02` to one recipient, and once.
    pub(super) fn with_pair_key(&self, key: &[u8; 32]) -> Self {
        // The buffer never grows, so no part of the key stays in an older one.
        let len = self.items.len() + ITEM_HEAD + key.len();
        let mut items = Zeroizing::new(Vec::with_capacity(len));
        items.extend_from_slice(&self.items);
        items.extend_from_slice(&item_head(PAIR_KEY, key.len()));
        items.extend_from_slice(key);
        SenderCard { items, ..*self }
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
    /// The value of item `03`.
    #[zeroize(skip)]
    pair_key: Option<Range<usize>>,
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
        password: bool,
    ) -> Result<Self, CannotRead> {
        let mut content = Content {
            inner,
            card_transaction: None,
            whole_card: None,
            pair_key: None,
            tags: None,
            text_at: 0,
        };
        content.text_at = content
            .read_items(network, count, password)
            .ok_or(CannotRead::Inner)?;
        read_text(&content.inner[content.text_at..]).ok_or(CannotRead::Text)?;
        Ok(content)
    }

    /// Where the text begins. `None` if the items break 8.5.
    fn read_items(&mut self, network: Network, count: usize, password: bool) -> Option<usize> {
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
                // Only for one recipient, since every other one would learn the key, and
                // not behind a password, which would lock later notes too.
                PAIR_KEY if value.len() == 32 && count == 1 && !password => {
                    self.pair_key = Some(at + ITEM_HEAD..end);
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

    /// The card the note says it is from. Anybody can write any hash here, so a reply never
    /// goes to it: it goes to the card that the reader holds for the contact, once
    /// [`super::sender::Sender::shown`] says who the note is from (9.6).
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

    /// `P`, if this is a setup note (8.10).
    pub(super) fn pair_key(&self) -> Option<&[u8; 32]> {
        self.inner[self.pair_key.clone()?].first_chunk()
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
