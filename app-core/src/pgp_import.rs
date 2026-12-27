//! ML-KEM key import: pulls the ML-KEM-768 component out of an RFC 9980
//! OpenPGP key (public-key algorithm 35, "ML-KEM-768+X25519") so graffito
//! can use it for note encryption, plus a graffito-native armored ML-KEM
//! key format for material that never goes through OpenPGP at all.
//!
//! Sources this is expected to import from: the "OpenPGP Keys" Passport
//! Prime app (`prime-openpgp-keys`, `pgp-core` crate — rpgp with its
//! post-quantum feature, exactly the composite this module targets),
//! Sequoia, and any other RFC 9980-conformant implementation.
//!
//! # rpgp 0.23.1 API facts (read from `~/.cargo/registry/.../pgp-0.23.1/src`)
//!
//! - Public-key algorithm 35 ("ML-KEM-768+X25519") deserializes to
//!   `PublicParams::MlKem768X25519(MlKem768X25519PublicParams)`
//!   (`types/params/public/ml_kem768_x25519.rs`), which carries a plain
//!   X25519 public key (32 bytes) AND a boxed ML-KEM-768 `EncapsulationKey`
//!   (`ml_kem_key.to_bytes()`, 1184 bytes) — the `ek` this module extracts.
//! - The matching secret packet deserializes to
//!   `PlainSecretParams::MlKem768X25519(pgp::crypto::ml_kem768_x25519::SecretKey)`.
//!   That `SecretKey` (`crypto/ml_kem768_x25519.rs`) stores an X25519
//!   scalar plus **only** the ML-KEM `(d, z)` seed pair — 32 + 32 = 64
//!   bytes, `SecretKey::as_bytes() -> (&[u8;32], &[u8;64])` —
//!   never an expanded decapsulation key. `SecretKey::generate` and
//!   `SecretKey::try_from_bytes` both go through
//!   `MlKem768::from_seed(&seed)`. **rpgp therefore
//!   always hands back `MlKemSecretMaterial::Seed`, never `Expanded`** —
//!   the `Expanded` variant exists so the type stays honest about the
//!   wider RFC 9980 wire format (and about the graffito-native private
//!   armor, which is also seed-only by spec), not because this crate
//!   ever produces it.
//! - GnuPG/LibrePGP's rival Kyber encoding uses public-key algorithm ID 8.
//!   That ID is unassigned in classic OpenPGP and gated out of rpgp's
//!   `#[cfg(feature = "pqc")]` arm, so it parses as
//!   `PublicKeyAlgorithm::Unknown(8)` / `PublicParams::Unknown{ data }` —
//!   the packet parses fine (rpgp reads exactly the declared packet
//!   length into an opaque blob), it just isn't algorithm 35. That is
//!   what lets this module tell "no PQC component" apart from "PQC
//!   component present, but it's the incompatible LibrePGP encoding".
//! - `pgp::crypto::ml_kem768_x25519` and `pgp::crypto::ml_kem1024_x448`
//!   are `pub` modules (gated on `pqc`, which this crate always
//!   enables) exposing `SecretKey::try_from_bytes(classical_bytes, seed)`
//!   and a `From<&SecretKey> for {MlKem768X25519,MlKem1024X448}PublicParams`
//!   impl — the ORIGINAL way `derive_ek_from_seed` expanded a graffito-
//!   native private-only import's seed into its encapsulation key, before
//!   notes-core grew its own `pq` module. **Superseded**: `derive_ek_from_seed`
//!   now delegates to `notes_core::pq::MlKemKeypair::from_seed` for all
//!   three levels instead (see that function's doc) — this bullet point
//!   and the two rpgp composite modules it describes are kept alive only
//!   inside `pqkeys`'s cross-implementation parity test, which proves the
//!   new path produces byte-identical eks to this original one at 768 and
//!   1024 (there was never an rpgp-composite path for 512 to compare
//!   against — see the next bullet).
//! - There is no OpenPGP (or rpgp) composite for ML-KEM-512 — RFC 9980
//!   only defines algorithm 35 (768+X25519) and 36 (1024+X448). That NEVER
//!   blocked `derive_ek_from_seed` (see above, superseded) — the OpenPGP
//!   EXTRACTION paths (`extract_ek`/`extract_secret`/`import_from_public`/
//!   `import_from_secret`) still only handle algorithm 35, unchanged,
//!   because that is a real RFC 9980 protocol constraint (no v4 OpenPGP
//!   key can ever carry a level-512 PQC component), not an implementation
//!   gap in this module.
//!
//! # Scope note
//!
//! Before an OpenPGP ML-KEM subkey is used, [`check_subkey_trust`] makes
//! sure the certificate's owner stands behind it: the subkey must carry a
//! binding signature that verifies against the PRIMARY key (so a subkey
//! grafted under someone else's certificate is refused), must not carry a
//! valid subkey revocation, must not be expired per its newest valid
//! binding, and the primary key itself must not carry a valid revocation.
//! What rpgp passes over while it parses is not in the key it returns, so
//! [`certificate_signatures`] goes through the packets for it: how strict
//! the import is does not depend on how strict the library is.
//! This does not decide whether the primary key belongs to the person the
//! user thinks it does: that stays with the fingerprint shown in the UI.
//! A certificate whose PRIMARY key is the ML-KEM key (no signing key, so
//! no way to bind anything) is refused for the same reason. An ML-KEM
//! subkey that fails the check is skipped, and the first one that passes
//! is used; the certificate is refused only when none passes.

use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine as _;
use pgp::composed::{PublicOrSecret, SignedPublicKey, SignedSecretKey};
use pgp::ser::Serialize as _;
use pgp::types::{KeyDetails as _, PlainSecretParams, PublicParams, SecretParams};
use zeroize::Zeroizing;

/// GnuPG/LibrePGP's rival Kyber encoding — permanently incompatible with
/// RFC 9980's algorithm 35 (see module docs). Unassigned in classic
/// OpenPGP, so rpgp parses it as `PublicKeyAlgorithm::Unknown(8)`.
const LIBREPGP_KYBER_ALGORITHM_ID: u8 = 8;
/// RFC 9980 algorithm 35: ML-KEM-768 + X25519 composite — the one PQC
/// algorithm legal on v4 OpenPGP keys, and the one this module targets.
const RFC9980_MLKEM768_X25519_ALGORITHM_ID: u8 = 35;

const NATIVE_PRIV_BEGIN: &str = "-----BEGIN GRAFFITO ML-KEM PRIVATE KEY-----";
const NATIVE_PRIV_END: &str = "-----END GRAFFITO ML-KEM PRIVATE KEY-----";
const NATIVE_PUB_BEGIN: &str = "-----BEGIN GRAFFITO ML-KEM PUBLIC KEY-----";
const NATIVE_PUB_END: &str = "-----END GRAFFITO ML-KEM PUBLIC KEY-----";
/// The one format version the native armor has ever had.
const NATIVE_FORMAT_VERSION: u8 = 0x01;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// ML-KEM parameter level. OpenPGP import is always [`MlKemLevel::MlKem768`]
/// (the only level RFC 9980 defines a composite for on a v4 key); native
/// import carries whichever level the armor declares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MlKemLevel {
    MlKem512,
    MlKem768,
    MlKem1024,
}

impl MlKemLevel {
    /// Byte length of the encapsulation key (`ek`) at this level.
    pub fn ek_len(self) -> usize {
        match self {
            MlKemLevel::MlKem512 => 800,
            MlKemLevel::MlKem768 => 1184,
            MlKemLevel::MlKem1024 => 1568,
        }
    }

    fn from_native_id(id: u8) -> Option<Self> {
        match id {
            0x01 => Some(MlKemLevel::MlKem512),
            0x02 => Some(MlKemLevel::MlKem768),
            0x03 => Some(MlKemLevel::MlKem1024),
            _ => None,
        }
    }
}

/// The ML-KEM secret, in whichever form the source provided. Both payloads
/// are wiped on drop, like every clone of them.
#[derive(Clone, PartialEq, Eq)]
pub enum MlKemSecretMaterial {
    /// RFC 9980's storage form: the 64-byte `(d, z)` seed pair the ML-KEM
    /// keygen algorithm deterministically re-expands into a full
    /// decapsulation key. This is what rpgp always exposes for an
    /// OpenPGP algorithm-35 key, and what graffito-native private armor
    /// stores too — see the module docs.
    Seed(Zeroizing<[u8; 64]>),
    /// A pre-expanded decapsulation key. rpgp never produces this
    /// (see module docs); kept so the type stays honest about the wider
    /// wire format rather than assuming every future source is seed-only.
    /// A source that fills it must size the buffer first: a `Vec` that grows
    /// frees its old, unwiped buffer.
    Expanded(Zeroizing<Vec<u8>>),
}

/// Names the variant and nothing of the key: a derived `Debug` would print
/// the bytes, and [`ImportedMlKem`]'s `Debug` prints this one.
impl std::fmt::Debug for MlKemSecretMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            MlKemSecretMaterial::Seed(_) => "Seed(<redacted>)",
            MlKemSecretMaterial::Expanded(_) => "Expanded(<redacted>)",
        })
    }
}

