//! Our secp256k1 code (k256 underneath) against libsecp256k1, through
//! rust-bitcoin: public keys, taproot tweaks, Schnorr signatures with fixed
//! aux randomness, ECDSA signatures with the RFC 6979 nonce, and ECDH must
//! have the same bytes. The keys are the edges of the range and hashes of a
//! counter.

use bitcoin::hashes::{sha256, Hash};
use bitcoin::secp256k1::{Keypair, Message, Parity, PublicKey, Scalar, Secp256k1, SecretKey};
use bitcoin::key::TapTweak;
use notes_core::dm::ecdh_shared_x;
use notes_core::keys::xonly_pubkey;
use notes_core::sign::schnorr_sign;
use notes_core::taproot::{taproot_tweak_pubkey, taproot_tweak_seckey};
use notes_core::tx::{Transaction, TxOut, Utxo};
use notes_core::wpkh::{bip143_sighash, p2wpkh_script_code, sign_p2wpkh_input};

fn hash(label: &str, i: u32) -> [u8; 32] {
    sha256::Hash::hash(format!("{label} {i}").as_bytes()).to_byte_array()
}

/// 1, 2, (n-1)/2, (n+1)/2, n-2, n-1, then 64 hashes.
fn keys() -> Vec<[u8; 32]> {
    let mut keys: Vec<[u8; 32]> = [
        "0000000000000000000000000000000000000000000000000000000000000001",
        "0000000000000000000000000000000000000000000000000000000000000002",
        "7fffffffffffffffffffffffffffffff5d576e7357a4501ddfe92f46681b20a0",
        "7fffffffffffffffffffffffffffffff5d576e7357a4501ddfe92f46681b20a1",
        "fffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd036413f",
        "fffffffffffffffffffffffffffffffebaaedce6af48a03bbfd25e8cd0364140",
    ]
    .iter()
    .map(|s| hex::decode(s).unwrap().try_into().unwrap())
    .collect();
    keys.extend((0..64).map(|i| hash("key", i)));
    keys
}

#[test]
fn public_keys_tweaks_and_schnorr_signatures_match() {
    let secp = Secp256k1::new();
    let mut parities = [0, 0];
    for (i, key) in keys().iter().enumerate() {
        let i = i as u32;
        let pair = Keypair::from_seckey_slice(&secp, key).unwrap();
        let (x, parity) = pair.x_only_public_key();
        assert_eq!(xonly_pubkey(key).unwrap(), (x.serialize(), parity == Parity::Odd));
        parities[usize::from(parity == Parity::Odd)] += 1;

        let tweaked = pair.tap_tweak(&secp, None).to_keypair();
        let (out_x, out_parity) = tweaked.x_only_public_key();
        assert_eq!(
            taproot_tweak_pubkey(&x.serialize(), None).unwrap(),
            (out_x.serialize(), out_parity.to_u8())
        );
        assert_eq!(taproot_tweak_seckey(key, None).unwrap(), tweaked.secret_bytes());

        let (msg, aux) = (hash("msg", i), hash("aux", i));
        for (k, pair) in [(*key, pair), (tweaked.secret_bytes(), tweaked)] {
            let want = secp.sign_schnorr_with_aux_rand(&Message::from_digest(msg), &pair, &aux);
            assert_eq!(schnorr_sign(&k, &msg, &aux).unwrap(), want.serialize());
        }
    }
    assert!(parities[0] > 10 && parities[1] > 10, "both parities: {parities:?}");
}

#[test]
fn ecdsa_signatures_match() {
    let secp = Secp256k1::new();
    for (i, key) in keys().iter().enumerate() {
        let tx = Transaction {
            version: 2,
            lock_time: 0,
            inputs: vec![Utxo { txid: hash("txid", i as u32), vout: i as u32, value: 77_000 }],
            outputs: vec![TxOut { value: 330, script_pubkey: vec![0x51; 34] }],
            witnesses: Vec::new(),
        };
        let secret = SecretKey::from_slice(key).unwrap();
        let pubkey = secret.public_key(&secp).serialize();
        let hash160 = bitcoin::hashes::hash160::Hash::hash(&pubkey).to_byte_array();
        let sighash = bip143_sighash(&tx, 0, &p2wpkh_script_code(&hash160));
        let mut want = secp.sign_ecdsa(&Message::from_digest(sighash), &secret).serialize_der().to_vec();
        want.push(1);
        assert_eq!(sign_p2wpkh_input(&tx, 0, key).unwrap(), vec![want, pubkey.to_vec()]);
    }
}

#[test]
fn ecdh_matches() {
    let secp = Secp256k1::new();
    let keys = keys();
    for (i, key) in keys.iter().enumerate() {
        let peer = SecretKey::from_slice(&keys[(i + 7) % keys.len()]).unwrap();
        let (peer_x, _) = peer.x_only_public_key(&secp);
        let shared = PublicKey::from_x_only_public_key(peer_x, Parity::Even)
            .mul_tweak(&secp, &Scalar::from_be_bytes(*key).unwrap())
            .unwrap();
        assert_eq!(
            ecdh_shared_x(key, &peer_x.serialize()).unwrap(),
            shared.x_only_public_key().0.serialize()
        );
    }
}
