//! View state of the Slint `Onboarding` global (generated layout, hand-maintained).

/// View state of the Slint `Onboarding` global.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct OnboardingView {
    /// `in`.
    pub saved_key_present: bool,
    /// `in`. True while the saved wallet's key is known to be gone from the
    /// phone's key store (an unlock, the restore door or a reveal got the
    /// keychain's "key lost" answer). Persistent: no status update clears
    /// it; only a successful create or import (an `activate` that saves the
    /// new key) does. Welcome shows the key-lost card while it is set.
    pub key_lost: bool,
    /// `in`. The key-lost card's title (`copy::KEYSTORE_KEY_LOST_TITLE`)
    /// while `key_lost`, else empty.
    pub key_lost_title: String,
    /// `in`. The key-lost card's explanation (`copy::KEYSTORE_KEY_LOST_BODY`)
    /// while `key_lost`, else empty.
    pub key_lost_body: String,
    /// `in`. The warning the "Create a new wallet" confirmation shows
    /// (`copy::KEYSTORE_KEY_LOST_REPLACE_WARNING`) while `key_lost`, else empty.
    pub key_lost_replace_warning: String,
}

impl Default for OnboardingView {
    fn default() -> Self {
        Self {
            saved_key_present: Default::default(),
            key_lost: Default::default(),
            key_lost_title: Default::default(),
            key_lost_body: Default::default(),
            key_lost_replace_warning: Default::default(),
        }
    }
}

impl OnboardingView {
    /// Enter the persistent key-lost state (copy from `crate::copy`).
    pub fn set_key_lost(&mut self) {
        self.key_lost = true;
        self.key_lost_title = crate::copy::KEYSTORE_KEY_LOST_TITLE.into();
        self.key_lost_body = crate::copy::KEYSTORE_KEY_LOST_BODY.into();
        self.key_lost_replace_warning = crate::copy::KEYSTORE_KEY_LOST_REPLACE_WARNING.into();
    }

    /// Leave the key-lost state. Called only once a new identity has been
    /// created or imported AND saved (`State::activate` with `persist`).
    pub fn clear_key_lost(&mut self) {
        self.key_lost = false;
        self.key_lost_title = String::new();
        self.key_lost_body = String::new();
        self.key_lost_replace_warning = String::new();
    }
}
