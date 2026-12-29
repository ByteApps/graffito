//! The modals `ui/app.slint` draws, one variant each.

/// One variant per modal the UI can draw (plus the revealed state of the
/// private-key modal and the splash cover). The fixture name of a modal is
/// `modal-<kebab-case variant>`, see [`Modal::fixture_name`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Modal {
    Scanning,
    FundRename,
    RenameAddress,
    NbRename,
    ConfirmRemoveAddress,
    DiceClearConfirm,
    PqBackupConfirm,
    PqReplaceConfirm,
    PqExportPrivateConfirm,
    PqImportedPrivate,
    ResetConfirm,
    Oversize,
    BumpDialog,
    QrZoom,
    Toast,
    Splash,
    /// The "Replace wallet?" confirmation a create door opens while a create would replace a saved wallet.
    OnboardingReplaceConfirm,
    /// The question an import has stopped at (`UiView::import_question`).
    ImportQuestion,
    /// The one question about the cloud backup (`UiView::show_cloud_backup_ask`).
    AskGoogleBackup,
    /// "Replace the key in Google backup?" (`UiView::show_replace_cloud_backup`).
    ReplaceGoogleBackup,
    /// The question of "Remove it" (`UiView::show_remove_other_cloud_backup`).
    RemoveOtherGoogleBackup,
    /// The network and account of a key read from the backup
    /// (`UiView::show_restore_from_backup`).
    RestoreFromBackup,
}

impl Modal {
    /// Every modal, in the order `ui/app.slint` stacks them.
    pub const ALL: [Modal; 22] = [
        Modal::Scanning,
        Modal::FundRename,
        Modal::RenameAddress,
        Modal::NbRename,
        Modal::ConfirmRemoveAddress,
        Modal::DiceClearConfirm,
        Modal::PqBackupConfirm,
        Modal::PqReplaceConfirm,
        Modal::PqExportPrivateConfirm,
        Modal::PqImportedPrivate,
        Modal::ResetConfirm,
        Modal::Oversize,
        Modal::BumpDialog,
        Modal::QrZoom,
        Modal::Toast,
        Modal::Splash,
        Modal::OnboardingReplaceConfirm,
        Modal::ImportQuestion,
        Modal::AskGoogleBackup,
        Modal::ReplaceGoogleBackup,
        Modal::RemoveOtherGoogleBackup,
        Modal::RestoreFromBackup,
    ];

    /// The fixture that opens exactly this modal.
    pub fn fixture_name(self) -> &'static str {
        match self {
            Modal::Scanning => "modal-scanning",
            Modal::FundRename => "modal-fund-rename",
            Modal::RenameAddress => "modal-rename-address",
            Modal::NbRename => "modal-nb-rename",
            Modal::ConfirmRemoveAddress => "modal-confirm-remove-address",
            Modal::DiceClearConfirm => "modal-dice-clear-confirm",
            Modal::PqBackupConfirm => "modal-pq-backup-confirm",
            Modal::PqReplaceConfirm => "modal-pq-replace-confirm",
            Modal::PqExportPrivateConfirm => "modal-pq-export-private-confirm",
            Modal::PqImportedPrivate => "modal-pq-imported-private",
            Modal::ResetConfirm => "modal-reset-confirm",
            Modal::Oversize => "modal-oversize",
            Modal::BumpDialog => "modal-bump-dialog",
            Modal::QrZoom => "modal-qr-zoom",
            Modal::Toast => "modal-toast",
            Modal::Splash => "modal-splash",
            Modal::OnboardingReplaceConfirm => "modal-onboarding-replace-confirm",
            Modal::ImportQuestion => "modal-import-question",
            Modal::AskGoogleBackup => "modal-ask-google-backup",
            Modal::ReplaceGoogleBackup => "modal-replace-google-backup",
            Modal::RemoveOtherGoogleBackup => "modal-remove-other-google-backup",
            Modal::RestoreFromBackup => "modal-restore-from-backup",
        }
    }

    /// The modal a fixture name opens, or `None`.
    pub fn from_fixture_name(name: &str) -> Option<Modal> {
        Modal::ALL.into_iter().find(|m| m.fixture_name() == name)
    }
}
