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

use crate::app::*;
use crate::{ShellTab, UiAction, ModalsAction, TermsAction, SettingsAction, BackupWordsAction, ImportKeyAction, QuizAction, HomeAction, NoteAction, ComposeAction, ChangeAction, PayFromAction, SweepAction, FundingWalletScreenAction, ExportPsbtAction, ConfirmAction, CoinsAction, AccountPickerAction, PrivateKeysAction, QuantumKeysAction, ActivityAction, OnboardingAction, DiceAction, EntropySourceAction, ContactsAction, FundingWalletsAction, ImportSignedPsbtAction, NotebooksAction, NbkAction};

impl State {
    pub fn dispatch_ui(&mut self, a: UiAction) {
        match a {
            UiAction::DiceRoll(face) => self.on_dice_roll(face),
            UiAction::DiceClear => self.on_dice_clear(),
            UiAction::SetIcloudBackup(enabled) => self.on_set_icloud_backup(enabled),
            UiAction::RefreshCloudBackup => self.on_refresh_cloud_backup(),
            UiAction::ConfirmRestore(network, account) => self.on_confirm_restore(network, account),
            UiAction::CancelRestore => {
                self.cancel_restore();
            }
            UiAction::PasteCompose => self.on_paste_compose(),
            UiAction::Refresh => self.on_refresh(),
            UiAction::CopyText(kind, text) => self.on_copy_text(kind.into(), text.as_str()),
            UiAction::SetCoinsSegment(seg) => self.on_set_coins_segment(seg.into()),
            UiAction::OpenActivity => self.on_open_activity(),
            UiAction::ActRetry(ref_id, is_note) => self.on_act_retry(ref_id.into(), is_note),
            UiAction::ActExplorer(url) => self.on_act_explorer(url.into()),
            UiAction::ConsolidateOpen => self.on_consolidate_open(),
            UiAction::StartRename(addr, name, synced) => self.on_start_rename(addr.into(), name.into(), synced),
            UiAction::CancelRename => self.on_cancel_rename(),
            UiAction::ContactPqSet(input) => self.on_contact_pq_set(input.into()),
            UiAction::ContactPqRemove => self.on_contact_pq_remove(),
            UiAction::CancelRemove => self.on_cancel_remove(),
            UiAction::RefreshCoins => self.on_refresh_coins(),
            UiAction::RefreshNotebooks => self.on_refresh_notebooks(),
            UiAction::ToggleFundExternal(on) => self.on_toggle_fund_external(on),
            UiAction::SetPayFrom(kind) => self.on_set_pay_from(kind.into()),
            UiAction::OpenFunding => self.on_open_funding(),
            UiAction::FundRenameCancel => self.on_fund_rename_cancel(),
            UiAction::FundingImportUr(text) => self.on_funding_import_ur(text.into()),
            UiAction::FundingClear => self.on_funding_clear(),
            UiAction::PsbtCopy => self.on_psbt_copy(),
            UiAction::PsbtLoaded(text) => self.on_psbt_loaded(text.into()),
            UiAction::PsbtBroadcast => self.on_psbt_broadcast(),
            UiAction::ConfirmCancel => self.on_confirm_cancel(),
            UiAction::AccountCancel => self.on_account_cancel(),
            UiAction::RevealHide => self.on_reveal_hide(),
            UiAction::PqReplaceConfirm => self.on_pq_replace_confirm(),
            UiAction::PqImportedHidePrivate => self.on_pq_imported_hide_private(),
            UiAction::CopyValue(value) => self.on_copy_value(value.into()),
            UiAction::GoHome => self.on_go_home(),
            UiAction::OpenNotebooks => self.on_open_notebooks(),
            UiAction::SelectTab(tab) => match tab {
                ShellTab::Notes => self.on_select_tab_notes(),
                ShellTab::Wallet => self.on_select_tab_wallet(),
                ShellTab::Settings => self.on_select_tab_settings(),
            },
            UiAction::OpenResetConfirm => self.on_open_reset_confirm(),
            UiAction::OpenPqExportPrivateConfirm => self.on_open_pq_export_private_confirm(),
            UiAction::OpenDiceClearConfirm => self.on_open_dice_clear_confirm(),
            UiAction::OpenPqBackupConfirm => self.on_open_pq_backup_confirm(),
            UiAction::NbRenameCancel => self.on_nb_rename_cancel(),
            UiAction::NotesLoadMore => self.on_notes_load_more(),
            UiAction::OpenQrZoom(target) => self.on_open_qr_zoom(target),
            UiAction::SetPublicKeyRowExpanded(i, e) => self.on_set_public_key_row_expanded(i, e),
            UiAction::SetCanAskToUnlock(can) => self.on_set_can_ask_to_unlock(can),
            UiAction::ImportQuestionAccept(question) => self.on_import_question_accept(question),
            UiAction::ImportQuestionCancel => self.on_import_question_cancel(),
            UiAction::ConfirmReplaceCloudBackup => self.on_confirm_replace_backup(),
            UiAction::RemoveOtherCloudBackup => self.on_remove_other_backup(),
            UiAction::ConfirmRemoveOtherCloudBackup => self.on_confirm_remove_other_backup(),
            UiAction::AnswerCloudBackupAsk(answer) => self.on_answer_backup_ask(answer),
            UiAction::KeepCloudBackupOff => self.on_keep_backup_off(),
            UiAction::CancelCloudBackupQuestion => self.on_cancel_backup_question(),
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

    pub fn dispatch_modals(&mut self, a: ModalsAction) {
        match a {
            ModalsAction::ActBumpRateChanged(rate_s) => self.on_act_bump_rate_changed(rate_s.into()),
            ModalsAction::ActBumpConfirm => self.on_act_bump_confirm(),
            ModalsAction::SaveRename(name) => self.on_save_rename(name.into()),
            ModalsAction::ContactPqFile => self.on_contact_pq_file(),
            ModalsAction::RemoveContact(addr) => self.on_remove_contact(addr.into()),
            ModalsAction::FundRenameSave(text) => self.on_fund_rename_save(text.into()),
            ModalsAction::ResetIdentity => self.on_reset_identity(),
            ModalsAction::OversizeBump => self.on_oversize_bump(),
            ModalsAction::PqCopyPrivate => self.on_pq_copy_private(),
            ModalsAction::PqSavePrivate => self.on_pq_save_private(),
            ModalsAction::PqReplaceCancel => self.on_pq_replace_cancel(),
            ModalsAction::PqImportedRevealPrivate => self.on_pq_imported_reveal_private(),
            ModalsAction::PqImportedCopyPrivate => self.on_pq_imported_copy_private(),
            ModalsAction::NbRenameSave(name) => self.on_nb_rename_save(name.into()),
        }
    }

    pub fn dispatch_terms(&mut self, a: TermsAction) {
        match a {
            TermsAction::AcceptTerms => self.on_accept_terms(),
        }
    }

    pub fn dispatch_settings(&mut self, a: SettingsAction) {
        match a {
            SettingsAction::OpenPqKeys => self.on_open_pq_keys(),
            SettingsAction::OpenInfo(a0) => self.on_open_info(a0.into()),
            SettingsAction::OpenSource => self.on_open_source(),
            SettingsAction::SweepOpen => self.on_sweep_open(),
            SettingsAction::OpenCoins => self.on_open_coins(),
            SettingsAction::SetSpendingEnabled(a0) => self.on_set_spending_enabled(a0),
            SettingsAction::SpendingRefresh => self.on_spending_refresh(),
            SettingsAction::SpendingSweepHere => self.on_spending_sweep_here(),
            SettingsAction::SetNetwork(a0) => self.on_set_network(a0.into()),
            SettingsAction::OpenAccountPicker => self.on_open_account_picker(),
            SettingsAction::SetChunk(a0) => self.on_set_chunk(a0.into()),
            SettingsAction::SetLocktime(a0, a1) => self.on_set_locktime(a0.into(), a1.into()),
            SettingsAction::SetNodePreset(a0) => self.on_set_node_preset(a0),
            SettingsAction::SetNodeCustom(a0) => self.on_set_node_custom(a0.into()),
            SettingsAction::SetNodeAddress(a0) => self.on_set_node_address(a0.into()),
            SettingsAction::SetNodeElectrumAddress(a0) => self.on_set_node_electrum_address(a0.into()),
            SettingsAction::SetNodeCoreCreds(a0, a1) => self.on_set_node_core_creds(a0.into(), a1.as_str()),
            SettingsAction::SetNodeCoreSaveCreds(a0) => self.on_set_node_core_save_creds(a0),
            SettingsAction::SetExplorerPreset(a0) => self.on_set_explorer_preset(a0),
            SettingsAction::SetExplorerCustom(a0) => self.on_set_explorer_custom(a0.into()),
            SettingsAction::RevealPublic => self.on_reveal_public(),
            SettingsAction::RevealPrivate => self.on_reveal_private(),
            SettingsAction::SetComposeDefaultVisibility(a0) => self.on_set_compose_default_visibility(a0.into()),
            SettingsAction::SetComposeDefaultFee(a0, a1) => self.on_set_compose_default_fee(a0.into(), a1.into()),
            SettingsAction::SetComposeDefaultGift(a0) => self.on_set_compose_default_gift(a0.into()),
            SettingsAction::SetComposeDefaultPayfrom(a0) => self.on_set_compose_default_payfrom(a0.into()),
            SettingsAction::SetComposeDefaultCoins(a0) => self.on_set_compose_default_coins(a0.into()),
            SettingsAction::SetComposeDefaultPqMlkem(a0) => self.on_set_compose_default_pq_mlkem(a0.into()),
            SettingsAction::SetBlockScreenshots(on) => self.on_set_block_screenshots(on),
            SettingsAction::SetAskToUnlock(on) => self.on_set_ask_to_unlock(on),
            SettingsAction::OpenContacts => self.on_open_contacts(),
        }
    }

    pub fn dispatch_backup_words(&mut self, a: BackupWordsAction) {
        match a {
            BackupWordsAction::BackupContinue => self.on_backup_continue(),
            BackupWordsAction::RegenerateWords => self.on_regenerate_words(),
        }
    }

    pub fn dispatch_import_key(&mut self, a: ImportKeyAction) {
        match a {
            // Borrowed from the action's `Secret`: no plain copy of the typed key.
            ImportKeyAction::ImportChanged(a0) => self.on_import_changed(a0.as_str()),
            ImportKeyAction::ImportConfirm(a0) => self.on_import_confirm(a0.as_str()),
            ImportKeyAction::ImportFile => self.on_import_file(),
            ImportKeyAction::PasteImport => self.on_paste_import(),
            // The Slint `run()` still hand-wires its own (see the header);
            // the native driver opens the overlay here, like the other scans.
            ImportKeyAction::ImportScan => {
                self.close_import_question();
                self.begin_scan(crate::ScanPurpose::ImportKey)
            }
        }
    }

    pub fn dispatch_quiz(&mut self, a: QuizAction) {
        match a {
            QuizAction::QuizSubmit(a0) => self.on_quiz_submit(a0.as_str()),
        }
    }

    pub fn dispatch_home(&mut self, a: HomeAction) {
        match a {
            HomeAction::OpenNote(a0) => self.on_open_note(a0.into()),
            HomeAction::OpenNoteWebUrl(a0) => self.on_open_note_web_url(a0.into()),
            HomeAction::ComposeOpen => self.on_compose_open(),
            HomeAction::ToggleSender(a0, a1) => self.on_toggle_sender(a0.into(), a1),
            HomeAction::ShowOnlySenders(keys) => self.on_show_only_senders(keys),
        }
    }

    pub fn dispatch_note(&mut self, a: NoteAction) {
        match a {
            NoteAction::UnlockNote => self.on_unlock_note(),
            NoteAction::OpenNoteWeb => self.on_open_note_web(),
            NoteAction::ReplyToNote => self.on_reply_to_note(),
            NoteAction::ReplyAllToNote => self.on_reply_all_to_note(),
        }
    }

    pub fn dispatch_compose(&mut self, a: ComposeAction) {
        match a {
            ComposeAction::PqGeneratePassphrase => self.on_pq_generate_passphrase(),
            ComposeAction::PqPassphraseCopy => self.on_pq_passphrase_copy(),
            ComposeAction::PqMlkemToggled(a0) => self.on_pq_mlkem_toggled(a0),
            ComposeAction::PqPwCostChanged(a0) => self.on_pq_pw_cost_changed(a0.into()),
            ComposeAction::PqPanelToggled(a0) => self.on_pq_panel_toggled(a0),
            ComposeAction::AddRecipientOpen => self.on_add_recipient_open(),
            ComposeAction::RemoveChip(a0) => self.on_remove_chip(a0.into()),
            ComposeAction::SetFeeTier(a0) => self.on_set_fee_tier(a0),
            ComposeAction::ComposeSend => self.on_compose_send(),
            ComposeAction::FundBuild => self.on_fund_build(),
            ComposeAction::SpendingComposeSend => self.on_spending_compose_send(),
            ComposeAction::OpenFundingScreen => self.on_open_funding_screen(),
            ComposeAction::ChangeOpen => self.on_change_open(),
            ComposeAction::ComposeSendMixed => self.on_compose_send_mixed(),
            ComposeAction::SetComposeLocktime(a0, a1) => self.on_set_compose_locktime(a0.into(), a1.into()),
            ComposeAction::SheetDone => self.on_compose_sheet_done(),
            ComposeAction::CardToggle => self.on_compose_card_toggle(),
            ComposeAction::CardRow(a0) => self.on_compose_card_row(a0.into()),
            ComposeAction::ChangeFee => self.on_compose_change_fee(),
            ComposeAction::AddFunds => self.on_compose_add_funds(),
            ComposeAction::ComposeResetOverrides => self.on_compose_reset_overrides(),
            ComposeAction::ComposeEditDefaults => self.on_compose_edit_defaults(),
            ComposeAction::SetComposeVisibility(a0) => self.on_set_compose_visibility(a0),
            ComposeAction::SetFeeRate(a0) => self.on_set_fee_rate(a0.into()),
            ComposeAction::SetComposeGift(a0) => self.on_set_compose_gift(a0.into()),
            ComposeAction::SetPassphraseEnabled(a0) => self.on_set_passphrase_enabled(a0),
            ComposeAction::ComposeDefaultsReturn => self.on_compose_defaults_return(),
            ComposeAction::PqPassphraseChanged(a0) => self.on_pq_passphrase_changed(a0.as_str().into()),
        }
    }

    pub fn dispatch_change(&mut self, a: ChangeAction) {
        match a {
            ChangeAction::ChangePick(a0) => self.on_change_pick(a0.into()),
            // The Slint app hand-wires this in `run()`; a native front end's
            // bridge decodes the frames (`graffito_shell::scan`).
            ChangeAction::ChangeScan => self.begin_scan(crate::ScanPurpose::Change),
        }
    }

    pub fn dispatch_pay_from(&mut self, a: PayFromAction) {
        match a {
            PayFromAction::ToggleCoin(a0, a1) => self.on_toggle_coin(a0.into(), a1.into()),
            PayFromAction::SetCoinStrategy(a0) => self.on_set_coin_strategy(a0),
            PayFromAction::FundingRefresh => self.on_funding_refresh(),
            PayFromAction::PayfromExpand(a0) => self.on_payfrom_expand(a0.into()),
            PayFromAction::RescanWallet(a0) => self.on_rescan_wallet(a0),
        }
    }

    pub fn dispatch_sweep(&mut self, a: SweepAction) {
        match a {
            SweepAction::SetSweepTier(a0) => self.on_set_sweep_tier(a0),
            SweepAction::SweepRateChanged => self.on_sweep_rate_changed(),
            SweepAction::ToggleSweepFundExternal(a0) => self.on_toggle_sweep_fund_external(a0),
            SweepAction::SweepSend => self.on_sweep_send(),
            SweepAction::SetSweepLocktime(a0, a1) => self.on_set_sweep_locktime(a0.into(), a1.into()),
        }
    }

    pub fn dispatch_funding_wallet_screen(&mut self, a: FundingWalletScreenAction) {
        match a {
            FundingWalletScreenAction::FundingChanged(a0) => self.on_funding_changed(a0.into()),
            FundingWalletScreenAction::FundingFile => self.on_funding_file(),
            FundingWalletScreenAction::FundingUse => self.on_funding_use(),
            FundingWalletScreenAction::FundingScan => self.begin_scan(crate::ScanPurpose::Funding),
        }
    }

    pub fn dispatch_export_psbt(&mut self, a: ExportPsbtAction) {
        match a {
            ExportPsbtAction::PsbtSave => self.on_psbt_save(),
            ExportPsbtAction::PsbtGotoImport => self.on_psbt_goto_import(),
        }
    }

    pub fn dispatch_confirm(&mut self, a: ConfirmAction) {
        match a {
            ConfirmAction::ConfirmBroadcast => self.on_confirm_broadcast(),
        }
    }

    pub fn dispatch_coins(&mut self, a: CoinsAction) {
        match a {
            CoinsAction::SpendingScanDeep => self.on_spending_scan_deep(),
            CoinsAction::ConsolidateWalletOpen => self.on_consolidate_wallet_open(),
            CoinsAction::SpendingConsolidateOpen => self.on_spending_consolidate_open(),
        }
    }

    pub fn dispatch_account_picker(&mut self, a: AccountPickerAction) {
        match a {
            AccountPickerAction::AccountsPage(a0) => self.on_accounts_page(a0),
            AccountPickerAction::ShowMoreAccounts => self.on_show_more_accounts(),
            AccountPickerAction::ShowMoreAccountsFrom(n) => self.on_show_more_accounts_from(n),
            AccountPickerAction::PickAccount(a0) => self.on_pick_account(a0),
        }
    }

    pub fn dispatch_private_keys(&mut self, a: PrivateKeysAction) {
        match a {
            PrivateKeysAction::PrivateSelect(a0) => self.on_private_select(a0.into()),
            PrivateKeysAction::PrivatePickNotebook(a0) => self.on_private_pick_notebook(a0),
            PrivateKeysAction::CopySecret(a0) => self.on_copy_secret(&a0),
        }
    }

    pub fn dispatch_quantum_keys(&mut self, a: QuantumKeysAction) {
        match a {
            QuantumKeysAction::PqSetLevel(a0) => self.on_pq_set_level(a0.into()),
            QuantumKeysAction::PqCopyPublic => self.on_pq_copy_public(),
            QuantumKeysAction::PqSavePublic => self.on_pq_save_public(),
            QuantumKeysAction::PqImportPaste => self.on_pq_import_paste(),
            QuantumKeysAction::PqImportFile => self.on_pq_import_file(),
            QuantumKeysAction::PqImportSubmit => self.on_pq_import_submit(),
            QuantumKeysAction::PqImportRemove => self.on_pq_import_remove(),
            QuantumKeysAction::PqGenerate => self.on_pq_generate(),
            QuantumKeysAction::PqImportedCopyPublic => self.on_pq_imported_copy_public(),
        }
    }

    pub fn dispatch_activity(&mut self, a: ActivityAction) {
        match a {
            ActivityAction::ActBumpOpen(a0, a1) => self.on_act_bump_open(a0.into(), a1),
        }
    }

    pub fn dispatch_onboarding(&mut self, a: OnboardingAction) {
        if self.create_waits_for_person(&a) {
            return;
        }
        match a {
            // Every Welcome door passes Welcome's gate first (refused while
            // busy, answered with a status; off Welcome, silently); see
            // `welcome_refused`.
            OnboardingAction::DoorImport => self.welcome_import(),
            OnboardingAction::DoorCreate(a0) => {
                self.welcome_create("door-create", |s| s.on_door_create(a0));
            }
            OnboardingAction::DoorCreateDevice(a0) => {
                self.welcome_create("door-create-device", |s| s.on_door_create_device(a0));
            }
            OnboardingAction::DoorCreateDice(a0) => {
                self.welcome_create("door-create-dice", |s| s.on_door_create_dice(a0));
            }
            OnboardingAction::DoorCreateWithSalt(a0) => {
                self.welcome_create("door-create-with-salt", |s| s.on_door_create_with_salt(a0));
            }
            OnboardingAction::DoorCreateDiceMixed => {
                self.welcome_create("door-create-dice-mixed", |s| s.on_door_create_dice_mixed());
            }
            OnboardingAction::KeyLostAcknowledgeReplace | OnboardingAction::CreateAcknowledgeReplace => {
                self.on_create_acknowledge_replace()
            }
            // Hand-wired in `run()`; see the header.
            OnboardingAction::RestoreSavedKey => {}
        }
    }

    pub fn dispatch_dice(&mut self, a: DiceAction) {
        match a {
            DiceAction::DiceUndo => self.on_dice_undo(),
            DiceAction::DiceContinue => self.on_dice_continue(),
            DiceAction::DiceUseOnly => self.on_dice_mode(crate::DiceMode::DiceOnly),
            DiceAction::DiceUseMixed => self.on_dice_mode(crate::DiceMode::Mixed),
        }
    }

    pub fn dispatch_entropy_source(&mut self, a: EntropySourceAction) {
        match a {
            EntropySourceAction::PickEntropySource(a0) => {
                let kind: String = a0.into();
                // A create action of its own, accepted only on the
                // entropy-source screen. Off it the pick is a silent no-op,
                // on Welcome too: iOS "Roll dice" sends `DoorCreate` and this
                // pick together, so a pick lands on Welcome only when the
                // door was refused, and the door's answer already said why
                // (one user action, one answer). On its screen while Welcome
                // is busy it is refused, answered, with a status.
                if self.view.ui.screen != Route::EntropySource {
                    println!("cb: welcome refused route action=pick-entropy-source");
                } else if self.welcome_busy != WelcomeBusy::Idle {
                    println!("cb: welcome refused busy action=pick-entropy-source");
                    self.refuse_answered(crate::copy::WELCOME_BUSY_STATUS);
                } else {
                    self.welcome_busy = WelcomeBusy::Running;
                    self.answer_welcome(|s| s.on_pick_entropy_source(kind));
                }
            }
        }
    }

    pub fn dispatch_contacts(&mut self, a: ContactsAction) {
        match a {
            ContactsAction::SyncContactsNow => self.on_sync_contacts_now(),
            ContactsAction::PickContact(a0) => self.on_pick_contact(a0.into()),
            ContactsAction::ConfirmRemove(a0, a1) => self.on_confirm_remove(a0.into(), a1.into()),
            ContactsAction::ContactScan => self.begin_scan(crate::ScanPurpose::Contact),
        }
    }

    pub fn dispatch_funding_wallets(&mut self, a: FundingWalletsAction) {
        match a {
            FundingWalletsAction::AddFundingWallet => self.on_add_funding_wallet(),
            FundingWalletsAction::UseFundingWallet(a0) => self.on_use_funding_wallet(a0.into()),
            FundingWalletsAction::RemoveFundingWallet(a0) => self.on_remove_funding_wallet(a0.into()),
            FundingWalletsAction::RefreshFundingWallet(a0) => self.on_refresh_funding_wallet(a0.into()),
            FundingWalletsAction::FundRenameStart(a0, a1) => self.on_fund_rename_start(a0.into(), a1.into()),
        }
    }

    pub fn dispatch_import_signed_psbt(&mut self, a: ImportSignedPsbtAction) {
        match a {
            ImportSignedPsbtAction::PsbtImportFile => self.on_psbt_import_file(),
            ImportSignedPsbtAction::PsbtImportScan => self.begin_scan(crate::ScanPurpose::SignedPsbt),
        }
    }

    /// The new notebooks. Nothing answers yet: every action is taken and changes nothing, also
    /// with `BootOptions::new_notebooks`. The list is written out, so that a new one is seen here.
    pub fn dispatch_nbk(&mut self, a: NbkAction) {
        match a {
            NbkAction::RefreshList
            | NbkAction::Unlock
            | NbkAction::Open(_)
            | NbkAction::Create(_)
            | NbkAction::RenameStart(_)
            | NbkAction::Archive(..)
            | NbkAction::Refresh
            | NbkAction::SearchAgain(_)
            | NbkAction::AddBitcoin
            | NbkAction::UseOldAddress
            | NbkAction::GiveUp(_)
            | NbkAction::ToldOfLost(_)
            | NbkAction::ToldOfCards(_)
            | NbkAction::LetGoMissing(..)
            | NbkAction::NameCard(_)
            | NbkAction::WriteNote
            | NbkAction::AddContact(_)
            | NbkAction::AddAddress(_)
            | NbkAction::RemoveRecipient(_)
            | NbkAction::RecipientSats(..)
            | NbkAction::SetReaders(_)
            | NbkAction::NoteText(_)
            | NbkAction::PasswordOn(_)
            | NbkAction::NotePassword(_)
            | NbkAction::PasswordCost(_)
            | NbkAction::BringCard(_)
            | NbkAction::FeeSpeed(_)
            | NbkAction::FeeRate(_)
            | NbkAction::AskForCard(_)
            | NbkAction::ReviewNote
            | NbkAction::Send(_)
            | NbkAction::Answer(..)
            | NbkAction::SendAgain(_)
            | NbkAction::Faster(_)
            | NbkAction::OwnCard
            | NbkAction::SaveCardFile
            | NbkAction::RecordCard(..)
            | NbkAction::CardName(_)
            | NbkAction::ReviewCard
            | NbkAction::CardSettings
            | NbkAction::SetSenderProof(_)
            | NbkAction::AnswerCard(..)
            | NbkAction::Contacts
            | NbkAction::AddContactCard(_)
            | NbkAction::CardText(_)
            | NbkAction::CardFile
            | NbkAction::ContactName(_)
            | NbkAction::AddCard(..)
            | NbkAction::OpenContact(_)
            | NbkAction::SaveContactName(_)
            | NbkAction::RemoveContact(_)
            | NbkAction::CompareWords(_)
            | NbkAction::WordsSaid(..)
            | NbkAction::AnswerContact(..)
            | NbkAction::WriteTo(_)
            | NbkAction::OpenNote(_)
            | NbkAction::AboutSender(..)
            | NbkAction::LookAtSenderCard(_)
            | NbkAction::PickSender(..)
            | NbkAction::MarkVerified(..)
            | NbkAction::MarkFrom(..)
            | NbkAction::Unmark(_)
            | NbkAction::CloseNotebook
            | NbkAction::CloseToNotebook(_)
            | NbkAction::CloseToAddress(_)
            | NbkAction::ReviewClose
            | NbkAction::ReceivedSats
            | NbkAction::MoveReceived
            | NbkAction::SendStep(_)
            | NbkAction::AllBitcoin
            | NbkAction::OpenWithPassword(..) => {}
        }
    }

    pub fn dispatch_notebooks(&mut self, a: NotebooksAction) {
        match a {
            NotebooksAction::SettingsOpen => self.on_settings_open(),
            NotebooksAction::OpenNotebook(a0) => self.on_open_notebook(a0),
            NotebooksAction::CreateNotebook => self.on_create_notebook(),
            NotebooksAction::NbRenameStart(a0, a1) => self.on_nb_rename_start(a0, a1.into()),
            NotebooksAction::NbArchive(a0, a1) => self.on_nb_archive(a0, a1),
        }
    }
}

impl State {
    /// Back from a page of cards, contacts, one note or closing takes with it what was typed or pasted
    /// there: the next time the page starts anew.
    fn forget_typed_nbk(&mut self, page: Route) {
        let v = &mut self.view;
        match page {
            Route::NbkRecordCard => *v.nbk_record_card = Default::default(),
            Route::NbkAddContact => *v.nbk_add_contact = Default::default(),
            Route::NbkContact => *v.nbk_contact = Default::default(),
            Route::NbkNotePage => *v.nbk_note_page = Default::default(),
            Route::NbkClose => *v.nbk_close = Default::default(),
            _ => {}
        }
    }

    /// Execute the decision `crate::back_step` makes for the current
    /// `Ui` view (ported from `AppWindow.nav-back()`); returns whether back
    /// was handled. Caller (`Ui.nav-back` registration in `run()`) brackets
    /// this with `sync_in` / `sync_out`.
    ///
    /// Where the Slint function interleaved property writes with callbacks or
    /// the Compose callback, the pending writes are pushed to Slint first and
    /// the view re-read afterwards, so a handler sees exactly what it saw
    /// when the writes were immediate.
    ///
    /// `flush` is the adapter's `sync_out` + `sync_in` pair, run wherever the
    /// Slint function interleaved writes with callbacks.
    ///
    /// `scan_cancel` is the shared scan-cancel flag that `Ui.cancel-scan`'s
    /// hand-written handler sets (this is the equivalent of invoking it).
    pub fn nav_back(&mut self, scan_cancel: &std::sync::atomic::AtomicBool, flush: &mut dyn FnMut(&mut State)) -> bool {
        let from = self.view.ui.screen;
        let managing = self.managing_contacts();
        let moved = self.nav_back_step(scan_cancel, flush);
        if moved {
            // Leaving the import screen drops its notice; leaving the create
            // flow back to Welcome spends the user's own randomness.
            if from == Route::ImportKey && self.view.ui.screen != Route::ImportKey {
                self.view.import_key.import_notice = "".into();
            }
            if from == Route::BackupWords && self.view.ui.screen == Route::Onboarding {
                self.view.backup_words.entropy_salt = "".into();
                // Nothing resumes this phrase (every door stages a new one),
                // so it and its grid copies go now.
                self.clear_pending_mnemonic();
            }
            // Back on Welcome from a create or the import: a new key over the
            // saved one starts with the question again.
            if self.view.ui.screen == Route::Onboarding {
                self.forget_replace_consent();
            }
            if from != self.view.ui.screen {
                self.forget_typed_nbk(from);
            }
            // Leaving Quantum keys drops its two secret fields: a pasted
            // private key and the extra entropy (both zeroize on drop).
            if from == Route::QuantumKeys && self.view.ui.screen != Route::QuantumKeys {
                self.clear_pq_secret_fields();
                // Opened from Compose: the key may have been added or removed.
                if self.view.ui.screen == Route::Compose {
                    self.refresh_compose();
                }
            }
            // What a scan could not say in Contacts, where its status is the address field's.
            if managing && self.view.ui.screen == Route::Settings {
                self.view.ui.status = std::mem::take(&mut self.contacts_scan_failed);
            }
            // Back keeps the status; a scan's own does not belong on Settings.
            self.settle_settings_status();
        }
        moved
    }

    fn nav_back_step(&mut self, scan_cancel: &std::sync::atomic::AtomicBool, flush: &mut dyn FnMut(&mut State)) -> bool {
        use crate::{back_step, BackOp, BackStep};
        match back_step(&self.view.ui) {
            BackStep::Reject => false,
            BackStep::Set(patches) => {
                for p in &patches {
                    p.apply(&mut self.view.ui);
                }
                true
            }
            BackStep::Invoke(a) => {
                self.back_invoke(a, scan_cancel);
                true
            }
            BackStep::Seq(ops) => {
                for op in ops {
                    match op {
                        BackOp::Set(p) => p.apply(&mut self.view.ui),
                        BackOp::Invoke(a) => {
                            flush(self);
                            self.back_invoke(a, scan_cancel);
                        }
                    }
                }
                true
            }
            BackStep::ComposeDefaultsReturn => {
                self.view.ui.screen = Route::Compose;
                flush(self);
                // What `Compose.compose-defaults-return` is wired to.
                self.on_compose_defaults_return();
                true
            }
        }
    }

    fn back_invoke(&mut self, a: UiAction, scan_cancel: &std::sync::atomic::AtomicBool) {
        if a == UiAction::CancelScan {
            // Same body as the hand-wired `Ui.cancel-scan` handler.
            scan_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            self.view.ui.scanning = false;
            self.view.modals.scan_purpose = None;
        } else {
            self.dispatch_ui(a);
        }
    }
}

#[cfg(test)]
mod select_tab_tests {
    use super::*;
    use crate::{Action, Route, ShellTab, TestHost};
    use app_core::notes_core::Network;
    use std::collections::HashMap;
    use std::sync::Arc;

    fn stub() -> State {
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new())
    }

    /// Run `Ui.nav-back` the way the Slint app does.
    fn back(st: &mut State) -> bool {
        st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {})
    }

