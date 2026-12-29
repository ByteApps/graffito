//! The free functions the shell calls, over the in-memory Block Store and the
//! in-memory keychain. Its own test binary, with one test: both are for the whole
//! process.
#![cfg(all(target_vendor = "apple", feature = "block-store"))]

use graffito_platform::keychain::{self as kc, BackupClear, BackupEntryState, BackupStamp, BackupWrite, ClearFor};
use graffito_platform::keychain::{CloudAvailability, CloudBackupKind, LateStore, MemBlockStore, StoreMode};

const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const WIF: &str = "L4rK1yDtCWekvXuE6oXD9jCYfFNV2cWRpVuPLBcCU2z8TrisoyY1";

#[test]
fn the_shells_functions_over_a_memory_block_store() {
    assert_eq!(kc::cloud_backup_kind(), CloudBackupKind::IcloudKeychain, "no Block Store on Apple");
    let mem = MemBlockStore::new();
    kc::use_memory_block_store(Some(mem.clone()));
    assert_eq!(kc::cloud_backup_kind(), CloudBackupKind::BlockStore);
    let acct = "graffito-test-memory-block-store";

    // Nothing asked, nothing known, and asking for the kind or the stamp calls nothing.
    let unasked = BackupStamp { availability: CloudAvailability::Unknown, state: BackupEntryState::Unread, fresh: false };
    assert_eq!(kc::backup_stamp_cached(acct), unasked);
    assert!(mem.take_calls().is_empty());

    // The saved key was typed in capitals: its item keeps its bytes, the backup has one spelling.
    let typed = PHRASE.to_uppercase();
    kc::store_secret_protected(acct, &typed, false).unwrap();
    assert_eq!(kc::cloud_backup_write(acct, &typed, None, &[], || true), BackupWrite::Stored);
    let id = kc::backup_id(PHRASE);
    assert_eq!(kc::backup_stamp_cached(acct).state, BackupEntryState::Live(id));
    assert_eq!(kc::presence_gate("why"), Ok(()));
    assert_eq!(kc::cloud_backup_read_verified(acct, &[]).unwrap().unwrap().as_str(), PHRASE);
    assert_eq!(kc::load_secret_protected(acct, "").unwrap().unwrap().as_str(), typed);

    // A clear for the own key opens the saved item: another key there, or none, stops it.
    kc::store_secret_protected(acct, WIF, false).unwrap();
    assert_eq!(kc::cloud_backup_clear(acct, id, ClearFor::TurnedOff, false, || true), BackupClear::OwnKeyNotOpen);
    kc::delete_secret(acct).unwrap();
    assert_eq!(kc::cloud_backup_clear(acct, id, ClearFor::TurnedOff, false, || true), BackupClear::OwnKeyNotOpen);
    assert_eq!(kc::backup_stamp_refresh(acct).state, BackupEntryState::Live(id));
    kc::store_secret_protected(acct, &typed, false).unwrap();
    assert_eq!(kc::cloud_backup_clear(acct, id, ClearFor::TurnedOff, false, || true), BackupClear::Cleared);
    assert_eq!(kc::backup_stamp_cached(acct).state, BackupEntryState::Cleared);
    // One the user removed needs no saved key.
    kc::delete_secret(acct).unwrap();
    kc::cloud_backup_write(acct, WIF, None, &[], || true);
    assert_eq!(kc::cloud_backup_clear(acct, kc::backup_id(WIF), ClearFor::Removed, false, || true), BackupClear::Cleared);

    // A check without a read keeps what was read.
    mem.set_end_to_end(Ok(false));
    let checked = kc::backup_availability_refresh(acct);
    assert_eq!((checked.availability, checked.state), (CloudAvailability::NotReady, BackupEntryState::Cleared));
    mem.set_end_to_end(Ok(true));

    mem.next_store(StoreMode::Late { after: 9, lands: true, end: Ok(()) });
    assert_eq!(kc::cloud_backup_write(acct, PHRASE, None, &[], || true), BackupWrite::Pending);
    assert_eq!(kc::cloud_backup_late_store(), LateStore::Pending);
    mem.settle();
    assert_eq!(kc::cloud_backup_late_store(), LateStore::Ended { well: true });
    assert_eq!(kc::remove_invalidated_key(acct), Ok(false));

    kc::use_memory_block_store(None);
    assert_eq!(kc::cloud_backup_kind(), CloudBackupKind::IcloudKeychain);
    assert_eq!(graffito_platform::real_keychain_calls(), 0);
}
