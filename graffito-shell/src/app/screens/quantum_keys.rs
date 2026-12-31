//! Screen.quantum-keys — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::person::PersonFor;
use crate::app::*;
use crate::QuantumKeysAction;
use app_core::pgp_import::ImportError;

/// `pq-key-level` (Slint UI string) <-> `passphrase::MlKemLevel` — the
/// UI only ever needs the short "512"/"768"/"1024" form; config.json and
/// every app-core call keep using the real enum.
pub fn pq_level_str(level: app_core::passphrase::MlKemLevel) -> &'static str {
    match level {
        app_core::passphrase::MlKemLevel::MlKem512 => "512",
        app_core::passphrase::MlKemLevel::MlKem768 => "768",
        app_core::passphrase::MlKemLevel::MlKem1024 => "1024",
    }
}

pub fn pq_level_from_str(s: &str) -> Option<app_core::passphrase::MlKemLevel> {
    match s {
        "512" => Some(app_core::passphrase::MlKemLevel::MlKem512),
        "768" => Some(app_core::passphrase::MlKemLevel::MlKem768),
        "1024" => Some(app_core::passphrase::MlKemLevel::MlKem1024),
        _ => None,
    }
}

/// One line naming where an imported ML-KEM key came from, for the
/// post-import confirmation caption. Purely descriptive — never shown
/// again after the screen re-derives (a reload from the Keychain has no
/// OpenPGP framing to re-parse, so this is only set right after a
/// successful `pq-import-submit` this session).
pub fn pq_import_source_label(source: &app_core::pgp_import::ImportSource) -> String {
    match source {
        app_core::pgp_import::ImportSource::OpenPgp { fingerprint, primary_uid } => match primary_uid {
            Some(uid) => format!("OpenPGP key · {uid} · {fingerprint}"),
            None => format!("OpenPGP key · {fingerprint}"),
        },
        app_core::pgp_import::ImportSource::GraffitoNative => "Graffito export".to_string(),
    }
}

/// Post-quantum: the ML-KEM decapsulation secrets to try against any
/// received KEM-only-flagged note a scan recovers (`Store::apply_bundle`'s
/// `mlkem_secrets` param — see its doc comment for the full contract).
/// Covers the scanned notebook's OWN derived keys, all three levels
/// (`pqkeys::receive_secrets`), PLUS `imported` — Phase C2's cached
/// externally-imported secret (another identity's key kept around to read
/// notes addressed to it), when the caller already has it loaded
/// (`ensure_pq_imported_loaded`; never loaded here — this fn never touches
/// the Keychain). `notes_core::pq::unlock_received` tries a candidate
/// against whatever algorithm the ciphertext itself declares, so an
/// imported secret at a different level than the notebook's own derived
/// keys is still tried and simply fails cleanly (ML-KEM implicit
/// rejection) when it doesn't match — no per-secret alg tag needed here.
/// Watch-only and any identity with no BIP-32 master (`pqkeys::
/// receive_keypair` returns `None`) get just the imported secret (or none
/// at all), a strict no-op for the derived half, exactly like
/// `apply_bundle_watch`.
pub(in crate::app) fn mlkem_secrets_for(
    ident: &AppIdentity,
    imported: Option<&app_core::notes_core::pq::MlKemKeypair>,
) -> Vec<app_core::notes_core::pq::MlKemSecret> {
    let mut secrets = app_core::pqkeys::receive_secrets(ident);
    if let Some(kp) = imported {
        secrets.push(kp.secret());
    }
    secrets
}

