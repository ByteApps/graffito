//! Where the randomness of this app comes from.
//!
//! Our own keys, nonces, salts and encapsulation randomness have ONE source:
//! `getrandom::getrandom` of getrandom 0.2, called by our own code (see the
//! RNG rule in `pq.rs`). Newer getrandom versions may be in the dependency
//! graph, because other libraries bring them. For every version the operating
//! system is the only source: getrandom 0.2 can be given another one through
//! its `custom` feature, and since 0.3 only a compiler flag can do it.
//!
//! The tests here check the dependency graph, the files of this repo and the
//! names used in our source. They do not see what a library does inside, nor a
//! flag given by hand on a command line.
//!
//! BEFORE THE PASSPORT PRIME VERSION OF GRAFFITO IS REVIVED: it took its
//! randomness from the device's hardware generator, through a patched
//! getrandom that replaces the 0.2 line only. A newer version in the graph
//! goes around that patch. That build's randomness has to be secured again
//! first: patch the newer lines as well, or keep them out of its graph.
//!
//! Every assertion is a pure function over its input plus a thin wrapper
//! feeding it the real graph or the real files, so each contract is
//! MUTATION-TESTED below.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::Path;

// =======================================================================
// 1. Dependency-graph guard: every getrandom reachable through NORMAL or
//    BUILD (non-dev) edges from a crate of ours is of a line whose sources
//    were read: 0.2, 0.3 and 0.4. Another one is read before it is added.
// =======================================================================

struct DepEdge<'a> {
    to: &'a str,
    /// NORMAL or BUILD edge (`dep_kinds` kind `null`/`"build"`): linked
    /// into a shipped build. DEV-only edges are never followed.
    linked: bool,
}

fn reachable_getrandom_ids<'a>(
    root: &'a str,
    edges: &HashMap<&'a str, Vec<DepEdge<'a>>>,
    pkg_name: &HashMap<&'a str, &'a str>,
) -> BTreeSet<&'a str> {
    let mut seen: HashSet<&str> = HashSet::new();
    let mut stack = vec![root];
    let mut found = BTreeSet::new();
    while let Some(id) = stack.pop() {
        if !seen.insert(id) {
            continue;
        }
        if pkg_name.get(id) == Some(&"getrandom") {
            found.insert(id);
        }
        if let Some(es) = edges.get(id) {
            for e in es {
                if e.linked {
                    stack.push(e.to);
                }
            }
        }
    }
    found
}

/// The lines that take their randomness from the operating system on macOS,
/// iOS and Android, unless they are told otherwise (section 2).
const READ_LINES: [&str; 3] = ["0.2.", "0.3.", "0.4."];

/// `found` must be non-empty (our crates DO draw entropy) and every entry
/// must be of a line in `lines`.
fn assert_only_lines(
    found: &BTreeSet<&str>,
    version_of: &BTreeMap<&str, &str>,
    lines: &[&str],
) -> Result<(), String> {
    if found.is_empty() {
        return Err("no getrandom reachable at all — our crates must draw entropy through getrandom".into());
    }
    let bad: Vec<String> = found
        .iter()
        .filter(|id| !version_of.get(*id).is_some_and(|v| lines.iter().any(|line| v.starts_with(line))))
        .map(|id| format!("{id} ({})", version_of.get(id).copied().unwrap_or("?")))
        .collect();
    if bad.is_empty() {
        Ok(())
    } else {
        Err(format!("getrandom other than {lines:?} reachable through linked edges: {bad:?}"))
    }
}

fn run_cargo_metadata() -> serde_json::Value {
    let manifest_dir = env!("CARGO_MANIFEST_DIR");
    let output = std::process::Command::new(env!("CARGO"))
        .args(["metadata", "--format-version", "1"])
        .current_dir(manifest_dir)
        .output()
        .expect("failed to spawn `cargo metadata`");
    assert!(
        output.status.success(),
        "cargo metadata failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).expect("cargo metadata did not produce valid JSON")
}

fn edge_is_linked(dep_kinds: &serde_json::Value) -> bool {
    dep_kinds
        .as_array()
        .map(|kinds| {
            kinds
                .iter()
                .any(|k| matches!(k.get("kind").and_then(|v| v.as_str()), None | Some("build")))
        })
        .unwrap_or(false)
}

/// What the tests need of `cargo metadata`.
struct Graph<'a> {
    name: HashMap<&'a str, &'a str>,
    version: BTreeMap<&'a str, &'a str>,
    edges: HashMap<&'a str, Vec<DepEdge<'a>>>,
    features: HashMap<&'a str, Vec<&'a str>>,
    /// Where the package comes from. None for a folder on disk.
    source: HashMap<&'a str, Option<&'a str>>,
    members: Vec<&'a str>,
}

