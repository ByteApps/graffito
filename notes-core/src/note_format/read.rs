//! What a list of payloads is (5.1, 6.4), as far as it takes no key and no
//! look at the chain.

use super::card::UncheckedCard;
use super::password::{PasswordBlock, PASSWORD_BLOCK_LEN};
use super::record::{Kind, Trailer, HEADER_LEN, MARKER};
use super::text::read_text;
use super::xwing::CIPHERTEXT_LEN;
use super::MAX_PAYLOAD_BYTES;
use crate::crypt::NONCE_LEN;

pub(super) const AEAD_TAG_LEN: usize = 16;
/// The key of the note and a tag (8.6, step 6).
pub(super) const WRAP_LEN: usize = 32 + AEAD_TAG_LEN;
/// `kem_ct (1,120) || wrap (48)` (8.6).
const ENTRY_LEN: usize = CIPHERTEXT_LEN + WRAP_LEN;
pub(super) const COMMITMENT_LEN: usize = 32;
/// The shortest sealed part of a note to contacts: a card hash, the end of the
/// items and one byte of text (8.5).
pub(super) const MIN_INNER_LEN: usize = 32 + 1 + 1;
/// What stands open in a note under a pair key and names its key (8.10).
pub(super) const CHECK_LEN: usize = 8;
/// The most recipients of a private note (6.1).
pub const MAX_RECIPIENTS: usize = 64;

/// What the payloads of one transaction are.
///
/// Every answer but [`Note::NotANote`] makes a transaction with a valid shape
/// a step of its chain (4.2), [`Note::CannotRead`] too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// An ordinary payment. It is never shown as text.
    NotANote,
    /// A note that this version cannot read. It is shown as that: never as
    /// text, also when a text came before the part that cannot be read, and
    /// never left out.
    CannotRead(CannotRead),
    /// Public text, with the record behind it.
    Public {
        text: String,
        trailer: Option<Trailer>,
    },
    /// A card hash alone (kind `06`).
    CardHash([u8; 32]),
    /// The bytes of a contact card (kind `03`) after the header. NOT CHECKED: this
    /// module does not know the reader's network. A card that fails 7.4 is a note
    /// that cannot be read (6.4, step 5), and
    /// [`super::card_record::CardRecord::of`] gives nothing for it.
    UncheckedCard(UncheckedCard),
    /// A whole sealed record of kind `01` or `81`, long enough to be opened.
    SelfNote { password: bool, record: Vec<u8> },
    /// A whole sealed record of kind `02` or `82`, long enough to be opened,
    /// with one entry for each recipient.
    ContactNote { password: bool, record: Vec<u8> },
    /// A whole sealed record of kind `05` or `85`, long enough to be opened, with one
    /// recipient.
    PairNote { password: bool, record: Vec<u8> },
    /// The end of the notebook (kind `07`).
    End,
    /// A payment that keeps the chain (kind `08`). It is shown as an ordinary
    /// payment.
    Payment,
}

/// Why a note cannot be read. For the log and for tests; the user sees one
/// sentence for all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CannotRead {
    /// More than [`MAX_PAYLOAD_BYTES`], whatever the bytes are.
    TooLong,
    /// Not a whole header, or not the length that the kind asks for.
    Damaged,
    /// The record version is not the one this program knows.
    OtherVersion(u8),
    /// A kind that this program does not know.
    UnknownKind(u8),
    /// A known kind that may not stand here: after a text, or without one.
    WrongPlace,
    /// The recipient outputs do not fit the record.
    WrongRecipients,
    /// The password block asks for costs that are not allowed (8.2).
    PasswordCosts,
    /// The note was opened, but what is in it is not valid text (5.2).
    /// [`read_note`] never says this: it takes the key to know.
    Text,
    /// A key fits a note to contacts, but the sealed part behind it is damaged or
    /// was never one text for all recipients (8.7, steps 4 and 5; 8.8).
    Body,
    /// A note to contacts was opened, but what stands before its text breaks 8.5.
    Inner,
}

