//! Eight check words of a contact card in the import field: the screen says so after a paste, a
//! scan or leaving the field, never while someone types.

use super::boot_keys::SCRIPTED_PERSON;
use super::nbk_contract_tests::boot;
use super::*;
use crate::scan::{Fed, Outcome, ScanRouter};
use crate::{Action, Effect, ImportFeedbackKind, ImportKeyAction, ImportQuestion, OnboardingAction, ScanPurpose, Secret, UiAction, ViewInput};
use app_core::notes_core::note_format::card::short_code_words;

const PHRASE: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";

fn check_words() -> String {
    short_code_words(&[7; 32]).join(" ")
}

fn first_words(n: usize) -> String {
    let words = format!("{} abandon ability able about", check_words());
    words.split(' ').take(n).collect::<Vec<_>>().join(" ")
}

fn run(st: &mut State, a: impl Into<Action>) {
    st.dispatch_for_test(a.into());
    while !st.effects.is_empty() {
        for Effect::Invoke(a) in std::mem::take(&mut st.effects) {
            st.dispatch_for_test(a);
        }
    }
}

fn at_import(new_notebooks: bool) -> State {
    let mut st = boot(new_notebooks);
    run(&mut st, OnboardingAction::DoorImport);
    assert_eq!(st.view.ui.screen, Route::ImportKey);
    st
}

fn set(st: &mut State, text: &str) {
    ViewInput::ImportText(Secret::from(text)).apply(&mut st.view);
    run(st, ImportKeyAction::ImportChanged(Secret::from(text)));
}

/// One change for each letter. The hint is there at none of them.
fn typed(st: &mut State, text: &str) {
    for end in 1..=text.len() {
        set(st, &text[..end]);
        assert!(!hinted(st), "while typing, after {end} letters");
    }
}

fn pasted(st: &mut State, text: &str) {
    st.host.set_clipboard_text(text);
    run(st, ImportKeyAction::PasteImport);
}

fn scanned(st: &mut State, text: &str) {
    run(st, ImportKeyAction::ImportScan);
    let Ok(Fed::Done(outcome)) = ScanRouter::new(ScanPurpose::ImportKey).feed(text.as_bytes()) else {
        panic!("one code is the whole text")
    };
    assert!(matches!(outcome, Outcome::ImportKey(_)));
    outcome.apply(st);
    while let Some(Effect::Invoke(a)) = st.effects.pop() {
        st.dispatch_for_test(a);
    }
}

fn left(st: &mut State, text: &str) {
    typed(st, text);
    run(st, ImportKeyAction::ImportFieldLeft);
}

const WAYS: [(&str, fn(&mut State, &str)); 3] = [("paste", pasted), ("scan", scanned), ("leaving", left)];

fn hinted(st: &State) -> bool {
    let hint = crate::copy::notebooks_cards::IMPORT_HAS_CHECK_WORDS;
    let v = &st.view.import_key;
    let kind = v.import_feedback_kind == ImportFeedbackKind::Invalid(hint.into());
    assert_eq!(kind, v.import_feedback == hint, "both say it or none");
    assert!(!kind || !v.import_ready && !v.import_feedback_ok);
    kind
}

#[test]
fn eight_check_words_are_named_after_a_paste_a_scan_or_leaving_and_not_before() {
    let words = check_words();
    for (way, arrive) in WAYS {
        for text in [words.clone(), words.to_uppercase(), words.replace(' ', "\n")] {
            let mut st = at_import(true);
            arrive(&mut st, &text);
            assert!(hinted(&st), "{way}");
            assert_eq!(st.view.import_key.import_text.as_str(), text, "{way}: the text stays");
        }
    }
    let mut st = at_import(true);
    typed(&mut st, &words);
    assert_eq!(st.view.import_key.import_feedback, "8 of 12 words");
}

#[test]
fn a_changed_text_takes_the_hint_away() {
    let words = check_words();
    for (way, arrive) in WAYS {
        for next in [format!("{words} "), format!("{words} a"), first_words(7), String::new()] {
            let mut st = at_import(true);
            arrive(&mut st, &words);
            assert!(hinted(&st), "{way}");
            set(&mut st, &next);
            assert!(!hinted(&st), "{way}");
            set(&mut st, &words);
            assert!(!hinted(&st), "{way}: typed back to eight");
        }
    }
}

#[test]
fn nothing_else_gets_the_hint() {
    let words = check_words();
    let unknown = words.replacen(words.split(' ').next().unwrap(), "zzzz", 1);
    let texts = [first_words(7), first_words(9), first_words(12), format!("{words} ab"), unknown, PHRASE.into(), "x".repeat(5000)];
    for (way, arrive) in WAYS {
        for text in &texts {
            let mut st = at_import(true);
            // The text without a way, for what the screen says of it.
            set(&mut st, text);
            let before = st.view.import_key.clone();
            let mut st = at_import(true);
            if way == "leaving" && text.len() > 1000 {
                set(&mut st, text);
                run(&mut st, ImportKeyAction::ImportFieldLeft);
            } else {
                arrive(&mut st, text);
            }
            assert!(!hinted(&st) && st.view.import_key == before, "{way}: {} words", text.split(' ').count());
        }
        let mut st = at_import(false);
        arrive(&mut st, &words);
        assert!(!hinted(&st), "{way}: without the new notebooks");
        assert_eq!(st.view.import_key.import_feedback, "8 of 12 words", "{way}");
    }
}

