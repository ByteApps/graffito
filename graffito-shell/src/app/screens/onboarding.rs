//! Screen.onboarding — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;
use app_core::identity::{generate_mnemonic, generate_mnemonic_with_salt};

/// Unlock the saved keychain identity — the half that PROMPTS. Split from
/// [`activate_restored`] so the caller isn't holding a `State` borrow across a
/// Face ID prompt that can sit there for as long as the user takes.
///
/// Outcome handling for the "Restore saved key" door. The gated keychain
/// read itself runs on a WORKER thread (see the door wiring in `run()`):
/// it waits for a human at a biometric prompt, and on Android the native
/// thread it would otherwise block is the one that drains touch input.
pub fn apply_restore_result(v: &mut crate::Views, r: Result<Option<Zeroizing<String>>, String>) -> Option<Zeroizing<String>> {
    // The caller used `load_secret_gated`, NOT `load_secret_protected`: a
    // synced item has no ACL to prompt on, so the restore door read the seed
    // silently — most visibly on a fresh install, where tapping Restore on an
    // unlocked phone was the whole authentication story (Sal, 2026-07-26).
    // The gated variant adds an LAContext check for exactly that shape; the
    // local-ACL shape is unchanged, the OS already prompts. The
    // deferred auto-unlock takes it too while "Ask to unlock" is on; otherwise
    // it reads directly. Both off-thread.
    match r {
        Ok(Some(m)) => Some(m),
        Ok(None) => {
            // Probed present but gone by the time we read it (deleted from
            // another device, or an iCloud item that vanished).
            println!("cb: unlock none");
            v.onboarding.saved_key_present = false;
            None
        }
        // Same state as the boot unlock's (`apply_unlock_result`): the door
        // goes away, the persistent key-lost card says how to recover,
        // nothing is deleted. Not a status line: a later status would
        // overwrite it.
        Err(e) if keychain::is_key_lost(&e) => {
            println!("cb: unlock key-lost");
            v.onboarding.saved_key_present = false;
            v.onboarding.set_key_lost();
            None
        }
        Err(e) if keychain::is_not_unlocked(&e) => {
            println!("cb: unlock cancelled");
            v.ui.status = crate::copy::NOT_UNLOCKED.into();
            None
        }
        Err(e) => {
            println!("cb: unlock err={e}");
            v.ui.status = crate::copy::SAVED_KEY_UNREAD.into();
            None
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Test seam: the next handler run by [`State::answer_welcome`] on this
    /// thread panics before it starts.
    pub(crate) static PANIC_NEXT_WELCOME_HANDLER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Test seam: the next boot-unlock outcome applied on this thread
    /// (`State::apply_unlock_result`'s branches) panics before it starts.
    pub(crate) static PANIC_NEXT_UNLOCK_OUTCOME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl State {
/// Activate a just-unlocked saved identity and land on the notebook list.
/// Restoring IS the opt-in for automatic unlock: from here on launches unlock
/// on their own (still deferred past the first frame).
pub fn activate_restored(&mut self, material: Zeroizing<String>, onboarding: bool) {
    self.activate_saved(material, keychain::KeySource::Local, onboarding)
}

/// [`State::activate_restored`], with where the key was read. That alone decides
/// whether it is stored: one from the cloud backup is, on a phone that has none.
pub(in crate::app) fn activate_saved(&mut self, material: Zeroizing<String>, source: keychain::KeySource, onboarding: bool) {
    let s = self;
    let from_backup = source == keychain::KeySource::Backup;
    match s.activate_from(&material, if from_backup { SeedSource::Save } else { SeedSource::ReadBack }) {
        Ok(()) => {
            if !from_backup {
                s.bind_unlocked_seed(&material);
            }
            // The saved key is live: drop any phrase a create door staged.
            s.clear_pending_mnemonic();
            if !s.auto_unlock {
                s.auto_unlock = true;
                s.save_config();
            }
            // Stamp the backup state from the ITEM, not from a boot guess.
            // Boot sets `icloud_backup = icloud_available()` while no key is
            // loaded (it's the default for a key about to be created), so a
            // restored LOCAL-ONLY key on an iCloud-signed-in device would
            // otherwise leave Settings claiming a backup that doesn't exist.
            // The removed "Restore from iCloud" door hid this by forcing
            // true — right for its case only. `is_synced` forbids auth UI, so
            // this cannot prompt.
            // Google's backup is asked by its worker alone: its last answer is shown.
            if !s.shows_google_backup() {
                let synced = boot_keys::synced_now();
                s.icloud_backup = synced;
                s.view.ui.icloud_backup = synced;
            }
            // Restoring from the onboarding door is an ONBOARDING EXIT, and
            // every other one (create-seed, import, iCloud restore) ensures
            // the account's notebook 0 — I added this path and skipped it, so
            // a restore after a fresh install landed on an empty list. The
            // keychain item survives app deletion but `notebooks-*.json` does
            // NOT, so a restored key genuinely has no index to load.
            //
            // Guarded two ways. Only on the onboarding tap, never on the
            // deferred auto-unlock, which is a BOOT path — "boot never
            // resurrects archived entries". And only when the account has NO
            // notebooks AT ALL, active or archived: zero ACTIVE notebooks is
            // legitimate (archive-all is allowed), and re-creating one there
            // would undo a deliberate archive.
            if onboarding {
                let none_at_all = s
                    .notebooks
                    .as_ref()
                    .map(|ix| ix.active(s.account).count() == 0 && ix.archived_count(s.account) == 0)
                    .unwrap_or(true);
                if none_at_all {
                    println!("cb: restore first-notebook");
                    s.ensure_first_onboarded_notebook();
                }
            }
            println!("cb: unlock ok auto-unlock=1");
            s.update_home();
            s.update_notebook_list();
            s.view.ui.status = "".into();
            s.view.ui.screen = Route::Notebooks;
            s.refresh_async();
            s.spending_refresh_async();
        }
        Err(e) => {
            println!("cb: unlock activate-err");
            s.view.ui.status = if from_backup { e } else { crate::copy::SAVED_KEY_UNUSABLE.into() };
        }
    }
}

/// Ensure the account's notebook 0 exists (first receive address) and, if it
/// has no name yet, auto-name it for the onboarding list view.
/// Sal 2026-07-21: onboarding (create/import/restore) lands on the notebook
/// LIST with this first row already named, rather than opening the
/// notebook's home. The name is the shared default, "Notebook 1"
/// (`notebooks::default_name`) — same as every other creation path since
/// 2026-07-26. (The pre-notebooks migration path names its first notebook
/// "Main" — see notebooks::FIRST_NOTEBOOK_NAME — that path is untouched.)
/// Everything both create paths (device RNG and dice) do once they have a
/// phrase: render the numbered grid, stash it as pending, default the iCloud
/// backup, and open the write-it-down screen. Factored out when dice landed so
/// the two paths can never drift on the iCloud default or the grid format.
pub(in crate::app) fn stage_new_mnemonic(&mut self, words: Zeroizing<String>) {
    let s = self;
    let phrase: &str = words.as_str();
    if crate::app::screens::backup_words::test_hooks_show_words() {
        // TEST ONLY (env-gated): lets the UI e2e complete the backup quiz.
        // Never set outside automation.
        println!("cb-test: words={phrase}");
    }
    set_backup_words(&*s.host, &mut s.view, phrase);
    s.keys.pending_mnemonic = Some(words);
    // New key on an online device → default the iCloud backup ON when iCloud
    // is available (the user can still turn it off).
    s.start_backup_switch();
    s.view.ui.screen = Route::BackupWords;
}

pub fn ensure_first_onboarded_notebook(&mut self) {
    let s = self;
    s.ensure_notebook(0);
    let account = s.account;
    if let Some(ix) = s.notebooks.as_mut() {
        let unnamed = ix.get(account, 0).map(|m| m.name.is_empty()).unwrap_or(true);
        if unnamed {
            ix.rename(account, 0, &app_core::notebooks::default_name(0));
        }
    }
    s.save_notebooks();
}
}

impl State {
/// `OnboardingAction::CreateAcknowledgeReplace` (and its alias
/// `KeyLostAcknowledgeReplace`): the user confirmed that a new wallet
/// replaces the saved one, so the creates open (see
/// [`State::create_refused`]). Ignored while no create replaces a saved
/// wallet, so a stale acknowledgement can never pre-open a later guard, and
/// ignored while the guard holds ONLY because the boot check has not answered
/// (`create_guard_pending`): the user cannot have seen what the create would
/// replace, and an acknowledgement accepted blind would survive an answer
/// that says a wallet is there. Clients hold a create until the check
/// answers, then ask. The kind is recorded: one given before key-lost does
/// not cover key-lost.
pub fn on_create_acknowledge_replace(&mut self) {
        // Accepted only for a KNOWN reason: [`State::create_replaces_saved`]
        // minus the pending boot check.
        let o = &self.view.onboarding;
        if !(o.key_lost || o.saved_key_present || self.saved_key_present || self.backup_unread()) {
            if self.boot_check_pending {
                println!("cb: create acknowledge-replace ignored pending");
            } else {
                println!("cb: create acknowledge-replace ignored");
            }
            return;
        }
        if self.view.onboarding.key_lost {
            // The line KeystoreKeyLostTest reads.
            println!("cb: key-lost acknowledge-replace");
        } else {
            println!("cb: create acknowledge-replace saved-wallet");
        }
        self.create_replace_ack = self.replace_ack_now();
        self.note_replace_ok();
    }

/// `OnboardingAction::RestoreSavedKey` starts: clear `ui.status` so the
/// status a later snapshot shows belongs to this restore. A front end that
/// disabled Welcome while the restore runs ends that state when
/// `OnboardingView::welcome_answers` differs from the value it saw when it
/// sent the action, not on a status change (see
/// `docs/plans/native-ui-contracts.d/2026-12-20-01-welcome-start-clears-status.md`
/// and [`State::finish_restore`]). Called by the driver
/// right before it starts the gated read on a worker; nothing about the read
/// or the activation lives here.
pub fn on_restore_saved_key_start(&mut self) {
        self.view.ui.status = "".into();
    }

/// Welcome's gate, checked BEFORE an action is accepted: `true` (refused)
/// while Welcome is busy with an accepted action (`welcome_busy`), or when the
/// route is not Welcome. Refused while busy, the action is answered with
/// `copy::WELCOME_BUSY_STATUS` and one `welcome_answers` bump (a client that
/// does not read `welcome_busy` still shows Welcome enabled); refused off
/// Welcome, it is a silent no-op (no client can send it there). Either way
/// nothing runs, no keychain read starts, and the busy state of the action
/// in flight is untouched. Only the action's name is logged.
pub(crate) fn welcome_refused(&mut self, action: &str) -> bool {
        if self.welcome_busy != WelcomeBusy::Idle {
            // A client that does not read `welcome_busy` yet still shows
            // Welcome enabled: answer, with a status, so the tap is not a
            // dead button. The busy state of the action in flight stays.
            println!("cb: welcome refused busy action={action}");
            self.refuse_answered(crate::copy::WELCOME_BUSY_STATUS);
            return true;
        }
        if self.view.ui.screen != Route::Onboarding {
            println!("cb: welcome refused route action={action}");
            return true;
        }
        false
    }

/// Clear `ui.status` if it still shows `status` (a refusal's "try again"
/// that the answer of what it waited for makes stale).
pub(crate) fn clear_status_if(&mut self, status: &str) {
        if self.view.ui.status.as_str() == status {
            self.view.ui.status = "".into();
        }
    }

/// Answer a refused Welcome action: `status` says why and
/// [`State::welcome_answered`] counts it. Not [`State::answer_welcome`]: that
/// also ends Welcome busy, which belongs to the action still in flight.
pub(crate) fn refuse_answered(&mut self, status: &str) {
        self.view.ui.status = status.into();
        self.welcome_answered();
    }

/// `OnboardingAction::RestoreSavedKey` arrives (the driver's hand-wired arm):
/// `false` when Welcome refuses it ([`State::welcome_refused`], or the boot
/// check is still pending), and then the driver starts NO keychain read. Accepted, Welcome is busy until the
/// worker's answer reaches [`State::finish_restore`], and the status is
/// cleared ([`State::on_restore_saved_key_start`]).
pub fn begin_restore_saved_key(&mut self) -> bool {
        if self.welcome_refused("restore-saved-key") {
            return false;
        }
        // The door shows only once the boot check found a wallet; while the
        // check (possibly the auto-unlock's own read) is pending, a restore
        // would be a second keychain read.
        if self.boot_check_pending {
            println!("cb: welcome refused boot-check action=restore-saved-key");
            self.refuse_answered(crate::copy::BOOT_CHECK_PENDING_STATUS);
            return false;
        }
        // The prompt of a create or an import that was left can still be up.
        if self.keys.person_ask.is_some() {
            println!("cb: welcome refused prompt action=restore-saved-key");
            self.refuse_answered(crate::copy::WELCOME_BUSY_STATUS);
            return false;
        }
        self.forget_replace_consent();
        self.welcome_busy = WelcomeBusy::Restore;
        self.note_unlock_asked();
        self.on_restore_saved_key_start();
        true
    }

/// A Welcome create action (`DoorCreate*`) or the entropy-source pick from
/// `dispatch_onboarding` / `dispatch_entropy_source`: refused by
/// [`State::welcome_refused`] (while busy: answered, with a status; off
/// Welcome: silent), else busy and answered once by
/// [`State::answer_welcome`].
pub(crate) fn welcome_create(&mut self, action: &str, handler: impl FnOnce(&mut Self)) {
        if self.welcome_refused(action) {
            return;
        }
        self.welcome_busy = WelcomeBusy::Running;
        self.answer_welcome(handler);
    }

/// `OnboardingAction::DoorImport`: refused like the creates (while busy:
/// answered, with a status; off Welcome: silent), and also while the boot
/// check of the saved wallet is pending, answered with
/// `copy::BOOT_CHECK_PENDING_STATUS`, like a create or a restore: the
/// published `welcome_busy` covers the check, and an import then would race
/// the boot unlock. Accepted, it runs and leaves Welcome inside this call,
/// so Welcome is busy only for the call (cleared here, panic or not) and
/// nothing is counted (an accepted import was never a `welcome_answers`
/// action).
pub(crate) fn welcome_import(&mut self) {
        if self.welcome_refused("door-import") {
            return;
        }
        if self.boot_check_pending {
            println!("cb: welcome refused boot-check action=door-import");
            self.refuse_answered(crate::copy::BOOT_CHECK_PENDING_STATUS);
            return;
        }
        self.welcome_busy = WelcomeBusy::Running;
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.on_door_import()));
        self.welcome_busy = WelcomeBusy::Idle;
        if let Err(payload) = r {
            std::panic::resume_unwind(payload);
        }
    }

/// The ONE bump of `State::welcome_answers` (published as
/// `OnboardingView::welcome_answers` by the driver): a Welcome create or
/// restore action has finished, whatever way. Create actions are handled
/// synchronously, so `dispatch_onboarding` / `dispatch_entropy_source` run
/// them through [`State::answer_welcome`], which calls this after the
/// handler returns or panics (a refused create included); the restore calls
/// it from [`State::finish_restore`].
pub fn welcome_answered(&mut self) {
        self.welcome_answers = self.welcome_answers.saturating_add(1);
    }

/// Run a Welcome create handler, then end Welcome busy and call
/// [`State::welcome_answered`] however it ends: a panicking handler is still
/// answered, then its panic carries on to the caller's guard (the driver's
/// `step` catches and logs it) unchanged. The payload is passed on unread.
pub fn answer_welcome(&mut self, handler: impl FnOnce(&mut Self)) {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            #[cfg(test)]
            if PANIC_NEXT_WELCOME_HANDLER.with(|p| p.replace(false)) {
                panic!("welcome handler test seam");
            }
            handler(self)
        }));
        // The one clear of Welcome busy for an answered action.
        self.welcome_busy = WelcomeBusy::Idle;
        // A tap refused while this action ran said "still working"; it has
        // ended now (panic or not), so that status goes. A status the
        // handler set of its own is left alone.
        self.clear_status_if(crate::copy::WELCOME_BUSY_STATUS);
        self.welcome_answered();
        if let Err(payload) = r {
            std::panic::resume_unwind(payload);
        }
    }