/// Where an [`ImportedMlKem`] came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportSource {
    /// Extracted from an OpenPGP certificate/key. `fingerprint` is the
    /// PRIMARY key's fingerprint (lowercase hex) — the identity a user
    /// recognizes — not the ML-KEM subkey's own fingerprint.
    OpenPgp {
        fingerprint: String,
        primary_uid: Option<String>,
    },
    /// Parsed from graffito's own native ML-KEM armor.
    GraffitoNative,
}

/// A successfully imported ML-KEM key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedMlKem {
    /// The encapsulation (public) key, `alg.ek_len()` bytes.
    pub ek: Vec<u8>,
    /// The decapsulation (secret) key material, if this was a secret-key
    /// import. `None` for a public-only certificate or native public key.
    pub secret: Option<MlKemSecretMaterial>,
    pub source: ImportSource,
    pub alg: MlKemLevel,
}

/// Why [`parse_mlkem_key`] failed. Every variant has a clear, user-facing
/// [`Display`](std::fmt::Display) message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportError {
    /// The input has no recognized armor header at all — not OpenPGP,
    /// not graffito-native.
    NotPgp,
    /// The input looked like OpenPGP or graffito-native armor but could
    /// not be parsed (malformed packets, bad base64, wrong length, …).
    ParseFailed(String),
    /// A valid OpenPGP key was parsed, but it has no algorithm-35
    /// (RFC 9980 ML-KEM-768+X25519) component — only classical algorithms
    /// (RSA, EdDSA, ECDH, …).
    NoPqcKey,
    /// The key's post-quantum component uses GnuPG/LibrePGP's Kyber
    /// encoding (public-key algorithm ID 8) rather than RFC 9980's
    /// algorithm 35. These are permanently incompatible, non-interoperable
    /// encodings that happen to be described by the same two rival specs —
    /// not a version skew that a newer GnuPG will fix.
    LibrePgpKyber,
    /// The matching secret key packet is passphrase-protected. This unit
    /// does not implement passphrase unlock.
    Protected,
    /// The declared algorithm doesn't match what's actually there (e.g. an
    /// unrecognized native-armor level id, or algorithm-35 declared over
    /// malformed key material).
    WrongAlg(String),
    /// The OpenPGP certificate's ML-KEM subkey is not one its owner
    /// currently stands behind: no valid binding signature from the
    /// primary key, a valid revocation, or an expiry in the past.
    Untrusted(String),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::NotPgp => write!(
                f,
                "This doesn't look like an OpenPGP key or a Graffito ML-KEM key \
                 (no recognized armor header)."
            ),
            ImportError::ParseFailed(msg) => write!(f, "Could not parse this key: {msg}"),
            ImportError::NoPqcKey => write!(
                f,
                "This OpenPGP key has no post-quantum (ML-KEM) component — it only \
                 contains classical algorithms (e.g. RSA, EdDSA, ECDH). Generate or \
                 obtain a key with an RFC 9980 ML-KEM-768+X25519 component \
                 (algorithm 35) to use it here."
            ),
            ImportError::LibrePgpKyber => write!(
                f,
                "This key's post-quantum component uses GnuPG/LibrePGP's Kyber \
                 encoding (algorithm ID 8), not the RFC 9980 OpenPGP standard \
                 (algorithm ID 35). These are permanently incompatible encodings — \
                 LibrePGP and RFC 9980 assign the same numeric algorithm slot to two \
                 different, non-interoperable formats, so no GnuPG version will ever \
                 read as RFC 9980. Generate a post-quantum key in an RFC \
                 9980-conformant tool instead (e.g. Sequoia, an rpgp-based tool such \
                 as the OpenPGP Keys Passport Prime app)."
            ),
            ImportError::Protected => write!(
                f,
                "This key's secret material is passphrase-protected. Export it \
                 without a passphrase and try again."
            ),
            ImportError::WrongAlg(msg) => write!(f, "{msg}"),
            ImportError::Untrusted(msg) => write!(
                f,
                "This key's post-quantum subkey can't be trusted: {msg}. Ask the key's \
                 owner for a current copy of their public key."
            ),
        }
    }
}

impl std::error::Error for ImportError {}

/// Parse an armored key and extract its ML-KEM component. Auto-detects,
/// in order: graffito-native private armor, graffito-native public armor,
/// an armored OpenPGP secret key, an armored OpenPGP public key/cert.
pub fn parse_mlkem_key(input: &str) -> Result<ImportedMlKem, ImportError> {
    let trimmed = input.trim();

    if let Some(result) = try_parse_native(trimmed) {
        return result;
    }

    if !trimmed.contains("-----BEGIN PGP") {
        return Err(ImportError::NotPgp);
    }

    // rpgp has a history of panics on crafted packets (CVE-2026-21895) and
    // this is untrusted input, so parsing runs behind catch_unwind — same
    // discipline as prime-openpgp-keys/pgp-core.
    catch_unwind(AssertUnwindSafe(|| parse_openpgp(trimmed.as_bytes()))).unwrap_or_else(|_| {
        Err(ImportError::ParseFailed(
            "malformed key data (parser crashed)".into(),
        ))
    })
}

// ---------------------------------------------------------------------------
// Graffito-native armor
// ---------------------------------------------------------------------------

fn try_parse_native(trimmed: &str) -> Option<Result<ImportedMlKem, ImportError>> {
    if trimmed.starts_with(NATIVE_PRIV_BEGIN) {
        Some(parse_native(trimmed, NATIVE_PRIV_BEGIN, NATIVE_PRIV_END, true))
    } else if trimmed.starts_with(NATIVE_PUB_BEGIN) {
        Some(parse_native(trimmed, NATIVE_PUB_BEGIN, NATIVE_PUB_END, false))
    } else {
        None
    }
}

fn parse_native(
    trimmed: &str,
    begin: &str,
    end: &str,
    is_secret: bool,
) -> Result<ImportedMlKem, ImportError> {
    let end_idx = trimmed
        .find(end)
        .ok_or_else(|| ImportError::ParseFailed(format!("missing matching \"{end}\" footer")))?;
    let body = &trimmed[begin.len()..end_idx];
    parse_native_body(body, is_secret)
}

/// The bytes inside native armor. A private key's body is the seed, so both
/// buffers are wiped on drop and sized up front, never grown.
fn decode_native_body(body: &str) -> Result<Zeroizing<Vec<u8>>, ImportError> {
    let mut cleaned = Zeroizing::new(String::with_capacity(body.len()));
    cleaned.extend(body.chars().filter(|c| !c.is_whitespace()));
    let mut raw = Zeroizing::new(Vec::with_capacity(base64::decoded_len_estimate(cleaned.len())));
    BASE64
        .decode_vec(cleaned.as_bytes(), &mut raw)
        // The library's error names a letter of the key and its place.
        .map_err(|_| ImportError::ParseFailed("invalid base64".into()))?;
    Ok(raw)
}

fn parse_native_body(body: &str, is_secret: bool) -> Result<ImportedMlKem, ImportError> {
    let raw = decode_native_body(body)?;

    if raw.len() < 2 {
        return Err(ImportError::ParseFailed(format!(
            "payload too short: {} bytes (need at least a version and algorithm id)",
            raw.len()
        )));
    }

    let version = raw[0];
    if version != NATIVE_FORMAT_VERSION {
        return Err(ImportError::ParseFailed(format!(
            "unsupported native format version {version:#04x} (expected {NATIVE_FORMAT_VERSION:#04x})"
        )));
    }

    let alg_id = raw[1];
    let level = MlKemLevel::from_native_id(alg_id)
        .ok_or_else(|| ImportError::WrongAlg(format!("unrecognized ML-KEM level id {alg_id:#04x}")))?;
    let payload = &raw[2..];

    if is_secret {
        let mut seed = Zeroizing::new([0u8; 64]);
        if payload.len() != seed.len() {
            return Err(ImportError::ParseFailed(format!(
                "expected a 64-byte ML-KEM seed, got {} bytes",
                payload.len()
            )));
        }
        seed.copy_from_slice(payload);
        let ek = derive_ek_from_seed(level, &seed)?;
        Ok(ImportedMlKem {
            ek,
            secret: Some(MlKemSecretMaterial::Seed(seed)),
            source: ImportSource::GraffitoNative,
            alg: level,
        })
    } else {
        let expected = level.ek_len();
        if payload.len() != expected {
            return Err(ImportError::ParseFailed(format!(
                "expected a {expected}-byte encapsulation key for {level:?}, got {} bytes",
                payload.len()
            )));
        }
        check_imported_ek(level, payload)?;
        Ok(ImportedMlKem {
            ek: payload.to_vec(),
            secret: None,
            source: ImportSource::GraffitoNative,
            alg: level,
        })
    }
}

