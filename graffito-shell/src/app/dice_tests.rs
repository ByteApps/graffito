//! The dice screen: with the device's randomness mixed in, and the dice only.
//! Through the app's own actions; what a key is made of is in
//! `app-core/src/identity.rs`.

use super::*;
use crate::{copy, Action, BackupWordsAction, DiceAction, DiceMode, DiceWarningKind, EntropySourceAction, OnboardingAction, UiAction};
use app_core::identity::mnemonic_from_dice;

/// 120 rolls of an ordinary look: no pattern, no number too often.
const ROLLS: &str = "316453643224654352455116231161364146411125616236422524215215164613155164521413654436312632566535552315233522346422616315";

fn welcome() -> State {
    let none = HashMap::new;
    let mut st = State::stub(Arc::new(crate::TestHost::new()), Network::Regtest, none(), none(), HashMap::new(), HashMap::new());
    st.view.ui.screen = Route::Onboarding;
    st.settle_screens();
    st
}

fn tap(st: &mut State, a: impl Into<Action>) {
    let ctx = crate::driver::Ctx::stub(false, st.poster.clone());
    st.dispatch_action(a.into(), &ctx);
    st.settle_screens();
}

fn back(st: &mut State) {
    assert!(st.nav_back(&AtomicBool::new(false), &mut |_| {}));
    st.settle_screens();
}

fn roll(st: &mut State, rolls: &str) {
    for r in rolls.bytes() {
        tap(st, UiAction::DiceRoll((r - b'0') as i32));
    }
}

fn mode(st: &State) -> DiceMode {
    st.view.dice.dice_mode
}

fn words(st: &State) -> Option<Zeroizing<String>> {
    st.keys.pending_mnemonic.clone()
}

/// Count, goal, needed, missing, ready.
fn numbers(st: &State) -> (i32, i32, i32, i32, bool) {
    let d = &st.view.dice;
    (st.view.ui.dice_count, d.dice_goal, d.dice_needed, d.dice_missing, d.dice_ready)
}

fn fingerprint(st: &State) -> String {
    format!("{}{}", st.view.ui.dice_hash.as_str(), st.view.dice.dice_hash2.as_str())
}

#[test]
fn mixed_needs_no_roll_and_every_key_is_new() {
    let mut seen = Vec::new();
    for rolls in ["", "", "4", "4", "666666666666", &ROLLS[..99], &ROLLS[..99]] {
        let mut st = welcome();
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        assert_eq!((st.view.ui.screen, mode(&st)), (Route::Dice, DiceMode::Mixed));
        assert_eq!(numbers(&st), (0, 99, 0, 0, true));
        roll(&mut st, rolls);
        assert_eq!(numbers(&st), (rolls.len() as i32, 99, 0, 0, true));
        assert_eq!((fingerprint(&st).as_str(), st.view.dice.dice_warning_kind), ("", DiceWarningKind::None), "{rolls}");
        assert!(st.view.dice.dice_warning.is_empty());
        tap(&mut st, DiceAction::DiceContinue);
        let made = words(&st).expect("a phrase");
        assert_eq!((st.view.ui.screen, made.split(' ').count()), (Route::BackupWords, 24));
        assert!(!st.view.backup_words.seed_from_dice, "not from the dice alone");
        assert!(st.keys.dice_rolls.is_empty() && mode(&st) == DiceMode::DiceOnly, "both go with the key");
        if !rolls.is_empty() {
            assert!(mnemonic_from_dice(&ROLLS[..99], 24).unwrap().to_string() != *made);
        }
        assert!(!seen.contains(&made), "the same key twice");
        seen.push(made);
    }
}

