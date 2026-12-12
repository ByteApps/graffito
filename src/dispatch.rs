//! One dispatch per Slint global with callbacks: each `match` arm is exactly
//! what the `cb!` closure for that callback did before the action enums were
//! wired (`graffito-shell/src/action.rs`). `run()` converts the Slint
//! arguments to the plain enum types and calls these under `cb!`'s
//! `sync_in` / `sync_out` bracket.
//!
//! Callbacks deliberately NOT routed through `cb!` + dispatch (their enum
//! variants exist for completeness; the arms below are no-ops):
//!
//! - `Ui.sync-busy-toast`: no Rust handler; Slint's own default handler in
//!   `ui/globals.slint` shows the toast.
//! - `Ui.cancel-scan`: stores the shared scan-cancel `AtomicBool` BEFORE it
//!   borrows State (a scan thread may be holding the camera loop), so it
//!   needs the captured flag, not just `State`.
//! - `Ui.compose-changed`: owns the 150 ms debounce `slint::Timer` and
//!   re-borrows State inside the timer body.
//! - `Ui.apply-pending`: `pending::apply_pending_try` takes the
//!   `Rc<RefCell<State>>` and `try_borrow_mut`s it itself (the queue drain
//!   can fire while State is already borrowed).
//! - `Ui.back-logged`: must not hold a State borrow (nav-back may have gone
//!   through a State-borrowing callback synchronously); only prints the
//!   `cb: sys-back` contract line.
//! - `Ui.secure-screen-changed`: touches only the platform window, no State.
//! - `Ui.nav-back`: returns a bool to Slint, so it keeps its own
//!   registration (`State::nav_back`).
//! - `ImportKey.import-scan`, `Change.change-scan`, `FundingWalletScreen.funding-scan`,
//!   `Contacts.contact-scan`, `ImportSignedPsbt.psbt-import-scan`: each spawns a
//!   camera-scan worker thread that holds only a `Weak<AppWindow>` and the
//!   shared cancel flag and re-enters State through `post(..)`; they never
//!   hold a State borrow while scanning.
//! - `Onboarding.restore-saved-key`: the biometric prompt waits on a worker
//!   thread; the State borrow happens only in the posted continuation.
//! - `Compose.pq-passphrase-changed`: registered by hand because it also owns
//!   the 150 ms debounce timer for `refresh_compose`; its synchronous half
//!   still goes through `dispatch_compose` (`ComposeAction::PqPassphraseChanged`).

use crate::*;
use graffito_shell::{UiAction, ModalsAction, TermsAction, SettingsAction, BackupWordsAction, ImportKeyAction, QuizAction, HomeAction, NoteAction, ComposeAction, ChangeAction, PayFromAction, SweepAction, FundingWalletScreenAction, ExportPsbtAction, ConfirmAction, CoinsAction, AccountPickerAction, PrivateKeysAction, QuantumKeysAction, ActivityAction, OnboardingAction, DiceAction, EntropySourceAction, ContactsAction, FundingWalletsAction, ImportSignedPsbtAction, NotebooksAction};