/// `pgp_import::MlKemLevel` -> `notes_core::pq::MlKemAlg` — the two exist
/// for different audiences (this module's OpenPGP/native-armor level ids
/// vs. notes-core's crypto-facing enum) but always name the same three
/// FIPS-203 parameter sets, so the conversion is total.
fn to_pq_alg(level: MlKemLevel) -> notes_core::pq::MlKemAlg {
    match level {
        MlKemLevel::MlKem512 => notes_core::pq::MlKemAlg::MlKem512,
        MlKemLevel::MlKem768 => notes_core::pq::MlKemAlg::MlKem768,
        MlKemLevel::MlKem1024 => notes_core::pq::MlKemAlg::MlKem1024,
    }
}

/// FIPS 203 §7.2 input check on an imported encapsulation key (length +
/// every coefficient reduced mod q) — see `notes_core::pq::check_ek`.
fn check_imported_ek(level: MlKemLevel, ek: &[u8]) -> Result<(), ImportError> {
    notes_core::pq::check_ek(to_pq_alg(level), ek).map_err(|_| {
        ImportError::WrongAlg(format!(
            "this {level:?} key is malformed: it fails the FIPS 203 encapsulation-key check"
        ))
    })
}

/// Expand a bare 64-byte `(d, z)` ML-KEM seed into its encapsulation key.
///
/// Delegates to `notes_core::pq::MlKemKeypair::from_seed` for ALL THREE
/// levels — notes-core's `pq` module (added for the graffito post-quantum
/// notes feature) does the same deterministic FIPS-203 keygen
/// this module used to reach only indirectly, via rpgp's OpenPGP composite
/// modules (`pgp::crypto::ml_kem768_x25519`/`ml_kem1024_x448`), which have
/// no ML-KEM-512 composite at all (RFC 9980 doesn't define one). Going
/// straight to notes-core removes that gap — level 512 now expands exactly
/// like 768/1024 — and drops the rpgp-composite round trip entirely: no
/// classical placeholder key, no OpenPGP wire-format serialize-then-strip.
/// Byte-identical to the old rpgp-composite path for 768/1024 is PROVEN,
/// not assumed — see `pqkeys`'s cross-implementation parity test, which
/// keeps a copy of the old rpgp-composite code alive specifically to
/// check this against notes-core's `pq` module.
fn derive_ek_from_seed(level: MlKemLevel, seed: &[u8; 64]) -> Result<Vec<u8>, ImportError> {
    Ok(notes_core::pq::MlKemKeypair::from_seed(to_pq_alg(level), seed).ek().to_vec())
}

// ---------------------------------------------------------------------------
// OpenPGP
// ---------------------------------------------------------------------------

fn parse_openpgp(data: &[u8]) -> Result<ImportedMlKem, ImportError> {
    // The FIPS 203 check has to see the key bytes as they were sent. What
    // rpgp hands back is decoded and encoded again, which may reduce the
    // coefficients mod q, so a check after it could always pass.
    let bin = dearmored(data)?;
    let packets = raw_packets(&bin)?;
    for ek in raw_mlkem768_eks(&packets)? {
        check_imported_ek(MlKemLevel::MlKem768, &ek)?;
    }
    let all_sigs = certificate_signatures(&packets)?;
    let (mut iter, _headers) = PublicOrSecret::from_armor_many(Cursor::new(data))
        .map_err(|e| ImportError::ParseFailed(e.to_string()))?;
    let first = iter
        .next()
        .ok_or_else(|| ImportError::ParseFailed("no OpenPGP key found in input".into()))?
        .map_err(|e| ImportError::ParseFailed(e.to_string()))?;

    match first {
        PublicOrSecret::Public(pk) => import_from_public(&pk, &all_sigs),
        PublicOrSecret::Secret(sk) => import_from_secret(&sk, &all_sigs),
    }
}

const TAG_SIGNATURE: u8 = 2;
const TAG_SECRET_KEY: u8 = 5;
const TAG_PUBLIC_KEY: u8 = 6;
const TAG_SECRET_SUBKEY: u8 = 7;
const TAG_PUBLIC_SUBKEY: u8 = 14;

fn malformed(what: &str) -> ImportError {
    ImportError::ParseFailed(format!("malformed key data ({what})"))
}

/// The first armored block, decoded. It may be a secret key: wiped, and
/// sized so that reading never grows it (the armor is always longer than
/// what it encodes).
fn dearmored(armored: &[u8]) -> Result<Zeroizing<Vec<u8>>, ImportError> {
    use std::io::Read;
    let mut bin = Zeroizing::new(Vec::with_capacity(armored.len()));
    pgp::armor::Dearmor::new(Cursor::new(armored))
        .read_to_end(&mut bin)
        .map_err(|e| ImportError::ParseFailed(e.to_string()))?;
    Ok(bin)
}

/// Tag and body of every packet (RFC 9580 framing). Only the framing is read
/// here; rpgp still parses everything afterwards.
fn raw_packets(bin: &[u8]) -> Result<Vec<(u8, &[u8])>, ImportError> {
    let bad = malformed;
    let mut packets = Vec::new();
    let mut rest = bin;
    while let Some(&b0) = rest.first() {
        if b0 & 0x80 == 0 {
            return Err(bad("packet header"));
        }
        let (tag, hdr, len) = if b0 & 0x40 != 0 {
            let tag = b0 & 0x3f;
            match rest.get(1).copied().ok_or_else(|| bad("packet length"))? {
                o @ 0..=191 => (tag, 2, o as usize),
                o @ 192..=223 => {
                    let o2 = *rest.get(2).ok_or_else(|| bad("packet length"))? as usize;
                    (tag, 3, ((o as usize - 192) << 8) + o2 + 192)
                }
                255 => {
                    let b = rest.get(2..6).ok_or_else(|| bad("packet length"))?;
                    (tag, 6, u32::from_be_bytes(b.try_into().unwrap()) as usize)
                }
                _ => return Err(bad("partial length in a key")),
            }
        } else {
            let tag = (b0 >> 2) & 0x0f;
            match b0 & 0x03 {
                0 => (tag, 2, *rest.get(1).ok_or_else(|| bad("packet length"))? as usize),
                1 => {
                    let b = rest.get(1..3).ok_or_else(|| bad("packet length"))?;
                    (tag, 3, u16::from_be_bytes(b.try_into().unwrap()) as usize)
                }
                2 => {
                    let b = rest.get(1..5).ok_or_else(|| bad("packet length"))?;
                    (tag, 5, u32::from_be_bytes(b.try_into().unwrap()) as usize)
                }
                _ => (tag, 1, rest.len() - 1),
            }
        };
        let body = rest.get(hdr..hdr + len).ok_or_else(|| bad("truncated packet"))?;
        rest = &rest[hdr + len..];
        packets.push((tag, body));
    }
    Ok(packets)
}

/// The ML-KEM-768 encapsulation key of every algorithm-35 key packet, exactly
/// as it appears on the wire (RFC 9980 key layout: 32-byte X25519 key, then
/// the 1184-byte ML-KEM key).
fn raw_mlkem768_eks(packets: &[(u8, &[u8])]) -> Result<Vec<Vec<u8>>, ImportError> {
    const X25519_LEN: usize = 32;
    const MLKEM768_EK_LEN: usize = 1184;
    let bad = malformed;

    let mut eks = Vec::new();
    for &(tag, body) in packets {
        if !matches!(tag, TAG_SECRET_KEY | TAG_PUBLIC_KEY | TAG_SECRET_SUBKEY | TAG_PUBLIC_SUBKEY) {
            continue;
        }
        // version(1) created(4) algorithm(1), then v5/v6 add a 4-byte
        // key-material length before the key material.
        let version = *body.first().ok_or_else(|| bad("empty key packet"))?;
        let alg = *body.get(5).ok_or_else(|| bad("short key packet"))?;
        if alg != RFC9980_MLKEM768_X25519_ALGORITHM_ID {
            continue;
        }
        let params_at = if version >= 5 { 10 } else { 6 };
        let start = params_at + X25519_LEN;
        let ek = body
            .get(start..start + MLKEM768_EK_LEN)
            .ok_or_else(|| bad("short ML-KEM key"))?;
        eks.push(ek.to_vec());
    }
    Ok(eks)
}

/// More than any real key needs, and still quick to go through.
const MAX_CHECKS: usize = 4096;

