//! Source check: no `println!`, `eprintln!`, `print!`, `eprint!` or `dbg!`
//! in `graffito-shell/src`, the Slint app's `src/`, `graffito-ffi/src` or
//! `graffito-platform/src` interpolates seed
//! material: a value whose name mentions `dice_entropy`, `mnemonic`, `seed`,
//! `entropy`, `phrase` or `rolls` (the dice rolls are the seed itself).
//!
//! A log has a wider audience than the screen: on Android every build sends
//! stdout and stderr to logcat (`graffito-ffi/src/android_log.rs`), and the
//! Slint app's iOS debug builds tee stdout to a file in the app container. Being on screen
//! does not make a value safe to log. `cb: dice-continue` once printed the first
//! 4 bytes of the dice seed entropy ("it is on screen anyway"); this test is
//! the gate that stops it coming back.
//!
//! What counts: an inline `{name}` capture in the format string, or any
//! identifier in the arguments after it, whose lowercased name contains one
//! of the names above. Words in the literal text ("entropy err") do not
//! count. A name list cannot see a secret under an unrelated name (a local
//! renamed to `x`), so review still matters; this catches the common case,
//! where the variable is named for what it holds.
//!
//! Exceptions go in [`ALLOWLIST`], each with the reason it is safe. Each
//! entry must match exactly one call, so the list stays exact and a second,
//! ungated copy of an allowed line goes red.
//!
//! The scanner skips comments, strings and char literals by hand. So that a
//! desync (a literal it misreads, hiding every later macro in the file) also
//! goes red, each file's scanned call count must equal a plain count of the
//! macro names on its non-comment lines.

use std::path::{Path, PathBuf};

/// Substrings (of a lowercased identifier) that mark seed material.
const NAMES: &[&str] = &["dice_entropy", "mnemonic", "seed", "entropy", "phrase", "rolls"];

/// The macros that write to stdout or stderr.
const MACROS: &[&str] = &["println", "eprintln", "print", "eprint", "dbg"];

struct Allowed {
    /// Path suffix of the file, `/`-separated.
    file: &'static str,
    /// Exact macro body (between the outer parentheses), whitespace collapsed.
    body: &'static str,
    /// If set, the exact line that must open the block the macro sits in
    /// (the gate that keeps the line out of store builds): the macro starts
    /// its own line, and only blank or comment lines sit between it and
    /// this opener. See [`gated_directly`].
    gated_by: Option<&'static str>,
    /// Why it is safe. Read by people, not the test.
    #[allow(dead_code)]
    why: &'static str,
}

/// The opener of the only block allowed to print the phrase.
const SHOW_WORDS_GATE: &str = "if crate::app::screens::backup_words::test_hooks_show_words() {";

