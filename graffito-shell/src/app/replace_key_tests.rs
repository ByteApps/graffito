//! The saved key is written over, or deleted, only after the question on screen
//! and the system prompt. Through the driver's own dispatch, on a key store item
//! of each test's own: every refusal leaves the item as it was. The same through
//! the real bridge is in `graffito-ffi/src/replace_key_tests.rs`.

use super::boot::{boot_state, BootOptions};
use super::boot_keys::{ScriptedQuantum, SCRIPTED_BOOT, SCRIPTED_PERSON, SCRIPTED_QUANTUM};
use super::key_state::SEED_ACCOUNT;
use super::person::PersonFor;
use super::*;
use crate::copy;
use crate::driver::Ctx;
use crate::*;

const SAVED: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const OTHER: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";

/// The account key of [`SAVED`]: watch-only.
fn watch_text() -> String {
    app_core::keyexport::export_formats(SAVED, Network::Regtest, 0, 0).unwrap().account_xpub.unwrap()
}

struct Phone {
    st: State,
    ctx: Ctx,
    account: &'static str,
}

impl Phone {
    /// Welcome after a launch that found [`SAVED`] and did not open it.
    fn new(can_ask: bool) -> Phone {
        let mut p = Phone::empty(can_ask);
        keychain::store_secret_protected(p.account, SAVED, false).unwrap();
        p.st.view.onboarding.saved_key_present = true;
        p.settle();
        p
    }

    /// The same with nothing saved.
    fn empty(can_ask: bool) -> Phone {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("graffito-replace-key-tests-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut st = boot_state(
            Arc::new(TestHost::new()),
            BootOptions {
                data_dir: Some(dir),
                network: Some("regtest".into()),
                can_ask_to_unlock: can_ask,
                asks_before_import: true,
                ..Default::default()
            },
        );
        st.view.ui.screen = Route::Onboarding;
        let account: &'static str = Box::leak(format!("replace-key-test-{n}").into_boxed_str());
        SEED_ACCOUNT.with(|a| a.set(Some(account)));
        SCRIPTED_PERSON.with(|s| *s.borrow_mut() = Some(Vec::new()));
        SCRIPTED_QUANTUM.with(|s| {
            *s.borrow_mut() = Some(ScriptedQuantum {
                prompts: false,
                asked: Vec::new(),
                item: Ok(None),
                reads: 0,
                store_err: None,
                removed: 0,
                keeps: false,
            })
        });
        let ctx = Ctx::stub(true, st.poster.clone());
        Phone { st, ctx, account }
    }

    fn settle(&mut self) {
        self.st.settle_screens();
        while !self.st.effects.is_empty() {
            for Effect::Invoke(a) in std::mem::take(&mut self.st.effects) {
                self.st.dispatch_action(a, &self.ctx);
            }
            self.st.settle_screens();
        }
    }

    fn tap(&mut self, a: impl Into<Action>) {
        self.st.dispatch_action(a.into(), &self.ctx);
        self.settle();
    }

    fn acknowledge(&mut self) {
        self.tap(OnboardingAction::CreateAcknowledgeReplace);
    }

    fn back(&mut self) {
        assert!(self.st.nav_back(&AtomicBool::new(false), &mut |_| {}));
        self.settle();
    }

    /// The reasons of the prompts so far.
    fn prompts(&self) -> Vec<&'static str> {
        SCRIPTED_PERSON.with(|s| s.borrow().clone().unwrap())
    }

    fn answer(&mut self, passed: bool) {
        let here = if passed { self.st.keys.material.here_after_prompt() } else { None };
        self.st.finish_person(here);
        self.settle();
    }

    fn away_and_back(&mut self) {
        self.st.keys.material.leave();
        self.settle();
        self.st.keys.material.come_back();
        self.settle();
    }

    fn saved(&self) -> Option<String> {
        keychain::load_secret_protected(self.account, "test").unwrap().map(|s| s.to_string())
    }

    #[track_caller]
    fn kept(&self, when: &str) {
        assert!(self.saved().as_deref() == Some(SAVED), "{when}: the saved key changed");
        assert!(self.st.ident.is_none() && !self.st.has_material(), "{when}: nothing was opened");
    }

    fn quiz_answer(&self) -> Secret {
        let phrase = self.st.keys.pending_mnemonic.as_ref().expect("staged words");
        let words: Vec<&str> = phrase.split(' ').collect();
        let answer: Vec<&str> = self.st.quiz_indices.iter().map(|i| words[*i]).collect();
        Secret::from(answer.join(" ").as_str())
    }

    fn submit_quiz(&mut self) {
        let answer = self.quiz_answer();
        self.tap(QuizAction::QuizSubmit(answer));
    }

    /// Confirm on the import screen, opened from Welcome.
    fn confirm(&mut self, text: &str) {
        if self.st.view.ui.screen == Route::Onboarding {
            self.tap(OnboardingAction::DoorImport);
            assert_eq!(self.st.view.ui.screen, Route::ImportKey, "import opens freely");
        }
        self.tap(ImportKeyAction::ImportConfirm(Secret::from(text)));
    }

    fn at(&self) -> Route {
        self.st.view.ui.screen
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        SEED_ACCOUNT.with(|a| a.set(None));
        SCRIPTED_PERSON.with(|s| *s.borrow_mut() = None);
        SCRIPTED_QUANTUM.with(|s| *s.borrow_mut() = None);
        let _ = keychain::delete_secret(self.account);
        let _ = std::fs::remove_dir_all(&self.st.data_dir);
    }
}

fn doors() -> [(OnboardingAction, Route); 5] {
    [
        (OnboardingAction::DoorCreateDevice(12), Route::BackupWords),
        (OnboardingAction::DoorCreateDice(12), Route::Dice),
        (OnboardingAction::DoorCreateDiceMixed, Route::Dice),
        (OnboardingAction::DoorCreateWithSalt(12), Route::BackupWords),
        (OnboardingAction::DoorCreate(12), Route::EntropySource),
    ]
}

// ---- create --------------------------------------------------------------------

#[test]
fn a_create_over_a_saved_key_needs_the_question_and_then_the_prompt() {
    for (door, lands) in doors() {
        let mut p = Phone::new(true);
        p.st.view.backup_words.entropy_salt = "my own randomness".into();
        p.tap(door.clone());
        assert_eq!((p.at(), p.prompts().len()), (Route::Onboarding, 0), "{door:?}: the question comes first");

        for refused in 1..=2 {
            p.acknowledge();
            let answers = p.st.welcome_answers;
            p.tap(door.clone());
            assert_eq!(p.prompts(), vec![copy::REPLACE_KEY_REASON; refused], "{door:?}");
            assert!(p.st.view.onboarding.welcome_busy && p.at() == Route::Onboarding, "{door:?}: it waits");
            assert!(p.st.keys.pending_mnemonic.is_none(), "{door:?}: no words yet");
            assert_eq!(p.st.welcome_answers, answers, "{door:?}: not answered yet");
            p.answer(false);
            assert_eq!((p.at(), p.st.view.ui.status.as_str()), (Route::Onboarding, copy::KEY_NOT_REPLACED));
            assert!(!p.st.view.onboarding.welcome_busy && p.st.welcome_answers == answers + 1, "{door:?}");
            assert!(p.st.view.onboarding.saved_key_present, "{door:?}: its door stays");
            p.kept("cancelled");
            p.tap(door.clone());
            assert_eq!((p.at(), p.prompts().len()), (Route::Onboarding, refused), "{door:?}: the question again");
        }
        p.acknowledge();
        p.tap(door.clone());
        p.answer(true);
        assert_eq!(p.at(), lands, "{door:?}");
        assert!(p.st.view.ui.status.is_empty() && !p.st.view.onboarding.welcome_busy, "{door:?}");
        p.kept("passed, and nothing written yet");
    }
}

#[test]
fn one_prompt_covers_the_create_to_the_end_of_the_quiz() {
    let mut p = Phone::new(true);
    p.acknowledge();
    p.tap(OnboardingAction::DoorCreateDevice(12));
    p.answer(true);
    p.tap(BackupWordsAction::RegenerateWords);
    p.tap(BackupWordsAction::BackupContinue);
    let phrase = p.st.keys.pending_mnemonic.clone().unwrap();
    p.submit_quiz();
    assert_eq!((p.at(), p.prompts().len()), (Route::Notebooks, 1));
    assert!(p.saved().as_deref() == Some(phrase.as_str()));
    assert!(p.st.keys.person_pass.is_none() && p.st.create_replace_ack == CreateReplaceAck::None, "used up");
}

/// The app was away during the quiz: a prompt again, and never the words lost.
#[test]
fn a_permission_ends_in_the_background_and_the_quiz_asks_again() {
    let mut p = Phone::new(true);
    p.acknowledge();
    p.tap(OnboardingAction::DoorCreateDevice(12));
    p.answer(true);
    p.tap(BackupWordsAction::BackupContinue);
    let phrase = p.st.keys.pending_mnemonic.clone().unwrap();
    p.away_and_back();
    for refused in [true, false] {
        p.submit_quiz();
        assert_eq!(p.at(), Route::Quiz, "it waits");
        p.kept("the permission is gone");
        p.answer(!refused);
        assert!(!refused || p.st.keys.pending_mnemonic.as_deref() == Some(&*phrase), "the words stay");
        if refused {
            assert_eq!((p.at(), p.st.view.ui.status.as_str()), (Route::Quiz, copy::KEY_NOT_REPLACED));
            p.kept("cancelled at the quiz");
        }
    }
    assert_eq!((p.at(), p.prompts().len()), (Route::Notebooks, 3));
    assert!(p.saved().as_deref() == Some(phrase.as_str()));
}