    fn select(from: Route, tab: ShellTab) -> Route {
        let mut st = stub();
        st.view.ui.screen = from;
        st.dispatch_ui(UiAction::SelectTab(tab));
        st.view.ui.screen
    }

    /// Contract: a stub `State` can never reach the real keychain. Runs the
    /// handlers that call `keychain::` and then every entry point directly,
    /// WITHOUT GRAFFITO_KEYCHAIN_MEMORY, and asserts no real-backend path ran
    /// anywhere in this test binary (the counter is process-wide, so any other
    /// test that escaped the in-memory backend fails this one too).
    #[test]
    fn a_stub_state_never_reaches_the_real_keychain() {
        use graffito_platform::keychain;
        assert!(
            std::env::var("GRAFFITO_KEYCHAIN_MEMORY").is_err(),
            "run this test with the env switch unset: the stub alone must be hermetic"
        );
        let mut st = stub();
        let dir = crate::app::test_dir::test_dir("hermetic-keychain");
        st.data_dir = dir.clone(); // reset-identity saves config; keep it out of the cwd
        assert!(graffito_platform::memory_keychain_forced());
        // Handlers that reach keychain:: (settings entry, node handlers, reset).
        st.dispatch_ui(UiAction::SelectTab(ShellTab::Settings));
        st.on_set_node_preset(0);
        st.on_open_reset_confirm();
        st.on_reset_identity();
        // Every entry point directly.
        let _ = keychain::identity_exists("hermetic-probe");
        let _ = keychain::is_synced("hermetic-probe");
        let _ = keychain::load_secret_protected("hermetic-probe", "");
        let _ = keychain::load_secret_gated("hermetic-probe", "");
        let _ = keychain::reveal_secret("hermetic-probe", "");
        keychain::store_secret_protected("hermetic-probe", "x", false).unwrap();
        assert_eq!(keychain::load_secret_protected("hermetic-probe", "").unwrap().as_ref().map(|s| s.as_str()), Some("x"));
        keychain::delete_secret("hermetic-probe").unwrap();
        keychain::store_rpc_creds("regtest", &crate::app::node_url_tests::old_login("u", "p")).unwrap();
        assert!(keychain::load_rpc_creds("regtest").unwrap().is_some());
        keychain::delete_rpc_creds("regtest").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(graffito_platform::real_keychain_calls(), 0, "a stub State reached the real keychain");
        #[cfg(target_vendor = "apple")]
        assert!(graffito_platform::forced_keychain_hits() > 0, "nothing was diverted: the probe did not run");
    }

