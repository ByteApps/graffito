//! Tests of `notebook_keys`: the keys of `docs/note-format-vectors.json`, through what each
//! key does, and a published test phrase.

use std::collections::BTreeMap;
use std::time::Instant;

use bitcoin::bip32::ChildNumber;
use bitcoin::secp256k1::Secp256k1;
use notes_core::note_format::card_record::WrittenCards;
use notes_core::note_format::coins::Facts;
use notes_core::note_format::contact_note::{
    open_received_note, open_sent_note, OpenError, SealedNote, SentNote,
};
use notes_core::note_format::parse::ParsedTx;
use notes_core::note_format::self_note::open_self_note;
use notes_core::note_format::xwing::RECEIVE_KEY_LEN;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::*;
use crate::derive::btc_network;
use crate::identity::parse_key_material;

const PHRASE: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../docs/note-format-vectors.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    hex::decode(value.as_str().unwrap()).unwrap()
}

/// `keys[n]`: the key, the network and the number of the notebook.
fn key_of(all: &Value, n: usize) -> (KeyMaterial, Network, u32) {
    let row = &all["keys"][n];
    let network = match row["network"].as_u64().unwrap() {
        0 => Network::Mainnet,
        3 => Network::Regtest,
        other => panic!("network {other}"),
    };
    let master = Xpriv::new_master(btc_network(network), &bytes(&row["bip32_seed"])).unwrap();
    let number = row["notebook"].as_u64().unwrap() as u32;
    (KeyMaterial::Xprv(master), network, number)
}

fn keys_of(all: &Value, n: usize) -> NotebookKeys {
    let (material, network, number) = key_of(all, n);
    NotebookKeys::from_key(&material, network, number).unwrap()
}

/// The public receive key and proof key of a card number.
fn public_keys(keys: &NotebookKeys, card: u8) -> (Vec<u8>, Vec<u8>) {
    let keys = keys.cards().of_card(card).unwrap();
    let (mut receive, mut proof) = ([0; RECEIVE_KEY_LEN], [0; 32]);
    keys.receive.write_public_key(&mut receive);
    keys.proof.write_public_key(&mut proof);
    (receive.to_vec(), proof.to_vec())
}

/// A field with one value for each card number.
fn by_card(row: &Value) -> BTreeMap<u8, Vec<u8>> {
    let map = row.as_object().unwrap().iter();
    let map: BTreeMap<u8, _> = map.map(|(g, v)| (g.parse().unwrap(), bytes(v))).collect();
    assert_eq!(map.keys().copied().collect::<Vec<_>>(), [0, 1, 255]);
    map
}

#[test]
fn card_and_proof_keys_of_the_vectors() {
    let all = vectors();
    assert_eq!(all["keys"].as_array().unwrap().len(), 5);
    for n in 0..5 {
        let (row, keys) = (&all["keys"][n], keys_of(&all, n));
        for (card, want) in by_card(&row["card_public_key_sha256"]) {
            let (receive, _) = public_keys(&keys, card);
            assert_eq!(Sha256::digest(receive).to_vec(), want, "{n} {card}");
        }
        for (card, want) in by_card(&row["mailboxes"]) {
            let script = keys.notebook().mailbox(card).unwrap().spk;
            assert_eq!(script, [&[0, 20][..], &want].concat());
        }
    }
    let proofs = all["proof_keys"].as_array().unwrap();
    assert_eq!(proofs.len(), 3);
    for (n, row) in proofs.iter().enumerate() {
        assert_eq!(row["notebook"], format!("keys[{n}]"));
        let keys = keys_of(&all, n);
        for (card, want) in by_card(&row["proof_keys"]) {
            assert_eq!(public_keys(&keys, card).1, want, "{n} {card}");
        }
    }
}

