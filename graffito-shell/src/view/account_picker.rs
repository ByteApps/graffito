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
}

impl Default for AccountPickerView {
    fn default() -> Self {
        Self {
            accounts: Default::default(),
            account_page: Default::default(),
            account_pick_mode: "switch".into(),
            nb_create_name: Default::default(),
        }
    }
}
