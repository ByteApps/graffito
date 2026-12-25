//! View state of the Slint `Settings` global (generated layout, hand-maintained).

use crate::secret::{Secret};
use crate::qr::{QrMatrix};

/// View state of the Slint `Settings` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SettingsView {
    /// `in-out`.
    pub settings_compose_only: bool,
    /// `in-out`.
    pub settings_scroll_y: f32,
    /// `in`.
    pub spending_address: String,
    /// `in`.
    pub spending_qr: QrMatrix,
    /// `in`.
    pub settings_network: String,
    /// `in`.
    pub settings_identity: String,
    /// `in`.
    pub key_protection_degraded: bool,
    /// `in`.
    pub settings_hierarchical: bool,
    /// `in-out`.
    pub chunk_text: String,
    /// `in-out`.
    pub chunk_custom: bool,
    /// `in-out`.
    pub locktime_mode: String,
    /// `in-out`.
    pub locktime_text: String,
    /// `in-out`.
    pub locktime_effective: String,
    /// `in-out`.
    pub node_custom_text: String,
    /// `in-out`.
    pub node_address_dirty: bool,
    /// `in-out`.
    pub node_custom_dirty: bool,
    /// `in-out`.
    pub explorer_custom_dirty: bool,
    /// `in-out`.
    pub node_core_user: String,
    /// `in-out`.
    pub node_core_pass: Secret,
    /// `in-out`.
    pub node_core_save_creds: bool,
    /// `in`.
    pub node_health_text: String,
    /// `in`. A note about a working connection (no txindex, pruned,
    /// syncing, rescanning); empty when there is none. Shown as its own line
    /// under `node_health_text`. `node_health_warn` is true when this holds
    /// a real warning, as it was when the caveat was part of the text.
    pub node_health_caveat: String,
    /// `in`.
    pub explorer_options: Vec<String>,
    /// `in-out`.
    pub explorer_index: i32,
    /// `in-out`.
    pub explorer_custom_text: String,
    /// `in`.
    pub reveal_can_public: bool,
    /// `in`.
    pub coins_summary_settings: String,
    /// `in-out`.
    pub compose_default_visibility: String,
    /// `in-out`.
    pub compose_default_fee_tier: String,
    /// `in-out`.
    pub compose_default_fee_rate: String,
    /// `in-out`.
    pub compose_default_gift: String,
    /// `in`.
    pub compose_default_gift_error: String,
    /// `in-out`.
    pub compose_default_payfrom: String,
    /// `in-out`.
    pub compose_default_coins: String,
    /// `in-out`.
    pub compose_default_pq_mlkem: String,
    /// Native-only: the app-wide "Block screenshots" setting (config.json
    /// `"block_screenshots"`; with no saved choice, the front end's build
    /// default: on in a native Android release build, off elsewhere). While
    /// false no screen asks
    /// the platform to hide it from capture; while true the screens that hold
    /// secrets do. Shell-written; changed with
    /// `SettingsAction::SetBlockScreenshots`.
    pub block_screenshots: bool,
    /// Native-only: where the phone reports the saved wallet key is kept, as
    /// one ready sentence. Only on Android; empty with no key, for a
    /// watch-only wallet, for a level that was not reported, and while
    /// `key_protection_degraded` is true (the warning says it instead).
    pub key_storage_line: String,
    /// Native-only: the title of the `key_protection_degraded` card, in this
    /// platform's words. Empty while that is false.
    pub key_warning_title: String,
    /// Native-only: the card's text, with the same rule as the title.
    pub key_warning_body: String,
    /// Native-only: the app asks for the fingerprint or the phone's PIN before
    /// it reads the saved key when it opens. False where the front end did not
    /// say that it can ask (`AppConfig::can_ask_to_unlock`); show the switch
    /// only where it did. Shell-written; changed with
    /// `SettingsAction::SetAskToUnlock`.
    pub ask_to_unlock: bool,
}

impl Default for SettingsView {
    fn default() -> Self {
        Self {
            settings_compose_only: false,
            settings_scroll_y: 0.0,
            spending_address: Default::default(),
            spending_qr: Default::default(),
            settings_network: Default::default(),
            settings_identity: Default::default(),
            key_protection_degraded: Default::default(),
            settings_hierarchical: Default::default(),
            chunk_text: Default::default(),
            chunk_custom: Default::default(),
            locktime_mode: "tip".into(),
            locktime_text: Default::default(),
            locktime_effective: Default::default(),
            node_custom_text: Default::default(),
            node_address_dirty: false,
            node_custom_dirty: false,
            explorer_custom_dirty: false,
            node_core_user: Default::default(),
            node_core_pass: Default::default(),
            node_core_save_creds: Default::default(),
            node_health_text: Default::default(),
            node_health_caveat: Default::default(),
            explorer_options: Default::default(),
            explorer_index: Default::default(),
            explorer_custom_text: Default::default(),
            reveal_can_public: Default::default(),
            coins_summary_settings: Default::default(),
            compose_default_visibility: "private".into(),
            compose_default_fee_tier: "normal".into(),
            compose_default_fee_rate: Default::default(),
            compose_default_gift: "330".into(),
            compose_default_gift_error: Default::default(),
            compose_default_payfrom: "notebook".into(),
            compose_default_coins: "fewest".into(),
            compose_default_pq_mlkem: "on".into(),
            block_screenshots: false,
            key_storage_line: Default::default(),
            key_warning_title: Default::default(),
            key_warning_body: Default::default(),
            ask_to_unlock: false,
        }
    }
}
