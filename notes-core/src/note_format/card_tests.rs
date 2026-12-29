//! The own cards from the phrase and the checks of a card: the vectors that decide
//! them, and edge cases made by hand.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::build::{Draft, FeeRate};
use super::card::*;
use super::card_record::{
    CardRecord, OwnCardRecords, Present, Recorded, SavedCardsError, WrittenCard, WrittenCards,
};
use super::chain_tests::script_at;
use super::coins::{Cards, Coin, FirstInput, Place};
use super::contact_note::SentNoteKey;
use super::own_cards::*;
use super::parse::{outpoint, Outpoint, ParsedTx};
use super::paths::{note_keys, CARD_KEYS, COPY_KEY, PROOF_KEYS};
use super::tests::{bytes_of, number_of, rows, text_of, vectors};
use super::xwing::{x25519_key_ok, XWingKey, RECEIVE_KEY_LEN};
use crate::bip32::{Xprv, HARDENED};
use crate::Network;

// --- helpers ---

pub(super) fn master(all: &Value, key: usize) -> Xprv {
    Xprv::from_seed(&bytes_of(&rows(all, "keys")[key], "bip32_seed")).unwrap()
}

/// The cards of `keys[n]`, `n` below 3. Made once for all tests.
pub(super) fn cards_of(n: usize) -> &'static OwnCards {
    static CARDS: [OnceLock<OwnCards>; 3] = [const { OnceLock::new() }; 3];
    CARDS[n].get_or_init(|| {
        let all = vectors();
        let row = &rows(&all, "keys")[n];
        let is = (number_of(row, "network"), number_of(row, "notebook"));
        assert_eq!(is, (3, 0));
        OwnCards::from_master(&master(&all, n), Network::Regtest, 0).unwrap()
    })
}

/// A card of `keys[0]`, the notebook of the vectors.
pub(super) fn a_card(number: u8, name: &str, promise: bool) -> OwnCard {
    cards_of(0).card(number, name, promise).unwrap()
}

pub(super) fn check(bytes: &[u8]) -> Result<Card, CardError> {
    UncheckedCard::new(bytes).check(Network::Regtest)
}

fn network(row: &Value) -> Network {
    match number_of(row, "network") {
        0 => Network::Mainnet,
        3 => Network::Regtest,
        other => panic!("network {other}"),
    }
}

/// A field that holds one value for each card number; not empty.
fn by_number(row: &Value, field: &str) -> BTreeMap<u8, Vec<u8>> {
    let map = row[field].as_object().unwrap_or_else(|| panic!("{field}"));
    let read = |(g, v): (&String, &Value)| {
        let value = hex::decode(v.as_str().unwrap()).unwrap();
        (g.parse().unwrap(), value)
    };
    let map: BTreeMap<u8, Vec<u8>> = map.iter().map(read).collect();
    assert_eq!(map.keys().copied().collect::<Vec<_>>(), [0, 1, 255]);
    map
}

fn origin(byte: u8) -> Outpoint {
    outpoint(&[byte; 32], 0)
}

/// Bytes that look random and are the same in every run.
pub(super) fn noise(seed: u64, len: usize) -> Vec<u8> {
    let block = |i: u64| Sha256::digest([seed.to_le_bytes(), i.to_le_bytes()].concat());
    let mut out: Vec<u8> = (0..=len as u64 / 32).flat_map(block).collect();
    out.truncate(len);
    out
}

fn receive_key(key: &XWingKey) -> [u8; RECEIVE_KEY_LEN] {
    let mut out = [0; RECEIVE_KEY_LEN];
    key.write_public_key(&mut out);
    out
}

// --- keys ---

#[test]
fn vectors_of_card_keys() {
    let all = vectors();
    assert_eq!(rows(&all, "keys").len(), 5);
    for (n, row) in rows(&all, "keys").iter().enumerate() {
        let (master, network) = (master(&all, n), network(row));
        let notebook = number_of(row, "notebook").try_into().unwrap();
        let parent = note_keys(&master, network, notebook).unwrap();
        let child = |branch, g: u8| {
            let path = [branch | HARDENED, u32::from(g) | HARDENED];
            parent.derive_path(&path).unwrap().key.to_vec()
        };
        for (g, want) in by_number(row, "card_child_keys") {
            assert_eq!(child(CARD_KEYS, g), want);
        }
        for (g, want) in by_number(row, "card_seeds") {
            let keys = CardKeys::from_master(&master, network, notebook, g).unwrap();
            assert_eq!(keys.receive.seed[..], want);
            let public = Sha256::digest(receive_key(&keys.receive)).to_vec();
            assert_eq!(public, by_number(row, "card_public_key_sha256")[&g]);
        }
        let copy = parent.derive_hardened(COPY_KEY).unwrap().key;
        assert_eq!(copy[..], bytes_of(row, "copy_child_key"));
        let copy = SentNoteKey::from_master(&master, network, notebook).unwrap();
        assert_eq!(copy.secret[..], bytes_of(row, "copy_secret"));
        assert_eq!(copy.network, network);
        // Every notebook, network and coin number: the mailboxes in the cards.
        let made;
        let own = if n < 3 {
            cards_of(n)
        } else {
            made = OwnCards::from_master(&master, network, notebook).unwrap();
            &made
        };
        for (g, want) in by_number(row, "mailboxes") {
            let card = own.card(g, "", false).unwrap();
            let script = [&[0, 20][..], &want].concat();
            assert_eq!(card.card().mailbox_script(), script, "keys[{n}], card {g}");
            assert_eq!(card.card().number(), g);
            let hash = Sha256::digest(card.card().receive_key()).to_vec();
            assert_eq!(hash, by_number(row, "card_public_key_sha256")[&g]);
        }
    }
}

