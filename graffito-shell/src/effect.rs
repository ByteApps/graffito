//! What a handler asks the front end to do besides changing `Views`.
//!
//! A handler never touches the toolkit: it pushes an [`Effect`] onto the
//! state's queue and the front-end adapter performs the queue after it has
//! pushed the handler's view (so an effect always observes the view the
//! handler just produced, exactly like a deferred event-loop invoke).

use crate::action::Action;

/// One request from a handler to the front end.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// Re-enter `Action` on a LATER event-loop turn, after the current
    /// handler has returned and its view has been pushed. Replaces calling a
    /// UI callback from inside a handler (which would re-borrow the state).
    Invoke(Action),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::{ImportKeyAction, UiAction};
    use crate::secret::Secret;

    #[test]
    fn invoke_carries_any_action_and_keeps_secrets_redacted() {
        let e = Effect::Invoke(Action::ImportKey(ImportKeyAction::ImportChanged(Secret::from("abandon ability"))));
        assert!(!format!("{e:?}").contains("abandon"), "{e:?}");
        assert_eq!(Effect::Invoke(UiAction::ComposeChanged.into()), Effect::Invoke(Action::Ui(UiAction::ComposeChanged)));
    }
}
