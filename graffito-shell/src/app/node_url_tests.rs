//! A node RPC password pasted inside a node URL never reaches `config.json`,
//! a `cb:` line, a status or the field, whatever characters it holds
//! (2026-12-22: one with `/` or `@` did). Every value here is made up.

use super::boot::{boot_state, BootOptions};
use super::*;
use crate::{SettingsAction, TestHost};
use std::sync::Arc;

const ABANDON: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

/// No piece of a password below may appear anywhere: a wrong split leaks only
/// a part, so the whole password is the wrong thing to look for.
const PIECES: [&str; 5] = ["Qzq", "Wxw", "Jkj", "7319", "alice"];
const PASSWORDS: [&str; 11] = [
    "QzqWxw", "Qzq/Wxw", "Qzq@Wxw", "Qzq/Wxw@Jkj", "Qzq@Wxw/Jkj", "Qzq:Wxw", "Qzq?Wxw", "Qzq#Wxw", "7319/Wxw",
    "Qzq://Wxw", "Qzq@Wxw:Jkj",
];

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) fn fresh_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("graffito-node-url-tests-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn boot_net(dir: &std::path::Path, net: &str, save: bool) -> State {
    let mut st = boot_state(
        Arc::new(TestHost::new()),
        BootOptions { data_dir: Some(dir.to_path_buf()), network: Some(net.into()), ..Default::default() },
    );
    st.core_rpc_save_creds.insert(net.into(), save);
    st
}

/// The real boot path, with "Save credentials" off so that the tests that use
/// it have no reason to touch a keychain.
fn boot_in(dir: &std::path::Path) -> State {
    boot_net(dir, "regtest", false)
}

/// The network of the tests that have "Save credentials" ON (no other test
/// stores a login for it), and the lock they share: the in-memory keychain is
/// one map per process.
pub(super) const KC: &str = "testnet4";
static KC_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A login as a build saved it that did not store its node.
pub(super) fn old_login(user: &str, pass: &str) -> keychain::RpcLogin {
    keychain::RpcLogin { user: user.into(), pass: Zeroizing::new(pass.into()), node: None }
}

