//! Tests of what notebooks need from a Core node: accounts registered and searched, who
//! spent a coin, and the place of a transaction. The node is a made-up one.

use std::collections::BTreeMap;
use std::sync::Arc;

use bitcoin::bip32::{ChildNumber, Xpriv, Xpub};
use bitcoin::secp256k1::Secp256k1;
use serde_json::json;

use super::super::places::tests::{made, script, strangers, Made};
use super::super::{AnyTransport, ChainClient};
use super::mock_rpc_shared::{MockResponse, MockRpcServer};
use super::*;
use crate::notebook_account::Notebook;

fn notebook(number: u32) -> Notebook {
    let path = [84, 1, number].map(|i| ChildNumber::from_hardened_idx(i).unwrap());
    let secp = Secp256k1::new();
    let master = Xpriv::new_master(bitcoin::Network::Regtest, &[5; 32]).unwrap();
    let account = Xpub::from_priv(&secp, &master.derive_priv(&secp, &path).unwrap());
    Notebook::from_account_xpub(&account, Some(master.fingerprint(&secp)), Network::Regtest).unwrap()
}

fn client(mock: &MockRpcServer) -> ChainClient<AnyTransport> {
    ChainClient::new(AnyTransport::new(&mock.base_url(), None).unwrap(), Network::Regtest)
}

fn code(code: i64) -> MockResponse {
    MockResponse::Err { code, message: "no".into() }
}

/// What the made-up node keeps.
#[derive(Default)]
struct Wallet {
    labels: BTreeMap<String, String>,
    /// The first addresses of what was imported.
    watched: HashSet<String>,
    searching: bool,
    started: u64,
    pruned: bool,
    import: Import,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Import {
    #[default]
    Works,
    /// The entry of the last request says that its search failed.
    Fails,
    ErrorCode,
    /// The node takes it, and the answer does not arrive.
    AnswerLost,
    /// The same, and the node still searches.
    AnswerLostWhileSearching,
    /// It does not reach the node.
    NeverArrives,
    OneShort,
}

struct Node(MockRpcServer, Arc<Mutex<Wallet>>);

impl Node {
    fn start() -> Self {
        let mock = MockRpcServer::start();
        let wallet = Arc::new(Mutex::new(Wallet { started: 1_000, ..Wallet::default() }));
        let with = |f: fn(&mut Wallet, &serde_json::Value) -> MockResponse| {
            let wallet = wallet.clone();
            move |params: &serde_json::Value| f(&mut wallet.lock().unwrap(), params)
        };
        mock.set("createwallet", MockResponse::Ok(json!("w")));
        mock.set("getindexinfo", MockResponse::Ok(json!({"txindex": {}})));
        mock.set("getdescriptorinfo", MockResponse::Ok(json!({"checksum": "abc"})));
        mock.script("getblockchaininfo", with(|w, _| {
            MockResponse::Ok(json!({"pruned": w.pruned, "pruneheight": 500, "blocks": 900, "initialblockdownload": false}))
        }));
        mock.script("getwalletinfo", with(|w, _| {
            let scanning = if w.searching { json!({"duration": 1, "progress": 0.5}) } else { json!(false) };
            MockResponse::Ok(json!({"scanning": scanning}))
        }));
        // The clock says 5000 000 ms.
        mock.set("getnettotals", MockResponse::Ok(json!({"timemillis": 5_000_000})));
        mock.script("uptime", with(|w, _| MockResponse::Ok(json!(5_000 - w.started))));
        mock.script("setlabel", with(|w, p| {
            w.labels.insert(p[0].as_str().unwrap().into(), p[1].as_str().unwrap().into());
            MockResponse::Ok(json!(null))
        }));
        mock.script("getaddressinfo", with(|w, p| {
            let address = p[0].as_str().unwrap();
            let labels: Vec<&String> = w.labels.get(address).into_iter().collect();
            MockResponse::Ok(json!({"ismine": w.watched.contains(address), "labels": labels}))
        }));
        mock.script("importdescriptors", with(|w, p| {
            let requests = p[0].as_array().unwrap();
            let mut results = vec![json!({"success": true}); requests.len()];
            if w.import == Import::NeverArrives {
                return MockResponse::Drop;
            }
            for request in requests {
                let descriptor = request["desc"].as_str().unwrap().split('#').next().unwrap();
                let source = FundingSource::parse(descriptor, Network::Regtest).unwrap();
                // A real node keeps it also when the search fails.
                w.watched.insert(source.derive(0, 0).unwrap().address);
            }
            match w.import {
                Import::Fails => *results.last_mut().unwrap() = json!({"success": false, "error": {"code": -1, "message": "Rescan failed"}}),
                Import::ErrorCode => return code(-4),
                Import::AnswerLostWhileSearching => {
                    w.searching = true;
                    return MockResponse::Drop;
                }
                Import::AnswerLost => return MockResponse::Drop,
                Import::OneShort => drop(results.pop()),
                Import::Works | Import::NeverArrives => {}
            }
            MockResponse::Ok(json!(results))
        }));
        Node(mock, wallet)
    }

