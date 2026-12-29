//! Source contract: key material on `State` is never `pub`. The adapter and
//! the flow tests reach it through narrow borrow-only accessors
//! (`has_material`, `*_for_test`), so a front end cannot clone a seed out of
//! the state machine by field access. The secret fields live on `KeyState`
//! (`src/app/key_state.rs`), held by `State` as its `keys` field.

/// `State` fields that hold key material or a seed in some form.
const SECRET_FIELDS: &[&str] = &["ident", "keys"];

/// `KeyState` fields: each holds key material, a secret or a flag about one.
const KEY_STATE_FIELDS: &[&str] = &[
    "core_rpc_session_creds",
    "core_rpc_login_dropped",
    "material",
    "pending_mnemonic",
    "pending_import",
    "dice_rolls",
    "pq_imported",
    "pending_unlock",
    "pq_look",
    "reveal_asked",
    "person_ask",
    "person_pass",
    "import_asked",
    "pq_passphrase_generated",
    "reveal_formats",
    "cloud",
    "nbk",
];

/// Field names declared `pub name:` (fully public) in `struct <name> { .. }`.
fn public_fields_of(src: &str, name: &str) -> Vec<String> {
    let start = src.find(&format!("\npub struct {name} {{")).expect("struct") + 1;
    let body = &src[start..];
    let end = body.find("\n}\n").expect("end of struct");
    body[..end]
        .lines()
        .filter_map(|l| {
            let t = l.trim_start();
            let rest = t.strip_prefix("pub ")?;
            if rest.starts_with('(') {
                return None;
            }
            Some(rest.split(':').next()?.trim().to_string())
        })
        .collect()
}

fn leaks(src: &str) -> Vec<String> {
    leaks_of(src, "State", SECRET_FIELDS)
}

fn leaks_of(src: &str, name: &str, secret: &[&str]) -> Vec<String> {
    let public = public_fields_of(src, name);
    secret.iter().filter(|f| public.iter().any(|p| p == *f)).map(|f| f.to_string()).collect()
}

#[test]
fn secret_state_fields_are_not_pub() {
    let src = include_str!("../src/app/mod.rs");
    let all = {
        // every secret field must still exist, or the list has gone stale
        let start = src.find("\npub struct State {").unwrap();
        SECRET_FIELDS.iter().all(|f| src[start..].contains(&format!("{f}:")))
    };
    assert!(all, "SECRET_FIELDS names a field State no longer has");
    assert!(leaks(src).is_empty(), "key-material fields made pub: {:?}", leaks(src));
}

#[test]
fn key_state_fields_are_not_pub() {
    let src = include_str!("../src/app/key_state.rs");
    let start = src.find("\npub struct KeyState {").expect("struct KeyState in key_state.rs");
    let body = &src[start..start + src[start..].find("\n}\n").unwrap()];
    for f in KEY_STATE_FIELDS {
        assert!(body.contains(&format!("{f}:")), "KEY_STATE_FIELDS names {f}, which KeyState no longer has");
    }
    // A new field on KeyState must be added to the list (and so stay non-pub).
    let declared = body.lines().filter(|l| {
        let code = l.split("//").next().unwrap_or("").trim();
        code.contains(':') && code.ends_with(',')
    }).count();
    assert_eq!(declared, KEY_STATE_FIELDS.len(), "KeyState has a field KEY_STATE_FIELDS does not list");
    let leaked = leaks_of(src, "KeyState", KEY_STATE_FIELDS);
    assert!(leaked.is_empty(), "key-material fields made pub: {leaked:?}");
}

#[test]
fn the_scanner_flags_a_pub_secret_and_spares_pub_crate() {
    let bad = "x\npub struct State {\n    pub keys: KeyState,\n    pub(crate) ident: u8,\n    pub view: u8,\n}\n";
    assert_eq!(leaks(bad), vec!["keys".to_string()]);
    let good = "x\npub struct State {\n    pub(crate) keys: KeyState,\n    pub view: u8,\n}\n";
    assert!(leaks(good).is_empty());
    let bad_ks = "x\npub struct KeyState {\n    pub material: Option<String>,\n    pub(crate) dice_rolls: u8,\n}\n";
    assert_eq!(leaks_of(bad_ks, "KeyState", KEY_STATE_FIELDS), vec!["material".to_string()]);
}

/// The fields of `struct <name>` among `fields` that are NOT declared exactly
/// `pub(in crate::app) <field>:`.
fn not_app_only<'a>(src: &str, name: &str, fields: &[&'a str]) -> Vec<&'a str> {
    let start = src.find(&format!("\npub struct {name} {{")).expect("struct");
    let body = &src[start..start + src[start..].find("\n}\n").expect("end of struct")];
    fields
        .iter()
        .filter(|f| {
            let want = format!("pub(in crate::app) {f}:");
            !body.lines().any(|l| l.trim_start().starts_with(&want))
        })
        .copied()
        .collect()
}