pub(super) struct Kc(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Kc {
    pub(super) fn start() -> Self {
        let g = KC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        graffito_platform::force_memory_keychain();
        assert!(graffito_platform::memory_keychain_forced());
        keychain::delete_rpc_creds(KC).unwrap();
        Kc(g)
    }
    pub(super) fn login(&self) -> Option<(String, String)> {
        keychain::load_rpc_creds(KC).unwrap().map(|l| (l.user, l.pass.to_string()))
    }
}

impl Drop for Kc {
    fn drop(&mut self) {
        let _ = keychain::delete_rpc_creds(KC);
    }
}

fn pair(u: &str, p: &str) -> Option<(String, String)> {
    Some((u.into(), p.into()))
}

/// What a network request would send to the node stored for `KC`.
fn sent(st: &State) -> Option<(String, String)> {
    st.core_rpc_creds_for(&st.base_url()?, Network::Testnet4).map(|(u, p)| (u, p.to_string()))
}

pub(super) fn config_text(dir: &std::path::Path) -> String {
    std::fs::read_to_string(dir.join("config.json")).unwrap()
}

/// The node URL on disk, whole: a cleaned URL is a prefix of the bad one, so
/// looking for it in the text proves nothing.
fn saved_url(dir: &std::path::Path) -> String {
    let v: serde_json::Value = serde_json::from_str(&config_text(dir)).unwrap();
    v["nodes"]["regtest"].as_str().unwrap().to_string()
}

/// The app connected to 127.0.0.1:1 with this one: the path was ignored.
const SAVED_WITH_PATH: &str = "bitcoind+http://127.0.0.1:1/wallet/a@b.invalid";

fn write_config(dir: &std::path::Path, url: &str) {
    write_config_net(dir, "regtest", url);
}

pub(super) fn write_config_net(dir: &std::path::Path, net: &str, url: &str) {
    // With a "compose" object, or boot rewrites the file for another reason
    // (`compose-defaults-migrate`) and hides a missing rewrite here.
    let v = serde_json::json!({ "network": net, "compose": {}, "nodes": { net: url } });
    std::fs::write(dir.join("config.json"), v.to_string()).unwrap();
}

fn assert_no_piece(what: &str, pw: &str, text: &str) {
    for p in PIECES {
        assert!(!text.contains(p), "{what}, password {pw}: {p:?} leaked in {text}");
    }
}

fn session(st: &State) -> Option<(&str, &str)> {
    st.keys.core_rpc_session_creds.get("regtest").map(|l| (l.user.as_str(), l.pass.as_str()))
}

/// The passwords that make a typed URL ambiguous, so it is refused:
/// `alice:7319/…` reads as a host, a port and a path, and `alice:Qzq@Wxw/…` as
/// a login, a host and a path.
const AMBIGUOUS_PASSWORDS: [&str; 2] = ["7319/Wxw", "Qzq@Wxw/Jkj"];
/// A valid `host[:port]`, a `/`, and an `@` after it: either a login whose
/// password holds a `/`, or a path that holds an `@`.
const AMBIGUOUS: [&str; 17] = [
    "http://10.0.0.5:8332/wallet/a@b.weird",
    "bitcoind+http://10.0.0.5:8332/wallet/a@b.weird",
    "http://alice:7319/Wxw@127.0.0.1:1",
    "https://alice:7319/Wxw@127.0.0.1:1",
    "bitcoind+http://alice:7319/Wxw@127.0.0.1:1",
    "bitcoind+https://alice:7319/Wxw@127.0.0.1:1",
    "bitcoind+alice:7319/Wxw@127.0.0.1:1",
    "alice:7319/Wxw@127.0.0.1:1",
    "http://alice/Wxw@Jkj@127.0.0.1:1",
    "http://127.0.0.1:3002/api@weird",
    "http://[::1]:3002/api@weird",
    "electrum+tcp://alice:7319/Wxw@127.0.0.1:1",
    // A login, a host, and a path with an `@`.
    "alice:Qzq@10.0.0.5:8332/wallet/a@b.weird",
    "http://alice:Qzq@10.0.0.5:8332/wallet/a@b.weird",
    "bitcoind+http://alice:Qzq@10.0.0.5:8332/wallet/a@b.weird",
    "bitcoind+https://alice:Qzq@[::1]/wallet/a@b.weird",
    "electrum+tcp://alice:Qzq@10.0.0.5:1/x@b.weird",
];
/// A login and no host.
const NO_HOST: [&str; 8] = [
    "alice:Qzq@", "alice@", "http://alice:Qzq@", "https://alice:Qzq/Wxw@/api", "bitcoind+http://alice:Qzq@",
    "bitcoind+alice:Qzq@", "electrum+tcp://alice:Qzq@", "bitcoind+http://alice:Qzq@:8332",
];
/// Text, but neither a login nor a host.
const HOSTLESS: [&str; 11] = [
    "http://", "https:///", "http://:8332", "node://:Qzq:8332", "://:Qzq:8332", ":Qzq:8332", "/Qzq", "?Qzq",
    "bitcoind+", "bitcoind+http://:Qzq:8332", "electrum+tcp://:Qzq:1",
];
/// The Custom field takes a full URL.
const FULL: &str = "enter a full address, e.g. https://mempool.space/api";
const UNCLEAR: &str = "the address is unclear — enter the host and the login separately";
const NO_LOGIN: &str = "Bitcoin node address: saved without the login — this kind of server takes no username or password";

/// (what is pasted before `alice:…@`, what is stored) for the Custom field.
const CUSTOM: [(&str, &str); 3] = [
    ("bitcoind+http://", "bitcoind+http://127.0.0.1:1"),
    ("bitcoind+https://", "bitcoind+https://127.0.0.1:1"),
    ("http://", "http://127.0.0.1:1"),
];
/// The same for the Bitcoin Core address field.
const ADDRESS: [(&str, &str); 4] = [
    ("bitcoind+http://", "bitcoind+http://127.0.0.1:1"),
    ("http://", "bitcoind+http://127.0.0.1:1"),
    ("https://", "bitcoind+https://127.0.0.1:1"),
    ("", "bitcoind+http://127.0.0.1:1"),
];

fn check_action(prefix: &str, stored: &str, pw: &str, make: fn(String) -> SettingsAction) {
    let dir = fresh_dir();
    let mut st = boot_in(&dir);
    let typed = format!("{prefix}alice:{pw}@127.0.0.1:1");
    let custom = matches!(make(String::new()), SettingsAction::SetNodeCustom(_));
    st.dispatch_settings(make(typed));
    let what = format!("{} {prefix:?}", if custom { "custom" } else { "address" });
    if AMBIGUOUS_PASSWORDS.contains(&pw) {
        assert!(!dir.join("config.json").exists() || !config_text(&dir).contains("127.0.0.1"), "{what}: stored");
        assert!(!st.node_urls.contains_key("regtest") && session(&st).is_none(), "{what}: stored");
        assert_eq!(st.view.ui.status, format!("Bitcoin node address: {UNCLEAR}"), "{what}");
        if dir.join("config.json").exists() {
            assert_no_piece(&what, pw, &config_text(&dir));
        }
        return;
    }
    assert_no_piece(&what, pw, &config_text(&dir));
    assert_eq!(st.node_urls.get("regtest").map(String::as_str), Some(stored), "{what} {pw}");
    assert_no_piece(&what, pw, &st.view.ui.status);
    if stored.starts_with("bitcoind+") {
        assert_eq!(session(&st), Some(("alice", pw)), "{what}: the credential is kept whole");
    } else {
        assert!(session(&st).is_none(), "{what}: only a Core node takes a login");
        assert_eq!(st.view.ui.status, NO_LOGIN);
    }
}

#[test]
fn custom_field_never_stores_a_piece_of_the_password() {
    for (prefix, stored) in CUSTOM {
        for pw in PASSWORDS {
            check_action(prefix, stored, pw, SettingsAction::SetNodeCustom);
        }
    }
}

#[test]
fn address_field_never_stores_a_piece_of_the_password() {
    for (prefix, stored) in ADDRESS {
        for pw in PASSWORDS {
            check_action(prefix, stored, pw, SettingsAction::SetNodeAddress);
        }
    }
}

/// The front ends mirror the field into the view before the action; after it
/// the view holds what was stored, not what was typed.
#[test]
fn the_field_shows_the_stored_url_after_the_action() {
    for pw in PASSWORDS.into_iter().filter(|p| !AMBIGUOUS_PASSWORDS.contains(p)) {
        let mut st = boot_in(&fresh_dir());
        let typed = format!("bitcoind+http://alice:{pw}@127.0.0.1:1");
        st.view.settings.node_custom_text = typed.clone();
        st.view.ui.node_address_text = typed.clone();
        st.dispatch_settings(SettingsAction::SetNodeCustom(typed.clone()));
        assert_eq!(st.view.settings.node_custom_text, "bitcoind+http://127.0.0.1:1", "{pw}");
        st.dispatch_settings(SettingsAction::SetNodeAddress(typed));
        assert_eq!(st.view.ui.node_address_text, "127.0.0.1:1", "{pw}");
    }
}

/// The current node, the file and the login (saved, or of this session) stay
/// as they are, whether or not "Save credentials" is on.
fn check_refused(kc: &Kc, typed: &str, make: fn(String) -> SettingsAction, why: &str) {
    for save in [true, false] {
        for login in [None, pair("bob", "old")] {
            keychain::delete_rpc_creds(KC).unwrap();
            let dir = fresh_dir();
            write_config_net(&dir, KC, "bitcoind+http://192.0.2.7:1");
            let mut st = boot_net(&dir, KC, save);
            match &login {
                Some((u, p)) if save => keychain::store_rpc_creds(KC, &old_login(u, p)).unwrap(),
                Some((u, p)) => {
                    st.keys.core_rpc_session_creds.insert(KC.into(), old_login(u, p));
                }
                None => {}
            }
            let before = config_text(&dir);
            // The front ends mirror the field into the view before the action;
            // after a refusal it holds what is stored, or the typed login stays.
            let custom = matches!(make(String::new()), SettingsAction::SetNodeCustom(_));
            if custom {
                st.view.settings.node_custom_text = typed.into();
            } else {
                st.view.ui.node_address_text = typed.into();
            }
            st.dispatch_settings(make(typed.into()));
            assert_eq!(st.view.ui.status, format!("Bitcoin node address: {why}"), "{typed}");
            if custom {
                // The Bitcoin Core row shows that one.
                assert_eq!(st.view.settings.node_custom_text, "", "{typed}");
            } else {
                assert_eq!(st.view.ui.node_address_text, "192.0.2.7:1", "{typed}");
            }
            assert_eq!(config_text(&dir), before, "{typed}");
            assert_eq!(st.node_urls[KC], "bitcoind+http://192.0.2.7:1", "{typed}");
            assert_eq!(sent(&st), login, "{typed}");
            assert_eq!(st.keys.core_rpc_session_creds.contains_key(KC), !save && login.is_some(), "{typed}");
            assert!(st.core_rpc_migrate_pending.is_empty(), "{typed}");
            assert_eq!(kc.login(), login.clone().filter(|_| save), "{typed}");
        }
    }
}

/// Nothing is guessed.
#[test]
fn an_ambiguous_typed_url_is_refused_and_leaves_no_trace() {
    let kc = Kc::start();
    for typed in AMBIGUOUS {
        check_refused(&kc, typed, SettingsAction::SetNodeCustom, UNCLEAR);
        check_refused(&kc, typed, SettingsAction::SetNodeAddress, UNCLEAR);
    }
}

#[test]
fn a_login_without_a_host_is_refused_and_leaves_no_trace() {
    let kc = Kc::start();
    for typed in NO_HOST {
        check_refused(&kc, typed, SettingsAction::SetNodeCustom, FULL);
    }
}

/// Only an empty field means the default.
#[test]
fn a_custom_address_without_a_host_is_refused_and_leaves_no_trace() {
    let kc = Kc::start();
    for typed in HOSTLESS {
        check_refused(&kc, typed, SettingsAction::SetNodeCustom, FULL);
    }
}

/// The two fields that take a host and a port never had that gap.
#[test]
fn the_other_node_fields_store_no_address_without_a_host() {
    for typed in HOSTLESS {
        for make in [SettingsAction::SetNodeAddress as fn(String) -> SettingsAction, SettingsAction::SetNodeElectrumAddress] {
            if typed == "bitcoind+" && matches!(make(String::new()), SettingsAction::SetNodeElectrumAddress(_)) {
                continue; // a name like any other in that field
            }
            let mut st = boot_in(&fresh_dir());
            st.dispatch_settings(make(typed.into()));
            assert!(!st.node_urls.contains_key("regtest"), "{typed}");
            assert!(!st.view.ui.status.is_empty() && !st.view.ui.status.contains("Qzq"), "{typed}: {}", st.view.ui.status);
        }
    }
}

/// Without one of these schemes no request goes out, or it goes to another
/// kind of server.
#[test]
fn a_custom_address_without_a_usable_scheme_is_refused_and_leaves_no_trace() {
    let kc = Kc::start();
    for typed in ["umbrel.local:8332", "umbrel.local", "192.0.2.9:1/api", "[::1]:1", "node://host", "ftp://host/api", "tcp://host:1",
        "http:/host", "bitcoind+host:1", "bitcoind+ftp://host:1", "bitcoind+HTTP://host:1", "BITCOIND+http://host:1", "electrum+host:1",
        "electrum+http://host:1", "electrum+TCP://host:1", "alice:Qzq@192.0.2.9:1", "node://alice:Qzq@192.0.2.9:1"] {
        check_refused(&kc, typed, SettingsAction::SetNodeCustom, FULL);
    }
    check_refused(&kc, "electrum+ssl://host:1", SettingsAction::SetNodeCustom, NO_SSL);
    // The controls: a request to each of these is really sent.
    use app_core::chain::Transport;
    for url in ["http://127.0.0.1:1", "HTTPS://127.0.0.1:1/api", "https://127.0.0.1:1", "bitcoind+http://127.0.0.1:1", "bitcoind+https://127.0.0.1:1",
        "electrum+tcp://127.0.0.1:1"] {
        let mut st = boot_in(&fresh_dir());
        st.dispatch_settings(SettingsAction::SetNodeCustom(url.into()));
        assert_eq!((st.node_urls.get("regtest").map(String::as_str), st.view.ui.status.as_str()), (Some(url), ""));
        let e = app_core::chain::AnyTransport::new(url, None).unwrap().get_text("/blocks/tip/height").unwrap_err();
        assert!(matches!(e, app_core::Error::Transport(_)), "{url}: {e:?}");
    }
}

/// A refused field shows the stored address only when it is one of its own
/// row, as Settings does when it opens: the address of another kind of server
/// would be saved as this kind at the next submit.
#[test]
fn a_refused_field_never_shows_the_address_of_another_row() {
    let typed = "Qzq?x:1";
    for (stored, core, electrum, custom) in [
        (Some("bitcoind+http://192.0.2.7:1"), "192.0.2.7:1", "", ""),
        (Some("electrum+tcp://192.0.2.7:1"), "", "192.0.2.7:1", ""),
        (Some("https://192.0.2.7:1/api"), "", "", "https://192.0.2.7:1/api"),
        (None, "", "", ""),
    ] {
        let boot = || {
            let mut st = boot_in(&fresh_dir());
            if let Some(url) = stored {
                st.node_urls.insert("regtest".into(), url.into());
            }
            st.view.ui.node_address_text = typed.into();
            st.view.settings.node_custom_text = typed.into();
            st
        };
        let mut st = boot();
        st.dispatch_settings(SettingsAction::SetNodeAddress(typed.into()));
        assert_eq!(st.view.ui.node_address_text, core, "Core row, {stored:?}");
        let mut st = boot();
        st.dispatch_settings(SettingsAction::SetNodeElectrumAddress(typed.into()));
        assert_eq!(st.view.ui.node_address_text, electrum, "Electrum row, {stored:?}");
        let mut st = boot();
        st.dispatch_settings(SettingsAction::SetNodeCustom(typed.into()));
        assert_eq!(st.view.settings.node_custom_text, custom, "Custom row, {stored:?}");
        assert_eq!(st.node_urls.get("regtest").map(String::as_str), stored);
    }
    // A preset is no custom address.
    let preset = node_presets(Network::Mainnet).into_iter().find_map(|(_, url)| url).expect("a preset with a URL");
    let mut st = boot_net(&fresh_dir(), "mainnet", false);
    st.node_urls.insert("mainnet".into(), preset.into());
    st.view.settings.node_custom_text = typed.into();
    st.dispatch_settings(SettingsAction::SetNodeCustom(typed.into()));
    assert_eq!(st.view.settings.node_custom_text, "", "{preset}");
}

/// Nothing a test can observe tells whether the typed text, which may hold a
/// login, is wiped, so this reads the source of the handlers.
#[test]
fn every_address_handler_wipes_what_was_typed() {
    let src = include_str!("screens/settings.rs");
    for name in ["on_set_node_address", "on_set_node_electrum_address", "on_set_node_custom", "on_set_explorer_custom"] {
        let body = src.split_once(&format!("pub fn {name}(&mut self, t: String) {{")).expect(name).1;
        let body = body.split("\npub fn ").next().unwrap();
        let wrapped = body.find("let t = Zeroizing::new(t);").unwrap_or_else(|| panic!("{name} wipes nothing"));
        assert!(wrapped < body.find("t.trim()").expect(name), "{name}: used before it is wrapped");
    }
}

const NO_SSL: &str = "SSL Electrum servers aren't supported yet — use the plain TCP port (50001)";
const BAD_HOST: &str = "the host isn't valid — enter host:port only";

/// A `?` or a `#` in front of the port would send the requests to another one.
#[test]
fn a_host_with_other_characters_is_refused_in_every_node_field() {
    let kc = Kc::start();
    for host in ["host?x", "host#x", "host name", "host%3Ax", "host\\x", "h?x:1", "h#x:1", "[host]", "[host]:1"] {
        for prefix in ["", "http://", "bitcoind+http://"] {
            let why = if prefix.is_empty() { FULL } else { BAD_HOST };
            check_refused(&kc, &format!("{prefix}{host}"), SettingsAction::SetNodeCustom, why);
            check_refused(&kc, &format!("{prefix}{host}"), SettingsAction::SetNodeAddress, BAD_HOST);
        }
        check_refused(&kc, &format!("http://{host}/api"), SettingsAction::SetNodeCustom, BAD_HOST);
        check_refused(&kc, &format!("electrum+tcp://{host}"), SettingsAction::SetNodeCustom, BAD_HOST);
        for prefix in ["", "tcp://", "electrum+tcp://"] {
            let mut st = boot_in(&fresh_dir());
            st.node_urls.insert("regtest".into(), "electrum+tcp://192.0.2.7:1".into());
            let typed = format!("{prefix}{host}");
            st.view.ui.node_address_text = typed.clone();
            st.dispatch_settings(SettingsAction::SetNodeElectrumAddress(typed.clone()));
            assert_eq!(st.view.ui.status, format!("Electrum server: {BAD_HOST}"), "{typed}");
            assert_eq!(st.node_urls["regtest"], "electrum+tcp://192.0.2.7:1", "{typed}");
            assert_eq!(st.view.ui.node_address_text, "192.0.2.7:1", "{typed}");
        }
    }
    check_refused(&kc, "http://host:+80", SettingsAction::SetNodeCustom, "invalid port");
    // The controls: a query after a path, and the names that a host can have.
    for url in ["http://127.0.0.1:1/api?a=b#c", "http://my_node-1.example.:1/a b", "https://b\u{fc}cher.example/api", "http://[::1]:1/api"] {
        let mut st = boot_in(&fresh_dir());
        st.dispatch_settings(SettingsAction::SetNodeCustom(url.into()));
        assert_eq!((st.node_urls.get("regtest").map(String::as_str), st.view.ui.status.as_str()), (Some(url), ""));
    }
}

/// An address saved by an older build that no request can use: the health line
/// says so, not that the node could not be reached. Nothing is quoted.
#[test]
fn the_health_line_says_when_the_address_is_not_valid() {
    let invalid = "The node address isn't valid.";
    let login = || Some(("bob".to_string(), Zeroizing::new("old".to_string())));
    // The first two are refused by the transport, the last by the request.
    for url in ["bitcoind+http://Qzq:Wxw:1", "bitcoind+http://Qzq?Wxw:1", "bitcoind+http://[fe80::1%en0]:1"] {
        assert_eq!(check_core_node(open_client(url, Network::Regtest, login())), (invalid.into(), String::new(), true), "{url}");
    }
    assert_eq!(check_electrum_server(open_client("electrum+tcp://Qzq:Wxw:1", Network::Regtest, None), Network::Regtest), (invalid.into(), true));
    // The controls: a valid address where nothing listens.
    let (text, _, warn) = check_core_node(open_client("bitcoind+http://127.0.0.1:1", Network::Regtest, login()));
    assert_eq!((text.as_str(), warn), (crate::copy::NODE_UNREACHABLE, true));
    let (text, warn) = check_electrum_server(open_client("electrum+tcp://127.0.0.1:1", Network::Regtest, None), Network::Regtest);
    assert_eq!((text.as_str(), warn), (crate::copy::NODE_UNREACHABLE, true));
    // Two that an older build could save: one may hold a login, and the other
    // is a kind of server that is not supported, which is still said.
    let (text, warn) = check_electrum_server(open_client("electrum+tcp://alice Qzq:1", Network::Regtest, None), Network::Regtest);
    assert_eq!((text.as_str(), warn), (crate::copy::NODE_UNREACHABLE, true));
    let (text, warn) = check_electrum_server(open_client("electrum+ssl://alice Qzq:1", Network::Regtest, None), Network::Regtest);
    assert_eq!((text.as_str(), warn), (NO_SSL, true));
}

const ANSWERED_ERROR: &str = "The server answered with an error. It may not support this app.";

/// The health line for an Electrum server that gives `reply` (a member of the
/// JSON answer) to every request.
fn health_of_a_server_that_says(reply: &'static str) -> (String, bool) {
    use std::io::{BufRead, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("electrum+tcp://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut line = String::new();
            let _ = std::io::BufReader::new(c.try_clone().unwrap()).read_line(&mut line);
            let _ = writeln!(c, "{{\"id\":1,{reply}}}");
        }
    });
    check_electrum_server(open_client(&url, Network::Regtest, None), Network::Regtest)
}

