//! Who a received private note is from (8.7, step 7; 9.6).

use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::card::CardHash;
use super::contact::{tag_still_counts, taken_over, PlacedCard, Standing};
use super::inner::{Content, RecipientKeys, Tagged};
use super::own_cards::{AllCardKeys, CardKeys};
use super::parse::Txid;
use super::sealing::same;
use super::walk::Walk;
use super::xwing::{RECEIVE_KEY_LEN, X25519_LEN};
use super::BuildError;

/// The own card that opened a note: only its number and its public keys. Those are
/// sensitive as long as the card is not published (7.3).
#[derive(Zeroize, ZeroizeOnDrop)]
pub(super) struct Receiver {
    pub(super) number: u8,
    /// Which recipient this notebook is.
    pub(super) index: usize,
    pub(super) public: RecipientKeys,
}

impl Receiver {
    pub(super) fn new(number: u8, index: usize, keys: &CardKeys) -> Self {
        let mut public = RecipientKeys {
            receive: [0; RECEIVE_KEY_LEN],
            proof: [0; X25519_LEN],
        };
        keys.receive.write_public_key(&mut public.receive);
        keys.proof.write_public_key(&mut public.proof);
        Receiver {
            number,
            index,
            public,
        }
    }
}

/// An opened received note. Holds no private key: [`Self::sender`] makes the one it needs
/// each time it is asked. Wiped on drop. No `Debug` and no `Clone`.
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
    /// The earliest place of all the cards that the user took BY HAND after this one, also if
    /// this one was replaced without asking before that. `None` if there is no such card.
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

/// The keys given to [`ReceivedNote::sender`] are not those of the notebook that opened
/// the note. It says nothing about the note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OtherNotebook;

impl core::fmt::Display for OtherNotebook {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("the sender was checked with the keys of another notebook")
    }
}

impl std::error::Error for OtherNotebook {}

/// The tag, and the card a contact has that the note names. Only
/// [`ReceivedNote::sender`] makes one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sender {
    tag: Tag,
    named: Option<CardHash>,
    /// The card that the note names, known or not.
    claimed: Option<CardHash>,
}

/// The tag of the first note under whose key a note is (8.10). Not a [`Sender`]: here the
/// tag alone never says who the note is from. Only
/// [`super::pair_note::ReceivedPairNote::sender`] makes one.
///
/// ```compile_fail,E0308
/// use notes_core::note_format::sender::{PairSender, Sender};
/// fn as_sender(sender: PairSender) -> Sender {
///     sender
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairSender(pub(super) Sender);

/// What the reader shows (9.6). The hash is that of a [`KnownCard`]. Only
/// [`Self::FromCard`] and [`Self::FromChain`] say who a note is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShownSender {
    /// From the contact who has this card, by the sender proof.
    FromCard(CardHash),
    /// From the contact on whose chain the note is. Whoever has that chain can write so
    /// (1.3).
    FromChain {
        /// The note names a card that is not on that chain: shown with a warning. `false`
        /// is no leave to reply to the named card: a reply always goes to the card that
        /// the reader holds for the contact, never to the hash in the note.
        names_another_card: bool,
    },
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
    /// `cards` are those of the notebook that opened it. The card is taken by its number,
    /// and its secret is wiped before this returns. [`OtherNotebook`] if there is a tag
    /// to check and they are of another notebook.
    ///
    /// Not final: asked again when a contact gets a card, and when this transaction or
    /// that of a card taken instead changes its place.
    pub fn sender(
        &self,
        cards: &AllCardKeys,
        known: &[KnownCard],
        standing: Standing,
    ) -> Result<Sender, OtherNotebook> {
        let claimed = self.content.claimed_card();
        let is_named = |card: &&KnownCard| Some(&card.hash) == claimed;
        let named = known.iter().find(is_named);
        let tag = match (self.content.tag(self.receiver.index), named) {
            (None, _) => Tag::None,
            (Some(_), None) => Tag::CardNotKnown,
            (Some(tag), Some(card)) if !self.is_right(cards, tag, card)? => Tag::Wrong,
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
        Ok(Sender {
            tag,
            named: named.map(|card| card.hash),
            claimed: claimed.copied(),
        })
    }

    fn is_right(
        &self,
        cards: &AllCardKeys,
        tag: &[u8],
        sender: &KnownCard,
    ) -> Result<bool, OtherNotebook> {
        let own = &self.receiver;
        let keys = cards.of_card(own.number);
        let CardKeys { proof, .. } = &keys.map_err(|_| OtherNotebook)?;
        let mut public = Zeroizing::new([0; X25519_LEN]);
        proof.write_public_key(&mut public);
        if *public != own.public.proof {
            return Err(OtherNotebook);
        }
        let tagged = Tagged {
            sender_card: &sender.hash,
            ctx: &self.ctx,
            commitment: &self.commitment,
            rest: &self.content.rest(),
        };
        let want = tagged.tag(proof, &sender.proof_key, &own.public);
        Ok(want.is_some_and(|want| same(&*want, tag)))
    }
}

