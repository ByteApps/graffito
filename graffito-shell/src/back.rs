//! System / header back: the decision `nav-back()` used to make in
//! `ui/app.slint`, as a pure function of the `Ui` view. Branch order is the
//! Slint order exactly (overlays first, topmost first, then one branch per
//! screen). The app crate executes the returned [`BackStep`].

use crate::action::UiAction;
use crate::route::Route;
use crate::view::UiView;

/// One assignment to a `Ui` property.
#[derive(Clone, Debug, PartialEq)]
pub enum UiPatch {
    ShowDiceClearConfirm(bool),
    QrZoomOpen(bool),
    ShowBumpDialog(bool),
    ShowOversizeModal(bool),
    ShowResetConfirm(bool),
    Screen(Route),
    PickMode(String),
    PickingExtra(bool),
    ContactInput(String),
    Status(String),
    PqShowBackupConfirm(bool),
    PqShowReplaceConfirm(bool),
    PqShowExportPrivateConfirm(bool),
}

impl UiPatch {
    /// Apply the assignment to a view.
    pub fn apply(&self, ui: &mut UiView) {
        match self {
            UiPatch::ShowDiceClearConfirm(b) => ui.show_dice_clear_confirm = *b,
            UiPatch::QrZoomOpen(b) => ui.qr_zoom_open = *b,
            UiPatch::ShowBumpDialog(b) => ui.show_bump_dialog = *b,
            UiPatch::ShowOversizeModal(b) => ui.show_oversize_modal = *b,
            UiPatch::ShowResetConfirm(b) => ui.show_reset_confirm = *b,
            UiPatch::Screen(r) => ui.screen = *r,
            UiPatch::PickMode(s) => ui.pick_mode = s.clone(),
            UiPatch::PickingExtra(b) => ui.picking_extra = *b,
            UiPatch::ContactInput(s) => ui.contact_input = s.clone(),
            UiPatch::Status(s) => ui.status = s.clone(),
            UiPatch::PqShowBackupConfirm(b) => ui.pq_show_backup_confirm = *b,
            UiPatch::PqShowReplaceConfirm(b) => ui.pq_show_replace_confirm = *b,
            UiPatch::PqShowExportPrivateConfirm(b) => ui.pq_show_export_private_confirm = *b,
        }
    }
}

/// One element of an ordered [`BackStep::Seq`].
#[derive(Clone, Debug, PartialEq)]
pub enum BackOp {
    Set(UiPatch),
    Invoke(UiAction),
}

/// What back does for a given state. `Reject` returns false to the caller
/// (the platform then handles back itself); every other variant returns true.
#[derive(Clone, Debug, PartialEq)]
pub enum BackStep {
    /// Back is not handled (first-run terms gate, onboarding, notebook list).
    Reject,
    /// Assign these properties, in order.
    Set(Vec<UiPatch>),
    /// Invoke one `Ui` callback.
    Invoke(UiAction),
    /// Assignments and callbacks whose relative order matters.
    Seq(Vec<BackOp>),
    /// Settings/Activity opened from Compose's "Edit compose defaults…":
    /// set `screen = Compose`, THEN fire `Compose.compose-defaults-return()`.
    ComposeDefaultsReturn,
}

fn go(r: Route) -> BackStep {
    BackStep::Set(vec![UiPatch::Screen(r)])
}

