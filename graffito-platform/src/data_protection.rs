//! Data-at-rest protection for the app data directory and iCloud key-value
//! access, toolkit-free so the native-UI bridge reaches the same code as the
//! Slint app (moved here verbatim from the Slint crate's `platform.rs` and
//! `icloud.rs`; those now delegate).

/// Raise the app data directory to `NSFileProtectionComplete` — its contents
/// become unreadable while the device is locked, instead of the iOS default
/// (`CompleteUntilFirstUserAuthentication`).
///
/// Setting it on the DIRECTORY is what makes this maintenance-free: files
/// created inside inherit the class, including the `<store>.json.tmp` that
/// `Store::save` writes and renames over the real file on every save.
/// Existing files from before this shipped are migrated in the same pass.
///
/// Safe because the app declares no `UIBackgroundModes`: it only runs in the
/// foreground, i.e. while unlocked. A save racing a lock fails cleanly
/// (`Store::save` renames only on success).
#[cfg(target_os = "ios")]
pub fn protect_data_dir(dir: &std::path::Path) {
    use objc2_foundation::{
        NSDictionary, NSFileAttributeKey, NSFileManager, NSFileProtectionComplete,
        NSFileProtectionKey, NSString,
    };
    let apply = |p: &std::path::Path| unsafe {
        let attrs = NSDictionary::<NSFileAttributeKey, objc2::runtime::AnyObject>::from_slices(
            &[NSFileProtectionKey],
            &[(*NSFileProtectionComplete).as_ref()],
        );
        let path = NSString::from_str(&p.to_string_lossy());
        if let Err(e) = NSFileManager::defaultManager().setAttributes_ofItemAtPath_error(&attrs, &path)
        {
            eprintln!("cb: file-protect failed err={e}");
        }
    };
    apply(dir);
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            apply(&e.path());
        }
    }
}

#[cfg(not(target_os = "ios"))]
pub fn protect_data_dir(_dir: &std::path::Path) {
    // macOS has no file Data Protection classes (FileVault is volume-level),
    // and Android app-private storage is covered by device encryption.
}

/// Mark `path` excluded from backups (iCloud and, on macOS, Time Machine).
/// Applied to the `store-*.json` files only; the flag lives on the file, so
/// it must be re-applied after every temp-then-rename save
/// (`save_store_file`).
pub fn exclude_from_backup(path: &std::path::Path) {
    if let Err(e) = keep_out_of_backup(path) {
        eprintln!("cb: backup-exclude failed err={e}");
    }
}

/// [`exclude_from_backup`] for a caller that must not go on without the mark. On a folder it
/// counts for all that is in it. Elsewhere than on Apple there is no such mark: the Android
/// app has `allowBackup="false"`, and a build that turns that on needs a rule for the folder.
#[cfg(target_vendor = "apple")]
pub fn keep_out_of_backup(path: &std::path::Path) -> std::io::Result<()> {
    use objc2_foundation::{NSNumber, NSString, NSURL, NSURLIsExcludedFromBackupKey};
    unsafe {
        let s = NSString::from_str(&path.to_string_lossy());
        let url = NSURL::fileURLWithPath(&s);
        let yes = NSNumber::new_bool(true);
        url.setResourceValue_forKey_error(Some(yes.as_ref()), NSURLIsExcludedFromBackupKey)
            .map_err(|e| std::io::Error::other(e.to_string()))
    }
}

#[cfg(not(target_vendor = "apple"))]
pub fn keep_out_of_backup(_path: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

/// The one iCloud KV entry the app writes: the device-level contacts list.
#[cfg(target_vendor = "apple")]
const CONTACTS_KEY: &str = "contacts-v1";

/// `synchronize()` then read the contacts blob. `None` covers every "no value
/// yet" case (never written, no iCloud account, unentitled build).
#[cfg(target_vendor = "apple")]
pub fn icloud_load_blob() -> Option<String> {
    use objc2_foundation::{NSString, NSUbiquitousKeyValueStore};
    let store = NSUbiquitousKeyValueStore::defaultStore();
    store.synchronize();
    let key = NSString::from_str(CONTACTS_KEY);
    store.stringForKey(&key).map(|s| s.to_string())
}

/// Write the contacts blob and kick a `synchronize()`. `false` when the store
/// did not take it.
#[cfg(target_vendor = "apple")]
pub fn icloud_save_blob(s: &str) -> bool {
    use objc2_foundation::{NSString, NSUbiquitousKeyValueStore};
    let store = NSUbiquitousKeyValueStore::defaultStore();
    let key = NSString::from_str(CONTACTS_KEY);
    let value = NSString::from_str(s);
    store.setString_forKey(Some(&value), &key);
    store.synchronize()
}

/// Whether an iCloud account is signed in on this device.
#[cfg(target_vendor = "apple")]
pub fn icloud_available() -> bool {
    use objc2_foundation::NSFileManager;
    NSFileManager::defaultManager().ubiquityIdentityToken().is_some()
}

/// Register for `NSUbiquitousKeyValueStoreDidChangeExternallyNotification`
/// (a change synced in from ANOTHER device landed) and call `cb` every time,
/// on whatever thread delivered the notification. `cb` must only hand the
/// work to its own thread. The observer token is leaked on purpose: Apple
/// unregisters the block-based observer when the token deallocates, and this
/// registration lives for the process, so callers register ONCE.
#[cfg(target_vendor = "apple")]
pub fn icloud_start_observer(cb: impl Fn() + 'static) {
    use block2::RcBlock;
    use core::ptr::NonNull;
    use objc2_foundation::{
        NSNotification, NSNotificationCenter, NSUbiquitousKeyValueStoreDidChangeExternallyNotification,
    };
    let center = NSNotificationCenter::defaultCenter();
    let block = RcBlock::new(move |_note: NonNull<NSNotification>| {
        cb();
    });
    let observer = unsafe {
        center.addObserverForName_object_queue_usingBlock(
            Some(NSUbiquitousKeyValueStoreDidChangeExternallyNotification),
            None,
            None,
            &block,
        )
    };
    std::mem::forget(observer);
}

#[cfg(not(target_vendor = "apple"))]
pub fn icloud_start_observer(_cb: impl Fn() + 'static) {}

#[cfg(not(target_vendor = "apple"))]
pub fn icloud_load_blob() -> Option<String> {
    None
}
#[cfg(not(target_vendor = "apple"))]
pub fn icloud_save_blob(_s: &str) -> bool {
    false
}
#[cfg(not(target_vendor = "apple"))]
pub fn icloud_available() -> bool {
    false
}
