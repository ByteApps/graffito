//! UI-written inputs: the typed channel for the view fields the Slint adapter
//! reads back from its window before every handler (`pull_inout` in
//! `src/shell_sync.rs`). Slint widgets own those values (text being typed,
//! toggles, selections, expanded flags); a native front end has no window for
//! the shell to read, so it sends each change as a [`ViewInput`] and the
//! driver applies it to `State.view` before the next handler runs.
//!
//! One variant per field, typed like the field: secrets (key import text,
//! passphrases, entropy salt, the Core RPC password, the quiz answer) are
//! [`Secret`], never a plain `String`. Fields the shell itself writes
//! (busy flags, toasts, derived labels, lists it builds) are not inputs; they
//! are listed in [`NOT_UI_WRITTEN`] with the reason. A test in the Slint
//! crate fails when `pull_inout` reads a field that is in neither list.

use crate::secret::Secret;
use crate::{Route, Views};

macro_rules! view_inputs {
    ($($var:ident($ty:ty) => $sec:ident . $field:ident,)*) => {
        /// A change the UI made to one view field. Applied in order with
        /// dispatched actions; does not by itself notify listeners.
        #[derive(Clone, Debug, PartialEq)]
        #[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
        pub enum ViewInput {
            $($var($ty),)*
        }

        impl ViewInput {
            /// Write the value into its view field.
            pub fn apply(self, v: &mut Views) {
                match self {
                    $(ViewInput::$var(x) => v.$sec.$field = x,)*
                }
            }

            /// `section.field` of this input's variant.
            pub fn field(&self) -> &'static str {
                match self {
                    $(ViewInput::$var(_) => concat!(stringify!($sec), ".", stringify!($field)),)*
                }
            }

            /// The value the view holds NOW in this input's field.
            pub fn current_in(&self, v: &Views) -> ViewInput {
                match self {
                    $(ViewInput::$var(_) => ViewInput::$var(v.$sec.$field.clone()),)*
                }
            }

            /// Every UI-written field's current value, in declaration order.
            pub fn snapshot(v: &Views) -> Vec<ViewInput> {
                vec![$(ViewInput::$var(v.$sec.$field.clone()),)*]
            }

            /// `section.field` of every variant, in declaration order.
            pub const FIELDS: &'static [&'static str] =
                &[$(concat!(stringify!($sec), ".", stringify!($field)),)*];
        }
    };
}

