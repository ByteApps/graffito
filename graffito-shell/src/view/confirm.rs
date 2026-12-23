//! View state of the Slint `Confirm` global (generated layout, hand-maintained).

use crate::items::*;
use crate::secret::Secret;

/// View state of the Slint `Confirm` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ConfirmView {
    /// `in`.
    pub confirm_inputs: Vec<PsbtRow>,
    /// `in`.
    pub confirm_outputs: Vec<PsbtRow>,
    /// `in`.
    pub confirm_note: String,
    /// `in`.
    pub confirm_fee_line: String,
    /// `in`.
    pub confirm_locktime_line: String,
    /// `in`.
    pub confirm_txid: String,
    /// `in`.
    pub confirm_context: String,
    /// `in`. The note's body is encrypted (decoded from the signed tx's
    /// OP_RETURN header, not from `confirm_note`). False for non-notes.
    pub confirm_private: bool,
    /// `in`. The tx pays a directed-note recipient other than the user.
    pub confirm_directed: bool,
    /// `in`. Active network name: "mainnet", "testnet4", "signet", "regtest".
    pub confirm_network: String,
    /// `in`. Contact name of a single directed recipient; empty when the
    /// recipient is unnamed, there are several, or the tx is not directed.
    pub confirm_recipient_name: String,
    /// `in`. Total leaving the user's wallets (fee + gifts + any payment to
    /// others), thousands-separated sats, e.g. "690"; empty when an input
    /// amount is unknown or the known ones do not add up (no fee either
    /// then). Decoded from the signed bytes.
    pub confirm_total_sats: String,
    /// `in`. The text the user typed for the PRIVATE note this tx carries
    /// encrypted, shown on Review under "Your note (encrypted on-chain)".
    /// Filled ONLY for a tx this session's own compose built and signed in
    /// the same call that sealed this exact text (the `PendingPayload`
    /// carries both), and only while that tx is the one under review: empty
    /// for a public note, a non-note tx, an externally-signed PSBT, a
    /// rebroadcast/bump, and cleared on cancel, on Publish and on leaving
    /// the screen. A note with no ML-KEM or passphrase layer is also
    /// re-opened from the signed bytes with this device's key, and shows
    /// nothing unless that yields exactly this text. Never logged; zeroized
    /// on drop.
    pub confirm_note_plaintext: Secret,
    /// `in`. One truthful line on who can read the note, from the signed
    /// header's flags (byte truth): e.g. "Only you and “Bob” can read it."
    /// or, with the ML-KEM layer, "Only “Bob” can read it. You can't
    /// decrypt it from the chain after sending." A contact name is always in
    /// curly quotes. Empty for a non-note tx.
    pub confirm_readers: String,
    /// `in-out`.
    pub wallet_tx_busy: bool,
    /// Native-only (no Slint twin). What the note under review gives its
    /// recipient(s), summed over every recipient output, thousands-separated
    /// sats, e.g. "330". Decoded from the signed bytes, never from what was
    /// typed. Empty when the tx is not a note (a sweep's destination is not a
    /// gift) or pays no recipient.
    pub confirm_gift_sats: String,
    /// Native-only (no Slint twin). Sats this tx pays to addresses that are
    /// neither the user's nor a labelled recipient, thousands-separated;
    /// empty when none. For a note with a known total, fee + gift + this
    /// always equals `confirm_total_sats`.
    pub confirm_other_sats: String,
}

impl Default for ConfirmView {
    fn default() -> Self {
        Self {
            confirm_inputs: Default::default(),
            confirm_outputs: Default::default(),
            confirm_note: Default::default(),
            confirm_fee_line: Default::default(),
            confirm_locktime_line: Default::default(),
            confirm_txid: Default::default(),
            confirm_context: Default::default(),
            confirm_private: Default::default(),
            confirm_directed: Default::default(),
            confirm_network: Default::default(),
            confirm_recipient_name: Default::default(),
            confirm_total_sats: Default::default(),
            confirm_note_plaintext: Default::default(),
            confirm_readers: Default::default(),
            wallet_tx_busy: Default::default(),
            confirm_gift_sats: Default::default(),
            confirm_other_sats: Default::default(),
        }
    }
}