const ALLOWLIST: &[Allowed] = &[
    Allowed {
        file: "graffito-shell/src/app/screens/dice.rs",
        body: r#""cb: dice-continue rolls={} words={words}", rolls.len()"#,
        gated_by: None,
        why: "the number of rolls, not the rolls",
    },
    Allowed {
        file: "graffito-shell/src/app/screens/onboarding.rs",
        body: r#""cb-test: words={phrase}""#,
        gated_by: Some(SHOW_WORDS_GATE),
        why: "UI automation reads the phrase to finish the backup quiz; \
              needs APP_TEST_SHOW_WORDS and test hooks (debug or the \
              ui-test-hooks feature), so never in a store build",
    },
    Allowed {
        file: "graffito-shell/src/app/screens/backup_words.rs",
        body: r#""cb-test: words={phrase}""#,
        gated_by: Some(SHOW_WORDS_GATE),
        why: "same automation hook as onboarding.rs, after a regenerate",
    },
    Allowed {
        file: "graffito-shell/src/app/screens/compose.rs",
        body: r#""cb: pq-passphrase len={} verified={}", text.chars().count(), self.pq_passphrase_verified"#,
        gated_by: None,
        why: "a character count and a bool (`pq_passphrase_verified`), \
              not the passphrase",
    },
];

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("read {}: {e}", dir.display())) {
        let p = e.expect("dir entry").path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// If a string literal (`"…"`, `r"…"`, `r#"…"#`, optionally `b`-prefixed)
/// starts at `i`, its (content start, content end, end after the closing
/// quote).
fn string_at(s: &[u8], i: usize) -> Option<(usize, usize, usize)> {
    let mut j = i;
    if s.get(j) == Some(&b'b') {
        j += 1;
    }
    if s.get(j) == Some(&b'r') {
        let mut k = j + 1;
        let mut hashes = 0;
        while s.get(k) == Some(&b'#') {
            hashes += 1;
            k += 1;
        }
        if s.get(k) != Some(&b'"') {
            return None;
        }
        let start = k + 1;
        let mut m = start;
        while m < s.len() {
            if s[m] == b'"' && s[m + 1..].iter().take(hashes).filter(|&&c| c == b'#').count() == hashes {
                return Some((start, m, m + 1 + hashes));
            }
            m += 1;
        }
        return None;
    }
    if s.get(j) != Some(&b'"') {
        return None;
    }
    let start = j + 1;
    let mut m = start;
    while m < s.len() {
        match s[m] {
            b'\\' => m += 2,
            b'"' => return Some((start, m, m + 1)),
            _ => m += 1,
        }
    }
    None
}

/// A char literal at `i` (`'x'`, `'\n'`, `'\''`, `b'"'`): its end.
/// Lifetimes are not char literals and return None.
fn char_at(s: &[u8], i: usize) -> Option<usize> {
    if s.get(i) == Some(&b'b') && s.get(i + 1) == Some(&b'\'') {
        return char_at(s, i + 1);
    }
    if s.get(i) != Some(&b'\'') {
        return None;
    }
    if s.get(i + 1) == Some(&b'\\') {
        let close = s[i + 2..].iter().skip(1).position(|&c| c == b'\'')?;
        return Some(i + 3 + close + 1);
    }
    // A non-ASCII char takes several bytes; find the quote within 5.
    (i + 2..(i + 6).min(s.len())).find(|&k| s[k] == b'\'').map(|k| k + 1)
}

/// Every output macro call in `src`: (byte offset, macro name, body between
/// the outer parentheses).
fn macro_calls(src: &str) -> Vec<(usize, &'static str, &str)> {
    let s = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        // Skip comments, strings and chars so text inside them is not code.
        if s[i..].starts_with(b"//") {
            i += s[i..].iter().position(|&c| c == b'\n').unwrap_or(s.len() - i);
            continue;
        }
        if s[i..].starts_with(b"/*") {
            i += s[i..].windows(2).position(|w| w == b"*/").map_or(s.len() - i, |p| p + 2);
            continue;
        }
        if i == 0 || !is_ident(s[i - 1]) {
            if let Some((_, _, end)) = string_at(s, i) {
                i = end;
                continue;
            }
            if let Some(end) = char_at(s, i) {
                i = end;
                continue;
            }
            let hit = MACROS.iter().find(|m| {
                s[i..].starts_with(m.as_bytes()) && s.get(i + m.len()) == Some(&b'!')
            });
            if let Some(name) = hit {
                let mut k = i + name.len() + 1;
                while s.get(k).is_some_and(|c| c.is_ascii_whitespace()) {
                    k += 1;
                }
                if s.get(k) == Some(&b'(') {
                    let open = k;
                    let mut depth = 0;
                    let mut m = open;
                    while m < s.len() {
                        if let Some((_, _, end)) = string_at(s, m).filter(|_| !is_ident(s[m - 1])) {
                            m = end;
                            continue;
                        }
                        if let Some(end) = char_at(s, m).filter(|_| !is_ident(s[m - 1])) {
                            m = end;
                            continue;
                        }
                        match s[m] {
                            b'(' | b'[' | b'{' => depth += 1,
                            b')' | b']' | b'}' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        m += 1;
                    }
                    out.push((i, *name, &src[open + 1..m]));
                    i = m + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// The names in `body` that interpolate seed material: inline captures in a
/// leading format string, and identifiers in the code after it.
fn secret_names(macro_name: &str, body: &str) -> Vec<String> {
    let b = body.as_bytes();
    let lead = b.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(b.len());
    let mut captures = Vec::new();
    let mut code_from = lead;
    if macro_name != "dbg" {
        if let Some((start, end, after)) = string_at(b, lead) {
            let fmt = &body[start..end];
            let f = fmt.as_bytes();
            let mut k = 0;
            while k < f.len() {
                if f[k] == b'{' {
                    if f.get(k + 1) == Some(&b'{') {
                        k += 2;
                        continue;
                    }
                    let name: String =
                        fmt[k + 1..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                    if !name.is_empty() && !name.chars().all(|c| c.is_ascii_digit()) {
                        captures.push(name);
                    }
                }
                k += 1;
            }
            code_from = after;
        }
    }
    // Identifiers in the code after the format string, string contents blanked.
    let mut idents = captures;
    let mut k = code_from;
    while k < b.len() {
        if k == 0 || !is_ident(b[k - 1]) {
            if let Some((_, _, end)) = string_at(b, k) {
                k = end;
                continue;
            }
            if let Some(end) = char_at(b, k) {
                k = end;
                continue;
            }
        }
        if (b[k].is_ascii_alphabetic() || b[k] == b'_') && (k == 0 || !is_ident(b[k - 1])) {
            let e = k + b[k..].iter().position(|&c| !is_ident(c)).unwrap_or(b.len() - k);
            idents.push(body[k..e].to_string());
            k = e;
            continue;
        }
        k += 1;
    }
    idents
        .into_iter()
        .filter(|id| {
            let l = id.to_ascii_lowercase();
            NAMES.iter().any(|n| l.contains(n))
        })
        .collect()
}

/// Output macro names on lines that are not comments, counted plainly. A
/// name straight after a `"` is quoted source (a string holding a
/// `println!(…)` to search for), not a call, and is not counted.
fn naive_count(src: &str) -> usize {
    src.lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .map(|l| {
            let b = l.as_bytes();
            MACROS
                .iter()
                .map(|m| {
                    l.match_indices(&format!("{m}!"))
                        .filter(|&(i, _)| i == 0 || !is_ident(b[i - 1]) && b[i - 1] != b'"')
                        .count()
                })
                .sum::<usize>()
        })
        .sum()
}

/// Whether the macro at `at` starts its own line and the nearest earlier
/// line that is neither blank nor a `//` comment is exactly `opener`.
/// `if !gate() {`, a bare `gate();` before the print, or a gate only named
/// in a comment all fail.
fn gated_directly(src: &str, at: usize, opener: &str) -> bool {
    let line_start = src[..at].rfind('\n').map_or(0, |i| i + 1);
    if !src[line_start..at].trim().is_empty() {
        return false;
    }
    src[..line_start]
        .lines()
        .rev()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("//"))
        .is_some_and(|l| l == opener)
}

fn collapse(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn the_matcher_catches_the_old_dice_line_and_ignores_literal_text() {
    // The line this gate exists for, as it was.
    let old = r#"
        println!(
            "cb: dice-continue rolls={} words={words} entropy={}",
            rolls.len(),
            hex::encode(
                &app_core::identity::dice_entropy(&rolls).unwrap_or([0u8; 32])[..4]
            )
        );
    "#;
    let calls = macro_calls(old);
    assert_eq!(calls.len(), 1);
    let hits = secret_names(calls[0].1, calls[0].2);
    assert!(hits.iter().any(|h| h == "dice_entropy"), "{hits:?}");

    let inline = r#"eprintln!("x {mnemonic}"); print!("{}", seed_hex); dbg!(&pending_phrase);"#;
    let found: Vec<String> =
        macro_calls(inline).into_iter().flat_map(|(_, n, b)| secret_names(n, b)).collect();
    assert_eq!(found, ["mnemonic", "seed_hex", "pending_phrase"]);

    // Char literals, byte chars included, must not open a phantom string
    // and hide the macro after them.
    let chars = r#"let q = b'"'; let r = '"'; let t = '\''; println!("{}", seed);
        println!("{} {}", '"', mnemonic);"#;
    let found: Vec<String> =
        macro_calls(chars).into_iter().flat_map(|(_, n, b)| secret_names(n, b)).collect();
    assert_eq!(found, ["seed", "mnemonic"]);
    assert_eq!(macro_calls(chars).len(), naive_count(chars));

    let clean = r#"println!("cb: backup-quiz entropy err"); println!("cb: entropy-source {kind} words={words}");
        // println!("{mnemonic}") in a comment
        let s = "println!(\"{seed}\")";"#;
    let found: Vec<String> =
        macro_calls(clean).into_iter().flat_map(|(_, n, b)| secret_names(n, b)).collect();
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn the_gate_check_accepts_only_a_real_gate() {
    let at = |src: &str| src.find("println!").unwrap();
    let real = format!("    {SHOW_WORDS_GATE}\n        // TEST ONLY.\n\n        println!(\"cb-test: words={{phrase}}\");\n    }}");
    assert!(gated_directly(&real, at(&real), SHOW_WORDS_GATE), "{real}");

    let negated = "    if !crate::app::screens::backup_words::test_hooks_show_words() {\n        println!(\"cb-test: words={phrase}\");\n    }";
    let bare_same_line =
        "    let _ = crate::app::screens::backup_words::test_hooks_show_words(); println!(\"cb-test: words={phrase}\");";
    let bare_line_above =
        "    let _ = crate::app::screens::backup_words::test_hooks_show_words();\n    println!(\"cb-test: words={phrase}\");";
    let comment = format!("    let x = 1;\n    // {SHOW_WORDS_GATE}\n    println!(\"cb-test: words={{phrase}}\");");
    let after_block = format!("    {SHOW_WORDS_GATE}\n        f();\n    }}\n    println!(\"cb-test: words={{phrase}}\");");
    for bad in [negated, bare_same_line, bare_line_above, comment.as_str(), after_block.as_str()] {
        assert!(!gated_directly(bad, at(bad), SHOW_WORDS_GATE), "accepted a gate that does not gate:\n{bad}");
    }
}

/// The gate itself still needs test hooks: `APP_TEST_SHOW_WORDS` alone must
/// not print the phrase in a store build.
#[test]
fn the_show_words_gate_still_requires_test_hooks() {
    let shell = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src = std::fs::read_to_string(shell.join("src/app/screens/backup_words.rs")).expect("read");
    let head = "pub fn test_hooks_show_words() -> bool {";
    let start = src.find(head).expect("test_hooks_show_words is defined in backup_words.rs");
    let body = &src[start..start + src[start..].find("\n}").expect("end of fn")];
    assert!(body.contains("crate::app::test_hooks_enabled() &&"), "the gate no longer requires test hooks:\n{body}");
}

#[test]
fn no_output_macro_interpolates_seed_material() {
    let shell = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo = shell.parent().expect("repo root");
    let mut bad = Vec::new();
    let mut used = vec![0usize; ALLOWLIST.len()];
    // (root, minimum files, minimum output macros): an empty walk would pass.
    let roots = [
        (shell.join("src"), 5, 20),
        (repo.join("src"), 5, 20),
        (repo.join("graffito-ffi/src"), 5, 2),
        (repo.join("graffito-platform/src"), 5, 10),
    ];
    for (root, min_files, min_calls) in roots {
        let mut files = Vec::new();
        rust_files(&root, &mut files);
        let mut ncalls = 0;
        for f in &files {
            let src = std::fs::read_to_string(f).expect("read source");
            let rel = f.strip_prefix(repo).unwrap().to_string_lossy().replace('\\', "/");
            let calls = macro_calls(&src);
            let naive = naive_count(&src);
            if calls.len() != naive {
                bad.push(format!(
                    "{rel}: scanner found {} output macros, a plain count {naive} \
                     (a literal desynced the scanner; fix the scanner)",
                    calls.len()
                ));
            }
            for (at, name, body) in calls {
                ncalls += 1;
                let hits = secret_names(name, body);
                if hits.is_empty() {
                    continue;
                }
                let line = src[..at].matches('\n').count() + 1;
                let norm = collapse(body);
                let allowed = ALLOWLIST.iter().position(|a| rel.ends_with(a.file) && a.body == norm);
                match allowed {
                    Some(ix) => {
                        if let Some(gate) = ALLOWLIST[ix].gated_by {
                            if !gated_directly(&src, at, gate) {
                                bad.push(format!("{rel}:{line}: allowlisted line must sit directly under `{gate}`"));
                            }
                        }
                        used[ix] += 1;
                    }
                    None => bad.push(format!("{rel}:{line}: {name}!({norm}) interpolates {hits:?}")),
                }
            }
        }
        eprintln!("{}: {} files, {ncalls} output macros", root.display(), files.len());
        assert!(files.len() >= min_files, "only {} files under {}", files.len(), root.display());
        assert!(ncalls >= min_calls, "only {ncalls} output macros under {}", root.display());
    }
    assert!(
        bad.is_empty(),
        "these log seed material (a log outlives and outreaches the screen). \
         Log a count or a kind instead, or add a commented ALLOWLIST entry:\n{}",
        bad.join("\n")
    );
    let off: Vec<_> =
        ALLOWLIST.iter().zip(&used).filter(|(_, u)| **u != 1).map(|(a, u)| (a.file, *u)).collect();
    assert!(off.is_empty(), "ALLOWLIST entries must match exactly one call (file, matches): {off:?}");
}
