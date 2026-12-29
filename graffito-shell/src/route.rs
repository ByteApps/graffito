//! Navigation: the route enum (mirrors Slint's `Screen`) and a stack of routes.

/// One variant per variant of `export enum Screen` in `ui/types.slint`, same order, then the
/// native-only pages.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum Route {
    #[default]
    Onboarding,
    ImportKey,
    BackupWords,
    Quiz,
    Home,
    Note,
    Compose,
    Contacts,
    Settings,
    AccountPicker,
    Coins,
    Activity,
    FundingWallet,
    ExportPsbt,
    ImportSignedPsbt,
    FundingWallets,
    Sweep,
    Notebooks,
    PublicKeys,
    PrivateKeys,
    PayFrom,
    Change,
    Terms,
    Info,
    Confirm,
    EntropySource,
    Dice,
    QuantumKeys,
    /// Native-only, new notebooks: the list, one notebook, "Add bitcoin".
    NbkList,
    NbkNotebook,
    NbkAddBitcoin,
    /// Writing a note, the review of the signed one, what came of sending it, "Speed up".
    NbkWrite,
    NbkReview,
    NbkSent,
    NbkFaster,
    /// The own contact card, recording one, its settings.
    NbkOwnCard,
    NbkRecordCard,
    NbkCardSettings,
    /// The contacts, a card that came in, one contact, its check words.
    NbkContacts,
    NbkAddContact,
    NbkContact,
    NbkCompare,
    /// One note and who sent it.
    NbkNotePage,
    /// Closing a notebook, and the review of a card, a step or an end.
    NbkClose,
    NbkStepReview,
    /// The bitcoin of all notebooks, and the sats that came with notes.
    NbkBitcoin,
    NbkReceivedSats,
}

/// A navigation stack that is never empty: the bottom entry is the root and
/// can not be popped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavStack {
    stack: Vec<Route>,
}

impl NavStack {
    /// A stack holding only `root`.
    pub fn new(root: Route) -> Self {
        Self { stack: vec![root] }
    }

    /// The current (topmost) route.
    pub fn top(&self) -> Route {
        *self.stack.last().expect("NavStack is never empty")
    }

    /// Navigate forward to `route`.
    pub fn push(&mut self, route: Route) {
        self.stack.push(route);
    }

    /// Go back one route. Returns the popped route, or `None` (and changes
    /// nothing) when only the root is left.
    pub fn pop(&mut self) -> Option<Route> {
        if self.stack.len() > 1 {
            self.stack.pop()
        } else {
            None
        }
    }

    /// Swap the current route for `route` without growing the stack.
    pub fn replace_top(&mut self, route: Route) {
        *self.stack.last_mut().expect("NavStack is never empty") = route;
    }

    /// Drop the whole history and start over at `root`.
    pub fn reset(&mut self, root: Route) {
        self.stack.clear();
        self.stack.push(root);
    }

    /// The stack, root first.
    pub fn as_slice(&self) -> &[Route] {
        &self.stack
    }
}

impl Default for NavStack {
    fn default() -> Self {
        Self::new(Route::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_route_is_onboarding() {
        assert_eq!(Route::default(), Route::Onboarding);
        assert_eq!(NavStack::default().top(), Route::Onboarding);
    }

    #[test]
    fn push_pop_round_trip() {
        let mut s = NavStack::new(Route::Home);
        s.push(Route::Note);
        s.push(Route::Compose);
        assert_eq!(s.top(), Route::Compose);
        assert_eq!(s.as_slice(), &[Route::Home, Route::Note, Route::Compose]);
        assert_eq!(s.pop(), Some(Route::Compose));
        assert_eq!(s.pop(), Some(Route::Note));
        assert_eq!(s.top(), Route::Home);
    }

    #[test]
    fn pop_refuses_root() {
        let mut s = NavStack::new(Route::Home);
        assert_eq!(s.pop(), None);
        assert_eq!(s.as_slice(), &[Route::Home]);
    }

    #[test]
    fn replace_top_keeps_depth() {
        let mut s = NavStack::new(Route::Home);
        s.push(Route::Note);
        s.replace_top(Route::Compose);
        assert_eq!(s.as_slice(), &[Route::Home, Route::Compose]);
        let mut root = NavStack::new(Route::Home);
        root.replace_top(Route::Notebooks);
        assert_eq!(root.as_slice(), &[Route::Notebooks]);
    }

    #[test]
    fn reset_clears_history() {
        let mut s = NavStack::new(Route::Home);
        s.push(Route::Note);
        s.push(Route::Compose);
        s.reset(Route::Notebooks);
        assert_eq!(s.as_slice(), &[Route::Notebooks]);
        assert_eq!(s.pop(), None);
    }
}
