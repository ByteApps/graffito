//! One enum per Slint global that has callbacks: one variant per callback
//! (CamelCase of the Slint name; arguments in declaration order), plus the
//! top-level [`Action`]. Payloads that can carry key material, a passphrase
//! or typed seed text are [`Secret`] (zeroized on drop, redacted `Debug`).

use crate::items::QrZoomTarget;
use crate::route::Route;
use crate::secret::Secret;

/// (Named ShellTab because a generated `Tab` would shadow SwiftUI's.)
/// One of the three top-level sections of the native tab bar / sidebar.
/// Not a Slint concept (the Slint app has no tab bar): `UiAction::SelectTab`
/// navigates to the section's root screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ShellTab {
    /// The notebook list (`Route::Notebooks`; with the new notebooks `Route::NbkList`).
    Notes,
    /// The coins screen (`Route::Coins`).
    Wallet,
    /// The settings screen (`Route::Settings`).
    Settings,
}

/// Callbacks of the Slint `Ui` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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
    /// Native tab bar / sidebar: go to a section's root. No Slint callback;
    /// runs the same handler as `OpenNotebooks`, `SettingsAction::OpenCoins`
    /// or `NotebooksAction::SettingsOpen`.
    SelectTab(ShellTab),
    /// Settings "Switch identity" row: open the reset-identity confirmation
    /// (sets `ui.show_reset_confirm`; Slint assigns the property directly).
    /// Cancel is `NavBack`; the confirmed step is `ModalsAction::ResetIdentity`.
    OpenResetConfirm,
    /// Quantum keys "Export private key…": open the export-private warning
    /// (sets `ui.pq_show_export_private_confirm`; Slint assigns the property
    /// directly). Dismiss is `NavBack`; the steps inside are
    /// `ModalsAction::PqImportedRevealPrivate` and `PqImportedHidePrivate`.
    OpenPqExportPrivateConfirm,
    /// Dice screen "Clear" with more than 5 rolls: open the clear confirmation
    /// (sets `ui.show_dice_clear_confirm`; Slint assigns the property directly
    /// after its own `dice-count > 5` check, which the native UI repeats).
    /// "Keep rolling" is `NavBack`; the confirmed step is `UiAction::DiceClear`.
    OpenDiceClearConfirm,
    /// Quantum keys "Backup private key…": open the backup confirmation (sets
    /// `ui.pq_show_backup_confirm`; Slint assigns the property directly).
    /// Cancel is `NavBack`.
    OpenPqBackupConfirm,
    /// Open the QR zoom for the receive address or a public-keys row: sets
    /// `qr_zoom_title`, `qr_zoom_value`, `qr_zoom_qr` and `qr_zoom_open`.
    /// An unknown row index does nothing. Native-only.
    OpenQrZoom(QrZoomTarget),
    /// Write the expanded flag of public-keys row `index`. Out-of-range does
    /// nothing. Native-only (Slint writes the row itself).
    SetPublicKeyRowExpanded(i32, bool),
    /// Whether this front end can ask for the fingerprint or the phone's PIN
    /// now: `AppConfig::can_ask_to_unlock` while the app runs. Send the current
    /// value at every return to the foreground, before `entered_foreground()`.
    /// It counts from the next decision on; a prompt that is up stays as it is,
    /// and so does the saved "Ask to unlock" choice. Native-only (Android).
    SetCanAskToUnlock(bool),
    /// Yes to the question an import has stopped at ("Use it anyway", "Replace
    /// key"). It carries the question it answers and does nothing when another
    /// one, or none, is open, so a second tap never answers the next question.
    /// For `ReplaceKey` it includes `CreateAcknowledgeReplace`. Native-only.
    ImportQuestionAccept(crate::items::ImportQuestion),
    /// No to it: nothing is imported, the typed text stays. System back does the
    /// same. Native-only.
    ImportQuestionCancel,
    /// The app is in front again: look at the cloud backup afresh. Native-only,
    /// like the six below (Android). All seven do nothing until the cloud backup
    /// is built.
    RefreshCloudBackup,
    /// Yes to "Replace the key in Google backup?"
    /// (`UiView::show_replace_cloud_backup`).
    ConfirmReplaceCloudBackup,
    /// "Remove it", for another key's copy (`UiView::cloud_backup_other_key`).
    RemoveOtherCloudBackup,
    /// Yes to its question (`UiView::show_remove_other_cloud_backup`).
    ConfirmRemoveOtherCloudBackup,
    /// The answer to `UiView::show_cloud_backup_ask`. System back and a tap
    /// outside send `Dismissed`.
    AnswerCloudBackupAsk(crate::items::CloudBackupAskAnswer),
    /// "Keep Google backup off" (`UiView::cloud_backup_can_keep_off`).
    KeepCloudBackupOff,
    /// No to `UiView::show_replace_cloud_backup` or
    /// `UiView::show_remove_other_cloud_backup`, whichever is open. System back
    /// does the same.
    CancelCloudBackupQuestion,
    /// Confirm of `UiView::show_restore_from_backup`: (network, account). One of
    /// `UiView::restore_networks`, and the account as typed. Native-only (Android).
    ConfirmRestore(String, String),
    /// No to it: the key that waits is wiped and Welcome is as it was. System back
    /// does the same. Native-only.
    CancelRestore,
}

