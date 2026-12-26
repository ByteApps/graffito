//! View state of the Slint `Compose` global (generated layout, hand-maintained).

use crate::secret::{Secret};
use crate::items::*;

/// View state of the Slint `Compose` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ComposeView {
    /// `in`.
    pub to_chips: Vec<ContactItem>,
    /// `in-out`.
    pub compose_text: String,
    /// `in-out`.
    pub compose_private: bool,
    /// `in-out`.
    pub rate_text: String,
    /// `in-out`.
    pub fee_tier: i32,
    /// `in`.
    pub cost_line: String,
    /// `in`.
    pub cost_size: String,
    /// `in`.
    pub cost_fee: String,
    /// `in`.
    pub cost_gift: String,
    /// `in`.
    pub cost_dust: String,
    /// `in`. Headline total including the gift(s) to recipients: fee (with
    /// any folded dust) + gift sats, e.g. "~917 sats". `ui.cost_total` stays
    /// fee + folded dust only. Empty whenever the cost card is hidden.
    pub cost_total_with_gift: String,
    /// `in`. Number of gift recipients priced in the card (0 when none).
    pub gift_recipient_count: i32,
    /// `in`.
    pub compose_sending: bool,
    /// `in-out`.
    pub gift_sats: String,
    /// `in-out`.
    pub gift_expanded: bool,
    /// `in-out`.
    pub compose_locktime_mode: String,
    /// `in-out`.
    pub compose_locktime_height: String,
    /// `in`.
    pub compose_locktime_effective: String,
    /// `in-out`.
    pub compose_locktime_expanded: bool,
    /// `in`.
    pub compose_locktime_warn: String,
    /// `in-out`.
    pub pq_expanded: bool,
    /// `in-out`.
    pub pq_passphrase_enabled: bool,
    /// `in-out`.
    pub pq_passphrase_text: Secret,
    /// `in`.
    pub pq_passphrase_verified: bool,
    /// `in`.
    pub pq_passphrase_strength_line: String,
    /// `in`.
    pub pq_passphrase_weak: bool,
    /// `in-out`.
    pub pq_mlkem_enabled: bool,
    /// `in`.
    pub pq_mlkem_available: bool,
    /// `in`.
    pub pq_mlkem_caption: String,
    /// `in`.
    pub pq_security_label: String,
    /// `in-out`.
    pub pq_pw_cost: String,
    /// `in`.
    pub pq_pw_cost_caption: String,
    /// `in`.
    pub pay_from_label: String,
    /// `in`.
    pub payfrom_source_label: String,
    /// `in`. What the current selection lacks for this note, "N" sats with thousands
    /// separators (no unit); "" when funds suffice or the shortfall is unknown.
    pub shortfall_sats: String,
    /// `in`. True while the draft is over the size ceiling AND a larger chunk size would fit it
    /// (mirrors `Modals.oversize-offer-bump`; the bump action is `ModalsAction::OversizeBump`).
    pub oversize_offer_bump: bool,
    /// `in`. How many characters too long the draft is at the current chunk size; "" when unknown.
    pub oversize_over_chars: String,
    /// `in-out`.
    pub sheet_kind: String,
    /// `in-out`.
    pub card_open: bool,
    /// `in-out`.
    pub promote_default: bool,
    /// `in`.
    pub ov_visibility: bool,
    /// `in`.
    pub ov_fee: bool,
    /// `in`.
    pub ov_gift: bool,
    /// `in`.
    pub ov_payfrom: bool,
    /// `in`.
    pub ov_change: bool,
    /// `in`.
    pub ov_passphrase: bool,
    /// `in`.
    pub ov_quantum: bool,
    /// `in`.
    pub has_overrides: bool,
    /// `in`.
    pub pill_visibility: String,
    /// `in`.
    pub pill_fee: String,
    /// `in`.
    pub pill_gift: String,
    /// `in`.
    pub pill_payfrom: String,
    /// `in`.
    pub pill_passphrase: String,
    /// `in`.
    pub pill_passphrase_on: bool,
    /// `in`.
    pub pill_quantum: String,
    /// `in`.
    pub pill_quantum_muted: bool,
    /// `in`.
    pub pill_quantum_tappable: bool,
    /// `in`.
    pub card_visibility_value: String,
    /// `in`.
    pub card_passphrase_value: String,
    /// `in`.
    pub card_quantum_value: String,
    /// `in`.
    pub card_quantum_muted: bool,
    /// `in`.
    pub card_fee_value: String,
    /// `in`.
    pub gift_error: String,
    /// `in`.
    pub gift_valid: bool,
    /// Native-only: the saved quantum key, for a private note to myself paid
    /// by the notebook. Any other note cannot use that key and has `None`.
    /// For a note to myself `pq_mlkem_available` is false exactly at `None`.
    pub pq_key_state: QuantumKeyState,
    /// Native-only: `ui.spend_enough` is false because the chosen coins cannot
    /// pay together, so more coins or more funds do not help: coins of two
    /// external wallets, or, in a watch-only wallet, coins outside the external
    /// wallet too, or a coin of the change chain, alone or with others. Unless
    /// the coins are refused too, false for too few coins, none, or ones that
    /// are gone, for an empty or too large note and for an invalid change
    /// address. Always false while `spend_enough` is true. `cost_line` can be
    /// empty while this is true.
    pub coins_refused: bool,
}

