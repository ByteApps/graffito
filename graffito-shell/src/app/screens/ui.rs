//! the Ui global — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

/// Show the transient "Copied" toast. Bumps toast-nonce so a repeat copy
/// while a toast is still on screen extends the ~1.5s auto-dismiss window
/// (the countdown reset lives in app.slint's `changed toast-nonce` handler).
pub fn show_toast(v: &mut crate::Views, text: &str) {
    v.ui.toast_text = text.into();
    v.ui.toast_nonce = v.ui.toast_nonce + 1;
    v.ui.toast_open = true;
}

impl State {
pub fn on_dice_roll(&mut self, face: i32) {
        if (1..=6).contains(&face) {
            self.keys.dice_rolls.push(char::from_digit(face as u32, 10).expect("1..=6 is a digit"));
            self.update_dice_ui();
        }
    }

pub fn on_dice_clear(&mut self) {
        // Slint's Discard closes the confirmation before calling this; a
        // native front end sends only this action, so close it here too.
        self.view.ui.show_dice_clear_confirm = false;
        self.keys.dice_rolls = Zeroizing::new(String::new());
        println!("cb: dice-clear");
        self.update_dice_ui();
    }

pub fn on_set_icloud_backup(&mut self, enabled: bool) {
        if self.set_google_backup(enabled) {
            return;
        }
        self.icloud_backup = enabled;
        println!("cb: set-icloud-backup {enabled}");
        let Some(material) = self.seed_or_say_unlock("icloud-backup") else {
            // Nothing was stored, so an open wallet's switch goes back. With no
            // wallet yet (Import), it is only the choice for the next save.
            if self.ident.is_some() {
                self.icloud_backup = !enabled;
                self.view.ui.icloud_backup = !enabled;
            }
            return;
        };
        match self.store_seed(&material) {
            Ok(()) => {
                self.note_seed_stored();
                // Re-stored under a new sync mode — still a saved key.
                self.saved_key_present = true;
                self.view.onboarding.saved_key_present = true;
                self.view.ui.status = if enabled { "iCloud backup on" } else { "iCloud backup off" }.into();
            }
            Err(e) => {
                self.view.ui.status = e.icloud_line().into();
                self.icloud_backup = !enabled;
                self.view.ui.icloud_backup = !enabled;
            }
        }
        self.refresh_key_protection(); // Settings is open, and a failed store can change it too
    }

pub fn on_paste_compose(&mut self) {
        if let Some(text) = self.host.clipboard_text() {
            let combined = format!("{}{}", self.view.compose.compose_text, text.as_str());
            // Pushed when this handler returns; the deferred invoke runs after.
            self.view.compose.compose_text = combined;
            self.effects.push(crate::Effect::Invoke(crate::UiAction::ComposeChanged.into()));
        }
    }

pub fn on_refresh(&mut self) {
        self.refresh_async();
    }

/// The UI-thread half of [`show_notebook_picker`]'s worker — one finished
/// used/new probe. (account, screen, pick mode) guards staleness (switching
/// account or screen drops it; rows are matched by index, so a page change
/// can only miss rows no longer listed); moved verbatim out of
/// `on_apply_pending_picker_probe` (U5), just applied to one already-owned
/// result instead of a freshly-drained `Vec`.
pub fn apply_picker_probe_result(&mut self, r: PickerProbeResult) {
    let s = self;
    if s.account != r.account
        || s.view.ui.screen != Route::AccountPicker
        || s.view.account_picker.account_pick_mode != r.mode
    {
        println!("cb: picker-probe stale-drop");
        return;
    }
    for row in s.view.account_picker.accounts.iter_mut() {
        if let Some((_, pill, bal)) = r.rows.iter().find(|(idx, ..)| *idx == row.index as u32) {
            row.pill = (*pill).into();
            row.balance = bal.clone().into();
        }
    }
}

/// The UI-thread half of [`refresh_node_health`] — one finished Bitcoin
/// Core preflight check. Moved out of `on_apply_pending_node_health` (U5)
/// — same body, applied to one already-owned result.
pub fn apply_node_health_result(&mut self, r: NodeHealthResult) {
    let s = self;
    if s.network != r.network || s.base_url().as_deref() != Some(r.base.as_str()) {
        println!("cb: node-health stale-drop");
        return;
    }
    s.view.settings.node_health_text = r.text.to_string();
    s.view.settings.node_health_caveat = r.caveat.to_string();
    s.view.ui.node_health_warn = r.warn;
}

/// The UI-thread half of the deferred auto-unlock — mirrors
/// `apply_restore_result`'s error handling, but with the result already in
/// hand. Moved out of `on_apply_pending_unlock` (U5) — same body, applied
/// to the worker's result directly (no `Mutex<Option<..>>` wrapper needed
/// now that [`post`] only ever schedules a job when there IS a result).
pub fn apply_unlock_result(&mut self, r: Result<Option<Zeroizing<String>>, String>) {
    let s = self;
    // The boot unlock answered: from here the branches below say whether a
    // saved wallet is there (`create_replaces_saved` reads them).
    s.boot_check_pending = false;
    // A create refused meanwhile said "still checking"; the check is done,
    // whatever the branches (or a panic) do. A branch with a status of its
    // own sets it below.
    s.clear_status_if(crate::copy::BOOT_CHECK_PENDING_STATUS);
    // Its wallet was reset, or another one opened: the check is over, and what
    // it found says nothing about the saved key any more.
    if s.unlock_is_late() {
        return;
    }
    // `Ok(None)`: the check proved there is no saved wallet, before any
    // branch ran.
    let proved_none = matches!(r, Ok(None));
    // `boot_check_pending` is already false, so Welcome stops being busy
    // whatever the branches do.
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.apply_unlock_outcome(r)));
    if let Err(payload) = outcome {
        if proved_none {
            // Nothing to fail closed on: no wallet to replace, so the
            // guard stays open (what the branch would have set).
            s.saved_key_present = false;
            std::panic::resume_unwind(payload);
        }
        // The branch may have panicked before it set the saved-wallet flags
        // (a `println!` precedes them on the cancelled, error and key-lost
        // branches), so they cannot say whether a create would replace a
        // wallet. Fail closed, like a boot check that panics (#152), through
        // the State-only flag `create_replaces_saved` reads: a later create
        // asks first. The view's `saved_key_present` is NOT set, so no
        // "Continue with saved key" door appears for a wallet nobody saw.
        s.saved_key_present = true;
        std::panic::resume_unwind(payload);
    }
}

