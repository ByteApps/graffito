//! The env switch alone (GRAFFITO_KEYCHAIN_MEMORY=1, as a Swift or UI test
//! process sets it) keeps EVERY Apple keychain entry point off the real
//! Security framework, without `force_memory_keychain`.
//!
//! Its own test binary on purpose: the force is process-wide and
//! irreversible, so in any binary where a stub `State` ran, the force would
//! mask a missing env check (`is_synced` checked only the force until
//! 2026-12-19, and this test failed on that code).
//!
//! The real-call counter is checked after EVERY call, so a regression stops
//! at its first real hit (the first call is a read-only, UI-forbidden
//! existence probe) instead of running the rest against the real keychain.
//! Stores pass `synced = false`, so even a regressed store could never write
//! to iCloud Keychain.
#![cfg(target_vendor = "apple")]

use graffito_platform::keychain;

/// Fail at once if anything so far reached the real keychain backend.
fn no_real_calls(after: &str) {
    assert_eq!(
        graffito_platform::real_keychain_calls(),
        0,
        "{after} reached the real keychain with GRAFFITO_KEYCHAIN_MEMORY=1"
    );
}

#[test]
fn env_switch_alone_keeps_every_entry_point_in_memory() {
    assert!(graffito_platform::test_hooks_enabled(), "run in a debug test build");
    assert!(
        !graffito_platform::memory_keychain_forced(),
        "the force must be off here, or it would mask a missing env check"
    );
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    no_real_calls("nothing yet");

    // Throwaway account names that match nothing real.
    let acct = "graffito-test-env-switch-probe";
    let net = "graffito-test-env-switch-net";
    let secret = "throwaway test secret";

    assert!(!keychain::identity_exists(acct));
    no_real_calls("identity_exists");
    assert_eq!(keychain::item_present(acct), Ok(false));
    no_real_calls("item_present");
    keychain::store_secret_protected(acct, secret, false).unwrap();
    no_real_calls("store_secret_protected");
    assert!(keychain::identity_exists(acct));
    no_real_calls("identity_exists");
    assert_eq!(keychain::item_present(acct), Ok(true));
    no_real_calls("item_present");
    // With an item stored, the answer must still come from memory: the
    // counter, not the value, is what fails on a real query.
    assert!(!keychain::is_synced(acct));
    no_real_calls("is_synced");
    assert_eq!(keychain::load_secret_protected(acct, "").unwrap().as_ref().map(|s| s.as_str()), Some(secret));
    no_real_calls("load_secret_protected");
    // Both ask `is_synced` first; on a synced answer they would prompt
    // (user presence) or read the synced item from the real keychain.
    assert_eq!(keychain::load_secret_gated(acct, "").unwrap().as_ref().map(|s| s.as_str()), Some(secret));
    no_real_calls("load_secret_gated");
    assert_eq!(keychain::reveal_secret(acct, "").unwrap().as_ref().map(|s| s.as_str()), Some(secret));
    no_real_calls("reveal_secret");
    keychain::delete_secret(acct).unwrap();
    no_real_calls("delete_secret");
    assert!(!keychain::identity_exists(acct));
    no_real_calls("identity_exists");

    let login = keychain::RpcLogin { user: "u".into(), pass: String::from("p").into(), node: Some("n".into()) };
    keychain::store_rpc_creds(net, &login).unwrap();
    no_real_calls("store_rpc_creds");
    // The stored item, byte for byte: both backends share this format.
    let raw = keychain::load_secret_protected(&format!("rpc-creds-{net}"), "").unwrap();
    assert_eq!(raw.as_ref().map(|s| s.as_str()), Some("u\np\nnode=n"));
    no_real_calls("load_secret_protected");
    let creds = keychain::load_rpc_creds(net).unwrap();
    assert!(creds == Some(login));
    no_real_calls("load_rpc_creds");
    keychain::delete_rpc_creds(net).unwrap();
    no_real_calls("delete_rpc_creds");
    assert!(keychain::load_rpc_creds(net).unwrap().is_none());
    no_real_calls("load_rpc_creds");

    // The cloud backup, whose item here is the synced one. Nothing of it asks the
    // person, and the parts that are Block Store's say so.
    use keychain::{BackupClear, BackupEntryState, BackupWrite, ClearFor, CloudAvailability, CloudBackupKind, LateStore};
    assert_eq!(keychain::cloud_backup_kind(), CloudBackupKind::IcloudKeychain);
    let unasked = keychain::backup_stamp_cached(acct);
    assert!(!unasked.fresh && unasked.state == BackupEntryState::Unread);
    no_real_calls("backup_stamp_cached");
    keychain::store_secret_protected(acct, secret, false).unwrap();
    for refresh in [keychain::backup_stamp_refresh, keychain::backup_availability_refresh] {
        let stamp = refresh(acct);
        assert!(stamp.fresh && stamp.state == BackupEntryState::None);
        assert_eq!(stamp.availability == CloudAvailability::Available, keychain::icloud_available());
        assert_eq!(keychain::backup_stamp_cached(acct), stamp);
        no_real_calls("a backup stamp refresh");
    }
    keychain::backup_stamp_publish(acct, unasked);
    assert_eq!(keychain::backup_stamp_cached(acct), unasked);
    let id = keychain::backup_id(secret);
    let not_here = CloudAvailability::NoPlayServices;
    assert_eq!(keychain::cloud_backup_write(acct, secret, None, &[], || true), BackupWrite::NotNow(not_here));
    assert_eq!(keychain::cloud_backup_clear(acct, id, ClearFor::TurnedOff, true, || true), BackupClear::NotNow(not_here));
    assert_eq!(keychain::cloud_backup_late_store(), LateStore::None);
    assert!(keychain::cloud_backup_read_verified(acct, &[]).is_err());
    no_real_calls("a Block Store function");
    assert_eq!(keychain::presence_gate("prompt"), Ok(()));
    no_real_calls("presence_gate");
    assert_eq!(keychain::remove_invalidated_key(acct), Ok(false));
    no_real_calls("remove_invalidated_key");
    keychain::delete_secret(acct).unwrap();

    // The env switch did the diverting, not the force.
    assert_eq!(graffito_platform::forced_keychain_hits(), 0);
}