/// Says what the payloads are, in the order of 6.4.
///
/// `payloads` are all of the transaction, in output order, each from
/// [`super::output::read_output`]. `recipients` are the scripts of the
/// recipient outputs, in order. The caller has checked the shape of the
/// transaction (4.4) before; this function sees nothing of it. That matters
/// for [`Note::End`]: that payouts come before it and no other output comes
/// after is the caller's check, and `recipients` is not looked at for it. The
/// chain ends whenever the first payload starts with [`super::record::END_RECORD`],
/// also when the answer here is [`Note::CannotRead`] because more bytes follow.
///
/// An empty list, or one with an empty payload, is not a note: a data output
/// has at least one byte (4.3).
pub fn read_note(payloads: &[&[u8]], recipients: &[&[u8]]) -> Note {
    if payloads.is_empty() || payloads.iter().any(|p| p.is_empty()) {
        return Note::NotANote;
    }
    let total = payloads
        .iter()
        .try_fold(0usize, |sum, p| sum.checked_add(p.len()));
    if total.is_none_or(|n| n > MAX_PAYLOAD_BYTES) {
        return Note::CannotRead(CannotRead::TooLong);
    }

    // Only the first byte of a payload can start a record.
    let texts = payloads.iter().take_while(|p| p[0] != MARKER).count();
    let (before, from_marker) = payloads.split_at(texts);
    // Each payload is valid on its own, so a character cut in two is refused.
    let Some(text) = before
        .iter()
        .map(|p| read_text(p))
        .collect::<Option<String>>()
    else {
        return Note::NotANote;
    };
    if from_marker.is_empty() {
        return Note::Public {
            text,
            trailer: None,
        };
    }

    let record = from_marker.concat();
    let note = if before.is_empty() {
        read_record(record, payloads[0], recipients)
    } else {
        read_trailer(&record).map(|t| Note::Public {
            text,
            trailer: Some(t),
        })
    };
    note.unwrap_or_else(Note::CannotRead)
}

/// A record behind a text.
fn read_trailer(record: &[u8]) -> Result<Trailer, CannotRead> {
    let make = match Kind::of_record(record)? {
        Kind::CardPointer => Trailer::CardPointer,
        Kind::CardHash => Trailer::CardHash,
        _ => return Err(CannotRead::WrongPlace),
    };
    hash_of(record).map(make)
}

/// A record without a text before it.
fn read_record(record: Vec<u8>, first: &[u8], recipients: &[&[u8]]) -> Result<Note, CannotRead> {
    let kind = Kind::of_record(&record)?;
    let recipients_fit = match kind {
        Kind::SelfNote { .. } | Kind::Card | Kind::CardHash => recipients.is_empty(),
        Kind::CardPointer => return Err(CannotRead::WrongPlace),
        // A note to contacts is held against its recipients below.
        Kind::ContactNote { .. } | Kind::PairNote { .. } | Kind::End | Kind::Payment => true,
    };
    if !recipients_fit {
        return Err(CannotRead::WrongRecipients);
    }
    match kind {
        Kind::SelfNote { password } => {
            self_note_head(&record)?;
            Ok(Note::SelfNote { password, record })
        }
        Kind::ContactNote { password } => {
            contact_note_parts(&record, recipients)?;
            Ok(Note::ContactNote { password, record })
        }
        Kind::PairNote { password } => {
            pair_note_parts(&record, recipients)?;
            Ok(Note::PairNote { password, record })
        }
        Kind::Card => Ok(Note::UncheckedCard(UncheckedCard::new(
            &record[HEADER_LEN..],
        ))),
        Kind::CardHash => hash_of(&record).map(Note::CardHash),
        // The three bytes stand in the first payload, or 4.4 did not see them.
        Kind::End if record.len() == HEADER_LEN && first == record => Ok(Note::End),
        // Not tied to the first payload: only kind 07 is (6.4, step 5).
        Kind::Payment if record.len() == HEADER_LEN => Ok(Note::Payment),
        Kind::End | Kind::Payment | Kind::CardPointer => Err(CannotRead::Damaged),
    }
}

/// The kind of a self-note record, its password block and the length of both
/// with the header, if the record is one that can be opened (6.4). Takes any
/// bytes, not only those of [`Note::SelfNote`].
pub(super) fn self_note_head(
    record: &[u8],
) -> Result<(Kind, Option<PasswordBlock>, usize), CannotRead> {
    if record.len() > MAX_PAYLOAD_BYTES {
        return Err(CannotRead::TooLong);
    }
    let kind = Kind::of_record(record)?;
    let Kind::SelfNote { password } = kind else {
        return Err(CannotRead::WrongPlace);
    };
    let (block, len) = head(record, password)?;
    at_least(record, len + NONCE_LEN + 1 + AEAD_TAG_LEN)?;
    Ok((kind, block, len))
}

/// A note to contacts, cut into the parts of 8.6.
pub(super) struct ContactNoteParts<'a> {
    pub(super) kind: Kind,
    pub(super) block: Option<PasswordBlock>,
    /// Everything before the nonce.
    pub(super) head: &'a [u8],
    pub(super) entries: Vec<Entry<'a>>,
    pub(super) commitment: &'a [u8; COMMITMENT_LEN],
    /// The nonce and what is sealed with it.
    pub(super) sealed: &'a [u8],
}

/// What a note to contacts holds for one recipient.
pub(super) struct Entry<'a> {
    pub(super) ciphertext: &'a [u8; CIPHERTEXT_LEN],
    pub(super) wrap: &'a [u8; WRAP_LEN],
}

