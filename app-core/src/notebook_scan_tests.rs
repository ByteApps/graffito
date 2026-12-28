//! Tests of `notebook_scan`, over a made-up chain served through the real
//! `ChainClient`. The accounts come from made-up seeds.

use std::cell::RefCell;
use std::collections::HashMap;

use bitcoin::bip32::{ChildNumber, Xpriv, Xpub};
use bitcoin::hashes::Hash;
use bitcoin::secp256k1::{Message, Secp256k1};
use bitcoin::sighash::{EcdsaSighashType, SighashCache};
use bitcoin::{absolute, transaction, Amount, OutPoint, ScriptBuf, Transaction, TxIn, TxOut, Witness};
use notes_core::note_format::coins::{newest_coin, ChainState};
use notes_core::note_format::output::data_script;
use notes_core::note_format::read::Note;
use notes_core::note_format::record::{END_RECORD, PAYMENT_RECORD};
use notes_core::Network;

use super::*;
use crate::notebook_account::{mailbox_index, CHANGE};

const NET: Network = Network::Regtest;

fn account(number: u32) -> Xpriv {
    let path = [84, 1, number].map(|i| ChildNumber::from_hardened_idx(i).unwrap());
    let master = Xpriv::new_master(bitcoin::Network::Regtest, &[9; 32]).unwrap();
    master.derive_priv(&Secp256k1::new(), &path).unwrap()
}

fn notebook_at(number: u32) -> Result<Notebook, Error> {
    let xpub = Xpub::from_priv(&Secp256k1::new(), &account(number));
    Notebook::from_account_xpub(&xpub, None, NET)
}

fn notebook() -> Notebook {
    notebook_at(0).unwrap()
}

fn mine(chain: usize, index: u32) -> ScriptBuf {
    notebook().address(chain, index).unwrap().spk.into()
}

fn stranger() -> ScriptBuf {
    [&[0, 20][..], &[7; 20]].concat().into()
}

fn pay(script_pubkey: ScriptBuf, sats: u64) -> TxOut {
    TxOut { value: Amount::from_sat(sats), script_pubkey }
}

fn data(payload: &[u8]) -> TxOut {
    pay(data_script(payload).unwrap().into(), 0)
}

fn id_of(tx: &Transaction) -> Txid {
    tx.compute_txid().to_byte_array()
}

fn shown(tx: &Transaction) -> String {
    tx.compute_txid().to_string()
}

/// A transaction of a stranger; `salt` keeps two equal ones apart.
fn from_outside(salt: u32, output: Vec<TxOut>) -> Transaction {
    let previous_output = OutPoint { txid: Hash::from_byte_array([1; 32]), vout: salt };
    build(vec![TxIn { previous_output, ..TxIn::default() }], output)
}

fn build(input: Vec<TxIn>, output: Vec<TxOut>) -> Transaction {
    Transaction { version: transaction::Version::TWO, lock_time: absolute::LockTime::ZERO, input, output }
}

/// Spends output `vout` of `from`, a coin at `chain`/`index` of notebook 0, signed.
fn spend(from: &Transaction, vout: u32, chain: u32, index: u32, output: Vec<TxOut>) -> Transaction {
    let secp = Secp256k1::new();
    let path = [chain, index].map(|i| ChildNumber::from_normal_idx(i).unwrap());
    let key = account(0).derive_priv(&secp, &path).unwrap().private_key;
    let public = key.public_key(&secp);
    let previous_output = OutPoint { txid: from.compute_txid(), vout };
    let mut tx = build(vec![TxIn { previous_output, ..TxIn::default() }], output);
    let coin = &from.output[vout as usize];
    let hash = SighashCache::new(&tx)
        .p2wpkh_signature_hash(0, &coin.script_pubkey, coin.value, EcdsaSighashType::All)
        .unwrap();
    let signature = secp.sign_ecdsa(&Message::from_digest(hash.to_byte_array()), &key);
    let signature = bitcoin::ecdsa::Signature::sighash_all(signature);
    tx.input[0].witness = Witness::p2wpkh(&signature, &public);
    tx
}

