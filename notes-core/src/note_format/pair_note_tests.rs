//! The note under a pair key (8.10): the group `pair_notes` of
//! `docs/note-format-vectors.json`, and what must not open or not be used.

use serde_json::Value;
use zeroize::ZeroizeOnDrop;

use super::build::{Draft, FeeRate, Unsigned, MIN_CHANGE};
use super::card::{Card, MAILBOX_AT, PROOF_KEY_AT};
use super::card_record::{Present, WrittenCards};
use super::card_tests::{a_card, cards_of};
use super::chain_tests::Mine;
use super::coins::{Cards, Coin, Facts, FirstInput, Place, STEPS_BACK};
use super::contact::{PlacedCard, Standing};
use super::contact_note::{open_sent_note, OpenError, SealedNote, SentNote};
use super::contact_note_tests::*;
use super::inner::{Introduce, SenderCard, TAG_LEN};
use super::own_cards::{OwnCard, ProofKey};
use super::pair_note::*;
use super::parse::{outpoint, split_outpoint, Outpoint, ParsedTx, Txid};
use super::password::ARGON2_RUNS;
use super::read::{pair_note_parts, CannotRead};
use super::sealing::{body_key, context};
use super::self_note::SealError;
use super::sender::{KnownCard, ShownSender, Tag};
use super::shape::{classify, Class};
use super::tests::{bytes_of, number_of, rows, text_of, vectors};
use super::walk::{Walk, WalkEnd};
use super::walk_tests::{word as walk_word, Source};
use super::{BuildError, WriteError, MAX_PAYLOAD_BYTES};
use crate::pq::PwCost;
use crate::Network;

// --- helpers ---

fn group() -> Value {
    vectors()["pair_notes"].clone()
}

fn tx_of(row: &Value, field: &str) -> ParsedTx {
    ParsedTx::parse(&bytes_of(row, field)).unwrap()
}

fn password_of(row: &Value) -> Option<&str> {
    row["password"].as_str()
}

/// Facts over `txs`, for a notebook whose addresses are `is_own`.
fn with_facts<T>(
    txs: &[&ParsedTx],
    is_own: &dyn Fn(&[u8]) -> bool,
    f: impl FnOnce(&Facts<'_>) -> T,
) -> T {
    let written = WrittenCards::new(NET);
    f(&Facts {
        transaction: &|id: &Txid| txs.iter().find(|tx| tx.txid() == *id).copied(),
        is_own,
        cards_written: &written,
        checked: &[],
        not_allowed: &[],
    })
}

/// The setup note of `tx` as `of` reads it, whose addresses are `is_own`.
fn received(
    of: usize,
    tx: &ParsedTx,
    before: &ParsedTx,
    is_own: &dyn Fn(&[u8]) -> bool,
) -> Option<ReceivedSetup> {
    let note = open_as(of, &SealedNote::of(tx).unwrap(), None);
    with_facts(&[before], is_own, |facts| {
        ReceivedSetup::of(tx, note.ok().unwrap(), card_keys(of), facts).unwrap()
    })
}

fn by_b(tx: &ParsedTx, before: &ParsedTx) -> ReceivedSetup {
    received(B, tx, before, &|_| false).unwrap()
}

fn sent(tx: &ParsedTx, before: &ParsedTx) -> SentSetup {
    let open = |facts: &Facts<'_>| SentSetup::open(tx, &sent_key(A), facts);
    with_facts(&[before], &|_| true, open).unwrap().unwrap()
}

/// The setup note with this name.
fn setup_row<'a>(group: &'a Value, what: &str) -> &'a Value {
    let mut all = rows(group, "setups").iter();
    all.find(|row| text_of(row, "what") == what).unwrap()
}

/// A setup with another key, setup outpoint or script than its note has.
fn altered(key: PairKey) -> ReceivedSetup {
    let all = group();
    let row = setup_row(&all, "with the sender proof");
    let mut setup = by_b(&tx_of(row, "transaction"), &tx_of(row, "before_it"));
    setup.key = key;
    setup
}

fn copy_of(key: &PairKey) -> PairKey {
    PairKey {
        secret: key.secret,
        network: key.network,
        setup: key.setup,
        recipient: key.recipient.clone(),
    }
}

fn runs<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = ARGON2_RUNS.get();
    let got = f();
    (got, ARGON2_RUNS.get() - before)
}

fn opened(
    note: &SealedPairNote,
    setups: &[ReceivedSetup],
    password: Option<&str>,
) -> Result<String, OpenError> {
    let got = open_received_pair_note(note, setups, password);
    got.map(|got| got.text().to_owned())
}

fn coin(tx: &ParsedTx, vout: usize) -> FirstInput {
    let coin = Coin {
        outpoint: tx.outpoint(vout).unwrap(),
        sats: tx.outputs()[vout].value,
        place: Place { chain: 1, index: 0 },
        confirmed: false,
    };
    FirstInput::for_test(coin, true)
}

fn change() -> Vec<u8> {
    [&[0, 20][..], &[9; 20]].concat()
}

fn built(draft: &Draft, sats: u64) -> Unsigned {
    let rate = FeeRate::per_vb(sats).unwrap();
    let got = draft.build(&[], Cards::Next(0), change(), rate, 0);
    got.unwrap()
}

fn parsed(unsigned: &Unsigned) -> ParsedTx {
    ParsedTx::parse(&unsigned.transaction().serialize_legacy()).unwrap()
}

fn naming_plain(card: &OwnCard) -> SenderCard<'static> {
    naming(card, Introduce::No, None).ok().unwrap()
}

/// The first transaction of a chain with the hash of `card`, and the sender that names it.
fn chain_of<'a>(
    base: &ParsedTx,
    card: &OwnCard,
    proof: Option<&'a ProofKey>,
) -> (ParsedTx, SenderCard<'a>) {
    let start = coin(base, 0);
    let tx = parsed(&built(&Draft::card_hash(start, card).unwrap(), 2));
    let mut written = WrittenCards::new(NET);
    written.add(card, &start.coin().outpoint).unwrap();
    let written: &WrittenCards = Box::leak(Box::new(written));
    let Present::Card(present) = written.present() else {
        panic!("no card")
    };
    let sender = SenderCard::named(present, Introduce::No, proof);
    (tx, sender.ok().unwrap())
}

