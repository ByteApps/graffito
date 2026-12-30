//! The one place the session keeps the decrypted seed: [`SeedCell`], held by
//! `KeyState::material`. Every reader takes a wiping copy
//! (`State::seed_for`); nothing else stores the text.

use app_core::notes_core::pq::{export_private, MlKemKeypair};
use graffito_platform::keychain::{SavedItem, TextMark};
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

/// A wiping copy of the seed, with the origin it had when it was taken: the
/// cell may be emptied while a handler works with it.
pub(in crate::app) struct SeedCopy {
    text: Zeroizing<String>,
    origin: SeedOrigin,
}

impl SeedCopy {
    /// Text that no key store is known to have.
    pub(in crate::app) fn session(text: Zeroizing<String>) -> SeedCopy {
        SeedCopy { text, origin: SeedOrigin::SessionOnly }
    }

    pub(in crate::app) fn origin(&self) -> SeedOrigin {
        self.origin
    }

    pub(in crate::app) fn into_text(self) -> Zeroizing<String> {
        self.text
    }
}

impl std::ops::Deref for SeedCopy {
    type Target = Zeroizing<String>;
    fn deref(&self) -> &Zeroizing<String> {
        &self.text
    }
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
    /// The quantum key known to be saved, since the app went away.
    quantum_saved: Option<QuantumSaved>,
    /// What the front end last said about asking for the person
    /// (`UiAction::SetCanAskToUnlock`). Kept here because both that and the
    /// return come past the shell thread, whose queues keep no common order.
    can_ask: Option<bool>,
    /// Emptied when the app goes away; gone with their [`HeldAnswer`].
    answers: Vec<Weak<Slot>>,
}

/// Which quantum key the key store is known to have.
pub(in crate::app) enum QuantumSaved {
    /// The one in memory: just written, or present where only that can be asked.
    InMemory,
    /// The one with this public key, read back from the store.
    Public(Vec<u8>),
    /// The one saved as this text, on a phone that is locked now.
    Proven(TextMark),
}

