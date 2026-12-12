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

use crate::*;
use graffito_shell::{ModalsAction, TermsAction, UiAction};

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
