//! The key and its cloud backup, on the reading side, against a backup that is
//! made up here. Through the driver's own dispatch, on a key store item and a
//! `config.json` of each test's own.

use super::boot::{boot_state, BootOptions};
use super::cloud_key::*;
use super::boot_keys::{ScriptedQuantum, SCRIPTED_QUANTUM, SCRIPTED_UNLOCKS, WORKERS_BY_HAND};
use super::key_state::{AT_SEED_STORE, FAIL_NEXT_OPEN, FAIL_NEXT_SEED_STORE, SEED_ACCOUNT};
use super::*;
use crate::copy;
use crate::driver::Ctx;
use crate::*;
use graffito_platform::keychain::{
    backup_id, BackupEntryState as Entry, BackupFields, BackupId, BackupStamp, CloudAvailability as Availability,
    BackupClear, BackupWrite, ClearFor, CloudBackupKind as Kind, Unsettled,
};
use std::sync::{Mutex, MutexGuard};
use std::thread::ThreadId;
use std::time::Duration;

// The platform's own Block Store code and its store in memory. The shell never builds
// with the feature that has them, so the files are taken in here.
mod backup_record {
    pub use graffito_platform::keychain::*;
}
mod backup_state {
    pub use graffito_platform::keychain::*;
}
#[path = "../../../graffito-platform/src/keychain/block_store.rs"]
#[allow(dead_code)]
mod block_store;
#[path = "../../../graffito-platform/src/keychain/block_store_mem.rs"]
#[allow(dead_code)]
mod block_store_mem;
mod write_tests;
use block_store::BlockStore;
use block_store_mem::MemBlockStore;

// ---- the backup of a test ----

pub(in crate::app) struct Script {
    pub kind: Kind,
    pub stamp: BackupStamp,
    /// What the next reads of the entry and of the service find.
    pub finds: (Availability, Entry),
    pub presence: Result<(), String>,
    /// `None`: the real answer about the test's own item.
    pub item: Option<Result<bool, String>>,
    pub backup: Result<Option<Zeroizing<String>>, String>,
    pub dead_key: Result<bool, String>,
    /// Every call that leaves the shell, with the thread it ran on.
    pub calls: Vec<(&'static str, ThreadId)>,
    /// The ids the last verified read was told to hold back.
    pub removed: Vec<BackupId>,
    /// Block Store in memory under the platform's own rules, in place of `finds` and
    /// `backup`. Without it a write and a clear get no answer.
    pub mem: Option<MemBlockStore>,
}

pub(in crate::app) struct FakeBackup(Mutex<Script>);

thread_local! {
    static FAKE: RefCell<Option<Arc<FakeBackup>>> = const { RefCell::new(None) };
}

pub(in crate::app) type Fake = Option<Arc<FakeBackup>>;

pub(in crate::app) fn fake_here() -> Fake {
    FAKE.with(|f| f.borrow().clone())
}

pub(in crate::app) fn stamp(availability: Availability, state: Entry) -> BackupStamp {
    BackupStamp { availability, state, fresh: true }
}

/// Takes the backup out again with the test.
pub(in crate::app) struct Installed(Arc<FakeBackup>);

impl std::ops::Deref for Installed {
    type Target = FakeBackup;
    fn deref(&self) -> &FakeBackup {
        &self.0
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        FAKE.with(|f| *f.borrow_mut() = None);
    }
}

impl FakeBackup {
    /// From here on this test's thread has a backup of this kind, not asked yet.
    pub(in crate::app) fn install(kind: Kind) -> Installed {
        let fake = Arc::new(FakeBackup(Mutex::new(Script {
            kind,
            stamp: BackupStamp { availability: Availability::Unknown, state: Entry::Unread, fresh: false },
            finds: (Availability::Available, Entry::None),
            presence: Ok(()),
            item: None,
            backup: Err("nothing scripted".into()),
            dead_key: Ok(false),
            calls: Vec::new(),
            removed: Vec::new(),
            mem: None,
        })));
        FAKE.with(|f| *f.borrow_mut() = Some(fake.clone()));
        Installed(fake)
    }

    #[must_use = "the lock"]
    pub(in crate::app) fn at(&self) -> MutexGuard<'_, Script> {
        self.0.lock().unwrap()
    }

    fn call(&self, what: &'static str) -> MutexGuard<'_, Script> {
        let mut s = self.at();
        s.calls.push((what, std::thread::current().id()));
        s
    }

    pub(in crate::app) fn kind(&self) -> Kind {
        self.at().kind
    }
    pub(in crate::app) fn stamp(&self) -> BackupStamp {
        self.at().stamp
    }
    pub(in crate::app) fn set(&self, stamp: BackupStamp) {
        self.at().stamp = stamp;
    }
    /// The platform's code over [`Script::mem`].
    fn store(&self) -> Option<BlockStore> {
        self.at().mem.clone().map(|mem| BlockStore::new(Box::new(mem)))
    }
    pub(in crate::app) fn write(&self, text: &str, ack: Option<BackupId>, removed: &[BackupId], wanted: impl FnOnce() -> bool) -> BackupWrite {
        drop(self.call("write"));
        let Some(store) = self.store() else { return BackupWrite::NotNow(Availability::Unknown) };
        let (did, stamp) = store.write(text, ack, removed, wanted);
        self.set(stamp);
        did
    }
    pub(in crate::app) fn clear(&self, account: &str, id: BackupId, why: ClearFor, anyway: bool, wanted: impl FnOnce() -> bool) -> BackupClear {
        drop(self.call("clear"));
        let Some(store) = self.store() else { return BackupClear::NotNow(Availability::Unknown) };
        let own_key = || matches!(keychain::load_secret_protected(account, "test"), Ok(Some(text)) if backup_id(&text) == id);
        let (did, stamp) = store.clear(id, why, anyway, own_key, wanted);
        self.set(stamp);
        did
    }
    pub(in crate::app) fn refresh(&self, entry: bool) -> BackupStamp {
        drop(self.call(if entry { "entry" } else { "availability" }));
        if let Some(store) = self.store() {
            let stamp = if entry { store.probe() } else { store.probe_availability(self.stamp()) };
            self.set(stamp);
            return stamp;
        }
        let mut s = self.at();
        let (availability, state) = s.finds;
        s.stamp = stamp(availability, if entry { state } else { s.stamp.state });
        s.stamp
    }
    pub(in crate::app) fn presence(&self) -> Result<(), String> {
        // The prompt can stay up for long: the backup's turn is free meanwhile.
        let (free, waits) = std::sync::mpsc::channel();
        std::thread::spawn(move || on_backup_worker(|| free.send(())));
        waits.recv_timeout(Duration::from_secs(20)).expect("a prompt holds up a question to the backup");
        self.call("presence").presence.clone()
    }
    pub(in crate::app) fn item_present(&self, account: &str) -> Result<bool, String> {
        let scripted = self.call("item").item.clone();
        scripted.unwrap_or_else(|| keychain::item_present(account))
    }
    pub(in crate::app) fn read_local(&self, account: &str) -> Result<Option<Zeroizing<String>>, String> {
        drop(self.call("local"));
        keychain::load_secret_protected(account, "test")
    }
    pub(in crate::app) fn read_backup(&self, removed: &[BackupId]) -> Result<Option<Zeroizing<String>>, String> {
        let mut s = self.call("backup");
        s.removed = removed.to_vec();
        if s.mem.is_some() {
            drop(s);
            return self.store().expect("just seen").read_verified(removed);
        }
        s.backup.clone()
    }
    pub(in crate::app) fn opens(&self) {
        drop(self.call("opens"));
    }
    pub(in crate::app) fn remove_invalidated(&self) -> Result<bool, String> {
        self.call("dead-key").dead_key.clone()
    }
}

// ---- a phone ----

const X: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const Y: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
const NET: Network = Network::Testnet4;
const ALL: [Availability; 5] = [
    Availability::Available,
    Availability::NoScreenLock,
    Availability::NotReady,
    Availability::NoPlayServices,
    Availability::Unknown,
];

fn id(text: &str) -> BackupId {
    backup_id(text)
}

struct Phone {
    st: State,
    ctx: Ctx,
    account: &'static str,
    dir: PathBuf,
    backup: Installed,
}

impl Drop for Phone {
    fn drop(&mut self) {
        SEED_ACCOUNT.with(|a| a.set(None));
        AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
        WORKERS_BY_HAND.with(|w| *w.borrow_mut() = None);
        SCRIPTED_QUANTUM.with(|s| *s.borrow_mut() = None);
    }
}

impl Phone {
    /// Welcome on a phone whose own key is `local`, after its key store has said so.
    fn new(kind: Kind, local: Option<&str>, fields: BackupFields) -> Phone {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let account: &'static str = Box::leak(format!("cloud-key-test-{}", N.fetch_add(1, Ordering::SeqCst)).into_boxed_str());
        graffito_platform::force_memory_keychain();
        if let Some(text) = local {
            keychain::store_secret_protected(account, text, false).unwrap();
        }
        let dir = test_dir("cloud-key-tests");
        let mut config = serde_json::json!({ "network": NET.as_str(), "terms_accepted": true });
        fields.save_into(config.as_object_mut().unwrap());
        std::fs::write(dir.join("config.json"), config.to_string()).unwrap();
        Phone::start(FakeBackup::install(kind), account, dir)
    }

    fn start(backup: Installed, account: &'static str, dir: PathBuf) -> Phone {
        SEED_ACCOUNT.with(|a| a.set(Some(account)));
        WORKERS_BY_HAND.with(|w| *w.borrow_mut() = Some(Vec::new()));
        SCRIPTED_QUANTUM.with(|s| {
            *s.borrow_mut() =
                Some(ScriptedQuantum { prompts: false, asked: Vec::new(), item: Ok(None), reads: 0, store_err: None, removed: 0, keeps: false })
        });
        let mut st = boot_state(Arc::new(TestHost::new()), BootOptions { data_dir: Some(dir.clone()), ..Default::default() });
        assert_eq!(st.base_url(), None, "never a public node");
        st.enter_first_run_terms();
        let mut ctx = Ctx::stub(true, st.poster.clone());
        ctx.home = Default::default();
        st.use_seed_home(ctx.home.clone());
        let mut p = Phone { st, ctx, account, dir, backup };
        p.st.view.ui.screen = Route::Onboarding;
        p.st.begin_boot_saved_key_check();
        let found = keychain::item_present(p.account).unwrap();
        p.st.apply_saved_key_probe(found);
        p.settle();
        p
    }

    /// The same phone after the app died: only disk, key store and backup stay.
    fn restart(self) -> Phone {
        let (account, dir) = (self.account, self.dir.clone());
        let old = self.backup.0.clone();
        drop(self);
        let backup = FakeBackup::install(old.kind());
        {
            let (old, mut new) = (old.at(), backup.at());
            new.finds = old.finds;
            new.backup = old.backup.clone();
            new.mem = old.mem.clone();
            if let Some(mem) = &new.mem {
                mem.restart();
            }
        }
        Phone::start(backup, account, dir)
    }

    /// A phone without a key of its own; the backup holds `text`, and was read.
    fn restored(text: &str, availability: Availability) -> Phone {
        Phone::with_backup(text, availability, BackupFields::default())
    }

    fn with_backup(text: &str, availability: Availability, fields: BackupFields) -> Phone {
        let mut p = Phone::new(Kind::BlockStore, None, fields);
        p.holds(text, availability);
        p.probe();
        p
    }

    /// The backup holds `text` from now on.
    fn holds(&self, text: &str, availability: Availability) {
        let mut b = self.backup.at();
        b.finds = (availability, Entry::Live(id(text)));
        b.backup = Ok(Some(text.to_string().into()));
    }

    fn knows(&mut self, availability: Availability, entry: Entry) {
        self.backup.set(stamp(availability, entry));
        self.settle();
    }

    /// The first question of the start.
    fn probe(&mut self) {
        super::boot_keys::sync_status(&self.ctx);
        self.work();
    }

    fn settle(&mut self) {
        self.st.settle_screens();
        while !self.st.effects.is_empty() {
            for Effect::Invoke(a) in std::mem::take(&mut self.st.effects) {
                self.st.dispatch_action(a, &self.ctx);
            }
            self.st.settle_screens();
        }
    }

    fn tap(&mut self, a: impl Into<Action>) {
        self.st.dispatch_action(a.into(), &self.ctx);
        self.settle();
    }

    fn waiting(&self) -> Vec<Duration> {
        WORKERS_BY_HAND.with(|w| w.borrow().as_ref().unwrap().iter().map(|w| w.delay).collect())
    }

