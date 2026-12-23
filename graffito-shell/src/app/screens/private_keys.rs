//! Screen.private-keys — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
/// "Home" for flows that end at the active notebook — unless the active
/// account has no notebook entry, in which case home would be a trap only
/// reachable by accident: land on the notebook list instead. Since the
/// onboarding unification (Sal 2026-07-21: create/import/restore all
/// ensure notebook 0 and open its home) the unlisted case is rare —
/// e.g. an account whose every notebook was archived — but the guard
/// stays for exactly those.
/// Wipe any revealed key-export material from the UI (nav away / reset /
/// hide) AND drop the cached private-reveal formats (`State.reveal_formats`
/// — the only place a freshly-authenticated secret is held; dropping it
/// zeroizes via `Zeroizing`). Values otherwise live only in these props, so
/// clearing them is the wipe.
pub(in crate::app) fn clear_reveal(&mut self) {
    let s = self;
    s.view.public_keys.reveal_public_rows = Vec::new();
    s.view.ui.reveal_public_hint = "".into();
    s.view.ui.reveal_fingerprint = "".into();
    s.view.private_keys.reveal_has_recovery = false;
    s.view.private_keys.reveal_has_xprv = false;
    s.view.private_keys.reveal_has_hex = false;
    s.view.private_keys.reveal_has_wif = false;
    s.view.ui.reveal_private_format = "".into();
    s.view.private_keys.reveal_private_value = "".into();
    s.view.private_keys.reveal_private_qr = Default::default();
    s.view.private_keys.reveal_words_col1 = "".into();
    s.view.private_keys.reveal_word_list = Default::default();
    s.view.private_keys.reveal_words_col2 = "".into();
    s.view.private_keys.reveal_show_seedqr = false;
    s.view.private_keys.reveal_seedqr_image = Default::default();
    s.view.private_keys.reveal_nb_rows = Vec::new();
    s.view.private_keys.reveal_nb_index = 0;
    s.keys.reveal_formats = None;
}

/// The active account's notebook picker rows for the Private-keys hex/WIF
/// views (archived notebooks excluded — matches the notebook list). `name`
/// falls back to the short address when unnamed (`notebook_display_name`),
/// `addr` is always the short address so an unnamed row isn't just a
/// duplicate string.
pub fn private_nb_rows(&self) -> Vec<crate::NbPickRow> {
    let st = self;
    let Some(ix) = &st.notebooks else { return Vec::new() };
    ix.books(st.account)
        .iter()
        .filter(|m| !m.archived)
        .map(|m| {
            let addr = st
                .nb_addrs
                .iter()
                .find(|(a, ..)| *a == m.index)
                .map(|(_, a, _)| addr_short(a))
                .unwrap_or_default();
            // Named notebooks show their name; unnamed ones read the
            // default "Notebook <index+1>" (not the address again — the
            // addr already sits in its own column).
            let name = if m.name.trim().is_empty() {
                app_core::notebooks::default_name(m.index)
            } else {
                m.name.clone()
            };
            crate::NbPickRow {
                index: m.index as i32,
                name: name.into(),
                addr: addr.into(),
            }
        })
        .collect()
}
}

impl State {
pub fn on_private_select(&mut self, fmt: String) {
        let fmt = fmt.as_str();
        if fmt == "hex" || fmt == "wif" {
            let Some(v) = self.derive_leaf_value(fmt) else { return };
            self.view.private_keys.reveal_show_seedqr = false;
            self.view.private_keys.reveal_private_qr = qr::secret_qr_matrix(&v);
            self.view.private_keys.reveal_private_value = v.as_str().into();
            self.view.ui.reveal_private_format = fmt.into();
            println!("cb: private-select fmt={fmt}");
            return;
        }
        let Some(f) = self.keys.reveal_formats.as_ref() else { return };
        self.view.private_keys.reveal_show_seedqr = false;
        match fmt {
            "recovery" => {
                let Some(words) = f.mnemonic.as_ref().map(|z| zeroize::Zeroizing::new(z.as_str().to_string())) else {
                    return;
                };
                let list: Vec<&str> = words.split_whitespace().collect();
                let half = list.len() / 2;
                let col = |range: std::ops::Range<usize>| -> String {
                    range
                        .map(|i| format!("{:2}. {}", i + 1, list[i]))
                        .collect::<Vec<_>>()
                        .join("\n")
                };
                self.view.private_keys.reveal_words_col1 = col(0..half).into();
                self.view.private_keys.reveal_words_col2 = col(half..list.len()).into();
                set_reveal_word_list(&mut self.view.private_keys, &words);
                if let Ok(m) = bip39::Mnemonic::parse(words.as_str()) {
                    let digits = app_core::seedqr::encode_standard(&m);
                    self.view.private_keys.reveal_seedqr_image = qr::secret_qr_matrix(&digits);
                }
                self.view.private_keys.reveal_private_value = words.as_str().into();
                self.view.private_keys.reveal_private_qr = Default::default();
            }
            "xprv" => {
                let Some(v) = f.account_xprv.as_ref().map(|z| zeroize::Zeroizing::new(z.as_str().to_string())) else {
                    return;
                };
                self.view.private_keys.reveal_private_qr = qr::secret_qr_matrix(&v);
                self.view.private_keys.reveal_private_value = v.as_str().into();
            }
            // hex/wif are handled above (picker-aware, returns early).
            _ => return,
        }
        self.view.ui.reveal_private_format = fmt.into();
        println!("cb: private-select fmt={fmt}");
    }

pub fn on_private_pick_notebook(&mut self, index: i32) {
        self.view.private_keys.reveal_nb_index = index;
        println!("cb: private-pick-notebook index={index}");
        let fmt = self.view.ui.reveal_private_format.to_string();
        if fmt != "hex" && fmt != "wif" {
            return;
        }
        // A failed derive must not leave the previous notebook's key on
        // screen under the new selection: clear the value and its QR.
        let Some(v) = self.derive_leaf_value(&fmt) else {
            self.view.private_keys.reveal_private_value = "".into();
            self.view.private_keys.reveal_private_qr = Default::default();
            return;
        };
        self.view.private_keys.reveal_private_qr = qr::secret_qr_matrix(&v);
        self.view.private_keys.reveal_private_value = v.as_str().into();
    }

pub fn on_copy_secret(&mut self, value: &crate::Secret) {
        let ok = self.host.set_clipboard_secret(value.as_str());
        println!("cb: copy-secret len={}", value.len());
        show_toast(&mut self.view, if ok { "Copied" } else { "Copy failed" });
    }
}

/// The reveal's word cells (WordGrid) from a space-separated phrase.
pub fn set_reveal_word_list(v: &mut crate::PrivateKeysView, phrase: &str) {
    v.reveal_word_list = phrase.split_whitespace().map(String::from).collect();
}
