//! X-Wing, draft-connolly-cfrg-xwing-kem-11 (8.9): the key pair from its 32-byte
//! seed, encapsulation and decapsulation, over `ml-kem` and `x25519-dalek`. And
//! X25519 alone, for the sender proof (3.2, 8.5).
//!
//! Only the seed is ever kept. The ML-KEM key is made from it for each use, and
//! wiped. What the libraries leave on the stack while they compute is not wiped.
//! Nothing here draws random bytes: an [`EncapsSeed`] comes from [`Draws`].

use ml_kem::array::Array;
use ml_kem::{
    Ciphertext, Decapsulate, DecapsulationKey, EncapsulationKey, FromSeed, Key, KeyExport, MlKem768,
};
use sha3::{Digest, Sha3_256};
use shake::digest::{ExtendableOutput, Update, XofReader};
use shake::Shake256;
use x25519_dalek::{x25519, X25519_BASEPOINT_BYTES};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use super::sealing::{same, Draws};
use crate::pq::{check_ek, MlKemAlg};

pub const RECEIVE_KEY_LEN: usize = ML_KEM_LEN + X25519_LEN;
const ML_KEM_LEN: usize = 1_184;
pub(super) const X25519_LEN: usize = 32;
/// `d || z` of ML-KEM (FIPS 203).
const ML_KEM_SEED_LEN: usize = 64;
const ML_KEM_CIPHERTEXT_LEN: usize = 1_088;
pub(super) const CIPHERTEXT_LEN: usize = ML_KEM_CIPHERTEXT_LEN + X25519_LEN;
/// `XWingLabel`, the end of what the combiner hashes.
const LABEL: [u8; 6] = [0x5c, 0x2e, 0x2f, 0x2f, 0x5e, 0x5c];

/// 2^255 - 19, little-endian.
const P: [u8; 32] = {
    let mut p = [0xff; 32];
    p[0] = 0xed;
    p[31] = 0x7f;
    p
};

/// An X-Wing decapsulation key: `card_seed(g)` (3.2). Wiped on drop. No `Debug`
/// and no `Clone`.
///
/// ```compile_fail,E0277
/// fn shown<T: core::fmt::Debug>() {}
/// shown::<notes_core::note_format::xwing::XWingKey>();
/// ```
#[derive(Zeroize, ZeroizeOnDrop)]
pub struct XWingKey {
    pub(super) seed: [u8; 32],
}

/// What the seed stands for. Never stored: made for one use, wiped on drop.
pub(super) struct Expanded {
    ml_kem: DecapsulationKey<MlKem768>,
    x25519: Zeroizing<[u8; X25519_LEN]>,
}

/// The 64 bytes of one encapsulation, `eseed_i` (8.11). Only the draw of a sealing
/// makes one, and [`encaps`] uses it up. Wiped on drop.
#[derive(Zeroize, ZeroizeOnDrop)]
pub(super) struct EncapsSeed {
    ml_kem: [u8; 32],
    x25519: [u8; X25519_LEN],
}

impl EncapsSeed {
    pub(super) fn drawn(draws: &Draws<'_>, recipient: u8) -> Self {
        EncapsSeed {
            ml_kem: *draws.draw(&[b"kem", &[recipient]]),
            x25519: *draws.draw(&[b"dh", &[recipient]]),
        }
    }

    /// The deterministic form, for the vectors.
    #[cfg(test)]
    pub(super) fn for_test(bytes: &[u8; 64]) -> Self {
        let (ml_kem, x25519) = bytes.split_at(32);
        EncapsSeed {
            ml_kem: ml_kem.try_into().unwrap(),
            x25519: x25519.try_into().unwrap(),
        }
    }
}

pub(super) type SharedSecret = Zeroizing<[u8; 32]>;

/// `EncapsulateDerand`: the shared secret and its ciphertext. `None` if `key` fails
/// the check of FIPS 203, section 7.2, or X25519 gives zero. Neither happens with
/// the key of a [`super::card::Card`].
pub(super) fn encaps(
    key: &[u8; RECEIVE_KEY_LEN],
    seed: EncapsSeed,
) -> Option<(SharedSecret, [u8; CIPHERTEXT_LEN])> {
    if !ml_kem_half_ok(key) {
        return None;
    }
    let ml_kem = Key::<EncapsulationKey<MlKem768>>::try_from(&key[..ML_KEM_LEN]).ok()?;
    let ml_kem = EncapsulationKey::<MlKem768>::new(&ml_kem).ok()?;
    let m = Zeroizing::new(Array(seed.ml_kem));
    // Both are wiped: the library gives the secret only together with the ciphertext.
    let ml_kem_out = Zeroizing::new(ml_kem.encapsulate_deterministic(&m));
    let (ml_kem_ciphertext, ml_kem_secret) = &*ml_kem_out;

    let mut ciphertext = [0; CIPHERTEXT_LEN];
    let (first, last) = ciphertext.split_at_mut(ML_KEM_CIPHERTEXT_LEN);
    first.copy_from_slice(ml_kem_ciphertext);
    let last: &mut [u8; X25519_LEN] = last.try_into().expect("32 bytes are left");
    write_x25519_public(&seed.x25519, last);

    let x25519_public = x25519_half(key);
    let x25519_secret = x25519_shared(&seed.x25519, x25519_public)?;
    let shared = combine(ml_kem_secret, &x25519_secret, last, x25519_public);
    Some((shared, ciphertext))
}

