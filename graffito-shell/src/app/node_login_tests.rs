//! A Bitcoin Core login is only ever sent to the node it was entered for.
//! Two local nodes record the `Authorization` header of every request they
//! get. Every value here is made up.

use super::boot::{boot_state, BootOptions};
use super::node_url_tests::{activate_legacy, config_text, fresh_dir, old_login, write_config_net, Kc, KC};
use super::*;
use crate::{Secret, SettingsAction, TestHost};
use std::sync::{Arc, Mutex};

const ASKED: &str = "This node needs its own login.";
/// `alice:Aaa`, the login of node A, and `bob:Bbb`, that of node B.
pub(super) const ALICE: &str = "Basic YWxpY2U6QWFh";
const BOB: &str = "Basic Ym9iOkJiYg==";

pub(super) struct Node {
    addr: String,
    pub(super) got: Arc<Mutex<Vec<String>>>,
}

impl Node {
    /// It refuses every login, so a health check is one request.
    pub(super) fn start() -> Self {
        use std::io::{BufRead, Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let got = Arc::new(Mutex::new(Vec::new()));
        let log = got.clone();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let (mut auth, mut len) = ("none".to_string(), 0);
                let mut r = std::io::BufReader::new(c.try_clone().unwrap());
                loop {
                    let mut line = String::new();
                    if r.read_line(&mut line).unwrap_or(0) == 0 || line.trim().is_empty() {
                        break;
                    }
                    let (k, v) = line.split_once(':').unwrap_or((&line, ""));
                    match k.to_ascii_lowercase().as_str() {
                        "authorization" => auth = v.trim().to_string(),
                        "content-length" => len = v.trim().parse().unwrap(),
                        _ => {}
                    }
                }
                let _ = r.read_exact(&mut vec![0; len]);
                log.lock().unwrap().push(auth);
                let _ = c.write_all(b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            }
        });
        Node { addr, got }
    }
    pub(super) fn url(&self) -> String {
        format!("bitcoind+http://{}", self.addr)
    }
    /// The different logins it got, in order.
    fn logins(&self) -> Vec<String> {
        let mut v = self.got.lock().unwrap().clone();
        v.dedup();
        v
    }
}

/// Node A is stored, with alice's login; B is another node.
struct Rig {
    kc: Kc,
    a: Node,
    b: Node,
    save: bool,
    dir: PathBuf,
    st: State,
}

fn boot(dir: &std::path::Path, save: bool) -> State {
    let mut st = boot_state(
        Arc::new(TestHost::new()),
        BootOptions { data_dir: Some(dir.to_path_buf()), network: Some(KC.into()), ..Default::default() },
    );
    // The queue for results is one per process: no other test's state runs these.
    st.poster = pending::Poster::with_epoch(Arc::new(|| {}), u64::MAX);
    st.core_rpc_save_creds.insert(KC.into(), save);
    st.load_backend_settings();
    st
}

fn creds(u: &str, p: &str) -> SettingsAction {
    SettingsAction::SetNodeCoreCreds(u.into(), Secret::from(p))
}

