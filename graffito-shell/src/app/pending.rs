//! Async result-queue plumbing — moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md). U5 replaced the 17 former per-kind result
//! queues + 13 per-kind Slint callbacks + the hand-drains that applied
//! them with ONE generic trampoline: every worker thread now
//! boxes an `FnOnce(&mut State)` closure over its own single
//! result and hands it to [`post`], which pushes it onto [`QUEUE`] and
//! schedules the ONE `Ui::apply-pending` callback. [`State::apply_pending`]
//! drains the whole queue and runs every job in push (== completion)
//! order — true FIFO across every kind, not just within one.

use crate::app::*;

/// One deferred unit of work: apply an already-finished background result
/// (a scan, a broadcast, a probe, …) to live `State` on the UI thread.
/// Built on a worker thread (or, for the iCloud-contacts observer, any
/// thread) with everything it needs already captured/moved in — `Send`
/// because nothing it captures ever crosses threads un-`Send` (`State`
/// itself is only ever touched from the UI thread, as the `&mut State`
/// parameter [`State::apply_pending`] hands each job when it finally runs).
pub type Job = Box<dyn FnOnce(&mut State) + Send>;

/// The handle a handler hands to its worker threads so the finished result
/// can come back through [`post`]. Opaque to handlers: they only clone it
/// from `State::poster` and pass it to [`post`] / [`NetOpGuard::new`]. What
/// it does is the front end's business: a wake-up closure that schedules
/// [`State::apply_pending`] on the UI thread ("results are queued, apply
/// them now").
#[derive(Clone)]
pub struct Poster {
    pub wake: Arc<dyn Fn() + Send + Sync>,
    pub attached: bool,
    /// The driver epoch this poster belongs to. A job posted through it runs
    /// only against a `State` whose own poster has the same epoch, so a
    /// worker that outlives its app can never apply a result to the next
    /// one. The Slint app (one `State` per process) keeps [`SLINT_EPOCH`].
    pub epoch: u64,
}

/// The constant epoch of every poster that is not a native driver's.
pub const SLINT_EPOCH: u64 = 0;

impl Poster {
    /// A poster whose [`Poster::wake`] runs `wake` (from any thread).
    pub fn new(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Poster { wake, attached: true, epoch: SLINT_EPOCH }
    }

    /// [`Poster::new`] stamped with a driver's `epoch`.
    pub fn with_epoch(wake: Arc<dyn Fn() + Send + Sync>, epoch: u64) -> Self {
        Poster { wake, attached: true, epoch }
    }

    /// A handle that wakes nothing (state built before the front end
    /// exists, and tests that never run an event loop).
    pub fn detached() -> Self {
        Poster { wake: Arc::new(|| {}), attached: false, epoch: SLINT_EPOCH }
    }

    /// Ask the front end to run `apply_pending` on the UI thread.
    pub fn wake(&self) {
        (self.wake)()
    }

    /// True when the handle was built with a real wake-up.
    pub fn is_attached(&self) -> bool {
        self.attached
    }
}

/// The one shared FIFO queue every async worker posts a finished result
/// onto — see [`post`] / [`State::apply_pending`].
pub static QUEUE: std::sync::Mutex<Vec<Job>> = std::sync::Mutex::new(Vec::new());

/// Queue `job` to run against live `State` on the UI thread, and schedule
/// the shared `Ui::apply-pending` trampoline via the same `slint::Weak` +
/// `upgrade_in_event_loop` pattern every async worker already used before
/// U5 (one callback per kind) — now just the one callback for every kind.
/// Pushing to [`QUEUE`] happens synchronously, before scheduling the
/// invoke, so by the time the UI thread's callback runs, every job posted
/// so far (from this or any other worker) is already queued in arrival
/// order.
pub fn post(poster: &Poster, job: impl FnOnce(&mut State) + Send + 'static) {
    let epoch = poster.epoch;
    // A job from a dead epoch is dropped WITHOUT running: not even its
    // bookkeeping (scan-gate release, busy flags) may touch a newer State.
    let job = move |s: &mut State| {
        if s.poster.epoch == epoch {
            job(s)
        }
    };
    QUEUE.lock().expect("pending queue mutex").push(Box::new(job));
    poster.wake();
}

/// [`post`] for a worker that carries a wallet's keys or a transaction it
/// signed: the job is dropped when that wallet was reset meanwhile
/// (`State::forget_wallet`), whether or not another one is open by then.
pub struct WalletPoster {
    poster: Poster,
    gen: u64,
}

impl WalletPoster {
    pub fn post(&self, job: impl FnOnce(&mut State) + Send + 'static) {
        let gen = self.gen;
        post(&self.poster, move |st| {
            if st.wallet_gen == gen {
                job(st)
            } else {
                println!("cb: wallet-result stale-drop (reset)");
            }
        });
    }
}

/// The minimum relay rate (sat/vB) every fee path floors to — the single
/// source for "the node gave no estimate, so the least it will relay". Used
/// when a node answers with no/zero estimates (shown plainly, never gated)
/// and as the floor under every tier-derived rate.
pub const MIN_RELAY_SAT_VB: f64 = 1.0;

/// A fee fetch in flight for longer than this is presumed lost (worker hung
/// or its result never applied): the next request starts a fresh one and a
/// late result of the old generation is dropped as stale. Above the HTTP/RPC
/// timeouts so a merely slow node is not raced.
pub const FEES_FETCH_DEADLINE: std::time::Duration = std::time::Duration::from_secs(45);

/// Status shown when the node answered with no usable fee estimate.
pub const FEES_NO_ESTIMATE_STATUS: &str =
    "no fee estimate from your node — using the minimum 1 sat/vB";

/// "A [`NetOpGuard`] transition is waiting to be shown": a dirty flag, not a
/// value. The value itself is read from the authoritative [`NET_OPS`] counter
/// when [`State::apply_pending`] runs, so two worker threads storing in a
/// different order than their counter updates cannot leave the dot wrong.
/// Deliberately NOT a [`QUEUE`] job — the guard is dropped on worker threads
/// in every async path, and putting its transitions in the shared FIFO would
/// hand them to whichever `State` (or test drain) pops next.
pub static NET_BUSY_PENDING: AtomicBool = AtomicBool::new(false);

/// Mark the busy state dirty and schedule the shared `Ui::apply-pending`
/// trampoline (same `Weak` + `upgrade_in_event_loop` pattern as [`post`]).
pub fn set_net_busy(poster: &Poster, _busy: bool) {
    NET_BUSY_PENDING.store(true, Ordering::SeqCst);
    poster.wake();
}

/// Take every job currently queued, leaving [`QUEUE`] empty — called only
/// from [`State::apply_pending`], which runs the batch with the lock
/// already released (a job may itself post another job).
pub fn take_all() -> Vec<Job> {
    std::mem::take(&mut *QUEUE.lock().expect("pending queue mutex"))
}

/// True when there is something for [`State::apply_pending`] to do.
pub fn work_pending() -> bool {
    NET_BUSY_PENDING.load(Ordering::SeqCst) || !QUEUE.lock().expect("pending queue mutex").is_empty()
}

impl State {
/// A poster for work that belongs to the active wallet only.
pub fn wallet_poster(&self) -> WalletPoster {
    WalletPoster { poster: self.poster.clone(), gen: self.wallet_gen }
}

/// The ONE `Ui::apply-pending` trampoline target (U5): runs every job
/// queued by [`post`] since the last call, in FIFO arrival order. Takes
/// the whole batch under the lock via [`take_all`], then runs it with the
/// lock released — a job may itself post another job (e.g. re-arming a
/// scan), which must never deadlock against this same lock.
pub fn drain_pending(
    &mut self,
    before: &mut dyn FnMut(&mut State),
    after: &mut dyn FnMut(&mut State),
) {
    if NET_BUSY_PENDING.swap(false, Ordering::SeqCst) {
        before(self);
        self.view.ui.net_busy = NET_OPS.load(Ordering::SeqCst) > 0;
        after(self);
    }
    for job in take_all() {
        before(self);
        job(self);
        after(self);
    }
}

/// [`State::drain_pending`] for the native driver ONLY: each job runs under
/// `catch_unwind`, so one panicking job cannot discard the rest of a batch
/// that is already off the queue. The Slint app keeps the fail-stop
/// `drain_pending` above (a source-contract test pins that it has no
/// `catch_unwind`).
pub fn drain_pending_isolated(
    &mut self,
    before: &mut dyn FnMut(&mut State),
    after: &mut dyn FnMut(&mut State),
) {
    if NET_BUSY_PENDING.swap(false, Ordering::SeqCst) {
        before(self);
        self.view.ui.net_busy = NET_OPS.load(Ordering::SeqCst) > 0;
        after(self);
    }
    for job in take_all() {
        before(self);
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(self))).is_err() {
            println!("cb: pending-job-panic (batch continues)");
        }
        after(self);
    }
}
}

/// Process-global "how many logical network operations are in flight"
/// counter, driving the ambient `net-busy` dot beside a screen's title
/// (`NetDot` in app.slint). Every worker thread that touches
/// `ChainClient`/transport constructs a [`NetOpGuard`] as its first line —
/// it increments on creation and decrements on `Drop`, so every early
/// return/error path still clears it. Counts LOGICAL operations, not
/// individual HTTP requests (a single refresh/broadcast issues several —
/// per-request toggling would flicker as requests are paced/slower).
pub static NET_OPS: AtomicUsize = AtomicUsize::new(0);

/// RAII guard for one logical network operation — see [`NET_OPS`]. Push
/// the new busy state to the UI thread via the same `slint::Weak` +
/// `upgrade_in_event_loop` trampoline every async worker already uses;
/// logs `cb: net-ops n=<count>` ONLY on the
/// 0→1 and →0 transitions (counts only, matching the `cb:` log contract —
/// never per-request).
pub struct NetOpGuard {
    pub weak: Poster,
}

impl NetOpGuard {
    pub fn new(weak: Poster) -> Self {
        let prev = NET_OPS.fetch_add(1, Ordering::SeqCst);
        if prev == 0 {
            println!("cb: net-ops n=1");
            set_net_busy(&weak, true);
        }
        NetOpGuard { weak }
    }
}

impl Drop for NetOpGuard {
    fn drop(&mut self) {
        let prev = NET_OPS.fetch_sub(1, Ordering::SeqCst);
        if prev == 1 {
            println!("cb: net-ops n=0");
            set_net_busy(&self.weak, false);
        }
    }
}

/// The deferred network-operation queue's SCAN lane (design:
/// `../plans/PLAN-graffito-app.md` "Deferred: network operation queue" — the
/// scan-freshness gate counters and `spending_refresh_async`'s
/// coalescing early-return shipped as earlier slices; this is the general
/// scheduling mechanism behind them). `app_core::netq::Lane` is the pure
/// admit/complete state machine; this Mutex pairs it with the boxed job
/// closures for whatever is currently RUNNING or QUEUED (the pure Lane
/// only ever tracks keys/ids, never the work itself). `HashMap::new` isn't
/// `const`, hence `LazyLock` rather than a plain `Mutex::new(..)` static
/// like [`QUEUE`].
///
/// **Deliberate priority bypass**: ONLY the four scan-class spawn sites
/// migrated to this lane (`refresh_async`, `spending_refresh_async`,
/// `wallet_stores_refresh_async`, `maybe_start_discovery`'s worker).
/// EVERYTHING ELSE — all nine broadcast paths, act-retry/bump fetches,
/// the account-picker probe (`show_notebook_picker`), iCloud ops — stays
/// a plain `std::thread::spawn`: money movements and user-facing probes
/// must never wait behind a queued scan.
/// [`SCAN_LANE`]'s guarded state: the admission-rule lane plus the queued
/// jobs it has admitted but not yet run, keyed by their `JobId`.
pub type ScanLaneState = (app_core::netq::Lane, HashMap<app_core::netq::JobId, Box<dyn FnOnce() + Send>>);

pub static SCAN_LANE: std::sync::LazyLock<std::sync::Mutex<ScanLaneState>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new((app_core::netq::Lane::new(), HashMap::new())));

/// Submit a scan-class job to [`SCAN_LANE`] — the impure half of
/// `app_core::netq::Lane`'s pure admission rules. `key` identifies the
/// operation class + identity/network/account it scans (e.g.
/// `format!("nbscan/{address}")`); `job` is the SAME worker-thread body a
/// call site used to hand straight to `std::thread::spawn` (unchanged —
/// its `NetOpGuard`, result push, and `upgrade_in_event_loop` trampoline
/// all stay exactly as they were).
///
/// Returns `false` when the lane coalesced this submission (a job with
/// the same key was already queued) — the caller must then skip its own
/// gate-counter increment and status line, since no work was actually
/// scheduled; the `cb: netq coalesced …` line below is the only trace.
/// Returns `true` when the job either started running immediately or was
/// queued behind another already-running job for a different (or the
/// same, mid-scan) key.
pub fn scan_lane_submit(key: String, job: impl FnOnce() + Send + 'static) -> bool {
    let short = key[..24.min(key.len())].to_string();
    let mut guard = SCAN_LANE.lock().expect("scan lane mutex");
    let (lane, jobs) = &mut *guard;
    match lane.admit(&key) {
        app_core::netq::Admit::Coalesced => {
            println!("cb: netq coalesced key={short}");
            false
        }
        app_core::netq::Admit::Queued(id) => {
            jobs.insert(id, Box::new(job));
            println!("cb: netq queued key={short} depth={}", lane.depth());
            true
        }
        app_core::netq::Admit::Run(id) => {
            drop(guard);
            spawn_scan_lane_worker(id, key, Box::new(job));
            true
        }
    }
}

/// Drop every QUEUED scan job (the running one finishes normally). Called when
/// a driver starts and when it exits: a dead driver's queued key must not
/// coalesce, and so swallow, the next driver's submission.
pub fn scan_lane_clear_queued() {
    let mut guard = SCAN_LANE.lock().expect("scan lane mutex");
    let (lane, jobs) = &mut *guard;
    for id in lane.clear_queued() {
        jobs.remove(&id);
    }
}

/// The stack of the shell thread and of each worker that handles notes. Rust gives a thread 2 MiB
/// on every platform, and a note is sealed, signed and read again in one go.
pub const STACK: usize = 8 * 1024 * 1024;

/// A thread for a worker, with [`STACK`].
pub fn worker(name: &str) -> std::thread::Builder {
    std::thread::Builder::new().name(name.into()).stack_size(STACK)
}

/// Runs one already-admitted (`Admit::Run`) scan-class job on a fresh
/// worker thread, then drains [`SCAN_LANE`]'s queue behind it: on
/// completion it re-locks the lane, calls `Lane::complete`, and if that
/// promotes a queued job, takes its boxed closure out of the job map and
/// runs it next — looping until `complete` returns `None` (nothing left
/// queued). The lane lock is held only for the quick admit/complete/
/// lookup bookkeeping between jobs, never while a job itself runs.
///
/// Each job runs inside `catch_unwind` so a panicking scan logs
/// `cb: netq panic key=<trunc>` and the drain CONTINUES — a panicking
/// scan must not wedge the lane for every job queued behind it. Gate
/// counters are NOT repaired on a panic (a pre-existing risk this queue
/// doesn't change).
pub fn spawn_scan_lane_worker(id: app_core::netq::JobId, key: String, job: Box<dyn FnOnce() + Send>) {
    let lane = worker("scan-lane").spawn(move || {
        let mut id = id;
        let mut key = key;
        let mut job = job;
        loop {
            let short = key[..24.min(key.len())].to_string();
            if app_core::netq::run_catching(job) {
                println!("cb: netq panic key={short}");
            }
            let mut guard = SCAN_LANE.lock().expect("scan lane mutex");
            let (lane, jobs) = &mut *guard;
            let Some((next_id, next_key)) = lane.complete(id) else {
                break;
            };
            let Some(next_job) = jobs.remove(&next_id) else {
                break; // never observed: complete() only promotes a job this lane itself queued
            };
            drop(guard);
            id = next_id;
            key = next_key;
            job = next_job;
        }
    });
    drop(lane.expect("a thread for the scan lane")); // as `std::thread::spawn` does it
}

/// A finished fee/price fetch, waiting to be applied on the shell thread.
pub struct FeesResult {
    pub fees: Result<app_core::notes_core::bundle::FeeRates, String>,
    pub usd: Result<Option<f64>, String>,
}

/// One finished background scan, waiting to be applied on the UI thread.
/// `address` guards staleness: if the user switched notebooks while the
/// worker ran, the result is dropped (apply_bundle would refuse anyway —
/// this just keeps the failure silent and correct).
pub struct RefreshResult {
    pub address: String,
    /// `None` = the `/address/:a` stats pre-check short-circuited: nothing
    /// moved since the store's stamped fingerprint, so no bundle (or
    /// pending/dropped checks) was ever fetched — the apply half just
    /// stamps fresh fees and reports "up to date" (429 politeness,
    /// 2026-07-20).
    pub bundle: Option<Result<app_core::notes_core::bundle::SyncBundle, String>>,
    /// Fresh `/address/:a` stats to stamp into the store after a successful
    /// full apply — `None` when the pre-check endpoint failed or is
    /// unsupported (regtest server.py), which never blocks the scan itself.
    pub new_stats: Option<AddrStats>,
    /// (txid, confirmed?) for the pending sweep/consolidate records that
    /// existed at snapshot time — fetched on the worker so
    /// resolve_spend_statuses never blocks the UI thread.
    pub statuses: Vec<(String, Option<bool>)>,
    /// Task #14 (dropped-pending detection): every PENDING record's
    /// (notes AND sweep/consolidate) CURRENT-txid lookup result, gathered
    /// on the worker thread alongside `statuses` — see
    /// [`gather_dropped_checks`] / [`fetch_dropped_checks`].
    pub dropped_lookup: HashMap<String, TxLookupStatus>,
    /// Populated only for entries whose lookup came back `NotFound` —
    /// keyed by the record's first spent input (txid, vout).
    pub dropped_unspent: HashMap<(String, u32), bool>,
    /// U7 (`plans/PLAN-graffito-history-scaling.md`): the ONE `client`'s
    /// [`app_core::chain::Transport::request_count`] snapshotted at the end
    /// of the worker job — every request this scan made (stats precheck,
    /// tip, utxo, `scan_history` pages, and the pending-status/dropped
    /// lookups, since they all share this same transport instance per the
    /// "don't collapse `open_client`/`open_client_watched`" invariant).
    /// `1` on the stats-precheck short-circuit (`cb: refresh unchanged`) —
    /// the ONE `/address/:a` fingerprint request still counts — and `0`
    /// only on the `open_client_watched` failure path (no client was ever
    /// built, so no requests were made at all).
    pub paths: u32,
    /// How many `scan_history` pages this scan walked (`page_num` from
    /// `refresh_async`'s `on_page` closure) — `0` on both paths above.
    pub pages: u32,
}


