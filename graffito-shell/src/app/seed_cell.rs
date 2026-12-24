//! The one place the session keeps the decrypted seed: [`SeedCell`], held by
//! `KeyState::material`. Every reader takes a wiping copy
//! (`State::seed_for`); nothing else stores the text.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, Weak};
use std::time::Duration;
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

/// An answer of the key store on its way to the shell thread.
type Slot = Mutex<Option<Zeroizing<String>>>;

#[derive(Default)]
struct Inner {
    held: Option<Held>,
    /// The app is in the background: no saved seed comes in.
    away: bool,
    /// How often the app went to the background, so that a slow check of an
    /// earlier time decides nothing.
    epoch: u64,
    /// The open wallet's saved seed was dropped here (the cell is empty).
    dropped: bool,
    /// The quantum key is known to be saved, since the app went away.
    quantum_saved: bool,
    /// Emptied when the app goes away; gone with their [`HeldAnswer`].
    answers: Vec<Weak<Slot>>,
}

impl Inner {
    /// Wipe a seed that can be read again.
    fn drop_saved(&mut self) {
        if self.held.take_if(|h| h.origin == SeedOrigin::KeyStore).is_some() {
            self.dropped = true;
        }
    }
}

/// The decrypted seed, under its own lock. A clone is another handle to the
/// SAME cell, so another thread can empty it while the shell thread waits.
///
/// Each method takes the lock, does its few memory operations and releases it
/// ([`SeedCell::hold`] waits, with the lock released).
/// None hands out a borrow or runs a caller's closure, so no dialog, key store
/// call, network call or callback can ever run under the lock. A poisoned lock
/// is used as it is: each change is one or two plain assignments.
#[derive(Clone, Default)]
pub(in crate::app) struct SeedCell(Arc<(Mutex<Inner>, Condvar)>);

/// A [`SeedCell`] that does not keep the seed alive.
pub(in crate::app) struct WeakCell(Weak<(Mutex<Inner>, Condvar)>);

impl WeakCell {
    pub(in crate::app) fn upgrade(&self) -> Option<SeedCell> {
        self.0.upgrade().map(SeedCell)
    }
}

/// What the key store answered, for the shell thread to [`HeldAnswer::take`].
/// Its text is wiped if the app goes to the background before that.
pub(in crate::app) struct HeldAnswer(Result<Option<Arc<Slot>>, String>);

impl HeldAnswer {
    /// `"cancelled"` when the text was wiped meanwhile.
    pub(in crate::app) fn take(self) -> Result<Option<Zeroizing<String>>, String> {
        let Some(slot) = self.0? else { return Ok(None) };
        let text = slot.lock().unwrap_or_else(|e| e.into_inner()).take();
        text.map(Some).ok_or_else(|| "cancelled".to_string())
    }
}

/// Never the content: whether a seed is held, and its origin.
impl std::fmt::Debug for SeedCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SeedCell({:?})", self.origin())
    }
}

impl SeedCell {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0 .0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(in crate::app) fn downgrade(&self) -> WeakCell {
        WeakCell(Arc::downgrade(&self.0))
    }

    /// Hold `text`; what was held before is wiped. While the app is away a
    /// saved seed is refused (`false`) and the cell is left empty, unless it
    /// holds this very text, which was kept for a reason. A seed that cannot
    /// be read again is always taken.
    pub(in crate::app) fn set(&self, text: Zeroizing<String>, origin: SeedOrigin) -> bool {
        let mut c = self.inner();
        if c.away && origin == SeedOrigin::KeyStore {
            if c.held.as_ref().is_some_and(|h| h.text.trim() == text.trim()) {
                return true;
            }
            c.held = None;
            c.dropped = true;
            return false;
        }
        c.held = Some(Held { text, origin });
        c.dropped = false;
        true
    }

    /// The answer to a tap: like [`SeedCell::set`], and refused whatever its
    /// origin while the app is away.
    pub(in crate::app) fn set_unlocked(&self, text: Zeroizing<String>, origin: SeedOrigin) -> bool {
        let mut c = self.inner();
        if !c.away {
            c.held = Some(Held { text, origin });
            c.dropped = false;
        }
        !c.away
    }

    /// A copy that wipes itself on drop.
    pub(in crate::app) fn copy(&self) -> Option<Zeroizing<String>> {
        self.inner().held.as_ref().map(|h| h.text.clone())
    }