    /// The next worker does its part, on a thread of its own.
    fn ask_next(&mut self) -> Option<Job> {
        let next = WORKERS_BY_HAND.with(|w| w.borrow_mut().as_mut().unwrap().remove(0));
        std::thread::spawn(next.run).join().unwrap()
    }

    fn apply(&mut self, job: Option<Job>) {
        if let Some(job) = job {
            job(&mut self.st);
        }
        self.settle();
    }

    /// Every worker but the time limits of a restore.
    fn work(&mut self) {
        while self.waiting().first().is_some_and(|d| *d < Duration::from_secs(60)) {
            let job = self.ask_next();
            self.apply(job);
        }
    }

    fn calls(&self) -> Vec<&'static str> {
        self.backup.at().calls.iter().map(|c| c.0).collect()
    }

    fn forget_calls(&self) {
        self.backup.at().calls.clear();
    }

    fn saved(&self) -> Option<String> {
        keychain::load_secret_protected(self.account, "test").unwrap().map(|s| s.to_string())
    }

    fn config(&self) -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(self.dir.join("config.json")).unwrap()).unwrap()
    }

    fn fields(&self) -> BackupFields {
        BackupFields::load(&self.config())
    }

    /// Network, account and notebook on disk.
    fn place(&self) -> (String, u64, u64) {
        let c = self.config();
        (c["network"].as_str().unwrap().into(), c["account"].as_u64().unwrap_or(0), c["index"].as_u64().unwrap_or(0))
    }

    /// "Continue with saved key", up to the restore's two questions.
    fn continue_with_saved(&mut self) {
        self.tap(OnboardingAction::RestoreSavedKey);
        self.work();
    }

    /// The same while a time limit of an earlier one still runs.
    fn continue_with_saved_only(&mut self) {
        self.tap(OnboardingAction::RestoreSavedKey);
        self.work_past_the_limit();
    }

    /// [`Self::work`], also with the time limit of a restore ahead of the others.
    fn work_past_the_limit(&mut self) {
        loop {
            let next = self.waiting().iter().position(|d| *d < Duration::from_secs(60));
            let Some(next) = next else { return };
            let worker = WORKERS_BY_HAND.with(|w| w.borrow_mut().as_mut().unwrap().remove(next));
            let job = std::thread::spawn(worker.run).join().unwrap();
            self.apply(job);
        }
    }

    fn waits(&self) -> bool {
        self.st.restore_network().is_some()
    }

    #[track_caller]
    fn nothing_happened(&self, before: &serde_json::Value) {
        assert_eq!(self.saved(), None, "nothing is stored");
        assert_eq!(&self.config(), before, "config.json");
        assert!(self.st.ident.is_none() && !self.st.has_material(), "nothing is open");
        assert_eq!((self.st.network, self.st.account, self.st.nb_index), (NET, 0, 0));
    }

    fn create(&mut self) -> Zeroizing<String> {
        self.tap(OnboardingAction::DoorCreateDevice(12));
        if self.st.keys.pending_mnemonic.is_none() {
            return Zeroizing::default();
        }
        let words = self.st.keys.pending_mnemonic.clone().unwrap();
        self.tap(BackupWordsAction::BackupContinue);
        self.settle();
        let answer: Vec<&str> = self.st.quiz_indices.iter().map(|i| words.split(' ').nth(*i).unwrap()).collect();
        self.tap(QuizAction::QuizSubmit(Secret::from(answer.join(" ").as_str())));
        words
    }

    fn open_import(&mut self, text: &str) {
        self.tap(OnboardingAction::DoorImport);
        self.type_key(text);
    }

    fn type_key(&mut self, text: &str) {
        self.st.view.import_key.import_text = text.into();
        self.tap(ImportKeyAction::ImportChanged(Secret::from(text)));
    }

    fn import(&mut self, text: &str) {
        self.open_import(text);
        self.tap(ImportKeyAction::ImportConfirm(Secret::from(text)));
    }

    /// From here on no config can be saved.
    fn no_more_saves(dir: &std::path::Path) {
        std::fs::remove_file(dir.join("config.json")).unwrap();
        std::fs::create_dir(dir.join("config.json")).unwrap();
        std::fs::write(dir.join("config.json/x"), "").unwrap();
    }

    fn saves_again(&self, config: &serde_json::Value) {
        std::fs::remove_dir_all(self.dir.join("config.json")).unwrap();
        std::fs::write(self.dir.join("config.json"), config.to_string()).unwrap();
    }
}

fn at_store(f: impl Fn(&str) + 'static) {
    AT_SEED_STORE.with(|s| *s.borrow_mut() = Some(Box::new(f)));
}

fn full_fields() -> BackupFields {
    BackupFields {
        key_backup_id: Some(id(X)),
        key_cloud_backup: Some(true),
        key_backup_written_here: Some(id("w")),
        key_backup_removed: vec![id("r1"), id("r2")],
        key_backup_replacing: Some(id("p")),
        key_backup_cleared_here: Some(id("c")),
        key_backup_suspended_off: Some(id("s")),
        key_backup_unsettled: Some(Unsettled::Clear(id("u"))),
        key_backup_ask: Some(id("a")),
    }
}

// ---- the build of today ----

/// With no backup, or iCloud's, nothing here asks anything, and the nine fields
/// of a config go through every save as they came.
#[test]
fn without_googles_backup_nothing_is_asked_and_nothing_changes() {
    assert!(fake_here().is_none());
    assert_ne!(Vault::here().kind(), Kind::BlockStore, "what this build really has");
    for (kind, asked) in [(Kind::None, &[][..]), (Kind::IcloudKeychain, &["entry"][..])] {
        for fields in [BackupFields::default(), full_fields()] {
            let mut p = Phone::new(kind, Some(X), fields.clone());
            p.probe();
            p.tap(UiAction::RefreshCloudBackup);
            let before = p.st.view.clone();
            p.tap(UiAction::ConfirmRestore("mainnet".into(), "0".into()));
            p.tap(UiAction::CancelRestore);
            assert!(p.st.view == before && !p.st.view.ui.show_restore_from_backup, "{kind:?}: no restore's questions");
            // The gated read, on the item that all tests share: its answer is not used.
            p.tap(OnboardingAction::RestoreSavedKey);
            assert_eq!(p.waiting().len(), 1);
            drop(p.ask_next());
            p.st.welcome_busy = WelcomeBusy::Idle;
            p.st.apply_unlock_result(Ok(Some(X.to_string().into())));
            p.settle();
            assert!(p.st.ident.is_some());
            p.tap(UiAction::RefreshCloudBackup);
            p.tap(SettingsAction::SetNetwork("signet".into()));
            assert_eq!(p.fields(), fields, "{kind:?}");
            p.tap(UiAction::OpenResetConfirm);
            p.tap(ModalsAction::ResetIdentity);
            for text in [X, Y] {
                p.import(text);
                assert_eq!(p.saved().as_deref(), Some(text));
                assert_eq!(p.fields(), fields, "{kind:?}");
                p.tap(UiAction::OpenResetConfirm);
                p.tap(ModalsAction::ResetIdentity);
            }
            p.create();
            assert!(p.saved().is_some());
            assert_eq!(p.fields(), fields, "{kind:?}");
            assert_eq!(p.calls(), asked, "{kind:?}: the calls");
            let v = &p.st.view;
            assert!(v.ui.cloud_backup_label.is_empty() && v.ui.cloud_backup_note.is_empty() && !v.onboarding.saved_key_from_backup);
            let c = p.config();
            let own = c.as_object().unwrap().keys().filter(|k| k.starts_with("key_")).count();
            assert_eq!(own, if fields == BackupFields::default() { 0 } else { 9 });
        }
    }
}

/// iCloud: a restored key that does not sync never shows a backup, whether the
/// answer of the start comes before or after the restore; the restore's own look at
/// the item is the newer one.
#[test]
fn a_restored_key_that_does_not_sync_shows_no_icloud_backup() {
    for restore_first in [true, false] {
        let mut p = Phone::new(Kind::IcloudKeychain, Some(X), BackupFields::default());
        // What the worker of the start would say of this phone.
        p.backup.at().finds = (Availability::Available, Entry::None);
        super::boot_keys::sync_status(&p.ctx);
        assert_eq!(p.waiting(), [Duration::ZERO]);
        let open = |p: &mut Phone| {
            p.st.apply_unlock_result(Ok(Some(X.to_string().into())));
            p.settle();
            assert!(p.st.ident.is_some() && !p.st.view.ui.icloud_backup);
            assert_eq!(p.backup.stamp().state, Entry::None, "published");
            assert!(p.backup.stamp().fresh && p.backup.stamp().availability != Availability::Unknown);
        };
        if restore_first {
            open(&mut p);
        }
        p.work();
        if !restore_first {
            assert!(p.st.view.ui.icloud_backup, "no key yet: where the switch of a new one starts");
            open(&mut p);
        }
        assert!(!p.st.view.ui.icloud_backup && p.st.view.ui.icloud_enabled, "restore first: {restore_first}");
    }
}

// ---- when the backup is asked ----

/// The start asks once, after the first frame and on a worker. Taps before that
/// ask nothing; later ones ask one at a time, and read the entry only while a key is
/// looked for.
#[test]
fn the_backup_is_asked_late_on_a_worker_and_one_question_at_a_time() {
    let mut p = Phone::new(Kind::BlockStore, None, BackupFields::default());
    super::boot_keys::sync_status(&p.ctx);
    p.tap(UiAction::RefreshCloudBackup);
    p.tap(UiAction::RefreshCloudBackup);
    assert_eq!(p.waiting(), [crate::driver::BOOT_DEFERRED_DELAY], "one worker, after the first frame");
    assert!(p.calls().is_empty());
    p.work();
    assert_eq!(p.calls(), ["entry"]);

    // Welcome still looks for a key: each return reads the entry.
    p.tap(UiAction::RefreshCloudBackup);
    p.tap(UiAction::RefreshCloudBackup);
    p.tap(UiAction::RefreshCloudBackup);
    assert_eq!(p.waiting(), [Duration::ZERO], "one at a time");
    p.holds(X, Availability::Available);
    p.work();
    assert_eq!(p.calls(), ["entry", "entry", "availability"], "the ones meanwhile are one more, and a key was found by then");
    assert!(p.st.view.onboarding.saved_key_from_backup, "a restore that lands late is found");

    let here = std::thread::current().id();
    assert!(p.backup.at().calls.iter().all(|c| c.1 != here), "never on the shell thread");

    // A phone with a key of its own: once per process, unless that gave no answer.
    let mut p = Phone::new(Kind::BlockStore, Some(X), BackupFields::default());
    p.backup.at().finds = (Availability::Unknown, Entry::Unread);
    p.probe();
    p.tap(UiAction::RefreshCloudBackup);
    p.work();
    p.holds(X, Availability::Available);
    p.tap(UiAction::RefreshCloudBackup);
    p.work();
    p.tap(UiAction::RefreshCloudBackup);
    p.work();
    assert_eq!(p.calls(), ["entry", "entry", "entry", "availability"]);

    // A stopped driver asks nothing.
    let mut p = Phone::new(Kind::BlockStore, None, BackupFields::default());
    p.ctx = Ctx::stub(false, p.st.poster.clone());
    p.probe();
    assert!(p.calls().is_empty());
}

// ---- what Welcome offers ----