const REPLY_ERROR: &str = r#""error":{"code":-32601,"message":"Qzq unknown method"}"#;

/// It was reached, so the line does not send the user to the address.
#[test]
fn the_health_line_says_when_the_electrum_server_answered_with_an_error() {
    for reply in [REPLY_ERROR, r#""error":"Qzq""#, r#""result":{}"#] {
        let (text, warn) = health_of_a_server_that_says(reply);
        assert_eq!((text.as_str(), warn), (ANSWERED_ERROR, true), "{reply}");
    }
}

/// The transport needs a port, so the custom field adds the network's default
/// one, as the Electrum row does.
#[test]
fn a_custom_electrum_address_without_a_port_gets_the_default_one() {
    for (typed, stored) in [
        ("electrum+tcp://umbrel.local", "electrum+tcp://umbrel.local:60401"),
        ("electrum+tcp://tcp/", "electrum+tcp://tcp:60401"),
        ("electrum+tcp://[::1]", "electrum+tcp://[::1]:60401"),
        ("electrum+tcp://::1", "electrum+tcp://[::1]:60401"),
        ("electrum+tcp://alice:Qzq@127.0.0.1", "electrum+tcp://127.0.0.1:60401"),
        // The controls: a port that was typed stays.
        ("electrum+tcp://[::1]:1", "electrum+tcp://[::1]:1"),
        ("electrum+tcp://umbrel.local:1", "electrum+tcp://umbrel.local:1"),
    ] {
        let mut st = boot_in(&fresh_dir());
        st.view.settings.node_custom_text = typed.into();
        st.dispatch_settings(SettingsAction::SetNodeCustom(typed.into()));
        assert_eq!(st.node_urls.get("regtest").map(String::as_str), Some(stored), "{typed}");
        app_core::chain::AnyTransport::new(stored, None).unwrap();
    }
}

