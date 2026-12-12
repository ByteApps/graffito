//! View state of the Slint `Change` global (generated layout, hand-maintained).

/// View state of the Slint `Change` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ChangeView {
    /// `in`.
    pub change_error: String,
    /// `in`.
    pub change_default_choice: String,
    /// `in`.
    pub change_default_reason: String,
    /// `in`.
    pub change_notebook_line: String,
    /// `in`.
    pub change_spending_line: String,
}

impl Default for ChangeView {
    fn default() -> Self {
        Self {
            change_error: Default::default(),
            change_default_choice: Default::default(),
            change_default_reason: Default::default(),
            change_notebook_line: Default::default(),
            change_spending_line: Default::default(),
        }
    }
}
