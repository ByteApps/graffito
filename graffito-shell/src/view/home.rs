//! View state of the Slint `Home` global (generated layout, hand-maintained).

use crate::qr::{QrMatrix};

/// View state of the Slint `Home` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct HomeView {
    /// `in`.
    pub address_qr: QrMatrix,
    /// `in`.
    pub balance_line: String,
    /// `in-out`.
    pub notebook_title: String,
    /// `in-out`.
    pub filter_expanded: bool,
    /// `in-out`.
    pub hidden_senders_label: String,
    /// `in`.
    pub notes_total: i32,
    /// `in`.
    pub notes_more: i32,
}

impl Default for HomeView {
    fn default() -> Self {
        Self {
            address_qr: Default::default(),
            balance_line: Default::default(),
            notebook_title: "Graffito".into(),
            filter_expanded: Default::default(),
            hidden_senders_label: Default::default(),
            notes_total: Default::default(),
            notes_more: Default::default(),
        }
    }
}
