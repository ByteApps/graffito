//! UniFFI bridge (M0 spike). Small and coarse on purpose: one app object,
//! one `dispatch(Action)`, one change callback, snapshot getters.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use zeroize::Zeroize;

uniffi::setup_scaffolding!();

/// Crate version plus the bridge name.
#[uniffi::export]
pub fn bridge_version() -> String {
    format!("{} graffito-ffi", env!("CARGO_PKG_VERSION"))
}

#[derive(Clone, uniffi::Enum)]
pub enum Action {
    Increment,
    /// May carry secret key material. UniFFI needs a plain `String` at the
    /// boundary; the worker zeroizes it right after parsing.
    SetText { text: String },
}

/// Redacting `Debug`: never prints the text, only its length.
impl std::fmt::Debug for Action {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Action::Increment => f.write_str("Increment"),
            Action::SetText { text } => write!(f, "SetText {{ text: <redacted, {} bytes> }}", text.len()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct DemoView {
    pub counter: u32,
    pub text_len: u32,
    pub detected_format: String,
}

/// Implemented in Swift / Kotlin. Called from a Rust-owned thread.
#[uniffi::export(with_foreign)]
pub trait AppListener: Send + Sync {
    fn changed(&self);
}

#[derive(Default)]
struct State {
    counter: u32,
    text_len: u32,
    detected_format: String,
}

#[derive(uniffi::Object)]
pub struct GraffitoApp {
    state: Arc<Mutex<State>>,
    listeners: Arc<Mutex<Vec<Arc<dyn AppListener>>>>,
    /// Feeds the one worker thread, which applies actions in order. The
    /// worker exits when this sender is dropped with the app.
    tx: Sender<Action>,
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

#[uniffi::export]
impl GraffitoApp {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        let state = Arc::new(Mutex::new(State {
            detected_format: "empty".into(),
            ..State::default()
        }));
        let listeners: Arc<Mutex<Vec<Arc<dyn AppListener>>>> = Arc::new(Mutex::new(Vec::new()));
        let (tx, rx) = channel::<Action>();
        let (w_state, w_listeners) = (Arc::clone(&state), Arc::clone(&listeners));
        thread::spawn(move || {
            // Ends when every sender is dropped (the GraffitoApp is gone).
            for action in rx {
                match action {
                    Action::Increment => w_state.lock().unwrap().counter += 1,
                    Action::SetText { mut text } => {
                        // Parse before taking the lock, then wipe the text.
                        let len = text.chars().count() as u32;
                        let fmt = detect_format(&text);
                        text.zeroize();
                        let mut s = w_state.lock().unwrap();
                        s.text_len = len;
                        s.detected_format = fmt;
                    }
                }
                let snapshot: Vec<_> = w_listeners.lock().unwrap().clone();
                for l in snapshot {
                    l.changed();
                }
            }
        });
        Arc::new(Self { state, listeners, tx })
    }

    /// Returns at once; actions are applied in order on one background
    /// thread, then every listener's `changed()` is called from that thread.
    pub fn dispatch(&self, action: Action) {
        let _ = self.tx.send(action);
    }

    pub fn subscribe(&self, listener: Arc<dyn AppListener>) {
        self.listeners.lock().unwrap().push(listener);
    }

    pub fn demo(&self) -> DemoView {
        let s = self.state.lock().unwrap();
        DemoView {
            counter: s.counter,
            text_len: s.text_len,
            detected_format: s.detected_format.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Sender};
    use std::time::Duration;

    struct Probe(Mutex<Sender<std::thread::ThreadId>>);
    impl AppListener for Probe {
        fn changed(&self) {
            let _ = self.0.lock().unwrap().send(thread::current().id());
        }
    }

    fn wait(app: &GraffitoApp, action: Action) {
        let (tx, rx) = channel();
        app.subscribe(Arc::new(Probe(Mutex::new(tx))));
        app.dispatch(action);
        let tid = rx.recv_timeout(Duration::from_secs(5)).expect("changed not called");
        assert_ne!(tid, thread::current().id(), "callback must come from a Rust thread");
    }

    #[test]
    fn actions_apply_in_order() {
        let app = GraffitoApp::new();
        let (tx, rx) = channel();
        app.subscribe(Arc::new(Probe(Mutex::new(tx))));
        for n in 1..=200usize {
            app.dispatch(Action::SetText { text: "a".repeat(n) });
        }
        app.dispatch(Action::SetText { text: "hello".into() });
        for _ in 0..201 {
            rx.recv_timeout(Duration::from_secs(30)).expect("missing notification");
        }
        let d = app.demo();
        assert_eq!(d.text_len, 5);
        assert_eq!(d.detected_format, "unrecognized");
    }

    #[test]
    fn debug_redacts_text() {
        let a = Action::SetText { text: "secretwords".into() };
        let s = format!("{a:?}");
        assert!(!s.contains("secretwords") && s.contains("11"));
    }

    #[test]
    fn version_names_bridge() {
        assert!(bridge_version().ends_with("graffito-ffi"));
    }

    #[test]
    fn increment_notifies_listener() {
        let app = GraffitoApp::new();
        wait(&app, Action::Increment);
        assert_eq!(app.demo().counter, 1);
    }

    #[test]
    fn mnemonic_is_detected() {
        let app = GraffitoApp::new();
        let words = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
        wait(&app, Action::SetText { text: words.into() });
        let d = app.demo();
        assert_eq!(d.detected_format, "mnemonic");
        assert_eq!(d.text_len, words.len() as u32);
    }

    #[test]
    fn junk_is_unrecognized() {
        let app = GraffitoApp::new();
        wait(&app, Action::SetText { text: "hello".into() });
        assert_eq!(app.demo().detected_format, "unrecognized");
    }
}
