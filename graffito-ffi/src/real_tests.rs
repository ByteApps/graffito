//! Real-mode tests: a recording `PlatformHost`, a temp data dir and the
//! repo's test hooks (`APP_KEY`, `GRAFFITO_KEYCHAIN_MEMORY`), never the
//! production keychain and never a public node (`offline`). The shell's
//! worker queue is process-wide, so the tests take one lock and run one real
//! app at a time. They assert on states and call counts, never on elapsed time.

use super::*;
use graffito_shell::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};
use std::thread::{self, ThreadId};
use std::time::{Duration, Instant};

#[path = "away_tests.rs"]
mod away;
#[path = "ask_to_unlock_tests.rs"]
mod ask_to_unlock;
#[path = "replace_key_tests.rs"]
mod replace_key;

static REAL_LOCK: Mutex<()> = Mutex::new(());

/// The in-memory test keychain, and only that. `GRAFFITO_KEYCHAIN_MEMORY` is
/// honoured only while the platform's test hooks are on (debug, or the
/// `test-hooks` feature); in a build without them (`--release`) every
/// keychain call below would reach the developer's REAL keychain, so this
/// panics first. Every direct keychain call in this file goes through it.
fn memory_keychain() {
    assert!(
        graffito_platform::test_hooks_enabled(),
        "real_tests need the platform test hooks (a debug build or --features test-hooks): \
         without them the keychain calls here would reach the real keychain"
    );
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
}

fn mem_store_key(secret: &str) {
    memory_keychain();
    graffito_platform::keychain::store_secret_protected("identity-key", secret, false).expect("memory keychain");
}

fn mem_load_key() -> Option<String> {
    memory_keychain();
    graffito_platform::keychain::load_secret_protected("identity-key", "test")
        .expect("memory keychain")
        .map(|s| s.to_string())
}

fn mem_delete_key() {
    memory_keychain();
    graffito_platform::keychain::delete_secret("identity-key").expect("memory keychain");
}
static DIRS: AtomicUsize = AtomicUsize::new(0);

/// The public BIP-39 test vector. Not a real key.
const TEST_WORDS: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

#[derive(Default)]
struct RecHost {
    calls: Mutex<Vec<String>>,
    clipboard: Mutex<Option<String>>,
    /// `authenticate` answers "not verified".
    refuses: std::sync::atomic::AtomicBool,
    /// Runs while the next `authenticate` is up, and answers it.
    during_check: Mutex<Option<Box<dyn FnOnce() -> bool + Send>>>,
    /// What `pick_secret_file` returns once.
    secret_pick: Mutex<Option<PickedSecret>>,
    /// Content handed to `save_secret_file` (for the no-temp-copy check).
    saved_secret: Mutex<Vec<(String, String)>>,
    /// `pick_file` announces itself on `.0` and parks until `.1` fires.
    park: Mutex<Option<(Sender<()>, std::sync::mpsc::Receiver<()>)>>,
    /// `set_secure_screen` (NOT a counted host call) parks the same way.
    gate: Mutex<Option<(Sender<()>, std::sync::mpsc::Receiver<()>)>>,
}

impl RecHost {
    fn park_now(&self) {
        let parked = self.park.lock().unwrap().take(); // not locked while it waits
        if let Some((entered, release)) = parked {
            let _ = entered.send(());
            let _ = release.recv();
        }
    }
}

impl RecHost {
    fn rec(&self, c: impl Into<String>) {
        self.calls.lock().unwrap().push(c.into());
    }
    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
    fn count(&self, c: &str) -> usize {
        self.calls().iter().filter(|x| x.as_str() == c).count()
    }
}

impl PlatformHost for RecHost {
    fn clipboard_text(&self) -> Option<Secret> {
        self.rec("clipboard_text");
        self.clipboard.lock().unwrap().clone().map(Secret::from)
    }
    fn set_clipboard_text(&self, text: String) -> bool {
        self.rec(format!("set_clipboard_text:{text}"));
        true
    }
    fn set_clipboard_secret(&self, text: Secret) -> bool {
        // Length only: a recording host must not keep secrets either.
        self.rec(format!("set_clipboard_secret:{}", text.len()));
        true
    }
    fn pick_file(&self, filters: Vec<FileFilter>) -> Option<PickedContent> {
        self.rec(format!("pick_file:{}", filters.len()));
        self.park_now();
        None
    }
    fn pick_secret_file(&self, filters: Vec<FileFilter>) -> Option<PickedSecret> {
        self.rec(format!("pick_secret_file:{}", filters.len()));
        self.secret_pick.lock().unwrap().take()
    }
    fn save_file(&self, suggested_name: String, data: Vec<u8>) -> bool {
        self.rec(format!("save_file:{suggested_name}:{}", data.len()));
        true
    }
    fn save_secret_file(&self, suggested_name: String, data: Secret) -> bool {
        self.rec(format!("save_secret_file:{suggested_name}:{}", data.len()));
        self.saved_secret.lock().unwrap().push((suggested_name, data.as_str().to_owned()));
        self.park_now();
        true
    }
    fn open_url(&self, url: String) -> bool {
        self.rec(format!("open_url:{url}"));
        true
    }
    fn app_version(&self) -> Option<String> {
        None
    }
    fn build_number(&self) -> Option<String> {
        None
    }
    fn word_columns(&self) -> i32 {
        3
    }
    fn authenticate(&self, _reason: String) -> bool {
        self.rec("authenticate");
        let during = self.during_check.lock().unwrap().take();
        if let Some(during) = during {
            return during();
        }
        !self.refuses.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn set_secure_screen(&self, on: bool) {
        self.rec(format!("set_secure_screen:{on}"));
        if let Some((entered, release)) = self.gate.lock().unwrap().take() {
            let _ = entered.send(());
            let _ = release.recv();
        }
    }
}

/// Records every notification and where it ran; optionally calls back into
/// the app from inside the notification.
struct Rec {
    log: Mutex<Vec<(ThreadId, Vec<ViewSection>)>>,
    app: OnceLock<Weak<GraffitoApp>>,
    reentrant: bool,
    reentrant_done: Mutex<Sender<()>>,
    /// Panic in the first notification (a throwing listener).
    panic_first: std::sync::atomic::AtomicBool,
}

impl AppListener for Rec {
    fn changed(&self, sections: Vec<ViewSection>) {
        self.log.lock().unwrap().push((thread::current().id(), sections.clone()));
        if self.panic_first.swap(false, Ordering::SeqCst) {
            panic!("listener throws");
        }
        if self.reentrant {
            if let Some(app) = self.app.get().and_then(|w| w.upgrade()) {
                // Everything a screen would read, from inside the callback.
                let _ = (app.route(), app.ui(), app.home(), app.modals(), app.notebooks(), app.open_modals());
                let _ = app.settings();
                // And dispatch from inside it.
                app.dispatch(Action::Ui(UiAction::DiceClear));
                let _ = self.reentrant_done.lock().unwrap().send(());
            }
        }
    }
}

/// Start a real app, waiting for the previous one's shell thread to exit
/// (shutdown never joins, so the slot frees a moment after a drop).
fn start_app(
    config: AppConfig,
    host: Arc<RecHost>,
    opts: RealOpts,
) -> Result<Arc<GraffitoApp>, GraffitoError> {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        match GraffitoApp::start_real(config.clone(), host.clone(), opts) {
            Err(GraffitoError::AlreadyRunning) if Instant::now() < end => thread::sleep(Duration::from_millis(5)),
            other => return other,
        }
    }
}

struct Fixture {
    app: Arc<GraffitoApp>,
    host: Arc<RecHost>,
    rec: Arc<Rec>,
    dir: std::path::PathBuf,
    reentrant_rx: std::sync::mpsc::Receiver<()>,
    /// Last field: fields drop in order, so the lock outlives `app`'s join.
    /// `Option` only so [`Fixture::into_guard`] can keep the lock across a
    /// relaunch; always `Some` while the fixture lives.
    _guard: Option<MutexGuard<'static, ()>>,
}

impl Fixture {
    /// `key`: boot with `APP_KEY` (a loaded identity) or without (onboarding).
    fn start(key: bool, reentrant: bool) -> Fixture {
        let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        if !key {
            // A keyless boot starts with no saved wallet: the process-wide
            // memory keychain keeps what an earlier test saved (an import, a
            // finished create), and a saved wallet now guards every create.
            // Here, under the lock and before any trace starts.
            mem_delete_key();
        }
        Self::start_locked(guard, key, reentrant, false)
    }

    /// With the lock already held by the caller (`REAL_LOCK` for the whole test).
    fn start_locked(guard: MutexGuard<'static, ()>, key: bool, reentrant: bool, panic_first: bool) -> Fixture {
        Self::start_full(guard, key, reentrant, panic_first, None)
    }

