//! Tests of `notebook_scan`, over a made-up chain served through the real
//! `ChainClient`. The accounts come from made-up seeds.

use std::cell::{Cell, RefCell};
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

/// The time in the header of a made-up block.
fn time_of(height: u64) -> u64 {
    1_790_000_000 + height * 600
}

/// An Esplora server over a list of transactions.
#[derive(Default)]
struct Chain {
    txs: Vec<(Transaction, Option<u64>)>,
    paths: RefCell<Vec<String>>,
    /// How many paths each list had.
    lists: RefCell<Vec<usize>>,
    /// The answers to the list with this number come one short.
    short_list: Option<usize>,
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
    /// A list has at most this many waiting transactions.
    waiting_cap: Option<usize>,
    /// This many lists that have waiting transactions leave all of them out.
    hides_waiting: Cell<u32>,
    /// A transaction that appears once the numbers of this address were given.
    arrives: Option<(String, Transaction)>,
    /// A transaction that is gone once the numbers of this address were given.
    leaves: Option<(String, String)>,
}

impl Chain {
    fn of(txs: &[(&Transaction, Option<u64>)]) -> Self {
        Chain { txs: txs.iter().map(|(t, h)| ((*t).clone(), *h)).collect(), ..Chain::default() }
    }

    fn script_of(address: &str) -> ScriptBuf {
        address.parse::<bitcoin::Address<_>>().unwrap().assume_checked().script_pubkey()
    }

    fn known(&self) -> Vec<(&Transaction, Option<u64>)> {
        let mut known: Vec<_> = self.txs.iter().map(|(t, h)| (t, *h)).collect();
        let paths = self.paths.borrow();
        let before = &paths[..paths.len().saturating_sub(1)];
        let given = |address: &str| before.contains(&format!("/address/{address}"));
        if let Some((_, tx)) = self.arrives.as_ref().filter(|(address, _)| given(address)) {
            known.push((tx, None));
        }
        if let Some((_, gone)) = self.leaves.as_ref().filter(|(address, _)| given(address)) {
            known.retain(|(t, _)| shown(t) != *gone);
        }
        known
    }

    fn history(&self, address: &str) -> Vec<(&Transaction, Option<u64>)> {
        let script = Self::script_of(address);
        let spends = |input: &TxIn| {
            let from = input.previous_output;
            let known = self.known();
            let made = known.iter().find(|(t, _)| t.compute_txid() == from.txid);
            made.is_some_and(|(t, _)| t.output[from.vout as usize].script_pubkey == script)
        };
        let touches = |t: &Transaction| t.output.iter().any(|o| o.script_pubkey == script) || t.input.iter().any(spends);
        self.known().into_iter().filter(|(t, _)| touches(t)).collect()
    }

    /// What the waiting transactions spend of the address's outputs.
    fn waiting_spend(&self, address: &str) -> u64 {
        let script = Self::script_of(address);
        let known = self.known();
        let inputs = known.iter().filter(|(_, h)| h.is_none()).flat_map(|(t, _)| &t.input);
        let spent = inputs.filter_map(|i| {
            let (made, _) = known.iter().find(|(t, _)| t.compute_txid() == i.previous_output.txid)?;
            let output = &made.output[i.previous_output.vout as usize];
            (output.script_pubkey == script).then(|| output.value.to_sat())
        });
        spent.sum()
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
            let known = self.known();
            let held = self.wrong.get(id).or_else(|| known.iter().map(|(t, _)| *t).find(|t| shown(t) == id));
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
            // Only a list that has a waiting transaction uses one up.
            let hidden = self.hides_waiting.get();
            if history.iter().any(|(_, height)| height.is_none()) {
                self.hides_waiting.set(hidden.saturating_sub(1));
            }
            let cap = if hidden > 0 { 0 } else { self.waiting_cap.unwrap_or(usize::MAX) };
            let mut waiting = 0;
            let list: Vec<_> = history
                .iter()
                .filter(|(_, height)| {
                    waiting += usize::from(height.is_none());
                    height.is_some() || waiting <= cap
                })
                .take(self.shows_only.unwrap_or(usize::MAX))
                .map(|(t, height)| {
                    let time = height.map(time_of);
                    let status = serde_json::json!({"confirmed": height.is_some(), "block_height": height, "block_time": time});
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
            "mempool_stats": {"tx_count": count(false), "spent_txo_sum": self.waiting_spend(address)},
        })
        .to_string())
    }

    fn get_texts(&self, paths: &[String]) -> Result<Vec<String>, Error> {
        let number = self.lists.borrow().len();
        self.lists.borrow_mut().push(paths.len());
        let mut texts = paths.iter().map(|p| self.get_text(p)).collect::<Result<Vec<_>, _>>()?;
        if self.short_list == Some(number) {
            texts.pop();
        }
        Ok(texts)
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
    let found = scan_notebook(&client(chain), &notebook(), &mut book, None, Reach::Everything).unwrap();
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
    assert_eq!(*chain.lists.borrow(), [40]);
}

