//! Source contract: key material on `State` is never `pub`. The adapter and
//! the flow tests reach it through narrow borrow-only accessors
//! (`has_material`, `*_for_test`), so a front end cannot clone a seed out of
//! the state machine by field access. The secret fields live on `KeyState`
//! (`src/app/key_state.rs`), held by `State` as its `keys` field.

/// `State` fields that hold key material or a seed in some form.
const SECRET_FIELDS: &[&str] = &["ident", "keys"];

/// `KeyState` fields: all of them hold key material or a secret.
const KEY_STATE_FIELDS: &[&str] = &[
    "core_rpc_session_creds",
    "material",
    "pending_mnemonic",
    "pending_import",
    "dice_rolls",
    "pq_imported",
    "pq_passphrase_generated",
    "reveal_formats",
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

fn public_fields(src: &str) -> Vec<String> {
    public_fields_of(src, "State")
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
