//! ML-KEM known answers: NIST ACVP vectors and full baselines recorded
//! under ml-kem 0.2.3. A crate update must pass them with no value changed.
//!
//! Inside the crate so the shipped `decapsulate` and `check_ek` are what is
//! tested. The shipped `encapsulate` draws its own randomness, so a fixed
//! `m` goes to the ml-kem crate directly, in `encapsulate_with` only.

use super::*;
use serde_json::Value;
use sha2::Digest;

const ALGS: [MlKemAlg; 3] = [MlKemAlg::MlKem512, MlKemAlg::MlKem768, MlKemAlg::MlKem1024];

/// The one place that calls the crate's API: adapt it on an update.
fn encapsulate_with(alg: MlKemAlg, ek: &[u8], m: [u8; 32]) -> (Vec<u8>, [u8; 32]) {
    with_alg!(alg, K => {
        let enc: Key<EncapsulationKey<K>> = Array::try_from(ek).unwrap();
        let ek = EncapsulationKey::<K>::new(&enc).unwrap();
        let (ct, ss) = ek.encapsulate_deterministic(&b32_from(m));
        (ct.as_slice().to_vec(), ss.as_slice().try_into().unwrap())
    })
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

fn expanded(kp: &MlKemKeypair) -> Vec<u8> {
    match &kp.expanded_secret() {
        MlKemSecret::Expanded(dk) => dk.clone(),
        MlKemSecret::Seed(_) => panic!("expected the expanded form"),
    }
}

fn acvp() -> Vec<(MlKemAlg, Value)> {
    let file: Value =
        serde_json::from_str(include_str!("../tests/vectors/mlkem_acvp.json")).unwrap();
    let sets = file["sets"].as_array().unwrap();
    assert_eq!(sets.len(), ALGS.len());
    ALGS.into_iter()
        .zip(["ML-KEM-512", "ML-KEM-768", "ML-KEM-1024"])
        .map(|(alg, name)| {
            let set = sets.iter().find(|s| s["parameterSet"] == name).expect(name);
            (alg, set.clone())
        })
        .collect()
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or_else(|| panic!("no {key}"))
}

fn bytes(v: &Value, key: &str) -> Vec<u8> {
    hex::decode(text(v, key)).unwrap()
}

#[test]
fn acvp_key_generation() {
    for (alg, set) in acvp() {
        let t = &set["keyGen"];
        let seed: [u8; 64] = [bytes(t, "d"), bytes(t, "z")].concat().try_into().unwrap();
        let kp = MlKemKeypair::from_seed(alg, &seed);
        assert_eq!(sha(kp.ek()), text(t, "ek_sha256"), "{alg:?} ek");
        assert_eq!(sha(&expanded(&kp)), text(t, "dk_sha256"), "{alg:?} dk");
    }
}

#[test]
fn acvp_encapsulation() {
    for (alg, set) in acvp() {
        let t = &set["encapsulation"];
        let (ct, ss) =
            encapsulate_with(alg, &bytes(t, "ek"), bytes(t, "m").try_into().unwrap());
        assert_eq!(sha(&ct), text(t, "c_sha256"), "{alg:?} ciphertext");
        assert_eq!(hex::encode(ss), text(t, "k"), "{alg:?} shared secret");
    }
}

/// One valid and one modified ciphertext per size. The modified one gives
/// FIPS 203's rejection secret, not an error.
#[test]
fn acvp_decapsulation_with_implicit_rejection() {
    for (alg, set) in acvp() {
        let cases = set["decapsulation"].as_array().unwrap();
        let reasons: Vec<&str> = cases.iter().map(|t| text(t, "reason")).collect();
        assert_eq!(reasons, ["valid decapsulation", "modified ciphertext"]);
        for t in cases {
            let ss = decapsulate(alg, &MlKemSecret::Expanded(bytes(t, "dk")), &bytes(t, "c"));
            assert_eq!(hex::encode(ss.unwrap()), text(t, "k"), "{alg:?} {}", t["reason"]);
        }
    }
}

#[test]
fn acvp_encapsulation_key_check() {
    for (alg, set) in acvp() {
        let cases = set["encapsulationKeyCheck"].as_array().unwrap();
        let passed: Vec<bool> = cases.iter().map(|t| t["testPassed"].as_bool().unwrap()).collect();
        assert_eq!(passed, [true, false]);
        for (t, pass) in cases.iter().zip(passed) {
            let ek = bytes(t, "ek");
            // The right length, so a refusal is the modulus check.
            assert_eq!(ek.len(), alg.ek_len());
            if pass {
                assert!(check_ek(alg, &ek).is_ok(), "{alg:?}");
                assert!(encapsulate(alg, &ek).is_ok(), "{alg:?}");
            } else {
                assert!(matches!(check_ek(alg, &ek), Err(Error::Decode(_))), "{alg:?}");
                assert!(matches!(encapsulate(alg, &ek), Err(Error::Decode(_))), "{alg:?}");
            }
        }
    }
}

/// Recorded under ml-kem 0.2.3 for d||z = 00..3f and m = 40..5f: SHA-256 of
/// the whole ek, dk and ct, then the shared secret, then the rejection
/// secret for the same ct with the lowest bit of its first byte flipped.
const BASELINES: [[&str; 5]; 3] = [
    [
        "3ae268dccc5456ac0d0f9b39257dc48fe081383b97c400512d712b739762daee",
        "17fb29b8c4baf74fb81eea15ffd583b3e37f5a5b8dcf6db96c72c3b3751d6f17",
        "81efe667826848514dcae46fc10cfd34f7b95ed6900e094f727c9e7cccc34df2",
        "14cace3e48771b316676afad2cfcfe8488daaa4fad954e57236caa3f24a42cf7",
        "32ee1fb3f7bd2915218e9c1b2d0d2da88f0edce6804278bab3a6123c5bb64fc4",
    ],
    [
        "0b7934c83125c788995e2ba6bd761e33046b3e40571be53e023309a29f398cc9",
        "dac268bde6a8dd238e9887117d6b664e7a7a9350ad6b7c08a948e504809572a5",
        "dbf4e9aa48b078ad46ec1c9c47bda8c2d2fec9d0e7a21bd48d2238a2abedb856",
        "9cddd089ffe70e3996e76f7c8d06746df34d07e8657bc0fcf2bb0e1c3084aea1",
        "dcfc80c6db46ff7028e3a4398651c063ae7a42c107a6dc8cb07141861698ab92",
    ],
    [
        "c7b8fa0aa471d5ae18922d6ccad5b31e1d84f92ae723abfd13747018740a8530",
        "3a2a676c5a242ee683cb6097c8f3e64fbef4d90267f9250ec2beab8f99621fad",
        "7c89743960f7c3d17bb69572e49de14fe0990c9113a0706963a8f4c7b39afcdf",
        "0ad8d1ea1b8dd788979b4379581218df9321bdce5567eca42ae6be7d395f1a54",
        "8f2c880890996c587aa500cf8b6da03372de706a9f96075744bb0956ea6fbaac",
    ],
];

#[test]
fn full_baselines_from_fixed_input() {
    let seed: [u8; 64] = std::array::from_fn(|i| i as u8);
    let m: [u8; 32] = std::array::from_fn(|i| 0x40 + i as u8);
    for (alg, want) in ALGS.into_iter().zip(BASELINES) {
        let kp = MlKemKeypair::from_seed(alg, &seed);
        let dk = expanded(&kp);
        let (ct, ss) = encapsulate_with(alg, kp.ek(), m);
        let mut bad = ct.clone();
        bad[0] ^= 1;
        let rejected = decapsulate(alg, &kp.secret(), &bad).unwrap();
        let got = [sha(kp.ek()), sha(&dk), sha(&ct), hex::encode(ss), hex::encode(rejected)];
        assert_eq!(got, want, "{alg:?}");
        // Both stored forms of the secret give the same answers.
        for secret in [kp.secret(), MlKemSecret::Expanded(dk)] {
            assert_eq!(decapsulate(alg, &secret, &ct).unwrap(), ss, "{alg:?}");
            assert_eq!(decapsulate(alg, &secret, &bad).unwrap(), rejected, "{alg:?}");
        }
    }
}

#[test]
fn wrong_lengths_are_refused() {
    for alg in ALGS {
        let kp = MlKemKeypair::from_seed(alg, &[7; 64]);
        let (ct, _) = encapsulate_with(alg, kp.ek(), [9; 32]);
        let dk = expanded(&kp);
        let longer = |b: &[u8]| [b, &[0]].concat();
        let refused = |e: Option<Error>| matches!(e, Some(Error::MlKemAlgMismatch));
        for ek in [kp.ek()[1..].to_vec(), longer(kp.ek())] {
            assert!(refused(check_ek(alg, &ek).err()), "{alg:?} ek");
        }
        for c in [ct[1..].to_vec(), longer(&ct)] {
            assert!(refused(decapsulate(alg, &kp.secret(), &c).err()), "{alg:?} ct");
        }
        for d in [dk[1..].to_vec(), longer(&dk)] {
            assert!(refused(decapsulate(alg, &MlKemSecret::Expanded(d), &ct).err()), "{alg:?} dk");
        }
    }
}

/// FIPS 203 §7.3: an expanded secret carries a hash of its public half. A
/// damaged one gives the answer of a note that does not open, no panic.
#[test]
fn a_damaged_expanded_secret_does_not_open() {
    for alg in ALGS {
        let kp = MlKemKeypair::from_seed(alg, &[7; 64]);
        let (ct, ss) = encapsulate_with(alg, kp.ek(), [9; 32]);
        let dk = expanded(&kp);
        // dk = secret vector || ek || hash of ek (32) || z (32)
        let hash = dk.len() - 64;
        for at in [hash, hash - alg.ek_len()] {
            let mut bad = dk.clone();
            bad[at] ^= 1;
            let got = decapsulate(alg, &MlKemSecret::Expanded(bad), &ct);
            assert!(matches!(got, Err(Error::DecryptFailed)), "{alg:?} byte {at}");
        }
        assert_eq!(decapsulate(alg, &MlKemSecret::Expanded(dk), &ct).unwrap(), ss, "{alg:?}");
    }
}
