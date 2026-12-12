//! The `AppDriver` trait and the flow runner.
//!
//! A driver is one way of operating an app by accessibility identifier: the
//! headless fixture driver ([`crate::FixtureDriver`]), the Mac socket driver
//! (Swift), XCUITest (iOS), Compose UI tests (Android). The runner executes a
//! spec against any of them and stops at the first failing step. A driver
//! that cannot honour an operation says so with
//! [`DriverError::Unsupported`]; the runner records the step as unsupported
//! and treats every later step that reads state as unsupported too (the
//! state it would read was never produced). Nothing is faked as a pass.

use crate::model::{Args, Flow, Preconditions, Step};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq)]
pub enum DriverError {
    /// The driver cannot do this (reason).
    Unsupported(String),
    /// The driver tried and the app did not comply.
    Failed(String),
}

pub type DResult<T> = Result<T, DriverError>;

pub trait AppDriver {
    /// Bring the app to the flow's starting state.
    fn prepare(&mut self, pre: &Preconditions) -> DResult<()>;
    fn tap(&mut self, id: &str, args: &Args) -> DResult<()>;
    fn type_text(&mut self, id: &str, text: &str) -> DResult<()>;
    fn key(&mut self, name: &str) -> DResult<()>;
    /// Block until the element exists (or fail after `timeout_ms`).
    fn wait_for(&mut self, id: &str, timeout_ms: u64) -> DResult<()>;
    fn text_of(&mut self, id: &str) -> DResult<String>;
    /// Kebab-case route name (`home`, `import-key`).
    fn route(&mut self) -> DResult<String>;
    /// Kebab-case modal names, without the `modal-` prefix.
    fn open_modals(&mut self) -> DResult<Vec<String>>;
    /// Every `cb:` line so far, in order, WITHOUT the `cb: ` prefix. The log
    /// is CUMULATIVE across relaunches (a relaunch appends, never restarts);
    /// the runner still resets its mark if the log comes back shorter.
    fn cb_lines(&mut self) -> DResult<Vec<String>>;
    fn screenshot(&mut self, name: &str) -> DResult<()>;
    fn hook(&mut self, name: &str, args: &Args) -> DResult<()>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum StepStatus {
    Pass,
    Unsupported(String),
    Todo(String),
    Fail(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct StepResult {
    pub index: usize,
    pub kind: String,
    pub status: StepStatus,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FlowReport {
    pub flow: String,
    pub results: Vec<StepResult>,
    /// Set when the run stopped at a failing step.
    pub failed_at: Option<usize>,
}

impl FlowReport {
    pub fn count(&self, f: impl Fn(&StepStatus) -> bool) -> usize {
        self.results.iter().filter(|r| f(&r.status)).count()
    }
    pub fn passed(&self) -> usize {
        self.count(|s| matches!(s, StepStatus::Pass))
    }
    pub fn unsupported(&self) -> usize {
        self.count(|s| matches!(s, StepStatus::Unsupported(_)))
    }
    pub fn todo(&self) -> usize {
        self.count(|s| matches!(s, StepStatus::Todo(_)))
    }
    /// The first failing step, if any.
    pub fn first_failure(&self) -> Option<&StepResult> {
        self.results.iter().find(|r| matches!(r.status, StepStatus::Fail(_)))
    }
}

/// `*` matches any run of characters (including none); everything else is literal.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let mut dp = vec![vec![false; t.len() + 1]; p.len() + 1];
    dp[0][0] = true;
    for i in 1..=p.len() {
        if p[i - 1] == '*' {
            dp[i][0] = dp[i - 1][0];
        }
        for j in 1..=t.len() {
            dp[i][j] = if p[i - 1] == '*' {
                dp[i - 1][j] || dp[i][j - 1]
            } else {
                dp[i - 1][j - 1] && p[i - 1] == t[j - 1]
            };
        }
    }
    dp[p.len()][t.len()]
}

/// Execute `flow` against `driver`. `vars` fill `$NAME` tokens in typed text.
pub fn run_flow(flow: &Flow, driver: &mut dyn AppDriver, vars: &BTreeMap<String, String>) -> FlowReport {
    let mut report = FlowReport { flow: flow.id.clone(), results: Vec::new(), failed_at: None };
    let steps = match flow.expanded() {
        Ok(s) => s,
        Err(e) => {
            report.results.push(StepResult { index: 0, kind: "repeat".into(), status: StepStatus::Fail(e) });
            report.failed_at = Some(0);
            return report;
        }
    };
    let mut tainted: Option<String> = None;
    match driver.prepare(&flow.preconditions) {
        Ok(()) => {}
        Err(DriverError::Unsupported(r)) => tainted = Some(format!("precondition: {r}")),
        Err(DriverError::Failed(e)) => {
            report.results.push(StepResult { index: 0, kind: "prepare".into(), status: StepStatus::Fail(e) });
            report.failed_at = Some(0);
            return report;
        }
    }
    let mut cb_mark = 0usize;
    for (index, step) in steps.iter().enumerate() {
        let status = if let Some(t) = &step.todo {
            // An unknown action leaves the app in an unknown state; an
            // unknown expectation only skips its own check.
            if matches!(step.kind.as_str(), "tap" | "type" | "key" | "hook") {
                tainted.get_or_insert_with(|| format!("todo step {index}"));
            }
            StepStatus::Todo(t.clone())
        } else if let Some(t) = &tainted {
            StepStatus::Unsupported(format!("depends on an earlier unsupported step ({t})"))
        } else {
            match exec(step, driver, vars, &mut cb_mark) {
                Ok(()) => StepStatus::Pass,
                Err(DriverError::Unsupported(r)) => {
                    tainted = Some(format!("step {index}: {r}"));
                    StepStatus::Unsupported(r)
                }
                Err(DriverError::Failed(e)) => StepStatus::Fail(e),
            }
        };
        let failed = matches!(status, StepStatus::Fail(_));
        report.results.push(StepResult { index, kind: step.kind.clone(), status });
        if failed {
            report.failed_at = Some(index);
            break;
        }
    }
    report
}

fn fail<T>(m: String) -> DResult<T> {
    Err(DriverError::Failed(m))
}

fn exec(step: &Step, d: &mut dyn AppDriver, vars: &BTreeMap<String, String>, cb_mark: &mut usize) -> DResult<()> {
    let id = step.id.as_deref().unwrap_or("");
    let empty = Args::new();
    match step.kind.as_str() {
        "tap" => {
            mark(d, cb_mark);
            d.tap(id, step.args.as_ref().unwrap_or(&empty))
        }
        "type" => {
            mark(d, cb_mark);
            let mut text = step.text.clone().unwrap_or_default();
            for (k, v) in vars {
                text = text.replace(&format!("${k}"), v);
            }
            d.type_text(id, &text)
        }
        "key" => {
            mark(d, cb_mark);
            d.key(step.name.as_deref().unwrap_or(""))
        }
        "wait_for" => d.wait_for(id, step.timeout_ms.unwrap_or(5000)),
        "expect_text" => {
            let got = d.text_of(id)?;
            if let Some(w) = &step.equals {
                if &got != w {
                    return fail(format!("{id}: expected {w:?}, got {got:?}"));
                }
            }
            if let Some(w) = &step.contains {
                if !got.contains(w.as_str()) {
                    return fail(format!("{id}: expected to contain {w:?}, got {got:?}"));
                }
            }
            if step.non_empty == Some(true) && got.is_empty() {
                return fail(format!("{id}: expected text, got empty"));
            }
            Ok(())
        }
        "expect_cb" => {
            let pat = step.line_pattern.as_deref().unwrap_or("");
            let deadline = Instant::now() + Duration::from_millis(step.timeout_ms.unwrap_or(5000));
            loop {
                let lines = d.cb_lines()?;
                if lines.len() < *cb_mark {
                    *cb_mark = 0; // the log restarted (relaunch): read it from the top
                }
                if lines.iter().skip(*cb_mark).any(|l| glob_match(pat, l)) {
                    return Ok(());
                }
                if Instant::now() >= deadline {
                    return fail(format!("no cb: line matching {pat:?} since the last action"));
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        "expect_route" => {
            let want = step.route.as_deref().unwrap_or("");
            let got = d.route()?;
            if got == want { Ok(()) } else { fail(format!("route: expected {want}, got {got}")) }
        }
        "expect_modal" => {
            let want = step.modal.as_deref().unwrap_or("");
            let got = d.open_modals()?;
            if got.iter().any(|m| m == want) { Ok(()) } else { fail(format!("modal {want} not open (open: {got:?})")) }
        }
        "screenshot" => d.screenshot(step.name.as_deref().unwrap_or("")),
        "hook" => {
            mark(d, cb_mark);
            d.hook(step.name.as_deref().unwrap_or(""), step.args.as_ref().unwrap_or(&empty))
        }
        other => fail(format!("unknown step kind {other}")),
    }
}

/// An action step starts a new window for `expect_cb`.
fn mark(d: &mut dyn AppDriver, cb_mark: &mut usize) {
    if let Ok(l) = d.cb_lines() {
        *cb_mark = l.len();
    }
}