    #[test]
    fn select_notes_lands_on_the_notebook_list() {
        for from in [Route::Home, Route::Coins, Route::Settings, Route::Notebooks] {
            assert_eq!(select(from, ShellTab::Notes), Route::Notebooks, "from {from:?}");
        }
    }

    #[test]
    fn select_wallet_lands_on_coins() {
        for from in [Route::Notebooks, Route::Home, Route::Settings, Route::Coins] {
            assert_eq!(select(from, ShellTab::Wallet), Route::Coins, "from {from:?}");
        }
    }

    #[test]
    fn select_settings_lands_on_settings() {
        for from in [Route::Notebooks, Route::Home, Route::Coins] {
            assert_eq!(select(from, ShellTab::Settings), Route::Settings, "from {from:?}");
        }
    }

    #[test]
    fn open_reset_confirm_opens_the_modal_and_back_closes_it() {
        let mut st = stub();
        st.view.ui.screen = Route::Settings;
        st.dispatch_ui(UiAction::OpenResetConfirm);
        assert!(st.view.ui.show_reset_confirm);
        assert!(crate::open_modals(&st.view).contains(&crate::Modal::ResetConfirm));
        assert_eq!(st.view.ui.screen, Route::Settings, "the modal does not navigate");
        assert_eq!(
            crate::back_step(&st.view.ui),
            crate::BackStep::Set(vec![crate::UiPatch::ShowResetConfirm(false)])
        );
    }

