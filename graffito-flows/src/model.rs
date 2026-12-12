//! The flow spec data model. Flat on purpose: every step is one JSON object
//! with a `kind` and the fields that kind uses, so Swift `Codable` and Kotlin
//! `org.json` read it with no polymorphism.
//!
//! Step kinds and their fields:
//!
//! | kind | fields |
//! |---|---|
//! | `tap` | `id`, optional `args` (payload of an action that carries one) |
//! | `type` | `id`, `text` |
//! | `key` | `name` (`return`, `escape`, `back`, `tab`) |
//! | `wait_for` | `id`, `timeout_ms` |
//! | `expect_text` | `id` and one of `equals`, `contains`, `non_empty` |
//! | `expect_cb` | `line_pattern` (glob over the text after `cb: `), optional `timeout_ms`, `new_in_native` + `reason` |
//! | `expect_route` | `route` (kebab fixture name) |
//! | `expect_modal` | `modal` (kebab name without `modal-`) |
//! | `screenshot` | `name` |
//! | `hook` | `name`, `args` |
//! | `repeat` | `table` (a key of the flow's `tables`), `steps`; `${column}` in any string of the inner steps is replaced per row |
//!
//! Any step may carry `todo` (what is unknown; the runner reports it instead
//! of running it) and `note`. `$NODE_URL`, `$NODE_USER`, `$NODE_PASS` in a
//! `type` text are filled from the run's environment by the driver.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Args = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equals: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contains: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub non_empty: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_in_native: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<Args>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub table: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steps: Option<Vec<Step>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub todo: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Preconditions {
    /// A fixture the run starts from (fixture mode can honour it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixture: Option<String>,
    /// Starts from a fresh install with no identity.
    pub fresh_identity: bool,
    /// Needs the regtest node (and the test wallet).
    pub node: bool,
    pub network: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Flow {
    pub id: String,
    pub title: String,
    pub preconditions: Preconditions,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tables: BTreeMap<String, Vec<Args>>,
    pub steps: Vec<Step>,
}

impl Step {
    fn k(kind: &str) -> Step {
        Step { kind: kind.into(), ..Default::default() }
    }
    pub fn tap(id: &str) -> Step {
        Step { id: Some(id.into()), ..Step::k("tap") }
    }
    pub fn tap_args(id: &str, args: &[(&str, &str)]) -> Step {
        Step { args: Some(mk_args(args)), ..Step::tap(id) }
    }
    pub fn type_text(id: &str, text: &str) -> Step {
        Step { id: Some(id.into()), text: Some(text.into()), ..Step::k("type") }
    }
    pub fn key(name: &str) -> Step {
        Step { name: Some(name.into()), ..Step::k("key") }
    }
    pub fn wait_for(id: &str, timeout_ms: u64) -> Step {
        Step { id: Some(id.into()), timeout_ms: Some(timeout_ms), ..Step::k("wait_for") }
    }
    pub fn text_equals(id: &str, v: &str) -> Step {
        Step { id: Some(id.into()), equals: Some(v.into()), ..Step::k("expect_text") }
    }
    pub fn text_contains(id: &str, v: &str) -> Step {
        Step { id: Some(id.into()), contains: Some(v.into()), ..Step::k("expect_text") }
    }
    pub fn text_non_empty(id: &str) -> Step {
        Step { id: Some(id.into()), non_empty: Some(true), ..Step::k("expect_text") }
    }
    pub fn cb(pattern: &str) -> Step {
        Step { line_pattern: Some(pattern.into()), ..Step::k("expect_cb") }
    }
    pub fn cb_new(pattern: &str, reason: &str) -> Step {
        Step { new_in_native: Some(true), reason: Some(reason.into()), ..Step::cb(pattern) }
    }
    pub fn route(route: &str) -> Step {
        Step { route: Some(route.into()), ..Step::k("expect_route") }
    }
    pub fn modal(modal: &str) -> Step {
        Step { modal: Some(modal.into()), ..Step::k("expect_modal") }
    }
    pub fn shot(name: &str) -> Step {
        Step { name: Some(name.into()), ..Step::k("screenshot") }
    }
    pub fn hook(name: &str, args: &[(&str, &str)]) -> Step {
        Step { name: Some(name.into()), args: Some(mk_args(args)), ..Step::k("hook") }
    }
    pub fn repeat(table: &str, steps: Vec<Step>) -> Step {
        Step { table: Some(table.into()), steps: Some(steps), ..Step::k("repeat") }
    }
    pub fn todo(mut self, what: &str) -> Step {
        self.todo = Some(what.into());
        self
    }
    pub fn note(mut self, n: &str) -> Step {
        self.note = Some(n.into());
        self
    }
    pub fn timeout(mut self, ms: u64) -> Step {
        self.timeout_ms = Some(ms);
        self
    }

    /// All strings of the step, mutably (for `${column}` substitution).
    fn strings_mut(&mut self) -> Vec<&mut String> {
        let mut v: Vec<&mut String> = Vec::new();
        for s in [
            &mut self.id,
            &mut self.text,
            &mut self.name,
            &mut self.equals,
            &mut self.contains,
            &mut self.line_pattern,
            &mut self.reason,
            &mut self.route,
            &mut self.modal,
            &mut self.todo,
            &mut self.note,
        ] {
            if let Some(s) = s {
                v.push(s);
            }
        }
        if let Some(a) = &mut self.args {
            v.extend(a.values_mut());
        }
        v
    }
}

fn mk_args(a: &[(&str, &str)]) -> Args {
    a.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

impl Flow {
    /// The steps with every `repeat` expanded, in order. Errors name a
    /// missing table or an unresolved `${column}`.
    pub fn expanded(&self) -> Result<Vec<Step>, String> {
        let mut out = Vec::new();
        self.expand_into(&self.steps, &mut out)?;
        Ok(out)
    }

    fn expand_into(&self, steps: &[Step], out: &mut Vec<Step>) -> Result<(), String> {
        for s in steps {
            if s.kind != "repeat" {
                out.push(s.clone());
                continue;
            }
            let t = s.table.as_deref().ok_or("repeat without table")?;
            let rows = self.tables.get(t).ok_or_else(|| format!("unknown table {t}"))?;
            let body = s.steps.as_deref().unwrap_or(&[]);
            for row in rows {
                let mut copy: Vec<Step> = body.to_vec();
                for st in &mut copy {
                    subst(st, row);
                }
                self.expand_into(&copy, out)?;
            }
        }
        Ok(())
    }
}

fn subst(step: &mut Step, row: &Args) {
    for s in step.strings_mut() {
        for (k, v) in row {
            *s = s.replace(&format!("${{{k}}}"), v);
        }
    }
    if let Some(inner) = &mut step.steps {
        for st in inner {
            subst(st, row);
        }
    }
}
