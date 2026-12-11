//! Sync adapter between `graffito-shell`'s plain-Rust view structs and the
//! Slint globals `Ui`, `Modals`, `Info` and `Terms`.
//!
//! * [`pull_all`] reads every non-image property into a [`Views`].
//! * [`pull_inout`] reads only the `in-out` properties (the UI can write
//!   those, so they must be re-read before Rust looks at them).
//! * [`push`] writes only the properties that differ between two [`Views`].
//!
//! Image properties (`Ui.qr-zoom-image`, `Modals.camera-frame`,
//! `Modals.pq-imported-private-qr`) stay Slint-only; see
//! `graffito_shell::IMAGE_PROPS_NOT_IN_VIEW`.
//!
//! The per-field code below is deliberately flat and repetitive: a new Slint
//! property is one line in each of `pull_all`, (`pull_inout`, `copy_inout`
//! when `in-out`) and `push`, plus the field in `graffito-shell`'s view. The
//! round-trip test fails if one is missed.

use crate::{
    ActivityItem, AppWindow, CoinItem, ContactItem, FundingWalletRow, Info, Modals, NoteItem,
    NotebookItem, Screen, SenderItem, SpendCoin, Terms, Ui,
};
use graffito_shell as sh;
use graffito_shell::{Route, Views};
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

/// Slint `Screen` -> shell `Route`.
pub(crate) fn route_from_screen(s: Screen) -> Route {
    match s {
        Screen::Onboarding => Route::Onboarding,
        Screen::ImportKey => Route::ImportKey,
        Screen::BackupWords => Route::BackupWords,
        Screen::Quiz => Route::Quiz,
        Screen::Home => Route::Home,
        Screen::Note => Route::Note,
        Screen::Compose => Route::Compose,
        Screen::Contacts => Route::Contacts,
        Screen::Settings => Route::Settings,
        Screen::AccountPicker => Route::AccountPicker,
        Screen::Coins => Route::Coins,
        Screen::Activity => Route::Activity,
        Screen::FundingWallet => Route::FundingWallet,
        Screen::ExportPsbt => Route::ExportPsbt,
        Screen::ImportSignedPsbt => Route::ImportSignedPsbt,
        Screen::FundingWallets => Route::FundingWallets,
        Screen::Sweep => Route::Sweep,
        Screen::Notebooks => Route::Notebooks,
        Screen::PublicKeys => Route::PublicKeys,
        Screen::PrivateKeys => Route::PrivateKeys,
        Screen::PayFrom => Route::PayFrom,
        Screen::Change => Route::Change,
        Screen::Terms => Route::Terms,
        Screen::Info => Route::Info,
        Screen::Confirm => Route::Confirm,
        Screen::EntropySource => Route::EntropySource,
        Screen::Dice => Route::Dice,
        Screen::QuantumKeys => Route::QuantumKeys,
    }
}

/// Shell `Route` -> Slint `Screen`.
pub(crate) fn screen_from_route(r: Route) -> Screen {
    match r {
        Route::Onboarding => Screen::Onboarding,
        Route::ImportKey => Screen::ImportKey,
        Route::BackupWords => Screen::BackupWords,
        Route::Quiz => Screen::Quiz,
        Route::Home => Screen::Home,
        Route::Note => Screen::Note,
        Route::Compose => Screen::Compose,
        Route::Contacts => Screen::Contacts,
        Route::Settings => Screen::Settings,
        Route::AccountPicker => Screen::AccountPicker,
        Route::Coins => Screen::Coins,
        Route::Activity => Screen::Activity,
        Route::FundingWallet => Screen::FundingWallet,
        Route::ExportPsbt => Screen::ExportPsbt,
        Route::ImportSignedPsbt => Screen::ImportSignedPsbt,
        Route::FundingWallets => Screen::FundingWallets,
        Route::Sweep => Screen::Sweep,
        Route::Notebooks => Screen::Notebooks,
        Route::PublicKeys => Screen::PublicKeys,
        Route::PrivateKeys => Screen::PrivateKeys,
        Route::PayFrom => Screen::PayFrom,
        Route::Change => Screen::Change,
        Route::Terms => Screen::Terms,
        Route::Info => Screen::Info,
        Route::Confirm => Screen::Confirm,
        Route::EntropySource => Screen::EntropySource,
        Route::Dice => Screen::Dice,
        Route::QuantumKeys => Screen::QuantumKeys,
    }
}

fn model_of<T: Clone + 'static>(rows: impl Iterator<Item = T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows.collect::<Vec<T>>()))
}

// ---- model element conversions (Slint <-> shell mirror) ----

fn note_item_from_slint(i: NoteItem) -> sh::NoteItem {
    sh::NoteItem {
        id: i.id.to_string(),
        title: i.title.to_string(),
        meta: i.meta.to_string(),
        badge: i.badge.to_string(),
        web_url: i.web_url.to_string(),
        private: i.private,
        locked: i.locked,
    }
}

fn note_item_to_slint(i: &sh::NoteItem) -> NoteItem {
    NoteItem {
        id: i.id.as_str().into(),
        title: i.title.as_str().into(),
        meta: i.meta.as_str().into(),
        badge: i.badge.as_str().into(),
        web_url: i.web_url.as_str().into(),
        private: i.private,
        locked: i.locked,
    }
}

fn notebook_item_from_slint(i: NotebookItem) -> sh::NotebookItem {
    sh::NotebookItem {
        index: i.index,
        name: i.name.to_string(),
        snippet: i.snippet.to_string(),
        meta: i.meta.to_string(),
        unread: i.unread.to_string(),
        active: i.active,
    }
}

fn notebook_item_to_slint(i: &sh::NotebookItem) -> NotebookItem {
    NotebookItem {
        index: i.index,
        name: i.name.as_str().into(),
        snippet: i.snippet.as_str().into(),
        meta: i.meta.as_str().into(),
        unread: i.unread.as_str().into(),
        active: i.active,
    }
}

fn sender_item_from_slint(i: SenderItem) -> sh::SenderItem {
    sh::SenderItem {
        key: i.key.to_string(),
        label: i.label.to_string(),
        sub: i.sub.to_string(),
        excluded: i.excluded,
    }
}

fn sender_item_to_slint(i: &sh::SenderItem) -> SenderItem {
    SenderItem {
        key: i.key.as_str().into(),
        label: i.label.as_str().into(),
        sub: i.sub.as_str().into(),
        excluded: i.excluded,
    }
}

fn contact_item_from_slint(i: ContactItem) -> sh::ContactItem {
    sh::ContactItem {
        address: i.address.to_string(),
        name: i.name.to_string(),
        synced: i.synced,
        sync_status: i.sync_status,
        pq: i.pq,
    }
}

fn contact_item_to_slint(i: &sh::ContactItem) -> ContactItem {
    ContactItem {
        address: i.address.as_str().into(),
        name: i.name.as_str().into(),
        synced: i.synced,
        sync_status: i.sync_status,
        pq: i.pq,
    }
}

fn coin_item_from_slint(i: CoinItem) -> sh::CoinItem {
    sh::CoinItem {
        outpoint: i.outpoint.to_string(),
        value: i.value.to_string(),
        status: i.status.to_string(),
        notebook: i.notebook.to_string(),
    }
}

fn coin_item_to_slint(i: &sh::CoinItem) -> CoinItem {
    CoinItem {
        outpoint: i.outpoint.as_str().into(),
        value: i.value.as_str().into(),
        status: i.status.as_str().into(),
        notebook: i.notebook.as_str().into(),
    }
}

fn spend_coin_from_slint(i: SpendCoin) -> sh::SpendCoin {
    sh::SpendCoin {
        outpoint: i.outpoint.to_string(),
        value: i.value.to_string(),
        confirmed: i.confirmed,
        selected: i.selected,
        txid_short: i.txid_short.to_string(),
        explorer: i.explorer.to_string(),
        tag: i.tag.to_string(),
    }
}

fn spend_coin_to_slint(i: &sh::SpendCoin) -> SpendCoin {
    SpendCoin {
        outpoint: i.outpoint.as_str().into(),
        value: i.value.as_str().into(),
        confirmed: i.confirmed,
        selected: i.selected,
        txid_short: i.txid_short.as_str().into(),
        explorer: i.explorer.as_str().into(),
        tag: i.tag.as_str().into(),
    }
}

fn funding_wallet_row_from_slint(i: FundingWalletRow) -> sh::FundingWalletRow {
    sh::FundingWalletRow {
        id: i.id.to_string(),
        label: i.label.to_string(),
        meta: i.meta.to_string(),
        active: i.active,
        change_addr: i.change_addr.to_string(),
        coins: i.coins.iter().map(spend_coin_from_slint).collect(),
        coin_title: i.coin_title.to_string(),
        expanded: i.expanded,
    }
}

fn funding_wallet_row_to_slint(i: &sh::FundingWalletRow) -> FundingWalletRow {
    FundingWalletRow {
        id: i.id.as_str().into(),
        label: i.label.as_str().into(),
        meta: i.meta.as_str().into(),
        active: i.active,
        change_addr: i.change_addr.as_str().into(),
        coins: model_of(i.coins.iter().map(spend_coin_to_slint)),
        coin_title: i.coin_title.as_str().into(),
        expanded: i.expanded,
    }
}