/// A setup note from A to `to`, spending `first`, and the transaction.
fn setup_to(first: FirstInput, to: &Card, from: &SenderCard<'_>) -> ParsedTx {
    let draft = Draft::setup_note(first, &sent_key(A), (to, MIN_CHANGE), from, "First");
    parsed(&built(&draft.unwrap(), 2))
}

fn block(height: u32, index: u32) -> Standing {
    Standing::InBlock { height, index }
}

// --- vectors ---

/// The setup notes: `P` by the rule of the writer, the same record from the same random
/// bytes, and `P` back for both sides, for the sender from the phrase and the chain.
#[test]
fn vectors_of_setup_notes() {
    let all = group();
    let proof = proof_key(A, 0);
    let fresh = array(&all, "random");
    for row in rows(&all, "setups") {
        let what = text_of(row, "what");
        let (tx, before) = (tx_of(row, "transaction"), tx_of(row, "before_it"));
        let first: Outpoint = array(row, "first_input");
        assert_eq!(tx.inputs()[0].spends, first);
        let to = card(B, 0);
        let key = sent_key(A).pair_key(&first, &to);
        assert_eq!(*key, array(row, "P"), "{what}");

        let promise = row["promise"].as_bool().unwrap();
        let sender = from(array(row, "sender_card"), &[], promise.then_some(&proof));
        let record = super::contact_note::seal_with(
            &sent_key(A),
            &first,
            &[&to],
            &sender.with_pair_key(&key),
            "First",
            None,
            source(fresh, [0; 16]),
        );
        assert_eq!(record.unwrap(), bytes_of(row, "record"), "{what}");

        let theirs = by_b(&tx, &before);
        let ours = sent(&tx, &before);
        assert_eq!(theirs.note().content().text(), "First");
        for pair in [&theirs.key, &ours.key] {
            assert_eq!(pair.secret, *key);
            assert_eq!((pair.setup, pair.network), (first, NET));
            assert_eq!(pair.recipient, to.mailbox_script());
        }
        assert_eq!(ours.sender_card, array(row, "sender_card"));
        assert_eq!(*ours.transaction(), tx.txid());
        assert_eq!(row["opened"]["items"][0][0], 3);
    }
    assert_eq!(rows(&all, "setups").len(), 2);
}

/// Every value on the way, the record, both sides, and every refusal with the number of
/// runs of Argon2.
#[test]
fn vectors_of_notes_under_a_pair_key() {
    let all = group();
    let other = {
        let key = sent_key(A).pair_key(&start_coin(&all, 0), &card(B, 0));
        move |setup| PairKey {
            secret: *key,
            network: NET,
            setup,
            recipient: card(B, 0).mailbox_script(),
        }
    };
    let start = start_coin(&all, 0);
    let mut kinds = Vec::new();
    for row in rows(&all, "notes") {
        let what = text_of(row, "what");
        let password = password_of(row);
        let source_row = setup_row(&all, text_of(row, "setup"));
        let (setup_tx, before) = (
            tx_of(source_row, "transaction"),
            tx_of(source_row, "before_it"),
        );
        let (theirs, ours) = (by_b(&setup_tx, &before), sent(&setup_tx, &before));
        let tx = tx_of(row, "transaction");
        let note = SealedPairNote::of(&tx).unwrap();
        assert_eq!(note.record, bytes_of(row, "record"));
        assert_eq!(note.first_input, array(row, "first_input"));
        kinds.push(note.record[2]);

        // The values.
        let to: [&[u8]; 1] = [&note.recipient];
        let parts = pair_note_parts(&note.record, &to).unwrap();
        let ctx = context(parts.kind, NET, &note.first_input, &to).unwrap();
        assert_eq!(ctx, array(row, "ctx"));
        assert_eq!(*ours.key.note_secret(&ctx), array(row, "S"));
        assert_eq!(*ours.key.check(&ctx), array(row, "check"));
        assert_eq!(parts.sealed[..24], bytes_of(row, "nonce"));
        let password_key = parts.block.map(|b| b.key(password.unwrap()).unwrap());
        let shown = password_key.as_ref().map_or(vec![], |k| k.to_vec());
        assert_eq!(shown, bytes_of(row, "password_key"));
        let body = body_key(&ours.key.note_secret(&ctx), password_key.as_deref(), &ctx);
        assert_eq!(*body, array(row, "body_key"));

        // The same record, made here.
        let salt = bytes_of(row, "password_block");
        let salt = salt.get(..16).map_or([0; 16], |s| s.try_into().unwrap());
        let made = seal_with(
            &UsablePairKey::for_test(coin(&setup_tx, 1), &ours),
            &sent_key(A),
            text_of(row, "text"),
            password.map(|p| (p, cheap())),
            source(array(&all, "random"), salt),
        );
        assert_eq!(made.unwrap(), note.record, "{what}");

        // Both sides open it, and so they do with a higher fee: the same bytes (8.11).
        let higher = tx_of(row, "with_a_higher_fee");
        assert_ne!(higher.txid(), tx.txid());
        let copy = SentPairNote::of(&higher, &facts_of_all(&setup_tx)).unwrap();
        let copy = copy.unwrap();
        assert_eq!(copy.0, note);
        let text = open_sent_pair_note(&copy, &[ours], password).ok().unwrap();
        assert_eq!(text.as_str(), text_of(row, "text"));
        let own_first = copy_of(&theirs.key);
        let list = [altered(other(start)), theirs];
        let got = open_received_pair_note(&note, &list, password)
            .ok()
            .unwrap();
        assert_eq!(got.text(), text_of(row, "text"));
        assert!(core::ptr::eq(got.setup, &list[1]));

        let pw = note.record[2] == 0x85;
        let end = 3 + 19 * usize::from(pw) + 8;
        for (case, want) in row["refused"].as_object().unwrap() {
            let mut bad = note.clone();
            let mut key = copy_of(&own_first);
            let mut typed = password;
            let mut none = false;
            let other_script = card(C, 0).mailbox_script();
            match case.as_str() {
                "no setup note yet" => none = true,
                "only the key of another setup note" => key = other(start),
                "the key with another first input of the setup note" => key.setup = start,
                "another key with the first input of the setup note" => {
                    key = other(own_first.setup)
                }
                "a setup note that pays another script" => key.recipient = other_script,
                "it pays another script" => bad.recipient = other_script,
                "it pays another script, and so does the setup note" => {
                    bad.recipient = other_script.clone();
                    key.recipient = other_script;
                }
                // Not a record that is taken out of a transaction.
                "two recipients" | "no recipient" => {
                    let two: [&[u8]; 2] = [&note.recipient, &other_script];
                    let to = if case == "no recipient" {
                        &two[..0]
                    } else {
                        &two[..]
                    };
                    let got = pair_note_parts(&note.record, to).err();
                    assert_eq!(got, Some(CannotRead::WrongRecipients));
                    assert_eq!(want, "cannot-read");
                    continue;
                }
                "other first input" => bad.first_input[0] ^= 1,
                "another network" => key.network = Network::Signet,
                "the other kind, with the block taken out or put in" if pw => {
                    bad.record[2] = 0x05;
                    bad.record.drain(3..22);
                }
                "the other kind, with the block taken out or put in" => {
                    bad.record[2] = 0x85;
                    let salt = &rows(&all, "notes")[1];
                    bad.record.splice(3..3, bytes_of(salt, "password_block"));
                }
                "bit in the check" => bad.record[end - 1] ^= 1,
                "bit in the nonce" => bad.record[end] ^= 1,
                "bit in the tag" => *bad.record.last_mut().unwrap() ^= 1,
                "cut to one byte less than the shortest" => bad.record.truncate(end + 41),
                "cut to the shortest" => bad.record.truncate(end + 42),
                "wrong password" => typed = Some("wrong"),
                "no password" => typed = None,
                "wrong password and bit in the check" => {
                    typed = Some("wrong");
                    bad.record[end - 1] ^= 1;
                }
                "17 passes" => bad.record[19] = 17,
                "bit in the salt" => bad.record[3] ^= 1,
                other => panic!("a new row: {other}"),
            }
            let setups = [altered(key)];
            let setups = if none { &setups[..0] } else { &setups[..] };
            let (got, ran) = runs(|| opened(&bad, setups, typed));
            assert_eq!(word(&got), want.as_str().unwrap(), "{what}: {case}");
            // Only a key that fits lets Argon2 run (6.4, 8.10).
            let asked = matches!(got, Err(OpenError::WrongPassword));
            assert_eq!(ran, usize::from(asked), "{what}: {case}");
        }
        for bad in rows(row, "sealed_with_another_body") {
            let bad_note = SealedPairNote {
                record: bytes_of(bad, "record"),
                ..note.clone()
            };
            let got = opened(&bad_note, &[altered(copy_of(&own_first))], password);
            assert_eq!(
                word(&got),
                text_of(bad, "result"),
                "{}",
                text_of(bad, "what")
            );
        }
        assert_eq!(rows(row, "sealed_with_another_body").len(), 5);
    }
    assert_eq!(kinds, [0x05, 0x85]);
}

