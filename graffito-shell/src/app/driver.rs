//! The toolkit-free driver that runs [`State`] for a native front end.
//!
//! The Slint adapter drives `State` from its event loop through `cb!`,
//! `sync_in` / `sync_out` and `apply_pending`. A native front end has no such
//! loop inside Rust, so this module is the equivalent: one shell-owned
//! **actor thread** owns the `State` outright and everything that touches it
//! arrives as a message on one channel.
//!
//! # Threading model (and why)
//!
//! * `State` is built on the actor thread and never leaves it. There is no
//!   `Mutex<State>`: the single owner is what the old `Rc<RefCell<State>>`
//!   guaranteed (one handler at a time, in order), minus the runtime borrow
//!   checks, and nothing can deadlock on a lock that does not exist.
//! * [`Driver::dispatch`] only enqueues. It never runs a handler and never
//!   blocks the caller, so a handler that parks on a person (a file dialog,
//!   a biometric prompt) stalls the actor but never the UI thread. Actions
//!   from any number of threads are applied in channel order, none lost.
//! * Worker threads (the 31 network workers and the timers below) hand
//!   results back with [`post`] exactly as under Slint: the job goes on the
//!   shared queue and the [`Poster`] wake closure sends one [`Msg::Drain`]
//!   to the actor, which runs [`State::drain_pending`]. Wakes coalesce.
//! * Views are read from a **published snapshot** (`Arc<Views>`), refreshed
//!   after every step, not from `State`. A getter therefore never waits for
//!   a handler, so a UI thread can always read while the actor is parked
//!   inside a host call that needs that same UI thread.
//! * After a step the actor publishes the new snapshot, then calls the
//!   `on_change` callback with `(old, new)` on the actor thread with no lock
//!   held: a listener may call getters, or dispatch, re-entrantly.
//!
//! Process-global state this inherits from the Slint design: the result
//! queue ([`QUEUE`](crate::app::QUEUE)), `NET_OPS` and the scan lane are
//! statics, so only ONE driver may be alive per process ([`Driver::start`]
//! refuses a second). Every driver has its own **epoch** (stamped on its
//! [`Poster`]); a job posted by a worker that outlived its driver carries the
//! old epoch and is dropped unrun by the next driver, so it can never touch
//! a newer `State`.
//!
//! # Shutdown
//!
//! [`Driver::shutdown`] (and `Drop`, which calls it) only signals: it never
//! joins, so it is safe on the UI thread even while the actor is parked in a
//! host call. The process slot is freed when the actor thread actually
//! exits, i.e. after the handler in progress returns.
//!
//! # Failure
//!
//! A panic in a handler or in `on_change` is caught and logged, and the actor
//! carries on. A panic that escapes (boot, startup) marks the driver
//! [failed](Driver::has_failed): the actor stays parked, still holding the
//! process slot, until `shutdown`; `on_failed` is called once, and
//! [`Driver::dispatch`] drops (and logs) actions while
//! [`Driver::is_alive`] is false instead of queueing them silently.

use crate::app::boot::{boot_state, BootOptions};
use crate::app::*;
use crate::{Action, Effect, Views};
use crate::ViewInput;
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::Duration;

/// Delay of the first network sync after a key was loaded at boot.
pub const BOOT_SYNC_DELAY: Duration = Duration::from_millis(300);
/// Delay of the off-thread keychain probe / auto-unlock and of the
/// "ready" flag, so none of it competes with the first frame.
pub const BOOT_DEFERRED_DELAY: Duration = Duration::from_millis(700);
/// Debounce of compose edits (same as the Slint timers).
pub const COMPOSE_DEBOUNCE: Duration = Duration::from_millis(150);
/// Period of the Home auto-refresh.
pub const AUTO_REFRESH_PERIOD: Duration = Duration::from_secs(60);
/// Effects may queue further effects; stop a runaway chain here.
const MAX_EFFECT_STEPS: usize = 64;

/// Why [`Driver::start`] refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DriverError {
    /// Another driver is alive in this process (see the module doc).
    AlreadyRunning,
}

impl std::fmt::Display for DriverError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DriverError::AlreadyRunning => f.write_str("a Graffito app is already running in this process"),
        }
    }
}

impl std::error::Error for DriverError {}

/// Called on the actor thread, no lock held, with the snapshot before and
/// after a step that changed the views. The third argument is the number of
/// [`Driver::set_input`] calls the actor has PROCESSED (applied or rejected)
/// as of the `new` snapshot: views and counter are one consistent pair.
pub type OnChange = Arc<dyn Fn(&Views, &Views, u64) + Send + Sync>;

/// What a front end can set when starting a driver.
#[derive(Clone, Debug, Default)]
pub struct DriverOptions {
    pub boot: BootOptions,
    /// Test seam: panic during boot, to exercise the failed state.
    #[doc(hidden)]
    pub fail_boot: bool,
    /// Withhold the network default node (`State::offline_default_node`), so
    /// a test can never queue a scan against a public node.
    pub offline: bool,
    /// Busy flag the host adapter raises around blocking host calls.
    pub host_busy: HostBusy,
    /// Test seam: the toast tick (default [`TOAST_TICK`]).
    #[doc(hidden)]
    pub toast_tick: Option<Duration>,
    /// Test seam: the "Restore saved key" worker panics before it reads the
    /// keychain, to exercise the answer a panicked worker still gives.
    #[doc(hidden)]
    pub fail_restore_read: bool,
    /// Test seam: the boot check of the saved wallet (the auto-unlock, or the
    /// presence probe) panics before it reaches the keychain, to exercise the
    /// fail-closed answer a panicked check still gives.
    #[doc(hidden)]
    pub fail_boot_key_check: bool,
}

