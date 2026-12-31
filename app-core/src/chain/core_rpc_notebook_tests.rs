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
    /// By descriptor, for both of its chains: the end of the range, and the time.
    imported: BTreeMap<String, (u32, u64)>,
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

impl Wallet {
    /// As Core 31: the range grows to the keypool, and cannot shrink again. The
    /// descriptor stays when the search fails.
    fn import(&mut self, descriptor: &str, end: u32, timestamp: u64) -> bool {
        let old = self.imported.get(descriptor).map_or(0, |(end, _)| *end);
        if end >= old {
            self.imported.insert(descriptor.into(), (end.max(999), timestamp));
        }
        end >= old
    }

    fn has(&self, address: &str) -> bool {
        self.imported.iter().any(|(descriptor, (end, _))| {
            let source = FundingSource::parse(descriptor, Network::Regtest).unwrap();
            // The addresses that these tests ask about.
            let asked = [(0, 0), (1, 600), (1, 1_100)];
            asked.iter().any(|(chain, i)| i <= end && source.derive(*chain, *i).unwrap().address == address)
        })
    }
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
        mock.set("getnetworkinfo", MockResponse::Ok(json!({"version": 310_100})));
        mock.set("getmempoolinfo", MockResponse::Ok(json!({"loaded": true})));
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
            MockResponse::Ok(json!({"ismine": w.has(address), "labels": labels}))
        }));
        mock.script("listdescriptors", with(|w, _| {
            let chains = w.imported.iter().flat_map(|(descriptor, (end, timestamp))| {
                [0, 1].map(|chain| {
                    let desc = descriptor.replace('\'', "h").replace("<0;1>", &chain.to_string());
                    json!({"desc": desc + "#abc", "timestamp": timestamp, "range": [0, end]})
                })
            });
            MockResponse::Ok(json!({"descriptors": chains.collect::<Vec<_>>()}))
        }));
        mock.script("importdescriptors", with(|w, p| {
            let requests = p[0].as_array().unwrap();
            let mut results = vec![json!({"success": true}); requests.len()];
            if w.import == Import::NeverArrives {
                return MockResponse::Drop;
            }
            for (request, result) in requests.iter().zip(&mut results) {
                let descriptor = request["desc"].as_str().unwrap().split('#').next().unwrap();
                let end = request["range"][1].as_u64().unwrap() as u32;
                if !w.import(descriptor, end, request["timestamp"].as_u64().unwrap()) {
                    let message = "new range must include current range";
                    *result = json!({"success": false, "error": {"code": -4, "message": message}});
                }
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
    fn register(&self, numbers: &[u32], since: u64) -> Result<(), NotWatched> {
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
        assert!(request["timestamp"].as_u64().unwrap() < 1_231_006_505, "before the first block");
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

/// Core older than 24 says nothing of a move inside a notebook. Nothing is imported there, also
/// not if the notebook was searched for before.
#[test]
fn a_node_that_lists_no_moves_is_refused_and_says_why() {
    let node = Node::start();
    node.register(&[0], 0).unwrap();
    for version in [json!({"version": 239_900}), json!({"version": "31"}), json!({})] {
        node.0.set("getnetworkinfo", MockResponse::Ok(version.clone()));
        for number in [0, 1] {
            let why = node.register(&[number], 0).unwrap_err();
            if version["version"].is_u64() {
                assert!(matches!(why, NotWatched::NodeTooOld), "{why:?}");
            }
        }
        assert_eq!(node.imports().len(), 1);
    }
    node.0.set("getnetworkinfo", MockResponse::Ok(json!({"version": 240_000})));
    node.register(&[1], 0).unwrap();
}

/// What waits may have come while the wallet was not open: the wallet learns of it once the node
/// has read its mempool.
#[test]
fn a_node_that_still_reads_its_mempool_is_scanned_later() {
    let node = Node::start();
    for info in [json!({"loaded": false}), json!({})] {
        node.0.set("getmempoolinfo", MockResponse::Ok(info));
        assert!(matches!(node.register(&[0], 0), Err(NotWatched::StillLoading)));
    }
    node.0.set("getmempoolinfo", MockResponse::Ok(json!({"loaded": true})));
    node.register(&[0], 0).unwrap();
}

#[test]
fn only_a_search_that_the_node_said_went_well_is_a_whole_one() {
    let node = Node::start();
    let whole = |number| client(&node.0).searched_whole(&notebook(number)).unwrap();
    assert!(!whole(0), "never searched");
    node.register(&[0], 0).unwrap();
    assert!(whole(0) && !whole(1));
    // From a later time on: not of the whole chain.
    node.register(&[1], 1_700_000_000).unwrap();
    assert!(!whole(1));
    node.0.script("getaddressinfo", |_| code(-1));
    assert!(client(&node.0).searched_whole(&notebook(0)).is_err(), "no answer is not a no");
    // `abortrescan` while the answer is waited for.
    let node = Node::start();
    node.set(|w| w.import = Import::ErrorCode);
    assert!(node.register(&[0], 0).is_err());
    assert!(!client(&node.0).searched_whole(&notebook(0)).unwrap());
    let esplora = ChainClient::new(AnyTransport::new("http://127.0.0.1:1", None).unwrap(), Network::Regtest);
    assert!(esplora.searched_whole(&notebook(0)).unwrap() && esplora.transport.request_count() == 0);
}

/// While the index is built, Core answers for a transaction in a block with the same error as for one
/// that does not exist.
#[test]
fn only_a_finished_index_says_that_a_transaction_is_not_there() {
    use crate::chain::TxLookupStatus;
    let coins = strangers(1);
    let mock = node_with(&coins[0], &[]);
    mock.set("getblockcount", MockResponse::Ok(json!(9)));
    mock.set("getmempoolentry", code(-5));
    for (info, why) in [
        (json!({}), Some(NoIndex::Missing)),
        (json!({"txindex": {"synced": false, "best_block_height": 3}}), Some(NoIndex::Unfinished)),
        (json!({"txindex": {}}), Some(NoIndex::Unfinished)),
        (json!({"txindex": {"synced": true, "best_block_height": 9}}), None),
    ] {
        mock.set("getindexinfo", MockResponse::Ok(info.clone()));
        let net = client(&mock);
        let AnyTransport::Core(core) = &net.transport else { unreachable!() };
        assert_eq!(core.no_index().unwrap(), why, "{info}");
        let says = if why.is_none() { TxLookupStatus::NotFound } else { TxLookupStatus::Unknown };
        assert_eq!(net.tx_lookup_status(&"ab".repeat(32)), says, "{info}");
        let status = core.preflight().unwrap();
        let expected = (why != Some(NoIndex::Missing), why == Some(NoIndex::Unfinished));
        assert_eq!((status.txindex, status.txindex_unfinished), expected);
    }
}

/// The watch wallet knows the block, and with that the node finds it without its index. One that the
/// wallet has in no block stays not known.
#[test]
fn a_node_without_an_index_reads_a_watched_transaction_from_its_block() {
    use crate::chain::TxLookupStatus;
    let mock = node_with(&strangers(1)[0], &[]);
    let (id, block) = ("ab".repeat(32), "cd".repeat(32));
    mock.set("getindexinfo", MockResponse::Ok(json!({})));
    mock.set("getblockcount", MockResponse::Ok(json!(9)));
    mock.set("getmempoolentry", code(-5));
    let expected = block.clone();
    mock.script("getrawtransaction", move |params| match params.get(2) {
        Some(hash) if *hash == expected && params[1] == 0 => MockResponse::Ok(json!("00ff")),
        Some(hash) if *hash == expected => MockResponse::Ok(json!({"confirmations": 2, "vin": [], "vout": []})),
        _ => code(-5),
    });
    for confirmations in [2, 0, -1] {
        mock.set("gettransaction", MockResponse::Ok(json!({
            "txid": id, "confirmations": confirmations, "blockheight": 8, "blockhash": block, "blockindex": 1,
        })));
        let net = client(&mock);
        let places = net.tx_places(&[[0xab; 32]]).unwrap();
        assert_eq!(matches!(places[0], TxPlace::InBlock(_)), confirmations > 0);
        // Also after it was seen in a block.
        let found = matches!(net.tx_lookup_status(&id), TxLookupStatus::Found(_));
        assert_eq!((found, net.fetch_tx_hex(&id).ok().as_deref() == Some("00ff")), (confirmations > 0, confirmations > 0));
    }
}

/// What was kept as confirmed goes when the node says that it is in no block, and stays when the node
/// only cannot say where it is.
#[test]
fn a_transaction_that_was_kept_goes_only_if_the_node_says_otherwise() {
    use crate::chain::esplora_shape::{tx_json_cache_get, tx_json_cache_maybe_insert};
    let tx = strangers(1)[0].clone();
    let (hex, block) = (tx.hex.clone(), "cd".repeat(32));
    let in_block = MockResponse::Ok(json!({"hex": hex, "blockhash": block, "confirmations": 3}));
    let in_wallet = |confirmations: i64| MockResponse::Ok(json!({"txid": tx.id, "confirmations": confirmations}));
    let (none, synced) = (json!({}), json!({"txindex": {"synced": true}}));
    for (name, index, wallet, node, kept) in [
        ("no index, and not in the wallet", &none, code(-5), code(-5), true),
        ("its block was deleted", &none, code(-5), in_block, true),
        ("a finished index", &synced, code(-5), code(-5), false),
        ("the wallet has it in no block", &none, in_wallet(0), code(-5), false),
        ("the wallet has another one in its place", &none, in_wallet(-2), code(-5), false),
        ("it waits", &none, code(-5), MockResponse::Ok(json!({"hex": hex})), false),
    ] {
        let mock = node_with(&strangers(2)[1], &[]);
        mock.set("getblockcount", MockResponse::Ok(json!(9)));
        mock.set("getmempoolentry", code(-5));
        mock.set("getblock", code(-1));
        mock.set("getindexinfo", MockResponse::Ok(index.clone()));
        mock.set("gettransaction", wallet);
        mock.script("getrawtransaction", move |_| node.clone());
        let net = client(&mock);
        let AnyTransport::Core(core) = &net.transport else { unreachable!() };
        let key = (core.node_key(), tx.id.clone());
        tx_json_cache_maybe_insert(key.clone(), true, &json!({"txid": tx.id, "status": {"confirmed": true}, "vin": [], "vout": []}));
        assert!(!matches!(net.tx_places(&[tx.txid]).unwrap()[0], TxPlace::InBlock(_)), "{name}");
        assert_eq!(tx_json_cache_get(&key).is_some(), kept, "{name}");
    }
}

#[test]
fn a_failed_search_is_an_error_every_time_until_one_succeeds() {
    for fails in [Import::Fails, Import::ErrorCode, Import::OneShort] {
        let node = Node::start();
        node.set(|w| w.import = fails);
        for tries in 1..=3 {
            assert!(matches!(node.register(&[0, 1], 0), Err(NotWatched::SearchStopped(_))));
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
    node.set(|w| assert!(w.import(&notebook(0).descriptor().unwrap(), 1_200, 7)));
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports().len(), 1);
    assert_eq!(node.imports()[0][0]["range"], json!([0, 1_200]), "not narrower than the node has it");
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports().len(), 1);
}

#[test]
fn a_search_whose_answer_was_lost_is_waited_for() {
    let node = Node::start();
    node.set(|w| w.import = Import::AnswerLostWhileSearching);
    assert!(matches!(node.register(&[0], 0), Err(NotWatched::StillSearching)));
    // While it goes on nothing is imported, and no scan may start.
    assert!(matches!(node.register(&[0], 0), Err(NotWatched::StillSearching)));
    node.set(|w| {
        w.searching = false;
        w.import = Import::Works;
    });
    let whole = || client(&node.0).searched_whole(&notebook(0)).unwrap();
    for _ in 0..2 {
        node.register(&[0], 0).unwrap();
        assert_eq!(node.imports().len(), 1, "it is not made again");
        // Somebody can have stopped it, and the node does not say so.
        assert!(!whole());
    }
    // The next start of the node makes it again, and this time the answer comes.
    node.set(|w| w.started = 2_000);
    node.register(&[0], 0).unwrap();
    assert_eq!((node.imports().len(), whole()), (2, true));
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
                w.import(&notebook(0).descriptor().unwrap(), 530, 7);
            }
        });
        assert!(node.register(&[0], 0).is_err());
        assert!(node.register(&[0], 0).is_err());
        node.set(|w| w.import = Import::Works);
        node.register(&[0], 0).unwrap();
        assert_eq!(node.imports().len(), 3);
    }
}

/// The node is not asked, and searches for something else meanwhile.
#[test]
fn a_lost_import_during_another_search_does_not_count_as_that_search() {
    for since in [0, 1_700_000_000] {
        for watched_before in [false, true] {
            let node = Node::start();
            let old_wallet = |w: &mut Wallet, end| assert!(w.import(&notebook(0).descriptor().unwrap(), end, since));
            if watched_before {
                node.set(|w| old_wallet(w, 1_200));
            }
            node.set(|w| w.import = Import::NeverArrives);
            assert!(node.register(&[0], since).is_err());
            // The old wallet imports the same account, as far or further.
            node.set(|w| {
                old_wallet(w, 1_300);
                w.import = Import::Works;
            });
            node.register(&[0], since).unwrap();
            assert_eq!(node.imports().len(), 2);
        }
    }
}

#[test]
fn a_repeated_import_whose_answer_was_lost_counts_only_if_the_node_has_it() {
    let node = Node::start();
    node.set(|w| w.import = Import::Fails);
    assert!(node.register(&[0], 0).is_err());
    node.set(|w| w.import = Import::AnswerLostWhileSearching);
    assert!(node.register(&[0], 0).is_err());
    node.set(|w| w.searching = false);
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports().len(), 2);
}