#[test]
fn welcome_offers_only_a_record_that_may_be_restored() {
    let removed = BackupFields { key_backup_removed: vec![id(X)], ..Default::default() };
    for (entry, fields, offers, guards) in [
        (Entry::Live(id(X)), BackupFields::default(), true, true),
        (Entry::Live(id(X)), removed.clone(), false, false),
        (Entry::Live(id(Y)), removed, true, true),
        (Entry::None, BackupFields::default(), false, false),
        (Entry::Cleared, BackupFields::default(), false, false),
        (Entry::Foreign(id("f")), BackupFields::default(), false, false),
        // Not read: a key may be there, so a new one asks first.
        (Entry::Unread, BackupFields::default(), false, true),
    ] {
        for availability in ALL {
            let case = format!("{entry:?} {availability:?} offers={offers}");
            let mut p = Phone::new(Kind::BlockStore, None, fields.clone());
            p.knows(availability, entry);
            let o = p.st.view.onboarding.clone();
            assert_eq!((o.saved_key_present, o.saved_key_from_backup), (offers, offers), "{case}");
            let goes = matches!(entry, Entry::Live(id) if fields.key_backup_removed.contains(&id));
            let turns_on = matches!(availability, Availability::Available | Availability::NotReady);
            let note = match (offers, goes) {
                (true, _) if turns_on => format!("{} {}", copy::SAVED_KEY_FROM_BACKUP_NOTE, copy::RESTORE_KEEPS_BACKUP),
                (true, _) => copy::SAVED_KEY_FROM_BACKUP_NOTE.to_string(),
                (false, true) => copy::GOOGLE_REMOVING_PREVIOUS.to_string(),
                (false, false) => String::new(),
            };
            assert_eq!(o.saved_key_note, note, "{case}");
            let locked_out = offers && availability == Availability::NoScreenLock;
            assert_eq!(o.saved_key_blocked_reason, if locked_out { copy::SAVED_KEY_BACKUP_NO_LOCK } else { "" }, "{case}");
            assert_eq!((o.create_replaces_saved, o.create_guard_pending, o.welcome_busy), (guards, false, false), "{case}");
            let warning = match (offers, guards, locked_out) {
                (true, _, false) => copy::SAVED_KEY_BACKUP_REPLACE_WARNING.to_string(),
                (true, _, true) => {
                    format!("{}\n\n{}", copy::SAVED_KEY_BACKUP_REPLACE_NO_LOCK, copy::SAVED_KEY_BACKUP_REPLACE_WARNING)
                }
                (false, true, _) => copy::SAVED_WALLET_REPLACE_WARNING.to_string(),
                _ => String::new(),
            };
            assert_eq!(o.create_replace_warning, warning, "{case}");
            p.tap(OnboardingAction::DoorCreateDevice(12));
            assert_eq!(p.st.keys.pending_mnemonic.is_none(), guards, "{case}: a new key asks first");

            // The offer goes with the record.
            if p.st.view.ui.screen != Route::Onboarding {
                assert!(p.st.nav_back(&AtomicBool::new(false), &mut |_| {}));
            }
            assert_eq!(p.st.view.ui.screen, Route::Onboarding, "{case}");
            p.knows(availability, Entry::Cleared);
            assert!(!p.st.view.onboarding.saved_key_present && !p.st.view.onboarding.create_replaces_saved, "{case}");
        }
    }
    // This phone's own key wins, also one that is lost: then its card speaks.
    let mut p = Phone::new(Kind::BlockStore, Some(X), BackupFields::default());
    p.knows(Availability::Available, Entry::Live(id(Y)));
    assert!(p.st.view.onboarding.saved_key_present && !p.st.view.onboarding.saved_key_from_backup);
    p.st.apply_unlock_result(Err(keychain::KEY_LOST.into()));
    p.settle();
    let o = &p.st.view.onboarding;
    assert!(o.key_lost && !o.saved_key_present && !o.saved_key_from_backup);
    assert_eq!(o.create_replace_warning, copy::KEYSTORE_KEY_LOST_REPLACE_WARNING);
}

// ---- the tap ----

/// One prompt, whatever comes after it; what the key came from decides whether it is
/// stored, whatever the view says.
#[test]
fn a_tap_prompts_once_and_only_the_backups_key_is_to_be_stored() {
    // This phone's own key: read, opened, not stored again.
    let mut p = Phone::new(Kind::BlockStore, Some(X), BackupFields::default());
    p.probe();
    p.forget_calls();
    p.st.view.onboarding.saved_key_from_backup = true;
    at_store(|_| panic!("a key of this phone is not stored"));
    p.continue_with_saved();
    assert_eq!(p.calls(), ["presence", "item", "local"]);
    assert!(p.st.ident.is_some() && !p.waits());
    assert_eq!(p.fields().key_backup_id, Some(id(X)));

    // None: the backup's, after the same prompt. Nothing is stored yet.
    let mut p = Phone::restored(X, Availability::Available);
    let before = p.config();
    p.forget_calls();
    p.st.view.onboarding.saved_key_from_backup = false;
    p.tap(OnboardingAction::RestoreSavedKey);
    assert!(p.st.view.onboarding.welcome_busy);
    assert_eq!(p.waiting().len(), 1);
    let job = p.ask_next();
    p.apply(job);
    assert_eq!(p.calls(), ["presence", "item"]);
    assert!(p.st.view.onboarding.welcome_busy, "still the same restore");
    let answers = p.st.welcome_answers;
    p.work();
    assert_eq!(p.calls(), ["presence", "item", "backup"]);
    assert!(p.waits() && !p.st.view.onboarding.welcome_busy);
    assert_eq!(p.st.welcome_answers, answers + 1);
    p.nothing_happened(&before);
    let here = std::thread::current().id();
    assert!(p.backup.at().calls.iter().all(|c| c.1 != here), "never on the shell thread");
}

/// A prompt that is not passed, and a key store that gives no answer, lead nowhere
/// near the backup.
#[test]
fn without_a_pass_or_an_answer_the_backup_is_not_read() {
    type Set = fn(&mut Script);
    let cases: [(&str, Set, &str); 3] = [
        ("cancelled", |s| s.presence = Err("cancelled".into()), copy::NOT_UNLOCKED),
        ("no answer of the prompt", |s| s.presence = Err("busy".into()), copy::SAVED_KEY_UNREAD),
        ("no answer of the key store", |s| s.item = Some(Err("busy".into())), copy::SAVED_KEY_UNREAD),
    ];
    for (case, set, line) in cases {
        let mut p = Phone::restored(X, Availability::Available);
        let before = p.config();
        set(&mut p.backup.at());
        p.continue_with_saved();
        assert!(!p.calls().contains(&"backup"), "{case}");
        assert_eq!(p.st.view.ui.status, line, "{case}");
        assert!(!p.waits() && !p.st.view.onboarding.welcome_busy, "{case}");
        assert!(p.st.view.onboarding.saved_key_present, "{case}: the door stays");
        p.nothing_happened(&before);
    }
    // No answer of the backup is not "damaged".
    let mut p = Phone::restored(X, Availability::Available);
    p.backup.at().backup = Err(keychain::BACKUP_NO_ANSWER.into());
    p.continue_with_saved();
    assert_eq!(p.st.view.ui.status, copy::SAVED_KEY_UNREAD);
    assert!(p.st.view.onboarding.saved_key_present && !p.st.view.onboarding.saved_key_damaged);
}

/// The start could not tell and answered "found": the tap finds out that there is no
/// key. From then on what is in the backup shows, and a new key asks only about that.
#[test]
fn a_tap_that_finds_no_key_ends_a_wrong_answer_of_the_start() {
    let wrong = |availability, entry| {
        let mut p = Phone::new(Kind::BlockStore, None, BackupFields::default());
        p.backup.at().finds = (availability, entry);
        p.st.apply_saved_key_probe(true); // what a worker that failed says
        p.st.apply_unlock_result(Err("no answer".into()));
        p.settle();
        p.probe();
        let o = &p.st.view.onboarding;
        assert!(o.saved_key_present && p.st.saved_key_present && !o.saved_key_from_backup);
        p
    };
    // Nothing anywhere: the door goes, and a new key replaces nothing.
    let mut p = wrong(Availability::Available, Entry::None);
    p.backup.at().backup = Ok(None);
    p.continue_with_saved();
    assert!(!p.st.view.onboarding.saved_key_present && !p.st.view.onboarding.create_replaces_saved);
    let new = p.create();
    assert_eq!(p.saved().as_deref(), Some(new.as_str()));
    // A record that does not open says so; before, every tap did nothing.
    let mut p = wrong(Availability::Available, Entry::Live(id(X)));
    p.backup.at().backup = Err(keychain::BACKUP_DAMAGED.into());
    p.continue_with_saved();
    assert!(p.st.view.onboarding.saved_key_damaged && p.st.view.onboarding.saved_key_from_backup);
    // One that opens waits, and is still offered after Cancel.
    let mut p = wrong(Availability::Available, Entry::None);
    p.holds(X, Availability::Available);
    p.continue_with_saved();
    assert!(p.waits() && p.st.cancel_restore());
    let limit = p.ask_next();
    p.apply(limit);
    p.tap(UiAction::RefreshCloudBackup);
    p.work();
    assert!(p.st.view.onboarding.saved_key_from_backup);
    // The card of a lost key stays, whatever the key store says now.
    let mut p = wrong(Availability::Available, Entry::Live(id(X)));
    p.backup.at().item = Some(Ok(false));
    p.tap(OnboardingAction::RestoreSavedKey);
    p.st.view.onboarding.set_key_lost();
    p.work();
    assert!(p.st.view.onboarding.key_lost && !p.st.view.onboarding.saved_key_from_backup);
    // An answer from before a wallet was saved says nothing about its key.
    let mut p = wrong(Availability::Available, Entry::None);
    p.tap(OnboardingAction::RestoreSavedKey);
    let job = p.ask_next();
    p.st.create_replace_ack = CreateReplaceAck::SavedWallet;
    p.st.activate(X, true).unwrap();
    p.apply(job);
    assert!(p.st.saved_key_present && p.st.create_replaces_saved());
}

/// The ids the user removed go to the read, which hands none of them out.
#[test]
fn a_removed_record_is_not_handed_out() {
    let fields = BackupFields { key_backup_removed: vec![id(Y), id("z")], ..Default::default() };
    let mut p = Phone::with_backup(X, Availability::Available, fields.clone());
    p.backup.at().backup = Ok(None);
    p.continue_with_saved();
    assert_eq!(p.backup.at().removed, fields.key_backup_removed);
    assert!(!p.waits());
}

/// A record that does not open shows so, until the entry holds something else.
#[test]
fn a_damaged_record_shows_until_the_entry_changes() {
    for unusable in [Err(keychain::BACKUP_DAMAGED.to_string()), Ok(Some("no key at all".to_string().into()))] {
        let mut p = Phone::restored(X, Availability::Available);
        p.backup.at().backup = unusable;
        p.forget_calls();
        p.continue_with_saved();
        assert_eq!(p.calls(), ["presence", "item", "backup", "entry"], "and the entry is looked at again");
        let o = &p.st.view.onboarding;
        assert!(o.saved_key_damaged && o.saved_key_from_backup && o.create_replaces_saved && !p.st.waits_for_restore());
        assert_eq!(o.saved_key_note, copy::SAVED_KEY_BACKUP_DAMAGED);
        p.knows(Availability::NotReady, Entry::Live(id(X)));
        assert!(p.st.view.onboarding.saved_key_damaged, "the same record");
        p.knows(Availability::Available, Entry::Live(id(Y)));
        assert!(!p.st.view.onboarding.saved_key_damaged, "another one");
        assert_eq!(p.st.view.onboarding.saved_key_note, copy::saved_key_from_backup_note(true));
    }
}

// ---- the two questions of a restore ----

#[test]
fn the_network_starts_with_what_the_key_names() {
    let of = |net| app_core::keyexport::export_formats(X, net, 0, 0).unwrap();
    let (main, test) = (of(Network::Mainnet), of(Network::Testnet4));
    let hex = main.leaf_hex.clone().unwrap().to_string();
    for (text, want_main, want_test) in [
        (X.to_string(), Network::Mainnet, Network::Mainnet),
        (hex, Network::Mainnet, Network::Mainnet),
        (main.account_xprv.unwrap().to_string(), Network::Mainnet, Network::Mainnet),
        (main.leaf_wif.unwrap().to_string(), Network::Mainnet, Network::Mainnet),
        (main.account_xpub.unwrap(), Network::Mainnet, Network::Mainnet),
        (main.descriptor.unwrap(), Network::Mainnet, Network::Mainnet),
        // A test key: the phone's network if that is one of them.
        (test.account_xprv.unwrap().to_string(), Network::Testnet4, Network::Signet),
        (test.leaf_wif.unwrap().to_string(), Network::Testnet4, Network::Signet),
        (test.account_xpub.unwrap(), Network::Testnet4, Network::Signet),
        (test.descriptor.unwrap(), Network::Testnet4, Network::Signet),
    ] {
        assert_eq!(network_of(&text, Network::Mainnet), Some(want_main));
        assert_eq!(network_of(&text, Network::Signet), Some(want_test));
    }
    assert_eq!(network_of("no key", Network::Mainnet), None);
}

#[test]
fn an_account_is_a_plain_number_that_can_be_derived() {
    for (text, want) in [("0", Some(0)), ("2", Some(2)), ("10", Some(10)), ("2147483647", Some(2147483647))] {
        assert_eq!(account_of(text), want, "{text}");
    }
    for text in ["", " ", "-1", "+1", "01", "00", "1 ", " 1", "1.0", "0x1", "a", "2147483648", "4294967295", "4294967296", "99999999999999999999", "١"] {
        assert_eq!(account_of(text), None, "{text:?}");
    }
}

