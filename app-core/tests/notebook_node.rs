//! One notebook of the new note format against a real Bitcoin Core node: every transaction goes
//! through the node's own rules (signatures, sizes, what it relays, which replacement it takes),
//! and after each one the notebook is scanned and refreshed again.
//!
//! It is `#[ignore]`d, so a run without a node says so by name. Started with `--ignored` and
//! without a node it FAILS. It takes the variables of `core_rpc_conformance.rs`, all required:
//! `CN_NETWORK=regtest`, `CN_NODE_HOST`, `CN_NODE_PORT`, `CORE_RPC_USER`, `CORE_RPC_PASS`,
//! `CN_WATCH_WALLET` (a new name for each run). The node is a THROWAWAY one with a wallet
//! `testwallet` that has coins, as `scripts/regtest-node.sh start` makes it: after a failure the
//! coins of the notebook are not given back. Core 30 or newer, since a private note has more than
//! one data output.
//!
//! The phrases are made here for each run and are nowhere else.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use app_core::chain::{http_client, node_cannot_say, AnyTransport, ChainClient, NoIndex, Spender, TxLookupStatus, TxPlace, Transport};
use app_core::identity::{generate_mnemonic, index_fp8, KeyMaterial};
use app_core::notebook_account::Notebook;
use app_core::notebook_cards::{look_at_card, CardWalks, For, Given, NotAccepted, Reader, Unfinished};
use app_core::notebook_confirm::{Paid, Role, What};
use app_core::notebook_keys::{CardsToMake, NotebookKeys};
use app_core::notebook_pay::{empty_mailboxes, end, estimate_end, join_before_end, pay, After, Moving, WhyStays};
use app_core::notebook_scan::{scan_notebook, search_notebook, NeverUsed, NotebookScan, Reach};
use app_core::notebook_send::{speed_up, what_is_missing, write, NewNote, Prepared, Refusal, To, Writer};
use app_core::notebook_state::{CardList, CardsNotKnown, GoesOn, NotebookState, Session, Unlocked, WhyNew};
use app_core::notebook_store::{Answer, Book, Files, Index, Read};
use app_core::notes_core::note_format::build::FeeRate;
use app_core::notes_core::note_format::coins::Place;
use app_core::notes_core::note_format::hand_over::{CardPointer, HandOverError};
use app_core::notes_core::note_format::own_cards::OwnCards;
use app_core::notes_core::note_format::parse::{split_outpoint, Txid};
use app_core::notes_core::Network;
use serde_json::{json, Value};

const NET: Network = Network::Regtest;

// --- the node ---

struct Node {
    http: reqwest::blocking::Client,
    url: String,
    user: String,
    pass: String,
}

/// The id as nodes write it.
fn txid_hex(id: &Txid) -> String {
    hex::encode(id.iter().rev().copied().collect::<Vec<_>>())
}

fn needed(name: &str) -> String {
    let value = std::env::var(name).ok().filter(|value| !value.trim().is_empty());
    value.unwrap_or_else(|| panic!("{name} is not set: this test needs a throwaway regtest node (docs/TESTING.md)"))
}

impl Node {
    fn of_env() -> Self {
        assert_eq!(needed("CN_NETWORK"), "regtest", "it mines blocks");
        needed("CN_WATCH_WALLET");
        let url = format!("http://{}:{}", needed("CN_NODE_HOST"), needed("CN_NODE_PORT"));
        let http = http_client(&url, Duration::from_secs(60)).unwrap();
        let node = Node { http, url, user: needed("CORE_RPC_USER"), pass: needed("CORE_RPC_PASS") };
        let chain = node.rpc("getblockchaininfo", json!([]));
        assert_eq!(chain["chain"], "regtest");
        assert!(chain["blocks"].as_u64().unwrap() < 1_000, "not a throwaway node: its chain is long");
        node
    }