/// The worker's answer to `OnboardingAction::RestoreSavedKey`, applied on the
/// actor: the outcome (route change, status, key gone or key lost), then the
/// answer counter.
pub(in crate::app) fn finish_restore(&mut self, r: Result<Option<Zeroizing<String>>, String>) {
        // Answered even if the activation panics on the actor.
        self.answer_welcome(|s| {
            if s.unlock_is_late() {
                return;
            }
            if let Some(m) = apply_restore_result(&mut s.view, r) {
                s.activate_restored(m, true); // onboarding exit
            }
        });
    }

pub fn on_door_import(&mut self) {
        println!("cb: door=import");
        // Opens freely: the question comes with Confirm.
        self.forget_replace_consent();
        self.close_import_question();
        self.wipe_dice();
        self.view.backup_words.entropy_salt = "".into();
        self.view.import_key.import_notice = "".into();
        // The text is kept when the door is reopened, so readiness and the
        // feedback are recomputed from it, never assumed.
        self.import_arrived = false; // of an earlier visit
        let kept = Zeroizing::new(self.view.import_key.import_text.as_str().to_string());
        self.on_import_changed(&kept);
        // Default the iCloud backup ON for the imported key when iCloud is
        // available (parity with create; the toggle stays user-overridable).
        self.start_backup_switch();
        self.view.ui.screen = Route::ImportKey;
    }