    fn start_full(
        guard: MutexGuard<'static, ()>,
        key: bool,
        reentrant: bool,
        panic_first: bool,
        toast_tick: Option<Duration>,
    ) -> Fixture {
        memory_keychain();
        if key {
            std::env::set_var("APP_KEY", TEST_WORDS);
        } else {
            std::env::remove_var("APP_KEY");
        }
        std::env::remove_var("APP_DATA_DIR");
        let dir = std::env::temp_dir().join(format!(
            "graffito-ffi-real-{}-{}",
            std::process::id(),
            DIRS.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let host = Arc::new(RecHost::default());
        let (dtx, reentrant_rx) = channel();
        let rec = Arc::new(Rec {
            log: Mutex::new(Vec::new()),
            app: OnceLock::new(),
            reentrant,
            reentrant_done: Mutex::new(dtx),
            panic_first: std::sync::atomic::AtomicBool::new(panic_first),
        });
        let app = start_app(
            AppConfig { data_dir: dir.to_string_lossy().into_owned(), network: Some("testnet4".into()), block_screenshots_default: false, can_ask_to_unlock: false, asks_import_questions: false, new_notebooks: false },
            host.clone(),
            RealOpts { offline: true, toast_tick, ..Default::default() },
        )
        .expect("start_real");
        let _ = rec.app.set(Arc::downgrade(&app));
        app.subscribe(rec.clone());
        Fixture { app, host, rec, dir, reentrant_rx, _guard: Some(guard) }
    }

    /// End this app (its actor joins) but keep `REAL_LOCK`, so a relaunch
    /// sees exactly what this run left (the memory keychain).
    fn into_guard(mut self) -> MutexGuard<'static, ()> {
        let guard = self._guard.take().expect("guard");
        drop(self);
        guard
    }

    fn wait(&self, what: &str, cond: impl Fn(&GraffitoApp) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !cond(&self.app) {
            assert!(Instant::now() < end, "timed out waiting for: {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Whether the listener has been told about section [s] so far (an
    /// immediate read: the "was NOT told" checks need exactly this).
    fn heard(&self, s: ViewSection) -> bool {
        self.rec.log.lock().unwrap().iter().any(|(_, v)| v.contains(&s))
    }

    /// Waits up to 5 s for the listener to be told about section [s]. The
    /// state a test just observed with `wait` is visible before the
    /// listener's callback for that publish lands, so an immediate positive
    /// read raced (two flakes, 2026-12-15 and 2026-12-17).
    fn heard_soon(&self, s: ViewSection) -> bool {
        let end = Instant::now() + Duration::from_secs(5);
        while !self.heard(s.clone()) {
            if Instant::now() >= end {
                return false;
            }
            thread::sleep(Duration::from_millis(5));
        }
        true
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // `app` drops after this body, still under `_guard`, and joins the actor.
        let _ = std::fs::remove_dir_all(&self.dir);
        std::env::remove_var("APP_KEY");
    }
}

#[test]
fn boots_to_the_terms_gate_then_the_notebook_list() {
    let f = Fixture::start(true, false);
    f.wait("first publish (terms gate)", |a| a.route() == Route::Terms);
    assert!(f.app.ui().terms_accept_mode);
    assert!(f.heard_soon(ViewSection::Ui), "listener must hear the boot publish");
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("notebook list after accepting terms", |a| a.route() == Route::Notebooks);
    assert!(!f.app.ui().terms_accept_mode);
    // The listener ran on a shell thread, never the caller's.
    let me = thread::current().id();
    assert!(f.rec.log.lock().unwrap().iter().all(|(t, _)| *t != me));
}

#[test]
fn without_a_key_accepting_terms_lands_on_onboarding() {
    let f = Fixture::start(false, false);
    f.wait("terms gate", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("onboarding", |a| on_welcome(a));
}

/// Records the route each notification carries. Read on the shell thread
/// inside `changed`, while the actor is parked in the notification, so it is
/// exactly the route that publish made visible.
struct RouteTrace {
    app: OnceLock<Weak<GraffitoApp>>,
    seen: Mutex<Vec<Route>>,
}

impl AppListener for RouteTrace {
    fn changed(&self, _sections: Vec<ViewSection>) {
        if let Some(app) = self.app.get().and_then(|w| w.upgrade()) {
            let r = app.route();
            let mut seen = self.seen.lock().unwrap();
            if seen.last() != Some(&r) {
                seen.push(r);
            }
        }
    }
}

/// Welcome, once the boot check of the saved wallet has answered
/// (`create_guard_pending` false). Until then the shell refuses a create (a
/// saved wallet may be there) and a native client holds the tap, so a test
/// that creates waits for it the same way.
fn on_welcome(a: &GraffitoApp) -> bool {
    a.route() == Route::Onboarding && !a.onboarding().create_guard_pending
}

fn welcome() -> (Fixture, Arc<RouteTrace>) {
    let f = Fixture::start(false, false);
    f.wait("terms gate", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("onboarding", |a| on_welcome(a));
    let trace = Arc::new(RouteTrace { app: OnceLock::new(), seen: Mutex::new(Vec::new()) });
    let _ = trace.app.set(Arc::downgrade(&f.app));
    f.app.subscribe(trace.clone());
    (f, trace)
}

/// The native Welcome: "Create a new key" and "Create with 12 / 18 words"
/// reach the recovery words in ONE published step. No listener is ever told
/// about the entropy-source route, and system back returns to Welcome.
#[test]
fn direct_create_publishes_no_intermediate_route_and_back_returns_to_welcome() {
    let (f, trace) = welcome();
    // Wait on what the LISTENER was told (the trace), not on the mirror: the
    // mirror can already show the final route before the last notification ran.
    let told = |route: Route, count: usize| {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            {
                let seen = trace.seen.lock().unwrap();
                if seen.len() >= count && seen.last() == Some(&route) {
                    return;
                }
            }
            assert!(Instant::now() < end, "listener never heard {route:?} as notification {count}");
            thread::sleep(Duration::from_millis(5));
        }
    };
    for (i, words) in [24usize, 12, 18].into_iter().enumerate() {
        f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(words as i32)));
        told(Route::BackupWords, 2 + 2 * i);
        assert_eq!(f.app.ui().backup_word_list.len(), words);
        f.app.dispatch(Action::Ui(UiAction::NavBack));
        told(Route::Onboarding, 3 + 2 * i);
    }
    let seen = trace.seen.lock().unwrap().clone();
    assert!(!seen.contains(&Route::EntropySource), "listener saw the entropy-source route: {seen:?}");
    assert_eq!(
        seen,
        vec![
            Route::Onboarding, // the replay on subscribe
            Route::BackupWords,
            Route::Onboarding,
            Route::BackupWords,
            Route::Onboarding,
            Route::BackupWords,
            Route::Onboarding
        ]
    );
}

#[test]
fn direct_dice_and_own_randomness_skip_the_entropy_source_screen() {
    let (f, trace) = welcome();
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDice(12)));
    f.wait("dice", |a| a.route() == Route::Dice);
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("welcome", |a| on_welcome(a));

    // The salt travels as the secret input, never in the action.
    let marker = "zq-bridge-salt-marker-5521";
    f.app.set_input(ViewInput::EntropySalt(Secret::from(marker)));
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateWithSalt(24)));
    f.wait("recovery words", |a| a.route() == Route::BackupWords);
    assert_eq!(f.app.ui().backup_word_list.len(), 24);
    assert!(!format!("{:?}", f.app.backup_words()).contains(marker), "salt shown by Debug");
    assert!(f.host.calls().iter().all(|c| !c.contains(marker)), "salt reached the host");
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("welcome", |a| on_welcome(a));
    let seen = trace.seen.lock().unwrap().clone();
    assert!(!seen.contains(&Route::EntropySource), "{seen:?}");
}

/// The new quiz fields, the import readiness and the account list cross the
/// bridge from a real shell.
#[test]
fn quiz_import_and_accounts_fields_cross_the_bridge_in_real_mode() {
    let (f, _trace) = welcome();
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    f.wait("words", |a| a.route() == Route::BackupWords);
    f.app.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue));
    f.wait("quiz", |a| a.route() == Route::Quiz);
    let q = f.app.quiz();
    assert_eq!(q.quiz_positions.len(), 3);
    f.app.dispatch(Action::Quiz(QuizAction::QuizSubmit(Secret::from("nope nope nope"))));
    f.wait("wrong positions", |a| a.quiz().quiz_wrong_positions == a.quiz().quiz_positions);

    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("welcome", |a| on_welcome(a));
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorImport));
    f.wait("import", |a| a.route() == Route::ImportKey);
    assert!(!f.app.import_key().import_ready);
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportChanged(Secret::from(TEST_WORDS))));
    f.wait("ready", |a| a.import_key().import_ready);
    assert_eq!(
        f.app.import_key().import_feedback_kind,
        ImportFeedbackKind::Valid("12-word recovery phrase".into())
    );
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportChanged(Secret::from("abandon"))));
    f.wait("incomplete", |a| a.import_key().import_feedback_kind == ImportFeedbackKind::Incomplete("1 of 12 words".into()));
    assert!(!f.app.import_key().import_ready);
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportChanged(Secret::from("abandon zzzz"))));
    f.wait("invalid", |a| matches!(a.import_key().import_feedback_kind, ImportFeedbackKind::Invalid(_)));
    assert!(!f.app.import_key().import_ready);

    // The account list: import the key, open the picker from Settings.
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportConfirm(Secret::from(TEST_WORDS))));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    f.app.dispatch(Action::Settings(SettingsAction::OpenAccountPicker));
    f.wait("picker", |a| a.route() == Route::AccountPicker);
    let p = f.app.account_picker();
    assert_eq!(p.accounts.iter().map(|r| r.index).collect::<Vec<_>>(), vec![0, 1, 2, 3, 4]);
    assert!(p.accounts_can_load_more && !p.accounts_loading);
    f.app.dispatch(Action::AccountPicker(AccountPickerAction::ShowMoreAccounts));
    f.wait("ten rows", |a| a.account_picker().accounts.len() >= 10);
    let p = f.app.account_picker();
    assert!(!p.accounts_loading && p.accounts_can_load_more);
    // The driver runs a tap and its queued step before the next message, so a
    // second tap after the first is a genuine second page.
    f.app.dispatch(Action::AccountPicker(AccountPickerAction::ShowMoreAccounts));
    f.wait("fifteen rows", |a| a.account_picker().accounts.len() >= 15);
    assert_eq!(f.app.account_picker().accounts.len(), 15);
    assert_eq!(f.app.route(), Route::AccountPicker);
}

/// Reads the counter first, then the view, exactly as the contract tells a
/// client to, and records each pair.
struct PairTrace {
    app: OnceLock<Weak<GraffitoApp>>,
    seen: Mutex<Vec<(u64, String)>>,
    /// Parks the first Quiz notification (after its pair is recorded), on the
    /// actor thread, until released or 30 s pass.
    park: Mutex<Option<(Sender<()>, std::sync::mpsc::Receiver<()>)>>,
}

impl AppListener for PairTrace {
    fn changed(&self, sections: Vec<ViewSection>) {
        if !sections.contains(&ViewSection::Quiz) {
            return;
        }
        if let Some(app) = self.app.get().and_then(|w| w.upgrade()) {
            let applied = app.inputs_applied();
            let answer = app.quiz().quiz_answer.as_str().to_string();
            self.seen.lock().unwrap().push((applied, answer));
        }
        let parked = self.park.lock().unwrap().take();
        if let Some((entered, release)) = parked {
            let _ = entered.send(());
            let _ = release.recv_timeout(Duration::from_secs(30));
        }
    }
}

