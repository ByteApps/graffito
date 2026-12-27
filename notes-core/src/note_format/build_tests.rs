//! Building transactions, and reading back what was built.

use std::collections::HashMap;

use serde_json::Value;

use super::build::*;
use super::chain_tests::{coin_key, script_at, words};
use super::coins::*;
use super::parse::{outpoint, Outpoint, ParsedTx, Txid};
use super::read::Note;
use super::record::Trailer;
use super::self_note::{open_self_note, SelfNoteKey};
use super::shape::{classify, shape, Class, Shape};
use super::tests::{bytes_of, number_of, rows, text_of, vectors};
use super::{BuildError, WriteError, MAX_OUTPUT_BYTES};
use crate::pq::PwCost;
use crate::tx::{Transaction, TxOut};
use crate::wpkh::sign_p2wpkh_input;
use crate::Network;

// --- helpers ---

const LOCK_TIME: u32 = 900_000;

fn rate(sats: u64) -> FeeRate {
    FeeRate::per_vb(sats).unwrap()
}

fn p2wpkh(byte: u8) -> Vec<u8> {
    [&[0, 20][..], &[byte; 20]].concat()
}

fn pay(script_pubkey: Vec<u8>, value: u64) -> TxOut {
    TxOut {
        value,
        script_pubkey,
    }
}

fn coin(id: u8, sats: u64, chain: u32, index: u32) -> Coin {
    Coin {
        outpoint: outpoint(&[id; 32], u32::from(id)),
        sats,
        place: Place { chain, index },
        confirmed: true,
    }
}

/// A coin as the first of a chain, through the real choice: its transaction is
/// made up, with the coin as its only own output.
fn first(sats: u64) -> FirstInput {
    let raw = super::chain_tests::raw_tx(&[([1; 36], 0)], &[(sats, script_at(0, 1))]);
    let made_by = ParsedTx::parse(&raw).unwrap();
    let coin = Coin {
        outpoint: made_by.outpoint(0).unwrap(),
        ..coin(0, sats, 0, 1)
    };
    match end_input(
        OpenChain::None,
        &[coin],
        Cards::Next(0),
        rate(1),
        &facts(&|_| Some(&made_by)),
    ) {
        Ok(NoteInput::Use(first)) => first,
        other => panic!("{other:?}"),
    }
}

fn facts<'a>(transaction: &'a dyn Fn(&Txid) -> Option<&'a ParsedTx>) -> Facts<'a> {
    Facts {
        transaction,
        is_own: &|_| true,
        cards_written: &[],
        checked: &[],
    }
}

fn sign(unsigned: &Unsigned) -> Transaction {
    let mut tx = unsigned.transaction();
    let sign_one =
        |(i, coin): (usize, &Coin)| sign_p2wpkh_input(&tx, i, &coin_key(coin.place).key).unwrap();
    let witnesses = unsigned.inputs().iter().enumerate().map(sign_one).collect();
    tx.witnesses = witnesses;
    tx
}

/// Signs, checks the finished bytes, and holds size and fee against them.
fn finish(unsigned: &Unsigned, fee_rate: FeeRate) -> ParsedTx {
    let signed = sign(unsigned);
    let raw = signed.serialize_segwit();
    let read = unsigned.check_signed(&raw).unwrap();

    let coins: u64 = unsigned.inputs().iter().map(|c| c.sats).sum();
    let paid: u64 = read.outputs().iter().map(|o| o.value).sum();
    assert_eq!(coins - paid, unsigned.fee());
    // The size is that of 72-byte signatures; each byte less is a weight unit.
    let shorter: usize = signed.witnesses.iter().map(|w| 72 - w[0].len()).sum();
    let weight = 3 * signed.serialize_legacy().len() + raw.len() + shorter;
    assert_eq!(unsigned.vsize(), weight.div_ceil(4) as u64);
    assert!(signed.vsize() as u64 <= unsigned.vsize());
    let least = fee_rate.fee(unsigned.vsize());
    if unsigned.transaction().outputs.len() == unsigned.recipients().len() {
        assert!(unsigned.fee() >= least, "what is left goes to the fee");
    } else {
        assert_eq!(unsigned.fee(), least);
    }

    assert_eq!((read.version(), read.lock_time()), (2, LOCK_TIME));
    assert!(read.inputs().iter().all(|i| i.sequence == 0xffff_fffd));
    for output in read.outputs() {
        assert!(
            output.script_pubkey[0] != 0x6a || output.script_pubkey.len() <= MAX_OUTPUT_BYTES + 3
        );
    }
    read
}

fn a_key() -> SelfNoteKey {
    SelfNoteKey {
        network: Network::Regtest,
        secret: [7; 32],
    }
}

