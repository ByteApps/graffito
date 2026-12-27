//! Published vectors for the hash, HMAC, HKDF, Argon2id, ChaCha20-Poly1305
//! and Schnorr code we ship. Recorded and passed under k256 0.13, sha2 0.10,
//! hmac 0.12, hkdf 0.12, ripemd 0.1, argon2 0.5 and chacha20poly1305 0.10; a
//! crate update must pass them with no value changed.
//!
//! Inside the crate so `seal_with_nonce_aad`, the code path of every private
//! note, is what the XChaCha20-Poly1305 vector tests.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::ChaCha20Poly1305;
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use ripemd::Ripemd160;
use sha2::{Digest, Sha256, Sha512};

use crate::crypt::{open_aad, seal_with_nonce_aad};
use crate::sign::{schnorr_sign, schnorr_verify};

fn un(s: &str) -> Vec<u8> {
    hex::decode(s).unwrap()
}

fn arr<const N: usize>(s: &str) -> [u8; N] {
    un(s).try_into().unwrap()
}

/// Bytes `from..=to`, as the RFCs write their long inputs.
fn run(from: u8, to: u8) -> Vec<u8> {
    (from..=to).collect()
}

/// The one-block messages of FIPS 180-4 and of the RIPEMD-160 paper.
#[test]
fn hash_vectors() {
    assert_eq!(
        hex::encode(Sha256::digest(b"abc")),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        hex::encode(Sha512::digest(b"abc")),
        "ddaf35a193617abacc417349ae20413112e6fa4e89a97ea20a9eeee64b55d39a\
         2192992a274fc1a836ba3c23a3feebbd454d4423643ce80e2a9ac94fa54ca49f"
    );
    assert_eq!(hex::encode(Ripemd160::digest(b"abc")), "8eb208f7e05d987a9b044a8e98c6b087f15a0bfc");
}

/// RFC 4231, test cases 1, 2 and 6 (the last has a key longer than a block).
#[test]
fn rfc4231_hmac_sha512() {
    let cases = [
        (
            vec![0x0b; 20],
            &b"Hi There"[..],
            "87aa7cdea5ef619d4ff0b4241a1d6cb02379f4e2ce4ec2787ad0b30545e17cde\
             daa833b7d6b8a702038b274eaea3f4e4be9d914eeb61f1702e696c203a126854",
        ),
        (
            b"Jefe".to_vec(),
            b"what do ya want for nothing?",
            "164b7a7bfcf819e2e395fbe73b56e0a387bd64222e831fd610270cd7ea250554\
             9758bf75c05a994a6d034f65f8f0e6fdcaeab1a34d4a6b4b636e070a38bce737",
        ),
        (
            vec![0xaa; 131],
            b"Test Using Larger Than Block-Size Key - Hash Key First",
            "80b24263c7c1a3ebb71493c1dd7be8b49b46d1f41b4aeec1121b013783f8f352\
             6b56d037e05f2598bd0fd2215d6a1e5295e64f73f63f0aec8b915a985d786598",
        ),
    ];
    for (key, msg, want) in cases {
        let mut mac = <Hmac<Sha512> as KeyInit>::new_from_slice(&key).unwrap();
        mac.update(msg);
        assert_eq!(hex::encode(mac.finalize().into_bytes()), want);
    }
}

/// RFC 5869, appendix A.1 to A.3 (the SHA-256 cases).
#[test]
fn rfc5869_hkdf_sha256() {
    let cases = [
        (
            vec![0x0b; 22],
            run(0x00, 0x0c),
            run(0xf0, 0xf9),
            "077709362c2e32df0ddc3f0dc47bba6390b6c73bb50f9c3122ec844ad7c2b3e5",
            "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf\
             34007208d5b887185865",
        ),
        (
            run(0x00, 0x4f),
            run(0x60, 0xaf),
            run(0xb0, 0xff),
            "06a6b88c5853361a06104c9ceb35b45cef760014904671014a193f40c15fc244",
            "b11e398dc80327a1c8e7f78c596a49344f012eda2d4efad8a050cc4c19afa97c\
             59045a99cac7827271cb41c65e590e09da3275600c2f09b8367793a9aca3db71\
             cc30c58179ec3e87c14c01d5c1f3434f1d87",
        ),
        (
            vec![0x0b; 22],
            Vec::new(),
            Vec::new(),
            "19ef24a32c717b167f33a91d6f648bdf96596776afdb6377ac434c1c293ccb04",
            "8da4e775a563c18f715f802a063c5a31b8a11f5c5ee1879ec3454e5f3c738d2d\
             9d201395faa4b61a96c8",
        ),
    ];
    for (ikm, salt, info, want_prk, want_okm) in cases {
        let (prk, hk) = Hkdf::<Sha256>::extract(Some(&salt), &ikm);
        assert_eq!(hex::encode(prk), want_prk);
        let mut okm = vec![0u8; want_okm.len() / 2];
        hk.expand(&info, &mut okm).unwrap();
        assert_eq!(hex::encode(okm), want_okm);
    }
}