impl<'a> Graph<'a> {
    fn read(meta: &'a serde_json::Value) -> Self {
        let text = |v: &'a serde_json::Value| v.as_str().expect("a string");
        let list = |v: &'a serde_json::Value| v.as_array().expect("a list").iter();
        let mut g = Graph {
            name: HashMap::new(),
            version: BTreeMap::new(),
            edges: HashMap::new(),
            features: HashMap::new(),
            source: HashMap::new(),
            members: list(&meta["workspace_members"]).map(text).collect(),
        };
        for p in list(&meta["packages"]) {
            g.name.insert(text(&p["id"]), text(&p["name"]));
            g.version.insert(text(&p["id"]), text(&p["version"]));
            g.source.insert(text(&p["id"]), p["source"].as_str());
        }
        for n in list(&meta["resolve"]["nodes"]) {
            let edges = list(&n["deps"])
                .map(|d| DepEdge { to: text(&d["pkg"]), linked: edge_is_linked(&d["dep_kinds"]) })
                .collect();
            g.edges.insert(text(&n["id"]), edges);
            g.features.insert(text(&n["id"]), list(&n["features"]).map(text).collect());
        }
        g
    }

    /// The workspace member `name`.
    fn member(&self, name: &str) -> &'a str {
        let found = self.members.iter().find(|id| self.name[*id] == name);
        found.unwrap_or_else(|| panic!("no workspace member {name}"))
    }

    fn direct(&self, id: &str) -> impl Iterator<Item = &DepEdge<'a>> {
        self.edges[id].iter().filter(|e| e.linked)
    }
}

#[test]
fn contract_dependency_graph_reaches_only_getrandom_lines_that_were_read() {
    let meta = run_cargo_metadata();
    let g = Graph::read(&meta);
    // The whole app, and the two crates that make its keys.
    for member in ["notes-core", "app-core", "graffito-platform", "graffito-shell", "graffito-ffi", "graffito"] {
        let found = reachable_getrandom_ids(g.member(member), &g.edges, &g.name);
        if let Err(msg) = assert_only_lines(&found, &g.version, &READ_LINES) {
            panic!(
                "{member}: {msg}\n\nRead that version first: where does it take its randomness from on \
                 macOS, iOS and Android, and how can another source be put in? Then add its line to \
                 READ_LINES and what it can be given to SOURCE_OVERRIDES."
            );
        }
    }
}

/// Our own draws go to getrandom 0.2, and no crate of ours that makes keys
/// has a random number generator of its own to reach for.
#[test]
fn contract_our_own_draws_have_one_source() {
    let meta = run_cargo_metadata();
    let g = Graph::read(&meta);
    for member in ["notes-core", "app-core", "graffito-platform", "graffito-shell"] {
        let direct: BTreeSet<&str> =
            g.direct(g.member(member)).map(|e| e.to).filter(|id| g.name[id] == "getrandom").collect();
        assert_only_lines(&direct, &g.version, &["0.2."]).unwrap_or_else(|msg| panic!("{member}: {msg}"));
        let generators: Vec<&str> = g
            .direct(g.member(member))
            .map(|e| g.name[e.to])
            .filter(|name| name.starts_with("rand") || name.contains("fastrand"))
            .collect();
        assert!(generators.is_empty(), "{member} depends on {generators:?}");
    }
}

const CRATES_IO: &str = "registry+https://github.com/rust-lang/crates.io-index";

/// The version says which code was read only if the code is the published one:
/// a `[patch]`, a git address or a folder can carry any version.
fn getrandom_not_from_crates_io(g: &Graph) -> Vec<String> {
    g.name
        .iter()
        .filter(|(id, name)| **name == "getrandom" && g.source[*id] != Some(CRATES_IO))
        .map(|(id, _)| format!("{id} from {:?}", g.source[id]))
        .collect()
}

#[test]
fn contract_every_getrandom_is_the_published_one() {
    let meta = run_cargo_metadata();
    let g = Graph::read(&meta);
    assert!(g.name.values().any(|name| *name == "getrandom"));
    let foreign = getrandom_not_from_crates_io(&g);
    assert!(foreign.is_empty(), "{foreign:?}");
}

#[test]
fn mutation_a_getrandom_from_elsewhere_is_caught() {
    let foreign = |source: serde_json::Value| {
        let meta = serde_json::json!({
            "workspace_members": [],
            "packages": [
                { "id": "good", "name": "getrandom", "version": "0.2.17", "source": CRATES_IO },
                { "id": "other", "name": "getrandom", "version": "0.4.3", "source": source },
                { "id": "ours", "name": "notes-core", "version": "0.1.0", "source": null },
            ],
            "resolve": { "nodes": [] },
        });
        getrandom_not_from_crates_io(&Graph::read(&meta)).len()
    };
    assert_eq!(foreign(CRATES_IO.into()), 0);
    assert_eq!(foreign(serde_json::Value::Null), 1, "a folder, as with [patch]");
    assert_eq!(foreign("git+https://github.com/rust-random/getrandom#0123456".into()), 1);
    assert_eq!(foreign("registry+https://example.com/index".into()), 1);
}

/// The crypto libraries that can draw by themselves, through a feature of the
/// name `getrandom`.
const CAN_DRAW: [&str; 5] = ["argon2", "chacha20poly1305", "k256", "ml-kem", "x25519-dalek"];