// --- vectors ---

/// Size and fee of every row, built as a transaction where this branch can
/// write it. The rest are records of contacts and cards: there the size is
/// checked with stand-in bytes behind a text.
#[test]
fn vectors_of_sizes() {
    let all = vectors();
    let change = || p2wpkh(9);
    let mut built = 0;
    for row in rows(&all, "sizes") {
        let (what, bytes) = (text_of(row, "what"), number_of(row, "bytes"));
        let sent = number_of(row, "sent_to_recipients_sats") as u64;
        assert_eq!(sent % MIN_CHANGE, 0);
        let people = u8::try_from(sent / MIN_CHANGE).unwrap();
        let to: Vec<TxOut> = (0..people)
            .map(|i| pay(p2wpkh(100 + i), MIN_CHANGE))
            .collect();
        let start = first(1_000_000);
        let text = |n: usize| "x".repeat(n);
        let public = |to: Vec<TxOut>, n, trailer| {
            let draft = Draft::public(start, to, &text(n), trailer).unwrap();
            draft
                .build(&[], Cards::Next(0), change(), rate(2), LOCK_TIME)
                .unwrap()
        };
        let unsigned = match what {
            "Private self-note, 100 characters" => {
                let draft = Draft::self_note(start, &a_key(), &text(100), None).unwrap();
                draft
                    .build(&[], Cards::Next(0), change(), rate(2), LOCK_TIME)
                    .unwrap()
            }
            "The same with a password" if people == 0 => {
                let password = Some(("secret", PwCost::Standard));
                let draft = Draft::self_note(start, &a_key(), &text(100), password).unwrap();
                draft
                    .build(&[], Cards::Next(0), change(), rate(2), LOCK_TIME)
                    .unwrap()
            }
            "Card-hash record, own transaction; also the promise of 7.8" => {
                let draft = Draft::card_hash(start, [5; 32]).unwrap();
                draft
                    .build(&[], Cards::Next(0), change(), rate(2), LOCK_TIME)
                    .unwrap()
            }
            "Card-hash record or card pointer behind a public note, added" => {
                let with = public(vec![], 80, Some(Trailer::CardHash([5; 32])));
                let added = with.vsize() - public(vec![], 80, None).vsize();
                assert_eq!(added, number_of(row, "vbytes") as u64);
                assert_eq!(rate(2).fee(added), number_of(row, "fee_sats_at_2") as u64);
                built += 1;
                continue;
            }
            "End of notebook, all to one address" => end(
                start,
                &[*start.coin()],
                vec![],
                p2wpkh(9),
                rate(2),
                LOCK_TIME,
            )
            .unwrap(),
            "Payment from the chain's newest coin, with the record of 3 bytes" => paid(
                &to[0],
                &[],
                PaymentChain::WithCard(chain_coin(50_000)),
                &[],
                2,
            )
            .unwrap(),
            "Payment from other coins, one input, no record" => {
                paid(&to[0], &[coin(1, 50_000, 0, 1)], PaymentChain::None, &[], 2).unwrap()
            }
            "Coin paid to the notebook itself before it starts a chain (4.2)" => {
                pay_to_notebook(*start.coin(), change(), rate(2), LOCK_TIME).unwrap()
            }
            _ => public(to, bytes, None),
        };
        assert_eq!(unsigned.vsize(), number_of(row, "vbytes") as u64, "{what}");
        assert_eq!(
            unsigned.fee(),
            number_of(row, "fee_sats_at_2") as u64,
            "{what}"
        );
        let outputs = &unsigned.transaction().outputs;
        let data: Vec<_> = outputs
            .iter()
            .filter(|o| o.script_pubkey[0] == 0x6a)
            .collect();
        assert_eq!(data.len(), number_of(row, "outputs"), "{what}");
        built += 1;
    }
    assert_eq!(built, 21);
}

/// The newest coin of an open chain, through the real choice.
fn chain_coin(sats: u64) -> FirstInput {
    let top_up = first(sats + 1_000).coin().outpoint;
    let raw = super::chain_tests::raw_tx(&[([1; 36], 0)], &[(sats + 1_000, script_at(0, 1))]);
    let funding = ParsedTx::parse(&raw).unwrap();
    let own = Trailer::CardHash([1; 32]).to_bytes();
    let data = super::output::data_script(&own).unwrap();
    let raw = super::chain_tests::raw_tx(&[(top_up, 0)], &[(sats, script_at(1, 0)), (0, data)]);
    let step = ParsedTx::parse(&raw).unwrap();
    let coin = Coin {
        outpoint: step.outpoint(0).unwrap(),
        ..coin(0, sats, 1, 0)
    };
    let find = |id: &Txid| [&funding, &step].into_iter().find(|t| t.txid() == *id);
    match note_input(
        OpenChain::At(coin.outpoint),
        &[coin],
        Cards::Next(0),
        rate(1),
        &facts(&find),
    ) {
        Ok(NoteInput::Use(first)) => first,
        other => panic!("{other:?}"),
    }
}

