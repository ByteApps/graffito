//! Contract tests for the onboarding-mockup additions (direct create paths,
//! quiz positions, import readiness, cumulative account list). A stub `State`
//! never reaches the real keychain (`State::stub` forces the in-memory one).

use super::*;
use crate::{
    AccountPickerAction, Action, BackStep, ImportFeedbackKind, ImportKeyAction, OnboardingAction, QuizAction,
    Route, TestHost, UiPatch, ViewInput,
};
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::sync::Arc;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const SALT_MARK: &str = "zq-salt-marker-7731";

impl State {
    /// The handlers the driver routes these actions to, without its `Ctx`.
    pub(super) fn dispatch_for_test(&mut self, a: Action) {
        match a {
            Action::Onboarding(x) => self.dispatch_onboarding(x),
            Action::BackupWords(x) => self.dispatch_backup_words(x),
            Action::Quiz(x) => self.dispatch_quiz(x),
            Action::ImportKey(x) => self.dispatch_import_key(x),
            Action::AccountPicker(x) => self.dispatch_account_picker(x),
            Action::EntropySource(x) => self.dispatch_entropy_source(x),
            Action::Dice(x) => self.dispatch_dice(x),
            Action::Terms(x) => self.dispatch_terms(x),
            // The driver's hand-wired `NavBack` arm, verbatim (it is not in
            // `dispatch_ui`; a Driver is one-per-process).
            Action::Ui(crate::UiAction::NavBack) => {
                let _ = self.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {});
            }
            Action::Ui(x) => self.dispatch_ui(x),
            Action::Modals(x) => self.dispatch_modals(x),
            Action::Notebooks(x) => self.dispatch_notebooks(x),
            Action::Settings(x) => self.dispatch_settings(x),
            Action::FundingWallets(x) => self.dispatch_funding_wallets(x),
            Action::FundingWalletScreen(x) => self.dispatch_funding_wallet_screen(x),
            other => panic!("not routed in this test helper: {other:?}"),
        }
    }
}

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A stub `State` whose config, index and store files go to a private temp
/// directory (never the working directory).
fn stub() -> State {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!(
        "graffito-onboarding-tests-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir;
    st
}

fn on_welcome() -> State {
    let mut st = stub();
    st.view.ui.screen = Route::Onboarding;
    st
}

/// Run one action the way the driver does: the handler, then its queued
/// effects. Returns the screens seen after EACH step (what listeners would
/// be told about).
fn run(st: &mut State, a: impl Into<Action>) -> Vec<Route> {
    let mut seen = Vec::new();
    st.dispatch_for_test(a.into());
    seen.push(st.view.ui.screen);
    for _ in 0..4 {
        let effects = std::mem::take(&mut st.effects);
        if effects.is_empty() {
            break;
        }
        for e in effects {
            let crate::Effect::Invoke(a) = e;
            st.dispatch_for_test(a);
        }
        seen.push(st.view.ui.screen);
    }
    seen
}

/// The header chevron / system back: `UiAction::NavBack`, dispatched as the
/// driver routes it. It must move (every caller backs out of a screen).
fn back(st: &mut State) {
    let from = st.view.ui.screen;
    run(st, crate::UiAction::NavBack);
    assert_ne!(st.view.ui.screen, from, "back moved");
}

// ---- direct create paths ---------------------------------------------------

#[test]
fn create_with_device_randomness_goes_straight_to_the_words_for_12_18_and_24() {
    for words in [12, 18, 24] {
        let mut st = on_welcome();
        let seen = run(&mut st, OnboardingAction::DoorCreateDevice(words));
        // ONE published step, and it is the recovery-words screen: the
        // entropy-source route is never visible to a listener.
        assert_eq!(seen, vec![Route::BackupWords], "{words}");
        assert!(!seen.contains(&Route::EntropySource));
        assert_eq!(st.view.ui.backup_word_list.len(), words as usize);
        assert_eq!(st.keys.pending_mnemonic.as_ref().unwrap().split(' ').count(), words as usize);
        assert_eq!(st.view.ui.new_word_count, words);
        assert!(!st.view.backup_words.seed_from_dice);
    }
}

#[test]
fn two_device_creates_differ_and_a_bad_word_count_is_refused() {
    let mut a = on_welcome();
    let mut b = on_welcome();
    run(&mut a, OnboardingAction::DoorCreateDevice(24));
    run(&mut b, OnboardingAction::DoorCreateDevice(24));
    assert_ne!(a.keys.pending_mnemonic, b.keys.pending_mnemonic);
    for bad in [0, 11, 15, 25] {
        let mut st = on_welcome();
        let seen = run(&mut st, OnboardingAction::DoorCreateDevice(bad));
        assert_eq!(seen, vec![Route::Onboarding], "{bad}");
        assert!(st.keys.pending_mnemonic.is_none());
        assert!(!st.view.ui.status.is_empty());
        let seen = run(&mut st, OnboardingAction::DoorCreateDice(bad));
        assert_eq!(seen, vec![Route::Onboarding], "{bad}");
        let seen = run(&mut st, OnboardingAction::DoorCreateWithSalt(bad));
        assert_eq!(seen, vec![Route::Onboarding], "{bad}");
    }
}

#[test]
fn back_from_direct_create_returns_to_welcome() {
    let mut st = on_welcome();
    run(&mut st, OnboardingAction::DoorCreateDevice(24));
    assert_eq!(st.view.ui.screen, Route::BackupWords);
    back(&mut st);
    assert_eq!(st.view.ui.screen, Route::Onboarding);

    // Dice: straight to the dice screen, back is Welcome (not the
    // entropy-source screen), and the sequence started empty.
    let seen = run(&mut st, OnboardingAction::DoorCreateDice(12));
    assert_eq!(seen, vec![Route::Dice]);
    assert!(st.view.backup_words.seed_from_dice);
    assert_eq!(st.view.ui.dice_count, 0);
    back(&mut st);
    assert_eq!(st.view.ui.screen, Route::Onboarding);

    // Salt: same.
    ViewInput::EntropySalt(crate::Secret::from("my own words")).apply(&mut st.view);
    let seen = run(&mut st, OnboardingAction::DoorCreateWithSalt(18));
    assert_eq!(seen, vec![Route::BackupWords]);
    assert_eq!(st.view.ui.backup_word_list.len(), 18);
    back(&mut st);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
}

#[test]
fn the_slint_path_through_entropy_source_is_unchanged() {
    let mut st = on_welcome();
    let seen = run(&mut st, OnboardingAction::DoorCreate(12));
    assert_eq!(seen, vec![Route::EntropySource]);
    let seen = run(&mut st, crate::EntropySourceAction::PickEntropySource("dice".into()));
    assert_eq!(seen, vec![Route::Dice]);
    back(&mut st);
    assert_eq!(st.view.ui.screen, Route::EntropySource, "Slint dice back stays one step");
    back(&mut st);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    // The pick is accepted only on the entropy-source screen: in again
    // through the door, as Slint does.
    let seen = run(&mut st, OnboardingAction::DoorCreate(12));
    assert_eq!(seen, vec![Route::EntropySource]);
    let seen = run(&mut st, crate::EntropySourceAction::PickEntropySource("device".into()));
    assert_eq!(seen, vec![Route::BackupWords]);
}

#[test]
fn the_direct_dice_marker_is_cleared_once_the_dice_are_used() {
    let mut st = on_welcome();
    run(&mut st, OnboardingAction::DoorCreateDice(12));
    assert_eq!(st.view.ui.return_screen, Route::Onboarding);
    // 50 rolls are enough for 12 words (see F02).
    st.keys.dice_rolls = zeroize::Zeroizing::new("1234561234".repeat(5));
    st.update_dice_ui();
    run(&mut st, crate::DiceAction::DiceContinue);
    assert_eq!(st.view.ui.screen, Route::BackupWords);
    assert_ne!(st.view.ui.return_screen, Route::Onboarding);
    back(&mut st);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
}

#[test]
fn a_device_create_wipes_a_stale_salt_and_dice_rolls() {
    let mut st = on_welcome();
    ViewInput::EntropySalt(crate::Secret::from(SALT_MARK)).apply(&mut st.view);
    st.keys.dice_rolls = zeroize::Zeroizing::new("111".into());
    run(&mut st, OnboardingAction::DoorCreateDevice(12));
    assert!(st.view.backup_words.entropy_salt.as_str().is_empty());
    assert!(st.keys.dice_rolls.is_empty());
}

#[test]
fn create_with_own_randomness_needs_text_and_uses_it() {
    let mut st = on_welcome();
    let seen = run(&mut st, OnboardingAction::DoorCreateWithSalt(24));
    assert_eq!(seen, vec![Route::Onboarding], "no text: nothing happens");
    assert!(st.keys.pending_mnemonic.is_none());
    assert!(!st.view.ui.status.is_empty());
    ViewInput::EntropySalt(crate::Secret::from("   ")).apply(&mut st.view);
    assert_eq!(run(&mut st, OnboardingAction::DoorCreateWithSalt(24)), vec![Route::Onboarding]);
    ViewInput::EntropySalt(crate::Secret::from(SALT_MARK)).apply(&mut st.view);
    assert_eq!(run(&mut st, OnboardingAction::DoorCreateWithSalt(24)), vec![Route::BackupWords]);
    assert_eq!(st.view.ui.backup_word_list.len(), 24);
    // The salt stays while the user is in the create flow: Regenerate mixes
    // it again.
    assert_eq!(st.view.backup_words.entropy_salt.as_str(), SALT_MARK);
    run(&mut st, crate::BackupWordsAction::RegenerateWords);
    assert_eq!(st.view.backup_words.entropy_salt.as_str(), SALT_MARK);
    assert_eq!(st.view.ui.backup_word_list.len(), 24);
}

#[test]
fn a_second_salted_create_without_new_text_fails_with_empty() {
    let mut st = on_welcome();
    ViewInput::EntropySalt(crate::Secret::from(SALT_MARK)).apply(&mut st.view);
    run(&mut st, OnboardingAction::DoorCreateWithSalt(12));
    assert_eq!(st.view.ui.screen, Route::BackupWords);
    back(&mut st);
    assert!(st.view.backup_words.entropy_salt.as_str().is_empty(), "Back to Welcome spends the salt");
    st.view.ui.status = "".into();
    assert_eq!(run(&mut st, OnboardingAction::DoorCreateWithSalt(12)), vec![Route::Onboarding]);
    assert!(!st.view.ui.status.is_empty(), "err=empty sets the status");
}

#[test]
fn the_quiz_pass_clears_the_salt() {
    let mut st = at_quiz();
    ViewInput::EntropySalt(crate::Secret::from(SALT_MARK)).apply(&mut st.view);
    let right = words_at(&st);
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(right.join(" ").as_str())));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert!(st.view.backup_words.entropy_salt.as_str().is_empty());
}