impl State {
    pub(crate) fn dispatch_ui(&mut self, w: &AppWindow, a: UiAction) {
        match a {
            UiAction::DiceRoll(face) => self.on_dice_roll(w, face),
            UiAction::DiceClear => self.on_dice_clear(w),
            UiAction::SetIcloudBackup(enabled) => self.on_set_icloud_backup(w, enabled),
            UiAction::PasteCompose => self.on_paste_compose(w),
            UiAction::Refresh => self.on_refresh(w),
            UiAction::CopyText(kind, text) => self.on_copy_text(w, kind.into(), text.as_str()),
            UiAction::SetCoinsSegment(seg) => self.on_set_coins_segment(w, seg.into()),
            UiAction::OpenActivity => self.on_open_activity(w),
            UiAction::ActRetry(ref_id, is_note) => self.on_act_retry(w, ref_id.into(), is_note),
            UiAction::ActExplorer(url) => self.on_act_explorer(w, url.into()),
            UiAction::ConsolidateOpen => self.on_consolidate_open(w),
            UiAction::StartRename(addr, name, synced) => self.on_start_rename(w, addr.into(), name.into(), synced),
            UiAction::CancelRename => self.on_cancel_rename(w),
            UiAction::ContactPqSet(input) => self.on_contact_pq_set(w, input.into()),
            UiAction::ContactPqRemove => self.on_contact_pq_remove(w),
            UiAction::CancelRemove => self.on_cancel_remove(w),
            UiAction::RefreshCoins => self.on_refresh_coins(w),
            UiAction::RefreshNotebooks => self.on_refresh_notebooks(w),
            UiAction::ToggleFundExternal(on) => self.on_toggle_fund_external(w, on),
            UiAction::SetPayFrom(kind) => self.on_set_pay_from(w, kind.into()),
            UiAction::OpenFunding => self.on_open_funding(w),
            UiAction::FundRenameCancel => self.on_fund_rename_cancel(w),
            UiAction::FundingImportUr(text) => self.on_funding_import_ur(w, text.into()),
            UiAction::FundingClear => self.on_funding_clear(w),
            UiAction::PsbtCopy => self.on_psbt_copy(w),
            UiAction::PsbtLoaded(text) => self.on_psbt_loaded(w, text.into()),
            UiAction::PsbtBroadcast => self.on_psbt_broadcast(w),
            UiAction::ConfirmCancel => self.on_confirm_cancel(w),
            UiAction::AccountCancel => self.on_account_cancel(w),
            UiAction::RevealHide => self.on_reveal_hide(w),
            UiAction::PqReplaceConfirm => self.on_pq_replace_confirm(w),
            UiAction::PqImportedHidePrivate => self.on_pq_imported_hide_private(w),
            UiAction::CopyValue(value) => self.on_copy_value(w, value.into()),
            UiAction::GoHome => self.on_go_home(w),
            UiAction::OpenNotebooks => self.on_open_notebooks(w),
            UiAction::NbRenameCancel => self.on_nb_rename_cancel(w),
            UiAction::NotesLoadMore => self.on_notes_load_more(w),
            // Hand-wired in `run()`; see the header.
            UiAction::SyncBusyToast
            | UiAction::CancelScan
            | UiAction::ComposeChanged
            | UiAction::ApplyPending
            | UiAction::BackLogged(..)
            | UiAction::SecureScreenChanged(_)
            | UiAction::NavBack => {}
        }
    }

    pub(crate) fn dispatch_modals(&mut self, w: &AppWindow, a: ModalsAction) {
        match a {
            ModalsAction::ActBumpRateChanged(rate_s) => self.on_act_bump_rate_changed(w, rate_s.into()),
            ModalsAction::ActBumpConfirm => self.on_act_bump_confirm(w),
            ModalsAction::SaveRename(name) => self.on_save_rename(w, name.into()),
            ModalsAction::ContactPqFile => self.on_contact_pq_file(w),
            ModalsAction::RemoveContact(addr) => self.on_remove_contact(w, addr.into()),
            ModalsAction::FundRenameSave(text) => self.on_fund_rename_save(w, text.into()),
            ModalsAction::ResetIdentity => self.on_reset_identity(w),
            ModalsAction::OversizeBump => self.on_oversize_bump(w),
            ModalsAction::PqCopyPrivate => self.on_pq_copy_private(w),
            ModalsAction::PqSavePrivate => self.on_pq_save_private(w),
            ModalsAction::PqReplaceCancel => self.on_pq_replace_cancel(w),
            ModalsAction::PqImportedRevealPrivate => self.on_pq_imported_reveal_private(w),
            ModalsAction::PqImportedCopyPrivate => self.on_pq_imported_copy_private(w),
            ModalsAction::NbRenameSave(name) => self.on_nb_rename_save(w, name.into()),
        }
    }

