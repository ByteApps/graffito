//! The shell contract over UniFFI: the app object serving fixtures, one
//! snapshot getter per view, the action log and the change listener.
//!
//! Two modes. Fixture mode (`new`, `new_fixture`) serves canned views.
//! Real mode (`new_real`) runs the shell's state machine on its own thread
//! through `graffito_shell::app::driver`; the getters then serve the views
//! that thread last published. See `docs/plans/native-ui-contracts.md`.

use graffito_shell::*;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use graffito_shell::app::driver::HostBusy;
use crate::real::{AppConfig, FfiHost, PlatformHost};
use zeroize::Zeroize;

/// Failures of the fixture API.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum GraffitoError {
    /// No fixture has this name (see `fixture_names()`).
    UnknownFixture { name: String },
    /// Real mode only: another real app is alive in this process (the shell's
    /// worker queue is process-wide, so there can be one).
    AlreadyRunning,
    /// `load_fixture` on a real app.
    NotFixtureMode,
    /// `AppConfig.network` is not one of `mainnet`, `testnet4` (or
    /// `testnet`), `signet`, `regtest`. Names are lower case and exact.
    UnknownNetwork { name: String },
}

impl std::fmt::Display for GraffitoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraffitoError::UnknownFixture { name } => write!(f, "unknown fixture: {name}"),
            GraffitoError::AlreadyRunning => f.write_str("a real app is already running in this process"),
            GraffitoError::NotFixtureMode => f.write_str("not a fixture-mode app"),
            GraffitoError::UnknownNetwork { name } => write!(f, "unknown network: {name}"),
        }
    }
}

impl std::error::Error for GraffitoError {}

/// Version of the frozen bridge contract; apps compare it at start-up.
#[uniffi::export]
pub fn contract_version() -> u32 {
    CONTRACT_VERSION
}

/// Every fixture name `GraffitoApp::new_fixture` and `load_fixture` accept:
/// the 47 screens, then the modals.
#[uniffi::export]
pub fn fixture_names() -> Vec<String> {
    graffito_shell::fixture_names().iter().map(|s| s.to_string()).collect()
}

/// One variant per view; names the views a change touched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ViewSection {
    Ui,
    Modals,
    Info,
    Terms,
    Settings,
    BackupWords,
    ImportKey,
    Quiz,
    Home,
    Note,
    Compose,
    Change,
    PayFrom,
    Sweep,
    FundingWalletScreen,
    ExportPsbt,
    Confirm,
    Coins,
    AccountPicker,
    PublicKeys,
    PrivateKeys,
    QuantumKeys,
    Activity,
    Onboarding,
    Dice,
    EntropySource,
    Contacts,
    FundingWallets,
    ImportSignedPsbt,
    Notebooks,
    /// Real mode: the shell thread died (a panic outside a handler). Sent once;
    /// afterwards `is_alive()` is false and `dispatch` is dropped. Not a view.
    Failed,
    /// The new notebooks: the list, the open one, "Add bitcoin".
    NbkList,
    Nbk,
    NbkAddBitcoin,
    /// Writing a note of theirs, the review, what came of sending it, "Speed up".
    NbkWrite,
    NbkReview,
    NbkSent,
    NbkFaster,
    /// Contact cards, contacts, one note, closing, the bitcoin of all of them, and what the page with the
    /// recovery phrase says besides.
    NbkOwnCard,
    NbkRecordCard,
    NbkCardSettings,
    NbkContacts,
    NbkAddContact,
    NbkContact,
    NbkCompare,
    NbkNotePage,
    NbkClose,
    NbkStepReview,
    NbkBitcoin,
    NbkReceivedSats,
    NbkPhrase,
}

