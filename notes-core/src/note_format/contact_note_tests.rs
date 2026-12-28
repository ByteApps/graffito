//! The private note to contacts: the sealing vectors of `docs/note-format-vectors.json`,
//! and what must not open, or not look proven.

use std::sync::OnceLock;

use serde_json::Value;
use sha2::{Digest, Sha256};
use zeroize::{Zeroize, ZeroizeOnDrop};

use super::build::{Draft, FeeRate, MIN_CHANGE};
use super::card::{Card, UncheckedCard, HEAD_LEN, MIN_CARD_LEN, PROOF_KEY_AT, RECEIVE_KEY_AT};
use super::card_record::{CardRecord, Present, Recorded, WrittenCards};
use super::card_tests::{a_card, cards_of, master, noise};
use super::coins::{Cards, Coin, Facts, FirstInput, Place};
use super::contact::{PlacedCard, Standing};
use super::contact_note::*;
use super::inner::*;
use super::own_cards::{numbers_to_try, AllCardKeys, CardKeys, OwnCard, ProofKey};
use super::parse::{outpoint, Outpoint, ParsedTx};
use super::password::{Costs, PasswordBlock, ARGON2_RUNS};
use super::read::{contact_note_parts, CannotRead, MAX_RECIPIENTS};
use super::record::Kind;
use super::sealing::{body_key, commitment, context, Draws};
use super::self_note::SealError;
use super::sender::*;
use super::tests::{bytes_of, number_of, rows, text_of, vectors};
use super::walk::{Walk, WalkEnd};
use super::xwing::{encaps, EncapsSeed, SharedSecret, XWingKey, CIPHERTEXT_LEN, RECEIVE_KEY_LEN};
use super::{BuildError, WriteError, MAX_PAYLOAD_BYTES};
use crate::crypt::{open_aad, seal_with_nonce_aad};
use crate::pq::PwCost;
use crate::Network;

/// The transaction that [`WalkEnd::proven_for_test`] proves.
pub(super) const NOTE: [u8; 32] = [0; 32];

// --- helpers ---

pub(super) const NET: Network = Network::Regtest;
/// Of the notebooks of the vectors, by their place in `keys`.
pub(super) const A: usize = 0;
pub(super) const B: usize = 1;
pub(super) const C: usize = 2;
const INPUT: Outpoint = [0x5a; 36];
const ENTRY: usize = CIPHERTEXT_LEN + 48;
pub(super) const PASSWORD: &str = "correct horse battery staple";

pub(super) fn array<const N: usize>(row: &Value, field: &str) -> [u8; N] {
    bytes_of(row, field).try_into().unwrap()
}

fn hexes(row: &Value, field: &str) -> Vec<Vec<u8>> {
    let of = |v: &Value| hex::decode(v.as_str().unwrap()).unwrap();
    rows(row, field).iter().map(of).collect()
}

/// The stand-in of `check.py` for random bytes: `det(label, 32)`.
pub(super) fn stand_in(label: &str) -> [u8; 32] {
    Sha256::digest([label.as_bytes(), &[0]].concat()).into()
}

pub(super) fn sent_key(of: usize) -> SentNoteKey {
    // Made once: reading the vectors takes a while.
    static SECRETS: [OnceLock<[u8; 32]>; 3] = [const { OnceLock::new() }; 3];
    let make = || SentNoteKey::from_master(&master(&vectors(), of), NET, 0).unwrap();
    SentNoteKey {
        network: NET,
        secret: *SECRETS[of].get_or_init(|| make().secret),
    }
}

pub(super) fn card_keys(of: usize) -> &'static AllCardKeys {
    static KEYS: [OnceLock<AllCardKeys>; 3] = [const { OnceLock::new() }; 3];
    KEYS[of].get_or_init(|| AllCardKeys::from_master(&master(&vectors(), of), NET, 0).unwrap())
}

pub(super) fn proof_key(of: usize, number: u8) -> ProofKey {
    let CardKeys { proof, .. } = &card_keys(of).of_card(number).unwrap();
    ProofKey {
        secret: proof.secret,
    }
}

pub(super) fn card(of: usize, number: u8) -> Card {
    let own = cards_of(of).card(number, "", false).unwrap();
    own.card().clone()
}

/// `card` with other bytes from `at` on.
pub(super) fn changed(card: &Card, at: usize, bytes: &[u8]) -> Card {
    let mut raw = card.as_bytes().to_vec();
    raw[at..at + bytes.len()].copy_from_slice(bytes);
    UncheckedCard::new(&raw).check(NET).unwrap()
}

fn origin() -> Outpoint {
    array(&vectors()["card"], "origin")
}

pub(super) fn cheap() -> Costs {
    Costs::from_bytes([1, 10, 1]).unwrap()
}

/// A source that gives `fresh`, then `salt`, then nothing.
pub(super) fn source(
    fresh: [u8; 32],
    salt: [u8; 16],
) -> impl FnMut(&mut [u8]) -> Result<(), SealError> {
    let mut left = vec![salt.to_vec(), fresh.to_vec()];
    move |bytes| {
        bytes.copy_from_slice(&left.pop().ok_or(SealError::NoRandomBytes)?);
        Ok(())
    }
}

/// A sender that the public functions refuse too: the vectors name cards without the
/// promise and make tags for them all the same.
pub(super) fn from<'a>(
    hash: [u8; 32],
    items: &[u8],
    proof: Option<&'a ProofKey>,
) -> SenderCard<'a> {
    SenderCard {
        hash,
        network: NET,
        items: items.to_vec().into(),
        proof,
        origin: None,
    }
}

/// A notebook that has written no card.
pub(super) fn nobody() -> SenderCard<'static> {
    static EMPTY: OnceLock<WrittenCards> = OnceLock::new();
    let written = EMPTY.get_or_init(|| WrittenCards::new(NET));
    match written.present() {
        Present::NoCard(no_card) => SenderCard::none(no_card),
        other => panic!("{other:?}"),
    }
}

/// Names `card`, written with [`origin`] as the last one.
pub(super) fn naming<'a>(
    card: &OwnCard,
    introduce: Introduce,
    proof: Option<&'a ProofKey>,
) -> Result<SenderCard<'a>, SealError> {
    let mut written = WrittenCards::new(NET);
    written.add(card, &origin()).unwrap();
    let written: &WrittenCards = Box::leak(Box::new(written));
    match written.present() {
        Present::Card(card) => SenderCard::named(card, introduce, proof),
        other => panic!("{other:?}"),
    }
}

/// [`open_sent_note`] for a note that is taken for an own one.
fn open_copy(
    note: &SealedNote,
    key: &SentNoteKey,
    password: Option<&str>,
) -> Result<Content, OpenError> {
    open_sent_note(&SentNote(note.clone()), key, password)
}

fn scripts(to: &[&Card]) -> Vec<Vec<u8>> {
    to.iter().map(|c| c.mailbox_script()).collect()
}

pub(super) fn at(record: &[u8], first_input: Outpoint, recipients: &[Vec<u8>]) -> SealedNote {
    SealedNote {
        first_input,
        recipients: recipients.to_vec(),
        record: record.to_vec(),
    }
}

/// A note from A with fixed random bytes.
fn sealed(to: &[&Card], sender: &SenderCard<'_>, text: &str, password: Option<&str>) -> SealedNote {
    let password = password.map(|p| (p, cheap()));
    let random = source([9; 32], [3; 16]);
    let record = seal_with(&sent_key(A), &INPUT, to, sender, text, password, random).unwrap();
    at(&record, INPUT, &scripts(to))
}

/// [`try_numbers`] without the count.
fn open_with_numbers(
    note: &SealedNote,
    cards: &AllCardKeys,
    numbers: impl IntoIterator<Item = u8>,
    is_mine: &dyn Fn(&[u8]) -> bool,
    password: Option<&str>,
) -> Result<ReceivedNote, OpenError> {
    try_numbers(note, cards, numbers, is_mine, password, &mut 0)
}

/// A opened note as `of`, whose mailboxes 0 to 2 may be paid, with cards 0 and 1.
pub(super) fn open_as(
    of: usize,
    note: &SealedNote,
    password: Option<&str>,
) -> Result<ReceivedNote, OpenError> {
    let mine = [0, 1, 2].map(|g| card(of, g).mailbox_script());
    let is_mine = |script: &[u8]| mine.iter().any(|m| m == script);
    open_with_numbers(note, card_keys(of), [1, 0], &is_mine, password)
}

/// The word the vectors use for a result.
pub(super) fn word<T>(result: &Result<T, OpenError>) -> &'static str {
    match result {
        Ok(_) => "opened",
        Err(OpenError::CannotRead(_)) => "cannot-read",
        Err(OpenError::NoKeyFits) => "not-for-this-key",
        Err(OpenError::PasswordNeeded) => "needs-password",
        Err(OpenError::WrongPassword) => "wrong-password",
        Err(OpenError::OutOfMemory) => panic!("out of memory"),
    }
}

fn why<T>(result: Result<T, OpenError>) -> Option<OpenError> {
    result.err()
}