/// Callbacks of the Slint `Modals` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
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

/// Callbacks of the Slint `Settings` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SettingsAction {
    /// Slint callback `open-pq-keys`.
    OpenPqKeys,
    /// "about" | "privacy" | "help" | "faq" | "terms"
    OpenInfo(String),
    /// Settings → About & help → opens the GitHub repo
    OpenSource,
    /// settings → destination picker
    SweepOpen,
    /// Slint callback `open-coins`.
    OpenCoins,
    /// Settings toggle
    SetSpendingEnabled(bool),
    /// manual refresh (Settings card + Coins segment)
    SpendingRefresh,
    /// Settings card "Sweep notebook funds here"
    SpendingSweepHere,
    /// Slint callback `set-network`.
    SetNetwork(String),
    /// Slint callback `open-account-picker`.
    OpenAccountPicker,
    /// Slint callback `set-chunk`.
    SetChunk(String),
    /// (mode, custom-height)
    SetLocktime(String, String),
    /// Slint callback `set-node-preset`.
    SetNodePreset(i32),
    /// Slint callback `set-node-custom`.
    SetNodeCustom(String),
    /// Slint callback `set-node-address`.
    SetNodeAddress(String),
    /// Slint callback `set-node-electrum-address`.
    SetNodeElectrumAddress(String),
    /// Slint callback `set-node-core-creds`.
    SetNodeCoreCreds(String, Secret),
    /// Slint callback `set-node-core-save-creds`.
    SetNodeCoreSaveCreds(bool),
    /// Slint callback `set-explorer-preset`.
    SetExplorerPreset(i32),
    /// Slint callback `set-explorer-custom`.
    SetExplorerCustom(String),
    /// Settings entry: derive from cached material, no auth, -> screen 18
    RevealPublic,
    /// Settings entry: FRESH biometric, only navigates (-> screen 19) on success
    RevealPrivate,
    /// Slint callback `set-compose-default-visibility`.
    SetComposeDefaultVisibility(String),
    /// (tier, rate)
    SetComposeDefaultFee(String, String),
    /// Slint callback `set-compose-default-gift`.
    SetComposeDefaultGift(String),
    /// Slint callback `set-compose-default-payfrom`.
    SetComposeDefaultPayfrom(String),
    /// Slint callback `set-compose-default-coins`.
    SetComposeDefaultCoins(String),
    /// Slint callback `set-compose-default-pq-mlkem`.
    SetComposeDefaultPqMlkem(String),
    /// Settings switch "Block screenshots": hide the app's secret screens
    /// (recovery words, keys, private notes, secret dialogs) from
    /// screenshots and screen recordings. Off by default; persisted in
    /// `config.json` as `"block_screenshots"`. (The Recents thumbnail is
    /// blanked whatever this says.)
    /// Native-only (the Slint app's capture rules are unchanged).
    SetBlockScreenshots(bool),
    /// Settings switch "Ask to unlock": ask for the fingerprint or the phone's
    /// PIN before the saved key is read when the app opens. Persisted in
    /// `config.json` as `"ask_to_unlock"`; on until it is turned off. Turning
    /// it off shows the system prompt first and does nothing unless it is
    /// passed. Native-only, and ignored where the front end did not say that
    /// it can ask.
    SetAskToUnlock(bool),
    /// Settings row "Contacts": the contact list to edit it, not to pick a
    /// recipient (`Route::Contacts` with `ui.pick_mode` = "manage"). Back
    /// returns to Settings. Native-only.
    OpenContacts,
}

/// Callbacks of the Slint `BackupWords` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum BackupWordsAction {
    /// Slint callback `backup-continue`.
    BackupContinue,
    /// Slint callback `regenerate-words`.
    RegenerateWords,
}

