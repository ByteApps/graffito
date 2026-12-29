//! What the one Block Store entry holds (`docs/plans/android-cloud-backup.md`,
//! section 2), as pure functions on bytes. Kotlin's `BackupRecord.kt` reads the
//! same format for `peek`; both are held to `tests/vectors/backup-records.txt`.
//!
//! | entry | bytes |
//! |---|---|
//! | key record | `graffito-backup-v1\n`, `id=<32 lowercase hex>\n`, the key text |
//! | tombstone | `graffito-backup-v1\n`, `cleared\n` |
//!
//! The first line, newline included, decides whether a record is ours: with it,
//! anything else than the two above is damaged; without it, the record is
//! foreign. Either may be of a newer build, so both have a token that names the whole
//! record, and neither is replaced or removed without a yes to that very one. A
//! change of the format has to change that line. Nothing is stored anywhere while the `block-store` feature is off;
//! from the first build that has it on, this format is frozen.
//!
//! No type here that can hold key text has a `Debug`, and ids show as `..`.

use app_core::identity::canonical_key_text;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// The name of the entry in Block Store.
pub const BACKUP_ENTRY: &str = "graffito.identity";
/// The most a record and the entry's name may take together. Block Store takes
/// more; this is our own limit.
pub const BACKUP_MAX_BYTES: usize = 1024;

const FIRST_LINE: &[u8] = b"graffito-backup-v1\n";
const CLEARED: &[u8] = b"cleared\n";
const ID_LABEL: &[u8] = b"id=";
const ID_DOMAIN: &[u8] = b"graffito-backup-id-v1";
const FOREIGN_DOMAIN: &[u8] = b"graffito-backup-foreign-v1";
/// Where the key text starts.
const HEADER: usize = FIRST_LINE.len() + ID_LABEL.len() + 32 + 1;

/// Names a key's record, or by its token a foreign or damaged record: a hash, never key
/// text. It tells one key from another for good, so it is never shown or logged:
/// `Debug` does not print it, and [`Self::to_hex`] is for `config.json` alone.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BackupId([u8; 16]);

impl std::fmt::Debug for BackupId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BackupId(..)")
    }
}

impl BackupId {
    /// 32 lowercase hex digits, for `config.json`.
    pub fn to_hex(self) -> String {
        String::from_utf8(self.hex().to_vec()).expect("hex digits")
    }

    /// Exactly what [`Self::to_hex`] writes, and nothing else.
    pub fn from_hex(text: &str) -> Option<BackupId> {
        Self::from_hex_bytes(text.as_bytes())
    }

    #[cfg(target_os = "android")]
    pub(super) fn from_raw(bytes: [u8; 16]) -> BackupId {
        BackupId(bytes)
    }

    fn hex(self) -> [u8; 32] {
        let mut out = [0; 32];
        for (i, b) in self.0.iter().enumerate() {
            out[2 * i] = b"0123456789abcdef"[usize::from(b >> 4)];
            out[2 * i + 1] = b"0123456789abcdef"[usize::from(b & 15)];
        }
        out
    }

    fn from_hex_bytes(text: &[u8]) -> Option<BackupId> {
        let digit = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        if text.len() != 32 {
            return None;
        }
        let mut out = [0; 16];
        for (i, pair) in text.chunks_exact(2).enumerate() {
            out[i] = digit(pair[0])? << 4 | digit(pair[1])?;
        }
        Some(BackupId(out))
    }

    fn of(domain: &[u8], bytes: &[u8]) -> BackupId {
        let hash = Sha256::new().chain_update(domain).chain_update([0]).chain_update(bytes).finalize();
        let mut out = [0; 16];
        out.copy_from_slice(&hash[..16]);
        BackupId(out)
    }
}

/// The backup id of a key text, however it is spelled: the hash is over
/// [`canonical_key_text`]. It does not depend on the network or the account.
pub fn backup_id(material: &str) -> BackupId {
    BackupId::of(ID_DOMAIN, canonical_key_text(material).as_bytes())
}

/// What the entry holds, without any of it: `Copy` and of a fixed size, so no
/// key text can be in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Peek {
    /// No entry.
    None,
    /// A key record whose id is the one of the key text in it.
    Key(BackupId),
    /// The tombstone.
    Cleared,
    /// Our first line, and then nothing this build could have written: broken, or of a
    /// later format. The id is the token of the whole record, as for a foreign one.
    Damaged(BackupId),
    /// Another first line; the id is the token of the whole record.
    Foreign(BackupId),
}

const _: () = {
    const fn fixed<T: Copy + 'static>() {}
    fixed::<Peek>();
};

/// The tombstone.
pub fn tombstone() -> Zeroizing<Vec<u8>> {
    Zeroizing::new([FIRST_LINE, CLEARED].concat())
}

/// The record of a key, and its id. `None` for a text no record may hold: empty,
/// too long, or with other characters than printable ASCII, which every key text
/// this app accepts is made of.
pub fn key_record(material: &str) -> Option<(BackupId, Zeroizing<Vec<u8>>)> {
    let text = canonical_key_text(material);
    if !is_canonical(text.as_bytes()) || !fits(HEADER + text.len()) {
        return None;
    }
    let id = BackupId::of(ID_DOMAIN, text.as_bytes());
    let mut record = Zeroizing::new(Vec::with_capacity(HEADER + text.len()));
    for part in [FIRST_LINE, ID_LABEL, &id.hex(), b"\n", text.as_bytes()] {
        record.extend_from_slice(part);
    }
    Some((id, record))
}

fn fits(record: usize) -> bool {
    BACKUP_ENTRY.len() + record <= BACKUP_MAX_BYTES
}

/// Whether these bytes are a key text as [`canonical_key_text`] leaves it: what
/// a writer of this format can have put into a record.
fn is_canonical(text: &[u8]) -> bool {
    let upper = text.iter().any(u8::is_ascii_uppercase);
    let phrase = text.contains(&b' ');
    let hex = text.len() == 64 && text.iter().all(u8::is_ascii_hexdigit);
    !text.is_empty()
        && text.iter().all(|b| (b' '..=b'~').contains(b))
        && !text.starts_with(b" ")
        && !text.ends_with(b" ")
        && !text.windows(2).any(|w| w == b"  ")
        && !(upper && (phrase || hex))
}

/// What a record is. The id in it counts only if it is the one of its key text.
pub fn peek_record(record: &[u8]) -> Peek {
    let token = || BackupId::of(FOREIGN_DOMAIN, record);
    let Some(rest) = record.strip_prefix(FIRST_LINE) else { return Peek::Foreign(token()) };
    if rest == CLEARED {
        return Peek::Cleared;
    }
    key_in(record).map_or_else(|| Peek::Damaged(token()), Peek::Key)
}

fn key_in(record: &[u8]) -> Option<BackupId> {
    let header = record.get(..HEADER)?.strip_prefix(FIRST_LINE)?.strip_prefix(ID_LABEL)?;
    let id = BackupId::from_hex_bytes(header.strip_suffix(b"\n")?)?;
    let text = &record[HEADER..];
    (fits(record.len()) && is_canonical(text) && BackupId::of(ID_DOMAIN, text) == id).then_some(id)
}

/// The key text of a record, in the same buffer (no copy), with its id; `None`
/// for everything that is not [`Peek::Key`]. The buffer is wiped either way.
pub fn key_text(mut record: Zeroizing<Vec<u8>>) -> Option<(BackupId, Zeroizing<String>)> {
    let id = key_in(&record)?;
    record.drain(..HEADER);
    Some((id, super::secret_text(record).ok()?))
}

#[cfg(test)]
mod tests;
