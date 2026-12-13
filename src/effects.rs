//! The Slint side of [`graffito_shell::Effect`]: performs what handlers
//! queued in `State::effects`, after `sync_out` has pushed their view.
//! This is the only place an effect touches the toolkit.

use crate::*;
use graffito_shell::{AccountPickerAction, Action, ContactsAction, Effect, FundingWalletScreenAction, ImportKeyAction, UiAction};

/// Perform one effect against the live window.
pub(crate) fn perform(w: &AppWindow, effect: Effect) {
    match effect {
        Effect::Invoke(action) => invoke_later(w, action),
    }
}

/// The Slint callback invocation for an `Effect::Invoke(action)`, or the
/// action back when this adapter has no callback for it. A pure mapping (no
/// window), so a test can run every action the shell queues through it.
fn invocation(action: Action) -> Result<Box<dyn FnOnce(&AppWindow) + Send>, Action> {
    Ok(match action {
        Action::Ui(UiAction::ComposeChanged) => Box::new(|w| w.global::<Ui>().invoke_compose_changed()),
        Action::Ui(UiAction::FundingImportUr(ur)) => Box::new(move |w| w.global::<Ui>().invoke_funding_import_ur(ur.into())),
        Action::Ui(UiAction::PsbtLoaded(text)) => Box::new(move |w| w.global::<Ui>().invoke_psbt_loaded(text.into())),
        Action::Ui(UiAction::PsbtBroadcast) => Box::new(|w| w.global::<Ui>().invoke_psbt_broadcast()),
        Action::ImportKey(ImportKeyAction::ImportChanged(text)) => {
            Box::new(move |w| w.global::<ImportKey>().invoke_import_changed(text.as_str().into()))
        }
        Action::Contacts(ContactsAction::PickContact(addr)) => Box::new(move |w| w.global::<Contacts>().invoke_pick_contact(addr.into())),
        Action::FundingWalletScreen(FundingWalletScreenAction::FundingChanged(t)) => {
            Box::new(move |w| w.global::<FundingWalletScreen>().invoke_funding_changed(t.into()))
        }
        Action::AccountPicker(AccountPickerAction::ShowMoreAccountsFrom(n)) => {
            Box::new(move |w| w.global::<AccountPicker>().invoke_show_more_accounts_from(n))
        }
        other => return Err(other),
    })
}

/// Re-enter `action` on a later event-loop turn through the same Slint
/// callback a tap would use, so the handler runs under `cb!`'s borrow and
/// sync bracket, never inside the handler that asked for it.
fn invoke_later(w: &AppWindow, action: Action) {
    match invocation(action) {
        Ok(call) => {
            let _ = w.as_weak().upgrade_in_event_loop(move |w| call(&w));
        }
        Err(other) => debug_assert!(false, "Effect::Invoke has no adapter for {other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use graffito_shell::Secret;

    /// Every action the shell queues as `Effect::Invoke` (one per
    /// `effects.push(Effect::Invoke(..))` site, in the shell and in
    /// `src/lib.rs`) must have a Slint callback here; a missing arm fails.
    #[test]
    fn every_queued_invoke_has_a_slint_adapter() {
        let queued: Vec<Action> = vec![
            UiAction::ComposeChanged.into(),
            UiAction::FundingImportUr("ur:x".into()).into(),
            UiAction::PsbtLoaded("psbt".into()).into(),
            ImportKeyAction::ImportChanged(Secret::from("x")).into(),
            ContactsAction::PickContact("addr".into()).into(),
            FundingWalletScreenAction::FundingChanged("1".into()).into(),
            AccountPickerAction::ShowMoreAccountsFrom(5).into(),
        ];
        for a in queued {
            assert!(invocation(a.clone()).is_ok(), "no adapter for {a:?}");
        }
        assert!(invocation(AccountPickerAction::PickAccount(1).into()).is_err());
    }
}