/// The screens of today send these, and say "dice only": nothing is mixed in,
/// the minimum holds and the key can be made again by hand.
#[test]
fn the_doors_of_today_use_the_dice_only() {
    let doors: [(&str, Vec<Action>, usize, usize); 4] = [
        ("12", vec![OnboardingAction::DoorCreateDice(12).into()], 12, 50),
        ("18", vec![OnboardingAction::DoorCreateDice(18).into()], 18, 75),
        ("24", vec![OnboardingAction::DoorCreateDice(24).into()], 24, 99),
        (
            "entropy source",
            vec![OnboardingAction::DoorCreate(24).into(), EntropySourceAction::PickEntropySource("dice".into()).into()],
            24,
            99,
        ),
    ];
    for (name, door, count, need) in doors {
        let mut st = welcome();
        // Whatever the mode was before.
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        roll(&mut st, "123");
        back(&mut st);
        for a in door {
            tap(&mut st, a);
        }
        assert_eq!((st.view.ui.screen, mode(&st)), (Route::Dice, DiceMode::DiceOnly), "{name}");
        tap(&mut st, UiAction::DiceClear);
        roll(&mut st, &ROLLS[..need - 1]);
        assert_eq!(numbers(&st), (need as i32 - 1, need as i32, need as i32, 1, false), "{name}");
        tap(&mut st, DiceAction::DiceContinue);
        assert!(words(&st).is_none() && st.view.ui.screen == Route::Dice, "{name}: one roll short");
        roll(&mut st, &ROLLS[need - 1..need]);
        assert_eq!(numbers(&st), (need as i32, need as i32, need as i32, 0, true), "{name}");
        let hash = hex::encode(app_core::identity::dice_entropy(&ROLLS[..need]).unwrap());
        assert_eq!(fingerprint(&st), hash, "{name}");
        tap(&mut st, DiceAction::DiceContinue);
        assert_eq!(*words(&st).unwrap(), mnemonic_from_dice(&ROLLS[..need], count).unwrap().to_string(), "{name}");
        assert!(st.view.backup_words.seed_from_dice, "{name}");
        assert_eq!((fingerprint(&st).as_str(), st.keys.dice_rolls.len()), ("", 0), "{name}: gone with the rolls");
    }
}

/// The user goes on rolling where they were.
#[test]
fn a_key_that_is_not_made_changes_nothing() {
    let mut st = welcome();
    tap(&mut st, OnboardingAction::DoorCreateDice(24));
    roll(&mut st, &ROLLS[..98]);
    let staged = app_core::identity::generate_mnemonic(12).unwrap().to_string();
    for pending in [None, Some(Zeroizing::new(staged))] {
        st.keys.pending_mnemonic = pending.clone();
        let hash = fingerprint(&st);
        tap(&mut st, DiceAction::DiceContinue);
        assert!(!st.view.ui.status.is_empty(), "it says why");
        assert!(*st.keys.dice_rolls == ROLLS[..98] && words(&st) == pending);
        assert_eq!((st.view.ui.screen, mode(&st)), (Route::Dice, DiceMode::DiceOnly));
        assert!(hash.len() == 64 && fingerprint(&st) == hash);
    }
}

#[test]
fn the_switch_keeps_the_rolls_and_decides_the_key() {
    let mut st = welcome();
    tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
    roll(&mut st, &ROLLS[..46]);
    tap(&mut st, DiceAction::DiceUseOnly);
    assert_eq!((mode(&st), numbers(&st)), (DiceMode::DiceOnly, (46, 99, 99, 53, false)));
    assert_eq!(fingerprint(&st).len(), 64);
    tap(&mut st, DiceAction::DiceContinue);
    assert!(words(&st).is_none(), "the minimum holds");
    tap(&mut st, DiceAction::DiceUseMixed);
    assert_eq!((mode(&st), numbers(&st), fingerprint(&st)), (DiceMode::Mixed, (46, 99, 0, 0, true), String::new()));
    // Undo and Start over leave the switch where it is.
    tap(&mut st, DiceAction::DiceUseOnly);
    tap(&mut st, DiceAction::DiceUndo);
    assert_eq!((mode(&st), numbers(&st)), (DiceMode::DiceOnly, (45, 99, 99, 54, false)));
    tap(&mut st, UiAction::DiceClear);
    assert_eq!((mode(&st), numbers(&st)), (DiceMode::DiceOnly, (0, 99, 99, 99, false)));
    // The last position decides, and nothing of the other gets in.
    for (last, only) in [(DiceAction::DiceUseOnly, true), (DiceAction::DiceUseMixed, false)] {
        let mut st = welcome();
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        roll(&mut st, &ROLLS[..99]);
        for a in [DiceAction::DiceUseOnly, DiceAction::DiceUseMixed, last] {
            tap(&mut st, a);
        }
        tap(&mut st, DiceAction::DiceContinue);
        let by_hand = mnemonic_from_dice(&ROLLS[..99], 24).unwrap().to_string();
        assert_eq!((*words(&st).unwrap() == by_hand, st.view.backup_words.seed_from_dice), (only, only));
    }
}

