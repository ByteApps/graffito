//! What `parse_mlkem_key` accepts and refuses, on fixed OpenPGP input.
//!
//! `fixtures/pgp/` holds one throwaway key; hashes of its extracted bytes
//! are recorded below. The other certificates are the same key with packets
//! added or changed. They are built here byte by byte, so they do not depend
//! on what the library is willing to write.

use app_core::pgp_import::{parse_mlkem_key, ImportError, MlKemSecretMaterial};
use app_core::pqkeys::set_contact_pq_key;
use app_core::store::Contact;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use pgp::composed::{Deserializable as _, SignedSecretKey};
use pgp::crypto::hash::HashAlgorithm;
use pgp::types::{Password, SignatureBytes, SigningKey as _};
use sha2::{Digest as _, Sha256};

const PUBLIC: &str = include_str!("fixtures/pgp/throwaway-public.asc");
const SECRET: &str = include_str!("fixtures/pgp/throwaway-secret.asc");

const SIG: u8 = 2;
const PRIMARY: u8 = 6;
const USER_ID: u8 = 13;
const SUBKEY: u8 = 14;

const BINDING: u8 = 0x18;
const BACK_SIGNATURE: u8 = 0x19;
const KEY_REVOKED: u8 = 0x20;
const SUBKEY_REVOKED: u8 = 0x28;

type Packet = (u8, Vec<u8>);

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The packets of an armored key (rpgp writes new-format headers).
fn packets(armored: &str) -> Vec<Packet> {
    let b64: String = armored
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('-') && !l.starts_with('=') && !l.contains(": "))
        .collect();
    let bin = STANDARD.decode(b64).unwrap();
    let mut rest = &bin[..];
    let mut out = Vec::new();
    while let [b0, l0, tail @ ..] = rest {
        assert_eq!(b0 & 0xc0, 0xc0);
        let (len, tail) = match *l0 {
            0..=191 => (*l0 as usize, tail),
            192..=223 => (((*l0 as usize - 192) << 8) + tail[0] as usize + 192, &tail[1..]),
            _ => (u32::from_be_bytes(tail[..4].try_into().unwrap()) as usize, &tail[4..]),
        };
        out.push((b0 & 0x3f, tail[..len].to_vec()));
        rest = &tail[len..];
    }
    out
}

fn binary(packets: &[Packet]) -> Vec<u8> {
    let mut out = Vec::new();
    for (tag, body) in packets {
        out.extend([0xc0 | tag, 0xff]);
        out.extend((body.len() as u32).to_be_bytes());
        out.extend(body);
    }
    out
}

fn armor(packets: &[Packet]) -> String {
    let b64 = STANDARD.encode(binary(packets));
    let lines: Vec<&str> = b64.as_bytes().chunks(64).map(|c| std::str::from_utf8(c).unwrap()).collect();
    format!("-----BEGIN PGP PUBLIC KEY BLOCK-----\n\n{}\n-----END PGP PUBLIC KEY BLOCK-----\n", lines.join("\n"))
}

fn mpi(bytes: &[u8]) -> Vec<u8> {
    let bytes = &bytes[bytes.iter().take_while(|b| **b == 0).count()..];
    let bits = bytes.first().map_or(0, |b| bytes.len() * 8 - b.leading_zeros() as usize);
    [&(bits as u16).to_be_bytes()[..], bytes].concat()
}

fn subpacket(typ: u8, data: &[u8]) -> Vec<u8> {
    assert!(data.len() < 190);
    [&[data.len() as u8 + 1, typ][..], data].concat()
}

fn expires_after(secs: u32) -> Vec<u8> {
    subpacket(9, &secs.to_be_bytes())
}

/// A v4 signature packet body. `signed` is the hashed material before the
/// signature's own part, `make` turns the digest into the signature's MPIs.
fn signature(typ: u8, alg: u8, signed: &[u8], hashed: &[u8], unhashed: &[u8], make: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let mut body = vec![4, typ, alg, 8];
    body.extend((hashed.len() as u16).to_be_bytes());
    body.extend(hashed);
    let trailer = [&[4, 0xff][..], &(body.len() as u32).to_be_bytes()].concat();
    let digest = Sha256::digest([signed, &body, &trailer].concat());
    body.extend((unhashed.len() as u16).to_be_bytes());
    body.extend(unhashed);
    body.extend(&digest[..2]);
    body.extend(make(&digest));
    body
}

fn framed(key: &[u8]) -> Vec<u8> {
    [&[0x99][..], &(key.len() as u16).to_be_bytes(), key].concat()
}

