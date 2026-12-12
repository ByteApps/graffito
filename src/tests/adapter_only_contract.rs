//! Source contract: this crate is the Slint ADAPTER; the state machine lives
//! in `graffito-shell`. `src/` must not define `struct State`, nor an
//! inherent `impl State` (handlers), nor an `on_*` handler method; the only
//! trait impls on `State` allowed here are the adapter extensions.
//!
//! Walks the SOURCE at run time (mutation included). Comments are ignored.

/// `impl <Trait> for State` blocks this crate may carry: the window mirror and
/// the test-only stub constructor. Anything else is state-machine code.
const ALLOWED_TRAIT_IMPLS: &[&str] = &["StateSync", "StateTestExt"];

fn code_lines(src: &str) -> Vec<(usize, String)> {
    src.lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.split("//").next().unwrap_or("").to_string()))
        .collect()
}

/// `(line, why)` for every state-machine definition in `src`.
fn violations(src: &str) -> Vec<(usize, String)> {
    let mut v = Vec::new();
    for (n, line) in code_lines(src) {
        let t = line.trim_start();
        let t = t.strip_prefix("pub(crate) ").or_else(|| t.strip_prefix("pub ")).unwrap_or(t);
        if t.starts_with("struct State ") || t.starts_with("struct State{") || t == "struct State;" {
            v.push((n, "defines `struct State`".to_string()));
        }
        if t.starts_with("impl State ") || t.starts_with("impl State{") {
            v.push((n, "inherent `impl State` (handler code belongs in graffito-shell)".to_string()));
        }
        if let Some(rest) = t.strip_prefix("impl ") {
            if let Some((tr, ty)) = rest.split_once(" for ") {
                if ty.trim_start().starts_with("State ") || ty.trim_start().starts_with("State{") {
                    let tr = tr.trim();
                    if !ALLOWED_TRAIT_IMPLS.contains(&tr) {
                        v.push((n, format!("`impl {tr} for State` is not an allowed adapter extension")));
                    }
                }
            }
        }
        if t.starts_with("fn on_") && t.contains("&mut self") {
            v.push((n, "handler-shaped `fn on_*(&mut self, ..)` definition".to_string()));
        }
    }
    v
}

fn src_files() -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap_or_else(|e| panic!("read_dir({dir:?}): {e}")) {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) != Some("tests") {
                    stack.push(path);
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let rel = path.strip_prefix(&root).expect("under src").to_string_lossy().to_string();
                out.push((rel, std::fs::read_to_string(&path).expect("read")));
            }
        }
    }
    assert!(out.iter().any(|(f, _)| f == "lib.rs") && out.len() >= 10, "walked the wrong tree");
    out
}

#[test]
fn src_defines_no_state_and_no_handlers() {
    let mut bad = Vec::new();
    for (file, text) in src_files() {
        for (line, why) in violations(&text) {
            bad.push(format!("src/{file}:{line}: {why}"));
        }
    }
    assert!(bad.is_empty(), "state-machine code in the Slint adapter crate:\n{}", bad.join("\n"));
}

#[test]
fn the_state_machine_is_where_the_adapter_expects_it() {
    let shell = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("graffito-shell/src/app/mod.rs");
    let text = std::fs::read_to_string(&shell).expect("graffito-shell/src/app/mod.rs");
    assert!(text.contains("pub struct State {"), "State must be defined in graffito-shell");
}

/// The scanner must flag each shape, and must not flag the allowed ones.
#[test]
fn scanner_flags_state_code_and_allows_the_extensions() {
    assert_eq!(violations("struct State {\n}\n").len(), 1);
    assert_eq!(violations("pub(crate) struct State {\n}\n").len(), 1);
    assert_eq!(violations("impl State {\n    fn x() {}\n}\n").len(), 1);
    assert_eq!(violations("impl Drop for State {\n}\n").len(), 1);
    assert_eq!(violations("    fn on_foo(&mut self) {}\n").len(), 1);
    assert!(violations("    fn on_event(w: &AppWindow) {}\n").is_empty());
    assert!(violations("impl StateSync for State {\n}\n").is_empty());
    assert!(violations("impl StateTestExt for State {\n}\n").is_empty());
    assert!(violations("// struct State {\n/// impl State {\nlet a = StateSync;\n").is_empty());
    assert!(violations("struct StateX {\n}\n").is_empty());
}