/// `State::ident`, `State::keys` and every `KeyState` field are visible inside `crate::app`
/// only. That is what stops `crate::driver` (off the key-path list) from
/// reading one: `st.keys.material` there does not compile. `pub(crate)`
/// would let it.
#[test]
fn key_fields_are_visible_inside_app_only() {
    let state = include_str!("../src/app/mod.rs");
    let keys = include_str!("../src/app/key_state.rs");
    let wide = not_app_only(state, "State", SECRET_FIELDS);
    assert!(wide.is_empty(), "State's secret fields must be pub(in crate::app): {wide:?}");
    let wide = not_app_only(keys, "KeyState", KEY_STATE_FIELDS);
    assert!(wide.is_empty(), "KeyState fields must be pub(in crate::app): {wide:?}");
    // The driver must stay outside `app`, or the boundary is gone.
    let root = include_str!("../src/lib.rs");
    assert!(root.lines().any(|l| l == "pub mod driver;"), "the driver is declared at the crate root");
    assert!(!state.lines().any(|l| l.trim_end().ends_with("mod driver;")), "the driver is not a module of app");
    // negative control
    let bad = "x\npub struct KeyState {\n    pub(crate) material: u8,\n    pub(in crate::app) dice_rolls: u8,\n}\n";
    assert_eq!(not_app_only(bad, "KeyState", &["material", "dice_rolls"]), vec!["material"]);
}

/// The functions among `names` that `src` does not declare exactly
/// `pub(in crate::app) fn <name>(`, at any indent.
fn fns_not_app_only<'a>(src: &str, names: &[&'a str]) -> Vec<&'a str> {
    names
        .iter()
        .filter(|n| {
            let want = format!("pub(in crate::app) fn {n}(");
            !src.lines().any(|l| l.trim_start().starts_with(&want))
        })
        .copied()
        .collect()
}

/// Functions that take, return, stage, activate or wipe key material, a
/// phrase or the dice rolls, and have no caller outside `crate::app`: the
/// driver must not be able to name one. Those with a caller outside are
/// denied by name in `scripts/check-key-review.py`.
#[test]
fn key_functions_are_visible_inside_app_only() {
    let table: &[(&str, &str, &[&str])] = &[
        ("screens/quantum_keys.rs", include_str!("../src/app/screens/quantum_keys.rs"), &["derive_leaf_value", "mlkem_secrets_for"]),
        ("screens/onboarding.rs", include_str!("../src/app/screens/onboarding.rs"), &["stage_new_mnemonic", "finish_restore"]),
        ("screens/settings.rs", include_str!("../src/app/screens/settings.rs"), &["apply_reveal_private"]),
        ("pending.rs", include_str!("../src/app/pending.rs"), &["apply_bundle_to_notebook_file"]),
        ("screens/account_picker.rs", include_str!("../src/app/screens/account_picker.rs"), &["account_rows_from", "account_rows", "show_account_picker", "index_rows_from", "finish_append"]),
        ("util.rs", include_str!("../src/app/util.rs"), &["is_hierarchical"]),
        ("screens/confirm.rs", include_str!("../src/app/screens/confirm.rs"), &["reopen_own_note"]),
        ("screens/import_key.rs", include_str!("../src/app/screens/import_key.rs"), &["import_label", "phrase_progress"]),
        ("key_state.rs", include_str!("../src/app/key_state.rs"), &["clear_pending_mnemonic", "getrandom_fill", "clear_pq_passphrase_generated", "activate_from", "seed_for", "seed_or_say_unlock"]),
        ("screens/private_keys.rs", include_str!("../src/app/screens/private_keys.rs"), &["clear_reveal"]),
        ("screens/dice.rs", include_str!("../src/app/screens/dice.rs"), &["update_dice_ui"]),
        ("screens/note.rs", include_str!("../src/app/screens/note.rs"), &["clear_note_secrets"]),
        ("screens/ui.rs", include_str!("../src/app/screens/ui.rs"), &["clear_pq_secret_fields"]),
    ];
    for (file, src, names) in table {
        let wide = fns_not_app_only(src, names);
        assert!(wide.is_empty(), "{file}: these must be pub(in crate::app): {wide:?}");
    }
    // negative control
    let bad = "pub(crate) fn a(x: u8) {}\n    pub(in crate::app) fn b() {}\npub fn c() {}\n// pub(in crate::app) fn d(\n";
    assert_eq!(fns_not_app_only(bad, &["a", "b", "c", "d"]), vec!["a", "c", "d"]);
}