struct Throwaway {
    key: SignedSecretKey,
    /// Primary key, user ID and its signature, ML-KEM subkey, its binding.
    packets: Vec<Packet>,
    created: u32,
}

impl Throwaway {
    fn new() -> Self {
        let packets = packets(PUBLIC);
        assert_eq!(packets.iter().map(|p| p.0).collect::<Vec<_>>(), [PRIMARY, USER_ID, SIG, SUBKEY, SIG]);
        let created = u32::from_be_bytes(packets[3].1[1..5].try_into().unwrap());
        Self { key: SignedSecretKey::from_string(SECRET).unwrap().0, packets, created }
    }

    /// Signed by the key's own primary, `after` seconds after its creation.
    fn sign(&self, typ: u8, signed: &[u8], after: u32, hashed: &[u8], unhashed: &[u8]) -> Packet {
        let hashed = [&subpacket(2, &(self.created + after).to_be_bytes()), hashed].concat();
        let make = |digest: &[u8]| {
            let sig = self.key.primary_key.sign(&Password::empty(), HashAlgorithm::Sha256, digest).unwrap();
            let SignatureBytes::Mpis(mpis) = sig else { panic!("legacy Ed25519 signs with MPIs") };
            mpis.iter().flat_map(|m| mpi(m.as_ref())).collect()
        };
        (SIG, signature(typ, 22, signed, &hashed, unhashed, make))
    }

    /// A signature of `typ` over the ML-KEM subkey.
    fn over_subkey(&self, typ: u8, after: u32, hashed: &[u8]) -> Packet {
        self.sign(typ, &self.both(), after, hashed, &[])
    }

    fn both(&self) -> Vec<u8> {
        [framed(&self.packets[0].1), framed(&self.packets[3].1)].concat()
    }

    fn over_primary(&self, typ: u8, after: u32) -> Packet {
        self.sign(typ, &framed(&self.packets[0].1), after, &[], &[])
    }

    fn with(&self, more: &[Packet]) -> Vec<Packet> {
        [&self.packets[..], more].concat()
    }

    /// The certificate with these signatures in place of the binding.
    fn bound_by(&self, sigs: &[Packet]) -> String {
        armor(&[&self.packets[..4], sigs].concat())
    }

    /// The ML-KEM subkey under `primary`, bound by a signature that `mpis` is.
    fn under(&self, primary: Vec<u8>, alg: u8, mpis: Vec<u8>) -> String {
        let signed = [framed(&primary), framed(&self.packets[3].1)].concat();
        let hashed = subpacket(2, &(self.created + 9).to_be_bytes());
        let binding = signature(BINDING, alg, &signed, &hashed, &[], |_| mpis.clone());
        armor(&[(PRIMARY, primary), self.packets[1].clone(), self.packets[3].clone(), (SIG, binding)])
    }

    fn key_body(&self, alg: u8, material: &[u8]) -> Vec<u8> {
        [&[4][..], &self.created.to_be_bytes(), &[alg], material].concat()
    }
}

/// One byte after the signature, inside its packet.
fn trailing(mut p: Packet) -> Packet {
    p.1.push(0);
    p
}