/// Build a `ChainClient` against `base`, picking the Esplora or Bitcoin
/// Core RPC backend by URL scheme (`app_core::chain::AnyTransport`, the
/// backend seam of `../plans/PLAN-graffito-app-core-rpc.md`). `creds` is
/// resolved by the caller — via [`core_rpc_creds_for`] on the UI thread for
/// a synchronous call, or snapshotted onto a worker thread before it spawns
/// (same convention every other per-request State read already follows
/// here) — so this function itself never touches the Keychain or `State`.
/// Every `base` an Esplora identity stores is unchanged: `creds` is simply
/// unused by `AnyTransport::new` for a non-`bitcoind+` base. Returns `Err`
/// only for a malformed `bitcoind+` URL — callers surface it exactly like
/// any other chain error (never `unwrap`/`expect`).
pub fn open_client(
    base: &str,
    network: Network,
    creds: Option<(String, Zeroizing<String>)>,
) -> Result<ChainClient<AnyTransport>, app_core::Error> {
    let transport = AnyTransport::new(base, creds)?;
    if let AnyTransport::Electrum(t) = &transport {
        verify_electrum_chain(t, base, network)?;
    }
    Ok(ChainClient::new(transport, network))
}

/// An Electrum server indexing ANOTHER chain must never serve a scan
/// (plans/PLAN-graffito-electrum.md, found live 2026-09-06): a testnet4
/// address hashes to a scripthash the mainnet server simply has no history
/// for, so the wallet reads as empty AND the mainnet tip gets stamped into
/// every new transaction's locktime (non-final on testnet4 for years).
/// Core RPC has no such hazard — a wrong-network address is an RPC error
/// there. Verified ONCE per (base, network) per process via
/// `server.features.genesis_hash` (three small calls), then cached; a
/// transport failure during the check is surfaced as-is (retryable),
/// never cached as a verdict.
pub fn verify_electrum_chain(
    t: &app_core::chain::ElectrumTransport,
    base: &str,
    network: Network,
) -> Result<(), app_core::Error> {
    static VERIFIED: std::sync::Mutex<Option<std::collections::HashMap<(String, String), bool>>> =
        std::sync::Mutex::new(None);
    let key = (base.to_string(), network.as_str().to_string());
    if let Some(ok) = VERIFIED.lock().expect("electrum-verify mutex").get_or_insert_with(Default::default).get(&key) {
        return if *ok { Ok(()) } else { Err(wrong_chain_err(network)) };
    }
    let status = t.server_status()?;
    let ok = app_core::chain::network_matches_genesis(
        &status.genesis_hash,
        expected_genesis_hex(network),
    );
    VERIFIED.lock().expect("electrum-verify mutex").get_or_insert_with(Default::default).insert(key, ok);
    if ok { Ok(()) } else { Err(wrong_chain_err(network)) }
}

pub fn wrong_chain_err(network: Network) -> app_core::Error {
    app_core::Error::Http(format!(
        "Electrum server indexes a different chain — this identity is on {}",
        network.as_str()
    ))
}

/// [`open_client`] plus Bitcoin Core ranged-watch configuration (U7 —
/// `../plans/PLAN-graffito-app-core-rpc.md` §2.2's "ranged descriptor import"
/// finally gets a caller; previously `CoreRpcTransport::watch_descriptors`
/// had none anywhere in this crate, so the app always paid for one
/// genesis-rescan `importdescriptors` PER ADDRESS instead of one per
/// descriptor family). `descriptors` is `State.core_rpc_watch` — computed
/// ONCE per (identity, account, network) by `activate()`, cloned onto the
/// caller's stack (or into a worker-thread closure, same convention as
/// `base`/`network`/`creds`) BEFORE calling this, never re-derived here.
///
/// For an Esplora base this is byte-identical to `open_client` — the
/// `AnyTransport::Esplora` arm below never touches `descriptors` at all,
/// so the Esplora path (`HttpTransport`, pacing, 429 retry, error
/// classification) is untouched by construction, not merely by
/// convention. For a Bitcoin Core base with at least one descriptor
/// configured, this calls `CoreRpcTransport::watch_descriptors` on the
/// freshly-built transport before handing it back, so every subsequent
/// `/address/...` lookup through it prefers the ranged path
/// (`CoreRpcTransport::ranged_lookup_or_widen`) over the per-address
/// `addr()` fallback. A `watch_descriptors` failure (a flaky node, a
/// malformed descriptor) is logged and swallowed rather than failing the
/// whole operation: configuring the fast path is an optimization, and the
/// per-address fallback remains fully correct on its own — exactly the
/// same "additive, never a correctness requirement" relationship the U4
/// doc comments already describe.
///
/// NOT every `open_client` call site needs this — only ones that go on to
/// look up one of the identity's OWN addresses (`build_bundle`,
/// `scan_funding` against the identity's own spending source,
/// `address_probe`/`address_used`). Broadcast-only calls
/// (`client.broadcast`), `fetch_tx_io`/`fetch_tx_hex`/`fetch_tx_status`
/// (keyed by txid, not address), and `preflight`/`fee_rates`/`btc_usd`/
/// `tip_height` never touch `/address/...` at all (see `Transport for
/// CoreRpcTransport::get_text`), so configuring descriptors ahead of one
/// of those would be pure overhead — those call sites keep using
/// `open_client` directly. Third-party funding-wallet scans
/// (`State.funding_wallets`) are a DIFFERENT descriptor than this
/// identity's own and are out of scope here too — they keep using the
/// per-address fallback, unchanged.
pub fn open_client_watched(
    base: &str,
    network: Network,
    creds: Option<(String, Zeroizing<String>)>,
    descriptors: &[app_core::chain::WatchDescriptor],
) -> Result<ChainClient<AnyTransport>, app_core::Error> {
    let client = open_client(base, network, creds)?;
    if !descriptors.is_empty() {
        if let AnyTransport::Core(t) = &client.transport {
            if let Err(_e) = t.watch_descriptors(descriptors.to_vec()) {
                #[cfg(debug_assertions)]
                eprintln!("cb: core-rpc watch-descriptors err={_e}");
            }
        }
    }
    Ok(client)
}

/// Which ↻ tap kicked off a [`wallet_stores_refresh_async`] scan — drives
/// the final `cb: refresh-coins|refresh-notebooks notebooks=<n>` log label
/// and each tap's own post-scan UI work in
/// `apply_wallet_stores_refresh_result`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum WalletStoresPurpose {
    Coins,
    Notebooks,
}

/// One active notebook's bundle fetch, gathered on the worker thread —
/// part of a [`WalletStoresRefreshResult`].
pub struct NotebookBundleResult {
    pub index: u32,
    pub bundle: Result<app_core::notes_core::bundle::SyncBundle, String>,
}

/// A finished wallet-wide rescan (every ACTIVE notebook, kicked off by the
/// Coins screen's or notebook-list's ↻), waiting to be applied on the UI
/// thread — see `wallet_stores_refresh_async`/
/// `apply_wallet_stores_refresh_result`. Coarse staleness guard: (fp8,
/// network, account) — an identity/account switch mid-scan drops the whole
/// result, same pattern as [`SpendingRefreshResult`]. `current_address`
/// additionally guards just the snapshot-time-active notebook's slice: a
/// mere notebook switch within the SAME account (fp8/network/account
/// unchanged) must never apply a stale bundle onto whatever notebook is
/// live in `State.store` now.
pub struct WalletStoresRefreshResult {
    pub purpose: WalletStoresPurpose,
    pub fp8: String,
    pub network: Network,
    pub account: u32,
    pub current_index: Option<u32>,
    pub current_address: Option<String>,
    /// (txid, confirmed?)/dropped-check results for the snapshot-time
    /// active notebook only — same shape as [`RefreshResult`]'s fields,
    /// gathered so applying its slice matches `refresh()`/
    /// `apply_refresh_result` exactly.
    pub current_statuses: Vec<(String, Option<bool>)>,
    pub current_dropped_lookup: HashMap<String, TxLookupStatus>,
    pub current_dropped_unspent: HashMap<(String, u32), bool>,
    /// Every active notebook's bundle fetch, including the snapshot-time
    /// active one.
    pub results: Vec<NotebookBundleResult>,
    /// Taproot change-chain gap walk (unit 3, `../plans/PLAN-graffito-app-taproot-change.md`) —
    /// `scan_change_chain_watch` gap 1, account-level (folded into the SAME
    /// (fp8, network, account) staleness guard the notebook results use
    /// above, so no separate guard is needed on apply). `Err` on a
    /// transport/parse failure; empty `Ok` for watch/WIF/hex material
    /// (no change chain to walk) or when no material was cached this
    /// session.
    pub change: Result<Vec<ChangeCoin>, String>,
}


/// One finished notebook gap-discovery walk (worker thread), waiting to be
/// applied on the UI thread. The identity/network/account snapshot guards
/// staleness — switching identities mid-probe drops the result.
pub struct DiscoveryResult {
    pub fp8: String,
    pub network: Network,
    pub account: u32,
    pub found: Vec<u32>,
}


/// A finished rebroadcast raw-hex fetch (`on_act_retry`'s sub-case (b): a
/// chain-recovered/watch record with no locally cached hex) — waiting to
/// enter the universal confirm screen on the UI thread. Mirrors
/// `SpendingRefreshResult`'s staleness pattern, anchored on the identity
/// address (switching identity mid-fetch drops the result rather than
/// misapplying it).
pub struct RebroadcastFetchResult {
    pub ref_id: String,
    pub is_note: bool,
    pub identity_addr: String,
    pub result: Result<String, String>,
}


/// A finished Activity Rebroadcast (`on_act_retry`) broadcast POST, waiting
/// to be applied on the UI thread — clears `State.act_pending_ref` and
/// shows the toast (2026-07-16: rebroadcast used to give no feedback at
/// all, "like nothing happened", per Sal).
pub struct ActRetryResult {
    pub ref_id: String,
    pub result: Result<String, String>,
}


/// A finished Activity Speed-up (`on_act_bump_confirm`) broadcast POST. The
/// re-sign (bump_*_build at stage A, record_bumped_* + save at the
/// Broadcast tap) already ran synchronously and
/// saved the store BEFORE this — same "record already saved" shape as the
/// notebook compose path — so a broadcast failure here needs no navigation
/// (the bump dialog already closed onto the Activity screen); only status +
/// toast + a refresh.
pub struct ActBumpResult {
    pub ref_id: String,
    pub txid: String,
    pub fee: u64,
    pub new_rate: f64,
    pub result: Result<String, String>,
}


/// Non-`result` half of [`SweepBroadcastResult`] — built on the UI thread
/// before spawning (owns everything the apply side needs), moved into the
/// worker, then wrapped with the real broadcast result and pushed. `Clone`
/// so it can also ride in `PendingPayload::Sweep` (universal confirm
/// screen, funding-unification follow-up 2026-07-17).
#[derive(Clone)]
pub struct SweepSnapshot {
    /// The active notebook's address at spawn time — if it no longer
    /// matches on the apply side (identity/account/notebook switched
    /// mid-flight), the tx is already on-chain but its bookkeeping is
    /// dropped (logged `stale-drop`) rather than misapplied to the WRONG
    /// store; the next refresh's UTXO scan still reconciles balances.
    pub identity_addr: String,
    pub dest: String,
    pub dest_spk_hex: String,
    pub value: u64,
    pub fee: u64,
    pub vsize: u64,
    pub raw_hex: String,
    /// Per-notebook lock list: (notebook index, [(txid display-hex, vout)]).
    pub notebook_locks: Vec<(u32, Vec<(String, u32)>)>,
    pub all_inputs: Vec<app_core::store::TxInput>,
    /// Empty for a MIXED sweep (`TxRecord.mixed_inputs` — CHANGE 2): no
    /// per-input owner scheme covers both input kinds, so a mixed record
    /// can't be bumped either.
    pub input_indexes: Vec<u32>,
    pub mixed: bool,
    /// CHANGE 2: spending-wallet coins that rode as inputs — pruned from
    /// the runtime cache and re-scanned on success.
    pub spending_spent: Vec<(String, u32)>,
    /// Sweeping notebook funds INTO the spending wallet's next receive
    /// address (`on_spending_sweep_here`) — marked used on success.
    pub pending_spending_sweep_index: Option<u32>,
    pub notebooks_n: usize,
    /// Taproot CHANGE-chain coins (`m/86'/…/1/{index}`) that rode as
    /// inputs — pruned from `State.change_coins` on success (unit 6, see
    /// `../plans/PLAN-graffito-app-taproot-change.md`), same treatment as
    /// `spending_spent` above: the next wallet-stores refresh re-scans
    /// chain 1 and would otherwise re-offer an already-spent coin.
    pub change_spent: Vec<(String, u32)>,
}

pub struct SweepBroadcastResult {
    pub snap: SweepSnapshot,
    pub result: Result<String, String>,
}


/// Non-`result` half of a single-notebook consolidate broadcast (screen 16,
/// kind "consolidate") — same shape as [`SweepSnapshot`], one store instead
/// of many. `Clone` for `PendingPayload::Consolidate`.
#[derive(Clone)]
pub struct ConsolidateSnapshot {
    pub identity_addr: String,
    pub value: u64,
    pub fee: u64,
    pub vsize: u64,
    pub raw_hex: String,
    pub dest_spk_hex: String,
    pub inputs: Vec<app_core::store::TxInput>,
}

pub struct ConsolidateBroadcastResult {
    pub snap: ConsolidateSnapshot,
    pub result: Result<String, String>,
}


/// Non-`result` half of a wallet-consolidate broadcast (Settings/Coins →
/// "Consolidate wallet…", keyed non-watch path) — spans potentially several
/// SOURCE notebook stores plus a DESTINATION store, so its staleness anchor
/// is the identity/network/account triple (`fp8`), same guard shape as
/// [`SpendingRefreshResult`], not a single notebook address. `Clone` for
/// `PendingPayload::WConsol`.
#[derive(Clone)]
pub struct WConsolSnapshot {
    pub fp8: String,
    pub network: Network,
    pub account: u32,
    pub dest_index: u32,
    pub dest_spk_hex: String,
    pub value: u64,
    pub fee: u64,
    pub vsize: u64,
    pub raw_hex: String,
    /// (source notebook index, [(txid display-hex, vout)]) — mirrors
    /// `SweepSnapshot.notebook_locks`.
    pub source_locks: Vec<(u32, Vec<(String, u32)>)>,
    pub all_inputs: Vec<app_core::store::TxInput>,
    pub input_indexes: Vec<u32>,
    pub sources_n: usize,
}

pub struct WConsolBroadcastResult {
    pub snap: WConsolSnapshot,
    pub result: Result<String, String>,
}


/// Non-`result` half of a psbt-broadcast (screen 14 "Broadcast" — the
/// watch/external-sign flow's finalize+broadcast button, also used by
/// plain external-funding compose with no watch bookkeeping at all).
/// `finalize_extract` runs synchronously (local, fast) BEFORE spawning, so
/// `txid`/`raw`/`vsize` are already final — only the broadcast POST itself
/// is async. `identity_addr` is the staleness anchor; on a mismatch the
/// pending `watch_note`/`watch_spend` bookkeeping is dropped too (cleared,
/// not left to misapply against a switched-to identity next time).
pub struct PsbtBroadcastSnapshot {
    pub identity_addr: String,
    pub txid: String,
    pub raw: String,
    pub vsize: usize,
}

pub struct PsbtBroadcastResult {
    pub snap: PsbtBroadcastSnapshot,
    pub result: Result<String, String>,
}


/// Non-`result` half of a spending-wallet consolidate broadcast (CHANGE 3,
/// Coins screen spending segment "Consolidate spending coins…") — merges
/// EVERY spending coin into one, at the next fresh spending receive
/// address, signed in-app (no external wallet). Staleness anchor is the
/// identity/network/account triple, like [`WConsolSnapshot`] (the spending
/// section lives at the account level, not a single notebook). `Clone` for
/// `PendingPayload::SpendingConsolidate`.
#[derive(Clone)]
pub struct SpendingConsolidateSnapshot {
    pub fp8: String,
    pub network: Network,
    pub account: u32,
    /// The receive index consolidated INTO — marked used on success.
    pub dest_index: u32,
    pub dest_addr: String,
    pub dest_spk_hex: String,
    pub value: u64,
    pub fee: u64,
    pub vsize: u64,
    pub raw_hex: String,
    /// Every spending coin that rode as an input (outpoint + value) —
    /// pruned from the runtime cache on success.
    pub spent: Vec<(String, u32, u64)>,
}

pub struct SpendingConsolidateResult {
    pub snap: SpendingConsolidateSnapshot,
    pub result: Result<String, String>,
}


/// Notebook path (`on_compose_send`): `compose_and_record` already wrote the
/// note Pending + locked its inputs BEFORE broadcast was attempted (existing
/// invariant), so a broadcast failure is never a build/sign failure —
/// staying on compose would risk a double-compose. Land on Activity instead
/// (Rebroadcast is right there for the already-saved record).
pub struct NotebookComposeResult {
    pub note_id: String,
    pub fee: u64,
    pub vsize: usize,
    pub to: Option<String>,
    pub private: bool,
    /// `ComposedNote.pq_flags` — 0 for every ordinary note. Logged
    /// separately (`cb: pq-compose flags=<n>`) rather than appended to the
    /// `cb: compose` line itself, since that line's field order is a
    /// de-facto e2e grep contract (see the CLAUDE.md rule).
    pub pq_flags: u8,
    pub result: Result<String, String>,
}


