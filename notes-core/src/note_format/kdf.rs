//! `H` and `KDF` (2.2).

use hkdf::HkdfExtract;
use hmac::digest::FixedOutput;
use hmac::{Hmac, KeyInit, Mac};
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, Zeroizing};

/// Every tag begins with this.
const DOMAIN: &str = "graffito/r1/";

/// `H(tag, data)`, with the parts of `data` in order.
pub(super) fn tagged_hash(tag: &str, data: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(DOMAIN);
    hash.update(tag);
    hash.update([0]);
    for part in data {
        hash.update(part);
    }
    hash.finalize().into()
}

/// `KDF(tag, ikm, info)`, with the parts of `ikm` and `info` in order. The
/// parts go in one by one, so no joined copy of a secret is made.
///
/// The expand step of RFC 5869 is written out here for its one block of 32
/// bytes, `HMAC(extracted, info || 01)`: the one in `hkdf` leaves a copy of the
/// output on the stack. This function wipes its copy of the extracted key and
/// has the output written straight into the wiped buffer. What the libraries
/// leave on the stack while they compute is not wiped.
pub(super) fn kdf(tag: &str, ikm: &[&[u8]], info: &[&[u8]]) -> Zeroizing<[u8; 32]> {
    let salt = [DOMAIN, tag].concat();
    let mut extract = HkdfExtract::<Sha256>::new(Some(salt.as_bytes()));
    for part in ikm {
        extract.input_ikm(part);
    }
    let (mut extracted, _) = extract.finalize();
    let mut mac =
        Hmac::<Sha256>::new_from_slice(&extracted).expect("HMAC takes a key of any length");
    extracted.as_mut_slice().zeroize();
    for part in info {
        mac.update(part);
    }
    mac.update(&[1]);
    let mut out = Zeroizing::new([0; 32]);
    mac.finalize_into((&mut *out).into());
    out
}
