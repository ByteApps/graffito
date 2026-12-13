//! Screen.import-key — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
pub fn on_import_changed(&mut self, text: String) {
        self.view.import_key.import_notice = "".into();
        let t = text.trim().to_string();
        if t.is_empty() {
            self.view.import_key.import_feedback = "".into();
            self.view.import_key.import_suggestions = "".into();
            self.view.import_key.import_feedback_ok = false;
            self.view.import_key.import_ready = false;
            self.view.import_key.import_feedback_kind = crate::ImportFeedbackKind::Empty;
            return;
        }
        // Word autocomplete for the mnemonic path.
        let last = t.split_whitespace().last().unwrap_or("");
        let sugg = if last.len() >= 2 && last.chars().all(|c| c.is_ascii_alphabetic()) {
            let prefix = last.to_lowercase();
            let matches = bip39::Language::English.words_by_prefix(&prefix);
            if matches.len() > 1 || (matches.len() == 1 && matches[0] != last) {
                format!("… {}", matches.iter().take(6).cloned().collect::<Vec<_>>().join(" · "))
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        self.view.import_key.import_suggestions = sugg.into();
        // A root key (phrase or master xprv) opens account 0 and lands on the
        // notebook list, never an account picker.
        let (fb, ok) = match parse_key_material(&t, self.network) {
            Ok(m) if is_hierarchical(&t, self.network) => {
                (format!("{} OK — opens your notebooks", m.kind()), true)
            }
            Ok(m) => match realize(&m, self.network, 0, 0) {
                Ok(p) => {
                    let a = &p.address;
                    let label = if m.is_watch() {
                        "account xpub OK — watch-only: public notes and balance, no signing"
                    } else {
                        "OK"
                    };
                    let kind_prefix = if m.is_watch() { String::new() } else { format!("{} ", m.kind()) };
                    (format!("{kind_prefix}{label} · {}…{}", &a[..12.min(a.len())], &a[a.len().saturating_sub(6)..]), true)
                }
                Err(e) => (format!("{e}"), false),
            },
            Err(e) => (format!("{e}"), false),
        };
        // Structured twin of the text: the human label comes from the parsed
        // material, the invalid message is the text itself.
        let kind = match parse_key_material(&t, self.network) {
            Ok(m) if ok => crate::ImportFeedbackKind::Valid(import_label(&m, &t)),
            _ => crate::ImportFeedbackKind::Invalid(fb.clone()),
        };
        self.view.import_key.import_ready = ok;
        self.view.import_key.import_feedback_kind = kind;
        self.view.import_key.import_feedback_ok = ok;
        self.view.import_key.import_feedback = fb.into();
    }

/// Show a failure that leaves the import text unchanged (clipboard empty,
/// file unreadable) as `import_notice`.
fn import_invalid(&mut self, msg: String) {
        // The text in the field is unchanged, so what it says about itself
        // (ready, feedback) is too; the failure is the screen's notice line.
        self.view.import_key.import_notice = msg;
    }

pub fn on_import_confirm(&mut self, text: String) {
        // Sal 2026-07-22: a SEED (hierarchical: mnemonic/xprv) no longer
        // branches into the account picker — it activates account 0 directly,
        // auto-creates its first notebook, and lands on the notebook LIST.
        // Single-key imports (WIF/hex) are unchanged: activate() adds their one
        // intrinsic notebook and they land on its home.
        let hierarchical = parse_key_material(text.trim(), self.network).is_ok()
            && is_hierarchical(text.trim(), self.network);
        self.account = 0;
        self.nb_index = 0;
        match self.activate(text.trim(), true) {
            Ok(()) => {
                println!("cb: import ok");
                self.view.import_key.import_text = "".into();
                self.view.import_key.import_ready = false;
                self.view.import_key.import_feedback_kind = crate::ImportFeedbackKind::Empty;
                if hierarchical {
                    self.ensure_first_onboarded_notebook();
                    self.update_notebook_list();
                    self.view.ui.screen = Route::Notebooks;
                    self.refresh_async();
                    self.spending_refresh_async();
                } else {
                    self.view.ui.screen = Route::Home;
                    self.update_home();
                    self.refresh_async();
                }
            }
            Err(e) => {
                println!("cb: import err={e}");
                // Not `import_invalid`: the text itself parsed, so a retry
                // (a keychain hiccup) must stay possible.
                self.view.import_key.import_feedback_ok = false;
                self.view.import_key.import_feedback_kind =
                    crate::ImportFeedbackKind::Invalid(e.to_string());
                self.view.import_key.import_feedback = e.to_string().into();
            }
        }
    }

pub fn on_paste_import(&mut self) {
        match self.host.clipboard_text() {
            Some(text) => {
                self.view.import_key.import_notice = "".into();
                // The view is pushed when this handler returns; the deferred
                // invoke then runs against the pushed text.
                self.view.import_key.import_text = text.as_str().into();
                self.effects.push(crate::Effect::Invoke(
                    crate::ImportKeyAction::ImportChanged(crate::Secret::from(text.as_str())).into(),
                ));
            }
            None => {
                self.import_invalid("clipboard empty".into());
            }
        }
    }

pub fn on_import_file(&mut self) {
        // The file is a key: it moves as a secret.
        let picked = self
            .host
            .pick_file(&[], true)
            .and_then(|f| f.map(|f| f.into_text()).transpose());
        if let Some(read) = picked.transpose() {
            match read {
                Ok(text) => {
                    self.view.import_key.import_notice = "".into();
                    println!("cb: import-file len={}", text.trim().len());
                    self.view.import_key.import_text = text.trim().into();
                    // Deferred like the paste path: `import-changed` is
                    // itself a State-borrowing handler, so invoking it from
                    // inside this one would re-borrow State and panic.
                    let text: String = text.trim().into();
                    self.effects.push(crate::Effect::Invoke(
                        crate::ImportKeyAction::ImportChanged(crate::Secret::from(text.as_str())).into(),
                    ));
                }
                Err(e) => {
                    self.import_invalid(format!("file: {e}"));
                }
            }
        }
    }
}

/// The human label of valid import material ("12-word recovery phrase").
pub fn import_label(m: &app_core::identity::KeyMaterial, _text: &str) -> String {
    use app_core::identity::KeyMaterial as K;
    match m {
        K::Mnemonic(m) => format!("{}-word recovery phrase", m.word_count()),
        K::Xprv(_) => "Private key (xprv)".into(),
        K::Wif(_) => "Private key (WIF)".into(),
        K::Hex(_) => "Private key (hex)".into(),
        K::Xpub(_) => "Account public key (watch-only)".into(),
    }
}