/// The `e` of the `keychain: {e}` status a restore or the boot auto-unlock
/// shows when its worker panicked. Fixed text: the panic payload never
/// reaches a status, the views or the FFI; the default panic hook still
/// prints it to stderr.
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

/// "A host call that can block on a person (file dialog, clipboard, URL,
/// biometric prompt) is in progress". The front end's host adapter holds a
/// clone and wraps each such call in [`HostBusy::enter`]. While it is set,
/// [`Driver::dispatch`] drops `NavBack`, exactly as the Slint adapter does
/// when its `State` is borrowed by a handler parked in a native dialog
/// (`src/nav_back.rs`): no retry, no log. Every other action stays queued.
#[derive(Clone, Debug, Default)]
pub struct HostBusy {
    busy: Arc<std::sync::atomic::AtomicUsize>,
    /// How many blocking host calls have been entered so far, ever.
    entered: Arc<AtomicU64>,
}

/// Ends the busy window when dropped.
pub struct HostBusyGuard(Arc<std::sync::atomic::AtomicUsize>);

impl HostBusy {
    pub fn enter(&self) -> HostBusyGuard {
        self.entered.fetch_add(1, Ordering::SeqCst);
        self.busy.fetch_add(1, Ordering::SeqCst);
        HostBusyGuard(self.busy.clone())
    }
    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst) > 0
    }
    /// Host calls entered so far (a stamp for "did one start since?").
    pub fn entered(&self) -> u64 {
        self.entered.load(Ordering::SeqCst)
    }
}

impl Drop for HostBusyGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Toast countdown, as `ui/app.slint`'s `toast-timer`: a 250 ms tick while
/// the toast is open decrements `toast_ticks` (set to 6 by every new toast),
/// and at 0 the toast closes: 1.5 s after the LAST toast.
pub const TOAST_TICK: Duration = Duration::from_millis(250);
/// Value `toast_ticks` restarts from (`globals.slint`: `toast-ticks = 6`).
pub const TOAST_TICKS: i32 = 6;

/// Source of driver epochs. 0 is the Slint app's ([`SLINT_EPOCH`]).
static EPOCH: AtomicU64 = AtomicU64::new(1);

enum Msg {
    /// The action and, for `NavBack`, the host-call counter at dispatch.
    Action(Action, u64),
    /// The input and its sequence number (see [`Driver::set_input`]).
    Input(ViewInput, u64),
    Drain,
    /// Run a closure on the actor between steps, with the last published
    /// views and whether the actor has failed. Ordered with everything else.
    Call(ActorCall),
    Stop,
}

/// Fields (`section.field`) a handler wrote since the UI last read their
/// section; see [`Driver::ack_section`].
///
/// Each mark holds the value the shell wrote: a read clears it only when the
/// snapshot it returned already CONTAINS that value ([`Driver::ack_section`]).
pub type DirtyFields = Arc<Mutex<std::collections::HashMap<&'static str, ViewInput>>>;

/// See [`Msg::Call`].
pub type ActorCall = Box<dyn FnOnce(&Views, bool) + Send>;

static LIVE: AtomicBool = AtomicBool::new(false);

/// Where the (process-wide, register-once) iCloud change observer posts.
static ICLOUD_TARGET: Mutex<Option<Poster>> = Mutex::new(None);
static ICLOUD_ONCE: std::sync::Once = std::sync::Once::new();

