//! Building transactions, and reading back what was built.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::Value;

use super::build::*;
use super::card_record::WrittenCards;
use super::card_tests::a_card;
use super::chain_tests::{coin_key, no_cards, script_at, words};
use super::coins::*;
use super::own_cards::OwnCard;
use super::parse::{outpoint, split_outpoint, Outpoint, ParsedTx, Txid};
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
    match start_of(sats).0 {
        Ok(NoteInput::Use(first)) => first,
        other => panic!("{other:?}"),
    }
}

/// The same coin as input 0 of an end.
fn last(sats: u64) -> LastInput {
    match start_of(sats).1 {
        Ok(EndInput::Use(last)) => last,
        other => panic!("{other:?}"),
    }
}

fn start_of(sats: u64) -> (Result<NoteInput, BuildError>, Result<EndInput, BuildError>) {
    let raw = super::chain_tests::raw_tx(&[([1; 36], 0)], &[(sats, script_at(0, 1))]);
    let made_by = ParsedTx::parse(&raw).unwrap();
    let coin = Coin {
        outpoint: made_by.outpoint(0).unwrap(),
        ..coin(0, sats, 0, 1)
    };
    let find = |_: &Txid| Some(&made_by);
    let (chain, cards, facts) = (OpenChain::None, Cards::Next(0), facts(&find));
    (
        note_input(chain, &[coin], cards, rate(1), &facts),
        end_input(chain, &[coin], cards, rate(1), &facts),
    )
}

fn facts<'a>(transaction: &'a dyn Fn(&Txid) -> Option<&'a ParsedTx>) -> Facts<'a> {
    static NONE: OnceLock<WrittenCards> = OnceLock::new();
    Facts {
        transaction,
        is_own: &|script| script != STRANGER,
        cards_written: NONE.get_or_init(no_cards),
        checked: &[],
        not_allowed: &[],
    }
}

/// Enough where no coin of the note chain waits but the newest one.
fn nothing_waits() -> Facts<'static> {
    facts(&|_| None)
}

const STRANGER: [u8; 1] = [0x51];

/// Gives a coin a transaction that made it, whose input 0 is a coin of the notebook or
/// of somebody else.
fn made_by(coin: &mut Coin, own: bool, known: &mut HashMap<Txid, ParsedTx>) {
    let from = if own {
        script_at(0, 1)
    } else {
        STRANGER.to_vec()
    };
    let spent = outpoint(&[2; 32], known.len() as u32);
    let before = super::chain_tests::raw_tx(&[(spent, 0)], &[(coin.sats, from)]);
    let before = ParsedTx::parse(&before).unwrap();
    let to = script_at(coin.place.chain, coin.place.index);
    let spent = before.outpoint(0).unwrap();
    let tx = super::chain_tests::raw_tx(&[(spent, 0)], &[(coin.sats, to)]);
    let tx = ParsedTx::parse(&tx).unwrap();
    coin.outpoint = tx.outpoint(0).unwrap();
    known.extend([before, tx].map(|t| (t.txid(), t)));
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
/// write it. The rest are private notes to contacts: there the size is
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
                let draft = Draft::card_hash(start, &a_card(0, "", false)).unwrap();
                draft
                    .build(&[], Cards::Next(0), change(), rate(2), LOCK_TIME)
                    .unwrap()
            }
            "Card on chain (name of 10 bytes)" => {
                let draft = Draft::card(start, &a_card(0, &text(10), false)).unwrap();
                draft
                    .build(&[], Cards::Next(0), change(), rate(2), LOCK_TIME)
                    .unwrap()
            }
            "Card-hash record or card pointer behind a public note, added" => {
                let card = a_card(0, "", false);
                let with = Draft::public_with_card(start, vec![], &text(80), &card).unwrap();
                let with = with
                    .build(&[], Cards::Next(0), change(), rate(2), LOCK_TIME)
                    .unwrap();
                let added = with.vsize() - public(vec![], 80, None).vsize();
                assert_eq!(added, number_of(row, "vbytes") as u64);
                assert_eq!(rate(2).fee(added), number_of(row, "fee_sats_at_2") as u64);
                built += 1;
                continue;
            }
            "End of notebook, all to one address" => {
                end(
                    last(1_000_000),
                    &[*start.coin()],
                    vec![],
                    p2wpkh(9),
                    rate(2),
                    LOCK_TIME,
                    &nothing_waits(),
                )
                .unwrap()
                .transaction
            }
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
    assert_eq!(built, 23);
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

fn plain_payment<'a>(to: &'a TxOut, coins: &'a [Coin], keep: &'a [Outpoint]) -> Payment<'a> {
    Payment {
        to,
        coins,
        cards: Cards::Next(0),
        chain: OpenChain::None,
        has_card: false,
        keep,
    }
}

