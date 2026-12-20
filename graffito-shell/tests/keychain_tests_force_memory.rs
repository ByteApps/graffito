//! Source check: an integration test here that can reach the keychain (it
//! stores a secret, or starts a real driver, whose handlers may) forces and
//! asserts the in-memory backend first. `GRAFFITO_KEYCHAIN_MEMORY=1` alone is
//! ignored without the platform's test hooks, so under `cargo test --release`
//! such a test would write the developer's real keychain.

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

#[test]
fn every_keychain_reaching_test_forces_the_memory_backend_first() {
    // Built by concatenation, so this file does not match itself.
    let triggers = [concat!("store_", "secret"), concat!("Driver::", "start(")];
    let force = concat!("force_memory_", "keychain();");
    let check = concat!("memory_keychain_", "forced()");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files = Vec::new();
    rust_files(&dir, &mut files);
    let mut checked = 0;
    for f in files {
        let src = std::fs::read_to_string(&f).expect("read");
        let Some(first) = triggers.iter().filter_map(|t| src.find(t)).min() else { continue };
        checked += 1;
        let name = f.strip_prefix(&dir).unwrap().display();
        let at = src.find(force).unwrap_or_else(|| panic!("tests/{name}: reaches the keychain without `{force}`"));
        assert!(at < first, "tests/{name}: `{force}` must come before the first keychain-reaching call");
        let ok = src.find(check).unwrap_or_else(|| panic!("tests/{name}: must assert `{check}`"));
        assert!(ok < first, "tests/{name}: assert `{check}` before the first keychain-reaching call");
    }
    assert!(checked >= 4, "found only {checked} keychain-reaching test files: is the scan broken?");
}
