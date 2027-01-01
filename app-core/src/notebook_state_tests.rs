//! Tests of `notebook_state`: published test phrases, signed transactions of a made-up chain,
//! and a server that can be told to lie. The tests of `notebook_send` use the same world.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use bitcoin::hashes::Hash;
use notes_core::note_format::build::{end, pay_to_notebook, payment, Draft, FeeRate, Payment};
use notes_core::note_format::card::Card;
use notes_core::note_format::coins::{end_input, note_input, Cards, Coin, EndInput, FirstInput, NoteInput, Place as At};
use notes_core::note_format::inner::{Introduce, SenderCard};
use notes_core::note_format::own_cards::OwnCard;
use notes_core::note_format::pair_note::{usable_pair_key, PlacedSetup};
use notes_core::note_format::shape::classify;
use notes_core::pq::PwCost;
use notes_core::tx::TxOut;
use notes_core::Network;
use serde_json::Value;

use super::*;
use crate::chain::places::{txid_from_hex, BlockPlace};
use crate::chain::{AddrStats, EsploraTx};
use crate::identity::{index_fp8, parse_key_material, KeyMaterial};
use crate::notebook_confirm::{Lookups, Meant};
use crate::notebook_keys::CardsToMake;
use crate::notebook_scan::{scan_notebook, search_notebook, NeverUsed, NotebookSource, Reach};
use crate::notebook_store::{Change, Files, Index, Opened as OpenedBook, Read};
use crate::notebook_tx::sign;

const ANAS: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const BOS: &str = "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong";
pub(crate) const NET: Network = Network::Regtest;
pub(crate) const TIP: u32 = 1_000;
pub(crate) const PASSWORD: Option<(&str, PwCost)> = Some(("correct horse", PwCost::Standard));

// --- four notebooks of two people ---

pub(crate) const ANA: usize = 0;
pub(crate) const BO: usize = 1;
/// Ana's second notebook, and Bo's.
pub(crate) const ANA2: usize = 2;
pub(crate) const CY: usize = 3;

pub(crate) struct Who {
    pub(crate) material: KeyMaterial,
    pub(crate) keys: NotebookKeys,
    pub(crate) own: OwnCards,
    pub(crate) places: BTreeMap<Vec<u8>, At>,
}

pub(crate) fn who(n: usize) -> &'static Who {
    static MADE: [OnceLock<Who>; 4] = [const { OnceLock::new() }; 4];
    MADE[n].get_or_init(|| {
        let material = parse_key_material(if n.is_multiple_of(2) { ANAS } else { BOS }, NET).unwrap();
        let keys = NotebookKeys::from_key(&material, NET, n as u32 / 2).unwrap();
        let own = CardsToMake::of(&material, keys.notebook()).unwrap().make().unwrap();
        let all = (0..2).flat_map(|chain| (0..230).map(move |index| At { chain, index }));
        let script = |at: &At| keys.notebook().address(at.chain as usize, at.index).unwrap().spk;
        let places = all.map(|at| (script(&at), at)).collect();
        Who { material, keys, own, places }
    })
}

pub(crate) fn script(n: usize, chain: usize, index: u32) -> Vec<u8> {
    who(n).keys.notebook().address(chain, index).unwrap().spk
}

pub(crate) fn stranger() -> Vec<u8> {
    [&[0, 20][..], &[7; 20]].concat()
}

fn names(n: usize) -> &'static str {
    ["Ana", "Bo", "Ana again", "Cy"][n]
}

pub(crate) fn card(n: usize, number: u8, promise: bool) -> OwnCard {
    who(n).own.card(number, names(n), promise).unwrap()
}

fn out(script_pubkey: Vec<u8>, value: u64) -> TxOut {
    TxOut { value, script_pubkey }
}

pub(crate) fn rate(sats: u64) -> FeeRate {
    FeeRate::per_vb(sats).unwrap()
}

/// Block and place in it.
pub(crate) type Where = Option<(u32, u32)>;

#[derive(Clone)]
pub(crate) struct Tx {
    pub(crate) raw: Vec<u8>,
    pub(crate) tx: ParsedTx,
    pub(crate) at: Where,
}

/// What one of them can spend and has written.
#[derive(Clone)]
pub(crate) struct Side {
    pub(crate) coins: Vec<Coin>,
    pub(crate) chain: OpenChain,
    pub(crate) change: u32,
    pub(crate) written: WrittenCards,
}

#[derive(Clone)]
pub(crate) struct World {
    pub(crate) txs: Vec<Tx>,
    pub(crate) sides: Vec<Side>,
}

impl World {
    /// Somebody pays four top-up addresses of each.
    pub(crate) fn new() -> Self {
        let mut world = World { txs: Vec::new(), sides: Vec::new() };
        for n in 0..4 {
            let outputs = (0..4).map(|i| out(script(n, RECEIVE, 2 * i + 1), 100_000 - u64::from(i))).collect();
            let id = world.funding(n as u8, outputs, Some((100, n as u32 + 1)));
            let coin = |i: u32| Coin {
                outpoint: world.tx(&id).outpoint(i as usize).unwrap(),
                sats: 100_000 - u64::from(i),
                place: At { chain: 0, index: 2 * i + 1 },
                confirmed: true,
            };
            let coins = (0..4).map(coin).collect();
            let written = WrittenCards::new(NET);
            world.sides.push(Side { coins, chain: OpenChain::None, change: 0, written });
        }
        world
    }

    pub(crate) fn funding(&mut self, from: u8, outputs: Vec<TxOut>, at: Where) -> Txid {
        let output = outputs.into_iter().map(|o| bitcoin::TxOut {
            value: bitcoin::Amount::from_sat(o.value),
            script_pubkey: o.script_pubkey.into(),
        });
        let spends = bitcoin::OutPoint { txid: bitcoin::Txid::from_byte_array([from + 1; 32]), vout: 0 };
        let tx = bitcoin::Transaction {
            version: bitcoin::transaction::Version::TWO,
            lock_time: bitcoin::absolute::LockTime::ZERO,
            input: vec![bitcoin::TxIn { previous_output: spends, ..Default::default() }],
            output: output.collect(),
        };
        self.put(bitcoin::consensus::serialize(&tx), at)
    }

    pub(crate) fn put(&mut self, raw: Vec<u8>, at: Where) -> Txid {
        let tx = ParsedTx::parse(&raw).unwrap();
        let id = tx.txid();
        self.txs.push(Tx { raw, tx, at });
        id
    }

    pub(crate) fn get(&self, id: &Txid) -> Option<&Tx> {
        self.txs.iter().find(|t| t.tx.txid() == *id)
    }

    pub(crate) fn tx(&self, id: &Txid) -> &ParsedTx {
        &self.get(id).unwrap().tx
    }

    pub(crate) fn is_at(&mut self, id: &Txid, at: Where) {
        self.txs.iter_mut().find(|t| t.tx.txid() == *id).unwrap().at = at;
    }

    pub(crate) fn without(&self, id: &Txid) -> Self {
        let mut world = self.clone();
        world.txs.retain(|t| t.tx.txid() != *id);
        world
    }