/// A saved account or notebook that no key can be derived for is no choice; it was
/// cut to 32 bits before, and could panic at the first unlock.
#[test]
fn an_account_out_of_range_in_the_config_is_not_taken() {
    let boot = |account: serde_json::Value| {
        let dir = test_dir("cloud-key-boot");
        std::fs::write(dir.join("config.json"), serde_json::json!({ "network": "regtest", "account": account, "index": account }).to_string())
            .unwrap();
        let st = boot_state(Arc::new(TestHost::new()), BootOptions { data_dir: Some(dir), ..Default::default() });
        (st.account, st.nb_index)
    };
    for (saved, want) in [
        (serde_json::json!(3), 3),
        (serde_json::json!(2147483647u64), 2147483647),
        (serde_json::json!(2147483648u64), 0),
        (serde_json::json!(4294967298u64), 0), // 2 once cut
        (serde_json::json!(-1), 0),
        (serde_json::json!("2"), 0),
    ] {
        assert_eq!(boot(saved.clone()), (want, want), "{saved}");
    }
    let src = include_str!("boot.rs");
    assert_eq!(src.matches(".and_then(path_index)").count(), 4, "config and environment, account and notebook");
}

/// Refused, nothing has changed and the key still waits; then it goes on.
#[test]
fn confirm_refuses_before_anything_changes() {
    let test_key = app_core::keyexport::export_formats(X, NET, 0, 0).unwrap().account_xprv.unwrap();
    let mut p = Phone::restored(&test_key, Availability::Available);
    let before = p.config();
    p.continue_with_saved();
    assert_eq!(p.st.restore_network(), Some(NET));
    at_store(|_| panic!("nothing is stored"));
    for (network, account, why) in [
        (NET, "2147483648", RestoreRefused::Account),
        (NET, "-1", RestoreRefused::Account),
        (NET, "01", RestoreRefused::Account),
        (NET, "", RestoreRefused::Account),
        (Network::Mainnet, "0", RestoreRefused::Network),
    ] {
        assert_eq!(p.st.confirm_restore(network, account), Err(why));
        p.settle();
        p.nothing_happened(&before);
        assert!(p.waits(), "{why:?}");
    }
    AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
    assert_eq!(p.st.confirm_restore(Network::Signet, "0"), Ok(()));
    assert_eq!(p.st.confirm_restore(Network::Signet, "0"), Err(RestoreRefused::NothingWaits), "once");
}

/// The highest account opens, and so does a chosen one, on the chosen network.
#[test]
fn a_restore_opens_the_chosen_network_and_account() {
    for (network, account) in [(NET, 2), (Network::Mainnet, 0), (NET, 2147483647)] {
        let mut p = Phone::restored(X, Availability::Available);
        p.continue_with_saved();
        assert_eq!(p.st.restore_network(), Some(Network::Mainnet), "a phrase names none");
        assert_eq!(p.st.confirm_restore(network, &account.to_string()), Ok(()));
        p.settle();
        let open = p.st.ident.as_ref().unwrap();
        assert_eq!((p.st.network, open.account, open.index), (network, account, 0));
        assert_eq!(p.place(), (network.as_str().to_string(), account as u64, 0));
        assert_eq!(p.saved().as_deref(), Some(X));
        assert!(p.st.view.ui.screen == Route::Notebooks && p.st.auto_unlock && p.config()["auto_unlock"] == true);
        assert_eq!(p.st.view.settings.settings_network, network.as_str());
        assert!(p.st.notebooks.as_ref().unwrap().active(account).count() == 1, "the first notebook is there");
    }
}

// ---- the two questions on the screen ----

fn confirm(network: &str, account: &str) -> UiAction {
    UiAction::ConfirmRestore(network.into(), account.into())
}

impl Phone {
    /// Whether the two questions are open. With none open nothing of them is left.
    #[track_caller]
    fn questions(&self) -> bool {
        let ui = &self.st.view.ui;
        let open = open_modals(&self.st.view).contains(&Modal::RestoreFromBackup);
        assert_eq!((open, self.waits()), (ui.show_restore_from_backup, open));
        if !open {
            assert!(ui.restore_network.is_empty() && ui.restore_networks.is_empty() && ui.restore_refused.is_empty());
            assert!(!ui.restore_confirming);
        }
        open
    }

    /// Up to the restore's two questions, with nothing asked of the platform since.
    fn at_the_questions(text: &str) -> Phone {
        let mut p = Phone::restored(text, Availability::Available);
        assert!(!p.questions());
        p.continue_with_saved();
        assert!(p.questions());
        p.forget_calls();
        p
    }
}

/// While a restored key waits, the view says so and where to start, and nothing of
/// the key.
#[test]
fn a_waiting_key_shows_its_two_questions_and_nothing_of_itself() {
    let test_key = app_core::keyexport::export_formats(X, NET, 0, 0).unwrap().account_xprv.unwrap();
    for (text, network) in [(X, "mainnet"), (test_key.as_str(), "testnet4")] {
        let p = Phone::at_the_questions(text);
        let ui = &p.st.view.ui;
        assert_eq!(ui.restore_network, network);
        assert_eq!(ui.restore_networks, ["mainnet", "testnet4", "signet", "regtest"]);
        assert!(ui.restore_refused.is_empty() && !ui.restore_confirming && ui.status.is_empty());
        assert!(ui.screen == Route::Onboarding && !p.st.view.onboarding.welcome_busy);
        let shown = format!("{:?}", p.st.view);
        for secret in [text, &text[..8], id(text).to_hex().as_str()] {
            assert!(!shown.contains(secret), "{network}: the key or its id is in the view");
        }
    }
}

/// A refused account or network says which, and the questions stay. The network is
/// one of the list, by its exact name.
#[test]
fn a_refused_confirm_says_why_and_the_questions_stay() {
    let test_key = app_core::keyexport::export_formats(X, NET, 0, 0).unwrap().account_xprv.unwrap();
    let mut p = Phone::at_the_questions(&test_key);
    let before = p.config();
    at_store(|_| panic!("nothing is stored"));
    for (network, account, line) in [
        ("testnet4", "2147483648", copy::RESTORE_ACCOUNT_REFUSED),
        ("mainnet", "0", copy::RESTORE_NETWORK_REFUSED),
        ("testnet4", "", copy::RESTORE_ACCOUNT_REFUSED),
        ("testnet", "0", copy::RESTORE_NETWORK_REFUSED), // an old name of testnet4, not on the list
        ("Signet", "0", copy::RESTORE_NETWORK_REFUSED),
        ("", "0", copy::RESTORE_NETWORK_REFUSED),
    ] {
        p.st.dispatch_action(confirm(network, account).into(), &p.ctx);
        p.st.settle_screens();
        let ui = &p.st.view.ui;
        assert_eq!((ui.restore_refused.as_str(), ui.restore_confirming), (line, false), "{network:?} {account:?}");
        assert!(p.st.effects.is_empty() && ui.status.is_empty());
        assert_eq!(p.st.view.ui.restore_network, "testnet4", "where it starts does not move");
        assert!(p.questions());
        p.nothing_happened(&before);
    }
    AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
    p.tap(confirm("signet", "3"));
    assert!(p.st.ident.is_some() && !p.questions());
    assert_eq!(p.place(), ("signet".into(), 3, 0));
}

/// Confirm is on the screen as running before the key store is asked; then the
/// wallet opens as after any other restore. The key was read already: no second
/// prompt and no second read.
#[test]
fn a_confirm_shows_that_it_runs_and_opens_the_notebooks() {
    let shown = |p: &Phone| (p.st.view.ui.screen, p.st.view.ui.status.clone(), p.st.view.onboarding.welcome_busy);
    let own = {
        let mut p = Phone::new(Kind::BlockStore, Some(X), BackupFields::default());
        p.continue_with_saved();
        shown(&p)
    };
    let mut p = Phone::at_the_questions(X);
    let before = p.config();
    p.tap(confirm("mainnet", "x"));
    p.st.dispatch_action(confirm("testnet4", "2").into(), &p.ctx);
    p.st.settle_screens();
    assert!(p.questions() && p.st.view.ui.restore_confirming && p.st.view.ui.restore_refused.is_empty());
    p.nothing_happened(&before);
    p.settle();
    assert!(!p.questions() && !p.st.prompt_is_up());
    assert_eq!((shown(&p), p.st.view.ui.screen), (own, Route::Notebooks));
    let open = p.st.ident.as_ref().unwrap();
    assert_eq!((p.st.network, open.account, open.index), (NET, 2, 0));
    assert_eq!((p.saved().as_deref(), p.place()), (Some(X), ("testnet4".into(), 2, 0)));
    assert!(p.st.auto_unlock && p.st.notebooks.as_ref().unwrap().active(2).count() == 1);
    assert_eq!(p.calls(), ["item", "dead-key"]);
    // A second tap that was on its way finds a wallet open and does nothing.
    let after = p.st.view.clone();
    p.tap(confirm("mainnet", "0"));
    p.tap(UiAction::CancelRestore);
    assert!(p.st.view == after);
}

/// Cancel and system back are the same No; so is any other way on Welcome. A create
/// that is refused leaves them open.
#[test]
fn cancel_and_back_close_the_questions() {
    let ways: [(Action, Route, bool); 6] = [
        (UiAction::CancelRestore.into(), Route::Onboarding, false),
        (UiAction::NavBack.into(), Route::Onboarding, false),
        (OnboardingAction::DoorImport.into(), Route::ImportKey, false),
        (OnboardingAction::RestoreSavedKey.into(), Route::Onboarding, false),
        (OnboardingAction::DoorCreateDevice(12).into(), Route::Onboarding, true),
        (OnboardingAction::CreateAcknowledgeReplace.into(), Route::Onboarding, true),
    ];
    for (way, screen, stays) in ways {
        let case = format!("{way:?}");
        let mut p = Phone::at_the_questions(X);
        let before = p.config();
        p.tap(confirm("mainnet", "x"));
        let slot = p.st.waiting_restore_for_test().unwrap();
        p.tap(way);
        assert_eq!((p.questions(), slot().is_some(), p.st.view.ui.screen), (stays, stays, screen), "{case}");
        assert!(p.st.view.ui.status.is_empty(), "{case}: nothing went wrong");
        p.nothing_happened(&before);
        assert!(p.st.view.onboarding.saved_key_from_backup, "{case}: still offered");
        if screen != Route::Onboarding {
            p.tap(confirm("mainnet", "0"));
            assert!(p.st.view.ui.status.is_empty(), "{case}: a late Confirm says nothing on another screen");
            p.nothing_happened(&before);
        }
    }
}

/// The app itself ends the wait: Welcome says so. A Confirm that comes too late
/// changes nothing.
#[test]
fn questions_that_end_by_themselves_say_so() {
    let ends: [fn(&mut Phone); 2] = [
        |p| {
            let limit = p.ask_next();
            p.apply(limit);
        },
        |p| {
            p.ctx.home.cell().leave();
            p.settle();
            p.ctx.home.cell().come_back();
        },
    ];
    for end in ends {
        let mut p = Phone::at_the_questions(X);
        let before = p.config();
        end(&mut p);
        assert_eq!((p.questions(), p.st.view.ui.status.as_str()), (false, copy::RESTORE_ENDED));
        let ended = p.st.view.clone();
        p.tap(confirm("mainnet", "0"));
        assert!(p.st.view == ended, "too late");
        p.nothing_happened(&before);
        p.continue_with_saved_only();
        assert!(p.questions() && p.st.view.ui.status.is_empty(), "and it can start again");
    }
    // The app leaves while Confirm is on its way.
    let mut p = Phone::at_the_questions(X);
    let before = p.config();
    p.st.dispatch_action(confirm("mainnet", "0").into(), &p.ctx);
    p.ctx.home.cell().leave();
    p.settle();
    p.ctx.home.cell().come_back();
    assert_eq!((p.questions(), p.st.view.ui.status.as_str()), (false, copy::RESTORE_ENDED));
    p.nothing_happened(&before);
}