fn paid(
    to: &TxOut,
    others: &[Coin],
    chain: PaymentChain,
    keep: &[Outpoint],
    sats_per_vb: u64,
) -> Result<Unsigned, BuildError> {
    let mut coins = others.to_vec();
    if let PaymentChain::WithCard(first) | PaymentChain::WithoutCard(first) = chain {
        coins.push(*first.coin());
    }
    let pay = Payment {
        to,
        coins: &coins,
        cards: Cards::Next(0),
        chain,
        keep,
    };
    payment(&pay, p2wpkh(9), rate(sats_per_vb), LOCK_TIME)
}

/// Compares a payment with the plan of a row. `name` gives the name of a coin.
fn check_payment(got: Result<Unsigned, BuildError>, row: &Value, name: impl Fn(&Coin) -> String) {
    let want = &row["payment"];
    if want.is_null() {
        assert_eq!(got, Err(BuildError::NotEnoughMoney), "{row}");
        return;
    }
    let got = got.unwrap_or_else(|e| panic!("{e:?} {row}"));
    let names: Vec<String> = got.inputs().iter().map(name).collect();
    assert_eq!(serde_json::json!(names), want["inputs"], "{row}");
    let change = got.change().map(|c| c.value);
    assert_eq!(serde_json::json!(change), want["change"], "{row}");
    let raw = sign(&got).serialize_segwit();
    let class = classify(&got.check_signed(&raw).unwrap());
    if want["record"].as_bool().unwrap() {
        assert_eq!(
            class,
            Class::Step {
                note: Note::Payment,
                change: 1
            },
            "{row}"
        );
    } else {
        assert_eq!(class, Class::Payment, "{row}");
    }
}

#[test]
fn vectors_of_payments_without_text() {
    let all = vectors();
    let group = &all["payments_without_text"];
    let named = group["coins"].as_object().unwrap();
    let coins: HashMap<&str, Coin> = named
        .iter()
        .map(|(name, outpoint)| {
            let digits: String = name.chars().take_while(char::is_ascii_digit).collect();
            let (sats, place) = match name.as_str() {
                "newest" => (50_000, Place { chain: 1, index: 3 }),
                "30000, mailbox" => (30_000, Place { chain: 0, index: 2 }),
                _ => (digits.parse().unwrap(), Place { chain: 0, index: 1 }),
            };
            let outpoint = hex::decode(outpoint.as_str().unwrap()).unwrap();
            let outpoint = outpoint.try_into().unwrap();
            (
                name.as_str(),
                Coin {
                    outpoint,
                    sats,
                    place,
                    confirmed: true,
                },
            )
        })
        .collect();
    let named = |row: &Value, field: &str| -> Vec<Coin> {
        let list = row[field].as_array().unwrap().iter();
        list.map(|n| coins[n.as_str().unwrap()]).collect()
    };
    let name = |c: &Coin| {
        let found = coins.iter().find(|(_, known)| *known == c);
        found.unwrap().0.to_string()
    };
    let (mut records, mut too_small) = (0, 0);
    for row in rows(group, "rows") {
        assert_eq!(text_of(row, "newest"), "newest");
        // The outpoints are made up, so no transaction leads to a FirstInput.
        let first = FirstInput::for_test(coins["newest"], true);
        let chain = if row["notebook_has_a_card"].as_bool().unwrap() {
            PaymentChain::WithCard(first)
        } else {
            PaymentChain::WithoutCard(first)
        };
        let keep: Vec<Outpoint> = named(row, "replaces_a_payment_from")
            .iter()
            .map(|c| c.outpoint)
            .collect();
        let to = pay(p2wpkh(1), number_of(row, "amount") as u64);
        let (others, sats) = (
            named(row, "others"),
            number_of(row, "sats_per_vbyte") as u64,
        );
        let mut got = paid(&to, &others, chain, &keep, sats);
        if to.value < MIN_CHANGE {
            // Nodes do not relay it, so the app refuses it. The plan is as written.
            assert_eq!(got, Err(BuildError::Recipient), "{row}");
            too_small += 1;
            let coins = [others, vec![coins["newest"]]].concat();
            let pay = Payment {
                to: &to,
                coins: &coins,
                cards: Cards::Next(0),
                chain,
                keep: &keep,
            };
            got = plan_payment(&pay, p2wpkh(9), rate(sats), LOCK_TIME);
        }
        records += usize::from(row["payment"]["record"] == true);
        check_payment(got, row, name);
    }
    assert!(records >= 6, "{records}");
    assert_eq!(too_small, 1);
}