impl State {
/// Repaint screen 29 (Settings → "Manage quantum keys…") from `st`: the
/// level picker's current selection, the active notebook's derived key at
/// that level (fingerprint only — never re-derives unless the level
/// actually changed, since ML-KEM keygen isn't free), and the imported-key
/// display line (from the session cache, NOT a fresh Keychain read — see
/// `ensure_pq_imported_loaded`). A watch-only identity (no leaf secret)
/// gets a blank fingerprint; the card itself is hidden in that case
/// (`!root.watch-only` in app.slint), so this is just defense in depth.
pub fn update_pq_keys_screen(&mut self) {
    let st = self;
    st.view.quantum_keys.pq_key_level = pq_level_str(st.pq_level).into();
    let fingerprint = st
        .ident
        .as_ref()
        .and_then(|i| app_core::pqkeys::receive_keypair(i, app_core::pqkeys::pq_alg(st.pq_level)))
        .map(|kp| app_core::pqkeys::fingerprint(&kp));
    st.view.quantum_keys.pq_key_fingerprint = fingerprint.unwrap_or_default().into();
    // The screen reads the key when it opens, so "not asked" is a key that was
    // just removed here: nothing is being checked.
    let removed = st.keys.pq_look.saved == PqSaved::NotAsked && st.keys.pq_imported.is_none();
    st.view.quantum_keys.pq_key_state = if removed { QuantumKeyState::None } else { st.quantum_key_state() };
    // Dropped in the background and saved: what is shown of it stays true.
    if st.keys.pq_imported.is_none() && st.keys.pq_look.saved == PqSaved::Yes && !st.view.ui.pq_import_fp.is_empty() {
        return;
    }
    let import_line = st.keys.pq_imported.as_ref().map(|kp| {
        format!(
            "{} · {}",
            app_core::pqkeys::from_pq_alg(kp.alg()).name(),
            app_core::pqkeys::fingerprint(kp)
        )
    });
    // A lost key has no fingerprint, but it is shown: it can be removed here.
    let lost = || (st.keys.pq_look.saved == PqSaved::Lost).then(|| crate::copy::QUANTUM_KEY_LOST_CARD.to_string());
    let import_line = import_line.or_else(lost);
    st.view.ui.pq_import_fp = import_line.unwrap_or_default().into();
    // "My quantum key"'s public armor never needs a warning — show its QR
    // whenever a key is present so it's ready to share/scan immediately,
    // no separate reveal step (unlike the private half below screen 29's
    // export-warning modal).
    let public_qr = st
        .keys.pq_imported
        .as_ref()
        .map(|kp| qr::qr_matrix(&app_core::notes_core::pq::export_public(kp.alg(), kp.ek())));
    st.view.quantum_keys.pq_imported_public_qr = public_qr.unwrap_or_default();
}

/// Generate a fresh "My quantum key" — deliberately NOT seed-derived
/// (`app_core::pqkeys::generate_native_private`, plans/PLAN-graffito-quantum-key.md)
/// — from the level/extra-entropy fields on screen 29, store it into the
/// SAME `pq-imported` Keychain slot the import flow writes, and update
/// in-memory state. Called by [`State::make_quantum_key`], after the question
/// and the prompt a saved key needs.
pub fn do_pq_generate(&mut self) {
    let s = self;
    // Same level as the notebook's derived key — the screen has ONE
    // Parameter level picker for both keys.
    let level = s.pq_level;
    let extra = zeroize::Zeroizing::new(s.view.quantum_keys.pq_gen_extra.as_str().to_string());
    s.view.quantum_keys.pq_import_error = "".into();
    let (kp, armor) = match app_core::pqkeys::generate_native_private(level, extra.as_bytes()) {
        Ok((kp, armor)) => (kp, zeroize::Zeroizing::new(armor)),
        Err(e) => {
            println!("cb: pq-key-generate err={e}");
            s.view.quantum_keys.pq_import_error = e.to_string().into();
            return;
        }
    };
    if s.save_quantum_key("generate", &armor) {
        let fp = app_core::pqkeys::fingerprint(&kp);
        println!("cb: pq-key-generate ok level={} fp={fp}", pq_level_str(level));
        s.view.quantum_keys.pq_gen_extra = "".into();
        s.view.ui.pq_import_source = "Generated on this device".into();
        s.keys.pq_imported = Some(kp);
        s.quantum_key_changed(PqSaved::Yes);
        s.update_pq_keys_screen();
    }
}

/// Import an external "My quantum key" secret (OpenPGP or Graffito-native
/// armor) from screen 29's paste/file text field into the SAME
/// `pq-imported` Keychain slot [`do_pq_generate`] writes. Same calling
/// convention.
pub fn do_pq_import(&mut self) {
    let s = self;
    let text = zeroize::Zeroizing::new(s.view.quantum_keys.pq_import_text.as_str().to_string());
    s.view.quantum_keys.pq_import_error = "".into();
    let imported = match app_core::pgp_import::parse_mlkem_key(&text) {
        Ok(v) => v,
        // Its detail is for a developer and comes from parsing the key text:
        // neither the screen nor the log gets it.
        Err(ImportError::NotPgp | ImportError::ParseFailed(_) | ImportError::WrongAlg(_)) => {
            println!("cb: pq-key-import err=not-a-key");
            s.view.quantum_keys.pq_import_error = crate::copy::QUANTUM_KEY_NOT_A_KEY.into();
            return;
        }
        // The others say what to do about the key.
        Err(e) => {
            println!("cb: pq-key-import err={e}");
            s.view.quantum_keys.pq_import_error = e.to_string().into();
            return;
        }
    };
    let (kp, armor) = match app_core::pqkeys::import_to_native_private(&imported) {
        Ok((kp, armor)) => (kp, zeroize::Zeroizing::new(armor)),
        Err(e) => {
            println!("cb: pq-key-import err={e}");
            s.view.quantum_keys.pq_import_error = e.into();
            return;
        }
    };
    if s.save_quantum_key("import", &armor) {
        let fp = app_core::pqkeys::fingerprint(&kp);
        println!("cb: pq-key-import ok fp={fp}");
        s.view.quantum_keys.pq_import_text = "".into();
        s.view.ui.pq_import_source = pq_import_source_label(&imported.source).into();
        s.keys.pq_imported = Some(kp);
        s.quantum_key_changed(PqSaved::Yes);
        s.update_pq_keys_screen();
    }
}

/// Derive the CURRENTLY-selected picker notebook's hex/WIF leaf key from
/// the reveal that opened the screen, or else the session-cached material (no re-auth) — shared by `private-select`
/// (switching format pills) and `private-pick-notebook` (switching
/// notebooks), so whichever changes last always shows the right value.
pub(in crate::app) fn derive_leaf_value(&self, which: &str) -> Option<zeroize::Zeroizing<String>> {
    let s = self;
    // A revealed single key has neither words nor an account key: it is the leaf.
    let revealed = s.keys.reveal_formats.as_ref().and_then(|f| {
        f.mnemonic.as_ref().or(f.account_xprv.as_ref()).or(f.leaf_wif.as_ref()).cloned()
    });
    let material = revealed.or_else(|| s.seed_for("private-keys").map(SeedCopy::into_text))?;
    let index = s.view.private_keys.reveal_nb_index as u32;
    let f = app_core::keyexport::export_formats(&material, s.network, s.account, index).ok()?;
    match which {
        "hex" => f.leaf_hex.as_ref().map(|z| zeroize::Zeroizing::new(z.as_str().to_string())),
        "wif" => f.leaf_wif.as_ref().map(|z| zeroize::Zeroizing::new(z.as_str().to_string())),
        _ => None,
    }
}

/// Post-quantum: lazily load the externally-imported ML-KEM secret
/// (Settings → Quantum keys → "Import a key") from its Keychain account
/// into `State.pq_imported` — a no-op once already cached this session
/// (mirrors `s.material`'s "avoids re-prompting Touch ID" caching). Call
/// ONLY from a user-initiated point — opening the Quantum keys screen,
/// tapping Unlock on a locked note, or Sign — NEVER from a scan or the boot path
/// (the LAUNCH-PATH rule: the keychain is off limits until the user asks
/// for it). A missing item is not an error — nothing has been imported
/// yet, or it was removed.
pub fn ensure_pq_imported_loaded(&mut self) {
    if self.keys.pq_imported.is_none() {
        let _ = self.take_quantum_key(boot_keys::read_quantum_key(), false);
    }
}
}