/// The one-field-per-position answer ("\n"-joined, mixed case, padded):
/// a wrong word marks only its position, and the right words pass.
#[test]
fn the_quiz_takes_one_field_per_position() {
    let mut st = at_quiz();
    let right = words_at(&st);
    let mut wrong: Vec<String> = right.iter().map(|w| format!(" {} ", w.to_uppercase())).collect();
    wrong[1] = "zzzz".into();
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(wrong.join("\n").as_str())));
    assert_eq!(st.view.ui.screen, Route::Quiz);
    assert_eq!(st.view.quiz.quiz_wrong_positions, vec![st.quiz_indices[1] as i32 + 1]);
    let fields: Vec<String> = right.iter().map(|w| format!(" {} ", w.to_uppercase())).collect();
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(fields.join("\n").as_str())));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
}

#[test]
fn direct_dice_keeps_the_rolls_for_the_same_word_count_only() {
    let mut st = on_welcome();
    run(&mut st, OnboardingAction::DoorCreateDice(12));
    st.keys.dice_rolls = zeroize::Zeroizing::new("123456".into());
    back(&mut st);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    run(&mut st, OnboardingAction::DoorCreateDice(12));
    assert_eq!(st.keys.dice_rolls.as_str(), "123456", "same count: rolls kept");
    back(&mut st);
    run(&mut st, OnboardingAction::DoorCreateDice(18));
    assert!(st.keys.dice_rolls.is_empty(), "different count: wiped");
    st.keys.dice_rolls = zeroize::Zeroizing::new("65".into());
    back(&mut st);
    run(&mut st, OnboardingAction::DoorCreateDevice(18));
    assert!(st.keys.dice_rolls.is_empty(), "another door: wiped");
}

/// The salt must not appear in an action (it is not a payload), in any Debug
/// output of the views, an input or an action, or on stdout (the `cb:` log).
#[test]
fn the_salt_never_appears_in_debug_output() {
    let mut st = on_welcome();
    ViewInput::EntropySalt(crate::Secret::from(SALT_MARK)).apply(&mut st.view);
    run(&mut st, OnboardingAction::DoorCreateWithSalt(12));
    let views = format!("{:?}", st.view);
    assert!(!views.contains(SALT_MARK), "views Debug leaks the salt");
    let input = format!("{:?}", ViewInput::EntropySalt(crate::Secret::from(SALT_MARK)));
    assert!(!input.contains(SALT_MARK), "{input}");
    let action = format!("{:?}", Action::Onboarding(OnboardingAction::DoorCreateWithSalt(12)));
    assert!(!action.contains(SALT_MARK) && action.contains("12"));
}

