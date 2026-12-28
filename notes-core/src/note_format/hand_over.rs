//! Handing a card over (7.7): the pointer to a card on the chain, and the card file
//! and card link for one that only has its hash there.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use bech32::primitives::decode::CheckedHrpstring;
use bech32::{Bech32m, Hrp};

use super::card::{CardError, UncheckedCard, MAX_NAME_LEN, MIN_CARD_LEN};
use super::card_record::{CardRecord, Recorded};
use super::contact::PlacedCard;
use super::parse::{Outpoint, ParsedTx, Txid};
use super::paths::network_byte;
use crate::Network;

const POINTER: &str = "graffito:card/";
const LINK: &str = "graffito:card/f/";
const HRP: Hrp = Hrp::parse_unchecked("gcard");
/// Behind the slash.
const POINTER_LEN: usize = 65;
const FILE_MAGIC: &[u8; 4] = b"GFC1";
/// Everything in a file but the card: before it, and origin and transaction id
/// behind it.
const FILE_REST: usize = FILE_MAGIC.len() + 36 + 32;

/// Why a card that somebody handed over is refused. Holds nothing of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandOverError {
    /// Not a pointer, a file or a link, or damaged.
    Unreadable,
    Card(CardError),
    /// The transaction given is not the one it names.
    NotThatTransaction,
    /// That transaction does not carry the card, or not in a record that counts.
    NotRecorded,
}

impl core::fmt::Display for HandOverError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            HandOverError::Unreadable => "not a contact card",
            HandOverError::Card(e) => return e.fmt(f),
            HandOverError::NotThatTransaction => "not the transaction of this card",
            HandOverError::NotRecorded => "the chain does not have this card",
        })
    }
}

impl std::error::Error for HandOverError {}

/// Where a card is on the chain (kind 03).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CardPointer {
    pub network: Network,
    pub txid: Txid,
}

impl CardPointer {
    pub fn to_text(&self) -> String {
        let data = [&[network_byte(self.network)][..], &self.txid].concat();
        let code = bech32::encode::<Bech32m>(HRP, &data).expect("33 bytes fit");
        format!("{POINTER}{code}")
    }

    /// Reads a pointer for a reader on `network`.
    pub fn read(text: &str, network: Network) -> Result<Self, HandOverError> {
        let refused = HandOverError::Unreadable;
        let code = text.strip_prefix(POINTER).ok_or(refused)?;
        if code.len() != POINTER_LEN {
            return Err(refused);
        }
        let read = CheckedHrpstring::new::<Bech32m>(code).map_err(|_| refused)?;
        let data: Vec<u8> = read.byte_iter().collect();
        let (first, txid) = data.split_first().ok_or(refused)?;
        let pointer = CardPointer {
            network,
            txid: txid.try_into().map_err(|_| refused)?,
        };
        if *first != network_byte(network) {
            return Err(HandOverError::Card(CardError::OtherNetwork));
        }
        // The library ignores the bit that fills the last group, so the text is made
        // again: this holds the bit, the prefix and all else at once. Bech32 may stand
        // in capitals.
        if !pointer.to_text()[POINTER.len()..].eq_ignore_ascii_case(code) {
            return Err(refused);
        }
        Ok(pointer)
    }

    /// The card in the transaction that was fetched for this pointer.
    pub fn card_in(&self, tx: &ParsedTx) -> Result<PlacedCard, HandOverError> {
        if tx.txid() != self.txid {
            return Err(HandOverError::NotThatTransaction);
        }
        match CardRecord::of(tx, self.network) {
            Some(CardRecord {
                recorded: Recorded::Card(card),
                origin,
                carrier,
            }) => Ok(PlacedCard {
                card,
                origin,
                carrier,
            }),
            _ => Err(HandOverError::NotRecorded),
        }
    }
}

impl PlacedCard {
    /// The card file, for a card whose hash is in the carrier.
    pub fn to_file(&self) -> Vec<u8> {
        [&FILE_MAGIC[..], &self.to_item()].concat()
    }

    /// The file without its first four bytes: item `02` of a private note (8.5).
    pub(super) fn to_item(&self) -> Vec<u8> {
        [self.card.as_bytes(), &self.origin, &self.carrier].concat()
    }

    pub fn to_link(&self) -> String {
        format!("{LINK}{}", URL_SAFE_NO_PAD.encode(self.to_file()))
    }

    /// Reads a card file for a reader on `network`, with the checks of 7.4. The origin
    /// and the carrier are only what the file says: until [`Self::check_carrier`] was
    /// asked, nothing from its chain counts as proven, and it replaces no other card
    /// (7.6). A new contact can be written to with it.
    pub fn from_file(file: &[u8], network: Network) -> Result<Self, HandOverError> {
        let item = file.strip_prefix(FILE_MAGIC);
        Self::from_item(item.ok_or(HandOverError::Unreadable)?, network)
    }

    /// The same for item `02` of a private note.
    pub(super) fn from_item(item: &[u8], network: Network) -> Result<Self, HandOverError> {
        let read = || {
            let (rest, carrier) = item.split_last_chunk::<32>()?;
            let (card, origin) = rest.split_last_chunk::<36>()?;
            (card.len() <= MIN_CARD_LEN + MAX_NAME_LEN).then_some((card, *origin, *carrier))
        };
        let (card, origin, carrier): (_, Outpoint, Txid) =
            read().ok_or(HandOverError::Unreadable)?;
        let card = UncheckedCard::new(card).check(network);
        Ok(PlacedCard {
            card: card.map_err(HandOverError::Card)?,
            origin,
            carrier,
        })
    }

    pub fn from_link(link: &str, network: Network) -> Result<Self, HandOverError> {
        let refused = HandOverError::Unreadable;
        let code = link.strip_prefix(LINK).ok_or(refused)?;
        // Not decoded if it cannot be one.
        if code.len() > (FILE_REST + MIN_CARD_LEN + MAX_NAME_LEN).div_ceil(3) * 4 {
            return Err(refused);
        }
        let file = URL_SAFE_NO_PAD.decode(code).map_err(|_| refused)?;
        Self::from_file(&file, network)
    }

    /// Holds a card that was handed over against its transaction, once that is there.
    /// An error means that the card is refused.
    pub fn check_carrier(&self, tx: &ParsedTx) -> Result<(), HandOverError> {
        if tx.txid() != self.carrier {
            return Err(HandOverError::NotThatTransaction);
        }
        match CardRecord::of(tx, self.card.network()) {
            Some(record) if self.is(&record) => Ok(()),
            _ => Err(HandOverError::NotRecorded),
        }
    }
}
