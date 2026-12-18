//! View state of the Slint `FundingWalletScreen` global (generated layout, hand-maintained).

/// View state of the Slint `FundingWalletScreen` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FundingWalletScreenView {
    /// `in-out`.
    pub funding_descriptor: String,
    /// `in`.
    pub funding_feedback: String,
    /// `in`.
    pub funding_valid: bool,
    /// `in`. True while the wallet's first scan runs (Save is disabled).
    pub funding_busy: bool,
}

impl Default for FundingWalletScreenView {
    fn default() -> Self {
        Self {
            funding_descriptor: Default::default(),
            funding_feedback: Default::default(),
            funding_valid: Default::default(),
            funding_busy: Default::default(),
        }
    }
}
