//! The cloud backup of the key, as the shell calls it, the same on Apple and
//! Android: iCloud Keychain there, Google Block Store here, or none.
//! `docs/plans/android-cloud-backup.md` has the whole design.
//!
//! [`cloud_backup_kind`] and [`backup_stamp_cached`] do no I/O. EVERYTHING ELSE here
//! may block for ten seconds and more on another process: only on the one backup
//! worker, never on the launch path, the main thread or the shell thread.
//! ([`presence_gate`] waits for a person instead, on the worker of the tap.)

use zeroize::Zeroizing;

use super::backup_record::BackupId;
use super::backup_state::{
    BackupClear, BackupEntryState, BackupStamp, BackupWrite, ClearFor, CloudAvailability, CloudBackupKind, LateStore,
    Stamps,
};

static STAMPS: Stamps = Stamps::new();

/// The error of [`cloud_backup_read_verified`] in a build without Block Store.
const NO_BACKUP: &str = "this build has no cloud backup to read";

#[cfg(all(feature = "block-store", target_os = "android"))]
fn block_store() -> Option<std::sync::Arc<super::BlockStore>> {
    use std::sync::{Arc, OnceLock};
    static STORE: OnceLock<Arc<super::BlockStore>> = OnceLock::new();
    Some(STORE.get_or_init(|| Arc::new(super::BlockStore::new(Box::new(super::block_store_jni::JniCalls)))).clone())
}