/// An Esplora server over a list of transactions.
#[derive(Default)]
struct Chain {
    txs: Vec<(Transaction, Option<u64>)>,
    paths: RefCell<Vec<String>>,
    /// The request with this number fails, counted from 0.
    fail_at: Option<usize>,
    /// Bytes served for an id instead of its own.
    wrong: HashMap<String, Transaction>,
    /// Histories are cut after this many transactions.
    shows_only: Option<usize>,
    /// A transaction that is listed and not served.
    lacks: Option<String>,
    /// The numbers of an address do not move when a transaction is confirmed,
    /// as some backends' do not.
    blind_stats: bool,
}

impl Chain {
    fn of(txs: &[(&Transaction, Option<u64>)]) -> Self {
        Chain { txs: txs.iter().map(|(t, h)| ((*t).clone(), *h)).collect(), ..Chain::default() }
    }

    fn script_of(address: &str) -> ScriptBuf {
        address.parse::<bitcoin::Address<_>>().unwrap().assume_checked().script_pubkey()
    }

    fn history(&self, address: &str) -> Vec<(&Transaction, Option<u64>)> {
        let script = Self::script_of(address);
        let spends = |input: &TxIn| {
            let from = input.previous_output;
            let made = self.txs.iter().find(|(t, _)| t.compute_txid() == from.txid);
            made.is_some_and(|(t, _)| t.output[from.vout as usize].script_pubkey == script)
        };
        let touches = |t: &Transaction| t.output.iter().any(|o| o.script_pubkey == script) || t.input.iter().any(spends);
        self.txs.iter().filter(|(t, _)| touches(t)).map(|(t, h)| (t, *h)).collect()
    }

    fn requests(&self) -> Vec<String> {
        self.paths.borrow_mut().drain(..).collect()
    }
}

impl Transport for &Chain {
    fn get_text(&self, path: &str) -> Result<String, Error> {
        let number = self.paths.borrow().len();
        self.paths.borrow_mut().push(path.to_string());
        if self.fail_at == Some(number) {
            return Err(Error::Transport("down".into()));
        }
        if let Some(id) = path.strip_prefix("/tx/").and_then(|p| p.strip_suffix("/hex")) {
            let held = self.wrong.get(id).or_else(|| self.txs.iter().map(|(t, _)| t).find(|t| shown(t) == id));
            let held = held.filter(|_| self.lacks.as_deref() != Some(id));
            return held.map(bitcoin::consensus::encode::serialize_hex).ok_or_else(|| Error::Http("404".into()));
        }
        let rest = path.strip_prefix("/address/").unwrap();
        let (address, route) = rest.split_once('/').unwrap_or((rest, ""));
        if route.starts_with("txs/chain/") {
            return Ok("[]".into());
        }
        let history = self.history(address);
        if route == "txs" {
            let list: Vec<_> = history
                .iter()
                .take(self.shows_only.unwrap_or(usize::MAX))
                .map(|(t, height)| {
                    let status = serde_json::json!({"confirmed": height.is_some(), "block_height": height});
                    serde_json::json!({"txid": shown(t), "vin": [], "vout": [], "status": status})
                })
                .collect();
            return Ok(serde_json::json!(list).to_string());
        }
        let count = |confirmed: bool| history.iter().filter(|(_, h)| h.is_some() == confirmed).count();
        if self.blind_stats {
            let tx_count = u8::from(!history.is_empty());
            return Ok(serde_json::json!({"chain_stats": {"tx_count": tx_count}}).to_string());
        }
        Ok(serde_json::json!({
            "chain_stats": {"tx_count": count(true)},
            "mempool_stats": {"tx_count": count(false)},
        })
        .to_string())
    }

    fn post_text(&self, _: &str, _: String) -> Result<String, Error> {
        panic!("a scan sends nothing")
    }
}

fn client(chain: &Chain) -> ChainClient<&Chain> {
    ChainClient::new(chain, NET)
}

fn scan(chain: &Chain) -> (NotebookScan, AddressBook) {
    let mut book = AddressBook::new(&notebook()).unwrap();
    let found = scan_notebook(&client(chain), &notebook(), &mut book, None).unwrap();
    (found, book)
}