#[test]
fn addresses_and_transactions_are_asked_in_lists() {
    let mut chain = confirmed(&three_notes());
    let (first, mut book) = scan(&chain);
    // Both chains with the gap; what the answers add to it, with the mailboxes;
    // the 4 transactions.
    assert_eq!(chain.lists.take(), [40, 250, 4]);
    refresh(&chain, &mut book, &first, 0);
    assert_eq!(chain.lists.take(), [6]);
    // A list that comes back one short is an error, whichever it is.
    let saved = book.clone();
    for short in 0..3 {
        chain.short_list = Some(short);
        let failed = scan_notebook(&client(&chain), &notebook(), &mut book, None, Reach::Everything);
        assert!(matches!(failed, Err(Error::Json(m)) if m.contains("every question")), "list {short}");
        assert_eq!(chain.lists.take().len(), short + 1);
        assert_eq!(book, saved);
    }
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
    assert_eq!(note.height, Some(100));
    assert_eq!(note.raw, bitcoin::consensus::serialize(&txs[1]));
    assert_eq!(of(&found, &txs[0]).whose, Whose::Received);
    // The spends lead from the first note to the newest coin.
    let state = newest_coin(&note.tx, &|s| found.is_own(s), &|c| found.spends(c));
    assert_eq!(state, Ok(ChainState::Open(found.coins[0].coin.outpoint)));
}

#[test]
fn searching_again_asks_the_lists_and_no_transaction_again() {
    let txs = three_notes();
    let chain = confirmed(&txs);
    let (first, mut book) = scan(&chain);
    chain.requests();
    let saved = book.clone();
    let again = scan_notebook(&client(&chain), &notebook(), &mut book, Some(&first), Reach::Everything).unwrap();
    let paths = chain.requests();
    // The numbers, and the lists of the 4 addresses with history.
    assert_eq!(paths.len(), 290 + 8);
    assert!(paths.iter().all(|p| !p.ends_with("/hex")));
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
        let after = scan_notebook(&client(&chain), &notebook(), &mut book, Some(&first), Reach::Refresh { cards: 0 })
            .unwrap();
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
        let failed = scan_notebook(&client(&chain), &notebook(), &mut book, None, Reach::Everything);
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
    let failed = scan_notebook(&client(&chain), &notebook(), &mut book, None, Reach::Everything);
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
        let failed = scan_notebook(&client(&chain), &notebook(), &mut book, None, Reach::Everything);
        assert!(matches!(failed, Err(Error::Json(_))), "shows {shows}");
    }
}

