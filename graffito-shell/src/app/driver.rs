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
//! refuses a second). Worker threads a dropped driver started may still post
//! afterwards; their jobs are discarded the next time a driver starts.

use crate::app::boot::{boot_state, BootOptions};
use crate::app::*;
use crate::{Action, Effect, Views};
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::thread::JoinHandle;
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
/// after a step that changed the views.
pub type OnChange = Arc<dyn Fn(&Views, &Views) + Send + Sync>;

/// What a front end can set when starting a driver.
#[derive(Clone, Debug, Default)]
pub struct DriverOptions {
    pub boot: BootOptions,
    /// Withhold the network default node (`State::offline_default_node`), so
    /// a test can never queue a scan against a public node.
    pub offline: bool,
}

enum Msg {
    Action(Action),
    Drain,
    Stop,
}

static LIVE: AtomicBool = AtomicBool::new(false);

/// Frees the process-wide slot when the actor thread ends, panic included.
struct LiveGuard;
impl Drop for LiveGuard {
    fn drop(&mut self) {
        let _ = take_all();
        LIVE.store(false, Ordering::SeqCst);
    }
}

/// Handle to the actor. Dropping it stops the actor (see [`Drop`]).
pub struct Driver {
    tx: Sender<Msg>,
    snapshot: Arc<Mutex<Arc<Views>>>,
    alive: Arc<AtomicBool>,
    join: Mutex<Option<JoinHandle<()>>>,
    actor: std::thread::ThreadId,
    /// Dropping this wakes the auto-refresh ticker so it exits.
    _ticker_stop: Sender<()>,
}

impl Driver {
    /// Start the actor. Returns at once: boot (config, contacts, `State`
    /// construction) and every keychain / network step run on the actor or
    /// its worker threads, never on the caller's. Views read before boot
    /// finishes are the defaults; `on_change` fires when boot publishes.
    pub fn start(host: Arc<dyn crate::Host>, opts: DriverOptions, on_change: OnChange) -> Result<Driver, DriverError> {
        if LIVE.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_err() {
            return Err(DriverError::AlreadyRunning);
        }
        // A previous driver's late workers may have queued jobs for a State
        // that no longer exists.
        let _ = take_all();
        let (tx, rx) = channel::<Msg>();
        let (ticker_stop, ticker_rx) = channel::<()>();
        let snapshot = Arc::new(Mutex::new(Arc::new(Views::default())));
        let alive = Arc::new(AtomicBool::new(true));
        let wake_queued = Arc::new(AtomicBool::new(false));

        let wake_tx = Mutex::new(tx.clone());
        let wake_flag = wake_queued.clone();
        let poster = Poster::new(Arc::new(move || {
            if !wake_flag.swap(true, Ordering::SeqCst) {
                let _ = wake_tx.lock().unwrap().send(Msg::Drain);
            }
        }));

        let snap = snapshot.clone();
        let alive_a = alive.clone();
        let join = std::thread::Builder::new()
            .name("graffito-shell".into())
            .spawn(move || {
                let _live = LiveGuard;
                let mut st = boot_state(host, opts.boot);
                st.offline_default_node = opts.offline;
                st.poster = poster.clone();
                let mut ctx = Ctx {
                    poster,
                    alive: alive_a,
                    scan_cancel: Arc::new(AtomicBool::new(false)),
                    gen_edit: Arc::new(AtomicU64::new(0)),
                    gen_pass: Arc::new(AtomicU64::new(0)),
                };
                startup(&mut st, &ctx);
                let mut published = Arc::new(Views::default());
                publish(&mut st, &snap, &mut published, &on_change);
                // The ticker needs the poster; start it with the others.
                spawn_ticker(&ctx, ticker_rx);
                for msg in rx {
                    match msg {
                        Msg::Stop => break,
                        Msg::Action(a) => step(&mut st, &mut ctx, &snap, &mut published, &on_change, Some(a)),
                        Msg::Drain => {
                            wake_queued.store(false, Ordering::SeqCst);
                            step(&mut st, &mut ctx, &snap, &mut published, &on_change, None)
                        }
                    }
                }
                ctx.alive.store(false, Ordering::SeqCst);
                // `_live` frees the process-wide slot after `st` is gone
                // (locals drop in reverse order).
            })
            .expect("spawn graffito-shell");
        let actor = join.thread().id();
        Ok(Driver { tx, snapshot, alive, join: Mutex::new(Some(join)), actor, _ticker_stop: ticker_stop })
    }

    /// Queue `action`; returns at once. Safe from any thread.
    pub fn dispatch(&self, action: Action) {
        let _ = self.tx.send(Msg::Action(action));
    }

    /// The last published views. Never waits for a handler.
    pub fn views(&self) -> Arc<Views> {
        self.snapshot.lock().unwrap().clone()
    }
}