/// A key that was not saved keeps the line that says why; one that was saved and
/// did not open says that it IS saved, and Welcome's door leads to it.
#[test]
fn an_end_without_a_wallet_says_whether_the_key_is_saved() {
    for (error, line) in [(None, copy::KEY_NOT_SAVED), (Some(keychain::KEY_LOCKED), copy::KEY_NOT_SAVED_LOCKED)] {
        let mut p = Phone::at_the_questions(X);
        if let Some(error) = error {
            super::key_state::SEED_STORE_ERROR.with(|e| e.set(error));
        }
        FAIL_NEXT_SEED_STORE.with(|f| f.set(true));
        p.tap(confirm("mainnet", "2"));
        assert_eq!((p.questions(), p.st.view.ui.status.as_str(), p.saved()), (false, line, None));
        assert!(p.st.view.onboarding.saved_key_from_backup);
        p.tap(confirm("mainnet", "2"));
        assert_eq!(p.st.view.ui.status, line, "a second tap keeps it");
    }
    let mut p = Phone::at_the_questions(X);
    FAIL_NEXT_OPEN.with(|f| f.set(true));
    p.tap(confirm("mainnet", "2"));
    p.tap(confirm("mainnet", "2")); // a double tap: the line stays
    assert_eq!((p.questions(), p.st.view.ui.status.as_str()), (false, copy::stored_not_opened()));
    assert_eq!((p.saved().as_deref(), p.place()), (Some(X), ("mainnet".into(), 2, 0)));
    let o = &p.st.view.onboarding;
    assert!(o.saved_key_present && !o.saved_key_from_backup && o.saved_key_note.is_empty());
    p.continue_with_saved_only();
    assert!(p.st.ident.is_some() && p.st.view.ui.status != copy::stored_not_opened());
    // A panic on the way leaves no question open and nothing running.
    let mut p = Phone::at_the_questions(X);
    at_store(|when| if when == "before" { panic!("between Confirm and the store") });
    let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.tap(confirm("mainnet", "2"))));
    assert!(died.is_err());
    AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
    p.settle();
    assert!(!p.questions() && p.saved().is_none());
}

// ---- the key while it waits ----

/// Cancel, Back, another door, the background and the time limit each wipe the key
/// that waits, and nothing else happened. A new key then still asks first.
#[test]
fn a_waiting_key_goes_with_the_screen_the_app_or_the_time() {
    type Leave = fn(&mut Phone);
    let ways: [(&str, Leave); 6] = [
        ("Cancel", |p| assert!(p.st.cancel_restore())),
        ("Back", |p| assert!(p.st.nav_back(&AtomicBool::new(false), &mut |_| {}), "Back is handled")),
        ("another door", |p| p.tap(OnboardingAction::DoorImport)),
        ("the background", |p| {
            let slot = p.st.waiting_restore_for_test().unwrap();
            p.ctx.home.cell().leave();
            assert!(slot().is_none(), "wiped before the shell thread does anything");
            p.ctx.home.cell().come_back();
        }),
        ("the time limit", |p| {
            assert_eq!(p.waiting(), [Duration::from_secs(300)]);
            let job = p.ask_next();
            p.apply(job);
        }),
        ("the same tap again", |p| {
            p.backup.at().presence = Err("cancelled".into());
            p.continue_with_saved_only();
        }),
    ];
    for (way, leave) in ways {
        let mut p = Phone::restored(X, Availability::Available);
        let before = p.config();
        p.continue_with_saved();
        let slot = p.st.waiting_restore_for_test().unwrap();
        assert!(slot().is_some(), "{way}: it waits");
        leave(&mut p);
        p.settle();
        assert!(!p.waits(), "{way}");
        assert!(!p.st.waits_for_restore(), "{way}: not even an empty one");
        assert!(slot().is_none(), "{way}: the text is gone");
        assert_eq!(p.st.confirm_restore(NET, "0"), Err(RestoreRefused::NothingWaits), "{way}");
        p.nothing_happened(&before);
        if p.st.view.ui.screen != Route::Onboarding {
            assert!(p.st.nav_back(&AtomicBool::new(false), &mut |_| {}));
            p.settle();
        }
        assert!(p.st.view.onboarding.saved_key_present, "{way}: the door is still there");
        p.create();
        assert_eq!(p.saved(), None, "{way}: a new key asks first");
    }
}

/// The app in the background when the backup answers: nothing waits. An old time
/// limit does not end a newer restore.
#[test]
fn a_late_answer_and_an_old_time_limit_change_nothing() {
    let mut p = Phone::restored(X, Availability::Available);
    p.tap(OnboardingAction::RestoreSavedKey);
    let job = p.ask_next();
    p.apply(job);
    let read = p.ask_next();
    p.ctx.home.cell().leave();
    p.apply(read);
    assert!(!p.waits() && p.st.view.ui.status == copy::NOT_UNLOCKED && !p.st.view.onboarding.welcome_busy);
    p.ctx.home.cell().come_back();

    p.continue_with_saved();
    p.continue_with_saved_only();
    assert!(p.waits());
    assert_eq!(p.waiting().len(), 2);
    let old = p.ask_next();
    p.apply(old);
    assert!(p.waits(), "the first restore's limit");
    let own = p.ask_next();
    p.apply(own);
    assert!(!p.waits());
}

// ---- store, then bind ----

/// The restore's binding: one save, after the store, with the network and account;
/// before the store nothing of it is on disk.
#[test]
fn a_restore_stores_and_then_binds_in_one_save() {
    let off = BackupFields { key_backup_suspended_off: Some(id(X)), ..Default::default() };
    for availability in ALL {
        for fields in [BackupFields::default(), off.clone()] {
            let mut p = Phone::with_backup(X, availability, fields.clone());
            p.continue_with_saved();
            let (dir, before) = (p.dir.clone(), p.config());
            let account = p.account;
            let seen = Rc::new(RefCell::new(Vec::new()));
            let log = seen.clone();
            at_store(move |when| {
                let config: serde_json::Value =
                    serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).unwrap()).unwrap();
                log.borrow_mut().push(when.to_string());
                let there = keychain::item_present(account).unwrap();
                match when {
                    "before" | "stored" => {
                        assert_eq!(there, when == "stored");
                        assert_eq!((&config["network"], config["account"].as_u64().unwrap_or(0)), (&before["network"], 0), "{when}");
                        assert_eq!(BackupFields::load(&config), BackupFields::load(&before), "{when}");
                    }
                    _ => {
                        assert_eq!((config["network"].as_str(), config["account"].as_u64()), (Some("mainnet"), Some(2)));
                        assert_eq!(BackupFields::load(&config).key_backup_id, Some(id(X)));
                        assert_eq!(config["auto_unlock"], true);
                    }
                }
            });
            assert_eq!(p.st.confirm_restore(Network::Mainnet, "2"), Ok(()));
            assert_eq!(*seen.borrow(), ["before", "stored", "bound"]);
            let suspended = fields != BackupFields::default();
            let (on, unsettled) = match availability {
                _ if suspended => (Some(false), Some(Unsettled::Clear(id(X)))),
                Availability::Available => (Some(true), Some(Unsettled::Write(id(X)))),
                Availability::NotReady => (Some(true), None),
                _ => (None, None),
            };
            let want = BackupFields {
                key_backup_id: Some(id(X)),
                key_cloud_backup: on,
                key_backup_unsettled: unsettled,
                ..Default::default()
            };
            assert_eq!(p.fields(), want, "{availability:?} suspended={suspended}");
            // Later saves carry it, whole.
            p.tap(SettingsAction::SetChunk("300".into()));
            assert_eq!(p.fields(), want);
        }
    }
}

/// Whatever fails before the key store has the key puts network and account back,
/// a panic too. Nothing is stored, and the saved key door is still there.
#[test]
fn a_restore_that_fails_before_the_store_puts_everything_back() {
    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Fails {
        Store,
        DeadKey,
        PreStoreSave,
        Panic,
    }
    for fails in [Fails::Store, Fails::DeadKey, Fails::PreStoreSave, Fails::Panic] {
        let mut p = Phone::restored(X, Availability::Available);
        p.continue_with_saved();
        let before = p.config();
        match fails {
            Fails::Store => FAIL_NEXT_SEED_STORE.with(|f| f.set(true)),
            Fails::DeadKey => p.backup.at().dead_key = Err("still there".into()),
            Fails::PreStoreSave => Phone::no_more_saves(&p.dir),
            Fails::Panic => at_store(|when| if when == "before" { panic!("between Confirm and the store") }),
        }
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| p.st.confirm_restore(Network::Mainnet, "2")));
        assert_eq!(r.ok(), (fails != Fails::Panic).then_some(Err(RestoreRefused::NotStored)), "{fails:?}");
        if fails == Fails::PreStoreSave {
            p.saves_again(&before);
        }
        p.settle();
        assert_eq!((p.st.network, p.st.account, p.st.nb_index), (NET, 0, 0), "{fails:?}");
        assert_eq!(p.saved(), None, "{fails:?}");
        assert!(p.st.ident.is_none() && !p.waits(), "{fails:?}");
        assert_eq!((p.place(), p.fields()), ((NET.as_str().into(), 0, 0), BackupFields::default()), "{fails:?}");
        assert!(p.st.view.onboarding.saved_key_from_backup, "{fails:?}");
        if fails != Fails::Panic {
            assert!(!p.st.view.ui.status.is_empty(), "{fails:?}");
        }
        // The permission of that restore is gone with it.
        AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
        p.backup.at().dead_key = Ok(false);
        assert!(p.st.store_seed(X).is_err(), "{fails:?}: a store of its own asks first");
        assert_eq!(p.saved(), None);
        p.continue_with_saved_only();
        assert_eq!(p.st.confirm_restore(Network::Mainnet, "2"), Ok(()), "{fails:?}: again");
    }
}

/// Once the key store has the key, network and account stay, whatever fails: a
/// failed save of the binding is carried by the next one, and a dead app binds at
/// the next unlock, with no choice.
#[test]
fn after_the_store_nothing_is_put_back() {
    // A panic right after the store.
    let mut p = Phone::restored(X, Availability::Available);
    p.continue_with_saved();
    at_store(|when| if when == "stored" { panic!("between the store and the bind") });
    assert_eq!(p.st.confirm_restore(Network::Mainnet, "2"), Err(RestoreRefused::StoredNotOpened));
    assert_eq!(p.saved().as_deref(), Some(X));
    assert_eq!((p.st.network, p.st.account), (Network::Mainnet, 2));
    AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
    let mut p = p.restart();
    assert_eq!(p.fields(), BackupFields::default());
    assert!(p.st.view.onboarding.saved_key_present && !p.st.view.onboarding.saved_key_from_backup);
    p.probe();
    assert_eq!(p.fields(), BackupFields::default(), "a probe binds nothing");
    p.continue_with_saved();
    let unlocked = BackupFields { key_backup_id: Some(id(X)), ..Default::default() };
    assert_eq!(p.fields(), unlocked, "bound, no choice");
    assert_eq!(p.st.view.ui.cloud_backup_note, copy::GOOGLE_COPY_FROM_BEFORE);
    assert!(!p.st.view.ui.icloud_backup && p.st.view.ui.cloud_backup_can_keep_off);

    // The save of the binding fails.
    let mut p = Phone::restored(X, Availability::Available);
    p.continue_with_saved();
    let (dir, before) = (p.dir.clone(), p.config());
    at_store(move |when| if when == "stored" { Phone::no_more_saves(&dir) });
    assert_eq!(p.st.confirm_restore(Network::Mainnet, "2"), Ok(()));
    p.saves_again(&before);
    assert_eq!((p.st.network, p.st.account), (Network::Mainnet, 2));
    p.tap(SettingsAction::SetChunk("300".into()));
    assert_eq!(p.place(), ("mainnet".into(), 2, 0), "the next save has it");
    let f = p.fields();
    assert_eq!((f.key_backup_id, f.key_cloud_backup, f.key_backup_unsettled), (Some(id(X)), Some(true), Some(Unsettled::Write(id(X)))));

    // The same, and the app dies before another save: no choice comes back.
    let mut p = Phone::restored(X, Availability::Available);
    p.continue_with_saved();
    let (dir, before) = (p.dir.clone(), p.config());
    at_store(move |when| if when == "stored" { Phone::no_more_saves(&dir) });
    assert_eq!(p.st.confirm_restore(NET, "0"), Ok(()));
    p.saves_again(&before);
    AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
    let mut p = p.restart();
    p.tap(SettingsAction::SetChunk("300".into()));
    assert_eq!(p.fields(), BackupFields::default());
    p.continue_with_saved();
    assert_eq!(p.fields(), unlocked);
}