/// The declared type of `field` inside `struct KeyState { .. }`.
fn key_state_type<'a>(src: &'a str, field: &str) -> &'a str {
    let start = src.find("\npub struct KeyState {").expect("struct KeyState");
    let body = &src[start..start + src[start..].find("\n}\n").unwrap()];
    let line = body
        .lines()
        .find(|l| l.trim_start().trim_start_matches("pub(in crate::app) ").starts_with(&format!("{field}:")))
        .unwrap_or_else(|| panic!("KeyState has no field {field}"));
    let ty = line.split_once(&format!("{field}:")).unwrap().1;
    ty.split("//").next().unwrap().trim().trim_end_matches(',')
}

/// The string secrets on `KeyState` are wipe-on-drop types, so dropping or
/// replacing one zeroizes it. A plain `String` here was never wiped.
#[test]
fn key_state_string_secrets_are_zeroizing() {
    let src = include_str!("../src/app/key_state.rs");
    for (field, want) in [
        ("material", "SeedCell"),
        ("pending_mnemonic", "Option<Zeroizing<String>>"),
        ("pending_import", "Option<Zeroizing<String>>"),
        ("dice_rolls", "Zeroizing<String>"),
        ("pq_passphrase_generated", "Option<Zeroizing<String>>"),
    ] {
        assert_eq!(key_state_type(src, field), want, "KeyState.{field} must stay wipe-on-drop");
    }
    let cell = include_str!("../src/app/seed_cell.rs");
    assert!(cell.contains("struct Held {\n    text: Zeroizing<String>,\n"), "SeedCell's text must stay wipe-on-drop");
    // negative control: the scanner reads a plain String as a plain String
    let bad = "x\npub struct KeyState {\n    pub(in crate::app) pq_passphrase_generated: Option<String>,\n}\n";
    assert_eq!(key_state_type(bad, "pq_passphrase_generated"), "Option<String>");
}

/// The compose passphrase the shell hands to app-core stays wipe-on-drop
/// there: `ComposeRequest.pq_password` was a plain `Option<String>`.
#[test]
fn compose_request_passphrase_is_zeroizing() {
    fn field_type<'a>(src: &'a str, field: &str) -> Option<&'a str> {
        let body = src.split("pub struct ComposeRequest").nth(1)?;
        let body = &body[..body.find("\n}\n")?];
        body.lines()
            .map(str::trim)
            .find_map(|l| l.strip_prefix(&format!("pub {field}: ")))
            .map(|t| t.trim_end_matches(','))
    }
    let src = include_str!("../../app-core/src/compose.rs");
    assert_eq!(
        field_type(src, "pq_password"),
        Some("Option<zeroize::Zeroizing<String>>"),
        "ComposeRequest.pq_password must stay wipe-on-drop"
    );
    // The shell builds it wipe-on-drop from the first copy.
    let shell = include_str!("../src/app/screens/compose.rs");
    assert!(
        shell.contains("let p = Zeroizing::new(self.view.compose.pq_passphrase_text.as_str().to_string());"),
        "the compose passphrase must be copied straight into a Zeroizing"
    );
    // negative control: the scanner reads a plain String as a plain String
    let bad = "pub struct ComposeRequest<'a> {\n    pub pq_password: Option<String>,\n}\n";
    assert_eq!(field_type(bad, "pq_password"), Some("Option<String>"));
}

/// The test-only borrows of secrets do not exist in a release build without
/// test hooks: each has the same cfg gate directly above it.
#[test]
fn for_test_secret_accessors_are_cfg_gated() {
    let src = include_str!("../src/app/key_state.rs");
    let gate = r#"#[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]"#;
    for name in ["material_for_test", "pending_mnemonic_for_test", "dice_rolls_for_test", "pq_imported_for_test"] {
        let lines: Vec<&str> = src.lines().collect();
        let i = lines
            .iter()
            .position(|l| l.contains(&format!("pub fn {name}(")))
            .unwrap_or_else(|| panic!("{name} not found in key_state.rs"));
        let above: Vec<&str> = lines[i.saturating_sub(2)..i].iter().map(|l| l.trim()).collect();
        assert!(above.contains(&gate), "{name} is not gated by {gate}");
    }
}

/// Copy tokens that turn a wiped secret into a plain, never-wiped `String`.
const COPY_TOKENS: &[&str] = &["String::from(", ".to_string()", ".to_owned()", "format!("];
const STRING_SECRETS: &[&str] = &["material", "pending_mnemonic", "pending_import", "dice_rolls", "pq_passphrase_generated"];

/// Lines that read a `KeyState` string secret and copy it into a plain
/// `String` on the same line. An assignment INTO the field (`keys.x = ..`)
/// is a write, not a copy, and the old `|z| String::from(z.as_str())`
/// unwrap is flagged wherever it appears.
fn plain_copies(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in src.lines() {
        let code = line.split("//").next().unwrap_or("");
        if code.contains("|z| String::from(z.as_str())") {
            out.push(line.trim().to_string());
            continue;
        }
        let reads = code.contains(".seed_for(") || code.contains(".seed_or_say_unlock(") || STRING_SECRETS.iter().any(|f| {
            let pat = format!("keys.{f}");
            code.match_indices(&pat).any(|(i, _)| {
                let rest = &code[i + pat.len()..];
                let ident_end = !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_');
                let t = rest.trim_start();
                // `SeedCell::set` takes a wiping string, so it is a write too.
                let assign = (t.starts_with('=') && !t.starts_with("==")) || t.starts_with(".set(");
                ident_end && !assign
            })
        });
        if reads && COPY_TOKENS.iter().any(|t| code.contains(t)) && !code.contains("Zeroizing::new(") {
            out.push(line.trim().to_string());
        }
    }
    out
}

fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).expect("read_dir") {
        let p = e.expect("entry").path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn shell_never_copies_a_string_secret_into_a_plain_string() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    assert!(files.len() > 20, "scanned too few files ({}), wrong root?", files.len());
    let mut bad = Vec::new();
    for f in &files {
        let src = std::fs::read_to_string(f).expect("read");
        for l in plain_copies(&src) {
            bad.push(format!("{}: {l}", f.strip_prefix(&root).unwrap().display()));
        }
    }
    assert!(bad.is_empty(), "key-state secret copied into a plain String: {bad:#?}");
}

#[test]
fn the_copy_scanner_flags_copies_and_spares_writes() {
    assert_eq!(plain_copies("let m = st.keys.material.as_ref().map(|z| String::from(z.as_str()));").len(), 1);
    assert_eq!(plain_copies("    .map(|z| String::from(z.as_str()))").len(), 1);
    assert_eq!(plain_copies("let p = self.keys.pending_mnemonic.as_deref().unwrap().to_string();").len(), 1);
    assert_eq!(plain_copies("let m = st.seed_for(\"x\").unwrap().to_string();").len(), 1);
    assert!(plain_copies("st.keys.material = Some(Zeroizing::new(m.trim().to_string()));").is_empty());
    assert!(plain_copies("let m = st.keys.material.clone();").is_empty());
    assert!(plain_copies("let ok = st.keys.material_cache.to_string();").is_empty());
}

/// Code lines of `src` (lines starting with `//` dropped).
fn code_lines(src: &str) -> impl Iterator<Item = &str> {
    src.lines().filter(|l| !l.trim_start().starts_with("//"))
}

/// What each `.to_string()` in the code of `src` is called on: the path, calls
/// included, before it (`m`, `f(x).unwrap()`); empty for a literal. A chain
/// split over lines is joined first.
fn to_string_receivers(src: &str) -> Vec<String> {
    let mut code = String::new();
    for l in code_lines(src).map(str::trim) {
        if !l.starts_with('.') {
            code.push('\n');
        }
        code.push_str(l);
    }
    code.match_indices(".to_string()")
        .map(|(at, _)| {
            let mut depth = 0;
            let mut start = at;
            for (i, c) in code[..at].char_indices().rev() {
                match c {
                    ')' | ']' => depth += 1,
                    '(' | '[' if depth > 0 => depth -= 1,
                    _ if depth > 0 || c.is_alphanumeric() || "_.:?".contains(c) => {}
                    _ => break,
                }
                start = i;
            }
            code[start..at].to_string()
        })
        .collect()
}

/// The receivers in `src` that are not on `known`.
fn unknown_receivers(src: &str, known: &[&str]) -> Vec<String> {
    to_string_receivers(src).into_iter().filter(|r| !r.is_empty() && !known.contains(&r.as_str())).collect()
}

/// The receivers in `src` whose last name is `name` (`m`, `self.m`; not `item`).
fn receivers_named(src: &str, name: &str) -> Vec<String> {
    let last = |r: &String| r.rsplit(|c: char| !(c.is_alphanumeric() || c == '_')).next() == Some(name);
    to_string_receivers(src).into_iter().filter(last).collect()
}

/// Whether the code of `src` names `to_string` by path (`ToString::to_string(&m)`,
/// `.map(ToString::to_string)`), which has no receiver to check.
fn to_string_by_path(src: &str) -> bool {
    let code: String = code_lines(src).flat_map(str::chars).filter(|c| !c.is_whitespace()).collect();
    code.contains("::to_string")
}

/// The code of `src` up to its `mod tests`.
fn without_tests(src: &str) -> &str {
    src.split("\nmod tests {").next().unwrap_or(src)
}

/// Each code line of `src` that names a mnemonic (its type, or a function
/// that returns one), with the 12 code lines after it.
fn near_mnemonics(src: &str) -> Vec<String> {
    let lines: Vec<&str> = code_lines(src).collect();
    let makes = ["Mnemonic", "key_scan_mnemonic(", "generate_mnemonic(", "mnemonic_from_dice(", "seedqr::"];
    (0..lines.len())
        .filter(|&i| makes.iter().any(|m| lines[i].contains(m)))
        .map(|i| lines[i..lines.len().min(i + 13)].join("\n"))
        .collect()
}

