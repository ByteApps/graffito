//! Platform services with no UI-toolkit dependency: the SecretStore
//! backends (`keychain`) and, on Android, the host handles they need
//! (`android`). Moved out of the Slint app crate so the native-UI bridge
//! (`graffito-ffi`) can use the same code, paths and Keystore aliases.

pub mod data_protection;
pub mod keychain;
pub mod trace;

#[cfg(target_os = "android")]
pub mod android;

/// Whether the test-only environment switches that touch secrets are
/// honoured: debug builds, or a build with the `ui-test-hooks` feature
/// (UI automation only, never a store build). In a release build
/// GRAFFITO_KEYCHAIN_MEMORY (and the app's APP_KEY / APP_TEST_SHOW_WORDS)
/// are ignored, so whoever can set the app's environment can't divert key
/// storage to memory.
pub fn test_hooks_enabled() -> bool {
    cfg!(debug_assertions) || cfg!(feature = "ui-test-hooks")
}
