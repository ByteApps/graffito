//! Before a saved key is replaced or removed, the system prompt asks who is
//! there. It reads no key. A passed prompt gives one permission, for one
//! purpose, used up by the one place that writes ([`State::store_seed`]) or
//! deletes ([`State::on_reset_identity`]) the key: so no path can miss it, and
//! what was allowed for one is worth nothing for the other. The tap that needed
//! the permission waits here meanwhile and then runs as it is. The saved quantum
//! key has the same two places ([`State::save_quantum_key`],
//! [`State::on_pq_import_remove`]); an erase of the wallet takes it along under
//! its own permission.
//!
//! Where nobody can be asked (`State::can_ask_to_unlock` is false: no screen
//! lock, or a front end without the prompt), or the saved key can no longer be
//! opened, the question on screen is enough. That is known before a prompt; a
//! prompt that fails is never taken for it.

use super::*;
use crate::*;
use app_core::phrase_check::PhraseConcern;

/// What the person is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum PersonFor {
    /// A create or an import writes over the saved key.
    ReplaceKey,
    /// Settings erases the wallet.
    EraseKeys,
    /// Quantum keys: Generate or Import over the saved one.
    ReplaceQuantum,
    /// Quantum keys: Remove.
    RemoveQuantum,
}

impl PersonFor {
    fn reason(self) -> &'static str {
        match self {
            PersonFor::ReplaceKey => crate::copy::REPLACE_KEY_REASON,
            PersonFor::EraseKeys => crate::copy::ERASE_KEYS_REASON,
            PersonFor::ReplaceQuantum => crate::copy::REPLACE_QUANTUM_REASON,
            PersonFor::RemoveQuantum => crate::copy::REMOVE_QUANTUM_REASON,
        }
    }

    pub(in crate::app) fn refusal(self) -> &'static str {
        match self {
            PersonFor::ReplaceKey => crate::copy::KEY_NOT_REPLACED,
            PersonFor::EraseKeys => crate::copy::KEYS_NOT_ERASED,
            PersonFor::ReplaceQuantum => crate::copy::QUANTUM_REPLACE_NOT_CONFIRMED,
            PersonFor::RemoveQuantum => crate::copy::QUANTUM_REMOVE_NOT_CONFIRMED,
        }
    }

    fn is_quantum(self) -> bool {
        matches!(self, PersonFor::ReplaceQuantum | PersonFor::RemoveQuantum)
    }
}

/// What a new quantum key is made from: the text to import, the extra
/// randomness and the level.
type QuantumInput = (Secret, Secret, app_core::passphrase::MlKemLevel);

/// The wallet and the saved key a question was about. No secret in it.
#[derive(PartialEq, Eq)]
struct PersonMark {
    gen: u64,
    address: Option<String>,
    network: Network,
    store_failures: u64,
    key_lost: bool,
}

/// What a confirmed erase was about, and where, while a worker looks at the saved key.
#[derive(PartialEq, Eq)]
pub(in crate::app) struct EraseMark(PersonMark, Route);

/// One passed prompt.
pub(in crate::app) struct PersonPass {
    what: PersonFor,
    mark: PersonMark,
    /// [`SeedCell::is_here`]: worth nothing once the app has been away.
    here: u64,
}

/// The prompt that is up, and the tap that waits for it. No `Debug`: the tap
/// can carry a typed key or recovery words (wiped when it is dropped).
pub(in crate::app) struct PersonAsk {
    what: PersonFor,
    /// `None` once given up: the prompt is still up, and only its answer ends
    /// the wait, so there are never two.
    action: Option<Action>,
    route: Route,
    modals: Vec<Modal>,
    mark: PersonMark,
    /// For [`PersonFor::ReplaceQuantum`]: the screen's fields at the tap. The
    /// key is made from the fields, and only from the ones it was confirmed for.
    typed: Option<QuantumInput>,
    /// For an import: its phrase was asked about before the prompt, and the
    /// answer still counts after it.
    phrase_ok: bool,
}

/// An import that stopped at `UiView::import_question`. No `Debug`: `text` is
/// the key (wiped when it is dropped).
pub(in crate::app) struct ImportAsked {
    question: ImportQuestion,
    text: Zeroizing<String>,
    phrase_ok: bool,
}

