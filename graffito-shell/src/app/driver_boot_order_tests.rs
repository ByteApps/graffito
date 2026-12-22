//! Source checks on the order of the driver's key steps: the create guard is
//! raised before a boot worker starts, and a refused restore returns before
//! its worker. The key-call lint only counts the driver's `boot_keys` calls,
//! so a moved call passes it and fails here (docs/REVIEW.md section 4).

/// Both boot paths mark the boot check pending in BOTH branches (auto-unlock
/// and presence probe), before the worker that asks the keychain, and the
/// probe callback ends it through `apply_saved_key_probe`. A source check,
/// because the window it closes lasts only until the worker posts, and the
/// stub never boots.
#[test]
fn both_boot_paths_mark_the_boot_check_pending_in_both_branches() {
    // driver.rs starts each worker through a `boot_keys` entry point: the call
    // stands for the keychain call, which must sit inside that entry point.
    let keys = include_str!("boot_keys.rs");
    for (entry, call) in [("unlock_saved", "load_secret_protected("), ("probe_saved", "identity_exists(")] {
        let at = keys.find(&format!("fn {entry}(ctx: &Ctx) {{")).unwrap_or_else(|| panic!("no entry point {entry}"));
        let body = &keys[at..at + keys[at..].find("\n}\n").expect("its end")];
        assert!(body.contains(call), "{entry} makes the {call} call");
    }
    for (path, src, opted_in, not_opted_in, unlock, probe) in [
        ("graffito-shell/src/driver.rs", include_str!("../driver.rs"), "} else if st.auto_unlock {", "println!(\"cb: boot auto-unlock=0\");", "boot_keys::unlock_saved(ctx)", "boot_keys::probe_saved(ctx)"),
        ("src/lib.rs", include_str!("../../../src/lib.rs"), "} else if s.auto_unlock {", "// Not opted in: we still need to know", "load_secret_protected", "identity_exists"),
    ] {
        for (branch, call) in [(opted_in, unlock), (not_opted_in, probe)] {
            let start = src.find(branch).unwrap_or_else(|| panic!("{path}: no branch {branch:?}"));
            let rest = &src[start..];
            let at = rest.find(call).unwrap_or_else(|| panic!("{path}: no {call} after {branch:?}"));
            assert!(
                rest[..at].contains(".begin_boot_saved_key_check();"),
                "{path}: the branch {branch:?} must call begin_boot_saved_key_check() before {call}"
            );
        }
    }
    for (path, src) in [("graffito-shell/src/app/boot_keys.rs", keys), ("src/lib.rs", include_str!("../../../src/lib.rs"))] {
        let probe = src.find("identity_exists(KEYCHAIN_ACCOUNT)").unwrap();
        let tail = &src[probe..];
        let post = tail.find("saved_key_present = found").map(|i| i as i64).unwrap_or(-1);
        let applied = tail.find("apply_saved_key_probe(found)").map(|i| i as i64).unwrap_or(i64::MAX);
        assert!(post < 0 || post > applied, "{path}: the probe result goes through apply_saved_key_probe");
        assert!(applied != i64::MAX, "{path}: the probe result goes through apply_saved_key_probe");
    }
}

/// The driver's `RestoreSavedKey` arm asks `begin_restore_saved_key` first
/// and returns before it starts the keychain worker when refused. A source
/// check: the arm needs a running driver (`tests/restore_busy_refused.rs`
/// drives that).
#[test]
fn the_restore_arm_starts_no_read_when_refused() {
    let src = include_str!("../driver.rs");
    let arm = src.find("Action::Onboarding(OnboardingAction::RestoreSavedKey) => {").expect("the restore arm");
    let rest = &src[arm..];
    let worker = rest.find("boot_keys::unlock_gated(ctx)").expect("the restore worker");
    let gate = rest[..worker].find("if !self.begin_restore_saved_key() {").expect("the gate comes before the worker");
    assert!(rest[gate..worker].contains("return;"), "a refused restore returns before the worker");
    assert!(!rest[..worker].contains("on_restore_saved_key_start"), "the status is cleared only once accepted");
    // The arm's one call is what starts the worker, which makes the read.
    let keys = include_str!("boot_keys.rs");
    let entry = &keys[keys.find("fn unlock_gated(ctx: &Ctx) {").expect("the entry point")..];
    let entry = &entry[..entry.find("\n}\n").expect("its end")];
    let worker = entry.find("off_thread_answered(").expect("the restore worker");
    assert!(entry[worker..].contains("load_secret_gated("), "the gated read runs on the worker");
    assert!(!src.contains("off_thread") && !src.contains("load_secret"), "driver.rs starts no read of its own");
}
