//! The env switch alone (GRAFFITO_KEYCHAIN_MEMORY=1, as a Swift or UI test
//! process sets it) keeps EVERY Apple keychain entry point off the real
//! Security framework, without `force_memory_keychain`.
//!
//! Its own test binary on purpose: the force is process-wide and
//! irreversible, so in any binary where a stub `State` ran, the force would
//! mask a missing env check (`is_synced` checked only the force until
//! 2026-12-19, and this test failed on that code).
#![cfg(target_vendor = "apple")]

use graffito_platform::keychain;

#[test]
fn env_switch_alone_keeps_every_entry_point_in_memory() {
    assert!(graffito_platform::test_hooks_enabled(), "run in a debug test build");
    assert!(
        !graffito_platform::memory_keychain_forced(),
        "the force must be off here, or it would mask a missing env check"
    );
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");

    // Throwaway account names that match nothing real.
    let acct = "graffito-test-env-switch-probe";
    let net = "graffito-test-env-switch-net";

    assert!(!keychain::identity_exists(acct));
    keychain::store_secret_protected(acct, "throwaway test secret", true).unwrap();
    assert!(keychain::identity_exists(acct));
    // The memory backend never syncs, even for a write asked to.
    assert!(!keychain::is_synced(acct));
    assert_eq!(
        keychain::load_secret_protected(acct, "").unwrap().as_deref(),
        Some("throwaway test secret")
    );
    // Both gate on `is_synced` first; on a synced answer they would prompt
    // (user presence) or read the synced item from the real keychain.
    assert_eq!(
        keychain::load_secret_gated(acct, "").unwrap().as_deref(),
        Some("throwaway test secret")
    );
    assert_eq!(
        keychain::reveal_secret(acct, "").unwrap().as_deref(),
        Some("throwaway test secret")
    );
    keychain::delete_secret(acct).unwrap();
    assert!(!keychain::identity_exists(acct));
    assert!(!keychain::is_synced(acct));

    keychain::store_rpc_creds(net, "u", "p").unwrap();
    assert_eq!(keychain::load_rpc_creds(net).unwrap(), Some(("u".into(), "p".into())));
    keychain::delete_rpc_creds(net).unwrap();
    assert_eq!(keychain::load_rpc_creds(net).unwrap(), None);

    assert_eq!(graffito_platform::real_keychain_calls(), 0, "an entry point reached the real keychain");
    // The env switch did the diverting, not the force.
    assert_eq!(graffito_platform::forced_keychain_hits(), 0);
}
