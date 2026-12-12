//! View state of the Slint `PublicKeys` global (generated layout, hand-maintained).

use crate::items::*;

/// View state of the Slint `PublicKeys` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PublicKeysView {
    /// `in-out`.
    pub reveal_public_rows: Vec<RevealRow>,
}

impl Default for PublicKeysView {
    fn default() -> Self {
        Self {
            reveal_public_rows: Default::default(),
        }
    }
}
