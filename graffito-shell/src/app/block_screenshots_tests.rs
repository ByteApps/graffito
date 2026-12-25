//! Settings → "Block screenshots": one app-wide switch. With no saved choice
//! it is ON in a native Android release build and OFF in a debug / test
//! build and every other front end (Sal, 2026-12-18); persisted in `config.json` and published as
//! `SettingsView::block_screenshots` (the native front ends gate every
//! capture-blocking surface on it).

use super::boot::{block_screenshots_from_config, boot_state, BootOptions};
use super::*;
use crate::{SettingsAction, TestHost};
use std::sync::Arc;

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A private, empty data directory for one test.
fn fresh_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "graffito-block-screenshots-tests-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The real boot path on [dir] (no keychain, no network).
fn boot_in(dir: &std::path::Path) -> State {
    boot_state(
        Arc::new(TestHost::new()),
        BootOptions { data_dir: Some(dir.to_path_buf()), network: Some("regtest".into()), ..Default::default() },
    )
}

fn saved_config(dir: &std::path::Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).unwrap()).unwrap()
}

#[test]
fn parser_reads_a_saved_choice_and_otherwise_the_build_default() {
    for default in [false, true] {
        // No saved choice (missing key, null, a wrong type): the build default.
        assert_eq!(block_screenshots_from_config(&serde_json::Value::Null, default), default);
        assert_eq!(block_screenshots_from_config(&serde_json::json!({}), default), default);
        assert_eq!(block_screenshots_from_config(&serde_json::json!({ "block_screenshots": null }), default), default);
        assert_eq!(block_screenshots_from_config(&serde_json::json!({ "block_screenshots": "true" }), default), default);
        assert_eq!(block_screenshots_from_config(&serde_json::json!({ "block_screenshots": 1 }), default), default);
        // A saved choice wins over either default.
        assert!(!block_screenshots_from_config(&serde_json::json!({ "block_screenshots": false }), default));
        assert!(block_screenshots_from_config(&serde_json::json!({ "block_screenshots": true }), default));
    }
}

/// The real boot path with a release build's default (on).
fn boot_release(dir: &std::path::Path) -> State {
    boot_state(
        Arc::new(TestHost::new()),
        BootOptions {
            data_dir: Some(dir.to_path_buf()),
            network: Some("regtest".into()),
            block_screenshots_default: true,
            ..Default::default()
        },
    )
}

#[test]
fn a_fresh_release_install_blocks_screenshots() {
    let dir = fresh_dir();
    let st = boot_release(&dir);
    assert!(st.block_screenshots, "a release build with no saved choice must block screenshots");
    assert!(st.view.settings.block_screenshots, "the published view must say on");
}

#[test]
fn a_saved_off_survives_a_release_build() {
    let dir = fresh_dir();
    std::fs::write(dir.join("config.json"), serde_json::json!({ "network": "regtest", "block_screenshots": false }).to_string())
        .unwrap();
    let st = boot_release(&dir);
    assert!(!st.block_screenshots, "an explicit off must never be overridden by the release default");
    assert!(!st.view.settings.block_screenshots);
}

#[test]
fn an_existing_release_config_without_the_key_turns_on() {
    let dir = fresh_dir();
    std::fs::write(dir.join("config.json"), serde_json::json!({ "network": "regtest", "terms_accepted": true }).to_string())
        .unwrap();
    let st = boot_release(&dir);
    assert!(st.terms_accepted, "the fixture config was read");
    assert!(st.block_screenshots, "no saved choice: the release default applies");
}

#[test]
fn a_fresh_debug_install_boots_with_screenshots_allowed() {
    let dir = fresh_dir();
    assert!(!dir.join("config.json").exists());
    let st = boot_in(&dir);
    assert!(!st.block_screenshots, "a fresh debug / test install must not block screenshots");
    assert!(!st.view.settings.block_screenshots, "the published view must say off");
    // And the default view (fixtures, a front end before its first read) says off too.
    assert!(!crate::Views::default().settings.block_screenshots);
}

#[test]
fn an_existing_debug_config_without_the_key_boots_off() {
    // A config.json as written before the setting existed: other settings, no "block_screenshots".
    let dir = fresh_dir();
    std::fs::write(
        dir.join("config.json"),
        serde_json::json!({
            "network": "regtest", "account": 0, "index": 0, "terms_accepted": true, "auto_unlock": true,
        })
        .to_string(),
    )
    .unwrap();
    let st = boot_in(&dir);
    assert!(st.terms_accepted && st.auto_unlock, "the fixture config was read");
    assert!(!st.block_screenshots, "a debug / test build keeps the off default");
    assert!(!st.view.settings.block_screenshots);
}

