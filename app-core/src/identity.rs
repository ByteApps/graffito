//! Identity create/import: one parser behind every transport (typed,
//! QR, file). Accepts BIP-39 mnemonic (12/18/24), xprv (depth 0 or 3), WIF
//! (compressed), 32-byte hex, or WATCH-ONLY material — a bare account
//! xpub (depth 3), a key-origin xpub (`[fp/86'/…]xpub…`, the hardware-
//! wallet export form), or a full `tr(...)` descriptor. Network-aware,
//! validated before anything is stored.

use bitcoin::bip32::{Xpriv, Xpub};
use bitcoin::key::PrivateKey;
use notes_core::bundle::Identity;
use notes_core::Network;
use std::str::FromStr;
use zeroize::Zeroizing;

use crate::derive::{
    btc_network, identity_from_leaf, leaf_from_account, leaf_from_account_chain, leaf_from_master,
    leaf_from_master_chain, leaf_from_mnemonic, leaf_from_mnemonic_chain, master_from_mnemonic,
    mlkem_child_key,
};
use crate::funding::{FundingKind, FundingSource};
use crate::Error;

/// Parsed, validated key material. The original user string should be
/// kept (Zeroizing) by the caller for the SecretStore — reveal shows
/// exactly what the user once had.
// Boxing `Xpub`'s FundingSource would ripple `KeyMaterial::Xpub(_)`
// through every match/construction site in this crate — out of scope for
// a hygiene-only pass.
#[allow(clippy::large_enum_variant)]
#[derive(Clone)]
pub enum KeyMaterial {
    Mnemonic(bip39::Mnemonic),
    Xprv(Xpriv),
    Wif(PrivateKey),
    /// Wiped on drop, like every clone of it.
    Hex(Zeroizing<[u8; 32]>),
    /// Watch-only: an account-level (depth-3, 86'/coin'/n') xpub — bare,
    /// key-origin form, or tr() descriptor, held as a FundingSource so
    /// external-signer PSBTs carry the key origins hardware wallets need.
    /// Public notes and balance on-device; spends sign externally.
    Xpub(FundingSource),
}

/// Names the variant and nothing of a secret one: a derived `Debug` would
/// print a hex key's bytes, an xprv's chain code and a WIF key's fingerprint.
/// The watch-only variant holds no secret and prints whole.
impl std::fmt::Debug for KeyMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            KeyMaterial::Mnemonic(_) => "Mnemonic(<redacted>)",
            KeyMaterial::Xprv(_) => "Xprv(<redacted>)",
            KeyMaterial::Wif(_) => "Wif(<redacted>)",
            KeyMaterial::Hex(_) => "Hex(<redacted>)",
            KeyMaterial::Xpub(src) => return f.debug_tuple("Xpub").field(src).finish(),
        })
    }
}

impl KeyMaterial {
    pub fn kind(&self) -> &'static str {
        match self {
            KeyMaterial::Mnemonic(_) => "mnemonic",
            KeyMaterial::Xprv(_) => "xprv",
            KeyMaterial::Wif(_) => "wif",
            KeyMaterial::Hex(_) => "hex",
            KeyMaterial::Xpub(_) => "xpub",
        }
    }

    pub fn is_watch(&self) -> bool {
        matches!(self, KeyMaterial::Xpub(_))
    }

    /// Hierarchical material can derive many BIP-86 ACCOUNTS — the
    /// account-picker / Settings account-switch capability gate.
    pub fn is_hierarchical(&self) -> bool {
        match self {
            KeyMaterial::Mnemonic(_) => true,
            KeyMaterial::Xprv(x) => x.depth == 0,
            _ => false,
        }
    }

    /// Material that can derive many NOTEBOOKS (receive indexes 0/i of
    /// one account): everything except raw single keys. Watch-only
    /// qualifies when its descriptor has a wildcard (a fixed-address
    /// descriptor derives exactly one leaf).
    pub fn is_multi_notebook(&self) -> bool {
        match self {
            KeyMaterial::Mnemonic(_) | KeyMaterial::Xprv(_) => true,
            KeyMaterial::Xpub(src) => src.is_ranged(),
            KeyMaterial::Wif(_) | KeyMaterial::Hex(_) => false,
        }
    }
}

/// A stable 8-hex key for the notebook-index filename: the BIP-32 master
/// fingerprint for hierarchical material (identical across every account,
/// so all of one identity's notebooks share one index), else the account-0
/// identity's output-x prefix (those formats have exactly one notebook).
pub fn index_fp8(material: &KeyMaterial, network: Network) -> Result<String, Error> {
    let secp = bitcoin::secp256k1::Secp256k1::new();
    let master = match material {
        KeyMaterial::Mnemonic(m) => {
            let seed = Zeroizing::new(m.to_seed(""));
            Some(
                Xpriv::new_master(btc_network(network), seed.as_ref())
                    .map_err(|e| Error::Xprv(e.to_string()))?,
            )
        }
        KeyMaterial::Xprv(x) if x.depth == 0 => Some(*x),
        _ => None,
    };
    match master {
        Some(x) => Ok(hex::encode(x.fingerprint(&secp).as_bytes())),
        None => Ok(hex::encode(&realize(material, network, 0, 0)?.output_x()[..4])),
    }
}

/// What the realized identity can do. Watch-only carries NO secrets — no
/// fabricated zero keys anywhere; every signing/decryption call site must
/// go through [`AppIdentity::full`] and decide what watch-only means.
/// Watch keeps its FundingSource so spend PSBTs (sweep/consolidate/bump,
/// signed by an external wallet) carry key origins.
// Boxing `Watch`'s FundingSource would ripple `IdentityKeys::Watch { .. }`
// through every match/construction site in this crate — out of scope for
// a hygiene-only pass.
#[allow(clippy::large_enum_variant)]
pub enum IdentityKeys {
    Full {
        leaf_secret: Zeroizing<[u8; 32]>,
        identity: Identity,
        /// Root of the notebook's ML-KEM receive keys — `None` when the
        /// material has no BIP-32 master (account xprv, WIF, hex) and for
        /// change-chain identities, which never receive notes.
        mlkem_root: Option<MlKemRoot>,
    },
    Watch { output_x: [u8; 32], source: FundingSource },
}

/// What a notebook needs to derive its ML-KEM receive keys: the child
/// private key at m/20561'/0'/network'/account'/index' (every level
/// hardened, [`crate::derive::mlkem_child_key`]), which notes-core turns
/// into a keypair with HKDF. Neither the BIP-39 seed nor the master is
/// kept, and nothing here can be recovered from a public key that
/// appears on chain. See docs/plans/security-2026-12/mlkem-derivation-v2.md.
/// No `Debug` or `Clone`, so the key can't leak into a log or linger in a
/// copy.
pub struct MlKemRoot {
    child_key: Zeroizing<[u8; 32]>,
}

impl MlKemRoot {
    fn from_master(master: &Xpriv, network: Network, account: u32, index: u32) -> Result<Self, Error> {
        Ok(MlKemRoot { child_key: mlkem_child_key(master, network, account, index)? })
    }

    /// This notebook's receive keypair at `alg`.
    pub fn keypair(&self, alg: notes_core::pq::MlKemAlg) -> notes_core::pq::MlKemKeypair {
        notes_core::pq::mlkem_keypair_from_child_key(&self.child_key, alg)
    }
}