/// Which of our own manifests ask one of [`CAN_DRAW`] for that feature, by
/// name or through another one (`default`, `std`). In the graph it can be on
/// all the same, because another library asks for it.
fn asks_for_getrandom(meta: &serde_json::Value) -> (BTreeSet<&str>, Vec<String>) {
    let list = |v: &serde_json::Value| v.as_array().cloned().unwrap_or_default();
    let packages = meta["packages"].as_array().expect("a list");
    let (mut seen, mut problems) = (BTreeSet::new(), Vec::new());
    for ours in packages.iter().filter(|p| p["source"].is_null()) {
        for dep in ours["dependencies"].as_array().into_iter().flatten() {
            let Some(name) = CAN_DRAW.into_iter().find(|name| dep["name"] == *name) else { continue };
            if dep["kind"] == "dev" {
                continue;
            }
            seen.insert(name);
            let mut asked = list(&dep["features"]);
            if dep["uses_default_features"] != false {
                asked.push("default".into());
            }
            let mut done = BTreeSet::new();
            while let Some(feature) = asked.pop() {
                let feature = feature.as_str().expect("a string").to_string();
                if feature.rsplit(['/', ':']).next() == Some("getrandom") {
                    problems.push(format!("{} asks {name} for {feature}", ours["name"]));
                }
                if done.insert(feature.clone()) {
                    asked.extend(packages.iter().filter(|p| p["name"] == name).flat_map(|p| list(&p["features"][&feature])));
                }
            }
        }
    }
    (seen, problems)
}

#[test]
fn contract_we_ask_no_library_to_draw_by_itself() {
    let meta = run_cargo_metadata();
    let (seen, problems) = asks_for_getrandom(&meta);
    assert_eq!(seen, BTreeSet::from(CAN_DRAW));
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn mutation_a_library_asked_to_draw_is_caught() {
    let problems = |default: bool, features: &[&str], kind: Option<&str>| {
        let meta = serde_json::json!({ "packages": [
            { "name": "notes-core", "source": null, "dependencies": [
                { "name": "k256", "kind": kind, "uses_default_features": default, "features": features },
            ] },
            { "name": "k256", "source": CRATES_IO, "dependencies": [], "features": {
                "alloc": [], "default": ["std"], "std": ["alloc", "getrandom"], "getrandom": ["elliptic-curve/getrandom"],
            } },
        ] });
        asks_for_getrandom(&meta).1.len()
    };
    assert_eq!(problems(false, &["alloc"], None), 0);
    assert_eq!(problems(true, &[], Some("dev")), 0);
    assert!(problems(false, &["getrandom"], None) > 0);
    assert!(problems(false, &["std"], None) > 0);
    assert!(problems(true, &["alloc"], None) > 0);
}

/// Features that are off or on for a reason no compiler error would show.
fn feature_problems(g: &Graph) -> Vec<String> {
    let mut problems = Vec::new();
    let mut argon2 = false;
    for (id, features) in &g.features {
        let what = format!("{} {}", g.name[id], g.version[id]);
        // The one way to give getrandom 0.2 another source.
        if g.name[id] == "getrandom" && features.contains(&"custom") {
            problems.push(format!("{what} has `custom`"));
        }
        // Wipes the first hash of a password. No type says so, so
        // `wipe_on_drop.rs` cannot.
        if g.name[id] == "argon2" {
            argon2 = true;
            if !features.contains(&"zeroize") {
                problems.push(format!("{what} lacks `zeroize`"));
            }
        }
    }
    if !argon2 {
        problems.push("no argon2 in the graph".into());
    }
    problems
}

#[test]
fn contract_features_that_guard_secrets() {
    let meta = run_cargo_metadata();
    let problems = feature_problems(&Graph::read(&meta));
    assert!(problems.is_empty(), "{problems:?}");
}

#[test]
fn mutation_a_wrong_feature_is_caught() {
    let read = |getrandom: &str, argon2: &str| {
        let meta = serde_json::json!({
            "workspace_members": [],
            "packages": [
                { "id": "gr2", "name": "getrandom", "version": "0.2.17" },
                { "id": "a2", "name": "argon2", "version": "0.6.0" },
            ],
            "resolve": { "nodes": [
                { "id": "gr2", "deps": [], "features": ["std", getrandom] },
                { "id": "a2", "deps": [], "features": ["alloc", argon2] },
            ] },
        });
        feature_problems(&Graph::read(&meta)).len()
    };
    assert_eq!(read("js", "zeroize"), 0);
    assert_eq!(read("custom", "zeroize"), 1);
    assert_eq!(read("js", "getrandom"), 1);
}

fn graph<'a>(spec: &[(&'a str, &[(&'a str, bool)])]) -> HashMap<&'a str, Vec<DepEdge<'a>>> {
    spec.iter()
        .map(|(from, deps)| (*from, deps.iter().map(|(to, linked)| DepEdge { to, linked: *linked }).collect()))
        .collect()
}

#[test]
fn mutation_a_getrandom_line_that_was_not_read_is_caught() {
    let names: HashMap<&str, &str> =
        [("nc", "notes-core"), ("k256", "k256"), ("gr2", "getrandom"), ("rand9", "rand"), ("gr3", "getrandom")].into();
    let edges = graph(&[("nc", &[("k256", true), ("gr2", true), ("rand9", true)]), ("rand9", &[("gr3", true)])]);
    let found = reachable_getrandom_ids("nc", &edges, &names);
    assert_eq!(found.len(), 2);
    let check = |version, lines: &[&str]| {
        assert_only_lines(&found, &[("gr2", "0.2.17"), ("gr3", version)].into(), lines).is_ok()
    };
    for version in ["0.3.4", "0.4.3"] {
        assert!(check(version, &READ_LINES), "{version}");
        assert!(!check(version, &["0.2."]), "{version} is not a source for our own draws");
    }
    for version in ["0.1.16", "0.5.0", "0.20.1", "1.0.0", "10.2.0"] {
        assert!(!check(version, &READ_LINES), "{version}");
    }
}

#[test]
fn mutation_dev_only_edge_is_correctly_excluded() {
    let names: HashMap<&str, &str> = [("nc", "notes-core"), ("gr2", "getrandom"), ("bitcoin", "bitcoin"), ("gr3", "getrandom")].into();
    let versions: BTreeMap<&str, &str> = [("nc", "0.1.0"), ("gr2", "0.2.17"), ("bitcoin", "0.32.7"), ("gr3", "0.3.4")].into();
    let edges = graph(&[("nc", &[("gr2", true), ("bitcoin", false)]), ("bitcoin", &[("gr3", true)])]);
    let found = reachable_getrandom_ids("nc", &edges, &names);
    assert_eq!(found, BTreeSet::from(["gr2"]), "the dev-only bitcoin -> getrandom 0.3 path must not be followed");
    assert!(assert_only_lines(&found, &versions, &["0.2."]).is_ok());
}

#[test]
fn mutation_no_getrandom_at_all_is_caught() {
    let versions: BTreeMap<&str, &str> = BTreeMap::new();
    assert!(assert_only_lines(&BTreeSet::new(), &versions, &READ_LINES).is_err(), "a notes-core that draws no entropy is wrong, not clean");
}

#[test]
fn mutation_edge_is_linked_excludes_dev_kind() {
    let normal = serde_json::json!([{ "kind": null, "target": null }]);
    let build = serde_json::json!([{ "kind": "build", "target": null }]);
    let dev = serde_json::json!([{ "kind": "dev", "target": null }]);
    assert!(edge_is_linked(&normal));
    assert!(edge_is_linked(&build));
    assert!(!edge_is_linked(&dev));
}

// =======================================================================
// 2. No file of the repo gives getrandom another source than the operating
//    system. 0.2 takes one from a macro (or the symbol behind it), 0.3 and
//    0.4 from a compiler flag (and then a symbol). A flag can be set in a
//    Cargo config, a build script, a shell script, a workflow or a gradle
//    file, so every text file is looked at.
// =======================================================================

const SOURCE_OVERRIDES: [&str; 4] =
    ["getrandom_backend", "register_custom_getrandom", "__getrandom_custom", "__getrandom_v03_custom"];

fn files_matching<'a>(files: &'a [(String, String)], needle: &str, exclude_file_name: &str) -> Vec<&'a str> {
    files
        .iter()
        .filter(|(path, _)| !path.ends_with(exclude_file_name))
        .filter(|(_, content)| content.contains(needle))
        .map(|(path, _)| path.as_str())
        .collect()
}