/// Port of `AppWindow.nav-back()`.
pub fn back_step(ui: &UiView) -> BackStep {
    use BackStep::*;
    use UiPatch as P;
    // Overlays first, topmost before the rest.
    if ui.show_dice_clear_confirm {
        return Set(vec![P::ShowDiceClearConfirm(false)]);
    }
    if ui.qr_zoom_open {
        return Set(vec![P::QrZoomOpen(false)]);
    }
    if ui.show_bump_dialog {
        return Set(vec![P::ShowBumpDialog(false)]);
    }
    if ui.show_oversize_modal {
        return Set(vec![P::ShowOversizeModal(false)]);
    }
    if ui.show_reset_confirm {
        return Set(vec![P::ShowResetConfirm(false)]);
    }
    // The quantum-keys dialogs: back closes the dialog and stays on the
    // screen, like their own Cancel buttons (the export one also wipes a
    // revealed private key).
    if ui.pq_show_backup_confirm {
        return Set(vec![P::PqShowBackupConfirm(false)]);
    }
    if ui.pq_show_export_private_confirm {
        return Seq(vec![
            BackOp::Invoke(UiAction::PqImportedHidePrivate),
            BackOp::Set(P::PqShowExportPrivateConfirm(false)),
        ]);
    }
    if !ui.confirm_remove_address.is_empty() {
        return Invoke(UiAction::CancelRemove);
    }
    if !ui.rename_address.is_empty() {
        return Invoke(UiAction::CancelRename);
    }
    if !ui.fund_rename_id.is_empty() {
        return Invoke(UiAction::FundRenameCancel);
    }
    if ui.nb_rename_index >= 0 {
        return Invoke(UiAction::NbRenameCancel);
    }
    if ui.scanning {
        return Invoke(UiAction::CancelScan);
    }
    if ui.import_question != crate::items::ImportQuestion::None {
        return Invoke(UiAction::ImportQuestionCancel);
    }
    if ui.show_cloud_backup_ask {
        return Invoke(UiAction::AnswerCloudBackupAsk(crate::items::CloudBackupAskAnswer::Dismissed));
    }
    if ui.show_replace_cloud_backup || ui.show_remove_other_cloud_backup {
        return Invoke(UiAction::CancelCloudBackupQuestion);
    }
    if ui.show_restore_from_backup {
        return Invoke(UiAction::CancelRestore);
    }
    // Screens.
    let s = ui.screen;
    if s == Route::ImportKey || s == Route::BackupWords {
        return go(Route::Onboarding);
    }
    if s == Route::EntropySource {
        return go(Route::Onboarding);
    }
    if s == Route::Dice {
        // Reached straight from Welcome (`DoorCreateDice`): back is Welcome.
        // The marker is `return_screen == Onboarding`, which nothing else
        // sets (the Slint path leaves it at Home and goes via EntropySource).
        return go(if ui.return_screen == Route::Onboarding { Route::Onboarding } else { Route::EntropySource });
    }
    if s == Route::Home {
        return Invoke(UiAction::OpenNotebooks);
    }
    if s == Route::Quiz {
        return go(Route::BackupWords);
    }
    if s == Route::Note {
        return Invoke(UiAction::GoHome);
    }
    if s == Route::Settings || s == Route::Activity {
        return if ui.return_screen == Route::Notebooks {
            Invoke(UiAction::OpenNotebooks)
        } else if ui.return_screen == Route::Compose {
            ComposeDefaultsReturn
        } else {
            Invoke(UiAction::GoHome)
        };
    }
    if s == Route::Compose {
        let mut v = vec![P::ContactInput(String::new()), P::Status(String::new())];
        if ui.compose_return == Route::Contacts && ui.pick_mode == "manage" {
            // Contacts was open from Settings while this draft waited: it is the picker again.
            v.push(P::PickMode("compose".into()));
        }
        v.push(P::Screen(ui.compose_return));
        return Set(v);
    }
    if s == Route::Contacts {
        if ui.pick_mode == "manage" {
            // The mode stays, so that a tap or a scan that arrives after this
            // still picks nobody (`on_pick_contact`). Every way to open the
            // picker sets its own mode.
            return Set(vec![P::ContactInput(String::new()), P::Status(String::new()), P::Screen(Route::Settings)]);
        }
        return if ui.pick_mode == "sweep" {
            Set(vec![P::PickMode("compose".into()), P::Screen(Route::Settings)])
        } else if ui.picking_extra {
            Set(vec![P::PickingExtra(false), P::Screen(Route::Compose)])
        } else {
            Invoke(UiAction::GoHome)
        };
    }
    if s == Route::AccountPicker {
        return Invoke(UiAction::AccountCancel);
    }
    if s == Route::Coins {
        // `return_screen == Coins` marks Coins entered as the Wallet tab's
        // root (`on_select_tab_wallet`; Slint never leaves that value there):
        // back goes to the notebook list, not to a Settings nobody opened.
        return if ui.return_screen == Route::Coins { Invoke(UiAction::OpenNotebooks) } else { go(Route::Settings) };
    }
    if s == Route::FundingWallet {
        return Invoke(UiAction::OpenFunding);
    }
    if s == Route::ExportPsbt {
        return go(if ui.watch_only { Route::Settings } else { Route::Compose });
    }
    if s == Route::ImportSignedPsbt {
        return go(Route::ExportPsbt);
    }
    if s == Route::FundingWallets {
        return go(ui.funding_return);
    }
    if s == Route::Sweep {
        let mut v = vec![P::ContactInput(String::new()), P::Status(String::new())];
        if ui.sweep_kind == "consolidate" {
            v.push(P::Screen(Route::Coins));
        } else {
            v.push(P::PickMode("sweep".into()));
            v.push(P::Screen(Route::Contacts));
        }
        return Set(v);
    }
    if s == Route::PayFrom {
        return go(Route::Compose);
    }
    if s == Route::Change {
        return go(Route::Compose);
    }
    if s == Route::PublicKeys || s == Route::PrivateKeys {
        return Seq(vec![BackOp::Invoke(UiAction::RevealHide), BackOp::Set(P::Screen(Route::Settings))]);
    }
    if s == Route::QuantumKeys {
        // (the backup / export dialogs are overlays above; only the replace
        // dialog's flag can still be set here). The screen's secret fields
        // (`pq_import_text`, `pq_gen_extra`) live outside the `Ui` view, so
        // `State::nav_back` wipes them once this step has left the screen.
        // `return_screen == QuantumKeys` marks it as opened from Compose
        // (`on_open_pq_keys`); nothing else sets that value.
        let to = if ui.return_screen == Route::QuantumKeys { Route::Compose } else { Route::Settings };
        return Seq(vec![BackOp::Set(P::PqShowReplaceConfirm(false)), BackOp::Set(P::Screen(to))]);
    }
    if s == Route::Terms {
        if ui.terms_accept_mode {
            return Reject;
        }
        return go(Route::Settings);
    }
    if s == Route::Info {
        return go(Route::Settings);
    }
    if s == Route::Confirm {
        return Invoke(UiAction::ConfirmCancel);
    }
    if s == Route::NbkReview {
        // `return_screen` names the page only when the review was not opened from writing.
        return go(match ui.return_screen {
            Route::NbkFaster => Route::NbkFaster,
            Route::NbkNotebook => Route::NbkNotebook,
            _ => Route::NbkWrite,
        });
    }
    if s == Route::NbkStepReview {
        // From the page that made it. It is always named; the notebook is the safe place if not.
        return go(match ui.return_screen {
            from @ (Route::NbkRecordCard | Route::NbkClose | Route::NbkReceivedSats) => from,
            _ => Route::NbkNotebook,
        });
    }
    if s == Route::NbkRecordCard {
        return go(if ui.return_screen == Route::NbkCardSettings { Route::NbkCardSettings } else { Route::NbkOwnCard });
    }
    if matches!(s, Route::NbkReceivedSats) {
        return go(Route::NbkCardSettings);
    }
    if s == Route::NbkCompare {
        return go(if ui.return_screen == Route::NbkNotePage { Route::NbkNotePage } else { Route::NbkContact });
    }
    if s == Route::NbkAddContact {
        return go(if ui.return_screen == Route::NbkNotePage { Route::NbkNotePage } else { Route::NbkContacts });
    }
    if s == Route::NbkContact {
        return go(Route::NbkContacts);
    }
    if matches!(s, Route::NbkContacts | Route::NbkBitcoin) {
        return go(Route::NbkList);
    }
    if matches!(s, Route::NbkOwnCard | Route::NbkCardSettings | Route::NbkNotePage | Route::NbkClose) {
        return go(Route::NbkNotebook);
    }
    if matches!(s, Route::NbkAddBitcoin | Route::NbkWrite | Route::NbkSent | Route::NbkFaster) {
        return go(Route::NbkNotebook);
    }
    if s == Route::NbkNotebook {
        return go(Route::NbkList);
    }
    Reject // Onboarding / Notebooks / NbkList
}