/// A realized identity: keys (full or watch-only) + address.
pub struct AppIdentity {
    pub kind: &'static str,
    /// BIP-86 account index (meaningful for mnemonic / master-xprv;
    /// 0 and ignored for account-xprv / WIF / hex / xpub).
    pub account: u32,
    /// Notebook index — the receive-chain address index `0/{index}`
    /// within the account (rev 3). 0 and ignored for WIF / hex.
    pub index: u32,
    pub keys: IdentityKeys,
    pub address: String,
}

impl AppIdentity {
    pub fn output_x(&self) -> [u8; 32] {
        match &self.keys {
            IdentityKeys::Full { identity, .. } => identity.output_x,
            IdentityKeys::Watch { output_x, .. } => *output_x,
        }
    }

    /// The descriptor behind a watch-only identity (None for full keys) —
    /// the source spend PSBTs derive inputs and key origins from.
    pub fn watch_source(&self) -> Option<&FundingSource> {
        match &self.keys {
            IdentityKeys::Watch { source, .. } => Some(source),
            IdentityKeys::Full { .. } => None,
        }
    }

    pub fn is_watch(&self) -> bool {
        matches!(self.keys, IdentityKeys::Watch { .. })
    }

    /// The leaf internal-key secret — None for watch-only.
    pub fn leaf_secret(&self) -> Option<&[u8; 32]> {
        match &self.keys {
            IdentityKeys::Full { leaf_secret, .. } => Some(leaf_secret),
            IdentityKeys::Watch { .. } => None,
        }
    }

    /// The ML-KEM receive-key root — None for watch-only and for
    /// material without a BIP-32 master (see [`MlKemRoot`]).
    pub fn mlkem_root(&self) -> Option<&MlKemRoot> {
        match &self.keys {
            IdentityKeys::Full { mlkem_root, .. } => mlkem_root.as_ref(),
            IdentityKeys::Watch { .. } => None,
        }
    }

    /// The full notes-core Identity — None for watch-only.
    pub fn full(&self) -> Option<&Identity> {
        match &self.keys {
            IdentityKeys::Full { identity, .. } => Some(identity),
            IdentityKeys::Watch { .. } => None,
        }
    }

    /// Signing/decryption paths, all UI-gated off for watch-only; reaching
    /// one with a watch identity is a bug, so panic rather than mis-sign.
    pub fn expect_full(&self) -> &Identity {
        self.full().expect("key-requiring path reached with a watch-only identity")
    }
}

/// One parser for all transports. Dispatch: whitespace ⇒ mnemonic;
/// xprv/tprv prefix ⇒ BIP-32; 64 hex chars ⇒ raw key; else try WIF.
pub fn parse_key_material(input: &str, network: Network) -> Result<KeyMaterial, Error> {
    let s = input.trim();
    if s.is_empty() {
        return Err(Error::UnrecognizedFormat);
    }

    if s.split_whitespace().nth(1).is_some() {
        return parse_mnemonic(s).map(KeyMaterial::Mnemonic);
    }

    // The whole input, so a WIF or hex key is in it: wiped on drop.
    let lower = Zeroizing::new(s.to_ascii_lowercase());
    if lower.starts_with("xprv") || lower.starts_with("tprv") {
        let want_main = matches!(network, Network::Mainnet);
        if lower.starts_with("xprv") != want_main {
            return Err(Error::XprvNetwork);
        }
        let x = Xpriv::from_str(s).map_err(|e| Error::Xprv(e.to_string()))?;
        match x.depth {
            0 | 3 => Ok(KeyMaterial::Xprv(x)),
            d => Err(Error::XprvDepth(d)),
        }
    } else if lower.starts_with("xpub")
        || lower.starts_with("tpub")
        || lower.starts_with("tr(")
        || lower.starts_with('[')
    {
        parse_watch(s, network).map(KeyMaterial::Xpub)
    } else if s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        let mut key = Zeroizing::new([0u8; 32]);
        hex::decode_to_slice(lower.as_str(), &mut *key).map_err(|_| Error::HexLength(0))?;
        validate_scalar(&key)?;
        Ok(KeyMaterial::Hex(key))
    } else if let Ok(wif) = PrivateKey::from_wif(s) {
        if wif.network != btc_network(network).into() {
            return Err(Error::WifNetwork);
        }
        if !wif.compressed {
            return Err(Error::WifUncompressed);
        }
        Ok(KeyMaterial::Wif(wif))
    } else if s.chars().all(|c| c.is_ascii_hexdigit()) {
        Err(Error::HexLength(s.len() / 2))
    } else {
        Err(Error::UnrecognizedFormat)
    }
}

/// Watch-only material → FundingSource. Accepts a bare account xpub, the
/// hardware-wallet key-origin form (`[fp/86'/…]xpub…`, with or without a
/// trailing `/<0;1>/*`), or a full `tr(...)` descriptor. The embedded
/// xpub must be account-level (depth 3): the hardened 86' path makes a
/// master xpub underivable. Key origins, when present, ride into every
/// spend PSBT so external signers recognize their inputs.
fn parse_watch(s: &str, network: Network) -> Result<FundingSource, Error> {
    // Network by embedded key prefix: xpub = mainnet, tpub = the rest.
    let has_xpub = s.contains("xpub");
    let has_tpub = s.contains("tpub");
    if has_xpub == has_tpub {
        return Err(Error::Xpub("need exactly one xpub/tpub".into()));
    }
    if has_xpub != matches!(network, Network::Mainnet) {
        return Err(Error::XpubNetwork);
    }
    let token_start = s.find(if has_xpub { "xpub" } else { "tpub" }).expect("checked above");
    // The text may hold a private key next to the xpub: slices of it, or a
    // wrapped copy that is wiped on drop (`concat` sizes it up front).
    let rest = &s[token_start..];
    let token = rest.split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or(rest);
    let x = Xpub::from_str(token).map_err(|e| Error::Xpub(e.to_string()))?;
    if x.depth != 3 {
        return Err(Error::XpubDepth(x.depth));
    }

    let wrapped;
    let desc: &str = if s.starts_with('[') {
        // Key-origin xpub: wrap into a taproot descriptor, adding the
        // receive/change wildcard unless the user already included one.
        let end = if s.contains('*') { ")" } else { "/<0;1>/*)" };
        wrapped = Zeroizing::new(["tr(", s, end].concat());
        &wrapped
    } else {
        s // tr(...) descriptor, or bare xpub (FundingSource wraps)
    };
    let src = FundingSource::parse(desc, network)?;
    if src.kind != FundingKind::Taproot {
        return Err(Error::Xpub("identity must be a taproot (tr) descriptor".into()));
    }
    Ok(src)
}

fn parse_mnemonic(s: &str) -> Result<bip39::Mnemonic, Error> {
    // 12/18/24 — the lengths BIP-85 emits (and hardware wallets import); 15/21
    // stay rejected deliberately so a dropped word fails loudly here.
    let n = s.split_whitespace().count();
    if !matches!(n, 12 | 18 | 24) {
        return Err(Error::MnemonicWordCount(n));
    }
    let normalized = normalize_mnemonic(s);
    bip39::Mnemonic::parse_in_normalized(bip39::Language::English, &normalized)
        .map_err(|e| Error::Mnemonic(e.to_string()))
}