#[test]
fn widening_waits_for_another_search_and_does_not_take_it_for_its_own() {
    let node = Node::start();
    let client = client(&node.0);
    let ours = notebook(0);
    client.register_notebooks(&[&ours], 0).unwrap();
    let AnyTransport::Core(core) = &client.transport else { unreachable!() };
    let far = ours.address(1, 1_100).unwrap().address;
    node.set(|w| w.searching = true);
    assert!(matches!(core.ensure_address_watched(&far), Err(Error::Transport(m)) if m.contains("searching")));
    assert_eq!(node.imports().len(), 1);
    // The search starts just after the question, and the import is lost.
    node.set(|w| {
        w.searching = false;
        w.import = Import::NeverArrives;
    });
    assert!(core.ensure_address_watched(&far).is_err());
    // The node widens by itself, past the end that was asked for.
    node.set(|w| {
        w.import = Import::Works;
        w.imported.values_mut().for_each(|(end, _)| *end = 1_600);
    });
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports().len(), 3);
    assert_eq!(node.imports()[2][0]["range"], json!([0, 1_600]));
}

#[test]
fn the_log_has_no_key_and_no_address() {
    let descriptor = notebook(0).descriptor().unwrap();
    let line = import_log_line(&json!({"desc": descriptor, "timestamp": 5, "range": [0, 530]}));
    assert_eq!(line, "cb: core importdescriptors wpkh range=[0,530]");
    let line = import_log_line(&json!({"desc": "addr(bcrt1qexample)#abc", "timestamp": 5}));
    assert_eq!(line, "cb: core importdescriptors addr range=-");
}

