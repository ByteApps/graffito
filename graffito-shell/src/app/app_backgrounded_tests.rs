//! `UiAction::AppBackgrounded`: the stop-time wipe Android runs on API 26-32
//! (no `setRecentsScreenshotEnabled`) while "Block screenshots" is off, so
//! the Recents thumbnail holds no revealed secret. Uses the public BIP-39
//! test vector only.

use super::*;
use crate::{Route, TestHost, UiAction};
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::sync::Arc;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

fn stub_at(route: Route) -> State {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    st.view.ui.screen = route;
    st
}

/// A private-keys reveal in progress: the cached formats and the recovery words on screen.
fn reveal(st: &mut State) {
    st.reveal_formats = Some(app_core::keyexport::ExportFormats {
        mnemonic: Some(zeroize::Zeroizing::new(ABANDON.to_string())),
        ..Default::default()
    });
    st.view.private_keys.reveal_has_recovery = true;
    st.on_private_select("recovery".into());
    assert_eq!(st.view.private_keys.reveal_private_value.as_str(), ABANDON, "the fixture reveal happened");
}

#[test]
fn backgrounding_private_keys_wipes_the_reveal_and_returns_to_settings() {
    let mut st = stub_at(Route::PrivateKeys);
    reveal(&mut st);
    st.dispatch_ui(UiAction::AppBackgrounded);
    assert!(st.view.private_keys.reveal_private_value.as_str().is_empty(), "revealed value wiped");
    assert!(st.view.private_keys.reveal_words_col1.as_str().is_empty(), "word columns wiped");
    assert!(st.view.private_keys.reveal_word_list.is_empty(), "word list wiped");
    assert!(st.view.ui.reveal_private_format.is_empty());
    assert!(st.reveal_formats.is_none(), "the cached formats are dropped: a new reveal needs a new unlock");
    assert_eq!(st.view.ui.screen, Route::Settings);
    // Nothing left to re-show without authenticating again.
    st.view.ui.screen = Route::PrivateKeys;
    st.on_private_select("recovery".into());
    assert!(st.view.private_keys.reveal_private_value.as_str().is_empty());
}

#[test]
fn backgrounding_wipes_the_imported_quantum_private_key() {
    let mut st = stub_at(Route::QuantumKeys);
    st.view.modals.pq_imported_private_value = "-----BEGIN TEST ARMOR-----".into();
    st.view.ui.pq_show_export_private_confirm = true;
    st.dispatch_ui(UiAction::AppBackgrounded);
    assert!(st.view.modals.pq_imported_private_value.as_str().is_empty());
    assert!(!st.view.ui.pq_show_export_private_confirm);
    assert_eq!(st.view.ui.screen, Route::QuantumKeys, "only the key-export screens move");
}

#[test]
fn backgrounding_keeps_onboardings_unsaved_words() {
    // Wiping these would destroy a key that is not saved anywhere yet.
    let mut st = stub_at(Route::BackupWords);
    st.view.ui.backup_words = ABANDON.into();
    st.dispatch_ui(UiAction::AppBackgrounded);
    assert_eq!(st.view.ui.backup_words.as_str(), ABANDON);
    assert_eq!(st.view.ui.screen, Route::BackupWords);
}

#[test]
fn backgrounding_elsewhere_changes_no_route() {
    for r in [Route::Home, Route::Settings, Route::Note, Route::Compose] {
        let mut st = stub_at(r);
        st.dispatch_ui(UiAction::AppBackgrounded);
        assert_eq!(st.view.ui.screen, r);
    }
}
