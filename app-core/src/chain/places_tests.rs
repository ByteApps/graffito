//! Tests of `places` over a made-up Esplora server, and the made-up transactions and
//! blocks that the tests of the other backends use too.

use std::cell::RefCell;
use std::collections::HashMap;

use bitcoin::{absolute, transaction, Amount, OutPoint, Transaction, TxIn, TxOut};
use notes_core::note_format::parse::outpoint;
use notes_core::Network;

use super::super::{AnyTransport, ChainClient};
use super::*;

/// A made-up transaction.
#[derive(Clone)]
pub(in crate::chain) struct Made {
    pub txid: Txid,
    pub id: String,
    pub hex: String,
}

impl Made {
    pub(in crate::chain) fn raw(&self) -> Vec<u8> {
        hex::decode(&self.hex).unwrap()
    }
    pub(in crate::chain) fn coin(&self, vout: u32) -> Outpoint {
        outpoint(&self.txid, vout)
    }
}

/// Spends `coin`, and pays each of these scripts.
pub(in crate::chain) fn made(coin: &Outpoint, scripts: &[&[u8]]) -> Made {
    let (txid, vout) = split_outpoint(coin);
    let previous_output = OutPoint { txid: Hash::from_byte_array(txid), vout };
    let pay = |script: &&[u8]| TxOut { value: Amount::from_sat(1_000), script_pubkey: script.to_vec().into() };
    let tx = Transaction {
        version: transaction::Version::TWO,
        lock_time: absolute::LockTime::ZERO,
        input: vec![TxIn { previous_output, ..TxIn::default() }],
        output: scripts.iter().map(pay).collect(),
    };
    let txid = tx.compute_txid();
    let hex = bitcoin::consensus::encode::serialize_hex(&tx);
    Made { txid: txid.to_byte_array(), id: txid.to_string(), hex }
}

/// A P2WPKH script.
pub(in crate::chain) fn script(n: u8) -> Vec<u8> {
    [&[0, 20][..], &[n; 20]].concat()
}

/// `count` transactions that have nothing to do with each other.
pub(in crate::chain) fn strangers(count: u32) -> Vec<Made> {
    (0..count).map(|n| made(&outpoint(&[9; 32], n), &[&script(7)])).collect()
}

/// The header of a block with these transactions, and the merkle proof of each.
pub(in crate::chain) fn block_of(txs: &[Made], height: u32) -> (Vec<u8>, Vec<serde_json::Value>) {
    let mut row: Vec<[u8; 32]> = txs.iter().map(|t| t.txid).collect();
    let mut paths = vec![Vec::new(); txs.len()];
    let mut depth = 0;
    while row.len() > 1 {
        if row.len() % 2 == 1 {
            row.push(*row.last().unwrap());
        }
        for (at, path) in paths.iter_mut().enumerate() {
            path.push(txid_hex(&row[(at >> depth) ^ 1]));
        }
        row = row.chunks(2).map(|pair| header_hash(&pair.concat())).collect();
        depth += 1;
    }
    let mut header = vec![0; 80];
    header[36..68].copy_from_slice(&row[0]);
    let proof = |(pos, merkle)| serde_json::json!({"block_height": height, "merkle": merkle, "pos": pos});
    (header, paths.into_iter().enumerate().map(proof).collect())
}

/// Answers by path; a 404 for any other.
#[derive(Default)]
struct Server {
    answers: HashMap<String, Result<String, Error>>,
    asked: RefCell<Vec<String>>,
}

impl Server {
    fn says(&mut self, path: String, text: impl ToString) {
        self.answers.insert(path, Ok(text.to_string()));
    }
    fn has(&mut self, tx: &Made) {
        self.says(format!("/tx/{}/hex", tx.id), &tx.hex);
    }
    fn spent(&mut self, tx: &Made, outputs: serde_json::Value) {
        self.says(format!("/tx/{}/outspends", tx.id), outputs);
    }
    fn who(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        ChainClient::new(self, Network::Regtest).who_spent(coins)
    }
    fn places(&self, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        ChainClient::new(self, Network::Regtest).tx_places(txids)
    }
}

impl Transport for &Server {
    fn get_text(&self, path: &str) -> Result<String, Error> {
        self.asked.borrow_mut().push(path.into());
        let no = || Err(Error::Http("404: Transaction not found".into()));
        self.answers.get(path).cloned().unwrap_or_else(no)
    }
    fn post_text(&self, _: &str, _: String) -> Result<String, Error> {
        panic!("nothing is sent")
    }
}

fn coins_and_spender() -> (Made, Made) {
    let first = strangers(1).remove(0);
    let coins = made(&first.coin(0), &[&script(1), &script(2), &script(3)]);
    let spender = made(&coins.coin(1), &[&script(4)]);
    (coins, spender)
}