    fn with_facts<T>(&self, n: usize, ask: impl FnOnce(&Facts<'_>) -> T) -> T {
        self.with_checked(n, &[], ask)
    }

    fn with_checked<T>(&self, n: usize, checked: &[Txid], ask: impl FnOnce(&Facts<'_>) -> T) -> T {
        ask(&Facts {
            transaction: &|id| self.get(id).map(|t| &t.tx),
            is_own: &|script| who(n).places.contains_key(script),
            cards_written: &self.sides[n].written,
            checked,
            not_allowed: &[],
        })
    }

    /// Input 0 of the next note of `n`.
    pub(crate) fn first(&self, n: usize) -> FirstInput {
        let side = &self.sides[n];
        let ask = |f: &Facts<'_>| note_input(side.chain, &side.coins, Cards::Next(0), rate(1), f);
        let asked = match self.with_facts(n, ask) {
            // More steps than one walk back has. Those of this world are good.
            Err(BuildError::AskNext { coin, .. }) => {
                self.with_checked(n, &[split_outpoint(&coin).0], ask)
            }
            asked => asked,
        };
        match asked {
            Ok(NoteInput::Use(first)) => first,
            other => panic!("{other:?}"),
        }
    }

    /// Writes a note from `n`, whose chain then goes on at its change.
    fn send(&mut self, n: usize, at: Where, draft: impl FnOnce(FirstInput) -> Draft) -> Txid {
        let first = self.first(n);
        self.send_draft(n, at, draft(first))
    }

    fn send_draft(&mut self, n: usize, at: Where, draft: Draft) -> Txid {
        let side = &self.sides[n];
        let change = script(n, CHANGE, side.change);
        let tx = draft.build(&side.coins, Cards::Next(0), change, rate(2), 0).unwrap();
        let signed = sign(who(n).keys.notebook(), &who(n).material, &tx, side.change).unwrap();
        let id = self.put(signed.raw_for_test().to_vec(), at);
        self.spent(n, &id);
        let coin = self.change_coin(n, &id);
        self.sides[n].coins.push(coin);
        self.sides[n].chain = OpenChain::At(coin.outpoint);
        self.sides[n].change += 1;
        id
    }

    fn spent(&mut self, n: usize, id: &Txid) {
        let tx = self.tx(id).clone();
        self.sides[n].coins.retain(|c| tx.inputs().iter().all(|i| i.spends != c.outpoint));
    }

    /// The change that a transaction paid to the present change address.
    fn change_coin(&self, n: usize, id: &Txid) -> Coin {
        let index = self.sides[n].change;
        let to = script(n, CHANGE, index);
        let vout = self.tx(id).outputs().iter().position(|o| o.script_pubkey == to).unwrap();
        let sats = self.tx(id).outputs()[vout].value;
        let outpoint = self.tx(id).outpoint(vout).unwrap();
        Coin { outpoint, sats, place: At { chain: 1, index }, confirmed: true }
    }

    pub(crate) fn public(&mut self, n: usize, at: Where, to: &[usize], text: &str) -> Txid {
        let to = to.iter().map(|to| out(card(*to, 0, false).card().mailbox_script(), 600)).collect();
        self.send(n, at, |first| Draft::public(first, to, text, None).unwrap())
    }

    fn writes_down(&mut self, n: usize, at: Where, text: &str, password: Option<(&str, PwCost)>) -> Txid {
        self.send(n, at, |first| Draft::self_note(first, who(n).keys.self_notes(), text, password).unwrap())
    }

    /// Records a card: as a whole, or its hash.
    pub(crate) fn records(&mut self, n: usize, at: Where, card: &OwnCard, whole: bool) -> Txid {
        let id = self.send(n, at, |first| {
            if whole { Draft::card(first, card).unwrap() } else { Draft::card_hash(first, card).unwrap() }
        });
        let origin = self.tx(&id).inputs()[0].spends;
        self.sides[n].written.add(card, &origin).unwrap();
        id
    }

    /// The card of `n` with this number, as others hold it.
    pub(crate) fn placed(&self, n: usize, number: u8, carrier: &Txid) -> PlacedCard {
        let written = self.sides[n].written.cards().find(|c| c.card().card().number() == number);
        let card = written.unwrap().card().card().clone();
        PlacedCard { card, origin: self.tx(carrier).inputs()[0].spends, carrier: *carrier }
    }

    fn with_sender<T>(&self, n: usize, use_it: impl FnOnce(&SenderCard<'_>) -> T) -> T {
        match self.sides[n].written.present() {
            Present::NoCard(none) => use_it(&SenderCard::none(none)),
            Present::Card(card) => {
                let own = card.card().card();
                let keys = who(n).keys.cards().of_card(own.number()).unwrap();
                let proof = own.has_promise().then_some(&keys.proof);
                use_it(&SenderCard::named(card, Introduce::No, proof).unwrap())
            }
            Present::NotKnown => panic!(),
        }
    }

    fn private(&mut self, n: usize, at: Where, to: &[&Card], text: &str, password: Option<(&str, PwCost)>) -> Txid {
        let to: Vec<_> = to.iter().map(|card| (*card, 600)).collect();
        let first = self.first(n);
        let key = who(n).keys.sent_notes();
        let draft = self.with_sender(n, |from| Draft::contact_note(first, key, &to, from, text, password).unwrap());
        self.send_draft(n, at, draft)
    }

    /// The first note to a card, which brings a pair key.
    pub(crate) fn setup(&mut self, n: usize, at: Where, to: &Card, text: &str) -> Txid {
        let first = self.first(n);
        let key = who(n).keys.sent_notes();
        let draft = self.with_sender(n, |from| Draft::setup_note(first, key, (to, 600), from, text).unwrap());
        self.send_draft(n, at, draft)
    }

    /// A later one, under the pair key of `setup`.
    fn pair(
        &mut self,
        n: usize,
        at: Where,
        setup: (&Txid, &Card),
        text: &str,
        password: Option<(&str, PwCost)>,
    ) -> Txid {
        self.pair_with(n, at, setup, Standing::Waiting, text, password)
    }

    /// `standing`: where the writer thinks that the first note is.
    fn pair_with(
        &mut self,
        n: usize,
        at: Where,
        (setup, to): (&Txid, &Card),
        standing: Standing,
        text: &str,
        password: Option<(&str, PwCost)>,
    ) -> Txid {
        let first = self.first(n);
        let key = who(n).keys.sent_notes();
        let opened = self.with_facts(n, |f| SentSetup::open(self.tx(setup), key, f)).unwrap().unwrap();
        let placed = [PlacedSetup { setup: &opened, standing }];
        let draft = self.with_sender(n, |from| {
            let pair = self.with_facts(n, |f| usable_pair_key(first, key, to, from, &placed, TIP, f)).unwrap();
            Draft::pair_note(&pair, key, 600, text, password).unwrap()
        });
        self.send_draft(n, at, draft)
    }

    /// Moves a coin of `n` as another wallet with the phrase does: with no record.
    pub(crate) fn moves(&mut self, n: usize, at: Where, coin: &Outpoint) -> Txid {
        let coin = *self.sides[n].coins.iter().find(|c| c.outpoint == *coin).unwrap();
        let change = self.sides[n].change;
        let tx = pay_to_notebook(coin, script(n, CHANGE, change), rate(3), 0).unwrap();
        let signed = sign(who(n).keys.notebook(), &who(n).material, &tx, change).unwrap();
        let id = self.put(signed.raw_for_test().to_vec(), at);
        self.spent(n, &id);
        let moved = self.change_coin(n, &id);
        self.sides[n].coins.push(moved);
        self.sides[n].change += 1;
        id
    }

    /// The next note of `n` starts another chain.
    pub(crate) fn new_chain(&mut self, n: usize) {
        let coin = self.newest(n);
        self.sides[n].chain = OpenChain::None;
        self.sides[n].coins.retain(|c| c.outpoint != coin);
    }

    pub(crate) fn newest(&self, n: usize) -> Outpoint {
        match self.sides[n].chain {
            OpenChain::At(coin) => coin,
            OpenChain::None => panic!(),
        }
    }

    /// Pays a stranger, with the record that keeps the chain.
    pub(crate) fn pays(&mut self, n: usize, at: Where) -> Txid {
        let side = &self.sides[n];
        let pay = Payment {
            to: &out(stranger(), 5_000),
            coins: &side.coins,
            cards: Cards::Next(0),
            chain: side.chain,
            has_card: true,
            keep: &[self.newest(n)],
        };
        let change = script(n, CHANGE, side.change);
        let tx = self.with_facts(n, |f| payment(&pay, change, rate(2), 0, f)).unwrap();
        let signed = sign(who(n).keys.notebook(), &who(n).material, &tx, side.change).unwrap();
        let id = self.put(signed.raw_for_test().to_vec(), at);
        self.spent(n, &id);
        let coin = self.change_coin(n, &id);
        self.sides[n].coins.push(coin);
        self.sides[n].chain = OpenChain::At(coin.outpoint);
        self.sides[n].change += 1;
        id
    }

    pub(crate) fn ends(&mut self, n: usize, at: Where) -> Txid {
        let side = &self.sides[n];
        let one = [*side.coins.iter().find(|c| c.outpoint == self.newest(n)).unwrap()];
        let last = self.with_facts(n, |f| end_input(side.chain, &one, Cards::Next(0), rate(1), f));
        let Ok(EndInput::Use(last)) = last else { panic!("{last:?}") };
        let ended = self.with_facts(n, |f| end(last, &one, Vec::new(), stranger(), rate(2), 0, f)).unwrap();
        let signed = sign(who(n).keys.notebook(), &who(n).material, &ended.transaction, 0).unwrap();
        let id = self.put(signed.raw_for_test().to_vec(), at);
        self.spent(n, &id);
        self.sides[n].chain = OpenChain::None;
        id
    }

    /// Changes a transaction of `n` and signs it again, as another wallet could make it.
    pub(crate) fn made_wrong(&mut self, n: usize, id: &Txid, edit: impl FnOnce(&mut bitcoin::Transaction)) -> Txid {
        use bitcoin::sighash::{EcdsaSighashType, SighashCache};
        let at = self.get(id).unwrap().at;
        let mut tx: bitcoin::Transaction = bitcoin::consensus::deserialize(&self.get(id).unwrap().raw).unwrap();
        *self = self.without(id);
        edit(&mut tx);
        let secp = bitcoin::secp256k1::Secp256k1::new();
        for i in 0..tx.input.len() {
            let from = tx.input[i].previous_output;
            let spent = &self.tx(&from.txid.to_byte_array()).outputs()[from.vout as usize];
            let place = who(n).places[&spent.script_pubkey];
            let notebook = who(n).keys.notebook();
            let key = notebook.private_key(&who(n).material, place.chain as usize, place.index).unwrap();
            let script = bitcoin::Script::from_bytes(&spent.script_pubkey);
            let value = bitcoin::Amount::from_sat(spent.value);
            let mut cache = SighashCache::new(&tx);
            let hash = cache.p2wpkh_signature_hash(i, script, value, EcdsaSighashType::All).unwrap();
            let secret = bitcoin::secp256k1::SecretKey::from_slice(&*key.seckey).unwrap();
            let signature =
                secp.sign_ecdsa(&bitcoin::secp256k1::Message::from_digest(hash.to_byte_array()), &secret);
            tx.input[i].witness = bitcoin::Witness::p2wpkh(
                &bitcoin::ecdsa::Signature::sighash_all(signature),
                &secret.public_key(&secp),
            );
        }
        self.put(bitcoin::consensus::serialize(&tx), at)
    }

    pub(crate) fn scan(&self, n: usize) -> NotebookScan {
        search_notebook(self, who(n).keys.notebook()).unwrap().0.into_scan()
    }

    /// A quick look after `before`, not the whole notebook.
    pub(crate) fn quick(&self, n: usize, before: &NotebookScan) -> NotebookScan {
        let notebook = who(n).keys.notebook();
        let mut book = before.new_address_book(notebook).unwrap();
        scan_notebook(self, notebook, &mut book, Some(before), Reach::Refresh { cards: 0 }).unwrap()
    }

    fn touches(&self, address: &str) -> Vec<&Tx> {
        let script = address.parse::<bitcoin::Address<_>>().unwrap().assume_checked().script_pubkey().into_bytes();
        let pays = |tx: &ParsedTx, coin: &Outpoint| tx.output_at(coin).is_some_and(|o| o.script_pubkey == script);
        let spends = |tx: &ParsedTx| tx.inputs().iter().any(|i| self.txs.iter().any(|t| pays(&t.tx, &i.spends)));
        let has = |tx: &ParsedTx| tx.outputs().iter().any(|o| o.script_pubkey == script);
        self.txs.iter().filter(|t| has(&t.tx) || spends(&t.tx)).collect()
    }
}

impl NotebookSource for World {
    fn stats(&self, addresses: &[&str]) -> Result<Vec<AddrStats>, Error> {
        let count = |address: &str, confirmed: bool| {
            self.touches(address).iter().filter(|t| t.at.is_some() == confirmed).count() as u64
        };
        let stats = addresses.iter().map(|a| AddrStats {
            chain_tx_count: count(a, true),
            chain_funded: 0,
            chain_spent: 0,
            mempool_tx_count: count(a, false),
            mempool_funded: 0,
            mempool_spent: 0,
        });
        Ok(stats.collect())
    }

    fn history(&self, address: &str) -> Result<Vec<EsploraTx>, Error> {
        let list = self.touches(address).into_iter().map(|t| {
            let status = serde_json::json!({"confirmed": t.at.is_some(), "block_height": t.at.map(|at| at.0)});
            let id = txid_hex(&t.tx.txid());
            let tx = serde_json::json!({"txid": id, "vin": [], "vout": [], "status": status});
            serde_json::from_value(tx).unwrap()
        });
        Ok(list.collect())
    }

    fn raw_txs(&self, txids: &[&str]) -> Result<Vec<String>, Error> {
        let raw = |id: &&str| {
            let found = self.get(&txid_from_hex(id).unwrap());
            found.map(|t| hex::encode(&t.raw)).ok_or_else(|| Error::Http("404".into()))
        };
        txids.iter().map(raw).collect()
    }
}

// --- the server ---

/// Answers from a world, or as told.
#[derive(Clone, Default)]
pub(crate) struct Server {
    pub(crate) txs: Vec<Tx>,
    pub(crate) tip: Option<u32>,
    /// No answer about these transactions.
    pub(crate) silent: BTreeSet<Txid>,
    /// Never says who spent a coin.
    pub(crate) no_spenders: bool,
    /// Another answer for a coin.
    pub(crate) spender: BTreeMap<Outpoint, Spender>,
    /// Other bytes for a transaction.
    pub(crate) bytes: BTreeMap<Txid, Vec<u8>>,
    /// Does not say where in the block.
    pub(crate) no_positions: bool,
    /// Another block and place, or another place alone.
    pub(crate) places: BTreeMap<Txid, (u32, Option<u32>)>,
    pub(crate) asked: RefCell<Vec<String>>,
}

impl World {
    pub(crate) fn server(&self) -> Server {
        Server { txs: self.txs.clone(), tip: Some(TIP), ..Default::default() }
    }
}

impl Transport for &Server {
    fn get_text(&self, path: &str) -> Result<String, Error> {
        self.asked.borrow_mut().push(path.to_owned());
        if path == "/blocks/tip/height" {
            return self.tip.map(|tip| tip.to_string()).ok_or_else(|| Error::Http("503".into()));
        }
        let id = path.strip_prefix("/tx/").and_then(|p| p.strip_suffix("/hex")).unwrap();
        let id = txid_from_hex(id).unwrap();
        if self.silent.contains(&id) {
            return Err(Error::Http("503 busy".into()));
        }
        if let Some(bytes) = self.bytes.get(&id) {
            return Ok(hex::encode(bytes));
        }
        let found = self.txs.iter().find(|t| t.tx.txid() == id);
        found.map(|t| hex::encode(&t.raw)).ok_or_else(|| Error::Http("404 Not Found".into()))
    }

    fn post_text(&self, _: &str, _: String) -> Result<String, Error> {
        panic!("nothing is sent")
    }

    fn spenders(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        let of = |coin: &Outpoint| {
            self.asked.borrow_mut().push("spender".into());
            if self.no_spenders {
                return Spender::NotKnown;
            }
            if let Some(told) = self.spender.get(coin) {
                return told.clone();
            }
            let mut found: Vec<_> =
                self.txs.iter().filter(|t| t.tx.inputs().iter().any(|i| i.spends == *coin)).collect();
            found.sort_by_key(|t| (t.at.is_none(), t.at, t.tx.txid()));
            found.first().map_or(Spender::Nobody, |t| Spender::Transaction { txid: t.tx.txid(), raw: t.raw.clone() })
        };
        Ok(coins.iter().map(of).collect())
    }

    fn tx_places(&self, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        let of = |id: &Txid| {
            self.asked.borrow_mut().push(format!("place {}", txid_hex(id)));
            match self.txs.iter().find(|t| t.tx.txid() == *id) {
                None => TxPlace::NotKnown,
                Some(_) if self.places.contains_key(id) => {
                    let (height, position) = self.places[id];
                    TxPlace::InBlock(BlockPlace { height, hash: [height as u8; 32], position })
                }
                Some(Tx { at: None, .. }) => TxPlace::Waiting,
                Some(Tx { at: Some((height, index)), .. }) => TxPlace::InBlock(BlockPlace {
                    height: *height,
                    hash: [*height as u8; 32],
                    position: (!self.no_positions).then_some(*index),
                }),
            }
        };
        Ok(txids.iter().map(of).collect())
    }
}

/// The same server under a name.
pub(crate) struct Named<'a>(pub(crate) &'a str, pub(crate) &'a Server);

impl Transport for Named<'_> {
    fn get_text(&self, path: &str) -> Result<String, Error> {
        self.1.get_text(path)
    }
    fn post_text(&self, path: &str, body: String) -> Result<String, Error> {
        self.1.post_text(path, body)
    }
    fn spenders(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        self.1.spenders(coins)
    }
    fn tx_places(&self, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        self.1.tx_places(txids)
    }
    fn source_name(&self) -> Option<String> {
        Some(self.0.to_owned())
    }
}

// --- the app of one of them ---

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct App {
    pub(crate) n: usize,
    pub(crate) session: Session,
    pub(crate) book: Book,
    pub(crate) contacts: Vec<Contact>,
    pub(crate) source: &'static str,
    _dir: Dir,
}

impl App {
    pub(crate) fn new(n: usize) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("graffito-state-{}-{next}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let files = Files::new(&dir, NET, &index_fp8(&who(n).material, NET).unwrap(), |_| Ok(())).unwrap();
        let Read::NoneYet(mut slot) = files.read_index().unwrap() else { panic!() };
        let keys = &who(n).keys;
        let unused = NeverUsed::as_if_searched(keys.notebook());
        let book = files.new_notebook(keys, &mut slot, &mut Index::default(), unused, "Diary").unwrap();
        App { n, session: Session::new(keys), book, contacts: Vec::new(), source: "a", _dir: Dir(dir) }
    }

    fn knows(mut self, number: u32, cards: &[(&PlacedCard, bool)]) -> Self {
        let cards = cards.iter().map(|(card, by_hand)| HeldCard { card: (*card).clone(), by_hand: *by_hand });
        self.contacts.push(Contact { number, cards: cards.collect(), trust: Trust::default() });
        self
    }

    /// While the folder of the files is not there, so that every write fails.
    pub(crate) fn without_disk<R>(&mut self, act: impl FnOnce(&mut Self) -> R) -> R {
        let away = self._dir.0.with_extension("away");
        std::fs::rename(&self._dir.0, &away).unwrap();
        let done = act(self);
        std::fs::rename(&away, &self._dir.0).unwrap();
        done
    }

    /// The book as the next start of the app reads it.
    pub(crate) fn open_again(&self) -> Book {
        let who = who(self.n);
        let files = Files::new(&self._dir.0, NET, &index_fp8(&who.material, NET).unwrap(), |_| Ok(())).unwrap();
        let OpenedBook::Good(book) = files.open_book(&who.keys, &who.own).unwrap() else { panic!() };
        *book
    }

    pub(crate) fn asks(&mut self, scan: &NotebookScan, server: &Server) -> NotebookState {
        self.asks_with(scan, server, Some(names(self.n)))
    }

    fn asks_with(&mut self, scan: &NotebookScan, server: &Server, typed: Option<&str>) -> NotebookState {
        let net = ChainClient::new(Named(self.source, server), NET);
        let who = who(self.n);
        let unlocked = Unlocked { keys: &who.keys, own: &who.own, book: &mut self.book, others: &|_| false };
        self.session.refresh(&net, scan, unlocked, &self.contacts, typed).unwrap()
    }

    pub(crate) fn sees(&mut self, world: &World) -> NotebookState {
        self.asks(&world.scan(self.n), &world.server())
    }

    fn password(&mut self, world: &World, id: &Txid, password: &str) -> Result<(), PasswordError> {
        self.session.open_with_password(&world.scan(self.n), &who(self.n).keys, id, password)
    }
}

fn row<'a>(state: &'a NotebookState, id: &Txid) -> &'a NoteRow {
    state.notes.iter().find(|row| row.txid == *id).expect("the note is listed")
}

fn closed(state: &NotebookState, id: &Txid) -> Option<Closed> {
    match row(state, id).what {
        What::Private { closed, .. } => closed,
        _ => panic!("not private"),
    }
}

fn ids(state: &NotebookState) -> Vec<Txid> {
    state.notes.iter().map(|row| row.txid).collect()
}

fn from_chain(contact: u32) -> Sender {
    Sender::Contact { contact, by: By::Chain { names_another_card: false } }
}

fn from_tag(contact: u32) -> Sender {
    Sender::Contact { contact, by: By::Tag }
}

pub(crate) fn goes_on_at(state: &NotebookState) -> Outpoint {
    match state.goes_on.for_writing() {
        Ok(OpenChain::At(coin)) => coin,
        Ok(OpenChain::None) => panic!("no chain"),
        Err(why) => panic!("{why:?}"),
    }
}

fn stands(state: &NotebookState) -> (Stands, bool) {
    let latest = state.latest.unwrap();
    (latest.stands, latest.waits)
}

/// Every order that a server could name the transactions in is as good as these.
fn orders(world: &World) -> Vec<World> {
    let with = |change: &dyn Fn(&mut Vec<Tx>)| {
        let mut world = world.clone();
        change(&mut world.txs);
        world
    };
    vec![world.clone(), with(&|t| t.reverse()), with(&|t| t.rotate_left(5)), with(&|t| t.sort_by_key(|t| t.tx.txid()))]
}

/// What was opened, too.
fn all_of(app: &App, state: NotebookState) -> (NotebookState, Vec<Option<String>>) {
    let texts = state.notes.iter().map(|row| app.session.text(&row.txid).map(str::to_owned)).collect();
    (state, texts)
}

// --- which chain goes on (9.7) ---

