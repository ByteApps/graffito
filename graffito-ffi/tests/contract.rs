//! The checked-in golden dump is the frozen bridge interface. Regenerate it
//! (deliberately, as its own pull request) with
//! `scripts/build-bridge.sh --contract`.

#[path = "../src/contract_dump.rs"]
mod contract_dump;

use graffito_shell::CONTRACT_VERSION;
use std::path::{Path, PathBuf};

const GOLDEN: &str = "contract/interface.txt";

/// The UniFFI metadata of the bridge: the newest rlib cargo built next to this
/// test executable for each of the two crates that export types (the shell's
/// metadata exists only in its `uniffi`-feature build, so a build without the
/// feature is skipped).
fn built_metadata() -> Vec<uniffi_meta::Metadata> {
    let exe = std::env::current_exe().unwrap();
    let deps = exe.parent().unwrap();
    let mut all = Vec::new();
    for prefix in ["libgraffito_ffi", "libgraffito_shell"] {
        let mut libs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(deps)
            .unwrap()
            .flatten()
            .filter(|e| {
                let n = e.file_name().to_string_lossy().into_owned();
                n.starts_with(prefix) && n.ends_with(".rlib")
            })
            .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap(), e.path()))
            .collect();
        libs.sort();
        libs.reverse();
        let found = libs
            .iter()
            .find_map(|(_, p)| contract_dump::metadata_of(p).ok().filter(|m| !m.is_empty()))
            .unwrap_or_else(|| panic!("no {prefix}*.rlib with UniFFI metadata next to the test executable"));
        all.extend(found);
    }
    all
}

fn golden() -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(GOLDEN)).expect("graffito-ffi/contract/interface.txt")
}

#[test]
fn interface_matches_golden_dump() {
    let now = contract_dump::dump(built_metadata(), CONTRACT_VERSION);
    let golden = golden();
    if now != golden {
        let first = now
            .lines()
            .zip(golden.lines())
            .enumerate()
            .find(|(_, (a, b))| a != b)
            .map(|(i, (a, b))| format!("line {}: built `{a}`, golden `{b}`", i + 1))
            .unwrap_or_else(|| {
                format!("built {} lines, golden {}", now.lines().count(), golden.lines().count())
            });
        panic!(
            "the bridge interface differs from {GOLDEN} ({first}). An intended change must be \
             additive or bump CONTRACT_VERSION, in its own PR: regenerate with \
             `scripts/build-bridge.sh --contract`."
        );
    }
}

#[test]
fn dump_names_the_contract_version() {
    assert_eq!(golden().lines().next().unwrap(), format!("contract_version {CONTRACT_VERSION}"));
}