/// Live cross-device contact sync: when another device's change lands in the
/// iCloud key-value store, merge it on the actor. The platform observer can
/// only be registered once per process (its token is leaked on purpose), so
/// it posts to whichever driver is current; a dead one's epoch makes the job
/// a no-op. A no-op off Apple platforms.
fn watch_icloud(poster: &Poster) {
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

/// Frees the process-wide slot when the actor thread ends, panic included.
struct LiveGuard;
impl Drop for LiveGuard {
    fn drop(&mut self) {
        *ICLOUD_TARGET.lock().unwrap() = None;
        let _ = take_all();
        // A dead driver's queued scan keys must not absorb the next
        // driver's submissions.
        scan_lane_clear_queued();
        LIVE.store(false, Ordering::SeqCst);
    }
}

/// Handle to the actor. Dropping it stops the actor (see [`Drop`]).
pub struct Driver {
    tx: Sender<Msg>,
    snapshot: Arc<Mutex<Arc<Views>>>,
    alive: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    host_busy: HostBusy,
    /// UI-written fields a handler wrote that the UI has not read since.
    dirty: DirtyFields,
    /// Inputs assigned a sequence number so far (the next is this + 1). The
    /// lock also orders number assignment with the channel send, so numbers
    /// are applied in the order they were handed out.
    input_seq: Mutex<u64>,
    /// Dropping this wakes the auto-refresh ticker so it exits.
    _ticker_stop: Mutex<Option<Sender<()>>>,
    scan: ScanLink,
}

/// What a native scan session needs from the actor: the way to post a job to
/// it, the cancel flag `CancelScan`/back set, and the generation a new scan
/// bumps (so a session from an earlier scan can tell it is stale).
#[derive(Clone)]
pub struct ScanLink {
    pub poster: Poster,
    pub cancel: Arc<AtomicBool>,
    pub generation: Arc<AtomicU64>,
    alive: Arc<AtomicBool>,
}

impl ScanLink {
    /// True while the driver is running.
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
}

/// The views a client reads after [`Driver::start`] returns and before the
/// actor's first publish: the defaults, except that Welcome is busy.
///
/// Boot (`startup`, which begins the boot check of the saved wallet and so
/// sets `welcome_busy`) runs on the actor thread after `start` has returned.
/// Seeded with `Views::default()` (`welcome_busy: false`), that window showed
/// Welcome enabled while every Welcome action sent in it would be refused:
/// RealModeFlowTest.f02 waited for `welcome_busy == false`, read the pre-boot
/// default, and its `door-import` tap was refused with "boot-check" (CI run
/// 50763767353). Nothing on Welcome can run before boot, so busy is the
/// honest answer. `create_guard_pending` is left false: the shell never
/// publishes it without `create_replaces_saved` and its copy, and a client
/// that greys Welcome out on `welcome_busy` sends no create meanwhile (one
/// sent anyway is refused once boot has begun the check). The bridge seeds
/// its own mirror from this same function.
pub fn pre_boot_views() -> Views {
    let mut v = Views::default();
    v.onboarding.welcome_busy = true;
    v
}

impl Driver {
    /// Start the actor. Returns at once: boot (config, contacts, `State`
    /// construction) and every keychain / network step run on the actor or
    /// its worker threads, never on the caller's. Views read before boot
    /// publishes are [`pre_boot_views`] (the defaults, with Welcome busy);
    /// `on_change` fires when boot publishes.
    pub fn start(
        host: Arc<dyn crate::Host>,
        opts: DriverOptions,
        on_change: OnChange,
        on_failed: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Driver, DriverError> {
        if LIVE.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return Err(DriverError::AlreadyRunning);
        }
        // A previous driver's late workers may have queued jobs for a State
        // that no longer exists.
        let _ = take_all();
        scan_lane_clear_queued();
        let host_busy = opts.host_busy.clone();
        let dirty: DirtyFields = Arc::default();
        let dirty_a = dirty.clone();
        let busy_a = host_busy.clone();
        let (tx, rx) = channel::<Msg>();
        let (ticker_stop, ticker_rx) = channel::<()>();
        let snapshot = Arc::new(Mutex::new(Arc::new(pre_boot_views())));
        let alive = Arc::new(AtomicBool::new(true));
        let wake_queued = Arc::new(AtomicBool::new(false));

        let wake_tx = Mutex::new(tx.clone());
        let wake_flag = wake_queued.clone();
        let epoch = EPOCH.fetch_add(1, Ordering::SeqCst);
        let poster = Poster::with_epoch(Arc::new(move || {
            if !wake_flag.swap(true, Ordering::SeqCst) {
                let _ = wake_tx.lock().unwrap().send(Msg::Drain);
            }
        }), epoch);

        let scan = ScanLink {
            poster: poster.clone(),
            cancel: Arc::new(AtomicBool::new(true)),
            generation: Arc::new(AtomicU64::new(0)),
            alive: alive.clone(),
        };
        let scan_a = scan.clone();
        let snap = snapshot.clone();
        let alive_a = alive.clone();
        let failed = Arc::new(AtomicBool::new(false));
        let failed_a = failed.clone();
        std::thread::Builder::new()
            .name("graffito-shell".into())
            .spawn(move || {
                let _live = LiveGuard;
                let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    actor(&rx, host, opts, poster, alive_a.clone(), &snap, &on_change, ticker_rx, &wake_queued, dirty_a, busy_a, scan_a)
                }));
                alive_a.store(false, Ordering::SeqCst);
                if run.is_err() {
                    // Something outside the per-step guards panicked (boot,
                    // startup). Say so, then HOLD the slot until shutdown so
                    // a dead app is never replaced under its owner.
                    eprintln!("cb: actor-failed");
                    failed_a.store(true, Ordering::SeqCst);
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_failed()));
                    for msg in rx {
                        match msg {
                            Msg::Stop => break,
                            Msg::Call(f) => {
                                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    f(&Views::default(), true)
                                }));
                            }
                            _ => {}
                        }
                    }
                }
                // `_live` frees the process-wide slot here.
            })
            .expect("spawn graffito-shell");
        Ok(Driver { tx, snapshot, alive, failed, host_busy, dirty, input_seq: Mutex::new(0), _ticker_stop: Mutex::new(Some(ticker_stop)), scan })
    }

    /// Queue `action`; returns at once. Safe from any thread. After a
    /// failure or a shutdown the action is NOT queued: this is logged and
    /// [`Driver::is_alive`] says false, so a front end can tell.
    pub fn dispatch(&self, action: Action) {
        if !self.is_alive() {
            eprintln!("cb: dispatch-dropped actor-not-alive");
            return;
        }
        if self.host_busy.is_busy() && matches!(action, Action::Ui(crate::UiAction::NavBack)) {
            // Fast path. Slint drops the press when a handler is parked in a
            // native dialog (src/nav_back.rs); so do we, silently. The actor
            // decides again, with the stamp below, for a host call that
            // starts AFTER this dispatch but before the NavBack runs.
            return;
        }
        let stamp = self.host_busy.entered();
        let _ = self.tx.send(Msg::Action(action, stamp));
    }

    /// Run `f` on the actor, in channel order, with the last published views
    /// and whether the actor has failed. `false` (not queued) when the driver
    /// is not alive.
    pub fn call_on_actor(&self, f: ActorCall) -> bool {
        if !self.is_alive() {
            return false;
        }
        self.tx.send(Msg::Call(f)).is_ok()
    }

    /// Queue a UI-written field value, ordered with [`Driver::dispatch`]. The
    /// listeners are not told about the field the UI itself just wrote.
    ///
    /// Returns the input's sequence number: 1-based, counted per driver,
    /// assigned in the order inputs will be applied. The `on_change` counter
    /// reaches it once the actor has processed the input (applied it, or
    /// rejected it as an unseen shell write: both consume the number). `0`
    /// means nothing was queued (the actor is not alive).
    pub fn set_input(&self, input: ViewInput) -> u64 {
        // Liveness is checked and the number assigned under ONE lock, in the
        // same critical section as the send: numbers reach the actor in
        // order, and a non-zero number means the input was queued while the
        // driver was alive. It is then applied, or the app died first, which
        // `is_alive()` shows: a client waiting for `inputs_applied()` to reach
        // its number must also watch `is_alive()`.
        let mut n = self.input_seq.lock().unwrap();
        if !self.is_alive() {
            eprintln!("cb: input-dropped actor-not-alive");
            return 0;
        }
        *n += 1;
        let seq = *n;
        if self.tx.send(Msg::Input(input, seq)).is_err() {
            return 0;
        }
        seq
    }

    /// The UI read `section` (the getter) and got `seen`: a field's mark is
    /// cleared only when `seen` already holds the value the shell wrote, so
    /// the next input for it applies. A read of an OLDER snapshot (the
    /// marks are recorded just BEFORE a publish stores the new one) clears
    /// nothing, so a getter racing a publish cannot ack a write it has not
    /// seen.
    pub fn ack_section(&self, section: &str, seen: &Views) {
        let prefix = format!("{section}.");
        self.dirty
            .lock()
            .unwrap()
            .retain(|f, written| !(f.starts_with(&prefix) && written.current_in(seen) == *written));
    }

    /// The handle a native scan session uses to hand its result to the actor.
    pub fn scan_link(&self) -> ScanLink {
        self.scan.clone()
    }

    /// True until the actor has failed or been shut down.
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst) && !self.failed.load(Ordering::SeqCst)
    }

    /// True once an escaped panic killed the actor (distinct from a clean
    /// shutdown).
    pub fn has_failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }

    /// Stop the actor. Idempotent, any thread, never blocks: signals and
    /// returns. The process slot frees when the actor exits, which waits for
    /// a handler parked in a host call to return.
    pub fn shutdown(&self) {
        self.alive.store(false, Ordering::SeqCst);
        let _ = self.tx.send(Msg::Stop);
        self._ticker_stop.lock().unwrap().take();
    }

    /// The last published views. Never waits for a handler.
    pub fn views(&self) -> Arc<Views> {
        self.snapshot.lock().unwrap().clone()
    }
}

