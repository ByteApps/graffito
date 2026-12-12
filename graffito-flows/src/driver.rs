//! Headless driver over the shell's fixture mode.
//!
//! Fixture mode has views but no state machine: it can load a named fixture,
//! report its route and open modals, and treat a screenshot as a no-op record.
//! Everything else (tap, type, key, text, `cb:` lines, other hooks) is
//! reported as unsupported, never faked.

use crate::model::{Args, Preconditions};
use crate::runner::{AppDriver, DResult, DriverError};
use graffito_shell::fixture::{fixture, open_modals, route_name};
use graffito_shell::ids::{modal_id, screen_id};
use graffito_shell::Views;

#[derive(Default)]
pub struct FixtureDriver {
    views: Option<Views>,
    /// Names passed to `screenshot`, in order.
    pub screenshots: Vec<String>,
}

fn unsupported<T>(what: &str) -> DResult<T> {
    Err(DriverError::Unsupported(format!("unsupported in fixture mode: {what}")))
}

impl FixtureDriver {
    pub fn new() -> Self {
        Self::default()
    }
    fn views(&self) -> DResult<&Views> {
        self.views.as_ref().ok_or_else(|| DriverError::Failed("no fixture loaded".into()))
    }
}

impl AppDriver for FixtureDriver {
    fn prepare(&mut self, pre: &Preconditions) -> DResult<()> {
        match &pre.fixture {
            Some(name) => {
                self.views = Some(fixture(name).ok_or_else(|| DriverError::Failed(format!("unknown fixture {name}")))?);
                Ok(())
            }
            None => unsupported("a fresh identity needs the real state machine"),
        }
    }
    fn tap(&mut self, id: &str, _: &Args) -> DResult<()> {
        unsupported(&format!("tap {id}"))
    }
    fn type_text(&mut self, id: &str, _: &str) -> DResult<()> {
        unsupported(&format!("type into {id}"))
    }
    fn key(&mut self, name: &str) -> DResult<()> {
        unsupported(&format!("key {name}"))
    }
    fn wait_for(&mut self, id: &str, _timeout_ms: u64) -> DResult<()> {
        let v = self.views()?;
        if id.starts_with("screen.") {
            return if screen_id(v.ui.screen) == id {
                Ok(())
            } else {
                Err(DriverError::Failed(format!("{id} is not shown (route {})", route_name(v.ui.screen))))
            };
        }
        if id.starts_with("modal.") && open_modals(v).iter().any(|m| modal_id(*m) == id) {
            return Ok(());
        }
        unsupported(&format!("wait_for {id}"))
    }
    fn text_of(&mut self, id: &str) -> DResult<String> {
        unsupported(&format!("text of {id}"))
    }
    fn route(&mut self) -> DResult<String> {
        Ok(route_name(self.views()?.ui.screen).to_string())
    }
    fn open_modals(&mut self) -> DResult<Vec<String>> {
        let v = self.views()?;
        Ok(open_modals(v).iter().map(|m| modal_id(*m).trim_start_matches("modal.").to_string()).collect())
    }
    fn cb_lines(&mut self) -> DResult<Vec<String>> {
        unsupported("cb: lines (no app logic runs)")
    }
    fn screenshot(&mut self, name: &str) -> DResult<()> {
        self.views()?;
        self.screenshots.push(name.to_string());
        Ok(())
    }
    fn hook(&mut self, name: &str, args: &Args) -> DResult<()> {
        if name == "load_fixture" {
            let f = args.get("name").ok_or_else(|| DriverError::Failed("load_fixture needs name".into()))?;
            self.views = Some(fixture(f).ok_or_else(|| DriverError::Failed(format!("unknown fixture {f}")))?);
            return Ok(());
        }
        unsupported(&format!("hook {name}"))
    }
}