/// The recovery phrase leaves a `Mnemonic` only through
/// `app_core::identity::mnemonic_phrase` (one pre-sized wipe-on-drop
/// buffer), never `Display`, which reallocates a plain `String`. The files
/// that hold a `Mnemonic` list everything they call `to_string()` on, so a
/// mnemonic is caught under any name that is not on that file's list.
/// `src/lib.rs` calls it on dozens of UI strings, so there it is caught under
/// any name in the 12 lines after a mnemonic, and elsewhere only as `m`.
/// `to_string` by path is refused in all of them. `format!` and a helper that
/// takes `impl Display` are not caught.
#[test]
fn staged_phrases_never_come_from_display() {
    let salt = "self.view.backup_words.entropy_salt.as_str()";
    let import = "self.view.import_key.import_text.as_str()";
    for (name, src, known) in [
        ("backup_words.rs", include_str!("../src/app/screens/backup_words.rs"), &[salt][..]),
        ("dice.rs", include_str!("../src/app/screens/dice.rs"), &[]),
        ("entropy_source.rs", include_str!("../src/app/screens/entropy_source.rs"), &[]),
        ("onboarding.rs", include_str!("../src/app/screens/onboarding.rs"), &[salt, import]),
        ("keyexport.rs", include_str!("../../app-core/src/keyexport.rs"), &["node", "acct", "xpub", "e", "material_str.trim()"]),
        ("scan.rs", include_str!("../src/scan.rs"), &["t", "extract_descriptor(t)"]),
    ] {
        assert!(!to_string_by_path(without_tests(src)), "{name}: to_string named by path: its argument is not checked");
        let bad = unknown_receivers(without_tests(src), known);
        assert!(bad.is_empty(), "{name}: to_string() on {bad:?}: a mnemonic goes through mnemonic_phrase, anything else on the list here");
    }
    let lib = include_str!("../../src/lib.rs");
    assert!(!to_string_by_path(lib), "src/lib.rs: to_string named by path: its argument is not checked");
    let bad = receivers_named(lib, "m");
    assert!(bad.is_empty(), "src/lib.rs: a mnemonic copied through Display: to_string() on {bad:?}");
    let near = near_mnemonics(lib);
    assert!(!near.is_empty(), "src/lib.rs: the import scan's mnemonic is found");
    for lines in near {
        let bad = unknown_receivers(&lines, &[]);
        assert!(bad.is_empty(), "src/lib.rs: to_string() on {bad:?} next to a mnemonic:\n{lines}");
    }
    let scan = include_str!("../src/scan.rs");
    assert!(scan.contains("Outcome::ImportKey(Secret::from(app_core::identity::mnemonic_phrase(&m)))"));
    let onboarding = include_str!("../src/app/screens/onboarding.rs");
    assert!(onboarding.contains("pub(in crate::app) fn stage_new_mnemonic(&mut self, words: Zeroizing<String>)"));
}

#[test]
fn the_display_scanner_catches_any_name_not_on_the_list() {
    let known = &["t", "s.as_str()"];
    for (src, want) in [
        ("let p = m.to_string();", "m"),
        ("let p = phrase.to_string();", "phrase"),
        ("stage(Zeroizing::new(new_words.to_string()));", "new_words"),
        ("let p = seedqr::decode(&x).unwrap().to_string();", "seedqr::decode(&x).unwrap()"),
        ("let p = self.staged\n    .as_ref()\n    // the words\n    .unwrap()\n    .to_string();", "self.staged.as_ref().unwrap()"),
    ] {
        assert_eq!(unknown_receivers(src, known), vec![want], "{src}");
    }
    for src in ["f(t.to_string());", "let a = s.as_str().to_string();", "\"x\".to_string()", "// m.to_string()", "mnemonic_phrase(&m)"] {
        assert!(unknown_receivers(src, known).is_empty(), "{src}");
    }
    for (src, want) in [("let p = m.to_string();", "m"), ("f(self.m\n    .to_string());", "self.m"), ("f(&m.to_string());", "m")] {
        assert_eq!(receivers_named(src, "m"), vec![want], "{src}");
    }
    for src in ["item.to_string()", "from_m.to_string()", "m.len().to_string()", "// m.to_string()"] {
        assert!(receivers_named(src, "m").is_empty(), "{src}");
    }
    for src in ["ToString::to_string(&m)", "x.map(ToString::to_string)", "<Mnemonic as ToString>::to_string(&m)", "ToString::\n    to_string(&m)"] {
        assert!(to_string_by_path(src), "{src}");
    }
    for src in ["t.to_string()", "// ToString::to_string(&m)"] {
        assert!(!to_string_by_path(src), "{src}");
    }
    let near = near_mnemonics("let a = b.to_string();\nmatch key_scan_mnemonic(&p) {\n    Some(words) => words.to_string(),\n}\n");
    assert_eq!(near.iter().flat_map(|l| unknown_receivers(l, &[])).collect::<Vec<_>>(), vec!["words"]);
}

