//! A contact's card and how it is replaced, the promise, and handing a card over:
//! the vectors that decide them, and edge cases made by hand.
//!
//! The vectors go through the forward walk (9.3) with their signatures. The chains made
//! by hand are not signed, so their walks are [`Walk::for_test`].

use std::sync::OnceLock;

use serde_json::Value;

use super::card::{Card, CardError};
use super::card_record::{own_card_records, CardRecord, Recorded, WrittenCards};
use super::card_tests::{a_card, cards_of, check, noise};
use super::chain_tests::{raw_tx, script_at, Mine, Pool};
use super::coins::Facts;
use super::contact::*;
use super::hand_over::*;
use super::hint::Hint;
use super::output::record_note;
use super::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use super::record::{Kind, Trailer};
use super::signed::Signed;
use super::tests::{bytes_of, rows, text_of, vectors};
use super::walk::{Checked, Walk, WalkEnd};
use super::walk_tests::Source;
use super::BuildError;
use crate::Network;

// --- helpers ---

fn raws(row: &Value, field: &str) -> Vec<Vec<u8>> {
    let raws = rows(row, field).iter();
    raws.map(|t| hex::decode(t.as_str().unwrap()).unwrap())
        .collect()
}

fn txs(row: &Value, field: &str) -> Vec<ParsedTx> {
    let raws = raws(row, field);
    raws.iter()
        .map(|raw| ParsedTx::parse(raw).unwrap())
        .collect()
}

fn id(row: &Value, field: &str) -> [u8; 32] {
    bytes_of(row, field).try_into().unwrap()
}

/// Transactions, the last `waiting` of them in no block.
struct Chain {
    raws: Vec<Vec<u8>>,
    waiting: usize,
}

impl Chain {
    fn walk(&self, held: &PlacedCard, target: &Txid) -> Checked {
        let blocks = &self.raws[..self.raws.len() - self.waiting];
        Source::of(&self.raws, blocks).walk(held, target)
    }

    fn txs(&self) -> Vec<ParsedTx> {
        let read = |raw: &Vec<u8>| ParsedTx::parse(raw).unwrap();
        self.raws.iter().map(read).collect()
    }
}

fn word(answer: Result<Replacement, BuildError>) -> &'static str {
    match answer.unwrap() {
        Replacement::Replace => "replaced",
        Replacement::Stranger => "stranger",
        Replacement::WaitingForConfirmation => "waiting-for-confirmation",
        Replacement::NotChecked => "not-checked",
    }
}

/// Card 0 "Ana" of `keys[0]` as the contact of the vectors holds it.
fn the_contact(all: &Value) -> PlacedCard {
    let contact = &all["card_replacement"]["contact"];
    assert_eq!(contact["card"], "card.card");
    PlacedCard {
        card: check(&bytes_of(&all["card"], "card")).unwrap(),
        origin: bytes_of(contact, "origin").try_into().unwrap(),
        carrier: id(contact, "carrier"),
    }
}

/// Makes a record from the coin of input 0.
type Record<'a> = &'a dyn Fn(&Outpoint) -> Vec<u8>;

/// The change address of step `i`, each made once: to derive one is slow in debug.
fn change_of(i: usize) -> Vec<u8> {
    static SCRIPTS: [OnceLock<Vec<u8>>; 8] = [const { OnceLock::new() }; 8];
    let made = SCRIPTS[i].get_or_init(|| script_at(1, u32::try_from(i).unwrap()));
    made.clone()
}

