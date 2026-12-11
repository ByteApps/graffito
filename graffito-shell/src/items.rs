//! Plain-Rust mirrors of the Slint model-element structs in `ui/types.slint`
//! that the `Ui` and `Modals` globals use. Field names are the snake_case of
//! the Slint names.

/// Mirror of Slint `NoteItem`.
#[derive(Clone, Debug, Default, PartialEq)]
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
pub struct SenderItem {
    pub key: String,
    pub label: String,
    pub sub: String,
    pub excluded: bool,
}

/// Mirror of Slint `ContactItem`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContactItem {
    pub address: String,
    pub name: String,
    pub synced: bool,
    pub sync_status: i32,
    pub pq: bool,
}

/// Mirror of Slint `CoinItem`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CoinItem {
    pub outpoint: String,
    pub value: String,
    pub status: String,
    pub notebook: String,
}

/// Mirror of Slint `SpendCoin`.
#[derive(Clone, Debug, Default, PartialEq)]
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