#[test]
fn vectors_of_proof_keys() {
    let all = vectors();
    assert_eq!(rows(&all, "proof_keys").len(), 3);
    for (n, row) in rows(&all, "proof_keys").iter().enumerate() {
        assert_eq!(text_of(row, "notebook"), format!("keys[{n}]"));
        let master = master(&all, n);
        let parent = note_keys(&master, Network::Regtest, 0).unwrap();
        for (g, want) in by_number(row, "child_keys") {
            let path = [PROOF_KEYS | HARDENED, u32::from(g) | HARDENED];
            assert_eq!(parent.derive_path(&path).unwrap().key[..], want);
        }
        for (g, want) in by_number(row, "proof_secrets") {
            let keys = CardKeys::from_master(&master, Network::Regtest, 0, g).unwrap();
            assert_eq!(keys.proof.secret[..], want);
            let public = &by_number(row, "proof_keys")[&g];
            let mut written = [0; 32];
            keys.proof.write_public_key(&mut written);
            assert_eq!(written[..], public[..]);
            let card = cards_of(n).card(g, "", false).unwrap();
            assert_eq!(card.card().proof_key()[..], public[..]);
        }
    }
}

/// c(256) is not in a card but as the `next` of card 255.
#[test]
fn vectors_of_card_commitments() {
    let all = vectors();
    let group = all["card_commitments"].as_object().unwrap();
    assert_eq!(group["notebook"], "keys[0]");
    let mut seen = 0;
    for (name, want) in group.iter().filter(|(name, _)| *name != "notebook") {
        let g: usize = name.strip_prefix("c_").unwrap().parse().unwrap();
        let want = hex::decode(want.as_str().unwrap()).unwrap();
        if let Ok(number) = u8::try_from(g) {
            let card = a_card(number, "", false);
            assert_eq!(commitment(card.card().head())[..], want, "{name}");
        }
        if g > 0 {
            let before = a_card(u8::try_from(g - 1).unwrap(), "", false);
            assert_eq!(before.card().as_bytes()[NEXT_AT..HEAD_LEN], want, "{name}");
        }
        seen += 1;
    }
    assert_eq!(seen, 7);
}

#[test]
fn keys_need_the_master_and_a_notebook_number() {
    let master = master(&vectors(), 0);
    let child = master.derive_hardened(0).unwrap();
    for (key, notebook) in [(&child, 0), (&master, HARDENED)] {
        assert!(OwnCards::from_master(key, Network::Regtest, notebook).is_err());
        assert!(CardKeys::from_master(key, Network::Regtest, notebook, 0).is_err());
    }
}

/// Every card opens the commitment of the one before, and nothing else does.
#[test]
fn all_256_cards_follow_each_other() {
    let cards: Vec<OwnCard> = (0..=255).map(|g| a_card(g, "Ana", g % 2 == 0)).collect();
    for (g, pair) in cards.windows(2).enumerate() {
        let (old, new) = (pair[0].card(), pair[1].card());
        assert!(new.follows(old), "{g}");
        assert!(!old.follows(new) && !old.follows(old), "{g}");
    }
    assert!(!cards[2].card().follows(cards[0].card()));
    // Not over the end.
    assert!(!cards[0].card().follows(cards[255].card()));
}

// --- the card ---