/// Runs in a child process (see the next test) with stdout NOT captured.
#[test]
fn salt_flow_child() {
    if std::env::var("GRAFFITO_SALT_CHILD").is_err() {
        return;
    }
    let mut st = on_welcome();
    ViewInput::EntropySalt(crate::Secret::from(SALT_MARK)).apply(&mut st.view);
    run(&mut st, OnboardingAction::DoorCreateWithSalt(12));
    // Regenerate also uses the salt; it must not print it either.
    run(&mut st, crate::BackupWordsAction::RegenerateWords);
    run(&mut st, crate::BackupWordsAction::BackupContinue);
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from("wrong wrong wrong")));
}

#[test]
fn the_salt_never_reaches_stdout() {
    if std::env::var("GRAFFITO_SALT_CHILD").is_ok() {
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe)
        .args(["--exact", "app::onboarding_contract_tests::salt_flow_child", "--nocapture", "--test-threads=1"])
        .env("GRAFFITO_SALT_CHILD", "1")
        .env_remove("APP_TEST_SHOW_WORDS")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "child failed: {text}");
    assert!(text.contains("cb: door=create words=12 source=salt"), "the create line is missing:\n{text}");
    assert!(text.contains("cb: regenerate-words"), "{text}");
    assert!(!text.contains(SALT_MARK), "the salt reached a log line");
}

// ---- quiz ---------------------------------------------------------------------

fn at_quiz() -> State {
    let mut st = on_welcome();
    run(&mut st, OnboardingAction::DoorCreateDevice(12));
    run(&mut st, crate::BackupWordsAction::BackupContinue);
    assert_eq!(st.view.ui.screen, Route::Quiz);
    st
}

#[test]
fn the_quiz_exposes_three_ascending_positions_and_a_prompt() {
    let st = at_quiz();
    let p = &st.view.quiz.quiz_positions;
    assert_eq!(p.len(), 3);
    assert!(p.windows(2).all(|w| w[0] < w[1]) && p.iter().all(|n| (1..=12).contains(n)), "{p:?}");
    let want: Vec<i32> = st.quiz_indices.iter().map(|i| *i as i32 + 1).collect();
    assert_eq!(*p, want);
    assert!(st.view.quiz.quiz_prompt.contains(&format!("#{}", p[0])));
    assert!(st.view.quiz.quiz_wrong_positions.is_empty());
}

fn words_at(st: &State) -> Vec<String> {
    let phrase = st.keys.pending_mnemonic.clone().unwrap();
    st.quiz_indices.iter().map(|i| phrase.split(' ').nth(*i).unwrap().to_string()).collect()
}

#[test]
fn a_failed_verify_names_the_wrong_positions_and_never_the_words() {
    for wrong_slot in 0..3usize {
        let mut st = at_quiz();
        let mut ans = words_at(&st);
        ans[wrong_slot] = "zzzz".into();
        let positions = st.view.quiz.quiz_positions.clone();
        let phrase = st.keys.pending_mnemonic.clone().unwrap();
        run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(ans.join(" ").as_str())));
        assert_eq!(st.view.ui.screen, Route::Quiz);
        assert_eq!(st.view.quiz.quiz_wrong_positions, vec![positions[wrong_slot]]);
        // Positions are numbers; nothing of the phrase is in the quiz view.
        let dbg = format!("{:?}", st.view.quiz);
        for w in phrase.split(' ') {
            assert!(!dbg.contains(&format!("\"{w}\"")), "quiz view shows a word: {dbg}");
        }
    }
}

#[test]
fn a_short_answer_marks_every_missing_position_and_a_pass_clears_them() {
    let mut st = at_quiz();
    let right = words_at(&st);
    let positions = st.view.quiz.quiz_positions.clone();
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(right[0].as_str())));
    assert_eq!(st.view.quiz.quiz_wrong_positions, positions[1..].to_vec());
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from("")));
    assert_eq!(st.view.quiz.quiz_wrong_positions, positions);
    // Right answer: the wrong list and the asked positions are cleared and the
    // key activates (in-memory keychain).
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(right.join(" ").as_str())));
    assert!(st.view.quiz.quiz_wrong_positions.is_empty());
    assert!(st.view.quiz.quiz_positions.is_empty());
    assert_eq!(st.view.ui.screen, Route::Notebooks);
}

#[test]
fn the_single_space_separated_answer_still_works() {
    let mut st = at_quiz();
    let right = words_at(&st).join("  ").to_uppercase();
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(right.as_str())));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
}

// ---- import key ----------------------------------------------------------------

fn typed(st: &mut State, text: &str) {
    ViewInput::ImportText(crate::Secret::from(text)).apply(&mut st.view);
    run(st, ImportKeyAction::ImportChanged(crate::Secret::from(text)));
}

#[test]
fn import_readiness_and_kinds() {
    let mut st = stub();
    st.view.ui.screen = Route::ImportKey;
    let k = |st: &State| st.view.import_key.import_feedback_kind.clone();
    assert!(!st.view.import_key.import_ready);
    assert_eq!(k(&st), ImportFeedbackKind::Empty);

    typed(&mut st, ABANDON);
    assert!(st.view.import_key.import_ready);
    assert_eq!(k(&st), ImportFeedbackKind::Valid("12-word recovery phrase".into()));
    assert!(st.view.import_key.import_feedback_ok);

    typed(&mut st, "abandon abandon abandon");
    assert!(!st.view.import_key.import_ready);
    assert_eq!(k(&st), ImportFeedbackKind::Incomplete("3 of 12 words".into()));
    assert_eq!(st.view.import_key.import_feedback, "3 of 12 words");
    typed(&mut st, "abandon abandon zzzz");
    assert!(!st.view.import_key.import_ready);
    assert!(matches!(k(&st), ImportFeedbackKind::Invalid(m) if !m.is_empty() && m == st.view.import_key.import_feedback));

    typed(&mut st, &"11".repeat(32));
    assert!(st.view.import_key.import_ready);
    assert_eq!(k(&st), ImportFeedbackKind::Valid("Private key (hex)".into()));

    typed(&mut st, "   ");
    assert!(!st.view.import_key.import_ready);
    assert_eq!(k(&st), ImportFeedbackKind::Empty);
    assert!(st.view.import_key.import_feedback.is_empty());
}

/// Every whitespace token of `typed` (lowercased) that appears in the import
/// feedback text or in the structured kind, case-insensitively.
fn echoed_tokens(st: &State, typed: &str) -> Vec<String> {
    let fb = st.view.import_key.import_feedback.to_lowercase();
    let kind = format!("{:?}", st.view.import_key.import_feedback_kind).to_lowercase();
    typed
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|w| fb.contains(w.as_str()) || kind.contains(w.as_str()))
        .collect()
}