/// Holds an opened note against the field `opened` of a row.
fn assert_opened(content: &Content, want: &Value) {
    assert_eq!(content.text(), text_of(want, "text"));
    let claimed = content.claimed_card().copied().unwrap_or([0; 32]);
    assert_eq!(claimed[..], bytes_of(want, "sender_card"));
    let (mut transaction, mut whole, mut tags) = (None, None, None);
    for item in want["items"].as_array().unwrap() {
        let value = hex::decode(item[1].as_str().unwrap()).unwrap();
        match item[0].as_u64().unwrap() {
            1 => transaction = Some(value),
            2 => whole = Some(value),
            4 => tags = Some(value),
            other => panic!("item {other}"),
        }
    }
    let got = content.card_transaction().map(|t| t.to_vec());
    assert_eq!(got, transaction);
    let got = content
        .whole_card()
        .map(|card| card.to_file()[4..].to_vec());
    assert_eq!(got, whole);
    let got: Vec<u8> = (0..)
        .map_while(|i| content.tag(i))
        .flatten()
        .copied()
        .collect();
    assert_eq!(got, tags.unwrap_or_default());
}

/// Every value on the way of a sealing, from the record, the seeds and the secret of its
/// sender.
fn assert_values(note: &SealedNote, key: &SentNoteKey, values: &Value, password: Option<&str>) {
    let to: Vec<&[u8]> = note.recipients.iter().map(Vec::as_slice).collect();
    let parts = contact_note_parts(&note.record, &to).unwrap();
    let ctx = context(parts.kind, NET, &note.first_input, &to).unwrap();
    assert_eq!(ctx, array(values, "ctx"));
    assert_eq!(parts.sealed[..24], bytes_of(values, "nonce"));
    let all: Vec<u8> = parts.entries.iter().flat_map(|e| *e.ciphertext).collect();
    let kem_hash: [u8; 32] = Sha256::digest(all).into();
    assert_eq!(kem_hash, array(values, "kem_hash"));
    let k = key.note_key(&ctx, &kem_hash);
    assert_eq!(*k, array(values, "K"));
    let password_key = parts.block.map(|b| b.key(password.unwrap()).unwrap());
    let shown = password_key.as_ref().map_or(vec![], |k| k.to_vec());
    assert_eq!(shown, bytes_of(values, "password_key"));
    let password_key = password_key.as_deref();
    assert_eq!(*body_key(&k, password_key, &ctx), array(values, "body_key"));
    assert_eq!(
        *commitment(&k, password_key, &ctx),
        array(values, "commitment")
    );
    assert_eq!(*parts.commitment, array(values, "commitment"));
    let wraps = hexes(values, "wrap_keys");
    assert_eq!(wraps.len(), parts.entries.len());
    for (i, (entry, key)) in parts.entries.iter().zip(wraps).enumerate() {
        let bind = [&ctx[..], &kem_hash, &[i as u8]].concat();
        let blob = [&[0; 24][..], entry.wrap].concat();
        let got = open_aad(&key.try_into().unwrap(), &bind, &blob).unwrap();
        assert_eq!(got, *k);
    }
}

/// `note` with another `inner`, sealed correctly under the same key: what a dishonest
/// sender can make.
pub(super) fn with_inner(note: &SealedNote, key: &SentNoteKey, inner: &[u8]) -> SealedNote {
    let to: Vec<&[u8]> = note.recipients.iter().map(Vec::as_slice).collect();
    let parts = contact_note_parts(&note.record, &to).unwrap();
    let ctx = context(parts.kind, NET, &note.first_input, &to).unwrap();
    let all: Vec<u8> = parts.entries.iter().flat_map(|e| *e.ciphertext).collect();
    let k = key.note_key(&ctx, &Sha256::digest(all).into());
    let aad = [&ctx, parts.head].concat();
    let sealed = seal_with_nonce_aad(&body_key(&k, None, &ctx), &aad, &[4; 24], inner).unwrap();
    let record = [parts.head, &sealed].concat();
    at(&record, note.first_input, &note.recipients)
}

/// Those that no test outside the crate can name, and what a wipe leaves.
#[test]
fn secrets_of_a_sealing_are_wiped() {
    fn wipes<T: ZeroizeOnDrop>(_: &T) {}
    wipes(&EncapsSeed::for_test(&[1; 64]));
    wipes(&Receiver::new(0, 0, &card_keys(B).of_card(0).unwrap()));
    wipes(&SharedSecret::new([1; 32]));
    let mut key = sent_key(A);
    key.zeroize();
    assert_eq!(key.secret, [0; 32]);
}

// --- X-Wing ---

/// Appendix C of draft-connolly-cfrg-xwing-kem-11: seed, eseed, SHA-256 of the public key,
/// SHA-256 of the ciphertext, shared secret. `scripts/note-format/primitives.py` has the
/// same three.
#[test]
fn x_wing_vectors_of_the_draft() {
    let bytes = |text: &str| hex::decode(text).unwrap();
    for [seed, eseed, public_hash, ciphertext_hash, secret] in [
        [
            "7f9c2ba4e88f827d616045507605853ed73b8093f6efbc88eb1a6eacfa66ef26",
            "3cb1eea988004b93103cfb0aeefd2a686e01fa4a58e8a3639ca8a1e3f9ae57e2\
             35b8cc873c23dc62b8d260169afa2f75ab916a58d974918835d25e6a435085b2",
            "2e816deebcd76c5c80d0cd2d174478871658e8e2ff42bc9d4a6e486372e856bb",
            "17cd532d657e44c897ca6583e548a5424fc70bf54f99515a4d2bcf99e3469f33",
            "d2df0522128f09dd8e2c92b1e905c793d8f57a54c3da25861f10bf4ca613e384",
        ],
        [
            "badfd6dfaac359a5efbb7bcc4b59d538df9a04302e10c8bc1cbf1a0b3a5120ea",
            "17cda7cfad765f5623474d368ccca8af0007cd9f5e4c849f167a580b14aabdef\
             aee7eef47cb0fca9767be1fda69419dfb927e9df07348b196691abaeb580b32d",
            "c42ba5f8430d7d2c83739338203819f090e8303ce9c8b02107c272bfa5376916",
            "1661ea86d608a1924ba30840cb0a65f13ae051e3aec9cf0f064efc0bc92f2154",
            "f2e86241c64d60f6649fbc6c5b7d17180b780a3f34355e64a85749949c45f150",
        ],
        [
            "ef58538b8d23f87732ea63b02b4fa0f4873360e2841928cd60dd4cee8cc0d4c9",
            "22a96188d032675c8ac850933c7aff1533b94c834adbb69c6115bad4692d8619\
             f90b0cdf8a7b9c264029ac185b70b83f2801f2f4b3f70c593ea3aeeb613a7f1b",
            "6b080d6b84f095342092fa7a22423e58bd681397ad0ef00eac92bd254db4fa95",
            "d3ca5578500344b5896cffc4fd740c9311946b82951df155e6fd86a7966b43c6",
            "953f7f4e8c5b5049bdc771d1dffada0dd961477d1a2ae0988baa7ea6898d893f",
        ],
    ] {
        let key = XWingKey::from_seed(&bytes(seed).try_into().unwrap());
        let mut public = [0; RECEIVE_KEY_LEN];
        key.write_public_key(&mut public);
        assert_eq!(hex::encode(Sha256::digest(public)), public_hash);
        let eseed = EncapsSeed::for_test(&bytes(eseed).try_into().unwrap());
        let (shared, ciphertext) = encaps(&public, eseed).unwrap();
        assert_eq!(hex::encode(Sha256::digest(ciphertext)), ciphertext_hash);
        assert_eq!(hex::encode(*shared), secret);
        assert_eq!(
            hex::encode(*key.expand().decaps(&ciphertext).unwrap()),
            secret
        );
    }
}

#[test]
fn x_wing_refuses_bad_keys_and_a_zero_result() {
    let all = vectors();
    let key = XWingKey::from_seed(&[1; 32]);
    let mut public = [0; RECEIVE_KEY_LEN];
    key.write_public_key(&mut public);
    let seed = || EncapsSeed::for_test(&[2; 64]);
    let (_, ciphertext) = encaps(&public, seed()).unwrap();

    let mut zeros = 0;
    for row in rows(&all, "x25519_keys_refused") {
        if row["gives_all_zero"] != true {
            continue;
        }
        zeros += 1;
        let small: [u8; 32] = array(row, "key");
        let mut to = public;
        to[RECEIVE_KEY_LEN - 32..].copy_from_slice(&small);
        assert!(encaps(&to, seed()).is_none(), "{row}");
        let mut from = ciphertext;
        from[CIPHERTEXT_LEN - 32..].copy_from_slice(&small);
        assert!(key.expand().decaps(&from).is_none(), "{row}");
    }
    assert!(zeros >= 5);

    // A coefficient of 4,095 is not below 3,329.
    let mut to = public;
    to[..2].copy_from_slice(&[0xff, 0xff]);
    assert!(encaps(&to, seed()).is_none());
}

// --- vectors ---

