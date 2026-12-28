//! The private self-note: the vectors of `docs/note-format-vectors.json`, and
//! what must not open.

use serde_json::{json, Value};
use zeroize::Zeroize;

use super::password::{Costs, PasswordBlock, ARGON2_RUNS};
use super::read::CannotRead;
use super::record::Kind;
use super::sealing::{body_key, context, Draws};
use super::self_note::*;
use super::tests::{bytes_of, number_of, rows, text_of, vectors};
use super::{WriteError, MAX_PAYLOAD_BYTES};
use crate::bip32::{Xprv, HARDENED};
use crate::pq::PwCost;
use crate::Network;

// --- helpers ---

const NETWORKS: [Network; 4] = [
    Network::Mainnet,
    Network::Testnet4,
    Network::Signet,
    Network::Regtest,
];
const INPUT: [u8; 36] = [0x5a; 36];
/// The password block of [`sealed`]: its costs are the 20th to 22nd byte.
const COSTS_AT: usize = 19;

fn array<const N: usize>(row: &Value, field: &str) -> [u8; N] {
    bytes_of(row, field).try_into().unwrap()
}

fn network(number: usize) -> Network {
    NETWORKS[number]
}

fn key(network: Network, secret: [u8; 32]) -> SelfNoteKey {
    SelfNoteKey { network, secret }
}

fn my_key() -> SelfNoteKey {
    key(Network::Regtest, [7; 32])
}

fn cheap() -> Costs {
    Costs::from_bytes([1, 10, 1]).unwrap()
}

/// A source that gives `fresh`, then `salt`, then nothing.
fn source(fresh: [u8; 32], salt: [u8; 16]) -> impl FnMut(&mut [u8]) -> Result<(), SealError> {
    let mut left = vec![salt.to_vec(), fresh.to_vec()];
    move |bytes| {
        bytes.copy_from_slice(&left.pop().ok_or(SealError::NoRandomBytes)?);
        Ok(())
    }
}

fn seal(
    key: &SelfNoteKey,
    input: &[u8; 36],
    text: &str,
    password: Option<&str>,
    fresh: [u8; 32],
) -> Vec<u8> {
    let password = password.map(|p| (p, cheap()));
    seal_with(key, input, text, password, source(fresh, [3; 16])).unwrap()
}

fn sealed(password: Option<&str>) -> Vec<u8> {
    seal(&my_key(), &INPUT, "Meet at noon.", password, [9; 32])
}

fn open(
    key: &SelfNoteKey,
    input: &[u8; 36],
    record: &[u8],
    password: Option<&str>,
) -> Result<String, OpenError> {
    open_self_note(key, input, record, password).map(|t| t.as_str().to_owned())
}

fn try_open(record: &[u8], password: Option<&str>) -> Result<String, OpenError> {
    open(&my_key(), &INPUT, record, password)
}

fn nonce_of(record: &[u8]) -> &[u8] {
    let head = if record[2] == 0x81 { 22 } else { 3 };
    &record[head..head + 24]
}

/// The word the vectors use for a result.
fn verdict(record: &[u8], result: Result<String, OpenError>) -> &'static str {
    match result {
        Ok(_) => "opened",
        Err(OpenError::CannotRead(_)) => "cannot-read",
        Err(OpenError::CannotOpen) => match cannot_open_shown_as(record[2] == 0x81) {
            CannotOpenShown::WrongPassword => "wrong-password",
            // The vectors have one word for both.
            CannotOpenShown::CouldNotBeOpened => "cannot-read",
        },
        Err(e) => panic!("{e:?}"),
    }
}

/// HKDF of the `hkdf` crate, whose expand step our code does not use.
fn hkdf_of_the_crate(tag: &str, ikm: &[u8], info: &[u8]) -> [u8; 32] {
    let salt = format!("graffito/r1/{tag}");
    let mut out = [0; 32];
    hkdf::Hkdf::<sha2::Sha256>::new(Some(salt.as_bytes()), ikm)
        .expand(info, &mut out)
        .unwrap();
    out
}

