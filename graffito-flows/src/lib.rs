//! Flow specs F1-F14 as data, the `AppDriver` trait they run on, a runner,
//! and a headless driver over the shell's fixture mode.
//!
//! The source of truth is Rust (`defs.rs`); `graffito-shell/flows/*.json` is
//! generated from it (a drift test fails when they differ, `UPDATE_SNAPSHOTS=1`
//! regenerates) so Swift and Kotlin read plain JSON. Contract:
//! `docs/plans/native-ui-contracts.md`, "Contract 4".

pub mod defs;
pub mod driver;
pub mod model;
pub mod runner;
pub mod validate;

pub use driver::FixtureDriver;
pub use model::{Flow, Preconditions, Step};
pub use runner::{run_flow, AppDriver, DriverError, FlowReport, StepStatus};
