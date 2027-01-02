//! The new notebooks in the shell, driven by the driver's own steps against a server of the test:
//! a scan that ends after the lock, an erase or another network, files that cannot be read or
//! written, and that nothing at all happens without the flag.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use app_core::bitcoin::{self, hashes::Hash};
use app_core::chain::NotWatched;
use app_core::identity::parse_key_material;
use app_core::notes_core::Network;

use super::super::funding_activation_tests::LOCK;
use super::super::nbk_facts::{tried, NotThere};
use super::super::nbk_work::{AfterBook, Trouble, NEW_ONES};
use super::super::pending::{take_all, Poster};
use super::super::review_plaintext_tests::funded;
use super::super::seed_cell::{SeedCell, SeedOrigin};
use super::super::unlock_tests::{key, App};
use super::*;
use crate::driver::Ctx;
use crate::{ModalsAction, NotebooksAction, SettingsAction, ShellTab, TestHost, UiAction};

#[path = "../../../app-core/tests/common/mock_rpc.rs"]
mod mock_rpc;
#[allow(dead_code)]
#[path = "../../tests/common/nbk_strings.rs"]
mod nbk_strings;
/// What the owner does with a notebook.
#[path = "nbk_acts_tests.rs"]
mod acts;
/// Writing, reviewing and sending.
#[path = "nbk_write_tests.rs"]
mod write;
/// The own card and the contacts.
#[path = "nbk_cards_tests.rs"]
mod cards;

#[path = "nbk_close_tests.rs"]
mod close;

const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const LONG: Duration = Duration::from_secs(20);

// --- a server ---

