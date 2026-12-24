//! Unlock, then continue: when a tap needs the decrypted seed and the cell is
//! empty while a wallet is open, ask for it once and then run that same tap.
//! The driver passes every action through [`State::unlock_first`] BEFORE its
//! handler, so nothing is half done while the prompt is up. Only actions pass
//! here: timers, scans, worker results and boot never ask.

use super::*;
use crate::*;

/// The saved key was asked for: the wallet that was open then, and how many
/// writes of the key had failed. No secret in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct UnlockAsked {
    pub(in crate::app) gen: u64,
    pub(in crate::app) address: Option<String>,
    pub(in crate::app) store_failures: u64,
}

/// The one tap that waits for the seed. No `Debug`: an action can carry secret
/// text (wiped when the action is dropped).
pub(in crate::app) struct PendingUnlock {
    /// `None` once discarded: the prompt is still up, and only its answer ends
    /// the wait, so there are never two prompts.
    action: Option<Action>,
    route: Route,
    modals: Vec<Modal>,
    asked: UnlockAsked,
}

/// Whether the handler of `a` reads the seed, as things stand now. No
/// wildcard: a new action must be put on one side. Watch-only wallets and
/// "no wallet" never need it. What [`WalletPublic`] answers is on the `false`
/// side, and so is `ShowMoreAccountsFrom`, which the shell sends itself.
#[rustfmt::skip]
pub(in crate::app) fn needs_seed(a: &Action, st: &State) -> bool {
    if st.ident.as_ref().is_none_or(|i| i.is_watch()) {
        return false;
    }
    let picker = st.view.account_picker.account_pick_mode.as_str();
    // The account list of Settings; an import brings its own text.
    let other_accounts = !matches!(picker, "notebook" | "wconsol") && st.keys.pending_import.is_none();
    let tx_idle = !st.wallet_tx_busy && st.pending_broadcast.is_none();
    // A send is refused while these last; no reason to ask then.
    let can_send = !st.compose_busy && !st.view.ui.wallet_scan_busy;
    match a {
        Action::Notebooks(NotebooksAction::OpenNotebook(_))
        | Action::Settings(SettingsAction::OpenAccountPicker)
        | Action::Ui(UiAction::SetIcloudBackup(_)) => true,
        Action::Settings(SettingsAction::SetNetwork(n)) =>
            Network::from_str_opt(n).is_some_and(|n| n != st.network) && app_key_env().is_none(),
        Action::Settings(SettingsAction::RevealPublic) => app_key_env().is_none(),
        Action::AccountPicker(AccountPickerAction::AccountsPage(_)) => other_accounts,
        Action::AccountPicker(AccountPickerAction::ShowMoreAccounts) => {
            let v = &st.view.account_picker;
            other_accounts && v.accounts_can_load_more && !v.accounts_loading
        }
        Action::AccountPicker(AccountPickerAction::PickAccount(i)) => match picker {
            "wconsol" => st.wconsol.is_some(),
            // A notebook that is listed already is not created again.
            "notebook" => st.notebooks.as_ref().and_then(|ix| ix.get(st.account, (*i).max(0) as u32)).is_none(),
            _ => other_accounts,
        },
        // Notebook coins are signed with the open notebook's key.
        Action::Compose(ComposeAction::SpendingComposeSend) => can_send,
        Action::Compose(ComposeAction::ComposeSendMixed) =>
            can_send && st.mixed_selected.iter().any(|(source, ..)| source == "spending" || source == "change"),
        // Combining the open notebook, or fees from an external wallet, too.
        Action::Sweep(SweepAction::SweepSend) =>
            tx_idle && !st.view.ui.wallet_scan_busy && !st.view.sweep.sweep_fund_external && st.view.ui.sweep_kind != "consolidate",
        Action::Coins(CoinsAction::SpendingConsolidateOpen) => tx_idle && st.spending_coins.len() >= 2,
        // Speed up of a transaction that spends from several notebooks.
        Action::Modals(ModalsAction::ActBumpConfirm) => tx_idle && !st.view.ui.bump_is_note
            && st.store.as_ref().is_some_and(|s| s.txs.iter().any(|t| {
                t.txids.contains(&st.view.ui.bump_ref) && !(t.input_indexes.is_empty() && t.input_accounts.is_empty())
            })),

        Action::Ui(UiAction::SyncBusyToast | UiAction::NotesLoadMore | UiAction::CancelScan | UiAction::ContactPqSet(_)
            | UiAction::ContactPqRemove | UiAction::PqReplaceConfirm | UiAction::PqImportedHidePrivate | UiAction::DiceRoll(_)
            | UiAction::DiceClear | UiAction::Refresh | UiAction::RefreshNotebooks | UiAction::CopyText(..)
            | UiAction::ConsolidateOpen | UiAction::OpenActivity | UiAction::ActRetry(..) | UiAction::ActExplorer(_)
            | UiAction::StartRename(..) | UiAction::CancelRename | UiAction::CancelRemove | UiAction::ComposeChanged
            | UiAction::PasteCompose | UiAction::RefreshCoins | UiAction::ToggleFundExternal(_) | UiAction::OpenFunding
            | UiAction::FundRenameCancel | UiAction::FundingImportUr(_) | UiAction::FundingClear | UiAction::SetPayFrom(_)
            | UiAction::SetCoinsSegment(_) | UiAction::PsbtCopy | UiAction::PsbtLoaded(_) | UiAction::PsbtBroadcast
            | UiAction::ConfirmCancel | UiAction::AccountCancel | UiAction::RevealHide | UiAction::CopyValue(_)
            | UiAction::GoHome | UiAction::ApplyPending | UiAction::OpenNotebooks | UiAction::NbRenameCancel | UiAction::NavBack
            | UiAction::BackLogged(..) | UiAction::SecureScreenChanged(_) | UiAction::SelectTab(_) | UiAction::OpenResetConfirm
            | UiAction::OpenPqExportPrivateConfirm | UiAction::OpenDiceClearConfirm | UiAction::OpenPqBackupConfirm
            | UiAction::OpenQrZoom(_) | UiAction::SetPublicKeyRowExpanded(..))
        | Action::Modals(ModalsAction::ContactPqFile | ModalsAction::PqCopyPrivate | ModalsAction::PqSavePrivate
            | ModalsAction::PqReplaceCancel | ModalsAction::PqImportedRevealPrivate | ModalsAction::PqImportedCopyPrivate
            | ModalsAction::ActBumpRateChanged(_) | ModalsAction::SaveRename(_) | ModalsAction::RemoveContact(_)
            | ModalsAction::FundRenameSave(_) | ModalsAction::ResetIdentity | ModalsAction::OversizeBump | ModalsAction::NbRenameSave(_))
        | Action::Terms(TermsAction::AcceptTerms)
        // `RevealPrivate` always asks on its own.
        | Action::Settings(SettingsAction::RevealPrivate | SettingsAction::OpenPqKeys | SettingsAction::OpenInfo(_)
            | SettingsAction::OpenSource | SettingsAction::SweepOpen | SettingsAction::OpenCoins | SettingsAction::SetSpendingEnabled(_)
            | SettingsAction::SpendingRefresh | SettingsAction::SpendingSweepHere | SettingsAction::SetChunk(_)
            | SettingsAction::SetLocktime(..) | SettingsAction::SetNodePreset(_) | SettingsAction::SetNodeCustom(_)
            | SettingsAction::SetNodeAddress(_) | SettingsAction::SetNodeElectrumAddress(_) | SettingsAction::SetNodeCoreCreds(..)
            | SettingsAction::SetNodeCoreSaveCreds(_) | SettingsAction::SetExplorerPreset(_) | SettingsAction::SetExplorerCustom(_)
            | SettingsAction::SetComposeDefaultVisibility(_) | SettingsAction::SetComposeDefaultFee(..)
            | SettingsAction::SetComposeDefaultGift(_) | SettingsAction::SetComposeDefaultPayfrom(_)
            | SettingsAction::SetComposeDefaultCoins(_) | SettingsAction::SetComposeDefaultPqMlkem(_) | SettingsAction::SetBlockScreenshots(_))
        // These bring, stage or make the key they use.
        | Action::BackupWords(BackupWordsAction::BackupContinue | BackupWordsAction::RegenerateWords)
        | Action::ImportKey(ImportKeyAction::ImportChanged(_) | ImportKeyAction::ImportConfirm(_) | ImportKeyAction::ImportScan
            | ImportKeyAction::ImportFile | ImportKeyAction::PasteImport)
        | Action::Quiz(QuizAction::QuizSubmit(_))
        | Action::Onboarding(OnboardingAction::DoorImport | OnboardingAction::DoorCreate(_) | OnboardingAction::DoorCreateDevice(_)
            | OnboardingAction::DoorCreateDice(_) | OnboardingAction::DoorCreateWithSalt(_) | OnboardingAction::KeyLostAcknowledgeReplace
            | OnboardingAction::CreateAcknowledgeReplace | OnboardingAction::RestoreSavedKey)
        | Action::Dice(DiceAction::DiceUndo | DiceAction::DiceContinue)
        | Action::EntropySource(EntropySourceAction::PickEntropySource(_))
        | Action::Home(HomeAction::OpenNote(_) | HomeAction::OpenNoteWebUrl(_) | HomeAction::ComposeOpen
            | HomeAction::ToggleSender(..) | HomeAction::ShowOnlySenders(_))
        // The open notebook's own key, and the quantum key.
        | Action::Note(NoteAction::UnlockNote | NoteAction::OpenNoteWeb | NoteAction::ReplyToNote | NoteAction::ReplyAllToNote)
        | Action::Compose(ComposeAction::ComposeSend | ComposeAction::PqGeneratePassphrase | ComposeAction::PqPassphraseCopy
            | ComposeAction::PqPassphraseChanged(_) | ComposeAction::PqMlkemToggled(_) | ComposeAction::PqPwCostChanged(_)
            | ComposeAction::PqPanelToggled(_) | ComposeAction::AddRecipientOpen | ComposeAction::RemoveChip(_)
            | ComposeAction::SetFeeTier(_) | ComposeAction::FundBuild | ComposeAction::OpenFundingScreen | ComposeAction::ChangeOpen
            | ComposeAction::SetComposeLocktime(..) | ComposeAction::SheetDone | ComposeAction::CardToggle | ComposeAction::CardRow(_)
            | ComposeAction::ComposeResetOverrides | ComposeAction::ComposeEditDefaults | ComposeAction::SetComposeVisibility(_)
            | ComposeAction::SetFeeRate(_) | ComposeAction::SetComposeGift(_) | ComposeAction::SetPassphraseEnabled(_)
            | ComposeAction::ComposeDefaultsReturn | ComposeAction::ChangeFee | ComposeAction::AddFunds)
        | Action::Change(ChangeAction::ChangeScan | ChangeAction::ChangePick(_))
        | Action::PayFrom(PayFromAction::ToggleCoin(..) | PayFromAction::SetCoinStrategy(_) | PayFromAction::FundingRefresh
            | PayFromAction::PayfromExpand(_))
        | Action::Sweep(SweepAction::SetSweepTier(_) | SweepAction::SweepRateChanged | SweepAction::ToggleSweepFundExternal(_)
            | SweepAction::SetSweepLocktime(..))
        | Action::FundingWalletScreen(FundingWalletScreenAction::FundingChanged(_) | FundingWalletScreenAction::FundingScan
            | FundingWalletScreenAction::FundingFile | FundingWalletScreenAction::FundingUse)
        | Action::ExportPsbt(ExportPsbtAction::PsbtSave | ExportPsbtAction::PsbtGotoImport)
        // Signed already: Review only sends it.
        | Action::Confirm(ConfirmAction::ConfirmBroadcast)
        | Action::Coins(CoinsAction::SpendingScanDeep | CoinsAction::ConsolidateWalletOpen)
        | Action::AccountPicker(AccountPickerAction::ShowMoreAccountsFrom(_))
        // Shown from the reveal that opened the screen.
        | Action::PrivateKeys(PrivateKeysAction::PrivateSelect(_) | PrivateKeysAction::PrivatePickNotebook(_) | PrivateKeysAction::CopySecret(_))
        | Action::QuantumKeys(QuantumKeysAction::PqSetLevel(_) | QuantumKeysAction::PqCopyPublic | QuantumKeysAction::PqSavePublic
            | QuantumKeysAction::PqImportPaste | QuantumKeysAction::PqImportFile | QuantumKeysAction::PqImportSubmit
            | QuantumKeysAction::PqImportRemove | QuantumKeysAction::PqGenerate | QuantumKeysAction::PqImportedCopyPublic)
        | Action::Activity(ActivityAction::ActBumpOpen(..))
        | Action::Contacts(ContactsAction::SyncContactsNow | ContactsAction::PickContact(_) | ContactsAction::ConfirmRemove(..)
            | ContactsAction::ContactScan)
        | Action::FundingWallets(FundingWalletsAction::AddFundingWallet | FundingWalletsAction::UseFundingWallet(_)
            | FundingWalletsAction::RemoveFundingWallet(_) | FundingWalletsAction::RefreshFundingWallet(_)
            | FundingWalletsAction::FundRenameStart(..))
        | Action::ImportSignedPsbt(ImportSignedPsbtAction::PsbtImportFile | ImportSignedPsbtAction::PsbtImportScan)
        | Action::Notebooks(NotebooksAction::SettingsOpen | NotebooksAction::CreateNotebook | NotebooksAction::NbRenameStart(..)
            | NotebooksAction::NbArchive(..)) => false,
    }
}