impl Rig {
    /// A login that an older build saved: nothing says which node it is for.
    fn new(save: bool) -> Self {
        let (kc, a, b, dir) = (Kc::start(), Node::start(), Node::start(), fresh_dir());
        write_config_net(&dir, KC, &a.url());
        let mut st = boot(&dir, save);
        if save {
            keychain::store_rpc_creds(KC, &old_login("alice", "Aaa")).unwrap();
        } else {
            st.keys.core_rpc_session_creds.insert(KC.into(), old_login("alice", "Aaa"));
        }
        Rig { kc, a, b, save, dir, st }
    }
    fn requests(&self) -> usize {
        self.a.got.lock().unwrap().len() + self.b.got.lock().unwrap().len()
    }
    /// Run `f` and wait for the request of the health check it started, if any.
    fn run(&mut self, f: impl FnOnce(&mut State)) {
        let before = self.requests();
        self.st.view.settings.node_health_text = String::new();
        f(&mut self.st);
        if self.st.view.settings.node_health_text != "checking node…" {
            return;
        }
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while self.requests() == before {
            assert!(std::time::Instant::now() < end, "the health check sent nothing");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }
    fn act(&mut self, a: SettingsAction) {
        self.run(|st| st.dispatch_settings(a));
    }
    /// Both front ends mirror the field before the action.
    fn type_address(&mut self, t: &str) {
        self.st.view.ui.node_address_text = t.into();
    }
    fn address(&mut self, t: &str) {
        self.type_address(t);
        self.act(SettingsAction::SetNodeAddress(t.into()));
    }
    /// The one login held, wherever it is kept.
    fn held(&self) -> Option<(String, String)> {
        let session = self.st.keys.core_rpc_session_creds.get(KC).map(|l| (l.user.clone(), l.pass.to_string()));
        assert!(session.is_none() || self.kc.login().is_none(), "held twice");
        let held = session.or(self.kc.login());
        assert_eq!(self.kc.login().is_some(), self.save && held.is_some(), "kept in the wrong place");
        held
    }
    fn assert_logins(&self, a: &[&str], b: &[&str]) {
        assert_eq!(self.a.logins(), a, "node A, save={}", self.save);
        assert_eq!(self.b.logins(), b, "node B, save={}", self.save);
        let text = config_text(&self.dir);
        for piece in ["alice", "Aaa", "bob", "Bbb"] {
            assert!(!text.contains(piece), "{piece} in config.json: {text}");
        }
    }
    fn assert_dropped(&self) {
        assert_eq!(self.held(), None);
        assert!(self.st.core_rpc_migrate_pending.is_empty());
        let s = &self.st.view.settings;
        assert_eq!((s.node_core_user.as_str(), s.node_core_pass.as_str()), ("", ""));
        assert_eq!(s.node_health_text, ASKED);
        assert!(self.st.view.ui.node_health_warn);
    }
}

fn login(u: &str, p: &str) -> Option<(String, String)> {
    Some((u.into(), p.into()))
}

/// Android's Save: the login, then the address.
#[test]
fn a_login_saved_before_its_address_goes_to_the_new_node_only() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        let b = r.b.addr.clone();
        r.type_address(&b);
        r.act(creds("bob", "Bbb"));
        assert_eq!(r.st.node_urls[KC], r.b.url());
        r.assert_logins(&[], &[BOB]);
        r.act(SettingsAction::SetNodeAddress(b));
        r.assert_logins(&[], &[BOB]);
        assert_eq!(r.held(), login("bob", "Bbb"));
        // The next start still knows whose login it is.
        if save {
            r.st = boot(&r.dir, true);
            r.run(|st| st.refresh_node_health());
            r.assert_logins(&[], &[BOB]);
        }
    }
}

#[test]
fn an_address_saved_before_its_login_drops_the_old_login() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        let b = r.b.addr.clone();
        r.address(&b);
        r.assert_logins(&[], &[]);
        r.assert_dropped();
        // Said until a login is there: Android's Save with empty fields sends both.
        r.act(creds("", ""));
        r.address(&b);
        r.assert_dropped();
        r.act(creds("bob", "Bbb"));
        r.assert_logins(&[], &[BOB]);
        assert_eq!(r.held(), login("bob", "Bbb"));
    }
}

/// An address that brings its login replaces the old one.
#[test]
fn a_login_inside_the_new_address_goes_to_the_new_node_only() {
    for save in [true, false] {
        for custom in [false, true] {
            let mut r = Rig::new(save);
            let typed = format!("bitcoind+http://bob:Bbb@{}", r.b.addr);
            if custom {
                r.act(SettingsAction::SetNodeCustom(typed));
            } else {
                // The login fields still hold alice's.
                r.type_address(&typed);
                r.act(creds("alice", "Aaa"));
                r.address(&typed);
            }
            r.assert_logins(&[], &[BOB]);
            assert_eq!(r.held(), login("bob", "Bbb"));
        }
    }
}

#[test]
fn a_login_with_a_refused_address_is_neither_stored_nor_sent() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        let before = config_text(&r.dir);
        r.type_address("host?x:1");
        r.act(creds("bob", "Bbb"));
        r.assert_logins(&[], &[]);
        assert_eq!(r.st.view.ui.status, "Bitcoin node address: the host isn't valid — enter host:port only");
        assert_eq!(config_text(&r.dir), before);
        assert_eq!(r.held(), login("alice", "Aaa"));
        // The three fields show one pair again, so a second Save sends no mix.
        assert_eq!(r.st.view.ui.node_address_text, r.a.addr);
        assert_eq!(r.st.view.settings.node_core_user, "alice");
        // Android's address action follows, refused too.
        r.act(SettingsAction::SetNodeAddress("host?x:1".into()));
        r.assert_logins(&[ALICE], &[]);
        assert_eq!(r.held(), login("alice", "Aaa"));
    }
}

