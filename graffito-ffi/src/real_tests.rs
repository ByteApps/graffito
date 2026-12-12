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

static REAL_LOCK: Mutex<()> = Mutex::new(());
static DIRS: AtomicUsize = AtomicUsize::new(0);

/// The public BIP-39 test vector. Not a real key.
const TEST_WORDS: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

#[derive(Default)]
struct RecHost {
    calls: Mutex<Vec<String>>,
    clipboard: Mutex<Option<String>>,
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
    fn pick_file(&self, filters: Vec<FileFilter>) -> Option<String> {
        self.rec(format!("pick_file:{}", filters.len()));
        None
    }
    fn save_file(&self, name: String) -> Option<String> {
        self.rec(format!("save_file:{name}"));
        None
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
        true
    }
    fn set_secure_screen(&self, on: bool) {
        self.rec(format!("set_secure_screen:{on}"));
    }
}

/// Records every notification and where it ran; optionally calls back into
/// the app from inside the notification.
struct Rec {
    log: Mutex<Vec<(ThreadId, Vec<ViewSection>)>>,
    app: OnceLock<Weak<GraffitoApp>>,
    reentrant: bool,
    reentrant_done: Mutex<Sender<()>>,
}

impl AppListener for Rec {
    fn changed(&self, sections: Vec<ViewSection>) {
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
        self.log.lock().unwrap().push((thread::current().id(), sections));
    }
}

struct Fixture {
    app: Arc<GraffitoApp>,
    host: Arc<RecHost>,
    rec: Arc<Rec>,
    dir: std::path::PathBuf,
    reentrant_rx: std::sync::mpsc::Receiver<()>,
    /// Last field: fields drop in order, so the lock outlives `app`'s join.
    _guard: MutexGuard<'static, ()>,
}

impl Fixture {
    /// `key`: boot with `APP_KEY` (a loaded identity) or without (onboarding).
    fn start(key: bool, reentrant: bool) -> Fixture {
        let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        std::env::set_var("GRAFFITO_KEYCHAIN_MEMORY", "1");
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
        });
        let app = GraffitoApp::start_real(
            AppConfig { data_dir: dir.to_string_lossy().into_owned(), network: Some("testnet4".into()) },
            host.clone(),
            true,
        )
        .expect("start_real");
        let _ = rec.app.set(Arc::downgrade(&app));
        app.subscribe(rec.clone());
        Fixture { app, host, rec, dir, reentrant_rx, _guard: guard }
    }

    fn wait(&self, what: &str, cond: impl Fn(&GraffitoApp) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        while !cond(&self.app) {
            assert!(Instant::now() < end, "timed out waiting for: {what}");
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn heard(&self, s: ViewSection) -> bool {
        self.rec.log.lock().unwrap().iter().any(|(_, v)| v.contains(&s))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // `app` drops after this body, still under `_guard`, and joins the actor.
        let _ = std::fs::remove_dir_all(&self.dir);
        std::env::remove_var("APP_KEY");
        graffito_platform::trace::stop();
    }
}

#[test]
fn boots_to_the_terms_gate_then_the_notebook_list() {
    let f = Fixture::start(true, false);
    f.wait("first publish (terms gate)", |a| a.route() == Route::Terms);
    assert!(f.app.ui().terms_accept_mode);
    assert!(f.heard(ViewSection::Ui), "listener must hear the boot publish");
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
    f.wait("onboarding", |a| a.route() == Route::Onboarding);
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
    assert!(f.heard(ViewSection::Ui), "route is in the Ui section");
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
    f.wait("onboarding", |a| a.route() == Route::Onboarding);
    *f.host.clipboard.lock().unwrap() = Some(TEST_WORDS.into());
    // PasteImport queues Effect::Invoke(ImportChanged(text)); only that
    // second handler writes the feedback line.
    f.app.dispatch(Action::ImportKey(ImportKeyAction::PasteImport));
    f.wait("feedback from the invoked handler", |a| !a.import_key().import_feedback.is_empty());
    assert_eq!(f.host.count("clipboard_text"), 1);
    assert!(f.app.import_key().import_feedback_ok, "{}", f.app.import_key().import_feedback);
}

#[test]
fn worker_thread_results_reach_the_listener_through_the_queue() {
    // The boot "ready" flag is set by a timer worker that can only get to
    // State through `post`; the saved-key probe is a keychain worker doing the
    // same. Both are offline.
    let f = Fixture::start(false, false);
    graffito_platform::keychain::store_secret_protected("identity-key", TEST_WORDS, false).expect("memory keychain");
    f.wait("ready flag posted by a worker", |a| a.modals().ready);
    assert!(f.heard(ViewSection::Modals));
    f.wait("probe result posted by a worker", |a| a.onboarding().saved_key_present);
    assert!(f.heard(ViewSection::Onboarding));
    let me = thread::current().id();
    assert!(f.rec.log.lock().unwrap().iter().all(|(t, _)| *t != me));
    graffito_platform::keychain::delete_secret("identity-key").expect("cleanup");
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

#[test]
fn constructing_and_booting_make_no_keychain_call_on_the_callers_thread() {
    let guard = REAL_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    drop(guard); // Fixture::start takes it again; trace must start first.
    graffito_platform::trace::start();
    let f = Fixture::start(false, false);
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
    let calls = graffito_platform::trace::calling_threads();
    assert!(!calls.contains(&me), "a keychain call ran on the caller's thread");
}

#[test]
fn a_second_real_app_is_refused_and_fixture_apps_refuse_nothing() {
    let f = Fixture::start(false, false);
    let second = GraffitoApp::start_real(
        AppConfig { data_dir: f.dir.to_string_lossy().into_owned(), network: None },
        f.host.clone(),
        true,
    );
    assert!(matches!(second, Err(GraffitoError::AlreadyRunning)));
    assert!(matches!(f.app.load_fixture("home".into()), Err(GraffitoError::NotFixtureMode)));
    // Fixture mode is independent of the real app.
    let fx = GraffitoApp::new_fixture("home".into()).expect("fixture");
    assert_eq!(fx.route(), Route::Home);
}