#[test]
fn the_toggle_persists_across_a_reload_both_ways() {
    let dir = fresh_dir();
    let mut st = boot_in(&dir);
    st.dispatch_settings(SettingsAction::SetBlockScreenshots(true));
    assert!(st.block_screenshots && st.view.settings.block_screenshots, "on at once, in state and view");
    assert_eq!(saved_config(&dir)["block_screenshots"], serde_json::json!(true));
    assert_eq!(st.config_payload()["block_screenshots"], serde_json::json!(true));
    drop(st);

    let mut st = boot_in(&dir);
    assert!(st.block_screenshots, "on survives a restart");
    assert!(st.view.settings.block_screenshots, "and is published at boot");

    st.dispatch_settings(SettingsAction::SetBlockScreenshots(false));
    assert!(!st.block_screenshots && !st.view.settings.block_screenshots);
    assert_eq!(saved_config(&dir)["block_screenshots"], serde_json::json!(false));
    drop(st);

    let st = boot_in(&dir);
    assert!(!st.block_screenshots, "off survives a restart");
    assert!(!st.view.settings.block_screenshots);
}

#[test]
fn another_settings_save_keeps_the_choice() {
    // Any other config write (here: the chunk setting) re-serialises the whole payload; the choice rides along.
    let dir = fresh_dir();
    let mut st = boot_in(&dir);
    st.dispatch_settings(SettingsAction::SetBlockScreenshots(true));
    st.dispatch_settings(SettingsAction::SetChunk("50".into()));
    assert_eq!(saved_config(&dir)["chunk"], serde_json::json!(50), "the chunk write happened");
    assert_eq!(saved_config(&dir)["block_screenshots"], serde_json::json!(true));
}

/// Runs in a child process (see the next test) with stdout NOT captured.
#[test]
fn block_screenshots_log_child() {
    if std::env::var("GRAFFITO_BLOCK_SHOTS_CHILD").is_err() {
        return;
    }
    let dir = fresh_dir();
    let mut st = boot_in(&dir);
    st.dispatch_settings(SettingsAction::SetBlockScreenshots(true));
    st.dispatch_settings(SettingsAction::SetBlockScreenshots(false));
}

#[test]
fn the_toggle_logs_on_and_off() {
    if std::env::var("GRAFFITO_BLOCK_SHOTS_CHILD").is_ok() {
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe)
        .args(["--exact", "app::block_screenshots_tests::block_screenshots_log_child", "--nocapture", "--test-threads=1"])
        .env("GRAFFITO_BLOCK_SHOTS_CHILD", "1")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "child failed: {text}");
    let on = text.find("cb: block-screenshots on").unwrap_or_else(|| panic!("no 'on' line:\n{text}"));
    let off = text.find("cb: block-screenshots off").unwrap_or_else(|| panic!("no 'off' line:\n{text}"));
    assert!(on < off, "on then off, in order:\n{text}");
}

// ---- Fable B1 (2026-12-18): an unrelated save must never freeze the build
// default into a "choice". `config_payload` writes the key only after the
// user flipped the switch.

#[test]
fn an_unrelated_save_never_writes_the_build_default() {
    let dir = fresh_dir();
    let mut st = boot_in(&dir); // debug default: off
    st.dispatch_settings(SettingsAction::SetChunk("50".into()));
    let saved = saved_config(&dir);
    assert_eq!(saved["chunk"], serde_json::json!(50), "the chunk write happened");
    assert!(saved.get("block_screenshots").is_none(), "no choice was made, so nothing is saved: {saved}");
    drop(st);
    // The same config under a release build: the release default applies.
    let st = boot_release(&dir);
    assert!(st.block_screenshots, "an unchosen debug default must not carry into a release build");
}

#[test]
fn a_boot_migration_resave_never_writes_the_build_default() {
    // A legacy top-level "pq_mlkem_off" makes boot migrate and resave config.json.
    let dir = fresh_dir();
    std::fs::write(dir.join("config.json"), serde_json::json!({ "network": "regtest", "pq_mlkem_off": true }).to_string())
        .unwrap();
    let before = std::fs::read_to_string(dir.join("config.json")).unwrap();
    let st = boot_in(&dir);
    drop(st);
    let after = saved_config(&dir);
    assert_ne!(before, after.to_string(), "boot did resave (otherwise this test proves nothing)");
    assert!(after.get("block_screenshots").is_none(), "a migration resave saved the default: {after}");
    let st = boot_release(&dir);
    assert!(st.block_screenshots);
}

#[test]
fn the_choice_is_written_only_once_made() {
    let dir = fresh_dir();
    let mut st = boot_release(&dir);
    assert!(st.config_payload().get("block_screenshots").is_none());
    st.dispatch_settings(SettingsAction::SetBlockScreenshots(false));
    assert_eq!(saved_config(&dir)["block_screenshots"], serde_json::json!(false));
    st.dispatch_settings(SettingsAction::SetChunk("50".into()));
    assert_eq!(saved_config(&dir)["block_screenshots"], serde_json::json!(false), "the choice rides along later saves");
}