fn cases() -> Vec<(&'static str, String)> {
    let t = Throwaway::new();
    // An X25519 subkey (algorithm 25) that is cut off.
    let broken = (SUBKEY, t.key_body(25, &[9; 5]));
    // An RSA subkey whose public exponent is larger than any library takes.
    let rsa = (SUBKEY, t.key_body(1, &[mpi(&[0xc1; 256]), mpi(&[1, 0, 0, 0, 0, 0, 0, 1])].concat()));
    let revoked = t.over_subkey(SUBKEY_REVOKED, 50, &[]);
    let expired = expires_after(1);
    let late = expires_after(4_000_000_000);
    let armored = armor(&t.packets);
    let v6 = [&[6][..], &t.created.to_be_bytes(), &[25, 0, 0, 0, 32], &[9; 32]].concat();
    let inner = signature(BACK_SIGNATURE, 22, &[], &[], &[], |_| [mpi(&[1]), mpi(&[1])].concat());
    let nested = signature(BACK_SIGNATURE, 22, &[], &[], &subpacket(32, &inner), |_| [mpi(&[1]), mpi(&[1])].concat());
    let wrong = signature(BINDING, 22, &[], &[], &[], |_| [mpi(&[1]), mpi(&[1])].concat());
    let embed = |s: &[u8]| t.bound_by(&[t.sign(BINDING, &t.both(), 9, &[], &subpacket(32, s))]);

    // The identity point as an Ed25519 key: R = identity, s = 0 is a signature
    // of anything, unless the check is strict.
    let mut identity = [0u8; 33];
    identity[..2].copy_from_slice(&[0x40, 1]);
    let ed_oid = hex::decode("092b06010401da470f01").unwrap();
    let ed = t.key_body(22, &[ed_oid, mpi(&identity)].concat());
    // DSA with g = y = 1: r = s = 1 is a signature of anything.
    let p = hex::decode(concat!(
        "86F5CA03DCFEB225063FF830A0C769B9DD9D6153AD91D7CE27F787C43278B447",
        "E6533B86B18BED6E8A48B784A14C252C5BE0DBF60B86D6385BD2F12FB763ED88",
        "73ABFD3F5BA2E0A8C0A59082EAC056935E529DAF7C610467899C77ADEDFC846C",
        "881870B7B19B2B58F9BE0521A17002E3BDD6B86685EE90B3D9A1B02B782B1779",
    ))
    .unwrap();
    let q = hex::decode("996F967F6C8E388D9E28D01E205FBA957A5698B1").unwrap();
    let dsa = t.key_body(17, &[mpi(&p), mpi(&q), mpi(&[1]), mpi(&[1])].concat());
    let small = t.key_body(17, &[mpi(&[7]), mpi(&[3]), mpi(&[2]), mpi(&[2])].concat());
    // The generator of P-256, compressed.
    let mut point = hex::decode("026b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296").unwrap();
    let ecdh = |point: &[u8]| {
        t.key_body(18, &[&hex::decode("082a8648ce3d030107").unwrap()[..], &mpi(point), &[3, 1, 8, 7]].concat())
    };
    let compressed = ecdh(&point);
    point.resize(65, 0);
    let padded = ecdh(&point);

    vec![
        ("public", PUBLIC.into()),
        ("secret", SECRET.into()),
        ("rebuilt", armored.clone()),
        ("rebound", t.bound_by(&[t.over_subkey(BINDING, 9, &[])])),
        ("broken subkey after", armor(&t.with(std::slice::from_ref(&broken)))),
        ("broken subkey before", armor(&[&t.packets[..3], &[broken.clone(), t.packets[4].clone()], &t.packets[3..]].concat())),
        ("binding only behind a broken subkey", t.bound_by(&[broken.clone(), t.packets[4].clone()])),
        ("unusable RSA subkey after", armor(&t.with(std::slice::from_ref(&rsa)))),
        ("unusable RSA subkey before", armor(&[&t.packets[..3], &[rsa.clone(), t.packets[4].clone()], &t.packets[3..]].concat())),
        ("binding only behind an unusable RSA subkey", t.bound_by(&[rsa.clone(), t.packets[4].clone()])),
        ("revocation behind an unusable RSA subkey", armor(&t.with(&[rsa.clone(), revoked.clone()]))),
        ("newer expired binding behind an unusable RSA subkey", armor(&t.with(&[rsa, t.over_subkey(BINDING, 60, &expired)]))),
        ("revocation", armor(&t.with(std::slice::from_ref(&revoked)))),
        ("revocation behind a broken subkey", armor(&t.with(&[broken.clone(), revoked.clone()]))),
        ("newer expired binding behind a broken subkey", armor(&t.with(&[broken.clone(), t.over_subkey(BINDING, 60, &expired)]))),
        ("trailing byte on the user id signature", {
            let mut p = t.packets.clone();
            p[2].1.push(0);
            armor(&p)
        }),
        ("trailing byte on the only binding", t.bound_by(&[trailing(t.packets[4].clone())])),
        ("trailing byte on the revocation", armor(&t.with(&[trailing(revoked.clone())]))),
        ("trailing byte on the key revocation", {
            let mut p = t.packets.clone();
            p.insert(1, trailing(t.over_primary(KEY_REVOKED, 50)));
            armor(&p)
        }),
        ("trailing byte on a newer expired binding", armor(&t.with(&[trailing(t.over_subkey(BINDING, 60, &expired))]))),
        ("trailing byte on another key's revocation", {
            let mut other = revoked.clone();
            *other.1.last_mut().unwrap() ^= 1;
            armor(&t.with(&[trailing(other)]))
        }),
        ("expired, then late", t.bound_by(&[t.over_subkey(BINDING, 9, &[expired.clone(), late.clone()].concat())])),
        ("late, then expired", t.bound_by(&[t.over_subkey(BINDING, 9, &[late.clone(), expired.clone()].concat())])),
        ("expired, then never", t.bound_by(&[t.over_subkey(BINDING, 9, &[expired.clone(), expires_after(0)].concat())])),
        ("never, then expired", t.bound_by(&[t.over_subkey(BINDING, 9, &[expires_after(0), expired.clone()].concat())])),
        ("late twice", t.bound_by(&[t.over_subkey(BINDING, 9, &[late.clone(), late].concat())])),
        ("never", t.bound_by(&[t.over_subkey(BINDING, 9, &expires_after(0))])),
        ("header in the middle of a line", format!("My key: {armored}")),
        ("text before the header line", format!("My key:\n{armored}")),
        ("header of 70 kB", armored.replacen("\n\n", &format!("\n{}\n", " ".repeat(70_000)), 1)),
        ("footer of 70 kB", armored.replace("\n-----END", &format!("{}\n-----END", "\n".repeat(70_000)))),
        ("v6 subkey under a v4 primary", armor(&t.with(&[(SUBKEY, v6)]))),
        ("one signature inside another", embed(&inner)),
        ("nested embedded signatures", embed(&nested)),
        ("embedded signature of another type", embed(&wrong)),
        ("forged under an identity Ed25519 key", t.under(ed, 22, [mpi(&[&[1][..], &[0; 31]].concat()), mpi(&[])].concat())),
        ("forged under a DSA key with g = 1", t.under(dsa, 17, [mpi(&[1]), mpi(&[1])].concat())),
        ("forged under a DSA key with q = 3", t.under(small.clone(), 17, [mpi(&[1]), mpi(&[1])].concat())),
        ("forged under a DSA key with q = 3, s = 2", t.under(small, 17, [mpi(&[1]), mpi(&[2])].concat())),
        ("subkey with a compressed point", armor(&t.with(&[(SUBKEY, compressed)]))),
        ("subkey with a padded compressed point", armor(&t.with(&[(SUBKEY, padded)]))),
        ("no base64", "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\nnotbase64!!!\n-----END PGP PUBLIC KEY BLOCK-----\n".into()),
    ]
}

