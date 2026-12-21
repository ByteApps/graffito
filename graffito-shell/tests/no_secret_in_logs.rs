//! Source check: no output macro (`println!`, `eprintln!`, `print!`,
//! `eprint!`, `dbg!`, the panics and asserts, `write!`/`writeln!`, and
//! `.expect(&format!(…))`; see [`MACROS`]) in shipped code under
//! `graffito-shell/src`, the Slint app's `src/`, `graffito-ffi/src` or
//! `graffito-platform/src` interpolates seed material: a value whose name mentions `dice_entropy`, `mnemonic`, `seed`,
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
//! `#[cfg(test)]` code is skipped: it never ships (see [`strip_cfg_test`]).
//!
//! The scanner skips comments, strings and char literals by hand. So that a
//! desync (a literal it misreads, hiding every later macro in the file) also
//! goes red, each file's scanned call count must equal a plain count of the
//! macro names outside comments ([`naive_count`]).

use std::path::{Path, PathBuf};

/// Substrings (of a lowercased identifier) that mark seed material.
const NAMES: &[&str] = &["dice_entropy", "mnemonic", "seed", "entropy", "phrase", "rolls"];

/// The macros that write to stdout or stderr, or to a writer that may be
/// one. Panic and assert messages go to stderr, which Android forwards to
/// logcat. `.expect(&format!(…))` is scanned too (as `format`).
const MACROS: &[&str] = &[
    "println", "eprintln", "print", "eprint", "dbg", "panic", "unreachable", "todo", "assert",
    "assert_eq", "assert_ne", "write", "writeln",
];

/// The `format!` whose result is a panic message.
const EXPECT_FORMAT: &str = "expect(&format!";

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
    // Exactly one char, possibly several bytes, then the closing quote:
    // `<'a, 'b>` is two lifetimes, not a char.
    let lead = *s.get(i + 1)?;
    let len = match lead {
        0x00..=0x7f => 1,
        0xc0..=0xdf => 2,
        0xe0..=0xef => 3,
        _ => 4,
    };
    (s.get(i + 1 + len) == Some(&b'\'') && lead != b'\'').then_some(i + 2 + len)
}

/// If a comment starts at `i`, its end (`//` to the end of the line, or a
/// `/* */` span).
fn comment_at(s: &[u8], i: usize) -> Option<usize> {
    if s[i..].starts_with(b"//") {
        return Some(i + s[i..].iter().position(|&c| c == b'\n').unwrap_or(s.len() - i));
    }
    if s[i..].starts_with(b"/*") {
        return Some(i + s[i..].windows(2).position(|w| w == b"*/").map_or(s.len() - i, |p| p + 2));
    }
    None
}