impl PersonAsk {
    /// The wallet it was about is gone, or the change was made without it.
    pub(in crate::app) fn give_up(&mut self) {
        self.action = None;
        self.typed = None;
    }
}

impl State {
    fn person_mark(&self) -> PersonMark {
        PersonMark {
            gen: self.wallet_gen,
            address: self.ident.as_ref().map(|i| i.address.clone()),
            network: self.network,
            store_failures: self.seed_store_failures,
            key_lost: self.view.onboarding.key_lost,
        }
    }

    pub(in crate::app) fn erase_mark(&self) -> EraseMark {
        EraseMark(self.person_mark(), self.view.ui.screen)
    }

    pub(in crate::app) fn person_passed(&self, what: PersonFor) -> bool {
        self.keys.person_pass.as_ref().is_some_and(|p| {
            p.what == what && p.mark == self.person_mark() && self.keys.material.is_here(p.here)
        })
    }

    /// Use the permission up. `false`: there is none that counts.
    fn take_person_pass(&mut self, what: PersonFor) -> bool {
        let passed = self.person_passed(what);
        self.keys.person_pass.take_if(|p| p.what == what);
        passed
    }

    pub(in crate::app) fn ask_person(&mut self, what: PersonFor, action: Action) {
        println!("cb: person ask={what:?}");
        self.keys.person_pass = None;
        self.keys.person_ask = Some(PersonAsk {
            what,
            action: Some(action),
            route: self.view.ui.screen,
            modals: unlock::dialogs(&self.view),
            mark: self.person_mark(),
            typed: self.quantum_input(what),
            phrase_ok: false,
        });
        boot_keys::confirm_person_here(&self.poster, self.host.clone(), self.keys.material.clone(), what.reason());
    }

    /// The user left the screen the waiting tap was made on, or what it was
    /// about changed: drop it, even if they come back before the answer. Runs
    /// before every publish, and before the tap does.
    pub(in crate::app) fn settle_person_ask(&mut self) {
        // The door it was for has run: still on Welcome, it refused by itself.
        if self.view.ui.screen == Route::Onboarding
            && self.keys.person_pass.as_ref().is_some_and(|p| p.what == PersonFor::ReplaceKey)
        {
            self.forget_replace_consent();
        }
        let Some(p) = &self.keys.person_ask else { return };
        let here = p.route == self.view.ui.screen
            && p.modals == unlock::dialogs(&self.view)
            && p.mark == self.person_mark()
            && p.typed == self.quantum_input(p.what);
        if p.action.is_none() || here {
            return;
        }
        self.give_up_person_ask();
    }

    /// Drop the waiting tap (and so wipe what it carries) and say so.
    fn give_up_person_ask(&mut self) {
        if let Some(p) = self.keys.person_ask.as_mut() {
            println!("cb: person left-screen");
            let what = p.what;
            p.give_up();
            self.say_not_confirmed(what);
        }
    }

    /// The answer. `here`: passed, with the app on screen at that moment
    /// ([`SeedCell::wait_here`]). Everything else leaves the saved key, the open
    /// wallet, the staged words and the screen as they are.
    pub(in crate::app) fn finish_person(&mut self, here: Option<u64>) {
        self.settle_person_ask();
        let Some(p) = self.keys.person_ask.take() else { return };
        let welcome = self.welcome_busy == WelcomeBusy::Person;
        if welcome {
            self.welcome_busy = WelcomeBusy::Idle;
            self.clear_status_if(crate::copy::WELCOME_BUSY_STATUS);
        }
        let here = here.filter(|at| self.keys.material.is_here(*at));
        let (action, here) = match (p.action, here) {
            (Some(action), Some(here)) => (action, here),
            (waiting, _) => {
                println!("cb: person {}", if waiting.is_some() { "not-confirmed" } else { "stale-drop" });
                if waiting.is_some() {
                    self.say_not_confirmed(p.what);
                }
                if welcome {
                    self.welcome_answered();
                }
                return;
            }
        };
        println!("cb: person ok");
        self.keys.person_pass = Some(PersonPass { what: p.what, mark: p.mark, here });
        // Run here and not queued, as in `State::run_unlocked`.
        match action {
            // The one permission that waits: for the end of the quiz.
            Action::Onboarding(a) => return self.dispatch_onboarding(a),
            Action::ImportKey(ImportKeyAction::ImportConfirm(text)) => self.confirm_import(text.as_str(), p.phrase_ok),
            Action::Quiz(a) => self.dispatch_quiz(a),
            Action::Modals(a) => self.dispatch_modals(a),
            Action::QuantumKeys(a) => self.dispatch_quantum_keys(a),
            _ => debug_assert!(false, "an action that asks for the person has no arm here"),
        }
        self.keys.person_pass = None;
    }