/// Callbacks of the Slint `ImportKey` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ImportKeyAction {
    /// Slint callback `import-changed`.
    ImportChanged(Secret),
    /// Slint callback `import-confirm`.
    ImportConfirm(Secret),
    /// Slint callback `import-scan`.
    ImportScan,
    /// Slint callback `import-file`.
    ImportFile,
    /// Slint callback `paste-import`.
    PasteImport,
    /// The import field lost the focus, or the user closed the keyboard over
    /// it. Native only (no Slint callback). It changes no text and answers
    /// nothing; with the new notebooks on, the feedback may then say that
    /// eight words may be a card's check words.
    ImportFieldLeft,
}

/// Callbacks of the Slint `Quiz` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum QuizAction {
    /// Slint callback `quiz-submit`.
    QuizSubmit(Secret),
}

/// Callbacks of the Slint `Home` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum HomeAction {
    /// Slint callback `open-note`.
    OpenNote(String),
    /// Slint callback `open-note-web-url`.
    OpenNoteWebUrl(String),
    /// Slint callback `compose-open`.
    ComposeOpen,
    /// Slint callback `toggle-sender`.
    ToggleSender(String, bool),
    /// Show only these senders (keys as in `SenderItem.key`); an empty list
    /// shows all. One store save and one view update. Sets
    /// `HomeView.filter_only_mode` (true for a non-empty list) so a sender
    /// first seen later stays hidden. Native-only.
    ShowOnlySenders(Vec<String>),
}

/// Callbacks of the Slint `Note` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NoteAction {
    /// Slint callback `unlock-note`.
    UnlockNote,
    /// Slint callback `open-note-web`.
    OpenNoteWeb,
    /// Slint callback `reply-to-note`.
    ReplyToNote,
    /// Slint callback `reply-all-to-note`.
    ReplyAllToNote,
}

/// Callbacks of the Slint `Compose` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ComposeAction {
    /// Slint callback `pq-generate-passphrase`.
    PqGeneratePassphrase,
    /// Slint callback `pq-passphrase-copy`.
    PqPassphraseCopy,
    /// Slint callback `pq-passphrase-changed`.
    PqPassphraseChanged(Secret),
    /// Slint callback `pq-mlkem-toggled`.
    PqMlkemToggled(bool),
    /// Slint callback `pq-pw-cost-changed`.
    PqPwCostChanged(String),
    /// Slint callback `pq-panel-toggled`.
    PqPanelToggled(bool),
    /// compose "+ Add recipient" → picker
    AddRecipientOpen,
    /// compose To-chip's × button
    RemoveChip(String),
    /// Slint callback `set-fee-tier`.
    SetFeeTier(i32),
    /// Slint callback `compose-send`.
    ComposeSend,
    /// build the unsigned PSBT → export screen
    FundBuild,
    /// compose picker "spending" primary action
    SpendingComposeSend,
    /// compose row → screen 20
    OpenFundingScreen,
    /// compose → screen 21
    ChangeOpen,
    /// Slint callback `compose-send-mixed`.
    ComposeSendMixed,
    /// Slint callback `set-compose-locktime`.
    SetComposeLocktime(String, String),
    /// Slint callback `sheet-done`.
    SheetDone,
    /// Slint callback `card-toggle`.
    CardToggle,
    /// opens the sheet for this row's key
    CardRow(String),
    /// Slint callback `compose-reset-overrides`.
    ComposeResetOverrides,
    /// → Settings, scrolled to Compose defaults
    ComposeEditDefaults,
    /// Slint callback `set-compose-visibility`.
    SetComposeVisibility(bool),
    /// sheet's custom sat/vB field
    SetFeeRate(String),
    /// Slint callback `set-compose-gift`.
    SetComposeGift(String),
    /// Slint callback `set-passphrase-enabled`.
    SetPassphraseEnabled(bool),
    /// Slint callback `compose-defaults-return`.
    ComposeDefaultsReturn,
    /// "Change fee" after a node fee refusal: from Review, cancels the confirm
    /// (as ConfirmCancel) and opens the fee card; from Compose, opens it.
    ChangeFee,
    /// "Add funds" beside "Not enough funds": opens the active notebook's receive-address QR zoom over the
    /// current screen (Compose or Pay from); closing it (back) returns there.
    AddFunds,
}

/// Callbacks of the Slint `Change` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ChangeAction {
    /// Slint callback `change-scan`.
    ChangeScan,
    /// screen 21 row tap: an explicit choice
    ChangePick(String),
}