/// Every output macro call in `src`: (byte offset, macro name, body between
/// the outer parentheses).
fn macro_calls(src: &str) -> Vec<(usize, &'static str, &str)> {
    let s = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        // Skip comments, strings and chars so text inside them is not code.
        if let Some(end) = comment_at(s, i) {
            i = end;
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
            // Longest name first, so `assert_eq` is not read as `assert`.
            let hit = MACROS
                .iter()
                .filter(|m| s[i..].starts_with(m.as_bytes()) && s.get(i + m.len()) == Some(&b'!'))
                .max_by_key(|m| m.len())
                .map(|m| (*m, i + m.len() + 1))
                .or_else(|| {
                    s[i..].starts_with(EXPECT_FORMAT.as_bytes()).then_some(("format", i + EXPECT_FORMAT.len()))
                });
            if let Some((name, after_bang)) = hit {
                let mut k = after_bang;
                while s.get(k).is_some_and(|c| c.is_ascii_whitespace()) {
                    k += 1;
                }
                if s.get(k) == Some(&b'(') {
                    let open = k;
                    let mut depth = 0;
                    let mut m = open;
                    while m < s.len() {
                        // A comment inside the arguments may hold a `)`.
                        if let Some(end) = comment_at(s, m) {
                            m = end;
                            continue;
                        }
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
                    out.push((i, name, &src[open + 1..m]));
                    i = m + 1;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

/// The `{name}` captures in a format string.
fn captures(fmt: &str, out: &mut Vec<String>) {
    let f = fmt.as_bytes();
    let mut k = 0;
    while k < f.len() {
        if f[k] == b'{' {
            if f.get(k + 1) == Some(&b'{') {
                k += 2;
                continue;
            }
            let name: String = fmt[k + 1..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !name.is_empty() && !name.chars().all(|c| c.is_ascii_digit()) {
                out.push(name);
            }
        }
        k += 1;
    }
}

/// The names in `body` that interpolate seed material: `{name}` captures in
/// its string literals (the format string is not always first: `assert!`,
/// `write!`), and every identifier in its code. Strict on purpose: an
/// `assert!` condition is printed only as source text, but `assert_eq!`
/// prints its values, and telling them apart is not worth a gap.
fn secret_names(macro_name: &str, body: &str) -> Vec<String> {
    let b = body.as_bytes();
    let mut idents = Vec::new();
    let mut k = 0;
    while k < b.len() {
        if let Some(end) = comment_at(b, k) {
            k = end;
            continue;
        }
        if k == 0 || !is_ident(b[k - 1]) {
            if let Some((start, end, after)) = string_at(b, k) {
                if macro_name != "dbg" {
                    captures(&body[start..end], &mut idents);
                }
                k = after;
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

/// Output macro names outside comments, counted plainly, line by line and
/// independently of the scanner: each line is cut at a `//`, and `/* */`
/// spans are dropped, where the `//` or `/*` sits outside double quotes on
/// that line (an even number of `"` before it). A name straight after a `"`
/// is quoted source (a string holding a `println!(…)` to search for), not a
/// call, and is not counted.
fn naive_count(src: &str) -> usize {
    let mut in_block = false;
    let mut total = 0;
    for line in src.lines() {
        let mut code = String::new();
        let mut rest = line;
        if in_block {
            match rest.find("*/") {
                Some(e) => {
                    rest = &rest[e + 2..];
                    in_block = false;
                }
                None => continue,
            }
        }
        let mut quotes = 0;
        let b = rest.as_bytes();
        let mut k = 0;
        while k < b.len() {
            if b[k] == b'"' && (k == 0 || b[k - 1] != b'\\') {
                quotes += 1;
            }
            if quotes % 2 == 0 && b[k..].starts_with(b"//") {
                break;
            }
            if quotes % 2 == 0 && b[k..].starts_with(b"/*") {
                match rest[k + 2..].find("*/") {
                    Some(e) => {
                        k += 2 + e + 2;
                        continue;
                    }
                    None => {
                        in_block = true;
                        break;
                    }
                }
            }
            code.push(b[k] as char);
            k += 1;
        }
        let cb = code.as_bytes();
        let calls: usize = MACROS
            .iter()
            .map(|m| {
                code.match_indices(&format!("{m}!"))
                    .filter(|&(i, _)| i == 0 || !is_ident(cb[i - 1]) && cb[i - 1] != b'"')
                    .count()
            })
            .sum();
        total += calls + code.matches(EXPECT_FORMAT).count();
    }
    total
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

/// `src` with every `#[cfg(test)]` or `#[cfg(all(test, …))]` item blanked (spaces, newlines kept, so
/// offsets and line numbers hold), and the names of `#[cfg(test)] mod X;`
/// files it declares. Test code never ships, and its asserts name seed
/// variables freely. An item's end is checked: a block must close on its
/// own first line, or on a line that is just `}` at the attribute's
/// indent, or the item is reported
/// in `Err` rather than risk blanking shipped code.
fn strip_cfg_test(src: &str) -> Result<(String, Vec<String>), String> {
    let mut out = src.as_bytes().to_vec();
    let s = src.as_bytes();
    let mut mods = Vec::new();
    let mut from = 0;
    while let Some(a) = src[from..].find("#[cfg(").map(|a| a + from) {
        let line_start = src[..a].rfind('\n').map_or(0, |i| i + 1);
        let indent = &src[line_start..a];
        let line_end = a + src[a..].find('\n').unwrap_or(src.len() - a);
        let attr = src[a..line_end].trim_end();
        // Test-only: `test` alone or as a term of `all(…)`; never `not(test)`
        // or `any(test, …)`, which also compile outside tests.
        let test_only = attr == "#[cfg(test)]" || attr.starts_with("#[cfg(all(test,") && attr.ends_with(")]");
        if !indent.trim().is_empty() || !test_only {
            from = line_end;
            continue; // Not a test-only attribute line.
        }
        // The item: skip further attribute lines, then up to the first `;` or `{`.
        let mut k = line_end;
        loop {
            while k < s.len() && s[k].is_ascii_whitespace() {
                k += 1;
            }
            if s[k..].starts_with(b"#[") {
                k += src[k..].find(']').ok_or("unclosed attribute")? + 1;
            } else {
                break;
            }
        }
        let item = k;
        let stop = k + src[k..].find([';', '{']).ok_or("cfg(test) item without an end")?;
        let end = if s[stop] == b';' {
            let decl = src[item..stop].trim();
            if let Some(name) = decl.strip_prefix("mod ").or_else(|| decl.strip_prefix("pub mod ")) {
                mods.push(name.trim().to_string());
            }
            stop + 1
        } else {
            let mut depth = 0;
            let mut m = stop;
            loop {
                if m >= s.len() {
                    return Err(format!("unclosed cfg(test) item at byte {a}"));
                }
                if let Some(e) = comment_at(s, m) {
                    m = e;
                    continue;
                }
                if !is_ident(s[m - 1]) {
                    if let Some((_, _, e)) = string_at(s, m) {
                        m = e;
                        continue;
                    }
                    if let Some(e) = char_at(s, m) {
                        m = e;
                        continue;
                    }
                }
                match s[m] {
                    b'{' => depth += 1,
                    b'}' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    _ => {}
                }
                m += 1;
            }
            let close_start = src[..m].rfind('\n').map_or(0, |i| i + 1);
            let one_line = !src[item..m].contains('\n');
            if !one_line && &src[close_start..m] != indent {
                let line = src[..a].matches('\n').count() + 1;
                return Err(format!("line {line}: the cfg(test) item's closing `}}` is not at its indent"));
            }
            m + 1
        };
        for b in &mut out[line_start..end] {
            if *b != b'\n' {
                *b = b' ';
            }
        }
        from = end;
    }
    Ok((String::from_utf8(out).map_err(|e| e.to_string())?, mods))
}

/// The files of a root that are `#[cfg(test)]` modules: `dir/X.rs`, or
/// anything under `dir/X/`, where a file in `dir` (its `mod.rs`, `lib.rs`
/// or `main.rs`, or `dir/../Y.rs` for `dir = Y/`) declares `#[cfg(test)]
/// mod X;`.
fn test_only_files(files: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for f in files {
        let src = std::fs::read_to_string(f).expect("read source");
        let Ok((_, mods)) = strip_cfg_test(&src) else { continue };
        let stem = f.file_stem().unwrap().to_string_lossy().into_owned();
        let dir = if ["mod", "lib", "main"].contains(&stem.as_str()) {
            f.parent().unwrap().to_path_buf()
        } else {
            f.parent().unwrap().join(&stem)
        };
        for m in mods {
            out.push(dir.join(format!("{m}.rs")));
            out.push(dir.join(&m));
        }
    }
    out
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

    // Every scanned macro, the format string not always first, and the
    // `format!` of an `expect`.
    let all = r#"panic!("{seed}"); unreachable!("{}", phrase); todo!("{mnemonic}");
        assert!(ok, "{seed_hex}"); assert_eq!(a, entropy); assert_ne!(phrase_b, c);
        write!(f, "{rolls}"); writeln!(f, "{}", dice_entropy(r)); x.expect(&format!("bad {entropy_hex}"));"#;
    let found: Vec<String> =
        macro_calls(all).into_iter().flat_map(|(_, n, b)| secret_names(n, b)).collect();
    assert_eq!(
        found,
        ["seed", "phrase", "mnemonic", "seed_hex", "entropy", "phrase_b", "rolls", "dice_entropy", "entropy_hex"]
    );
    assert_eq!(macro_calls(all).len(), 9);
    assert_eq!(naive_count(all), 9);

    // A comment inside the arguments holding a `)` does not end the body.
    let commented_args = "println!(\"{}\", /* ) */ seed);\neprintln!(\"{}\",\n    // closes ) early?\n    mnemonic);";
    let found: Vec<String> =
        macro_calls(commented_args).into_iter().flat_map(|(_, n, b)| secret_names(n, b)).collect();
    assert_eq!(found, ["seed", "mnemonic"]);

    // Commented-out macros are not counted plainly either; a `/*` in a
    // string opens no comment.
    let commented_out = "/* println!(\"{seed}\");\n   eprintln!(\"x\"); */\nlet a = 1; // println!(\"{seed}\")\nlet g = \"src/*.rs\"; println!(\"x\");";
    assert_eq!(naive_count(commented_out), 1);
    assert_eq!(macro_calls(commented_out).len(), 1);

    // Lifetimes are not char literals.
    let lifetimes = "fn f<'a,'b>(x: &'a str, y: &'b str) { println!(\"{}\", seed); }";
    let found: Vec<String> =
        macro_calls(lifetimes).into_iter().flat_map(|(_, n, b)| secret_names(n, b)).collect();
    assert_eq!(found, ["seed"]);
    assert_eq!(char_at(b"'a,'b>", 0), None);
    assert_eq!(char_at("'é'".as_bytes(), 0), Some(4));
    assert_eq!(char_at(b"'\\''", 0), Some(4));

    let clean = r#"println!("cb: backup-quiz entropy err"); println!("cb: entropy-source {kind} words={words}");
        // println!("{mnemonic}") in a comment
        let s = "println!(\"{seed}\")";"#;
    let found: Vec<String> =
        macro_calls(clean).into_iter().flat_map(|(_, n, b)| secret_names(n, b)).collect();
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn cfg_test_items_are_skipped_and_shipped_code_is_not() {
    let src = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() { println!(\"{seed}\"); }\n}\n#[cfg(all(test, feature = \"app\"))]\nfn t2() { panic!(\"{phrase}\"); }\n#[cfg(not(test))]\nfn shipped() { println!(\"{mnemonic}\"); }\n#[cfg(test)]\nmod more_tests;\nfn after() { eprintln!(\"{rolls}\"); }\n";
    let (stripped, mods) = strip_cfg_test(src).unwrap();
    assert_eq!(stripped.len(), src.len());
    assert_eq!(stripped.lines().count(), src.lines().count());
    let found: Vec<String> =
        macro_calls(&stripped).into_iter().flat_map(|(_, n, b)| secret_names(n, b)).collect();
    assert_eq!(found, ["mnemonic", "rolls"]);
    assert_eq!(mods, ["more_tests"]);
    // A block that does not close at its attribute's indent is an error,
    // never a guess that could blank shipped code.
    assert!(strip_cfg_test("#[cfg(test)]\nmod tests {\n    fn t() {}\n    }\nfn shipped() {}\n").is_err());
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
        (shell.join("src"), 5, 100),
        (repo.join("src"), 5, 20),
        (repo.join("graffito-ffi/src"), 5, 2),
        (repo.join("graffito-platform/src"), 5, 10),
    ];
    for (root, min_files, min_calls) in roots {
        let mut files = Vec::new();
        rust_files(&root, &mut files);
        let tests = test_only_files(&files);
        let mut ncalls = 0;
        let mut skipped = 0;
        for f in &files {
            let rel = f.strip_prefix(repo).unwrap().to_string_lossy().replace('\\', "/");
            if tests.iter().any(|t| f == t || f.starts_with(t) && t.extension().is_none()) {
                skipped += 1;
                continue;
            }
            let raw = std::fs::read_to_string(f).expect("read source");
            let src = match strip_cfg_test(&raw) {
                Ok((src, _)) => src,
                Err(e) => {
                    bad.push(format!("{rel}: {e}"));
                    continue;
                }
            };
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
        eprintln!(
            "{}: {} files ({skipped} cfg(test) files skipped), {ncalls} output macros",
            root.display(),
            files.len()
        );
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