/// The signatures of the first certificate that can revoke or bind, wherever
/// they stand.
///
/// rpgp passes over some packets it cannot use, and what it passed over is
/// not in the key it returns. That must not hide anything from
/// [`check_subkey_trust`], so the packets are gone through here too:
///
/// - a signature with bytes left over is refused, whatever it says;
/// - a subkey that does not parse is refused, unless it is only cut off or of
///   a kind rpgp does not support. The signatures behind it are kept;
/// - a primary key that does not parse is refused, anywhere in the block.
///
/// The last rule makes both sides start at the same packet: rpgp takes nothing
/// but a primary key as the first packet it does not pass over. rpgp's
/// certificate then ends at the next primary key or before it, and this walk
/// goes on to that key.
///
/// Only the kinds of signature that [`check_subkey_trust`] looks at are
/// returned. It tries each of them on each ML-KEM subkey, so more than
/// [`MAX_CHECKS`] of these pairs are refused.
fn certificate_signatures(packets: &[(u8, &[u8])]) -> Result<Vec<pgp::packet::Signature>, ImportError> {
    use pgp::errors::Error;
    use pgp::packet::{Packet, PacketHeader, SignatureType, SignatureVersion};
    use pgp::types::Tag;

    let is_primary = |p: &&(u8, &[u8])| matches!(p.0, TAG_SECRET_KEY | TAG_PUBLIC_KEY);
    let Some(start) = packets.iter().position(|p| is_primary(&p)) else {
        return Ok(Vec::new()); // rpgp finds no key either
    };
    let parse = |tag: Tag, body: &[u8]| {
        let len = body.len().try_into().map_err(|_| malformed("packet length"))?;
        Ok(Packet::from_reader(PacketHeader::new_fixed(tag, len), body))
    };

    for &(tag, body) in packets.iter().filter(is_primary) {
        if parse(Tag::from(tag), body)?.is_err() {
            return Err(malformed("primary key"));
        }
    }

    let mut sigs = Vec::new();
    let mut mlkem_subkeys = 0;
    for &(tag, body) in packets[start + 1..].iter().take_while(|p| !is_primary(p)) {
        if matches!(tag, TAG_SECRET_SUBKEY | TAG_PUBLIC_SUBKEY)
            && body.get(5) == Some(&RFC9980_MLKEM768_X25519_ALGORITHM_ID)
        {
            mlkem_subkeys += 1;
        }
        match tag {
            TAG_SIGNATURE => {
                // An error here is one rpgp meets as well, and answers itself.
                let Ok(Packet::Signature(sig)) = parse(Tag::Signature, body)? else { continue };
                // rpgp marks a signature with bytes left over as one of an
                // unknown kind. Of these versions it knows every kind.
                let known = matches!(
                    sig.version(),
                    SignatureVersion::V2 | SignatureVersion::V3 | SignatureVersion::V4 | SignatureVersion::V6
                );
                if known && sig.config().is_none() {
                    return Err(malformed("bytes after a signature"));
                }
                if matches!(
                    sig.typ(),
                    Some(SignatureType::KeyRevocation | SignatureType::SubkeyRevocation | SignatureType::SubkeyBinding)
                ) {
                    sigs.push(sig);
                }
            }
            TAG_PUBLIC_SUBKEY => {
                let Err(e) = parse(Tag::PublicSubkey, body)? else { continue };
                let cause = match &e {
                    Error::InvalidPublicSubkey { source } => source,
                    other => other,
                };
                let harmless = match cause {
                    Error::PacketIncomplete { .. } => true,
                    Error::InvalidPacketContent { source } => {
                        matches!(**source, Error::Unsupported { .. } | Error::EllipticCurve { .. })
                    }
                    _ => false,
                };
                if !harmless {
                    return Err(ImportError::ParseFailed(e.to_string()));
                }
            }
            _ => {}
        }
    }
    if sigs.len() * mlkem_subkeys > MAX_CHECKS {
        return Err(malformed("too many signatures"));
    }
    Ok(sigs)
}

fn extract_ek(params: &PublicParams) -> Result<Vec<u8>, ImportError> {
    match params {
        // See derive_ek_from_seed's doc comment for why this goes through
        // Serialize + a slice rather than `p.ml_kem_key.as_bytes()`.
        PublicParams::MlKem768X25519(p) => {
            let wire = p
                .to_bytes()
                .map_err(|e| ImportError::ParseFailed(format!("failed to encode ek: {e}")))?;
            let ek = wire[32..].to_vec();
            check_imported_ek(MlKemLevel::MlKem768, &ek)?;
            Ok(ek)
        }
        _ => Err(ImportError::WrongAlg(
            "algorithm 35 declared but the key material is not ML-KEM-768+X25519 shaped"
                .into(),
        )),
    }
}

fn extract_secret(params: &SecretParams) -> Result<MlKemSecretMaterial, ImportError> {
    match params {
        SecretParams::Encrypted(_) => Err(ImportError::Protected),
        SecretParams::Plain(PlainSecretParams::MlKem768X25519(key)) => {
            let (_x25519, d_and_z) = key.as_bytes();
            Ok(MlKemSecretMaterial::Seed(Zeroizing::new(*d_and_z)))
        }
        SecretParams::Plain(_) => Err(ImportError::WrongAlg(
            "algorithm 35 declared but the secret key material is not \
             ML-KEM-768+X25519 shaped"
                .into(),
        )),
    }
}

fn primary_uid_of(details: &pgp::composed::SignedKeyDetails) -> Option<String> {
    details
        .users
        .first()
        .and_then(|u| u.id.as_str())
        .map(str::to_string)
}

/// See the module docs ("Before an OpenPGP ML-KEM subkey is used"). The
/// primary key's own revocations are checked here too, since revoking the
/// primary revokes every subkey under it.
///
/// `sigs` are the subkey's own signatures: only one of them can bind it.
/// `all_sigs` are the ones of the whole certificate that matter here ([`certificate_signatures`]):
/// a revocation or a newer, expired binding counts wherever it stands, for
/// what a signature covers is in the signature, not in its place.
fn check_subkey_trust<P, K>(
    primary: &P,
    details: &pgp::composed::SignedKeyDetails,
    subkey: &K,
    sigs: &[pgp::packet::Signature],
    all_sigs: &[pgp::packet::Signature],
) -> Result<(), ImportError>
where
    P: pgp::types::VerifyingKey + pgp::ser::Serialize + pgp::types::KeyDetails,
    K: pgp::types::KeyDetails + pgp::ser::Serialize,
{
    use pgp::packet::SignatureType;

    if details
        .revocation_signatures
        .iter()
        .chain(all_sigs)
        .any(|sig| sig.typ() == Some(SignatureType::KeyRevocation) && sig.verify_key(primary).is_ok())
    {
        return Err(ImportError::Untrusted("the whole key has been revoked by its owner".into()));
    }

    // Signatures that are forged, corrupted, or made by some other primary
    // key do not verify, and say nothing.
    let verifies = |sig: &&pgp::packet::Signature| sig.verify_subkey_binding(primary, subkey).is_ok();
    let own: Vec<_> = sigs.iter().filter(verifies).collect();
    let anywhere: Vec<_> = all_sigs.iter().filter(verifies).collect();
    if own.iter().chain(&anywhere).any(|sig| sig.typ() == Some(SignatureType::SubkeyRevocation)) {
        return Err(ImportError::Untrusted("the subkey has been revoked by its owner".into()));
    }

    let binding = newest_binding(&own).ok_or_else(|| {
        ImportError::Untrusted("the subkey has no valid binding signature from the primary key".into())
    })?;

    let created = u64::from(subkey.created_at().as_secs());
    if std::iter::once(binding).chain(newest_binding(&anywhere)).any(|sig| has_expired(sig, created)) {
        return Err(ImportError::Untrusted("the subkey has expired".into()));
    }
    Ok(())
}

/// The first one of the newest, should several have the same time.
fn newest_binding<'a>(sigs: &[&'a pgp::packet::Signature]) -> Option<&'a pgp::packet::Signature> {
    use pgp::packet::SignatureType;
    sigs.iter()
        .rev()
        .copied()
        .filter(|sig| sig.typ() == Some(SignatureType::SubkeyBinding))
        .max_by_key(|sig| sig.created().map(|t| t.as_secs()))
}

/// Whether any key expiry in `binding` has passed. A signature should hold one
/// at most, and implementations differ in which of several they take: so one
/// that has passed is enough.
fn has_expired(binding: &pgp::packet::Signature, key_created: u64) -> bool {
    use pgp::packet::SubpacketData;
    let now = u64::from(pgp::types::Timestamp::now().as_secs());
    binding.config().into_iter().flat_map(|c| c.hashed_subpackets()).any(|p| match &p.data {
        SubpacketData::KeyExpirationTime(valid_for) => {
            valid_for.as_secs().is_some_and(|secs| now >= key_created + u64::from(secs))
        }
        _ => false,
    })
}

/// An ML-KEM PRIMARY key can't sign, so nothing on the certificate can
/// have been signed by its owner; RFC 9980 only puts ML-KEM in subkeys.
fn primary_mlkem_untrusted() -> ImportError {
    ImportError::Untrusted(
        "its ML-KEM key is the primary key, which can't sign, so nothing on it is signed by the owner"
            .into(),
    )
}