impl Drop for Driver {
    /// [`Driver::shutdown`]: signals, never joins.
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// The actor: build `State`, start up, then serve the channel until `Stop`.
#[allow(clippy::too_many_arguments)]
fn actor(
    rx: &std::sync::mpsc::Receiver<Msg>,
    host: Arc<dyn crate::Host>,
    opts: DriverOptions,
    poster: Poster,
    alive: Arc<AtomicBool>,
    snap: &Arc<Mutex<Arc<Views>>>,
    on_change: &OnChange,
    ticker_rx: std::sync::mpsc::Receiver<()>,
    wake_queued: &Arc<AtomicBool>,
    dirty: DirtyFields,
    host_busy: HostBusy,
    scan: ScanLink,
) {
    if opts.fail_boot {
        // Give a test time to subscribe before the failure.
        std::thread::sleep(Duration::from_millis(200));
        panic!("fail_boot test seam");
    }
    let mut st = boot_state(host, opts.boot);
    st.offline_default_node = opts.offline;
    st.poster = poster.clone();
    let mut ctx = Ctx {
        dirty,
        host_busy,
        toast_tick: opts.toast_tick.unwrap_or(TOAST_TICK),
        applied: 0,
        toast_seen: 0,
        toast_gen: Arc::new(AtomicU64::new(0)),
        poster,
        alive,
        scan_cancel: scan.cancel.clone(),
        scan_gen: scan.generation.clone(),
        gen_edit: Arc::new(AtomicU64::new(0)),
        gen_pass: Arc::new(AtomicU64::new(0)),
        fail_restore_read: opts.fail_restore_read,
        fail_boot_key_check: opts.fail_boot_key_check,
    };
    startup(&mut st, &ctx);
    // Diff the first publish against what clients could read until now (the
    // pre-boot seed), so a field that moves off the seed (Welcome busy going
    // false on an `APP_KEY` boot) is announced, and the first `on_change`'s
    // `old` is exactly that seed.
    let mut published = snap.lock().unwrap().clone();
    // The first publish creates no marks: no client has seen an earlier view,
    // so there is nothing to protect, and a client's first input to a section
    // it has not read yet must apply. (Marks are for what a handler writes
    // AFTER this.)
    let no_marks: DirtyFields = Arc::default();
    publish(&mut st, snap, &mut published, on_change, &ctx.alive, ctx.applied, &no_marks);
    spawn_ticker(&ctx, ticker_rx);
    for msg in rx {
        // A stopped app runs nothing more: queued actions and inputs behind a
        // parked host call are skipped, so the slot frees promptly.
        if !ctx.alive.load(Ordering::SeqCst) {
            break;
        }
        match msg {
            Msg::Stop => break,
            Msg::Call(f) => {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(&published, false))).is_err() {
                    eprintln!("cb: actor-call-panic (actor kept)");
                }
            }
            Msg::Action(a, stamp) => {
                // NavBack is decided HERE, on the actor: a host call entered
                // since the press was dispatched (or still open) means the
                // press belonged to a dialog; Slint drops those too.
                if matches!(a, Action::Ui(crate::UiAction::NavBack))
                    && (ctx.host_busy.entered() != stamp || ctx.host_busy.is_busy())
                {
                    continue;
                }
                step(&mut st, &mut ctx, snap, &mut published, on_change, Some(a))
            }
            Msg::Input(i, seq) => {
                ctx.applied = seq;
                let field = i.field();
                let current = i.current_in(&st.view);
                let was_dirty = ctx.dirty.lock().unwrap().contains_key(field);
                if was_dirty && current != i {
                    // A handler wrote this field and the UI has not read it
                    // since: the shell's value wins and the UI is told to
                    // re-read. (`stale` differs from `published` in exactly
                    // this field, so the diff names its section.)
                    let mut stale = (*published).clone();
                    i.apply(&mut stale);
                    let (old, new) = (Arc::new(stale), published.clone());
                    if ctx.alive.load(Ordering::SeqCst)
                        && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_change(&old, &new, ctx.applied))).is_err()
                    {
                        eprintln!("cb: on-change-panic (actor kept)");
                    }
                    continue;
                }
                if was_dirty {
                    ctx.dirty.lock().unwrap().remove(field); // converged
                }
                // Apply to the live view AND to the last published one, so
                // the diff sees no change in the field the UI just wrote (no
                // echo loop); the getters still see the new value.
                let mut seen = (*published).clone();
                i.clone().apply(&mut seen);
                i.apply(&mut st.view);
                published = Arc::new(seen);
                *snap.lock().unwrap() = published.clone();
                let v = published.clone();
                if ctx.alive.load(Ordering::SeqCst)
                    && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_change(&v, &v, ctx.applied))).is_err()
                {
                    eprintln!("cb: on-change-panic (actor kept)");
                }
                publish(&mut st, snap, &mut published, on_change, &ctx.alive, ctx.applied, &ctx.dirty);
            }
            Msg::Drain => {
                wake_queued.store(false, Ordering::SeqCst);
                step(&mut st, &mut ctx, snap, &mut published, on_change, None)
            }
        }
    }
    ctx.alive.store(false, Ordering::SeqCst);
}