fn activity_item_from_slint(i: ActivityItem) -> sh::ActivityItem {
    sh::ActivityItem {
        ref_id: i.ref_id.to_string(),
        is_note: i.is_note,
        kind: i.kind.to_string(),
        title: i.title.to_string(),
        txid: i.txid.to_string(),
        fee_line: i.fee_line.to_string(),
        status: i.status.to_string(),
        explorer: i.explorer.to_string(),
        pending: i.pending,
        replaced: i.replaced.to_string(),
        notebook: i.notebook.to_string(),
        funded: i.funded.to_string(),
        busy: i.busy,
        bumpable: i.bumpable,
    }
}

fn activity_item_to_slint(i: &sh::ActivityItem) -> ActivityItem {
    ActivityItem {
        ref_id: i.ref_id.as_str().into(),
        is_note: i.is_note,
        kind: i.kind.as_str().into(),
        title: i.title.as_str().into(),
        txid: i.txid.as_str().into(),
        fee_line: i.fee_line.as_str().into(),
        status: i.status.as_str().into(),
        explorer: i.explorer.as_str().into(),
        pending: i.pending,
        replaced: i.replaced.as_str().into(),
        notebook: i.notebook.as_str().into(),
        funded: i.funded.as_str().into(),
        busy: i.busy,
        bumpable: i.bumpable,
    }
}

/// Read every non-image property of the four globals.
pub(crate) fn pull_all(w: &AppWindow) -> Views {
    let mut v = Views::default();
    {
        let g = w.global::<Ui>();
        v.ui.screen = route_from_screen(g.get_screen());
        v.ui.status = g.get_status().to_string();
        v.ui.net_busy = g.get_net_busy();
        v.ui.wallet_scan_busy = g.get_wallet_scan_busy();
        v.ui.toast_text = g.get_toast_text().to_string();
        v.ui.toast_open = g.get_toast_open();
        v.ui.toast_nonce = g.get_toast_nonce();
        v.ui.toast_ticks = g.get_toast_ticks();
        v.ui.safe_top = g.get_safe_top();
        v.ui.safe_bottom = g.get_safe_bottom();
        v.ui.icloud_backup = g.get_icloud_backup();
        v.ui.icloud_enabled = g.get_icloud_enabled();
        v.ui.terms_accept_mode = g.get_terms_accept_mode();
        v.ui.apple_platform = g.get_apple_platform();
        v.ui.desktop_platform = g.get_desktop_platform();
        v.ui.biometric_name = g.get_biometric_name().to_string();
        v.ui.backup_words = g.get_backup_words().as_str().into();
        v.ui.backup_word_list = g
            .get_backup_word_list()
            .iter()
            .map(|s| s.to_string())
            .collect();
        v.ui.address = g.get_address().to_string();
        v.ui.notes = g.get_notes().iter().map(note_item_from_slint).collect();
        v.ui.note_view_id = g.get_note_view_id().to_string();
        v.ui.note_locked = g.get_note_locked();
        v.ui.note_unlock_show_button = g.get_note_unlock_show_button();
        v.ui.note_unlock_caption = g.get_note_unlock_caption().to_string();
        v.ui.to_label = g.get_to_label().to_string();
        v.ui.picking_extra = g.get_picking_extra();
        v.ui.cost_fold = g.get_cost_fold().to_string();
        v.ui.cost_total = g.get_cost_total().to_string();
        v.ui.compose_stage = g.get_compose_stage().to_string();
        v.ui.directed = g.get_directed();
        v.ui.pq_quantum_resistant = g.get_pq_quantum_resistant();
        v.ui.show_oversize_modal = g.get_show_oversize_modal();
        v.ui.change_address = g.get_change_address().to_string();
        v.ui.change_expanded = g.get_change_expanded();
        v.ui.change_amount = g.get_change_amount().to_string();
        v.ui.spend_coins = g
            .get_spend_coins()
            .iter()
            .map(spend_coin_from_slint)
            .collect();
        v.ui.spend_title = g.get_spend_title().to_string();
        v.ui.spend_expanded = g.get_spend_expanded();
        v.ui.spend_enough = g.get_spend_enough();
        v.ui.fund_external = g.get_fund_external();
        v.ui.funding_ready = g.get_funding_ready();
        v.ui.psbt_signed = g.get_psbt_signed();
        v.ui.confirm_warn = g.get_confirm_warn().to_string();
        v.ui.funding_wallets = g
            .get_funding_wallets()
            .iter()
            .map(funding_wallet_row_from_slint)
            .collect();
        v.ui.fund_rename_id = g.get_fund_rename_id().to_string();
        v.ui.spending_capable = g.get_spending_capable();
        v.ui.spending_enabled = g.get_spending_enabled();
        v.ui.spending_balance_line = g.get_spending_balance_line().to_string();
        v.ui.coins_segment = g.get_coins_segment().to_string();
        v.ui.pay_from = g.get_pay_from().to_string();
        v.ui.payfrom_expanded = g.get_payfrom_expanded();
        v.ui.pay_from_balance = g.get_pay_from_balance().to_string();
        v.ui.spend_from_wallet = g.get_spend_from_wallet();
        v.ui.payfrom_expanded_source = g.get_payfrom_expanded_source().to_string();
        v.ui.payfrom_selected_line = g.get_payfrom_selected_line().to_string();
        v.ui.mixed_linkage_hint = g.get_mixed_linkage_hint();
        v.ui.change_dest_label = g.get_change_dest_label().to_string();
        v.ui.change_choice = g.get_change_choice().to_string();
        v.ui.scanning = g.get_scanning();
        v.ui.contacts = g
            .get_contacts()
            .iter()
            .map(contact_item_from_slint)
            .collect();
        v.ui.contact_input = g.get_contact_input().to_string();
        v.ui.rename_address = g.get_rename_address().to_string();
        v.ui.rename_pq_display = g.get_rename_pq_display().to_string();
        v.ui.confirm_remove_address = g.get_confirm_remove_address().to_string();
        v.ui.watch_only = g.get_watch_only();
        v.ui.show_reset_confirm = g.get_show_reset_confirm();
        v.ui.qr_zoom_open = g.get_qr_zoom_open();
        v.ui.node_options = g.get_node_options().iter().map(|s| s.to_string()).collect();
        v.ui.node_index = g.get_node_index();
        v.ui.node_address_text = g.get_node_address_text().to_string();
        v.ui.node_is_core = g.get_node_is_core();
        v.ui.node_is_electrum = g.get_node_is_electrum();
        v.ui.node_backend_label = g.get_node_backend_label().to_string();
        v.ui.node_health_warn = g.get_node_health_warn();
        v.ui.reveal_fingerprint = g.get_reveal_fingerprint().to_string();
        v.ui.reveal_public_hint = g.get_reveal_public_hint().to_string();
        v.ui.reveal_private_format = g.get_reveal_private_format().to_string();
        v.ui.pq_show_backup_confirm = g.get_pq_show_backup_confirm();
        v.ui.pq_import_fp = g.get_pq_import_fp().to_string();
        v.ui.pq_import_source = g.get_pq_import_source().to_string();
        v.ui.pq_show_replace_confirm = g.get_pq_show_replace_confirm();
        v.ui.pq_show_export_private_confirm = g.get_pq_show_export_private_confirm();
        v.ui.coins = g.get_coins().iter().map(coin_item_from_slint).collect();
        v.ui.coins_summary = g.get_coins_summary().to_string();
        v.ui.activity = g
            .get_activity()
            .iter()
            .map(activity_item_from_slint)
            .collect();
        v.ui.show_bump_dialog = g.get_show_bump_dialog();
        v.ui.bump_ref = g.get_bump_ref().to_string();
        v.ui.bump_is_note = g.get_bump_is_note();
        v.ui.sweep_dest = g.get_sweep_dest().to_string();
        v.ui.sweep_rate = g.get_sweep_rate().to_string();
        v.ui.pick_mode = g.get_pick_mode().to_string();
        v.ui.sweep_kind = g.get_sweep_kind().to_string();
        v.ui.funding_return = route_from_screen(g.get_funding_return());
        v.ui.compose_return = route_from_screen(g.get_compose_return());
        v.ui.new_word_count = g.get_new_word_count();
        v.ui.dice_count = g.get_dice_count();
        v.ui.dice_hash = g.get_dice_hash().to_string();
        v.ui.show_dice_clear_confirm = g.get_show_dice_clear_confirm();
        v.ui.return_screen = route_from_screen(g.get_return_screen());
        v.ui.notebooks = g
            .get_notebooks()
            .iter()
            .map(notebook_item_from_slint)
            .collect();
        v.ui.nb_rename_index = g.get_nb_rename_index();
        v.ui.senders = g.get_senders().iter().map(sender_item_from_slint).collect();
        v.ui.focus_back_scope_nonce = g.get_focus_back_scope_nonce();
        v.ui.nav_back_nonce = g.get_nav_back_nonce();
    }
    {
        let g = w.global::<Modals>();
        v.modals.ready = g.get_ready();
        v.modals.oversize_offer_bump = g.get_oversize_offer_bump();
        v.modals.oversize_message = g.get_oversize_message().to_string();
        v.modals.fund_rename_input = g.get_fund_rename_input().to_string();
        v.modals.scan_progress = g.get_scan_progress();
        v.modals.scan_hint = g.get_scan_hint().to_string();
        v.modals.rename_input = g.get_rename_input().to_string();
        v.modals.rename_synced = g.get_rename_synced();
        v.modals.rename_pq_input = g.get_rename_pq_input().to_string();
        v.modals.rename_pq_error = g.get_rename_pq_error().to_string();
        v.modals.confirm_remove_name = g.get_confirm_remove_name().to_string();
        v.modals.pq_imported_private_value = g.get_pq_imported_private_value().as_str().into();
        v.modals.bump_kind = g.get_bump_kind().to_string();
        v.modals.bump_current = g.get_bump_current().to_string();
        v.modals.bump_min = g.get_bump_min().to_string();
        v.modals.bump_error = g.get_bump_error().to_string();
        v.modals.bump_new_fee = g.get_bump_new_fee().to_string();
        v.modals.bump_rate = g.get_bump_rate().to_string();
        v.modals.nb_rename_input = g.get_nb_rename_input().to_string();
    }
    {
        let g = w.global::<Info>();
        v.info.info_title = g.get_info_title().to_string();
        v.info.info_body = g.get_info_body().to_string();
        v.info.info_show_slint = g.get_info_show_slint();
    }
    {
        let g = w.global::<Terms>();
        v.terms.disclaimer_body = g.get_disclaimer_body().to_string();
    }
    v
}