pub fn on_door_create(&mut self, words: i32) {
        if self.create_refused_or_checking() {
            return;
        }
        self.view.ui.status = "".into();
        println!("cb: door=create words={words}");
        self.view.backup_words.entropy_salt = "".into();
        self.new_word_count = words as usize;
        self.wipe_dice();
        self.view.ui.new_word_count = words;
        self.view.backup_words.seed_from_dice = false;
        self.view.ui.return_screen = Route::Home;
        self.view.ui.screen = Route::EntropySource;
    }

/// The common start of the native direct-create doors: validate the word
/// count and reset everything a genuinely new seed must not inherit. `false`
/// (with a status message) when the count is not 12, 18 or 24.
fn begin_direct_create(&mut self, words: i32, keep_dice: bool) -> bool {
        if !matches!(words, 12 | 18 | 24) {
            println!("cb: door=create words={words} err=word-count");
            self.view.ui.status = format!("can't create a {words}-word key").into();
            return false;
        }
        // Rolls survive a way back to Welcome and in again for the same
        // length (the old dice door's intent); a different length, another
        // door, an explicit clear or a finished create wipes them.
        if !(keep_dice && self.new_word_count == words as usize) {
            self.wipe_dice();
        }
        self.new_word_count = words as usize;
        self.view.ui.new_word_count = words;
        self.view.backup_words.seed_from_dice = false;
        self.view.ui.return_screen = Route::Home;
        self.view.ui.status = "".into();
        true
    }