    #[test]
    fn open_pq_export_private_confirm_opens_the_warning() {
        let mut st = stub();
        st.view.ui.screen = Route::QuantumKeys;
        st.dispatch_ui(UiAction::OpenPqExportPrivateConfirm);
        assert!(st.view.ui.pq_show_export_private_confirm);
        assert!(crate::open_modals(&st.view).contains(&crate::Modal::PqExportPrivateConfirm));
        assert_eq!(st.view.ui.screen, Route::QuantumKeys);
        // NavBack closes the dialog and stays on the screen.
        assert_eq!(
            crate::back_step(&st.view.ui),
            crate::BackStep::Seq(vec![
                crate::BackOp::Invoke(UiAction::PqImportedHidePrivate),
                crate::BackOp::Set(crate::UiPatch::PqShowExportPrivateConfirm(false)),
            ])
        );
        assert!(back(&mut st));
        assert!(!st.view.ui.pq_show_export_private_confirm);
        assert_eq!(st.view.ui.screen, Route::QuantumKeys);
    }

    #[test]
    fn open_dice_clear_confirm_opens_the_modal() {
        let mut st = stub();
        st.view.ui.screen = Route::Dice;
        st.dispatch_ui(UiAction::OpenDiceClearConfirm);
        assert!(st.view.ui.show_dice_clear_confirm);
        assert!(crate::open_modals(&st.view).contains(&crate::Modal::DiceClearConfirm));
        assert_eq!(st.view.ui.screen, Route::Dice);
        // Discard: the one action both clears the rolls and closes the dialog.
        st.keys.dice_rolls = zeroize::Zeroizing::new("123456".to_string());
        st.dispatch_ui(UiAction::DiceClear);
        assert!(!st.view.ui.show_dice_clear_confirm, "DiceClear must close the confirmation");
        assert!(st.keys.dice_rolls.is_empty());
    }