#[test]
fn the_time_of_an_import_is_a_new_one_and_never_later_than_asked() {
    let listed = |timestamp| ListedChain { chain: 0, start: 0, end: 1, timestamp };
    for since in [0, 1_231_006_504, 1_231_006_505, 1_700_000_000] {
        let latest = if since < 1_231_006_505 { 1_231_006_504 } else { since };
        // Every time that could be next is taken but for one.
        let first = new_stamp(since, &[]);
        assert!(first <= latest && first > 0);
        let taken: Vec<_> = (first.saturating_sub(100)..=latest.min(first + 5_000)).map(listed).collect();
        let next = new_stamp(since, &taken);
        assert!(next <= latest && taken.iter().all(|l| l.timestamp != next));
    }
}

#[test]
fn a_search_from_a_later_time_is_not_enough_for_an_earlier_one() {
    let node = Node::start();
    node.register(&[0], 1_700_000_000).unwrap();
    node.register(&[0], 1_800_000_000).unwrap();
    assert_eq!(node.imports().len(), 1);
    let time = |at: usize| node.imports()[at][0]["timestamp"].as_u64().unwrap();
    assert!((1_700_000_000 - 86_400..=1_700_000_000).contains(&time(0)));
    node.register(&[0], 0).unwrap();
    assert!(time(1) < 1_231_006_505);
    node.register(&[0], 1_700_000_000).unwrap();
    assert_eq!(node.imports().len(), 2);
}