/// Spending-wallet path (`on_spending_compose_send`): unlike the notebook
/// path, nothing is recorded until broadcast actually succeeds — a failure
/// leaves the draft exactly as it was, so staying on compose to retry is
/// safe (no double-compose risk, nothing was locked).
pub struct SpendingComposeResult {
    pub text: String,
    pub private: bool,
    pub to: Option<String>,
    /// Multi-recipient (2+ only) — see `PendingPayload::ComposeSpending.
    /// recipients`.
    pub recipients: Vec<String>,
    pub gift: u64,
    pub raw: String,
    pub txid: String,
    pub vsize: usize,
    pub built_fee: u64,
    pub built_change: u64,
    pub spent_outpoints: Vec<(String, u32)>,
    pub change_index: u32,
    pub change_raw: String,
    pub source: FundingSource,
    pub result: Result<String, String>,
}


/// Mixed-source path (`on_compose_send_mixed`): same "nothing recorded until
/// broadcast succeeds" shape as spending — a failure is safe to retry from
/// compose.
pub struct MixedComposeResult {
    pub text: String,
    pub private: bool,
    pub to: Option<String>,
    /// Multi-recipient (2+ only) — see `PendingPayload::ComposeSpending.
    /// recipients`.
    pub recipients: Vec<String>,
    pub gift: u64,
    pub raw: String,
    pub txid: String,
    pub vsize: usize,
    pub built_fee: u64,
    pub built_change: u64,
    pub change_default: app_core::mixed::ChangeDefault,
    pub notebook_spent: Vec<app_core::store::OutPointRef>,
    pub spent_spending: Vec<(String, u32)>,
    /// Taproot CHANGE-chain coins ridden as inputs (unit 5) — pruned from
    /// `State.change_coins` on success, same treatment as `spent_spending`.
    pub change_spent: Vec<(String, u32)>,
    pub payloads_len: usize,
    pub recipient_count: usize,
    pub change_index: u32,
    pub spending_source: Option<FundingSource>,
    pub result: Result<String, String>,
}


/// Finished used/new address probes for the create-notebook picker (worker
/// thread). Applied to the picker rows on the UI thread; the (account, pick
/// mode) snapshot guards staleness — switching account, screen or list drops it.
pub struct PickerProbeResult {
    pub account: u32,
    /// `account_pick_mode` of the list the probe was started for.
    pub mode: String,
    /// (receive index, pill "used"|"new", balance string) per probed row.
    pub rows: Vec<(u32, &'static str, String)>,
}


/// Finished Bitcoin Core preflight check (`plans/PLAN-graffito-app-core-rpc.md`
/// §2.2/§2.3/U4, surfaced §3/U6). `network`+`base` are the snapshot the
/// worker started against — `State::apply_node_health_result` drops a stale
/// result (network switched, or the node URL changed) rather than paint it
/// over a config the user has since moved on from.
pub struct NodeHealthResult {
    pub network: Network,
    pub base: String,
    pub text: String,
    pub caveat: String,
    pub warn: bool,
}


/// What started a scan of the spending wallet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpendingScanStart {
    /// The end of a refresh of the Wallet tab, on its own.
    AfterNotebooks,
    /// Anything else: the user, or a screen that needs the coins.
    Direct,
}

/// A request for a scan of the spending wallet that joined a running one, and
/// the wallet it was for: the running one may be another account's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinedSpendingScan {
    pub fp8: String,
    pub network: Network,
    pub account: u32,
    pub gap: u32,
    pub start: SpendingScanStart,
}

/// One finished spending-wallet scan (worker thread), waiting to be applied
/// on the UI thread. (fp8, network, account) guards staleness — switching
/// identity/network/account mid-scan drops the result, same pattern as
/// [`RefreshResult`]/[`DiscoveryResult`].
///
/// Network-efficiency merge (2026-07-23): ONE `scan_funding` call now
/// carries everything a separate `discover_spending` gap-walk USED to
/// report (which addresses have history — merged into `store.spending.used`
/// so the self-spk SET recognizes a spending-wallet-funded note as OWN on
/// the next rescan, via `FundingScan::used`/`next_receive_index`) alongside
/// the coins themselves (`FundingScan::utxos`, with values — what the
/// funded-note builder needs) and the next change index
/// (`next_change_index`) — see `ChainClient::scan_funding`'s doc comment.
/// This halves the automatic scan's request count outright, and the gap
/// dropping from 20 to 3 (see [`SPENDING_GAP_SHALLOW`]) cuts it further —
/// the tradeoff [`SPENDING_GAP_DEEP`]'s manual scan exists to cover.
pub struct SpendingRefreshResult {
    pub fp8: String,
    pub network: Network,
    pub account: u32,
    pub scan: Result<app_core::funding::FundingScan, String>,
}


/// Where a scan of the open notebook may stop; see `refresh_async`.
pub(in crate::app) fn scan_cursor(store: &Store) -> app_core::chain::ScanCursor {
    let mut known_confirmed: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut must_see: std::collections::HashSet<String> = std::collections::HashSet::new();
    for n in &store.notes {
        match n.status {
            NoteStatus::Confirmed => known_confirmed.extend(n.txids.iter().cloned()),
            NoteStatus::Pending => must_see.extend(n.txids.iter().cloned()),
            NoteStatus::Orphaned => {}
        }
    }
    for t in &store.txs {
        match t.status {
            NoteStatus::Confirmed => known_confirmed.extend(t.txids.iter().cloned()),
            NoteStatus::Pending => must_see.extend(t.txids.iter().cloned()),
            NoteStatus::Orphaned => {}
        }
    }
    // Their coins may be known already, which must not end the walk early.
    must_see.extend(store.sealed_arrivals.iter().cloned());
    for u in &store.utxos {
        if u.height.is_some() {
            known_confirmed.insert(u.txid.clone());
        }
    }
    app_core::chain::ScanCursor { known_confirmed, must_see, tip_height: store.tip_height as u32 }
}

