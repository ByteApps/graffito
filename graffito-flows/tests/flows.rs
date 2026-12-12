//! Flow spec contract tests: generated JSON in sync, every spec structurally
//! valid, the headless driver green on F14 and honest about the rest, and the
//! per-flow summary checked in. `UPDATE_SNAPSHOTS=1` regenerates the JSON and
//! the summary.

use graffito_flows::defs::{all, file_stem};
use graffito_flows::validate::{validate, Ctx};
use graffito_flows::{run_flow, DriverError, Flow, FixtureDriver, Step, StepStatus};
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
fn a_wildcard_pattern_with_a_dead_literal_prefix_fails() {
    for dead in ["refrsh-by-nobody notes=*", "refresh-coins busy extra words *"] {
        let e = tampered(|f| {
            let s = f.steps.iter_mut().find(|s| s.line_pattern.as_deref() == Some("compose-open")).unwrap();
            s.line_pattern = Some(dead.into());
        });
        assert!(e.iter().any(|m| m.contains("no cb: line in src/")), "{dead}: {e:?}");
    }
    // a placeholder is one token: the label cannot hide a space
    assert!(!graffito_flows::validate::template_admits("\u{1} busy", "a b busy"));
    assert!(graffito_flows::validate::template_admits("\u{1} busy", "ab busy"));
}

/// Fake app whose `cb:` log RESTARTS on relaunch (the shape the runner must
/// survive even though the contract says the log is cumulative).
struct RestartingLog {
    lines: Vec<String>,
}
impl graffito_flows::AppDriver for RestartingLog {
    fn prepare(&mut self, _: &graffito_flows::Preconditions) -> Result<(), DriverError> {
        Ok(())
    }
    fn tap(&mut self, _: &str, _: &graffito_flows::model::Args) -> Result<(), DriverError> {
        self.lines.extend(["a".to_string(), "b".to_string(), "c".to_string()]);
        Ok(())
    }
    fn type_text(&mut self, _: &str, _: &str) -> Result<(), DriverError> { Ok(()) }
    fn key(&mut self, _: &str) -> Result<(), DriverError> { Ok(()) }
    fn wait_for(&mut self, _: &str, _: u64) -> Result<(), DriverError> { Ok(()) }
    fn text_of(&mut self, _: &str) -> Result<String, DriverError> { Ok(String::new()) }
    fn route(&mut self) -> Result<String, DriverError> { Ok("home".into()) }
    fn open_modals(&mut self) -> Result<Vec<String>, DriverError> { Ok(vec![]) }
    fn cb_lines(&mut self) -> Result<Vec<String>, DriverError> { Ok(self.lines.clone()) }
    fn screenshot(&mut self, _: &str) -> Result<(), DriverError> { Ok(()) }
    fn hook(&mut self, name: &str, _: &graffito_flows::model::Args) -> Result<(), DriverError> {
        if name == "relaunch" {
            self.lines = vec!["boot auto-unlock=1".to_string()];
        }
        Ok(())
    }
}

#[test]
fn expect_cb_survives_a_log_that_restarts_after_relaunch() {
    let steps = vec![
        Step::tap("home.compose-open"),
        Step::hook("relaunch", &[]),
        Step::cb("boot auto-unlock=*").timeout(200),
    ];
    let flow = Flow {
        id: "T".into(),
        title: "t".into(),
        preconditions: graffito_flows::Preconditions { fixture: None, fresh_identity: false, node: false, network: "regtest".into(), note: None },
        tables: BTreeMap::new(),
        steps,
    };
    let r = run_flow(&flow, &mut RestartingLog { lines: vec![] }, &BTreeMap::new());
    assert_eq!(r.failed_at, None, "{:?}", r.first_failure());
    assert_eq!(r.passed(), 3);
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

/// F11's old bug: the Save tap sat under the export-private modal, but the
/// control lives in the backup modal. The validator now knows which modal a
/// few controls belong to.
#[test]
fn a_tap_on_a_modal_only_control_needs_its_modal_open() {
    use graffito_flows::model::Step;
    let e = tampered(|f| {
        f.steps = vec![
            Step::modal("pq-export-private-confirm"),
            Step::tap("modals.pq-save-private"),
        ];
    });
    assert!(e.iter().any(|m| m.contains("lives in modal")), "{e:?}");
    let e = tampered(|f| {
        f.steps = vec![Step::tap("modals.pq-save-private")];
    });
    assert!(e.iter().any(|m| m.contains("lives in modal")), "{e:?}");
    let e = tampered(|f| {
        f.steps = vec![Step::modal("pq-backup-confirm"), Step::tap("modals.pq-save-private")];
    });
    assert!(!e.iter().any(|m| m.contains("lives in modal")), "{e:?}");
}