/// Per-actor context the hand-wired actions need.
struct Ctx {
    dirty: DirtyFields,
    host_busy: HostBusy,
    toast_tick: Duration,
    /// Inputs the actor has processed (the sequence of the last `Msg::Input`).
    applied: u64,
    /// Last `toast_nonce` seen, to notice a new toast.
    toast_seen: i32,
    /// Generation of the running toast countdown; a new toast bumps it, which
    /// ends the previous countdown thread.
    toast_gen: Arc<AtomicU64>,
    poster: Poster,
    alive: Arc<AtomicBool>,
    scan_cancel: Arc<AtomicBool>,
    scan_gen: Arc<AtomicU64>,
    gen_edit: Arc<AtomicU64>,
    gen_pass: Arc<AtomicU64>,
    /// [`DriverOptions::fail_restore_read`].
    fail_restore_read: bool,
    /// [`DriverOptions::fail_boot_key_check`].
    fail_boot_key_check: bool,
}

impl Ctx {
    /// Run `job` on the actor after `delay`, unless the driver stopped.
    fn after(&self, delay: Duration, job: impl FnOnce(&mut State) + Send + 'static) {
        let poster = self.poster.clone();
        let alive = self.alive.clone();
        std::thread::spawn(move || {
            std::thread::sleep(delay);
            if alive.load(Ordering::SeqCst) {
                post(&poster, job);
            }
        });
    }

    /// Run `work` on a fresh worker thread, then `apply` its result on the
    /// actor, unless the driver stopped meanwhile.
    fn off_thread<T: Send + 'static>(
        &self,
        delay: Duration,
        work: impl FnOnce() -> T + Send + 'static,
        apply: impl FnOnce(&mut State, T) + Send + 'static,
    ) {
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
        let poster = self.poster.clone();
        let alive = self.alive.clone();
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

    /// Restartable single-shot: only the LAST call within `COMPOSE_DEBOUNCE`
    /// refreshes compose (a true debounce, like `Timer::start`).
    fn debounce_refresh(&self, gen: &Arc<AtomicU64>, from: &'static str) {
        let mine = gen.fetch_add(1, Ordering::SeqCst) + 1;
        let gen = gen.clone();
        let poster = self.poster.clone();
        let alive = self.alive.clone();
        std::thread::spawn(move || {
            std::thread::sleep(COMPOSE_DEBOUNCE);
            if alive.load(Ordering::SeqCst) && gen.load(Ordering::SeqCst) == mine {
                post(&poster, move |s| s.refresh_compose_from(from));
            }
        });
    }
}

/// The Home auto-refresh timer (the Slint `auto_refresh` Timer): every
/// minute, refresh asynchronously when Home is showing and a key is loaded.
fn spawn_ticker(ctx: &Ctx, stop: std::sync::mpsc::Receiver<()>) {
    let poster = ctx.poster.clone();
    let alive = ctx.alive.clone();
    std::thread::spawn(move || loop {
        match stop.recv_timeout(AUTO_REFRESH_PERIOD) {
            Err(RecvTimeoutError::Timeout) => {
                if !alive.load(Ordering::SeqCst) {
                    break;
                }
                post(&poster, |s| {
                    if s.view.ui.screen == Route::Home && s.identity().is_some() {
                        // Async only: a blocking chain call on a timer is what
                        // the iOS scene-update watchdog killed builds 3-9 for.
                        println!("cb: auto-refresh");
                        s.refresh_async();
                    }
                });
            }
            _ => break,
        }
    });
}

