//! Plain-Rust mirrors of the Slint model-element structs in `ui/types.slint`
//! that the globals use. Field names are the snake_case of
//! the Slint names.

/// Mirror of Slint `NoteItem`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NoteItem {
    pub id: String,
    pub title: String,
    pub meta: String,
    pub badge: String,
    pub web_url: String,
    pub private: bool,
    pub locked: bool,
    // ---- read-path additions (2026-12-13), filled by the shell from the
    // note record, never parsed from `title` / `meta`. Slint ignores them.
    /// Contact name of the sender; empty for an own note and for a sender
    /// that is not a saved contact. ("You" is the client's to show.)
    pub sender_label: String,
    /// Full address of the sender: the counterparty of a received note, the
    /// notebook's own address for an own note, empty when unknown.
    pub sender_address: String,
    /// Unix seconds: block time when confirmed (falls back to the local
    /// compose time), compose time for an own unconfirmed note, 0 when
    /// unknown (a received unconfirmed note carries no time).
    pub time_unix: i64,
    /// Block height, 0 when unconfirmed.
    pub height: i32,
    pub status: NoteStatus,
    pub is_own: bool,
    // Named `*_note` because Kotlin's `isPrivate`/`isLocked` accessors clash
    // with the existing `private`/`locked` ones on the JVM.
    pub is_private_note: bool,
    pub is_locked_note: bool,
    pub is_directed: bool,
    /// A one-line preview of the note text: whitespace runs (line breaks
    /// included) collapse to one space and the result is cut at 280
    /// characters (at a character boundary). Empty when locked or not
    /// decryptable. The full text is `title` (as for Slint) and `NoteView.note_body`.
    pub body_preview: String,
    /// The exact key the sender filter uses for this row (`SenderItem.key`,
    /// the argument of `HomeAction::ShowOnlySenders` / `ToggleSender`): the
    /// sender address of a received note, "unknown" when it has none, the
    /// notebook's own address for an own note.
    pub sender_key: String,
    /// Who the sender is, without string matching.
    pub sender_kind: SenderKind,
}

/// Who a note's sender is (`NoteItem.sender_kind`, `NoteView.note_sender_kind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SenderKind {
    /// An own note: the open notebook wrote it (clients show "You").
    #[default]
    Own,
    /// Another notebook or account of the same key ("My notebook"):
    /// `sender_label` is the sender sheet's "Self · <notebook>" label.
    SelfOther,
    /// A saved contact: `sender_label` is its name.
    Contact,
    /// A known address that is not a saved contact (`sender_label` empty).
    Address,
    /// The record has no sender.
    Unknown,
}

/// Lifecycle of a note record (`NoteItem.status`, `NoteView.note_status`,
/// `ActivityItem.status_kind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NoteStatus {
    /// Signed or broadcast, not in a block yet (own or received).
    #[default]
    Pending,
    /// In a block.
    Confirmed,
    /// A pending note whose inputs were spent elsewhere: it will never confirm.
    Orphaned,
    /// A pending note the mempool lost (its inputs are still unspent): it
    /// can be re-sent or sped up.
    Dropped,
}

/// What an activity row is (`ActivityItem.activity_kind`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ActivityKind {
    /// An own note that is not directed.
    #[default]
    NotePublished,
    /// An own directed note.
    NoteSent,
    /// A received note.
    NoteReceived,
    Sweep,
    Consolidate,
}

/// A person or address on a note.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NoteParty {
    /// Contact name, empty when not a saved contact.
    pub label: String,
    /// Full address, empty when unknown.
    pub address: String,
}

/// What the QR zoom shows (`UiAction::OpenQrZoom`).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum QrZoomTarget {
    /// The notebook's receive address.
    ReceiveAddress,
    /// The public-keys row at this index (`PublicKeysView.reveal_public_rows`).
    PublicKeyRow(i32),
}

