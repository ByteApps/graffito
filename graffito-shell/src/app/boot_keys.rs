//! Every line of the driver that reaches a key: the boot identity from the
//! environment, the workers that ask the keychain, and the iCloud observer.
//! `driver.rs` keeps the scheduling around them and calls the entry points
//! below by name; it makes no keychain call itself.
//!
//! This module owns the off-thread wrapping and the stopped-driver guard:
//! each keychain call runs on a short-lived worker, never on the caller's
//! thread or the actor, and a stopped driver's worker makes none.

use crate::driver::{Ctx, BOOT_DEFERRED_DELAY};
use crate::app::cloud_key::{on_backup_worker, read_for_tap, TapRead, Vault};
use crate::app::*;
use graffito_platform::keychain::{BackupEntryState, BackupStamp, CloudAvailability, CloudBackupKind};
use std::sync::Mutex;
use std::time::Duration;

/// The error of a read whose worker panicked, for the log; the screens show
/// their own line, as for any other error of the key store. Fixed text: the
/// panic payload never reaches a status, the views or the FFI; the default
/// panic hook still prints it to stderr.
/// Neither the [`keychain::KEY_LOST`] sentinel nor `"cancelled"`.
pub const KEYCHAIN_WORKER_FAILED: &str = "the saved key could not be read";

/// What [`Ctx::off_thread_answered`] hands `apply` when `work` panicked or
/// its thread could not be started. It carries nothing: a panic payload is
/// dropped on the worker, unread.
pub(crate) struct WorkerFailed;

#[cfg(test)]
thread_local! {
    /// Test seam: the next [`spawn_worker`] on this thread fails, as if the
    /// OS could not make a thread.
    static FAIL_NEXT_SPAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Test seam: while set, [`unlock_for_tap`] on this thread only notes its
    /// question here, and the test answers it.
    pub(crate) static SCRIPTED_UNLOCKS: std::cell::RefCell<Option<Vec<u64>>> = const { std::cell::RefCell::new(None) };
    /// Test seam: the next [`delete_saved_seed`] on this thread deletes nothing,
    /// and the probe after it answers this.
    pub(crate) static SEED_KEPT: std::cell::RefCell<Option<Result<bool, String>>> = const { std::cell::RefCell::new(None) };
    /// Test seam: while set, a boot auto-unlock on this thread only notes here
    /// whether it would ask, and the test answers it.
    pub(crate) static SCRIPTED_BOOT: std::cell::RefCell<Option<Vec<bool>>> = const { std::cell::RefCell::new(None) };
    /// Test seam: while set, [`confirm_person_here`] on this thread only notes
    /// its reason here, and the test answers it.
    pub(crate) static SCRIPTED_PERSON: std::cell::RefCell<Option<Vec<&'static str>>> = const { std::cell::RefCell::new(None) };
    /// Test seam: while set, no worker starts by itself on this thread. It waits
    /// here, and the test runs it, on a thread of its own, when it wants to.
    pub(crate) static WORKERS_BY_HAND: std::cell::RefCell<Option<Vec<WaitingWorker>>> = const { std::cell::RefCell::new(None) };
    /// Test seam: while set, this stands in for the quantum key's item.
    pub(crate) static SCRIPTED_QUANTUM: std::cell::RefCell<Option<ScriptedQuantum>> = const { std::cell::RefCell::new(None) };
}

/// A worker of [`WORKERS_BY_HAND`]: what it would do after `delay`, which gives what
/// the shell thread then applies; `None` from a stopped driver.
#[cfg(test)]
pub(crate) struct WaitingWorker {
    pub delay: Duration,
    pub run: Box<dyn FnOnce() -> Option<Job> + Send>,
}

#[cfg(test)]
fn waits_for_the_test<T: Send + 'static>(
    alive: &Arc<AtomicBool>,
    delay: Duration,
    work: impl FnOnce() -> T + Send + 'static,
    apply: impl FnOnce(&mut State, Result<T, WorkerFailed>) + Send + 'static,
) {
    let alive = alive.clone();
    let run = Box::new(move || {
        if !alive.load(Ordering::SeqCst) {
            return None;
        }
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).map_err(|_| WorkerFailed);
        Some(Box::new(move |s: &mut State| apply(s, r)) as Job)
    });
    WORKERS_BY_HAND.with(|w| w.borrow_mut().as_mut().expect("by hand").push(WaitingWorker { delay, run }));
}

/// Start a worker thread, reporting failure instead of panicking
/// (`std::thread::spawn` panics when the OS cannot make a thread).
fn spawn_worker(f: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    #[cfg(test)]
    if FAIL_NEXT_SPAWN.with(|c| c.replace(false)) {
        drop(f);
        return Err(std::io::Error::other("spawn_worker test seam"));
    }
    std::thread::Builder::new().spawn(f).map(drop)
}