/// Path and text of every file under `root` that `wanted` takes. What is not
/// UTF-8 is not a build input that could hold a flag.
fn collect_files(root: &Path, skip_dir_names: &[&str], wanted: &dyn Fn(&Path) -> bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            let file_type = match entry.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if file_type.is_symlink() {
                continue;
            }
            let path = entry.path();
            if file_type.is_dir() {
                let name = entry.file_name();
                if skip_dir_names.iter().any(|s| name == std::ffi::OsStr::new(s)) {
                    continue;
                }
                stack.push(path);
            } else if wanted(&path) {
                if let Ok(content) = std::fs::read_to_string(&path) {
                    out.push((path.to_string_lossy().into_owned(), content));
                }
            }
        }
    }
    out
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().and_then(|e| e.to_str()) == Some(extension)
}

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("the workspace")
}

#[test]
fn contract_no_repo_file_gives_getrandom_another_source() {
    // Build output, and prose, which no build reads.
    let skip = [".git", "target", "build", ".gradle", "node_modules", "DerivedData"];
    let files = collect_files(repo_root(), &skip, &|path| !has_extension(path, "md"));
    for expected in [
        ".cargo/config.toml",
        "notes-core/Cargo.toml",
        "notes-core/src/pq.rs",
        "/build.rs",
        "scripts/build-bridge.sh",
        "build_ios.bash",
        ".github/workflows/ci.yml",
        "build.gradle.kts",
    ] {
        assert!(files.iter().any(|(path, _)| path.ends_with(expected)), "the walker did not see {expected}");
    }
    for needle in SOURCE_OVERRIDES {
        let hits = files_matching(&files, needle, "notes-core/tests/rng_backend.rs");
        assert!(hits.is_empty(), "{needle} must not appear in the repo, found in: {hits:?}");
    }
}

