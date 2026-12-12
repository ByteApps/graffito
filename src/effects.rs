//! The Slint side of [`graffito_shell::Effect`]: performs what handlers
//! queued in `State::effects`, after `sync_out` has pushed their view.
//! This is the only place an effect touches the toolkit.

use crate::*;
use graffito_shell::{Action, ContactsAction, Effect, FundingWalletScreenAction, ImportKeyAction, UiAction};

/// Perform one effect against the live window.
pub(crate) fn perform(w: &AppWindow, effect: Effect) {
    match effect {
        Effect::Invoke(action) => invoke_later(w, action),
    }
}

/// Re-enter `action` on a later event-loop turn through the same Slint
/// callback a tap would use, so the handler runs under `cb!`'s borrow and
/// sync bracket, never inside the handler that asked for it.
fn invoke_later(w: &AppWindow, action: Action) {
    let _ = w.as_weak().upgrade_in_event_loop(move |w| match action {
        Action::Ui(UiAction::ComposeChanged) => w.global::<Ui>().invoke_compose_changed(),
        Action::Ui(UiAction::FundingImportUr(ur)) => w.global::<Ui>().invoke_funding_import_ur(ur.into()),
        Action::Ui(UiAction::PsbtLoaded(text)) => w.global::<Ui>().invoke_psbt_loaded(text.into()),
        Action::Ui(UiAction::PsbtBroadcast) => w.global::<Ui>().invoke_psbt_broadcast(),
        Action::ImportKey(ImportKeyAction::ImportChanged(text)) => w.global::<ImportKey>().invoke_import_changed(text.as_str().into()),
        Action::Contacts(ContactsAction::PickContact(addr)) => w.global::<Contacts>().invoke_pick_contact(addr.into()),
        Action::FundingWalletScreen(FundingWalletScreenAction::FundingChanged(t)) => {
            w.global::<FundingWalletScreen>().invoke_funding_changed(t.into())
        }
        other => {
            debug_assert!(false, "Effect::Invoke has no adapter for {other:?}");
        }
    });
}