/// The review case: the quiz answer is typed "appl", cleared, typed "apple",
/// then the shell opens a new quiz and clears the answer to "". The client's
/// recent values include "", so value matching cannot tell that rewrite from
/// an echo; the sequence can: the snapshot carries applied >= sent.
#[test]
fn a_shell_rewrite_to_a_value_typed_earlier_is_told_from_a_stale_snapshot() {
    let (f, _trace) = welcome();
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    f.wait("words", |a| a.route() == Route::BackupWords);
    f.app.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue));
    f.wait("quiz", |a| a.route() == Route::Quiz);
    let pairs = Arc::new(PairTrace { app: OnceLock::new(), seen: Mutex::new(Vec::new()), park: Mutex::new(None) });
    let _ = pairs.app.set(Arc::downgrade(&f.app));
    f.app.subscribe(pairs.clone());
    pairs.seen.lock().unwrap().clear();

    let base = f.app.inputs_applied();
    let a = f.app.set_input(ViewInput::QuizAnswer(Secret::from("appl")));
    let b = f.app.set_input(ViewInput::QuizAnswer(Secret::from("")));
    let c = f.app.set_input(ViewInput::QuizAnswer(Secret::from("apple")));
    assert_eq!((a, b, c), (base + 1, base + 2, base + 3));
    f.wait("inputs applied", |app| app.inputs_applied() >= c);
    assert_eq!(f.app.quiz().quiz_answer.as_str().to_string(), "apple");

    // The shell now clears the answer (a new quiz).
    f.app.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue));
    f.wait("shell cleared it", |app| app.quiz().quiz_answer.as_str().to_string().is_empty());
    f.wait("notified", |_| !pairs.seen.lock().unwrap().is_empty());
    let seen = pairs.seen.lock().unwrap().clone();
    // The rewrite's notification carries a count at or above what the client
    // sent: authoritative, so the client adopts "" although "" is one of the
    // values it sent. No notification claims a count below `c` once the
    // inputs were applied.
    let (applied, answer) = seen.last().unwrap();
    assert!(*applied >= c, "{seen:?}");
    assert_eq!(answer, "");
}

/// Fixture mode: numbers increase, and the counter equals the number of
/// inputs received (also when nothing is recorded).
#[test]
fn fixture_mode_numbers_inputs_and_counts_them_applied() {
    let app = GraffitoApp::new_fixture("quiz".into()).unwrap();
    assert_eq!(app.inputs_applied(), 0);
    assert_eq!(app.set_input(ViewInput::QuizAnswer(Secret::from("a"))), 1);
    assert_eq!(app.set_input(ViewInput::QuizAnswer(Secret::from("b"))), 2);
    assert_eq!(app.inputs_applied(), 2);
    assert_eq!(app.inputs().len(), 2);
    app.clear_inputs();
    assert_eq!(app.inputs_applied(), 2, "clearing the log does not rewind the counter");
    assert_eq!(app.set_input(ViewInput::QuizAnswer(Secret::from("c"))), 3);
    let plain = GraffitoApp::new();
    assert_eq!(plain.set_input(ViewInput::ComposeText("x".into())), 1);
    assert_eq!(plain.inputs_applied(), 1);
}

/// A rejected input (the shell wrote the field and the UI had not read it)
/// still consumes its number and re-notifies, so a client never waits.
#[test]
fn a_rejected_input_still_reaches_its_number() {
    let (f, _trace) = welcome();
    // Do not read a getter in between: a getter read acknowledges the
    // section, and an acknowledged field accepts the UI's value.
    f.rec.log.lock().unwrap().clear();
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(0))); // shell writes ui.status
    let end = Instant::now() + Duration::from_secs(30);
    while !f.heard(ViewSection::Ui) {
        assert!(Instant::now() < end, "status not published");
        thread::sleep(Duration::from_millis(5));
    }
    let before = f.app.inputs_applied();
    let n = f.app.set_input(ViewInput::Status("mine".into()));
    assert_eq!(n, before + 1);
    f.wait("number reached", |a| a.inputs_applied() >= n);
    assert!(f.app.ui().status.contains("0-word"), "the shell's value won: {}", f.app.ui().status);
}

/// A restarted app starts at 0; after shutdown `set_input` returns 0.
#[test]
fn the_counter_starts_at_zero_for_each_app_and_set_input_reports_a_dead_app() {
    {
        let (f, _t) = welcome();
        let n = f.app.set_input(ViewInput::ComposeText("x".into()));
        f.wait("applied", |a| a.inputs_applied() >= n);
        assert!(n >= 1);
        f.app.shutdown();
        assert_eq!(f.app.set_input(ViewInput::ComposeText("y".into())), 0);
    }
    let (f, _t) = welcome();
    assert_eq!(f.app.inputs_applied(), 0, "a new app instance starts at 0");
}

#[test]
fn navigation_changes_the_route_and_names_the_sections() {
    let f = Fixture::start(true, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    f.rec.log.lock().unwrap().clear();
    f.app.dispatch(Action::Notebooks(NotebooksAction::OpenNotebook(0)));
    f.wait("home", |a| a.route() == Route::Home);
    assert!(f.heard_soon(ViewSection::Ui), "route is in the Ui section");
    f.rec.log.lock().unwrap().clear();
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("back to the list", |a| a.route() == Route::Notebooks);
    assert!(f.rec.log.lock().unwrap().iter().any(|(_, v)| v.contains(&ViewSection::Ui)));
}

#[test]
fn handlers_reach_the_platform_host() {
    let f = Fixture::start(true, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Ui(UiAction::CopyValue("bc1ppublicaddress".into())));
    f.app.dispatch(Action::Ui(UiAction::ActExplorer("https://example.invalid/tx/abc".into())));
    f.app.dispatch(Action::Ui(UiAction::CopyText("backup-words".into(), Secret::from("not a real phrase"))));
    f.app.dispatch(Action::Ui(UiAction::SecureScreenChanged(true)));
    f.wait("all four host calls", |_| f.host.calls().len() >= 4);
    assert_eq!(f.host.count("set_clipboard_text:bc1ppublicaddress"), 1);
    assert_eq!(f.host.count("open_url:https://example.invalid/tx/abc"), 1);
    // Secrets take the secret path, and arrive as a Secret (length only here).
    assert_eq!(f.host.count("set_clipboard_secret:17"), 1);
    assert_eq!(f.host.count("set_secure_screen:true"), 1);
    assert!(!format!("{:?}", f.host.calls()).contains("not a real phrase"));
}

#[test]
fn effects_are_re_dispatched_after_the_handler() {
    let f = Fixture::start(false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("onboarding", |a| on_welcome(a));
    *f.host.clipboard.lock().unwrap() = Some(TEST_WORDS.into());
    // PasteImport queues Effect::Invoke(ImportChanged(text)); only that
    // second handler writes the feedback line.
    f.app.dispatch(Action::ImportKey(ImportKeyAction::PasteImport));
    f.wait("feedback from the invoked handler", |a| !a.import_key().import_feedback.is_empty());
    assert_eq!(f.host.count("clipboard_text"), 1);
    assert!(f.app.import_key().import_feedback_ok, "{}", f.app.import_key().import_feedback);
}

#[test]
fn welcome_answers_rises_once_per_finished_create_even_with_the_same_error() {
    let f = Fixture::start(false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("onboarding", |a| on_welcome(a));
    let seen = f.app.onboarding().welcome_answers;
    // A word count no create takes: the same status text both times.
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(13)));
    f.wait("first answer", |a| a.onboarding().welcome_answers == seen + 1);
    let text = f.app.ui().status;
    assert!(!text.is_empty());
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(13)));
    f.wait("second answer", |a| a.onboarding().welcome_answers == seen + 2);
    assert_eq!(f.app.ui().status, text, "the status did not change, the counter did");
}

#[test]
fn worker_thread_results_reach_the_listener_through_the_queue() {
    // The boot "ready" flag is set by a timer worker that can only get to
    // State through `post`; the saved-key probe is a keychain worker doing the
    // same. Both are offline.
    let f = Fixture::start(false, false);
    mem_store_key(TEST_WORDS);
    f.wait("ready flag posted by a worker", |a| a.modals().ready);
    assert!(f.heard_soon(ViewSection::Modals));
    f.wait("probe result posted by a worker", |a| a.onboarding().saved_key_present);
    assert!(f.heard_soon(ViewSection::Onboarding));
    let me = thread::current().id();
    assert!(f.rec.log.lock().unwrap().iter().all(|(t, _)| *t != me));
    mem_delete_key();
}

#[test]
fn a_listener_may_call_getters_and_dispatch_re_entrantly() {
    let f = Fixture::start(true, true);
    // The boot publish already called the listener, which read every getter
    // and dispatched from inside the callback; a lock held across it would
    // never get here (the wait below fails by its own deadline).
    f.reentrant_rx.recv_timeout(Duration::from_secs(30)).expect("listener never ran to completion");
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    // The dispatch made from inside the listener (DiceClear) was applied.
    assert_eq!(f.app.ui().dice_count, 0);
}