    #[test]
    fn open_pq_backup_confirm_opens_the_modal() {
        let mut st = stub();
        st.view.ui.screen = Route::QuantumKeys;
        st.dispatch_ui(UiAction::OpenPqBackupConfirm);
        assert!(st.view.ui.pq_show_backup_confirm);
        assert!(crate::open_modals(&st.view).contains(&crate::Modal::PqBackupConfirm));
        assert_eq!(st.view.ui.screen, Route::QuantumKeys);
        assert_eq!(
            crate::back_step(&st.view.ui),
            crate::BackStep::Set(vec![crate::UiPatch::PqShowBackupConfirm(false)])
        );
        assert!(back(&mut st));
        assert!(!st.view.ui.pq_show_backup_confirm);
        assert_eq!(st.view.ui.screen, Route::QuantumKeys);
    }

    #[test]
    fn select_tab_wipes_a_private_key_reveal() {
        let mut st = stub();
        st.view.ui.screen = Route::PrivateKeys;
        st.view.private_keys.reveal_private_value = "invented-secret".into();
        st.view.private_keys.reveal_private_qr = crate::qr::secret_qr_matrix("invented-secret");
        st.view.private_keys.reveal_word_list = ["one", "two"].iter().map(|w| w.to_string()).collect();
        st.dispatch_ui(UiAction::SelectTab(ShellTab::Notes));
        assert_eq!(st.view.ui.screen, Route::Notebooks);
        assert!(st.view.private_keys.reveal_private_value.is_empty());
        assert_eq!(st.view.private_keys.reveal_private_qr, Default::default());
        assert!(st.view.private_keys.reveal_word_list.is_empty());
    }

