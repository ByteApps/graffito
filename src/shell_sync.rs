//! Sync adapter between `graffito-shell`'s plain-Rust view structs and the
//! Slint globals (all 30 of `ui/globals.slint`).
//!
//! * [`pull_all`] reads every non-image property into a [`Views`].
//! * [`pull_inout`] reads only the `in-out` properties (the UI can write
//!   those, so they must be re-read before Rust looks at them).
//! * [`push`] writes only the properties that differ between two [`Views`].
//!
//! QR `image` properties are carried as `QrMatrix` / `SecretQrMatrix` and
//! painted by `crate::qr::matrix_to_image` on push; a pull cannot recover a
//! matrix from pixels, so pulls leave those fields as they are (default in
//! `pull_all`). `Ui.qr-zoom-image` (only assigned inside Slint) and
//! `Modals.camera-frame` (camera pixels) stay Slint-only; see
//! `graffito_shell::IMAGE_PROPS_NOT_IN_VIEW`. `out` properties (computed in
//! Slint) and `Compose.pq-status-chip` (a binding Rust never sets) are not
//! mirrored.
//!
//! The per-field code below is deliberately flat and repetitive: a new Slint
//! property is one line in each of `pull_all`, (`pull_inout`, `copy_inout`
//! when `in-out`) and `push`, plus the field in `graffito-shell`'s view. The
//! round-trip test fails if one is missed.