/// The outpoint `vout` of the transaction all chains of the group start from.
fn start_coin(all: &Value, vout: usize) -> Outpoint {
    tx_of(all, "start").outpoint(vout).unwrap()
}

/// Facts that take every coin of `before` for an own one.
fn facts_of_all(before: &ParsedTx) -> Facts<'_> {
    let written: &WrittenCards = Box::leak(Box::new(WrittenCards::new(NET)));
    let before: &'static ParsedTx = Box::leak(Box::new(before.clone()));
    Facts {
        transaction: Box::leak(Box::new(move |id: &Txid| {
            (*id == before.txid()).then_some(before)
        })),
        is_own: &|_| true,
        cards_written: written,
        checked: &[],
        not_allowed: &[],
    }
}

#[test]
fn vectors_of_what_makes_another_key() {
    let all = group();
    let mut seen = Vec::new();
    for row in rows(&all, "keys") {
        let what = text_of(row, "what");
        let to = match what {
            "replaced by one to the next card of B" => card(B, 1),
            "replaced by one to another person" => card(C, 0),
            "another proof key in the card" => {
                changed(&card(B, 0), PROOF_KEY_AT, card(C, 0).proof_key())
            }
            _ => card(B, 0),
        };
        assert_eq!(*to.proof_key(), array(row, "proof_key"));
        let of = match text_of(row, "notebook") {
            "keys[0]" => A,
            "keys[2]" => C,
            other => panic!("{other}"),
        };
        let key = sent_key(of).pair_key(&array(row, "first_input"), &to);
        assert_eq!(*key, array(row, "P"), "{what}");
        assert!(!seen.contains(&*key), "{what}");
        seen.push(*key);
    }
    assert_eq!(seen.len(), 6);
    // The network is not among the rows.
    let mut elsewhere = sent_key(A);
    elsewhere.network = Network::Signet;
    let first = array(&rows(&all, "keys")[0], "first_input");
    assert!(!seen.contains(&*elsewhere.pair_key(&first, &card(B, 0))));
}

/// Item `03` in a note of kind 02 (8.5).
#[test]
fn vectors_of_the_item_with_the_key() {
    let all = group();
    let (b, c) = (card(B, 0), card(C, 0));
    for row in rows(&all, "inner_checks") {
        let to = [&b, &c];
        let to = &to[..number_of(row, "recipients")];
        let record = super::contact_note::seal_with(
            &sent_key(A),
            &[1; 36],
            to,
            &nobody(),
            "x",
            None,
            source([2; 32], [0; 16]),
        );
        let scripts: Vec<Vec<u8>> = to.iter().map(|c| c.mailbox_script()).collect();
        let good = at(&record.unwrap(), [1; 36], &scripts);
        let note = with_inner(&good, &sent_key(A), &bytes_of(row, "inner"));
        let got = open_as(B, &note, None);
        let what = text_of(row, "what");
        assert_eq!(word(&got), text_of(row, "result"), "{what}");
        if let Ok(got) = got {
            let p = got.content().pair_key().expect(what);
            assert!(bytes_of(row, "inner").windows(32).any(|w| w == p));
        }
    }
    assert_eq!(rows(&all, "inner_checks").len(), 8);
}

