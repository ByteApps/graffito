// ---------------------------------------------------------------------------
// In-process UI-flow test: back navigation decided in Rust (native-ui M1b).
// ---------------------------------------------------------------------------
//
// `Ui.nav-back` is registered through `nav_back::wire_nav_back` (the same
// function `run()` calls); each case sets Slint state, invokes the real
// callback through the window and asserts the verdict + resulting Slint state.
// The branch-by-branch decision table is unit-tested in
// `graffito-shell/src/back.rs`; this proves the wiring executes it.

use crate::*;

const MNEMONIC: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

fn rig(tag: &str) -> (Rc<RefCell<State>>, AppWindow, Arc<AtomicBool>) {
    i_slint_backend_testing::init_no_event_loop();
    let node_urls = HashMap::from([("regtest".to_string(), "http://127.0.0.1:1".to_string())]);
    let mut st = State::test_stub(Network::Regtest, node_urls, HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!("graffito-ui-navback-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(&dir);
    st.data_dir = dir;
    st.activate(MNEMONIC, false).expect("activate");
    let st = Rc::new(RefCell::new(st));
    let app = AppWindow::new().expect("AppWindow");
    let flag = Arc::new(AtomicBool::new(false));
    nav_back::wire_nav_back(&app, &st, &flag);
    (st, app, flag)
}

#[test]
fn overlay_closes_before_the_screen_navigates() {
    let (_st, app, _) = rig("overlay");
    let ui = app.global::<Ui>();
    ui.set_screen(Screen::Settings);
    ui.set_show_reset_confirm(true);
    assert!(ui.invoke_nav_back());
    assert!(!ui.get_show_reset_confirm());
    assert_eq!(ui.get_screen(), Screen::Settings, "overlay consumed the press; screen untouched");
}

#[test]
fn scan_overlay_sets_the_cancel_flag() {
    let (_st, app, flag) = rig("scan");
    let ui = app.global::<Ui>();
    ui.set_screen(Screen::Home);
    ui.set_scanning(true);
    assert!(ui.invoke_nav_back());
    assert!(!ui.get_scanning());
    assert!(flag.load(Ordering::Relaxed));
}

#[test]
fn compose_returns_and_clears_fields() {
    let (_st, app, _) = rig("compose");
    let ui = app.global::<Ui>();
    ui.set_screen(Screen::Compose);
    ui.set_compose_return(Screen::Home);
    ui.set_contact_input("tb1qexample".into());
    ui.set_status("stale".into());
    assert!(ui.invoke_nav_back());
    assert_eq!(ui.get_screen(), Screen::Home);
    assert_eq!(ui.get_contact_input().as_str(), "");
    assert_eq!(ui.get_status().as_str(), "");
}

#[test]
fn contacts_in_sweep_pick_mode_goes_to_settings() {
    let (_st, app, _) = rig("contacts");
    let ui = app.global::<Ui>();
    ui.set_screen(Screen::Contacts);
    ui.set_pick_mode("sweep".into());
    assert!(ui.invoke_nav_back());
    assert_eq!(ui.get_screen(), Screen::Settings);
    assert_eq!(ui.get_pick_mode().as_str(), "compose");
}

#[test]
fn sweep_consolidate_returns_to_coins_and_sweep_to_the_picker() {
    let (_st, app, _) = rig("sweep");
    let ui = app.global::<Ui>();
    ui.set_screen(Screen::Sweep);
    ui.set_sweep_kind("consolidate".into());
    ui.set_contact_input("x".into());
    ui.set_status("y".into());
    assert!(ui.invoke_nav_back());
    assert_eq!(ui.get_screen(), Screen::Coins);
    assert_eq!(ui.get_contact_input().as_str(), "");
    assert_eq!(ui.get_status().as_str(), "");

    ui.set_screen(Screen::Sweep);
    ui.set_sweep_kind("sweep".into());
    assert!(ui.invoke_nav_back());
    assert_eq!(ui.get_screen(), Screen::Contacts);
    assert_eq!(ui.get_pick_mode().as_str(), "sweep");
}

#[test]
fn settings_opened_from_compose_returns_to_compose() {
    let (_st, app, _) = rig("settings");
    let ui = app.global::<Ui>();
    ui.set_screen(Screen::Settings);
    ui.set_return_screen(Screen::Compose);
    assert!(ui.invoke_nav_back());
    assert_eq!(ui.get_screen(), Screen::Compose);
}

#[test]
fn quantum_keys_clears_confirms_and_leaves() {
    let (_st, app, _) = rig("pq");
    let ui = app.global::<Ui>();
    ui.set_screen(Screen::QuantumKeys);
    ui.set_pq_show_backup_confirm(true);
    ui.set_pq_show_replace_confirm(true);
    // The backup dialog is an overlay: back closes it and stays (like its
    // Cancel button); the next back clears the replace flag and leaves.
    assert!(ui.invoke_nav_back());
    assert!(!ui.get_pq_show_backup_confirm());
    assert_eq!(ui.get_screen(), Screen::QuantumKeys);
    assert!(ui.invoke_nav_back());
    assert!(!ui.get_pq_show_replace_confirm());
    assert_eq!(ui.get_screen(), Screen::Settings);
}

#[test]
fn terms_accept_mode_and_notebooks_are_not_handled() {
    let (st, app, _) = rig("reject");
    let ui = app.global::<Ui>();
    ui.set_screen(Screen::Terms);
    // `in` property: Rust owns it, so it is set through the view.
    { let mut s = st.borrow_mut(); s.view.ui.terms_accept_mode = true; s.sync_out(&app); }
    assert!(!ui.invoke_nav_back());
    assert_eq!(ui.get_screen(), Screen::Terms);

    { let mut s = st.borrow_mut(); s.view.ui.terms_accept_mode = false; s.sync_out(&app); }
    assert!(ui.invoke_nav_back());
    assert_eq!(ui.get_screen(), Screen::Settings);

    ui.set_screen(Screen::Notebooks);
    assert!(!ui.invoke_nav_back());
    assert_eq!(ui.get_screen(), Screen::Notebooks);
}

#[test]
fn press_while_state_is_borrowed_is_dropped_not_retried() {
    let (st, app, _) = rig("borrowed");
    let ui = app.global::<Ui>();
    ui.set_screen(Screen::Settings);
    let guard = st.borrow_mut();
    assert!(ui.invoke_nav_back(), "swallowed (true), not handed to the platform");
    assert_eq!(ui.get_screen(), Screen::Settings, "nothing navigated");
    drop(guard);
    // No retry timer was scheduled: advancing the clock must not navigate.
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(500));
    assert_eq!(ui.get_screen(), Screen::Settings, "no late back navigation");
}