#[test]
fn vectors_of_mailbox_coins() {
    let all = vectors();
    let group = &all["mailbox_coins"];
    assert_eq!(group["notebook"], "keys[0]");
    let paid_in = ParsedTx::parse(&bytes_of(group, "transaction")).unwrap();
    let mut coins = Vec::new();
    for (i, name) in rows(group, "coins").iter().enumerate() {
        let (chain, index) = name.as_str().unwrap().split_once('/').unwrap();
        let place = Place {
            chain: chain.parse().unwrap(),
            index: index.parse().unwrap(),
        };
        let output = &paid_in.outputs()[i];
        assert_eq!(output.script_pubkey, script_at(place.chain, place.index));
        let outpoint = paid_in.outpoint(i).unwrap();
        coins.push(Coin {
            outpoint,
            sats: output.value,
            place,
            confirmed: true,
        });
    }
    let name = |c: &Coin| format!("{}/{}", c.place.chain, c.place.index);
    assert_eq!(
        coins.iter().map(|c| c.sats).sum::<u64>(),
        number_of(group, "balance") as u64
    );
    let next = u8::try_from(number_of(group, "last_card") + 1).unwrap();

    for row in rows(group, "payments") {
        let cards = if row["notebook_can_have_cards"] == true {
            Cards::Next(next)
        } else {
            Cards::Never
        };
        let to = pay(p2wpkh(1), number_of(row, "amount") as u64);
        let pay = Payment {
            to: &to,
            coins: &coins,
            cards,
            chain: PaymentChain::None,
            keep: &[],
        };
        let fee_rate = rate(number_of(row, "sats_per_vbyte") as u64);
        check_payment(payment(&pay, p2wpkh(9), fee_rate, LOCK_TIME), row, name);
    }

    let emptied = |card: u8, sats| -> Vec<String> {
        let tx =
            empty_mailboxes(&coins, Cards::Next(card), p2wpkh(9), rate(sats), LOCK_TIME).unwrap();
        let Some(tx) = tx else { return Vec::new() };
        let read = finish(&tx, rate(sats));
        assert_eq!(classify(&read), Class::Payment);
        assert_eq!(read.outputs().len(), 1);
        let mut names: Vec<String> = tx.inputs().iter().map(name).collect();
        names.sort_unstable();
        names
    };
    let before = group["emptied_before_card"].as_object().unwrap();
    assert!(!before.is_empty());
    for (card, want) in before {
        assert_eq!(
            serde_json::json!(emptied(card.parse().unwrap(), 2)),
            *want,
            "{card}"
        );
    }
    let dear = &group["emptied_before_card_1_at_100_sats_per_vbyte"];
    assert_eq!(serde_json::json!(emptied(1, 100)), *dear);

    for row in rows(group, "first_coin_of_a_chain") {
        let some: Vec<Coin> = rows(row, "coins")
            .iter()
            .map(|n| {
                *coins
                    .iter()
                    .find(|c| name(c) == n.as_str().unwrap())
                    .unwrap()
            })
            .collect();
        let choose = |fee_rate| {
            let find = |_: &Txid| Some(&paid_in);
            note_input(
                OpenChain::None,
                &some,
                Cards::Next(next),
                fee_rate,
                &facts(&find),
            )
        };
        let want = row["coin"]
            .as_str()
            .map(|n| coins.iter().find(|c| name(c) == n).unwrap().outpoint);
        assert_eq!(
            words(choose(rate(2))),
            (text_of(row, "result"), want),
            "{row}"
        );
        // Coins that are too small to move are no way out (4.2).
        if row["result"] == "empty-the-mailbox-first" {
            assert_eq!(words(choose(rate(1_000))).0, "add-money-first");
        }
    }
}

// --- round trips ---

#[test]
fn every_public_note_comes_back() {
    let p2tr = [&[0x51, 32][..], &[3; 32]].concat();
    let p2pkh = [&[0x76, 0xa9, 20][..], &[4; 20], &[0x88, 0xac]].concat();
    let people = vec![
        pay(p2wpkh(1), 294),
        pay(p2tr, 330),
        pay(p2pkh, 546),
        pay(p2wpkh(1), 294),
    ];
    let trailers = [
        None,
        Some(Trailer::CardHash([5; 32])),
        Some(Trailer::CardPointer([6; 32])),
    ];
    let change = script_at(1, 4);
    for text in [
        "x",
        "Hello\nBo",
        &"word \u{1F469}\u{200D} ".repeat(300),
        &"y".repeat(30_000),
    ] {
        for to in [&people[..0], &people] {
            for trailer in trailers {
                let draft = Draft::public(first(900_000), to.to_vec(), text, trailer).unwrap();
                let fee_rate = FeeRate::per_kvb(1_234).unwrap();
                let tx = draft
                    .build(&[], Cards::Next(0), change.clone(), fee_rate, LOCK_TIME)
                    .unwrap();
                let read = finish(&tx, fee_rate);
                let note = Note::Public {
                    text: text.into(),
                    trailer,
                };
                assert_eq!(
                    classify(&read),
                    Class::Step {
                        note,
                        change: to.len()
                    }
                );
                assert_eq!(&read.outputs()[..to.len()], to);
                assert_eq!(read.outputs()[to.len()].script_pubkey, change);
            }
        }
    }
}