/// The branches of [`State::apply_unlock_result`], split out so it can fail
/// closed when one panics.
fn apply_unlock_outcome(&mut self, r: Result<Option<Zeroizing<String>>, String>) {
    let s = self;
    #[cfg(test)]
    if crate::app::PANIC_NEXT_UNLOCK_OUTCOME.with(|p| p.replace(false)) {
        panic!("unlock outcome test seam");
    }
    match r {
        // Boot path, not onboarding: never create a notebook here. A key was
        // read, so a saved wallet exists even if activating it fails.
        Ok(Some(m)) => {
            s.saved_key_present = true;
            s.activate_restored(m, false)
        }
        Ok(None) => {
            println!("cb: unlock none");
            s.saved_key_present = false;
            s.view.onboarding.saved_key_present = false;
            s.note_local_key(false);
        }
        // Both failure branches REVEAL the door. The auto-unlock branch
        // never runs the `identity_exists` probe (it went straight for the
        // key), so `saved_key_present` is still false here — and the status
        // line would say that the key is still saved with no door to it on
        // the screen. We know an item exists: that is why we tried to unlock
        // it. (Until 2026-07-26 the separate "Restore from iCloud" door
        // accidentally covered this, but only for a SYNCED key.)
        // The saved blob is still on disk but the phone's key store no longer
        // has the key that opens it (positively established: `getKey`
        // returned null, or the key was permanently invalidated; anything
        // ambiguous arrives as a generic error instead). Retrying cannot
        // help, so the "Continue with saved key" door is HIDDEN and the
        // persistent key-lost state (`onboarding.key_lost`, which no status
        // update clears) says how to recover. The blob is not touched and
        // `auto_unlock` stays set: this is a soft failure, and a later import
        // overwrites the blob under a new key.
        Err(e) if keychain::is_key_lost(&e) => {
            println!("cb: unlock key-lost");
            s.saved_key_present = false;
            s.view.onboarding.saved_key_present = false;
            s.view.onboarding.set_key_lost();
        }
        Err(e) if keychain::is_not_unlocked(&e) => {
            // Left on onboarding with the door there, so a mis-tapped or
            // timed-out prompt is one tap from retrying.
            println!("cb: unlock cancelled");
            s.saved_key_present = true;
            s.view.onboarding.saved_key_present = true;
            s.view.ui.status = crate::copy::NOT_UNLOCKED.into();
        }
        Err(e) => {
            println!("cb: unlock err={e}");
            s.saved_key_present = true;
            s.view.onboarding.saved_key_present = true;
            s.view.ui.status = crate::copy::SAVED_KEY_UNREAD.into();
        }
    }
}

