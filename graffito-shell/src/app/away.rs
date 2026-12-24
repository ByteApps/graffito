//! The app in the background: the decrypted seed and the imported quantum key
//! leave memory, unless the key store cannot be shown to still have them, and
//! an open private key is closed. What is half done stays: a new phrase, the
//! quiz, dice, a typed import, a draft, a signed transaction. Nothing in the
//! shell sets this off; a front end calls `Driver::entered_background`.

use super::seed_cell::{HeldAnswer, WeakCell};
use super::*;
use std::time::Duration;

/// How long a key read for a tap waits for the app to come back.
const RETURN_WAIT: Duration = Duration::from_secs(2);
/// How long `entered_background` waits for the key store.
const PRESENCE_WAIT: Duration = Duration::from_millis(500);

/// The cell of a `State` that does not exist yet: the driver makes it, so that
/// it can hold on to an [`AwayLink`] from the start.
#[derive(Default)]
pub(crate) struct SeedHome(SeedCell);

impl SeedHome {
    pub(crate) fn link(&self) -> AwayLink {
        AwayLink(self.0.downgrade())
    }
}

/// The driver's way to the cell, past the shell thread. It cannot read the
/// seed, and it does not keep it alive when the shell is gone.
pub(crate) struct AwayLink(WeakCell);

impl AwayLink {
    /// See `Driver::entered_background`.
    pub(crate) fn entered_background(&self, poster: &Poster, alive: &Arc<AtomicBool>) {
        if let Some(cell) = self.0.upgrade() {
            leave(&cell, poster, alive, PRESENCE_WAIT, keychain::item_present);
        }
    }

    pub(crate) fn entered_foreground(&self) {
        if let Some(cell) = self.0.upgrade() {
            cell.come_back();
        }
    }

    /// Test-only: whether a seed is in memory.
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    pub(in crate::app) fn holds_seed_for_test(&self) -> bool {
        self.0.upgrade().is_some_and(|c| c.is_present())
    }
}

impl driver::Driver {
    /// Test-only: whether the decrypted seed is in memory, asked past the shell
    /// thread.
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    #[doc(hidden)]
    pub fn holds_seed_for_test(&self) -> bool {
        self.away.holds_seed_for_test()
    }
}

/// `present` asks the key store without a prompt, now: an answer kept from
/// earlier could be wrong, and a seed dropped on it could be the last copy. It
/// runs on a worker, and this waits for it no longer than `wait`. A slower
/// answer still empties the cell, a little later; an error, "not there" or no
/// answer keeps the seed.
pub(in crate::app) fn leave(
    cell: &SeedCell,
    poster: &Poster,
    alive: &Arc<AtomicBool>,
    wait: Duration,
    present: impl Fn(&str) -> Result<bool, String> + Send + 'static,
) {
    let epoch = cell.leave();
    post(poster, |st| st.close_shown_keys());
    let (cell, poster, alive) = (cell.clone(), poster.clone(), alive.clone());
    let (done, answered) = std::sync::mpsc::channel();
    let check = move || {
        let there = |account| {
            alive.load(Ordering::SeqCst)
                && present(account).unwrap_or_else(|e| {
                    println!("cb: away probe err={e}");
                    false
                })
        };
        if cell.origin() == Some(SeedOrigin::KeyStore) && there(KEYCHAIN_ACCOUNT) {
            cell.drop_saved(epoch);
        }
        println!("cb: away seed={}", u8::from(cell.is_present()));
        let _ = done.send(());
        if there(PQ_IMPORTED_ACCOUNT) {
            cell.note_quantum_saved(Some(epoch));
            post(&poster, |st| st.drop_quantum_key());
        }
    };
    if std::thread::Builder::new().spawn(check).is_err() {
        eprintln!("cb: away worker-spawn-failed (seed kept)");
        return;
    }
    let _ = answered.recv_timeout(wait); // a check that panicked ends it too
}

impl SeedCell {
    /// [`SeedCell::hold`] for a prompt the user has just answered.
    pub(in crate::app) fn hold_for_return(&self, r: Result<Option<Zeroizing<String>>, String>) -> HeldAnswer {
        self.hold(r, RETURN_WAIT)
    }
}

impl State {
    /// Take the driver's cell, before anything is in either.
    pub(crate) fn use_seed_home(&mut self, home: SeedHome) {
        debug_assert!(!self.has_material(), "the seed would be lost");
        self.keys.material = home.0;
    }

    /// Before every publish: what a handler or a late answer brought back while
    /// the app is away goes again.
    pub(in crate::app) fn settle_away(&mut self) {
        if self.keys.material.is_away() {
            self.close_shown_keys();
        }
        if self.keys.material.quantum_must_go() {
            self.drop_quantum_key();
        }
    }

    /// Close an open Private keys screen or quantum key export, back to
    /// Settings, and wipe it.
    fn close_shown_keys(&mut self) {
        let ui = &mut self.view.ui;
        if ui.screen == Route::PrivateKeys || self.keys.reveal_formats.is_some() {
            if ui.screen == Route::PrivateKeys {
                ui.screen = Route::Settings;
            }
            self.clear_reveal();
        }
        if !self.view.modals.pq_imported_private_value.is_empty() {
            self.on_pq_imported_hide_private();
            if self.view.ui.screen == Route::QuantumKeys {
                self.view.ui.screen = Route::Settings;
            }
        }
    }

    /// The imported quantum key leaves memory; it is known to be saved, so Sign
    /// reads it again. A question on its way stays, and so does a waiting Sign.
    fn drop_quantum_key(&mut self) {
        if self.keys.pq_imported.take().is_none() {
            return;
        }
        self.keys.pq_look.saved = PqSaved::Yes;
        self.keys.pq_look.seen = true;
        println!("cb: away quantum-key dropped");
        if matches!(self.view.ui.screen, Route::Compose | Route::PayFrom) {
            self.refresh_compose();
        }
    }
}