/// The answer each certificate must get.
const ANSWERS: &[(&str, &str)] = &[
    ("public", "ok"),
    ("secret", "ok"),
    ("rebuilt", "ok"),
    ("rebound", "ok"),
    ("broken subkey after", "ok"),
    ("broken subkey before", "ok"),
    ("binding only behind a broken subkey", "no key"),
    ("unusable RSA subkey after", "unreadable"),
    ("unusable RSA subkey before", "unreadable"),
    ("binding only behind an unusable RSA subkey", "unreadable"),
    ("revocation behind an unusable RSA subkey", "unreadable"),
    ("newer expired binding behind an unusable RSA subkey", "unreadable"),
    ("revocation", "untrusted"),
    ("revocation behind a broken subkey", "untrusted"),
    ("newer expired binding behind a broken subkey", "untrusted"),
    ("trailing byte on the user id signature", "unreadable"),
    ("trailing byte on the only binding", "unreadable"),
    ("trailing byte on the revocation", "unreadable"),
    ("trailing byte on the key revocation", "unreadable"),
    ("trailing byte on a newer expired binding", "unreadable"),
    ("trailing byte on another key's revocation", "unreadable"),
    ("expired, then late", "untrusted"),
    ("late, then expired", "untrusted"),
    ("expired, then never", "untrusted"),
    ("never, then expired", "untrusted"),
    ("late twice", "ok"),
    ("never", "ok"),
    ("header in the middle of a line", "unreadable"),
    ("text before the header line", "ok"),
    ("header of 70 kB", "unreadable"),
    ("footer of 70 kB", "ok"),
    ("v6 subkey under a v4 primary", "unreadable"),
    ("one signature inside another", "ok"),
    ("nested embedded signatures", "unreadable"),
    ("embedded signature of another type", "unreadable"),
    ("forged under an identity Ed25519 key", "untrusted"),
    ("forged under a DSA key with g = 1", "unreadable"),
    ("forged under a DSA key with q = 3", "unreadable"),
    ("forged under a DSA key with q = 3, s = 2", "unreadable"),
    ("subkey with a compressed point", "ok"),
    ("subkey with a padded compressed point", "ok"),
    ("no base64", "unreadable"),
];

/// SHA-256 of the throwaway key's encapsulation key and of its seed.
const EK: &str = "29ea9047b5e59582b89be66738ab5a06a0c33ba36340443c6f24e92d50f126b4";
const SEED: &str = "30391b9ff05c58f63d5362e754c2bcaa2bbe061e8fb894fb6050f80e8132dbca";

#[test]
fn every_certificate_gets_its_expected_answer() {
    let cases = cases();
    assert_eq!(cases.len(), ANSWERS.len());
    for ((name, text), (want_name, want)) in cases.iter().zip(ANSWERS) {
        assert_eq!(name, want_name);
        let got = match parse_mlkem_key(text) {
            Ok(key) => {
                assert_eq!(sha(&key.ek), EK, "{name}");
                "ok"
            }
            Err(ImportError::Untrusted(_)) => "untrusted",
            Err(ImportError::ParseFailed(_)) => "unreadable",
            Err(ImportError::NoPqcKey) => "no key",
            Err(e) => panic!("{name}: {e:?}"),
        };
        assert_eq!(got, *want, "{name}");
    }
}