/// The vectors of 9.7, through a scan.
#[test]
fn vectors_of_the_chain_that_goes_on() {
    let all: Value = serde_json::from_str(include_str!("../../docs/note-format-vectors.json")).unwrap();
    let seed = hex::decode(all["keys"][0]["bip32_seed"].as_str().unwrap()).unwrap();
    let master = bitcoin::bip32::Xpriv::new_master(crate::derive::btc_network(NET), &seed).unwrap();
    let notebook = Notebook::from_key(&KeyMaterial::Xprv(master), NET, 0).unwrap();
    let group = &all["two_open_chains"];
    let raw = |name: &str| hex::decode(group["transactions"][name].as_str().unwrap()).unwrap();
    let list = |row: &Value, field: &str| -> Vec<String> {
        row[field].as_array().unwrap().iter().map(|name| name.as_str().unwrap().to_owned()).collect()
    };
    let rows = group["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 8);
    for row in rows {
        for one_block in [false, true] {
            let mut world = World { txs: Vec::new(), sides: Vec::new() };
            for (i, name) in ["funding", "fund2", "fund3", "b_fund"].into_iter().enumerate() {
                world.put(raw(name), Some((100, i as u32)));
            }
            for (i, name) in list(row, "in_blocks").iter().enumerate() {
                let i = i as u32;
                world.put(raw(name), Some(if one_block { (200, 10 - i) } else { (200 + i, 1) }));
            }
            // In one block their order is the place, so it is told the other way round.
            if one_block {
                let count = list(row, "in_blocks").len() as u32;
                world.txs.iter_mut().filter(|t| t.at.unwrap().0 == 200).for_each(|t| {
                    let (height, index) = t.at.unwrap();
                    t.at = Some((height, 10 + count - index));
                });
            }
            list(row, "waiting").iter().for_each(|name| _ = world.put(raw(name), None));
            for world in orders(&world) {
                let scan = search_notebook(&world, &notebook).unwrap().0.into_scan();
                let mut txs = OwnTxs::new(&scan, &[]);
                assert_eq!(txs.trouble(&[]), None);
                let index = |id: &Txid| world.get(id).unwrap().at.map_or(0, |at| at.1);
                txs.indexes = scan.transactions.keys().map(|id| (*id, index(id))).collect();
                assert!(txs.records().is_ok());
                let (goes_on, _) = which_goes_on(&txs, &notebook, &WrittenCards::before_restore(NET)).unwrap();
                let wanted = row["goes_on_at_the_change_of"].as_str().map(|name| ParsedTx::parse(&raw(name)).unwrap());
                match (goes_on.for_writing().unwrap(), wanted) {
                    (OpenChain::At(coin), Some(tx)) => assert_eq!(coin, passes_on_to(&tx).unwrap(), "{row}"),
                    (OpenChain::None, None) => {}
                    _ => panic!("{row}"),
                }
            }
        }
    }
}

#[test]
fn an_empty_notebook_starts_a_chain() {
    let mut app = App::new(ANA);
    let state = app.sees(&World::new());
    assert!(state.goes_on == GoesOn::NewChain(WhyNew::First));
    assert!(state.latest.is_none());
    assert!(state.cards == CardList::Known && state.notes.is_empty() && !state.unfinished);
}

#[test]
fn a_chain_goes_on_until_it_ends_or_breaks() {
    let mut world = World::new();
    let first = world.public(ANA, Some((200, 1)), &[], "one");
    let second = world.public(ANA, None, &[], "two");
    let mut app = App::new(ANA);
    let state = app.sees(&world);
    assert_eq!(goes_on_at(&state), world.newest(ANA));
    assert_eq!(stands(&state), (Stands::Open, true));
    assert_eq!(state.latest.unwrap().by, second);
    assert_eq!(ids(&state), [first, second]);

    let mut ended = world.clone();
    let last = ended.ends(ANA, None);
    let state = app.sees(&ended);
    assert!(state.goes_on == GoesOn::NewChain(WhyNew::Ended));
    assert_eq!((stands(&state), state.latest.unwrap().by), ((Stands::Ended, true), last));
    assert!(row(&state, &last).what == What::End);

    let mut broken = world.clone();
    let coin = broken.newest(ANA);
    let by = broken.moves(ANA, Some((201, 1)), &coin);
    let state = app.sees(&broken);
    assert!(state.goes_on == GoesOn::NewChain(WhyNew::Broken));
    assert_eq!((stands(&state), state.latest.unwrap().by), ((Stands::Broken, false), by));
    assert_eq!(ids(&state), [first, second], "a payment without a record is no note");
}

/// A payment with the record goes on with the chain, and is no note.
#[test]
fn a_payment_keeps_the_chain_and_is_not_listed() {
    let mut world = World::new();
    let first = world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let paid = world.pays(ANA, Some((201, 1)));
    assert!(matches!(classify(world.tx(&paid)), Class::Step { note: Note::Payment, .. }));
    let state = App::new(ANA).sees(&world);
    assert_eq!(goes_on_at(&state), world.newest(ANA));
    assert_eq!((state.latest.unwrap().by, ids(&state)), (paid, vec![first]));
}

/// The change goes to somebody else: that chain is lost, and no new one starts by itself.
#[test]
fn a_change_that_somebody_else_got_is_told() {
    let mut world = World::new();
    world.public(ANA, Some((200, 1)), &[], "one");
    let second = world.public(ANA, None, &[], "two");
    let change = script(ANA, CHANGE, 1);
    let to = |script: Vec<u8>| {
        let mut world = world.clone();
        let id = world.made_wrong(ANA, &second, |tx| {
            tx.output.iter_mut().find(|o| o.script_pubkey.as_bytes() == change).unwrap().script_pubkey = script.into();
        });
        (world, id)
    };
    let (theirs, id) = to(stranger());
    let state = App::new(ANA).sees(&theirs);
    assert!(state.goes_on == GoesOn::NewChain(WhyNew::PassedOn));
    assert_eq!((stands(&state), state.latest.unwrap().by), ((Stands::PassedOn, true), id));

    // An address of the notebook that is behind the gap is not somebody else's.
    let (far, _) = to(script(ANA, CHANGE, 35));
    let state = App::new(ANA).sees(&far);
    assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
    assert!(state.latest.is_none());
}

#[test]
fn two_spends_of_one_coin_are_no_answer_until_one_is_in_a_block() {
    let mut world = World::new();
    let first = world.public(ANA, Some((200, 1)), &[], "one");
    let coin = world.newest(ANA);
    let mut other = world.clone();
    let note = world.public(ANA, None, &[], "two");
    let moved = other.moves(ANA, None, &coin);
    let mut longer = world.clone();
    longer.public(ANA, None, &[], "on top of two");
    longer.txs.push(other.get(&moved).unwrap().clone());
    longer.is_at(&moved, Some((201, 4)));
    assert_eq!(ids(&App::new(ANA).sees(&longer)), [first], "what is built on it neither");
    world.txs.push(other.get(&moved).unwrap().clone());

    let mut app = App::new(ANA);
    let state = app.sees(&world);
    assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::TwoSpends));
    assert_eq!(state.goes_on.for_writing(), Err(NoAnswer::TwoSpends));
    assert!(state.cards == CardList::NotKnown(CardsNotKnown::NoAnswer(NoAnswer::TwoSpends)));

    // In a young block: one that was final would not go away again.
    world.is_at(&note, Some((TIP - 4, 4)));
    let state = app.sees(&world);
    assert_eq!(goes_on_at(&state), passes_on_to(world.tx(&note)).unwrap());

    world.is_at(&note, None);
    world.is_at(&moved, Some((201, 4)));
    let state = app.sees(&world);
    assert_eq!(stands(&state), (Stands::Broken, false));
    assert_eq!(ids(&state), [first], "the other one can never get into a block");

    // Both in blocks: the server lies.
    world.is_at(&note, Some((202, 4)));
    let state = app.sees(&world);
    assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::TwoSpends));
    assert!(state.cards == CardList::NotKnown(CardsNotKnown::NoAnswer(NoAnswer::TwoSpends)));
}

/// The bytes of a transaction that the server damaged: its id is right, the signature is not.
#[test]
fn a_spend_without_a_right_signature_is_no_answer() {
    let mut world = World::new();
    world.public(ANA, Some((200, 1)), &[], "one");
    for payment in [false, true] {
        let mut world = world.clone();
        let coin = world.newest(ANA);
        let id = if payment { world.moves(ANA, None, &coin) } else { world.public(ANA, None, &[], "two") };
        spoil(&mut world, &id);
        let state = App::new(ANA).sees(&world);
        assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::NotSigned), "{payment}");
        assert!(state.latest.is_none());
    }
    // The first step of a chain.
    let mut world = World::new();
    let id = world.records(ANA, None, &card(ANA, 0, false), true);
    spoil(&mut world, &id);
    let state = App::new(ANA).sees(&world);
    assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::NotSigned));
    assert!(state.cards == CardList::NotKnown(CardsNotKnown::NoAnswer(NoAnswer::NotSigned)));
}

fn spoilt(raw: &[u8]) -> Vec<u8> {
    let mut tx: bitcoin::Transaction = bitcoin::consensus::deserialize(raw).unwrap();
    let mut witness: Vec<Vec<u8>> = tx.input[0].witness.to_vec();
    witness[0][20] ^= 1;
    tx.input[0].witness = bitcoin::Witness::from_slice(&witness);
    bitcoin::consensus::serialize(&tx)
}

fn spoil(world: &mut World, id: &Txid) {
    let t = world.txs.iter_mut().find(|t| t.tx.txid() == *id).unwrap();
    t.raw = spoilt(&t.raw);
    t.tx = ParsedTx::parse(&t.raw).unwrap();
    assert_eq!(t.tx.txid(), *id);
}

/// Two chains with a card each, both cards in one block: the place decides, and without it
/// nothing does.
#[test]
fn two_cards_in_one_block_need_their_places() {
    let mut world = World::new();
    let old = world.records(ANA, Some((200, 9)), &card(ANA, 0, false), true);
    let old_coin = world.newest(ANA);
    world.sides[ANA].chain = OpenChain::None;
    world.sides[ANA].coins.retain(|c| c.outpoint != old_coin);
    let new = world.records(ANA, Some((200, 3)), &card(ANA, 1, false), false);
    let new_coin = world.newest(ANA);
    for (old_at, wanted) in [(9, old_coin), (2, new_coin)] {
        world.is_at(&old, Some((200, old_at)));
        for world in orders(&world) {
            let mut app = App::new(ANA);
            let state = app.sees(&world);
            assert_eq!(goes_on_at(&state), wanted);
            let last = if old_at == 9 { old } else { new };
            assert_eq!(ids(&state).last(), Some(&last));
            let Present::Card(present) = app.book.cards().present() else { panic!() };
            assert_eq!(present.card().card().number(), u8::from(old_at == 2));
        }
    }
    let quiet = Server { no_positions: true, ..world.server() };
    let mut app = App::new(ANA);
    let state = app.asks(&world.scan(ANA), &quiet);
    assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::PlaceNotKnown));
    assert!(state.cards == CardList::NotKnown(CardsNotKnown::NoAnswer(NoAnswer::PlaceNotKnown)));
    // Only one of them, both at one place, or one in another block than the scan has.
    for (id, place) in [(old, (200, None)), (new, (200, None)), (old, (200, Some(3))), (old, (201, Some(9)))] {
        let half = Server { places: [(id, place)].into(), ..world.server() };
        world.is_at(&old, Some((200, 9)));
        let state = App::new(ANA).asks(&world.scan(ANA), &half);
        assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::PlaceNotKnown), "{place:?}");
    }
    // Another server is asked again, also for what was final.
    let mut app = App::new(ANA);
    assert_eq!(goes_on_at(&app.sees(&world)), old_coin);
    let other = Server { places: [(old, (200, Some(1)))].into(), ..world.server() };
    assert_eq!(goes_on_at(&app.asks(&world.scan(ANA), &other)), old_coin);
    app.source = "b";
    assert_eq!(goes_on_at(&app.asks(&world.scan(ANA), &other)), new_coin);

    // They are shown all the same, in an order that is always the same one.
    let shown = ids(&state);
    assert_eq!(shown.len(), 2);
    for world in orders(&world) {
        let quiet = Server { no_positions: true, ..world.server() };
        assert_eq!(ids(&App::new(ANA).asks(&world.scan(ANA), &quiet)), shown);
    }
}

/// A block is undone: what was in it waits again, or is gone.
#[test]
fn a_reorganised_chain_gives_what_a_new_session_gives() {
    let mut world = World::new();
    let first = world.records(ANA, Some((990, 1)), &card(ANA, 0, false), true);
    let coin = world.newest(ANA);
    let mut without = world.clone();
    let second = world.public(ANA, Some((998, 1)), &[], "two");
    let mut app = App::new(ANA);
    let state = app.sees(&world);
    assert_eq!(row(&state, &first).place, Place::Final { height: 990 });
    assert_eq!(row(&state, &second).place, Place::InBlock { height: 998, confirmations: Some(3) });

    world.is_at(&second, None);
    let state = app.sees(&world);
    assert_eq!(row(&state, &second).place, Place::Waiting);
    let mut fresh = App::new(ANA).sees(&world);
    assert_eq!((&state.cards, &fresh.cards), (&CardList::Known, &CardList::MadeAgain));
    fresh.cards = CardList::Known;
    assert!(state == fresh);

    let moved = without.moves(ANA, Some((999, 1)), &coin);
    let state = app.sees(&without);
    assert_eq!((state.latest.unwrap().by, ids(&state)), (moved, vec![first]));
}

#[test]
fn the_places_count_confirmations() {
    let mut world = World::new();
    let ids: Vec<_> = [995, 996, 1_000, 1_001].map(|h| world.public(ANA, Some((h, 1)), &[], "x")).into();
    let scan = world.scan(ANA);
    let state = App::new(ANA).asks(&scan, &world.server());
    let places: Vec<_> = ids.iter().map(|id| row(&state, id).place).collect();
    let in_block = |height, confirmations| Place::InBlock { height, confirmations };
    assert_eq!(places[0], Place::Final { height: 995 });
    assert_eq!(places[1..], [in_block(996, Some(5)), in_block(1_000, Some(1)), in_block(1_001, None)]);
    let no_tip = Server { tip: None, ..world.server() };
    assert_eq!(row(&App::new(ANA).asks(&scan, &no_tip), &ids[0]).place, in_block(995, None));
}

// --- the journal ---

/// Puts a self-note into the journal of a book, as the confirm screen does.
fn journal(app: &mut App, world: &mut World, coins: &[Coin], fee: u64) -> Txid {
    let r = app.book.reserve(&who(ANA).keys).unwrap();
    let to = script(ANA, CHANGE, r.index);
    let tx = pay_to_notebook(coins[0], to, rate(fee), 0).unwrap();
    let known = Lookups {
        notebook: who(ANA).keys.notebook(),
        coins,
        change_index: Some(r.index),
        transaction: &|id| world.get(id).map(|t| &t.tx),
        own: &|script| who(ANA).places.get(script).map(|at| (who(ANA).keys.notebook(), *at)),
        contact: &|_| None,
        chain: OpenChain::None,
        has_card: false,
        tip: None,
    };
    let signed = sign(who(ANA).keys.notebook(), &who(ANA).material, &tx, r.index).unwrap();
    let raw = signed.raw_for_test().to_vec();
    let facts = signed.read(&tx, &Meant::Payment { to: &[], keeps_chain: false }, &known).unwrap();
    app.book.save_send(&who(ANA).keys, &facts, Change::Reserved(r), None).unwrap();
    world.put(raw, None)
}

