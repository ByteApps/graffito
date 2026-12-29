//! Real mode: what the native front end supplies (`PlatformHost`), what it
//! configures (`AppConfig`) and the adapter that lets the shell's state
//! machine call it (`FfiHost`). The app object itself is in `app.rs`; the
//! driver that runs the state machine is `graffito_shell::app::driver`.
//! Surface and rules: `docs/plans/native-ui-contracts.md`, "Real mode".

use graffito_shell::app::driver::HostBusy;
use graffito_shell::{FileFilters, Host, PickedFile, Secret};
use std::path::Path;
use std::sync::Arc;

/// One entry of a file picker's filter list.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FileFilter {
    pub label: String,
    /// Extensions without the dot; empty means any file.
    pub extensions: Vec<String>,
}

/// A file the user picked, as content (no path crosses the bridge).
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct PickedContent {
    /// The file's display name.
    pub name: String,
    pub data: Vec<u8>,
}

/// A key file the user picked: the text is a redacting `Secret`.
#[derive(Debug, Clone, PartialEq, uniffi::Record)]
pub struct PickedSecret {
    pub name: String,
    pub text: Secret,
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
    /// "Block screenshots" when no choice is saved yet: `true` in a release
    /// build, `false` in a debuggable (debug / test) build (Sal,
    /// 2026-12-18). Deliberately NO binding default: every caller states it,
    /// so a forgotten argument fails to compile instead of meaning "off"
    /// (Fable F1).
    pub block_screenshots_default: bool,
    /// Whether `PlatformHost::authenticate` can ask for the fingerprint or the
    /// phone's PIN when the app opens. Only the native Android app passes
    /// `true`, and only on a device that has a screen lock
    /// (`KeyguardManager.isDeviceSecure`): without one the prompt always
    /// fails, and the wallet could not be opened. When `false` (the default)
    /// nothing is asked at launch and `SettingsView::ask_to_unlock` is false.
    /// The value at the start: a screen lock added or removed while the app
    /// runs is told with `UiAction::SetCanAskToUnlock`.
    #[uniffi(default = false)]
    pub can_ask_to_unlock: bool,
    /// Whether the import screen shows `UiView::import_question` and answers it.
    /// Then an import of a published example phrase, or of one with many
    /// repeated words, stops at that question, and so does one over a saved key
    /// (`ImportQuestion::ReplaceKey`, after the first). `false` (the default)
    /// for a screen that does not know the question: it could not answer, so
    /// none is raised and an import goes on as before.
    #[uniffi(default = false)]
    pub asks_import_questions: bool,
    /// Offers the new notebooks (`NbkListView::offered`). `false` (the default) in
    /// every build until they are done; no store build may set it.
    #[uniffi(default = false)]
    pub new_notebooks: bool,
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
    /// Ask the user to pick a file and return its CONTENT (public or binary
    /// material: a PSBT, a descriptor, a contact's public key). `None` =
    /// cancelled. The shell never sees a path.
    fn pick_file(&self, filters: Vec<FileFilter>) -> Option<PickedContent>;
    /// As `pick_file`, for a file that holds key material (key import, a
    /// quantum key file): the text comes back as a redacting `Secret`.
    fn pick_secret_file(&self, filters: Vec<FileFilter>) -> Option<PickedSecret>;
    /// Ask where to save `data` as `suggested_name` and write it. `true` =
    /// saved; `false` = cancelled or failed (the host reports a failure
    /// itself).
    fn save_file(&self, suggested_name: String, data: Vec<u8>) -> bool;
    /// As `save_file`, for key material (a private-key export): the content
    /// is a redacting `Secret`. The host must not leave a temp copy.
    fn save_secret_file(&self, suggested_name: String, data: Secret) -> bool;
    /// Open `url` in the system browser. `false` when it could not be opened.
    fn open_url(&self, url: String) -> bool;
    /// The marketing version of the bundle, if it has one.
    fn app_version(&self) -> Option<String>;
    /// The build number of the bundle, if it has one.
    fn build_number(&self) -> Option<String>;
    /// Columns of the recovery-word grid (3 on desktop, 2 on phones).
    fn word_columns(&self) -> i32;
    /// Ask the user to prove presence (BiometricPrompt, LocalAuthentication).
    /// The shell calls it before "Ask to unlock" is turned off.
    /// It must return within a bounded time, `false` when nobody answered
    /// (the Android app: 60 seconds): the shell sets no limit of its own, and
    /// every tap that needs the seed is refused until it returns.
    /// Android: the keychain's gated reads (restore saved key, reveal) call
    /// this through a hook installed by `new_real`, from a shell worker
    /// thread, instead of the `NativeActivity` path the bridge never has.
    /// Apple: never called (it does not offer "Ask to unlock", and
    /// LocalAuthentication runs inside the keychain call itself).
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
pub(crate) struct FfiHost(pub(crate) Arc<dyn PlatformHost>, pub(crate) HostBusy);

/// The range the Slint host can return (`word_columns` in `src/platform.rs`:
/// 2 on phones, 3 on desktop).
pub(crate) fn clamp_word_columns(raw: i32) -> i32 {
    raw.clamp(2, 3)
}

impl Host for FfiHost {
    fn clipboard_text(&self) -> Option<zeroize::Zeroizing<String>> {
        // One copy out of the redacting `Secret`, into a buffer that wipes
        // itself when the handler drops it.
        self.0.clipboard_text().map(|s| zeroize::Zeroizing::new(s.as_str().to_owned()))
    }
    fn set_clipboard_text(&self, text: &str) -> bool {
        self.0.set_clipboard_text(text.to_owned())
    }
    fn set_clipboard_secret(&self, text: &str) -> bool {
        self.0.set_clipboard_secret(Secret::from(text))
    }
    fn pick_file(&self, filters: FileFilters<'_>, secret: bool) -> Result<Option<PickedFile>, String> {
        let _busy = self.1.enter();
        let filters: Vec<FileFilter> = filters
            .iter()
            .map(|(label, exts)| FileFilter {
                label: (*label).to_owned(),
                extensions: exts.iter().map(|e| (*e).to_owned()).collect(),
            })
            .collect();
        if secret {
            Ok(self.0.pick_secret_file(filters).map(|p| PickedFile {
                name: p.name,
                data: zeroize::Zeroizing::new(p.text.as_str().as_bytes().to_vec()),
            }))
        } else {
            Ok(self.0.pick_file(filters).map(|p| PickedFile { name: p.name, data: zeroize::Zeroizing::new(p.data) }))
        }
    }
    fn save_file(&self, suggested_name: &str, data: &[u8], secret: bool) -> Result<bool, String> {
        let _busy = self.1.enter();
        if secret {
            let text = zeroize::Zeroizing::new(
                String::from_utf8(data.to_vec()).map_err(|_| "key export is not text".to_string())?,
            );
            Ok(self.0.save_secret_file(suggested_name.to_owned(), Secret::from(text.as_str())))
        } else {
            Ok(self.0.save_file(suggested_name.to_owned(), data.to_vec()))
        }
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
        clamp_word_columns(self.0.word_columns())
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
    fn keep_out_of_backup(&self, path: &Path) -> std::io::Result<()> {
        graffito_platform::data_protection::keep_out_of_backup(path)
    }
    fn set_secure_screen(&self, on: bool) {
        self.0.set_secure_screen(on)
    }
    fn authenticate(&self, reason: &str) -> bool {
        let _busy = self.1.enter();
        self.0.authenticate(reason.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_foreign_host_cannot_return_a_column_count_slint_never_does() {
        assert_eq!(clamp_word_columns(0), 2);
        assert_eq!(clamp_word_columns(-1), 2);
        assert_eq!(clamp_word_columns(99), 3);
        assert_eq!(clamp_word_columns(2), 2);
    }
}
