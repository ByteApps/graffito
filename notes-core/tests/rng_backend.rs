//! Where the randomness of this app comes from.
//!
//! Our own keys, nonces, salts and encapsulation randomness have ONE source:
//! `getrandom::getrandom` of getrandom 0.2, called by our own code (see the
//! RNG rule in `pq.rs`). Newer getrandom versions may be in the dependency
//! graph, because other libraries bring them. For every version the operating
//! system is the only source: getrandom 0.2 can be given another one through
//! its `custom` feature, and since 0.3 only a compiler flag can do it. The
//! tests here hold all of that.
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
            members: list(&meta["workspace_members"]).map(text).collect(),
        };
        for p in list(&meta["packages"]) {
            g.name.insert(text(&p["id"]), text(&p["name"]));
            g.version.insert(text(&p["id"]), text(&p["version"]));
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
// 3. The shipped code of notes-core and app-core draws with
//    `getrandom::getrandom` and nothing else. A library's generator, or a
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
];

/// Whose `generate` is ours: each draws through `getrandom::getrandom`.
const OUR_GENERATE: &[&str] = &["Self", "MlKemKeypair", "passphrase"];

/// `source` without comments and without `#[cfg(test)]` items. An item ends
/// with the line that closes it at its own indentation (rustfmt's layout), or
/// with the first line that ends in `;` before any brace opens.
fn shipped(source: &str) -> String {
    let mut out = String::new();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        if line.trim_start() == "#[cfg(test)]" {
            let indent = &line[..line.len() - line.trim_start().len()];
            let end = format!("{indent}}}");
            let mut opened = false;
            for item in lines.by_ref() {
                opened |= item.trim_end().ends_with('{');
                if item.starts_with(&end) || (!opened && item.trim_end().ends_with(';')) {
                    break;
                }
            }
            continue;
        }
        // `://` is an address in a string, not a comment.
        let comment = line.match_indices("//").find(|(at, _)| *at == 0 || !line[..*at].ends_with(':'));
        out.push_str(comment.map_or(line, |(at, _)| &line[..at]));
        out.push('\n');
    }
    out
}

/// Every use of a random source in `source` that is not ours.
fn foreign_draws(source: &str) -> Vec<String> {
    let code = shipped(source);
    let is_word = |c: char| c.is_alphanumeric() || c == '_';
    let mut found = Vec::new();
    let mut before: Option<(&str, usize)> = None; // the last name, and where it ended
    let mut at = 0;
    while let Some(start) = code[at..].find(is_word).map(|n| at + n) {
        let end = code[start..].find(|c| !is_word(c)).map_or(code.len(), |n| start + n);
        let word = &code[start..end];
        // The name before `::`, if there is one.
        let owner = before.filter(|(_, ended)| code[*ended..start].trim() == "::").map(|(name, _)| name);
        let method = code[..start].ends_with('.');
        let called = code[end..].starts_with(['(', ':']);
        let foreign = match word {
            // Only the whole path `getrandom::getrandom(`: not another
            // function, and no import that would hide which one is meant.
            "getrandom" if owner == Some("getrandom") => !code[end..].starts_with('('),
            "getrandom" => !code[end..].starts_with("::getrandom("),
            "generate" => called && (method || owner.is_some_and(|name| !OUR_GENERATE.contains(&name))),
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
        before = Some((word, end));
        at = end;
    }
    found
}

#[test]
fn contract_shipped_code_draws_only_through_our_one_place() {
    let mut draws = 0;
    for source in ["notes-core/src", "app-core/src"] {
        let files = collect_files(&repo_root().join(source), &[], &|path| {
            has_extension(path, "rs") && !path.to_string_lossy().ends_with("_tests.rs")
        });
        assert!(files.len() > 15, "the walker saw {} files in {source}", files.len());
        for (path, text) in &files {
            let foreign = foreign_draws(text);
            assert!(foreign.is_empty(), "{path} draws by {foreign:?}; use getrandom::getrandom and a deterministic API");
            draws += shipped(text).matches("getrandom::getrandom(").count();
        }
    }
    assert!(draws >= 10, "only {draws} draws seen: the scan is broken, or the source has moved");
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
        "use ml_kem::{Encapsulate, Kem};",
        "use ml_kem::Generate;",
        "use ml_kem::Generate as _;",
        "#[cfg(test)]\nmod tests {\n    fn t() {}\n}\nfn shipped() { thread_rng(); }",
        "#[cfg(test)]\nmod vectors;\nfn shipped() { thread_rng(); }",
        "let url = \"https://x\"; thread_rng();",
    ] {
        assert!(!foreign_draws(bad).is_empty(), "missed: {bad}");
    }
    for good in [
        "getrandom::getrandom(&mut nonce).map_err(|_| Error::Entropy)?;",
        "// never OsRng or rand",
        "\"Generate a key and try again.\"",
        "let kp = MlKemKeypair::generate(alg)?;",
        "pub fn generate(alg: MlKemAlg) -> Self {",
        "let (ct, ss) = encapsulate(alg, ek)?;",
        "let (ct, ss) = ek.encapsulate_deterministic(&m);",
        "#[cfg(test)]\nmod tests {\n    fn t() { thread_rng(); }\n}\nfn shipped() {}",
    ] {
        assert_eq!(foreign_draws(good), Vec::<String>::new(), "{good}");
    }
}