/// The parts of a note to contacts, if it can be opened (6.4; 8.7, step 1). Takes any
/// bytes, as [`self_note_head`].
pub(super) fn contact_note_parts<'a>(
    record: &'a [u8],
    recipients: &[&[u8]],
) -> Result<ContactNoteParts<'a>, CannotRead> {
    if record.len() > MAX_PAYLOAD_BYTES {
        return Err(CannotRead::TooLong);
    }
    let kind = Kind::of_record(record)?;
    let Kind::ContactNote { password } = kind else {
        return Err(CannotRead::WrongPlace);
    };
    if !(1..=MAX_RECIPIENTS).contains(&recipients.len()) {
        return Err(CannotRead::WrongRecipients);
    }
    let (block, len) = head(record, password)?;
    let count = usize::from(*record.get(len).ok_or(CannotRead::Damaged)?);
    if count != recipients.len() || !all_different(recipients) {
        return Err(CannotRead::WrongRecipients);
    }
    let entries_end = len + 1 + count * ENTRY_LEN;
    let head_len = entries_end + COMMITMENT_LEN;
    at_least(record, head_len + NONCE_LEN + MIN_INNER_LEN + AEAD_TAG_LEN)?;
    let (head, sealed) = record.split_at(head_len);
    let entry = |entry: &'a [u8]| {
        Some(Entry {
            ciphertext: entry.first_chunk()?,
            wrap: entry.last_chunk()?,
        })
    };
    let entries = head[len + 1..entries_end].chunks_exact(ENTRY_LEN);
    Ok(ContactNoteParts {
        kind,
        block,
        head,
        entries: entries.filter_map(entry).collect(),
        commitment: head.last_chunk().ok_or(CannotRead::Damaged)?,
        sealed,
    })
}

/// A note under a pair key, cut into the parts of 8.10.
pub(super) struct PairNoteParts<'a> {
    pub(super) kind: Kind,
    pub(super) block: Option<PasswordBlock>,
    /// Everything before the nonce.
    pub(super) head: &'a [u8],
    pub(super) check: &'a [u8; CHECK_LEN],
    /// The nonce and what is sealed with it.
    pub(super) sealed: &'a [u8],
}

/// The parts of a note under a pair key, if it can be opened (6.4, 8.10). Takes any
/// bytes, as [`self_note_head`].
pub(super) fn pair_note_parts<'a>(
    record: &'a [u8],
    recipients: &[&[u8]],
) -> Result<PairNoteParts<'a>, CannotRead> {
    if record.len() > MAX_PAYLOAD_BYTES {
        return Err(CannotRead::TooLong);
    }
    let kind = Kind::of_record(record)?;
    let Kind::PairNote { password } = kind else {
        return Err(CannotRead::WrongPlace);
    };
    if recipients.len() != 1 {
        return Err(CannotRead::WrongRecipients);
    }
    let (block, len) = head(record, password)?;
    let head_len = len + CHECK_LEN;
    // The end of the items and one byte of text.
    at_least(record, head_len + NONCE_LEN + 1 + 1 + AEAD_TAG_LEN)?;
    let (head, sealed) = record.split_at(head_len);
    Ok(PairNoteParts {
        kind,
        block,
        head,
        check: head.last_chunk().ok_or(CannotRead::Damaged)?,
        sealed,
    })
}

/// The password block, and the length of the header with it. Refuses costs
/// that are not allowed, so no caller can reach Argon2 with them.
fn head(record: &[u8], password: bool) -> Result<(Option<PasswordBlock>, usize), CannotRead> {
    if !password {
        return Ok((None, HEADER_LEN));
    }
    let end = HEADER_LEN + PASSWORD_BLOCK_LEN;
    let bytes = record
        .get(HEADER_LEN..end)
        .and_then(|b| b.try_into().ok())
        .ok_or(CannotRead::Damaged)?;
    let block = PasswordBlock::from_bytes(bytes).ok_or(CannotRead::PasswordCosts)?;
    Ok((Some(block), end))
}

fn at_least(record: &[u8], len: usize) -> Result<(), CannotRead> {
    if record.len() < len {
        return Err(CannotRead::Damaged);
    }
    Ok(())
}

/// The 32 bytes after the header, if there are exactly so many.
fn hash_of(record: &[u8]) -> Result<[u8; 32], CannotRead> {
    record
        .get(HEADER_LEN..)
        .and_then(|b| b.try_into().ok())
        .ok_or(CannotRead::Damaged)
}

/// At most [`MAX_RECIPIENTS`] scripts come here.
fn all_different(scripts: &[&[u8]]) -> bool {
    scripts
        .iter()
        .enumerate()
        .all(|(i, s)| !scripts[..i].contains(s))
}