#[test]
fn the_secret_key_gives_its_recorded_seed() {
    let key = parse_mlkem_key(SECRET).unwrap();
    let Some(MlKemSecretMaterial::Seed(seed)) = key.secret else { panic!("a seed") };
    assert_eq!((sha(&key.ek).as_str(), sha(&seed[..]).as_str()), (EK, SEED));
}

/// Damaged copies of the public and the secret key: a symbol that is no
/// base64, a line or a packet cut off, packet headers and bodies changed.
fn damaged() -> Vec<String> {
    let mut out = Vec::new();
    for (key, kind) in [(PUBLIC, "PUBLIC"), (SECRET, "PRIVATE")] {
        let body = key.find("\n\n").unwrap() + 2;
        for at in (body..key.len() - 60).step_by(97) {
            out.extend(["!", "~", "\u{e9}", "="].map(|c| format!("{}{c}{}", &key[..at], &key[at + 1..])));
            out.push(format!("{}\n-----END PGP {kind} KEY BLOCK-----\n", &key[..at]));
        }
        let as_kind = |p: &[Packet]| armor(p).replace("PUBLIC", kind);
        let good = packets(key);
        for i in 0..good.len() {
            for tag in 0..64 {
                let mut p = good.clone();
                p[i].0 = tag;
                out.push(as_kind(&p));
            }
            let len = good[i].1.len();
            for at in (0..len.min(60)).chain((60..len).step_by(61)) {
                for x in [0x01, 0x5a, 0xff] {
                    let mut p = good.clone();
                    p[i].1[at] ^= x;
                    out.push(as_kind(&p));
                }
                let mut p = good.clone();
                p[i].1.truncate(at);
                out.push(as_kind(&p));
            }
        }
        for first in [0x00, 0x41, 0x7f, 0x83, 0xbf] {
            let mut bin = binary(&good);
            bin[0] = first;
            out.push(armor(&[]).replace("\n\n", &format!("\n\n{}", STANDARD.encode(&bin))).replace("PUBLIC", kind));
        }
    }
    for label in ["PUBLIC", "PRIVATE"] {
        let native = |body: &str| format!("-----BEGIN GRAFFITO ML-KEM {label} KEY-----\n{body}\n-----END GRAFFITO ML-KEM {label} KEY-----\n");
        out.extend(["AQJa~Fpa", "AQJaWlp!"].map(native));
        out.push(native(&STANDARD.encode([0x5a; 66])));
        out.push(native(&STANDARD.encode([&[1, 0x5a][..], &[7; 64]].concat())));
    }
    out
}

/// The input may be a secret key, pasted by mistake: whatever is wrong with
/// it, the error is one of these texts of ours, with nothing taken from it.
#[test]
fn no_error_carries_a_library_text_or_a_piece_of_the_input() {
    const TEXTS: &[&str] = &[
        "malformed key data (armor)",
        "malformed key data (empty key packet)",
        "malformed key data (key packets)",
        "malformed key data (packet header)",
        "malformed key data (primary key)",
        "malformed key data (public subkey)",
        "malformed key data (short key packet)",
        "malformed key data (short ML-KEM key)",
        "malformed key data (truncated packet)",
        "no OpenPGP key found in input",
        "the subkey has no valid binding signature from the primary key",
        "this MlKem768 key is malformed: it fails the FIPS 203 encapsulation-key check",
        "invalid base64",
        "unsupported native format version",
        "unrecognized ML-KEM level id",
    ];
    let mut contact = Contact {
        address: String::new(),
        name: String::new(),
        network: String::new(),
        updated_at: 0,
        synced: false,
        mlkem_ek: None,
    };
    let mut seen = std::collections::BTreeSet::new();
    for text in damaged() {
        let Err(e) = parse_mlkem_key(&text) else { continue };
        assert_eq!(set_contact_pq_key(&mut contact, &text), Err(e.clone()));
        if let ImportError::ParseFailed(m) | ImportError::WrongAlg(m) | ImportError::Untrusted(m) = &e {
            assert!(TEXTS.contains(&m.as_str()), "not a text of ours: {e:?}");
            seen.insert(m.clone());
        }
    }
    assert_eq!(seen.len(), TEXTS.len(), "each text is reached: {seen:?}");
}

// One test for each thing our own code refuses.