/// The node RPC password stays in the action's `Secret` up to the credential
/// store: the dispatcher and the handler borrow it. In the handler's body the
/// test refuses exactly four spellings of a copy: `pass.to_string()`,
/// `pass.to_owned()`, `pass.trim()` and `String::from(pass)`. Any other copy
/// (`pass.into()`, `format!`, a second name for `pass`) is not caught.
#[test]
fn node_rpc_password_is_borrowed() {
    let dispatch = include_str!("../src/app/dispatch.rs");
    assert!(dispatch.contains("SettingsAction::SetNodeCoreCreds(a0, a1) => self.on_set_node_core_creds(a0.into(), a1.as_str()),"));
    let settings = include_str!("../src/app/screens/settings.rs");
    let start = settings.find("pub fn on_set_node_core_creds(&mut self, user: String, pass: &str) {").expect("the handler borrows the password");
    let body = &settings[start..];
    let body = &body[..body.find("\npub fn ").expect("the next handler")];
    for copy in ["pass.to_string()", "pass.to_owned()", "pass.trim()", "String::from(pass)"] {
        assert!(!body.contains(copy), "on_set_node_core_creds copies the password: {copy}");
    }
}

/// The typed key text is lowercased by `lowercased` (one pre-sized buffer) or,
/// once checked ASCII, by `to_ascii_lowercase`: `to_lowercase()` can regrow a
/// plain `String` on non-ASCII text.
#[test]
fn import_text_is_never_lowercased_into_a_growing_string() {
    let src = without_tests(include_str!("../src/app/screens/import_key.rs"));
    let bad: Vec<&str> = code_lines(src).filter(|l| l.contains(".to_lowercase()")).collect();
    assert!(bad.is_empty(), "import_key.rs: {bad:?}");
}

/// The Copy grid of the phrase is built in one pre-sized wipe-on-drop
/// buffer: no `format!` temporaries, no growing `String::new()`.
#[test]
fn word_grid_has_no_plain_growing_copies() {
    let src = include_str!("../src/app/screens/backup_words.rs");
    let start = src.find("pub fn word_grid_cols(").expect("word_grid_cols");
    let body = &src[start..];
    let end = body.find("\n}\n").expect("end of word_grid_cols");
    let body = &body[..end];
    assert!(body.contains("Zeroizing::new(String::with_capacity(WORD_GRID_CAPACITY))"));
    let bad: Vec<&str> = code_lines(body).filter(|l| l.contains("format!(") || l.contains("String::new()")).collect();
    assert!(bad.is_empty(), "word_grid_cols: plain copies of the phrase: {bad:?}");
}

/// The quiz borrows the typed words and keeps its lowercased copies
/// wipe-on-drop; the dispatcher does not copy the answer out of its `Secret`.
#[test]
fn quiz_answer_is_borrowed_and_wiped() {
    let quiz = include_str!("../src/app/screens/quiz.rs");
    assert!(quiz.contains("pub fn on_quiz_submit(&mut self, answer: &str)"));
    let bad: Vec<&str> = code_lines(quiz).filter(|l| l.contains("Vec<String>")).collect();
    assert!(bad.is_empty(), "quiz.rs: plain answer words: {bad:?}");
    let dispatch = include_str!("../src/app/dispatch.rs");
    assert!(dispatch.contains("QuizAction::QuizSubmit(a0) => self.on_quiz_submit(a0.as_str()),"));
}

/// A failed import logs a fixed token, never the error's text.
#[test]
fn import_failures_log_fixed_tokens() {
    let src = include_str!("../src/app/screens/import_key.rs");
    let bad: Vec<&str> = code_lines(src).filter(|l| l.contains("cb: import err={")).collect();
    assert!(bad.is_empty(), "import_key.rs logs error text: {bad:?}");
}

/// A private key's raw bytes go straight into a wipe-on-drop buffer, and an
/// imported ML-KEM seed is borrowed, not copied out of its own.
#[test]
fn raw_key_bytes_are_wrapped_where_they_are_made() {
    let mut found = 0;
    for (name, src) in [
        ("derive.rs", include_str!("../../app-core/src/derive.rs")),
        ("identity.rs", include_str!("../../app-core/src/identity.rs")),
        ("keyexport.rs", include_str!("../../app-core/src/keyexport.rs")),
        ("spending.rs", include_str!("../../app-core/src/spending.rs")),
    ] {
        for l in code_lines(without_tests(src)).filter(|l| l.contains("secret_bytes()")) {
            found += 1;
            assert!(l.contains("Zeroizing::new(") && l.contains("private_key.secret_bytes())"), "{name}: a plain copy of a key: {l}");
        }
    }
    assert!(found >= 4, "the scan found only {found} calls: did the code move?");
    let identity = include_str!("../../app-core/src/identity.rs");
    assert!(identity.contains("KeyMaterial::Wif(w) => leaf.copy_from_slice(w.inner.as_ref()),"));
    let pqkeys = include_str!("../../app-core/src/pqkeys.rs");
    assert!(pqkeys.contains("Some(MlKemSecretMaterial::Seed(s)) => s,"), "import_to_native_private copies the seed");
}