#[test]
fn invalid_import_feedback_never_echoes_the_typed_text() {
    // A 12-word phrase with one word that is not on the BIP-39 list, and a
    // hex key with a non-hex character: neither may come back in the line.
    // (The tokens are chosen so none is a substring of the fixed messages.)
    let bad_phrase = "abandon abandon abandon qzvxk abandon abandon abandon abandon abandon abandon abandon about";
    let bad_key = format!("{}g{}", "1".repeat(31), "1".repeat(32));
    // A full-length tprv with base58's excluded characters `0`, `O` and `l`.
    let bad_xprv = format!("tprv8ZgxMBicQKsPd{}", "0Ol".repeat(32)).chars().take(111).collect::<String>();
    use crate::app::screens::{KEY_INVALID, PHRASE_INVALID};
    for (text, expected) in
        [(bad_phrase, PHRASE_INVALID), (bad_key.as_str(), KEY_INVALID), (bad_xprv.as_str(), KEY_INVALID)]
    {
        let mut st = stub();
        st.view.ui.screen = Route::ImportKey;
        typed(&mut st, text);
        assert!(!st.view.import_key.import_ready, "{text:?}");
        assert!(
            matches!(&st.view.import_key.import_feedback_kind, ImportFeedbackKind::Invalid(m) if m == expected),
            "{text:?}: {:?}",
            st.view.import_key.import_feedback_kind
        );
        assert_eq!(st.view.import_key.import_feedback.as_str(), expected, "{text:?}");
        assert_eq!(echoed_tokens(&st, text), Vec::<String>::new(), "live line echoed typed text");
        let live = st.view.import_key.import_feedback.as_str().to_string();

        // Confirm on the same text (a driver may dispatch it whatever the
        // readiness says) shows the same plain message, never a parser's
        // own error text, and does not leave the screen.
        run(&mut st, ImportKeyAction::ImportConfirm(crate::Secret::from(text)));
        assert_eq!(st.view.ui.screen, Route::ImportKey);
        assert_eq!(echoed_tokens(&st, text), Vec::<String>::new(), "confirm echoed typed text");
        assert_eq!(st.view.import_key.import_feedback.as_str(), live, "confirm message differs from the live line");
        assert!(matches!(&st.view.import_key.import_feedback_kind, ImportFeedbackKind::Invalid(m) if *m == live));
        assert_eq!(st.view.import_key.import_feedback.as_str(), expected, "{text:?} after confirm");
    }
}

/// Confirm with text that does not parse clears a readiness an earlier,
/// valid text set (a driver may dispatch Confirm with other text).
#[test]
fn import_confirm_on_unparsable_text_clears_ready() {
    let mut st = stub();
    st.view.ui.screen = Route::ImportKey;
    typed(&mut st, &"11".repeat(32));
    assert!(st.view.import_key.import_ready);
    run(&mut st, ImportKeyAction::ImportConfirm(crate::Secret::from("abandon abandon zzzz")));
    assert_eq!(st.view.ui.screen, Route::ImportKey);
    assert!(!st.view.import_key.import_ready, "a failed confirm left the screen ready");
    assert!(!st.view.import_key.import_feedback_ok);
}

#[test]
fn bip39_mnemonic_wipes_itself_on_drop() {
    // bip39's `zeroize` feature: without it this does not compile.
    fn needs<T: zeroize::ZeroizeOnDrop>() {}
    needs::<bip39::Mnemonic>();
}

fn suggestion_words(st: &State) -> Vec<String> {
    st.view.import_key.import_suggestion_words.iter().map(|w| w.as_str().to_string()).collect()
}

/// The structured suggestion list is words from the BIP-39 English list and
/// nothing else: no ellipsis, no separator, no punctuation, at most six. A
/// native client renders one chip per element, so a separator here becomes a
/// chip that types itself into the phrase.
#[test]
fn import_suggestion_words_are_bare_bip39_words() {
    let english = bip39::Language::English;
    let mut st = stub();
    st.view.ui.screen = Route::ImportKey;

    typed(&mut st, "abandon le");
    let words = suggestion_words(&st);
    assert!(!words.is_empty(), "\"le\" has completions");
    assert!(words.len() <= 6, "at most six: {}", words.len());
    for w in &words {
        assert!(!w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase()), "not a bare word: {w:?}");
        assert!(w.starts_with("le"), "does not complete the prefix: {w:?}");
        assert!(english.find_word(w).is_some(), "not a BIP-39 word: {w:?}");
    }
    assert_eq!(words, english.words_by_prefix("le").iter().take(6).map(|w| w.to_string()).collect::<Vec<_>>());
    // The Slint display line is unchanged and built from the same words.
    assert_eq!(st.view.import_key.import_suggestions.as_str(), format!("… {}", words.join(" · ")));

    // A complete word that is the only completion of itself: nothing.
    typed(&mut st, "abandon zoo");
    assert!(suggestion_words(&st).is_empty());
    assert!(st.view.import_key.import_suggestions.is_empty());

    // A non-alphabetic or one-letter last token: nothing.
    for t in ["abandon le1", "abandon l", "abandon ·", "abandon …", "abandon le-"] {
        typed(&mut st, t);
        assert!(suggestion_words(&st).is_empty(), "{t:?} suggested {:?}", suggestion_words(&st));
        assert!(st.view.import_key.import_suggestions.is_empty(), "{t:?}");
    }

    // Typing more refreshes, clearing the field clears, an oversized field clears.
    typed(&mut st, "ab");
    assert!(!suggestion_words(&st).is_empty());
    typed(&mut st, "");
    assert!(suggestion_words(&st).is_empty());
    typed(&mut st, "ab");
    typed(&mut st, &"ab ".repeat(2000));
    assert!(suggestion_words(&st).is_empty());
    assert!(st.view.import_key.import_suggestions.is_empty());
}

/// The suggestions reveal the user's partial word, so neither form may
/// appear in any Debug output of the views (the snapshot and log surface).
#[test]
fn import_suggestions_never_appear_in_debug_output() {
    let mut st = stub();
    st.view.ui.screen = Route::ImportKey;
    typed(&mut st, "abandon zebr");
    assert_eq!(suggestion_words(&st), ["zebra"]);
    assert!(st.view.import_key.import_suggestions.as_str().contains("zebra"));
    let views = format!("{:?} {:#?}", st.view, st.view.import_key);
    assert!(!views.contains("zebra"), "views Debug leaks a suggestion");
    assert!(views.contains("<redacted, 1 items>"), "the word list is redacted, not missing");
}

/// A valid 12-word phrase whose last word ("act") is a strict prefix of
/// other BIP-39 words, so the suggestion chips are showing when it is
/// confirmed. Found by trying the eleventh word; never a real seed.
fn phrase_ending_in_act() -> String {
    let english = bip39::Language::English;
    for w in english.word_list() {
        let p = format!("{} {w} act", ["abandon"; 10].join(" "));
        if bip39::Mnemonic::parse_in_normalized(english, &p).is_ok() {
            return p;
        }
    }
    panic!("no valid phrase ending in \"act\"");
}