/// Where the (process-wide, register-once) iCloud change observer posts.
static ICLOUD_TARGET: Mutex<Option<Poster>> = Mutex::new(None);
static ICLOUD_ONCE: std::sync::Once = std::sync::Once::new();

/// Live cross-device contact sync: when another device's change lands in the
/// iCloud key-value store, merge it on the actor. The platform observer can
/// only be registered once per process (its token is leaked on purpose), so
/// it posts to whichever driver is current; a dead one's epoch makes the job
/// a no-op. A no-op off Apple platforms.
pub(crate) fn watch_icloud(poster: &Poster) {
    *ICLOUD_TARGET.lock().unwrap() = Some(poster.clone());
    ICLOUD_ONCE.call_once(|| {
        graffito_platform::data_protection::icloud_start_observer(|| {
            let target = ICLOUD_TARGET.lock().unwrap().clone();
            if let Some(p) = target {
                post(&p, |st| st.apply_icloud_contacts_merge());
            }
        });
    });
}

/// The current driver is gone: the observer posts to nobody until the next
/// [`watch_icloud`].
pub(crate) fn forget_icloud_target() {
    *ICLOUD_TARGET.lock().unwrap() = None;
}

/// Boot identity from APP_KEY (test hooks only), activated in place. `None`
/// when it is not set; `Some(Err)` when it is set but did not activate.
pub(crate) fn boot_identity_from_env(st: &mut State) -> Option<Result<(), String>> {
    app_key_env().map(|m| st.activate(&m, false))
}

/// A key on its way, now that the shell thread takes it.
fn held_or_failed(r: Result<HeldAnswer, WorkerFailed>) -> Result<Option<Zeroizing<String>>, String> {
    r.map_or_else(|WorkerFailed| Err(KEYCHAIN_WORKER_FAILED.to_string()), HeldAnswer::take)
}

/// What the prompt of the boot auto-unlock says, and that of a restore from the backup.
pub(in crate::app) const BOOT_REASON: &str = "unlock your Graffito identity";

/// The read of the boot auto-unlock. `asks` ([`State::asks_to_unlock`]): the
/// system prompt first, as for the restore door, but none when nothing is saved
/// or its key is lost: the gated read answers that by itself; otherwise as the platform
/// does it, which on Android is without a prompt.
fn read_saved(asks: bool) -> Result<Option<Zeroizing<String>>, String> {
    match asks {
        true => keychain::load_secret_gated(KEYCHAIN_ACCOUNT, BOOT_REASON),
        false => keychain::load_secret_protected(KEYCHAIN_ACCOUNT, BOOT_REASON),
    }
}

/// The boot auto-unlock.
pub(crate) fn unlock_saved(ctx: &Ctx, asks: bool) {
    // Opted in: unlock after the first frame, off every UI-facing thread.
    // A panicked unlock still ends the boot check, failing closed: it
    // answers as a keychain error, which keeps the saved wallet counted as
    // present (the create guard asks) and the door up for a retry.
    // Not taken in the background: then it runs again at the return.
    let (fail, cancel) = (ctx.fail_boot_key_check, ctx.cancel_boot_unlock);
    boot_unlock(&ctx.poster, &ctx.alive, ctx.home.cell(), asks, move || {
        if fail {
            panic!("fail_boot_key_check test seam");
        }
        match cancel {
            true => Err("cancelled".to_string()),
            false => read_saved(asks),
        }
    });
}

/// The boot auto-unlock once more, for an app that was away when its answer came
/// ([`State::unlock_on_return`]).
///
/// On Apple this read shows a prompt that nobody tapped for. Decide whether that
/// is wanted before an Apple app calls `entered_background`: until one does,
/// nothing is ever put off there and this does not run.
pub(in crate::app) fn unlock_saved_again(poster: &Poster, alive: &Arc<AtomicBool>, cell: SeedCell, asks: bool) {
    boot_unlock(poster, alive, cell, asks, move || read_saved(asks));
}

fn boot_unlock(
    poster: &Poster,
    alive: &Arc<AtomicBool>,
    cell: SeedCell,
    asks: bool,
    read: impl FnOnce() -> Result<Option<Zeroizing<String>>, String> + Send + 'static,
) {
    #[cfg(test)]
    if SCRIPTED_BOOT.with(|s| s.borrow_mut().as_mut().map(|started| started.push(asks))).is_some() {
        return;
    }
    let still = alive.clone();
    answered(
        poster,
        alive,
        BOOT_DEFERRED_DELAY,
        move || read_for_boot(&cell, asks, read),
        move |s, r| s.apply_boot_answer(r, &still),
    );
}

/// What the worker of the boot auto-unlock brings back.
pub(in crate::app) enum BootAnswer {
    /// Nothing was asked: the app was away, and a prompt belongs to a screen
    /// that somebody looks at.
    NotAsked,
    /// Read without a prompt: one that went only because the app was away, or was
    /// refused because the phone was locked, is read again at the return. The
    /// number is the stay on screen in which the read began
    /// ([`SeedCell::wait_here`]), `None` when the app was away.
    Read(HeldAnswer, Option<u64>),
    /// The system prompt was shown, or was not needed for the answer (nothing
    /// saved, or a lost key): it is not shown again without a tap.
    Prompted(HeldAnswer),
}