    #[test]
    fn select_tab_wipes_the_quantum_key_dialogs() {
        for tab in [ShellTab::Notes, ShellTab::Wallet, ShellTab::Settings] {
            let mut st = stub();
            st.view.ui.screen = Route::QuantumKeys;
            st.view.modals.pq_imported_private_value = "invented-armor".into();
            st.view.modals.pq_imported_private_qr = crate::qr::secret_qr_matrix("invented-armor");
            st.view.ui.pq_show_backup_confirm = true;
            st.view.ui.pq_show_replace_confirm = true;
            st.view.ui.pq_show_export_private_confirm = true;
            st.dispatch_ui(UiAction::SelectTab(tab));
            assert!(st.view.modals.pq_imported_private_value.is_empty(), "{tab:?}");
            assert_eq!(st.view.modals.pq_imported_private_qr, Default::default(), "{tab:?}");
            assert!(!st.view.ui.pq_show_backup_confirm && !st.view.ui.pq_show_replace_confirm, "{tab:?}");
            assert!(!st.view.ui.pq_show_export_private_confirm, "{tab:?}");
        }
    }

    /// Quantum keys with a pasted key (the shell's own Paste, from the host
    /// clipboard) and typed extra entropy (the input path the native UIs use).
    fn quantum_keys_with_secret_fields() -> (State, Arc<TestHost>) {
        let host = Arc::new(TestHost::new());
        let mut st =
            State::stub(host.clone(), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        st.view.ui.screen = Route::QuantumKeys;
        host.set_clipboard("FIXTURE-NOT-A-KEY-pasted-quantum-private");
        st.dispatch_quantum_keys(crate::QuantumKeysAction::PqImportPaste);
        crate::ViewInput::PqGenExtra(crate::Secret::from("invented dice 123456")).apply(&mut st.view);
        assert!(!st.view.quantum_keys.pq_import_text.is_empty(), "precondition: the paste landed");
        assert!(!st.view.quantum_keys.pq_gen_extra.is_empty(), "precondition: the entropy landed");
        (st, host)
    }

    #[test]
    fn back_from_quantum_keys_wipes_its_secret_fields() {
        let (mut st, _host) = quantum_keys_with_secret_fields();
        assert!(back(&mut st));
        assert_eq!(st.view.ui.screen, Route::Settings);
        assert!(st.view.quantum_keys.pq_import_text.is_empty(), "pasted key survived back");
        assert!(st.view.quantum_keys.pq_gen_extra.is_empty(), "extra entropy survived back");
    }

    #[test]
    fn back_inside_quantum_keys_keeps_the_fields() {
        // Back that only closes a dialog does not leave the screen: the
        // half-typed import stays (negative control for the wipe above).
        let (mut st, _host) = quantum_keys_with_secret_fields();
        st.view.ui.pq_show_backup_confirm = true;
        assert!(back(&mut st));
        assert_eq!(st.view.ui.screen, Route::QuantumKeys);
        assert!(!st.view.quantum_keys.pq_import_text.is_empty());
        assert!(!st.view.quantum_keys.pq_gen_extra.is_empty());
    }

    #[test]
    fn select_tab_from_quantum_keys_wipes_its_secret_fields() {
        for tab in [ShellTab::Notes, ShellTab::Wallet, ShellTab::Settings] {
            let (mut st, _host) = quantum_keys_with_secret_fields();
            st.dispatch_ui(UiAction::SelectTab(tab));
            assert_ne!(st.view.ui.screen, Route::QuantumKeys, "{tab:?}");
            assert!(st.view.quantum_keys.pq_import_text.is_empty(), "{tab:?}: pasted key survived");
            assert!(st.view.quantum_keys.pq_gen_extra.is_empty(), "{tab:?}: extra entropy survived");
        }
    }

    const ABANDON: &str =
        "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

    #[test]
    fn pick_notebook_shows_the_picked_notebooks_key() {
        let mut st = stub();
        st.view.ui.screen = Route::PrivateKeys;
        st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::SessionOnly);
        st.dispatch_private_keys(crate::PrivateKeysAction::PrivateSelect("wif".into()));
        assert_eq!(st.view.ui.reveal_private_format.as_str(), "wif");
        for index in [0i32, 1] {
            st.dispatch_private_keys(crate::PrivateKeysAction::PrivatePickNotebook(index));
            let want = app_core::keyexport::export_formats(ABANDON, Network::Regtest, st.account, index as u32)
                .unwrap()
                .leaf_wif
                .unwrap();
            assert_eq!(st.view.private_keys.reveal_private_value.as_str(), want.as_str(), "index {index}");
            assert_eq!(st.view.private_keys.reveal_private_qr, crate::qr::secret_qr_matrix(&want), "index {index}");
        }
    }

