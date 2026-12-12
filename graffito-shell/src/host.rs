//! Host services the state machine asks of the platform it runs on.
//!
//! Handlers never call OS code directly: they go through [`Host`], so the
//! same state machine can run under the Slint app (`SlintHost`) and under a
//! native shell driving it through the bridge. Everything here is a request
//! to the OS that a handler cannot do itself (clipboard, file dialogs, the
//! system browser, bundle metadata). Key storage is NOT here: it is the
//! toolkit-free `graffito-platform` crate, called directly.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// What a file picker should offer: `(label, extensions)` pairs. Empty = any.
pub type FileFilters<'a> = &'a [(&'a str, &'a [&'a str])];

/// Services the host platform provides to the state machine.
///
/// `Send + Sync` so a host can be shared with worker threads.
pub trait Host: Send + Sync {
    /// Current clipboard text, if any.
    fn clipboard_text(&self) -> Option<String>;
    /// Copy ordinary text. `false` when the OS refused.
    fn set_clipboard_text(&self, text: &str) -> bool;
    /// Copy secret material through the concealed / local-only / expiring
    /// clipboard path. `false` when the OS refused.
    fn set_clipboard_secret(&self, text: &str) -> bool;
    /// Ask the user to pick a file to read. `None` = cancelled / unsupported.
    fn pick_file(&self, filters: FileFilters<'_>) -> Option<PathBuf>;
    /// Ask the user where to save a file named `name`. `None` = cancelled.
    fn save_file(&self, name: &str) -> Option<PathBuf>;
    /// Open `url` in the system browser. `false` when it could not be opened.
    fn open_url(&self, url: &str) -> bool;
    /// The store-shipped marketing version, if the bundle has one.
    fn app_version(&self) -> Option<String>;
    /// The store-shipped build number, if the bundle has one.
    fn build_number(&self) -> Option<String>;
    /// Columns for the recovery-word grid on this platform.
    fn word_columns(&self) -> i32;
    /// The iCloud key-value blob holding the synced contacts, if any.
    /// Apple platforms only; `None` elsewhere.
    fn icloud_load_blob(&self) -> Option<String>;
    /// Write the iCloud contacts blob. `false` when the store did not take it.
    fn icloud_save_blob(&self, blob: &str) -> bool;
    /// Whether iCloud key-value sync is available on this device.
    fn icloud_available(&self) -> bool;
    /// Mirror `cb:` output to a file the harness can re-read (debug iOS
    /// only; a no-op everywhere else). Called once, before the first `cb:`.
    fn install_cb_log_file(&self);
    /// Apply data-at-rest protection to the app data directory.
    fn protect_data_dir(&self, dir: &Path);
    /// Mark `path` as excluded from device backups (the flag dies with each
    /// temp-then-rename save, so every store write re-applies it).
    fn exclude_from_backup(&self, path: &Path);
    /// Hide (or stop hiding) the window from screenshots, screen recording
    /// and the task-switcher thumbnail while a secret is on screen. The
    /// native bridge routes `UiAction::SecureScreenChanged` here; the Slint
    /// app applies it to its own window and never calls this. Default: no-op.
    fn set_secure_screen(&self, _on: bool) {}
}

/// One call a [`TestHost`] recorded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostCall {
    ClipboardText,
    SetClipboardText(String),
    /// Length only: the secret itself is never recorded.
    SetClipboardSecret(usize),
    PickFile,
    SaveFile(String),
    OpenUrl(String),
    AppVersion,
    BuildNumber,
    WordColumns,
    IcloudLoadBlob,
    IcloudSaveBlob(usize),
    IcloudAvailable,
    InstallCbLogFile,
    ProtectDataDir,
    ExcludeFromBackup,
}

/// A [`Host`] that touches no OS state and records what was asked of it.
/// Clipboard writes succeed and are readable back; pickers cancel.
#[derive(Default)]
pub struct TestHost {
    calls: Mutex<Vec<HostCall>>,
    clipboard: Mutex<Option<String>>,
}

impl TestHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// Everything asked so far, in order.
    pub fn calls(&self) -> Vec<HostCall> {
        self.calls.lock().expect("calls").clone()
    }

    /// Preload the clipboard as if the user had copied `text`.
    pub fn set_clipboard(&self, text: &str) {
        *self.clipboard.lock().expect("clipboard") = Some(text.to_string());
    }

    fn rec(&self, c: HostCall) {
        self.calls.lock().expect("calls").push(c);
    }
}

impl Host for TestHost {
    fn clipboard_text(&self) -> Option<String> {
        self.rec(HostCall::ClipboardText);
        self.clipboard.lock().expect("clipboard").clone()
    }
    fn set_clipboard_text(&self, text: &str) -> bool {
        self.rec(HostCall::SetClipboardText(text.to_string()));
        *self.clipboard.lock().expect("clipboard") = Some(text.to_string());
        true
    }
    fn set_clipboard_secret(&self, text: &str) -> bool {
        self.rec(HostCall::SetClipboardSecret(text.len()));
        true
    }
    fn pick_file(&self, _filters: FileFilters<'_>) -> Option<PathBuf> {
        self.rec(HostCall::PickFile);
        None
    }
    fn save_file(&self, name: &str) -> Option<PathBuf> {
        self.rec(HostCall::SaveFile(name.to_string()));
        None
    }
    fn open_url(&self, url: &str) -> bool {
        self.rec(HostCall::OpenUrl(url.to_string()));
        true
    }
    fn app_version(&self) -> Option<String> {
        self.rec(HostCall::AppVersion);
        None
    }
    fn build_number(&self) -> Option<String> {
        self.rec(HostCall::BuildNumber);
        None
    }
    fn word_columns(&self) -> i32 {
        self.rec(HostCall::WordColumns);
        3
    }
    fn icloud_load_blob(&self) -> Option<String> {
        self.rec(HostCall::IcloudLoadBlob);
        None
    }
    fn icloud_save_blob(&self, blob: &str) -> bool {
        self.rec(HostCall::IcloudSaveBlob(blob.len()));
        false
    }
    fn icloud_available(&self) -> bool {
        self.rec(HostCall::IcloudAvailable);
        false
    }
    fn install_cb_log_file(&self) {
        self.rec(HostCall::InstallCbLogFile);
    }
    fn protect_data_dir(&self, _dir: &Path) {
        self.rec(HostCall::ProtectDataDir);
    }
    fn exclude_from_backup(&self, _path: &Path) {
        self.rec(HostCall::ExcludeFromBackup);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_host_records_and_never_keeps_secrets() {
        let h = TestHost::new();
        assert!(h.set_clipboard_secret("hunter2"));
        assert!(h.set_clipboard_text("hi"));
        assert_eq!(h.clipboard_text().as_deref(), Some("hi"));
        assert_eq!(h.pick_file(&[]), None);
        let calls = h.calls();
        assert_eq!(calls[0], HostCall::SetClipboardSecret(7));
        assert!(!format!("{calls:?}").contains("hunter2"));
    }

    #[test]
    fn host_is_object_safe_send_sync() {
        fn assert_ss<T: Send + Sync + ?Sized>() {}
        assert_ss::<dyn Host>();
    }
}