#[test]
fn the_mode_ends_with_the_rolls() {
    type Way = fn(&mut State);
    let ways: [(&str, Way); 5] = [
        ("import", |st| tap(st, OnboardingAction::DoorImport)),
        ("device", |st| tap(st, OnboardingAction::DoorCreateDevice(24))),
        ("entropy source", |st| tap(st, OnboardingAction::DoorCreate(24))),
        ("another length", |st| tap(st, OnboardingAction::DoorCreateDice(12))),
        ("own randomness", |st| {
            crate::ViewInput::EntropySalt("mine".into()).apply(&mut st.view);
            tap(st, OnboardingAction::DoorCreateWithSalt(24));
        }),
    ];
    for (way, go) in ways {
        for switch in [DiceAction::DiceUseMixed, DiceAction::DiceUseOnly] {
            let mut st = welcome();
            tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
            roll(&mut st, "1234");
            tap(&mut st, switch);
            let only = mode(&st) == DiceMode::DiceOnly;
            assert_eq!(fingerprint(&st).len(), if only { 64 } else { 0 });
            back(&mut st);
            assert_eq!(st.view.ui.screen, Route::Onboarding);
            go(&mut st);
            assert!(st.keys.dice_rolls.is_empty() && mode(&st) == DiceMode::DiceOnly, "{way}");
            // The dice screen, opened again, shows the fingerprint of no rolls.
            let none = hex::encode(app_core::identity::dice_entropy("").unwrap());
            let want = if st.view.ui.screen == Route::Dice { none.as_str() } else { "" };
            assert_eq!(fingerprint(&st), want, "{way}");
        }
    }
    // Kept rolls keep it; without any, the door starts mixed again.
    let mut st = welcome();
    for (rolls, want) in [("12", DiceMode::DiceOnly), ("", DiceMode::Mixed)] {
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        tap(&mut st, UiAction::DiceClear);
        roll(&mut st, rolls);
        tap(&mut st, DiceAction::DiceUseOnly);
        back(&mut st);
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        assert_eq!((mode(&st), st.view.ui.dice_count), (want, rolls.len() as i32));
        back(&mut st);
    }
    // The switch exists on its screen only.
    tap(&mut st, OnboardingAction::DoorCreateDevice(24));
    tap(&mut st, DiceAction::DiceUseMixed);
    assert_eq!(mode(&st), DiceMode::DiceOnly);
}

/// So does the wallet that is forgotten (an erase).
#[test]
fn a_forgotten_wallet_takes_the_rolls_along() {
    let mut st = welcome();
    tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
    roll(&mut st, "1234");
    st.forget_wallet();
    assert!(st.keys.dice_rolls.is_empty() && mode(&st) == DiceMode::DiceOnly);
    tap(&mut st, OnboardingAction::DoorCreateDice(24));
    roll(&mut st, "1234");
    assert_eq!(fingerprint(&st).len(), 64);
    st.forget_wallet();
    assert_eq!((fingerprint(&st).as_str(), st.keys.dice_rolls.len()), ("", 0));
}

/// "Regenerate" after a mixed key is an ordinary new key.
#[test]
fn a_new_phrase_after_a_mixed_one_has_no_rolls_left() {
    let mut st = welcome();
    tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
    roll(&mut st, "12");
    tap(&mut st, DiceAction::DiceContinue);
    let first = words(&st);
    tap(&mut st, BackupWordsAction::RegenerateWords);
    assert!(words(&st).is_some() && words(&st) != first && !st.view.backup_words.seed_from_dice);
}

#[test]
fn one_warning_at_a_time_and_only_for_dice_only() {
    // 20 rolls: a third of them sixes, without a pattern.
    let often = "61626364656261656364";
    for (rolls, kind, line) in [
        (&ROLLS[..99], DiceWarningKind::None, ""),
        (often, DiceWarningKind::OneNumber, copy::DICE_ONE_NUMBER),
        ("12312312312", DiceWarningKind::Pattern, copy::DICE_PATTERN),
        ("12345612", DiceWarningKind::Pattern, copy::DICE_PATTERN),
        // Both: the pattern.
        ("66666666666666666666", DiceWarningKind::Pattern, copy::DICE_PATTERN),
    ] {
        let mut st = welcome();
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        roll(&mut st, rolls);
        assert_eq!((st.view.dice.dice_warning_kind, st.view.dice.dice_warning.as_str()), (DiceWarningKind::None, ""));
        tap(&mut st, DiceAction::DiceUseOnly);
        assert_eq!((st.view.dice.dice_warning_kind, st.view.dice.dice_warning.as_str()), (kind, line), "{rolls}");
        tap(&mut st, DiceAction::DiceUseMixed);
        assert_eq!((st.view.dice.dice_warning_kind, st.view.dice.dice_warning.as_str()), (DiceWarningKind::None, ""));
    }
    // It never blocks.
    let mut st = welcome();
    tap(&mut st, OnboardingAction::DoorCreateDice(12));
    roll(&mut st, &"6".repeat(50));
    assert_eq!((st.view.dice.dice_warning_kind, st.view.dice.dice_ready), (DiceWarningKind::Pattern, true));
    tap(&mut st, DiceAction::DiceContinue);
    assert_eq!(st.view.ui.screen, Route::BackupWords);
}