fn coins(scan: &NotebookScan) -> Vec<(u32, u32, u64)> {
    let mut list: Vec<_> = scan.coins.iter().map(|c| (c.coin.place.chain, c.coin.place.index, c.coin.sats)).collect();
    list.sort();
    list
}

fn of<'a>(scan: &'a NotebookScan, tx: &Transaction) -> &'a ScannedTx {
    &scan.transactions[&id_of(tx)]
}

/// A top-up, then three public notes in a chain.
fn three_notes() -> [Transaction; 4] {
    let top_up = from_outside(0, vec![pay(mine(RECEIVE, 1), 50_000)]);
    let first = spend(&top_up, 0, 0, 1, vec![pay(mine(CHANGE, 0), 40_000), data(b"one")]);
    let second = spend(&first, 0, 1, 0, vec![pay(mine(CHANGE, 1), 30_000), data(b"two")]);
    let third = spend(&second, 0, 1, 1, vec![pay(mine(CHANGE, 2), 20_000), data(b"three")]);
    [top_up, first, second, third]
}

fn confirmed(txs: &[Transaction]) -> Chain {
    Chain::of(&txs.iter().map(|t| (t, Some(100))).collect::<Vec<_>>())
}

fn no_path_twice(paths: &[String]) {
    let different: BTreeSet<_> = paths.iter().collect();
    assert_eq!(different.len(), paths.len(), "a request was made twice");
}

#[test]
fn an_empty_notebook_costs_one_question_per_address_within_the_gap() {
    let chain = Chain::default();
    let (found, book) = scan(&chain);
    assert!(!found.has_history());
    assert!(found.coins.is_empty());
    assert_eq!(book, AddressBook::new(&notebook()).unwrap());
    let paths = chain.requests();
    assert_eq!(paths.len(), 40);
    no_path_twice(&paths);
}

#[test]
fn notes_are_own_steps_and_only_the_last_change_is_a_coin() {
    let txs = three_notes();
    let chain = confirmed(&txs);
    let (found, book) = scan(&chain);
    // 22 receive and 23 change addresses, 245 more mailboxes; 4 addresses with a
    // history of 2 requests each; 4 transactions.
    let paths = chain.requests();
    assert_eq!(paths.len(), 290 + 8 + 4);
    no_path_twice(&paths);
    assert_eq!(coins(&found), [(1, 2, 20_000)]);
    assert!(book.is_used(RECEIVE, 1) && book.is_used(CHANGE, 2));
    let note = of(&found, &txs[1]);
    assert_eq!(note.whose, Whose::Own);
    assert!(matches!(&note.class, Class::Step { note: Note::Public { text, .. }, change: 0 } if text == "one"));
    assert_eq!((note.height, note.position), (Some(100), None));
    assert_eq!(note.raw, bitcoin::consensus::serialize(&txs[1]));
    assert_eq!(of(&found, &txs[0]).whose, Whose::Received);
    // The spends lead from the first note to the newest coin.
    let state = newest_coin(&note.tx, &|s| found.is_own(s), &|c| found.spends(c));
    assert_eq!(state, Ok(ChainState::Open(found.coins[0].coin.outpoint)));
}

#[test]
fn a_quiet_refresh_asks_only_the_numbers() {
    let txs = three_notes();
    let chain = confirmed(&txs);
    let (first, mut book) = scan(&chain);
    chain.requests();
    let saved = book.clone();
    let again = scan_notebook(&client(&chain), &notebook(), &mut book, Some(&first)).unwrap();
    let paths = chain.requests();
    assert_eq!(paths.len(), 290);
    assert!(paths.iter().all(|p| p.matches('/').count() == 2));
    assert_eq!(book, saved);
    assert_eq!(again.coins, first.coins);
    assert_eq!(of(&again, &txs[1]).height, Some(100));
    assert_eq!(of(&again, &txs[1]).whose, Whose::Own);
}