    pub(crate) fn dispatch_terms(&mut self, w: &AppWindow, a: TermsAction) {
        match a {
            TermsAction::AcceptTerms => self.on_accept_terms(w),
        }
    }

    pub(crate) fn dispatch_settings(&mut self, w: &AppWindow, a: SettingsAction) {
        match a {
            SettingsAction::OpenPqKeys => self.on_open_pq_keys(w),
            SettingsAction::OpenInfo(a0) => self.on_open_info(w, a0.into()),
            SettingsAction::OpenSource => self.on_open_source(w),
            SettingsAction::SweepOpen => self.on_sweep_open(w),
            SettingsAction::OpenCoins => self.on_open_coins(w),
            SettingsAction::SetSpendingEnabled(a0) => self.on_set_spending_enabled(w, a0),
            SettingsAction::SpendingRefresh => self.on_spending_refresh(w),
            SettingsAction::SpendingSweepHere => self.on_spending_sweep_here(w),
            SettingsAction::SetNetwork(a0) => self.on_set_network(w, a0.into()),
            SettingsAction::OpenAccountPicker => self.on_open_account_picker(w),
            SettingsAction::SetChunk(a0) => self.on_set_chunk(w, a0.into()),
            SettingsAction::SetLocktime(a0, a1) => self.on_set_locktime(w, a0.into(), a1.into()),
            SettingsAction::SetNodePreset(a0) => self.on_set_node_preset(w, a0),
            SettingsAction::SetNodeCustom(a0) => self.on_set_node_custom(w, a0.into()),
            SettingsAction::SetNodeAddress(a0) => self.on_set_node_address(w, a0.into()),
            SettingsAction::SetNodeElectrumAddress(a0) => self.on_set_node_electrum_address(w, a0.into()),
            SettingsAction::SetNodeCoreCreds(a0, a1) => self.on_set_node_core_creds(w, a0.into(), a1.as_str().into()),
            SettingsAction::SetNodeCoreSaveCreds(a0) => self.on_set_node_core_save_creds(w, a0),
            SettingsAction::SetExplorerPreset(a0) => self.on_set_explorer_preset(w, a0),
            SettingsAction::SetExplorerCustom(a0) => self.on_set_explorer_custom(w, a0.into()),
            SettingsAction::RevealPublic => self.on_reveal_public(w),
            SettingsAction::RevealPrivate => self.on_reveal_private(w),
            SettingsAction::SetComposeDefaultVisibility(a0) => self.on_set_compose_default_visibility(w, a0.into()),
            SettingsAction::SetComposeDefaultFee(a0, a1) => self.on_set_compose_default_fee(w, a0.into(), a1.into()),
            SettingsAction::SetComposeDefaultGift(a0) => self.on_set_compose_default_gift(w, a0.into()),
            SettingsAction::SetComposeDefaultPayfrom(a0) => self.on_set_compose_default_payfrom(w, a0.into()),
            SettingsAction::SetComposeDefaultCoins(a0) => self.on_set_compose_default_coins(w, a0.into()),
            SettingsAction::SetComposeDefaultPqMlkem(a0) => self.on_set_compose_default_pq_mlkem(w, a0.into()),
        }
    }

    pub(crate) fn dispatch_backup_words(&mut self, w: &AppWindow, a: BackupWordsAction) {
        match a {
            BackupWordsAction::BackupContinue => self.on_backup_continue(w),
            BackupWordsAction::RegenerateWords => self.on_regenerate_words(w),
        }
    }

    pub(crate) fn dispatch_import_key(&mut self, w: &AppWindow, a: ImportKeyAction) {
        match a {
            ImportKeyAction::ImportChanged(a0) => self.on_import_changed(w, a0.as_str().into()),
            ImportKeyAction::ImportConfirm(a0) => self.on_import_confirm(w, a0.as_str().into()),
            ImportKeyAction::ImportFile => self.on_import_file(w),
            ImportKeyAction::PasteImport => self.on_paste_import(w),
            // Hand-wired in `run()`; see the header.
            ImportKeyAction::ImportScan => {}
        }
    }