impl State {
    /// The mark an answer of the key store is measured against.
    pub(in crate::app) fn unlock_mark(&self) -> UnlockAsked {
        let address = self.ident.as_ref().map(|i| i.address.clone());
        UnlockAsked { gen: self.wallet_gen, address, store_failures: self.seed_store_failures }
    }

    /// The step before every handler: `Some` to run `a` now. `None` when it
    /// waits for the seed (a worker asks the key store, and the answer goes to
    /// [`State::finish_unlock`]), or when
    /// it is ignored because another tap already waits.
    pub(crate) fn unlock_first(&mut self, a: Action, ctx: &crate::driver::Ctx) -> Option<Action> {
        // An answered tap about to run (the first effect after the answer): it
        // never asks again, whatever happened to the seed since.
        let replays = std::mem::take(&mut self.keys.unlock_replays);
        let waiting = self.keys.pending_unlock.is_some();
        if waiting && matches!(a, Action::Settings(SettingsAction::RevealPrivate)) {
            println!("cb: unlock busy"); // it would put up a second prompt
            return None;
        }
        if replays || self.has_material() || !needs_seed(&a, self) {
            return self.quantum_key_first(&a).then_some(a);
        }
        if waiting {
            println!("cb: unlock busy");
            return None;
        }
        println!("cb: unlock ask");
        self.keys.pending_unlock = Some(PendingUnlock {
            action: Some(a),
            route: self.view.ui.screen,
            modals: open_modals(&self.view),
            asked: self.unlock_mark(),
        });
        self.view.ui.status = crate::copy::UNLOCK_WAITING.into();
        boot_keys::unlock_for_tap(ctx, self.wallet_gen);
        None
    }