#[test]
fn concurrent_dispatch_loses_nothing() {
    const THREADS: usize = 8;
    const EACH: usize = 25;
    let f = Fixture::start(true, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    let mut hs = Vec::new();
    for t in 0..THREADS {
        let app = f.app.clone();
        hs.push(thread::spawn(move || {
            for i in 0..EACH {
                app.dispatch(Action::Ui(UiAction::DiceRoll(((t + i) % 6 + 1) as i32)));
                let _ = app.ui(); // readers interleave with writers
            }
        }));
    }
    for h in hs {
        h.join().expect("dispatcher thread panicked");
    }
    f.wait("every roll applied", |a| a.ui().dice_count as usize == THREADS * EACH);
    assert_eq!(f.app.ui().dice_count as usize, THREADS * EACH);
}

/// Stops the call trace when the test ends, however it ends.
struct StopTrace;
impl Drop for StopTrace {
    fn drop(&mut self) {
        graffito_platform::trace::stop();
    }
}

#[test]
fn constructing_and_booting_make_no_keychain_call_on_the_callers_thread() {
    // One lock for the whole test: the trace starts under it, so no other
    // test (and no earlier app: its workers check liveness before touching
    // the keychain) can record into it.
    let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    memory_keychain();
    graffito_platform::trace::start();
    let _stop = StopTrace;
    let f = Fixture::start_locked(guard, false, false, false);
    let me = thread::current().id();
    assert!(
        !graffito_platform::trace::calling_threads().contains(&me),
        "the constructor touched the keychain on the caller's thread"
    );
    f.wait("boot published", |a| a.route() == Route::Terms);
    // The probe and the iCloud stamp are keychain calls: they must happen,
    // on shell worker threads.
    let end = Instant::now() + Duration::from_secs(30);
    while graffito_platform::trace::calling_threads().is_empty() {
        assert!(Instant::now() < end, "no worker ever called the keychain: the trace is blind");
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!graffito_platform::trace::calling_threads().contains(&me), "a keychain call ran on the caller's thread");
}

#[test]
fn a_second_real_app_is_refused_and_fixture_apps_refuse_nothing() {
    let f = Fixture::start(false, false);
    let second = GraffitoApp::start_real(
        AppConfig { data_dir: f.dir.to_string_lossy().into_owned(), network: None, block_screenshots_default: false, can_ask_to_unlock: false, asks_import_questions: false, new_notebooks: false },
        f.host.clone(),
        RealOpts { offline: true, fail_boot: false, ..Default::default() },
    );
    assert!(matches!(second, Err(GraffitoError::AlreadyRunning)));
    assert!(matches!(f.app.load_fixture("home".into()), Err(GraffitoError::NotFixtureMode)));
    // Fixture mode is independent of the real app.
    let fx = GraffitoApp::new_fixture("home".into()).expect("fixture");
    assert_eq!(fx.route(), Route::Home);
}

// --- review round 2 --------------------------------------------------------

fn with_key_at_notebooks(f: &Fixture) {
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
}

#[test]
fn network_names_are_validated_never_defaulted() {
    let _g = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let host = Arc::new(RecHost::default());
    for bad in ["Testnet4", "main", "testnet3", "", "MAINNET"] {
        let r = GraffitoApp::start_real(
            AppConfig { data_dir: "/nonexistent-never-created".into(), network: Some(bad.into()), block_screenshots_default: false, can_ask_to_unlock: false, asks_import_questions: false, new_notebooks: false },
            host.clone(),
            RealOpts { offline: true, fail_boot: false, ..Default::default() },
        );
        assert!(matches!(&r, Err(GraffitoError::UnknownNetwork { name }) if name == bad), "{bad:?}");
    }
    assert!(!std::path::Path::new("/nonexistent-never-created").exists(), "a refused config booted anyway");
}

#[test]
fn a_throwing_listener_does_not_kill_the_actor() {
    let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let f = Fixture::start_locked(guard, true, false, true);
    f.wait("terms (listener threw on the first notification)", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("the actor still serves actions", |a| a.route() == Route::Notebooks);
    assert!(f.app.is_alive());
}

#[test]
fn a_dead_actor_is_visible_and_keeps_the_slot_until_shutdown() {
    let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    let host = Arc::new(RecHost::default());
    let dir = std::env::temp_dir().join(format!("graffito-ffi-dead-{}", std::process::id()));
    let cfg = AppConfig { data_dir: dir.to_string_lossy().into_owned(), network: None, block_screenshots_default: false, can_ask_to_unlock: false, asks_import_questions: false, new_notebooks: false };
    let app = start_app(cfg.clone(), host.clone(), RealOpts { offline: true, fail_boot: true, ..Default::default() }).expect("start");
    struct Failed(Mutex<Sender<Vec<ViewSection>>>);
    impl AppListener for Failed {
        fn changed(&self, s: Vec<ViewSection>) {
            let _ = self.0.lock().unwrap().send(s);
        }
    }
    // Subscribed BEFORE the failure (the seam waits): hears it from the actor.
    let (early_tx, early_rx) = channel();
    app.subscribe(Arc::new(Failed(Mutex::new(early_tx))));
    let early = early_rx.recv_timeout(Duration::from_secs(30)).expect("no Failed notification");
    // The getters still serve the pre-boot seed (Welcome busy, never
    // published over), which differs from the defaults a client may hold, so
    // the replay names Onboarding as well (`replay_sections`).
    assert_eq!(early, vec![ViewSection::Onboarding, ViewSection::Failed]);
    let end = Instant::now() + Duration::from_secs(30);
    while app.is_alive() {
        assert!(Instant::now() < end, "the failed actor never reported");
        thread::sleep(Duration::from_millis(5));
    }
    // A late subscriber still learns that it died.
    let (tx, rx) = channel();
    app.subscribe(Arc::new(Failed(Mutex::new(tx))));
    let heard = rx.recv_timeout(Duration::from_secs(30)).expect("no Failed notification");
    assert_eq!(heard, vec![ViewSection::Failed]);
    assert!(app.onboarding().welcome_busy, "a dead app's Welcome stays busy: nothing on it can run");
    // dispatch is refused loudly, not queued behind a dead thread.
    app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
    assert_eq!(app.ui().dice_count, 0);
    // The dead app still owns the slot: a replacement cannot appear under it.
    let second = GraffitoApp::start_real(cfg.clone(), host.clone(), RealOpts { offline: true, fail_boot: false, ..Default::default() });
    assert!(matches!(second, Err(GraffitoError::AlreadyRunning)));
    app.shutdown();
    app.shutdown(); // idempotent
    let replacement = start_app(cfg, host, RealOpts { offline: true, fail_boot: false, ..Default::default() }).expect("slot freed");
    drop(replacement);
    drop(app);
    drop(guard);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ui_written_inputs_are_ordered_with_actions_and_do_not_echo() {
    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    f.rec.log.lock().unwrap().clear();
    assert_eq!(f.app.compose().cost_size, "", "precondition: no preview yet");
    f.app.set_input(ViewInput::ComposeText("hello preview".into()));
    f.app.set_input(ViewInput::ComposePrivate(false));
    // The getter sees the value at once...
    f.wait("input applied", |a| a.compose().compose_text == "hello preview");
    // ...a marker action proves the input was fully processed (same channel)...
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(2)));
    f.wait("marker", |a| a.ui().dice_count == 1);
    // ...and the listeners were not told about the field the UI just wrote.
    assert!(!f.heard(ViewSection::Compose), "an input echoed to the listeners");
    // Now the action that depends on it: the preview reflects the text.
    f.app.dispatch(Action::Ui(UiAction::ComposeChanged));
    f.wait("preview reflects the text", |a| !a.compose().cost_size.is_empty());
    // The getter sees the new views before the listener is told (the mirror
    // is stored first, then the notification goes out): wait for it.
    f.wait("the listener heard Compose", |_| f.heard(ViewSection::Compose));
}

#[test]
fn secret_inputs_are_redacted_and_fixture_mode_records_inputs() {
    let fx = GraffitoApp::new_fixture("home".into()).expect("fixture");
    fx.set_input(ViewInput::ImportText(Secret::from("abandon ability")));
    fx.set_input(ViewInput::ComposeText("x".into()));
    let got = fx.inputs();
    assert_eq!(got.len(), 2);
    assert!(!format!("{got:?}").contains("abandon"));
    fx.clear_inputs();
    assert!(fx.inputs().is_empty());
}

#[test]
fn quantum_private_key_export_goes_to_the_host_as_a_secret_and_leaves_no_copy() {
    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    f.app.dispatch(Action::Modals(ModalsAction::PqSavePrivate));
    f.wait("host asked to save", |_| !f.host.saved_secret.lock().unwrap().is_empty());
    let saved = f.host.saved_secret.lock().unwrap().clone();
    assert_eq!(saved[0].0, "quantum-private-key.asc");
    assert!(!saved[0].1.is_empty());
    assert_eq!(f.host.count("save_file:quantum-private-key.asc:0"), 0, "key went the plain path");
    f.wait("status line", |a| a.ui().status == "saved private key");
    // No file anywhere under the data dir holds the key.
    fn scan(dir: &std::path::Path, needle: &str, hits: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                scan(&p, needle, hits);
            } else if std::fs::read(&p).map(|b| String::from_utf8_lossy(&b).contains(needle)).unwrap_or(false) {
                hits.push(p);
            }
        }
    }
    let mut hits = Vec::new();
    scan(&f.dir, saved[0].1.trim(), &mut hits);
    assert!(hits.is_empty(), "key material found on disk: {hits:?}");
}

#[test]
fn key_file_import_arrives_as_a_secret_and_never_as_a_path() {
    let f = Fixture::start(false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("onboarding", |a| on_welcome(a));
    *f.host.secret_pick.lock().unwrap() =
        Some(PickedSecret { name: "key.txt".into(), text: Secret::from(format!("{TEST_WORDS}\n")) });
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportFile));
    f.wait("import text from the picked content", |a| a.import_key().import_text.as_str() == TEST_WORDS);
    f.wait("feedback from the re-dispatched ImportChanged", |a| !a.import_key().import_feedback.is_empty());
    assert_eq!(f.host.count("pick_secret_file:0"), 1);
    assert_eq!(f.host.calls().iter().filter(|c| c.starts_with("pick_file")).count(), 0);
}

