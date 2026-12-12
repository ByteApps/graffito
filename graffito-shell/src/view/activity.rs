//! View state of the Slint `Activity` global (generated layout, hand-maintained).

/// View state of the Slint `Activity` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ActivityView {
    /// `in`.
    pub activity_summary: String,
}

impl Default for ActivityView {
    fn default() -> Self {
        Self {
            activity_summary: Default::default(),
        }
    }
}
