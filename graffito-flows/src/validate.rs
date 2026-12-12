//! Structural validation of a flow against the shell and the app source.
//!
//! - every `id` is in the generated identifier list (patterns included);
//! - every `route` / `modal` is a real variant;
//! - every `expect_cb` pattern can match a `cb:` format string that exists in
//!   the app source today, unless it is marked `new_in_native` with a reason;
//! - every hook is a known one, `${column}` placeholders are all resolved,
//!   and each step has the fields its kind needs.

use crate::model::{Flow, Step};
use graffito_shell::fixture::route_by_name;
use graffito_shell::ids::{accessibility_ids, id_is_known, modal_id};
use graffito_shell::Modal;
use std::path::Path;

/// Hooks a driver may be asked for, with what each is for.
pub const HOOKS: &[(&str, &str)] = &[
    ("accept_terms_config", "start with the first-run terms already accepted (config)"),
    ("answer_quiz", "type the correct backup-quiz answer from the phrase the app showed"),
    ("fund_from_test_wallet", "send args.sats from the regtest test wallet to the notebook address on screen"),
    ("inject_scan", "deliver args.text as the result of the next camera scan"),
    ("load_fixture", "load the named shell fixture (args.name)"),
    ("login_test_identity", "install the public all-abandon test identity (args.format) and land on its first screen"),
    ("mine_blocks", "mine args.n regtest blocks to the test wallet"),
    ("node_config", "point the app at the run's regtest node (url and credentials from the run environment)"),
    ("psbt_walletprocess", "sign args.psbt_of (an element text) with the test wallet's walletprocesspsbt and hand the result back"),
    ("relaunch", "terminate and start the app on the same data directory"),
    ("stub_auth", "answer the next biometric/auth prompt with args.result (ok|cancel)"),
    ("test_material", "type invented key material of args.format (mnemonic|hex|wif|xprv) into args.into"),
    ("wipe_identity", "delete the stored identity and notebook files, keeping config"),
];

/// Environment tokens a `type` text may use.
pub const ENV_TOKENS: &[&str] = &["$NODE_URL", "$NODE_USER", "$NODE_PASS"];

/// Labels a source template that BEGINS with a placeholder can take. Three
/// `cb: {label} ...` lines in `src/pending.rs` print `purpose.label()`, whose
/// only values are in `WalletStoresPurpose::label` (`src/lib.rs`). A pattern
/// can match such a template only through one of these.
pub const LEADING_PLACEHOLDER_LABELS: &[&str] = &["refresh-coins", "refresh-notebooks"];

/// Replace a leading placeholder with each allowlisted label; other
/// templates are kept as they are.
pub fn expand_leading(templates: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for t in templates {
        if let Some(rest) = t.strip_prefix('\u{1}') {
            for l in LEADING_PLACEHOLDER_LABELS {
                out.push(format!("{l}{rest}"));
            }
        } else {
            out.push(t.clone());
        }
    }
    out
}

pub struct Ctx {
    pub ids: Vec<String>,
    /// Format strings of every `cb: ` println in the app source, with each
    /// `{...}` placeholder replaced by `\u{1}`.
    pub cb_templates: Vec<String>,
}

impl Ctx {
    /// Identifier list only (no source scan): cb checks are skipped.
    pub fn ids_only() -> Ctx {
        Ctx { ids: accessibility_ids(), cb_templates: Vec::new() }
    }

    /// Identifier list plus the `cb:` strings found under `<repo>/src`
    /// (excluding `src/tests`) and under `<repo>/graffito-shell/src/app`.
    pub fn load(repo_root: &Path) -> Ctx {
        let mut c = Ctx::ids_only();
        scan(&repo_root.join("src"), &mut c.cb_templates);
        // The state machine (and its `cb:` lines) lives in graffito-shell.
        scan(&repo_root.join("graffito-shell/src/app"), &mut c.cb_templates);
        c.cb_templates.sort();
        c.cb_templates.dedup();
        c
    }
}