impl Sender {
    pub fn tag(&self) -> Tag {
        self.tag
    }

    /// The table of 9.6. `note` is the transaction of this note; a proof of another one
    /// counts as none. `walk` is the one from `contact` to it: pass the card that the walk
    /// started from, not the one held now, which may be a later one taken over on the way.
    ///
    /// Whether the promise is in force at the note (7.8) and which cards are on the chain
    /// come from the walk, so they are those of the contact it proves.
    /// [`BuildError::NotThatTransaction`] if the walk is not one from `contact`.
    pub fn shown(
        &self,
        note: &Txid,
        contact: &PlacedCard,
        walk: &Walk<'_>,
    ) -> Result<ShownSender, BuildError> {
        if let (Tag::Right, Some(card)) = (self.tag, self.named) {
            // Also an error for a walk that is not one from `contact`.
            return taken_over(contact, walk).map(|_| ShownSender::FromCard(card));
        }
        self.shown_by_chain(note, contact, walk)
    }

    /// The rows of 9.6 behind the first one. A right tag is worth no more here than one
    /// that cannot be checked.
    fn shown_by_chain(
        &self,
        note: &Txid,
        contact: &PlacedCard,
        walk: &Walk<'_>,
    ) -> Result<ShownSender, BuildError> {
        // A proven walk ends at the note, so the last card taken over on it counts there.
        let taken = taken_over(contact, walk)?;
        let promised = taken.last().unwrap_or(contact).card.has_promise();
        let proven = walk.end().proves(note);
        Ok(match (self.tag, self.named) {
            (Tag::None | Tag::CardNotKnown, _) if proven && !promised => {
                let on_chain = walk.cards();
                let is_there = |card: &CardHash| on_chain.contains(card);
                ShownSender::FromChain {
                    names_another_card: self.claimed.is_some_and(|card| !is_there(&card)),
                }
            }
            _ if proven => ShownSender::OnChainNotChecked,
            (_, Some(card)) => ShownSender::SaysItIsFrom(card),
            (_, None) => ShownSender::Unknown,
        })
    }
}

impl PairSender {
    pub fn tag(&self) -> Tag {
        self.0.tag
    }

    /// The table of 9.6 for a note under a pair key. The arguments are those of
    /// [`Sender::shown`]: the transaction of THIS note, not of the first one, and a walk to
    /// it. For a card that was replaced by hand, `contact` is the old card.
    ///
    /// A right tag counts only together with the chain. Whoever has the key can write notes
    /// under it, so the note has to be proven from the very card that the first note
    /// names: `contact`, or one that a reader takes over on the way. A mere hash on the walk
    /// is not enough, since everybody can record any hash on a chain of their own.
    pub fn shown(
        &self,
        note: &Txid,
        contact: &PlacedCard,
        walk: &Walk<'_>,
    ) -> Result<ShownSender, BuildError> {
        if let (Tag::Right, Some(card)) = (self.0.tag, self.0.named) {
            let taken = taken_over(contact, walk)?;
            let mut held = core::iter::once(contact).chain(&taken);
            if walk.end().proves(note) && held.any(|c| c.card.hash(&c.origin) == card) {
                return Ok(ShownSender::FromCard(card));
            }
        }
        self.0.shown_by_chain(note, contact, walk)
    }
}
