//! Tests of `notebook_confirm`: signed transactions of every kind, made through
//! [`crate::notebook_tx`] with published test phrases, and the vectors of
//! `docs/note-format-vectors.json`.

use std::collections::HashMap;
use std::sync::OnceLock;

use bitcoin::bip32::{ChildNumber, Xpriv, Xpub};
use notes_core::bip32::Xprv;
use notes_core::note_format::build::{end, pay_to_notebook, payment, Draft, FeeRate, Payment};
use notes_core::note_format::card_record::{Present, WrittenCards};
use notes_core::note_format::coins::{
    end_input, note_input, replacement_input, Cards, EndInput, Facts as ChainFacts, FirstInput,
    NoteInput,
};
use notes_core::note_format::contact::Standing;
use notes_core::note_format::contact_note::SentNoteKey;
use notes_core::note_format::inner::{Introduce, SenderCard};
use notes_core::note_format::output::data_script;
use notes_core::note_format::own_cards::{OwnCard, OwnCards};
use notes_core::note_format::pair_note::{usable_pair_key, PlacedSetup, SentSetup};
use notes_core::note_format::self_note::SelfNoteKey;
use notes_core::pq::PwCost;
use notes_core::tx::TxOut;
use notes_core::Network;
use serde_json::Value;

use super::*;
use crate::identity::{parse_key_material, KeyMaterial};
use crate::notebook_account::RECEIVE;
use crate::notebook_tx::sign;

const PHRASE: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const OTHERS: &str = "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong";
const NET: Network = Network::Regtest;
const TEXT: &str = "Meet me at noon, very public";
const SEALED: &str = "Only for these eyes";
const PASSWORD: Option<(&str, PwCost)> = Some(("correct horse", PwCost::Standard));

fn phrase() -> KeyMaterial {
    parse_key_material(PHRASE, NET).unwrap()
}

fn master(words: &str) -> Xprv {
    Xprv::from_seed(&notes_core::bip39::mnemonic_to_seed(words, "")).unwrap()
}

/// The two notebooks of this person. The first one sends.
fn notebooks() -> &'static [Notebook; 2] {
    static MADE: OnceLock<[Notebook; 2]> = OnceLock::new();
    MADE.get_or_init(|| [0, 1].map(|n| Notebook::from_key(&phrase(), NET, n).unwrap()))
}

fn script(chain: usize, index: u32) -> Vec<u8> {
    notebooks()[0].address(chain, index).unwrap().spk
}

fn own_place(script: &[u8]) -> Option<(&'static Notebook, Place)> {
    type Known = HashMap<Vec<u8>, (usize, Place)>;
    static MADE: OnceLock<Known> = OnceLock::new();
    let known = MADE.get_or_init(|| {
        let mut known = Known::new();
        for (n, notebook) in notebooks().iter().enumerate() {
            for (chain, index) in (0..2).flat_map(|c| (0..8).map(move |i| (c, i))) {
                let spk = notebook.address(chain as usize, index).unwrap().spk;
                known.insert(spk, (n, Place { chain, index }));
            }
        }
        known
    });
    known
        .get(script)
        .map(|(n, place)| (&notebooks()[*n], *place))
}

fn stranger() -> Vec<u8> {
    [&[0, 20][..], &[7; 20]].concat()
}

fn paid(script: Vec<u8>, sats: u64) -> Paid {
    Paid { script, sats }
}

fn out(to: &Paid) -> TxOut {
    TxOut {
        value: to.sats,
        script_pubkey: to.script.clone(),
    }
}

fn rate(sats: u64) -> FeeRate {
    FeeRate::per_vb(sats).unwrap()
}

// --- signed transactions of every kind ---

#[derive(Clone)]
struct World {
    txs: HashMap<Txid, ParsedTx>,
    unspent: Vec<Coin>,
    /// Those that are spent too: what the confirm screen looks up.
    coins: Vec<Coin>,
    written: WrittenCards,
    /// What the confirm screen gets for every id, instead of the right one.
    lie: Option<ParsedTx>,
    chain: OpenChain,
    has_card: bool,
}

#[derive(Clone)]
struct Sent {
    raw: Vec<u8>,
    /// `None`: a transaction that was not built here.
    built: Option<Unsigned>,
    change: Option<u32>,
    fee: u64,
    /// As they were when it was built.
    chain: OpenChain,
    has_card: bool,
}

impl World {
    /// Somebody pays top-up addresses.
    fn new(sats: &[u64]) -> Self {
        let place = |i: usize| (RECEIVE, 2 * i as u32 + 1);
        let output = sats.iter().enumerate().map(|(i, sats)| bitcoin::TxOut {
            value: Amount::from_sat(*sats),
            script_pubkey: script(place(i).0, place(i).1).into(),
        });
        let funding = Transaction {
            version: bitcoin::transaction::Version::ONE,
            lock_time: bitcoin::absolute::LockTime::ZERO,
            input: vec![bitcoin::TxIn::default()],
            output: output.collect(),
        };
        let tx = ParsedTx::parse(&bitcoin::consensus::serialize(&funding)).unwrap();
        let coins: Vec<Coin> = (0..sats.len())
            .map(|i| Coin {
                outpoint: tx.outpoint(i).unwrap(),
                sats: sats[i],
                place: Place {
                    chain: place(i).0 as u32,
                    index: place(i).1,
                },
                confirmed: true,
            })
            .collect();
        World {
            txs: HashMap::from([(tx.txid(), tx)]),
            unspent: coins.clone(),
            coins,
            written: WrittenCards::new(NET),
            lie: None,
            chain: OpenChain::None,
            has_card: false,
        }
    }

    fn with_facts<T>(&self, ask: impl FnOnce(&ChainFacts<'_>) -> T) -> T {
        ask(&ChainFacts {
            transaction: &|id| self.txs.get(id),
            is_own: &|s| own_place(s).is_some_and(|(n, _)| n.number() == 0),
            cards_written: &self.written,
            checked: &[],
            not_allowed: &[],
        })
    }

    fn first(&self, chain: OpenChain) -> FirstInput {
        let asked =
            self.with_facts(|f| note_input(chain, &self.unspent, Cards::Next(0), rate(1), f));
        match asked {
            Ok(NoteInput::Use(first)) => first,
            other => panic!("{other:?}"),
        }
    }

    fn build(&self, draft: &Draft, change: u32, fee: u64, lock_time: u32) -> Sent {
        let script = script(CHANGE, change);
        let tx = draft.build(&self.unspent, Cards::Next(0), script, rate(fee), lock_time);
        self.signed(&tx.unwrap(), Some(change))
    }

    /// Puts it into the world. The chain goes on at its change.
    fn send(&mut self, sent: &Sent) -> OpenChain {
        let tx = ParsedTx::parse(&sent.raw).unwrap();
        let spent = |c: &Coin| tx.inputs().iter().any(|i| i.spends == c.outpoint);
        self.unspent.retain(|c| !spent(c));
        let (index, change) = (sent.change.unwrap(), script(CHANGE, sent.change.unwrap()));
        let at = tx.outputs().iter().position(|o| o.script_pubkey == change);
        let coin = Coin {
            outpoint: tx.outpoint(at.unwrap()).unwrap(),
            sats: tx.outputs()[at.unwrap()].value,
            place: Place { chain: 1, index },
            confirmed: true,
        };
        self.unspent.push(coin);
        self.coins.push(coin);
        self.txs.insert(tx.txid(), tx);
        self.chain = OpenChain::At(coin.outpoint);
        self.chain
    }

    /// What the confirm screen gets for these bytes.
    fn read(&self, sent: &Sent, meant: &Meant<'_>) -> Facts {
        self.read_with(sent, meant, |_| {})
    }

    fn read_with(
        &self,
        sent: &Sent,
        meant: &Meant<'_>,
        alter: impl for<'a> FnOnce(&mut Lookups<'a>),
    ) -> Facts {
        let mut known = Lookups {
            notebook: &notebooks()[0],
            coins: &self.coins,
            change_index: sent.change,
            transaction: &|id| self.lie.as_ref().or_else(|| self.txs.get(id)),
            own: &|script| own_place(script),
            contact: &|script| contact_name(script),
            chain: sent.chain,
            has_card: sent.has_card,
            tip: Some(800_000),
        };
        alter(&mut known);
        facts_of(&sent.raw, sent.built.as_ref(), meant, &known).unwrap()
    }

    fn signed(&self, tx: &Unsigned, change: Option<u32>) -> Sent {
        let signed = sign(&notebooks()[0], &phrase(), tx, change.unwrap_or(0)).unwrap();
        Sent {
            raw: signed.raw_for_test().to_vec(),
            built: Some(tx.clone()),
            change,
            fee: tx.fee(),
            chain: self.chain,
            has_card: self.has_card,
        }
    }