#[test]
fn vectors_of_private_notes() {
    let all = vectors();
    let key = sent_key(A);
    let (mut refused, mut with_password) = (0, 0);
    let group = rows(&all, "private_notes");
    assert_eq!(group.len(), 4);
    for row in group {
        let what = text_of(row, "what");
        let input: Outpoint = array(row, "first_input");
        let to: Vec<Card> = [card(B, 0), card(C, 0)][..rows(row, "recipients").len()].to_vec();
        let to: Vec<&Card> = to.iter().collect();
        for (n, (card, want)) in to.iter().zip(rows(row, "recipients")).enumerate() {
            assert_eq!(card.mailbox_script(), bytes_of(want, "script"));
            let keys = card_keys([B, C][n]).of_card(0).unwrap();
            assert_eq!(keys.receive.seed[..], bytes_of(want, "card_seed"));
        }
        let record = bytes_of(row, "record");
        let note = at(&record, input, &scripts(&to));
        let password = row["password"].as_str();
        with_password += usize::from(password.is_some());
        assert_eq!(key.secret, array(row, "copy_secret"));
        assert_values(&note, &key, row, password);

        // What is drawn, and what comes out of it.
        let inner = bytes_of(row, "inner");
        let ctx = array(row, "ctx");
        let fresh = array(row, "random");
        let receive_keys: Vec<_> = to.iter().map(|c| c.receive_key()).collect();
        let draws = Draws::new(&key.secret, &fresh, &ctx, &receive_keys, &inner);
        assert_eq!(draws.nonce()[..], bytes_of(row, "nonce"));
        for (i, eseed) in hexes(row, "eseeds").into_iter().enumerate() {
            let i8 = [i as u8];
            let drawn = [*draws.draw(&[b"kem", &i8]), *draws.draw(&[b"dh", &i8])].concat();
            assert_eq!(drawn, eseed);
            let seed = EncapsSeed::for_test(&eseed.try_into().unwrap());
            let (shared, ciphertext) = encaps(receive_keys[i], seed).unwrap();
            assert_eq!(shared[..], hexes(row, "shared_secrets")[i]);
            assert_eq!(
                ciphertext,
                record[note_start(&record) + i * ENTRY..][..CIPHERTEXT_LEN]
            );
        }

        // The whole record, made and opened by both sides.
        let end_of_items = inner.len() - text_of(&row["opened"], "text").len() - 1;
        let sender = from(
            inner[..32].try_into().unwrap(),
            &inner[32..end_of_items],
            None,
        );
        let block = password.map(|_| array(row, "password_block"));
        let block = block.map(|b| PasswordBlock::from_bytes(&b).unwrap());
        let salt = block.as_ref().map_or([0; 16], |b| b.salt);
        let costs = password.map(|p| (p, block.as_ref().unwrap().costs));
        let text = text_of(&row["opened"], "text");
        let random = source(fresh, salt);
        let made = seal_with(&key, &input, &to, &sender, text, costs, random).unwrap();
        assert_eq!(made, record, "{what}");
        let got = open_as(B, &note, password).ok().unwrap();
        assert_opened(got.content(), &row["opened"]);
        let copy = open_copy(&note, &key, password).ok().unwrap();
        assert_opened(&copy, &row["opened"]);

        for (case, want) in row["refused"].as_object().expect("no refused cases") {
            assert_eq!(
                refusal(case, &note, password),
                want.as_str().unwrap(),
                "{what}: {case}"
            );
            refused += 1;
        }
    }
    assert_eq!((with_password, refused), (1, 57));
}

/// Where the entries begin.
fn note_start(record: &[u8]) -> usize {
    if record[2] == 0x82 {
        23
    } else {
        4
    }
}

fn flipped(note: &SealedNote, byte: usize) -> SealedNote {
    let mut note = note.clone();
    note.record[byte] ^= 1;
    note
}

/// What comes of one of the cases of `refused`, for B or for the sender.
fn refusal(case: &str, good: &SealedNote, password: Option<&str>) -> &'static str {
    let first = note_start(&good.record);
    let commitment = first + good.recipients.len() * ENTRY;
    let set = |at: usize, bytes: &[u8]| {
        let mut note = good.clone();
        note.record[at..at + bytes.len()].copy_from_slice(bytes);
        note
    };
    let mut other = good.clone();
    let note = match case {
        "other first input" => {
            other.first_input[0] ^= 1;
            other
        }
        // It is the mailbox of C, and B says that it is its own.
        "other recipient script" => {
            other.recipients[0] = card(C, 0).mailbox_script();
            let got = open_with_numbers(&other, card_keys(B), [1, 0], &|_| true, password);
            return word(&got);
        }
        "second recipient missing" => {
            other.recipients.truncate(1);
            other
        }
        "one recipient too many" => {
            other.recipients.push(card(C, 0).mailbox_script());
            other
        }
        "reader without the card key" => {
            return word(&open_with_numbers(
                good,
                card_keys(B),
                [1],
                &|_| true,
                password,
            ));
        }
        "bit in the ML-KEM ciphertext" => flipped(good, first),
        "bit in the X25519 key" => flipped(good, first + 1_088),
        "X25519 key all zero" => set(first + 1_088, &[0; 32]),
        "bit in the wrap" => flipped(good, first + CIPHERTEXT_LEN),
        "bit in the commitment" => flipped(good, commitment),
        "bit in the nonce" => flipped(good, commitment + 32),
        "bit in the tag" => flipped(good, good.record.len() - 1),
        "cut by one byte" => {
            other.record.pop();
            other
        }
        "read by the sender, bit in the second byte of the ML-KEM ciphertext" => {
            let note = flipped(good, first + 1);
            return word(&open_copy(&note, &sent_key(A), password));
        }
        "wrong password" => return word(&open_as(B, good, Some("wrong"))),
        "no password" => return word(&open_as(B, good, None)),
        "17 passes" => set(19, &[17]),
        "2^19 KiB" => set(20, &[19]),
        "2 lanes" => set(21, &[2]),
        other => panic!("no test for {other}"),
    };
    word(&open_as(B, &note, password))
}

/// The generator gives the same bytes again. The rows name no card or text: `check.py`
/// has them.
#[test]
fn vectors_of_repeated_random_bytes_in_notes_to_contacts() {
    let all = vectors();
    let group = &all["repeated_random"];
    let (fresh, input) = (array(group, "random"), array(group, "first_input"));
    let key = sent_key(A);
    let hash: [u8; 32] = array(&all["card"], "card_hash");
    let (proof, b, c) = (proof_key(A, 0), card(B, 0), card(C, 0));
    let wrong_card = changed(&b, RECEIVE_KEY_AT, card(C, 1).receive_key());
    let wrong_proof = changed(&b, PROOF_KEY_AT, card(C, 1).proof_key());
    type Side<'a> = (Vec<&'a Card>, &'a str, bool);
    let of = |what: &str| -> Option<[Side<'_>; 2]> {
        Some(match what {
            "note to a contact, two texts" => [(vec![&b], "Yes", false), (vec![&b], "No", false)],
            "note to a contact, first to a wrong card" => {
                [(vec![&wrong_card], "Yes", false), (vec![&b], "Yes", false)]
            }
            "with the sender proof, two texts" => [(vec![&b], "Yes", true), (vec![&b], "No", true)],
            "with the sender proof, first to a card with another proof key" => {
                [(vec![&wrong_proof], "Yes", true), (vec![&b], "Yes", true)]
            }
            "without the sender proof and with it" => {
                [(vec![&b], "Yes", false), (vec![&b], "Yes", true)]
            }
            "two recipients of one note" => {
                [(vec![&b, &c], "Yes", false), (vec![&b, &c], "Yes", false)]
            }
            "the same note again" => [(vec![&b], "Yes", false), (vec![&b], "Yes", false)],
            _ => return None,
        })
    };
    let mut seen = 0;
    for row in rows(group, "pairs") {
        let what = text_of(row, "what");
        let Some(sides) = of(what) else {
            assert!(what.starts_with("self-note"), "{what}");
            continue;
        };
        let mut made = Vec::new();
        for (side, (to, text, with_proof)) in ["first", "second"].iter().zip(sides) {
            let sender = from(hash, &[], with_proof.then_some(&proof));
            let random = source(fresh, [0; 16]);
            let record = seal_with(&key, &input, &to, &sender, text, None, random).unwrap();
            let want = &row[side];
            assert_eq!(record, bytes_of(want, "record"), "{what}");
            let nonce = record[note_start(&record) + to.len() * ENTRY + 32..][..24].to_vec();
            assert_eq!(nonce, bytes_of(want, "nonce"));
            made.push((
                bytes_of(want, "body_key"),
                nonce,
                record,
                want["eseeds"].clone(),
            ));
        }
        let [one, two] = &made[..] else { panic!() };
        let same = |x: bool| Value::from(x);
        assert_eq!(
            same((&one.0, &one.1) == (&two.0, &two.1)),
            row["same_key_and_nonce"]
        );
        assert_eq!(same(one.2 == two.2), row["same_record"]);
        assert_eq!(same(one.3 == two.3), row["same_eseed"]);
        assert!(
            one.2 == two.2 || (&one.0, &one.1) != (&two.0, &two.1),
            "{what}"
        );
        seen += 1;
    }
    assert_eq!(seen, 7);
}

