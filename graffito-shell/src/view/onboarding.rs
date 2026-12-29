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
    /// ask yet: `welcome_busy` is set meanwhile, so Welcome is greyed out,
    /// and a create sent anyway is refused with a status (answered, nothing
    /// held). Once this clears the client confirms only if
    /// `create_replaces_saved` is still set (else it just creates).
    pub create_guard_pending: bool,
    /// `in-out`. The create door waiting for the replace confirmation: 0 when
    /// the dialog is closed, else the word count the user tapped (Slint's
    /// `Onboarding.pending-create-words`, mirrored so the dialog is a view
    /// state a fixture can open). The shell never sets it outside fixtures.
    pub pending_create_words: i32,
    /// Native-only: counts finished Welcome create and restore actions
    /// (`DoorCreate*`, `PickEntropySource`, `RestoreSavedKey`), starting at 0
    /// and never decreasing in a session. The shell raises it exactly once
    /// per accepted action however it ended: a route change, any status, a
    /// create the guard refused (one sent while the boot check is pending
    /// included: refused with a status, and answered), a restore that found
    /// the key gone, key lost. A Welcome action refused because an accepted
    /// one was in flight, or a restore refused while the boot check is
    /// pending, is answered too (+1, with a status), so a client that does
    /// not read `welcome_busy` yet sees no dead button. A door refused off
    /// Welcome, and a pick refused anywhere but its own screen (on Welcome it
    /// follows a refused `DoorCreate` that was answered already), are not
    /// counted.
    pub welcome_answers: u64,
    /// Native-only (no Slint twin): Welcome is busy, so a client greys out
    /// ALL of Welcome's actions from this flag alone (no busy logic of its
    /// own). Set while a `RestoreSavedKey` keychain read runs (cleared when
    /// it is answered: `welcome_answers` rises in the same snapshot) and
    /// while the boot check of the saved wallet is pending
    /// (`create_guard_pending`). A create, a pick or import runs inside the
    /// call, so it never shows busy. While a restore runs the shell refuses
    /// every Welcome door with an answer and `copy::WELCOME_BUSY_STATUS`,
    /// and starts no second keychain read; while the boot check is pending
    /// it refuses a create, pick, restore or import with an answer and
    /// `copy::BOOT_CHECK_PENDING_STATUS` (an import then would race the
    /// boot unlock), so the flag is honest: nothing on Welcome runs while it
    /// is set. True from a new driver until boot publishes (nothing on Welcome
    /// can run before boot: `driver::pre_boot_views`); `Views::default()`
    /// and the Slint shell start false. Table: "Welcome busy" in
    /// `docs/plans/native-ui-contracts.md`.
    pub welcome_busy: bool,
    /// `in`. The saved key came from the phone's cloud backup. This field and
    /// the three below are Android's; false or empty while that is not built.
    pub saved_key_from_backup: bool,
    /// `in`. The line about the saved key; it replaces the client's own when
    /// it is not empty.
    pub saved_key_note: String,
    /// `in`. Why Continue with the saved key is disabled (no screen lock).
    /// When it is not empty Welcome also shows "Set screen lock".
    pub saved_key_blocked_reason: String,
    /// `in`. The saved key cannot be opened: Continue is hidden and "I already
    /// have a key" is the main action.
    pub saved_key_damaged: bool,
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
            saved_key_from_backup: Default::default(),
            saved_key_note: Default::default(),
            saved_key_blocked_reason: Default::default(),
            saved_key_damaged: Default::default(),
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