    /// Changes the transaction and signs it again, as a wrong builder would make it.
    fn made_wrong(&self, sent: &Sent, edit: impl FnOnce(&mut Transaction)) -> Sent {
        let mut tx: Transaction = bitcoin::consensus::deserialize(&sent.raw).unwrap();
        edit(&mut tx);
        let secp = Secp256k1::new();
        for i in 0..tx.input.len() {
            let from = tx.input[i].previous_output;
            let spends =
                notes_core::note_format::parse::outpoint(&from.txid.to_byte_array(), from.vout);
            let coin = self.coins.iter().find(|c| c.outpoint == spends).unwrap();
            let (chain, index) = (coin.place.chain as usize, coin.place.index);
            let key = notebooks()[0].private_key(&phrase(), chain, index).unwrap();
            let hash = SighashCache::new(&tx)
                .p2wpkh_signature_hash(
                    i,
                    Script::from_bytes(&key.script_pubkey),
                    Amount::from_sat(coin.sats),
                    EcdsaSighashType::All,
                )
                .unwrap();
            let secret = bitcoin::secp256k1::SecretKey::from_slice(&*key.seckey).unwrap();
            let signature = secp.sign_ecdsa(&Message::from_digest(hash.to_byte_array()), &secret);
            tx.input[i].witness = bitcoin::Witness::p2wpkh(
                &bitcoin::ecdsa::Signature::sighash_all(signature),
                &secret.public_key(&secp),
            );
        }
        Sent {
            raw: bitcoin::consensus::serialize(&tx),
            ..sent.clone()
        }
    }
}

/// Ana's own card, with and without the promise, and the cards of two contacts.
struct People {
    own: OwnCard,
    own_with_promise: OwnCard,
    bo: OwnCard,
    cy: OwnCard,
}

fn people() -> &'static People {
    static MADE: OnceLock<People> = OnceLock::new();
    MADE.get_or_init(|| {
        let card = |words, notebook, name, promise| {
            let cards = OwnCards::from_master(&master(words), NET, notebook).unwrap();
            cards.card(0, name, promise).unwrap()
        };
        People {
            own: card(PHRASE, 0, "Ana", false),
            own_with_promise: card(PHRASE, 0, "Ana", true),
            bo: card(OTHERS, 0, "Bo", false),
            cy: card(OTHERS, 1, "Cy", false),
        }
    })
}

fn bo(sats: u64) -> Paid {
    paid(people().bo.card().mailbox_script(), sats)
}

fn cy(sats: u64) -> Paid {
    paid(people().cy.card().mailbox_script(), sats)
}

fn contact_name(script: &[u8]) -> Option<String> {
    let known = [(bo(0), "Bo from work"), (cy(0), "Cy")];
    let found = known.iter().find(|(p, _)| p.script == script);
    found.map(|(_, name)| (*name).to_string())
}

/// The problems of a transaction that is not what was built, without that one.
fn others(facts: &Facts) -> &[Problem] {
    let (first, others) = facts.problems().split_first().unwrap();
    assert_eq!(*first, Problem::NotWhatWasBuilt);
    assert_eq!(facts.bytes_to_send(), None);
    others
}

/// What was meant, owned.
enum Plan {
    Public(&'static str, Vec<Paid>, Option<MeantBehind<'static>>),
    ToContacts(Vec<Paid>, bool),
    Myself(bool),
    Card,
    CardHash,
    Payment(Vec<Paid>, bool),
    End(Vec<Paid>, Vec<u8>),
}

impl Plan {
    fn meant(&self) -> Meant<'_> {
        let card = people().own.card();
        match self {
            Plan::Public(text, to, behind) => Meant::Public {
                text,
                to,
                behind: *behind,
            },
            Plan::ToContacts(to, password) => Meant::ToContacts {
                to,
                password: *password,
            },
            Plan::Myself(password) => Meant::Myself {
                password: *password,
            },
            Plan::Card => Meant::Card(card),
            Plan::CardHash => Meant::CardHash(card),
            Plan::Payment(to, keeps_chain) => Meant::Payment {
                to,
                keeps_chain: *keeps_chain,
            },
            Plan::End(to, rest_to) => Meant::End { to, rest_to },
        }
    }

    fn is_private(&self) -> bool {
        matches!(self, Plan::ToContacts(..) | Plan::Myself(_))
    }
}

struct Case {
    name: &'static str,
    plan: Plan,
    what: fn(&What) -> bool,
    sent: Sent,
}

/// One world, and in it a signed transaction of every kind with what was meant by it.
fn cases() -> &'static (World, Vec<Case>) {
    static MADE: OnceLock<(World, Vec<Case>)> = OnceLock::new();
    MADE.get_or_init(make_cases)
}

fn make_cases() -> (World, Vec<Case>) {
    let mut world = World::new(&[60_000, 20_000]);
    let mut cases = Vec::new();
    let mut add = |name, plan, what: fn(&What) -> bool, sent: &Sent| {
        cases.push(Case {
            name,
            plan,
            what,
            sent: sent.clone(),
        });
    };
    let key = SentNoteKey::from_master(&master(PHRASE), NET, 0).unwrap();
    let mine = SelfNoteKey::from_master(&master(PHRASE), NET, 0).unwrap();
    let (own, to_bo, to_cy) = (&people().own, people().bo.card(), people().cy.card());

    // Before there is a card.
    let first = world.first(OpenChain::None);
    let build = |draft: Result<Draft, _>| world.build(&draft.unwrap(), 0, 2, 0);
    let to = vec![bo(294), paid(stranger(), 5_000)];
    let outs = || to.iter().map(out).collect::<Vec<_>>();
    add(
        "public",
        Plan::Public(TEXT, to.clone(), None),
        |w| matches!(w, What::Public { text, behind: None } if text.as_str() == TEXT),
        &build(Draft::public(first, outs(), TEXT, None)),
    );
    add(
        "public, pointer",
        Plan::Public(TEXT, vec![], Some(MeantBehind::CardPointer([5; 32]))),
        |w| matches!(w, What::Public { behind: Some(Behind::CardPointer(id)), .. } if *id == [5; 32]),
        &build(Draft::public(
            first,
            vec![],
            TEXT,
            Some(Trailer::CardPointer([5; 32])),
        )),
    );
    add(
        "public, card hash",
        Plan::Public(TEXT, vec![], Some(MeantBehind::CardHash(own.card()))),
        |w| matches!(w, What::Public { behind: Some(Behind::CardHash(h)), .. } if h.card.is_some()),
        &build(Draft::public_with_card(first, vec![], TEXT, own)),
    );
    let none = WrittenCards::new(NET);
    let Present::NoCard(no_card) = none.present() else {
        panic!()
    };
    let from = SenderCard::none(no_card);
    let two = [(to_bo, 294), (to_cy, 400)];
    for (name, password, what) in [
        (
            "to contacts",
            None,
            (|w| {
                *w == What::ToContacts {
                    recipients: 2,
                    password: false,
                    with_earlier_key: false,
                }
            }) as fn(&What) -> bool,
        ),
        ("to contacts, password", PASSWORD, |w| {
            *w == What::ToContacts {
                recipients: 2,
                password: true,
                with_earlier_key: false,
            }
        }),
    ] {
        add(
            name,
            Plan::ToContacts(vec![bo(294), cy(400)], password.is_some()),
            what,
            &build(Draft::contact_note(
                first, &key, &two, &from, SEALED, password,
            )),
        );
    }
    add(
        "to myself",
        Plan::Myself(false),
        |w| *w == What::Myself { password: false },
        &build(Draft::self_note(first, &mine, SEALED, None)),
    );
    add(
        "to myself, password",
        Plan::Myself(true),
        |w| *w == What::Myself { password: true },
        &build(Draft::self_note(first, &mine, SEALED, PASSWORD)),
    );
    add(
        "card",
        Plan::Card,
        |w| matches!(w, What::Card(card) if card.name() == "Ana" && !card.has_promise()),
        &build(Draft::card(first, own)),
    );
    let moved = pay_to_notebook(world.unspent[0], script(CHANGE, 0), rate(2), 0).unwrap();
    add(
        "coins moved",
        Plan::Payment(vec![], false),
        |w| *w == What::Payment { keeps_chain: false },
        &world.signed(&moved, Some(0)),
    );

    // With a card, and notes that go on from it.
    let hash = build(Draft::card_hash(first, own));
    add(
        "card hash",
        Plan::CardHash,
        |w| matches!(w, What::CardHash(h) if h.card.is_some()),
        &hash,
    );
    let chain = world.send(&hash);
    world.written.add(own, &first.coin().outpoint).unwrap();
    world.has_card = true;
    for (name, sats, what) in [
        (
            "payment",
            3_000,
            (|w| *w == What::Payment { keeps_chain: false }) as fn(&What) -> bool,
        ),
        ("payment with the record", 40_000, |w| {
            *w == What::Payment { keeps_chain: true }
        }),
    ] {
        let to = TxOut {
            value: sats,
            script_pubkey: stranger(),
        };
        let pay = Payment {
            to: &to,
            coins: &world.unspent,
            cards: Cards::Next(0),
            chain,
            has_card: true,
            keep: &[],
        };
        let tx = world.with_facts(|f| payment(&pay, script(CHANGE, 1), rate(2), 0, f));
        add(
            name,
            Plan::Payment(vec![paid(stranger(), sats)], sats == 40_000),
            what,
            &world.signed(&tx.unwrap(), Some(1)),
        );
    }
    let last = world.with_facts(|f| end_input(chain, &world.unspent, Cards::Next(0), rate(1), f));
    let Ok(EndInput::Use(last)) = last else {
        panic!("{last:?}")
    };
    let rest_to = notebooks()[1].address(RECEIVE, 1).unwrap().spk;
    let (payouts, rest) = (vec![out(&bo(1_000))], rest_to.clone());
    let ended = world.with_facts(|f| end(last, &world.unspent, payouts, rest, rate(2), 0, f));
    add(
        "end",
        Plan::End(vec![bo(1_000)], rest_to),
        |w| *w == What::End,
        &world.signed(&ended.unwrap().transaction, None),
    );

    let written = world.written.clone();
    let Present::Card(present) = written.present() else {
        panic!()
    };
    let from = SenderCard::named(present, Introduce::No, None).unwrap();
    let first = world.first(chain);
    let setup = Draft::setup_note(first, &key, (to_bo, 301), &from, SEALED).unwrap();
    let setup = world.build(&setup, 1, 2, 0);
    add(
        "first note to a contact",
        Plan::ToContacts(vec![bo(301)], false),
        |w| {
            *w == What::ToContacts {
                recipients: 1,
                password: false,
                with_earlier_key: false,
            }
        },
        &setup,
    );
    let chain = world.send(&setup);
    let opened = ParsedTx::parse(&setup.raw).unwrap();
    let opened = world.with_facts(|f| SentSetup::open(&opened, &key, f));
    let opened = opened.unwrap().unwrap();
    let placed = [PlacedSetup {
        setup: &opened,
        standing: Standing::Waiting,
    }];
    let first = world.first(chain);
    let pair = world
        .with_facts(|f| usable_pair_key(first, &key, to_bo, &from, &placed, 100, f))
        .unwrap();
    for (name, sats, password, what) in [
        (
            "later note",
            302,
            None,
            (|w| {
                *w == What::ToContacts {
                    recipients: 1,
                    password: false,
                    with_earlier_key: true,
                }
            }) as fn(&What) -> bool,
        ),
        ("later note, password", 303, PASSWORD, |w| {
            *w == What::ToContacts {
                recipients: 1,
                password: true,
                with_earlier_key: true,
            }
        }),
    ] {
        let draft = Draft::pair_note(&pair, &key, sats, SEALED, password).unwrap();
        add(
            name,
            Plan::ToContacts(vec![bo(sats)], password.is_some()),
            what,
            &world.build(&draft, 2, 2, 0),
        );
    }
    (world, cases)
}