/// Re-read only the `in-out` properties into `v`.
pub(crate) fn pull_inout(w: &AppWindow, v: &mut Views) {
    {
        let g = w.global::<Ui>();
        v.ui.screen = route_from_screen(g.get_screen());
        v.ui.status = g.get_status().to_string();
        v.ui.net_busy = g.get_net_busy();
        v.ui.wallet_scan_busy = g.get_wallet_scan_busy();
        v.ui.toast_text = g.get_toast_text().to_string();
        v.ui.toast_open = g.get_toast_open();
        v.ui.toast_nonce = g.get_toast_nonce();
        v.ui.toast_ticks = g.get_toast_ticks();
        v.ui.icloud_backup = g.get_icloud_backup();
        v.ui.note_view_id = g.get_note_view_id().to_string();
        v.ui.picking_extra = g.get_picking_extra();
        v.ui.show_oversize_modal = g.get_show_oversize_modal();
        v.ui.change_address = g.get_change_address().to_string();
        v.ui.change_expanded = g.get_change_expanded();
        v.ui.spend_expanded = g.get_spend_expanded();
        v.ui.fund_external = g.get_fund_external();
        v.ui.fund_rename_id = g.get_fund_rename_id().to_string();
        v.ui.spending_enabled = g.get_spending_enabled();
        v.ui.coins_segment = g.get_coins_segment().to_string();
        v.ui.pay_from = g.get_pay_from().to_string();
        v.ui.payfrom_expanded = g.get_payfrom_expanded();
        v.ui.spend_from_wallet = g.get_spend_from_wallet();
        v.ui.payfrom_expanded_source = g.get_payfrom_expanded_source().to_string();
        v.ui.change_choice = g.get_change_choice().to_string();
        v.ui.scanning = g.get_scanning();
        v.ui.contact_input = g.get_contact_input().to_string();
        v.ui.rename_address = g.get_rename_address().to_string();
        v.ui.confirm_remove_address = g.get_confirm_remove_address().to_string();
        v.ui.show_reset_confirm = g.get_show_reset_confirm();
        v.ui.qr_zoom_open = g.get_qr_zoom_open();
        v.ui.node_index = g.get_node_index();
        v.ui.node_address_text = g.get_node_address_text().to_string();
        v.ui.pq_show_backup_confirm = g.get_pq_show_backup_confirm();
        v.ui.pq_show_replace_confirm = g.get_pq_show_replace_confirm();
        v.ui.pq_show_export_private_confirm = g.get_pq_show_export_private_confirm();
        v.ui.show_bump_dialog = g.get_show_bump_dialog();
        v.ui.bump_ref = g.get_bump_ref().to_string();
        v.ui.bump_is_note = g.get_bump_is_note();
        v.ui.sweep_dest = g.get_sweep_dest().to_string();
        v.ui.sweep_rate = g.get_sweep_rate().to_string();
        v.ui.pick_mode = g.get_pick_mode().to_string();
        v.ui.sweep_kind = g.get_sweep_kind().to_string();
        v.ui.funding_return = route_from_screen(g.get_funding_return());
        v.ui.compose_return = route_from_screen(g.get_compose_return());
        v.ui.new_word_count = g.get_new_word_count();
        v.ui.show_dice_clear_confirm = g.get_show_dice_clear_confirm();
        v.ui.return_screen = route_from_screen(g.get_return_screen());
        v.ui.notebooks = g
            .get_notebooks()
            .iter()
            .map(notebook_item_from_slint)
            .collect();
        v.ui.nb_rename_index = g.get_nb_rename_index();
        v.ui.senders = g.get_senders().iter().map(sender_item_from_slint).collect();
        v.ui.focus_back_scope_nonce = g.get_focus_back_scope_nonce();
        v.ui.nav_back_nonce = g.get_nav_back_nonce();
    }
    {
        let g = w.global::<Modals>();
        v.modals.fund_rename_input = g.get_fund_rename_input().to_string();
        v.modals.scan_progress = g.get_scan_progress();
        v.modals.rename_input = g.get_rename_input().to_string();
        v.modals.rename_synced = g.get_rename_synced();
        v.modals.rename_pq_input = g.get_rename_pq_input().to_string();
        v.modals.bump_rate = g.get_bump_rate().to_string();
        v.modals.nb_rename_input = g.get_nb_rename_input().to_string();
    }
}

/// Copy the `in-out` fields of `src` into `dst` (same field set as
/// [`pull_inout`]).
pub(crate) fn copy_inout(src: &Views, dst: &mut Views) {
    dst.ui.screen = src.ui.screen.clone();
    dst.ui.status = src.ui.status.clone();
    dst.ui.net_busy = src.ui.net_busy.clone();
    dst.ui.wallet_scan_busy = src.ui.wallet_scan_busy.clone();
    dst.ui.toast_text = src.ui.toast_text.clone();
    dst.ui.toast_open = src.ui.toast_open.clone();
    dst.ui.toast_nonce = src.ui.toast_nonce.clone();
    dst.ui.toast_ticks = src.ui.toast_ticks.clone();
    dst.ui.icloud_backup = src.ui.icloud_backup.clone();
    dst.ui.note_view_id = src.ui.note_view_id.clone();
    dst.ui.picking_extra = src.ui.picking_extra.clone();
    dst.ui.show_oversize_modal = src.ui.show_oversize_modal.clone();
    dst.ui.change_address = src.ui.change_address.clone();
    dst.ui.change_expanded = src.ui.change_expanded.clone();
    dst.ui.spend_expanded = src.ui.spend_expanded.clone();
    dst.ui.fund_external = src.ui.fund_external.clone();
    dst.ui.fund_rename_id = src.ui.fund_rename_id.clone();
    dst.ui.spending_enabled = src.ui.spending_enabled.clone();
    dst.ui.coins_segment = src.ui.coins_segment.clone();
    dst.ui.pay_from = src.ui.pay_from.clone();
    dst.ui.payfrom_expanded = src.ui.payfrom_expanded.clone();
    dst.ui.spend_from_wallet = src.ui.spend_from_wallet.clone();
    dst.ui.payfrom_expanded_source = src.ui.payfrom_expanded_source.clone();
    dst.ui.change_choice = src.ui.change_choice.clone();
    dst.ui.scanning = src.ui.scanning.clone();
    dst.ui.contact_input = src.ui.contact_input.clone();
    dst.ui.rename_address = src.ui.rename_address.clone();
    dst.ui.confirm_remove_address = src.ui.confirm_remove_address.clone();
    dst.ui.show_reset_confirm = src.ui.show_reset_confirm.clone();
    dst.ui.qr_zoom_open = src.ui.qr_zoom_open.clone();
    dst.ui.node_index = src.ui.node_index.clone();
    dst.ui.node_address_text = src.ui.node_address_text.clone();
    dst.ui.pq_show_backup_confirm = src.ui.pq_show_backup_confirm.clone();
    dst.ui.pq_show_replace_confirm = src.ui.pq_show_replace_confirm.clone();
    dst.ui.pq_show_export_private_confirm = src.ui.pq_show_export_private_confirm.clone();
    dst.ui.show_bump_dialog = src.ui.show_bump_dialog.clone();
    dst.ui.bump_ref = src.ui.bump_ref.clone();
    dst.ui.bump_is_note = src.ui.bump_is_note.clone();
    dst.ui.sweep_dest = src.ui.sweep_dest.clone();
    dst.ui.sweep_rate = src.ui.sweep_rate.clone();
    dst.ui.pick_mode = src.ui.pick_mode.clone();
    dst.ui.sweep_kind = src.ui.sweep_kind.clone();
    dst.ui.funding_return = src.ui.funding_return.clone();
    dst.ui.compose_return = src.ui.compose_return.clone();
    dst.ui.new_word_count = src.ui.new_word_count.clone();
    dst.ui.show_dice_clear_confirm = src.ui.show_dice_clear_confirm.clone();
    dst.ui.return_screen = src.ui.return_screen.clone();
    dst.ui.notebooks = src.ui.notebooks.clone();
    dst.ui.nb_rename_index = src.ui.nb_rename_index.clone();
    dst.ui.senders = src.ui.senders.clone();
    dst.ui.focus_back_scope_nonce = src.ui.focus_back_scope_nonce.clone();
    dst.ui.nav_back_nonce = src.ui.nav_back_nonce.clone();
    dst.modals.fund_rename_input = src.modals.fund_rename_input.clone();
    dst.modals.scan_progress = src.modals.scan_progress.clone();
    dst.modals.rename_input = src.modals.rename_input.clone();
    dst.modals.rename_synced = src.modals.rename_synced.clone();
    dst.modals.rename_pq_input = src.modals.rename_pq_input.clone();
    dst.modals.bump_rate = src.modals.bump_rate.clone();
    dst.modals.nb_rename_input = src.modals.nb_rename_input.clone();
}