    /// The error has the text of the node, never the login.
    fn ask(&self, wallet: &str, method: &str, params: Value) -> Result<Value, String> {
        let body = json!({"jsonrpc": "1.0", "id": "test", "method": method, "params": params});
        let sent = self.http.post(format!("{}{wallet}", self.url)).basic_auth(&self.user, Some(&self.pass));
        let answer = sent.json(&body).send().map_err(|_| "the node does not answer")?;
        let answer: Value = answer.json().map_err(|_| "the node does not take the login")?;
        if answer["error"].is_null() { Ok(answer["result"].clone()) } else { Err(answer["error"].to_string()) }
    }

    fn rpc(&self, method: &str, params: Value) -> Value {
        self.ask("", method, params).unwrap_or_else(|why| panic!("{method}: {why}"))
    }

    fn wallet(&self, method: &str, params: Value) -> Value {
        self.ask("/wallet/testwallet", method, params).unwrap_or_else(|why| panic!("{method}: {why}"))
    }

    fn net(&self) -> ChainClient<AnyTransport> {
        let login = Some((self.user.clone(), self.pass.clone().into()));
        ChainClient::new(AnyTransport::new(&format!("bitcoind+{}", self.url), login).unwrap(), NET)
    }

    fn mine(&self, blocks: u32) {
        let to = self.wallet("getnewaddress", json!([]));
        self.rpc("generatetoaddress", json!([blocks, to]));
        self.rpc("syncwithvalidationinterfacequeue", json!([]));
        // The places in blocks come from the index of transactions, if the node has one.
        if !self.has_index() {
            return;
        }
        let until = Instant::now() + Duration::from_secs(60);
        while self.rpc("getindexinfo", json!(["txindex"]))["txindex"]["synced"] != true {
            assert!(Instant::now() < until, "the node's txindex is not ready");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn has_index(&self) -> bool {
        self.rpc("getindexinfo", json!(["txindex"]))["txindex"].is_object()
    }

    /// From the test wallet, each address once.
    fn funds(&self, to: &[(String, u64)]) {
        let amounts: serde_json::Map<_, _> =
            to.iter().map(|(address, sats)| (address.clone(), json!(format!("0.{sats:08}")))).collect();
        self.wallet("sendmany", json!(["", amounts]));
    }

    /// An address of the test wallet, where the money goes back to.
    fn back(&self, sats: u64) -> Paid {
        let address = self.wallet("getnewaddress", json!(["", "bech32"]));
        let script = self.wallet("getaddressinfo", json!([address]))["scriptPubKey"].as_str().unwrap().to_owned();
        Paid { script: hex::decode(script).unwrap(), sats }
    }

    fn waits(&self, id: &Txid) -> bool {
        self.ask("", "getmempoolentry", json!([txid_hex(id)])).is_ok()
    }
}

// --- one of the people ---

struct Person {
    material: KeyMaterial,
    keys: NotebookKeys,
    own: OwnCards,
    book: Book,
    session: Session,
    _dir: Dir,
}

struct Dir(std::path::PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// One look at the chain, and what is asked with it.
struct Now {
    scan: NotebookScan,
    state: NotebookState,
}

impl Person {
    /// A device with this phrase. Before the first payment every one of them is new.
    fn new(phrase: &bip39::Mnemonic, device: &str) -> Self {
        Self::of(phrase, 0, device, |notebook| NeverUsed::phrase_just_made(notebook).unwrap())
    }

    fn of(phrase: &bip39::Mnemonic, number: u32, device: &str, unused: impl FnOnce(&Notebook) -> NeverUsed) -> Self {
        let material = KeyMaterial::Mnemonic(phrase.clone());
        let keys = NotebookKeys::from_key(&material, NET, number).unwrap();
        let own = CardsToMake::of(&material, keys.notebook()).unwrap().make().unwrap();
        let tag = index_fp8(&material, NET).unwrap();
        let dir = std::env::temp_dir().join(format!("graffito-node-{}-{tag}-{device}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files = Files::new(&dir, NET, &tag, |_| Ok(())).unwrap();
        let Read::NoneYet(mut slot) = files.read_index().unwrap() else { panic!() };
        let unused = unused(keys.notebook());
        let book = files.new_notebook(&keys, &mut slot, &mut Index::default(), unused, "Diary").unwrap();
        Person { session: Session::new(&keys), material, keys, own, book, _dir: Dir(dir) }
    }

    /// Notebook `number` of a phrase that has another one: it is new because the node finds nothing of it.
    fn further(node: &Node, phrase: &bip39::Mnemonic, number: u32, device: &str) -> Self {
        Self::of(phrase, number, device, |notebook| {
            let net = node.net();
            net.register_notebooks(&[notebook], 0).unwrap();
            search_notebook(&net, notebook).unwrap().0.never_used().unwrap()
        })
    }

    fn notebook(&self) -> &Notebook {
        self.keys.notebook()
    }

    fn address(&self, chain: usize, index: u32) -> String {
        self.notebook().address(chain, index).unwrap().address
    }

    /// Registers, searches the whole notebook, tells the book what the node has, and refreshes.
    fn looks(&mut self, node: &Node) -> Now {
        let net = node.net();
        net.register_notebooks(&[self.notebook()], 0).unwrap();
        let before = self.book.addresses().clone();
        let mut after = before.clone();
        let scan = scan_notebook(&net, self.notebook(), &mut after, None, Reach::Everything).unwrap();
        self.book.scanned(&self.keys, &before, after).unwrap();
        let answers = answers(&net, &self.book);
        self.book.answer(&self.keys, &answers).unwrap();
        let unlocked = Unlocked { keys: &self.keys, own: &self.own, book: &mut self.book, others: &|_| false };
        let state = self.session.refresh(&net, &scan, unlocked, &[], None).unwrap();
        Now { scan, state }
    }

    fn asks<R>(&mut self, node: &Node, now: &Now, ask: impl FnOnce(&Writer<'_, AnyTransport>, &mut Book) -> R) -> R {
        self.asks_beside(node, now, None, ask)
    }

    /// `other`: an address of another notebook of this person.
    fn asks_beside<R>(
        &mut self,
        node: &Node,
        now: &Now,
        other: Option<(&[u8], &Notebook, Place)>,
        ask: impl FnOnce(&Writer<'_, AnyTransport>, &mut Book) -> R,
    ) -> R {
        let net = node.net();
        let writer = Writer {
            net: &net,
            material: &self.material,
            keys: &self.keys,
            session: &self.session,
            state: &now.state,
            scan: &now.scan,
            own: &|script| {
                let here = now.scan.place_of(script).map(|place| (self.keys.notebook(), place));
                here.or_else(|| other.filter(|(of, ..)| *of == script).map(|(_, notebook, place)| (notebook, place)))
            },
            contact: &|_| None,
        };
        ask(&writer, &mut self.book)
    }

    /// What the person confirms: the bytes, and what the node says to them.
    fn sends(&mut self, node: &Node, made: Prepared) -> Result<Txid, String> {
        let mut id: Txid = hex::decode(made.facts().txid()).unwrap().try_into().unwrap();
        id.reverse();
        let (fee, size) = (made.facts().fee().unwrap(), made.facts().vsize());
        let bytes = made.send(&mut self.book, &self.keys).unwrap().into_bytes();
        node.net().broadcast(&hex::encode(bytes)).map_err(|why| why.to_string())?;
        // So that the next look does not come before the node's wallet has it.
        node.rpc("syncwithvalidationinterfacequeue", json!([]));
        // The node counts the same fee and size as the confirm screen.
        let entry = node.rpc("getmempoolentry", json!([txid_hex(&id)]));
        let counted = (entry["fees"]["base"].as_f64().unwrap() * 1e8).round() as u64;
        assert_eq!((counted, entry["vsize"].as_u64().unwrap()), (fee, size));
        Ok(id)
    }

    /// The least fee that the app takes is one that the node takes, and it puts the old one out.
    /// Gives the new one, and what is seen after it.
    fn raises(&mut self, node: &Node, old: &Txid) -> (Txid, Now) {
        let now = self.looks(node);
        let least = match self.asks(node, &now, |w, book| speed_up(w, book, old, FeeRate::per_kvb(1).unwrap())) {
            Err(Refusal::FeeTooLow { least }) => least,
            other => panic!("{other:?}"),
        };
        let below = FeeRate::per_kvb(least - 1).unwrap();
        let why = self.asks(node, &now, |w, book| speed_up(w, book, old, below)).unwrap_err();
        assert_eq!(why, Refusal::FeeTooLow { least });
        let rate = FeeRate::per_kvb(least).unwrap();
        let made = self.asks(node, &now, |w, book| speed_up(w, book, old, rate)).unwrap();
        assert_eq!(made.replaces(), Some(old));
        let new = self.sends(node, made).unwrap();
        assert!(node.waits(&new) && !node.waits(old));
        let now = self.looks(node);
        assert!(now.scan.transactions.contains_key(&new) && !now.scan.transactions.contains_key(old));
        (new, now)
    }
}

/// What the node says of the transactions that the book asks about.
fn answers(net: &ChainClient<AnyTransport>, book: &Book) -> Vec<(Txid, Answer)> {
    let ids: Vec<Txid> = book.to_ask().into_iter().collect();
    let places = net.tx_places(&ids).unwrap();
    let tip = net.tip_height().unwrap();
    let answer = |(id, place): (Txid, TxPlace)| {
        let answer = match place {
            TxPlace::InBlock(at) => {
                Answer::InBlock { confirmations: u32::try_from(tip - u64::from(at.height)).unwrap() + 1 }
            }
            TxPlace::Waiting => Answer::Waiting,
            // "Cannot say" is no "does not have it".
            TxPlace::NotKnown if net.tx_lookup_status(&txid_hex(&id)) == TxLookupStatus::NotFound => Answer::NotKnown,
            TxPlace::NotKnown => Answer::NoAnswer,
        };
        (id, answer)
    };
    ids.into_iter().zip(places).map(answer).collect()
}

fn rate(sats: u64) -> FeeRate {
    FeeRate::per_vb(sats).unwrap()
}

fn newest(now: &Now) -> Txid {
    match &now.state.goes_on {
        GoesOn::At(coin) => split_outpoint(coin.outpoint()).0,
        GoesOn::NewChain(why) => panic!("no chain: {why:?}"),
        GoesOn::NoAnswer(why) => panic!("no answer: {why:?}"),
    }
}

fn next(moving: Moving) -> Prepared {
    match moving {
        Moving::Next(next) => *next,
        Moving::Nothing(stays) => panic!("nothing to move: {stays:?}"),
    }
}

/// One test at a time mines on the node.
static NODE: std::sync::Mutex<()> = std::sync::Mutex::new(());

// --- a step that was final and is gone ---

/// Run it on a node with `-txindex=0` and on one with `-txindex=1`: only the second one says of a
/// transaction that it does not have that it is not there. The first one says why it does not. One
/// whose block was undone stays in the index, so the second one still finds the step, in no block.
#[test]
#[ignore = "SKIPPED: needs a throwaway regtest node, see docs/TESTING.md"]
fn a_step_that_is_gone_is_told_from_one_that_the_node_cannot_find() {
    let _one = NODE.lock().unwrap_or_else(|e| e.into_inner());
    let node = Node::of_env();
    let phrase = generate_mnemonic(12).unwrap();
    let (mut ana, mut second) = (Person::new(&phrase, "gone-one"), Person::new(&phrase, "gone-two"));
    ana.looks(&node);
    node.funds(&[(ana.address(0, 1), 100_000)]);
    node.mine(1);
    let note = |text| NewNote::Public { text, to: &[] };
    // Of the same coin, and dearer, so that it can take its place.
    let theirs = second.looks(&node);
    let theirs = second.asks(&node, &theirs, |w, book| write(w, book, &note("other"), rate(20))).unwrap();
    let now = ana.looks(&node);
    let made = ana.asks(&node, &now, |w, book| write(w, book, &note("hello"), rate(2))).unwrap();
    let gone = ana.sends(&node, made).unwrap();
    node.mine(1);
    let block = node.rpc("getbestblockhash", json!([]));
    node.mine(5);
    ana.looks(&node);
    assert_eq!(format!("{:?}", ana.book.settled()), "Settled(1 steps, 0 cards)");
    let coins = ana.book.final_spends(&gone).to_vec();
    assert_eq!(coins.len(), 1);
    assert!(node.net().searched_whole(ana.notebook()).unwrap(), "the node said that its search went well");

    // A reorganisation puts the other one into the chain.
    node.rpc("invalidateblock", json!([block]));
    second.sends(&node, theirs).unwrap();
    node.mine(8);
    ana.looks(&node);
    let net = node.net();
    let (searched, _) = search_notebook(&net, ana.notebook()).unwrap();
    let missing = what_is_missing(&ana.keys, &searched, &ana.book).unwrap().unwrap();
    assert_eq!(missing.steps().iter().collect::<Vec<_>>(), [&gone]);
    assert_eq!(ana.book.final_spends(&gone), coins, "kept for the server that can show it");

    let AnyTransport::Core(core) = &net.transport else { panic!() };
    let (place, says, why) = match node.has_index() {
        true => (TxPlace::Waiting, TxLookupStatus::NotFound, None),
        false => (TxPlace::NotKnown, TxLookupStatus::Unknown, Some(NoIndex::Missing)),
    };
    assert_eq!(net.tx_places(&[gone, [7; 32]]).unwrap(), [place, TxPlace::NotKnown]);
    assert_eq!((net.tx_lookup_status(&txid_hex(&[7; 32])), core.no_index().unwrap()), (says, why));
    let of_the_step = if node.has_index() { TxLookupStatus::Found(false) } else { says };
    assert_eq!(net.tx_lookup_status(&txid_hex(&gone)), of_the_step, "also after it was in a block");
    assert_ne!(net.who_spent(&coins).unwrap(), [Spender::Nobody]);

    // A card of somebody else, in a transaction in a block that the watched wallet does not have.
    let block = node.rpc("getblock", json!([node.rpc("getbestblockhash", json!([]))]));
    let mut txid: Txid = hex::decode(block["tx"][0].as_str().unwrap()).unwrap().try_into().unwrap();
    txid.reverse();
    let (found, nowhere) = match node.has_index() {
        true => (NotAccepted::Refused(HandOverError::NotRecorded), NotAccepted::Unfinished(Unfinished::NotFound)),
        false => (NotAccepted::Unfinished(Unfinished::NoAnswer), NotAccepted::Unfinished(Unfinished::NoAnswer)),
    };
    let now = ana.looks(&node);
    for (txid, says) in [(txid, found), ([7; 32], nowhere)] {
        let reader = Reader {
            net: &net, keys: &ana.keys, own: &ana.own, scan: &now.scan, addresses: ana.book.addresses(), contacts: &[], others: &|_| false,
        };
        let link = CardPointer { network: NET, txid }.to_text();
        let looked = look_at_card(&reader, &mut CardWalks::new(), Given::Text(&link), For::NewContact(0));
        assert_eq!(looked.map(drop), Err(says));
        // The page of a card blames the index only for this answer.
        let bytes = net.transport.get_text(&format!("/tx/{}/hex", txid_hex(&txid)));
        assert_eq!(bytes.is_err_and(|why| node_cannot_say(&why)), !node.has_index());
    }
    eprintln!("a_step_that_is_gone (index: {}, step {}): PASS", node.has_index(), txid_hex(&gone));
}

// --- the whole life of a notebook ---

#[test]
#[ignore = "SKIPPED: needs a throwaway regtest node, see docs/TESTING.md"]
fn a_notebook_lives_on_a_real_node() {
    let _one = NODE.lock().unwrap_or_else(|e| e.into_inner());
    let node = Node::of_env();
    let policy = node.rpc("getmempoolinfo", json!([]));
    let version = node.rpc("getnetworkinfo", json!([]))["subversion"].clone();
    eprintln!(
        "node {version}: minrelaytxfee {}, incrementalrelayfee {}",
        policy["minrelaytxfee"], policy["incrementalrelayfee"]
    );
    let phrases = [generate_mnemonic(12).unwrap(), generate_mnemonic(12).unwrap()];
    let (mut ana, mut second) = (Person::new(&phrases[0], "one"), Person::new(&phrases[0], "two"));
    let mut bo = Person::new(&phrases[1], "one");

    // A new notebook, and somebody pays it.
    let empty = ana.looks(&node);
    assert!(empty.scan.coins.is_empty() && empty.state.goes_on == GoesOn::NewChain(WhyNew::First));
    node.funds(&[(ana.address(0, 1), 100_000), (ana.address(0, 3), 60_000), (ana.address(0, 5), 50_000)]);
    node.mine(1);

    // --- a public note, and its place is not free for less ---
    let note = |text| NewNote::Public { text, to: &[] };
    // A second device with the phrase does not know of the first one and spends the same coin.
    let theirs = second.looks(&node);
    let theirs = second.asks(&node, &theirs, |w, book| write(w, book, &note("other"), rate(1))).unwrap();
    let now = ana.looks(&node);
    let made = ana.asks(&node, &now, |w, book| write(w, book, &note("hello"), rate(2))).unwrap();
    assert_eq!(made.facts().inputs()[0].outpoint, theirs.facts().inputs()[0].outpoint);
    let first = ana.sends(&node, made).unwrap();
    let refused = second.sends(&node, theirs).unwrap_err();
    eprintln!("the node to a replacement with too low a fee: {refused}");
    // Up to Core 30, or if the fee as a whole is too low, and since Core 31 if the block does not get better.
    assert!(["insufficient fee", "replacement-failed"].iter().any(|why| refused.contains(why)), "{refused}");
    assert!(node.waits(&first));
    let (first, now) = ana.raises(&node, &first);
    assert_eq!(newest(&now), first);
    node.mine(1);

    // --- a private note, and the contact opens it ---
    let card = bo.own.card(0, "Bo", false).unwrap();
    let to = [To { card: Some(card.card()), sats: 600 }];
    for (text, repeat) in [("under the blue pot", false), ("and the door is open", true)] {
        let private = NewNote::Private { text, to: &to, password: None, introduce: false };
        let now = ana.looks(&node);
        let made = ana.asks(&node, &now, |w, book| write(w, book, &private, rate(2))).unwrap();
        assert!(matches!(made.facts().what(), What::ToContacts { with_earlier_key, .. } if *with_earlier_key == repeat));
        let id = ana.sends(&node, made).unwrap();
        bo.looks(&node);
        assert_eq!(bo.session.text(&id), Some(text));
        let (id, now) = ana.raises(&node, &id);
        assert_eq!((newest(&now), ana.session.text(&id)), (id, Some(text)));
        node.mine(1);
        bo.looks(&node);
        assert_eq!(bo.session.text(&id), Some(text));
    }

    // --- payments: beside the chain, and from its newest coin with the record ---
    let now = ana.looks(&node);
    let chain = newest(&now);
    let made = ana.asks(&node, &now, |w, book| pay(w, book, &node.back(20_000), rate(2))).unwrap();
    assert_eq!(made.after(), After::ChainAsBefore);
    let paid = ana.sends(&node, made).unwrap();
    let (paid, now) = ana.raises(&node, &paid);
    // Once more: the replacement of a replacement.
    let (_, again) = ana.raises(&node, &paid);
    assert_eq!((newest(&now), newest(&again)), (chain, chain));
    node.mine(1);
    let mut now = ana.looks(&node);
    // No card can be recorded through this module yet. That it is not known whether there is one
    // has the same record.
    now.state.cards = CardList::NotKnown(CardsNotKnown::CannotName);
    let made = ana.asks(&node, &now, |w, book| pay(w, book, &node.back(100_000), rate(2))).unwrap();
    assert_eq!(made.after(), After::ChainGoesOn);
    let paid = ana.sends(&node, made).unwrap();
    let (paid, now) = ana.raises(&node, &paid);
    assert_eq!(newest(&now), paid);
    node.mine(1);

    // --- the emptying step, a join and the end ---
    // One transaction pays an address once: 33 of them for 1,056 coins, 33 on each mailbox. 1,023 stay.
    let mailboxes: Vec<_> = (0..32).map(|card| (ana.address(0, 2 * card), 2_000)).collect();
    (0..33).for_each(|_| node.funds(&mailboxes));
    node.mine(1);
    let now = ana.looks(&node);
    let empties = |w: &Writer<'_, _>, book: &mut Book| empty_mailboxes(w, book, rate(2)).map(next);
    let made = ana.asks(&node, &now, empties).unwrap();
    assert_eq!((made.after(), made.facts().inputs().len()), (After::ThenCard { more: 0 }, 33));
    let moved = ana.sends(&node, made).unwrap();
    ana.raises(&node, &moved);
    let ends = |to: &Paid| {
        let to = to.script.clone();
        move |w: &Writer<'_, _>, book: &mut Book| end(w, book, &[], &to, rate(2))
    };
    let rest = node.back(0);
    node.mine(1);
    let now = ana.looks(&node);
    assert_eq!(ana.asks(&node, &now, ends(&rest)).unwrap_err(), Refusal::JoinFirst);
    let joins = |w: &Writer<'_, _>, book: &mut Book| join_before_end(w, book, rate(2)).map(next);
    let made = ana.asks(&node, &now, joins).unwrap();
    assert_eq!(made.facts().inputs().len(), 1_000);
    let joined = ana.sends(&node, made).unwrap();
    let (joined, now) = ana.raises(&node, &joined);
    let why = ana.asks(&node, &now, ends(&rest)).unwrap_err();
    assert!(matches!(why, Refusal::WaitForABlock(coin) if split_outpoint(&coin.outpoint).0 == joined));
    node.mine(1);

    // A payment of a whole coin has no change, so the end does not wait for it, and names the coin.
    node.funds(&[(ana.address(0, 7), 5_000_000)]);
    node.mine(1);
    let now = ana.looks(&node);
    let made = ana.asks(&node, &now, |w, book| pay(w, book, &node.back(5_000_000 - 220), rate(2))).unwrap();
    assert_eq!(made.facts().outputs().len(), 1);
    let whole = ana.sends(&node, made).unwrap();
    let now = ana.looks(&node);
    let made = ana.asks(&node, &now, ends(&rest)).unwrap();
    let named: Vec<_> = made.stays().coins().iter().map(|(coin, why)| (coin.sats, *why)).collect();
    assert_eq!((named, made.stays().sats()), (vec![(5_000_000, WhyStays::BeingSpent)], 0));
    let ended = ana.sends(&node, made).unwrap();
    assert!(node.waits(&whole) && node.waits(&ended));
    let now = ana.looks(&node);
    assert!(now.state.goes_on == GoesOn::NewChain(WhyNew::Ended));
    let why = ana.asks(&node, &now, |w, book| speed_up(w, book, &ended, rate(9))).unwrap_err();
    assert!(matches!(why, Refusal::Build(_)));

    // In final blocks nothing is left: no coin, no question.
    node.mine(6);
    let now = ana.looks(&node);
    assert!(now.scan.coins.is_empty() && ana.book.journal().is_empty() && ana.book.lost().is_empty());
    let sent: BTreeSet<_> = now.scan.transactions.keys().filter(|id| node.waits(id)).collect();
    assert!(sent.is_empty());
    eprintln!("a_notebook_lives_on_a_real_node: PASS");
}

// --- closing into another notebook ---

/// What the notebook has that nothing spends.
fn has(now: &Now) -> u64 {
    now.scan.coins.iter().filter(|found| found.spent_by.is_none()).map(|found| found.coin.sats).sum()
}

/// The end pays the address that another notebook of the same phrase shows for "Add bitcoin". That
/// one finds it like any payment and writes with it, and the closed one has only what was too small.
#[test]
#[ignore = "SKIPPED: needs a throwaway regtest node, see docs/TESTING.md"]
fn a_notebook_is_closed_into_another_one() {
    const SMALL: u64 = 300;
    let _one = NODE.lock().unwrap_or_else(|e| e.into_inner());
    let node = Node::of_env();
    let phrase = generate_mnemonic(12).unwrap();
    let mut diary = Person::new(&phrase, "closed");
    diary.looks(&node);
    // At this rate it costs more to move the small one than it has.
    let dear = rate(5);
    node.funds(&[(diary.address(0, 1), 100_000), (diary.address(0, 3), 60_000), (diary.address(0, 5), SMALL)]);
    node.mine(1);
    let now = diary.looks(&node);
    let note = |text| NewNote::Public { text, to: &[] };
    let made = diary.asks(&node, &now, |w, book| write(w, book, &note("the last one"), rate(2))).unwrap();
    let last = diary.sends(&node, made).unwrap();
    node.mine(1);
    let now = diary.looks(&node);
    let had = has(&now);

    let mut letters = Person::further(&node, &phrase, 1, "goes-on");
    let empty = letters.looks(&node);
    assert!(empty.scan.coins.is_empty() && empty.state.goes_on == GoesOn::NewChain(WhyNew::First));
    let given = letters.book.top_up(&letters.keys).unwrap().index;
    assert_eq!(given % 2, 1, "the even ones are of contact cards");
    let to = letters.notebook().address(0, given).unwrap().spk;

    // What is said before, and what the bytes say.
    let step = diary.asks(&node, &now, |w, book| estimate_end(w, book, &to, dear)).unwrap();
    let beside = Some((&to[..], letters.notebook(), Place { chain: 0, index: given }));
    let made = diary.asks_beside(&node, &now, beside, |w, book| end(w, book, &[], &to, dear)).unwrap();
    assert_eq!((made.after(), made.facts().fee()), (After::Ended, Some(step.fee)));
    let paid: Vec<_> = made.facts().outputs().iter().filter(|output| output.sats > 0).collect();
    assert_eq!(paid.len(), 1);
    assert_eq!((&paid[0].script, paid[0].sats), (&to, step.arrives));
    assert!(matches!(&paid[0].role, Role::Own { notebook: 1, place } if place.index == given), "{:?}", paid[0].role);
    let stays: Vec<_> = made.stays().coins().iter().map(|(coin, why)| (coin.sats, *why)).collect();
    assert_eq!((stays, had), (vec![(SMALL, WhyStays::TooSmall)], step.fee + step.arrives + SMALL));
    let ended = diary.sends(&node, made).unwrap();
    let now = diary.looks(&node);
    assert_eq!((has(&now), now.state.goes_on == GoesOn::NewChain(WhyNew::Ended)), (SMALL, true));
    assert_eq!(has(&letters.looks(&node)), step.arrives, "also before it is in a block");
    node.mine(1);

    // It is a coin like any other there, and starts the first chain of that notebook.
    let now = letters.looks(&node);
    let [found] = &now.scan.coins[..] else { panic!("{} coins", now.scan.coins.len()) };
    assert_eq!((split_outpoint(&found.coin.outpoint).0, found.coin.sats), (ended, step.arrives));
    assert!(now.state.goes_on == GoesOn::NewChain(WhyNew::First), "it does not go on with the chain that was ended");
    let next = letters.book.top_up(&letters.keys).unwrap();
    assert_eq!((next.index > given, next.before), (true, Some(given)));
    let made = letters.asks(&node, &now, |w, book| write(w, book, &note("goes on here"), rate(2))).unwrap();
    assert_eq!((made.starts_chain(), split_outpoint(&made.facts().inputs()[0].outpoint).0), (Some(WhyNew::First), ended));
    let first = letters.sends(&node, made).unwrap();
    node.mine(6);
    assert_eq!(newest(&letters.looks(&node)), first);

    // The closed one still has its note and what stayed, and nothing waits.
    let now = diary.looks(&node);
    assert_eq!(has(&now), SMALL);
    assert!(now.scan.transactions.contains_key(&last) && now.scan.transactions.contains_key(&ended));
    assert!(diary.book.journal().is_empty() && diary.book.lost().is_empty());

    // The rest goes back.
    let now = letters.looks(&node);
    let rest = node.back(0).script;
    let made = letters.asks(&node, &now, |w, book| end(w, book, &[], &rest, rate(2))).unwrap();
    letters.sends(&node, made).unwrap();
    node.mine(1);
    assert_eq!(has(&letters.looks(&node)), 0);
    eprintln!("a_notebook_is_closed_into_another_one: PASS");
}
