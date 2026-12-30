//! the 15 modal overlays — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

/// The keys of `owners`, each at the account and index that `place` gives;
/// or the line that says why there are none. The parser's error stays here: it
/// can hold a piece of the saved text.
fn owner_keys(
    material: &str,
    net: Network,
    owners: &[u32],
    place: impl Fn(u32) -> (u32, u32),
) -> Result<Vec<(u32, app_core::notes_core::bundle::Identity)>, &'static str> {
    let not_opened = crate::copy::KEY_NOT_OPENED;
    let material = parse_key_material(material, net).map_err(|_| not_opened)?;
    if material.is_watch() {
        return Err(crate::copy::WATCH_ONLY_NO_SPEED_UP);
    }
    // Sized up front: a Vec that grows frees its old buffer with the keys in it.
    let mut keys: Vec<(u32, app_core::notes_core::bundle::Identity)> = Vec::with_capacity(owners.len());
    for owner in owners {
        let (account, index) = place(*owner);
        let key = realize(&material, net, account, index).map_err(|_| not_opened)?;
        keys.push((*owner, key.full().ok_or(not_opened)?.clone_fields()));
    }
    Ok(keys)
}

impl State {
pub fn on_act_bump_rate_changed(&mut self, rate_s: String) {
        let ref_id = self.view.ui.bump_ref.to_string();
        let is_note = self.view.ui.bump_is_note;
        if let Some(wb) =
            self.watch_bump.as_ref().filter(|wb| wb.ref_id == ref_id && wb.is_note == is_note)
        {
            match rate_s.trim().parse::<f64>() {
                Ok(r) if r > 0.0 => self.view.modals.bump_new_fee = new_fee_line(r, wb.vsize, wb.old_fee).into(),
                _ => self.view.modals.bump_new_fee = "".into(),
            }
            return;
        }
        let Some((_, old_fee, vsize)) = self.store.as_ref().and_then(|st| tx_rate(st, &ref_id, is_note))
        else {
            return;
        };
        match rate_s.trim().parse::<f64>() {
            Ok(r) if r > 0.0 => self.view.modals.bump_new_fee = new_fee_line(r, vsize, old_fee).into(),
            _ => self.view.modals.bump_new_fee = "".into(),
        }
    }

/// Why the app's own keys cannot speed up the dialog's transaction at
/// `new_rate`, found without the seed.
pub(in crate::app) fn bump_refusal(&self, new_rate: f64) -> Option<String> {
        let (ref_id, is_note) = (&self.view.ui.bump_ref, self.view.ui.bump_is_note);
        // CHANGE 2 defense-in-depth (see on_act_bump_open).
        if !is_note
            && self.store.as_ref().is_some_and(|st| st.txs.iter().any(|t| t.txids.contains(ref_id) && t.mixed_inputs))
        {
            return Some("this sweep mixed notebook + spending coins — it can't be sped up".into());
        }
        let Some((old_rate, ..)) = self.store.as_ref().and_then(|st| tx_rate(st, ref_id, is_note)) else {
            return Some("transaction no longer pending".into());
        };
        let min_rate = old_rate + 1.0;
        (new_rate + 1e-9 < min_rate).then(|| format!("below the {min_rate:.1} sat/vB minimum"))
    }

pub fn on_act_bump_confirm(&mut self) {
        if self.act_pending_ref.is_some() || self.wallet_tx_busy || self.pending_broadcast.is_some() {
            return;
        }
        let ref_id = self.view.ui.bump_ref.to_string();
        let is_note = self.view.ui.bump_is_note;
        let Ok(new_rate) = self.view.modals.bump_rate.trim().parse::<f64>() else {
            self.view.modals.bump_error = "enter a number".into();
            return;
        };
        let net = self.network;
        if self.base_url().is_none() {
            self.view.modals.bump_error = "no Bitcoin node — set one in Settings".into();
            return;
        }
        if self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false) {
            self.watch_bump_confirm(new_rate);
            return;
        }
        if let Some(why) = self.bump_refusal(new_rate) {
            self.view.modals.bump_error = why.into();
            return;
        }
        let Some(identity) = self.ident.as_ref().and_then(|i| i.full()).map(|i| i.clone_fields()) else {
            self.view.modals.bump_error = "no identity".into();
            return;
        };
        // Multi-key records (wallet sweep/consolidate) carry per-input
        // owners — rev-3 records list notebook INDEXES within the active
        // account (`input_indexes`); legacy records list ACCOUNTS
        // (`input_accounts`, notebook 0 implied). Re-sign each input with
        // its owner's key.
        let (owner_ids, owners_are_indexes): (Vec<u32>, bool) = self
            .store
            .as_ref()
            .and_then(|st| st.txs.iter().find(|t| t.txids.iter().any(|x| x == &ref_id)))
            .map(|t| {
                if !t.input_indexes.is_empty() {
                    (t.input_indexes.clone(), true)
                } else {
                    (t.input_accounts.clone(), false)
                }
            })
            .unwrap_or_default();
        let active_account = self.account;
        // PURE builds only (zero-trace cancel): the store is not touched
        // — no txid append, no fee/raw_hex update, no ledger swap, no
        // save — until the Broadcast tap runs `record_bumped_*` in stage
        // B. Cancel on screen 26 leaves the original pending tx exactly
        // as it was.
        let result: Result<BumpedBuild, app_core::Error> = if is_note {
            app_core::compose::bump_fee_build(
                self.store.as_ref().unwrap(),
                &identity,
                net,
                &ref_id,
                new_rate,
                None, // device default — no override control on the bump dialog
            )
            .map(BumpedBuild::Note)
        } else if !owner_ids.is_empty() {
            let mut distinct = owner_ids.clone();
            distinct.sort_unstable();
            distinct.dedup();
            let seed = self.seed_for("bump-sweep");
            let idents = match seed.as_deref() {
                None => Err(app_core::Error::Store("no key material".into())),
                Some(m) => {
                    let place = |a: u32| if owners_are_indexes { (active_account, a) } else { (a, 0) };
                    match owner_keys(m, net, &distinct, place) {
                        Ok(idents) => Ok(idents),
                        Err(line) => {
                            println!("cb: act-bump ref={ref_id} err=key");
                            self.view.modals.bump_error = line.into();
                            return;
                        }
                    }
                }
            };
            idents.and_then(|idents| {
                app_core::compose::bump_raw_tx_multi_build(
                    self.store.as_ref().unwrap(),
                    &idents,
                    &ref_id,
                    new_rate,
                    None, // device default — no override control on the bump dialog
                )
                .map(BumpedBuild::Tx)
            })
        } else {
            app_core::compose::bump_raw_tx_build(
                self.store.as_ref().unwrap(),
                &identity,
                &ref_id,
                new_rate,
                None, // device default — no override control on the bump dialog
            )
            .map(BumpedBuild::Tx)
        };
        match result {
            Ok(bumped) => {
                let (raw, txid, fee, vsize) = match &bumped {
                    BumpedBuild::Note(c) => {
                        (c.tx.raw_hex.clone(), c.tx.txid_hex.clone(), c.tx.fee, c.tx.vsize)
                    }
                    BumpedBuild::Tx(tx) => {
                        (tx.raw_hex.clone(), tx.txid_hex.clone(), tx.fee, tx.vsize)
                    }
                };
                // NOTHING is recorded or saved here — hand the signed
                // replacement to the universal confirm screen; stage B
                // (`on_confirm_broadcast`) applies `record_bumped_*` +
                // `save_store()` at the Broadcast tap, re-arms
                // `act_pending_ref` right before the POST, and spawns the
                // SAME worker pushing `ActBumpResult`.
                self.view.ui.show_bump_dialog = false;
                let prevouts = self.stored_record_prevouts(&ref_id, is_note);
                let expected_change = self.stored_record_expected_change(&ref_id, is_note);
                let (self_spks, spending_spks) = self.confirm_self_spks();
                let ctx = app_core::confirm::ConfirmCtx {
                    network: app_core::derive::btc_network(net),
                    prevouts,
                    self_spks,
                    spending_spks,
                    expected_change,
                    recipient: None,
                    recipient_name: None,
                    recipients: Vec::new(),
                    note_preview: None,
                    tip_height: self.confirm_tip_height(),
                };
                let pending = PendingBroadcast {
                    kind: "bump",
                    raw_hex: raw,
                    txid,
                    vsize,
                    context: format!("Speed-up · {}", net.as_str()),
                    return_screen: Route::Activity, // overwritten by show_confirm
                    payload: PendingPayload::Bump { ref_id: ref_id.clone(), fee, new_rate, bumped },
                };
                self.show_confirm(pending, ctx);
            }
            Err(e) => {
                println!("cb: act-bump ref={ref_id} err={e}");
                self.view.modals.bump_error = format!("{e}").into();
            }
        }
    }