fn import_from_public(
    pk: &SignedPublicKey,
    all_sigs: &[pgp::packet::Signature],
) -> Result<ImportedMlKem, ImportError> {
    let mut saw_librepgp_kyber = false;
    let mut first_untrusted: Option<ImportError> = None;

    for sub in &pk.public_subkeys {
        let alg: u8 = sub.algorithm().into();
        if alg == RFC9980_MLKEM768_X25519_ALGORITHM_ID {
            // A revoked, expired or unbound ML-KEM subkey is skipped, not
            // fatal: the certificate may carry a valid one after it.
            if let Err(e) = check_subkey_trust(&pk.primary_key, &pk.details, &sub.key, &sub.signatures, all_sigs) {
                first_untrusted.get_or_insert(e);
                continue;
            }
            let ek = extract_ek(sub.public_params())?;
            return Ok(ImportedMlKem {
                ek,
                secret: None,
                source: ImportSource::OpenPgp {
                    fingerprint: pk.fingerprint().to_string(),
                    primary_uid: primary_uid_of(&pk.details),
                },
                alg: MlKemLevel::MlKem768,
            });
        }
        if alg == LIBREPGP_KYBER_ALGORITHM_ID {
            saw_librepgp_kyber = true;
        }
    }

    let alg: u8 = pk.algorithm().into();
    if alg == RFC9980_MLKEM768_X25519_ALGORITHM_ID {
        return Err(primary_mlkem_untrusted());
    }
    if alg == LIBREPGP_KYBER_ALGORITHM_ID {
        saw_librepgp_kyber = true;
    }

    if let Some(e) = first_untrusted {
        return Err(e);
    }
    if saw_librepgp_kyber {
        Err(ImportError::LibrePgpKyber)
    } else {
        Err(ImportError::NoPqcKey)
    }
}

fn import_from_secret(
    sk: &SignedSecretKey,
    all_sigs: &[pgp::packet::Signature],
) -> Result<ImportedMlKem, ImportError> {
    let mut saw_librepgp_kyber = false;
    let mut first_untrusted: Option<ImportError> = None;

    for sub in &sk.secret_subkeys {
        let alg: u8 = sub.algorithm().into();
        if alg == RFC9980_MLKEM768_X25519_ALGORITHM_ID {
            // Skipped, not fatal: see `import_from_public`.
            if let Err(e) = check_subkey_trust(
                sk.primary_key.public_key(),
                &sk.details,
                sub.key.public_key(),
                &sub.signatures,
                all_sigs,
            ) {
                first_untrusted.get_or_insert(e);
                continue;
            }
            let ek = extract_ek(sub.public_params())?;
            let secret = extract_secret(sub.secret_params())?;
            return Ok(ImportedMlKem {
                ek,
                secret: Some(secret),
                source: ImportSource::OpenPgp {
                    fingerprint: sk.fingerprint().to_string(),
                    primary_uid: primary_uid_of(&sk.details),
                },
                alg: MlKemLevel::MlKem768,
            });
        }
        if alg == LIBREPGP_KYBER_ALGORITHM_ID {
            saw_librepgp_kyber = true;
        }
    }

    let alg: u8 = sk.algorithm().into();
    if alg == RFC9980_MLKEM768_X25519_ALGORITHM_ID {
        return Err(primary_mlkem_untrusted());
    }
    if alg == LIBREPGP_KYBER_ALGORITHM_ID {
        saw_librepgp_kyber = true;
    }

    if let Some(e) = first_untrusted {
        return Err(e);
    }
    if saw_librepgp_kyber {
        Err(ImportError::LibrePgpKyber)
    } else {
        Err(ImportError::NoPqcKey)
    }
}

