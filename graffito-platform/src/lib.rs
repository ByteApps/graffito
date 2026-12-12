//! Platform services with no UI-toolkit dependency: the SecretStore
//! backends (`keychain`) and, on Android, the host handles they need
//! (`android`). Moved out of the Slint app crate so the native-UI bridge
//! (`graffito-ffi`) can use the same code, paths and Keystore aliases.

pub mod data_protection;
pub mod keychain;
pub mod presence;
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

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static FORCE_MEMORY: AtomicBool = AtomicBool::new(false);
static REAL_CALLS: AtomicUsize = AtomicUsize::new(0);
static FORCED_HITS: AtomicUsize = AtomicUsize::new(0);

/// Make this process use the in-memory keychain backend, whatever the
/// environment says. Called by `State::stub` (the headless test state), so a
/// test that drives a handler can never reach the developer's real keychain.
/// Process-wide and irreversible on purpose: a stub `State` is never built in
/// a shipped app, and a flag that could be switched back off is one a
/// parallel test could race. Apple only (Android's backend is a private file
/// under the app's data dir, with no shared store to protect).
///
/// Refuses to run where test hooks are off (a release build): there the
/// switch must not exist, so nothing in a shipped binary can divert key
/// storage to memory. A stub `State` therefore cannot be built in release.
pub fn force_memory_keychain() {
    assert!(test_hooks_enabled(), "force_memory_keychain: test hooks are off in this build");
    FORCE_MEMORY.store(true, Ordering::SeqCst);
}

/// Whether [`force_memory_keychain`] has been called in this process.
pub fn memory_keychain_forced() -> bool {
    FORCE_MEMORY.load(Ordering::SeqCst)
}

/// Record that a keychain entry point is about to touch the REAL backend
/// (called from each real path, after the in-memory check).
pub fn note_real_keychain_call() {
    REAL_CALLS.fetch_add(1, Ordering::SeqCst);
}

/// How many times a real-backend path ran in this process.
pub fn real_keychain_calls() -> usize {
    REAL_CALLS.load(Ordering::SeqCst)
}

/// Record a keychain call that was diverted to memory ONLY because of
/// [`force_memory_keychain`] (the env switch was not set): a call that would
/// have hit the real keychain.
pub fn note_forced_keychain_hit() {
    FORCED_HITS.fetch_add(1, Ordering::SeqCst);
}

/// How many calls were diverted by the force alone.
pub fn forced_keychain_hits() -> usize {
    FORCED_HITS.load(Ordering::SeqCst)
}