const NO_ZONE: &str = "an IPv6 address with a zone (%) isn't supported here — use another address or a host name";

/// The URL parser of HTTP requests takes no zone, so no call would go out.
#[test]
fn an_ipv6_zone_is_refused_for_a_node_reached_over_http() {
    let kc = Kc::start();
    for typed in ["[fe80::1%en0]:1", "fe80::1%en0:1", "fe80::1%en0", "http://[fe80::1%en0]:1", "https://[fe80::1%25en0]",
        "bitcoind+http://[fe80::1%en0]:1", "bitcoind+https://alice:Qzq@[fe80::1%en0]:1"] {
        let why = if typed.contains("://") { NO_ZONE } else { FULL };
        check_refused(&kc, typed, SettingsAction::SetNodeCustom, why);
        check_refused(&kc, typed, SettingsAction::SetNodeAddress, NO_ZONE);
    }
    check_refused(&kc, "http://[fe80::1%en0]:1/api", SettingsAction::SetNodeCustom, NO_ZONE);
    // The controls: a `%` that is not in the host.
    for (typed, stored) in [
        ("bitcoind+http://alice:Qzq%Wxw@[::1]:1", "bitcoind+http://[::1]:1"),
        ("http://127.0.0.1:1/a%20b", "http://127.0.0.1:1/a%20b"),
    ] {
        let mut st = boot_in(&fresh_dir());
        st.dispatch_settings(SettingsAction::SetNodeCustom(typed.into()));
        assert_eq!(st.node_urls.get("regtest").map(String::as_str), Some(stored));
    }
}

/// An IPv6 address typed without brackets gets them, by the rule of the
/// Bitcoin Core field, and a request to the stored URL is really sent: it
/// fails at the connection (nothing listens on port 1), not at the address.
#[test]
fn an_ipv6_custom_address_without_brackets_is_stored_so_that_requests_go_out() {
    use app_core::chain::Transport;
    for (typed, stored) in [
        ("http://::1:1/api", "http://[::1]:1/api"),
        ("http://0:0:0:0:0:0:0:1:1", "http://[0:0:0:0:0:0:0:1]:1"),
        ("bitcoind+http://::1:1", "bitcoind+http://[::1]:1"),
        ("bitcoind+http://alice:Qzq@::1:1", "bitcoind+http://[::1]:1"),
    ] {
        let mut st = boot_in(&fresh_dir());
        st.view.settings.node_custom_text = typed.into();
        st.dispatch_settings(SettingsAction::SetNodeCustom(typed.into()));
        let url = st.node_urls["regtest"].clone();
        let e = app_core::chain::AnyTransport::new(&url, None).unwrap().get_text("/blocks/tip/height").unwrap_err();
        assert!(matches!(e, app_core::Error::Transport(_)), "{typed}: {e:?}");
        assert_eq!(url, stored);
        assert_eq!(st.view.settings.node_custom_text, stored, "the field shows what is stored");
        assert_eq!(st.view.ui.status, "", "{typed}");
    }
}

#[test]
fn an_empty_custom_url_still_means_the_default() {
    let mut st = boot_in(&fresh_dir());
    st.dispatch_settings(SettingsAction::SetNodeCustom("http://127.0.0.1:1/api".into()));
    st.dispatch_settings(SettingsAction::SetNodeCustom("  ".into()));
    assert!(!st.node_urls.contains_key("regtest"));
    assert_eq!(st.view.ui.status, "");
}

/// After a refusal the custom field is empty when the stored node is of another
/// row, so a second Return submits nothing: that must not remove the node.
#[test]
fn an_empty_submit_never_removes_a_node_of_another_row() {
    let preset = node_presets(Network::Mainnet).into_iter().find_map(|(_, url)| url).expect("a preset with a URL");
    let fields: [fn(String) -> SettingsAction; 3] =
        [SettingsAction::SetNodeCustom, SettingsAction::SetNodeAddress, SettingsAction::SetNodeElectrumAddress];
    for stored in ["bitcoind+http://127.0.0.1:1", "electrum+tcp://127.0.0.1:1", preset] {
        for make in fields {
            for empty in ["", "  "] {
                let dir = fresh_dir();
                let mut st = boot_net(&dir, "mainnet", false);
                st.node_urls.insert("mainnet".into(), stored.into());
                st.save_config();
                let file = config_text(&dir);
                st.dispatch_settings(make("Qzq?x:1".into()));
                assert!(!std::mem::take(&mut st.view.ui.status).is_empty(), "the control: refused");
                st.dispatch_settings(make(empty.into()));
                assert_eq!(st.node_urls.get("mainnet").map(String::as_str), Some(stored));
                assert_eq!(config_text(&dir), file, "{stored}");
                // Not silent: the picker still shows this row.
                if matches!(make(String::new()), SettingsAction::SetNodeCustom(_)) {
                    assert_eq!(st.view.ui.status, format!("Bitcoin node address: {FULL}"), "{stored}");
                }
                assert!(!st.view.ui.status.is_empty(), "{stored}");
            }
        }
    }
}

/// The same for the explorer field while a preset is stored.
#[test]
fn an_empty_submit_never_removes_a_preset_explorer() {
    let preset = explorer_presets(Network::Mainnet).into_iter().find_map(|(_, url)| url).expect("a preset with a URL");
    for empty in ["", "  "] {
        let dir = fresh_dir();
        let mut st = boot_net(&dir, "mainnet", false);
        st.explorers.insert("mainnet".into(), preset.into());
        st.save_config();
        let file = config_text(&dir);
        st.dispatch_settings(SettingsAction::SetExplorerCustom("Qzq?x:1".into()));
        assert!(!std::mem::take(&mut st.view.ui.status).is_empty(), "the control: refused");
        st.dispatch_settings(SettingsAction::SetExplorerCustom(empty.into()));
        assert_eq!(st.explorers.get("mainnet").map(String::as_str), Some(preset));
        assert_eq!(config_text(&dir), file);
        assert_eq!(st.view.ui.status, format!("Block explorer: {ENTER_EXPLORER}"));
        // The control: a custom one is still removed that way.
        st.dispatch_settings(SettingsAction::SetExplorerCustom(EXPLORER.into()));
        st.dispatch_settings(SettingsAction::SetExplorerCustom(empty.into()));
        assert!(!st.explorers.contains_key("mainnet"));
    }
}

