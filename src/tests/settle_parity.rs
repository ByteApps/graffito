//! What the native driver settles before every publish (`settle_screens`), the
//! Slint app settles in `sync_out`.

use super::ui_flow_history_streaming::{drain_settle, wait_lane_idle};
use super::ui_flow_quantum_key::keychain_env_lock;
use crate::*;

/// Steps of `settle_screens` that the Slint app does without, and why.
const DRIVER_ONLY: &[(&str, &str)] = &[
    ("settle_away", "the Slint app never reports the background, so nothing is dropped there"),
    ("settle_pending_unlock", "its seed stays in memory, so no tap waits for one"),
    ("settle_person_ask", "it has no prompt before a key is replaced or removed, so no tap waits for one"),
    ("settle_notebooks", "it has no screens for the new notebooks, and never asks for them"),
    ("settle_import_question", "it does not ask for the questions of an import, so none is ever open"),
];

fn source(path: &str) -> String {
    std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(path)).unwrap()
}

/// The `settle_*` calls of the function that starts with `head`, in order.
fn settles(path: &str, head: &str) -> Vec<String> {
    let text = source(path);
    let start = text.find(head).unwrap_or_else(|| panic!("{path}: no {head}"));
    let line = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent = " ".repeat(text[line..].len() - text[line..].trim_start().len());
    let body = text[start..].split(&format!("\n{indent}}}\n")).next().unwrap();
    let calls = body.lines().map(str::trim).filter(|l| !l.starts_with("//"));
    calls.filter_map(|l| l.strip_prefix("self.settle_")?.split_once('(')).map(|(name, _)| format!("settle_{name}")).collect()
}

#[test]
fn sync_out_settles_what_the_driver_settles() {
    let driver = settles("graffito-shell/src/app/screens/note.rs", "pub fn settle_screens(&mut self) {");
    let slint = settles("src/state_sync.rs", "fn sync_out(&mut self, w: &AppWindow) {\n");
    assert!(driver.len() >= 5 && slint.len() >= 3, "parse: {driver:?} {slint:?}");
    for step in &driver {
        let excepted = DRIVER_ONLY.iter().any(|(name, _)| name == step);
        assert!(slint.contains(step) != excepted, "{step}: call it in sync_out or list it in DRIVER_ONLY, not both");
    }
    for (name, _) in DRIVER_ONLY {
        assert!(driver.iter().any(|s| s == name), "{name}: no longer in settle_screens");
    }
    for step in &slint {
        assert!(driver.contains(step), "{step}: only in sync_out");
    }
}

/// The erase cannot delete the quantum key, nor can the next wallet: where it
/// lands, the window says so, until Quantum keys is opened.
#[test]
fn the_slint_app_says_that_the_old_quantum_key_is_left() {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            State::keep_quantum_item_for_test(false);
            let _ = keychain::delete_secret(PQ_IMPORTED_ACCOUNT);
            let _ = keychain::delete_secret(KEYCHAIN_ACCOUNT);
        }
    }
    // The new wallet starts a scan, on the queue and the lane all tests share.
    let _queue_lock = QUEUE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    wait_lane_idle();
    let _serial = keychain_env_lock();
    i_slint_backend_testing::init_no_event_loop();
    let app = AppWindow::new().expect("AppWindow");
    // The stub puts this process on the in-memory key store.
    // A node that does not answer: without one the scan's error is the status.
    let node = [("regtest".to_string(), "http://127.0.0.1:1".to_string())].into();
    let mut st = State::test_stub(Network::Regtest, node, Default::default(), Default::default(), Default::default());
    let _restore = Restore;
    let dir = std::env::temp_dir().join(format!("graffito-settle-parity-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir.clone();
    let mut step = |run: &mut dyn FnMut(&mut State)| {
        st.sync_in(&app);
        run(&mut st);
        st.sync_out(&app);
        app.global::<Ui>().get_status().to_string()
    };

    step(&mut |st| st.on_import_confirm("11".repeat(32).as_str().into()));
    step(&mut |st| st.do_pq_generate());
    assert_eq!(keychain::item_present(PQ_IMPORTED_ACCOUNT), Ok(true));

    State::keep_quantum_item_for_test(true);
    app.global::<Ui>().set_show_reset_confirm(true); // Settings' own tap
    let said = step(&mut |st| st.dispatch_modals(ModalsAction::ResetIdentity));
    assert_eq!(said, graffito_shell::copy::erase_incomplete(true, false));
    let said = step(&mut |st| st.on_import_confirm("22".repeat(32).as_str().into()));
    assert_eq!(app.global::<Ui>().get_screen(), Screen::Home);
    assert_eq!(keychain::item_present(PQ_IMPORTED_ACCOUNT), Ok(true));
    assert_eq!(said, graffito_shell::copy::QUANTUM_KEY_LEFT);

    let said = step(&mut |st| st.on_open_pq_keys());
    assert_ne!(said, graffito_shell::copy::QUANTUM_KEY_LEFT);
    // Nothing of that scan is left for the next test.
    wait_lane_idle();
    drain_settle(&app, &mut st);
    let _ = std::fs::remove_dir_all(&dir);
}