    /// The key store's answer to [`State::unlock_first`]. The seed goes into
    /// the cell and the tap runs, once, only if it opens the very wallet that
    /// is open; everything else leaves the wallet and the screen as they were.
    pub(crate) fn finish_unlock(&mut self, gen: u64, r: Result<Option<Zeroizing<String>>, String>) {
        if gen != self.wallet_gen {
            println!("cb: unlock stale-drop"); // asked before a reset
            return;
        }
        self.settle_pending_unlock();
        let Some(p) = self.keys.pending_unlock.take() else { return };
        self.clear_status_if(crate::copy::UNLOCK_WAITING);
        let Some(action) = p.action else { return };
        let now = self.unlock_mark();
        if now.address != p.asked.address {
            println!("cb: unlock stale-drop"); // another wallet is open
            return;
        }
        let text = match r {
            Ok(Some(text)) => text,
            Ok(None) => return self.discard_waiting(action, crate::copy::UNLOCK_NO_KEY),
            Err(e) if keychain::is_key_lost(&e) => {
                println!("cb: unlock key-lost");
                self.view.onboarding.set_key_lost();
                return self.discard_waiting(action, crate::copy::KEYSTORE_KEY_LOST_TITLE);
            }
            Err(e) if e == "cancelled" => return self.discard_waiting(action, crate::copy::UNLOCK_CANCELLED),
            Err(e) => return self.discard_waiting(action, &format!("keychain: {e}")),
        };
        if !self.opens_this_wallet(&text) {
            println!("cb: unlock other-wallet");
            return self.discard_waiting(action, crate::copy::UNLOCK_OTHER_WALLET);
        }
        // A write that failed since the question: see `store_seed`.
        let proven = now.store_failures == p.asked.store_failures;
        let origin = if proven { SeedOrigin::KeyStore } else { SeedOrigin::SessionOnly };
        self.keys.material.set(Zeroizing::new(text.trim().to_string()), origin);
        println!("cb: unlock ok");
        if let Action::Ui(UiAction::SetIcloudBackup(on)) = action {
            self.view.ui.icloud_backup = on; // it may have been moved again meanwhile
        }
        self.keys.unlock_replays = true;
        self.effects.push(Effect::Invoke(action));
    }