#[test]
fn a_pruned_node_is_refused_unless_it_has_searched_before() {
    let node = Node::start();
    node.register(&[0], 0).unwrap();
    node.set(|w| w.pruned = true);
    node.register(&[0], 0).unwrap();
    assert!(matches!(node.register(&[1], 0), Err(NotWatched::OldBlocksDeleted)));
    assert_eq!(node.imports().len(), 1);
    node.register(&[1], 1_800_000_000).unwrap();
}

#[test]
fn no_answer_about_the_state_of_the_node_is_an_error() {
    for method in ["createwallet", "getaddressinfo", "getwalletinfo", "uptime", "getnettotals", "getblockchaininfo", "setlabel", "listdescriptors"] {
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
    let far = ours.address(1, 1_100).unwrap().address;
    client.register_notebooks(&[&ours], 0).unwrap();
    assert_eq!(core.ranged.lock().unwrap().len(), 1, "registered twice, watched once");
    assert!(core.ensure_address_watched(&far).is_err());
    assert_eq!(node.imports()[1][0]["range"], json!([0, 1_130]));
    // The next client does not take the account for searched, and searches as far.
    node.set(|w| w.import = Import::Works);
    node.register(&[0], 0).unwrap();
    assert_eq!(node.imports()[2][0]["range"], json!([0, 1_130]));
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
    mock.set("getmempoolinfo", MockResponse::Ok(json!({"loaded": true})));
    mock.set("getnettotals", MockResponse::Ok(json!({"timemillis": 5_000_000})));
    mock.set("uptime", MockResponse::Ok(json!(4_000)));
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

/// While the saved mempool is read, a coin that a waiting transaction spends looks unspent, and
/// the transaction itself unknown. Neither is said then.
#[test]
fn a_core_node_that_still_reads_its_mempool_says_neither_nobody_nor_not_known() {
    let coins = strangers(2);
    let mock = node_with(&coins[0], &[&coins[1]]);
    mock.set("gettransaction", code(-5));
    let nobody = || client(&mock).who_spent(&[coins[0].coin(0)]);
    let place = |of: &Made| client(&mock).tx_places(&[of.txid]);
    assert_eq!((nobody().unwrap(), place(&coins[0]).unwrap()), (vec![Spender::Nobody], vec![TxPlace::NotKnown]));
    for info in [json!({"loaded": false}), json!({})] {
        mock.set("getmempoolinfo", MockResponse::Ok(info));
        assert!(matches!(nobody(), Err(Error::Transport(_))));
        assert!(matches!(place(&coins[0]), Err(Error::Transport(_))));
        // What is there is there.
        assert_eq!(place(&coins[1]).unwrap(), [TxPlace::Waiting]);
    }
    // Started again after it said that it has read all.
    mock.set("getmempoolinfo", MockResponse::Ok(json!({"loaded": true})));
    let asked = AtomicU32::new(0);
    mock.script("uptime", move |_| {
        let again = asked.fetch_add(1, Ordering::Relaxed) % 2 == 1;
        MockResponse::Ok(json!(if again { 10 } else { 4_000 }))
    });
    assert!(matches!(nobody(), Err(Error::Transport(_))));
    assert!(matches!(place(&coins[0]), Err(Error::Transport(_))));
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