/// Through any other kind of server: the login is kept, sent nowhere, and used
/// again only if the same Core node comes back.
#[test]
fn a_login_survives_another_kind_of_server_but_not_another_core_node() {
    let preset = |st: &State| {
        let i = node_presets(st.network).iter().position(|(_, u)| u.is_none()).expect("a default preset");
        SettingsAction::SetNodePreset(i as i32)
    };
    for save in [true, false] {
        for way in 0..3 {
            let mut r = Rig::new(save);
            let (a, b) = (r.a.addr.clone(), r.b.addr.clone());
            let other = match way {
                0 => SettingsAction::SetNodeElectrumAddress("127.0.0.1:1".into()),
                1 => SettingsAction::SetNodeCustom("http://127.0.0.1:1/api".into()),
                _ => preset(&r.st),
            };
            r.act(other.clone());
            assert_eq!(r.held(), login("alice", "Aaa"), "way {way}");
            r.address(&a);
            r.assert_logins(&[ALICE], &[]);
            r.act(other);
            if save {
                r.st = boot(&r.dir, true); // remembered over a restart
            }
            r.address(&b);
            r.assert_logins(&[ALICE], &[]);
            r.assert_dropped();
            // It is gone: back at A it is not sent either.
            r.address(&a);
            r.assert_logins(&[ALICE], &[]);
        }
    }
}

#[test]
fn the_same_node_typed_again_keeps_its_login() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        let port = r.a.addr.rsplit_once(':').unwrap().1.to_string();
        r.st.node_urls.insert(KC.into(), format!("bitcoind+http://localhost:{port}"));
        for t in [format!("LOCALHOST:{port}"), format!("http://localhost:{port}/"), format!(" localhost:{port} ")] {
            r.address(&t);
            assert_eq!(r.held(), login("alice", "Aaa"), "{t}");
        }
        r.act(SettingsAction::SetNodeCustom(format!("bitcoind+http://LocalHost:{port}/")));
        assert_eq!(r.held(), login("alice", "Aaa"));
        assert_eq!(r.a.got.lock().unwrap().len(), 4);
        r.assert_logins(&[ALICE], &[]);
    }
}

/// A login taken out of a saved address waits in memory until Settings opens;
/// by then the node may be another one.
#[test]
fn a_login_that_waited_is_not_applied_to_a_node_that_changed_since() {
    let mut r = Rig::new(true);
    keychain::delete_rpc_creds(KC).unwrap();
    write_config_net(&r.dir, KC, &format!("bitcoind+http://alice:Aaa@{}", r.a.addr));
    r.st = boot(&r.dir, true);
    assert!(r.st.core_rpc_migrate_pending.contains(KC), "the control: it waits");
    let b = r.b.addr.clone();
    r.address(&b);
    r.assert_logins(&[], &[]);
    r.assert_dropped();
}

/// The app stopped between storing the new node and removing the old login.
#[test]
fn a_login_left_behind_by_a_crash_is_not_sent() {
    let mut r = Rig::new(true);
    r.run(|st| st.refresh_node_health()); // Settings gives the login its node
    write_config_net(&r.dir, KC, &r.b.url());
    r.restart();
    let base = r.st.base_url().unwrap();
    assert_eq!(r.st.core_rpc_creds_for(&base, r.st.network), None, "before Settings opens");
    assert_eq!(r.held(), login("alice", "Aaa"), "boot makes no keychain call");
    r.run(|st| st.refresh_node_health());
    r.assert_logins(&[ALICE], &[]);
    r.assert_dropped();
}

/// An older build does not say which node the login is for when another kind of
/// server is stored: it is asked for again.
#[test]
fn an_old_login_without_a_known_node_goes_to_no_node() {
    let mut r = Rig::new(true);
    write_config_net(&r.dir, KC, "electrum+tcp://127.0.0.1:1");
    r.st = boot(&r.dir, true);
    let b = r.b.addr.clone();
    r.address(&b);
    r.assert_logins(&[], &[]);
    r.assert_dropped();
}

