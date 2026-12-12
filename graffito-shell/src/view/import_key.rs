//! View state of the Slint `ImportKey` global (generated layout, hand-maintained).

use crate::items::ImportFeedbackKind;
use crate::secret::{Secret};

/// View state of the Slint `ImportKey` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ImportKeyView {
    /// `in-out`.
    pub import_text: Secret,
    /// `in`.
    pub import_feedback: String,
    /// `in`.
    pub import_feedback_ok: bool,
    /// `in`.
    pub import_suggestions: Secret,
    /// `in`. True when the text parses as importable key material, so an
    /// Import button may be enabled. False when empty or invalid.
    pub import_ready: bool,
    /// `in`. Structured twin of `import_feedback`: empty, valid with a human
    /// label, or invalid with the message.
    pub import_feedback_kind: ImportFeedbackKind,
}

impl Default for ImportKeyView {
    fn default() -> Self {
        Self {
            import_text: Default::default(),
            import_feedback: Default::default(),
            import_feedback_ok: Default::default(),
            import_suggestions: Default::default(),
            import_ready: Default::default(),
            import_feedback_kind: Default::default(),
        }
    }
}