/// The key is stored and the wallet does not open: an answer of its own, for the key
/// is saved, network and account stay, and Welcome has a door to it.
#[test]
fn a_stored_key_that_does_not_open_is_its_own_answer() {
    let mut p = Phone::restored(X, Availability::Available);
    p.continue_with_saved();
    FAIL_NEXT_OPEN.with(|f| f.set(true));
    assert_eq!(p.st.confirm_restore(Network::Mainnet, "2"), Err(RestoreRefused::StoredNotOpened));
    p.settle();
    assert!(p.st.ident.is_none() && !p.waits() && !p.st.view.ui.status.is_empty());
    assert_eq!((p.saved().as_deref(), p.place()), (Some(X), ("mainnet".into(), 2, 0)));
    assert_eq!((p.st.network, p.st.account), (Network::Mainnet, 2));
    assert_eq!(p.st.view.settings.settings_network, "mainnet");
    assert_eq!(p.fields().key_backup_id, Some(id(X)));
    let o = &p.st.view.onboarding;
    assert!(o.saved_key_present && !o.saved_key_from_backup && o.create_replaces_saved, "this phone's own key now");
    p.continue_with_saved_only();
    assert!(p.st.ident.is_some(), "and the door opens it");
}

/// A create, an import and a restore each stop before the key store when the save
/// ahead of it fails, or when a dead key does not go.
#[test]
fn a_new_key_is_stored_only_after_the_save_and_the_dead_key() {
    let old = BackupFields { key_backup_id: Some(id("old")), key_cloud_backup: Some(true), ..Default::default() };
    for create in [true, false] {
        for dead_key in [true, false] {
            let mut p = Phone::new(Kind::BlockStore, None, old.clone());
            p.knows(Availability::Available, Entry::None);
            let before = p.config();
            match dead_key {
                true => p.backup.at().dead_key = Err("busy".into()),
                false => Phone::no_more_saves(&p.dir),
            }
            at_store(|_| panic!("nothing is stored"));
            match create {
                true => drop(p.create()),
                false => p.import(X),
            }
            if !dead_key {
                p.saves_again(&before);
            }
            assert_eq!((p.saved(), p.fields()), (None, old.clone()), "create={create} dead_key={dead_key}");
            assert!(p.st.ident.is_none());
        }
    }
    // The order when all goes well: the save, the dead key, the store.
    let mut p = Phone::new(Kind::BlockStore, None, BackupFields::default());
    p.knows(Availability::Available, Entry::None);
    p.forget_calls();
    let fake = p.backup.0.clone();
    at_store(move |when| assert_eq!(fake.at().calls.iter().filter(|c| c.0 == "dead-key").count(), 1, "{when}"));
    p.import(X);
    assert_eq!(p.saved().as_deref(), Some(X));
}

/// "Replace the saved key?" about the backup's key: the answer is on disk before the
/// store, and the binding lists that key. A failed store takes the answer back.
#[test]
fn an_answered_replace_is_carried_from_the_save_to_the_binding() {
    let bound_x = BackupFields { key_backup_id: Some(id("old")), key_cloud_backup: Some(true), ..Default::default() };
    for (availability, create, fails) in [
        (Availability::Available, true, false),
        (Availability::Available, false, false),
        (Availability::NotReady, true, false),
        (Availability::Unknown, false, false),
        (Availability::Available, true, true),
        (Availability::Available, false, true),
    ] {
        let case = format!("{availability:?} create={create} fails={fails}");
        let mut p = Phone::with_backup(X, availability, bound_x.clone());
        let dir = p.dir.clone();
        at_store(move |when| {
            let f = BackupFields::load(&serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).unwrap()).unwrap());
            if when != "bound" {
                assert_eq!((f.key_backup_replacing, f.key_backup_id), (Some(id(X)), Some(id("old"))), "{when}");
            }
        });
        p.tap(OnboardingAction::CreateAcknowledgeReplace);
        FAIL_NEXT_SEED_STORE.with(|f| f.set(fails));
        let new = match create {
            true => p.create(),
            false => {
                p.open_import(Y);
                p.st.on_create_acknowledge_replace();
                p.tap(ImportKeyAction::ImportConfirm(Secret::from(Y)));
                Zeroizing::new(Y.to_string())
            }
        };
        let f = p.fields();
        if fails {
            assert_eq!((p.saved(), f), (None, bound_x.clone()), "{case}");
            continue;
        }
        assert_eq!(p.saved().as_deref(), Some(new.as_str()), "{case}");
        let on = availability == Availability::Available;
        let want = BackupFields {
            key_backup_id: Some(id(&new)),
            // Nobody turned it off while the backup gave no answer.
            key_cloud_backup: (availability != Availability::Unknown).then_some(on),
            key_backup_removed: vec![id(X)],
            key_backup_unsettled: Some(if on { Unsettled::Write(id(&new)) } else { Unsettled::Clear(id(X)) }),
            key_backup_ask: (availability == Availability::NotReady).then_some(id(&new)),
            ..Default::default()
        };
        assert_eq!(f, want, "{case}");
    }
    // Taken back as well when a dead key does not go.
    let mut p = Phone::with_backup(X, Availability::Available, bound_x.clone());
    p.backup.at().dead_key = Err("still there".into());
    p.tap(OnboardingAction::CreateAcknowledgeReplace);
    p.create();
    assert_eq!((p.saved(), p.fields()), (None, bound_x));
    // An answer about X is none about the restore of a later record.
    let mut p = Phone::restored(X, Availability::Available);
    p.tap(OnboardingAction::CreateAcknowledgeReplace);
    p.holds(Y, Availability::Available);
    p.tap(UiAction::RefreshCloudBackup);
    p.continue_with_saved();
    assert_eq!(p.st.confirm_restore(NET, "0"), Ok(()));
    assert_eq!((p.saved().as_deref(), p.fields().key_backup_removed), (Some(Y), vec![]));
    // Nor is one about another record that came while the restored key waited.
    let mut p = Phone::restored(X, Availability::Available);
    p.continue_with_saved();
    p.knows(Availability::Available, Entry::Live(id(Y)));
    p.tap(OnboardingAction::CreateAcknowledgeReplace);
    assert_eq!(p.st.confirm_restore(NET, "0"), Ok(()));
    assert_eq!((p.saved().as_deref(), p.fields().key_backup_removed), (Some(X), vec![]));
    // The same key again replaces nothing.
    let mut p = Phone::restored(X, Availability::Available);
    p.open_import(X);
    p.st.on_create_acknowledge_replace();
    p.tap(ImportKeyAction::ImportConfirm(Secret::from(X)));
    assert_eq!(p.saved().as_deref(), Some(X));
    assert!(p.fields().key_backup_removed.is_empty() && p.fields().key_backup_replacing.is_none());
}

/// An answer given before the entry was read, or about a lost key, agrees to no
/// record: the other key's backup stays as it is. A stale answer on disk goes.
#[test]
fn an_answer_that_was_not_about_a_record_lists_none() {
    let stale = BackupFields { key_backup_replacing: Some(id("stale")), ..Default::default() };
    // Not read.
    let mut p = Phone::new(Kind::BlockStore, None, stale.clone());
    p.create();
    assert_eq!(p.saved(), None, "it asks first");
    p.tap(OnboardingAction::CreateAcknowledgeReplace);
    p.knows(Availability::Available, Entry::Live(id(X)));
    let new = p.create();
    assert_eq!(p.saved().as_deref(), Some(new.as_str()));
    let f = p.fields();
    assert_eq!((f.key_backup_id, f.key_backup_removed, f.key_backup_replacing), (Some(id(&new)), vec![], None));

    // Lost.
    let mut p = Phone::new(Kind::BlockStore, Some(X), stale);
    p.knows(Availability::Available, Entry::Live(id(X)));
    p.st.apply_unlock_result(Err(keychain::KEY_LOST.into()));
    p.settle();
    p.tap(OnboardingAction::CreateAcknowledgeReplace);
    let new = p.create();
    assert_eq!(p.saved().as_deref(), Some(new.as_str()));
    let f = p.fields();
    assert_eq!((f.key_backup_id, f.key_backup_removed, f.key_backup_replacing), (Some(id(&new)), vec![], None));
    assert!(!p.st.view.onboarding.key_lost);

    // Lost after the yes: that yes is used up by nothing, and a new one is about no
    // record.
    let mut p = Phone::restored(X, Availability::Available);
    p.tap(OnboardingAction::CreateAcknowledgeReplace);
    p.st.apply_unlock_result(Err(keychain::KEY_LOST.into()));
    p.settle();
    let o = &p.st.view.onboarding;
    assert!(!o.saved_key_from_backup && !o.saved_key_present, "the lost key's card speaks");
    p.create();
    assert_eq!(p.saved(), None, "it asks again");
    p.tap(OnboardingAction::CreateAcknowledgeReplace);
    let new = p.create();
    assert_eq!((p.saved().as_deref(), p.fields().key_backup_removed), (Some(new.as_str()), vec![]));
}

/// Every unlock checks whose choice is on disk, at the start and for a tap. A crash
/// before the store leaves an answer that names nothing real: the key that was there
/// all along drops it.
#[test]
fn every_unlock_binds_the_key_it_read() {
    let stale = |id: Option<BackupId>| BackupFields {
        key_backup_id: id,
        key_cloud_backup: Some(true),
        key_backup_written_here: id,
        key_backup_unsettled: id.map(Unsettled::Write),
        key_backup_ask: id,
        key_backup_replacing: Some(self::id("p")),
        ..Default::default()
    };
    let same = BackupFields { key_backup_replacing: None, ..stale(Some(id(X))) };
    let other = BackupFields {
        key_backup_id: Some(id(X)),
        key_backup_removed: vec![id("p")],
        key_backup_unsettled: Some(Unsettled::Clear(id("p"))),
        ..Default::default()
    };
    let suspended = BackupFields { key_backup_suspended_off: Some(id(X)), ..Default::default() };
    let suspended_other = BackupFields { key_backup_suspended_off: Some(id(Y)), ..Default::default() };
    let off = BackupFields {
        key_backup_id: Some(id(X)),
        key_cloud_backup: Some(false),
        key_backup_unsettled: Some(Unsettled::Clear(id(X))),
        ..Default::default()
    };
    let none = BackupFields { key_backup_id: Some(id(X)), ..Default::default() };
    for (before, want) in [
        (stale(Some(id(X))), same),
        (stale(Some(id(Y))), other),
        (suspended, off),
        (suspended_other, none.clone()),
        (BackupFields::default(), none),
    ] {
        // The start.
        let mut p = Phone::new(Kind::BlockStore, Some(X), before.clone());
        p.st.apply_unlock_result(Ok(Some(X.to_string().into())));
        assert_eq!(p.fields(), want, "start");
        // A tap, with the wallet open and the key gone from memory.
        let mut p = Phone::new(Kind::BlockStore, Some(X), before.clone());
        p.st.activate(X, false).unwrap();
        assert_eq!(p.fields(), before, "a key that was not read binds nothing");
        p.st.keys.material.clear();
        p.st.view.ui.screen = Route::Settings;
        SCRIPTED_UNLOCKS.with(|s| *s.borrow_mut() = Some(Vec::new()));
        p.tap(SettingsAction::OpenAccountPicker);
        let gen = p.st.wallet_gen;
        p.st.finish_unlock(gen, Ok(Some(X.to_string().into())));
        SCRIPTED_UNLOCKS.with(|s| *s.borrow_mut() = None);
        assert_eq!(p.fields(), want, "tap");
        // A failed save changes nothing in memory: a later one writes the old values.
        let mut p = Phone::new(Kind::BlockStore, Some(X), before.clone());
        p.st.activate(X, false).unwrap();
        let config = p.config();
        Phone::no_more_saves(&p.dir);
        p.st.bind_unlocked_seed(X);
        p.saves_again(&config);
        p.tap(SettingsAction::SetChunk("300".into()));
        assert_eq!(p.fields(), before);
    }
}

