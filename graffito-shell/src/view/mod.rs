//! One plain struct per Slint global of `ui/globals.slint`: one field per
//! property (`image` properties as QR matrices), in declaration order; the
//! `out` properties (computed in Slint) are not mirrored. `Default` equals the Slint
//! declared defaults.

use crate::items::*;
use crate::qr::SecretQrMatrix;
use crate::route::Route;
use crate::secret::{Secret, SecretList};

mod account_picker;
pub use account_picker::*;
mod activity;
pub use activity::*;
mod backup_words;
pub use backup_words::*;
mod change;
pub use change::*;
mod coins;
pub use coins::*;
mod compose;
pub use compose::*;
mod confirm;
pub use confirm::*;
mod contacts;
pub use contacts::*;
mod dice;
pub use dice::*;
mod entropy_source;
pub use entropy_source::*;
mod export_psbt;
pub use export_psbt::*;
mod funding_wallet_screen;
pub use funding_wallet_screen::*;
mod funding_wallets;
pub use funding_wallets::*;
mod home;
pub use home::*;
mod import_key;
pub use import_key::*;
mod import_signed_psbt;
pub use import_signed_psbt::*;
mod nbk;
pub use nbk::*;
mod nbk_cards;
pub use nbk_cards::*;
mod nbk_write;
pub use nbk_write::*;
mod note;
pub use note::*;
mod notebooks;
pub use notebooks::*;
mod onboarding;
pub use onboarding::*;
mod pay_from;
pub use pay_from::*;
mod private_keys;
pub use private_keys::*;
mod public_keys;
pub use public_keys::*;
mod quantum_keys;
pub use quantum_keys::*;
mod quiz;
pub use quiz::*;
mod settings;
pub use settings::*;
mod sweep;
pub use sweep::*;