/// The phone's own PIN screen stops the app. Back before the answer counts; an
/// answer for an app that is not there, or that left again, does not.
#[test]
fn a_prompt_that_stops_the_app_still_counts_at_the_return() {
    for (left_again, lands) in [(false, Route::BackupWords), (true, Route::Onboarding)] {
        let mut p = Phone::new(true);
        p.acknowledge();
        p.tap(OnboardingAction::DoorCreateDevice(12));
        p.away_and_back();
        let here = p.st.keys.material.here_after_prompt();
        if left_again {
            p.away_and_back();
        }
        p.st.finish_person(here);
        p.settle();
        assert_eq!(p.at(), lands, "left again: {left_again}");
        assert!(p.prompts().len() == 1 && !p.st.prompt_is_up(), "left again: {left_again}: no second prompt by itself");
        p.kept("no write at the door");
    }
    let cell = SeedCell::default();
    cell.leave();
    assert_eq!(cell.wait_here(std::time::Duration::ZERO), None, "still away");
}

// ---- import --------------------------------------------------------------------

#[test]
fn an_import_over_a_saved_key_needs_the_question_and_then_the_prompt() {
    let mut p = Phone::new(true);
    p.acknowledge(); // about a create, on Welcome
    p.confirm(OTHER);
    assert_eq!((p.at(), p.prompts().len()), (Route::ImportKey, 0), "the question comes first");
    assert_eq!(p.st.view.import_key.import_notice, copy::SAVED_KEY_STAYS);
    p.kept("not asked");
    p.acknowledge();
    p.confirm("not a key at all");
    assert_eq!(p.prompts().len(), 0, "no prompt for text that is no key");

    p.confirm(OTHER);
    assert_eq!((p.at(), p.prompts()), (Route::ImportKey, vec![copy::REPLACE_KEY_REASON]));
    p.confirm(OTHER); // a double tap
    assert_eq!(p.prompts().len(), 1, "never two prompts");
    p.kept("the prompt is up");
    p.answer(false);
    assert_eq!((p.at(), p.st.view.import_key.import_notice.as_str()), (Route::ImportKey, copy::KEY_NOT_REPLACED));
    p.kept("cancelled");
    p.confirm(OTHER);
    assert_eq!(p.prompts().len(), 1, "the question again");

    p.acknowledge();
    p.confirm(OTHER);
    p.answer(true);
    assert_eq!((p.at(), p.saved().as_deref() == Some(OTHER)), (Route::Notebooks, true));
    assert!(p.st.keys.person_pass.is_none() && p.st.create_replace_ack == CreateReplaceAck::None, "used up");
}

/// The answer comes after the user went elsewhere, or for another text.
#[test]
fn a_late_answer_writes_nothing() {
    type Leave = fn(&mut Phone);
    let ways: [(&str, Leave, Route); 3] = [
        ("back", |p| p.back(), Route::Onboarding),
        ("back and in again", |p| { p.back(); p.tap(OnboardingAction::DoorImport) }, Route::ImportKey),
        ("another text", |p| p.tap(ImportKeyAction::ImportChanged(Secret::from("abandon"))), Route::ImportKey),
    ];
    for (what, leave, at) in ways {
        let mut p = Phone::new(true);
        p.tap(OnboardingAction::DoorImport);
        p.acknowledge();
        p.confirm(OTHER);
        leave(&mut p);
        assert!(p.st.prompt_is_up(), "{what}: no second prompt over it");
        // Nor the restore's own.
        if at == Route::Onboarding {
            assert!(!p.st.begin_restore_saved_key(), "{what}");
        }
        let notice = |p: &Phone| p.st.view.import_key.import_notice.clone();
        if what == "another text" {
            assert_eq!(notice(&p), copy::KEY_NOT_REPLACED, "{what}: it says so");
        }
        p.answer(true);
        assert_eq!(p.at(), at, "{what}");
        if what == "another text" {
            assert_eq!(notice(&p), copy::KEY_NOT_REPLACED, "{what}: until the next change");
            p.tap(ImportKeyAction::ImportChanged(Secret::from("abandon ab")));
            assert_eq!(notice(&p), "");
        }
        p.kept(what);
        assert!(p.st.keys.person_pass.is_none(), "{what}: nor does it leave a permission");
        assert!(!p.st.prompt_is_up() && p.st.create_replace_ack == CreateReplaceAck::None, "{what}");
    }
}

// ---- what a permission is bound to -----------------------------------------------

#[test]
fn leaving_for_welcome_or_a_restore_ends_the_permission() {
    let mut p = Phone::new(true);
    p.acknowledge();
    p.tap(OnboardingAction::DoorCreateDevice(12));
    p.answer(true);
    p.back();
    assert_eq!(p.at(), Route::Onboarding);
    p.tap(OnboardingAction::DoorCreateDevice(12));
    assert_eq!((p.at(), p.prompts().len()), (Route::Onboarding, 1), "the question again");

    // An answer to the question alone ends with a restore and at the import too.
    for restore in [false, true] {
        p.acknowledge();
        assert_eq!(p.st.create_replace_ack, CreateReplaceAck::SavedWallet);
        if restore {
            assert!(p.st.begin_restore_saved_key());
            p.st.finish_restore(Err("cancelled".into()));
        } else {
            p.tap(OnboardingAction::DoorImport);
        }
        assert!(p.st.keys.person_pass.is_none() && p.st.create_replace_ack == CreateReplaceAck::None);
        if !restore {
            p.back();
        }
    }
    p.kept("nothing was written");
}

/// The prompt was passed, and then the door itself refused, or its handler
/// failed: no permission stays behind on Welcome.
#[test]
fn a_door_that_refuses_by_itself_leaves_no_permission() {
    for (door, panics) in [
        (OnboardingAction::DoorCreateDevice(13), false),
        (OnboardingAction::DoorCreateDice(13), false),
        (OnboardingAction::DoorCreateWithSalt(12), false), // no text of one's own
        (OnboardingAction::DoorCreateDevice(12), true),
    ] {
        let mut p = Phone::new(true);
        p.acknowledge();
        p.tap(door.clone());
        if panics {
            PANIC_NEXT_WELCOME_HANDLER.with(|f| f.set(true));
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.answer(true)));
            assert!(r.is_err());
            p.settle();
        } else {
            p.answer(true);
            assert!(!p.st.view.ui.status.is_empty(), "{door:?}: the door's own line stays");
        }
        assert_eq!(p.at(), Route::Onboarding, "{door:?}");
        assert!(p.st.keys.person_pass.is_none(), "{door:?}: a permission is left");
        p.tap(OnboardingAction::DoorCreateDevice(12));
        assert_eq!((p.at(), p.prompts().len()), (Route::Onboarding, 1), "{door:?}: the question again");
        p.acknowledge();
        p.tap(OnboardingAction::DoorCreateDevice(12));
        assert_eq!((p.at(), p.prompts().len()), (Route::Onboarding, 2), "{door:?}: and the prompt");
        p.kept("nothing was written");
    }
}

/// The key store loses the saved key while the new words are being written
/// down: the question was answered, so the quiz still ends the create. Anywhere
/// else the lost key has its own question.
#[test]
fn a_key_lost_during_the_quiz_does_not_strand_the_written_words() {
    let lose = |p: &mut Phone| {
        p.st.apply_reveal_private(Err(keychain::KEY_LOST.to_string())); // a late answer
        p.settle();
        assert!(p.st.view.onboarding.key_lost);
    };
    // While the door's permission holds, after the app was away, and with the
    // quiz's own prompt up.
    for (away, prompt_up) in [(false, false), (true, false), (true, true)] {
        let mut p = Phone::new(true);
        p.acknowledge();
        p.tap(OnboardingAction::DoorCreateDevice(12));
        p.answer(true);
        p.tap(BackupWordsAction::BackupContinue);
        let phrase = p.st.keys.pending_mnemonic.clone().unwrap();
        if away {
            p.away_and_back();
        }
        if prompt_up {
            p.submit_quiz();
        }
        lose(&mut p);
        if prompt_up {
            p.answer(true);
            assert_eq!((p.at(), p.st.view.ui.status.as_str()), (Route::Quiz, copy::KEY_NOT_REPLACED), "about another state");
            p.kept("a late answer");
        }
        p.submit_quiz();
        assert_eq!(p.at(), Route::Notebooks, "away={away} prompt={prompt_up}: {}", p.st.view.ui.status);
        assert!(p.saved().as_deref() == Some(phrase.as_str()));
    }

    // Welcome and Import: an answer from before does not cover it.
    let mut p = Phone::new(true);
    p.acknowledge();
    lose(&mut p);
    p.tap(OnboardingAction::DoorCreateDevice(12));
    assert_eq!((p.at(), p.prompts().len()), (Route::Onboarding, 0));
    p.tap(OnboardingAction::DoorImport);
    p.st.create_replace_ack = CreateReplaceAck::SavedWallet;
    p.confirm(OTHER);
    assert_eq!(p.at(), Route::ImportKey);
    p.kept("the question of a lost key was not answered");
    // Nor does the quiz without any answer.
    let mut p = Phone::empty(true);
    p.tap(OnboardingAction::DoorCreateDevice(12));
    p.tap(BackupWordsAction::BackupContinue);
    lose(&mut p);
    p.submit_quiz();
    assert_eq!(p.at(), Route::Quiz);
}