use crate::qr::matrix_to_image;
use crate::{
    AccountItem, AccountPicker, Activity, ActivityItem, AppWindow, BackupWords, Change, CoinItem,
    Coins, Compose, Confirm, ContactItem, Dice, ExportPsbt,
    FundingWalletRow, FundingWalletScreen, Home, ImportKey, Info,
    Modals, NbPickRow, Note, NoteItem, NotebookItem, Notebooks, Onboarding, PayFrom, PrivateKeys,
    PsbtRow, PublicKeys, QuantumKeys, Quiz, RevealRow, Screen, SenderItem, Settings, SpendCoin,
    SpendingCoinItem, Sweep, Terms, Ui,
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
        // Pages that Slint does not have: nothing leads to them here.
        Route::NbkList | Route::NbkNotebook | Route::NbkAddBitcoin
        | Route::NbkWrite | Route::NbkReview | Route::NbkSent | Route::NbkFaster
        | Route::NbkOwnCard | Route::NbkRecordCard | Route::NbkCardSettings | Route::NbkContacts | Route::NbkAddContact
        | Route::NbkContact | Route::NbkCompare | Route::NbkNotePage | Route::NbkClose | Route::NbkStepReview
        | Route::NbkBitcoin | Route::NbkReceivedSats => Screen::Notebooks,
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
        // The read-path fields (2026-12-13) have no Slint twin.
        ..Default::default()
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
        // The desktop Slint row has no busy state (only the native shells show one).
        busy: false,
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
        // The read-path fields (2026-12-13) have no Slint twin.
        ..Default::default()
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

/// Shell `ImportFeedbackKind` to the Slint pair (kind, detail).
fn import_kind_to_slint(k: &sh::ImportFeedbackKind) -> (&'static str, String) {
    match k {
        sh::ImportFeedbackKind::Empty => ("empty", String::new()),
        sh::ImportFeedbackKind::Valid(l) => ("valid", l.clone()),
        sh::ImportFeedbackKind::Invalid(m) => ("invalid", m.clone()),
        sh::ImportFeedbackKind::Incomplete(m) => ("incomplete", m.clone()),
    }
}

fn import_kind_from_slint(kind: &str, detail: &str) -> sh::ImportFeedbackKind {
    match kind {
        "valid" => sh::ImportFeedbackKind::Valid(detail.to_string()),
        "invalid" => sh::ImportFeedbackKind::Invalid(detail.to_string()),
        "incomplete" => sh::ImportFeedbackKind::Incomplete(detail.to_string()),
        _ => sh::ImportFeedbackKind::Empty,
    }
}

fn qr_to_image(m: &sh::QrMatrix) -> slint::Image {
    matrix_to_image(m)
}

fn secret_qr_to_image(m: &sh::SecretQrMatrix) -> slint::Image {
    matrix_to_image(m.as_matrix())
}

fn nb_pick_row_from_slint(i: NbPickRow) -> sh::NbPickRow {
    sh::NbPickRow { index: i.index, name: i.name.to_string(), addr: i.addr.to_string() }
}

fn nb_pick_row_to_slint(i: &sh::NbPickRow) -> NbPickRow {
    NbPickRow { index: i.index, name: i.name.as_str().into(), addr: i.addr.as_str().into() }
}

fn account_item_from_slint(i: AccountItem) -> sh::AccountItem {
    sh::AccountItem {
        index: i.index,
        address: i.address.to_string(),
        active: i.active,
        pill: i.pill.to_string(),
        balance: i.balance.to_string(),
    }
}

fn account_item_to_slint(i: &sh::AccountItem) -> AccountItem {
    AccountItem {
        index: i.index,
        address: i.address.as_str().into(),
        active: i.active,
        pill: i.pill.as_str().into(),
        balance: i.balance.as_str().into(),
    }
}

fn spending_coin_item_from_slint(i: SpendingCoinItem) -> sh::SpendingCoinItem {
    sh::SpendingCoinItem {
        address: i.address.to_string(),
        value: i.value.to_string(),
        status: i.status.to_string(),
    }
}

fn spending_coin_item_to_slint(i: &sh::SpendingCoinItem) -> SpendingCoinItem {
    SpendingCoinItem {
        address: i.address.as_str().into(),
        value: i.value.as_str().into(),
        status: i.status.as_str().into(),
    }
}

fn psbt_row_from_slint(i: PsbtRow) -> sh::PsbtRow {
    sh::PsbtRow {
        title: i.title.to_string(),
        subtitle: i.subtitle.to_string(),
        amount: i.amount.to_string(),
        kind: i.kind.to_string(),
        detail: i.detail.to_string(),
        address_full: i.address_full.to_string(),
    }
}

fn psbt_row_to_slint(i: &sh::PsbtRow) -> PsbtRow {
    PsbtRow {
        title: i.title.as_str().into(),
        subtitle: i.subtitle.as_str().into(),
        amount: i.amount.as_str().into(),
        kind: i.kind.as_str().into(),
        detail: i.detail.as_str().into(),
        address_full: i.address_full.as_str().into(),
    }
}

fn reveal_row_to_slint(i: &sh::RevealRow) -> RevealRow {
    RevealRow {
        label: i.label.as_str().into(),
        value: i.value.as_str().into(),
        qr: matrix_to_image(&i.qr),
        expanded: i.expanded,
    }
}

/// Rows read back from Slint carry no matrix (pixels cannot be turned back
/// into modules), so each row keeps the matrix of the previous row at the
/// same index when its label and value are unchanged. `expanded` is the one
/// field Slint itself writes (rows toggle their own flag).
fn reveal_rows_from_slint(m: &ModelRc<RevealRow>, old: &[sh::RevealRow]) -> Vec<sh::RevealRow> {
    m.iter()
        .enumerate()
        .map(|(i, r)| {
            let (label, value) = (r.label.to_string(), r.value.to_string());
            let qr = match old.get(i) {
                Some(o) if o.label == label && o.value == value => o.qr.clone(),
                _ => sh::QrMatrix::default(),
            };
            sh::RevealRow { label, value, qr, expanded: r.expanded }
        })
        .collect()
}

/// Read every property of every global (QR matrices stay at their defaults).
pub(crate) fn pull_all(w: &AppWindow) -> Views {
    let mut v = Views::default();
    {
        let g = w.global::<Ui>();
        v.ui.screen = route_from_screen(g.get_screen());
        v.ui.status = g.get_status().to_string();
        v.ui.status_fee_too_low = g.get_status_fee_too_low();
        v.ui.net_busy = g.get_net_busy();
        v.ui.wallet_scan_busy = g.get_wallet_scan_busy();
        v.ui.fees_pending = g.get_fees_pending();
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
        v.ui.dice_hash = g.get_dice_hash().as_str().into();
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
    {
        let g = w.global::<Settings>();
        v.settings.settings_compose_only = g.get_settings_compose_only();
        v.settings.settings_scroll_y = g.get_settings_scroll_y();
        v.settings.spending_address = g.get_spending_address().to_string();
        v.settings.settings_network = g.get_settings_network().to_string();
        v.settings.settings_identity = g.get_settings_identity().to_string();
        v.settings.key_protection_degraded = g.get_key_protection_degraded();
        v.settings.settings_hierarchical = g.get_settings_hierarchical();
        v.settings.chunk_text = g.get_chunk_text().to_string();
        v.settings.chunk_custom = g.get_chunk_custom();
        v.settings.locktime_mode = g.get_locktime_mode().to_string();
        v.settings.locktime_text = g.get_locktime_text().to_string();
        v.settings.locktime_effective = g.get_locktime_effective().to_string();
        v.settings.node_custom_text = g.get_node_custom_text().to_string();
        v.settings.node_address_dirty = g.get_node_address_dirty();
        v.settings.node_custom_dirty = g.get_node_custom_dirty();
        v.settings.explorer_custom_dirty = g.get_explorer_custom_dirty();
        v.settings.node_core_user = g.get_node_core_user().to_string();
        v.settings.node_core_pass = g.get_node_core_pass().as_str().into();
        v.settings.node_core_save_creds = g.get_node_core_save_creds();
        v.settings.node_health_text = g.get_node_health_text().to_string();
        v.settings.node_health_caveat = g.get_node_health_caveat().to_string();
        v.settings.explorer_options = g.get_explorer_options()
            .iter()
            .map(|s| s.to_string())
            .collect();
        v.settings.explorer_index = g.get_explorer_index();
        v.settings.explorer_custom_text = g.get_explorer_custom_text().to_string();
        v.settings.reveal_can_public = g.get_reveal_can_public();
        v.settings.coins_summary_settings = g.get_coins_summary_settings().to_string();
        v.settings.compose_default_visibility = g.get_compose_default_visibility().to_string();
        v.settings.compose_default_fee_tier = g.get_compose_default_fee_tier().to_string();
        v.settings.compose_default_fee_rate = g.get_compose_default_fee_rate().to_string();
        v.settings.compose_default_gift = g.get_compose_default_gift().to_string();
        v.settings.compose_default_gift_error = g.get_compose_default_gift_error().to_string();
        v.settings.compose_default_payfrom = g.get_compose_default_payfrom().to_string();
        v.settings.compose_default_coins = g.get_compose_default_coins().to_string();
        v.settings.compose_default_pq_mlkem = g.get_compose_default_pq_mlkem().to_string();
    }
    {
        let g = w.global::<BackupWords>();
        v.backup_words.advanced_expanded = g.get_advanced_expanded();
        v.backup_words.entropy_salt = g.get_entropy_salt().as_str().into();
        v.backup_words.seed_from_dice = g.get_seed_from_dice();
    }
    {
        let g = w.global::<ImportKey>();
        v.import_key.import_text = g.get_import_text().as_str().into();
        v.import_key.import_feedback = g.get_import_feedback().to_string();
        v.import_key.import_feedback_ok = g.get_import_feedback_ok();
        v.import_key.import_suggestions = g.get_import_suggestions().as_str().into();
        v.import_key.import_ready = g.get_import_ready();
        v.import_key.import_feedback_kind =
            import_kind_from_slint(g.get_import_feedback_kind().as_str(), g.get_import_feedback_detail().as_str());
        v.import_key.import_notice = g.get_import_notice().to_string();
    }
    {
        let g = w.global::<Quiz>();
        v.quiz.quiz_prompt = g.get_quiz_prompt().to_string();
        v.quiz.quiz_answer = g.get_quiz_answer().as_str().into();
        v.quiz.quiz_positions = g.get_quiz_positions().iter().collect();
        v.quiz.quiz_wrong_positions = g.get_quiz_wrong_positions().iter().collect();
    }
    {
        let g = w.global::<Home>();
        v.home.balance_line = g.get_balance_line().to_string();
        v.home.notebook_title = g.get_notebook_title().to_string();
        v.home.filter_expanded = g.get_filter_expanded();
        v.home.hidden_senders_label = g.get_hidden_senders_label().to_string();
        v.home.notes_total = g.get_notes_total();
        v.home.notes_more = g.get_notes_more();
    }
    {
        let g = w.global::<Note>();
        v.note.note_detail = g.get_note_detail().to_string();
        v.note.note_web_url = g.get_note_web_url().to_string();
        v.note.note_pending = g.get_note_pending();
        v.note.note_txid = g.get_note_txid().to_string();
        v.note.note_reply_address = g.get_note_reply_address().to_string();
        v.note.note_reply_set = g.get_note_reply_set()
            .iter()
            .map(contact_item_from_slint)
            .collect();
        v.note.note_unlock_needs_password = g.get_note_unlock_needs_password();
        v.note.note_unlock_passphrase = g.get_note_unlock_passphrase().as_str().into();
        v.note.note_unlock_busy = g.get_note_unlock_busy();
    }
    {
        let g = w.global::<Compose>();
        v.compose.to_chips = g.get_to_chips()
            .iter()
            .map(contact_item_from_slint)
            .collect();
        v.compose.compose_text = g.get_compose_text().to_string();
        v.compose.compose_private = g.get_compose_private();
        v.compose.rate_text = g.get_rate_text().to_string();
        v.compose.fee_tier = g.get_fee_tier();
        v.compose.cost_line = g.get_cost_line().to_string();
        v.compose.cost_size = g.get_cost_size().to_string();
        v.compose.cost_fee = g.get_cost_fee().to_string();
        v.compose.cost_gift = g.get_cost_gift().to_string();
        v.compose.cost_dust = g.get_cost_dust().to_string();
        v.compose.cost_total_with_gift = g.get_cost_total_with_gift().to_string();
        v.compose.gift_recipient_count = g.get_gift_recipient_count();
        v.compose.compose_sending = g.get_compose_sending();
        v.compose.gift_sats = g.get_gift_sats().to_string();
        v.compose.gift_expanded = g.get_gift_expanded();
        v.compose.compose_locktime_mode = g.get_compose_locktime_mode().to_string();
        v.compose.compose_locktime_height = g.get_compose_locktime_height().to_string();
        v.compose.compose_locktime_effective = g.get_compose_locktime_effective().to_string();
        v.compose.compose_locktime_expanded = g.get_compose_locktime_expanded();
        v.compose.compose_locktime_warn = g.get_compose_locktime_warn().to_string();
        v.compose.pq_expanded = g.get_pq_expanded();
        v.compose.pq_passphrase_enabled = g.get_pq_passphrase_enabled();
        v.compose.pq_passphrase_text = g.get_pq_passphrase_text().as_str().into();
        v.compose.pq_passphrase_verified = g.get_pq_passphrase_verified();
        v.compose.pq_passphrase_strength_line = g.get_pq_passphrase_strength_line().to_string();
        v.compose.pq_passphrase_weak = g.get_pq_passphrase_weak();
        v.compose.pq_mlkem_enabled = g.get_pq_mlkem_enabled();
        v.compose.pq_mlkem_available = g.get_pq_mlkem_available();
        v.compose.pq_mlkem_caption = g.get_pq_mlkem_caption().to_string();
        v.compose.pq_security_label = g.get_pq_security_label().to_string();
        v.compose.pq_pw_cost = g.get_pq_pw_cost().to_string();
        v.compose.pq_pw_cost_caption = g.get_pq_pw_cost_caption().to_string();
        v.compose.pay_from_label = g.get_pay_from_label().to_string();
        v.compose.payfrom_source_label = g.get_payfrom_source_label().to_string();
        v.compose.shortfall_sats = g.get_shortfall_sats().to_string();
        v.compose.oversize_offer_bump = g.get_oversize_offer_bump();
        v.compose.oversize_over_chars = g.get_oversize_over_chars().to_string();
        v.compose.sheet_kind = g.get_sheet_kind().to_string();
        v.compose.card_open = g.get_card_open();
        v.compose.promote_default = g.get_promote_default();
        v.compose.ov_visibility = g.get_ov_visibility();
        v.compose.ov_fee = g.get_ov_fee();
        v.compose.ov_gift = g.get_ov_gift();
        v.compose.ov_payfrom = g.get_ov_payfrom();
        v.compose.ov_change = g.get_ov_change();
        v.compose.ov_passphrase = g.get_ov_passphrase();
        v.compose.ov_quantum = g.get_ov_quantum();
        v.compose.has_overrides = g.get_has_overrides();
        v.compose.pill_visibility = g.get_pill_visibility().to_string();
        v.compose.pill_fee = g.get_pill_fee().to_string();
        v.compose.pill_gift = g.get_pill_gift().to_string();
        v.compose.pill_payfrom = g.get_pill_payfrom().to_string();
        v.compose.pill_passphrase = g.get_pill_passphrase().to_string();
        v.compose.pill_passphrase_on = g.get_pill_passphrase_on();
        v.compose.pill_quantum = g.get_pill_quantum().to_string();
        v.compose.pill_quantum_muted = g.get_pill_quantum_muted();
        v.compose.pill_quantum_tappable = g.get_pill_quantum_tappable();
        v.compose.card_visibility_value = g.get_card_visibility_value().to_string();
        v.compose.card_passphrase_value = g.get_card_passphrase_value().to_string();
        v.compose.card_quantum_value = g.get_card_quantum_value().to_string();
        v.compose.card_quantum_muted = g.get_card_quantum_muted();
        v.compose.card_fee_value = g.get_card_fee_value().to_string();
        v.compose.gift_error = g.get_gift_error().to_string();
        v.compose.gift_valid = g.get_gift_valid();
    }
    {
        let g = w.global::<Change>();
        v.change.change_error = g.get_change_error().to_string();
        v.change.change_default_choice = g.get_change_default_choice().to_string();
        v.change.change_default_reason = g.get_change_default_reason().to_string();
        v.change.change_notebook_line = g.get_change_notebook_line().to_string();
        v.change.change_spending_line = g.get_change_spending_line().to_string();
    }
    {
        let g = w.global::<PayFrom>();
        v.pay_from.coin_strategy = g.get_coin_strategy();
        v.pay_from.spending_summary = g.get_spending_summary().to_string();
        v.pay_from.funding_notebook_balance = g.get_funding_notebook_balance().to_string();
        v.pay_from.nb_expanded = g.get_nb_expanded();
        v.pay_from.sp_expanded = g.get_sp_expanded();
        v.pay_from.nb_panel_coins = g.get_nb_panel_coins()
            .iter()
            .map(spend_coin_from_slint)
            .collect();
        v.pay_from.nb_panel_title = g.get_nb_panel_title().to_string();
        v.pay_from.sp_panel_coins = g.get_sp_panel_coins()
            .iter()
            .map(spend_coin_from_slint)
            .collect();
        v.pay_from.sp_panel_title = g.get_sp_panel_title().to_string();
        v.pay_from.payfrom_required_line = g.get_payfrom_required_line().to_string();
    }
    {
        let g = w.global::<Sweep>();
        v.sweep.funding_summary = g.get_funding_summary().to_string();
        v.sweep.sweep_to_label = g.get_sweep_to_label().to_string();
        v.sweep.sweep_tier = g.get_sweep_tier();
        v.sweep.sweep_rate_text = g.get_sweep_rate_text().to_string();
        v.sweep.sweep_cost_line = g.get_sweep_cost_line().to_string();
        v.sweep.sweep_inputs_title = g.get_sweep_inputs_title().to_string();
        v.sweep.sweep_inputs_expanded = g.get_sweep_inputs_expanded();
        v.sweep.sweep_coins = g.get_sweep_coins()
            .iter()
            .map(spend_coin_from_slint)
            .collect();
        v.sweep.sweep_fund_external = g.get_sweep_fund_external();
        v.sweep.sweep_locktime_mode = g.get_sweep_locktime_mode().to_string();
        v.sweep.sweep_locktime_height = g.get_sweep_locktime_height().to_string();
        v.sweep.sweep_locktime_effective = g.get_sweep_locktime_effective().to_string();
        v.sweep.sweep_locktime_expanded = g.get_sweep_locktime_expanded();
        v.sweep.sweep_locktime_warn = g.get_sweep_locktime_warn().to_string();
        v.sweep.sweep_dest_note = g.get_sweep_dest_note().to_string();
    }
    {
        let g = w.global::<FundingWalletScreen>();
        v.funding_wallet_screen.funding_descriptor = g.get_funding_descriptor().to_string();
        v.funding_wallet_screen.funding_feedback = g.get_funding_feedback().to_string();
        v.funding_wallet_screen.funding_valid = g.get_funding_valid();
    }
    {
        let g = w.global::<ExportPsbt>();
        v.export_psbt.psbt_frame_label = g.get_psbt_frame_label().to_string();
        v.export_psbt.psbt_cost_line = g.get_psbt_cost_line().to_string();
    }
    {
        let g = w.global::<Confirm>();
        v.confirm.confirm_inputs = g.get_confirm_inputs()
            .iter()
            .map(psbt_row_from_slint)
            .collect();
        v.confirm.confirm_outputs = g.get_confirm_outputs()
            .iter()
            .map(psbt_row_from_slint)
            .collect();
        v.confirm.confirm_note = g.get_confirm_note().to_string();
        v.confirm.confirm_fee_line = g.get_confirm_fee_line().to_string();
        v.confirm.confirm_locktime_line = g.get_confirm_locktime_line().to_string();
        v.confirm.confirm_txid = g.get_confirm_txid().to_string();
        v.confirm.confirm_context = g.get_confirm_context().to_string();
        v.confirm.confirm_private = g.get_confirm_private();
        v.confirm.confirm_directed = g.get_confirm_directed();
        v.confirm.confirm_network = g.get_confirm_network().to_string();
        v.confirm.confirm_recipient_name = g.get_confirm_recipient_name().to_string();
        v.confirm.confirm_total_sats = g.get_confirm_total_sats().to_string();
        v.confirm.confirm_note_plaintext = g.get_confirm_note_plaintext().as_str().into();
        v.confirm.confirm_readers = g.get_confirm_readers().to_string();
        v.confirm.wallet_tx_busy = g.get_wallet_tx_busy();
    }
    {
        let g = w.global::<Coins>();
        v.coins.spending_coins_list = g.get_spending_coins_list()
            .iter()
            .map(spending_coin_item_from_slint)
            .collect();
    }
    {
        let g = w.global::<AccountPicker>();
        v.account_picker.accounts = g.get_accounts()
            .iter()
            .map(account_item_from_slint)
            .collect();
        v.account_picker.account_page = g.get_account_page();
        v.account_picker.account_pick_mode = g.get_account_pick_mode().to_string();
        v.account_picker.nb_create_name = g.get_nb_create_name().to_string();
        v.account_picker.accounts_can_load_more = g.get_accounts_can_load_more();
        v.account_picker.accounts_loading = g.get_accounts_loading();
    }
    {
        let g = w.global::<PublicKeys>();
        v.public_keys.reveal_public_rows = reveal_rows_from_slint(&g.get_reveal_public_rows(), &[]);
    }
    {
        let g = w.global::<PrivateKeys>();
        v.private_keys.reveal_has_recovery = g.get_reveal_has_recovery();
        v.private_keys.reveal_has_xprv = g.get_reveal_has_xprv();
        v.private_keys.reveal_has_hex = g.get_reveal_has_hex();
        v.private_keys.reveal_has_wif = g.get_reveal_has_wif();
        v.private_keys.reveal_private_value = g.get_reveal_private_value().as_str().into();
        v.private_keys.reveal_words_col1 = g.get_reveal_words_col1().as_str().into();
        v.private_keys.reveal_words_col2 = g.get_reveal_words_col2().as_str().into();
        v.private_keys.reveal_word_list = g.get_reveal_word_list()
            .iter()
            .map(|s| s.to_string())
            .collect();
        v.private_keys.reveal_show_seedqr = g.get_reveal_show_seedqr();
        v.private_keys.reveal_nb_rows = g.get_reveal_nb_rows()
            .iter()
            .map(nb_pick_row_from_slint)
            .collect();
        v.private_keys.reveal_nb_index = g.get_reveal_nb_index();
    }
    {
        let g = w.global::<QuantumKeys>();
        v.quantum_keys.pq_key_level = g.get_pq_key_level().to_string();
        v.quantum_keys.pq_key_fingerprint = g.get_pq_key_fingerprint().to_string();
        v.quantum_keys.pq_desc_512 = g.get_pq_desc_512().to_string();
        v.quantum_keys.pq_desc_768 = g.get_pq_desc_768().to_string();
        v.quantum_keys.pq_desc_1024 = g.get_pq_desc_1024().to_string();
        v.quantum_keys.pq_import_text = g.get_pq_import_text().as_str().into();
        v.quantum_keys.pq_import_error = g.get_pq_import_error().to_string();
        v.quantum_keys.pq_gen_extra = g.get_pq_gen_extra().as_str().into();
    }
    {
        let g = w.global::<Activity>();
        v.activity.activity_summary = g.get_activity_summary().to_string();
    }
    {
        let g = w.global::<Onboarding>();
        v.onboarding.saved_key_present = g.get_saved_key_present();
        v.onboarding.key_lost = g.get_key_lost();
        v.onboarding.key_lost_title = g.get_key_lost_title().to_string();
        v.onboarding.key_lost_body = g.get_key_lost_body().to_string();
        v.onboarding.key_lost_replace_warning = g.get_key_lost_replace_warning().to_string();
        v.onboarding.create_replaces_saved = g.get_create_replaces_saved();
        v.onboarding.create_replace_title = g.get_create_replace_title().to_string();
        v.onboarding.create_replace_warning = g.get_create_replace_warning().to_string();
        v.onboarding.create_guard_pending = g.get_create_guard_pending();
        v.onboarding.pending_create_words = g.get_pending_create_words();
    }
    {
        let g = w.global::<Dice>();
        v.dice.dice_needed = g.get_dice_needed();
        v.dice.dice_hash2 = g.get_dice_hash2().as_str().into();
        v.dice.dice_ready = g.get_dice_ready();
        v.dice.dice_warning = g.get_dice_warning().to_string();
    }
    {
        let g = w.global::<Notebooks>();
        v.notebooks.archived_notebooks = g.get_archived_notebooks()
            .iter()
            .map(notebook_item_from_slint)
            .collect();
        v.notebooks.show_archived = g.get_show_archived();
        v.notebooks.archived_toggle_label = g.get_archived_toggle_label().to_string();
        v.notebooks.can_create_notebook = g.get_can_create_notebook();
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
    {
        let g = w.global::<Settings>();
        v.settings.settings_compose_only = g.get_settings_compose_only();
        v.settings.settings_scroll_y = g.get_settings_scroll_y();
        v.settings.chunk_text = g.get_chunk_text().to_string();
        v.settings.chunk_custom = g.get_chunk_custom();
        v.settings.locktime_mode = g.get_locktime_mode().to_string();
        v.settings.locktime_text = g.get_locktime_text().to_string();
        v.settings.locktime_effective = g.get_locktime_effective().to_string();
        v.settings.node_custom_text = g.get_node_custom_text().to_string();
        v.settings.node_address_dirty = g.get_node_address_dirty();
        v.settings.node_custom_dirty = g.get_node_custom_dirty();
        v.settings.explorer_custom_dirty = g.get_explorer_custom_dirty();
        v.settings.node_core_user = g.get_node_core_user().to_string();
        v.settings.node_core_pass = g.get_node_core_pass().as_str().into();
        v.settings.node_core_save_creds = g.get_node_core_save_creds();
        v.settings.explorer_index = g.get_explorer_index();
        v.settings.explorer_custom_text = g.get_explorer_custom_text().to_string();
        v.settings.compose_default_visibility = g.get_compose_default_visibility().to_string();
        v.settings.compose_default_fee_tier = g.get_compose_default_fee_tier().to_string();
        v.settings.compose_default_fee_rate = g.get_compose_default_fee_rate().to_string();
        v.settings.compose_default_gift = g.get_compose_default_gift().to_string();
        v.settings.compose_default_payfrom = g.get_compose_default_payfrom().to_string();
        v.settings.compose_default_coins = g.get_compose_default_coins().to_string();
        v.settings.compose_default_pq_mlkem = g.get_compose_default_pq_mlkem().to_string();
    }
    {
        let g = w.global::<BackupWords>();
        v.backup_words.advanced_expanded = g.get_advanced_expanded();
        v.backup_words.entropy_salt = g.get_entropy_salt().as_str().into();
        v.backup_words.seed_from_dice = g.get_seed_from_dice();
    }
    {
        let g = w.global::<ImportKey>();
        v.import_key.import_text = g.get_import_text().as_str().into();
    }
    {
        let g = w.global::<Quiz>();
        v.quiz.quiz_answer = g.get_quiz_answer().as_str().into();
    }
    {
        let g = w.global::<Home>();
        v.home.notebook_title = g.get_notebook_title().to_string();
        v.home.filter_expanded = g.get_filter_expanded();
        v.home.hidden_senders_label = g.get_hidden_senders_label().to_string();
    }
    {
        let g = w.global::<Note>();
        v.note.note_unlock_passphrase = g.get_note_unlock_passphrase().as_str().into();
    }
    {
        let g = w.global::<Compose>();
        v.compose.compose_text = g.get_compose_text().to_string();
        v.compose.compose_private = g.get_compose_private();
        v.compose.rate_text = g.get_rate_text().to_string();
        v.compose.fee_tier = g.get_fee_tier();
        v.compose.gift_sats = g.get_gift_sats().to_string();
        v.compose.gift_expanded = g.get_gift_expanded();
        v.compose.compose_locktime_mode = g.get_compose_locktime_mode().to_string();
        v.compose.compose_locktime_height = g.get_compose_locktime_height().to_string();
        v.compose.compose_locktime_expanded = g.get_compose_locktime_expanded();
        v.compose.pq_expanded = g.get_pq_expanded();
        v.compose.pq_passphrase_enabled = g.get_pq_passphrase_enabled();
        v.compose.pq_passphrase_text = g.get_pq_passphrase_text().as_str().into();
        v.compose.pq_mlkem_enabled = g.get_pq_mlkem_enabled();
        v.compose.pq_pw_cost = g.get_pq_pw_cost().to_string();
        v.compose.sheet_kind = g.get_sheet_kind().to_string();
        v.compose.card_open = g.get_card_open();
        v.compose.promote_default = g.get_promote_default();
    }
    {
        let g = w.global::<PayFrom>();
        v.pay_from.coin_strategy = g.get_coin_strategy();
        v.pay_from.nb_expanded = g.get_nb_expanded();
        v.pay_from.sp_expanded = g.get_sp_expanded();
    }
    {
        let g = w.global::<Sweep>();
        v.sweep.sweep_tier = g.get_sweep_tier();
        v.sweep.sweep_rate_text = g.get_sweep_rate_text().to_string();
        v.sweep.sweep_inputs_expanded = g.get_sweep_inputs_expanded();
        v.sweep.sweep_fund_external = g.get_sweep_fund_external();
        v.sweep.sweep_locktime_mode = g.get_sweep_locktime_mode().to_string();
        v.sweep.sweep_locktime_height = g.get_sweep_locktime_height().to_string();
        v.sweep.sweep_locktime_expanded = g.get_sweep_locktime_expanded();
        v.sweep.sweep_dest_note = g.get_sweep_dest_note().to_string();
    }
    {
        let g = w.global::<FundingWalletScreen>();
        v.funding_wallet_screen.funding_descriptor = g.get_funding_descriptor().to_string();
    }
    {
        let g = w.global::<Confirm>();
        v.confirm.wallet_tx_busy = g.get_wallet_tx_busy();
    }
    {
        let g = w.global::<AccountPicker>();
        v.account_picker.account_page = g.get_account_page();
        v.account_picker.account_pick_mode = g.get_account_pick_mode().to_string();
        v.account_picker.nb_create_name = g.get_nb_create_name().to_string();
    }
    {
        let g = w.global::<PublicKeys>();
        v.public_keys.reveal_public_rows = reveal_rows_from_slint(&g.get_reveal_public_rows(), &v.public_keys.reveal_public_rows);
    }
    {
        let g = w.global::<PrivateKeys>();
        v.private_keys.reveal_show_seedqr = g.get_reveal_show_seedqr();
        v.private_keys.reveal_nb_index = g.get_reveal_nb_index();
    }
    {
        let g = w.global::<QuantumKeys>();
        v.quantum_keys.pq_import_text = g.get_pq_import_text().as_str().into();
        v.quantum_keys.pq_gen_extra = g.get_pq_gen_extra().as_str().into();
    }
    {
        let g = w.global::<Notebooks>();
        v.notebooks.archived_notebooks = g.get_archived_notebooks()
            .iter()
            .map(notebook_item_from_slint)
            .collect();
        v.notebooks.show_archived = g.get_show_archived();
        v.notebooks.archived_toggle_label = g.get_archived_toggle_label().to_string();
        v.notebooks.can_create_notebook = g.get_can_create_notebook();
    }
}

/// Copy the `in-out` fields of `src` into `dst` (same field set as
/// [`pull_inout`]).
pub(crate) fn copy_inout(src: &Views, dst: &mut Views) {
    dst.ui.screen = src.ui.screen.clone();
    dst.ui.status = src.ui.status.clone();
    dst.ui.net_busy = src.ui.net_busy.clone();
    dst.ui.wallet_scan_busy = src.ui.wallet_scan_busy.clone();
    dst.ui.fees_pending = src.ui.fees_pending.clone();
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
    dst.settings.settings_compose_only = src.settings.settings_compose_only.clone();
    dst.settings.settings_scroll_y = src.settings.settings_scroll_y.clone();
    dst.settings.chunk_text = src.settings.chunk_text.clone();
    dst.settings.chunk_custom = src.settings.chunk_custom.clone();
    dst.settings.locktime_mode = src.settings.locktime_mode.clone();
    dst.settings.locktime_text = src.settings.locktime_text.clone();
    dst.settings.locktime_effective = src.settings.locktime_effective.clone();
    dst.settings.node_custom_text = src.settings.node_custom_text.clone();
    dst.settings.node_address_dirty = src.settings.node_address_dirty.clone();
    dst.settings.node_custom_dirty = src.settings.node_custom_dirty.clone();
    dst.settings.explorer_custom_dirty = src.settings.explorer_custom_dirty.clone();
    dst.settings.node_core_user = src.settings.node_core_user.clone();
    dst.settings.node_core_pass = src.settings.node_core_pass.clone();
    dst.settings.node_core_save_creds = src.settings.node_core_save_creds.clone();
    dst.settings.explorer_index = src.settings.explorer_index.clone();
    dst.settings.explorer_custom_text = src.settings.explorer_custom_text.clone();
    dst.settings.compose_default_visibility = src.settings.compose_default_visibility.clone();
    dst.settings.compose_default_fee_tier = src.settings.compose_default_fee_tier.clone();
    dst.settings.compose_default_fee_rate = src.settings.compose_default_fee_rate.clone();
    dst.settings.compose_default_gift = src.settings.compose_default_gift.clone();
    dst.settings.compose_default_payfrom = src.settings.compose_default_payfrom.clone();
    dst.settings.compose_default_coins = src.settings.compose_default_coins.clone();
    dst.settings.compose_default_pq_mlkem = src.settings.compose_default_pq_mlkem.clone();
    dst.backup_words.advanced_expanded = src.backup_words.advanced_expanded.clone();
    dst.backup_words.entropy_salt = src.backup_words.entropy_salt.clone();
    dst.backup_words.seed_from_dice = src.backup_words.seed_from_dice.clone();
    dst.import_key.import_text = src.import_key.import_text.clone();
    dst.quiz.quiz_answer = src.quiz.quiz_answer.clone();
    dst.home.notebook_title = src.home.notebook_title.clone();
    dst.home.filter_expanded = src.home.filter_expanded.clone();
    dst.home.hidden_senders_label = src.home.hidden_senders_label.clone();
    dst.note.note_unlock_passphrase = src.note.note_unlock_passphrase.clone();
    dst.compose.compose_text = src.compose.compose_text.clone();
    dst.compose.compose_private = src.compose.compose_private.clone();
    dst.compose.rate_text = src.compose.rate_text.clone();
    dst.compose.fee_tier = src.compose.fee_tier.clone();
    dst.compose.gift_sats = src.compose.gift_sats.clone();
    dst.compose.gift_expanded = src.compose.gift_expanded.clone();
    dst.compose.compose_locktime_mode = src.compose.compose_locktime_mode.clone();
    dst.compose.compose_locktime_height = src.compose.compose_locktime_height.clone();
    dst.compose.compose_locktime_expanded = src.compose.compose_locktime_expanded.clone();
    dst.compose.pq_expanded = src.compose.pq_expanded.clone();
    dst.compose.pq_passphrase_enabled = src.compose.pq_passphrase_enabled.clone();
    dst.compose.pq_passphrase_text = src.compose.pq_passphrase_text.clone();
    dst.compose.pq_mlkem_enabled = src.compose.pq_mlkem_enabled.clone();
    dst.compose.pq_pw_cost = src.compose.pq_pw_cost.clone();
    dst.compose.sheet_kind = src.compose.sheet_kind.clone();
    dst.compose.card_open = src.compose.card_open.clone();
    dst.compose.promote_default = src.compose.promote_default.clone();
    dst.pay_from.coin_strategy = src.pay_from.coin_strategy.clone();
    dst.pay_from.nb_expanded = src.pay_from.nb_expanded.clone();
    dst.pay_from.sp_expanded = src.pay_from.sp_expanded.clone();
    dst.sweep.sweep_tier = src.sweep.sweep_tier.clone();
    dst.sweep.sweep_rate_text = src.sweep.sweep_rate_text.clone();
    dst.sweep.sweep_inputs_expanded = src.sweep.sweep_inputs_expanded.clone();
    dst.sweep.sweep_fund_external = src.sweep.sweep_fund_external.clone();
    dst.sweep.sweep_locktime_mode = src.sweep.sweep_locktime_mode.clone();
    dst.sweep.sweep_locktime_height = src.sweep.sweep_locktime_height.clone();
    dst.sweep.sweep_locktime_expanded = src.sweep.sweep_locktime_expanded.clone();
    dst.sweep.sweep_dest_note = src.sweep.sweep_dest_note.clone();
    dst.funding_wallet_screen.funding_descriptor = src.funding_wallet_screen.funding_descriptor.clone();
    dst.confirm.wallet_tx_busy = src.confirm.wallet_tx_busy.clone();
    dst.account_picker.account_page = src.account_picker.account_page.clone();
    dst.account_picker.account_pick_mode = src.account_picker.account_pick_mode.clone();
    dst.account_picker.nb_create_name = src.account_picker.nb_create_name.clone();
    dst.public_keys.reveal_public_rows = src.public_keys.reveal_public_rows.clone();
    dst.private_keys.reveal_show_seedqr = src.private_keys.reveal_show_seedqr.clone();
    dst.private_keys.reveal_nb_index = src.private_keys.reveal_nb_index.clone();
    dst.quantum_keys.pq_import_text = src.quantum_keys.pq_import_text.clone();
    dst.quantum_keys.pq_gen_extra = src.quantum_keys.pq_gen_extra.clone();
    dst.notebooks.archived_notebooks = src.notebooks.archived_notebooks.clone();
    dst.notebooks.show_archived = src.notebooks.show_archived.clone();
    dst.notebooks.archived_toggle_label = src.notebooks.archived_toggle_label.clone();
    dst.notebooks.can_create_notebook = src.notebooks.can_create_notebook.clone();
}

/// `Ui.notes` is backed by one long-lived `VecModel` so a load-more only
/// appends rows (no reset, no flash, the Flickable keeps its scroll
/// position; see `update_home_notes`). When the live model is that
/// `VecModel` and `next` is `prev` plus appended rows, append; when the
/// model is a `VecModel` but the content changed otherwise, `set_vec` on it
/// (the same fallback `update_home_notes` takes); only when there is no
/// `VecModel` behind the property does a fresh one get installed.
/// Two note rows look the same to Slint: the fields `note_item_to_slint`
/// copies. The read-path fields (2026-12-13) are native-only, so a change in
/// them alone must not rebuild the model (that would reset the scroll).
fn note_rows_render_eq(a: &sh::NoteItem, b: &sh::NoteItem) -> bool {
    a.id == b.id
        && a.title == b.title
        && a.meta == b.meta
        && a.badge == b.badge
        && a.web_url == b.web_url
        && a.private == b.private
        && a.locked == b.locked
}

fn notes_render_eq(a: &[sh::NoteItem], b: &[sh::NoteItem]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| note_rows_render_eq(x, y))
}

/// Same for activity rows: the fields `activity_item_to_slint` copies.
fn activity_render_eq(a: &[sh::ActivityItem], b: &[sh::ActivityItem]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.ref_id == y.ref_id
                && x.is_note == y.is_note
                && x.kind == y.kind
                && x.title == y.title
                && x.txid == y.txid
                && x.fee_line == y.fee_line
                && x.status == y.status
                && x.explorer == y.explorer
                && x.pending == y.pending
                && x.replaced == y.replaced
                && x.notebook == y.notebook
                && x.funded == y.funded
                && x.busy == y.busy
                && x.bumpable == y.bumpable
        })
}