/// What a new key's choice is: the switch when a backup can be written; else off
/// only if the user moved it there, or if the question comes later. No choice when a
/// record of this very key may be there.
#[test]
fn a_new_key_is_bound_by_the_switch_or_not_at_all() {
    let (x, y) = (Entry::Live(id(X)), Entry::Live(id(Y)));
    #[rustfmt::skip]
    let table = [
        // availability, entry, create, moved to, on, asked later, marker
        (Availability::Available, Entry::None, true, None, Some(true), false, Some(true)),
        (Availability::Available, Entry::None, true, Some(false), Some(false), false, None),
        (Availability::Available, Entry::None, false, None, Some(true), false, Some(true)),
        (Availability::Available, x, false, Some(false), Some(false), false, Some(false)),
        (Availability::Available, y, false, Some(false), Some(false), false, None),
        (Availability::NotReady, Entry::None, true, None, Some(false), true, None),
        (Availability::NotReady, Entry::Unread, true, None, Some(false), true, None),
        (Availability::NotReady, Entry::None, false, None, Some(false), true, None),
        (Availability::NotReady, x, false, None, None, true, None),
        (Availability::NotReady, Entry::Unread, false, None, None, true, None),
        (Availability::NotReady, y, false, None, Some(false), true, None),
        (Availability::NotReady, Entry::None, true, Some(true), Some(true), false, None),
        (Availability::NotReady, x, false, Some(true), Some(true), false, None),
        (Availability::NotReady, Entry::None, true, Some(false), Some(false), false, None),
        (Availability::Unknown, x, false, None, None, false, None),
        (Availability::Unknown, x, false, Some(false), None, false, None),
        (Availability::NoPlayServices, Entry::Unread, false, None, None, false, None),
        (Availability::NoScreenLock, Entry::None, true, None, None, false, None),
        (Availability::NoPlayServices, Entry::None, false, None, None, false, None),
        (Availability::Unknown, y, false, None, None, false, None),
        (Availability::Unknown, Entry::None, true, Some(false), Some(false), false, None),
    ];
    for (availability, entry, create, moved, on, asked, marker) in table {
        let case = format!("{availability:?} {entry:?} create={create} moved={moved:?}");
        let mut p = Phone::new(Kind::BlockStore, None, BackupFields::default());
        p.knows(availability, entry);
        // The answer without a record: this is not about replacing.
        p.st.create_replace_ack = CreateReplaceAck::SavedWallet;
        let new = if create {
            p.tap(OnboardingAction::DoorCreateDevice(12));
            if let Some(to) = moved {
                p.tap(UiAction::SetIcloudBackup(to));
            }
            assert_eq!(p.st.view.ui.icloud_enabled, availability == Availability::Available, "{case}");
            let words = p.st.keys.pending_mnemonic.clone().unwrap();
            p.tap(BackupWordsAction::BackupContinue);
            let answer: Vec<&str> = p.st.quiz_indices.iter().map(|i| words.split(' ').nth(*i).unwrap()).collect();
            p.tap(QuizAction::QuizSubmit(Secret::from(answer.join(" ").as_str())));
            words
        } else {
            p.open_import(X);
            if let Some(to) = moved {
                p.tap(UiAction::SetIcloudBackup(to));
            }
            p.st.create_replace_ack = CreateReplaceAck::SavedWallet;
            p.tap(ImportKeyAction::ImportConfirm(Secret::from(X)));
            Zeroizing::new(X.to_string())
        };
        assert_eq!(p.saved().as_deref(), Some(new.as_str()), "{case}");
        let new = id(&new);
        let want = BackupFields {
            key_backup_id: Some(new),
            key_cloud_backup: on,
            key_backup_ask: asked.then_some(new),
            key_backup_unsettled: marker.map(|write| if write { Unsettled::Write(new) } else { Unsettled::Clear(new) }),
            ..Default::default()
        };
        assert_eq!(p.fields(), want, "{case}");
    }
}

/// A backup can be written when the key is saved. On is saved only if the page showed
/// on, off only if somebody moved it there. Shown off, because none could be written a
/// moment before, and not moved: nobody chose, and nothing is written.
#[test]
fn a_new_key_is_saved_as_the_page_showed_it() {
    #[rustfmt::skip]
    let table = [
        // while the page was open, moved to, shown, saved
        (Availability::Available, None, true, Some(true)),
        (Availability::NoScreenLock, Some(true), true, Some(true)),
        (Availability::NoScreenLock, Some(false), false, Some(false)),
        (Availability::NoScreenLock, None, false, None),
    ];
    for create in [true, false] {
        for (before, moved, shows, saved) in table {
            let mut p = Phone::new(Kind::BlockStore, None, BackupFields::default());
            p.knows(before, Entry::None);
            let (text, last): (_, Action) = match create {
                true => {
                    p.tap(OnboardingAction::DoorCreateDevice(12));
                    let words = p.st.keys.pending_mnemonic.clone().unwrap();
                    p.tap(BackupWordsAction::BackupContinue);
                    let answer: Vec<&str> = p.st.quiz_indices.iter().map(|i| words.split(' ').nth(*i).unwrap()).collect();
                    let answer = QuizAction::QuizSubmit(Secret::from(answer.join(" ").as_str()));
                    (words, answer.into())
                }
                false => {
                    p.open_import(X);
                    (X.to_string().into(), ImportKeyAction::ImportConfirm(Secret::from(X)).into())
                }
            };
            if let Some(to) = moved {
                p.tap(UiAction::SetIcloudBackup(to));
            }
            assert_eq!(p.st.view.ui.icloud_backup, shows, "the page");
            p.backup.set(stamp(Availability::Available, Entry::None));
            p.tap(last);
            assert_eq!(p.saved().as_deref(), Some(text.as_str()));
            let new = id(&text);
            let want = BackupFields {
                key_backup_id: Some(new),
                key_cloud_backup: saved,
                key_backup_unsettled: (saved == Some(true)).then_some(Unsettled::Write(new)),
                ..Default::default()
            };
            assert_eq!(p.fields(), want, "create={create} shows={shows} moved={moved:?}");
        }
    }
}

/// A key whose backup the user turned off stays off when it is typed in again, and
/// the page never shows on first; moved on by hand it is on. An off that nobody
/// chose does not count.
#[test]
fn an_import_keeps_an_earlier_off_of_the_same_key() {
    let by_field = BackupFields { key_backup_suspended_off: Some(id(X)), key_backup_removed: vec![id(X)], ..Default::default() };
    let by_binding = BackupFields { key_backup_id: Some(id(X)), key_cloud_backup: Some(false), ..Default::default() };
    let asked = BackupFields { key_backup_ask: Some(id(X)), ..by_binding.clone() };
    for (before, text, moves, on) in [
        (&by_field, X, false, false),
        (&by_binding, X, false, false),
        (&by_field, X, true, true),
        (&by_field, Y, false, true),
        (&by_binding, Y, false, true),
        (&asked, X, false, true),
    ] {
        let mut p = Phone::new(Kind::BlockStore, None, before.clone());
        p.knows(Availability::Available, Entry::None);
        p.open_import("");
        assert!(p.st.view.ui.icloud_backup, "nothing typed yet: where it starts");
        p.open_import(text);
        assert_eq!(p.st.view.ui.icloud_backup, on && !moves, "shown before it is saved");
        if moves {
            p.tap(UiAction::SetIcloudBackup(true));
            assert!(p.st.view.ui.icloud_backup);
        }
        p.tap(ImportKeyAction::ImportConfirm(Secret::from(text)));
        let f = p.fields();
        assert_eq!((f.key_backup_id, f.key_cloud_backup), (Some(id(text)), Some(on)));
        assert_eq!(f.key_backup_unsettled, Some(if on { Unsettled::Write(id(text)) } else { Unsettled::Clear(id(text)) }));
        assert_eq!((f.key_backup_suspended_off, f.key_backup_ask), (None, None));
        assert_eq!(f.key_backup_removed.contains(&id(X)), !before.key_backup_removed.is_empty() && (!on || text != X), "on takes it off the list");
    }
}

/// Turned off once more on the page, while the entry cannot be read: still off, and not
/// "no choice".
#[test]
fn an_earlier_off_moved_off_again_stays_off() {
    let before = BackupFields { key_backup_id: Some(id(X)), key_cloud_backup: Some(false), ..Default::default() };
    for availability in ALL {
        let mut p = Phone::new(Kind::BlockStore, None, before.clone());
        p.knows(availability, Entry::Live(id(X)));
        p.st.create_replace_ack = CreateReplaceAck::SavedWallet;
        p.open_import(X);
        p.tap(UiAction::SetIcloudBackup(false));
        p.st.create_replace_ack = CreateReplaceAck::SavedWallet;
        p.tap(ImportKeyAction::ImportConfirm(Secret::from(X)));
        let f = p.fields();
        assert_eq!((f.key_cloud_backup, f.key_backup_unsettled), (Some(false), Some(Unsettled::Clear(id(X)))), "{availability:?}");
        assert_eq!((p.saved().as_deref(), f.key_backup_ask), (Some(X), None), "{availability:?}");
    }
}

/// A key saved while no backup could be written, with the switch left alone: nobody
/// turned it off, so typed in again later it starts on like any other. One whose
/// switch was moved off then stays off.
#[test]
fn an_off_that_nobody_chose_is_not_kept() {
    for availability in ALL.into_iter().filter(|a| *a != Availability::Available) {
        for (moves, on) in [(None, true), (Some(true), true), (Some(false), false)] {
            let case = format!("{availability:?} moves={moves:?}");
            let mut p = Phone::new(Kind::BlockStore, None, BackupFields::default());
            p.knows(availability, Entry::None);
            p.open_import(X);
            if let Some(to) = moves {
                p.tap(UiAction::SetIcloudBackup(to));
            }
            p.tap(ImportKeyAction::ImportConfirm(Secret::from(X)));
            assert_eq!(p.saved().as_deref(), Some(X), "{case}");
            let by_hand = moves == Some(true);
            assert_eq!(p.fields().key_cloud_backup == Some(true), by_hand, "{case}: on only by hand");
            assert_eq!(p.fields().key_backup_unsettled, None, "{case}: and nothing is written yet");
            keychain::delete_secret(p.account).unwrap();
            let mut p = p.restart();
            p.knows(Availability::Available, Entry::None);
            p.open_import(X);
            assert_eq!(p.st.view.ui.icloud_backup, on, "{case}");
            p.tap(ImportKeyAction::ImportConfirm(Secret::from(X)));
            assert_eq!(p.fields().key_cloud_backup, Some(on), "{case}");
        }
    }
}

/// A restore keeps an off that the user chose for this very key, wherever it is
/// written down; one that nobody chose, or for another key, does not count.
#[test]
fn a_restore_keeps_an_earlier_off_of_the_same_key() {
    let bound_off = |of: &str| BackupFields { key_backup_id: Some(id(of)), key_cloud_backup: Some(false), ..Default::default() };
    for availability in ALL {
        for (before, off) in [
            (bound_off(X), true),
            (BackupFields { key_backup_suspended_off: Some(id(X)), ..Default::default() }, true),
            (BackupFields { key_backup_ask: Some(id(X)), ..bound_off(X) }, false),
            (bound_off(Y), false),
        ] {
            let mut p = Phone::with_backup(X, availability, before.clone());
            let told = p.st.view.onboarding.saved_key_note.contains(copy::RESTORE_KEEPS_BACKUP);
            p.continue_with_saved();
            assert_eq!(p.st.confirm_restore(NET, "0"), Ok(()));
            let f = p.fields();
            assert_eq!(told, f.key_cloud_backup == Some(true), "{availability:?} {before:?}: said before it is turned on");
            let kept = f.key_cloud_backup == Some(false) && f.key_backup_unsettled == Some(Unsettled::Clear(id(X)));
            assert_eq!((f.key_backup_id, kept), (Some(id(X)), off), "{availability:?} {before:?}");
            assert_eq!(f.key_cloud_backup == Some(false), off, "{availability:?} {before:?}");
        }
    }
}

/// A switch moved for one key says nothing about another one that is typed over it.
/// Moved before any key was there, or for this one however it is spelled, it counts.
#[test]
fn a_moved_switch_counts_for_its_key_alone() {
    let off_before = |of: &str| BackupFields { key_backup_id: Some(id(of)), key_cloud_backup: Some(false), ..Default::default() };
    let spelled = format!("  {}  ", X.to_uppercase());
    assert_eq!(id(&spelled), id(X));
    for (case, before, first, to, typed, on) in [
        ("off for X, then Y", BackupFields::default(), X, false, &[Y][..], true),
        ("on for Y, then X, which was turned off", off_before(X), Y, true, &[X][..], false),
        ("off for X, then half of X, then Y", BackupFields::default(), X, false, &["abandon", "", Y][..], true),
        ("off for X, then half of X, then X", BackupFields::default(), X, false, &["abandon", "", X][..], false),
        ("off for X, spelled anew", BackupFields::default(), X, false, &[spelled.as_str()][..], false),
        ("off before any key", BackupFields::default(), "", false, &[X][..], false),
        ("on before any key", off_before(X), "", true, &[X][..], true),
    ] {
        let mut p = Phone::new(Kind::BlockStore, None, before);
        p.knows(Availability::Available, Entry::None);
        p.open_import(first);
        p.tap(UiAction::SetIcloudBackup(to));
        for text in typed {
            p.type_key(text);
        }
        assert_eq!(p.st.view.ui.icloud_backup, on, "{case}: shown before it is saved");
        let last = *typed.last().unwrap();
        p.tap(ImportKeyAction::ImportConfirm(Secret::from(last)));
        let f = p.fields();
        assert_eq!((f.key_backup_id, f.key_cloud_backup), (Some(id(last)), Some(on)), "{case}");
    }
    // Confirm brings a text of its own.
    let mut p = Phone::new(Kind::BlockStore, None, BackupFields::default());
    p.knows(Availability::Available, Entry::None);
    p.open_import(X);
    p.tap(UiAction::SetIcloudBackup(false));
    p.tap(ImportKeyAction::ImportConfirm(Secret::from(Y)));
    assert_eq!((p.fields().key_backup_id, p.fields().key_cloud_backup), (Some(id(Y)), Some(true)));
}