#[test]
fn vectors_of_repeated_random_bytes_and_two_setup_notes() {
    let all = group();
    let row = setup_row(&all, "with the sender proof");
    let (tx, before) = (tx_of(row, "transaction"), tx_of(row, "before_it"));
    let ours = sent(&tx, &before);
    let mut nonces = Vec::new();
    for row in rows(&all, "repeated_random") {
        let pair = UsablePairKey::for_test(coin(&tx, 1), &ours);
        let fill = source(array(&all, "random"), [0; 16]);
        let got = seal_with(&pair, &sent_key(A), text_of(row, "text"), None, fill).unwrap();
        assert_eq!(got, bytes_of(row, "record"));
        assert_eq!(got[11..35], bytes_of(row, "nonce"));
        nonces.push(bytes_of(row, "nonce"));
    }
    assert_ne!(nonces[0], nonces[1]);

    let two = &all["two_setup_notes"];
    let keys = || {
        let one = |k: &Value| {
            altered(PairKey {
                secret: array(k, "P"),
                network: NET,
                setup: array(k, "setup_first_input"),
                recipient: card(B, 0).mailbox_script(),
            })
        };
        rows(two, "keys").iter().map(one).collect::<Vec<_>>()
    };
    let mut turned = keys();
    turned.reverse();
    let texts: Vec<_> = rows(two, "notes")
        .iter()
        .map(|row| {
            let note = SealedPairNote {
                first_input: array(two, "first_input"),
                recipient: card(B, 0).mailbox_script(),
                record: bytes_of(row, "record"),
            };
            let list = keys();
            let got = open_received_pair_note(&note, &list, None).ok().unwrap();
            let with = &list[number_of(row, "opened_with")];
            assert!(core::ptr::eq(got.setup, with));
            // Two first notes, two keys; the same one made again is the same key.
            let again = list.iter().filter(|setup| setup.same_key(with));
            assert_eq!(again.count(), 1);
            assert!(turned.iter().any(|setup| setup.same_key(with)));
            // Another secret at the same place is another key.
            let mut other = copy_of(&with.key);
            other.secret = [9; 32];
            let other = altered(other);
            assert!(!with.same_key(&other));
            assert_eq!(opened(&note, &turned, None).unwrap(), text_of(row, "text"));
            got.text().to_owned()
        })
        .collect();
    assert_eq!(texts, ["old key", "new key"]);
}

/// A key that the reader made itself opens nothing that comes in, although it would fit.
#[test]
fn vectors_of_a_key_made_by_the_reader() {
    let all = group();
    let row = &all["key_made_by_the_reader"];
    let (setup, before) = (tx_of(row, "setup"), tx_of(row, "before_it"));
    let note = SealedPairNote::of(&tx_of(row, "transaction")).unwrap();
    let mine = Mine::new();
    let kept = received(A, &setup, &before, &|s| mine.has(s));
    let kept: Vec<_> = kept.into_iter().collect();
    assert_eq!(kept.len(), number_of(row, "keys_kept"));
    let got = opened(&note, &kept, None);
    assert_eq!(word(&got), text_of(row, "result"));
    // Without that rule.
    let taken = received(A, &setup, &before, &|_| false).unwrap();
    let got = opened(&note, &[taken], None);
    assert_eq!(got.unwrap(), text_of(row, "if_the_key_were_tried"));
    // Not told whose it is: no answer.
    let opened = open_as(A, &SealedNote::of(&setup).unwrap(), None)
        .ok()
        .unwrap();
    let got = with_facts(&[], &|_| false, |facts| {
        ReceivedSetup::of(&setup, opened, card_keys(A), facts).map(|_| ())
    });
    let missing = split_outpoint(&setup.inputs()[0].spends).0;
    assert_eq!(got, Err(BuildError::MissingTransaction(missing)));
}

#[test]
fn vectors_of_the_key_to_use() {
    let all = &group()["key_to_use"];
    let tip = number_of(all, "tip") as u32;
    let mut used = 0;
    for row in rows(all, "rows") {
        // The first row has none, and an empty list is an error for `rows`.
        let setups: Vec<SetupPlace> = row["setups"]
            .as_array()
            .unwrap()
            .iter()
            .map(|setup| {
                let place = setup["place"].as_array();
                SetupPlace {
                    standing: place.map_or(Standing::Waiting, |p| {
                        let [height, index] = [0, 1].map(|i| p[i].as_u64().unwrap() as u32);
                        block(height, index)
                    }),
                    before: setup["before"].as_u64().map(|n| n as usize),
                }
            })
            .collect();
        let want = row["use"].as_u64().map(|i| i as usize);
        assert_eq!(
            latest_usable(&setups, tip),
            want,
            "{}",
            text_of(row, "what")
        );
        used += usize::from(want.is_some());
    }
    assert_eq!((rows(all, "rows").len(), used), (17, 11));
    assert_eq!(RENEW_AFTER, 52_560);
}

