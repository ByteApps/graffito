//! `H` and `KDF` (2.2).

use hkdf::HkdfExtract;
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
pub(super) fn kdf(tag: &str, ikm: &[&[u8]], info: &[&[u8]]) -> Zeroizing<[u8; 32]> {
    let salt = [DOMAIN, tag].concat();
    let mut extract = HkdfExtract::<Sha256>::new(Some(salt.as_bytes()));
    for part in ikm {
        extract.input_ikm(part);
    }
    let (mut extracted, hkdf) = extract.finalize();
    extracted.as_mut_slice().zeroize();
    let mut out = Zeroizing::new([0; 32]);
    hkdf.expand_multi_info(info, &mut *out)
        .expect("32 bytes is a valid HKDF length");
    out
}