/// A server that is not Bitcoin Core takes no login: the URL is stored without
/// it, and the login saved for this network's Core node stays as it is, for
/// that node only (`node_login_tests.rs`).
#[test]
fn a_login_for_another_kind_of_server_is_dropped() {
    let kc = Kc::start();
    for (typed, stored) in [
        ("http://alice:Qzq/Wxw@127.0.0.1:1/api", "http://127.0.0.1:1/api"),
        ("https://alice:Qzq@127.0.0.1:1", "https://127.0.0.1:1"),
        ("http://alice@127.0.0.1:1", "http://127.0.0.1:1"),
        ("electrum+tcp://alice:Qzq@127.0.0.1:1", "electrum+tcp://127.0.0.1:1"),
        ("alice:Qzq@127.0.0.1:1", "127.0.0.1:1"),
    ] {
        keychain::store_rpc_creds(KC, &old_login("bob", "old")).unwrap();
        for save in [true, false] {
            if !stored.contains("://") {
                break; // refused when it is typed
            }
            let dir = fresh_dir();
            write_config_net(&dir, KC, "bitcoind+http://127.0.0.1:1");
            let mut st = boot_net(&dir, KC, save);
            if !save {
                st.keys.core_rpc_session_creds.insert(KC.into(), old_login("bob", "old"));
            }
            st.dispatch_settings(SettingsAction::SetNodeCustom(typed.into()));
            assert_eq!(st.node_urls[KC], stored);
            assert_eq!(st.view.ui.status, NO_LOGIN, "{typed}");
            assert_no_piece(typed, "Qzq", &config_text(&dir));
            assert_eq!(kc.login(), pair("bob", "old"), "{typed}");
            assert_eq!(sent(&st), None, "{typed}");
            assert_eq!(st.keys.core_rpc_session_creds.contains_key(KC), !save, "{typed}");
            st.dispatch_settings(SettingsAction::SetNodeAddress("127.0.0.1:1".into()));
            assert_eq!(sent(&st), pair("bob", "old"), "{typed}: back at the same node");
        }
        // The same URL, saved by an older build.
        let dir = fresh_dir();
        write_config_net(&dir, KC, typed);
        let mut st = boot_net(&dir, KC, true);
        assert_eq!(st.node_urls[KC], stored);
        assert_no_piece(typed, "Qzq", &config_text(&dir));
        assert!(st.keys.core_rpc_session_creds.is_empty() && st.core_rpc_migrate_pending.is_empty(), "{typed}");
        st.refresh_node_health();
        assert_eq!(kc.login(), pair("bob", "old"), "{typed}");
    }
}

/// A clean URL of another kind of server gets no message.
#[test]
fn a_custom_url_without_a_login_gets_no_message() {
    let mut st = boot_in(&fresh_dir());
    st.dispatch_settings(SettingsAction::SetNodeCustom(" http://127.0.0.1:1/api ".into()));
    assert_eq!(st.node_urls["regtest"], "http://127.0.0.1:1/api");
    assert_eq!(st.view.ui.status, "");
}

/// Boot makes no keychain call, so until Settings is opened the login taken
/// out of a saved URL is only in memory; a request must find it there.
#[test]
fn a_migrated_login_works_before_settings_is_opened() {
    let kc = Kc::start();
    let dir = fresh_dir();
    write_config_net(&dir, KC, "bitcoind+http://alice:Qzq@127.0.0.1:1");
    let mut st = boot_net(&dir, KC, true);
    assert_eq!(kc.login(), None, "boot stores nothing");
    assert_eq!(sent(&st), pair("alice", "Qzq"));
    st.refresh_node_health();
    assert_eq!(kc.login(), pair("alice", "Qzq"), "opening Settings saves it");
    assert!(st.keys.core_rpc_session_creds.is_empty() && st.core_rpc_migrate_pending.is_empty());
    assert_eq!(sent(&st), pair("alice", "Qzq"));
}

/// A `State` whose old store's URL held a login (alice), not saved yet.
fn with_a_pending_login() -> State {
    let mut st = boot_net(&fresh_dir(), KC, true);
    let dir = st.data_dir.clone();
    activate_legacy(&mut st, &dir, "bitcoind+http://alice:Qzq@127.0.0.1:1");
    assert!(st.core_rpc_migrate_pending.contains(KC), "the fixture has a login waiting");
    st
}

/// "Save credentials" on: the login in the keychain wins over one taken out of
/// a saved config, before and after Settings opens. Not over one from an old
/// notebook's URL: it was not entered for that node.
#[test]
fn a_saved_login_wins_over_a_migrated_one_for_the_same_node_only() {
    let kc = Kc::start();
    let dir = fresh_dir();
    write_config_net(&dir, KC, "bitcoind+http://alice:Qzq@127.0.0.1:1");
    for (mut st, want) in [(with_a_pending_login(), pair("alice", "Qzq")), (boot_net(&dir, KC, true), pair("bob", "old"))] {
        keychain::store_rpc_creds(KC, &old_login("bob", "old")).unwrap();
        assert!(st.core_rpc_migrate_pending.contains(KC));
        assert_eq!(sent(&st), want);
        st.refresh_node_health();
        assert_eq!(kc.login(), want);
        assert_eq!(sent(&st), want);
        assert!(st.keys.core_rpc_session_creds.is_empty() && st.core_rpc_migrate_pending.is_empty());
    }
}

/// "Save credentials" off: the login of this session stays when an old
/// notebook's URL has another one for the same node, not for another node.
#[test]
fn a_session_login_survives_an_old_notebook_with_the_same_node_only() {
    for (node, want) in [("http://127.0.0.1:1", ("bob", "old")), ("http://127.0.0.1:2", ("alice", "Qzq"))] {
        let dir = fresh_dir();
        let mut st = boot_in(&dir);
        let bob = keychain::RpcLogin { node: Some(node.into()), ..old_login("bob", "old") };
        st.keys.core_rpc_session_creds.insert("regtest".into(), bob);
        activate_legacy(&mut st, &dir, "bitcoind+http://alice:Qzq@127.0.0.1:1");
        assert_eq!(st.node_urls["regtest"], "bitcoind+http://127.0.0.1:1", "the URL still moves");
        st.refresh_node_health();
        assert!(st.core_rpc_migrate_pending.is_empty());
        assert_eq!(session(&st), Some(want));
    }
}

/// The in-memory keychain cannot fail, so the failing call is injected. A
/// failed read counts as a failure too: there may be a login to keep.
#[test]
fn a_login_that_cannot_be_saved_keeps_working_and_is_tried_again() {
    let kc = Kc::start();
    let mut st = with_a_pending_login();
    let stores = std::cell::Cell::new(0);
    for (load_ok, want) in [(true, 1), (false, 1), (true, 2)] {
        st.flush_core_rpc_migration_with(
            |_| if load_ok { Ok(None) } else { Err("locked".into()) },
            |_, _| {
                stores.set(stores.get() + 1);
                Err("no".into())
            },
        );
        assert_eq!(stores.get(), want, "one try per call, none after a failed read");
        assert_eq!(sent(&st), pair("alice", "Qzq"));
        assert_eq!(kc.login(), None);
    }
    st.refresh_node_health();
    assert_eq!(kc.login(), pair("alice", "Qzq"));
    assert!(st.keys.core_rpc_session_creds.is_empty() && st.core_rpc_migrate_pending.is_empty());
}

#[test]
fn a_new_login_is_not_overwritten_by_a_migrated_one() {
    let kc = Kc::start();
    for action in [
        SettingsAction::SetNodeCoreCreds("bob".into(), crate::Secret::from("new")),
        SettingsAction::SetNodeCustom("bitcoind+http://bob:new@127.0.0.1:1".into()),
        SettingsAction::SetNodeAddress("bob:new@127.0.0.1:1".into()),
    ] {
        keychain::delete_rpc_creds(KC).unwrap();
        let mut st = with_a_pending_login();
        st.dispatch_settings(action);
        assert_eq!(kc.login(), pair("bob", "new"));
        st.refresh_node_health();
        assert_eq!(kc.login(), pair("bob", "new"));
        assert_eq!(sent(&st), pair("bob", "new"));
        assert!(st.keys.core_rpc_session_creds.is_empty() && st.core_rpc_migrate_pending.is_empty());
    }
}

#[test]
fn a_cleared_login_does_not_come_back() {
    let kc = Kc::start();
    let mut st = with_a_pending_login();
    st.dispatch_settings(SettingsAction::SetNodeCoreCreds("".into(), crate::Secret::from("")));
    st.refresh_node_health();
    assert_eq!(kc.login(), None);
    assert_eq!(sent(&st), None);
    assert!(st.keys.core_rpc_session_creds.is_empty() && st.core_rpc_migrate_pending.is_empty());
}