#[test]
fn dropping_the_app_while_the_actor_is_parked_in_a_host_call_does_not_block() {
    let f = Fixture::start(false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("onboarding", |a| on_welcome(a));
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    *f.host.park.lock().unwrap() = Some((entered_tx, release_rx));
    f.app.dispatch(Action::ImportSignedPsbt(ImportSignedPsbtAction::PsbtImportFile));
    entered_rx.recv_timeout(Duration::from_secs(30)).expect("host never entered");
    // The actor is now parked inside pick_file. Views stay readable:
    let _ = f.app.ui();
    // shutdown() and drop must return while it is still parked.
    let app = f.app.clone();
    let (done_tx, done_rx) = channel();
    thread::spawn(move || {
        app.shutdown();
        app.shutdown();
        drop(app);
        let _ = done_tx.send(());
    });
    done_rx.recv_timeout(Duration::from_secs(30)).expect("shutdown blocked on the parked actor");
    assert!(!f.app.is_alive());
    // Let the host return; the actor exits and frees the slot.
    release_tx.send(()).unwrap();
}

#[test]
fn tab_selection_and_confirm_dialogs_work_through_the_driver() {
    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    f.app.dispatch(Action::Ui(UiAction::SelectTab(ShellTab::Settings)));
    f.wait("settings tab", |a| a.route() == Route::Settings);
    f.app.dispatch(Action::Ui(UiAction::SelectTab(ShellTab::Wallet)));
    f.wait("wallet tab", |a| a.route() == Route::Coins);
    f.app.dispatch(Action::Ui(UiAction::SelectTab(ShellTab::Notes)));
    f.wait("notes tab", |a| a.route() == Route::Notebooks);
    assert!(f.heard_soon(ViewSection::Ui));
    f.app.dispatch(Action::Ui(UiAction::OpenDiceClearConfirm));
    f.wait("dice confirm open", |a| a.ui().show_dice_clear_confirm);
}

/// Park the actor inside `pick_file`; returns the sender that releases it.
fn park_in_host(f: &Fixture) -> Sender<()> {
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    *f.host.park.lock().unwrap() = Some((entered_tx, release_rx));
    f.app.dispatch(Action::ImportSignedPsbt(ImportSignedPsbtAction::PsbtImportFile));
    entered_rx.recv_timeout(Duration::from_secs(30)).expect("host never entered");
    release_tx
}

#[test]
fn shutdown_skips_everything_queued_behind_a_parked_host_call() {
    let f = Fixture::start(false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("onboarding", |a| on_welcome(a));
    let release = park_in_host(&f);
    for _ in 0..5 {
        f.app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
    }
    f.app.set_input(ViewInput::ComposeText("late".into()));
    f.app.shutdown();
    release.send(()).unwrap();
    // The slot frees promptly (the actor does not work through the queue).
    let t0 = Instant::now();
    let dir = std::env::temp_dir().join(format!("graffito-ffi-sd-{}", std::process::id()));
    let again = start_app(
        AppConfig { data_dir: dir.to_string_lossy().into_owned(), network: None, block_screenshots_default: false, can_ask_to_unlock: false, asks_import_questions: false, new_notebooks: false },
        f.host.clone(),
        RealOpts { offline: true, ..Default::default() },
    )
    .expect("slot freed");
    assert!(t0.elapsed() < Duration::from_secs(10), "slot took {:?}", t0.elapsed());
    drop(again);
    assert_eq!(f.app.ui().dice_count, 0, "a queued action ran after shutdown");
    assert_eq!(f.app.compose().compose_text, "", "a queued input ran after shutdown");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nav_back_pressed_while_a_host_call_is_in_progress_is_dropped_others_stay_queued() {
    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    f.app.dispatch(Action::Ui(UiAction::SelectTab(ShellTab::Settings)));
    f.wait("settings", |a| a.route() == Route::Settings);
    let release = park_in_host(&f);
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
    release.send(()).unwrap();
    f.wait("the ordinary action stayed queued and ran", |a| a.ui().dice_count == 1);
    assert_eq!(f.app.route(), Route::Settings, "NavBack from while the dialog was up was applied");
    // Control: with no host call in progress NavBack is applied.
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("NavBack applied when idle", |a| a.route() == Route::Notebooks);
}

#[test]
fn the_toast_closes_after_its_countdown_and_a_new_toast_restarts_it() {
    let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let f = Fixture::start_full(guard, true, false, false, Some(Duration::from_millis(150)));
    with_key_at_notebooks(&f);
    f.app.dispatch(Action::Ui(UiAction::CopyValue("a".into())));
    f.wait("toast open with a full countdown", |a| a.ui().toast_open && a.ui().toast_ticks == 6);
    // Let it run part-way down, then a new toast restarts the countdown.
    f.wait("counting down", |a| a.ui().toast_ticks <= 4 && a.ui().toast_open);
    f.app.dispatch(Action::Ui(UiAction::CopyValue("b".into())));
    f.wait("restarted", |a| a.ui().toast_nonce == 2 && a.ui().toast_ticks == 6 && a.ui().toast_open);
    // And it closes by itself, with the ticks at zero.
    f.wait("closed", |a| !a.ui().toast_open);
    assert!(f.app.ui().toast_ticks <= 0);
}

#[test]
fn a_late_subscriber_hears_the_current_state_without_any_action() {
    let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    std::env::remove_var("APP_KEY");
    let host = Arc::new(RecHost::default());
    let dir = std::env::temp_dir().join(format!("graffito-ffi-late-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let app = start_app(
        AppConfig { data_dir: dir.to_string_lossy().into_owned(), network: Some("testnet4".into()), block_screenshots_default: false, can_ask_to_unlock: false, asks_import_questions: false, new_notebooks: false },
        host,
        RealOpts { offline: true, ..Default::default() },
    )
    .unwrap();
    // Boot fully FIRST, with nobody listening.
    let end = Instant::now() + Duration::from_secs(30);
    while app.route() != Route::Terms {
        assert!(Instant::now() < end, "never booted");
        thread::sleep(Duration::from_millis(5));
    }
    let (tx, rx) = channel();
    struct L(Mutex<Sender<(ThreadId, Vec<ViewSection>)>>);
    impl AppListener for L {
        fn changed(&self, s: Vec<ViewSection>) {
            let _ = self.0.lock().unwrap().send((thread::current().id(), s));
        }
    }
    app.subscribe(Arc::new(L(Mutex::new(tx))));
    let (t, heard) = rx.recv_timeout(Duration::from_secs(30)).expect("late subscriber heard nothing");
    assert!(heard.contains(&ViewSection::Ui), "{heard:?}");
    assert_ne!(t, thread::current().id());
    assert_eq!(app.route(), Route::Terms);
    drop(app);
    drop(guard);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_sync_busy_toast_shows_in_real_mode() {
    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    f.app.dispatch(Action::Ui(UiAction::SyncBusyToast));
    f.wait("toast", |a| a.ui().toast_open && a.ui().toast_text == "Syncing with the network…");
    assert_eq!(f.app.ui().toast_nonce, 1);
}

#[test]
fn nothing_is_published_after_shutdown_even_by_a_handler_that_was_parked() {
    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    *f.host.park.lock().unwrap() = Some((entered_tx, release_rx));
    f.app.dispatch(Action::Modals(ModalsAction::PqSavePrivate));
    entered_rx.recv_timeout(Duration::from_secs(30)).expect("host never entered");
    f.app.shutdown();
    let before = f.rec.log.lock().unwrap().len();
    release_tx.send(()).unwrap();
    // Wait for the shell thread to be gone (the slot frees), then compare.
    let dir = std::env::temp_dir().join(format!("graffito-ffi-quiet-{}", std::process::id()));
    let again = start_app(
        AppConfig { data_dir: dir.to_string_lossy().into_owned(), network: None, block_screenshots_default: false, can_ask_to_unlock: false, asks_import_questions: false, new_notebooks: false },
        f.host.clone(),
        RealOpts { offline: true, ..Default::default() },
    )
    .expect("slot freed");
    drop(again);
    assert_eq!(f.rec.log.lock().unwrap().len(), before, "a listener was told something after shutdown");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nav_back_is_judged_on_the_actor_against_host_calls_made_since_the_press() {
    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    f.app.dispatch(Action::Ui(UiAction::SelectTab(ShellTab::Settings)));
    f.wait("settings", |a| a.route() == Route::Settings);
    // Hold the actor in a slow handler that is NOT a counted host call.
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    *f.host.gate.lock().unwrap() = Some((entered_tx, release_rx));
    f.app.dispatch(Action::Ui(UiAction::SecureScreenChanged(true)));
    entered_rx.recv_timeout(Duration::from_secs(30)).expect("gate never entered");
    // Queue an action that opens a host call (returns at once), then the back
    // press: at dispatch time no host call is open.
    f.app.dispatch(Action::ImportSignedPsbt(ImportSignedPsbtAction::PsbtImportFile));
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
    release_tx.send(()).unwrap();
    f.wait("marker", |a| a.ui().dice_count == 1);
    assert_eq!(f.app.route(), Route::Settings, "NavBack behind a host call was applied");
    // Control: no host call since the press, it navigates.
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("NavBack applied", |a| a.route() == Route::Notebooks);
}

#[test]
fn an_input_cannot_overwrite_a_shell_write_the_ui_has_not_seen() {
    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    *f.host.clipboard.lock().unwrap() = Some("pasted".into());
    f.rec.log.lock().unwrap().clear();
    // The review's sequence: the paste is queued, then the UI sends the text
    // it had typed before it saw the paste.
    f.app.dispatch(Action::Ui(UiAction::PasteCompose));
    f.app.set_input(ViewInput::ComposeText("abcx".into()));
    f.wait("compose section notified", |_| f.heard(ViewSection::Compose));
    // Give the (rejected) input time to have been processed: a marker action.
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
    f.wait("marker", |_| f.rec.log.lock().unwrap().iter().any(|(_, v)| v.contains(&ViewSection::Ui)));
    // The getter returns what the shell holds (and acknowledges the read).
    assert_eq!(f.app.compose().compose_text, "pasted");
    // After the read, a fresh input applies, without an echo.
    f.rec.log.lock().unwrap().clear();
    f.app.set_input(ViewInput::ComposeText("pasted!".into()));
    f.wait("fresh input applied", |a| a.compose().compose_text == "pasted!");
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
    f.wait("marker 2", |a| a.ui().dice_count == 2);
    assert!(!f.heard(ViewSection::Compose), "an accepted input echoed");
}

#[test]
fn a_copy_queued_ahead_of_nav_back_does_not_drop_it() {
    let f = Fixture::start(true, false);
    with_key_at_notebooks(&f);
    f.app.dispatch(Action::Ui(UiAction::SelectTab(ShellTab::Settings)));
    f.wait("settings", |a| a.route() == Route::Settings);
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    *f.host.gate.lock().unwrap() = Some((entered_tx, release_rx));
    f.app.dispatch(Action::Ui(UiAction::SecureScreenChanged(true)));
    entered_rx.recv_timeout(Duration::from_secs(30)).expect("gate never entered");
    // A copy (clipboard host call, no dialog), then Back.
    f.app.dispatch(Action::Ui(UiAction::CopyValue("x".into())));
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    release_tx.send(()).unwrap();
    f.wait("Back navigated after the copy", |a| a.route() == Route::Notebooks);
    assert_eq!(f.host.count("set_clipboard_text:x"), 1);
}

/// A snapshot published before the client's own input carries a LOWER count:
/// the actor is parked inside the notification, the client sends an input
/// (number `sent`), and the notification's pair is `applied < sent`: ignore.
#[test]
fn a_snapshot_published_before_the_input_carries_a_lower_count() {
    let (f, _trace) = welcome();
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    f.wait("words", |a| a.route() == Route::BackupWords);
    let pairs = Arc::new(PairTrace { app: OnceLock::new(), seen: Mutex::new(Vec::new()), park: Mutex::new(None) });
    let _ = pairs.app.set(Arc::downgrade(&f.app));
    let (entered_tx, entered_rx) = channel();
    let (release_tx, release_rx) = channel();
    *pairs.park.lock().unwrap() = Some((entered_tx, release_rx));
    f.app.subscribe(pairs.clone());
    pairs.seen.lock().unwrap().clear();
    // The new quiz is a shell write to the quiz section; its notification parks.
    f.app.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue));
    entered_rx.recv_timeout(Duration::from_secs(30)).expect("a quiz notification");
    let (stale_applied, _) = pairs.seen.lock().unwrap().last().cloned().unwrap();
    let sent = f.app.set_input(ViewInput::QuizAnswer(Secret::from("apple")));
    assert!(stale_applied < sent, "the parked snapshot ({stale_applied}) predates the input ({sent})");
    assert!(f.app.inputs_applied() < sent, "the actor is parked, the input is not applied yet");
    let _ = release_tx.send(());
    f.wait("input applied", |a| a.inputs_applied() >= sent);
    assert_eq!(f.app.quiz().quiz_answer.as_str(), "apple");
}

/// Several threads call `set_input` at once: the numbers are unique and
/// contiguous, and the last-applied value is the one with the highest number.
#[test]
fn concurrent_set_input_is_numbered_in_the_order_it_is_applied() {
    let (f, _trace) = welcome();
    let base = f.app.inputs_applied();
    let results: Arc<Mutex<Vec<(u64, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let threads: Vec<_> = (0..4)
        .map(|t| {
            let app = f.app.clone();
            let results = results.clone();
            thread::spawn(move || {
                let mut last = 0;
                for j in 0..40 {
                    let v = format!("t{t}-{j}");
                    let n = app.set_input(ViewInput::ComposeText(v.clone()));
                    assert!(n > last, "numbers rise within a thread");
                    last = n;
                    results.lock().unwrap().push((n, v));
                }
            })
        })
        .collect();
    for t in threads {
        t.join().unwrap();
    }
    f.wait("all applied", |a| a.inputs_applied() >= base + 160);
    let mut r = results.lock().unwrap().clone();
    r.sort();
    let numbers: Vec<u64> = r.iter().map(|(n, _)| *n).collect();
    assert_eq!(numbers, (base + 1..=base + 160).collect::<Vec<_>>(), "unique and contiguous");
    assert_eq!(f.app.compose().compose_text, r.last().unwrap().1, "applied in number order");
}

/// Reads every section synchronously inside `changed`: the documented
/// client rule. Counts finished notifications so a test can wait for one.
struct ReadsInside {
    app: OnceLock<Weak<GraffitoApp>>,
    done: AtomicUsize,
}

impl AppListener for ReadsInside {
    fn changed(&self, _sections: Vec<ViewSection>) {
        if let Some(a) = self.app.get().and_then(|w| w.upgrade()) {
            let _ = (a.ui(), a.modals(), a.settings(), a.backup_words(), a.import_key(), a.quiz(), a.home(), a.note(), a.compose());
        }
        self.done.fetch_add(1, Ordering::SeqCst);
    }
}

fn reads_inside(f: &Fixture) -> Arc<ReadsInside> {
    let l = Arc::new(ReadsInside { app: OnceLock::new(), done: AtomicUsize::new(0) });
    let _ = l.app.set(Arc::downgrade(&f.app));
    f.app.subscribe(l.clone());
    l
}

/// The salt stays through the create flow (Regenerate mixes it again) and is
/// spent when the user goes Back to Welcome: the shell clears it and a second
/// create without new text fails. A client that reads the section inside
/// `changed` (the documented rule) needs nothing more: its next salt applies.
#[test]
fn the_salt_is_cleared_after_a_create_and_a_new_one_applies_after_the_read_inside_changed() {
    let (f, _trace) = welcome();
    let l = reads_inside(&f);
    let n = f.app.set_input(ViewInput::EntropySalt(Secret::from("my own words")));
    f.wait("salt applied", |a| a.inputs_applied() >= n);
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateWithSalt(12)));
    f.wait("words", |a| a.route() == Route::BackupWords);
    f.app.dispatch(Action::BackupWords(BackupWordsAction::RegenerateWords));
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
    f.wait("regenerated", |a| a.ui().dice_count >= 1);
    assert_eq!(f.app.backup_words().entropy_salt.as_str(), "my own words", "kept for Regenerate");
    let before = l.done.load(Ordering::SeqCst);
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("welcome", |a| on_welcome(a));
    f.wait("notified after the clear", |_| l.done.load(Ordering::SeqCst) > before);
    f.wait("salt spent by Back", |a| a.backup_words().entropy_salt.as_str().is_empty());
    // A second create without new text fails with err=empty.
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateWithSalt(12)));
    f.wait("status set", |a| a.ui().status.contains("own"));
    assert_eq!(f.app.route(), Route::Onboarding);

    // No extra re-read: the new salt applies and creates again.
    let again = f.app.set_input(ViewInput::EntropySalt(Secret::from("new words")));
    f.wait("new salt applied", |a| a.inputs_applied() >= again);
    assert_eq!(f.app.backup_words().entropy_salt.as_str(), "new words", "accepted, not reverted");
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateWithSalt(18)));
    f.wait("second create", |a| a.route() == Route::BackupWords);
    assert_eq!(f.app.ui().backup_word_list.len(), 18);
}

