//! Reading whole transactions: the shape (4.4), which coin may be input 0
//! (4.2) and where a chain stands (9.7), with the vectors that decide them.

use std::collections::HashMap;

use serde_json::Value;

use super::build::{Draft, FeeRate};
use super::card::CardError;
use super::card_record::WrittenCards;
use super::card_tests::check;
use super::coins::*;
use super::parse::{outpoint, split_outpoint, Outpoint, ParsedTx, Txid};
use super::shape::{classify, passes_on_to, shape, Class, Shape};
use super::signed::Signed;
use super::tests::{bytes_of, number_of, rows, text_of, vectors, verdict};
use super::{BuildError, MAX_PAYLOAD_BYTES};
use crate::address::p2wpkh_script_pubkey;
use crate::bip32::{Xprv, HARDENED};
use crate::keys::hash160;
use crate::tx::{write_varint, TxOut};
use crate::Network;

// --- helpers ---

/// The bytes of a transaction with these inputs (outpoint, sequence number) and
/// outputs, in the form with witnesses.
pub(super) fn raw_tx(inputs: &[(Outpoint, u32)], outputs: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let mut raw = vec![2, 0, 0, 0, 0, 1];
    write_varint(&mut raw, inputs.len() as u64);
    for (spends, sequence) in inputs {
        raw.extend_from_slice(spends);
        raw.push(0);
        raw.extend_from_slice(&sequence.to_le_bytes());
    }
    write_varint(&mut raw, outputs.len() as u64);
    for (sats, script) in outputs {
        raw.extend_from_slice(&sats.to_le_bytes());
        write_varint(&mut raw, script.len() as u64);
        raw.extend_from_slice(script);
    }
    raw.extend(inputs.iter().map(|_| 0));
    raw.extend_from_slice(&[0; 4]);
    raw
}

fn tx(inputs: &[(Outpoint, u32)], outputs: &[(u64, Vec<u8>)]) -> ParsedTx {
    ParsedTx::parse(&raw_tx(inputs, outputs)).unwrap()
}

/// The notebook of the vectors, `keys[0]`: the key of `m/84'/1'/0'/chain/index`.
pub(super) fn coin_key(place: Place) -> Xprv {
    let all = vectors();
    let row = &rows(&all, "keys")[0];
    assert_eq!(
        (number_of(row, "network"), number_of(row, "notebook")),
        (3, 0)
    );
    let master = Xprv::from_seed(&bytes_of(row, "bip32_seed")).unwrap();
    let account = [84, 1, 0].map(|n| n | HARDENED);
    let account = master.derive_path(&account).unwrap();
    account.derive_path(&[place.chain, place.index]).unwrap()
}

pub(super) fn script_at(chain: u32, index: u32) -> Vec<u8> {
    let key = coin_key(Place { chain, index });
    p2wpkh_script_pubkey(&hash160(&key.pubkey().unwrap()))
}

/// The addresses that the vectors take for the notebook's own.
pub(super) struct Mine(HashMap<Vec<u8>, Place>);

impl Mine {
    pub(super) fn new() -> Self {
        let places = (0..2).flat_map(|chain| (0..21).map(move |index| Place { chain, index }));
        Mine(places.map(|p| (script_at(p.chain, p.index), p)).collect())
    }

    pub(super) fn has(&self, script: &[u8]) -> bool {
        self.0.contains_key(script)
    }
}

pub(super) struct Pool(HashMap<Txid, ParsedTx>);

impl Pool {
    fn of(raws: impl IntoIterator<Item = Vec<u8>>) -> Self {
        let txs = raws.into_iter().map(|raw| ParsedTx::parse(&raw).unwrap());
        Pool(txs.map(|tx| (tx.txid(), tx)).collect())
    }

    /// Every transaction of the groups that the rows without their own are about.
    pub(super) fn of_the_chain(all: &Value) -> Self {
        let named = [&all["chain"], &all["two_open_chains"]];
        let mut raws: Vec<Vec<u8>> = named
            .iter()
            .flat_map(|g| g["transactions"].as_object().unwrap().values())
            .chain(rows(&all["own_card_records"], "transactions"))
            .map(|t| hex::decode(t.as_str().unwrap()).unwrap())
            .collect();
        raws.push(bytes_of(&all["mailbox_coins"], "transaction"));
        Self::of(raws)
    }

    pub(super) fn get(&self, txid: &Txid) -> Option<&ParsedTx> {
        self.0.get(txid)
    }
}

fn a_coin(row: &Value, field: &str) -> Outpoint {
    bytes_of(row, field).try_into().unwrap()
}

fn list<const N: usize>(row: &Value, field: &str) -> Vec<[u8; N]> {
    let Some(items) = row.get(field) else {
        return Vec::new();
    };
    let items = items.as_array().unwrap().iter();
    items
        .map(|x| {
            hex::decode(x.as_str().unwrap())
                .unwrap()
                .try_into()
                .unwrap()
        })
        .collect()
}

pub(super) fn no_cards() -> WrittenCards {
    WrittenCards::new(Network::Regtest)
}

fn rate() -> FeeRate {
    FeeRate::per_vb(2).unwrap()
}

fn class_verdict(class: &Class) -> &'static str {
    match class {
        Class::Payment => "payment",
        Class::NotANote => "not-a-note",
        Class::Step { note, .. } | Class::End { note } => verdict(note),
    }
}