#[test]
fn a_received_note_and_a_payment_without_text() {
    let note = from_outside(0, vec![pay(mine(RECEIVE, 0), 600), pay(stranger(), 900), data(b"hello")]);
    let payment = from_outside(1, vec![pay(mine(RECEIVE, 1), 7_000), pay(stranger(), 100)]);
    // A stranger's change on the notebook's address is income, not a note to it.
    let change = from_outside(2, vec![pay(stranger(), 600), pay(mine(RECEIVE, 3), 800), data(b"not for you")]);
    let (found, _) = scan(&confirmed(&[note.clone(), payment.clone(), change.clone()]));
    assert_eq!(of(&found, &note).whose, Whose::Received);
    assert_eq!(of(&found, &payment).whose, Whose::Received);
    assert_eq!(of(&found, &payment).class, Class::Payment);
    assert_eq!(of(&found, &change).whose, Whose::Other);
    assert_eq!(coins(&found), [(0, 0, 600), (0, 1, 7_000), (0, 3, 800)]);
}

#[test]
fn an_own_payment_record_and_an_ended_chain() {
    let top_up = from_outside(0, vec![pay(mine(RECEIVE, 1), 50_000)]);
    let paid = spend(&top_up, 0, 0, 1, vec![pay(stranger(), 1_000), pay(mine(CHANGE, 0), 40_000), data(&PAYMENT_RECORD)]);
    let end = spend(&paid, 1, 1, 0, vec![pay(stranger(), 39_000), data(&END_RECORD)]);
    let (found, _) = scan(&confirmed(&[top_up, paid.clone(), end.clone()]));
    assert!(found.coins.is_empty());
    assert!(matches!(of(&found, &paid).class, Class::Step { note: Note::Payment, .. }));
    assert!(matches!(of(&found, &end).class, Class::End { .. }));
    assert_eq!(of(&found, &end).whose, Whose::Own);
    let state = newest_coin(&of(&found, &paid).tx, &|s| found.is_own(s), &|c| found.spends(c));
    assert_eq!(state, Ok(ChainState::Ended));
}

#[test]
fn a_coin_at_change_19_is_found_and_one_behind_the_gap_is_not() {
    let near = from_outside(0, vec![pay(mine(CHANGE, 19), 1_000)]);
    let far = from_outside(1, vec![pay(mine(CHANGE, 40), 2_000)]);
    let (found, _) = scan(&confirmed(&[near, far]));
    assert_eq!(coins(&found), [(1, 19, 1_000)]);
}

#[test]
fn a_far_mailbox_is_found_once_there_is_any_history() {
    let far = from_outside(0, vec![pay(mine(RECEIVE, mailbox_index(200)), 1_000)]);
    let (alone, _) = scan(&confirmed(std::slice::from_ref(&far)));
    assert!(!alone.has_history());
    let other = from_outside(1, vec![pay(mine(CHANGE, 0), 2_000)]);
    let (found, book) = scan(&confirmed(&[far, other]));
    assert_eq!(coins(&found), [(0, 400, 1_000), (1, 0, 2_000)]);
    assert!(book.is_used(RECEIVE, 400));
}

#[test]
fn a_waiting_spend_marks_the_coin_and_a_later_refresh_sees_the_block() {
    let top_up = from_outside(0, vec![pay(mine(RECEIVE, 1), 50_000)]);
    let out = spend(&top_up, 0, 0, 1, vec![pay(stranger(), 49_000)]);
    for blind_stats in [false, true] {
        let mut chain = Chain::of(&[(&top_up, Some(100)), (&out, None)]);
        chain.blind_stats = blind_stats;
        let (first, mut book) = scan(&chain);
        assert_eq!(first.coins.len(), 1);
        assert_eq!(first.coins[0].spent_by, Some(id_of(&out)));
        assert_eq!(of(&first, &out).height, None);

        chain.txs[1].1 = Some(101);
        let after = scan_notebook(&client(&chain), &notebook(), &mut book, Some(&first)).unwrap();
        assert!(after.coins.is_empty(), "blind: {blind_stats}");
        assert_eq!(of(&after, &out).height, Some(101));
    }
}