    /// The line where the user is. On Welcome and Import the question is asked
    /// again too; at the quiz it still counts, or the written words were lost.
    fn say_not_confirmed(&mut self, what: PersonFor) {
        if what == PersonFor::ReplaceKey && matches!(self.view.ui.screen, Route::Onboarding | Route::ImportKey) {
            self.forget_replace_consent();
        }
        match self.view.ui.screen {
            Route::ImportKey => self.view.import_key.import_notice = what.refusal().into(),
            Route::QuantumKeys if what.is_quantum() => self.view.quantum_keys.pq_import_error = what.refusal().into(),
            _ => self.view.ui.status = what.refusal().into(),
        }
    }

    /// As if the prompt for `what` had just been passed here.
    #[cfg(test)]
    pub(in crate::app) fn pass_person_for_test(&mut self, what: PersonFor) {
        let here = self.keys.material.here_after_prompt().expect("on screen");
        self.keys.person_pass = Some(PersonPass { what, mark: self.person_mark(), here });
    }

    /// The change goes ahead without the prompt that is still up (the screen lock
    /// is gone since, or the key is lost): the tap that waits for it has nothing
    /// left to do, and must not say later that nothing was changed.
    fn no_longer_waits(&mut self, about: impl Fn(PersonFor) -> bool) {
        if let Some(p) = self.keys.person_ask.as_mut().filter(|p| about(p.what)) {
            p.give_up();
        }
    }

    // ---- replace ----

    /// The answer to the question and the passed prompt, both gone: the next
    /// create or import over the saved key starts with the question again.
    pub(in crate::app) fn forget_replace_consent(&mut self) {
        self.create_replace_ack = CreateReplaceAck::None;
        self.forget_replace_ok();
        self.keys.person_pass.take_if(|p| p.what == PersonFor::ReplaceKey);
    }

    /// Whether writing `text` replaces a saved key: one is there, and it is not
    /// that of the open wallet saved again.
    fn replaces_saved(&self, text: &str) -> bool {
        self.create_replaces_saved() && !self.opens_this_wallet(text)
    }

    fn replace_needs_person(&self) -> bool {
        self.create_replaces_saved() && self.can_ask_to_unlock && !self.view.onboarding.key_lost
    }

