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
    /// The dialogs open then ([`dialogs`]).
    modals: Vec<Modal>,
    network: Network,
    asked: UnlockAsked,
    /// It waits for the quantum key (Sign), not for the seed.
    quantum: bool,
}

/// What is open over the screen and the user has to answer or close. A toast
/// and the splash come and go on their own.
pub(in crate::app) fn dialogs(v: &crate::Views) -> Vec<Modal> {
    open_modals(v).into_iter().filter(|m| !matches!(m, Modal::Toast | Modal::Splash)).collect()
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
    let tx_free = tx_idle && st.act_pending_ref.is_none();
    let has_node = st.base_url().is_some();
    // Refused before the seed is read: the handler says why, and nothing is asked.
    let can_price = !st.fees_gate_blocks();
    let can_send = !st.compose_busy && !st.view.ui.wallet_scan_busy && !st.has_layers() && !st.quantum_key_lost();
    match a {
        Action::Notebooks(NotebooksAction::OpenNotebook(_))
        | Action::Settings(SettingsAction::OpenAccountPicker)
            => true,
        Action::Ui(UiAction::SetIcloudBackup(on)) => st.backup_switch_needs_key(*on),
        // These save the key like the switch, from their dialog, if a backup can be
        // written (docs/plans/android-cloud-backup.md, section 3).
        Action::Ui(UiAction::ConfirmReplaceCloudBackup) => st.view.ui.show_replace_cloud_backup && st.backup_available(),
        Action::Ui(UiAction::AnswerCloudBackupAsk(CloudBackupAskAnswer::BackUp)) =>
            st.view.ui.show_cloud_backup_ask && st.backup_available(),
        Action::Settings(SettingsAction::SetNetwork(n)) =>
            Network::from_str_opt(n).is_some_and(|n| n != st.network) && app_key_env().is_none(),
        Action::Settings(SettingsAction::RevealPublic) => app_key_env().is_none(),
        // These open the book of a notebook or make its keys. While locked no page offers them. The
        // others need no key or do nothing while locked, so that no search asks for a fingerprint.
        Action::Nbk(NbkAction::Unlock | NbkAction::Create(_) | NbkAction::GiveUp(_)
            | NbkAction::ToldOfLost(_) | NbkAction::ToldOfCards(_) | NbkAction::LetGoMissing(..) | NbkAction::NameCard(_)
            // They sign, or open the book of what was sent. After the prompt nothing that was signed
            // before is there any more, so `Send` then sends nothing.
            | NbkAction::ReviewNote | NbkAction::Send(_) | NbkAction::SendAgain(_)
            | NbkAction::ReviewCard | NbkAction::SendStep(_)
            // They open a note, or write in the book of its notebook.
            | NbkAction::OpenWithPassword(..) | NbkAction::MarkVerified(..) | NbkAction::MarkFrom(..) | NbkAction::Unmark(_)
            // They read the own card, or write in the book.
            | NbkAction::OwnCard | NbkAction::SaveCardFile | NbkAction::SetSenderProof(_) | NbkAction::AnswerCard(..)) => st.keys.nbk.is_on() && st.ident.as_ref().is_some_and(|i| !i.is_watch()),
        Action::AccountPicker(AccountPickerAction::AccountsPage(_)) => other_accounts,
        Action::AccountPicker(AccountPickerAction::ShowMoreAccounts) => {
            let v = &st.view.account_picker;
            other_accounts && v.accounts_can_load_more && !v.accounts_loading
        }
        Action::AccountPicker(AccountPickerAction::PickAccount(i)) => match picker {
            "wconsol" => tx_idle && st.wconsol.is_some() && can_price,
            // A notebook that is listed already is not created again.
            "notebook" => st.notebooks.as_ref().and_then(|ix| ix.get(st.account, (*i).max(0) as u32)).is_none(),
            _ => other_accounts,
        },
        // Notebook coins are signed with the open notebook's key.
        Action::Compose(ComposeAction::SpendingComposeSend) => can_send && st.change_paid_by("spending").is_ok(),
        Action::Compose(ComposeAction::ComposeSendMixed) =>
            can_send && !st.two_external_wallets() && st.change_paid_by(MIX).is_ok()
            && st.mixed_selected.iter().any(|(source, ..)| source == "spending" || source == "change"),
        // Combining the open notebook, or fees from an external wallet, too.
        Action::Sweep(SweepAction::SweepSend) =>
            tx_idle && has_node && can_price && !st.view.ui.wallet_scan_busy && !st.view.sweep.sweep_fund_external
            && st.view.ui.sweep_kind != "consolidate" && st.resolve_sweep_rate() > 0.0
            && Recipient::parse(st.network, &st.view.ui.sweep_dest).is_ok(),
        Action::Coins(CoinsAction::SpendingConsolidateOpen) => tx_idle && has_node && can_price && st.spending_coins.len() >= 2,
        // Review of an old record that spent from another account shows that
        // account's addresses (`stored_record_prevouts`).
        Action::Ui(UiAction::ActRetry(id, false)) => tx_free && st.store.as_ref()
            .and_then(|s| s.txs.iter().find(|t| t.txids.contains(id)))
            .is_some_and(|t| t.input_indexes.is_empty()
                && t.inputs.iter().zip(&t.input_accounts).any(|(_, account)| *account != st.account)
                && (has_node || t.raw_hex.as_ref().is_some_and(|r| !r.is_empty()))),
        // Speed up of a transaction that spends from several notebooks.
        Action::Modals(ModalsAction::ActBumpConfirm) => tx_free && has_node && !st.view.ui.bump_is_note
            && st.view.modals.bump_rate.trim().parse().is_ok_and(|rate| st.bump_refusal(rate).is_none())
            && st.store.as_ref().is_some_and(|s| s.txs.iter().any(|t| {
                t.txids.contains(&st.view.ui.bump_ref) && !(t.input_indexes.is_empty() && t.input_accounts.is_empty())
            })),

        Action::Ui(UiAction::SyncBusyToast | UiAction::NotesLoadMore | UiAction::CancelScan | UiAction::ContactPqSet(_)
            | UiAction::ContactPqRemove | UiAction::PqReplaceConfirm | UiAction::PqImportedHidePrivate | UiAction::DiceRoll(_)
            | UiAction::DiceClear | UiAction::Refresh | UiAction::RefreshNotebooks | UiAction::CopyText(..)
            | UiAction::ConsolidateOpen | UiAction::OpenActivity | UiAction::ActRetry(_, true) | UiAction::ActExplorer(_)
            | UiAction::StartRename(..) | UiAction::CancelRename | UiAction::CancelRemove | UiAction::ComposeChanged
            | UiAction::PasteCompose | UiAction::RefreshCoins | UiAction::ToggleFundExternal(_) | UiAction::OpenFunding
            | UiAction::FundRenameCancel | UiAction::FundingImportUr(_) | UiAction::FundingClear | UiAction::SetPayFrom(_)
            | UiAction::SetCoinsSegment(_) | UiAction::PsbtCopy | UiAction::PsbtLoaded(_) | UiAction::PsbtBroadcast
            | UiAction::ConfirmCancel | UiAction::AccountCancel | UiAction::RevealHide | UiAction::CopyValue(_)
            | UiAction::GoHome | UiAction::ApplyPending | UiAction::OpenNotebooks | UiAction::NbRenameCancel | UiAction::NavBack
            | UiAction::BackLogged(..) | UiAction::SecureScreenChanged(_) | UiAction::SelectTab(_) | UiAction::OpenResetConfirm
            | UiAction::OpenPqExportPrivateConfirm | UiAction::OpenDiceClearConfirm | UiAction::OpenPqBackupConfirm
            | UiAction::OpenQrZoom(_) | UiAction::SetPublicKeyRowExpanded(..)
            | UiAction::SetCanAskToUnlock(_) | UiAction::ImportQuestionAccept(_) | UiAction::ImportQuestionCancel
            // A copy is removed, or nothing is stored: neither takes the key.
            | UiAction::RefreshCloudBackup | UiAction::RemoveOtherCloudBackup | UiAction::ConfirmRemoveOtherCloudBackup
            | UiAction::AnswerCloudBackupAsk(CloudBackupAskAnswer::NoThanks | CloudBackupAskAnswer::Dismissed)
            | UiAction::KeepCloudBackupOff | UiAction::CancelCloudBackupQuestion
            // The restored key was read already, after its own prompt, and waits.
            | UiAction::ConfirmRestore(..) | UiAction::CancelRestore)
        // These do nothing while locked, or are not wired yet: each of the latter is looked at again.
        | Action::Nbk(NbkAction::RefreshList | NbkAction::LookFurther | NbkAction::Open(_)
            | NbkAction::RenameStart(_) | NbkAction::Archive(..) | NbkAction::Refresh | NbkAction::SearchAgain(_)
            | NbkAction::AddBitcoin | NbkAction::UseOldAddress
            | NbkAction::WriteNote | NbkAction::AddContact(_) | NbkAction::AddAddress(_) | NbkAction::RemoveRecipient(_)
            | NbkAction::RecipientSats(..) | NbkAction::SetReaders(_) | NbkAction::NoteText(_) | NbkAction::PasswordOn(_)
            | NbkAction::NotePassword(_) | NbkAction::PasswordCost(_) | NbkAction::BringCard(_) | NbkAction::FeeSpeed(_)
            | NbkAction::FeeRate(_) | NbkAction::AskForCard(_) | NbkAction::NotePasswordAgain(_)
            | NbkAction::Answer(..) | NbkAction::Faster(_)
            // Which of these will need the key is in `unlock_tests::decided`.
            | NbkAction::RecordCard(..) | NbkAction::CardName(_)
            | NbkAction::CardSettings | NbkAction::Contacts | NbkAction::AddContactCard(_)
            | NbkAction::CardText(_) | NbkAction::CardFile | NbkAction::ContactName(_) | NbkAction::AddCard(..)
            | NbkAction::OpenContact(_) | NbkAction::SaveContactName(_) | NbkAction::RemoveContact(_)
            | NbkAction::CompareWords(_) | NbkAction::WordsSaid(..) | NbkAction::AnswerContact(..)
            | NbkAction::WriteTo(_) | NbkAction::OpenNote(_) | NbkAction::AboutSender(..)
            | NbkAction::LookAtSenderCard(_) | NbkAction::PickSender(..) | NbkAction::CloseNotebook
            | NbkAction::CloseToNotebook(_) | NbkAction::CloseToAddress(_) | NbkAction::ReviewClose
            | NbkAction::ReceivedSats | NbkAction::MoveReceived | NbkAction::AllBitcoin)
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
            | SettingsAction::SetComposeDefaultCoins(_) | SettingsAction::SetComposeDefaultPqMlkem(_) | SettingsAction::SetBlockScreenshots(_)
            | SettingsAction::SetAskToUnlock(_) | SettingsAction::OpenContacts)
        // These bring, stage or make the key they use.
        | Action::BackupWords(BackupWordsAction::BackupContinue | BackupWordsAction::RegenerateWords)
        | Action::ImportKey(ImportKeyAction::ImportChanged(_) | ImportKeyAction::ImportConfirm(_) | ImportKeyAction::ImportScan
            | ImportKeyAction::ImportFile | ImportKeyAction::PasteImport | ImportKeyAction::ImportFieldLeft)
        | Action::Quiz(QuizAction::QuizSubmit(_))
        | Action::Onboarding(OnboardingAction::DoorImport | OnboardingAction::DoorCreate(_) | OnboardingAction::DoorCreateDevice(_)
            | OnboardingAction::DoorCreateDice(_) | OnboardingAction::DoorCreateDiceMixed | OnboardingAction::DoorCreateWithSalt(_) | OnboardingAction::KeyLostAcknowledgeReplace
            | OnboardingAction::CreateAcknowledgeReplace | OnboardingAction::RestoreSavedKey)
        | Action::Dice(DiceAction::DiceUndo | DiceAction::DiceContinue | DiceAction::DiceUseOnly | DiceAction::DiceUseMixed)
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
            | PayFromAction::PayfromExpand(_) | PayFromAction::RescanWallet(_))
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

