//! View state of the Slint `Dice` global (generated layout, hand-maintained).

use crate::items::{DiceMode, DiceWarningKind};
use crate::secret::{Secret};

/// View state of the Slint `Dice` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct DiceView {
    /// `in`. The fewest rolls a key needs: 0 while the mode is `Mixed`.
    pub dice_needed: i32,
    /// `in`. Second half of the fingerprint of the rolls (the first is
    /// `UiView::dice_hash`). Both are empty while the mode is `Mixed`.
    pub dice_hash2: Secret,
    /// `in`. A key can be made now. Always true while the mode is `Mixed`.
    pub dice_ready: bool,
    /// `in`. The one warning to show, or empty.
    pub dice_warning: String,
    /// `in`. What the key is made of. Native-only, like the three below.
    pub dice_mode: DiceMode,
    /// `in`. The rolls at which the dice alone would be enough for this many
    /// words (99 for 24), in both modes: the "of 99" of the count.
    pub dice_goal: i32,
    /// `in`. How many rolls are still missing before a key can be made: 0
    /// while `dice_ready`.
    pub dice_missing: i32,
    /// `in`. What `dice_warning` is about.
    pub dice_warning_kind: DiceWarningKind,
}

impl Default for DiceView {
    fn default() -> Self {
        Self {
            dice_needed: 50,
            dice_hash2: Default::default(),
            dice_ready: false,
            dice_warning: Default::default(),
            dice_mode: DiceMode::DiceOnly,
            dice_goal: 50,
            dice_missing: 50,
            dice_warning_kind: DiceWarningKind::None,
        }
    }
}