#[test]
fn a_scan_without_what_was_sent_is_no_answer() {
    let mut world = World::new();
    let mut app = App::new(ANA);
    let coins = world.sides[ANA].coins.clone();
    let sent = journal(&mut app, &mut world, &coins, 2);
    let without = world.without(&sent);
    let state = app.sees(&without);
    assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::NotInScan));
    assert!(state.cards == CardList::NotKnown(CardsNotKnown::NoAnswer(NoAnswer::NotInScan)));
    assert!(app.sees(&world).goes_on == GoesOn::NewChain(WhyNew::First));

    // Replaced: only the later one has to be there, and the two are no contradiction.
    let newer = journal(&mut app, &mut world, &coins, 9);
    assert!(app.sees(&world).goes_on == GoesOn::NewChain(WhyNew::First));
    assert!(app.sees(&world.without(&sent)).goes_on == GoesOn::NewChain(WhyNew::First));
    assert!(app.sees(&world.without(&newer)).goes_on == GoesOn::NoAnswer(NoAnswer::NotInScan));

    // Its coin was spent in a block by another transaction: it never comes.
    let mut other = without.clone();
    other.moves(ANA, Some((300, 1)), &coins[0].outpoint);
    assert!(app.sees(&other).goes_on == GoesOn::NewChain(WhyNew::First));

    // The way out.
    app.book.give_up(&who(ANA).keys, newer).unwrap();
    assert!(app.sees(&without).goes_on == GoesOn::NewChain(WhyNew::First));
}

// --- own cards (duty 9) ---

#[test]
fn a_card_on_the_chain_gets_into_the_book_once() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    world.records(ANA, None, &card(ANA, 1, true), false);
    let mut app = App::new(ANA);
    let state = app.sees(&world);
    assert_eq!(state.cards, CardList::MadeAgain);
    assert!(state.not_made_here.is_empty());
    assert_eq!(app.book.cards().cards().count(), 2);
    let Present::Card(present) = app.book.cards().present() else { panic!() };
    assert_eq!(present.card().card().number(), 1);
    assert_eq!(app.sees(&world).cards, CardList::Known);
    let state = App { session: Session::new(&who(ANA).keys), ..app }.asks_with(&world.scan(ANA), &world.server(), None);
    assert_eq!(state.cards, CardList::Known);
}

/// The wallet is locked or erased while a refresh waits for the server: it writes nothing more, of
/// what is final or of the cards, and says why.
#[test]
fn a_refresh_that_ends_after_the_lock_writes_nothing() {
    static DISK: Mutex<()> = Mutex::new(());
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    let mut app = App::new(ANA);
    let shut = Arc::new(AtomicBool::new(false));
    let is_shut = shut.clone();
    let gate = move || (!is_shut.load(Ordering::SeqCst)).then(|| DISK.lock().unwrap());
    let who = who(ANA);
    let files = Files::new(&app._dir.0, NET, &index_fp8(&who.material, NET).unwrap(), |_| Ok(())).unwrap();
    let OpenedBook::Good(book) = files.only_through(Arc::new(gate)).open_book(&who.keys, &who.own).unwrap() else { panic!() };
    app.book = *book;
    shut.store(true, Ordering::SeqCst);
    let state = app.sees(&world);
    assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::Store(StoreError::Shut)));
    for book in [&app.book, &app.open_again()] {
        assert!(book.settled().steps.is_empty() && book.cards().cards().next().is_none());
    }
    shut.store(false, Ordering::SeqCst);
    assert_eq!(app.sees(&world).cards, CardList::MadeAgain);
    assert!(!app.open_again().settled().steps.is_empty());
}

/// A card hash names no name. Without the right one nothing is written, and it can be typed
/// later in the same session.
#[test]
fn a_hash_needs_the_name_of_its_card() {
    let mut world = World::new();
    let carrier = world.records(ANA, Some((200, 1)), &card(ANA, 0, false), false);
    let scan = world.scan(ANA);
    let mut app = App::new(ANA);
    for typed in [None, Some("Anna")] {
        let state = app.asks_with(&scan, &world.server(), typed);
        assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::CannotName));
        assert_eq!(state.not_made_here.iter().map(CardRecord::carrier).collect::<Vec<_>>(), [&carrier]);
        assert_eq!(goes_on_at(&state), world.newest(ANA));
    }
    // The book is written once for each question: here it cannot be.
    let away = app._dir.0.with_extension("away");
    std::fs::rename(&app._dir.0, &away).unwrap();
    let state = app.asks_with(&scan, &world.server(), Some("Anna"));
    std::fs::rename(&away, &app._dir.0).unwrap();
    assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::CannotName));
    assert_eq!(app.asks_with(&scan, &world.server(), Some("Ana")).cards, CardList::MadeAgain);
    assert_eq!(app.asks_with(&scan, &world.server(), None).cards, CardList::Known);
    // The next one has the name that the book knows by now.
    world.records(ANA, Some((201, 1)), &card(ANA, 1, false), false);
    assert_eq!(app.asks_with(&world.scan(ANA), &world.server(), None).cards, CardList::MadeAgain);
}

/// The whole card of another phrase, recorded by the notebook, changes nothing (7.6).
#[test]
fn a_card_of_another_phrase_is_shown_as_a_strange_one() {
    let mut world = World::new();
    let theirs = card(BO, 0, false);
    let carrier = world.send(ANA, Some((200, 1)), |first| Draft::card(first, &theirs).unwrap());
    let mut app = App::new(ANA);
    for _ in 0..2 {
        let state = app.sees(&world);
        assert_eq!(state.cards, CardList::Known);
        assert_eq!(state.not_made_here.iter().map(CardRecord::carrier).collect::<Vec<_>>(), [&carrier]);
        assert!(matches!(app.book.cards().present(), Present::NoCard(_)));
    }
}

/// The book has two cards, the server hides the first and shows a third: the list stays.
#[test]
fn a_server_that_hides_a_card_does_not_take_it_out_of_the_book() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let coin = world.newest(ANA);
    let mut app = App::new(ANA);
    assert_eq!(app.sees(&world).cards, CardList::MadeAgain);

    let mut lying = World::new();
    lying.sides[ANA].coins.remove(0);
    lying.records(ANA, Some((201, 1)), &card(ANA, 1, false), true);
    let state = app.sees(&lying);
    assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::LacksOne));
    assert_eq!(state.not_made_here.len(), 1);
    let numbers = |app: &App| app.book.cards().cards().map(|c| c.card().card().number()).collect::<Vec<_>>();
    assert_eq!(numbers(&app), [0]);

    // Both there: the later one is the present one, and the older chain does not go on.
    lying.txs.extend(world.txs.iter().filter(|t| t.at == Some((200, 1))).cloned());
    let state = app.sees(&lying);
    assert_eq!((state.cards.clone(), numbers(&app)), (CardList::MadeAgain, vec![0, 1]));
    assert_ne!(goes_on_at(&state), coin);
}

/// The book has a card, and the server hides the chain with it and shows a coin that nothing
/// spent: no second chain starts. It ends when a scan has the chain.
#[test]
fn a_hidden_chain_is_no_leave_to_start_another() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let mut app = App::new(ANA);
    app.sees(&world);
    let hidden = World::new();
    for _ in 0..2 {
        let state = app.sees(&hidden);
        assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
        assert!(state.latest.is_none());
        assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::LacksOne));
        assert_eq!(app.book.cards().cards().count(), 1);
    }
    // Neither does another chain that is open go on.
    let mut other = World::new();
    other.sides[ANA].coins.remove(0);
    other.public(ANA, Some((201, 1)), &[], "on another chain");
    let state = app.sees(&other);
    assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
    assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::LacksOne));

    let state = app.sees(&world);
    assert_eq!((goes_on_at(&state), state.cards), (world.newest(ANA), CardList::Known));
}

/// The journal has a transaction that spends the newest coin, and the server hides the note
/// that made it.
#[test]
fn a_hidden_step_before_the_journal_is_no_leave_to_start_another() {
    let mut world = World::new();
    let first = world.public(ANA, Some((200, 1)), &[], "one");
    let newest = *world.sides[ANA].coins.last().unwrap();
    let mut app = App::new(ANA);
    // The change index 0 is that of the note.
    app.book.reserve(&who(ANA).keys).unwrap();
    journal(&mut app, &mut world, &[newest], 2);
    let state = app.sees(&world.without(&first));
    assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
    assert!(state.cards == CardList::NotKnown(CardsNotKnown::NoAnswer(NoAnswer::ScanIncomplete)));
    assert!(app.sees(&world).goes_on == GoesOn::NewChain(WhyNew::Broken));
}

/// A card that another device recorded and then replaced is not hidden: the chain goes on over
/// what took its place, and in a block that takes the card out of the book.
#[test]
fn a_card_that_was_replaced_is_not_missing() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let mut instead = world.clone();
    let carrier = world.records(ANA, None, &card(ANA, 1, false), true);
    let note = instead.public(ANA, None, &[], "in place of the card");
    let mut app = App::new(ANA);
    let numbers = |app: &App| app.book.cards().cards().map(|c| c.card().card().number()).collect::<Vec<_>>();
    app.sees(&world);
    assert_eq!(numbers(&app), [0, 1]);

    let state = app.sees(&instead);
    assert_eq!(goes_on_at(&state), instead.newest(ANA));
    assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::LacksOne));
    assert_eq!(numbers(&app), [0, 1], "it could still be the card that gets into a block");
    instead.is_at(&note, Some((201, 1)));
    let state = app.sees(&instead);
    assert_eq!((goes_on_at(&state), state.cards), (instead.newest(ANA), CardList::MadeAgain));
    assert_eq!(numbers(&app), [0]);
    assert_eq!(app.sees(&instead).cards, CardList::Known);

    // The server still has it, and the note before it was replaced.
    let mut world = World::new();
    let coin = world.sides[ANA].coins[0].outpoint;
    let mut instead = world.clone();
    let before = world.public(ANA, None, &[], "one");
    let after = world.records(ANA, None, &card(ANA, 0, false), true);
    let mut app = App::new(ANA);
    app.sees(&world);
    assert_eq!(numbers(&app), [0]);
    let moved = instead.moves(ANA, Some((201, 1)), &coin);
    world.txs.push(instead.get(&moved).unwrap().clone());
    let state = app.sees(&world);
    assert_eq!(state.cards, CardList::MadeAgain);
    assert!(numbers(&app).is_empty() && state.goes_on == GoesOn::NewChain(WhyNew::First));
    assert!(world.get(&before).is_some() && world.get(&after).is_some() && carrier != after);
}

/// The last own step was final once, and the server hides it: with no card, and in a session and
/// an app that start anew. It ends when a scan has it.
#[test]
fn a_hidden_step_that_was_final_is_no_leave_to_start_another() {
    let mut world = World::new();
    let first = world.public(ANA, Some((200, 1)), &[], "one");
    let short = world.clone();
    let last = world.public(ANA, Some((201, 1)), &[], "two");
    let young = world.public(ANA, Some((TIP - 4, 1)), &[], "with five confirmations");
    let mut app = App::new(ANA);
    // Without the height of the chain nothing is final.
    app.asks(&world.scan(ANA), &Server { tip: None, ..world.server() });
    assert!(app.book.settled().steps.is_empty());
    app.sees(&world);
    assert_eq!(app.book.settled().steps, [last].into());
    let none = |state: NotebookState| {
        assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
        assert!(state.latest.is_none());
        assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::NoAnswer(NoAnswer::ScanIncomplete)));
    };
    let mut app = App { session: Session::new(&who(ANA).keys), ..app };
    none(app.sees(&World::new()));
    // The older part of the chain alone, and the step without what it spends.
    none(app.sees(&short));
    none(app.sees(&world.without(&first)));
    // The young one may go. The older one that is final does not take the place of the last.
    let state = app.sees(&world.without(&young));
    assert_eq!(goes_on_at(&state), passes_on_to(world.tx(&last)).unwrap());
    let mut waits = world.clone();
    waits.is_at(&last, None);
    waits.is_at(&young, None);
    app.sees(&waits);
    assert_eq!(app.book.settled().steps, [last].into());
    assert_eq!(goes_on_at(&app.sees(&world)), world.newest(ANA));
    none(app.sees(&short));
}

/// A card that only ever waited, or whose block was young, is gone from the server. A quick look
/// does not say that it is lost. A search of everything does: the list is made without it, and
/// the owner is told.
#[test]
fn a_card_that_never_was_final_can_be_lost() {
    for at in [None, Some((TIP - 4, 1))] {
        let mut world = World::new();
        world.sides[ANA].coins.truncate(1);
        let empty = world.clone();
        world.records(ANA, at, &card(ANA, 0, false), false);
        let before = world.scan(ANA);
        let mut app = App::new(ANA);
        let state = app.asks(&before, &world.server());
        assert!(state.cards == CardList::MadeAgain && state.gone_cards.is_empty());

        let quick = empty.quick(ANA, &before);
        assert!(quick.transactions.len() < before.transactions.len());
        // Read from a file a search is no search of now.
        let saved = NotebookScan::from_json(&empty.scan(ANA).to_json().unwrap(), who(ANA).keys.notebook()).unwrap();
        for scan in [&quick, &saved] {
            let state = app.asks(scan, &empty.server());
            assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
            assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::LacksOne));
            assert!(state.gone_cards.is_empty());
        }

        // The write fails: no answer, and nothing is lost.
        let state = app.without_disk(|app| app.asks(&empty.scan(ANA), &empty.server()));
        assert!(matches!(state.cards, CardList::NotKnown(CardsNotKnown::Store(_))));
        assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete) && state.gone_cards.is_empty());

        let state = app.asks_with(&empty.scan(ANA), &empty.server(), None);
        assert!(state.goes_on == GoesOn::NewChain(WhyNew::First));
        assert_eq!(state.cards, CardList::MadeAgain);
        let told = |state: &NotebookState| {
            state.gone_cards.iter().map(|gone| (gone.number, gone.name.clone())).collect::<Vec<_>>()
        };
        assert_eq!(told(&state), [(0, "Ana".to_owned())]);
        assert!(matches!(app.book.cards().present(), Present::NoCard(_)));
        // Until the owner has seen it, also after a new start.
        let mut app = App { book: app.open_again(), session: Session::new(&who(ANA).keys), ..app };
        let state = app.asks_with(&empty.scan(ANA), &empty.server(), None);
        assert_eq!((told(&state).len(), state.cards), (1, CardList::Known));
        let seen = [state.gone_cards[0].card];
        app.book.told_of_cards(&who(ANA).keys, &seen).unwrap();
        let mut app = App { book: app.open_again(), session: Session::new(&who(ANA).keys), ..app };
        assert!(app.asks_with(&empty.scan(ANA), &empty.server(), None).gone_cards.is_empty());

        // It comes back, only as a hash, and nobody types its name again.
        let state = app.asks_with(&world.scan(ANA), &world.server(), None);
        assert_eq!((goes_on_at(&state), state.cards), (world.newest(ANA), CardList::MadeAgain));
        assert!(state.gone_cards.is_empty() && app.book.gone_names().next().is_none());
        let Present::Card(present) = app.book.cards().present() else { panic!() };
        assert_eq!(present.card().card().name(), "Ana");
    }
}

