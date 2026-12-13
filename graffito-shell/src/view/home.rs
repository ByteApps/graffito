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
    /// Native-only (2026-12-13): true while `HomeAction::ShowOnlySenders` is
    /// in force, so a sender first seen later stays hidden. Kept in memory
    /// per notebook for the session (not persisted).
    pub filter_only_mode: bool,
    /// Native-only: counts successful note publishes (compose broadcast
    /// accepted), starting at 0 and never decreasing in a session. A client
    /// shows its "Note published" notice once per increment.
    pub published_seq: u64,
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
            filter_only_mode: Default::default(),
            published_seq: Default::default(),
        }
    }
}