/// The suggestions reveal the last typed word, so leaving the import screen
/// by a successful confirm or by an identity reset must clear both forms,
/// as `import_text` is cleared.
#[test]
fn import_suggestions_are_cleared_on_confirm_and_reset() {
    let phrase = phrase_ending_in_act();
    let mut st = stub();
    st.view.ui.screen = Route::ImportKey;
    typed(&mut st, &phrase);
    assert!(st.view.import_key.import_ready);
    assert!(suggestion_words(&st).contains(&"action".to_string()), "{:?}", suggestion_words(&st));
    assert!(!st.view.import_key.import_suggestions.is_empty());
    run(&mut st, ImportKeyAction::ImportConfirm(crate::Secret::from(phrase.as_str())));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert!(st.view.import_key.import_text.is_empty());
    assert!(suggestion_words(&st).is_empty(), "confirm left {:?}", suggestion_words(&st));
    assert!(st.view.import_key.import_suggestions.is_empty(), "confirm left the display line");

    // Reset: suggestions showing for a partial phrase, then the identity goes.
    st.view.ui.screen = Route::ImportKey;
    typed(&mut st, "abandon act");
    assert!(!suggestion_words(&st).is_empty());
    assert!(!st.view.import_key.import_suggestions.is_empty());
    st.on_open_reset_confirm();
    st.on_reset_identity();
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert!(st.view.import_key.import_text.is_empty());
    assert!(suggestion_words(&st).is_empty(), "reset left {:?}", suggestion_words(&st));
    assert!(st.view.import_key.import_suggestions.is_empty(), "reset left the display line");
}

#[test]
fn a_root_key_import_copy_does_not_promise_an_account_picker() {
    let mut st = stub();
    typed(&mut st, ABANDON);
    let fb = st.view.import_key.import_feedback.to_lowercase();
    assert!(!fb.contains("account next") && !fb.contains("choose an account"), "{fb}");
    assert!(fb.contains("notebooks"), "{fb}");
}

#[test]
fn importing_a_phrase_lands_on_notebooks_and_resets_the_readiness() {
    let mut st = stub();
    st.view.ui.screen = Route::ImportKey;
    typed(&mut st, ABANDON);
    run(&mut st, ImportKeyAction::ImportConfirm(crate::Secret::from(ABANDON)));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert!(!st.view.import_key.import_ready);
    assert_eq!(st.view.import_key.import_feedback_kind, ImportFeedbackKind::Empty);
}

#[test]
fn the_welcome_import_door_starts_empty() {
    let mut st = on_welcome();
    st.view.import_key.import_ready = true;
    st.view.import_key.import_feedback_kind = ImportFeedbackKind::Valid("x".into());
    run(&mut st, OnboardingAction::DoorImport);
    assert!(!st.view.import_key.import_ready);
    assert_eq!(st.view.import_key.import_feedback_kind, ImportFeedbackKind::Empty);
}

// ---- accounts: cumulative list ---------------------------------------------------

fn with_key() -> State {
    let mut st = stub();
    st.account = 0;
    st.activate(ABANDON, false).expect("activate in-memory");
    st
}

fn indexes(st: &State) -> Vec<i32> {
    st.view.account_picker.accounts.iter().map(|r| r.index).collect()
}

#[test]
fn show_more_accounts_appends_and_keeps_the_loaded_rows() {
    let mut st = with_key();
    st.on_open_account_picker();
    assert_eq!(indexes(&st), vec![0, 1, 2, 3, 4]);
    assert!(st.view.account_picker.accounts_can_load_more);
    assert!(!st.view.account_picker.accounts_loading);
    let first = st.view.account_picker.accounts.clone();

    // Step one: the flag is published true and nothing is appended yet.
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccounts.into());
    assert!(st.view.account_picker.accounts_loading);
    assert_eq!(indexes(&st), vec![0, 1, 2, 3, 4]);
    assert_eq!(st.effects.len(), 1);
    // Step two (the queued effect): appended, flag cleared.
    for e in std::mem::take(&mut st.effects) {
        let crate::Effect::Invoke(a) = e;
        st.dispatch_for_test(a);
    }
    assert!(!st.view.account_picker.accounts_loading);
    assert_eq!(indexes(&st), (0..10).collect::<Vec<_>>());
    assert_eq!(&st.view.account_picker.accounts[..5], &first[..], "loaded rows stay as they were");
    assert_eq!(st.view.account_picker.account_page, 1);
    assert!(st.view.account_picker.accounts_can_load_more);

    // Rows are real, distinct accounts.
    let mut addrs: Vec<_> = st.view.account_picker.accounts.iter().map(|r| r.address.clone()).collect();
    addrs.sort();
    addrs.dedup();
    assert_eq!(addrs.len(), 10);

    // And again.
    run(&mut st, AccountPickerAction::ShowMoreAccounts);
    assert_eq!(indexes(&st), (0..15).collect::<Vec<_>>());
}

#[test]
fn opening_at_a_late_account_loads_every_row_up_to_it() {
    let mut st = with_key();
    st.account = 7;
    st.on_open_account_picker();
    assert_eq!(indexes(&st), (0..10).collect::<Vec<_>>());
    assert!(st.view.account_picker.accounts.iter().any(|r| r.active && r.index == 7));
}

#[test]
fn show_more_stops_at_the_end_of_the_list() {
    // The last derivable account index is 2^31 - 1.
    let mut st = with_key();
    st.on_open_account_picker();
    let start = MAX_INDEX_FOR_TEST - 3;
    st.view.account_picker.accounts = account_rows_from(ABANDON, Network::Regtest, start - 5, 5, None);
    st.view.account_picker.accounts_can_load_more = true;
    run(&mut st, AccountPickerAction::ShowMoreAccounts);
    let idx = indexes(&st);
    assert_eq!(*idx.last().unwrap() as u32, MAX_INDEX_FOR_TEST - 1, "{idx:?}");
    assert_eq!(idx.len(), 5 + 3);
    assert!(!st.view.account_picker.accounts_can_load_more);
    assert!(!st.view.account_picker.accounts_loading);
    // A further tap is a no-op.
    let before = st.view.account_picker.accounts.clone();
    run(&mut st, AccountPickerAction::ShowMoreAccounts);
    assert_eq!(st.view.account_picker.accounts, before);
    assert!(!st.view.account_picker.accounts_loading);
}

const MAX_INDEX_FOR_TEST: u32 = 0x8000_0000;

#[test]
fn a_full_batch_ending_exactly_at_the_limit_has_no_more() {
    let rows = account_rows_from(ABANDON, Network::Regtest, MAX_INDEX_FOR_TEST - 5, 5, None);
    assert_eq!(rows.len(), 5);
    assert!(!more_after(&rows, 5));
    let rows = account_rows_from(ABANDON, Network::Regtest, 0, 5, None);
    assert!(more_after(&rows, 5));
}