/// A card that was final once is not lost, whatever a search says: not while a later step is
/// there, not behind a transaction that is said to have its place, and not while the list is
/// made again.
#[test]
fn a_card_that_was_final_is_never_lost() {
    let mut world = World::new();
    let coin = world.sides[ANA].coins[0].outpoint;
    let mut instead = world.clone();
    let mut later = world.clone();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    later.sides[ANA].coins.remove(0);
    let last = later.public(ANA, Some((205, 1)), &[], "on another chain");
    let step = later.get(&last).unwrap().clone();
    world.txs.push(step.clone());
    instead.moves(ANA, Some((201, 1)), &coin);
    instead.txs.push(step);
    let mut app = App::new(ANA);
    app.sees(&world);
    assert_eq!(app.book.settled().steps, [last].into());
    for hidden in [&later, &instead] {
        let state = app.sees(hidden);
        assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
        assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::LacksOne));
        assert!(state.gone_cards.is_empty() && app.book.cards().cards().count() == 1);
    }
    assert_eq!(app.sees(&world).cards, CardList::Known);

    // The list was dropped, and the one from this chain would miss the card.
    let mut dropped = App::new(ANA);
    dropped.book.settle(&who(ANA).keys, app.book.settled().clone()).unwrap();
    let state = dropped.sees(&later);
    assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
    assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::LacksOne));
    assert_eq!(dropped.sees(&world).cards, CardList::MadeAgain);
}

/// The scan still has something of the card, so a search that lacks the rest was not whole.
#[test]
fn a_card_that_left_a_trace_is_not_lost() {
    let mut world = World::new();
    let before = world.public(ANA, None, &[], "one");
    let carrier = world.records(ANA, None, &card(ANA, 0, false), true);
    let mut app = App::new(ANA);
    app.sees(&world);
    world.public(ANA, None, &[], "two");
    // What it spends is hidden; it is hidden, and not what spends from it; or both.
    for hidden in [world.without(&before), world.without(&carrier), world.without(&before).without(&carrier)] {
        let state = app.sees(&hidden);
        assert_eq!(state.cards, CardList::NotKnown(CardsNotKnown::LacksOne));
        assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete) && state.gone_cards.is_empty());
    }
}

/// A book that was made again takes over what the scan of the restore has in final blocks.
#[test]
fn a_restore_says_what_was_final() {
    let mut world = World::new();
    let carrier = world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let last = world.public(ANA, Some((201, 1)), &[], "two");
    world.public(ANA, Some((TIP - 4, 1)), &[], "with five confirmations");
    let hash = CardRecord::of(world.tx(&carrier), NET).unwrap().hash();
    let ask = |server: &Server| {
        cards_after_restore(&ChainClient::new(server, NET), &world.scan(ANA), &who(ANA).own, None).unwrap().1
    };
    assert_eq!(ask(&world.server()), Settled { steps: [last].into(), cards: [hash].into() });
    assert_eq!(ask(&Server { tip: None, ..world.server() }), Settled::none());
}

/// The first card waits and a payment that waits took its place: the book still says that there
/// was a chain, so none starts before one of them is in a block.
#[test]
fn a_book_with_a_card_starts_no_first_chain() {
    let mut world = World::new();
    let coin = world.sides[ANA].coins[0].outpoint;
    let mut instead = world.clone();
    world.records(ANA, None, &card(ANA, 0, false), true);
    let mut app = App::new(ANA);
    app.sees(&world);
    let moved = instead.moves(ANA, None, &coin);
    assert!(app.sees(&instead).goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
    instead.is_at(&moved, Some((201, 1)));
    assert!(app.sees(&instead).goes_on == GoesOn::NewChain(WhyNew::First));
}

#[test]
fn after_a_restore_the_cards_come_from_the_chain() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    world.records(ANA, Some((200, 2)), &card(ANA, 1, false), false);
    let find = |server: &Server| {
        cards_after_restore(&ChainClient::new(server, NET), &world.scan(ANA), &who(ANA).own, None)
    };
    let (found, _) = find(&world.server()).unwrap();
    let numbers: Vec<_> = found.cards().iter().map(|(_, card)| card.as_ref().unwrap().card().number()).collect();
    assert_eq!(numbers, [0, 1]);
    assert_eq!(find(&Server { no_positions: true, ..world.server() }).err(), Some(NoAnswer::PlaceNotKnown));
}

// --- opening ---

/// One of each kind from Ana to Bo and to herself, with Bo's cards known to Ana.
struct Talk {
    world: World,
    ana: PlacedCard,
    bo: PlacedCard,
    notes: BTreeMap<&'static str, Txid>,
}

fn talk(promise: bool) -> &'static Talk {
    static MADE: [OnceLock<Talk>; 2] = [const { OnceLock::new() }; 2];
    MADE[usize::from(promise)].get_or_init(|| {
        let mut w = World::new();
        let bo_card = card(BO, 0, false);
        let bo = w.records(BO, Some((190, 1)), &bo_card, true);
        let ana = w.records(ANA, Some((200, 5)), &card(ANA, 0, promise), true);
        let to = bo_card.card();
        let mut notes = BTreeMap::new();
        notes.insert("public", w.public(ANA, Some((201, 1)), &[BO], "for all"));
        notes.insert("self", w.writes_down(ANA, Some((202, 1)), "mine", None));
        notes.insert("self password", w.writes_down(ANA, Some((203, 1)), "mine, locked", PASSWORD));
        notes.insert("contact", w.private(ANA, Some((204, 1)), &[to], "for Bo", None));
        notes.insert("contact password", w.private(ANA, Some((205, 1)), &[to], "for Bo, locked", PASSWORD));
        let setup = w.setup(ANA, Some((206, 7)), to, "the first");
        notes.insert("setup", setup);
        // In one block with the first note, one that waits, and one with a password.
        notes.insert("pair", w.pair(ANA, Some((206, 8)), (&setup, to), "the second", None));
        notes.insert("pair password", w.pair(ANA, Some((207, 1)), (&setup, to), "the third", PASSWORD));
        notes.insert("pair waiting", w.pair(ANA, None, (&setup, to), "the fourth", None));
        let (ana, bo) = (w.placed(ANA, 0, &ana), w.placed(BO, 0, &bo));
        Talk { world: w, ana, bo, notes }
    })
}

const TEXTS: [(&str, &str); 9] = [
    ("public", "for all"),
    ("self", "mine"),
    ("self password", "mine, locked"),
    ("contact", "for Bo"),
    ("contact password", "for Bo, locked"),
    ("setup", "the first"),
    ("pair", "the second"),
    ("pair password", "the third"),
    ("pair waiting", "the fourth"),
];

#[test]
fn both_sides_open_every_kind_and_a_password_opens_one() {
    let talk = talk(true);
    for (n, contact) in [(ANA, &talk.bo), (BO, &talk.ana)] {
        let mut app = App::new(n).knows(7, &[(contact, true)]);
        let state = app.sees(&talk.world);
        assert!(!state.unfinished);
        for (name, text) in TEXTS {
            let id = &talk.notes[name];
            let sender = match (n, name) {
                (ANA, _) => Sender::Myself,
                // The tag of the first note needs the chain, and that needs a block.
                (_, "pair waiting") => Sender::SaysItIsFrom(7),
                _ => from_tag(7),
            };
            if name.starts_with("self") && n == BO {
                assert!(!ids(&state).contains(id));
            } else if name == "public" {
                assert!(row(&state, id).what == What::Public { text: text.into(), trailer: None });
                let sender = if n == ANA { sender } else { from_chain(7) };
                assert_eq!(row(&state, id).sender, sender);
            } else if name.ends_with("password") {
                assert_eq!(closed(&state, id), Some(Closed::PasswordNeeded), "{n} {name}");
                assert_eq!(app.session.text(id), None);
                assert_eq!(app.password(&talk.world, id, "wrong"), Err(PasswordError::Wrong));
                let closed_from = if n == ANA { sender } else { Sender::NotOpen { notebook_of: Some(7) } };
                assert_eq!(row(&state, id).sender, closed_from);
                app.password(&talk.world, id, "correct horse").unwrap();
                assert_eq!(app.session.text(id), Some(text));
                let state = app.sees(&talk.world);
                assert_eq!((closed(&state, id), row(&state, id).sender), (None, sender), "{n} {name}");
            } else {
                assert_eq!(closed(&state, id), None, "{n} {name}");
                assert_eq!(app.session.text(id), Some(text));
                assert_eq!(row(&state, id).sender, sender, "{n} {name}");
                let waits = n == BO && name == "pair waiting";
                assert_eq!(row(&state, id).not_sure, waits.then_some(NotSure::Waiting), "{n} {name}");
            }
        }
        // One password opened one note each time.
        assert_eq!(app.password(&talk.world, &talk.world.txs[0].tx.txid(), "x"), Err(PasswordError::NoSuchNote));
        assert_eq!(app.password(&talk.world, &talk.notes["public"], "x"), Err(PasswordError::NoSuchNote));
    }
}

#[test]
fn one_password_opens_only_the_note_it_was_typed_for() {
    let talk = talk(true);
    let mut app = App::new(BO).knows(7, &[(&talk.ana, true)]);
    app.sees(&talk.world);
    app.password(&talk.world, &talk.notes["contact password"], "correct horse").unwrap();
    assert_eq!(closed(&app.sees(&talk.world), &talk.notes["pair password"]), Some(Closed::PasswordNeeded));
}

/// The same result whatever the order in which the server names the transactions.
#[test]
fn the_order_of_the_answers_changes_nothing() {
    let talk = talk(false);
    let of = |world: &World| {
        let mut app = App::new(BO).knows(7, &[(&talk.ana, true)]);
        let state = app.sees(world);
        all_of(&app, state)
    };
    let wanted = of(&talk.world);
    assert!(wanted.1.contains(&Some("the second".into())));
    for world in orders(&talk.world) {
        assert!(of(&world) == wanted);
    }
    assert_eq!(ids(&wanted.0).last(), Some(&talk.notes["pair waiting"]));
}

/// Duty 10: a later note is there before the first one, and opens when that comes.
#[test]
fn a_note_opens_when_its_pair_key_comes() {
    let talk = talk(false);
    let setup = &talk.notes["setup"];
    for n in [ANA, BO] {
        let contact = if n == ANA { &talk.bo } else { &talk.ana };
        let mut app = App::new(n).knows(7, &[(contact, true)]);
        if n == BO {
            let state = app.sees(&talk.world.without(setup));
            for name in ["pair", "pair waiting", "pair password"] {
                assert_eq!(closed(&state, &talk.notes[name]), Some(Closed::NoPairKeyYet), "{name}");
            }
            // A password is no key.
            let no_key = Err(PasswordError::Closed(Closed::NoPairKeyYet));
            assert_eq!(app.password(&talk.world, &talk.notes["pair password"], "correct horse"), no_key);
        }
        let state = app.sees(&talk.world);
        assert_eq!(closed(&state, &talk.notes["pair"]), None);
        assert_eq!(closed(&state, &talk.notes["pair password"]), Some(Closed::PasswordNeeded));
        assert_eq!(app.session.text(&talk.notes["pair waiting"]), Some("the fourth"));
    }
    // The key stays when its transaction is gone again (8.10).
    let mut app = App::new(BO);
    app.sees(&talk.world.without(&talk.notes["pair"]));
    let state = app.sees(&talk.world.without(setup));
    assert_eq!(closed(&state, &talk.notes["pair"]), None);
    assert_eq!(app.session.text(setup), None, "a note that is gone is forgotten");
}

/// Whose a first note is, the transaction before it says. The server does not give it.
#[test]
fn a_pair_key_waits_for_the_transaction_before_its_note() {
    let talk = talk(false);
    let before = split_outpoint(&talk.world.tx(&talk.notes["setup"]).inputs()[0].spends).0;
    // It pays Bo as well, so his scan has it: he gets one without that.
    let mut world = World::new();
    let bo = card(BO, 0, false);
    world.public(ANA, Some((200, 1)), &[], "nothing for Bo");
    let setup = world.setup(ANA, Some((201, 1)), bo.card(), "the first");
    let pair = world.pair(ANA, Some((202, 1)), (&setup, bo.card()), "the second", None);
    assert_ne!(before, setup);
    let before = split_outpoint(&world.tx(&setup).inputs()[0].spends).0;
    assert!(world.scan(BO).transaction(&before).is_none());

    let mut app = App::new(BO);
    let silent = Server { silent: BTreeSet::from([before]), ..world.server() };
    let state = app.asks(&world.scan(BO), &silent);
    assert_eq!((closed(&state, &setup), closed(&state, &pair)), (None, Some(Closed::NoPairKeyYet)));
    assert!(state.unfinished);
    // Bytes of another transaction are no answer.
    let wrong = Server { bytes: [(before, world.txs[0].raw.clone())].into(), ..world.server() };
    assert_eq!(closed(&app.asks(&world.scan(BO), &wrong), &pair), Some(Closed::NoPairKeyYet));
    let state = app.sees(&world);
    assert_eq!(app.session.text(&pair), Some("the second"));
    assert!(!state.unfinished);
}

