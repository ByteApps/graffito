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
                busy: st.payfrom_scan.as_ref().map_or(false, |a| a.id == fw.id) || st.refresh_scan.as_ref().map_or(false, |a| a.id == fw.id),
            }
        })
        .collect();
    st.view.ui.funding_wallets = rows;
    st.update_needs_funding();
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
    // Duplicate taps while the same wallet is already scanning from this
    // screen are ignored; a different wallet / another screen supersedes.
    if let Some(a) = &st.funding_act {
        if a.id == id && a.origin == st.view.ui.screen {
            return;
        }
    }
    st.view.ui.status = "scanning funding wallet…".into();
    let creds = st.core_rpc_creds_for(&base, net);
    st.funding_act_gen += 1;
    let gen = st.funding_act_gen;
    let origin = st.view.ui.screen;
    st.funding_act = Some(FundingActivation { gen, id: id.to_string(), origin });
    st.view.funding_wallet_screen.funding_busy = true;
    let poster = st.poster.clone();
    let id_owned = id.to_string();
    // Never block the shell thread on the scan (up to 30 s per request):
    // worker thread + `post` back, same shape as the rebroadcast fetch in
    // `ui.rs` (`on_act_retry`) and `spending_refresh_async`.
    std::thread::spawn(move || {
        let _net_guard = NetOpGuard::new(poster.clone());
        let result = match open_client(&base, net, creds) {
            Ok(client) => client.scan_funding(&src, 20).map_err(|e| (true, e.to_string())),
            Err(e) => Err((false, format!("{e}"))),
        };
        post(&poster, move |st| st.apply_funding_activation(gen, id_owned, stay_on_payfrom, origin, src, result));
    });
}