/// A chain of the own notebook: a step for each record, on a made-up coin.
fn chain_of(records: &[Record<'_>]) -> Vec<ParsedTx> {
    let mut coin = [9; 36];
    let mut made = Vec::new();
    for (i, record) in records.iter().enumerate() {
        let mut outputs = vec![(90_000, change_of(i))];
        let data = record_note(&record(&coin)).unwrap();
        outputs.extend(data.into_iter().map(|script| (0, script)));
        let tx = ParsedTx::parse(&raw_tx(&[(coin, 0)], &outputs)).unwrap();
        coin = tx.outpoint(0).unwrap();
        made.push(tx);
    }
    made
}

fn whole(card: Card) -> impl Fn(&Outpoint) -> Vec<u8> {
    move |_| [&Kind::Card.header()[..], card.as_bytes()].concat()
}

fn hashed(card: Card) -> impl Fn(&Outpoint) -> Vec<u8> {
    move |origin| Trailer::CardHash(card.hash(origin)).to_bytes().to_vec()
}

fn card(number: u8, name: &str, promise: bool) -> Card {
    a_card(number, name, promise).card().clone()
}

/// `card`, as the transaction carries it or its hash.
fn placed(card: Card, tx: &ParsedTx) -> PlacedCard {
    let placed = PlacedCard {
        card,
        origin: tx.inputs()[0].spends,
        carrier: tx.txid(),
    };
    placed.check_carrier(tx).unwrap();
    placed
}

// --- replacing ---

#[test]
fn vectors_of_card_replacement() {
    let all = vectors();
    let group = &all["card_replacement"];
    let held = the_contact(&all);
    let mut seen = Vec::new();
    for row in rows(group, "rows") {
        let what = text_of(row, "what");
        let more = raws(row, "transactions");
        let waiting = if row["confirmed"] == true {
            0
        } else {
            more.len()
        };
        let mut chain = raws(group, "chain_before");
        chain.extend(more);
        let chain = Chain {
            raws: chain,
            waiting,
        };
        let new = PlacedCard {
            card: check(&bytes_of(row, "card")).unwrap(),
            origin: bytes_of(row, "origin").try_into().unwrap(),
            carrier: id(row, "carrier"),
        };
        let got = word(replacement(
            &held,
            &new,
            &chain.walk(&held, &new.carrier).walk(),
        ));
        assert_eq!(got, text_of(row, "result"), "{what}");
        assert_eq!(row["contact_has_the_new_card"], got == "replaced", "{what}");
        // No answer of this module has a name in it.
        assert_eq!(row["contact_name"], group["contact"]["name"], "{what}");
        seen.push(got);
    }
    let count = |want| seen.iter().filter(|s| **s == want).count();
    assert_eq!(
        (
            count("replaced"),
            count("stranger"),
            count("waiting-for-confirmation")
        ),
        (10, 6, 1)
    );
}

#[test]
fn vectors_of_the_promise() {
    let all = vectors();
    let mut seen = Vec::new();
    for row in rows(&all, "promise") {
        let what = text_of(row, "what");
        let chain = Chain {
            raws: raws(row, "transactions"),
            waiting: 0,
        };
        let steps = chain.txs();
        let held = check(&bytes_of(row, "card_before")).unwrap();
        let held = placed(held, &steps[1]);
        let checked = chain.walk(&held, &steps.last().unwrap().txid());
        assert_eq!(text_of(row, "walk"), "proven");
        assert!(checked.end().is_proven(), "{what}");
        let taken = taken_over(&held, &checked.walk()).unwrap();
        let after = taken.last().unwrap_or(&held);
        assert_eq!(after.card.as_bytes(), bytes_of(row, "card_after"), "{what}");
        assert_eq!(row["promise"], after.card.has_promise(), "{what}");
        // The place goes with the card, so the next walk starts there.
        let carrier = steps.iter().find(|tx| tx.txid() == after.carrier);
        after.check_carrier(carrier.unwrap()).unwrap();
        seen.push((after.card.number(), after.card.has_promise()));
    }
    assert_eq!(seen.len(), 10);
    assert!(seen.contains(&(0, false)) && seen.contains(&(1, true)));
}

/// Every field of every row, for the contact and for the owner. The last field of `owner` is held in `chain_tests.rs`.
#[test]
fn vectors_of_card_records_that_count() {
    let (all, mine) = (vectors(), Mine::new());
    let group = &all["card_records_that_count"];
    assert_eq!(group["notebook"], "keys[0]");
    let held = the_contact(&all);
    let shared = Pool::of_the_chain(&all);
    let before = txs(&all["card_replacement"], "chain_before");
    let network = Network::Regtest;
    let mut counted = 0;
    for row in rows(group, "rows") {
        let (what, contact, owner) = (text_of(row, "what"), &row["contact"], &row["owner"]);
        let read = |field| ParsedTx::parse(&bytes_of(row, field)).unwrap();
        let (tx, behind) = (read("transaction"), read("transaction_of_card_1_behind"));
        let mut all_raws = raws(&all["card_replacement"], "chain_before");
        all_raws.extend(["transaction", "transaction_of_card_1_behind"].map(|f| bytes_of(row, f)));
        let chain = Chain {
            raws: all_raws,
            waiting: 0,
        };
        let record = CardRecord::of(&tx, network);

        // The contact.
        let checked = chain.walk(&held, &tx.txid());
        assert_eq!(text_of(contact, "walk_from_card_0"), "proven");
        assert!(checked.end().is_proven(), "{what}");
        let walk = checked.walk();
        let taken = taken_over(&held, &walk).unwrap();
        let after = &taken.last().unwrap_or(&held).card;
        let promise = if after.has_promise() {
            " with the promise"
        } else {
            ""
        };
        let after = format!("card {}{promise}", after.number());
        assert_eq!(after, text_of(contact, "card_after"), "{what}");
        let bytes = bytes_of(row, "card");
        match check(&bytes) {
            Ok(card) => {
                let new = PlacedCard {
                    card,
                    origin: tx.inputs()[0].spends,
                    carrier: tx.txid(),
                };
                let got = word(replacement(&held, &new, &walk));
                assert_eq!(got, text_of(contact, "handed_over"), "{what}");
                let starts = chain.walk(&new, &tx.txid()).end().is_proven();
                let want = text_of(contact, "walk_from_this_card") == "proven";
                assert_eq!(starts, want, "{what}");
            }
            Err(why) => {
                assert!(what.ends_with("cut after the first 1,302 bytes"), "{what}");
                assert_eq!(why, CardError::Length);
                assert_eq!(text_of(contact, "handed_over"), "stranger");
                assert_eq!(text_of(contact, "walk_from_this_card"), "not-proven");
            }
        }
        let next = placed(card(1, "Ana", false), &behind);
        let got = word(replacement(
            &held,
            &next,
            &chain.walk(&held, &next.carrier).walk(),
        ));
        assert_eq!(got, text_of(contact, "card_1_right_behind"), "{what}");

        // The owner, who wrote card 0 only.
        let mut written = WrittenCards::new(network);
        written.add(&a_card(0, "Ana", false), &held.origin).unwrap();
        let facts = Facts {
            transaction: &|id| (*id == tx.txid()).then_some(&tx).or_else(|| shared.get(id)),
            is_own: &|script| mine.has(script),
            cards_written: &written,
            checked: &[],
            not_allowed: &[],
        };
        let signed = signed_ones(&chain.txs(), facts.transaction);
        assert_eq!(signed.len(), chain.raws.len() - 1, "all but the top-up");
        let own = own_card_records(in_blocks(&signed), &facts).unwrap();
        let ours = |r: &&CardRecord| *r.carrier() == tx.txid();
        assert_eq!(owner["counted"], own.iter().any(|r| ours(&r)), "{what}");
        let reported = own.iter().filter(ours).any(|r| !written.wrote(r));
        assert_eq!(owner["reported"], reported, "{what}");
        assert!(own.iter().any(|r| written.wrote(r)), "card 0 is ours");

        // 9.4 stops at the first record that counts; t1 before it has none.
        let source = Source::of(&chain.raws, &[]);
        let Hint::Found(found) = source.back(&tx) else {
            panic!("{what}")
        };
        assert_eq!(*found.carrier() == tx.txid(), record.is_some(), "{what}");
        let stops = if *found.carrier() == held.carrier {
            "card 0"
        } else {
            "this one"
        };
        assert_eq!(stops, text_of(row, "backward"), "{what}");
        assert_eq!(CardRecord::of(&before[2], network), None);
        // 6.4, step 5, with the network known.
        let verdict = text_of(row, "verdict");
        assert_eq!(record.is_none(), verdict == "cannot-read", "{what}");
        counted += usize::from(record.is_some());
    }
    assert_eq!((counted, rows(group, "rows").len()), (6, 16));
}

/// Those of `txs` that are signed at input 0. `before` has the ones they spend from.
fn signed_ones<'a>(
    txs: &[ParsedTx],
    before: impl Fn(&Txid) -> Option<&'a ParsedTx>,
) -> Vec<Signed> {
    let check = |tx: &ParsedTx| {
        let (spent, _) = split_outpoint(&tx.inputs()[0].spends);
        Signed::at(tx.clone(), 0, before(&spent)?).ok()
    };
    txs.iter().filter_map(check).collect()
}