    /// The Android `WaveSixRealModeTest` key (a public BIP-39 test vector,
    /// not a wallet) and the regtest WIF of its notebook 1 that test pins.
    const WAVE6_MNEMONIC: &str = "scheme spot photo card baby mountain device kick cradle pact join borrow";
    const WAVE6_NB1_WIF: &str = "cPQhPePrcLHM9NvYrJj6F7S9hsSq91kq6u6CxrsNJTg5Qg8NLhWU";

    #[test]
    fn wave_six_android_vector_matches_an_independent_bip86_derivation() {
        use app_core::bitcoin::bip32::{DerivationPath, Xpriv};
        use app_core::bitcoin::secp256k1::Secp256k1;
        use std::str::FromStr;
        let m = bip39::Mnemonic::parse(WAVE6_MNEMONIC).unwrap();
        let secp = Secp256k1::new();
        let master = Xpriv::new_master(app_core::bitcoin::Network::Regtest, &m.to_seed("")).unwrap();
        let leaf = master.derive_priv(&secp, &DerivationPath::from_str("m/86'/1'/0'/0/1").unwrap()).unwrap();
        let wif = app_core::bitcoin::PrivateKey::new(leaf.private_key, app_core::bitcoin::Network::Regtest).to_wif();
        assert_eq!(wif, WAVE6_NB1_WIF);
        // And the screen shows exactly that for notebook 1 (account 0).
        let mut st = stub();
        assert_eq!(st.account, 0);
        st.keys.material.set(WAVE6_MNEMONIC.to_string().into(), SeedOrigin::SessionOnly);
        st.dispatch_private_keys(crate::PrivateKeysAction::PrivateSelect("wif".into()));
        st.dispatch_private_keys(crate::PrivateKeysAction::PrivatePickNotebook(1));
        assert_eq!(st.view.private_keys.reveal_private_value.as_str(), WAVE6_NB1_WIF);
    }