#[test]
fn a_self_note_opens_with_the_input_it_was_built_with() {
    let key = a_key();
    for (password, text) in [
        (None, "Only for me".to_string()),
        (Some("secret"), "z".repeat(5_000)),
    ] {
        let sealed = password.map(|p| (p, PwCost::Standard));
        let draft = Draft::self_note(first(500_000), &key, &text, sealed).unwrap();
        // Coins behind it do not move input 0.
        let more = [coin(1, 900_000, 0, 1), coin(2, 800_000, 1, 1)];
        let tx = draft
            .build(&more, Cards::Next(0), p2wpkh(9), rate(150), LOCK_TIME)
            .unwrap();
        let read = finish(&tx, rate(150));
        assert_eq!(read.inputs()[0].spends, draft.first_coin().outpoint);
        let Class::Step {
            note:
                Note::SelfNote {
                    password: locked,
                    record,
                },
            change: 0,
        } = classify(&read)
        else {
            panic!()
        };
        assert_eq!(locked, password.is_some());
        let open = |spent: &Outpoint| open_self_note(&key, spent, &record, password);
        assert_eq!(open(&read.inputs()[0].spends).unwrap().as_str(), text);
        assert!(open(&more[0].outpoint).is_err());
    }
}

#[test]
fn a_card_hash_an_end_and_moved_coins_come_back() {
    let start = first(9_000);
    let draft = Draft::card_hash(start, [5; 32]).unwrap();
    let tx = draft
        .build(&[], Cards::Next(0), p2wpkh(9), rate(3), LOCK_TIME)
        .unwrap();
    let class = classify(&finish(&tx, rate(3)));
    assert_eq!(
        class,
        Class::Step {
            note: Note::CardHash([5; 32]),
            change: 0
        }
    );

    // The end spends every coin, those of mailboxes and waiting ones too.
    let mut coins = vec![
        coin(1, 700, 0, 0),
        coin(2, 40_000, 0, 4),
        *start.coin(),
        coin(3, 10_000, 1, 1),
    ];
    coins[3].confirmed = false;
    let friend = pay(p2wpkh(1), 5_000);
    let tx = end(
        start,
        &coins,
        vec![friend.clone()],
        p2wpkh(2),
        rate(3),
        LOCK_TIME,
    )
    .unwrap();
    let read = finish(&tx, rate(3));
    assert_eq!(classify(&read), Class::End { note: Note::End });
    assert_eq!((tx.inputs().len(), tx.inputs()[0]), (4, *start.coin()));
    assert_eq!(tx.change(), None);
    let Shape::End { payouts, .. } = shape(&read) else {
        panic!()
    };
    assert_eq!(payouts, [friend, pay(p2wpkh(2), 59_700 - 5_000 - tx.fee())]);
    let unknown = end(start, &coins[..2], vec![], p2wpkh(2), rate(3), LOCK_TIME);
    assert_eq!(unknown, Err(BuildError::UnknownCoin));

    let tx = pay_to_notebook(*start.coin(), p2wpkh(9), rate(3), LOCK_TIME).unwrap();
    assert_eq!(classify(&finish(&tx, rate(3))), Class::Payment);
}

/// An end with mailbox coins only still finds an input 0.
#[test]
fn the_end_may_start_from_a_mailbox() {
    let raw = super::chain_tests::raw_tx(&[([1; 36], 0)], &[(900, script_at(0, 4))]);
    let made_by = ParsedTx::parse(&raw).unwrap();
    let held = Coin {
        outpoint: made_by.outpoint(0).unwrap(),
        ..coin(0, 900, 0, 4)
    };
    let find = |_: &Txid| Some(&made_by);
    let (facts, cards) = (facts(&find), Cards::Next(1));
    let note = note_input(OpenChain::None, &[held], cards, rate(1), &facts);
    assert_eq!(words(note), ("add-money-first", None));
    let end = end_input(OpenChain::None, &[held], cards, rate(1), &facts);
    assert_eq!(words(end), ("write", Some(held.outpoint)));
}