/// Each transaction in the block after the one before it.
fn in_blocks(txs: &[Signed]) -> impl DoubleEndedIterator<Item = (&Signed, Standing)> {
    txs.iter().enumerate().map(|(at, tx)| {
        let height = at as u32;
        (tx, Standing::InBlock { height, index: 0 })
    })
}

#[test]
fn vectors_of_own_card_records() {
    let (all, mine) = (vectors(), Mine::new());
    let group = &all["own_card_records"];
    let shared = Pool::of_the_chain(&all);
    let given = txs(group, "transactions");
    let named = [(1, "t0"), (3, "card 1"), (5, "card 2 in a second chain")];
    let name = |r: &CardRecord| {
        let at = given.iter().position(|tx| tx.txid() == *r.carrier());
        let found = named.iter().find(|(i, _)| Some(*i) == at);
        found.expect("not an own record").1
    };
    // What this app wrote: the list of the vectors.
    let mut written = WrittenCards::new(Network::Regtest);
    for (at, number) in [(1, 0), (5, 2)] {
        let origin = given[at].inputs()[0].spends;
        written.add(&a_card(number, "Ana", false), &origin).unwrap();
    }
    let facts = Facts {
        transaction: &|id| shared.get(id),
        is_own: &|script| mine.has(script),
        cards_written: &written,
        checked: &[],
        not_allowed: &[],
    };
    // The order comes from the blocks, not from the list.
    let signed = signed_ones(&given, facts.transaction);
    assert_eq!(signed.len(), given.len() - 2, "all but the two top-ups");
    let own = own_card_records(in_blocks(&signed).rev(), &facts).unwrap();
    assert_eq!(own, own_card_records(in_blocks(&signed), &facts).unwrap());
    let texts = |field| -> Vec<&str> {
        let list = rows(group, field).iter();
        list.map(|t| t.as_str().unwrap()).collect()
    };
    assert_eq!(own.iter().map(name).collect::<Vec<_>>(), texts("counted"));
    let foreign = own.iter().filter(|r| !written.wrote(r));
    assert_eq!(
        foreign.map(name).collect::<Vec<_>>(),
        texts("not_written_by_this_app")
    );
    // The last one is B's, with a copy of the hash. It counts for a reader of B's
    // chain, and who made it cannot be told without the transaction before it.
    let copied = signed.last().unwrap();
    assert_eq!(copied.tx(), &given[6]);
    assert!(CardRecord::of(copied.tx(), Network::Regtest).is_some());
    let nothing = Facts {
        transaction: &|_| None,
        ..facts
    };
    assert!(matches!(
        own_card_records([(copied, Standing::Waiting)], &nothing),
        Err(BuildError::MissingTransaction(_))
    ));
}