/// Who a note under a key is from: the setup note says it, at the place of this note.
#[test]
fn vectors_of_who_a_note_under_a_key_is_from() {
    let all = group();
    let all = &all["who_it_is_from"];
    let tx = |name: &str| tx_of(&all["transactions"], name);
    let on_the_chain_of_c = tx("chain of C, card");
    let card_of_c = PlacedCard {
        card: cards_of(C).card(0, "Cy", false).unwrap().card().clone(),
        origin: on_the_chain_of_c.inputs()[0].spends,
        carrier: on_the_chain_of_c.txid(),
    };
    let mut seen = Vec::new();
    for row in rows(all, "rows") {
        let what = text_of(row, "what");
        let named = &row["named_card"];
        let promised = named["promise"].as_bool().unwrap();
        let named = PlacedCard {
            card: a_card(0, "Ana", promised).card().clone(),
            origin: array(named, "origin"),
            carrier: tx(text_of(named, "transaction")).txid(),
        };
        // What each setup note spends is the transaction before it.
        let before = tx(text_of(&row["named_card"], "transaction"));
        let first = tx(rows(row, "setups")[0].as_str().unwrap());
        let mut list = vec![by_b(&first, &before)];
        if let Some(second) = rows(row, "setups").get(1) {
            list.push(by_b(&tx(second.as_str().unwrap()), &first));
        }
        let note = SealedPairNote::of(&tx(text_of(row, "transaction"))).unwrap();
        let got = open_received_pair_note(&note, &list, None).ok().unwrap();
        let with = &list[number_of(row, "opened_with")];
        assert!(core::ptr::eq(got.setup, with), "{what}");

        let place = |field: &str| row[field].as_u64().map(|n| block(100, n as u32));
        let known = [
            KnownCard {
                taken_instead: place("card_taken_by_hand_at"),
                ..KnownCard::in_use(&named)
            },
            KnownCard::in_use(&card_of_c),
        ];
        let standing = place("place").unwrap_or(Standing::Waiting);
        let sender = got.sender(card_keys(B), &known, standing).unwrap();
        // Without the text and without a password, the same answer; from another key none.
        for setup in &list {
            let again = sender_again(&note, setup, card_keys(B), &known, standing).unwrap();
            assert_eq!(
                again,
                core::ptr::eq(setup, with).then_some(sender),
                "{what}"
            );
        }
        let tag = match sender.tag() {
            Tag::Right => "right-tag",
            Tag::None => "no-tag",
            Tag::CardReplaced => "card-replaced",
            other => panic!("{what}: {other:?}"),
        };
        assert_eq!(tag, text_of(row, "tag"), "{what}");

        let held = match text_of(row, "walk_from") {
            "the named card" => &named,
            "the card of C" => &card_of_c,
            other => panic!("{other}"),
        };
        // The real walk, over a source that knows what is in blocks and this note.
        let raw = |name: &Value| bytes_of(&all["transactions"], name.as_str().unwrap());
        let in_blocks: Vec<Vec<u8>> = rows(row, "in_blocks").iter().map(raw).collect();
        let mut raws = vec![
            bytes_of(&all["transactions"], "start"),
            raw(&row["transaction"]),
        ];
        raws.extend_from_slice(&in_blocks);
        let id = tx(text_of(row, "transaction")).txid();
        let checked = Source::of(&raws, &in_blocks).walk(held, &id);
        let walk = checked.walk();
        let chain = text_of(row, "chain");
        assert_eq!(walk_word(checked.end()), chain, "{what}");
        let last = rows(row, "steps").last().unwrap().as_str().unwrap();
        assert_eq!(walk.last(), Some(&tx(last).txid()), "{what}");

        let shown = match sender.shown(&id, held, &walk).unwrap() {
            ShownSender::FromCard(card) => {
                assert_eq!(card, known[0].hash);
                "from the contact whose card is named"
            }
            ShownSender::FromChain {
                names_another_card: false,
            } => "from the contact of the chain",
            ShownSender::OnChainNotChecked => "on the contact's chain, sender cannot be checked",
            ShownSender::SaysItIsFrom(_) => "says it is from the contact, sender cannot be checked",
            other => panic!("{what}: {other:?}"),
        };
        assert_eq!(shown, text_of(row, "shown"), "{what}");
        // The proof of another transaction is none.
        let elsewhere = sender.shown(&[1; 32], held, &walk).unwrap();
        assert_eq!(
            elsewhere,
            ShownSender::SaysItIsFrom(known[0].hash),
            "{what}"
        );
        // Whoever only has the key never shows as the contact who is named.
        if what.contains("somebody else") {
            assert!(!matches!(
                sender.shown(&id, held, &walk),
                Ok(ShownSender::FromCard(_))
            ));
        }
        seen.push((tag, chain, shown));
    }
    assert_eq!(seen.len(), 20);
    let right = "from the contact whose card is named";
    assert_eq!(seen.iter().filter(|(.., shown)| *shown == right).count(), 4);
}

/// The steps from a coin back to the card, which decide whether a writer uses a key.
#[test]
fn vectors_of_the_steps_since_the_card() {
    let all = group();
    let all = &all["steps_since_the_card"];
    let txs: Vec<ParsedTx> = rows(all, "transactions")
        .iter()
        .map(|raw| ParsedTx::parse(&hex::decode(raw.as_str().unwrap()).unwrap()).unwrap())
        .collect();
    let mut led_there = 0;
    for row in rows(all, "rows") {
        let missing = row["missing"].as_str().map(|_| array(row, "missing"));
        let origin = row["origin"].as_str().map(|_| array(row, "origin"));
        let known: Vec<&ParsedTx> = txs.iter().filter(|t| Some(t.txid()) != missing).collect();
        let got = with_facts(&known, &|_| true, |facts| {
            facts.steps_since(origin.as_ref(), &array(row, "coin"))
        });
        let want = row["steps"].as_array().map(|steps| {
            let one = |id: &Value| hex::decode(id.as_str().unwrap()).unwrap();
            steps.iter().map(one).collect::<Vec<_>>()
        });
        let got = got.map(|ids| ids.iter().map(|id| id.to_vec()).collect::<Vec<_>>());
        assert_eq!(got, want, "{}", text_of(row, "what"));
        led_there += usize::from(got.is_some());
    }
    assert_eq!((rows(all, "rows").len(), led_there), (8, 4));
}

// --- what else must hold ---

#[test]
fn secrets_are_wiped() {
    fn wipes<T: ZeroizeOnDrop>(_: &T) {}
    let all = group();
    let row = setup_row(&all, "with the sender proof");
    let (tx, before) = (tx_of(row, "transaction"), tx_of(row, "before_it"));
    let (theirs, ours) = (by_b(&tx, &before), sent(&tx, &before));
    wipes(&theirs);
    wipes(&theirs.key);
    wipes(&ours);
    let mut key = copy_of(&ours.key);
    zeroize::Zeroize::zeroize(&mut key);
    assert_eq!(key.secret, [0; 32]);
}

