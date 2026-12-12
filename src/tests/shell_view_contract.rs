//! Source contract: every Slint global of `ui/globals.slint` (read from that
//! file at run time, so a new global is covered automatically) is written and
//! read through `State.view` (the `graffito-shell` views, mirrored by
//! `shell_sync`), never directly.
//!
//! A direct `global::<Ui>().set_status(..)` in a handler would be silently
//! overwritten (or re-read stale) by the next `sync_in`/`sync_out`, so this
//! walks every non-test source at run time and fails on any
//! `global::<G>()` followed by `.get_`/`.set_` (or bound to a variable with
//! `let c = w.global::<G>();`, which would hide the accessors), except:
//!
//! - `shell_sync.rs` (the adapter itself) and `preview.rs` (the render
//!   fixture, which has no `State` and writes Slint directly);
//! - `Modals.camera-frame`, the one `image` property the views do not carry
//!   (live camera pixels). `Ui.qr-zoom-image` is only assigned inside Slint.
//!
//! `.on_…` registrations and `.invoke_…` calls are not accessors and are fine.
//! Modeled on `core_rpc_wiring_contract.rs`: walked at run time, so the
//! verdict always reflects the ACTUAL source, mutation included.

const IMAGE_PROPS: &[&str] = &["camera_frame"];

/// Names of the `export global`s in `ui/globals.slint`.
fn globals() -> Vec<String> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/globals.slint");
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path:?}: {e}"));
    let out: Vec<String> = text
        .lines()
        .filter_map(|l| l.strip_prefix("export global "))
        .filter_map(|r| r.split_whitespace().next())
        .map(str::to_string)
        .collect();
    assert!(out.len() >= 30 && out.iter().any(|g| g == "Compose"), "globals.slint parse: {out:?}");
    out
}
const EXEMPT_FILES: &[&str] = &["shell_sync.rs", "preview.rs"];

fn all_sources() -> Vec<(String, String)> {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    // The Slint adapter (`src/`) and the state machine it drives
    // (`graffito-shell/src/app/`): the contract judges both.
    let mut out = walk_sources(manifest.join("src"));
    out.extend(walk_sources(manifest.join("graffito-shell/src/app")));
    out
}

fn walk_sources(root: std::path::PathBuf) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("shell view contract: read_dir({dir:?}): {e}"));
        for entry in entries {
            let path = entry.expect("dir entry").path();
            if path.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) == Some("tests") {
                    continue;
                }
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let content = std::fs::read_to_string(&path)
                    .unwrap_or_else(|e| panic!("shell view contract: read {path:?}: {e}"));
                let rel = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().to_string();
                out.push((rel, content));
            }
        }
    }
    out
}

/// `(line, global, accessor)` for every direct `get_`/`set_` on a covered
/// global in `src` (whitespace, incl. a line break, may sit before the `.`).
fn violations(src: &str) -> Vec<(usize, String, String)> {
    let mut found = Vec::new();
    for g in &globals() {
        let needle = format!("global::<{g}>()");
        let mut from = 0;
        while let Some(off) = src[from..].find(&needle) {
            let at = from + off;
            let after = &src[at + needle.len()..];
            let trimmed = after.trim_start();
            if trimmed.starts_with(';') {
                let line = src[..at].matches('\n').count() + 1;
                found.push((line, (*g).to_string(), "bound-to-variable".to_string()));
            }
            if let Some(rest) = trimmed.strip_prefix('.') {
                let rest = rest.trim_start();
                let accessor = if rest.starts_with("get_") {
                    Some("get_")
                } else if rest.starts_with("set_") {
                    Some("set_")
                } else {
                    None
                };
                if let Some(kind) = accessor {
                    let name: String = rest[kind.len()..]
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    if !IMAGE_PROPS.contains(&name.as_str()) {
                        let line = src[..at].matches('\n').count() + 1;
                        found.push((line, (*g).to_string(), format!("{kind}{name}")));
                    }
                }
            }
            from = at + needle.len();
        }
    }
    found.sort();
    found
}

#[test]
fn view_covered_globals_are_only_touched_through_state_view() {
    let mut bad = Vec::new();
    let mut scanned = 0;
    for (rel, src) in all_sources() {
        if EXEMPT_FILES.iter().any(|f| rel == *f) {
            continue;
        }
        scanned += 1;
        for (line, g, acc) in violations(&src) {
            bad.push(format!("src/{rel}:{line}: global::<{g}>().{acc}(..)"));
        }
    }
    assert!(scanned > 20, "the walk must actually see the shell sources (saw {scanned})");
    assert!(
        bad.is_empty(),
        "direct access to a view-covered global — use `self.view.<global>.<field>` instead \
         (see graffito-shell/src/view.rs, src/shell_sync.rs):\n{}",
        bad.join("\n")
    );
}

#[test]
fn the_scanner_flags_violations_and_spares_images_and_callbacks() {
    let src = "w.global::<Ui>().set_status(x);\nw.global::<Modals>()\n    .get_ready();\n\
               w.global::<Modals>().set_camera_frame(i);\nw.global::<Ui>().on_back(f);\n\
               w.global::<Ui>().invoke_compose_changed();\nw.global::<Compose>().set_x(1);\n\
               w.global::<Terms>().set_disclaimer_body(b);\nw.global::<Info>().get_info_title();\nlet c = w.global::<Compose>();";
    let got: Vec<String> = violations(src).into_iter().map(|(_, g, a)| format!("{g}.{a}")).collect();
    assert_eq!(got, [
            "Ui.set_status",
            "Modals.get_ready",
            "Compose.set_x",
            "Terms.set_disclaimer_body",
            "Info.get_info_title",
            "Compose.bound-to-variable"
        ]);
}
