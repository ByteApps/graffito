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
    /// `in`. The warning the "Create a new key" confirmation shows
    /// (`copy::KEYSTORE_KEY_LOST_REPLACE_WARNING`) while `key_lost`, else empty.
    pub key_lost_replace_warning: String,
    /// `in`. True while a create replaces a saved wallet: a saved wallet file
    /// was found on this phone (the boot probe or the restore door), the boot
    /// auto-unlock has not answered yet, or `key_lost`. While it is set the
    /// shell refuses every create action (`OnboardingAction::DoorCreate*`,
    /// `EntropySourceAction::PickEntropySource`) until
    /// `OnboardingAction::CreateAcknowledgeReplace` came first, so a client
    /// asks the user to confirm, then sends the acknowledgement, then the
    /// create. Recomputed by the shell before every publish.
    pub create_replaces_saved: bool,
    /// `in`. The confirmation's title (`copy::SAVED_WALLET_REPLACE_TITLE`)
    /// while `create_replaces_saved`, else empty.
    pub create_replace_title: String,
    /// `in`. The confirmation's warning while `create_replaces_saved`, else
    /// empty: `copy::KEYSTORE_KEY_LOST_REPLACE_WARNING` while `key_lost`,
    /// otherwise `copy::SAVED_WALLET_REPLACE_WARNING`.
    pub create_replace_warning: String,
    /// `in`. True while the boot check of the saved wallet (the auto-unlock,
    /// or the presence probe) has not answered. `create_replaces_saved` is
    /// set meanwhile (a saved wallet may be there), but a client should not
    /// ask yet: it sends a create tapped now and the shell HOLDS it
    /// (`welcome_busy` is set) until this clears, then runs it, or opens the
    /// replace confirmation (`pending_create_words`) if a saved wallet is
    /// there. A client keeps no held tap of its own.
    pub create_guard_pending: bool,
    /// `in-out`. The create door waiting for the replace confirmation: 0 when
    /// the dialog is closed, else the word count the user tapped (Slint's
    /// `Onboarding.pending-create-words`, mirrored so the dialog is a view
    /// state a fixture can open). The shell sets it only in that fixture and
    /// when a create held during the boot check finds a saved wallet (the
    /// confirmation opens for the tapped length); it zeroes it off Welcome.
    pub pending_create_words: i32,
    /// Native-only: counts finished Welcome create and restore actions
    /// (`DoorCreate*`, `PickEntropySource`, `RestoreSavedKey`), starting at 0
    /// and never decreasing in a session. The shell raises it exactly once
    /// per accepted action however it ended: a route change, any status, a
    /// create the guard refused, a restore that found the key gone, key
    /// lost; a create held during the boot check is counted when it is
    /// released or dropped, not at the tap. An action Welcome refused
    /// because it was busy or off Welcome is not counted (see
    /// `welcome_busy`, which clients use instead to grey out Welcome).
    pub welcome_answers: u64,
    /// Native-only (no Slint twin): Welcome is busy with an accepted action,
    /// so a client greys out ALL of Welcome's actions from this flag alone
    /// (no busy logic of its own). Set while a `RestoreSavedKey` keychain
    /// read runs and while a create tapped before the boot check answered is
    /// held; cleared when that action is answered (`welcome_answers` rises
    /// in the same snapshot) or a held create is dropped. A create, a pick
    /// or import runs inside the call, so it never shows busy. While set the
    /// shell refuses every Welcome door (no answer, no status change, no
    /// keychain read). False in a new shell. Table: "Welcome busy" in
    /// `docs/plans/native-ui-contracts.md`.
    pub welcome_busy: bool,
}

impl Default for OnboardingView {
    fn default() -> Self {
        Self {
            saved_key_present: Default::default(),
            key_lost: Default::default(),
            key_lost_title: Default::default(),
            key_lost_body: Default::default(),
            key_lost_replace_warning: Default::default(),
            create_replaces_saved: Default::default(),
            create_replace_title: Default::default(),
            create_replace_warning: Default::default(),
            create_guard_pending: Default::default(),
            pending_create_words: Default::default(),
            welcome_answers: Default::default(),
            welcome_busy: Default::default(),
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

    /// Publish whether a create replaces a saved wallet, with the
    /// confirmation's copy (the key-lost wording while `key_lost`). Called by
    /// `State::settle_create_guard` (and by fixtures) after `key_lost` is set.
    pub fn set_create_replaces_saved(&mut self, applies: bool) {
        self.create_replaces_saved = applies;
        if applies {
            self.create_replace_title = crate::copy::SAVED_WALLET_REPLACE_TITLE.into();
            self.create_replace_warning = if self.key_lost {
                crate::copy::KEYSTORE_KEY_LOST_REPLACE_WARNING
            } else {
                crate::copy::SAVED_WALLET_REPLACE_WARNING
            }
            .into();
        } else {
            self.create_replace_title = String::new();
            self.create_replace_warning = String::new();
        }
    }
}