fn case(name: &str) -> &'static Case {
    cases().1.iter().find(|c| c.name == name).unwrap()
}

// --- what is right ---

#[test]
fn every_kind_is_read_from_its_bytes_and_may_be_sent() {
    let (world, cases) = cases();
    assert_eq!(cases.len(), 16);
    for case in cases {
        let facts = world.read(&case.sent, &case.plan.meant());
        assert_eq!(facts.problems(), [], "{}", case.name);
        assert_eq!(facts.warnings(), [], "{}", case.name);
        assert!(facts.may_be_sent());
        assert_eq!(facts.bytes_to_send(), Some(&*case.sent.raw));
        assert!((case.what)(facts.what()), "{}: {facts:?}", case.name);
        assert_eq!(facts.fee(), Some(case.sent.fee), "{}", case.name);

        let tx: Transaction = bitcoin::consensus::deserialize(&case.sent.raw).unwrap();
        assert_eq!(facts.txid(), tx.compute_txid().to_string());
        assert_eq!(facts.vsize(), tx.vsize() as u64);
        assert_eq!(facts.inputs().len(), tx.input.len());
        assert_eq!(facts.outputs().len(), tx.output.len());
        assert_eq!(facts.lock_time(), LockTime::None);
        let change = facts.outputs().iter().filter(|o| o.role == Role::Change);
        assert_eq!(change.count(), usize::from(case.name != "end"));
    }
}

#[test]
fn only_what_was_meant_may_be_sent() {
    let (world, cases) = cases();
    for bytes in cases {
        for other in cases {
            let facts = world.read(&bytes.sent, &other.plan.meant());
            let same = bytes.name == other.name;
            assert_eq!(facts.may_be_sent(), same, "{} / {}", bytes.name, other.name);
            assert_eq!(facts.bytes_to_send().is_some(), same);
            // What it is does not depend on what was meant.
            let kind = |what: &What| core::mem::discriminant(what);
            let own = world.read(&bytes.sent, &bytes.plan.meant());
            assert_eq!(kind(facts.what()), kind(own.what()));
            let public = matches!(facts.what(), What::Public { .. });
            let named = facts.problems().contains(&Problem::PublicNotPrivate);
            assert_eq!(named, public && other.plan.is_private());
        }
    }
}

/// The scripts, amounts and all else fit; only that it is public does not.
#[test]
fn public_bytes_never_pass_for_a_private_note() {
    let world = World::new(&[60_000]);
    let first = world.first(OpenChain::None);
    let public = |to: &[Paid]| {
        let to = to.iter().map(out).collect();
        world.build(&Draft::public(first, to, SEALED, None).unwrap(), 0, 2, 0)
    };
    let mut private = 0;
    for case in cases().1.iter().filter(|c| c.plan.is_private()) {
        let to = match &case.plan {
            Plan::ToContacts(to, _) => to.as_slice(),
            _ => &[],
        };
        let facts = world.read(&public(to), &case.plan.meant());
        assert_eq!(
            facts.problems(),
            [Problem::PublicNotPrivate],
            "{}",
            case.name
        );
        assert!(!facts.may_be_sent());
        private += 1;
    }
    // Kinds 01, 81, 02 (twice), 82, 05 and 85.
    assert_eq!(private, 7);
}

#[test]
fn the_facts_of_a_note_and_of_an_end() {
    let world = &cases().0;
    let public = case("public");
    let facts = world.read(&public.sent, &public.plan.meant());
    let roles: Vec<_> = facts.outputs().iter().map(|o| (&o.role, o.sats)).collect();
    let name = |name: &str| Role::Recipient {
        name: Some(name.into()),
    };
    let change = 60_000 - 294 - 5_000 - public.sent.fee;
    assert_eq!(
        roles,
        [
            (&name("Bo from work"), 294),
            (&Role::Recipient { name: None }, 5_000),
            (&Role::Change, change),
            (
                &Role::Data {
                    bytes: Some(TEXT.len())
                },
                0
            ),
        ]
    );
    let changed = notebooks()[0].address(CHANGE, 0).unwrap().address;
    assert_eq!(facts.outputs()[2].address.as_deref(), Some(&*changed));
    assert_eq!(facts.outputs()[3].address, None);
    assert_eq!(facts.leaving(), Some(294 + 5_000 + public.sent.fee));
    let rate = public.sent.fee * 1000 / facts.vsize();
    assert_eq!(facts.fee_per_kvb(), Some(rate));
    assert_eq!(facts.inputs()[0].sats, Some(60_000));
    let place = Place { chain: 0, index: 1 };
    assert_eq!(facts.inputs()[0].place, Some(place));

    // What goes to the other notebook does not leave.
    let end = case("end");
    let facts = world.read(&end.sent, &end.plan.meant());
    let own = Role::Own { notebook: 1, place };
    assert_eq!(facts.outputs()[1].role, own);
    assert_eq!(facts.leaving(), Some(1_000 + end.sent.fee));
}

