//! Source check: no `println!`, `eprintln!`, `print!`, `eprint!` or `dbg!`
//! in `graffito-shell/src` or the Slint app's `src/` interpolates seed
//! material: a value whose name mentions `dice_entropy`, `mnemonic`, `seed`,
//! `entropy`, `phrase` or `rolls` (the dice rolls are the seed itself).
//!
//! stdout reaches the device log on iOS and Android, and crash reporters,
//! sysdiagnose and `adb logcat` collect that log. Being on screen does not
//! make a value safe to log. `cb: dice-continue` once printed the first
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
    /// If set, the nearest earlier occurrence of this text must open the
    /// block the macro sits in: no `}` between it and the macro (the gate
    /// that keeps the line out of store builds).
    gated_by: Option<&'static str>,
    /// Why it is safe. Read by people, not the test.
    #[allow(dead_code)]
    why: &'static str,
}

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
        gated_by: Some("test_hooks_show_words()"),
        why: "UI automation reads the phrase to finish the backup quiz; \
              needs APP_TEST_SHOW_WORDS and test hooks (debug or the \
              ui-test-hooks feature), so never in a store build",
    },
    Allowed {
        file: "graffito-shell/src/app/screens/backup_words.rs",
        body: r#""cb-test: words={phrase}""#,
        gated_by: Some("test_hooks_show_words()"),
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
fn no_output_macro_interpolates_seed_material() {
    let shell = Path::new(env!("CARGO_MANIFEST_DIR"));
    let repo = shell.parent().expect("repo root");
    let mut bad = Vec::new();
    let mut used = vec![0usize; ALLOWLIST.len()];
    for root in [shell.join("src"), repo.join("src")] {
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
                            let opens_block =
                                src[..at].rfind(gate).is_some_and(|g| !src[g..at].contains('}'));
                            if !opens_block {
                                bad.push(format!("{rel}:{line}: allowlisted line must sit directly under `{gate}`"));
                            }
                        }
                        used[ix] += 1;
                    }
                    None => bad.push(format!("{rel}:{line}: {name}!({norm}) interpolates {hits:?}")),
                }
            }
        }
        // An empty walk would pass silently.
        assert!(files.len() >= 5, "only {} files under {}", files.len(), root.display());
        assert!(ncalls >= 20, "only {ncalls} output macros under {}", root.display());
    }
    assert!(
        bad.is_empty(),
        "these log seed material (stdout reaches the device log; on screen is not a reason). \
         Log a count or a kind instead, or add a commented ALLOWLIST entry:\n{}",
        bad.join("\n")
    );
    let off: Vec<_> =
        ALLOWLIST.iter().zip(&used).filter(|(_, u)| **u != 1).map(|(a, u)| (a.file, *u)).collect();
    assert!(off.is_empty(), "ALLOWLIST entries must match exactly one call (file, matches): {off:?}");
}