fn push_notes(g: &Ui<'_>, prev: &[sh::NoteItem], next: &[sh::NoteItem]) {
    let rows = || next.iter().map(note_item_to_slint);
    let current = g.get_notes();
    if let Some(vm) = current.as_any().downcast_ref::<VecModel<NoteItem>>() {
        if vm.row_count() == prev.len() && next.len() >= prev.len() && notes_render_eq(&next[..prev.len()], prev) {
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
        if prev.ui.fees_pending != next.ui.fees_pending {
            g.set_fees_pending(next.ui.fees_pending);
            prev.ui.fees_pending = next.ui.fees_pending;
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
        if prev.ui.status_fee_too_low != next.ui.status_fee_too_low {
            g.set_status_fee_too_low(next.ui.status_fee_too_low);
            prev.ui.status_fee_too_low = next.ui.status_fee_too_low;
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
        if !notes_render_eq(&prev.ui.notes, &next.ui.notes) {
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
        if !activity_render_eq(&prev.ui.activity, &next.ui.activity) {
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
        if prev.modals.pq_imported_private_qr != next.modals.pq_imported_private_qr {
            g.set_pq_imported_private_qr(secret_qr_to_image(&next.modals.pq_imported_private_qr));
            prev.modals.pq_imported_private_qr = next.modals.pq_imported_private_qr.clone();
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
    {
        let g = w.global::<Settings>();
        if prev.settings.settings_compose_only != next.settings.settings_compose_only {
            g.set_settings_compose_only(next.settings.settings_compose_only);
            prev.settings.settings_compose_only = next.settings.settings_compose_only;
        }
        if prev.settings.settings_scroll_y != next.settings.settings_scroll_y {
            g.set_settings_scroll_y(next.settings.settings_scroll_y);
            prev.settings.settings_scroll_y = next.settings.settings_scroll_y;
        }
        if prev.settings.spending_address != next.settings.spending_address {
            g.set_spending_address(next.settings.spending_address.as_str().into());
            prev.settings.spending_address = next.settings.spending_address.clone();
        }
        if prev.settings.spending_qr != next.settings.spending_qr {
            g.set_spending_qr(qr_to_image(&next.settings.spending_qr));
            prev.settings.spending_qr = next.settings.spending_qr.clone();
        }
        if prev.settings.settings_network != next.settings.settings_network {
            g.set_settings_network(next.settings.settings_network.as_str().into());
            prev.settings.settings_network = next.settings.settings_network.clone();
        }
        if prev.settings.settings_identity != next.settings.settings_identity {
            g.set_settings_identity(next.settings.settings_identity.as_str().into());
            prev.settings.settings_identity = next.settings.settings_identity.clone();
        }
        if prev.settings.key_protection_degraded != next.settings.key_protection_degraded {
            g.set_key_protection_degraded(next.settings.key_protection_degraded);
            prev.settings.key_protection_degraded = next.settings.key_protection_degraded;
        }
        if prev.settings.settings_hierarchical != next.settings.settings_hierarchical {
            g.set_settings_hierarchical(next.settings.settings_hierarchical);
            prev.settings.settings_hierarchical = next.settings.settings_hierarchical;
        }
        if prev.settings.chunk_text != next.settings.chunk_text {
            g.set_chunk_text(next.settings.chunk_text.as_str().into());
            prev.settings.chunk_text = next.settings.chunk_text.clone();
        }
        if prev.settings.chunk_custom != next.settings.chunk_custom {
            g.set_chunk_custom(next.settings.chunk_custom);
            prev.settings.chunk_custom = next.settings.chunk_custom;
        }
        if prev.settings.locktime_mode != next.settings.locktime_mode {
            g.set_locktime_mode(next.settings.locktime_mode.as_str().into());
            prev.settings.locktime_mode = next.settings.locktime_mode.clone();
        }
        if prev.settings.locktime_text != next.settings.locktime_text {
            g.set_locktime_text(next.settings.locktime_text.as_str().into());
            prev.settings.locktime_text = next.settings.locktime_text.clone();
        }
        if prev.settings.locktime_effective != next.settings.locktime_effective {
            g.set_locktime_effective(next.settings.locktime_effective.as_str().into());
            prev.settings.locktime_effective = next.settings.locktime_effective.clone();
        }
        if prev.settings.node_custom_text != next.settings.node_custom_text {
            g.set_node_custom_text(next.settings.node_custom_text.as_str().into());
            prev.settings.node_custom_text = next.settings.node_custom_text.clone();
        }
        if prev.settings.node_address_dirty != next.settings.node_address_dirty {
            g.set_node_address_dirty(next.settings.node_address_dirty);
            prev.settings.node_address_dirty = next.settings.node_address_dirty;
        }
        if prev.settings.node_custom_dirty != next.settings.node_custom_dirty {
            g.set_node_custom_dirty(next.settings.node_custom_dirty);
            prev.settings.node_custom_dirty = next.settings.node_custom_dirty;
        }
        if prev.settings.explorer_custom_dirty != next.settings.explorer_custom_dirty {
            g.set_explorer_custom_dirty(next.settings.explorer_custom_dirty);
            prev.settings.explorer_custom_dirty = next.settings.explorer_custom_dirty;
        }
        if prev.settings.node_core_user != next.settings.node_core_user {
            g.set_node_core_user(next.settings.node_core_user.as_str().into());
            prev.settings.node_core_user = next.settings.node_core_user.clone();
        }
        if prev.settings.node_core_pass != next.settings.node_core_pass {
            g.set_node_core_pass(next.settings.node_core_pass.as_str().into());
            prev.settings.node_core_pass = next.settings.node_core_pass.clone();
        }
        if prev.settings.node_core_save_creds != next.settings.node_core_save_creds {
            g.set_node_core_save_creds(next.settings.node_core_save_creds);
            prev.settings.node_core_save_creds = next.settings.node_core_save_creds;
        }
        if prev.settings.node_health_text != next.settings.node_health_text {
            g.set_node_health_text(next.settings.node_health_text.as_str().into());
            prev.settings.node_health_text = next.settings.node_health_text.clone();
        }
        if prev.settings.node_health_caveat != next.settings.node_health_caveat {
            g.set_node_health_caveat(next.settings.node_health_caveat.as_str().into());
            prev.settings.node_health_caveat = next.settings.node_health_caveat.clone();
        }
        if prev.settings.explorer_options != next.settings.explorer_options {
            g.set_explorer_options(model_of(
                next.settings.explorer_options
                    .iter()
                    .map(|s| SharedString::from(s.as_str())),
            ));
            prev.settings.explorer_options = next.settings.explorer_options.clone();
        }
        if prev.settings.explorer_index != next.settings.explorer_index {
            g.set_explorer_index(next.settings.explorer_index);
            prev.settings.explorer_index = next.settings.explorer_index;
        }
        if prev.settings.explorer_custom_text != next.settings.explorer_custom_text {
            g.set_explorer_custom_text(next.settings.explorer_custom_text.as_str().into());
            prev.settings.explorer_custom_text = next.settings.explorer_custom_text.clone();
        }
        if prev.settings.reveal_can_public != next.settings.reveal_can_public {
            g.set_reveal_can_public(next.settings.reveal_can_public);
            prev.settings.reveal_can_public = next.settings.reveal_can_public;
        }
        if prev.settings.coins_summary_settings != next.settings.coins_summary_settings {
            g.set_coins_summary_settings(next.settings.coins_summary_settings.as_str().into());
            prev.settings.coins_summary_settings = next.settings.coins_summary_settings.clone();
        }
        if prev.settings.compose_default_visibility != next.settings.compose_default_visibility {
            g.set_compose_default_visibility(next.settings.compose_default_visibility.as_str().into());
            prev.settings.compose_default_visibility = next.settings.compose_default_visibility.clone();
        }
        if prev.settings.compose_default_fee_tier != next.settings.compose_default_fee_tier {
            g.set_compose_default_fee_tier(next.settings.compose_default_fee_tier.as_str().into());
            prev.settings.compose_default_fee_tier = next.settings.compose_default_fee_tier.clone();
        }
        if prev.settings.compose_default_fee_rate != next.settings.compose_default_fee_rate {
            g.set_compose_default_fee_rate(next.settings.compose_default_fee_rate.as_str().into());
            prev.settings.compose_default_fee_rate = next.settings.compose_default_fee_rate.clone();
        }
        if prev.settings.compose_default_gift != next.settings.compose_default_gift {
            g.set_compose_default_gift(next.settings.compose_default_gift.as_str().into());
            prev.settings.compose_default_gift = next.settings.compose_default_gift.clone();
        }
        if prev.settings.compose_default_gift_error != next.settings.compose_default_gift_error {
            g.set_compose_default_gift_error(next.settings.compose_default_gift_error.as_str().into());
            prev.settings.compose_default_gift_error = next.settings.compose_default_gift_error.clone();
        }
        if prev.settings.compose_default_payfrom != next.settings.compose_default_payfrom {
            g.set_compose_default_payfrom(next.settings.compose_default_payfrom.as_str().into());
            prev.settings.compose_default_payfrom = next.settings.compose_default_payfrom.clone();
        }
        if prev.settings.compose_default_coins != next.settings.compose_default_coins {
            g.set_compose_default_coins(next.settings.compose_default_coins.as_str().into());
            prev.settings.compose_default_coins = next.settings.compose_default_coins.clone();
        }
        if prev.settings.compose_default_pq_mlkem != next.settings.compose_default_pq_mlkem {
            g.set_compose_default_pq_mlkem(next.settings.compose_default_pq_mlkem.as_str().into());
            prev.settings.compose_default_pq_mlkem = next.settings.compose_default_pq_mlkem.clone();
        }
    }
    {
        let g = w.global::<BackupWords>();
        if prev.backup_words.advanced_expanded != next.backup_words.advanced_expanded {
            g.set_advanced_expanded(next.backup_words.advanced_expanded);
            prev.backup_words.advanced_expanded = next.backup_words.advanced_expanded;
        }
        if prev.backup_words.entropy_salt != next.backup_words.entropy_salt {
            g.set_entropy_salt(next.backup_words.entropy_salt.as_str().into());
            prev.backup_words.entropy_salt = next.backup_words.entropy_salt.clone();
        }
        if prev.backup_words.seed_from_dice != next.backup_words.seed_from_dice {
            g.set_seed_from_dice(next.backup_words.seed_from_dice);
            prev.backup_words.seed_from_dice = next.backup_words.seed_from_dice;
        }
    }
    {
        let g = w.global::<ImportKey>();
        if prev.import_key.import_text != next.import_key.import_text {
            g.set_import_text(next.import_key.import_text.as_str().into());
            prev.import_key.import_text = next.import_key.import_text.clone();
        }
        if prev.import_key.import_feedback != next.import_key.import_feedback {
            g.set_import_feedback(next.import_key.import_feedback.as_str().into());
            prev.import_key.import_feedback = next.import_key.import_feedback.clone();
        }
        if prev.import_key.import_feedback_ok != next.import_key.import_feedback_ok {
            g.set_import_feedback_ok(next.import_key.import_feedback_ok);
            prev.import_key.import_feedback_ok = next.import_key.import_feedback_ok;
        }
        if prev.import_key.import_suggestions != next.import_key.import_suggestions {
            g.set_import_suggestions(next.import_key.import_suggestions.as_str().into());
            prev.import_key.import_suggestions = next.import_key.import_suggestions.clone();
        }
        if prev.import_key.import_ready != next.import_key.import_ready {
            g.set_import_ready(next.import_key.import_ready);
            prev.import_key.import_ready = next.import_key.import_ready;
        }
        if prev.import_key.import_notice != next.import_key.import_notice {
            g.set_import_notice(next.import_key.import_notice.as_str().into());
            prev.import_key.import_notice = next.import_key.import_notice.clone();
        }
        if prev.import_key.import_feedback_kind != next.import_key.import_feedback_kind {
            let (k, d) = import_kind_to_slint(&next.import_key.import_feedback_kind);
            g.set_import_feedback_kind(k.into());
            g.set_import_feedback_detail(d.into());
            prev.import_key.import_feedback_kind = next.import_key.import_feedback_kind.clone();
        }
    }
    {
        let g = w.global::<Quiz>();
        if prev.quiz.quiz_prompt != next.quiz.quiz_prompt {
            g.set_quiz_prompt(next.quiz.quiz_prompt.as_str().into());
            prev.quiz.quiz_prompt = next.quiz.quiz_prompt.clone();
        }
        if prev.quiz.quiz_answer != next.quiz.quiz_answer {
            g.set_quiz_answer(next.quiz.quiz_answer.as_str().into());
            prev.quiz.quiz_answer = next.quiz.quiz_answer.clone();
        }
        if prev.quiz.quiz_positions != next.quiz.quiz_positions {
            g.set_quiz_positions(model_of(next.quiz.quiz_positions.iter().copied()));
            prev.quiz.quiz_positions = next.quiz.quiz_positions.clone();
        }
        if prev.quiz.quiz_wrong_positions != next.quiz.quiz_wrong_positions {
            g.set_quiz_wrong_positions(model_of(next.quiz.quiz_wrong_positions.iter().copied()));
            prev.quiz.quiz_wrong_positions = next.quiz.quiz_wrong_positions.clone();
        }
    }
    {
        let g = w.global::<Home>();
        if prev.home.address_qr != next.home.address_qr {
            g.set_address_qr(qr_to_image(&next.home.address_qr));
            prev.home.address_qr = next.home.address_qr.clone();
        }
        if prev.home.balance_line != next.home.balance_line {
            g.set_balance_line(next.home.balance_line.as_str().into());
            prev.home.balance_line = next.home.balance_line.clone();
        }
        if prev.home.notebook_title != next.home.notebook_title {
            g.set_notebook_title(next.home.notebook_title.as_str().into());
            prev.home.notebook_title = next.home.notebook_title.clone();
        }
        if prev.home.filter_expanded != next.home.filter_expanded {
            g.set_filter_expanded(next.home.filter_expanded);
            prev.home.filter_expanded = next.home.filter_expanded;
        }
        if prev.home.hidden_senders_label != next.home.hidden_senders_label {
            g.set_hidden_senders_label(next.home.hidden_senders_label.as_str().into());
            prev.home.hidden_senders_label = next.home.hidden_senders_label.clone();
        }
        if prev.home.notes_total != next.home.notes_total {
            g.set_notes_total(next.home.notes_total);
            prev.home.notes_total = next.home.notes_total;
        }
        if prev.home.notes_more != next.home.notes_more {
            g.set_notes_more(next.home.notes_more);
            prev.home.notes_more = next.home.notes_more;
        }
    }
    {
        let g = w.global::<Note>();
        if prev.note.note_detail != next.note.note_detail {
            g.set_note_detail(next.note.note_detail.as_str().into());
            prev.note.note_detail = next.note.note_detail.clone();
        }
        if prev.note.note_web_url != next.note.note_web_url {
            g.set_note_web_url(next.note.note_web_url.as_str().into());
            prev.note.note_web_url = next.note.note_web_url.clone();
        }
        if prev.note.note_pending != next.note.note_pending {
            g.set_note_pending(next.note.note_pending);
            prev.note.note_pending = next.note.note_pending;
        }
        if prev.note.note_txid != next.note.note_txid {
            g.set_note_txid(next.note.note_txid.as_str().into());
            prev.note.note_txid = next.note.note_txid.clone();
        }
        if prev.note.note_reply_address != next.note.note_reply_address {
            g.set_note_reply_address(next.note.note_reply_address.as_str().into());
            prev.note.note_reply_address = next.note.note_reply_address.clone();
        }
        if prev.note.note_reply_set != next.note.note_reply_set {
            g.set_note_reply_set(model_of(next.note.note_reply_set.iter().map(contact_item_to_slint)));
            prev.note.note_reply_set = next.note.note_reply_set.clone();
        }
        if prev.note.note_unlock_needs_password != next.note.note_unlock_needs_password {
            g.set_note_unlock_needs_password(next.note.note_unlock_needs_password);
            prev.note.note_unlock_needs_password = next.note.note_unlock_needs_password;
        }
        if prev.note.note_unlock_passphrase != next.note.note_unlock_passphrase {
            g.set_note_unlock_passphrase(next.note.note_unlock_passphrase.as_str().into());
            prev.note.note_unlock_passphrase = next.note.note_unlock_passphrase.clone();
        }
        if prev.note.note_unlock_busy != next.note.note_unlock_busy {
            g.set_note_unlock_busy(next.note.note_unlock_busy);
            prev.note.note_unlock_busy = next.note.note_unlock_busy;
        }
    }
    {
        let g = w.global::<Compose>();
        if prev.compose.to_chips != next.compose.to_chips {
            g.set_to_chips(model_of(next.compose.to_chips.iter().map(contact_item_to_slint)));
            prev.compose.to_chips = next.compose.to_chips.clone();
        }
        if prev.compose.compose_text != next.compose.compose_text {
            g.set_compose_text(next.compose.compose_text.as_str().into());
            prev.compose.compose_text = next.compose.compose_text.clone();
        }
        if prev.compose.compose_private != next.compose.compose_private {
            g.set_compose_private(next.compose.compose_private);
            prev.compose.compose_private = next.compose.compose_private;
        }
        if prev.compose.rate_text != next.compose.rate_text {
            g.set_rate_text(next.compose.rate_text.as_str().into());
            prev.compose.rate_text = next.compose.rate_text.clone();
        }
        if prev.compose.fee_tier != next.compose.fee_tier {
            g.set_fee_tier(next.compose.fee_tier);
            prev.compose.fee_tier = next.compose.fee_tier;
        }
        if prev.compose.cost_line != next.compose.cost_line {
            g.set_cost_line(next.compose.cost_line.as_str().into());
            prev.compose.cost_line = next.compose.cost_line.clone();
        }
        if prev.compose.cost_size != next.compose.cost_size {
            g.set_cost_size(next.compose.cost_size.as_str().into());
            prev.compose.cost_size = next.compose.cost_size.clone();
        }
        if prev.compose.cost_fee != next.compose.cost_fee {
            g.set_cost_fee(next.compose.cost_fee.as_str().into());
            prev.compose.cost_fee = next.compose.cost_fee.clone();
        }
        if prev.compose.cost_gift != next.compose.cost_gift {
            g.set_cost_gift(next.compose.cost_gift.as_str().into());
            prev.compose.cost_gift = next.compose.cost_gift.clone();
        }
        if prev.compose.cost_total_with_gift != next.compose.cost_total_with_gift {
            g.set_cost_total_with_gift(next.compose.cost_total_with_gift.as_str().into());
            prev.compose.cost_total_with_gift = next.compose.cost_total_with_gift.clone();
        }
        if prev.compose.gift_recipient_count != next.compose.gift_recipient_count {
            g.set_gift_recipient_count(next.compose.gift_recipient_count);
            prev.compose.gift_recipient_count = next.compose.gift_recipient_count;
        }
        if prev.compose.cost_dust != next.compose.cost_dust {
            g.set_cost_dust(next.compose.cost_dust.as_str().into());
            prev.compose.cost_dust = next.compose.cost_dust.clone();
        }
        if prev.compose.compose_sending != next.compose.compose_sending {
            g.set_compose_sending(next.compose.compose_sending);
            prev.compose.compose_sending = next.compose.compose_sending;
        }
        if prev.compose.gift_sats != next.compose.gift_sats {
            g.set_gift_sats(next.compose.gift_sats.as_str().into());
            prev.compose.gift_sats = next.compose.gift_sats.clone();
        }
        if prev.compose.gift_expanded != next.compose.gift_expanded {
            g.set_gift_expanded(next.compose.gift_expanded);
            prev.compose.gift_expanded = next.compose.gift_expanded;
        }
        if prev.compose.compose_locktime_mode != next.compose.compose_locktime_mode {
            g.set_compose_locktime_mode(next.compose.compose_locktime_mode.as_str().into());
            prev.compose.compose_locktime_mode = next.compose.compose_locktime_mode.clone();
        }
        if prev.compose.compose_locktime_height != next.compose.compose_locktime_height {
            g.set_compose_locktime_height(next.compose.compose_locktime_height.as_str().into());
            prev.compose.compose_locktime_height = next.compose.compose_locktime_height.clone();
        }
        if prev.compose.compose_locktime_effective != next.compose.compose_locktime_effective {
            g.set_compose_locktime_effective(next.compose.compose_locktime_effective.as_str().into());
            prev.compose.compose_locktime_effective = next.compose.compose_locktime_effective.clone();
        }
        if prev.compose.compose_locktime_expanded != next.compose.compose_locktime_expanded {
            g.set_compose_locktime_expanded(next.compose.compose_locktime_expanded);
            prev.compose.compose_locktime_expanded = next.compose.compose_locktime_expanded;
        }
        if prev.compose.compose_locktime_warn != next.compose.compose_locktime_warn {
            g.set_compose_locktime_warn(next.compose.compose_locktime_warn.as_str().into());
            prev.compose.compose_locktime_warn = next.compose.compose_locktime_warn.clone();
        }
        if prev.compose.pq_expanded != next.compose.pq_expanded {
            g.set_pq_expanded(next.compose.pq_expanded);
            prev.compose.pq_expanded = next.compose.pq_expanded;
        }
        if prev.compose.pq_passphrase_enabled != next.compose.pq_passphrase_enabled {
            g.set_pq_passphrase_enabled(next.compose.pq_passphrase_enabled);
            prev.compose.pq_passphrase_enabled = next.compose.pq_passphrase_enabled;
        }
        if prev.compose.pq_passphrase_text != next.compose.pq_passphrase_text {
            g.set_pq_passphrase_text(next.compose.pq_passphrase_text.as_str().into());
            prev.compose.pq_passphrase_text = next.compose.pq_passphrase_text.clone();
        }
        if prev.compose.pq_passphrase_verified != next.compose.pq_passphrase_verified {
            g.set_pq_passphrase_verified(next.compose.pq_passphrase_verified);
            prev.compose.pq_passphrase_verified = next.compose.pq_passphrase_verified;
        }
        if prev.compose.pq_passphrase_strength_line != next.compose.pq_passphrase_strength_line {
            g.set_pq_passphrase_strength_line(next.compose.pq_passphrase_strength_line.as_str().into());
            prev.compose.pq_passphrase_strength_line = next.compose.pq_passphrase_strength_line.clone();
        }
        if prev.compose.pq_passphrase_weak != next.compose.pq_passphrase_weak {
            g.set_pq_passphrase_weak(next.compose.pq_passphrase_weak);
            prev.compose.pq_passphrase_weak = next.compose.pq_passphrase_weak;
        }
        if prev.compose.pq_mlkem_enabled != next.compose.pq_mlkem_enabled {
            g.set_pq_mlkem_enabled(next.compose.pq_mlkem_enabled);
            prev.compose.pq_mlkem_enabled = next.compose.pq_mlkem_enabled;
        }
        if prev.compose.pq_mlkem_available != next.compose.pq_mlkem_available {
            g.set_pq_mlkem_available(next.compose.pq_mlkem_available);
            prev.compose.pq_mlkem_available = next.compose.pq_mlkem_available;
        }
        if prev.compose.pq_mlkem_caption != next.compose.pq_mlkem_caption {
            g.set_pq_mlkem_caption(next.compose.pq_mlkem_caption.as_str().into());
            prev.compose.pq_mlkem_caption = next.compose.pq_mlkem_caption.clone();
        }
        if prev.compose.pq_security_label != next.compose.pq_security_label {
            g.set_pq_security_label(next.compose.pq_security_label.as_str().into());
            prev.compose.pq_security_label = next.compose.pq_security_label.clone();
        }
        if prev.compose.pq_pw_cost != next.compose.pq_pw_cost {
            g.set_pq_pw_cost(next.compose.pq_pw_cost.as_str().into());
            prev.compose.pq_pw_cost = next.compose.pq_pw_cost.clone();
        }
        if prev.compose.pq_pw_cost_caption != next.compose.pq_pw_cost_caption {
            g.set_pq_pw_cost_caption(next.compose.pq_pw_cost_caption.as_str().into());
            prev.compose.pq_pw_cost_caption = next.compose.pq_pw_cost_caption.clone();
        }
        if prev.compose.pay_from_label != next.compose.pay_from_label {
            g.set_pay_from_label(next.compose.pay_from_label.as_str().into());
            prev.compose.pay_from_label = next.compose.pay_from_label.clone();
        }
        if prev.compose.payfrom_source_label != next.compose.payfrom_source_label {
            g.set_payfrom_source_label(next.compose.payfrom_source_label.as_str().into());
            prev.compose.payfrom_source_label = next.compose.payfrom_source_label.clone();
        }
        if prev.compose.shortfall_sats != next.compose.shortfall_sats {
            g.set_shortfall_sats(next.compose.shortfall_sats.as_str().into());
            prev.compose.shortfall_sats = next.compose.shortfall_sats.clone();
        }
        if prev.compose.oversize_offer_bump != next.compose.oversize_offer_bump {
            g.set_oversize_offer_bump(next.compose.oversize_offer_bump);
            prev.compose.oversize_offer_bump = next.compose.oversize_offer_bump;
        }
        if prev.compose.oversize_over_chars != next.compose.oversize_over_chars {
            g.set_oversize_over_chars(next.compose.oversize_over_chars.as_str().into());
            prev.compose.oversize_over_chars = next.compose.oversize_over_chars.clone();
        }
        if prev.compose.sheet_kind != next.compose.sheet_kind {
            g.set_sheet_kind(next.compose.sheet_kind.as_str().into());
            prev.compose.sheet_kind = next.compose.sheet_kind.clone();
        }
        if prev.compose.card_open != next.compose.card_open {
            g.set_card_open(next.compose.card_open);
            prev.compose.card_open = next.compose.card_open;
        }
        if prev.compose.promote_default != next.compose.promote_default {
            g.set_promote_default(next.compose.promote_default);
            prev.compose.promote_default = next.compose.promote_default;
        }
        if prev.compose.ov_visibility != next.compose.ov_visibility {
            g.set_ov_visibility(next.compose.ov_visibility);
            prev.compose.ov_visibility = next.compose.ov_visibility;
        }
        if prev.compose.ov_fee != next.compose.ov_fee {
            g.set_ov_fee(next.compose.ov_fee);
            prev.compose.ov_fee = next.compose.ov_fee;
        }
        if prev.compose.ov_gift != next.compose.ov_gift {
            g.set_ov_gift(next.compose.ov_gift);
            prev.compose.ov_gift = next.compose.ov_gift;
        }
        if prev.compose.ov_payfrom != next.compose.ov_payfrom {
            g.set_ov_payfrom(next.compose.ov_payfrom);
            prev.compose.ov_payfrom = next.compose.ov_payfrom;
        }
        if prev.compose.ov_change != next.compose.ov_change {
            g.set_ov_change(next.compose.ov_change);
            prev.compose.ov_change = next.compose.ov_change;
        }
        if prev.compose.ov_passphrase != next.compose.ov_passphrase {
            g.set_ov_passphrase(next.compose.ov_passphrase);
            prev.compose.ov_passphrase = next.compose.ov_passphrase;
        }
        if prev.compose.ov_quantum != next.compose.ov_quantum {
            g.set_ov_quantum(next.compose.ov_quantum);
            prev.compose.ov_quantum = next.compose.ov_quantum;
        }
        if prev.compose.has_overrides != next.compose.has_overrides {
            g.set_has_overrides(next.compose.has_overrides);
            prev.compose.has_overrides = next.compose.has_overrides;
        }
        if prev.compose.pill_visibility != next.compose.pill_visibility {
            g.set_pill_visibility(next.compose.pill_visibility.as_str().into());
            prev.compose.pill_visibility = next.compose.pill_visibility.clone();
        }
        if prev.compose.pill_fee != next.compose.pill_fee {
            g.set_pill_fee(next.compose.pill_fee.as_str().into());
            prev.compose.pill_fee = next.compose.pill_fee.clone();
        }
        if prev.compose.pill_gift != next.compose.pill_gift {
            g.set_pill_gift(next.compose.pill_gift.as_str().into());
            prev.compose.pill_gift = next.compose.pill_gift.clone();
        }
        if prev.compose.pill_payfrom != next.compose.pill_payfrom {
            g.set_pill_payfrom(next.compose.pill_payfrom.as_str().into());
            prev.compose.pill_payfrom = next.compose.pill_payfrom.clone();
        }
        if prev.compose.pill_passphrase != next.compose.pill_passphrase {
            g.set_pill_passphrase(next.compose.pill_passphrase.as_str().into());
            prev.compose.pill_passphrase = next.compose.pill_passphrase.clone();
        }
        if prev.compose.pill_passphrase_on != next.compose.pill_passphrase_on {
            g.set_pill_passphrase_on(next.compose.pill_passphrase_on);
            prev.compose.pill_passphrase_on = next.compose.pill_passphrase_on;
        }
        if prev.compose.pill_quantum != next.compose.pill_quantum {
            g.set_pill_quantum(next.compose.pill_quantum.as_str().into());
            prev.compose.pill_quantum = next.compose.pill_quantum.clone();
        }
        if prev.compose.pill_quantum_muted != next.compose.pill_quantum_muted {
            g.set_pill_quantum_muted(next.compose.pill_quantum_muted);
            prev.compose.pill_quantum_muted = next.compose.pill_quantum_muted;
        }
        if prev.compose.pill_quantum_tappable != next.compose.pill_quantum_tappable {
            g.set_pill_quantum_tappable(next.compose.pill_quantum_tappable);
            prev.compose.pill_quantum_tappable = next.compose.pill_quantum_tappable;
        }
        if prev.compose.card_visibility_value != next.compose.card_visibility_value {
            g.set_card_visibility_value(next.compose.card_visibility_value.as_str().into());
            prev.compose.card_visibility_value = next.compose.card_visibility_value.clone();
        }
        if prev.compose.card_passphrase_value != next.compose.card_passphrase_value {
            g.set_card_passphrase_value(next.compose.card_passphrase_value.as_str().into());
            prev.compose.card_passphrase_value = next.compose.card_passphrase_value.clone();
        }
        if prev.compose.card_quantum_value != next.compose.card_quantum_value {
            g.set_card_quantum_value(next.compose.card_quantum_value.as_str().into());
            prev.compose.card_quantum_value = next.compose.card_quantum_value.clone();
        }
        if prev.compose.card_quantum_muted != next.compose.card_quantum_muted {
            g.set_card_quantum_muted(next.compose.card_quantum_muted);
            prev.compose.card_quantum_muted = next.compose.card_quantum_muted;
        }
        if prev.compose.card_fee_value != next.compose.card_fee_value {
            g.set_card_fee_value(next.compose.card_fee_value.as_str().into());
            prev.compose.card_fee_value = next.compose.card_fee_value.clone();
        }
        if prev.compose.gift_error != next.compose.gift_error {
            g.set_gift_error(next.compose.gift_error.as_str().into());
            prev.compose.gift_error = next.compose.gift_error.clone();
        }
        if prev.compose.gift_valid != next.compose.gift_valid {
            g.set_gift_valid(next.compose.gift_valid);
            prev.compose.gift_valid = next.compose.gift_valid;
        }
    }
    {
        let g = w.global::<Change>();
        if prev.change.change_error != next.change.change_error {
            g.set_change_error(next.change.change_error.as_str().into());
            prev.change.change_error = next.change.change_error.clone();
        }
        if prev.change.change_default_choice != next.change.change_default_choice {
            g.set_change_default_choice(next.change.change_default_choice.as_str().into());
            prev.change.change_default_choice = next.change.change_default_choice.clone();
        }
        if prev.change.change_default_reason != next.change.change_default_reason {
            g.set_change_default_reason(next.change.change_default_reason.as_str().into());
            prev.change.change_default_reason = next.change.change_default_reason.clone();
        }
        if prev.change.change_notebook_line != next.change.change_notebook_line {
            g.set_change_notebook_line(next.change.change_notebook_line.as_str().into());
            prev.change.change_notebook_line = next.change.change_notebook_line.clone();
        }
        if prev.change.change_spending_line != next.change.change_spending_line {
            g.set_change_spending_line(next.change.change_spending_line.as_str().into());
            prev.change.change_spending_line = next.change.change_spending_line.clone();
        }
    }
    {
        let g = w.global::<PayFrom>();
        if prev.pay_from.coin_strategy != next.pay_from.coin_strategy {
            g.set_coin_strategy(next.pay_from.coin_strategy);
            prev.pay_from.coin_strategy = next.pay_from.coin_strategy;
        }
        if prev.pay_from.spending_summary != next.pay_from.spending_summary {
            g.set_spending_summary(next.pay_from.spending_summary.as_str().into());
            prev.pay_from.spending_summary = next.pay_from.spending_summary.clone();
        }
        if prev.pay_from.funding_notebook_balance != next.pay_from.funding_notebook_balance {
            g.set_funding_notebook_balance(next.pay_from.funding_notebook_balance.as_str().into());
            prev.pay_from.funding_notebook_balance = next.pay_from.funding_notebook_balance.clone();
        }
        if prev.pay_from.nb_expanded != next.pay_from.nb_expanded {
            g.set_nb_expanded(next.pay_from.nb_expanded);
            prev.pay_from.nb_expanded = next.pay_from.nb_expanded;
        }
        if prev.pay_from.sp_expanded != next.pay_from.sp_expanded {
            g.set_sp_expanded(next.pay_from.sp_expanded);
            prev.pay_from.sp_expanded = next.pay_from.sp_expanded;
        }
        if prev.pay_from.nb_panel_coins != next.pay_from.nb_panel_coins {
            g.set_nb_panel_coins(model_of(next.pay_from.nb_panel_coins.iter().map(spend_coin_to_slint)));
            prev.pay_from.nb_panel_coins = next.pay_from.nb_panel_coins.clone();
        }
        if prev.pay_from.nb_panel_title != next.pay_from.nb_panel_title {
            g.set_nb_panel_title(next.pay_from.nb_panel_title.as_str().into());
            prev.pay_from.nb_panel_title = next.pay_from.nb_panel_title.clone();
        }
        if prev.pay_from.sp_panel_coins != next.pay_from.sp_panel_coins {
            g.set_sp_panel_coins(model_of(next.pay_from.sp_panel_coins.iter().map(spend_coin_to_slint)));
            prev.pay_from.sp_panel_coins = next.pay_from.sp_panel_coins.clone();
        }
        if prev.pay_from.sp_panel_title != next.pay_from.sp_panel_title {
            g.set_sp_panel_title(next.pay_from.sp_panel_title.as_str().into());
            prev.pay_from.sp_panel_title = next.pay_from.sp_panel_title.clone();
        }
        if prev.pay_from.payfrom_required_line != next.pay_from.payfrom_required_line {
            g.set_payfrom_required_line(next.pay_from.payfrom_required_line.as_str().into());
            prev.pay_from.payfrom_required_line = next.pay_from.payfrom_required_line.clone();
        }
    }
    {
        let g = w.global::<Sweep>();
        if prev.sweep.funding_summary != next.sweep.funding_summary {
            g.set_funding_summary(next.sweep.funding_summary.as_str().into());
            prev.sweep.funding_summary = next.sweep.funding_summary.clone();
        }
        if prev.sweep.sweep_to_label != next.sweep.sweep_to_label {
            g.set_sweep_to_label(next.sweep.sweep_to_label.as_str().into());
            prev.sweep.sweep_to_label = next.sweep.sweep_to_label.clone();
        }
        if prev.sweep.sweep_tier != next.sweep.sweep_tier {
            g.set_sweep_tier(next.sweep.sweep_tier);
            prev.sweep.sweep_tier = next.sweep.sweep_tier;
        }
        if prev.sweep.sweep_rate_text != next.sweep.sweep_rate_text {
            g.set_sweep_rate_text(next.sweep.sweep_rate_text.as_str().into());
            prev.sweep.sweep_rate_text = next.sweep.sweep_rate_text.clone();
        }
        if prev.sweep.sweep_cost_line != next.sweep.sweep_cost_line {
            g.set_sweep_cost_line(next.sweep.sweep_cost_line.as_str().into());
            prev.sweep.sweep_cost_line = next.sweep.sweep_cost_line.clone();
        }
        if prev.sweep.sweep_inputs_title != next.sweep.sweep_inputs_title {
            g.set_sweep_inputs_title(next.sweep.sweep_inputs_title.as_str().into());
            prev.sweep.sweep_inputs_title = next.sweep.sweep_inputs_title.clone();
        }
        if prev.sweep.sweep_inputs_expanded != next.sweep.sweep_inputs_expanded {
            g.set_sweep_inputs_expanded(next.sweep.sweep_inputs_expanded);
            prev.sweep.sweep_inputs_expanded = next.sweep.sweep_inputs_expanded;
        }
        if prev.sweep.sweep_coins != next.sweep.sweep_coins {
            g.set_sweep_coins(model_of(next.sweep.sweep_coins.iter().map(spend_coin_to_slint)));
            prev.sweep.sweep_coins = next.sweep.sweep_coins.clone();
        }
        if prev.sweep.sweep_fund_external != next.sweep.sweep_fund_external {
            g.set_sweep_fund_external(next.sweep.sweep_fund_external);
            prev.sweep.sweep_fund_external = next.sweep.sweep_fund_external;
        }
        if prev.sweep.sweep_locktime_mode != next.sweep.sweep_locktime_mode {
            g.set_sweep_locktime_mode(next.sweep.sweep_locktime_mode.as_str().into());
            prev.sweep.sweep_locktime_mode = next.sweep.sweep_locktime_mode.clone();
        }
        if prev.sweep.sweep_locktime_height != next.sweep.sweep_locktime_height {
            g.set_sweep_locktime_height(next.sweep.sweep_locktime_height.as_str().into());
            prev.sweep.sweep_locktime_height = next.sweep.sweep_locktime_height.clone();
        }
        if prev.sweep.sweep_locktime_effective != next.sweep.sweep_locktime_effective {
            g.set_sweep_locktime_effective(next.sweep.sweep_locktime_effective.as_str().into());
            prev.sweep.sweep_locktime_effective = next.sweep.sweep_locktime_effective.clone();
        }
        if prev.sweep.sweep_locktime_expanded != next.sweep.sweep_locktime_expanded {
            g.set_sweep_locktime_expanded(next.sweep.sweep_locktime_expanded);
            prev.sweep.sweep_locktime_expanded = next.sweep.sweep_locktime_expanded;
        }
        if prev.sweep.sweep_locktime_warn != next.sweep.sweep_locktime_warn {
            g.set_sweep_locktime_warn(next.sweep.sweep_locktime_warn.as_str().into());
            prev.sweep.sweep_locktime_warn = next.sweep.sweep_locktime_warn.clone();
        }
        if prev.sweep.sweep_dest_note != next.sweep.sweep_dest_note {
            g.set_sweep_dest_note(next.sweep.sweep_dest_note.as_str().into());
            prev.sweep.sweep_dest_note = next.sweep.sweep_dest_note.clone();
        }
    }
    {
        let g = w.global::<FundingWalletScreen>();
        if prev.funding_wallet_screen.funding_descriptor != next.funding_wallet_screen.funding_descriptor {
            g.set_funding_descriptor(next.funding_wallet_screen.funding_descriptor.as_str().into());
            prev.funding_wallet_screen.funding_descriptor = next.funding_wallet_screen.funding_descriptor.clone();
        }
        if prev.funding_wallet_screen.funding_feedback != next.funding_wallet_screen.funding_feedback {
            g.set_funding_feedback(next.funding_wallet_screen.funding_feedback.as_str().into());
            prev.funding_wallet_screen.funding_feedback = next.funding_wallet_screen.funding_feedback.clone();
        }
        if prev.funding_wallet_screen.funding_valid != next.funding_wallet_screen.funding_valid {
            g.set_funding_valid(next.funding_wallet_screen.funding_valid);
            prev.funding_wallet_screen.funding_valid = next.funding_wallet_screen.funding_valid;
        }
    }
    {
        let g = w.global::<ExportPsbt>();
        if prev.export_psbt.psbt_qr != next.export_psbt.psbt_qr {
            g.set_psbt_qr(qr_to_image(&next.export_psbt.psbt_qr));
            prev.export_psbt.psbt_qr = next.export_psbt.psbt_qr.clone();
        }
        if prev.export_psbt.psbt_frame_label != next.export_psbt.psbt_frame_label {
            g.set_psbt_frame_label(next.export_psbt.psbt_frame_label.as_str().into());
            prev.export_psbt.psbt_frame_label = next.export_psbt.psbt_frame_label.clone();
        }
        if prev.export_psbt.psbt_cost_line != next.export_psbt.psbt_cost_line {
            g.set_psbt_cost_line(next.export_psbt.psbt_cost_line.as_str().into());
            prev.export_psbt.psbt_cost_line = next.export_psbt.psbt_cost_line.clone();
        }
    }
    {
        let g = w.global::<Confirm>();
        if prev.confirm.confirm_inputs != next.confirm.confirm_inputs {
            g.set_confirm_inputs(model_of(next.confirm.confirm_inputs.iter().map(psbt_row_to_slint)));
            prev.confirm.confirm_inputs = next.confirm.confirm_inputs.clone();
        }
        if prev.confirm.confirm_outputs != next.confirm.confirm_outputs {
            g.set_confirm_outputs(model_of(next.confirm.confirm_outputs.iter().map(psbt_row_to_slint)));
            prev.confirm.confirm_outputs = next.confirm.confirm_outputs.clone();
        }
        if prev.confirm.confirm_note != next.confirm.confirm_note {
            g.set_confirm_note(next.confirm.confirm_note.as_str().into());
            prev.confirm.confirm_note = next.confirm.confirm_note.clone();
        }
        if prev.confirm.confirm_fee_line != next.confirm.confirm_fee_line {
            g.set_confirm_fee_line(next.confirm.confirm_fee_line.as_str().into());
            prev.confirm.confirm_fee_line = next.confirm.confirm_fee_line.clone();
        }
        if prev.confirm.confirm_locktime_line != next.confirm.confirm_locktime_line {
            g.set_confirm_locktime_line(next.confirm.confirm_locktime_line.as_str().into());
            prev.confirm.confirm_locktime_line = next.confirm.confirm_locktime_line.clone();
        }
        if prev.confirm.confirm_txid != next.confirm.confirm_txid {
            g.set_confirm_txid(next.confirm.confirm_txid.as_str().into());
            prev.confirm.confirm_txid = next.confirm.confirm_txid.clone();
        }
        if prev.confirm.confirm_context != next.confirm.confirm_context {
            g.set_confirm_context(next.confirm.confirm_context.as_str().into());
            prev.confirm.confirm_context = next.confirm.confirm_context.clone();
        }
        if prev.confirm.confirm_private != next.confirm.confirm_private {
            g.set_confirm_private(next.confirm.confirm_private);
            prev.confirm.confirm_private = next.confirm.confirm_private;
        }
        if prev.confirm.confirm_directed != next.confirm.confirm_directed {
            g.set_confirm_directed(next.confirm.confirm_directed);
            prev.confirm.confirm_directed = next.confirm.confirm_directed;
        }
        if prev.confirm.confirm_network != next.confirm.confirm_network {
            g.set_confirm_network(next.confirm.confirm_network.as_str().into());
            prev.confirm.confirm_network = next.confirm.confirm_network.clone();
        }
        if prev.confirm.confirm_recipient_name != next.confirm.confirm_recipient_name {
            g.set_confirm_recipient_name(next.confirm.confirm_recipient_name.as_str().into());
            prev.confirm.confirm_recipient_name = next.confirm.confirm_recipient_name.clone();
        }
        if prev.confirm.confirm_total_sats != next.confirm.confirm_total_sats {
            g.set_confirm_total_sats(next.confirm.confirm_total_sats.as_str().into());
            prev.confirm.confirm_total_sats = next.confirm.confirm_total_sats.clone();
        }
        if prev.confirm.confirm_note_plaintext != next.confirm.confirm_note_plaintext {
            g.set_confirm_note_plaintext(next.confirm.confirm_note_plaintext.as_str().into());
            prev.confirm.confirm_note_plaintext = next.confirm.confirm_note_plaintext.clone();
        }
        if prev.confirm.confirm_readers != next.confirm.confirm_readers {
            g.set_confirm_readers(next.confirm.confirm_readers.as_str().into());
            prev.confirm.confirm_readers = next.confirm.confirm_readers.clone();
        }
        if prev.confirm.wallet_tx_busy != next.confirm.wallet_tx_busy {
            g.set_wallet_tx_busy(next.confirm.wallet_tx_busy);
            prev.confirm.wallet_tx_busy = next.confirm.wallet_tx_busy;
        }
    }
    {
        let g = w.global::<Coins>();
        if prev.coins.spending_coins_list != next.coins.spending_coins_list {
            g.set_spending_coins_list(model_of(next.coins.spending_coins_list.iter().map(spending_coin_item_to_slint)));
            prev.coins.spending_coins_list = next.coins.spending_coins_list.clone();
        }
    }
    {
        let g = w.global::<AccountPicker>();
        if prev.account_picker.accounts != next.account_picker.accounts {
            g.set_accounts(model_of(next.account_picker.accounts.iter().map(account_item_to_slint)));
            prev.account_picker.accounts = next.account_picker.accounts.clone();
        }
        if prev.account_picker.account_page != next.account_picker.account_page {
            g.set_account_page(next.account_picker.account_page);
            prev.account_picker.account_page = next.account_picker.account_page;
        }
        if prev.account_picker.account_pick_mode != next.account_picker.account_pick_mode {
            g.set_account_pick_mode(next.account_picker.account_pick_mode.as_str().into());
            prev.account_picker.account_pick_mode = next.account_picker.account_pick_mode.clone();
        }
        if prev.account_picker.nb_create_name != next.account_picker.nb_create_name {
            g.set_nb_create_name(next.account_picker.nb_create_name.as_str().into());
            prev.account_picker.nb_create_name = next.account_picker.nb_create_name.clone();
        }
        if prev.account_picker.accounts_can_load_more != next.account_picker.accounts_can_load_more {
            g.set_accounts_can_load_more(next.account_picker.accounts_can_load_more);
            prev.account_picker.accounts_can_load_more = next.account_picker.accounts_can_load_more;
        }
        if prev.account_picker.accounts_loading != next.account_picker.accounts_loading {
            g.set_accounts_loading(next.account_picker.accounts_loading);
            prev.account_picker.accounts_loading = next.account_picker.accounts_loading;
        }
    }
    {
        let g = w.global::<PublicKeys>();
        if prev.public_keys.reveal_public_rows != next.public_keys.reveal_public_rows {
            g.set_reveal_public_rows(model_of(next.public_keys.reveal_public_rows.iter().map(reveal_row_to_slint)));
            prev.public_keys.reveal_public_rows = next.public_keys.reveal_public_rows.clone();
        }
    }
    {
        let g = w.global::<PrivateKeys>();
        if prev.private_keys.reveal_has_recovery != next.private_keys.reveal_has_recovery {
            g.set_reveal_has_recovery(next.private_keys.reveal_has_recovery);
            prev.private_keys.reveal_has_recovery = next.private_keys.reveal_has_recovery;
        }
        if prev.private_keys.reveal_has_xprv != next.private_keys.reveal_has_xprv {
            g.set_reveal_has_xprv(next.private_keys.reveal_has_xprv);
            prev.private_keys.reveal_has_xprv = next.private_keys.reveal_has_xprv;
        }
        if prev.private_keys.reveal_has_hex != next.private_keys.reveal_has_hex {
            g.set_reveal_has_hex(next.private_keys.reveal_has_hex);
            prev.private_keys.reveal_has_hex = next.private_keys.reveal_has_hex;
        }
        if prev.private_keys.reveal_has_wif != next.private_keys.reveal_has_wif {
            g.set_reveal_has_wif(next.private_keys.reveal_has_wif);
            prev.private_keys.reveal_has_wif = next.private_keys.reveal_has_wif;
        }
        if prev.private_keys.reveal_private_value != next.private_keys.reveal_private_value {
            g.set_reveal_private_value(next.private_keys.reveal_private_value.as_str().into());
            prev.private_keys.reveal_private_value = next.private_keys.reveal_private_value.clone();
        }
        if prev.private_keys.reveal_private_qr != next.private_keys.reveal_private_qr {
            g.set_reveal_private_qr(secret_qr_to_image(&next.private_keys.reveal_private_qr));
            prev.private_keys.reveal_private_qr = next.private_keys.reveal_private_qr.clone();
        }
        if prev.private_keys.reveal_words_col1 != next.private_keys.reveal_words_col1 {
            g.set_reveal_words_col1(next.private_keys.reveal_words_col1.as_str().into());
            prev.private_keys.reveal_words_col1 = next.private_keys.reveal_words_col1.clone();
        }
        if prev.private_keys.reveal_words_col2 != next.private_keys.reveal_words_col2 {
            g.set_reveal_words_col2(next.private_keys.reveal_words_col2.as_str().into());
            prev.private_keys.reveal_words_col2 = next.private_keys.reveal_words_col2.clone();
        }
        if prev.private_keys.reveal_word_list != next.private_keys.reveal_word_list {
            g.set_reveal_word_list(model_of(
                next.private_keys.reveal_word_list
                    .iter()
                    .map(|s| SharedString::from(s.as_str())),
            ));
            prev.private_keys.reveal_word_list = next.private_keys.reveal_word_list.clone();
        }
        if prev.private_keys.reveal_show_seedqr != next.private_keys.reveal_show_seedqr {
            g.set_reveal_show_seedqr(next.private_keys.reveal_show_seedqr);
            prev.private_keys.reveal_show_seedqr = next.private_keys.reveal_show_seedqr;
        }
        if prev.private_keys.reveal_seedqr_image != next.private_keys.reveal_seedqr_image {
            g.set_reveal_seedqr_image(secret_qr_to_image(&next.private_keys.reveal_seedqr_image));
            prev.private_keys.reveal_seedqr_image = next.private_keys.reveal_seedqr_image.clone();
        }
        if prev.private_keys.reveal_nb_rows != next.private_keys.reveal_nb_rows {
            g.set_reveal_nb_rows(model_of(next.private_keys.reveal_nb_rows.iter().map(nb_pick_row_to_slint)));
            prev.private_keys.reveal_nb_rows = next.private_keys.reveal_nb_rows.clone();
        }
        if prev.private_keys.reveal_nb_index != next.private_keys.reveal_nb_index {
            g.set_reveal_nb_index(next.private_keys.reveal_nb_index);
            prev.private_keys.reveal_nb_index = next.private_keys.reveal_nb_index;
        }
    }
    {
        let g = w.global::<QuantumKeys>();
        if prev.quantum_keys.pq_key_level != next.quantum_keys.pq_key_level {
            g.set_pq_key_level(next.quantum_keys.pq_key_level.as_str().into());
            prev.quantum_keys.pq_key_level = next.quantum_keys.pq_key_level.clone();
        }
        if prev.quantum_keys.pq_key_fingerprint != next.quantum_keys.pq_key_fingerprint {
            g.set_pq_key_fingerprint(next.quantum_keys.pq_key_fingerprint.as_str().into());
            prev.quantum_keys.pq_key_fingerprint = next.quantum_keys.pq_key_fingerprint.clone();
        }
        if prev.quantum_keys.pq_desc_512 != next.quantum_keys.pq_desc_512 {
            g.set_pq_desc_512(next.quantum_keys.pq_desc_512.as_str().into());
            prev.quantum_keys.pq_desc_512 = next.quantum_keys.pq_desc_512.clone();
        }
        if prev.quantum_keys.pq_desc_768 != next.quantum_keys.pq_desc_768 {
            g.set_pq_desc_768(next.quantum_keys.pq_desc_768.as_str().into());
            prev.quantum_keys.pq_desc_768 = next.quantum_keys.pq_desc_768.clone();
        }
        if prev.quantum_keys.pq_desc_1024 != next.quantum_keys.pq_desc_1024 {
            g.set_pq_desc_1024(next.quantum_keys.pq_desc_1024.as_str().into());
            prev.quantum_keys.pq_desc_1024 = next.quantum_keys.pq_desc_1024.clone();
        }
        if prev.quantum_keys.pq_import_text != next.quantum_keys.pq_import_text {
            g.set_pq_import_text(next.quantum_keys.pq_import_text.as_str().into());
            prev.quantum_keys.pq_import_text = next.quantum_keys.pq_import_text.clone();
        }
        if prev.quantum_keys.pq_import_error != next.quantum_keys.pq_import_error {
            g.set_pq_import_error(next.quantum_keys.pq_import_error.as_str().into());
            prev.quantum_keys.pq_import_error = next.quantum_keys.pq_import_error.clone();
        }
        if prev.quantum_keys.pq_gen_extra != next.quantum_keys.pq_gen_extra {
            g.set_pq_gen_extra(next.quantum_keys.pq_gen_extra.as_str().into());
            prev.quantum_keys.pq_gen_extra = next.quantum_keys.pq_gen_extra.clone();
        }
        if prev.quantum_keys.pq_imported_public_qr != next.quantum_keys.pq_imported_public_qr {
            g.set_pq_imported_public_qr(qr_to_image(&next.quantum_keys.pq_imported_public_qr));
            prev.quantum_keys.pq_imported_public_qr = next.quantum_keys.pq_imported_public_qr.clone();
        }
    }
    {
        let g = w.global::<Activity>();
        if prev.activity.activity_summary != next.activity.activity_summary {
            g.set_activity_summary(next.activity.activity_summary.as_str().into());
            prev.activity.activity_summary = next.activity.activity_summary.clone();
        }
    }
    {
        let g = w.global::<Onboarding>();
        if prev.onboarding.saved_key_present != next.onboarding.saved_key_present {
            g.set_saved_key_present(next.onboarding.saved_key_present);
            prev.onboarding.saved_key_present = next.onboarding.saved_key_present;
        }
        if prev.onboarding.key_lost != next.onboarding.key_lost {
            g.set_key_lost(next.onboarding.key_lost);
            prev.onboarding.key_lost = next.onboarding.key_lost;
        }
        if prev.onboarding.key_lost_title != next.onboarding.key_lost_title {
            g.set_key_lost_title(next.onboarding.key_lost_title.as_str().into());
            prev.onboarding.key_lost_title = next.onboarding.key_lost_title.clone();
        }
        if prev.onboarding.key_lost_body != next.onboarding.key_lost_body {
            g.set_key_lost_body(next.onboarding.key_lost_body.as_str().into());
            prev.onboarding.key_lost_body = next.onboarding.key_lost_body.clone();
        }
        if prev.onboarding.key_lost_replace_warning != next.onboarding.key_lost_replace_warning {
            g.set_key_lost_replace_warning(next.onboarding.key_lost_replace_warning.as_str().into());
            prev.onboarding.key_lost_replace_warning = next.onboarding.key_lost_replace_warning.clone();
        }
        if prev.onboarding.create_replaces_saved != next.onboarding.create_replaces_saved {
            g.set_create_replaces_saved(next.onboarding.create_replaces_saved);
            prev.onboarding.create_replaces_saved = next.onboarding.create_replaces_saved;
        }
        if prev.onboarding.create_replace_title != next.onboarding.create_replace_title {
            g.set_create_replace_title(next.onboarding.create_replace_title.as_str().into());
            prev.onboarding.create_replace_title = next.onboarding.create_replace_title.clone();
        }
        if prev.onboarding.create_replace_warning != next.onboarding.create_replace_warning {
            g.set_create_replace_warning(next.onboarding.create_replace_warning.as_str().into());
            prev.onboarding.create_replace_warning = next.onboarding.create_replace_warning.clone();
        }
        if prev.onboarding.create_guard_pending != next.onboarding.create_guard_pending {
            g.set_create_guard_pending(next.onboarding.create_guard_pending);
            prev.onboarding.create_guard_pending = next.onboarding.create_guard_pending;
        }
        if prev.onboarding.pending_create_words != next.onboarding.pending_create_words {
            g.set_pending_create_words(next.onboarding.pending_create_words);
            prev.onboarding.pending_create_words = next.onboarding.pending_create_words;
        }
    }
    {
        let g = w.global::<Dice>();
        if prev.dice.dice_needed != next.dice.dice_needed {
            g.set_dice_needed(next.dice.dice_needed);
            prev.dice.dice_needed = next.dice.dice_needed;
        }
        if prev.dice.dice_hash2 != next.dice.dice_hash2 {
            g.set_dice_hash2(next.dice.dice_hash2.as_str().into());
            prev.dice.dice_hash2 = next.dice.dice_hash2.clone();
        }
        if prev.dice.dice_ready != next.dice.dice_ready {
            g.set_dice_ready(next.dice.dice_ready);
            prev.dice.dice_ready = next.dice.dice_ready;
        }
        if prev.dice.dice_warning != next.dice.dice_warning {
            g.set_dice_warning(next.dice.dice_warning.as_str().into());
            prev.dice.dice_warning = next.dice.dice_warning.clone();
        }
    }
    {
        let g = w.global::<Notebooks>();
        if prev.notebooks.archived_notebooks != next.notebooks.archived_notebooks {
            g.set_archived_notebooks(model_of(next.notebooks.archived_notebooks.iter().map(notebook_item_to_slint)));
            prev.notebooks.archived_notebooks = next.notebooks.archived_notebooks.clone();
        }
        if prev.notebooks.show_archived != next.notebooks.show_archived {
            g.set_show_archived(next.notebooks.show_archived);
            prev.notebooks.show_archived = next.notebooks.show_archived;
        }
        if prev.notebooks.archived_toggle_label != next.notebooks.archived_toggle_label {
            g.set_archived_toggle_label(next.notebooks.archived_toggle_label.as_str().into());
            prev.notebooks.archived_toggle_label = next.notebooks.archived_toggle_label.clone();
        }
        if prev.notebooks.can_create_notebook != next.notebooks.can_create_notebook {
            g.set_can_create_notebook(next.notebooks.can_create_notebook);
            prev.notebooks.can_create_notebook = next.notebooks.can_create_notebook;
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
                ..Default::default()
            },
            sh::NoteItem {
                id: "id-2".to_string(),
                title: "title-2".to_string(),
                meta: "meta-2".to_string(),
                badge: "badge-2".to_string(),
                web_url: "web_url-2".to_string(),
                private: false,
                locked: false,
                ..Default::default()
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
                busy: false,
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
                busy: false,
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
                ..Default::default()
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
                ..Default::default()
            },
        ]
    }

    fn fill_qr(k: u32) -> sh::QrMatrix {
        let w = 21 + k;
        sh::QrMatrix::new(w, (0..w * w).map(|i| (i * (k + 2) + i / w) % 3 == 0).collect())
    }

    fn fill_secret_qr(k: u32) -> sh::SecretQrMatrix {
        let m = fill_qr(k);
        sh::SecretQrMatrix::new(m.width(), m.modules().to_vec())
    }

    fn fill_reveal_row() -> Vec<sh::RevealRow> {
        vec![
            sh::RevealRow { label: "label-1".into(), value: "value-1".into(), qr: fill_qr(1), expanded: true },
            sh::RevealRow { label: "label-2".into(), value: "value-2".into(), qr: fill_qr(2), expanded: false },
        ]
    }

    fn fill_nb_pick_row() -> Vec<sh::NbPickRow> {
        vec![
            sh::NbPickRow { index: 3, name: "name-1".into(), addr: "addr-1".into() },
            sh::NbPickRow { index: 5, name: "name-2".into(), addr: "addr-2".into() },
        ]
    }

    fn fill_account_item() -> Vec<sh::AccountItem> {
        vec![
            sh::AccountItem { index: 2, address: "address-1".into(), active: true, pill: "pill-1".into(), balance: "balance-1".into() },
            sh::AccountItem { index: 6, address: "address-2".into(), active: false, pill: "pill-2".into(), balance: "balance-2".into() },
        ]
    }

    fn fill_spending_coin_item() -> Vec<sh::SpendingCoinItem> {
        vec![
            sh::SpendingCoinItem { address: "address-1".into(), value: "value-1".into(), status: "status-1".into() },
            sh::SpendingCoinItem { address: "address-2".into(), value: "value-2".into(), status: "status-2".into() },
        ]
    }

    fn fill_psbt_row() -> Vec<sh::PsbtRow> {
        vec![
            sh::PsbtRow { title: "title-1".into(), subtitle: "subtitle-1".into(), amount: "amount-1".into(), kind: "kind-1".into(), detail: "detail-1".into(), address_full: "address_full-1".into() },
            sh::PsbtRow { title: "title-2".into(), subtitle: "subtitle-2".into(), amount: "amount-2".into(), kind: "kind-2".into(), detail: "detail-2".into(), address_full: "address_full-2".into() },
        ]
    }

    /// A view with every QR matrix reset: pulls cannot recover matrices.
    fn strip_qr(mut v: Views) -> Views {
        v.modals.pq_imported_private_qr = Default::default();
        v.settings.spending_qr = Default::default();
        v.home.address_qr = Default::default();
        v.export_psbt.psbt_qr = Default::default();
        v.private_keys.reveal_private_qr = Default::default();
        v.private_keys.reveal_seedqr_image = Default::default();
        v.quantum_keys.pq_imported_public_qr = Default::default();
        for r in v.public_keys.reveal_public_rows.iter_mut() {
            r.qr = Default::default();
        }
        v
    }

    /// Image painted for `m` (width 0 when empty).
    fn painted(g: &slint::Image) -> (u32, Vec<u8>) {
        match g.to_rgb8() {
            Some(b) => (b.width(), b.as_bytes().to_vec()),
            None => (0, Vec::new()),
        }
    }

    /// A `Views` with a non-default value in every field.
    fn filled() -> Views {
        let mut v = Views::default();
        v.ui.screen = next_route(v.ui.screen);
        v.ui.status = "status-v".to_string();
        v.ui.net_busy = !v.ui.net_busy;
        v.ui.wallet_scan_busy = !v.ui.wallet_scan_busy;
        v.ui.fees_pending = !v.ui.fees_pending;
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
        v.ui.status_fee_too_low = !v.ui.status_fee_too_low;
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
        v.ui.dice_hash = "dice_hash-v".into();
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
        v.modals.pq_imported_private_qr = fill_secret_qr(3);
        v.settings.settings_compose_only = !v.settings.settings_compose_only;
        v.settings.settings_scroll_y = v.settings.settings_scroll_y + 2.5;
        v.settings.spending_address = "spending_address-v".to_string();
        v.settings.spending_qr = fill_qr(4);
        v.settings.settings_network = "settings_network-v".to_string();
        v.settings.settings_identity = "settings_identity-v".to_string();
        v.settings.key_protection_degraded = !v.settings.key_protection_degraded;
        v.settings.settings_hierarchical = !v.settings.settings_hierarchical;
        v.settings.chunk_text = "chunk_text-v".to_string();
        v.settings.chunk_custom = !v.settings.chunk_custom;
        v.settings.locktime_mode = "locktime_mode-v".to_string();
        v.settings.locktime_text = "locktime_text-v".to_string();
        v.settings.locktime_effective = "locktime_effective-v".to_string();
        v.settings.node_custom_text = "node_custom_text-v".to_string();
        v.settings.node_address_dirty = !v.settings.node_address_dirty;
        v.settings.node_custom_dirty = !v.settings.node_custom_dirty;
        v.settings.explorer_custom_dirty = !v.settings.explorer_custom_dirty;
        v.settings.node_core_user = "node_core_user-v".to_string();
        v.settings.node_core_pass = "node_core_pass-v".into();
        v.settings.node_core_save_creds = !v.settings.node_core_save_creds;
        v.settings.node_health_text = "node_health_text-v".to_string();
        v.settings.node_health_caveat = "node_health_caveat-v".to_string();
        v.settings.explorer_options = vec!["explorer_options-a".to_string(), "explorer_options-b".to_string()];
        v.settings.explorer_index = v.settings.explorer_index + 29;
        v.settings.explorer_custom_text = "explorer_custom_text-v".to_string();
        v.settings.reveal_can_public = !v.settings.reveal_can_public;
        v.settings.coins_summary_settings = "coins_summary_settings-v".to_string();
        v.settings.compose_default_visibility = "compose_default_visibility-v".to_string();
        v.settings.compose_default_fee_tier = "compose_default_fee_tier-v".to_string();
        v.settings.compose_default_fee_rate = "compose_default_fee_rate-v".to_string();
        v.settings.compose_default_gift = "compose_default_gift-v".to_string();
        v.settings.compose_default_gift_error = "compose_default_gift_error-v".to_string();
        v.settings.compose_default_payfrom = "compose_default_payfrom-v".to_string();
        v.settings.compose_default_coins = "compose_default_coins-v".to_string();
        v.settings.compose_default_pq_mlkem = "compose_default_pq_mlkem-v".to_string();
        v.backup_words.advanced_expanded = !v.backup_words.advanced_expanded;
        v.backup_words.entropy_salt = "entropy_salt-v".into();
        v.backup_words.seed_from_dice = !v.backup_words.seed_from_dice;
        v.import_key.import_text = "import_text-v".into();
        v.import_key.import_feedback = "import_feedback-v".to_string();
        v.import_key.import_feedback_ok = !v.import_key.import_feedback_ok;
        v.import_key.import_suggestions = "import_suggestions-v".into();
        v.quiz.quiz_prompt = "quiz_prompt-v".to_string();
        v.quiz.quiz_answer = "quiz_answer-v".into();
        v.quiz.quiz_positions = vec![3, 7, 11];
        v.quiz.quiz_wrong_positions = vec![7];
        v.import_key.import_ready = !v.import_key.import_ready;
        v.import_key.import_feedback_kind = sh::ImportFeedbackKind::Valid("12-word recovery phrase".into());
        v.import_key.import_notice = "import_notice-v".to_string();
        v.account_picker.accounts_can_load_more = !v.account_picker.accounts_can_load_more;
        v.account_picker.accounts_loading = !v.account_picker.accounts_loading;
        v.home.address_qr = fill_qr(1);
        v.home.balance_line = "balance_line-v".to_string();
        v.home.notebook_title = "notebook_title-v".to_string();
        v.home.filter_expanded = !v.home.filter_expanded;
        v.home.hidden_senders_label = "hidden_senders_label-v".to_string();
        v.home.notes_total = v.home.notes_total + 12;
        v.home.notes_more = v.home.notes_more + 13;
        v.note.note_detail = "note_detail-v".to_string();
        v.note.note_web_url = "note_web_url-v".to_string();
        v.note.note_pending = !v.note.note_pending;
        v.note.note_txid = "note_txid-v".to_string();
        v.note.note_reply_address = "note_reply_address-v".to_string();
        v.note.note_reply_set = fill_contact_item();
        v.note.note_unlock_needs_password = !v.note.note_unlock_needs_password;
        v.note.note_unlock_passphrase = "note_unlock_passphrase-v".into();
        v.note.note_unlock_busy = !v.note.note_unlock_busy;
        v.compose.to_chips = fill_contact_item();
        v.compose.compose_text = "compose_text-v".to_string();
        v.compose.compose_private = !v.compose.compose_private;
        v.compose.rate_text = "rate_text-v".to_string();
        v.compose.fee_tier = v.compose.fee_tier + 11;
        v.compose.cost_line = "cost_line-v".to_string();
        v.compose.cost_size = "cost_size-v".to_string();
        v.compose.cost_fee = "cost_fee-v".to_string();
        v.compose.cost_gift = "cost_gift-v".to_string();
        v.compose.cost_dust = "cost_dust-v".to_string();
        v.compose.cost_total_with_gift = "cost_total_with_gift-v".to_string();
        v.compose.gift_recipient_count = v.compose.gift_recipient_count + 7;
        v.compose.compose_sending = !v.compose.compose_sending;
        v.compose.gift_sats = "gift_sats-v".to_string();
        v.compose.gift_expanded = !v.compose.gift_expanded;
        v.compose.compose_locktime_mode = "compose_locktime_mode-v".to_string();
        v.compose.compose_locktime_height = "compose_locktime_height-v".to_string();
        v.compose.compose_locktime_effective = "compose_locktime_effective-v".to_string();
        v.compose.compose_locktime_expanded = !v.compose.compose_locktime_expanded;
        v.compose.compose_locktime_warn = "compose_locktime_warn-v".to_string();
        v.compose.pq_expanded = !v.compose.pq_expanded;
        v.compose.pq_passphrase_enabled = !v.compose.pq_passphrase_enabled;
        v.compose.pq_passphrase_text = "pq_passphrase_text-v".into();
        v.compose.pq_passphrase_verified = !v.compose.pq_passphrase_verified;
        v.compose.pq_passphrase_strength_line = "pq_passphrase_strength_line-v".to_string();
        v.compose.pq_passphrase_weak = !v.compose.pq_passphrase_weak;
        v.compose.pq_mlkem_enabled = !v.compose.pq_mlkem_enabled;
        v.compose.pq_mlkem_available = !v.compose.pq_mlkem_available;
        v.compose.pq_mlkem_caption = "pq_mlkem_caption-v".to_string();
        v.compose.pq_security_label = "pq_security_label-v".to_string();
        v.compose.pq_pw_cost = "pq_pw_cost-v".to_string();
        v.compose.pq_pw_cost_caption = "pq_pw_cost_caption-v".to_string();
        v.compose.pay_from_label = "pay_from_label-v".to_string();
        v.compose.payfrom_source_label = "payfrom_source_label-v".to_string();
        v.compose.shortfall_sats = "shortfall_sats-v".to_string();
        v.compose.oversize_offer_bump = !v.compose.oversize_offer_bump;
        v.compose.oversize_over_chars = "oversize_over_chars-v".to_string();
        v.compose.sheet_kind = "sheet_kind-v".to_string();
        v.compose.card_open = !v.compose.card_open;
        v.compose.promote_default = !v.compose.promote_default;
        v.compose.ov_visibility = !v.compose.ov_visibility;
        v.compose.ov_fee = !v.compose.ov_fee;
        v.compose.ov_gift = !v.compose.ov_gift;
        v.compose.ov_payfrom = !v.compose.ov_payfrom;
        v.compose.ov_change = !v.compose.ov_change;
        v.compose.ov_passphrase = !v.compose.ov_passphrase;
        v.compose.ov_quantum = !v.compose.ov_quantum;
        v.compose.has_overrides = !v.compose.has_overrides;
        v.compose.pill_visibility = "pill_visibility-v".to_string();
        v.compose.pill_fee = "pill_fee-v".to_string();
        v.compose.pill_gift = "pill_gift-v".to_string();
        v.compose.pill_payfrom = "pill_payfrom-v".to_string();
        v.compose.pill_passphrase = "pill_passphrase-v".to_string();
        v.compose.pill_passphrase_on = !v.compose.pill_passphrase_on;
        v.compose.pill_quantum = "pill_quantum-v".to_string();
        v.compose.pill_quantum_muted = !v.compose.pill_quantum_muted;
        v.compose.pill_quantum_tappable = !v.compose.pill_quantum_tappable;
        v.compose.card_visibility_value = "card_visibility_value-v".to_string();
        v.compose.card_passphrase_value = "card_passphrase_value-v".to_string();
        v.compose.card_quantum_value = "card_quantum_value-v".to_string();
        v.compose.card_quantum_muted = !v.compose.card_quantum_muted;
        v.compose.card_fee_value = "card_fee_value-v".to_string();
        v.compose.gift_error = "gift_error-v".to_string();
        v.compose.gift_valid = !v.compose.gift_valid;
        v.change.change_error = "change_error-v".to_string();
        v.change.change_default_choice = "change_default_choice-v".to_string();
        v.change.change_default_reason = "change_default_reason-v".to_string();
        v.change.change_notebook_line = "change_notebook_line-v".to_string();
        v.change.change_spending_line = "change_spending_line-v".to_string();
        v.pay_from.coin_strategy = v.pay_from.coin_strategy + 7;
        v.pay_from.spending_summary = "spending_summary-v".to_string();
        v.pay_from.funding_notebook_balance = "funding_notebook_balance-v".to_string();
        v.pay_from.nb_expanded = !v.pay_from.nb_expanded;
        v.pay_from.sp_expanded = !v.pay_from.sp_expanded;
        v.pay_from.nb_panel_coins = fill_spend_coin();
        v.pay_from.nb_panel_title = "nb_panel_title-v".to_string();
        v.pay_from.sp_panel_coins = fill_spend_coin();
        v.pay_from.sp_panel_title = "sp_panel_title-v".to_string();
        v.pay_from.payfrom_required_line = "payfrom_required_line-v".to_string();
        v.sweep.funding_summary = "funding_summary-v".to_string();
        v.sweep.sweep_to_label = "sweep_to_label-v".to_string();
        v.sweep.sweep_tier = v.sweep.sweep_tier + 9;
        v.sweep.sweep_rate_text = "sweep_rate_text-v".to_string();
        v.sweep.sweep_cost_line = "sweep_cost_line-v".to_string();
        v.sweep.sweep_inputs_title = "sweep_inputs_title-v".to_string();
        v.sweep.sweep_inputs_expanded = !v.sweep.sweep_inputs_expanded;
        v.sweep.sweep_coins = fill_spend_coin();
        v.sweep.sweep_fund_external = !v.sweep.sweep_fund_external;
        v.sweep.sweep_locktime_mode = "sweep_locktime_mode-v".to_string();
        v.sweep.sweep_locktime_height = "sweep_locktime_height-v".to_string();
        v.sweep.sweep_locktime_effective = "sweep_locktime_effective-v".to_string();
        v.sweep.sweep_locktime_expanded = !v.sweep.sweep_locktime_expanded;
        v.sweep.sweep_locktime_warn = "sweep_locktime_warn-v".to_string();
        v.sweep.sweep_dest_note = "sweep_dest_note-v".to_string();
        v.funding_wallet_screen.funding_descriptor = "funding_descriptor-v".to_string();
        v.funding_wallet_screen.funding_feedback = "funding_feedback-v".to_string();
        v.funding_wallet_screen.funding_valid = !v.funding_wallet_screen.funding_valid;
        v.export_psbt.psbt_qr = fill_qr(1);
        v.export_psbt.psbt_frame_label = "psbt_frame_label-v".to_string();
        v.export_psbt.psbt_cost_line = "psbt_cost_line-v".to_string();
        v.confirm.confirm_inputs = fill_psbt_row();
        v.confirm.confirm_outputs = fill_psbt_row();
        v.confirm.confirm_note = "confirm_note-v".to_string();
        v.confirm.confirm_fee_line = "confirm_fee_line-v".to_string();
        v.confirm.confirm_locktime_line = "confirm_locktime_line-v".to_string();
        v.confirm.confirm_txid = "confirm_txid-v".to_string();
        v.confirm.confirm_context = "confirm_context-v".to_string();
        v.confirm.confirm_private = !v.confirm.confirm_private;
        v.confirm.confirm_directed = !v.confirm.confirm_directed;
        v.confirm.confirm_network = "confirm_network-v".to_string();
        v.confirm.confirm_recipient_name = "confirm_recipient_name-v".to_string();
        v.confirm.confirm_total_sats = "confirm_total_sats-v".to_string();
        v.confirm.confirm_note_plaintext = "confirm_note_plaintext-v".into();
        v.confirm.confirm_readers = "confirm_readers-v".to_string();
        v.confirm.wallet_tx_busy = !v.confirm.wallet_tx_busy;
        v.coins.spending_coins_list = fill_spending_coin_item();
        v.account_picker.accounts = fill_account_item();
        v.account_picker.account_page = v.account_picker.account_page + 8;
        v.account_picker.account_pick_mode = "account_pick_mode-v".to_string();
        v.account_picker.nb_create_name = "nb_create_name-v".to_string();
        v.public_keys.reveal_public_rows = fill_reveal_row();
        v.private_keys.reveal_has_recovery = !v.private_keys.reveal_has_recovery;
        v.private_keys.reveal_has_xprv = !v.private_keys.reveal_has_xprv;
        v.private_keys.reveal_has_hex = !v.private_keys.reveal_has_hex;
        v.private_keys.reveal_has_wif = !v.private_keys.reveal_has_wif;
        v.private_keys.reveal_private_value = "reveal_private_value-v".into();
        v.private_keys.reveal_private_qr = fill_secret_qr(1);
        v.private_keys.reveal_words_col1 = "reveal_words_col1-v".into();
        v.private_keys.reveal_words_col2 = "reveal_words_col2-v".into();
        v.private_keys.reveal_word_list = vec!["reveal_word_list-a".to_string(), "reveal_word_list-b".to_string()].into();
        v.private_keys.reveal_show_seedqr = !v.private_keys.reveal_show_seedqr;
        v.private_keys.reveal_seedqr_image = fill_secret_qr(1);
        v.private_keys.reveal_nb_rows = fill_nb_pick_row();
        v.private_keys.reveal_nb_index = v.private_keys.reveal_nb_index + 19;
        v.quantum_keys.pq_key_level = "pq_key_level-v".to_string();
        v.quantum_keys.pq_key_fingerprint = "pq_key_fingerprint-v".to_string();
        v.quantum_keys.pq_desc_512 = "pq_desc_512-v".to_string();
        v.quantum_keys.pq_desc_768 = "pq_desc_768-v".to_string();
        v.quantum_keys.pq_desc_1024 = "pq_desc_1024-v".to_string();
        v.quantum_keys.pq_import_text = "pq_import_text-v".into();
        v.quantum_keys.pq_import_error = "pq_import_error-v".to_string();
        v.quantum_keys.pq_gen_extra = "pq_gen_extra-v".into();
        v.quantum_keys.pq_imported_public_qr = fill_qr(4);
        v.activity.activity_summary = "activity_summary-v".to_string();
        v.onboarding.saved_key_present = !v.onboarding.saved_key_present;
        v.onboarding.key_lost = !v.onboarding.key_lost;
        v.onboarding.key_lost_title = "key_lost_title-v".to_string();
        v.onboarding.key_lost_body = "key_lost_body-v".to_string();
        v.onboarding.key_lost_replace_warning = "key_lost_replace_warning-v".to_string();
        v.onboarding.create_replaces_saved = !v.onboarding.create_replaces_saved;
        v.onboarding.create_replace_title = "create_replace_title-v".to_string();
        v.onboarding.create_replace_warning = "create_replace_warning-v".to_string();
        v.onboarding.create_guard_pending = !v.onboarding.create_guard_pending;
        v.onboarding.pending_create_words = v.onboarding.pending_create_words + 7;
        v.dice.dice_needed = v.dice.dice_needed + 7;
        v.dice.dice_hash2 = "dice_hash2-v".into();
        v.dice.dice_ready = !v.dice.dice_ready;
        v.dice.dice_warning = "dice_warning-v".to_string();
        v.notebooks.archived_notebooks = fill_notebook_item();
        v.notebooks.show_archived = !v.notebooks.show_archived;
        v.notebooks.archived_toggle_label = "archived_toggle_label-v".to_string();
        v.notebooks.can_create_notebook = !v.notebooks.can_create_notebook;
        v
    }

    #[test]
    fn pushed_qr_matrices_paint_the_images() {
        i_slint_backend_testing::init_no_event_loop();
        let w = AppWindow::new().expect("AppWindow");
        let v = filled();
        push(&w, &mut Views::default(), &v);
        let paint = |m: &sh::QrMatrix| painted(&matrix_to_image(m));
        assert_eq!(painted(&w.global::<Settings>().get_spending_qr()), paint(&v.settings.spending_qr));
        assert_eq!(painted(&w.global::<Home>().get_address_qr()), paint(&v.home.address_qr));
        assert_eq!(painted(&w.global::<ExportPsbt>().get_psbt_qr()), paint(&v.export_psbt.psbt_qr));
        assert_eq!(
            painted(&w.global::<QuantumKeys>().get_pq_imported_public_qr()),
            paint(&v.quantum_keys.pq_imported_public_qr)
        );
        let pk = w.global::<PrivateKeys>();
        assert_eq!(painted(&pk.get_reveal_private_qr()), paint(v.private_keys.reveal_private_qr.as_matrix()));
        assert_eq!(painted(&pk.get_reveal_seedqr_image()), paint(v.private_keys.reveal_seedqr_image.as_matrix()));
        assert_eq!(
            painted(&w.global::<Modals>().get_pq_imported_private_qr()),
            paint(v.modals.pq_imported_private_qr.as_matrix())
        );
        let rows = w.global::<PublicKeys>().get_reveal_public_rows();
        assert_eq!(rows.row_count(), v.public_keys.reveal_public_rows.len());
        for (i, r) in v.public_keys.reveal_public_rows.iter().enumerate() {
            assert_eq!(painted(&rows.row_data(i).unwrap().qr), paint(&r.qr));
        }
        // An empty matrix is the empty image.
        assert_eq!(painted(&matrix_to_image(&sh::QrMatrix::default())).0, 0);
    }

    #[test]
    fn public_rows_keep_their_matrix_across_a_slint_toggle() {
        i_slint_backend_testing::init_no_event_loop();
        let w = AppWindow::new().expect("AppWindow");
        let mut v = Views::default();
        v.public_keys.reveal_public_rows = fill_reveal_row();
        push(&w, &mut Views::default(), &v);
        // Slint toggles a row's own `expanded` flag.
        let m = w.global::<PublicKeys>().get_reveal_public_rows();
        let mut row = m.row_data(1).unwrap();
        row.expanded = true;
        m.set_row_data(1, row);
        let mut pulled = v.clone();
        pull_inout(&w, &mut pulled);
        assert!(pulled.public_keys.reveal_public_rows[1].expanded);
        assert_eq!(pulled.public_keys.reveal_public_rows[0].qr, v.public_keys.reveal_public_rows[0].qr);
        assert_eq!(pulled.public_keys.reveal_public_rows[1].qr, v.public_keys.reveal_public_rows[1].qr);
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
        assert_eq!(pull_all(&w), strip_qr(v.clone()));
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
        // The views of the new notebooks come last. Slint does not have them, and `filled()` leaves
        // them out, so they are the same.
        let of_slint = |l: &&str| !l.starts_with("    nbk");
        let (a, b): (Vec<&str>, Vec<&str>) =
            (dv.lines().take_while(of_slint).collect(), dd.lines().take_while(of_slint).collect());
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