/// `s` lowercased, its words joined by single spaces, in ONE wipe-on-drop
/// buffer sized up front by a first pass that only counts bytes, so filling it
/// never reallocates (a reallocation would free an unwiped prefix of the
/// phrase). Lowercasing is per character, as `str::to_lowercase` does for
/// every word on the BIP-39 list.
fn normalize_mnemonic(s: &str) -> Zeroizing<String> {
    let lower_len = |w: &str| w.chars().flat_map(char::to_lowercase).map(char::len_utf8).sum::<usize>();
    let n = s.split_whitespace().count();
    let cap = s.split_whitespace().map(lower_len).sum::<usize>() + n.saturating_sub(1);
    let mut normalized = Zeroizing::new(String::with_capacity(cap));
    for (i, w) in s.split_whitespace().enumerate() {
        if i > 0 {
            normalized.push(' ');
        }
        normalized.extend(w.chars().flat_map(char::to_lowercase));
    }
    debug_assert_eq!(normalized.len(), cap);
    normalized
}

/// The one spelling of a key text: `input` trimmed, a recovery phrase in the form
/// [`parse_key_material`] reads (lower case, single spaces), a 32-byte hex key in
/// lower case, everything else as it is. The same kinds as there, told apart the
/// same way; nothing is checked, and the network does not matter. The result is
/// filled without a reallocation and wiped on drop.
pub fn canonical_key_text(input: &str) -> Zeroizing<String> {
    let s = input.trim();
    if s.split_whitespace().nth(1).is_some() {
        return normalize_mnemonic(s);
    }
    let mut out = Zeroizing::new(String::with_capacity(s.len()));
    out.push_str(s);
    if s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        out.make_ascii_lowercase();
    }
    out
}

/// Most bytes a recovery phrase's text can take: 24 words of at most 8
/// letters (the longest on the English BIP-39 list), 23 single spaces.
pub const MNEMONIC_PHRASE_CAPACITY: usize = 24 * 9;

