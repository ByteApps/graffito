//! Who a received private note is from (8.7, step 7; 9.6).

use zeroize::{Zeroize, ZeroizeOnDrop};

use super::card::CardHash;
use super::contact::{tag_still_counts, PlacedCard, Standing, WalkEnd};
use super::inner::{Content, RecipientKeys, Tagged};
use super::own_cards::{CardKeys, ProofKey};
use super::sealing::same;
use super::xwing::{RECEIVE_KEY_LEN, X25519_LEN};

/// The own card that opened a note, as far as the sender proof needs it.
#[derive(Zeroize, ZeroizeOnDrop)]
pub(super) struct Receiver {
    number: u8,
    /// Which recipient this notebook is.
    index: usize,
    proof: ProofKey,
    public: RecipientKeys,
}

impl Receiver {
    pub(super) fn new(number: u8, index: usize, keys: CardKeys) -> Self {
        let mut public = RecipientKeys {
            receive: [0; RECEIVE_KEY_LEN],
            proof: [0; X25519_LEN],
        };
        keys.receive.write_public_key(&mut public.receive);
        keys.proof.write_public_key(&mut public.proof);
        Receiver {
            number,
            index,
            proof: ProofKey {
                secret: keys.proof.secret,
            },
            public,
        }
    }
}

/// An opened received note. Holds the own proof key, so that the sender can be checked
/// again when a contact gets a new card. Wiped on drop. No `Debug` and no `Clone`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::sender::ReceivedNote>();
/// ```
#[derive(ZeroizeOnDrop)]
pub struct ReceivedNote {
    pub(super) content: Content,
    pub(super) receiver: Receiver,
    #[zeroize(skip)]
    pub(super) ctx: [u8; 32],
    #[zeroize(skip)]
    pub(super) commitment: [u8; 32],
}

/// A card that was accepted for a contact, also one that was replaced since. The app
/// keeps them all (8.7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnownCard {
    pub hash: CardHash,
    pub proof_key: [u8; X25519_LEN],
    /// If the user replaced it BY HAND: where the transaction of the card taken instead
    /// stands. `None` for a card in use, and for one replaced without asking.
    pub taken_instead: Option<Standing>,
}

impl KnownCard {
    pub fn in_use(card: &PlacedCard) -> Self {
        KnownCard {
            hash: card.card.hash(&card.origin),
            proof_key: *card.card.proof_key(),
            taken_instead: None,
        }
    }
}

/// What the tag of a note says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    /// The note has none.
    None,
    /// The note names a card that no contact has, or had.
    CardNotKnown,
    /// It is not the tag of the card that the note names.
    Wrong,
    /// It is right, but the user replaced that card by hand, and the note does not stand
    /// before the card taken instead.
    CardReplaced,
    Right,
}

/// The tag, and the card a contact has that the note names. Only
/// [`ReceivedNote::sender`] makes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sender {
    tag: Tag,
    named: Option<CardHash>,
}

/// What the reader shows (9.6). The hash is that of a [`KnownCard`]. Only
/// [`Self::FromCard`] and [`Self::FromChain`] say who a note is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShownSender {
    /// From the contact who has this card, by the sender proof.
    FromCard(CardHash),
    /// From the contact on whose chain the note is. Whoever has that chain can write so
    /// (1.3).
    FromChain,
    /// "Sent from [contact]'s notebook. The sender cannot be checked."
    OnChainNotChecked,
    /// "Says it is from … The sender cannot be checked."
    SaysItIsFrom(CardHash),
    Unknown,
}

impl ReceivedNote {
    /// The text and what the note claims.
    pub fn content(&self) -> &Content {
        &self.content
    }

    /// The number of the own card that opened it.
    pub fn opened_with_card(&self) -> u8 {
        self.receiver.number
    }

    /// Holds the tag against the cards of the contacts. `standing` is that of this note.
    /// Not final: asked again when a contact gets a card, and when this transaction or
    /// that of a card taken instead changes its place.
    pub fn sender(&self, known: &[KnownCard], standing: Standing) -> Sender {
        let claimed = self.content.claimed_card();
        let is_named = |card: &&KnownCard| Some(&card.hash) == claimed;
        let named = known.iter().find(is_named);
        let tag = match (self.content.tag(self.receiver.index), named) {
            (None, _) => Tag::None,
            (Some(_), None) => Tag::CardNotKnown,
            (Some(tag), Some(card)) if !self.is_right(tag, card) => Tag::Wrong,
            _ => {
                // Two contacts may have the same card: the stricter answer counts.
                let mut instead = known
                    .iter()
                    .filter(is_named)
                    .filter_map(|c| c.taken_instead);
                if instead.all(|i| tag_still_counts(standing, i)) {
                    Tag::Right
                } else {
                    Tag::CardReplaced
                }
            }
        };
        Sender {
            tag,
            named: named.map(|card| card.hash),
        }
    }

    fn is_right(&self, tag: &[u8], sender: &KnownCard) -> bool {
        let tagged = Tagged {
            sender_card: &sender.hash,
            ctx: &self.ctx,
            commitment: &self.commitment,
            rest: &self.content.rest(),
        };
        let own = &self.receiver;
        let want = tagged.tag(&own.proof, &sender.proof_key, &own.public);
        want.is_some_and(|want| same(&*want, tag))
    }
}

impl Sender {
    pub fn tag(&self) -> Tag {
        self.tag
    }

    /// The table of 9.6. `chain` is how the walk from the card of a contact to this note
    /// ended, and `promised` whether the promise of that contact is in force at it (7.8).
    pub fn shown(&self, chain: WalkEnd, promised: bool) -> ShownSender {
        let proven = chain == WalkEnd::Proven;
        match (self.tag, self.named) {
            (Tag::Right, Some(card)) => ShownSender::FromCard(card),
            (Tag::None | Tag::CardNotKnown, _) if proven && !promised => ShownSender::FromChain,
            _ if proven => ShownSender::OnChainNotChecked,
            (_, Some(card)) => ShownSender::SaysItIsFrom(card),
            (_, None) => ShownSender::Unknown,
        }
    }
}