/// A refused address: neither the log's `err=` text (the same string) nor the
/// status quotes the password.
#[test]
fn a_refused_address_quotes_no_piece_of_the_password() {
    for pw in PASSWORDS {
        for typed in [
            format!("alice:{pw}@127.0.0.1:nope"),
            format!("alice:{pw}@127.0.0.1:1/path"),
            format!("alice:{pw}@[::1]junk"),
            format!("alice:{pw}@"),
            format!("ftp://alice:{pw}@127.0.0.1:1"),
            format!("tcp://alice:{pw}@127.0.0.1:1"),
            format!("electrum+tcp://alice:{pw}@127.0.0.1:1"),
        ] {
            let err = compose_core_url(&typed, Network::Regtest).unwrap_err();
            assert_no_piece(&typed, pw, &err);
            let err = compose_electrum_url(&typed, Network::Regtest).unwrap_err();
            assert_no_piece(&typed, pw, &err);
        }
    }
}

#[test]
fn a_saved_bad_url_is_cleaned_at_boot_and_on_disk() {
    for pw in PASSWORDS {
        let dir = fresh_dir();
        write_config(&dir, &format!("bitcoind+http://alice:{pw}@127.0.0.1:1"));
        let st = boot_in(&dir);
        if pw == "7319/Wxw" {
            // Accepted: a saved `alice:7319/…` reads as a host, a port and a
            // path, and keeps the host it connected to before.
            assert_eq!(saved_url(&dir), "bitcoind+http://alice:7319");
            assert!(session(&st).is_none() && st.core_rpc_migrate_pending.is_empty());
            continue;
        }
        if pw == "Qzq@Wxw/Jkj" {
            // Accepted: `alice:Qzq@Wxw/…` reads as a login, a host and a path.
            assert_eq!(saved_url(&dir), "bitcoind+http://Wxw");
            assert_eq!(session(&st), Some(("alice", "Qzq")));
            continue;
        }
        assert_no_piece("saved config", pw, &config_text(&dir));
        assert_eq!(st.node_urls["regtest"], "bitcoind+http://127.0.0.1:1");
        assert_eq!(session(&st), Some(("alice", pw)));
        assert!(st.core_rpc_migrate_pending.contains("regtest"));
    }
}

/// What the old split left behind (`alice:Qzq@Wxw@host` was saved as
/// `Wxw@host`) has no `:`: there is no credential in it, but it is stripped,
/// in memory and on disk.
#[test]
fn a_saved_url_whose_userinfo_has_no_colon_is_rewritten() {
    let dir = fresh_dir();
    write_config(&dir, "bitcoind+http://Wxw@127.0.0.1:1");
    let st = boot_in(&dir);
    assert_no_piece("saved config", "Wxw", &config_text(&dir));
    assert_eq!(st.node_urls["regtest"], "bitcoind+http://127.0.0.1:1");
    assert!(session(&st).is_none() && st.core_rpc_migrate_pending.is_empty());
}

/// The keychain credential of 127.0.0.1:1 must not go to `b.invalid`, nor be
/// replaced by a made-up ("127.0.0.1", "1/wallet/a").
#[test]
fn a_saved_core_url_with_an_at_in_its_path_keeps_its_host() {
    let dir = fresh_dir();
    write_config(&dir, SAVED_WITH_PATH);
    let st = boot_in(&dir);
    assert_eq!(st.node_urls["regtest"], "bitcoind+http://127.0.0.1:1");
    assert_eq!(saved_url(&dir), "bitcoind+http://127.0.0.1:1");
    assert!(session(&st).is_none() && st.core_rpc_migrate_pending.is_empty());
}

/// With a login in front of that host: it is what the app sent there, so a Core
/// node keeps it; a plain http server keeps its path and takes no login.
#[test]
fn a_saved_url_with_a_login_and_an_at_in_its_path_keeps_its_host() {
    for (url, kept, login) in [
        ("bitcoind+http://alice:Qzq@127.0.0.1:1/wallet/a@b.invalid", "bitcoind+http://127.0.0.1:1", Some(("alice", "Qzq"))),
        ("electrum+tcp://alice:Qzq@127.0.0.1:1/x@b.invalid", "electrum+tcp://127.0.0.1:1", None),
        ("http://alice:Qzq@127.0.0.1:1/x@b.invalid", "http://127.0.0.1:1/x@b.invalid", None),
    ] {
        let dir = fresh_dir();
        write_config(&dir, url);
        let st = boot_in(&dir);
        assert_eq!(st.node_urls["regtest"], kept);
        assert_eq!(saved_url(&dir), kept);
        assert_eq!(session(&st), login, "{url}");
        assert_eq!(st.core_rpc_migrate_pending.contains("regtest"), login.is_some());
    }
}

/// The same for a saved Electrum server.
#[test]
fn a_saved_electrum_url_with_an_at_in_its_path_keeps_its_host() {
    let dir = fresh_dir();
    write_config(&dir, "electrum+tcp://127.0.0.1:1/x/a@b.invalid");
    let st = boot_in(&dir);
    assert_eq!(st.node_urls["regtest"], "electrum+tcp://127.0.0.1:1");
    assert_eq!(saved_url(&dir), "electrum+tcp://127.0.0.1:1");
    assert!(session(&st).is_none() && st.core_rpc_migrate_pending.is_empty());
}

#[test]
fn a_clean_saved_config_is_not_rewritten_at_boot() {
    for url in ["bitcoind+http://127.0.0.1:1", "http://127.0.0.1:3002/api@weird"] {
        let dir = fresh_dir();
        write_config(&dir, url);
        let before = config_text(&dir);
        let st = boot_in(&dir);
        assert_eq!(st.node_urls["regtest"], url);
        assert_eq!(config_text(&dir), before);
    }
}

/// Activate a notebook whose old store carries `url` as its node (`esplora`).
/// Returns the state and the store file.
fn activate_with_legacy_url(dir: &std::path::Path, url: &str) -> (State, PathBuf) {
    let mut st = boot_in(dir);
    let store = activate_legacy(&mut st, dir, url);
    (st, store)
}

pub(super) fn activate_legacy(st: &mut State, dir: &std::path::Path, url: &str) -> PathBuf {
    st.activate(ABANDON, false).expect("activate");
    let prefix = format!("store-{}-", st.network.as_str());
    let store = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.file_name().unwrap().to_str().unwrap().starts_with(&prefix))
        .expect("the store file");
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&store).unwrap()).unwrap();
    v["esplora"] = url.into();
    std::fs::write(&store, v.to_string()).unwrap();
    st.node_urls.clear();
    st.activate(ABANDON, false).expect("activate again");
    store
}

/// The node URL an old store carries moves into the config when its notebook
/// is activated; it goes through the same split.
#[test]
fn a_legacy_store_node_url_is_cleaned_when_it_moves_to_the_config() {
    // A plain http server takes no login, so that one is dropped.
    for (scheme, login) in [("bitcoind+http", Some(("alice", "Qzq/Wxw"))), ("http", None)] {
        let dir = fresh_dir();
        let (st, store) = activate_with_legacy_url(&dir, &format!("{scheme}://alice:Qzq/Wxw@127.0.0.1:1"));
        let clean = format!("{scheme}://127.0.0.1:1");
        assert_eq!(saved_url(&dir), clean);
        assert_eq!(st.node_urls["regtest"], clean);
        assert_no_piece("config", "Qzq/Wxw", &config_text(&dir));
        assert_no_piece("store", "Qzq/Wxw", &std::fs::read_to_string(&store).unwrap());
        assert_eq!(session(&st), login);
        assert_eq!(st.core_rpc_migrate_pending.contains("regtest"), login.is_some());
    }
}

#[test]
fn a_legacy_store_core_url_with_an_at_in_its_path_keeps_its_host() {
    let dir = fresh_dir();
    let (st, store) = activate_with_legacy_url(&dir, SAVED_WITH_PATH);
    assert_eq!(st.node_urls["regtest"], "bitcoind+http://127.0.0.1:1");
    assert_eq!(saved_url(&dir), "bitcoind+http://127.0.0.1:1");
    assert!(!std::fs::read_to_string(&store).unwrap().contains("b.invalid"));
    assert!(session(&st).is_none() && st.core_rpc_migrate_pending.is_empty());
}

#[test]
fn the_host_in_a_network_error_never_carries_userinfo() {
    for pw in PASSWORDS {
        assert_eq!(crate::app::util::host_of(&format!("bitcoind+http://alice:{pw}@127.0.0.1:1")), "127.0.0.1:1");
        if pw == "7319/Wxw" {
            continue; // `http://alice:7319/…` in plain http reads as a host and a port
        }
        let raw = format!("transport: error sending request for url (http://alice:{pw}@127.0.0.1:1/x): connection refused");
        assert_eq!(crate::app::util::friendly_net_err(&raw), "couldn't reach 127.0.0.1:1: connection refused");
    }
    assert_eq!(crate::app::util::host_of("https://mempool.example/testnet4/api"), "mempool.example");
    assert_eq!(crate::app::util::host_of(""), "your node");
}