#[test]
fn esplora_says_who_spent_a_coin_that_nobody_did_or_that_it_does_not_know() {
    let (coins, spender) = coins_and_spender();
    let lacking = strangers(2).remove(1);
    let mut server = Server::default();
    server.has(&spender);
    let by = serde_json::json!({"spent": true, "txid": spender.id, "vin": 0, "status": {"confirmed": true}});
    server.spent(&coins, serde_json::json!([{"spent": false}, by, {"spent": true}]));
    let asked = [coins.coin(1), lacking.coin(0), coins.coin(0), coins.coin(2), coins.coin(3)];
    let found = server.who(&asked).unwrap();
    let named = Spender::Transaction { txid: spender.txid, raw: spender.raw() };
    // The spender is not named for the third output, and there is no fourth.
    assert_eq!(found, [named, Spender::NotKnown, Spender::Nobody, Spender::NotKnown, Spender::NotKnown]);
    // One question per transaction, not per coin.
    assert_eq!(server.asked.borrow().len(), 3);
    assert_eq!(server.who(&[]).unwrap(), []);
}

#[test]
fn an_esplora_answer_that_says_nothing_is_an_error_and_never_nobody() {
    let (coins, spender) = coins_and_spender();
    let mut server = Server::default();
    for odd in ["[{},{},{}]", "{}", "", "[{\"spent\":null}]", "[{\"spent\":true,\"txid\":\"00\"}]"] {
        server.spent(&coins, serde_json::json!(null));
        server.says(format!("/tx/{}/outspends", coins.id), odd);
        assert!(matches!(server.who(&[coins.coin(0)]), Err(Error::Json(_))), "{odd}");
    }
    for down in [Error::Transport("down".into()), Error::Http("500: oops".into())] {
        server.answers.insert(format!("/tx/{}/outspends", coins.id), Err(down.clone()));
        assert_eq!(server.who(&[coins.coin(0)]), Err(down));
    }
    // A spender that is named and not served.
    server.spent(&coins, serde_json::json!([{"spent": true, "txid": spender.id}]));
    assert!(server.who(&[coins.coin(0)]).is_err());
}

#[test]
fn a_named_spender_that_does_not_spend_the_coin_is_an_error() {
    let (coins, spender) = coins_and_spender();
    let by = serde_json::json!({"spent": true, "txid": spender.id});
    let mut server = Server::default();
    server.has(&spender);
    // It spends output 1.
    server.spent(&coins, serde_json::json!([by, by, by]));
    assert!(server.who(&[coins.coin(1)]).is_ok());
    let wrong = server.who(&[coins.coin(0)]);
    assert!(matches!(wrong, Err(Error::Json(m)) if m.contains("does not spend")));
    // Other bytes under its id.
    let other = made(&coins.coin(1), &[&script(5)]);
    server.says(format!("/tx/{}/hex", spender.id), &other.hex);
    let wrong = server.who(&[coins.coin(1)]);
    assert!(matches!(wrong, Err(Error::Json(m)) if m.contains("not the one")));
}

/// A backend with an answer that no check of its own has seen.
struct Claims(Vec<Spender>);

impl Transport for Claims {
    fn get_text(&self, _: &str) -> Result<String, Error> {
        panic!("not asked")
    }
    fn post_text(&self, _: &str, _: String) -> Result<String, Error> {
        panic!("not asked")
    }
    fn spenders(&self, _: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        Ok(self.0.clone())
    }
    fn tx_places(&self, _: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        Ok(vec![TxPlace::Waiting])
    }
}

#[test]
fn the_client_checks_what_any_backend_names() {
    let (coins, spender) = coins_and_spender();
    let ask = |claims: Vec<Spender>, asked: &[Outpoint]| ChainClient::new(Claims(claims), Network::Regtest).who_spent(asked);
    let named = Spender::Transaction { txid: spender.txid, raw: spender.raw() };
    assert_eq!(ask(vec![named.clone()], &[coins.coin(1)]).unwrap()[0], named);
    assert!(ask(vec![named.clone()], &[coins.coin(0)]).is_err());
    let other_id = Spender::Transaction { txid: coins.txid, raw: spender.raw() };
    assert!(ask(vec![other_id], &[coins.coin(1)]).is_err());
    assert!(ask(vec![Spender::Transaction { txid: spender.txid, raw: vec![] }], &[coins.coin(1)]).is_err());
    // One answer for two questions.
    assert!(ask(vec![named], &[coins.coin(1), coins.coin(1)]).is_err());
    assert!(ChainClient::new(Claims(vec![]), Network::Regtest).tx_places(&[[1; 32], [2; 32]]).is_err());
}

/// A server that has these transactions in one block.
fn with_block(txs: &[Made]) -> (Server, [u8; 32]) {
    let (header, proofs) = block_of(txs, 77);
    let hash = header_hash(&header);
    let block = txid_hex(&hash);
    let mut server = Server::default();
    server.says(format!("/block/{block}/header"), hex::encode(&header));
    for (tx, proof) in txs.iter().zip(proofs) {
        let status = serde_json::json!({"confirmed": true, "block_height": 77, "block_hash": block});
        server.says(format!("/tx/{}", tx.id), serde_json::json!({"txid": tx.id, "status": status}));
        server.says(format!("/tx/{}/merkle-proof", tx.id), proof);
    }
    (server, hash)
}

