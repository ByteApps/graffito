//! Screen.funding-wallet — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
/// Populate the funding screen's Notebook row balance. Cheap local
/// derivation only — callers that need fresh chain data call
/// [`refresh_async`]/[`spending_refresh_async`] first (the funding-refresh
/// callback does both).
pub fn update_funding_screen_ui(&mut self) {
    let st = self;
    st.view.pay_from.funding_notebook_balance = st.balance_text_for("notebook").into();
}

/// `cb: funding-refresh` — logged whenever a background scan the funding
/// screen's ↻ kicked off lands while screen 20 is still open. Notebook and
/// spending scan on independent worker threads (same pattern as
/// `on_refresh_coins`), so this may print twice per tap (once per source
/// landing) — each time with the freshest values known so far.
pub fn log_funding_refresh(&self) {
    let st = self;
    let notebook = st.store.as_ref().map(|s| s.balance()).unwrap_or(0);
    let spending = if st.spending_capable && st.store.as_ref().map(|s| s.spending.enabled).unwrap_or(false) {
        if st.spending_scanned {
            st.spending_coins.iter().map(|c| c.value).sum::<u64>().to_string()
        } else {
            "?".to_string()
        }
    } else {
        "off".to_string()
    };
    println!("cb: funding-refresh notebook={notebook} spending={spending}");
}
}

impl State {
pub fn on_funding_changed(&mut self, text: String) {
        let net = self.network;
        let t = text.trim();
        if t.is_empty() {
            self.view.funding_wallet_screen.funding_feedback = "".into();
            self.view.funding_wallet_screen.funding_valid = false;
            return;
        }
        if t.to_lowercase().starts_with("ur:") {
            self.view.funding_wallet_screen.funding_feedback = "Hardware-wallet export (UR) — press Save & use to import.".into();
            self.view.funding_wallet_screen.funding_valid = true;
            return;
        }
        match FundingSource::parse(&extract_descriptor(t), net) {
            Ok(src) => {
                let a0 = src.derive(0, 0).map(|d| d.address).unwrap_or_default();
                self.view.funding_wallet_screen.funding_feedback = format!("{} wallet · first address\n{a0}", src.kind.label()).into();
                self.view.funding_wallet_screen.funding_valid = true;
            }
            Err(e) => {
                self.view.funding_wallet_screen.funding_feedback = format!("{e}").into();
                self.view.funding_wallet_screen.funding_valid = false;
            }
        }
    }

pub fn on_funding_use(&mut self) {
        // A UR hardware-wallet export imports its account(s) into the list.
        let descriptor = self.view.funding_wallet_screen.funding_descriptor.clone();
        if self.try_import_ur_account(&descriptor) {
            return;
        }
        // Otherwise: validate the descriptor, save to the list if new, activate.
        let input = extract_descriptor(&self.view.funding_wallet_screen.funding_descriptor);
        let net = self.network;
        let wallet = match FundingWallet::create(&input, "", net) {
            Ok(fw) => fw,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        if !self.funding_wallets.iter().any(|x| x.id == wallet.id) {
            self.funding_wallets.push(wallet.clone());
            self.save_funding_wallets();
        }
        self.activate_funding_wallet(&wallet.id);
    }

pub fn on_funding_file(&mut self) {
        let picked = self
            .host
            .pick_file(&[("Descriptor / wallet export", &["txt", "json", "desc", "ur"])], false)
            .and_then(|f| f.map(|f| f.into_text()).transpose());
        if let Some(read) = picked.transpose() {
            match read {
                Ok(content) => {
                    if self.try_import_ur_account(&content) {
                        return;
                    }
                    // A wallet-export file can list several script-type descriptors.
                    let descs = extract_all_descriptors(&content);
                    if descs.len() > 1 {
                        let added = self.save_funding_descriptors(&descs);
                        self.view.ui.status = format!("imported {added} wallet(self) from file — pick one").into();
                    } else {
                        let d = descs.into_iter().next().unwrap_or_default();
                        self.view.funding_wallet_screen.funding_descriptor = d.clone().into();
                        // U4: direct call — on_funding_changed is a method
                        // now, so invoking it via Slint would re-enter this
                        // same &mut self borrow synchronously.
                        self.on_funding_changed(d.into());
                    }
                }
                Err(e) => self.view.ui.status = format!("read failed: {e}").into(),
            }
        }
    }
}