/// An X25519 subkey that is cut off: rpgp leaves it out, and with it the
/// signatures behind it.
fn cut_off(t: &Throwaway) -> Packet {
    (SUBKEY, t.key_body(25, &[9; 5]))
}

#[track_caller]
fn accepted(text: &str) {
    assert_eq!(sha(&parse_mlkem_key(text).unwrap().ek), EK);
}

#[track_caller]
fn untrusted(text: &str, why: &str) {
    let got = parse_mlkem_key(text);
    assert!(matches!(&got, Err(ImportError::Untrusted(m)) if m.contains(why)), "{got:?}");
}

#[track_caller]
fn unreadable(text: &str) {
    let got = parse_mlkem_key(text);
    assert!(matches!(got, Err(ImportError::ParseFailed(_))), "{got:?}");
}

/// The certificate with `sig` behind a cut-off subkey, once after the ML-KEM
/// subkey and once before it.
fn behind_a_cut_off_subkey(t: &Throwaway, sig: Packet) -> [String; 2] {
    let more = [cut_off(t), sig];
    [armor(&t.with(&more)), armor(&[&t.packets[..3], &more, &t.packets[3..]].concat())]
}

#[test]
fn a_subkey_revocation_behind_a_cut_off_subkey_counts() {
    let t = Throwaway::new();
    behind_a_cut_off_subkey(&t, t.over_subkey(BINDING, 5, &[])).iter().for_each(|text| accepted(text));
    for text in behind_a_cut_off_subkey(&t, t.over_subkey(SUBKEY_REVOKED, 50, &[])) {
        untrusted(&text, "subkey has been revoked");
    }
    // One made by somebody else says nothing.
    let mut forged = t.over_subkey(SUBKEY_REVOKED, 50, &[]);
    *forged.1.last_mut().unwrap() ^= 1;
    behind_a_cut_off_subkey(&t, forged).iter().for_each(|text| accepted(text));
}

#[test]
fn a_key_revocation_behind_a_cut_off_subkey_counts() {
    let t = Throwaway::new();
    for text in behind_a_cut_off_subkey(&t, t.over_primary(KEY_REVOKED, 50)) {
        untrusted(&text, "whole key has been revoked");
    }
}

#[test]
fn a_newer_expired_binding_behind_a_cut_off_subkey_counts() {
    let t = Throwaway::new();
    for text in behind_a_cut_off_subkey(&t, t.over_subkey(BINDING, 60, &expires_after(1))) {
        untrusted(&text, "expired");
    }
    for text in behind_a_cut_off_subkey(&t, t.over_subkey(BINDING, 60, &expires_after(4_000_000_000))) {
        accepted(&text);
    }
}

#[test]
fn a_secret_key_is_held_to_the_same_rules() {
    let t = Throwaway::new();
    let own = packets(SECRET);
    let secret = |more: &[Packet]| {
        armor(&[&own[..], more].concat()).replace("PUBLIC KEY BLOCK", "PRIVATE KEY BLOCK")
    };
    accepted(&secret(&[cut_off(&t)]));
    let revoked = t.over_subkey(SUBKEY_REVOKED, 50, &[]);
    untrusted(&secret(&[cut_off(&t), revoked.clone()]), "subkey has been revoked");
    unreadable(&secret(&[trailing(revoked)]));
}

#[test]
fn a_signature_with_bytes_left_over_is_refused() {
    let t = Throwaway::new();
    for at in [2, 4] {
        let mut p = t.packets.clone();
        p[at] = trailing(p[at].clone());
        unreadable(&armor(&p));
    }
    let revoked = t.over_subkey(SUBKEY_REVOKED, 50, &[]);
    for text in behind_a_cut_off_subkey(&t, trailing(revoked)) {
        unreadable(&text);
    }
}

#[test]
fn a_subkey_that_is_malformed_and_not_only_cut_off_is_refused() {
    let t = Throwaway::new();
    let x25519 = |len| (SUBKEY, t.key_body(25, &vec![9; len]));
    let bound = |key| armor(&t.with(&[key, t.packets[4].clone()]));
    accepted(&bound(x25519(31)));
    accepted(&bound(x25519(32)));
    unreadable(&bound(x25519(33)));
}

#[test]
fn of_several_expiry_times_one_that_has_passed_is_enough() {
    let t = Throwaway::new();
    let bound = |times: &[u32]| {
        let subpackets: Vec<u8> = times.iter().flat_map(|secs| expires_after(*secs)).collect();
        t.bound_by(&[t.over_subkey(BINDING, 9, &subpackets)])
    };
    let late = 4_000_000_000;
    accepted(&bound(&[late, 0, late]));
    for times in [[1, late, 0], [late, 1, 0], [0, late, 1]] {
        untrusted(&bound(&times), "expired");
    }
}

