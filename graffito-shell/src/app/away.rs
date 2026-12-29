//! The app in the background: the decrypted seed and the imported quantum key
//! leave memory, unless the key store cannot be shown to still have them, and
//! an open private key is closed. What is half done stays: a new phrase, the
//! quiz, dice, a typed import, a draft, a signed transaction. Nothing in the
//! shell sets this off; a front end calls `Driver::entered_background`.

use super::seed_cell::WeakCell;
use super::*;
use graffito_platform::keychain::SavedItem;
use std::time::Duration;

/// How long a key read for a tap waits for the app to come back.
const RETURN_WAIT: Duration = Duration::from_secs(2);
/// How long `entered_background` waits for the key store.
const PRESENCE_WAIT: Duration = Duration::from_millis(500);

/// The cell of a `State` that does not exist yet: the driver makes it, so that
/// it can hold on to an [`AwayLink`] from the start.
#[derive(Clone, Default)]
pub(crate) struct SeedHome(SeedCell);

impl SeedHome {
    pub(crate) fn link(&self) -> AwayLink {
        AwayLink(self.0.downgrade())
    }

    pub(in crate::app) fn cell(&self) -> SeedCell {
        self.0.clone()
    }
}

/// The driver's way to the cell, past the shell thread. It cannot read the
/// seed, and it does not keep it alive when the shell is gone.
pub(crate) struct AwayLink(WeakCell);

impl AwayLink {
    /// See `Driver::entered_background`.
    pub(crate) fn entered_background(&self, poster: &Poster, alive: &Arc<AtomicBool>) {
        if let Some(cell) = self.0.upgrade() {
            leave(&cell, poster, alive, PRESENCE_WAIT, |account, same| keychain::saved_item_is(account, same));
        }
    }

    /// See `Driver::entered_foreground`. What the shell does is queued.
    pub(crate) fn entered_foreground(&self, poster: &Poster, alive: &Arc<AtomicBool>) {
        if let Some(cell) = self.0.upgrade() {
            cell.come_back();
            let alive = alive.clone();
            post(poster, move |st| st.unlock_on_return(&alive));
        }
    }