/// What swaps the code of a crate while `cargo metadata` still names crates.io
/// as its source. Cargo takes these from a config file, or after `--config`.
const CRATE_SWAPS: [&str; 2] = ["replace-with", "--config"];

/// Lines of a Cargo config that set one of the keys that do the same, or that
/// read another config file. As a table, a dotted key or a plain one.
fn config_swaps(files: &[(String, String)]) -> Vec<String> {
    let config = |path: &str| path.ends_with(".cargo/config.toml") || path.ends_with(".cargo/config");
    files
        .iter()
        .filter(|(path, _)| config(path))
        .flat_map(|(path, text)| text.lines().map(move |line| (path, line)))
        .filter(|(_, line)| {
            let key = line.trim_start_matches(|c: char| c.is_whitespace() || "[\"'".contains(c));
            let key = key.split(|c: char| !is_word(c) && c != '-').next();
            ["source", "patch", "paths", "include"].map(Some).contains(&key)
        })
        .map(|(path, line)| format!("{path}: {line}"))
        .collect()
}

#[test]
fn contract_no_repo_file_swaps_a_crate() {
    let skip = [".git", "target", "build", ".gradle", "node_modules", "DerivedData"];
    let files = collect_files(repo_root(), &skip, &|path| !has_extension(path, "md"));
    assert!(files.iter().any(|(path, _)| path.ends_with(".cargo/config.toml")), "the walker saw no Cargo config");
    for needle in CRATE_SWAPS {
        let hits = files_matching(&files, needle, "notes-core/tests/rng_backend.rs");
        assert!(hits.is_empty(), "{needle} can swap a crate unseen, found in: {hits:?}");
    }
    let swaps = config_swaps(&files);
    assert!(swaps.is_empty(), "a Cargo config can swap a crate unseen: {swaps:?}");
}

#[test]
fn mutation_a_crate_swap_is_caught() {
    let file = |path: &str, text: &str| vec![(path.to_string(), text.to_string())];
    for bad in [
        "[source.crates-io]",
        "[ source . \"crates-io\" ]",
        "source.crates-io.directory = \"x\"",
        "paths = [\"../getrandom\"]",
        "[patch.crates-io]",
        "[patch.'https://example.com/index']",
        "patch.crates-io.getrandom = { path = \"x\" }",
        "include = \"other.toml\"",
    ] {
        for path in ["/r/.cargo/config.toml", "/r/app-core/.cargo/config"] {
            assert_eq!(config_swaps(&file(path, &format!("[net]\noffline = true\n{bad}\n"))).len(), 1, "{bad}");
        }
    }
    let good = "# [source] and paths\n[net]\ngit-fetch-with-cli = true\n[target.x]\nlinker = \"a/source\"\n";
    assert!(config_swaps(&file("/r/.cargo/config.toml", good)).is_empty());
    // A manifest's `[patch]` shows in the metadata.
    assert!(config_swaps(&file("/r/Cargo.toml", "[patch.crates-io]")).is_empty());
    let hits = |needle, text| files_matching(&file("/r/x.sh", text), needle, "rng_backend.rs").len();
    assert_eq!(hits(CRATE_SWAPS[0], "echo 'replace-with = \"mine\"' >> $CARGO_HOME/config.toml"), 1);
    assert_eq!(hits(CRATE_SWAPS[1], "cargo build --config 'patch.crates-io.getrandom.path=\"x\"'"), 1);
}

#[test]
fn mutation_a_source_override_is_caught() {
    let files = vec![
        ("src/lib.rs".to_string(), "fn boot() {}".to_string()),
        ("src/pq.rs".to_string(), "getrandom::register_custom_getrandom!(bad);".to_string()),
        (".cargo/config.toml".to_string(), "rustflags = ['--cfg', 'getrandom_backend=\"custom\"']".to_string()),
    ];
    let hits = |needle| files_matching(&files, needle, "rng_backend.rs");
    assert_eq!(SOURCE_OVERRIDES.map(hits).concat(), [".cargo/config.toml", "src/pq.rs"]);
}

#[test]
fn mutation_own_test_file_is_excluded_by_name_not_by_luck() {
    let files = vec![("tests/rng_backend.rs".to_string(), "register_custom_getrandom".to_string())];
    assert!(files_matching(&files, "register_custom_getrandom", "rng_backend.rs").is_empty());
    assert_eq!(files_matching(&files, "register_custom_getrandom", "other.rs").len(), 1);
}

// =======================================================================
// 3. The shipped code of notes-core, app-core, graffito-platform and
//    graffito-shell draws with `getrandom::getrandom` and nothing else. A library's generator, or a
//    library function that draws by itself, would be a second source that
//    our failure handling and our entropy tests never see.
// =======================================================================