/// Runs in a child process (see the next test) with stdout NOT captured. It
/// asserts nothing itself: a failed assertion would print the password.
#[test]
fn node_url_log_child() {
    if std::env::var("GRAFFITO_NODE_URL_CHILD").is_err() {
        return;
    }
    for pw in PASSWORDS {
        for prefix in ["bitcoind+http://", ""] { // "": refused by the custom field
            let mut st = boot_in(&fresh_dir());
            st.dispatch_settings(SettingsAction::SetNodeCustom(format!("{prefix}alice:{pw}@127.0.0.1:1")));
            st.dispatch_settings(SettingsAction::SetNodeAddress(format!("{prefix}alice:{pw}@127.0.0.1:1")));
            st.dispatch_settings(SettingsAction::SetNodeAddress(format!("{prefix}alice:{pw}@127.0.0.1:nope")));
        }
        let dir = fresh_dir();
        write_config(&dir, &format!("bitcoind+http://alice:{pw}@127.0.0.1:1"));
        boot_in(&dir);
    }
    for typed in AMBIGUOUS {
        let mut st = boot_in(&fresh_dir());
        st.dispatch_settings(SettingsAction::SetNodeCustom(typed.into()));
        st.dispatch_settings(SettingsAction::SetNodeAddress(typed.into()));
    }
    health_of_a_server_that_says(REPLY_ERROR);
    for typed in NO_HOST.into_iter().chain(HOSTLESS) {
        boot_in(&fresh_dir()).dispatch_settings(SettingsAction::SetNodeCustom(typed.into()));
    }
}

#[test]
fn no_log_line_carries_a_piece_of_the_password() {
    if std::env::var("GRAFFITO_NODE_URL_CHILD").is_ok() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "app::node_url_tests::node_url_log_child", "--nocapture", "--test-threads=1"])
        .env("GRAFFITO_NODE_URL_CHILD", "1")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "child failed: {text}");
    let count = |line: &str| text.lines().filter(|l| *l == line).count();
    let n = PASSWORDS.len();
    let stored = n - AMBIGUOUS_PASSWORDS.len();
    for l in text.lines().filter(|l| l.contains("cb: ")) {
        assert_no_piece("log line", "any", l);
    }
    assert_no_piece("log", "any", &text);
    for p in ["10.0.0.5", "weird", "3002"] {
        assert!(!text.contains(p), "{p:?} of a refused URL is in the log: {text}");
    }
    assert_eq!(count("cb: set-node-custom bitcoind+http://127.0.0.1:1"), stored);
    assert_eq!(text.matches("cb: set-node-custom ").count(), 2 * stored, "a URL and a login each");
    assert_eq!(count("cb: set-node-address bitcoind+http://127.0.0.1:1"), 2 * stored);
    assert_eq!(count("cb: core-rpc-migrate config-resaved"), n);
    assert_eq!(count("node-health: electrum error code=-32601"), 1);
    // Refused as unclear: AMBIGUOUS_PASSWORDS in each of the six actions above.
    let unclear = 6 * AMBIGUOUS_PASSWORDS.len() + 2 * AMBIGUOUS.len();
    assert_eq!(count(&format!("cb: set-node-address err={UNCLEAR}")), unclear);
    assert_eq!(text.matches("cb: set-node-address err=").count(), unclear + 3 * stored + NO_HOST.len() + HOSTLESS.len());
    assert_eq!(count(&format!("cb: set-node-address err={FULL}")), stored + NO_HOST.len() + HOSTLESS.len());
}

// ---- Block explorer address --------------------------------------------------

const EXPLORER: &str = "https://explorer.example";
const NO_EXPLORER_LOGIN: &str = "enter the address without a login";

fn explorer_link(st: &State) -> String {
    app_core::chain::explorer_tx_url(st.explorer_base().as_deref(), st.network, "ab12")
}

/// A config with two explorers and nothing else that boot would rewrite.
fn write_explorers(dir: &std::path::Path, regtest: &str) {
    let v = serde_json::json!({
        "network": "regtest", "compose": {},
        "explorers": { "regtest": regtest, "mainnet": "https://blockstream.info" },
    });
    std::fs::write(dir.join("config.json"), v.to_string()).unwrap();
}

fn saved_explorers(dir: &std::path::Path) -> serde_json::Value {
    serde_json::from_str::<serde_json::Value>(&config_text(dir)).unwrap()["explorers"].clone()
}

fn typed_explorers() -> Vec<String> {
    let mut all: Vec<String> = PASSWORDS
        .iter()
        .flat_map(|pw| ["https://", ""].map(|scheme| format!(" {scheme}alice:{pw}@other.example/base ")))
        .collect();
    all.extend(["https://alice@other.example", "https://alice:Qzq@", "https://other.example/Qzq@x"].map(String::from));
    all
}

#[test]
fn an_explorer_address_with_a_login_is_refused_and_leaves_no_trace() {
    for typed in typed_explorers() {
        for before in [None, Some(EXPLORER)] {
            let dir = fresh_dir();
            let mut st = boot_in(&dir);
            if let Some(url) = before {
                st.dispatch_settings(SettingsAction::SetExplorerCustom(url.into()));
            }
            st.save_config();
            let file = config_text(&dir);
            // The front ends mirror the field into the view before the action.
            st.view.settings.explorer_custom_text = typed.clone();
            st.dispatch_settings(SettingsAction::SetExplorerCustom(typed.clone()));
            assert_eq!(st.view.ui.status, format!("Block explorer: {NO_EXPLORER_LOGIN}"), "{typed}");
            assert_eq!(st.explorers.get("regtest").map(String::as_str), before, "{typed}");
            assert_eq!(config_text(&dir), file, "{typed}");
            assert_eq!(explorer_link(&st), before.map_or(String::new(), |b| format!("{b}/tx/ab12")), "{typed}");
            assert_eq!(st.view.settings.explorer_custom_text, before.unwrap_or(""), "{typed}");
            st.save_config();
            assert_no_piece("a later save", &typed, &config_text(&dir));
        }
    }
}

const ENTER_EXPLORER: &str = "enter a full address, e.g. https://mempool.space";
const HOSTLESS_EXPLORERS: [&str; 19] = [
    "https://", "https://:Qzq:3002", "node://:Qzq", ":Qzq", "/Qzq",
    // No host that a link can use, or a port that is not a number.
    "alice:Qzq", "https://alice:Qzq", "https://alice:Qzq/base", "https://alice:Qzq:3002", "alice Qzq", "https://Qzq?x",
    "https://Qzq%3Ax", "https://[Qzq]", "https://[fe80::1%Qzq]",
    // No scheme that a browser opens.
    "Qzq.example", "Qzq.example:3002/base", "node://Qzq", "bitcoind+http://Qzq", "http:/Qzq",
];

#[test]
fn an_explorer_address_without_a_host_is_refused_and_leaves_no_trace() {
    for typed in HOSTLESS_EXPLORERS {
        for before in [None, Some(EXPLORER)] {
            let dir = fresh_dir();
            let mut st = boot_in(&dir);
            if let Some(url) = before {
                st.dispatch_settings(SettingsAction::SetExplorerCustom(url.into()));
            }
            st.save_config();
            let file = config_text(&dir);
            st.view.settings.explorer_custom_text = typed.into();
            st.dispatch_settings(SettingsAction::SetExplorerCustom(typed.into()));
            assert_eq!(st.view.ui.status, format!("Block explorer: {ENTER_EXPLORER}"), "{typed}");
            assert_eq!(st.explorers.get("regtest").map(String::as_str), before, "{typed}");
            assert_eq!(config_text(&dir), file, "{typed}");
            assert_eq!(st.view.settings.explorer_custom_text, before.unwrap_or(""), "{typed}");
        }
    }
}