#[test]
fn vectors_of_a_card_replaced_by_hand() {
    let all = vectors();
    let standing = |v: &Value| {
        serde_json::from_value::<Option<(u32, u32)>>(v.clone())
            .unwrap()
            .map_or(Standing::Waiting, |(height, index)| Standing::InBlock {
                height,
                index,
            })
    };
    let mut seen = Vec::new();
    for row in rows(&all, "card_replaced_by_hand") {
        let counts = tag_still_counts(standing(&row["note"]), standing(&row["new_card"]));
        let got = if counts { "right-tag" } else { "card-replaced" };
        assert_eq!(got, text_of(row, "tag"), "{}", row["what"]);
        seen.push(counts);
    }
    assert_eq!((seen.len(), seen.iter().filter(|c| **c).count()), (7, 3));
}

/// A walk of another card, or one that did not go to the new card, is a mistake of
/// the caller and no answer.
#[test]
fn a_walk_of_something_else_is_an_error() {
    let steps = chain_of(&[
        &hashed(card(0, "Ana", false)),
        &whole(card(1, "Ana", false)),
        &whole(card(2, "Ana", false)),
    ]);
    let held = placed(card(0, "Ana", false), &steps[0]);
    let new = placed(card(1, "Ana", false), &steps[1]);
    let answer = |steps: Vec<&ParsedTx>, end| replacement(&held, &new, &Walk::for_test(steps, end));
    let [t0, t1, t2] = [&steps[0], &steps[1], &steps[2]];
    let proven = WalkEnd::proven_for_test();
    assert_eq!(answer(vec![t0, t1], proven), Ok(Replacement::Replace));
    let wrong = Err(BuildError::NotThatTransaction);
    for path in [vec![], vec![t1], vec![t0], vec![t1, t2], vec![t0, t1, t2]] {
        assert_eq!(answer(path, proven), wrong);
    }
    let walk = Walk::for_test(vec![t1, t2], proven);
    assert_eq!(taken_over(&held, &walk), wrong.map(|_: Replacement| vec![]));
    // No proof is never a reason to replace.
    for (end, want) in [
        (
            WalkEnd::WaitingForConfirmation,
            Replacement::WaitingForConfirmation,
        ),
        (WalkEnd::NotChecked, Replacement::NotChecked),
        (WalkEnd::NotProven, Replacement::Stranger),
        (WalkEnd::SourceContradictsItself, Replacement::Stranger),
        (WalkEnd::ChainBroken, Replacement::Stranger),
        (WalkEnd::ChainEnded, Replacement::Stranger),
    ] {
        assert_eq!(answer(vec![t0], end), Ok(want));
        assert_eq!(answer(vec![], end), Ok(want));
    }
}