    pub(crate) fn dispatch_quiz(&mut self, w: &AppWindow, a: QuizAction) {
        match a {
            QuizAction::QuizSubmit(a0) => self.on_quiz_submit(w, a0.as_str().into()),
        }
    }

    pub(crate) fn dispatch_home(&mut self, w: &AppWindow, a: HomeAction) {
        match a {
            HomeAction::OpenNote(a0) => self.on_open_note(w, a0.into()),
            HomeAction::OpenNoteWebUrl(a0) => self.on_open_note_web_url(w, a0.into()),
            HomeAction::ComposeOpen => self.on_compose_open(w),
            HomeAction::ToggleSender(a0, a1) => self.on_toggle_sender(w, a0.into(), a1),
        }
    }

    pub(crate) fn dispatch_note(&mut self, w: &AppWindow, a: NoteAction) {
        match a {
            NoteAction::UnlockNote => self.on_unlock_note(w),
            NoteAction::OpenNoteWeb => self.on_open_note_web(w),
            NoteAction::ReplyToNote => self.on_reply_to_note(w),
            NoteAction::ReplyAllToNote => self.on_reply_all_to_note(w),
        }
    }

    pub(crate) fn dispatch_compose(&mut self, w: &AppWindow, a: ComposeAction) {
        match a {
            ComposeAction::PqGeneratePassphrase => self.on_pq_generate_passphrase(w),
            ComposeAction::PqPassphraseCopy => self.on_pq_passphrase_copy(w),
            ComposeAction::PqMlkemToggled(a0) => self.on_pq_mlkem_toggled(w, a0),
            ComposeAction::PqPwCostChanged(a0) => self.on_pq_pw_cost_changed(w, a0.into()),
            ComposeAction::PqPanelToggled(a0) => self.on_pq_panel_toggled(w, a0),
            ComposeAction::AddRecipientOpen => self.on_add_recipient_open(w),
            ComposeAction::RemoveChip(a0) => self.on_remove_chip(w, a0.into()),
            ComposeAction::SetFeeTier(a0) => self.on_set_fee_tier(w, a0),
            ComposeAction::ComposeSend => self.on_compose_send(w),
            ComposeAction::FundBuild => self.on_fund_build(w),
            ComposeAction::SpendingComposeSend => self.on_spending_compose_send(w),
            ComposeAction::OpenFundingScreen => self.on_open_funding_screen(w),
            ComposeAction::ChangeOpen => self.on_change_open(w),
            ComposeAction::ComposeSendMixed => self.on_compose_send_mixed(w),
            ComposeAction::SetComposeLocktime(a0, a1) => self.on_set_compose_locktime(w, a0.into(), a1.into()),
            ComposeAction::SheetDone => self.on_compose_sheet_done(w),
            ComposeAction::CardToggle => self.on_compose_card_toggle(w),
            ComposeAction::CardRow(a0) => self.on_compose_card_row(w, a0.into()),
            ComposeAction::ComposeResetOverrides => self.on_compose_reset_overrides(w),
            ComposeAction::ComposeEditDefaults => self.on_compose_edit_defaults(w),
            ComposeAction::SetComposeVisibility(a0) => self.on_set_compose_visibility(w, a0),
            ComposeAction::SetFeeRate(a0) => self.on_set_fee_rate(w, a0.into()),
            ComposeAction::SetComposeGift(a0) => self.on_set_compose_gift(w, a0.into()),
            ComposeAction::SetPassphraseEnabled(a0) => self.on_set_passphrase_enabled(w, a0),
            ComposeAction::ComposeDefaultsReturn => self.on_compose_defaults_return(w),
            ComposeAction::PqPassphraseChanged(a0) => self.on_pq_passphrase_changed(w, a0.as_str().into()),
        }
    }