/// The worker's part. The prompt can stop the app itself (the phone's own PIN
/// screen): an answer that comes then waits for the return
/// ([`SeedCell::hold_for_return`]).
pub(in crate::app) fn read_for_boot(
    cell: &SeedCell,
    asks: bool,
    read: impl FnOnce() -> Result<Option<Zeroizing<String>>, String>,
) -> BootAnswer {
    match asks {
        true if cell.is_away() => BootAnswer::NotAsked,
        true => BootAnswer::Prompted(cell.hold_for_return(read())),
        false => {
            let stay = cell.wait_here(Duration::ZERO); // before the read, so no leave or return after it is missed
            BootAnswer::Read(cell.hold_for_return(read()), stay)
        }
    }
}

impl State {
    pub(in crate::app) fn apply_boot_answer(&mut self, r: Result<BootAnswer, WorkerFailed>, alive: &Arc<AtomicBool>) {
        // Still unanswered, and asked for this wallet. A tap on the door answers it
        // too, and what the user said there is not asked again.
        let open = self.unlock_asked.as_ref().is_some_and(|asked| asked.gen == self.wallet_gen);
        let mut owed = false;
        let answer = match r {
            Ok(BootAnswer::NotAsked) => None,
            // Started behind the lock screen: the key opens once the phone is
            // unlocked, and that is when the app comes back. If it was away at any
            // time since the read began, that return may have come already.
            Ok(BootAnswer::Read(held, stay)) => held.take_unless_away().filter(|r| {
                let refused = open && matches!(r, Err(e) if e == keychain::KEY_LOCKED);
                owed = refused && stay.is_some_and(|stay| self.keys.material.is_here(stay));
                !refused || owed
            }),
            Ok(BootAnswer::Prompted(held)) => Some(held.take()),
            Err(WorkerFailed) => Some(Err(KEYCHAIN_WORKER_FAILED.to_string())),
        };
        match answer {
            Some(answer) => self.apply_unlock_result(answer),
            None => self.boot_unlock_dropped(alive),
        }
        if owed {
            // Nobody has said yet that the app is behind the lock screen. The
            // door shows, and the next return reads once more, not this moment.
            self.boot_unlock_owed = Some(self.welcome_answers);
        }
    }
}

/// The system prompt alone, for a tap that needs to know who is there but no
/// key: on a worker, since it waits for a person. Anything but a pass is `false`.
pub(in crate::app) fn confirm_person(
    poster: &Poster,
    host: Arc<dyn crate::Host>,
    reason: &'static str,
    apply: impl FnOnce(&mut State, bool) + Send + 'static,
) {
    let alive = Arc::new(AtomicBool::new(true)); // a dead driver's answer is dropped by its epoch
    answered(poster, &alive, Duration::ZERO, move || host.authenticate(reason), move |s, r| {
        apply(s, matches!(r, Ok(true)))
    });
}

/// [`confirm_person`] for [`State::finish_person`]: passed counts only with the
/// app on screen. The phone's own PIN screen can stop it, so the worker waits a
/// moment for the return. Not taken for passed: an error, a panic, no answer.
pub(in crate::app) fn confirm_person_here(
    poster: &Poster,
    host: Arc<dyn crate::Host>,
    cell: SeedCell,
    reason: &'static str,
) {
    #[cfg(test)]
    if SCRIPTED_PERSON.with(|s| s.borrow_mut().as_mut().map(|asked| asked.push(reason))).is_some() {
        return;
    }
    let alive = Arc::new(AtomicBool::new(true)); // as above
    answered(
        poster,
        &alive,
        Duration::ZERO,
        move || if host.authenticate(reason) { cell.here_after_prompt() } else { None },
        |s, r| s.finish_person(r.unwrap_or(None)),
    );
}

/// The boot probe for a saved key.
pub(crate) fn probe_saved(ctx: &Ctx) {
    // A panicked probe still ends the boot check, failing closed: it
    // answers "found", so the create guard asks and the door offers a
    // restore; if nothing is there, that restore's `Ok(None)` hides the
    // door and sets no status. Never "absent".
    //
    // Trade-off (reviewed): on a fresh install, where nothing is saved,
    // a panicked probe still shows the "Continue with saved key" door and
    // makes a create ask before replacing a wallet that is not there. A
    // wrong door costs one tap; answering "absent" when a wallet IS
    // there would let a create replace it without asking. See
    // docs/plans/native-ui-contracts.d/2026-12-20-02-boot-check-panic-fails-closed.md.
    let fail = ctx.fail_boot_key_check;
    ctx.off_thread_answered(
        BOOT_DEFERRED_DELAY,
        move || {
            if fail {
                panic!("fail_boot_key_check test seam");
            }
            let found = keychain::identity_exists(KEYCHAIN_ACCOUNT);
            println!("cb: probe saved-key={}", u8::from(found));
            found
        },
        |s, r| {
            // A panicked or unstarted probe: fail closed (see above).
            let found = r.unwrap_or(true);
            s.apply_saved_key_probe(found)
        },
    );
}