/// Callbacks of the Slint `PayFrom` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PayFromAction {
    /// Slint callback `toggle-coin`.
    ToggleCoin(String, String),
    /// Slint callback `set-coin-strategy`.
    SetCoinStrategy(i32),
    /// screen 20 header ↻ — async re-scan
    FundingRefresh,
    /// Slint callback `payfrom-expand`.
    PayfromExpand(String),
    /// Native-only: scan one external wallet (its id) again and show its coins
    /// in its Pay-from panel, also when an earlier scan found none.
    RescanWallet(String),
}

/// Callbacks of the Slint `Sweep` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum SweepAction {
    /// Slint callback `set-sweep-tier`.
    SetSweepTier(i32),
    /// Slint callback `sweep-rate-changed`.
    SweepRateChanged,
    /// Slint callback `toggle-sweep-fund-external`.
    ToggleSweepFundExternal(bool),
    /// screen 15 primary action
    SweepSend,
    /// Slint callback `set-sweep-locktime`.
    SetSweepLocktime(String, String),
}

/// Callbacks of the Slint `FundingWalletScreen` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum FundingWalletScreenAction {
    /// Slint callback `funding-changed`.
    FundingChanged(String),
    /// scan a descriptor/xpub/UR-account QR
    FundingScan,
    /// load a descriptor from file
    FundingFile,
    /// accept the source, scan its coins, back to compose
    FundingUse,
}

/// Callbacks of the Slint `ExportPsbt` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ExportPsbtAction {
    /// export the .psbt file
    PsbtSave,
    /// export → import screen
    PsbtGotoImport,
}

/// Callbacks of the Slint `Confirm` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ConfirmAction {
    /// universal confirm screen (26) — Broadcast tap
    ConfirmBroadcast,
}

/// Callbacks of the Slint `Coins` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum CoinsAction {
    /// manual gap-20 deep scan (existing-funds discovery)
    SpendingScanDeep,
    /// Slint callback `consolidate-wallet-open`.
    ConsolidateWalletOpen,
    /// Slint callback `spending-consolidate-open`.
    SpendingConsolidateOpen,
}

/// Callbacks of the Slint `AccountPicker` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum AccountPickerAction {
    /// Slint callback `accounts-page`.
    AccountsPage(i32),
    /// Slint callback `pick-account`.
    PickAccount(i32),
    /// Slint callback `show-more-accounts`: append the next page of rows to
    /// the list (rows already loaded stay). `accounts_loading` is published
    /// true for one step while the page is derived.
    ShowMoreAccounts,
    /// Slint callback `show-more-accounts-from`: the second step of
    /// `ShowMoreAccounts`, queued by the shell as an effect with the row
    /// count the request was made at. Clients never send it. It appends only
    /// while the picker is still on screen with that many rows, so a double
    /// tap or a navigation in between cannot append twice or touch the route.
    ShowMoreAccountsFrom(i32),
}

/// Callbacks of the Slint `PrivateKeys` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum PrivateKeysAction {
    /// pick which single format is shown: recovery | xprv | hex | wif
    PrivateSelect(String),
    /// hex/WIF only: re-derive for a different notebook, no re-auth
    PrivatePickNotebook(i32),
    /// Slint callback `copy-secret`.
    CopySecret(Secret),
}

/// Callbacks of the Slint `QuantumKeys` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum QuantumKeysAction {
    /// Slint callback `pq-set-level`.
    PqSetLevel(String),
    /// Slint callback `pq-copy-public`.
    PqCopyPublic,
    /// Slint callback `pq-save-public`.
    PqSavePublic,
    /// Slint callback `pq-import-paste`.
    PqImportPaste,
    /// Slint callback `pq-import-file`.
    PqImportFile,
    /// Slint callback `pq-import-submit`.
    PqImportSubmit,
    /// Slint callback `pq-import-remove`.
    PqImportRemove,
    /// Slint callback `pq-generate`.
    PqGenerate,
    /// Slint callback `pq-imported-copy-public`.
    PqImportedCopyPublic,
}

/// Callbacks of the Slint `Activity` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ActivityAction {
    /// Slint callback `act-bump-open`.
    ActBumpOpen(String, bool),
}

