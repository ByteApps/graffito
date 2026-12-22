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

fn fresh_dir() -> PathBuf {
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
const KC: &str = "testnet4";
static KC_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Kc(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Kc {
    fn start() -> Self {
        let g = KC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        graffito_platform::force_memory_keychain();
        assert!(graffito_platform::memory_keychain_forced());
        keychain::delete_rpc_creds(KC).unwrap();
        Kc(g)
    }
    fn login(&self) -> Option<(String, String)> {
        keychain::load_rpc_creds(KC).unwrap().map(|(u, p)| (u, p.to_string()))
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

/// What a network request would send to the node of `KC`.
fn sent(st: &State) -> Option<(String, String)> {
    st.core_rpc_creds_for("bitcoind+http://127.0.0.1:1", Network::Testnet4).map(|(u, p)| (u, p.to_string()))
}

fn config_text(dir: &std::path::Path) -> String {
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

fn write_config_net(dir: &std::path::Path, net: &str, url: &str) {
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
    st.keys.core_rpc_session_creds.get("regtest").map(|(u, p)| (u.as_str(), p.as_str()))
}

/// The one password that makes a typed URL ambiguous (`alice:7319/…` reads as a
/// host, a port and a path), so the URL is refused.
const AMBIGUOUS_PASSWORD: &str = "7319/Wxw";
/// A valid `host[:port]`, a `/`, and an `@` after it: either a login whose
/// password holds a `/`, or a path that holds an `@`.
const AMBIGUOUS: [&str; 12] = [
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
];
const UNCLEAR: &str = "the address is unclear — enter the host and the login separately";
const NO_LOGIN: &str = "Bitcoin node address: saved without the login — this kind of server takes no username or password";

/// (what is pasted before `alice:…@`, what is stored) for the Custom field.
const CUSTOM: [(&str, &str); 3] = [
    ("bitcoind+http://", "bitcoind+http://127.0.0.1:1"),
    ("bitcoind+https://", "bitcoind+https://127.0.0.1:1"),
    ("", "127.0.0.1:1"),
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
    if pw == AMBIGUOUS_PASSWORD {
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
    for pw in PASSWORDS.into_iter().filter(|p| *p != AMBIGUOUS_PASSWORD) {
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

/// Nothing is guessed: no URL, no login, no change to the file, whether or not
/// "Save credentials" is on.
#[test]
fn an_ambiguous_typed_url_is_refused_and_leaves_no_trace() {
    let kc = Kc::start();
    for typed in AMBIGUOUS {
        for make in [SettingsAction::SetNodeCustom as fn(String) -> SettingsAction, SettingsAction::SetNodeAddress] {
            for save in [true, false] {
                let dir = fresh_dir();
                write_config_net(&dir, KC, "bitcoind+http://192.0.2.7:1");
                let mut st = boot_net(&dir, KC, save);
                let before = config_text(&dir);
                st.dispatch_settings(make(typed.into()));
                assert_eq!(st.view.ui.status, format!("Bitcoin node address: {UNCLEAR}"), "{typed}");
                assert_eq!(config_text(&dir), before, "{typed}");
                assert_eq!(st.node_urls[KC], "bitcoind+http://192.0.2.7:1", "{typed}");
                assert!(st.keys.core_rpc_session_creds.is_empty(), "{typed}");
                assert!(st.core_rpc_migrate_pending.is_empty(), "{typed}");
                assert_eq!(kc.login(), None, "{typed}");
            }
        }
    }
}

/// A server that is not Bitcoin Core takes no login: the URL is stored without
/// it, and the login saved for this network's Core node stays as it is.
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
        for save in [true, false] {
            keychain::store_rpc_creds(KC, "bob", "old").unwrap();
            let dir = fresh_dir();
            let mut st = boot_net(&dir, KC, save);
            if !save {
                st.keys.core_rpc_session_creds.insert(KC.into(), ("bob".into(), Zeroizing::new("old".into())));
            }
            st.dispatch_settings(SettingsAction::SetNodeCustom(typed.into()));
            assert_eq!(st.node_urls[KC], stored);
            assert_eq!(st.view.ui.status, NO_LOGIN, "{typed}");
            assert_no_piece(typed, "Qzq", &config_text(&dir));
            assert_eq!(kc.login(), pair("bob", "old"), "{typed}");
            assert_eq!(sent(&st), pair("bob", "old"), "{typed}");
            assert_eq!(st.keys.core_rpc_session_creds.contains_key(KC), !save, "{typed}");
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

fn activate_legacy(st: &mut State, dir: &std::path::Path, url: &str) -> PathBuf {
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
        for prefix in ["bitcoind+http://", ""] {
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
    let stored = n - 1; // all but AMBIGUOUS_PASSWORD
    for l in text.lines().filter(|l| l.contains("cb: ")) {
        assert_no_piece("log line", "any", l);
    }
    assert_no_piece("log", "any", &text);
    for p in ["10.0.0.5", "weird", "3002"] {
        assert!(!text.contains(p), "{p:?} of a refused URL is in the log: {text}");
    }
    assert_eq!(count("cb: set-node-custom bitcoind+http://127.0.0.1:1"), stored);
    assert_eq!(count("cb: set-node-custom 127.0.0.1:1"), stored);
    assert_eq!(count("cb: set-node-address bitcoind+http://127.0.0.1:1"), 2 * stored);
    assert_eq!(count("cb: core-rpc-migrate config-resaved"), n);
    // Refused as unclear: AMBIGUOUS_PASSWORD in each of the six actions above.
    let unclear = 6 + 2 * AMBIGUOUS.len();
    assert_eq!(count(&format!("cb: set-node-address err={UNCLEAR}")), unclear);
    assert_eq!(text.matches("cb: set-node-address err=").count(), unclear + 2 * stored);
}
