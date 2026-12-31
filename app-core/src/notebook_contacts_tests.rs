//! The file of the contacts: what comes back out of it, and what is refused.

use std::path::PathBuf;

use notes_core::note_format::own_cards::OwnCards;

use super::*;
use crate::identity::parse_key_material;
use crate::notebook_keys::{CardsToMake, NotebookKeys};

const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const OTHER: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
const NET: Network = Network::Regtest;
const FP8: &str = "73c5da0a";

fn key(phrase: &str, net: Network) -> ContactsKey {
    ContactsKey::from_key(&parse_key_material(phrase, net).unwrap(), net).unwrap()
}

fn cards(net: Network) -> OwnCards {
    let material = parse_key_material(OTHER, net).unwrap();
    let keys = NotebookKeys::from_key(&material, net, 0).unwrap();
    CardsToMake::of(&material, keys.notebook()).unwrap().make().unwrap()
}

fn placed(own: &OwnCards, number: u8) -> PlacedCard {
    let card = own.card(number, "Ana", true).unwrap().card().clone();
    PlacedCard { card, origin: [number + 1; 36], carrier: [number + 2; 32] }
}

fn hash(card: &PlacedCard) -> CardHash {
    card.card.hash(&card.origin)
}

/// Ana, compared, with a second card that came by itself, and Bo, whose next card was refused.
fn two(own: &OwnCards) -> Contacts {
    let (first, second, bos) = (placed(own, 0), placed(own, 1), placed(own, 2));
    let trust = |text: &str| serde_json::from_str::<Trust>(text).unwrap();
    let compared = trust(&format!(r#"{{"compared":"{}","stopped":false}}"#, hex::encode(hash(&first))));
    let cards = vec![HeldCard { card: first, by_hand: true }, HeldCard { card: second, by_hand: false }];
    let bo = Contact { number: 4, cards: vec![HeldCard { card: bos, by_hand: true }], trust: trust(r#"{"compared":null,"stopped":true,"over":"ended","not_recorded":true}"#) };
    Contacts {
        all: vec![Contact { number: 2, cards, trust: compared }, bo],
        names: [(2, "Ana".into()), (4, "Bo".into())].into(),
        next: 9,
        mine: [[7; 32]].into(),
    }
}

fn files(dir: &std::path::Path, net: Network, fp8: &str) -> Files {
    Files::new(dir, net, fp8, |_| Ok(())).unwrap()
}

fn path(dir: &std::path::Path) -> PathBuf {
    dir.join("nbk-local").join(format!("nbk-cards-regtest-{FP8}.json"))
}

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("graffito-contacts-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn written(name: &str) -> (PathBuf, Files, ContactsKey, Contacts) {
    let (dir, key) = (dir(name), key(PHRASE, NET));
    let files = files(&dir, NET, FP8);
    let Ok(Read::NoneYet(mut slot)) = files.read_contacts(&key) else { panic!() };
    let contacts = two(&cards(NET));
    files.write_contacts(&key, &mut slot, &contacts).unwrap();
    (dir, files, key, contacts)
}

#[test]
fn everything_comes_back() {
    let (dir, files, key, contacts) = written("back");
    let Ok(Read::Good(read, _)) = files.read_contacts(&key) else { panic!() };
    assert!(read.is_same(&contacts));
    let [ana, bo] = read.all() else { panic!() };
    assert!(ana.is_compared() && !ana.is_stopped() && !bo.is_compared() && bo.is_stopped());
    assert!(!ana.is_not_recorded() && bo.is_not_recorded());
    assert_eq!((ana.chain_is_over(), bo.chain_is_over()), (None, Some(crate::notebook_cards::Over::Ended)));
    assert_eq!(ana.cards.iter().map(|held| held.by_hand).collect::<Vec<_>>(), [true, false]);
    assert_eq!((read.name(2), read.name(4), read.next_number()), (Some("Ana"), Some("Bo"), 9));
    assert!(read.mine().iter().eq([&[7; 32]]));
    crate::notebook_store::erase_all(&dir).unwrap();
    assert!(!path(&dir).exists(), "an erase takes them too");
}

/// Whoever can write the file could say that somebody was compared, or change whom a note is for.
#[test]
fn a_changed_file_gives_no_contact() {
    let (dir, files, key, _) = written("changed");
    let good = std::fs::read_to_string(path(&dir)).unwrap();
    let body = good.split_once('\n').unwrap().1.to_owned();
    let changes = [
        good.replace(r#""name":"Bo""#, r#""name":"Al""#),
        good.replace(r#""by_hand":true"#, r#""by_hand":false"#),
        good.replacen("graffito-contacts 1 ", "graffito-contacts 2 ", 1),
        good.replacen("graffito-contacts 1 ", "graffito-book 1 ", 1),
        good.replace(r#""stopped":true"#, r#""stopped":false"#),
        good.replace(r#""over":"ended""#, r#""over":null"#),
        good.replace(r#""not_recorded":true"#, r#""not_recorded":false"#),
        body,
    ];
    for changed in changes {
        assert_ne!(changed, good);
        std::fs::write(path(&dir), &changed).unwrap();
        assert!(matches!(files.read_contacts(&key), Ok(Read::SetAside(_))));
        assert!(!path(&dir).exists());
    }
    std::fs::write(path(&dir), &good).unwrap();
    assert!(matches!(files.read_contacts(&key), Ok(Read::Good(..))), "and the good one is read");
}

/// The frame of a book with the same key is not that of the contacts, and the other way round.
#[test]
fn a_book_is_no_list_of_contacts() {
    let (dir, files, key, contacts) = written("kind");
    let body = contacts.to_json(NET, FP8).unwrap();
    let as_book = super::super::frame(&key.0, 1, &body);
    let with_our_mark = String::from_utf8(as_book).unwrap().replacen("graffito-book ", MARK, 1);
    std::fs::write(path(&dir), with_our_mark).unwrap();
    assert!(matches!(files.read_contacts(&key), Ok(Read::SetAside(_))));
}

#[test]
fn a_newer_file_is_not_touched() {
    let (dir, files, key, _) = written("newer");
    let newer = frame_of(MARK, KIND, &key.0, CONTACTS_VERSION + 1, "[]");
    std::fs::write(path(&dir), &newer).unwrap();
    assert!(matches!(files.read_contacts(&key), Ok(Read::Newer)));
    assert_eq!(std::fs::read(path(&dir)).unwrap(), newer);
}

#[test]
fn a_file_of_another_phrase_or_network_is_refused() {
    let (dir, files_here, _, contacts) = written("other");
    assert!(matches!(files_here.read_contacts(&key(OTHER, NET)), Err(StoreError::Refused(_))));
    let there = files(&dir, Network::Testnet4, FP8);
    let their_key = key(PHRASE, Network::Testnet4);
    std::fs::copy(path(&dir), dir.join("nbk-local").join(format!("nbk-cards-testnet4-{FP8}.json"))).unwrap();
    let Ok(Read::SetAside(mut slot)) = there.read_contacts(&their_key) else { panic!() };
    // A card of another network would not be read again, so it is not written.
    assert!(matches!(there.write_contacts(&their_key, &mut slot, &contacts), Err(StoreError::Refused(_))));
}

#[test]
fn somebody_elses_write_is_not_written_over() {
    let (_dir, files, key, mut contacts) = written("two");
    let Ok(Read::Good(_, mut first)) = files.read_contacts(&key) else { panic!() };
    let Ok(Read::Good(_, mut second)) = files.read_contacts(&key) else { panic!() };
    contacts.remove(4);
    files.write_contacts(&key, &mut first, &contacts).unwrap();
    assert_eq!(files.write_contacts(&key, &mut second, &two(&cards(NET))), Err(StoreError::Changed));
}

/// A right MAC over what this app does not write: an error of the program, and no contact.
#[test]
fn what_does_not_fit_together_is_not_read() {
    let own = cards(NET);
    let good = two(&own);
    let reads = |contacts: &Contacts| Contacts::from_json(&contacts.to_json(NET, FP8).unwrap(), NET, FP8).is_some();
    assert!(reads(&good));
    let twice = Contacts { all: vec![good.all[0].clone(), good.all[0].clone()], ..good.clone() };
    let mut empty = good.clone();
    empty.all[1].cards.clear();
    let given_again = Contacts { next: 4, ..good.clone() };
    let mut unnamed = good.clone();
    unnamed.names.remove(&4);
    for bad in [twice, empty, given_again, unnamed] {
        assert!(!reads(&bad));
    }
    let dir = dir("fit");
    let (files, key) = (files(&dir, NET, FP8), key(PHRASE, NET));
    let Ok(Read::NoneYet(mut slot)) = files.read_contacts(&key) else { panic!() };
    let given_again = Contacts { next: 4, ..good };
    assert!(matches!(files.write_contacts(&key, &mut slot, &given_again), Err(StoreError::Refused(_))));
    assert!(!path(&dir).exists());
}

#[test]
fn a_name_is_one_short_line_and_hides_nothing() {
    assert_eq!(clean_contact_name("  Ana of the harbour ").as_deref(), Some("Ana of the harbour"));
    assert!(clean_contact_name(&"é".repeat(MAX_CONTACT_NAME)).is_some());
    for bad in ["", "  ", "Ana\nBo", "Ana\u{202e}oB", "A\u{200b}na", "A\u{ad}na", "Ana\u{61c}", "\u{feff}Ana", &"a".repeat(MAX_CONTACT_NAME + 1)] {
        assert_eq!(clean_contact_name(bad), None, "{bad:?}");
    }
}

#[test]
fn only_the_card_that_was_seen_counts_as_compared() {
    let own = cards(NET);
    let mut contacts = two(&own);
    let bos = hash(&contacts.all[1].cards[0].card);
    assert_eq!(contacts.code_was_compared(4, &[3; 32]), Err(Late));
    assert_eq!(contacts.code_was_compared(2, &hash(&placed(&own, 0))), Err(Late), "it is not in use any more");
    assert_eq!(contacts.code_was_compared(5, &bos), Err(Late));
    assert!(contacts.is_same(&two(&own)));
    contacts.code_was_compared(4, &bos).unwrap();
    assert!(contacts.get(4).unwrap().is_compared());
}