/// The second note of `private_notes`, its good record and two bad ones.
#[test]
fn vectors_of_the_writers_check() {
    let all = vectors();
    let row = &rows(&all, "private_notes")[1];
    let (b, c) = (card(B, 0), card(C, 0));
    let good = at(
        &bytes_of(row, "record"),
        array(row, "first_input"),
        &scripts(&[&b, &c]),
    );
    let mut other_k = good.clone();
    other_k.record = bytes_of(&all["different_key_for_one_recipient"], "record");
    let notes = [other_k, flipped(&good, good.record.len() - 1), good.clone()];
    let shared: Vec<SharedSecret> = hexes(row, "shared_secrets")
        .into_iter()
        .map(|s| SharedSecret::new(s.try_into().unwrap()))
        .collect();
    let (key, inner) = (sent_key(A), bytes_of(row, "inner"));
    let check = |note, shared: &[_], inner: &[u8]| check_sealed(note, &key, shared, inner, None);
    let cases = rows(&all, "writer_check");
    assert_eq!(cases.len(), 3);
    for case in cases {
        let hash = bytes_of(case, "record_sha256");
        let is_it = |n: &&SealedNote| Sha256::digest(&n.record)[..] == hash;
        let note = notes
            .iter()
            .find(is_it)
            .expect("a record that is not known");
        let want = match text_of(case, "result") {
            "ok" => Ok(()),
            _ => Err(SealError::Check),
        };
        assert_eq!(check(note, &shared, &inner), want, "{case}");
        let opens = open_copy(note, &key, None).is_ok();
        assert_eq!(Value::from(opens), case["opens_for_the_sender"]);
    }
    assert_eq!(check(&good, &shared[..1], &inner), Err(SealError::Check));
    assert_eq!(check(&good, &shared, &inner[1..]), Err(SealError::Check));
    let turned = [shared[1].clone(), shared[0].clone()];
    assert_eq!(check(&good, &turned, &inner), Err(SealError::Check));
}

#[test]
fn vectors_of_dishonest_senders() {
    let all = vectors();
    let row = &all["different_key_for_one_recipient"];
    let to = scripts(&[&card(B, 0), &card(C, 0)]);
    let note = at(&bytes_of(row, "record"), array(row, "first_input"), &to);
    let first = open_as(B, &note, None).ok().unwrap();
    assert_eq!(first.content().text(), text_of(row, "recipient_0"));
    let second = open_as(C, &note, None);
    assert_eq!(word(&second), text_of(row, "recipient_1"));
    assert_eq!(why(second), Some(OpenError::CannotRead(CannotRead::Body)));

    let row = &all["all_zero_x25519_key_well_wrapped"];
    let to = [bytes_of(row, "recipient_script")];
    let note = at(&bytes_of(row, "record"), array(row, "first_input"), &to);
    assert_eq!(
        card_keys(B).of_card(0).unwrap().receive.seed,
        array(row, "card_seed")
    );
    assert_eq!(word(&open_as(B, &note, None)), text_of(row, "result"));
}

/// Each of these is sealed correctly, so only the check of the inner part can refuse it.
#[test]
fn vectors_of_the_inner_part() {
    let all = vectors();
    let key = sent_key(A);
    let good = sealed(&[&card(B, 0)], &nobody(), "x", None);
    let cases = rows(&all, "inner_checks");
    assert_eq!(cases.len(), 18);
    for case in cases {
        let what = text_of(case, "what");
        let note = with_inner(&good, &key, &bytes_of(case, "inner"));
        let (got, copy) = (open_as(B, &note, None), open_copy(&note, &key, None));
        assert_eq!(word(&got), text_of(case, "result"), "{what}");
        assert_eq!(why(got), why(copy), "{what}");
        let reason = match what {
            _ if text_of(case, "result") == "opened" => continue,
            // Too short for any text: seen before a key is tried.
            "no text" => CannotRead::Damaged,
            "text with a control character" | "text not UTF-8" => CannotRead::Text,
            _ => CannotRead::Inner,
        };
        let copy = why(open_copy(&note, &key, None));
        assert_eq!(copy, Some(OpenError::CannotRead(reason)), "{what}");
    }
}

#[test]
fn vectors_of_the_sender_proof() {
    let all = vectors();
    let group = &all["sender_proof"];
    assert_eq!(text_of(group, "reader"), "keys[2], card 0");
    let mine = card(C, 0).mailbox_script();
    let (key, proof) = (sent_key(A), proof_key(A, 0));
    let cases = rows(group, "rows");
    assert_eq!(cases.len(), 26);
    let (mut right, mut made_again, mut later) = (0, 0, 0);
    for row in cases {
        let what = text_of(row, "what");
        let to = hexes(row, "recipient_scripts");
        let note = at(&bytes_of(row, "record"), array(row, "first_input"), &to);
        let password = Some(PASSWORD);
        let is_mine = |script: &[u8]| script == mine;
        let got = open_received_note(&note, card_keys(C), 0, &is_mine, password);
        let got = got.unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_opened(got.content(), &row["opened"]);

        // Places in blocks: where the ids stand in the row.
        let blocks = hexes(row, "blocks");
        let place = |txid: &[u8]| Standing::InBlock {
            height: blocks.iter().position(|b| b == txid).unwrap() as u32,
            index: 0,
        };
        let replaced = row["replaced_by_hand"].as_object().unwrap();
        let instead = |hash: &str| Some(place(&hex::decode(replaced.get(hash)?.as_str()?).ok()?));
        let known: Vec<KnownCard> = row["known_cards"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(hash, _)| KnownCard {
                hash: hex::decode(hash).unwrap().try_into().unwrap(),
                proof_key: array(&row["known_cards"], hash),
                taken_instead: instead(hash),
            })
            .collect();
        assert!(!known.is_empty());
        // The note is the last transaction, or stands before the card taken instead.
        let last = blocks.len() as u32 - 1 - u32::from(what.ends_with("before that"));
        let standing = Standing::InBlock {
            height: last,
            index: 0,
        };
        let sender = got.sender(card_keys(C), &known, standing).unwrap();
        assert_eq!(tag_word(sender.tag()), text_of(row, "tag"), "{what}");
        let end = match text_of(row, "chain") {
            "proven" => WalkEnd::proven_for_test(),
            "chain-broken" => WalkEnd::ChainBroken,
            "not-proven" => WalkEnd::NotProven,
            other => panic!("{other}"),
        };
        // Cards and places as in the rows: the promise stands on the chain already, or it
        // comes on the way, and the walk takes it over.
        let promised = row["promise_in_force"].as_bool().unwrap();
        let comes_later = matches!(
            what,
            "the contact had the card without the promise, which was added before the note"
                | "the same, the tag left out and the older card named"
        );
        let held = placed(&a_card(0, "Ana", promised && !comes_later));
        let again = recorded(&a_card(0, "Ana", true));
        let more = if comes_later { &[again][..] } else { &[] };
        later += usize::from(comes_later);
        let walk = Walk::over_for_test(&held, more, end);
        let shown = match sender.shown(&NOTE, &held, &walk).unwrap() {
            ShownSender::FromCard(_) => "from the contact whose card is named",
            ShownSender::FromChain { .. } => "from the contact of the chain",
            ShownSender::OnChainNotChecked => "on the contact's chain, sender cannot be checked",
            ShownSender::SaysItIsFrom(_) => "says it is from the contact, sender cannot be checked",
            ShownSender::Unknown => "unknown sender",
        };
        assert_eq!(shown, text_of(row, "shown"), "{what}");
        right += usize::from(sender.tag() == Tag::Right);

        // The notes of A with an honest tag, made again to the byte.
        let honest = matches!(
            what,
            "with the promise, on the chain"
                | "the same with a password"
                | "two recipients, C is the second"
                | "with the promise, after the chain broke"
        );
        if honest {
            let hash = *got.content().claimed_card().unwrap();
            let own = a_card(0, "Ana", true);
            assert_eq!(own.card().hash(&origin()), hash);
            let named = naming(&own, Introduce::No, Some(&proof));
            let (b, c) = (card(B, 0), card(C, 0));
            let cards = if to.len() == 2 {
                vec![&b, &c]
            } else {
                vec![&c]
            };
            let locked = note.record[2] == 0x82;
            let salt = locked.then(|| note.record[3..19].try_into().unwrap());
            let random = source(stand_in("sender proof"), salt.unwrap_or([0; 16]));
            let password = locked.then_some((PASSWORD, cheap()));
            let (named, text) = (named.ok().unwrap(), got.content().text());
            let made = seal_with(
                &key,
                &note.first_input,
                &cards,
                &named,
                text,
                password,
                random,
            );
            assert_eq!(made.unwrap(), note.record, "{what}");
            assert_values(&note, &key, &row["values"], Some(PASSWORD));
            made_again += 1;
        }
    }
    assert_eq!((right, made_again, later), (7, 4, 2));

    // The recipient can make the same tag, so it shows nothing to anybody else.
    let row = &cases[1];
    let on = a_card(0, "Ana", true);
    let c = card(C, 0);
    let keys = RecipientKeys {
        receive: *c.receive_key(),
        proof: *c.proof_key(),
    };
    let (ctx, commitment) = (
        array(&row["values"], "ctx"),
        array(&row["values"], "commitment"),
    );
    let hash = on.card().hash(&origin());
    let tagged = Tagged {
        sender_card: &hash,
        ctx: &ctx,
        commitment: &commitment,
        rest: &[&[0], text_of(&row["opened"], "text").as_bytes()],
    };
    let by_c = tagged
        .tag(&proof_key(C, 0), on.card().proof_key(), &keys)
        .unwrap();
    assert_eq!(by_c[..], bytes_of(group, "tag_made_by_the_recipient"));
    assert_eq!(text_of(group, "proof_key_of_small_order"), "refused");
    assert!(tagged.tag(&proof, &[0; 32], &keys).is_none());
}