/// The fields show node A's login while the user types B's address, and
/// Android's one Save sends both: that login was not entered for B.
#[test]
fn the_shown_login_of_the_old_node_is_not_taken_for_the_new_one() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        let b = r.b.addr.clone();
        r.type_address(&b);
        r.act(creds("alice", "Aaa"));
        r.act(SettingsAction::SetNodeAddress(b.clone()));
        r.assert_logins(&[], &[]);
        r.assert_dropped();
        // Typed again, it is B's.
        r.act(creds("alice", "Aaa"));
        r.act(SettingsAction::SetNodeAddress(b));
        r.assert_logins(&[], &[ALICE]);
    }
}

/// The switch saves the login on the screen. With another node's address typed
/// it moves the login of the stored node, and the typed one stays typed.
#[test]
fn the_save_switch_never_pairs_a_typed_login_with_the_old_node() {
    for save in [true, false] {
        for address in ["", "host?x:1"] {
            let mut r = Rig::new(save);
            let b = if address.is_empty() { r.b.addr.clone() } else { address.into() };
            r.type_address(&b);
            r.st.view.settings.node_core_user = "bob".into();
            r.st.view.settings.node_core_pass = "Bbb".into();
            r.act(SettingsAction::SetNodeCoreSaveCreds(!save));
            r.save = !save;
            r.assert_logins(&[ALICE], &[]);
            assert_eq!(r.held(), login("alice", "Aaa"));
            assert_eq!(r.st.view.settings.node_core_user, "bob");
            assert_eq!(r.st.view.settings.node_core_pass.as_str(), "Bbb");
        }
    }
}

/// A login entered while no Core node is stored or typed is for the Core node
/// entered next, and for that one only.
#[test]
fn a_login_entered_before_any_address_goes_to_the_next_node_only() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        r.act(SettingsAction::SetNodeElectrumAddress("127.0.0.1:1".into()));
        // The Core row shares the field, which still shows the Electrum one.
        r.act(creds("bob", "Bbb"));
        assert_eq!(r.st.node_urls[KC], "electrum+tcp://127.0.0.1:1");
        assert_eq!(r.held(), login("bob", "Bbb"));
        let (a, b) = (r.a.addr.clone(), r.b.addr.clone());
        r.address(&b);
        r.assert_logins(&[], &[BOB]);
        r.address(&a);
        r.assert_logins(&[], &[BOB]);
        r.assert_dropped();
    }
}

/// Settings stays open when the network changes: the fields must not go on
/// showing the login of the other network's node.
#[test]
fn another_network_does_not_show_this_ones_login() {
    let mut r = Rig::new(true);
    r.run(|st| st.refresh_node_health());
    assert_eq!(r.st.view.settings.node_core_user, "alice", "the control");
    // Another test stores a login for signet in the process-wide keychain.
    r.st.core_rpc_save_creds.insert("signet".into(), false);
    r.act(SettingsAction::SetNetwork("signet".into()));
    let s = &r.st.view.settings;
    assert_eq!((s.node_core_user.as_str(), s.node_core_pass.as_str()), ("", ""));
    assert_eq!(r.st.view.ui.node_address_text, "");
}

/// The node a request reaches decides, not how its address is spelled.
#[test]
fn the_node_key_is_the_scheme_host_and_port_that_are_dialled() {
    for (same, urls) in [
        (true, ["bitcoind+http://Umbrel.local:8332", "bitcoind+http://umbrel.local:8332/"]),
        (true, ["bitcoind+http://h:8332/wallet/x", "bitcoind+http://h:8332"]),
        (true, ["bitcoind+http://h", "bitcoind+http://h:80"]),
        (true, ["bitcoind+https://h", "bitcoind+https://h:443"]),
        (true, ["bitcoind+http://[::1]:1", "bitcoind+http://[0:0:0:0:0:0:0:1]:1"]),
        (false, ["bitcoind+http://h:8332", "bitcoind+https://h:8332"]),
        (false, ["bitcoind+http://h:8332", "bitcoind+http://h:8333"]),
        (false, ["bitcoind+http://h:8332", "bitcoind+http://h2:8332"]),
        // The custom field leaves the port out, the Core field fills it in.
        (false, ["bitcoind+http://h", "bitcoind+http://h:8332"]),
        (false, ["bitcoind+http://h?x:1", "bitcoind+http://h:1"]),
    ] {
        let k = urls.map(|u| core_node_key(u).expect("a Core node"));
        assert_eq!(k[0] == k[1], same, "{k:?}");
    }
    for u in ["electrum+tcp://h:1", "https://h/api", "http://h:8332", ""] {
        assert_eq!(core_node_key(u), None, "{u}");
    }
}