pub fn on_copy_text(&mut self, kind: String, text: &str) {
        // The recovery phrase goes through the concealed / local-only /
        // expiring clipboard path, like private keys; other kinds are not
        // secret.
        let ok = if kind.as_str() == "backup-words" {
            self.host.set_clipboard_secret(text)
        } else {
            self.host.set_clipboard_text(text)
        };
        println!("cb: copy kind={kind} len={} ok={ok}", text.len());
        let msg = if ok {
            match kind.as_str() {
                "address" => "Address copied",
                "backup-words" => "Recovery phrase copied",
                "note-text" => "Note copied",
                "txid" => "Txid copied",
                _ => "Copied",
            }
        } else {
            "Copy failed"
        };
        show_toast(&mut self.view, msg);
    }

pub fn on_set_coins_segment(&mut self, seg: String) {
        self.view.ui.coins_segment = seg.clone().into();
        if seg.as_str() == "spending" && self.spending_capable && !self.spending_scanned {
            self.spending_refresh_async();
        }
    }

pub fn on_open_activity(&mut self) {
        println!("cb: open-activity");
        self.view.ui.return_screen = if matches!(self.view.ui.screen, Route::Notebooks | Route::NbkList) { Route::Notebooks } else { Route::Home };
        self.update_activity();
        self.view.ui.status = "".into();
        self.view.ui.screen = Route::Activity;
    }

pub fn on_act_retry(&mut self, ref_id: String, is_note: bool) {
        if self.act_pending_ref.is_some() || self.wallet_tx_busy || self.pending_broadcast.is_some() {
            return;
        }
        let (raw, last_txid) = if is_note {
            let n = self
                .store
                .as_ref()
                .and_then(|st| st.notes.iter().find(|n| n.note_id.as_str() == ref_id.as_str()));
            (n.and_then(|n| n.raw_hex.clone()), n.and_then(|n| n.txids.last().cloned()))
        } else {
            let t = self
                .store
                .as_ref()
                .and_then(|st| st.txs.iter().find(|t| t.txids.iter().any(|x| x == ref_id.as_str())));
            (t.and_then(|t| t.raw_hex.clone()), t.and_then(|t| t.txids.last().cloned()))
        };
        let ref_id_s = ref_id.to_string();
        if let Some(r) = raw.filter(|r| !r.is_empty()) {
            // Case (a): raw hex cached locally — summarize + show_confirm
            // right now, no network round trip needed.
            self.enter_rebroadcast_confirm(ref_id_s, is_note, r);
            return;
        }
        // Case (b): chain-recovered record (watch mode, or any record with
        // no cached hex) — the node that already knows the tx is the
        // keyless rebroadcast source. Never block the UI thread on the
        // fetch; land on the confirm screen from the fetch-result
        // trampoline (mirrors `spending_refresh_async`).
        let Some(base) = self.base_url() else {
            self.view.ui.status = "no Bitcoin node — set one in Settings".into();
            return;
        };
        let net = self.network;
        let identity_addr = self.ident.as_ref().map(|i| i.address.clone()).unwrap_or_default();
        let creds = self.core_rpc_creds_for(&base, net);
        self.act_pending_ref = Some(ref_id_s.clone());
        self.update_activity();
        let weak = self.poster.clone();
        let wallet = self.wallet_poster();
        std::thread::spawn(move || {
            let _net_guard = NetOpGuard::new(weak.clone());
            let client = open_client(&base, net, creds).map_err(|e| e.to_string());
            let result = last_txid
                .ok_or_else(|| "nothing to rebroadcast".to_string())
                .and_then(|t| client.and_then(|c| c.fetch_tx_hex(&t).map_err(|e| format!("{e}"))));
            let r = RebroadcastFetchResult { ref_id: ref_id_s, is_note, identity_addr, result };
            wallet.post(move |st| st.apply_rebroadcast_fetch_result(r));
        });
    }