/// The sections a late subscriber is replayed: every section that differs
/// from the defaults (a client that starts from its own defaults) or from the
/// pre-boot seed (`driver::pre_boot_views`, which a client that read the
/// getters before the first publish holds). Without the second diff, a client
/// that read Welcome busy before boot and subscribed after the boot check
/// answered, with onboarding back at its defaults, would never be told
/// Welcome is idle.
pub fn replay_sections(views: &Views) -> Vec<ViewSection> {
    let mut out = diff_sections(&Views::default(), views);
    for s in diff_sections(&graffito_shell::app::driver::pre_boot_views(), views) {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out
}

#[cfg(test)]
mod replay_sections_tests {
    use super::*;

    /// Onboarding back at its defaults after boot still differs from the seed
    /// a client may hold, so it is replayed; a default-holding client gets
    /// the seed's busy section too.
    #[test]
    fn replay_covers_both_the_defaults_and_the_pre_boot_seed() {
        assert!(replay_sections(&Views::default()).contains(&ViewSection::Onboarding));
        assert!(replay_sections(&graffito_shell::app::driver::pre_boot_views()).contains(&ViewSection::Onboarding));
        let s = replay_sections(&Views::default());
        assert_eq!(s.len(), 1, "only onboarding differs: {s:?}");
    }
}

/// The sections whose view differs between `old` and `new`, in declaration order.
pub fn diff_sections(old: &Views, new: &Views) -> Vec<ViewSection> {
    let mut out = Vec::new();
    if old.ui != new.ui {
        out.push(ViewSection::Ui);
    }
    if old.modals != new.modals {
        out.push(ViewSection::Modals);
    }
    if old.info != new.info {
        out.push(ViewSection::Info);
    }
    if old.terms != new.terms {
        out.push(ViewSection::Terms);
    }
    if old.settings != new.settings {
        out.push(ViewSection::Settings);
    }
    if old.backup_words != new.backup_words {
        out.push(ViewSection::BackupWords);
    }
    if old.import_key != new.import_key {
        out.push(ViewSection::ImportKey);
    }
    if old.quiz != new.quiz {
        out.push(ViewSection::Quiz);
    }
    if old.home != new.home {
        out.push(ViewSection::Home);
    }
    if old.note != new.note {
        out.push(ViewSection::Note);
    }
    if old.compose != new.compose {
        out.push(ViewSection::Compose);
    }
    if old.change != new.change {
        out.push(ViewSection::Change);
    }
    if old.pay_from != new.pay_from {
        out.push(ViewSection::PayFrom);
    }
    if old.sweep != new.sweep {
        out.push(ViewSection::Sweep);
    }
    if old.funding_wallet_screen != new.funding_wallet_screen {
        out.push(ViewSection::FundingWalletScreen);
    }
    if old.export_psbt != new.export_psbt {
        out.push(ViewSection::ExportPsbt);
    }
    if old.confirm != new.confirm {
        out.push(ViewSection::Confirm);
    }
    if old.coins != new.coins {
        out.push(ViewSection::Coins);
    }
    if old.account_picker != new.account_picker {
        out.push(ViewSection::AccountPicker);
    }
    if old.public_keys != new.public_keys {
        out.push(ViewSection::PublicKeys);
    }
    if old.private_keys != new.private_keys {
        out.push(ViewSection::PrivateKeys);
    }
    if old.quantum_keys != new.quantum_keys {
        out.push(ViewSection::QuantumKeys);
    }
    if old.activity != new.activity {
        out.push(ViewSection::Activity);
    }
    if old.onboarding != new.onboarding {
        out.push(ViewSection::Onboarding);
    }
    if old.dice != new.dice {
        out.push(ViewSection::Dice);
    }
    if old.entropy_source != new.entropy_source {
        out.push(ViewSection::EntropySource);
    }
    if old.contacts != new.contacts {
        out.push(ViewSection::Contacts);
    }
    if old.funding_wallets != new.funding_wallets {
        out.push(ViewSection::FundingWallets);
    }
    if old.import_signed_psbt != new.import_signed_psbt {
        out.push(ViewSection::ImportSignedPsbt);
    }
    if old.notebooks != new.notebooks {
        out.push(ViewSection::Notebooks);
    }
    if old.nbk_list != new.nbk_list {
        out.push(ViewSection::NbkList);
    }
    if old.nbk != new.nbk {
        out.push(ViewSection::Nbk);
    }
    if old.nbk_add_bitcoin != new.nbk_add_bitcoin {
        out.push(ViewSection::NbkAddBitcoin);
    }
    if old.nbk_write != new.nbk_write {
        out.push(ViewSection::NbkWrite);
    }
    if old.nbk_review != new.nbk_review {
        out.push(ViewSection::NbkReview);
    }
    if old.nbk_sent != new.nbk_sent {
        out.push(ViewSection::NbkSent);
    }
    if old.nbk_faster != new.nbk_faster {
        out.push(ViewSection::NbkFaster);
    }
    if old.nbk_own_card != new.nbk_own_card {
        out.push(ViewSection::NbkOwnCard);
    }
    if old.nbk_record_card != new.nbk_record_card {
        out.push(ViewSection::NbkRecordCard);
    }
    if old.nbk_card_settings != new.nbk_card_settings {
        out.push(ViewSection::NbkCardSettings);
    }
    if old.nbk_contacts != new.nbk_contacts {
        out.push(ViewSection::NbkContacts);
    }
    if old.nbk_add_contact != new.nbk_add_contact {
        out.push(ViewSection::NbkAddContact);
    }
    if old.nbk_contact != new.nbk_contact {
        out.push(ViewSection::NbkContact);
    }
    if old.nbk_compare != new.nbk_compare {
        out.push(ViewSection::NbkCompare);
    }
    if old.nbk_note_page != new.nbk_note_page {
        out.push(ViewSection::NbkNotePage);
    }
    if old.nbk_close != new.nbk_close {
        out.push(ViewSection::NbkClose);
    }
    if old.nbk_step_review != new.nbk_step_review {
        out.push(ViewSection::NbkStepReview);
    }
    if old.nbk_bitcoin != new.nbk_bitcoin {
        out.push(ViewSection::NbkBitcoin);
    }
    if old.nbk_received_sats != new.nbk_received_sats {
        out.push(ViewSection::NbkReceivedSats);
    }
    if old.nbk_phrase != new.nbk_phrase {
        out.push(ViewSection::NbkPhrase);
    }
    out
}

/// Implemented in Swift / Kotlin. Called from the app's worker thread, never
/// on the caller's stack and never with an internal lock held, so it may call
/// straight back into the app.
#[uniffi::export(with_foreign)]
pub trait AppListener: Send + Sync {
    /// The views named in `sections` changed; re-read them with the getters.
    fn changed(&self, sections: Vec<ViewSection>);
}

// --- M0 spike demo (kept; independent of the shell views) ------------------

#[derive(Clone, uniffi::Enum)]
pub enum DemoAction {
    Increment,
    /// May carry secret key material. UniFFI needs a plain `String` at the
    /// boundary; the worker zeroizes it right after parsing.
    SetText { text: String },
}

/// Redacting `Debug`: never prints the text, only its length.
impl std::fmt::Debug for DemoAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DemoAction::Increment => f.write_str("Increment"),
            DemoAction::SetText { text } => {
                write!(f, "SetText {{ text: <redacted, {} bytes> }}", text.len())
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DemoView {
    pub counter: u32,
    pub text_len: u32,
    pub detected_format: String,
}

/// Demo change callback. Called from the app's worker thread.
#[uniffi::export(with_foreign)]
pub trait DemoListener: Send + Sync {
    fn changed(&self);
}

/// Label the import text using app-core's real parser. The text is never
/// logged or stored. Mnemonic checks are network-independent; xprv is tried
/// on mainnet then testnet.
fn detect_format(text: &str) -> String {
    use notes_core::Network;
    for net in [Network::Mainnet, Network::Testnet4] {
        if let Ok(km) = app_core::identity::parse_key_material(text, net) {
            return km.kind().to_string();
        }
    }
    if text.trim().is_empty() { "empty" } else { "unrecognized" }.to_string()
}

// --- The app object ---------------------------------------------------------

/// How many dispatched actions the fixture-mode log keeps (the newest).
pub const DISPATCH_LOG_CAP: usize = 256;

pub(crate) struct State {
    pub(crate) views: Views,
    /// Only filled when `record` is set (apps built by `new_fixture`).
    pub(crate) record: bool,
    pub(crate) dispatched: VecDeque<Action>,
    /// Fixture mode: the `set_input` log, like `dispatched`.
    inputs: VecDeque<ViewInput>,
    demo: DemoView,
    /// Inputs the shell has processed as of `views` (real mode: published by
    /// the actor together with the views; fixture mode: inputs received).
    inputs_applied: u64,
}

pub(crate) struct Shared {
    /// Never held while a listener runs.
    pub(crate) state: Mutex<State>,
    listeners: Mutex<Vec<Arc<dyn AppListener>>>,
    demo_listeners: Mutex<Vec<Arc<dyn DemoListener>>>,
}

enum Job {
    Sections(Vec<ViewSection>),
    Demo(DemoAction),
}

/// Tell every listener, shielding the shell thread from one that throws.
pub(crate) fn notify(shared: &Shared, sections: Vec<ViewSection>) {
    let listeners: Vec<_> = shared.listeners.lock().unwrap().clone();
    for l in listeners {
        let s = sections.clone();
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| l.changed(s))).is_err() {
            eprintln!("cb: listener-panic (ignored)");
        }
    }
}

