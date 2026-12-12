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
    /// `in`. The three asked word numbers, 1-based and ascending ("Word 3",
    /// "Word 7", "Word 11"). Empty until the quiz screen is entered. Not
    /// secret: a position, never a word.
    pub quiz_positions: Vec<i32>,
    /// `in`. After a failed verify: which of `quiz_positions` were wrong
    /// (1-based, ascending). Never the expected words. Empty while untried
    /// and after a pass or a new quiz.
    pub quiz_wrong_positions: Vec<i32>,
}

impl Default for QuizView {
    fn default() -> Self {
        Self {
            quiz_prompt: Default::default(),
            quiz_answer: Default::default(),
            quiz_positions: Default::default(),
            quiz_wrong_positions: Default::default(),
        }
    }
}