/// An Esplora server. It knows one payment to notebook 0, in block 100 of 110, and what a test
/// adds.
struct Server {
    url: String,
    /// It answers. Without this it holds every question.
    open: Arc<AtomicBool>,
    /// It holds only the questions for this path.
    holds: Arc<Mutex<Option<&'static str>>>,
    /// It answers with an error.
    broken: Arc<AtomicBool>,
    asked: Arc<Mutex<Vec<String>>>,
    chain: Arc<Mutex<Vec<Tx>>>,
    /// What it does with a transaction that is given to it.
    takes: Arc<Mutex<Takes>>,
    /// Each of those, in the order they came.
    sent: Arc<Mutex<Vec<bitcoin::Transaction>>>,
    /// The fee that it names for every speed, in sat/vB. 0: usual ones.
    fee: Arc<std::sync::atomic::AtomicU64>,
    faults: Arc<Mutex<Faults>>,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Takes {
    #[default]
    Yes,
    /// It says no.
    Refuses,
    /// It breaks off, and has it or not.
    NoAnswer { has_it: bool },
    /// It says yes and does not have it.
    Pretends,
    /// It names another transaction.
    Lies,
}

/// What the server does not say, or not yet.
#[derive(Default)]
struct Faults {
    /// Where a transaction is, and who spent a coin: it cannot say.
    blind: bool,
    /// Not in the history of any address, as with a node whose own search was stopped.
    hidden: Option<bitcoin::Transaction>,
    /// Not found when it is asked for this path once.
    late: Option<String>,
    /// As a Core node without an index: of what it lacks it says neither where it is nor that it is
    /// not there, and of a coin that is spent not who has it.
    no_index: bool,
    /// What fails for `no_index` fails for another reason, which can pass.
    overloaded: bool,
    /// Its chain ends here, and it has nothing of what came later.
    ends: Option<u64>,
    /// It says that its chain ends here, and names the blocks above that all the same.
    says_it_ends: Option<u64>,
}

impl Faults {
    fn answer(&mut self, chain: &[Tx], path: &str) -> Option<String> {
        if self.late.take_if(|late| late == path).is_some() {
            return None;
        }
        if let Some(rest) = path.strip_prefix("/tx/").filter(|rest| self.blind && !rest.ends_with("/hex")) {
            let of_one = !rest.contains('/');
            return of_one.then(|| serde_json::json!({"txid": rest, "status": {"confirmed": true}}).to_string());
        }
        if let Some(ends) = self.ends.or(self.says_it_ends).filter(|_| path == TIP) {
            return Some(ends.to_string());
        }
        let listed = |(tx, height): &&Tx| {
            let is_there = self.ends.is_none_or(|ends| height.is_none_or(|height| height <= ends));
            is_there && (!path.starts_with("/address/") || Some(tx) != self.hidden.as_ref())
        };
        let found = answer(&chain.iter().filter(listed).cloned().collect::<Vec<_>>(), path);
        match path.strip_prefix("/tx/").filter(|rest| self.no_index && !rest.ends_with("/hex")) {
            Some(rest) if rest.ends_with("/outspends") => found.map(|text| {
                let mut coins: Vec<serde_json::Value> = serde_json::from_str(&text).unwrap();
                coins.iter_mut().for_each(|coin| drop(coin.as_object_mut().unwrap().remove("txid")));
                serde_json::Value::Array(coins).to_string()
            }),
            // Without a place, and no form of a transaction.
            Some(id) if !id.contains('/') && found.is_none() => {
                Some(serde_json::json!({"txid": id, "status": {"confirmed": true, "block_time": "not known"}}).to_string())
            }
            _ => found,
        }
    }
}

/// With its block. `None`: it waits.
type Tx = (bitcoin::Transaction, Option<u64>);

const TIP: &str = "/blocks/tip/height";

fn notebook(number: u32) -> Notebook {
    Notebook::from_key(&parse_key_material(PHRASE, Network::Regtest).unwrap(), Network::Regtest, number).unwrap()
}

/// The first address that "Add bitcoin" gives out.
fn paid_address() -> app_core::funding::DerivedAddr {
    notebook(0).address(0, 1).unwrap()
}

/// Somebody else pays the first address of a notebook.
fn payment(number: u32) -> bitcoin::Transaction {
    payment_to(number, 1)
}

fn payment_to(number: u32, address: u32) -> bitcoin::Transaction {
    let from = bitcoin::OutPoint { txid: bitcoin::Txid::from_byte_array([8 + address as u8; 32]), vout: number };
    let to = notebook(number).address(0, address).unwrap().spk.into();
    bitcoin::Transaction {
        version: bitcoin::transaction::Version::TWO,
        lock_time: bitcoin::absolute::LockTime::ZERO,
        input: vec![bitcoin::TxIn { previous_output: from, ..Default::default() }],
        output: vec![bitcoin::TxOut { value: bitcoin::Amount::from_sat(24_300), script_pubkey: to }],
    }
}

/// The time in the header of a made-up block.
fn time_of(height: u64) -> u64 {
    1_790_000_000 + height * 600
}

/// `None`: not found.
fn answer(chain: &[Tx], path: &str) -> Option<String> {
    let status = |height: &Option<u64>| serde_json::json!({
        "confirmed": height.is_some(), "block_height": height,
        "block_hash": height.map(|height| format!("{height:064x}")), "block_time": height.map(time_of),
    });
    if let Some(rest) = path.strip_prefix("/tx/").filter(|rest| !rest.ends_with("/hex")) {
        let (id, what) = rest.split_once('/').unwrap_or((rest, ""));
        let (tx, height) = chain.iter().find(|(tx, _)| tx.compute_txid().to_string() == id)?;
        return match what {
            "" => Some(serde_json::json!({"txid": id, "status": status(height)}).to_string()),
            "outspends" => {
                let spender = |vout| chain.iter().map(|(by, _)| by).find(|by| {
                    by.input.iter().any(|i| i.previous_output == bitcoin::OutPoint { txid: tx.compute_txid(), vout })
                });
                let spends = (0..tx.output.len() as u32).map(|vout| match spender(vout) {
                    Some(by) => serde_json::json!({"spent": true, "txid": by.compute_txid().to_string()}),
                    None => serde_json::json!({"spent": false}),
                });
                Some(serde_json::Value::Array(spends.collect()).to_string())
            }
            _ => None,
        };
    }
    Some(found_in(chain, path, &status))
}

fn found_in(chain: &[Tx], path: &str, status: &dyn Fn(&Option<u64>) -> serde_json::Value) -> String {
    if path == TIP {
        return "110".into();
    }
    if let Some(id) = path.strip_prefix("/tx/").and_then(|rest| rest.strip_suffix("/hex")) {
        let found = chain.iter().find(|(tx, _)| tx.compute_txid().to_string() == id);
        return found.map(|(tx, _)| bitcoin::consensus::encode::serialize_hex(tx)).unwrap_or_default();
    }
    if path == "/v1/fees/recommended" {
        return r#"{"fastestFee":5,"halfHourFee":3,"hourFee":2,"economyFee":1,"minimumFee":1}"#.into();
    }
    let Some(rest) = path.strip_prefix("/address/") else { return "{}".into() };
    if rest.contains("/txs/chain/") {
        return "[]".into();
    }
    let address = rest.split('/').next().unwrap();
    let script = address.parse::<bitcoin::Address<_>>().unwrap().assume_checked().script_pubkey();
    let pays = |out: &bitcoin::TxOut| if out.script_pubkey == script { out.value.to_sat() } else { 0 };
    let coin = |of: &bitcoin::OutPoint| {
        let made = chain.iter().find(|(tx, _)| tx.compute_txid() == of.txid);
        made.and_then(|(tx, _)| tx.output.get(of.vout as usize)).map_or(0, pays)
    };
    let gets = |tx: &bitcoin::Transaction| tx.output.iter().map(pays).sum::<u64>();
    let gives = |tx: &bitcoin::Transaction| tx.input.iter().map(|input| coin(&input.previous_output)).sum::<u64>();
    let touches: Vec<&Tx> = chain.iter().filter(|(tx, _)| gets(tx) + gives(tx) > 0).collect();
    if rest.ends_with("/txs") {
        let one = |(tx, height): &&Tx| serde_json::json!({
            "txid": tx.compute_txid().to_string(), "vin": [], "vout": [],
            "status": status(height),
        });
        return serde_json::Value::Array(touches.iter().map(one).collect()).to_string();
    }
    let stats = |in_block: bool| {
        let of: Vec<_> = touches.iter().filter(|(_, height)| height.is_some() == in_block).map(|(tx, _)| tx).collect();
        serde_json::json!({
            "tx_count": of.len(),
            "funded_txo_sum": of.iter().map(|tx| gets(tx)).sum::<u64>(),
            "spent_txo_sum": of.iter().map(|tx| gives(tx)).sum::<u64>(),
        })
    };
    serde_json::json!({"chain_stats": stats(true), "mempool_stats": stats(false)}).to_string()
}

impl Server {
    fn start() -> Self {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Server {
            url: format!("http://{}", l.local_addr().unwrap()),
            open: Arc::new(AtomicBool::new(true)),
            holds: Default::default(),
            broken: Default::default(),
            asked: Default::default(),
            chain: Arc::new(Mutex::new(vec![(payment(0), Some(100))])),
            takes: Default::default(),
            sent: Default::default(),
            fee: Default::default(),
            faults: Default::default(),
        };
        let named = server.fee.clone();
        let (open, holds, broken) = (server.open.clone(), server.holds.clone(), server.broken.clone());
        let (log, chain, faults) = (server.asked.clone(), server.chain.clone(), server.faults.clone());
        let (takes, sent) = (server.takes.clone(), server.sent.clone());
        std::thread::spawn(move || {
            for conn in l.incoming() {
                let Ok(mut c) = conn else { break };
                let (open, holds, broken) = (open.clone(), holds.clone(), broken.clone());
                let (log, chain, faults) = (log.clone(), chain.clone(), faults.clone());
                let (takes, sent, named) = (takes.clone(), sent.clone(), named.clone());
                std::thread::spawn(move || {
                    let mut buf = [0u8; 2048];
                    let n = c.read(&mut buf).unwrap_or(0);
                    let mut asked = String::from_utf8_lossy(&buf[..n]).to_string();
                    if asked.starts_with("POST") {
                        let left = |asked: &str| {
                            let (head, body) = asked.split_once("\r\n\r\n")?;
                            let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse::<usize>().ok())?;
                            length.checked_sub(body.len())
                        };
                        while left(&asked).is_none_or(|left| left > 0) {
                            let n = c.read(&mut buf).unwrap_or(0);
                            asked += &String::from_utf8_lossy(&buf[..n]);
                            if n == 0 { break }
                        }
                    }
                    let path = asked.split(' ').nth(1).unwrap_or_default();
                    log.lock().unwrap().push(path.into());
                    let held = || !open.load(Ordering::SeqCst) || *holds.lock().unwrap() == Some(path);
                    let until = Instant::now() + LONG;
                    while held() && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    if let Some((_, body)) = asked.split_once("\r\n\r\n").filter(|_| asked.starts_with("POST")) {
                        let tx: bitcoin::Transaction = bitcoin::consensus::encode::deserialize_hex(body).unwrap();
                        sent.lock().unwrap().push(tx.clone());
                        let how = *takes.lock().unwrap();
                        let id = if how == Takes::Lies { "00".repeat(32) } else { tx.compute_txid().to_string() };
                        if matches!(how, Takes::Yes | Takes::NoAnswer { has_it: true }) {
                            // As a node does it: what spends the same is replaced.
                            let mut chain = chain.lock().unwrap();
                            let same = |a: &bitcoin::Transaction| a.input.iter().any(|i| tx.input.iter().any(|j| i.previous_output == j.previous_output));
                            chain.retain(|(there, _)| !same(there));
                            chain.push((tx, None));
                        }
                        let (code, body) = if how == Takes::Refuses { ("400 no", "min relay fee not met".into()) } else { ("200 OK", id) };
                        if !matches!(how, Takes::NoAnswer { .. }) {
                            let _ = write!(c, "HTTP/1.1 {code}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                        }
                        return;
                    }
                    let mut found = faults.lock().unwrap().answer(&chain.lock().unwrap().clone(), path);
                    let fee = named.load(Ordering::SeqCst);
                    if fee > 0 && path == "/v1/fees/recommended" {
                        found = Some(format!(r#"{{"fastestFee":{fee},"halfHourFee":{fee},"hourFee":{fee},"economyFee":{fee},"minimumFee":1}}"#));
                    }
                    let (code, body) = match (broken.load(Ordering::SeqCst), found) {
                        (true, _) => ("500 no", "no".into()),
                        (false, None) => ("404 no", "no".into()),
                        // As the transport of such a node: no bytes, and not that it is not there.
                        (false, Some(body)) if body.is_empty() && faults.lock().unwrap().overloaded => ("500 no", "no".into()),
                        (false, Some(body)) if body.is_empty() && faults.lock().unwrap().no_index => ("500 no", "bitcoind: cannot establish absence of it".into()),
                        (false, Some(body)) => ("200 OK", body),
                    };
                    let _ = write!(c, "HTTP/1.1 {code}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                });
            }
        });
        server
    }

    fn opens(&self, yes: bool) {
        self.open.store(yes, Ordering::SeqCst);
    }

    fn holds(&self, path: Option<&'static str>) {
        *self.holds.lock().unwrap() = path;
    }

    fn has(&self, tx: bitcoin::Transaction, height: Option<u64>) {
        let mut chain = self.chain.lock().unwrap();
        chain.retain(|(there, _)| *there != tx);
        chain.push((tx, height));
    }

    fn takes(&self, how: Takes) {
        *self.takes.lock().unwrap() = how;
    }

    fn names_a_fee_of(&self, sats_per_vb: u64) {
        self.fee.store(sats_per_vb, Ordering::SeqCst);
    }

    fn sent(&self) -> Vec<bitcoin::Transaction> {
        self.sent.lock().unwrap().clone()
    }

    fn lacks(&self, tx: &bitcoin::Transaction) {
        self.chain.lock().unwrap().retain(|(there, _)| there != tx);
    }

    fn is_blind(&self, yes: bool) {
        self.faults.lock().unwrap().blind = yes;
    }

    fn has_no_index(&self, yes: bool) {
        self.faults.lock().unwrap().no_index = yes;
    }

    fn hides(&self, tx: Option<&bitcoin::Transaction>) {
        self.faults.lock().unwrap().hidden = tx.cloned();
    }

    fn ends_at(&self, height: Option<u64>) {
        self.faults.lock().unwrap().ends = height;
    }

    fn says_it_ends_at(&self, height: Option<u64>) {
        self.faults.lock().unwrap().says_it_ends = height;
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().iter().filter(|path| path.starts_with("/address/")).count()
    }

    fn asked_for(&self, path: &str) -> usize {
        self.asked.lock().unwrap().iter().filter(|asked| *asked == path).count()
    }
}

/// A test that failed does not keep its search on the lane that all tests share.
impl Drop for Server {
    fn drop(&mut self) {
        self.broken.store(true, Ordering::SeqCst);
        self.holds(None);
        self.opens(true);
    }
}

// --- an app ---

struct Case {
    app: App,
    host: Arc<TestHost>,
    server: Server,
    _one: std::sync::MutexGuard<'static, ()>,
}

fn poster() -> Poster {
    static EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(51_000);
    Poster::with_epoch(Arc::new(|| {}), EPOCH.fetch_add(1, Ordering::SeqCst))
}

/// A wallet with a saved seed is open, and nothing else happened.
fn case(on: bool) -> Case {
    let one = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (server, host) = (Server::start(), Arc::new(TestHost::new()));
    let mut st = funded();
    st.host = host.clone();
    st.poster = poster();
    st.keys.material.set(PHRASE.to_string().into(), SeedOrigin::KeyStore);
    st.keys.nbk = Notebooks::new(on);
    st.node_urls.insert("regtest".into(), server.url.clone());
    let ctx = Ctx::stub(true, st.poster.clone());
    crate::app::boot_keys::SCRIPTED_UNLOCKS.with(|s| *s.borrow_mut() = Some(Vec::new()));
    Case { app: App { st, ctx }, host, server, _one: one }
}

/// The notebooks are open: there are none on this device yet.
fn opened() -> Case {
    let mut c = case(true);
    c.app.effects();
    assert_eq!(c.list().status, NbkStatus::NotReadable { why: NbkNotReadable::Opening });
    c.until("the files are read", |c| c.list().status == NbkStatus::NotAsked);
    c
}

/// And notebook 0 was found and restored.
fn found() -> Case {
    finds(opened())
}

fn finds(mut c: Case) -> Case {
    c.app.tap(NbkAction::RefreshList);
    c.until("the search is done", |c| c.list().status == NbkStatus::UpToDate);
    c.app.tap(NbkAction::Open(0));
    c
}

impl Case {
    fn list(&self) -> &NbkListView {
        &self.app.st.view.nbk_list
    }

    fn page(&self) -> &NbkView {
        &self.app.st.view.nbk
    }

    fn step(&mut self) {
        self.app.st.drain_pending(&mut |_| {}, &mut |_| {});
        self.app.effects();
    }

    fn until(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
        let end = Instant::now() + LONG;
        loop {
            self.step();
            if done(self) {
                return;
            }
            assert!(Instant::now() < end, "timed out: {what}: {:?}", self.list());
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Every job of before has ended, and all that it said was heard.
    fn quiet(&mut self) {
        let done = Arc::new(AtomicBool::new(false));
        let d = done.clone();
        assert!(scan_lane_submit("nbk-tests".into(), move || d.store(true, Ordering::SeqCst)));
        self.until("the lane is free", |_| done.load(Ordering::SeqCst));
        self.step();
    }

    /// A search that the server has not answered yet. What of it is still alive afterwards?
    fn searching(&mut self) -> std::sync::Weak<Open> {
        self.server.opens(false);
        let before = self.server.asked();
        self.app.tap(NbkAction::RefreshList);
        self.until("a question", |c| c.server.asked() > before);
        assert!(matches!(self.list().status, NbkStatus::Searching { .. }));
        Arc::downgrade(&self.app.st.keys.nbk.open.as_ref().unwrap().0)
    }

    /// Another scan runs until the answer is true.
    fn takes_the_lane(&mut self) -> Arc<AtomicBool> {
        let (started, free) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (s, f) = (started.clone(), free.clone());
        let block = move || {
            s.store(true, Ordering::SeqCst);
            let end = Instant::now() + LONG;
            while !f.load(Ordering::SeqCst) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        assert!(scan_lane_submit("nbk-tests-block".into(), block));
        self.until("the lane is taken", |_| started.load(Ordering::SeqCst));
        free
    }

    /// The way of the driver: the app leaves the screen, and the key store has the seed.
    fn leaves(&mut self) {
        let alive = Arc::new(AtomicBool::new(true));
        crate::app::away::leave(&self.app.st.keys.material, &self.app.st.poster, &alive, LONG, |_, _| Ok(true));
        self.step();
        assert!(!self.app.st.has_material());
    }

    fn comes_back(&mut self) {
        self.app.st.keys.material.come_back();
        self.step();
    }

    fn unlocks(&mut self) {
        self.app.tap(NbkAction::Unlock);
        assert_eq!(self.app.asked(), 1, "one prompt");
        self.is_open_again();
    }

    /// Not the first time in this test.
    fn unlocks_again(&mut self) {
        let before = self.app.asked();
        self.app.tap(NbkAction::Unlock);
        assert_eq!(self.app.asked(), before + 1, "one prompt");
        self.is_open_again();
    }

    fn is_open_again(&mut self) {
        self.app.answer(key(PHRASE));
        self.until("open again", |c| !matches!(c.list().status, NbkStatus::NotReadable { .. }));
    }

    fn erases(&mut self) {
        self.app.tap(UiAction::OpenResetConfirm);
        self.app.tap(ModalsAction::ResetIdentity);
        let here = self.app.st.keys.material.here_after_prompt();
        self.app.st.finish_person(here);
        self.app.effects();
        assert!(self.app.st.ident.is_none(), "{}", self.app.status());
    }

    /// Every notebook file and its bytes, by name.
    fn files(&self) -> BTreeMap<String, Vec<u8>> {
        let mut files = BTreeMap::new();
        for dir in [self.app.st.data_dir.clone(), self.app.st.data_dir.join("nbk-local")] {
            for entry in std::fs::read_dir(dir).into_iter().flatten() {
                let (name, path) = { let e = entry.unwrap(); (e.file_name().into_string().unwrap(), e.path()) };
                if name.starts_with("nbk-") {
                    files.insert(name, std::fs::read(path).unwrap_or_default());
                }
            }
        }
        files
    }

    fn path(&self, start: &str) -> std::path::PathBuf {
        let name = self.files().into_keys().find(|n| n.starts_with(start)).expect(start);
        self.app.st.data_dir.join("nbk-local").join(name)
    }

    /// A job that has scanned, and waits for the server with the keys of a notebook in hand.
    fn waits_with_the_keys(&mut self, a: NbkAction) -> std::sync::Weak<Open> {
        self.server.holds(Some(TIP));
        let before = self.server.asked_for(TIP);
        self.app.tap(a);
        self.until("the question", |c| c.server.asked_for(TIP) > before);
        Arc::downgrade(&self.app.st.keys.nbk.open.as_ref().unwrap().0)
    }

    fn looks(&mut self, a: NbkAction) {
        self.app.tap(a);
        self.until("the job ends", |c| c.app.st.keys.nbk.busy.is_empty());
    }

    /// Number and status of every notebook in the list.
    fn rows(&self) -> Vec<(u32, NbkStatus)> {
        self.list().rows.iter().map(|row| (row.number, row.status)).collect()
    }
}

const SECRET: &str = "the spare key is under the blue pot";

/// A private note that the owner wrote to themselves on another device, with the coin of notebook 0.
fn own_note(server: &Server) -> bitcoin::Transaction {
    use app_core::notebook_send::{write, NewNote};
    made_elsewhere(server, |writer, _, book| {
        let note = NewNote::Myself { text: SECRET, password: None };
        let Ok(prepared) = write(writer, book, &note, two_sats()) else { panic!() };
        prepared.send(book, writer.keys).unwrap().into_bytes()
    })
}

/// The first contact card, made there too.
fn own_card(server: &Server, record: app_core::notebook_cards::RecordAs<'_>) -> bitcoin::Transaction {
    use app_core::notebook_cards::{record_card, NewCard, SenderProof, Which};
    made_elsewhere(server, |writer, own, book| {
        let new = NewCard { which: Which::Next, name: "Mia", record, proof: SenderProof::On, despite_gone: &[] };
        let Ok(prepared) = record_card(writer, own, book, &new, two_sats()) else { panic!() };
        prepared.send(book, writer.keys).unwrap().into_bytes()
    })
}

fn two_sats() -> app_core::notes_core::note_format::build::FeeRate {
    app_core::notes_core::note_format::build::FeeRate::per_vb(2).unwrap()
}

type OnOther<'a> = &'a app_core::notebook_send::Writer<'a, AnyTransport>;

/// What another device of the owner signs with the coin of notebook 0.
fn made_elsewhere(
    server: &Server,
    make: impl FnOnce(OnOther<'_>, &app_core::notes_core::note_format::own_cards::OwnCards, &mut app_core::notebook_store::Book) -> Vec<u8>,
) -> bitcoin::Transaction {
    made_with(PHRASE, 0, server, make)
}

/// The same for any phrase: also somebody else has a device.
fn made_with(
    phrase: &str,
    number: u32,
    server: &Server,
    make: impl FnOnce(OnOther<'_>, &app_core::notes_core::note_format::own_cards::OwnCards, &mut app_core::notebook_store::Book) -> Vec<u8>,
) -> bitcoin::Transaction {
    use app_core::notebook_keys::{CardsToMake, NotebookKeys};
    use app_core::notebook_scan::search_notebook;
    use app_core::notebook_send::Writer;
    use app_core::notebook_state::{cards_after_restore, Session, Unlocked};
    use app_core::notebook_store::{Files, Opened};
    let net = open_client(&server.url, Network::Regtest, None).unwrap();
    let material = parse_key_material(phrase, Network::Regtest).unwrap();
    let keys = NotebookKeys::from_key(&material, Network::Regtest, number).unwrap();
    let own = CardsToMake::of(&material, keys.notebook()).unwrap().make().unwrap();
    let phrase = app_core::identity::index_fp8(&material, Network::Regtest).unwrap();
    let files = Files::new(&crate::app::test_dir::test_dir("nbk-note"), Network::Regtest, &phrase, |_| Ok(())).unwrap();
    let Ok(Opened::Restore(restoring)) = files.open_book(&keys, &own) else { panic!() };
    let (scan, _) = search_notebook(&net, keys.notebook()).unwrap();
    let Ok((found, settled)) = cards_after_restore(&net, &scan, &own, None) else { panic!() };
    let mut book = restoring.finish(&keys, &scan, &found, &settled).unwrap();
    let mut session = Session::new(&keys);
    let unlocked = Unlocked { keys: &keys, own: &own, book: &mut book, others: &|_| false };
    let state = session.refresh(&net, &scan, unlocked, &[], None).unwrap();
    let is_own = |script: &[u8]| scan.place_of(script).map(|place| (keys.notebook(), place));
    let writer = Writer {
        net: &net, material: &material, keys: &keys, session: &session, state: &state, scan: &scan,
        own: &is_own, contact: &|_| None,
    };
    bitcoin::consensus::deserialize(&make(&writer, &own, &mut book)).unwrap()
}

// --- the flag ---

#[test]
fn without_the_flag_there_is_no_call_no_file_and_no_worker() {
    let mut c = case(false);
    c.app.effects();
    let before = c.app.st.view.clone();
    for a in [NbkAction::RefreshList, NbkAction::Unlock, NbkAction::Open(0), NbkAction::Refresh, NbkAction::SearchAgain(0)] {
        c.app.tap(a.clone());
        assert!(c.app.st.view == before, "{a:?} changed a view");
    }
    let nbk = &c.app.st.keys.nbk;
    assert!(nbk.open.is_none() && nbk.busy.is_empty() && nbk.wanted.is_empty());
    c.app.st.keys.material.clear();
    c.app.tap(NbkAction::Unlock);
    assert_eq!(c.app.asked(), 0, "no prompt either");
    c.quiet();
    assert_eq!((c.server.asked(), c.files().len(), c.host.calls()), (0, 0, vec![]));
}

// --- open, search, lock ---

#[test]
fn a_notebook_is_found_shown_and_kept_for_the_next_unlock() {
    let mut c = opened();
    assert!(c.list().offered && c.list().rows.is_empty() && c.list().empty_text.is_empty(), "nothing is known yet");
    assert_eq!(c.server.asked(), 0, "no server is asked by itself");
    c.app.tap(NbkAction::RefreshList);
    assert_eq!(c.list().status, NbkStatus::Searching { first: true, own_node: false });
    c.until("the search is done", |c| c.list().status == NbkStatus::UpToDate);
    let [row] = &c.list().rows[..] else { panic!("{:?}", c.list()) };
    assert_eq!((row.number, row.name.as_str(), row.sats, row.notes), (0, "Notebook 1", Some(24_300), Some(0)));
    assert_eq!((row.newest, row.unread, row.status), (NbkNewest::NoNotes, Some(0), NbkStatus::UpToDate));
    c.app.tap(NbkAction::Open(0));
    assert_eq!((c.app.st.view.ui.screen, c.page().sats, c.page().status), (Route::NbkNotebook, Some(24_300), NbkStatus::UpToDate));
    assert!(c.page().waits_for.is_empty());
    assert_eq!(c.files().len(), 4, "list, folder, book and scan: {:?}", c.files().keys());

    c.leaves();
    let locked = NbkStatus::NotReadable { why: NbkNotReadable::Locked };
    assert_eq!((c.list().status, c.list().rows[0].status, c.page().status), (locked, locked, locked));
    assert_eq!((c.list().rows[0].newest, c.list().rows[0].unread), (NbkNewest::NotKnown, None));
    assert_eq!(c.list().rows[0].line, "24,300 sats · 0 notes");
    assert!(c.app.st.keys.nbk.open.is_none());
    // Nothing starts before the owner unlocks.
    c.comes_back();
    let asked = c.server.asked();
    c.app.tap(NbkAction::RefreshList);
    c.app.tap(NbkAction::Refresh);
    c.quiet();
    assert_eq!((c.server.asked(), c.app.asked(), c.list().status), (asked, 0, locked));

    c.unlocks();
    let row = &c.list().rows[0];
    assert_eq!((row.sats, row.newest, row.status), (Some(24_300), NbkNewest::NoNotes, NbkStatus::NotAsked));
    assert_eq!(c.server.asked(), asked, "from the disk alone");
    c.app.tap(NbkAction::Refresh);
    c.until("the notebook is looked at", |c| c.page().status == NbkStatus::UpToDate);
}

/// The app is back before the shell thread has heard that it left.
#[test]
fn a_short_leave_ends_the_search_too() {
    let mut c = found();
    let search = c.searching();
    let alive = Arc::new(AtomicBool::new(true));
    crate::app::away::leave(&c.app.st.keys.material, &c.app.st.poster, &alive, LONG, |_, _| Ok(false));
    c.app.st.keys.material.come_back();
    c.step();
    c.server.opens(true);
    c.quiet();
    assert!(search.upgrade().is_none());
    c.until("open again: the seed stayed", |c| c.list().status == NbkStatus::NotAsked);
    assert_eq!(c.list().rows[0].status, NbkStatus::NotAsked, "not searching for ever");
}

// --- what ends after a lock, an erase or a change ---

#[test]
fn a_search_that_ends_after_the_lock_changes_nothing() {
    for restores in [false, true] {
        let mut c = if restores { opened() } else { found() };
        let before = c.files();
        let search = c.searching();
        c.leaves();
        let (views, files) = (c.app.st.view.clone(), c.files());
        assert_eq!(files, before);
        c.server.opens(true);
        c.quiet();
        assert!(search.upgrade().is_none(), "the keys are gone");
        assert!(c.app.st.view.nbk_list == views.nbk_list && c.app.st.view.nbk == views.nbk);
        assert_eq!(c.files(), files);
    }
}

/// Also if the same phrase is open again by then.
#[test]
fn a_search_that_ends_after_the_erase_changes_nothing() {
    for again in [false, true] {
        let mut c = found();
        let search = c.searching();
        c.erases();
        assert_eq!(c.files().len(), 0, "{:?}", c.files().keys());
        assert_eq!(c.app.status(), "", "nothing is left");
        assert_eq!((c.list().rows.len(), c.list().offered, c.page()), (0, true, &NbkView::default()));
        if again {
            c.app.st.activate(PHRASE, false).unwrap();
            c.app.effects();
            c.until("open again", |c| c.list().status == NbkStatus::NotAsked);
        }
        let (views, files) = (c.app.st.view.clone(), c.files());
        c.server.opens(true);
        c.quiet();
        assert!(search.upgrade().is_none());
        assert!(c.app.st.view.nbk_list == views.nbk_list && c.app.st.view.nbk == views.nbk, "{:?}", c.list());
        assert_eq!(c.files(), files);
    }
}

#[test]
fn a_search_that_ends_on_another_network_changes_nothing() {
    let mut c = found();
    let search = c.searching();
    // The same address of the server: the network alone tells them apart.
    c.app.st.node_urls.insert("signet".into(), c.server.url.clone());
    c.app.tap(SettingsAction::SetNetwork("signet".into()));
    assert_eq!(c.app.st.network, Network::Signet);
    c.until("the other network's are open", |c| c.list().status == NbkStatus::NotAsked);
    assert_eq!((c.list().rows.len(), c.page()), (0, &NbkView::default()));
    let (views, files) = (c.app.st.view.nbk_list.clone(), c.files());
    c.server.opens(true);
    c.quiet();
    assert!(search.upgrade().is_none());
    assert_eq!((c.list(), c.files()), (&views, files));
}

#[test]
fn another_server_ends_the_search_and_keeps_the_notebooks() {
    let mut c = found();
    let search = c.searching();
    let next = Server::start();
    c.app.st.node_urls.insert("regtest".into(), next.url.clone());
    c.until("open again", |c| c.list().status == NbkStatus::NotAsked);
    assert_eq!(c.list().rows[0].sats, Some(24_300));
    c.server.opens(true);
    c.app.tap(NbkAction::RefreshList);
    c.until("the other server answered", |c| c.list().status == NbkStatus::UpToDate);
    assert!(search.upgrade().is_none() && next.asked() > 0);
}

/// News that was sent before the lock, and is heard after the next unlock.
#[test]
fn news_of_notebooks_that_were_closed_is_not_heard() {
    let mut c = found();
    let old = c.app.st.keys.nbk.open.as_ref().unwrap().0.id;
    c.leaves();
    c.comes_back();
    c.unlocks();
    let views = c.app.st.view.clone();
    let stopped = NbkStatus::SearchStopped { own_node: false };
    for news in [News::Failed(0, stopped), News::Looking(0, stopped), News::Ended(Job::List, Some(stopped)), News::Opened(Err(stopped))] {
        c.app.st.notebooks_said(old, news);
        c.app.effects();
        assert!(c.app.st.view.nbk_list == views.nbk_list && c.app.st.view.nbk == views.nbk, "{:?}", c.list());
    }
}

/// A job that waits behind another scan does not keep the keys after the lock.
#[test]
fn a_waiting_job_does_not_keep_the_keys() {
    let mut c = found();
    let free = c.takes_the_lane();
    let asked = c.server.asked();
    c.app.tap(NbkAction::Refresh);
    let open = Arc::downgrade(&c.app.st.keys.nbk.open.as_ref().unwrap().0);
    c.leaves();
    let gone = open.upgrade().is_none();
    free.store(true, Ordering::SeqCst);
    assert!(gone, "the waiting job keeps the keys");
    c.quiet();
    assert_eq!(c.server.asked(), asked);
}

/// While a server is asked with one notebook, the lock takes the keys of all others at once, and
/// what comes back after it is not put back and not written.
#[test]
fn a_question_with_the_keys_in_hand_keeps_only_its_own() {
    for restores in [false, true] {
        let mut c = if restores { opened() } else { found() };
        if !restores {
            c.server.has(payment(1), Some(100));
            c.looks(NbkAction::RefreshList);
            // In a final block: the refresh has something to write.
            c.server.has(own_note(&c.server), Some(101));
        }
        let open = c.waits_with_the_keys(if restores { NbkAction::RefreshList } else { NbkAction::Refresh });
        assert_eq!(open.upgrade().unwrap().kept(), Some(usize::from(!restores)));
        c.leaves();
        assert_eq!(open.upgrade().unwrap().kept(), Some(0), "the other keys wait for the server");
        let (views, files) = (c.app.st.view.clone(), c.files());
        c.server.holds(None);
        c.quiet();
        assert!(open.upgrade().is_none());
        assert!(c.files() == files, "written after the lock");
        assert!(c.app.st.view.nbk_list == views.nbk_list && c.app.st.view.nbk == views.nbk);
    }
}

/// `Debug` withholds what matters, so by field, and without a rest arm.
fn text_of_page(page: &NbkView) -> String {
    let NbkView {
        number: _, name, status: _, notice, sats: _, bitcoin_line, can_add_bitcoin: _, notes, empty, shows_private_text: _,
        unfinished: _, waits_for, waiting, lost, gone_cards, gone_cards_text, missing,
        gone_cards_title,
    } = page;
    let of = |note: &NbkNote| {
        let NbkNote {
            id, from: _, not_sure: _, by_you: _, proven: _, from_line, from_detail, kind: _, kind_line, closed: _, text,
            place: _, place_line, block_time: _, unread: _, row_detail,
        } = note;
        [id, from_line, from_detail, kind_line, text, place_line, row_detail].map(String::as_str).join(" ")
    };
    let notes: String = notes.iter().map(of).collect();
    format!("{name} {bitcoin_line} {notes} {gone_cards_title} {gone_cards_text} {notice:?} {empty:?} {waits_for:?} {waiting:?} {lost:?} {gone_cards:?} {missing:?}")
}

fn text_of_row(row: &NbkRow) -> String {
    let NbkRow { number: _, name, sats: _, notes: _, line, newest: _, snippet, unread: _, status: _, status_line } = row;
    [name, line, snippet, status_line].map(String::as_str).join(" ")
}

/// The text of a private note is in the open page and nowhere else, and it goes with the lock.
#[test]
fn the_text_of_a_private_note_goes_with_the_lock() {
    let mut c = found();
    c.server.has(own_note(&c.server), Some(101));
    c.looks(NbkAction::Refresh);
    let [note] = &c.page().notes[..] else { panic!("{:?}", c.page()) };
    assert_eq!((note.kind, note.closed, note.text.as_str()), (NbkKind::Private { password: false }, None, SECRET));
    let kept = |c: &Case| {
        let list = c.list().rows.iter().chain(&c.list().archived);
        let facts: Vec<_> = c.app.st.keys.nbk.rows.values().map(|row| &row.facts).collect();
        let kept = facts.iter().flat_map(|f| [text_of_page(&f.page), text_of_page(&f.locked), text_of_row(&f.row)]);
        let all: [String; 3] = [text_of_page(c.page()), list.map(text_of_row).collect(), kept.collect()];
        all.map(|said| said.contains(SECRET))
    };
    assert_eq!(kept(&c), [true, false, true], "where to look");
    let tried = |c: &Case| c.app.st.keys.nbk.rows[&0].facts.tried.is_some();
    assert!(tried(&c));
    c.leaves();
    assert_eq!((kept(&c), tried(&c)), ([false; 3], false));
    let [note] = &c.page().notes[..] else { panic!("{:?}", c.page()) };
    assert_eq!(note.closed, Some(NbkClosed::Locked));
}

/// Away from the notebook its private texts are not in the views, and back on it they are at once:
/// no server is asked, and no prompt comes.
#[test]
fn a_notebook_that_is_left_shows_no_private_text() {
    let mut c = found();
    c.server.has(own_note(&c.server), Some(101));
    c.looks(NbkAction::Refresh);
    let there = c.page().clone();
    assert!(there.shows_private_text && text_of_page(&there).contains(SECRET));
    let asked = |c: &Case| (c.server.asked.lock().unwrap().len(), c.app.asked());
    let gone = |c: &Case, screen| {
        assert_eq!(c.app.st.view.ui.screen, screen);
        assert!(!text_of_page(c.page()).contains(SECRET) && !c.page().shows_private_text, "{screen:?}");
        let [note] = &c.page().notes[..] else { panic!("{:?}", c.page()) };
        assert_eq!((note.closed, note.text.as_str()), (Some(NbkClosed::NotYet), "Not opened yet."));
        assert_eq!((&note.id, &c.page().name), (&there.notes[0].id, &there.name), "the rest stays");
    };
    for leave in [UiAction::NavBack, UiAction::SelectTab(ShellTab::Notes)] {
        let before = asked(&c);
        c.app.tap(leave);
        gone(&c, Route::NbkList);
        c.step();
        gone(&c, Route::NbkList);
        c.app.tap(NbkAction::Open(0));
        assert!(*c.page() == there, "{:?}", c.page());
        assert_eq!(asked(&c), before, "nothing is asked for");
    }
    c.app.tap(UiAction::SelectTab(ShellTab::Settings));
    gone(&c, Route::Settings);
    c.app.tap(NbkAction::Open(0));
    // A page over it, and back.
    c.looks(NbkAction::AddBitcoin);
    gone(&c, Route::NbkAddBitcoin);
    c.app.tap(UiAction::NavBack);
    assert!(c.app.st.view.ui.screen == Route::NbkNotebook && text_of_page(c.page()).contains(SECRET) && c.page().shows_private_text);
}

/// The Notes tab, the start after the unlock, and every way back to the list of notebooks.
#[test]
fn the_list_of_notebooks_is_the_new_one_only_with_the_flag() {
    for (on, list) in [(true, Route::NbkList), (false, Route::Notebooks)] {
        let mut c = case(on);
        c.erases();
        assert_eq!(c.app.st.view.ui.screen, Route::Onboarding);
        // The start of the app: it asks for the saved key by itself, and the answer opens the wallet.
        c.app.st.begin_boot_saved_key_check();
        c.app.st.apply_unlock_result(Ok(Some(PHRASE.to_string().into())));
        c.app.effects();
        assert_eq!(c.app.st.view.ui.screen, list, "after the unlock");
        for tab in [ShellTab::Wallet, ShellTab::Settings] {
            c.app.tap(UiAction::SelectTab(tab));
            assert!(c.app.st.view.ui.screen != list);
            c.app.tap(UiAction::SelectTab(ShellTab::Notes));
            assert_eq!(c.app.st.view.ui.screen, list, "on: {on}");
            c.app.tap(UiAction::SelectTab(tab));
            c.app.tap(UiAction::NavBack);
            assert_eq!(c.app.st.view.ui.screen, list, "back from {tab:?}, on: {on}");
        }
        for open in [NotebooksAction::SettingsOpen.into(), crate::Action::from(UiAction::OpenActivity)] {
            c.app.tap(open);
            assert!(c.app.st.view.ui.screen != list);
            // Not Home, which leads to the list only as long as no old notebook is open.
            assert_eq!(c.app.st.view.ui.return_screen, Route::Notebooks, "on: {on}");
            c.app.tap(UiAction::NavBack);
            assert_eq!(c.app.st.view.ui.screen, list, "back from a page over the list, on: {on}");
        }
        // Also while it is locked.
        c.leaves();
        c.app.tap(UiAction::SelectTab(ShellTab::Settings));
        c.app.tap(UiAction::SelectTab(ShellTab::Notes));
        assert_eq!(c.app.st.view.ui.screen, list, "locked, on: {on}");
    }
    // No phrase, no new notebooks: the new list would be empty for good.
    let mut c = case(true);
    c.app.st.notebooks_fp8 = None;
    c.app.tap(UiAction::SelectTab(ShellTab::Notes));
    assert_eq!(c.app.st.view.ui.screen, Route::Notebooks);
}

/// What a scan of the old notebooks says is over the new list as it was over the old one, and a refresh of
/// the list, the only one there, makes the scan again.
#[test]
fn the_new_list_says_what_the_other_scans_say() {
    use super::super::money_text_tests::end_wallet_scan_over;
    use crate::copy::{spending_scan_failed, SPENDING_SERVER_ERROR, SYNCING, SYNC_FAILED};
    let down = || Err("transport: operation timed out");
    let mut c = found();
    c.app.tap(UiAction::NavBack);
    assert_eq!(c.app.st.view.ui.screen, Route::NbkList);
    end_wallet_scan_over(&mut c.app.st, SYNCING, down(), down(), down());
    c.app.effects();
    assert_eq!(c.app.status(), SYNC_FAILED);
    c.app.tap(NbkAction::RefreshList);
    assert!(c.app.st.scan_gate.wallet_stores_busy() && c.app.status() == SYNCING, "{}", c.app.status());
    c.until("both are done", |c| !c.app.st.scan_gate.wallet_stores_busy() && c.app.st.keys.nbk.busy.is_empty());
    end_wallet_scan_over(&mut c.app.st, SYNCING, Ok(()), Ok(()), Ok(()));
    c.app.effects();
    assert_eq!(c.app.status(), "", "a good one ends it");

    // The spending wallet's own.
    c.app.st.store.as_mut().unwrap().spending.enabled = true;
    c.app.st.view.ui.status = spending_scan_failed(SPENDING_SERVER_ERROR);
    c.app.tap(NbkAction::RefreshList);
    assert!(c.app.st.scan_gate.spending_busy() && !c.app.st.scan_gate.wallet_stores_busy());
    c.until("both are done", |c| !c.app.st.scan_gate.spending_busy() && c.app.st.keys.nbk.busy.is_empty());
    // Another message, or none, starts nothing.
    for status in ["", "Another message"] {
        c.app.st.view.ui.status = status.into();
        c.looks(NbkAction::RefreshList);
        assert_eq!((c.app.status(), c.app.st.scan_gate.wallet_stores_busy(), c.app.st.scan_gate.spending_busy()), (status, false, false));
    }
}

impl Case {
    fn looks_now(&self) -> bool {
        self.app.st.keys.nbk.busy.contains(&Job::One { number: 0, whole: false })
    }
}

/// A private note counts as tried however it ended, also when it is hidden.
#[test]
fn what_a_refresh_got_to() {
    use app_core::notebook_state::{Closed, NoteRow, Place, Sender, What};
    let row = |n: u8, what, hidden| {
        let marks = app_core::notebook_store::Marks { hidden, ..Default::default() };
        NoteRow { txid: [n; 32], place: Place::Waiting, what, sender: Sender::Myself, not_sure: None, marks }
    };
    let private = |closed| What::Private { password: false, closed };
    let mut rows = vec![
        row(1, private(Some(Closed::NotYet)), false), row(2, private(Some(Closed::NotYet)), true), row(3, private(None), true),
        row(4, What::Card, false), row(5, What::Public { text: SECRET.into(), trailer: None }, false),
    ];
    let others = [Closed::Locked, Closed::PasswordNeeded, Closed::NoPairKeyYet, Closed::Damaged, Closed::NotForUs];
    rows.extend(others.into_iter().zip(6..).map(|(why, n)| row(n, private(Some(why)), false)));
    assert_eq!(tried(&rows), [3, 6, 7, 8, 9, 10].map(|n| [n; 32]).into());
}

/// When a refresh is followed by another one, and when not.
#[test]
fn a_refresh_is_followed_only_while_it_gets_further() {
    let mut c = found();
    // Nothing that is started here ends by itself.
    let free = c.takes_the_lane();
    let id = c.app.st.keys.nbk.open.as_ref().unwrap().0.id;
    let one = Job::One { number: 0, whole: false };
    let facts = |c: &Case, tried: &[u8], status| {
        let mut facts = c.app.st.keys.nbk.rows[&0].facts.clone();
        facts.tried = Some(tried.iter().map(|n| [*n; 32]).collect());
        (facts.page.unfinished, facts.page.status) = (true, status);
        Box::new(facts)
    };
    let ends = |c: &mut Case, news: News| {
        c.app.st.notebooks_said(id, news);
        c.app.effects();
        c.app.st.notebooks_said(id, News::Ended(one, None));
        c.app.effects();
        c.looks_now()
    };
    let good = NbkStatus::UpToDate;
    let news = facts(&c, &[1], good);
    c.app.st.notebooks_said(id, News::Seen(news));
    c.app.st.keys.nbk.busy.insert(Job::List);
    c.app.effects();
    assert!(!c.looks_now(), "not beside another search");
    c.app.st.notebooks_said(id, News::Ended(Job::List, None));
    c.app.st.keys.nbk.waiting.insert(Job::List, 1);
    c.app.effects();
    assert!(!c.looks_now(), "nor while one waits for the node");
    c.app.st.keys.nbk.waiting.clear();
    c.app.effects();
    assert!(c.looks_now());

    let news = facts(&c, &[1, 2], NbkStatus::NeedsOwner);
    assert!(ends(&mut c, News::Seen(news)), "it got to one more");
    let news = facts(&c, &[2], good);
    assert!(!ends(&mut c, News::Seen(news)), "it got no further");
    c.app.effects();
    assert!(!c.looks_now());

    // The owner starts it again.
    c.app.tap(NbkAction::Refresh);
    let news = facts(&c, &[2, 3], good);
    assert!(ends(&mut c, News::Seen(news)));
    assert!(!ends(&mut c, News::Failed(0, NbkStatus::ServerUnreachable { own_node: false })), "an error");
    assert!(c.page().unfinished);
    c.app.tap(NbkAction::Refresh);
    let news = facts(&c, &[3, 4], NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused });
    assert!(!ends(&mut c, News::Seen(news)), "the disk refused");

    // The page is left while it runs: only when it is open again.
    c.app.tap(NbkAction::Refresh);
    c.app.tap(UiAction::NavBack);
    let news = facts(&c, &[4, 5], good);
    assert!(!ends(&mut c, News::Seen(news)), "the page was left");
    c.app.tap(NbkAction::Open(0));
    assert!(c.looks_now());
    // A lock ends it, and the unlock asks no server.
    c.leaves();
    assert!(!c.looks_now());
    c.comes_back();
    c.unlocks();
    assert_eq!((c.looks_now(), c.page().unfinished), (false, false), "nothing was asked, so nothing is left over");
    free.store(true, Ordering::SeqCst);
}

/// A server that shows new notes for ever: every refresh gets further. Only the owner starts the count again.
#[test]
fn only_so_many_refreshes_follow_by_themselves() {
    let mut c = found();
    let free = c.takes_the_lane();
    let mut n = 0u32;
    // The refresh that runs, or none, ends with one more note.
    let gets_one_more = |c: &mut Case, n: &mut u32| {
        *n += 1;
        let id = c.app.st.keys.nbk.open.as_ref().unwrap().0.id;
        let mut facts = c.app.st.keys.nbk.rows[&0].facts.clone();
        let mut txid = [0; 32];
        txid[..4].copy_from_slice(&n.to_le_bytes());
        facts.tried = Some([txid].into());
        (facts.page.unfinished, facts.page.status) = (true, NbkStatus::UpToDate);
        c.app.st.notebooks_said(id, News::Seen(Box::new(facts)));
        for whole in [true, false] {
            c.app.st.notebooks_said(id, News::Ended(Job::One { number: 0, whole }, None));
        }
        c.app.effects();
        c.looks_now()
    };
    let follow = |c: &mut Case, n: &mut u32| (0..=2 * GOES_ON).take_while(|_| gets_one_more(c, n)).count() as u32;
    assert_eq!(follow(&mut c, &mut n), GOES_ON);
    for _ in 0..3 {
        assert_eq!(follow(&mut c, &mut n), 0);
    }
    // Neither what the client sends by itself, nor another page, nor a lock.
    c.app.tap(NbkAction::RefreshList);
    c.app.tap(NbkAction::AddBitcoin);
    c.app.tap(UiAction::NavBack);
    assert_eq!((c.app.st.view.ui.screen, follow(&mut c, &mut n)), (Route::NbkNotebook, 0));
    c.leaves();
    c.comes_back();
    c.unlocks();
    assert_eq!(follow(&mut c, &mut n), 0);
    for of_the_owner in [NbkAction::Refresh, NbkAction::SearchAgain(0)] {
        c.app.tap(of_the_owner);
        assert_eq!(follow(&mut c, &mut n), GOES_ON);
        assert_eq!(follow(&mut c, &mut n), 0);
    }
    c.app.tap(UiAction::NavBack);
    c.app.tap(NbkAction::Open(0));
    assert!(c.looks_now(), "what was left is gone on with");
    assert_eq!(follow(&mut c, &mut n), GOES_ON - 1);
    free.store(true, Ordering::SeqCst);
}

/// The views of a page say it by the server that is set.
#[test]
fn a_page_names_the_owners_node() {
    let (mut c, _node) = loading_node();
    let facts = Facts::default();
    c.app.st.keys.nbk.rows.insert(0, Row { facts, looking: None, goes_on: false });
    let page = &mut c.app.st.keys.nbk.rows.get_mut(&0).unwrap().facts.page;
    page.waits_for = vec![text::waits_for(NbkWhy::ServerProofWrong, NbkStops::Everything)];
    page.set_notes(vec![NbkNote::sent_by(NbkFrom::Unknown, Some(NbkNotSure::ChainEnded), NbkByYou::Nothing)]);
    c.app.st.keys.nbk.list = NbkStatus::ServerUnreachable { own_node: true };
    c.app.tap(NbkAction::Open(0));
    assert_eq!(c.page().waits_for[0].notice.title, "Your node’s answers do not fit together");
    assert_eq!(c.page().notes[0].row_detail, "Your node shows this notebook as closed.");
    assert_eq!(c.list().new_text, "Your node does not answer, so it is not known which notebooks are used.");
    // The same server for every page, and also when another one is set while it is locked.
    let same = |c: &Case, own| {
        let set = c.app.st.base_url().is_some_and(|url| core_node_key(&url).is_some());
        assert_eq!((set, c.app.st.keys.nbk.own_node()), (own, own));
    };
    same(&c, true);
    c.leaves();
    same(&c, true);
    c.app.st.node_urls.insert("regtest".into(), c.server.url.clone());
    c.step();
    same(&c, false);
}

/// The pages of writing, cards, contacts, a note and closing, from a fixture: all that the shell
/// does not fill by itself.
fn fill_pages(to: &mut Views, name: &str) {
    let from = crate::fixture(name).unwrap();
    // Not here: `nbk_list` and `nbk` (painted), `nbk_add_bitcoin` (no name, nothing typed) and
    // `nbk_phrase` (the same text for everybody).
    (to.nbk_write, to.nbk_review, to.nbk_sent, to.nbk_faster) = (from.nbk_write, from.nbk_review, from.nbk_sent, from.nbk_faster);
    (to.nbk_own_card, to.nbk_record_card, to.nbk_card_settings) = (from.nbk_own_card, from.nbk_record_card, from.nbk_card_settings);
    (to.nbk_contacts, to.nbk_add_contact) = (from.nbk_contacts, from.nbk_add_contact);
    (to.nbk_contact, to.nbk_compare, to.nbk_note_page) = (from.nbk_contact, from.nbk_compare, from.nbk_note_page);
    (to.nbk_close, to.nbk_step_review) = (from.nbk_close, from.nbk_step_review);
    (to.nbk_bitcoin, to.nbk_received_sats) = (from.nbk_bitcoin, from.nbk_received_sats);
}

/// What was typed, and every text with the name of a person or of a card in it.
fn names_and_typed(v: &Views) -> Vec<String> {
    let typed = [
        &v.nbk_write.text, &v.nbk_write.password, &v.nbk_record_card.card_name, &v.nbk_add_contact.card_text,
        &v.nbk_add_contact.contact_name, &v.nbk_contact.name, &v.nbk_note_page.password, &v.nbk_close.address,
        &v.nbk_own_card.link, &v.nbk_review.text, &v.nbk_step_review.review.text,
    ];
    let mut out: Vec<String> = typed.iter().filter(|t| !t.is_empty()).map(|t| t.as_str().to_string()).collect();
    let mut v = v.clone();
    // Names of notebooks, which a lock leaves, and the locked notebook itself.
    (v.nbk, v.nbk_list) = Default::default();
    for name in [&mut v.nbk_own_card.name, &mut v.nbk_record_card.name, &mut v.nbk_close.name, &mut v.nbk_note_page.name, &mut v.nbk_write.name] {
        name.clear();
    }
    for name in [&mut v.nbk_sent.name, &mut v.nbk_card_settings.name, &mut v.nbk_received_sats.name] {
        name.clear();
    }
    v.nbk_bitcoin.rows.iter_mut().for_each(|row| row.name.clear());
    let said = nbk_strings::Strings::of(&v);
    let people = ["Ana", "Ben", "Mia", "Noor", "Olga", "Alexandrina"];
    out.extend(said.rest.into_iter().chain(said.names).filter(|t| people.iter().any(|p| t.contains(p))));
    out.extend([&v.nbk_own_card.words, &v.nbk_add_contact.words, &v.nbk_compare.words].into_iter().flat_map(|w| w.words.clone()));
    out
}

/// The duty of the contracts of writing and of cards, on the way of the driver: at the lock, and
/// for whatever comes back after it.
#[test]
fn a_lock_leaves_no_name_and_nothing_typed_on_any_page() {
    let fixtures: Vec<_> = crate::fixture_names().iter().filter(|n| n.starts_with("nbk-")).collect();
    let mut c = opened();
    let mut full = 0;
    fill_pages(&mut c.app.st.view, "nbk-write-password");
    c.app.effects();
    assert_eq!(c.app.st.view.nbk_write.fields, NbkFields::Typing, "while it is unlocked nothing is taken away");
    assert!(!names_and_typed(&c.app.st.view).is_empty());
    c.leaves();
    assert_eq!(names_and_typed(&c.app.st.view), Vec::<String>::new());
    c.comes_back(); // and is still locked: only the publish itself looks after the pages now
    assert!(!c.app.st.has_material() && !c.app.st.keys.material.is_away());
    for name in fixtures {
        fill_pages(&mut c.app.st.view, name);
        let public = c.app.st.view.nbk_note_page.note.kind == NbkKind::Public;
        full += usize::from(!names_and_typed(&c.app.st.view).is_empty());
        c.app.effects();
        let v = &c.app.st.view;
        let mut rest = v.clone();
        if public {
            assert!(v.nbk_note_page.pick.is_empty() && v.nbk_note_page.about == NbkAboutSender::default(), "{name}");
            (*rest.nbk_note_page).note = NbkNote::default(); // who sent a public note stays
            for said in [&mut rest.nbk_note_page.sender_title, &mut rest.nbk_note_page.sender_text] {
                said.clear();
            }
        }
        assert_eq!(names_and_typed(&rest), Vec::<String>::new(), "{name}");
        let fields = [v.nbk_write.fields, v.nbk_record_card.fields, v.nbk_add_contact.fields, v.nbk_contact.fields, v.nbk_note_page.fields, v.nbk_close.fields];
        assert_eq!(fields, [NbkFields::Clear; 6], "{name}");
        assert!(!v.nbk_write.can_review && !v.nbk_review.can_send && !v.nbk_step_review.can_send && !v.nbk_own_card.can_share, "{name}");
        assert_eq!(v.nbk_card_settings.question.ask, NbkCardAsk::Nothing, "{name}");
    }
    assert!(full > 100, "{full}");
}

/// Gone and back before the shell has published once: the pages were locked all the same, also when
/// the seed stayed in memory because the key store was not shown to have it.
#[test]
fn a_short_leave_locks_the_pages_too() {
    for saved in [true, false] {
        let mut c = opened();
        fill_pages(&mut c.app.st.view, "nbk-write-password");
        let alive = Arc::new(AtomicBool::new(true));
        crate::app::away::leave(&c.app.st.keys.material, &c.app.st.poster, &alive, LONG, move |_, _| Ok(saved));
        c.app.st.keys.material.come_back();
        c.step();
        assert_eq!(c.app.st.has_material(), !saved);
        assert_eq!((c.app.st.view.nbk_write.fields, names_and_typed(&c.app.st.view)), (NbkFields::Clear, vec![]), "saved={saved}");
    }
}

/// They are about a notebook of the network that was left.
#[test]
fn another_network_empties_the_pages() {
    for name in ["nbk-write-password", "nbk-own-card", "nbk-contacts", "nbk-contact", "nbk-compare", "nbk-note-page", "nbk-close-address", "nbk-faster"] {
        let mut c = opened();
        fill_pages(&mut c.app.st.view, name);
        c.app.tap(SettingsAction::SetNetwork("signet".into()));
        let v = &mut c.app.st.view;
        assert_ne!(v.nbk_list.status, NbkStatus::UpToDate);
        let mut empty = v.clone();
        (empty.nbk_write, empty.nbk_review, empty.nbk_sent, empty.nbk_faster) = Default::default();
        (empty.nbk_own_card, empty.nbk_record_card, empty.nbk_card_settings) = Default::default();
        (empty.nbk_contacts, empty.nbk_add_contact, empty.nbk_contact, empty.nbk_compare) = Default::default();
        (empty.nbk_note_page, empty.nbk_close, empty.nbk_step_review) = Default::default();
        empty.nbk_received_sats = Default::default();
        // That page says why it has no sum.
        assert!(v.nbk_bitcoin.rows.is_empty() && v.nbk_bitcoin.total.is_none() && v.nbk_bitcoin.empty_text.is_empty(), "{name}");
        assert!(*v == empty, "{name}");
    }
}

// --- two jobs ---

#[test]
fn the_same_job_runs_once_and_one_before_the_opening_waits() {
    let mut c = case(true);
    c.server.opens(false);
    c.app.effects();
    c.app.tap(NbkAction::RefreshList); // the files are not read yet
    assert_eq!(c.app.st.keys.nbk.wanted.len(), 1);
    c.until("a question", |c| c.server.asked() > 0);
    c.app.tap(NbkAction::RefreshList);
    assert_eq!(c.app.st.keys.nbk.busy.len(), 1);
    c.server.opens(true);
    c.until("done", |c| c.list().status == NbkStatus::UpToDate);
    c.quiet();
    let asked = c.server.asked.lock().unwrap().clone();
    // The scan of the restore, and not a second one.
    let paid = format!("/address/{}", paid_address().address);
    assert_eq!(asked.iter().filter(|path| **path == paid).count(), 1, "{}", asked.len());
}

// --- the server ---

#[test]
fn a_server_that_fails_keeps_what_is_known_and_is_said() {
    let mut c = found();
    c.server.broken.store(true, Ordering::SeqCst);
    c.app.tap(NbkAction::RefreshList);
    let stopped = NbkStatus::SearchStopped { own_node: false };
    c.until("the end", |c| c.list().status == stopped);
    assert_eq!((c.list().rows[0].status, c.list().rows[0].sats, c.page().sats), (stopped, Some(24_300), Some(24_300)));
    c.server.broken.store(false, Ordering::SeqCst);
    c.app.tap(NbkAction::SearchAgain(0));
    c.until("found again", |c| c.page().status == NbkStatus::UpToDate);
}

/// The owner's node, which has not read its mempool.
fn loading_node() -> (Case, mock_rpc::MockRpcServer) {
    use mock_rpc::MockResponse;
    let node = mock_rpc::MockRpcServer::start();
    node.set("getnetworkinfo", MockResponse::Ok(serde_json::json!({"version": 280_000})));
    node.set("createwallet", MockResponse::Ok(serde_json::json!({})));
    node.set("getmempoolinfo", MockResponse::Ok(serde_json::json!({"loaded": false})));
    let mut c = case(true);
    c.app.st.node_urls.insert("regtest".into(), node.base_url());
    c.until("the files are read", |c| c.list().status == NbkStatus::NotAsked);
    (c, node)
}

#[test]
fn a_node_says_whether_it_searches_by_now() {
    use mock_rpc::MockResponse;
    let node = mock_rpc::MockRpcServer::start();
    node.set("getblockchaininfo", MockResponse::Ok(serde_json::json!({"blocks": 110})));
    node.set("getindexinfo", MockResponse::Ok(serde_json::json!({})));
    let net = open_client(&node.base_url(), Network::Regtest, None).unwrap();
    assert!(node_searches(&net), "no answer about the wallet");
    for (scanning, searches) in [(serde_json::json!({"duration": 5, "progress": 0.5}), true), (false.into(), false)] {
        node.set("getwalletinfo", MockResponse::Ok(serde_json::json!({"scanning": scanning})));
        assert_eq!(node_searches(&net), searches);
    }
    let esplora = Server::start();
    assert!(!node_searches(&open_client(&esplora.url, Network::Regtest, None).unwrap()));
}

/// One version that is not shown to be gone for another reason, as one that was found, and an index
/// would help nothing.
#[test]
fn an_index_is_named_only_where_it_is_all_that_lacks() {
    let of = |ids: &[u8]| ids.iter().map(|id| [*id; 32]).collect::<BTreeSet<_>>();
    let mut not_there = NotThere { sent: of(&[1]), cannot_say: of(&[2]), no_index: Some(NoIndex::Missing), ..NotThere::default() };
    for (versions, named) in [(&[1][..], false), (&[2], true), (&[1, 2], true), (&[3], false), (&[2, 3], false), (&[1, 3], false)] {
        assert_eq!(not_there.no_give_up(&of(versions)).is_some(), named, "{versions:?}");
    }
    not_there.no_index = None;
    assert_eq!(not_there.no_give_up(&of(&[2])), None);
}

#[test]
fn a_node_says_why_it_cannot_say_that_something_is_gone() {
    use mock_rpc::MockResponse;
    let node = mock_rpc::MockRpcServer::start();
    let net = open_client(&node.base_url(), Network::Regtest, None).unwrap();
    assert_eq!(no_index(&net), None, "no answer");
    for (info, why) in [
        (serde_json::json!({}), Some(NoIndex::Missing)),
        (serde_json::json!({"txindex": {"synced": false, "best_block_height": 5}}), Some(NoIndex::Unfinished)),
        (serde_json::json!({"txindex": {"synced": true, "best_block_height": 110}}), None),
    ] {
        node.set("getindexinfo", MockResponse::Ok(info.clone()));
        assert_eq!(no_index(&net), why, "{info}");
    }
    let esplora = Server::start();
    assert_eq!(no_index(&open_client(&esplora.url, Network::Regtest, None).unwrap()), None);
}

/// A node that knows of blocks which it does not have, or does not say so, shows nothing as absent.
#[test]
fn a_node_says_how_long_its_chain_is_only_if_it_has_all_blocks() {
    use mock_rpc::MockResponse;
    let node = mock_rpc::MockRpcServer::start();
    let net = open_client(&node.base_url(), Network::Regtest, None).unwrap();
    assert_eq!(complete_height(&net), None, "no answer");
    for (info, height) in [
        (serde_json::json!({"blocks": 110, "headers": 110, "initialblockdownload": false}), Some(110)),
        (serde_json::json!({"blocks": 110, "headers": 111, "initialblockdownload": false}), None),
        (serde_json::json!({"blocks": 110, "headers": 110, "initialblockdownload": true}), None),
        (serde_json::json!({"blocks": 110, "headers": 110}), None),
        (serde_json::json!({"blocks": 110, "initialblockdownload": false}), None),
        (serde_json::json!({"initialblockdownload": false}), None),
    ] {
        node.set("getblockchaininfo", MockResponse::Ok(info.clone()));
        assert_eq!(complete_height(&net), height, "{info}");
    }
    let esplora = Server::start();
    let net = open_client(&esplora.url, Network::Regtest, None).unwrap();
    assert_eq!(complete_height(&net), Some(110));
    esplora.broken.store(true, Ordering::SeqCst);
    assert_eq!(complete_height(&net), None);
}

/// It can search for hours. The job comes back by itself, and between two questions the lane is
/// free for the other scans and nothing but the open notebooks has the keys.
#[test]
fn a_node_that_still_searches_does_not_keep_the_lane() {
    let (mut c, node) = loading_node();
    let asked = || node.call_count("getmempoolinfo");
    let searching = NbkStatus::Searching { first: true, own_node: true };
    c.app.tap(NbkAction::RefreshList);
    c.until("asked again by itself", |c| {
        assert_eq!(c.list().status, searching);
        asked() > 2
    });
    c.quiet();
    assert_eq!(c.list().status, searching);
    // A tap starts it now, and not twice from then on.
    for _ in 0..5 {
        c.app.tap(NbkAction::RefreshList);
        assert!(c.app.st.keys.nbk.busy.contains(&Job::List), "a tap does not wait");
        c.until("it waits", |c| c.app.st.keys.nbk.busy.is_empty());
    }
    let id = c.app.st.keys.nbk.open.as_ref().unwrap().0.id;
    let wait = c.app.st.keys.nbk.waiting[&Job::List];
    c.app.st.notebooks_said(id, News::AskAgain(Job::List, wait - 1));
    assert!(c.app.st.keys.nbk.busy.is_empty(), "an earlier wait starts it too");

    let open = Arc::downgrade(&c.app.st.keys.nbk.open.as_ref().unwrap().0);
    c.leaves();
    assert!(open.upgrade().is_none(), "the wait keeps the keys");
    c.quiet();
    let before = asked();
    std::thread::sleep(ASK_AGAIN * 4);
    c.quiet();
    assert_eq!(asked(), before, "asked after the lock");
    c.comes_back();
    c.unlocks();
    assert_eq!(c.list().status, NbkStatus::NotAsked, "the wish ended with the lock");
}

/// The wait ends with what the node says then.
#[test]
fn a_node_that_is_done_ends_the_wait() {
    let (mut c, node) = loading_node();
    c.app.tap(NbkAction::RefreshList);
    c.until("it waits", |c| !c.app.st.keys.nbk.waiting.is_empty());
    node.set("getnetworkinfo", mock_rpc::MockResponse::Ok(serde_json::json!({"version": 200_000})));
    let too_old = NbkStatus::NodeCannot { why: NbkNodeCannot::TooOld };
    c.until("the end", |c| c.list().status == too_old);
    assert!(c.app.st.keys.nbk.waiting.is_empty() && c.app.st.keys.nbk.busy.is_empty());
}

#[test]
fn what_a_node_says_before_a_scan() {
    let cell = SeedCell::default();
    cell.set(PHRASE.to_string().into(), SeedOrigin::KeyStore);
    let about = About { phrase: "73c5da0a".into(), network: Network::Regtest };
    let open = Open::new(about, poster(), cell.downgrade(), crate::app::test_dir::test_dir("nbk-tests"), Arc::new(TestHost::new()), Default::default(), Default::default());
    let net = open_client("http://127.0.0.1:1", Network::Regtest, None).unwrap();
    fn node<'a>(net: &'a ChainClient<AnyTransport>, watch: &'a dyn Fn(&[&Notebook]) -> Result<(), NotWatched>) -> super::super::nbk_work::Server<'a> {
        super::super::nbk_work::Server { net, watch, searches: &|| false, searched_whole: &|_| Ok(true), no_index: &|| None, height: &|| None, own_node: true, chosen: true }
    }
    let of = notebook(3);
    for why in [NotWatched::StillSearching, NotWatched::StillLoading] {
        let why = Mutex::new(Some(why));
        let busy = |_: &[&Notebook]| Err(why.lock().unwrap().take().expect("asked once"));
        let said = open.watched(&node(&net, &busy), &[&of]).unwrap_err();
        assert_eq!(said.status(true), None, "the search goes on");
        assert!(matches!(said, Trouble::NodeBusy(which) if which.len() == 1 && which[0].number() == 3));
    }
    for (why, status) in [
        (NotWatched::NodeTooOld, NbkStatus::NodeCannot { why: NbkNodeCannot::TooOld }),
        (NotWatched::OldBlocksDeleted, NbkStatus::NodeCannot { why: NbkNodeCannot::OldBlocksDeleted }),
        (NotWatched::SearchStopped(app_core::Error::Http("x".into())), NbkStatus::SearchStopped { own_node: true }),
        (NotWatched::NoAnswer(app_core::Error::Transport("x".into())), NbkStatus::ServerUnreachable { own_node: true }),
    ] {
        let why = Mutex::new(Some(why));
        let refuses = |_: &[&Notebook]| Err(why.lock().unwrap().take().expect("asked once"));
        assert_eq!(open.watched(&node(&net, &refuses), &[]).unwrap_err().status(true), Some(status));
    }
    let nobody = |_: &[&Notebook]| panic!("asked after the end");
    cell.leave();
    assert!(matches!(open.watched(&node(&net, &nobody), &[]), Err(Trouble::Over)));
    cell.come_back();
    open.close();
    assert!(matches!(open.watched(&node(&net, &nobody), &[]), Err(Trouble::Over)));
}

/// So the notebooks that it is done with are not scanned again at each question.
#[test]
fn a_search_that_waited_asks_first_for_what_it_waited_for() {
    let mut c = found();
    let open = c.app.st.keys.nbk.open.as_ref().unwrap().0.clone();
    let net = open_client(&c.server.url, Network::Regtest, None).unwrap();
    let asked = Mutex::new(Vec::new());
    let watch = |notebooks: &[&Notebook]| {
        let numbers: Vec<u32> = notebooks.iter().map(|notebook| notebook.number()).collect();
        asked.lock().unwrap().push(numbers.clone());
        if numbers.contains(&1) { Err(NotWatched::StillSearching) } else { Ok(()) }
    };
    let server = super::super::nbk_work::Server { net: &net, watch: &watch, searches: &|| false, searched_whole: &|_| Ok(true), no_index: &|| None, height: &|| None, own_node: true, chosen: true };
    for seen in [vec![vec![], vec![0], vec![1, 2]], vec![vec![1, 2]]] {
        let mut end = End { poster: c.app.st.poster.clone(), id: open.id, job: Job::List, list: None, waits: false };
        open.run(&server, &mut end);
        assert!(end.waits && end.list.is_none());
        assert_eq!(std::mem::take(&mut *asked.lock().unwrap()), seen);
    }
    c.step();
}

// --- what a server can bring about ---

/// Searches add only so many, however often the list is shown and also after a restart. Then only
/// the owner's own wish goes on, and for as many again.
#[test]
fn searches_add_only_so_many_notebooks_until_the_owner_asks_for_more() {
    let mut c = opened();
    let most = NEW_ONES as usize;
    (0..2 * NEW_ONES + 1).for_each(|number| c.server.has(payment(number), Some(100)));
    c.app.tap(NbkAction::LookFurther);
    assert!(c.app.st.keys.nbk.busy.is_empty(), "nothing stopped yet");
    let stopped = |c: &Case, there| {
        assert_eq!((c.list().rows.len(), c.list().status), (there, NbkStatus::SearchStopped { own_node: false }));
        assert_eq!((c.list().notice.way_out, c.list().notice.button.as_str()), (NbkWayOut::LookFurther, "Look for more"));
        assert_eq!(c.list().new_notebook, NbkNew::Refused { why: NbkWhyNoNew::SearchStopped });
    };
    for _ in 0..3 {
        c.looks(NbkAction::RefreshList);
        stopped(&c, most);
    }
    c.leaves();
    c.comes_back();
    c.unlocks();
    c.app.tap(NbkAction::LookFurther);
    assert!(c.app.st.keys.nbk.busy.is_empty(), "nothing is said to be there");
    c.looks(NbkAction::RefreshList);
    stopped(&c, most);
    c.looks(NbkAction::LookFurther);
    stopped(&c, 2 * most);
    c.looks(NbkAction::RefreshList);
    stopped(&c, 2 * most);
    c.looks(NbkAction::LookFurther);
    assert_eq!((c.list().rows.len(), c.list().status), (2 * most + 1, NbkStatus::UpToDate));
    assert!(c.list().notice.way_out == NbkWayOut::Nothing && c.list().new_notebook == NbkNew::Ready);
}

/// Another server that makes up as many: the count is of the notebooks, not of one server.
#[test]
fn another_server_does_not_start_the_count_again() {
    let mut c = opened();
    let next = Server::start();
    for server in [&c.server, &next] {
        (0..2 * NEW_ONES + 1).for_each(|number| server.has(payment(number), Some(100)));
    }
    c.looks(NbkAction::RefreshList);
    let stopped = (NEW_ONES as usize, NbkStatus::SearchStopped { own_node: false });
    assert_eq!((c.list().rows.len(), c.list().status), stopped);
    for url in [&next.url.clone(), &c.server.url.clone()] {
        c.app.st.node_urls.insert("regtest".into(), url.clone());
        c.until("open again", |c| c.list().status == NbkStatus::NotAsked);
        let before = c.server.asked() + next.asked();
        for _ in 0..2 {
            c.looks(NbkAction::RefreshList);
            assert_eq!((c.list().rows.len(), c.list().status), stopped);
        }
        assert!(c.server.asked() + next.asked() > before);
    }
    c.looks(NbkAction::LookFurther);
    assert_eq!(c.list().rows.len(), 2 * NEW_ONES as usize, "the owner's wish");
}

/// The owner's node still searches when the owner asks for more. The job comes back by itself, and
/// that is no new wish: the count goes on.
#[test]
fn a_wait_does_not_start_the_count_again() {
    let mut c = opened();
    (0..4 * NEW_ONES).for_each(|number| c.server.has(payment(number), Some(100)));
    c.looks(NbkAction::RefreshList);
    let open = c.app.st.keys.nbk.open.as_ref().unwrap().0.clone();
    let net = open_client(&c.server.url, Network::Regtest, None).unwrap();
    let watch = |of: &[&Notebook]| match of.iter().any(|n| n.number() == NEW_ONES) {
        true => Err(NotWatched::StillSearching),
        false => Ok(()),
    };
    let server = super::super::nbk_work::Server { net: &net, watch: &watch, searches: &|| false, searched_whole: &|_| Ok(true), no_index: &|| None, height: &|| None, own_node: true, chosen: true };
    let mut end = End { poster: c.app.st.poster.clone(), id: open.id, job: Job::Further, list: None, waits: false };
    open.run(&server, &mut end);
    assert!(end.waits);
    drop((end, open));
    c.step();
    let nbk = &c.app.st.keys.nbk;
    assert!(!nbk.waiting.contains_key(&Job::Further) && !nbk.busy.contains(&Job::Further));
    c.until("it came back", |c| c.list().rows.len() == 2 * NEW_ONES as usize && c.app.st.keys.nbk.busy.is_empty());
    c.looks(NbkAction::RefreshList);
    assert_eq!(c.list().rows.len(), 2 * NEW_ONES as usize);
}

/// What only waits costs its sender nothing. It is shown, and the search does not go on for it.
#[test]
fn a_payment_that_waits_does_not_lead_to_the_next_notebook() {
    let mut c = opened();
    for (number, height) in [(1, None), (2, None), (3, Some(100))] {
        c.server.has(payment(number), height);
    }
    c.looks(NbkAction::RefreshList);
    let numbers = |c: &Case| c.rows().into_iter().map(|(number, _)| number).collect::<Vec<_>>();
    assert_eq!((numbers(&c), c.list().status), (vec![0, 1, 2], NbkStatus::UpToDate));
    assert_eq!(c.list().rows[1].sats, Some(24_300));
    c.server.has(payment(1), Some(101));
    c.looks(NbkAction::RefreshList);
    assert_eq!((numbers(&c), c.list().status), (vec![0, 1, 2, 3], NbkStatus::UpToDate));
}

/// One notebook that the engine cannot restore says so, and the others are looked at.
#[test]
fn a_notebook_without_an_answer_does_not_stop_the_others() {
    let mut c = opened();
    let mut unsigned = own_note(&c.server);
    unsigned.input[0].witness.clear();
    c.server.has(unsigned, Some(101));
    let (stopped, good) = (NbkStatus::SearchStopped { own_node: false }, NbkStatus::UpToDate);
    c.looks(NbkAction::RefreshList);
    assert_eq!((c.rows(), c.list().status), (vec![(0, stopped)], good));
    c.server.has(payment(1), Some(102));
    c.looks(NbkAction::RefreshList);
    assert_eq!((c.rows(), c.list().status), (vec![(0, stopped), (1, good)], good));
}

// --- the disk ---

#[test]
fn a_book_that_cannot_be_read_is_set_aside_and_searched_again() {
    let mut c = found();
    c.leaves();
    let book = c.path("nbk-book");
    std::fs::write(&book, "{").unwrap();
    c.comes_back();
    c.unlocks();
    let aside = NbkStatus::NotReadable { why: NbkNotReadable::FileSetAside };
    assert_eq!((c.list().rows[0].status, c.page().status), (aside, aside));
    assert!(c.files().keys().any(|n| n.starts_with("nbk-book") && n.contains("aside")));
    c.app.tap(NbkAction::Refresh);
    c.until("restored", |c| c.page().status == NbkStatus::UpToDate);
    assert!(book.exists());
    assert_eq!(c.page().sats, Some(24_300));
}

/// The list of a newer version of the app stops everything; its scan is only not used.
#[test]
fn a_file_of_a_newer_app_is_never_written() {
    const NEWER: &str = r#"{"version":99}"#;
    let mut c = found();
    c.leaves();
    let (scan, list) = (c.path("nbk-scan"), c.app.st.data_dir.join("nbk-index-regtest-73c5da0a.json"));
    std::fs::write(&scan, NEWER).unwrap();
    c.comes_back();
    c.unlocks();
    c.app.tap(NbkAction::Refresh);
    c.until("looked at", |c| c.page().status == NbkStatus::UpToDate);
    assert_eq!(std::fs::read_to_string(&scan).unwrap(), NEWER);

    c.leaves();
    std::fs::write(&list, NEWER).unwrap();
    let (asked, files) = (c.server.asked(), c.files());
    c.comes_back();
    c.app.tap(NbkAction::Unlock);
    c.app.answer(key(PHRASE));
    let newer = NbkStatus::NotReadable { why: NbkNotReadable::NewerApp };
    c.until("read", |c| c.list().status == newer);
    for a in [NbkAction::Refresh, NbkAction::SearchAgain(0), NbkAction::RefreshList] {
        c.app.tap(a);
        c.quiet();
        c.until("read again", |c| c.list().status == newer);
        assert_eq!((c.page().status, c.server.asked(), c.files() == files), (newer, asked, true));
    }
}

/// Somebody else wrote a file meanwhile. It is read again and the work goes on; before, nothing
/// could be written until the next unlock.
#[test]
fn a_file_that_was_changed_is_read_again() {
    let mut c = found();
    let (book, scan) = (c.path("nbk-book"), c.path("nbk-scan"));
    let old = std::fs::read(&book).unwrap();
    c.server.has(own_note(&c.server), Some(101));
    c.looks(NbkAction::Refresh);
    assert_ne!(std::fs::read(&book).unwrap(), old);
    // An older book of the same notebook is a good one.
    std::fs::write(&book, &old).unwrap();
    c.looks(NbkAction::Refresh);
    assert_eq!(c.page().status, NbkStatus::UpToDate, "{:?}", c.page().waits_for);
    assert_ne!(std::fs::read(&book).unwrap(), old);

    let mut same = std::fs::read(&scan).unwrap();
    same.push(b' ');
    std::fs::write(&scan, &same).unwrap();
    c.looks(NbkAction::Refresh);
    assert_eq!(c.page().status, NbkStatus::UpToDate, "{:?}", c.page().waits_for);
    assert_ne!(std::fs::read(&scan).unwrap(), same);

    std::fs::remove_file(&book).unwrap();
    c.looks(NbkAction::Refresh);
    assert_eq!((c.page().status, c.page().sats), (NbkStatus::UpToDate, c.list().rows[0].sats));
    assert!(book.exists());
}

/// The list too: what the other one wrote stays, and a deleted one is not made again.
#[test]
fn a_list_that_was_changed_is_read_again() {
    const LIST: &str = "nbk-index-regtest-73c5da0a.json";
    let mut c = found();
    let theirs = String::from_utf8(c.files()[LIST].clone()).unwrap().replace("Notebook 1", "Diary");
    let list = c.app.st.data_dir.join(LIST);
    std::fs::write(&list, &theirs).unwrap();
    c.server.has(payment(1), Some(100));
    c.looks(NbkAction::RefreshList);
    assert_eq!((c.list().rows.len(), c.list().status), (2, NbkStatus::UpToDate));
    let ours = std::fs::read_to_string(&list).unwrap();
    assert!(ours.contains("Diary") && ours.contains("Notebook 2"), "{ours}");

    std::fs::remove_file(&list).unwrap();
    c.server.has(payment(2), Some(100));
    c.looks(NbkAction::RefreshList);
    assert_eq!(c.list().status, NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused });
    assert!(!list.exists());
}

#[cfg(unix)]
#[test]
fn a_save_that_fails_is_shown() {
    use std::os::unix::fs::PermissionsExt;
    let mut c = found();
    let folder = c.app.st.data_dir.join("nbk-local");
    let allow = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    let before = c.files();
    allow(0o555);
    c.app.tap(NbkAction::Refresh);
    let refused = NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused };
    c.until("the job ends", |c| c.app.st.keys.nbk.busy.is_empty());
    allow(0o755);
    assert_eq!((c.page().status, c.list().rows[0].status), (refused, refused));
    assert_eq!(c.page().waits_for.iter().map(|w| (w.why, w.stops)).collect::<Vec<_>>(), [(NbkWhy::DiskRefused, NbkStops::Everything)]);
    assert_eq!((c.page().sats, c.files()), (Some(24_300), before), "seen, and not saved");
    c.app.tap(NbkAction::Refresh);
    c.until("saved", |c| c.page().status == NbkStatus::UpToDate);
}

/// Only the scan cannot be written: the book is saved, and it is said all the same.
#[test]
fn a_scan_that_is_not_saved_is_shown() {
    let mut c = found();
    let mut unfinished = c.path("nbk-scan").into_os_string();
    unfinished.push(".tmp");
    std::fs::create_dir(&unfinished).unwrap();
    c.app.tap(NbkAction::Refresh);
    c.until("the job ends", |c| c.app.st.keys.nbk.busy.is_empty());
    assert_eq!(c.page().status, NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused });
    std::fs::remove_dir(&unfinished).unwrap();
    c.app.tap(NbkAction::Refresh);
    c.until("saved", |c| c.page().status == NbkStatus::UpToDate);
}

/// Refreshes, and says how many addresses the server was asked for.
fn refreshed(c: &mut Case) -> usize {
    let before = c.server.asked();
    c.looks(NbkAction::Refresh);
    assert_eq!(c.page().status, NbkStatus::UpToDate);
    c.server.asked() - before
}

const BOTH: Option<u64> = Some(2 * 24_300);

/// The book has the payment's address as used, and the scan with the payment was never written.
#[test]
fn a_lock_between_the_book_and_the_scan_loses_no_payment() {
    let mut c = found();
    let (book, scan) = (c.path("nbk-book"), c.path("nbk-scan"));
    let quiet = refreshed(&mut c);
    assert_eq!(quiet, 5, "a refresh with nothing new");
    let old = (std::fs::read(&book).unwrap(), std::fs::read(&scan).unwrap());
    c.server.has(payment_to(0, 3), Some(101));
    let stop = AfterBook::stops();
    c.app.tap(NbkAction::Refresh);
    c.until("the book is written", |_| stop.is_there());
    c.leaves();
    drop(stop);
    c.quiet();
    assert_ne!(std::fs::read(&book).unwrap(), old.0);
    assert_eq!(std::fs::read(&scan).unwrap(), old.1);

    c.comes_back();
    c.unlocks();
    refreshed(&mut c);
    assert_eq!(c.page().sats, BOTH);
    assert_eq!(refreshed(&mut c), quiet + 1, "one more used address");
}

#[test]
fn a_scan_that_was_refused_before_a_restart_loses_no_payment() {
    let mut c = found();
    let mut unfinished = c.path("nbk-scan").into_os_string();
    unfinished.push(".tmp");
    std::fs::create_dir(&unfinished).unwrap();
    c.server.has(payment_to(0, 3), Some(101));
    c.looks(NbkAction::Refresh);
    assert_eq!(c.page().status, NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused });
    c.leaves();
    std::fs::remove_dir(&unfinished).unwrap();
    c.comes_back();
    c.unlocks();
    refreshed(&mut c);
    assert_eq!(c.page().sats, BOTH);
}

/// No lock and no restart: somebody else wrote the scan meanwhile, so after the book both files
/// are read again.
#[test]
fn a_scan_that_was_changed_after_the_book_loses_no_payment() {
    let mut c = found();
    let scan = c.path("nbk-scan");
    let mut same = std::fs::read(&scan).unwrap();
    same.push(b' ');
    std::fs::write(&scan, same).unwrap();
    c.server.has(payment_to(0, 3), Some(101));
    refreshed(&mut c);
    assert_eq!(c.page().sats, BOTH);
}

/// A scan newer than its book would let the book give a paid address again after a restart.
#[test]
fn without_the_book_the_scan_is_not_written() {
    let mut c = found();
    let mut unfinished = c.path("nbk-book").into_os_string();
    unfinished.push(".tmp");
    std::fs::create_dir(&unfinished).unwrap();
    let before = c.files();
    c.server.has(payment_to(0, 3), Some(101));
    c.looks(NbkAction::Refresh);
    assert_eq!(c.page().status, NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused });
    assert_eq!(c.page().sats, BOTH, "seen, and not saved");
    let scan = |files: BTreeMap<String, Vec<u8>>| files.into_iter().find(|(name, _)| name.starts_with("nbk-scan"));
    assert!(scan(c.files()) == scan(before));
    std::fs::remove_dir(&unfinished).unwrap();
    refreshed(&mut c);
    assert_eq!(c.page().sats, BOTH);
}

/// Without the mark that keeps the folder out of the backup nothing is written there. The owner
/// asks again, and it goes on.
#[test]
fn without_the_backup_mark_nothing_is_opened() {
    let mut c = case(true);
    c.host.backup_mark_fails.store(true, Ordering::SeqCst);
    c.app.effects();
    let refused = NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused };
    c.until("refused", |c| c.list().status == refused);
    c.app.tap(NbkAction::RefreshList);
    c.until("refused again", |c| c.list().status == refused);
    c.quiet();
    assert_eq!((c.server.asked(), c.files().len()), (0, 1), "the empty folder: {:?}", c.files().keys());
    c.host.backup_mark_fails.store(false, Ordering::SeqCst);
    c.app.tap(NbkAction::RefreshList);
    c.until("found", |c| c.list().status == NbkStatus::UpToDate);
    assert_eq!(c.list().rows.len(), 1);
}

/// Files that a build with the notebooks left go with an erase in one without them.
#[test]
fn an_erase_without_the_flag_deletes_the_files_and_says_what_is_left() {
    let mut c = case(false);
    let dir = c.app.st.data_dir.clone();
    std::fs::create_dir(dir.join("nbk-local")).unwrap();
    for name in ["nbk-index-main-00000000.json.tmp", "nbk-local/nbk-book-main-00000000-0.json", "store-x.json.tmp"] {
        std::fs::write(dir.join(name), "x").unwrap();
    }
    c.erases();
    assert_eq!((c.files().len(), c.app.status()), (0, ""));
    assert!(!dir.join("store-x.json.tmp").exists());
}

#[cfg(unix)]
#[test]
fn an_erase_that_leaves_a_file_says_so() {
    use std::os::unix::fs::PermissionsExt;
    let mut c = found();
    let folder = c.app.st.data_dir.join("nbk-local");
    let allow = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o555);
    c.erases();
    allow(0o755);
    assert!(c.files().keys().any(|name| name.starts_with("nbk-book")));
    assert!(c.app.status().ends_with(crate::copy::NOTEBOOK_FILES_LEFT), "{}", c.app.status());
}

/// Then nobody knows whether there was a file, and the text says no more than that.
#[cfg(unix)]
#[test]
fn an_erase_that_cannot_look_says_that_it_is_not_sure() {
    use std::os::unix::fs::PermissionsExt;
    let mut c = case(false);
    let dir = c.app.st.data_dir.clone();
    let allow = |mode| std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o333);
    c.erases();
    allow(0o755);
    assert_eq!(c.files().len(), 0);
    assert_eq!(c.app.status(), format!("{} {}", crate::copy::NOTE_FILES_LEFT, crate::copy::NOTEBOOK_FILES_LEFT));
    assert!(c.app.status().contains("could not make sure") && c.app.status().contains("may still"));
}

// --- the login of the owner's node ---

/// The worker reads it, when the job runs: nothing at the tap, which is on the shell thread.
#[test]
fn the_login_of_the_node_is_read_by_the_worker() {
    use graffito_platform::keychain;
    use super::super::node_login_tests::{Node, ALICE};
    use super::super::node_url_tests::{Kc, KC};
    let _keys = Kc::start();
    let node = Node::start();
    let mut c = case(true);
    c.app.st.node_urls.insert(KC.into(), node.url());
    c.app.tap(SettingsAction::SetNetwork(KC.into()));
    c.until("the files are read", |c| c.list().status == NbkStatus::NotAsked);
    c.quiet();
    let before = node.got.lock().unwrap().len();
    let free = c.takes_the_lane();
    c.app.tap(NbkAction::RefreshList);
    assert_eq!(c.app.st.keys.nbk.busy.len(), 1);
    // Saved after the tap: only a read that comes later finds it.
    let login = keychain::RpcLogin { user: "alice".into(), pass: "Aaa".to_string().into(), node: core_node_key(&node.url()) };
    keychain::store_rpc_creds(KC, &login).unwrap();
    free.store(true, Ordering::SeqCst);
    c.until("the end", |c| c.app.st.keys.nbk.busy.is_empty());
    let got = node.got.lock().unwrap()[before..].to_vec();
    assert!(!got.is_empty() && got.iter().all(|login| login == ALICE), "{got:?}");
}

// --- whom an own transaction pays ---

#[test]
fn what_comes_back_is_not_shown_as_paid() {
    use app_core::notebook_account::{CHANGE, RECEIVE};
    use app_core::notes_core::note_format::parse::ParsedTx;
    use bitcoin::{Amount, ScriptBuf, TxOut};
    let notebook = notebook(0);
    let own = |chain, index| ScriptBuf::from_bytes(notebook.address(chain, index).unwrap().spk);
    let other = ScriptBuf::from_bytes([&[0, 20][..], &[2; 20]].concat());
    let out = |sats, script_pubkey| TxOut { value: Amount::from_sat(sats), script_pubkey };
    let tx = bitcoin::Transaction {
        version: bitcoin::transaction::Version::TWO,
        lock_time: bitcoin::absolute::LockTime::ZERO,
        input: vec![bitcoin::TxIn::default()],
        output: vec![out(0, ScriptBuf::from_bytes(vec![0x6a, 1, 7])), out(330, other.clone()), out(500, own(RECEIVE, 0)), out(9_000, own(CHANGE, 40))],
    };
    let tx = ParsedTx::parse(&bitcoin::consensus::serialize(&tx)).unwrap();
    let scanned = |script: &[u8]| script == own(RECEIVE, 0).as_bytes();
    // The scan has not come as far as the change.
    let paid = super::super::nbk_facts::paid(&tx, Some(40), &notebook, scanned);
    let address = bitcoin::Address::from_script(&other, bitcoin::Network::Regtest).unwrap().to_string();
    assert_eq!(paid.iter().map(|p| (p.sats, p.line.clone(), p.person.is_none())).collect::<Vec<_>>(), [(330, format!("330 sats to {address}"), true)]);
}