/// What the class of a transaction has to be beside its verdict, from the outputs
/// alone: an independent look at the change and at the end of the chain.
fn check_class(tx: &ParsedTx, what: &str) {
    let class = classify(tx);
    let data = |o: &TxOut| o.script_pubkey.first() == Some(&0x6a);
    let first_data = tx.outputs().iter().position(data);
    match class {
        Class::Payment => assert_eq!(first_data, None, "{what}"),
        Class::NotANote => assert!(first_data.is_some(), "{what}"),
        Class::Step { change, .. } => {
            assert_eq!(Some(change + 1), first_data, "{what}");
            assert_eq!(passes_on_to(tx), tx.outpoint(change), "{what}");
            let Shape::WithChange { recipients, .. } = shape(tx) else {
                panic!("{what}")
            };
            assert_eq!(recipients, &tx.outputs()[..change], "{what}");
        }
        Class::End { .. } => {
            assert_eq!(passes_on_to(tx), None, "{what}");
            let Shape::End { payouts, .. } = shape(tx) else {
                panic!("{what}")
            };
            assert_eq!(Some(payouts.len()), first_data, "{what}");
        }
    }
    let class = classify(tx);
    let step = matches!(class, Class::Step { .. } | Class::End { .. });
    assert_eq!(class.is_step(), step, "{what}");
}

// --- vectors ---

/// All rows, from the bytes of a whole transaction.
#[test]
fn vectors_of_shapes() {
    let all = vectors();
    let mut seen = Vec::new();
    for row in rows(&all, "shapes") {
        let (what, want) = (text_of(row, "what"), text_of(row, "verdict"));
        let sequence = u32::from_str_radix(text_of(row, "first_input_sequence"), 16).unwrap();
        let mut inputs = vec![([7; 36], sequence)];
        inputs.resize(number_of(row, "inputs"), ([8; 36], 0xffff_fffd));
        let outputs: Vec<(u64, Vec<u8>)> = rows(row, "outputs")
            .iter()
            .map(|o| (number_of(o, "sats") as u64, bytes_of(o, "script")))
            .collect();
        let tx = tx(&inputs, &outputs);
        assert_eq!(tx.inputs()[0].sequence, sequence);
        assert_eq!(class_verdict(&classify(&tx)), want, "{what}");
        check_class(&tx, what);
        seen.push(want);
    }
    assert!(seen.len() >= 47, "only {}", seen.len());
    let cut = &rows(&all, "shapes")[seen.len() - 1];
    assert_eq!(number_of(&cut["outputs"][3], "sats"), 0, "two data outputs");
    assert_eq!(
        (text_of(cut, "what"), seen[seen.len() - 1]),
        (
            "payment that keeps the chain, its record cut in two",
            "payment-that-keeps-the-chain"
        )
    );
    for kind in ["payment", "not-a-note", "end", "cannot-read", "public-note"] {
        assert!(seen.contains(&kind), "no {kind}");
    }
}

#[test]
fn vectors_of_the_oversized_step_as_transactions() {
    let all = vectors();
    let mut sizes = Vec::new();
    for row in rows(&all, "oversized_step") {
        let count = number_of(row, "fill_count");
        let fill = bytes_of(row, "fill").repeat(count);
        let raw = [bytes_of(row, "raw_start"), fill, bytes_of(row, "raw_end")].concat();
        let tx = ParsedTx::parse(&raw).unwrap();
        assert_eq!(tx.txid()[..], bytes_of(row, "txid"));
        assert_eq!(class_verdict(&classify(&tx)), text_of(row, "verdict"));
        check_class(&tx, "oversized");
        // The next one spends the change; the walk goes on over a step only.
        let next = ParsedTx::parse(&bytes_of(row, "next_transaction")).unwrap();
        let goes_on = passes_on_to(&tx) == Some(next.inputs()[0].spends);
        let want = text_of(row, "walk_to_the_next_transaction");
        assert_eq!(goes_on, want == "proven", "{want}");
        assert!(goes_on || want == "chain-broken", "{want}");
        sizes.push(count);
    }
    sizes.sort_unstable();
    assert_eq!(sizes, [MAX_PAYLOAD_BYTES, MAX_PAYLOAD_BYTES + 1]);
}

/// The id is the hash of what was read: every input of a signed chain names it.
#[test]
fn the_ids_of_the_chain_are_the_ones_its_inputs_name() {
    let all = vectors();
    let pool = Pool::of_the_chain(&all);
    let mut found = 0;
    for tx in pool.0.values() {
        check_class(tx, "chain");
        let (txid, _) = split_outpoint(&tx.inputs()[0].spends);
        let from = pool.get(&txid);
        assert!(from.is_some() || txid == [0; 32], "{}", hex::encode(txid));
        found += usize::from(from.is_some());
    }
    assert!(found > 30, "only {found}");
}