/// Callbacks of the Slint `Onboarding` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum OnboardingAction {
    /// Slint callback `restore-saved-key`.
    RestoreSavedKey,
    /// Slint callback `door-import`.
    DoorImport,
    /// Slint callback `door-create`.
    DoorCreate(i32),
    /// Native Welcome "Create a new key" / "Create with 12 words" / "Create
    /// with 18 words": create `words` (12, 18 or 24) words from device
    /// randomness and land on the recovery-words screen in ONE step. The
    /// entropy-source screen is never published. Native-only (Slint keeps
    /// `door-create` then `pick-entropy-source`).
    DoorCreateDevice(i32),
    /// Native Welcome "Create with dice rolls…": start a dice sequence for
    /// `words` words and land on the dice screen directly. System back from
    /// that dice screen returns to Welcome. Native-only.
    DoorCreateDice(i32),
    /// Native Welcome "Add your own randomness…" then "Create key": create
    /// `words` words from device randomness mixed with the text the UI wrote
    /// to the secret input `ViewInput::EntropySalt`. The salt never travels
    /// in an action and is never logged. Native-only.
    DoorCreateWithSalt(i32),
    /// Slint callback `key-lost-acknowledge-replace`. Kept as an alias of
    /// [`OnboardingAction::CreateAcknowledgeReplace`] (same handler, same
    /// rules); new clients send that one.
    KeyLostAcknowledgeReplace,
    /// Slint callback `create-acknowledge-replace`. The user confirmed that a
    /// new wallet replaces the saved wallet on this phone. While
    /// `OnboardingView::create_replaces_saved` is set every create
    /// (`DoorCreate*`, `EntropySourceAction::PickEntropySource`) is refused
    /// without it. Send it, then the create. Ignored while
    /// `create_replaces_saved` is false; an acknowledgement given before the
    /// key was reported lost does not cover the key-lost state.
    CreateAcknowledgeReplace,
    /// Native Welcome "Create with dice": the dice screen for a 24-word key,
    /// with the device's randomness mixed in (`DiceMode::Mixed`). System back
    /// returns to Welcome. The same guards as the other creates.
    /// `DoorCreateDice` and `PickEntropySource("dice")` open the same screen
    /// with the dice only. Native-only.
    DoorCreateDiceMixed,
}

/// Callbacks of the Slint `Dice` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum DiceAction {
    /// Slint callback `dice-undo`.
    DiceUndo,
    /// Slint callback `dice-continue`.
    DiceContinue,
    /// The "Dice only" switch on: leave the device's randomness out. The rolls
    /// stay. Native-only.
    DiceUseOnly,
    /// The same switch off: mix it in. The rolls stay. Native-only.
    DiceUseMixed,
}

/// Callbacks of the Slint `EntropySource` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum EntropySourceAction {
    /// Slint callback `pick-entropy-source`.
    PickEntropySource(String),
}

/// Callbacks of the Slint `Contacts` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ContactsAction {
    /// Slint callback `sync-contacts-now`.
    SyncContactsNow,
    /// Slint callback `pick-contact`.
    PickContact(String),
    /// Slint callback `contact-scan`.
    ContactScan,
    /// Slint callback `confirm-remove`.
    ConfirmRemove(String, String),
}

/// Callbacks of the Slint `FundingWallets` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum FundingWalletsAction {
    /// list → add-wallet entry screen
    AddFundingWallet,
    /// pick a saved wallet (scans it)
    UseFundingWallet(String),
    /// Slint callback `remove-funding-wallet`.
    RemoveFundingWallet(String),
    /// Slint callback `refresh-funding-wallet`.
    RefreshFundingWallet(String),
    /// (id, current-label)
    FundRenameStart(String, String),
}

/// Callbacks of the Slint `ImportSignedPsbt` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ImportSignedPsbtAction {
    /// Slint callback `psbt-import-file`.
    PsbtImportFile,
    /// Slint callback `psbt-import-scan`.
    PsbtImportScan,
}

/// Callbacks of the Slint `Notebooks` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NotebooksAction {
    /// Slint callback `settings-open`.
    SettingsOpen,
    /// Slint callback `open-notebook`.
    OpenNotebook(i32),
    /// Slint callback `create-notebook`.
    CreateNotebook,
    /// Slint callback `nb-rename-start`.
    NbRenameStart(i32, String),
    /// Slint callback `nb-archive`.
    NbArchive(i32, bool),
}