/// Several cards one after the other, each from the place of the one before, and all
/// of them are given back (7.8, "In force at a note").
#[test]
fn a_reader_follows_several_cards_and_keeps_them_all() {
    let steps = chain_of(&[
        &hashed(card(0, "Ana", false)),
        &whole(card(1, "Bea", false)),
        &hashed(card(1, "Bea", true)),
        &whole(card(2, "Ana", false)),
        &whole(card(2, "Ana", true)),
        &whole(card(1, "Ana", true)),
    ]);
    let held = placed(card(0, "Ana", false), &steps[0]);
    let walk = Walk::for_test(steps.iter().collect(), WalkEnd::NotChecked);
    let taken = taken_over(&held, &walk).unwrap();
    let seen: Vec<_> = taken
        .iter()
        .map(|p| (p.card.number(), p.card.has_promise(), p.carrier))
        .collect();
    let at = |i: usize| steps[i].txid();
    // Card 2 without the promise takes no place while the promise is in force.
    assert_eq!(
        seen,
        [(1, false, at(1)), (1, true, at(2)), (2, true, at(4))]
    );
    // Nothing walked, nothing taken.
    let none = Walk::for_test(vec![], WalkEnd::NotProven);
    assert_eq!(taken_over(&held, &none), Ok(vec![]));
}