    pub(crate) fn dispatch_change(&mut self, w: &AppWindow, a: ChangeAction) {
        match a {
            ChangeAction::ChangePick(a0) => self.on_change_pick(w, a0.into()),
            // Hand-wired in `run()`; see the header.
            ChangeAction::ChangeScan => {}
        }
    }

    pub(crate) fn dispatch_pay_from(&mut self, w: &AppWindow, a: PayFromAction) {
        match a {
            PayFromAction::ToggleCoin(a0, a1) => self.on_toggle_coin(w, a0.into(), a1.into()),
            PayFromAction::SetCoinStrategy(a0) => self.on_set_coin_strategy(w, a0),
            PayFromAction::FundingRefresh => self.on_funding_refresh(w),
            PayFromAction::PayfromExpand(a0) => self.on_payfrom_expand(w, a0.into()),
        }
    }

    pub(crate) fn dispatch_sweep(&mut self, w: &AppWindow, a: SweepAction) {
        match a {
            SweepAction::SetSweepTier(a0) => self.on_set_sweep_tier(w, a0),
            SweepAction::SweepRateChanged => self.on_sweep_rate_changed(w),
            SweepAction::ToggleSweepFundExternal(a0) => self.on_toggle_sweep_fund_external(w, a0),
            SweepAction::SweepSend => self.on_sweep_send(w),
            SweepAction::SetSweepLocktime(a0, a1) => self.on_set_sweep_locktime(w, a0.into(), a1.into()),
        }
    }

    pub(crate) fn dispatch_funding_wallet_screen(&mut self, w: &AppWindow, a: FundingWalletScreenAction) {
        match a {
            FundingWalletScreenAction::FundingChanged(a0) => self.on_funding_changed(w, a0.into()),
            FundingWalletScreenAction::FundingFile => self.on_funding_file(w),
            FundingWalletScreenAction::FundingUse => self.on_funding_use(w),
            // Hand-wired in `run()`; see the header.
            FundingWalletScreenAction::FundingScan => {}
        }
    }

    pub(crate) fn dispatch_export_psbt(&mut self, w: &AppWindow, a: ExportPsbtAction) {
        match a {
            ExportPsbtAction::PsbtSave => self.on_psbt_save(w),
            ExportPsbtAction::PsbtGotoImport => self.on_psbt_goto_import(w),
        }
    }

    pub(crate) fn dispatch_confirm(&mut self, w: &AppWindow, a: ConfirmAction) {
        match a {
            ConfirmAction::ConfirmBroadcast => self.on_confirm_broadcast(w),
        }
    }

    pub(crate) fn dispatch_coins(&mut self, w: &AppWindow, a: CoinsAction) {
        match a {
            CoinsAction::SpendingScanDeep => self.on_spending_scan_deep(w),
            CoinsAction::ConsolidateWalletOpen => self.on_consolidate_wallet_open(w),
            CoinsAction::SpendingConsolidateOpen => self.on_spending_consolidate_open(w),
        }
    }

    pub(crate) fn dispatch_account_picker(&mut self, w: &AppWindow, a: AccountPickerAction) {
        match a {
            AccountPickerAction::AccountsPage(a0) => self.on_accounts_page(w, a0),
            AccountPickerAction::PickAccount(a0) => self.on_pick_account(w, a0),
        }
    }

    pub(crate) fn dispatch_private_keys(&mut self, w: &AppWindow, a: PrivateKeysAction) {
        match a {
            PrivateKeysAction::PrivateSelect(a0) => self.on_private_select(w, a0.into()),
            PrivateKeysAction::PrivatePickNotebook(a0) => self.on_private_pick_notebook(w, a0),
            PrivateKeysAction::CopySecret(a0) => self.on_copy_secret(w, a0.as_str().into()),
        }
    }