/// View state of the Slint `Ui` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct UiView {
    /// `in-out`.
    pub screen: Route,
    /// `in-out`.
    pub status: String,
    /// `in-out`.
    pub net_busy: bool,
    /// `in-out`.
    pub wallet_scan_busy: bool,
    /// `in`. True while the fee rates are unknown and the fetch is still RUNNING
    /// (a failed fetch leaves it false so a tap can retry) and the open
    /// screen's rate is not a custom one: Sign / Combine are
    /// disabled until they land or the user types a custom rate.
    pub fees_pending: bool,
    /// `in-out`.
    pub toast_text: String,
    /// `in-out`.
    pub toast_open: bool,
    /// `in-out`.
    pub toast_nonce: i32,
    /// `in-out`.
    pub toast_ticks: i32,
    /// `in`.
    pub safe_top: f32,
    /// `in`.
    pub safe_bottom: f32,
    /// `in-out`. Apple: iCloud Keychain; Android: Block Store (as `icloud_enabled` and
    /// `UiAction::SetIcloudBackup`, whose names are kept).
    pub icloud_backup: bool,
    /// `in`.
    pub icloud_enabled: bool,
    /// `in`.
    pub terms_accept_mode: bool,
    /// `in`.
    pub apple_platform: bool,
    /// `in`.
    pub desktop_platform: bool,
    /// `in`.
    pub biometric_name: String,
    /// `in`.
    pub backup_words: Secret,
    /// `in`.
    pub backup_word_list: SecretList,
    /// `in`.
    pub address: String,
    /// `in`.
    pub notes: Vec<NoteItem>,
    /// `in-out`.
    pub note_view_id: String,
    /// `in`.
    pub note_locked: bool,
    /// `in`.
    pub note_unlock_show_button: bool,
    /// `in`.
    pub note_unlock_caption: String,
    /// `in`.
    pub to_label: String,
    /// `in-out`.
    pub picking_extra: bool,
    /// `in`.
    pub cost_fold: String,
    /// `in`.
    pub cost_total: String,
    /// `in`.
    pub compose_stage: String,
    /// `in`.
    pub directed: bool,
    /// `in`.
    pub pq_quantum_resistant: bool,
    /// `in-out`.
    pub show_oversize_modal: bool,
    /// `in-out`.
    pub change_address: String,
    /// `in-out`.
    pub change_expanded: bool,
    /// `in`.
    pub change_amount: String,
    /// `in`.
    pub spend_coins: Vec<SpendCoin>,
    /// `in`.
    pub spend_title: String,
    /// `in-out`.
    pub spend_expanded: bool,
    /// `in`.
    pub spend_enough: bool,
    /// `in-out`.
    pub fund_external: bool,
    /// `in`.
    pub funding_ready: bool,
    /// `in`.
    pub psbt_signed: bool,
    /// `in`.
    pub confirm_warn: String,
    /// `in`.
    pub funding_wallets: Vec<FundingWalletRow>,
    /// `in-out`.
    pub fund_rename_id: String,
    /// `in`.
    pub spending_capable: bool,
    /// `in-out`.
    pub spending_enabled: bool,
    /// `in`.
    pub spending_balance_line: String,
    /// `in-out`.
    pub coins_segment: String,
    /// `in-out`.
    pub pay_from: String,
    /// `in-out`.
    pub payfrom_expanded: bool,
    /// `in`.
    pub pay_from_balance: String,
    /// `in-out`.
    pub spend_from_wallet: bool,
    /// `in-out`.
    pub payfrom_expanded_source: String,
    /// `in`.
    pub payfrom_selected_line: String,
    /// `in`.
    pub mixed_linkage_hint: bool,
    /// `in`.
    pub change_dest_label: String,
    /// `in-out`.
    pub change_choice: String,
    /// `in-out`.
    pub scanning: bool,
    /// `in`.
    pub contacts: Vec<ContactItem>,
    /// `in-out`.
    pub contact_input: String,
    /// `in-out`.
    pub rename_address: String,
    /// `in`.
    pub rename_pq_display: String,
    /// `in-out`.
    pub confirm_remove_address: String,
    /// `in`.
    pub watch_only: bool,
    /// `in-out`.
    pub show_reset_confirm: bool,
    /// `in-out`.
    pub qr_zoom_open: bool,
    /// `in`.
    pub node_options: Vec<String>,
    /// `in-out`.
    pub node_index: i32,
    /// `in-out`.
    pub node_address_text: String,
    /// `in`.
    pub node_is_core: bool,
    /// `in`.
    pub node_is_electrum: bool,
    /// `in`.
    pub node_backend_label: String,
    /// `in`.
    pub node_health_warn: bool,
    /// `in`.
    pub reveal_fingerprint: String,
    /// `in`.
    pub reveal_public_hint: String,
    /// `in`.
    pub reveal_private_format: String,
    /// `in-out`.
    pub pq_show_backup_confirm: bool,
    /// `in`.
    pub pq_import_fp: String,
    /// `in`.
    pub pq_import_source: String,
    /// `in-out`.
    pub pq_show_replace_confirm: bool,
    /// `in-out`.
    pub pq_show_export_private_confirm: bool,
    /// `in`.
    pub coins: Vec<CoinItem>,
    /// `in`.
    pub coins_summary: String,
    /// `in`.
    pub activity: Vec<ActivityItem>,
    /// `in-out`.
    pub show_bump_dialog: bool,
    /// `in-out`.
    pub bump_ref: String,
    /// `in-out`.
    pub bump_is_note: bool,
    /// `in-out`.
    pub sweep_dest: String,
    /// `in-out`.
    pub sweep_rate: String,
    /// `in-out`.
    pub pick_mode: String,
    /// `in-out`.
    pub sweep_kind: String,
    /// `in-out`.
    pub funding_return: Route,
    /// `in-out`.
    pub compose_return: Route,
    /// `in-out`.
    pub new_word_count: i32,
    /// `in`.
    pub dice_count: i32,
    /// `in`.
    pub dice_hash: Secret,
    /// `in-out`.
    pub show_dice_clear_confirm: bool,
    /// `in-out`.
    pub return_screen: Route,
    /// `in-out`.
    pub notebooks: Vec<NotebookItem>,
    /// `in-out`.
    pub nb_rename_index: i32,
    /// `in-out`.
    pub senders: Vec<SenderItem>,
    /// `in-out`.
    pub focus_back_scope_nonce: i32,
    /// `in-out`.
    pub nav_back_nonce: i32,
    /// Native-only (2026-12-13): what the QR zoom shows. Set by
    /// `UiAction::OpenQrZoom` together with `qr_zoom_open`; empty when the
    /// zoom was opened by Slint (which keeps its own image).
    pub qr_zoom_title: String,
    /// Native-only: the text the zoomed QR encodes (the address or key).
    pub qr_zoom_value: String,
    /// Native-only: the zoomed QR's modules (empty when none).
    pub qr_zoom_qr: crate::qr::QrMatrix,
    /// `in`. True while `status` is the node's fee-too-low refusal
    /// (`copy::NODE_FEE_TOO_LOW`); derived from `status`, so it clears when
    /// the status is cleared or replaced. Native screens show "Change fee".
    pub status_fee_too_low: bool,
    /// `in`. Native-only: the question an import has stopped at, over the
    /// import screen (`Modal::ImportQuestion`). Raised only for a front end
    /// that said it asks (`AppConfig::asks_import_questions`). Answered with
    /// `UiAction::ImportQuestionAccept` or `ImportQuestionCancel`.
    pub import_question: crate::items::ImportQuestion,
    /// `in`. Its title.
    pub import_question_title: String,
    /// `in`. Its text.
    pub import_question_text: String,
    /// `in`. The cloud backup switch's label. Empty: not offered.
    pub cloud_backup_label: String,
    /// `in`. The switch's supporting text.
    pub cloud_backup_note: String,
    /// `in`. The detail of Settings' info hint for the row, with the risk: there while the
    /// owner's CHOICE is on, also when the switch shows off (not ready, no screen lock).
    /// While it is off for a missing screen lock the detail never asks to turn it off.
    /// Its paragraphs are parted by an empty line. Empty on the first-run pages. When it is non-empty the row has no supporting text:
    /// `cloud_backup_note` is the hint's own, and the icon of `cloud_backup_removing` goes
    /// with it.
    pub cloud_backup_info: String,
    /// `in`. True while the switch is off and disabled because a missing screen lock
    /// cleared the copy and the choice is still on. The row shows a warning icon.
    pub cloud_backup_removing: bool,
    /// `in`. True only when the switch is disabled for a missing screen lock: Settings
    /// shows "Set screen lock".
    pub cloud_backup_can_set_lock: bool,
    /// `in`. True while Settings shows "Keep Google backup off"
    /// (`UiAction::KeepCloudBackupOff`).
    pub cloud_backup_can_keep_off: bool,
    /// `in`. The "Replace the key in Google backup?" dialog is open
    /// (`UiAction::ConfirmReplaceCloudBackup`, `CancelCloudBackupQuestion`).
    pub show_replace_cloud_backup: bool,
    /// `in`. The backup holds another key's record: Settings shows that text and
    /// "Remove it" (`UiAction::RemoveOtherCloudBackup`).
    pub cloud_backup_other_key: bool,
    /// `in`. The confirmation of "Remove it" is open
    /// (`UiAction::ConfirmRemoveOtherCloudBackup`, `CancelCloudBackupQuestion`).
    pub show_remove_other_cloud_backup: bool,
    /// `in`. The one question about the backup, over the notebooks list
    /// (`UiAction::AnswerCloudBackupAsk`).
    pub show_cloud_backup_ask: bool,
    /// `in`. Its body, fixed while the dialog is open.
    pub cloud_backup_ask_body: String,
    /// `in`. A key read from the backup waits for its network and account, over
    /// Welcome (`UiAction::ConfirmRestore`, `CancelRestore`). It waits at most 5
    /// minutes and not once the app was away. This field and the four below are
    /// Android's; false or empty while nothing waits.
    pub show_restore_from_backup: bool,
    /// `in`. The network to start with, one of `restore_networks`. The account
    /// starts at 0. It does not follow what the user picks.
    pub restore_network: String,
    /// `in`. The networks to choose from, named as in `SettingsView::settings_network`.
    pub restore_networks: Vec<String>,
    /// `in`. Why the last Confirm was refused while the key still waits: the account
    /// or the network. Any other end is said in `status`, on Welcome.
    pub restore_refused: String,
    /// `in`. Confirm runs: the key is being saved.
    pub restore_confirming: bool,
    /// `in`. A copy of the key saved on this phone may be in this phone's Google backup,
    /// also while the switch shows off: for the question before an erase. Unknown counts
    /// as true, and so does a copy that was removed on this phone, by the owner or because
    /// the screen lock is gone: the one online goes with the phone's next backup, which
    /// nobody can see. False: without Google's backup; with no wallet open; for a lost key,
    /// whose copy an erase leaves alone; and once a read showed no copy of this key, with
    /// no store about it open and none removed here. True is no promise that an erase
    /// removes it: a copy that Graffito can't read stays, and so does the one of a saved
    /// key that doesn't open.
    pub cloud_backup_copy_may_be_there: bool,
    /// `in`. Native-only, Android. True while `status` says that a confirmed erase failed
    /// before it removed anything: an error, so its line has the error icon. Derived from
    /// `status`, so it clears when that is cleared or replaced. False says nothing about any
    /// other status: not that it is no error.
    pub status_erase_failed: bool,
}