impl State {
/// Push the scan-freshness gate to the UI: `wallet-scan-busy` is true while
/// ANY scan that feeds a money-flow's coin cache is in flight (notebook
/// refresh, spending-wallet scan, or the wallet-wide stores refresh). The
/// Sign buttons on compose and screen 16 read it — see the field docs on
/// `State.scan_gate`. Call after every counter/flag change.
pub fn update_scan_gate(&mut self) {
    let st = self;
    let busy = st.scan_gate.busy();
    if busy != st.view.ui.wallet_scan_busy {
        // Transition-only, like `cb: net-ops` — and a log contract: the UI
        // e2e suites wait for `busy=false` before tapping a money-flow
        // Sign (rapid ↻ retaps can queue several scans on a slow server;
        // the gate stays closed until EVERY one lands).
        println!("cb: scan-gate busy={busy}");
    }
    st.view.ui.wallet_scan_busy = busy;
}

/// Apply one (already network-fetched) bundle to a NON-active notebook's
/// store file on disk — the per-notebook body of a wallet-wide rescan for
/// every notebook except the one currently open (see
/// `wallet_stores_refresh_async`/`apply_wallet_stores_refresh_result`,
/// and the doc comment on the old synchronous `refresh_wallet_stores` this
/// replaced). `material` is parsed once by the caller for the whole batch.
/// Best-effort: any failure (realize/apply) is silently skipped, exactly
/// like the old loop's `continue`. `spending_window_spks` (spending-self-
/// notes fix, Unit A): the caller derives it ONCE per wallet-wide scan
/// (`spending_window_spks_for`) and threads it through unchanged — the
/// spending wallet is account-level (shared across every notebook), so one
/// derivation covers this whole batch; an empty slice is a strict no-op.
/// Without `material` (the seed is not in memory) what needs no key is applied
/// (`Store::apply_bundle_locked`). Returns how many new notes wait for the
/// key, or `None` when nothing was applied.
pub(in crate::app) fn apply_bundle_to_notebook_file(&self, material: Option<&app_core::identity::KeyMaterial>, notebook_spks: &[Vec<u8>], spending_window_spks: &[Vec<u8>], index: u32, bundle: &app_core::notes_core::bundle::SyncBundle) -> Option<usize> {
    let st = self;
    let ident = match material {
        Some(m) => Some(realize(m, st.network, st.account, index).ok()?),
        None => None,
    };
    let output_x = match &ident {
        Some(ident) => ident.output_x(),
        None => st.wallet_public()?.notebook(index).ok()?.output_x,
    };
    let mut store = st.notebook_store(index).unwrap_or_else(|| Store::new(&output_x, st.network));
    let applied = match ident.as_ref().map(|i| (i, i.full())) {
        None => store.apply_bundle_locked(bundle, &output_x, st.network, notebook_spks, spending_window_spks),
        Some((ident, Some(id))) => store.apply_bundle(
            bundle,
            id,
            st.network,
            notebook_spks,
            spending_window_spks,
            &mlkem_secrets_for(ident, st.keys.pq_imported.as_ref()),
        ),
        Some((_, None)) => store.apply_bundle_watch(
            bundle,
            &output_x,
            st.network,
            notebook_spks,
            spending_window_spks,
        ),
    };
    let sealed = applied.ok()?.sealed;
    if let Some((_, _, fp8)) = st.nb_addrs.iter().find(|(a, ..)| *a == index) {
        save_store_file(&*st.host, &store, &st.store_path_for(fp8));
    }
    Some(sealed)
}

/// Kick off a wallet-wide rescan — every ACTIVE notebook's bundle — for the
/// Coins screen's and notebook-list's ↻ (TODO(watchdog) fix, 2026-07-20:
/// these two used to call the old synchronous `refresh_wallet_stores` +
/// `refresh` directly on the UI thread, which could freeze the app on a
/// slow/hanging node — the same 0x8BADF00D class the auto-refresh timer
/// used to hit before it moved to `refresh_async`). Same shape as
/// `refresh_async`: snapshot everything the worker needs (base url, every
/// active notebook's address, the snapshot-time-active notebook's
/// pending-tx/dropped-check inputs), fetch every bundle on a worker
/// thread, and apply through [`WalletStoresRefreshResult`] + [`post`] — never touching the
/// UI thread with network I/O. A second tap while one is already in flight
/// is ignored (simpler than overlapping store-file writes) rather than
/// queued; see [`WalletStoresRefreshResult`]'s doc comment for the
/// staleness guards applied when the result lands.
///
/// Goes through the [`SCAN_LANE`] queue (2026-07-21) keyed
/// `wstores/<fp8>/<network>/<account>`, behind the existing
/// `scan_gate.wallet_stores_busy()` early-return above (kept as-is).
/// Gate-flag + status only set when [`scan_lane_submit`] returns `true`.
pub fn wallet_stores_refresh_async(&mut self, purpose: WalletStoresPurpose) {
    let st = self;
    let label = purpose.label();
    if st.scan_gate.wallet_stores_busy() {
        println!("cb: {label} busy");
        return;
    }
    if st.ident.is_none() || st.store.is_none() {
        return;
    }
    let Some(base) = st.base_url() else {
        st.view.ui.status = "no Bitcoin node for this network — set one in Settings".into();
        return;
    };
    let Some(fp8) = st.notebooks_fp8.clone() else { return };
    let network = st.network;
    let account = st.account;
    let current_index = st.ident.as_ref().map(|i| i.index);
    let current_address = st.ident.as_ref().map(|i| i.address.clone());
    // Every ACTIVE notebook's (index, address) — mirrors the old
    // `refresh_wallet_stores`'s `ix.active(account)` walk, plus a fallback
    // push for the active notebook in the unlikely case it's missing from
    // `nb_addrs` (never observed, but `refresh()` never depended on that
    // invariant either — cheap to guard here too).
    let mut all: Vec<(u32, String)> = st
        .notebooks
        .as_ref()
        .map(|ix| {
            ix.active(account)
                .filter_map(|m| {
                    st.nb_addrs.iter().find(|(a, ..)| *a == m.index).map(|(i, addr, _)| (*i, addr.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(idx) = current_index {
        if !all.iter().any(|(i, _)| *i == idx) {
            if let Some(addr) = &current_address {
                all.push((idx, addr.clone()));
            }
        }
    }
    let pending_txids: Vec<String> = st
        .store
        .as_ref()
        .unwrap()
        .txs
        .iter()
        .filter(|t| t.status == NoteStatus::Pending)
        .flat_map(|t| t.txids.iter().cloned())
        .collect();
    let dropped_checks = gather_dropped_checks(st.store.as_ref().unwrap());
    // Taproot change-chain scan (unit 3): the gap walk runs alongside the
    // notebook rescans instead of needing a separate kick, over the account's
    // public descriptor. `None` (a WIF or hex key) has nothing to walk.
    let change_source = st.wallet_public().and_then(|w| w.change_source()).cloned();
    let key = format!("wstores/{fp8}/{}/{account}", network.as_str());
    let creds = st.core_rpc_creds_for(&base, network);
    let core_watch = st.core_rpc_watch.clone();
    let weak = st.poster.clone();
    let job = move || {
        let _net_guard = NetOpGuard::new(weak.clone());
        let client = match open_client_watched(&base, network, creds, &core_watch) {
            Ok(c) => c,
            Err(e) => {
                // A malformed node URL fails the whole scan — every notebook's
                // bundle fetch reports the same error, matching an entirely
                // offline backend rather than inventing a new error path.
                let msg = e.to_string();
                let results: Vec<NotebookBundleResult> = all
                    .into_iter()
                    .map(|(index, _)| NotebookBundleResult { index, bundle: Err(msg.clone()) })
                    .collect();
                let current_statuses = pending_txids.iter().map(|t| (t.clone(), None)).collect();
                let r = WalletStoresRefreshResult {
                    purpose,
                    fp8,
                    network,
                    account,
                    current_index,
                    current_address,
                    current_statuses,
                    current_dropped_lookup: HashMap::new(),
                    current_dropped_unspent: HashMap::new(),
                    results,
                    change: Err(msg),
                };
                post(&weak, move |st| st.apply_wallet_stores_refresh_result(r));
                return;
            }
        };
        let results: Vec<NotebookBundleResult> = all
            .into_iter()
            .map(|(index, address)| NotebookBundleResult {
                index,
                bundle: client.build_bundle(&address).map_err(|e| format!("{e}")),
            })
            .collect();
        let current_statuses =
            pending_txids.iter().map(|t| (t.clone(), client.fetch_tx_status(t))).collect();
        let (current_dropped_lookup, current_dropped_unspent) = fetch_dropped_checks(
            &client,
            current_address.as_deref().unwrap_or_default(),
            &dropped_checks,
        );
        let change = match &change_source {
            Some(src) => scan_change_chain_watch(&client, src, 1).map_err(|e| format!("{e}")),
            None => Ok(Vec::new()),
        };
        let r = WalletStoresRefreshResult {
            purpose,
            fp8,
            network,
            account,
            current_index,
            current_address,
            current_statuses,
            current_dropped_lookup,
            current_dropped_unspent,
            results,
            change,
        };
        post(&weak, move |st| st.apply_wallet_stores_refresh_result(r));
    };
    if scan_lane_submit(key, job) {
        st.scan_gate.set_wallet_stores(true);
        st.update_scan_gate();
        st.set_sync_status(crate::copy::SYNCING);
    }
}

/// The UI-thread half of `on_act_retry`'s sub-case (b): clear the transient
/// fetch guard, drop a stale result, and either enter the confirm screen
/// (fetch succeeded) or report the failure — same shape as
/// `apply_spending_refresh_result`. Moved out of
/// `apply_pending_rebroadcast_fetch_results` (U5) — same body, applied to
/// one already-owned result; the trailing `update_activity` used to run
/// once per drained batch, now once per posted result (same effect: this
/// queue only ever carries one item per fetch).
pub fn apply_rebroadcast_fetch_result(&mut self, r: RebroadcastFetchResult) {
    let st = self;
    st.act_pending_ref = None;
    if st.ident.as_ref().map(|i| i.address.as_str()) != Some(r.identity_addr.as_str()) {
        println!("cb: rebroadcast-fetch stale-drop");
        st.update_activity();
        return;
    }
    match r.result {
        Ok(raw) if !raw.is_empty() => st.enter_rebroadcast_confirm(r.ref_id, r.is_note, raw),
        Ok(_) => {
            println!("cb: act-retry ref={} err=nothing-to-rebroadcast", r.ref_id);
            st.view.ui.status = "nothing to rebroadcast".into();
        }
        Err(e) => {
            println!("cb: act-retry ref={} err={e}", r.ref_id);
            st.view.ui.status = format!("couldn't rebroadcast: {}", st.request_failed(&e)).into();
        }
    }
    st.update_activity();
}

/// Moved out of `apply_act_retry_results` (U5) — same body, applied to one
/// already-owned result.
pub fn apply_act_retry_result(&mut self, r: ActRetryResult) {
    let st = self;
    st.act_pending_ref = None;
    match r.result {
        Ok(txid) => {
            println!("cb: act-retry ref={} txid={txid} ok", r.ref_id);
            // A note whose first broadcast failed is published by this one.
            if st.unaccepted.remove(&r.ref_id) {
                st.note_published();
            }
            // Accepted again: a Dropped record is Pending once more (the next scan
            // would clear the flag too; this makes the note/Activity row follow now).
            let mut changed = false;
            if let Some(store) = st.store.as_mut() {
                for n in store.notes.iter_mut().filter(|n| n.note_id == r.ref_id && n.dropped) {
                    n.dropped = false;
                    changed = true;
                }
                for t in store.txs.iter_mut().filter(|t| t.dropped && t.txids.iter().any(|x| *x == r.ref_id)) {
                    t.dropped = false;
                    changed = true;
                }
            }
            if changed {
                st.save_store();
                st.refresh_open_note();
            }
            st.view.ui.status = format!("rebroadcast {}…", &txid[..12.min(txid.len())]).into();
            show_toast(&mut st.view, &format!("Rebroadcast ok · {}", &txid[..8.min(txid.len())]));
        }
        Err(e) => {
            println!("cb: act-retry ref={} err={e}", r.ref_id);
            let is_note = st.store.as_ref().is_some_and(|s| s.notes.iter().any(|n| n.note_id == r.ref_id));
            st.view.ui.status = if is_missing_inputs_rejection(&e) && is_note {
                "This note can't be sent again: its coins were spent. Write it again to publish it.".to_string()
            } else if is_missing_inputs_rejection(&e) {
                "This transaction can't be sent again: its coins were spent elsewhere.".to_string()
            } else if is_fee_refusal(&e) {
                format!("Could not send again: {}", crate::copy::node_fee_too_low_resend(is_note))
            } else {
                st.broadcast_refused("Could not send again", &e, "")
            }
            .into();
            show_toast(&mut st.view, &broadcast_refused_toast("Could not send again", &e));
        }
    }
    st.update_activity();
}

/// Moved out of `apply_act_bump_results` (U5) — same body, applied to one
/// already-owned result.
pub fn apply_act_bump_result(&mut self, r: ActBumpResult) {
    let st = self;
    st.act_pending_ref = None;
    match r.result {
        Ok(bt) => {
            println!(
                "cb: act-bump ref={} txid={} fee={} rate={:.1} ok",
                r.ref_id, r.txid, r.fee, r.new_rate
            );
            // The mark follows a note's rename to the replacement's txid.
            let was_unaccepted = st.unaccepted.remove(&r.txid) | st.unaccepted.remove(&r.ref_id);
            if was_unaccepted {
                st.note_published();
            }
            st.view.ui.status = format!("sped up: {}…", &bt[..12.min(bt.len())]).into();
            show_toast(&mut st.view, &format!("Sped up · {}", &bt[..8.min(bt.len())]));
        }
        Err(e) => {
            println!("cb: act-bump ref={} broadcast err={e}", r.ref_id);
            st.view.ui.status = if is_fee_refusal(&e) {
                // The note already has the replacement's txid as its id.
                let is_note = st
                    .store
                    .as_ref()
                    .is_some_and(|s| s.notes.iter().any(|n| n.note_id == r.txid || n.note_id == r.ref_id));
                format!("Could not speed up: {}", crate::copy::node_fee_too_low_speed_up(is_note))
            } else {
                st.broadcast_refused("Could not speed up", &e, "")
            };
            show_toast(&mut st.view, &broadcast_refused_toast("Could not speed up", &e));
        }
    }
    st.update_activity();
    st.update_home();
}

pub fn apply_sweep_broadcast_result(&mut self, r: SweepBroadcastResult) {
    let st = self;
    let snap = r.snap;
    if st.ident.as_ref().map(|i| i.address.as_str()) != Some(snap.identity_addr.as_str()) {
        println!("cb: sweep stale-drop");
        return;
    }
    match r.result {
        Ok(txid) => {
            for (index, coins) in &snap.notebook_locks {
                let active = st.ident.as_ref().map(|i| i.index) == Some(*index);
                let mark = |store: &mut Store| {
                    for (txid_hex, vout) in coins {
                        if let Some(l) =
                            store.utxos.iter_mut().find(|l| &l.txid == txid_hex && l.vout == *vout)
                        {
                            l.pending_spend = true;
                        }
                    }
                };
                if active {
                    if let Some(store) = st.store.as_mut() {
                        mark(store);
                    }
                } else if let Some(mut store) = st.notebook_store(*index) {
                    mark(&mut store);
                    if let Some((_, _, fp8)) = st.nb_addrs.iter().find(|(a, ..)| *a == *index) {
                        save_store_file(&*st.host, &store, &st.store_path_for(fp8));
                    }
                }
            }
            if let Some(store) = st.store.as_mut() {
                store.record_tx(
                    "sweep",
                    txid.clone(),
                    snap.value,
                    snap.fee,
                    snap.vsize,
                    snap.raw_hex.clone(),
                    snap.dest.clone(),
                    snap.all_inputs.clone(),
                    snap.dest_spk_hex.clone(),
                    now(),
                );
                if let Some(rec) = store.txs.last_mut() {
                    rec.input_indexes = snap.input_indexes.clone();
                    rec.mixed_inputs = snap.mixed;
                }
            }
            if let Some(idx) = snap.pending_spending_sweep_index {
                st.pending_spending_sweep_index = None;
                if let (Some(src), Some(store)) = (st.spending_source.clone(), st.store.as_mut()) {
                    if let Ok(addr) = src.derive(0, idx) {
                        store.spending_mark_used(SpendingAddr {
                            chain: 0,
                            index: idx,
                            address: addr.address,
                            script_pubkey_hex: hex::encode(&addr.spk),
                        });
                    }
                }
                st.save_spending();
            }
            let spending_n = snap.spending_spent.len();
            if spending_n > 0 {
                st.spending_coins.retain(|c| {
                    !snap.spending_spent.iter().any(|(t, v)| t == &c.txid && *v == c.vout)
                });
                st.update_spending_ui();
                st.spending_refresh_async();
            }
            // Taproot CHANGE-chain coins (unit 6): same treatment as the
            // spending-wallet coins above — pruned from the runtime cache
            // so they're not re-offered before the next wallet-stores
            // refresh re-scans chain 1 and finds them gone.
            let change_n = snap.change_spent.len();
            if change_n > 0 {
                st.change_coins.retain(|c| {
                    !snap.change_spent.iter().any(|(t, v)| t == &c.txid && *v == c.vout)
                });
            }
            st.save_store();
            println!(
                "cb: sweep txid={txid} value={} fee={} notebooks={}{}{}",
                snap.value,
                snap.fee,
                snap.notebooks_n,
                if spending_n > 0 { format!(" spending={spending_n}") } else { String::new() },
                if change_n > 0 { format!(" change={change_n}") } else { String::new() }
            );
            st.view.ui.status = format!(
                    "swept the wallet — {} sats to {}…",
                    commas(snap.value),
                    &snap.dest[..14.min(snap.dest.len())]
                )
                .into();
            st.update_notebook_list();
            st.view.ui.screen = Route::Notebooks; // wallet-level flow → the list
        }
        Err(e) => {
            println!("cb: sweep broadcast err={e}");
            st.view.ui.status = st.broadcast_refused("Could not send the funds", &e, "");
        }
    }
}

pub fn apply_consolidate_broadcast_result(&mut self, r: ConsolidateBroadcastResult) {
    let st = self;
    let snap = r.snap;
    if st.ident.as_ref().map(|i| i.address.as_str()) != Some(snap.identity_addr.as_str()) {
        println!("cb: consolidate stale-drop");
        return;
    }
    match r.result {
        Ok(txid) => {
            if let Some(store) = st.store.as_mut() {
                for u in &mut store.utxos {
                    u.pending_spend = true;
                }
                store.record_tx(
                    "consolidate",
                    txid.clone(),
                    snap.value,
                    snap.fee,
                    snap.vsize,
                    snap.raw_hex.clone(),
                    "self".into(),
                    snap.inputs.clone(),
                    snap.dest_spk_hex.clone(),
                    now(),
                );
            }
            st.save_store();
            println!("cb: consolidate txid={txid} value={} fee={}", snap.value, snap.fee);
            st.view.ui.status = format!("consolidating: {}…", &txid[..12.min(txid.len())]).into();
            st.view.ui.screen = Route::Home; // done — home, like the PSBT flow
            st.update_home();
        }
        Err(e) => {
            println!("cb: consolidate broadcast err={e}");
            st.view.ui.status = st.broadcast_refused("Could not combine coins", &e, "");
        }
    }
}

pub fn apply_wconsol_broadcast_result(&mut self, r: WConsolBroadcastResult) {
    let st = self;
    let snap = r.snap;
    if st.notebooks_fp8.as_deref() != Some(snap.fp8.as_str())
        || st.network != snap.network
        || st.account != snap.account
    {
        println!("cb: wallet-consolidate stale-drop");
        return;
    }
    match r.result {
        Ok(txid) => {
            // Public data only: this can land long after the key was used.
            let dest = st.wallet_public().and_then(|w| w.notebook(snap.dest_index).ok());
            if let Some(dest) = dest {
                let mut dstore = st.notebook_store(snap.dest_index)
                    .unwrap_or_else(|| Store::new(&dest.output_x, snap.network));
                dstore.record_tx(
                    "consolidate",
                    txid.clone(),
                    snap.value,
                    snap.fee,
                    snap.vsize,
                    snap.raw_hex.clone(),
                    "self".into(),
                    snap.all_inputs.clone(),
                    snap.dest_spk_hex.clone(),
                    now(),
                );
                if let Some(rec) = dstore.txs.last_mut() {
                    rec.input_indexes = snap.input_indexes.clone();
                }
                // Sources' inputs lock (the dest store handles its own below).
                for (index, coins) in &snap.source_locks {
                    if *index == snap.dest_index {
                        for (txid_hex, vout) in coins {
                            if let Some(l) =
                                dstore.utxos.iter_mut().find(|l| &l.txid == txid_hex && l.vout == *vout)
                            {
                                l.pending_spend = true;
                            }
                        }
                    }
                }
                dstore.utxos.push(app_core::store::LedgerUtxo {
                    txid: txid.clone(),
                    vout: 0,
                    value: snap.value,
                    height: None,
                    pending_spend: false,
                });
                if let Some((_, _, fp8)) = st.nb_addrs.iter().find(|(a, ..)| *a == snap.dest_index) {
                    save_store_file(&*st.host, &dstore, &st.store_path_for(fp8));
                }
            }
            for (index, coins) in &snap.source_locks {
                if *index == snap.dest_index {
                    continue; // handled with the destination store above
                }
                let Some(mut store) = st.notebook_store(*index) else { continue };
                for (txid_hex, vout) in coins {
                    if let Some(l) = store.utxos.iter_mut().find(|l| &l.txid == txid_hex && l.vout == *vout) {
                        l.pending_spend = true;
                    }
                }
                if let Some((_, _, fp8)) = st.nb_addrs.iter().find(|(a, ..)| *a == *index) {
                    save_store_file(&*st.host, &store, &st.store_path_for(fp8));
                }
            }
            // Reload the active store from disk (it may be source and/or
            // dest), then land on the list — the wallet-level money flow's
            // home.
            let reloaded = st.reload_active_store();
            st.update_notebook_list();
            println!(
                "cb: wallet-consolidate txid={txid} coins={} notebooks={} value={} fee={}",
                snap.all_inputs.len(),
                snap.sources_n,
                snap.value,
                snap.fee
            );
            st.view.ui.status = if reloaded {
                format!("consolidated — {} sats now at {}", commas(snap.value), st.notebook_display_name(snap.dest_index))
            } else {
                println!("cb: wallet-consolidate reload err=unread");
                crate::copy::COMBINED_NOT_REFRESHED.into()
            };
            st.view.ui.screen = Route::Notebooks;
        }
        Err(e) => {
            println!("cb: wallet-consolidate broadcast err={e}");
            st.view.ui.status = st.broadcast_refused("Could not combine coins", &e, "");
        }
    }
}

pub fn apply_psbt_broadcast_result(&mut self, r: PsbtBroadcastResult) {
    let st = self;
    let snap = r.snap;
    if st.ident.as_ref().map(|i| i.address.as_str()) != Some(snap.identity_addr.as_str()) {
        println!("cb: fund-broadcast stale-drop");
        st.watch_note = None;
        st.watch_spend = None;
        return;
    }
    match r.result {
        Ok(_got) => {
            let raw = snap.raw.as_str();
            let txid = snap.txid.as_str();
            let vsize = snap.vsize;
            // Wallet-level money flows (watch sweep/consolidate) land on
            // the notebook LIST — the wallet's home — like their keyed
            // twins; notes and bumps keep landing on the active notebook.
            let mut wallet_flow = false;
            if let Some(wn) = st.watch_note.take() {
                // Watch-mode compose (or a keyed mixed-source compose that
                // included an external wallet — funding-unification UI
                // rework, `wn.is_watch == false`): the note enters the
                // store as Pending exactly like a keyed compose (inputs
                // locked, change spendable, raw hex kept for rebroadcast).
                st.record_watch_note(&wn, txid, raw, vsize as u64);
                st.note_published();
                // plans/PLAN-pnte-redesign.md: the note id IS the txid.
                println!(
                    "cb: compose id={txid} txid={txid} fee={} vsize={vsize} to={} private={} gift={} watch={} broadcast=ok",
                    wn.fee,
                    wn.recipient.as_deref().unwrap_or("self"),
                    wn.private,
                    wn.gift,
                    if wn.is_watch { 1 } else { 0 }
                );
            } else if let Some(ws) = st.watch_spend.take() {
                // Watch-mode spend: record it so Activity gets the
                // pending→confirmed lifecycle, and lock the coins.
                let change_n = ws.change_spent.len();
                st.record_watch_spend(&ws, txid, raw, vsize as u64);
                println!(
                    "cb: watch-{} txid={txid} fee={} ok{}",
                    ws.kind,
                    ws.fee,
                    if change_n > 0 { format!(" change={change_n}") } else { String::new() }
                );
                wallet_flow = ws.bump_ref.is_none() && (ws.kind == "sweep" || ws.kind == "consolidate");
            } else {
                println!("cb: fund-broadcast txid={txid} ok");
            }
            st.view.ui.status = format!("broadcast {}…", &txid[..12.min(txid.len())]).into();
            st.funding_coins.clear();
            st.built_psbt = None;
            st.view.export_psbt.psbt_base64 = "".into();
            st.signed_psbt = None;
            st.ur_frames.clear();
            st.view.compose.compose_text = "".into();
            st.view.ui.fund_external = false;
            st.view.ui.psbt_signed = false;
            if wallet_flow {
                st.refresh_async(); // active store first — the list rows read disk + memory
                st.update_notebook_list();
                st.view.ui.screen = Route::Notebooks;
            } else {
                st.view.ui.screen = Route::Home;
                st.refresh_async();
            }
        }
        Err(e) => {
            let what = match &st.watch_spend {
                Some(ws) if ws.kind == "consolidate" => "Could not combine coins",
                Some(ws) if ws.kind == "bump" => "Could not speed up",
                Some(_) => "Could not send the funds",
                None => "Could not publish",
            };
            st.view.ui.status = st.broadcast_refused(what, &e, "");
        }
    }
}

pub fn apply_spending_consolidate_result(&mut self, r: SpendingConsolidateResult) {
    let st = self;
    let snap = r.snap;
    if st.notebooks_fp8.as_deref() != Some(snap.fp8.as_str())
        || st.network != snap.network
        || st.account != snap.account
    {
        println!("cb: spending-consolidate stale-drop");
        return;
    }
    match r.result {
        Ok(txid) => {
            // Fresh-address discipline: the destination is now used.
            if let Some(store) = st.store.as_mut() {
                store.spending_mark_used(SpendingAddr {
                    chain: 0,
                    index: snap.dest_index,
                    address: snap.dest_addr.clone(),
                    script_pubkey_hex: snap.dest_spk_hex.clone(),
                });
            }
            st.save_spending();
            // Prune every spent coin, then immediately track the new one so
            // the segment shows it without waiting for the rescan below.
            st.spending_coins.retain(|c| {
                !snap.spent.iter().any(|(t, v, _)| t == &c.txid && *v == c.vout)
            });
            st.spending_coins.push(FundingUtxo {
                txid: txid.clone(),
                vout: 0,
                value: snap.value,
                address: snap.dest_addr.clone(),
                chain: 0,
                index: snap.dest_index,
                confirmed: false,
            });
            if let Some(store) = st.store.as_mut() {
                let inputs: Vec<app_core::store::TxInput> = snap
                    .spent
                    .iter()
                    .map(|(t, v, val)| app_core::store::TxInput { txid: t.clone(), vout: *v, value: *val })
                    .collect();
                store.record_tx(
                    "consolidate",
                    txid.clone(),
                    snap.value,
                    snap.fee,
                    snap.vsize,
                    snap.raw_hex.clone(),
                    snap.dest_addr.clone(),
                    inputs,
                    snap.dest_spk_hex.clone(),
                    now(),
                );
                // All-P2WPKH inputs — same non-bumpable marker as a mixed
                // notebook+spending sweep (CHANGE 2 / TxRecord.mixed_inputs):
                // the taproot bump path can't re-sign these either.
                if let Some(rec) = store.txs.last_mut() {
                    rec.mixed_inputs = true;
                }
            }
            st.save_store();
            st.update_spending_ui();
            st.spending_refresh_async(); // authoritative reconciliation
            println!(
                "cb: spending-consolidate txid={txid} coins={} value={} fee={}",
                snap.spent.len(),
                snap.value,
                snap.fee
            );
            // Coins-management op, like notebook consolidate — stays on the
            // Coins screen (spending segment), not a money-flow "go home".
            show_toast(&mut st.view, &format!("Consolidated · {}…", &txid[..8.min(txid.len())]));
            st.update_wallet_coins();
        }
        Err(e) => {
            println!("cb: spending-consolidate broadcast err={e}");
            st.view.ui.status = st.broadcast_refused("Could not combine coins", &e, "");
            show_toast(&mut st.view, &broadcast_refused_toast("Could not combine coins", &e));
        }
    }
}

/// CHANGE 4's shared busy flag: gates screen 26's Broadcast button across
/// every wallet-tx kind (sweep/consolidate/wallet-consolidate/psbt/
/// spending-consolidate) AND every compose kind (notebook/spending/mixed
/// compose also broadcast through the universal confirm screen — see
/// [`State::clear_compose_busy`]). The old combined
/// `apply_pending_wallet_tx_results` cleared it once per drained BATCH
/// (after confirming the batch wasn't empty); U5 posts one job per result,
/// so this runs once per landed broadcast instead — same end state
/// (idempotent to call more than once), since in practice only one
/// broadcast is ever in flight at a time.
pub fn clear_wallet_tx_busy(&mut self) {
    self.wallet_tx_busy = false;
    self.view.confirm.wallet_tx_busy = false;
}

pub fn apply_notebook_compose_result(&mut self, r: NotebookComposeResult) {
    let st = self;
    match r.result {
        Ok(txid) => {
            println!(
                "cb: compose id={} txid={txid} fee={} vsize={} to={} private={} broadcast=ok",
                r.note_id, r.fee, r.vsize, r.to.as_deref().unwrap_or("self"), r.private
            );
            if r.pq_flags != 0 {
                println!("cb: pq-compose flags={}", r.pq_flags);
            }
            st.note_published();
            st.view.ui.status = format!("broadcast {}…", &txid[..12.min(txid.len())]).into();
            st.view.compose.compose_text = "".into();
            st.view.ui.change_address = "".into();
            st.view.ui.change_expanded = false;
            st.view.ui.spend_expanded = false;
            st.coins_overridden = false;
            st.selected_coins.clear();
            st.mixed_selected.clear();
            st.payfrom_pick_gone = None;
            st.change_choice.clear();
            st.view.ui.change_choice = "".into();
            st.view.ui.screen = Route::Home;
            st.refresh_async();
        }
        Err(e) => {
            println!("cb: compose broadcast err={e}");
            // Recorded but never accepted: a later accepted rebroadcast is its publish.
            st.unaccepted.insert(r.note_id.clone());
            st.view.ui.return_screen = Route::Home;
            st.update_activity();
            st.view.ui.status = st.broadcast_refused("Could not publish", &e, crate::copy::NOTE_SAVED_SEND_AGAIN);
            show_toast(&mut st.view, &note_saved_toast(&e));
            st.view.ui.screen = Route::Activity;
        }
    }
}

pub fn apply_spending_compose_result(&mut self, r: SpendingComposeResult) {
    let st = self;
    match r.result {
        Ok(_echo) => {
            st.note_published();
            // Drop the coins this tx just spent from the runtime cache
            // immediately (finding 1: an immediate second compose must
            // never see an already-spent UTXO).
            st.spending_coins.retain(|c| {
                !r.spent_outpoints.iter().any(|(t, v)| t == &c.txid && *v == c.vout)
            });
            st.update_spending_ui();
            st.spending_refresh_async();
            if r.built_change > 0 {
                if let Ok(change_addr) = r.source.derive(1, r.change_index) {
                    if let Some(store) = st.store.as_mut() {
                        store.spending_mark_used(SpendingAddr {
                            chain: 1,
                            index: r.change_index,
                            address: change_addr.address,
                            script_pubkey_hex: hex::encode(&change_addr.spk),
                        });
                    }
                    st.save_spending();
                }
            }
            if let Some(store) = st.store.as_mut() {
                store.record_signed(
                    app_core::store::NoteRecord {
                        // plans/PLAN-pnte-redesign.md: the note id IS the txid.
                        note_id: r.txid.clone(),
                        status: NoteStatus::Pending,
                        text: Some(r.text.clone()),
                        private: r.private,
                        directed: r.to.is_some(),
                        received: false,
                        sender: None,
                        recipient: r.to.clone(),
                        recipients: r.recipients.clone(),
                        txids: vec![r.txid.clone()],
                        height: None,
                        blocktime: None,
                        created_at: Some(now()),
                        spent: Vec::new(), // spending-wallet inputs only — no notebook coin locked
                        raw_hex: Some(r.raw.clone()),
                        fee: Some(r.built_fee),
                        vsize: Some(r.vsize as u64),
                        change_to: (!r.change_raw.is_empty()).then(|| r.change_raw.clone()),
                        gift_amount: r.to.as_ref().map(|_| r.gift),
                        funded_by: Some("spending".into()),
                        dropped: false,
                        // The spending-wallet compose path builds via
                        // `psbt_build::build_funding_psbt_amount`, not
                        // `ComposeRequest` — pq layers aren't wired into
                        // that builder yet (out of scope for this pass;
                        // see the compose-send glue notes).
                        pq_flags: 0,
                        locked: None,
                        locked_multi: None,
                    },
                    None,
                );
            }
            // Touch every recipient — see `record_composed_note`'s same
            // rule on the notebook path. Redundant with the chip-add
            // flow's pick-time touch (idempotent), not the only place.
            // Device-level now (iCloud-contacts feature) — not on `store`.
            if r.recipients.is_empty() {
                if let Some(addr) = &r.to {
                    st.touch_contact(addr);
                }
            } else {
                for addr in &r.recipients {
                    st.touch_contact(addr);
                }
            }
            st.save_store();
            st.save_contacts();
            println!(
                "cb: compose id={} txid={} fee={} vsize={} to={} private={} funded=spending{} broadcast=ok",
                r.txid, r.txid, r.built_fee, r.vsize,
                r.to.as_deref().unwrap_or("self"), r.private,
                if r.recipients.len() > 1 { format!(" recipients={}", r.recipients.len()) } else { String::new() }
            );
            st.view.ui.status = format!("broadcast {}…", &r.txid[..12.min(r.txid.len())]).into();
            st.view.compose.compose_text = "".into();
            st.view.ui.change_address = "".into();
            st.view.ui.change_expanded = false;
            st.view.ui.spend_expanded = false;
            st.view.ui.payfrom_expanded = false;
            st.coins_overridden = false;
            st.selected_coins.clear();
            st.mixed_selected.clear();
            st.payfrom_pick_gone = None;
            st.change_choice.clear();
            st.view.ui.change_choice = "".into();
            st.view.ui.screen = Route::Home;
            st.refresh_async();
        }
        // Universal confirm screen (2026-07-17): nothing was recorded, so
        // this is still safe to retry — but the retry point is compose
        // (screen 6, draft intact), not the confirm screen the user is
        // currently on (its Broadcast button is now inert: stage B already
        // dropped `pending_broadcast` for every non-psbt kind once it fired).
        Err(e) => {
            st.view.ui.status = st.broadcast_refused("Could not publish", &e, "");
            st.view.ui.screen = Route::Compose;
        }
    }
}

pub fn apply_mixed_compose_result(&mut self, r: MixedComposeResult) {
    let st = self;
    match r.result {
        Ok(_echo) => {
            st.note_published();
            // Input-anchored skip (2026-07-18 dust-skip rework; extended to
            // Change by taproot-change unit 5): the dust-to-self output —
            // and therefore its BEFORE-change vout slot — only exists when
            // NO notebook OR change-chain coin funded this tx (same
            // `has_self_input` condition `assemble_mixed_note_psbt` used
            // for real); a notebook/change coin can still participate while
            // change defaults elsewhere-or-Notebook (the safe fallback), so
            // this must be derived from `notebook_spent`/`change_spent`,
            // never assumed.
            let dust_included = r.notebook_spent.is_empty() && r.change_spent.is_empty();
            if let Some(store) = st.store.as_mut() {
                let change_utxo = (r.built_change > 0
                    && r.change_default == app_core::mixed::ChangeDefault::Notebook)
                    .then(|| app_core::store::LedgerUtxo {
                        txid: r.txid.clone(),
                        vout: (r.payloads_len + r.recipient_count + usize::from(dust_included)) as u32,
                        value: r.built_change,
                        height: None,
                        pending_spend: false,
                    });
                store.record_signed(
                    app_core::store::NoteRecord {
                        // plans/PLAN-pnte-redesign.md: the note id IS the txid.
                        note_id: r.txid.clone(),
                        status: NoteStatus::Pending,
                        text: Some(r.text.clone()),
                        private: r.private,
                        directed: r.to.is_some(),
                        received: false,
                        sender: None,
                        recipient: r.to.clone(),
                        recipients: r.recipients.clone(),
                        txids: vec![r.txid.clone()],
                        height: None,
                        blocktime: None,
                        created_at: Some(now()),
                        spent: r.notebook_spent.clone(),
                        raw_hex: Some(r.raw.clone()),
                        fee: Some(r.built_fee),
                        vsize: Some(r.vsize as u64),
                        change_to: None,
                        gift_amount: r.to.as_ref().map(|_| r.gift),
                        funded_by: Some("mixed".into()),
                        dropped: false,
                        // Mixed-source compose also bypasses `ComposeRequest`
                        // (see the spending-wallet path's identical note) —
                        // no pq layer here yet.
                        pq_flags: 0,
                        locked: None,
                        locked_multi: None,
                    },
                    change_utxo,
                );
            }
            // Touch every recipient — see `record_composed_note`'s same
            // rule on the notebook path. Device-level now (iCloud-contacts
            // feature) — not on `store`.
            if r.recipients.is_empty() {
                if let Some(addr) = &r.to {
                    st.touch_contact(addr);
                }
            } else {
                for addr in &r.recipients {
                    st.touch_contact(addr);
                }
            }
            st.save_store();
            st.save_contacts();
            if !r.spent_spending.is_empty() {
                st.spending_coins.retain(|c| {
                    !r.spent_spending.iter().any(|(t, v)| t == &c.txid && *v == c.vout)
                });
                st.update_spending_ui();
            }
            // Taproot CHANGE-chain coins (unit 5): same treatment as the
            // spending-wallet coins above — pruned from the runtime cache so
            // they're not re-offered before the next wallet-stores refresh
            // re-scans chain 1 and finds them gone.
            let change_n = r.change_spent.len();
            if change_n > 0 {
                st.change_coins.retain(|c| {
                    !r.change_spent.iter().any(|(t, v)| t == &c.txid && *v == c.vout)
                });
            }
            if r.change_default == app_core::mixed::ChangeDefault::Spending {
                if let Some(src) = r.spending_source.clone() {
                    if let Ok(change_addr) = src.derive(1, r.change_index) {
                        if let Some(store) = st.store.as_mut() {
                            store.spending_mark_used(SpendingAddr {
                                chain: 1,
                                index: r.change_index,
                                address: change_addr.address,
                                script_pubkey_hex: hex::encode(&change_addr.spk),
                            });
                        }
                        st.save_spending();
                    }
                }
                st.spending_refresh_async();
            } else if !r.spent_spending.is_empty() {
                st.spending_refresh_async();
            }
            println!(
                "cb: compose id={} txid={} fee={} vsize={} to={} private={} funded=mixed{}{} broadcast=ok",
                r.txid, r.txid, r.built_fee, r.vsize,
                r.to.as_deref().unwrap_or("self"), r.private,
                if change_n > 0 { format!(" change={change_n}") } else { String::new() },
                if r.recipients.len() > 1 { format!(" recipients={}", r.recipients.len()) } else { String::new() }
            );
            st.view.ui.status = format!("broadcast {}…", &r.txid[..12.min(r.txid.len())]).into();
            st.view.compose.compose_text = "".into();
            st.view.ui.change_address = "".into();
            st.view.ui.change_expanded = false;
            st.view.ui.spend_expanded = false;
            st.view.ui.payfrom_expanded = false;
            st.coins_overridden = false;
            st.selected_coins.clear();
            st.mixed_selected.clear();
            st.payfrom_pick_gone = None;
            st.change_choice.clear();
            st.view.ui.change_choice = "".into();
            st.view.ui.screen = Route::Home;
            st.refresh_async();
        }
        Err(e) => {
            st.view.ui.status = st.broadcast_refused("Could not publish", &e, "");
        }
    }
}

/// The busy/progress state common to every compose path (notebook/
/// spending/mixed). The old combined `apply_compose_results` cleared this
/// once per drained BATCH (after confirming it wasn't empty); U5 posts one
/// job per result, so this runs once per landed compose broadcast instead
/// — same end state. Universal confirm screen (2026-07-17): every compose
/// broadcast now fires from screen 26, gated on `wallet_tx_busy`, not
/// `compose_busy` — see `on_confirm_broadcast`. Clears
/// [`State::clear_wallet_tx_busy`] too, alongside the (now largely
/// vestigial) compose flags, so a failed spending/mixed attempt leaves
/// screen 26's Broadcast button tappable again.
pub fn clear_compose_busy(&mut self) {
    self.compose_busy = false;
    self.view.compose.compose_sending = false;
    self.view.ui.compose_stage = "".into();
    self.clear_wallet_tx_busy();
}

/// Kick off receive-chain notebook gap discovery on a worker thread when
/// activate() flagged a fresh index file (seed re-import; rev-3
/// follow-up 2). Needs a configured node — with none the flag stays
/// pending, so setting a node later (any refresh) retries. Results land
/// through [`DiscoveryResult`] + [`post`]; callers are all post-first-frame
/// (iOS launch rule).
///
/// Goes through the [`SCAN_LANE`] queue (2026-07-21) keyed
/// `discovery/<fp8>/<account>` — no gate counter here (discovery has
/// none), so this is just a submit: `discovery_pending` only clears when
/// [`scan_lane_submit`] returns `true` (admitted to run or queued); a
/// coalesced submission leaves the flag set so the NEXT natural kick
/// (another refresh) retries — matching the pre-queue "no node configured
/// → stays pending" behavior above.
pub fn maybe_start_discovery(&mut self) {
    let st = self;
    if !st.discovery_pending {
        return;
    }
    let Some(base) = st.base_url() else { return };
    let Some(wallet) = st.wallet_public().cloned() else { return };
    let Some(fp8) = st.notebooks_fp8.clone() else { return };
    let network = st.network;
    let account = st.account;
    // Network-efficiency (build-39): snapshot the account's already-known
    // active notebook indexes on the UI thread — the worker below skips
    // probing these entirely (the "notebook-0 double-scan" fix; a fresh
    // seed re-import's notebook 0 was just scanned by refresh_async).
    let known: Vec<u32> =
        st.notebooks.as_ref().map(|ix| ix.active(account).map(|m| m.index).collect()).unwrap_or_default();
    let key = format!("discovery/{fp8}/{account}");
    let creds = st.core_rpc_creds_for(&base, network);
    let core_watch = st.core_rpc_watch.clone();
    let weak = st.poster.clone();
    let job = move || {
        let _net_guard = NetOpGuard::new(weak.clone());
        // A malformed node URL degrades exactly like any other transport
        // error here — best-effort, empty result.
        let found = match open_client_watched(&base, network, creds, &core_watch) {
            // gap=1: notebooks are used sequentially from index 0, so stop at
            // the first unused receive index. Misses only a FUNDED notebook
            // stranded behind a skipped-empty one (recover by manually
            // creating a notebook at that index); an unfunded notebook has no
            // on-chain trace to discover anyway.
            Ok(client) => app_core::chain::discover_indexes(&client, &wallet, &known, 1),
            Err(_) => Vec::new(),
        };
        let r = DiscoveryResult { fp8, network, account, found };
        post(&weak, move |st| st.apply_discovery_result(r));
    };
    if scan_lane_submit(key, job) {
        st.discovery_pending = false;
    }
}

/// The UI-thread half of [`maybe_start_discovery`] — one finished
/// notebook gap-discovery walk. (fp8, network, account) guards staleness
/// (an identity switch mid-probe drops the result); moved verbatim out of
/// `on_apply_pending_discovery` (U5), just applied to one already-owned
/// result instead of a freshly-drained `Vec`.
pub fn apply_discovery_result(&mut self, r: DiscoveryResult) {
    let st = self;
    if st.notebooks_fp8.as_deref() != Some(r.fp8.as_str())
        || st.network != r.network
        || st.account != r.account
    {
        println!("cb: notebook-discovery stale-drop");
        return;
    }
    let mut added = 0;
    for index in &r.found {
        if st.notebooks.as_ref().and_then(|ix| ix.get(r.account, *index)).is_none() {
            st.ensure_notebook(*index);
            added += 1;
        }
    }
    println!("cb: notebook-discovery found={} added={added}", r.found.len());
    if added > 0 {
        st.update_notebook_list();
        st.update_needs_funding();
    }
}

/// [`refresh`] with the network half on a worker thread (Sal 2026-07-11:
/// opening a notebook took 3-4 s on the phone because the tap handler
/// scanned synchronously — the screen never painted until it finished).
/// The screen paints immediately with "syncing…", the worker fetches the
/// bundle + pending-tx statuses, and the result comes back through
/// [`RefreshResult`] + [`post`] (the UI thread applies it with full State
/// access, exactly like the
/// synchronous refresh did).
///
/// Goes through the [`SCAN_LANE`] operation queue (2026-07-21) keyed
/// `nbscan/<address>`: the gate-counter increment + "syncing…" status
/// only fire when [`scan_lane_submit`] returns `true` (job admitted to
/// run or queued) — a coalesced submission (same address already
/// queued) skips both, since no scan will actually run on its behalf and
/// the executor's own `cb: netq coalesced …` line already logged it.
/// Building the job closure first and submitting before touching any
/// counter is safe because we're on the UI thread and the eventual
/// result apply only ever runs as a LATER event-loop callback — the
/// increment always precedes whatever decrement it pairs with.
pub fn refresh_async(&mut self) {
    let st = self;
    if st.ident.is_none() || st.store.is_none() {
        return;
    }
    st.maybe_start_discovery();
    let Some(base) = st.base_url() else {
        st.view.ui.status = "no Bitcoin node for this network — set one in Settings".into();
        return;
    };
    let address = st.ident.as_ref().unwrap().address.clone();
    let network = st.network;
    let pending_txids: Vec<String> = st
        .store
        .as_ref()
        .unwrap()
        .txs
        .iter()
        .filter(|t| t.status == NoteStatus::Pending)
        .flat_map(|t| t.txids.iter().cloned())
        .collect();
    let dropped_checks = gather_dropped_checks(st.store.as_ref().unwrap());
    let prev_stats = st.store.as_ref().unwrap().addr_stats.clone();
    // U1 streaming (`plans/PLAN-graffito-history-scaling.md`): what this
    // scan already knows, so `ChainClient::scan_history` can stop paging
    // early instead of always walking the full history like the old
    // `build_bundle` call did. `known_confirmed` = every CONFIRMED
    // txid-bearing record the store persists (notes, sweep/consolidate
    // txs, and confirmed utxos — never a pending one); `must_see` = every
    // note/tx record the store still holds PENDING (own or received),
    // which blocks the early stop until each has turned up on some page
    // (see `ScanCursor`'s own doc comment for why).
    let cursor = scan_cursor(st.store.as_ref().unwrap());
    let key = format!("nbscan/{address}");
    let creds = st.core_rpc_creds_for(&base, network);
    let core_watch = st.core_rpc_watch.clone();
    let weak = st.poster.clone();
    let job = move || {
        let _net_guard = NetOpGuard::new(weak.clone());
        let client = match open_client_watched(&base, network, creds, &core_watch) {
            Ok(c) => c,
            Err(e) => {
                let r = RefreshResult {
                    address,
                    bundle: Some(Err(e.to_string())),
                    new_stats: None,
                    statuses: Vec::new(),
                    dropped_lookup: HashMap::new(),
                    dropped_unspent: HashMap::new(),
                    paths: 0,
                    pages: 0,
                };
                post(&weak, move |st| st.apply_refresh_result(r));
                return;
            }
        };
        // 429 politeness (2026-07-20): ONE cheap `/address/:a` fingerprint
        // first — if nothing moved since the last applied scan (chain AND
        // mempool stats identical, so a pending tx confirming/dropping
        // always registers), skip the whole txs/utxo/pending/dropped fetch
        // burst. A stats error (regtest server.py has no bare /address
        // endpoint) falls through to the full scan — the pre-check is an
        // optimization, never a gate.
        //
        // U1 review fix: that "always registers" claim is backend-
        // dependent, not universal. Esplora/Electrum stats move on a
        // confirm/drop transition, but the Core RPC backend's `/address/:a`
        // shape is built from `listunspent`/`getreceivedbyaddress`, whose
        // `tx_count` is only a PRESENCE flag — an outgoing pending tx that
        // leaves no change at this address produces an IDENTICAL
        // fingerprint before and after it confirms, which would hide the
        // confirmation forever. So the short-circuit is gated on
        // `nothing_pending` FIRST: it may only fire when the store holds no
        // pending/unconfirmed record at all (the same population
        // `cursor.must_see` and `dropped_checks` are built from) — whenever
        // anything is pending, this always falls through to the now-cheap
        // incremental `scan_history` walk (3 paths + one page, thanks to
        // the cursor) regardless of the fingerprint.
        let new_stats = client.address_stats(&address).ok();
        let nothing_pending = cursor.must_see.is_empty() && dropped_checks.is_empty();
        if nothing_pending && prev_stats.is_some() && new_stats == prev_stats {
            // Network-efficiency (2026-07-23): fees used to refresh here
            // (one request) so compose estimates never went stale behind
            // the short-circuit — but fees/USD are only READ by the
            // fee-showing screens now, which fetch them lazily themselves
            // (`refresh_fees_price`), so the short-circuit fetches nothing
            // at all.
            let r = RefreshResult {
                address,
                bundle: None,
                new_stats: None,
                statuses: Vec::new(),
                dropped_lookup: HashMap::new(),
                dropped_unspent: HashMap::new(),
                // Same `client` the `address_stats` call above just used —
                // snapshotting its real counter rather than hand-writing
                // `1` keeps this honest if the precheck ever grows a
                // second request.
                paths: client.transport.request_count(),
                pages: 0,
            };
            post(&weak, move |st| st.apply_refresh_result(r));
            return;
        }
        // U1 streaming: page through history via `scan_history` instead of
        // `build_bundle`'s always-full walk, applying each PARTIAL page to
        // the live store as it arrives (`apply_refresh_page`, posted like
        // any other worker result) so a large/first-ever scan paints notes
        // incrementally instead of only after the whole walk finishes. The
        // cumulative FULL bundle this still returns is applied exactly as
        // before via the unchanged `RefreshResult`/`apply_refresh_result`
        // path below — one `cb: refresh notes=` line, one gate transition,
        // per scan, no matter how many pages it took.
        let address_for_pages = address.clone();
        let weak_for_pages = weak.clone();
        let mut page_num = 0u32;
        // U7: NOT `move` (unlike before) — `page_num` is captured by unique
        // `&mut` instead of moved-in-as-a-copy, so the count keeps
        // accumulating across calls and is still readable from `page_num`
        // once `on_page`'s last use (the `scan_history` call below) ends its
        // borrow. `address_for_pages`/`weak_for_pages` only need `.clone()`/
        // `&`, which a non-`move` closure can borrow just as well; the INNER
        // closure handed to `post` is the one that truly needs `move` (it
        // must be `'static` to queue onto the UI thread), and stays as-is.
        let mut on_page = |page: &app_core::notes_core::bundle::SyncBundle| {
            page_num += 1;
            let n = page_num;
            let page_bundle = page.clone();
            let addr = address_for_pages.clone();
            post(&weak_for_pages, move |st| st.apply_refresh_page(addr, n, page_bundle));
        };
        let bundle = client.scan_history(&address, &cursor, &mut on_page).map_err(|e| format!("{e}"));
        let pages = page_num;
        let statuses = pending_txids
            .iter()
            .map(|t| (t.clone(), client.fetch_tx_status(t)))
            .collect();
        let (dropped_lookup, dropped_unspent) = fetch_dropped_checks(&client, &address, &dropped_checks);
        // Snapshotted LAST, after `scan_history`'s pages AND the
        // pending-status/dropped lookups just above — every one of those
        // calls shares this same `client` (one transport per scan; see the
        // "don't collapse open_client/open_client_watched" invariant), so
        // this is the true total for the whole scan, not just the walk.
        let paths = client.transport.request_count();
        let r = RefreshResult {
            address,
            bundle: Some(bundle),
            new_stats,
            statuses,
            dropped_lookup,
            dropped_unspent,
            paths,
            pages,
        };
        post(&weak, move |st| st.apply_refresh_result(r));
    };
    if scan_lane_submit(key, job) {
        st.set_sync_status(crate::copy::SYNCING);
        st.scan_gate.admit_notebook();
        st.update_scan_gate();
    }
}

/// What a scan says in `ui.status`: running, done ("" or "Up to date") or
/// failed. Settings pins the status and has no refresh button, so there only
/// a failure is shown, without "tap refresh". It stays until a scan of the
/// same kind goes well: a network switch scans the notebooks and the spending
/// wallet at once, and one says nothing about the other. The screen's own
/// messages stay too. The spending wallet's scan has its own rules on top:
/// [`Self::show_spending_scan`] and [`Self::apply_spending_refresh_result`].
/// Contacts opened from Settings shows none of it: the status there is the
/// address field's own message. A failure is kept for Settings, by the same
/// rules, and shown after Back.
pub fn set_sync_status(&mut self, text: &str) {
    if self.managing_contacts() {
        if crate::copy::is_sync_failure(text) {
            self.contacts_scan_failed = text.into();
        } else if crate::copy::ends_sync_failure(text, &self.contacts_scan_failed) {
            self.contacts_scan_failed.clear();
        }
        return;
    }
    if self.view.ui.screen != Route::Settings || crate::copy::is_sync_failure(text) {
        self.view.ui.status = text.into();
    } else if crate::copy::ends_sync_failure(text, &self.view.ui.status) {
        self.view.ui.status = "".into();
    }
    self.settle_settings_status();
}

/// Say that the spending wallet's scan runs. The one that follows a notebook
/// scan on its own leaves that scan's failure on screen, and says nothing on a
/// form ([`Self::shows_wallet_scan_result`]).
pub(crate) fn show_spending_scan(&mut self, start: SpendingScanStart) {
    if start == SpendingScanStart::Direct
        || (self.shows_wallet_scan_result() && !crate::copy::is_notes_sync_failure(&self.view.ui.status))
    {
        self.set_sync_status(crate::copy::SCANNING_SPENDING);
    }
}

/// Whether the screen gives the result of a wallet-wide scan: those with a
/// refresh of the notes, which a failure tells the user to tap, and Settings,
/// which words it for itself. The others have forms and messages of their own.
fn shows_wallet_scan_result(&self) -> bool {
    matches!(
        self.view.ui.screen,
        Route::Notebooks | Route::NbkList | Route::Home | Route::Coins | Route::Activity | Route::Settings
    )
}

/// The end, on a form, of the spending scan that follows a refresh: only its
/// own progress goes, and with a good scan the failure of an older one.
fn end_quiet_spending_scan(&mut self, good: bool) {
    let shown = &self.view.ui.status;
    if shown == crate::copy::SCANNING_SPENDING
        || (good && crate::copy::ends_sync_failure(crate::copy::SPENDING_SCANNED, shown))
    {
        self.view.ui.status = "".into();
    }
}

/// The end of a wallet-wide scan. One that went well leaves no status, except
/// that Settings keeps its own messages. One that failed, in any notebook or
/// on the change chain, leaves its failure (`failed`: the first error) until
/// the next good one.
fn end_wallet_sync_status(&mut self, failed: Option<&str>) {
    if let Some(e) = failed {
        self.set_sync_status(&self.notes_scan_failed(e));
    } else if self.view.ui.screen != Route::Settings && !self.managing_contacts() {
        self.view.ui.status = "".into();
    } else {
        self.set_sync_status(crate::copy::UP_TO_DATE);
    }
}

/// On Settings, drop a scan's progress or success and reword its failure (see
/// [`Self::set_sync_status`]). Also run on the way back to Settings, which
/// keeps the status of the screen it comes from.
pub fn settle_settings_status(&mut self) {
    if self.view.ui.screen != Route::Settings {
        return;
    }
    if crate::copy::is_sync_progress(&self.view.ui.status) {
        self.view.ui.status = "".into();
    } else if self.view.ui.status == crate::copy::SYNC_FAILED {
        self.view.ui.status = crate::copy::SYNC_FAILED_SETTINGS.into();
    }
}

/// Apply one already-fetched bundle to the CURRENTLY ACTIVE notebook's live
/// `State.store` — the shared core of [`apply_refresh_result`] (a single
/// open-notebook scan) and [`apply_wallet_stores_refresh_result`]'s
/// snapshot-time-active slice (a wallet-wide scan). Fees/usd, apply_bundle,
/// resolved pending-spend statuses, dropped-pending detection, save, the
/// `cb: refresh …` log line, and `update_home` — exactly what the
/// synchronous [`refresh`] does for the active notebook. Callers are
/// responsible for their own staleness guard before calling this (it
/// assumes `st.ident`/`st.store` are the right ones for `bundle`).
pub fn apply_active_bundle(&mut self, bundle: Result<app_core::notes_core::bundle::SyncBundle, String>, statuses: &[(String, Option<bool>)], dropped_lookup: &HashMap<String, TxLookupStatus>, dropped_unspent: &HashMap<(String, u32), bool>, // Fresh `/address/:a` stats to stamp as the store's scan fingerprint on
    // a successful apply (429-politeness short-circuit, 2026-07-20).
    // `None` = leave the existing stamp alone (stats endpoint failed, or a
    // path that doesn't pre-check yet — the wallet-wide refresh).
    new_stats: Option<AddrStats>) {
    let st = self;
    match bundle {
        Ok(bundle) => {
            // Neither st.fees nor st.usd is stamped from a scan
            // (network-efficiency, 2026-07-23): build_bundle no longer fetches
            // fee_rates OR btc_usd (both are default/None in the bundle now).
            // The fee-showing screens (compose/sweep/consolidate/bump) fetch
            // both lazily via `refresh_fees_price` (session-cached), and they
            // are the ONLY readers of st.fees/st.usd — so a scan touching
            // them would just clobber the lazily-fetched values.
            let keyed = st.ident.as_ref().unwrap().full().map(|i| i.clone_fields());
            let output_x = st.ident.as_ref().unwrap().output_x();
            let network = st.network;
            let notebook_spks = st.notebook_spks_for();
            // Spending-self-notes fix (Unit A): derived once for this apply
            // — a single-notebook scan, so no cross-notebook reuse needed
            // here (the wallet-wide caller derives it once itself; see
            // `apply_wallet_stores_refresh_result`).
            let spending_window_spks = st.spending_window_spks_for();
            let mlkem_secrets = mlkem_secrets_for(st.ident.as_ref().unwrap(), st.keys.pq_imported.as_ref());
            let applied = match &keyed {
                Some(identity) => st.store.as_mut().unwrap().apply_bundle(
                    &bundle,
                    identity,
                    network,
                    &notebook_spks,
                    &spending_window_spks,
                    &mlkem_secrets,
                ),
                None => st.store.as_mut().unwrap().apply_bundle_watch(
                    &bundle,
                    &output_x,
                    network,
                    &notebook_spks,
                    &spending_window_spks,
                ),
            };
            match applied {
                Ok(stats) => {
                    let n = st
                        .store
                        .as_mut()
                        .unwrap()
                        .resolve_spend_statuses(|t| {
                            statuses.iter().find(|(x, _)| x == t).and_then(|(_, s)| *s)
                        });
                    if n > 0 {
                        println!("cb: spend-confirmed n={n}");
                    }
                    apply_dropped_checks(st.store.as_mut().unwrap(), dropped_lookup, dropped_unspent);
                    // This scan's own answer: a stamp from an earlier one says nothing now.
                    let scanned = new_stats.clone();
                    if let Some(ns) = new_stats {
                        // Stamped only AFTER a successful apply, and the
                        // stats were fetched BEFORE the bundle — so a tx
                        // landing in between leaves a stale-low stamp and
                        // the next refresh does a full scan. Errs toward
                        // rescanning, never toward skipping real changes.
                        st.store.as_mut().unwrap().addr_stats = Some(ns);
                    }
                    if stats.reclassified > 0 {
                        // Unit B / RC2: a past too-narrow scan's stale
                        // received/"unknown" twin just got corrected —
                        // worth its own line (rare, so never spamming the
                        // common case with `reclassified=0`).
                        println!("cb: refresh reclassified n={}", stats.reclassified);
                    }
                    let new_total = stats.notes_new + std::mem::take(&mut st.scan_partial_new);
                    println!(
                        "cb: refresh notes={} new={} orphaned={} balance={} tip={}",
                        stats.notes_seen,
                        new_total,
                        stats.orphaned,
                        st.store.as_ref().unwrap().balance(),
                        st.store.as_ref().unwrap().tip_height
                    );
                    st.save_store();
                    st.mark_notebook_coins(true, scanned.as_ref());
                    st.set_sync_status(&crate::copy::up_to_date(stats.notes_seen));
                }
                Err(e) => {
                    let why = crate::app::util::without_addresses(&e.to_string());
                    st.mark_notebook_coins(false, None);
                    st.set_sync_status(&crate::copy::apply_failed(&why));
                }
            }
        }
        Err(e) => {
            println!("cb: refresh err={e}");
            st.mark_notebook_coins(false, None);
            st.set_sync_status(&st.notes_scan_failed(&e));
        }
    }
    st.update_home();
}

/// U1 streaming (`plans/PLAN-graffito-history-scaling.md`): the UI-thread
/// per-page half of the new `refresh_async` — applies ONE PARTIAL
/// (`full: false`) bundle from `ChainClient::scan_history`'s `on_page`
/// callback. Staleness guard on address, same idea as
/// [`apply_refresh_result`]'s but a DISTINCT log line (`page-drop`, never
/// `stale-drop`) — dropping a mid-scan page (the user switched notebooks)
/// is routine and must never be confused with the final result's drop in
/// a log grep. Applies through the SAME `apply_bundle`/`apply_bundle_watch`
/// calls [`apply_active_bundle`] uses — `bundle.full` is `false` here, so
/// `Store::apply_recovered`'s prune/reconcile path never runs (see its own
/// doc comment: partial bundles only ever upsert/promote/merge-utxos) —
/// but this deliberately skips everything [`apply_active_bundle`] does
/// besides the apply itself: no `save_store`, no `drain_notebook`, no
/// `update_scan_gate`, no `cb: refresh notes=` line. Those stay the FINAL
/// post's job alone (`apply_refresh_result` -> `apply_active_bundle`), so a
/// whole scan — however many pages it took — logs exactly ONE
/// `cb: refresh notes=` line and ONE gate transition. Repaints only the
/// notes list (`update_home_notes`), not the whole screen.
pub fn apply_refresh_page(
    &mut self,
    address: String,
    page_num: u32,
    bundle: app_core::notes_core::bundle::SyncBundle,
) {
    let st = self;
    if st.ident.as_ref().map(|i| i.address.as_str()) != Some(address.as_str()) {
        println!("cb: refresh page-drop address={}", &address[..12.min(address.len())]);
        return;
    }
    let keyed = st.ident.as_ref().unwrap().full().map(|i| i.clone_fields());
    let output_x = st.ident.as_ref().unwrap().output_x();
    let network = st.network;
    let notebook_spks = st.notebook_spks_for();
    let spending_window_spks = st.spending_window_spks_for();
    let mlkem_secrets = mlkem_secrets_for(st.ident.as_ref().unwrap(), st.keys.pq_imported.as_ref());
    let n = bundle.notes_onchain.len();
    let applied = match &keyed {
        Some(identity) => st.store.as_mut().unwrap().apply_bundle(
            &bundle,
            identity,
            network,
            &notebook_spks,
            &spending_window_spks,
            &mlkem_secrets,
        ),
        None => st.store.as_mut().unwrap().apply_bundle_watch(
            &bundle,
            &output_x,
            network,
            &notebook_spks,
            &spending_window_spks,
        ),
    };
    let page_stats = match applied {
        Ok(s) => s,
        Err(e) => {
            // Never seen in practice (a partial bundle is the same shape a
            // full one already applies successfully) — logged rather than
            // silently swallowed so a real regression doesn't vanish.
            println!("cb: refresh page-err={e}");
            return;
        }
    };
    // Folded into the terminal `cb: refresh … new=` line by apply_refresh_result.
    st.scan_partial_new += page_stats.notes_new;
    println!("cb: refresh page={page_num} txs={n} address={}", &address[..12.min(address.len())]);
    st.update_home_notes();
}

/// The UI-thread half of [`refresh_async`]: identical bookkeeping to the
/// synchronous [`refresh`], fed from the worker's result. Moved out of
/// `apply_refresh_results` (U5) — same body, applied to one already-owned
/// result instead of a freshly-drained `Vec`.
pub fn apply_refresh_result(&mut self, r: RefreshResult) {
    let st = self;
    // Releases its scan-gate slot BEFORE the staleness guard, or a
    // stale-dropped scan would wedge the gate.
    st.scan_gate.drain_notebook();
    st.update_scan_gate();
    if st.ident.as_ref().map(|i| i.address.as_str()) != Some(r.address.as_str()) {
        println!("cb: refresh stale-drop address={}", &r.address[..12.min(r.address.len())]);
        return;
    }
    let Some(bundle) = r.bundle else {
        // Stats pre-check short-circuit: nothing moved on-chain or in
        // the mempool since the stamped fingerprint — no bundle was
        // fetched, the store is already current. Fees/USD are no
        // longer fetched here at all (network-efficiency, 2026-07-23)
        // — the fee-showing screens fetch them lazily on open.
        println!("cb: refresh unchanged");
        // U7: still a measured number (the one `/address/:a` precheck
        // request), not a hand-typed constant — see `RefreshResult::paths`.
        println!(
            "cb: refresh paths={} pages={} address={}",
            r.paths,
            r.pages,
            &r.address[..12.min(r.address.len())]
        );
        st.last_scan_paths = Some((r.paths, r.pages));
        // "Unchanged" means the stamp equals what this scan just read.
        let stats = st.store.as_ref().and_then(|s| s.addr_stats.clone());
        st.mark_notebook_coins(true, stats.as_ref());
        st.set_sync_status(crate::copy::UP_TO_DATE);
        st.update_home();
        return;
    };
    st.apply_active_bundle(bundle, &r.statuses, &r.dropped_lookup, &r.dropped_unspent, r.new_stats);
    // U7 (`plans/PLAN-graffito-history-scaling.md`): right after the
    // `cb: refresh notes=…` line `apply_active_bundle` just printed (never
    // touch that line's wording/count) — a regression back to O(N) request
    // paths per scan must show up as a NUMBER here, never as a timeout
    // (`regtest-hides-cost-bugs`). Printed unconditionally (even if the
    // apply itself failed and logged `cb: refresh err=…`/`copy::apply_failed`
    // instead) since the request count is about the NETWORK cost of this
    // scan, independent of whether the store apply succeeded.
    println!(
        "cb: refresh paths={} pages={} address={}",
        r.paths,
        r.pages,
        &r.address[..12.min(r.address.len())]
    );
    st.last_scan_paths = Some((r.paths, r.pages));
    if st.view.ui.screen == Route::PayFrom {
        st.update_funding_screen_ui();
        st.log_funding_refresh();
        // A landed notebook rescan must repaint the (now possibly
        // independently expanded) Notebook panel, not just the row's
        // summary balance — independent-expand rework, 2026-07-18.
        st.update_payfrom_panels();
    }
    if st.view.ui.screen == Route::Compose {
        st.view.ui.pay_from_balance = st.balance_text_for(st.view.ui.pay_from.as_str()).into();
    }
    if st.view.ui.screen == Route::Sweep {
        st.update_sweep_screen(); // the estimate prices this notebook's coins
    }
}

/// The UI-thread half of [`wallet_stores_refresh_async`]: applies the
/// snapshot-time-active notebook's slice via [`apply_active_bundle`] (same
/// as a single-notebook `refresh_async`) and every OTHER active notebook's
/// bundle via [`apply_bundle_to_notebook_file`] (disk-only, no live-view
/// side effects — matches the old synchronous `refresh_wallet_stores`).
/// The final `cb: refresh-coins|refresh-notebooks notebooks=<n>` count
/// always adds 1 for the snapshot-time-active notebook, matching the old
/// handlers' `scanned + 1` — unconditionally, even if its own fetch failed
/// (that failure already surfaced via `apply_active_bundle`'s status/err
/// line and the plain `cb: refresh err=…`).
pub fn apply_wallet_stores_refresh_result(&mut self, r: WalletStoresRefreshResult) {
    let st = self;
    st.scan_gate.set_wallet_stores(false);
    st.update_scan_gate();
    let label = r.purpose.label();
    if st.notebooks_fp8.as_deref() != Some(r.fp8.as_str())
        || st.network != r.network
        || st.account != r.account
    {
        println!("cb: {label} stale-drop");
        // Its progress goes; a failure on screen is a newer scan's.
        if st.view.ui.screen != Route::Settings && !st.managing_contacts() && !crate::copy::is_sync_failure(&st.view.ui.status) {
            st.view.ui.status = "".into();
        }
        st.settle_settings_status();
        return;
    }
    // Taproot change-chain coins (unit 3): folds into the SAME (fp8,
    // network, account) staleness guard above — no separate guard
    // needed. On error, leave `st.change_coins` at its last-known value
    // (same "don't clobber on failure" rule the spending scan uses)
    // rather than blanking a screen the user is actively looking at.
    st.coins_known.change = r.change.is_ok();
    match &r.change {
        Ok(coins) => {
            println!("cb: change-coins n={}", coins.len());
            st.change_coins = coins.clone();
            // Stamp the context so activate() knows these coins belong to
            // the CURRENT (fp8, network, account) and may survive a
            // same-context notebook switch (unit 7 fix).
            st.change_coins_ctx = Some((r.fp8.clone(), r.network, r.account));
        }
        Err(e) => println!("cb: change-scan err={e}"),
    }
    let failed = r.results.iter().find_map(|n| n.bundle.as_ref().err()).or(r.change.as_ref().err()).cloned();
    // The open notebook's results were fetched but could not be used.
    let mut not_applied = false;
    // What this screen shows, before a result is applied and says its own.
    let shown = st.view.ui.status.clone();
    let material =
        st.seed_for("scan-results").and_then(|m| parse_key_material(&m, st.network).ok());
    let notebook_spks = st.notebook_spks_for();
    // Spending-self-notes fix (Unit A): derived ONCE for this whole
    // wallet-wide pass and reused across every notebook below — the
    // spending wallet is account-level, so re-deriving per notebook
    // would repeat the same ~2×upto secp derivations for nothing.
    let spending_window_spks = st.spending_window_spks_for();
    let now_active_addr = st.ident.as_ref().map(|i| i.address.clone());
    let mut scanned = 0usize;
    // Without the seed: new notes that wait for it, and notebooks that got nothing.
    let (mut sealed, mut left_out) = (0usize, 0usize);
    for nr in &r.results {
        // The snapshot-time-active notebook applies to the LIVE store
        // only if it's STILL the active one — a notebook switch mid-
        // scan (same account, so the coarse guard above passed) must
        // never misapply a stale bundle onto whatever's open now.
        let is_live_current = r.current_index == Some(nr.index)
            && r.current_address.is_some()
            && now_active_addr.as_deref() == r.current_address.as_deref();
        if is_live_current {
            st.apply_active_bundle(nr.bundle.clone(), &r.current_statuses, &r.current_dropped_lookup, &r.current_dropped_unspent, // The wallet-wide refresh doesn't stats-pre-check (yet)
                // — leave the store's fingerprint stamp alone.
                None, );
            let said = if st.managing_contacts() { &st.contacts_scan_failed } else { &st.view.ui.status };
            not_applied = nr.bundle.is_ok() && crate::copy::is_notes_sync_failure(said);
        } else if let Ok(bundle) = &nr.bundle {
            match st.apply_bundle_to_notebook_file(material.as_ref(), &notebook_spks, &spending_window_spks, nr.index, bundle) {
                Some(n) => (scanned, sealed) = (scanned + 1, sealed + n),
                None => left_out += usize::from(material.is_none()),
            }
        }
    }
    scanned += 1; // the snapshot-time-active notebook, unconditionally
    println!("cb: {label} notebooks={scanned}");
    let needs_unlock = sealed + left_out > 0;
    if needs_unlock {
        println!("cb: {label} locked notes={sealed} notebooks={left_out}");
    }
    let says_unlock = needs_unlock && failed.is_none() && !not_applied;
    // From the new list no old notebook can be opened, so it does not say to.
    let no_way = says_unlock && st.view.ui.screen == Route::NbkList;
    if (!st.shows_wallet_scan_result() || no_way) && !st.managing_contacts() {
        // The user has moved on: this screen keeps its own status. The scan's
        // progress goes, and with a good scan the failure of an older one. On the
        // new list also with one that only lacks an unlock: it was answered.
        let good = failed.is_none() && !not_applied && (!needs_unlock || no_way);
        let over = shown == crate::copy::SYNCING || (good && crate::copy::is_notes_sync_failure(&shown));
        st.view.ui.status = if over { "".into() } else { shown };
    } else if says_unlock {
        st.set_sync_status(crate::copy::NOTES_NEED_UNLOCK);
    } else if !not_applied {
        st.end_wallet_sync_status(failed.as_deref());
    }
    // Repaint the Coins screen/card regardless of which ↻ kicked this
    // scan off — `update_wallet_coins` is a pure re-derive from `st`
    // (no side effects), and the change coins it now folds in just
    // landed above.
    st.update_wallet_coins();
    match r.purpose {
        WalletStoresPurpose::Coins => {
            if st.spending_capable
                && st.store.as_ref().map(|s| s.spending.enabled).unwrap_or(false)
            {
                st.spending_scan_async(SPENDING_GAP_SHALLOW, SpendingScanStart::AfterNotebooks);
            }
            st.refresh_compose();
        }
        WalletStoresPurpose::Notebooks => st.update_notebook_list(),
    }
    // The estimate prices these coins (the change chain included): repaint it,
    // as the spending scan does, or it keeps the set from before the scan.
    if st.view.ui.screen == Route::Sweep {
        st.update_sweep_screen();
    }
}

/// Network-efficiency (2026-07-23): `st.fees`/`st.usd` are read ONLY by the
/// fee-showing screens — compose (6), sweep/consolidate (16), pay-from
/// (20), and the Speed-up/bump dialogs — never by the notebook/spending
/// scan path. Call this at the START of every callback that opens one of
/// those screens; a call within ~60s of the last successful fetch is a
/// free cache hit (`fees_fetched_at`).
///
/// ASYNC (2026-12-17, shell-thread freeze on Compose open): the two GETs run
/// on a worker, coalesced to ONE in flight, and [`apply_fees_result`] repaints
/// whatever screen is current when they land. Until then `st.fees` keeps
/// whatever it was (None on a cold start), and every money action that needs
/// a rate is gated by [`fees_gate_blocks`] — nothing is built, signed or
/// broadcast at a fallback rate the old synchronous fetch would not have
/// used. A failed fetch keeps the gate closed (visible status) until a retry
/// (re-opening the screen) lands or the user picks a custom rate.
pub fn refresh_fees_price(&mut self) {
    let st = self;
    if let Some(t) = st.fees_fetched_at {
        if t.elapsed() < std::time::Duration::from_secs(60) {
            return;
        }
    }
    if st.fees_inflight.is_some() {
        match st.fees_inflight_since {
            Some(t) if t.elapsed() > FEES_FETCH_DEADLINE => {
                println!("cb: fees inflight abandoned gen={:?}", st.fees_inflight);
                st.fees_inflight = None;
            }
            _ => return,
        }
    }
    let Some(base) = st.base_url() else { return };
    let network = st.network;
    let creds = st.core_rpc_creds_for(&base, network);
    st.fees_fetch_gen += 1;
    let gen = st.fees_fetch_gen;
    st.fees_inflight = Some(gen);
    st.fees_inflight_since = Some(std::time::Instant::now());
    let poster = st.poster.clone();
    std::thread::spawn(move || {
        let _net_guard = NetOpGuard::new(poster.clone());
        let result = match open_client(&base, network, creds) {
            Ok(client) => FeesResult {
                fees: client.fee_rates().map_err(|e| e.to_string()),
                usd: client.btc_usd().map_err(|e| e.to_string()),
            },
            Err(e) => FeesResult { fees: Err(e.to_string()), usd: Err(e.to_string()) },
        };
        post(&poster, move |st| st.apply_fees_result(gen, base, network, result));
    });
}

/// True when a money action that prices off the fee rates must wait: no
/// rate has ever been fetched this session (`st.fees` is None), a node is
/// configured (without one nothing can be broadcast anyway), and the open
/// screen's rate is not the user's own custom one (a typed rate needs no
/// fetch).
pub fn fees_gate_blocks(&self) -> bool {
    let custom = match self.view.ui.screen {
        Route::Sweep => self.view.sweep.sweep_tier == 3,
        _ => self.view.compose.fee_tier == 3,
    };
    self.fees.is_none() && self.base_url().is_some() && !custom
}

/// The Sign-side check: refuse (status + log) while [`fees_gate_blocks`].
/// Called next to every scan-freshness check on a money action; also kicks a
/// retry when the last fetch failed and nothing is in flight.
pub fn fees_gate_refuses(&mut self, kind: &str) -> bool {
    if !self.fees_gate_blocks() {
        return false;
    }
    println!("cb: fees-gate blocked kind={kind}");
    self.view.ui.status = self.fees_gate_status().into();
    self.refresh_fees_price();
    true
}

/// Push the gate to the UI (`ui.fees_pending`); called on every publish.
pub fn update_fees_gate(&mut self) {
    // Rates cached for another node or network are not this node's: drop
    // them (and the 60 s cache stamp) so the gate waits for this node's.
    let here = self.base_url().map(|b| (self.network, b));
    if self.fees_node.is_some() && self.fees_node != here {
        println!("cb: fees node-changed, dropping cached rates");
        self.fees = None;
        self.fees_node = None;
        self.fees_fetched_at = None;
        self.fees_failed = false;
        self.fees_no_estimate = false;
    }
    // Nothing else may start a fetch once a node appears (screens only
    // prefetch on open, and a disabled button can't tap the retry), so a
    // gate that is waiting with nothing in flight starts one itself. Not
    // after a failure: that retries on the user's tap, never in a loop.
    if self.fees_gate_blocks() && self.fees_inflight.is_none() && !self.fees_failed {
        self.refresh_fees_price();
    }
    // Only a fetch still LOADING disables the UI buttons. After a FAILED
    // fetch the gate stays closed (`fees_gate_refuses` says so plainly and
    // kicks a retry) but the button must stay tappable — a disabled button
    // could never reach that retry.
    let blocked = self.fees_gate_blocks() && !(self.fees_failed && self.fees_inflight.is_none());
    if blocked != self.view.ui.fees_pending {
        println!("cb: fees-gate pending={blocked}");
        self.view.ui.fees_pending = blocked;
    }
}

/// Status line for a money action that was refused by the fee gate.
pub fn fees_gate_status(&self) -> &'static str {
    if self.fees_failed && self.fees_inflight.is_none() {
        "couldn't load fee rates — enter a custom rate or try again"
    } else {
        "loading fee rates — one moment"
    }
}

/// Apply a finished [`refresh_fees_price`] fetch on the shell thread. A stale
/// generation, or a result for a node/network the user has since switched
/// away from, is dropped. Re-derives every tier-derived rate field and
/// repaints the open fee screen.
pub fn apply_fees_result(&mut self, gen: u64, base: String, network: Network, r: FeesResult) {
    let st = self;
    if st.fees_inflight != Some(gen) {
        println!("cb: fees stale-drop");
        return;
    }
    st.fees_inflight = None;
    if st.network != network || st.base_url().as_deref() != Some(base.as_str()) {
        println!("cb: fees stale-drop (node changed)");
        st.fees_fetched_at = None;
        return;
    }
    match r.fees {
        Ok(mut f) => {
            // (c) The node ANSWERED but has no usable estimate (all-zero
            // `FeeRates`, e.g. a fresh Core node): the rates are KNOWN at the
            // minimum relay rate — never a gate, and never silent.
            let none = [f.fastest, f.half_hour, f.hour, f.economy].iter().all(|r| !(*r > 0.0));
            if none {
                f.fastest = MIN_RELAY_SAT_VB;
                f.half_hour = MIN_RELAY_SAT_VB;
                f.hour = MIN_RELAY_SAT_VB;
                f.economy = MIN_RELAY_SAT_VB;
                f.minimum = MIN_RELAY_SAT_VB;
            }
            st.fees_no_estimate = none;
            println!("cb: fees ok hour={} no_estimate={none}", f.hour);
            st.fees = Some(f);
            st.fees_failed = false;
            st.fees_node = Some((network, base.clone()));
            st.fees_fetched_at = Some(std::time::Instant::now());
        }
        Err(e) => {
            println!("cb: fees err={e}");
            st.fees_failed = true;
        }
    }
    // A personal Bitcoin Core / Electrum node has no price oracle —
    // `btc_usd()` errors by construction. That Err must CLEAR any USD price
    // left over from a prior Esplora session (see the compose.rs fiat doc).
    match r.usd {
        Ok(usd) => st.usd = usd,
        Err(_) => st.usd = None,
    }
    st.fees_landed();
}

/// Everything that must follow new fee rates (or a failed fetch): restamp
/// the tier-derived rate fields (Custom is never touched), repaint the open
/// fee screen, open a deferred Speed-up, and say plainly when there are
/// still no rates.
pub fn fees_landed(&mut self) {
    let st = self;
    if let Some(f) = st.fees.clone() {
        let pick = |tier: i32| match tier {
            0 => f.economy,
            2 => f.fastest,
            _ => f.hour,
        }
        .max(1.0);
        let t = st.view.compose.fee_tier;
        if t != 3 {
            st.view.compose.rate_text = format!("{}", pick(t)).into();
        }
        let t = st.view.sweep.sweep_tier;
        if t != 3 {
            st.view.sweep.sweep_rate_text = format!("{}", pick(t)).into();
        }
    }
    match st.view.ui.screen {
        Route::Compose | Route::PayFrom | Route::FundingWallets => st.refresh_compose(),
        Route::Sweep => st.update_sweep_screen(),
        _ => {}
    }
    if let Some((ref_id, is_note, origin)) = st.bump_after_fees.take() {
        if st.fees.is_some() && st.view.ui.screen == origin {
            st.on_act_bump_open(ref_id, is_note);
        } else if st.fees.is_none() && st.view.ui.screen == origin {
            st.view.ui.status = "couldn't load fee rates — try Speed up again".into();
        }
    }
    let on_fee_screen =
        matches!(st.view.ui.screen, Route::Compose | Route::PayFrom | Route::Sweep | Route::Coins);
    if st.fees.is_none() && st.fees_failed && on_fee_screen {
        st.view.ui.status = st.fees_gate_status().into();
    } else if st.fees.is_some() && on_fee_screen {
        let cur = st.view.ui.status.as_str();
        if st.fees_no_estimate {
            // Say it plainly, but never over some other message.
            if cur.is_empty() || cur.starts_with("couldn't load fee rates") || cur.starts_with("loading fee rates") {
                st.view.ui.status = FEES_NO_ESTIMATE_STATUS.into();
            }
        } else if cur.starts_with("couldn't load fee rates") || cur == FEES_NO_ESTIMATE_STATUS {
            st.view.ui.status = "".into();
        }
    }
    st.update_fees_gate();
}

/// Kick off a spending-wallet coin scan on a worker thread (funding-
/// unification M3) — never block the UI thread with the chain call. A
/// no-op when the identity can't derive a spending wallet, or none is
/// configured (no node). Results land through [`SpendingRefreshResult`] +
/// [`post`], exactly like [`refresh_async`].
///
/// Also goes through the [`SCAN_LANE`] queue (2026-07-21) keyed
/// `spscan/<fp8>/<network>/<account>` — a SECOND, general layer behind
/// the `scan_gate.spending_busy()` early-return above. That early-return
/// stays because it covers the wider enqueue→apply window (a scan that
/// already landed on the worker thread but hasn't finished applying on
/// the UI thread yet); the lane additionally serializes/coalesces at
/// admission time the same way every other scan class does. Gate-counter
/// increment + status only fire when [`scan_lane_submit`] returns `true`.
pub fn spending_refresh_async(&mut self) {
    let st = self;
    st.spending_scan_async(SPENDING_GAP_SHALLOW, SpendingScanStart::Direct);
}

/// Manual "Scan for existing funds…" deep scan (network-efficiency
/// follow-up, 2026-07-23): the automatic scan above now walks a SHALLOW
/// gap-3 range (the app's own usage is sequential, so a small look-ahead
/// past the last handed-out index is enough) — but a seed that was heavily
/// used in ANOTHER BIP-84 wallet before this app ever touched it could have
/// funds sitting beyond that reach. This is the on-demand full gap-20
/// discovery pass for that case: same worker-thread / scan-lane / gate /
/// apply path as [`spending_refresh_async`], only the gap differs.
pub fn spending_scan_deep_async(&mut self) {
    let st = self;
    println!("cb: spending-scan-deep");
    st.spending_scan_async(SPENDING_GAP_DEEP, SpendingScanStart::Direct);
}

pub fn spending_scan_async(&mut self, gap: u32, start: SpendingScanStart) {
    let st = self;
    if !st.spending_capable {
        return;
    }
    // Never scan the spending wallet while it's DISABLED (Sal 2026-07-22). It's
    // opt-in (default OFF) and its coins are never shown when off, so scanning
    // it is pure waste — and on mainnet the gap-walk + coin scan against the
    // public esplora is a ~120-request burst that throttles and fails ("spending
    // wallet scan failed" on a fresh mainnet import). The enable toggle
    // (`on_set_spending`) flips `enabled` BEFORE its own kick, and every other
    // caller that should scan (sweep-open, spending ↻) already runs only when
    // enabled, so the enable→scan path is unaffected.
    if !st.store.as_ref().map(|s| s.spending.enabled).unwrap_or(false) {
        println!("cb: spending-refresh skipped=disabled");
        return;
    }
    // Coalesce (2026-07-21, first slice of the deferred operation queue):
    // the spending wallet is ONE tree per (identity, network, account) — a
    // second concurrent scan of it can only return the same view, and the
    // kick sources compound (↻ refreshes, sweep-open, compose CHANGE 5,
    // the wallet-stores apply): without this, a burst queued DOZENS of
    // identical ~80-request walks on a slow node and held the scan gate
    // closed for minutes. If a kick races an identity/account switch, the
    // in-flight scan stale-drops on apply, which starts the scan that the
    // kick asked for (`spending_scan_joined`).
    if st.scan_gate.spending_busy() {
        println!("cb: spending-refresh coalesced");
        // The running scan may have kept quiet about itself; this caller's does not.
        if st.spending_scan_follows || crate::copy::is_notes_sync_failure(&st.view.ui.status) {
            st.show_spending_scan(start);
        }
        st.spending_scan_follows &= start == SpendingScanStart::AfterNotebooks;
        st.join_spending_scan(gap, start);
        return;
    }
    let Some(source) = st.wallet_public().and_then(|w| w.spending.clone()) else { return };
    let Some(base) = st.base_url() else { return };
    let network = st.network;
    let account = st.account;
    let Some(fp8) = st.notebooks_fp8.clone() else { return };
    let key = format!("spscan/{fp8}/{}/{account}", network.as_str());
    let creds = st.core_rpc_creds_for(&base, network);
    let core_watch = st.core_rpc_watch.clone();
    let weak = st.poster.clone();
    let job = move || {
        let _net_guard = NetOpGuard::new(weak.clone());
        let client = open_client_watched(&base, network, creds, &core_watch).map_err(|e| e.to_string());
        // ONE merged walk (network-efficiency, 2026-07-23): `scan_funding`
        // now reports used addresses (receive AND change — so OWN-detection
        // on rescan covers coins this app never explicitly "handed out",
        // e.g. an address funded before the app ever showed it) AND
        // spendable coins in the same pass — no separate `discover_spending`
        // gap-walk needed. `gap` is SPENDING_GAP_SHALLOW for the automatic
        // scan or SPENDING_GAP_DEEP for the manual deep scan.
        let scan = client.and_then(|c| c.scan_funding(&source, gap).map_err(|e| e.to_string()));
        let r = SpendingRefreshResult { fp8, network, account, scan };
        post(&weak, move |st| st.apply_spending_refresh_result(r));
    };
    if scan_lane_submit(key, job) {
        st.show_spending_scan(start);
        st.spending_scan_follows = start == SpendingScanStart::AfterNotebooks;
        st.scan_gate.admit_spending();
        st.update_scan_gate();
    }
}

/// Remember a request that joins the running scan. Several for one wallet
/// count as one: the deepest, and shown if any of them is.
fn join_spending_scan(&mut self, gap: u32, start: SpendingScanStart) {
    let Some(fp8) = self.notebooks_fp8.clone() else { return };
    let mut joined = JoinedSpendingScan { fp8, network: self.network, account: self.account, gap, start };
    if let Some(before) = self.spending_scan_joined.take() {
        if (&before.fp8, before.network, before.account) == (&joined.fp8, joined.network, joined.account) {
            joined.gap = joined.gap.max(before.gap);
            if before.start == SpendingScanStart::Direct {
                joined.start = before.start;
            }
        }
    }
    self.spending_scan_joined = Some(joined);
}

/// The scan that ended was another wallet's. If the current one asked for a
/// scan meanwhile, start it now: the gate slot is free, and it is the one scan
/// that joining held back. A status that has replaced the progress text stays,
/// and without a running scan the progress text goes.
fn after_stale_spending_scan(&mut self, joined: Option<JoinedSpendingScan>) {
    let shown = self.view.ui.status.clone();
    if let Some(j) = joined {
        if self.notebooks_fp8.as_ref() == Some(&j.fp8) && self.network == j.network && self.account == j.account {
            self.spending_scan_async(j.gap, j.start);
            if !shown.is_empty() {
                self.view.ui.status = shown;
            }
        }
    }
    if !self.scan_gate.spending_busy() && self.view.ui.status == crate::copy::SCANNING_SPENDING {
        self.view.ui.status = "".into();
    }
}

/// Set `spending_source` on demand from the wallet's public data. The
/// descriptor needs no network scan — it was only ever populated by
/// [`apply_spending_refresh_result`], which made scan-independent flows
/// ("Sweep notebook funds here", spending consolidate — both only need the
/// descriptor + a store index) fail with "not scanned yet" when tapped
/// before a fresh session's first scan landed.
pub fn ensure_spending_source(&mut self) {
    let st = self;
    if st.spending_source.is_some() || !st.spending_capable {
        return;
    }
    st.spending_source = st.wallet_public().and_then(|w| w.spending.clone());
}

/// The UI-thread half of [`spending_refresh_async`]: cache the coins +
/// source, log the result, and repaint every screen that shows the
/// spending wallet (Settings card, compose picker, Coins segment).
pub fn apply_spending_refresh_result(&mut self, r: SpendingRefreshResult) {
    let st = self;
    // Release the scan-gate slot BEFORE the staleness guard — a
    // stale-dropped scan must not wedge the gate closed.
    st.scan_gate.drain_spending();
    st.update_scan_gate();
    let quiet = std::mem::take(&mut st.spending_scan_follows) && !st.shows_wallet_scan_result() && !st.managing_contacts();
    let joined = st.spending_scan_joined.take();
    if st.notebooks_fp8.as_deref() != Some(r.fp8.as_str())
        || st.network != r.network
        || st.account != r.account
    {
        println!("cb: spending-refresh stale-drop");
        st.after_stale_spending_scan(joined);
        return;
    }
    st.coins_known.spending = r.scan.is_ok();
    match r.scan {
        Ok(scan) => {
            // Discovery bookkeeping (used addresses + next indexes) comes
            // from the SAME merged scan now (network-efficiency merge,
            // 2026-07-23) — apply it before the coins, same order the old
            // separate discovery step ran in.
            if let Some(store) = st.store.as_mut() {
                store.spending_apply_discovery(
                    scan.used.clone(),
                    scan.next_receive_index,
                    scan.next_change_index,
                );
            }
            st.save_spending();
            st.spending_coins = scan.utxos;
            st.spending_source = st.wallet_public().and_then(|w| w.spending.clone());
            st.save_store();
            st.spending_scanned = true;
            let balance: u64 = st.spending_coins.iter().map(|c| c.value).sum();
            println!("cb: spending-refresh utxos={} balance={balance}", st.spending_coins.len());
            // A direct scan's progress has replaced an older notebook failure
            // (`show_spending_scan`): one on screen now is newer, or was kept.
            if quiet {
                st.end_quiet_spending_scan(true);
            } else if !crate::copy::is_notes_sync_failure(&st.view.ui.status) {
                st.set_sync_status(crate::copy::SPENDING_SCANNED);
            }
        }
        Err(e) => {
            println!("cb: spending-refresh err={e}");
            if quiet {
                st.end_quiet_spending_scan(false);
            } else {
                st.set_sync_status(&st.spending_scan_failed(&e));
            }
        }
    }
    st.update_spending_ui();
    if st.view.ui.screen == Route::Sweep && st.view.ui.sweep_kind.clone() == "sweep" {
        // A wallet-sweep preview computed before the scan landed shows
        // notebook coins only (Sal 2026-07-17) — recompute it so the
        // spending coins join the inputs summary and fee preview.
        st.update_sweep_screen();
    }
    if st.view.ui.screen == Route::Compose {
        // CHANGE 5: a user already sitting on compose when the scan
        // lands sees the default upgrade to "spending" too — but only
        // absent an explicit pick this session (payfrom_manual).
        if !st.payfrom_manual && st.view.ui.pay_from.clone() != "spending" {
            st.resolve_payfrom_default();
        }
        if st.view.ui.pay_from.clone() == "spending" {
            st.refresh_compose();
        }
    }
    if st.view.ui.screen == Route::PayFrom {
        st.log_funding_refresh();
        // funding-unification UI rework: a landed scan must repaint the
        // Spending panel (independent-expand rework, 2026-07-18: it now
        // reads its own `sp-panel-coins`/`sp-panel-title`, not the
        // legacy singular `spend-coins`/`spend-title` — those stay
        // driven by whichever source is `payfrom_active_source`), or the
        // panel shows stale "0 coins" under a since-scanned wallet.
        st.refresh_compose();
        st.update_payfrom_panels();
    }
}

/// Populate every spending-wallet-facing property: the Settings card
/// (capability/enabled/balance/next-receive QR), the compose picker's
/// subtitle, and the Coins screen's "spending" segment rows. Cheap local
/// derivation only — no chain call (callers that need fresh data call
/// [`spending_refresh_async`] first).
pub fn update_spending_ui(&mut self) {
    let st = self;
    st.update_needs_funding();
    st.view.ui.spending_capable = st.spending_capable;
    let enabled = st.store.as_ref().map(|s| s.spending.enabled).unwrap_or(false);
    st.view.ui.spending_enabled = enabled;
    if !st.spending_capable {
        st.view.pay_from.spending_summary = "".into();
        st.view.ui.spending_balance_line = "".into();
        st.view.settings.spending_address = "".into();
        st.view.settings.spending_qr = Default::default();
        st.view.coins.spending_coins_list = Vec::new();
        return;
    }
    let n = st.spending_coins.len();
    let total: u64 = st.spending_coins.iter().map(|c| c.value).sum();
    if !st.spending_scanned {
        st.view.pay_from.spending_summary = if enabled { "tap to scan…".to_string() } else { String::new() }.into();
        st.view.ui.spending_balance_line = "not scanned yet — tap refresh".into();
    } else {
        let line = format!("{} sats · {n} coin{}", commas(total), if n == 1 { "" } else { "s" });
        st.view.pay_from.spending_summary = line.clone().into();
        st.view.ui.spending_balance_line = line.into();
    }
    if let (Some(src), Some(store)) = (st.spending_source.as_ref(), st.store.as_ref()) {
        if let Ok(d) = src.derive(0, store.spending.next_receive) {
            st.view.settings.spending_address = d.address.clone().into();
            st.view.settings.spending_qr = qr::qr_matrix(&d.address.to_uppercase());
        }
    }
    let exb = st.explorer_base();
    let _ = exb; // per-coin explorer link not shown here — status is enough
    let rows: Vec<crate::SpendingCoinItem> = st
        .spending_coins
        .iter()
        .map(|c| crate::SpendingCoinItem {
            address: short_addr(&c.address).into(),
            value: c.value.to_string().into(),
            status: if c.confirmed { "confirmed" } else { "unconfirmed" }.into(),
        })
        .collect();
    st.view.coins.spending_coins_list = rows;
}
}

#[cfg(test)]
mod epoch_tests {
    use super::*;

    // One lock for every test that empties the shared queue.
    use super::super::funding_activation_tests::LOCK;

    fn state(epoch: u64) -> State {
        let mut st = State::stub(
            Arc::new(crate::TestHost::new()),
            Network::Regtest,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );
        st.poster = Poster::with_epoch(Arc::new(|| {}), epoch);
        st
    }

    #[test]
    fn a_panicking_job_does_not_discard_the_rest_of_the_batch() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = take_all();
        let mut st = state(9);
        let p = st.poster.clone();
        let ran = Arc::new(AtomicBool::new(false));
        let r = ran.clone();
        post(&p, |_| panic!("job throws"));
        post(&p, move |_| r.store(true, Ordering::SeqCst));
        st.drain_pending_isolated(&mut |_| {}, &mut |_| {});
        assert!(ran.load(Ordering::SeqCst), "the job behind the panicking one never ran");
    }

    #[test]
    fn the_slint_drain_stays_fail_stop() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = take_all();
        let mut st = state(11);
        let p = st.poster.clone();
        post(&p, |_| panic!("job throws"));
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| st.drain_pending(&mut |_| {}, &mut |_| {})));
        assert!(r.is_err(), "drain_pending swallowed a job panic");
        let _ = take_all();
    }

    #[test]
    fn a_dead_drivers_queued_scan_key_does_not_absorb_the_next_submission() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        scan_lane_clear_queued();
        let (hold_tx, hold_rx) = std::sync::mpsc::channel::<()>();
        let (started_tx, started_rx) = std::sync::mpsc::channel::<()>();
        // A runs a blocker, then queues the keyed job behind it.
        assert!(scan_lane_submit("blocker".into(), move || {
            started_tx.send(()).unwrap();
            let _ = hold_rx.recv();
        }));
        started_rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        let a_ran = Arc::new(AtomicBool::new(false));
        let ar = a_ran.clone();
        assert!(scan_lane_submit("nbscan/x".into(), move || ar.store(true, Ordering::SeqCst)));
        // Same key while queued coalesces: that is the bug's mechanism.
        assert!(!scan_lane_submit("nbscan/x".into(), || {}));
        // A dies.
        scan_lane_clear_queued();
        // B submits the same key: admitted, and it runs.
        let (b_tx, b_rx) = std::sync::mpsc::channel::<()>();
        assert!(scan_lane_submit("nbscan/x".into(), move || b_tx.send(()).unwrap()));
        hold_tx.send(()).unwrap();
        b_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("B's job never ran");
        assert!(!a_ran.load(Ordering::SeqCst), "A's cleared job ran");
    }

    #[test]
    fn a_job_from_a_dead_epoch_is_dropped_and_leaves_the_scan_gate_alone() {
        let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let _ = take_all();
        let mut st = state(7);
        st.scan_gate.admit_notebook();
        st.update_scan_gate();
        assert!(st.scan_gate.busy());
        let stale = Poster::with_epoch(Arc::new(|| {}), 3);
        let live = st.poster.clone();
        // The stale worker's completion would release the gate...
        post(&stale, |s| {
            s.scan_gate.drain_notebook();
            s.update_scan_gate();
        });
        st.drain_pending(&mut |_| {}, &mut |_| {});
        assert!(st.scan_gate.busy(), "a dead epoch's job released the live gate");
        // ...while the same job from the live epoch does.
        post(&live, |s| {
            s.scan_gate.drain_notebook();
            s.update_scan_gate();
        });
        st.drain_pending(&mut |_| {}, &mut |_| {});
        assert!(!st.scan_gate.busy());
    }
}