/// Past every door: the write itself refuses.
#[test]
fn a_direct_write_is_refused_and_a_permission_is_good_for_one() {
    let mut p = Phone::new(true);
    let write = |p: &mut Phone, text: &str| {
        let (config, account) = (std::fs::read(p.st.data_dir.join("config.json")).ok(), (p.st.account, p.st.nb_index));
        let r = p.st.activate_at(3, 4, text, SeedSource::Save);
        if r.is_err() {
            assert!(config == std::fs::read(p.st.data_dir.join("config.json")).ok(), "the config was written");
            assert_eq!((p.st.account, p.st.nb_index), account);
        }
        r
    };
    assert_eq!(write(&mut p, OTHER).unwrap_err(), copy::SAVED_KEY_STAYS);
    p.kept("no answer to the question");
    p.acknowledge();
    assert_eq!(write(&mut p, OTHER).unwrap_err(), copy::KEY_NOT_REPLACED);
    p.kept("no prompt");
    p.st.pass_person_for_test(PersonFor::EraseKeys);
    assert_eq!(write(&mut p, OTHER).unwrap_err(), copy::KEY_NOT_REPLACED);
    p.kept("the permission of an erase");

    // Each change of what it was about ends it.
    type Change = fn(&mut State);
    let changes: [(&str, Change); 3] = [
        ("away", |st| { st.keys.material.leave(); st.keys.material.come_back(); }),
        ("another wallet", |st| st.wallet_gen += 1),
        ("a failed write", |st| st.seed_store_failures += 1),
    ];
    for (what, change) in changes {
        p.st.pass_person_for_test(PersonFor::ReplaceKey);
        change(&mut p.st);
        assert_eq!(write(&mut p, OTHER).unwrap_err(), copy::KEY_NOT_REPLACED, "{what}");
        p.kept(what);
        assert!(p.st.keys.person_pass.is_none(), "{what}: used up");
    }
    p.st.pass_person_for_test(PersonFor::ReplaceKey);
    write(&mut p, OTHER).unwrap();
    assert!(p.saved().as_deref() == Some(OTHER));

    // The open wallet's own key again is no replacement; another one is.
    p.st.store_seed(OTHER).expect("the same key");
    assert_eq!(write(&mut p, SAVED).unwrap_err(), copy::SAVED_KEY_STAYS);
    assert!(p.saved().as_deref() == Some(OTHER) && p.st.opens_this_wallet(OTHER));
}

/// The boot check has not said yet what is saved.
#[test]
fn nothing_is_written_while_the_boot_check_runs() {
    let mut p = Phone::new(true);
    p.st.view.onboarding.saved_key_present = false;
    SCRIPTED_BOOT.with(|s| *s.borrow_mut() = Some(Vec::new()));
    p.st.begin_boot_saved_key_check();
    p.settle();
    p.acknowledge();
    p.tap(OnboardingAction::DoorCreateDevice(12));
    p.tap(ImportKeyAction::ImportConfirm(Secret::from(OTHER)));
    assert!(p.st.activate(OTHER, true).is_err());
    assert_eq!(p.prompts().len(), 0);
    p.kept("the boot check runs");
    // The door shows already while the unlock is tried again at a return.
    p.st.view.onboarding.saved_key_present = true;
    p.acknowledge();
    p.tap(OnboardingAction::DoorCreateDevice(12));
    assert_eq!((p.prompts().len(), p.st.view.ui.status.as_str()), (0, copy::BOOT_CHECK_PENDING_STATUS));
    p.kept("the boot unlock has a prompt of its own");
    SCRIPTED_BOOT.with(|s| *s.borrow_mut() = None);
}

// ---- nobody is locked out ---------------------------------------------------------

/// No screen lock, or a saved key that can not be opened: the question alone.
#[test]
fn without_a_lock_or_with_a_lost_key_the_question_is_enough() {
    for lost in [false, true] {
        let start = || {
            let mut p = Phone::new(lost);
            if lost {
                p.st.view.onboarding.saved_key_present = false;
                p.st.view.onboarding.set_key_lost();
            }
            p.settle();
            p
        };
        let mut p = start();
        p.tap(OnboardingAction::DoorCreateDevice(12));
        assert_eq!(p.at(), Route::Onboarding, "lost={lost}: the question is still needed");
        p.acknowledge();
        p.tap(OnboardingAction::DoorCreateDevice(12));
        p.tap(BackupWordsAction::BackupContinue);
        p.away_and_back();
        p.submit_quiz();
        assert_eq!((p.at(), p.prompts().len()), (Route::Notebooks, 0), "lost={lost}");
        assert!(p.saved().as_deref() != Some(SAVED));

        let mut p = start();
        p.confirm(OTHER);
        p.kept("import without the question");
        assert_eq!(p.st.view.import_key.import_notice, copy::SAVED_KEY_STAYS, "lost={lost}");
        assert_eq!(p.st.may_store_seed(OTHER).unwrap_err(), copy::SAVED_KEY_STAYS, "lost={lost}");
        assert_eq!(p.at(), Route::ImportKey, "lost={lost}");
        p.acknowledge();
        p.confirm(OTHER);
        assert_eq!((p.at(), p.prompts().len()), (Route::Notebooks, 0), "lost={lost}");
        assert!(p.saved().as_deref() == Some(OTHER) && !p.st.view.onboarding.key_lost);
    }
}

#[test]
fn with_nothing_saved_nothing_is_asked() {
    let mut p = Phone::empty(true);
    p.confirm(OTHER);
    assert_eq!((p.at(), p.prompts().len()), (Route::Notebooks, 0));
    let mut p = Phone::empty(true);
    p.tap(OnboardingAction::DoorCreateDevice(12));
    p.tap(BackupWordsAction::BackupContinue);
    p.submit_quiz();
    assert_eq!((p.at(), p.prompts().len()), (Route::Notebooks, 0));
}

/// The setting for the launch has no say here.
#[test]
fn it_asks_with_ask_to_unlock_off_too() {
    let mut p = Phone::new(true);
    p.st.ask_to_unlock_saved = Some(false);
    p.acknowledge();
    p.tap(OnboardingAction::DoorCreateDevice(12));
    assert_eq!((p.at(), p.prompts().len()), (Route::Onboarding, 1));
}

/// A front end whose import screen has no question yet imports as before; its
/// creates, which have one, still need it.
#[test]
fn a_front_end_without_the_import_question_still_imports() {
    let mut p = Phone::new(false);
    p.st.asks_before_import = false;
    p.tap(OnboardingAction::DoorCreateDevice(12));
    p.kept("a create without the question");
    p.tap(OnboardingAction::DoorImport);
    FAIL_NEXT_SEED_STORE.with(|f| f.set(true));
    p.confirm(OTHER);
    assert!(p.at() == Route::ImportKey && p.st.create_replace_ack == CreateReplaceAck::None);
    p.confirm(OTHER);
    assert_eq!((p.at(), p.saved().as_deref() == Some(OTHER)), (Route::Notebooks, true));
}

// ---- the questions of an import --------------------------------------------------

/// Three words over and over, with the checksum right.
const REPEATED: &str = "zebra ocean zebra ladder ocean zebra ladder zebra ocean zebra ladder absent";

/// Random words of this run: nothing to ask about.
fn fresh() -> String {
    app_core::identity::generate_mnemonic(12).unwrap().to_string()
}

impl Phone {
    /// The front end shows the questions. That alone is enough.
    fn that_asks(mut self) -> Phone {
        self.st.asks_before_import = false;
        self.st.asks_import_questions = true;
        self
    }

    /// The import screen with `text` typed.
    fn type_in(&mut self, text: &str) {
        self.tap(OnboardingAction::DoorImport);
        crate::ViewInput::ImportText(Secret::from(text)).apply(&mut self.st.view);
        self.tap(ImportKeyAction::ImportChanged(Secret::from(text)));
        assert!(self.st.view.import_key.import_ready, "{}", self.st.view.import_key.import_feedback);
    }

    /// Confirm what is in the field, as the screens do.
    fn confirm_field(&mut self) {
        let text = self.st.view.import_key.import_text.clone();
        self.tap(ImportKeyAction::ImportConfirm(text));
    }

    fn question(&self) -> ImportQuestion {
        let (u, held) = (&self.st.view.ui, self.st.keys.import_asked.is_some());
        assert_eq!(held, u.import_question != ImportQuestion::None, "held and shown together");
        assert!(held != u.import_question_title.is_empty() && held != u.import_question_text.is_empty());
        assert_eq!(crate::open_modals(&self.st.view).contains(&Modal::ImportQuestion), held);
        u.import_question
    }

    fn yes(&mut self, q: ImportQuestion) {
        self.tap(UiAction::ImportQuestionAccept(q));
    }

    fn field(&self) -> &str {
        self.st.view.import_key.import_text.as_str()
    }
}

