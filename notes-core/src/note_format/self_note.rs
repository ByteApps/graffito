//! The private self-note, kinds `01` and `81`: its key (3.1, 3.2), how it is
//! sealed (8.1 to 8.4, 8.11) and how it is opened.

use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::kdf::{kdf, tagged_hash};
use super::password::{Costs, PasswordBlock, PASSWORD_BLOCK_LEN, SALT_LEN};
use super::read::{self_note_head, CannotRead, AEAD_TAG_LEN};
use super::record::{Kind, HEADER_LEN, MARKER, RECORD_VERSION};
use super::text::{clean_text, read_text};
use super::{WriteError, MAX_PAYLOAD_BYTES};
use crate::bip32::{Xprv, HARDENED};
use crate::crypt::{open_aad, seal_with_nonce_aad, NONCE_LEN};
use crate::pq::{PwCost, PQ_PURPOSE};
use crate::{Error, Network};

/// Branch `20561'/1'` is the note format. `20561'/0'` has other keys.
const NOTE_FORMAT_BRANCH: u32 = 1;
const SELF_NOTE_KEY: u32 = 1;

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

/// `m/20561'/1'/net'/n'/1'`. Every level is wiped when the next one is made.
pub(super) fn self_note_child(
    master: &Xprv,
    network: Network,
    notebook: u32,
) -> Result<Xprv, Error> {
    if master.depth != 0 {
        return Err(Error::Derivation("self-note key: needs the BIP-32 master"));
    }
    if notebook & HARDENED != 0 {
        return Err(Error::Derivation("self-note key: notebook out of range"));
    }
    let net = u32::from(network_byte(network));
    let levels = [PQ_PURPOSE, NOTE_FORMAT_BRANCH, net, notebook, SELF_NOTE_KEY];
    master.derive_path(&levels.map(|level| level | HARDENED))
}

/// The network as 2.3 numbers it. Never renumbered.
fn network_byte(network: Network) -> u8 {
    match network {
        Network::Mainnet => 0,
        Network::Testnet4 => 1,
        Network::Signet => 2,
        Network::Regtest => 3,
    }
}

/// The text of an opened note. Wiped on drop. No `Debug`.
#[derive(ZeroizeOnDrop)]
pub struct PrivateText(String);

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
}

impl core::fmt::Display for SealError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            SealError::Text(e) => e.fmt(f),
            SealError::EmptyPassword => f.write_str("the password is empty"),
            SealError::NoRandomBytes => f.write_str("the system gave no random bytes"),
            SealError::OutOfMemory => f.write_str("not enough memory for the password"),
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
    let password = match password {
        Some((password, preset)) => {
            let costs = Costs::of_preset(preset).ok_or(SealError::OutOfMemory)?;
            Some((password, costs))
        }
        None => None,
    };
    seal_with(key, first_input, text, password, |bytes| {
        getrandom::getrandom(bytes).map_err(|_| SealError::NoRandomBytes)
    })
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
    let nonce = draw_nonce(&key.secret, &fresh, &ctx, text.as_bytes());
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

/// `ctx` (8.1). `None` if the number of recipients or the length of a script
/// does not fit its field.
pub(super) fn context(
    kind: Kind,
    network: Network,
    first_input: &[u8; 36],
    recipients: &[&[u8]],
) -> Option<[u8; 32]> {
    let mut fields = vec![MARKER, RECORD_VERSION, kind.byte(), network_byte(network)];
    fields.extend_from_slice(first_input);
    fields.push(recipients.len().try_into().ok()?);
    for script in recipients {
        fields.extend_from_slice(&u16::try_from(script.len()).ok()?.to_be_bytes());
        fields.extend_from_slice(script);
    }
    Some(tagged_hash("ctx", &[&fields]))
}

/// `body_key` (8.3). Without a password `pw_key` is the empty string.
pub(super) fn body_key(
    secret: &[u8; 32],
    password_key: Option<&[u8; 32]>,
    ctx: &[u8; 32],
) -> Zeroizing<[u8; 32]> {
    let password_key = password_key.map_or(&[][..], |k| k);
    kdf("body", &[secret, password_key], &[b"key", ctx])
}

/// The nonce of a self-note (8.11). The text is in it, so random bytes that
/// come twice do not give one key and nonce two texts.
pub(super) fn draw_nonce(
    secret: &[u8; 32],
    fresh: &[u8; 32],
    ctx: &[u8; 32],
    text: &[u8],
) -> [u8; NONCE_LEN] {
    let what = Zeroizing::new(tagged_hash("draw-for", &[text]));
    let draw = kdf("draw", &[secret, fresh], &[b"nonce", ctx, &*what]);
    let mut nonce = [0; NONCE_LEN];
    nonce.copy_from_slice(&draw[..NONCE_LEN]);
    nonce
}