fn scan(dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n == "tests") {
                continue;
            }
            scan(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            if let Ok(src) = std::fs::read_to_string(&p) {
                extract_cb(&src, out);
            }
        }
    }
}

fn extract_cb(src: &str, out: &mut Vec<String>) {
    let mut rest = src;
    while let Some(i) = rest.find("\"cb: ") {
        let body = &rest[i + 5..];
        let mut s = String::new();
        let mut chars = body.chars().peekable();
        let mut depth = 0;
        while let Some(c) = chars.next() {
            match c {
                '"' if depth == 0 => break,
                '\\' => {
                    chars.next();
                    s.push('\u{2}');
                }
                '{' if chars.peek() == Some(&'{') => {
                    chars.next();
                    s.push('{');
                }
                '{' => depth += 1,
                '}' if depth > 0 => {
                    depth -= 1;
                    if depth == 0 {
                        s.push('\u{1}');
                    }
                }
                _ if depth > 0 => {}
                c => s.push(c),
            }
        }
        out.push(s);
        rest = &rest[i + 5..];
    }
}

/// Can some string match both the source template (`\u{1}` = one token, no
/// spaces) and the flow pattern (`*` = any)?
pub fn template_admits(template: &str, pattern: &str) -> bool {
    let t: Vec<char> = template.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let (m, n) = (t.len(), p.len());
    let mut seen = vec![vec![false; n + 1]; m + 1];
    let mut stack = vec![(0usize, 0usize)];
    while let Some((i, j)) = stack.pop() {
        if seen[i][j] {
            continue;
        }
        seen[i][j] = true;
        if i == m && j == n {
            return true;
        }
        let ta = i < m && t[i] == '\u{1}';
        let pa = j < n && p[j] == '*';
        if ta {
            stack.push((i + 1, j));
            if j < n && p[j] != ' ' {
                stack.push((i, j + 1));
            }
        }
        if pa {
            stack.push((i, j + 1));
            if i < m {
                stack.push((i + 1, j));
            }
        }
        if i < m && j < n && !ta && !pa && t[i] == p[j] {
            stack.push((i + 1, j + 1));
        }
    }
    false
}