/// `OnboardingAction::DoorCreateDevice`: Welcome straight to the recovery
/// words, from device randomness only. ONE action, so no intermediate route
/// is ever published (the driver publishes after the handler returns).
pub fn on_door_create_device(&mut self, words: i32) {
        if self.create_refused_or_checking() {
            return;
        }
        // A create is starting: its answer (even a repeat of the status on
        // screen) must arrive as a change.
        self.view.ui.status = "".into();
        if !self.begin_direct_create(words, false) {
            return;
        }
        println!("cb: door=create words={words} source=device");
        // A stale salt from an earlier "own randomness" attempt must not leak
        // into this key (or into a later "Regenerate").
        self.view.backup_words.entropy_salt = "".into();
        match generate_mnemonic(words as usize) {
            Ok(m) => self.stage_new_mnemonic(app_core::identity::mnemonic_phrase(&m)),
            Err(e) => self.view.ui.status = format!("{e}").into(),
        }
    }

/// `OnboardingAction::DoorCreateDice`: Welcome straight to the dice screen.
/// System back from it returns to Welcome (`ui.return_screen = Onboarding`
/// is the marker `back_step` reads). The dice only, always: a client that
/// sends this one tells the user that the device adds nothing.
pub fn on_door_create_dice(&mut self, words: i32) {
        self.open_dice(words, crate::DiceMode::DiceOnly);
    }