// --- amounts ---

#[test]
fn the_size_is_exact_for_many_inputs_and_outputs() {
    // Around the counts that take three bytes.
    for more in [0, 1, 251, 252, 253] {
        let coins: Vec<Coin> = (0..more)
            .map(|i: u32| Coin {
                outpoint: outpoint(&[8; 32], i),
                ..coin(0, 294, 0, 1)
            })
            .collect();
        let start = first(1_000_000);
        let all = [vec![*start.coin()], coins].concat();
        let tx = end(start, &all, vec![], p2wpkh(2), rate(1), LOCK_TIME).unwrap();
        assert_eq!(tx.inputs().len(), all.len());
        finish(&tx, rate(1));
    }
    for people in [249, 250, 251, 252] {
        let to: Vec<TxOut> = (0..people).map(|i| pay(p2wpkh(i), 294)).collect();
        let draft = Draft::public(first(1_000_000), to, "Hi", None).unwrap();
        finish(
            &draft
                .build(&[], Cards::Next(0), p2wpkh(9), rate(1), LOCK_TIME)
                .unwrap(),
            rate(1),
        );
    }
}

#[test]
fn a_note_has_a_change_of_at_least_294_sats() {
    let to = pay(p2wpkh(1), 1_000);
    let build = |sats, more: &[Coin]| {
        let draft = Draft::public(first(sats), vec![to.clone()], "Hi", None).unwrap();
        draft.build(more, Cards::Next(0), p2wpkh(9), rate(2), LOCK_TIME)
    };
    let fee = build(50_000, &[]).unwrap().fee();
    let least = 1_000 + fee + MIN_CHANGE;
    assert_eq!(
        build(least, &[]).unwrap().change().unwrap().value,
        MIN_CHANGE
    );
    assert_eq!(build(least - 1, &[]), Err(BuildError::NotEnoughMoney));
    // Another coin is added: a confirmed one that is not on a mailbox.
    let mut waiting = coin(3, 90_000, 0, 1);
    waiting.confirmed = false;
    let more = [
        coin(1, 700, 0, 1),
        coin(2, 80_000, 0, 2),
        waiting,
        coin(4, 900, 1, 1),
    ];
    let tx = build(least - 1, &more).unwrap();
    assert_eq!(tx.inputs()[1..], [more[3]]);
    finish(&tx, rate(2));
}

#[test]
fn what_cannot_be_paid_or_relayed_is_refused() {
    let build = |to: Vec<TxOut>, change: Vec<u8>| {
        let draft = Draft::public(first(9_000_000), to, "Hi", None).unwrap();
        draft
            .build(&[], Cards::Next(0), change, rate(1), LOCK_TIME)
            .map(|_| ())
    };
    let ok = || p2wpkh(9);
    let p2tr = [&[0x51, 32][..], &[3; 32]].concat();
    assert_eq!(
        build(vec![pay(p2wpkh(1), 294), pay(p2tr.clone(), 330)], ok()),
        Ok(())
    );
    let refused = Err(BuildError::Recipient);
    assert_eq!(build(vec![pay(p2wpkh(1), 293)], ok()), refused);
    assert_eq!(build(vec![pay(p2tr.clone(), 329)], ok()), refused);
    assert_eq!(build(vec![pay(vec![], 9_000)], ok()), refused);
    assert_eq!(build(vec![pay(vec![0x6a, 1, 1], 9_000)], ok()), refused);
    assert_eq!(build(vec![], p2tr), Err(BuildError::ChangeScript));
    let too_much = vec![pay(p2wpkh(1), u64::MAX), pay(p2wpkh(2), u64::MAX)];
    assert_eq!(build(too_much, ok()), Err(BuildError::Amounts));
    let start = first(9_000);
    let data = end(
        start,
        &[*start.coin()],
        vec![],
        vec![0x6a, 1, 1],
        rate(1),
        LOCK_TIME,
    );
    assert_eq!(data, Err(BuildError::Recipient));

    // 100,000 vB: the last text that fits, and one output more.
    let long = |n| {
        let draft = Draft::public(first(9_000_000), vec![], &"x".repeat(n), None)?;
        draft.build(&[], Cards::Next(0), ok(), rate(1), LOCK_TIME)
    };
    let vsize = |outputs: usize| 110 + 2 + 92 * outputs;
    let most = (100_000 - vsize(0)) / 92;
    let tx = long(most * 80).unwrap();
    assert_eq!(tx.vsize(), vsize(most) as u64);
    finish(&tx, rate(1));
    assert_eq!(long((most + 1) * 80), Err(BuildError::TooLarge));
    assert_eq!(long(97_000), Err(BuildError::Text(WriteError::TooLong)));
    // A sealed note has a limit of its own that is higher than that of the scripts.
    let sealed = Draft::self_note(first(9_000), &a_key(), &"x".repeat(97_000), None);
    assert_eq!(sealed.unwrap_err(), BuildError::Text(WriteError::TooLong));

    assert_eq!(FeeRate::per_vb(0), None);
    assert_eq!(FeeRate::per_vb(u64::MAX), None);
    assert_eq!(FeeRate::per_kvb(1_001).unwrap().fee(1), 2, "rounded up");
    let twice = [coin(1, 50, 0, 1), coin(1, 50, 0, 1)];
    let draft = Draft::public(first(300), vec![], "Hi", None).unwrap();
    let twice = draft.build(&twice, Cards::Next(0), ok(), rate(1), LOCK_TIME);
    assert_eq!(twice, Err(BuildError::SameCoinTwice));
}

