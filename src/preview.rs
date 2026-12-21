//! Design-preview harness glue (dev-only): loads a named fixture from
//! `graffito-shell` and pushes it through the shell adapter.
//!
//! The fixture content itself (invented regtest data, deterministic: no
//! clock, randomness, network, keychain or store) lives in
//! `graffito_shell::fixture`. Only what depends on the running build is
//! applied here: the live environment fields (safe area, platform flags),
//! the About version line and the phone word-grid column count.

use crate::*;
use graffito_shell::Host as _;

/// Load fixture `name` into `w`. `false` when no such fixture exists.
pub(crate) fn apply_fixture(w: &AppWindow, name: &str) -> bool {
    let Some(mut v) = graffito_shell::fixture(name) else {
        return false;
    };
    let mut before = shell_sync::pull_all(w);
    // The window's own environment is not fixture content.
    v.ui.safe_top = before.ui.safe_top;
    v.ui.safe_bottom = before.ui.safe_bottom;
    v.ui.apple_platform = before.ui.apple_platform;
    v.ui.desktop_platform = before.ui.desktop_platform;
    v.ui.biometric_name = before.ui.biometric_name.clone();
    v.ui.icloud_enabled = before.ui.icloud_enabled;
    // Build-dependent text: the real version line, the real column count.
    if v.info.info_title == "About" {
        v.info.info_body = about_body(&crate::platform::SlintHost);
    }
    if platform::SlintHost.word_columns() != 3 {
        let phrase = v.ui.backup_word_list.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ");
        set_backup_words(&platform::SlintHost, &mut v, &phrase);
    }
    shell_sync::push(w, &mut before, &v);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shell fixture carries its own copy of the terms text; it must stay
    /// the app's.
    #[test]
    fn fixture_terms_text_is_the_apps() {
        let v = graffito_shell::fixture("terms").unwrap();
        assert_eq!(v.terms.disclaimer_body, DISCLAIMER);
        assert_eq!(graffito_shell::fixture::DISCLAIMER, DISCLAIMER);
    }

    /// The About fixture is the app's About text up to the version line.
    #[test]
    fn fixture_about_text_is_the_apps() {
        let real = about_body(&platform::SlintHost);
        let fixture = graffito_shell::fixture::ABOUT_BODY;
        let strip = |s: &str| s.lines().filter(|l| !l.starts_with("Version ")).collect::<Vec<_>>().join("\n");
        assert_eq!(strip(fixture), strip(&real));
        assert!(fixture.starts_with(ABOUT_INTRO) && fixture.ends_with(ABOUT_FOOTER));
    }

    /// The desktop word grid in the fixture is the app's formatter output.
    #[test]
    fn fixture_word_grid_is_the_apps() {
        let v = graffito_shell::fixture("backup-words").unwrap();
        let phrase = v.ui.backup_word_list.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" ");
        assert_eq!(v.ui.backup_words.as_str(), crate::screens::word_grid_cols(&phrase, 3).as_str());
    }
}
