//! The data folders of the tests: made new, gone with the test, and made in one
//! place only.

#[path = "common/test_dir.rs"]
mod test_dir;

use std::path::{Path, PathBuf};
use test_dir::test_dir;

#[test]
fn a_test_folder_is_new_and_goes_with_its_test() {
    let (send, made) = std::sync::mpsc::channel::<PathBuf>();
    let passes = send.clone();
    let passed = std::thread::spawn(move || {
        for _ in 0..2 {
            let dir = test_dir("own");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
            std::fs::write(dir.join("store.json"), "x").unwrap();
            passes.send(dir).unwrap();
        }
    });
    assert!(passed.join().is_ok());
    let failed = std::thread::spawn(move || {
        send.send(test_dir("own")).unwrap();
        std::panic::resume_unwind(Box::new("a failed test"));
    });
    assert!(failed.join().is_err());
    let made: Vec<_> = made.iter().collect();
    let names: std::collections::BTreeSet<_> = made.iter().collect();
    assert_eq!((made.len(), names.len()), (3, 3));
    assert!(made.iter().all(|dir| !dir.exists()), "{made:?}");
}

/// Every driver of these tests is told to leave the public nodes alone: here the shell
/// is built as the app has it, and does not know that it runs in a test.
#[test]
fn every_test_driver_withholds_the_public_nodes() {
    fn walk(dir: &Path, drivers: &mut usize) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, drivers);
            } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("tests/test_dirs.rs") {
                let source = std::fs::read_to_string(&path).unwrap();
                let made = source.matches("DriverOptions {").count();
                assert_eq!(source.matches("offline: true,").count(), made, "{path:?}: a driver that may ask a public node");
                assert!(!source.contains("DriverOptions::default()"), "{path:?}: it may ask a public node");
                *drivers += made;
            }
        }
    }
    let mut drivers = 0;
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests"), &mut drivers);
    assert!(drivers >= 7, "{drivers} drivers");
}

/// Whether `source` names a folder in the temporary directory by itself.
fn names_its_own(source: &str) -> bool {
    let source: String = source.split_whitespace().collect();
    ["temp_dir(", "TMPDIR", "process::id("].iter().any(|t| source.contains(t))
}

#[test]
fn every_test_folder_is_made_in_one_place() {
    fn walk(dir: &Path, found: &mut Vec<PathBuf>, seen: &mut usize) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found, seen);
            } else if path.extension().is_some_and(|e| e == "rs") {
                *seen += 1;
                // This file spells the calls out.
                if !path.ends_with("tests/test_dirs.rs") && names_its_own(&std::fs::read_to_string(&path).unwrap()) {
                    found.push(path);
                }
            }
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let (mut found, mut seen) = (Vec::new(), 0);
    walk(&root.join("src"), &mut found, &mut seen);
    walk(&root.join("tests"), &mut found, &mut seen);
    assert!(seen > 50, "{seen} files");
    assert_eq!(found, [root.join("tests/common/test_dir.rs")]);
}

#[test]
fn mutation_a_folder_named_elsewhere_is_caught() {
    for code in ["std::env::temp_dir().join(x)", "env::temp_dir\n    ()", "std::process::id()", "env::var(\"TMPDIR\")"] {
        assert!(names_its_own(code), "{code}");
    }
    assert!(!names_its_own("test_dir(\"own\")"));
}