/// The phrase of `m` as single-space-separated words, in a wipe-on-drop
/// string allocated once at [`MNEMONIC_PHRASE_CAPACITY`] and filled without
/// reallocating. Use it instead of `m.to_string()`: `Display` grows a plain
/// `String` as it writes, and every reallocation frees an unwiped prefix of
/// the phrase.
pub fn mnemonic_phrase(m: &bip39::Mnemonic) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(MNEMONIC_PHRASE_CAPACITY));
    for (i, w) in m.words().enumerate() {
        if i > 0 {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

fn validate_scalar(key: &[u8; 32]) -> Result<(), Error> {
    bitcoin::secp256k1::SecretKey::from_slice(key)
        .map(|_| ())
        .map_err(|_| Error::InvalidKey)
}

/// Create a brand-new mnemonic from OS randomness (the no-Prime door).
pub fn generate_mnemonic(word_count: usize) -> Result<bip39::Mnemonic, Error> {
    let entropy_len = match word_count {
        12 => 16,
        18 => 24,
        24 => 32,
        n => return Err(Error::MnemonicWordCount(n)),
    };
    let mut entropy = Zeroizing::new([0u8; 32]);
    getrandom::getrandom(&mut entropy[..entropy_len]).map_err(|_| Error::Entropy)?;
    bip39::Mnemonic::from_entropy_in(bip39::Language::English, &entropy[..entropy_len])
        .map_err(|e| Error::Mnemonic(e.to_string()))
}

/// Like [`generate_mnemonic`], but folds optional user-provided `salt` (dice
/// rolls, extra words…) into the entropy: `entropy = SHA256(csprng ‖ salt)`.
/// Hashing the FULL device-CSPRNG output with the salt means the salt can only
/// ADD randomness — it can never reduce the entropy below what the OS CSPRNG
/// already provides (belt-and-suspenders against a compromised RNG). Empty salt
/// falls back to the plain CSPRNG path.
pub fn generate_mnemonic_with_salt(word_count: usize, salt: &str) -> Result<bip39::Mnemonic, Error> {
    let entropy_len = match word_count {
        12 => 16,
        18 => 24,
        24 => 32,
        n => return Err(Error::MnemonicWordCount(n)),
    };
    if salt.trim().is_empty() {
        return generate_mnemonic(word_count);
    }
    mnemonic_from_csprng_and_salt(entropy_len, &*csprng_32()?, salt)
}

/// 32 bytes of OS randomness for a mix. An error, never a weaker value.
fn csprng_32() -> Result<Zeroizing<[u8; 32]>, Error> {
    let mut csprng = Zeroizing::new([0u8; 32]);
    getrandom::getrandom(&mut csprng[..]).map_err(|_| Error::Entropy)?;
    Ok(csprng)
}

/// SHA-256(csprng || salt), truncated to `entropy_len` bytes, as a mnemonic.
/// Split out so a test can feed fixed "CSPRNG" bytes and show the salt
/// changes the result.
fn mnemonic_from_csprng_and_salt(entropy_len: usize, csprng: &[u8; 32], salt: &str) -> Result<bip39::Mnemonic, Error> {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(&csprng[..]);
    hasher.update(salt.as_bytes());
    let mut entropy = Zeroizing::new([0u8; 32]);
    entropy.copy_from_slice(&hasher.finalize());
    bip39::Mnemonic::from_entropy_in(bip39::Language::English, &entropy[..entropy_len])
        .map_err(|e| Error::Mnemonic(e.to_string()))
}

#[cfg(test)]
mod salt_tests {
    use super::*;

    #[test]
    fn the_same_random_bytes_with_two_salts_give_different_mnemonics() {
        let bytes = [7u8; 32];
        let a = mnemonic_from_csprng_and_salt(16, &bytes, "alpha").unwrap().to_string();
        let b = mnemonic_from_csprng_and_salt(16, &bytes, "beta").unwrap().to_string();
        let a2 = mnemonic_from_csprng_and_salt(16, &bytes, "alpha").unwrap().to_string();
        assert_ne!(a, b, "the salt must change the result");
        assert_eq!(a, a2, "same bytes and salt are deterministic");
        assert_eq!(a.split(' ').count(), 12);
        assert_eq!(mnemonic_from_csprng_and_salt(32, &bytes, "alpha").unwrap().to_string().split(' ').count(), 24);
    }
}

// ---------------------------------------------------------------------------
// Dice-roll entropy
// ---------------------------------------------------------------------------
//
// The seed is `SHA256(the ASCII digits you rolled)`, truncated to the entropy
// length the word count needs, then run through BIP-39 exactly like any other
// entropy. Nothing else is mixed in — deliberately.
//
// That last point is the whole feature. Every other path in this file folds in
// the device CSPRNG, and `generate_mnemonic_with_salt` in particular hashes the
// FULL CSPRNG draw together with any user salt so the salt can only ever ADD
// randomness. Dice mode is the one place we do NOT do that, because a user who
// distrusts the device's RNG needs to be able to reproduce the result off the
// device with nothing but a hash function:
//
//     echo -n 3245351523... | shasum -a 256      # == dice_entropy()
//
// If we stirred in device randomness that check would be impossible, and the
// mode would be pointless. The tradeoff is explicit: with dice, the rolls ARE
// the entropy, so too few rolls is a real weakness — hence `dice_min_rolls`
// and the fact that `mnemonic_from_dice` refuses below it rather than warning.
//
// This is the same construction the widely published `rolls.py` / `rolls12.py`
// dice tools implement, and `dice_vectors_match_published_tools` pins our
// output against values produced by them (and cross-checked against a hardware
// signer that also uses it) so a refactor here cannot silently diverge.

/// Bits of entropy one six-sided die roll contributes: log2(6).
pub const BITS_PER_ROLL: f64 = 2.584_962_500_721_156;

fn entropy_len_for(word_count: usize) -> Result<usize, Error> {
    match word_count {
        12 => Ok(16),
        18 => Ok(24),
        24 => Ok(32),
        n => Err(Error::MnemonicWordCount(n)),
    }
}

/// Rolls needed before a `word_count` seed carries its nominal security level.
///
/// 50 (128-bit) and 99 (256-bit) are the published thresholds and are hardcoded
/// so we match the reference tools exactly; note 99 rolls is 255.9 bits, i.e.
/// the published number rounds DOWN at 256. 75 for 18 words is that same rule
/// applied to 192 bits (192 / log2(6) = 74.3).
pub fn dice_min_rolls(word_count: usize) -> Result<usize, Error> {
    match word_count {
        12 => Ok(50),
        18 => Ok(75),
        24 => Ok(99),
        n => Err(Error::MnemonicWordCount(n)),
    }
}

/// A mnemonic from OS randomness with dice rolls mixed in:
/// `SHA256(32 random bytes || the ASCII digits)`, as in
/// [`generate_mnemonic_with_salt`]. The rolls can only add, so any number of
/// them will do, none included, and how they look does not matter. The result
/// cannot be made again from the rolls; that is what [`mnemonic_from_dice`] is
/// for.
pub fn mnemonic_from_dice_mixed(rolls: &str, word_count: usize) -> Result<bip39::Mnemonic, Error> {
    dice_mixed_with(&*csprng_32()?, rolls, word_count)
}

/// [`mnemonic_from_dice_mixed`] with the random bytes given, so that a test
/// can fix them.
fn dice_mixed_with(csprng: &[u8; 32], rolls: &str, word_count: usize) -> Result<bip39::Mnemonic, Error> {
    let entropy_len = entropy_len_for(word_count)?;
    check_rolls(rolls)?;
    mnemonic_from_csprng_and_salt(entropy_len, csprng, rolls)
}

fn check_rolls(rolls: &str) -> Result<(), Error> {
    match rolls.chars().find(|c| !('1'..='6').contains(c)) {
        Some(bad) => Err(Error::Dice(format!("{bad:?} is not a roll — use 1 to 6"))),
        None => Ok(()),
    }
}

/// The same number this many times in a row is a pattern.
const PATTERN_SAME: usize = 7;
/// So are this many rolls that go up, or down, by one each (after 6 comes 1).
const PATTERN_STEPS: usize = 8;
/// And this many rolls in a row that repeat the ones up to
/// [`PATTERN_LONGEST`] places before them.
const PATTERN_REPEATED: usize = 8;
const PATTERN_LONGEST: usize = 12;

/// Whether the rolls hold a long run of one number, a run up or down, or a
/// short sequence over and over: what tapping without rolling looks like.
///
/// Real dice do it too, so this is for a warning and never a refusal. Measured
/// with 4 million random sequences of each length: 1 in 800 of 50 rolls, 1 in
/// 510 of 75 and 1 in 375 of 99 (`honest_rolls_rarely_hold_a_pattern`).
pub fn dice_has_pattern(rolls: &str) -> bool {
    let d = rolls.as_bytes();
    // `len` rolls in a row, from `from` on, for each of which `holds` is true.
    let stretch = |from: usize, len: usize, holds: &dyn Fn(usize) -> bool| {
        let mut run = 0;
        (from..d.len()).any(|i| {
            run = if holds(i) { run + 1 } else { 0 };
            run >= len
        })
    };
    let after = |roll: u8| if roll == b'6' { b'1' } else { roll.wrapping_add(1) };
    // A run of n rolls has n - 1 steps.
    stretch(1, PATTERN_SAME - 1, &|i| d[i] == d[i - 1])
        || stretch(1, PATTERN_STEPS - 1, &|i| d[i] == after(d[i - 1]))
        || stretch(1, PATTERN_STEPS - 1, &|i| d[i - 1] == after(d[i]))
        || (2..=PATTERN_LONGEST).any(|p| stretch(p, PATTERN_REPEATED, &|i| d[i] == d[i - p]))
}

/// How many times each face 1..=6 appears. Drives the "these don't look random"
/// warning; a heavily skewed sequence usually means a loaded die or a human
/// making the numbers up rather than rolling.
pub fn dice_face_counts(rolls: &str) -> [usize; 6] {
    let mut counts = [0usize; 6];
    for c in rolls.chars() {
        if let Some(d) = c.to_digit(10) {
            if (1..=6).contains(&d) {
                counts[(d - 1) as usize] += 1;
            }
        }
    }
    counts
}

/// Running `SHA256` over the rolls entered so far — what the UI shows live so
/// the user can compare it against `shasum -a 256` on another machine.
///
/// Unenforced on purpose: it is display-only, and must render for the partial
/// sequence at every keystroke (including zero rolls, where it is the
/// well-known hash of the empty string).
pub fn dice_entropy(rolls: &str) -> Result<[u8; 32], Error> {
    use sha2::{Digest, Sha256};
    check_rolls(rolls)?;
    let mut out = [0u8; 32];
    out.copy_from_slice(&Sha256::digest(rolls.as_bytes()));
    Ok(out)
}

/// Dice rolls → BIP-39 mnemonic. Refuses below [`dice_min_rolls`].
pub fn mnemonic_from_dice(rolls: &str, word_count: usize) -> Result<bip39::Mnemonic, Error> {
    let entropy_len = entropy_len_for(word_count)?;
    let need = dice_min_rolls(word_count)?;
    let entropy = Zeroizing::new(dice_entropy(rolls)?);
    // Checked AFTER the charset so a typo reports the typo, not the length.
    if rolls.len() < need {
        return Err(Error::Dice(format!(
            "{} rolls is not enough for {word_count} words — roll {need}",
            rolls.len()
        )));
    }
    bip39::Mnemonic::from_entropy_in(bip39::Language::English, &entropy[..entropy_len])
        .map_err(|e| Error::Mnemonic(e.to_string()))
}

/// Material → leaf secret → Identity + address on `network`.
/// `account` = BIP-86 account index for mnemonic / master-xprv imports;
/// `index` = the notebook's receive-chain address index within that
/// account (rev 3: each index is a notebook — its own address AND its
/// own note-encryption key, since the frozen rule derives from the
/// leaf). Both ignored for WIF / hex; `account` ignored for
/// account-xprv / xpub (the material IS the account).
pub fn realize(
    material: &KeyMaterial,
    network: Network,
    account: u32,
    index: u32,
) -> Result<AppIdentity, Error> {
    let mut mlkem_root = None;
    // A hex or WIF key is copied straight into this wiped buffer; the derive
    // functions return one of their own.
    let mut leaf = Zeroizing::new([0u8; 32]);
    match material {
        KeyMaterial::Mnemonic(m) => {
            let master = master_from_mnemonic(m, network)?;
            mlkem_root = Some(MlKemRoot::from_master(&master, network, account, index)?);
            leaf = leaf_from_mnemonic(m, network, account, index)?;
        }
        KeyMaterial::Xprv(x) => match x.depth {
            0 => {
                mlkem_root = Some(MlKemRoot::from_master(x, network, account, index)?);
                leaf = leaf_from_master(x, network, account, index)?;
            }
            3 => leaf = leaf_from_account(x, index)?,
            d => return Err(Error::XprvDepth(d)),
        },
        KeyMaterial::Wif(w) => leaf.copy_from_slice(w.inner.as_ref()),
        KeyMaterial::Hex(k) => leaf.copy_from_slice(&k[..]),
        KeyMaterial::Xpub(src) => {
            let leaf = PublicLeaf::from_source(src, 0, index)?;
            return Ok(AppIdentity {
                kind: material.kind(),
                account: 0,
                index,
                keys: IdentityKeys::Watch { output_x: leaf.output_x, source: src.clone() },
                address: leaf.address,
            });
        }
    }
    let identity = identity_from_leaf(&leaf)?;
    let address = identity.address(network);
    Ok(AppIdentity {
        kind: material.kind(),
        account,
        index,
        keys: IdentityKeys::Full { leaf_secret: leaf, identity, mlkem_root },
        address,
    })
}

const CHANGE_NEEDS_HD: &str = "change chain needs a BIP-39 seed or master/account xprv identity";

/// Change-chain (`m/86'/{coin}'/{account}'/1/{index}`) counterpart to
/// [`realize`] — same account, `chain=1` instead of the notebook's frozen
/// `chain=0`. Foundation for the taproot change-chain feature
/// (`../plans/PLAN-graffito-app-taproot-change.md`): derivation + address
/// only here, scanning/spending land in a later change. Reuses
/// [`identity_from_leaf`] (⇒ `notes_core::bundle::Identity::from_leaf_secret`)
/// for the BIP-341 tweak + P2TR address — the exact same code path
/// [`realize`]'s chain-0 leaves go through, never reimplemented.
///
/// WIF/hex/watch-only material has no chain concept (WIF/hex are a single
/// raw key with no hierarchy to walk; watch-only descriptors are out of
/// scope for this foundation unit) — all three error here rather than
/// fabricate a leaf.
pub fn realize_change(
    material: &KeyMaterial,
    network: Network,
    account: u32,
    index: u32,
) -> Result<AppIdentity, Error> {
    let leaf: Zeroizing<[u8; 32]> = match material {
        KeyMaterial::Mnemonic(m) => leaf_from_mnemonic_chain(m, network, account, 1, index)?,
        KeyMaterial::Xprv(x) => match x.depth {
            0 => leaf_from_master_chain(x, network, account, 1, index)?,
            3 => leaf_from_account_chain(x, 1, index)?,
            d => return Err(Error::XprvDepth(d)),
        },
        KeyMaterial::Wif(_) | KeyMaterial::Hex(_) | KeyMaterial::Xpub(_) => {
            return Err(Error::Funding(CHANGE_NEEDS_HD.into()))
        }
    };
    let identity = identity_from_leaf(&leaf)?;
    let address = identity.address(network);
    Ok(AppIdentity {
        kind: material.kind(),
        account,
        index,
        keys: IdentityKeys::Full { leaf_secret: leaf, identity, mlkem_root: None },
        address,
    })
}

/// Every ACTIVE (non-archived) notebook's own p2tr scriptPubKey for
/// `account`, in notebook-index order — the DISPLAY-OWNER anchor set fed
/// to notes-core's `extract_notes_multi_deduped`/
/// `extract_notes_watch_multi_deduped` (rev 6e36a23). Archived notebooks
/// are deliberately EXCLUDED: an anchor pointing at an archived notebook
/// must never suppress a note in an active notebook that also
/// contributed an input to the same tx, and a tx touching ONLY archived
/// notebooks never reaches an active store's bundle anyway. Mirrors
/// `confirm_self_spks`'s enumeration (`ix.active(account)` + `realize`)
/// in `src/lib.rs`, but collects notebook spks ONLY — never the spending
/// wallet's addresses, which must NOT be in this set (a spending-wallet
/// input earlier in a tx must never steal the anchor; see notes-core's
/// doc comment on `extract_notes_multi_deduped`). A `realize` failure for
/// one notebook (should not happen for material that already produced
/// this `NotebookIndex`) is skipped rather than propagated —
/// best-effort, matching `confirm_self_spks`.
pub fn active_notebook_spks(
    material: &KeyMaterial,
    network: Network,
    account: u32,
    ix: &crate::notebooks::NotebookIndex,
) -> Vec<Vec<u8>> {
    ix.active(account)
        .filter_map(|m| realize(material, network, account, m.index).ok())
        .map(|ident| notes_core::address::p2tr_script_pubkey(&ident.output_x()))
        .collect()
}

/// The public half of one derived taproot leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicLeaf {
    pub address: String,
    pub output_x: [u8; 32],
}

impl PublicLeaf {
    /// The leaf at `chain`/`index` of a `tr(...)` descriptor (a fixed
    /// descriptor only has index 0).
    fn from_source(src: &FundingSource, chain: usize, index: u32) -> Result<Self, Error> {
        if index > 0 && !src.is_ranged() {
            return Err(Error::Xpub("descriptor has no wildcard — only index 0 exists".into()));
        }
        let d = src.derive(chain, index)?;
        let output_x = notes_core::address::p2tr_x_of_spk(&d.spk)
            .ok_or_else(|| Error::Xpub("descriptor does not derive a taproot output".into()))?;
        Ok(PublicLeaf { address: d.address, output_x })
    }

    pub fn spk(&self) -> Vec<u8> {
        notes_core::address::p2tr_script_pubkey(&self.output_x)
    }
}

/// Where a wallet's notebook addresses come from.
#[allow(clippy::large_enum_variant)]
enum NotebookKeys {
    /// The account's `tr(...)` descriptor: chain 0 holds the notebooks,
    /// chain 1 the change.
    Account(FundingSource),
    /// A WIF or hex key: one address, whatever the index.
    Single(PublicLeaf),
}

/// Everything public about one account of a wallet, computed once from its
/// key so that address lists, ownership checks and scans need no secret.
/// Every answer equals the one [`realize`], [`realize_change`] and
/// [`crate::spending`] give for the same key, network and account.
///
/// Public is not harmless: the account descriptor links every address, and
/// with one leaf key it gives the account's private key. So no `Debug`.
pub struct WalletPublic {
    pub network: Network,
    pub account: u32,
    /// [`KeyMaterial::is_hierarchical`].
    pub hierarchical: bool,
    /// [`KeyMaterial::is_multi_notebook`].
    pub multi_notebook: bool,
    /// The account's `tr(...)` descriptor, as
    /// [`crate::keyexport::ExportFormats`] renders it.
    pub descriptor: Option<String>,
    /// The BIP-84 spending wallet, when the key can derive one.
    pub spending: Option<FundingSource>,
    pub spending_descriptor: Option<String>,
    watch: bool,
    notebooks: NotebookKeys,
}

impl WalletPublic {
    pub fn new(material_str: &str, network: Network, account: u32) -> Result<Self, Error> {
        let material = parse_key_material(material_str, network)?;
        // The one place that renders the account descriptor.
        let formats = crate::keyexport::export_formats(material_str, network, account, 0)?;
        let notebooks = match (&material, &formats.descriptor) {
            (KeyMaterial::Xpub(src), _) => NotebookKeys::Account(src.clone()),
            (_, Some(d)) => NotebookKeys::Account(FundingSource::parse(d, network)?),
            (_, None) => {
                let id = realize(&material, network, account, 0)?;
                NotebookKeys::Single(PublicLeaf { output_x: id.output_x(), address: id.address })
            }
        };
        let spending_descriptor = crate::spending::can_derive_spending(&material)
            .then(|| crate::spending::funding_descriptor(&material, network, account))
            .transpose()?;
        let spending =
            spending_descriptor.as_deref().map(|d| FundingSource::parse(d, network)).transpose()?;
        Ok(WalletPublic {
            network,
            account,
            hierarchical: material.is_hierarchical(),
            multi_notebook: material.is_multi_notebook(),
            descriptor: formats.descriptor.clone(),
            spending,
            spending_descriptor,
            watch: material.is_watch(),
            notebooks,
        })
    }

    /// Notebook `index`: the public half of [`realize`].
    pub fn notebook(&self, index: u32) -> Result<PublicLeaf, Error> {
        match &self.notebooks {
            NotebookKeys::Account(src) => PublicLeaf::from_source(src, 0, index),
            NotebookKeys::Single(leaf) => Ok(leaf.clone()),
        }
    }

    /// Change address `index`: the public half of [`realize_change`], and
    /// like it an error for a single key and for a watch-only wallet, whose
    /// coins are spent through its descriptor.
    pub fn change(&self, index: u32) -> Result<PublicLeaf, Error> {
        match &self.notebooks {
            NotebookKeys::Account(src) if !self.watch => PublicLeaf::from_source(src, 1, index),
            _ => Err(Error::Funding(CHANGE_NEEDS_HD.into())),
        }
    }

    /// What [`crate::chain::scan_change_chain_watch`] walks: the account
    /// descriptor, watch-only included. `None` for a single key, which has
    /// no change chain.
    pub fn change_source(&self) -> Option<&FundingSource> {
        match &self.notebooks {
            NotebookKeys::Account(src) => Some(src),
            NotebookKeys::Single(_) => None,
        }
    }

    /// [`active_notebook_spks`] without the key.
    pub fn active_notebook_spks(&self, ix: &crate::notebooks::NotebookIndex) -> Vec<Vec<u8>> {
        ix.active(self.account).filter_map(|m| self.notebook(m.index).ok()).map(|l| l.spk()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notebooks::NotebookIndex;

    const MNEMONIC: &str =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

    /// A raw hex key is held in a wipe-on-drop buffer: this does not compile
    /// when the payload is a plain array. The derived identity is unchanged.
    #[test]
    fn hex_material_wipes_on_drop() {
        fn wipes<T: zeroize::ZeroizeOnDrop>(_: &T) {}
        let material = parse_key_material(&"07".repeat(32), Network::Mainnet).unwrap();
        let KeyMaterial::Hex(k) = &material else { panic!("not hex") };
        wipes(k);
        assert_eq!(k[..], [7u8; 32]);
        let id = realize(&material, Network::Mainnet, 0, 0).unwrap();
        let IdentityKeys::Full { leaf_secret, .. } = &id.keys else { panic!("not a full identity") };
        assert_eq!(leaf_secret[..], [7u8; 32]);
        assert_eq!(id.address, identity_from_leaf(&[7u8; 32]).unwrap().address(Network::Mainnet));
    }

    /// `Debug` names the variant and prints nothing of a secret one.
    #[test]
    fn debug_of_key_material_is_redacted() {
        let net = Network::Mainnet;
        let hex_key = "07".repeat(32);
        let master = master_from_mnemonic(&bip39::Mnemonic::parse(MNEMONIC).unwrap(), net).unwrap();
        let wif = PrivateKey::new(bitcoin::secp256k1::SecretKey::from_slice(&[7u8; 32]).unwrap(), btc_network(net)).to_wif();
        for (text, want) in [
            (MNEMONIC, "Mnemonic(<redacted>)"),
            (master.to_string().as_str(), "Xprv(<redacted>)"),
            (wif.as_str(), "Wif(<redacted>)"),
            (hex_key.as_str(), "Hex(<redacted>)"),
        ] {
            let material = parse_key_material(text, net).unwrap();
            assert_eq!(format!("{material:?}"), want);
            assert_eq!(format!("{material:#?}"), want);
        }
    }

    /// `mnemonic_phrase` is byte-for-byte `Display`, and fills its buffer
    /// without growing it (a growth would free an unwiped prefix).
    #[test]
    fn mnemonic_phrase_matches_display_without_reallocating() {
        let want_cap = String::with_capacity(MNEMONIC_PHRASE_CAPACITY).capacity();
        let mut fixed = vec![bip39::Mnemonic::parse(MNEMONIC).unwrap()];
        // A fixed 24-word vector (all-ones entropy) next to the 12-word one.
        fixed.push(bip39::Mnemonic::from_entropy(&[0xffu8; 32]).unwrap());
        for words in [12usize, 24] {
            for _ in 0..32 {
                fixed.push(generate_mnemonic(words).unwrap());
            }
        }
        for m in &fixed {
            let got = mnemonic_phrase(m);
            assert_eq!(got.as_str(), m.to_string());
            assert_eq!(got.capacity(), want_cap, "the phrase buffer was reallocated");
        }
        // The capacity bound: no English word is longer than 8 letters.
        let longest = bip39::Language::English.word_list().iter().map(|w| w.len()).max();
        assert_eq!(longest, Some(8));
    }

    /// Two spellings of one key give one text, and what is case-sensitive stays.
    #[test]
    fn canonical_key_text_changes_only_phrases_and_hex() {
        let phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        let messy = format!("  {}\n", phrase.to_uppercase().replace(' ', " \t "));
        assert_eq!(*canonical_key_text(&messy), phrase);
        assert_eq!(*canonical_key_text(phrase), phrase);
        let hex = "00000000000000000000000000000000000000000000000000000000000000Ab";
        assert_eq!(*canonical_key_text(&format!(" {hex} ")), hex.to_lowercase());
        for kept in ["L4rK1yDtCWekvXuE6oXD9jCYfFNV2cWRpVuPLBcCU2z8TrisoyY1", "[ABCD1234/86'/0'/0']xpub6BgB", &hex[2..], ""] {
            assert_eq!(*canonical_key_text(&format!("\n{kept} ")), kept);
        }
        let long = canonical_key_text(&messy);
        assert_eq!(long.capacity(), String::with_capacity(phrase.len()).capacity(), "the buffer was reallocated");
    }

    /// The normalizer's one buffer is exactly as long as the normalized
    /// phrase and was never reallocated, for 12 and 24 words in mixed case
    /// and whitespace.
    #[test]
    fn normalize_mnemonic_fills_its_buffer_without_reallocating() {
        let ones = bip39::Mnemonic::from_entropy(&[0xffu8; 32]).unwrap();
        let twelve = bip39::Mnemonic::parse(MNEMONIC).unwrap();
        for m in [&twelve, &ones] {
            let want = mnemonic_phrase(m);
            let messy: String = want
                .split(' ')
                .enumerate()
                .map(|(i, w)| if i % 2 == 0 { w.to_uppercase() } else { w.to_string() })
                .collect::<Vec<_>>()
                .join(" \t\n  ");
            let messy = format!("\n  {messy}\t ");
            let got = normalize_mnemonic(&messy);
            assert_eq!(got.as_str(), want.as_str());
            assert_eq!(got.capacity(), String::with_capacity(want.len()).capacity(), "the normalized buffer was reallocated");
            assert_eq!(got.capacity(), got.len());
        }
    }

    /// The normalized phrase is built from tabs, newlines, repeated spaces
    /// and mixed case alike.
    #[test]
    fn mnemonic_parse_normalizes_whitespace_and_case() {
        let messy = format!("  {}\t\n", MNEMONIC.replace(' ', " \t\n ").to_uppercase());
        let KeyMaterial::Mnemonic(m) = parse_key_material(&messy, Network::Regtest).unwrap() else {
            panic!("not a mnemonic");
        };
        assert_eq!(m.to_string(), MNEMONIC);
    }

    /// DISPLAY-OWNER anchor-set sourcing (notes-core rev 6e36a23, EDGE
    /// RULE from review): an archived notebook must be EXCLUDED from
    /// `notebook_spks` — its spk must never be able to anchor/suppress a
    /// note in a sibling active notebook — and the surviving set stays in
    /// notebook-index order.
    #[test]
    fn active_notebook_spks_excludes_archived_and_keeps_index_order() {
        let net = Network::Regtest;
        let material = parse_key_material(MNEMONIC, net).unwrap();
        let mut ix = NotebookIndex::new();
        ix.ensure(0, 0);
        ix.ensure(0, 1);
        ix.ensure(0, 2);
        ix.set_archived(0, 1, true); // notebook 1 archived — must drop out

        let spks = active_notebook_spks(&material, net, 0, &ix);

        let spk0 = notes_core::address::p2tr_script_pubkey(
            &realize(&material, net, 0, 0).unwrap().output_x(),
        );
        let spk1 = notes_core::address::p2tr_script_pubkey(
            &realize(&material, net, 0, 1).unwrap().output_x(),
        );
        let spk2 = notes_core::address::p2tr_script_pubkey(
            &realize(&material, net, 0, 2).unwrap().output_x(),
        );

        assert_eq!(spks, vec![spk0, spk2], "archived notebook 1 excluded; 0 then 2, index order");
        assert!(!spks.contains(&spk1), "the archived notebook's spk must never appear");
    }

    /// A different account's notebooks never leak into this one's set —
    /// no cross-account anchor stealing.
    #[test]
    fn active_notebook_spks_is_scoped_to_the_requested_account() {
        let net = Network::Regtest;
        let material = parse_key_material(MNEMONIC, net).unwrap();
        let mut ix = NotebookIndex::new();
        ix.ensure(0, 0);
        ix.ensure(1, 0);

        let spks = active_notebook_spks(&material, net, 0, &ix);
        let acct1_spk = notes_core::address::p2tr_script_pubkey(
            &realize(&material, net, 1, 0).unwrap().output_x(),
        );
        assert_eq!(spks.len(), 1, "only account 0's notebook");
        assert!(!spks.contains(&acct1_spk), "account 1's notebook must not appear");
    }

    // ----- dice-roll entropy -------------------------------------------------

    /// The 100 rolls verified end-to-end on 2026-08-02: typed into a hardware
    /// signer's dice flow, whose screen rendered this exact SHA256 live, and
    /// cross-checked against the published `rolls.py` / `rolls12.py` tools and
    /// an independent BIP-39 implementation. If this test ever fails, our
    /// derivation has diverged from the thing users verify against by hand.
    const DICE_100: &str = "3245351523344141152223146445164562513143564522445342664341333225131663413444265643634225653623453213";
    const DICE_100_SHA256: &str =
        "0b729af1cadf8aefd0c7dfbdf6ce32f6337f9ab85e9e8bf1ac675d8194c0cd74";
    const DICE_100_W24: &str = "arena network round noble weather jewel drink winner sadness reopen million unaware dawn snap thumb stable message miracle border roast bone gather cupboard network";
    const DICE_100_W12: &str = "arena network round noble weather jewel drink winner sadness reopen million umbrella";

    #[test]
    fn dice_vectors_match_published_tools() {
        assert_eq!(hex::encode(dice_entropy(DICE_100).unwrap()), DICE_100_SHA256);
        assert_eq!(mnemonic_from_dice(DICE_100, 24).unwrap().to_string(), DICE_100_W24);
        assert_eq!(mnemonic_from_dice(DICE_100, 12).unwrap().to_string(), DICE_100_W12);
    }

    #[test]
    fn dice_entropy_is_plain_sha256_of_the_digits() {
        // The property the whole mode rests on: reproducible off-device with
        // nothing but a hash function. No CSPRNG, no salt, no device state.
        use sha2::{Digest, Sha256};
        for rolls in ["1", "123456", DICE_100] {
            assert_eq!(
                dice_entropy(rolls).unwrap().to_vec(),
                Sha256::digest(rolls.as_bytes()).to_vec(),
                "dice entropy must be exactly sha256(ascii digits)"
            );
        }
        // Zero rolls is the empty-string hash — the same value a hardware
        // signer shows before the first roll, which is what proves it starts
        // from nothing rather than from device randomness.
        assert_eq!(
            hex::encode(dice_entropy("").unwrap()),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn dice_is_deterministic_unlike_the_csprng_path() {
        // Positive control, mirroring how this was proven on the device: the
        // same rolls twice must be identical, AND the CSPRNG path must not be
        // — otherwise "deterministic" would be a property of the test, not of
        // the dice derivation.
        let a = mnemonic_from_dice(DICE_100, 24).unwrap().to_string();
        let b = mnemonic_from_dice(DICE_100, 24).unwrap().to_string();
        assert_eq!(a, b);
        let r1 = generate_mnemonic(24).unwrap().to_string();
        let r2 = generate_mnemonic(24).unwrap().to_string();
        assert_ne!(r1, r2, "CSPRNG path repeated itself — the control is broken");
        assert_ne!(a, r1);
    }

    #[test]
    fn dice_12_is_the_24_entropy_truncated() {
        // Same rolls, both lengths: 12 words is the first 16 bytes of the same
        // hash, so the leading words coincide and only the checksum word
        // differs. (Observed on the device; asserted here so the truncation
        // rule can't drift.)
        let w24: Vec<_> = DICE_100_W24.split(' ').collect();
        let w12: Vec<_> = DICE_100_W12.split(' ').collect();
        assert_eq!(w24[..11], w12[..11]);
        assert_ne!(w24[11], w12[11]);
    }

    // ---- the device's randomness with the rolls mixed in ----

    /// The rule written out: SHA-256(random bytes, then the digits).
    fn by_hand(csprng: &[u8; 32], rolls: &str, bytes: usize) -> String {
        use sha2::{Digest, Sha256};
        let mut input = csprng.to_vec();
        input.extend_from_slice(rolls.as_bytes());
        bip39::Mnemonic::from_entropy_in(bip39::Language::English, &Sha256::digest(&input)[..bytes]).unwrap().to_string()
    }

    const RANDOM: [u8; 32] = [7u8; 32];
    const MIXED_NO_ROLLS_W24: &str = "entry lock toe organ polar memory elite deny inherit luxury mountain human comic put quantum select clown bachelor token enlist small harsh fatal buddy";
    const MIXED_100_W24: &str = "palm usual shrimp swim search small merry pole surprise sister human bike toilet omit frozen nasty inside casual middle school hungry orphan clump exile";

    #[test]
    fn dice_mixed_vectors() {
        let mixed = |csprng: &[u8; 32], rolls: &str| dice_mixed_with(csprng, rolls, 24).unwrap().to_string();
        assert_eq!(mixed(&RANDOM, ""), MIXED_NO_ROLLS_W24);
        assert_eq!(mixed(&RANDOM, DICE_100), MIXED_100_W24);
        for rolls in ["", "1", "666666666666", DICE_100] {
            for (words, bytes) in [(12, 16), (18, 24), (24, 32)] {
                assert_eq!(dice_mixed_with(&RANDOM, rolls, words).unwrap().to_string(), by_hand(&RANDOM, rolls, bytes));
            }
        }
        // Each part alone changes the key: every roll, and the random bytes.
        let mut seen = std::collections::HashSet::new();
        for rolls in ["", "1", "2", "11", "12", "21", DICE_100, &DICE_100[..99]] {
            for last in [7, 8] {
                let mut csprng = RANDOM;
                csprng[31] = last;
                assert!(seen.insert(mixed(&csprng, rolls)), "{rolls:?} {last}");
            }
        }
        assert!(matches!(dice_mixed_with(&RANDOM, "127", 24), Err(Error::Dice(_))));
        assert!(matches!(dice_mixed_with(&RANDOM, "12", 15), Err(Error::MnemonicWordCount(15))));
    }

    /// What ships draws new bytes each time, and neither way of using the
    /// rolls gives the key of the other.
    #[test]
    fn dice_mixed_and_dice_only_do_not_meet() {
        let only = mnemonic_from_dice(DICE_100, 24).unwrap().to_string();
        assert_eq!(only, DICE_100_W24);
        for rolls in ["", DICE_100] {
            let (a, b) = (mnemonic_from_dice_mixed(rolls, 24).unwrap(), mnemonic_from_dice_mixed(rolls, 24).unwrap());
            assert_eq!(a.word_count(), 24);
            assert_ne!(a, b, "the same key twice: no randomness in it");
            assert_ne!(a.to_string(), only);
        }
        // The rolls alone, or with zeros for the random bytes, are not it.
        assert_ne!(dice_mixed_with(&[0; 32], DICE_100, 24).unwrap().to_string(), only);
        assert!(mnemonic_from_dice("", 24).is_err(), "dice only still needs its rolls");
    }

    #[test]
    fn dice_patterns() {
        let table: &[(&str, bool)] = &[
            ("", false),
            ("1", false),
            // One number.
            ("666666", false),
            ("6666666", true),
            ("2416666666351", true),
            ("1111112111111", false),
            // Up and down, over 6 and 1.
            ("1234561", false),
            ("12345612", true),
            ("56123456", true),
            ("654321", false),
            ("65432165", true),
            ("21654321", true),
            ("1234543212345", false),
            // A short sequence over and over.
            ("121212121", false),
            ("1212121212", true),
            ("1231231231", false),
            ("12312312312", true),
            ("112233112233", false),
            ("11223311223311", true),
            ("3524613524613524", true),
            // Twelve rolls once more: eight of them are enough.
            ("35246125143635246125", true),
            ("3524612514363524612", false),
            // Thirteen: longer than what is looked for.
            ("35246125143633524612514363", false),
            (DICE_100, false),
        ];
        for (rolls, want) in table {
            assert_eq!(dice_has_pattern(rolls), *want, "{rolls}");
        }
        // Wherever it stands in honest rolls.
        for at in [0, 1, 50, 99, 100] {
            for bad in ["5555555", "12345612", "421421421421"] {
                assert!(dice_has_pattern(&format!("{}{bad}{}", &DICE_100[..at], &DICE_100[at..])), "{bad} at {at}");
            }
        }
    }

    /// `n` rolls of a fair die that never changes (splitmix64).
    fn fair_rolls(state: &mut u64, n: usize) -> String {
        (0..n)
            .map(|_| {
                *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
                let mut z = *state;
                z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                char::from(b'1' + ((z ^ (z >> 31)) % 6) as u8)
            })
            .collect()
    }

    /// The measured rates, on fewer sequences: at 99 rolls below 1 in 200,
    /// and not zero, or the warning would be looking for nothing.
    #[test]
    fn honest_rolls_rarely_hold_a_pattern() {
        const TRIALS: usize = 60_000;
        let mut state = 1;
        for (n, one_in) in [(50, 813.0), (75, 514.0), (99, 375.0)] {
            let hits = (0..TRIALS).filter(|_| dice_has_pattern(&fair_rolls(&mut state, n))).count();
            let expected = TRIALS as f64 / one_in;
            assert!((hits as f64 - expected).abs() < 4.0 * expected.sqrt(), "{n} rolls: {hits} of {TRIALS}, expected {expected:.0}");
            assert!(hits * 200 < TRIALS, "{n} rolls: more than 1 in 200");
        }
    }

    #[test]
    fn dice_min_rolls_matches_published_thresholds() {
        assert_eq!(dice_min_rolls(12).unwrap(), 50);
        assert_eq!(dice_min_rolls(18).unwrap(), 75);
        assert_eq!(dice_min_rolls(24).unwrap(), 99);
        // 99 rolls is 255.9 bits: the published 24-word threshold rounds DOWN
        // at 256. Guard the constant so nobody "fixes" it to 100.
        const { assert!((99.0 * BITS_PER_ROLL) < 256.0) };
        const { assert!((100.0 * BITS_PER_ROLL) > 256.0) };
        const { assert!((50.0 * BITS_PER_ROLL) > 128.0) };
        const { assert!((75.0 * BITS_PER_ROLL) > 192.0) };
    }

    #[test]
    fn dice_rejects_short_and_bad_input() {
        // Too few rolls is refused, not warned about: with dice the rolls ARE
        // the entropy.
        let short = "123456".repeat(8); // 48 rolls
        assert!(matches!(mnemonic_from_dice(&short, 12), Err(Error::Dice(_))));
        assert!(mnemonic_from_dice(&"123456".repeat(9), 12).is_ok()); // 54
        // A typo reports the character, not the length, even when both are wrong.
        match mnemonic_from_dice("127", 12) {
            Err(Error::Dice(m)) => assert!(m.contains('7'), "{m}"),
            other => panic!("expected a charset error, got {other:?}"),
        }
        assert!(matches!(mnemonic_from_dice(DICE_100, 15), Err(Error::MnemonicWordCount(15))));
    }

    #[test]
    fn dice_face_counts_tally() {
        assert_eq!(dice_face_counts("123456"), [1, 1, 1, 1, 1, 1]);
        assert_eq!(dice_face_counts("111"), [3, 0, 0, 0, 0, 0]);
        let c = dice_face_counts(DICE_100);
        assert_eq!(c.iter().sum::<usize>(), 100);
    }

    #[test]
    fn dice_covers_18_words_too() {
        // 18 words isn't in the published dice tools (they only ship 12/24),
        // but the app offers an 18-word door so it must work — same rule,
        // truncated to 24 bytes. Pinned so the truncation can't drift.
        let m = mnemonic_from_dice(DICE_100, 18).unwrap();
        assert_eq!(m.word_count(), 18);
        let entropy = dice_entropy(DICE_100).unwrap();
        let expect = bip39::Mnemonic::from_entropy_in(bip39::Language::English, &entropy[..24])
            .unwrap()
            .to_string();
        assert_eq!(m.to_string(), expect);
        // Shares the leading words with 12/24 for the same rolls, since all
        // three truncate one hash.
        let w18: Vec<_> = m.to_string().split(' ').map(String::from).collect();
        assert_eq!(w18[..11], DICE_100_W12.split(' ').collect::<Vec<_>>()[..11]);
        // And its own threshold is enforced.
        assert!(matches!(mnemonic_from_dice(&"123456".repeat(12), 18), Err(Error::Dice(_)))); // 72
        assert!(mnemonic_from_dice(&"123456".repeat(13), 18).is_ok()); // 78
    }
}
