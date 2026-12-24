//! Screen.pay-from — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
pub fn on_toggle_coin(&mut self, source: String, outpoint: String) {
        let source = source.to_string();
        let op = outpoint.as_str();
        if let Some((txid, vout)) = op.rsplit_once(':') {
            if let Ok(vout) = vout.parse::<u32>() {
                // Taproot CHANGE-chain coins (unit 5, see
                // `../plans/PLAN-graffito-app-taproot-change.md`) render folded
                // into the "notebook" panel (`payfrom_panel_coins`), so the
                // slint call site always passes source="notebook" for their
                // rows too — resolve the TRUE source from the outpoint
                // itself (globally unique) rather than trusting the caller,
                // so a change coin is tracked under its own "change" key.
                let source = if self.change_coins.iter().any(|c| c.txid == txid && c.vout == vout) {
                    "change".to_string()
                } else {
                    source
                };
                let mut coins = self.mixed_coins_for(&source);
                let key = (txid.to_string(), vout);
                if let Some(i) = coins.iter().position(|c| c == &key) {
                    coins.remove(i);
                } else {
                    coins.push(key);
                }
                self.mixed_sync_source(&source, &coins);
                if source.starts_with("wallet:") {
                    self.payfrom_pick_gone = None;
                }
                self.payfrom_manual = true; // explicit pick — CHANGE 5 stops re-defaulting it
                self.payfrom_active_source = source.clone();
                if source == "notebook" || source == "spending" {
                    self.selected_coins = coins.clone();
                    self.coins_overridden = true;
                    self.apply_pay_from(source.as_str());
                } else if let Some(id) = source.strip_prefix("wallet:") {
                    self.promote_wallet_active(id);
                }
                println!("cb: toggle-coin selected={}", coins.len());
                self.refresh_compose();
                self.update_payfrom_panels();
                self.refresh_funding_list();
            }
        }
    }

pub fn on_set_coin_strategy(&mut self, strategy: i32) {
        // 0 = fewest coins (largest-first), 1 = consolidate (smallest-first).
        // Re-applies the suggestion (clears any manual override).
        self.consolidate_coins = strategy == 1;
        self.coins_overridden = false;
        self.view.pay_from.coin_strategy = strategy;
        println!("cb: coin-strategy {}", if strategy == 1 { "consolidate" } else { "fewest" });
        self.refresh_compose();
    }

pub fn on_payfrom_expand(&mut self, source: String) {
        let key = source.to_string();
        match key.as_str() {
            "notebook" => {
                self.nb_expanded = !self.nb_expanded;
                self.view.pay_from.nb_expanded = self.nb_expanded;
                println!("cb: payfrom expand wallet=notebook expanded={}", self.nb_expanded);
            }
            "spending" => {
                self.sp_expanded = !self.sp_expanded;
                self.view.pay_from.sp_expanded = self.sp_expanded;
                println!("cb: payfrom expand wallet=spending expanded={}", self.sp_expanded);
                if self.sp_expanded && !self.spending_scanned {
                    self.spending_refresh_async();
                }
            }
            _ => {
                let collapsing = self.payfrom_expanded_source == key;
                self.payfrom_expanded_source = if collapsing { String::new() } else { key.clone() };
                self.view.ui.payfrom_expanded_source = self.payfrom_expanded_source.clone().into();
                println!("cb: payfrom expand wallet={key} expanded={}", !collapsing);
                if !collapsing {
                    if let Some(id) = key.strip_prefix("wallet:") {
                        self.payfrom_scan_wallet_for_display(id);
                    }
                }
            }
        }
        self.update_payfrom_panels();
        self.refresh_funding_list();
    }

/// Scan one external wallet again and show its coins in its panel. An unknown
/// id does nothing. The rest is [`State::start_payfrom_scan`].
pub fn on_rescan_wallet(&mut self, id: String) {
        if !self.funding_wallets.iter().any(|fw| fw.id == id) {
            return;
        }
        println!("cb: payfrom rescan-wallet");
        self.start_payfrom_scan(&id);
    }

pub fn on_funding_refresh(&mut self) {
        self.refresh_async();
        if self.spending_capable && self.store.as_ref().map(|st| st.spending.enabled).unwrap_or(false) {
            self.spending_refresh_async();
        }
    }
}
