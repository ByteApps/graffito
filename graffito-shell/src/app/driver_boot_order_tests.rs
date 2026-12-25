//! Source checks on the order of the driver's key steps: the create guard is
//! raised before a boot worker starts, and a refused restore returns before
//! its worker. The key-call lint only counts the driver's `boot_keys` calls,
//! so a moved call passes it and fails here (docs/REVIEW.md section 4).

const DRIVER: &str = include_str!("../driver.rs");
const ROOT: &str = include_str!("../../../src/lib.rs");
const GUARD: &str = ".begin_boot_saved_key_check();";
const RESTORE_GATE: &str = "if !self.begin_restore_saved_key() {";

/// `src` without its `//` comments, whole-line and trailing, and without the
/// lines that leaves empty, so a guard commented out with `//` is not found.
/// One inside a block comment or a string still is. It cuts at the first `//`
/// of a line, also inside a string (a URL), and so can hide real code after
/// it: a hidden guard fails its check, but a second worker start hidden that
/// way is missed. So use it to look for something, never to show that
/// something is absent.
fn code(src: &str) -> String {
    src.lines().map(|l| l.split("//").next().unwrap_or("").trim_end()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n")
}

/// `src` with every line holding `needle` commented out, and how many.
fn commented_out(src: &str, needle: &str) -> (String, usize) {
    let mut n = 0;
    let lines: Vec<String> = src
        .lines()
        .map(|l| {
            if l.contains(needle) {
                n += 1;
                format!("// {l}")
            } else {
                l.to_string()
            }
        })
        .collect();
    (lines.join("\n"), n)
}

/// One boot path: `src` marks the check pending in its opted-in branch before
/// `unlock`, and in its other branch before `probe`. `other` is where the
/// other branch starts, searched after the opted-in one.
fn boot_guard_problem(src: &str, opted_in: &str, other: &str, unlock: &str, probe: &str) -> Option<String> {
    let src = code(src);
    let Some(first) = src.find(opted_in) else { return Some(format!("no branch {opted_in:?}")) };
    let Some(second) = src[first..].find(other).map(|i| first + i) else { return Some(format!("no branch {other:?}")) };
    for (branch, start, call) in [(opted_in, first, unlock), (other, second, probe)] {
        let rest = &src[start..];
        let Some(at) = rest.find(call) else { return Some(format!("no {call} after {branch:?}")) };
        if !rest[..at].contains(GUARD) {
            return Some(format!("the branch {branch:?} must call begin_boot_saved_key_check() before {call}"));
        }
    }
    None
}

/// Both boot paths mark the boot check pending in BOTH branches (auto-unlock
/// and presence probe), before the worker that asks the keychain, and the
/// probe callback ends it through `apply_saved_key_probe`. A source check,
/// because the window it closes lasts only until the worker posts, and the
/// stub never boots.
#[test]
fn both_boot_paths_mark_the_boot_check_pending_in_both_branches() {
    // driver.rs starts each worker through a `boot_keys` entry point: the call
    // stands for the keychain call, which must sit inside that entry point.
    let keys = &code(include_str!("boot_keys.rs"));
    for (entry, call) in [("unlock_saved(ctx: &Ctx, asks: bool)", "read_saved(asks)"), ("probe_saved(ctx: &Ctx)", "identity_exists(")] {
        let at = keys.find(&format!("fn {entry} {{")).unwrap_or_else(|| panic!("no entry point {entry}"));
        let body = &keys[at..at + keys[at..].find("\n}\n").expect("its end")];
        assert!(body.contains(call), "{entry} makes the {call} call");
    }
    for (path, src, opted_in, other, unlock, probe) in [
        ("graffito-shell/src/driver.rs", DRIVER, "} else if st.auto_unlock {", "println!(\"cb: boot auto-unlock=0\");", "boot_keys::unlock_saved(ctx, st.asks_to_unlock())", "boot_keys::probe_saved(ctx)"),
        ("src/lib.rs", ROOT, "} else if s.auto_unlock {", "\n        } else {\n", "load_secret_protected", "identity_exists"),
    ] {
        assert_eq!(boot_guard_problem(src, opted_in, other, unlock, probe), None, "{path}");
        // Negative control: either guard line commented out is the guard's
        // own problem, not a missing anchor.
        let guards: Vec<usize> = src.match_indices(GUARD).map(|(i, _)| i).collect();
        assert_eq!(guards.len(), 2, "{path}: one guard per branch");
        for (at, branch) in guards.into_iter().zip([opted_in, other]) {
            let line = src[..at].rfind('\n').expect("a line before") + 1;
            let bad = format!("{}// {}", &src[..line], &src[line..]);
            let problem = boot_guard_problem(&bad, opted_in, other, unlock, probe).unwrap_or_default();
            assert!(problem.starts_with(&format!("the branch {branch:?} must call")), "{path}: {problem:?}");
        }
    }
    // On the code (the call is there) and on the raw source (nothing sets the
    // field before it, comments included).
    let raw_keys = include_str!("boot_keys.rs");
    for (path, src) in [("boot_keys.rs", keys.as_str()), ("boot_keys.rs", raw_keys), ("src/lib.rs", &code(ROOT)), ("src/lib.rs", ROOT)] {
        let probe = src.find("identity_exists(KEYCHAIN_ACCOUNT)").unwrap();
        let tail = &src[probe..];
        let post = tail.find("saved_key_present = found").map(|i| i as i64).unwrap_or(-1);
        let applied = tail.find("apply_saved_key_probe(found)").map(|i| i as i64).unwrap_or(i64::MAX);
        assert!(post < 0 || post > applied, "{path}: the probe result goes through apply_saved_key_probe");
        assert!(applied != i64::MAX, "{path}: the probe result goes through apply_saved_key_probe");
    }
}

/// The restore arm in `src`: the gate comes before the worker, and a refusal
/// returns between them.
fn restore_gate_problem(src: &str) -> Option<&'static str> {
    let src = code(src);
    let Some(arm) = src.find(RESTORE_ARM) else { return Some("no restore arm") };
    let rest = &src[arm..];
    let Some(worker) = rest.find("boot_keys::unlock_gated(ctx)") else { return Some("no restore worker") };
    let Some(gate) = rest[..worker].find(RESTORE_GATE) else { return Some("the gate comes before the worker") };
    if !rest[gate..worker].contains("return;") {
        return Some("a refused restore returns before the worker");
    }
    None
}

