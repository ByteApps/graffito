//! What a screen says when the key store refuses the wallet's key, or a file
//! cannot be read: one sentence per place and kind, never the error's own text.
//! Every case goes in through the tap and the answer of the real app.

use super::review_plaintext_tests::funded;
use super::unlock_tests::{key, Answer, App};
use super::*;
use crate::{copy, Action, TestHost, *};
use app_core::notes_core::Network;
use std::collections::HashMap;

const WORDS: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";

/// Errors with no sentence of their own, as the platforms word them. The last
/// one only starts like the refusal of a locked phone.
const OTHER_ERRORS: [&str; 5] = [
    "SecItemCopyMatching failed (-25308)",
    "authentication timed out",
    "Java exception was thrown :: java.security.ProviderException: Keystore operation failed",
    boot_keys::KEYCHAIN_WORKER_FAILED,
    "the phone is locked :: x",
];

fn welcome() -> State {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let none = HashMap::new;
    let mut st = State::stub(Arc::new(TestHost::new()), Network::Regtest, none(), none(), HashMap::new(), HashMap::new());
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    st.data_dir = std::env::temp_dir().join(format!("graffito-key-words-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&st.data_dir).unwrap();
    st.view.ui.screen = Route::Onboarding;
    st
}

fn run(st: &mut State, a: impl Into<Action>) {
    st.dispatch_for_test(a.into());
    while !st.effects.is_empty() {
        for Effect::Invoke(a) in std::mem::take(&mut st.effects) {
            st.dispatch_for_test(a);
        }
    }
}

fn settings() -> State {
    let mut st = funded();
    st.view.ui.screen = Route::Settings;
    st
}

/// The four places that read the wallet's key, and the line each one shows.
const READS: [(&str, fn(Answer) -> State); 4] = [
    ("a tap", |r| {
        let mut app = App::locked(settings());
        app.tap(UiAction::SetIcloudBackup(true));
        app.answer(r);
        app.st
    }),
    ("the boot read", |r| {
        let mut st = welcome();
        st.auto_unlock = true;
        st.begin_boot_saved_key_check();
        st.apply_unlock_result(r);
        st
    }),
    ("the door", |r| {
        let mut st = welcome();
        st.view.onboarding.saved_key_present = true;
        assert!(st.begin_restore_saved_key());
        st.finish_restore(r);
        st
    }),
    ("a reveal", |r| {
        let mut st = settings();
        st.apply_reveal_private(r);
        st
    }),
];

#[test]
fn a_key_that_cannot_be_read_is_said_in_a_sentence() {
    graffito_platform::force_memory_keychain();
    // Per kind: a tap, the boot read, the door, a reveal. Welcome shows a lost
    // key on its card and a missing one by the door that goes.
    let lost = copy::KEYSTORE_KEY_LOST_TITLE;
    let shown = "authentication cancelled";
    let mut kinds: Vec<(Answer, [&str; 4])> = vec![
        (Err("cancelled".into()), [copy::UNLOCK_CANCELLED, copy::NOT_UNLOCKED, copy::NOT_UNLOCKED, shown]),
        (Err(keychain::KEY_LOCKED.into()), [copy::UNLOCK_CANCELLED, copy::NOT_UNLOCKED, copy::NOT_UNLOCKED, shown]),
        (Err(keychain::KEY_LOST.into()), [lost, "", "", lost]),
        (Ok(None), [copy::UNLOCK_NO_KEY, "", "", copy::NO_KEY_TO_REVEAL]),
    ];
    let unread = copy::SAVED_KEY_UNREAD;
    kinds.extend(OTHER_ERRORS.map(|e| (Err(e.into()), [unread, unread, unread, copy::SAVED_KEY_UNREAD_REVEAL])));
    for (answer, lines) in kinds {
        for ((place, read), line) in READS.iter().zip(lines) {
            let st = read(answer.clone());
            assert_eq!(st.view.ui.status, line, "{place}: {:?}", answer.as_ref().err());
            assert_eq!(st.view.onboarding.key_lost, answer == Err(keychain::KEY_LOST.into()), "{place}");
        }
    }
    // The places do read: with the key, none of them says any of this.
    for (place, read) in READS {
        let st = read(key("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"));
        assert!(!st.view.ui.status.contains("could not"), "{place}: {}", st.view.ui.status);
    }
}

/// The key store gave a text that is no key. What the parser says of it may
/// repeat it, so the screen gets a sentence.
#[test]
fn a_saved_text_that_is_no_key_is_said_in_a_sentence() {
    graffito_platform::force_memory_keychain();
    let says = [None, Some(copy::SAVED_KEY_UNUSABLE), Some(copy::SAVED_KEY_UNUSABLE), Some(copy::KEY_NOT_SHOWN)];
    for text in ["zebra zebra hunter2", "xprv9hunter2", "Khunter2"] {
        for ((place, read), line) in READS.iter().zip(says) {
            let Some(line) = line else { continue }; // a tap compares it with the open wallet first
            assert_eq!(read(key(text)).view.ui.status, line, "{place}: {text}");
        }
        // The quiz, an import, and another notebook or account show this one.
        for persist in [false, true] {
            assert_eq!(welcome().activate(text, persist), Err(copy::KEY_NOT_OPENED.to_string()), "{text}");
        }
    }
}

/// A write that failed late may still have saved the key.
#[test]
fn a_failed_save_does_not_say_that_the_key_is_not_saved() {
    let line = SeedNotStored::Failed.line();
    assert!(!line.contains("could not be saved") && line.contains("may or may not be saved"), "{line}");
}

fn fail_next_store(e: &'static str) {
    SEED_STORE_ERROR.with(|s| s.set(e));
    FAIL_NEXT_SEED_STORE.with(|f| f.set(true));
}

#[test]
fn a_key_that_cannot_be_saved_is_said_in_a_sentence() {
    graffito_platform::force_memory_keychain();
    let locked = (keychain::KEY_LOCKED, copy::KEY_NOT_SAVED_LOCKED, copy::ICLOUD_BACKUP_LOCKED);
    let failed = OTHER_ERRORS.map(|e| (e, copy::KEY_NOT_SAVED, copy::ICLOUD_BACKUP_FAILED));
    for (e, says, icloud) in [locked].into_iter().chain(failed) {
        // The end of the quiz. The words stay, and the same tap works after it.
        let mut st = welcome();
        run(&mut st, OnboardingAction::DoorCreateDevice(12));
        run(&mut st, BackupWordsAction::BackupContinue);
        let phrase = st.keys.pending_mnemonic.clone().expect("staged words");
        let words: Vec<&str> = phrase.split(' ').collect();
        let answer = st.quiz_indices.iter().map(|i| words[*i]).collect::<Vec<_>>().join(" ");
        fail_next_store(e);
        run(&mut st, QuizAction::QuizSubmit(Secret::from(answer.as_str())));
        assert_eq!((st.view.ui.status.as_str(), st.view.ui.screen), (says, Route::Quiz), "quiz: {e}");
        assert!(st.keys.pending_mnemonic.is_some() && st.ident.is_none(), "quiz: {e}");
        run(&mut st, QuizAction::QuizSubmit(Secret::from(answer.as_str())));
        assert_eq!(st.view.ui.screen, Route::Notebooks, "quiz again: {e}");

        // Confirm on the import screen.
        let mut st = welcome();
        run(&mut st, OnboardingAction::DoorImport);
        fail_next_store(e);
        run(&mut st, ImportKeyAction::ImportConfirm(Secret::from(WORDS)));
        assert_eq!((st.view.import_key.import_feedback.as_str(), st.view.ui.screen), (says, Route::ImportKey), "import: {e}");
        assert_eq!(st.view.import_key.import_feedback_kind, ImportFeedbackKind::Invalid(says.into()), "import: {e}");
        run(&mut st, ImportKeyAction::ImportConfirm(Secret::from(WORDS)));
        assert_eq!(st.view.ui.screen, Route::Notebooks, "import again: {e}");

        // The iCloud switch, which goes back.
        let was = st.icloud_backup;
        fail_next_store(e);
        run(&mut st, UiAction::SetIcloudBackup(!was));
        assert_eq!((st.view.ui.status.as_str(), st.icloud_backup, st.view.ui.icloud_backup), (icloud, was, was), "iCloud: {e}");
    }
}

#[test]
fn a_contacts_key_file_that_cannot_be_read_is_said_in_a_sentence() {
    let mut st = settings();
    let host = Arc::new(TestHost::new());
    host.fail_next_pick("EACCES (Permission denied)");
    st.host = host;
    run(&mut st, ModalsAction::ContactPqFile);
    assert_eq!(st.view.modals.rename_pq_error, copy::QUANTUM_KEY_FILE_UNREADABLE);
}

/// The raw forms in `text`: a short name, a colon, and the error's own text.
fn raw_forms(text: &str) -> Vec<&str> {
    const NAMES: [&str; 8] = ["keychain", "icloud", "keystore", "key store", "file", "stored key failed", "export", "network switch"];
    text.lines()
        .filter(|l| {
            let l = l.to_lowercase();
            NAMES.iter().any(|n| l.contains(&format!("\"{n}: ")) || l.contains(&format!("{n}: {{")))
        })
        .collect()
}

/// No source of this crate builds a line for the screen that way, tests and
/// comments included.
#[test]
fn no_source_shows_a_key_store_error_as_it_is() {
    for form in ["format!(\"file: {e}\")", "format!(\"keychain: {e}\")", "format!(\"iCloud: {}\", e)", "\"keychain: \".to_string() + &e"] {
        assert_eq!(raw_forms(form), [form]);
    }

    let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src")];
    let mut seen = 0;
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                seen += 1;
                let text = std::fs::read_to_string(&path).unwrap();
                let this = path.ends_with("key_error_words_tests.rs");
                assert!(this || raw_forms(&text).is_empty(), "{}: {:?}", path.display(), raw_forms(&text));
            }
        }
    }
    assert!(seen > 60, "{seen} sources");
}