#[test]
fn show_more_with_nothing_loaded_or_no_more_does_nothing() {
    let mut st = with_key();
    // Not opened yet: no rows, flag false.
    run(&mut st, AccountPickerAction::ShowMoreAccounts);
    assert!(st.view.account_picker.accounts.is_empty());
    assert!(!st.view.account_picker.accounts_loading);
    assert!(st.effects.is_empty());
}

#[test]
fn the_deprecated_paging_action_still_works_and_reports_more() {
    let mut st = with_key();
    st.on_open_account_picker();
    run(&mut st, AccountPickerAction::AccountsPage(1));
    assert_eq!(indexes(&st), vec![5, 6, 7, 8, 9]);
    assert!(st.view.account_picker.accounts_can_load_more);
    // Show more after paging appends after the last row, not after page 0.
    run(&mut st, AccountPickerAction::ShowMoreAccounts);
    assert_eq!(indexes(&st), (5..15).collect::<Vec<_>>());
    run(&mut st, AccountPickerAction::AccountsPage(-1));
    assert_eq!(indexes(&st), vec![9, 10, 11, 12, 13].iter().map(|n| n - 4).collect::<Vec<_>>());
}

#[test]
fn the_notebook_flavor_appends_too() {
    let mut st = with_key();
    st.show_notebook_picker(0, "notebook");
    assert_eq!(indexes(&st), vec![0, 1, 2, 3, 4]);
    assert!(st.view.account_picker.accounts_can_load_more);
    assert_eq!(st.view.account_picker.account_pick_mode, "notebook");
    run(&mut st, AccountPickerAction::ShowMoreAccounts);
    assert_eq!(indexes(&st), (0..10).collect::<Vec<_>>());
    assert_eq!(st.view.account_picker.account_pick_mode, "notebook");
    assert!(!st.view.account_picker.accounts_loading);
}

// ---- back ----------------------------------------------------------------------

#[test]
fn back_step_table_for_the_direct_paths() {
    let mut ui = crate::UiView::default();
    ui.screen = Route::Dice;
    assert_eq!(crate::back_step(&ui), BackStep::Set(vec![UiPatch::Screen(Route::EntropySource)]));
    ui.return_screen = Route::Onboarding;
    assert_eq!(crate::back_step(&ui), BackStep::Set(vec![UiPatch::Screen(Route::Onboarding)]));
    ui.screen = Route::BackupWords;
    assert_eq!(crate::back_step(&ui), BackStep::Set(vec![UiPatch::Screen(Route::Onboarding)]));
    ui.screen = Route::EntropySource;
    assert_eq!(crate::back_step(&ui), BackStep::Set(vec![UiPatch::Screen(Route::Onboarding)]));
}

// ---- review fixes ----------------------------------------------------------------

fn run_effects(st: &mut State) {
    for e in std::mem::take(&mut st.effects) {
        let crate::Effect::Invoke(a) = e;
        st.dispatch_for_test(a);
    }
}

#[test]
fn show_more_ignores_a_tap_off_the_picker() {
    let mut st = with_key();
    st.on_open_account_picker();
    st.view.ui.screen = Route::Home;
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccounts.into());
    assert!(st.effects.is_empty());
    assert!(!st.view.account_picker.accounts_loading);
}

#[test]
fn leaving_before_the_queued_step_runs_changes_nothing_and_clears_loading() {
    let mut st = with_key();
    st.on_open_account_picker();
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccounts.into());
    assert!(st.view.account_picker.accounts_loading);
    st.view.ui.screen = Route::Settings;
    run_effects(&mut st);
    assert_eq!(st.view.ui.screen, Route::Settings, "the step never sets the route");
    assert!(!st.view.account_picker.accounts_loading);
    assert_eq!(indexes(&st), vec![0, 1, 2, 3, 4]);
}

#[test]
fn a_notebook_picker_step_never_sets_the_route_either() {
    let mut st = with_key();
    st.show_notebook_picker(0, "notebook");
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccounts.into());
    st.view.ui.screen = Route::Notebooks;
    run_effects(&mut st);
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert!(!st.view.account_picker.accounts_loading);
    assert_eq!(indexes(&st).len(), 5);
}

#[test]
fn a_double_tap_appends_one_page() {
    let mut st = with_key();
    st.on_open_account_picker();
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccounts.into());
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccounts.into());
    assert_eq!(st.effects.len(), 1, "the second tap queued nothing");
    run_effects(&mut st);
    assert_eq!(indexes(&st), (0..10).collect::<Vec<_>>());
    assert!(!st.view.account_picker.accounts_loading);
    // Even two copies of the queued step append once (the second sees a
    // longer list than it was requested at).
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccountsFrom(10).into());
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccountsFrom(10).into());
    assert_eq!(indexes(&st), (0..10).collect::<Vec<_>>());
}

#[test]
fn two_queued_steps_for_one_request_append_once() {
    let mut st = with_key();
    st.on_open_account_picker();
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccounts.into());
    st.effects.clear();
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccountsFrom(5).into());
    st.dispatch_for_test(AccountPickerAction::ShowMoreAccountsFrom(5).into());
    assert_eq!(indexes(&st), (0..10).collect::<Vec<_>>());
}

#[test]
fn a_probe_result_for_another_list_is_dropped() {
    let mut st = with_key();
    st.show_notebook_picker(0, "notebook");
    let account = st.account;
    let result = |mode: &str| PickerProbeResult {
        account,
        mode: mode.into(),
        rows: vec![(1, "used", "9 sats".into())],
    };
    let other = result("wconsol");
    st.apply_picker_probe_result(other);
    assert!(st.view.account_picker.accounts[1].pill.is_empty());
    let same = result("notebook");
    st.apply_picker_probe_result(same);
    assert_eq!(st.view.account_picker.accounts[1].pill, "used");
    assert_eq!(st.view.account_picker.accounts[1].balance, "9 sats");
}

#[test]
fn reopening_the_import_door_keeps_readiness_in_step_with_the_kept_text() {
    let mut st = on_welcome();
    ViewInput::ImportText(crate::Secret::from(ABANDON)).apply(&mut st.view);
    run(&mut st, OnboardingAction::DoorImport);
    assert!(st.view.import_key.import_ready, "valid text kept, so ready");
    assert!(matches!(st.view.import_key.import_feedback_kind, ImportFeedbackKind::Valid(_)));
    // Reopened the real way: back to Welcome, then the door again (the shell
    // refuses Welcome's doors off Welcome).
    let back = |st: &mut State| {
        assert!(st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}));
        assert_eq!(st.view.ui.screen, Route::Onboarding);
    };
    ViewInput::ImportText(crate::Secret::from("abandon")).apply(&mut st.view);
    back(&mut st);
    run(&mut st, OnboardingAction::DoorImport);
    assert!(!st.view.import_key.import_ready);
    assert!(matches!(st.view.import_key.import_feedback_kind, ImportFeedbackKind::Incomplete(_)));
    ViewInput::ImportText(crate::Secret::from("")).apply(&mut st.view);
    back(&mut st);
    run(&mut st, OnboardingAction::DoorImport);
    assert!(!st.view.import_key.import_ready);
    assert_eq!(st.view.import_key.import_feedback_kind, ImportFeedbackKind::Empty);
}