/// Test seams of `start_real`; `new_real` passes the default.
#[derive(Clone, Copy, Default)]
pub(crate) struct RealOpts {
    /// Withhold the network default node: tests never dial a public node.
    pub offline: bool,
    /// Panic during boot, to exercise the failed state.
    pub fail_boot: bool,
    /// The first boot auto-unlock ends as a prompt the user cancelled.
    pub cancel_boot_unlock: bool,
    /// Toast countdown tick (None = the app's 250 ms).
    pub toast_tick: Option<Duration>,
}

/// Android's gated keychain reads need an Activity the bridge never
/// registers: route them to `PlatformHost::authenticate` instead.
/// The hook this app installed; clearing needs it back (see
/// `graffito_platform::presence`), so a late shutdown of an old app never
/// removes a newer app's hook.
type PresenceToken = graffito_platform::presence::UserPresenceHook;

#[cfg(target_os = "android")]
fn install_presence_hook(host: Arc<dyn PlatformHost>, busy: HostBusy) -> Option<PresenceToken> {
    Some(graffito_platform::keychain::install_user_presence_hook(Arc::new(move |reason: &str| {
        let _busy = busy.enter();
        // A refusal reports "cancelled", as Apple's gate does, so the
        // shell's cancel branches match it (graffito_platform::presence).
        graffito_platform::presence::verdict(host.authenticate(reason.to_string()))
    })))
}