/// Names that only code with a generator needs: the generators, the traits
/// that bring them or a self-drawing function into scope, and such functions.
const GENERATORS: &[&str] = &[
    "rand", "rand_core", "rand_chacha", "fastrand", "OsRng", "SysRng", "ThreadRng", "StdRng", "SmallRng",
    "UnwrapErr", "thread_rng", "Rng", "RngCore", "RngExt", "CryptoRng", "CryptoRngCore", "TryRng", "TryRngCore",
    "TryCryptoRng", "SeedableRng", "SecureRandom", "SystemRandom", "Encapsulate", "AeadCore",
    "generate_from_rng", "try_generate_from_rng", "try_generate", "generate_keypair", "generate_keypair_from_rng",
    "generate_key", "generate_nonce", "encapsulate_with_rng", "sign_schnorr_with_rng", "new_global",
    "try_encapsulate", "try_generate_biased_from_rng", "new_from_rng", "try_random", "random_key", "generate_salt",
    "try_generate_salt", "generate_in", "generate_in_with", "hash_password", "hash_password_with_rng", "sign_with_rng",
    "try_sign_with_rng",
];

/// Whose `generate` is ours: each draws through `getrandom::getrandom`.
const OUR_GENERATE: &[&str] = &["Self", "MlKemKeypair", "passphrase"];

/// Names of ours that only look like a foreign draw: the file, and what
/// [`foreign_draws`] says there.
const NOT_A_DRAW: &[(&str, &str)] = &[
    // Asks the Android Keystore to make its own key.
    ("graffito-platform/src/keychain/android.rs", "generate_key"),
    // The name of a button, in a sentence.
    ("graffito-shell/src/ids.rs", "Generate"),
    // A variant of `PqReplaceKind`.
    ("graffito-shell/src/app/mod.rs", "Generate"),
    ("graffito-shell/src/app/screens/quantum_keys.rs", "PqReplaceKind::Generate"),
];

/// `source` without comments and without `#[cfg(test)]` items. An item ends
/// with the line that closes it at its own indentation (rustfmt's layout), or,
/// before any brace opens, with the first line that ends in `;`, or in `}` or
/// `,` at the item's own indentation.
fn shipped(source: &str) -> String {
    // `://` is an address in a string, not a comment.
    let code = |line: &'_ str| {
        let comment = line.match_indices("//").find(|(at, _)| *at == 0 || !line[..*at].ends_with(':'));
        comment.map_or(line.len(), |(at, _)| at)
    };
    let mut out = String::new();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        if line.trim_start() == "#[cfg(test)]" {
            let indent = &line[..line.len() - line.trim_start().len()];
            let end = format!("{indent}}}");
            let mut opened = false;
            for item in lines.by_ref() {
                let item = item[..code(item)].trim_end();
                opened |= item.ends_with('{');
                let own_line = item.strip_prefix(indent).is_some_and(|rest| !rest.starts_with(char::is_whitespace));
                if item.starts_with(&end)
                    || (!opened && (item.ends_with(';') || (own_line && item.ends_with(['}', ',']))))
                {
                    break;
                }
            }
            continue;
        }
        out.push_str(&line[..code(line)]);
        out.push('\n');
    }
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The name that the word after `before` belongs to: `A` in `A::`, `A::<T>::`
/// and `A<T>::`. A type in brackets, as in `<A as B>::`, is given whole.
fn owner_in(before: &str) -> Option<&str> {
    let mut path = before.trim_end().strip_suffix("::")?.trim_end();
    if path.ends_with('>') {
        let mut depth = 0;
        let mut open = 0;
        for (at, c) in path.char_indices().rev() {
            match c {
                '>' if !path[..at].ends_with('-') => depth += 1,
                '<' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                open = at;
                break;
            }
        }
        let name = path[..open].trim_end();
        let name = name.strip_suffix("::").unwrap_or(name).trim_end();
        if !name.ends_with(is_word) {
            return Some(&path[open..]);
        }
        path = name;
    }
    Some(&path[path.rfind(|c| !is_word(c)).map_or(0, |at| at + path[at..].chars().next().map_or(1, char::len_utf8))..])
}

/// Every use of a random source in `source` that is not ours.
fn foreign_draws(source: &str) -> Vec<String> {
    let code = shipped(source);
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = code[at..].find(is_word).map(|n| at + n) {
        let end = code[start..].find(|c| !is_word(c)).map_or(code.len(), |n| start + n);
        let word = &code[start..end];
        let owner = owner_in(&code[..start]);
        let method = code[..start].trim_end().ends_with('.');
        let called = code[end..].trim_start().starts_with(['(', ':']);
        let foreign = match word {
            // Imported, by `*` or by name: we have no function of this name.
            "random" if owner.is_none() && (called || code[end..].trim_start().starts_with("as ")) => true,
            // Only the whole path `getrandom::getrandom(`: not another
            // function, and no import that would hide which one is meant.
            "getrandom" if owner == Some("getrandom") => !code[end..].starts_with('('),
            "getrandom" => !code[end..].starts_with("::getrandom("),
            // With an owner also when it is only named, as in `map(Key::generate)`.
            "generate" | "random" => (method && called) || owner.is_some_and(|name| !OUR_GENERATE.contains(&name)),
            "encapsulate" => method || owner.is_some_and(|name| name != "Self"),
            // The trait, not the first word of a sentence shown to the user.
            "Generate" => {
                let next = code[end..].trim_start();
                next.starts_with("as ") || !next.starts_with(char::is_alphabetic)
            }
            _ => GENERATORS.contains(&word),
        };
        if foreign {
            found.push(format!("{}{word}", owner.map(|o| format!("{o}::")).unwrap_or_default()));
        }
        at = end;
    }
    found
}