#[test]
fn vectors_of_the_card() {
    let all = vectors();
    let row = &all["card"];
    let (bytes, origin) = (bytes_of(row, "card"), bytes_of(row, "origin"));
    let origin: Outpoint = origin.try_into().unwrap();
    let card = check(&bytes).unwrap();
    // Made from the phrase, byte for byte.
    assert_eq!(a_card(0, "Ana", false).card(), &card);
    assert_eq!(card.as_bytes(), bytes);
    assert_eq!(
        (card.number(), card.name(), card.has_promise()),
        (0, "Ana", false)
    );
    let hash = card.hash(&origin);
    assert_eq!(hash[..], bytes_of(row, "card_hash"));
    let numbers: Vec<u16> = serde_json::from_value(row["short_code_numbers"].clone()).unwrap();
    assert_eq!(short_code(&hash)[..], numbers);
    assert_eq!(
        short_code_words(&hash).join(" "),
        text_of(row, "short_code")
    );

    let promised = card.with_promise(true);
    assert_eq!(promised.as_bytes(), bytes_of(row, "with_the_promise"));
    assert_eq!(check(promised.as_bytes()).unwrap(), promised);
    assert_eq!(a_card(0, "Ana", true).card(), &promised);
    assert!(promised.has_promise() && promised.name() == "Ana");
    assert_eq!(promised.with_promise(false), card);
    let hash = promised.hash(&origin);
    assert_eq!(hash[..], bytes_of(row, "card_hash_with_the_promise"));

    // What the writer puts on the chain, and what a reader takes from there.
    let own = a_card(0, "Ana", false);
    let first = FirstInput::for_test(a_coin(origin), false);
    for (draft, record) in [
        (Draft::card(first, &own), "on_chain_record"),
        (Draft::card_hash(first, &own), "card_hash_record"),
    ] {
        let tx = built(&draft.unwrap());
        let payloads: Vec<u8> = tx.outputs()[1..]
            .iter()
            .flat_map(|o| match super::output::read_output(&o.script_pubkey) {
                super::output::DataOutput::Payload(p) => p.to_vec(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(payloads, bytes_of(row, record));
        let read = CardRecord::of(&tx, Network::Regtest).unwrap();
        assert_eq!(read.hash()[..], bytes_of(row, "card_hash"));
        assert_eq!((read.origin(), read.carrier()), (&origin, &tx.txid()));
        let whole = matches!(read.recorded(), Recorded::Card(c) if *c == card);
        assert_eq!(whole, record == "on_chain_record");
        // A reader on another network sees no card, only its hash.
        let elsewhere = CardRecord::of(&tx, Network::Mainnet).is_some();
        assert_eq!(elsewhere, !whole);
    }
}

fn a_coin(outpoint: Outpoint) -> Coin {
    Coin {
        outpoint,
        sats: 90_000,
        place: Place { chain: 0, index: 1 },
        confirmed: true,
    }
}

fn built(draft: &Draft) -> ParsedTx {
    let rate = FeeRate::per_vb(2).unwrap();
    let tx = draft
        .build(&[], Cards::Next(0), script_at(1, 0), rate, 0)
        .unwrap();
    ParsedTx::parse(&tx.transaction().serialize_legacy()).unwrap()
}

#[test]
fn vectors_of_refused_x25519_keys() {
    let all = vectors();
    let good = a_card(0, "Ana", false).card().as_bytes().to_vec();
    let (mut zero, mut large) = (0, 0);
    for row in rows(&all, "x25519_keys_refused") {
        let key: [u8; 32] = bytes_of(row, "key").try_into().unwrap();
        assert_eq!(row["ok"], false);
        assert!(!x25519_key_ok(&key), "{row}");
        let gives_zero = x25519_dalek::x25519([0; 32], key) == [0; 32];
        assert_eq!(row["gives_all_zero"], gives_zero, "{row}");
        // In both places of a card.
        for (end, want) in [
            (PROOF_KEY_AT, CardError::X25519Key),
            (NEXT_AT, CardError::ProofKey),
        ] {
            let mut card = good.clone();
            card[end - 32..end].copy_from_slice(&key);
            assert_eq!(check(&card), Err(want), "{row}");
        }
        zero += usize::from(gives_zero);
        large += usize::from(!gives_zero);
    }
    assert_eq!((zero, large), (7, 2));
    // The largest number that is one, and the base point.
    let mut below = [0xff; 32];
    (below[0], below[31]) = (0xeb, 0x7f);
    let mut nine = [0; 32];
    nine[0] = 9;
    assert!(x25519_key_ok(&below) && x25519_key_ok(&nine));
}

/// The group holds only names and results, so the bytes are made here, as in
/// `check.py`. A name that is not known fails.
#[test]
fn vectors_of_card_checks() {
    let all = vectors();
    let good = bytes_of(&all["card"], "card");
    let part = |from: usize, bytes: &[u8]| {
        let mut card = good.clone();
        card[from..from + bytes.len()].copy_from_slice(bytes);
        card
    };
    let named = |rest: &[u8]| [&good[..HEAD_LEN], rest].concat();
    let group = all["card_checks"].as_object().unwrap();
    assert_eq!(group.len(), 18);
    for (what, want) in group {
        let mut network = Network::Regtest;
        let mut why = None;
        let mut refused = |error, card| {
            why = Some(error);
            card
        };
        let card = match what.as_str() {
            "card 0" => good.clone(),
            "with the promise" => a_card(0, "Ana", true).card().as_bytes().to_vec(),
            "no name" => named(&[0]),
            "card 255 without" => a_card(255, "Ana", false).card().as_bytes().to_vec(),
            "ML-KEM coefficient 3329" => {
                // 3329 = 0xd01 in the low 12 bits.
                let third = good[RECEIVE_KEY_AT + 1] & 0xf0 | 0x0d;
                refused(CardError::MlKemKey, part(RECEIVE_KEY_AT, &[0x01, third]))
            }
            "low-order X25519 key" => {
                refused(CardError::X25519Key, part(PROOF_KEY_AT - 32, &[0; 32]))
            }
            "low-order proof key" => refused(CardError::ProofKey, part(PROOF_KEY_AT, &[0; 32])),
            "proof key p+9" => {
                let mut key = [0xff; 32];
                (key[0], key[31]) = (0xf6, 0x7f);
                refused(CardError::ProofKey, part(PROOF_KEY_AT, &key))
            }
            "name length byte 40" => refused(
                CardError::Length,
                named(&[&[0x40][..], &[b'a'; 64]].concat()),
            ),
            "name of 33 bytes" => {
                refused(CardError::Length, named(&[&[33][..], &[b'a'; 33]].concat()))
            }
            "name not UTF-8" => refused(CardError::Name, named(&[1, 0xff])),
            "name with a tab" => refused(CardError::Name, named(b"\x01\t")),
            "name with a line break" => refused(CardError::Name, named(b"\x01\n")),
            "cut before the name length" => refused(CardError::Length, named(&[])),
            "one byte too long" => refused(CardError::Length, [&good[..], b"a"].concat()),
            "card 255 with a next commitment" => refused(CardError::NextCard, part(1, &[255])),
            "no next-card commitment" => refused(CardError::NextCard, part(NEXT_AT, &[0; 32])),
            "other network" => {
                network = Network::Mainnet;
                refused(CardError::OtherNetwork, good.clone())
            }
            other => panic!("not known: {other}"),
        };
        let got = UncheckedCard::new(&card).check(network);
        assert_eq!(got.as_ref().err(), why.as_ref(), "{what}");
        match why {
            None => assert_eq!(want, true, "{what}"),
            Some(_) => assert_eq!(want, "cannot-read", "{what}"),
        }
    }
}

#[test]
fn vectors_of_card_commitment_checks() {
    let all = vectors();
    let old = check(&bytes_of(&all["card"], "card")).unwrap();
    let mut opened = 0;
    for row in rows(&all, "card_commitment_checks") {
        let new = check(&bytes_of(row, "card")).unwrap();
        assert_eq!(
            row["opens_the_commitment"],
            new.follows(&old),
            "{}",
            row["what"]
        );
        opened += usize::from(new.follows(&old));
    }
    assert_eq!((opened, rows(&all, "card_commitment_checks").len()), (3, 8));
}

/// The owner's own card goes through the same checks.
#[test]
fn own_cards_take_only_names_that_a_reader_takes() {
    let make = |name: &str| {
        cards_of(0)
            .card(3, name, true)
            .map(|c| c.card().name().to_owned())
    };
    for name in ["", "Ana", "a b", &"x".repeat(32), &"\u{e9}".repeat(16)] {
        assert_eq!(make(name).as_deref(), Ok(name));
    }
    let long = [
        "x".repeat(33),
        "x".repeat(128),
        "x".repeat(256),
        "\u{e9}".repeat(17),
    ];
    for name in ["a\nb", "\t", "\r", "\u{85}", "\0"]
        .into_iter()
        .chain(long.iter().map(String::as_str))
    {
        assert_eq!(make(name), Err(CardError::Name), "{name:?}");
    }
}

/// No bytes make a card that a check should have refused, and none panic.
#[test]
fn hostile_bytes_are_refused_without_a_panic() {
    let good = a_card(7, "Ana", true).card().as_bytes().to_vec();
    for len in 0..good.len() {
        assert_eq!(check(&good[..len]), Err(CardError::Length), "{len}");
    }
    for seed in 0..200 {
        let len = [0, 1, 1_302, 1_303, 1_335, 1_336, 5_000][seed as usize % 7];
        assert!(check(&noise(seed, len)).is_err());
        // A card with some bytes changed is refused, or it is another card.
        let mut card = good.clone();
        let dice = noise(seed, 4);
        let at = usize::from(u16::from_le_bytes([dice[0], dice[1]])) % card.len();
        card[at] ^= dice[2] | 1;
        if let Ok(read) = check(&card) {
            assert_eq!(read.as_bytes(), card);
            assert_ne!(read.as_bytes(), good);
        }
    }
}

/// Own cards are sensitive before they are published, and an error can reach a log.
#[test]
fn debug_shows_no_byte_of_a_card() {
    let own = a_card(9, "Ana", false);
    let card = own.card().clone();
    assert_eq!(format!("{card:?}"), "Card(number 9)");
    assert_eq!(format!("{own:?}"), "OwnCard(Card(number 9))");
    let unchecked = UncheckedCard::new(card.as_bytes());
    let note = super::read::Note::UncheckedCard(unchecked.clone());
    let shown = "UncheckedCard(1306 bytes)";
    assert_eq!(format!("{unchecked:?}"), shown);
    assert_eq!(format!("{note:?}"), format!("UncheckedCard({shown})"));
    let error = cards_of(0).card(9, "secret\nname", false).unwrap_err();
    assert!(!format!("{error:?} {error}").contains("secret"));
}

// --- the list of written cards, and after a restore ---

#[test]
fn only_what_was_added_is_written_by_this_app() {
    let mut written = WrittenCards::new(Network::Regtest);
    let (card, other) = (a_card(1, "Ana", false), a_card(1, "Eve", false));
    let record = |card: &OwnCard, byte| CardRecord {
        recorded: Recorded::Hash(card.card().hash(&origin(byte))),
        origin: origin(byte),
        carrier: [0; 32],
    };
    assert!(!written.wrote(&record(&card, 1)));
    written.add(&card, &origin(1)).unwrap();
    assert!(written.wrote(&record(&card, 1)));
    // The same card on another coin, another name, and the promise are other records.
    assert!(!written.wrote(&record(&card, 2)));
    assert!(!written.wrote(&record(&other, 1)));
    assert!(!written.wrote(&record(&a_card(1, "Ana", true), 1)));
    let mut elsewhere = WrittenCards::new(Network::Signet);
    let refused = elsewhere.add(&card, &origin(1));
    assert_eq!(refused, Err(CardError::OtherNetwork));
}

/// The card that a note names now, with its origin.
fn named(written: &WrittenCards) -> Option<(OwnCard, Outpoint)> {
    match written.present() {
        Present::Card(present) => Some((present.card().clone(), *present.origin())),
        _ => None,
    }
}

fn found_in(after: &AfterRestore) -> Vec<Option<OwnCard>> {
    after.cards().iter().map(|(_, own)| own.clone()).collect()
}

/// A hash that fits no card is never passed over for an older card, or for none (8.5).
#[test]
fn a_newest_card_that_is_not_known_is_never_replaced_by_an_older_one() {
    let hash = |card: &OwnCard, byte| CardRecord {
        recorded: Recorded::Hash(card.card().hash(&origin(byte))),
        origin: origin(byte),
        carrier: [byte; 32],
    };
    let (known, again) = (a_card(0, "", false), a_card(1, "", false));
    // Nobody types this name.
    let secret = a_card(1, "Ana", false);
    let restored = |records: Vec<CardRecord>| {
        let after = cards_of(0).after_restore(&OwnCardRecords(records), None);
        WrittenCards::restored(&after)
    };
    let only = restored(vec![hash(&secret, 1)]);
    let newest = restored(vec![hash(&known, 1), hash(&secret, 2)]);
    for (what, mut written) in [("only", only), ("newest", newest)] {
        assert!(matches!(written.present(), Present::NotKnown), "{what}");
        // Reported to the owner, who is asked.
        assert!(!written.wrote(&hash(&secret, 1)) && !written.wrote(&hash(&secret, 2)));
        written.add(&again, &origin(3)).unwrap();
        assert_eq!(named(&written), Some((again.clone(), origin(3))), "{what}");
    }
    let older = restored(vec![hash(&secret, 1), hash(&known, 2)]);
    assert_eq!(named(&older), Some((known.clone(), origin(2))));
    assert!(older.wrote(&hash(&known, 2)) && !older.wrote(&hash(&secret, 1)));

    // A whole card of another phrase is not the notebook's, so it hides nothing.
    let foreign = CardRecord {
        recorded: Recorded::Card(cards_of(1).card(1, "Eve", false).unwrap().card().clone()),
        origin: origin(3),
        carrier: [3; 32],
    };
    let written = restored(vec![hash(&known, 2), foreign.clone()]);
    assert_eq!(named(&written), Some((known, origin(2))));
    let nothing = [restored(vec![]), restored(vec![foreign])];
    assert!(nothing
        .iter()
        .all(|w| matches!(w.present(), Present::NoCard(_))));
    let before = WrittenCards::before_restore(Network::Regtest);
    assert!(matches!(before.present(), Present::NotKnown));
}

/// Private notes name the card written last, with its own origin, and no older one.
#[test]
fn the_present_card_is_the_last_one_written() {
    let mut written = WrittenCards::new(Network::Regtest);
    match written.present() {
        Present::NoCard(none) => assert_eq!(none.network(), Network::Regtest),
        other => panic!("{other:?}"),
    }
    let (ana, eve) = (a_card(1, "Ana", false), a_card(1, "Eve", false));
    // The third replaces the transaction of the second, the fourth that of the third.
    for (card, byte) in [(&ana, 1), (&ana, 2), (&eve, 2), (&ana, 2)] {
        written.add(card, &origin(byte)).unwrap();
        assert_eq!(named(&written), Some((card.clone(), origin(byte))));
    }
    // One that is refused changes nothing.
    let mut elsewhere = WrittenCards::new(Network::Signet);
    elsewhere.add(&ana, &origin(1)).unwrap_err();
    assert!(matches!(elsewhere.present(), Present::NoCard(_)));
}

fn hash_record(card: &OwnCard, byte: u8) -> CardRecord {
    CardRecord {
        recorded: Recorded::Hash(card.card().hash(&origin(byte))),
        origin: origin(byte),
        carrier: [byte; 32],
    }
}

/// Each card with its origin, and whether it was made here.
fn listed(written: &WrittenCards) -> Vec<(OwnCard, Outpoint, bool)> {
    let of = |own: WrittenCard<'_>| {
        let here = matches!(own, WrittenCard::MadeHere(_));
        (own.card().clone(), *own.origin(), here)
    };
    written.cards().map(of).collect()
}

/// Saved and read again, with everything it answers the same.
fn saved_and_read(written: &WrittenCards) -> WrittenCards {
    let text = written.to_json();
    let read = WrittenCards::from_json(&text, cards_of(0)).unwrap();
    assert_eq!(listed(&read), listed(written));
    assert_eq!(named(&read), named(written));
    let state = |w: &WrittenCards| match w.present() {
        Present::Card(_) => "card",
        Present::NoCard(_) => "no card",
        Present::NotKnown => "not known",
    };
    assert_eq!(state(&read), state(written));
    assert_eq!(read.to_json(), text);
    assert_eq!(written.read_again(&text).unwrap().to_json(), text);
    read
}

#[test]
fn the_list_of_written_cards_is_saved_and_read_again() {
    // None is written, and not known whether there is one: two states.
    let none = saved_and_read(&WrittenCards::new(Network::Regtest));
    assert!(matches!(none.present(), Present::NoCard(_)));
    let not_known = saved_and_read(&WrittenCards::before_restore(Network::Regtest));
    assert!(matches!(not_known.present(), Present::NotKnown));

    // The last one was there before: it is the present one again after the reading.
    let mut written = WrittenCards::new(Network::Regtest);
    let (ana, eve) = (a_card(1, "Ana", false), a_card(1, "Eve \"\u{2615}", true));
    for (card, byte) in [(&ana, 1), (&ana, 2), (&eve, 2), (&ana, 2)] {
        written.add(card, &origin(byte)).unwrap();
        let read = saved_and_read(&written);
        assert_eq!(named(&read), Some((card.clone(), origin(byte))));
    }
    let mut read = saved_and_read(&written);
    for (card, byte) in [(&ana, 1), (&ana, 2), (&eve, 2)] {
        assert!(read.wrote(&hash_record(card, byte)));
    }
    assert!(!read.wrote(&hash_record(&eve, 1)));
    // And it goes on.
    read.add(&a_card(2, "", true), &origin(3)).unwrap();
    assert_eq!(saved_and_read(&read).cards().count(), 4);

    // An older card is known and the newest is not: the older one does not take its place.
    let known = a_card(1, "", false);
    let records = vec![
        hash_record(&known, 1),
        hash_record(&a_card(2, "Zoe", true), 2),
    ];
    let after = cards_of(0).after_restore(&OwnCardRecords(records), None);
    let read = saved_and_read(&WrittenCards::restored(&after));
    assert!(matches!(read.present(), Present::NotKnown));
    assert_eq!(listed(&read), [(known, origin(1), false)]);
}

/// The saved form itself: a change of it needs a new version. No byte of a card is in it.
#[test]
fn the_saved_form_of_version_1() {
    let mut written = WrittenCards::new(Network::Regtest);
    let card = a_card(1, "Ana", true);
    written.add(&card, &origin(1)).unwrap();
    let text = written.to_json();
    let hash = hex::encode(card.card().hash(&origin(1)));
    let spent = format!("{}00000000", "01".repeat(32));
    let want = [
        r#"{"version":1,"network":"regtest","newest":"last-card","cards":[{"number":1,"name":"Ana","#,
        &format!(r#""promise":true,"origin":"{spent}","hash":"{hash}","made":"here"}}]}}"#),
    ];
    assert_eq!(text, want.concat());
    // After the network and the number: mailbox, keys and the commitment.
    for part in card.card().as_bytes()[2..MIN_CARD_LEN - 1].windows(4) {
        assert!(!text.contains(&hex::encode(part)));
    }
}

#[test]
fn a_saved_list_that_is_not_as_written_is_refused() {
    use SavedCardsError::{NewerVersion, OtherNotebook, Unreadable};
    let mut written = WrittenCards::new(Network::Regtest);
    written.add(&a_card(1, "Ana", true), &origin(1)).unwrap();
    written.add(&a_card(2, "Ana", true), &origin(2)).unwrap();
    let good = written.to_json();
    // The check before the text is saved refuses what the reader does.
    let read = |text: &str| {
        let read = WrittenCards::from_json(text, cards_of(0)).map(|w| w.to_json());
        assert_eq!(written.read_again(text).is_ok(), read.is_ok(), "{text}");
        read
    };
    assert_eq!(read(&good), Ok(good.clone()));
    let change = |from: &str, to: &str| {
        let changed = good.replacen(from, to, 1);
        assert_ne!(changed, good, "{from}");
        read(&changed)
    };

    let version = r#""version":1"#;
    assert_eq!(change(version, r#""version":2"#), Err(NewerVersion));
    // Also in a form that this version does not know.
    assert_eq!(
        change(version, r#""version":3,"new":[]"#),
        Err(NewerVersion)
    );
    assert_eq!(read(r#"{"version":2}"#), Err(NewerVersion));

    for (from, to) in [
        (version, r#""version":0"#),
        (version, r#""version":"1""#),
        (version, r#""version":1,"version":1"#),
        (version, r#""version":1,"new":0"#),
        (r#""version":1,"#, ""),
        (r#""number":1"#, r#""number":1,"new":0"#),
        (r#""number":1"#, r#""number":256"#),
        (r#""name":"Ana","#, ""),
        (r#""name":"Ana""#, r#""name":"A\nna""#),
        (r#","made":"here""#, ""),
        (r#""made":"here""#, r#""made":"there""#),
        ("last-card", "none"),
        ("last-card", "other"),
        (r#""origin":"01"#, r#""origin":""#),
        (r#""origin":"01"#, r#""origin":"zz"#),
        (r#""hash":""#, r#""hash":"00"#),
        ("}]}", "}]"),
        ("}]}", "}]}]"),
    ] {
        assert_eq!(change(from, to), Err(Unreadable), "{from} {to}");
    }
    let (first, second) = (r#"{"number":1"#, r#"{"number":2"#);
    let (first, second) = (good.find(first).unwrap(), good.find(second).unwrap());
    let twice = [&good[..second], &good[first..]].concat();
    assert_eq!(read(&twice), Err(Unreadable), "a card twice");
    let empty = format!("{}]}}", &good[..first]);
    assert_eq!(read(&empty), Err(Unreadable), "a last card, and no card");

    // Another name, number, promise, origin or network than it was saved with.
    for (from, to) in [
        ("Ana", "Eve"),
        (r#""number":1"#, r#""number":3"#),
        ("true", "false"),
        (r#""origin":"01"#, r#""origin":"02"#),
        ("regtest", "signet"),
    ] {
        assert_eq!(change(from, to), Err(OtherNotebook), "{from} {to}");
    }
    let other = WrittenCards::from_json(&good, cards_of(1)).map(|w| w.to_json());
    assert_eq!(other, Err(OtherNotebook), "another phrase");
}

/// 7.6 and 7.8: what a restore found is not what the owner chose here, also after it was
/// saved, and also if its transaction is sent again with a higher fee.
#[test]
fn a_restored_card_never_becomes_one_made_here() {
    let (found, new) = (a_card(0, "", false), a_card(0, "", true));
    let records = OwnCardRecords(vec![hash_record(&found, 1)]);
    let mut written = WrittenCards::restored(&cards_of(0).after_restore(&records, None));
    written.add(&new, &origin(2)).unwrap();
    written.add(&found, &origin(1)).unwrap();
    for written in [saved_and_read(&written), written] {
        let of = |card, byte| written.card_of(&hash_record(card, byte));
        assert!(matches!(of(&found, 1), Some(WrittenCard::Restored(_))));
        match of(&new, 2) {
            Some(WrittenCard::MadeHere(made)) => {
                assert!(made.owner_chose_promise());
                assert_eq!((made.card(), made.origin()), (&new, &origin(2)));
            }
            other => panic!("{other:?}"),
        }
        assert!(of(&found, 2).is_none() && of(&new, 1).is_none());
        // Both count as written: a restored card is no card of somebody else.
        assert!(written.wrote(&hash_record(&found, 1)) && written.wrote(&hash_record(&new, 2)));
    }
}

/// The transaction of a new card is gone: the list is built again from the records left. What
/// it said before the card was added comes back, and nothing is taken for made here.
#[test]
fn a_card_whose_transaction_is_gone_leaves_the_list() {
    let (known, new) = (a_card(0, "", false), a_card(1, "", true));
    // Nobody types this name.
    let secret = a_card(1, "Ana", false);
    let left = vec![hash_record(&known, 1), hash_record(&secret, 2)];
    let from = |records: Vec<CardRecord>| {
        WrittenCards::restored(&cards_of(0).after_restore(&OwnCardRecords(records), None))
    };
    let mut written = from(left.clone());
    written.add(&new, &origin(3)).unwrap();
    assert_eq!(named(&written), Some((new.clone(), origin(3))));
    let again = saved_and_read(&from(left));
    assert!(matches!(again.present(), Present::NotKnown));
    assert!(!again.wrote(&hash_record(&new, 3)));
    assert_eq!(listed(&again), [(known, origin(1), false)]);
}

/// All rows: which card is behind each hash, and the setting.
#[test]
fn vectors_of_the_card_hash_after_a_restore() {
    let all = vectors();
    let group = &all["card_hash_after_restore"];
    assert_eq!(group["notebook"], "keys[0]");
    let mut seen = Vec::new();
    for row in rows(group, "rows") {
        // Each may be empty.
        let list = |name: &str| row[name].as_array().unwrap();
        let cards = list("cards_of_kind_03");
        let whole = cards.iter().map(|c| CardRecord {
            recorded: Recorded::Card(check(&bytes_of(c, "card")).unwrap()),
            origin: origin(3),
            carrier: [3; 32],
        });
        let hashes = list("records").iter().map(|r| CardRecord {
            recorded: Recorded::Hash(bytes_of(r, "card_hash").try_into().unwrap()),
            origin: bytes_of(r, "origin").try_into().unwrap(),
            carrier: [6; 32],
        });
        let records = OwnCardRecords(whole.chain(hashes).collect());
        let typed = row["typed_name"].as_str();
        let got_all = cards_of(0).after_restore(&records, typed);
        // With more names, the right one among them is found too.
        let with_more =
            cards_of(0).after_restore_with(&records, ["Nobody"].into_iter().chain(typed));
        assert_eq!(with_more.cards(), got_all.cards());

        let found = list("found");
        let (kind_03, kind_06) = got_all.cards().split_at(records.len() - found.len());
        for ((_, own), want) in kind_03.iter().zip(cards) {
            assert_eq!(want["own"], own.is_some(), "{}", row["what"]);
        }
        for ((record, got), want) in kind_06.iter().zip(found) {
            let Some(own) = got else {
                assert!(want.is_null(), "{}", row["what"]);
                continue;
            };
            assert_eq!(own.card().number() as usize, number_of(want, "card"));
            assert_eq!(own.card().name(), text_of(want, "name"));
            assert_eq!(want["promise"], own.card().has_promise());
            // Now the app can name it, and it goes into the list.
            assert!(WrittenCards::restored(&got_all).wrote(record));
        }
        // A whole card of another phrase is passed over.
        let mut own = got_all.cards().iter().rev();
        let newest = own.find(|(r, own)| own.is_some() || matches!(r.recorded, Recorded::Hash(_)));
        let newest = newest.and_then(|(r, own)| Some((own.clone()?, *r.origin())));
        assert_eq!(named(&WrittenCards::restored(&got_all)), newest);
        let setting = match got_all.promise {
            PromiseSetting::On => "on",
            PromiseSetting::Ask => "ask, on is preset",
        };
        assert_eq!(setting, text_of(row, "setting"), "{}", row["what"]);
        seen.push(setting);
    }
    let count = |want| seen.iter().filter(|s| **s == want).count();
    assert_eq!((count("on"), count("ask, on is preset")), (5, 8));
}

/// 7.8 lets the search go over all 256 numbers, so a record that a server hides does
/// not hide a card. Another origin or phrase fits nothing.
#[test]
fn the_search_after_a_restore_finds_every_number() {
    let record = |own: &OwnCard, named: u8, real: u8| CardRecord {
        recorded: Recorded::Hash(own.card().hash(&origin(real))),
        origin: origin(named),
        carrier: [0; 32],
    };
    for number in [0, 1, 128, 255] {
        let own = a_card(number, "", number == 128);
        let found = cards_of(0).after_restore(&OwnCardRecords(vec![record(&own, 1, 1)]), None);
        assert_eq!(found_in(&found), [Some(own.clone())]);
        let none = cards_of(0).after_restore(&OwnCardRecords(vec![record(&own, 2, 1)]), None);
        assert_eq!(
            (found_in(&none), none.promise),
            (vec![None], PromiseSetting::Ask)
        );
        let none = cards_of(1).after_restore(&OwnCardRecords(vec![record(&own, 1, 1)]), None);
        assert_eq!(found_in(&none), [None]);
    }
    let nothing = cards_of(0).after_restore(&OwnCardRecords(vec![]), None);
    assert_eq!(nothing.promise, PromiseSetting::On, "the default");
    // Anybody with the spending key can record the card without the promise.
    let without = record(&a_card(0, "", false), 1, 1);
    let asked = cards_of(0).after_restore(&OwnCardRecords(vec![without]), None);
    assert_eq!(asked.promise, PromiseSetting::Ask);
}

/// A kind 03 record of somebody with the spending key: not one of ours, its name is
/// not tried, and it changes nothing about the setting, with the promise or without.
#[test]
fn a_foreign_card_among_the_own_records_is_not_ours() {
    let foreign = |promise| CardRecord {
        recorded: Recorded::Card(cards_of(1).card(1, "Eve", promise).unwrap().card().clone()),
        origin: origin(1),
        carrier: [1; 32],
    };
    let ours = CardRecord {
        recorded: Recorded::Hash(a_card(0, "Eve", false).card().hash(&origin(2))),
        origin: origin(2),
        carrier: [2; 32],
    };
    for promise in [false, true] {
        let both = OwnCardRecords(vec![foreign(promise), ours.clone()]);
        let got = cards_of(0).after_restore(&both, None);
        assert_eq!(
            (found_in(&got), got.promise),
            (vec![None, None], PromiseSetting::Ask)
        );
        let alone = OwnCardRecords(vec![foreign(promise)]);
        let got = cards_of(0).after_restore(&alone, None);
        assert_eq!(
            (found_in(&got), got.promise),
            (vec![None], PromiseSetting::On)
        );
    }
}

/// The cards that the vectors restored notes were sealed to come in this order.
#[test]
fn a_received_note_is_tried_with_all_256_numbers() {
    let all = vectors();
    let count = number_of(&all["received_after_restore"], "own_card_records");
    let order: Vec<u8> = numbers_to_try(count).collect();
    assert_eq!(order[..6], [3, 2, 1, 0, 4, 5]);
    for note in rows(&all["received_after_restore"], "notes") {
        let number = u8::try_from(number_of(note, "sealed_to_card")).unwrap();
        assert!(order.contains(&number));
    }
    for count in [0, 1, 254, 255, 256, 100_000] {
        let mut order: Vec<u8> = numbers_to_try(count).collect();
        assert_eq!(usize::from(order[0]), count.min(255));
        order.sort_unstable();
        assert_eq!(order, (0..=255).collect::<Vec<u8>>(), "{count}");
    }
}

/// A part of one of our cards in a card that is otherwise a stranger's: each part alone counts,
/// under every number, and what is no mailbox and no key does not.
#[test]
fn a_part_of_an_own_card_is_known_in_a_strangers_one() {
    let own = cards_of(0);
    let theirs = cards_of(1).card(7, "", true).unwrap();
    assert!(!own.shares_a_key(theirs.card()));
    for number in [0, 7, 255] {
        let ours = a_card(number, "", false);
        assert!(own.shares_a_key(ours.card()));
        for (part, counts) in [(2..22, true), (22..1_238, true), (1_238..1_270, true), (1_270..1_302, false)] {
            // The last card names no next one, so that part of it makes no card.
            if number == 255 && !counts {
                continue;
            }
            let mut mixed = theirs.card().as_bytes().to_vec();
            mixed[part.clone()].copy_from_slice(&ours.card().as_bytes()[part.clone()]);
            assert_eq!(own.shares_a_key(&check(&mixed).unwrap()), counts, "{number} {part:?}");
        }
    }
}