    /// Whether `text` is the key of the open wallet: the same kind of key, the
    /// same root, and the open notebook's own public key.
    fn opens_this_wallet(&self, text: &str) -> bool {
        let Some(open) = self.ident.as_ref() else { return false };
        let Ok(material) = parse_key_material(text, self.network) else { return false };
        material.kind() == open.kind
            && index_fp8(&material, self.network).ok() == self.notebooks_fp8
            && realize(&material, self.network, open.account, open.index).is_ok_and(|i| i.output_x() == open.output_x())
    }

    /// The user left the screen or the dialog the waiting tap was made on: drop
    /// it, even if they come back before the answer. Runs before every publish.
    pub(in crate::app) fn settle_pending_unlock(&mut self) {
        let Some(p) = &self.keys.pending_unlock else { return };
        if p.action.is_none() || (p.route == self.view.ui.screen && p.modals == open_modals(&self.view)) {
            return;
        }
        println!("cb: unlock left-screen");
        if let Some(a) = self.keys.pending_unlock.as_mut().and_then(|p| p.action.take()) {
            self.discard_waiting(a, crate::copy::UNLOCK_CANCELLED);
        }
    }

    /// Drop the waiting tap (and so wipe what it carries) with one line. The
    /// iCloud switch, which the front end moved itself, goes back.
    fn discard_waiting(&mut self, a: Action, line: &str) {
        if matches!(a, Action::Ui(UiAction::SetIcloudBackup(_))) {
            self.view.ui.icloud_backup = self.icloud_backup;
        }
        self.view.ui.status = line.into();
    }

    /// Sign of a private self-note while the imported quantum key, in use this
    /// session, is not in memory: read it again first, as the Security panel
    /// and a note's Unlock do. `false` when it cannot be read: signing on would
    /// drop the quantum layer without a word.
    fn quantum_key_first(&mut self, a: &Action) -> bool {
        if !matches!(a, Action::Compose(ComposeAction::ComposeSend))
            || !self.keys.pq_imported_used
            || self.keys.pq_imported.is_some()
            || self.pq_mlkem_user_off
            || self.to_address.is_some()
            || !self.pq_compose_eligible()
        {
            return true;
        }
        self.ensure_pq_imported_loaded();
        if self.keys.pq_imported.is_none() {
            self.view.ui.status = crate::copy::QUANTUM_KEY_UNREAD.into();
        }
        self.keys.pq_imported.is_some()
    }
}