#[test]
fn one_transaction_on_two_addresses_is_fetched_once() {
    let both = from_outside(0, vec![pay(mine(RECEIVE, 1), 1_000), pay(mine(RECEIVE, 3), 2_000)]);
    let chain = confirmed(std::slice::from_ref(&both));
    let (found, _) = scan(&chain);
    let paths = chain.requests();
    assert_eq!(paths.iter().filter(|p| p.ends_with("/hex")).count(), 1);
    no_path_twice(&paths);
    assert_eq!(found.transactions.len(), 1);
    assert_eq!(found.coins.len(), 2);
}

#[test]
fn a_failing_server_ends_the_scan_and_leaves_the_book() {
    let txs = three_notes();
    let total = 290 + 8 + 4;
    // In the gap walk, at a history, among the mailboxes, at the last transaction.
    let (_, mut book) = scan(&confirmed(&txs[..2]));
    let saved = book.clone();
    for fail_at in [0, 3, 150, total - 1] {
        let mut chain = confirmed(&txs);
        chain.fail_at = Some(fail_at);
        let failed = scan_notebook(&client(&chain), &notebook(), &mut book, None);
        assert!(matches!(failed, Err(Error::Transport(_))), "request {fail_at}");
        assert_eq!(chain.requests().len(), fail_at + 1);
        assert_eq!(book, saved);
    }
}

#[test]
fn bytes_that_do_not_match_their_id_are_an_error() {
    let txs = three_notes();
    let mut chain = confirmed(&txs);
    chain.wrong.insert(shown(&txs[2]), txs[1].clone());
    let mut book = AddressBook::new(&notebook()).unwrap();
    let failed = scan_notebook(&client(&chain), &notebook(), &mut book, None);
    assert!(matches!(failed, Err(Error::Json(_))));
    assert_eq!(book, AddressBook::new(&notebook()).unwrap());
}

#[test]
fn a_history_that_is_missing_or_cut_is_an_error() {
    // Change address 0 has two transactions.
    for shows in [0, 1] {
        let mut chain = confirmed(&three_notes());
        chain.shows_only = Some(shows);
        let mut book = AddressBook::new(&notebook()).unwrap();
        let failed = scan_notebook(&client(&chain), &notebook(), &mut book, None);
        assert!(matches!(failed, Err(Error::Json(_))), "shows {shows}");
    }
}

#[test]
fn a_listed_transaction_that_the_server_lacks_is_its_answer_not_an_outage() {
    let txs = three_notes();
    let mut chain = confirmed(&txs);
    chain.lacks = Some(shown(&txs[2]));
    let mut book = AddressBook::new(&notebook()).unwrap();
    let failed = scan_notebook(&client(&chain), &notebook(), &mut book, None);
    assert!(matches!(failed, Err(Error::Http(_))));
}

#[test]
fn an_unsigned_transaction_on_an_own_coin_is_not_own() {
    let top_up = from_outside(0, vec![pay(mine(RECEIVE, 1), 50_000)]);
    let mut made_up = spend(&top_up, 0, 0, 1, vec![pay(mine(CHANGE, 0), 40_000), data(b"not mine")]);
    made_up.input[0].witness = Witness::new();
    let (found, _) = scan(&confirmed(&[top_up, made_up.clone()]));
    assert_eq!(of(&found, &made_up).whose, Whose::Other);
}

/// A source that also says where in its block a transaction stands.
struct Placed<'a> {
    client: ChainClient<&'a Chain>,
    asked: RefCell<Vec<String>>,
}

impl NotebookSource for Placed<'_> {
    fn stats(&self, address: &str) -> Result<AddrStats, Error> {
        self.client.stats(address)
    }
    fn history(&self, address: &str) -> Result<Vec<EsploraTx>, Error> {
        self.client.history(address)
    }
    fn raw_tx(&self, txid: &str) -> Result<String, Error> {
        self.client.raw_tx(txid)
    }
    fn position(&self, txid: &str) -> Result<Option<u32>, Error> {
        self.asked.borrow_mut().push(txid.to_string());
        Ok(Some(7))
    }
}