/// One actor step: apply `action` (or drain the worker queue), perform the
/// effects it queued, publish.
fn step(
    st: &mut State,
    ctx: &mut Ctx,
    snap: &Arc<Mutex<Arc<Views>>>,
    published: &mut Arc<Views>,
    on_change: &OnChange,
    action: Option<Action>,
) {
    let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        match action {
            Some(a) => st.dispatch_action(a, ctx),
            None => st.drain_pending_isolated(&mut |_| {}, &mut |_| {}),
        }
    }));
    if run.is_err() {
        // A handler bug must not leave a live UI over a dead actor.
        eprintln!("cb: handler-panic (state kept)");
    }
    // The view the handler produced is visible BEFORE its effects run, like a
    // deferred event-loop invoke.
    arm_toast(st, ctx);
    publish(st, snap, published, on_change, &ctx.alive, ctx.applied, &ctx.dirty);
    let mut n = 0;
    while !st.effects.is_empty() && n < MAX_EFFECT_STEPS {
        n += 1;
        for effect in std::mem::take(&mut st.effects) {
            if !ctx.alive.load(Ordering::SeqCst) {
                st.effects.clear();
                return;
            }
            match effect {
                Effect::Invoke(a) => {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.dispatch_action(a, ctx)));
                    if r.is_err() {
                        eprintln!("cb: handler-panic (state kept)");
                    }
                }
            }
        }
        arm_toast(st, ctx);
        publish(st, snap, published, on_change, &ctx.alive, ctx.applied, &ctx.dirty);
    }
}

/// Reproduce `ui/app.slint`'s toast timer. A handler that showed a toast
/// bumped `toast_nonce`; restart the countdown (`toast_ticks = 6`, the
/// `changed toast-nonce` handler in globals.slint) and run one tick job per
/// [`TOAST_TICK`] through the epoch-tagged queue. The fields stay
/// shell-written: no `ViewInput`.
fn arm_toast(st: &mut State, ctx: &mut Ctx) {
    let nonce = st.view.ui.toast_nonce;
    if nonce == ctx.toast_seen || !ctx.alive.load(Ordering::SeqCst) {
        return;
    }
    ctx.toast_seen = nonce;
    st.view.ui.toast_ticks = TOAST_TICKS;
    let mine = ctx.toast_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let gen = ctx.toast_gen.clone();
    let poster = ctx.poster.clone();
    let alive = ctx.alive.clone();
    let tick = ctx.toast_tick;
    std::thread::spawn(move || {
        for _ in 0..TOAST_TICKS {
            std::thread::sleep(tick);
            if !alive.load(Ordering::SeqCst) || gen.load(Ordering::SeqCst) != mine {
                return;
            }
            let g = gen.clone();
            post(&poster, move |s| {
                // A newer toast restarted the countdown after this tick was
                // queued: it is stale.
                if g.load(Ordering::SeqCst) != mine || !s.view.ui.toast_open {
                    return;
                }
                s.view.ui.toast_ticks -= 1;
                if s.view.ui.toast_ticks <= 0 {
                    s.view.ui.toast_open = false;
                }
            });
        }
    });
}

/// Publish `st.view` when it differs from the last snapshot, then notify.
/// The snapshot lock is released before `on_change` runs.
fn publish(
    st: &mut State,
    snap: &Arc<Mutex<Arc<Views>>>,
    published: &mut Arc<Views>,
    on_change: &OnChange,
    alive: &AtomicBool,
    applied: u64,
    dirty: &DirtyFields,
) {
    // A stopped app says nothing more, even a handler that was parked in a
    // host call when it was shut down.
    if !alive.load(Ordering::SeqCst) {
        return;
    }
    // What must not outlive a screen (note text, QR zoom) is settled here,
    // so every path that publishes (actions, effects, inputs, posts) is covered.
    st.settle_screens();
    // The Welcome answer counter rides the snapshot only (a refused create
    // changes nothing else in the view, and must still be an answer).
    st.view.onboarding.welcome_answers = st.welcome_answers;
    if st.view == **published {
        return;
    }
    // Note the UI-written fields the shell changed, BEFORE the new views are
    // stored and announced: a client that reads the section synchronously
    // inside `on_change` then acks them (its read holds the new value), and
    // one that reads an older snapshot meanwhile acks nothing (an ack clears
    // a mark only when the snapshot it returns contains the written value).
    // `published` already carries every input the UI itself wrote, so the
    // diff against it is exactly the shell's writes since the last publish.
    {
        let was = ViewInput::snapshot(published);
        let now = ViewInput::snapshot(&st.view);
        let mut dirty = dirty.lock().unwrap();
        for (b, a) in was.iter().zip(now.into_iter()) {
            if *b != a {
                dirty.insert(a.field(), a);
            }
        }
    }
    let new = Arc::new(st.view.clone());
    let old = std::mem::replace(published, new.clone());
    *snap.lock().unwrap() = new.clone();
    // A throwing listener must not kill the actor.
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_change(&old, &new, applied))).is_err() {
        eprintln!("cb: on-change-panic (actor kept)");
    }
}