/// The state of the key's cloud backup, once a worker has asked. iCloud: at once.
/// Google: after the first frame, like every other question of the start. With
/// neither there is nothing to ask.
pub(crate) fn sync_status(ctx: &Ctx) {
    let vault = Vault::here();
    if vault.kind() == CloudBackupKind::BlockStore {
        return ask_backup(&ctx.poster, &ctx.alive, BOOT_DEFERRED_DELAY, vault, true);
    }
    if vault.kind() == CloudBackupKind::None {
        return; // off, as the state starts
    }
    ctx.off_thread(
        Duration::ZERO,
        move || vault.refresh(true),
        |s, stamp| {
            let avail = stamp.availability == CloudAvailability::Available;
            s.icloud_backup = if s.identity().is_some() { stamp.state == BackupEntryState::Synced } else { avail };
            s.view.ui.icloud_backup = s.icloud_backup;
            s.view.ui.icloud_enabled = avail;
        },
    );
}

/// Ask Google's backup again, on a worker. `entry`: also what it holds.
pub(in crate::app) fn refresh_backup(poster: &Poster, vault: Vault, entry: bool) {
    let alive = Arc::new(AtomicBool::new(true)); // a dead driver's answer is dropped by its epoch
    ask_backup(poster, &alive, Duration::ZERO, vault, entry);
}

fn ask_backup(poster: &Poster, alive: &Arc<AtomicBool>, delay: Duration, vault: Vault, entry: bool) {
    // A worker that failed says nothing: the last stamp stands.
    let ask = move || on_backup_worker(|| vault.refresh(entry));
    answered(poster, alive, delay, ask, |s, r| s.backup_asked(r.is_ok()));
}

/// One write or clear, on a worker. `None`: the worker failed.
pub(in crate::app) fn run_backup_job<T: Send + 'static>(
    poster: &Poster,
    run: impl FnOnce() -> T + Send + 'static,
    apply: impl FnOnce(&mut State, Option<T>) + Send + 'static,
) {
    let alive = Arc::new(AtomicBool::new(true)); // as above
    answered(poster, &alive, Duration::ZERO, move || on_backup_worker(run), |s, r| apply(s, r.ok()));
}

/// Whether the saved key opens, for [`State::look_before_erase`]: on a worker, without a
/// prompt and without a call to the backup. One that failed says no.
pub(in crate::app) fn look_at_saved_key(
    poster: &Poster,
    opens: impl FnOnce() -> bool + Send + 'static,
    apply: impl FnOnce(&mut State, bool) + Send + 'static,
) {
    let alive = Arc::new(AtomicBool::new(true)); // as above
    answered(poster, &alive, Duration::ZERO, opens, |s, r| apply(s, r.unwrap_or(false)));
}

/// The erase waits no longer than `wait` for [`look_at_saved_key`].
pub(in crate::app) fn end_erase_look_after(poster: &Poster, wait: Duration, turn: u64) {
    let alive = Arc::new(AtomicBool::new(true)); // as above
    answered(poster, &alive, wait, || (), move |s, _| s.erase_look_timed_out(turn));
}

/// Look at the backup again after `wait`: a store is held.
pub(in crate::app) fn look_at_backup_after(poster: &Poster, wait: Duration) {
    let alive = Arc::new(AtomicBool::new(true)); // as above
    answered(poster, &alive, wait, || (), |s, _| s.on_refresh_cloud_backup());
}

/// A restored key waits no longer than `wait` for its network and account.
pub(in crate::app) fn end_restore_after(poster: &Poster, wait: Duration, turn: u64) {
    let alive = Arc::new(AtomicBool::new(true)); // as above
    answered(poster, &alive, wait, || (), move |s, _| s.restore_timed_out(turn));
}

/// Whether the saved item itself syncs, asked on this thread (it forbids a prompt).
/// The answer is newer than that of a worker that is still asking.
pub(in crate::app) fn synced_now() -> bool {
    let vault = Vault::here();
    let synced = keychain::is_synced(KEYCHAIN_ACCOUNT);
    if vault.kind() == CloudBackupKind::IcloudKeychain {
        let before = vault.stamp();
        // Never `Unknown`, which would turn the switch off for good.
        let availability = match before.fresh {
            true => before.availability,
            false if keychain::icloud_available() => CloudAvailability::Available,
            false => CloudAvailability::NoPlayServices,
        };
        let state = if synced { BackupEntryState::Synced } else { BackupEntryState::None };
        vault.publish(BackupStamp { availability, state, fresh: true });
    }
    synced
}