/// The node RPC password leaves the session slot as a clone of its wiped
/// buffer, never as a plain `String`.
#[test]
fn session_rpc_password_is_never_copied_plain() {
    let src = without_tests(include_str!("../src/app/screens/settings.rs"));
    let code: String = code_lines(src).collect::<Vec<_>>().join("\n");
    assert!(code.contains("let Some(login) = s.keys.core_rpc_session_creds.get(&net).cloned() else {"));
    let reads: Vec<&str> = code.split("core_rpc_session_creds.get(").skip(1).collect();
    assert_eq!(reads.len(), 2, "a new read of the session password: check it here");
    for r in reads {
        let near: String = r.lines().take(6).collect::<Vec<_>>().join("\n");
        for copy in ["p.to_string()", "pass.to_string()", "p.as_str().to_string()", "pass.as_str().to_string()"] {
            assert!(!near.contains(copy), "a plain copy of the password: {copy}\n{near}");
        }
    }
}

/// The `let` statements of `src` that make a Vec whose items hold a private
/// key inline: those not sized up front (`with_capacity`), and the number of
/// those that are. `Vec<Zeroizing<_>>` and `Vec<InputKey>` hold pointers and
/// are not meant.
fn key_vecs(src: &str) -> (Vec<String>, usize) {
    let code: String = code_lines(src).map(str::trim).collect::<Vec<_>>().join(" ");
    let holds_key = |s: &str| {
        s.contains("idents")
            || s.split(|c: char| !c.is_alphanumeric())
                .any(|w| ["Identity", "AppIdentity", "MixedInput", "MlKemSecret", "MlKemKeypair", "SpendingKey"].contains(&w))
    };
    let (sized, growing): (Vec<&str>, Vec<&str>) = code
        .split("let ")
        .skip(1)
        .map(|s| s.split(';').next().unwrap_or(s))
        .filter(|s| {
            let (left, right) = s.split_once(" = ").unwrap_or((s, ""));
            let makes = left.contains("Vec<") || right.starts_with("Vec::");
            makes && holds_key(left)
        })
        .partition(|s| s.contains(" = Vec::with_capacity("));
    (growing.into_iter().map(str::to_string).collect(), sized.len())
}

/// A Vec that grows moves its items and frees the old buffer unwiped, so a Vec
/// of keys is sized before the first one goes in.
#[test]
fn vecs_of_keys_never_grow() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for dir in ["app-core/src", "notes-core/src", "graffito-shell/src", "graffito-ffi/src"] {
        rust_files(&root.join(dir), &mut files);
    }
    let mut sized = 0;
    for f in &files {
        if f.to_string_lossy().ends_with("_tests.rs") {
            continue;
        }
        let src = std::fs::read_to_string(f).unwrap();
        let src = without_tests(&src);
        let (bad, n) = key_vecs(src);
        assert!(bad.is_empty(), "{}: size this Vec of keys up front: {bad:?}", f.display());
        sized += n;
    }
    assert!(sized >= 5, "the scan found only {sized} Vecs of keys: did the code move?");
    // negative controls
    for bad in [
        "let mut inputs: Vec<notes_core::tx::MixedInput> = Vec::new();",
        "let mut idents = Vec::new();",
        "let v: Result<Vec<(u32, bundle::Identity)>, Error> = m.iter().map(f).collect();",
    ] {
        assert_eq!(key_vecs(bad).0.len(), 1, "{bad}");
    }
    let good = "let mut idents: Vec<(u32, Identity)> =\n    Vec::with_capacity(n);";
    assert_eq!(key_vecs(good), (Vec::new(), 1));
}

/// Text pasted as a wallet or an identity may hold a private key: the parsers
/// borrow it, or wrap it in one wipe-on-drop buffer.
#[test]
fn pasted_wallet_text_is_never_copied_plain() {
    let body = |src: &'static str, start: &str| {
        let at = src.find(start).unwrap_or_else(|| panic!("{start} is gone"));
        let rest = &src[at..];
        rest[..rest.find("Error::").unwrap().max(rest.find("FundingSource::parse(desc").unwrap_or(0))].to_string()
    };
    let funding = body(include_str!("../../app-core/src/funding.rs"), "pub fn parse(input: &str");
    let watch = body(include_str!("../../app-core/src/identity.rs"), "fn parse_watch(");
    for (name, code) in [("funding.rs", funding), ("identity.rs", watch)] {
        for copy in ["s.to_string()", "format!(\"tr(", "to_owned()", ": String", ".collect()"] {
            assert!(!code.contains(copy), "{name}: a plain copy of the pasted text: {copy}");
        }
        let wraps = code.matches(".concat()").count();
        assert_eq!((wraps, code.matches("Zeroizing::new([\"tr(\"").count()), (1, 1), "{name}: the wrapped copy");
    }
}