    fn set(&self, change: impl FnOnce(&mut Wallet)) {
        change(&mut self.1.lock().unwrap());
    }

    /// Through a new client each time, as the app does it.
    fn register(&self, numbers: &[u32], since: u64) -> Result<(), Error> {
        let notebooks: Vec<Notebook> = numbers.iter().map(|n| notebook(*n)).collect();
        client(&self.0).register_notebooks(&notebooks.iter().collect::<Vec<_>>(), since)
    }

    fn imports(&self) -> Vec<serde_json::Value> {
        self.0.calls_for("importdescriptors").into_iter().map(|mut p| p[0].take()).collect()
    }
}

#[test]
fn notebooks_are_registered_in_one_import_and_only_once() {
    let node = Node::start();
    node.register(&[0, 1, 2], 0).unwrap();
    let imports = node.imports();
    assert_eq!(imports.len(), 1, "one search of the chain for all of them");
    assert_eq!(imports[0].as_array().unwrap().len(), 3);
    for (number, request) in imports[0].as_array().unwrap().iter().enumerate() {
        let descriptor = request["desc"].as_str().unwrap().split('#').next().unwrap();
        assert!(descriptor.starts_with("wpkh([") && descriptor.ends_with("/<0;1>/*)"), "{descriptor}");
        assert!(descriptor.contains(&format!("/84'/1'/{number}']")), "{descriptor}");
        let source = FundingSource::parse(descriptor, Network::Regtest).unwrap();
        for (chain, index) in [(0, 0), (0, 510), (1, 7)] {
            let ours = notebook(number as u32).address(chain, index).unwrap();
            assert_eq!(source.derive(chain, index).unwrap().address, ours.address);
        }
        assert_eq!(request["timestamp"], 0);
        // Every mailbox, and the gap behind the last one.
        assert_eq!(request["range"], json!([0, 530]));
    }
    // One question each is enough from now on.
    let asked = node.0.call_count("getaddressinfo");
    node.register(&[2, 0, 1], 0).unwrap();
    assert_eq!(node.0.call_count("getaddressinfo"), asked + 3);
    assert_eq!((node.imports().len(), node.0.call_count("uptime")), (1, 1));
    // Only what is new is imported.
    node.register(&[0, 3], 0).unwrap();
    assert_eq!(node.imports()[1].as_array().unwrap().len(), 1);
    node.register(&[], 0).unwrap();
}

#[test]
fn a_failed_search_is_an_error_every_time_until_one_succeeds() {
    for fails in [Import::Fails, Import::ErrorCode, Import::OneShort] {
        let node = Node::start();
        node.set(|w| w.import = fails);
        for tries in 1..=3 {
            assert!(node.register(&[0, 1], 0).is_err());
            assert_eq!(node.imports().len(), tries);
        }
        node.set(|w| w.import = Import::Works);
        node.register(&[0, 1], 0).unwrap();
        node.register(&[0, 1], 0).unwrap();
        assert_eq!(node.imports().len(), 4);
    }
}

#[test]
fn a_descriptor_that_the_node_has_without_a_finished_search_is_imported_again() {
    // As the old wallet of the same account leaves it.
    let node = Node::start();
    node.set(|w| w.watched.extend([notebook(0).address(0, 0).unwrap().address]));
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports().len(), 1);
}

#[test]
fn a_search_whose_answer_was_lost_is_waited_for() {
    let node = Node::start();
    node.set(|w| w.import = Import::AnswerLostWhileSearching);
    assert!(matches!(node.register(&[0], 0), Err(Error::Transport(_))));
    // While it goes on nothing is imported, and no scan may start.
    assert!(matches!(node.register(&[0], 0), Err(Error::Transport(m)) if m.contains("searching")));
    node.set(|w| w.searching = false);
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports().len(), 1);
    // Started again in the middle of the search: it did not finish.
    let node = Node::start();
    node.set(|w| w.import = Import::AnswerLost);
    assert!(node.register(&[0], 0).is_err());
    node.set(|w| {
        w.import = Import::Works;
        w.started = 2_000;
    });
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports().len(), 2);
}

#[test]
fn an_import_that_never_arrived_does_not_count() {
    for watched_before in [false, true] {
        let node = Node::start();
        node.set(|w| {
            w.import = Import::NeverArrives;
            if watched_before {
                w.watched.insert(notebook(0).address(0, 0).unwrap().address);
            }
        });
        assert!(node.register(&[0], 0).is_err());
        assert!(node.register(&[0], 0).is_err());
        node.set(|w| w.import = Import::Works);
        node.register(&[0], 0).unwrap();
        assert_eq!(node.imports().len(), 3);
    }
}

