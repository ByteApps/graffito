//! The new notebooks in the shell, driven by the driver's own steps against a server of the test:
//! a scan that ends after the lock, an erase or another network, files that cannot be read or
//! written, and that nothing at all happens without the flag.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use app_core::bitcoin::{self, hashes::Hash};
use app_core::chain::{AnyTransport, ChainClient, NotWatched};
use app_core::identity::parse_key_material;
use app_core::notes_core::Network;

use super::super::funding_activation_tests::LOCK;
use super::super::nbk_work::Trouble;
use super::super::pending::{take_all, Poster};
use super::super::review_plaintext_tests::funded;
use super::super::seed_cell::{SeedCell, SeedOrigin};
use super::super::unlock_tests::{key, App};
use super::*;
use crate::driver::Ctx;
use crate::{ModalsAction, SettingsAction, TestHost, UiAction};

const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const LONG: Duration = Duration::from_secs(20);

// --- a server ---

/// An Esplora server that knows one payment to notebook 0, in block 100 of 110.
struct Server {
    url: String,
    /// It answers. Without this it holds every question.
    open: Arc<AtomicBool>,
    /// It answers with an error.
    broken: Arc<AtomicBool>,
    asked: Arc<Mutex<Vec<String>>>,
}

/// The first address that "Add bitcoin" gives out.
fn paid_address() -> app_core::funding::DerivedAddr {
    let material = parse_key_material(PHRASE, Network::Regtest).unwrap();
    Notebook::from_key(&material, Network::Regtest, 0).unwrap().address(0, 1).unwrap()
}

impl Server {
    fn start() -> Self {
        let to = paid_address();
        let input = bitcoin::TxIn {
            previous_output: bitcoin::OutPoint { txid: bitcoin::Txid::from_byte_array([9; 32]), vout: 0 },
            witness: bitcoin::Witness::from_slice(&[[1u8; 64]]),
            ..Default::default()
        };
        let output = bitcoin::TxOut { value: bitcoin::Amount::from_sat(24_300), script_pubkey: to.spk.clone().into() };
        let tx = bitcoin::Transaction {
            version: bitcoin::transaction::Version::TWO,
            lock_time: bitcoin::absolute::LockTime::ZERO,
            input: vec![input],
            output: vec![output],
        };
        let (id, raw) = (tx.compute_txid().to_string(), bitcoin::consensus::encode::serialize_hex(&tx));
        let history = serde_json::json!([{
            "txid": id,
            "vin": [{"txid": "09".repeat(32), "vout": 0}],
            "vout": [{"scriptpubkey": hex::encode(&to.spk), "scriptpubkey_address": to.address, "value": 24_300}],
            "status": {"confirmed": true, "block_height": 100},
        }])
        .to_string();
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let (open, broken, asked) = (Arc::new(AtomicBool::new(true)), Arc::<AtomicBool>::default(), Arc::<Mutex<Vec<String>>>::default());
        let (o, b, a) = (open.clone(), broken.clone(), asked.clone());
        let answer = move |path: &str| -> String {
            let paid = path.contains(&to.address);
            match path {
                "/blocks/tip/height" => "110".into(),
                _ if path == format!("/tx/{id}/hex") => raw.clone(),
                _ if path.contains("/txs/chain/") => "[]".into(),
                _ if path.ends_with("/txs") => if paid { history.clone() } else { "[]".into() },
                _ if paid => r#"{"chain_stats":{"tx_count":1,"funded_txo_sum":24300}}"#.into(),
                _ => "{}".into(),
            }
        };
        let answer = Arc::new(answer);
        std::thread::spawn(move || {
            for conn in l.incoming() {
                let Ok(mut c) = conn else { break };
                let (o, b, a, answer) = (o.clone(), b.clone(), a.clone(), answer.clone());
                std::thread::spawn(move || {
                    let mut buf = [0u8; 2048];
                    let n = c.read(&mut buf).unwrap_or(0);
                    let asked = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = asked.split(' ').nth(1).unwrap_or_default();
                    a.lock().unwrap().push(path.into());
                    let until = Instant::now() + LONG;
                    while !o.load(Ordering::SeqCst) && Instant::now() < until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let (code, body) = if b.load(Ordering::SeqCst) { ("500 no", "no".into()) } else { ("200 OK", answer(path)) };
                    let _ = write!(c, "HTTP/1.1 {code}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
                });
            }
        });
        Server { url, open, broken, asked }
    }

    fn opens(&self, yes: bool) {
        self.open.store(yes, Ordering::SeqCst);
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().iter().filter(|path| path.starts_with("/address/")).count()
    }
}

/// A test that failed does not keep its search on the lane that all tests share.
impl Drop for Server {
    fn drop(&mut self) {
        self.broken.store(true, Ordering::SeqCst);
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
    let mut c = opened();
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

/// A node that searches or loads is asked again until it is done, and nobody asks after the lock.
#[test]
fn a_node_that_still_searches_is_waited_for() {
    let cell = SeedCell::default();
    cell.set(PHRASE.to_string().into(), SeedOrigin::KeyStore);
    let about = About { phrase: "73c5da0a".into(), network: Network::Regtest };
    let open = Open::new(about, poster(), cell.downgrade(), crate::app::test_dir::test_dir("nbk-tests"), Arc::new(TestHost::new()));
    let net = open_client("http://127.0.0.1:1", Network::Regtest, None).unwrap();
    let asked = AtomicUsize::new(0);
    let watch = |_: &[&Notebook]| match asked.fetch_add(1, Ordering::SeqCst) {
        0 => Err(NotWatched::StillSearching),
        1 => Err(NotWatched::StillLoading),
        _ => Ok(()),
    };
    fn node<'a>(net: &'a ChainClient<AnyTransport>, watch: &'a dyn Fn(&[&Notebook]) -> Result<(), NotWatched>) -> super::super::nbk_work::Server<'a> {
        super::super::nbk_work::Server { net, watch, own_node: true }
    }
    open.watched(&node(&net, &watch), &[]).unwrap();
    assert_eq!(asked.load(Ordering::SeqCst), 3);
    let end = Instant::now() + LONG;
    let searches = |_: &[&Notebook]| {
        assert!(Instant::now() < end, "the node is still asked after the lock");
        cell.leave();
        Err(NotWatched::StillSearching)
    };
    assert!(matches!(open.watched(&node(&net, &searches), &[]), Err(Trouble::Over)));
    cell.come_back();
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
    open.close();
    assert!(matches!(open.watched(&node(&net, &watch), &[]), Err(Trouble::Over)));
    // A write that was on its way when the erase came is not made.
    let wrote = AtomicBool::new(false);
    let write = open.on_disk(|| {
        wrote.store(true, Ordering::SeqCst);
        Ok(())
    });
    assert!(matches!(write, Err(Trouble::Over)) && !wrote.load(Ordering::SeqCst));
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
    let notebook = Notebook::from_key(&parse_key_material(PHRASE, Network::Regtest).unwrap(), Network::Regtest, 0).unwrap();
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