impl Default for UiView {
    fn default() -> Self {
        Self {
            screen: Route::Onboarding,
            status: Default::default(),
            status_fee_too_low: false,
            net_busy: false,
            wallet_scan_busy: false,
            fees_pending: false,
            toast_text: Default::default(),
            toast_open: Default::default(),
            toast_nonce: Default::default(),
            toast_ticks: Default::default(),
            safe_top: 0.0,
            safe_bottom: 0.0,
            icloud_backup: false,
            icloud_enabled: false,
            terms_accept_mode: Default::default(),
            apple_platform: true,
            desktop_platform: true,
            biometric_name: "Touch ID".into(),
            backup_words: Default::default(),
            backup_word_list: Default::default(),
            address: Default::default(),
            notes: Default::default(),
            note_view_id: Default::default(),
            note_locked: Default::default(),
            note_unlock_show_button: Default::default(),
            note_unlock_caption: Default::default(),
            to_label: Default::default(),
            picking_extra: false,
            cost_fold: Default::default(),
            cost_total: Default::default(),
            compose_stage: Default::default(),
            directed: Default::default(),
            pq_quantum_resistant: Default::default(),
            show_oversize_modal: Default::default(),
            change_address: Default::default(),
            change_expanded: Default::default(),
            change_amount: Default::default(),
            spend_coins: Default::default(),
            spend_title: Default::default(),
            spend_expanded: Default::default(),
            spend_enough: true,
            fund_external: Default::default(),
            funding_ready: Default::default(),
            psbt_signed: Default::default(),
            confirm_warn: Default::default(),
            funding_wallets: Default::default(),
            fund_rename_id: Default::default(),
            spending_capable: Default::default(),
            spending_enabled: Default::default(),
            spending_balance_line: Default::default(),
            coins_segment: "notebook".into(),
            pay_from: "notebook".into(),
            payfrom_expanded: Default::default(),
            pay_from_balance: Default::default(),
            spend_from_wallet: Default::default(),
            payfrom_expanded_source: "".into(),
            payfrom_selected_line: Default::default(),
            mixed_linkage_hint: false,
            change_dest_label: "Notebook".into(),
            change_choice: "".into(),
            scanning: Default::default(),
            contacts: Default::default(),
            contact_input: Default::default(),
            rename_address: Default::default(),
            rename_pq_display: Default::default(),
            confirm_remove_address: Default::default(),
            watch_only: Default::default(),
            show_reset_confirm: Default::default(),
            qr_zoom_open: Default::default(),
            node_options: Default::default(),
            node_index: Default::default(),
            node_address_text: Default::default(),
            node_is_core: Default::default(),
            node_is_electrum: Default::default(),
            node_backend_label: Default::default(),
            node_health_warn: Default::default(),
            reveal_fingerprint: Default::default(),
            reveal_public_hint: Default::default(),
            reveal_private_format: Default::default(),
            pq_show_backup_confirm: Default::default(),
            pq_import_fp: Default::default(),
            pq_import_source: Default::default(),
            pq_show_replace_confirm: Default::default(),
            pq_show_export_private_confirm: Default::default(),
            coins: Default::default(),
            coins_summary: Default::default(),
            activity: Default::default(),
            show_bump_dialog: Default::default(),
            bump_ref: Default::default(),
            bump_is_note: Default::default(),
            sweep_dest: Default::default(),
            sweep_rate: "1".into(),
            pick_mode: "compose".into(),
            sweep_kind: "sweep".into(),
            funding_return: Route::Compose,
            compose_return: Route::Contacts,
            new_word_count: 12,
            dice_count: 0,
            dice_hash: Default::default(),
            show_dice_clear_confirm: false,
            return_screen: Route::Home,
            notebooks: Default::default(),
            nb_rename_index: -1,
            senders: Default::default(),
            focus_back_scope_nonce: 0,
            nav_back_nonce: 0,
            qr_zoom_title: Default::default(),
            qr_zoom_value: Default::default(),
            qr_zoom_qr: Default::default(),
            import_question: Default::default(),
            import_question_title: Default::default(),
            import_question_text: Default::default(),
            cloud_backup_label: Default::default(),
            cloud_backup_note: Default::default(),
            cloud_backup_info: Default::default(),
            cloud_backup_removing: Default::default(),
            cloud_backup_can_set_lock: Default::default(),
            cloud_backup_can_keep_off: Default::default(),
            show_replace_cloud_backup: Default::default(),
            cloud_backup_other_key: Default::default(),
            show_remove_other_cloud_backup: Default::default(),
            show_cloud_backup_ask: Default::default(),
            cloud_backup_ask_body: Default::default(),
            show_restore_from_backup: Default::default(),
            restore_network: Default::default(),
            restore_networks: Default::default(),
            restore_refused: Default::default(),
            restore_confirming: Default::default(),
            cloud_backup_copy_may_be_there: Default::default(),
            status_erase_failed: false,
        }
    }
}