fn tag_word(tag: Tag) -> &'static str {
    match tag {
        Tag::None => "no-tag",
        Tag::CardNotKnown => "card-not-known",
        Tag::Wrong => "wrong-tag",
        Tag::CardReplaced => "card-replaced",
        Tag::Right => "right-tag",
    }
}

#[test]
fn vectors_of_notes_received_after_a_restore() {
    let all = vectors();
    let group = &all["received_after_restore"];
    assert_eq!(text_of(group, "notebook"), "keys[0]");
    let records = number_of(group, "own_card_records");
    let notes = rows(group, "notes");
    assert_eq!(notes.len(), 3);
    for row in notes {
        let mailbox = bytes_of(row, "mailbox_script");
        let note = at(
            &bytes_of(row, "record"),
            array(group, "first_input"),
            core::slice::from_ref(&mailbox),
        );
        let is_mine = |script: &[u8]| script == mailbox;
        let got = open_received_note(&note, card_keys(A), records, &is_mine, None);
        let got = got.ok().unwrap();
        assert_eq!(
            usize::from(got.opened_with_card()),
            number_of(row, "opened_with_card")
        );
        assert_eq!(got.content().text(), text_of(row, "text"));
        let known = KnownCard {
            hash: *got.content().claimed_card().unwrap(),
            proof_key: *card(B, 0).proof_key(),
            taken_instead: None,
        };
        let tag = got
            .sender(card_keys(A), &[known], Standing::Waiting)
            .unwrap()
            .tag();
        assert_eq!(tag_word(tag), text_of(row, "tag"));
    }
}

// --- opening ---

/// Two of my mailboxes in one note: the first number that fits is the one that opened.
#[test]
fn the_card_numbers_are_tried_in_their_order() {
    let (zero, two) = (card(B, 0), card(B, 2));
    let note = sealed(&[&zero, &two], &nobody(), "x", None);
    for (records, opened, tries) in [(0, 0, 1), (1, 0, 3), (2, 2, 2), (3, 2, 4)] {
        let mut tried = 0;
        let got = count_open_received_note(
            &note,
            card_keys(B),
            records,
            &|_| true,
            None,
            &mut tried,
        );
        assert_eq!(got.ok().unwrap().opened_with_card(), opened, "{records}");
        assert_eq!(tried, tries, "{records}");
    }
}

/// Every output that pays the notebook is tried, and no other one.
#[test]
fn only_my_own_outputs_are_opened() {
    let (b, c) = (card(B, 0), card(C, 0));
    let note = sealed(&[&c, &b], &nobody(), "x", None);
    let mine = b.mailbox_script();
    let open = |is_mine: &dyn Fn(&[u8]) -> bool| {
        let got = open_with_numbers(&note, card_keys(B), [0], is_mine, None);
        got.map(|note| note.content().text().to_owned())
    };
    assert_eq!(open(&|s| s == mine).as_deref(), Ok("x"));
    assert_eq!(open(&|_| true).as_deref(), Ok("x"));
    assert_eq!(open(&|s| s != mine), Err(OpenError::NoKeyFits));
    assert_eq!(open(&|_| false), Err(OpenError::NoKeyFits));
}

/// One recipient's entry in the place of another one's opens for nobody.
#[test]
fn entries_cannot_change_places() {
    let (b, c) = (card(B, 0), card(C, 0));
    let mut note = sealed(&[&b, &c], &nobody(), "x", None);
    let (one, two) = note.record[4..4 + 2 * ENTRY].split_at_mut(ENTRY);
    one.swap_with_slice(two);
    for of in [B, C] {
        let got = open_with_numbers(&note, card_keys(of), [0], &|_| true, None);
        assert_eq!(why(got), Some(OpenError::NoKeyFits));
    }
    // Only the wraps.
    let mut note = sealed(&[&b, &c], &nobody(), "x", None);
    let (one, two) = note.record[4..4 + 2 * ENTRY].split_at_mut(ENTRY);
    one[CIPHERTEXT_LEN..].swap_with_slice(&mut two[CIPHERTEXT_LEN..]);
    let got = open_with_numbers(&note, card_keys(B), [0], &|_| true, None);
    assert_eq!(why(got), Some(OpenError::NoKeyFits));
}

/// The network, the order of the recipients and the password bit are in the context.
#[test]
fn another_place_does_not_open() {
    let (b, c) = (card(B, 0), card(C, 0));
    let note = sealed(&[&b, &c], &nobody(), "x", None);
    assert!(open_as(B, &note, None).is_ok());
    let mut turned = note.clone();
    turned.recipients.reverse();
    let got = open_with_numbers(&turned, card_keys(B), [0], &|_| true, None);
    assert_eq!(why(got), Some(OpenError::NoKeyFits));
    let key = SentNoteKey {
        network: Network::Signet,
        secret: sent_key(A).secret,
    };
    let body = OpenError::CannotRead(CannotRead::Body);
    assert_eq!(why(open_copy(&note, &key, None)), Some(body));
    assert_eq!(why(open_copy(&note, &sent_key(B), None)), Some(body));

    let mut bare = sealed(&[&b], &nobody(), "x", Some("secret"));
    bare.record[2] = 0x02;
    bare.record.drain(3..22);
    assert_eq!(why(open_as(B, &bare, None)), Some(OpenError::NoKeyFits));
    assert_eq!(why(open_copy(&bare, &sent_key(A), None)), Some(body));
}

/// Argon2 runs for a reader whose key fits, with costs that are allowed, and for nobody
/// else.
#[test]
fn argon2_runs_only_when_a_key_fits() {
    let note = sealed(&[&card(B, 0)], &nobody(), "x", Some("secret"));
    let runs = |f: &dyn Fn() -> Option<OpenError>| {
        let before = ARGON2_RUNS.get();
        let got = f();
        (got, ARGON2_RUNS.get() - before)
    };
    let stranger = |p| {
        let got = open_with_numbers(&note, card_keys(C), [0, 1], &|_| true, p);
        why(got)
    };
    assert_eq!(
        runs(&|| stranger(Some("secret"))),
        (Some(OpenError::NoKeyFits), 0)
    );
    assert_eq!(runs(&|| stranger(None)), (Some(OpenError::NoKeyFits), 0));
    for none in [None, Some("")] {
        let needed = (Some(OpenError::PasswordNeeded), 0);
        assert_eq!(runs(&|| why(open_as(B, &note, none))), needed);
        assert_eq!(runs(&|| why(open_copy(&note, &sent_key(A), none))), needed);
    }
    assert_eq!(runs(&|| why(open_as(B, &note, Some("secret")))), (None, 1));
    let wrong = (Some(OpenError::WrongPassword), 1);
    assert_eq!(runs(&|| why(open_as(B, &note, Some("Secret")))), wrong);
    assert_eq!(runs(&|| why(open_copy(&note, &sent_key(A), Some("")))).1, 0);

    let refused = (Some(OpenError::CannotRead(CannotRead::PasswordCosts)), 0);
    for (at, allowed) in [(19, 1..=16), (20, 10..=18), (21, 1..=1)] {
        for value in (0..=u8::MAX).filter(|v| !allowed.contains(v)) {
            let mut costly = note.clone();
            costly.record[at] = value;
            assert_eq!(runs(&|| why(open_as(B, &costly, Some("secret")))), refused);
            let sent = || why(open_copy(&costly, &sent_key(A), Some("secret")));
            assert_eq!(runs(&sent), refused);
        }
    }
    // Without a password in the note nothing is asked for, whatever was typed.
    let plain = sealed(&[&card(B, 0)], &nobody(), "x", None);
    assert_eq!(runs(&|| why(open_as(B, &plain, Some("secret")))), (None, 0));
}

/// One bit in every byte, for the recipient and for the sender.
#[test]
fn no_changed_byte_opens() {
    let own = a_card(0, "Ana", true);
    let proof = proof_key(A, 0);
    let from = naming(&own, Introduce::No, Some(&proof));
    let note = sealed(&[&card(B, 0)], &from.ok().unwrap(), "x", None);
    let commitment = 4 + ENTRY;
    for byte in 0..note.record.len() {
        // The entry is long, and every byte of it is in one of three values.
        if (4..commitment).contains(&byte) && byte % 37 != 0 && byte < commitment - 80 {
            continue;
        }
        let bad = flipped(&note, byte);
        let got = why(open_as(B, &bad, None)).unwrap_or_else(|| panic!("{byte} opens"));
        let copy = why(open_copy(&bad, &sent_key(A), None));
        match byte {
            0..=3 => assert!(matches!(got, OpenError::CannotRead(_)), "{byte}"),
            _ if byte < commitment => assert_eq!(got, OpenError::NoKeyFits, "{byte}"),
            _ => assert_eq!(got, OpenError::CannotRead(CannotRead::Body), "{byte}"),
        }
        assert!(matches!(copy, Some(OpenError::CannotRead(_))), "{byte}");
    }
    for len in 0..note.record.len() {
        let mut cut = note.clone();
        cut.record.truncate(len);
        assert!(matches!(
            why(open_copy(&cut, &sent_key(A), None)),
            Some(OpenError::CannotRead(_))
        ));
    }
}