/// The new notebooks. Native-only: no Slint twin. Without
/// `NbkListView::offered` none of them does anything. With it, those down to `Faster` except
/// `AskForCard`, and the last two, have an effect; the others are taken and change no view yet. The
/// client sends `RefreshList` when it shows the list: nothing is asked of a server by itself.
/// `number` is `NbkRow::number`, never a place in the list.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkAction {
    /// Look for notebooks and new notes in all of them.
    RefreshList,
    Unlock,
    Open(u32),
    /// A new notebook with this name.
    Create(String),
    /// Opens the rename dialog of the old notebooks (`Modal::NbRename`).
    RenameStart(u32),
    /// Number, and true to archive or false to bring back.
    Archive(u32, bool),
    /// The open notebook: what is new.
    Refresh,
    /// The whole notebook again. On an own node this can take more than an hour.
    SearchAgain(u32),
    /// Opens "Add bitcoin" for the open notebook.
    AddBitcoin,
    /// "Use the old address anyway".
    UseOldAddress,
    /// `NbkWaiting::id`, after a question.
    GiveUp(String),
    /// The `NbkLost::id` of all that the owner has SEEN, no others.
    ToldOfLost(Vec<String>),
    /// The `NbkCard::key` of all gone cards that the owner has SEEN, no others.
    ToldOfCards(Vec<String>),
    /// All of `NbkMissing::steps` and the keys of `NbkMissing::cards`, as they were shown. If that
    /// is not exactly what is missing by then, nothing is let go.
    LetGoMissing(Vec<String>, Vec<String>),
    /// The name that the newest own contact card had.
    NameCard(String),
    /// Opens the page of writing for the open notebook.
    WriteNote,
    /// `NbkPerson::contact`.
    AddContact(u32),
    /// An address without a contact, as it was typed or pasted: that can be a key by mistake.
    AddAddress(Secret),
    /// `NbkRecipient::key`.
    RemoveRecipient(String),
    /// `NbkRecipient::key`, and what they get. Never part of the fee.
    RecipientSats(String, u64),
    /// Refused for `Contacts` unless every recipient has a card. It never becomes `Everyone` by
    /// itself: see `NbkAsk::NoLongerPrivate`.
    SetReaders(crate::NbkReaders),
    /// The whole text, after each change.
    NoteText(Secret),
    PasswordOn(bool),
    /// The whole password, after each change.
    NotePassword(Secret),
    PasswordCost(crate::NbkPasswordCost),
    /// Brings the own contact card in this note, at extra cost.
    BringCard(bool),
    /// On the pages of writing and of "Speed up".
    FeeSpeed(crate::NbkFeeSpeed),
    /// A custom rate, in sats for 1,000 vB.
    FeeRate(u64),
    /// "Ask for their card", `NbkRecipient::key`.
    AskForCard(String),
    /// Signs the note or the higher fee and opens the review. Nothing leaves the device.
    ReviewNote,
    /// `NbkReviewView::id` of the page that the owner SAW. Another one is not sent, and nothing is
    /// while a question is on the page (`NbkReviewView::can_send`). The only action that sends a note.
    /// Never what is on `Route::NbkStepReview`: that is `SendStep`.
    Send(String),
    /// `NbkReviewView::id` of the page with the question (empty on the page of writing and on that to
    /// record a card, which have no id yet), its `NbkQuestion::ask`, and the answer. An answer for another review or to
    /// another question does nothing. It NEVER sends: after a yes the owner still taps `Send` or `SendStep`.
    Answer(String, crate::NbkAsk, crate::NbkAnswer),
    /// The id of a transaction of which it is not known whether it was sent. It is made again from
    /// the same coins and opens the review.
    SendAgain(String),
    /// Opens "Speed up" for the transaction with this id.
    Faster(String),
    // Contact cards, contacts, who sent a note, closing, the bitcoin of all notebooks.
    /// Opens "My contact card" for the open notebook.
    OwnCard,
    /// "Save as file": the present own card. Refused unless `NbkOwnCardView::can_share`.
    SaveCardFile,
    /// Opens the page to record an own card.
    RecordCard(crate::NbkWhichCard, crate::NbkCardForm),
    /// The whole name for the card, after each change.
    CardName(Secret),
    /// Signs the card of that page and opens the review. Nothing leaves the device. Refused while
    /// a question is open.
    ReviewCard,
    CardSettings,
    /// True sets it on. False only asks `NbkCardAsk::TurnOffProof`.
    SetSenderProof(bool),
    /// The number of the notebook, `NbkCardQuestion::ask`, the keys of `NbkCardQuestion::cards` as they
    /// were shown, and the answer. For another notebook, another question or other cards it does
    /// nothing. It NEVER sends and never records a card.
    AnswerCard(u32, crate::NbkCardAsk, Vec<String>, crate::NbkCardAnswer),
    /// Opens the contacts.
    Contacts,
    /// Opens the page for a card that came in: for this contact, or for somebody new.
    AddContactCard(Option<u32>),
    /// The pasted, typed or scanned card or link, whole. It is looked at and nothing is added. Empty: the
    /// card on the page is dropped, and another one can be given.
    CardText(Secret),
    /// "Open a file" with a card.
    CardFile,
    /// The whole name for the contact, after each change: on the page of a card and of a contact.
    ContactName(Secret),
    /// `NbkAddContactView::card` that the owner SAW, and how. Another card is not added.
    AddCard(String, crate::NbkAddAs),
    /// `NbkPerson::contact`.
    OpenContact(u32),
    /// Takes the typed name for this contact.
    SaveContactName(u32),
    /// Only asks `NbkContactAsk::Remove`.
    RemoveContact(u32),
    /// Opens "Compare words" for this contact.
    CompareWords(u32),
    /// The contact, `NbkCompareView::card` that the owner SAW, and what they said. For another card it
    /// does nothing. `Differ` only asks `NbkContactAsk::WordsDiffer`.
    WordsSaid(u32, String, crate::NbkWordsSaid),
    /// The contact, `NbkContactQuestion::ask`, and the answer. For another contact or another question
    /// it does nothing.
    AnswerContact(u32, crate::NbkContactAsk, crate::NbkContactAnswer),
    /// Opens the page of writing with this contact as the recipient.
    WriteTo(u32),
    /// `NbkNote::id`.
    OpenNote(String),
    /// `NbkNote::id`: opens or closes "About the sender".
    AboutSender(String, bool),
    /// `NbkNote::id`: looks at the card behind it, on the page for a card that came in.
    LookAtSenderCard(String),
    /// `NbkNote::id`: opens or closes "Who sent this note?".
    PickSender(String, bool),
    /// `NbkNote::id`, and `NbkPerson::contact` of whom the note named when the owner SAW it. THIS note
    /// only, never the others of the sender. If the note names somebody else by now it does nothing
    /// (`NbkMark::verifies`). It proves nothing.
    MarkVerified(String, u32),
    /// `NbkNote::id` and `NbkPerson::contact`. As above.
    MarkFrom(String, u32),
    /// `NbkNote::id`: takes the mark back.
    Unmark(String),
    /// Opens "Close notebook" for the open one.
    CloseNotebook,
    /// The number of the notebook that takes the bitcoin.
    CloseToNotebook(u32),
    /// The whole address, as typed or pasted: that can be a key by mistake.
    CloseToAddress(Secret),
    /// Signs the next step or the end and opens the review. Nothing leaves the device.
    ReviewClose,
    /// Opens the page about the sats that came with notes.
    ReceivedSats,
    /// Signs their next step and opens the review. Nothing leaves the device.
    MoveReceived,
    /// `NbkReviewView::id` in `NbkStepReviewView::review` of the page that the owner SAW. Another one is
    /// not sent, and nothing is while `NbkStepReviewView::can_send` is false. With `Send` the only
    /// action that sends.
    SendStep(String),
    /// Opens the bitcoin of all notebooks.
    AllBitcoin,
    /// `NbkNote::id` of the page that the owner SAW, and the whole password. It opens this note and no
    /// other; for another page, or while one is being opened, it does nothing
    /// (`NbkNoteView::takes_password`).
    OpenWithPassword(String, Secret),
    /// A search for notebooks stopped with many new ones (`NbkWayOut::LookFurther`): look for more.
    /// `RefreshList` looks at what is there and adds no further ones, because a server can make up
    /// as many as it likes.
    LookFurther,
    /// The whole second password, after each change.
    NotePasswordAgain(Secret),
}