/// The key of keys[0] opens the self-notes of the vectors, and no other one does.
#[test]
fn the_self_note_key_of_the_vectors() {
    let all = vectors();
    let keys: Vec<_> = (0..5).map(|n| keys_of(&all, n)).collect();
    let notes = all["self_notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2);
    for note in notes {
        assert_eq!(note["self_secret"], all["keys"][0]["self_secret"]);
        let first_input = bytes(&note["first_input"]).try_into().unwrap();
        let record = bytes(&note["record"]);
        let open = |keys: &NotebookKeys| {
            let password = note["password"].as_str();
            open_self_note(keys.self_notes(), &first_input, &record, password)
        };
        assert_eq!(
            open(&keys[0]).unwrap().as_str(),
            note["text"].as_str().unwrap()
        );
        assert!(keys[1..].iter().all(|other| open(other).is_err()));
    }
}

/// A note of keys[0] to keys[1]: its writer opens it with the copy key, its recipient with
/// the card key, and nobody else does.
#[test]
fn a_note_to_a_contact_of_the_vectors() {
    let all = vectors();
    let pairs = &all["pair_notes"];
    assert_eq!(
        (&pairs["sender"], &pairs["recipient"]),
        (&"keys[0]".into(), &"keys[1], card 0".into())
    );
    let keys = [0, 1, 2, 3].map(|n| keys_of(&all, n));
    let row = &pairs["setups"][0];
    let text = row["opened"]["text"].as_str().unwrap();
    let tx = |field: &str| ParsedTx::parse(&bytes(&row[field])).unwrap();
    let (tx, before) = (tx("transaction"), tx("before_it"));

    let written = WrittenCards::new(Network::Regtest);
    let of_the_sender = |script: &[u8]| {
        let own = (0..2).flat_map(|chain| (0..4).map(move |index| (chain, index)));
        let mut own =
            own.map(|(chain, index)| keys[0].notebook().address(chain, index).unwrap().spk);
        own.any(|own| own == script)
    };
    let facts = Facts {
        transaction: &|id| (*id == before.txid()).then_some(&before),
        is_own: &of_the_sender,
        cards_written: &written,
        checked: &[],
        not_allowed: &[],
    };
    let sent = SentNote::of(&tx, &facts)
        .unwrap()
        .expect("a note of keys[0]");
    let sent = |keys: &NotebookKeys| open_sent_note(&sent, keys.sent_notes(), None);
    assert_eq!(sent(&keys[0]).unwrap().text(), text);
    assert!(keys[1..].iter().all(|other| sent(other).is_err()));

    let note = SealedNote::of(&tx).unwrap();
    let received =
        |keys: &NotebookKeys| open_received_note(&note, keys.cards(), 0, &|_| true, None);
    let opened = received(&keys[1]).unwrap();
    assert_eq!(
        (opened.content().text(), opened.opened_with_card()),
        (text, 0)
    );
    assert!(matches!(received(&keys[2]), Err(OpenError::NoKeyFits)));
}

/// The 256 cards are those of the same notebook: each has the mailbox, the receive key and
/// the proof key of its own number. Card 0 is that of the vectors.
#[test]
fn the_cards_fit_the_keys_and_the_mailboxes() {
    let all = vectors();
    let (material, network, number) = key_of(&all, 0);
    let keys = NotebookKeys::from_key(&material, network, number).unwrap();
    let cards = CardsToMake::of(&material, keys.notebook())
        .unwrap()
        .make()
        .unwrap();
    let row = &all["card"];
    let first = bytes(&row["card"]);
    let name = std::str::from_utf8(&first[1_303..]).unwrap();
    let card = cards.card(0, name, false).unwrap();
    assert_eq!(card.card().as_bytes(), first);
    let origin = bytes(&row["origin"]).try_into().unwrap();
    assert_eq!(card.card().hash(&origin)[..], bytes(&row["card_hash"]));
    for number in 0..=255 {
        let own = cards.card(number, "", true).unwrap();
        let (receive, proof) = public_keys(&keys, number);
        assert_eq!(own.card().number(), number);
        assert_eq!(own.card().receive_key()[..], receive);
        assert_eq!(own.card().proof_key()[..], proof);
        assert_eq!(
            own.card().mailbox_script(),
            keys.notebook().mailbox(number).unwrap().spk
        );
    }
}

/// The worker has no master, and its 256 cards are byte for byte those from the master.
#[test]
fn the_cards_of_the_worker_are_those_from_the_master() {
    let phrase = parse_key_material(PHRASE, Network::Regtest).unwrap();
    for (network, number) in [(Network::Regtest, 0), (Network::Mainnet, 3)] {
        let notebook = Notebook::from_key(&phrase, network, number).unwrap();
        let made = CardsToMake::of(&phrase, &notebook).unwrap().make().unwrap();
        let want = OwnCards::from_master(&master(&phrase).unwrap(), network, number).unwrap();
        assert_eq!(made.network(), network);
        for card in 0..=u8::MAX {
            let [made, want] = [&made, &want].map(|own| own.card(card, "", false).unwrap());
            assert!(made == want, "{network:?}, notebook {number}, card {card}");
        }
    }
}

/// The phrase and its master key give the same keys, and another notebook or network others.
#[test]
fn the_phrase_and_its_master_key_give_the_same() {
    let net = Network::Regtest;
    let phrase = parse_key_material(PHRASE, net).unwrap();
    let KeyMaterial::Mnemonic(words) = &phrase else {
        panic!("not a phrase")
    };
    let master = Xpriv::new_master(btc_network(net), &words.to_seed("")).unwrap();
    let from =
        |material: &KeyMaterial, number| NotebookKeys::from_key(material, net, number).unwrap();
    let key = KeyMaterial::Xprv(master);
    assert_eq!(
        public_keys(&from(&phrase, 3), 7),
        public_keys(&from(&key, 3), 7)
    );
    assert_ne!(
        public_keys(&from(&phrase, 3), 7),
        public_keys(&from(&phrase, 4), 7)
    );
    let elsewhere = NotebookKeys::from_key(&phrase, Network::Signet, 3).unwrap();
    assert_ne!(
        public_keys(&from(&phrase, 3), 7),
        public_keys(&elsewhere, 7)
    );
}

#[test]
fn a_key_without_this_notebook_is_refused() {
    let net = Network::Regtest;
    let phrase = parse_key_material(PHRASE, net).unwrap();
    let notebook = Notebook::from_key(&phrase, net, 0).unwrap();
    // The key of an account, and a single key.
    let KeyMaterial::Mnemonic(words) = &phrase else {
        panic!("not a phrase")
    };
    let root = Xpriv::new_master(btc_network(net), &words.to_seed("")).unwrap();
    let path = [84, 1, 0].map(|i| ChildNumber::from_hardened_idx(i).unwrap());
    let account = KeyMaterial::Xprv(root.derive_priv(&Secp256k1::new(), &path).unwrap());
    let hex = parse_key_material(&"11".repeat(32), net).unwrap();
    for other in [account, hex] {
        assert!(NotebookKeys::from_key(&other, net, 0).is_err());
        assert!(CardsToMake::of(&other, &notebook).is_err());
        assert!(master(&other).is_err());
    }
    // Another phrase does not make the cards of this notebook.
    let other =
        parse_key_material("zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong", net).unwrap();
    assert!(CardsToMake::of(&other, &notebook).is_err());
    assert!(CardsToMake::of(&phrase, &notebook).is_ok());
    assert!(NotebookKeys::from_key(&phrase, net, 1 << 31).is_err());
}

/// The key of the book file and the bytes under its MAC, against values from Python's
/// `hashlib` and `hmac`. A failure here means that no saved book can be read any more: never
/// change the values.
#[test]
fn the_mac_of_a_book_is_frozen() {
    let phrase = parse_key_material(PHRASE, Network::Regtest).unwrap();
    let mac = |network, number, version: &str, content: &[u8]| {
        let keys = NotebookKeys::from_key(&phrase, network, number).unwrap();
        hex::encode(keys.book_key().mac("nbk-book", version, content))
    };
    assert_eq!(
        mac(Network::Regtest, 0, "1", b"{}"),
        "a5fde1086c0109b69e186935a648336746b51935f031e209e6fd04e17044cc54"
    );
    assert_eq!(
        mac(Network::Mainnet, 3, "2", b""),
        "cfa9385318a5a70b46d0fc829d5942f38a4598deaa1bfce9f69e87f3a08bd000"
    );
    let keys = NotebookKeys::from_key(&phrase, Network::Regtest, 0).unwrap();
    let fingerprint = crate::identity::index_fp8(&phrase, Network::Regtest).unwrap();
    assert_eq!(keys.book_key().phrase(), fingerprint);
}

/// Every part counts, and a byte cannot move from one part to the next.
#[test]
fn a_mac_is_for_one_file_of_one_notebook() {
    let phrase = parse_key_material(PHRASE, Network::Regtest).unwrap();
    let keys = NotebookKeys::from_key(&phrase, Network::Regtest, 0).unwrap();
    let mac = keys.book_key().mac("nbk-book", "1", b"23");
    assert!(keys.book_key().is_mac(&mac, "nbk-book", "1", b"23"));
    for (kind, version, content) in [
        ("nbk-boo", "k1", &b"23"[..]),
        ("nbk-book", "12", b"3"),
        ("nbk-book", "1", b"24"),
        ("nbk-scan", "1", b"23"),
        ("nbk-book", "2", b"23"),
    ] {
        assert!(!keys.book_key().is_mac(&mac, kind, version, content));
    }
    for (network, number) in [(Network::Regtest, 1), (Network::Signet, 0)] {
        let other = NotebookKeys::from_key(&phrase, network, number).unwrap();
        assert!(!other.book_key().is_mac(&mac, "nbk-book", "1", b"23"));
    }
}

/// No limit: it prints what each part takes. `cargo test -p app-core --lib
/// how_long_the_keys_take -- --nocapture`, with `--release` too.
#[test]
fn how_long_the_keys_take() {
    let phrase = parse_key_material(PHRASE, Network::Regtest).unwrap();
    let start = Instant::now();
    let keys = NotebookKeys::from_key(&phrase, Network::Regtest, 0).unwrap();
    println!("the keys of one notebook: {:?}", start.elapsed());
    let start = Instant::now();
    let work = CardsToMake::of(&phrase, keys.notebook()).unwrap();
    println!("CardsToMake::of: {:?}", start.elapsed());
    let start = Instant::now();
    work.make().unwrap();
    println!("CardsToMake::make: {:?}", start.elapsed());
}
