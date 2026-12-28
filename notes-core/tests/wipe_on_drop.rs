//! The types that hold a private key wipe it on drop. Compile-time checks:
//! without the wipe this file does not build.

use notes_core::bip32::Xprv;
use notes_core::bundle::Identity;
use notes_core::note_format::contact_note::SentNoteKey;
use notes_core::note_format::inner::Content;
use notes_core::note_format::own_cards::{AllCardKeys, CardKeys, OwnCards, ProofKey};
use notes_core::note_format::self_note::{PrivateText, SelfNoteKey};
use notes_core::note_format::sender::ReceivedNote;
use notes_core::note_format::xwing::XWingKey;
use notes_core::seeds::SpendingKey;
use notes_core::tx::MixedInput;
use zeroize::{Zeroize, ZeroizeOnDrop};

#[test]
fn key_types_wipe_on_drop() {
    fn wipes<T: ZeroizeOnDrop>() {}
    wipes::<Identity>();
    wipes::<MixedInput>();
    wipes::<SpendingKey>();
    wipes::<Xprv>();
    wipes::<SelfNoteKey>();
    wipes::<PrivateText>();
    wipes::<XWingKey>();
    wipes::<ProofKey>();
    wipes::<CardKeys>();
    wipes::<AllCardKeys>();
    wipes::<SentNoteKey>();
    // The text of a private note, and the proof key that checks its sender.
    wipes::<Content>();
    wipes::<ReceivedNote>();
    // Not a private key, but the cards that are not published yet.
    wipes::<OwnCards>();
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
    wipes::<ml_kem::DecapsulationKey<ml_kem::MlKem512>>();
    wipes::<ml_kem::DecapsulationKey<ml_kem::MlKem768>>();
    wipes::<ml_kem::DecapsulationKey<ml_kem::MlKem1024>>();
    wipes::<ripemd::Ripemd160>();
    // The seed of an X-Wing key goes through it.
    wipes::<shake::Shake256>();
    // Both halves of its shared secret go through this one.
    wipes::<sha3::Sha3_256>();
}

/// HMAC (seed and key derivation) does not name the trait itself. It
/// holds two hash states and a buffer, nothing else, and each of them wipes.
#[test]
fn the_parts_of_an_hmac_wipe_on_drop() {
    // HMAC-SHA256 is the one inside HKDF.
    use hmac::digest::block_api::{Buffer, EagerHash};
    fn wipes<T: ZeroizeOnDrop>() {}
    wipes::<<sha2::Sha512 as EagerHash>::Core>();
    wipes::<Buffer<hmac::block_api::HmacCore<sha2::Sha512>>>();
    wipes::<<sha2::Sha256 as EagerHash>::Core>();
    wipes::<Buffer<hmac::block_api::HmacCore<sha2::Sha256>>>();
}
