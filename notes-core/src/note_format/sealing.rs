//! What both kinds of private notes are sealed with: the context, the body key and
//! the commitment (8.1, 8.3), and the values drawn for a sealing (8.11, 8.12).

use k256::elliptic_curve::subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use super::kdf::{kdf, tagged_hash};
use super::paths::network_byte;
use super::record::{Kind, MARKER, RECORD_VERSION};
use super::self_note::SealError;
use super::xwing::RECEIVE_KEY_LEN;
use crate::crypt::NONCE_LEN;
use crate::Network;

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
    body_kdf(secret, password_key, b"key", ctx)
}

/// `commitment` (8.3, 8.8): one key opens one text.
pub(super) fn commitment(
    secret: &[u8; 32],
    password_key: Option<&[u8; 32]>,
    ctx: &[u8; 32],
) -> Zeroizing<[u8; 32]> {
    body_kdf(secret, password_key, b"commit", ctx)
}

fn body_kdf(
    secret: &[u8; 32],
    password_key: Option<&[u8; 32]>,
    label: &[u8],
    ctx: &[u8; 32],
) -> Zeroizing<[u8; 32]> {
    let password_key = password_key.map_or(&[][..], |k| k);
    kdf("body", &[secret, password_key], &[label, ctx])
}

/// Random bytes of the operating system, for `fresh` and the password salt. There
/// are no others in a sealed note.
pub(super) fn random_bytes(bytes: &mut [u8]) -> Result<(), SealError> {
    getrandom::getrandom(bytes).map_err(|_| SealError::NoRandomBytes)
}

/// The draw of one sealing (8.11). What is sealed and for whom is in every value, so
/// random bytes that come twice do not give one key and nonce two texts.
pub(super) struct Draws<'a> {
    /// `S0`.
    secret: &'a [u8; 32],
    fresh: &'a [u8; 32],
    ctx: &'a [u8; 32],
    what: Zeroizing<[u8; 32]>,
}

impl<'a> Draws<'a> {
    /// `receive_keys` are those of the recipients in order, none for a self-note.
    pub(super) fn new(
        secret: &'a [u8; 32],
        fresh: &'a [u8; 32],
        ctx: &'a [u8; 32],
        receive_keys: &[&[u8; RECEIVE_KEY_LEN]],
        plain: &[u8],
    ) -> Self {
        let mut parts: Vec<&[u8]> = receive_keys.iter().map(|key| &key[..]).collect();
        parts.push(plain);
        Draws {
            secret,
            fresh,
            ctx,
            what: Zeroizing::new(tagged_hash("draw-for", &parts)),
        }
    }

    /// `draw(l)`, with the parts of the label in order.
    pub(super) fn draw(&self, label: &[&[u8]]) -> Zeroizing<[u8; 32]> {
        let info = [label, &[self.ctx, &*self.what]].concat();
        kdf("draw", &[self.secret, self.fresh], &info)
    }

    pub(super) fn nonce(&self) -> [u8; NONCE_LEN] {
        let draw = self.draw(&[b"nonce"]);
        *draw.first_chunk().expect("a nonce is shorter")
    }
}

/// Compares in constant time (8.12).
pub(super) fn same(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}