#[test]
fn a_search_from_a_later_time_is_not_enough_for_an_earlier_one() {
    let node = Node::start();
    node.register(&[0], 1_700_000_000).unwrap();
    node.register(&[0], 1_800_000_000).unwrap();
    assert_eq!(node.imports().len(), 1);
    assert_eq!(node.imports()[0][0]["timestamp"], 1_700_000_000);
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports()[1][0]["timestamp"], 0);
    node.register(&[0], 1_700_000_000).unwrap();
    assert_eq!(node.imports().len(), 2);
}

#[test]
fn a_pruned_node_is_refused_unless_it_has_searched_before() {
    let node = Node::start();
    node.register(&[0], 0).unwrap();
    node.set(|w| w.pruned = true);
    node.register(&[0], 0).unwrap();
    assert!(matches!(node.register(&[1], 0), Err(Error::Http(m)) if m.contains("deleted old blocks")));
    assert_eq!(node.imports().len(), 1);
    node.register(&[1], 1_800_000_000).unwrap();
}

#[test]
fn no_answer_about_the_state_of_the_node_is_an_error() {
    for method in ["createwallet", "getaddressinfo", "getwalletinfo", "uptime", "getnettotals", "getblockchaininfo", "setlabel"] {
        let node = Node::start();
        node.0.script(method, |_| code(-1));
        assert!(node.register(&[0], 0).is_err(), "{method}");
        assert_eq!(node.imports().len(), 0, "{method}");
    }
}

#[test]
fn an_address_past_the_range_widens_it_and_a_failure_is_seen() {
    let node = Node::start();
    let client = client(&node.0);
    let ours = notebook(0);
    client.register_notebooks(&[&ours], 0).unwrap();
    let AnyTransport::Core(core) = &client.transport else { unreachable!() };
    node.set(|w| w.import = Import::Fails);
    let far = ours.address(1, 600).unwrap().address;
    client.register_notebooks(&[&ours], 0).unwrap();
    assert_eq!(core.ranged.lock().unwrap().len(), 1, "registered twice, watched once");
    assert!(core.ensure_address_watched(&far).is_err());
    assert_eq!(node.imports()[1][0]["range"], json!([0, 630]));
    // The next client does not take the account for searched, and searches as far.
    node.set(|w| w.import = Import::Works);
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports()[2][0]["range"], json!([0, 630]));
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports().len(), 3);
}

#[test]
fn other_backends_need_no_registration() {
    let esplora = ChainClient::new(AnyTransport::new("http://127.0.0.1:1", None).unwrap(), Network::Regtest);
    esplora.register_notebooks(&[&notebook(0)], 0).unwrap();
    assert_eq!(esplora.transport.request_count(), 0);
}

// ----- who spent a coin -----

/// A node that has the first coin unspent, and these transactions waiting.
fn node_with(unspent: &Made, waiting: &[&Made]) -> MockRpcServer {
    let mock = MockRpcServer::start();
    mock.set("getblockchaininfo", MockResponse::Ok(json!({"initialblockdownload": false, "blocks": 9})));
    mock.set("getindexinfo", MockResponse::Ok(json!({})));
    mock.set("getwalletinfo", code(-18));
    let unspent = unspent.id.clone();
    mock.script("gettxout", move |p| {
        assert_eq!(p[2], true, "waiting spends count");
        MockResponse::Ok(if p[0] == unspent.as_str() { json!({"value": 1.0}) } else { json!(null) })
    });
    let known: HashMap<String, String> = waiting.iter().map(|t| (t.id.clone(), t.hex.clone())).collect();
    mock.script("getrawtransaction", move |p| match known.get(p[0].as_str().unwrap()) {
        Some(hex) if p[1] == 0 => MockResponse::Ok(json!(hex)),
        Some(hex) => MockResponse::Ok(json!({"hex": hex})),
        None => code(-5),
    });
    mock
}

fn entry(coin: &Made, by: Option<&str>) -> serde_json::Value {
    match by {
        Some(by) => json!({"txid": coin.id, "vout": 0, "spendingtxid": by}),
        None => json!({"txid": coin.id, "vout": 0}),
    }
}

