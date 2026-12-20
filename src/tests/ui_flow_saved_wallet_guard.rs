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

/// Every create door goes through `Onboarding.request-create` (the global's
/// own logic is exercised below; this pins the doors to it).
#[test]
fn every_create_door_goes_through_request_create() {
    let src = include_str!("../../ui/screens/onboarding.slint");
    let doors = src.matches("Onboarding.request-create(").count();
    assert!(doors >= 3, "{doors} create doors");
    assert!(!src.contains("Onboarding.door-create("), "a door bypasses the confirm dialog");
}

/// Records the sequence of callbacks the Slint side sends.
fn record(app: &AppWindow) -> std::rc::Rc<std::cell::RefCell<Vec<String>>> {
    let log = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let g = app.global::<Onboarding>();
    let l = log.clone();
    g.on_create_acknowledge_replace(move || l.borrow_mut().push("ack".into()));
    let l = log.clone();
    g.on_door_create(move |n| l.borrow_mut().push(format!("create{n}")));
    log
}

fn onboarding_app(saved: bool, pending: bool) -> (AppWindow, std::rc::Rc<std::cell::RefCell<Vec<String>>>) {
    i_slint_backend_testing::init_no_event_loop();
    let mut st = State::test_stub(Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!("graffito-ui-saved-wallet-guard-dlg-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    st.data_dir = dir;
    let app = AppWindow::new().expect("AppWindow");
    st.view.ui.screen = Route::Onboarding;
    st.view.onboarding.saved_key_present = saved;
    st.sync_out(&app);
    let g = app.global::<Onboarding>();
    assert_eq!(g.get_create_replaces_saved(), saved);
    g.set_create_guard_pending(pending);
    let log = record(&app);
    (app, log)
}

#[test]
fn with_a_saved_wallet_a_door_opens_the_dialog_and_sends_nothing() {
    let (app, log) = onboarding_app(true, false);
    let g = app.global::<Onboarding>();
    g.invoke_request_create(24);
    assert_eq!(g.get_pending_create_words(), 24, "the dialog is open for the tapped door");
    assert!(log.borrow().is_empty(), "nothing is sent before the confirmation: {:?}", log.borrow());

    // Cancel closes it and sends nothing.
    g.invoke_cancel_create();
    assert_eq!(g.get_pending_create_words(), 0);
    assert!(log.borrow().is_empty(), "cancel sends nothing: {:?}", log.borrow());

    // Confirm sends the acknowledgement, then the create tapped.
    g.invoke_request_create(24);
    g.invoke_confirm_create();
    assert_eq!(*log.borrow(), vec!["ack".to_string(), "create24".to_string()]);
    assert_eq!(g.get_pending_create_words(), 0);
}

#[test]
fn a_more_options_door_creates_the_word_count_it_was_tapped_for() {
    let (app, log) = onboarding_app(true, false);
    let g = app.global::<Onboarding>();
    g.invoke_request_create(12);
    assert_eq!(g.get_pending_create_words(), 12);
    assert!(log.borrow().is_empty());
    g.invoke_cancel_create();
    g.invoke_request_create(18);
    g.invoke_confirm_create();
    assert_eq!(*log.borrow(), vec!["ack".to_string(), "create18".to_string()]);
}

#[test]
fn without_a_saved_wallet_a_door_creates_directly() {
    let (app, log) = onboarding_app(false, false);
    let g = app.global::<Onboarding>();
    g.invoke_request_create(24);
    assert_eq!(g.get_pending_create_words(), 0, "no dialog");
    assert_eq!(*log.borrow(), vec!["create24".to_string()], "no acknowledgement either");
}

/// While the boot check is pending a door is never dropped: the create goes
/// to the shell (which holds it until the check answers), with no dialog and
/// no acknowledgement (the shell ignores one given blind).
#[test]
fn while_the_boot_check_is_pending_a_door_goes_to_the_shell() {
    let (app, log) = onboarding_app(false, true);
    // `onboarding_app` publishes no pending check (the stub never boots), so
    // the guard the shell would publish meanwhile is set here.
    app.global::<Onboarding>().set_create_replaces_saved(true);
    let g = app.global::<Onboarding>();
    g.invoke_request_create(24);
    assert_eq!(g.get_pending_create_words(), 0, "no dialog before the answer");
    assert_eq!(*log.borrow(), vec!["create24".to_string()], "sent, not dropped, and no blind ack");
}

/// End to end through the Slint mirror: a door tapped before the boot probe
/// answers is held by the shell, and when the probe (applied the way
/// `apply_pending` applies a worker's post: `sync_in`, the job, `sync_out`)
/// finds a saved wallet, the replace dialog opens on Welcome with the tapped
/// length; nothing was created. With no saved wallet the create just runs.
#[test]
fn a_create_tapped_before_the_probe_answers_is_held_then_asks_or_runs() {
    i_slint_backend_testing::init_no_event_loop();
    for found in [true, false] {
        let mut st = State::test_stub(Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        let dir = std::env::temp_dir().join(format!("graffito-ui-early-create-{}-{found}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        st.data_dir = dir;
        let app = AppWindow::new().expect("AppWindow");
        st.view.ui.screen = Route::Onboarding;
        st.begin_boot_saved_key_check();
        st.sync_out(&app);
        let g = app.global::<Onboarding>();
        assert!(g.get_create_guard_pending());

        // The door's callback, as `request-create` sends it while pending.
        st.sync_in(&app);
        st.dispatch_onboarding(OnboardingAction::DoorCreate(18));
        st.sync_out(&app);
        assert_eq!(app.global::<Ui>().get_screen(), Screen::Onboarding, "found={found}: held, not run");
        assert_eq!(g.get_pending_create_words(), 0, "found={found}: no dialog yet");

        // The probe's post.
        st.sync_in(&app);
        st.apply_saved_key_probe(found);
        st.sync_out(&app);
        assert!(!g.get_create_guard_pending());
        if found {
            assert_eq!(app.global::<Ui>().get_screen(), Screen::Onboarding, "never a silent replace");
            assert_eq!(g.get_pending_create_words(), 18, "the replace dialog opened for the tapped door");
        } else {
            assert_eq!(app.global::<Ui>().get_screen(), Screen::EntropySource, "the held create ran");
            assert_eq!(g.get_pending_create_words(), 0);
        }
    }
}

/// While the boot check is pending but a saved wallet is already known (the
/// shell refuses, never holds, a create then), the door asks at once and
/// sends nothing before the confirmation.
#[test]
fn while_pending_with_a_saved_wallet_known_a_door_asks_at_once() {
    let (app, log) = onboarding_app(true, true);
    let g = app.global::<Onboarding>();
    g.invoke_request_create(24);
    assert_eq!(g.get_pending_create_words(), 24, "the dialog opened");
    assert!(log.borrow().is_empty(), "nothing sent before the confirmation: {:?}", log.borrow());
}