#[test]
fn esplora_gives_every_transaction_its_block_and_its_position() {
    for count in 1..=9 {
        let txs = strangers(count);
        let (server, hash) = with_block(&txs);
        let ids: Vec<Txid> = txs.iter().map(|t| t.txid).collect();
        let expected = (0..count).map(|n| TxPlace::InBlock(BlockPlace { height: 77, hash, position: Some(n) }));
        assert_eq!(server.places(&ids).unwrap(), expected.collect::<Vec<_>>());
        assert_eq!(server.asked.borrow().len(), 2 * count as usize + 1, "the header is asked once");
    }
}

#[test]
fn a_transaction_that_waits_or_is_not_there_or_has_no_known_position() {
    let txs = strangers(4);
    let (mut server, hash) = with_block(&txs);
    server.says(format!("/tx/{}", txs[0].id), serde_json::json!({"txid": txs[0].id, "status": {"confirmed": false}}));
    server.answers.remove(&format!("/tx/{}", txs[1].id));
    server.answers.remove(&format!("/tx/{}/merkle-proof", txs[2].id));
    // Some servers leave the block out.
    let status = serde_json::json!({"confirmed": true, "block_height": 77});
    server.says(format!("/tx/{}", txs[3].id), serde_json::json!({"txid": txs[3].id, "status": status}));
    let ids: Vec<Txid> = txs.iter().map(|t| t.txid).collect();
    let no_position = TxPlace::InBlock(BlockPlace { height: 77, hash, position: None });
    assert_eq!(server.places(&ids).unwrap(), [TxPlace::Waiting, TxPlace::NotKnown, no_position, TxPlace::NotKnown]);
}

#[test]
fn a_place_that_does_not_fit_its_proof_is_an_error() {
    let txs = strangers(3);
    let last = &txs[2];
    let path = format!("/tx/{}/merkle-proof", last.id);
    let (_, proofs) = block_of(&txs, 77);
    let refused = |change: &dyn Fn(&mut Server)| {
        let (mut server, _) = with_block(&txs);
        assert!(server.places(&[last.txid]).is_ok());
        change(&mut server);
        assert!(server.places(&[last.txid]).is_err());
    };
    for (name, value) in [("pos", 1), ("pos", 6), ("block_height", 78)] {
        let mut proof = proofs[2].clone();
        proof[name] = value.into();
        refused(&|server| server.says(path.clone(), &proof));
    }
    // The last one of an odd row is hashed with itself: also "position 3".
    let mut proof = proofs[2].clone();
    proof["pos"] = 3.into();
    refused(&|server| server.says(path.clone(), &proof));
    refused(&|server| server.says(path.clone(), &proofs[1]));
    refused(&|server| server.says(path.clone(), "{}"));
    // Another transaction, and the header of another block.
    let (server, hash) = with_block(&txs);
    let other = server.answers[&format!("/tx/{}", txs[0].id)].clone();
    refused(&|server| drop(server.answers.insert(format!("/tx/{}", last.id), other.clone())));
    let header = format!("/block/{}/header", txid_hex(&hash));
    refused(&|server| server.says(header.clone(), hex::encode(block_of(&txs[..2], 77).0)));
    refused(&|server| drop(server.answers.insert(header.clone(), Err(Error::Transport("down".into())))));
}

/// `server` over real HTTP, for as many requests as `count`.
fn over_http(server: Server, count: usize) -> ChainClient<AnyTransport> {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming().take(count) {
            let mut stream = stream.unwrap();
            let lines = BufReader::new(stream.try_clone().unwrap()).lines().map(Result::unwrap);
            let request: Vec<String> = lines.take_while(|line| !line.is_empty()).collect();
            let (status, body) = match (&server).get_text(request[0].split(' ').nth(1).unwrap()) {
                Ok(text) => ("200 OK", text),
                Err(_) => ("404 Not Found", "Transaction not found".into()),
            };
            let head = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all((head + &body).as_bytes()).unwrap();
        }
    });
    ChainClient::new(AnyTransport::new(&base, None).unwrap(), Network::Regtest)
}

#[test]
fn the_same_over_http() {
    let (coins, spender) = coins_and_spender();
    let mut server = Server::default();
    server.has(&spender);
    server.spent(&coins, serde_json::json!([{"spent": false}, {"spent": true, "txid": spender.id}, {"spent": false}]));
    let lacking = strangers(2).remove(1);
    let found = over_http(server, 3).who_spent(&[coins.coin(0), coins.coin(1), lacking.coin(0)]).unwrap();
    let named = Spender::Transaction { txid: spender.txid, raw: spender.raw() };
    assert_eq!(found, [Spender::Nobody, named, Spender::NotKnown]);

    let txs = strangers(2);
    let (mut server, hash) = with_block(&txs);
    server.answers.remove(&format!("/tx/{}/merkle-proof", txs[1].id));
    let at = |position| TxPlace::InBlock(BlockPlace { height: 77, hash, position });
    let found = over_http(server, 6).tx_places(&[txs[0].txid, txs[1].txid, coins.txid]).unwrap();
    assert_eq!(found, [at(Some(0)), at(None), TxPlace::NotKnown]);
}