    /// The last word before the saved key is written over ([`State::store_seed`]),
    /// whatever led there. The permission is used up.
    pub(in crate::app) fn may_store_seed(&mut self, text: &str) -> Result<(), &'static str> {
        match self.restore_may_store(text) {
            Some(true) => return Ok(()),
            Some(false) => {
                println!("cb: store-seed refused (restore over a key)");
                return Err(crate::copy::SAVED_KEY_STAYS);
            }
            None => {}
        }
        if !self.replaces_saved(text) {
            return Ok(());
        }
        if self.only_boot_check_guards() {
            println!("cb: store-seed refused (boot check)");
            return Err(crate::copy::BOOT_CHECK_PENDING_STATUS);
        }
        if self.replace_unanswered() {
            println!("cb: store-seed refused (not asked)");
            return Err(crate::copy::SAVED_KEY_STAYS);
        }
        if self.replace_needs_person() && !self.take_person_pass(PersonFor::ReplaceKey) {
            println!("cb: store-seed refused (not confirmed)");
            return Err(crate::copy::KEY_NOT_REPLACED);
        }
        self.no_longer_waits(|what| what == PersonFor::ReplaceKey);
        Ok(())
    }

    /// A create door on Welcome, right after its question: `true` when it waits
    /// for the prompt, so nobody writes words down and is then refused. What
    /// the door refuses by itself is left to it.
    pub(in crate::app) fn create_waits_for_person(&mut self, a: &OnboardingAction) -> bool {
        use OnboardingAction as O;
        let create =
            matches!(a, O::DoorCreate(_) | O::DoorCreateDevice(_) | O::DoorCreateDice(_) | O::DoorCreateDiceMixed | O::DoorCreateWithSalt(_));
        if !create
            || self.view.ui.screen != Route::Onboarding
            || self.welcome_busy != WelcomeBusy::Idle
            || !self.replace_needs_person()
            || self.replace_unanswered()
            || self.person_passed(PersonFor::ReplaceKey)
        {
            return false;
        }
        if self.boot_check_pending {
            self.refuse_answered(crate::copy::BOOT_CHECK_PENDING_STATUS);
        } else if self.prompt_is_up() {
            self.refuse_answered(crate::copy::WELCOME_BUSY_STATUS);
        } else {
            self.view.ui.status = "".into();
            self.welcome_busy = WelcomeBusy::Person;
            self.ask_person(PersonFor::ReplaceKey, Action::Onboarding(a.clone()));
        }
        true
    }

    /// The end of the quiz, with the permission of the door gone (the app was
    /// away since): `true` when it waits for a new prompt. The words stay.
    pub(in crate::app) fn quiz_waits_for_person(&mut self, answer: &str) -> bool {
        if !self.replace_needs_person() || self.replace_unanswered() || self.person_passed(PersonFor::ReplaceKey) {
            return false;
        }
        if self.prompt_is_up() {
            self.view.ui.status = crate::copy::WELCOME_BUSY_STATUS.into();
        } else {
            self.view.ui.status = "".into();
            self.ask_person(PersonFor::ReplaceKey, QuizAction::QuizSubmit(Secret::from(answer)).into());
        }
        true
    }

    /// Whether this front end asks before an import. One that does not yet
    /// (`BootOptions::asks_before_import`) imports as it always did.
    fn asks_before_import(&self) -> bool {
        self.asks_before_import || self.can_ask_to_unlock || self.asks_import_questions
    }

    /// Confirm on the import screen, with text that parses: `true` when the
    /// import does not go on now.
    pub(in crate::app) fn import_waits_for_person(&mut self, text: &str, phrase_ok: bool) -> bool {
        if !self.replaces_saved(text) {
            return false;
        }
        if !self.asks_before_import() {
            self.create_replace_ack = self.replace_ack_now();
            return false;
        }
        let line = if self.boot_check_pending {
            self.forget_unused_replace_answer();
            crate::copy::BOOT_CHECK_PENDING_STATUS
        } else if self.replace_unanswered() && self.asks_import_questions {
            self.ask_import_question(ImportQuestion::ReplaceKey, text, phrase_ok);
            return true;
        } else if self.replace_unanswered() {
            println!("cb: import refused (not asked)");
            crate::copy::SAVED_KEY_STAYS
        } else if !self.replace_needs_person() || self.person_passed(PersonFor::ReplaceKey) {
            return false;
        } else if self.prompt_is_up() {
            self.forget_unused_replace_answer();
            crate::copy::WELCOME_BUSY_STATUS
        } else {
            self.ask_person(PersonFor::ReplaceKey, ImportKeyAction::ImportConfirm(Secret::from(text)).into());
            if let Some(p) = self.keys.person_ask.as_mut() {
                p.phrase_ok = phrase_ok;
            }
            ""
        };
        self.view.import_key.import_notice = line.into();
        true
    }

    /// This Confirm stops at a line: where the questions are asked here, its
    /// "Replace key" goes with it. Not while an import waits for its own prompt
    /// (this is a second Confirm then): the answer belongs to that one.
    fn forget_unused_replace_answer(&mut self) {
        let waiting = self.keys.person_ask.as_ref().is_some_and(|p| p.what == PersonFor::ReplaceKey && p.action.is_some());
        if self.asks_import_questions && !waiting {
            self.forget_replace_consent();
        }
    }

    /// The import did not go through: a front end without a question of its own,
    /// and one whose questions are asked here, leave no answer to one behind.
    pub(in crate::app) fn import_failed(&mut self) {
        if !self.asks_before_import() || self.asks_import_questions {
            self.create_replace_ack = CreateReplaceAck::None;
            self.forget_replace_ok();
        }
    }

    /// The text on the import screen is another one than the waiting Confirm
    /// was for.
    pub(in crate::app) fn import_text_changed(&mut self, text: &str) {
        if self.keys.import_asked.as_ref().is_some_and(|a| a.text.as_str() != text.trim()) {
            self.close_import_question();
        }
        let waiting = match self.keys.person_ask.as_ref().and_then(|p| p.action.as_ref()) {
            Some(Action::ImportKey(ImportKeyAction::ImportConfirm(t))) => t.as_str().trim() != text.trim(),
            _ => false,
        };
        if waiting {
            self.give_up_person_ask();
        }
    }

    // ---- the questions of an import ----

    /// `true` when the import stops at the question about its phrase. It comes
    /// before anything about the saved key: whoever leaves here has not been
    /// asked to give that up.
    pub(in crate::app) fn phrase_is_asked_about(&mut self, text: &str, concern: Option<PhraseConcern>, phrase_ok: bool) -> bool {
        let question = match concern {
            _ if phrase_ok || !self.asks_import_questions => return false,
            None => return false,
            Some(PhraseConcern::Published) => ImportQuestion::PublishedPhrase,
            Some(PhraseConcern::Repeated) => ImportQuestion::RepeatedWords,
        };
        self.ask_import_question(question, text, false);
        true
    }

    fn ask_import_question(&mut self, question: ImportQuestion, text: &str, phrase_ok: bool) {
        if self.prompt_is_up() {
            // One thing at a time, as for a second Confirm.
            self.view.import_key.import_notice = crate::copy::WELCOME_BUSY_STATUS.into();
            return;
        }
        // Not which question: that would say something about the words.
        println!("cb: import question");
        self.view.import_key.import_notice = "".into();
        self.keys.import_asked = Some(ImportAsked { question, text: Zeroizing::new(text.to_string()), phrase_ok });
        self.settle_import_question();
    }

    /// Close the question and wipe the text it holds. The one in the field stays.
    pub(in crate::app) fn close_import_question(&mut self) {
        self.keys.import_asked = None;
        let ui = &mut self.view.ui;
        ui.import_question = ImportQuestion::None;
        ui.import_question_title = String::new();
        ui.import_question_text = String::new();
    }

    /// Before every publish: the question is open on the import screen only, and
    /// the view shows the one that is held.
    pub(in crate::app) fn settle_import_question(&mut self) {
        let here = self.view.ui.screen == Route::ImportKey;
        let Some(asked) = self.keys.import_asked.as_ref().filter(|_| here) else {
            return self.close_import_question();
        };
        let (title, text) = match asked.question {
            ImportQuestion::None => return self.close_import_question(),
            ImportQuestion::PublishedPhrase => (crate::copy::IMPORT_PUBLISHED_TITLE, crate::copy::IMPORT_PUBLISHED_TEXT),
            ImportQuestion::RepeatedWords => (crate::copy::IMPORT_REPEATED_TITLE, crate::copy::IMPORT_REPEATED_TEXT),
            ImportQuestion::ReplaceKey => {
                let o = &self.view.onboarding;
                (o.create_replace_title.as_str(), o.create_replace_warning.as_str())
            }
        };
        let ui = &mut self.view.ui;
        ui.import_question = asked.question;
        ui.import_question_title = title.into();
        ui.import_question_text = text.into();
    }

    /// "Use it anyway", or "Replace key". Only for the question that is open: a
    /// second tap never answers the next one.
    pub(in crate::app) fn on_import_question_accept(&mut self, question: ImportQuestion) {
        self.settle_import_question();
        let Some(asked) = self.keys.import_asked.take_if(|a| a.question == question) else { return };
        println!("cb: import question yes");
        if question == ImportQuestion::ReplaceKey {
            self.on_create_acknowledge_replace();
        }
        self.confirm_import(&asked.text, asked.phrase_ok || question != ImportQuestion::ReplaceKey);
    }

    /// A question left behind, without the way there.
    #[cfg(test)]
    pub(in crate::app) fn set_import_asked_for_test(&mut self, text: &str) {
        self.keys.import_asked =
            Some(ImportAsked { question: ImportQuestion::PublishedPhrase, text: text.to_string().into(), phrase_ok: false });
    }

    pub(in crate::app) fn on_import_question_cancel(&mut self) {
        if self.keys.import_asked.is_some() {
            println!("cb: import question no");
        }
        self.close_import_question();
    }

    // ---- erase ----

    /// Whether a key goes with the erase. A seed does not when the wallet is
    /// watch-only (what is saved is public), or when the saved one is lost and
    /// none is in memory. Whether a quantum key is saved is asked without a
    /// prompt, and no answer counts as "there is".
    fn erase_needs_person(&self) -> bool {
        let watch = self.ident.as_ref().is_some_and(|i| i.is_watch());
        let seed = !watch && (!self.view.onboarding.key_lost || self.has_material());
        self.can_ask_to_unlock
            && (seed || self.keys.pq_imported.is_some() || boot_keys::quantum_key_present() != Ok(false))
    }

    /// The first step of [`State::on_reset_identity`]: `true` to go on. Only from
    /// its open question, or with the permission of the prompt after it. That is
    /// used up; without one the prompt is shown and nothing is deleted.
    pub(in crate::app) fn may_erase(&mut self) -> bool {
        if !self.view.ui.show_reset_confirm && !self.person_passed(PersonFor::EraseKeys) {
            println!("cb: reset-identity refused (not asked)");
            return false;
        }
        if !self.erase_needs_person() || self.take_person_pass(PersonFor::EraseKeys) {
            return true;
        }
        // Its question is answered; the line below it must be readable.
        self.view.ui.show_reset_confirm = false;
        if self.prompt_is_up() || self.boot_check_pending || self.welcome_busy != WelcomeBusy::Idle {
            self.view.ui.status = crate::copy::WELCOME_BUSY_STATUS.into();
        } else {
            self.view.ui.status = "".into();
            self.ask_person(PersonFor::EraseKeys, ModalsAction::ResetIdentity.into());
        }
        false
    }

    // ---- the quantum key ----

    fn quantum_input(&self, what: PersonFor) -> Option<QuantumInput> {
        let q = &self.view.quantum_keys;
        (what == PersonFor::ReplaceQuantum).then(|| (q.pq_import_text.clone(), q.pq_gen_extra.clone(), self.pq_level))
    }

    /// Whether a quantum key that can still be used is replaced or removed. One
    /// that can never be opened again is worth no prompt, nor is none at all;
    /// that is asked without a prompt, and no answer counts as "there is".
    fn quantum_needs_person(&self) -> bool {
        let held = self.keys.pq_imported.is_some();
        let lost = !held && self.keys.pq_look.saved == PqSaved::Lost;
        self.can_ask_to_unlock && !lost && (held || boot_keys::quantum_key_present() != Ok(false))
    }

    /// Before a tap that replaces or removes the quantum key: `true` when it
    /// does not go on now.
    pub(in crate::app) fn quantum_waits_for_person(&mut self, what: PersonFor, a: QuantumKeysAction) -> bool {
        if !self.quantum_needs_person() || self.person_passed(what) {
            return false;
        }
        if self.prompt_is_up() || self.boot_check_pending || self.welcome_busy != WelcomeBusy::Idle {
            self.view.quantum_keys.pq_import_error = crate::copy::WELCOME_BUSY_STATUS.into();
        } else {
            self.view.quantum_keys.pq_import_error = "".into();
            self.ask_person(what, a.into());
        }
        true
    }

    /// The last word before the saved quantum key is written over or deleted,
    /// whatever led there. The permission is used up; without one nothing has
    /// changed, and the screen says so.
    pub(in crate::app) fn may_change_quantum(&mut self, what: PersonFor) -> bool {
        if self.quantum_needs_person() && !self.take_person_pass(what) {
            println!("cb: pq-key change refused (not confirmed)");
            self.say_not_confirmed(what);
            return false;
        }
        self.no_longer_waits(PersonFor::is_quantum);
        // Said on another screen after an earlier prompt: out of date now.
        self.clear_status_if(crate::copy::QUANTUM_REPLACE_NOT_CONFIRMED);
        self.clear_status_if(crate::copy::QUANTUM_REMOVE_NOT_CONFIRMED);
        true
    }
}