// ---------------------------------------------------------------------------
// Test-only helpers (fixture construction)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod native_armor_test_support {
    //! Builds graffito-native armor text for tests. Not part of the public
    //! API — production code only ever needs to PARSE this format.

    use super::*;

    pub fn wrap64(s: &str) -> String {
        s.as_bytes()
            .chunks(64)
            .map(|c| std::str::from_utf8(c).unwrap())
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub fn armor_native_private(level: MlKemLevel, seed: &[u8; 64]) -> String {
        let mut raw = vec![NATIVE_FORMAT_VERSION, native_id(level)];
        raw.extend_from_slice(seed);
        format!(
            "{NATIVE_PRIV_BEGIN}\n{}\n{NATIVE_PRIV_END}\n",
            wrap64(&BASE64.encode(raw))
        )
    }

    pub fn armor_native_public(level: MlKemLevel, ek: &[u8]) -> String {
        let mut raw = vec![NATIVE_FORMAT_VERSION, native_id(level)];
        raw.extend_from_slice(ek);
        format!(
            "{NATIVE_PUB_BEGIN}\n{}\n{NATIVE_PUB_END}\n",
            wrap64(&BASE64.encode(raw))
        )
    }

    fn native_id(level: MlKemLevel) -> u8 {
        match level {
            MlKemLevel::MlKem512 => 0x01,
            MlKemLevel::MlKem768 => 0x02,
            MlKemLevel::MlKem1024 => 0x03,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::native_armor_test_support::*;
    use super::*;

    // -----------------------------------------------------------------
    // Native armor: round-trip
    // -----------------------------------------------------------------

    #[test]
    fn native_public_round_trips_all_levels() {
        for (level, len) in [
            (MlKemLevel::MlKem512, 800),
            (MlKemLevel::MlKem768, 1184),
            (MlKemLevel::MlKem1024, 1568),
        ] {
            // A real keygen-produced ek: the old `i % 256` byte pattern was
            // not a valid FIPS 203 key (coefficients >= q) and is now
            // rejected by the modulus check, as it should be.
            let ek = notes_core::pq::MlKemKeypair::from_seed(to_pq_alg(level), &[0x5Au8; 64])
                .ek()
                .to_vec();
            assert_eq!(ek.len(), len);
            let armored = armor_native_public(level, &ek);
            let imported = parse_mlkem_key(&armored).unwrap();
            assert_eq!(imported.alg, level);
            assert_eq!(imported.ek, ek);
            assert_eq!(imported.secret, None);
            assert_eq!(imported.source, ImportSource::GraffitoNative);
        }
    }

    #[test]
    fn native_private_round_trips_all_levels() {
        for level in [MlKemLevel::MlKem512, MlKemLevel::MlKem768, MlKemLevel::MlKem1024] {
            let mut seed = [0u8; 64];
            for (i, b) in seed.iter_mut().enumerate() {
                *b = (i * 7 + 3) as u8;
            }
            let armored = armor_native_private(level, &seed);
            let imported = parse_mlkem_key(&armored).unwrap();
            assert_eq!(imported.alg, level);
            assert_eq!(imported.ek.len(), level.ek_len());
            assert_eq!(
                imported.secret,
                Some(MlKemSecretMaterial::Seed(Zeroizing::new(seed)))
            );

            // The derived ek must match a fresh, independent derivation.
            let ek_again = derive_ek_from_seed(level, &seed).unwrap();
            assert_eq!(imported.ek, ek_again);
        }
    }

    fn wipes<T: zeroize::ZeroizeOnDrop>(_: &T) {}

    /// Both payloads are held in wipe-on-drop buffers: this does not compile
    /// when either is a plain array or `Vec`.
    #[test]
    fn mlkem_secret_material_wipes_on_drop() {
        let armored = armor_native_private(MlKemLevel::MlKem768, &[0x42u8; 64]);
        for m in [
            parse_mlkem_key(&armored).unwrap().secret.unwrap(),
            MlKemSecretMaterial::Expanded(Zeroizing::new(vec![7u8; 2400])),
        ] {
            match &m {
                MlKemSecretMaterial::Seed(s) => {
                    wipes(s);
                    assert_eq!(s[..], [0x42u8; 64]);
                }
                MlKemSecretMaterial::Expanded(e) => {
                    wipes(e);
                    assert_eq!(e[..], [7u8; 2400]);
                }
            }
        }
    }

    /// `Debug` of the secret, and of the import that holds it, prints none of
    /// its bytes; the public key still prints.
    #[test]
    fn debug_of_mlkem_secret_is_redacted() {
        let imported = |secret| ImportedMlKem {
            ek: vec![9, 8],
            secret: Some(secret),
            source: ImportSource::GraffitoNative,
            alg: MlKemLevel::MlKem768,
        };
        for (secret, want) in [
            (MlKemSecretMaterial::Seed(Zeroizing::new([0x42u8; 64])), "Seed(<redacted>)"),
            (MlKemSecretMaterial::Expanded(Zeroizing::new(vec![0x42u8; 64])), "Expanded(<redacted>)"),
        ] {
            assert_eq!(format!("{secret:?}"), want);
            assert_eq!(format!("{secret:#?}"), want);
            let whole = imported(secret);
            assert_eq!(
                format!("{whole:?}"),
                format!("ImportedMlKem {{ ek: [9, 8], secret: Some({want}), source: GraffitoNative, alg: MlKem768 }}")
            );
            assert!(!format!("{whole:#?}").contains("66"), "0x42 printed: {whole:#?}");
        }
    }

    /// The decoded armor body is wiped on drop and its buffer never grew (a
    /// growth would free an unwiped part of the seed).
    #[test]
    fn native_body_decodes_into_one_wiped_buffer() {
        let armored = armor_native_private(MlKemLevel::MlKem768, &[0x42u8; 64]);
        let body = armored.strip_prefix(NATIVE_PRIV_BEGIN).unwrap().trim_end().strip_suffix(NATIVE_PRIV_END).unwrap();
        let raw = decode_native_body(body).unwrap();
        wipes(&raw);
        assert_eq!(raw[..2], [NATIVE_FORMAT_VERSION, 0x02]);
        assert_eq!(raw[2..], [0x42u8; 64]);
        let b64_len = body.chars().filter(|c| !c.is_whitespace()).count();
        let want = Vec::<u8>::with_capacity(base64::decoded_len_estimate(b64_len)).capacity();
        assert_eq!(raw.capacity(), want, "the decode buffer was reallocated");
    }

    #[test]
    fn native_private_512_now_expands_via_notes_core_pq() {
        // Superseded test (was `native_private_512_reports_the_real_gap_
        // instead_of_faking_it`): level 512 used to have no rpgp composite
        // to expand through, so `parse_mlkem_key` reported that gap loudly
        // (`ImportError::WrongAlg`) rather than fake bytes. Now that
        // `derive_ek_from_seed` delegates to notes-core's `pq` module for
        // every level, 512 imports exactly like 768/1024 — this asserts
        // the gap is genuinely closed, not just that the old error is
        // gone, by cross-checking against notes-core directly.
        let seed = [0x42u8; 64];
        let armored = armor_native_private(MlKemLevel::MlKem512, &seed);
        let imported = parse_mlkem_key(&armored).unwrap();
        assert_eq!(imported.alg, MlKemLevel::MlKem512);
        assert_eq!(imported.ek.len(), MlKemLevel::MlKem512.ek_len());
        let expected =
            notes_core::pq::MlKemKeypair::from_seed(notes_core::pq::MlKemAlg::MlKem512, &seed);
        assert_eq!(imported.ek, expected.ek());
    }

    /// FIPS 203 §7.2: an ek whose 12-bit coefficients aren't reduced mod q
    /// is malformed and must never be accepted as a contact's key.
    /// The same check for an OpenPGP certificate: rpgp would quietly
    /// reduce the bad coefficient, so the check must run on the raw bytes.
    #[test]
    fn openpgp_cert_with_non_canonical_ek_is_rejected() {
        let key = generate_pqc_hybrid("Hal", "hal@example.com", None);
        let good = parse_mlkem_key(&armor_public(&key.to_public_key())).unwrap().ek;
        for secret in [false, true] {
            let mut bin = if secret {
                key.to_bytes().unwrap()
            } else {
                key.to_public_key().to_bytes().unwrap()
            };
            let at = bin
                .windows(good.len())
                .position(|w| w == &good[..])
                .expect("the ek appears verbatim in the serialized key");
            // First coefficient := 0xFFF (>= q = 3329): same key mod q.
            bin[at] = 0xff;
            bin[at + 1] |= 0x0f;
            let block = if secret {
                pgp::armor::BlockType::PrivateKey
            } else {
                pgp::armor::BlockType::PublicKey
            };
            let mut out = Vec::new();
            pgp::armor::write(&RawBytes(bin), block, &mut out, None, true).unwrap();
            let err = parse_mlkem_key(&String::from_utf8(out).unwrap()).unwrap_err();
            assert!(
                matches!(&err, ImportError::WrongAlg(m) if m.contains("FIPS 203")),
                "secret={secret}: got {err:?}"
            );
        }
    }

    #[test]
    fn openpgp_raw_ek_matches_what_rpgp_extracts() {
        let key = generate_pqc_hybrid("Ivy", "ivy@example.com", None);
        for armored in [armor_public(&key.to_public_key()), armor_secret(&key)] {
            let bin = dearmored(armored.as_bytes()).unwrap();
            let raw = raw_mlkem768_eks(&raw_packets(&bin).unwrap()).unwrap();
            assert_eq!(raw.len(), 1);
            assert_eq!(raw[0], parse_mlkem_key(&armored).unwrap().ek);
        }
    }

    #[test]
    fn native_public_rejects_non_canonical_ek() {
        let kp = notes_core::pq::MlKemKeypair::from_seed(notes_core::pq::MlKemAlg::MlKem768, &[3u8; 64]);
        let mut ek = kp.ek().to_vec();
        ek[0] = 0xFF;
        ek[1] |= 0x0F; // first coefficient = 0xFFF >= q
        let armored = armor_native_public(MlKemLevel::MlKem768, &ek);
        let err = parse_mlkem_key(&armored).unwrap_err();
        assert!(matches!(err, ImportError::WrongAlg(_)), "got {err:?}");
    }

    #[test]
    fn native_rejects_wrong_end_label() {
        let ek = vec![0u8; 1184];
        let mut armored = armor_native_public(MlKemLevel::MlKem768, &ek);
        armored = armored.replace(NATIVE_PUB_END, NATIVE_PRIV_END);
        let err = parse_mlkem_key(&armored).unwrap_err();
        assert!(matches!(err, ImportError::ParseFailed(_)));
    }

    #[test]
    fn native_rejects_bad_version_byte() {
        let mut raw = vec![0x02u8, 0x02]; // wrong version (0x02, not 0x01)
        raw.extend_from_slice(&[0u8; 1184]);
        let armored = format!(
            "{NATIVE_PUB_BEGIN}\n{}\n{NATIVE_PUB_END}\n",
            wrap64(&BASE64.encode(raw))
        );
        let err = parse_mlkem_key(&armored).unwrap_err();
        assert!(matches!(err, ImportError::ParseFailed(_)));
    }

    #[test]
    fn native_rejects_wrong_payload_length() {
        let ek_too_short = vec![0u8; 1183]; // one byte short of 768's 1184
        let armored = armor_native_public(MlKemLevel::MlKem768, &ek_too_short);
        let err = parse_mlkem_key(&armored).unwrap_err();
        assert!(matches!(err, ImportError::ParseFailed(_)));

        let mut raw = vec![NATIVE_FORMAT_VERSION, 0x02];
        raw.extend_from_slice(&[0u8; 63]); // one byte short of the 64-byte seed
        let armored = format!(
            "{NATIVE_PRIV_BEGIN}\n{}\n{NATIVE_PRIV_END}\n",
            wrap64(&BASE64.encode(raw))
        );
        let err = parse_mlkem_key(&armored).unwrap_err();
        assert!(matches!(err, ImportError::ParseFailed(_)));
    }

    #[test]
    fn native_rejects_unrecognized_level_id() {
        let mut raw = vec![NATIVE_FORMAT_VERSION, 0x09]; // no such level
        raw.extend_from_slice(&[0u8; 64]);
        let armored = format!(
            "{NATIVE_PRIV_BEGIN}\n{}\n{NATIVE_PRIV_END}\n",
            wrap64(&BASE64.encode(raw))
        );
        let err = parse_mlkem_key(&armored).unwrap_err();
        assert!(matches!(err, ImportError::WrongAlg(_)));
    }

    #[test]
    fn totally_unrecognized_input_is_not_pgp() {
        assert_eq!(parse_mlkem_key("hello world").unwrap_err(), ImportError::NotPgp);
        assert_eq!(parse_mlkem_key("").unwrap_err(), ImportError::NotPgp);
    }

    // -----------------------------------------------------------------
    // OpenPGP: fixture generation (mirrors pgp-core's generate_pqc_hybrid)
    // -----------------------------------------------------------------

    fn generate_pqc_hybrid(
        name: &str,
        email: &str,
        passphrase: Option<&str>,
    ) -> SignedSecretKey {
        use pgp::composed::{KeyType, SecretKeyParamsBuilder, SubkeyParamsBuilder};
        use pgp::composed::EncryptionCaps;

        let mut subkey = SubkeyParamsBuilder::default();
        subkey
            .key_type(KeyType::MlKem768X25519)
            .can_encrypt(EncryptionCaps::All);
        if let Some(pw) = passphrase {
            subkey.passphrase(Some(pw.to_string()));
        }
        let subkey = subkey.build().unwrap();

        let mut params = SecretKeyParamsBuilder::default();
        params
            .key_type(KeyType::Ed25519Legacy)
            .can_certify(true)
            .can_sign(true)
            .primary_user_id(format!("{name} <{email}>"))
            .subkeys(vec![subkey]);
        if let Some(pw) = passphrase {
            params.passphrase(Some(pw.to_string()));
        }
        let params = params.build().unwrap();

        let key = params.generate(&mut rand::rng()).unwrap();
        key.verify_bindings().unwrap();
        key
    }

    fn generate_classical_only(name: &str, email: &str) -> SignedSecretKey {
        use pgp::composed::{KeyType, SecretKeyParamsBuilder, SubkeyParamsBuilder};
        use pgp::composed::EncryptionCaps;

        let mut subkey = SubkeyParamsBuilder::default();
        subkey
            .key_type(KeyType::X25519)
            .can_encrypt(EncryptionCaps::All);
        let subkey = subkey.build().unwrap();

        let mut params = SecretKeyParamsBuilder::default();
        params
            .key_type(KeyType::Ed25519Legacy)
            .can_certify(true)
            .can_sign(true)
            .primary_user_id(format!("{name} <{email}>"))
            .subkeys(vec![subkey]);
        let params = params.build().unwrap();

        let key = params.generate(&mut rand::rng()).unwrap();
        key.verify_bindings().unwrap();
        key
    }

    fn armor_secret(key: &SignedSecretKey) -> String {
        use pgp::composed::ArmorOptions;
        key.to_armored_string(ArmorOptions::default()).unwrap()
    }

    fn armor_public(key: &pgp::composed::SignedPublicKey) -> String {
        use pgp::composed::ArmorOptions;
        key.to_armored_string(ArmorOptions::default()).unwrap()
    }

    // -----------------------------------------------------------------
    // Core evidence: extracted ek/secret really encapsulate/decapsulate
    // together, cross-checked against the standalone `ml-kem` crate.
    // -----------------------------------------------------------------

    #[test]
    fn openpgp_secret_key_extraction_round_trips_through_ml_kem() {
        use ml_kem::{Decapsulate, Encapsulate, EncapsulationKey, FromSeed, KeyExport, MlKem768};

        let key = generate_pqc_hybrid("Alice", "alice@example.com", None);
        let expected_fingerprint = key.fingerprint().to_string();
        let armored = armor_secret(&key);

        let imported = parse_mlkem_key(&armored).unwrap();
        assert_eq!(imported.alg, MlKemLevel::MlKem768);
        assert_eq!(imported.ek.len(), 1184);
        let ImportSource::OpenPgp {
            fingerprint,
            primary_uid,
        } = imported.source.clone()
        else {
            panic!("expected an OpenPgp source");
        };
        assert_eq!(fingerprint, expected_fingerprint);
        assert_eq!(primary_uid.as_deref(), Some("Alice <alice@example.com>"));

        let Some(MlKemSecretMaterial::Seed(seed)) = imported.secret else {
            panic!("expected Seed secret material (see module docs: rpgp never expands)");
        };

        // Re-expand the secret side independently via the standalone
        // ml-kem crate (dev-dep only) to prove the extracted ek/seed are a
        // genuine matching keypair, not just correctly-shaped bytes.
        let (dk, ek_from_seed) = MlKem768::from_seed(&(*seed).into());
        assert_eq!(ek_from_seed.to_bytes().as_slice(), imported.ek.as_slice());

        let ek_arr: [u8; 1184] = imported.ek.as_slice().try_into().unwrap();
        let ek_typed = EncapsulationKey::<MlKem768>::new(&ek_arr.into()).unwrap();
        let (ciphertext, shared_secret_enc) = ek_typed.encapsulate_with_rng(&mut rand::rng());
        let shared_secret_dec = dk.decapsulate(&ciphertext);
        assert_eq!(shared_secret_enc, shared_secret_dec);
    }

    #[test]
    fn openpgp_public_only_cert_has_no_secret() {
        let key = generate_pqc_hybrid("Bob", "bob@example.com", None);
        let public = key.to_public_key();
        let armored = armor_public(&public);

        let imported = parse_mlkem_key(&armored).unwrap();
        assert_eq!(imported.alg, MlKemLevel::MlKem768);
        assert_eq!(imported.ek.len(), 1184);
        assert_eq!(imported.secret, None);
        assert!(matches!(imported.source, ImportSource::OpenPgp { .. }));
    }

    #[test]
    fn openpgp_classical_only_key_is_no_pqc_key() {
        let key = generate_classical_only("Carol", "carol@example.com");
        let armored = armor_secret(&key);
        let err = parse_mlkem_key(&armored).unwrap_err();
        assert_eq!(err, ImportError::NoPqcKey);
    }

    #[test]
    fn openpgp_passphrase_protected_secret_is_protected() {
        let key = generate_pqc_hybrid("Dave", "dave@example.com", Some("hunter2"));
        let armored = armor_secret(&key);
        let err = parse_mlkem_key(&armored).unwrap_err();
        assert_eq!(err, ImportError::Protected);
    }

    // -----------------------------------------------------------------
    // LibrePGP algorithm-8 detection
    // -----------------------------------------------------------------
    //
    // A full, self-signed TPK with an algorithm-8 subkey can't be built
    // through rpgp's `SubkeyParamsBuilder` (algorithm 8 has no KeyType
    // variant — rpgp doesn't implement LibrePGP's Kyber at all) or hand-
    // crafted without re-implementing OpenPGP signature packets from
    // scratch. What CAN be done, and is done here: hand-build a real
    // single-packet "certificate" (a lone Public-Key packet, version 4,
    // algorithm id 8, opaque key material) via rpgp's own packet types
    // (`PubKeyInner::new` + `PacketTrait::to_writer_with_header`), armor
    // it with rpgp's own `armor::write`, and feed that through the SAME
    // `parse_mlkem_key` entry point real input goes through.
    // `SignedPublicKeyParser` tolerates zero User IDs / signatures / subkeys
    // (see `composed/signed_key/key_parser.rs`), so this is a valid
    // (if minimal) OpenPGP TPK, not a synthetic shortcut — the detection
    // is exercised through real rpgp parsing, algorithm 8 included.

    struct RawBytes(Vec<u8>);
    impl pgp::ser::Serialize for RawBytes {
        fn to_writer<W: std::io::Write>(&self, writer: &mut W) -> pgp::errors::Result<()> {
            writer.write_all(&self.0)?;
            Ok(())
        }
        fn write_len(&self) -> usize {
            self.0.len()
        }
    }

    fn librepgp_kyber_public_key_armor() -> String {
        use pgp::armor::{self, BlockType};
        use pgp::crypto::public_key::PublicKeyAlgorithm;
        use pgp::packet::{PacketTrait, PublicKey as PgpPublicKey};
        use pgp::types::{KeyVersion, Timestamp};

        let params = PublicParams::Unknown {
            data: pgp::bytes::Bytes::from(vec![0xAAu8; 64]),
        };
        let key = PgpPublicKey::from_inner(
            pgp::packet::PubKeyInner::new(
                KeyVersion::V4,
                PublicKeyAlgorithm::Unknown(LIBREPGP_KYBER_ALGORITHM_ID),
                Timestamp::from_secs(1_700_000_000),
                None,
                params,
            )
            .unwrap(),
        )
        .unwrap();

        let mut framed = Vec::new();
        key.to_writer_with_header(&mut framed).unwrap();

        let mut out = Vec::new();
        armor::write(&RawBytes(framed), BlockType::PublicKey, &mut out, None, true).unwrap();
        String::from_utf8(out).unwrap()
    }

    // -----------------------------------------------------------------
    // Subkey trust: binding signature, revocation, expiry
    // -----------------------------------------------------------------

    /// Sign a fresh signature of `typ` from `key`'s primary over its
    /// ML-KEM subkey (subkey 0), with `extra` hashed subpackets.
    fn sign_over_mlkem_subkey(
        key: &SignedSecretKey,
        typ: pgp::packet::SignatureType,
        extra: Vec<pgp::packet::Subpacket>,
    ) -> pgp::packet::Signature {
        sign_over_subkey(key, key.secret_subkeys[0].key.public_key(), typ, extra)
    }

    /// Like [`sign_over_mlkem_subkey`], over any `subkey`.
    fn sign_over_subkey(
        key: &SignedSecretKey,
        subkey: &pgp::packet::PublicSubkey,
        typ: pgp::packet::SignatureType,
        extra: Vec<pgp::packet::Subpacket>,
    ) -> pgp::packet::Signature {
        use pgp::crypto::hash::HashAlgorithm;
        use pgp::packet::{SignatureConfig, Subpacket, SubpacketData};
        use pgp::types::{Password, Timestamp};

        let primary_pub = key.primary_key.public_key();
        let mut cfg = SignatureConfig::v4(typ, primary_pub.algorithm(), HashAlgorithm::Sha256);
        cfg.hashed_subpackets = vec![
            Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::now())).unwrap(),
            Subpacket::regular(SubpacketData::IssuerFingerprint(primary_pub.fingerprint())).unwrap(),
        ];
        cfg.hashed_subpackets.extend(extra);
        cfg.sign_subkey_binding(&key.primary_key, primary_pub, &Password::empty(), subkey)
            .unwrap()
    }

    fn public_of(key: &SignedSecretKey) -> pgp::composed::SignedPublicKey {
        key.to_public_key()
    }

    #[test]
    fn subkey_without_binding_signature_is_rejected() {
        let key = generate_pqc_hybrid("Bob", "bob@example.com", None);
        let mut pk = public_of(&key);
        pk.public_subkeys[0].signatures.clear();
        // rpgp may already drop an unbound subkey while parsing (NoPqcKey);
        // either way the key must not be accepted.
        let err = parse_mlkem_key(&armor_public(&pk)).unwrap_err();
        assert!(
            matches!(err, ImportError::Untrusted(_) | ImportError::NoPqcKey),
            "got {err:?}"
        );
    }

    #[test]
    fn subkey_bound_by_a_different_primary_is_rejected() {
        // Mallory grafts Bob's ML-KEM subkey under Alice's certificate,
        // keeping Bob's (valid, but for Bob's primary) binding signature.
        let alice = public_of(&generate_pqc_hybrid("Alice", "alice@example.com", None));
        let bob = public_of(&generate_pqc_hybrid("Bob", "bob@example.com", None));
        let mut grafted = alice.clone();
        grafted.public_subkeys = bob.public_subkeys.clone();
        let err = parse_mlkem_key(&armor_public(&grafted)).unwrap_err();
        assert!(matches!(err, ImportError::Untrusted(_)), "got {err:?}");
    }

    #[test]
    fn revoked_subkey_is_rejected() {
        let mut key = generate_pqc_hybrid("Carol", "carol@example.com", None);
        let rev = sign_over_mlkem_subkey(&key, pgp::packet::SignatureType::SubkeyRevocation, vec![]);
        key.secret_subkeys[0].signatures.push(rev);
        for armored in [armor_secret(&key), armor_public(&public_of(&key))] {
            let err = parse_mlkem_key(&armored).unwrap_err();
            assert!(matches!(err, ImportError::Untrusted(_)), "got {err:?}");
        }
    }

    #[test]
    fn expired_subkey_is_rejected() {
        use pgp::packet::{KeyFlags, Subpacket, SubpacketData};
        let mut key = generate_pqc_hybrid("Dave", "dave@example.com", None);
        let mut flags = KeyFlags::default();
        flags.set_encrypt_comms(true);
        flags.set_encrypt_storage(true);
        // Expires 1 second after the subkey's creation: already past.
        let binding = sign_over_mlkem_subkey(
            &key,
            pgp::packet::SignatureType::SubkeyBinding,
            vec![
                Subpacket::regular(SubpacketData::KeyFlags(flags)).unwrap(),
                Subpacket::regular(SubpacketData::KeyExpirationTime(pgp::types::ExpirationDuration::from_secs(
                    std::num::NonZero::<u32>::MIN,
                )))
                    .unwrap(),
            ],
        );
        key.secret_subkeys[0].signatures = vec![binding];
        std::thread::sleep(std::time::Duration::from_millis(2100));
        let err = parse_mlkem_key(&armor_public(&public_of(&key))).unwrap_err();
        assert!(matches!(err, ImportError::Untrusted(_)), "got {err:?}");
    }

    /// A certificate whose first ML-KEM subkey was revoked (or never
    /// properly bound) and that carries a valid replacement after it must
    /// import the replacement, not refuse the whole key.
    #[test]
    fn a_bad_subkey_before_a_valid_one_is_skipped() {
        use pgp::packet::{KeyFlags, SignatureType, Subpacket, SubpacketData};
        for revoke_first in [true, false] {
            let mut key = generate_pqc_hybrid("Gina", "gina@example.com", None);
            if revoke_first {
                let rev = sign_over_mlkem_subkey(&key, SignatureType::SubkeyRevocation, vec![]);
                key.secret_subkeys[0].signatures.push(rev);
            } else {
                key.secret_subkeys[0].signatures.clear();
            }
            // A second ML-KEM subkey, freshly bound by Gina's primary.
            let donor = generate_pqc_hybrid("Donor", "donor@example.com", None);
            let mut replacement = donor.secret_subkeys[0].clone();
            let mut flags = KeyFlags::default();
            flags.set_encrypt_comms(true);
            flags.set_encrypt_storage(true);
            let binding = sign_over_subkey(
                &key,
                replacement.key.public_key(),
                SignatureType::SubkeyBinding,
                vec![Subpacket::regular(SubpacketData::KeyFlags(flags)).unwrap()],
            );
            replacement.signatures = vec![binding];
            let want_ek = extract_ek(replacement.public_params()).unwrap();
            key.secret_subkeys.push(replacement);

            for armored in [armor_secret(&key), armor_public(&public_of(&key))] {
                let got = parse_mlkem_key(&armored)
                    .unwrap_or_else(|e| panic!("revoke_first={revoke_first}: {e:?}"));
                assert_eq!(got.ek, want_ek, "must import the valid second subkey");
            }
        }
    }

    #[test]
    fn properly_bound_subkey_is_still_accepted() {
        let key = generate_pqc_hybrid("Erin", "erin@example.com", None);
        assert!(parse_mlkem_key(&armor_public(&public_of(&key))).is_ok());
        assert!(parse_mlkem_key(&armor_secret(&key)).is_ok());
    }

    #[test]
    fn librepgp_kyber_algorithm_id_is_detected_via_real_rpgp_parsing() {
        let armored = librepgp_kyber_public_key_armor();
        let err = parse_mlkem_key(&armored).unwrap_err();
        assert_eq!(err, ImportError::LibrePgpKyber);
    }

    /// Fallback per the task spec: also pin the raw detection directly on
    /// the algorithm id, independent of the packet-construction path above.
    #[test]
    fn librepgp_kyber_algorithm_id_mapping_is_pinned() {
        assert_eq!(LIBREPGP_KYBER_ALGORITHM_ID, 8);
        assert_eq!(RFC9980_MLKEM768_X25519_ALGORITHM_ID, 35);
        assert_ne!(LIBREPGP_KYBER_ALGORITHM_ID, RFC9980_MLKEM768_X25519_ALGORITHM_ID);
    }

    // -----------------------------------------------------------------
    // Malformed-input handling
    // -----------------------------------------------------------------

    #[test]
    fn garbage_pgp_armor_is_parse_failed_not_a_panic() {
        let armored = "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\nnotbase64!!!\n-----END PGP PUBLIC KEY BLOCK-----\n";
        let err = parse_mlkem_key(armored).unwrap_err();
        assert!(matches!(err, ImportError::ParseFailed(_)));
    }

    // -----------------------------------------------------------------
    // Cross-implementation parity (Unit 6, load-bearing): the ORIGINAL
    // rpgp-composite ek expansion `derive_ek_from_seed` used before it was
    // switched to delegate to notes-core's `pq` module (Unit 5), kept
    // alive HERE — test-only, an independent implementation, never called
    // from production code again — vs. `notes_core::pq::MlKemKeypair::
    // from_seed` for the SAME 64-byte seed. There is no rpgp composite for
    // ML-KEM-512 (RFC 9980 doesn't define one), so this only covers 768
    // and 1024 — the two levels the production switch could have silently
    // changed. If this ever disagrees: STOP. Do not adjust either side to
    // force agreement — report it loudly, with the hex dumps the
    // assertion messages carry, per the task brief.
    // -----------------------------------------------------------------

    /// `pgp::crypto::ml_kem768_x25519::SecretKey::try_from_bytes` with a
    /// throwaway all-zero classical (X25519) key and the real ML-KEM seed
    /// — exactly what `derive_ek_from_seed` did for level 768 before Unit
    /// 5. Serializes the whole composite public-params struct through
    /// rpgp's own `Serialize` trait and strips the 32-byte X25519 prefix.
    fn old_rpgp_composite_ek_768(seed: &[u8; 64]) -> Vec<u8> {
        let sk = pgp::crypto::ml_kem768_x25519::SecretKey::try_from_bytes([0u8; 32], *seed)
            .expect("valid seed bytes");
        let params: pgp::types::MlKem768X25519PublicParams = (&sk).into();
        let wire = params.to_bytes().expect("serialize composite public params");
        wire[32..].to_vec()
    }

    /// Same as [`old_rpgp_composite_ek_768`], level 1024 (X448, 56-byte
    /// classical prefix).
    fn old_rpgp_composite_ek_1024(seed: &[u8; 64]) -> Vec<u8> {
        let sk = pgp::crypto::ml_kem1024_x448::SecretKey::try_from_bytes([0u8; 56], *seed)
            .expect("valid seed bytes");
        let params: pgp::types::MlKem1024X448PublicParams = (&sk).into();
        let wire = params.to_bytes().expect("serialize composite public params");
        wire[56..].to_vec()
    }

    #[test]
    fn old_rpgp_composite_and_notes_core_pq_agree_byte_for_byte() {
        use notes_core::pq::{MlKemAlg, MlKemKeypair};

        // A handful of distinct, deterministic seeds — not exhaustive (ML-
        // KEM keygen has no seed-dependent branching to hit edge cases
        // for), just enough to rule out a fluke on one particular byte
        // pattern.
        let seeds: Vec<[u8; 64]> = vec![
            [0u8; 64],
            [0xffu8; 64],
            {
                let mut s = [0x42u8; 64];
                s[0] = 0x00;
                s[63] = 0xff;
                s
            },
            {
                let mut s = [0u8; 64];
                for (i, b) in s.iter_mut().enumerate() {
                    *b = (i as u8).wrapping_mul(31).wrapping_add(7);
                }
                s
            },
        ];

        for (i, seed) in seeds.iter().enumerate() {
            let old_768 = old_rpgp_composite_ek_768(seed);
            let new_768 = MlKemKeypair::from_seed(MlKemAlg::MlKem768, seed);
            assert_eq!(
                old_768,
                new_768.ek(),
                "ML-KEM-768 ek MISMATCH between the old rpgp-composite path and \
                 notes-core's pq module, seed case {i}\n  old (rpgp)      = {}\n  new (notes-core) = {}",
                hex::encode(&old_768),
                hex::encode(new_768.ek()),
            );

            let old_1024 = old_rpgp_composite_ek_1024(seed);
            let new_1024 = MlKemKeypair::from_seed(MlKemAlg::MlKem1024, seed);
            assert_eq!(
                old_1024,
                new_1024.ek(),
                "ML-KEM-1024 ek MISMATCH between the old rpgp-composite path and \
                 notes-core's pq module, seed case {i}\n  old (rpgp)      = {}\n  new (notes-core) = {}",
                hex::encode(&old_1024),
                hex::encode(new_1024.ek()),
            );
        }
    }
}