/// View state of the Slint `Modals` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct ModalsView {
    /// `in`.
    pub ready: bool,
    /// `in`.
    pub oversize_offer_bump: bool,
    /// `in`.
    pub oversize_message: String,
    /// `in-out`.
    pub fund_rename_input: String,
    /// `in-out`.
    pub scan_progress: f32,
    /// `in`.
    pub scan_hint: String,
    /// What the open scan is for; `None` when none is open. Shell-written.
    pub scan_purpose: Option<crate::scan::ScanPurpose>,
    /// True while the open scan reads secret material (hide the screen from
    /// screenshots). Shell-written.
    pub scan_secure: bool,
    /// `in-out`.
    pub rename_input: String,
    /// `in-out`.
    pub rename_synced: bool,
    /// `in-out`.
    pub rename_pq_input: String,
    /// `in`.
    pub rename_pq_error: String,
    /// `in`.
    pub confirm_remove_name: String,
    /// `in`.
    pub pq_imported_private_value: Secret,
    /// `in`. QR of the imported ML-KEM private key.
    pub pq_imported_private_qr: SecretQrMatrix,
    /// `in`.
    pub bump_kind: String,
    /// `in`.
    pub bump_current: String,
    /// `in`.
    pub bump_min: String,
    /// `in`.
    pub bump_error: String,
    /// `in`.
    pub bump_new_fee: String,
    /// `in-out`.
    pub bump_rate: String,
    /// `in-out`.
    pub nb_rename_input: String,
}