/// The marker of the key before goes with its binding, unless that key is to be
/// removed.
#[test]
fn a_new_binding_takes_the_old_marker_along() {
    let old = |removed: &[&str], marker: &str| BackupFields {
        key_backup_id: Some(id("old")),
        key_cloud_backup: Some(true),
        key_backup_written_here: Some(id("old")),
        key_backup_cleared_here: Some(id("old")),
        key_backup_removed: removed.iter().map(|t| id(t)).collect(),
        key_backup_unsettled: Some(Unsettled::Clear(id(marker))),
        ..Default::default()
    };
    for (before, left) in [
        (old(&[], "old"), None),
        (old(&["old"], "old"), Some(Unsettled::Clear(id("old")))),
        (old(&["else"], "else"), Some(Unsettled::Clear(id("else")))),
    ] {
        let after = bound(&before, id(X), Bind::Unlocked, Availability::Available);
        assert_eq!(after.key_backup_unsettled, left);
        assert_eq!((after.key_backup_written_here, after.key_backup_cleared_here, after.key_cloud_backup), (None, None, None));
        assert_eq!(after.key_backup_removed, before.key_backup_removed);
    }
}

/// Settings shows only a choice for the key that was read, and the switch is on only
/// while its record is there and the check says yes.
#[test]
fn settings_shows_the_bound_choice() {
    let on = BackupFields { key_backup_id: Some(id(X)), key_cloud_backup: Some(true), key_backup_written_here: Some(id(X)), ..Default::default() };
    let missing = BackupFields { key_backup_id: Some(id(X)), ..Default::default() };
    let asked = BackupFields { key_cloud_backup: Some(false), key_backup_ask: Some(id(X)), ..missing.clone() };
    let off = BackupFields { key_cloud_backup: Some(false), ..missing.clone() };
    let cleared = BackupFields { key_backup_cleared_here: Some(id(X)), ..off.clone() };
    let there = Entry::Live(id(X));
    use Availability::*;
    let not_ready_there = format!("{} {}", copy::GOOGLE_NOT_READY, copy::GOOGLE_NOT_READY_COPY_KEPT);
    #[rustfmt::skip]
    let table = [
        // fields, check, entry, on, "Keep Google backup off", another key's record, note
        (&on, Available, there, true, false, false, copy::GOOGLE_ON_SETTINGS),
        (&on, Available, Entry::None, false, false, false, copy::GOOGLE_SAVING),
        (&on, Available, Entry::Live(id(Y)), false, false, true, copy::GOOGLE_DIFFERENT_KEY),
        (&on, NotReady, there, false, true, false, &not_ready_there),
        (&on, NotReady, Entry::None, false, true, false, copy::GOOGLE_NOT_READY),
        (&on, NoScreenLock, there, false, true, false, copy::GOOGLE_REMOVING_NO_LOCK),
        (&on, NoPlayServices, there, false, true, false, copy::GOOGLE_NO_PLAY_SERVICES_INTENT_ON),
        (&on, Unknown, there, false, true, false, copy::GOOGLE_CHECK_FAILED_SETTINGS),
        (&missing, Available, there, false, true, false, copy::GOOGLE_COPY_FROM_BEFORE),
        (&missing, NotReady, there, false, true, false, &not_ready_there),
        (&missing, Available, Entry::None, false, false, false, copy::GOOGLE_OFF_NEVER),
        (&missing, Available, Entry::Foreign(id(Y)), false, false, true, copy::GOOGLE_UNREADABLE),
        (&asked, Available, there, false, true, false, copy::GOOGLE_COPY_FROM_BEFORE),
        (&off, Available, there, false, false, false, copy::GOOGLE_REMOVING),
        (&off, Available, Entry::Cleared, false, false, false, copy::GOOGLE_OFF_NEVER),
        (&cleared, Available, Entry::Cleared, false, false, false, copy::GOOGLE_REMOVED),
        (&missing, NoScreenLock, Entry::None, false, false, false, copy::GOOGLE_NO_LOCK_SETTINGS),
        (&off, NoPlayServices, Entry::None, false, false, false, copy::GOOGLE_NO_PLAY_SERVICES),
    ];
    for (fields, availability, entry, shows_on, keep_off, other, note) in table {
        let case = format!("{fields:?} {availability:?} {entry:?}");
        let mut p = Phone::new(Kind::BlockStore, Some(X), fields.clone());
        p.st.apply_unlock_result(Ok(Some(X.to_string().into())));
        p.st.view.ui.screen = Route::Settings;
        p.knows(availability, entry);
        let u = &p.st.view.ui;
        assert_eq!((u.icloud_backup, u.cloud_backup_can_keep_off, u.cloud_backup_other_key), (shows_on, keep_off, other), "{case}");
        assert_eq!(u.cloud_backup_note, note, "{case}");
        assert_eq!((u.icloud_enabled, u.cloud_backup_can_set_lock), (availability == Available, availability == NoScreenLock), "{case}");
        assert_eq!(u.cloud_backup_label, copy::GOOGLE_BACKUP_SWITCH);
        // The risk is said by the choice, whatever the switch shows; the way to turn it off
        // only where the switch can do that, or its button.
        let info = match (fields.key_cloud_backup, availability) {
            (Some(true), NoScreenLock) => copy::GOOGLE_ON_NO_LOCK_DETAIL,
            (Some(true), Available) if !shows_on => copy::GOOGLE_ON_NOT_THERE_DETAIL,
            (Some(true), _) => copy::GOOGLE_ON_SETTINGS_DETAIL,
            _ => "",
        };
        assert_eq!(u.cloud_backup_info, info, "{case}");
    }
    // A wallet that was not read from the key store says nothing about the choice, and
    // its switch does nothing.
    let mut p = Phone::new(Kind::BlockStore, Some(X), on);
    p.st.activate(X, false).unwrap();
    p.st.view.ui.screen = Route::Settings;
    p.knows(Availability::Available, there);
    assert!(!p.st.view.ui.icloud_backup && !p.st.view.ui.icloud_enabled);
    let before = p.fields();
    p.tap(UiAction::SetIcloudBackup(false));
    assert_eq!(p.fields(), before);
}

// ---- the network switch ----

/// Settings saves another network once the wallet is open there: a stop, or a key
/// that does not open there, leaves the config on the one that works.
#[test]
fn the_network_is_saved_only_once_the_wallet_is_open_there() {
    let test_key = app_core::keyexport::export_formats(X, NET, 0, 0).unwrap().account_xprv.unwrap();
    let mut p = Phone::new(Kind::IcloudKeychain, None, BackupFields::default());
    p.import(&test_key);
    p.st.view.ui.screen = Route::Settings;
    let before = p.config();
    // Were it saved first, this would show: the file cannot be written any more.
    std::fs::write(p.dir.join("config.json"), "untouched").unwrap();
    p.tap(SettingsAction::SetNetwork("mainnet".into()));
    assert_eq!((p.st.network, p.st.view.ui.status.as_str()), (NET, copy::NETWORK_NOT_CHANGED));
    assert_eq!(std::fs::read_to_string(p.dir.join("config.json")).unwrap(), "untouched", "no save on the way");
    p.tap(SettingsAction::SetNetwork("signet".into()));
    assert_eq!(p.config()["network"], "signet");
    assert_eq!(before["network"], NET.as_str());

    // No wallet: the choice is all there is to save.
    let mut p = Phone::new(Kind::IcloudKeychain, None, BackupFields::default());
    p.tap(SettingsAction::SetNetwork("signet".into()));
    assert_eq!(p.config()["network"], "signet");
}

/// A create or an import over the backup's X that dies between the store and the
/// binding: X is still the bound one, so nothing shows on for the new key, and the
/// unlock binds that one with no choice and lists X, as the user agreed.
#[test]
fn a_new_key_that_died_before_its_binding_is_bound_at_the_unlock() {
    let bound_x = BackupFields { key_backup_id: Some(id(X)), key_cloud_backup: Some(true), ..Default::default() };
    for create in [true, false] {
        let mut p = Phone::with_backup(X, Availability::Available, bound_x.clone());
        p.tap(OnboardingAction::CreateAcknowledgeReplace);
        at_store(|when| if when == "stored" { panic!("between the store and the bind") });
        match create {
            true => drop(p.create()),
            false => {
                p.open_import(Y);
                p.st.on_create_acknowledge_replace();
                p.tap(ImportKeyAction::ImportConfirm(Secret::from(Y)));
            }
        }
        assert!(p.st.ident.is_none(), "it did not get to the binding");
        AT_SEED_STORE.with(|s| *s.borrow_mut() = None);
        let mut p = p.restart();
        let new = Zeroizing::new(p.saved().expect("the key store has it"));
        assert_eq!(p.fields(), BackupFields { key_backup_replacing: Some(id(X)), ..bound_x.clone() }, "create={create}");
        p.probe();
        assert!(!p.st.view.ui.icloud_backup);
        p.continue_with_saved();
        assert!(p.st.ident.is_some() && !p.st.view.ui.icloud_backup, "create={create}");
        let want = BackupFields {
            key_backup_id: Some(id(&new)),
            key_backup_removed: vec![id(X)],
            key_backup_unsettled: Some(Unsettled::Clear(id(X))),
            ..Default::default()
        };
        assert_eq!(p.fields(), want, "create={create}");
    }
}

/// A new phone has no config yet: the save ahead of the store makes it, and one
/// without the chosen network and account.
#[test]
fn a_restore_needs_no_config() {
    let mut p = Phone::restored(X, Availability::Available);
    p.continue_with_saved();
    std::fs::remove_file(p.dir.join("config.json")).unwrap();
    let dir = p.dir.clone();
    at_store(move |when| {
        let c: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("config.json")).unwrap()).unwrap();
        assert_eq!(c["network"] == "mainnet", when == "bound", "{when}");
    });
    assert_eq!(p.st.confirm_restore(Network::Mainnet, "2"), Ok(()));
    assert_eq!(p.place(), ("mainnet".into(), 2, 0));
    let f = p.fields();
    assert_eq!((f.key_backup_id, f.key_cloud_backup, f.key_backup_unsettled), (Some(id(X)), Some(true), Some(Unsettled::Write(id(X)))));
}

/// The restore's permission is for a phone without a key only: one that has got its
/// own meanwhile, or whose key store gives no answer, keeps what it has.
#[test]
fn a_restore_never_writes_over_a_key() {
    for (answer, yes) in [(None, false), (None, true), (Some(Err("busy".to_string())), false), (Some(Err("busy".to_string())), true)] {
        let mut p = Phone::restored(X, Availability::Available);
        p.continue_with_saved();
        match yes {
            // To a new key, and not to this.
            true => p.tap(OnboardingAction::CreateAcknowledgeReplace),
            // Nothing that Welcome knows of would be replaced.
            false => p.knows(Availability::Available, Entry::None),
        }
        keychain::store_secret_protected(p.account, Y, false).unwrap();
        p.backup.at().item = answer.clone();
        assert_eq!(p.st.confirm_restore(NET, "0"), Err(RestoreRefused::NotStored), "{answer:?} yes={yes}");
        assert_eq!((p.saved().as_deref(), p.st.view.ui.status.as_str()), (Some(Y), copy::SAVED_KEY_STAYS), "{answer:?} yes={yes}");
        assert!(p.st.ident.is_none());
    }
}

/// With Google's backup the config is replaced whole, so its fields are never half
/// there; elsewhere it is written as before.
#[test]
fn the_config_is_replaced_whole_where_the_fields_count() {
    for (kind, whole) in [(Kind::BlockStore, true), (Kind::IcloudKeychain, false), (Kind::None, false)] {
        let mut p = Phone::new(kind, None, BackupFields::default());
        let file = p.dir.join("config.json");
        let link = p.dir.join("same-file.json");
        std::fs::hard_link(&file, &link).unwrap();
        p.tap(SettingsAction::SetChunk("300".into()));
        let new = std::fs::read_to_string(&file).unwrap();
        assert!(new.contains("300"));
        assert_eq!(std::fs::read_to_string(&link).unwrap() != new, whole, "{kind:?}: a new file, moved into place");
    }
}
