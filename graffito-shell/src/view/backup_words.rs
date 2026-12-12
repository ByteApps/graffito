//! View state of the Slint `BackupWords` global (generated layout, hand-maintained).

use crate::secret::{Secret};

/// View state of the Slint `BackupWords` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct BackupWordsView {
    /// `in-out`.
    pub advanced_expanded: bool,
    /// `in-out`.
    pub entropy_salt: Secret,
    /// `in-out`.
    pub seed_from_dice: bool,
}

impl Default for BackupWordsView {
    fn default() -> Self {
        Self {
            advanced_expanded: false,
            entropy_salt: Default::default(),
            seed_from_dice: false,
        }
    }
}