/// Primary keys that rpgp passes over: one of version 5, and one cut off.
fn unusable_primaries(t: &Throwaway) -> [Packet; 2] {
    let mut v5 = t.key_body(1, &[0; 8]);
    v5[0] = 5;
    [(PRIMARY, v5), (PRIMARY, t.key_body(22, &[9]))]
}

/// `packets` with one more before the certificate, in it, before the packets
/// that were added to it, and after everything.
fn with_one_more(packets: &[Packet], one: &Packet) -> Vec<String> {
    [0, 3, 5, packets.len()]
        .map(|at| armor(&[&packets[..at], std::slice::from_ref(one), &packets[at..]].concat()))
        .into()
}

#[test]
fn a_primary_key_that_does_not_parse_hides_nothing() {
    let t = Throwaway::new();
    let behind = |sig| t.with(&[cut_off(&t), sig]);
    let good = behind(t.over_subkey(BINDING, 5, &[]));
    let revoked = behind(t.over_subkey(SUBKEY_REVOKED, 50, &[]));
    let expired = behind(t.over_subkey(BINDING, 60, &expires_after(1)));
    accepted(&armor(&good));
    untrusted(&armor(&revoked), "subkey has been revoked");
    untrusted(&armor(&expired), "expired");
    for one in unusable_primaries(&t) {
        for certificate in [&revoked, &expired, &good] {
            with_one_more(certificate, &one).iter().for_each(|text| unreadable(text));
        }
    }
}

#[test]
fn a_secret_primary_key_that_does_not_parse_is_refused() {
    let own = packets(SECRET);
    let mut v5 = own[0].clone();
    v5.1[0] = 5;
    for at in [0, 3, own.len()] {
        let text = armor(&[&own[..at], std::slice::from_ref(&v5), &own[at..]].concat());
        unreadable(&text.replace("PUBLIC KEY BLOCK", "PRIVATE KEY BLOCK"));
    }
}

#[test]
fn other_packets_that_are_passed_over_hide_nothing() {
    let t = Throwaway::new();
    // A marker, padding, an unknown tag and a private one.
    for one in [(10, b"PGP".to_vec()), (21, vec![7; 9]), (40, vec![7; 9]), (60, vec![7; 9])] {
        let behind = |sig| with_one_more(&t.with(&[cut_off(&t), sig]), &one);
        behind(t.over_subkey(BINDING, 5, &[])).iter().for_each(|text| accepted(text));
        for text in behind(t.over_subkey(SUBKEY_REVOKED, 50, &[])) {
            untrusted(&text, "subkey has been revoked");
        }
        for text in behind(t.over_subkey(BINDING, 60, &expires_after(1))) {
            untrusted(&text, "expired");
        }
    }
    // rpgp's certificate ends at a trust packet. What follows still counts.
    let trust = |sig| armor(&t.with(&[(12, vec![1]), sig]));
    accepted(&trust(t.over_subkey(BINDING, 5, &[])));
    untrusted(&trust(t.over_subkey(SUBKEY_REVOKED, 50, &[])), "subkey has been revoked");
}

#[test]
fn of_two_certificates_the_first_one_is_read_to_its_end() {
    let t = Throwaway::new();
    // Another good primary key: made one second later.
    let mut other = t.packets.clone();
    other[0].1[4] ^= 1;
    let two = |more: &[Packet]| armor(&[t.with(more), other.clone()].concat());
    accepted(&two(&[]));
    accepted(&two(&[cut_off(&t), t.over_subkey(BINDING, 5, &[])]));
    untrusted(&two(&[cut_off(&t), t.over_subkey(SUBKEY_REVOKED, 50, &[])]), "subkey has been revoked");
    untrusted(&two(&[cut_off(&t), t.over_subkey(BINDING, 60, &expires_after(1))]), "expired");
    // Nothing on the second one's subkey is signed by its own primary key.
    untrusted(&armor(&[other.clone(), t.packets.clone()].concat()), "no valid binding");
}

#[test]
fn more_signatures_than_are_checked_are_refused() {
    let t = Throwaway::new();
    // Somebody else's, so that each one is looked at and says nothing.
    let mut forged = t.over_subkey(SUBKEY_REVOKED, 50, &[]);
    *forged.1.last_mut().unwrap() ^= 1;
    let key = |subkeys: usize, sigs: usize| {
        let more = [vec![t.packets[3].clone(); subkeys - 1], vec![forged.clone(); sigs - 1]].concat();
        armor(&t.with(&more))
    };
    accepted(&key(16, 256));
    unreadable(&key(16, 257));
    unreadable(&key(1, 4097));
    // Signatures on the user ID, of which a key can have many, do not count.
    let mut certified = t.packets.clone();
    certified.splice(3..3, vec![t.packets[2].clone(); 5000]);
    accepted(&armor(&certified));
}