#[test]
fn a_known_or_repeating_phrase_is_asked_about_and_yes_imports_it() {
    for (text, question, title) in [
        (OTHER, ImportQuestion::PublishedPhrase, copy::IMPORT_PUBLISHED_TITLE),
        (REPEATED, ImportQuestion::RepeatedWords, copy::IMPORT_REPEATED_TITLE),
    ] {
        let mut p = Phone::empty(true).that_asks();
        p.type_in(text);
        p.confirm_field();
        assert_eq!((p.question(), p.at(), p.field()), (question, Route::ImportKey, text));
        assert_eq!(p.st.view.ui.import_question_title, title);
        assert!(p.saved().is_none() && p.st.ident.is_none(), "nothing before the answer");
        // The answer to another question is none to this one.
        for other in [ImportQuestion::None, ImportQuestion::ReplaceKey] {
            p.yes(other);
            assert_eq!((p.question(), p.at()), (question, Route::ImportKey), "{other:?}");
        }
        p.yes(question);
        assert_eq!((p.at(), p.question(), p.prompts().len()), (Route::Notebooks, ImportQuestion::None, 0));
        assert!(p.saved().as_deref() == Some(text) && p.field().is_empty());
        p.yes(question); // a late second tap
        assert_eq!(p.at(), Route::Notebooks);
    }
}

#[test]
fn a_phrase_is_asked_about_however_it_came_in() {
    type Way = fn(&mut Phone, &TestHost);
    let ways: [(&str, Way); 4] = [
        ("typed", |p, _| p.type_in(OTHER)),
        ("pasted", |p, h| {
            h.set_clipboard(&format!("  {OTHER}\n"));
            p.tap(ImportKeyAction::PasteImport);
        }),
        ("file", |p, h| {
            h.next_pick(OTHER);
            p.tap(ImportKeyAction::ImportFile);
        }),
        ("scan", |p, _| {
            p.tap(ImportKeyAction::ImportScan);
            let m = bip39::Mnemonic::parse(OTHER).unwrap();
            let code = app_core::seedqr::encode_compact(&m);
            let fed = crate::scan::ScanRouter::new(crate::ScanPurpose::ImportKey).feed(&code);
            let Ok(crate::scan::Fed::Done(o)) = fed else { panic!("one code is enough") };
            o.apply(&mut p.st);
            p.settle();
        }),
    ];
    for (way, bring) in ways {
        let mut p = Phone::empty(false).that_asks();
        let host = Arc::new(TestHost::new());
        p.st.host = host.clone();
        p.tap(OnboardingAction::DoorImport);
        bring(&mut p, &host);
        assert_eq!(p.field().trim(), OTHER, "{way}");
        p.confirm_field();
        assert_eq!((p.question(), p.at()), (ImportQuestion::PublishedPhrase, Route::ImportKey), "{way}");
        assert!(p.saved().is_none(), "{way}");
    }
}

#[test]
fn other_keys_and_ordinary_phrases_are_not_asked_about() {
    let f = app_core::keyexport::export_formats(SAVED, Network::Regtest, 0, 0).unwrap();
    let hex = "0000000000000000000000000000000000000000000000000000000000000001".to_string();
    let keys = [("words", fresh()), ("hex", hex), ("account key", f.account_xpub.unwrap())];
    for (what, text) in keys {
        let mut p = Phone::empty(false).that_asks();
        p.type_in(&text);
        p.confirm_field();
        assert_eq!(p.question(), ImportQuestion::None, "{what}");
        assert!(p.st.ident.is_some() && p.at() != Route::ImportKey, "{what}: {}", p.st.view.import_key.import_feedback);
    }
}

/// The screens of today: no question they could not answer.
#[test]
fn a_front_end_that_does_not_know_the_question_imports_as_before() {
    for text in [OTHER, REPEATED] {
        for (can_ask, asks) in [(false, false), (false, true), (true, true)] {
            let mut p = Phone::empty(can_ask);
            p.st.asks_before_import = asks;
            p.type_in(text);
            p.confirm_field();
            assert_eq!((p.question(), p.at()), (ImportQuestion::None, Route::Notebooks));
            assert!(p.saved().as_deref() == Some(text));
        }
    }
    // Over a saved key, the line it knows.
    let mut p = Phone::new(false);
    p.type_in(OTHER);
    p.confirm_field();
    assert_eq!((p.question(), p.st.view.import_key.import_notice.as_str()), (ImportQuestion::None, copy::SAVED_KEY_STAYS));
    p.kept("not asked");
}

#[test]
fn the_phrase_then_the_saved_key_then_the_prompt() {
    let mut p = Phone::new(true).that_asks();
    p.type_in(OTHER);
    p.confirm_field();
    assert_eq!((p.question(), p.prompts().len()), (ImportQuestion::PublishedPhrase, 0));
    p.yes(ImportQuestion::PublishedPhrase);
    assert_eq!((p.question(), p.prompts().len()), (ImportQuestion::ReplaceKey, 0));
    assert_eq!(p.st.view.ui.import_question_title, copy::SAVED_WALLET_REPLACE_TITLE);
    assert_eq!(p.st.view.ui.import_question_text, copy::SAVED_WALLET_REPLACE_WARNING);
    // The second tap of a double tap does not answer the next question.
    p.yes(ImportQuestion::PublishedPhrase);
    assert_eq!((p.question(), p.prompts().len()), (ImportQuestion::ReplaceKey, 0));
    p.kept("one of two answers");
    p.yes(ImportQuestion::ReplaceKey);
    assert_eq!((p.question(), p.prompts()), (ImportQuestion::None, vec![copy::REPLACE_KEY_REASON]));
    p.kept("before the prompt is answered");
    // A second Confirm while the prompt is up opens nothing over it.
    p.confirm_field();
    assert_eq!((p.question(), p.prompts().len()), (ImportQuestion::None, 1));
    p.answer(true);
    assert_eq!((p.at(), p.prompts().len()), (Route::Notebooks, 1), "nothing is asked twice");
    assert!(p.saved().as_deref() == Some(OTHER));
}

#[test]
fn a_cancelled_prompt_starts_with_the_first_question_again() {
    let mut p = Phone::new(true).that_asks();
    p.type_in(OTHER);
    for n in 1..=2 {
        p.confirm_field();
        p.yes(ImportQuestion::PublishedPhrase);
        p.yes(ImportQuestion::ReplaceKey);
        p.answer(false);
        assert_eq!((p.question(), p.prompts().len(), p.at()), (ImportQuestion::None, n, Route::ImportKey));
        assert_eq!((p.field(), p.st.view.import_key.import_notice.as_str()), (OTHER, copy::KEY_NOT_REPLACED));
        p.kept("not confirmed");
    }
}

/// A key with nothing to say about itself still asks before the saved one goes,
/// and the wallet's own words saved again replace nothing.
#[test]
fn only_the_replace_question_for_another_key() {
    let words = fresh();
    let mut p = Phone::new(false).that_asks();
    p.type_in(&words);
    p.confirm_field();
    assert_eq!(p.question(), ImportQuestion::ReplaceKey);
    p.kept("not answered");
    p.yes(ImportQuestion::ReplaceKey);
    assert!(p.at() == Route::Notebooks && p.saved().as_deref() == Some(words.as_str()));
    assert!(p.prompts().is_empty(), "nobody can be asked on this phone");
    // A failed write leaves no answer behind.
    let mut p = Phone::new(false).that_asks();
    p.type_in(&words);
    p.confirm_field();
    FAIL_NEXT_SEED_STORE.with(|f| f.set(true));
    p.yes(ImportQuestion::ReplaceKey);
    p.confirm_field();
    assert_eq!(p.question(), ImportQuestion::ReplaceKey);
}

/// A yes is for the import it was given to. When that one stops at a line, the
/// next key is asked about again.
#[test]
fn a_yes_does_not_outlive_its_import() {
    type Set = fn(&mut State, bool);
    let stops: [(&str, Set, &str); 2] = [
        ("a prompt of something else", |st, on| st.keys.reveal_asked = on, copy::WELCOME_BUSY_STATUS),
        ("the boot check", |st, on| st.boot_check_pending = on, copy::BOOT_CHECK_PENDING_STATUS),
    ];
    for (why, set, line) in stops {
        let mut p = Phone::new(true).that_asks();
        p.type_in(&fresh());
        p.confirm_field();
        assert_eq!(p.question(), ImportQuestion::ReplaceKey, "{why}");
        set(&mut p.st, true);
        p.yes(ImportQuestion::ReplaceKey);
        assert_eq!((p.question(), p.st.view.import_key.import_notice.as_str()), (ImportQuestion::None, line), "{why}");
        set(&mut p.st, false);
        // In the field itself: the door would start over by itself.
        let other = fresh();
        crate::ViewInput::ImportText(Secret::from(other.as_str())).apply(&mut p.st.view);
        p.tap(ImportKeyAction::ImportChanged(Secret::from(other.as_str())));
        p.confirm_field();
        assert_eq!((p.question(), p.prompts().len()), (ImportQuestion::ReplaceKey, 0), "{why}");
        p.kept(why);
    }
}