impl State {
/// Write a new quantum key: the one way it gets to the key store. `false`: it was
/// not written and the screen says why. Another one is written over only as
/// [`State::may_change_quantum`] allows; refused, nothing has changed.
fn save_quantum_key(&mut self, from: &str, armor: &str) -> bool {
    if !self.may_change_quantum(PersonFor::ReplaceQuantum) {
        return false;
    }
    if let Err(e) = boot_keys::store_quantum_key(armor) {
        println!("cb: pq-key-{from} err={e}");
        self.quantum_key_not_saved();
        self.view.quantum_keys.pq_import_error = match e == keychain::KEY_LOCKED {
            true => crate::copy::QUANTUM_KEY_NOT_SAVED_LOCKED,
            false => crate::copy::QUANTUM_KEY_NOT_SAVED,
        }
        .into();
        return false;
    }
    true
}

/// Generate or Import. A key that is saved, or may be, is replaced after the
/// question (`asked`) and then the prompt; the permission of that prompt stands
/// for both when the tap runs again.
pub(in crate::app) fn make_quantum_key(&mut self, kind: PqReplaceKind, asked: bool) {
    if !asked && !self.person_passed(PersonFor::ReplaceQuantum) && self.quantum_key_may_be_saved() {
        self.pq_pending_replace = Some(kind);
        self.view.ui.pq_show_replace_confirm = true;
        return;
    }
    // Text that is no private key gets its own line, and nobody is asked for it.
    let (usable, again) = match kind {
        PqReplaceKind::Generate => (true, QuantumKeysAction::PqGenerate),
        PqReplaceKind::Import => (
            app_core::pgp_import::parse_mlkem_key(self.view.quantum_keys.pq_import_text.as_str())
                .is_ok_and(|k| k.secret.is_some()),
            QuantumKeysAction::PqImportSubmit,
        ),
    };
    if usable && self.quantum_waits_for_person(PersonFor::ReplaceQuantum, again) {
        return;
    }
    match kind {
        PqReplaceKind::Generate => self.do_pq_generate(),
        PqReplaceKind::Import => self.do_pq_import(),
    }
}

/// A store of a new key failed: the store may hold either key, or none, so the
/// one in memory does not count any more.
fn quantum_key_not_saved(&mut self) {
    self.keys.pq_imported = None;
    self.view.ui.pq_import_source = "".into();
    self.quantum_key_changed(PqSaved::Unknown);
    self.update_pq_keys_screen();
}

/// Whether a new key may take the place of a saved one, readable or not: the
/// user is asked first. "None" is asked for again: it is what the write goes by.
fn quantum_key_may_be_saved(&self) -> bool {
    self.keys.pq_imported.is_some()
        || matches!(self.keys.pq_look.saved, PqSaved::Yes | PqSaved::Unknown | PqSaved::Lost)
        || boot_keys::quantum_key_present() != Ok(false)
}

/// Where a new wallet lands: say that it would use the quantum key of the
/// erased one, until Quantum keys is opened. A scan starts on landing and would
/// wipe the line, so it takes the place of no status and of a scan's progress.
///
/// What the erase itself said on Welcome ends here too. An import does not
/// clear it, and "Syncing" does not replace it while a scan for the same address
/// still runs. By now it is out of date: the new wallet's key was saved over the
/// old one, and the delete of the quantum key was tried again.
pub fn settle_left_quantum_key(&mut self) {
    let ui = &mut self.view.ui;
    if self.ident.is_none() || !matches!(ui.screen, Route::Notebooks | Route::NbkList | Route::Home) {
        return;
    }
    if crate::copy::is_erase_incomplete(&ui.status) {
        ui.status = "".into();
    }
    if self.keys.pq_look.left && (ui.status.is_empty() || crate::copy::is_sync_progress(&ui.status)) {
        ui.status = crate::copy::QUANTUM_KEY_LEFT.into();
    }
}

/// What the Quantum keys screen says when it opens without the key.
pub(in crate::app) fn quantum_key_problem(&self) -> &'static str {
    match self.keys.pq_look.saved {
        _ if self.keys.pq_imported.is_some() => "",
        PqSaved::Lost => crate::copy::QUANTUM_KEY_LOST_REMOVE,
        PqSaved::Yes | PqSaved::Unknown => crate::copy::QUANTUM_KEY_UNREAD_REPLACE,
        PqSaved::No | PqSaved::NotAsked => "",
    }
}