#[cfg(not(target_os = "android"))]
fn install_presence_hook(_host: Arc<dyn PlatformHost>, _busy: HostBusy) -> Option<PresenceToken> {
    None
}

#[cfg(target_os = "android")]
fn clear_presence_hook(token: &PresenceToken) {
    graffito_platform::keychain::clear_user_presence_hook(token);
}

#[cfg(not(target_os = "android"))]
fn clear_presence_hook(_token: &PresenceToken) {}

fn clear_own_presence_hook(slot: &Mutex<Option<PresenceToken>>) {
    if let Some(token) = slot.lock().unwrap().take() {
        clear_presence_hook(&token);
    }
}

/// The app object. `Send + Sync`; state sits behind a mutex that is released
/// before any listener is called.
#[derive(uniffi::Object)]
pub struct GraffitoApp {
    pub(crate) shared: Arc<Shared>,
    /// Feeds the one worker thread, which applies demo actions and fires
    /// listeners in order. It exits when this sender is dropped with the app.
    tx: Mutex<Sender<Job>>,
    /// Real mode: the shell driver. `None` in fixture mode.
    pub(crate) real: Option<graffito_shell::app::driver::Driver>,
    /// Real mode on Android: the presence hook this app installed.
    presence: Mutex<Option<PresenceToken>>,
}

impl Drop for GraffitoApp {
    /// The Android presence hook holds the host; let it go with the app. The
    /// shell thread is signalled (never joined) by the driver's own drop.
    fn drop(&mut self) {
        clear_own_presence_hook(&self.presence);
    }
}

impl GraffitoApp {
    pub(crate) fn start(views: Views, record: bool) -> Arc<Self> {
        Self::start_with(Self::new_shared(views, record), None)
    }

    fn new_shared(views: Views, record: bool) -> Arc<Shared> {
        Arc::new(Shared {
            state: Mutex::new(State {
                views,
                record,
                dispatched: VecDeque::new(),
                inputs: VecDeque::new(),
                demo: DemoView { counter: 0, text_len: 0, detected_format: "empty".into() },
                inputs_applied: 0,
            }),
            listeners: Mutex::new(Vec::new()),
            demo_listeners: Mutex::new(Vec::new()),
        })
    }

    fn start_with(shared: Arc<Shared>, real: Option<graffito_shell::app::driver::Driver>) -> Arc<Self> {
        let (tx, rx) = channel::<Job>();
        let w = Arc::clone(&shared);
        thread::spawn(move || {
            for job in rx {
                match job {
                    Job::Sections(sections) => {
                        let snapshot: Vec<_> = w.listeners.lock().unwrap().clone();
                        for l in snapshot {
                            l.changed(sections.clone());
                        }
                    }
                    Job::Demo(action) => {
                        match action {
                            DemoAction::Increment => w.state.lock().unwrap().demo.counter += 1,
                            DemoAction::SetText { mut text } => {
                                // Parse before taking the lock, then wipe the text.
                                let len = text.chars().count() as u32;
                                let fmt = detect_format(&text);
                                text.zeroize();
                                let mut s = w.state.lock().unwrap();
                                s.demo.text_len = len;
                                s.demo.detected_format = fmt;
                            }
                        }
                        let snapshot: Vec<_> = w.demo_listeners.lock().unwrap().clone();
                        for l in snapshot {
                            l.changed();
                        }
                    }
                }
            }
        });
        Arc::new(Self { shared, tx: Mutex::new(tx), real, presence: Mutex::new(None) })
    }