/// The name of the last field that begins before `place` in a `Debug` text. Not its value.
fn field_at(shown: &str, place: usize) -> &str {
    let before = shown[..place].rfind(": ").map_or("", |end| &shown[..end]);
    before.rsplit([' ', '{', '(', '[']).next().unwrap_or("")
}

#[test]
fn neither_the_facts_nor_an_error_show_a_text_or_a_password() {
    let (world, cases) = cases();
    for case in cases {
        let shown = format!("{:?}", world.read(&case.sent, &case.plan.meant()));
        // As text, and as the bytes that stand in the data output.
        let card = &people().own.card().as_bytes()[..24];
        let secret = [TEXT, SEALED, "correct horse", "Bo from work", "Cy"].map(str::as_bytes);
        let facts = world.read(&case.sent, &case.plan.meant());
        let addresses = facts.outputs().iter().flat_map(|o| &o.address);
        let addresses = addresses.map(String::as_bytes);
        for (at, bytes) in secret.into_iter().chain([card]).chain(addresses).enumerate() {
            let numbers = format!("{bytes:?}");
            let numbers = numbers.trim_matches(['[', ']']);
            let text = String::from_utf8_lossy(bytes);
            let hex = hex::encode(bytes);
            for (form, needle) in [("text", &*text), ("numbers", numbers), ("hex", &hex)] {
                // Two bytes of hex or numbers also stand in a random id by chance.
                if form != "text" && bytes.len() < 8 {
                    continue;
                }
                let found = shown.find(needle).map(|place| (place, field_at(&shown, place)));
                assert_eq!(found, None, "{}: secret {at} as {form}, at (place, field)", case.name);
            }
        }
    }
    let world = World::new(&[60_000]);
    let known = Lookups {
        notebook: &notebooks()[0],
        coins: &world.coins,
        change_index: None,
        transaction: &|_| None,
        own: &|_| None,
        contact: &|_| None,
        chain: OpenChain::None,
        has_card: false,
        tip: None,
    };
    let error = facts_of(TEXT.as_bytes(), None, &Plan::Myself(false).meant(), &known).unwrap_err();
    assert_eq!(error.to_string(), "funding: not a transaction");
    assert_eq!(format!("{error:?}"), "Funding(\"not a transaction\")");
}

// --- the bytes are what was built ---

/// The payloads of all data outputs joined, changed, and cut again as a writer does.
fn with_record(tx: &mut Transaction, edit: impl FnOnce(&mut Vec<u8>)) {
    let is_data = |o: &bitcoin::TxOut| o.script_pubkey.is_op_return();
    let mut record = Vec::new();
    for output in tx.output.iter().filter(|o| is_data(o)) {
        if let DataOutput::Payload(payload) = read_output(output.script_pubkey.as_bytes()) {
            record.extend_from_slice(payload);
        }
    }
    edit(&mut record);
    tx.output.retain(|o| !is_data(o));
    for piece in record.chunks(MAX_OUTPUT_BYTES) {
        tx.output.push(bitcoin::TxOut {
            value: Amount::ZERO,
            script_pubkey: data_script(piece).unwrap().into(),
        });
    }
}

/// Such bytes are a private note by every rule of the reader, and signed.
#[test]
fn readable_bytes_in_a_sealed_note_stop_it() {
    let world = &cases().0;
    // Header, and for kind 81 the password block of 19 bytes.
    for (name, head) in [("to myself", 3), ("to myself, password", 22)] {
        let case = case(name);
        let instead = world.made_wrong(&case.sent, |tx| {
            with_record(tx, |record| {
                let text = SEALED.bytes().cycle();
                record[head..]
                    .iter_mut()
                    .zip(text)
                    .for_each(|(b, t)| *b = t);
            });
        });
        let behind = world.made_wrong(&case.sent, |tx| {
            with_record(tx, |record| record.extend_from_slice(SEALED.as_bytes()));
        });
        for sent in [instead, behind] {
            let facts = world.read(&sent, &case.plan.meant());
            assert!((case.what)(facts.what()), "{name}");
            assert_eq!(others(&facts), [], "{name}");
            assert!(!facts.may_be_sent());
        }
    }
}

#[test]
fn another_transaction_than_the_one_that_was_built_is_not_sent() {
    let (world, cases) = cases();
    for (i, case) in cases.iter().enumerate() {
        let other = &cases[(i + 1) % cases.len()].sent.built;
        let sent = Sent {
            built: other.clone(),
            ..case.sent.clone()
        };
        let facts = world.read(&sent, &case.plan.meant());
        assert_eq!(others(&facts), [], "{}", case.name);
    }
    // The change is not named by what was meant, only by what was built.
    let public = case("public");
    let less = world.made_wrong(&public.sent, |tx| tx.output[2].value -= Amount::from_sat(9));
    let facts = world.read(&less, &public.plan.meant());
    assert_eq!(others(&facts), []);
    assert_eq!(facts.fee(), Some(public.sent.fee + 9));
}

/// Built with a wrong amount for its coin, signed by a signer that knows the right one.
#[test]
fn a_fee_that_was_not_built_stops_it() {
    let world = World::new(&[60_000]);
    let mut wrong = world.clone();
    wrong.unspent[0].sats -= 1_000;
    let draft = Draft::public(wrong.first(OpenChain::None), vec![], TEXT, None).unwrap();
    let to = script(CHANGE, 0);
    let built = draft.build(&wrong.unspent, Cards::Next(0), to, rate(2), 0);
    let built = built.unwrap();
    let unsigned = Sent {
        raw: built.transaction().serialize_legacy(),
        change: Some(0),
        fee: built.fee(),
        chain: OpenChain::None,
        has_card: false,
        built: Some(built),
    };
    let sent = world.made_wrong(&unsigned, |_| {});
    assert!(sent.built.as_ref().unwrap().check_signed(&sent.raw).is_ok());
    let facts = world.read(&sent, &Plan::Public(TEXT, vec![], None).meant());
    assert_eq!(others(&facts), []);
    assert_eq!(facts.fee(), Some(sent.fee + 1_000));
}

#[test]
fn the_record_of_a_payment_is_there_exactly_when_it_was_meant() {
    let world = &cases().0;
    let (with, without) = (case("payment with the record"), case("payment"));
    let stripped = world.made_wrong(&with.sent, |tx| drop(tx.output.pop()));
    let facts = world.read(&stripped, &with.plan.meant());
    let both = [Problem::PaymentRecord, Problem::NewestCoin];
    assert_eq!(others(&facts), both);
    let added = world.made_wrong(&without.sent, |tx| {
        tx.output.push(bitcoin::TxOut {
            value: Amount::ZERO,
            script_pubkey: data_script(&[0xff, 1, 8]).unwrap().into(),
        });
    });
    let facts = world.read(&added, &without.plan.meant());
    assert_eq!(others(&facts), both);

    // What was built is not what was meant.
    for case in [with, without] {
        let Plan::Payment(to, keeps_chain) = &case.plan else {
            panic!()
        };
        let other = Plan::Payment(to.clone(), !keeps_chain);
        let facts = world.read(&case.sent, &other.meant());
        assert_eq!(facts.problems(), [Problem::PaymentRecord]);
    }
}

#[test]
fn a_chain_goes_on_at_its_newest_coin_or_is_left_alone() {
    let (world, cases) = cases();
    let read = |case: &Case, chain, has_card| {
        let sent = Sent {
            chain,
            has_card,
            ..case.sent.clone()
        };
        world.read(&sent, &case.plan.meant()).problems().to_vec()
    };
    let other = OpenChain::At([3; 36]);
    for case in cases {
        let tx = ParsedTx::parse(&case.sent.raw).unwrap();
        let spent = OpenChain::At(tx.inputs()[0].spends);
        let breaks = vec![Problem::NewestCoin];
        if matches!(case.name, "payment" | "coins moved") {
            assert_eq!(read(case, other, true), [], "{}", case.name);
            assert_eq!(read(case, spent, true), breaks, "{}", case.name);
            // Nobody follows a chain without a card. Coins still do not move away from it.
            let moved = case.name == "coins moved";
            assert_eq!(read(case, spent, false).is_empty(), !moved);
        } else {
            assert_eq!(read(case, spent, true), [], "{}", case.name);
            assert_eq!(read(case, other, true), breaks, "{}", case.name);
        }
    }
}

