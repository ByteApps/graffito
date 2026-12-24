//! the 15 modal overlays — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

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
        // CHANGE 2 defense-in-depth (see on_act_bump_open).
        if !is_note
            && self.store.as_ref().map(|st| st.txs.iter().any(|t| t.txids.iter().any(|x| x == &ref_id) && t.mixed_inputs)).unwrap_or(false)
        {
            self.view.modals.bump_error = "this sweep mixed notebook + spending coins — it can't be sped up".into();
            return;
        }
        let min_rate = match self.store.as_ref().and_then(|st| tx_rate(st, &ref_id, is_note)) {
            Some((old_rate, _, _)) => old_rate + 1.0,
            None => {
                self.view.modals.bump_error = "transaction no longer pending".into();
                return;
            }
        };
        if new_rate + 1e-9 < min_rate {
            self.view.modals.bump_error = format!("below the {min_rate:.1} sat/vB minimum").into();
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
            let idents: Result<Vec<(u32, app_core::notes_core::bundle::Identity)>, app_core::Error> =
                self.keys.material
                    .as_deref()
                    .ok_or_else(|| app_core::Error::Store("no key material".into()))
                    .and_then(|m| {
                        parse_key_material(m, net)
                            .map_err(|e| app_core::Error::Store(format!("{e}")))
                    })
                    .and_then(|material| {
                        distinct
                            .iter()
                            .map(|a| {
                                let (acct, idx) = if owners_are_indexes {
                                    (active_account, *a)
                                } else {
                                    (*a, 0)
                                };
                                realize(&material, net, acct, idx)
                                    .map_err(|e| app_core::Error::Store(format!("{e}")))
                                    .and_then(|i| {
                                        i.full().map(|f| (*a, f.clone_fields())).ok_or_else(|| {
                                            app_core::Error::Store("watch key can't bump".into())
                                        })
                                    })
                            })
                            .collect()
                    });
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
        self.name_contact(&addr, name.trim(), synced);
        self.save_contacts();
        println!("cb: save-contact addr={addr} name-len={}", name.trim().len());
        self.view.ui.status = "".into();
        self.view.ui.rename_address = "".into();
        self.view.modals.rename_input = "".into();
        self.view.modals.rename_synced = false;
        self.view.modals.rename_pq_input = "".into();
        self.view.ui.rename_pq_display = "".into();
        self.view.modals.rename_pq_error = "".into();
        self.update_home();
    }

pub fn on_contact_pq_file(&mut self) {
        // A contact's PUBLIC key file: plain content.
        match self.host.pick_file(&[("Key", &["asc", "txt", "pgp", "gpg"])], false) {
            Ok(Some(f)) => match f.into_text() {
                Ok(text) => self.view.modals.rename_pq_input = text.trim().into(),
                Err(e) => self.view.modals.rename_pq_error = format!("file: {e}").into(),
            },
            Ok(None) => {}
            Err(e) => self.view.modals.rename_pq_error = format!("file: {e}").into(),
        }
    }

pub fn on_remove_contact(&mut self, addr: String) {
        self.remove_contact(addr.as_str());
        self.save_contacts();
        println!("cb: remove-contact addr={addr}");
        self.view.ui.status = "".into();
        self.view.ui.confirm_remove_address = "".into();
        if self.view.ui.rename_address == addr.as_str() {
            self.view.ui.rename_address = "".into();
        }
        self.update_home();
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

pub fn on_reset_identity(&mut self) {
        println!("cb: reset-identity");
        // The key-lost state is about the saved blob, which this delete
        // removes, so the state ends once the delete has been attempted and
        // reported Ok. An Err would leave the state set, but on Android
        // `delete_secret` returns one only when there is no data directory;
        // it still discards its other errors (a later keystore step).
        if keychain::delete_secret(KEYCHAIN_ACCOUNT).is_ok() {
            self.end_key_lost();
        }
        // Privacy: local stores cache decrypted note text — delete them.
        if let Ok(entries) = std::fs::read_dir(&self.data_dir) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                if (name.starts_with("store-") || name.starts_with("notebooks-"))
                    && name.ends_with(".json")
                {
                    let _ = std::fs::remove_file(e.path());
                }
            }
        }
        self.ident = None;
        self.store = None;
        self.keys.material = None;
        self.wallet_public = None;
        self.refresh_key_protection(); // no key, so nothing to say about one
        self.clear_pending_mnemonic();
        self.only_senders.clear();
        self.unaccepted.clear();
        self.clear_note_secrets();
        self.account = 0;
        self.nb_index = 0;
        self.notebooks = None;
        self.notebooks_fp8 = None;
        self.nb_addrs.clear();
        self.xacct_addrs.clear();
        self.discovery_pending = false;
        self.to_address = None;
        self.to_addresses_extra.clear();
        self.picking_extra = false;
        self.view.ui.picking_extra = false;
        self.icloud_backup = false;
        self.view.ui.icloud_backup = false;
        // The key is gone, so there is nothing to restore and nothing to
        // auto-unlock — leaving either set would show a "Restore saved key"
        // door pointing at an item we just deleted.
        self.auto_unlock = false;
        self.saved_key_present = false;
        self.view.onboarding.saved_key_present = false;
        self.save_config();
        self.view.ui.show_reset_confirm = false;
        self.clear_reveal();
        self.view.ui.status = "".into();
        self.view.import_key.import_text = "".into();
        self.view.import_key.import_suggestions = "".into();
        self.view.import_key.import_suggestion_words = Default::default();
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
        let armor = zeroize::Zeroizing::new(app_core::pqkeys::export_private_armor(&kp));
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
        let armor = zeroize::Zeroizing::new(app_core::pqkeys::export_private_armor(&kp));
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
        let Some(kp) = self.keys.pq_imported.as_ref() else { return };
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