/// A note that comes before its setup note, or before the password of that was typed,
/// opens later. Until then no password is asked for.
#[test]
fn a_note_opens_when_its_setup_note_arrives() {
    let all = group();
    let row = setup_row(&all, "with the sender proof");
    let setup = [by_b(&tx_of(row, "transaction"), &tx_of(row, "before_it"))];
    for (row, runs_then) in rows(&all, "notes").iter().zip([0, 1]) {
        let note = SealedPairNote::of(&tx_of(row, "transaction")).unwrap();
        for typed in [None, Some(PASSWORD)] {
            let (got, ran) = runs(|| opened(&note, &[], typed));
            assert_eq!((got, ran), (Err(OpenError::NoKeyFits), 0));
        }
        let (got, ran) = runs(|| opened(&note, &setup, Some(PASSWORD)));
        assert_eq!((got.is_ok(), ran), (true, runs_then));
    }
}

/// A key in a note with a password would lock later notes too. Both sides refuse the
/// item there, and the sender does not even run Argon2 to look for one.
#[test]
fn vectors_of_the_item_in_a_note_with_a_password() {
    let all = group();
    let row = &all["item_03_in_kind_82"];
    let password = password_of(row);
    let to = [card(B, 0).mailbox_script()];
    let note = at(&bytes_of(row, "record"), array(row, "first_input"), &to);
    let got = open_as(B, &note, password);
    assert_eq!(word(&got), text_of(row, "recipient"));
    assert_eq!(got.err(), Some(OpenError::CannotRead(CannotRead::Inner)));
    let got = open_sent_note(&SentNote(note), &sent_key(A), password);
    assert_eq!(word(&got), text_of(row, "sender"));
    assert_eq!(got.err(), Some(OpenError::CannotRead(CannotRead::Inner)));

    // A real note with a password brings no key, and is none to look into.
    let base = funding();
    let locked = Some(("secret", PwCost::Standard));
    let to = [(&card(B, 0), MIN_CHANGE)];
    let draft = Draft::contact_note(coin(&base, 0), &sent_key(A), &to, &nobody(), "x", locked);
    let tx = parsed(&built(&draft.unwrap(), 2));
    let (got, ran) = runs(|| {
        with_facts(&[&base], &|_| true, |facts| {
            SentSetup::open(&tx, &sent_key(A), facts).unwrap().is_none()
        })
    });
    assert_eq!((got, ran), (true, 0));
    let note = open_as(B, &SealedNote::of(&tx).unwrap(), Some("secret"));
    let got = with_facts(&[&base], &|_| false, |facts| {
        ReceivedSetup::of(&tx, note.ok().unwrap(), card_keys(B), facts)
    });
    assert!(got.unwrap().is_none());
}

/// One bit in every byte, and every length.
#[test]
fn no_changed_byte_opens() {
    let all = group();
    let row = setup_row(&all, "with the sender proof");
    let setup = [by_b(&tx_of(row, "transaction"), &tx_of(row, "before_it"))];
    let note = SealedPairNote::of(&tx_of(&rows(&all, "notes")[0], "transaction")).unwrap();
    assert!(opened(&note, &setup, None).is_ok());
    for byte in 0..note.record.len() {
        let mut bad = note.clone();
        bad.record[byte] ^= 1;
        let got = opened(&bad, &setup, None).unwrap_err();
        match byte {
            0..=2 => assert!(matches!(got, OpenError::CannotRead(_)), "{byte}"),
            3..=10 => assert_eq!(got, OpenError::NoKeyFits, "{byte}"),
            _ => assert_eq!(got, OpenError::CannotRead(CannotRead::Body), "{byte}"),
        }
    }
    for len in 0..note.record.len() {
        let mut cut = note.clone();
        cut.record.truncate(len);
        assert!(matches!(
            opened(&cut, &setup, None),
            Err(OpenError::CannotRead(_))
        ));
        cut.record
            .splice(..len.min(3), [0xff, 1, 0x85][..len.min(3)].to_vec());
        assert!(runs(|| opened(&cut, &setup, Some("x"))).0.is_err());
    }
    let mut long = note.clone();
    long.record.resize(MAX_PAYLOAD_BYTES + 1, 0);
    let got = opened(&long, &setup, None);
    assert_eq!(got, Err(OpenError::CannotRead(CannotRead::TooLong)));
}

/// The setup note and the opened note have to be one, and a note without a key is none.
#[test]
fn a_key_belongs_to_the_transaction_of_its_note() {
    let all = group();
    let (one, two) = (
        setup_row(&all, "with the sender proof"),
        setup_row(&all, "without the sender proof"),
    );
    let (tx, before) = (tx_of(one, "transaction"), tx_of(one, "before_it"));
    let theirs = open_as(
        B,
        &SealedNote::of(&tx_of(two, "transaction")).unwrap(),
        None,
    );
    let got = with_facts(&[&before], &|_| false, |facts| {
        ReceivedSetup::of(&tx, theirs.ok().unwrap(), card_keys(B), facts).unwrap()
    });
    assert!(got.is_none());

    let plain = Draft::contact_note(
        coin(&before, 0),
        &sent_key(A),
        &[(&card(B, 0), MIN_CHANGE)],
        &nobody(),
        "x",
        None,
    );
    let plain = parsed(&built(&plain.unwrap(), 2));
    assert!(received(B, &plain, &before, &|_| false).is_none());
    let open = |own: bool, tx: &ParsedTx| {
        with_facts(&[&before], &|_| own, |facts| {
            SentSetup::open(tx, &sent_key(A), facts).unwrap()
        })
    };
    assert!(open(true, &plain).is_none());
    assert!(open(true, &tx).is_some());
    // Somebody else's transaction is no sent note.
    assert!(open(false, &tx).is_none());
    let key = sent_key(B);
    let foreign = with_facts(&[&before], &|_| true, |facts| {
        SentSetup::open(&tx, &key, facts).err()
    });
    let body = OpenError::CannotRead(CannotRead::Body);
    assert_eq!(foreign, Some(SetupError::Open(body)));
}