/// Every action of every global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Action {
    Ui(UiAction),
    Modals(ModalsAction),
    Terms(TermsAction),
    Settings(SettingsAction),
    BackupWords(BackupWordsAction),
    ImportKey(ImportKeyAction),
    Quiz(QuizAction),
    Home(HomeAction),
    Note(NoteAction),
    Compose(ComposeAction),
    Change(ChangeAction),
    PayFrom(PayFromAction),
    Sweep(SweepAction),
    FundingWalletScreen(FundingWalletScreenAction),
    ExportPsbt(ExportPsbtAction),
    Confirm(ConfirmAction),
    Coins(CoinsAction),
    AccountPicker(AccountPickerAction),
    PrivateKeys(PrivateKeysAction),
    QuantumKeys(QuantumKeysAction),
    Activity(ActivityAction),
    Onboarding(OnboardingAction),
    Dice(DiceAction),
    EntropySource(EntropySourceAction),
    Contacts(ContactsAction),
    FundingWallets(FundingWalletsAction),
    ImportSignedPsbt(ImportSignedPsbtAction),
    Notebooks(NotebooksAction),
    Nbk(NbkAction),
}

impl From<UiAction> for Action {
    fn from(a: UiAction) -> Self {
        Action::Ui(a)
    }
}

impl From<ModalsAction> for Action {
    fn from(a: ModalsAction) -> Self {
        Action::Modals(a)
    }
}