    /// `new_real` with the test seams (`RealOpts`).
    pub(crate) fn start_real(
        config: AppConfig,
        host: Arc<dyn PlatformHost>,
        test: RealOpts,
    ) -> Result<Arc<Self>, GraffitoError> {
        use graffito_shell::app::boot::BootOptions;
        use graffito_shell::app::driver::{Driver, DriverError, DriverOptions};
        // A name the shell would not parse must not silently become the
        // build default.
        if let Some(name) = &config.network {
            if notes_core::Network::from_str_opt(name).is_none() {
                return Err(GraffitoError::UnknownNetwork { name: name.clone() });
            }
        }
        let busy = HostBusy::default();
        // The getters serve this mirror until the first publish: seed it with
        // the driver's own pre-boot views (Welcome busy), or a client reads
        // Welcome enabled before boot (the RealModeFlowTest.f02 flake).
        let shared = Self::new_shared(graffito_shell::app::driver::pre_boot_views(), false);
        let mirror = Arc::clone(&shared);
        // Runs on the shell thread with no lock held: mirror the published
        // views for the getters, then tell the listeners which sections moved.
        // One throwing listener does not starve the others.
        let on_change: graffito_shell::app::driver::OnChange = Arc::new(move |old, new, applied| {
            {
                // Views and the counter move together under one lock.
                let mut s = mirror.state.lock().unwrap();
                s.views = new.clone();
                s.inputs_applied = applied;
            }
            let sections = diff_sections(old, new);
            if sections.is_empty() {
                return;
            }
            notify(&mirror, sections);
        });
        let failed_shared = Arc::clone(&shared);
        let on_failed: Arc<dyn Fn() + Send + Sync> = Arc::new(move || notify(&failed_shared, vec![ViewSection::Failed]));
        let opts = DriverOptions {
            boot: BootOptions {
                data_dir: Some(config.data_dir.into()),
                network: config.network,
                block_screenshots_default: config.block_screenshots_default,
                can_ask_to_unlock: config.can_ask_to_unlock,
                // Also on a phone without a screen lock.
                asks_before_import: cfg!(target_os = "android"),
                asks_import_questions: config.asks_import_questions,
                new_notebooks: config.new_notebooks,
            },
            fail_boot: test.fail_boot,
            // A test of this crate that names no node has none.
            offline: test.offline || cfg!(test),
            host_busy: busy.clone(),
            toast_tick: test.toast_tick,
            fail_restore_read: false,
            fail_boot_key_check: false,
            cancel_boot_unlock: test.cancel_boot_unlock,
        };
        let driver = Driver::start(Arc::new(FfiHost(host.clone(), busy.clone())), opts, on_change, on_failed)
            .map_err(|e| match e {
                DriverError::AlreadyRunning => GraffitoError::AlreadyRunning,
            })?;
        let token = install_presence_hook(host, busy);
        let app = Self::start_with(shared, Some(driver));
        *app.presence.lock().unwrap() = token;
        Ok(app)
    }

    /// The UI read `section`: a shell write it had not seen is now seen (done
    /// under the views lock, so it cannot overtake an unpublished write).
    fn ack(&self, section: &str, seen: &graffito_shell::Views) {
        if let Some(real) = &self.real {
            real.ack_section(section, seen);
        }
    }

    fn send(&self, job: Job) {
        let _ = self.tx.lock().unwrap().send(job);
    }
}

