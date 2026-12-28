//! X-Wing, draft-connolly-cfrg-xwing-kem-11 (8.9): the key pair from its 32-byte
//! seed, over `ml-kem` and `x25519-dalek`. And X25519 alone, for the proof keys
//! of 3.2.
//!
//! Only the seed is ever kept. The ML-KEM key is made from it for each use, and
//! wiped. What the libraries leave on the stack while they compute is not wiped.
//! Sealing and opening are not here yet. Opening starts from [`XWingKey::expand`],
//! sealing from the key of a [`super::card::Card`], which passed the checks.

use ml_kem::array::Array;
use ml_kem::{DecapsulationKey, FromSeed, KeyExport, MlKem768};
use shake::digest::{ExtendableOutput, Update, XofReader};
use shake::Shake256;
use x25519_dalek::{x25519, X25519_BASEPOINT_BYTES};
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::pq::{check_ek, MlKemAlg};

pub const RECEIVE_KEY_LEN: usize = ML_KEM_LEN + X25519_LEN;
const ML_KEM_LEN: usize = 1_184;
pub(super) const X25519_LEN: usize = 32;
/// `d || z` of ML-KEM (FIPS 203).
const ML_KEM_SEED_LEN: usize = 64;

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
struct Expanded {
    ml_kem: DecapsulationKey<MlKem768>,
    x25519: Zeroizing<[u8; X25519_LEN]>,
}

impl XWingKey {
    pub(super) fn from_seed(seed: &[u8; 32]) -> Self {
        XWingKey { seed: *seed }
    }

    /// `expandDecapsulationKey`: SHAKE-256 of the seed, 96 bytes; the first 64 make
    /// the ML-KEM key, the last 32 are the X25519 key.
    fn expand(&self) -> Expanded {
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