#[test]
fn contract_shipped_code_draws_only_through_our_one_place() {
    let mut draws = 0;
    for (source, at_least) in
        [("notes-core/src", 15), ("app-core/src", 15), ("graffito-platform/src", 8), ("graffito-shell/src", 40)]
    {
        let files = collect_files(&repo_root().join(source), &[], &|path| {
            has_extension(path, "rs") && !path.to_string_lossy().ends_with("_tests.rs")
        });
        assert!(files.len() > at_least, "the walker saw {} files in {source}", files.len());
        for (path, text) in &files {
            let mut foreign = foreign_draws(text);
            foreign.retain(|draw| !NOT_A_DRAW.iter().any(|(file, name)| path.ends_with(file) && draw == name));
            assert!(foreign.is_empty(), "{path} draws by {foreign:?}; use getrandom::getrandom and a deterministic API");
            draws += shipped(text).matches("getrandom::getrandom(").count();
        }
    }
    assert!(draws >= 10, "only {draws} draws seen: the scan is broken, or the source has moved");
}

/// The files of the note format that draw, once for each draw.
fn draws_of_the_note_format(files: &[(String, String)]) -> Vec<&str> {
    let mut found = Vec::new();
    for (path, text) in files {
        let name = path.rsplit('/').next().unwrap_or(path);
        found.extend(shipped(text).matches("getrandom::getrandom(").map(|_| name));
    }
    found
}

/// A sealed note needs 32 random bytes and a salt (docs/NOTE-FORMAT.md 8.12). All else, also what
/// X-Wing takes, is computed from them (8.11), so there is one place that draws.
#[test]
fn contract_the_note_format_draws_in_one_place() {
    let files = collect_files(&repo_root().join("notes-core/src/note_format"), &[], &|path| {
        has_extension(path, "rs") && !path.to_string_lossy().ends_with("tests.rs")
    });
    assert!(files.len() > 20, "the walker saw {} files", files.len());
    assert_eq!(draws_of_the_note_format(&files), ["sealing.rs"]);
    for (path, text) in &files {
        let other = other_draws_of_the_note_format(text);
        assert!(other.is_empty(), "{path} draws by {other:?}");
    }
}

/// What a file of the note format takes from `crypt`: only what gets its nonce as an argument.
/// `seal` and `seal_aad` draw one themselves, inside a file that may do so.
const FROM_CRYPT: &[&str] = &["open_aad", "seal_with_nonce_aad", "NONCE_LEN"];

/// Every use of `crypt` in `source` beside those of [`FROM_CRYPT`], also by a list, by `*` or
/// under another name, and every other random source.
fn other_draws_of_the_note_format(source: &str) -> Vec<String> {
    let code = shipped(source);
    let mut found = foreign_draws(source);
    for (at, _) in code.match_indices("crypt") {
        let after = &code[at + "crypt".len()..];
        if code[..at].ends_with(is_word) || after.starts_with(is_word) {
            continue;
        }
        let names = after.trim_start().strip_prefix("::").unwrap_or("").trim_start();
        let names = match names.strip_prefix('{') {
            Some(list) => list.split('}').next().unwrap_or(""),
            None => names.split(|c| !is_word(c)).next().unwrap_or(""),
        };
        let mut names: Vec<&str> = names.split(',').map(str::trim).collect();
        if names.len() > 1 {
            names.retain(|name| !name.is_empty());
        }
        found.extend(names.iter().filter(|name| !FROM_CRYPT.contains(name)).map(|name| format!("crypt::{name}")));
    }
    found
}

#[test]
fn mutation_a_sealing_that_draws_is_caught_in_the_note_format() {
    for bad in [
        "let sealed = crypt::seal(&key, &outpoint, text)?;",
        "let sealed = crate::crypt::seal_aad(&key, &aad, text)?;",
        "use crate::crypt::seal;",
        "use crate::crypt::{open_aad, seal};",
        "use crate::crypt::{\n    open_aad,\n    seal_aad as seal_it,\n};",
        "use crate::crypt::*;",
        "use crate::crypt;",
        "use crate::crypt as c;",
        "use crate::{crypt::seal, Network};",
        "let k = SigningKey::random(&mut OsRng);",
        "let mut rng = thread_rng();",
        "let n: u8 = rand::random();",
    ] {
        assert!(!other_draws_of_the_note_format(bad).is_empty(), "{bad}");
    }
    for good in [
        "use crate::crypt::{open_aad, seal_with_nonce_aad, NONCE_LEN};",
        "use crate::crypt::{\n    open_aad,\n    NONCE_LEN,\n};",
        "let sealed = crate::crypt::seal_with_nonce_aad(&key, &aad, &nonce, text);",
        "let wrap = bind.seal(secret, &k);",
    ] {
        assert_eq!(other_draws_of_the_note_format(good), [""; 0], "{good}");
    }
}