pub fn on_pq_set_level(&mut self, level: String) {
        let Some(level) = pq_level_from_str(level.as_str()) else { return };
        self.pq_level = level;
        self.save_config();
        println!("cb: pq-key level={}", pq_level_str(level));
        self.update_pq_keys_screen();
    }

pub fn on_pq_copy_public(&mut self) {
        let Some(kp) = self.ident.as_ref().and_then(|i| {
            app_core::pqkeys::receive_keypair(i, app_core::pqkeys::pq_alg(self.pq_level))
        }) else {
            return;
        };
        let armor = app_core::pqkeys::export_public_armor(&kp);
        let ok = self.host.set_clipboard_text(&armor);
        println!("cb: pq-key-export public len={}", armor.len());
        show_toast(&mut self.view, if ok { "Copied" } else { "Copy failed" });
    }

pub fn on_pq_save_public(&mut self) {
        let Some(kp) = self.ident.as_ref().and_then(|i| {
            app_core::pqkeys::receive_keypair(i, app_core::pqkeys::pq_alg(self.pq_level))
        }) else {
            return;
        };
        let armor = app_core::pqkeys::export_public_armor(&kp);
        match self.host.save_file("quantum-public-key.asc", armor.as_bytes(), false) {
            Ok(true) => {
                println!("cb: pq-key-export public len={}", armor.len());
                self.view.ui.status = "saved public key".into();
            }
            Ok(false) => {}
            Err(e) => self.view.ui.status = format!("save failed: {e}").into(),
        }
    }

