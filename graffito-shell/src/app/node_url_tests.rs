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

/// The real boot path, with "Save credentials" off so that no test here has a
/// reason to touch a keychain.
fn boot_in(dir: &std::path::Path) -> State {
    let mut st = boot_state(
        Arc::new(TestHost::new()),
        BootOptions { data_dir: Some(dir.to_path_buf()), network: Some("regtest".into()), ..Default::default() },
    );
    st.core_rpc_save_creds.insert("regtest".into(), false);
    st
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
    // With a "compose" object, or boot rewrites the file for another reason
    // (`compose-defaults-migrate`) and hides a missing rewrite here.
    let v = serde_json::json!({ "network": "regtest", "compose": {}, "nodes": { "regtest": url } });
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
    assert_no_piece(&what, pw, &config_text(&dir));
    assert_eq!(st.node_urls.get("regtest").map(String::as_str), Some(stored), "{what} {pw}");
    assert_no_piece(&what, pw, &st.view.ui.status);
    assert_eq!(session(&st), Some(("alice", pw)), "{what}: the credential is kept whole");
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
    for pw in PASSWORDS {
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
    st.activate(ABANDON, false).expect("activate");
    let store = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.file_name().unwrap().to_str().unwrap().starts_with("store-regtest-"))
        .expect("the store file");
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&store).unwrap()).unwrap();
    v["esplora"] = url.into();
    std::fs::write(&store, v.to_string()).unwrap();
    st.node_urls.clear();
    st.activate(ABANDON, false).expect("activate again");
    (st, store)
}

/// The node URL an old store carries moves into the config when its notebook
/// is activated; it goes through the same split.
#[test]
fn a_legacy_store_node_url_is_cleaned_when_it_moves_to_the_config() {
    let dir = fresh_dir();
    let (st, store) = activate_with_legacy_url(&dir, "http://alice:Qzq/Wxw@127.0.0.1:1");
    assert_eq!(saved_url(&dir), "http://127.0.0.1:1");
    assert_eq!(st.node_urls["regtest"], "http://127.0.0.1:1");
    assert_no_piece("config", "Qzq/Wxw", &config_text(&dir));
    assert_no_piece("store", "Qzq/Wxw", &std::fs::read_to_string(&store).unwrap());
    assert_eq!(session(&st), Some(("alice", "Qzq/Wxw")));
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
    for l in text.lines().filter(|l| l.contains("cb: ")) {
        assert_no_piece("log line", "any", l);
    }
    assert_no_piece("log", "any", &text);
    assert_eq!(count("cb: set-node-custom bitcoind+http://127.0.0.1:1"), n);
    assert_eq!(count("cb: set-node-custom 127.0.0.1:1"), n);
    assert_eq!(count("cb: set-node-address bitcoind+http://127.0.0.1:1"), 2 * n);
    assert_eq!(count("cb: core-rpc-migrate config-resaved"), n);
    assert_eq!(text.matches("cb: set-node-address err=").count(), 2 * n);
}
