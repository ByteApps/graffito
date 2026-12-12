//! View state of the Slint `ExportPsbt` global (generated layout, hand-maintained).

use crate::qr::{QrMatrix};

/// View state of the Slint `ExportPsbt` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ExportPsbtView {
    /// `in`.
    pub psbt_qr: QrMatrix,
    /// `in`.
    pub psbt_frame_label: String,
    /// `in`.
    pub psbt_cost_line: String,
}

impl Default for ExportPsbtView {
    fn default() -> Self {
        Self {
            psbt_qr: Default::default(),
            psbt_frame_label: Default::default(),
            psbt_cost_line: Default::default(),
        }
    }
}