/// A second Confirm while this import's own prompt is up takes nothing from it.
#[test]
fn a_second_confirm_leaves_the_yes_to_the_waiting_import() {
    let words = fresh();
    let mut p = Phone::new(true).that_asks();
    p.type_in(&words);
    p.confirm_field();
    p.yes(ImportQuestion::ReplaceKey);
    p.confirm_field();
    assert_eq!((p.question(), p.prompts().len()), (ImportQuestion::None, 1));
    p.answer(true);
    assert_eq!((p.at(), p.question(), p.prompts().len()), (Route::Notebooks, ImportQuestion::None, 1));
    assert!(p.saved().as_deref() == Some(words.as_str()));
}

/// Every way out wipes the question with its text, and takes no answer along.
#[test]
fn every_way_out_closes_the_question() {
    type Out = fn(&mut Phone);
    let ways: [(&str, Out, Route, bool); 9] = [
        ("cancel", |p| p.tap(UiAction::ImportQuestionCancel), Route::ImportKey, true),
        ("back", |p| p.back(), Route::ImportKey, true),
        ("background", |p| p.away_and_back(), Route::ImportKey, true),
        ("typing", |p| {
            crate::ViewInput::ImportText("aband".into()).apply(&mut p.st.view);
            p.tap(ImportKeyAction::ImportChanged("aband".into()));
        }, Route::ImportKey, false),
        ("paste", |p| p.tap(ImportKeyAction::PasteImport), Route::ImportKey, true),
        ("file", |p| p.tap(ImportKeyAction::ImportFile), Route::ImportKey, true),
        ("scan", |p| p.tap(ImportKeyAction::ImportScan), Route::ImportKey, true),
        ("back twice", |p| { p.back(); p.back() }, Route::Onboarding, true),
        ("erase", |p| { p.st.view.ui.show_reset_confirm = true; p.tap(ModalsAction::ResetIdentity) }, Route::Onboarding, false),
    ];
    for (way, out, lands, text_stays) in ways {
        for question in [ImportQuestion::PublishedPhrase, ImportQuestion::ReplaceKey] {
            let mut p = Phone::new(false).that_asks();
            p.type_in(OTHER);
            p.confirm_field();
            if question == ImportQuestion::ReplaceKey {
                p.yes(ImportQuestion::PublishedPhrase);
            }
            assert_eq!(p.question(), question, "{way}");
            out(&mut p);
            assert!(p.st.keys.import_asked.is_none(), "{way}: its text is gone");
            assert_eq!((p.question(), p.at()), (ImportQuestion::None, lands), "{way}");
            assert_eq!(p.field() == OTHER, text_stays, "{way}: the text in the field");
            // A yes that comes late does nothing.
            p.yes(question);
            assert!(p.st.ident.is_none() && p.at() == lands, "{way}: a late yes");
            if way != "erase" {
                p.kept(way);
                p.st.view.ui.scanning = false;
                p.type_in(OTHER);
                p.confirm_field();
                assert_eq!(p.question(), ImportQuestion::PublishedPhrase, "{way}: asked from the start again");
            }
        }
    }
}

/// Leaving for another screen by any route, not only by back.
#[test]
fn the_question_does_not_outlive_its_screen() {
    let mut p = Phone::empty(false).that_asks();
    p.type_in(OTHER);
    p.confirm_field();
    assert_eq!(p.question(), ImportQuestion::PublishedPhrase);
    p.st.dispatch_action(UiAction::OpenNotebooks.into(), &p.ctx);
    p.settle();
    assert_ne!(p.at(), Route::ImportKey);
    assert_eq!(p.question(), ImportQuestion::None);
}

/// The text of a question is in no view text but the field, which is a secret.
#[test]
fn the_question_names_no_word() {
    for text in [OTHER, REPEATED] {
        let mut p = Phone::new(false).that_asks();
        p.type_in(text);
        p.confirm_field();
        let shown = format!("{:?} {:?}", p.st.view, UiAction::ImportQuestionAccept(p.question()));
        for word in ["legal", "winner", "sausage", "zebra", "ocean", "ladder"] {
            assert!(!shown.contains(word), "{word}");
        }
    }
}

// ---- erase ------------------------------------------------------------------------

impl Phone {
    /// Settings of the open [`SAVED`], or of its account key.
    fn open(can_ask: bool, text: &str) -> Phone {
        let mut p = Phone::empty(can_ask);
        p.confirm(text);
        assert!(p.st.ident.is_some(), "{:?}", p.st.view.import_key.import_feedback);
        p.tap(UiAction::SelectTab(ShellTab::Settings));
        p
    }

    fn erase(&mut self) {
        self.tap(UiAction::OpenResetConfirm);
        self.tap(ModalsAction::ResetIdentity);
    }

    /// What an erase deletes: the saved text, and the files.
    fn all(&self) -> (Option<String>, Vec<(String, Vec<u8>)>) {
        let entries = std::fs::read_dir(&self.st.data_dir).unwrap().map(|e| e.unwrap());
        let mut files: Vec<_> =
            entries.map(|e| (e.file_name().into_string().unwrap(), std::fs::read(e.path()).unwrap())).collect();
        files.sort();
        (self.saved(), files)
    }

    fn erased(&self) -> bool {
        let (saved, files) = self.all();
        saved.is_none() && self.st.ident.is_none() && !files.iter().any(|(n, _)| n.starts_with("store-") || n.starts_with("notebooks-"))
    }
}

fn quantum_deletes() -> usize {
    SCRIPTED_QUANTUM.with(|s| s.borrow().as_ref().unwrap().removed)
}

#[test]
fn an_erase_waits_for_the_prompt_and_a_cancel_changes_nothing() {
    let mut p = Phone::open(true, SAVED);
    p.st.ask_to_unlock_saved = Some(false);
    let before = p.all();
    for ask in 1..=2 {
        p.erase();
        p.tap(ModalsAction::ResetIdentity); // a double tap
        assert_eq!(p.prompts(), vec![copy::ERASE_KEYS_REASON; ask]);
        assert!(p.all() == before && !p.st.view.ui.show_reset_confirm, "nothing before the answer");
        p.answer(false);
        assert_eq!((p.at(), p.st.view.ui.status.as_str()), (Route::Settings, copy::KEYS_NOT_ERASED));
        assert!(p.all() == before && p.st.has_material() && quantum_deletes() == 0, "a cancel changes nothing");
    }
    p.erase();
    p.answer(true);
    assert!(p.erased() && p.at() == Route::Onboarding && p.st.view.ui.status.is_empty());
    assert!(p.st.keys.person_pass.is_none() && quantum_deletes() == 1);
}

/// It is about what was tapped in Settings, so it does not go along to the notes or the wallet.
#[test]
fn the_line_about_an_erase_stays_in_settings() {
    type Leave = fn(&mut Phone);
    let ways: [(&str, Leave, Route); 3] = [
        ("Notes", |p| p.tap(UiAction::SelectTab(ShellTab::Notes)), Route::Notebooks),
        ("Wallet", |p| p.tap(UiAction::SelectTab(ShellTab::Wallet)), Route::Coins),
        ("back", |p| p.back(), Route::Notebooks),
    ];
    for (way, leave, lands) in ways {
        let mut p = Phone::open(true, SAVED);
        p.erase();
        p.answer(false);
        assert_eq!(p.st.view.ui.status, copy::KEYS_NOT_ERASED);
        leave(&mut p);
        assert_eq!((p.at(), p.st.view.ui.status.as_str()), (lands, ""), "{way}");
    }
}

#[test]
fn zz_probe() {
    type Leave = fn(&mut Phone);
    let ways: [(&str, Leave); 6] = [
        ("pq", |p| p.tap(SettingsAction::OpenPqKeys)),
        ("info", |p| p.tap(SettingsAction::OpenInfo("about".into()))),
        ("info+back", |p| { p.tap(SettingsAction::OpenInfo("about".into())); p.back(); }),
        ("chunk", |p| p.tap(SettingsAction::SetChunk("80".into()))),
        ("question", |p| p.tap(UiAction::OpenResetConfirm)),
        ("sweep", |p| p.tap(SettingsAction::SweepOpen)),
    ];
    for (way, leave) in ways {
        let mut p = Phone::open(true, SAVED);
        p.erase();
        p.answer(false);
        leave(&mut p);
        eprintln!("PROBE {way}: {:?} {:?}", p.at(), p.st.view.ui.status);
    }
}

/// Left, away, or another wallet by the time of the answer.
#[test]
fn a_late_answer_erases_nothing() {
    type Leave = fn(&mut Phone);
    let ways: [(&str, Leave); 4] = [
        ("another tab", |p| p.tap(UiAction::SelectTab(ShellTab::Notes))),
        ("there and back", |p| {
            p.tap(UiAction::SelectTab(ShellTab::Notes));
            p.tap(UiAction::SelectTab(ShellTab::Settings));
        }),
        ("another wallet", |p| {
            p.st.forget_wallet();
            p.st.activate(OTHER, false).unwrap();
            p.st.view.ui.screen = Route::Settings;
            p.settle();
            assert_eq!(p.st.view.ui.status, "", "a line about the wallet that is gone");
        }),
        ("another notebook", |p| {
            let seed = p.st.seed_for("test").unwrap();
            p.st.activate_at(0, 1, &seed, SeedSource::Copied(seed.origin())).unwrap();
        }),
    ];
    for (what, leave) in ways {
        let mut p = Phone::open(true, SAVED);
        p.erase();
        leave(&mut p);
        let before = p.all();
        p.answer(true);
        assert!(p.all() == before && p.saved().as_deref() == Some(SAVED), "{what}");
        assert!(p.st.ident.is_some() && p.st.keys.person_pass.is_none() && quantum_deletes() == 0, "{what}");
    }
    let mut p = Phone::open(true, SAVED);
    p.erase();
    let here = p.st.keys.material.here_after_prompt();
    p.away_and_back();
    p.st.finish_person(here);
    assert!(p.saved().as_deref() == Some(SAVED) && p.st.ident.is_some(), "away since");
}