/// The order of the coins behind input 0, and coins that a payment leaves.
#[test]
fn a_payment_takes_confirmed_coins_only() {
    let mut big = coin(1, 80_000, 0, 1);
    big.confirmed = false;
    let small = coin(2, 20_000, 0, 1);
    let to = pay(p2wpkh(1), 1_000);
    let tx = paid(&to, &[big, small], PaymentChain::None, &[], 2).unwrap();
    assert_eq!(tx.inputs(), [small]);
    // A coin of the replaced payment stays, whatever it is.
    let tx = paid(&to, &[big, small], PaymentChain::None, &[big.outpoint], 2).unwrap();
    assert_eq!(tx.inputs(), [big]);
    let gone = paid(&to, &[small], PaymentChain::None, &[big.outpoint], 2);
    assert_eq!(gone, Err(BuildError::UnknownCoin));
    // A coin that starts a chain is not the newest one of a chain.
    let start = first(90_000);
    let wrong = paid(&to, &[], PaymentChain::WithCard(start), &[], 2);
    assert_eq!(wrong, Err(BuildError::NotAnOwnChain));
}

// --- raising the fee ---

#[test]
fn a_replacement_keeps_the_bytes_and_all_coins() {
    let start = first(10_000);
    let draft = Draft::self_note(start, &a_key(), "Only for me", None).unwrap();
    let all = [
        *start.coin(),
        coin(1, 9_000, 0, 1),
        coin(2, 8_000, 1, 1),
        coin(3, 90_000, 0, 3),
    ];
    let old = draft
        .build(&all[1..3], Cards::Next(0), p2wpkh(9), rate(80), LOCK_TIME)
        .unwrap();
    assert_eq!(old.inputs(), &all[..3]);
    let old_read = finish(&old, rate(80));

    let again = Draft::to_replace(&old_read, &all).unwrap();
    let new = again
        .build(&all, Cards::Next(0), p2wpkh(9), rate(90), LOCK_TIME)
        .unwrap();
    // A larger coin has come in: it is added behind the old ones.
    assert_eq!(new.inputs(), &all);
    let new_read = finish(&new, rate(90));
    assert!(new.fee() > old.fee());
    assert_eq!(
        old_read.outputs()[1..],
        new_read.outputs()[1..],
        "the same bytes"
    );
    let low = again
        .build(&[], Cards::Next(0), p2wpkh(9), rate(81), LOCK_TIME)
        .unwrap();
    assert_eq!(low.inputs(), &all[..3]);

    // Input 0 was confirmed meanwhile: it is still the same coin, not another one.
    let mut waiting = all;
    waiting[0].confirmed = false;
    let draft = Draft::to_replace(&old_read, &waiting).unwrap();
    let short = draft.build(&all[..3], Cards::Next(0), p2wpkh(9), rate(90), LOCK_TIME);
    assert_eq!(short, Err(BuildError::NotEnoughMoney));

    let moved = again.build(&all, Cards::Next(0), p2wpkh(8), rate(90), LOCK_TIME);
    assert_eq!(moved, Err(BuildError::ChangeScript));
    assert_eq!(
        Draft::to_replace(&old_read, &all[..2]),
        Err(BuildError::UnknownCoin)
    );
}

#[test]
fn only_a_note_of_this_app_is_replaced_by_a_note() {
    let all = vectors();
    let chain = &all["chain"]["transactions"];
    let try_it = |name| {
        let tx = ParsedTx::parse(&bytes_of(chain, name)).unwrap();
        let coins: Vec<Coin> = tx
            .inputs()
            .iter()
            .map(|i| Coin {
                outpoint: i.spends,
                ..coin(0, 99_000, 1, 0)
            })
            .collect();
        Draft::to_replace(&tx, &coins).map(|_| ())
    };
    assert_eq!(try_it("t1 public note"), Ok(()));
    assert_eq!(try_it("t3 private note"), Ok(()));
    for name in [
        "t2 payment",
        "t2 of an unknown kind",
        "t4 end",
        "another wallet pays B, no data",
    ] {
        assert_eq!(try_it(name), Err(BuildError::NotReplaceable), "{name}");
    }
}

