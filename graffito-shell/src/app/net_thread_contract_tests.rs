//! Source contract: no shell handler touches the network on the shell
//! thread (2026-12-17, three real-Pixel freezes: Save on Add external
//! wallet, the Pay-from wallet header, "Refresh balance").
//!
//! Every call of a chain-client constructor or network method under
//! `src/app` must sit lexically inside a worker closure — `thread::spawn(…)`,
//! `.spawn(move || …)` or a scan-lane `let job = move || …` — unless its
//! enclosing `fn` is listed in `KNOWN_BLOCKING` (documented debt, each with
//! the reason it still runs synchronously). A new violation fails here; a
//! fixed one must be REMOVED from the list (the second test).
//!
//! Heuristic, by design: it matches text, not types. It cannot see a call
//! reached through a helper that itself spawns, so helpers that take a
//! client as a parameter are not scanned — only constructors and the
//! network methods named below.

use std::path::{Path, PathBuf};

const CALLS: &[&str] = &[
    "open_client(",
    "open_client_watched(",
    ".scan_funding(",
    ".build_bundle(",
    ".address_probe(",
    ".fetch_tx_io(",
    ".fetch_tx_hex(",
    ".fee_rates(",
    ".btc_usd(",
    ".who_spent(",
    ".tx_places(",
    ".register_notebooks(",
];

const SPAWN_MARKERS: &[&str] = &["thread::spawn(", ".spawn(move ||", "let job = move ||"];

/// (file, enclosing fn, the call, why it is still synchronous).
const KNOWN_BLOCKING: &[(&str, &str, &str, &str)] = &[
    ("pending.rs", "open_client_watched", "open_client(", "constructor wrapper; every caller is checked on its own"),
    ("nbk_work.rs", "tx_places", ".tx_places(", "`Asked` hands the call on, whoever makes it"),
    ("nbk_work.rs", "answers", ".tx_places(", "part of the job that `look_at_notebooks` gives to the scan lane"),
    ("nbk_send.rs", "get_ready_to_write", ".fee_rates(", "a job that `look_at_notebooks` gives to the scan lane"),
    ("nbk_send.rs", "make", ".fee_rates(", "part of `Job::Review`, likewise"),
    ("nbk_own.rs", "make_card", ".fee_rates(", "part of `Job::ReviewCard`, likewise"),
    ("nbk_steps.rs", "rate_now", ".fee_rates(", "part of `Job::Step`, likewise"),
    ("nbk_write.rs", "give_to_server", "open_client(", "in what `beside` runs on a thread of its own"),
    ("nbk_work.rs", "none_is_there", ".tx_places(", "part of the same job, only called by `take_into` behind `answers`"),
    ("nbk_work.rs", "spenders", ".who_spent(", "part of the same job, only called by `answers` and `none_is_there`"),
    ("nbk_work.rs", "took", ".tx_places(", "part of the same job, only called by `answers`"),
    ("nbk_work.rs", "took", ".fetch_tx_hex(", "part of the same job, only called by `answers`"),
];

type Found = (String, usize, String, &'static str);

fn is_known((file, _, f, call): &Found) -> bool {
    KNOWN_BLOCKING.iter().any(|(at, name, what, _)| at == file && name == f && what == call)
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            rs_files(&p, out);
        } else if p.extension().map_or(false, |x| x == "rs") && !p.file_name().unwrap().to_string_lossy().ends_with("_tests.rs") {
            out.push(p);
        }
    }
}

/// The source with comments blanked (same length, newlines kept) and cut at
/// the first `#[cfg(test)]`.
fn code_of(path: &Path) -> String {
    let src = std::fs::read_to_string(path).unwrap();
    let src = match src.find("#[cfg(test)]") {
        Some(i) => &src[..i],
        None => &src,
    };
    src.lines()
        .map(|l| {
            let t = l.trim_start();
            if t.starts_with("//") {
                " ".repeat(l.len())
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Index just past the `}` matching the first `{` at or after `from`.
fn closure_span(code: &str, from: usize) -> Option<(usize, usize)> {
    let b = code.as_bytes();
    let start = from + code[from..].find('{')?;
    let mut depth = 0i32;
    let mut i = start;
    let mut in_str = false;
    while i < b.len() {
        let c = b[i];
        if in_str {
            if c == b'\\' {
                i += 1;
            } else if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            in_str = true;
        } else if c == b'\'' && i + 2 < b.len() && b[i + 2] == b'\'' {
            i += 2; // a char literal such as '{'
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some((start, i));
            }
        }
        i += 1;
    }
    None
}

fn enclosing_fn(code: &str, at: usize) -> String {
    let head = &code[..at];
    let i = head.rfind("fn ").unwrap_or(0);
    head[i + 3..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect()
}

/// (file, line, enclosing fn, call) for every call outside a worker closure.
fn violations() -> Vec<Found> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");
    let mut files = Vec::new();
    rs_files(&root, &mut files);
    let mut out = Vec::new();
    for f in files {
        out.extend(violations_in(&f.strip_prefix(&root).unwrap().display().to_string(), &code_of(&f)));
    }
    out
}

fn violations_in(file: &str, code: &str) -> Vec<Found> {
    let mut out = Vec::new();
    {
        let mut spans = Vec::new();
        for m in SPAWN_MARKERS {
            let mut from = 0;
            while let Some(p) = code[from..].find(m) {
                let at = from + p;
                if let Some(s) = closure_span(code, at + m.len()) {
                    spans.push(s);
                }
                from = at + m.len();
            }
        }
        for call in CALLS {
            let mut from = 0;
            while let Some(p) = code[from..].find(call) {
                let at = from + p;
                from = at + call.len();
                // `fn open_client(` is a definition, not a call.
                if code[..at].trim_end().ends_with("fn") {
                    continue;
                }
                if spans.iter().any(|(s, e)| at > *s && at < *e) {
                    continue;
                }
                let line = code[..at].matches('\n').count() + 1;
                out.push((file.to_string(), line, enclosing_fn(code, at), *call));
            }
        }
    }
    out
}

#[test]
fn no_shell_handler_touches_the_network_off_a_worker_thread() {
    let bad: Vec<_> = violations().into_iter().filter(|found| !is_known(found)).collect();
    assert!(
        bad.is_empty(),
        "network call on the shell thread (wrap it in std::thread::spawn + post, like activate_funding_wallet): {bad:#?}"
    );
}

#[test]
fn known_blocking_list_has_no_stale_entries() {
    let v = violations();
    for (file, k, call, _) in KNOWN_BLOCKING {
        assert!(v.iter().any(|(at, _, f, what)| at == file && f == k && what == call), "`{k}` of {file} is listed as blocking but no longer is: remove it from KNOWN_BLOCKING");
    }
}

/// The list is about one call of one function in one file.
#[test]
fn a_function_of_the_same_name_elsewhere_is_caught() {
    let source = "fn answers(net: &Net) {\n    net.tx_places(&ids);\n    net.who_spent(&coins);\n}\n";
    let bad = |file| violations_in(file, source).into_iter().filter(|v| !is_known(v)).map(|v| v.3).collect::<Vec<_>>();
    assert_eq!(bad("nbk_work.rs"), [".who_spent("], "another call of a listed function");
    for file in ["pending.rs", "screens/nbk_work.rs"] {
        assert_eq!(bad(file), [".who_spent(", ".tx_places("], "{file}");
    }
}
