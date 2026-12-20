//! Source contract: the bridge never turns on the shell's panic test seams.
//! `DriverOptions::fail_restore_read` and `fail_boot_key_check` are plain
//! fields that ship in release builds (like `fail_boot`); only the shell's
//! own tests may set them, so the FFI pins both to `false` and never assigns
//! them anywhere else.

use std::path::{Path, PathBuf};

const SEAMS: [&str; 2] = ["fail_restore_read", "fail_boot_key_check"];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("read src dir") {
        let p = e.expect("dir entry").path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn the_bridge_pins_the_driver_panic_seams_off() {
    let src = include_str!("../src/app.rs");
    for field in SEAMS {
        let uses: Vec<&str> = src.lines().map(str::trim).filter(|l| l.starts_with(field)).collect();
        assert_eq!(uses, [format!("{field}: false,").as_str()], "{field}: set exactly once, to false");
    }
}

/// No `x.fail_restore_read = …` (or `fail_boot_key_check`) anywhere in the
/// bridge, and every struct-literal use of either field is `: false`.
#[test]
fn the_bridge_never_assigns_a_driver_panic_seam() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&dir, &mut files);
    assert!(!files.is_empty());
    for f in files {
        let src = std::fs::read_to_string(&f).expect("read");
        let name = f.strip_prefix(&dir).unwrap().display();
        for field in SEAMS {
            for (at, _) in src.match_indices(field) {
                let rest = src[at + field.len()..].trim_start();
                // An assignment (`=`, not `==`) or a compound one.
                let assigns = (rest.starts_with('=') && !rest.starts_with("=="))
                    || ["|=", "&=", "^="].iter().any(|op| rest.starts_with(op));
                assert!(!assigns, "src/{name}: assigns `{field}`");
                if let Some(value) = rest.strip_prefix(':') {
                    let value = value.trim_start();
                    // A field init (`field: value`), not a path like `field::`.
                    if !value.starts_with(':') {
                        assert!(value.starts_with("false"), "src/{name}: `{field}` must be initialised to false");
                    }
                }
            }
        }
    }
}