#[test]
fn hostile_bytes_get_an_answer() {
    let before = ARGON2_RUNS.get();
    let (b, c) = (card(B, 0), card(C, 0));
    let to = scripts(&[&b, &c]);
    for seed in 0..300 {
        let dice = noise(seed, 8);
        let mut record = noise(
            seed + 1_000,
            usize::from(dice[0]) * 20 + usize::from(dice[1]),
        );
        for (at, byte) in [0xff, 1, [2, 0x82][usize::from(dice[2] % 2)]]
            .into_iter()
            .enumerate()
        {
            if let Some(there) = record.get_mut(at) {
                *there = byte;
            }
        }
        let count = usize::from(dice[3] % 3);
        for at in [3, 22] {
            if let (Some(there), true) = (record.get_mut(at), dice[4] > 63) {
                *there = count as u8;
            }
        }
        let note = at(&record, INPUT, &to[..count]);
        let got = open_with_numbers(&note, card_keys(B), [0], &|_| true, Some("x"));
        assert!(got.is_err());
        // Its key always "fits", so a password is asked for, but only with costs in range.
        if record.get(2) == Some(&2) {
            assert!(open_copy(&note, &sent_key(A), None).is_err());
        }
    }
    assert_eq!(ARGON2_RUNS.get(), before);
    let mut long = at(&[0xff, 1, 2, 1], INPUT, &to[..1]);
    long.record.resize(MAX_PAYLOAD_BYTES + 1, 0);
    let got = why(open_copy(&long, &sent_key(A), None));
    assert_eq!(got, Some(OpenError::CannotRead(CannotRead::TooLong)));

    // Any inner part, sealed correctly.
    let good = sealed(&[&b], &nobody(), "x", None);
    let key = sent_key(A);
    for seed in 0..300 {
        let mut inner = noise(seed, 34 + seed as usize % 90);
        inner[32] = [0, 1, 2, 4][seed as usize % 4];
        inner[33] = 0;
        let note = with_inner(&good, &key, &inner);
        let got = open_copy(&note, &key, None);
        if let Ok(content) = got {
            assert!(!content.text().is_empty());
        }
    }
}

// --- the sender ---

pub(super) fn placed(own: &OwnCard) -> PlacedCard {
    PlacedCard {
        card: own.card().clone(),
        origin: origin(),
        carrier: [7; 32],
    }
}

/// Its hash, recorded again further on the chain.
fn recorded(own: &OwnCard) -> CardRecord {
    CardRecord {
        recorded: Recorded::Hash(own.card().hash(&[8; 36])),
        origin: [8; 36],
        carrier: [8; 32],
    }
}

/// The promise and the proof go together, and the proof key is that of the card.
#[test]
fn the_sender_proof_is_made_when_the_card_promises_it_and_only_then() {
    let (off, on) = (a_card(0, "Ana", false), a_card(0, "Ana", true));
    let (right, next, theirs) = (proof_key(A, 0), proof_key(A, 1), proof_key(B, 0));
    let named = |card, proof| {
        let named = naming(card, Introduce::No, proof);
        named.map(|_| ()).err()
    };
    assert_eq!(named(&off, None), None);
    assert_eq!(named(&on, Some(&right)), None);
    let refused = Some(SealError::SenderProof);
    assert_eq!(named(&on, None), refused);
    assert_eq!(named(&off, Some(&right)), refused);
    assert_eq!(named(&on, Some(&next)), refused);
    assert_eq!(named(&on, Some(&theirs)), refused);

    let standing = Standing::Waiting;
    let without = naming(&off, Introduce::No, None).ok().unwrap();
    let note = sealed(&[&card(B, 0)], &without, "x", None);
    let got = open_as(B, &note, None).ok().unwrap();
    let sender = got
        .sender(card_keys(B), &[KnownCard::in_use(&placed(&off))], standing)
        .unwrap();
    assert_eq!(sender.tag(), Tag::None);
    let with = naming(&on, Introduce::No, Some(&right));
    let longer = sealed(&[&card(B, 0)], &with.ok().unwrap(), "x", None);
    assert_eq!(longer.record.len(), note.record.len() + 3 + 16);
    let got = open_as(B, &longer, None).ok().unwrap();
    let sender = got
        .sender(card_keys(B), &[KnownCard::in_use(&placed(&on))], standing)
        .unwrap();
    assert_eq!(sender.tag(), Tag::Right);
}

/// Only a right tag, or a proven chain without a promise, says who a note is from.
#[test]
fn an_unproven_sender_never_looks_proven() {
    let on = a_card(0, "Ana", true);
    let proof = proof_key(A, 0);
    let known = KnownCard::in_use(&placed(&on));
    let named = naming(&on, Introduce::No, Some(&proof)).ok().unwrap();
    let (b, c) = (card(B, 0), card(C, 0));
    let honest = open_as(B, &sealed(&[&b, &c], &named, "x", None), None)
        .ok()
        .unwrap();
    let theirs = proof_key(C, 0);
    let forged = from(known.hash, &[], Some(&theirs));
    let forged = open_as(B, &sealed(&[&b, &c], &forged, "x", None), None)
        .ok()
        .unwrap();
    let bare = from(known.hash, &[], None);
    let bare = open_as(B, &sealed(&[&b, &c], &bare, "x", None), None)
        .ok()
        .unwrap();
    let nobody = open_as(B, &sealed(&[&b], &nobody(), "x", None), None)
        .ok()
        .unwrap();

    let ends = [
        WalkEnd::proven_for_test(),
        WalkEnd::WaitingForConfirmation,
        WalkEnd::NotChecked,
        WalkEnd::NotProven,
        WalkEnd::SourceContradictsItself,
        WalkEnd::ChainBroken,
        WalkEnd::ChainEnded,
    ];
    let other = KnownCard {
        proof_key: *c.proof_key(),
        ..known
    };
    let small = KnownCard {
        proof_key: [0; 32],
        ..known
    };
    let at = Standing::Waiting;
    for (sender, tag) in [
        (
            honest.sender(card_keys(B), &[known], at).unwrap(),
            Tag::Right,
        ),
        (
            honest.sender(card_keys(B), &[], at).unwrap(),
            Tag::CardNotKnown,
        ),
        (
            honest.sender(card_keys(B), &[other], at).unwrap(),
            Tag::Wrong,
        ),
        (
            honest.sender(card_keys(B), &[small], at).unwrap(),
            Tag::Wrong,
        ),
        (
            forged.sender(card_keys(B), &[known], at).unwrap(),
            Tag::Wrong,
        ),
        (bare.sender(card_keys(B), &[known], at).unwrap(), Tag::None),
        (
            nobody.sender(card_keys(B), &[known], at).unwrap(),
            Tag::None,
        ),
    ] {
        assert_eq!(sender.tag(), tag);
        for end in ends {
            for promised in [false, true] {
                let held = placed(&a_card(0, "Ana", promised));
                let shown = |note, end| {
                    let walk = Walk::over_for_test(&held, &[], end);
                    sender.shown(note, &held, &walk).unwrap()
                };
                // The proof of another note is none for this one.
                assert_eq!(shown(&[1; 32], end), shown(&NOTE, WalkEnd::NotProven));
                let shown = shown(&NOTE, end);
                if tag == Tag::Right {
                    assert_eq!(shown, ShownSender::FromCard(known.hash));
                    continue;
                }
                assert!(!matches!(shown, ShownSender::FromCard(_)));
                let by_the_chain = end.is_proven() && !promised && tag != Tag::Wrong;
                assert_eq!(
                    matches!(shown, ShownSender::FromChain { .. }),
                    by_the_chain,
                    "{tag:?} {end:?}"
                );
            }
        }
    }
    assert_eq!(nobody.content().claimed_card(), None);
}

/// A tag for a card replaced by hand counts only before the card taken instead, whatever
/// else the list of cards has.
#[test]
fn a_card_replaced_by_hand_proves_no_later_note() {
    let on = a_card(0, "Ana", true);
    let proof = proof_key(A, 0);
    let named = naming(&on, Introduce::No, Some(&proof)).ok().unwrap();
    let got = open_as(B, &sealed(&[&card(B, 0)], &named, "x", None), None)
        .ok()
        .unwrap();
    let block = |height| Standing::InBlock { height, index: 1 };
    let in_use = KnownCard::in_use(&placed(&on));
    let replaced = KnownCard {
        taken_instead: Some(block(10)),
        ..in_use
    };
    for known in [&[replaced][..], &[in_use, replaced], &[replaced, in_use]] {
        assert_eq!(
            got.sender(card_keys(B), known, block(9)).unwrap().tag(),
            Tag::Right
        );
        for later in [block(10), block(11), Standing::Waiting] {
            assert_eq!(
                got.sender(card_keys(B), known, later).unwrap().tag(),
                Tag::CardReplaced
            );
        }
    }
    assert_eq!(
        got.sender(card_keys(B), &[in_use], block(11))
            .unwrap()
            .tag(),
        Tag::Right
    );
}

/// The opened note keeps no private key. The card is taken by its own number, and the
/// cards of another notebook give no answer instead of "wrong".
#[test]
fn the_sender_is_checked_with_the_card_that_opened_the_note() {
    let own = a_card(0, "Ana", true);
    let proof = proof_key(A, 0);
    let named = naming(&own, Introduce::No, Some(&proof)).ok().unwrap();
    let known = [KnownCard::in_use(&placed(&own))];
    let at = Standing::Waiting;
    for number in [0, 1] {
        let note = sealed(&[&card(B, number)], &named, "x", None);
        let got = open_as(B, &note, None).ok().unwrap();
        // Every field: a new one has to be named here.
        let Receiver {
            number: opened_with,
            index,
            public: RecipientKeys { receive, proof },
        } = &got.receiver;
        assert_eq!((*opened_with, *index), (number, 0));
        assert_eq!(receive, card(B, number).receive_key());
        assert_eq!(proof, card(B, number).proof_key());
        let sender = got.sender(card_keys(B), &known, at).unwrap();
        assert_eq!(sender.tag(), Tag::Right, "card {number}");
        let wrong = got.sender(card_keys(C), &known, at);
        assert_eq!(wrong, Err(OtherNotebook));
    }
}