view_inputs! {
    Screen(Route) => ui.screen,
    Status(String) => ui.status,
    IcloudBackup(bool) => ui.icloud_backup,
    NoteViewId(String) => ui.note_view_id,
    PickingExtra(bool) => ui.picking_extra,
    ShowOversizeModal(bool) => ui.show_oversize_modal,
    ChangeAddress(String) => ui.change_address,
    ChangeExpanded(bool) => ui.change_expanded,
    SpendExpanded(bool) => ui.spend_expanded,
    FundExternal(bool) => ui.fund_external,
    FundRenameId(String) => ui.fund_rename_id,
    SpendingEnabled(bool) => ui.spending_enabled,
    CoinsSegment(String) => ui.coins_segment,
    PayFrom(String) => ui.pay_from,
    PayfromExpanded(bool) => ui.payfrom_expanded,
    SpendFromWallet(bool) => ui.spend_from_wallet,
    PayfromExpandedSource(String) => ui.payfrom_expanded_source,
    ChangeChoice(String) => ui.change_choice,
    Scanning(bool) => ui.scanning,
    ContactInput(String) => ui.contact_input,
    RenameAddress(String) => ui.rename_address,
    ConfirmRemoveAddress(String) => ui.confirm_remove_address,
    ShowResetConfirm(bool) => ui.show_reset_confirm,
    QrZoomOpen(bool) => ui.qr_zoom_open,
    NodeIndex(i32) => ui.node_index,
    NodeAddressText(String) => ui.node_address_text,
    PqShowBackupConfirm(bool) => ui.pq_show_backup_confirm,
    PqShowReplaceConfirm(bool) => ui.pq_show_replace_confirm,
    PqShowExportPrivateConfirm(bool) => ui.pq_show_export_private_confirm,
    ShowBumpDialog(bool) => ui.show_bump_dialog,
    BumpRef(String) => ui.bump_ref,
    BumpIsNote(bool) => ui.bump_is_note,
    SweepDest(String) => ui.sweep_dest,
    SweepRate(String) => ui.sweep_rate,
    PickMode(String) => ui.pick_mode,
    SweepKind(String) => ui.sweep_kind,
    FundingReturn(Route) => ui.funding_return,
    ComposeReturn(Route) => ui.compose_return,
    NewWordCount(i32) => ui.new_word_count,
    ShowDiceClearConfirm(bool) => ui.show_dice_clear_confirm,
    ReturnScreen(Route) => ui.return_screen,
    NbRenameIndex(i32) => ui.nb_rename_index,
    FundRenameInput(String) => modals.fund_rename_input,
    RenameInput(String) => modals.rename_input,
    RenameSynced(bool) => modals.rename_synced,
    RenamePqInput(String) => modals.rename_pq_input,
    BumpRate(String) => modals.bump_rate,
    NbRenameInput(String) => modals.nb_rename_input,
    SettingsComposeOnly(bool) => settings.settings_compose_only,
    SettingsScrollY(f32) => settings.settings_scroll_y,
    ChunkText(String) => settings.chunk_text,
    ChunkCustom(bool) => settings.chunk_custom,
    LocktimeMode(String) => settings.locktime_mode,
    LocktimeText(String) => settings.locktime_text,
    NodeCustomText(String) => settings.node_custom_text,
    NodeAddressDirty(bool) => settings.node_address_dirty,
    NodeCustomDirty(bool) => settings.node_custom_dirty,
    ExplorerCustomDirty(bool) => settings.explorer_custom_dirty,
    NodeCoreUser(String) => settings.node_core_user,
    NodeCorePass(Secret) => settings.node_core_pass,
    NodeCoreSaveCreds(bool) => settings.node_core_save_creds,
    ExplorerIndex(i32) => settings.explorer_index,
    ExplorerCustomText(String) => settings.explorer_custom_text,
    ComposeDefaultVisibility(String) => settings.compose_default_visibility,
    ComposeDefaultFeeTier(String) => settings.compose_default_fee_tier,
    ComposeDefaultFeeRate(String) => settings.compose_default_fee_rate,
    ComposeDefaultGift(String) => settings.compose_default_gift,
    ComposeDefaultPayfrom(String) => settings.compose_default_payfrom,
    ComposeDefaultCoins(String) => settings.compose_default_coins,
    ComposeDefaultPqMlkem(String) => settings.compose_default_pq_mlkem,
    AdvancedExpanded(bool) => backup_words.advanced_expanded,
    EntropySalt(Secret) => backup_words.entropy_salt,
    SeedFromDice(bool) => backup_words.seed_from_dice,
    ImportText(Secret) => import_key.import_text,
    QuizAnswer(Secret) => quiz.quiz_answer,
    NotebookTitle(String) => home.notebook_title,
    FilterExpanded(bool) => home.filter_expanded,
    NoteUnlockPassphrase(Secret) => note.note_unlock_passphrase,
    ComposeText(String) => compose.compose_text,
    ComposePrivate(bool) => compose.compose_private,
    RateText(String) => compose.rate_text,
    FeeTier(i32) => compose.fee_tier,
    GiftSats(String) => compose.gift_sats,
    GiftExpanded(bool) => compose.gift_expanded,
    ComposeLocktimeMode(String) => compose.compose_locktime_mode,
    ComposeLocktimeHeight(String) => compose.compose_locktime_height,
    ComposeLocktimeExpanded(bool) => compose.compose_locktime_expanded,
    PqExpanded(bool) => compose.pq_expanded,
    PqPassphraseEnabled(bool) => compose.pq_passphrase_enabled,
    PqPassphraseText(Secret) => compose.pq_passphrase_text,
    PqMlkemEnabled(bool) => compose.pq_mlkem_enabled,
    PqPwCost(String) => compose.pq_pw_cost,
    SheetKind(String) => compose.sheet_kind,
    CardOpen(bool) => compose.card_open,
    PromoteDefault(bool) => compose.promote_default,
    CoinStrategy(i32) => pay_from.coin_strategy,
    NbExpanded(bool) => pay_from.nb_expanded,
    SpExpanded(bool) => pay_from.sp_expanded,
    SweepTier(i32) => sweep.sweep_tier,
    SweepRateText(String) => sweep.sweep_rate_text,
    SweepInputsExpanded(bool) => sweep.sweep_inputs_expanded,
    SweepFundExternal(bool) => sweep.sweep_fund_external,
    SweepLocktimeMode(String) => sweep.sweep_locktime_mode,
    SweepLocktimeHeight(String) => sweep.sweep_locktime_height,
    SweepLocktimeExpanded(bool) => sweep.sweep_locktime_expanded,
    SweepDestNote(String) => sweep.sweep_dest_note,
    FundingDescriptor(String) => funding_wallet_screen.funding_descriptor,
    AccountPage(i32) => account_picker.account_page,
    AccountPickMode(String) => account_picker.account_pick_mode,
    NbCreateName(String) => account_picker.nb_create_name,
    RevealShowSeedqr(bool) => private_keys.reveal_show_seedqr,
    RevealNbIndex(i32) => private_keys.reveal_nb_index,
    PqImportText(Secret) => quantum_keys.pq_import_text,
    PqGenExtra(Secret) => quantum_keys.pq_gen_extra,
    ShowArchived(bool) => notebooks.show_archived,
}