/// A stranger pays Bo's mailbox with notes that no card opens. Each is tried once, and one
/// refresh tries a limited number.
#[test]
fn notes_that_no_key_opens_cost_a_limited_time() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    // To Cy, but paid to Bo's mailbox.
    let theirs = card(CY, 0, false).card().mailbox_script();
    let mut wrong = Vec::new();
    // Fewer than in the app, where the test would be slow.
    let tries = 3 * 256;
    for _ in 0..tries / 256 + 2 {
        let id = world.private(ANA, Some((200, 1)), &[card(CY, 0, false).card()], "not for Bo", None);
        let coin = world.newest(ANA);
        let id = world.made_wrong(ANA, &id, |tx| {
            let to = tx.output.iter_mut().find(|o| o.script_pubkey.as_bytes() == theirs).unwrap();
            to.script_pubkey = bo.card().mailbox_script().into();
        });
        // The id is another one now, so the chain goes on from there.
        let (_, vout) = split_outpoint(&coin);
        let now = world.tx(&id).outpoint(vout as usize).unwrap();
        world.sides[ANA].coins.iter_mut().find(|c| c.outpoint == coin).unwrap().outpoint = now;
        world.sides[ANA].chain = OpenChain::At(now);
        wrong.push(id);
    }
    for (i, id) in wrong.iter().enumerate() {
        world.is_at(id, Some((200 + i as u32, 1)));
    }
    let good = world.private(ANA, Some((150, 1)), &[bo.card()], "for Bo", None);
    let mut app = App::new(BO);
    assert_eq!(app.session.tries, TRIES);
    app.session.tries = tries;
    let state = app.sees(&world);
    let count = |state: &NotebookState, what: Closed| {
        state.notes.iter().filter(|row| matches!(row.what, What::Private { closed: Some(c), .. } if c == what)).count()
    };
    assert_eq!((count(&state, Closed::NotForUs), count(&state, Closed::NotYet)), (3, 3));
    assert!(state.unfinished);
    assert_eq!(closed(&state, wrong.last().unwrap()), Some(Closed::NotForUs), "the newest come first");
    assert_eq!(closed(&state, &good), Some(Closed::NotYet));

    let state = app.sees(&world);
    assert_eq!((count(&state, Closed::NotForUs), count(&state, Closed::NotYet)), (wrong.len(), 0));
    assert_eq!(app.session.text(&good), Some("for Bo"));
    assert!(!state.unfinished);

    // One that is opened out of turn, by a tap on it, gives its pair key all the same.
    let mut more = world.clone();
    let setup = more.setup(ANA, Some((149, 1)), bo.card(), "the first");
    let mut early = App::new(BO);
    early.session.tries = 1;
    early.asks(&world.scan(BO), &world.server());
    assert_eq!(early.password(&more, &setup, ""), Ok(()));
    assert!(early.session.to_collect.contains(&setup));
    early.sees(&more);
    assert_eq!(early.session.received_setups.len(), 1);

    // None of them is tried again.
    let scan = world.scan(BO);
    assert!(wrong.iter().all(|id| !app.session.worth_a_try(&scan, id, &scan.transactions[id])));
    // Unless one more of its outputs turns out to be ours.
    app.session.tried.insert(wrong[0], Tried::NoCard { ours: 0 });
    assert!(app.session.worth_a_try(&scan, &wrong[0], &scan.transactions[&wrong[0]]));
}

/// A note to a later card costs the tries of all cards before it, whether it opens or needs a
/// password.
#[test]
fn every_card_that_was_tried_is_counted() {
    let mut world = World::new();
    let late = card(BO, 9, false);
    let password = [None, PASSWORD, None, PASSWORD];
    let to = [late.card()];
    let sent: Vec<_> =
        (200..).zip(password).map(|(at, with)| world.private(ANA, Some((at, 1)), &to, "late", with)).collect();
    let mut app = App::new(BO);
    // Card 9 is the tenth that is tried.
    app.session.tries = 20;
    let first = app.sees(&world);
    let closed_now = |state: &NotebookState| sent.iter().map(|id| closed(state, id)).collect::<Vec<_>>();
    let (not_yet, locked) = (Some(Closed::NotYet), Some(Closed::PasswordNeeded));
    assert_eq!(closed_now(&first), [not_yet, not_yet, None, locked]);
    assert!(first.unfinished);
    let second = app.sees(&world);
    assert_eq!(closed_now(&second), [None, locked, None, locked]);
    assert!(!second.unfinished);
    // One more than two of them cost: a third is tried.
    let mut app = App::new(BO);
    app.session.tries = 21;
    assert_eq!(closed_now(&app.sees(&world)), [not_yet, locked, None, locked]);
}

/// A stranger copies a sealed note into a transaction that pays Bo: for him it does not open.
/// A damaged one of his own is told as damaged.
#[test]
fn damaged_and_copied_notes_say_so() {
    let mut world = World::new();
    let id = world.writes_down(ANA, Some((200, 1)), "mine", None);
    let locked = world.writes_down(ANA, Some((201, 1)), "mine, locked", PASSWORD);
    let flip = |tx: &mut bitcoin::Transaction| {
        let data = tx.output.iter_mut().find(|o| o.script_pubkey.is_op_return()).unwrap();
        let mut bytes = data.script_pubkey.to_bytes();
        *bytes.last_mut().unwrap() ^= 1;
        data.script_pubkey = bytes.into();
    };
    let locked = world.made_wrong(ANA, &locked, flip);
    let mut app = App::new(ANA);
    app.sees(&world);
    // With a password it cannot be told from a wrong one.
    assert_eq!(app.password(&world, &locked, "correct horse"), Err(PasswordError::Wrong));
    let mut world = world.without(&locked);
    let id = world.made_wrong(ANA, &id, flip);
    let state = app.sees(&world);
    assert_eq!(closed(&state, &id), Some(Closed::Damaged));
    assert_eq!(app.password(&world, &id, "x"), Err(PasswordError::Closed(Closed::Damaged)));
}

/// Somebody else's self-note, whose change goes to Ana: no key of hers is tried on it, and a
/// password starts no Argon2.
#[test]
fn a_strangers_self_note_is_not_opened_as_an_own_one() {
    let mut world = World::new();
    let id = world.writes_down(BO, Some((200, 1)), "Bo's own", PASSWORD);
    let change = script(BO, CHANGE, 0);
    let id = world.made_wrong(BO, &id, |tx| {
        let change = tx.output.iter_mut().find(|o| o.script_pubkey.as_bytes() == change).unwrap();
        change.script_pubkey = script(ANA, RECEIVE, 1).into();
    });
    let scan = world.scan(ANA);
    assert!(matches!(scan.transactions[&id].class, Class::Step { note: Note::SelfNote { .. }, .. }));
    let mut app = App::new(ANA);
    assert!(app.sees(&world).notes.iter().all(|row| row.txid != id));
    assert_eq!(app.password(&world, &id, "correct horse"), Err(PasswordError::NoSuchNote));
}

/// Ana writes to her own second notebook: sent in the first, received in the second.
#[test]
fn a_note_between_two_own_notebooks_is_sent_and_received() {
    let mut world = World::new();
    let second = card(ANA2, 0, false);
    world.records(ANA2, Some((190, 1)), &second, true);
    let carrier = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    let id = world.private(ANA, Some((201, 1)), &[second.card()], "from me to me", None);
    let held = world.placed(ANA, 0, &carrier);
    let mut from = App::new(ANA);
    assert_eq!(row(&from.sees(&world), &id).sender, Sender::Myself);
    let mut to = App::new(ANA2).knows(1, &[(&held, true)]);
    let state = to.sees(&world);
    assert_eq!(row(&state, &id).sender, from_tag(1));
    assert_eq!(to.session.text(&id), from.session.text(&id));
    assert_eq!(to.session.text(&id), Some("from me to me"));
    // The keys of the one do not open the scan of the other.
    let mixed = from.session.open_with_password(&world.scan(ANA2), &who(ANA).keys, &id, "x");
    assert_eq!(mixed, Err(PasswordError::NoSuchNote));
}

#[test]
fn what_is_not_of_one_notebook_is_refused() {
    let world = World::new();
    let server = world.server();
    let net = ChainClient::new(&server, NET);
    let try_with = |scan: usize, keys: usize, own: usize, book: usize| {
        let mut app = App::new(book);
        let mut session = Session::new(&who(ANA).keys);
        let unlocked = Unlocked { keys: &who(keys).keys, own: &who(own).own, book: &mut app.book, others: &|_| false };
        session.refresh(&net, &world.scan(scan), unlocked, &[], None).is_ok()
    };
    assert!(try_with(ANA, ANA, ANA, ANA));
    for other in [BO, ANA2] {
        assert!(!try_with(other, ANA, ANA, ANA));
        assert!(!try_with(ANA, other, ANA, ANA));
        assert!(!try_with(ANA, ANA, other, ANA));
        assert!(!try_with(ANA, ANA, ANA, other));
    }
}

// --- who sent it (9.6) ---

/// Without the promise there is no proof, so the chain says whose notebook it is from.
#[test]
fn the_chain_and_the_proof_say_who_sent_a_note() {
    for promise in [false, true] {
        let talk = talk(promise);
        let mut app = App::new(BO).knows(7, &[(&talk.ana, true)]);
        let state = app.sees(&talk.world);
        let note = row(&state, &talk.notes["contact"]);
        assert_eq!(note.sender, if promise { from_tag(7) } else { from_chain(7) });
        assert_eq!(note.not_sure, None);
        assert_eq!(state.contacts[0].chain, ContactChain::Waiting);
        assert!(state.contacts[0].taken.is_empty());

        // A stranger's card: nothing is known.
        let state = App::new(BO).sees(&talk.world);
        let note = row(&state, &talk.notes["contact"]);
        assert_eq!((note.sender, note.not_sure), (Sender::Unknown, Some(NotSure::NotOnChain)));
    }
}

/// The server is silent, lies about a spender, or names one with a junk signature: the note is
/// never shown as from the contact, and says so.
#[test]
fn a_lying_server_only_makes_it_weaker() {
    let talk = talk(false);
    let id = &talk.notes["contact"];
    let scan = talk.world.scan(BO);
    let coin = passes_on_to(talk.world.tx(&talk.ana.carrier)).unwrap();
    let next = &talk.notes["public"];
    let spoilt = spoilt(&talk.world.get(next).unwrap().raw);
    let good = talk.world.server();
    let mut earlier = talk.world.clone();
    earlier.is_at(next, Some((150, 1)));
    // Another note of Ana's on the same coin, that she never signed.
    let junk = Spender::Transaction { txid: *next, raw: spoilt.clone() };
    let servers = [
        ("silent", Server { no_spenders: true, ..good.clone() }, NotSure::NotChecked),
        ("nobody", Server { spender: [(coin, Spender::Nobody)].into(), ..good.clone() }, NotSure::NotOnChain),
        // It is left out, as if it had not been named.
        (
            "junk",
            Server { spender: [(coin, junk)].into(), bytes: [(*next, spoilt)].into(), ..good.clone() },
            NotSure::NotOnChain,
        ),
        ("a lower block", Server { txs: earlier.txs, ..good.clone() }, NotSure::ServerContradictsItself),
        ("no transaction", Server { silent: [talk.ana.carrier].into(), ..good.clone() }, NotSure::NotChecked),
        ("no tip", Server { tip: None, ..good.clone() }, NotSure::NotChecked),
    ];
    let mut app = App::new(BO).knows(7, &[(&talk.ana, true)]);
    for (name, server, why) in servers {
        let state = App::new(BO).knows(7, &[(&talk.ana, true)]).asks(&scan, &server);
        let note = row(&state, id);
        assert!(!matches!(note.sender, Sender::Contact { .. } | Sender::NotebookOf(_)), "{name}");
        assert_eq!(note.not_sure, Some(why), "{name}");
        assert_eq!(app.asks(&scan, &server).notes.len(), state.notes.len());
    }
    // The next answers are good ones: nothing of the bad ones is kept.
    assert_eq!(row(&app.asks(&scan, &good), id).sender, from_chain(7));
}

/// The chain of a contact is reorganised: what was proven waits again or is gone, in a session
/// that had it as proven too.
#[test]
fn a_proof_goes_when_its_block_goes() {
    let mut world = World::new();
    let carrier = world.records(ANA, Some((997, 1)), &card(ANA, 0, false), true);
    let ana = world.placed(ANA, 0, &carrier);
    let one = world.public(ANA, Some((998, 1)), &[BO], "one");
    let two = world.public(ANA, Some((999, 1)), &[BO], "two");
    let mut app = App::new(BO).knows(7, &[(&ana, true)]);
    let mut both = |world: &World| {
        let state = app.sees(world);
        let fresh = App::new(BO).knows(7, &[(&ana, true)]).sees(world);
        assert!(state == fresh, "a session says what a new one says");
        state
    };
    let is = |state: &NotebookState, id: &Txid| (row(state, id).sender, row(state, id).not_sure);
    let proven = (from_chain(7), None);
    let waits = (Sender::Unknown, Some(NotSure::Waiting));
    let state = both(&world);
    assert_eq!((is(&state, &one), is(&state, &two)), (proven, proven));

    world.is_at(&two, None);
    let state = both(&world);
    assert_eq!((is(&state, &one), is(&state, &two)), (proven, waits));
    assert_eq!(state.contacts[0].chain, ContactChain::Waiting);

    let state = both(&world.without(&two));
    assert_eq!((is(&state, &one), ids(&state).len()), (proven, 1));
    world.is_at(&one, None);
    world.is_at(&carrier, None);
    let state = both(&world);
    assert_eq!((is(&state, &one), is(&state, &two)), (waits, waits));
}

/// What one server proved does not count for another one (9.3).
#[test]
fn another_server_starts_at_the_card() {
    let talk = talk(false);
    let scan = talk.world.scan(BO);
    let id = &talk.notes["public"];
    let mut app = App::new(BO).knows(7, &[(&talk.ana, true)]);
    assert_eq!(row(&app.sees(&talk.world), id).sender, from_chain(7));
    let knows_nothing = Server { tip: Some(TIP), no_spenders: true, ..Default::default() };
    app.source = "b";
    let state = app.asks(&scan, &knows_nothing);
    assert!(!matches!(row(&state, id).sender, Sender::Contact { .. } | Sender::NotebookOf(_)));
}

/// Two versions of a first note bring one key and name different senders. The one that is there
/// counts, also in a session that had seen the other one first.
#[test]
fn a_replaced_first_note_does_not_say_who_sent_the_later_ones() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let carrier = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    let ana = world.placed(ANA, 0, &carrier);
    let mut before = world.clone();
    before.sides[ANA].written = WrittenCards::new(NET);
    let old = before.setup(ANA, None, bo.card(), "names nobody");
    let setup = world.setup(ANA, Some((201, 1)), bo.card(), "names Ana");
    let pair = world.pair(ANA, Some((202, 1)), (&setup, bo.card()), "the second", None);

    let mut app = App::new(BO).knows(7, &[(&ana, true)]);
    app.sees(&before);
    assert_eq!(app.session.text(&old), Some("names nobody"));
    let state = app.sees(&world);
    assert_eq!(app.session.received_setups.len(), 2);
    assert_eq!(row(&state, &pair).sender, from_tag(7));
    assert!(state == App::new(BO).knows(7, &[(&ana, true)]).sees(&world));
}

/// Both versions are in the scan. The one in a block counts, whichever has the smaller id.
#[test]
fn the_first_note_in_a_block_goes_before_its_other_version() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let carrier = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    let ana = world.placed(ANA, 0, &carrier);
    let mut before = world.clone();
    before.sides[ANA].written = WrittenCards::new(NET);
    let old = before.setup(ANA, None, bo.card(), "names nobody");
    let setup = world.setup(ANA, None, bo.card(), "names Ana");
    let pair = world.pair(ANA, Some((202, 1)), (&setup, bo.card()), "the second", None);
    world.txs.push(before.get(&old).unwrap().clone());
    for (in_block, waits, wanted) in [(setup, old, from_tag(7)), (old, setup, Sender::Unknown)] {
        world.is_at(&in_block, Some((201, 1)));
        world.is_at(&waits, None);
        let mut app = App::new(BO).knows(7, &[(&ana, true)]);
        let state = app.sees(&world);
        assert_eq!(app.session.received_setups.len(), 2);
        assert_eq!(row(&state, &pair).sender, wanted);
    }
}

