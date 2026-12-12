//! Source contract: `CN_PREVIEW` (design-fixture boot) is read in exactly one
//! place, `preview_env`, and only behind `test_hooks_enabled()`, like APP_KEY.
//! Walks `src/` at run time so it judges the actual source.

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
        for entry in std::fs::read_dir(&dir).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                if path.file_name().and_then(|n| n.to_str()) != Some("tests") {
                    stack.push(path);
                }
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let rel = path.strip_prefix(&root).unwrap().to_string_lossy().to_string();
                out.push((rel, std::fs::read_to_string(&path).expect("read")));
            }
        }
    }
    out
}

#[test]
fn cn_preview_is_read_only_behind_the_test_hooks_gate() {
    let mut reads = 0;
    for (file, src) in all_sources() {
        for (i, line) in src.lines().enumerate() {
            let t = line.trim_start();
            if t.starts_with("//") || !line.contains("env::var(\"CN_PREVIEW\")") {
                continue;
            }
            reads += 1;
            let before: Vec<&str> = src.lines().take(i).collect();
            let window = before[before.len().saturating_sub(4)..].join("\n");
            assert!(
                (file == "lib.rs" || file == "mod.rs") && window.contains("if test_hooks_enabled()"),
                "{file}:{}: CN_PREVIEW read must sit directly behind `if test_hooks_enabled()` in preview_env",
                i + 1
            );
        }
    }
    assert_eq!(reads, 1, "expected exactly one CN_PREVIEW read, found {reads}");
}
