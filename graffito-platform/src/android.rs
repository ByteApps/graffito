//! Host registration for the Android keystore backend.
//!
//! The keystore code needs two things from whoever hosts it: the current
//! Activity (BiometricPrompt, FLAG_SECURE; absent in a host with no
//! Activity) and the app's private data directory (where the wrapped blob
//! lives). The Slint app registers them from `android_main` (which runs
//! AGAIN with a new `AndroidApp` whenever its NativeActivity is recreated,
//! so registration is re-settable); the native app registers them through
//! the `graffito-ffi` JNI entry point.

use std::path::PathBuf;
use std::sync::RwLock;

/// What the host hands over.
#[derive(Clone, Debug)]
pub struct HostHandles {
    /// Raw `jobject` of the current Activity (owned by the host, valid
    /// while that Activity lives), or null when the host has none.
    pub activity: *mut std::ffi::c_void,
    /// The app's private internal data directory (`Context.getFilesDir()`).
    pub data_dir: PathBuf,
}

// The activity pointer is only ever used as a JNI reference handed back to
// the JVM, which is thread-agnostic for the objects involved.
unsafe impl Send for HostHandles {}
unsafe impl Sync for HostHandles {}

static HOST: RwLock<Option<HostHandles>> = RwLock::new(None);

/// Register (or replace) the host handles.
pub fn set_host(host: HostHandles) {
    *HOST.write().expect("host lock") = Some(host);
}

/// The raw Activity `jobject`, if a host with an Activity is registered.
pub(crate) fn activity_ptr() -> Option<*mut std::ffi::c_void> {
    HOST.read().ok().and_then(|g| g.as_ref().map(|h| h.activity)).filter(|p| !p.is_null())
}

/// The registered data directory, if any.
pub fn data_dir() -> Option<PathBuf> {
    HOST.read().ok().and_then(|g| g.as_ref().map(|h| h.data_dir.clone()))
        .filter(|p| !p.as_os_str().is_empty())
}