/// What is wrong with how `encrypt` and `decrypt` in the Android keychain wipe
/// the Java array that held the secret: each must call `wipe_java_bytes` on it
/// right after its last use, before any early return: a `?` anywhere in that
/// statement is one.
fn unwiped_java_arrays(src: &str) -> Vec<&'static str> {
    let code: String = code_lines(src).map(|l| l.trim().to_string() + "\n").collect();
    // From the statement that last uses the array to the end of the function.
    let ok = |name: &str, last_use: &str| {
        let start = code.find(&format!("\nfn {name}(")).expect("the function");
        let body = &code[start + 1..];
        let body = &body[..body[1..].find("\nfn ").map_or(body.len(), |e| e + 1)];
        let at = body.find(last_use).expect("the use of the array");
        let mut rest = body[at..].splitn(2, ";\n");
        let used = rest.next().unwrap();
        !used.contains('?') && rest.next().unwrap_or("").starts_with("wipe_java_bytes(env, &pt);\n")
    };
    let mut bad = Vec::new();
    if !ok("encrypt", "let ct = env.call_method(&cipher, jni_str!(\"doFinal\")") {
        bad.push("encrypt");
    }
    if !ok("decrypt", "let out = env.convert_byte_array(&pt)") {
        bad.push("decrypt");
    }
    bad
}

/// The device test covers `wipe_java_bytes` itself; this covers its two calls.
#[test]
fn android_keychain_wipes_the_java_arrays_of_a_secret() {
    let src = include_str!("../../graffito-platform/src/keychain/android.rs");
    assert_eq!(unwiped_java_arrays(src), Vec::<&str>::new(), "a Java array keeps the secret");
    // negative controls: either call gone
    let call = "    wipe_java_bytes(env, &pt);\n";
    assert_eq!(src.matches(call).count(), 2);
    assert_eq!(unwiped_java_arrays(&src.replacen(call, "", 1)), vec!["encrypt"]);
    let last = src.rfind(call).unwrap();
    let no_second = format!("{}{}", &src[..last], &src[last + call.len()..]);
    assert_eq!(unwiped_java_arrays(&no_second), vec!["decrypt"]);
    // an early return at the end of the statement, and inside it
    for (used, early, name) in [
        ("&[JValue::Object(&pt)]).and_then(|v| v.l());", "&[JValue::Object(&pt)]).and_then(|v| v.l())?;", "encrypt"),
        ("&[JValue::Object(&pt)]).and_then(|v| v.l());", "&[JValue::Object(&pt)])?.l();", "encrypt"),
        ("env.convert_byte_array(&pt).map(Zeroizing::new);", "env.convert_byte_array(&pt).map(Zeroizing::new)?;", "decrypt"),
        ("env.convert_byte_array(&pt).map(Zeroizing::new);", "env.convert_byte_array(&pt).and_then(|v| Ok(Zeroizing::new(check(v)?)));", "decrypt"),
    ] {
        assert_eq!(src.matches(used).count(), 1, "{used}");
        assert_eq!(unwiped_java_arrays(&src.replacen(used, early, 1)), vec![name], "{early}");
    }
}

/// What `variant` of `enum NbkAction` carries, as it is written.
fn nbk_action_payload<'a>(src: &'a str, variant: &str) -> Option<&'a str> {
    let body = src.split("\npub enum NbkAction {").nth(1)?;
    let body = &body[..body.find("\n}\n")?];
    body.lines().find_map(|l| l.trim().strip_prefix(variant)?.strip_prefix('(')?.strip_suffix("),"))
}

/// What is typed or pasted while a note is written goes to the shell wipe-on-drop: the text, the
/// password, and a card, a name or an address, which can be a key that was pasted by mistake.
#[test]
fn typed_fields_of_a_new_note_are_secrets() {
    let src = include_str!("../src/action.rs");
    for variant in ["AddAddress", "NoteText", "NotePassword", "CardText", "CardName", "ContactName", "CloseToAddress"] {
        assert_eq!(nbk_action_payload(src, variant), Some("Secret"), "NbkAction::{variant} must stay wipe-on-drop");
    }
    // With the id of the note that it is for.
    assert_eq!(nbk_action_payload(src, "OpenWithPassword"), Some("String, Secret"));
    // negative control: the scanner reads a plain String as a plain String
    let bad = "x\npub enum NbkAction {\n    /// A text.\n    NoteText(String),\n}\n";
    assert_eq!(nbk_action_payload(bad, "NoteText"), Some("String"));
}