impl Drop for Driver {
    /// Stops the actor and waits for it, so the process slot is free for the
    /// next driver when this returns. Waits for the handler in progress, if
    /// any: do not drop a driver on a thread a parked host call needs. When
    /// the last reference goes away ON the actor thread (a listener holding
    /// the app), it only signals: joining itself would deadlock.
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        let _ = self.tx.send(Msg::Stop);
        if let Some(j) = self.join.lock().unwrap().take() {
            if std::thread::current().id() != self.actor {
                let _ = j.join();
            }
        }
    }
}

/// Per-actor context the hand-wired actions need.
struct Ctx {
    poster: Poster,
    alive: Arc<AtomicBool>,
    scan_cancel: Arc<AtomicBool>,
    gen_edit: Arc<AtomicU64>,
    gen_pass: Arc<AtomicU64>,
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
            let r = work();
            if alive.load(Ordering::SeqCst) {
                post(&poster, move |s| apply(s, r));
            }
        });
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
            None => st.drain_pending(&mut |_| {}, &mut |_| {}),
        }
    }));
    if run.is_err() {
        // A handler bug must not leave a live UI over a dead actor.
        eprintln!("cb: handler-panic (state kept)");
    }
    // The view the handler produced is visible BEFORE its effects run, like a
    // deferred event-loop invoke.
    publish(st, snap, published, on_change);
    let mut n = 0;
    while !st.effects.is_empty() && n < MAX_EFFECT_STEPS {
        n += 1;
        for effect in std::mem::take(&mut st.effects) {
            match effect {
                Effect::Invoke(a) => {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.dispatch_action(a, ctx)));
                    if r.is_err() {
                        eprintln!("cb: handler-panic (state kept)");
                    }
                }
            }
        }
        publish(st, snap, published, on_change);
    }
}

/// Publish `st.view` when it differs from the last snapshot, then notify.
/// The snapshot lock is released before `on_change` runs.
fn publish(st: &mut State, snap: &Arc<Mutex<Arc<Views>>>, published: &mut Arc<Views>, on_change: &OnChange) {
    if st.view == **published {
        return;
    }
    let new = Arc::new(st.view.clone());
    let old = std::mem::replace(published, new.clone());
    *snap.lock().unwrap() = new.clone();
    on_change(&old, &new);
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
        // Opted in: unlock after the first frame, off every UI-facing thread.
        ctx.off_thread(
            BOOT_DEFERRED_DELAY,
            || keychain::load_secret_protected(KEYCHAIN_ACCOUNT, "unlock your Graffito identity"),
            |s, r| s.apply_unlock_result(r),
        );
    } else {
        println!("cb: boot auto-unlock=0");
        // Not opted in: only learn whether to offer "Restore saved key".
        ctx.off_thread(
            BOOT_DEFERRED_DELAY,
            || {
                let found = keychain::identity_exists(KEYCHAIN_ACCOUNT);
                println!("cb: probe saved-key={}", u8::from(found));
                found
            },
            |s, found| s.view.onboarding.saved_key_present = found,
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
    if !st.terms_accepted {
        st.view.ui.terms_accept_mode = true;
        st.view.ui.screen = Route::Terms;
    }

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
    /// Camera scans are the native layer's job: it decodes frames itself and
    /// dispatches the result (`ImportChanged`, `PsbtLoaded`, ...), so the
    /// `*Scan` actions are no-ops here.
    fn dispatch_action(&mut self, a: Action, ctx: &Ctx) {
        use crate::{ComposeAction, OnboardingAction, UiAction};
        match a {
            Action::Ui(UiAction::NavBack) => {
                let _ = self.nav_back(&ctx.scan_cancel, &mut |_| {});
            }
            Action::Ui(UiAction::CancelScan) => {
                ctx.scan_cancel.store(true, Ordering::Relaxed);
                self.view.ui.scanning = false;
            }
            Action::Ui(UiAction::ComposeChanged) => {
                self.on_compose_changed();
                ctx.debounce_refresh(&ctx.gen_edit, "edit");
            }
            Action::Ui(UiAction::SecureScreenChanged(on)) => self.host.set_secure_screen(on),
            Action::Ui(UiAction::ApplyPending) => self.drain_pending(&mut |_| {}, &mut |_| {}),
            Action::Ui(u) => self.dispatch_ui(u),
            Action::Compose(ComposeAction::PqPassphraseChanged(t)) => {
                self.dispatch_compose(ComposeAction::PqPassphraseChanged(t));
                ctx.debounce_refresh(&ctx.gen_pass, "passphrase");
            }
            Action::Onboarding(OnboardingAction::RestoreSavedKey) => {
                println!("cb: restore-saved-key");
                // The gated read waits on a person: a worker, never the actor.
                ctx.off_thread(
                    Duration::ZERO,
                    || keychain::load_secret_gated(KEYCHAIN_ACCOUNT, "unlock your Graffito identity"),
                    |st, r| {
                        if let Some(m) = apply_restore_result(&mut st.view, r) {
                            st.activate_restored(m, true); // onboarding exit
                        }
                    },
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
