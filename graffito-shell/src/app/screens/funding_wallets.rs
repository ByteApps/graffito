//! Screen.funding-wallets — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

/// Load the device-level saved funding wallets (empty if the file is absent).
pub fn load_funding_wallets(dir: &std::path::Path) -> Vec<FundingWallet> {
    std::fs::read_to_string(dir.join("funding-wallets.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

impl State {
/// Populate the saved-wallet manager list (screen 15).
pub fn refresh_funding_list(&mut self) {
    let st = self;
    let active = st.active_funding_id.clone();
    // Independent-expand rework (2026-07-18): each row carries its OWN
    // coins/title (from the shared `payfrom_panel_coins` helper — screen
    // 20's per-row panels bind directly to `fw.coins`, no more singular
    // `spend-coins`) and whether IT is the one open in the external-wallet
    // accordion slot (`payfrom_expanded_source`; Notebook/Spending have
    // their own independent booleans and never touch this).
    let rows: Vec<crate::FundingWalletRow> = st
        .funding_wallets
        .iter()
        .map(|fw| {
            let meta = if fw.scanned {
                format!("{} · {} sats · {} coin{}", fw.kind, fw.balance, fw.coins, if fw.coins == 1 { "" } else { "s" })
            } else {
                format!("{} · tap to scan for funds", fw.kind)
            };
            let change_addr = fw
                .source(st.network)
                .ok()
                .and_then(|src| src.derive(1, fw.next_change_index).ok())
                .map(|d| addr_short(&d.address))
                .unwrap_or_default();
            let source_key = format!("wallet:{}", fw.id);
            let (coins, coin_title) = st.payfrom_panel_coins(&source_key);
            crate::FundingWalletRow {
                id: fw.id.clone().into(),
                label: fw.label.clone().into(),
                meta: meta.into(),
                active: active.as_deref() == Some(fw.id.as_str()),
                change_addr: change_addr.into(),
                coins: coins
                    .iter()
                    .map(|c| crate::SpendCoin {
                        outpoint: c.outpoint.to_string(),
                        value: c.value.to_string(),
                        confirmed: c.confirmed,
                        selected: c.selected,
                        txid_short: c.txid_short.to_string(),
                        explorer: c.explorer.to_string(),
                        tag: c.tag.to_string(),
                    })
                    .collect(),
                coin_title: coin_title.into(),
                expanded: st.payfrom_expanded_source == source_key,
            }
        })
        .collect();
    st.view.ui.funding_wallets = rows;
}

/// Make a saved wallet the active funding source: scan it, cache its balance,
/// and return to compose in external-funding mode. Used by the screen-15
/// wallet list, the add-descriptor flow (12), and the sweep screen (16) —
/// NOT the Pay-from screen (20) anymore: independent-expand rework
/// (2026-07-18) split that header tap into `payfrom_scan_wallet_for_display`
/// (view only) + `promote_wallet_active` (on an actual coin tap), so
/// `stay_on_payfrom` below is effectively always false now — kept rather
/// than removed since this function's other callers still rely on the rest
/// of its behavior unchanged.
pub fn activate_funding_wallet(&mut self, id: &str) {
    let st = self;
    // funding-unification UI rework: tapping a wallet row on the Pay-from
    // screen (20) selects + expands it IN PLACE — it must not navigate away
    // like the screen-15/16 entry points do.
    let stay_on_payfrom = st.view.ui.screen == Route::PayFrom;
    let net = st.network;
    let Some(idx) = st.funding_wallets.iter().position(|fw| fw.id == id) else { return };
    let descriptor = st.funding_wallets[idx].descriptor.clone();
    let src = match FundingSource::parse(&descriptor, net) {
        Ok(src) => src,
        Err(e) => {
            st.view.ui.status = format!("{e}").into();
            return;
        }
    };
    let Some(base) = st.base_url() else {
        st.view.ui.status = "no Bitcoin node — set one in Settings".into();
        return;
    };
    st.view.ui.status = "scanning funding wallet…".into();
    let creds = st.core_rpc_creds_for(&base, net);
    let client = match open_client(&base, net, creds) {
        Ok(c) => c,
        Err(e) => {
            st.view.ui.status = format!("{e}").into();
            return;
        }
    };
    match client.scan_funding(&src, 20) {
        Ok(scan) => {
            st.funding_wallets[idx].balance = scan.utxos.iter().map(|c| c.value).sum();
            st.funding_wallets[idx].coins = scan.utxos.len();
            st.funding_wallets[idx].scanned = true;
            st.funding_wallets[idx].next_change_index = scan.next_change_index;
            st.save_funding_wallets();
            let empty = scan.utxos.is_empty();
            st.funding_coins = scan.utxos;
            st.funding_change_index = scan.next_change_index;
            st.funding = Some(src);
            st.active_funding_id = Some(id.to_string());
            // Seed the single-source scratch selection from this wallet's
            // coins (or its remembered cross-wallet selection), so
            // `sync_and_finalize_payfrom` mirrors the wallet into
            // `mixed_selected` — without this the change-default resolver
            // never saw an external wallet participating and kept
            // defaulting to the notebook (Sal's rule: external funding
            // defaults change to THAT wallet's change address).
            let remembered = st.mixed_coins_for(&format!("wallet:{id}"));
            st.selected_coins = if remembered.is_empty() {
                st.funding_coins.iter().map(|c| (c.txid.clone(), c.vout)).collect()
            } else {
                remembered
            };
            st.view.ui.status = if empty { "wallet has no spendable coins yet".to_string() } else { String::new() }.into();
            if stay_on_payfrom {
                st.view.ui.fund_external = true;
                st.view.ui.spend_from_wallet = false;
                let label = st.funding_wallets[idx].label.clone();
                st.view.ui.pay_from = format!("wallet:{id}").into();
                st.view.compose.pay_from_label = label.clone().into();
                st.view.ui.pay_from_balance = format!("{} sats", commas(st.funding_wallets[idx].balance)).into();
                println!("cb: pay-from wallet:{label}");
                st.refresh_compose();
            } else if st.view.ui.funding_return == Route::Sweep {
                // Came from the sweep screen — return there, funding armed.
                st.view.sweep.sweep_fund_external = true;
                st.view.ui.screen = Route::Sweep;
                st.update_sweep_screen();
            } else {
                st.view.ui.fund_external = true;
                st.view.ui.spend_from_wallet = false;
                let label = st.funding_wallets[idx].label.clone();
                st.view.ui.pay_from = format!("wallet:{id}").into();
                st.view.compose.pay_from_label = label.clone().into();
                st.view.ui.pay_from_balance = format!("{} sats", commas(st.funding_wallets[idx].balance)).into();
                println!("cb: pay-from wallet:{label}");
                st.view.ui.spend_expanded = true;
                st.view.ui.screen = Route::Compose;
                st.refresh_compose();
            }
        }
        Err(e) => {
            println!("cb: funding-wallet scan err={e}");
            st.view.ui.status = format!("scan failed: {}", friendly_net_err(&e.to_string())).into();
        }
    }
}

/// If `text` is a UR account/descriptor export (BCR crypto-account etc.),
/// decode it, save every supported descriptor as a funding wallet, and show the
/// manager list. Returns true if the input was a UR (handled — possibly with an
/// error message); false to fall through to plain descriptor handling.
pub fn try_import_ur_account(&mut self, text: &str) -> bool {
    let st = self;
    let t = text.trim();
    if !t.to_lowercase().starts_with("ur:") {
        return false;
    }
    let net = st.network;
    let (ty, bytes) = match app_core::ur::decode_ur_string(t) {
        Ok(x) => x,
        Err(e) => {
            st.view.ui.status = format!("UR: {e}").into();
            return true;
        }
    };
    if ty == "crypto-psbt" {
        st.view.ui.status = "that's a transaction QR, not a wallet".into();
        return true;
    }
    match app_core::ur_account::descriptors_from_ur(&ty, &bytes, net) {
        Ok(descs) if !descs.is_empty() => {
            let ds: Vec<String> = descs.iter().map(|d| d.descriptor.clone()).collect();
            let added = st.save_funding_descriptors(&ds);
            st.view.ui.status = import_summary(added, ds.len()).into();
            true
        }
        Ok(_) => {
            st.view.ui.status = "no taproot/segwit accounts in that export".into();
            true
        }
        Err(e) => {
            st.view.ui.status = format!("{e}").into();
            true
        }
    }
}

/// Create + persist a funding wallet for each descriptor (dedup by id), refresh
/// the manager list, and show it. Returns how many NEW wallets were added.
/// Shared by UR account import and multi-descriptor wallet files — the user
/// then picks which one to use from the list.
pub fn save_funding_descriptors(&mut self, descriptors: &[String]) -> usize {
    let st = self;
    let net = st.network;
    let mut added = 0;
    for d in descriptors {
        if let Ok(fw) = FundingWallet::create(d, "", net) {
            if !st.funding_wallets.iter().any(|x| x.id == fw.id) {
                st.funding_wallets.push(fw);
                added += 1;
            }
        }
    }
    if added > 0 {
        st.save_funding_wallets();
    }
    st.refresh_funding_list();
    st.view.ui.screen = Route::FundingWallets;
    added
}
}

impl State {
pub fn on_add_funding_wallet(&mut self) {
        self.view.ui.status = "".into();
        self.view.funding_wallet_screen.funding_descriptor = "".into();
        self.view.funding_wallet_screen.funding_feedback = "".into();
        self.view.funding_wallet_screen.funding_valid = false;
        self.view.ui.screen = Route::FundingWallet;
    }

pub fn on_use_funding_wallet(&mut self, id: String) {
        self.activate_funding_wallet(id.as_str());
    }

pub fn on_remove_funding_wallet(&mut self, id: String) {
        println!("cb: remove-funding-wallet");
        self.funding_wallets.retain(|fw| fw.id != id.as_str());
        if self.active_funding_id.as_deref() == Some(id.as_str()) {
            self.active_funding_id = None;
            self.funding = None;
            self.funding_coins.clear();
        }
        self.save_funding_wallets();
        self.refresh_funding_list();
    }

pub fn on_refresh_funding_wallet(&mut self, id: String) {
        let net = self.network;
        let Some(idx) = self.funding_wallets.iter().position(|fw| fw.id == id.as_str()) else { return };
        let descriptor = self.funding_wallets[idx].descriptor.clone();
        let Some(base) = self.base_url() else {
            self.view.ui.status = "no Bitcoin node — set one in Settings".into();
            return;
        };
        let Ok(src) = FundingSource::parse(&descriptor, net) else { return };
        self.view.ui.status = "scanning…".into();
        let creds = self.core_rpc_creds_for(&base, net);
        if let Ok(client) = open_client(&base, net, creds) {
            if let Ok(scan) = client.scan_funding(&src, 20) {
                self.funding_wallets[idx].balance = scan.utxos.iter().map(|c| c.value).sum();
                self.funding_wallets[idx].coins = scan.utxos.len();
                self.funding_wallets[idx].scanned = true;
                self.funding_wallets[idx].next_change_index = scan.next_change_index;
                self.save_funding_wallets();
            }
        }
        self.view.ui.status = "".into();
        self.refresh_funding_list();
    }

pub fn on_fund_rename_start(&mut self, id: String, label: String) {
        self.view.modals.fund_rename_input = label.into();
        self.view.ui.fund_rename_id = id.into();
    }
}

/// What a wallet-export import says: how many wallets it added, and plainly
/// when every one was already in the list (a repeat scan added nothing).
pub(crate) fn import_summary(added: usize, found: usize) -> String {
    match (added, found) {
        (0, 1) => "That wallet is already in your list.".into(),
        (0, _) => "Those wallets are already in your list.".into(),
        (1, _) => "Added 1 wallet.".into(),
        (n, _) => format!("Added {n} wallets."),
    }
}

#[cfg(test)]
mod import_summary_tests {
    use super::import_summary;

    #[test]
    fn a_repeat_import_says_the_wallet_is_already_listed() {
        assert_eq!(import_summary(0, 1), "That wallet is already in your list.");
        assert_eq!(import_summary(0, 3), "Those wallets are already in your list.");
        assert_eq!(import_summary(1, 1), "Added 1 wallet.");
        assert_eq!(import_summary(2, 3), "Added 2 wallets.");
        for (a, f) in [(0, 1), (0, 2), (1, 1), (2, 2)] {
            assert!(!import_summary(a, f).contains("0 "), "{a}/{f}");
        }
    }
}
