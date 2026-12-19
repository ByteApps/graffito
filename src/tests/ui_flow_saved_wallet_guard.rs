// ---------------------------------------------------------------------------
// The saved-wallet create guard (Sal, 2026-12-18) through the Slint mirror.
// ---------------------------------------------------------------------------
//
// The Slint app has no driver `settle_screens`, so `sync_out` must publish
// `onboarding.create_replaces_saved` and its warning itself, or the Slint
// doors would never send `create-acknowledge-replace` and the shell would
// refuse every create with a saved key on the device. The boot probe writes
// the view field only (src/lib.rs), exactly as below.

use crate::*;

#[test]
fn a_saved_key_publishes_the_warning_and_guards_the_create_doors() {
    i_slint_backend_testing::init_no_event_loop();
    let mut st = State::test_stub(Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!("graffito-ui-saved-wallet-guard-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    st.data_dir = dir;
    let app = AppWindow::new().expect("AppWindow");
    st.view.ui.screen = Route::Onboarding;
    st.sync_out(&app);
    let g = app.global::<Onboarding>();
    assert!(!g.get_create_replaces_saved(), "no saved key: nothing to replace");
    assert!(g.get_create_replace_warning().is_empty());

    // The probe found the saved key.
    st.view.onboarding.saved_key_present = true;
    st.sync_out(&app);
    assert!(g.get_create_replaces_saved());
    assert_eq!(g.get_create_replace_warning().as_str(), graffito_shell::copy::SAVED_WALLET_REPLACE_WARNING);
    assert_eq!(g.get_create_replace_title().as_str(), graffito_shell::copy::SAVED_WALLET_REPLACE_TITLE);

    // A door without the acknowledgement is refused ...
    st.sync_in(&app);
    st.dispatch_onboarding(OnboardingAction::DoorCreate(24));
    st.sync_out(&app);
    assert_eq!(app.global::<Ui>().get_screen(), Screen::Onboarding);
    // ... and runs after it, as the doors in ui/screens/onboarding.slint send it.
    st.sync_in(&app);
    st.dispatch_onboarding(OnboardingAction::CreateAcknowledgeReplace);
    st.dispatch_onboarding(OnboardingAction::DoorCreate(24));
    st.sync_out(&app);
    assert_eq!(app.global::<Ui>().get_screen(), Screen::EntropySource);
}

/// The doors send the acknowledgement on `create-replaces-saved`, not only on
/// `key-lost` (a source check: the test backend does not click Slint doors).
#[test]
fn the_create_doors_acknowledge_on_create_replaces_saved() {
    let src = include_str!("../../ui/screens/onboarding.slint");
    let doors = src.matches("Onboarding.door-create(").count();
    let guarded = src
        .matches("if Onboarding.create-replaces-saved && !Onboarding.create-guard-pending { Onboarding.create-acknowledge-replace(); } Onboarding.door-create(")
        .count();
    assert!(doors >= 3, "{doors} create doors");
    assert_eq!(guarded, doors, "every create door sends the acknowledgement first");
}