/// A payment from made-up coins, which no transaction made: without the look at the
/// chain, for which see `a_payment_is_not_told_that_no_chain_is_open`.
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
    let pay = plain_payment(to, &coins, keep);
    plan_payment(&pay, chain, p2wpkh(9), rate(sats_per_vb), LOCK_TIME)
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
        let got = paid(&to, &others, chain, &keep, sats);
        if to.value < MIN_CHANGE {
            // Nodes do not relay it, so the app refuses it. The plan is as written.
            let pay = plain_payment(&to, &others, &[]);
            let refused = payment(&pay, p2wpkh(9), rate(sats), LOCK_TIME, &facts(&|_| None));
            assert_eq!(refused, Err(BuildError::Recipient), "{row}");
            too_small += 1;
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
            chain: OpenChain::None,
            has_card: true,
            keep: &[],
        };
        let fee_rate = rate(number_of(row, "sats_per_vbyte") as u64);
        let find = |_: &Txid| Some(&paid_in);
        let got = payment(&pay, p2wpkh(9), fee_rate, LOCK_TIME, &facts(&find));
        check_payment(got, row, name);
    }

    let emptied = |card: u8, sats| -> Vec<String> {
        let cards = Cards::Next(card);
        let (none, to) = (OpenChain::None, p2wpkh(9));
        let find = |_: &Txid| Some(&paid_in);
        let moves = empty_mailboxes(
            none,
            &coins,
            cards,
            to,
            rate(sats),
            LOCK_TIME,
            &facts(&find),
        )
        .unwrap();
        assert_eq!(moves.then, 0);
        let Some(tx) = moves.next else {
            assert_eq!(moves.stays, 17_000);
            return Vec::new();
        };
        assert_eq!(moves.stays, 0);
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
    let card = a_card(0, "Ana", false);
    let hash = card.card().hash(&first(900_000).coin().outpoint);
    let trailers = [
        None,
        Some(Trailer::CardHash(hash)),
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
                let (start, people) = (first(900_000), to.to_vec());
                let draft = match trailer {
                    Some(Trailer::CardHash(_)) => {
                        Draft::public_with_card(start, people, text, &card)
                    }
                    _ => Draft::public(start, people, text, trailer),
                };
                let draft = draft.unwrap();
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
    let draft = Draft::card_hash(start, &a_card(0, "", false)).unwrap();
    let tx = draft
        .build(&[], Cards::Next(0), p2wpkh(9), rate(3), LOCK_TIME)
        .unwrap();
    let class = classify(&finish(&tx, rate(3)));
    assert_eq!(
        class,
        Class::Step {
            note: Note::CardHash(a_card(0, "", false).card().hash(&start.coin().outpoint)),
            change: 0
        }
    );

    // The end spends every coin, those of mailboxes too.
    let coins = [
        coin(1, 700, 0, 0),
        coin(2, 40_000, 0, 4),
        *start.coin(),
        coin(3, 10_000, 1, 1),
    ];
    let friend = pay(p2wpkh(1), 5_000);
    let start = last(9_000);
    let ended = end(
        start,
        &coins,
        vec![friend.clone()],
        p2wpkh(2),
        rate(3),
        LOCK_TIME,
        &nothing_waits(),
    )
    .unwrap();
    assert_eq!(ended.stays, 0);
    let tx = ended.transaction;
    let read = finish(&tx, rate(3));
    assert_eq!(classify(&read), Class::End { note: Note::End });
    assert_eq!((tx.inputs().len(), tx.inputs()[0]), (4, *start.coin()));
    assert_eq!(tx.change(), None);
    let Shape::End { payouts, .. } = shape(&read) else {
        panic!()
    };
    assert_eq!(payouts, [friend, pay(p2wpkh(2), 59_700 - 5_000 - tx.fee())]);
    let unknown = end(
        start,
        &coins[..2],
        vec![],
        p2wpkh(2),
        rate(3),
        LOCK_TIME,
        &nothing_waits(),
    );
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
    assert_eq!(end, Ok(EndInput::Use(LastInput::for_test(held, false))));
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
        let start = last(1_000_000);
        let all = [vec![*start.coin()], coins].concat();
        let tx = end(
            start,
            &all,
            vec![],
            p2wpkh(2),
            rate(1),
            LOCK_TIME,
            &nothing_waits(),
        )
        .unwrap();
        let tx = tx.transaction;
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
    let start = last(9_000);
    let data = end(
        start,
        &[*start.coin()],
        vec![],
        vec![0x6a, 1, 1],
        rate(1),
        LOCK_TIME,
        &nothing_waits(),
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

    let again = Draft::to_replace(&old_read, start, &all).unwrap();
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
    let first = FirstInput::for_test(waiting[0], false);
    let draft = Draft::to_replace(&old_read, first, &waiting).unwrap();
    let short = draft.build(&all[..3], Cards::Next(0), p2wpkh(9), rate(90), LOCK_TIME);
    assert_eq!(short, Err(BuildError::NotEnoughMoney));

    let moved = again.build(&all, Cards::Next(0), p2wpkh(8), rate(90), LOCK_TIME);
    assert_eq!(moved, Err(BuildError::ChangeScript));
    assert_eq!(
        Draft::to_replace(&old_read, start, &all[..2]),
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
        let first = FirstInput::for_test(coins[0], true);
        Draft::to_replace(&tx, first, &coins).map(|_| ())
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
        last(90_000),
        &[*start.coin()],
        to.clone(),
        p2wpkh(9),
        rate(2),
        LOCK_TIME,
        &nothing_waits(),
    )
    .unwrap()
    .transaction;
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

/// Input 0 is held against the bytes, and so is every other input.
#[test]
fn a_changed_second_input_does_not_pass() {
    let draft = Draft::public(first(10_000), vec![], "Hi", None).unwrap();
    let tx = draft
        .build(
            &[coin(1, 90_000, 0, 1)],
            Cards::Next(0),
            p2wpkh(9),
            rate(80),
            LOCK_TIME,
        )
        .unwrap();
    assert_eq!(tx.inputs().len(), 2);
    let signed = sign(&tx);
    let raw = signed.serialize_segwit();
    assert!(tx.check_signed(&raw).is_ok());
    let refused = |raw: &[u8], what| {
        assert_eq!(tx.check_signed(raw), Err(BuildError::Differs(what)));
    };

    let mut swapped = signed.clone();
    swapped.inputs.swap(0, 1);
    swapped.witnesses.swap(0, 1);
    refused(&swapped.serialize_segwit(), "the coins");
    type Change = fn(&mut Vec<Vec<u8>>);
    let changes: [Change; 5] = [
        |w| *w[0].last_mut().unwrap() = 0x81,
        |w| w[0].splice(0..0, [0; 9]).for_each(drop),
        |w| w[1].truncate(32),
        |w| w.push(vec![1]),
        |w| w.clear(),
    ];
    for change in changes {
        let mut other = signed.clone();
        change(&mut other.witnesses[1]);
        refused(&other.serialize_segwit(), "an input");
    }
    // Version, marker and flag, count, then 41 bytes for each input.
    let at = 4 + 2 + 1 + 41 + 36 + 1;
    let mut sequence = raw.clone();
    assert_eq!(sequence[at..at + 4], [0xfd, 0xff, 0xff, 0xff]);
    sequence[at] = 0xff;
    refused(&sequence, "an input");
}

/// The hash on the chain is that of the card with input 0 as its origin (7.2), for
/// the card of the vectors.
#[test]
fn a_card_hash_is_that_of_the_card_and_input_0() {
    let all = vectors();
    let row = &all["card"];
    let origin = Coin {
        outpoint: bytes_of(row, "origin").try_into().unwrap(),
        ..coin(0, 9_000, 0, 1)
    };
    let hash_from = |origin, card: &OwnCard| {
        let draft = Draft::card_hash(FirstInput::for_test(origin, false), card).unwrap();
        let tx = draft
            .build(&[], Cards::Next(0), p2wpkh(9), rate(2), LOCK_TIME)
            .unwrap();
        match classify(&finish(&tx, rate(2))) {
            Class::Step {
                note: Note::CardHash(hash),
                ..
            } => hash.to_vec(),
            other => panic!("{other:?}"),
        }
    };
    let card = a_card(0, "Ana", false);
    assert_eq!(card.card().as_bytes(), bytes_of(row, "card"));
    let want = bytes_of(row, "card_hash");
    assert_eq!(hash_from(origin, &card), want);
    assert_ne!(hash_from(coin(1, 9_000, 0, 1), &card), want);
    assert_ne!(hash_from(origin, &a_card(0, "Ana", true)), want);
}

/// Behind a text the origin is input 0 as well, and a hash without its card is not
/// taken (7.2).
#[test]
fn a_card_hash_behind_a_text_is_made_from_the_card() {
    let (start, card) = (first(9_000), a_card(0, "Ana", true));
    let draft = Draft::public_with_card(start, vec![], "Hi", &card).unwrap();
    let tx = draft
        .build(&[], Cards::Next(0), p2wpkh(9), rate(2), LOCK_TIME)
        .unwrap();
    let hash = card.card().hash(&start.coin().outpoint);
    let want = Note::Public {
        text: "Hi".into(),
        trailer: Some(Trailer::CardHash(hash)),
    };
    let class = classify(&finish(&tx, rate(2)));
    assert_eq!(
        class,
        Class::Step {
            note: want,
            change: 0
        }
    );
    let refused = Draft::public(start, vec![], "Hi", Some(Trailer::CardHash(hash)));
    assert_eq!(refused.err(), Some(BuildError::CardHashWithoutCard));
    let pointer = Some(Trailer::CardPointer([5; 32]));
    assert!(Draft::public(start, vec![], "Hi", pointer).is_ok());
}

/// A caller that says "no open chain" is held against the coins (9.7).
#[test]
fn a_payment_is_not_told_that_no_chain_is_open() {
    let funding = super::chain_tests::raw_tx(&[([1; 36], 0)], &[(60_000, script_at(0, 1))]);
    let funding = ParsedTx::parse(&funding).unwrap();
    let text = super::output::data_script(b"Hi").unwrap();
    let outputs = [(50_000, script_at(1, 0)), (0, text)];
    let raw = super::chain_tests::raw_tx(&[(funding.outpoint(0).unwrap(), 0)], &outputs);
    let step = ParsedTx::parse(&raw).unwrap();
    let raw = super::chain_tests::raw_tx(&[([2; 36], 0)], &[(20_000, script_at(0, 3))]);
    let top_up = ParsedTx::parse(&raw).unwrap();
    let held = |tx: &ParsedTx, chain, index| Coin {
        outpoint: tx.outpoint(0).unwrap(),
        ..coin(0, tx.outputs()[0].value, chain, index)
    };
    let (newest, other) = (held(&step, 1, 0), held(&top_up, 0, 3));
    let all = [&funding, &step, &top_up];
    let find = |id: &Txid| all.into_iter().find(|t| t.txid() == *id);
    let to = pay(p2wpkh(1), 30_000);
    let ask = |chain, has_card, coins: &[Coin], keep: &[Outpoint]| {
        let pay = Payment {
            chain,
            has_card,
            ..plain_payment(&to, coins, keep)
        };
        payment(&pay, p2wpkh(9), rate(2), LOCK_TIME, &facts(&find))
    };
    let is_open = Err(BuildError::ChainIsOpen(newest.outpoint));
    assert_eq!(ask(OpenChain::None, true, &[other, newest], &[]), is_open);
    // On a mailbox it is not taken, so it is not asked for, unless it is kept.
    let mut on_mailbox = newest;
    on_mailbox.place = Place { chain: 0, index: 2 };
    let short = Err(BuildError::NotEnoughMoney);
    assert_eq!(ask(OpenChain::None, true, &[on_mailbox], &[]), short);
    let kept = ask(OpenChain::None, true, &[on_mailbox], &[newest.outpoint]);
    assert_eq!(kept, is_open);

    let at = OpenChain::At(newest.outpoint);
    for has_card in [true, false] {
        let tx = ask(at, has_card, &[other, newest], &[]).unwrap();
        assert_eq!(tx.inputs(), [newest]);
        let class = classify(&finish(&tx, rate(2)));
        assert_eq!(class.is_step(), has_card);
    }
    let wrong = ask(OpenChain::At(other.outpoint), true, &[other], &[]);
    assert_eq!(wrong, Err(BuildError::NotAnOwnChain));
    let unknown = Coin {
        outpoint: [7; 36],
        ..other
    };
    let missing = ask(OpenChain::None, true, &[newest, unknown], &[]);
    assert!(missing.is_err());
}

// --- more coins than one transaction takes ---

/// The coins of a row, as [how many, sats of each].
fn many(row: &Value, field: &str, place: Place) -> Vec<Coin> {
    let mut coins: Vec<Coin> = Vec::new();
    for group in rows(row, field) {
        let sats = group[1].as_u64().unwrap();
        for _ in 0..group[0].as_u64().unwrap() {
            let mut id = [0; 32];
            id[..8].copy_from_slice(&(coins.len() as u64).to_le_bytes());
            coins.push(Coin {
                outpoint: outpoint(&id, 0),
                sats,
                place,
                confirmed: true,
            });
        }
    }
    coins
}

/// The transactions of somebody else that paid these coins, one for each.
fn paid_in_by(coins: &mut [Coin]) -> HashMap<Txid, ParsedTx> {
    let mut scripts = HashMap::new();
    let mut all = HashMap::new();
    for (i, coin) in coins.iter_mut().enumerate() {
        let Place { chain, index } = coin.place;
        let script = scripts.entry((chain, index));
        let script = script.or_insert_with(|| script_at(chain, index)).clone();
        let spent = outpoint(&[1; 32], i as u32);
        let raw = super::chain_tests::raw_tx(&[(spent, 0)], &[(coin.sats, script)]);
        let tx = ParsedTx::parse(&raw).unwrap();
        coin.outpoint = tx.outpoint(0).unwrap();
        all.insert(tx.txid(), tx);
    }
    all
}

const NOTE_CHAIN: Place = Place { chain: 1, index: 0 };
const MAILBOX: Place = Place { chain: 0, index: 2 };

/// Makes every transaction of `ask`, each after the one before, and applies it.
/// Gives them as the vectors have them, and what stays, as said each time.
fn make_all(
    coins: &mut Vec<Coin>,
    known: &mut HashMap<Txid, ParsedTx>,
    ask: impl Fn(&[Coin], &Facts<'_>) -> Result<Moves, BuildError>,
) -> (Value, Vec<u64>) {
    let mut made = Vec::new();
    let mut say = None;
    let mut stays = Vec::new();
    loop {
        let moves = ask(coins, &facts(&|id| known.get(id))).unwrap();
        let said = *say.get_or_insert(moves.then + usize::from(moves.next.is_some()));
        let left: u64 = moves.left.iter().map(|c| c.sats).sum();
        assert_eq!(left, moves.stays, "the coins that are named");
        stays.push(moves.stays);
        let Some(tx) = moves.next else {
            assert_eq!((moves.then, made.len()), (0, said));
            return (Value::Array(made), stays);
        };
        assert_eq!(moves.then, said - made.len() - 1);
        assert!(tx.vsize() < 68_100 && tx.inputs().is_sorted_by(|a, b| a.sats >= b.sats));
        assert!(tx.inputs().iter().all(|c| c.confirmed));
        let outputs = tx.transaction().outputs;
        let change = tx.change().unwrap();
        assert_eq!(outputs, std::slice::from_ref(&change), "no data output");
        made.push(serde_json::json!({"inputs": tx.inputs().len(), "change": change.value}));
        let gone: std::collections::HashSet<_> = tx.inputs().iter().map(|c| c.outpoint).collect();
        coins.retain(|c| !gone.contains(&c.outpoint));
        let mut joined = Coin {
            sats: change.value,
            place: NOTE_CHAIN,
            confirmed: false,
            ..coin(0, 0, 0, 0)
        };
        made_by(&mut joined, true, known);
        coins.push(joined);
    }
}

fn same(stays: &[u64]) -> u64 {
    assert!(stays.iter().all(|s| *s == stays[0]), "the same each time");
    stays[0]
}

#[test]
fn vectors_of_many_coins() {
    let all = vectors();
    let group = &all["many_coins"];
    assert_eq!(number_of(group, "most_inputs"), MAX_INPUTS);
    let fee_rate = |row: &Value| rate(number_of(row, "sats_per_vbyte") as u64);
    let mut most = 0;
    for row in rows(group, "emptying") {
        let mut coins = many(row, "coins", MAILBOX);
        coins.reverse();
        let mut known = paid_in_by(&mut coins);
        let (made, stays) = make_all(&mut coins, &mut known, |coins, facts| {
            let (none, cards) = (OpenChain::None, Cards::Next(1));
            empty_mailboxes(
                none,
                coins,
                cards,
                p2wpkh(9),
                fee_rate(row),
                LOCK_TIME,
                facts,
            )
        });
        assert_eq!(made, row["transactions"], "{row}");
        let stays = same(&stays);
        assert_eq!(stays, number_of(row, "stays") as u64, "{row}");
        let left: u64 = coins
            .iter()
            .filter(|c| c.place == MAILBOX)
            .map(|c| c.sats)
            .sum();
        assert_eq!(left, stays, "nothing is lost");
        most = most.max(made.as_array().unwrap().len());
    }
    assert_eq!(most, 2);

    let mut first_rows = 0;
    for row in rows(group, "end") {
        let mut coins = many(row, "coins", MAILBOX);
        let newest = row["newest"].as_u64().map(|sats| coin(0xaa, sats, 1, 5));
        coins.extend(newest);
        let small = row["first"].as_u64().map(|sats| coin(0xab, sats, 0, 1));
        coins.extend(small);
        if small.is_some() {
            let mut late = many(row, "received_and_waiting", Place { chain: 0, index: 3 });
            for (i, coin) in late.iter_mut().enumerate() {
                coin.outpoint = outpoint(&[0xac; 32], i as u32);
                coin.confirmed = false;
            }
            coins.extend(late);
            first_rows += 1;
        }
        let start = |coins: &[Coin]| {
            let largest = coins.iter().max_by_key(|c| c.sats).unwrap();
            let joined = coins.iter().any(|c| c.place == NOTE_CHAIN);
            let small = small.filter(|_| !joined);
            let first = newest.or(small).unwrap_or(*largest);
            LastInput::for_test(first, newest.is_some())
        };
        let end_of = |coins: &[Coin], facts: &Facts<'_>| {
            end(
                start(coins),
                coins,
                vec![],
                p2wpkh(2),
                fee_rate(row),
                LOCK_TIME,
                facts,
            )
        };
        if row["joins"] != serde_json::json!([]) {
            let first = end_of(&coins, &nothing_waits());
            assert_eq!(first, Err(BuildError::JoinFirst), "{row}");
        }
        let join = |coins: &[Coin], facts: &Facts<'_>| {
            join_before_end(
                start(coins),
                coins,
                p2wpkh(9),
                fee_rate(row),
                LOCK_TIME,
                facts,
            )
        };
        let mut known = HashMap::new();
        let (made, stays) = make_all(&mut coins, &mut known, join);
        assert_eq!(made, row["joins"], "{row}");
        // Only an estimate if a join takes the place of input 0.
        let stays = match (small, stays.as_slice()) {
            (Some(small), [before, after]) => {
                assert_eq!(before + small.sats, *after);
                *after
            }
            _ => same(&stays),
        };
        assert!(newest.is_none_or(|n| coins.contains(&n)), "never joined");
        // When the joins are in blocks there is no further one.
        if let Some(joined) = coins.iter().find(|c| c.place == NOTE_CHAIN) {
            let wait = Err(BuildError::NotInABlock(joined.outpoint));
            let got = end_of(&coins, &facts(&|id| known.get(id)));
            assert_eq!(got, wait, "{row}");
        }
        let joined = coins.iter_mut().filter(|c| c.place == NOTE_CHAIN);
        joined.for_each(|c| c.confirmed = true);
        let after = join(&coins, &nothing_waits()).unwrap();
        assert_eq!((after.next, after.then, after.stays), (None, 0, stays));
        let ended = end_of(&coins, &nothing_waits()).unwrap();
        assert_eq!(ended.stays, number_of(row, "stays") as u64, "{row}");
        assert_eq!(ended.stays, stays, "as the joins said");
        // Every coin is spent or named, and none is both.
        let spent = ended.transaction.inputs().iter();
        let mut all: Vec<_> = spent.chain(&ended.left).map(|c| c.outpoint).collect();
        let mut there: Vec<_> = coins.iter().map(|c| c.outpoint).collect();
        all.sort_unstable();
        there.sort_unstable();
        assert!(all == there);
        let tx = ended.transaction;
        assert_eq!(tx.inputs()[0], *start(&coins).coin());
        let outputs = tx.transaction().outputs;
        assert_eq!(outputs.len(), 2);
        let got = serde_json::json!({"inputs": tx.inputs().len(), "payout": outputs[0].value});
        assert_eq!(got, row["end"], "{row}");
        let spent: u64 = tx.inputs().iter().map(|c| c.sats).sum();
        let held: u64 = coins.iter().map(|c| c.sats).sum();
        assert_eq!(spent + stays, held, "nothing is lost");
    }
    assert_eq!(first_rows, 2);

    for row in rows(group, "payments") {
        let coins = many(row, "others", NOTE_CHAIN);
        let newest = coin(0xaa, number_of(row, "newest") as u64, 1, 5);
        let to = pay(p2wpkh(1), number_of(row, "amount") as u64);
        let chain = PaymentChain::WithCard(FirstInput::for_test(newest, true));
        let got = paid(
            &to,
            &coins,
            chain,
            &[],
            number_of(row, "sats_per_vbyte") as u64,
        );
        let want = &row["payment"];
        if want.is_null() {
            assert_eq!(got, Err(BuildError::TooLarge), "{row}");
            continue;
        }
        let tx = got.unwrap();
        let record = tx.transaction().outputs.iter().any(|o| o.value == 0);
        let change = tx.change().map(|c| c.value);
        let got =
            serde_json::json!({"inputs": tx.inputs().len(), "record": record, "change": change});
        assert_eq!(got, *want, "{row}");
        if !record {
            // The same without a chain to fall back on: one sat more is too much.
            let short = pay(p2wpkh(1), 158_000);
            let none = paid(&short, &coins, PaymentChain::None, &[], 2);
            assert_eq!(none, Err(BuildError::TooLarge));
        }
    }
}

/// 1,000 signed inputs, and none more, in every kind of transaction.
#[test]
fn a_transaction_has_at_most_1000_inputs() {
    let row = serde_json::json!({"coins": [[1_000, 1_000]]});
    let coins = many(&row, "coins", Place { chain: 0, index: 1 });
    let start = last(5_000);
    let with = |n: usize| [vec![*start.coin()], coins[..n].to_vec()].concat();
    let tx = end(
        start,
        &with(999),
        vec![],
        p2wpkh(2),
        rate(1),
        LOCK_TIME,
        &nothing_waits(),
    )
    .unwrap();
    assert_eq!(tx.transaction.inputs().len(), 1_000);
    // That of one input, 123.5 vB, and two more bytes for the count.
    assert_eq!(tx.transaction.vsize(), 68_058);
    finish(&tx.transaction, rate(1));
    let more = end(
        start,
        &with(1_000),
        vec![],
        p2wpkh(2),
        rate(1),
        LOCK_TIME,
        &nothing_waits(),
    );
    assert_eq!(more, Err(BuildError::JoinFirst));

    // A note that would need 1,001: input 0 and all others.
    let note = |sats| {
        let to = vec![pay(p2wpkh(1), sats)];
        let draft = Draft::public(first(5_000), to, "Hi", None).unwrap();
        let tx = draft.build(&coins, Cards::Next(0), p2wpkh(9), rate(1), LOCK_TIME);
        tx.map(|tx| tx.inputs().len())
    };
    assert_eq!(note(935_000), Ok(1_000));
    assert_eq!(note(936_000), Err(BuildError::TooLarge));
}

/// The emptying step before card 1, with no open chain.
fn ask_to_empty(
    coins: &[Coin],
    paid_in: &HashMap<Txid, ParsedTx>,
    sats: u64,
) -> Result<Moves, BuildError> {
    let find = |id: &Txid| paid_in.get(id);
    let (none, cards, to) = (OpenChain::None, Cards::Next(1), p2wpkh(9));
    empty_mailboxes(none, coins, cards, to, rate(sats), LOCK_TIME, &facts(&find))
}

/// Small coins on a mailbox do not hold back a real one beside them (4.6).
#[test]
fn small_coins_do_not_hold_back_a_real_one() {
    let row = serde_json::json!({"coins": [[1, 10_000], [999, 294]]});
    let mut coins = many(&row, "coins", MAILBOX);
    let paid_in = paid_in_by(&mut coins);
    let ask = |sats| ask_to_empty(&coins, &paid_in, sats).unwrap();
    let moves = ask(10);
    let tx = moves.next.unwrap();
    assert_eq!(tx.inputs(), &coins[..1]);
    assert_eq!((moves.then, moves.stays), (0, 999 * 294));
    finish(&tx, rate(10));
    // They go along where each pays for itself.
    let moves = ask(2);
    assert_eq!(
        (moves.next.unwrap().inputs().len(), moves.stays),
        (1_000, 0)
    );
}

/// A small input 0 has a place of its own, and is not said to stay.
#[test]
fn an_end_from_a_small_coin_counts_it() {
    let row = serde_json::json!({"coins": [[1_000, 1_000]]});
    let small = coin(0xaa, 200, 0, 1);
    let mut coins = many(&row, "coins", MAILBOX);
    coins.push(small);
    let first = LastInput::for_test(small, false);
    let moves = join_before_end(
        first,
        &coins,
        p2wpkh(9),
        rate(5),
        LOCK_TIME,
        &nothing_waits(),
    )
    .unwrap();
    assert_eq!(moves.next.unwrap().inputs().len(), 1_000);
    assert_eq!(moves.stays, 0);
    coins.remove(0);
    let moves = join_before_end(
        first,
        &coins,
        p2wpkh(9),
        rate(5),
        LOCK_TIME,
        &nothing_waits(),
    )
    .unwrap();
    assert_eq!((moves.next, moves.stays), (None, 0));
    let ended = end(
        first,
        &coins,
        vec![],
        p2wpkh(2),
        rate(5),
        LOCK_TIME,
        &nothing_waits(),
    )
    .unwrap();
    assert_eq!((ended.transaction.inputs().len(), ended.stays), (1_000, 0));
}

/// 6.3, "Coins that are not in a block".
#[test]
fn an_end_waits_for_own_coins_and_leaves_received_ones() {
    let ask = |first, coins: &[Coin], sats| {
        let end = end(
            first,
            coins,
            vec![],
            p2wpkh(2),
            rate(sats),
            LOCK_TIME,
            &nothing_waits(),
        );
        end.map(|e| (e.transaction.inputs().to_vec(), e.stays))
    };
    let waits = |coin: Coin| Coin {
        confirmed: false,
        ..coin
    };
    let note = coin(1, 50_000, 1, 0);
    let free = coin(2, 40_000, 0, 1);
    let mailbox = waits(coin(3, 9_000, 0, 2));
    let top_up = waits(coin(4, 90_000, 0, 3));
    // What was received stays and is counted, however large.
    let newest = LastInput::for_test(note, true);
    let all = [mailbox, top_up, note, free];
    assert_eq!(ask(newest, &all, 2), Ok((vec![note, free], 99_000)));
    let moves = join_before_end(
        newest,
        &all,
        p2wpkh(9),
        rate(2),
        LOCK_TIME,
        &nothing_waits(),
    )
    .unwrap();
    assert_eq!((moves.next, moves.then, moves.stays), (None, 0, 99_000));

    // Input 0 may wait: a received coin, and the newest one of a chain.
    let first = LastInput::for_test(top_up, false);
    let taken = vec![top_up, note, free];
    assert_eq!(ask(first, &all, 2), Ok((taken, 9_000)));
    let all = [waits(note), free];
    assert_eq!(ask(newest, &all, 2), Ok((vec![waits(note), free], 0)));

    // Any other coin that the notebook paid to itself does not, small or not, and also
    // not as input 0: it can be a join of 68,000 vB.
    for sats in [294, 80_000] {
        let mut own = waits(coin(5, sats, 1, 7));
        let mut known = HashMap::new();
        made_by(&mut own, true, &mut known);
        let ask = |first, coins: &[Coin]| {
            let find = |id: &Txid| known.get(id);
            let facts = facts(&find);
            let end = end(first, coins, vec![], p2wpkh(2), rate(5), LOCK_TIME, &facts);
            end.map(|e| (e.transaction.inputs().to_vec(), e.stays))
        };
        let refused = Err(BuildError::NotInABlock(own.outpoint));
        assert_eq!(ask(newest, &[note, free, own]), refused);
        let first = LastInput::for_test(own, false);
        assert_eq!(ask(first, &[free, own]), refused);
        let own = Coin {
            confirmed: true,
            ..own
        };
        assert!(ask(newest, &[note, free, own]).is_ok());
    }
}

/// A stranger can pay the note chain too, and holds up no end with it (6.3).
#[test]
fn a_stranger_on_the_note_chain_stops_no_end() {
    let (note, free) = (coin(1, 50_000, 1, 0), coin(2, 40_000, 0, 1));
    let newest = LastInput::for_test(note, true);
    for sats in [294, 80_000] {
        let mut paid = coin(5, sats, 1, 7);
        paid.confirmed = false;
        let mut known = HashMap::new();
        made_by(&mut paid, false, &mut known);
        let find = |id: &Txid| known.get(id);
        let facts = facts(&find);
        let ask = |first, coins: &[Coin], facts: &Facts<'_>| {
            let end = end(first, coins, vec![], p2wpkh(2), rate(2), LOCK_TIME, facts);
            end.map(|e| (e.transaction.inputs().to_vec(), e.stays))
        };
        let all = [paid, free, note];
        assert_eq!(ask(newest, &all, &facts), Ok((vec![note, free], sats)));
        // As input 0 it may wait, like a received coin.
        let first = LastInput::for_test(paid, false);
        let taken = vec![paid, note, free];
        assert_eq!(ask(first, &all, &facts), Ok((taken, 0)));
        // Whose it is has to be known.
        let missing = split_outpoint(&paid.outpoint).0;
        assert_eq!(
            ask(newest, &all, &nothing_waits()),
            Err(BuildError::MissingTransaction(missing))
        );
        let to = p2wpkh(9);
        let join = join_before_end(newest, &all, to, rate(2), LOCK_TIME, &nothing_waits());
        assert_eq!(join, Err(BuildError::MissingTransaction(missing)));
    }

    // Nor is it joined, or a reason to join: 998 others, the newest and 5 of these.
    let row = serde_json::json!({"coins": [[1_000, 1_000]]});
    let mut coins = many(&row, "coins", MAILBOX);
    let mut known = HashMap::new();
    for coin in &mut coins[..5] {
        (coin.place, coin.confirmed) = (NOTE_CHAIN, false);
        made_by(coin, false, &mut known);
    }
    coins.push(note);
    let join = |coins: &[Coin]| {
        let find = |id: &Txid| known.get(id);
        let facts = facts(&find);
        join_before_end(newest, coins, p2wpkh(9), rate(1), LOCK_TIME, &facts).unwrap()
    };
    let moves = join(&coins);
    assert_eq!((moves.next, moves.stays), (None, 5_000));
    let more = serde_json::json!({"coins": [[1_010, 1_000]]});
    coins.extend(&many(&more, "coins", MAILBOX)[1_000..]);
    let moves = join(&coins);
    let joined = moves.next.unwrap();
    assert_eq!((joined.inputs().len(), moves.stays), (1_000, 5_000));
    assert!(joined.inputs().iter().all(|c| c.confirmed));
}

/// The warning is there for a replacement as well.
#[test]
fn a_replacement_says_that_its_coin_waits_on_others() {
    for own in [false, true] {
        let mut known = HashMap::new();
        let mut paid = coin(1, 9_000, 0, 1);
        paid.confirmed = false;
        made_by(&mut paid, own, &mut known);
        let hi = super::output::data_script(b"Hi").unwrap();
        let outputs = [(8_000, script_at(1, 0)), (0, hi)];
        let step = super::chain_tests::raw_tx(&[(paid.outpoint, 0)], &outputs);
        let step = ParsedTx::parse(&step).unwrap();
        let find = |id: &Txid| known.get(id);
        let first = replacement_input(&step, &[paid], Cards::Next(0), &facts(&find)).unwrap();
        assert_eq!((first.continues(), first.waits_on_others()), (false, !own));
    }
}

/// An end starts from a mailbox rather than from a coin that waits on somebody else.
#[test]
fn an_end_prefers_a_mailbox_to_a_coin_that_waits_on_others() {
    let mut known = HashMap::new();
    let (mut paid, mut held) = (coin(1, 9_000, 0, 1), coin(2, 700, 0, 2));
    paid.confirmed = false;
    made_by(&mut paid, false, &mut known);
    made_by(&mut held, false, &mut known);
    let ask = |coins: &[Coin]| {
        let find = |id: &Txid| known.get(id);
        let facts = facts(&find);
        let (none, cards) = (OpenChain::None, Cards::Next(1));
        let Ok(EndInput::Use(first)) = end_input(none, coins, cards, rate(1), &facts) else {
            panic!()
        };
        (*first.coin(), first.waits_on_others())
    };
    assert_eq!(ask(&[paid, held]), (held, false));
    assert_eq!(ask(&[paid]), (paid, true));
    held.confirmed = false;
    held.sats = 10_000;
    assert_eq!(ask(&[paid, held]), (paid, true), "both wait: as for a note");
}

/// Coins that wait are not joined, and received ones are no reason to.
#[test]
fn only_coins_in_blocks_are_joined() {
    let row = serde_json::json!({"coins": [[1_100, 1_000]]});
    let mut coins = many(&row, "coins", MAILBOX);
    coins[200..].iter_mut().for_each(|c| c.confirmed = false);
    let last = LastInput::for_test(coins[0], false);
    let join = |coins: &[Coin]| {
        join_before_end(last, coins, p2wpkh(9), rate(1), LOCK_TIME, &nothing_waits()).unwrap()
    };
    let moves = join(&coins);
    assert_eq!((moves.next, moves.stays), (None, 900_000));
    // Own ones will need the room.
    let mut known = HashMap::new();
    for coin in &mut coins[200..] {
        coin.place = NOTE_CHAIN;
        made_by(coin, true, &mut known);
    }
    let find = |id: &Txid| known.get(id);
    let facts = facts(&find);
    let moves = join_before_end(last, &coins, p2wpkh(9), rate(1), LOCK_TIME, &facts).unwrap();
    assert_eq!(moves.next.unwrap().inputs().len(), 200);
    let ended = end(last, &coins, vec![], p2wpkh(2), rate(1), LOCK_TIME, &facts);
    assert_eq!(ended, Err(BuildError::JoinFirst));
}

/// The emptying step takes only coins that are in blocks (4.6).
#[test]
fn a_mailbox_coin_that_waits_stays() {
    let mut coins = [coin(1, 9_000, 0, 2), coin(2, 8_000, 0, 0)];
    coins[0].confirmed = false;
    let paid_in = paid_in_by(&mut coins);
    let moves = ask_to_empty(&coins, &paid_in, 2).unwrap();
    assert_eq!(moves.next.unwrap().inputs(), &coins[1..]);
    assert_eq!((moves.then, moves.stays), (0, 9_000));
    // With nothing else there is no step, and a note is not sent to one.
    let moves = ask_to_empty(&coins[..1], &paid_in, 2).unwrap();
    assert_eq!((moves.next, moves.stays), (None, 9_000));
    let find = |id: &Txid| paid_in.get(id);
    let (none, cards) = (OpenChain::None, Cards::Next(1));
    let note = note_input(none, &coins[..1], cards, rate(2), &facts(&find));
    assert_eq!(note, Ok(NoteInput::AddMoneyFirst));
}

/// 4.6: what a moving transaction leaves pays for itself and is at least 294 sats.
#[test]
fn nothing_is_moved_that_does_not_pay_for_itself_afterwards() {
    // One input and one output have 110 vB, and a further input costs 68.
    for (sats, fee_rate, moves) in [
        (550 + 340, 5, false),
        (550 + 341, 5, true),
        (220 + 293, 2, false),
        (220 + 294, 2, true),
    ] {
        let mut coins = [coin(1, sats, 0, 2)];
        let paid_in = paid_in_by(&mut coins);
        let step = ask_to_empty(&coins, &paid_in, fee_rate).unwrap();
        assert_eq!(step.next.is_some(), moves, "{sats}");
        assert_eq!(step.stays, if moves { 0 } else { sats });
    }
    // The same for a join of 1,000 coins: 68,044 vB. One sat more in one of them does.
    let row = serde_json::json!({"coins": [[1_001, 1_225]]});
    let mut coins = many(&row, "coins", MAILBOX);
    coins[0].sats = 18 * 68_044 + 1_224 - 999 * 1_225;
    let newest = coin(0xaa, 50_000, 1, 5);
    coins.push(newest);
    let first = LastInput::for_test(newest, true);
    let join = |coins: &[Coin]| {
        join_before_end(
            first,
            coins,
            p2wpkh(9),
            rate(18),
            LOCK_TIME,
            &nothing_waits(),
        )
    };
    assert_eq!(join(&coins).unwrap().next, None);
    coins[0].sats += 1;
    let tx = join(&coins).unwrap().next.unwrap();
    assert_eq!(tx.change().unwrap().value, 1_225);
}

/// "No open chain" is not believed before mailbox coins are moved.
#[test]
fn a_mailbox_is_not_emptied_over_an_open_chain() {
    // Another wallet with the same phrase wrote, with its change on a mailbox.
    let top_up = super::chain_tests::raw_tx(&[([1; 36], 0)], &[(20_000, script_at(0, 1))]);
    let top_up = ParsedTx::parse(&top_up).unwrap();
    let hi = super::output::data_script(b"Hi").unwrap();
    let spent = top_up.outpoint(0).unwrap();
    let step = [(9_000, script_at(0, 2)), (0, hi)];
    let step = ParsedTx::parse(&super::chain_tests::raw_tx(&[(spent, 0)], &step)).unwrap();
    let newest = Coin {
        outpoint: step.outpoint(0).unwrap(),
        ..coin(0, 9_000, 0, 2)
    };
    // 1,000 larger ones, so that it goes only with the second transaction.
    let row = serde_json::json!({"coins": [[1_000, 10_000]]});
    let mut coins = many(&row, "coins", MAILBOX);
    let mut known = paid_in_by(&mut coins);
    known.insert(top_up.txid(), top_up);
    coins.push(newest);
    let ask = |known: &HashMap<Txid, ParsedTx>, sats| {
        let find = |id: &Txid| known.get(id);
        let (none, cards, facts) = (OpenChain::None, Cards::Next(1), facts(&find));
        let to = p2wpkh(9);
        let step = empty_mailboxes(none, &coins, cards, to, rate(sats), LOCK_TIME, &facts);
        let note = note_input(none, &coins, cards, rate(sats), &facts);
        (step.map(|m| (m.then, m.stays)), note)
    };
    let missing = BuildError::MissingTransaction(step.txid());
    assert_eq!(ask(&known, 2), (Err(missing), Err(missing)));
    known.insert(step.txid(), step);
    let open = BuildError::ChainIsOpen(newest.outpoint);
    assert_eq!(ask(&known, 2), (Err(open), Err(open)));
    // A coin that is not moved is not asked for.
    let stays = Ok((0, 9_000));
    assert_eq!(ask(&known, 140), (stays, Ok(NoteInput::EmptyMailboxFirst)));
}

/// The chain's newest coin can lie on a mailbox. Nothing moves it without a record.
#[test]
fn the_newest_coin_is_not_moved_with_a_mailbox() {
    let coins = [
        coin(1, 9_000, 0, 0),
        coin(2, 8_000, 0, 2),
        coin(3, 7_000, 0, 1),
    ];
    let ask = |chain, sats| {
        let cards = Cards::Next(1);
        let (to, facts) = (p2wpkh(9), facts(&|_| None));
        empty_mailboxes(chain, &coins, cards, to, rate(sats), LOCK_TIME, &facts)
    };
    let at = |i: usize| OpenChain::At(coins[i].outpoint);
    for i in [0, 1] {
        let refused = Err(BuildError::NewestCoin(coins[i].outpoint));
        assert_eq!(ask(at(i), 2), refused);
        // Nothing is moved at this rate, so nothing is in the way.
        let moves = ask(at(i), 1_000).unwrap();
        assert_eq!((moves.next, moves.stays), (None, 17_000));
    }
    let moves = ask(at(2), 2).unwrap();
    assert_eq!(moves.next.unwrap().inputs(), &coins[..2]);
    // Too small to be moved itself, it still stops the others (4.6).
    let small = [coin(4, 100, 0, 0), coins[1]];
    let at = OpenChain::At(small[0].outpoint);
    let (to, facts) = (p2wpkh(9), facts(&|_| None));
    let refused = empty_mailboxes(at, &small, Cards::Next(1), to, rate(2), LOCK_TIME, &facts);
    assert_eq!(refused, Err(BuildError::NewestCoin(small[0].outpoint)));
    let unknown = ask(OpenChain::At([5; 36]), 2);
    assert_eq!(unknown, Err(BuildError::UnknownCoin));
}

/// Thousands of small coins on a mailbox: the choice for a note still has an answer.
#[test]
fn a_flooded_mailbox_stops_no_choice() {
    let row = serde_json::json!({"coins": [[2_500, 294]]});
    let mut coins = many(&row, "coins", MAILBOX);
    let made_by = paid_in_by(&mut coins);
    let find = |id: &Txid| made_by.get(id);
    let ask = |sats| {
        let (none, cards) = (OpenChain::None, Cards::Next(1));
        words(note_input(none, &coins, cards, rate(sats), &facts(&find))).0
    };
    assert_eq!(ask(2), "empty-the-mailbox-first");
    assert_eq!(ask(5), "add-money-first");
}

/// After card 255 no step empties the mailboxes: their coins leave with an end (4.6).
#[test]
fn after_the_last_card_mailbox_coins_leave_only_with_the_end() {
    let raw = super::chain_tests::raw_tx(&[([1; 36], 0)], &[(9_000, script_at(0, 2))]);
    let made_by = ParsedTx::parse(&raw).unwrap();
    let held = Coin {
        outpoint: made_by.outpoint(0).unwrap(),
        ..coin(0, 9_000, 0, 2)
    };
    let find = |_: &Txid| Some(&made_by);
    let (none, facts) = (OpenChain::None, facts(&find));
    for (cards, moves) in [(Cards::Next(255), true), (Cards::AllMade, false)] {
        let step =
            empty_mailboxes(none, &[held], cards, p2wpkh(9), rate(1), LOCK_TIME, &facts).unwrap();
        assert_eq!(step.next.is_some(), moves);
        let note = note_input(none, &[held], cards, rate(1), &facts);
        let want = if moves {
            NoteInput::EmptyMailboxFirst
        } else {
            NoteInput::AddMoneyFirst
        };
        assert_eq!(note, Ok(want));
        let end = end_input(none, &[held], cards, rate(1), &facts);
        assert_eq!(end, Ok(EndInput::Use(LastInput::for_test(held, false))));
    }
}

/// A higher fee for coins that moved: just these coins, in the same order, to the same
/// address. Not for the newest coin of a chain, and not if nothing of worth is left.
#[test]
fn coins_that_moved_can_move_again_with_a_higher_fee() {
    let place = Place { chain: 1, index: 4 };
    let mut coins = vec![coin(1, 40_000, 0, 2), coin(2, 50_000, 0, 3), coin(3, 60_000, 1, 4)];
    let mut known = paid_in_by(&mut coins);
    let find = |id: &Txid| known.get(id);
    let again = |chain, coins: &[Coin], sats| move_again(chain, coins, p2wpkh(9), rate(sats), LOCK_TIME, &facts(&find));
    // The order is that of the old one, not that of the amounts.
    for chain in [OpenChain::None, OpenChain::At([7; 36])] {
        let tx = again(chain, &coins, 5).unwrap();
        assert_eq!(tx.inputs(), coins);
        assert_eq!(tx.transaction().outputs, [pay(p2wpkh(9), 150_000 - tx.fee())]);
        assert_eq!(tx.fee(), 5 * tx.vsize());
        finish(&tx, rate(5));
    }
    let newest = coins[2].outpoint;
    let why = again(OpenChain::At(newest), &coins, 5).unwrap_err();
    assert_eq!(why, BuildError::NewestCoin(newest));
    // 246 vB, and what is left has to pay for the 68 vB of its own input.
    assert!(again(OpenChain::None, &coins, 150_000 / (246 + 68)).is_ok());
    let why = again(OpenChain::None, &coins, 150_000 / (246 + 68) + 1).unwrap_err();
    assert_eq!(why, BuildError::NotEnoughMoney);

    // Somebody says that no chain is open, and one of them is the change of an own step.
    let text = super::output::data_script(b"Hi").unwrap();
    let outputs = [(30_000, script_at(1, 4)), (0, text)];
    let raw = super::chain_tests::raw_tx(&[(coins[0].outpoint, 0)], &outputs);
    let step = ParsedTx::parse(&raw).unwrap();
    let change = Coin { outpoint: step.outpoint(0).unwrap(), sats: 30_000, place, confirmed: true };
    known.insert(step.txid(), step);
    let find = |id: &Txid| known.get(id);
    let why = move_again(OpenChain::None, &[change], p2wpkh(9), rate(5), LOCK_TIME, &facts(&find)).unwrap_err();
    assert_eq!(why, BuildError::ChainIsOpen(change.outpoint));
}