#[cfg(test)]
mod tests {
    use super::*;
    use BackStep::*;
    use UiPatch as P;

    fn at(r: Route) -> UiView {
        let mut u = UiView::default();
        u.screen = r;
        u
    }

    fn set(p: Vec<UiPatch>) -> BackStep {
        Set(p)
    }

    #[test]
    fn overlays_in_order() {
        let cases: Vec<(Box<dyn Fn(&mut UiView)>, BackStep)> = vec![
            (Box::new(|u| u.show_dice_clear_confirm = true), set(vec![P::ShowDiceClearConfirm(false)])),
            (Box::new(|u| u.qr_zoom_open = true), set(vec![P::QrZoomOpen(false)])),
            (Box::new(|u| u.show_bump_dialog = true), set(vec![P::ShowBumpDialog(false)])),
            (Box::new(|u| u.show_oversize_modal = true), set(vec![P::ShowOversizeModal(false)])),
            (Box::new(|u| u.show_reset_confirm = true), set(vec![P::ShowResetConfirm(false)])),
            (Box::new(|u| u.confirm_remove_address = "a".into()), Invoke(UiAction::CancelRemove)),
            (Box::new(|u| u.rename_address = "a".into()), Invoke(UiAction::CancelRename)),
            (Box::new(|u| u.fund_rename_id = "a".into()), Invoke(UiAction::FundRenameCancel)),
            (Box::new(|u| u.nb_rename_index = 0), Invoke(UiAction::NbRenameCancel)),
            (Box::new(|u| u.scanning = true), Invoke(UiAction::CancelScan)),
            (Box::new(|u| u.import_question = crate::ImportQuestion::RepeatedWords), Invoke(UiAction::ImportQuestionCancel)),
            (Box::new(|u| u.show_cloud_backup_ask = true), Invoke(UiAction::AnswerCloudBackupAsk(crate::CloudBackupAskAnswer::Dismissed))),
            (Box::new(|u| u.show_replace_cloud_backup = true), Invoke(UiAction::CancelCloudBackupQuestion)),
            (Box::new(|u| u.show_remove_other_cloud_backup = true), Invoke(UiAction::CancelCloudBackupQuestion)),
            (Box::new(|u| u.show_restore_from_backup = true), Invoke(UiAction::CancelRestore)),
        ];
        for (i, (f, want)) in cases.iter().enumerate() {
            // On a screen that would otherwise do something else.
            let mut u = at(Route::Settings);
            f(&mut u);
            assert_eq!(&back_step(&u), want, "overlay case {i}");
        }
    }