#[test]
fn a_listed_transaction_that_the_server_lacks_is_its_answer_not_an_outage() {
    let txs = three_notes();
    let mut chain = confirmed(&txs);
    chain.lacks = Some(shown(&txs[2]));
    let mut book = AddressBook::new(&notebook()).unwrap();
    let failed = scan_notebook(&client(&chain), &notebook(), &mut book, None, Reach::Everything);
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

/// A source on which every address has history.
#[derive(Default)]
struct AllUsed(Cell<usize>);

impl NotebookSource for AllUsed {
    fn stats(&self, addresses: &[&str]) -> Result<Vec<AddrStats>, Error> {
        self.0.set(self.0.get() + addresses.len());
        let (chain_tx_count, chain_funded, chain_spent) = (1, 0, 0);
        let (mempool_tx_count, mempool_funded, mempool_spent) = (0, 0, 0);
        let one = AddrStats { chain_tx_count, chain_funded, chain_spent, mempool_tx_count, mempool_funded, mempool_spent };
        Ok(vec![one; addresses.len()])
    }
    fn history(&self, _: &str) -> Result<Vec<EsploraTx>, Error> {
        let status = serde_json::json!({"confirmed": true, "block_height": 1});
        let tx = serde_json::json!({"txid": "11".repeat(32), "vin": [], "vout": [], "status": status});
        Ok(vec![serde_json::from_value(tx).unwrap()])
    }
    fn raw_txs(&self, _: &[&str]) -> Result<Vec<String>, Error> {
        panic!("the scan never gets to the transactions")
    }
}

#[test]
fn a_server_that_calls_every_address_used_does_not_scan_for_ever() {
    let mut book = AddressBook::new(&notebook()).unwrap();
    let source = AllUsed::default();
    let failed = scan_notebook(&source, &notebook(), &mut book, None, Reach::Everything);
    assert!(matches!(failed, Err(Error::Json(m)) if m.contains("too many")));
    assert!((9_000..=MOST_ADDRESSES).contains(&source.0.get()), "{:?}", source.0);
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

// ----- refresh -----

fn refresh(chain: &Chain, book: &mut AddressBook, before: &NotebookScan, cards: u16) -> NotebookScan {
    chain.requests();
    scan_notebook(&client(chain), &notebook(), book, Some(before), Reach::Refresh { cards }).unwrap()
}

/// The places a scan asked the numbers of, from its requests.
fn asked(paths: &[String]) -> BTreeSet<(u32, u32)> {
    let mut places = HashMap::new();
    for chain in [RECEIVE, CHANGE] {
        for index in 0..700 {
            places.insert(notebook().address(chain, index).unwrap().address, (chain as u32, index));
        }
    }
    let numbers = paths.iter().filter_map(|p| p.strip_prefix("/address/")).filter(|p| !p.contains('/'));
    numbers.map(|address| places[address]).collect()
}

/// The coins no transaction spends, also no waiting one.
fn free(scan: &NotebookScan) -> Vec<(u32, u32, u64)> {
    let unspent = scan.coins.iter().filter(|c| c.spent_by.is_none());
    let mut list: Vec<_> = unspent.map(|c| (c.coin.place.chain, c.coin.place.index, c.coin.sats)).collect();
    list.sort();
    list
}

fn every_coin_was_asked(scan: &NotebookScan, asked: &BTreeSet<(u32, u32)>) {
    for c in &scan.coins {
        assert!(asked.contains(&(c.coin.place.chain, c.coin.place.index)), "{:?}", c.coin.place);
    }
}

/// A top-up and then `count` public notes, each spending the change before.
fn notes(count: u32) -> Vec<Transaction> {
    let mut txs = vec![from_outside(0, vec![pay(mine(RECEIVE, 1), 1_000_000)])];
    for n in 0..count {
        let (chain, index) = if n == 0 { (0, 1) } else { (1, n - 1) };
        let change = pay(mine(CHANGE, n), 900_000 - u64::from(n));
        txs.push(spend(&txs[n as usize], 0, chain, index, vec![change, data(b"note")]));
    }
    txs
}

/// What a refresh of a notebook with nothing new asks: one request each.
fn quiet(txs: &[Transaction], cards: u16) -> BTreeSet<(u32, u32)> {
    let chain = confirmed(txs);
    let (first, mut book) = scan(&chain);
    let saved = book.clone();
    let again = refresh(&chain, &mut book, &first, cards);
    let paths = chain.requests();
    no_path_twice(&paths);
    assert_eq!(asked(&paths).len(), paths.len(), "only numbers are asked");
    assert_eq!(book, saved);
    same(&again, &first);
    every_coin_was_asked(&again, &asked(&paths));
    asked(&paths)
}

fn same(a: &NotebookScan, b: &NotebookScan) {
    assert_eq!(a.coins, b.coins);
    let asked = |s: &NotebookScan| {
        s.addresses.iter().map(|(spk, a)| (spk.clone(), a.place, a.stats.clone(), a.txids.clone())).collect::<Vec<_>>()
    };
    assert_eq!(asked(a), asked(b));
    assert_eq!(a.spends, b.spends);
    let shown = |s: &NotebookScan| {
        let all = s.transactions.iter();
        all.map(|(id, t)| (*id, t.raw.clone(), t.height, t.whose, t.class.clone())).collect::<Vec<_>>()
    };
    assert_eq!(shown(a), shown(b));
}

#[test]
fn a_quiet_refresh_of_three_notes_asks_six_addresses() {
    let asked = quiet(&three_notes(), 0);
    assert_eq!(asked, BTreeSet::from([(0, 0), (0, 1), (0, 3), (0, 5), (1, 2), (1, 3)]));
}

#[test]
fn a_quiet_refresh_does_not_grow_with_the_number_of_notes() {
    for count in [10, 100] {
        let asked = quiet(&notes(count), 2);
        let expected = [(0, 0), (0, 1), (0, 2), (0, 3), (0, 4), (0, 5), (1, count - 1), (1, count)];
        assert_eq!(asked, BTreeSet::from(expected), "{count} notes");
    }
}

#[test]
fn a_refresh_without_a_last_result_looks_at_everything() {
    let chain = confirmed(&three_notes());
    let mut book = AddressBook::new(&notebook()).unwrap();
    let reach = Reach::Refresh { cards: 0 };
    scan_notebook(&client(&chain), &notebook(), &mut book, None, reach).unwrap();
    assert_eq!(chain.requests().len(), 290 + 8 + 4);
}

/// Scans `before`, then adds `new` (waiting) and refreshes.
fn after(
    before: &[Transaction],
    new: &[&Transaction],
    cards: u16,
) -> (NotebookScan, AddressBook, BTreeSet<(u32, u32)>) {
    let mut chain = confirmed(before);
    let (first, mut book) = scan(&chain);
    chain.txs.extend(new.iter().map(|t| ((*t).clone(), None)));
    let found = refresh(&chain, &mut book, &first, cards);
    let paths = chain.requests();
    no_path_twice(&paths);
    let asked = asked(&paths);
    every_coin_was_asked(&found, &asked);
    (found, book, asked)
}

#[test]
fn a_refresh_finds_a_payment_to_an_old_top_up_address_and_to_the_last_mailbox() {
    let top_up = from_outside(5, vec![pay(mine(RECEIVE, 1), 700)]);
    let mailbox = from_outside(6, vec![pay(mine(RECEIVE, mailbox_index(3)), 800)]);
    let (found, book, _) = after(&three_notes(), &[&top_up, &mailbox], 3);
    assert_eq!(coins(&found), [(0, 1, 700), (0, 6, 800), (1, 2, 20_000)]);
    assert!(book.is_used(RECEIVE, 6));
    assert_eq!(found.history_of(RECEIVE, 6), Some(History::Unconfirmed));
    assert_eq!(found.history_of(RECEIVE, 400), Some(History::None));
    assert_eq!(found.history_of(RECEIVE, 900), None);
}

#[test]
fn notes_of_another_device_are_found_through_the_coins_they_spent() {
    let txs = notes(3);
    let one = spend(&txs[3], 0, 1, 2, vec![pay(mine(CHANGE, 3), 800_000), data(b"elsewhere")]);
    let two = spend(&one, 0, 1, 3, vec![pay(mine(CHANGE, 4), 700_000), data(b"more")]);
    let three = spend(&two, 0, 1, 4, vec![pay(mine(CHANGE, 5), 600_000), data(b"and more")]);
    let (found, book, _) = after(&txs, &[&one], 0);
    assert_eq!(free(&found), [(1, 3, 800_000)]);
    assert_eq!(of(&found, &one).whose, Whose::Own);
    assert!(book.is_used(CHANGE, 3));
    let (found, book, asked) = after(&txs, &[&one, &two, &three], 0);
    assert_eq!(free(&found), [(1, 5, 600_000)]);
    assert_eq!(found.transactions.len(), 7);
    assert!(book.is_used(CHANGE, 5) && asked.contains(&(1, 4)));
}

#[test]
fn a_spend_by_another_device_that_is_confirmed_takes_the_coin() {
    let txs = three_notes();
    let gone = spend(&txs[3], 0, 1, 2, vec![pay(stranger(), 19_000)]);
    let mut chain = confirmed(&txs);
    let (first, mut book) = scan(&chain);
    chain.txs.push((gone.clone(), Some(102)));
    let found = refresh(&chain, &mut book, &first, 0);
    assert!(found.coins.is_empty());
    assert_eq!(of(&found, &gone).height, Some(102));
}

#[test]
fn a_new_payment_to_a_far_address_that_the_last_result_knows_asks_it() {
    // Card 200's mailbox was asked by the search for everything, and was empty.
    // A transaction that spends an own coin and pays it is found by the coin.
    let txs = three_notes();
    let far = mailbox_index(200);
    let to_card = spend(&txs[3], 0, 1, 2, vec![pay(mine(RECEIVE, far), 19_000)]);
    let (found, _, asked) = after(&txs, &[&to_card], 0);
    assert_eq!(free(&found), [(0, far, 19_000)]);
    assert!(asked.contains(&(0, far)));
}

#[test]
fn a_payment_from_outside_to_a_far_card_waits_for_a_search_for_everything() {
    let txs = three_notes();
    let far = from_outside(7, vec![pay(mine(RECEIVE, mailbox_index(200)), 900)]);
    let mut chain = confirmed(&txs);
    let (first, mut book) = scan(&chain);
    chain.txs.push((far, Some(101)));
    let quick = refresh(&chain, &mut book, &first, 2);
    assert_eq!(coins(&quick), [(1, 2, 20_000)]);
    let full = scan_notebook(&client(&chain), &notebook(), &mut book, Some(&quick), Reach::Everything).unwrap();
    assert_eq!(coins(&full), [(0, 400, 900), (1, 2, 20_000)]);
}

#[test]
fn a_refresh_asks_the_pending_change_indexes() {
    let txs = three_notes();
    let chain = confirmed(&txs);
    let (first, mut book) = scan(&chain);
    let one = book.reserve_change().unwrap();
    let two = book.reserve_change().unwrap();
    let saved = book.clone();
    refresh(&chain, &mut book, &first, 0);
    let asked = asked(&chain.requests());
    assert!([one.index, two.index, two.index + 1].iter().all(|i| asked.contains(&(1, *i))));
    assert_eq!(book, saved);
}

/// The book was saved and the result of the same scan was not. The next refresh starts from the
/// result before that one, and what the book has as used is not a next address any more.
#[test]
fn a_refresh_asks_what_only_the_book_has_as_used() {
    let mut chain = confirmed(&three_notes());
    let (old, mut book) = scan(&chain);
    chain.txs.push((from_outside(5, vec![pay(mine(RECEIVE, 3), 700)]), Some(101)));
    chain.txs.push((from_outside(6, vec![pay(mine(CHANGE, 3), 800)]), Some(101)));
    let lost = refresh(&chain, &mut book, &old, 0);
    assert_eq!(coins(&lost), [(0, 3, 700), (1, 2, 20_000), (1, 3, 800)]);
    let again = refresh(&chain, &mut book, &old, 0);
    assert_eq!(coins(&again), coins(&lost));
}

/// An own transaction that never reached the network leaves its change used for ever: one
/// question more each time, and no search of everything.
#[test]
fn a_change_that_was_never_paid_costs_one_question() {
    let chain = confirmed(&three_notes());
    let (mut last, mut book) = scan(&chain);
    book.mark_used(CHANGE, 3, false).unwrap();
    let saved = book.clone();
    for _ in 0..2 {
        last = refresh(&chain, &mut book, &last, 0);
        let places = [(0, 0), (0, 1), (0, 3), (0, 5), (1, 2), (1, 3), (1, 4)];
        assert_eq!(asked(&chain.requests()), BTreeSet::from(places));
        assert_eq!(book, saved);
    }
}

/// The other way round: the result was kept and the book was not. No address that the result
/// has as paid is given again, also not one whose coin is spent, which no refresh asks.
#[test]
fn a_refresh_with_an_older_book_gives_no_paid_address_again() {
    let txs = notes(6);
    let (_, mut old) = scan(&confirmed(&txs[..2]));
    let chain = confirmed(&txs);
    let (new, right) = scan(&chain);
    assert_eq!(old.next_change().unwrap(), 1);
    refresh(&chain, &mut old, &new, 0);
    assert_eq!(old.next_change().unwrap(), 6);
    assert_eq!(old, right);
}

#[test]
fn a_refresh_drops_a_waiting_payment_that_is_gone() {
    let txs = three_notes();
    let out = spend(&txs[3], 0, 1, 2, vec![pay(mine(CHANGE, 3), 19_000), data(b"never")]);
    let mut chain = confirmed(&txs);
    chain.txs.push((out.clone(), None));
    let (first, mut book) = scan(&chain);
    chain.txs.pop();
    let found = refresh(&chain, &mut book, &first, 0);
    assert!(!found.transactions.contains_key(&id_of(&out)));
    assert_eq!(coins(&found), [(1, 2, 20_000)]);
    assert_eq!(found.coins[0].spent_by, None);
    assert_eq!(found.history_of(CHANGE, 3), Some(History::None));
}

#[test]
fn a_refresh_that_fails_halfway_changes_nothing() {
    let txs = three_notes();
    let new = spend(&txs[3], 0, 1, 2, vec![pay(mine(CHANGE, 3), 19_000), data(b"new")]);
    let mut chain = confirmed(&txs);
    let (first, mut book) = scan(&chain);
    chain.txs.push((new, None));
    refresh(&chain, &mut book.clone(), &first, 0);
    let total = chain.requests().len();
    let saved = (book.clone(), first.to_json().unwrap());
    for fail_at in 0..total {
        chain.fail_at = Some(fail_at);
        let reach = Reach::Refresh { cards: 0 };
        let failed = scan_notebook(&client(&chain), &notebook(), &mut book, Some(&first), reach);
        assert!(matches!(failed, Err(Error::Transport(_))), "request {fail_at}");
        chain.requests();
        assert_eq!((book.clone(), first.to_json().unwrap()), saved);
    }
}

#[test]
fn another_notebooks_book_or_result_is_refused_before_any_request() {
    let chain = confirmed(&three_notes());
    let (first, mut book) = scan(&chain);
    chain.requests();
    let other = notebook_at(1).unwrap();
    let mut others = AddressBook::new(&other).unwrap();
    let reach = Reach::Refresh { cards: 0 };
    assert!(scan_notebook(&client(&chain), &notebook(), &mut others, Some(&first), reach).is_err());
    assert!(scan_notebook(&client(&chain), &other, &mut others, Some(&first), reach).is_err());
    assert!(scan_notebook(&client(&chain), &other, &mut book, None, reach).is_err());
    assert!(chain.requests().is_empty());
}

#[test]
fn a_refresh_asks_an_address_that_would_be_given_again() {
    // Every index within reach is used and one payment is gone: that address is
    // the next one shown, and a payment to it has to be seen.
    for (chain, indexes) in [(RECEIVE, (3..=21).step_by(2)), (CHANGE, (3..=22).step_by(1))] {
        let txs = three_notes();
        let mut server = confirmed(&txs);
        let (first, mut book) = scan(&server);
        indexes.for_each(|i| book.mark_used(chain, i, false).unwrap());
        let next = |book: &AddressBook| if chain == RECEIVE { book.next_top_up() } else { book.next_change() };
        assert!(next(&book).is_err());
        refresh(&server, &mut book, &first, 0);
        book.mark_gone(chain, 3).unwrap();
        assert_eq!(next(&book).unwrap(), 3);
        server.txs.push((from_outside(8, vec![pay(mine(chain, 3), 500)]), None));
        let found = refresh(&server, &mut book, &first, 0);
        assert!(coins(&found).contains(&(chain as u32, 3, 500)), "chain {chain}");
    }
}

#[test]
fn a_refresh_with_every_card_used_asks_every_mailbox() {
    let chain = confirmed(&three_notes());
    let (first, mut book) = scan(&chain);
    refresh(&chain, &mut book, &first, 256);
    let asked = asked(&chain.requests());
    assert!((0..=u8::MAX).all(|card| asked.contains(&(0, mailbox_index(card)))));
}

// ----- what a server leaves out or damages -----

#[test]
fn searching_again_sees_a_moved_block_with_equal_numbers() {
    let txs = three_notes();
    let mut chain = confirmed(&txs);
    let (first, mut book) = scan(&chain);
    chain.txs[1].1 = Some(105);
    let again = scan_notebook(&client(&chain), &notebook(), &mut book, Some(&first), Reach::Everything).unwrap();
    assert_eq!(of(&again, &txs[1]).height, Some(105));
}

#[test]
fn a_cut_list_of_waiting_payments_scans_and_is_asked_again() {
    let mailbox = mailbox_index(1);
    let pays = |salt| from_outside(salt, vec![pay(mine(RECEIVE, mailbox), 600)]);
    let list = format!("/address/{}/txs", notebook().address(RECEIVE, mailbox).unwrap().address);
    // With no waiting one listed, only the count shows that the list was cut.
    for cap in [50, 0] {
        let mut txs = vec![(from_outside(100, vec![pay(mine(RECEIVE, mailbox), 900)]), Some(100))];
        txs.extend((0..51).map(|salt| (pays(salt), None)));
        let chain = Chain { txs, waiting_cap: Some(cap), ..Chain::default() };
        let (first, mut book) = scan(&chain);
        assert_eq!(first.coins.len(), 1 + cap);
        refresh(&chain, &mut book, &first, 1);
        assert!(chain.requests().contains(&list), "cap {cap}");
    }
}

#[test]
fn a_list_that_leaves_out_a_waiting_spend_of_ours_is_asked_twice_then_refused() {
    let txs = three_notes();
    let spent = spend(&txs[3], 0, 1, 2, vec![pay(stranger(), 19_000)]);
    let mut chain = confirmed(&txs);
    chain.txs.push((spent, None));
    let (_, book) = scan(&chain);
    // Once: it moved between the two answers.
    chain.hides_waiting.set(1);
    let mut copy = book.clone();
    let found = scan_notebook(&client(&chain), &notebook(), &mut copy, None, Reach::Everything).unwrap();
    assert!(found.coins[0].spent_by.is_some());
    chain.hides_waiting.set(100);
    let failed = scan_notebook(&client(&chain), &notebook(), &mut copy, None, Reach::Everything);
    assert!(matches!(failed, Err(Error::Json(m)) if m.contains("leaves out a spend")));
    assert_eq!(copy, book);
}

#[test]
fn a_waiting_spend_that_is_dropped_between_the_two_answers_is_no_error() {
    let txs = three_notes();
    let spent = spend(&txs[3], 0, 1, 2, vec![pay(stranger(), 19_000)]);
    let mut chain = confirmed(&txs);
    chain.leaves = Some((notebook().address(CHANGE, 2).unwrap().address, shown(&spent)));
    chain.txs.push((spent, None));
    let (found, _) = scan(&chain);
    assert_eq!(found.transactions.len(), 4);
    assert_eq!(free(&found), [(1, 2, 20_000)]);
}

#[test]
fn a_spend_is_counted_when_the_list_cut_the_payment_that_made_the_coin() {
    let made = from_outside(0, vec![pay(mine(RECEIVE, 1), 50_000)]);
    let spent = spend(&made, 0, 0, 1, vec![pay(stranger(), 49_000)]);
    // The spend is listed first and the cap leaves the payment out.
    let older = from_outside(1, vec![pay(mine(RECEIVE, 1), 700)]);
    let txs = vec![(older, Some(100)), (spent, None), (made, None)];
    let chain = Chain { txs, waiting_cap: Some(1), ..Chain::default() };
    let (found, _) = scan(&chain);
    // Scanned at all: the spend was counted against the payment fetched for it.
    assert_eq!(found.transactions.len(), 2);
}

#[test]
fn a_transaction_served_without_its_signature_is_fetched_again() {
    let txs = three_notes();
    let mut stripped = txs[3].clone();
    stripped.input[0].witness = Witness::new();
    let mut chain = confirmed(&txs);
    chain.wrong.insert(shown(&txs[3]), stripped);
    let (first, mut book) = scan(&chain);
    let coin = of(&first, &txs[2]).tx.outpoint(0).unwrap();
    assert!(first.spends(&coin).is_none());
    chain.wrong.clear();
    let again = refresh(&chain, &mut book, &first, 0);
    assert_eq!(again.spends(&coin).map(|s| s.len()), Some(1));
    assert_eq!(of(&again, &txs[3]).whose, Whose::Own);
}

#[test]
fn a_spend_that_never_passes_leaves_its_coin_unknown_and_not_offered() {
    let top_up = from_outside(0, vec![pay(mine(RECEIVE, 1), 50_000)]);
    let mut odd = spend(&top_up, 0, 0, 1, vec![pay(stranger(), 49_000)]);
    odd.input[0].witness = Witness::new();
    let (found, _) = scan(&confirmed(&[top_up.clone(), odd]));
    let coin = of(&found, &top_up).tx.outpoint(0).unwrap();
    assert!(found.spends(&coin).is_none());
    assert!(found.coins.is_empty());
}

#[test]
fn a_note_that_appears_during_a_scan_keeps_its_change_from_being_given_again() {
    let mailbox = mailbox_index(50);
    let mut txs = three_notes().to_vec();
    let funds = from_outside(9, vec![pay(mine(RECEIVE, mailbox), 5_000)]);
    txs.push(funds.clone());
    let note = spend(&funds, 0, 0, mailbox, vec![pay(mine(CHANGE, 3), 4_000), data(b"late")]);
    let mut chain = confirmed(&txs);
    // Change address 3 is asked first, the mailbox that lists the note later.
    chain.arrives = Some((notebook().address(CHANGE, 3).unwrap().address, note));
    let (found, book) = scan(&chain);
    assert!(coins(&found).contains(&(1, 3, 4_000)));
    assert!(book.is_used(CHANGE, 3));
    assert_eq!(book.next_change().unwrap(), 4);
    assert_eq!(found.history_of(CHANGE, 3), Some(History::Unconfirmed));
}

// ----- save and load -----

#[test]
fn a_saved_result_loads_equal_and_refreshes_as_cheaply() {
    let txs = three_notes();
    let out = spend(&txs[3], 0, 1, 2, vec![pay(stranger(), 19_000)]);
    let mut chain = confirmed(&txs);
    chain.txs.push((out, None));
    let (first, mut book) = scan(&chain);
    let text = first.to_json().unwrap();
    let loaded = NotebookScan::from_json(&text, &notebook()).unwrap();
    same(&loaded, &first);
    assert_eq!((loaded.number, loaded.to_json().unwrap()), (0, text));
    assert_eq!(loaded.history_of(CHANGE, 3), Some(History::None));
    refresh(&chain, &mut book, &first, 0);
    let unsaved = chain.requests();
    refresh(&chain, &mut book, &loaded, 0);
    assert_eq!(chain.requests(), unsaved);
    // Six numbers, and the history (two requests) of the address that a payment
    // waits on.
    assert_eq!(unsaved.len(), 8);
}

#[test]
fn a_mailbox_that_was_never_used_is_not_in_the_file_and_is_there_again_after_loading() {
    let mut chain = confirmed(&three_notes());
    let paid = notebook().mailbox(3).unwrap();
    chain.txs.push((from_outside(5, vec![pay(paid.spk.clone().into(), 5_000)]), Some(101)));
    let (first, mut book) = scan(&chain);
    let text = first.to_json().unwrap();
    for card in (0..=u8::MAX).filter(|card| *card != 3) {
        let mailbox = notebook().mailbox(card).unwrap();
        assert!(!text.contains(&hex::encode(&mailbox.spk)) && !text.contains(&mailbox.address), "card {card}");
    }
    assert!(text.contains(&hex::encode(&paid.spk)));
    // 255 left out, at about 100 bytes and more for each.
    assert!(text.len() < 15_000, "{}", text.len());

    let loaded = NotebookScan::from_json(&text, &notebook()).unwrap();
    same(&loaded, &first);
    let far = notebook().mailbox(200).unwrap();
    assert_eq!(loaded.place_of(&far.spk), Some(Place { chain: 0, index: 400 }));
    assert_eq!(loaded.history_of(RECEIVE, 400), Some(History::None));

    // A payment to a far mailbox by a note of ours: both lead to it, with the same
    // questions.
    let txs = three_notes();
    let note = spend(&txs[3], 0, 1, 2, vec![pay(mine(CHANGE, 3), 10_000), pay(far.spk.clone().into(), 9_000)]);
    chain.txs.push((note, None));
    chain.requests();
    let mut other_book = book.clone();
    let unsaved = refresh(&chain, &mut book, &first, 0);
    let asked = chain.requests();
    let saved = refresh(&chain, &mut other_book, &loaded, 0);
    assert_eq!(chain.requests(), asked);
    same(&saved, &unsaved);
    assert_eq!(book, other_book);
    assert!(coins(&saved).contains(&(0, 400, 9_000)));
}

#[test]
fn only_the_mailboxes_that_were_asked_come_back() {
    // Without any history the scan ends after the gap.
    let chain = Chain::default();
    let (empty, mut book) = scan(&chain);
    let load = |scan: &NotebookScan| NotebookScan::from_json(&scan.to_json().unwrap(), &notebook()).unwrap();
    same(&load(&empty), &empty);
    assert_eq!(load(&empty).place_of(&notebook().mailbox(9).unwrap().spk), Some(Place { chain: 0, index: 18 }));
    assert_eq!(load(&empty).place_of(&notebook().mailbox(10).unwrap().spk), None);
    let refreshed = refresh(&chain, &mut book, &empty, 12);
    same(&load(&refreshed), &refreshed);
    assert!(load(&refreshed).place_of(&notebook().mailbox(12).unwrap().spk).is_some());
}

#[test]
fn a_script_leads_to_its_place_and_to_its_notebook() {
    let (found, _) = scan(&confirmed(&three_notes()));
    for (chain, index) in [(RECEIVE, 1), (CHANGE, 2), (CHANGE, 22), (RECEIVE, 510)] {
        let place = Place { chain: chain as u32, index };
        assert_eq!(found.place_of(mine(chain, index).as_bytes()), Some(place));
    }
    let other = notebook_at(1).unwrap().address(RECEIVE, 1).unwrap();
    for script in [stranger().as_bytes(), &other.spk[..], &[]] {
        assert_eq!(found.place_of(script), None);
    }
    // The form that the check before sending takes.
    let notebook = notebook();
    type FindOwn<'a> = dyn Fn(&[u8]) -> Option<(&'a Notebook, Place)> + 'a;
    fn ask(own: &FindOwn, script: &[u8]) -> Option<Place> {
        own(script).map(|(_, place)| place)
    }
    let own = |script: &[u8]| found.place_of(script).map(|place| (&notebook, place));
    assert_eq!(ask(&own, mine(CHANGE, 2).as_bytes()), Some(Place { chain: 1, index: 2 }));
}

/// What the last result had and the server does not is not in it, and it is as good as a search from
/// nothing for all that takes a [`FullScan`].
#[test]
fn a_search_again_has_nothing_of_the_last_result() {
    let chain = confirmed(&three_notes());
    let (last, mut book) = scan(&chain);
    let mut now = confirmed(&three_notes());
    now.txs.pop().unwrap();
    let again = search_again(&client(&now), &notebook(), &mut book, Some(&last)).unwrap();
    let (new, _) = search_notebook(&client(&now), &notebook()).unwrap();
    assert!(again.is_whole() && again.transactions.len() < last.transactions.len());
    assert_eq!(again.to_json().unwrap(), new.to_json().unwrap());
    assert!(again.never_used().is_none());
    let empty = search_again(&client(&Chain::default()), &notebook(), &mut book, Some(&last)).unwrap();
    assert!(!empty.has_history() && empty.is_whole());
}

/// The time is that of the block, and a transaction that waits has none.
#[test]
fn the_time_of_a_block_comes_with_the_history_and_is_saved() {
    let mut chain = confirmed(&three_notes());
    let (first, _) = scan(&chain);
    let times = |scan: &NotebookScan| scan.transactions.values().map(|t| (t.height, t.time)).collect::<Vec<_>>();
    assert!(!times(&first).is_empty());
    assert!(times(&first).iter().all(|(height, time)| *time == height.map(time_of) && time.is_some()));
    let again = NotebookScan::from_json(&first.to_json().unwrap(), &notebook()).unwrap();
    assert_eq!(times(&again), times(&first));
    chain.txs.iter_mut().for_each(|(_, height)| *height = None);
    assert!(times(&scan(&chain).0).iter().all(|both| *both == (None, None)));
}

#[test]
fn a_saved_result_that_is_not_as_written_is_refused() {
    let (first, _) = scan(&confirmed(&three_notes()));
    let good: serde_json::Value = serde_json::from_str(&first.to_json().unwrap()).unwrap();
    let load = |v: &serde_json::Value| NotebookScan::from_json(&v.to_string(), &notebook());
    assert!(load(&good).is_ok());
    let used = good["addresses"].as_array().unwrap().iter().position(|a| a["txids"][0].is_string()).unwrap();
    let damaged = |change: &dyn Fn(&mut serde_json::Value)| {
        let mut v = good.clone();
        change(&mut v);
        assert!(load(&v).is_err(), "{v}");
    };
    damaged(&|v| v["version"] = 3.into());
    damaged(&|v| drop(v.as_object_mut().unwrap().remove("unused_mailboxes")));
    damaged(&|v| v["unused_mailboxes"][0] = 256.into());
    damaged(&|v| v["unused_mailboxes"][1] = v["unused_mailboxes"][0].clone());
    damaged(&|v| v["network"] = "signet".into());
    damaged(&|v| v["notebook"] = 1.into());
    damaged(&|v| v["account"] = "another".into());
    damaged(&|v| v["transactions"][0]["raw"] = "00".into());
    damaged(&|v| v["transactions"][0]["raw"] = "no hex".into());
    damaged(&|v| drop(v["transactions"][0].as_object_mut().unwrap().remove("height")));
    damaged(&|v| drop(v["transactions"][0].as_object_mut().unwrap().remove("time")));
    damaged(&|v| drop(v["transactions"].as_array_mut().unwrap().remove(0)));
    damaged(&|v| {
        let again = v["transactions"][0].clone();
        v["transactions"].as_array_mut().unwrap().push(again);
    });
    damaged(&|v| v["addresses"][used]["txids"] = serde_json::json!(["11".repeat(32)]));
    damaged(&|v| v["addresses"][used]["index"] = 300.into());
    damaged(&|v| v["addresses"][used]["chain"] = 2.into());
    damaged(&|v| {
        let again = v["addresses"][0].clone();
        v["addresses"].as_array_mut().unwrap().push(again);
    });
    // Every transaction loses the addresses that list it.
    damaged(&|v| {
        for a in v["addresses"].as_array_mut().unwrap() {
            a["txids"] = serde_json::json!([]);
        }
    });
    assert!(NotebookScan::from_json("{", &notebook()).is_err());
    let text = good.to_string();
    assert!(NotebookScan::from_json(&text, &notebook_at(1).unwrap()).is_err());
    let versioned = |v: u32| text.replace("\"version\":2", &format!("\"version\":{v}"));
    // The version before had the address of every mailbox.
    assert!(NotebookScan::from_json(&versioned(1), &notebook()).unwrap_err().to_string().contains("cannot be read"));
    let newer = versioned(3);
    let message = NotebookScan::from_json(&newer, &notebook()).unwrap_err().to_string();
    assert!(message.contains("newer version"), "{message}");
}
