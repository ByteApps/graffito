//! Source check: an integration test here that can reach the keychain (any
//! `keychain::` path, a secret store, load, delete or reveal, an
//! `identity_exists` or `is_synced` probe, or a real driver, whose handlers
//! may) forces and asserts the in-memory backend first.
//! `GRAFFITO_KEYCHAIN_MEMORY=1` alone is ignored without the platform's test
//! hooks, so under `cargo test --release` such a test would reach the
//! developer's real keychain.
//!
//! The rule is per function: every function that makes such a call forces
//! and asserts before its first one, and every `#[test]` function in a file
//! that makes such a call forces and asserts itself (the driver is
//! process-wide, so it does not lean on another test having run first).

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("read tests dir") {
        let p = e.expect("dir entry").path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Each `fn` in `src`: (whether `#[test]` sits between the previous item
/// and it, its name, its body). Brace matching is naive, which is enough for
/// these files (their string literals keep braces balanced).
fn functions(src: &str) -> Vec<(bool, String, &str)> {
    let mut out = Vec::new();
    let mut prev_end = 0;
    let mut from = 0;
    while let Some(i) = src[from..].find("fn ").map(|i| i + from) {
        let word_start = i == 0 || !src.as_bytes()[i - 1].is_ascii_alphanumeric() && src.as_bytes()[i - 1] != b'_';
        let Some(open) = src[i..].find('{').map(|o| o + i) else { break };
        if !word_start || src[i..open].contains(';') {
            from = i + 3;
            continue;
        }
        let name: String = src[i + 3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        let mut depth = 0;
        let mut end = open;
        for (k, c) in src[open..].char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + k + 1;
                        break;
                    }
                }
                _ => {}
            }
        }
        let is_test = src[prev_end..i].contains("#[test]");
        out.push((is_test, name, &src[open..end]));
        prev_end = end;
        from = end;
    }
    out
}

/// The first `pat` in `s` not preceded by an identifier character.
fn find_word(s: &str, pat: &str) -> Option<usize> {
    s.match_indices(pat)
        .map(|(i, _)| i)
        .find(|&i| i == 0 || !matches!(s.as_bytes()[i - 1], b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'_'))
}

#[test]
fn every_keychain_reaching_test_forces_the_memory_backend_first() {
    // Built by concatenation, so this file does not match itself.
    let triggers = [
        concat!("keychain", "::"),
        concat!("store_", "secret"),
        concat!("load_", "secret"),
        concat!("delete_", "secret"),
        concat!("reveal_", "secret"),
        concat!("identity_", "exists"),
        concat!("is_", "synced"),
        concat!("Driver::", "start("),
    ];
    let force = concat!("force_memory_", "keychain();");
    let check = concat!("memory_keychain_", "forced()");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files = Vec::new();
    rust_files(&dir, &mut files);
    // Whole words only: `test_keychain::` (the force itself) is not a
    // `keychain::` path.
    let first_trigger = |s: &str| triggers.iter().filter_map(|t| find_word(s, t)).min();
    let (mut matched, mut fns_checked) = (0, 0);
    for f in files {
        // This file names the triggers in its docs; it reaches nothing.
        if f.file_name().is_some_and(|n| n == "keychain_tests_force_memory.rs") {
            continue;
        }
        let src = std::fs::read_to_string(&f).expect("read");
        if first_trigger(&src).is_none() {
            continue;
        }
        matched += 1;
        let file = f.strip_prefix(&dir).unwrap().display().to_string();
        for (is_test, name, body) in functions(&src) {
            let reaches = first_trigger(body);
            if !is_test && reaches.is_none() {
                continue;
            }
            fns_checked += 1;
            let limit = reaches.unwrap_or(body.len());
            let at = body.find(force).unwrap_or_else(|| panic!("tests/{file}: fn {name} does not call `{force}`"));
            assert!(at < limit, "tests/{file}: fn {name}: `{force}` must come before its first keychain-reaching call");
            let ok = body.find(check).unwrap_or_else(|| panic!("tests/{file}: fn {name} does not assert `{check}`"));
            assert!(ok < limit, "tests/{file}: fn {name}: assert `{check}` before its first keychain-reaching call");
        }
    }
    assert!(matched >= 4, "found only {matched} keychain-reaching test files: is the scan broken?");
    assert!(fns_checked >= 4, "checked only {fns_checked} functions: is the parser broken?");
}
