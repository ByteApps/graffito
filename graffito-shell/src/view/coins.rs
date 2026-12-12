//! View state of the Slint `Coins` global (generated layout, hand-maintained).

use crate::items::*;

/// View state of the Slint `Coins` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CoinsView {
    /// `in`.
    pub spending_coins_list: Vec<SpendingCoinItem>,
}

impl Default for CoinsView {
    fn default() -> Self {
        Self {
            spending_coins_list: Default::default(),
        }
    }
}