/// Leaving the field changes nothing but the feedback, also on another page: the line under the
/// button stays, and so does a phrase that can be imported.
#[test]
fn leaving_the_field_changes_nothing_else() {
    let mut st = at_import(true);
    set(&mut st, &check_words());
    st.view.import_key.import_notice = crate::copy::IMPORT_CLIPBOARD_EMPTY.into();
    let mut want = st.view.clone();
    run(&mut st, ImportKeyAction::ImportFieldLeft);
    assert!(hinted(&st));
    want.import_key.import_feedback = st.view.import_key.import_feedback.clone();
    want.import_key.import_feedback_kind = st.view.import_key.import_feedback_kind.clone();
    assert!(st.view == want, "more than the feedback changed");

    run(&mut st, UiAction::NavBack);
    run(&mut st, OnboardingAction::DoorImport);
    assert!(st.view.ui.screen == Route::ImportKey && !hinted(&st), "the door says it anew");
    run(&mut st, UiAction::NavBack);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    let want = st.view.clone();
    run(&mut st, ImportKeyAction::ImportFieldLeft);
    assert!(st.view == want, "not on the import page");
}

/// A paste or a scan whose `ImportChanged` never ran says nothing about words typed on a later
/// visit: Back ends it, and so does the door for one that came late, on Welcome.
#[test]
fn an_arrival_that_was_never_told_ends_with_the_visit() {
    let words = check_words();
    let lost: [(&str, fn(&mut State, &str)); 2] = [
        ("paste", |st, text| {
            st.host.set_clipboard_text(text);
            st.dispatch_for_test(ImportKeyAction::PasteImport.into());
        }),
        ("scan", |st, text| Outcome::ImportKey(Secret::from(text)).apply(st)),
    ];
    for (way, arrive) in lost {
        let mut st = at_import(true);
        arrive(&mut st, &words);
        st.effects.clear();
        assert!(st.import_arrived, "{way}: precondition");
        run(&mut st, UiAction::NavBack);
        assert!(st.view.ui.screen == Route::Onboarding && !st.import_arrived, "{way}: left");

        arrive(&mut st, &words);
        st.effects.clear();
        assert!(st.import_arrived, "{way}: precondition, late");
        run(&mut st, OnboardingAction::DoorImport);
        assert_eq!(st.view.ui.screen, Route::ImportKey);
        assert!(!hinted(&st), "{way}: the door");
        set(&mut st, &words);
        assert!(!hinted(&st), "{way}: eight words typed after it");
    }
}

/// The keyboard goes away late, after Confirm: the open question and the import that waits for the
/// system prompt stay, also when the field has another text by then.
#[test]
fn leaving_the_field_late_leaves_a_waiting_confirm_alone() {
    struct Prompts;
    impl Drop for Prompts {
        fn drop(&mut self) {
            SCRIPTED_PERSON.with(|s| *s.borrow_mut() = None);
        }
    }
    let _prompts = Prompts;
    SCRIPTED_PERSON.with(|s| *s.borrow_mut() = Some(Vec::new()));
    let prompts = || SCRIPTED_PERSON.with(|s| s.borrow().as_ref().unwrap().len());

    fn leave_late(st: &mut State, asked: bool, waits: bool) {
        st.settle_screens();
        let (before, ack) = (st.view.clone(), st.create_replace_ack);
        for text in [PHRASE.to_string(), check_words()] {
            ViewInput::ImportText(Secret::from(text.as_str())).apply(&mut st.view);
            run(st, ImportKeyAction::ImportFieldLeft);
            st.settle_screens(); // the driver's step before each publish
            let hint = st.view.import_key.import_feedback == crate::copy::notebooks_cards::IMPORT_HAS_CHECK_WORDS;
            assert_eq!(hint, text != PHRASE, "the handler ran");
            assert_eq!((st.keys.import_asked.is_some(), st.keys.person_ask.is_some()), (asked, waits));
            assert!(st.create_replace_ack == ack, "the answer to the question stays");
            let mut now = st.view.clone();
            now.import_key = before.import_key.clone();
            assert!(now == before, "more than the import page changed");
            assert_eq!(st.view.import_key.import_notice, before.import_key.import_notice);
        }
        st.view = before;
    }

    let mut st = at_import(true);
    st.asks_import_questions = true;
    st.can_ask_to_unlock = true;
    st.saved_key_present = true;
    st.view.onboarding.saved_key_present = true;
    set(&mut st, PHRASE);
    run(&mut st, ImportKeyAction::ImportConfirm(Secret::from(PHRASE)));
    for question in [ImportQuestion::PublishedPhrase, ImportQuestion::ReplaceKey] {
        assert_eq!((st.view.ui.import_question, prompts()), (question, 0));
        leave_late(&mut st, true, false);
        run(&mut st, UiAction::ImportQuestionAccept(question));
    }
    assert_eq!(prompts(), 1);
    leave_late(&mut st, false, true);
    assert_eq!(prompts(), 1, "not asked again");
    // Only a Confirm that still waits says that it was not confirmed.
    assert_eq!(st.view.import_key.import_notice, "");
    st.finish_person(None);
    assert_eq!(st.view.import_key.import_notice, crate::copy::KEY_NOT_REPLACED);
}
