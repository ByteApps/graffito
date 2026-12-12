//! View state of the Slint `Dice` global (generated layout, hand-maintained).

use crate::secret::{Secret};

/// View state of the Slint `Dice` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DiceView {
    /// `in`.
    pub dice_needed: i32,
    /// `in`.
    pub dice_hash2: Secret,
    /// `in`.
    pub dice_ready: bool,
    /// `in`.
    pub dice_warning: String,
}

impl Default for DiceView {
    fn default() -> Self {
        Self {
            dice_needed: 50,
            dice_hash2: Default::default(),
            dice_ready: false,
            dice_warning: Default::default(),
        }
    }
}