/// What `run()` does between building the window and showing it, minus the
/// toolkit parts, with every keychain call moved off the caller's thread
/// (and off the actor: each is a short-lived worker that posts its result).
fn startup(st: &mut State, ctx: &Ctx) {
    st.view.ui.apple_platform = cfg!(target_vendor = "apple");
    st.view.ui.desktop_platform = cfg!(target_os = "macos");
    st.view.ui.biometric_name = if cfg!(target_os = "ios") {
        "Face ID"
    } else if cfg!(target_os = "android") {
        "biometrics"
    } else {
        "Touch ID"
    }
    .into();
    quantum_level_captions(&mut st.view);

    // Boot identity: APP_KEY (test hooks only) activates in place; anything
    // else is a keychain call and runs on a worker.
    if let Some(m) = app_key_env() {
        match st.activate(&m, false) {
            Ok(()) => {
                let index = st.nb_index;
                st.ensure_notebook(index);
                st.update_home();
                st.update_notebook_list();
                st.view.ui.screen = Route::Notebooks;
                ctx.after(BOOT_SYNC_DELAY, |s| {
                    s.refresh_async();
                    s.spending_refresh_async();
                });
            }
            Err(e) => st.view.ui.status = format!("stored key failed: {e}").into(),
        }
    } else if st.auto_unlock {
        println!("cb: boot auto-unlock=1");
        // Until the result arrives the saved wallet it unlocks counts as
        // present, so a create in that window asks first (no probe: the
        // launch path makes no extra keychain call).
        st.begin_boot_saved_key_check();
        // Opted in: unlock after the first frame, off every UI-facing thread.
        // A panicked unlock still ends the boot check, failing closed: it
        // answers as a keychain error, which keeps the saved wallet counted as
        // present (the create guard asks) and the door up for a retry.
        let fail = ctx.fail_boot_key_check;
        ctx.off_thread_answered(
            BOOT_DEFERRED_DELAY,
            move || {
                if fail {
                    panic!("fail_boot_key_check test seam");
                }
                keychain::load_secret_protected(KEYCHAIN_ACCOUNT, "unlock your Graffito identity")
            },
            |s, r| s.apply_unlock_result(r.unwrap_or_else(|WorkerFailed| Err(KEYCHAIN_WORKER_FAILED.to_string()))),
        );
    } else {
        println!("cb: boot auto-unlock=0");
        // Not opted in: only learn whether to offer "Restore saved key". Until
        // the probe answers, a create asks first (the saved wallet may be
        // there; no extra keychain call).
        st.begin_boot_saved_key_check();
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

    // iCloud state, stamped once the worker has asked the keychain.
    ctx.off_thread(
        Duration::ZERO,
        || (keychain::is_synced(KEYCHAIN_ACCOUNT), keychain::icloud_available()),
        |s, (synced, avail)| {
            s.icloud_backup = if s.has_material() { synced } else { avail };
            s.view.ui.icloud_backup = s.icloud_backup;
            s.view.ui.icloud_enabled = avail;
        },
    );

    // First-run disclaimer gate.
    st.view.terms.disclaimer_body = DISCLAIMER.into();
    st.enter_first_run_terms();

    watch_icloud(&ctx.poster);

    // Native front ends have no splash cover; the Slint app reveals after the
    // same delay as a fallback.
    ctx.after(BOOT_DEFERRED_DELAY, |s| s.view.modals.ready = true);
}

/// Pinned level-picker captions for the quantum-keys screen (see `run()`).
fn quantum_level_captions(v: &mut Views) {
    use app_core::notes_core::pq::MlKemAlg;
    use app_core::passphrase::MlKemLevel;
    let base = MlKemAlg::MlKem768.ct_len() + 1;
    let card = |level: MlKemLevel, alg: MlKemAlg| -> String {
        let bytes = alg.ct_len() + 1;
        let ratio = bytes as f64 / base as f64;
        let rel = if (ratio - 1.0).abs() < 0.01 { "the baseline".to_string() } else { format!("{ratio:.2}× the 768 size") };
        format!("{} On-chain: +{bytes} bytes in every note sealed to this key ({rel}).", level.describe())
    };
    v.quantum_keys.pq_desc_512 = card(MlKemLevel::MlKem512, MlKemAlg::MlKem512);
    v.quantum_keys.pq_desc_768 = card(MlKemLevel::MlKem768, MlKemAlg::MlKem768);
    v.quantum_keys.pq_desc_1024 = card(MlKemLevel::MlKem1024, MlKemAlg::MlKem1024);
}

impl State {
    /// Route one [`Action`] to its handler, with the same hand-wired
    /// exceptions the Slint `run()` makes (see the header of `dispatch.rs`).
    /// Camera scans: a `*Scan` action opens the overlay (hint, purpose, a
    /// fresh generation); the native layer's `ScanSession` then decodes the
    /// frames and posts the routed result back (`graffito_shell::scan`).
    /// `ImportScan` is one of them: the key arrives in the import field the
    /// way a paste does, as a `Secret`.
    fn dispatch_action(&mut self, a: Action, ctx: &Ctx) {
        use crate::{ComposeAction, OnboardingAction, UiAction};
        match a {
            Action::Ui(UiAction::NavBack) => {
                let _ = self.nav_back(&ctx.scan_cancel, &mut |_| {});
            }
            Action::Change(crate::ChangeAction::ChangeScan)
            | Action::FundingWalletScreen(crate::FundingWalletScreenAction::FundingScan)
            | Action::Contacts(crate::ContactsAction::ContactScan)
            | Action::ImportSignedPsbt(crate::ImportSignedPsbtAction::PsbtImportScan)
            | Action::ImportKey(crate::ImportKeyAction::ImportScan) => {
                // A new scan: stale sessions see the generation move.
                ctx.scan_gen.fetch_add(1, Ordering::SeqCst);
                ctx.scan_cancel.store(false, Ordering::SeqCst);
                match a {
                    Action::Change(x) => self.dispatch_change(x),
                    Action::FundingWalletScreen(x) => self.dispatch_funding_wallet_screen(x),
                    Action::Contacts(x) => self.dispatch_contacts(x),
                    Action::ImportSignedPsbt(x) => self.dispatch_import_signed_psbt(x),
                    Action::ImportKey(x) => self.dispatch_import_key(x),
                    _ => {}
                }
            }
            Action::Ui(UiAction::CancelScan) => {
                self.view.modals.scan_purpose = None;
                ctx.scan_cancel.store(true, Ordering::Relaxed);
                self.view.ui.scanning = false;
            }
            Action::Ui(UiAction::ComposeChanged) => {
                self.on_compose_changed();
                ctx.debounce_refresh(&ctx.gen_edit, "edit");
            }
            // Slint's default handler in ui/globals.slint (`sync-busy-toast`);
            // the shared dispatch leaves it a no-op there, so only the driver
            // shows it.
            Action::Ui(UiAction::SyncBusyToast) => show_toast(&mut self.view, "Syncing with the network…"),
            Action::Ui(UiAction::SecureScreenChanged(on)) => self.host.set_secure_screen(on),
            Action::Ui(UiAction::ApplyPending) => self.drain_pending_isolated(&mut |_| {}, &mut |_| {}),
            Action::Ui(u) => self.dispatch_ui(u),
            Action::Compose(ComposeAction::PqPassphraseChanged(t)) => {
                self.dispatch_compose(ComposeAction::PqPassphraseChanged(t));
                ctx.debounce_refresh(&ctx.gen_pass, "passphrase");
            }
            Action::Onboarding(OnboardingAction::RestoreSavedKey) => {
                println!("cb: restore-saved-key");
                // Welcome's gate: refused while Welcome is busy (a second tap)
                // or off Welcome, and then NO keychain read
                // starts. Accepted, it sets `welcome_busy` and clears the
                // status, so the status the answer shows belongs to this
                // restore (see native-ui-contracts.d).
                if !self.begin_restore_saved_key() {
                    return;
                }
                // The gated read waits on a person: a worker, never the actor.
                // A panicked read still answers (as a keychain error) and
                // ends Welcome busy, or Welcome would stay greyed out.
                let fail = ctx.fail_restore_read;
                ctx.off_thread_answered(
                    Duration::ZERO,
                    move || {
                        if fail {
                            panic!("fail_restore_read test seam");
                        }
                        keychain::load_secret_gated(KEYCHAIN_ACCOUNT, "unlock your Graffito identity")
                    },
                    |st, r| st.finish_restore(r.unwrap_or_else(|WorkerFailed| Err(KEYCHAIN_WORKER_FAILED.to_string()))),
                );
            }
            Action::Modals(a) => self.dispatch_modals(a),
            Action::Terms(a) => self.dispatch_terms(a),
            Action::Settings(a) => self.dispatch_settings(a),
            Action::BackupWords(a) => self.dispatch_backup_words(a),
            Action::ImportKey(a) => self.dispatch_import_key(a),
            Action::Quiz(a) => self.dispatch_quiz(a),
            Action::Home(a) => self.dispatch_home(a),
            Action::Note(a) => self.dispatch_note(a),
            Action::Compose(a) => self.dispatch_compose(a),
            Action::Change(a) => self.dispatch_change(a),
            Action::PayFrom(a) => self.dispatch_pay_from(a),
            Action::Sweep(a) => self.dispatch_sweep(a),
            Action::FundingWalletScreen(a) => self.dispatch_funding_wallet_screen(a),
            Action::ExportPsbt(a) => self.dispatch_export_psbt(a),
            Action::Confirm(a) => self.dispatch_confirm(a),
            Action::Coins(a) => self.dispatch_coins(a),
            Action::AccountPicker(a) => self.dispatch_account_picker(a),
            Action::PrivateKeys(a) => self.dispatch_private_keys(a),
            Action::QuantumKeys(a) => self.dispatch_quantum_keys(a),
            Action::Activity(a) => self.dispatch_activity(a),
            Action::Onboarding(a) => self.dispatch_onboarding(a),
            Action::Dice(a) => self.dispatch_dice(a),
            Action::EntropySource(a) => self.dispatch_entropy_source(a),
            Action::Contacts(a) => self.dispatch_contacts(a),
            Action::FundingWallets(a) => self.dispatch_funding_wallets(a),
            Action::ImportSignedPsbt(a) => self.dispatch_import_signed_psbt(a),
            Action::Notebooks(a) => self.dispatch_notebooks(a),
        }
    }
}

#[cfg(test)]
mod pre_boot_views_tests {
    use super::*;

    /// Welcome is busy before boot publishes, and nothing else moves off the
    /// defaults.
    #[test]
    fn pre_boot_views_are_the_defaults_with_welcome_busy() {
        let mut v = pre_boot_views();
        assert!(v.onboarding.welcome_busy, "Welcome must read busy before boot publishes");
        assert!(!v.onboarding.create_guard_pending);
        v.onboarding.welcome_busy = false;
        assert!(v == Views::default(), "only welcome_busy differs from the defaults");
    }
}

#[cfg(test)]
mod off_thread_answered_tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// A `Ctx` whose poster counts its wakes (one per posted job), on an
    /// epoch no `State` has, so a posted job never runs anywhere.
    fn ctx(alive: bool, wakes: &Arc<AtomicUsize>) -> Ctx {
        let w = wakes.clone();
        Ctx {
            dirty: Arc::default(),
            host_busy: HostBusy::default(),
            toast_tick: TOAST_TICK,
            applied: 0,
            toast_seen: 0,
            toast_gen: Arc::new(AtomicU64::new(0)),
            poster: Poster::with_epoch(Arc::new(move || {
                w.fetch_add(1, Ordering::SeqCst);
            }), u64::MAX - 11),
            alive: Arc::new(AtomicBool::new(alive)),
            scan_cancel: Arc::new(AtomicBool::new(false)),
            scan_gen: Arc::new(AtomicU64::new(0)),
            gen_edit: Arc::new(AtomicU64::new(0)),
            gen_pass: Arc::new(AtomicU64::new(0)),
            fail_restore_read: false,
            fail_boot_key_check: false,
        }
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