pub fn on_pq_import_paste(&mut self) {
        match self.host.clipboard_text() {
            Some(text) => self.view.quantum_keys.pq_import_text = crate::Secret::from(text.as_str()),
            None => self.view.quantum_keys.pq_import_error = crate::copy::QUANTUM_KEY_CLIPBOARD_EMPTY.into(),
        }
    }

/// The error's text is the host's own: it is neither shown nor logged.
fn quantum_file_unreadable(&mut self) {
        println!("cb: pq-key-import err=file-unreadable");
        self.view.quantum_keys.pq_import_error = crate::copy::QUANTUM_KEY_FILE_UNREADABLE.into();
    }

pub fn on_pq_import_file(&mut self) {
        // A key file may hold the PRIVATE key: it moves as a secret.
        match self.host.pick_file(&[("Key", &["asc", "txt", "pgp", "gpg"])], true) {
            Ok(Some(f)) => match f.into_text() {
                Ok(text) => self.view.quantum_keys.pq_import_text = text.trim().into(),
                Err(_) => self.quantum_file_unreadable(),
            },
            Ok(None) => {}
            Err(_) => self.quantum_file_unreadable(),
        }
    }

pub fn on_pq_generate(&mut self) {
        self.make_quantum_key(PqReplaceKind::Generate, false);
    }

pub fn on_pq_import_submit(&mut self) {
        self.make_quantum_key(PqReplaceKind::Import, false);
    }

/// The front end has asked before it sends this, where it asks at all; the
/// prompt comes after that.
pub fn on_pq_import_remove(&mut self) {
        if self.quantum_waits_for_person(PersonFor::RemoveQuantum, QuantumKeysAction::PqImportRemove)
            || !self.may_change_quantum(PersonFor::RemoveQuantum)
        {
            return;
        }
        let gone = boot_keys::remove_quantum_key();
        // Also when it is still saved: that copy may no longer open, and no new
        // note may be sealed to a key that is only in memory. Sign reads it.
        self.keys.pq_imported = None;
        if !gone {
            let lost = self.keys.pq_look.saved == PqSaved::Lost;
            self.quantum_key_changed(if lost { PqSaved::Lost } else { PqSaved::Yes });
            self.view.quantum_keys.pq_import_error = crate::copy::QUANTUM_KEY_NOT_REMOVED.into();
            println!("cb: pq-key-remove failed");
            return self.update_pq_keys_screen(); // still shown, with its Remove
        }
        // Not "no key": the next note asks.
        self.quantum_key_changed(PqSaved::NotAsked);
        self.view.ui.pq_import_source = "".into();
        self.view.quantum_keys.pq_import_error = "".into();
        println!("cb: pq-key-remove");
        self.update_pq_keys_screen();
    }

pub fn on_pq_imported_copy_public(&mut self) {
        // It leaves memory in the background, with this screen still open.
        self.ensure_pq_imported_loaded();
        self.view.quantum_keys.pq_import_error = self.quantum_key_problem().into();
        let Some(kp) = self.keys.pq_imported.as_ref() else {
            self.update_pq_keys_screen(); // the card, if there is no key at all
            return;
        };
        let armor = app_core::notes_core::pq::export_public(kp.alg(), kp.ek());
        let ok = self.host.set_clipboard_text(&armor);
        println!("cb: pq-key-export public len={}", armor.len());
        show_toast(&mut self.view, if ok { "Copied" } else { "Copy failed" });
    }
}
