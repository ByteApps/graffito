//! Real mode: what the native front end supplies (`PlatformHost`), what it
//! configures (`AppConfig`) and the adapter that lets the shell's state
//! machine call it (`FfiHost`). The app object itself is in `app.rs`; the
//! driver that runs the state machine is `graffito_shell::app::driver`.
//! Surface and rules: `docs/plans/native-ui-contracts.md`, "Real mode".

use graffito_shell::{FileFilters, Host, Secret};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// One entry of a file picker's filter list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FileFilter {
    pub label: String,
    /// Extensions without the dot; empty means any file.
    pub extensions: Vec<String>,
}

/// Start-up configuration of a real (non-fixture) app.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct AppConfig {
    /// The app's private data directory (created when missing). Required:
    /// there is no `$HOME` default on Android.
    pub data_dir: String,
    /// Overrides the saved network (`mainnet`, `testnet4`, `signet`,
    /// `regtest`) when set. Pass `None` so Settings' choice survives restarts;
    /// a first run then starts on mainnet in a release build.
    pub network: Option<String>,
}

/// Services only the native UI layer can provide, implemented in Swift and
/// Kotlin. Methods are called from the shell's own thread (never the UI
/// thread) and block it until they return: a method may wait for a person
/// (a file dialog, a biometric prompt) without freezing the UI, but must not
/// wait for something that itself waits on the shell thread. Views stay
/// readable meanwhile, so the UI thread can serve the prompt.
///
/// Secret material crosses as `Secret` (redacting on both sides), never as a
/// plain `String`. Key storage, data-at-rest protection, iCloud backup and
/// the `cb:` log are NOT here: they stay in Rust.
#[uniffi::export(with_foreign)]
pub trait PlatformHost: Send + Sync {
    /// Current clipboard text, if any. A `Secret` because the paste target
    /// can be the import-key field.
    fn clipboard_text(&self) -> Option<Secret>;
    /// Copy ordinary (public) text. `false` when the OS refused.
    fn set_clipboard_text(&self, text: String) -> bool;
    /// Copy secret material through the concealed, local-only, expiring
    /// clipboard path (`UIPasteboard` local-only + expiry, Android
    /// `EXTRA_IS_SENSITIVE`). `false` when the OS refused.
    fn set_clipboard_secret(&self, text: Secret) -> bool;
    /// Ask the user to pick a file to read; the path, or `None` if cancelled.
    fn pick_file(&self, filters: Vec<FileFilter>) -> Option<String>;
    /// Ask where to save a file named `name`; the path, or `None` if cancelled.
    fn save_file(&self, name: String) -> Option<String>;
    /// Open `url` in the system browser. `false` when it could not be opened.
    fn open_url(&self, url: String) -> bool;
    /// The marketing version of the bundle, if it has one.
    fn app_version(&self) -> Option<String>;
    /// The build number of the bundle, if it has one.
    fn build_number(&self) -> Option<String>;
    /// Columns of the recovery-word grid (3 on desktop, 2 on phones).
    fn word_columns(&self) -> i32;
    /// Ask the user to prove presence (LocalAuthentication, BiometricPrompt).
    /// Declared because the plan requires it; the shell has no call site yet
    /// (it authenticates inside the keychain calls, which prompt on their own
    /// worker thread), so nothing calls this today.
    fn authenticate(&self, reason: String) -> bool;
    /// Hide the window from screenshots, recording and the task switcher
    /// while a secret is on screen (`FLAG_SECURE`, `sharingType = none`).
    /// Called when the UI dispatches `UiAction::SecureScreenChanged`.
    fn set_secure_screen(&self, on: bool);
}

/// The shell's [`Host`] over a foreign [`PlatformHost`]. Data-directory
/// protection, backup exclusion and the iCloud contacts blob are the same
/// toolkit-free Rust the Slint app uses (`graffito_platform::data_protection`)
/// and never reach the foreign side.
pub(crate) struct FfiHost(pub(crate) Arc<dyn PlatformHost>);

impl Host for FfiHost {
    fn clipboard_text(&self) -> Option<String> {
        // The shell wants a String; it is wiped on the Rust side when the
        // handler is done with it.
        self.0.clipboard_text().map(|s| s.as_str().to_owned())
    }
    fn set_clipboard_text(&self, text: &str) -> bool {
        self.0.set_clipboard_text(text.to_owned())
    }
    fn set_clipboard_secret(&self, text: &str) -> bool {
        self.0.set_clipboard_secret(Secret::from(text))
    }
    fn pick_file(&self, filters: FileFilters<'_>) -> Option<PathBuf> {
        let filters = filters
            .iter()
            .map(|(label, exts)| FileFilter {
                label: (*label).to_owned(),
                extensions: exts.iter().map(|e| (*e).to_owned()).collect(),
            })
            .collect();
        self.0.pick_file(filters).map(PathBuf::from)
    }
    fn save_file(&self, name: &str) -> Option<PathBuf> {
        self.0.save_file(name.to_owned()).map(PathBuf::from)
    }
    fn open_url(&self, url: &str) -> bool {
        self.0.open_url(url.to_owned())
    }
    fn app_version(&self) -> Option<String> {
        self.0.app_version()
    }
    fn build_number(&self) -> Option<String> {
        self.0.build_number()
    }
    fn word_columns(&self) -> i32 {
        self.0.word_columns()
    }
    fn icloud_load_blob(&self) -> Option<String> {
        graffito_platform::data_protection::icloud_load_blob()
    }
    fn icloud_save_blob(&self, blob: &str) -> bool {
        graffito_platform::data_protection::icloud_save_blob(blob)
    }
    fn icloud_available(&self) -> bool {
        graffito_platform::data_protection::icloud_available()
    }
    fn install_cb_log_file(&self) {
        // The iOS debug stdout tee belongs to the Slint harness; a native app
        // gets its own logging. Nothing to do.
    }
    fn protect_data_dir(&self, dir: &Path) {
        graffito_platform::data_protection::protect_data_dir(dir)
    }
    fn exclude_from_backup(&self, path: &Path) {
        graffito_platform::data_protection::exclude_from_backup(path)
    }
    fn set_secure_screen(&self, on: bool) {
        self.0.set_secure_screen(on)
    }
}