    pub(crate) fn dispatch_quantum_keys(&mut self, w: &AppWindow, a: QuantumKeysAction) {
        match a {
            QuantumKeysAction::PqSetLevel(a0) => self.on_pq_set_level(w, a0.into()),
            QuantumKeysAction::PqCopyPublic => self.on_pq_copy_public(w),
            QuantumKeysAction::PqSavePublic => self.on_pq_save_public(w),
            QuantumKeysAction::PqImportPaste => self.on_pq_import_paste(w),
            QuantumKeysAction::PqImportFile => self.on_pq_import_file(w),
            QuantumKeysAction::PqImportSubmit => self.on_pq_import_submit(w),
            QuantumKeysAction::PqImportRemove => self.on_pq_import_remove(w),
            QuantumKeysAction::PqGenerate => self.on_pq_generate(w),
            QuantumKeysAction::PqImportedCopyPublic => self.on_pq_imported_copy_public(w),
        }
    }

    pub(crate) fn dispatch_activity(&mut self, w: &AppWindow, a: ActivityAction) {
        match a {
            ActivityAction::ActBumpOpen(a0, a1) => self.on_act_bump_open(w, a0.into(), a1),
        }
    }

    pub(crate) fn dispatch_onboarding(&mut self, w: &AppWindow, a: OnboardingAction) {
        match a {
            OnboardingAction::DoorImport => self.on_door_import(w),
            OnboardingAction::DoorCreate(a0) => self.on_door_create(w, a0),
            // Hand-wired in `run()`; see the header.
            OnboardingAction::RestoreSavedKey => {}
        }
    }

    pub(crate) fn dispatch_dice(&mut self, w: &AppWindow, a: DiceAction) {
        match a {
            DiceAction::DiceUndo => self.on_dice_undo(w),
            DiceAction::DiceContinue => self.on_dice_continue(w),
        }
    }

    pub(crate) fn dispatch_entropy_source(&mut self, w: &AppWindow, a: EntropySourceAction) {
        match a {
            EntropySourceAction::PickEntropySource(a0) => self.on_pick_entropy_source(w, a0.into()),
        }
    }

    pub(crate) fn dispatch_contacts(&mut self, w: &AppWindow, a: ContactsAction) {
        match a {
            ContactsAction::SyncContactsNow => self.on_sync_contacts_now(w),
            ContactsAction::PickContact(a0) => self.on_pick_contact(w, a0.into()),
            ContactsAction::ConfirmRemove(a0, a1) => self.on_confirm_remove(w, a0.into(), a1.into()),
            // Hand-wired in `run()`; see the header.
            ContactsAction::ContactScan => {}
        }
    }

    pub(crate) fn dispatch_funding_wallets(&mut self, w: &AppWindow, a: FundingWalletsAction) {
        match a {
            FundingWalletsAction::AddFundingWallet => self.on_add_funding_wallet(w),
            FundingWalletsAction::UseFundingWallet(a0) => self.on_use_funding_wallet(w, a0.into()),
            FundingWalletsAction::RemoveFundingWallet(a0) => self.on_remove_funding_wallet(w, a0.into()),
            FundingWalletsAction::RefreshFundingWallet(a0) => self.on_refresh_funding_wallet(w, a0.into()),
            FundingWalletsAction::FundRenameStart(a0, a1) => self.on_fund_rename_start(w, a0.into(), a1.into()),
        }
    }

    pub(crate) fn dispatch_import_signed_psbt(&mut self, w: &AppWindow, a: ImportSignedPsbtAction) {
        match a {
            ImportSignedPsbtAction::PsbtImportFile => self.on_psbt_import_file(w),
            // Hand-wired in `run()`; see the header.
            ImportSignedPsbtAction::PsbtImportScan => {}
        }
    }

    pub(crate) fn dispatch_notebooks(&mut self, w: &AppWindow, a: NotebooksAction) {
        match a {
            NotebooksAction::SettingsOpen => self.on_settings_open(w),
            NotebooksAction::OpenNotebook(a0) => self.on_open_notebook(w, a0),
            NotebooksAction::CreateNotebook => self.on_create_notebook(w),
            NotebooksAction::NbRenameStart(a0, a1) => self.on_nb_rename_start(w, a0, a1.into()),
            NotebooksAction::NbArchive(a0, a1) => self.on_nb_archive(w, a0, a1),
        }
    }
}