/// The other half: a client that never reads is still rejected (the shell's
/// value wins), and the rejected input still consumes its number.
#[test]
fn a_client_that_never_reads_has_its_input_for_a_cleared_salt_rejected() {
    let (f, _trace) = welcome();
    let n = f.app.set_input(ViewInput::EntropySalt(Secret::from("my own words")));
    f.wait("salt applied", |a| a.inputs_applied() >= n);
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateWithSalt(12)));
    f.wait("words", |a| a.route() == Route::BackupWords);
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("welcome", |a| on_welcome(a));
    f.wait("salt spent by Back", |_| f.heard(ViewSection::BackupWords));
    let lost = f.app.set_input(ViewInput::EntropySalt(Secret::from("lost")));
    f.wait("lost processed", |a| a.inputs_applied() >= lost);
    assert!(f.app.backup_words().entropy_salt.as_str().is_empty(), "read: shell value, and acknowledged");
}

/// Quiz retry and Paste through the bridge with a listener that reads inside
/// `changed`: the first keystroke after each shell write is accepted.
#[test]
fn the_first_keystroke_after_a_shell_clear_or_a_paste_is_accepted_by_a_reading_client() {
    let (f, _trace) = welcome();
    let l = reads_inside(&f);
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    f.wait("words", |a| a.route() == Route::BackupWords);
    f.app.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue));
    f.wait("quiz", |a| a.route() == Route::Quiz);
    let n = f.app.set_input(ViewInput::QuizAnswer(Secret::from("apple")));
    f.wait("typed", |a| a.inputs_applied() >= n);
    let before = l.done.load(Ordering::SeqCst);
    f.app.dispatch(Action::BackupWords(BackupWordsAction::BackupContinue)); // a new quiz clears the answer
    f.wait("cleared", |a| a.quiz().quiz_answer.as_str().is_empty());
    f.wait("notified", |_| l.done.load(Ordering::SeqCst) > before);
    let k = f.app.set_input(ViewInput::QuizAnswer(Secret::from("z")));
    f.wait("keystroke applied", |a| a.inputs_applied() >= k);
    assert_eq!(f.app.quiz().quiz_answer.as_str(), "z", "not reverted");

    // Paste, then one keystroke.
    while f.app.route() != Route::Onboarding {
        f.app.dispatch(Action::Ui(UiAction::NavBack));
        thread::sleep(Duration::from_millis(50));
    }
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorImport));
    f.wait("import", |a| a.route() == Route::ImportKey);
    *f.host.clipboard.lock().unwrap() = Some(TEST_WORDS.into());
    let before = l.done.load(Ordering::SeqCst);
    f.app.dispatch(Action::ImportKey(ImportKeyAction::PasteImport));
    f.wait("pasted", |a| a.import_key().import_text.as_str() == TEST_WORDS);
    f.wait("notified", |_| l.done.load(Ordering::SeqCst) > before);
    let k = f.app.set_input(ViewInput::ImportText(Secret::from("abandon")));
    f.wait("keystroke applied", |a| a.inputs_applied() >= k);
    assert_eq!(f.app.import_key().import_text.as_str(), "abandon", "not reverted");
}

/// A paste with an empty clipboard shows a notice on the import screen
/// (a view field, not the status), leaves readiness alone, and the notice is
/// gone after Back, so Welcome never shows it.
#[test]
fn an_import_paste_error_is_a_notice_that_back_clears() {
    let (f, _trace) = welcome();
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorImport));
    f.wait("import", |a| a.route() == Route::ImportKey);
    f.app.dispatch(Action::ImportKey(ImportKeyAction::PasteImport));
    f.wait("notice", |a| a.import_key().import_notice == graffito_shell::copy::IMPORT_CLIPBOARD_EMPTY);
    assert!(!f.app.import_key().import_ready);
    assert!(f.app.ui().status.is_empty(), "not the status path");
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("welcome", |a| on_welcome(a));
    f.wait("cleared", |a| a.import_key().import_notice.is_empty());
    assert!(f.app.ui().status.is_empty());
}

