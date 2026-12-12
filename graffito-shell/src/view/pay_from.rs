//! View state of the Slint `PayFrom` global (generated layout, hand-maintained).

use crate::items::*;

/// View state of the Slint `PayFrom` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PayFromView {
    /// `in-out`.
    pub coin_strategy: i32,
    /// `in`.
    pub spending_summary: String,
    /// `in`.
    pub funding_notebook_balance: String,
    /// `in-out`.
    pub nb_expanded: bool,
    /// `in-out`.
    pub sp_expanded: bool,
    /// `in`.
    pub nb_panel_coins: Vec<SpendCoin>,
    /// `in`.
    pub nb_panel_title: String,
    /// `in`.
    pub sp_panel_coins: Vec<SpendCoin>,
    /// `in`.
    pub sp_panel_title: String,
    /// `in`.
    pub payfrom_required_line: String,
}

impl Default for PayFromView {
    fn default() -> Self {
        Self {
            coin_strategy: Default::default(),
            spending_summary: Default::default(),
            funding_notebook_balance: Default::default(),
            nb_expanded: Default::default(),
            sp_expanded: Default::default(),
            nb_panel_coins: Default::default(),
            nb_panel_title: Default::default(),
            sp_panel_coins: Default::default(),
            sp_panel_title: Default::default(),
            payfrom_required_line: Default::default(),
        }
    }
}