/// Two purposes, two permissions.
#[test]
fn a_permission_to_replace_never_erases() {
    let mut p = Phone::open(true, SAVED);
    p.st.pass_person_for_test(PersonFor::ReplaceKey);
    p.erase();
    assert_eq!(p.prompts(), [copy::ERASE_KEYS_REASON], "asked all the same");
    assert!(p.saved().as_deref() == Some(SAVED) && p.st.ident.is_some());
    p.answer(false);
    assert!(p.saved().as_deref() == Some(SAVED));
    // The other way round: `a_direct_write_is_refused_and_a_permission_is_good_for_one`.
}

/// Without a lock nobody can be asked. A lost key is worth no prompt either, but
/// only when nothing else goes with it: not the seed that is still in memory,
/// nor a quantum key that is held or saved, or may be.
#[test]
fn an_erase_without_a_lock_or_with_nothing_left_to_lose_needs_no_prompt() {
    let quantum = |item| SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().item = item);
    let some = || Ok(Some("x".to_string().into()));
    let mut p = Phone::open(false, SAVED);
    quantum(some());
    p.erase();
    assert!(p.erased() && p.prompts().is_empty(), "no lock");

    type Lost = (&'static str, bool, bool, Result<Option<Zeroizing<String>>, String>, usize);
    let cases: [Lost; 6] = [
        ("nothing left", false, false, Ok(None), 0),
        ("the seed in memory", true, false, Ok(None), 1),
        ("a quantum key in memory", false, true, Ok(None), 1),
        ("a saved quantum key", false, false, some(), 1),
        ("a saved quantum key that is lost too", false, false, Err(keychain::KEY_LOST.into()), 1),
        ("no answer about it", false, false, Err("no answer".into()), 1),
    ];
    for (what, seed, held, item, prompts) in cases {
        let mut p = Phone::open(true, SAVED);
        p.st.view.onboarding.set_key_lost();
        if !seed {
            p.st.keys.material.clear();
        }
        if held {
            p.st.do_pq_generate();
            assert!(p.st.keys.pq_imported.is_some());
        }
        quantum(item);
        p.erase();
        assert_eq!((p.prompts().len(), p.erased()), (prompts, prompts == 0), "{what}");
        if prompts == 1 {
            p.answer(true); // and nobody is locked out
            assert!(p.erased(), "{what}");
        }
    }
}

/// The action alone, with no question open: nothing happens, whoever can be
/// asked. The question is used up by one erase or one prompt.
#[test]
fn an_erase_without_its_question_is_refused() {
    for can_ask in [false, true] {
        let mut p = Phone::open(can_ask, SAVED);
        let before = p.all();
        let refused = |p: &mut Phone, what: &str| {
            let prompts = p.prompts().len();
            p.tap(ModalsAction::ResetIdentity);
            assert!(p.all() == before && p.st.ident.is_some() && p.prompts().len() == prompts, "{can_ask} {what}");
        };
        refused(&mut p, "never opened");
        p.tap(UiAction::OpenResetConfirm);
        p.back();
        refused(&mut p, "closed again");
        p.st.pass_person_for_test(PersonFor::ReplaceKey);
        refused(&mut p, "a permission to replace");
        if can_ask {
            p.erase();
            p.answer(false);
            refused(&mut p, "after a cancel");
        }
        p.erase();
        p.answer(true);
        assert!(p.erased(), "{can_ask}");
    }
}

/// Watch-only: what is saved is public, so only a quantum key is worth a prompt,
/// and one that may be there counts.
#[test]
fn a_watch_only_wallet_is_erased_without_a_prompt_unless_a_quantum_key_goes_too() {
    let xpub = watch_text();
    for (item, prompts) in [(Ok(None), 0), (Ok(Some("x".to_string().into())), 1), (Err("no answer".to_string()), 1)] {
        let mut p = Phone::open(true, &xpub);
        assert!(p.st.ident.as_ref().unwrap().is_watch());
        SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().item = item);
        p.erase();
        assert_eq!((p.prompts().len(), p.erased()), (prompts, prompts == 0));
    }
}

// ---- the quantum key ----------------------------------------------------------------

use super::unlock_tests::{armor, lost};

type Item = Result<Option<Zeroizing<String>>, String>;

fn set_quantum(item: Item) {
    SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().item = item);
}

/// The item in the key store.
fn quantum_item() -> Item {
    SCRIPTED_QUANTUM.with(|s| s.borrow().as_ref().unwrap().item.clone())
}

const IMPORT: QuantumKeysAction = QuantumKeysAction::PqImportSubmit;
const GENERATE: QuantumKeysAction = QuantumKeysAction::PqGenerate;
const REMOVE: QuantumKeysAction = QuantumKeysAction::PqImportRemove;
const REPLACE_ASK: &str = copy::REPLACE_QUANTUM_REASON;
const REMOVE_ASK: &str = copy::REMOVE_QUANTUM_REASON;

impl Phone {
    /// Quantum keys of the open [`SAVED`], with `item` in the key store, another
    /// key in the import field and some randomness typed.
    fn quantum(can_ask: bool, item: Item) -> Phone {
        let mut p = Phone::open(can_ask, SAVED);
        set_quantum(item);
        p.tap(SettingsAction::OpenPqKeys);
        assert_eq!(p.at(), Route::QuantumKeys);
        p.st.view.quantum_keys.pq_import_text = armor(8).unwrap().unwrap().as_str().into();
        p.st.view.quantum_keys.pq_gen_extra = "dice".into();
        p.settle();
        p
    }

    fn asks_to_replace(&self) -> bool {
        self.st.view.ui.pq_show_replace_confirm
    }

    /// Generate or Import, and Replace in the question.
    fn replace_quantum(&mut self, a: QuantumKeysAction) {
        self.tap(a);
        assert!(self.asks_to_replace(), "the question comes first");
        self.tap(UiAction::PqReplaceConfirm);
        assert!(!self.asks_to_replace());
    }

    fn line(&self) -> &str {
        &self.st.view.quantum_keys.pq_import_error
    }

    fn typed(&self) -> bool {
        let q = &self.st.view.quantum_keys;
        q.pq_import_text.as_str() == armor(8).unwrap().unwrap().as_str() && q.pq_gen_extra.as_str() == "dice"
    }

    #[track_caller]
    fn quantum_kept(&self, item: &Item, when: &str) {
        assert!(quantum_item() == *item && quantum_deletes() == 0, "{when}: the saved quantum key changed");
        assert!(self.st.keys.person_pass.is_none(), "{when}: a permission is left");
    }
}

#[test]
fn a_saved_quantum_key_is_replaced_after_the_question_and_the_prompt() {
    let saved = armor(7);
    for make in [GENERATE, IMPORT] {
        let mut p = Phone::quantum(true, saved.clone());
        let shown = p.st.view.ui.pq_import_fp.clone();
        for asks in 1..=2 {
            p.replace_quantum(make.clone());
            assert_eq!(p.prompts(), vec![REPLACE_ASK; asks], "{make:?}");
            p.quantum_kept(&saved, "the prompt is up");
            p.tap(REMOVE); // never two prompts
            assert_eq!((p.prompts().len(), p.line()), (asks, copy::WELCOME_BUSY_STATUS));
            p.answer(false);
            p.quantum_kept(&saved, "cancelled");
            assert_eq!((p.at(), p.line()), (Route::QuantumKeys, copy::QUANTUM_REPLACE_NOT_CONFIRMED));
            assert!(p.typed() && p.st.view.ui.pq_import_fp == shown && p.st.keys.pq_imported.is_some(), "{make:?}: nothing else changed");
            p.tap(UiAction::PqReplaceConfirm);
            p.quantum_kept(&saved, "no question is open");
            assert_eq!(p.prompts().len(), asks);
        }
        p.replace_quantum(make.clone());
        p.answer(true);
        let now = quantum_item().unwrap().unwrap();
        assert!(Ok(Some(now.clone())) != saved, "{make:?}");
        assert_eq!(now.as_str() == armor(8).unwrap().unwrap().as_str(), make == IMPORT, "the one that was typed, or a new one");
        assert!(p.line().is_empty() && p.st.keys.person_pass.is_none() && p.st.view.ui.pq_import_fp != shown);
        // Used up: the next one asks from the start.
        p.st.view.quantum_keys.pq_import_text = armor(7).unwrap().unwrap().as_str().into();
        p.replace_quantum(make.clone());
        assert_eq!(p.prompts().len(), 4, "{make:?}");
        assert!(quantum_item() == Ok(Some(now)));
    }
}