const RESTORE_ARM: &str = "Action::Onboarding(OnboardingAction::RestoreSavedKey) => {";

/// The driver's `RestoreSavedKey` arm asks `begin_restore_saved_key` first
/// and returns before it starts the keychain worker when refused. A source
/// check: the arm needs a running driver (`tests/restore_busy_refused.rs`
/// drives that).
#[test]
fn the_restore_arm_starts_no_read_when_refused() {
    assert_eq!(restore_gate_problem(DRIVER), None);
    // Negative control: the gate line commented out, and its `return;`.
    let (bad, n) = commented_out(DRIVER, RESTORE_GATE);
    assert_eq!(n, 1, "one gate line");
    assert_eq!(restore_gate_problem(&bad), Some("the gate comes before the worker"));
    let gate = DRIVER.find(RESTORE_GATE).expect("the gate");
    let bad = format!("{}{}", &DRIVER[..gate], DRIVER[gate..].replacen("return;", "// return;", 1));
    assert_eq!(restore_gate_problem(&bad), Some("a refused restore returns before the worker"));
    // What must be absent is searched in the raw source, comments included.
    let rest = &DRIVER[DRIVER.find(RESTORE_ARM).expect("the restore arm")..];
    let worker = rest.find("boot_keys::unlock_gated(ctx)").expect("the restore worker");
    assert!(!rest[..worker].contains("on_restore_saved_key_start"), "the status is cleared only once accepted");
    // The arm's one call is what starts the worker, which makes the read.
    let keys = &code(include_str!("boot_keys.rs"));
    let entry = &keys[keys.find("fn unlock_gated(ctx: &Ctx) {").expect("the entry point")..];
    let entry = &entry[..entry.find("\n}\n").expect("its end")];
    let worker = entry.find("off_thread_answered(").expect("the restore worker");
    assert!(entry[worker..].contains("load_secret_gated("), "the gated read runs on the worker");
    assert!(!DRIVER.contains("off_thread") && !DRIVER.contains("load_secret"), "driver.rs starts no read of its own");
}