/// Every problem found in `flow`; empty means valid.
pub fn validate(flow: &Flow, ctx: &Ctx) -> Vec<String> {
    let mut errs = Vec::new();
    let e = |errs: &mut Vec<String>, i: usize, m: String| errs.push(format!("{} step {i}: {m}", flow.id));
    if let Some(f) = &flow.preconditions.fixture {
        if graffito_shell::fixture(f).is_none() {
            errs.push(format!("{}: unknown fixture {f}", flow.id));
        }
    }
    let steps = match flow.expanded() {
        Ok(s) => s,
        Err(m) => return vec![format!("{}: {m}", flow.id)],
    };
    if steps.is_empty() {
        errs.push(format!("{}: no steps", flow.id));
    }
    let templates = expand_leading(&ctx.cb_templates);
    let modals: Vec<String> = Modal::ALL.iter().map(|m| modal_id(*m).trim_start_matches("modal.").to_string()).collect();
    for (i, s) in steps.iter().enumerate() {
        let mut all = vec![];
        for f in [&s.id, &s.text, &s.name, &s.equals, &s.contains, &s.line_pattern, &s.route, &s.modal] {
            if let Some(f) = f {
                all.push(f.clone());
            }
        }
        if let Some(a) = &s.args {
            all.extend(a.values().cloned());
        }
        if all.iter().any(|x| x.contains("${")) {
            e(&mut errs, i, "unresolved ${placeholder}".into());
        }
        let need_id = |errs: &mut Vec<String>| match &s.id {
            None => e(errs, i, format!("{} needs id", s.kind)),
            Some(id) if !id_is_known(&ctx.ids, id) => e(errs, i, format!("unknown id {id}")),
            _ => {}
        };
        match s.kind.as_str() {
            "tap" | "wait_for" => need_id(&mut errs),
            "type" => {
                need_id(&mut errs);
                if s.text.is_none() {
                    e(&mut errs, i, "type needs text".into());
                }
                if let Some(t) = &s.text {
                    if t.contains('$') && !ENV_TOKENS.contains(&t.as_str()) {
                        e(&mut errs, i, format!("unknown $token in {t:?}"));
                    }
                }
            }
            "expect_text" => {
                need_id(&mut errs);
                if s.equals.is_none() && s.contains.is_none() && s.non_empty != Some(true) {
                    e(&mut errs, i, "expect_text needs equals, contains or non_empty".into());
                }
            }
            "key" => {
                if !matches!(s.name.as_deref(), Some("return" | "escape" | "back" | "tab")) {
                    e(&mut errs, i, format!("unknown key {:?}", s.name));
                }
            }
            "expect_route" => match s.route.as_deref() {
                Some(r) if route_by_name(r).is_some() => {}
                r => e(&mut errs, i, format!("unknown route {r:?}")),
            },
            "expect_modal" => match s.modal.as_deref() {
                Some(m) if modals.iter().any(|x| x == m) => {}
                m => e(&mut errs, i, format!("unknown modal {m:?}")),
            },
            "screenshot" => {
                if s.name.is_none() {
                    e(&mut errs, i, "screenshot needs name".into());
                }
            }
            "hook" => match s.name.as_deref() {
                Some(n) if HOOKS.iter().any(|(h, _)| *h == n) => {}
                n => e(&mut errs, i, format!("unknown hook {n:?}")),
            },
            "expect_cb" => {
                let Some(p) = s.line_pattern.as_deref() else {
                    e(&mut errs, i, "expect_cb needs line_pattern".into());
                    continue;
                };
                if s.new_in_native == Some(true) {
                    if s.reason.as_deref().unwrap_or("").is_empty() {
                        e(&mut errs, i, "new_in_native needs a reason".into());
                    }
                } else if s.todo.is_none()
                    && !ctx.cb_templates.is_empty()
                    && !templates.iter().any(|t| template_admits(t, p))
                {
                    e(&mut errs, i, format!("no cb: line in src/ can match {p:?}"));
                }
            }
            other => e(&mut errs, i, format!("unknown kind {other}")),
        }
        if s.todo.as_deref() == Some("") {
            e(&mut errs, i, "empty todo".into());
        }
    }
    // A tap on a control that only exists inside one modal must follow an
    // `expect_modal` for it (the F11 bug: a Save tap aimed at the wrong
    // dialog). The "open modal" is the last `expect_modal`, forgotten again
    // by a back tap or a route check.
    let mut open: Option<&str> = None;
    for (i, s) in steps.iter().enumerate() {
        match s.kind.as_str() {
            "expect_modal" => open = s.modal.as_deref(),
            "expect_route" => open = None,
            "tap" => {
                let id = s.id.as_deref().unwrap_or("");
                if id == "ui.nav-back" {
                    open = None;
                } else if let Some((_, allowed)) = MODAL_ONLY_CONTROLS.iter().find(|(c, _)| *c == id) {
                    if !open.is_some_and(|m| allowed.contains(&m)) {
                        e(&mut errs, i, format!("{id} lives in modal {allowed:?}, open modal is {open:?}"));
                    }
                }
            }
            _ => {}
        }
    }
    errs
}

/// Controls that exist only inside particular modals (`ui/modals.slint`):
/// tapping one while another modal is open (or none) is a flow bug.
pub const MODAL_ONLY_CONTROLS: &[(&str, &[&str])] = &[
    ("modals.pq-copy-private", &["pq-backup-confirm"]),
    ("modals.pq-save-private", &["pq-backup-confirm"]),
    ("modals.pq-imported-reveal-private", &["pq-export-private-confirm"]),
    ("modals.pq-imported-copy-private", &["pq-export-private-confirm", "pq-imported-private"]),
    ("modals.pq-replace-cancel", &["pq-replace-confirm"]),
    ("ui.pq-replace-confirm", &["pq-replace-confirm"]),
    ("modals.reset-identity", &["reset-confirm"]),
];
