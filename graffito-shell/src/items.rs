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
    /// Not importable. The payload is the message shown to the user.
    Invalid(String),
}
