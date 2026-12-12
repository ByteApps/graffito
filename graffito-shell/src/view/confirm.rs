//! View state of the Slint `Confirm` global (generated layout, hand-maintained).

use crate::items::*;

/// View state of the Slint `Confirm` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConfirmView {
    /// `in`.
    pub confirm_inputs: Vec<PsbtRow>,
    /// `in`.
    pub confirm_outputs: Vec<PsbtRow>,
    /// `in`.
    pub confirm_note: String,
    /// `in`.
    pub confirm_fee_line: String,
    /// `in`.
    pub confirm_locktime_line: String,
    /// `in`.
    pub confirm_txid: String,
    /// `in`.
    pub confirm_context: String,
    /// `in-out`.
    pub wallet_tx_busy: bool,
}

impl Default for ConfirmView {
    fn default() -> Self {
        Self {
            confirm_inputs: Default::default(),
            confirm_outputs: Default::default(),
            confirm_note: Default::default(),
            confirm_fee_line: Default::default(),
            confirm_locktime_line: Default::default(),
            confirm_txid: Default::default(),
            confirm_context: Default::default(),
            wallet_tx_busy: Default::default(),
        }
    }
}
