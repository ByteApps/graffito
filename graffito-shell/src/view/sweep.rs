//! View state of the Slint `Sweep` global (generated layout, hand-maintained).

use crate::items::*;

/// View state of the Slint `Sweep` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SweepView {
    /// `in`.
    pub funding_summary: String,
    /// `in`.
    pub sweep_to_label: String,
    /// `in-out`.
    pub sweep_tier: i32,
    /// `in-out`.
    pub sweep_rate_text: String,
    /// `in`.
    pub sweep_cost_line: String,
    /// `in`.
    pub sweep_inputs_title: String,
    /// `in-out`.
    pub sweep_inputs_expanded: bool,
    /// `in`.
    pub sweep_coins: Vec<SpendCoin>,
    /// `in-out`.
    pub sweep_fund_external: bool,
    /// `in-out`.
    pub sweep_locktime_mode: String,
    /// `in-out`.
    pub sweep_locktime_height: String,
    /// `in`.
    pub sweep_locktime_effective: String,
    /// `in-out`.
    pub sweep_locktime_expanded: bool,
    /// `in`.
    pub sweep_locktime_warn: String,
    /// `in-out`.
    pub sweep_dest_note: String,
}

impl Default for SweepView {
    fn default() -> Self {
        Self {
            funding_summary: Default::default(),
            sweep_to_label: Default::default(),
            sweep_tier: 1,
            sweep_rate_text: "1".into(),
            sweep_cost_line: Default::default(),
            sweep_inputs_title: Default::default(),
            sweep_inputs_expanded: Default::default(),
            sweep_coins: Default::default(),
            sweep_fund_external: Default::default(),
            sweep_locktime_mode: "tip".into(),
            sweep_locktime_height: Default::default(),
            sweep_locktime_effective: Default::default(),
            sweep_locktime_expanded: Default::default(),
            sweep_locktime_warn: Default::default(),
            sweep_dest_note: Default::default(),
        }
    }
}