// --- vectors ---

#[test]
fn vectors_of_keys() {
    let all = vectors();
    for row in rows(&all, "keys") {
        let master = Xprv::from_seed(&bytes_of(row, "bip32_seed")).unwrap();
        let network = network(number_of(row, "network"));
        let notebook = number_of(row, "notebook").try_into().unwrap();
        let child = self_note_child(&master, network, notebook).unwrap();
        assert_eq!(child.key, array(row, "self_child_key"));
        let key = SelfNoteKey::from_master(&master, network, notebook).unwrap();
        assert_eq!(key.secret, array(row, "self_secret"));
        assert_eq!(key.network, network);
    }
}

#[test]
fn vectors_of_contexts() {
    let all = vectors();
    for row in rows(&all, "contexts") {
        let scripts: Vec<Vec<u8>> = row["recipient_scripts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| hex::decode(s.as_str().unwrap()).unwrap())
            .collect();
        let scripts: Vec<&[u8]> = scripts.iter().map(Vec::as_slice).collect();
        let kind = Kind::from_byte(number_of(row, "kind").try_into().unwrap()).unwrap();
        let network = network(number_of(row, "network"));
        let ctx = context(kind, network, &array(row, "first_input"), &scripts);
        assert_eq!(ctx, Some(array(row, "ctx")), "{row}");
    }
}

#[test]
fn vectors_of_self_notes() {
    let all = vectors();
    let mut with_password = 0;
    let mut refused = 0;
    for row in rows(&all, "self_notes") {
        let me = key(Network::Regtest, array(row, "self_secret"));
        let input: [u8; 36] = array(row, "first_input");
        let text = text_of(row, "text");
        let record = bytes_of(row, "record");
        let password = row["password"].as_str();
        let block = password.map(|_| {
            with_password += 1;
            PasswordBlock::from_bytes(&array(row, "password_block")).unwrap()
        });

        // Every value on the way.
        let kind = Kind::SelfNote {
            password: password.is_some(),
        };
        let ctx = context(kind, me.network, &input, &[]).unwrap();
        assert_eq!(ctx, array(row, "ctx"));
        let password_key = block.as_ref().map(|b| b.key(password.unwrap()).unwrap());
        let shown = password_key.as_ref().map_or(vec![], |k| k.to_vec());
        assert_eq!(shown, bytes_of(row, "password_key"));
        let body = body_key(&me.secret, password_key.as_deref(), &ctx);
        assert_eq!(*body, array(row, "body_key"));
        let fresh: [u8; 32] = array(row, "random");
        let nonce = Draws::new(&me.secret, &fresh, &ctx, &[], text.as_bytes()).nonce();
        assert_eq!(nonce, array(row, "nonce"));

        // The whole record, both ways.
        let salt = block.as_ref().map_or([0; 16], |b| b.salt);
        let costs = password.map(|p| (p, block.as_ref().unwrap().costs));
        let made = seal_with(&me, &input, text, costs, source(fresh, salt)).unwrap();
        assert_eq!(made, record);
        assert_eq!(open(&me, &input, &record, password).as_deref(), Ok(text));

        // What the vectors refuse.
        let other_notebook = key(Network::Regtest, array(&all["keys"][1], "self_secret"));
        let mut other_input = input;
        other_input[0] ^= 1;
        let mut last_bit = record.clone();
        *last_bit.last_mut().unwrap() ^= 1;
        for (what, want) in row["refused"].as_object().expect("no refused cases") {
            let Some(want) = want.as_str() else {
                assert!(password.is_none(), "{what} has no result");
                continue;
            };
            let (record, got) = match what.as_str() {
                "other first input" => (&record[..], open(&me, &other_input, &record, password)),
                "other notebook" => (
                    &record[..],
                    open(&other_notebook, &input, &record, password),
                ),
                "last bit of the tag" => (&last_bit[..], open(&me, &input, &last_bit, password)),
                "cut to 43 bytes" => (&record[..], open(&me, &input, &record[..43], password)),
                "wrong password" => (&record[..], open(&me, &input, &record, Some("wrong"))),
                "17 passes" => {
                    let mut costly = record.clone();
                    costly[COSTS_AT] = 17;
                    (&record[..], open(&me, &input, &costly, password))
                }
                other => panic!("no test for {other}"),
            };
            assert_eq!(verdict(record, got), want, "{what}");
            refused += 1;
        }
    }
    assert!(with_password > 0 && refused >= 10);
}

/// The generator gives the same bytes again. The rows name no key, text or
/// password: `check.py` has them.
#[test]
fn vectors_of_repeated_random_bytes() {
    let all = vectors();
    let group = &all["repeated_random"];
    let fresh: [u8; 32] = array(group, "random");
    let input: [u8; 36] = array(group, "first_input");
    let pairs = [
        ("self-note, two texts", [(0, "Yes", None), (0, "No", None)]),
        (
            "self-note, two notebooks",
            [(0, "Yes", None), (1, "Yes", None)],
        ),
        (
            "self-note, two passwords",
            [(0, "Yes", Some("one")), (0, "Yes", Some("two"))],
        ),
    ];
    let mut seen = 0;
    for row in rows(group, "pairs") {
        let what = text_of(row, "what");
        if !what.starts_with("self-note") {
            continue;
        }
        let (_, notes) = pairs.iter().find(|(name, _)| *name == what).expect(what);
        let mut made = Vec::new();
        for (side, (notebook, text, password)) in ["first", "second"].iter().zip(notes) {
            let want = &row[side];
            let me = key(
                Network::Regtest,
                array(&all["keys"][notebook], "self_secret"),
            );
            let record = bytes_of(want, "record");
            assert_eq!(open(&me, &input, &record, *password).as_deref(), Ok(*text));
            let salt = match password {
                Some(_) => record[3..19].try_into().unwrap(),
                None => [0; 16],
            };
            let costs = password.map(|p| (p, cheap()));
            let again = seal_with(&me, &input, text, costs, source(fresh, salt)).unwrap();
            assert_eq!(again, record, "{what}");
            assert_eq!(nonce_of(&again), bytes_of(want, "nonce"));
            made.push((bytes_of(want, "body_key"), nonce_of(&again).to_vec()));
        }
        assert_ne!(made[0], made[1], "one key and nonce for two notes: {what}");
        assert_eq!(json!(made[0].1 == made[1].1), row["same_nonce"], "{what}");
        seen += 1;
    }
    assert_eq!(seen, pairs.len());
}

#[test]
fn vector_of_a_text_with_a_control_character() {
    let all = vectors();
    let row = &all["self_note_with_control_character"];
    let me = key(Network::Regtest, array(&all["keys"][0], "self_secret"));
    let input: [u8; 36] = array(row, "first_input");
    let record = bytes_of(row, "record");
    let got = open(&me, &input, &record, None);
    assert_eq!(got, Err(OpenError::CannotRead(CannotRead::Text)));
    assert_eq!(verdict(&record, got), text_of(row, "result"));

    // It is the text that is refused: the seal itself is good.
    let kind = Kind::SelfNote { password: false };
    let ctx = context(kind, me.network, &input, &[]).unwrap();
    let body = body_key(&me.secret, None, &ctx);
    let aad = [&ctx[..], &record[..3]].concat();
    let plain = crate::crypt::open_aad(&body, &aad, &record[3..]).unwrap();
    assert!(plain.iter().any(|b| b.is_ascii_control()));
}

#[test]
fn vectors_of_a_bad_text_behind_a_password() {
    let all = vectors();
    let me = key(Network::Regtest, array(&all["keys"][0], "self_secret"));
    let group = rows(&all, "self_note_with_password_and_bad_text");
    assert_eq!(group.len(), 2);
    for row in group {
        let input: [u8; 36] = array(row, "first_input");
        let record = bytes_of(row, "record");
        let password = text_of(row, "password");

        let got = open(&me, &input, &record, Some(password));
        assert_eq!(got, Err(OpenError::CannotRead(CannotRead::Text)), "{row}");
        assert_eq!(verdict(&record, got), text_of(row, "result"));

        assert_ne!(password, "wrong");
        let got = open(&me, &input, &record, Some("wrong"));
        assert_eq!(got, Err(OpenError::CannotOpen), "{row}");
        assert_eq!(verdict(&record, got), text_of(row, "with_another_password"));
    }
}

/// With the right password a bad text is not shown as a wrong password.
#[test]
fn a_bad_text_behind_the_right_password_cannot_be_read() {
    let me = my_key();
    let kind = Kind::SelfNote { password: true };
    let block = PasswordBlock {
        salt: [3; 16],
        costs: cheap(),
    };
    let head = [&kind.header()[..], &block.to_bytes()].concat();
    let ctx = context(kind, me.network, &INPUT, &[]).unwrap();
    let body = body_key(&me.secret, block.key("secret").as_deref(), &ctx);
    let aad = [&ctx[..], &head].concat();
    let record_of = |text: &[u8]| {
        let sealed = crate::crypt::seal_with_nonce_aad(&body, &aad, &[4; 24], text).unwrap();
        [&head[..], &sealed].concat()
    };

    let good = record_of(b"ab");
    assert_eq!(try_open(&good, Some("secret")).as_deref(), Ok("ab"));
    for text in [&b"a\x07b"[..], b"a\rb", b"a\xffb"] {
        let record = record_of(text);
        let got = try_open(&record, Some("secret"));
        assert_eq!(got, Err(OpenError::CannotRead(CannotRead::Text)));
        assert_eq!(verdict(&record, got), "cannot-read");
        let got = try_open(&record, Some("Secret"));
        assert_eq!(got, Err(OpenError::CannotOpen));
        assert_eq!(verdict(&record, got), "wrong-password");
    }
}

#[test]
fn only_a_note_with_a_password_shows_a_wrong_password() {
    assert_eq!(cannot_open_shown_as(true), CannotOpenShown::WrongPassword);
    let without = cannot_open_shown_as(false);
    assert_eq!(without, CannotOpenShown::CouldNotBeOpened);
}

// --- keys ---

#[test]
fn each_phrase_network_and_notebook_has_its_own_key() {
    let phrases = [
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about",
        "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong",
    ];
    let mut keys = Vec::new();
    for phrase in phrases {
        let seed = bip39::Mnemonic::parse(phrase).unwrap().to_seed("");
        let master = Xprv::from_seed(&seed).unwrap();
        for network in NETWORKS {
            for notebook in [0, 1, HARDENED - 1] {
                keys.push(SelfNoteKey::from_master(&master, network, notebook).unwrap());
            }
        }
    }
    let record = seal(&keys[0], &INPUT, "mine", None, [1; 32]);
    assert_eq!(open(&keys[0], &INPUT, &record, None).as_deref(), Ok("mine"));
    for (i, other) in keys.iter().enumerate().skip(1) {
        assert!(keys[..i].iter().all(|k| k.secret != other.secret));
        let got = open(other, &INPUT, &record, None);
        assert_eq!(got, Err(OpenError::CannotOpen), "key {i}");
    }
}

#[test]
fn a_key_comes_from_a_master_and_a_notebook_in_range_only() {
    let master = Xprv::from_seed(&[1; 32]).unwrap();
    let below = master.derive_hardened(0).unwrap();
    assert!(SelfNoteKey::from_master(&below, Network::Mainnet, 0).is_err());
    // Without the check this would be notebook 0.
    assert!(SelfNoteKey::from_master(&master, Network::Mainnet, HARDENED).is_err());
}

#[test]
fn a_wiped_key_is_empty() {
    let mut key = my_key();
    key.zeroize();
    assert_eq!(key.secret, [0; 32]);
}

/// The place of every part in the two HKDF calls, against the crate.
#[test]
fn the_keys_are_hkdf_as_the_format_writes_it() {
    let (secret, pw, ctx, fresh) = ([1; 32], [2; 32], [3; 32], [4; 32]);
    let info = [&b"key"[..], &ctx].concat();
    let with = hkdf_of_the_crate("body", &[secret, pw].concat(), &info);
    assert_eq!(*body_key(&secret, Some(&pw), &ctx), with);
    let without = hkdf_of_the_crate("body", &secret, &info);
    assert_eq!(*body_key(&secret, None, &ctx), without);

    use sha2::{Digest, Sha256};
    let what = Sha256::digest(b"graffito/r1/draw-for\0text");
    let info = [&b"nonce"[..], &ctx, &what].concat();
    let draw = hkdf_of_the_crate("draw", &[secret, fresh].concat(), &info);
    let nonce = Draws::new(&secret, &fresh, &ctx, &[], b"text").nonce();
    assert_eq!(nonce, draw[..24]);
}

// --- opening ---

#[test]
fn another_place_or_password_does_not_open() {
    for password in [None, Some("secret")] {
        let record = sealed(password);
        assert_eq!(try_open(&record, password).as_deref(), Ok("Meet at noon."));
        for byte in [0, 31, 32, 35] {
            let mut input = INPUT;
            input[byte] ^= 1;
            let got = open(&my_key(), &input, &record, password);
            assert_eq!(got, Err(OpenError::CannotOpen));
        }
        // The same secret: only the network in the context differs.
        for network in &NETWORKS[..3] {
            let got = open(&key(*network, [7; 32]), &INPUT, &record, password);
            assert_eq!(got, Err(OpenError::CannotOpen));
        }
    }
    let record = sealed(Some("secret"));
    for wrong in ["Secret", "secret ", "secre"] {
        assert_eq!(try_open(&record, Some(wrong)), Err(OpenError::CannotOpen));
    }
}

/// A password is not normalized: two ways to write one letter are two passwords.
#[test]
fn a_password_is_its_bytes() {
    let record = sealed(Some("caf\u{e9}"));
    assert!(try_open(&record, Some("caf\u{e9}")).is_ok());
    let got = try_open(&record, Some("cafe\u{301}"));
    assert_eq!(got, Err(OpenError::CannotOpen));
}

#[test]
fn a_missing_password_is_its_own_answer() {
    let record = sealed(Some("secret"));
    let before = ARGON2_RUNS.get();
    for none in [None, Some("")] {
        assert_eq!(try_open(&record, none), Err(OpenError::PasswordNeeded));
    }
    assert_eq!(ARGON2_RUNS.get(), before);
    // A note without one opens whatever was typed.
    assert!(try_open(&sealed(None), Some("secret")).is_ok());
}

/// Every bit of every byte without a password. With one, one bit of each byte
/// only, because other bits of the costs would run Argon2 with up to 256 MiB.
#[test]
fn no_changed_byte_opens() {
    let record = sealed(None);
    for at in 0..record.len() {
        for bit in 0..8 {
            let mut changed = record.clone();
            changed[at] ^= 1 << bit;
            let got = try_open(&changed, None);
            match (at, bit) {
                // Kind 81: bytes of the nonce stand where the costs are.
                (0..=2, _) => assert!(matches!(got, Err(OpenError::CannotRead(_))), "{at} {bit}"),
                _ => assert_eq!(got, Err(OpenError::CannotOpen), "{at} {bit}"),
            }
        }
    }
    let record = sealed(Some("secret"));
    for at in 0..record.len() {
        let mut changed = record.clone();
        changed[at] ^= 1;
        let got = try_open(&changed, Some("secret"));
        match at {
            0..=2 => assert!(matches!(got, Err(OpenError::CannotRead(_))), "{at}"),
            // No passes, and no lanes. The memory between them becomes 2 MiB.
            19 | 21 => {
                let want = OpenError::CannotRead(CannotRead::PasswordCosts);
                assert_eq!(got, Err(want), "{at}");
            }
            _ => assert_eq!(got, Err(OpenError::CannotOpen), "{at}"),
        }
    }
}

/// The password bit is in the context: neither kind passes for the other.
#[test]
fn the_password_bit_cannot_be_taken_off() {
    let mut record = sealed(Some("secret"));
    record[2] = 0x01;
    assert_eq!(try_open(&record, None), Err(OpenError::CannotOpen));
    record.drain(3..22);
    assert_eq!(try_open(&record, None), Err(OpenError::CannotOpen));
}

#[test]
fn no_cut_record_opens() {
    let before = ARGON2_RUNS.get();
    for (password, shortest) in [(None, 44), (Some("secret"), 63)] {
        let record = sealed(password);
        for len in 0..record.len() {
            let got = try_open(&record[..len], password);
            if len < shortest {
                let why = got.unwrap_err();
                assert_eq!(why, OpenError::CannotRead(CannotRead::Damaged), "{len}");
            } else {
                assert_eq!(got, Err(OpenError::CannotOpen), "{len}");
            }
        }
        let longer = [&record[..], &[0]].concat();
        assert_eq!(try_open(&longer, password), Err(OpenError::CannotOpen));
    }
    // One to seal, one for each cut that is long enough, one for the longer.
    let long_enough = sealed(Some("secret")).len() - 63;
    assert_eq!(ARGON2_RUNS.get() - before, 1 + long_enough + 1 + 1);
}

#[test]
fn costs_out_of_bounds_are_refused_before_argon2() {
    let record = sealed(Some("secret"));
    let before = ARGON2_RUNS.get();
    let with = |costs: [u8; 3]| {
        let mut changed = record.clone();
        changed[COSTS_AT..COSTS_AT + 3].copy_from_slice(&costs);
        changed
    };
    for (byte, allowed) in [1..=16, 10..=18, 1..=1].iter().enumerate() {
        for value in 0..=u8::MAX {
            let mut costs = [1, 10, 1];
            costs[byte] = value;
            assert_eq!(Costs::from_bytes(costs).is_some(), allowed.contains(&value));
            if !allowed.contains(&value) {
                // The same without a password: nobody is asked for one in vain.
                for password in [Some("secret"), None] {
                    let got = try_open(&with(costs), password);
                    let want = OpenError::CannotRead(CannotRead::PasswordCosts);
                    assert_eq!(got, Err(want), "{costs:?}");
                }
            }
        }
    }
    assert_eq!(ARGON2_RUNS.get(), before);
    // Allowed, but not what the note was sealed with.
    for costs in [[2, 10, 1], [1, 11, 1]] {
        let got = try_open(&with(costs), Some("secret"));
        assert_eq!(got, Err(OpenError::CannotOpen));
    }
    assert_eq!(ARGON2_RUNS.get(), before + 2);
}

#[test]
fn only_self_notes_of_a_readable_size_are_opened() {
    let mut contact = sealed(None);
    contact[2] = 0x02;
    let got = try_open(&contact, None);
    assert_eq!(got, Err(OpenError::CannotRead(CannotRead::WrongPlace)));

    let mut long = sealed(None);
    long.resize(MAX_PAYLOAD_BYTES + 1, 0);
    let got = try_open(&long, None);
    assert_eq!(got, Err(OpenError::CannotRead(CannotRead::TooLong)));
}

// --- sealing ---

#[test]
fn a_text_that_cannot_be_written_is_not_sealed() {
    let refused = |text: &str, why| {
        let asked = |_: &mut [u8]| panic!("random bytes for a refused text");
        let got = seal_with(&my_key(), &INPUT, text, None, asked);
        assert_eq!(got, Err(SealError::Text(why)));
    };
    refused("", WriteError::Empty);
    refused("a\u{7}b", WriteError::ControlCharacter);
    refused(&"a".repeat(MAX_PAYLOAD_BYTES - 42), WriteError::TooLong);

    let longest = "a".repeat(MAX_PAYLOAD_BYTES - 43);
    let record = seal(&my_key(), &INPUT, &longest, None, [1; 32]);
    assert_eq!(record.len(), MAX_PAYLOAD_BYTES);
    assert_eq!(try_open(&record, None), Ok(longest));
    let lines = seal(&my_key(), &INPUT, "a\r\nb\rc", None, [1; 32]);
    assert_eq!(try_open(&lines, None).as_deref(), Ok("a\nb\nc"));
}

#[test]
fn nothing_is_sealed_without_random_bytes_or_with_an_empty_password() {
    let password = Some(("secret", cheap()));
    let none = |_: &mut [u8]| Err(SealError::NoRandomBytes);
    for password in [None, password] {
        let got = seal_with(&my_key(), &INPUT, "text", password, none);
        assert_eq!(got, Err(SealError::NoRandomBytes));
    }
    // The salt is the second request.
    let mut requests = 0;
    let got = seal_with(&my_key(), &INPUT, "text", password, |_| {
        requests += 1;
        (requests < 2).then_some(()).ok_or(SealError::NoRandomBytes)
    });
    assert_eq!((got, requests), (Err(SealError::NoRandomBytes), 2));

    let empty = Some(("", PwCost::Standard));
    let got = seal_self_note(&my_key(), &INPUT, "text", empty);
    assert_eq!(got, Err(SealError::EmptyPassword));
}

#[test]
fn a_generator_that_repeats_gives_two_texts_two_nonces() {
    for password in [None, Some("secret")] {
        let one = seal(&my_key(), &INPUT, "text 1", password, [0; 32]);
        let two = seal(&my_key(), &INPUT, "text 2", password, [0; 32]);
        assert_ne!(nonce_of(&one), nonce_of(&two));
        let again = seal(&my_key(), &INPUT, "text 1", password, [0; 32]);
        assert_eq!(one, again);
        let other = seal(&my_key(), &INPUT, "text 1", password, [1; 32]);
        assert_ne!(nonce_of(&one), nonce_of(&other));
    }
}

/// The public function: its own random bytes, and the costs of the presets.
#[test]
fn a_note_is_sealed_with_new_random_bytes_and_the_cost_asked_for() {
    let plain = |_| seal_self_note(&my_key(), &INPUT, "text", None).unwrap();
    let [one, two] = [0, 1].map(plain);
    assert_ne!(nonce_of(&one), nonce_of(&two));
    assert_eq!(one.len(), 4 + 43);
    assert_eq!(try_open(&one, None).as_deref(), Ok("text"));

    let password = Some(("secret", PwCost::Standard));
    let record = seal_self_note(&my_key(), &INPUT, "text", password).unwrap();
    assert_eq!(record.len(), 4 + 62);
    assert_ne!(record[3..19], [0; 16]);
    assert_eq!(record[COSTS_AT..COSTS_AT + 3], [3, 16, 1]);
    assert_eq!(try_open(&record, Some("secret")).as_deref(), Ok("text"));

    for (preset, want) in PwCost::ALL
        .into_iter()
        .zip([[3, 16, 1], [4, 17, 1], [6, 18, 1]])
    {
        let costs = Costs::of_preset(preset).unwrap();
        let block = PasswordBlock {
            salt: [0; 16],
            costs,
        };
        assert_eq!(block.to_bytes()[16..], want);
    }
}

#[test]
fn a_number_that_does_not_fit_its_field_gives_no_context() {
    let kind = Kind::ContactNote { password: false };
    let of = |scripts: &[&[u8]]| context(kind, Network::Mainnet, &INPUT, scripts);
    let long = vec![0; 65_536];
    assert!(of(&[&long[1..]]).is_some() && of(&[&long]).is_none());
    assert!(of(&[&[][..]; 255]).is_some() && of(&[&[][..]; 256]).is_none());
}