    /// The value of `UiAction::SetCanAskToUnlock`, ahead of the action itself:
    /// a return sent after it goes by it whatever is still queued.
    pub(crate) fn note_can_ask(&self, can: bool) {
        if let Some(cell) = self.0.upgrade() {
            cell.note_can_ask(can);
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

/// `saved_is` asks the key store without a prompt, now: an answer kept from
/// earlier could be wrong, and a seed dropped on it could be the last copy.
/// Where it can open the item, or has done so before and the phone is locked now,
/// it gives that to its second argument and
/// answers whether that is the one held here ([`keychain::saved_item_is`]). It
/// runs on a worker, and this waits for it no longer than `wait`. A slower
/// answer still empties the cell, a little later; an error, "not there",
/// another text or no answer keeps the seed.
pub(in crate::app) fn leave(
    cell: &SeedCell,
    poster: &Poster,
    alive: &Arc<AtomicBool>,
    wait: Duration,
    saved_is: impl Fn(&str, &mut dyn FnMut(SavedItem) -> bool) -> Result<bool, String> + Send + 'static,
) {
    let epoch = cell.leave();
    post(poster, |st| st.close_shown_keys());
    let (cell, poster, alive) = (cell.clone(), poster.clone(), alive.clone());
    let (done, answered) = std::sync::mpsc::channel();
    let check = move || {
        let has = |account, same: &mut dyn FnMut(SavedItem) -> bool| {
            alive.load(Ordering::SeqCst)
                && saved_is(account, same).unwrap_or_else(|e| {
                    println!("cb: away probe err={e}");
                    false
                })
        };
        if cell.origin() == Some(SeedOrigin::KeyStore) && has(KEYCHAIN_ACCOUNT, &mut |saved| cell.holds_saved(&saved)) {
            cell.drop_saved(epoch);
        }
        println!("cb: away seed={}", u8::from(cell.is_present()));
        let _ = done.send(());
        // The key in memory is the shell thread's: it compares the public key.
        let mut which = QuantumSaved::InMemory;
        let quantum = has(PQ_IMPORTED_ACCOUNT, &mut |saved| {
            let armor = match saved {
                SavedItem::Opened(armor) => armor,
                SavedItem::Proven(mark) => {
                    which = QuantumSaved::Proven(mark.clone());
                    return true;
                }
            };
            let Ok((alg, seed)) = app_core::notes_core::pq::import_private(armor) else { return false };
            which = QuantumSaved::Public(app_core::notes_core::pq::MlKemKeypair::from_seed(alg, &seed).ek().to_vec());
            true
        });
        if quantum {
            cell.note_quantum_saved(which, Some(epoch));
            post(&poster, State::settle_away);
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

    /// [`SeedCell::wait_here`] for a prompt the user has just passed.
    pub(in crate::app) fn here_after_prompt(&self) -> Option<u64> {
        self.wait_here(RETURN_WAIT)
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
        self.settle_owed_unlock();
        if self.keys.material.is_away() {
            self.close_shown_keys();
        }
        if self.keys.pq_imported.as_ref().is_some_and(|k| self.keys.material.quantum_must_go(k)) {
            self.drop_quantum_key();
        }
        // Dropped with Compose behind another screen: repainted on the way back.
        if matches!(self.view.ui.screen, Route::Compose | Route::PayFrom)
            && self.view.compose.pq_key_state == QuantumKeyState::Ready
            && self.keys.pq_imported.is_none()
        {
            self.refresh_compose();
        }
    }

    /// The boot unlock read the key without a prompt, and it was dropped only because
    /// the app was away, or it did not ask for that reason: Welcome offers the saved wallet, and the return asks again. That
    /// may have come before this.
    pub(in crate::app) fn boot_unlock_dropped(&mut self, alive: &Arc<AtomicBool>) {
        println!("cb: boot unlock put off (away)");
        self.boot_check_pending = false;
        self.clear_status_if(crate::copy::BOOT_CHECK_PENDING_STATUS);
        if self.unlock_is_late() {
            return;
        }
        self.saved_key_present = true;
        self.view.onboarding.saved_key_present = true;
        self.boot_unlock_owed = Some(self.welcome_answers);
        self.unlock_on_return(alive);
    }

    /// The boot unlock once more, if it is owed and the app is here. It is owed
    /// again only if this one is dropped for the same reason.
    pub(in crate::app) fn unlock_on_return(&mut self, alive: &Arc<AtomicBool>) {
        self.settle_owed_unlock();
        if self.keys.material.is_away() || self.boot_unlock_owed.take().is_none() {
            return;
        }
        // Sent before the return, but its action may still be queued.
        if let Some(can) = self.keys.material.can_ask() {
            self.on_set_can_ask_to_unlock(can);
        }
        println!("cb: boot unlock again");
        self.clear_status_if(crate::copy::NOT_UNLOCKED);
        self.begin_boot_saved_key_check();
        boot_keys::unlock_saved_again(&self.poster, alive, self.keys.material.clone(), self.asks_to_unlock());
    }

    /// Whatever was chosen on Welcome since goes first: a restore, a create or
    /// its question, another screen, an open wallet.
    fn settle_owed_unlock(&mut self) {
        let untouched = self.ident.is_none()
            && self.view.ui.screen == Route::Onboarding
            && self.welcome_busy == WelcomeBusy::Idle
            && self.create_replace_ack == CreateReplaceAck::None;
        self.boot_unlock_owed.take_if(|answers| !untouched || *answers != self.welcome_answers);
    }

    /// Close and wipe an open private key. Private keys goes back to Settings.
    /// A quantum key export closes with its dialog, and so do the question
    /// before it and the one before the derived key is copied, with nothing shown yet. Quantum keys stays: it may be open from Compose, and only its own Back leads to that draft.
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
        }
        self.view.ui.pq_show_export_private_confirm = false;
        self.view.ui.pq_show_backup_confirm = false;
        // The text stays in its field, as a typed import always did.
        self.close_import_question();
        self.lock_notebooks();
    }

    /// The imported quantum key leaves memory; it is known to be saved, so Sign
    /// reads it again. A question on its way stays, and so does a waiting Sign.
    fn drop_quantum_key(&mut self) {
        self.keys.pq_imported = None;
        self.keys.pq_look.saved = PqSaved::Yes;
        self.keys.pq_look.seen = true;
        println!("cb: away quantum-key dropped");
        if matches!(self.view.ui.screen, Route::Compose | Route::PayFrom) {
            self.refresh_compose();
        }
        // On any screen: Quantum keys keeps what it says of the key.
        if self.view.quantum_keys.pq_key_state == QuantumKeyState::Ready {
            self.update_pq_keys_screen();
        }
    }
}