pub fn on_act_explorer(&mut self, url: String) {
        if url.is_empty() {
            return;
        }
        println!("cb: act-explorer");
        let _ = self.host.open_url(url.as_str());
    }

pub fn on_consolidate_open(&mut self) {
        self.open_notebook_consolidate();
    }

pub fn on_start_rename(&mut self, addr: String, name: String, synced: bool) {
        let Some((addr, name, synced)) = self.managed_rename(addr, name, synced) else { return };
        println!("cb: rename-start addr={addr}");
        self.view.ui.status = "".into();
        self.view.ui.rename_address = addr.clone().into();
        self.view.modals.rename_input = name.into();
        self.view.modals.rename_synced = synced;
        self.view.modals.rename_pq_input = "".into();
        self.view.modals.rename_pq_error = "".into();
        self.view.ui.rename_pq_display = self.contact_pq_display_for(addr.as_str()).into();
    }

pub fn on_cancel_rename(&mut self) {
        self.view.ui.rename_address = "".into();
        self.view.modals.rename_input = "".into();
        self.view.modals.rename_synced = false;
        self.view.modals.rename_pq_input = "".into();
        self.view.ui.rename_pq_display = "".into();
        self.view.modals.rename_pq_error = "".into();
    }

pub fn on_contact_pq_set(&mut self, input: String) {
        let addr = self.view.ui.rename_address.to_string();
        if addr.is_empty() {
            return;
        }
        if let Err(e) = self.add_managed_contact_for_key(&addr, input.trim()) {
            println!("cb: contact-pq-key err=refused");
            self.view.modals.rename_pq_error = e;
            return;
        }
        let net = self.network.as_str().to_string();
        let Some(contact) = self
            .contacts
            .iter_mut()
            .find(|c| c.address == addr && (c.network == net || c.network.is_empty()))
        else {
            return;
        };
        match app_core::pqkeys::set_contact_pq_key(contact, input.trim()) {
            Ok(fp) => {
                self.pq_recipient_cache = None; // a waiting draft reads the new key
                self.save_contacts();
                println!("cb: contact-pq-key ok fp={fp}");
                self.view.modals.rename_pq_error = "".into();
                self.view.modals.rename_pq_input = "".into();
                self.view.ui.rename_pq_display = self.contact_pq_display_for(&addr).into();
                self.refresh_contacts();
            }
            Err(e) => {
                println!("cb: contact-pq-key err=refused");
                self.view.modals.rename_pq_error = super::contacts::refused_contact_key(e);
            }
        }
    }

pub fn on_contact_pq_remove(&mut self) {
        let addr = self.view.ui.rename_address.to_string();
        if addr.is_empty() {
            return;
        }
        let net = self.network.as_str().to_string();
        if let Some(contact) = self
            .contacts
            .iter_mut()
            .find(|c| c.address == addr && (c.network == net || c.network.is_empty()))
        {
            contact.mlkem_ek = None;
            self.pq_recipient_cache = None;
            self.save_contacts();
            println!("cb: contact-pq-key removed");
            self.view.ui.rename_pq_display = "".into();
            self.refresh_contacts();
        }
    }

pub fn on_cancel_remove(&mut self) {
        self.view.ui.confirm_remove_address = "".into();
    }

pub fn on_compose_changed(&mut self) {
        // Debug-only per-edit trace (Android input-watchdog investigation,
        // 2026-09-15) — cheap (a char count), so it stays synchronous even
        // though the actual `refresh_compose()` this used to call directly
        // is now debounced (see `run()`'s `on_compose_changed` wiring,
        // which calls this method for the synchronous bit, then restarts a
        // single-shot timer for the coalesced refresh).
        #[cfg(debug_assertions)]
        println!("cb: compose-text len={}", self.view.compose.compose_text.chars().count());
    }

