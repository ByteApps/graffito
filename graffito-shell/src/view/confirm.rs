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
    /// `in`. The note's body is encrypted (decoded from the signed tx's
    /// OP_RETURN header, not from `confirm_note`). False for non-notes.
    pub confirm_private: bool,
    /// `in`. The tx pays a directed-note recipient other than the user.
    pub confirm_directed: bool,
    /// `in`. Active network name: "mainnet", "testnet4", "signet", "regtest".
    pub confirm_network: String,
    /// `in`. Contact name of a single directed recipient; empty when the
    /// recipient is unnamed, there are several, or the tx is not directed.
    pub confirm_recipient_name: String,
    /// `in`. Total leaving the user's wallets (fee + gifts + any payment to
    /// others), thousands-separated sats, e.g. "690"; empty when an input
    /// amount is unknown. Decoded from the signed bytes.
    pub confirm_total_sats: String,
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
            confirm_private: Default::default(),
            confirm_directed: Default::default(),
            confirm_network: Default::default(),
            confirm_recipient_name: Default::default(),
            confirm_total_sats: Default::default(),
            wallet_tx_busy: Default::default(),
        }
    }
}