/// The custom field stores an address without a port as it is, and the Core
/// row shows it as `host`: saved again untouched, it is still that node.
#[test]
fn the_shown_address_of_the_stored_node_never_moves_it() {
    let mut r = Rig::new(true);
    let url = "bitcoind+http://localhost";
    r.st.node_urls.insert(KC.into(), url.into());
    r.st.load_backend_settings();
    assert_eq!(r.st.view.ui.node_address_text, "localhost");
    r.st.dispatch_settings(creds("bob", "Bbb"));
    r.st.dispatch_settings(SettingsAction::SetNodeAddress("localhost".into()));
    assert_eq!(r.st.node_urls[KC], url);
    assert_eq!(r.held(), login("bob", "Bbb"));
}

/// An address with a login in it turns up, in config.json or in an old
/// notebook: that login is for that address only.
#[test]
fn a_login_out_of_a_saved_address_is_for_that_address_only() {
    for notebook in [false, true] {
        let mut r = Rig::new(true);
        keychain::delete_rpc_creds(KC).unwrap();
        let with_login = format!("bitcoind+http://bob:Bbb@{}", r.b.addr);
        let nodes = if notebook { serde_json::json!({}) } else { serde_json::json!({ KC: with_login }) };
        let v = serde_json::json!({ "network": KC, "compose": {}, "nodes": nodes });
        std::fs::write(r.dir.join("config.json"), v.to_string()).unwrap();
        r.st = boot(&r.dir, true);
        if notebook {
            activate_legacy(&mut r.st, &r.dir.clone(), &with_login);
        }
        assert_eq!(r.st.node_urls[KC], r.b.url(), "the control: the address is taken");
        r.act(SettingsAction::SetNodeElectrumAddress("127.0.0.1:1".into()));
        let a = r.a.addr.clone();
        r.address(&a);
        r.assert_logins(&[], &[]);
    }
}

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

impl Rig {
    /// Quit and start again, with what is on the disk and in the keychain.
    fn restart(&mut self) {
        self.st = boot(&self.dir, self.save);
    }
    /// A scan of the open notebook, until it asked the stored node.
    fn scan(&mut self) {
        if self.st.ident.is_none() {
            self.st.activate(ABANDON, false).expect("activate");
        }
        let node = if self.st.base_url() == Some(self.a.url()) { self.a.got.clone() } else { self.b.got.clone() };
        let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let wait = || {
            assert!(std::time::Instant::now() < end, "the scan sent nothing");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        // Not accepted while an earlier scan of the same notebook still runs.
        self.st.scan_gate = Default::default();
        let mut before = 0;
        while !self.st.scan_gate.busy() {
            wait();
            before = node.lock().unwrap().len();
            self.st.refresh_async();
        }
        while node.lock().unwrap().len() == before {
            wait();
        }
    }
}

/// config.json cannot be written (a full disk) while the keychain can: the next
/// start reads the old node and the new login.
#[test]
fn a_login_whose_node_was_not_written_is_not_sent_to_the_old_node() {
    let mut r = Rig::new(true);
    r.run(|st| st.refresh_node_health());
    r.assert_logins(&[ALICE], &[]);
    r.st.data_dir = r.dir.join("missing");
    let b = r.b.addr.clone();
    for _ in 0..2 {
        r.type_address(&b);
        r.act(creds("bob", "Bbb"));
        r.act(SettingsAction::SetNodeAddress(b.clone()));
    }
    r.restart();
    assert_eq!(r.st.node_urls[KC], r.a.url(), "the control: the new node is not on the disk");
    r.scan();
    r.run(|st| st.refresh_node_health());
    assert_eq!(r.a.logins(), [ALICE, "none"]);
    r.assert_dropped();
}

/// The same with a login entered while another kind of server is stored: it is
/// for the Core node entered next, not for the one still on the disk.
#[test]
fn a_login_for_the_next_node_is_not_sent_to_the_node_on_the_disk() {
    let mut r = Rig::new(true);
    r.st.data_dir = r.dir.join("missing");
    r.act(SettingsAction::SetNodeElectrumAddress("127.0.0.1:1".into()));
    r.act(creds("bob", "Bbb"));
    r.restart();
    assert_eq!(r.st.node_urls[KC], r.a.url(), "the control: the old node is on the disk");
    r.scan();
    r.run(|st| st.refresh_node_health());
    assert_eq!(r.a.logins(), ["none"]);
    r.assert_dropped();
}

/// The Core row shares its field with every way to store a node. It must show
/// the node stored last, or the next Save goes back to the one it shows.
#[test]
fn a_node_stored_by_another_row_is_the_one_the_core_row_shows() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        r.act(SettingsAction::SetNodeCustom(r.b.url()));
        assert_eq!(r.st.view.ui.node_address_text, r.b.addr);
        r.act(creds("bob", "Bbb"));
        assert_eq!(r.st.node_urls[KC], r.b.url());
        r.assert_logins(&[], &[BOB]);
        drop(r); // it holds the lock of the keychain
        let mut r = Rig::new(save);
        let i = node_presets(r.st.network).iter().position(|(_, u)| u.is_none()).expect("a default preset");
        r.act(SettingsAction::SetNodePreset(i as i32));
        assert_eq!(r.st.view.ui.node_address_text, "");
        r.act(creds("bob", "Bbb"));
        assert!(!r.st.node_urls.contains_key(KC), "the login does not bring the old node back");
        r.assert_logins(&[], &[]);
    }
}