#[test]
fn read_path_actions_run_through_the_real_driver() {
    let f = Fixture::start(true, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    f.app.dispatch(Action::Notebooks(NotebooksAction::OpenNotebook(0)));
    f.wait("home", |a| a.route() == Route::Home);
    assert_eq!(f.app.home().published_seq, 0);
    assert!(!f.app.home().filter_only_mode);
    // Only-mode is one action and shows in the next published view.
    // A key nobody has sent from means "show all": the mode stays off.
    f.app.dispatch(Action::Home(HomeAction::ShowOnlySenders(vec!["bcrt1p-someone".into()])));
    f.app.dispatch(Action::Home(HomeAction::ShowOnlySenders(vec![f.app.ui().address])));
    f.wait("only mode on", |a| a.home().filter_only_mode);
    f.app.dispatch(Action::Home(HomeAction::ShowOnlySenders(vec![])));
    f.wait("only mode off", |a| !a.home().filter_only_mode);
    // The receive address zoom names itself; a bad public-key row opens nothing.
    f.app.dispatch(Action::Ui(UiAction::OpenQrZoom(QrZoomTarget::PublicKeyRow(9))));
    f.app.dispatch(Action::Ui(UiAction::OpenQrZoom(QrZoomTarget::ReceiveAddress)));
    f.wait("zoom open", |a| a.ui().qr_zoom_open);
    let ui = f.app.ui();
    assert_eq!(ui.qr_zoom_title, "Receive address");
    assert_eq!(ui.qr_zoom_value, ui.address);
    assert_eq!(f.app.home().published_seq, 0, "nothing was published");
}

// ---- scanner (real mode) ----

use crate::scan_tests::{push, ADDR};

#[test]
fn scan_actions_open_the_overlay_and_a_decoded_frame_closes_it_through_the_shell() {
    let f = Fixture::start(true, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    f.app.dispatch(Action::Contacts(ContactsAction::ContactScan));
    f.wait("overlay", |a| a.ui().scanning && a.modals().scan_purpose == Some(ScanPurpose::Contact));
    let m = f.app.modals();
    assert_eq!(m.scan_hint, ScanPurpose::Contact.hint());
    assert!(!m.scan_secure);
    let s = f.app.scan_session();
    assert_eq!(push(&s, ADDR.as_bytes(), 3), ScanStep::Done);
    f.wait("overlay closed by the shell", |a| !a.ui().scanning && a.modals().scan_purpose.is_none());

    // Cancel: the session of a cancelled scan fails.
    f.app.dispatch(Action::Change(ChangeAction::ChangeScan));
    f.wait("overlay", |a| a.ui().scanning && a.modals().scan_purpose == Some(ScanPurpose::Change));
    let s2 = f.app.scan_session();
    f.app.dispatch(Action::Ui(UiAction::CancelScan));
    f.wait("closed", |a| !a.ui().scanning);
    assert_eq!(push(&s2, ADDR.as_bytes(), 0), ScanStep::Failed { reason: "cancelled".into() });
    // A stale session from before a new scan is refused too.
    f.app.dispatch(Action::Change(ChangeAction::ChangeScan));
    f.wait("overlay", |a| a.ui().scanning);
    assert_eq!(push(&s2, ADDR.as_bytes(), 0), ScanStep::Failed { reason: "cancelled".into() });
    f.app.dispatch(Action::Ui(UiAction::CancelScan));
}

/// Contacts opened from Settings, through the real driver: a tap and a decoded
/// QR open the editor, never Compose, and the client's one back action walks
/// out to Settings.
#[test]
fn contacts_from_settings_edit_and_never_pick() {
    let f = Fixture::start(true, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    f.app.dispatch(Action::Notebooks(NotebooksAction::SettingsOpen));
    f.app.dispatch(Action::Settings(SettingsAction::OpenContacts));
    f.wait("contacts", |a| a.route() == Route::Contacts && a.ui().pick_mode == "manage");
    f.app.dispatch(Action::Contacts(ContactsAction::ContactScan));
    f.wait("overlay", |a| a.ui().scanning);
    assert_eq!(push(&f.app.scan_session(), ADDR.as_bytes(), 3), ScanStep::Done);
    f.wait("scanner closed", |a| !a.ui().scanning);
    f.wait("editor", |a| a.ui().rename_address == ADDR);
    assert_eq!(f.app.route(), Route::Contacts);
    // The one back action: the editor first, then the screen.
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("editor closed", |a| a.ui().rename_address.is_empty());
    assert_eq!(f.app.route(), Route::Contacts);
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("settings", |a| a.route() == Route::Settings);
    f.app.dispatch(Action::Ui(UiAction::NavBack));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
}

/// A scan open while Contacts changes between picker and "manage" answers
/// nobody: its result arrives after the change, through the production session.
#[test]
fn a_scan_does_not_cross_between_the_picker_and_contacts_from_settings() {
    let compose = || Action::Home(HomeAction::ComposeOpen);
    let sweep = || Action::Settings(SettingsAction::SweepOpen);
    let manage = || Action::Settings(SettingsAction::OpenContacts);
    let f = Fixture::start(true, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    for (from, to, mode) in [
        (manage(), compose(), "compose"),
        (manage(), sweep(), "sweep"),
        (compose(), manage(), "manage"),
        (sweep(), manage(), "manage"),
    ] {
        f.app.dispatch(from);
        f.app.dispatch(Action::Contacts(ContactsAction::ContactScan));
        f.wait("overlay", |a| a.ui().scanning);
        let s = f.app.scan_session();
        f.app.dispatch(to);
        push(&s, ADDR.as_bytes(), 3);
        // Something after the result, to know that it was handled.
        let toast = f.app.ui().toast_nonce;
        f.app.dispatch(Action::Ui(UiAction::CopyText("address".into(), "x".into())));
        f.wait("handled", |a| a.ui().toast_nonce != toast);
        let ui = f.app.ui();
        assert_eq!((f.app.route(), ui.pick_mode.as_str()), (Route::Contacts, mode));
        assert_eq!((ui.rename_address.as_str(), ui.sweep_dest.as_str(), ui.contact_input.as_str()), ("", "", ""), "{mode}");
        assert!(!ui.directed && !ui.scanning, "{mode}");
    }
}

#[test]
fn inject_scan_in_a_real_app_follows_the_test_hooks_feature() {
    let f = Fixture::start(true, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    f.app.dispatch(Action::Contacts(ContactsAction::ContactScan));
    f.wait("overlay", |a| a.ui().scanning);
    let step = f.app.inject_scan(ADDR.into());
    if cfg!(feature = "test-hooks") {
        assert_eq!(step, ScanStep::Done);
        f.wait("closed", |a| !a.ui().scanning);
    } else {
        assert!(matches!(step, ScanStep::Failed { .. }));
        assert!(f.app.ui().scanning);
        f.app.dispatch(Action::Ui(UiAction::CancelScan));
    }
}


// ---- key scan (real mode) ----

use crate::scan_tests::{compact, LEGAL};

/// The key scan end to end against the real shell: the overlay opens
/// capture-proof, a compact SeedQR frame lands in the import field as the
/// mnemonic and runs the live detection, and a QR with no key leaves the
/// field alone and shows the notice.
fn key_scan_flow(f: &Fixture) {
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("onboarding", |a| on_welcome(a));
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportScan));
    f.wait("overlay", |a| a.ui().scanning && a.modals().scan_purpose == Some(ScanPurpose::ImportKey));
    let m = f.app.modals();
    assert!(m.scan_secure, "a key scan is capture-proof");
    assert_eq!(m.scan_hint, ScanPurpose::ImportKey.hint());
    let s = f.app.scan_session();
    assert_eq!(push(&s, &compact(LEGAL), 5), ScanStep::Done);
    f.wait("closed", |a| !a.ui().scanning && a.modals().scan_purpose.is_none());
    f.wait("the mnemonic in the field", |a| a.import_key().import_text.as_str() == LEGAL);
    f.wait("live detection ran", |a| a.import_key().import_ready);
    assert!(matches!(f.app.import_key().import_feedback_kind, ImportFeedbackKind::Valid(_)));

    // The standard (digit) SeedQR of the same phrase, over a typed value.
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportChanged(Secret::from("abandon"))));
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportScan));
    f.wait("overlay", |a| a.ui().scanning && a.modals().scan_purpose == Some(ScanPurpose::ImportKey));
    let s = f.app.scan_session();
    assert_eq!(push(&s, legal_digits().as_bytes(), 0), ScanStep::Done);
    // Wait for the overlay to close before reading the field: the field
    // already holds LEGAL from the first scan, so a wait on it would pass at
    // once, and a next scan opened (its session taken) while this one is
    // still open sees a stale generation and its frame comes back "cancelled".
    f.wait("closed again", |a| !a.ui().scanning && a.modals().scan_purpose.is_none());
    assert_eq!(f.app.import_key().import_text.as_str(), LEGAL, "the scan replaced the typed text");

    // A QR with no key: the field keeps the phrase, the notice says why.
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportScan));
    f.wait("overlay again", |a| a.ui().scanning && a.modals().scan_purpose == Some(ScanPurpose::ImportKey));
    let s = f.app.scan_session();
    let blob: Vec<u8> = (0..17u8).map(|i| 0x80 | i).collect();
    assert_eq!(push(&s, &blob, 0), ScanStep::Done);
    f.wait("notice", |a| a.import_key().import_notice == graffito_shell::copy::IMPORT_SCAN_UNREADABLE);
    assert!(!f.app.ui().scanning);
    assert_eq!(f.app.import_key().import_text.as_str(), LEGAL, "field unchanged");
}

/// The standard SeedQR digits of [`LEGAL`] (entropy 16 x 0x7f).
fn legal_digits() -> String {
    app_core::seedqr::encode_standard(&app_core::seedqr::decode_compact(&[0x7f; 16]).unwrap())
}

#[test]
fn a_key_scan_lands_in_the_import_field_through_the_real_shell() {
    let f = Fixture::start(false, false);
    key_scan_flow(&f);
}

/// Runs in a child process (see the next test) with stdout NOT captured.
#[test]
fn key_scan_child() {
    if std::env::var("GRAFFITO_KEY_SCAN_CHILD").is_err() {
        return;
    }
    let f = Fixture::start(false, false);
    key_scan_flow(&f);
}

/// Nothing a key scan prints names the key: not the words, not the SeedQR
/// digits or entropy, not even the payload length.
#[test]
fn a_key_scan_never_reaches_stdout() {
    if std::env::var("GRAFFITO_KEY_SCAN_CHILD").is_ok() {
        return;
    }
    let exe = std::env::current_exe().unwrap();
    let out = std::process::Command::new(exe)
        .args(["--exact", "real_tests::key_scan_child", "--nocapture", "--test-threads=1"])
        .env("GRAFFITO_KEY_SCAN_CHILD", "1")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "child failed: {text}");
    // The child really ran the flow (a skipped child would pass the checks below).
    assert!(text.contains("1 passed"), "{text}");
    let done: Vec<&str> = text.lines().filter(|l| l.contains("cb: scan done")).collect();
    assert_eq!(done, vec!["cb: scan done purpose=import-key"; 3], "{text}");
    let digits = legal_digits();
    for leak in ["legal", "winner", "yellow", "7f7f", digits.as_str(), &digits[..16]] {
        assert!(!text.contains(leak), "{leak:?} reached a log line:\n{text}");
    }
    // The compact payload's raw bytes (a run of 0x7f), in either stream.
    for stream in [&out.stdout, &out.stderr] {
        assert!(!stream.windows(8).any(|w| w == [0x7f; 8]), "the raw entropy reached a log:\n{text}");
    }
    // No "redacted" placeholder (a Secret's Debug form) and no length of any
    // payload or of the phrase it became: compact (16), the digits (48), the
    // phrase, or the 17-byte refused blob.
    assert!(!text.contains("redacted"), "a redacted secret reached a log:\n{text}");
    for n in [16, 17, digits.len(), LEGAL.len()] {
        assert!(!text.contains(&format!("len={n}")), "a key length (len={n}) reached a log:\n{text}");
    }
}

/// Fixed throwaway dice rolls for [`a_dice_create_never_reaches_stdout`]:
/// 50 rolls, the minimum for 12 words. Not anyone's seed.
const DICE_ROLLS: &str = "16253442615352616423143565124631254362514625314236";

