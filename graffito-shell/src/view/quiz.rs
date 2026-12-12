//! View state of the Slint `Quiz` global (generated layout, hand-maintained).

use crate::secret::{Secret};

/// View state of the Slint `Quiz` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct QuizView {
    /// `in`.
    pub quiz_prompt: String,
    /// `in-out`.
    pub quiz_answer: Secret,
}

impl Default for QuizView {
    fn default() -> Self {
        Self {
            quiz_prompt: Default::default(),
            quiz_answer: Default::default(),
        }
    }
}