impl From<TermsAction> for Action {
    fn from(a: TermsAction) -> Self {
        Action::Terms(a)
    }
}

impl From<SettingsAction> for Action {
    fn from(a: SettingsAction) -> Self {
        Action::Settings(a)
    }
}

impl From<BackupWordsAction> for Action {
    fn from(a: BackupWordsAction) -> Self {
        Action::BackupWords(a)
    }
}

impl From<ImportKeyAction> for Action {
    fn from(a: ImportKeyAction) -> Self {
        Action::ImportKey(a)
    }
}

impl From<QuizAction> for Action {
    fn from(a: QuizAction) -> Self {
        Action::Quiz(a)
    }
}

impl From<HomeAction> for Action {
    fn from(a: HomeAction) -> Self {
        Action::Home(a)
    }
}

impl From<NoteAction> for Action {
    fn from(a: NoteAction) -> Self {
        Action::Note(a)
    }
}

impl From<ComposeAction> for Action {
    fn from(a: ComposeAction) -> Self {
        Action::Compose(a)
    }
}

impl From<ChangeAction> for Action {
    fn from(a: ChangeAction) -> Self {
        Action::Change(a)
    }
}

impl From<PayFromAction> for Action {
    fn from(a: PayFromAction) -> Self {
        Action::PayFrom(a)
    }
}

impl From<SweepAction> for Action {
    fn from(a: SweepAction) -> Self {
        Action::Sweep(a)
    }
}

impl From<FundingWalletScreenAction> for Action {
    fn from(a: FundingWalletScreenAction) -> Self {
        Action::FundingWalletScreen(a)
    }
}

impl From<ExportPsbtAction> for Action {
    fn from(a: ExportPsbtAction) -> Self {
        Action::ExportPsbt(a)
    }
}

impl From<ConfirmAction> for Action {
    fn from(a: ConfirmAction) -> Self {
        Action::Confirm(a)
    }
}

impl From<CoinsAction> for Action {
    fn from(a: CoinsAction) -> Self {
        Action::Coins(a)
    }
}

impl From<AccountPickerAction> for Action {
    fn from(a: AccountPickerAction) -> Self {
        Action::AccountPicker(a)
    }
}

impl From<PrivateKeysAction> for Action {
    fn from(a: PrivateKeysAction) -> Self {
        Action::PrivateKeys(a)
    }
}

impl From<QuantumKeysAction> for Action {
    fn from(a: QuantumKeysAction) -> Self {
        Action::QuantumKeys(a)
    }
}

impl From<ActivityAction> for Action {
    fn from(a: ActivityAction) -> Self {
        Action::Activity(a)
    }
}

impl From<OnboardingAction> for Action {
    fn from(a: OnboardingAction) -> Self {
        Action::Onboarding(a)
    }
}

impl From<DiceAction> for Action {
    fn from(a: DiceAction) -> Self {
        Action::Dice(a)
    }
}

impl From<EntropySourceAction> for Action {
    fn from(a: EntropySourceAction) -> Self {
        Action::EntropySource(a)
    }
}

impl From<ContactsAction> for Action {
    fn from(a: ContactsAction) -> Self {
        Action::Contacts(a)
    }
}

impl From<FundingWalletsAction> for Action {
    fn from(a: FundingWalletsAction) -> Self {
        Action::FundingWallets(a)
    }
}

impl From<ImportSignedPsbtAction> for Action {
    fn from(a: ImportSignedPsbtAction) -> Self {
        Action::ImportSignedPsbt(a)
    }
}

impl From<NotebooksAction> for Action {
    fn from(a: NotebooksAction) -> Self {
        Action::Notebooks(a)
    }
}

impl From<NbkAction> for Action {
    fn from(a: NbkAction) -> Self {
        Action::Nbk(a)
    }
}
