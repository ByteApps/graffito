//! The private self-note, kinds `01` and `81`: its key (3.1, 3.2), how it is
//! sealed (8.1 to 8.4, 8.11) and how it is opened.

use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::kdf::kdf;
use super::password::{Costs, PasswordBlock, PASSWORD_BLOCK_LEN, SALT_LEN};
use super::paths::{note_keys, SELF_NOTE_KEY};
use super::read::{self_note_head, CannotRead, AEAD_TAG_LEN};
use super::record::{Kind, HEADER_LEN};
use super::sealing::{body_key, context, random_bytes, Draws};
use super::text::{clean_text, read_text};
use super::{WriteError, MAX_PAYLOAD_BYTES};
use crate::bip32::Xprv;
use crate::crypt::{open_aad, seal_with_nonce_aad, NONCE_LEN};
use crate::pq::PwCost;
use crate::{Error, Network};

/// Seals and opens the private self-notes of one notebook on one network
/// (`self_secret`). Wiped on drop. No `Debug` and no `Clone`.
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct SelfNoteKey {
    #[zeroize(skip)]
    pub(super) network: Network,
    pub(super) secret: [u8; 32],
}

impl SelfNoteKey {
    /// From the BIP-32 master of the phrase. `notebook` counts from 0.
    pub fn from_master(master: &Xprv, network: Network, notebook: u32) -> Result<Self, Error> {
        let child = self_note_child(master, network, notebook)?;
        Ok(SelfNoteKey {
            network,
            secret: *kdf("self-key", &[&child.key], &[b"self-secret"]),
        })
    }
}

/// `m/20561'/1'/net'/n'/1'`.
pub(super) fn self_note_child(
    master: &Xprv,
    network: Network,
    notebook: u32,
) -> Result<Xprv, Error> {
    note_keys(master, network, notebook)?.derive_hardened(SELF_NOTE_KEY)
}

/// The text of an opened note. Wiped on drop. No `Debug`.
#[derive(ZeroizeOnDrop)]
pub struct PrivateText(pub(super) String);

impl PrivateText {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Why nothing was sealed. A caller never sends the note in public instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealError {
    /// The text cannot be written.
    Text(WriteError),
    /// A password has at least one byte.
    EmptyPassword,
    /// The system gave no random bytes.
    NoRandomBytes,
    /// Not enough memory for the password.
    OutOfMemory,
    /// Nobody, more than [`super::read::MAX_RECIPIENTS`], or one mailbox twice.
    Recipients,
    /// A card is for another network than the notebook.
    OtherNetwork,
    /// The sender's card has the promise (7.8) and no proof key came with it, or the
    /// other way round, or the proof key is not that of the card.
    SenderProof,
    /// The finished record did not open again (8.6, step 10). It must not go out.
    Check,
}

impl core::fmt::Display for SealError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SealError::Text(e) => e.fmt(f),
            SealError::EmptyPassword => f.write_str("the password is empty"),
            SealError::NoRandomBytes => f.write_str("the system gave no random bytes"),
            SealError::OutOfMemory => f.write_str("not enough memory for the password"),
            SealError::Recipients => f.write_str("the recipients of a private note do not fit"),
            SealError::OtherNetwork => f.write_str("a card for another network"),
            SealError::SenderProof => f.write_str("the sender proof does not fit the card"),
            SealError::Check => f.write_str("the sealed note could not be opened again"),
        }
    }
}

impl std::error::Error for SealError {}

/// Why a note was not opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenError {
    /// Not a self-note this version can read. Anyone sees that without a key
    /// or a password, except for [`CannotRead::Text`]: there the key and the
    /// password were right.
    CannotRead(CannotRead),
    /// The note has a password and none was given.
    PasswordNeeded,
    /// It does not open. Not said why: another notebook, another first input,
    /// a wrong password or damaged bytes. [`cannot_open_shown_as`] says what the
    /// user sees.
    CannotOpen,
    /// Not enough memory for the password. The note stays locked.
    OutOfMemory,
}

impl core::fmt::Display for OpenError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            OpenError::CannotRead(_) => "a note this version cannot read",
            OpenError::PasswordNeeded => "this note needs a password",
            OpenError::CannotOpen => "the note could not be opened",
            OpenError::OutOfMemory => "not enough memory for the password",
        })
    }
}

impl std::error::Error for OpenError {}

/// What the user sees for [`OpenError::CannotOpen`] (6.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CannotOpenShown {
    /// "Could not be opened".
    CouldNotBeOpened,
    /// Wrong password, with the password field. A damaged note shows as this
    /// too.
    WrongPassword,
}

