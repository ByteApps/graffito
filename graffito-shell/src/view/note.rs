//! View state of the Slint `Note` global (generated layout, hand-maintained).

use crate::secret::{Secret};
use crate::items::*;

/// View state of the Slint `Note` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NoteView {
    /// `in`.
    pub note_detail: String,
    /// `in`.
    pub note_web_url: String,
    /// `in`.
    pub note_pending: bool,
    /// `in`.
    pub note_txid: String,
    /// `in`.
    pub note_reply_address: String,
    /// `in`.
    pub note_reply_set: Vec<ContactItem>,
    /// `in`.
    pub note_unlock_needs_password: bool,
    /// `in-out`.
    pub note_unlock_passphrase: Secret,
    /// `in`.
    pub note_unlock_busy: bool,
}

impl Default for NoteView {
    fn default() -> Self {
        Self {
            note_detail: Default::default(),
            note_web_url: Default::default(),
            note_pending: Default::default(),
            note_txid: Default::default(),
            note_reply_address: Default::default(),
            note_reply_set: Default::default(),
            note_unlock_needs_password: Default::default(),
            note_unlock_passphrase: Default::default(),
            note_unlock_busy: Default::default(),
        }
    }
}
