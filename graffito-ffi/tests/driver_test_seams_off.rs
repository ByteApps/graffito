//! Source contract: the bridge never turns on the shell's panic test seams.
//! `DriverOptions::fail_restore_read` and `fail_boot_key_check` are plain
//! fields that ship in release builds (like `fail_boot`); only the shell's
//! own tests may set them, so the FFI pins both to `false` and never assigns
//! them anywhere else. `DriverOptions::cancel_boot_unlock` is one the bridge's
//! own tests do set, through `RealOpts`: a real app gets the default, off.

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

/// `cancel_boot_unlock` comes from `RealOpts` only, `new_real` passes its
/// default, and nothing but a test file names it anywhere else.
#[test]
fn only_a_test_can_cancel_the_boot_unlock() {
    const SEAM: &str = "cancel_boot_unlock";
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&dir, &mut files);
    let mut uses = Vec::new();
    for f in files {
        let name = f.strip_prefix(&dir).unwrap().display().to_string();
        if name.ends_with("_tests.rs") {
            continue;
        }
        let src = std::fs::read_to_string(&f).expect("read");
        uses.extend(src.lines().filter(|l| l.contains(SEAM)).map(|l| format!("{name}: {}", l.trim())));
    }
    assert_eq!(uses, ["app.rs: pub cancel_boot_unlock: bool,", "app.rs: cancel_boot_unlock: test.cancel_boot_unlock,"]);
    let app = include_str!("../src/app.rs");
    // The derived default is `false`, and the app's constructor uses it.
    assert!(app.contains("#[derive(Clone, Copy, Default)]\npub(crate) struct RealOpts {"));
    let passed: Vec<&str> = app.lines().map(str::trim).filter(|l| l.contains("start_real(") && !l.contains("fn ")).collect();
    assert_eq!(passed, ["Self::start_real(config, host, RealOpts::default())"]);
}

/// An app of this crate's own tests asks no public node, whatever its test says; one
/// outside a test is not told to.
#[test]
fn only_a_test_withholds_the_public_nodes() {
    let app = include_str!("../src/app.rs");
    let sets: Vec<&str> = app.lines().map(str::trim).filter(|l| l.starts_with("offline")).collect();
    assert_eq!(sets, ["offline: test.offline || cfg!(test),"]);
}

/// The body of the struct literal whose `{` is at `open`, braces matched.
fn literal_body(src: &str, open: usize) -> &str {
    let mut depth = 0;
    for (k, c) in src[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &src[open + 1..open + k];
                }
            }
            _ => {}
        }
    }
    panic!("unbalanced DriverOptions literal");
}

/// Every `DriverOptions { .. }` literal under graffito-ffi/src names every
/// field (no `..` struct update, which would take a seam from somewhere
/// else) and never sets a seam by field-init shorthand (`fail_restore_read,`
/// would take a local of that name).
#[test]
fn every_driver_options_literal_names_each_field_and_no_seam_by_shorthand() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&dir, &mut files);
    let mut literals = 0;
    for f in files {
        let src = std::fs::read_to_string(&f).expect("read");
        let name = f.strip_prefix(&dir).unwrap().display();
        for (at, pat) in src.match_indices("DriverOptions {") {
            literals += 1;
            let body = literal_body(&src, at + pat.len() - 1);
            // Top level of this literal only: a nested `BootOptions { .. }`
            // is not a DriverOptions update.
            let mut depth = 0;
            let mut field_start = true;
            let bytes = body.as_bytes();
            for (k, &c) in bytes.iter().enumerate() {
                match c {
                    b'{' | b'(' | b'[' => depth += 1,
                    b'}' | b')' | b']' => depth -= 1,
                    b',' if depth == 0 => {
                        field_start = true;
                        continue;
                    }
                    b'.' if depth == 0 && field_start && bytes.get(k + 1) == Some(&b'.') => {
                        panic!("src/{name}: DriverOptions literal uses `..` struct update")
                    }
                    _ => {}
                }
                if !c.is_ascii_whitespace() {
                    field_start = false;
                }
            }
            for field in SEAMS {
                for (i, _) in body.match_indices(field) {
                    let rest = body[i + field.len()..].trim_start();
                    assert!(
                        !(rest.is_empty() || rest.starts_with(',') || rest.starts_with('}')),
                        "src/{name}: `{field}` set by field-init shorthand"
                    );
                }
            }
        }
    }
    assert!(literals >= 1, "no DriverOptions literal found: is the scan broken?");
}