pub fn on_save_rename(&mut self, name: String) {
        let addr = self.view.ui.rename_address.to_string();
        let synced = self.view.modals.rename_synced;
        let added = self.add_managed_contact(&addr);
        if added.is_ok() {
            self.name_contact(&addr, name.trim(), synced);
            self.save_contacts();
        }
        println!("cb: save-contact addr={addr} name-len={}", name.trim().len());
        self.view.ui.status = added.err().unwrap_or_default().into();
        self.view.ui.rename_address = "".into();
        self.view.modals.rename_input = "".into();
        self.view.modals.rename_synced = false;
        self.view.modals.rename_pq_input = "".into();
        self.view.ui.rename_pq_display = "".into();
        self.view.modals.rename_pq_error = "".into();
        self.update_home();
        self.refresh_managed_contacts();
    }

pub fn on_contact_pq_file(&mut self) {
        // A contact's PUBLIC key file: plain content.
        match self.host.pick_file(&[("Key", &["asc", "txt", "pgp", "gpg"])], false) {
            Ok(Some(f)) => match f.into_text() {
                Ok(text) => self.view.modals.rename_pq_input = text.trim().into(),
                Err(_) => self.contact_pq_file_unread(),
            },
            Ok(None) => {}
            Err(_) => self.contact_pq_file_unread(),
        }
    }