#[uniffi::export]
impl GraffitoApp {
    /// An app in the default state (the onboarding screen's defaults).
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Self::start(Views::default(), false)
    }

    /// An app serving the named fixture (fixture mode).
    #[uniffi::constructor]
    pub fn new_fixture(name: String) -> Result<Arc<Self>, GraffitoError> {
        let views = graffito_shell::fixture(&name).ok_or(GraffitoError::UnknownFixture { name })?;
        Ok(Self::start(views, true))
    }

    /// A real app: runs the shell's state machine in `config.data_dir`.
    /// Returns at once. Boot, the keychain probe or unlock, and every
    /// network sync run on shell threads after this returns, never on the
    /// caller's: the launch path makes no keychain call. Stop it with
    /// `shutdown()` (or by dropping it): never blocks, so it is safe on the UI
    /// thread; the process slot frees a moment later. Views are the
    /// defaults until the first `changed`. `dispatch` queues and returns;
    /// results arrive through `changed`. Fails with `AlreadyRunning` while
    /// another real app is alive in the process.
    #[uniffi::constructor]
    pub fn new_real(config: AppConfig, host: Arc<dyn PlatformHost>) -> Result<Arc<Self>, GraffitoError> {
        Self::start_real(config, host, RealOpts::default())
    }

    /// Real mode: stop the shell thread. Idempotent, safe from any thread
    /// including the UI thread: it signals and returns, it never waits. The
    /// one-app-per-process slot frees when the shell thread actually exits
    /// (after a handler parked in a host call returns), so a `new_real` made
    /// right after may still get `AlreadyRunning`; retry. Dropping the app
    /// does the same. A no-op in fixture mode.
    pub fn shutdown(&self) {
        if let Some(real) = &self.real {
            real.shutdown();
            clear_own_presence_hook(&self.presence);
        }
    }

    /// The app left the screen (Android `onStop` outside a configuration
    /// change, iOS `didEnterBackground`): the decrypted recovery phrase or key
    /// is wiped before this returns, also while a file dialog is open, and is
    /// not taken into memory again before `entered_foreground`. A key that was
    /// never saved, or that the key store cannot be shown to still have, stays.
    /// An open private key is closed a moment later: Private keys goes back to
    /// Settings, Quantum keys stays without its export. A new phrase, dice, the
    /// quiz, a typed import, a draft and a signed transaction stay. Shows no
    /// prompt. Any thread; returns within half a second, at once as a rule. A
    /// no-op in fixture mode and after `shutdown`.
    pub fn entered_background(&self) {
        if let Some(real) = &self.real {
            real.entered_background();
        }
    }

    /// The app is on the screen again. The next tap that needs the key asks once
    /// and goes on; nothing is asked here, but for an automatic unlock at launch
    /// that was dropped because the app was away: it runs once more. Call it on
    /// every return; until then no tap can unlock. Returns at once. A no-op in
    /// fixture mode and after `shutdown`.
    pub fn entered_foreground(&self) {
        if let Some(real) = &self.real {
            real.entered_foreground();
        }
    }

    /// False once a real app's shell thread has failed or been shut down
    /// (listeners got `ViewSection::Failed` on failure); a dead app drops
    /// `dispatch` and `set_input`, loudly in the log. Always true in
    /// fixture mode.
    pub fn is_alive(&self) -> bool {
        self.real.as_ref().map_or(true, |r| r.is_alive())
    }

    /// The UI changed one of the view fields it owns (text being typed, a
    /// toggle, a selection). Real mode: queued on the same channel as
    /// `dispatch`, so order between the two is kept, and applied before the
    /// next handler; listeners are not told about the field you just wrote.
    /// Fixture mode: recorded (see `inputs`).
    ///
    /// Returns the input's sequence number: 1-based per app instance, in the
    /// order inputs are applied (see `inputs_applied`). `0` in real mode
    /// means nothing was queued (the app is not alive). Fixture mode: the
    /// count of inputs received, and `inputs_applied` equals it at once.
    pub fn set_input(&self, input: ViewInput) -> u64 {
        if let Some(real) = &self.real {
            return real.set_input(input);
        }
        let mut s = self.shared.state.lock().unwrap();
        s.inputs_applied += 1;
        let seq = s.inputs_applied;
        if s.record {
            if s.inputs.len() == DISPATCH_LOG_CAP {
                s.inputs.pop_front();
            }
            s.inputs.push_back(input);
        }
        seq
    }

    /// How many `set_input` calls the shell has processed (applied, or
    /// rejected as an unseen shell write) as of the snapshot the section
    /// getters return. The counter and the views are updated together under
    /// one lock, but this call and a section getter are two reads, so read
    /// this FIRST and then the getters: a publish between them can only make
    /// the views newer than the counter, never older (the conservative
    /// direction, and that publish also sends its own `changed`). Rule for
    /// clients: with `sent` the number the latest `set_input` for a field
    /// returned, a snapshot whose counter is below `sent` predates that input
    /// and its value for the field is ignored; at or above `sent` it is
    /// authoritative and the field adopts the shell's value whenever it
    /// differs from the screen. Starts at 0 for each app instance. Fixture
    /// mode: equals the number of inputs received.
    pub fn inputs_applied(&self) -> u64 {
        self.shared.state.lock().unwrap().inputs_applied
    }

    /// The last `DISPATCH_LOG_CAP` inputs passed to `set_input`, oldest
    /// first (test surface; fixture apps only, like `dispatched`).
    pub fn inputs(&self) -> Vec<ViewInput> {
        self.shared.state.lock().unwrap().inputs.iter().cloned().collect()
    }

    /// Forget every recorded input (wipes secret payloads).
    pub fn clear_inputs(&self) {
        self.shared.state.lock().unwrap().inputs.clear();
    }

    /// Switch to another fixture. The log of dispatched actions is kept (and a
    /// non-recording app stays non-recording).
    /// Listeners hear about exactly the sections whose view differs.
    pub fn load_fixture(&self, name: String) -> Result<(), GraffitoError> {
        if self.real.is_some() {
            return Err(GraffitoError::NotFixtureMode);
        }
        let new = graffito_shell::fixture(&name).ok_or(GraffitoError::UnknownFixture { name })?;
        let changed = {
            let mut s = self.shared.state.lock().unwrap();
            let changed = diff_sections(&s.views, &new);
            s.views = new;
            changed
        };
        if !changed.is_empty() {
            self.send(Job::Sections(changed));
        }
        Ok(())
    }

    /// The current screen.
    pub fn route(&self) -> Route {
        self.shared.state.lock().unwrap().views.ui.screen
    }

    /// The modals currently open (as `ui/app.slint` would draw them).
    pub fn open_modals(&self) -> Vec<Modal> {
        let s = self.shared.state.lock().unwrap();
        graffito_shell::open_modals(&s.views)
    }

    /// Returns at once. Fixture mode: records the action (see `dispatched`)
    /// and applies only pure navigation, i.e. the `Set` assignments of
    /// `back_step` for `Ui(NavBack)`. Everything else is recorded only.
    pub fn dispatch(&self, action: Action) {
        if let Some(real) = &self.real {
            real.dispatch(action);
            return;
        }
        let changed = {
            let mut s = self.shared.state.lock().unwrap();
            let mut changed = Vec::new();
            if matches!(action, Action::Ui(UiAction::NavBack)) {
                let mut next = s.views.clone();
                let patches = match back_step(&next.ui) {
                    BackStep::Set(p) => p,
                    BackStep::Seq(ops) => ops
                        .into_iter()
                        .filter_map(|o| match o {
                            BackOp::Set(p) => Some(p),
                            BackOp::Invoke(_) => None,
                        })
                        .collect(),
                    _ => Vec::new(),
                };
                for p in &patches {
                    p.apply(&mut next.ui);
                }
                changed = diff_sections(&s.views, &next);
                s.views = next;
            }
            if s.record {
                if s.dispatched.len() == DISPATCH_LOG_CAP {
                    s.dispatched.pop_front();
                }
                s.dispatched.push_back(action);
            }
            changed
        };
        if !changed.is_empty() {
            self.send(Job::Sections(changed));
        }
    }

    /// The last `DISPATCH_LOG_CAP` (256) actions passed to `dispatch`, oldest
    /// first (test surface). Only apps built with `new_fixture` record; for
    /// `GraffitoApp::new()` this is always empty, so secret payloads are not
    /// retained. Secret payloads stay wipe-on-drop on the Rust side.
    pub fn dispatched(&self) -> Vec<Action> {
        self.shared.state.lock().unwrap().dispatched.iter().cloned().collect()
    }

    /// Forget every recorded action (drops, and so wipes, their payloads).
    pub fn clear_dispatched(&self) {
        self.shared.state.lock().unwrap().dispatched.clear();
    }

    /// Register a listener. Several are allowed.
    pub fn subscribe(&self, listener: Arc<dyn AppListener>) {
        // Real mode: register and replay ON the shell thread, in channel
        // order, so the replay cannot interleave out of order with a publish
        // (a publish before it is in the replayed views, one after it is
        // notified normally). No lock is held while the listener runs.
        if let Some(real) = &self.real {
            let shared = Arc::clone(&self.shared);
            let l = listener.clone();
            let queued = real.call_on_actor(Box::new(move |views, failed| {
                shared.listeners.lock().unwrap().push(l.clone());
                let mut sections = replay_sections(views);
                if failed {
                    sections.push(ViewSection::Failed);
                }
                if !sections.is_empty()
                    && std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| l.changed(sections))).is_err()
                {
                    eprintln!("cb: listener-panic (ignored)");
                }
            }));
            if queued {
                return;
            }
        }
        self.shared.listeners.lock().unwrap().push(listener.clone());
        // A late subscriber to a dead app still learns it is dead.
        if self.real.as_ref().is_some_and(|r| r.has_failed()) {
            listener.changed(vec![ViewSection::Failed]);
        }
    }

    pub fn ui(&self) -> UiView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.ui.clone();
        self.ack("ui", &st.views);
        v
    }

    pub fn modals(&self) -> ModalsView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.modals.clone();
        self.ack("modals", &st.views);
        v
    }

    pub fn info(&self) -> InfoView {
        self.shared.state.lock().unwrap().views.info.clone()
    }

    pub fn terms(&self) -> TermsView {
        self.shared.state.lock().unwrap().views.terms.clone()
    }

    pub fn settings(&self) -> SettingsView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.settings.clone();
        self.ack("settings", &st.views);
        v
    }

    pub fn backup_words(&self) -> BackupWordsView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.backup_words.clone();
        self.ack("backup_words", &st.views);
        v
    }

    pub fn import_key(&self) -> ImportKeyView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.import_key.clone();
        self.ack("import_key", &st.views);
        v
    }

    pub fn quiz(&self) -> QuizView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.quiz.clone();
        self.ack("quiz", &st.views);
        v
    }

    pub fn home(&self) -> HomeView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.home.clone();
        self.ack("home", &st.views);
        v
    }

    pub fn note(&self) -> NoteView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.note.clone();
        self.ack("note", &st.views);
        v
    }

    pub fn compose(&self) -> ComposeView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.compose.clone();
        self.ack("compose", &st.views);
        v
    }

    pub fn change(&self) -> ChangeView {
        self.shared.state.lock().unwrap().views.change.clone()
    }

    pub fn pay_from(&self) -> PayFromView {
        let st = self.shared.state.lock().unwrap();
        let v = st.views.pay_from.clone();
        self.ack("pay_from", &st.views);
        v
    }

    pub fn sweep(&self) -> SweepView {
        self.shared.state.lock().unwrap().views.sweep.clone()
    }

    pub fn funding_wallet_screen(&self) -> FundingWalletScreenView {
        self.shared.state.lock().unwrap().views.funding_wallet_screen.clone()
    }

    pub fn export_psbt(&self) -> ExportPsbtView {
        self.shared.state.lock().unwrap().views.export_psbt.clone()
    }

    pub fn confirm(&self) -> ConfirmView {
        self.shared.state.lock().unwrap().views.confirm.clone()
    }

    pub fn coins(&self) -> CoinsView {
        self.shared.state.lock().unwrap().views.coins.clone()
    }

    pub fn account_picker(&self) -> AccountPickerView {
        self.shared.state.lock().unwrap().views.account_picker.clone()
    }

    pub fn public_keys(&self) -> PublicKeysView {
        self.shared.state.lock().unwrap().views.public_keys.clone()
    }

    pub fn private_keys(&self) -> PrivateKeysView {
        self.shared.state.lock().unwrap().views.private_keys.clone()
    }

    pub fn quantum_keys(&self) -> QuantumKeysView {
        self.shared.state.lock().unwrap().views.quantum_keys.clone()
    }

    pub fn activity(&self) -> ActivityView {
        self.shared.state.lock().unwrap().views.activity.clone()
    }

    pub fn onboarding(&self) -> OnboardingView {
        self.shared.state.lock().unwrap().views.onboarding.clone()
    }

    pub fn dice(&self) -> DiceView {
        self.shared.state.lock().unwrap().views.dice.clone()
    }

    pub fn entropy_source(&self) -> EntropySourceView {
        self.shared.state.lock().unwrap().views.entropy_source.clone()
    }

    pub fn contacts(&self) -> ContactsView {
        self.shared.state.lock().unwrap().views.contacts.clone()
    }

    pub fn funding_wallets(&self) -> FundingWalletsView {
        self.shared.state.lock().unwrap().views.funding_wallets.clone()
    }

    pub fn import_signed_psbt(&self) -> ImportSignedPsbtView {
        self.shared.state.lock().unwrap().views.import_signed_psbt.clone()
    }

    pub fn notebooks(&self) -> NotebooksView {
        self.shared.state.lock().unwrap().views.notebooks.clone()
    }

    pub fn nbk_list(&self) -> NbkListView {
        self.shared.state.lock().unwrap().views.nbk_list.clone()
    }

    pub fn nbk(&self) -> NbkView {
        self.shared.state.lock().unwrap().views.nbk.clone()
    }

    pub fn nbk_add_bitcoin(&self) -> NbkAddBitcoinView {
        self.shared.state.lock().unwrap().views.nbk_add_bitcoin.clone()
    }

    pub fn nbk_write(&self) -> NbkWriteView {
        self.shared.state.lock().unwrap().views.nbk_write.clone()
    }

    pub fn nbk_review(&self) -> NbkReviewView {
        (*self.shared.state.lock().unwrap().views.nbk_review).clone()
    }

    pub fn nbk_sent(&self) -> NbkSentView {
        self.shared.state.lock().unwrap().views.nbk_sent.clone()
    }

    pub fn nbk_faster(&self) -> NbkFasterView {
        (*self.shared.state.lock().unwrap().views.nbk_faster).clone()
    }

    pub fn nbk_own_card(&self) -> NbkOwnCardView {
        (*self.shared.state.lock().unwrap().views.nbk_own_card).clone()
    }

    pub fn nbk_record_card(&self) -> NbkRecordCardView {
        (*self.shared.state.lock().unwrap().views.nbk_record_card).clone()
    }

    pub fn nbk_card_settings(&self) -> NbkCardSettingsView {
        (*self.shared.state.lock().unwrap().views.nbk_card_settings).clone()
    }

    pub fn nbk_contacts(&self) -> NbkContactsView {
        self.shared.state.lock().unwrap().views.nbk_contacts.clone()
    }

    pub fn nbk_add_contact(&self) -> NbkAddContactView {
        (*self.shared.state.lock().unwrap().views.nbk_add_contact).clone()
    }

    pub fn nbk_contact(&self) -> NbkContactView {
        (*self.shared.state.lock().unwrap().views.nbk_contact).clone()
    }

    pub fn nbk_compare(&self) -> NbkCompareView {
        self.shared.state.lock().unwrap().views.nbk_compare.clone()
    }

    pub fn nbk_note_page(&self) -> NbkNoteView {
        (*self.shared.state.lock().unwrap().views.nbk_note_page).clone()
    }

    pub fn nbk_close(&self) -> NbkCloseView {
        (*self.shared.state.lock().unwrap().views.nbk_close).clone()
    }

    pub fn nbk_step_review(&self) -> NbkStepReviewView {
        (*self.shared.state.lock().unwrap().views.nbk_step_review).clone()
    }

    pub fn nbk_bitcoin(&self) -> NbkBitcoinView {
        self.shared.state.lock().unwrap().views.nbk_bitcoin.clone()
    }

    pub fn nbk_received_sats(&self) -> NbkReceivedSatsView {
        (*self.shared.state.lock().unwrap().views.nbk_received_sats).clone()
    }

    pub fn nbk_phrase(&self) -> NbkPhraseView {
        self.shared.state.lock().unwrap().views.nbk_phrase.clone()
    }

    // --- spike demo ---

    /// Spike: returns at once; applied in order on the worker thread, then
    /// every demo listener is called from that thread.
    pub fn dispatch_demo(&self, action: DemoAction) {
        self.send(Job::Demo(action));
    }

    pub fn subscribe_demo(&self, listener: Arc<dyn DemoListener>) {
        self.shared.demo_listeners.lock().unwrap().push(listener);
    }

    pub fn demo(&self) -> DemoView {
        self.shared.state.lock().unwrap().demo.clone()
    }
}
