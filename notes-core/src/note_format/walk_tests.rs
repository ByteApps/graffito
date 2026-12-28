//! 9.2, the forward walk (9.3) and the backward walk (9.4): the vectors, and signed
//! chains made here with fixed keys, told by a source that lies.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::num::NonZeroU32;

use serde_json::Value;

use super::card::Card;
use super::card_record::{in_order, own_card_records, CardRecord, WrittenCards};
use super::card_tests::{a_card, cards_of, check, noise};
use super::chain_tests::raw_tx;
use super::coins::Facts;
use super::contact::{replacement, taken_over, PlacedCard, Replacement, Standing};
use super::hint::*;
use super::output::data_script;
use super::parse::{outpoint, split_outpoint, Outpoint, ParsedTx, Txid};
use super::record::{Trailer, END_RECORD, PAYMENT_RECORD};
use super::signed::*;
use super::tests::{bytes_of, number_of, rows, text_of, vectors};
use super::walk::*;
use crate::address::p2wpkh_script_pubkey;
use crate::keys::hash160;
use crate::tx::{Transaction, TxOut, Utxo};
use crate::wpkh::sign_p2wpkh_input;
use crate::Network;

// --- a source ---

fn id(raw: &[u8]) -> Txid {
    ParsedTx::parse(raw).unwrap().txid()
}

fn a_block(height: u32, confirmations: u32) -> Block {
    Block {
        hash: [height as u8; 32],
        height,
        confirmations: NonZeroU32::new(confirmations).unwrap(),
    }
}

/// What a chain source answers. Every field can be made to lie.
#[derive(Clone, Default)]
pub(super) struct Source {
    raws: BTreeMap<Txid, Vec<u8>>,
    blocks: BTreeMap<Txid, Block>,
    /// Named as spenders of every coin, before the real ones.
    also_named: Vec<Txid>,
    cannot_say_who_spent: bool,
    /// The question, counted from 0, that gets no answer.
    silent_at: Option<usize>,
    asked: Cell<usize>,
    /// Whose block was asked for.
    asked_blocks: RefCell<Vec<Txid>>,
}

impl Source {
    /// Knows `raws`; those of `in_blocks` stand in blocks in this order, all settled.
    pub(super) fn of(raws: &[Vec<u8>], in_blocks: &[Vec<u8>]) -> Self {
        let mut source = Source::default();
        source.raws.extend(raws.iter().map(|r| (id(r), r.clone())));
        for (at, raw) in in_blocks.iter().enumerate() {
            source.blocks.insert(id(raw), a_block(at as u32 + 1, 1_000));
        }
        source
    }

    fn all_in_blocks(raws: &[Vec<u8>]) -> Self {
        Self::of(raws, raws)
    }

    fn is_silent(&self) -> bool {
        let at = self.asked.replace(self.asked.get() + 1);
        assert!(at < 5_000, "a walk without an end");
        self.silent_at == Some(at)
    }

    fn spenders(&self, coin: &Outpoint) -> Vec<Txid> {
        let spends = |raw: &Vec<u8>| {
            let tx = ParsedTx::parse(raw).unwrap();
            tx.inputs().iter().any(|i| i.spends == *coin)
        };
        let real = self.raws.iter().filter(|(_, raw)| spends(raw));
        let real = real.map(|(id, _)| *id);
        self.also_named.iter().copied().chain(real).collect()
    }

    fn give(&self, txid: &Txid) -> Fetched<'_> {
        match self.raws.get(txid) {
            _ if self.is_silent() => Fetched::NoAnswer,
            Some(raw) => Fetched::Raw(raw),
            None => Fetched::NotThere,
        }
    }

    fn tell(&self, mut next: Next) -> Checked {
        loop {
            next = match next {
                Next::Done(checked) => return checked,
                Next::Transaction(ask) => {
                    let answer = self.give(&ask.txid().clone());
                    ask.answer(answer)
                }
                Next::Spenders(ask) => {
                    let named = self.spenders(ask.coin());
                    ask.answer(if self.is_silent() || self.cannot_say_who_spent {
                        Spenders::NoAnswer
                    } else {
                        Spenders::Named(&named)
                    })
                }
                Next::Block(ask) => {
                    self.asked_blocks.borrow_mut().push(*ask.txid());
                    let answer = match self.blocks.get(ask.txid()) {
                        _ if self.is_silent() => InBlock::NoAnswer,
                        Some(block) => InBlock::Yes(*block),
                        None => InBlock::No,
                    };
                    ask.answer(answer)
                }
            }
        }
    }

    pub(super) fn walk(&self, held: &PlacedCard, to: &Txid) -> Checked {
        self.go_on(held, to, None)
    }

    fn go_on(&self, held: &PlacedCard, to: &Txid, saved: Option<Saved>) -> Checked {
        self.tell(forward(here(), held, to, saved))
    }

    fn tell_back(&self, mut next: Back) -> Hint {
        loop {
            next = match next {
                Back::Done(hint) => return hint,
                Back::Transaction(ask) => {
                    let answer = self.give(&ask.txid());
                    ask.answer(answer)
                }
            }
        }
    }

    pub(super) fn back(&self, note: &ParsedTx) -> Hint {
        self.tell_back(backward(note, Network::Regtest))
    }
}

fn here() -> ChainSource {
    ChainSource::named("a node, regtest")
}

pub(super) fn word(end: WalkEnd) -> &'static str {
    match end {
        WalkEnd::Proven(_) => "proven",
        WalkEnd::WaitingForConfirmation => "waiting-for-confirmation",
        WalkEnd::NotChecked => "not-checked",
        WalkEnd::NotProven | WalkEnd::SourceContradictsItself => "not-proven",
        WalkEnd::ChainBroken => "chain-broken",
        WalkEnd::ChainEnded => "chain-ended",
    }
}

// --- signed chains ---

/// A coin that a fixed key can spend.
#[derive(Clone, Copy)]
struct Coin {
    at: Outpoint,
    sats: u64,
    key: u8,
}

fn script(key: u8) -> Vec<u8> {
    let public = k256::ecdsa::SigningKey::from_slice(&[key; 32]).unwrap();
    let public = public.verifying_key().to_sec1_point(true);
    p2wpkh_script_pubkey(&hash160(public.as_bytes()))
}

/// The output `vout` of a transaction, which pays `key`.
fn coin(raw: &[u8], vout: usize, key: u8) -> Coin {
    let tx = ParsedTx::parse(raw).unwrap();
    assert_eq!(tx.outputs()[vout].script_pubkey, script(key));
    Coin {
        at: tx.outpoint(vout).unwrap(),
        sats: tx.outputs()[vout].value,
        key,
    }
}

/// Every input signed by its key, by the signer of the app.
fn signed(coins: &[Coin], outputs: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let input = |c: &Coin| Utxo {
        txid: c.at[..32].try_into().unwrap(),
        vout: u32::from_le_bytes(c.at[32..].try_into().unwrap()),
        value: c.sats,
    };
    let output = |(value, script): &(u64, Vec<u8>)| TxOut {
        value: *value,
        script_pubkey: script.clone(),
    };
    let mut tx = Transaction {
        version: 2,
        lock_time: 0,
        inputs: coins.iter().map(input).collect(),
        outputs: outputs.iter().map(output).collect(),
        witnesses: Vec::new(),
    };
    let sign = |(i, c): (usize, &Coin)| sign_p2wpkh_input(&tx, i, &[c.key; 32]).unwrap();
    let witnesses = coins.iter().enumerate().map(sign).collect();
    tx.witnesses = witnesses;
    tx.serialize_segwit()
}

fn data(payload: &[u8]) -> (u64, Vec<u8>) {
    (0, data_script(payload).unwrap())
}

/// The next step after `before`, whose change is output 0: a note with its change there.
fn note(before: &[u8], text: &str) -> Vec<u8> {
    signed(
        &[coin(before, 0, 1)],
        &[(9_000, script(1)), data(text.as_bytes())],
    )
}

/// A coin from nowhere.
fn top_up(salt: u8, key: u8) -> Vec<u8> {
    raw_tx(&[([salt; 36], 0)], &[(10_000, script(key))])
}

fn the_card() -> Card {
    a_card(0, "Ana", false).card().clone()
}

/// The transaction with the hash of a card, and the card with its place.
fn carrier_of(before: &[u8], card: Card) -> (Vec<u8>, PlacedCard) {
    let from = coin(before, 0, 1);
    let hash = Trailer::CardHash(card.hash(&from.at)).to_bytes();
    let raw = signed(&[from], &[(9_500, script(1)), data(&hash)]);
    let held = PlacedCard {
        card,
        origin: from.at,
        carrier: id(&raw),
    };
    (raw, held)
}