/// Roll, Create, Create in quick succession: the second one comes when the
/// words are already on screen. The phrase stays the one made with the rolls,
/// and no error about missing rolls shows next to it.
#[test]
fn a_second_create_leaves_the_first_phrase() {
    for (switch, rolls) in [
        (DiceAction::DiceUseMixed, "4"),
        (DiceAction::DiceUseMixed, &ROLLS[..99]),
        (DiceAction::DiceUseOnly, &ROLLS[..99]),
    ] {
        let mut st = welcome();
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        roll(&mut st, rolls);
        tap(&mut st, switch);
        tap(&mut st, DiceAction::DiceContinue);
        let first = words(&st).expect("a phrase");
        let shown = st.view.ui.backup_words.clone();
        for at in [Route::BackupWords, Route::Quiz] {
            if at == Route::Quiz {
                tap(&mut st, BackupWordsAction::BackupContinue);
            }
            tap(&mut st, DiceAction::DiceContinue);
            // `assert!`: a failure must not print the phrase.
            assert!(words(&st).as_ref() == Some(&first) && st.view.ui.backup_words == shown, "the first phrase stays");
            assert_eq!((st.view.ui.screen, st.view.ui.status.as_str()), (at, ""));
        }
    }
}

/// The rolls and the switch are kept on the way back to Welcome: a late
/// Create there makes nothing, and the screen opened again still does.
#[test]
fn a_create_after_back_waits_for_the_dice_screen() {
    for (switch, rolls) in [
        (DiceAction::DiceUseMixed, ""),
        (DiceAction::DiceUseMixed, "123"),
        (DiceAction::DiceUseOnly, &ROLLS[..99]),
    ] {
        let mut st = welcome();
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        roll(&mut st, rolls);
        tap(&mut st, switch);
        back(&mut st);
        tap(&mut st, DiceAction::DiceContinue);
        assert!(words(&st).is_none() && *st.keys.dice_rolls == *rolls);
        assert_eq!((st.view.ui.screen, st.view.ui.status.as_str()), (Route::Onboarding, ""));
        // Twice: with the kept rolls, and again after Back from the words.
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        tap(&mut st, DiceAction::DiceContinue);
        let first = words(&st).expect("a phrase");
        assert_eq!(st.view.ui.screen, Route::BackupWords);
        back(&mut st);
        assert_eq!(st.view.ui.screen, Route::Onboarding);
        tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
        assert_eq!((mode(&st), numbers(&st)), (DiceMode::Mixed, (0, 99, 0, 0, true)));
        tap(&mut st, DiceAction::DiceContinue);
        assert!(words(&st).is_some_and(|w| w != first));
        assert_eq!(st.view.ui.screen, Route::BackupWords);
    }
}

/// "Regenerate" that comes after Continue: the quiz is about the words the
/// user wrote down, so they stay.
#[test]
fn a_late_regenerate_leaves_the_phrase_of_the_quiz() {
    let mut st = welcome();
    tap(&mut st, OnboardingAction::DoorCreateDiceMixed);
    roll(&mut st, "12");
    tap(&mut st, DiceAction::DiceContinue);
    let first = words(&st);
    tap(&mut st, BackupWordsAction::BackupContinue);
    tap(&mut st, BackupWordsAction::RegenerateWords);
    assert!(words(&st) == first, "the phrase of the quiz stays");
    assert_eq!(st.view.ui.screen, Route::Quiz);
    // Back to the words and to Welcome: there is no phrase, and none is made.
    back(&mut st);
    back(&mut st);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    tap(&mut st, BackupWordsAction::RegenerateWords);
    assert!(words(&st).is_none());
}