/// How [`OpenError::CannotOpen`] is shown. `password` is that of the note, as in
/// [`super::read::Note::SelfNote`]: `false` for kind `01`, `true` for `81`.
pub const fn cannot_open_shown_as(password: bool) -> CannotOpenShown {
    if password {
        CannotOpenShown::WrongPassword
    } else {
        CannotOpenShown::CouldNotBeOpened
    }
}

/// Seals `text` into a whole record of kind `01`, or `81` with a password.
///
/// `first_input` is the outpoint of input 0 of the transaction that carries
/// the record, as it stands there: transaction id in internal byte order, then
/// the index in little-endian. If another input comes first, or the text or
/// the password changes, the note is sealed again (8.11).
pub fn seal_self_note(
    key: &SelfNoteKey,
    first_input: &[u8; 36],
    text: &str,
    password: Option<(&str, PwCost)>,
) -> Result<Vec<u8>, SealError> {
    let password = with_costs(password)?;
    seal_with(key, first_input, text, password, random_bytes)
}

/// The costs of the preset beside the password.
pub(super) fn with_costs(
    password: Option<(&str, PwCost)>,
) -> Result<Option<(&str, Costs)>, SealError> {
    let costs = |(password, preset)| Some((password, Costs::of_preset(preset)?));
    password
        .map(|p| costs(p).ok_or(SealError::OutOfMemory))
        .transpose()
}

/// [`seal_self_note`] with the costs and the source of random bytes as
/// arguments. `fill` is asked for the 32 bytes `fresh`, then for the salt.
pub(super) fn seal_with(
    key: &SelfNoteKey,
    first_input: &[u8; 36],
    text: &str,
    password: Option<(&str, Costs)>,
    mut fill: impl FnMut(&mut [u8]) -> Result<(), SealError>,
) -> Result<Vec<u8>, SealError> {
    let text = Zeroizing::new(clean_text(text).map_err(SealError::Text)?);
    if password.is_some_and(|(password, _)| password.is_empty()) {
        return Err(SealError::EmptyPassword);
    }
    let kind = Kind::SelfNote {
        password: password.is_some(),
    };
    let head_len = HEADER_LEN + password.map_or(0, |_| PASSWORD_BLOCK_LEN);
    if head_len + NONCE_LEN + text.len() + AEAD_TAG_LEN > MAX_PAYLOAD_BYTES {
        return Err(SealError::Text(WriteError::TooLong));
    }
    let ctx =
        context(kind, key.network, first_input, &[]).ok_or(SealError::Text(WriteError::TooLong))?;

    let mut fresh = Zeroizing::new([0; 32]);
    fill(&mut *fresh)?;
    let mut head = kind.header().to_vec();
    let mut password_key = None;
    if let Some((password, costs)) = password {
        let mut salt = [0; SALT_LEN];
        fill(&mut salt)?;
        let block = PasswordBlock { salt, costs };
        head.extend_from_slice(&block.to_bytes());
        password_key = Some(block.key(password).ok_or(SealError::OutOfMemory)?);
    }

    let body_key = body_key(&key.secret, password_key.as_deref(), &ctx);
    let nonce = Draws::new(&key.secret, &fresh, &ctx, &[], text.as_bytes()).nonce();
    let aad = [&ctx, head.as_slice()].concat();
    let sealed = seal_with_nonce_aad(&body_key, &aad, &nonce, text.as_bytes())
        .map_err(|_| SealError::Text(WriteError::TooLong))?;
    head.extend_from_slice(&sealed);
    Ok(head)
}

/// Opens a whole record of kind `01` or `81`. `first_input` is as in
/// [`seal_self_note`]. A password for a note without one is not looked at.
pub fn open_self_note(
    key: &SelfNoteKey,
    first_input: &[u8; 36],
    record: &[u8],
    password: Option<&str>,
) -> Result<PrivateText, OpenError> {
    let (kind, block, head_len) = self_note_head(record).map_err(OpenError::CannotRead)?;
    let ctx = context(kind, key.network, first_input, &[]).ok_or(OpenError::CannotOpen)?;
    let password_key = match block {
        Some(block) => {
            let password = password
                .filter(|p| !p.is_empty())
                .ok_or(OpenError::PasswordNeeded)?;
            Some(block.key(password).ok_or(OpenError::OutOfMemory)?)
        }
        None => None,
    };
    let body_key = body_key(&key.secret, password_key.as_deref(), &ctx);
    let (head, sealed) = record.split_at(head_len);
    let aad = [&ctx, head].concat();
    let plain = open_aad(&body_key, &aad, sealed)
        .map(Zeroizing::new)
        .map_err(|_| OpenError::CannotOpen)?;
    let text = read_text(&plain).ok_or(OpenError::CannotRead(CannotRead::Text))?;
    Ok(PrivateText(text.to_owned()))
}
