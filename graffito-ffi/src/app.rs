//! The shell contract over UniFFI: the app object serving fixtures, one
//! snapshot getter per view, the action log and the change listener.
//!
//! FIXTURE MODE ONLY for now: the real app state still lives in the Slint app
//! crate. See `docs/plans/native-ui-contracts.md`.

use graffito_shell::*;
use std::collections::VecDeque;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use zeroize::Zeroize;

/// Failures of the fixture API.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum GraffitoError {
    /// No fixture has this name (see `fixture_names()`).
    UnknownFixture { name: String },
}

impl std::fmt::Display for GraffitoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraffitoError::UnknownFixture { name } => write!(f, "unknown fixture: {name}"),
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
/// the 28 screens, then the modals.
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

struct State {
    views: Views,
    /// Only filled when `record` is set (apps built by `new_fixture`).
    record: bool,
    dispatched: VecDeque<Action>,
    demo: DemoView,
}

struct Shared {
    /// Never held while a listener runs.
    state: Mutex<State>,
    listeners: Mutex<Vec<Arc<dyn AppListener>>>,
    demo_listeners: Mutex<Vec<Arc<dyn DemoListener>>>,
}

enum Job {
    Sections(Vec<ViewSection>),
    Demo(DemoAction),
}

/// The app object. `Send + Sync`; state sits behind a mutex that is released
/// before any listener is called.
#[derive(uniffi::Object)]
pub struct GraffitoApp {
    shared: Arc<Shared>,
    /// Feeds the one worker thread, which applies demo actions and fires
    /// listeners in order. It exits when this sender is dropped with the app.
    tx: Mutex<Sender<Job>>,
}

impl GraffitoApp {
    fn start(views: Views, record: bool) -> Arc<Self> {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                views,
                record,
                dispatched: VecDeque::new(),
                demo: DemoView { counter: 0, text_len: 0, detected_format: "empty".into() },
            }),
            listeners: Mutex::new(Vec::new()),
            demo_listeners: Mutex::new(Vec::new()),
        });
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
        Arc::new(Self { shared, tx: Mutex::new(tx) })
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

    /// Switch to another fixture. The log of dispatched actions is kept (and a
    /// non-recording app stays non-recording).
    /// Listeners hear about exactly the sections whose view differs.
    pub fn load_fixture(&self, name: String) -> Result<(), GraffitoError> {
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
        self.shared.listeners.lock().unwrap().push(listener);
    }

    pub fn ui(&self) -> UiView {
        self.shared.state.lock().unwrap().views.ui.clone()
    }

    pub fn modals(&self) -> ModalsView {
        self.shared.state.lock().unwrap().views.modals.clone()
    }

    pub fn info(&self) -> InfoView {
        self.shared.state.lock().unwrap().views.info.clone()
    }

    pub fn terms(&self) -> TermsView {
        self.shared.state.lock().unwrap().views.terms.clone()
    }

    pub fn settings(&self) -> SettingsView {
        self.shared.state.lock().unwrap().views.settings.clone()
    }

    pub fn backup_words(&self) -> BackupWordsView {
        self.shared.state.lock().unwrap().views.backup_words.clone()
    }

    pub fn import_key(&self) -> ImportKeyView {
        self.shared.state.lock().unwrap().views.import_key.clone()
    }

    pub fn quiz(&self) -> QuizView {
        self.shared.state.lock().unwrap().views.quiz.clone()
    }

    pub fn home(&self) -> HomeView {
        self.shared.state.lock().unwrap().views.home.clone()
    }

    pub fn note(&self) -> NoteView {
        self.shared.state.lock().unwrap().views.note.clone()
    }

    pub fn compose(&self) -> ComposeView {
        self.shared.state.lock().unwrap().views.compose.clone()
    }

    pub fn change(&self) -> ChangeView {
        self.shared.state.lock().unwrap().views.change.clone()
    }

    pub fn pay_from(&self) -> PayFromView {
        self.shared.state.lock().unwrap().views.pay_from.clone()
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