/// The way of a caller: what was signed here is read without its bytes, and the facts give
/// them out only if nothing is wrong. Bytes of an external signer are read the same way.
#[test]
fn signed_here_or_elsewhere_the_facts_give_the_bytes() {
    let world = &cases().0;
    let public = case("public");
    let (built, change) = (public.sent.built.as_ref().unwrap(), public.sent.change);
    let signed = sign(&notebooks()[0], &phrase(), built, change.unwrap()).unwrap();
    let known = Lookups {
        notebook: &notebooks()[0],
        coins: &world.coins,
        change_index: change,
        transaction: &|id| world.txs.get(id),
        own: &|script| own_place(script),
        contact: &|script| contact_name(script),
        chain: public.sent.chain,
        has_card: public.sent.has_card,
        tip: None,
    };
    let facts = signed.read(built, &public.plan.meant(), &known).unwrap();
    assert_eq!(facts.bytes_to_send(), Some(signed.raw_for_test()));
    assert_eq!(facts.txid(), signed.txid());
    let elsewhere = read(signed.raw_for_test(), built, &public.plan.meant(), &known);
    assert_eq!(elsewhere.unwrap(), facts);

    let other = Plan::Myself(false);
    let facts = signed.read(built, &other.meant(), &known).unwrap();
    assert!(facts.problems().contains(&Problem::PublicNotPrivate));
    assert_eq!(facts.bytes_to_send(), None);
}

#[test]
fn a_transaction_without_inputs_is_not_read() {
    let body = [&[0][..], &[0; 4]].concat();
    let (version, segwit) = ([2, 0, 0, 0], [0, 1]);
    let legacy = [&version[..], &[0], &body].concat();
    let marked = [&version[..], &segwit, &[0], &body].concat();
    for raw in [legacy, marked] {
        assert!(ParsedTx::parse(&raw).is_err());
    }
}

// --- what is unusual and right ---

#[test]
fn honest_transactions_that_look_odd_may_be_sent() {
    let world = World::new(&[60_000, 20_000]);
    let first = world.first(OpenChain::None);
    let to_other = || paid(notebooks()[1].address(RECEIVE, 1).unwrap().spk, 5_000);
    let own = Role::Own {
        notebook: 1,
        place: Place { chain: 0, index: 1 },
    };
    let public = |to: Vec<Paid>| {
        let outs = to.iter().map(out).collect();
        let draft = Draft::public(first, outs, TEXT, None).unwrap();
        (world.build(&draft, 0, 2, 0), Plan::Public(TEXT, to, None))
    };

    // One recipient twice, with one amount and with two.
    for second in [294, 700] {
        let (sent, plan) = public(vec![bo(294), bo(second)]);
        assert_eq!(world.read(&sent, &plan.meant()).problems(), []);
    }

    // The other notebook, also saved as a contact, in a note and in a payment.
    let (sent, plan) = public(vec![to_other()]);
    for named in [false, true] {
        let facts = world.read_with(&sent, &plan.meant(), |known| {
            if named {
                known.contact = &|_| Some("My savings".into());
            }
        });
        assert_eq!(facts.problems(), []);
        assert_eq!(facts.outputs()[0].role, own);
        assert_eq!(facts.leaving(), Some(sent.fee));
    }
    let to = out(&to_other());
    let pay = |fee, coins: &[Coin], keep: &[Outpoint]| {
        let pay = Payment {
            to: &to,
            coins,
            cards: Cards::Next(0),
            chain: OpenChain::None,
            has_card: false,
            keep,
        };
        let tx = world.with_facts(|f| payment(&pay, script(CHANGE, 0), rate(fee), 0, f));
        world.signed(&tx.unwrap(), Some(0))
    };
    let paying = Plan::Payment(vec![to_other()], false);
    let old = pay(2, &world.unspent, &[]);
    assert_eq!(world.read(&old, &paying.meant()).problems(), []);

    // A payment and a note again, with a higher fee.
    let kept = ParsedTx::parse(&old.raw).unwrap().inputs()[0].spends;
    let new = pay(9, &world.unspent, &[kept]);
    assert!(new.fee > old.fee);
    assert_eq!(world.read(&new, &paying.meant()).problems(), []);
    let (old, plan) = public(vec![bo(294)]);
    let step = ParsedTx::parse(&old.raw).unwrap();
    let coins = &world.unspent;
    let again = world.with_facts(|f| replacement_input(&step, coins, Cards::Next(0), f));
    let draft = Draft::to_replace(&step, again.unwrap(), coins).unwrap();
    let new = world.build(&draft, 0, 9, 0);
    assert!(new.fee > old.fee);
    assert_eq!(world.read(&new, &plan.meant()).problems(), []);

    // An end that pays several, one of them twice and once more with the rest.
    let payouts = vec![bo(1_000), to_other(), bo(1_000), paid(stranger(), 700)];
    let outs = payouts.iter().map(out).collect();
    let asked = world.with_facts(|f| end_input(OpenChain::None, coins, Cards::Next(0), rate(1), f));
    let Ok(EndInput::Use(last)) = asked else {
        panic!("{asked:?}")
    };
    let rest_to = bo(0).script;
    let ended = world.with_facts(|f| end(last, coins, outs, rest_to.clone(), rate(2), 0, f));
    let sent = world.signed(&ended.unwrap().transaction, None);
    let facts = world.read(&sent, &Plan::End(payouts, rest_to).meant());
    assert_eq!(facts.problems(), []);
    assert_eq!(facts.leaving(), Some(80_000 - 5_000));
}

// --- the content ---

#[test]
fn the_text_is_the_one_that_was_meant() {
    let world = World::new(&[60_000]);
    let first = world.first(OpenChain::None);
    let draft = Draft::public(first, vec![], "one\r\ntwo", None).unwrap();
    let sent = world.build(&draft, 0, 2, 0);
    let problems = |text: &'static str| {
        let facts = world.read(&sent, &Plan::Public(text, vec![], None).meant());
        assert!(matches!(facts.what(), What::Public { text, .. } if text.as_str() == "one\ntwo"));
        facts.problems().to_vec()
    };
    assert_eq!(problems("one\r\ntwo"), []);
    assert_eq!(problems("one\ntwo"), []);
    for other in ["one\ntwo ", "one two", "One\ntwo", "", "one\0two"] {
        assert_eq!(problems(other), [Problem::Text], "{other:?}");
    }
}

#[test]
fn the_card_and_its_promise_are_the_ones_that_were_meant() {
    let world = &cases().0;
    let promised = people().own_with_promise.card();
    let differs = [Problem::CardRecord];
    let read = |name: &str, meant: Meant<'_>| world.read(&case(name).sent, &meant);

    assert_eq!(read("card", Meant::Card(promised)).problems(), differs);
    let hash = read("card hash", Meant::CardHash(promised));
    assert_eq!(hash.problems(), differs);
    assert!(matches!(hash.what(), What::CardHash(h) if h.card.is_none()));
    let public = |behind| Meant::Public {
        text: TEXT,
        to: &[],
        behind,
    };
    for (name, behind) in [
        ("public, card hash", Some(MeantBehind::CardHash(promised))),
        ("public, card hash", None),
        ("public, pointer", Some(MeantBehind::CardPointer([6; 32]))),
        ("public, pointer", Some(MeantBehind::CardHash(promised))),
    ] {
        assert_eq!(read(name, public(behind)).problems(), differs, "{name}");
    }
    // The card would show the name and the mailbox to everybody, its hash does not.
    let open = read("card", Meant::CardHash(people().own.card()));
    assert_eq!(open.problems(), [Problem::OtherKind]);

    let fresh = World::new(&[60_000]);
    let first = fresh.first(OpenChain::None);
    let draft = Draft::card(first, &people().own_with_promise).unwrap();
    let facts = fresh.read(&fresh.build(&draft, 0, 2, 0), &Meant::Card(promised));
    assert!(facts.may_be_sent());
    assert!(matches!(facts.what(), What::Card(card) if card.has_promise()));
}

#[test]
fn a_missing_or_added_password_stops_it() {
    let world = &cases().0;
    for (name, other) in [
        ("to myself", Plan::Myself(true)),
        ("to myself, password", Plan::Myself(false)),
        (
            "to contacts",
            Plan::ToContacts(vec![bo(294), cy(400)], true),
        ),
        (
            "to contacts, password",
            Plan::ToContacts(vec![bo(294), cy(400)], false),
        ),
        ("later note", Plan::ToContacts(vec![bo(302)], true)),
        (
            "later note, password",
            Plan::ToContacts(vec![bo(303)], false),
        ),
    ] {
        let facts = world.read(&case(name).sent, &other.meant());
        assert_eq!(facts.problems(), [Problem::Password], "{name}");
    }
}