/// The error's own text can name the file: a fixed token in the log.
fn contact_pq_file_unread(&mut self) {
        println!("cb: contact-pq-file err=unread");
        self.view.modals.rename_pq_error = crate::copy::QUANTUM_KEY_FILE_UNREADABLE.into();
    }

pub fn on_remove_contact(&mut self, addr: String) {
        self.remove_contact(addr.as_str());
        self.pq_recipient_cache = None; // the key went with the contact
        self.save_contacts();
        println!("cb: remove-contact addr={addr}");
        self.view.ui.status = "".into();
        self.view.ui.confirm_remove_address = "".into();
        if self.view.ui.rename_address == addr.as_str() {
            self.view.ui.rename_address = "".into();
        }
        self.update_home();
        self.refresh_managed_contacts();
    }

pub fn on_fund_rename_save(&mut self, text: String) {
        let id = self.view.ui.fund_rename_id.to_string();
        let name = text.trim();
        if !name.is_empty() {
            if let Some(fw) = self.funding_wallets.iter_mut().find(|fw| fw.id == id) {
                fw.label = name.to_string();
            }
            self.save_funding_wallets();
        }
        self.view.ui.fund_rename_id = "".into();
        self.refresh_funding_list();
    }

/// Nothing is deleted before [`State::may_erase`] says so. With Google's backup a
/// worker looks at the saved key first ([`State::look_before_erase`]).
pub fn on_reset_identity(&mut self) {
        if self.erase_is_waiting() || !self.may_erase() {
            return;
        }
        println!("cb: reset-identity");
        if !self.look_before_erase() {
            self.erase_wallet(false);
        }
    }

/// The erase itself, after its question and its prompt. `opened`: the saved key opened a
/// moment ago and is the one the backup is for; only then its copy there goes too.
pub(in crate::app) fn erase_wallet(&mut self, opened: bool) {
        let left = self.erase_leaves_copy(opened);
        if !self.give_up_backup_key(opened) {
            self.view.ui.show_reset_confirm = false;
            self.view.ui.status = crate::copy::ERASE_NOT_STARTED.into();
            return;
        }
        let seed_gone = boot_keys::delete_saved_seed();
        // Imported or made here, it is the old wallet's: the next one starts
        // with none.
        let quantum_gone = boot_keys::remove_quantum_key();
        // The key-lost state is about the saved blob, so it ends with it.
        if seed_gone {
            self.end_key_lost();
        }
        // Privacy: local stores cache decrypted note text — delete them, also one that was
        // not finished (`.tmp`).
        let notes_gone = delete_note_files(&self.data_dir);
        let notebooks_gone = self.erase_notebooks();
        self.forget_wallet();
        self.note_local_key(!seed_gone);
        self.keys.pq_look.left = !quantum_gone;
        self.refresh_key_protection(); // no key, so nothing to say about one
        self.icloud_backup = false;
        self.auto_unlock = false;
        // With the key gone, the "Restore saved key" door would point at an item
        // we just deleted. With the key still there, the door and the question
        // before a create stay (a lost key has its card instead of the door).
        let door = !seed_gone && !self.view.onboarding.key_lost;
        self.saved_key_present = door;
        self.view.onboarding.saved_key_present = door;
        self.save_config();
        self.view.ui.status = crate::copy::ErasedLeft {
            seed: !seed_gone,
            quantum: !quantum_gone,
            backup: left,
            notes: !notes_gone,
            notebooks: !notebooks_gone,
        }
        .said();
        self.view.ui.screen = Route::Onboarding;
    }

