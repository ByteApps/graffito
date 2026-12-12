//! Source contract: the state machine names no toolkit type.
//!
//! `State` and every handler now live in `graffito-shell/src/app/`, which
//! must compile without `slint::`, `AppWindow`, `SharedString`, `ModelRc`,
//! `VecModel` or `Timer`. What a handler needs from the front end goes
//! through `State.view` (data), `State.effects` (requests) and `State.host`
//! (platform services); the Slint conversions live in `shell_sync.rs`,
//! `effects.rs`, `pending.rs` and `run()` of THIS crate.
//!
//! Walks the SOURCE at run time (like `shell_view_contract.rs`), so the
//! verdict reflects the actual files, mutation included. Comments are
//! ignored; so is anything from the first `#[cfg(test)]` on in a screen file.

const FORBIDDEN: &[&str] = &["slint::", "AppWindow", "SharedString", "ModelRc", "VecModel", "Timer"];

/// `(file, token, reason)`: a mention that could not be converted. Empty on
/// purpose: every screen handler and `State` itself is toolkit-free. Add an
/// entry only with a reason a reviewer would accept.
const ALLOWLIST: &[(&str, &str, &str)] = &[];

/// The code of `src` with `//` comments (line, doc, trailing) removed,
/// ignoring `//` inside string literals, and cut at the first `#[cfg(test)]`.
fn code_only(src: &str) -> String {
    let src = src.split("#[cfg(test)]").next().unwrap_or(src);
    let mut out = String::new();
    for line in src.lines() {
        let mut in_str = false;
        let mut prev = '\0';
        let mut cut = line.len();
        for (i, c) in line.char_indices() {
            if c == '"' && prev != '\\' {
                in_str = !in_str;
            }
            if !in_str && c == '/' && prev == '/' {
                cut = i - 1;
                break;
            }
            prev = c;
        }
        out.push_str(&line[..cut]);
        out.push('\n');
    }
    out
}

/// `(line, token)` for every forbidden token in the code of `src`.
fn violations(src: &str) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    for (n, line) in code_only(src).lines().enumerate() {
        for t in FORBIDDEN {
            if line.contains(t) {
                found.push((n + 1, *t));
            }
        }
    }
    found
}

/// The text of `struct State { … }` (brace-matched) in `lib.rs`.
fn state_definition(lib: &str) -> String {
    let start = lib.find("\npub struct State {").expect("struct State in graffito-shell app/mod.rs") + 1;
    let mut depth = 0usize;
    for (i, c) in lib[start..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return lib[start..start + i + 1].to_string();
                }
            }
            _ => {}
        }
    }
    panic!("unterminated struct State");
}

fn allowed(file: &str, token: &str) -> bool {
    ALLOWLIST.iter().any(|(f, t, _)| *f == file && *t == token)
}

const SHELL_APP: &str = "graffito-shell/src/app";

/// Every `.rs` file of the state machine: `(path under app/, text)`.
fn screens() -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SHELL_APP);
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("read_dir({dir:?}): {e}")) {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
                out.push((path.strip_prefix(&root).expect("under root").to_string_lossy().to_string(), text));
            }
        }
    }
    assert!(out.len() >= 30, "expected the state-machine files, found {}", out.len());
    out
}

#[test]
fn screens_name_no_toolkit_type() {
    let mut bad = Vec::new();
    for (file, text) in screens() {
        for (line, token) in violations(&text) {
            if !allowed(&file, token) {
                bad.push(format!("{SHELL_APP}/{file}:{line}: `{token}`"));
            }
        }
    }
    assert!(bad.is_empty(), "toolkit types in the state machine (use views/effects, convert in the adapter):\n{}", bad.join("\n"));
}

#[test]
fn state_definition_names_no_toolkit_type() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(SHELL_APP).join("mod.rs");
    let lib = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    let def = state_definition(&lib);
    assert!(def.contains("pub view:") && def.contains("effects:"), "parsed the wrong block");
    let bad: Vec<_> = violations(&def).into_iter().filter(|(_, t)| !allowed("State", t)).collect();
    assert!(bad.is_empty(), "toolkit types in `struct State`: {bad:?}");
}

#[test]
fn allowlist_entries_carry_a_reason() {
    for (f, t, why) in ALLOWLIST {
        assert!(!why.trim().is_empty(), "allowlist entry ({f}, {t}) has no reason");
    }
}

/// The scanner itself: it must flag each token in code, and must not flag
/// the same text in a comment, a doc comment or after the test cut.
#[test]
fn scanner_flags_code_and_ignores_comments() {
    for t in FORBIDDEN {
        let code = format!("fn f(x: {t}) {{}}\n");
        assert_eq!(violations(&code), vec![(1, *t)], "{t} in code");
        assert!(violations(&format!("// {t}\n/// {t}\nlet a = 1; // {t}\n")).is_empty(), "{t} in comments");
        assert!(violations(&format!("fn f() {{}}\n#[cfg(test)]\nmod t {{ use {t}; }}\n")).is_empty(), "{t} after cfg(test)");
    }
    assert!(violations("let u = \"http://x\"; let w: slint::Foo;").len() == 1, "`//` inside a string is not a comment");
    let def = state_definition("x\npub struct State {\n    a: Vec<u8>,\n    b: slint::Timer,\n}\nfn after() {}");
    assert_eq!(violations(&def).len(), 2, "slint:: and Timer on one line: {def}");
}