/// `Ui.notes` is backed by one long-lived `VecModel` so a load-more only
/// appends rows (no reset, no flash, the Flickable keeps its scroll
/// position; see `update_home_notes`). When the live model is that
/// `VecModel` and `next` is `prev` plus appended rows, append; when the
/// model is a `VecModel` but the content changed otherwise, `set_vec` on it
/// (the same fallback `update_home_notes` takes); only when there is no
/// `VecModel` behind the property does a fresh one get installed.
fn push_notes(g: &Ui<'_>, prev: &[sh::NoteItem], next: &[sh::NoteItem]) {
    let rows = || next.iter().map(note_item_to_slint);
    let current = g.get_notes();
    if let Some(vm) = current.as_any().downcast_ref::<VecModel<NoteItem>>() {
        if vm.row_count() == prev.len() && next.len() >= prev.len() && next[..prev.len()] == *prev {
            vm.extend(next[prev.len()..].iter().map(note_item_to_slint));
        } else {
            vm.set_vec(rows().collect::<Vec<_>>());
        }
        // Not re-set: the property already holds this very model.
    } else {
        g.set_notes(model_of(rows()));
    }
}

/// Set exactly the properties whose value differs between `prev` and `next`.
pub(crate) fn push(w: &AppWindow, prev: &mut Views, next: &Views) {
    if prev == next {
        return;
    }
    {
        let g = w.global::<Ui>();
        if prev.ui.screen != next.ui.screen {
            g.set_screen(screen_from_route(next.ui.screen));
            prev.ui.screen = next.ui.screen;
        }
        if prev.ui.status != next.ui.status {
            g.set_status(next.ui.status.as_str().into());
            prev.ui.status = next.ui.status.clone();
        }
        if prev.ui.net_busy != next.ui.net_busy {
            g.set_net_busy(next.ui.net_busy);
            prev.ui.net_busy = next.ui.net_busy;
        }
        if prev.ui.wallet_scan_busy != next.ui.wallet_scan_busy {
            g.set_wallet_scan_busy(next.ui.wallet_scan_busy);
            prev.ui.wallet_scan_busy = next.ui.wallet_scan_busy;
        }
        if prev.ui.toast_text != next.ui.toast_text {
            g.set_toast_text(next.ui.toast_text.as_str().into());
            prev.ui.toast_text = next.ui.toast_text.clone();
        }
        if prev.ui.toast_open != next.ui.toast_open {
            g.set_toast_open(next.ui.toast_open);
            prev.ui.toast_open = next.ui.toast_open;
        }
        if prev.ui.toast_nonce != next.ui.toast_nonce {
            g.set_toast_nonce(next.ui.toast_nonce);
            prev.ui.toast_nonce = next.ui.toast_nonce;
        }
        if prev.ui.toast_ticks != next.ui.toast_ticks {
            g.set_toast_ticks(next.ui.toast_ticks);
            prev.ui.toast_ticks = next.ui.toast_ticks;
        }
        if prev.ui.safe_top != next.ui.safe_top {
            g.set_safe_top(next.ui.safe_top);
            prev.ui.safe_top = next.ui.safe_top;
        }
        if prev.ui.safe_bottom != next.ui.safe_bottom {
            g.set_safe_bottom(next.ui.safe_bottom);
            prev.ui.safe_bottom = next.ui.safe_bottom;
        }
        if prev.ui.icloud_backup != next.ui.icloud_backup {
            g.set_icloud_backup(next.ui.icloud_backup);
            prev.ui.icloud_backup = next.ui.icloud_backup;
        }
        if prev.ui.icloud_enabled != next.ui.icloud_enabled {
            g.set_icloud_enabled(next.ui.icloud_enabled);
            prev.ui.icloud_enabled = next.ui.icloud_enabled;
        }
        if prev.ui.terms_accept_mode != next.ui.terms_accept_mode {
            g.set_terms_accept_mode(next.ui.terms_accept_mode);
            prev.ui.terms_accept_mode = next.ui.terms_accept_mode;
        }
        if prev.ui.apple_platform != next.ui.apple_platform {
            g.set_apple_platform(next.ui.apple_platform);
            prev.ui.apple_platform = next.ui.apple_platform;
        }
        if prev.ui.desktop_platform != next.ui.desktop_platform {
            g.set_desktop_platform(next.ui.desktop_platform);
            prev.ui.desktop_platform = next.ui.desktop_platform;
        }
        if prev.ui.biometric_name != next.ui.biometric_name {
            g.set_biometric_name(next.ui.biometric_name.as_str().into());
            prev.ui.biometric_name = next.ui.biometric_name.clone();
        }
        if prev.ui.backup_words != next.ui.backup_words {
            g.set_backup_words(next.ui.backup_words.as_str().into());
            prev.ui.backup_words = next.ui.backup_words.clone();
        }
        if prev.ui.backup_word_list != next.ui.backup_word_list {
            g.set_backup_word_list(model_of(
                next.ui
                    .backup_word_list
                    .iter()
                    .map(|s| SharedString::from(s.as_str())),
            ));
            prev.ui.backup_word_list = next.ui.backup_word_list.clone();
        }
        if prev.ui.address != next.ui.address {
            g.set_address(next.ui.address.as_str().into());
            prev.ui.address = next.ui.address.clone();
        }
        if prev.ui.notes != next.ui.notes {
            push_notes(&g, &prev.ui.notes, &next.ui.notes);
            prev.ui.notes = next.ui.notes.clone();
        }
        if prev.ui.note_view_id != next.ui.note_view_id {
            g.set_note_view_id(next.ui.note_view_id.as_str().into());
            prev.ui.note_view_id = next.ui.note_view_id.clone();
        }
        if prev.ui.note_locked != next.ui.note_locked {
            g.set_note_locked(next.ui.note_locked);
            prev.ui.note_locked = next.ui.note_locked;
        }
        if prev.ui.note_unlock_show_button != next.ui.note_unlock_show_button {
            g.set_note_unlock_show_button(next.ui.note_unlock_show_button);
            prev.ui.note_unlock_show_button = next.ui.note_unlock_show_button;
        }
        if prev.ui.note_unlock_caption != next.ui.note_unlock_caption {
            g.set_note_unlock_caption(next.ui.note_unlock_caption.as_str().into());
            prev.ui.note_unlock_caption = next.ui.note_unlock_caption.clone();
        }
        if prev.ui.to_label != next.ui.to_label {
            g.set_to_label(next.ui.to_label.as_str().into());
            prev.ui.to_label = next.ui.to_label.clone();
        }
        if prev.ui.picking_extra != next.ui.picking_extra {
            g.set_picking_extra(next.ui.picking_extra);
            prev.ui.picking_extra = next.ui.picking_extra;
        }
        if prev.ui.cost_fold != next.ui.cost_fold {
            g.set_cost_fold(next.ui.cost_fold.as_str().into());
            prev.ui.cost_fold = next.ui.cost_fold.clone();
        }
        if prev.ui.cost_total != next.ui.cost_total {
            g.set_cost_total(next.ui.cost_total.as_str().into());
            prev.ui.cost_total = next.ui.cost_total.clone();
        }
        if prev.ui.compose_stage != next.ui.compose_stage {
            g.set_compose_stage(next.ui.compose_stage.as_str().into());
            prev.ui.compose_stage = next.ui.compose_stage.clone();
        }
        if prev.ui.directed != next.ui.directed {
            g.set_directed(next.ui.directed);
            prev.ui.directed = next.ui.directed;
        }
        if prev.ui.pq_quantum_resistant != next.ui.pq_quantum_resistant {
            g.set_pq_quantum_resistant(next.ui.pq_quantum_resistant);
            prev.ui.pq_quantum_resistant = next.ui.pq_quantum_resistant;
        }
        if prev.ui.show_oversize_modal != next.ui.show_oversize_modal {
            g.set_show_oversize_modal(next.ui.show_oversize_modal);
            prev.ui.show_oversize_modal = next.ui.show_oversize_modal;
        }
        if prev.ui.change_address != next.ui.change_address {
            g.set_change_address(next.ui.change_address.as_str().into());
            prev.ui.change_address = next.ui.change_address.clone();
        }
        if prev.ui.change_expanded != next.ui.change_expanded {
            g.set_change_expanded(next.ui.change_expanded);
            prev.ui.change_expanded = next.ui.change_expanded;
        }
        if prev.ui.change_amount != next.ui.change_amount {
            g.set_change_amount(next.ui.change_amount.as_str().into());
            prev.ui.change_amount = next.ui.change_amount.clone();
        }
        if prev.ui.spend_coins != next.ui.spend_coins {
            g.set_spend_coins(model_of(
                next.ui.spend_coins.iter().map(spend_coin_to_slint),
            ));
            prev.ui.spend_coins = next.ui.spend_coins.clone();
        }
        if prev.ui.spend_title != next.ui.spend_title {
            g.set_spend_title(next.ui.spend_title.as_str().into());
            prev.ui.spend_title = next.ui.spend_title.clone();
        }
        if prev.ui.spend_expanded != next.ui.spend_expanded {
            g.set_spend_expanded(next.ui.spend_expanded);
            prev.ui.spend_expanded = next.ui.spend_expanded;
        }
        if prev.ui.spend_enough != next.ui.spend_enough {
            g.set_spend_enough(next.ui.spend_enough);
            prev.ui.spend_enough = next.ui.spend_enough;
        }
        if prev.ui.fund_external != next.ui.fund_external {
            g.set_fund_external(next.ui.fund_external);
            prev.ui.fund_external = next.ui.fund_external;
        }
        if prev.ui.funding_ready != next.ui.funding_ready {
            g.set_funding_ready(next.ui.funding_ready);
            prev.ui.funding_ready = next.ui.funding_ready;
        }
        if prev.ui.psbt_signed != next.ui.psbt_signed {
            g.set_psbt_signed(next.ui.psbt_signed);
            prev.ui.psbt_signed = next.ui.psbt_signed;
        }
        if prev.ui.confirm_warn != next.ui.confirm_warn {
            g.set_confirm_warn(next.ui.confirm_warn.as_str().into());
            prev.ui.confirm_warn = next.ui.confirm_warn.clone();
        }
        if prev.ui.funding_wallets != next.ui.funding_wallets {
            g.set_funding_wallets(model_of(
                next.ui
                    .funding_wallets
                    .iter()
                    .map(funding_wallet_row_to_slint),
            ));
            prev.ui.funding_wallets = next.ui.funding_wallets.clone();
        }
        if prev.ui.fund_rename_id != next.ui.fund_rename_id {
            g.set_fund_rename_id(next.ui.fund_rename_id.as_str().into());
            prev.ui.fund_rename_id = next.ui.fund_rename_id.clone();
        }
        if prev.ui.spending_capable != next.ui.spending_capable {
            g.set_spending_capable(next.ui.spending_capable);
            prev.ui.spending_capable = next.ui.spending_capable;
        }
        if prev.ui.spending_enabled != next.ui.spending_enabled {
            g.set_spending_enabled(next.ui.spending_enabled);
            prev.ui.spending_enabled = next.ui.spending_enabled;
        }
        if prev.ui.spending_balance_line != next.ui.spending_balance_line {
            g.set_spending_balance_line(next.ui.spending_balance_line.as_str().into());
            prev.ui.spending_balance_line = next.ui.spending_balance_line.clone();
        }
        if prev.ui.coins_segment != next.ui.coins_segment {
            g.set_coins_segment(next.ui.coins_segment.as_str().into());
            prev.ui.coins_segment = next.ui.coins_segment.clone();
        }
        if prev.ui.pay_from != next.ui.pay_from {
            g.set_pay_from(next.ui.pay_from.as_str().into());
            prev.ui.pay_from = next.ui.pay_from.clone();
        }
        if prev.ui.payfrom_expanded != next.ui.payfrom_expanded {
            g.set_payfrom_expanded(next.ui.payfrom_expanded);
            prev.ui.payfrom_expanded = next.ui.payfrom_expanded;
        }
        if prev.ui.pay_from_balance != next.ui.pay_from_balance {
            g.set_pay_from_balance(next.ui.pay_from_balance.as_str().into());
            prev.ui.pay_from_balance = next.ui.pay_from_balance.clone();
        }
        if prev.ui.spend_from_wallet != next.ui.spend_from_wallet {
            g.set_spend_from_wallet(next.ui.spend_from_wallet);
            prev.ui.spend_from_wallet = next.ui.spend_from_wallet;
        }
        if prev.ui.payfrom_expanded_source != next.ui.payfrom_expanded_source {
            g.set_payfrom_expanded_source(next.ui.payfrom_expanded_source.as_str().into());
            prev.ui.payfrom_expanded_source = next.ui.payfrom_expanded_source.clone();
        }
        if prev.ui.payfrom_selected_line != next.ui.payfrom_selected_line {
            g.set_payfrom_selected_line(next.ui.payfrom_selected_line.as_str().into());
            prev.ui.payfrom_selected_line = next.ui.payfrom_selected_line.clone();
        }
        if prev.ui.mixed_linkage_hint != next.ui.mixed_linkage_hint {
            g.set_mixed_linkage_hint(next.ui.mixed_linkage_hint);
            prev.ui.mixed_linkage_hint = next.ui.mixed_linkage_hint;
        }
        if prev.ui.change_dest_label != next.ui.change_dest_label {
            g.set_change_dest_label(next.ui.change_dest_label.as_str().into());
            prev.ui.change_dest_label = next.ui.change_dest_label.clone();
        }
        if prev.ui.change_choice != next.ui.change_choice {
            g.set_change_choice(next.ui.change_choice.as_str().into());
            prev.ui.change_choice = next.ui.change_choice.clone();
        }
        if prev.ui.scanning != next.ui.scanning {
            g.set_scanning(next.ui.scanning);
            prev.ui.scanning = next.ui.scanning;
        }
        if prev.ui.contacts != next.ui.contacts {
            g.set_contacts(model_of(next.ui.contacts.iter().map(contact_item_to_slint)));
            prev.ui.contacts = next.ui.contacts.clone();
        }
        if prev.ui.contact_input != next.ui.contact_input {
            g.set_contact_input(next.ui.contact_input.as_str().into());
            prev.ui.contact_input = next.ui.contact_input.clone();
        }
        if prev.ui.rename_address != next.ui.rename_address {
            g.set_rename_address(next.ui.rename_address.as_str().into());
            prev.ui.rename_address = next.ui.rename_address.clone();
        }
        if prev.ui.rename_pq_display != next.ui.rename_pq_display {
            g.set_rename_pq_display(next.ui.rename_pq_display.as_str().into());
            prev.ui.rename_pq_display = next.ui.rename_pq_display.clone();
        }
        if prev.ui.confirm_remove_address != next.ui.confirm_remove_address {
            g.set_confirm_remove_address(next.ui.confirm_remove_address.as_str().into());
            prev.ui.confirm_remove_address = next.ui.confirm_remove_address.clone();
        }
        if prev.ui.watch_only != next.ui.watch_only {
            g.set_watch_only(next.ui.watch_only);
            prev.ui.watch_only = next.ui.watch_only;
        }
        if prev.ui.show_reset_confirm != next.ui.show_reset_confirm {
            g.set_show_reset_confirm(next.ui.show_reset_confirm);
            prev.ui.show_reset_confirm = next.ui.show_reset_confirm;
        }
        if prev.ui.qr_zoom_open != next.ui.qr_zoom_open {
            g.set_qr_zoom_open(next.ui.qr_zoom_open);
            prev.ui.qr_zoom_open = next.ui.qr_zoom_open;
        }
        if prev.ui.node_options != next.ui.node_options {
            g.set_node_options(model_of(
                next.ui
                    .node_options
                    .iter()
                    .map(|s| SharedString::from(s.as_str())),
            ));
            prev.ui.node_options = next.ui.node_options.clone();
        }
        if prev.ui.node_index != next.ui.node_index {
            g.set_node_index(next.ui.node_index);
            prev.ui.node_index = next.ui.node_index;
        }
        if prev.ui.node_address_text != next.ui.node_address_text {
            g.set_node_address_text(next.ui.node_address_text.as_str().into());
            prev.ui.node_address_text = next.ui.node_address_text.clone();
        }
        if prev.ui.node_is_core != next.ui.node_is_core {
            g.set_node_is_core(next.ui.node_is_core);
            prev.ui.node_is_core = next.ui.node_is_core;
        }
        if prev.ui.node_is_electrum != next.ui.node_is_electrum {
            g.set_node_is_electrum(next.ui.node_is_electrum);
            prev.ui.node_is_electrum = next.ui.node_is_electrum;
        }
        if prev.ui.node_backend_label != next.ui.node_backend_label {
            g.set_node_backend_label(next.ui.node_backend_label.as_str().into());
            prev.ui.node_backend_label = next.ui.node_backend_label.clone();
        }
        if prev.ui.node_health_warn != next.ui.node_health_warn {
            g.set_node_health_warn(next.ui.node_health_warn);
            prev.ui.node_health_warn = next.ui.node_health_warn;
        }
        if prev.ui.reveal_fingerprint != next.ui.reveal_fingerprint {
            g.set_reveal_fingerprint(next.ui.reveal_fingerprint.as_str().into());
            prev.ui.reveal_fingerprint = next.ui.reveal_fingerprint.clone();
        }
        if prev.ui.reveal_public_hint != next.ui.reveal_public_hint {
            g.set_reveal_public_hint(next.ui.reveal_public_hint.as_str().into());
            prev.ui.reveal_public_hint = next.ui.reveal_public_hint.clone();
        }
        if prev.ui.reveal_private_format != next.ui.reveal_private_format {
            g.set_reveal_private_format(next.ui.reveal_private_format.as_str().into());
            prev.ui.reveal_private_format = next.ui.reveal_private_format.clone();
        }
        if prev.ui.pq_show_backup_confirm != next.ui.pq_show_backup_confirm {
            g.set_pq_show_backup_confirm(next.ui.pq_show_backup_confirm);
            prev.ui.pq_show_backup_confirm = next.ui.pq_show_backup_confirm;
        }
        if prev.ui.pq_import_fp != next.ui.pq_import_fp {
            g.set_pq_import_fp(next.ui.pq_import_fp.as_str().into());
            prev.ui.pq_import_fp = next.ui.pq_import_fp.clone();
        }
        if prev.ui.pq_import_source != next.ui.pq_import_source {
            g.set_pq_import_source(next.ui.pq_import_source.as_str().into());
            prev.ui.pq_import_source = next.ui.pq_import_source.clone();
        }
        if prev.ui.pq_show_replace_confirm != next.ui.pq_show_replace_confirm {
            g.set_pq_show_replace_confirm(next.ui.pq_show_replace_confirm);
            prev.ui.pq_show_replace_confirm = next.ui.pq_show_replace_confirm;
        }
        if prev.ui.pq_show_export_private_confirm != next.ui.pq_show_export_private_confirm {
            g.set_pq_show_export_private_confirm(next.ui.pq_show_export_private_confirm);
            prev.ui.pq_show_export_private_confirm = next.ui.pq_show_export_private_confirm;
        }
        if prev.ui.coins != next.ui.coins {
            g.set_coins(model_of(next.ui.coins.iter().map(coin_item_to_slint)));
            prev.ui.coins = next.ui.coins.clone();
        }
        if prev.ui.coins_summary != next.ui.coins_summary {
            g.set_coins_summary(next.ui.coins_summary.as_str().into());
            prev.ui.coins_summary = next.ui.coins_summary.clone();
        }
        if prev.ui.activity != next.ui.activity {
            g.set_activity(model_of(
                next.ui.activity.iter().map(activity_item_to_slint),
            ));
            prev.ui.activity = next.ui.activity.clone();
        }
        if prev.ui.show_bump_dialog != next.ui.show_bump_dialog {
            g.set_show_bump_dialog(next.ui.show_bump_dialog);
            prev.ui.show_bump_dialog = next.ui.show_bump_dialog;
        }
        if prev.ui.bump_ref != next.ui.bump_ref {
            g.set_bump_ref(next.ui.bump_ref.as_str().into());
            prev.ui.bump_ref = next.ui.bump_ref.clone();
        }
        if prev.ui.bump_is_note != next.ui.bump_is_note {
            g.set_bump_is_note(next.ui.bump_is_note);
            prev.ui.bump_is_note = next.ui.bump_is_note;
        }
        if prev.ui.sweep_dest != next.ui.sweep_dest {
            g.set_sweep_dest(next.ui.sweep_dest.as_str().into());
            prev.ui.sweep_dest = next.ui.sweep_dest.clone();
        }
        if prev.ui.sweep_rate != next.ui.sweep_rate {
            g.set_sweep_rate(next.ui.sweep_rate.as_str().into());
            prev.ui.sweep_rate = next.ui.sweep_rate.clone();
        }
        if prev.ui.pick_mode != next.ui.pick_mode {
            g.set_pick_mode(next.ui.pick_mode.as_str().into());
            prev.ui.pick_mode = next.ui.pick_mode.clone();
        }
        if prev.ui.sweep_kind != next.ui.sweep_kind {
            g.set_sweep_kind(next.ui.sweep_kind.as_str().into());
            prev.ui.sweep_kind = next.ui.sweep_kind.clone();
        }
        if prev.ui.funding_return != next.ui.funding_return {
            g.set_funding_return(screen_from_route(next.ui.funding_return));
            prev.ui.funding_return = next.ui.funding_return;
        }
        if prev.ui.compose_return != next.ui.compose_return {
            g.set_compose_return(screen_from_route(next.ui.compose_return));
            prev.ui.compose_return = next.ui.compose_return;
        }
        if prev.ui.new_word_count != next.ui.new_word_count {
            g.set_new_word_count(next.ui.new_word_count);
            prev.ui.new_word_count = next.ui.new_word_count;
        }
        if prev.ui.dice_count != next.ui.dice_count {
            g.set_dice_count(next.ui.dice_count);
            prev.ui.dice_count = next.ui.dice_count;
        }
        if prev.ui.dice_hash != next.ui.dice_hash {
            g.set_dice_hash(next.ui.dice_hash.as_str().into());
            prev.ui.dice_hash = next.ui.dice_hash.clone();
        }
        if prev.ui.show_dice_clear_confirm != next.ui.show_dice_clear_confirm {
            g.set_show_dice_clear_confirm(next.ui.show_dice_clear_confirm);
            prev.ui.show_dice_clear_confirm = next.ui.show_dice_clear_confirm;
        }
        if prev.ui.return_screen != next.ui.return_screen {
            g.set_return_screen(screen_from_route(next.ui.return_screen));
            prev.ui.return_screen = next.ui.return_screen;
        }
        if prev.ui.notebooks != next.ui.notebooks {
            g.set_notebooks(model_of(
                next.ui.notebooks.iter().map(notebook_item_to_slint),
            ));
            prev.ui.notebooks = next.ui.notebooks.clone();
        }
        if prev.ui.nb_rename_index != next.ui.nb_rename_index {
            g.set_nb_rename_index(next.ui.nb_rename_index);
            prev.ui.nb_rename_index = next.ui.nb_rename_index;
        }
        if prev.ui.senders != next.ui.senders {
            g.set_senders(model_of(next.ui.senders.iter().map(sender_item_to_slint)));
            prev.ui.senders = next.ui.senders.clone();
        }
        if prev.ui.focus_back_scope_nonce != next.ui.focus_back_scope_nonce {
            g.set_focus_back_scope_nonce(next.ui.focus_back_scope_nonce);
            prev.ui.focus_back_scope_nonce = next.ui.focus_back_scope_nonce;
        }
        if prev.ui.nav_back_nonce != next.ui.nav_back_nonce {
            g.set_nav_back_nonce(next.ui.nav_back_nonce);
            prev.ui.nav_back_nonce = next.ui.nav_back_nonce;
        }
    }
    {
        let g = w.global::<Modals>();
        if prev.modals.ready != next.modals.ready {
            g.set_ready(next.modals.ready);
            prev.modals.ready = next.modals.ready;
        }
        if prev.modals.oversize_offer_bump != next.modals.oversize_offer_bump {
            g.set_oversize_offer_bump(next.modals.oversize_offer_bump);
            prev.modals.oversize_offer_bump = next.modals.oversize_offer_bump;
        }
        if prev.modals.oversize_message != next.modals.oversize_message {
            g.set_oversize_message(next.modals.oversize_message.as_str().into());
            prev.modals.oversize_message = next.modals.oversize_message.clone();
        }
        if prev.modals.fund_rename_input != next.modals.fund_rename_input {
            g.set_fund_rename_input(next.modals.fund_rename_input.as_str().into());
            prev.modals.fund_rename_input = next.modals.fund_rename_input.clone();
        }
        if prev.modals.scan_progress != next.modals.scan_progress {
            g.set_scan_progress(next.modals.scan_progress);
            prev.modals.scan_progress = next.modals.scan_progress;
        }
        if prev.modals.scan_hint != next.modals.scan_hint {
            g.set_scan_hint(next.modals.scan_hint.as_str().into());
            prev.modals.scan_hint = next.modals.scan_hint.clone();
        }
        if prev.modals.rename_input != next.modals.rename_input {
            g.set_rename_input(next.modals.rename_input.as_str().into());
            prev.modals.rename_input = next.modals.rename_input.clone();
        }
        if prev.modals.rename_synced != next.modals.rename_synced {
            g.set_rename_synced(next.modals.rename_synced);
            prev.modals.rename_synced = next.modals.rename_synced;
        }
        if prev.modals.rename_pq_input != next.modals.rename_pq_input {
            g.set_rename_pq_input(next.modals.rename_pq_input.as_str().into());
            prev.modals.rename_pq_input = next.modals.rename_pq_input.clone();
        }
        if prev.modals.rename_pq_error != next.modals.rename_pq_error {
            g.set_rename_pq_error(next.modals.rename_pq_error.as_str().into());
            prev.modals.rename_pq_error = next.modals.rename_pq_error.clone();
        }
        if prev.modals.confirm_remove_name != next.modals.confirm_remove_name {
            g.set_confirm_remove_name(next.modals.confirm_remove_name.as_str().into());
            prev.modals.confirm_remove_name = next.modals.confirm_remove_name.clone();
        }
        if prev.modals.pq_imported_private_value != next.modals.pq_imported_private_value {
            g.set_pq_imported_private_value(next.modals.pq_imported_private_value.as_str().into());
            prev.modals.pq_imported_private_value = next.modals.pq_imported_private_value.clone();
        }
        if prev.modals.bump_kind != next.modals.bump_kind {
            g.set_bump_kind(next.modals.bump_kind.as_str().into());
            prev.modals.bump_kind = next.modals.bump_kind.clone();
        }
        if prev.modals.bump_current != next.modals.bump_current {
            g.set_bump_current(next.modals.bump_current.as_str().into());
            prev.modals.bump_current = next.modals.bump_current.clone();
        }
        if prev.modals.bump_min != next.modals.bump_min {
            g.set_bump_min(next.modals.bump_min.as_str().into());
            prev.modals.bump_min = next.modals.bump_min.clone();
        }
        if prev.modals.bump_error != next.modals.bump_error {
            g.set_bump_error(next.modals.bump_error.as_str().into());
            prev.modals.bump_error = next.modals.bump_error.clone();
        }
        if prev.modals.bump_new_fee != next.modals.bump_new_fee {
            g.set_bump_new_fee(next.modals.bump_new_fee.as_str().into());
            prev.modals.bump_new_fee = next.modals.bump_new_fee.clone();
        }
        if prev.modals.bump_rate != next.modals.bump_rate {
            g.set_bump_rate(next.modals.bump_rate.as_str().into());
            prev.modals.bump_rate = next.modals.bump_rate.clone();
        }
        if prev.modals.nb_rename_input != next.modals.nb_rename_input {
            g.set_nb_rename_input(next.modals.nb_rename_input.as_str().into());
            prev.modals.nb_rename_input = next.modals.nb_rename_input.clone();
        }
    }
    {
        let g = w.global::<Info>();
        if prev.info.info_title != next.info.info_title {
            g.set_info_title(next.info.info_title.as_str().into());
            prev.info.info_title = next.info.info_title.clone();
        }
        if prev.info.info_body != next.info.info_body {
            g.set_info_body(next.info.info_body.as_str().into());
            prev.info.info_body = next.info.info_body.clone();
        }
        if prev.info.info_show_slint != next.info.info_show_slint {
            g.set_info_show_slint(next.info.info_show_slint);
            prev.info.info_show_slint = next.info.info_show_slint;
        }
    }
    {
        let g = w.global::<Terms>();
        if prev.terms.disclaimer_body != next.terms.disclaimer_body {
            g.set_disclaimer_body(next.terms.disclaimer_body.as_str().into());
            prev.terms.disclaimer_body = next.terms.disclaimer_body.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next_route(r: Route) -> Route {
        if r == Route::Quiz {
            Route::Dice
        } else {
            Route::Quiz
        }
    }

    fn fill_note_item() -> Vec<sh::NoteItem> {
        vec![
            sh::NoteItem {
                id: "id-1".to_string(),
                title: "title-1".to_string(),
                meta: "meta-1".to_string(),
                badge: "badge-1".to_string(),
                web_url: "web_url-1".to_string(),
                private: true,
                locked: true,
            },
            sh::NoteItem {
                id: "id-2".to_string(),
                title: "title-2".to_string(),
                meta: "meta-2".to_string(),
                badge: "badge-2".to_string(),
                web_url: "web_url-2".to_string(),
                private: false,
                locked: false,
            },
        ]
    }

    fn fill_notebook_item() -> Vec<sh::NotebookItem> {
        vec![
            sh::NotebookItem {
                index: 4,
                name: "name-1".to_string(),
                snippet: "snippet-1".to_string(),
                meta: "meta-1".to_string(),
                unread: "unread-1".to_string(),
                active: true,
            },
            sh::NotebookItem {
                index: 7,
                name: "name-2".to_string(),
                snippet: "snippet-2".to_string(),
                meta: "meta-2".to_string(),
                unread: "unread-2".to_string(),
                active: false,
            },
        ]
    }

    fn fill_sender_item() -> Vec<sh::SenderItem> {
        vec![
            sh::SenderItem {
                key: "key-1".to_string(),
                label: "label-1".to_string(),
                sub: "sub-1".to_string(),
                excluded: true,
            },
            sh::SenderItem {
                key: "key-2".to_string(),
                label: "label-2".to_string(),
                sub: "sub-2".to_string(),
                excluded: false,
            },
        ]
    }

    fn fill_contact_item() -> Vec<sh::ContactItem> {
        vec![
            sh::ContactItem {
                address: "address-1".to_string(),
                name: "name-1".to_string(),
                synced: true,
                sync_status: 4,
                pq: true,
            },
            sh::ContactItem {
                address: "address-2".to_string(),
                name: "name-2".to_string(),
                synced: false,
                sync_status: 7,
                pq: false,
            },
        ]
    }

    fn fill_coin_item() -> Vec<sh::CoinItem> {
        vec![
            sh::CoinItem {
                outpoint: "outpoint-1".to_string(),
                value: "value-1".to_string(),
                status: "status-1".to_string(),
                notebook: "notebook-1".to_string(),
            },
            sh::CoinItem {
                outpoint: "outpoint-2".to_string(),
                value: "value-2".to_string(),
                status: "status-2".to_string(),
                notebook: "notebook-2".to_string(),
            },
        ]
    }

    fn fill_spend_coin() -> Vec<sh::SpendCoin> {
        vec![
            sh::SpendCoin {
                outpoint: "outpoint-1".to_string(),
                value: "value-1".to_string(),
                confirmed: true,
                selected: true,
                txid_short: "txid_short-1".to_string(),
                explorer: "explorer-1".to_string(),
                tag: "tag-1".to_string(),
            },
            sh::SpendCoin {
                outpoint: "outpoint-2".to_string(),
                value: "value-2".to_string(),
                confirmed: false,
                selected: false,
                txid_short: "txid_short-2".to_string(),
                explorer: "explorer-2".to_string(),
                tag: "tag-2".to_string(),
            },
        ]
    }

    fn fill_funding_wallet_row() -> Vec<sh::FundingWalletRow> {
        vec![
            sh::FundingWalletRow {
                id: "id-1".to_string(),
                label: "label-1".to_string(),
                meta: "meta-1".to_string(),
                active: true,
                change_addr: "change_addr-1".to_string(),
                coins: fill_spend_coin(),
                coin_title: "coin_title-1".to_string(),
                expanded: true,
            },
            sh::FundingWalletRow {
                id: "id-2".to_string(),
                label: "label-2".to_string(),
                meta: "meta-2".to_string(),
                active: false,
                change_addr: "change_addr-2".to_string(),
                coins: fill_spend_coin(),
                coin_title: "coin_title-2".to_string(),
                expanded: false,
            },
        ]
    }

    fn fill_activity_item() -> Vec<sh::ActivityItem> {
        vec![
            sh::ActivityItem {
                ref_id: "ref_id-1".to_string(),
                is_note: true,
                kind: "kind-1".to_string(),
                title: "title-1".to_string(),
                txid: "txid-1".to_string(),
                fee_line: "fee_line-1".to_string(),
                status: "status-1".to_string(),
                explorer: "explorer-1".to_string(),
                pending: true,
                replaced: "replaced-1".to_string(),
                notebook: "notebook-1".to_string(),
                funded: "funded-1".to_string(),
                busy: true,
                bumpable: true,
            },
            sh::ActivityItem {
                ref_id: "ref_id-2".to_string(),
                is_note: false,
                kind: "kind-2".to_string(),
                title: "title-2".to_string(),
                txid: "txid-2".to_string(),
                fee_line: "fee_line-2".to_string(),
                status: "status-2".to_string(),
                explorer: "explorer-2".to_string(),
                pending: false,
                replaced: "replaced-2".to_string(),
                notebook: "notebook-2".to_string(),
                funded: "funded-2".to_string(),
                busy: false,
                bumpable: false,
            },
        ]
    }

    /// A `Views` with a non-default value in every field.
    fn filled() -> Views {
        let mut v = Views::default();
        v.ui.screen = next_route(v.ui.screen);
        v.ui.status = "status-v".to_string();
        v.ui.net_busy = !v.ui.net_busy;
        v.ui.wallet_scan_busy = !v.ui.wallet_scan_busy;
        v.ui.toast_text = "toast_text-v".to_string();
        v.ui.toast_open = !v.ui.toast_open;
        v.ui.toast_nonce = v.ui.toast_nonce + 14;
        v.ui.toast_ticks = v.ui.toast_ticks + 15;
        v.ui.safe_top = v.ui.safe_top + 9.5;
        v.ui.safe_bottom = v.ui.safe_bottom + 10.5;
        v.ui.icloud_backup = !v.ui.icloud_backup;
        v.ui.icloud_enabled = !v.ui.icloud_enabled;
        v.ui.terms_accept_mode = !v.ui.terms_accept_mode;
        v.ui.apple_platform = !v.ui.apple_platform;
        v.ui.desktop_platform = !v.ui.desktop_platform;
        v.ui.biometric_name = "biometric_name-v".to_string();
        v.ui.backup_words = "backup_words-v".into();
        v.ui.backup_word_list = vec![
            "backup_word_list-a".to_string(),
            "backup_word_list-b".to_string(),
        ].into();
        v.ui.address = "address-v".to_string();
        v.ui.notes = fill_note_item();
        v.ui.note_view_id = "note_view_id-v".to_string();
        v.ui.note_locked = !v.ui.note_locked;
        v.ui.note_unlock_show_button = !v.ui.note_unlock_show_button;
        v.ui.note_unlock_caption = "note_unlock_caption-v".to_string();
        v.ui.to_label = "to_label-v".to_string();
        v.ui.picking_extra = !v.ui.picking_extra;
        v.ui.cost_fold = "cost_fold-v".to_string();
        v.ui.cost_total = "cost_total-v".to_string();
        v.ui.compose_stage = "compose_stage-v".to_string();
        v.ui.directed = !v.ui.directed;
        v.ui.pq_quantum_resistant = !v.ui.pq_quantum_resistant;
        v.ui.show_oversize_modal = !v.ui.show_oversize_modal;
        v.ui.change_address = "change_address-v".to_string();
        v.ui.change_expanded = !v.ui.change_expanded;
        v.ui.change_amount = "change_amount-v".to_string();
        v.ui.spend_coins = fill_spend_coin();
        v.ui.spend_title = "spend_title-v".to_string();
        v.ui.spend_expanded = !v.ui.spend_expanded;
        v.ui.spend_enough = !v.ui.spend_enough;
        v.ui.fund_external = !v.ui.fund_external;
        v.ui.funding_ready = !v.ui.funding_ready;
        v.ui.psbt_signed = !v.ui.psbt_signed;
        v.ui.confirm_warn = "confirm_warn-v".to_string();
        v.ui.funding_wallets = fill_funding_wallet_row();
        v.ui.fund_rename_id = "fund_rename_id-v".to_string();
        v.ui.spending_capable = !v.ui.spending_capable;
        v.ui.spending_enabled = !v.ui.spending_enabled;
        v.ui.spending_balance_line = "spending_balance_line-v".to_string();
        v.ui.coins_segment = "coins_segment-v".to_string();
        v.ui.pay_from = "pay_from-v".to_string();
        v.ui.payfrom_expanded = !v.ui.payfrom_expanded;
        v.ui.pay_from_balance = "pay_from_balance-v".to_string();
        v.ui.spend_from_wallet = !v.ui.spend_from_wallet;
        v.ui.payfrom_expanded_source = "payfrom_expanded_source-v".to_string();
        v.ui.payfrom_selected_line = "payfrom_selected_line-v".to_string();
        v.ui.mixed_linkage_hint = !v.ui.mixed_linkage_hint;
        v.ui.change_dest_label = "change_dest_label-v".to_string();
        v.ui.change_choice = "change_choice-v".to_string();
        v.ui.scanning = !v.ui.scanning;
        v.ui.contacts = fill_contact_item();
        v.ui.contact_input = "contact_input-v".to_string();
        v.ui.rename_address = "rename_address-v".to_string();
        v.ui.rename_pq_display = "rename_pq_display-v".to_string();
        v.ui.confirm_remove_address = "confirm_remove_address-v".to_string();
        v.ui.watch_only = !v.ui.watch_only;
        v.ui.show_reset_confirm = !v.ui.show_reset_confirm;
        v.ui.qr_zoom_open = !v.ui.qr_zoom_open;
        v.ui.node_options = vec!["node_options-a".to_string(), "node_options-b".to_string()];
        v.ui.node_index = v.ui.node_index + 76;
        v.ui.node_address_text = "node_address_text-v".to_string();
        v.ui.node_is_core = !v.ui.node_is_core;
        v.ui.node_is_electrum = !v.ui.node_is_electrum;
        v.ui.node_backend_label = "node_backend_label-v".to_string();
        v.ui.node_health_warn = !v.ui.node_health_warn;
        v.ui.reveal_fingerprint = "reveal_fingerprint-v".to_string();
        v.ui.reveal_public_hint = "reveal_public_hint-v".to_string();
        v.ui.reveal_private_format = "reveal_private_format-v".to_string();
        v.ui.pq_show_backup_confirm = !v.ui.pq_show_backup_confirm;
        v.ui.pq_import_fp = "pq_import_fp-v".to_string();
        v.ui.pq_import_source = "pq_import_source-v".to_string();
        v.ui.pq_show_replace_confirm = !v.ui.pq_show_replace_confirm;
        v.ui.pq_show_export_private_confirm = !v.ui.pq_show_export_private_confirm;
        v.ui.coins = fill_coin_item();
        v.ui.coins_summary = "coins_summary-v".to_string();
        v.ui.activity = fill_activity_item();
        v.ui.show_bump_dialog = !v.ui.show_bump_dialog;
        v.ui.bump_ref = "bump_ref-v".to_string();
        v.ui.bump_is_note = !v.ui.bump_is_note;
        v.ui.sweep_dest = "sweep_dest-v".to_string();
        v.ui.sweep_rate = "sweep_rate-v".to_string();
        v.ui.pick_mode = "pick_mode-v".to_string();
        v.ui.sweep_kind = "sweep_kind-v".to_string();
        v.ui.funding_return = next_route(v.ui.funding_return);
        v.ui.compose_return = next_route(v.ui.compose_return);
        v.ui.new_word_count = v.ui.new_word_count + 102;
        v.ui.dice_count = v.ui.dice_count + 103;
        v.ui.dice_hash = "dice_hash-v".to_string();
        v.ui.show_dice_clear_confirm = !v.ui.show_dice_clear_confirm;
        v.ui.return_screen = next_route(v.ui.return_screen);
        v.ui.notebooks = fill_notebook_item();
        v.ui.nb_rename_index = v.ui.nb_rename_index + 108;
        v.ui.senders = fill_sender_item();
        v.ui.focus_back_scope_nonce = v.ui.focus_back_scope_nonce + 110;
        v.ui.nav_back_nonce = v.ui.nav_back_nonce + 111;
        v.modals.ready = !v.modals.ready;
        v.modals.oversize_offer_bump = !v.modals.oversize_offer_bump;
        v.modals.oversize_message = "oversize_message-v".to_string();
        v.modals.fund_rename_input = "fund_rename_input-v".to_string();
        v.modals.scan_progress = v.modals.scan_progress + 109.5;
        v.modals.scan_hint = "scan_hint-v".to_string();
        v.modals.rename_input = "rename_input-v".to_string();
        v.modals.rename_synced = !v.modals.rename_synced;
        v.modals.rename_pq_input = "rename_pq_input-v".to_string();
        v.modals.rename_pq_error = "rename_pq_error-v".to_string();
        v.modals.confirm_remove_name = "confirm_remove_name-v".to_string();
        v.modals.pq_imported_private_value = "pq_imported_private_value-v".into();
        v.modals.bump_kind = "bump_kind-v".to_string();
        v.modals.bump_current = "bump_current-v".to_string();
        v.modals.bump_min = "bump_min-v".to_string();
        v.modals.bump_error = "bump_error-v".to_string();
        v.modals.bump_new_fee = "bump_new_fee-v".to_string();
        v.modals.bump_rate = "bump_rate-v".to_string();
        v.modals.nb_rename_input = "nb_rename_input-v".to_string();
        v.info.info_title = "info_title-v".to_string();
        v.info.info_body = "info_body-v".to_string();
        v.info.info_show_slint = !v.info.info_show_slint;
        v.terms.disclaimer_body = "disclaimer_body-v".to_string();
        v
    }

    #[test]
    fn fresh_window_pulls_as_default_views() {
        i_slint_backend_testing::init_no_event_loop();
        let w = AppWindow::new().expect("AppWindow");
        assert_eq!(pull_all(&w), Views::default());
    }

    #[test]
    fn push_then_pull_round_trips_every_field() {
        i_slint_backend_testing::init_no_event_loop();
        let w = AppWindow::new().expect("AppWindow");
        let v = filled();
        assert_ne!(v, Views::default());
        let mut prev = Views::default();
        push(&w, &mut prev, &v);
        assert_eq!(pull_all(&w), v);
        // `push` records everything it wrote, so no field is left stale.
        assert_eq!(prev, v);
        // Pushing the same state again is a no-op; pushing back restores defaults.
        push(&w, &mut prev, &v);
        let mut same = v.clone();
        push(&w, &mut same, &Views::default());
        assert_eq!(same, Views::default());
        assert_eq!(pull_all(&w), Views::default());
    }

    #[test]
    fn every_field_differs_in_filled_views() {
        // Guards the helper itself: a field `filled()` forgot would make the
        // round-trip test vacuous for it. Compare field by field via Debug of
        // the whole struct against a version with that field reset.
        let v = filled();
        let d = Views::default();
        let dv = format!("{v:#?}");
        let dd = format!("{d:#?}");
        let (a, b): (Vec<&str>, Vec<&str>) = (dv.lines().collect(), dd.lines().collect());
        // Top-level scalar fields appear as `    name: value,` lines at 8 spaces.
        let field =
            |l: &&str| l.starts_with("        ") && !l.starts_with("         ") && l.contains(": ");
        let name = |l: &str| l.trim().split(':').next().unwrap().to_string();
        let same: Vec<String> = a
            .iter()
            .zip(&b)
            .filter(|(x, y)| x == y && field(x))
            .map(|(x, _)| name(x))
            .collect();
        assert!(
            same.is_empty(),
            "fields left at default by filled(): {same:?}"
        );
    }

    #[test]
    fn notes_append_extends_the_retained_model() {
        i_slint_backend_testing::init_no_event_loop();
        let w = AppWindow::new().expect("AppWindow");
        let row = |id: &str| sh::NoteItem {
            id: id.into(),
            ..Default::default()
        };
        let mut a = Views::default();
        a.ui.notes = vec![row("1"), row("2")];
        push(&w, &mut Views::default(), &a);
        let model = w.global::<Ui>().get_notes();
        let ptr = |m: &ModelRc<NoteItem>| {
            m.as_any()
                .downcast_ref::<VecModel<NoteItem>>()
                .map(|p| p as *const _ as usize)
        };
        let before = ptr(&model);
        assert!(before.is_some());
        let mut b = a.clone();
        b.ui.notes.push(row("3"));
        let mut a = a;
        push(&w, &mut a, &b);
        assert_eq!(a, b);
        let after = w.global::<Ui>().get_notes();
        assert_eq!(ptr(&after), before, "append must reuse the same VecModel");
        assert_eq!(after.row_count(), 3);
        let mut c = b.clone();
        c.ui.notes = vec![row("9")];
        let mut b = b;
        push(&w, &mut b, &c);
        assert_eq!(pull_all(&w).ui.notes, c.ui.notes);
        assert_eq!(
            ptr(&w.global::<Ui>().get_notes()),
            before,
            "replace also keeps the VecModel"
        );
    }
}