/// Mirror of Slint `NotebookItem`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NotebookItem {
    pub index: i32,
    pub name: String,
    pub snippet: String,
    pub meta: String,
    pub unread: String,
    pub active: bool,
}

/// Mirror of Slint `SenderItem`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SenderItem {
    pub key: String,
    pub label: String,
    pub sub: String,
    pub excluded: bool,
}

/// Mirror of Slint `ContactItem`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ContactItem {
    pub address: String,
    pub name: String,
    pub synced: bool,
    pub sync_status: i32,
    pub pq: bool,
}

/// Mirror of Slint `CoinItem`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct CoinItem {
    pub outpoint: String,
    pub value: String,
    pub status: String,
    pub notebook: String,
}

/// Mirror of Slint `SpendCoin`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SpendCoin {
    pub outpoint: String,
    pub value: String,
    pub confirmed: bool,
    pub selected: bool,
    pub txid_short: String,
    pub explorer: String,
    pub tag: String,
}

/// Mirror of Slint `FundingWalletRow`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct FundingWalletRow {
    pub id: String,
    pub label: String,
    pub meta: String,
    pub active: bool,
    pub change_addr: String,
    pub coins: Vec<SpendCoin>,
    pub coin_title: String,
    pub expanded: bool,
    /// A scan of this wallet runs off the shell thread (its header and ↻ are disabled).
    pub busy: bool,
}

/// Mirror of Slint `ActivityItem`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ActivityItem {
    pub ref_id: String,
    pub is_note: bool,
    pub kind: String,
    pub title: String,
    pub txid: String,
    pub fee_line: String,
    pub status: String,
    pub explorer: String,
    pub pending: bool,
    pub replaced: String,
    pub notebook: String,
    pub funded: String,
    pub busy: bool,
    pub bumpable: bool,
    // ---- read-path additions (2026-12-13); Slint ignores them.
    /// Signed sats from the wallet's point of view, fee included: negative
    /// for what leaves the wallet, 0 when unknown. See the contract doc for
    /// which kinds are known.
    pub amount_sats: i64,
    /// Fee of the transaction in sats, 0 when unknown.
    pub fee_sats: i64,
    /// Typed twin of `kind`.
    pub activity_kind: ActivityKind,
    /// Unix seconds, 0 when unknown (same rule as `NoteItem.time_unix`).
    pub time_unix: i64,
    /// Typed twin of `status` (`Dropped` for the "dropped" string).
    pub status_kind: NoteStatus,
    /// Same text as `notebook`, named for the new screens.
    pub notebook_label: String,
}

/// Mirror of Slint `RevealRow`. `qr` is the row's public QR code.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct RevealRow {
    pub label: String,
    pub value: String,
    pub qr: crate::qr::QrMatrix,
    pub expanded: bool,
}

/// Mirror of Slint `NbPickRow`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbPickRow {
    pub index: i32,
    pub name: String,
    pub addr: String,
}

/// Mirror of Slint `AccountItem`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct AccountItem {
    pub index: i32,
    pub address: String,
    pub active: bool,
    pub pill: String,
    pub balance: String,
}

/// Mirror of Slint `SpendingCoinItem`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct SpendingCoinItem {
    pub address: String,
    pub value: String,
    pub status: String,
}

/// Mirror of Slint `PsbtRow`.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct PsbtRow {
    pub title: String,
    pub subtitle: String,
    pub amount: String,
    pub kind: String,
    pub detail: String,
    /// The untruncated address for recipient/self/change/other output rows
    /// (and inputs whose address is known); empty for outpoint-only input
    /// rows and the OP_RETURN row. `title` is unchanged.
    pub address_full: String,
}