/// Every kind of damage to the data outputs, signed all the same.
#[test]
fn malformed_and_cut_data_outputs_stop_it() {
    let world = &cases().0;
    let script_of = |payload: &[u8]| ScriptBuf::from_bytes(data_script(payload).unwrap());
    let read = |name: &str, edit: &dyn Fn(&mut Transaction)| {
        let case = case(name);
        let sent = world.made_wrong(&case.sent, |tx| edit(tx));
        others(&world.read(&sent, &case.plan.meant())).to_vec()
    };
    let not_a_note = Problem::CannotSend(CannotSend::NotANote);

    let money = read("public", &|tx| tx.output[3].value = Amount::from_sat(1));
    assert_eq!(money, [not_a_note, Problem::DataOutput(3)]);
    let two_pushes = read("public", &|tx| {
        let twice = [tx.output[3].script_pubkey.as_bytes(), &[1, 65]].concat();
        tx.output[3].script_pubkey = twice.into();
    });
    assert_eq!(two_pushes, [not_a_note, Problem::DataOutput(3)]);
    let control = read("public", &|tx| {
        tx.output[3].script_pubkey = script_of(b"a\0b");
    });
    assert_eq!(control, [not_a_note]);
    // A private note whose marker is gone is bytes in public, not a private note.
    let no_marker = read("to myself", &|tx| {
        let payload = tx.output[1].script_pubkey.as_bytes()[2..].to_vec();
        tx.output[1].script_pubkey = script_of(&payload[1..]);
    });
    assert_eq!(no_marker, [not_a_note]);

    // A piece of a record that lost its end still reads as a sealed note.
    let shorter = read("to contacts", &|tx| {
        let payload = tx.output[4].script_pubkey.as_bytes()[3..].to_vec();
        tx.output[4].script_pubkey = script_of(&payload[..79]);
    });
    assert_eq!(shorter, [Problem::DataOutput(4)]);
    let cut = read("to contacts", &|tx| tx.output.truncate(5));
    let damaged = CannotSend::CannotRead(CannotRead::Damaged);
    assert_eq!(cut, [Problem::CannotSend(damaged)]);
    let longer = read("public", &|tx| {
        let text = [&[0x6a, 0x4c, 81][..], &[b'a'; 81]].concat();
        tx.output[3].script_pubkey = text.into();
    });
    assert_eq!(longer, [Problem::Text, Problem::DataOutput(3)]);

    let bad_card = read("card", &|tx| {
        let mut script = tx.output[1].script_pubkey.to_bytes();
        // The network: marker, version and kind stand before it.
        script[3 + 3] = 0;
        tx.output[1].script_pubkey = script.into();
    });
    assert_eq!(bad_card, [Problem::CannotSend(CannotSend::BadCard)]);
}

// --- the recipients and the change ---

#[test]
fn the_recipients_are_those_who_were_meant() {
    let world = &cases().0;
    let private = |to: Vec<Paid>| {
        let meant = Plan::ToContacts(to, false);
        let facts = world.read(&case("to contacts").sent, &meant.meant());
        facts.problems().to_vec()
    };
    let public = |to: Vec<Paid>| {
        let meant = Plan::Public(TEXT, to, None);
        let facts = world.read(&case("public").sent, &meant.meant());
        facts.problems().to_vec()
    };
    let other = || paid(stranger(), 5_000);

    assert_eq!(private(vec![cy(400), bo(294)]), [Problem::RecipientOrder]);
    assert_eq!(public(vec![other(), bo(294)]), []);
    assert_eq!(private(vec![bo(294)]), [Problem::NotMeant(1)]);
    assert_eq!(public(vec![other()]), [Problem::NotMeant(0)]);
    assert_eq!(
        private(vec![bo(294), cy(400), other()]),
        [Problem::RecipientMissing(2)]
    );
    assert_eq!(
        public(vec![bo(294), cy(400), other()]),
        [Problem::RecipientMissing(1)]
    );
    assert_eq!(
        private(vec![bo(294), cy(401)]),
        [Problem::RecipientAmount(1)]
    );
    assert_eq!(
        public(vec![bo(295), other()]),
        [Problem::RecipientAmount(0)]
    );
    // Meant twice, paid once.
    assert_eq!(
        public(vec![bo(1), bo(294), other()]),
        [Problem::RecipientMissing(0)]
    );
    // Somebody else instead.
    assert_eq!(
        private(vec![bo(294), paid(vec![0; 22], 400)]),
        [Problem::RecipientMissing(1), Problem::NotMeant(1)]
    );

    let end = case("end");
    let Plan::End(_, rest_to) = &end.plan else {
        panic!()
    };
    let ended = |to: &[Paid], rest_to: &[u8]| {
        let facts = world.read(&end.sent, &Meant::End { to, rest_to });
        facts.problems().to_vec()
    };
    assert_eq!(ended(&[bo(999)], rest_to), [Problem::RecipientAmount(0)]);
    assert_eq!(ended(&[], rest_to), [Problem::NotMeant(0)]);
    assert_eq!(
        ended(&[bo(1_000)], &stranger()),
        [Problem::RecipientMissing(1), Problem::NotMeant(1)]
    );
}

#[test]
fn an_output_that_nobody_knows_stops_every_kind() {
    let (world, cases) = cases();
    let nobody = [&[0, 20][..], &[9; 20]].concat();
    for case in cases {
        // In front, where a recipient stands.
        let sent = world.made_wrong(&case.sent, |tx| {
            let change = tx.output.iter().position(|o| o.value.to_sat() > 2_000);
            let (sats, taken) = (Amount::from_sat(1_000), change.unwrap());
            tx.output[taken].value -= sats;
            tx.output.insert(
                0,
                bitcoin::TxOut {
                    value: sats,
                    script_pubkey: nobody.clone().into(),
                },
            );
        });
        let facts = world.read(&sent, &case.plan.meant());
        let problems = facts.problems();
        assert!(
            problems.contains(&Problem::UnknownAddress(0)),
            "{}",
            case.name
        );
        assert_eq!(facts.outputs()[0].role, Role::Unknown, "{}", case.name);
        assert_eq!(facts.fee(), Some(case.sent.fee));
    }
    // And nothing else is wrong with it.
    let pays_two = case("public");
    let meant = Plan::Public(TEXT, vec![bo(294)], None);
    let facts = world.read(&pays_two.sent, &meant.meant());
    assert_eq!(facts.problems(), [Problem::UnknownAddress(1)]);
}

#[test]
fn the_change_goes_to_the_reserved_address() {
    let world = &cases().0;
    let public = case("public");
    let elsewhere = |script: Vec<u8>, meant: &Plan| {
        let sent = world.made_wrong(&public.sent, |tx| {
            tx.output[2].script_pubkey = script.into();
        });
        let facts = world.read(&sent, &meant.meant());
        (facts.outputs()[2].role.clone(), others(&facts).to_vec())
    };
    let place = Place { chain: 1, index: 3 };
    // An own address that is not the reserved one, in this notebook and in another.
    for (n, notebook) in (0u32..).zip(notebooks()) {
        let (role, problems) = elsewhere(notebook.address(CHANGE, 3).unwrap().spk, &public.plan);
        assert_eq!(role, Role::Own { notebook: n, place });
        assert_eq!(problems, [Problem::Change(2), Problem::NotMeant(2)]);
    }
    // Where the change stands nobody is a recipient, also not one who was meant.
    let change = 60_000 - 294 - 5_000 - public.sent.fee;
    let to = vec![bo(294), paid(stranger(), 5_000), cy(change)];
    for plan in [&public.plan, &Plan::Public(TEXT, to, None)] {
        let (role, problems) = elsewhere(cy(0).script, plan);
        assert_eq!(role, Role::Unknown);
        assert!(problems.contains(&Problem::Change(2)));
        assert!(problems.contains(&Problem::UnknownAddress(2)));
    }

    let no_index = world.read_with(&public.sent, &public.plan.meant(), |known| {
        known.change_index = None;
    });
    assert!(no_index.problems().contains(&Problem::Change(2)));
    // A payment has a change only if it goes to that address.
    let paid = case("payment");
    let facts = world.read_with(&paid.sent, &paid.plan.meant(), |known| {
        known.change_index = Some(5);
    });
    assert_eq!(facts.problems(), [Problem::NotMeant(1)]);
}

#[test]
fn an_own_address_is_derived_again() {
    let world = &cases().0;
    let end = case("end");
    let facts = world.read_with(&end.sent, &end.plan.meant(), |known| {
        known.own = &|_| Some((&notebooks()[1], Place { chain: 0, index: 2 }));
    });
    // It was meant, so it is a recipient, and its money leaves.
    assert_eq!(facts.outputs()[1].role, Role::Recipient { name: None });
    let paid = facts.outputs().iter().map(|o| o.sats).sum::<u64>();
    assert_eq!(facts.leaving(), Some(paid + end.sent.fee));
}

