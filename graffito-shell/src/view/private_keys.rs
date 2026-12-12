//! View state of the Slint `PrivateKeys` global (generated layout, hand-maintained).

use crate::secret::{Secret, SecretList};
use crate::qr::{SecretQrMatrix};
use crate::items::*;

/// View state of the Slint `PrivateKeys` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PrivateKeysView {
    /// `in`.
    pub reveal_has_recovery: bool,
    /// `in`.
    pub reveal_has_xprv: bool,
    /// `in`.
    pub reveal_has_hex: bool,
    /// `in`.
    pub reveal_has_wif: bool,
    /// `in`.
    pub reveal_private_value: Secret,
    /// `in`.
    pub reveal_private_qr: SecretQrMatrix,
    /// `in`.
    pub reveal_words_col1: Secret,
    /// `in`.
    pub reveal_words_col2: Secret,
    /// `in`.
    pub reveal_word_list: SecretList,
    /// `in-out`.
    pub reveal_show_seedqr: bool,
    /// `in`.
    pub reveal_seedqr_image: SecretQrMatrix,
    /// `in`.
    pub reveal_nb_rows: Vec<NbPickRow>,
    /// `in-out`.
    pub reveal_nb_index: i32,
}

impl Default for PrivateKeysView {
    fn default() -> Self {
        Self {
            reveal_has_recovery: Default::default(),
            reveal_has_xprv: Default::default(),
            reveal_has_hex: Default::default(),
            reveal_has_wif: Default::default(),
            reveal_private_value: Default::default(),
            reveal_private_qr: Default::default(),
            reveal_words_col1: Default::default(),
            reveal_words_col2: Default::default(),
            reveal_word_list: Default::default(),
            reveal_show_seedqr: Default::default(),
            reveal_seedqr_image: Default::default(),
            reveal_nb_rows: Default::default(),
            reveal_nb_index: Default::default(),
        }
    }
}
