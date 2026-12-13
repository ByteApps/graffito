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
    // ---- read-path additions (2026-12-13): structured twins of
    // `note_detail`, filled from the note record. Slint ignores them.
    pub note_status: NoteStatus,
    pub note_is_own: bool,
    pub note_is_private: bool,
    pub note_is_locked: bool,
    pub note_is_directed: bool,
    /// Block height, 0 when unconfirmed.
    pub note_height: i32,
    /// Unix seconds, same rule as `NoteItem.time_unix`.
    pub note_time_unix: i64,
    /// The full note text only (no meta lines); empty when locked or not decryptable.
    pub note_body: String,
    pub note_sender: NoteParty,
    /// Every recipient of a directed note (own or received), in output order.
    pub note_recipients: Vec<NoteParty>,
    /// True only when "Speed up" would be accepted.
    pub note_bumpable: bool,
    /// True only when "Send again" (rebroadcast of the stored tx) is possible.
    pub note_can_resend: bool,
    /// Typed twin of `note_sender` (see `SenderKind`).
    pub note_sender_kind: SenderKind,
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
            note_status: Default::default(),
            note_is_own: Default::default(),
            note_is_private: Default::default(),
            note_is_locked: Default::default(),
            note_is_directed: Default::default(),
            note_height: Default::default(),
            note_time_unix: Default::default(),
            note_body: Default::default(),
            note_sender: Default::default(),
            note_recipients: Default::default(),
            note_bumpable: Default::default(),
            note_can_resend: Default::default(),
            note_sender_kind: Default::default(),
        }
    }
}