#[test]
fn a_saved_quantum_key_is_removed_after_the_prompt() {
    let saved = armor(7);
    let mut p = Phone::quantum(true, saved.clone());
    for asks in 1..=2 {
        p.tap(REMOVE);
        p.tap(REMOVE); // a double tap
        assert_eq!(p.prompts(), vec![REMOVE_ASK; asks]);
        p.quantum_kept(&saved, "the prompt is up");
        p.answer(false);
        p.quantum_kept(&saved, "cancelled");
        assert_eq!(p.line(), copy::QUANTUM_REMOVE_NOT_CONFIRMED);
        assert!(p.st.keys.pq_imported.is_some() && !p.st.view.ui.pq_import_fp.is_empty(), "still shown and in use");
    }
    p.tap(REMOVE);
    p.answer(true);
    assert!(quantum_item() == Ok(None) && quantum_deletes() == 1 && p.st.keys.pq_imported.is_none());
    assert!(p.line().is_empty() && p.st.view.ui.pq_import_fp.is_empty() && p.st.keys.person_pass.is_none());
    // Nothing is saved now, so nothing is asked.
    p.tap(IMPORT);
    assert!(quantum_item() == armor(8) && p.prompts().len() == 3);
}

/// Text that is no key, or only a public one: its own line, and nobody is asked
/// for it.
#[test]
fn a_text_that_is_no_quantum_key_shows_no_prompt() {
    let saved = armor(7);
    let mut p = Phone::quantum(true, saved.clone());
    let kp = p.st.keys.pq_imported.as_ref().unwrap();
    let public = app_core::notes_core::pq::export_public(kp.alg(), kp.ek());
    for text in ["not a key", public.as_str()] {
        p.st.view.quantum_keys.pq_import_text = text.into();
        p.replace_quantum(IMPORT);
        assert!(p.prompts().is_empty() && !p.line().is_empty(), "{:?}", p.prompts());
        p.quantum_kept(&saved, "no key");
    }
}

/// A question that was closed by leaving, not by an answer, is not answered later.
#[test]
fn a_closed_question_replaces_no_quantum_key() {
    for can_ask in [false, true] {
        for reopen in [false, true] {
            let mut p = Phone::quantum(can_ask, armor(7));
            p.tap(GENERATE);
            assert!(p.asks_to_replace());
            p.back();
            assert!(p.at() == Route::Settings && !p.asks_to_replace());
            if reopen {
                p.tap(SettingsAction::OpenPqKeys);
            }
            p.tap(UiAction::PqReplaceConfirm);
            p.quantum_kept(&armor(7), "no question is open");
            assert!(p.prompts().is_empty(), "can_ask={can_ask} reopen={reopen}");
        }
    }
}

/// The answer comes after the user went elsewhere, was away, typed something
/// else, or opened another wallet.
#[test]
fn a_late_answer_leaves_the_quantum_key() {
    type Leave = fn(&mut Phone);
    let all: [(&str, Leave); 4] = [
        ("back", |p| p.back()),
        ("back and in again", |p| { p.back(); p.tap(SettingsAction::OpenPqKeys) }),
        ("another tab", |p| p.tap(UiAction::SelectTab(ShellTab::Notes))),
        ("another wallet", |p| { p.st.forget_wallet(); p.st.activate(OTHER, false).unwrap(); p.settle() }),
    ];
    let fields: [(&str, Leave); 4] = [
        ("another text", |p| { p.st.view.quantum_keys.pq_import_text = armor(9).unwrap().unwrap().as_str().into(); p.settle() }),
        ("other randomness", |p| { p.st.view.quantum_keys.pq_gen_extra = "x".into(); p.settle() }),
        ("another level", |p| p.tap(QuantumKeysAction::PqSetLevel("1024".into()))),
        ("the question again", |p| { p.tap(GENERATE); p.tap(ModalsAction::PqReplaceCancel) }),
    ];
    for a in [GENERATE, IMPORT, REMOVE] {
        let fields = if a == REMOVE { &fields[..0] } else { &fields[..] };
        for (what, leave) in all.iter().chain(fields) {
            let mut p = Phone::quantum(true, armor(7));
            if a == REMOVE { p.tap(a.clone()) } else { p.replace_quantum(a.clone()) }
            assert_eq!(p.prompts().len(), 1);
            leave(&mut p);
            assert!(p.st.prompt_is_up(), "{a:?} {what}: it is still up");
            p.answer(true);
            p.quantum_kept(&armor(7), &format!("{a:?} {what}"));
            assert!(!p.st.prompt_is_up() && p.prompts().len() == 1, "{a:?} {what}");
        }
        // Passed, and then the app was away.
        let mut p = Phone::quantum(true, armor(7));
        if a == REMOVE { p.tap(a.clone()) } else { p.replace_quantum(a.clone()) }
        let here = p.st.keys.material.here_after_prompt();
        p.away_and_back();
        p.st.finish_person(here);
        p.settle();
        p.quantum_kept(&armor(7), "away since");
    }
}

/// Past every tap: the write and the delete refuse themselves, and the
/// permission of anything else is worth nothing there.
#[test]
fn a_direct_change_of_the_quantum_key_is_refused() {
    use PersonFor::*;
    type Do = fn(&mut State);
    let ways: [(&str, Do, PersonFor); 3] = [
        ("generate", |st| st.do_pq_generate(), ReplaceQuantum),
        ("import", |st| st.do_pq_import(), ReplaceQuantum),
        ("remove", |st| st.on_pq_import_remove(), RemoveQuantum),
    ];
    for (what, run, needs) in ways {
        for other in [None, Some(ReplaceKey), Some(EraseKeys), Some(ReplaceQuantum), Some(RemoveQuantum)] {
            let mut p = Phone::quantum(true, armor(7));
            if let Some(other) = other {
                p.st.pass_person_for_test(other);
            }
            run(&mut p.st);
            if other == Some(needs) {
                assert!(quantum_item() != armor(7) && p.st.keys.person_pass.is_none(), "{what}: used up");
            } else {
                assert!(quantum_item() == armor(7) && quantum_deletes() == 0, "{what} {other:?}");
                assert!(p.st.keys.pq_imported.is_some(), "{what} {other:?}: still in use");
            }
        }
    }
    // Nor does one for the quantum key write a wallet key or erase.
    for quantum in [ReplaceQuantum, RemoveQuantum] {
        let mut p = Phone::new(true);
        p.acknowledge();
        p.st.pass_person_for_test(quantum);
        assert_eq!(p.st.store_seed(OTHER).unwrap_err().line(), copy::KEY_NOT_REPLACED);
        p.kept("a permission for the quantum key");
        let mut p = Phone::open(true, SAVED);
        p.st.pass_person_for_test(quantum);
        p.st.view.ui.show_reset_confirm = true;
        assert!(!p.st.may_erase());
    }
}

/// Without a screen lock, or with a key that can never be opened again, the
/// question alone; with nothing saved, nothing. No answer counts as saved.
#[test]
fn a_quantum_key_needs_a_prompt_only_when_there_is_one_to_lose() {
    let unread = || Err("no answer".to_string());
    // (can ask, saved, the question, prompts)
    let cases: [(bool, Item, bool, usize); 7] = [
        (true, armor(7), true, 1),
        (true, unread(), true, 1),
        (true, lost(), true, 0),
        (true, Ok(None), false, 0),
        (false, armor(7), true, 0),
        (false, unread(), true, 0),
        (false, lost(), true, 0),
    ];
    for (can_ask, item, question, prompts) in cases {
        for a in [GENERATE, IMPORT, REMOVE] {
            let mut p = Phone::quantum(can_ask, item.clone());
            let what = format!("{a:?} can_ask={can_ask} {:?} prompts={prompts}", p.st.keys.pq_look.saved);
            if a != REMOVE && question {
                p.replace_quantum(a.clone());
            } else {
                p.tap(a.clone());
                assert!(!p.asks_to_replace(), "{what}");
            }
            assert_eq!(p.prompts().len(), prompts, "{what}");
            if prompts == 1 {
                p.quantum_kept(&item, &what);
                p.answer(true); // and nobody is locked out
            }
            let now = quantum_item();
            assert!(if a == REMOVE { now == Ok(None) } else { matches!(now, Ok(Some(_))) && now != item }, "{what}");
        }
    }
    // One that turns up after the screen said "none" is not written over unasked.
    let mut p = Phone::quantum(true, Ok(None));
    set_quantum(armor(7));
    p.replace_quantum(IMPORT);
    p.answer(false);
    p.quantum_kept(&armor(7), "it turned up later");
}

/// An erase takes the quantum key along under its own prompt; the next wallet
/// removes one that was left without any.
#[test]
fn an_erase_or_a_leftover_asks_nothing_more_for_the_quantum_key() {
    let keeps = |keep| SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().keeps = keep);
    for left in [false, true] {
        let mut p = Phone::open(true, SAVED);
        set_quantum(armor(7));
        keeps(left);
        p.erase();
        p.answer(true);
        assert!(p.erased() && p.st.keys.pq_look.left == left);
        assert_eq!(quantum_item() == armor(7), left);
        keeps(false);
        p.confirm(OTHER);
        assert!(p.saved().as_deref() == Some(OTHER) && quantum_item() == Ok(None) && !p.st.keys.pq_look.left);
        assert_eq!(p.prompts(), [copy::ERASE_KEYS_REASON], "left={left}");
    }
}

