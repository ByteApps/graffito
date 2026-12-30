//! Host services the state machine asks of the platform it runs on.
//!
//! Handlers never call OS code directly: they go through [`Host`], so the
//! same state machine can run under the Slint app (`SlintHost`) and under a
//! native shell driving it through the bridge. Everything here is a request
//! to the OS that a handler cannot do itself (clipboard, file dialogs, the
//! system browser, bundle metadata). Key storage is NOT here: it is the
//! toolkit-free `graffito-platform` crate, called directly.

use std::path::Path;
use std::sync::Mutex;
use zeroize::Zeroizing;

/// What a file picker should offer: `(label, extensions)` pairs. Empty = any.
pub type FileFilters<'a> = &'a [(&'a str, &'a [&'a str])];

/// A file the user picked, as content: handlers never see a path the host
/// returned, so nothing but the host ever touches the file system for the
/// user's files and no temp copy of key material is needed.
pub struct PickedFile {
    /// Display name (the file name), for messages only.
    pub name: String,
    /// The bytes, wiped on drop.
    pub data: Zeroizing<Vec<u8>>,
}

impl PickedFile {
    /// The content as UTF-8 text with the error text `read_to_string` gives.
    pub fn into_text(self) -> Result<Zeroizing<String>, String> {
        // Validate in place first: the error path makes no copy, and the
        // success path copies once into a buffer that wipes itself.
        match std::str::from_utf8(&self.data) {
            Ok(s) => Ok(Zeroizing::new(s.to_owned())),
            Err(_) => Err("stream did not contain valid UTF-8".to_string()),
        }
    }
}

/// Services the host platform provides to the state machine.
///
/// `Send + Sync` so a host can be shared with worker threads.
pub trait Host: Send + Sync {
    /// Current clipboard text, if any. Wiped on drop: pasted text may be a
    /// key, so handlers keep only what the view itself must hold.
    fn clipboard_text(&self) -> Option<Zeroizing<String>>;
    /// Copy ordinary text. `false` when the OS refused.
    fn set_clipboard_text(&self, text: &str) -> bool;
    /// Copy secret material through the concealed / local-only / expiring
    /// clipboard path. `false` when the OS refused.
    fn set_clipboard_secret(&self, text: &str) -> bool;
    /// Ask the user to pick a file and return its content. `Ok(None)` =
    /// cancelled / unsupported; `Err(text)` = it could not be read (`text` is
    /// the OS error, shown as "read failed: …"). `secret` marks key material:
    /// a native host moves it as a redacted `Secret`, never a plain buffer.
    fn pick_file(&self, filters: FileFilters<'_>, secret: bool) -> Result<Option<PickedFile>, String>;
    /// Ask the user where to save `data` as `suggested_name` and write it.
    /// `Ok(true)` = saved, `Ok(false)` = cancelled / not saved, `Err(text)` =
    /// the write failed. `secret` as for [`Host::pick_file`].
    fn save_file(&self, suggested_name: &str, data: &[u8], secret: bool) -> Result<bool, String>;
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
    /// The same for a folder, with all in it, and with the error: the caller writes nothing there
    /// without the mark (`nbk-local/` of the new notebooks).
    fn keep_out_of_backup(&self, path: &Path) -> std::io::Result<()>;
    /// Hide (or stop hiding) the window from screenshots, screen recording
    /// and the task-switcher thumbnail while a secret is on screen. The
    /// native bridge routes `UiAction::SecureScreenChanged` here; the Slint
    /// app applies it to its own window and never calls this. Default: no-op.
    fn set_secure_screen(&self, _on: bool) {}
    /// Ask the person to prove presence with the system prompt, without
    /// reading any key. Waits for them: call it on a worker.
    ///
    /// It must return within a bounded time, with `false` when nobody answered:
    /// the shell sets no limit of its own, and until it returns "Ask to unlock"
    /// and every tap that needs the seed are refused. Default: not proven (no
    /// prompt here).
    fn authenticate(&self, _reason: &str) -> bool {
        false
    }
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
    /// `save_file` content length only: key material is never recorded.
    SaveFileLen(usize),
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
/// Clipboard writes succeed and are readable back; pickers cancel unless told
/// otherwise ([`TestHost::next_pick`], [`TestHost::fail_next_pick`]).
#[derive(Default)]
pub struct TestHost {
    calls: Mutex<Vec<HostCall>>,
    clipboard: Mutex<Option<String>>,
    pick_error: Mutex<Option<String>>,
    pick_text: Mutex<Option<Zeroizing<String>>>,
    pick_file: Mutex<Option<Vec<u8>>>,
    during_pick: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    /// `keep_out_of_backup` fails while this is set.
    pub backup_mark_fails: std::sync::atomic::AtomicBool,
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

    /// The next `pick_file` fails with `error` instead of cancelling.
    pub fn fail_next_pick(&self, error: &str) {
        *self.pick_error.lock().expect("pick_error") = Some(error.to_string());
    }

    /// The next `pick_file` gives a file that holds `text`.
    pub fn next_pick(&self, text: &str) {
        *self.pick_text.lock().expect("pick_text") = Some(Zeroizing::new(text.to_string()));
    }

    /// The next `pick_file` gives a file with these bytes.
    pub fn next_pick_bytes(&self, file: &[u8]) {
        *self.pick_file.lock().expect("pick_file") = Some(file.to_vec());
    }

    /// What happens while the next file picker is open: on Android the app leaves the screen.
    pub fn during_next_pick(&self, happens: impl FnOnce() + Send + 'static) {
        *self.during_pick.lock().expect("during_pick") = Some(Box::new(happens));
    }

    fn rec(&self, c: HostCall) {
        self.calls.lock().expect("calls").push(c);
    }
}

impl Host for TestHost {
    fn clipboard_text(&self) -> Option<Zeroizing<String>> {
        self.rec(HostCall::ClipboardText);
        self.clipboard.lock().expect("clipboard").clone().map(Zeroizing::new)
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
    fn pick_file(&self, _filters: FileFilters<'_>, _secret: bool) -> Result<Option<PickedFile>, String> {
        self.rec(HostCall::PickFile);
        let happens = self.during_pick.lock().expect("during_pick").take();
        if let Some(happens) = happens {
            happens();
        }
        if let Some(file) = self.pick_file.lock().expect("pick_file").take() {
            return Ok(Some(PickedFile { name: "picked.graffito-card".into(), data: Zeroizing::new(file) }));
        }
        if let Some(e) = self.pick_error.lock().expect("pick_error").take() {
            return Err(e);
        }
        let text = self.pick_text.lock().expect("pick_text").take();
        Ok(text.map(|t| PickedFile { name: "picked.txt".into(), data: Zeroizing::new(t.as_bytes().to_vec()) }))
    }
    fn save_file(&self, name: &str, data: &[u8], _secret: bool) -> Result<bool, String> {
        self.rec(HostCall::SaveFile(name.to_string()));
        self.rec(HostCall::SaveFileLen(data.len()));
        Ok(false)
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
    fn keep_out_of_backup(&self, _path: &Path) -> std::io::Result<()> {
        self.rec(HostCall::ExcludeFromBackup);
        match self.backup_mark_fails.load(std::sync::atomic::Ordering::SeqCst) {
            true => Err(std::io::Error::other("a test")),
            false => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn into_text_validates_in_place_and_keeps_the_error_message() {
        let ok = PickedFile { name: "k".into(), data: Zeroizing::new(b"abc".to_vec()) };
        assert_eq!(ok.into_text().unwrap().as_str(), "abc");
        let bad = PickedFile { name: "k".into(), data: Zeroizing::new(vec![0x61, 0xff, 0xfe]) };
        assert_eq!(bad.into_text().unwrap_err(), "stream did not contain valid UTF-8");
    }

    use super::*;

    #[test]
    fn test_host_records_and_never_keeps_secrets() {
        let h = TestHost::new();
        assert!(h.set_clipboard_secret("hunter2"));
        assert!(h.set_clipboard_text("hi"));
        assert_eq!(h.clipboard_text().map(|t| t.to_string()).as_deref(), Some("hi"));
        assert!(matches!(h.pick_file(&[], false), Ok(None)));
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