#[test]
fn mutation_a_second_draw_in_the_note_format_is_caught() {
    let file = |name: &str, draws: usize| {
        (format!("notes-core/src/note_format/{name}"), "getrandom::getrandom(&mut b)?;\n".repeat(draws))
    };
    let sealing = || file("sealing.rs", 1);
    assert_eq!(draws_of_the_note_format(&[sealing(), file("xwing.rs", 0)]), ["sealing.rs"]);
    assert_ne!(draws_of_the_note_format(&[sealing(), file("xwing.rs", 1)]), ["sealing.rs"]);
    assert_ne!(draws_of_the_note_format(&[file("sealing.rs", 2)]), ["sealing.rs"]);
}

#[test]
fn mutation_a_foreign_draw_is_caught() {
    for bad in [
        "let k = SigningKey::random(&mut OsRng);",
        "SysRng.try_fill_bytes(&mut k)",
        "let mut rng = rand::rng();",
        "let mut rng = thread_rng();",
        "getrandom::fill(&mut k)",
        "use getrandom::getrandom;",
        "use getrandom as source;",
        "let (ct, ss) = ek.encapsulate();",
        "EncapsulationKey::encapsulate(&ek)",
        "let (dk, ek) = MlKem768::generate_keypair();",
        "let dk = DecapsulationKey::<K>::from(SigningKey::generate());",
        "let kp = builder.generate();",
        "let kp = builder\n    .generate();",
        "let kp = builder.generate::<K>();",
        "use ml_kem::*;\nlet dk = DecapsulationKey::<K>::generate();",
        "let dk = DecapsulationKey::<Outer<K>>::generate();",
        "let dk = DecapsulationKey::<fn(u8) -> K>::generate();",
        "let dk = DecapsulationKey::<K>\n    ::generate();",
        "let dk = ml_kem::DecapsulationKey::<K>::generate::<R>();",
        "let dk = <DecapsulationKey<K>>::generate();",
        "let dk = <DecapsulationKey<K> as Make>::generate();",
        "let dk = <Self as Make>::generate();",
        "let dk = seed.map_or_else(DecapsulationKey::<K>::generate, from_seed);",
        "let dk = DecapsulationKey::<K>::try_generate()?;",
        "let dk = DecapsulationKey::<K>::generate_from_rng(&mut r);",
        "let dk = DecapsulationKey::<K>::try_generate_from_rng(&mut r)?;",
        "let s = Scalar::random(&mut r);",
        "let words = Mnemonic::generate_in(English, 12);",
        "let hash = argon.hash_password(b\"x\");",
        "let (ct, ss) = ek.encapsulate::<R>();",
        "let (ct, ss) = EncapsulationKey::<K>::encapsulate(&ek);",
        "let (ct, ss) = <EncapsulationKey<K> as Wrap>::encapsulate::<R>(&ek);",
        "use ml_kem::{Encapsulate, Kem};",
        "use ml_kem::Generate;",
        "use ml_kem::Generate as _;",
        "#[cfg(test)]\nmod tests {\n    fn t() {}\n}\nfn shipped() { thread_rng(); }",
        "#[cfg(test)]\nmod vectors;\nfn shipped() { thread_rng(); }",
        "let url = \"https://x\"; thread_rng();",
        "#[cfg(test)]\nfn t() { probe(); }\nfn shipped() {\n    thread_rng();\n}",
        "#[cfg(test)]\nfn t() {} // a probe\nfn shipped() {\n    thread_rng();\n}",
        "struct S {\n    #[cfg(test)]\n    probe: u8,\n    source: OsRng,\n}",
    ] {
        assert!(!foreign_draws(bad).is_empty(), "missed: {bad}");
    }
    // The call itself, whatever brought the name in.
    for bad in ["use rand::*;\nlet k = random();", "use rand::{\n    random\n};\nlet k: u8 = random::<u8>();", "use rand::{random as r};"] {
        assert!(foreign_draws(bad).contains(&"random".to_string()), "missed: {bad}");
    }
    for good in [
        "getrandom::getrandom(&mut nonce).map_err(|_| Error::Entropy)?;",
        "// never OsRng or rand",
        "\"Generate a key and try again.\"",
        "let kp = MlKemKeypair::generate(alg)?;",
        "pub fn generate(alg: MlKemAlg) -> Self {",
        "let kp = Self::generate(alg)?;",
        "let phrase = app_core::passphrase::generate();",
        "\"a random string\"",
        "#[cfg(test)]\nfn t(\n    a: u8,\n    b: u8,\n) {\n    probe();\n}\nfn shipped() {}",
        "let (ct, ss) = encapsulate(alg, ek)?;",
        "let (ct, ss) = ek.encapsulate_deterministic(&m);",
        "#[cfg(test)]\nmod tests {\n    fn t() { thread_rng(); }\n}\nfn shipped() {}",
    ] {
        assert_eq!(foreign_draws(good), Vec::<String>::new(), "{good}");
    }
}