/// `SetCanAskToUnlock(false)` while a prompt is up: that prompt is still the one
/// that decides, and after it the question alone is enough. Answered without
/// waiting for it, the late answer changes nothing and says nothing.
#[test]
fn the_screen_lock_goes_while_a_prompt_is_up() {
    type Do = fn(&mut Phone);
    type Is = fn(&Phone) -> bool;
    fn at_import() -> Phone {
        let mut p = Phone::new(true);
        p.tap(OnboardingAction::DoorImport);
        p
    }
    let ways: [(&str, fn() -> Phone, Do, Is); 5] = [
        ("import", at_import, |p| { p.acknowledge(); p.confirm(OTHER) }, |p| p.saved().as_deref() == Some(SAVED)),
        ("erase", || Phone::open(true, SAVED), |p| p.erase(), |p| p.saved().as_deref() == Some(SAVED)),
        ("generate", || Phone::quantum(true, armor(7)), |p| p.replace_quantum(GENERATE), |_| quantum_item() == armor(7)),
        ("import a quantum key", || Phone::quantum(true, armor(7)), |p| p.replace_quantum(IMPORT), |_| quantum_item() == armor(7)),
        ("remove", || Phone::quantum(true, armor(7)), |p| p.tap(REMOVE), |_| quantum_item() == armor(7)),
    ];
    for (what, start, run, kept) in ways {
        let up = || {
            let mut p = start();
            run(&mut p);
            assert_eq!(p.prompts().len(), 1, "{what}");
            p.tap(UiAction::SetCanAskToUnlock(false));
            assert!(kept(&p) && p.st.prompt_is_up() && p.st.keys.person_pass.is_none(), "{what}: not taken for an answer");
            p
        };
        let mut p = up();
        p.answer(false);
        assert!(kept(&p) && !p.st.prompt_is_up(), "{what}: cancelled");
        run(&mut p);
        assert!(!kept(&p) && p.prompts().len() == 1, "{what}: nobody is locked out");

        let mut p = up();
        p.answer(true);
        assert!(!kept(&p), "{what}: passed");

        for late in [true, false] {
            let mut p = up();
            run(&mut p);
            assert!(!kept(&p) && p.prompts().len() == 1, "{what}: the question was answered again");
            let said = |p: &Phone| (p.at(), p.st.view.ui.status.clone(), p.line().to_string(), p.st.view.import_key.import_notice.clone());
            let refusals =
                [copy::KEY_NOT_REPLACED, copy::KEYS_NOT_ERASED, copy::QUANTUM_REPLACE_NOT_CONFIRMED, copy::QUANTUM_REMOVE_NOT_CONFIRMED];
            let before = (said(&p), p.saved(), quantum_item());
            assert!(!refusals.iter().any(|r| before.0 .1 == *r || before.0 .2 == *r || before.0 .3 == *r), "{what}: {:?}", before.0);
            p.answer(late);
            assert!((said(&p), p.saved(), quantum_item()) == before && p.st.keys.person_pass.is_none(), "{what}: a late {late}");
        }
    }
    // A create waits at its door, busy, until the prompt has ended.
    let door = OnboardingAction::DoorCreateDevice(12);
    let mut p = Phone::new(true);
    p.acknowledge();
    p.tap(door.clone());
    p.tap(UiAction::SetCanAskToUnlock(false));
    p.tap(door.clone());
    assert!(p.at() == Route::Onboarding && p.st.view.onboarding.welcome_busy);
    p.answer(false);
    p.kept("cancelled");
    p.acknowledge();
    p.tap(door);
    assert_eq!((p.at(), p.prompts().len()), (Route::BackupWords, 1));
}

/// One place writes the quantum key and one tap deletes it; the other two
/// deletes belong to an erase.
#[test]
fn the_quantum_key_has_no_other_way_in_or_out() {
    fn files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            if e.is_dir() {
                files(&e, out);
            } else if e.extension().is_some_and(|x| x == "rs") && !e.to_string_lossy().ends_with("_tests.rs") {
                out.push(e);
            }
        }
    }
    let mut all = Vec::new();
    files(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
    let uses = |call: &str| {
        let mut found = Vec::new();
        for f in &all {
            let name = f.file_name().unwrap().to_string_lossy().into_owned();
            let text = std::fs::read_to_string(f).unwrap();
            found.extend(text.lines().filter(|l| l.contains(call) && !l.contains("fn ")).map(|_| name.clone()));
        }
        found.sort();
        found
    };
    assert_eq!(uses("store_quantum_key("), ["quantum_keys.rs"]);
    assert_eq!(uses("remove_quantum_key("), ["key_state.rs", "modals.rs", "quantum_keys.rs"]);
}

// ---- pq_import_error_kind --------------------------------------------------------

/// Each line of the shell that is not about a failure has its kind, and every
/// other one of `copy.rs`, read from its source, is a failure.
#[test]
fn only_the_known_lines_are_anything_but_a_failure() {
    use QuantumMessageKind::*;
    let mut notices = vec![copy::WELCOME_BUSY_STATUS];
    notices.extend([PersonFor::ReplaceQuantum, PersonFor::RemoveQuantum].map(PersonFor::refusal));
    let mut p = Phone::empty(false);
    let mut states = Vec::new();
    for saved in [PqSaved::NotAsked, PqSaved::No, PqSaved::Yes, PqSaved::Unknown, PqSaved::Lost] {
        p.st.keys.pq_look.set(saved);
        states.extend(Some(p.st.quantum_key_problem()).filter(|t| !t.is_empty()));
    }
    states.dedup();
    assert_eq!((notices.len(), states.len()), (3, 2));
    assert!(notices.iter().all(|t| QuantumMessageKind::of(t) == Notice), "{notices:?}");
    assert!(states.iter().all(|t| QuantumMessageKind::of(t) == KeyState), "{states:?}");

    let mut failures = 0;
    for item in include_str!("../copy.rs").split("pub const ").skip(1) {
        let Some((name, rest)) = item.split_once(": &str =") else { continue };
        let Some(text) = rest.trim_start().strip_prefix('"').and_then(|t| t.split_once("\";")).map(|(t, _)| t) else {
            assert!(rest.trim_start().starts_with("concat!") || rest.trim_start().starts_with("quantum_loss!"), "{name}");
            continue;
        };
        if !notices.contains(&text) && !states.contains(&text) {
            assert_eq!(QuantumMessageKind::of(text), Failure, "{name}");
            failures += 1;
        }
    }
    assert!(failures > 60, "{failures}: were the lines read?");
    let cut = &copy::QUANTUM_REMOVE_NOT_CONFIRMED[..20];
    let longer = format!("{} (os error 5)", copy::WELCOME_BUSY_STATUS);
    for text in ["", "disk full", cut, longer.as_str(), copy::QUANTUM_KEY_READY] {
        assert_eq!(QuantumMessageKind::of(text), Failure, "{text}");
    }
}

#[test]
fn the_kind_of_the_quantum_line_follows_it() {
    use QuantumMessageKind::*;
    let said = |p: &Phone| (p.line().to_string(), p.st.view.quantum_keys.pq_import_error_kind);
    let is = |p: &Phone, line: &str, kind| assert_eq!(said(p), (line.to_string(), kind));
    let mut p = Phone::quantum(true, armor(7));
    is(&p, "", Failure);
    // Two notices, and a real failure in their place.
    p.tap(REMOVE);
    p.tap(REMOVE);
    is(&p, copy::WELCOME_BUSY_STATUS, Notice);
    p.answer(false);
    is(&p, copy::QUANTUM_REMOVE_NOT_CONFIRMED, Notice);
    p.st.view.quantum_keys.pq_import_text = "not a key".into();
    p.replace_quantum(IMPORT);
    is(&p, copy::QUANTUM_KEY_NOT_A_KEY, Failure);
    p.replace_quantum(GENERATE);
    is(&p, "", Failure);
    p.answer(false);
    is(&p, copy::QUANTUM_REPLACE_NOT_CONFIRMED, Notice);
    // Confirmed this time, and the key store refuses.
    p.replace_quantum(GENERATE);
    SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().store_err = Some("disk full".into()));
    p.answer(true);
    is(&p, copy::QUANTUM_KEY_NOT_SAVED, Failure);

    // The state of the key, until a tap says something else or it is gone.
    for (item, line) in [(lost(), copy::QUANTUM_KEY_LOST_REMOVE), (Err("busy".into()), copy::QUANTUM_KEY_UNREAD_REPLACE)] {
        let mut p = Phone::quantum(false, item);
        is(&p, line, KeyState);
        SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().keeps = true);
        p.tap(REMOVE);
        is(&p, copy::QUANTUM_KEY_NOT_REMOVED, Failure);
        p.back();
        p.tap(SettingsAction::OpenPqKeys);
        assert_eq!(p.st.view.quantum_keys.pq_import_error_kind, KeyState);
        SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().unwrap().keeps = false);
        p.tap(REMOVE);
        is(&p, "", Failure);
    }
}

/// Fixtures are not published by the driver, which sets the kind.
#[test]
fn every_fixture_has_the_kind_of_its_quantum_line() {
    for name in crate::fixture::fixture_names() {
        let q = crate::fixture::fixture(name).unwrap().quantum_keys;
        assert_eq!(q.pq_import_error_kind, QuantumMessageKind::of(&q.pq_import_error), "{name}");
    }
}