#[test]
fn a_position_is_asked_once_for_a_transaction_in_a_block() {
    let top_up = from_outside(0, vec![pay(mine(RECEIVE, 1), 50_000)]);
    let out = spend(&top_up, 0, 0, 1, vec![pay(stranger(), 49_000)]);
    let chain = Chain::of(&[(&top_up, Some(100)), (&out, None)]);
    let source = Placed { client: client(&chain), asked: RefCell::default() };
    let mut book = AddressBook::new(&notebook()).unwrap();
    let first = scan_notebook(&source, &notebook(), &mut book, None).unwrap();
    let again = scan_notebook(&source, &notebook(), &mut book, Some(&first)).unwrap();
    assert_eq!(source.asked.into_inner(), [shown(&top_up)]);
    assert_eq!(of(&again, &top_up).position, Some(7));
    assert_eq!(of(&again, &out).position, None);
}

/// A source on which every address has history.
struct AllUsed;

impl NotebookSource for AllUsed {
    fn stats(&self, _: &str) -> Result<AddrStats, Error> {
        let (chain_tx_count, chain_funded, chain_spent) = (1, 0, 0);
        let (mempool_tx_count, mempool_funded, mempool_spent) = (0, 0, 0);
        Ok(AddrStats { chain_tx_count, chain_funded, chain_spent, mempool_tx_count, mempool_funded, mempool_spent })
    }
    fn history(&self, _: &str) -> Result<Vec<EsploraTx>, Error> {
        let status = serde_json::json!({"confirmed": true, "block_height": 1});
        let tx = serde_json::json!({"txid": "11".repeat(32), "vin": [], "vout": [], "status": status});
        Ok(vec![serde_json::from_value(tx).unwrap()])
    }
    fn raw_tx(&self, _: &str) -> Result<String, Error> {
        panic!("the scan never gets to the transactions")
    }
}

#[test]
fn a_server_that_calls_every_address_used_does_not_scan_for_ever() {
    let mut book = AddressBook::new(&notebook()).unwrap();
    let failed = scan_notebook(&AllUsed, &notebook(), &mut book, None);
    assert!(matches!(failed, Err(Error::Json(m)) if m.contains("too many")));
}

#[test]
fn the_search_for_notebooks_ends_after_two_empty_ones() {
    let at = |number: u32, salt| {
        let script = notebook_at(number).unwrap().address(RECEIVE, 1).unwrap().spk;
        from_outside(salt, vec![pay(script.into(), 1_000)])
    };
    // 0 and 2 are used; 1, 3 and 4 are empty; 5 lies behind the two empty ones.
    let chain = confirmed(&[at(0, 0), at(2, 1), at(5, 2)]);
    let found = find_notebooks(&client(&chain), notebook_at).unwrap();
    let used: Vec<_> = found.iter().map(|(s, _)| (s.number, s.has_history())).collect();
    assert_eq!(used, [(0, true), (1, false), (2, true), (3, false), (4, false)]);
    assert!(found[2].1.is_used(RECEIVE, 1));
    no_path_twice(&chain.requests());
}

#[test]
fn a_failure_in_a_later_notebook_gives_no_shorter_list() {
    let both = from_outside(0, vec![pay(mine(RECEIVE, 1), 1_000)]);
    let mut chain = confirmed(std::slice::from_ref(&both));
    find_notebooks(&client(&chain), notebook_at).unwrap();
    let total = chain.requests().len();
    chain.fail_at = Some(total - 1);
    assert!(matches!(find_notebooks(&client(&chain), notebook_at), Err(Error::Transport(_))));
}

#[test]
fn a_transaction_between_two_notebooks_is_fetched_once() {
    let next = notebook_at(1).unwrap().address(RECEIVE, 1).unwrap().spk;
    let both = from_outside(0, vec![pay(mine(RECEIVE, 1), 1_000), pay(next.into(), 2_000)]);
    let chain = confirmed(std::slice::from_ref(&both));
    let found = find_notebooks(&client(&chain), notebook_at).unwrap();
    assert!(found[0].0.has_history() && found[1].0.has_history());
    no_path_twice(&chain.requests());
}