fn as_input_0_of(row: &Value, pool: &Pool, mine: &Mine) -> &'static str {
    let steps = row.get("at_most_steps").map_or(STEPS_BACK, |n| {
        usize::try_from(n.as_u64().unwrap()).unwrap()
    });
    let written = WrittenCards::for_test(Network::Regtest, list(row, "card_hashes_written"));
    let checked = list(row, "checked_before");
    let facts = Facts {
        transaction: &|id| pool.get(id),
        is_own: &|script| mine.has(script),
        cards_written: &written,
        checked: &checked,
        not_allowed: &[],
    };
    match as_input_0(&a_coin(row, "spends"), &facts, steps) {
        Ok(AsInput0::StartsAChain) => "starts-a-chain",
        Ok(AsInput0::Continues) => "continues",
        Ok(AsInput0::NotAllowed) => "not-as-input-0",
        Ok(AsInput0::AskNext(_)) => "not-checked",
        Err(BuildError::MissingTransaction(_)) => "do-not-write",
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn vectors_of_the_coin_as_input_0() {
    let (all, mine) = (vectors(), Mine::new());
    let shared = Pool::of_the_chain(&all);
    let mut seen = Vec::new();
    for row in rows(&all, "coin_as_input_0") {
        let own = row.get("transactions").map(|_| {
            let raws = rows(row, "transactions").iter();
            Pool::of(raws.map(|t| hex::decode(t.as_str().unwrap()).unwrap()))
        });
        let got = as_input_0_of(row, own.as_ref().unwrap_or(&shared), &mine);
        assert_eq!(got, text_of(row, "result"), "{}", row["what"]);
        seen.push(got);
    }
    for want in [
        "starts-a-chain",
        "continues",
        "not-as-input-0",
        "do-not-write",
        "not-checked",
    ] {
        assert!(seen.contains(&want), "no {want}");
    }
}

/// Which card records end the walk back (7.6), from the last field of the group.
///
/// The list holds the hash of every row's bytes, as in `check.py`, also of a card
/// that is cut short. No caller can put that one there; the walk back refuses the
/// record all the same, because it does not count.
#[test]
fn vectors_of_card_records_that_end_the_walk_back() {
    let (all, mine) = (vectors(), Mine::new());
    let shared = Pool::of_the_chain(&all);
    let mut seen = Vec::new();
    for row in rows(&all["card_records_that_count"], "rows") {
        let what = text_of(row, "what");
        let tx = ParsedTx::parse(&bytes_of(row, "transaction")).unwrap();
        let mut card = bytes_of(row, "card");
        card.extend_from_slice(&tx.inputs()[0].spends);
        let hash = super::kdf::tagged_hash("card-hash", &[&card]);
        let facts = Facts {
            transaction: &|id| (*id == tx.txid()).then_some(&tx).or_else(|| shared.get(id)),
            is_own: &|script| mine.has(script),
            cards_written: &WrittenCards::for_test(Network::Regtest, vec![hash]),
            checked: &[],
            not_allowed: &[],
        };
        let got = match as_input_0(&passes_on_to(&tx).unwrap(), &facts, 1).unwrap() {
            AsInput0::Continues => "continues",
            AsInput0::AskNext(_) => "not-checked",
            other => panic!("{other:?}"),
        };
        let want = text_of(&row["owner"], "walk_back_ends_here");
        if what.ends_with("cut after the first 1,302 bytes") {
            let cut = check(&bytes_of(row, "card"));
            assert_eq!(cut, Err(CardError::Length), "{what}");
        }
        assert_eq!(got, want, "{what}");
        seen.push(got);
    }
    let count = |want| seen.iter().filter(|s| **s == want).count();
    assert_eq!((count("continues"), count("not-checked")), (6, 10));
}

/// The coins of a row, each with the place its script has in the notebook. One
/// coin of the group is not at an own address; it counts as an ordinary one.
fn coins_of(row: &Value, pool: &Pool, mine: &Mine) -> Vec<Coin> {
    let coins = row["coins"].as_array().unwrap().iter();
    let waiting = list::<36>(row, "waiting");
    coins
        .map(|c| {
            let outpoint: Outpoint = hex::decode(c[1].as_str().unwrap())
                .unwrap()
                .try_into()
                .unwrap();
            let (txid, _) = split_outpoint(&outpoint);
            let made = pool.get(&txid).and_then(|tx| tx.output_at(&outpoint));
            let place = made.and_then(|o| mine.0.get(&o.script_pubkey)).copied();
            Coin {
                outpoint,
                sats: c[0].as_u64().unwrap(),
                place: place.unwrap_or(Place {
                    chain: 1,
                    index: 99,
                }),
                confirmed: !waiting.contains(&outpoint),
            }
        })
        .collect()
}

/// The words of the vectors for an answer, and the coin.
pub(super) fn words(answer: Result<NoteInput, BuildError>) -> (&'static str, Option<Outpoint>) {
    match answer {
        Ok(NoteInput::Use(first)) => ("write", Some(first.coin().outpoint)),
        Ok(NoteInput::PayToNotebookFirst(c)) => ("pay-it-to-the-notebook-first", Some(c.outpoint)),
        Ok(NoteInput::EmptyMailboxFirst) => ("empty-the-mailbox-first", None),
        Ok(NoteInput::AddMoneyFirst) => ("add-money-first", None),
        Ok(NoteInput::NoCoin) => ("no-coin", None),
        Err(BuildError::MissingTransaction(_)) => ("do-not-write", None),
        Err(other) => panic!("{other:?}"),
    }
}

#[test]
fn vectors_of_the_first_coin_of_a_chain() {
    let (all, mine) = (vectors(), Mine::new());
    let of_the_chain = Pool::of_the_chain(&all);
    let none = no_cards();
    let mut warned = 0;
    for row in rows(&all, "first_coin_of_a_chain") {
        let own = row.get("transactions").map(|_| pool_of(row));
        let pool = own.as_ref().unwrap_or(&of_the_chain);
        let facts = Facts {
            transaction: &|id| pool.get(id),
            is_own: &|script| mine.has(script),
            cards_written: &none,
            checked: &[],
            not_allowed: &[],
        };
        let warns = row.get("waits_on_somebody_else") == Some(&Value::Bool(true));
        warned += usize::from(warns);
        let mut coins = coins_of(row, pool, &mine);
        let want = row["coin"].as_str().map(|_| a_coin(row, "coin"));
        for _ in 0..2 {
            let got = note_input(OpenChain::None, &coins, Cards::Next(1), rate(), &facts);
            assert_eq!(words(got), (text_of(row, "result"), want), "{row}");
            if let Ok(NoteInput::Use(first)) = got {
                assert_eq!(first.waits_on_others(), warns, "{row}");
            }
            coins.reverse(); // the order of the list does not matter
        }
    }
    assert_eq!(warned, 1);
}

fn pool_of(row: &Value) -> Pool {
    let raws = rows(row, "transactions").iter();
    Pool::of(raws.map(|t| hex::decode(t.as_str().unwrap()).unwrap()))
}

#[test]
fn vectors_of_the_first_coin_of_an_end() {
    let (all, mine) = (vectors(), Mine::new());
    let group = rows(&all, "first_coin_of_an_end");
    assert_eq!(group.len(), 2);
    for row in group {
        let pool = pool_of(row);
        let facts = Facts {
            transaction: &|id| pool.get(id),
            is_own: &|script| mine.has(script),
            cards_written: &no_cards(),
            checked: &[],
            not_allowed: &[],
        };
        let coins = coins_of(row, &pool, &mine);
        let (none, cards) = (OpenChain::None, Cards::Next(1));
        // A note cannot start from the mailbox.
        let note = note_input(none, &coins, cards, rate(), &facts).unwrap();
        assert_eq!(note, NoteInput::PayToNotebookFirst(coins[0]));
        assert_eq!(text_of(row, "result"), "write");
        let Ok(EndInput::Use(first)) = end_input(none, &coins, cards, rate(), &facts) else {
            panic!("{row}")
        };
        assert_eq!(first.coin().outpoint, a_coin(row, "coin"), "{row}");
        assert!(!first.waits_on_others());
        // The other coin goes along if it is in a block, and stays if a stranger can
        // still replace it.
        let ended = super::build::end(first, &coins, vec![], script_at(0, 1), rate(), 0, &facts);
        let ended = ended.unwrap();
        let inputs = ended.transaction.inputs().iter().map(|c| c.outpoint);
        let spent: Vec<_> = inputs.collect();
        if coins[0].confirmed {
            assert_eq!(spent, list::<36>(row, "spent_at_2_sats_per_vbyte"));
            assert_eq!(ended.stays, number_of(row, "stays") as u64);
        } else {
            assert_eq!(spent, [first.coin().outpoint]);
            assert_eq!(ended.stays, coins[0].sats);
        }
        // Without the mailbox the coin has to be paid to the notebook.
        let end = end_input(none, &coins[..1], cards, rate(), &facts);
        assert_eq!(end, Ok(EndInput::PayToNotebookFirst(coins[0])));
    }
}

#[test]
fn vectors_of_an_end_with_waiting_coins() {
    let (all, mine) = (vectors(), Mine::new());
    let group = rows(&all, "end_with_waiting_coins");
    assert_eq!(group.len(), 4);
    for row in group {
        let pool = pool_of(row);
        let coin = |value: &Value, confirmed| {
            let outpoint = hex::decode(value[1].as_str().unwrap()).unwrap();
            let outpoint: Outpoint = outpoint.try_into().unwrap();
            let tx = pool.get(&split_outpoint(&outpoint).0).unwrap();
            let output = tx.output_at(&outpoint).unwrap();
            let sats = value[0].as_u64().unwrap();
            assert_eq!(output.value, sats);
            let place = mine.0[&output.script_pubkey];
            Coin {
                outpoint,
                sats,
                place,
                confirmed,
            }
        };
        let newest = coin(&row["newest"], true);
        let mut coins = vec![newest];
        coins.extend(rows(row, "waiting").iter().map(|c| coin(c, false)));
        let first = LastInput::for_test(newest, true);
        let to = script_at(0, 1);
        let facts = Facts {
            transaction: &|id| pool.get(id),
            is_own: &|script| mine.has(script),
            cards_written: &no_cards(),
            checked: &[],
            not_allowed: &[],
        };
        let fee_rate = FeeRate::per_vb(number_of(row, "sats_per_vbyte") as u64).unwrap();
        let got = super::build::end(first, &coins, vec![], to, fee_rate, 0, &facts);
        if text_of(row, "result") == "wait" {
            assert!(matches!(got, Err(BuildError::NotInABlock(_))), "{row}");
            continue;
        }
        let got = got.unwrap();
        let spent: Vec<_> = got
            .transaction
            .inputs()
            .iter()
            .map(|c| c.outpoint)
            .collect();
        assert_eq!(spent, list::<36>(row, "spent"), "{row}");
        assert_eq!(got.stays, number_of(row, "stays") as u64, "{row}");
    }
}

#[test]
fn vectors_of_the_newest_coin() {
    let (all, mine) = (vectors(), Mine::new());
    let chain = &all["chain"]["transactions"];
    let named = |name| ParsedTx::parse(&bytes_of(chain, name)).unwrap();
    let start = named("t0 card hash");
    let mut states = Vec::new();
    for row in rows(&all, "newest_coin") {
        let more: &[&str] = match text_of(row, "what") {
            "nothing spent t1's change" => &[],
            "a payment with the record" => &["t2 payment"],
            "a payment without it" => &["another wallet pays B, no data"],
            "the end record" => &["t2 payment", "t3 private note", "t4 end"],
            "a memo in last place" => &["another wallet pays B, memo last"],
            "a memo between the outputs" => &["another wallet pays B, memo between the outputs"],
            "a payment with the record and one without it, both waiting" => {
                &["t2 payment", "another wallet pays B, no data"]
            }
            other => panic!("{other}"),
        };
        let mut known: Vec<Signed> = Vec::new();
        for name in [&["t1 public note"], more].concat() {
            let before = known.last().map_or(&start, Signed::tx);
            let signed = Signed::at(named(name), 0, before);
            // The second one of two spends of one coin.
            known.push(
                signed.unwrap_or_else(|_| Signed::at(named(name), 0, known[0].tx()).unwrap()),
            );
        }
        let spends = |coin: &Outpoint| {
            let of = known.iter().filter(|t| t.spends() == coin);
            Some(
                of.map(|tx| Spend {
                    tx,
                    confirmed: false,
                })
                .collect(),
            )
        };
        let (state, coin) = match newest_coin(&start, &|s| mine.has(s), &spends) {
            Err(BuildError::SeveralSpends) => ("contradictory", None),
            Err(other) => panic!("{other:?}"),
            Ok(ChainState::Open(coin)) => ("open", Some(coin)),
            Ok(ChainState::Ended) => ("ended", None),
            Ok(ChainState::Broken) => ("broken", None),
            Ok(ChainState::PassedOn) => ("passed-on", None),
        };
        assert_eq!(state, text_of(row, "state"), "{row}");
        assert_eq!(
            coin,
            row["coin"].as_str().map(|_| a_coin(row, "coin")),
            "{row}"
        );
        states.push(state);
    }
    for want in ["open", "ended", "broken", "passed-on", "contradictory"] {
        assert!(states.contains(&want), "no {want}");
    }
}

// --- what the vectors do not have ---

const RBF: u32 = 0xffff_fffd;

fn text(t: &str) -> (u64, Vec<u8>) {
    (0, super::output::data_script(t.as_bytes()).unwrap())
}

/// A step that spends `from` and leaves its change at `…/1/index`.
fn step(from: Outpoint, index: u32) -> ParsedTx {
    tx(&[(from, RBF)], &[(5_000, script_at(1, index)), text("Hi")])
}

#[test]
fn the_newest_coin_is_never_a_guess() {
    let own = script_at(1, 0);
    let mine = |s: &[u8]| s == own;
    let first = step([1; 36], 0);
    let coin = first.outpoint(0).unwrap();
    let on = step(coin, 0);
    let on_coin = on.outpoint(0).unwrap();
    let breaks = tx(&[(coin, RBF)], &[(5_000, own.clone())]);
    let second = tx(
        &[([9; 36], RBF), (coin, RBF)],
        &[(5_000, own.clone()), text("Hi")],
    );
    let state = |list: &[(&ParsedTx, bool)]| {
        let signed = |t: &ParsedTx| {
            let input = t.inputs().iter().position(|i| i.spends == coin);
            Signed::for_test(t.clone(), input.unwrap_or(0))
        };
        let list: Vec<(Signed, bool)> = list.iter().map(|(t, c)| (signed(t), *c)).collect();
        let list = Box::leak(Box::new(list));
        newest_coin(&first, &mine, &|asked| {
            let of = list.iter().filter(|_| *asked == coin);
            Some(
                of.map(|(tx, confirmed)| Spend {
                    tx,
                    confirmed: *confirmed,
                })
                .collect(),
            )
        })
    };
    assert_eq!(state(&[]), Ok(ChainState::Open(coin)));
    assert_eq!(state(&[(&on, false)]), Ok(ChainState::Open(on_coin)));
    assert_eq!(state(&[(&second, true)]), Ok(ChainState::Broken));
    // One in a block decides over one that waits, in either order.
    for list in [
        [(&breaks, false), (&on, true)],
        [(&on, true), (&breaks, false)],
    ] {
        assert_eq!(state(&list), Ok(ChainState::Open(on_coin)));
    }
    for confirmed in [false, true] {
        let both = [(&breaks, confirmed), (&on, confirmed)];
        assert_eq!(state(&both), Err(BuildError::SeveralSpends));
    }
    // A spend of something else, no answer, and a start that is no step.
    let other = step([3; 36], 0);
    assert_eq!(
        state(&[(&other, true)]),
        Err(BuildError::NotThatTransaction)
    );
    assert_eq!(
        newest_coin(&first, &mine, &|_| None),
        Err(BuildError::NoAnswer)
    );
    assert_eq!(
        newest_coin(&breaks, &mine, &|_| None),
        Err(BuildError::NotAStep)
    );
}

/// A walk that is cut short goes on where it stopped, to the same answer.
#[test]
fn a_long_chain_is_walked_in_parts() {
    let top_up = tx(&[([1; 36], RBF)], &[(9_000, script_at(0, 1))]);
    let foreign = tx(&[([1; 36], RBF)], &[(9_000, vec![0x51])]);
    for (funding, want) in [
        (top_up, AsInput0::Continues),
        (foreign, AsInput0::NotAllowed),
    ] {
        let mut chain = vec![funding];
        for _ in 0..450 {
            let next = tx(
                &[(chain.last().unwrap().outpoint(0).unwrap(), RBF)],
                &[(5_000, script_at_0()), text("Hi")],
            );
            chain.push(next);
        }
        let coin = chain.last().unwrap().outpoint(0).unwrap();
        let own = [script_at(0, 1), script_at_0()];
        let pool: HashMap<Txid, ParsedTx> = chain.into_iter().map(|t| (t.txid(), t)).collect();
        let facts = Facts {
            transaction: &|id| pool.get(id),
            is_own: &|script| own.iter().any(|s| s == script),
            cards_written: &no_cards(),
            checked: &[],
            not_allowed: &[],
        };
        let mut at = coin;
        let mut walks = 0;
        let answer = loop {
            walks += 1;
            match as_input_0(&at, &facts, STEPS_BACK).unwrap() {
                AsInput0::AskNext(next) => at = next,
                answer => break answer,
            }
        };
        assert_eq!((walks, answer), (3, want));
        let held = Coin {
            outpoint: coin,
            sats: 5_000,
            place: Place { chain: 1, index: 0 },
            confirmed: true,
        };
        // Asked as a caller does it, with nothing but what the error says: the answer is
        // kept for the transaction that made the held coin.
        let other = tx(&[([4; 36], RBF)], &[(700, script_at(0, 1))]);
        let free = Coin {
            outpoint: other.outpoint(0).unwrap(),
            sats: 700,
            ..held
        };
        let (mut checked, mut not_allowed) = (Vec::new(), Vec::new());
        let is_open = want == AsInput0::Continues;
        let chain = if is_open {
            OpenChain::At(coin)
        } else {
            OpenChain::None
        };
        let mut asked = 0;
        let chosen = loop {
            let facts = Facts {
                transaction: &|id| pool.get(id).or((*id == other.txid()).then_some(&other)),
                checked: &checked,
                not_allowed: &not_allowed,
                ..facts
            };
            let answer = note_input(chain, &[held, free], Cards::Next(0), rate(), &facts);
            let Err(BuildError::AskNext { coin: of, mut next }) = answer else {
                break answer;
            };
            asked += 1;
            assert_eq!((of, asked), (coin, 1), "once only");
            let answer = loop {
                match as_input_0(&next, &facts, STEPS_BACK).unwrap() {
                    AsInput0::AskNext(further) => next = further,
                    answer => break answer,
                }
            };
            let (made_by, _) = split_outpoint(&of);
            match answer {
                AsInput0::NotAllowed => not_allowed.push(made_by),
                _ => checked.push(made_by),
            }
        };
        let taken = if is_open { held } else { free };
        assert_eq!(asked, 1);
        assert_eq!(
            chosen,
            Ok(NoteInput::Use(FirstInput::for_test(taken, is_open)))
        );
    }
}

/// A step kept as not allowed: the bad answer wins, and a kept answer never comes
/// before the look at whose step it is.
#[test]
fn a_kept_answer_does_not_make_a_foreign_step_an_own_one() {
    let top_up = tx(&[([1; 36], RBF)], &[(9_000, script_at(0, 1))]);
    let note = step(top_up.outpoint(0).unwrap(), 0);
    let later = step(note.outpoint(0).unwrap(), 0);
    let own = [script_at(0, 1), script_at_0()];
    let find = |id: &Txid| {
        [&top_up, &note, &later]
            .into_iter()
            .find(|t| t.txid() == *id)
    };
    let kept = [note.txid()];
    let ask = |is_own: bool, checked, not_allowed, coin: &ParsedTx| {
        let owns = |script: &[u8]| is_own && own.iter().any(|s| s == script);
        let facts = Facts {
            transaction: &|id| find(id),
            is_own: &owns,
            cards_written: &no_cards(),
            checked,
            not_allowed,
        };
        as_input_0(&coin.outpoint(0).unwrap(), &facts, 9)
    };
    assert_eq!(ask(true, &[], &[], &later), Ok(AsInput0::Continues));
    for coin in [&note, &later] {
        assert_eq!(ask(true, &[], &kept, coin), Ok(AsInput0::NotAllowed));
        assert_eq!(ask(true, &kept, &kept, coin), Ok(AsInput0::NotAllowed));
    }
    assert_eq!(ask(false, &kept, &[], &note), Ok(AsInput0::NotAllowed));
    // It says nothing of a coin that is not the change of that step.
    assert_eq!(ask(true, &[], &kept, &top_up), Ok(AsInput0::StartsAChain));
}

/// Input 0 of a replacement passes the checks of 4.2 again.
#[test]
fn a_replacement_starts_from_a_coin_that_a_note_may_start_from() {
    let on_mailbox = script_at(0, 2);
    let own = [script_at(0, 1), script_at_0(), on_mailbox.clone()];
    let top_up = tx(&[([1; 36], RBF)], &[(9_000, own[0].clone())]);
    let first = step(top_up.outpoint(0).unwrap(), 0);
    let second = step(first.outpoint(0).unwrap(), 0);
    let foreign_in = tx(&[([2; 36], RBF)], &[(9_000, vec![0x51])]);
    let foreign = step(foreign_in.outpoint(0).unwrap(), 0);
    let on_foreign = step(foreign.outpoint(0).unwrap(), 0);
    let paid_box = tx(&[([3; 36], RBF)], &[(9_000, on_mailbox.clone())]);
    let from_box = step(paid_box.outpoint(0).unwrap(), 0);
    // Another wallet with the same phrase left the change of a step on a mailbox.
    let to_box = tx(
        &[(top_up.outpoint(0).unwrap(), RBF)],
        &[(8_000, on_mailbox), text("Hi")],
    );
    let on_box = step(to_box.outpoint(0).unwrap(), 0);
    let all = [&top_up, &first, &foreign_in, &foreign, &paid_box, &to_box];
    let facts = Facts {
        transaction: &|id| all.into_iter().find(|t| t.txid() == *id),
        is_own: &|script| own.iter().any(|s| s == script),
        cards_written: &no_cards(),
        checked: &[],
        not_allowed: &[],
    };
    let ask = |step: &ParsedTx, place, cards| {
        let coin = Coin {
            place,
            ..a_held_coin(step.inputs()[0].spends)
        };
        let got = replacement_input(step, &[coin], cards, &facts);
        if let Ok(first) = got {
            assert_eq!(*first.coin(), coin);
            assert!(Draft::to_replace(step, first, &[coin]).is_ok());
        }
        got.map(|first| first.continues())
    };
    let (plain, mailbox) = (Place { chain: 1, index: 0 }, Place { chain: 0, index: 2 });
    let cards = Cards::Next(0);
    assert_eq!(ask(&first, Place { chain: 0, index: 1 }, cards), Ok(false));
    assert_eq!(ask(&second, plain, cards), Ok(true));
    assert_eq!(ask(&on_box, mailbox, cards), Ok(true));
    let refused = Err(BuildError::NotReplaceable);
    assert_eq!(ask(&on_foreign, plain, cards), refused);
    assert_eq!(ask(&foreign, plain, cards), refused, "not an own step");
    assert_eq!(ask(&from_box, mailbox, cards), refused);
    assert_eq!(ask(&from_box, mailbox, Cards::Never), Ok(false));
    let gone = step([9; 36], 0);
    assert_eq!(
        ask(&gone, plain, cards),
        Err(BuildError::MissingTransaction([9; 32]))
    );
    // Allowed, but for another step.
    let coins = [&first, &second].map(|t| a_held_coin(t.inputs()[0].spends));
    let other = replacement_input(&second, &coins, cards, &facts).unwrap();
    assert_eq!(
        Draft::to_replace(&first, other, &coins).map(|_| ()),
        Err(BuildError::NotReplaceable)
    );
}

fn a_held_coin(outpoint: Outpoint) -> Coin {
    let place = Place { chain: 1, index: 0 };
    Coin {
        outpoint,
        sats: 50_000,
        place,
        confirmed: true,
    }
}

fn script_at_0() -> Vec<u8> {
    static SCRIPT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    SCRIPT.get_or_init(|| script_at(1, 0)).clone()
}

#[test]
fn facts_that_do_not_fit_stop_the_choice() {
    let own = [script_at(0, 1), script_at(1, 0)];
    let top_up = tx(&[([1; 36], RBF)], &[(9_000, own[0].clone())]);
    let note = step(top_up.outpoint(0).unwrap(), 0);
    let held = |tx: &ParsedTx, chain, index| Coin {
        outpoint: tx.outpoint(0).unwrap(),
        sats: tx.outputs()[0].value,
        place: Place { chain, index },
        confirmed: true,
    };
    let (free, newest) = (held(&top_up, 0, 1), held(&note, 1, 0));
    let find = |id: &Txid| [&top_up, &note].into_iter().find(|t| t.txid() == *id);
    let facts = Facts {
        transaction: &find,
        is_own: &|script| own.iter().any(|s| s == script),
        cards_written: &no_cards(),
        checked: &[],
        not_allowed: &[],
    };
    let ask = |chain, coins: &[Coin]| note_input(chain, coins, Cards::Next(0), rate(), &facts);

    let Ok(NoteInput::Use(first)) = ask(OpenChain::At(newest.outpoint), &[newest, free]) else {
        panic!()
    };
    assert_eq!((*first.coin(), first.continues()), (newest, true));
    let Ok(NoteInput::Use(first)) = ask(OpenChain::None, &[free]) else {
        panic!()
    };
    assert_eq!((*first.coin(), first.continues()), (free, false));

    assert_eq!(
        ask(OpenChain::None, &[newest]),
        Err(BuildError::ChainIsOpen(newest.outpoint))
    );
    assert_eq!(
        ask(OpenChain::At(free.outpoint), &[free]),
        Err(BuildError::NotAnOwnChain)
    );
    assert_eq!(
        ask(OpenChain::At(newest.outpoint), &[free]),
        Err(BuildError::UnknownCoin)
    );
    assert_eq!(
        ask(OpenChain::None, &[free, free]),
        Err(BuildError::SameCoinTwice)
    );

    // Another transaction than the one asked for, and an output it does not have.
    let wrong = Facts {
        transaction: &|_| Some(&note),
        ..facts
    };
    assert_eq!(
        as_input_0(&free.outpoint, &wrong, 9),
        Err(BuildError::NotThatTransaction)
    );
    let beyond = outpoint(&top_up.txid(), 1);
    assert_eq!(
        as_input_0(&beyond, &facts, 9),
        Err(BuildError::NotThatTransaction)
    );
}

#[test]
fn a_mailbox_is_every_even_receive_index() {
    let at = |chain, index| Place { chain, index };
    for cards in [Cards::Next(1), Cards::AllMade] {
        for index in [0, 2, 510, 512, 1_000_000] {
            assert!(cards.is_mailbox(at(0, index)));
            assert!(!cards.is_mailbox(at(0, index + 1)));
            assert!(!cards.is_mailbox(at(1, index)));
        }
    }
    assert!(!Cards::Never.is_mailbox(at(0, 0)));
    let empties = |cards: Cards| [0, 1, 2, 3, 4, 510].map(|i| cards.empties_now(at(0, i)));
    assert_eq!(
        empties(Cards::Next(1)),
        [true, false, true, false, false, false]
    );
    assert_eq!(
        empties(Cards::Next(255)),
        [true, false, true, false, true, true]
    );
    assert_eq!(empties(Cards::AllMade), [false; 6]);
}

// --- bytes ---

/// What others write is read; the parser of our own transactions stays strict.
#[test]
fn inputs_of_other_wallets_are_read() {
    use crate::decode::decode_transaction;
    let outputs = [(5_000, script_at(1, 0)), text("Hi")];
    let ours = raw_tx(&[([1; 36], RBF)], &outputs);
    assert!(decode_transaction(&ours).is_ok());
    assert_eq!(
        ParsedTx::parse(&ours).unwrap().txid(),
        decode_transaction(&ours).unwrap().txid()
    );
    let theirs = raw_tx(&[([1; 36], 0xffff_ffff)], &outputs);
    assert!(decode_transaction(&theirs).is_err());
    let read = ParsedTx::parse(&theirs).unwrap();
    assert!(classify(&read).is_step());
    assert_ne!(read.txid(), ParsedTx::parse(&ours).unwrap().txid());

    // The first transaction of block 170: without witnesses, with a signature
    // script, and a published id.
    let raw = "0100000001c997a5e56e104102fa209c6a852dd90660a20b2d9c352423edce25857fcd37040000000048473\
        04402204e45e16932b8af514961a1d3a1a25fdf3f4f7732e9d624c6c61548ab5fb8cd410220181522ec8eca07de4860a4\
        acdd12909d831cc56cbbac4622082221a8768d1d0901ffffffff0200ca9a3b00000000434104ae1a62fe09c5f51b13905\
        f07f06b99a2f7159b2225f374cd378d71302fa28414e7aab37397f554a7df5f142c21c1b7303b8a0626f1baded5c72a70\
        4f7e6cd84cac00286bee0000000043410411db93e1dcdb8a016b49840f8c53bc1eb68a382e97b1482ecad7b148a6909a5\
        cb2e0eaddfb84ccf9744464f82e160bfa9b8b64f9d4c03f999b8643f656b412a3ac00000000";
    let read = ParsedTx::parse(&hex::decode(raw).unwrap()).unwrap();
    let mut id = read.txid();
    id.reverse();
    assert_eq!(
        hex::encode(id),
        "f4184fc596403b9d638783cf57adfe4c75c605f6356fbc91338530e9831e9e16"
    );
    assert_eq!(read.inputs()[0].script_sig.len(), 72);
    assert_eq!(classify(&read), Class::Payment);
}

#[test]
fn malformed_transactions_are_refused() {
    let good = raw_tx(&[([1; 36], RBF)], &[(5_000, script_at(1, 0)), text("Hi")]);
    assert!(ParsedTx::parse(&good).is_ok());
    let refused = |raw: &[u8]| assert!(ParsedTx::parse(raw).is_err(), "{}", hex::encode(raw));
    refused(&[good.as_slice(), &[0]].concat());
    // The flag, no input, and a count in a longer form than needed.
    let mut flag = good.clone();
    flag[5] = 2;
    refused(&flag);
    refused(&[2, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0]);
    refused(&[&good[..6], &[0xfd, 1, 0], &good[7..]].concat());
    // A count that no memory holds.
    refused(&[&good[..6], &[0xff; 9], &good[7..]].concat());
    refused(&vec![0; 4_000_001]);
}

/// Every transaction of the vectors, cut and changed at every byte (at some of
/// the bytes for long ones): an answer each time.
#[test]
fn hostile_transactions_get_an_answer() {
    let all = vectors();
    let named = all["chain"]["transactions"].as_object().unwrap().values();
    let mut raws: Vec<Vec<u8>> = named
        .map(|t| hex::decode(t.as_str().unwrap()).unwrap())
        .collect();
    for row in rows(&all, "oversized_step") {
        let fill = bytes_of(row, "fill").repeat(number_of(row, "fill_count"));
        raws.push([bytes_of(row, "raw_start"), fill, bytes_of(row, "raw_end")].concat());
    }
    let (mut read, mut refused, mut replaceable) = (0, 0, 0);
    let mut ask = |raw: &[u8]| match ParsedTx::parse(raw) {
        Ok(tx) => {
            check_class(&tx, "hostile");
            let coins: Vec<Coin> = tx.inputs().iter().map(|i| a_held_coin(i.spends)).collect();
            let first = FirstInput::for_test(coins[0], true);
            if let Ok(draft) = Draft::to_replace(&tx, first, &coins) {
                let change = script_at_0();
                let _ = draft.build(&coins, Cards::Next(0), change, rate(), 0);
                replaceable += 1;
            }
            let facts = Facts {
                transaction: &|_| Some(&tx),
                is_own: &|_| true,
                cards_written: &no_cards(),
                checked: &[],
                not_allowed: &[],
            };
            for vout in 0..3 {
                let _ = as_input_0(&outpoint(&tx.txid(), vout), &facts, 3);
            }
            let _ = replacement_input(&tx, &coins, Cards::Next(0), &facts);
            read += 1;
        }
        Err(_) => refused += 1,
    };
    for raw in raws {
        for i in (0..raw.len()).step_by(1 + raw.len() / 1_000) {
            ask(&raw[..i]);
            for flip in [0x01, 0x80, 0xff] {
                let mut changed = raw.clone();
                changed[i] ^= flip;
                ask(&changed);
            }
        }
    }
    assert!(read > 10_000 && refused > 10_000, "{read} {refused}");
    assert!(replaceable > 1_000, "{replaceable}");
}