pub fn on_refresh_coins(&mut self) {
        self.wallet_stores_refresh_async(WalletStoresPurpose::Coins);
    }

pub fn on_refresh_notebooks(&mut self) {
        self.wallet_stores_refresh_async(WalletStoresPurpose::Notebooks);
    }

pub fn on_toggle_fund_external(&mut self, on: bool) {
        println!("cb: fund-external {on}");
        if !on {
            self.funding_coins.clear();
        }
        if on && self.funding.is_some() {
            self.choose_used_wallet_coins();
        }
        self.view.ui.status = "".into();
        self.refresh_compose();
        // Turning it on with no wallet active → go to the saved-wallets list.
        if on && self.funding.is_none() {
            self.view.ui.funding_return = Route::Compose;
            self.refresh_funding_list();
            self.view.ui.screen = Route::FundingWallets;
        }
    }

pub fn on_set_pay_from(&mut self, kind: String) {
        println!("cb: pay-from {kind}");
        self.payfrom_manual = true; // explicit pick — CHANGE 5 stops re-defaulting it
        self.apply_pay_from(kind.as_str());
        let is_default = kind.as_str() == self.compose_defaults.pay_from;
        self.set_compose_override("payfrom", kind.as_str(), is_default);
        self.refresh_compose();
    }

pub fn on_open_funding(&mut self) {
        println!("cb: open-funding");
        self.view.ui.status = "".into();
        self.refresh_funding_list();
        self.view.ui.screen = Route::FundingWallets;
    }

pub fn on_fund_rename_cancel(&mut self) {
        self.view.ui.fund_rename_id = "".into();
    }

pub fn on_funding_import_ur(&mut self, text: String) {
        self.try_import_ur_account(text.as_str());
    }

pub fn on_funding_clear(&mut self) {
        self.funding = None;
        self.payfrom_pick_gone = None;
        self.funding_coins.clear();
        self.built_psbt = None;
        self.view.export_psbt.psbt_base64 = "".into();
        self.signed_psbt = None;
        self.view.funding_wallet_screen.funding_descriptor = "".into();
        self.view.funding_wallet_screen.funding_feedback = "".into();
        self.view.funding_wallet_screen.funding_valid = false;
        self.refresh_compose();
    }

pub fn on_psbt_copy(&mut self) {
        let b64 = self.built_psbt.as_ref().map(|b| b.to_base64()).unwrap_or_default();
        if b64.is_empty() {
            return;
        }
        let ok = self.host.set_clipboard_text(&b64);
        if !ok {
            self.view.ui.status = "copy failed".into();
        }
        show_toast(&mut self.view, if ok { "PSBT copied" } else { "Copy failed" });
    }

pub fn on_psbt_loaded(&mut self, text: String) {
        self.load_signed_psbt(text.as_bytes());
    }