impl Default for ModalsView {
    fn default() -> Self {
        Self {
            ready: false,
            oversize_offer_bump: Default::default(),
            oversize_message: Default::default(),
            fund_rename_input: Default::default(),
            scan_progress: Default::default(),
            scan_hint: "Point the QR code at the camera".into(),
            scan_purpose: None,
            scan_secure: false,
            rename_input: Default::default(),
            rename_synced: Default::default(),
            rename_pq_input: Default::default(),
            rename_pq_error: Default::default(),
            confirm_remove_name: Default::default(),
            pq_imported_private_value: Default::default(),
            pq_imported_private_qr: Default::default(),
            bump_kind: Default::default(),
            bump_current: Default::default(),
            bump_min: Default::default(),
            bump_error: Default::default(),
            bump_new_fee: Default::default(),
            bump_rate: Default::default(),
            nb_rename_input: Default::default(),
        }
    }
}

/// View state of the Slint `Info` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct InfoView {
    /// `in`.
    pub info_title: String,
    /// `in`.
    pub info_body: String,
    /// `in`.
    pub info_show_slint: bool,
}

impl Default for InfoView {
    fn default() -> Self {
        Self {
            info_title: Default::default(),
            info_body: Default::default(),
            info_show_slint: Default::default(),
        }
    }
}

