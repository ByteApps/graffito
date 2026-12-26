//! View state of the Slint `QuantumKeys` global (generated layout, hand-maintained).

use crate::items::{QuantumKeyState, QuantumMessageKind};
use crate::secret::{Secret};
use crate::qr::{QrMatrix};

/// View state of the Slint `QuantumKeys` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct QuantumKeysView {
    /// `in`.
    pub pq_key_level: String,
    /// `in`.
    pub pq_key_fingerprint: String,
    /// `in`.
    pub pq_desc_512: String,
    /// `in`.
    pub pq_desc_768: String,
    /// `in`.
    pub pq_desc_1024: String,
    /// `in-out`.
    pub pq_import_text: Secret,
    /// `in`.
    pub pq_import_error: String,
    /// `in-out`.
    pub pq_gen_extra: Secret,
    /// `in`.
    pub pq_imported_public_qr: QrMatrix,
    /// Native-only: the saved quantum key as the read that opened the screen
    /// left it. `None` after a removal too, `Saved` once it left memory in the
    /// background (Export reads it again).
    pub pq_key_state: QuantumKeyState,
    /// Native-only: what `pq_import_error` is. `Failure` while that is empty.
    pub pq_import_error_kind: QuantumMessageKind,
}

impl Default for QuantumKeysView {
    fn default() -> Self {
        Self {
            pq_key_level: "768".into(),
            pq_key_fingerprint: Default::default(),
            pq_desc_512: Default::default(),
            pq_desc_768: Default::default(),
            pq_desc_1024: Default::default(),
            pq_import_text: Default::default(),
            pq_import_error: Default::default(),
            pq_gen_extra: Default::default(),
            pq_imported_public_qr: Default::default(),
            pq_key_state: Default::default(),
            pq_import_error_kind: Default::default(),
        }
    }
}
