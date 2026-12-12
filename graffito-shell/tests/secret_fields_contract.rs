//! Source contract: key material on `State` is never `pub`. The adapter and
//! the flow tests reach it through narrow borrow-only accessors
//! (`has_material`, `*_for_test`), so a front end cannot clone a seed out of
//! the state machine by field access.

/// `State` fields that hold key material or a seed in some form.
const SECRET_FIELDS: &[&str] = &[
    "ident",
    "core_rpc_session_creds",
    "material",
    "pending_mnemonic",
    "pending_import",
    "dice_rolls",
    "pq_imported",
    "pq_passphrase_generated",
    "reveal_formats",
];

/// Field names declared `pub name:` (fully public) in `struct State { .. }`.
fn public_fields(src: &str) -> Vec<String> {
    let start = src.find("\npub struct State {").expect("struct State") + 1;
    let body = &src[start..];
    let end = body.find("\n}\n").expect("end of struct State");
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
    let public = public_fields(src);
    SECRET_FIELDS.iter().filter(|f| public.iter().any(|p| p == *f)).map(|f| f.to_string()).collect()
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
fn the_scanner_flags_a_pub_secret_and_spares_pub_crate() {
    let bad = "x\npub struct State {\n    pub material: Option<String>,\n    pub(crate) ident: u8,\n    pub view: u8,\n}\n";
    assert_eq!(leaks(bad), vec!["material".to_string()]);
    let good = "x\npub struct State {\n    pub(crate) material: Option<String>,\n    pub view: u8,\n}\n";
    assert!(leaks(good).is_empty());
}