#[test]
fn an_explorer_address_without_a_login_is_stored_as_before() {
    for url in [EXPLORER, "http://127.0.0.1:3002/base/?a=b#c", "HTTPS://explorer.example", "https://[::1]:3002/base"] {
        let dir = fresh_dir();
        let mut st = boot_in(&dir);
        st.dispatch_settings(SettingsAction::SetExplorerCustom(format!("  {url} ")));
        assert_eq!(st.explorers["regtest"], url);
        assert_eq!(saved_explorers(&dir)["regtest"], url);
        assert_eq!(st.view.ui.status, "");
        // A boot keeps it, and does not write the file again.
        write_explorers(&dir, url);
        let file = config_text(&dir);
        assert_eq!(boot_in(&dir).explorers["regtest"], url);
        assert_eq!(config_text(&dir), file);
        st.dispatch_settings(SettingsAction::SetExplorerCustom(" ".into()));
        assert!(!st.explorers.contains_key("regtest"));
    }
}

#[test]
fn a_login_in_a_saved_explorer_address_is_removed_at_boot_and_on_disk() {
    let mut cases = vec![("https://alice:Qzq@".to_string(), None), ("alice:Qzq@/base".to_string(), None)];
    for pw in PASSWORDS {
        cases.push((format!("{}alice:{pw}@explorer.example", "https://"), Some(EXPLORER)));
        cases.push((format!("alice:{pw}@explorer.example"), Some("explorer.example")));
    }
    for (url, want) in cases {
        let dir = fresh_dir();
        write_explorers(&dir, &url);
        let mut st = boot_in(&dir);
        assert_eq!(st.explorers.get("regtest").map(String::as_str), want, "{url}");
        assert_eq!(explorer_link(&st), want.map_or(String::new(), |b| format!("{b}/tx/ab12")), "{url}");
        assert_no_piece("saved config", &url, &config_text(&dir));
        let saved = saved_explorers(&dir);
        assert_eq!(saved.get("regtest").and_then(|v| v.as_str()), want, "{url}");
        assert_eq!(saved["mainnet"], "https://blockstream.info", "{url}: another network's entry changed");
        assert!(st.keys.core_rpc_session_creds.is_empty() && st.core_rpc_migrate_pending.is_empty(), "{url}");
        st.load_backend_settings();
        assert_eq!(st.view.settings.explorer_custom_text, want.unwrap_or(""), "{url}");
    }
}

/// Runs in a child process, like `node_url_log_child`.
#[test]
fn explorer_url_log_child() {
    if std::env::var("GRAFFITO_EXPLORER_URL_CHILD").is_err() {
        return;
    }
    for typed in typed_explorers() {
        boot_in(&fresh_dir()).dispatch_settings(SettingsAction::SetExplorerCustom(typed.clone()));
        let dir = fresh_dir();
        write_explorers(&dir, typed.trim());
        boot_in(&dir);
    }
    boot_in(&fresh_dir()).dispatch_settings(SettingsAction::SetExplorerCustom(EXPLORER.into()));
    for typed in HOSTLESS_EXPLORERS {
        boot_in(&fresh_dir()).dispatch_settings(SettingsAction::SetExplorerCustom(typed.into()));
    }
}

#[test]
fn no_log_line_carries_a_piece_of_an_explorer_login() {
    if std::env::var("GRAFFITO_EXPLORER_URL_CHILD").is_ok() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "app::node_url_tests::explorer_url_log_child", "--nocapture", "--test-threads=1"])
        .env("GRAFFITO_EXPLORER_URL_CHILD", "1")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "child failed: {text}");
    assert_no_piece("log", "any", &text);
    assert!(!text.contains("other.example"), "a refused address is in the log: {text}");
    let count = |line: &str| text.lines().filter(|l| *l == line).count();
    let n = typed_explorers().len();
    assert_eq!(count(&format!("cb: set-explorer-custom err={NO_EXPLORER_LOGIN}")), n);
    assert_eq!(count("cb: explorer-login-removed config-resaved"), n);
    assert_eq!(count(&format!("cb: set-explorer-custom err={ENTER_EXPLORER}")), HOSTLESS_EXPLORERS.len());
    assert_eq!(count(&format!("cb: set-explorer-custom {EXPLORER}")), 1);
}

// ---- a host with a colon ------------------------------------------------------

/// A login typed without its `@` has a colon too many, or no port number. No
/// field saves it, and nothing on screen quotes it.
#[test]
fn a_host_with_a_colon_that_is_no_ipv6_address_is_refused() {
    let fields: [(&[&str], fn(String) -> SettingsAction); 3] = [
        (&["", "http://", "https://", "bitcoind+http://"], SettingsAction::SetNodeAddress),
        (&["", "tcp://", "electrum+tcp://"], SettingsAction::SetNodeElectrumAddress),
        (&["", "http://", "https://", "HTTP://", "bitcoind+http://", "electrum+tcp://"], SettingsAction::SetNodeCustom),
    ];
    for (prefixes, make) in fields {
        for prefix in prefixes {
            for rest in ["alice:s3cret:8332", "alice:s3cret", "alice:s3:cret:8332", "[alice:s3cret]:8332", "[alice:s3cret]", "alice:123:8332/"] {
                let dir = fresh_dir();
                let mut st = boot_in(&dir);
                st.dispatch_settings(make(format!("{prefix}{rest}")));
                let what = format!("{prefix}{rest}");
                assert!(!st.node_urls.contains_key("regtest"), "{what}: stored");
                assert!(!dir.join("config.json").exists() || !config_text(&dir).contains("alice"), "{what}: saved");
                let status = &st.view.ui.status;
                assert!(!status.is_empty() && !["alice", "s3", "cret", "123"].iter().any(|p| status.contains(p)), "{what}: {status}");
            }
        }
    }
}

#[test]
fn ipv6_plain_names_and_ports_are_still_accepted() {
    for (typed, stored) in [
        ("umbrel.local", "umbrel.local:18443"),
        ("umbrel.local:1", "umbrel.local:1"),
        ("127.0.0.1:1", "127.0.0.1:1"),
        ("[::1]", "[::1]:18443"),
        ("[::1]:1", "[::1]:1"),
        // The last group is the port when what is left is still an address.
        ("fe80::1:8332", "fe80::1:8332"),
        // Without a port.
        ("::1", "[::1]:18443"),
        ("2001:db8::5", "[2001:db8::5]:18443"),
    ] {
        let (url, _) = compose_core_url(typed, Network::Regtest).unwrap();
        assert_eq!(url, format!("bitcoind+http://{stored}"), "{typed}");
        let electrum = compose_electrum_url(typed, Network::Regtest).unwrap();
        assert_eq!(electrum, format!("electrum+tcp://{}", stored.replace(":18443", ":60401")), "{typed}");
        // What is stored works, and typed as shown it is stored the same.
        for url in [&url, &electrum] {
            app_core::chain::AnyTransport::new(url, None).unwrap();
        }
        assert_eq!(compose_core_url(&display_core_url(&url), Network::Regtest).unwrap().0, url);
        assert_eq!(compose_electrum_url(&display_electrum_url(&electrum), Network::Regtest).unwrap(), electrum);
        // Over HTTP an IPv6 address is stored in brackets; Electrum needs none.
        let bracketed = |s: &str| match s {
            "fe80::1:8332" => "[fe80::1]:8332".to_string(),
            "::1" | "2001:db8::5" => format!("[{s}]"),
            _ => s.to_string(),
        };
        for (custom, want) in [
            (format!("http://{typed}/api"), format!("http://{}/api", bracketed(typed))),
            (url, format!("bitcoind+http://{}", bracketed(stored))),
            (electrum.clone(), electrum),
        ] {
            let mut st = boot_in(&fresh_dir());
            st.dispatch_settings(SettingsAction::SetNodeCustom(custom.clone()));
            assert_eq!(st.node_urls.get("regtest"), Some(&want), "{custom}");
        }
    }
    // An Electrum server is not reached over HTTP: a zone stays.
    for (typed, stored) in [
        ("[fe80::1%en0]:1", "[fe80::1%en0]:1"),
        ("fe80::1%en0:1", "fe80::1%en0:1"),
        ("fe80::1%en0", "[fe80::1%en0]:60401"),
    ] {
        let url = compose_electrum_url(typed, Network::Regtest).unwrap();
        assert_eq!(url, format!("electrum+tcp://{stored}"));
        app_core::chain::AnyTransport::new(&url, None).unwrap();
        assert_eq!(compose_electrum_url(&display_electrum_url(&url), Network::Regtest).unwrap(), url);
        for make in [SettingsAction::SetNodeCustom as fn(String) -> SettingsAction, SettingsAction::SetNodeElectrumAddress] {
            let mut st = boot_in(&fresh_dir());
            st.dispatch_settings(make(url.clone()));
            assert_eq!(st.node_urls.get("regtest"), Some(&url));
        }
    }
}