// --- the check of the finished bytes ---

#[test]
fn a_changed_transaction_does_not_pass() {
    let start = first(90_000);
    let to = vec![pay(p2wpkh(1), 1_000), pay(p2wpkh(2), 2_000)];
    let draft = Draft::public(start, to.clone(), &"x".repeat(100), None).unwrap();
    let note = draft
        .build(&[], Cards::Next(0), p2wpkh(9), rate(2), LOCK_TIME)
        .unwrap();
    let ended = end(
        start,
        &[*start.coin()],
        to.clone(),
        p2wpkh(9),
        rate(2),
        LOCK_TIME,
    )
    .unwrap();
    let paid = paid(&to[0], &[coin(1, 20_000, 0, 1)], PaymentChain::None, &[], 2).unwrap();
    // No change here: 200 sats more than the fee.
    let all_of_it = pay(p2wpkh(1), 20_000 - 220 - 200);
    let bare = self::paid(
        &all_of_it,
        &[coin(1, 20_000, 0, 1)],
        PaymentChain::None,
        &[],
        2,
    )
    .unwrap();
    assert_eq!((bare.change(), bare.fee()), (None, 420));

    type Change = fn(&mut Transaction);
    let changes: [(&str, Change); 15] = [
        ("version", |t| t.version = 1),
        ("lock time", |t| t.lock_time += 1),
        ("coin", |t| t.inputs[0].vout += 1),
        ("no input", |t| t.inputs.push(t.inputs[0].clone())),
        ("amount", |t| t.outputs[0].value += 1),
        ("a sat to the fee", |t| t.outputs[0].value -= 1),
        ("payee", |t| t.outputs[0].script_pubkey[5] ^= 1),
        ("order", |t| t.outputs.rotate_left(1)),
        ("one more output", |t| t.outputs.push(pay(p2wpkh(7), 294))),
        ("a data output", |t| {
            t.outputs.push(pay(vec![0x6a, 1, b'x'], 0))
        }),
        ("one less", |t| drop(t.outputs.pop())),
        ("sighash", |t| *t.witnesses[0][0].last_mut().unwrap() = 2),
        ("a long signature", |t| t.witnesses[0][0].insert(0, 0)),
        ("a third item", |t| t.witnesses[0].push(vec![1])),
        ("no witness", |t| t.witnesses[0].clear()),
    ];
    for (name, unsigned) in [
        ("note", &note),
        ("end", &ended),
        ("payment", &paid),
        ("bare", &bare),
    ] {
        let mut signed = sign(unsigned);
        // The longest signature, so that one more byte is too much.
        signed.witnesses[0][0] = [vec![0x30; 71], vec![1]].concat();
        assert!(
            unsigned.check_signed(&signed.serialize_segwit()).is_ok(),
            "{name}"
        );
        for (what, change) in changes {
            let mut other = signed.clone();
            change(&mut other);
            other
                .witnesses
                .resize(other.inputs.len(), signed.witnesses[0].clone());
            if other.outputs == signed.outputs && what == "order" {
                continue; // one output has no order
            }
            let got = unsigned.check_signed(&other.serialize_segwit());
            assert!(matches!(got, Err(BuildError::Differs(_))), "{name}: {what}");
        }
        let raw = signed.serialize_segwit();
        // The change, and a letter of the text.
        for output in 1..signed.outputs.len() {
            let mut other = signed.clone();
            *other.outputs[output].script_pubkey.last_mut().unwrap() ^= 1;
            assert!(
                unsigned.check_signed(&other.serialize_segwit()).is_err(),
                "{name} {output}"
            );
            let mut other = signed.clone();
            other.outputs[output].value += 1;
            assert!(
                unsigned.check_signed(&other.serialize_segwit()).is_err(),
                "{name} {output}"
            );
        }
        // The sequence number stands behind the outpoint and the empty script.
        let mut sequence = raw.clone();
        sequence[7 + 36 + 1] ^= 1;
        assert_eq!(
            unsigned.check_signed(&sequence),
            Err(BuildError::Differs("an input"))
        );
        for i in 0..raw.len() {
            assert!(unsigned.check_signed(&raw[..i]).is_err());
        }
    }
    // One is not the other.
    let raw = sign(&note).serialize_segwit();
    assert!(ended.check_signed(&raw).is_err() && paid.check_signed(&raw).is_err());
}