/// Sign of a note that the notebook does not pay for alone.
fn pays_without_notebook(a: &Action) -> bool {
    matches!(
        a,
        Action::Compose(ComposeAction::FundBuild | ComposeAction::SpendingComposeSend | ComposeAction::ComposeSendMixed)
    )
}

/// The password of a note is of no use after the prompt, since the note has to be found again first: it
/// is wiped here, and the owner types it once more (`password_after_lock`).
fn without_password(a: Action) -> Action {
    match a {
        Action::Nbk(NbkAction::OpenWithPassword(id, _)) => Action::Nbk(NbkAction::OpenWithPassword(id, Default::default())),
        a => a,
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
    /// it is ignored because a prompt is already up: never two at once.
    pub(crate) fn unlock_first(&mut self, a: Action, ctx: &crate::driver::Ctx) -> Option<Action> {
        // A reveal of the private keys has a prompt of its own.
        let reveal = matches!(a, Action::Settings(SettingsAction::RevealPrivate));
        // Before the seed: a saved quantum key can mean that the note is refused.
        let a = self.quantum_key_first(a, ctx)?;
        if !reveal && (self.has_material() || !needs_seed(&a, self)) {
            return Some(a);
        }
        if self.prompt_is_up() {
            println!("cb: unlock busy");
            self.put_switch_back(&a);
            return None;
        }
        if reveal {
            return Some(a);
        }
        println!("cb: unlock ask");
        self.wait_for_key(a, false, crate::copy::UNLOCK_WAITING);
        boot_keys::unlock_for_tap(ctx, self.keys.material.clone(), self.wallet_gen);
        None
    }

    /// Whether a tap already waits for a system prompt: never two at once.
    pub(in crate::app) fn prompt_is_up(&self) -> bool {
        self.keys.pending_unlock.is_some()
            || self.keys.reveal_asked
            || self.keys.person_ask.is_some()
            || self.ask_off != AskOff::Idle
    }

    fn wait_for_key(&mut self, a: Action, quantum: bool, line: &str) {
        self.keys.pending_unlock = Some(PendingUnlock {
            action: Some(without_password(a)),
            route: self.view.ui.screen,
            modals: dialogs(&self.view),
            network: self.network,
            asked: self.unlock_mark(),
            quantum,
        });
        self.view.ui.status = line.into();
    }

    /// The key store's answer to [`State::unlock_first`].
    pub(crate) fn finish_unlock(&mut self, gen: u64, r: Result<Option<Zeroizing<String>>, String>) {
        self.answer_waiting(gen, r);
        // The read may be the first to learn the level, or have found the key
        // gone, and Settings may be open.
        self.refresh_key_protection();
    }

    /// The seed goes into the cell and the tap runs, once, only if it opens
    /// the very wallet that is open; everything else leaves the wallet and the
    /// screen as they were.
    fn answer_waiting(&mut self, gen: u64, r: Result<Option<Zeroizing<String>>, String>) {
        if gen != self.wallet_gen {
            println!("cb: unlock stale-drop"); // asked before a reset
            return;
        }
        self.settle_pending_unlock();
        let Some(p) = self.keys.pending_unlock.take_if(|p| !p.quantum) else { return };
        self.clear_status_if(crate::copy::UNLOCK_WAITING);
        let Some(action) = p.action else { return };
        let text = match r {
            Ok(Some(text)) => text,
            Ok(None) => return self.discard_waiting(action, crate::copy::UNLOCK_NO_KEY),
            Err(e) if keychain::is_key_lost(&e) => {
                println!("cb: unlock key-lost");
                self.view.onboarding.set_key_lost();
                return self.discard_waiting(action, crate::copy::KEYSTORE_KEY_LOST_TITLE);
            }
            Err(e) if keychain::is_not_unlocked(&e) => return self.discard_waiting(action, crate::copy::UNLOCK_CANCELLED),
            Err(e) => {
                println!("cb: unlock err={e}");
                return self.discard_waiting(action, crate::copy::SAVED_KEY_UNREAD);
            }
        };
        if !self.opens_this_wallet(&text) {
            println!("cb: unlock other-wallet");
            return self.discard_waiting(action, crate::copy::UNLOCK_OTHER_WALLET);
        }
        // A write that failed since the question: see `store_seed`.
        let proven = self.seed_store_failures == p.asked.store_failures;
        let origin = if proven { SeedOrigin::KeyStore } else { SeedOrigin::SessionOnly };
        if !self.keys.material.set_unlocked(Zeroizing::new(text.trim().to_string()), origin) {
            println!("cb: unlock away");
            return self.discard_waiting(action, crate::copy::UNLOCK_CANCELLED);
        }
        println!("cb: unlock ok");
        self.bind_unlocked_seed(&text);
        if let Action::Ui(UiAction::SetIcloudBackup(on)) = action {
            self.view.ui.icloud_backup = on; // it may have been moved again meanwhile
        }
        self.run_unlocked(action);
    }

    /// The waiting tap, now. Run here and not queued, so no worker result, tap
    /// or effect comes between the checks above and the handler; and past
    /// [`State::unlock_first`], so it cannot ask again. Every action that
    /// [`needs_seed`] can name has an arm.
    fn run_unlocked(&mut self, a: Action) {
        match a {
            Action::Ui(a) => self.dispatch_ui(a),
            Action::Modals(a) => self.dispatch_modals(a),
            Action::Settings(a) => self.dispatch_settings(a),
            Action::Compose(a) => self.dispatch_compose(a),
            Action::Sweep(a) => self.dispatch_sweep(a),
            Action::Coins(a) => self.dispatch_coins(a),
            Action::AccountPicker(a) => self.dispatch_account_picker(a),
            Action::Notebooks(a) => self.dispatch_notebooks(a),
            Action::Nbk(a) => self.dispatch_nbk(a),
            _ => debug_assert!(false, "an action that needs the seed has no arm here"),
        }
    }

    /// Whether `text` is the key of the open wallet: the same kind of key, the
    /// same root, and the open notebook's own public key.
    pub(in crate::app) fn opens_this_wallet(&self, text: &str) -> bool {
        let Some(open) = self.ident.as_ref() else { return false };
        let Ok(material) = parse_key_material(text, self.network) else { return false };
        material.kind() == open.kind
            && index_fp8(&material, self.network).ok() == self.notebooks_fp8
            && realize(&material, self.network, open.account, open.index).is_ok_and(|i| i.output_x() == open.output_x())
    }

    /// The user left the screen or the dialog the waiting tap was made on, or
    /// another wallet or network is open: drop it, even if they come back
    /// before the answer. Runs before every publish, and before the tap does.
    pub(in crate::app) fn settle_pending_unlock(&mut self) {
        let Some(p) = &self.keys.pending_unlock else { return };
        let here = p.route == self.view.ui.screen
            && p.modals == dialogs(&self.view)
            && p.network == self.network
            && p.asked.address.as_ref() == self.ident.as_ref().map(|i| &i.address);
        if p.action.is_none() || here {
            return;
        }
        println!("cb: unlock left-screen");
        if let Some(a) = self.keys.pending_unlock.as_mut().and_then(|p| p.action.take()) {
            self.discard_waiting(a, crate::copy::UNLOCK_CANCELLED);
        }
    }

    /// Drop the waiting tap (and so wipe what it carries) with one line.
    fn discard_waiting(&mut self, a: Action, line: &str) {
        self.put_switch_back(&a);
        self.view.ui.status = line.into();
    }

    /// The front end moves the iCloud switch itself; a tap on it that does not
    /// run moves it back.
    fn put_switch_back(&mut self, a: &Action) {
        if matches!(a, Action::Ui(UiAction::SetIcloudBackup(_))) {
            self.view.ui.icloud_backup = self.icloud_backup;
        }
    }

    /// Whether the note being written gets the layer of the saved quantum key:
    /// private, to myself, and not switched off. With another payer than the
    /// notebook Sign refuses it (`has_layers`).
    pub(in crate::app) fn wants_quantum_key(&self) -> bool {
        !self.pq_mlkem_user_off && self.to_address.is_none() && self.pq_compose_eligible()
    }

    /// After every tap: the first time a note that wants the quantum key is on
    /// Compose, ask for it, once, on a worker. Read it where that shows no
    /// prompt; elsewhere only ask whether there is one, and Sign reads it.
    pub(crate) fn look_for_quantum_key(&mut self, ctx: &crate::driver::Ctx) {
        self.look_for_quantum_key_on(&ctx.poster, &ctx.alive)
    }

    /// The same after a tap in a front end that has no driver and calls the
    /// handlers itself.
    pub fn look_for_quantum_key_after_tap(&mut self) {
        let poster = self.poster.clone();
        self.look_for_quantum_key_on(&poster, &Arc::new(AtomicBool::new(true)))
    }

    fn look_for_quantum_key_on(&mut self, poster: &Poster, alive: &Arc<AtomicBool>) {
        if self.view.ui.screen == Route::Compose
            && self.keys.pq_imported.is_none()
            && self.keys.pq_look.saved == PqSaved::NotAsked
            && self.quantum_ask().is_none()
            && self.wants_quantum_key()
        {
            self.ask_quantum_key(poster, alive, !boot_keys::quantum_read_prompts());
        }
    }

    /// The question still out, if its answer will count for the open notebook.
    pub(in crate::app) fn quantum_ask(&self) -> Option<&PqAsk> {
        let open = self.ident.as_ref().map(|i| &i.address);
        self.keys.pq_look.ask.as_ref().filter(|q| q.address.as_ref() == open)
    }

    fn ask_quantum_key(&mut self, poster: &Poster, alive: &Arc<AtomicBool>, loads: bool) {
        println!("cb: pq-key ask={}", if loads { "read" } else { "present" });
        let address = self.ident.as_ref().map(|i| i.address.clone());
        let seq = self.keys.pq_look.start(loads, address);
        boot_keys::ask_quantum_key(poster, alive, self.keys.material.clone(), seq, loads);
        self.refresh_compose(); // it is being checked now
    }

    /// What the views say about the saved quantum key. `None` only when Sign
    /// would not ask for it either ([`State::quantum_key_missing`]).
    pub(in crate::app) fn quantum_key_state(&self) -> QuantumKeyState {
        match self.keys.pq_look.saved {
            _ if self.keys.pq_imported.is_some() => QuantumKeyState::Ready,
            PqSaved::Lost => QuantumKeyState::Lost,
            PqSaved::Yes => QuantumKeyState::Saved,
            PqSaved::Unknown if self.quantum_ask().is_none() => QuantumKeyState::Unread,
            PqSaved::Unknown | PqSaved::NotAsked => QuantumKeyState::Checking,
            PqSaved::No => QuantumKeyState::None,
        }
    }

    /// Whether Sign has to have the quantum key read first: it is wanted, not
    /// in memory, and not known to be absent.
    pub(in crate::app) fn quantum_key_missing(&self) -> bool {
        self.wants_quantum_key() && self.keys.pq_imported.is_none() && self.keys.pq_look.saved != PqSaved::No
    }

    /// Whether it is missing because the saved one can no longer be opened. A
    /// payer other than the notebook refuses the note for it without asking.
    fn quantum_key_lost(&self) -> bool {
        self.quantum_key_missing() && self.keys.pq_look.saved == PqSaved::Lost
    }

    /// The step before Sign of a private note to myself: `Some` to run it now,
    /// `None` when it waits for the quantum key ([`State::finish_quantum_key`]).
    /// A read already running is the one it waits for. What the handler refuses
    /// before it needs the key is not asked for. A payer other than the notebook
    /// only needs to know whether there is a key, so that is all that is asked.
    fn quantum_key_first(&mut self, a: Action, ctx: &crate::driver::Ctx) -> Option<Action> {
        let other_payer = pays_without_notebook(&a);
        let mix = matches!(a, Action::Compose(ComposeAction::ComposeSendMixed));
        let refused = match a {
            Action::Compose(ComposeAction::ComposeSend) =>
                self.compose_busy || self.view.ui.wallet_scan_busy || self.base_url().is_none()
                    || self.change_paid_by("notebook").is_err(),
            Action::Compose(ComposeAction::FundBuild) => self.external_problem().is_some(),
            Action::Compose(ComposeAction::SpendingComposeSend | ComposeAction::ComposeSendMixed) =>
                self.compose_busy || self.view.ui.wallet_scan_busy || self.base_url().is_none() || self.has_layers()
                    || self.change_paid_by(if mix { MIX } else { "spending" }).is_err(),
            _ => true,
        };
        if refused
            || !self.quantum_key_missing()
            || (other_payer && self.quantum_key_lost()) // the handler says so
            || self.fees_gate_blocks()
            || self.view.compose.compose_text.is_empty()
        {
            return Some(a);
        }
        if self.prompt_is_up() {
            println!("cb: unlock busy");
            return None;
        }
        self.wait_for_key(a, true, crate::copy::QUANTUM_KEY_READING);
        if !self.quantum_ask().is_some_and(|q| q.loads || other_payer) {
            self.ask_quantum_key(&ctx.poster, &ctx.alive, !other_payer);
        }
        None
    }

    /// The same for a front end that calls the Sign handler itself: read the
    /// key here. `false`: it could not be read, and nothing may be signed.
    pub(in crate::app) fn quantum_key_for_sign(&mut self) -> bool {
        if self.quantum_key_missing() {
            let may_sign = self.take_quantum_key(boot_keys::read_quantum_key(), true);
            self.refresh_compose(); // the layer changes the size and the fee
            if !may_sign {
                self.view.ui.status = self.quantum_refusal().into();
                return false;
            }
        }
        true
    }

    /// The step before a note that another payer than the notebook pays for is
    /// built. The layer of the saved key cannot be on it, so the key is not
    /// read: that there is one, or that it cannot be told, refuses the note.
    pub(in crate::app) fn no_quantum_key_for_sign(&mut self) -> bool {
        if !self.quantum_key_missing() {
            return true;
        }
        if self.keys.pq_look.saved != PqSaved::Lost {
            let may_sign = self.take_quantum_presence(boot_keys::quantum_key_present(), true);
            self.refresh_compose();
            if may_sign {
                return true;
            }
        }
        self.view.ui.status = self.other_payer_refusal().into();
        false
    }

    fn other_payer_refusal(&self) -> &'static str {
        match self.keys.pq_look.saved {
            PqSaved::Yes => crate::copy::LAYERS_NEED_NOTEBOOK,
            _ => self.quantum_refusal(),
        }
    }

    /// Whether there is a saved key, kept. `true`: there is none, and nothing
    /// said there was. `sign` as in [`State::take_quantum_key`].
    fn take_quantum_presence(&mut self, r: Result<bool, String>, sign: bool) -> bool {
        let look = &mut self.keys.pq_look;
        if sign {
            look.gone = false;
        }
        look.seen |= r == Ok(true);
        look.saved = match r {
            Ok(true) => PqSaved::Yes,
            Ok(false) if look.seen => {
                look.seen = !sign;
                look.gone = sign;
                PqSaved::Unknown
            }
            Ok(false) => PqSaved::No,
            Err(e) => {
                println!("cb: pq-key probe err={e}");
                if keychain::is_key_lost(&e) { PqSaved::Lost } else { PqSaved::Unknown }
            }
        };
        look.saved == PqSaved::No
    }

    /// Why Sign was refused.
    pub(in crate::app) fn quantum_refusal(&self) -> &'static str {
        match self.keys.pq_look.saved {
            PqSaved::Lost => crate::copy::QUANTUM_KEY_LOST,
            _ if self.keys.pq_look.gone => crate::copy::QUANTUM_KEY_GONE,
            _ => crate::copy::QUANTUM_KEY_UNREAD,
        }
    }

    /// The outcome of a read, kept. Whether a note may be signed after it: with
    /// the key in memory, or when there is none and nothing said there was.
    /// `sign`: a Sign waits for it, and says so when it is refused.
    pub(in crate::app) fn take_quantum_key(&mut self, r: Result<Option<Zeroizing<String>>, String>, sign: bool) -> bool {
        if self.keys.pq_imported.is_some() {
            return true; // read or imported meanwhile
        }
        let look = &mut self.keys.pq_look;
        look.gone = false;
        look.seen |= matches!(r, Ok(Some(_)));
        let r = match r {
            // Nothing is taken into memory in the background; Sign asks again.
            Ok(Some(_)) if self.keys.material.is_away() => {
                look.saved = PqSaved::Yes;
                Err("away".to_string())
            }
            r => r,
        };
        let (saved, may_sign) = match r {
            Ok(Some(armor)) => match app_core::notes_core::pq::import_private(&armor) {
                Ok((alg, seed)) => {
                    self.keys.pq_imported = Some(app_core::notes_core::pq::MlKemKeypair::from_seed(alg, &seed));
                    (PqSaved::Yes, true)
                }
                Err(e) => {
                    println!("cb: pq-key-import-load err={e}");
                    (PqSaved::Unknown, false)
                }
            },
            // It was there. Not "no key" before a Sign has been refused for it.
            Ok(None) if look.seen => {
                look.seen = !sign;
                look.gone = sign;
                (PqSaved::Unknown, false)
            }
            Ok(None) => (PqSaved::No, true),
            Err(e) if keychain::is_key_lost(&e) => {
                println!("cb: pq-key-import-load key-lost");
                look.seen = true;
                (PqSaved::Lost, false)
            }
            Err(e) => {
                println!("cb: pq-key-import-load err={e}");
                (if look.saved == PqSaved::Yes { PqSaved::Yes } else { PqSaved::Unknown }, false)
            }
        };
        self.keys.pq_look.saved = saved;
        may_sign
    }

    /// The key store's answer about the quantum key. One that a reset, another
    /// notebook, an import, a removal or a newer question overtook changes
    /// nothing. A waiting Sign goes on as after [`State::finish_unlock`].
    pub(crate) fn finish_quantum_key(&mut self, seq: u64, r: boot_keys::QuantumAnswer) {
        let Some(ask) = self.keys.pq_look.end(seq) else {
            println!("cb: pq-key stale-drop");
            return;
        };
        if ask.address.as_ref() != self.ident.as_ref().map(|i| &i.address) {
            println!("cb: pq-key other-wallet");
            return self.drop_quantum_tap();
        }
        self.settle_pending_unlock();
        let problem = self.quantum_key_problem();
        let sign = self.keys.pending_unlock.as_ref().is_some_and(|p| p.quantum && p.action.is_some());
        let may_sign = match r {
            // Read meanwhile on the caller's thread.
            boot_keys::QuantumAnswer::Present(_) if self.keys.pq_imported.is_some() => true,
            // The Sign of a payer other than the notebook may wait for this one.
            boot_keys::QuantumAnswer::Present(r) => self.take_quantum_presence(r, sign),
            boot_keys::QuantumAnswer::Read(r) => self.take_quantum_key(r, sign),
        };
        if matches!(self.view.ui.screen, Route::Compose | Route::PayFrom) {
            self.refresh_compose();
        }
        if self.view.ui.screen == Route::QuantumKeys {
            // Its own read said something else: only that line is replaced.
            if self.view.quantum_keys.pq_import_error == problem {
                self.view.quantum_keys.pq_import_error = self.quantum_key_problem().into();
            }
            self.update_pq_keys_screen();
        }
        self.settle_pending_unlock();
        let Some(p) = self.keys.pending_unlock.take_if(|p| p.quantum) else { return };
        self.clear_status_if(crate::copy::QUANTUM_KEY_READING);
        match p.action {
            // The seed is asked for now, as for a new tap: the key is known.
            Some(a) if may_sign && !self.has_material() && needs_seed(&a, self) => self.effects.push(Effect::Invoke(a)),
            Some(a) if may_sign => self.run_unlocked(a),
            Some(a) if pays_without_notebook(&a) => self.discard_waiting(a, self.other_payer_refusal()),
            Some(a) => self.discard_waiting(a, self.quantum_refusal()),
            None => {}
        }
    }

    /// Compose starts a new draft ([`PqLook::new_draft`]).
    pub(in crate::app) fn quantum_new_draft(&mut self) {
        self.keys.pq_look.new_draft();
    }

    /// The saved quantum key was written or removed here: what was asked
    /// before does not count any more.
    pub(in crate::app) fn quantum_key_changed(&mut self, saved: PqSaved) {
        self.keys.pq_look.set(saved);
        if saved == PqSaved::Yes {
            self.keys.material.note_quantum_saved(QuantumSaved::InMemory, None); // just written
        }
        self.drop_quantum_tap();
    }

    /// End the wait of a Sign whose answer will not come.
    fn drop_quantum_tap(&mut self) {
        if let Some(a) = self.keys.pending_unlock.take_if(|p| p.quantum).and_then(|p| p.action) {
            self.discard_waiting(a, crate::copy::UNLOCK_CANCELLED);
        }
    }
}

#[cfg(test)]
impl PendingUnlock {
    pub(in crate::app) fn waiting(&self) -> Option<&Action> {
        self.action.as_ref()
    }
}
