//! Source contracts between the Slint adapter and the native driver
//! (`graffito-shell/src/driver.rs`). They fail when one side drifts.

use graffito_shell::input::NOT_UI_WRITTEN;
use graffito_shell::ViewInput;

/// Every `v.<section>.<field> = ...` that `sync_in` (`pull_inout`) reads from
/// the window must be a `ViewInput` variant, or be listed as not UI-written.
#[test]
fn every_field_sync_in_reads_has_a_view_input_or_a_reason() {
    let src = include_str!("../shell_sync.rs");
    let a = src.find("pub(crate) fn pull_inout").expect("pull_inout");
    let b = src[a..].find("/// Copy the `in-out`").expect("copy_inout doc") + a;
    let body = &src[a..b];
    let mut read = Vec::new();
    for line in body.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("v.") {
            if let Some((path, _)) = rest.split_once(" = ") {
                read.push(path.to_string());
            }
        }
    }
    assert!(read.len() > 100, "parsed only {} fields: the pattern broke", read.len());
    let exempt: Vec<&str> = NOT_UI_WRITTEN.iter().map(|(f, _)| *f).collect();
    let missing: Vec<&String> = read
        .iter()
        .filter(|f| !ViewInput::FIELDS.contains(&f.as_str()) && !exempt.contains(&f.as_str()))
        .collect();
    assert!(missing.is_empty(), "sync_in reads fields with no ViewInput variant: {missing:?}");
    // And nothing stale on the other side.
    let stale: Vec<&&str> = ViewInput::FIELDS.iter().filter(|f| !read.iter().any(|r| r == **f)).collect();
    assert!(stale.is_empty(), "ViewInput variants for fields sync_in no longer reads: {stale:?}");
}

/// The start-up steps `run()` performs and the driver's `startup()` must
/// both perform. Not deduplicated on purpose (the Slint path stays as is);
/// this keeps them from drifting apart.
#[test]
fn run_and_driver_startup_contain_the_same_steps() {
    let run = include_str!("../lib.rs");
    let run = &run[run.find("pub fn run(").expect("run()")..];
    let drv = include_str!("../../graffito-shell/src/driver.rs");
    // The steps that reach a key live in `boot_keys.rs`, behind the entry points
    // `startup()` calls: each call must be in `startup()`, and its step in either file.
    let startup = &drv[drv.find("fn startup(").expect("startup()")..];
    let startup = &startup[..startup.find("\n}\n").expect("the end of startup()")];
    for entry in ["boot_identity_from_env(st)", "unlock_saved(ctx, st.asks_to_unlock())", "probe_saved(ctx)", "sync_status(ctx)", "watch_icloud(&ctx.poster)"] {
        assert!(startup.contains(&format!("boot_keys::{entry}")), "startup() must call boot_keys::{entry}");
    }
    let keys = include_str!("../../graffito-shell/src/app/boot_keys.rs");
    let keys = &keys[..keys.find("#[cfg(test)]\nmod ").expect("the test module")];
    let drv = format!("{drv}\n{keys}");
    let steps = [
        "view.ui.apple_platform = cfg!(target_vendor = \"apple\")",
        "view.ui.desktop_platform = cfg!(target_os = \"macos\")",
        "\"Face ID\"",
        "\"biometrics\"",
        "quantum_keys.pq_desc_512 = card(",
        "quantum_keys.pq_desc_768 = card(",
        "quantum_keys.pq_desc_1024 = card(",
        "app_key_env()",
        ".activate(&m, false)",
        "ensure_notebook(",
        "update_home()",
        "update_notebook_list()",
        "Route::Notebooks",
        "refresh_async()",
        "spending_refresh_async()",
        "load_secret_protected(",
        "identity_exists(KEYCHAIN_ACCOUNT)",
        "cb: probe saved-key=",
        "is_synced(KEYCHAIN_ACCOUNT)",
        "icloud_available()",
        "view.ui.icloud_enabled = ",
        "disclaimer_body = DISCLAIMER",
        // The first-run Terms gate: one shared State call in both paths.
        "enter_first_run_terms()",
        "view.modals.ready = true",
        "start_observer(",
        "apply_icloud_contacts_merge()",
    ];
    for s in steps {
        assert!(run.contains(s), "run() lost start-up step {s:?}");
        assert!(drv.contains(s), "driver startup() lacks start-up step {s:?}");
    }
    // The 60 s auto-refresh body, and the restore door, live elsewhere in each.
    assert!(run.contains("cb: auto-refresh") && include_str!("../../graffito-shell/src/driver.rs").contains("cb: auto-refresh"));
    assert!(run.contains("cb: restore-saved-key") && include_str!("../../graffito-shell/src/driver.rs").contains("cb: restore-saved-key"));
}

/// The driver looks for the saved quantum key after every tap. The Slint app has
/// no driver: the wrapper of its callbacks does, before it repaints.
#[test]
fn both_front_ends_look_for_the_quantum_key_after_a_tap() {
    let lib = include_str!("../lib.rs");
    let cb = &lib[lib.find("macro_rules! cb {").expect("the cb! macro")..];
    let cb = &cb[..cb.find("\n    }\n").expect("the end of cb!")];
    let at = |s: &str| cb.find(s).unwrap_or_else(|| panic!("cb! lost {s}"));
    assert!(at("$body\n") < at("\n                $s.look_for_quantum_key_after_tap();"));
    assert!(at("\n                $s.look_for_quantum_key_after_tap();") < at("$s.sync_out(&$w);"));
    let drv = include_str!("../../graffito-shell/src/driver.rs");
    assert!(drv.contains("        self.look_for_quantum_key(ctx);\n"));
    // An unread notebook file is tried again before the tap; a save that was
    // left out is said after it.
    assert!(at("$s.sync_in(&$w);") < at("$s.retry_unread_store();") && at("$s.retry_unread_store();") < at("$body\n"));
    assert!(at("$body\n") < at("$s.say_if_not_saved();") && at("$s.say_if_not_saved();") < at("$s.sync_out(&$w);"));
}

/// A code of another type must not end or block the scan of an account.
#[test]
fn the_slint_account_scan_takes_account_codes_only() {
    let lib = include_str!("../lib.rs");
    assert!(lib.contains("UrDecoder::for_accounts()") && !lib.contains("ur::UrDecoder::new()"));
}

#[test]
fn the_slint_drain_path_has_no_catch_unwind() {
    let src = include_str!("../../graffito-shell/src/app/pending.rs");
    let a = src.find("pub fn drain_pending(").expect("drain_pending");
    let b = src.find("/// [`State::drain_pending`] for the native driver").expect("isolated drain doc");
    assert!(a < b);
    assert!(!src[a..b].contains("catch_unwind"), "Slint's drain_pending must stay fail-stop");
    // Slint's apply-pending path uses the plain one.
    let lib = include_str!("../lib.rs");
    assert!(!lib.contains("drain_pending_isolated"), "the Slint adapter must not use the isolated drain");
}