/// `OnboardingAction::DoorCreateDiceMixed`: the same for 24 words, with the
/// device's randomness mixed in. Rolls kept from a way back to Welcome keep the
/// mode they were made in.
pub fn on_door_create_dice_mixed(&mut self) {
        let mode = if self.keys.dice_rolls.is_empty() || self.new_word_count != 24 {
            crate::DiceMode::Mixed
        } else {
            self.view.dice.dice_mode
        };
        self.open_dice(24, mode);
    }

fn open_dice(&mut self, words: i32, mode: crate::DiceMode) {
        if self.create_refused_or_checking() {
            return;
        }
        // A create is starting: its answer (even a repeat of the status on
        // screen) must arrive as a change.
        self.view.ui.status = "".into();
        if !self.begin_direct_create(words, true) {
            return;
        }
        println!("cb: door=create words={words} source=dice mode={mode:?}");
        self.view.dice.dice_mode = mode;
        self.view.backup_words.entropy_salt = "".into();
        self.view.backup_words.seed_from_dice = true;
        self.update_dice_ui();
        self.view.ui.return_screen = Route::Onboarding;
        self.view.ui.screen = Route::Dice;
    }

/// `OnboardingAction::DoorCreateWithSalt`: the salt is the secret input
/// `backup_words.entropy_salt` the UI wrote before this action. Nothing about
/// it (not even its length) is logged.
pub fn on_door_create_with_salt(&mut self, words: i32) {
        if self.create_refused_or_checking() {
            return;
        }
        self.view.ui.status = "".into();
        if !matches!(words, 12 | 18 | 24) {
            let _ = self.begin_direct_create(words, false);
            return;
        }
        let salt = Zeroizing::new(self.view.backup_words.entropy_salt.as_str().to_string());
        if salt.trim().is_empty() {
            println!("cb: door=create words={words} source=salt err=empty");
            self.view.ui.status = "type some words or characters of your own first".into();
            return;
        }
        let _ = self.begin_direct_create(words, false);
        println!("cb: door=create words={words} source=salt");
        match generate_mnemonic_with_salt(words as usize, &salt) {
            Ok(m) => {
                // The salt stays while the user is in this create flow
                // (Regenerate mixes it again); it is cleared when the quiz
                // passes, on Back to Welcome, or when another door is entered.
                self.stage_new_mnemonic(app_core::identity::mnemonic_phrase(&m));
            }
            Err(e) => self.view.ui.status = format!("{e}").into(),
        }
    }
}