/// The "Restore saved key" read; the caller has passed Welcome's gate.
pub(crate) fn unlock_gated(ctx: &Ctx) {
    // The gated read waits on a person: a worker, never the actor.
    // A panicked read still answers (as a keychain error) and
    // ends Welcome busy, or Welcome would stay greyed out.
    let (fail, cell) = (ctx.fail_restore_read, ctx.home.cell());
    let vault = Vault::here();
    if vault.kind() == CloudBackupKind::BlockStore {
        return unlock_or_restore(ctx, vault, cell);
    }
    ctx.off_thread_answered(
        Duration::ZERO,
        move || {
            if fail {
                panic!("fail_restore_read test seam");
            }
            cell.hold_for_return(keychain::load_secret_gated(KEYCHAIN_ACCOUNT, "unlock your Graffito identity"))
        },
        |st, r| st.finish_restore(held_or_failed(r)),
    );
}

/// The same where the key may be in Google's backup: the prompt once, then this
/// phone's own key; only if it has none, the backup.
fn unlock_or_restore(ctx: &Ctx, vault: Vault, cell: SeedCell) {
    let (poster, alive, asks) = (ctx.poster.clone(), ctx.alive.clone(), (vault.clone(), cell.clone()));
    ctx.off_thread_answered(
        Duration::ZERO,
        move || read_for_tap(&asks.0, &asks.1),
        move |st, r| match r {
            Ok(TapRead::NoLocalKey) => {
                st.no_key_for_tap();
                let removed = st.removed_records();
                let read = move || cell.hold_for_return(on_backup_worker(|| vault.read_backup(&removed)));
                answered(&poster, &alive, Duration::ZERO, read, |st, r| st.finish_backup_read(held_or_failed(r)));
            }
            Ok(TapRead::Local(held)) => st.finish_restore(held.take()),
            Err(WorkerFailed) => st.finish_restore(held_or_failed(Err(WorkerFailed))),
        },
    );
}

/// The read for a tap that needs the seed ([`State::unlock_first`]). GATED:
/// the plain read shows no prompt on Android, nor for a synced key on Apple.
pub(in crate::app) fn unlock_for_tap(ctx: &Ctx, cell: SeedCell, gen: u64) {
    #[cfg(test)]
    if SCRIPTED_UNLOCKS.with(|s| s.borrow_mut().as_mut().map(|asked| asked.push(gen))).is_some() {
        return;
    }
    ctx.off_thread_answered(
        Duration::ZERO,
        move || cell.hold_for_return(keychain::load_secret_gated(KEYCHAIN_ACCOUNT, crate::copy::UNLOCK_REASON)),
        move |st, r| st.finish_unlock(gen, held_or_failed(r)),
    );
}

/// What the key store says about the saved quantum key.
pub(crate) enum QuantumAnswer {
    /// Whether there is one; asked without a prompt.
    Present(Result<bool, String>),
    Read(Result<Option<Zeroizing<String>>, String>),
}

/// The quantum key's item in a test: the test answers the workers itself.
#[cfg(test)]
pub(crate) struct ScriptedQuantum {
    pub prompts: bool,
    /// Each worker question: its number, and whether it reads the key.
    pub asked: Vec<(u64, bool)>,
    /// What a read on the caller's thread returns, and how many there were.
    pub item: Result<Option<Zeroizing<String>>, String>,
    pub reads: usize,
    /// The error of the next store; without one it goes into `item`.
    pub store_err: Option<String>,
    pub removed: usize,
    /// The next deletes leave `item` where it is.
    pub keeps: bool,
}

/// Whether reading the quantum key can show a system prompt.
pub(crate) fn quantum_read_prompts() -> bool {
    #[cfg(test)]
    if let Some(prompts) = SCRIPTED_QUANTUM.with(|s| s.borrow().as_ref().map(|q| q.prompts)) {
        return prompts;
    }
    cfg!(not(target_os = "android"))
}

/// Read the quantum key on this thread: for a tap that cannot go on without
/// the answer and has no worker to wait for. It can block on a prompt.
pub(crate) fn read_quantum_key() -> Result<Option<Zeroizing<String>>, String> {
    #[cfg(test)]
    if let Some(item) = SCRIPTED_QUANTUM.with(|s| {
        s.borrow_mut().as_mut().map(|q| {
            q.reads += 1;
            q.item.clone()
        })
    }) {
        return item;
    }
    keychain::load_secret_protected(PQ_IMPORTED_ACCOUNT, "unlock your quantum key")
}

/// Whether a quantum key is saved, on this thread, without a prompt and without
/// reading it.
pub(crate) fn quantum_key_present() -> Result<bool, String> {
    #[cfg(test)]
    if let Some(there) = SCRIPTED_QUANTUM.with(|s| {
        s.borrow().as_ref().map(|q| match &q.item {
            Ok(item) => Ok(item.is_some()),
            Err(e) if keychain::is_key_lost(e) => Ok(true), // its item is there
            Err(e) => Err(e.clone()),
        })
    }) {
        return there;
    }
    keychain::item_present(PQ_IMPORTED_ACCOUNT)
}