pub fn on_psbt_broadcast(&mut self) {
        if self.wallet_tx_busy {
            return;
        }
        let Some(psbt) = self.signed_psbt.clone() else {
            self.view.ui.status = "no signed PSBT".into();
            return;
        };
        let Some(base) = self.base_url() else {
            self.view.ui.status = "no Bitcoin node — set one in Settings".into();
            return;
        };
        let (raw, txid, vsize) = match finalize_extract(psbt) {
            Ok(x) => x,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        let net = self.network;
        let snap = PsbtBroadcastSnapshot {
            identity_addr: self.ident.as_ref().map(|i| i.address.clone()).unwrap_or_default(),
            txid,
            raw: raw.clone(),
            vsize,
        };
        self.wallet_tx_busy = true;
        self.view.confirm.wallet_tx_busy = true;
        let creds = self.core_rpc_creds_for(&base, net);
        let weak = self.poster.clone();
        let wallet = self.wallet_poster();
        let sending = self.keys.nbk.sendings.starts(&self.poster);
        std::thread::spawn(move || {
            let _net_guard = NetOpGuard::new(weak.clone());
            let _sending = sending;
            let result = open_client(&base, net, creds)
                .map_err(|e| e.to_string())
                .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
            let r = PsbtBroadcastResult { snap, result };
            wallet.post(move |st| {
                st.clear_wallet_tx_busy();
                st.apply_psbt_broadcast_result(r);
            });
        });
    }

pub fn on_confirm_cancel(&mut self) {
        // Busy-guard: a broadcast already in flight can't be canceled out
        // from under itself (mirrors the Broadcast-tap guard above) — the
        // psbt kind in particular delegates to on_psbt_broadcast's own
        // wallet_tx_busy management, so this is the same flag either way.
        if self.wallet_tx_busy {
            return;
        }
        let kind = self.pending_broadcast.as_ref().map(|p| p.kind).unwrap_or("?");
        println!("cb: confirm cancel kind={kind}");
        let return_screen = self.pending_broadcast.take().map(|p| p.return_screen).unwrap_or(Route::Home);
        self.view.ui.confirm_warn = "".into();
        self.view.confirm.confirm_txid = "".into();
        self.view.confirm.confirm_context = "".into();
        self.view.confirm.confirm_note = "".into();
        self.clear_confirm_plaintext();
        self.view.confirm.confirm_readers = String::new();
        self.view.confirm.confirm_inputs = Vec::new();
        self.view.confirm.confirm_outputs = Vec::new();
        self.view.ui.status = "".into();
        if kind == "psbt" {
            // Zero-trace for the PSBT path means discarding the loaded
            // signed PSBT too — nothing was recorded, and re-showing a
            // stale confirm screen next load would be wrong. The unsigned
            // built PSBT / UR export (screen 13) is untouched, so backing
            // further out and re-exporting still works.
            self.signed_psbt = None;
            self.view.ui.psbt_signed = false;
        }
        self.view.ui.screen = return_screen;
    }

pub fn on_account_cancel(&mut self) {
        if self.view.account_picker.account_pick_mode == "wconsol" {
            // Abandon wallet consolidate: back to settings, untouched.
            self.view.account_picker.account_pick_mode = "switch".into();
            self.view.account_picker.nb_create_name = "".into();
            self.wconsol = None;
            self.view.ui.status = "".into();
            self.view.ui.screen = Route::Settings;
            return;
        }
        if self.view.account_picker.account_pick_mode == "notebook" {
            // Abandon create → back to the notebook list, untouched.
            self.view.account_picker.account_pick_mode = "switch".into();
            self.view.account_picker.nb_create_name = "".into();
            self.view.ui.status = "".into();
            self.update_notebook_list();
            self.view.ui.screen = Route::Notebooks;
            return;
        }
        if self.keys.pending_import.take().is_some() {
            self.view.ui.screen = Route::ImportKey; // abandon import → back to the import form
        } else {
            self.update_home();
            self.view.ui.screen = Route::Settings; // came from settings
            self.settle_settings_status();
        }
    }

pub fn on_reveal_hide(&mut self) {
        self.clear_reveal();
        println!("cb: hide-reveal");
    }

pub fn on_pq_replace_confirm(&mut self) {
        // Only the open question can be answered.
        let asked = std::mem::take(&mut self.view.ui.pq_show_replace_confirm);
        if let Some(kind) = self.pq_pending_replace.take().filter(|_| asked) {
            self.make_quantum_key(kind, true);
        }
    }

pub fn on_pq_imported_hide_private(&mut self) {
        self.view.modals.pq_imported_private_value = "".into();
        self.view.modals.pq_imported_private_qr = Default::default();
    }

pub fn on_copy_value(&mut self, value: String) {
        let ok = self.host.set_clipboard_text(value.as_str());
        println!("cb: copy-value len={}", value.len());
        show_toast(&mut self.view, if ok { "Copied" } else { "Copy failed" });
    }

pub fn on_go_home(&mut self) {
        self.clear_reveal();
        self.go_home_or_list();
    }

pub fn on_open_notebooks(&mut self) {
        // Leaving the open notebook: everything that was on screen counts
        // as read, so the list badge only flags what arrived since.
        if let Some(store) = self.store.as_mut() {
            if store.mark_seen() > 0 {
                self.save_store();
            }
        }
        self.view.ui.status = "".into();
        self.update_notebook_list();
        self.view.ui.screen = Route::Notebooks;
    }

/// What leaving a screen through a tab (not through its own back control)
/// must still do: wipe revealed key material and close the dialogs that hold
/// or guard it. Slint reaches the same state through each screen's back path
/// (`back_step`'s `RevealHide` / `PqImportedHidePrivate` and flag patches).
pub fn leave_screen_cleanup(&mut self) {
        self.clear_reveal();
        self.on_pq_imported_hide_private();
        self.clear_pq_secret_fields();
        self.view.ui.pq_show_backup_confirm = false;
        self.view.ui.pq_show_replace_confirm = false;
        self.view.ui.pq_show_export_private_confirm = false;
    }

/// Wipe Quantum keys' secret input fields (`pq_import_text`, a pasted
/// private key; `pq_gen_extra`, the user's extra entropy). Run when the
/// screen is left by back or by a tab.
pub(in crate::app) fn clear_pq_secret_fields(&mut self) {
        self.view.quantum_keys.pq_import_text = "".into();
        self.view.quantum_keys.pq_gen_extra = "".into();
    }

/// `UiAction::SelectTab(Notes)`.
pub fn on_select_tab_notes(&mut self) {
        self.leave_screen_cleanup();
        self.on_open_notebooks();
    }

/// `UiAction::SelectTab(Wallet)`: Coins as a tab root. `return_screen` is set
/// to `Coins`, a value Slint never leaves there, which `back_step` reads as
/// "entered by tab": back goes to the notebook list instead of an unloaded
/// Settings.
pub fn on_select_tab_wallet(&mut self) {
        self.leave_screen_cleanup();
        self.on_open_coins();
        self.view.ui.return_screen = Route::Coins;
    }

/// `UiAction::SelectTab(Settings)`: the normal Settings entry (fields loaded,
/// same `cb: settings-open`), but back always lands on the notebook list
/// whichever tab it was entered from.
pub fn on_select_tab_settings(&mut self) {
        self.leave_screen_cleanup();
        self.on_settings_open();
        self.view.ui.return_screen = Route::Notebooks;
    }

pub fn on_open_reset_confirm(&mut self) {
        if self.erase_is_waiting() {
            return;
        }
        self.view.ui.show_reset_confirm = true;
    }

pub fn on_open_pq_export_private_confirm(&mut self) {
        self.view.ui.pq_show_export_private_confirm = true;
    }

pub fn on_open_dice_clear_confirm(&mut self) {
        self.view.ui.show_dice_clear_confirm = true;
    }

pub fn on_open_pq_backup_confirm(&mut self) {
        self.view.ui.pq_show_backup_confirm = true;
    }

pub fn on_nb_rename_cancel(&mut self) {
        self.not_renaming_new_notebook();
        self.view.ui.nb_rename_index = -1;
        self.view.modals.nb_rename_input = "".into();
    }

/// `UiAction::OpenQrZoom`: name what the zoom shows and open it. The
/// receive address needs a loaded notebook; a row index outside the
/// public-keys list does nothing.
pub fn on_open_qr_zoom(&mut self, target: crate::QrZoomTarget) {
        let (title, value, qr) = match target {
            crate::QrZoomTarget::ReceiveAddress => {
                // Only where a notebook is open (its address is on screen).
                if self.view.ui.address.is_empty() || !matches!(self.view.ui.screen, Route::Home | Route::Note) {
                    return;
                }
                ("Receive address".to_string(), self.view.ui.address.clone(), self.view.home.address_qr.clone())
            }
            crate::QrZoomTarget::PublicKeyRow(i) => {
                if self.view.ui.screen != Route::PublicKeys {
                    return;
                }
                let Some(row) = usize::try_from(i).ok().and_then(|i| self.view.public_keys.reveal_public_rows.get(i)) else {
                    return;
                };
                (row.label.clone(), row.value.clone(), row.qr.clone())
            }
        };
        println!("cb: open-qr-zoom title={title}");
        self.view.ui.qr_zoom_title = title;
        self.view.ui.qr_zoom_value = value;
        self.view.ui.qr_zoom_qr = qr;
        self.view.ui.qr_zoom_open = true;
    }

/// `UiAction::SetPublicKeyRowExpanded`.
pub fn on_set_public_key_row_expanded(&mut self, index: i32, expanded: bool) {
        if let Some(row) = usize::try_from(index).ok().and_then(|i| self.view.public_keys.reveal_public_rows.get_mut(i)) {
            row.expanded = expanded;
        }
    }
}
