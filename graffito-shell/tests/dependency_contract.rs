//! Structural contract: the shell, with ALL features and for ALL targets, has
//! no UI toolkit anywhere in its dependency tree; with default features it
//! has neither a toolkit nor UniFFI.
//!
//! Asks `cargo tree` (the resolved graph, so a toolkit pulled in by any
//! transitive dependency counts, not just a direct one). `--target all`
//! covers the macOS, iOS and Android dependency sets in one go.

use std::process::Command;

/// Package names (first word of each `{p}` line) of the resolved tree.
fn packages(extra: &[&str]) -> Vec<String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo)
        .args(["tree", "--locked", "-p", "graffito-shell", "--prefix", "none", "--format", "{p}", "--target", "all"])
        .args(extra)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .expect("run cargo tree");
    assert!(
        out.status.success(),
        "cargo tree failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let text = String::from_utf8(out.stdout).expect("utf8");
    let names: Vec<String> =
        text.lines().filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect();
    assert!(names.iter().any(|n| n == "graffito-shell"), "parsed the wrong tree: {text}");
    names
}

fn toolkit(n: &str) -> bool {
    n == "slint" || n.starts_with("slint-") || n.starts_with("i-slint")
}

#[test]
fn no_toolkit_with_all_features() {
    let names = packages(&["--all-features"]);
    assert!(names.iter().any(|n| n == "app-core"), "--all-features must include the state machine");
    let bad: Vec<_> = names.iter().filter(|n| toolkit(n)).collect();
    assert!(bad.is_empty(), "UI toolkit in graffito-shell's dependency tree: {bad:?}");
}

#[test]
fn no_toolkit_with_the_app_feature_alone() {
    let names = packages(&["--features", "app"]);
    let bad: Vec<_> = names.iter().filter(|n| toolkit(n)).collect();
    assert!(bad.is_empty(), "UI toolkit behind the `app` feature: {bad:?}");
}

#[test]
fn default_features_stay_light() {
    let names = packages(&[]);
    let bad: Vec<_> = names.iter().filter(|n| toolkit(n) || n.starts_with("uniffi") || *n == "app-core").collect();
    assert!(bad.is_empty(), "default features must be toolkit-, UniFFI- and wallet-free: {bad:?}");
}
