//! The checked-in golden dump is the frozen bridge interface. Regenerate it
//! (deliberately, as its own pull request) with
//! `scripts/build-bridge.sh --contract`.

#[path = "../src/contract_dump.rs"]
mod contract_dump;

use graffito_shell::CONTRACT_VERSION;
use std::path::{Path, PathBuf};

const GOLDEN: &str = "contract/interface.txt";

/// The directories cargo may have put `package`'s rlibs in, given this test
/// executable's own directory. Cargo has two build-dir layouts:
///
/// - the flat one (cargo up to 1.9x): every unit of a profile lands in
///   `<profile>/deps/`, test executables included, so the rlibs sit next to
///   the executable;
/// - the per-unit one (current stable, e.g. 1.100): each unit gets
///   `<profile>/build/<package>/<hash>/out/`, so the executable is in
///   `build/graffito-ffi/<hash>/out/` and `package`'s rlibs are in its own
///   `build/<package>/*/out/` directories.
///
/// Both are searched, so the test reads the same rlibs on either toolchain.
fn rlib_dirs(exe_dir: &Path, package: &str) -> Vec<PathBuf> {
    let mut dirs = vec![exe_dir.to_path_buf()];
    let build = exe_dir
        .parent()
        .and_then(Path::parent)
        .filter(|_| exe_dir.file_name().is_some_and(|n| n == "out"))
        .and_then(Path::parent)
        .filter(|b| b.file_name().is_some_and(|n| n == "build"));
    if let Some(units) = build.map(|b| b.join(package)).and_then(|p| std::fs::read_dir(p).ok()) {
        dirs.extend(units.flatten().map(|u| u.path().join("out")).filter(|o| o.is_dir()));
    }
    dirs
}

/// The UniFFI metadata of the bridge: the newest rlib cargo built for each of
/// the two crates that export types (the shell's metadata exists only in its
/// `uniffi`-feature build, so a build without the feature is skipped).
fn built_metadata() -> Vec<uniffi_meta::Metadata> {
    let exe = std::env::current_exe().unwrap();
    let exe_dir = exe.parent().unwrap();
    let mut all = Vec::new();
    for (package, prefix) in [("graffito-ffi", "libgraffito_ffi"), ("graffito-shell", "libgraffito_shell")] {
        let dirs = rlib_dirs(exe_dir, package);
        let mut libs: Vec<(std::time::SystemTime, PathBuf)> = dirs
            .iter()
            .filter_map(|d| std::fs::read_dir(d).ok())
            .flat_map(|rd| rd.flatten())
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
            .unwrap_or_else(|| {
                panic!("no {prefix}*.rlib with UniFFI metadata among {} candidates in {dirs:?}", libs.len())
            });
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