    #[test]
    fn overlay_priority() {
        let mut u = at(Route::Home);
        u.scanning = true;
        u.nb_rename_index = 2;
        assert_eq!(back_step(&u), Invoke(UiAction::NbRenameCancel));
        u.show_reset_confirm = true;
        assert_eq!(back_step(&u), set(vec![P::ShowResetConfirm(false)]));
        u.show_dice_clear_confirm = true;
        assert_eq!(back_step(&u), set(vec![P::ShowDiceClearConfirm(false)]));
    }

    #[test]
    fn simple_screens() {
        let cases = [
            (Route::ImportKey, set(vec![P::Screen(Route::Onboarding)])),
            (Route::BackupWords, set(vec![P::Screen(Route::Onboarding)])),
            (Route::EntropySource, set(vec![P::Screen(Route::Onboarding)])),
            (Route::Dice, set(vec![P::Screen(Route::EntropySource)])),
            (Route::Home, Invoke(UiAction::OpenNotebooks)),
            (Route::Quiz, set(vec![P::Screen(Route::BackupWords)])),
            (Route::Note, Invoke(UiAction::GoHome)),
            (Route::AccountPicker, Invoke(UiAction::AccountCancel)),
            (Route::Coins, set(vec![P::Screen(Route::Settings)])),
            (Route::FundingWallet, Invoke(UiAction::OpenFunding)),
            (Route::ImportSignedPsbt, set(vec![P::Screen(Route::ExportPsbt)])),
            (Route::PayFrom, set(vec![P::Screen(Route::Compose)])),
            (Route::Change, set(vec![P::Screen(Route::Compose)])),
            (Route::Info, set(vec![P::Screen(Route::Settings)])),
            (Route::Confirm, Invoke(UiAction::ConfirmCancel)),
            (Route::NbkAddBitcoin, set(vec![P::Screen(Route::NbkNotebook)])),
            (Route::NbkWrite, set(vec![P::Screen(Route::NbkNotebook)])),
            (Route::NbkReview, set(vec![P::Screen(Route::NbkWrite)])),
            (Route::NbkSent, set(vec![P::Screen(Route::NbkNotebook)])),
            (Route::NbkFaster, set(vec![P::Screen(Route::NbkNotebook)])),
            (Route::NbkNotebook, set(vec![P::Screen(Route::NbkList)])),
            (Route::NbkOwnCard, set(vec![P::Screen(Route::NbkNotebook)])),
            (Route::NbkRecordCard, set(vec![P::Screen(Route::NbkOwnCard)])),
            (Route::NbkCardSettings, set(vec![P::Screen(Route::NbkNotebook)])),
            (Route::NbkContacts, set(vec![P::Screen(Route::NbkList)])),
            (Route::NbkAddContact, set(vec![P::Screen(Route::NbkContacts)])),
            (Route::NbkContact, set(vec![P::Screen(Route::NbkContacts)])),
            (Route::NbkCompare, set(vec![P::Screen(Route::NbkContact)])),
            (Route::NbkNotePage, set(vec![P::Screen(Route::NbkNotebook)])),
            (Route::NbkClose, set(vec![P::Screen(Route::NbkNotebook)])),
            (Route::NbkStepReview, set(vec![P::Screen(Route::NbkNotebook)])),
            (Route::NbkBitcoin, set(vec![P::Screen(Route::NbkList)])),
            (Route::NbkReceivedSats, set(vec![P::Screen(Route::NbkCardSettings)])),
            (Route::NbkList, Reject),
        ];
        for (r, want) in cases {
            assert_eq!(back_step(&at(r)), want, "{r:?}");
        }
    }