/// A right tag does not say that the note was sent, nor that the first note, with the tag, was.
#[test]
fn a_note_that_rests_on_one_that_waits_says_so() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let carrier = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    let ana = world.placed(ANA, 0, &carrier);
    let note = world.private(ANA, Some((201, 1)), &[bo.card()], "one", None);
    // The first note is on another chain.
    let mut other = world.clone();
    other.new_chain(ANA);
    other.sides[ANA].change += 5;
    let setup = other.setup(ANA, None, bo.card(), "the first");
    world.txs.push(other.get(&setup).unwrap().clone());
    let sure = Standing::InBlock { height: 300, index: 0 };
    let pair = world.pair_with(ANA, Some((302, 1)), (&setup, bo.card()), sure, "the second", None);
    let is = |world: &World, id: &Txid| {
        let state = App::new(BO).knows(7, &[(&ana, true)]).sees(world);
        (row(&state, id).sender, row(&state, id).not_sure)
    };
    let waits = Some(NotSure::Waiting);
    assert_eq!(is(&world, &note), (from_tag(7), None));
    assert_eq!(is(&world, &pair), (from_tag(7), waits));
    world.is_at(&setup, Some((300, 1)));
    assert_eq!(is(&world, &pair), (from_tag(7), None));
    world.is_at(&note, None);
    world.is_at(&pair, None);
    assert_eq!(is(&world, &note), (from_tag(7), waits));

    // The server says "in a block" to the walk and "waits" to the scan.
    let talk = talk(false);
    let mut waiting = talk.world.clone();
    let ids = ["public", "contact", "contact password"].map(|name| talk.notes[name]);
    ids.iter().for_each(|id| waiting.is_at(id, None));
    let state = App::new(BO).knows(7, &[(&talk.ana, true)]).asks(&waiting.scan(BO), &talk.world.server());
    let locked = Sender::NotOpen { notebook_of: Some(7) };
    let got = ids.map(|id| (row(&state, &id).sender, row(&state, &id).not_sure));
    assert_eq!(got, [(from_chain(7), waits), (from_chain(7), waits), (locked, waits)]);
}

/// Two contacts on one chain: a note that only the chain knows is said to be from neither, in
/// whatever order the contacts stand.
#[test]
fn a_chain_that_fits_two_contacts_names_none() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let first = world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let first = world.placed(ANA, 0, &first);
    // Somebody else will name the first card.
    world.sides[CY].written = world.sides[ANA].written.clone();
    let early = world.public(ANA, Some((201, 1)), &[BO], "before the second card");
    let second = world.records(ANA, Some((202, 1)), &card(ANA, 1, true), true);
    let second = world.placed(ANA, 1, &second);
    let public = world.public(ANA, Some((203, 1)), &[BO], "for all");
    let tagged = world.private(ANA, Some((204, 1)), &[bo.card()], "with a tag", None);
    let locked = world.private(ANA, Some((205, 1)), &[bo.card()], "locked", PASSWORD);
    let with_both = world.sides[ANA].written.clone();
    world.sides[ANA].written = WrittenCards::new(NET);
    let bare = world.private(ANA, Some((206, 1)), &[bo.card()], "names nobody", None);
    // From a chain that nobody knows, with the tag of a card that both have.
    world.sides[ANA].written = with_both;
    world.new_chain(ANA);
    let elsewhere = world.private(ANA, Some((207, 1)), &[bo.card()], "from elsewhere", None);
    let claimed = world.private(CY, Some((208, 1)), &[bo.card()], "I am Ana", None);
    let none = (Sender::Unknown, Some(NotSure::SeveralContacts));
    let closed = (Sender::NotOpen { notebook_of: None }, Some(NotSure::SeveralContacts));
    for turned in [false, true] {
        let (one, two) = ([(&first, true)], [(&second, true)]);
        let app = App::new(BO);
        let mut app = if turned { app.knows(2, &two).knows(1, &one) } else { app.knows(1, &one).knows(2, &two) };
        let state = app.sees(&world);
        let is = |id: &Txid| (row(&state, id).sender, row(&state, id).not_sure);
        assert_eq!(is(&early), (from_chain(1), None), "{turned}");
        for id in [&public, &bare] {
            assert_eq!(is(id), none, "{turned}");
        }
        // The first contact does not get the card that the second one has, so its tag names one.
        assert_eq!(state.contacts[usize::from(turned)].not_taken, Some(NotTaken::OfContact(2)));
        for id in [&tagged, &elsewhere] {
            assert_eq!(is(id), (from_tag(2), None), "{turned}");
        }
        assert_eq!(is(&locked), closed, "{turned}");
        assert_eq!(is(&claimed), (Sender::SaysItIsFrom(1), Some(NotSure::NotOnChain)), "{turned}");
        // Both have the first card.
        let state = App::new(BO).knows(1, &one).knows(2, &one).sees(&world);
        assert_eq!((row(&state, &claimed).sender, row(&state, &claimed).not_sure), none);
        // One contact with both cards is one contact.
        let state = App::new(BO).knows(3, &[(&first, true), (&second, false)]).sees(&world);
        assert_eq!(row(&state, &public).sender, from_chain(3));
        assert_eq!(row(&state, &tagged).sender, from_tag(3));
    }
}

/// Two contacts on one chain. The right tag of the one goes before the chain of the other.
#[test]
fn a_right_tag_goes_before_the_chain_of_another_contact() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let first = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    let first = world.placed(ANA, 0, &first);
    let setup = world.setup(ANA, Some((201, 1)), bo.card(), "with the first card");
    let with_first = world.sides[ANA].written.clone();
    let second = world.records(ANA, Some((202, 1)), &card(ANA, 1, true), true);
    let second = world.placed(ANA, 1, &second);
    world.sides[ANA].written = with_first;
    let pair = world.pair(ANA, Some((203, 1)), (&setup, bo.card()), "still with the first", None);
    for turned in [false, true] {
        let (one, two) = ([(&first, true)], [(&second, true)]);
        let app = App::new(BO);
        let app = if turned { app.knows(2, &two).knows(1, &one) } else { app.knows(1, &one).knows(2, &two) };
        let mut app = app;
        assert_eq!(row(&app.sees(&world), &pair).sender, from_tag(1), "{turned}");
    }
}

/// The names in the note of a card that the contact never had, and a note on the chain that
/// names somebody else.
#[test]
fn a_note_that_only_names_a_contact_is_not_from_them() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let anas = card(ANA, 0, false);
    let carrier = world.records(ANA, Some((200, 1)), &anas, true);
    let ana = world.placed(ANA, 0, &carrier);
    // Cy names Ana's card, which is public: the hash is on the chain.
    let mut lying = world.clone();
    lying.sides[CY].written = world.sides[ANA].written.clone();
    let id = lying.private(CY, Some((201, 1)), &[bo.card()], "I am Ana", None);
    let mut app = App::new(BO).knows(7, &[(&ana, true)]);
    let state = app.sees(&lying);
    let note = row(&state, &id);
    assert_eq!((note.sender, note.not_sure), (Sender::SaysItIsFrom(7), Some(NotSure::NotOnChain)));

    // The other way round: on Ana's chain, naming Cy.
    let cy = world.records(CY, Some((190, 1)), &card(CY, 0, false), true);
    let cy = world.placed(CY, 0, &cy);
    world.sides[ANA].written = world.sides[CY].written.clone();
    let id = world.private(ANA, Some((202, 1)), &[bo.card()], "I am Cy", None);
    let state = App::new(BO).knows(7, &[(&ana, true)]).knows(8, &[(&cy, true)]).sees(&world);
    let by = By::Chain { names_another_card: true };
    assert_eq!(row(&state, &id).sender, Sender::Contact { contact: 7, by });
}

/// A chain that was broken: the reason comes with the note that names its card.
#[test]
fn a_broken_or_ended_chain_is_told() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let carrier = world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let ana = world.placed(ANA, 0, &carrier);
    let (mut broken, mut ended) = (world.clone(), world.clone());
    let coin = broken.newest(ANA);
    broken.moves(ANA, Some((201, 1)), &coin);
    ended.ends(ANA, Some((201, 1)));
    let broken = (broken, ContactChain::Broken, NotSure::ChainBroken);
    let rows = [broken, (ended, ContactChain::Ended, NotSure::ChainEnded)];
    for (mut world, chain, why) in rows {
        world.sides[ANA].chain = OpenChain::None;
        let id = world.private(ANA, Some((202, 1)), &[bo.card()], "again", None);
        let strange = world.public(CY, Some((203, 1)), &[BO], "from nobody Bo knows");
        let state = App::new(BO).knows(7, &[(&ana, true)]).sees(&world);
        assert_eq!(state.contacts[0].chain, chain);
        assert_eq!((row(&state, &id).sender, row(&state, &id).not_sure), (Sender::SaysItIsFrom(7), Some(why)));
        let strange = row(&state, &strange);
        assert_eq!((strange.sender, strange.not_sure), (Sender::Unknown, Some(NotSure::NotOnChain)));
    }
    // A card that its transaction does not have is refused.
    let mut wrong = ana.clone();
    wrong.card = card(ANA, 1, false).card().clone();
    let state = App::new(BO).knows(7, &[(&wrong, true)]).sees(&world);
    assert_eq!(state.contacts[0].chain, ContactChain::NotRecorded);
}

/// A new card on the chain is taken over. One that the user takes by hand ends what the old one
/// proves, from the place of the new one on.
#[test]
fn a_replaced_card_counts_up_to_the_new_one() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let first = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    let ana = world.placed(ANA, 0, &first);
    let by_old = world.private(ANA, Some((205, 4)), &[bo.card()], "with the old card", None);
    let mut same_chain = world.clone();
    let second = same_chain.records(ANA, Some((206, 1)), &card(ANA, 1, true), true);
    let by_new = same_chain.private(ANA, Some((207, 1)), &[bo.card()], "with the new card", None);
    let new = same_chain.placed(ANA, 1, &second);
    let mut app = App::new(BO).knows(7, &[(&ana, true)]);
    let state = app.sees(&same_chain);
    assert!(state.contacts[0].taken == [new.clone()]);
    // Also when the walk goes on from where it stopped.
    let again = app.sees(&same_chain);
    assert!(again.contacts == state.contacts && again.notes == state.notes);
    for id in [&by_old, &by_new] {
        assert_eq!(row(&state, id).sender, from_tag(7));
    }
    let state = App::new(BO).knows(7, &[(&ana, true), (&new, false)]).sees(&same_chain);
    assert!(state.contacts[0].taken.is_empty());
    for id in [&by_old, &by_new] {
        assert_eq!(row(&state, id).sender, from_tag(7));
    }

    // Another chain, whose card was accepted by hand: in a block after the note, in the same
    // block before and after it, and earlier.
    let later = world.public(ANA, Some((207, 1)), &[BO], "later, on the old chain");
    let old_coin = world.newest(ANA);
    world.sides[ANA].chain = OpenChain::None;
    world.sides[ANA].coins.retain(|c| c.outpoint != old_coin);
    let second = world.records(ANA, Some((206, 1)), &card(ANA, 1, true), true);
    let new = world.placed(ANA, 1, &second);
    let after = [Some((206, 1)), Some((205, 5)), None].map(|at| (at, true));
    let before = [Some((205, 3)), Some((204, 9))].map(|at| (at, false));
    for (at, counts) in after.into_iter().chain(before) {
        world.is_at(&second, at);
        let mut app = App::new(BO).knows(7, &[(&ana, true), (&new, true)]);
        let state = app.sees(&world);
        assert_eq!(row(&state, &by_old).sender == from_tag(7), counts, "{at:?}");
        // What the chain alone proves ends at the new card, too.
        let wanted = if at.is_none() { from_chain(7) } else { Sender::Unknown };
        assert_eq!(row(&state, &later).sender, wanted, "{at:?}");
        // The place in the block is not known: the note does not count as one from before.
        let quiet = Server { no_positions: true, ..world.server() };
        let state = App::new(BO).knows(7, &[(&ana, true), (&new, true)]).asks(&world.scan(BO), &quiet);
        let sure = counts && at.is_none_or(|at| at.0 != 205);
        assert_eq!(row(&state, &by_old).sender == from_tag(7), sure, "{at:?} without places");
        // Nor does it if only one of the two places is not known.
        for id in [by_old, second] {
            let half = Server { places: [(id, (205, None))].into(), ..world.server() };
            let state = App::new(BO).knows(7, &[(&ana, true), (&new, true)]).asks(&world.scan(BO), &half);
            if at.is_some_and(|at| at.0 == 205) {
                assert_ne!(row(&state, &by_old).sender, from_tag(7), "{at:?}");
            }
        }
    }
    // The server does not know the new card.
    let gone = world.without(&second);
    let state = App::new(BO).knows(7, &[(&ana, true), (&new, true)]).sees(&gone);
    assert!(!matches!(row(&state, &by_old).sender, Sender::Contact { .. }));
}

/// A contact's card of which the chain has only the hash, taken without asking: its promise counts
/// for the notes after it, and it is the one that a first note names.
#[test]
fn a_held_card_behind_a_hash_counts_for_the_notes_after_it() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let first = world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let ana = world.placed(ANA, 0, &first);
    let before = world.public(ANA, Some((205, 1)), &[BO], "before the promise");
    let second = world.records(ANA, Some((206, 1)), &card(ANA, 1, true), false);
    let new = world.placed(ANA, 1, &second);
    let setup = world.setup(ANA, Some((207, 1)), bo.card(), "the first");
    let pair = world.pair(ANA, Some((208, 1)), (&setup, bo.card()), "the second", None);
    // Somebody with only the spending key of Ana goes on.
    world.sides[ANA].written = WrittenCards::new(NET);
    let unproven = world.private(ANA, Some((209, 1)), &[bo.card()], "I am Ana", None);
    let state = App::new(BO).knows(7, &[(&ana, true), (&new, false)]).sees(&world);
    let senders = [&before, &setup, &pair, &unproven].map(|id| row(&state, id).sender);
    assert_eq!(senders, [from_chain(7), from_tag(7), from_tag(7), Sender::NotebookOf(7)]);

    // After another card by hand the one behind the hash proves only what stands before that.
    let coin = world.newest(ANA);
    world.sides[ANA].chain = OpenChain::None;
    world.sides[ANA].coins.retain(|c| c.outpoint != coin);
    let other = world.records(ANA, Some((208, 2)), &card(ANA, 2, true), true);
    let other = world.placed(ANA, 2, &other);
    let state = App::new(BO).knows(7, &[(&ana, true), (&new, false), (&other, true)]).sees(&world);
    let senders = [&before, &setup, &pair, &unproven].map(|id| row(&state, id).sender);
    assert_eq!(senders, [from_chain(7), from_tag(7), from_tag(7), Sender::Unknown]);
}