    #[test]
    fn pick_notebook_whose_derive_fails_clears_the_previous_key() {
        let mut st = stub();
        st.view.ui.screen = Route::PrivateKeys;
        st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::SessionOnly);
        st.dispatch_private_keys(crate::PrivateKeysAction::PrivateSelect("hex".into()));
        st.dispatch_private_keys(crate::PrivateKeysAction::PrivatePickNotebook(0));
        assert!(!st.view.private_keys.reveal_private_value.is_empty(), "precondition: notebook 0's key is shown");
        // The session material is gone (the derive for the next pick fails):
        // notebook 0's key must not stay on screen under notebook 1's row.
        st.keys.material.clear();
        st.dispatch_private_keys(crate::PrivateKeysAction::PrivatePickNotebook(1));
        assert_eq!(st.view.private_keys.reveal_nb_index, 1);
        assert!(st.view.private_keys.reveal_private_value.is_empty(), "previous notebook's key still shown");
        assert_eq!(st.view.private_keys.reveal_private_qr, Default::default(), "previous notebook's QR still shown");
    }

    #[test]
    fn copy_secret_hands_the_secret_to_the_sensitive_clipboard() {
        let host = Arc::new(TestHost::new());
        let mut st =
            State::stub(host.clone(), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        st.dispatch_private_keys(crate::PrivateKeysAction::CopySecret(crate::Secret::from("FIXTURE-NOT-A-KEY")));
        assert!(
            host.calls().contains(&crate::HostCall::SetClipboardSecret("FIXTURE-NOT-A-KEY".len())),
            "{:?}",
            host.calls()
        );
    }

    /// Review sequence 1: Notebooks -> Wallet -> Settings -> back.
    #[test]
    fn notebooks_wallet_settings_back_lands_on_notebooks_with_settings_loaded() {
        let mut st = stub();
        st.view.ui.screen = Route::Notebooks;
        st.dispatch_ui(UiAction::SelectTab(ShellTab::Wallet));
        assert_eq!(st.view.ui.screen, Route::Coins);
        assert!(!st.view.settings.node_core_save_creds, "precondition: settings not loaded yet");
        st.dispatch_ui(UiAction::SelectTab(ShellTab::Settings));
        assert_eq!(st.view.ui.screen, Route::Settings);
        assert_eq!(st.view.ui.return_screen, Route::Notebooks, "whichever tab it came from");
        assert!(st.view.settings.node_core_save_creds, "the Settings fields were loaded by the entry");
        assert!(back(&mut st));
        assert_eq!(st.view.ui.screen, Route::Notebooks);
    }

    /// Review sequence 2: fresh -> Wallet -> back (no unloaded Settings).
    #[test]
    fn wallet_tab_root_back_goes_to_the_notebook_list() {
        let mut st = stub();
        st.view.ui.screen = Route::Notebooks;
        st.dispatch_ui(UiAction::SelectTab(ShellTab::Wallet));
        assert_eq!(st.view.ui.screen, Route::Coins);
        assert!(back(&mut st));
        assert_eq!(st.view.ui.screen, Route::Notebooks);
        assert!(!st.view.settings.node_core_save_creds, "back did not pass through Settings");
    }

    /// Coins opened from Settings (not as a tab) still goes back to Settings.
    #[test]
    fn coins_from_settings_still_goes_back_to_settings() {
        let mut st = stub();
        st.view.ui.screen = Route::Settings;
        st.view.ui.return_screen = Route::Notebooks;
        st.dispatch_settings(crate::SettingsAction::OpenCoins);
        assert_eq!(st.view.ui.screen, Route::Coins);
        assert!(back(&mut st));
        assert_eq!(st.view.ui.screen, Route::Settings);
    }

    #[test]
    fn set_node_preset_records_the_selected_index() {
        let mut st = stub();
        st.dispatch_settings(crate::SettingsAction::SetNodePreset(0));
        assert_eq!(st.view.ui.node_index, 0);
        st.dispatch_settings(crate::SettingsAction::SetNodePreset(2));
        assert_eq!(st.view.ui.node_index, 2);
    }

    #[test]
    fn select_tab_is_a_plain_ui_action() {
        let a: Action = UiAction::SelectTab(ShellTab::Wallet).into();
        assert_eq!(a, Action::Ui(UiAction::SelectTab(ShellTab::Wallet)));
    }

    #[test]
    fn fee_refusal_sets_flag_and_copy_other_rejections_do_not() {
        let mut st = stub();
        let base = "bitcoind+http://127.0.0.1:8332";
        st.view.ui.status = crate::app::util::broadcast_refused("Could not publish", "http: 400: min relay fee not met, 300 < 1000", base, None, "");
        st.refresh_status_flags();
        assert!(st.view.ui.status_fee_too_low);
        assert!(st.view.ui.status.contains("Your node turned this note down because the fee is too low."));
        assert!(st.view.ui.status.contains("Go back and choose a higher fee."));
        // Replaced by a different rejection: flag clears.
        st.view.ui.status = crate::app::util::broadcast_refused("Could not publish", "http: 400: missingorspent", base, None, "");
        st.refresh_status_flags();
        assert!(!st.view.ui.status_fee_too_low);
        // Cleared status: flag clears.
        st.view.ui.status = format!("Could not publish: {}", crate::copy::NODE_FEE_TOO_LOW);
        st.refresh_status_flags();
        assert!(st.view.ui.status_fee_too_low);
        st.view.ui.status.clear();
        st.refresh_status_flags();
        assert!(!st.view.ui.status_fee_too_low);
    }

    #[test]
    fn change_fee_from_confirm_returns_to_compose_with_fee_card_open() {
        let mut st = stub();
        st.view.ui.screen = Route::Confirm;
        st.view.ui.status = crate::copy::NODE_FEE_TOO_LOW.to_string();
        st.pending_broadcast = Some(PendingBroadcast {
            kind: "consolidate",
            raw_hex: String::new(),
            txid: String::new(),
            vsize: 0,
            context: String::new(),
            return_screen: Route::Compose,
            payload: PendingPayload::Consolidate {
                snap: crate::app::ConsolidateSnapshot {
                    identity_addr: String::new(),
                    value: 0,
                    fee: 0,
                    vsize: 0,
                    raw_hex: String::new(),
                    dest_spk_hex: String::new(),
                    inputs: Vec::new(),
                },
            },
        });
        st.dispatch_compose(ComposeAction::ChangeFee);
        assert_eq!(st.view.ui.screen, Route::Compose);
        assert!(st.pending_broadcast.is_none());
        assert_eq!(st.view.compose.sheet_kind, "fee");
        assert!(st.view.ui.status.is_empty());
        // From Compose it just opens the fee sheet.
        st.view.compose.sheet_kind = String::new();
        st.dispatch_compose(ComposeAction::ChangeFee);
        assert_eq!(st.view.ui.screen, Route::Compose);
        assert_eq!(st.view.compose.sheet_kind, "fee");
    }

    #[test]
    fn add_funds_opens_the_receive_qr_over_compose_and_back_returns() {
        let mut st = stub();
        st.view.ui.screen = Route::Compose;
        st.view.ui.address = "bcrt1qexample".to_string();
        st.dispatch_compose(ComposeAction::AddFunds);
        assert!(st.view.ui.qr_zoom_open);
        assert_eq!(st.view.ui.qr_zoom_value, "bcrt1qexample");
        assert_eq!(st.view.ui.screen, Route::Compose);
        assert!(back(&mut st));
        assert!(!st.view.ui.qr_zoom_open);
        assert_eq!(st.view.ui.screen, Route::Compose);
        // Same from Pay from; nothing opens elsewhere or without an address.
        st.view.ui.screen = Route::PayFrom;
        st.dispatch_compose(ComposeAction::AddFunds);
        assert!(st.view.ui.qr_zoom_open);
        st.view.ui.qr_zoom_open = false;
        st.view.ui.screen = Route::Settings;
        st.dispatch_compose(ComposeAction::AddFunds);
        assert!(!st.view.ui.qr_zoom_open);
        st.view.ui.screen = Route::Compose;
        st.view.ui.address = String::new();
        st.dispatch_compose(ComposeAction::AddFunds);
        assert!(!st.view.ui.qr_zoom_open);
    }

    #[test]
    fn shortfall_is_the_gap_and_empty_when_funds_suffice() {
        use crate::app::screens::shortfall_text;
        assert_eq!(shortfall_text(Some(12_345), 1_000, false), "11,345");
        assert_eq!(shortfall_text(Some(1_000), 1_000, true), "");
        assert_eq!(shortfall_text(Some(500), 1_000, true), "");
        assert_eq!(shortfall_text(None, 0, false), "", "external-only: no sats comparison");
    }

    #[test]
    fn oversize_fields_clear_with_the_draft_and_the_count_is_in_characters() {
        use crate::app::screens::oversize_over_chars;
        let mut st = stub();
        st.view.compose.oversize_offer_bump = true;
        st.view.compose.oversize_over_chars = "40".into();
        st.compose_oversize = true;
        st.sync_and_finalize_payfrom();
        assert!(st.view.compose.oversize_offer_bump, "still oversize: kept");
        assert_eq!(st.view.compose.oversize_over_chars, "40");
        st.compose_oversize = false;
        st.sync_and_finalize_payfrom();
        assert!(!st.view.compose.oversize_offer_bump);
        assert!(st.view.compose.oversize_over_chars.is_empty());
        // A short note fits: nothing to cut. A huge one reports a count, fewer chars than bytes when multi-byte.
        assert_eq!(oversize_over_chars(app_core::store::DEFAULT_CHUNK, "hi", false, 1, None, None), "");
        let ascii = oversize_over_chars(app_core::store::DEFAULT_CHUNK, &"a".repeat(150_000), false, 1, None, None);
        assert!(!ascii.is_empty());
        let wide = oversize_over_chars(app_core::store::DEFAULT_CHUNK, &"\u{e9}".repeat(75_000), false, 1, None, None);
        assert!(!wide.is_empty());
        let n = |s: &str| s.replace(',', "").parse::<usize>().unwrap();
        assert!(n(&wide) < n(&ascii), "2-byte chars: fewer to cut than ASCII for the same bytes");
    }
}
