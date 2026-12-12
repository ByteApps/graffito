//! Flow spec contract tests: generated JSON in sync, every spec structurally
//! valid, the headless driver green on F14 and honest about the rest, and the
//! per-flow summary checked in. `UPDATE_SNAPSHOTS=1` regenerates the JSON and
//! the summary.

use graffito_flows::defs::{all, file_stem};
use graffito_flows::validate::{validate, Ctx};
use graffito_flows::{run_flow, Flow, FixtureDriver, StepStatus};
use std::collections::BTreeMap;
use std::path::PathBuf;

fn shell_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../graffito-shell")
}
fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}
fn update() -> bool {
    std::env::var_os("UPDATE_SNAPSHOTS").is_some()
}
fn json_of(f: &Flow) -> String {
    serde_json::to_string_pretty(f).unwrap() + "\n"
}

#[test]
fn json_files_match_the_rust_definitions() {
    let dir = shell_dir().join("flows");
    let flows = all();
    if update() {
        std::fs::create_dir_all(&dir).unwrap();
        for f in &flows {
            std::fs::write(dir.join(format!("{}.json", file_stem(f))), json_of(f)).unwrap();
        }
    }
    let mut bad = Vec::new();
    for f in &flows {
        let p = dir.join(format!("{}.json", file_stem(f)));
        match std::fs::read_to_string(&p) {
            Ok(s) if s == json_of(f) => {}
            _ => bad.push(p.display().to_string()),
        }
    }
    assert!(bad.is_empty(), "flow JSON out of date (UPDATE_SNAPSHOTS=1 regenerates): {bad:?}");
    let want: Vec<String> = flows.iter().map(|f| format!("{}.json", file_stem(f))).collect();
    let mut have: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    have.sort();
    assert_eq!(have, want, "stray or missing flow files");
}

#[test]
fn json_round_trips() {
    for f in all() {
        let back: Flow = serde_json::from_str(&json_of(&f)).unwrap();
        assert_eq!(back, f);
    }
}

#[test]
fn fourteen_flows_in_order() {
    let ids: Vec<String> = all().iter().map(|f| f.id.clone()).collect();
    let want: Vec<String> = (1..=14).map(|n| format!("F{n:02}")).collect();
    assert_eq!(ids, want);
}

#[test]
fn every_flow_is_structurally_valid() {
    let ctx = Ctx::load(&repo());
    assert!(ctx.cb_templates.len() > 100, "found only {} cb: strings in src/", ctx.cb_templates.len());
    let errs: Vec<String> = all().iter().flat_map(|f| validate(f, &ctx)).collect();
    assert!(errs.is_empty(), "{}", errs.join("\n"));
}

fn tampered(f: impl FnOnce(&mut Flow)) -> Vec<String> {
    let mut flow = graffito_flows::defs::f05();
    f(&mut flow);
    validate(&flow, &Ctx::load(&repo()))
}

#[test]
fn validation_catches_a_renamed_id_a_bad_route_and_a_dead_cb() {
    let e = tampered(|f| {
        let s = f.steps.iter_mut().find(|s| s.id.as_deref() == Some("compose.compose-send")).unwrap();
        s.id = Some("compose.compose-sendd".into());
    });
    assert!(e.iter().any(|m| m.contains("unknown id compose.compose-sendd")), "{e:?}");
    let e = tampered(|f| {
        let s = f.steps.iter_mut().find(|s| s.kind == "expect_route").unwrap();
        s.route = Some("nowhere".into());
    });
    assert!(e.iter().any(|m| m.contains("unknown route")), "{e:?}");
    let e = tampered(|f| {
        let s = f.steps.iter_mut().find(|s| s.line_pattern.as_deref() == Some("compose-open")).unwrap();
        s.line_pattern = Some("compose-opened-by-nobody".into());
    });
    assert!(e.iter().any(|m| m.contains("no cb: line in src/")), "{e:?}");
    let e = tampered(|f| {
        let s = f.steps.iter_mut().find(|s| s.line_pattern.as_deref() == Some("compose-open")).unwrap();
        s.line_pattern = Some("compose-opened-by-nobody".into());
        s.new_in_native = Some(true);
    });
    assert!(e.iter().any(|m| m.contains("needs a reason")), "{e:?}");
}

#[test]
fn f14_runs_green_headless() {
    let f = graffito_flows::defs::f14();
    let mut d = FixtureDriver::new();
    let r = run_flow(&f, &mut d, &BTreeMap::new());
    assert_eq!(r.failed_at, None, "{:?}", r.first_failure());
    assert_eq!(r.unsupported() + r.todo(), 0);
    assert_eq!(r.passed(), 28 * 4);
    assert_eq!(d.screenshots.len(), 28);
}

#[test]
fn no_flow_fails_headless_and_the_summary_matches() {
    let mut out = String::from("# flow steps (expanded) by headless fixture-mode outcome\n");
    let (mut tp, mut tu, mut tt) = (0, 0, 0);
    for f in all() {
        let mut d = FixtureDriver::new();
        let r = run_flow(&f, &mut d, &BTreeMap::new());
        assert_eq!(r.failed_at, None, "{} failed headless: {:?}", f.id, r.first_failure());
        let n = r.results.len();
        assert_eq!(n, f.expanded().unwrap().len());
        // Unsupported steps name their reason, never a silent pass.
        for x in &r.results {
            if let StepStatus::Unsupported(m) = &x.status {
                assert!(!m.is_empty());
            }
        }
        out += &format!("{} steps={n} pass={} unsupported_in_fixture_mode={} todo={}\n", f.id, r.passed(), r.unsupported(), r.todo());
        tp += r.passed();
        tu += r.unsupported();
        tt += r.todo();
    }
    out += &format!("TOTAL pass={tp} unsupported_in_fixture_mode={tu} todo={tt}\n");
    let p = shell_dir().join("tests/snapshots/flows-summary.txt");
    if update() {
        std::fs::write(&p, &out).unwrap();
    }
    let want = std::fs::read_to_string(&p).expect("flows-summary.txt");
    assert_eq!(want, out, "flows-summary.txt out of date (UPDATE_SNAPSHOTS=1 regenerates)");
}