/// A scan ends while the user types node B's address and login.
#[test]
fn a_scan_that_ends_keeps_the_address_being_typed() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        r.st.activate(ABANDON, false).expect("activate");
        // Waited for: node A's late request must not pass for node B's below.
        r.run(|st| st.open_settings_screen(false));
        assert_eq!(r.st.view.ui.node_address_text, r.a.addr, "the control: opening Settings fills the field");
        let sent = r.a.logins();
        let b = r.b.addr.clone();
        r.type_address(&b);
        r.st.apply_active_bundle(Err("transport: down".into()), &[], &HashMap::new(), &HashMap::new(), None);
        assert_eq!(r.st.view.ui.node_address_text, b);
        r.act(creds("bob", "Bbb"));
        assert_eq!(r.st.node_urls[KC], r.b.url());
        assert_eq!(r.b.logins(), [BOB]);
        assert!(r.a.logins().iter().all(|l| l != BOB) && sent.iter().all(|l| l == ALICE));
    }
}

/// A login is held and the node comes out of an old notebook: nobody entered
/// that login for that node. Also after a restart, before Settings opens.
#[test]
fn a_held_login_is_not_used_for_the_node_of_an_old_notebook() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        let url = r.b.url();
        activate_legacy(&mut r.st, &r.dir.clone(), &url);
        assert_eq!(r.st.node_urls[KC], url, "the control: the address is taken");
        assert_eq!(r.st.view.ui.node_address_text, r.b.addr);
        r.scan();
        r.assert_logins(&[], &["none"]);
        if save {
            r.restart();
            assert_eq!(r.st.node_urls[KC], url);
            r.scan();
            r.assert_logins(&[], &["none"]);
        }
        r.run(|st| st.refresh_node_health());
        r.assert_logins(&[], &["none"]);
        assert_eq!(r.held(), None);
    }
}

/// Node B is stored and the keychain would not delete node A's login: the
/// comparison in `core_rpc_creds_for` is what keeps it from B.
#[test]
fn a_login_that_could_not_be_deleted_is_not_sent() {
    let mut r = Rig::new(true);
    r.run(|st| st.refresh_node_health());
    r.scan();
    r.assert_logins(&[ALICE], &[]); // the control: a scan does send a login
    r.st.node_urls.insert(KC.into(), r.b.url());
    r.st.drop_login_of_another_node_with(|_| Err("locked".into()));
    assert_eq!(r.held(), login("alice", "Aaa"), "the control: it is still there");
    r.scan();
    r.assert_logins(&[ALICE], &["none"]);
    // The next time the keychain answers, it goes.
    r.run(|st| st.refresh_node_health());
    r.assert_logins(&[ALICE], &["none"]);
    r.assert_dropped();
}

/// The app stopped between the two writes, and a scan starts before Settings.
#[test]
fn a_scan_does_not_send_the_login_of_another_node() {
    let mut r = Rig::new(true);
    r.run(|st| st.refresh_node_health());
    write_config_net(&r.dir, KC, &r.b.url());
    r.restart();
    r.scan();
    r.assert_logins(&[ALICE], &["none"]);
}