/// A setup note, then notes under its key: built, read back from the transactions and
/// opened by both sides. The prices of section 10.
#[test]
fn a_later_note_is_cheap_and_opens_again() {
    let own = a_card(0, "Ana", true);
    let proof = proof_key(A, 0);
    let (key, b) = (sent_key(A), card(B, 0));
    let text = "x".repeat(100);
    let base = funding();
    let (card_tx, named) = chain_of(&base, &own, Some(&proof));
    let start = coin(&card_tx, 0);
    let draft = Draft::setup_note(start, &key, (&b, MIN_CHANGE), &named, &text);
    let setup = built(&draft.unwrap(), 2);
    assert_eq!((setup.vsize(), setup.fee()), (1_787, 3_574));
    let setup = parsed(&setup);
    let ours = sent(&setup, &card_tx);
    let list = [by_b(&setup, &card_tx)];

    let next = coin(&setup, 1);
    let placed_setups = [PlacedSetup {
        setup: &ours,
        standing: Standing::Waiting,
    }];
    for (password, vsize) in [(None, 316), (Some(("secret", PwCost::Standard)), 347)] {
        let pair = with_facts(&[&setup, &card_tx], &|_| true, |facts| {
            usable_pair_key(next, &key, &b, &named, &placed_setups, 100, facts).unwrap()
        });
        let draft = Draft::pair_note(&pair, &key, MIN_CHANGE, &text, password).unwrap();
        let later = built(&draft, 2);
        assert_eq!((later.vsize(), later.fee()), (vsize, 2 * vsize));
        let later = parsed(&later);
        assert_eq!(later.outputs()[0].script_pubkey, b.mailbox_script());
        assert!(matches!(classify(&later), Class::Step { change: 1, .. }));
        let note = SealedPairNote::of(&later).unwrap();
        let typed = password.map(|(p, _)| p);
        let got = open_received_pair_note(&note, &list, typed).ok().unwrap();
        assert_eq!(got.text(), text);
        // The contact follows the chain from the card to this note.
        let held = PlacedCard {
            card: own.card().clone(),
            origin: card_tx.inputs()[0].spends,
            carrier: card_tx.txid(),
        };
        let known = [KnownCard::in_use(&held)];
        let sender = got.sender(card_keys(B), &known, Standing::Waiting).unwrap();
        assert_eq!(sender.tag(), Tag::Right);
        // Made by hand: these transactions are not signed, so no real walk proves them.
        let end = WalkEnd::proven_for_test();
        let walk = Walk::for_test(vec![&card_tx, &setup, &later], end);
        let shown = sender.shown(&NOTE, &held, &walk).unwrap();
        assert_eq!(shown, ShownSender::FromCard(known[0].hash));
        // A walk from another card is an error, not an answer.
        let other = placed(&own);
        assert!(sender.shown(&NOTE, &other, &walk).is_err());
        // Nobody else, and no other kind of note.
        assert!(SealedNote::of(&later).is_none() && SealedPairNote::of(&setup).is_none());

        // A higher fee: the same record, from the draft and from the transaction (8.11).
        assert_eq!(
            SealedPairNote::of(&parsed(&built(&draft, 9))).unwrap(),
            note
        );
        let again = Draft::to_replace(&later, next, &[]).unwrap();
        assert_eq!(
            SealedPairNote::of(&parsed(&built(&again, 9))).unwrap(),
            note
        );
        // Asked for again it is a new one.
        let new = Draft::pair_note(&pair, &key, MIN_CHANGE, &text, password).unwrap();
        assert_ne!(SealedPairNote::of(&parsed(&built(&new, 2))).unwrap(), note);
    }
    // The key and the proof cost what the format says: 35 bytes and 19.
    let longer = SealedNote::of(&setup).unwrap().record.len();
    assert_eq!(longer, 1_377 + 35 + 3 + TAG_LEN);
}

/// A transaction with one output of the notebook.
fn funding() -> ParsedTx {
    spending(&[1; 36])
}

fn spending(coin: &Outpoint) -> ParsedTx {
    ParsedTx::parse(&raw_spending(coin)).unwrap()
}

fn raw_spending(coin: &Outpoint) -> Vec<u8> {
    let mut raw = vec![2, 0, 0, 0, 1];
    raw.extend_from_slice(coin);
    raw.extend_from_slice(&[0, 0xfd, 0xff, 0xff, 0xff, 1]);
    raw.extend_from_slice(&1_000_000u64.to_le_bytes());
    raw.push(22);
    raw.extend_from_slice(&change());
    raw.extend_from_slice(&[0; 4]);
    raw
}

