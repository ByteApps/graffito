//! View state of the Slint `FundingWalletScreen` global (generated layout, hand-maintained).

/// View state of the Slint `FundingWalletScreen` global.
#[derive(Clone, Debug, PartialEq)]
pub struct FundingWalletScreenView {
    /// `in-out`.
    pub funding_descriptor: String,
    /// `in`.
    pub funding_feedback: String,
    /// `in`.
    pub funding_valid: bool,
}

impl Default for FundingWalletScreenView {
    fn default() -> Self {
        Self {
            funding_descriptor: Default::default(),
            funding_feedback: Default::default(),
            funding_valid: Default::default(),
        }
    }
}