/// The base64 inside native armor: any white space is passed over, and
/// nothing else but the one canonical text is taken. Both readers, ours in
/// notes-core and the import's.
#[test]
fn native_armor_takes_one_spelling_of_base64() {
    use app_core::notes_core::pq::{export_private, export_public, import_private, import_public, MlKemAlg};
    let mut read = 0;
    for (alg, ek_len) in [(MlKemAlg::MlKem512, 800), (MlKemAlg::MlKem768, 1184), (MlKemAlg::MlKem1024, 1568)] {
        // Every byte value; small enough coefficients to be a valid key.
        let seed: [u8; 64] = std::array::from_fn(|i| (i * 37 + 11) as u8);
        let secret = export_private(alg, &seed);
        let imported = parse_mlkem_key(&secret).unwrap();
        assert_eq!(imported.ek.len(), ek_len);
        let public = export_public(alg, &imported.ek);
        for armored in [secret.as_str(), public.as_str()] {
            let lines: Vec<&str> = armored.lines().collect();
            let (first, last) = (lines[0], lines[lines.len() - 1]);
            let body = lines[1..lines.len() - 1].concat();
            let is_secret = armored == secret.as_str();
            // 66 bytes need no padding; every public key ends in "==".
            assert_eq!((body.len() % 4, body.ends_with("==")), (0, !is_secret));
            let answer = |body: &str| {
                let text = format!("{first}\n{body}\n{last}\n");
                let theirs = parse_mlkem_key(&text).ok().map(|k| k.ek);
                let ours = if is_secret {
                    import_private(&text).ok().map(|(a, s)| {
                        assert_eq!((a, *s), (alg, seed));
                        imported.ek.clone()
                    })
                } else {
                    import_public(&text).ok().map(|(_, ek)| ek)
                };
                assert_eq!(ours, theirs, "{body:?}");
                ours
            };
            let spread = |by: &str| body.chars().map(|c| format!("{c}{by}")).collect::<String>();
            for good in [body.clone(), spread(" "), spread("\r\n"), format!("\t\u{a0}{body}\u{3000}\n\n"), spread("\u{2028}")] {
                assert_eq!(answer(&good).as_ref(), Some(&imported.ek), "{good:?}");
                read += 1;
            }
            let end = body.trim_end_matches('=');
            let mut bad = vec![
                format!("{body}="),
                format!("{body}=="),
                format!("{body}===="),
                format!("={body}"),
                format!("{body}A"),
                format!("{body}AA=="),
                format!("{body}{body}"),
                body[1..].to_string(),
                end[..end.len() - 1].to_string(),
                format!("{}={}", &body[..8], &body[8..]),
                format!("{}=={}", &body[..10], &body[12..]),
                String::new(),
            ];
            if !is_secret {
                bad.extend([end.to_string(), format!("{end}=")]);
                // The last letter has 4 bits that stand for nothing: 0 only.
                let letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
                let v = letters.find(&end[end.len() - 1..]).unwrap();
                assert_eq!(v % 16, 0);
                bad.extend((v + 1..v + 16).map(|w| format!("{}{}==", &end[..end.len() - 1], &letters[w..=w])));
            }
            for odd in ["-", "_", ".", "\0", "\u{200b}", "\u{e9}", "\u{ff21}", "\u{7f}"] {
                bad.extend([4, 5, body.len() - 5].map(|i| format!("{}{odd}{}", &body[..i], &body[i + 1..])));
                bad.push(format!("{body}{odd}"));
            }
            for bad in &bad {
                assert_eq!(answer(bad), None, "{bad:?}");
            }
        }
    }
    assert_eq!(read, 30);
}

/// What a damaged private key says is a fixed text: the library's own error
/// names a letter of the key and where it stands.
#[test]
fn bad_base64_is_one_fixed_text() {
    let secret = app_core::notes_core::pq::export_private(app_core::notes_core::pq::MlKemAlg::MlKem768, &[7; 64]);
    for damaged in [secret.replacen("Bwc", "B!c", 1), secret.replacen("Bwc", "Bw", 1), secret.replacen("Bwc", "B=c", 1)] {
        assert_ne!(damaged, *secret);
        let e = parse_mlkem_key(&damaged).unwrap_err();
        assert_eq!(e, ImportError::ParseFailed("invalid base64".into()));
    }
}