/// View state of the Slint `Terms` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct TermsView {
    /// `in`.
    pub disclaimer_body: String,
}

impl Default for TermsView {
    fn default() -> Self {
        Self {
            disclaimer_body: Default::default(),
        }
    }
}

/// Slint properties of type `image` that the views do not carry.
/// `Ui.qr-zoom-image` is only ever assigned inside Slint (`Ui.qr-zoom-image =
/// <another QR property>`; Rust never reads or writes it); `Modals.camera-frame`
/// is live camera pixels. Every other image property is a QR matrix in its view.
pub const IMAGE_PROPS_NOT_IN_VIEW: &[&str] = &["Ui.qr-zoom-image", "Modals.camera-frame"];

/// Every mirrored global (all of `ui/globals.slint`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Views {
    pub ui: UiView,
    pub modals: ModalsView,
    pub info: InfoView,
    pub terms: TermsView,
    pub settings: SettingsView,
    pub backup_words: BackupWordsView,
    pub import_key: ImportKeyView,
    pub quiz: QuizView,
    pub home: HomeView,
    pub note: NoteView,
    pub compose: ComposeView,
    pub change: ChangeView,
    pub pay_from: PayFromView,
    pub sweep: SweepView,
    pub funding_wallet_screen: FundingWalletScreenView,
    pub export_psbt: ExportPsbtView,
    pub confirm: ConfirmView,
    pub coins: CoinsView,
    pub account_picker: AccountPickerView,
    pub public_keys: PublicKeysView,
    pub private_keys: PrivateKeysView,
    pub quantum_keys: QuantumKeysView,
    pub activity: ActivityView,
    pub onboarding: OnboardingView,
    pub dice: DiceView,
    pub entropy_source: EntropySourceView,
    pub contacts: ContactsView,
    pub funding_wallets: FundingWalletsView,
    pub import_signed_psbt: ImportSignedPsbtView,
    pub notebooks: NotebooksView,
    /// Native-only: the new notebooks.
    pub nbk_list: NbkListView,
    pub nbk: NbkView,
    pub nbk_add_bitcoin: NbkAddBitcoinView,
    /// Native-only: writing, reviewing and sending a note of theirs.
    pub nbk_write: NbkWriteView,
    pub nbk_review: Box<NbkReviewView>,
    pub nbk_sent: NbkSentView,
    pub nbk_faster: Box<NbkFasterView>,
    /// Native-only: contact cards, contacts, who sent a note, closing, and the bitcoin of all of them.
    // The large ones are boxed: a whole `Views` lies on the stack of the shell and of every test.
    pub nbk_own_card: Box<NbkOwnCardView>,
    pub nbk_record_card: Box<NbkRecordCardView>,
    pub nbk_card_settings: Box<NbkCardSettingsView>,
    pub nbk_contacts: NbkContactsView,
    pub nbk_add_contact: Box<NbkAddContactView>,
    pub nbk_contact: Box<NbkContactView>,
    pub nbk_compare: NbkCompareView,
    pub nbk_note_page: Box<NbkNoteView>,
    pub nbk_close: Box<NbkCloseView>,
    pub nbk_step_review: Box<NbkStepReviewView>,
    pub nbk_bitcoin: NbkBitcoinView,
    pub nbk_received_sats: Box<NbkReceivedSatsView>,
    pub nbk_phrase: NbkPhraseView,
}