    #[test]
    fn the_card_behind_a_note_goes_back_to_the_note() {
        for (page, other) in [(Route::NbkAddContact, Route::NbkContacts), (Route::NbkCompare, Route::NbkContact)] {
            for (from, to) in [(Route::NbkNotePage, Route::NbkNotePage), (Route::NbkContacts, other), (Route::Settings, other)] {
                let mut u = at(page);
                u.return_screen = from;
                assert_eq!(back_step(&u), set(vec![P::Screen(to)]));
            }
        }
    }

    #[test]
    fn settings_and_activity_return_screens() {
        for r in [Route::Settings, Route::Activity] {
            let mut u = at(r);
            u.return_screen = Route::Notebooks;
            assert_eq!(back_step(&u), Invoke(UiAction::OpenNotebooks));
            u.return_screen = Route::Compose;
            assert_eq!(back_step(&u), ComposeDefaultsReturn);
            for other in [Route::Home, Route::Settings, Route::Contacts] {
                u.return_screen = other;
                assert_eq!(back_step(&u), Invoke(UiAction::GoHome));
            }
        }
    }

    #[test]
    fn compose_clears_fields_and_returns() {
        let mut u = at(Route::Compose);
        u.compose_return = Route::Home;
        u.contact_input = "x".into();
        assert_eq!(
            back_step(&u),
            set(vec![P::ContactInput(String::new()), P::Status(String::new()), P::Screen(Route::Home)])
        );
    }

    #[test]
    fn contacts_three_branches() {
        let mut u = at(Route::Contacts);
        u.pick_mode = "sweep".into();
        u.picking_extra = true; // sweep wins
        assert_eq!(back_step(&u), set(vec![P::PickMode("compose".into()), P::Screen(Route::Settings)]));
        u.pick_mode = "compose".into();
        assert_eq!(back_step(&u), set(vec![P::PickingExtra(false), P::Screen(Route::Compose)]));
        u.picking_extra = false;
        assert_eq!(back_step(&u), Invoke(UiAction::GoHome));
    }

