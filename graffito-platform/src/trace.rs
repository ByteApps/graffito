//! Test-only call trace for the key-storage entry points.
//!
//! The launch rule (nothing that can prompt, and no keychain call at all,
//! on the launch path) needs a test that can SEE a call. While tracing is
//! on, every public `keychain` function records the id of the calling
//! thread. Tracing starts only through [`start`], which is a no-op unless
//! [`crate::test_hooks_enabled`], so a store build never records anything;
//! the cost off is one relaxed atomic load per keychain call.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread::ThreadId;

static ON: AtomicBool = AtomicBool::new(false);
static CALLS: Mutex<Vec<(ThreadId, &'static str)>> = Mutex::new(Vec::new());

/// Called at the top of each keychain entry point.
#[inline]
pub(crate) fn call() {
    if ON.load(Ordering::Relaxed) {
        CALLS.lock().unwrap().push((std::thread::current().id(), "keychain"));
    }
}

/// Start recording (clears earlier records). No-op in a store build.
pub fn start() {
    if crate::test_hooks_enabled() {
        CALLS.lock().unwrap().clear();
        ON.store(true, Ordering::SeqCst);
    }
}

/// Stop recording.
pub fn stop() {
    ON.store(false, Ordering::SeqCst);
}

/// Threads that called a keychain function since [`start`], one entry per call.
pub fn calling_threads() -> Vec<ThreadId> {
    CALLS.lock().unwrap().iter().map(|(t, _)| *t).collect()
}