/// The block of a card that was taken without asking goes, and the card is recorded again
/// elsewhere on the chain. The contact gets it from the card before it.
#[test]
fn a_card_whose_block_goes_is_taken_again() {
    let mut world = World::new();
    let first = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    let ana = world.placed(ANA, 0, &first);
    let mut old = world.clone();
    let gone = old.records(ANA, Some((205, 1)), &card(ANA, 1, true), true);
    let gone = old.placed(ANA, 1, &gone);
    world.public(ANA, Some((205, 1)), &[], "instead of it");
    let state = App::new(BO).knows(7, &[(&ana, true), (&gone, false)]).sees(&world);
    assert_eq!((state.contacts[0].chain, state.contacts[0].taken.len()), (ContactChain::NotRecorded, 0));

    let again = world.records(ANA, Some((206, 1)), &card(ANA, 1, true), true);
    let again = world.placed(ANA, 1, &again);
    let state = App::new(BO).knows(7, &[(&ana, true), (&gone, false)]).sees(&world);
    assert_eq!(state.contacts[0].chain, ContactChain::Checked);
    assert!(state.contacts[0].taken == [again.clone()] && state.contacts[0].not_taken.is_none());
    let state = App::new(BO).knows(7, &[(&ana, true), (&gone, false), (&again, false)]).sees(&world);
    assert!(state.contacts[0].chain == ContactChain::Checked && state.contacts[0].taken.is_empty());
    // One that was taken by hand never goes back to the chain before it.
    let state = App::new(BO).knows(7, &[(&ana, true), (&gone, true)]).sees(&world);
    assert_eq!((state.contacts[0].chain, state.contacts[0].taken.len()), (ContactChain::NotRecorded, 0));
}

/// The card in use is gone, and the one that the chain has instead is refused. So the gone one stays in
/// use, and it is remembered that it is not there, until a server has it there again.
#[test]
fn a_gone_card_stays_gone_while_the_one_instead_is_refused() {
    let mut world = World::new();
    let first = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    let ana = world.placed(ANA, 0, &first);
    let mut before = world.clone();
    let mut before_other = world.clone();
    let gone = before.records(ANA, Some((205, 1)), &card(ANA, 1, true), true);
    let gone = before.placed(ANA, 1, &gone);
    // Another card than the one that comes instead: that one has keys that are new for the contact.
    let gone_other = before_other.records(ANA, Some((205, 1)), &card(ANA, 2, true), true);
    let gone_other = before_other.placed(ANA, 2, &gone_other);
    world.public(ANA, Some((205, 1)), &[], "instead of it");
    let again = world.records(ANA, Some((206, 1)), &card(ANA, 1, true), true);
    let again = world.placed(ANA, 1, &again);
    let copy = world.records(CY, Some((207, 1)), &card(ANA, 1, true), true);
    let copy = PlacedCard { card: again.card.clone(), origin: world.tx(&copy).inputs()[0].spends, carrier: copy };
    let mut broken = world.clone();
    let coin = broken.newest(ANA);
    broken.moves(ANA, Some((208, 1)), &coin);
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Case { Taken, StoppedBefore, OfAnother, Broken }
    use crate::notebook_cards::Over;
    for case in [Case::Taken, Case::StoppedBefore, Case::OfAnother, Case::Broken] {
        for saved in [false, true] {
            let (gone, before) = if case == Case::OfAnother { (&gone_other, &before_other) } else { (&gone, &before) };
            let mut app = App::new(BO).knows(7, &[(&ana, true), (gone, false)]);
            if matches!(case, Case::StoppedBefore | Case::Broken) {
                app.contacts[0].trust = serde_json::from_str(r#"{"stopped":true}"#).unwrap();
            }
            if case == Case::OfAnother {
                app = app.knows(8, &[(&copy, true)]);
            }
            if saved {
                app.contacts[0].set_not_recorded();
            }
            let state = app.sees(if case == Case::Broken { &broken } else { &world });
            let mut contacts = app.contacts.clone();
            state.take_over(&mut contacts).unwrap();
            let (found, now) = (&state.contacts[0], &contacts[0]);
            if case == Case::Taken {
                assert!(found.taken == [again.clone()] && !now.is_not_recorded(), "{saved}");
                continue;
            }
            assert!(found.taken.is_empty() && found.not_taken.is_some() && now.cards.len() == 2, "{case:?} {saved}");
            assert!(now.is_not_recorded(), "{case:?} {saved}: private notes would be sealed for a card that is not there");
            let over = (case == Case::Broken).then_some(Over::Broken);
            let chain = if over.is_some() { ContactChain::Broken } else { ContactChain::NotRecorded };
            assert_eq!((now.chain_is_over(), found.chain), (over, chain), "{case:?} {saved}");
            // The block with it is there again.
            app.contacts = contacts;
            app.sees(before).take_over(&mut app.contacts).unwrap();
            assert!(!app.contacts[0].is_not_recorded(), "{case:?} {saved}");
        }
    }
}

/// Every card from before one that the user took by hand proves only what stands before that
/// one, also those that were replaced without asking, and before each further one taken by
/// hand. The places are those of the vectors.
#[test]
fn a_card_taken_by_hand_limits_all_before_it() {
    let all: Value = serde_json::from_str(include_str!("../../docs/note-format-vectors.json")).unwrap();
    let cases = all["cards_before_one_taken_by_hand"].as_array().unwrap();
    assert_eq!(cases.len(), 3);
    let place = |v: &Value| v.as_array().map(|at| (at[0].as_u64().unwrap() as u32, at[1].as_u64().unwrap() as u32));
    let taken = cases[0]["cards"].as_array().unwrap();
    assert_eq!(taken.len(), 5);

    let mut world = World::new();
    let bo = card(BO, 0, false);
    let (mut held, mut written, mut on_chain) = (Vec::new(), Vec::new(), Vec::new());
    for (number, how) in taken.iter().enumerate() {
        let by_hand = how["by_hand"].as_bool().unwrap();
        if by_hand && number > 0 {
            on_chain.push(world.public(ANA, Some((230, number as u32)), &[BO], "late on the old chain"));
            world.new_chain(ANA);
        }
        let number = number as u8;
        let carrier = world.records(ANA, place(&how["at"]), &card(ANA, number, true), true);
        held.push((world.placed(ANA, number, &carrier), by_hand));
        written.push(world.sides[ANA].written.clone());
        let (height, _) = place(&how["at"]).unwrap();
        on_chain.push(world.public(ANA, Some((height + 1, 1)), &[BO], "soon after the card"));
    }
    // Whoever has the phrase can name any of them, from a chain that no contact knows.
    world.new_chain(ANA);
    let named: Vec<_> = written
        .into_iter()
        .map(|cards| {
            world.sides[ANA].written = cards;
            world.private(ANA, None, &[bo.card()], "names a card", None)
        })
        .collect();

    let app = |count: usize| {
        let held: Vec<_> = held[..count].iter().map(|(card, by_hand)| (card, *by_hand)).collect();
        App::new(BO).knows(7, &held)
    };
    // By the chain alone, public notes: card 0, 1, late, 2, 3, late, 4.
    let chains = [
        [true, true, false, true, true, false, true],
        // The chain of card 2 waits, and what stands on it is not proven.
        [true, true, false, false, false, false, true],
        [true, true, false, false, false, false, true],
    ];
    for (case, chains) in cases.iter().zip(chains) {
        for ((card, _), how) in held.iter().zip(case["cards"].as_array().unwrap()) {
            world.is_at(&card.carrier, place(&how["at"]));
        }
        let rows = case["notes"].as_array().unwrap();
        assert_eq!(rows.len(), 35);
        let places: Vec<Where> = rows.iter().take(7).map(|row| place(&row["at"])).collect();
        for at in places {
            named.iter().for_each(|id| world.is_at(id, at));
            let state = app(5).sees(&world);
            for row_of in rows.iter().filter(|row| place(&row["at"]) == at) {
                let number = row_of["names"].as_u64().unwrap() as usize;
                let right = row_of["tag"] == "right-tag";
                assert_eq!(row(&state, &named[number]).sender == from_tag(7), right, "{} {row_of}", case["what"]);
            }
            // With the first three only card 0 and 1 have a limit.
            let limit = place(&case["cards"][2]["at"]);
            let state = app(3).sees(&world);
            for (number, id) in named[..3].iter().enumerate() {
                let right = number == 2 || at.is_some_and(|at| limit.is_none_or(|limit| at < limit));
                assert_eq!(row(&state, id).sender == from_tag(7), right, "{number} {at:?}");
            }
        }
        let state = app(5).sees(&world);
        let from: Vec<bool> = on_chain.iter().map(|id| row(&state, id).sender == from_chain(7)).collect();
        assert_eq!(from, chains, "{}", case["what"]);
    }
}

/// Two contacts, whatever their order, give the same senders.
#[test]
fn the_order_of_the_contacts_does_not_matter() {
    let mut world = World::new();
    let bo = card(BO, 0, false);
    let mut held = Vec::new();
    let mut notes = Vec::new();
    for n in [ANA, CY] {
        let carrier = world.records(n, Some((200, n as u32)), &card(n, 0, n == CY), true);
        held.push(world.placed(n, 0, &carrier));
        notes.push(world.private(n, Some((201, n as u32)), &[bo.card()], names(n), None));
        notes.push(world.public(n, Some((202, n as u32)), &[BO], names(n)));
    }
    let senders = |app: App| {
        let mut app = app;
        let state = app.sees(&world);
        notes.iter().map(|id| row(&state, id).sender).collect::<Vec<_>>()
    };
    let wanted = [from_chain(1), from_chain(1), from_tag(2), from_chain(2)];
    assert_eq!(senders(App::new(BO).knows(1, &[(&held[0], true)]).knows(2, &[(&held[1], true)])), wanted);
    assert_eq!(senders(App::new(BO).knows(2, &[(&held[1], true)]).knows(1, &[(&held[0], true)])), wanted);
}

/// A chain that is longer than one check goes (9.3): the rest comes with the next refresh.
#[test]
fn a_long_chain_is_checked_in_parts() {
    let mut world = World::new();
    let carrier = world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let ana = world.placed(ANA, 0, &carrier);
    for i in 1..100 {
        world.public(ANA, Some((200 + i, 1)), &[], "between");
    }
    let next = world.records(ANA, Some((300, 1)), &card(ANA, 1, false), true);
    let next = world.placed(ANA, 1, &next);
    for i in 301..410 {
        world.public(ANA, Some((i, 1)), &[], "between");
    }
    let late = world.public(ANA, Some((410, 1)), &[BO], "a late one");
    let mut app = App::new(BO).knows(7, &[(&ana, true)]);
    let state = app.sees(&world);
    assert_eq!(state.contacts[0].chain, ContactChain::NotChecked);
    let row_of_it = row(&state, &late);
    assert_eq!((row_of_it.sender, row_of_it.not_sure), (Sender::Unknown, Some(NotSure::NotChecked)));
    let state = app.sees(&world);
    assert_eq!(state.contacts[0].chain, ContactChain::Checked);
    assert_eq!(row(&state, &late).sender, from_chain(7));
    assert!(state.contacts[0].taken == [next], "it was passed in the first part");
}

/// The second refresh goes on where the first one stopped.
#[test]
fn a_second_refresh_asks_less() {
    let talk = talk(false);
    let mut world = talk.world.clone();
    let last = talk.notes["pair waiting"];
    world.is_at(&last, Some((210, 1)));
    let mut app = App::new(BO).knows(7, &[(&talk.ana, true)]);
    let scan = world.scan(BO);
    let mut asked = |server: Server| {
        let state = app.asks(&scan, &server);
        assert_eq!(state.contacts[0].chain, ContactChain::Checked);
        assert_eq!(row(&state, &talk.notes["contact"]).sender, from_chain(7));
        assert_eq!(row(&state, &last).sender, from_chain(7));
        let asked = server.asked.into_inner();
        let mut each = asked.clone();
        each.sort();
        each.dedup_by(|a, b| a == b && a != "spender");
        assert_eq!(each.len(), asked.len(), "nothing is asked twice");
        asked.len()
    };
    let first = asked(world.server());
    let second = asked(world.server());
    assert!(second * 3 < first, "{first} and then {second}");
}

// --- marks, the locked list, and secrets ---

#[test]
fn the_marks_of_the_book_come_with_the_notes() {
    let mut world = World::new();
    let id = world.public(ANA, Some((200, 1)), &[], "one");
    let mut app = App::new(ANA);
    let marks = Marks { read: true, hidden: false, verified_by_you: true, sender: None };
    app.book.set_marks(&who(ANA).keys, id, marks.clone()).unwrap();
    assert!(row(&app.sees(&world), &id).marks == marks);
}

#[test]
fn while_locked_nothing_private_is_open() {
    let talk = talk(true);
    for n in [ANA, BO] {
        let scan = talk.world.scan(n);
        let rows = while_locked(&scan);
        let open = App::new(n).asks(&scan, &talk.world.server());
        assert_eq!(rows.iter().map(|r| r.txid).collect::<Vec<_>>(), ids(&open));
        for row in rows {
            assert!(!matches!(row.sender, Sender::Contact { .. }));
            if let What::Private { closed, .. } = row.what {
                assert_eq!(closed, Some(Closed::Locked));
            }
        }
    }
}

/// The keys and texts wipe themselves; and what can be printed has no text, id or script.
#[test]
fn secrets_are_wiped_and_not_printed() {
    fn wipes<T: zeroize::ZeroizeOnDrop>(_: &T) {}
    let talk = talk(true);
    let mut app = App::new(BO).knows(7, &[(&talk.ana, true)]);
    let state = app.sees(&talk.world);
    assert!(!app.session.received_setups.is_empty());
    for opened in app.session.opened.values() {
        match opened {
            Opened::Myself(text) | Opened::SentPair(text) => wipes(text),
            Opened::Sent(content) => wipes(content),
            Opened::Received(note) => wipes(note.content()),
            Opened::Pair(text, _) => wipes(text),
        }
    }
    let rows = state.notes.iter().map(|r| format!("{:?} {:?} {:?}", r.sender, r.not_sure, r.place));
    let mut shown: Vec<String> = rows.collect();
    shown.push(format!("{:?} {:?}", state.cards, state.contacts[0].chain));
    shown.push(format!("{:?} {}", mixed_up(), mixed_up()));
    for e in [PasswordError::Wrong, PasswordError::OutOfMemory, PasswordError::Closed(Closed::Damaged)] {
        shown.push(format!("{e:?} {e}"));
    }
    for e in [NoAnswer::NotInScan, NoAnswer::TwoSpends, NoAnswer::NotSigned, NoAnswer::PlaceNotKnown] {
        shown.push(format!("{e:?} {e}"));
    }
    let shown = shown.join("\n");
    for (name, text) in TEXTS {
        assert!(!shown.contains(text));
        let id = talk.notes[name];
        assert!(!shown.contains(&hex::encode(id)) && !shown.contains(&txid_hex(&id)));
    }
    assert!(!shown.contains(&hex::encode(script(BO, RECEIVE, 0))) && !shown.contains("Ana"));
}