/// Save the quantum key in place of any other. After an error the store may
/// hold either key, or none.
pub(crate) fn store_quantum_key(armor: &str) -> Result<(), String> {
    #[cfg(test)]
    if let Some(r) = SCRIPTED_QUANTUM.with(|s| {
        s.borrow_mut().as_mut().map(|q| match q.store_err.take() {
            Some(e) => Err(e),
            None => {
                q.item = Ok(Some(armor.to_string().into()));
                Ok(())
            }
        })
    }) {
        return r;
    }
    keychain::store_secret_protected(PQ_IMPORTED_ACCOUNT, armor, false)
}

/// Run `delete` on the item of `account`; whether the item is gone. `present`
/// decides, after every delete, because neither `Ok` nor an error proves
/// anything about the item. No answer is "not gone".
fn is_gone_after(
    account: &str,
    delete: impl FnOnce() -> Result<(), String>,
    present: impl FnOnce() -> Result<bool, String>,
) -> bool {
    let deleted = delete();
    let there = present();
    let gone = there == Ok(false);
    if deleted.is_err() || !gone {
        println!("cb: delete account={} gone={} delete={deleted:?} there={there:?}", keychain::account_class(account), u8::from(gone));
    }
    gone
}

/// [`is_gone_after`] with the key store's own probe.
fn is_gone_from_store(account: &str, delete: impl FnOnce(&str) -> Result<(), String>) -> bool {
    is_gone_after(account, || delete(account), || keychain::item_present(account))
}

/// Delete the saved seed. `false`: it may still be there.
pub(crate) fn delete_saved_seed() -> bool {
    #[cfg(test)]
    if let Some(there) = SEED_KEPT.with(|s| s.borrow_mut().take()) {
        return is_gone_after(KEYCHAIN_ACCOUNT, || Ok(()), || there);
    }
    let gone = is_gone_from_store(seed_account(), keychain::delete_secret);
    // Every test of this process shares the in-memory item, so another one may
    // have stored it before the probe: only the answer is not used there.
    gone || cfg!(test)
}

/// Delete the saved quantum key, which need not be readable. `false`: it may
/// still be there.
pub(crate) fn remove_quantum_key() -> bool {
    is_gone_after(PQ_IMPORTED_ACCOUNT, delete_quantum_item, quantum_key_present)
}

#[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
thread_local! {
    static KEEP_QUANTUM_ITEM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Test seam for the Slint app's tests: while set, a delete of the quantum key
/// on this thread leaves the item in the store and still returns `Ok`. The
/// probe after it is the real one.
#[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
impl State {
    #[doc(hidden)]
    pub fn keep_quantum_item_for_test(keep: bool) {
        KEEP_QUANTUM_ITEM.with(|k| k.set(keep));
    }
}

fn delete_quantum_item() -> Result<(), String> {
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    if KEEP_QUANTUM_ITEM.with(|k| k.get()) {
        return Ok(());
    }
    #[cfg(test)]
    if let Some(r) = SCRIPTED_QUANTUM.with(|s| {
        s.borrow_mut().as_mut().map(|q| {
            q.removed += 1;
            if !q.keeps {
                q.item = Ok(None);
            }
            Ok(()) // also when it keeps the item
        })
    }) {
        return r;
    }
    keychain::delete_secret(PQ_IMPORTED_ACCOUNT)
}

/// The worker's question to the key store.
fn quantum_answer(account: &str, loads: bool, read: impl FnOnce() -> Result<Option<Zeroizing<String>>, String>) -> QuantumAnswer {
    match loads {
        true => QuantumAnswer::Read(read()),
        false => QuantumAnswer::Present(keychain::item_present(account)),
    }
}

/// What a worker that gave no answer stands for: a read that failed.
fn quantum_or_failed(r: Result<QuantumAnswer, WorkerFailed>) -> QuantumAnswer {
    r.unwrap_or_else(|WorkerFailed| QuantumAnswer::Read(Err(KEYCHAIN_WORKER_FAILED.to_string())))
}

/// Ask for the quantum key on a worker: read it (`loads`), or only look
/// whether there is one, which never prompts. Only a tap leads here
/// ([`State::look_for_quantum_key`], [`State::unlock_first`]).
pub(in crate::app) fn ask_quantum_key(poster: &Poster, alive: &Arc<AtomicBool>, cell: SeedCell, seq: u64, loads: bool) {
    #[cfg(test)]
    if SCRIPTED_QUANTUM.with(|s| s.borrow_mut().as_mut().map(|q| q.asked.push((seq, loads)))).is_some() {
        return;
    }
    answered(
        poster,
        alive,
        Duration::ZERO,
        move || match quantum_answer(PQ_IMPORTED_ACCOUNT, loads, read_quantum_key) {
            QuantumAnswer::Read(r) => Ok(cell.hold_for_return(r)),
            QuantumAnswer::Present(there) => Err(there),
        },
        move |st, r| {
            let answer = r.map(|a| a.map_or_else(QuantumAnswer::Present, |held| QuantumAnswer::Read(held.take())));
            st.finish_quantum_key(seq, quantum_or_failed(answer))
        },
    );
}

impl Ctx {
    /// Run `work` on a fresh worker thread, then `apply` its result on the
    /// actor, unless the driver stopped meanwhile.
    fn off_thread<T: Send + 'static>(
        &self,
        delay: Duration,
        work: impl FnOnce() -> T + Send + 'static,
        apply: impl FnOnce(&mut State, T) + Send + 'static,
    ) {
        #[cfg(test)]
        if WORKERS_BY_HAND.with(|w| w.borrow().is_some()) {
            return waits_for_the_test(&self.alive, delay, work, |s, r| {
                if let Ok(r) = r {
                    apply(s, r)
                }
            });
        }
        let poster = self.poster.clone();
        let alive = self.alive.clone();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            // A stopped driver's workers must not reach the keychain either.
            if !alive.load(Ordering::SeqCst) {
                return;
            }
            let r = work();
            if alive.load(Ordering::SeqCst) {
                post(&poster, move |s| apply(s, r));
            }
        });
    }

    /// [`Ctx::off_thread`] for a worker whose answer something waits on (the
    /// restore ends Welcome's busy state): if `work` panics, `apply` still
    /// runs, with `Err(WorkerFailed)`, and so it does if the thread cannot be
    /// started. The `alive` checks are the same as
    /// `off_thread`'s: a stopped driver's worker neither reaches `work` nor
    /// posts. Whatever `work` held is dropped by the unwind, as before; the
    /// payload is dropped here without being read, so it never reaches a
    /// status, the views or the FFI; the default panic hook still prints it
    /// to stderr.
    fn off_thread_answered<T: Send + 'static>(
        &self,
        delay: Duration,
        work: impl FnOnce() -> T + Send + 'static,
        apply: impl FnOnce(&mut State, Result<T, WorkerFailed>) + Send + 'static,
    ) {
        answered(&self.poster, &self.alive, delay, work, apply)
    }
}

