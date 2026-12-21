//! Screen.account-picker — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;
use crate::AccountPickerAction;

/// Rows per page: the first batch, and each "Show more accounts" batch.
pub const PAGE_ROWS: u32 = 5;
/// BIP-32 hardened boundary: indexes at or above it cannot be non-hardened
/// path elements, so the list ends there.
pub const MAX_INDEX: u32 = 0x8000_0000;

/// Account rows `start..start + count`, each shown by its notebook-0 address.
/// Stops at the index limit or at the first index that cannot be derived.
pub fn account_rows_from(
    material_str: &str,
    network: Network,
    start: u32,
    count: u32,
    active: Option<u32>,
) -> Vec<crate::AccountItem> {
    let Ok(material) = parse_key_material(material_str, network) else { return vec![] };
    (start..start.saturating_add(count).min(MAX_INDEX))
        .map_while(|i| {
            let ident = realize(&material, network, i, 0).ok()?;
            Some(crate::AccountItem {
                index: i as i32,
                address: ident.address.into(),
                active: active == Some(i),
                pill: "".into(),
                balance: "".into(),
            })
        })
        .collect()
}

/// One picker page (`PAGE_ROWS` accounts), the deprecated page-at-a-time view.
pub fn account_rows(
    material_str: &str,
    network: Network,
    page: u32,
    active: Option<u32>,
) -> Vec<crate::AccountItem> {
    account_rows_from(material_str, network, page.saturating_mul(PAGE_ROWS), PAGE_ROWS, active)
}

/// Whether another batch can follow `rows` (the last batch loaded): it was
/// full and the next index is still below the limit.
pub fn more_after(rows: &[crate::AccountItem], batch: u32) -> bool {
    rows.last().is_some_and(|r| rows_full(rows, batch) && (r.index as u32).saturating_add(1) < MAX_INDEX)
}

fn rows_full(rows: &[crate::AccountItem], batch: u32) -> bool {
    rows.len() as u32 >= batch
}

/// Open the account list: every row from account 0 through the end of the
/// page that holds `page`, so the active account is on screen and "Show more
/// accounts" continues after it.
pub fn show_account_picker(v: &mut crate::Views, material: &str, network: Network, page: u32, active: Option<u32>) {
    let rows = account_rows_from(material, network, 0, (page.saturating_add(1)).saturating_mul(PAGE_ROWS), active);
    v.account_picker.account_page = page as i32;
    v.account_picker.accounts_can_load_more = more_after(&rows, (page.saturating_add(1)).saturating_mul(PAGE_ROWS));
    v.account_picker.accounts_loading = false;
    v.account_picker.accounts = rows;
    v.ui.screen = Route::AccountPicker;
}

impl State {
/// Notebook-address rows `start..start + count` (receive-chain indexes `0/i`
/// of the ACTIVE account: create-notebook / consolidate-destination rows).
pub fn index_rows_from(&self, start: u32, count: u32) -> Vec<crate::AccountItem> {
    let st = self;
    let Some(material_str) = st.keys.material.as_deref() else { return vec![] };
    let Ok(material) = parse_key_material(material_str, st.network) else { return vec![] };
    let active = st.ident.as_ref().map(|i| i.index);
    (start..start.saturating_add(count).min(MAX_INDEX))
        .map_while(|i| {
            let ident = realize(&material, st.network, st.account, i).ok()?;
            Some(crate::AccountItem {
                index: i as i32,
                address: ident.address.into(),
                active: active == Some(i),
                pill: "".into(),
                balance: "".into(),
            })
        })
        .collect()
}

/// One picker page: 5 NOTEBOOK ADDRESSES.
pub fn index_rows(&self, page: u32) -> Vec<crate::AccountItem> {
    self.index_rows_from(page.saturating_mul(PAGE_ROWS), PAGE_ROWS)
}
}