/// Apply a finished [`activate_funding_wallet`] scan on the shell thread.
/// A result for a superseded/cancelled activation (stale generation) is
/// dropped; one that lands after the user left the screen still caches the
/// wallet's balance but never activates the wallet or navigates.
pub fn apply_funding_activation(
    &mut self,
    gen: u64,
    id: String,
    stay_on_payfrom: bool,
    origin: Route,
    src: FundingSource,
    result: Result<app_core::funding::FundingScan, (bool, String)>,
) {
    let st = self;
    if st.funding_act.as_ref().map(|a| a.gen) != Some(gen) {
        println!("cb: funding-wallet scan stale-drop");
        return;
    }
    st.funding_act = None;
    st.view.funding_wallet_screen.funding_busy = false;
    let id = id.as_str();
    let Some(idx) = st.funding_wallets.iter().position(|fw| fw.id == id) else {
        st.view.ui.status = "".into();
        return;
    };
    let still_here = st.view.ui.screen == origin;
    match result {
        Ok(scan) if !still_here => {
            st.funding_wallets[idx].balance = scan.utxos.iter().map(|c| c.value).sum();
            st.funding_wallets[idx].coins = scan.utxos.len();
            st.funding_wallets[idx].scanned = true;
            st.funding_wallets[idx].next_change_index = scan.next_change_index;
            st.save_funding_wallets();
            st.view.ui.status = "".into();
        }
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
            if stay_on_payfrom || st.view.ui.funding_return != Route::Sweep {
                st.choose_used_wallet_coins();
            }
            // The send form says it in its cost line.
            let says = empty && (stay_on_payfrom || st.view.ui.funding_return != Route::Sweep);
            st.view.ui.status = if says { "wallet has no spendable coins yet".to_string() } else { String::new() }.into();
            if stay_on_payfrom {
                st.view.ui.fund_external = true;
                st.view.ui.spend_from_wallet = false;
                let label = st.funding_wallets[idx].label.clone();
                st.view.ui.pay_from = format!("wallet:{id}").into();
                st.view.compose.pay_from_label = label.clone().into();
                st.view.ui.pay_from_balance = format!("{} sats", commas(st.funding_wallets[idx].balance)).into();
                println!("cb: pay-from wallet:{label}");
                st.refresh_compose();
                st.refresh_funding_list(); // the panel shows what was just chosen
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
        Err((_, _)) if !still_here => {
            st.view.ui.status = "".into();
        }
        Err((true, e)) => {
            println!("cb: funding-wallet scan err={e}");
            st.view.ui.status = format!("scan failed: {}", st.request_failed(&e)).into();
        }
        Err((false, e)) => {
            st.view.ui.status = st.request_failed(&e).into();
        }
    }
}

/// The active external wallet is put to use for a note: every coin it has is
/// chosen, the one place that does so. Coins already chosen from it stay chosen,
/// less the ones that are gone. Until then the notebook, the spending wallet or
/// another external wallet paid; it no longer does. Written into `mixed_selected`, which the panel, the
/// verdict, the change default (this wallet's own change address) and the build
/// read. A sweep has no such choice.
pub fn choose_used_wallet_coins(&mut self) {
    let Some(id) = self.active_funding_id.clone() else { return };
    let source = format!("wallet:{id}");
    let chosen = self.mixed_coins_for(&source);
    let coins: Vec<(String, u32)> = self
        .funding_coins
        .iter()
        .map(|c| (c.txid.clone(), c.vout))
        .filter(|c| chosen.is_empty() || chosen.contains(c))
        .collect();
    self.payfrom_pick_gone = (!chosen.is_empty() && coins.is_empty()).then_some(id);
    if matches!(self.payfrom_active_source.as_str(), "notebook" | "spending") {
        let paid = self.payfrom_active_source.clone();
        self.mixed_sync_source(&paid, &[]);
    }
    // One external wallet can pay for a note, and this is the one asked for.
    self.mixed_selected.retain(|(s, ..)| !s.starts_with("wallet:"));
    self.mixed_sync_source(&source, &coins);
    self.payfrom_active_source = source;
    self.selected_coins = coins;
}

/// If `text` is a UR account/descriptor export (BCR crypto-account etc.),
/// decode it, save every supported descriptor as a funding wallet, and show the
/// manager list. Returns true if the input was a UR (handled — possibly with an
/// error message); false to fall through to plain descriptor handling.
pub fn try_import_ur_account(&mut self, text: &str) -> bool {
    let st = self;
    let t = text.trim();
    if !is_ur(t) {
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
            st.save_funding_descriptors(&ds);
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

/// Put `fw` in the list unless it is there already, under any spelling
/// ([`FundingWallet::find_saved`]). Returns the id to go on with (the saved
/// entry's own) and whether it is new. The one place that adds an external
/// wallet; the caller saves the list.
pub(crate) fn add_to_funding_wallets(&mut self, fw: FundingWallet) -> (String, bool) {
    if let Some(saved) = fw.find_saved(&self.funding_wallets, self.network) {
        return (saved.id.clone(), false);
    }
    let id = fw.id.clone();
    self.funding_wallets.push(fw);
    (id, true)
}

/// Create + persist a funding wallet for each descriptor that is not in the
/// list yet, refresh the manager list, show it, and say what was added. Shared
/// by UR account import and multi-descriptor wallet files — the user then picks
/// which one to use from the list. A wallet written in two ways counts once.
pub fn save_funding_descriptors(&mut self, descriptors: &[impl AsRef<str>]) {
    let st = self;
    let net = st.network;
    let mut added = 0;
    let mut found = std::collections::BTreeSet::new();
    for d in descriptors {
        if let Ok(fw) = FundingWallet::create(d.as_ref(), "", net) {
            let (id, new) = st.add_to_funding_wallets(fw);
            found.insert(id);
            added += usize::from(new);
        }
    }
    if added > 0 {
        st.save_funding_wallets();
    }
    st.refresh_funding_list();
    st.view.ui.screen = Route::FundingWallets;
    st.view.ui.status = import_summary(added, found.len()).into();
}
}

impl State {
pub fn on_add_funding_wallet(&mut self) {
        // A fresh add screen never inherits an earlier scan's busy state.
        self.funding_act = None;
        self.view.funding_wallet_screen.funding_busy = false;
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
        // Nothing of it stays chosen for the note being written.
        self.mixed_sync_source(&format!("wallet:{id}"), &[]);
        self.payfrom_wallet_coins.remove(&id);
        self.payfrom_pick_gone.take_if(|gone| *gone == id);
        self.save_funding_wallets();
        self.refresh_compose();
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
        // A second tap while a refresh is running is ignored.
        if self.refresh_scan.is_some() {
            return;
        }
        self.view.ui.status = "scanning…".into();
        let creds = self.core_rpc_creds_for(&base, net);
        self.refresh_scan_gen += 1;
        let gen = self.refresh_scan_gen;
        let origin = self.view.ui.screen;
        self.refresh_scan = Some(FundingActivation { gen, id: id.clone(), origin });
        self.refresh_funding_list();
        let poster = self.poster.clone();
        // Worker + `post` back, same shape as `activate_funding_wallet`.
        std::thread::spawn(move || {
            let _net_guard = NetOpGuard::new(poster.clone());
            let result = open_client(&base, net, creds)
                .and_then(|client| client.scan_funding(&src, 20))
                .map_err(|e| format!("{e}"));
            post(&poster, move |st| st.apply_funding_refresh(gen, id, result));
        });
    }

/// Apply a finished [`on_refresh_funding_wallet`] scan (stale generation dropped).
pub fn apply_funding_refresh(&mut self, gen: u64, id: String, result: Result<app_core::funding::FundingScan, String>) {
        if self.refresh_scan.as_ref().map(|a| a.gen) != Some(gen) {
            println!("cb: funding-wallet refresh stale-drop");
            return;
        }
        let origin = self.refresh_scan.take().map(|a| a.origin);
        let still_here = origin == Some(self.view.ui.screen);
        self.view.ui.status = "".into();
        if let Some(idx) = self.funding_wallets.iter().position(|fw| fw.id == id.as_str()) {
            match result {
                Ok(scan) => {
                    self.funding_wallets[idx].balance = scan.utxos.iter().map(|c| c.value).sum();
                    self.funding_wallets[idx].coins = scan.utxos.len();
                    self.funding_wallets[idx].scanned = true;
                    self.funding_wallets[idx].next_change_index = scan.next_change_index;
                    self.save_funding_wallets();
                }
                Err(e) => {
                    println!("cb: funding-wallet refresh err={e}");
                    if still_here {
                        self.view.ui.status = format!("scan failed: {}", self.request_failed(&e)).into();
                    }
                }
            }
        }
        self.refresh_funding_list();
    }

pub fn on_fund_rename_start(&mut self, id: String, label: String) {
        self.view.modals.fund_rename_input = label.into();
        self.view.ui.fund_rename_id = id.into();
    }
}

/// What a wallet-export import says: how many wallets it added, and plainly
/// when every one was already in the list (a repeat scan added nothing).
/// `found` counts the wallets in it, not their spellings, and only those that
/// can be used: a file of refused ones (with a script tree) has none.
pub(crate) fn import_summary(added: usize, found: usize) -> String {
    match (added, found) {
        (0, 0) => "No wallet that can be used here was found.".into(),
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
        assert_eq!(import_summary(0, 0), "No wallet that can be used here was found.");
        assert_eq!(import_summary(0, 1), "That wallet is already in your list.");
        assert_eq!(import_summary(0, 3), "Those wallets are already in your list.");
        assert_eq!(import_summary(1, 1), "Added 1 wallet.");
        assert_eq!(import_summary(2, 3), "Added 2 wallets.");
        for (a, f) in [(0, 1), (0, 2), (1, 1), (2, 2)] {
            assert!(!import_summary(a, f).contains("0 "), "{a}/{f}");
        }
    }
}