/// What is known about the saved quantum key (`ComposeView.pq_key_state`,
/// `QuantumKeysView.pq_key_state`), the typed twin of the texts there. It says
/// nothing about the key itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum QuantumKeyState {
    /// Known to be absent; the default of a view that has not been painted.
    #[default]
    None,
    /// Not known yet: a question to the key store is out, or will be asked for
    /// this note.
    Checking,
    /// It is there and not in memory: read at Sign.
    Saved,
    /// In memory.
    Ready,
    /// Asked, without an answer that can be trusted. Asked again at Sign.
    Unread,
    /// It is there and can never be opened again.
    Lost,
}

/// What a key from the dice screen is made of (`DiceView::dice_mode`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum DiceMode {
    /// The rolls alone: at least `dice_needed` of them, and the result can be
    /// checked by hand. The default, so a client that never asks for the other
    /// mode shows texts that are true.
    #[default]
    DiceOnly,
    /// The device's randomness with the rolls mixed in: any number of rolls,
    /// none included.
    Mixed,
}

/// What `DiceView::dice_warning` is about, its typed twin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum DiceWarningKind {
    /// Nothing to say, and always so while the mode is `Mixed`.
    #[default]
    None,
    /// One number makes up more than 30% of the rolls.
    OneNumber,
    /// The rolls hold a repeat or a run.
    Pattern,
}

/// The question an import waits for (`UiView::import_question`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ImportQuestion {
    /// None is open.
    #[default]
    None,
    /// The phrase is a published example.
    PublishedPhrase,
    /// Many words of the phrase are repeats.
    RepeatedWords,
    /// "Replace the saved key?". Always after the other two.
    ReplaceKey,
}

/// What the line `QuantumKeysView.pq_import_error` is, its typed twin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum QuantumMessageKind {
    /// Something went wrong. Also the value for no text and for any text that
    /// is not known to be one of the others.
    #[default]
    Failure,
    /// Nothing went wrong and nothing changed: the user did not confirm, or the
    /// app is still busy with the last step.
    Notice,
    /// The saved quantum key could not be opened or read: the state the screen
    /// is in, not the outcome of a tap.
    KeyState,
}

impl QuantumMessageKind {
    /// The kind of `text`: only a whole line of [`crate::copy`] is anything but
    /// a failure. A new line of either group is added here; a test compares
    /// this with what the shell can say.
    pub fn of(text: &str) -> Self {
        use crate::copy::*;
        match text {
            QUANTUM_REPLACE_NOT_CONFIRMED | QUANTUM_REMOVE_NOT_CONFIRMED | WELCOME_BUSY_STATUS => Self::Notice,
            QUANTUM_KEY_LOST_REMOVE | QUANTUM_KEY_UNREAD_REPLACE => Self::KeyState,
            _ => Self::Failure,
        }
    }
}

/// Structured import feedback (`ImportKeyView::import_feedback_kind`), the
/// typed twin of the `import_feedback` text.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ImportFeedbackKind {
    /// Nothing typed.
    #[default]
    Empty,
    /// Importable. The payload is a human label such as "12-word recovery
    /// phrase" or "Account public key (watch-only)".
    Valid(String),
    /// Not importable. The payload is the message shown to the user, in
    /// plain language: a phrase with an unknown word, a bad checksum at a
    /// complete count (or too many words), or an unrecognised key.
    Invalid(String),
    /// Not wrong, just not finished: the text is made only of valid
    /// recovery-phrase words (the last may be a prefix of one) and the count
    /// is not yet 12, 18 or 24. The payload is "N of 12 words" (N < 12),
    /// "N of 18 words" (12 <= N < 18) or "N of 24 words" (18 <= N < 24),
    /// counting finished words only; it never contains a word. `import_ready`
    /// is false; show it in a neutral colour, not as an error.
    Incomplete(String),
}

/// The answer to the one question about the cloud backup on the notebooks list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CloudBackupAskAnswer {
    /// The "Back up" button.
    BackUp,
    /// The "No thanks" button.
    NoThanks,
    /// Back, or a tap outside the dialog.
    Dismissed,
}