// --- the inputs ---

#[test]
fn a_wrong_amount_is_a_problem_and_never_a_wrong_fee() {
    let (world, cases) = cases();
    for case in cases {
        let mut wrong = world.clone();
        let spent = ParsedTx::parse(&case.sent.raw).unwrap().inputs()[0].spends;
        let coin = wrong.coins.iter_mut().find(|c| c.outpoint == spent);
        coin.unwrap().sats += 1;
        // Against the transaction that made the coin, then against the signature alone.
        for problem in [Problem::Amount(0), Problem::Signature(0)] {
            let facts = wrong.read(&case.sent, &case.plan.meant());
            assert_eq!(facts.problems(), [problem], "{}", case.name);
            assert_eq!((facts.fee(), facts.leaving()), (None, None));
            assert_eq!(facts.inputs()[0].sats, None);
            wrong.txs.clear();
        }
    }
}

#[test]
fn without_the_transaction_before_it_the_signature_is_enough() {
    let (world, cases) = cases();
    let mut alone = world.clone();
    alone.txs.clear();
    for case in cases {
        let facts = alone.read(&case.sent, &case.plan.meant());
        assert_eq!(facts.problems(), [], "{}", case.name);
        assert_eq!(facts.fee(), Some(case.sent.fee));
    }
}

#[test]
fn the_transaction_before_it_has_the_last_word() {
    let world = &cases().0;
    let public = case("public");
    let meant = public.plan.meant();
    let (other, longer) = (World::new(&[1]), World::new(&[60_000, 20_000, 7]));
    for wrong in [&other, &longer] {
        // Another transaction than the one that was asked for.
        let mut world = world.clone();
        world.lie = wrong.txs.values().next().cloned();
        let facts = world.read(&public.sent, &meant);
        assert_eq!(facts.problems(), [Problem::Amount(0)]);
        assert_eq!(facts.fee(), None);
    }
}

#[test]
fn every_coin_is_one_of_this_notebook() {
    let world = &cases().0;
    let public = case("public");
    let meant = public.plan.meant();
    let mut wrong = world.clone();
    wrong.coins.clear();
    // The amount is known from the transaction before it, and it is still not ours.
    let facts = wrong.read(&public.sent, &meant);
    assert_eq!(facts.problems(), [Problem::NotOurCoin(0)]);
    assert_eq!(facts.fee(), Some(public.sent.fee));
    assert_eq!(facts.inputs()[0].place, None);
    wrong.txs.clear();
    let facts = wrong.read(&public.sent, &meant);
    let both = [Problem::NotOurCoin(0), Problem::AmountUnknown(0)];
    assert_eq!(facts.problems(), both);
    assert_eq!((facts.fee(), facts.fee_per_kvb()), (None, None));

    // The caller says a wrong place, or it is the coin of another notebook.
    let mut wrong = world.clone();
    wrong.coins[0].place.index = 3;
    let facts = wrong.read(&public.sent, &meant);
    assert_eq!(facts.problems(), [Problem::NotOurCoin(0)]);
    assert_eq!(facts.fee(), None);
    wrong.txs.clear();
    let facts = wrong.read(&public.sent, &meant);
    assert_eq!(facts.problems(), [Problem::Signature(0)]);
    let facts = world.read_with(&public.sent, &meant, |known| {
        known.notebook = &notebooks()[1];
    });
    assert!(facts.problems().contains(&Problem::NotOurCoin(0)));
}

#[test]
fn a_transaction_that_was_changed_after_signing_does_not_pass() {
    let world = &cases().0;
    let public = case("public");
    let meant = public.plan.meant();
    let problems = |edit: &dyn Fn(&mut Transaction)| {
        let mut tx: Transaction = bitcoin::consensus::deserialize(&public.sent.raw).unwrap();
        edit(&mut tx);
        let sent = Sent {
            raw: bitcoin::consensus::serialize(&tx),
            ..public.sent.clone()
        };
        world.read(&sent, &meant).problems().to_vec()
    };
    let unsigned = [Problem::NotWhatWasBuilt, Problem::Signature(0)];
    assert_eq!(problems(&|_| {}), []);
    assert_eq!(problems(&|tx| tx.input[0].witness.clear()), unsigned);
    assert_eq!(problems(&|tx| tx.input[0].witness.push([1])), unsigned);
    assert_eq!(problems(&|tx| tx.version.0 = 1), unsigned);
    assert_eq!(problems(&|tx| tx.input[0].sequence.0 -= 1), unsigned);
    // The signature does not cover this one, and nodes refuse it.
    let script_sig = |tx: &mut Transaction| tx.input[0].script_sig = vec![0].into();
    assert_eq!(problems(&script_sig), unsigned);
}

/// No byte of the transaction can change and it is still sent, nor can one be missing.
#[test]
fn every_byte_counts() {
    let world = &cases().0;
    let later = case("later note");
    let built = later.sent.built.as_ref().unwrap();
    let known = Lookups {
        notebook: &notebooks()[0],
        coins: &world.coins,
        change_index: later.sent.change,
        transaction: &|id| world.txs.get(id),
        own: &|script| own_place(script),
        contact: &|script| contact_name(script),
        chain: later.sent.chain,
        has_card: true,
        tip: None,
    };
    let goes = |raw: &[u8]| {
        read(raw, built, &later.plan.meant(), &known).is_ok_and(|facts| facts.may_be_sent())
    };
    let raw = &later.sent.raw;
    assert!(goes(raw));
    for i in 0..raw.len() {
        for bit in [0x01, 0x80] {
            let mut other = raw.clone();
            other[i] ^= bit;
            assert!(!goes(&other), "byte {i}");
        }
        assert!(!goes(&raw[..i]));
    }
    assert!(!goes(&[raw, &[0][..]].concat()));
}

#[test]
fn amounts_that_cannot_be_and_a_coin_spent_twice() {
    let world = &cases().0;
    let public = case("public");
    let read = |edit: &dyn Fn(&mut Transaction)| {
        let sent = world.made_wrong(&public.sent, |tx| edit(tx));
        world.read(&sent, &public.plan.meant())
    };
    for sats in [60_000, u64::MAX] {
        let facts = read(&|tx| tx.output[2].value = Amount::from_sat(sats));
        assert_eq!(others(&facts), [Problem::Amounts]);
        assert_eq!((facts.fee(), facts.leaving()), (None, None));
    }
    let twice = read(&|tx| {
        let again = tx.input[0].clone();
        tx.input.push(again);
    });
    assert_eq!(others(&twice), [Problem::CoinTwice(1)]);
}

// --- warnings ---

#[test]
fn a_high_fee_and_a_later_lock_time_are_warnings() {
    let world = World::new(&[900_000]);
    let first = world.first(OpenChain::None);
    let draft = Draft::public(first, vec![], TEXT, None).unwrap();
    let plan = Plan::Public(TEXT, vec![], None);
    let read = |fee, lock_time, tip| {
        let sent = world.build(&draft, 0, fee, lock_time);
        let facts = world.read_with(&sent, &plan.meant(), |known| known.tip = tip);
        assert!(facts.may_be_sent());
        (facts.lock_time(), facts.warnings().to_vec())
    };
    let tip = Some(800_000);
    // The rate is over the signed size, which is at most what the fee was made for.
    assert_eq!(read(490, 0, tip), (LockTime::None, vec![]));
    assert_eq!(read(500, 0, tip), (LockTime::None, vec![Warning::HighFee]));
    let height = |h| LockTime::Height(h);
    assert_eq!(read(2, 800_000, tip), (height(800_000), vec![]));
    let locked = vec![Warning::LockedUntilHeight(800_001)];
    assert_eq!(read(2, 800_001, tip), (height(800_001), locked));
    assert_eq!(read(2, 800_001, None), (height(800_001), vec![]));
    let time = 500_000_000;
    let locked = vec![Warning::LockedUntilTime(time)];
    assert_eq!(read(2, time, tip), (LockTime::Time(time), locked));
}

// --- the vectors ---

fn vectors() -> Value {
    serde_json::from_str(include_str!("../../docs/note-format-vectors.json")).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    hex::decode(value.as_str().unwrap()).unwrap()
}

