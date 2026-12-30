//! Every callback of every Slint global of `ui/globals.slint` has a variant
//! in the matching action enum, and no variant is orphaned. A new
//! `callback foo-bar(...)` in `ui/globals.slint` fails this test until
//! `UiAction::FooBar` (etc.) exists.

use std::collections::BTreeSet;

const GLOBALS: &str = include_str!("../../ui/globals.slint");
const ACTIONS: &str = include_str!("../src/action.rs");

fn camel(kebab: &str) -> String {
    kebab
        .split('-')
        .map(|p| {
            let mut c = p.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        })
        .collect()
}

/// Callback names (CamelCase) declared inside `export global <name> {`.
fn callbacks(global: &str) -> BTreeSet<String> {
    let head = format!("export global {global} {{");
    let start = GLOBALS.find(&head).unwrap_or_else(|| panic!("global {global} not found"));
    let body = &GLOBALS[start + head.len()..];
    let end = body.find("\nexport ").unwrap_or(body.len());
    let mut out = BTreeSet::new();
    for line in body[..end].lines() {
        let t = line.trim_start();
        let t = t.strip_prefix("pure ").unwrap_or(t);
        if let Some(rest) = t.strip_prefix("callback ") {
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '-').collect();
            out.insert(camel(&name));
        }
    }
    out
}

/// Variant names of `pub enum <name> {` (depth-1 identifiers).
fn variants(en: &str) -> BTreeSet<String> {
    let head = format!("pub enum {en} {{");
    let start = ACTIONS.find(&head).unwrap_or_else(|| panic!("enum {en} not found"));
    let body = &ACTIONS[start + head.len()..];
    let end = body.find("\n}").expect("enum end");
    let mut out = BTreeSet::new();
    for line in body[..end].lines() {
        if line.starts_with("    ") && !line.starts_with("     ") && !line.trim_start().starts_with("//") {
            let name: String = line.trim().chars().take_while(|c| c.is_alphanumeric()).collect();
            if !name.is_empty() {
                out.insert(name);
            }
        }
    }
    out
}

/// Variants with no Slint callback behind them: native-only actions (no
/// Slint control exists; the shell handler reuses an existing one).
fn native_only(global: &str) -> &'static [&'static str] {
    match global {
        "Onboarding" => &["DoorCreateDevice", "DoorCreateDice", "DoorCreateWithSalt", "DoorCreateDiceMixed"],
        "Dice" => &["DiceUseOnly", "DiceUseMixed"],
        "Home" => &["ShowOnlySenders"],
        "ImportKey" => &["ImportFieldLeft"],
        "PayFrom" => &["RescanWallet"],
        // The "Block screenshots" switch exists only in the native apps (the Slint app's capture rules are unchanged),
        // "Ask to unlock" only in the Android one. The Slint app reaches its contacts from the picker only.
        "Settings" => &["SetBlockScreenshots", "SetAskToUnlock", "OpenContacts"],
        "Ui" => &["OpenQrZoom", "SetPublicKeyRowExpanded", "SelectTab", "OpenResetConfirm", "OpenPqExportPrivateConfirm", "OpenDiceClearConfirm", "OpenPqBackupConfirm", "SetCanAskToUnlock", "ImportQuestionAccept", "ImportQuestionCancel", "RefreshCloudBackup", "ConfirmReplaceCloudBackup", "RemoveOtherCloudBackup", "ConfirmRemoveOtherCloudBackup", "AnswerCloudBackupAsk", "KeepCloudBackupOff", "CancelCloudBackupQuestion", "ConfirmRestore", "CancelRestore"],
        _ => &[],
    }
}

fn check(global: &str, en: &str, extra: &[&str]) {
    let cbs = callbacks(global);
    let mut vs = variants(en);
    assert!(!cbs.is_empty(), "no callbacks parsed for {global}");
    let missing: Vec<_> = cbs.difference(&vs).collect();
    assert!(missing.is_empty(), "{global} callbacks without a {en} variant: {missing:?}");
    for e in extra {
        vs.remove(*e);
    }
    let orphan: Vec<_> = vs.difference(&cbs).collect();
    assert!(orphan.is_empty(), "{en} variants with no {global} callback: {orphan:?}");
}

/// Every `export global` name in `ui/globals.slint`.
fn all_globals() -> Vec<String> {
    GLOBALS
        .lines()
        .filter_map(|l| l.strip_prefix("export global "))
        .filter_map(|r| r.split_whitespace().next())
        .map(str::to_string)
        .collect()
}

#[test]
fn every_global_with_callbacks_has_a_complete_action_enum() {
    let globals = all_globals();
    assert!(globals.len() >= 30, "parsed {} globals", globals.len());
    let mut with_cbs = 0;
    for g in &globals {
        let en = format!("{g}Action");
        if callbacks(g).is_empty() {
            assert!(
                !ACTIONS.contains(&format!("pub enum {en} {{")),
                "{en} exists but {g} has no callbacks"
            );
        } else {
            with_cbs += 1;
            check(g, &en, native_only(g));
        }
    }
    assert!(with_cbs >= 26, "only {with_cbs} globals with callbacks");
}

#[test]
fn top_level_action_wraps_every_action_enum() {
    let mut top = variants("Action");
    // The one group of pages that Slint does not have.
    assert!(top.remove("Nbk") && ACTIONS.contains("pub enum NbkAction {"), "Action::Nbk");
    let expected: BTreeSet<String> = all_globals()
        .into_iter()
        .filter(|g| !callbacks(g).is_empty())
        .collect();
    assert_eq!(top, expected, "Action variants vs globals with callbacks");
    for g in &expected {
        assert!(
            ACTIONS.contains(&format!("pub enum {g}Action {{")),
            "Action::{g} wraps a missing {g}Action"
        );
    }
}