/// One rule for both answers: on every chain of three more records, a next card is
/// replaced exactly when it is taken over at the same place. And that is exactly when
/// it was committed to, keeps a promise that was in force, and every hash since the
/// last card taken is of that card.
#[test]
fn replacement_and_taken_over_never_disagree() {
    let first = card(0, "", false);
    // Another mailbox under the same keys: not the card that was committed to. A card
    // of a second notebook would cost another 256 pairs of keys.
    let mut foreign = card(1, "Ana", true).as_bytes().to_vec();
    foreign[2] ^= 1;
    let foreign = check(&foreign).unwrap();
    // The card, and whether it stands there itself or by its hash.
    let kinds = [
        (card(0, "", true), false),
        (card(0, "Ana", true), true),
        (card(0, "Ana", true), false),
        (card(1, "Eve", false), false),
        (card(1, "Ana", false), true),
        (card(1, "Ana", true), true),
        (card(2, "Ana", true), true),
        (foreign.clone(), true),
    ];
    type Make = Box<dyn Fn(&Outpoint) -> Vec<u8>>;
    let make = |(card, itself): &(Card, bool)| -> Make {
        match itself {
            true => Box::new(whole(card.clone())),
            false => Box::new(hashed(card.clone())),
        }
    };
    let made: Vec<_> = kinds.iter().map(make).collect();
    let start = hashed(first.clone());
    let (mut replaced, mut refused) = (0, 0);
    // The last two kinds only come last, and card 0 never does.
    let codes = (0..6).flat_map(|a| (0..6).flat_map(move |b| (4..8).map(move |c| [a, b, c])));
    for picked in codes {
        let card = &kinds[picked[2]].0;
        let mut records: Vec<Record<'_>> = vec![&start];
        records.extend(picked.iter().map(|k| &*made[*k] as Record<'_>));
        let steps = chain_of(&records);
        let held = placed(first.clone(), &steps[0]);
        let new = placed(card.clone(), &steps[3]);
        let walk = Walk::for_test(steps.iter().collect(), WalkEnd::proven_for_test());
        let taken = taken_over(&held, &walk).unwrap();
        let mut before = taken.iter().rev().filter(|c| c.carrier != new.carrier);
        let now = before.next().unwrap_or(&held);

        let answer = replacement(&held, &new, &walk).unwrap() == Replacement::Replace;
        let next = taken.last() == Some(&new) && new.card.number() != now.card.number();
        // This compares two callers of one function, `follow`: a mistake in it shows in
        // both. The independent check is the vectors, which check.py makes.
        assert_eq!(answer, next, "{picked:?}");
        let keeps = new.card.has_promise() || !now.card.has_promise();
        let at = steps.iter().position(|tx| tx.txid() == now.carrier);
        let known = picked[at.unwrap()..2].iter().all(|k| {
            let (card, itself) = &kinds[*k];
            *itself || card.with_promise(true) == now.card.with_promise(true)
        });
        let want = new.card.follows(&now.card) && new.card != foreign && keeps && known;
        assert_eq!(answer, want, "{picked:?}");
        match answer {
            true => replaced += 1,
            false => refused += 1,
        }
    }
    assert!(replaced > 10 && refused > 100, "{replaced} {refused}");
}

/// Once the card under another name is taken over, a hash of the card held before it
/// is not of the card held now, so it blocks. A hash of the renamed card does not.
#[test]
fn a_hash_of_the_card_before_a_new_name_blocks() {
    let first = card(0, "", false);
    let (renamed, next) = (card(0, "Ana", true), card(1, "Ana", true));
    for (again, want) in [
        (first.clone(), Replacement::Stranger),
        (first.with_promise(true), Replacement::Stranger),
        (renamed.clone(), Replacement::Replace),
        (renamed.with_promise(false), Replacement::Replace),
    ] {
        let steps = chain_of(&[
            &hashed(first.clone()),
            &whole(renamed.clone()),
            &hashed(again),
            &whole(next.clone()),
        ]);
        let held = placed(first.clone(), &steps[0]);
        let ana = placed(renamed.clone(), &steps[1]);
        let new = placed(next.clone(), &steps[3]);
        let walk = Walk::for_test(steps.iter().collect(), WalkEnd::proven_for_test());
        assert_eq!(replacement(&held, &new, &walk), Ok(want));
        let taken = taken_over(&held, &walk).unwrap();
        assert_eq!(taken[0], ana);
        assert_eq!(taken.contains(&new), want == Replacement::Replace);
    }
}

// --- handing over ---

#[test]
fn vectors_of_a_card_that_is_handed_over() {
    let all = vectors();
    let row = &all["card_shared"];
    let held = the_contact(&all);
    let network = Network::Regtest;
    assert_eq!(row.as_object().unwrap().len(), 5);

    assert_eq!(held.to_file(), bytes_of(row, "card_file"));
    assert_eq!(held.to_link(), text_of(row, "card_link"));
    let file = PlacedCard::from_file(&bytes_of(row, "card_file"), network);
    assert_eq!(file.as_ref(), Ok(&held));
    let link = PlacedCard::from_link(text_of(row, "card_link"), network);
    assert_eq!(link.as_ref(), Ok(&held));
    let t0 = &txs(&all["card_replacement"], "chain_before")[1];
    assert_eq!(held.check_carrier(t0), Ok(()));

    let pointer = CardPointer {
        network,
        txid: id(row, "pointer_for_txid"),
    };
    assert_eq!(pointer.to_text(), text_of(row, "pointer"));
    assert_eq!(
        CardPointer::read(text_of(row, "pointer"), network),
        Ok(pointer)
    );
    // Behind this one is a hash, so there is no card to take.
    assert_eq!(pointer.card_in(t0), Err(HandOverError::NotRecorded));

    // A file may also name a transaction that carries the card itself.
    let row = &row["file_of_a_card_on_the_chain"];
    let file = PlacedCard::from_file(&bytes_of(row, "card_file"), network).unwrap();
    let tx = ParsedTx::parse(&bytes_of(row, "transaction")).unwrap();
    let whole = CardRecord::of(&tx, network).unwrap();
    assert!(matches!(whole.recorded(), Recorded::Card(_)));
    assert_eq!(row["accepted"], file.check_carrier(&tx).is_ok());
    assert_eq!(row["accepted"], true);
}

#[test]
fn a_pointer_gives_the_card_of_its_transaction_only() {
    let steps = chain_of(&[
        &whole(card(0, "Ana", false)),
        &whole(cards_of(1).card(0, "Bo", false).unwrap().card().clone()),
    ]);
    let network = Network::Regtest;
    let pointer = CardPointer {
        network,
        txid: steps[0].txid(),
    };
    let want = placed(card(0, "Ana", false), &steps[0]);
    assert_eq!(pointer.card_in(&steps[0]), Ok(want));
    assert_eq!(
        pointer.card_in(&steps[1]),
        Err(HandOverError::NotThatTransaction)
    );
}

#[test]
fn a_damaged_pointer_is_refused() {
    let all = vectors();
    let text = text_of(&all["card_shared"], "pointer");
    let code = text.strip_prefix("graffito:card/").unwrap();
    let read = |code: &str| CardPointer::read(&format!("graffito:card/{code}"), Network::Regtest);
    assert!(read(code).is_ok());
    assert!(read(&code.to_uppercase()).is_ok(), "bech32m in capitals");

    // The same bytes with each thing wrong that 7.7 names.
    use bech32::primitives::iter::{ByteIterExt, Fe32IterExt};
    use bech32::{Bech32, Bech32m, Fe32, Hrp};
    let data = [&[3][..], &id(&all["card_shared"], "pointer_for_txid")].concat();
    let hrp = Hrp::parse("gcard").unwrap();
    assert_eq!(bech32::encode::<Bech32m>(hrp, &data).unwrap(), code);
    let old_checksum = bech32::encode::<Bech32>(hrp, &data).unwrap();
    let other_prefix = bech32::encode::<Bech32m>(Hrp::parse("gcarb").unwrap(), &data).unwrap();
    let short = bech32::encode::<Bech32m>(hrp, &data[..32]).unwrap();
    let long = bech32::encode::<Bech32m>(hrp, &[&data[..], &[0]].concat()).unwrap();
    let mut groups: Vec<Fe32> = data.iter().copied().bytes_to_fes().collect();
    let last = groups.last_mut().unwrap();
    assert_eq!(last.to_u8() & 1, 0);
    *last = Fe32::try_from(last.to_u8() | 1).unwrap();
    let filled = groups.into_iter().with_checksum::<Bech32m>(&hrp);
    let filled: String = filled.chars().collect();
    assert_eq!(filled.len(), 65);
    for bad in [old_checksum, other_prefix, short, long, filled] {
        assert_eq!(read(&bad), Err(HandOverError::Unreadable), "{bad}");
    }
    for at in 0..code.len() {
        let mut bad = code.as_bytes().to_vec();
        bad[at] = if bad[at] == b'q' { b'p' } else { b'q' };
        assert!(read(std::str::from_utf8(&bad).unwrap()).is_err(), "{at}");
    }
    let mut mixed = code.to_uppercase();
    mixed.replace_range(..1, "g");
    assert!(read(&mixed).is_err());
    let elsewhere = CardPointer::read(text, Network::Mainnet);
    let refused = HandOverError::Card(CardError::OtherNetwork);
    assert_eq!(elsewhere, Err(refused));
    assert!(CardPointer::read(code, Network::Regtest).is_err());
}

#[test]
fn a_damaged_card_file_is_refused() {
    let all = vectors();
    let held = the_contact(&all);
    let (network, file) = (Network::Regtest, held.to_file());
    let refused = Err(HandOverError::Unreadable);
    let damaged = |why| Err(HandOverError::Card(why));
    let read = |file: &[u8]| PlacedCard::from_file(file, network);
    assert_eq!(read(b""), refused);
    assert_eq!(read(&file[1..]), refused);
    assert_eq!(read(&[b"GFC2", &file[4..]].concat()), refused);
    assert_eq!(read(&vec![b'G'; 100_000]), refused);
    assert_eq!(read(&[&b"GFC1"[..], &[0; 67]].concat()), refused);
    assert_eq!(
        read(&[&b"GFC1"[..], &[0; 68]].concat()),
        damaged(CardError::Length)
    );
    assert_eq!(read(&file[..file.len() - 1]), damaged(CardError::Length));
    assert_eq!(
        read(&[&file[..], &[0]].concat()),
        damaged(CardError::Length)
    );
    let elsewhere = PlacedCard::from_file(&file, Network::Mainnet);
    assert_eq!(elsewhere, damaged(CardError::OtherNetwork));

    let link = held.to_link();
    let read = |link: &str| PlacedCard::from_link(link, network);
    assert_eq!(read(&link[1..]), refused);
    assert_eq!(read(&format!("{link}=")), refused);
    assert_eq!(read(&link.replace("card/f/", "card/")), refused);
    assert_eq!(
        read(&format!("graffito:card/f/{}", "A".repeat(1 << 20))),
        refused
    );

    // The transaction decides: another one, another coin, another card.
    let steps = chain_of(&[
        &hashed(card(0, "Ana", false)),
        &hashed(card(0, "Ana", false)),
    ]);
    let good = placed(card(0, "Ana", false), &steps[0]);
    assert_eq!(
        good.check_carrier(&steps[1]),
        Err(HandOverError::NotThatTransaction)
    );
    let mut other_coin = good.clone();
    other_coin.origin = steps[1].inputs()[0].spends;
    assert_eq!(
        other_coin.check_carrier(&steps[0]),
        Err(HandOverError::NotRecorded)
    );
    let mut other_card = good.clone();
    other_card.card = card(0, "Ana", true);
    assert_eq!(
        other_card.check_carrier(&steps[0]),
        Err(HandOverError::NotRecorded)
    );
}

#[test]
fn hostile_files_and_texts_do_not_panic() {
    let file = the_contact(&vectors()).to_file();
    for len in 0..file.len() {
        assert!(PlacedCard::from_file(&file[..len], Network::Regtest).is_err());
    }
    for seed in 0..200 {
        let bytes = noise(seed, seed as usize * 11);
        let text = String::from_utf8_lossy(&bytes);
        for prefix in ["", "graffito:card/", "graffito:card/f/"] {
            let text = format!("{prefix}{text}");
            assert!(CardPointer::read(&text, Network::Regtest).is_err());
            assert!(PlacedCard::from_link(&text, Network::Regtest).is_err());
        }
        let framed = [&b"GFC1"[..], &bytes].concat();
        assert!(PlacedCard::from_file(&framed, Network::Regtest).is_err());
    }
    // 65 bytes behind the slash that are not 65 characters.
    let text = format!("graffito:card/{}", "\u{e9}".repeat(32) + "a");
    assert!(CardPointer::read(&text, Network::Regtest).is_err());
}