impl State {
pub fn on_accounts_page(&mut self, delta: i32) {
        let page = (self.view.account_picker.account_page + delta).max(0) as u32;
        let mode = self.view.account_picker.account_pick_mode.clone();
        if mode == "notebook" || mode == "wconsol" {
            self.show_notebook_picker(page, mode.as_str());
            return;
        }
        let material = self
            .keys.pending_import
            .as_ref()
            .or(self.keys.material.as_ref())
            .map(|z| String::from(z.as_str()));
        let Some(material) = material else { return };
        let active = if self.keys.pending_import.is_some() { None } else { Some(self.account) };
        // Deprecated paging: replaces the list with the one page, as before.
        let rows = account_rows(&material, self.network, page, active);
        self.view.account_picker.account_page = page as i32;
        self.view.account_picker.accounts_can_load_more = more_after(&rows, PAGE_ROWS);
        self.view.account_picker.accounts_loading = false;
        self.view.account_picker.accounts = rows;
        self.view.ui.screen = Route::AccountPicker;
    }

/// `AccountPickerAction::ShowMoreAccounts`, step one. Ignored unless the
/// picker is on screen, there is more to load, and no load is pending (so a
/// double tap is one request). Publishes `accounts_loading = true` and queues
/// step two with the row count it was requested at.
pub fn on_show_more_accounts(&mut self) {
        let ap = &self.view.account_picker;
        if self.view.ui.screen != Route::AccountPicker
            || ap.accounts_loading
            || !ap.accounts_can_load_more
            || ap.accounts.is_empty()
        {
            return;
        }
        println!("cb: show-more-accounts");
        let from = ap.accounts.len() as i32;
        self.view.account_picker.accounts_loading = true;
        self.effects.push(crate::Effect::Invoke(AccountPickerAction::ShowMoreAccountsFrom(from).into()));
    }

/// Step two (`ShowMoreAccountsFrom(n)`): derives the next batch after the
/// last row, appends it and clears the flag. A no-op (flag cleared) when the
/// picker is no longer the screen, no load is pending, or the list is not
/// the `n` rows the request was made at. Never changes the route.
pub fn on_show_more_accounts_from(&mut self, from: i32) {
        if self.view.ui.screen != Route::AccountPicker {
            self.view.account_picker.accounts_loading = false;
            return;
        }
        let ap = &self.view.account_picker;
        if !ap.accounts_loading || ap.accounts.len() as i32 != from {
            return;
        }
        self.append_more_accounts();
    }

fn append_more_accounts(&mut self) {
        let start = self.view.account_picker.accounts.last().map(|r| r.index as u32 + 1).unwrap_or(0);
        let mode = self.view.account_picker.account_pick_mode.clone();
        if mode == "notebook" || mode == "wconsol" {
            self.append_notebook_picker_rows(start, mode.as_str());
            return;
        }
        let material = self
            .keys.pending_import
            .as_ref()
            .or(self.keys.material.as_ref())
            .map(|z| String::from(z.as_str()));
        let active = if self.keys.pending_import.is_some() { None } else { Some(self.account) };
        let rows = match material {
            Some(m) => account_rows_from(&m, self.network, start, PAGE_ROWS, active),
            None => Vec::new(),
        };
        self.finish_append(rows, start);
    }

/// Shared tail of an append: add the rows, recompute the end-of-list flag,
/// clear the loading flag, move `account_page` to the page of the last row.
pub(crate) fn finish_append(&mut self, rows: Vec<crate::AccountItem>, _start: u32) {
        let more = more_after(&rows, PAGE_ROWS);
        let ap = &mut self.view.account_picker;
        ap.accounts.extend(rows);
        ap.accounts_can_load_more = more;
        ap.accounts_loading = false;
        if let Some(last) = ap.accounts.last() {
            ap.account_page = last.index / PAGE_ROWS as i32;
        }
    }

pub fn on_pick_account(&mut self, idx: i32) {
        if self.view.account_picker.account_pick_mode == "wconsol" {
            if self.wallet_tx_busy || self.pending_broadcast.is_some() {
                return;
            }
            // Wallet consolidate: the pick is the DESTINATION — a notebook
            // address (receive index) of the active account. A non-
            // notebook address becomes a notebook (named inline) so the
            // gathered coin can never land somewhere invisible. Picking IS
            // the trigger now (the confirm modal is gone) — build + sign
            // (or, watch, build the external-sign PSBT) right here.
            let index = idx.max(0) as u32;
            // Priced at `fees.hour` below — never at a fallback rate. The
            // pick stays pending (wconsol kept) so a retap works.
            self.refresh_fees_price();
            if self.wconsol.is_some() && self.fees_gate_refuses("wallet-consolidate") {
                return;
            }
            let Some(mut wc) = self.wconsol.take() else { return };
            // An archived destination un-archives: the wallet's coin must
            // never land in a hidden notebook.
            if self.notebooks.as_ref().and_then(|ix| ix.get(self.account, index)).map(|m| m.archived)
                == Some(true)
            {
                let account = self.account;
                if let Some(ix) = self.notebooks.as_mut() {
                    ix.set_archived(account, index, false);
                    self.save_notebooks();
                    println!("cb: archive-notebook index={index} archived=false");
                }
            }
            if self.notebooks.as_ref().and_then(|ix| ix.get(self.account, index)).is_none() {
                // The picker has no name field in this mode, so the new
                // notebook takes the default name ("Notebook <index+1>")
                // until the user renames it from the list.
                self.ensure_notebook(index);
            }
            let Some(addr) =
                self.nb_addrs.iter().find(|(a, ..)| *a == index).map(|(_, ad, _)| ad.clone())
            else {
                return;
            };
            let n: usize = wc.sources.iter().map(|(_, c, _)| c.len()).sum();
            let total: u64 = wc.sources.iter().map(|(_, _, v)| *v).sum();
            let vsize = app_core::notes_core::tx::estimate_sweep_vsize(n, 34);
            let rate = self.fees.as_ref().map(|f| f.hour).unwrap_or(MIN_RELAY_SAT_VB).max(MIN_RELAY_SAT_VB);
            let fee = (vsize as f64 * rate).ceil() as u64;
            if total <= fee || total - fee < DUST_SATS {
                self.view.ui.status = "not enough across the wallet to cover the fee".into();
                self.wconsol = None;
                return;
            }
            wc.dest_index = index;
            wc.dest_addr = addr;
            wc.rate = rate;
            wc.fee = fee;
            wc.vsize = vsize as u64;
            self.build_wconsol_confirm(wc);
            return;
        }
        if self.view.account_picker.account_pick_mode == "notebook" {
            // Create flow: the inline name field is already filled (or
            // left empty, taking the default "Notebook <index+1>") —
            // tapping an address creates right away.
            let index = idx.max(0) as u32;
            if self.notebooks.as_ref().and_then(|ix| ix.get(self.account, index)).is_some() {
                return; // row is disabled in the UI; never re-add
            }
            let name = self.view.account_picker.nb_create_name.trim().to_string();
            println!("cb: create-notebook index={index}");
            let Some(material) = self.keys.material.as_ref().map(|z| String::from(z.as_str())) else {
                return;
            };
            self.nb_index = index;
            match self.activate(&material, false) {
                Ok(()) => {
                    self.ensure_notebook(index);
                    if !name.is_empty() {
                        let account = self.account;
                        if let Some(ix) = self.notebooks.as_mut() {
                            ix.rename(account, index, &name);
                            self.save_notebooks();
                            println!("cb: rename-notebook index={index}");
                        }
                    }
                    self.view.account_picker.account_pick_mode = "switch".into();
                    self.view.account_picker.nb_create_name = "".into();
                    self.view.ui.status = "".into();
                    self.update_notebook_list();
                    self.view.ui.screen = Route::Notebooks;
                }
                Err(e) => self.view.ui.status = e.to_string().into(),
            }
            return;
        }
        // Sal 2026-07-22: this picker mode is now switch-only — imports
        // never set `pending_import` any more (removed in on_import_confirm),
        // so this always falls back to the current identity's material.
        let Some(material) = self
            .keys.pending_import
            .take()
            .map(|z| String::from(z.as_str()))
            .or_else(|| self.keys.material.as_ref().map(|z| String::from(z.as_str())))
        else {
            return;
        };
        self.account = idx.max(0) as u32;
        self.nb_index = 0;
        println!("cb: pick-account {}", self.account);
        match self.activate(&material, false) {
            Ok(()) => {
                self.clear_pending_mnemonic();
                // Settings account switch: the account is a wallet — land on
                // ITS notebook list. A fresh/empty account (no notebooks at
                // all) auto-creates its first one so the switch never lands
                // on an empty list (Sal 2026-07-22); an account that already
                // has notebooks (even if all archived) is left untouched.
                let empty =
                    self.notebooks.as_ref().map(|ix| ix.active(self.account).count() == 0).unwrap_or(true);
                if empty {
                    self.ensure_first_onboarded_notebook();
                }
                self.view.ui.status = "".into();
                self.update_notebook_list();
                self.view.ui.screen = Route::Notebooks;
                self.refresh_async();
                self.spending_refresh_async();
            }
            Err(e) => self.view.ui.status = e.to_string().into(),
        }
    }
}
