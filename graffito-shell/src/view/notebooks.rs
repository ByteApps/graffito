//! View state of the Slint `Notebooks` global (generated layout, hand-maintained).

use crate::items::*;

/// View state of the Slint `Notebooks` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NotebooksView {
    /// `in-out`.
    pub archived_notebooks: Vec<NotebookItem>,
    /// `in-out`.
    pub show_archived: bool,
    /// `in-out`.
    pub archived_toggle_label: String,
    /// `in-out`.
    pub can_create_notebook: bool,
}

impl Default for NotebooksView {
    fn default() -> Self {
        Self {
            archived_notebooks: Default::default(),
            show_archived: Default::default(),
            archived_toggle_label: Default::default(),
            can_create_notebook: Default::default(),
        }
    }
}