impl Inner {
    /// Wipe a seed that can be read again.
    fn drop_saved(&mut self) {
        self.held.take_if(|h| h.origin == SeedOrigin::KeyStore);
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
/// Its text is wiped if the app goes to the background before that. `None`: it
/// was dropped only because the app was away.
pub(in crate::app) struct HeldAnswer(Option<Result<Option<Arc<Slot>>, String>>);

impl HeldAnswer {
    /// `"cancelled"` when the text was wiped meanwhile.
    pub(in crate::app) fn take(self) -> Result<Option<Zeroizing<String>>, String> {
        self.take_unless_away().unwrap_or_else(|| Err("cancelled".to_string()))
    }

    /// No text is in it (any more).
    pub(in crate::app) fn is_empty(&self) -> bool {
        self.copy().is_none()
    }

    /// The length of the text in the slot, also once this answer is dropped: `None`
    /// when it was wiped or freed (which wipes it).
    #[cfg(test)]
    pub(in crate::app) fn watch_for_test(&self) -> Option<impl Fn() -> Option<usize>> {
        let Some(Ok(Some(slot))) = &self.0 else { return None };
        let slot = Arc::downgrade(slot);
        Some(move || slot.upgrade().and_then(|s| s.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|t| t.len())))
    }

    /// A wiping copy of the text that waits; it goes on waiting.
    pub(in crate::app) fn copy(&self) -> Option<Zeroizing<String>> {
        let Some(Ok(Some(slot))) = &self.0 else { return None };
        slot.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// `None` when there was a text and it went only because the app was away;
    /// a real cancel is an `Err`.
    pub(in crate::app) fn take_unless_away(self) -> Option<Result<Option<Zeroizing<String>>, String>> {
        match self.0? {
            Ok(Some(slot)) => slot.lock().unwrap_or_else(|e| e.into_inner()).take().map(|text| Ok(Some(text))),
            Ok(None) => Some(Ok(None)),
            Err(e) => Some(Err(e)),
        }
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
            return false;
        }
        c.held = Some(Held { text, origin });
        true
    }

    /// The answer to a tap: like [`SeedCell::set`], and refused whatever its
    /// origin while the app is away.
    pub(in crate::app) fn set_unlocked(&self, text: Zeroizing<String>, origin: SeedOrigin) -> bool {
        let mut c = self.inner();
        if !c.away {
            c.held = Some(Held { text, origin });
        }
        !c.away
    }

    /// A copy that wipes itself on drop.
    pub(in crate::app) fn copy(&self) -> Option<Zeroizing<String>> {
        self.inner().held.as_ref().map(|h| h.text.clone())
    }

    /// [`SeedCell::copy`] for a handler that may set the seed again.
    pub(in crate::app) fn copy_with_origin(&self) -> Option<SeedCopy> {
        self.inner().held.as_ref().map(|h| SeedCopy { text: h.text.clone(), origin: h.origin })
    }

    pub(in crate::app) fn is_present(&self) -> bool {
        self.inner().held.is_some()
    }

    /// Whether the cell holds exactly this text (outer whitespace aside).
    pub(in crate::app) fn holds(&self, text: &str) -> bool {
        self.inner().held.as_ref().is_some_and(|h| h.text.trim() == text.trim())
    }

    /// Whether the saved item is the seed held here.
    pub(in crate::app) fn holds_saved(&self, saved: &SavedItem) -> bool {
        self.inner().held.as_ref().is_some_and(|h| saved.is(&h.text))
    }

    /// `None` when the cell is empty.
    pub(in crate::app) fn origin(&self) -> Option<SeedOrigin> {
        self.inner().held.as_ref().map(|h| h.origin)
    }

    /// The origin of this very text, if the cell holds it.
    pub(in crate::app) fn origin_of(&self, text: &str) -> Option<SeedOrigin> {
        self.inner().held.as_ref().filter(|h| h.text.trim() == text.trim()).map(|h| h.origin)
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
        self.inner().held = None;
    }

    /// The app went to the background: from here on no saved seed comes in, and
    /// answers on their way are wiped. The number is for [`SeedCell::drop_saved`].
    pub(in crate::app) fn leave(&self) -> u64 {
        let mut c = self.inner();
        c.away = true;
        c.epoch += 1;
        c.quantum_saved = None;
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

    /// How often the app has left the screen: another number after something means that it left meanwhile.
    pub(in crate::app) fn absences(&self) -> u64 {
        self.inner().epoch
    }

    /// Called on a worker: which stay on screen this is, once the app is there.
    /// `None` when it has not come back after `wait`.
    pub(in crate::app) fn wait_here(&self, wait: Duration) -> Option<u64> {
        let waited = self.0 .1.wait_timeout_while(self.inner(), wait, |c| c.away);
        let (c, _) = waited.unwrap_or_else(|e| e.into_inner());
        (!c.away).then_some(c.epoch)
    }

    /// Whether the app has not left the screen since [`SeedCell::wait_here`]
    /// gave `epoch`.
    pub(in crate::app) fn is_here(&self, epoch: u64) -> bool {
        let c = self.inner();
        !c.away && c.epoch == epoch
    }

    pub(in crate::app) fn note_can_ask(&self, can: bool) {
        self.inner().can_ask = Some(can);
    }

    /// `None` until the front end has said so since the start.
    pub(in crate::app) fn can_ask(&self) -> Option<bool> {
        self.inner().can_ask
    }

    /// The key store was seen to have this seed after [`SeedCell::leave`] gave
    /// `epoch`: wipe the seed, unless the app came back since, or the seed is
    /// not one that can be read again (any more).
    pub(in crate::app) fn drop_saved(&self, epoch: u64) {
        let mut c = self.inner();
        if c.away && c.epoch == epoch {
            c.drop_saved();
        }
    }

    /// The key store has this quantum key: while the app is away it does not
    /// stay in memory. `epoch` as above.
    pub(in crate::app) fn note_quantum_saved(&self, which: QuantumSaved, epoch: Option<u64>) {
        let mut c = self.inner();
        if c.away && epoch.is_none_or(|e| e == c.epoch) {
            c.quantum_saved = Some(which);
        }
    }

    /// Whether the quantum key `k` must leave memory.
    pub(in crate::app) fn quantum_must_go(&self, k: &MlKemKeypair) -> bool {
        let c = self.inner();
        c.away
            && match &c.quantum_saved {
                Some(QuantumSaved::InMemory) => true,
                Some(QuantumSaved::Public(saved)) => saved == k.ek(),
                // This armor is the only form in which one is ever saved.
                Some(QuantumSaved::Proven(mark)) => mark.is_of(&export_private(k.alg(), k.seed())),
                None => false,
            }
    }

    /// Whether the check of the quantum key has found one, for the tests.
    #[cfg(test)]
    pub(in crate::app) fn quantum_checked(&self) -> bool {
        self.inner().quantum_saved.is_some()
    }

    /// Called on a worker with what the key store said. A text that arrives
    /// while the app is away waits here up to `wait` for the return (a phone may
    /// stop the app for its own PIN screen); then it is wiped.
    pub(in crate::app) fn hold(&self, r: Result<Option<Zeroizing<String>>, String>, wait: Duration) -> HeldAnswer {
        let text = match r {
            Ok(Some(text)) => text,
            Ok(None) => return HeldAnswer(Some(Ok(None))),
            Err(e) => return HeldAnswer(Some(Err(e))),
        };
        let waited = self.0 .1.wait_timeout_while(self.inner(), wait, |c| c.away);
        let (mut c, _) = waited.unwrap_or_else(|e| e.into_inner());
        if c.away {
            println!("cb: key answer dropped (away)");
            return HeldAnswer(None);
        }
        let slot = Arc::new(Mutex::new(Some(text)));
        c.answers.retain(|w| w.strong_count() > 0);
        c.answers.push(Arc::downgrade(&slot));
        HeldAnswer(Some(Ok(Some(slot))))
    }

    /// Panics with the lock held.
    #[cfg(test)]
    pub(in crate::app) fn poison_for_test(&self) {
        let _held = self.inner();
        panic!("seed cell test seam");
    }
}