    pub(in crate::app) fn is_present(&self) -> bool {
        self.inner().held.is_some()
    }

    /// Whether the cell holds exactly this text (outer whitespace aside).
    pub(in crate::app) fn holds(&self, text: &str) -> bool {
        self.inner().held.as_ref().is_some_and(|h| h.text.trim() == text.trim())
    }

    /// `None` when the cell is empty.
    pub(in crate::app) fn origin(&self) -> Option<SeedOrigin> {
        self.inner().held.as_ref().map(|h| h.origin)
    }

    /// The origin of a text about to be set again: that of the same text in the
    /// cell, or of the saved seed that was dropped after the text was copied.
    pub(in crate::app) fn origin_of(&self, text: &str) -> SeedOrigin {
        let c = self.inner();
        match &c.held {
            Some(h) if h.text.trim() == text.trim() => h.origin,
            None if c.dropped => SeedOrigin::KeyStore,
            _ => SeedOrigin::SessionOnly,
        }
    }

    /// The same seed, now known to be (or not to be) in the key store. If it
    /// is, and the app is away, it goes now.
    pub(in crate::app) fn set_origin(&self, origin: SeedOrigin) {
        let mut c = self.inner();
        if let Some(h) = c.held.as_mut() {
            h.origin = origin;
        }
        if c.away {
            c.drop_saved();
        }
    }

    /// Wipe the seed, for every handle.
    pub(in crate::app) fn clear(&self) {
        let mut c = self.inner();
        c.held = None;
        c.dropped = false;
    }

    /// The app went to the background: from here on no saved seed comes in, and
    /// answers on their way are wiped. The number is for [`SeedCell::drop_saved`].
    pub(in crate::app) fn leave(&self) -> u64 {
        let mut c = self.inner();
        c.away = true;
        c.epoch += 1;
        c.quantum_saved = false;
        for slot in c.answers.drain(..).filter_map(|w| w.upgrade()) {
            *slot.lock().unwrap_or_else(|e| e.into_inner()) = None;
        }
        c.epoch
    }

    /// The app is back.
    pub(in crate::app) fn come_back(&self) {
        self.inner().away = false;
        self.0 .1.notify_all();
    }

    pub(in crate::app) fn is_away(&self) -> bool {
        self.inner().away
    }

    /// The saved key was seen in the key store after [`SeedCell::leave`] gave
    /// `epoch`: wipe the seed, unless the app came back since, or the seed is
    /// not one that can be read again (any more).
    pub(in crate::app) fn drop_saved(&self, epoch: u64) {
        let mut c = self.inner();
        if c.away && c.epoch == epoch {
            c.drop_saved();
        }
    }

    /// The quantum key was seen in the key store, or written to it: while the
    /// app is away it does not stay in memory. `epoch` as above.
    pub(in crate::app) fn note_quantum_saved(&self, epoch: Option<u64>) {
        let mut c = self.inner();
        c.quantum_saved |= c.away && epoch.is_none_or(|e| e == c.epoch);
    }

    pub(in crate::app) fn quantum_must_go(&self) -> bool {
        let c = self.inner();
        c.away && c.quantum_saved
    }

    /// Called on a worker with what the key store said. A text that arrives
    /// while the app is away waits here up to `wait` for the return (a phone may
    /// stop the app for its own PIN screen); then it is wiped, and the answer
    /// is `"cancelled"`.
    pub(in crate::app) fn hold(&self, r: Result<Option<Zeroizing<String>>, String>, wait: Duration) -> HeldAnswer {
        let text = match r {
            Ok(Some(text)) => text,
            Ok(None) => return HeldAnswer(Ok(None)),
            Err(e) => return HeldAnswer(Err(e)),
        };
        let waited = self.0 .1.wait_timeout_while(self.inner(), wait, |c| c.away);
        let (mut c, _) = waited.unwrap_or_else(|e| e.into_inner());
        if c.away {
            println!("cb: key answer dropped (away)");
            return HeldAnswer(Err("cancelled".to_string()));
        }
        let slot = Arc::new(Mutex::new(Some(text)));
        c.answers.retain(|w| w.strong_count() > 0);
        c.answers.push(Arc::downgrade(&slot));
        HeldAnswer(Ok(Some(slot)))
    }

    /// Panics with the lock held.
    #[cfg(test)]
    pub(in crate::app) fn poison_for_test(&self) {
        let _held = self.inner();
        panic!("seed cell test seam");
    }
}