/// The verdicts of 4.4 and 6.4, over transactions that are not signed.
#[test]
fn the_vectors_of_the_shape_are_read_as_what_they_are() {
    let all = vectors();
    let rows = all["shapes"].as_array().unwrap();
    let world = World::new(&[60_000]);
    for row in rows {
        let input = bitcoin::TxIn::default();
        let output = row["outputs"].as_array().unwrap().iter();
        let tx = Transaction {
            version: bitcoin::transaction::Version::TWO,
            lock_time: bitcoin::absolute::LockTime::ZERO,
            input: vec![input; row["inputs"].as_u64().unwrap() as usize],
            output: output
                .map(|o| bitcoin::TxOut {
                    value: Amount::from_sat(o["sats"].as_u64().unwrap()),
                    script_pubkey: bytes(&o["script"]).into(),
                })
                .collect(),
        };
        let sent = Sent {
            raw: bitcoin::consensus::serialize(&tx),
            built: None,
            change: Some(0),
            fee: 0,
            chain: OpenChain::None,
            has_card: false,
        };
        let facts = world.read(&sent, &Plan::Myself(false).meant());
        let verdict = match facts.what() {
            What::Public { .. } => "public-note",
            What::ToContacts { .. } => "private-note",
            What::Myself { .. } => "private-self-note",
            What::Card(_) => "card",
            What::CardHash(_) => "card-hash",
            What::Payment { keeps_chain: false } => "payment",
            What::Payment { keeps_chain: true } => "payment-that-keeps-the-chain",
            What::End => "end",
            What::CannotSend(CannotSend::NotANote) => "not-a-note",
            What::CannotSend(_) => "cannot-read",
        };
        assert_eq!(verdict, row["verdict"], "{}", row["what"]);
        let stops = matches!(facts.what(), What::CannotSend(_));
        let named = |p: &Problem| matches!(p, Problem::CannotSend(_));
        assert_eq!(facts.problems().iter().any(named), stops);
        assert!(!facts.may_be_sent());
    }
    assert_eq!(rows.len(), 47);
}

/// A notebook of the vectors, with the coins that `txs` pay it.
struct Vector {
    notebook: Notebook,
    places: HashMap<Vec<u8>, Place>,
    txs: HashMap<Txid, ParsedTx>,
    coins: Vec<Coin>,
}

impl Vector {
    fn new<'a>(key: &Value, txs: impl Iterator<Item = &'a Value>) -> Self {
        let secp = Secp256k1::new();
        let master = Xpriv::new_master(bitcoin::Network::Regtest, &bytes(&key["bip32_seed"]));
        let number = key["notebook"].as_u64().unwrap() as u32;
        let path = [84, 1, number].map(|i| ChildNumber::from_hardened_idx(i).unwrap());
        let account = master.unwrap().derive_priv(&secp, &path).unwrap();
        let xpub = Xpub::from_priv(&secp, &account);
        let notebook = Notebook::from_account_xpub(&xpub, None, NET).unwrap();
        let mut places = HashMap::new();
        for (chain, index) in (0..2).flat_map(|c| (0..12).map(move |i| (c, i))) {
            let spk = notebook.address(chain as usize, index).unwrap().spk;
            places.insert(spk, Place { chain, index });
        }
        let txs: HashMap<_, _> = txs
            .map(|raw| ParsedTx::parse(&bytes(raw)).unwrap())
            .map(|tx| (tx.txid(), tx))
            .collect();
        let mut coins = Vec::new();
        for tx in txs.values() {
            for (vout, output) in tx.outputs().iter().enumerate() {
                if let Some(place) = places.get(&output.script_pubkey) {
                    coins.push(Coin {
                        outpoint: tx.outpoint(vout).unwrap(),
                        sats: output.value,
                        place: *place,
                        confirmed: true,
                    });
                }
            }
        }
        Vector {
            notebook,
            places,
            txs,
            coins,
        }
    }

    /// As the notebook that has just signed it. The change is where 4.1 puts it.
    fn read(&self, raw: &Value, meant: &Meant<'_>) -> Result<Facts, Error> {
        let raw = bytes(raw);
        let tx = ParsedTx::parse(&raw).unwrap();
        let change = match shape(&tx) {
            Shape::WithChange { change, .. } => Some(change),
            Shape::Payment => tx.outputs().len().checked_sub(1),
            _ => None,
        };
        let place = change.and_then(|i| self.places.get(&tx.outputs()[i].script_pubkey));
        // A step goes on at input 0, anything else leaves the chain alone.
        let chain = match classify(&tx) {
            Class::Payment => OpenChain::None,
            _ => OpenChain::At(tx.inputs()[0].spends),
        };
        let known = Lookups {
            notebook: &self.notebook,
            coins: &self.coins,
            change_index: place.filter(|p| p.chain == 1).map(|p| p.index),
            transaction: &|id| self.txs.get(id),
            own: &|script| Some((&self.notebook, *self.places.get(script)?)),
            contact: &|_| None,
            chain,
            has_card: true,
            tip: None,
        };
        facts_of(&raw, None, meant, &known)
    }
}

#[test]
fn the_chain_of_the_vectors_is_read_by_the_notebook_that_wrote_it() {
    let all = vectors();
    let txs = &all["chain"]["transactions"];
    let ana = Vector::new(&all["keys"][0], txs.as_object().unwrap().values());
    let card = notes_core::note_format::card::UncheckedCard::new(&bytes(&all["card"]["card"]));
    let card = card.check(NET).unwrap();
    let mailbox = bytes(&all["keys"][1]["script_0_0"]);
    let payee: Vec<u8> = ParsedTx::parse(&bytes(&txs["t4 end"])).unwrap().outputs()[0]
        .script_pubkey
        .clone();
    let to_bo = [paid(mailbox, 294)];
    let to_payee = [paid(payee.clone(), 5_000)];
    let public = |text, to| Meant::Public {
        text,
        to,
        behind: None,
    };
    let good = [
        ("t0 card hash", Meant::CardHash(&card), 1_000),
        ("t1 public note", public("Hello Bo", &to_bo), 706),
        (
            "t2 payment",
            Meant::Payment {
                to: &to_payee,
                keeps_chain: true,
            },
            1_000,
        ),
        (
            "t3 private note",
            Meant::ToContacts {
                to: &to_bo,
                password: false,
            },
            6_706,
        ),
        (
            "t4 end",
            Meant::End {
                to: &[],
                rest_to: &payee,
            },
            1_000,
        ),
        (
            "t1 change paid to A itself, no data",
            Meant::Payment {
                to: &[],
                keeps_chain: false,
            },
            500,
        ),
    ];
    for (name, meant, fee) in &good {
        let facts = ana.read(&txs[*name], meant).unwrap();
        assert_eq!(others(&facts), [], "{name}");
        assert_eq!(facts.fee(), Some(*fee), "{name}");
    }
    for (name, signed) in [
        ("outputs changed after signing", false),
        ("signed by another key", false),
        ("signed with SIGHASH_NONE", false),
        ("last signature byte changed", false),
        ("invented step after t0", false),
        ("t2 card 1, kind 03", true),
        ("t2 of an unknown kind", true),
        ("t4 end, then another data output", true),
    ] {
        let facts = ana
            .read(&txs[name], &Meant::Myself { password: false })
            .unwrap();
        let refused = facts.problems().contains(&Problem::Signature(0));
        assert_eq!(refused, !signed, "{name}");
        assert_eq!(facts.fee().is_some(), signed, "{name}");
        assert!(!facts.may_be_sent());
    }
    // With a place for witnesses and none in it: nodes do not read that at all.
    for name in ["made-up spend without data", "t0 without a signature"] {
        assert!(ana.read(&txs[name], &good[0].1).is_err(), "{name}");
    }
}

#[test]
fn the_pair_notes_of_the_vectors_are_private_notes_to_one_contact() {
    let all = vectors();
    let group = &all["pair_notes"];
    let (setups, notes) = (&group["setups"], &group["notes"]);
    let (setups, notes) = (setups.as_array().unwrap(), notes.as_array().unwrap());
    let before = setups
        .iter()
        .flat_map(|s| [&s["transaction"], &s["before_it"]]);
    let ana = Vector::new(&all["keys"][0], before.chain([&group["start"]]));
    let to = [paid(bytes(&all["keys"][1]["script_0_0"]), 294)];
    let mut rows = Vec::new();
    rows.extend(setups.iter().map(|s| (&s["transaction"], false, false)));
    for note in notes {
        let password = note["password"].is_string();
        rows.push((&note["transaction"], password, true));
        rows.push((&note["with_a_higher_fee"], password, true));
    }
    assert_eq!(rows.len(), 2 + 2 * notes.len());
    for (raw, password, with_earlier_key) in rows {
        let facts = ana
            .read(raw, &Meant::ToContacts { to: &to, password })
            .unwrap();
        assert_eq!(others(&facts), []);
        let what = What::ToContacts {
            recipients: 1,
            password,
            with_earlier_key,
        };
        assert_eq!(*facts.what(), what);
    }
}