/// A chain of setup notes and what a writer takes for the next note.
#[test]
fn a_writer_uses_only_a_key_that_fits_and_cannot_get_lost() {
    let (plain, promised) = (a_card(0, "Ana", false), a_card(0, "Ana", true));
    let (key, b) = (sent_key(A), card(B, 0));
    let base = funding();
    let (card_tx, from) = chain_of(&base, &plain, None);
    let one = setup_to(coin(&card_tx, 0), &b, &from);
    let two = setup_to(coin(&one, 1), &b, &from);
    // Not on the line of the others.
    let elsewhere = {
        let mut other = coin(&base, 0);
        other.coin.outpoint = outpoint(&two.txid(), 2);
        setup_to(other, &b, &from)
    };
    let (s1, s2) = (sent(&one, &card_tx), sent(&two, &one));
    let s3 = sent(&elsewhere, &two);
    let next = coin(&two, 1);
    let tip = 1_000;
    let all = [&base, &card_tx, &one, &two];
    let of_chain = |next: FirstInput,
                    known: &[&ParsedTx],
                    to: &Card,
                    from: &SenderCard<'_>,
                    setups: &[(&SentSetup, Standing)]| {
        let setups: Vec<_> = setups
            .iter()
            .map(|&(setup, standing)| PlacedSetup { setup, standing })
            .collect();
        with_facts(known, &|_| true, |facts| {
            usable_pair_key(next, &key, to, from, &setups, tip, facts).map(|pair| {
                assert_eq!(pair.first().coin().outpoint, next.coin().outpoint);
                assert_eq!(pair.recipient(), b.mailbox_script());
                pair.key.setup
            })
        })
    };
    let with = |to: &Card, from: &SenderCard<'_>, setups: &[(&SentSetup, Standing)]| {
        of_chain(next, &all, to, from, setups)
    };
    let use_of = |setups: &[(&SentSetup, Standing)]| with(&b, &from, setups);
    let waiting = Standing::Waiting;
    assert_eq!(use_of(&[]), None);
    // Both wait and are ancestors: the nearer one, in any order.
    assert_eq!(
        use_of(&[(&s1, waiting), (&s2, waiting)]),
        Some(s2.key.setup)
    );
    assert_eq!(
        use_of(&[(&s2, waiting), (&s1, waiting)]),
        Some(s2.key.setup)
    );
    assert_eq!(use_of(&[(&s1, waiting)]), Some(s1.key.setup));
    // Not an ancestor: only with 6 confirmations.
    assert_eq!(use_of(&[(&s3, waiting)]), None);
    assert_eq!(use_of(&[(&s3, block(996, 1))]), None);
    assert_eq!(use_of(&[(&s3, block(995, 1))]), Some(s3.key.setup));
    assert_eq!(
        use_of(&[(&s1, block(990, 1)), (&s3, block(995, 1))]),
        Some(s3.key.setup)
    );

    // A note that does not go on with the chain of the card: a new chain, whose card is not
    // recorded again yet. However old the setup note is, no contact could prove the note.
    let settled = [(&s1, block(10, 1))];
    let new_chain = spending(&[2; 36]);
    let known = [&base, &card_tx, &one, &two, &new_chain];
    let got = of_chain(coin(&new_chain, 0), &known, &b, &from, &settled);
    assert_eq!(got, None);
    // Nor one where that is not known.
    assert_eq!(of_chain(next, &[&one, &two], &b, &from, &settled), None);
    assert!(of_chain(next, &all, &b, &from, &settled).is_some());

    // Other cards of the contact: another key, another mailbox.
    let good = [(&s1, block(10, 1))];
    assert!(use_of(&good).is_some());
    assert_eq!(with(&card(B, 1), &from, &good), None);
    assert_eq!(with(&card(C, 0), &from, &good), None);
    let other_proof_key = changed(&b, PROOF_KEY_AT, card(C, 0).proof_key());
    assert_eq!(other_proof_key.mailbox_script(), b.mailbox_script());
    assert_eq!(with(&other_proof_key, &from, &good), None);
    let other_mailbox = changed(&b, MAILBOX_AT, &[7; 20]);
    assert_eq!(with(&other_mailbox, &from, &good), None);
    // Another card of the writer: a new number, the promise, or none.
    let proof = proof_key(A, 0);
    let now_promised = naming(&promised, Introduce::No, Some(&proof)).ok().unwrap();
    let next_number = a_card(1, "Ana", false);
    for from in [now_promised, naming_plain(&next_number), nobody()] {
        assert_eq!(with(&b, &from, &good), None);
    }
}

/// The way back to the card is longer than one check of 4.2 or 9.3, and still found.
#[test]
fn the_way_back_to_the_card_has_no_limit() {
    let mut txs = vec![step_after(&[1; 36])];
    for _ in 0..2 * STEPS_BACK {
        let last = txs.last().unwrap().outpoint(0).unwrap();
        txs.push(step_after(&last));
    }
    let all: Vec<&ParsedTx> = txs.iter().collect();
    let last = txs.last().unwrap().outpoint(0).unwrap();
    let back = |origin: Option<&Outpoint>, known: &[&ParsedTx]| {
        with_facts(known, &|_| true, |facts| facts.steps_since(origin, &last))
    };
    let want: Vec<Txid> = txs.iter().rev().map(ParsedTx::txid).collect();
    assert_eq!(back(Some(&[1; 36]), &all).unwrap(), want);
    // Not past the card, and no answer if the card is not met or a step is missing.
    assert_eq!(
        back(Some(&txs[399].inputs()[0].spends), &all).unwrap(),
        want[..2]
    );
    assert_eq!(back(Some(&[2; 36]), &all), None);
    assert_eq!(back(Some(&[1; 36]), &all[1..]), None);
    assert_eq!(back(None, &all[1..]).unwrap(), want[..400]);
}

/// A step that spends `coin`: the change, then a text.
fn step_after(coin: &Outpoint) -> ParsedTx {
    let mut raw = raw_spending(coin);
    raw[46] = 2;
    raw.truncate(raw.len() - 4);
    raw.extend_from_slice(&[0; 8]);
    raw.extend_from_slice(&[3, 0x6a, 1, b'x']);
    raw.extend_from_slice(&[0; 4]);
    ParsedTx::parse(&raw).unwrap()
}

/// What the writer refuses, and that it takes no random bytes for it.
#[test]
fn refused_notes_take_no_random_bytes() {
    let base = funding();
    let one = setup_to(coin(&base, 0), &card(B, 0), &nobody());
    let ours = sent(&one, &base);
    let none =
        |_: &mut [u8]| -> Result<(), SealError> { panic!("random bytes for a refused note") };
    let pair = UsablePairKey::for_test(coin(&one, 1), &ours);
    let text = |e| Err(SealError::Text(e));
    let key = sent_key(A);
    assert_eq!(
        seal_with(&pair, &key, "", None, none),
        text(WriteError::Empty)
    );
    let empty = Some(("", cheap()));
    assert_eq!(
        seal_with(&pair, &key, "x", empty, none),
        Err(SealError::EmptyPassword)
    );
    let mut elsewhere = sent_key(A);
    elsewhere.network = Network::Signet;
    assert_eq!(
        seal_with(&pair, &elsewhere, "x", None, none),
        Err(SealError::OtherNetwork)
    );
    // The longest text, and one more.
    let most = MAX_PAYLOAD_BYTES - 52;
    let longest = "x".repeat(most);
    let fill = source([1; 32], [0; 16]);
    let got = seal_with(&pair, &key, &longest, None, fill).unwrap();
    assert_eq!(got.len(), MAX_PAYLOAD_BYTES);
    let more = "x".repeat(most + 1);
    assert_eq!(
        seal_with(&pair, &key, &more, None, none),
        text(WriteError::TooLong)
    );
    let broken = |_: &mut [u8]| Err(SealError::NoRandomBytes);
    assert_eq!(
        seal_with(&pair, &key, "x", None, broken),
        Err(SealError::NoRandomBytes)
    );
}