/// A top-up, the card of a contact, and `notes` notes behind it.
fn a_chain(notes: usize) -> (Vec<Vec<u8>>, PlacedCard) {
    let funding = top_up(1, 1);
    let (carrier, held) = carrier_of(&funding, the_card());
    let mut chain = vec![funding, carrier];
    for n in 0..notes {
        chain.push(note(chain.last().unwrap(), &format!("note {n}")));
    }
    (chain, held)
}

fn last(chain: &[Vec<u8>]) -> Txid {
    id(chain.last().unwrap())
}

/// With `more` transactions behind the chain, all in blocks.
fn with(chain: &[Vec<u8>], more: &[&Vec<u8>]) -> Source {
    let all: Vec<_> = chain.iter().chain(more.iter().copied()).cloned().collect();
    Source::all_in_blocks(&all)
}

// --- vectors ---

/// The transactions of the group `chain` by a short name. Its rows say what they are
/// about in words; the tables below say it in transactions, as `check.py` does.
struct Named(BTreeMap<&'static str, Vec<u8>>);

impl Named {
    fn new(all: &Value) -> Self {
        let chain = &all["chain"]["transactions"];
        let names = [
            ("funding", "funding"),
            ("t0", "t0 card hash"),
            ("t1", "t1 public note"),
            ("t2", "t2 payment"),
            ("t3", "t3 private note"),
            ("t4", "t4 end"),
            ("end2", "t4 end, then another data output"),
            ("unknown", "t2 of an unknown kind"),
            ("plain", "another wallet pays B, no data"),
            ("after_plain", "B after that"),
            ("other", "another wallet pays B, memo between the outputs"),
            ("after_other", "B after this memo"),
            ("swap", "another wallet pays B, memo last"),
            ("after_swap", "B after the memo in last place"),
            ("binary", "another wallet pays B, memo of bytes last"),
            ("after_binary", "B after the memo of bytes"),
            ("invented", "invented step after t0"),
            ("to_self", "t1 change paid to A itself, no data"),
            ("restart", "A writes after that"),
            ("copied", "card hash copied"),
            ("b_card", "B gives its change to A"),
            ("a_direct", "A writes with that coin at once"),
            ("a_self", "A pays that coin to itself"),
            ("a_clean", "A writes after paying itself"),
            ("a_second", "A writes with that coin as second input"),
            ("b_box", "B gives its change to A's mailbox"),
            ("b_note", "B writes to A"),
            (
                "a_box",
                "A writes with the coin of B's note, which 4.6 forbids",
            ),
            ("b_received", "B continues from a received output"),
            ("t2c", "t2 card 1, kind 03"),
            ("t3c", "t3 after card 1"),
            ("changed", "outputs changed after signing"),
            ("other_key", "signed by another key"),
            ("fake_break", "made-up spend without data"),
            ("fake_t0", "t0 without a signature"),
            ("second_input", "change spent as second input"),
            ("second_signed", "the same, signed"),
            ("after_end", "spends an output of the end"),
            ("none", "signed with SIGHASH_NONE"),
            ("relabelled", "last signature byte changed"),
        ];
        assert_eq!(chain.as_object().unwrap().len(), names.len());
        let mut named: BTreeMap<_, _> = names.map(|(n, name)| (n, bytes_of(chain, name))).into();
        let b_fund = bytes_of(&all["two_open_chains"]["transactions"], "b_fund");
        named.insert("b_fund", b_fund);
        Named(named)
    }

    fn get(&self, name: &str) -> &Vec<u8> {
        &self.0[name]
    }

    /// Those of a list of names with a space between them.
    fn list(&self, names: &str) -> Vec<Vec<u8>> {
        names.split(' ').map(|n| self.get(n).clone()).collect()
    }
}

/// The card of B in the vectors: another `next` than the one of its phrase, made as the
/// stand-ins for random bytes are.
fn card_of_b() -> Card {
    use sha2::{Digest, Sha256};
    let mut bytes = cards_of(1)
        .card(0, "Bo", false)
        .unwrap()
        .card()
        .as_bytes()
        .to_vec();
    let next = Sha256::digest(b"next card of B\0");
    let name = 1 + "Bo".len();
    let at = bytes.len() - name - next.len();
    bytes[at..at + next.len()].copy_from_slice(&next);
    check(&bytes).unwrap()
}

/// Every row of `chain.walks` and `chain.more_walks`.
#[test]
fn vectors_of_the_forward_walk() {
    let all = vectors();
    let t = Named::new(&all);
    let card_0 = the_card();
    assert_eq!(card_0.as_bytes(), bytes_of(&all["card"], "card"));
    let mut renamed = card_0.as_bytes().to_vec();
    *renamed.last_mut().unwrap() = b'b';
    let renamed = check(&renamed).unwrap();
    let card_1 = a_card(1, "Ana", false).card().clone();
    let origin: Outpoint = bytes_of(&all["chain"], "origin").try_into().unwrap();
    let t1_change = outpoint(&id(t.get("t1")), 1);
    let b_origin = outpoint(&id(t.get("b_fund")), 0);
    let all_five = "funding t0 t1 t2 t3 t4";

    // What the row says, all transactions, how many of them wait (the last ones), the
    // carrier, the target, and the result.
    let ana = |row: &'static str, txs: &'static str, waiting, carrier, to| {
        (row, txs, waiting, &card_0, origin, carrier, to)
    };
    let first = [
        ana("t3, all confirmed", all_five, 0, "t0", "t3"),
        ana("t0 itself", all_five, 0, "t0", "t0"),
        ana("t3 not confirmed", all_five, 2, "t0", "t3"),
        ana("limit of 2 steps", all_five, 0, "t0", "t3"),
        ana("past the end record", all_five, 0, "t0", "funding"),
        ana("t4, the end record", all_five, 0, "t0", "t4"),
        ana(
            "past an end record with another data output behind it",
            "funding t0 t1 t2 t3 end2",
            0,
            "t0",
            "funding",
        ),
        ana(
            "behind a step of an unknown kind",
            "funding t0 t1 unknown",
            0,
            "t0",
            "unknown",
        ),
        ana(
            "payee of another wallet, no data",
            "funding t0 t1 plain after_plain",
            0,
            "t0",
            "after_plain",
        ),
        ana(
            "payee of another wallet, memo between the outputs",
            "funding t0 t1 other after_other",
            0,
            "t0",
            "after_other",
        ),
        ana(
            "payee of another wallet, memo of bytes last",
            "funding t0 t1 binary after_binary",
            0,
            "t0",
            "after_binary",
        ),
        ana(
            "the memo of another wallet, in last place (known limit, 1.3)",
            "funding t0 t1 swap",
            0,
            "t0",
            "swap",
        ),
        ana(
            "the payee behind that memo (known limit, 1.3)",
            "funding t0 t1 swap after_swap",
            0,
            "t0",
            "after_swap",
        ),
        ana(
            "step invented by a server",
            "funding t0 invented",
            0,
            "t0",
            "invented",
        ),
        ana(
            "signed with SIGHASH_NONE",
            "funding t0 none",
            0,
            "t0",
            "none",
        ),
        ana(
            "last signature byte changed",
            "funding t0 relabelled",
            0,
            "t0",
            "relabelled",
        ),
        ana(
            "new chain after a payment to oneself",
            "funding t0 t1 to_self restart",
            0,
            "t0",
            "restart",
        ),
        ana(
            "signed spend as second input, not confirmed",
            "funding t0 second_signed",
            1,
            "t0",
            "t1",
        ),
        ana(
            "another wallet's spend, not confirmed",
            "funding t0 t1 other",
            1,
            "t0",
            "t3",
        ),
        ana(
            "another wallet's spend, not confirmed, beside the confirmed step",
            "funding t0 t1 t2 t3 other",
            1,
            "t0",
            "t3",
        ),
        ana(
            "unsigned spends said to be confirmed, beside the real step",
            "funding t0 second_input fake_break t1",
            0,
            "t0",
            "t1",
        ),
        ana(
            "two signed spends of one change, both said to be confirmed, the step first",
            "funding t0 t1 t2 other",
            0,
            "t0",
            "t2",
        ),
        ana(
            "two signed spends of one change, both said to be confirmed, the break first",
            "funding t0 t1 other t2",
            0,
            "t0",
            "t2",
        ),
        ana(
            "hash record copied into another chain",
            "funding copied",
            0,
            "copied",
            "copied",
        ),
    ];
    let bo = card_of_b();
    let second = [
        ana(
            "card 1 lies on the chain of card 0",
            "funding t0 t1 t2c",
            0,
            "t0",
            "t2c",
        ),
        (
            "from card 1, kind 03",
            "t1 t2c t3c",
            0,
            &card_1,
            t1_change,
            "t2c",
            "t3c",
        ),
        (
            "card 1 with another origin",
            "t1 t2c t3c",
            0,
            &card_1,
            origin,
            "t2c",
            "t3c",
        ),
        (
            "another name in the card",
            all_five,
            0,
            &renamed,
            origin,
            "t0",
            "t3",
        ),
        ana("the carrier is missing", "funding", 0, "t0", "t3"),
        ana(
            "the coin of the carrier is missing",
            "t0 t1 t2 t3 t4",
            0,
            "t0",
            "t3",
        ),
        ana("the spender is missing", "funding t0", 0, "t0", "t3"),
        ana(
            "outputs changed after signing",
            "funding t0 changed",
            0,
            "t0",
            "changed",
        ),
        ana(
            "signed by another key",
            "funding t0 other_key",
            0,
            "t0",
            "other_key",
        ),
        ana(
            "made-up spend without data",
            "funding t0 fake_break",
            0,
            "t0",
            "fake_break",
        ),
        ana(
            "t0 without a signature",
            "funding fake_t0",
            0,
            "fake_t0",
            "fake_t0",
        ),
        ana(
            "change spent as second input, not signed",
            "funding t0 second_input",
            0,
            "t0",
            "second_input",
        ),
        ana(
            "change spent as second input, signed",
            "funding t0 second_signed",
            0,
            "t0",
            "second_signed",
        ),
        (
            "carrier is no step",
            "t1 other",
            0,
            &card_0,
            t1_change,
            "other",
            "other",
        ),
        (
            "from B's card: A's note on B's change, if A breaks the writer's rule",
            "b_fund b_card a_direct",
            0,
            &bo,
            b_origin,
            "b_card",
            "a_direct",
        ),
        (
            "from B's card: A paid that coin to itself first",
            "b_fund b_card a_self a_clean",
            0,
            &bo,
            b_origin,
            "b_card",
            "a_clean",
        ),
        (
            "from B's card: A took that coin as second input",
            "funding b_fund b_card a_second",
            0,
            &bo,
            b_origin,
            "b_card",
            "a_second",
        ),
        (
            "from B's card: A's note on the coin of B's note, which 4.6 forbids",
            "b_fund b_note a_box",
            0,
            &bo,
            b_origin,
            "b_note",
            "a_box",
        ),
    ];
    let mut contradictions = 0;
    for (group, table) in [("walks", &first[..]), ("more_walks", &second[..])] {
        let group = rows(&all["chain"], group);
        assert_eq!(group.len(), table.len());
        for (row, (what, txs, waiting, card, origin, carrier, to)) in group.iter().zip(table) {
            assert_eq!(text_of(row, "what"), *what);
            let raws = t.list(txs);
            let source = Source::of(&raws, &raws[..raws.len() - waiting]);
            let held = PlacedCard {
                card: (*card).clone(),
                origin: *origin,
                carrier: id(t.get(carrier)),
            };
            let steps = if *what == "limit of 2 steps" {
                2
            } else {
                STEPS
            };
            let to = id(t.get(to));
            let checked = source.tell(forward_within(steps, here(), &held, &to, None));
            assert_eq!(word(checked.end()), text_of(row, "verdict"), "{what}");
            let both = what.starts_with("two signed spends");
            let end = checked.end() == WalkEnd::SourceContradictsItself;
            assert_eq!(end, both, "{what}");
            contradictions += usize::from(end);
        }
    }
    assert_eq!(contradictions, 2);
}

/// A step whose payload is too long to be read passes the chain on, and one that can be
/// read and is not text does not.
#[test]
fn vectors_of_the_walk_over_an_oversized_step() {
    let all = vectors();
    let t = Named::new(&all);
    let held = PlacedCard {
        card: the_card(),
        origin: bytes_of(&all["chain"], "origin").try_into().unwrap(),
        carrier: id(t.get("t0")),
    };
    let mut seen = Vec::new();
    for row in rows(&all, "oversized_step") {
        let fill = bytes_of(row, "fill").repeat(number_of(row, "fill_count"));
        let long = [bytes_of(row, "raw_start"), fill, bytes_of(row, "raw_end")].concat();
        let mut raws = t.list("funding t0 t1");
        raws.extend([long, bytes_of(row, "next_transaction")]);
        let checked = Source::all_in_blocks(&raws).walk(&held, &last(&raws));
        assert_eq!(
            word(checked.end()),
            text_of(row, "walk_to_the_next_transaction")
        );
        seen.push(word(checked.end()));
    }
    assert_eq!(seen, ["proven", "chain-broken"]);
}

#[test]
fn vectors_of_the_backward_walk() {
    let all = vectors();
    let t = Named::new(&all);
    let table = [
        ("from t3", "funding t0 t1 t2 t3 t4", "t3"),
        ("from t3, 2 steps", "funding t0 t1 t2 t3 t4", "t3"),
        (
            "A's note on B's change, if A breaks the writer's rule",
            "b_fund b_card a_direct",
            "a_direct",
        ),
        (
            "A paid that coin to itself first",
            "b_fund b_card a_self a_clean",
            "a_clean",
        ),
        (
            "A's note on the coin of B's note, which 4.6 forbids",
            "b_fund b_note a_box",
            "a_box",
        ),
        (
            "spends an output of the end",
            "funding t0 t1 t2 t3 t4 after_end",
            "after_end",
        ),
        ("previous transaction missing", "t1", "t1"),
        (
            "B's note on a received output",
            "funding t0 t1 b_received",
            "b_received",
        ),
    ];
    let group = rows(&all["chain"], "backward");
    assert_eq!(group.len(), table.len());
    for (row, (what, txs, from)) in group.iter().zip(table) {
        assert_eq!(text_of(row, "what"), what);
        let steps = if what == "from t3, 2 steps" { 2 } else { 50 };
        let from = ParsedTx::parse(t.get(from)).unwrap();
        let source = Source::of(&t.list(txs), &[]);
        let hint = source.tell_back(backward_within(steps, &from, Network::Regtest));
        let (result, card) = match &hint {
            Hint::Found(found) => ("found", Some(hex::encode(found.carrier()))),
            Hint::StartOfChain => ("start-of-chain", None),
            Hint::NotChecked => ("not-checked", None),
        };
        assert_eq!(result, text_of(row, "result"), "{what}");
        assert_eq!(card.as_deref(), row["card_txid"].as_str(), "{what}");
    }
}

// --- 9.2 ---

/// A transaction with this witness at input `at`; everything else stays.
fn with_witness(raw: &[u8], at: usize, witness: &[Vec<u8>]) -> Vec<u8> {
    let tx = ParsedTx::parse(raw).unwrap();
    let inputs: Vec<_> = tx.inputs().iter().map(|i| (i.spends, i.sequence)).collect();
    let outputs = tx.outputs().iter();
    let outputs: Vec<_> = outputs
        .map(|o| (o.value, o.script_pubkey.clone()))
        .collect();
    let mut out = raw_tx(&inputs, &outputs);
    // Behind the outputs: no witness for each input, and the lock time.
    out.truncate(out.len() - inputs.len() - 4);
    for (i, input) in tx.inputs().iter().enumerate() {
        let parts = if i == at { witness } else { &input.witness };
        out.push(parts.len() as u8);
        for part in parts {
            out.push(part.len() as u8);
            out.extend_from_slice(part);
        }
    }
    out.extend_from_slice(&tx.lock_time().to_le_bytes());
    assert_eq!(id(&out), tx.txid());
    out
}

fn witness(raw: &[u8], at: usize) -> Vec<Vec<u8>> {
    ParsedTx::parse(raw).unwrap().inputs()[at].witness.clone()
}

#[test]
fn a_transaction_is_signed_or_refused() {
    let funding = top_up(1, 1);
    let before = ParsedTx::parse(&funding).unwrap();
    let raw = note(&funding, "Hi");
    let asked = id(&raw);
    let check = |raw: &[u8]| Signed::check(&asked, raw, 0, &before);
    let good = check(&raw).unwrap();
    assert_eq!(
        (good.input(), good.spends()),
        (0, &before.outpoint(0).unwrap())
    );
    assert_eq!(good.tx().txid(), asked);

    // Another transaction than the one asked for, and bytes that are none.
    let other = Err(NotSigned::OtherTransaction);
    assert_eq!(Signed::check(&[7; 32], &raw, 0, &before), other);
    assert_eq!(check(&note(&funding, "Ho")), other);
    assert_eq!(check(&raw[..raw.len() - 1]), other);
    assert_eq!(check(&[]), other);
    assert_eq!(
        Signed::check(&asked, &raw, 1, &before),
        Err(NotSigned::NoSuchInput)
    );

    // The same coin with another amount or script has another id, so it is another coin.
    let richer = raw_tx(&[([1; 36], 0)], &[(10_001, script(1))]);
    let richer = ParsedTx::parse(&richer).unwrap();
    assert_eq!(
        Signed::check(&asked, &raw, 0, &richer),
        Err(NotSigned::OtherCoin)
    );
    // Signed for another amount than the coin has.
    let mut wrong = coin(&funding, 0, 1);
    wrong.sats += 1;
    let wrong = signed(&[wrong], &[(9_000, script(1)), data(b"Hi")]);
    assert_eq!(id(&wrong), asked);
    assert_eq!(check(&wrong), Err(NotSigned::Signature));

    let [sig, key] = <[Vec<u8>; 2]>::try_from(witness(&raw, 0)).unwrap();
    let try_witness = |parts: &[Vec<u8>]| check(&with_witness(&raw, 0, parts));
    assert!(try_witness(&[sig.clone(), key.clone()]).is_ok());
    let three = [sig.clone(), key.clone(), vec![]];
    for parts in [&[][..], &three[..1], &three] {
        assert_eq!(try_witness(parts), Err(NotSigned::Witness));
    }
    // Any other last byte.
    for last in (0..=u8::MAX).filter(|b| *b != 1) {
        let mut sig = sig.clone();
        *sig.last_mut().unwrap() = last;
        let got = try_witness(&[sig, key.clone()]);
        assert_eq!(got, Err(NotSigned::SighashType), "{last}");
    }
    assert_eq!(
        try_witness(&[vec![], key.clone()]),
        Err(NotSigned::SighashType)
    );
    // A bit in every byte.
    for at in 0..sig.len() - 1 {
        let mut bent = sig.clone();
        bent[at] ^= 1;
        let got = try_witness(&[bent, key.clone()]);
        assert_eq!(got, Err(NotSigned::Signature), "{at}");
    }
    for at in 0..key.len() {
        let mut bent = key.clone();
        bent[at] ^= 1;
        assert_eq!(
            try_witness(&[sig.clone(), bent]),
            Err(NotSigned::Key),
            "{at}"
        );
    }
    // A right signature of another key.
    let theirs = signed(
        &[Coin {
            key: 2,
            ..coin(&funding, 0, 1)
        }],
        &[(9_000, script(1)), data(b"Hi")],
    );
    assert_eq!(check(&theirs), Err(NotSigned::Key));
    let [theirs, _] = <[Vec<u8>; 2]>::try_from(witness(&theirs, 0)).unwrap();
    assert_eq!(try_witness(&[theirs, key]), Err(NotSigned::Signature));
}

/// The hash of the key is in the script, but no node reads such a key, or the coin is
/// not P2WPKH.
#[test]
fn other_keys_and_other_coins_are_refused() {
    let secret = k256::ecdsa::SigningKey::from_slice(&[1; 32]).unwrap();
    let whole = secret.verifying_key().to_sec1_point(false);
    let short = secret.verifying_key().to_sec1_point(true);
    let mut only_x = short.as_bytes().to_vec();
    only_x[0] = 5;
    for key in [whole.as_bytes().to_vec(), only_x] {
        let funding = raw_tx(
            &[([1; 36], 0)],
            &[(10_000, p2wpkh_script_pubkey(&hash160(&key)))],
        );
        let before = ParsedTx::parse(&funding).unwrap();
        let from = Coin {
            at: before.outpoint(0).unwrap(),
            sats: 10_000,
            key: 1,
        };
        let raw = signed(&[from], &[(9_000, script(1)), data(b"Hi")]);
        let [sig, _] = <[Vec<u8>; 2]>::try_from(witness(&raw, 0)).unwrap();
        let raw = with_witness(&raw, 0, &[sig, key]);
        assert_eq!(
            Signed::check(&id(&raw), &raw, 0, &before),
            Err(NotSigned::Key)
        );
    }
    let hash = hash160(short.as_bytes());
    let p2pkh = crate::wpkh::p2wpkh_script_code(&hash);
    for script in [p2pkh, [&[0x51, 20][..], &hash].concat(), vec![]] {
        let funding = raw_tx(&[([1; 36], 0)], &[(10_000, script)]);
        let before = ParsedTx::parse(&funding).unwrap();
        let from = Coin {
            at: before.outpoint(0).unwrap(),
            sats: 10_000,
            key: 1,
        };
        let raw = signed(&[from], &[(9_000, self::script(1)), data(b"Hi")]);
        assert_eq!(
            Signed::check(&id(&raw), &raw, 0, &before),
            Err(NotSigned::NotP2wpkh)
        );
    }
}

/// The signature does not cover the script of an input, but the id does. Bytes there would
/// make a second transaction that looks signed, without the key.
#[test]
fn a_script_in_the_input_is_refused() {
    let funding = top_up(1, 1);
    let before = ParsedTx::parse(&funding).unwrap();
    let raw = note(&funding, "Hi");
    let at = 4 + 2 + 1 + 36;
    assert_eq!(raw[at], 0);
    let twin = [&raw[..at], &[1, 0x51], &raw[at + 1..]].concat();
    assert_ne!(id(&twin), id(&raw));
    assert_eq!(
        Signed::check(&id(&twin), &twin, 0, &before),
        Err(NotSigned::Witness)
    );
}

fn number(bytes: &[u8]) -> Vec<u8> {
    [&[2, bytes.len() as u8], bytes].concat()
}

fn der(numbers: &[u8]) -> Vec<u8> {
    [&[0x30, numbers.len() as u8], numbers, &[1]].concat()
}

/// Both `s` are taken, since a block can hold either, and only the encoding of BIP-66.
#[test]
fn both_signatures_of_one_note_and_no_other_encoding() {
    let funding = top_up(1, 1);
    let before = ParsedTx::parse(&funding).unwrap();
    let positive = |n: &[u8]| -> Vec<u8> {
        let first = n.iter().position(|b| *b != 0).unwrap();
        let zero = if n[first] & 0x80 != 0 { &[0][..] } else { &[] };
        [zero, &n[first..]].concat()
    };
    let mut lengths = BTreeSet::new();
    for text in 0..40 {
        let raw = note(&funding, &text.to_string());
        let [sig, key] = <[Vec<u8>; 2]>::try_from(witness(&raw, 0)).unwrap();
        let try_it = |sig: Vec<u8>| {
            let raw = with_witness(&raw, 0, &[sig, key.clone()]);
            Signed::check(&id(&raw), &raw, 0, &before).map(|_| ())
        };
        lengths.insert(sig.len());
        let low = k256::ecdsa::Signature::from_der(&sig[..sig.len() - 1]).unwrap();
        let (r, s) = (low.r().to_bytes(), low.s().to_bytes());
        let high = (-*low.s()).to_bytes();
        assert_ne!(s, high);
        let (r, s, high) = (positive(&r), positive(&s), positive(&high));
        let both = |r: &[u8], s: &[u8]| der(&[number(r), number(s)].concat());
        assert_eq!(sig, both(&r, &s), "made again to the byte");
        assert_eq!(try_it(both(&r, &s)), Ok(()));
        assert_eq!(try_it(both(&r, &high)), Ok(()), "the larger s");

        let zero = |n: &[u8]| [&[0], n].concat();
        let bare = |n: &[u8]| n.strip_prefix(&[0]).unwrap_or(n).to_vec();
        let mut wrong = vec![
            both(&zero(&r), &s),
            both(&r, &zero(&s)),
            both(&r, &[]),
            both(&[], &s),
            both(&[0], &s),
            both(&r, &[0]),
            both(&[0; 40], &s),
            both(&r, &[0x7f; 33]),
            // Not below the order of the curve.
            both(&r, &[&[0][..], &[0xff; 32]].concat()),
            der(&number(&r)),
            der(&[number(&r), number(&s), vec![0]].concat()),
            der(&[number(&r), number(&s), number(&s)].concat()),
            der(&[]),
            vec![1],
        ];
        wrong.extend(
            [&r, &s, &high]
                .iter()
                .filter(|n| n[0] == 0)
                .map(|n| match n {
                    n if **n == r => both(&bare(n), &s),
                    n => both(&r, &bare(n)),
                }),
        );
        let mut long_length = both(&r, &s);
        long_length.insert(1, 0x81);
        let mut longer = both(&r, &s);
        longer[1] += 1;
        let mut other_type = both(&r, &s);
        other_type[2] = 3;
        wrong.extend([long_length, longer, other_type]);
        for sig in wrong {
            assert_eq!(
                try_it(sig.clone()),
                Err(NotSigned::Signature),
                "{}",
                hex::encode(sig)
            );
        }
    }
    assert!(lengths.len() > 1, "numbers with and without the zero");
}

/// 9.2 for input `j`: each input stands for itself.
#[test]
fn another_input_is_checked_by_itself() {
    let (one, two) = (top_up(1, 1), top_up(2, 2));
    let befores = [&one, &two].map(|raw| ParsedTx::parse(raw).unwrap());
    let coins = [coin(&one, 0, 1), coin(&two, 0, 2)];
    let raw = signed(&coins, &[(9_000, script(1)), data(b"Hi")]);
    let txid = id(&raw);
    for (j, before) in befores.iter().enumerate() {
        let got = Signed::check_spend(&txid, &raw, &coins[j].at, before).unwrap();
        assert_eq!((got.input(), got.spends()), (j, &coins[j].at));
        assert_eq!(Signed::check(&txid, &raw, j, before), Ok(got));
        let wrong = Signed::check(&txid, &raw, 1 - j, before);
        assert_eq!(wrong, Err(NotSigned::OtherCoin));
        // Without the witness of the other one it is signed here still, and there not.
        let bare = with_witness(&raw, j, &[]);
        assert_eq!(
            Signed::check(&txid, &bare, j, before),
            Err(NotSigned::Witness)
        );
        let there = &befores[1 - j];
        assert!(Signed::check(&txid, &bare, 1 - j, there).is_ok());
    }
    let nowhere = Signed::check_spend(&txid, &raw, &[9; 36], &befores[0]);
    assert_eq!(nowhere, Err(NotSigned::NoSuchInput));
}

// --- 9.3 ---

/// Nothing is proven before the first transaction is that of the card.
#[test]
fn the_walk_starts_at_the_card_and_nowhere_else() {
    let (chain, held) = a_chain(2);
    let source = Source::all_in_blocks(&chain);
    let to = last(&chain);
    assert!(source.walk(&held, &to).end().is_proven());
    let refused = |held: &PlacedCard| {
        let checked = source.walk(held, &to);
        assert_eq!(checked.end(), WalkEnd::NotProven);
        assert!(checked.into_saved().is_none());
    };
    let not = |change: &dyn Fn(&mut PlacedCard)| {
        let mut other = held.clone();
        change(&mut other);
        refused(&other);
    };
    not(&|h| h.origin = [7; 36]);
    not(&|h| h.origin[32] = 1);
    not(&|h| h.card = a_card(0, "Eve", false).card().clone());
    not(&|h| h.card = a_card(0, "Ana", true).card().clone());
    not(&|h| h.card = a_card(1, "Ana", false).card().clone());
    // A later step, the top-up, and a transaction that is not there.
    not(&|h| h.carrier = to);
    not(&|h| h.carrier = id(&chain[0]));
    not(&|h| h.carrier = [7; 32]);

    // The right hash in a transaction that is no step, or where it cannot be read.
    let hash = Trailer::CardHash(held.card.hash(&held.origin)).to_bytes();
    let from = coin(&chain[0], 0, 1);
    for outputs in [
        vec![(9_000, script(1)), data(&hash), (400, script(1))],
        vec![(400, script(2)), (9_000, script(1)), data(&hash)],
        vec![(9_000, script(1)), data(&[&hash[..], &[0]].concat())],
    ] {
        let carrier = signed(&[from], &outputs);
        let mut other = held.clone();
        other.carrier = id(&carrier);
        let source = with(&chain, &[&carrier]);
        assert_eq!(source.walk(&other, &id(&carrier)).end(), WalkEnd::NotProven);
    }
    // The saved part of one card does not serve another one, whatever is the same in it.
    let saved = source.walk(&held, &to).into_saved();
    let mut other = held.clone();
    other.card = a_card(0, "Eve", false).card().clone();
    let checked = source.go_on(&other, &to, saved);
    assert_eq!(checked.end(), WalkEnd::NotProven);
}

/// The carrier has to be signed, and in a block, as every step.
#[test]
fn the_first_transaction_is_signed_and_in_a_block() {
    let (chain, held) = a_chain(1);
    let (first, to) = (id(&chain[1]), last(&chain));
    let good = Source::all_in_blocks(&chain);
    let proven = good.walk(&held, &first);
    assert_eq!(proven.block(), good.blocks.get(&first).copied());
    match proven.end() {
        WalkEnd::Proven(proof) => assert_eq!(*proof.transaction(), first),
        other => panic!("{other:?}"),
    }
    let mut waits = good.clone();
    waits.blocks.remove(&first);
    let mut unsigned = good.clone();
    unsigned.raws.insert(first, with_witness(&chain[1], 0, &[]));
    let mut no_coin = good.clone();
    no_coin.raws.remove(&id(&chain[0]));
    let mut other_coin = good.clone();
    other_coin.raws.insert(id(&chain[0]), top_up(2, 1));
    for (source, end) in [
        (waits, WalkEnd::WaitingForConfirmation),
        (unsigned, WalkEnd::NotProven),
        (no_coin, WalkEnd::NotProven),
        (other_coin, WalkEnd::NotProven),
    ] {
        for to in [first, to] {
            let checked = source.walk(&held, &to);
            assert_eq!(checked.end(), end);
            assert!(checked.block().is_none() && checked.into_saved().is_none());
        }
    }
}

/// What a step may be followed by, in a block and not.
#[test]
fn only_a_signed_spend_in_a_block_says_something() {
    let (chain, held) = a_chain(1);
    let tip = chain.last().unwrap();
    let from = coin(tip, 0, 1);
    let other = top_up(3, 2);
    let theirs = coin(&other, 0, 2);
    let hi = || data(b"Hi");
    let step = signed(&[from], &[(8_000, script(1)), hi()]);
    let on_input_1 = signed(&[theirs, from], &[(8_000, script(1)), hi()]);
    let cases = [
        (step.clone(), "proven"),
        (
            signed(&[from, theirs], &[(8_000, script(1)), hi()]),
            "proven",
        ),
        (
            signed(&[from], &[(8_000, script(1)), data(&PAYMENT_RECORD)]),
            "proven",
        ),
        // Not to be read, and a step still.
        (
            signed(&[from], &[(8_000, script(1)), data(&[0xff, 9, 9])]),
            "proven",
        ),
        // It gives the chain away (1.3), and is a step.
        (signed(&[from], &[(8_000, script(2)), hi()]), "proven"),
        (
            signed(&[from], &[(8_000, script(1)), data(&END_RECORD)]),
            "proven",
        ),
        (signed(&[from], &[(8_000, script(1))]), "chain-broken"),
        (
            signed(&[from], &[(700, script(2)), (8_000, script(1))]),
            "chain-broken",
        ),
        (
            signed(&[from], &[(8_000, script(1)), data(&[0x80])]),
            "chain-broken",
        ),
        (
            signed(&[from], &[(8_000, script(1)), hi(), (700, script(1))]),
            "chain-broken",
        ),
        (on_input_1.clone(), "chain-broken"),
    ];
    for (next, end) in &cases {
        let to = id(next);
        let source = with(&chain, &[&other, next]);
        let checked = source.walk(&held, &to);
        assert_eq!(word(checked.end()), *end);
        assert_eq!(checked.block(), source.blocks.get(&to).copied());
        let steps = 2 + usize::from(*end == "proven");
        let walk = checked.walk();
        assert_eq!(walk.records(&held).unwrap().len(), steps);
        // Not in a block: whatever it is, it waits, and there is no result from it.
        let mut waits = source.clone();
        waits.blocks.remove(&to);
        let checked = waits.walk(&held, &to);
        assert_eq!(checked.end(), WalkEnd::WaitingForConfirmation);
        assert_eq!(checked.block(), None);
        // Not signed at the input that spends the change: as if it had not been named.
        let at = usize::from(*next == on_input_1);
        let mut unsigned = source.clone();
        unsigned.raws.insert(to, with_witness(next, at, &[]));
        assert_eq!(unsigned.walk(&held, &to).end(), WalkEnd::NotProven);
        // Neither changes what the real step says.
        if *next != step {
            for source in [&mut waits, &mut unsigned] {
                source.raws.insert(id(&step), step.clone());
                source.blocks.insert(id(&step), a_block(200, 9));
                assert!(source.walk(&held, &id(&step)).end().is_proven());
            }
        }
    }
    // Behind an end and behind a break there is nothing, whoever names something.
    let end = &cases[5].0;
    let after = signed(&[coin(end, 0, 1)], &[(7_000, script(1)), hi()]);
    let checked = with(&chain, &[end, &after]).walk(&held, &id(&after));
    assert_eq!(checked.end(), WalkEnd::ChainEnded);
    let paid = &cases[6].0;
    let after = signed(&[coin(paid, 0, 1)], &[(7_000, script(1)), hi()]);
    let checked = with(&chain, &[paid, &after]).walk(&held, &id(&after));
    assert_eq!(checked.end(), WalkEnd::ChainBroken);
    assert_eq!(checked.walk().last(), Some(&id(tip)));
}

/// Two signed spends of one change, with none, one and both in blocks.
#[test]
fn two_spends_of_one_coin() {
    let (chain, held) = a_chain(0);
    let tip = chain.last().unwrap();
    let from = coin(tip, 0, 1);
    let step = note(tip, "this one");
    // Several, so that the order of the ids does not matter.
    for n in 0..6 {
        let breaks = signed(&[from], &[(8_000 - n, script(1))]);
        let (step_id, break_id) = (id(&step), id(&breaks));
        let both = with(&chain, &[&step, &breaks]);
        let to_step = |source: &Source| source.walk(&held, &step_id).end();

        let checked = both.walk(&held, &step_id);
        assert_eq!(checked.end(), WalkEnd::SourceContradictsItself);
        assert_eq!(checked.walk().last(), None);
        assert_eq!(taken_over(&held, &checked.walk()), Ok(vec![]));
        assert!(checked.block().is_none() && checked.into_saved().is_none());

        let mut one = both.clone();
        one.blocks.remove(&break_id);
        assert!(to_step(&one).is_proven());
        let mut one = both.clone();
        one.blocks.remove(&step_id);
        assert_eq!(to_step(&one), WalkEnd::ChainBroken);
        one.blocks.remove(&break_id);
        assert_eq!(to_step(&one), WalkEnd::WaitingForConfirmation);
        // One that is not signed is no second one.
        let mut unsigned = both.clone();
        unsigned
            .raws
            .insert(break_id, with_witness(&breaks, 0, &[]));
        assert!(to_step(&unsigned).is_proven());
    }
}

/// The source names one spender many times, and others that are none.
#[test]
fn what_is_named_beside_the_real_spender() {
    let (chain, held) = a_chain(3);
    let to = last(&chain);
    let mut source = Source::all_in_blocks(&chain);
    source.also_named = chain
        .iter()
        .rev()
        .chain(&chain)
        .map(|raw| id(raw))
        .collect();
    source.also_named.push([7; 32]);
    assert!(source.walk(&held, &to).end().is_proven());

    // Up to the limit all are looked at; behind it there is no answer.
    let names = |n: usize| {
        (0..n)
            .map(|i| noise(i as u64, 32).try_into().unwrap())
            .collect()
    };
    source.also_named = names(MAX_SPENDERS - 1);
    assert!(source.walk(&held, &to).end().is_proven());
    source.also_named = names(MAX_SPENDERS);
    let asked = source.asked.replace(0);
    let checked = source.walk(&held, &to);
    assert_eq!(checked.end(), WalkEnd::NotChecked);
    assert!(source.asked.get() < 10 && asked > 3 * MAX_SPENDERS);
    // What was proven before it stays: here the card itself.
    assert_eq!(checked.walk().last(), Some(&held.carrier));
}

/// Each question in turn gets no answer, or a wrong one. The result is never "proven",
/// and what is not answered is "not checked yet".
#[test]
fn an_answer_that_is_missing_or_wrong_proves_nothing() {
    let (chain, held) = a_chain(3);
    let to = last(&chain);
    let good = Source::all_in_blocks(&chain);
    assert!(good.walk(&held, &to).end().is_proven());
    let questions = good.asked.get();
    assert_eq!(questions, 3 + 3 * 3);
    for at in 0..questions {
        let mut silent = good.clone();
        silent.asked.set(0);
        silent.silent_at = Some(at);
        let checked = silent.walk(&held, &to);
        assert_eq!(checked.end(), WalkEnd::NotChecked, "question {at}");
        // And it goes on from what it had.
        let saved = checked.into_saved();
        assert_eq!(saved.is_some(), at > 2);
        assert!(good.go_on(&held, &to, saved).end().is_proven());
    }
    let mut cannot = good.clone();
    cannot.cannot_say_who_spent = true;
    assert_eq!(cannot.walk(&held, &to).end(), WalkEnd::NotChecked);

    for raw in &chain {
        let mut wrong: Vec<Vec<u8>> = chain.iter().filter(|r| *r != raw).cloned().collect();
        wrong.extend([
            vec![],
            raw[..raw.len() / 2].to_vec(),
            [&raw[..], &[0]].concat(),
        ]);
        wrong.extend((0..20).map(|n| noise(n, 300)));
        for answer in wrong {
            let mut source = good.clone();
            // `spenders` reads the real ones; only the answer is another one.
            let named = id(raw);
            source.raws.remove(&named);
            source.also_named = vec![named];
            let next = forward(here(), &held, &to, None);
            let checked = tell_with(&source, next, &named, &answer);
            assert_eq!(checked.end(), WalkEnd::NotProven);
        }
    }
}

/// As [`Source::tell`], with `answer` for the transaction `wrong`.
fn tell_with(source: &Source, mut next: Next, wrong: &Txid, answer: &[u8]) -> Checked {
    loop {
        next = match next {
            Next::Transaction(ask) if ask.txid() == wrong => ask.answer(Fetched::Raw(answer)),
            Next::Transaction(ask) => {
                let raw = source.raws.get(ask.txid());
                ask.answer(raw.map_or(Fetched::NotThere, |raw| Fetched::Raw(raw)))
            }
            Next::Spenders(ask) => {
                let named = source.spenders(ask.coin());
                ask.answer(Spenders::Named(&named))
            }
            Next::Block(ask) => {
                let block = source.blocks.get(ask.txid());
                ask.answer(block.map_or(InBlock::No, |block| InBlock::Yes(*block)))
            }
            Next::Done(checked) => return checked,
        }
    }
}

/// A step cannot stand in a block before the one it spends from.
#[test]
fn blocks_in_a_wrong_order_are_a_contradiction() {
    let (chain, held) = a_chain(2);
    let to = last(&chain);
    let middle = id(&chain[2]);
    let mut source = Source::all_in_blocks(&chain);
    for (height, hash, fits) in [
        (3, 3, true),
        (4, 4, true),
        (2, 2, true),
        (2, 9, false),
        (1, 1, false),
        (5, 5, false),
    ] {
        let block = Block {
            hash: [hash; 32],
            ..a_block(height, 1_000)
        };
        source.blocks.insert(middle, block);
        let end = source.walk(&held, &to).end();
        match fits {
            true => assert!(end.is_proven(), "{height}"),
            false => assert_eq!(end, WalkEnd::SourceContradictsItself, "{height}"),
        }
    }
}

/// The numbers of 9.3 and 9.4. The tests below count with the constants.
#[test]
fn the_limits_are_those_of_the_format() {
    assert_eq!((STEPS, STEPS_BACK, SETTLED), (200, 50, 6));
}

/// 200 steps in one check, and the rest in the next one.
#[test]
fn a_check_ends_after_200_steps_and_goes_on_later() {
    let (chain, held) = a_chain(STEPS + 1);
    let source = Source::all_in_blocks(&chain);
    let to = last(&chain);
    let before_last = id(&chain[chain.len() - 2]);
    assert!(source.walk(&held, &before_last).end().is_proven());
    let checked = source.walk(&held, &to);
    assert_eq!(
        (checked.end(), checked.block()),
        (WalkEnd::NotChecked, None)
    );
    assert_eq!(checked.walk().last(), Some(&before_last));

    source.asked.set(0);
    let checked = source.go_on(&held, &to, checked.into_saved());
    assert!(checked.end().is_proven());
    assert_eq!(source.asked.get(), 3, "one more step, and nothing again");
    // The walk is the whole one, from the card on.
    let records = checked.walk().records(&held).unwrap();
    assert_eq!(records.len(), STEPS + 2);
    assert_eq!(checked.walk().cards(), [held.card.hash(&held.origin)]);
}

/// A transaction that an earlier check went past is still on the chain, and the walk
/// goes up to it only.
#[test]
fn an_older_note_is_found_in_what_is_saved() {
    let (mut chain, held) = a_chain(2);
    let tip = chain.last().unwrap();
    let next = a_card(1, "Ana", false);
    let (with_card, new) = carrier_of(tip, next.card().clone());
    chain.push(with_card);
    chain.push(note(chain.last().unwrap(), "behind card 1"));
    let source = Source::all_in_blocks(&chain);
    let saved = source.walk(&held, &last(&chain)).into_saved();
    source.asked.set(0);
    for (at, raw) in chain.iter().enumerate().skip(1) {
        let checked = source.go_on(&held, &id(raw), saved.clone());
        assert!(checked.end().is_proven());
        let walk = checked.walk();
        assert_eq!(walk.records(&held).unwrap().len(), at);
        assert_eq!(walk.cards().len(), if at < 4 { 1 } else { 2 });
        if *raw == chain[4] {
            // The walk that ends there is the one that 7.6 asks for.
            assert_eq!(replacement(&held, &new, &walk), Ok(Replacement::Replace));
        }
    }
    assert_eq!(source.asked.get(), 0);
    // The top-up before the card is not on it.
    let checked = source.go_on(&held, &id(&chain[0]), saved);
    assert_eq!(checked.end(), WalkEnd::NotProven);
}

/// The block of the last proven step is asked for again below 6 confirmations.
#[test]
fn what_is_saved_goes_with_its_block() {
    let (chain, held) = a_chain(2);
    let to = last(&chain);
    let mut source = Source::all_in_blocks(&chain);
    let saved = |source: &Source, confirmations| {
        let mut source = source.clone();
        let block = Block {
            confirmations: NonZeroU32::new(confirmations).unwrap(),
            ..source.blocks[&to]
        };
        source.blocks.insert(to, block);
        let checked = source.walk(&held, &to);
        assert_eq!(checked.block(), Some(block));
        checked.into_saved()
    };
    let blocks = |source: &Source| source.asked_blocks.borrow().clone();

    // Settled: nothing is asked again. Not settled: only this block.
    for (confirmations, asked) in [(6, vec![]), (5, vec![to]), (1, vec![to])] {
        let saved = saved(&source, confirmations);
        source.asked.set(0);
        source.asked_blocks.take();
        let checked = source.go_on(&held, &to, saved);
        assert!(checked.end().is_proven());
        assert_eq!(blocks(&source), asked);
        assert_eq!(source.asked.get(), asked.len());
        // The next check knows the newer number.
        let now = if asked.is_empty() { 6 } else { 1_000 };
        assert_eq!(checked.block().unwrap().confirmations.get(), now);
    }
    // No answer about it: the result is not there now, and what is saved stays.
    let mut silent = source.clone();
    silent.asked.set(0);
    silent.silent_at = Some(0);
    let checked = silent.go_on(&held, &to, saved(&source, 5));
    assert_eq!(
        (checked.end(), checked.block()),
        (WalkEnd::NotChecked, None)
    );
    assert_eq!(checked.walk().last(), None);
    assert!(source
        .go_on(&held, &to, checked.into_saved())
        .end()
        .is_proven());

    // The block is gone: from the card again, to what is true now.
    let (short, five) = (saved(&source, 1), saved(&source, 5));
    source.blocks.remove(&to);
    for saved in [short, five] {
        source.asked_blocks.take();
        let checked = source.go_on(&held, &to, saved);
        assert_eq!(checked.end(), WalkEnd::WaitingForConfirmation);
        let first = id(&chain[1]);
        assert_eq!(blocks(&source), [to, first, id(&chain[2]), to]);
        assert_eq!(checked.walk().last(), Some(&id(&chain[2])));
    }
    // In another block, of the same height or another one: the same.
    let source = Source::all_in_blocks(&chain);
    for other in [
        Block {
            hash: [99; 32],
            ..a_block(4, 3)
        },
        Block {
            height: 9,
            ..a_block(4, 3)
        },
    ] {
        let saved = saved(&source, 2);
        let mut moved = source.clone();
        moved.blocks.insert(to, other);
        moved.asked_blocks.take();
        let checked = moved.go_on(&held, &to, saved);
        assert!(checked.end().is_proven());
        assert_eq!(checked.block(), Some(other));
        assert_eq!(blocks(&moved).len(), 1 + 3);
    }
}

/// "Broken" and "ended" are found again in each check, so they go with their block too.
#[test]
fn a_break_goes_with_its_block() {
    let (chain, held) = a_chain(1);
    let tip = chain.last().unwrap();
    let paid = signed(&[coin(tip, 0, 1)], &[(8_000, script(1))]);
    let step = note(tip, "the other one");
    let source = with(&chain, &[&paid]);
    let checked = source.walk(&held, &id(&step));
    assert_eq!(checked.end(), WalkEnd::ChainBroken);
    assert_eq!(checked.block(), Some(source.blocks[&id(&paid)]));
    let saved = checked.into_saved();
    let again = source.go_on(&held, &id(&step), saved.clone());
    assert_eq!(again.end(), WalkEnd::ChainBroken);
    let source = with(&chain, &[&step]);
    assert!(source.go_on(&held, &id(&step), saved).end().is_proven());
}

/// Nothing of one source is used for another one.
#[test]
fn another_source_starts_at_the_card() {
    let (chain, held) = a_chain(2);
    let to = last(&chain);
    let good = Source::all_in_blocks(&chain);
    let saved = good.walk(&held, &to).into_saved();
    let elsewhere = ChainSource::named("another node, regtest");
    assert_ne!(elsewhere, here());
    // One that knows nothing of the chain cannot be told that it was proven.
    let empty = Source::default();
    let next = |saved| forward(elsewhere, &held, &to, saved);
    assert_eq!(empty.tell(next(saved.clone())).end(), WalkEnd::NotProven);
    good.asked.set(0);
    assert!(good.tell(next(saved.clone())).end().is_proven());
    assert_eq!(good.asked.get(), 3 + 2 * 3);
    good.asked.set(0);
    assert!(good.go_on(&held, &to, saved).end().is_proven());
    assert_eq!(good.asked.get(), 0);
}

// --- 9.4 ---

#[test]
fn the_way_back_ends_after_50_steps() {
    let (chain, held) = a_chain(STEPS_BACK + 1);
    let source = Source::of(&chain, &[]);
    let tx = |at: usize| ParsedTx::parse(&chain[at]).unwrap();
    // `chain[1]` has the card.
    let Hint::Found(found) = source.back(&tx(1 + STEPS_BACK)) else {
        panic!("50 steps")
    };
    assert_eq!(*found.carrier(), held.carrier);
    // Only its hash is there, so there is no card to go on with.
    assert_eq!(found.strangers_card(), None);
    assert_eq!(source.asked.replace(0), STEPS_BACK);
    assert_eq!(source.back(&tx(2 + STEPS_BACK)), Hint::NotChecked);
    assert_eq!(source.asked.get(), STEPS_BACK);
    // The transaction itself may have the card.
    assert_eq!(source.back(&tx(1)), Hint::Found(found));
}

/// It goes over a step and through its change only. It believes the rest: unsigned
/// transactions lead it to a card, which then proves nothing.
#[test]
fn the_way_back_is_a_hint() {
    let funding = top_up(1, 1);
    let from = coin(&funding, 0, 1);
    let card = the_card();
    let record = [&[0xff, 1, 3][..], card.as_bytes()].concat();
    let mut outputs = vec![(9_500, script(1))];
    outputs.extend(record.chunks(80).map(data));
    let carrier = raw_tx(&[(from.at, 0)], &outputs);
    let spend = |raw: &[u8], vout| {
        let coin = outpoint(&id(raw), vout);
        raw_tx(&[(coin, 0)], &[(9_000, script(1)), data(b"Hi")])
    };
    let made_up = spend(&carrier, 0);
    let source = Source::all_in_blocks(&[funding.clone(), carrier.clone(), made_up.clone()]);
    let read = |raw: &[u8]| ParsedTx::parse(raw).unwrap();
    let Hint::Found(found) = source.back(&read(&made_up)) else {
        panic!("no card")
    };
    let stranger = found.strangers_card().unwrap();
    assert_eq!(
        (&stranger.card, stranger.origin, stranger.carrier),
        (&card, from.at, id(&carrier))
    );
    let checked = source.walk(&stranger, &id(&made_up));
    assert_eq!(checked.end(), WalkEnd::NotProven);

    // Another output than the change, and what is no step.
    assert_eq!(source.back(&read(&spend(&carrier, 1))), Hint::StartOfChain);
    assert_eq!(source.back(&read(&spend(&funding, 0))), Hint::StartOfChain);
    // Not there, no answer, and other bytes than those asked for.
    for (raw, answer) in [
        (None, false),
        (Some(funding.clone()), false),
        (Some(vec![1; 9]), false),
        (Some(carrier.clone()), true),
    ] {
        let mut source = source.clone();
        source.asked.set(0);
        source.silent_at = answer.then_some(0);
        source.raws.remove(&id(&carrier));
        source.raws.extend(raw.map(|raw| (id(&carrier), raw)));
        assert_eq!(source.back(&read(&made_up)), Hint::NotChecked);
    }
}

// --- 9.7: the order of own records that wait ---

/// Own card records of one account, each paid by a coin of its own unless it spends
/// another one of them.
#[test]
fn own_records_that_wait_have_one_order() {
    let make = |before: &[u8], vout: usize, number: u8, more: &[Coin]| {
        let mut coins = vec![coin(before, vout, 1)];
        coins.extend(more);
        let hash = a_card(number, "", false).card().hash(&coins[0].at);
        let record = Trailer::CardHash(hash).to_bytes();
        let sats = 7_000 + u64::from(number);
        signed(&coins, &[(sats, script(1)), data(&record)])
    };
    let funds: Vec<_> = (1..50).map(|n| top_up(n, 1)).collect();
    // `elsewhere` is checked at input 1, all others at input 0.
    let order_with = |given: &[&Vec<u8>], in_block: &[&Vec<u8>], elsewhere: Option<Txid>| {
        let known: Vec<ParsedTx> = given
            .iter()
            .chain(in_block)
            .copied()
            .chain(&funds)
            .map(|raw| ParsedTx::parse(raw).unwrap())
            .collect();
        let written = WrittenCards::new(Network::Regtest);
        let facts = Facts {
            transaction: &|id| known.iter().find(|tx| tx.txid() == *id),
            is_own: &|s| s == script(1),
            cards_written: &written,
            checked: &[],
            not_allowed: &[],
        };
        let block = Standing::InBlock {
            height: 9,
            index: 0,
        };
        let signed: Vec<Signed> = known[..given.len() + in_block.len()]
            .iter()
            .map(|tx| {
                let input = usize::from(elsewhere == Some(tx.txid()));
                let (spent, _) = split_outpoint(&tx.inputs()[input].spends);
                Signed::at(tx.clone(), input, (facts.transaction)(&spent).unwrap()).unwrap()
            })
            .collect();
        let all = signed.iter().enumerate().map(|(at, tx)| {
            let waits = at < given.len();
            (tx, if waits { Standing::Waiting } else { block })
        });
        let forth = own_card_records(all.clone().collect::<Vec<_>>(), &facts).unwrap();
        let back = own_card_records(all.rev().collect::<Vec<_>>(), &facts).unwrap();
        assert_eq!(forth, back, "whatever the order they are given in");
        let twice = own_card_records(
            signed[..given.len()]
                .iter()
                .chain(&signed[..given.len()])
                .map(|tx| (tx, Standing::Waiting)),
            &facts,
        )
        .unwrap();
        assert_eq!(
            twice[..],
            forth[in_block.len()..],
            "one that is given twice is one"
        );
        let carriers = forth.iter().map(|r: &CardRecord| *r.carrier());
        let carriers = carriers.collect::<Vec<Txid>>();
        // The same order for transactions that are chosen by their id.
        let waits = |id: &Txid| known[..given.len()].iter().any(|tx| tx.txid() == *id);
        let chosen = carriers.iter().rev().map(|id| {
            let at = if waits(id) { Standing::Waiting } else { block };
            (*id, at)
        });
        assert_eq!(in_order(chosen, &known[..given.len()]), carriers);
        carriers
    };
    let order = |given: &[&Vec<u8>], in_block: &[&Vec<u8>]| order_with(given, in_block, None);

    // Without a link the larger id is the last, by its bytes.
    let free: Vec<_> = (0..12).map(|n| make(&funds[n], 0, n as u8, &[])).collect();
    let mut ids: Vec<_> = free.iter().map(|raw| id(raw)).collect();
    ids.sort_unstable();
    assert_eq!(order(&free.iter().collect::<Vec<_>>(), &[]), ids);

    let (mut against, mut along) = (0, 0);
    let mut against_elsewhere = 0;
    for n in 0..12 {
        let first = &free[n];
        // Right behind it, behind a note, and with its change as a later input.
        let next = make(first, 0, 20, &[]);
        let between = note(first, "between");
        let far = make(&between, 0, 21, &[]);
        let as_second = make(&funds[20 + n], 0, 22, &[coin(first, 0, 1)]);
        for (later, given) in [
            (&next, vec![first, &next]),
            (&far, vec![first, &between, &far]),
            (&as_second, vec![first, &as_second]),
        ] {
            assert_eq!(order(&given, &[]), [id(first), id(later)]);
            *if id(later) < id(first) {
                &mut against
            } else {
                &mut along
            } += 1;
        }
        // The link counts whatever input of the one between was checked.
        let from = [coin(first, 0, 1), coin(&funds[32 + n], 0, 1)];
        let between = signed(&from, &[(9_000, script(1)), data(b"between")]);
        let far = make(&between, 0, 23, &[]);
        let got = order_with(&[first, &between, &far], &[], Some(id(&between)));
        assert_eq!(got, [id(first), id(&far)]);
        against_elsewhere += usize::from(id(&far) < id(first));
        // A chain of two and a free one: the last of the chain and the free one compare
        // their ids, as the last records of two chains do.
        let free_one = &free[(n + 1) % 12];
        let got = order(&[first, &next, free_one], &[]);
        assert_eq!(got[2], id(&next).max(id(free_one)));
        let at = |x: &Vec<u8>| got.iter().position(|i| *i == id(x)).unwrap();
        assert!(at(first) < at(&next));
        // One in a block comes before all that wait.
        let got = order(&[&next], &[first]);
        assert_eq!(got, [id(first), id(&next)]);
    }
    assert!(against > 5 && along > 5, "{against} {along}");
    assert!(against_elsewhere > 0, "the ids alone give the same order");
}

/// A source needs no key to make up a transaction with a card record that spends an own
/// coin. It does not get into the list: it is no [`Signed`], and one that is signed only
/// at a later input, by somebody else, is refused there.
#[test]
fn an_own_record_is_signed_by_the_notebook() {
    let (own, theirs) = (top_up(1, 1), top_up(2, 2));
    let from = [coin(&own, 0, 1), coin(&theirs, 0, 2)];
    let hash = a_card(3, "", false).card().hash(&from[0].at);
    let record = Trailer::CardHash(hash).to_bytes();
    let real = signed(&from, &[(9_000, script(1)), data(&record)]);
    let made_up = with_witness(&real, 0, &[]);
    let known = [&own, &theirs].map(|raw| ParsedTx::parse(raw).unwrap());
    let written = WrittenCards::new(Network::Regtest);
    let facts = Facts {
        transaction: &|id| known.iter().find(|tx| tx.txid() == *id),
        is_own: &|s| s == script(1),
        cards_written: &written,
        checked: &[],
        not_allowed: &[],
    };
    let check = |raw: &[u8], at: usize| Signed::check(&id(raw), raw, at, &known[at]);
    assert_eq!(check(&made_up, 0), Err(NotSigned::Witness));
    let elsewhere = check(&made_up, 1).unwrap();
    assert_eq!(elsewhere.tx().inputs()[0].spends, from[0].at);
    let good = check(&real, 0).unwrap();
    for at in [
        Standing::Waiting,
        Standing::InBlock {
            height: 3,
            index: 1,
        },
    ] {
        let made_up = own_card_records([(&elsewhere, at)], &facts).unwrap();
        assert!(made_up.is_empty());
        // The others stay in the list.
        let list = own_card_records([(&elsewhere, at), (&good, at)], &facts).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(*list[0].carrier(), good.tx().txid());
    }
}