/// `section.field` pairs `pull_inout` reads that are NOT UI-written, each
/// with why.
pub const NOT_UI_WRITTEN: &[(&str, &str)] = &[
    ("ui.net_busy", "busy dot, written by the shell"),
    ("ui.wallet_scan_busy", "written by the shell"),
    ("ui.toast_text", "toast is shown by the shell (show_toast)"),
    ("ui.toast_open", "toast is shown by the shell"),
    ("ui.toast_nonce", "toast animation counter"),
    ("ui.toast_ticks", "toast animation counter"),
    ("ui.focus_back_scope_nonce", "Slint focus plumbing, no native equivalent"),
    ("ui.nav_back_nonce", "Slint back-key plumbing; native sends UiAction::NavBack"),
    ("ui.notebooks", "list built by the shell"),
    ("ui.senders", "list built by the shell"),
    ("modals.scan_progress", "written by the shell while scanning"),
    ("modals.scan_purpose", "written by the shell while scanning"),
    ("modals.scan_secure", "written by the shell while scanning"),
    ("home.hidden_senders_label", "derived by the shell"),
    ("settings.locktime_effective", "derived by the shell"),
    ("public_keys.reveal_public_rows", "rows built by the shell"),
    ("notebooks.archived_notebooks", "list built by the shell"),
    ("notebooks.archived_toggle_label", "derived by the shell"),
    ("notebooks.can_create_notebook", "derived by the shell"),
    ("confirm.wallet_tx_busy", "written by the shell"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn fields_are_unique_and_disjoint_from_the_exempt_list() {
        let mut seen = HashSet::new();
        for f in ViewInput::FIELDS {
            assert!(seen.insert(*f), "duplicate input field {f}");
        }
        for (f, why) in NOT_UI_WRITTEN {
            assert!(!seen.contains(f), "{f} is both an input and exempt");
            assert!(!why.is_empty());
        }
    }

    #[test]
    fn apply_writes_the_typed_field_and_keeps_secrets_redacted() {
        let mut v = Views::default();
        ViewInput::ComposeText("hello".into()).apply(&mut v);
        ViewInput::ImportText(Secret::from("abandon ability")).apply(&mut v);
        ViewInput::Screen(Route::Settings).apply(&mut v);
        assert_eq!(v.compose.compose_text, "hello");
        assert_eq!(v.import_key.import_text.as_str(), "abandon ability");
        assert_eq!(v.ui.screen, Route::Settings);
        let dbg = format!("{:?}", ViewInput::ImportText(Secret::from("abandon ability")));
        assert!(!dbg.contains("abandon"), "{dbg}");
    }
}
