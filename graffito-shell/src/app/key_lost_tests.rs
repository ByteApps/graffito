//! The "key lost" state (step 0 of
//! plans/PLAN-graffito-android-keystore-hardening.md): the keychain backend
//! reports `keychain::KEY_LOST` when the wrapped blob is on disk but the
//! phone's key store no longer has its key. The shell shows the recovery
//! message, hides the "Continue with saved key" door (retrying cannot help),
//! never deletes anything and leaves `auto_unlock` set. A stub `State` never
//! reaches the real keychain; these feed the results the backend would post.

use super::*;
use crate::TestHost;
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::sync::Arc;

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn stub() -> State {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!(
        "graffito-key-lost-tests-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir;
    st
}

/// A booted, opted-in state: what `startup` has when it posts the deferred
/// auto-unlock's result.
fn opted_in() -> State {
    let mut st = stub();
    st.auto_unlock = true;
    st.save_config();
    st.view.ui.screen = Route::Onboarding;
    st
}

fn config_text(st: &State) -> String {
    std::fs::read_to_string(st.data_dir.join("config.json")).unwrap_or_default()
}

#[test]
fn boot_unlock_key_lost_shows_the_recovery_message_and_keeps_auto_unlock() {
    let mut st = opted_in();
    let before = config_text(&st);
    st.apply_unlock_result(Err(keychain::KEY_LOST.to_string()));
    assert!(st.auto_unlock, "auto_unlock must stay set on a key-lost failure");
    assert_eq!(config_text(&st), before, "the config on disk is not rewritten");
    assert_eq!(st.view.ui.status.as_str(), crate::copy::KEYSTORE_KEY_LOST);
    assert!(!st.saved_key_present && !st.view.onboarding.saved_key_present, "the retry door is hidden");
    assert!(!st.has_material(), "nothing was unlocked");
    assert_eq!(st.view.ui.screen, Route::Onboarding, "boot stays on Welcome");
}

/// Negative control: any other keychain error keeps today's behaviour (the
/// door stays, the generic status), so the key-lost arm is not a catch-all.
#[test]
fn a_generic_unlock_error_is_not_key_lost() {
    for e in ["javax.crypto.AEADBadTagException", "cancelled", &format!("x :: {}", keychain::KEY_LOST)] {
        let mut st = opted_in();
        st.apply_unlock_result(Err(e.to_string()));
        assert!(st.auto_unlock);
        assert_ne!(st.view.ui.status.as_str(), crate::copy::KEYSTORE_KEY_LOST, "err={e}");
        assert!(st.view.onboarding.saved_key_present, "err={e}: the door stays for a retry");
    }
}

#[test]
fn restore_door_key_lost_hides_the_door_and_shows_the_message() {
    let mut st = stub();
    st.view.onboarding.saved_key_present = true;
    assert!(apply_restore_result(&mut st.view, Err(keychain::KEY_LOST.to_string())).is_none());
    assert!(!st.view.onboarding.saved_key_present);
    assert_eq!(st.view.ui.status.as_str(), crate::copy::KEYSTORE_KEY_LOST);

    // Negative control: a generic failure leaves the door where it was.
    let mut st = stub();
    st.view.onboarding.saved_key_present = true;
    assert!(apply_restore_result(&mut st.view, Err("keystore failure".into())).is_none());
    assert!(st.view.onboarding.saved_key_present);
    assert_ne!(st.view.ui.status.as_str(), crate::copy::KEYSTORE_KEY_LOST);
}

#[test]
fn reveal_key_lost_shows_the_message() {
    let mut st = stub();
    st.apply_reveal_private(Err(keychain::KEY_LOST.to_string()));
    assert_eq!(st.view.ui.status.as_str(), crate::copy::KEYSTORE_KEY_LOST);
    let mut st = stub();
    st.apply_reveal_private(Err("boom".into()));
    assert_ne!(st.view.ui.status.as_str(), crate::copy::KEYSTORE_KEY_LOST);
}

/// The log line names the account CLASS; the classes must match the shell's
/// own account constants, or the line lies about which key was lost.
#[test]
fn account_classes_match_the_shell_accounts() {
    assert_eq!(keychain::account_class(KEYCHAIN_ACCOUNT), "seed");
    assert_eq!(keychain::account_class(PQ_IMPORTED_ACCOUNT), "quantum");
    for net in [Network::Mainnet, Network::Testnet4, Network::Signet, Network::Regtest] {
        assert_eq!(keychain::account_class(&format!("rpc-creds-{}", net.as_str())), "rpc");
    }
}