pub fn on_oversize_bump(&mut self) {
        if let Some(store) = &mut self.store {
            store.chunk_size = DEFAULT_CHUNK;
        }
        self.save_store();
        println!("cb: set-chunk-size {DEFAULT_CHUNK} ok (oversize-bump)");
        self.view.settings.chunk_text = DEFAULT_CHUNK.to_string().into();
        self.view.settings.chunk_custom = false;
        self.view.ui.show_oversize_modal = false;
        self.refresh_compose();
    }

pub fn on_pq_copy_private(&mut self) {
        let Some(kp) = self.ident.as_ref().and_then(|i| {
            app_core::pqkeys::receive_keypair(i, app_core::pqkeys::pq_alg(self.pq_level))
        }) else {
            return;
        };
        let armor = app_core::pqkeys::export_private_armor(&kp);
        let ok = self.host.set_clipboard_secret(&armor);
        println!("cb: pq-key-export private len={}", armor.len());
        self.view.ui.pq_show_backup_confirm = false;
        show_toast(&mut self.view, if ok { "Copied" } else { "Copy failed" });
    }

pub fn on_pq_save_private(&mut self) {
        let Some(kp) = self.ident.as_ref().and_then(|i| {
            app_core::pqkeys::receive_keypair(i, app_core::pqkeys::pq_alg(self.pq_level))
        }) else {
            return;
        };
        let armor = app_core::pqkeys::export_private_armor(&kp);
        self.view.ui.pq_show_backup_confirm = false;
        match self.host.save_file("quantum-private-key.asc", armor.as_bytes(), true) {
            Ok(true) => {
                println!("cb: pq-key-export private len={}", armor.len());
                self.view.ui.status = "saved private key".into();
            }
            Ok(false) => {}
            Err(e) => self.view.ui.status = format!("save failed: {e}").into(),
        }
    }

pub fn on_pq_replace_cancel(&mut self) {
        self.pq_pending_replace = None;
        self.view.ui.pq_show_replace_confirm = false;
    }

pub fn on_pq_imported_reveal_private(&mut self) {
        // It leaves memory in the background, with this screen still open.
        self.ensure_pq_imported_loaded();
        self.update_pq_keys_screen();
        let Some(kp) = self.keys.pq_imported.as_ref() else {
            self.view.quantum_keys.pq_import_error = self.quantum_key_problem().into();
            return;
        };
        let armor = app_core::pqkeys::export_private_armor(kp);
        self.view.modals.pq_imported_private_qr = qr::secret_qr_matrix(&armor);
        self.view.modals.pq_imported_private_value = armor.into();
        println!("cb: pq-key-export private-reveal");
    }

pub fn on_pq_imported_copy_private(&mut self) {
        let armor = zeroize::Zeroizing::new(self.view.modals.pq_imported_private_value.as_str().to_string());
        if armor.is_empty() {
            return;
        }
        let ok = self.host.set_clipboard_secret(&armor);
        println!("cb: pq-key-export private len={}", armor.len());
        show_toast(&mut self.view, if ok { "Copied" } else { "Copy failed" });
    }

pub fn on_nb_rename_save(&mut self, name: String) {
        if self.rename_new_notebook(&name) {
            return;
        }
        let sel = self.view.ui.nb_rename_index;
        if sel < 0 {
            return;
        }
        self.view.ui.nb_rename_index = -1;
        self.view.modals.nb_rename_input = "".into();
        let index = sel as u32;
        let account = self.account;
        if let Some(ix) = self.notebooks.as_mut() {
            ix.rename(account, index, name.as_str());
            self.save_notebooks();
            println!("cb: rename-notebook index={index}");
        }
        self.update_notebook_list();
        if self.ident.as_ref().map(|i| i.index) == Some(index) {
            self.view.home.notebook_title = self.notebook_display_name(index).into();
        }
    }
}

/// The files `store-*` and `notebooks-*`. `false`: one is left, or the folder could not be read.
fn delete_note_files(dir: &std::path::Path) -> bool {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            println!("cb: note files err={:?}", e.kind());
            return e.kind() == std::io::ErrorKind::NotFound;
        }
    };
    let mut gone = true;
    for entry in entries {
        let deleted = entry.and_then(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("store-") || name.starts_with("notebooks-") { std::fs::remove_file(e.path()) } else { Ok(()) }
        });
        if let Err(e) = deleted {
            if e.kind() != std::io::ErrorKind::NotFound {
                println!("cb: note file err={:?}", e.kind());
                gone = false;
            }
        }
    }
    gone
}
