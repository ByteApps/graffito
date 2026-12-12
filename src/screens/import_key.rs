//! Screen.import-key — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::*;

impl State {
pub(crate) fn on_import_changed(&mut self, text: SharedString) {
        let t = text.trim().to_string();
        if t.is_empty() {
            self.view.import_key.import_feedback = "".into();
            self.view.import_key.import_suggestions = "".into();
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
        let (fb, ok) = match parse_key_material(&t, self.network) {
            Ok(m) if is_hierarchical(&t, self.network) => {
                (format!("{} OK — you'll choose an account next", m.kind()), true)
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
        self.view.import_key.import_feedback_ok = ok;
        self.view.import_key.import_feedback = fb.into();
    }

pub(crate) fn on_import_confirm(&mut self, text: SharedString) {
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
                self.view.import_key.import_feedback_ok = false;
                self.view.import_key.import_feedback = e.to_string().into();
            }
        }
    }

pub(crate) fn on_paste_import(&mut self) {
        match platform::clipboard_text() {
            Some(text) => {
                // The view is pushed when this handler returns; the deferred
                // invoke then runs against the pushed text.
                self.view.import_key.import_text = text.as_str().into();
                self.effects.push(graffito_shell::Effect::Invoke(
                    graffito_shell::ImportKeyAction::ImportChanged(graffito_shell::Secret::from(text.as_str())).into(),
                ));
            }
            None => {
                self.view.import_key.import_feedback_ok = false;
                self.view.import_key.import_feedback = "clipboard empty".into();
            }
        }
    }

pub(crate) fn on_import_file(&mut self) {
        if let Some(path) = platform::pick_file(&[]) {
            match std::fs::read_to_string(&path) {
                Ok(text) => {
                    println!("cb: import-file len={}", text.trim().len());
                    self.view.import_key.import_text = text.trim().into();
                    // Deferred like the paste path: `import-changed` is
                    // itself a State-borrowing handler, so invoking it from
                    // inside this one would re-borrow State and panic.
                    let text: String = text.trim().into();
                    self.effects.push(graffito_shell::Effect::Invoke(
                        graffito_shell::ImportKeyAction::ImportChanged(graffito_shell::Secret::from(text.as_str())).into(),
                    ));
                }
                Err(e) => {
                    self.view.import_key.import_feedback_ok = false;
                    self.view.import_key.import_feedback = format!("file: {e}").into();
                }
            }
        }
    }
}