/// A note that only the chain shows, and that names a card which is not on that chain
/// (9.6): with a warning. Naming none is no reason for one.
#[test]
fn a_card_that_is_not_on_the_chain_gets_a_warning() {
    let (ana, bo) = (a_card(0, "Ana", false), cards_of(1).card(0, "Bo", false));
    let (ana_there, bo_there) = (placed(&ana), placed(&bo.unwrap()));
    let named = naming(&ana, Introduce::No, None).ok().unwrap();
    let again = CardRecord {
        recorded: Recorded::Hash(ana.card().hash(&origin())),
        ..recorded(&ana)
    };
    for (from, held, more, warned) in [
        (&named, &bo_there, &[][..], true),
        (&named, &bo_there, &[again], false),
        (&named, &ana_there, &[], false),
        (&nobody(), &bo_there, &[], false),
    ] {
        let note = sealed(&[&card(B, 0)], from, "x", None);
        let got = open_as(B, &note, None).ok().unwrap();
        let walk = Walk::over_for_test(held, more, WalkEnd::proven_for_test());
        // Also for a card of another contact.
        for known in [&[][..], &[KnownCard::in_use(&ana_there)]] {
            let sender = got.sender(card_keys(B), known, Standing::Waiting).unwrap();
            let names_another_card = warned;
            assert_eq!(
                sender.shown(&NOTE, held, &walk),
                Ok(ShownSender::FromChain { names_another_card })
            );
        }
    }
}

/// The walk, the promise and the cards are those of one contact: a walk from another card
/// is an error, however it ended, and a promise met on the way is in force.
#[test]
fn the_chain_of_one_contact_does_not_serve_another_one() {
    let (ana, eve) = (a_card(0, "Ana", false), a_card(0, "Eve", false));
    let (with, without) = (a_card(0, "Ana", true), placed(&ana));
    let note = sealed(&[&card(B, 0)], &nobody(), "x", None);
    let got = open_as(B, &note, None).ok().unwrap();
    let sender = got.sender(card_keys(B), &[], Standing::Waiting).unwrap();
    let proven = WalkEnd::proven_for_test();
    let mut elsewhere = without.clone();
    elsewhere.origin = [9; 36];
    let mut other_carrier = without.clone();
    other_carrier.carrier = [9; 32];
    for end in [proven, WalkEnd::ChainBroken] {
        let walk = Walk::over_for_test(&without, &[], end);
        for other in [&placed(&eve), &placed(&with), &elsewhere, &other_carrier] {
            let got = sender.shown(&NOTE, other, &walk);
            assert_eq!(got, Err(BuildError::NotThatTransaction));
        }
    }
    let names_another_card = false;
    for (again, want) in [
        (&ana, ShownSender::FromChain { names_another_card }),
        (&with, ShownSender::OnChainNotChecked),
    ] {
        let walk = Walk::over_for_test(&without, &[recorded(again)], proven);
        assert_eq!(sender.shown(&NOTE, &without, &walk), Ok(want));
    }
}

/// The card that a note brings along is the one it names, and can be checked further.
#[test]
fn a_note_brings_the_card_or_its_transaction() {
    let own = a_card(3, "Ana", false);
    let b = card(B, 0);
    let open = |introduce| {
        let from = naming(&own, introduce, None).ok().unwrap();
        open_as(B, &sealed(&[&b], &from, "x", None), None)
            .ok()
            .unwrap()
    };
    let hash = own.card().hash(&origin());
    let got = open(Introduce::No);
    let content = got.content();
    assert!(content.card_transaction().is_none() && content.whole_card().is_none());
    let got = open(Introduce::ByTransaction([7; 32]));
    let content = got.content();
    assert!(content.card_transaction() == Some(&[7; 32]) && content.whole_card().is_none());
    let got = open(Introduce::WholeCard([7; 32]));
    let content = got.content();
    assert!(content.card_transaction().is_none());
    assert_eq!(content.whole_card(), Some(&placed(&own)));
    assert_eq!(content.claimed_card(), Some(&hash));
}

// --- sealing ---

#[test]
fn a_note_that_cannot_be_written_draws_no_random_bytes() {
    let key = sent_key(A);
    let b = card(B, 0);
    let refused = |to: &[&Card], text: &str, password: Option<&str>| {
        let asked = |_: &mut [u8]| panic!("random bytes for a refused note");
        let password = password.map(|p| (p, cheap()));
        let sender = nobody();
        seal_with(&key, &INPUT, to, &sender, text, password, asked).unwrap_err()
    };
    let text = |why| SealError::Text(why);
    assert_eq!(refused(&[&b], "", None), text(WriteError::Empty));
    assert_eq!(
        refused(&[&b], "a\u{7}", None),
        text(WriteError::ControlCharacter)
    );
    assert_eq!(refused(&[&b], "x", Some("")), SealError::EmptyPassword);
    assert_eq!(refused(&[], "x", None), SealError::Recipients);
    assert_eq!(refused(&[&b, &b], "x", None), SealError::Recipients);
    // The same mailbox on two cards: one output cannot have two entries.
    let next = changed(&card(C, 0), 2, &b.as_bytes()[2..22]);
    assert_eq!(
        refused(&[&b, &card(C, 0), &next], "x", None),
        SealError::Recipients
    );
    let many: Vec<Card> = (0..=64).map(|g| card(B, g)).collect();
    let many: Vec<&Card> = many.iter().collect();
    assert_eq!(many.len(), MAX_RECIPIENTS + 1);
    assert_eq!(refused(&many, "x", None), SealError::Recipients);
    // 1,277 bytes stand beside the text.
    let long = "x".repeat(MAX_PAYLOAD_BYTES - 1_276);
    assert_eq!(refused(&[&b], &long, None), text(WriteError::TooLong));
    let fits = sealed(&[&b], &nobody(), &long[1..], None);
    assert_eq!(fits.record.len(), MAX_PAYLOAD_BYTES);

    let mut raw = b.as_bytes().to_vec();
    raw[0] = 0;
    let elsewhere = UncheckedCard::new(&raw).check(Network::Mainnet).unwrap();
    assert_eq!(
        refused(&[&b, &elsewhere], "x", None),
        SealError::OtherNetwork
    );
    let foreign = SenderCard {
        network: Network::Mainnet,
        ..nobody()
    };
    let got = seal_with(
        &key,
        &INPUT,
        &[&b],
        &foreign,
        "x",
        None,
        source([0; 32], [0; 16]),
    );
    assert_eq!(got, Err(SealError::OtherNetwork));
    assert_eq!((HEAD_LEN, MIN_CARD_LEN), (1_302, 1_303));
}

/// The finished record is opened again before it goes out: Argon2 runs a second time.
#[test]
fn a_sealed_note_is_opened_again() {
    let before = ARGON2_RUNS.get();
    sealed(&[&card(B, 0)], &nobody(), "x", Some("secret"));
    assert_eq!(ARGON2_RUNS.get() - before, 2);
}

#[test]
fn nothing_is_sealed_without_random_bytes() {
    let (key, b) = (sent_key(A), card(B, 0));
    for (password, needed) in [(None, 1), (Some(("secret", cheap())), 2)] {
        for given in 0..=needed {
            let mut asked = Vec::new();
            let fill = |bytes: &mut [u8]| {
                asked.push(bytes.len());
                (asked.len() <= given)
                    .then_some(())
                    .ok_or(SealError::NoRandomBytes)
            };
            let sender = nobody();
            let got = seal_with(&key, &INPUT, &[&b], &sender, "x", password, fill);
            assert_eq!(got.is_ok(), given == needed);
            assert!(got.is_ok() || got == Err(SealError::NoRandomBytes));
            // `fresh`, then the salt, and nothing else.
            assert_eq!(asked, [32, 16][..asked.len()]);
        }
    }
}

// --- as a transaction ---

pub(super) fn first() -> FirstInput {
    let coin = Coin {
        outpoint: outpoint(&[1; 32], 1),
        sats: 1_000_000,
        place: Place { chain: 1, index: 0 },
        confirmed: true,
    };
    FirstInput::for_test(coin, true)
}