/// RFC 9106, section 5.3. It has a secret and associated data, which `pw_key`
/// does not take, so this calls the crate the way `pw_key` does.
#[test]
fn rfc9106_argon2id() {
    let mut params = argon2::ParamsBuilder::new();
    params.m_cost(32).t_cost(3).p_cost(4).output_len(32);
    params.data(argon2::AssociatedData::new(&[4; 12]).unwrap());
    let params = params.build().unwrap();
    let mut blocks = vec![argon2::Block::default(); params.block_count()];
    let argon2 = argon2::Argon2::new_with_secret(
        &[3; 8],
        argon2::Algorithm::Argon2id,
        argon2::Version::V0x13,
        params,
    )
    .unwrap();
    let mut tag = [0u8; 32];
    argon2.hash_password_into_with_memory(&[1; 32], &[2; 16], &mut tag, &mut blocks).unwrap();
    assert_eq!(
        hex::encode(tag),
        "0d640df58d78766c08c037a34a8b53c9d01ef0452d75b65eb52520e96b01e659"
    );
}

const SUNSCREEN: &[u8] = b"Ladies and Gentlemen of the class of '99: If I could offer you \
only one tip for the future, sunscreen would be it.";
const AEAD_AAD: &str = "50515253c0c1c2c3c4c5c6c7";

/// RFC 8439, section 2.8.2.
#[test]
fn rfc8439_chacha20_poly1305() {
    let key: [u8; 32] = run(0x80, 0x9f).try_into().unwrap();
    let nonce: [u8; 12] = arr("070000004041424344454647");
    let aad = un(AEAD_AAD);
    let sealed = ChaCha20Poly1305::new(&key.into())
        .encrypt(&nonce.into(), Payload { msg: SUNSCREEN, aad: &aad })
        .unwrap();
    assert_eq!(
        hex::encode(sealed),
        "d31a8d34648e60db7b86afbc53ef7ec2a4aded51296e08fea9e2b5a736ee62d6\
         3dbea45e8ca9671282fafb69da92728b1a71de0a9e060b2905d6a5b67ecd3b36\
         92ddbd7f2d778b8c9803aee328091b58fab324e4fad675945585808b4831d7bc\
         3ff4def08e4b7a9de576d26586cec64b61161ae10b594f09e26a7e902ecbd0600691"
    );
}

/// draft-irtf-cfrg-xchacha-03, appendix A.3.1, through our own seal and open.
#[test]
fn xchacha20_poly1305_draft_vector() {
    let key: [u8; 32] = run(0x80, 0x9f).try_into().unwrap();
    let nonce: [u8; 24] = run(0x40, 0x57).try_into().unwrap();
    let aad = un(AEAD_AAD);
    let blob = seal_with_nonce_aad(&key, &aad, &nonce, SUNSCREEN).unwrap();
    assert_eq!(blob[..24], nonce);
    assert_eq!(
        hex::encode(&blob[24..]),
        "bd6d179d3e83d43b9576579493c0e939572a1700252bfaccbed2902c21396cbb\
         731c7f1b0b4aa6440bf3a82f4eda7e39ae64c6708c54c216cb96b72e1213b452\
         2f8c9ba40db5d945b11b69b982c1bb9e3f3fac2bc369488f76b2383565d3fff9\
         21f9664c97637da9768812f615c68b13b52ec0875924c1c7987947deafd8780acf49"
    );
    assert_eq!(open_aad(&key, &aad, &blob).unwrap(), SUNSCREEN);
    let mut bad = blob;
    *bad.last_mut().unwrap() ^= 1;
    assert!(open_aad(&key, &aad, &bad).is_err());
}

/// The CSV of BIP-340, unedited. Our signer takes a 32-byte message only, so
/// the four rows with another length are left out.
#[test]
fn bip340_csv() {
    let (mut signed, mut verified) = (0, 0);
    for row in include_str!("../tests/vectors/bip340.csv").lines().skip(1) {
        let f: Vec<&str> = row.splitn(8, ',').collect();
        let [index, seckey, pubkey, aux, msg, sig, result, _comment] = f[..] else {
            panic!("row {row}");
        };
        if msg.len() != 64 {
            continue;
        }
        let (msg, sig): ([u8; 32], [u8; 64]) = (arr(msg), arr(sig));
        assert_eq!(schnorr_verify(&arr(pubkey), &msg, &sig), result == "TRUE", "row {index}");
        verified += 1;
        if !seckey.is_empty() {
            assert_eq!(schnorr_sign(&arr(seckey), &msg, &arr(aux)).unwrap(), sig, "row {index}");
            signed += 1;
        }
    }
    assert_eq!((signed, verified), (4, 15));
}