impl Default for ComposeView {
    fn default() -> Self {
        Self {
            to_chips: Default::default(),
            compose_text: Default::default(),
            compose_private: true,
            rate_text: Default::default(),
            fee_tier: 1,
            cost_line: Default::default(),
            cost_size: Default::default(),
            cost_fee: Default::default(),
            cost_gift: Default::default(),
            cost_dust: Default::default(),
            cost_total_with_gift: Default::default(),
            gift_recipient_count: Default::default(),
            compose_sending: Default::default(),
            gift_sats: Default::default(),
            gift_expanded: Default::default(),
            compose_locktime_mode: "tip".into(),
            compose_locktime_height: Default::default(),
            compose_locktime_effective: Default::default(),
            compose_locktime_expanded: Default::default(),
            compose_locktime_warn: Default::default(),
            pq_expanded: Default::default(),
            pq_passphrase_enabled: Default::default(),
            pq_passphrase_text: Default::default(),
            pq_passphrase_verified: Default::default(),
            pq_passphrase_strength_line: Default::default(),
            pq_passphrase_weak: Default::default(),
            pq_mlkem_enabled: Default::default(),
            pq_mlkem_available: Default::default(),
            pq_mlkem_caption: Default::default(),
            pq_security_label: Default::default(),
            pq_pw_cost: "strong".into(),
            pq_pw_cost_caption: Default::default(),
            pay_from_label: "Notebook".into(),
            payfrom_source_label: "Notebook".into(),
            shortfall_sats: Default::default(),
            oversize_offer_bump: false,
            oversize_over_chars: Default::default(),
            sheet_kind: Default::default(),
            card_open: false,
            promote_default: false,
            ov_visibility: false,
            ov_fee: false,
            ov_gift: false,
            ov_payfrom: false,
            ov_change: false,
            ov_passphrase: false,
            ov_quantum: false,
            has_overrides: false,
            pill_visibility: "Private".into(),
            pill_fee: "1 sat/vB".into(),
            pill_gift: "Gift 330".into(),
            pill_payfrom: "Notebook".into(),
            pill_passphrase: "Passphrase".into(),
            pill_passphrase_on: false,
            pill_quantum: "Quantum off".into(),
            pill_quantum_muted: false,
            pill_quantum_tappable: true,
            card_visibility_value: "Private".into(),
            card_passphrase_value: "None".into(),
            card_quantum_value: "None".into(),
            card_quantum_muted: false,
            card_fee_value: "normal · 1 sat/vB".into(),
            gift_error: Default::default(),
            gift_valid: true,
            pq_key_state: Default::default(),
            coins_refused: false,
        }
    }
}