impl Expanded {
    /// `None` if X25519 gives zero: then this key does not fit (8.7, step 3). The
    /// draft leaves that open. For a foreign or damaged ciphertext this gives some
    /// other secret; the tag of the wrap is what tells.
    pub(super) fn decaps(&self, ciphertext: &[u8; CIPHERTEXT_LEN]) -> Option<SharedSecret> {
        let (ml_kem, x25519) = ciphertext.split_at(ML_KEM_CIPHERTEXT_LEN);
        let ml_kem = Ciphertext::<MlKem768>::try_from(ml_kem).expect("the length of ML-KEM");
        let x25519 = x25519.try_into().expect("32 bytes are left");
        let ml_kem_secret = Zeroizing::new(self.ml_kem.decapsulate(&ml_kem));
        let x25519_secret = x25519_shared(&self.x25519, x25519)?;
        let mut public = [0; X25519_LEN];
        write_x25519_public(&self.x25519, &mut public);
        Some(combine(&ml_kem_secret, &x25519_secret, x25519, &public))
    }
}

/// `Combiner`: SHA3-256 of the two secrets, then the X25519 ciphertext and public key.
fn combine(
    ml_kem_secret: &[u8],
    x25519_secret: &[u8; X25519_LEN],
    x25519_ciphertext: &[u8; X25519_LEN],
    x25519_public: &[u8; X25519_LEN],
) -> SharedSecret {
    let mut hash = Sha3_256::new();
    Digest::update(&mut hash, ml_kem_secret);
    Digest::update(&mut hash, x25519_secret);
    Digest::update(&mut hash, x25519_ciphertext);
    Digest::update(&mut hash, x25519_public);
    Digest::update(&mut hash, LABEL);
    let mut shared = Zeroizing::new([0; 32]);
    hash.finalize_into((&mut *shared).into());
    shared
}

impl XWingKey {
    pub(super) fn from_seed(seed: &[u8; 32]) -> Self {
        XWingKey { seed: *seed }
    }

    /// `expandDecapsulationKey`: SHAKE-256 of the seed, 96 bytes; the first 64 make
    /// the ML-KEM key, the last 32 are the X25519 key.
    pub(super) fn expand(&self) -> Expanded {
        let mut hash = Shake256::default();
        hash.update(&self.seed);
        let mut out = hash.finalize_xof();
        let mut ml_kem_seed: Zeroizing<Array<u8, _>> = Zeroizing::new(Array([0; ML_KEM_SEED_LEN]));
        out.read(ml_kem_seed.as_mut_slice());
        let mut x25519 = Zeroizing::new([0; X25519_LEN]);
        out.read(&mut *x25519);
        let (ml_kem, _) = MlKem768::from_seed(&ml_kem_seed);
        Expanded { ml_kem, x25519 }
    }

    /// Writes the public key: that of ML-KEM-768, then that of X25519. Into a place of
    /// the caller, because the key of a card that is not published is sensitive (7.3).
    pub fn write_public_key(&self, out: &mut [u8; RECEIVE_KEY_LEN]) {
        let key = self.expand();
        let (ml_kem, x25519) = out.split_at_mut(ML_KEM_LEN);
        ml_kem.copy_from_slice(&Zeroizing::new(key.ml_kem.encapsulation_key().to_bytes())[..]);
        write_x25519_public(&key.x25519, x25519.try_into().expect("32 bytes are left"));
    }
}

/// Writes X25519(secret, 9).
pub(super) fn write_x25519_public(secret: &[u8; X25519_LEN], out: &mut [u8; X25519_LEN]) {
    out.copy_from_slice(&*Zeroizing::new(x25519(*secret, X25519_BASEPOINT_BYTES)));
}

/// X25519 of an own secret and somebody else's public key. `None` if it is all zero,
/// which only a public key of small order gives (8.5, 8.9).
pub(super) fn x25519_shared(
    secret: &[u8; X25519_LEN],
    public: &[u8; X25519_LEN],
) -> Option<Zeroizing<[u8; X25519_LEN]>> {
    let shared = Zeroizing::new(x25519(*secret, *public));
    (!same(&*shared, &[0; X25519_LEN])).then_some(shared)
}

/// The key check of FIPS 203, section 7.2, on the ML-KEM half (7.4, check 3).
pub(super) fn ml_kem_half_ok(key: &[u8; RECEIVE_KEY_LEN]) -> bool {
    check_ek(MlKemAlg::MlKem768, &key[..ML_KEM_LEN]).is_ok()
}

pub(super) fn x25519_half(key: &[u8; RECEIVE_KEY_LEN]) -> &[u8; X25519_LEN] {
    key.last_chunk().expect("longer than its X25519 half")
}

/// Whether an X25519 public key is below 2^255 - 19 and not of small order (7.4,
/// checks 4 and 5). The library takes both kinds, so this looks at the bytes
/// first. Not for secrets.
pub(super) fn x25519_key_ok(key: &[u8; X25519_LEN]) -> bool {
    key.iter().rev().lt(P.iter().rev()) && x25519([0; 32], *key) != [0; 32]
}