/// Built, not signed: the transaction pays the mailboxes in the order of the note, and
/// both sides open what it carries.
#[test]
fn a_draft_pays_the_mailboxes_and_opens_again() {
    let (key, b, c) = (sent_key(A), card(B, 0), card(C, 0));
    let own = a_card(0, "Ana", true);
    let proof = proof_key(A, 0);
    let named = naming(&own, Introduce::No, Some(&proof)).ok().unwrap();
    let to = [(&c, 294), (&b, 5_000)];
    let change = [&[0, 20][..], &[9; 20]].concat();
    let rate = |sats| FeeRate::per_vb(sats).unwrap();
    for password in [None, Some(("secret", PwCost::Standard))] {
        let draft = |text| Draft::contact_note(first(), &key, &to, &named, text, password);
        let draft_of_x = draft("x").unwrap();
        let build = |draft: &Draft, sats| {
            let built = draft.build(&[], Cards::Next(0), change.clone(), rate(sats), 0);
            ParsedTx::parse(&built.unwrap().transaction().serialize_legacy()).unwrap()
        };
        let tx = build(&draft_of_x, 2);
        let paid = |i: usize| (tx.outputs()[i].value, tx.outputs()[i].script_pubkey.clone());
        assert_eq!(paid(0), (294, c.mailbox_script()));
        assert_eq!(paid(1), (5_000, b.mailbox_script()));
        assert_eq!(tx.outputs()[2].script_pubkey, change);

        let note = SealedNote::of(&tx).unwrap();
        let typed = password.map(|(p, _)| p);
        let got = open_as(B, &note, typed).ok().unwrap();
        assert_eq!(got.content().text(), "x");
        let tag = got
            .sender(
                card_keys(B),
                &[KnownCard::in_use(&placed(&own))],
                Standing::Waiting,
            )
            .unwrap()
            .tag();
        assert_eq!(tag, Tag::Right);
        assert!(open_copy(&note, &key, typed).is_ok());

        // A higher fee: the same record. Read back from the transaction too.
        let higher = SealedNote::of(&build(&draft_of_x, 9)).unwrap();
        assert_eq!(higher, note);
        let again = Draft::to_replace(&tx, first(), &[]).unwrap();
        assert_eq!(SealedNote::of(&build(&again, 9)).unwrap(), note);
        // The same note asked for again is a new one: new seeds, so a new key.
        let new = SealedNote::of(&build(&draft("x").unwrap(), 2)).unwrap();
        let start = note_start(&note.record);
        assert_ne!(new.record[start..][..32], note.record[start..][..32]);
        assert_ne!(
            new.record[start + 1_088..][..32],
            note.record[start + 1_088..][..32]
        );
    }

    let none = nobody();
    let draft =
        |to: &[(&Card, u64)], text: &str| Draft::contact_note(first(), &key, to, &none, text, None);
    let built = |draft: Draft| draft.build(&[], Cards::Next(0), change.clone(), rate(2), 0);
    let small = draft(&[(&b, 293)], "x").unwrap();
    assert_eq!(built(small), Err(BuildError::Recipient));
    let refused = |why| Err(BuildError::Seal(why));
    assert_eq!(draft(&[], "x"), refused(SealError::Recipients));
    assert_eq!(
        draft(&[(&b, 294), (&b, 294)], "x"),
        refused(SealError::Recipients)
    );
    // 1,162 outputs of 80 bytes: the scripts still fit, the transaction does not (6.5).
    let large = draft(&[(&b, 294)], &"x".repeat(92_900)).unwrap();
    assert_eq!(built(large), Err(BuildError::TooLarge));
    let too_long = Err(BuildError::Text(WriteError::TooLong));
    assert_eq!(draft(&[(&b, 294)], &"x".repeat(97_000)), too_long);
}

/// A foreign note never gets as far as the password.
#[test]
fn only_an_own_note_is_opened_as_a_sent_one() {
    let (key, b, none) = (sent_key(A), card(B, 0), nobody());
    let own = [&[0, 20][..], &[9; 20]].concat();
    let note_from = |first| {
        let password = Some(("secret", PwCost::Standard));
        let draft = Draft::contact_note(first, &key, &[(&b, 294)], &none, "x", password);
        let rate = FeeRate::per_vb(2).unwrap();
        let built = draft
            .unwrap()
            .build(&[], Cards::Next(0), own.clone(), rate, 0);
        ParsedTx::parse(&built.unwrap().transaction().serialize_legacy()).unwrap()
    };
    let before = note_from(first());
    let mut coin = *first().coin();
    coin.outpoint = before.outpoint(1).unwrap();
    coin.sats = before.outputs()[1].value;
    let tx = note_from(FirstInput::for_test(coin, true));

    let written = WrittenCards::new(NET);
    let sent = |has_it: bool, is_own: &dyn Fn(&[u8]) -> bool| {
        let facts = Facts {
            transaction: &|id| (has_it && *id == before.txid()).then_some(&before),
            is_own,
            cards_written: &written,
            checked: &[],
            not_allowed: &[],
        };
        let runs = ARGON2_RUNS.get();
        let note = SentNote::of(&tx, &facts)?;
        let text = note.map(|note| {
            let copy = open_sent_note(&note, &key, Some("secret")).ok().unwrap();
            copy.text().to_owned()
        });
        Ok((text, ARGON2_RUNS.get() - runs))
    };
    assert_eq!(sent(true, &|s| s == own), Ok((Some("x".to_owned()), 1)));
    assert_eq!(sent(true, &|s| s != own), Ok((None, 0)));
    let missing = BuildError::MissingTransaction(before.txid());
    assert_eq!(sent(false, &|_| true), Err(missing));
}

/// The rows of `sizes` for private notes to contacts.
#[test]
fn vectors_of_the_sizes_of_notes_to_contacts() {
    let all = vectors();
    let key = sent_key(A);
    let (plain, promised) = (a_card(0, "", false), a_card(0, "", true));
    let long_name = a_card(0, "0123456789", true);
    let proof = proof_key(A, 0);
    let named = |card, introduce, proof| {
        let named = naming(card, introduce, proof);
        named.ok().unwrap()
    };
    let without = named(&plain, Introduce::No, None);
    let with = named(&promised, Introduce::No, Some(&proof));
    let whole = named(&long_name, Introduce::WholeCard([7; 32]), Some(&proof));
    let mut seen = 0;
    for row in rows(&all, "sizes") {
        let what = text_of(row, "what");
        let people = number_of(row, "sent_to_recipients_sats") as u64 / MIN_CHANGE;
        let locked = what == "The same with a password" && people == 1;
        let to_contacts = what.starts_with("Private note to") || what.starts_with("First private");
        if !(locked || to_contacts) {
            continue;
        }
        let from = match what {
            _ if what.starts_with("First") => &whole,
            _ if what.ends_with("without the sender proof") => &without,
            _ => &with,
        };
        let to: Vec<Card> = (0..people as u8).map(|g| card(B, g)).collect();
        let to: Vec<(&Card, u64)> = to.iter().map(|card| (card, MIN_CHANGE)).collect();
        let password = locked.then_some(("secret", PwCost::Standard));
        let text = "x".repeat(100);
        let draft = Draft::contact_note(first(), &key, &to, from, &text, password).unwrap();
        let change = [&[0, 20][..], &[9; 20]].concat();
        let rate = FeeRate::per_vb(2).unwrap();
        let built = draft.build(&[], Cards::Next(0), change, rate, 0).unwrap();
        assert_eq!(built.vsize(), number_of(row, "vbytes") as u64, "{what}");
        assert_eq!(built.fee(), number_of(row, "fee_sats_at_2") as u64);
        let raw = built.transaction().serialize_legacy();
        let note = SealedNote::of(&ParsedTx::parse(&raw).unwrap()).unwrap();
        // The last recipient opens it, with the card of that mailbox.
        let last = people as u8 - 1;
        let mailbox = card(B, last).mailbox_script();
        let is_mine = |script: &[u8]| script == mailbox;
        let password = locked.then_some("secret");
        let got = open_with_numbers(&note, card_keys(B), [last], &is_mine, password);
        let got = got.ok().unwrap();
        assert_eq!(got.content().text(), text);
        let known = [&promised, &long_name].map(|card| KnownCard::in_use(&placed(card)));
        let proven = got
            .sender(card_keys(B), &known, Standing::Waiting)
            .unwrap()
            .tag()
            == Tag::Right;
        assert_eq!(
            proven,
            !what.ends_with("without the sender proof"),
            "{what}"
        );
        let outputs = built.transaction().outputs;
        let data = outputs
            .iter()
            .filter(|o| o.script_pubkey[0] == 0x6a)
            .count();
        assert_eq!(data, number_of(row, "outputs"), "{what}");
        seen += 1;
    }
    assert_eq!(seen, 9);
}

/// The place of every part of the keys, against HKDF of the crate.
#[test]
fn the_keys_are_hkdf_as_the_format_writes_it() {
    let hkdf = |tag: &str, ikm: &[u8], info: &[&[u8]]| {
        let salt = format!("graffito/r1/{tag}");
        let mut out = [0; 32];
        hkdf::Hkdf::<Sha256>::new(Some(salt.as_bytes()), ikm)
            .expand(&info.concat(), &mut out)
            .unwrap();
        out
    };
    let (secret, pw, ctx, hash) = ([1; 32], [2; 32], [3; 32], [4; 32]);
    let key = SentNoteKey {
        network: NET,
        secret,
    };
    assert_eq!(
        *key.note_key(&ctx, &hash),
        hkdf("note-key", &secret, &[&ctx, &hash])
    );
    let with = hkdf("body", &[secret, pw].concat(), &[b"commit", &ctx]);
    assert_eq!(*commitment(&secret, Some(&pw), &ctx), with);
    assert_eq!(
        *commitment(&secret, None, &ctx),
        hkdf("body", &secret, &[b"commit", &ctx])
    );
    let kind = Kind::ContactNote { password: true };
    assert_eq!(kind.byte(), 0x82);
    assert_eq!(numbers_to_try(0).next(), Some(0));
}
