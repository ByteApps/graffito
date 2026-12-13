//! View state of the Slint `AccountPicker` global (generated layout, hand-maintained).

use crate::items::*;

/// View state of the Slint `AccountPicker` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AccountPickerView {
    /// `in`.
    pub accounts: Vec<AccountItem>,
    /// `in-out`.
    pub account_page: i32,
    /// `in-out`.
    pub account_pick_mode: String,
    /// `in-out`.
    pub nb_create_name: String,
    /// `in`. True while another page of rows can still be appended.
    pub accounts_can_load_more: bool,
    /// `in`. True for one published step while "Show more accounts" derives
    /// the next page.
    pub accounts_loading: bool,
}

impl Default for AccountPickerView {
    fn default() -> Self {
        Self {
            accounts: Default::default(),
            account_page: Default::default(),
            account_pick_mode: "switch".into(),
            nb_create_name: Default::default(),
            accounts_can_load_more: Default::default(),
            accounts_loading: Default::default(),
        }
    }
}
