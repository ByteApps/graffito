//! The types that hold a private key wipe it on drop. Compile-time checks:
//! without the wipe this file does not build.

use notes_core::bundle::Identity;
use notes_core::seeds::SpendingKey;
use notes_core::tx::MixedInput;
use zeroize::{Zeroize, ZeroizeOnDrop};

#[test]
fn key_types_wipe_on_drop() {
    fn wipes<T: ZeroizeOnDrop>() {}
    wipes::<Identity>();
    wipes::<MixedInput>();
    wipes::<SpendingKey>();
}

/// The wipe covers the signing key and the note key.
#[test]
fn an_identity_wipe_reaches_both_keys() {
    let mut id = Identity::from_leaf_secret(&[0x11; 32]).unwrap();
    assert!(id.tweaked_seckey != [0; 32] && id.enc_key != [0; 32]);
    id.zeroize();
    assert!(id.tweaked_seckey == [0; 32] && id.enc_key == [0; 32]);
}

/// The crates' own key holders wipe themselves too, and so does the state of
/// the hashes that seeds and keys go through. A `zeroize` feature that goes
/// missing on an update does not build here.
#[test]
fn cipher_signing_key_and_hash_state_wipe_on_drop() {
    fn wipes<T: ZeroizeOnDrop>() {}
    wipes::<chacha20poly1305::XChaCha20Poly1305>();
    wipes::<k256::ecdsa::SigningKey>();
    wipes::<sha2::Sha256>();
    wipes::<sha2::Sha512>();
    wipes::<ripemd::Ripemd160>();
}