#[test]
fn a_paste_or_file_error_leaves_readiness_alone_and_uses_the_status() {
    let mut st = stub();
    st.view.ui.screen = Route::ImportKey;
    typed(&mut st, ABANDON);
    assert!(st.view.import_key.import_ready);
    run(&mut st, ImportKeyAction::PasteImport); // the test host clipboard is empty
    assert!(st.view.import_key.import_ready, "the text did not change");
    assert!(matches!(st.view.import_key.import_feedback_kind, ImportFeedbackKind::Valid(_)));
    assert!(st.view.ui.status.is_empty(), "not the toast/status path");
    assert_eq!(st.view.import_key.import_notice, crate::copy::IMPORT_CLIPBOARD_EMPTY);
    // The next edit clears it.
    typed(&mut st, ABANDON);
    assert!(st.view.import_key.import_notice.is_empty());
    // Leaving the screen clears it too.
    run(&mut st, ImportKeyAction::PasteImport);
    assert_eq!(st.view.import_key.import_notice, crate::copy::IMPORT_CLIPBOARD_EMPTY);
    back(&mut st);
    assert!(st.view.import_key.import_notice.is_empty());
}

/// The error can name the file or quote what is in it: the view says neither.
#[test]
fn an_unreadable_key_file_says_only_that() {
    let mut st = stub();
    let host = Arc::new(TestHost::new());
    host.fail_next_pick("read failed: my-key-backup.txt");
    st.host = host;
    st.view.ui.screen = Route::ImportKey;
    run(&mut st, ImportKeyAction::ImportFile);
    assert_eq!(st.view.import_key.import_notice, crate::copy::IMPORT_FILE_UNREADABLE);
    assert!(!format!("{:?}", st.view.import_key).contains("my-key-backup") && st.view.ui.status.is_empty());
}

#[test]
fn a_successful_paste_clears_the_notice() {
    let mut st = stub();
    st.view.ui.screen = Route::ImportKey;
    run(&mut st, ImportKeyAction::PasteImport);
    assert_eq!(st.view.import_key.import_notice, crate::copy::IMPORT_CLIPBOARD_EMPTY);
    st.host.set_clipboard_text(ABANDON);
    run(&mut st, ImportKeyAction::PasteImport);
    assert!(st.view.import_key.import_notice.is_empty());
    assert!(st.view.import_key.import_ready);
}

#[test]
fn stale_dice_rolls_do_not_survive_another_door() {
    let mut st = on_welcome();
    run(&mut st, OnboardingAction::DoorCreateDice(12));
    st.keys.dice_rolls = zeroize::Zeroizing::new("123456".into());
    back(&mut st);
    run(&mut st, OnboardingAction::DoorImport);
    back(&mut st);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    run(&mut st, OnboardingAction::DoorCreateDice(12));
    assert!(st.keys.dice_rolls.is_empty(), "Import door wiped the rolls");
    // Same for the salt door.
    st.keys.dice_rolls = zeroize::Zeroizing::new("65".into());
    back(&mut st);
    ViewInput::EntropySalt(crate::Secret::from(SALT_MARK)).apply(&mut st.view);
    run(&mut st, OnboardingAction::DoorCreateWithSalt(12));
    back(&mut st);
    run(&mut st, OnboardingAction::DoorCreateDice(12));
    assert!(st.keys.dice_rolls.is_empty());
}

#[test]
fn the_import_door_spends_a_kept_salt() {
    let mut st = on_welcome();
    ViewInput::EntropySalt(crate::Secret::from(SALT_MARK)).apply(&mut st.view);
    run(&mut st, OnboardingAction::DoorImport);
    assert!(st.view.backup_words.entropy_salt.as_str().is_empty());
}

#[test]
fn newline_joined_fields_keep_their_positions() {
    // First field empty, the others right: only position 1 is wrong.
    let mut st = at_quiz();
    let right = words_at(&st);
    let positions = st.view.quiz.quiz_positions.clone();
    let answer = format!("\n{}\n{}", right[1], right[2]);
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(answer.as_str())));
    assert_eq!(st.view.ui.screen, Route::Quiz);
    assert_eq!(st.view.quiz.quiz_wrong_positions, vec![positions[0]]);

    // A field holding two words marks only its position.
    let answer = format!("{}\n{} {}\n{}", right[0], right[1], right[1], right[2]);
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(answer.as_str())));
    assert_eq!(st.view.quiz.quiz_wrong_positions, vec![positions[1]]);

    // Too many entries: every asked position is marked, never an empty list.
    let answer = format!("{}\n{}\n{}\nextra", right[0], right[1], right[2]);
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(answer.as_str())));
    assert_eq!(st.view.ui.screen, Route::Quiz);
    assert_eq!(st.view.quiz.quiz_wrong_positions, positions);

    // Too many words in the single whitespace field: same.
    let answer = format!("{} {} {} extra", right[0], right[1], right[2]);
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(answer.as_str())));
    assert_eq!(st.view.quiz.quiz_wrong_positions, positions);

    // Trailing empty fields are ignored; the right answer passes.
    let answer = format!("{}\n{}\n{}\n", right[0], right[1], right[2]);
    run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(answer.as_str())));
    assert_eq!(st.view.ui.screen, Route::Notebooks);
}

#[test]
fn a_single_field_answer_with_stray_newlines_still_passes() {
    for shape in ["{0} {1} {2}\n", "\n{0} {1} {2}", "{0} {1}\n{2}", "{0}  {1}\r\n{2}\r\n"] {
        let mut st = at_quiz();
        let r = words_at(&st);
        let answer = shape.replace("{0}", &r[0]).replace("{1}", &r[1]).replace("{2}", &r[2]);
        run(&mut st, QuizAction::QuizSubmit(crate::Secret::from(answer.as_str())));
        assert_eq!(st.view.ui.screen, Route::Notebooks, "{shape:?}");
    }
}

// ---- import feedback: Incomplete vs Invalid ---------------------------------

const WORD12_BAD_CHECKSUM: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon";

fn feedback(text: &str) -> (ImportFeedbackKind, String, bool) {
    let mut st = stub();
    st.view.ui.screen = Route::ImportKey;
    typed(&mut st, text);
    (st.view.import_key.import_feedback_kind.clone(), st.view.import_key.import_feedback.to_string(), st.view.import_key.import_ready)
}

fn words(n: usize) -> String {
    ["legal", "winner", "thank", "year", "wave", "sausage", "worth", "useful", "legal", "winner", "thank", "year", "wave", "sausage", "worth", "useful", "legal", "winner", "thank", "year", "wave", "sausage", "worth", "useful", "legal"]
        [..n]
        .join(" ")
}

