//! View state of the Slint `ImportKey` global (generated layout, hand-maintained).

use crate::items::ImportFeedbackKind;
use crate::secret::{Secret, SecretList};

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
    /// `in`. The Slint app's display line for the autocomplete words
    /// (`"… a · b"`). Native clients render `import_suggestion_words` instead.
    pub import_suggestions: Secret,
    /// `in`. True when the text parses as importable key material, so an
    /// Import button may be enabled. False when empty or invalid.
    pub import_ready: bool,
    /// `in`. Structured twin of `import_feedback`: empty, valid with a human
    /// label, or invalid with the message.
    pub import_feedback_kind: ImportFeedbackKind,
    /// `in`. A one-line failure that leaves the text in the field unchanged
    /// (clipboard empty, file unreadable). Shown on the import screen next to
    /// the feedback; never touches `import_ready` or `import_feedback_kind`.
    /// Cleared on the next edit, a successful paste or file read, and when the
    /// screen is left.
    pub import_notice: String,
    /// `in`. The autocomplete words for the last typed token, one BIP-39
    /// English word per element (lowercase letters only, at most six, no
    /// separators); empty when there is nothing to suggest. Secret-typed
    /// because they reveal the user's partial word. One chip per element.
    pub import_suggestion_words: SecretList,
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
            import_notice: Default::default(),
            import_suggestion_words: Default::default(),
        }
    }
}