/// A login of an older build is used at once, and gets its node when Settings
/// first reads it.
#[test]
fn a_login_of_an_older_build_gets_its_node_when_settings_opens() {
    let mut r = Rig::new(true);
    let raw = || keychain::load_secret_protected(&format!("rpc-creds-{KC}"), "").unwrap().unwrap().to_string();
    r.scan();
    r.assert_logins(&[ALICE], &[]);
    assert_eq!(raw(), "alice\nAaa", "a scan writes nothing");
    r.run(|st| st.refresh_node_health());
    assert_eq!(raw(), format!("alice\nAaa\nnode=http://{}", r.a.addr));
    r.assert_logins(&[ALICE], &[]);
}

/// An error of the old node that arrives after the change still hides its login.
#[test]
fn a_late_error_of_the_old_node_does_not_show_its_login() {
    for save in [true, false] {
        let mut r = Rig::new(save);
        let b = r.b.addr.clone();
        r.address(&b);
        r.assert_dropped();
        let text = r.st.request_failed("http: 500 no user alice with Aaa");
        assert!(!text.contains("alice") && !text.contains("Aaa"), "{text}");
    }
}

/// The same when the new login is saved together with the new address, and the
/// login held now stays hidden too, also when one of the two contains the other.
#[test]
fn a_replaced_login_and_the_new_one_are_both_hidden() {
    let ways: [fn(&mut Rig, &str); 2] = [
        |r, pass| {
            let b = r.b.addr.clone();
            r.type_address(&b);
            r.act(creds("bob", pass));
        },
        |r, pass| {
            let typed = format!("bitcoind+http://bob:{pass}@{}", r.b.addr);
            r.act(SettingsAction::SetNodeCustom(typed));
        },
    ];
    for save in [true, false] {
        for (old, new) in [("Aaaa1", "Bbbb1"), ("Aaaa1", "Aaaa1-next"), ("Aaaa1-next", "Aaaa1"), ("Aaaa1", "alice-next")] {
            for way in ways {
                let mut r = Rig::new(save);
                if save {
                    keychain::store_rpc_creds(KC, &old_login("alice", old)).unwrap();
                } else {
                    r.st.keys.core_rpc_session_creds.insert(KC.into(), old_login("alice", old));
                }
                way(&mut r, new);
                assert_eq!(r.held(), login("bob", new));
                assert_eq!(r.st.view.settings.node_health_text, "checking node…");
                for (user, pass) in [("alice", old), ("bob", new)] {
                    let e = format!("http: 500 refused {user} with {pass} today");
                    assert_eq!(r.st.request_failed(&e), "http: 500 refused with today", "{old} {new} save={save}");
                    let text = r.st.broadcast_refused("Could not publish", &e, "");
                    assert!(text.contains("500 refused with today"), "{text}");
                }
                // The user takes the new login out again: this node had its own.
                r.act(creds("", ""));
                assert_eq!(r.held(), None);
                assert_eq!(r.st.view.settings.node_health_text, "enter RPC credentials to connect");
                let text = r.st.request_failed(&format!("http: 500 refused alice with {old} today"));
                assert_eq!(text, "http: 500 refused with today");
            }
        }
    }
}

/// Settings stays open over a change of network: its health line is about the
/// node of the network shown.
#[test]
fn a_change_of_network_replaces_the_health_line() {
    let mut r = Rig::new(true);
    // Another test stores a login for signet in the process-wide keychain.
    r.st.core_rpc_save_creds.insert("signet".into(), false);
    r.st.node_urls.insert("signet".into(), r.b.url());
    r.run(|st| st.refresh_node_health());
    assert_eq!(r.st.view.settings.node_health_text, "checking node…", "the control");
    r.st.dispatch_settings(SettingsAction::SetNetwork("signet".into()));
    assert_eq!(r.st.view.settings.node_health_text, "enter RPC credentials to connect");
    assert!(r.st.view.ui.node_health_warn);
    r.assert_logins(&[ALICE], &[]);
    // Back again: this network's node is checked, with its own login.
    let before = r.requests();
    r.act(SettingsAction::SetNetwork(KC.into()));
    assert_eq!(r.st.view.settings.node_health_text, "checking node…");
    assert!(r.requests() > before);
    r.assert_logins(&[ALICE], &[]);
}