#[test]
fn core_knows_unspent_coins_and_waiting_spends_and_says_so_of_the_rest() {
    let coins = strangers(3);
    let spender = made(&coins[1].coin(0), &[&script(4)]);
    let mock = node_with(&coins[0], &[&spender]);
    let entries = json!([entry(&coins[1], Some(&spender.id)), entry(&coins[2], None)]);
    mock.set("gettxspendingprevout", MockResponse::Ok(entries));
    let asked = [coins[1].coin(0), coins[0].coin(0), coins[2].coin(0)];
    let found = client(&mock).who_spent(&asked).unwrap();
    let named = Spender::Transaction { txid: spender.txid, raw: spender.raw() };
    assert_eq!(found, [named, Spender::Nobody, Spender::NotKnown]);
    assert_eq!(mock.call_count("gettxspendingprevout"), 1);
    // A node older than Core 24 has no such question.
    mock.set("gettxspendingprevout", code(-32601));
    assert_eq!(client(&mock).who_spent(&asked).unwrap(), [Spender::NotKnown, Spender::Nobody, Spender::NotKnown]);
}

#[test]
fn a_core_node_that_still_loads_the_chain_says_nothing() {
    let coins = strangers(1);
    let mock = node_with(&coins[0], &[]);
    mock.set("getblockchaininfo", MockResponse::Ok(json!({"initialblockdownload": true, "blocks": 9})));
    assert_eq!(client(&mock).who_spent(&[coins[0].coin(0)]).unwrap(), [Spender::NotKnown]);
}

#[test]
fn a_wrong_or_missing_core_answer_is_an_error() {
    let coins = strangers(3);
    let other = made(&coins[2].coin(0), &[&script(4)]);
    let mock = node_with(&coins[0], &[&other]);
    let ask = || client(&mock).who_spent(&[coins[1].coin(0)]);
    for entries in [
        json!([]),
        json!(null),
        json!([entry(&coins[2], None)]),
        // Has the coin of another as its input.
        json!([entry(&coins[1], Some(&other.id))]),
        json!([entry(&coins[1], Some("00"))]),
    ] {
        mock.set("gettxspendingprevout", MockResponse::Ok(entries.clone()));
        assert!(ask().is_err(), "{entries}");
    }
    mock.set("gettxspendingprevout", code(-1));
    assert!(ask().is_err());
    // Named, and gone when it is asked for.
    mock.set("gettxspendingprevout", MockResponse::Ok(json!([entry(&coins[1], Some(&coins[2].id))])));
    assert_eq!(ask().unwrap(), [Spender::NotKnown]);
    mock.script("gettxout", |_| code(-28));
    assert!(ask().is_err());
}

// ----- the place of a transaction -----

#[test]
fn core_gives_the_place_from_the_wallet_or_from_the_block() {
    let txs = strangers(4);
    let mock = node_with(&txs[0], &[]);
    let block = "ab".repeat(32);
    let (own, in_block, waiting) = (txs[0].id.clone(), txs[1].clone(), txs[2].clone());
    let in_wallet = json!({"txid": own, "confirmations": 3, "blockhash": block, "blockheight": 7, "blockindex": 2});
    mock.script("gettransaction", move |p| if p[0] == own.as_str() { MockResponse::Ok(in_wallet.clone()) } else { code(-5) });
    let (b, i, w) = (block.clone(), in_block.clone(), waiting.clone());
    mock.script("getrawtransaction", move |p| match p[0].as_str().unwrap() {
        id if id == i.id => MockResponse::Ok(json!({"hex": i.hex, "blockhash": b, "confirmations": 3})),
        id if id == w.id => MockResponse::Ok(json!({"hex": w.hex})),
        _ => code(-5),
    });
    let listed = |confirmations: i64, ids: &[&str]| MockResponse::Ok(json!({"height": 7, "confirmations": confirmations, "tx": ids}));
    mock.set("getblock", listed(3, &[&txs[3].id, &in_block.id]));
    let ask = |ids: &[Txid]| client(&mock).tx_places(ids);
    let at = |position| TxPlace::InBlock(BlockPlace { height: 7, hash: [0xab; 32], position: Some(position) });
    let ids = [in_block.txid, txs[0].txid, waiting.txid, txs[3].txid, in_block.txid];
    assert_eq!(ask(&ids).unwrap(), [at(1), at(2), TxPlace::Waiting, TxPlace::NotKnown, at(1)]);
    assert_eq!(mock.call_count("getblock"), 1, "a block is asked once");

    // In a block that the best chain does not have, in one that is deleted, and in one
    // that does not list it.
    mock.set("getblock", listed(-1, &[&in_block.id]));
    assert_eq!(ask(&[in_block.txid]).unwrap(), [TxPlace::Waiting]);
    mock.set("getblock", code(-1));
    assert_eq!(ask(&[in_block.txid]).unwrap(), [TxPlace::NotKnown]);
    mock.set("getblock", listed(3, &[&txs[3].id]));
    assert!(ask(&[in_block.txid]).is_err());
    // Another transaction under its id.
    let other = MockResponse::Ok(json!({"hex": waiting.hex, "blockhash": block}));
    mock.script("getrawtransaction", move |_| other.clone());
    assert!(ask(&[in_block.txid]).is_err());
}