impl State {
    /// Execute the decision `graffito_shell::back_step` makes for the current
    /// `Ui` view (ported from `AppWindow.nav-back()`); returns whether back
    /// was handled. Caller (`Ui.nav-back` registration in `run()`) brackets
    /// this with `sync_in` / `sync_out`.
    ///
    /// Where the Slint function interleaved property writes with callbacks or
    /// the Compose callback, the pending writes are pushed to Slint first and
    /// the view re-read afterwards, so a handler sees exactly what it saw
    /// when the writes were immediate.
    ///
    /// `scan_cancel` is the shared scan-cancel flag that `Ui.cancel-scan`'s
    /// hand-written handler sets (this is the equivalent of invoking it).
    pub(crate) fn nav_back(&mut self, w: &AppWindow, scan_cancel: &std::sync::atomic::AtomicBool) -> bool {
        use graffito_shell::{back_step, BackOp, BackStep};
        match back_step(&self.view.ui) {
            BackStep::Reject => false,
            BackStep::Set(patches) => {
                for p in &patches {
                    p.apply(&mut self.view.ui);
                }
                true
            }
            BackStep::Invoke(a) => {
                self.back_invoke(w, a, scan_cancel);
                true
            }
            BackStep::Seq(ops) => {
                for op in ops {
                    match op {
                        BackOp::Set(p) => p.apply(&mut self.view.ui),
                        BackOp::Invoke(a) => {
                            self.sync_out(w);
                            self.sync_in(w);
                            self.back_invoke(w, a, scan_cancel);
                        }
                    }
                }
                true
            }
            BackStep::ComposeDefaultsReturn => {
                self.view.ui.screen = Route::Compose;
                self.sync_out(w);
                self.sync_in(w);
                // What `Compose.compose-defaults-return` is wired to.
                self.on_compose_defaults_return(w);
                true
            }
        }
    }

    fn back_invoke(&mut self, w: &AppWindow, a: UiAction, scan_cancel: &std::sync::atomic::AtomicBool) {
        if a == UiAction::CancelScan {
            // Same body as the hand-wired `Ui.cancel-scan` handler.
            scan_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            self.view.ui.scanning = false;
        } else {
            self.dispatch_ui(w, a);
        }
    }
}

/// Register `Ui.nav-back` (hand-wired: it returns a bool to Slint).
/// Re-entrancy: both Slint callers (the key handler and the
/// `changed nav-back-nonce` observer) run from the event loop, not under a
/// State borrow. If a borrow is ever outstanding (a handler parked in a
/// nested modal loop) the press is dropped and swallowed (true, never
/// retried; see the `Err` arm).
/// The key handler calls `Ui.back-logged(handled, Ui.screen)` right after,
/// so `sync_out` runs before this returns.
pub(crate) fn wire_nav_back(
    window: &AppWindow,
    st: &Rc<RefCell<State>>,
    scan_cancel: &Arc<std::sync::atomic::AtomicBool>,
) {
    let weak = window.as_weak();
    let sc = scan_cancel.clone();
    let st = st.clone();
    window.global::<Ui>().on_nav_back(move || {
        let w = weak.unwrap();
        match st.try_borrow_mut() {
            Ok(mut s) => {
                s.sync_in(&w);
                let handled = s.nav_back(&w, &sc);
                s.sync_out(&w);
                handled
            }
            // State is borrowed: a handler is parked in a nested modal loop
            // (e.g. a native file dialog). Drop the press: no retry and no
            // timer, because a deferred retry would spin the UI thread until
            // the dialog closes and then fire a stale back navigation.
            // Swallow (true), never false, which would let Android finish
            // the activity while the dialog is up.
            Err(_) => true,
        }
    });
}
