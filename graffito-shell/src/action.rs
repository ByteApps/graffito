//! One enum per Slint global that has callbacks: one variant per callback
//! (CamelCase of the Slint name; arguments in declaration order). Not wired
//! to anything yet.

use crate::route::Route;
use crate::secret::Secret;

/// Callbacks of the Slint `Ui` global.
#[derive(Clone, Debug, PartialEq)]
pub enum UiAction {
    /// Tap on a header sync button while a sync runs: shows the "Syncing with the network" toast (self-handled in Slint).
    SyncBusyToast,
    /// Reveal the next window of rows in the notes list.
    NotesLoadMore,
    /// Dismiss the camera-scan overlay.
    CancelScan,
    /// Save the typed quantum key for the contact being renamed.
    ContactPqSet(String),
    /// Slint callback `contact-pq-remove`.
    ContactPqRemove,
    /// Perform the pending generate/import over an existing quantum key.
    PqReplaceConfirm,
    /// Slint callback `pq-imported-hide-private`.
    PqImportedHidePrivate,
    /// One die face (1..=6) typed on the dice screen.
    DiceRoll(i32),
    /// Slint callback `dice-clear`.
    DiceClear,
    /// Slint callback `set-icloud-backup`.
    SetIcloudBackup(bool),
    /// Slint callback `refresh`.
    Refresh,
    /// notebook-list header: rescan every notebook
    RefreshNotebooks,
    /// Copy `(kind, text)` to the clipboard and show the toast. `text` is a
    /// `Secret` because `kind == "backup-words"` carries the recovery phrase:
    /// zeroized on drop, redacted in `Debug`.
    CopyText(String, Secret),
    /// coins → consolidate screen (16)
    ConsolidateOpen,
    /// Slint callback `open-activity`.
    OpenActivity,
    /// Rebroadcast or speed up a transaction: `(ref_id, is_note)`.
    ActRetry(String, bool),
    /// Open a transaction in the block explorer: `(url)`.
    ActExplorer(String),
    /// Open the contact rename dialog: `(address, name, synced)`.
    StartRename(String, String, bool),
    /// Slint callback `cancel-rename`.
    CancelRename,
    /// Slint callback `cancel-remove`.
    CancelRemove,
    /// Slint callback `compose-changed`.
    ComposeChanged,
    /// Slint callback `paste-compose`.
    PasteCompose,
    /// Slint callback `refresh-coins`.
    RefreshCoins,
    /// Slint callback `toggle-fund-external`.
    ToggleFundExternal(bool),
    /// compose → saved funding-wallets list
    OpenFunding,
    /// Dismiss the funding-wallet rename dialog.
    FundRenameCancel,
    /// a scanned UR account string → import
    FundingImportUr(String),
    /// forget the funding wallet
    FundingClear,
    /// compose picker: "notebook" | "spending"
    SetPayFrom(String),
    /// Coins screen: "notebook" | "spending"
    SetCoinsSegment(String),
    /// copy PSBT base64
    PsbtCopy,
    /// internal: a scanned PSBT string → validate + confirm
    PsbtLoaded(String),
    /// finalize + broadcast the signed PSBT
    PsbtBroadcast,
    /// universal confirm screen (26) — back/Cancel
    ConfirmCancel,
    /// Slint callback `account-cancel`.
    AccountCancel,
    /// back/Done from 18 or 19: wipes every revealed value
    RevealHide,
    /// copy a revealed format to the clipboard
    CopyValue(String),
    /// Navigate to the home screen.
    GoHome,
    /// Drain the queue of finished background jobs (`pending::post`).
    ApplyPending,
    /// Open the notebook list.
    OpenNotebooks,
    /// Dismiss the notebook rename dialog.
    NbRenameCancel,
    /// Slint callback `nav-back` (returns bool, so registered by hand).
    NavBack,
    /// Rust: `cb: sys-back` log line
    BackLogged(bool, Route),
    /// A secret is (true) or is no longer (false) on screen; block or allow screenshots.
    SecureScreenChanged(bool),
}

/// Callbacks of the Slint `Modals` global.
#[derive(Clone, Debug, PartialEq)]
pub enum ModalsAction {
    /// Slint callback `contact-pq-file`.
    ContactPqFile,
    /// Slint callback `pq-copy-private`.
    PqCopyPrivate,
    /// Slint callback `pq-save-private`.
    PqSavePrivate,
    /// Slint callback `pq-replace-cancel`.
    PqReplaceCancel,
    /// Slint callback `pq-imported-reveal-private`.
    PqImportedRevealPrivate,
    /// Slint callback `pq-imported-copy-private`.
    PqImportedCopyPrivate,
    /// Slint callback `act-bump-rate-changed`.
    ActBumpRateChanged(String),
    /// Slint callback `act-bump-confirm`.
    ActBumpConfirm,
    /// Slint callback `save-rename`.
    SaveRename(String),
    /// Slint callback `remove-contact`.
    RemoveContact(String),
    /// Slint callback `fund-rename-save`.
    FundRenameSave(String),
    /// Slint callback `reset-identity`.
    ResetIdentity,
    /// raise chunk size to Standard from the compose dialog
    OversizeBump,
    /// Save the notebook rename.
    NbRenameSave(String),
}

/// Callbacks of the Slint `Terms` global.
#[derive(Clone, Debug, PartialEq)]
pub enum TermsAction {
    /// first-run disclaimer gate → proceed
    AcceptTerms,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_text_debug_redacts_the_text() {
        let a = UiAction::CopyText("backup-words".into(), Secret::from("abandon ability zoo"));
        let d = format!("{a:?}");
        assert!(!d.contains("abandon") && !d.contains("zoo"), "{d}");
        assert!(d.contains("backup-words"));
    }
}