#[test]
fn a_phrase_still_being_typed_is_incomplete_not_invalid() {
    let incomplete = |t: &str, want: &str| {
        let (k, text, ready) = feedback(t);
        assert_eq!(k, ImportFeedbackKind::Incomplete(want.into()), "{t}");
        assert!(!ready, "{t}");
        assert_eq!(text, want, "the line shows the same text");
        for w in t.split_whitespace() {
            assert!(!text.contains(w) || want.contains(w), "never echoes a word");
        }
    };
    incomplete("legal winner thank", "3 of 12 words");
    incomplete(&words(11), "11 of 12 words");
    // 13 valid words: past 12, on the way to 18.
    incomplete(&words(13), "13 of 18 words");
    incomplete(&words(17), "17 of 18 words");
    incomplete(&words(19), "19 of 24 words");
    // A partial LAST word is not counted as a word yet (and may be a prefix).
    incomplete("legal winner thank yea", "3 of 12 words");
    incomplete(&format!("{} wa", words(11)), "11 of 12 words");
    // A finished 12 followed by an unfinished word is on the way to 18.
    incomplete(&format!("{} wa", words(12)), "12 of 18 words");
}

#[test]
fn invalid_stays_for_unknown_words_bad_checksums_too_many_words_and_keys() {
    let phrase = "This isn't a valid recovery phrase. Check each word for typos.";
    // 12 words, valid but the checksum fails.
    let (k, text, ready) = feedback(WORD12_BAD_CHECKSUM);
    assert_eq!(k, ImportFeedbackKind::Invalid(phrase.into()));
    assert_eq!((text.as_str(), ready), (phrase, false));
    // An unknown word in a short phrase, in the middle, and as the 12th word.
    for t in ["legal winner zzzz", "legal zzzz thank", &format!("{} zzzz", words(11))] {
        let (k, text, _) = feedback(t);
        assert_eq!(k, ImportFeedbackKind::Invalid(phrase.into()), "{t}");
        assert!(!text.to_lowercase().contains("mnemonic") && !text.contains("zzzz") && !text.contains("word 1"), "{text}");
    }
    // 25 words can never become valid.
    assert_eq!(feedback(&words(25)).0, ImportFeedbackKind::Invalid(phrase.into()));
    // A key in progress: an xprv prefix, hex of the wrong length, nonsense.
    let key = "This isn't a valid key.";
    for t in ["zzzzzzzzzz", "5Kb8!", "legalx winner"] {
        let (k, text, ready) = feedback(t);
        if t == "legalx winner" {
            assert_eq!(k, ImportFeedbackKind::Invalid(phrase.into()));
            continue;
        }
        assert_eq!((k, text.as_str(), ready), (ImportFeedbackKind::Invalid(key.into()), key, false), "{t}");
    }
    // A key for another network: the same plain message, no jargon.
    let (k, text, _) = feedback("xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi");
    assert_eq!(k, ImportFeedbackKind::Invalid(key.into()));
    assert!(!text.to_lowercase().contains("xprv"), "{text}");
}

#[test]
fn a_valid_phrase_and_the_old_jargon_are_unchanged_or_gone() {
    assert_eq!(feedback(ABANDON).0, ImportFeedbackKind::Valid("12-word recovery phrase".into()));
    for t in [WORD12_BAD_CHECKSUM, "legal zzzz", "xprv9s", "nonsense"] {
        let (_, text, _) = feedback(t);
        assert!(!text.to_lowercase().contains("mnemonic"), "{text}");
    }
}

#[test]
fn the_import_fixtures_are_what_the_handler_produces() {
    for (name, typed_text) in [("import-key-invalid", "legal winner thank yellow zzzz"), ("import-key-incomplete", "legal winner thank")] {
        let fx = crate::fixture::fixture(name).unwrap().import_key;
        let mut st = stub();
        st.view.ui.screen = Route::ImportKey;
        typed(&mut st, typed_text);
        assert_eq!(fx.import_text.as_str(), typed_text, "{name}");
        assert_eq!(st.view.import_key.import_feedback_kind, fx.import_feedback_kind, "{name}");
        assert_eq!(st.view.import_key.import_feedback, fx.import_feedback, "{name}");
        assert_eq!((st.view.import_key.import_ready, st.view.import_key.import_feedback_ok), (fx.import_ready, fx.import_feedback_ok), "{name}");
    }
}

#[test]
fn partial_input_that_is_not_words_never_shows_a_nonsense_count() {
    let typing = ImportFeedbackKind::Incomplete("Keep typing…".into());
    for t in ["ab", "aban", "xprv9s2", "tprv8ZgxMBicQKsPd", "xpub6", "tr(", "[a1b2c3d4/86'", "5Kb8", "0123abcd0123abcd0123abcd", &"ab12".repeat(15)] {
        let (k, text, ready) = feedback(t);
        assert_eq!((k, text.as_str(), ready), (typing.clone(), "Keep typing…", false), "{t}");
    }
    let n = |t: &str, want: &str| {
        let (k, text, ready) = feedback(t);
        assert_eq!((k, text.as_str(), ready), (ImportFeedbackKind::Incomplete(want.into()), want, false), "{t}");
    };
    n("abandon", "1 of 12 words");
    n("abandon ab", "1 of 12 words");
    n("abandon abandon ab", "2 of 12 words");
    // 63 hex characters are a key in progress; 64 are a key.
    assert_eq!(feedback(&"1f".repeat(31)).0, typing.clone());
    assert_eq!(feedback(&format!("{}1", "1f".repeat(31))).0, typing);
    assert!(matches!(feedback(&"11".repeat(32)).0, ImportFeedbackKind::Valid(_)));
}

#[test]
fn huge_input_is_rejected_before_any_per_word_work() {
    let key = ImportFeedbackKind::Invalid("This isn't a valid key.".into());
    let (k, _, ready) = feedback(&"abandon ".repeat(700));
    assert_eq!((k, ready), (key.clone(), false), "over 4096 characters");
    let (k, text, _) = feedback(&words(25));
    assert!(matches!(k, ImportFeedbackKind::Invalid(_)) && !text.contains("of 24"), "more than 24 words");
    assert!(matches!(feedback(&"abandon ".repeat(30)).0, ImportFeedbackKind::Invalid(_)));
}

#[test]
fn the_valid_line_never_says_mnemonic() {
    let (k, text, ready) = feedback(ABANDON);
    assert!(ready && matches!(k, ImportFeedbackKind::Valid(_)));
    assert_eq!(text, "12-word recovery phrase · OK — opens your notebooks");
    for t in [&"11".repeat(32)[..], "L1uyy5qTuGrVXrmrsvHWHgVzW9kKdrp27wBC7Vs6nZDgsPHWgABX"] {
        let (_, text, _) = feedback(t);
        assert!(!text.to_lowercase().contains("mnemonic"), "{text}");
    }
}