/// [`Ctx::off_thread_answered`], also for a front end without a driver.
fn answered<T: Send + 'static>(
    poster: &Poster,
    alive: &Arc<AtomicBool>,
    delay: Duration,
    work: impl FnOnce() -> T + Send + 'static,
    apply: impl FnOnce(&mut State, Result<T, WorkerFailed>) + Send + 'static,
) {
    #[cfg(test)]
    if WORKERS_BY_HAND.with(|w| w.borrow().is_some()) {
        return waits_for_the_test(alive, delay, work, apply);
    }
    let (poster, alive) = (poster.clone(), alive.clone());
    // `apply` waits in a slot both the worker and a failed spawn reach:
    // whichever runs takes it, so it is posted at most once.
    let slot = Arc::new(Mutex::new(Some(apply)));
    let (w_slot, w_poster, w_alive) = (slot.clone(), poster.clone(), alive.clone());
    let spawned = spawn_worker(move || {
        std::thread::sleep(delay);
        // A stopped driver's workers must not reach the keychain either.
        if !w_alive.load(Ordering::SeqCst) {
            return;
        }
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).map_err(|payload| {
            drop(payload);
            eprintln!("cb: worker-panic (answered)");
            WorkerFailed
        });
        if w_alive.load(Ordering::SeqCst) {
            if let Some(apply) = w_slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
                post(&w_poster, move |s| apply(s, r));
            }
        }
    });
    // The OS would not start a thread: answer now, as a failed worker,
    // instead of panicking on the actor and never answering.
    if spawned.is_err() {
        eprintln!("cb: worker-spawn-failed (answered)");
        if alive.load(Ordering::SeqCst) {
            if let Some(apply) = slot.lock().unwrap_or_else(|e| e.into_inner()).take() {
                post(&poster, move |s| apply(s, Err(WorkerFailed)));
            }
        }
    }
}

