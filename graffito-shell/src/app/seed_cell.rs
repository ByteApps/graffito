//! The one place the session keeps the decrypted seed: [`SeedCell`], held by
//! `KeyState::material`. Every reader takes a wiping copy
//! (`State::seed_for`); nothing else stores the text.

use std::sync::{Arc, Mutex, MutexGuard};
use zeroize::Zeroizing;

/// Whether the seed in the cell can be read again from the key store. Only a
/// seed that can may ever be dropped before the wallet is closed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum SeedOrigin {
    /// Read from the key store, or written to it, in this session.
    KeyStore,
    /// Only in memory (an `APP_KEY` session), or nothing to protect (watch-only
    /// text, whether or not it was saved).
    SessionOnly,
}

struct Held {
    text: Zeroizing<String>,
    origin: SeedOrigin,
}

/// The decrypted seed, under its own lock. A clone is another handle to the
/// SAME cell, so another thread can empty it while the shell thread waits.
///
/// Each method takes the lock, does its few memory operations and releases it.
/// None hands out a borrow or runs a caller's closure, so no dialog, key store
/// call, network call or callback can ever run under the lock. A poisoned lock
/// is used as it is: the content is one `Option`, replaced as a whole.
#[derive(Clone, Default)]
pub(in crate::app) struct SeedCell(Arc<Mutex<Option<Held>>>);

/// Never the content: whether a seed is held, and its origin.
impl std::fmt::Debug for SeedCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SeedCell({:?})", self.origin())
    }
}

impl SeedCell {
    fn held(&self) -> MutexGuard<'_, Option<Held>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Hold `text`; what was held before is wiped.
    pub(in crate::app) fn set(&self, text: Zeroizing<String>, origin: SeedOrigin) {
        *self.held() = Some(Held { text, origin });
    }

    /// A copy that wipes itself on drop.
    pub(in crate::app) fn copy(&self) -> Option<Zeroizing<String>> {
        self.held().as_ref().map(|h| h.text.clone())
    }

    pub(in crate::app) fn is_present(&self) -> bool {
        self.held().is_some()
    }

    /// Whether the cell holds exactly this text (outer whitespace aside).
    pub(in crate::app) fn holds(&self, text: &str) -> bool {
        self.held().as_ref().is_some_and(|h| h.text.trim() == text.trim())
    }

    /// `None` when the cell is empty.
    pub(in crate::app) fn origin(&self) -> Option<SeedOrigin> {
        self.held().as_ref().map(|h| h.origin)
    }

    /// The same seed, now known to be (or not to be) in the key store.
    pub(in crate::app) fn set_origin(&self, origin: SeedOrigin) {
        if let Some(h) = self.held().as_mut() {
            h.origin = origin;
        }
    }

    /// Wipe the seed, for every handle.
    pub(in crate::app) fn clear(&self) {
        *self.held() = None;
    }

    /// Panics with the lock held.
    #[cfg(test)]
    pub(in crate::app) fn poison_for_test(&self) {
        let _held = self.held();
        panic!("seed cell test seam");
    }
}
