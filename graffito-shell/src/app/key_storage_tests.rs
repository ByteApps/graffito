//! Where Settings says the saved key is kept, and the words of the
//! key-protection warning (`SettingsView::{key_storage_line,
//! key_warning_title, key_warning_body}`). A host build reports no level, so
//! the tests set what the backend reports through the seam in
//! `screens/settings.rs` and drive the real actions.

use super::REPORTED_KEY_PROTECTION;
use super::*;
use crate::copy::*;
use crate::{Action, ModalsAction, ShellTab, TestHost, UiAction};
use app_core::notes_core::Network;
use keychain::SecurityLevel::{self, *};
use std::collections::HashMap;
use std::sync::Arc;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
/// Account-level public key only: a watch-only wallet.
const TPUB: &str = "tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX";

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// What the backend says from now on, on Android.
fn report(level: SecurityLevel) {
    REPORTED_KEY_PROTECTION.with(|c| c.set(Some((level, level == Software, false))));
}

fn stub() -> State {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    st.data_dir = std::env::temp_dir().join(format!(
        "graffito-key-storage-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&st.data_dir).unwrap();
    st.node_urls.insert("regtest".into(), "http://127.0.0.1:1".into());
    st
}

fn with_key(material: &str) -> State {
    let mut st = stub();
    st.activate(material, false).expect("activate");
    st.ensure_notebook(0);
    st
}

fn open_settings(st: &mut State) {
    st.dispatch_ui(UiAction::SelectTab(ShellTab::Settings));
    assert_eq!(st.view.ui.screen, Route::Settings);
}

fn line(st: &State) -> &str {
    &st.view.settings.key_storage_line
}

fn warning(st: &State) -> (bool, &str, &str) {
    let s = &st.view.settings;
    (s.key_protection_degraded, &s.key_warning_title, &s.key_warning_body)
}

const NO_WARNING: (bool, &str, &str) = (false, "", "");
const ANDROID_WARNING: (bool, &str, &str) = (true, KEY_WARNING_TITLE_ANDROID, KEY_WARNING_BODY_ANDROID);

#[test]
fn settings_says_what_each_level_means() {
    let mut st = with_key(ABANDON);
    for (level, want) in [
        (StrongBox, "This device reports the key is kept in its secure chip."),
        (Tee, "This device reports the key is kept in secure hardware."),
        (UnknownSecure, "This device reports the key is kept in secure hardware."),
        (Software, ""),
        (Unknown, ""),
    ] {
        report(level);
        open_settings(&mut st);
        assert_eq!(line(&st), want, "{level:?}");
        assert_eq!(warning(&st), if level == Software { ANDROID_WARNING } else { NO_WARNING }, "{level:?}");
    }
}

/// Off Android no level is reported; Apple's warning has its own words, and
/// a line never stands next to a warning.
#[test]
fn apple_has_its_own_warning_and_no_line() {
    let mut st = with_key(ABANDON);
    open_settings(&mut st);
    assert_eq!((line(&st), warning(&st)), ("", NO_WARNING), "a host build, nothing set");
    for level in [Unknown, Tee] {
        REPORTED_KEY_PROTECTION.with(|c| c.set(Some((level, true, true))));
        open_settings(&mut st);
        assert_eq!(line(&st), "");
        assert_eq!(warning(&st), (true, KEY_WARNING_TITLE_APPLE, KEY_WARNING_BODY_APPLE));
    }
}

#[test]
fn no_line_without_a_private_key() {
    report(Tee);
    let mut st = stub();
    open_settings(&mut st);
    assert_eq!(line(&st), "", "no identity");
    let mut st = with_key(TPUB);
    open_settings(&mut st);
    assert_eq!(line(&st), "", "watch-only");
    report(Software);
    let mut st = stub();
    open_settings(&mut st);
    assert_eq!(warning(&st), NO_WARNING, "no identity, nothing to warn about");
}

/// The view itself is cleared: nothing on Welcome recomputes it.
#[test]
fn a_reset_takes_the_line_and_the_warning_down() {
    for level in [StrongBox, Software] {
        report(level);
        let mut st = with_key(ABANDON);
        open_settings(&mut st);
        assert!(!line(&st).is_empty() || warning(&st).0, "something to take down");
        // The backend forgets the level on a delete; the view must not depend on it.
        st.on_open_reset_confirm();
        st.dispatch_modals(ModalsAction::ResetIdentity);
        assert_eq!(st.view.ui.screen, Route::Onboarding);
        assert_eq!((line(&st), warning(&st)), ("", NO_WARNING), "{level:?}");
    }
}

/// A store (import, then the backup switch while Settings is open) and an
/// account switch each show the level of the key in use now.
#[test]
fn the_line_follows_a_store_and_an_account_change() {
    let mut st = stub();
    st.view.ui.screen = Route::Onboarding; // where a boot with no saved key starts
    st.dispatch_onboarding(crate::OnboardingAction::DoorImport);
    assert_eq!(st.view.ui.screen, Route::ImportKey);
    report(StrongBox);
    st.dispatch_for_test(Action::ImportKey(crate::ImportKeyAction::ImportConfirm(crate::Secret::from(ABANDON))));
    assert!(st.ident.is_some(), "imported");
    open_settings(&mut st);
    assert_eq!(line(&st), KEY_STORAGE_STRONGBOX);

    report(Tee);
    st.on_set_icloud_backup(false);
    assert_eq!(line(&st), KEY_STORAGE_TEE, "stored again with Settings open");

    report(StrongBox); // not UnknownSecure: it reads the same as Tee
    st.dispatch_account_picker(crate::AccountPickerAction::PickAccount(1));
    assert_eq!(st.account, 1);
    open_settings(&mut st);
    assert_eq!(line(&st), KEY_STORAGE_STRONGBOX);
}

/// The boot unlock's load read the level.
#[test]
fn the_line_is_there_after_the_boot_unlock() {
    let mut st = stub();
    st.auto_unlock = true;
    st.begin_boot_saved_key_check();
    report(Tee);
    st.apply_unlock_result(Ok(Some(ABANDON.to_string().into())));
    open_settings(&mut st);
    assert_eq!(line(&st), KEY_STORAGE_TEE);
}

/// A reveal loads the key too, and Back to Settings does not recompute.
#[test]
fn a_reveal_updates_the_line() {
    report(Unknown);
    let mut st = with_key(ABANDON);
    open_settings(&mut st);
    assert_eq!(line(&st), "");
    report(Tee);
    st.apply_reveal_private(Ok(Some(ABANDON.to_string().into())));
    assert!(st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}));
    assert_eq!(st.view.ui.screen, Route::Settings);
    assert_eq!(line(&st), KEY_STORAGE_TEE);
    st.apply_reveal_private(Err(keychain::KEY_LOST.to_string()));
    assert_eq!(line(&st), "", "the phone no longer has that key");
}

/// The Slint card keeps its own copy of the words.
#[test]
fn the_warning_words_match_the_slint_card() {
    let slint = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../ui/screens/settings.slint")).unwrap();
    for want in [
        format!("title: Ui.apple-platform ? \"{KEY_WARNING_TITLE_APPLE}\" : \"{KEY_WARNING_TITLE_ANDROID}\";"),
        format!("subtitle: !Ui.apple-platform ? \"{KEY_WARNING_BODY_ANDROID}\" : \"{KEY_WARNING_BODY_APPLE}\";"),
    ] {
        assert!(slint.contains(&want), "not in settings.slint: {want}");
    }
}