/// Runs in a child process (see the next test) with stdout NOT captured:
/// the real dice create, from Welcome to the recovery words.
#[test]
fn dice_create_child() {
    if std::env::var("GRAFFITO_DICE_CHILD").is_err() {
        return;
    }
    let (f, _trace) = welcome();
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDice(12)));
    f.wait("dice", |a| a.route() == Route::Dice);
    for c in DICE_ROLLS.chars() {
        f.app.dispatch(Action::Ui(UiAction::DiceRoll(c.to_digit(10).unwrap() as i32)));
    }
    f.wait("every roll", |a| a.ui().dice_count as usize == DICE_ROLLS.len());
    f.app.dispatch(Action::Dice(DiceAction::DiceContinue));
    f.wait("recovery words", |a| a.route() == Route::BackupWords);
    let want = app_core::identity::mnemonic_from_dice(DICE_ROLLS, 12).unwrap().to_string();
    let ui = f.app.ui();
    let shown: Vec<&str> = ui.backup_word_list.iter().map(|w| w.as_str()).collect();
    // `assert!`, not `assert_eq!`: a failure must not print the phrase.
    assert!(shown.join(" ") == want, "the dice phrase is not the one shown");
}

/// Runs [`dice_create_child`] in a child process; its stdout and stderr.
fn dice_child_output(show_words: bool) -> String {
    let exe = std::env::current_exe().unwrap();
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["--exact", "real_tests::dice_create_child", "--nocapture", "--test-threads=1"])
        .env("GRAFFITO_DICE_CHILD", "1")
        .env_remove("APP_TEST_SHOW_WORDS");
    if show_words {
        cmd.env("APP_TEST_SHOW_WORDS", "1");
    }
    let out = cmd.output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "child failed: {text}");
    // The child really ran the flow (a skipped child would pass any check).
    assert!(text.contains("1 passed"), "{text}");
    assert!(text.contains("cb: dice-continue rolls=50 words="), "no dice-continue line:\n{text}");
    text
}

/// What of the dice seed a log holds: the rolls, any 8-hex window of the
/// seed entropy, or any run of 3 consecutive phrase words, in order, as
/// whole words. Runs, not single words: a lone BIP-39 word ("private",
/// "accept") also turns up in fixed log text, while 3 in phrase order do
/// not by accident.
fn dice_seed_leaks(text: &str) -> Vec<String> {
    let mut leaks = Vec::new();
    if text.contains(DICE_ROLLS) {
        leaks.push("the rolls".into());
    }
    let hex_all = hex::encode(app_core::identity::dice_entropy(DICE_ROLLS).unwrap());
    let lower = text.to_ascii_lowercase();
    for i in 0..=hex_all.len() - 8 {
        if lower.contains(&hex_all[i..i + 8]) {
            leaks.push(format!("entropy hex {}", &hex_all[i..i + 8]));
        }
    }
    let phrase = app_core::identity::mnemonic_from_dice(DICE_ROLLS, 12).unwrap().to_string();
    let words: Vec<&str> = phrase.split(' ').collect();
    let tokens: Vec<&str> = text.split(|c: char| !c.is_ascii_alphabetic()).filter(|t| !t.is_empty()).collect();
    for j in 0..=words.len() - 3 {
        if tokens.windows(3).any(|t| t == &words[j..j + 3]) {
            leaks.push(format!("words {}-{}", j + 1, j + 3));
        }
    }
    leaks
}

/// Nothing a dice create prints names the seed: not the rolls, not any part
/// of the entropy hash shown on screen, not 3 phrase words in a row. A value
/// check, the twin of the source scan in
/// `graffito-shell/tests/no_secret_in_logs.rs` (which can only see names).
#[test]
fn a_dice_create_never_reaches_stdout() {
    if std::env::var("GRAFFITO_DICE_CHILD").is_ok() {
        return;
    }
    let text = dice_child_output(false);
    let leaks = dice_seed_leaks(&text);
    assert!(leaks.is_empty(), "the dice seed reached a log: {leaks:?}\n{text}");
    // Negative control: where test hooks are on, the env-gated automation
    // hook prints the phrase, and the check must see all of it (every one
    // of the 10 runs of 3).
    if graffito_platform::test_hooks_enabled() {
        let shown = dice_child_output(true);
        assert!(
            dice_seed_leaks(&shown).iter().filter(|l| l.starts_with("words ")).count() == 10,
            "the leak check missed the phrase the automation hook printed:\n{shown}"
        );
    }
}

/// The build-type default reaches the shell through `AppConfig` (Fable F1,
/// 2026-12-18): a fresh real app started with the release default publishes
/// "Block screenshots" on, one started with the debug default publishes off.
#[test]
fn the_block_screenshots_build_default_reaches_the_published_view() {
    let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
    std::env::remove_var("APP_KEY");
    for default in [true, false] {
        let host = Arc::new(RecHost::default());
        let dir = std::env::temp_dir().join(format!("graffito-ffi-shots-{default}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app = start_app(
            AppConfig {
                data_dir: dir.to_string_lossy().into_owned(),
                network: Some("testnet4".into()),
                block_screenshots_default: default,
                can_ask_to_unlock: false,
                asks_import_questions: false, new_notebooks: false,
            },
            host,
            RealOpts { offline: true, ..Default::default() },
        )
        .unwrap();
        let end = Instant::now() + Duration::from_secs(30);
        while app.route() != Route::Terms {
            assert!(Instant::now() < end, "never booted");
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(app.settings().block_screenshots, default, "default={default}");
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
    drop(guard);
}

/// The saved-wallet guard across a real relaunch (Fable note 9): a key saved
/// by one run, a keyless relaunch that does NOT clear the memory keychain
/// (auto-unlock off, so the boot probe finds it), and the create refused
/// until the acknowledgement. One `REAL_LOCK` hold from the save to the
/// cleanup, so no other test's keyless start can delete the key in between.
#[test]
fn a_relaunch_with_a_saved_key_refuses_a_create_until_acknowledged() {
    let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    mem_delete_key();
    // Run 1: import, which saves the key.
    let f = Fixture::start_locked(guard, false, false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("welcome", |a| on_welcome(a));
    f.app.dispatch(Action::ImportKey(ImportKeyAction::ImportConfirm(Secret::from(TEST_WORDS))));
    f.wait("notebooks", |a| a.route() == Route::Notebooks);
    let saved = mem_load_key().expect("the import saved the key");
    let guard = f.into_guard();

    // Run 2: keyless relaunch (fresh data dir, so auto-unlock is off and the
    // probe runs), memory keychain kept.
    let f = Fixture::start_locked(guard, false, false, false);
    f.wait("terms", |a| a.route() == Route::Terms);
    f.app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    f.wait("welcome with the saved key found", |a| on_welcome(a) && a.onboarding().saved_key_present);
    let o = f.app.onboarding();
    assert!(o.create_replaces_saved && !o.create_guard_pending, "guarded by the found file, not the pending check");

    // Refused: an ordered marker after the create proves it was handled.
    let dice = f.app.ui().dice_count;
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    f.app.dispatch(Action::Ui(UiAction::DiceRoll(1)));
    f.wait("the marker after the create", |a| a.ui().dice_count == dice + 1);
    assert_eq!(f.app.route(), Route::Onboarding, "the create was refused");
    assert_eq!(mem_load_key().as_deref(), Some(saved.as_str()), "the saved key is unchanged");

    // Acknowledged: the create proceeds.
    f.app.dispatch(Action::Onboarding(OnboardingAction::CreateAcknowledgeReplace));
    f.app.dispatch(Action::Onboarding(OnboardingAction::DoorCreateDevice(12)));
    f.wait("backup words after the acknowledgement", |a| a.route() == Route::BackupWords);
    assert_eq!(mem_load_key().as_deref(), Some(saved.as_str()), "nothing is saved before the quiz");
    // Cleanup while the lock is still held.
    mem_delete_key();
}

/// `AppConfig::new_notebooks` reaches the view, and with it off the view is the default.
#[test]
fn the_new_notebooks_are_offered_only_when_the_app_asks() {
    let f = Fixture::start(true, false);
    f.wait("welcome", |a| !a.onboarding().welcome_busy);
    assert_eq!(f.app.nbk_list(), graffito_shell::NbkListView::default());
    f.app.shutdown();
    let dir = std::env::temp_dir().join(format!("graffito-ffi-nbk-{}", std::process::id()));
    std::env::remove_var("APP_KEY"); // for Welcome, below; `f` holds the lock
    mem_delete_key();
    let config = AppConfig {
        data_dir: dir.to_string_lossy().into_owned(),
        network: Some("regtest".into()),
        block_screenshots_default: false,
        can_ask_to_unlock: false,
        asks_import_questions: false,
        new_notebooks: true,
    };
    let app = start_app(config, f.host.clone(), RealOpts { offline: true, ..Default::default() }).expect("slot freed");
    let end = std::time::Instant::now() + Duration::from_secs(30);
    while !app.nbk_list().offered {
        assert!(std::time::Instant::now() < end, "never offered");
        std::thread::sleep(Duration::from_millis(10));
    }
    // The hint about a card's check words comes through the real order of a paste.
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let end = std::time::Instant::now() + Duration::from_secs(30);
        while !done() {
            assert!(std::time::Instant::now() < end, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    let words = "shield aware surprise author amused stock exist game";
    let hint = graffito_shell::copy::notebooks_cards::IMPORT_HAS_CHECK_WORDS;
    let said = || app.import_key().import_feedback;
    wait("terms", &|| app.route() == Route::Terms);
    app.dispatch(Action::Terms(TermsAction::AcceptTerms));
    wait("welcome", &|| on_welcome(&app) && !app.onboarding().welcome_busy);
    app.dispatch(Action::Onboarding(OnboardingAction::DoorImport));
    wait("import", &|| app.route() == Route::ImportKey);
    *f.host.clipboard.lock().unwrap() = Some(words.into());
    app.dispatch(Action::ImportKey(ImportKeyAction::PasteImport));
    wait("the hint after a paste", &|| said() == hint);
    app.dispatch(Action::ImportKey(ImportKeyAction::ImportChanged(Secret::from(words))));
    wait("no hint for what is typed", &|| said() == "8 of 12 words");
    app.dispatch(Action::ImportKey(ImportKeyAction::ImportFieldLeft));
    wait("the hint after leaving", &|| said() == hint);
    app.shutdown();
    let _ = std::fs::remove_dir_all(&dir);
}