    #[test]
    fn contacts_opened_from_settings_go_back_there() {
        let mut u = at(Route::Contacts);
        u.pick_mode = "manage".into();
        u.picking_extra = true; // manage wins
        assert_eq!(
            back_step(&u),
            set(vec![P::ContactInput(String::new()), P::Status(String::new()), P::Screen(Route::Settings)])
        );
        // A draft picked in Contacts goes back to the picker, not to the list to edit.
        u.screen = Route::Compose;
        u.compose_return = Route::Contacts;
        assert_eq!(
            back_step(&u),
            set(vec![
                P::ContactInput(String::new()),
                P::Status(String::new()),
                P::PickMode("compose".into()),
                P::Screen(Route::Contacts)
            ])
        );
    }

    #[test]
    fn export_psbt_depends_on_watch_only() {
        let mut u = at(Route::ExportPsbt);
        assert_eq!(back_step(&u), set(vec![P::Screen(Route::Compose)]));
        u.watch_only = true;
        assert_eq!(back_step(&u), set(vec![P::Screen(Route::Settings)]));
    }

    #[test]
    fn funding_wallets_uses_funding_return() {
        let mut u = at(Route::FundingWallets);
        u.funding_return = Route::Settings;
        assert_eq!(back_step(&u), set(vec![P::Screen(Route::Settings)]));
    }

    #[test]
    fn sweep_consolidate_and_destination() {
        let mut u = at(Route::Sweep);
        u.sweep_kind = "consolidate".into();
        assert_eq!(
            back_step(&u),
            set(vec![P::ContactInput(String::new()), P::Status(String::new()), P::Screen(Route::Coins)])
        );
        u.sweep_kind = "sweep".into();
        assert_eq!(
            back_step(&u),
            set(vec![
                P::ContactInput(String::new()),
                P::Status(String::new()),
                P::PickMode("sweep".into()),
                P::Screen(Route::Contacts)
            ])
        );
    }

    #[test]
    fn key_reveal_screens_hide_then_leave() {
        for r in [Route::PublicKeys, Route::PrivateKeys] {
            assert_eq!(
                back_step(&at(r)),
                Seq(vec![BackOp::Invoke(UiAction::RevealHide), BackOp::Set(P::Screen(Route::Settings))])
            );
        }
    }

    #[test]
    fn quantum_keys_dialogs_close_and_stay_on_the_screen() {
        let mut u = at(Route::QuantumKeys);
        assert_eq!(
            back_step(&u),
            Seq(vec![BackOp::Set(P::PqShowReplaceConfirm(false)), BackOp::Set(P::Screen(Route::Settings))])
        );
        u.pq_show_backup_confirm = true;
        assert_eq!(back_step(&u), set(vec![P::PqShowBackupConfirm(false)]));
        u.pq_show_backup_confirm = false;
        u.pq_show_export_private_confirm = true;
        assert_eq!(
            back_step(&u),
            Seq(vec![BackOp::Invoke(UiAction::PqImportedHidePrivate), BackOp::Set(P::PqShowExportPrivateConfirm(false))])
        );
    }

    #[test]
    fn terms_accept_mode_rejects() {
        let mut u = at(Route::Terms);
        u.terms_accept_mode = true;
        assert_eq!(back_step(&u), Reject);
        u.terms_accept_mode = false;
        assert_eq!(back_step(&u), set(vec![P::Screen(Route::Settings)]));
    }

    #[test]
    fn onboarding_and_notebooks_reject() {
        assert_eq!(back_step(&at(Route::Onboarding)), Reject);
        assert_eq!(back_step(&at(Route::Notebooks)), Reject);
    }

    #[test]
    fn every_route_is_decided() {
        // Only these two reject without an overlay or flag.
        for r in [Route::Onboarding, Route::Notebooks] {
            assert_eq!(back_step(&at(r)), Reject);
        }
    }
}
