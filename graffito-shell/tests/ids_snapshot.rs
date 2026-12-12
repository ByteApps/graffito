//! The accessibility identifier list (`graffito_shell::ids`) is checked in
//! as `tests/snapshots/ids.txt`, one id per line, sorted. Any difference
//! fails; regenerate after an intended change with
//! `UPDATE_SNAPSHOTS=1 cargo test -p graffito-shell --test ids_snapshot`.

use graffito_shell::accessibility_ids;
use graffito_shell::ids::id_kind;
use std::path::PathBuf;

fn path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots/ids.txt")
}

#[test]
fn ids_snapshot_matches() {
    let got = accessibility_ids().join("\n") + "\n";
    if std::env::var_os("UPDATE_SNAPSHOTS").is_some() {
        std::fs::write(path(), &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(path()).expect("tests/snapshots/ids.txt (UPDATE_SNAPSHOTS=1 creates it)");
    assert!(
        want == got,
        "identifier list drifted from tests/snapshots/ids.txt (UPDATE_SNAPSHOTS=1 regenerates)"
    );
}

#[test]
fn every_kind_is_present() {
    let ids = accessibility_ids();
    for (kind, min) in [("screen", 28), ("modal", 16), ("action", 150), ("element", 40)] {
        let n = ids.iter().filter(|i| id_kind(i) == kind).count();
        assert!(n >= min, "{kind}: {n} < {min}");
    }
}