/// Only the one a test has put in: Apple has no Block Store.
#[cfg(all(feature = "block-store", not(target_os = "android")))]
fn block_store() -> Option<std::sync::Arc<super::BlockStore>> {
    in_memory::STORE.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

#[cfg(not(feature = "block-store"))]
fn block_store() -> Option<std::sync::Arc<NoBlockStore>> {
    None
}

/// Stands where the Block Store code would be: no value of it exists.
#[cfg(not(feature = "block-store"))]
enum NoBlockStore {}

#[cfg(not(feature = "block-store"))]
impl NoBlockStore {
    fn probe(&self) -> BackupStamp {
        match *self {}
    }
    fn probe_availability(&self, _: BackupStamp) -> BackupStamp {
        match *self {}
    }
    fn write(&self, _: &str, _: Option<BackupId>, _: &[BackupId], _: impl FnOnce() -> bool) -> (BackupWrite, BackupStamp) {
        match *self {}
    }
    fn clear(
        &self,
        _: BackupId,
        _: ClearFor,
        _: bool,
        _: impl FnOnce() -> bool,
        _: impl FnOnce() -> bool,
    ) -> (BackupClear, BackupStamp) {
        match *self {}
    }
    fn read_verified(&self, _: &[BackupId]) -> Result<Option<Zeroizing<String>>, String> {
        match *self {}
    }
    fn late_store(&self) -> LateStore {
        match *self {}
    }
}

#[cfg(all(feature = "block-store", not(target_os = "android")))]
mod in_memory {
    use super::super::{BlockStore, MemBlockStore};
    use std::sync::{Arc, PoisonError, RwLock};

    pub(super) static STORE: RwLock<Option<Arc<BlockStore>>> = RwLock::new(None);

    /// From now on this process has the Block Store kind of backup, with `store`
    /// behind it, and the in-memory keychain. `None` takes the store out again. For
    /// the whole process, so a test that uses it does not share a process, or a
    /// lock, with one that does not.
    pub fn use_memory_block_store(store: Option<MemBlockStore>) {
        crate::force_memory_keychain();
        *STORE.write().unwrap_or_else(PoisonError::into_inner) = store.map(|s| Arc::new(BlockStore::new(Box::new(s))));
    }
}
#[cfg(all(feature = "block-store", not(target_os = "android")))]
pub use in_memory::use_memory_block_store;

/// Which backup this build has. No I/O.
pub fn cloud_backup_kind() -> CloudBackupKind {
    if block_store().is_some() {
        CloudBackupKind::BlockStore
    } else if cfg!(target_vendor = "apple") {
        CloudBackupKind::IcloudKeychain
    } else {
        CloudBackupKind::None
    }
}

/// The last stamp the worker published. Never blocks and does no I/O.
pub fn backup_stamp_cached(account: &str) -> BackupStamp {
    STAMPS.get(account)
}

/// Publish what the caller found out itself (Apple's restore reads the item
/// directly). A refresh that is running meanwhile does not write over it.
pub fn backup_stamp_publish(account: &str, stamp: BackupStamp) {
    STAMPS.publish(account, stamp);
}

/// Ask whether a backup can be written, and read the entry. BACKUP WORKER ONLY.
pub fn backup_stamp_refresh(account: &str) -> BackupStamp {
    match (cloud_backup_kind(), block_store()) {
        (CloudBackupKind::IcloudKeychain, _) => STAMPS.refresh(account, |_| icloud_stamp(account)),
        (_, Some(store)) => {
            crate::trace::call();
            STAMPS.refresh(account, |_| store.probe())
        }
        _ => STAMPS.get(account),
    }
}

/// [`backup_stamp_refresh`] without the read of the entry, which brings the key
/// into this process: what the last read found stays in the stamp. BACKUP WORKER
/// ONLY.
pub fn backup_availability_refresh(account: &str) -> BackupStamp {
    match (cloud_backup_kind(), block_store()) {
        (CloudBackupKind::IcloudKeychain, _) => backup_stamp_refresh(account),
        (_, Some(store)) => {
            crate::trace::call();
            STAMPS.refresh(account, |before| store.probe_availability(before))
        }
        _ => STAMPS.get(account),
    }
}

fn icloud_stamp(account: &str) -> BackupStamp {
    let synced = super::is_synced(account);
    BackupStamp {
        availability: if super::icloud_available() { CloudAvailability::Available } else { CloudAvailability::NoPlayServices },
        state: if synced { BackupEntryState::Synced } else { BackupEntryState::None },
        fresh: true,
    }
}

/// [`super::BlockStore::write`]; the stamp is published. BACKUP WORKER ONLY.
/// `material` is the key text of `account`.
pub fn cloud_backup_write(
    account: &str,
    material: &str,
    ack_replace: Option<BackupId>,
    removed: &[BackupId],
    wanted: impl FnOnce() -> bool,
) -> BackupWrite {
    let Some(store) = block_store() else { return BackupWrite::NotNow(CloudAvailability::NoPlayServices) };
    crate::trace::call();
    let (did, stamp) = store.write(material, ack_replace, removed, wanted);
    STAMPS.publish(account, stamp);
    did
}

/// [`super::BlockStore::clear`] of the record `target` names; the stamp is
/// published. BACKUP WORKER ONLY. For this phone's own key it opens the saved
/// key of `account` first, without a prompt.
pub fn cloud_backup_clear(
    account: &str,
    target: BackupId,
    why: ClearFor,
    anyway: bool,
    wanted: impl FnOnce() -> bool,
) -> BackupClear {
    let Some(store) = block_store() else { return BackupClear::NotNow(CloudAvailability::NoPlayServices) };
    crate::trace::call();
    let (did, stamp) = store.clear(target, why, anyway, || super::saved_key_has_id(account, target), wanted);
    STAMPS.publish(account, stamp);
    did
}

/// What became of a store that was not answered in time. No call to Block Store,
/// so the backup worker may ask again and again; once it is
/// [`LateStore::Ended`], a refresh says what the entry holds.
pub fn cloud_backup_late_store() -> LateStore {
    block_store().map_or(LateStore::None, |store| store.late_store())
}

/// Ask the system for the person who owns the phone, and nothing else: before the
/// key is read from the backup ([`cloud_backup_read_verified`]). Waits for the
/// person: on the worker of the tap, never on the backup worker.
pub fn presence_gate(prompt: &str) -> Result<(), String> {
    super::ask_for_presence(prompt)
}

/// [`super::BlockStore::read_verified`]. BACKUP WORKER ONLY, and only after
/// [`presence_gate`] passed for the same tap.
pub fn cloud_backup_read_verified(_account: &str, removed: &[BackupId]) -> Result<Option<Zeroizing<String>>, String> {
    let store = block_store().ok_or(NO_BACKUP)?;
    crate::trace::call();
    store.read_verified(removed)
}