#[cfg(test)]
mod off_thread_answered_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// What the worker that asks about the quantum key does, on the memory key
    /// store: looking never reads, and no answer is a failed read, not "none".
    #[test]
    fn the_quantum_worker_looks_or_reads() {
        graffito_platform::force_memory_keychain();
        let acct = "graffito-test-quantum-worker";
        let look = || quantum_answer(acct, false, || panic!("looking must not read"));
        let read = || quantum_answer(acct, true, || keychain::load_secret_protected(acct, ""));
        let _ = keychain::delete_secret(acct);
        assert!(matches!(look(), QuantumAnswer::Present(Ok(false))));
        assert!(matches!(read(), QuantumAnswer::Read(Ok(None))));
        keychain::store_secret_protected(acct, "throwaway", false).unwrap();
        assert!(matches!(look(), QuantumAnswer::Present(Ok(true))));
        assert!(matches!(read(), QuantumAnswer::Read(Ok(Some(t))) if t.as_str() == "throwaway"));
        keychain::delete_secret(acct).unwrap();
        let failed = quantum_or_failed(Err(WorkerFailed));
        assert!(matches!(failed, QuantumAnswer::Read(Err(e)) if e == KEYCHAIN_WORKER_FAILED && !keychain::is_key_lost(&e)));
        assert!(matches!(quantum_or_failed(Ok(look())), QuantumAnswer::Present(Ok(false))));
    }

    /// The delete and the probe of the saved seed, on an item of its own.
    #[test]
    fn a_delete_is_checked_in_the_key_store() {
        graffito_platform::force_memory_keychain();
        let acct = "graffito-test-checked-delete";
        keychain::store_secret_protected(acct, "throwaway", false).unwrap();
        assert!(!is_gone_from_store(acct, |_| Ok(())), "Ok, and the item is still there");
        assert_eq!(keychain::item_present(acct), Ok(true));
        assert!(is_gone_from_store(acct, keychain::delete_secret));
        assert_eq!(keychain::item_present(acct), Ok(false));
    }

    /// Only a probe that says "not there" counts, whatever the delete returned.
    #[test]
    fn no_answer_is_not_gone() {
        let gone = |deleted: Result<(), String>, there| is_gone_after("graffito-test-gone", || deleted, || there);
        for deleted in [Ok(()), Err("refused".to_string())] {
            assert!(gone(deleted.clone(), Ok(false)));
            assert!(!gone(deleted.clone(), Ok(true)));
            assert!(!gone(deleted, Err("no answer".to_string())));
        }
    }

    /// A `Ctx` whose poster counts its wakes (one per posted job), on an
    /// epoch no `State` has, so a posted job never runs anywhere.
    fn ctx(alive: bool, wakes: &Arc<AtomicUsize>) -> Ctx {
        let w = wakes.clone();
        Ctx::stub(alive, Poster::with_epoch(Arc::new(move || {
            w.fetch_add(1, Ordering::SeqCst);
        }), u64::MAX - 11))
    }

    /// The OS cannot start the worker thread: the answer is posted at once
    /// (as `Err(WorkerFailed)`), `work` never runs, and a stopped driver
    /// still posts nothing.
    #[test]
    fn a_worker_that_cannot_start_still_answers_unless_stopped() {
        for alive in [true, false] {
            let wakes = Arc::new(AtomicUsize::new(0));
            let ran = Arc::new(AtomicBool::new(false));
            let r2 = ran.clone();
            FAIL_NEXT_SPAWN.with(|c| c.set(true));
            ctx(alive, &wakes).off_thread_answered(
                Duration::ZERO,
                move || r2.store(true, Ordering::SeqCst),
                |_, _| {},
            );
            assert!(!FAIL_NEXT_SPAWN.with(|c| c.get()), "the seam fired");
            assert_eq!(wakes.load(Ordering::SeqCst), usize::from(alive), "alive={alive}: answered iff the driver runs");
            std::thread::sleep(Duration::from_millis(50));
            assert!(!ran.load(Ordering::SeqCst), "work never ran");
            assert_eq!(wakes.load(Ordering::SeqCst), usize::from(alive), "alive={alive}: posted at most once");
        }
    }

    /// A stopped driver's worker neither runs `work` (no keychain call) nor
    /// posts. The live control, whose `work` panics, shows the same setup
    /// does observe a run and a post.
    #[test]
    fn a_stopped_drivers_answered_worker_neither_works_nor_posts() {
        let dead_wakes = Arc::new(AtomicUsize::new(0));
        let dead_ran = Arc::new(AtomicBool::new(false));
        let ran = dead_ran.clone();
        ctx(false, &dead_wakes).off_thread_answered(
            Duration::ZERO,
            move || ran.store(true, Ordering::SeqCst),
            |_, _| {},
        );

        let live_wakes = Arc::new(AtomicUsize::new(0));
        let live_ran = Arc::new(AtomicBool::new(false));
        let ran = live_ran.clone();
        ctx(true, &live_wakes).off_thread_answered(
            Duration::ZERO,
            move || {
                ran.store(true, Ordering::SeqCst);
                panic!("off_thread_answered test");
            },
            |_, _: Result<(), WorkerFailed>| {},
        );
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while live_wakes.load(Ordering::SeqCst) == 0 {
            assert!(std::time::Instant::now() < end, "the live control never posted");
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(live_ran.load(Ordering::SeqCst), "control: work ran");
        // Both workers started together; give the dead one the same time again.
        std::thread::sleep(Duration::from_millis(100));
        assert!(!dead_ran.load(Ordering::SeqCst), "a stopped driver's worker must not run work");
        assert_eq!(dead_wakes.load(Ordering::SeqCst), 0, "a stopped driver's worker must not post");
    }
}
