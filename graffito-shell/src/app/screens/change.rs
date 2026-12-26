//! Screen.change — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

/// A place for the change as `change_choice` names it.
fn place_key(place: &app_core::mixed::ChangeDefault) -> String {
    match place {
        app_core::mixed::ChangeDefault::Spending => "spending".to_string(),
        app_core::mixed::ChangeDefault::Notebook => "notebook".to_string(),
        app_core::mixed::ChangeDefault::Wallet(id) => format!("wallet:{id}"),
    }
}

impl State {
/// Where the change goes while nothing is picked:
/// `app_core::mixed::resolve_change_default` (Sal's rule: spending wallet
/// enabled + participating wins, else a single participating external
/// wallet, else the notebook).
fn default_change(&self) -> app_core::mixed::ChangeDefault {
    let st = self;
    let sources: std::collections::HashSet<&str> =
        st.mixed_selected.iter().map(|(s, _, _)| s.as_str()).collect();
    let spending_enabled =
        st.spending_capable && st.store.as_ref().map(|s| s.spending.enabled).unwrap_or(false);
    let spending_participates = sources.contains("spending") || st.payfrom_active_source == "spending";
    // Taproot-change unit 5: a "change" source key lands in this list too
    // (it's neither "notebook" nor "spending"), but `strip_prefix("wallet:")`
    // below always fails for it, so `only_external` correctly stays `None`
    // whenever change participates — resolve_change_default then falls back
    // to Notebook, same as a notebook coin would (both are this identity's
    // own coin; no code change needed here beyond this note).
    let non_notebook_spending: Vec<&str> =
        sources.iter().filter(|s| **s != "notebook" && **s != "spending").copied().collect();
    let only_external: Option<String> = if !sources.contains("notebook")
        && !sources.contains("spending")
        && non_notebook_spending.len() == 1
    {
        non_notebook_spending[0].strip_prefix("wallet:").map(String::from)
    } else {
        None
    };
    app_core::mixed::resolve_change_default(spending_enabled, spending_participates, only_external.as_deref())
}

/// The place Change names: an explicit pick this session (including "custom")
/// always wins; the default only applies while `change_choice` is unset.
pub(in crate::app) fn change_place(&self) -> String {
    if self.change_choice.is_empty() { place_key(&self.default_change()) } else { self.change_choice.clone() }
}

/// Recompute the Change screen/nav-row's resolved destination
/// ([`Self::change_place`]) and its default.
pub fn update_change_label(&mut self) {
    let st = self;
    let spending_enabled =
        st.spending_capable && st.store.as_ref().map(|s| s.spending.enabled).unwrap_or(false);
    let default = st.default_change();
    let default_str = place_key(&default);
    st.view.change.change_default_choice = default_str;
    let default_reason = match &default {
        app_core::mixed::ChangeDefault::Spending => "the spending wallet is paying".to_string(),
        app_core::mixed::ChangeDefault::Notebook => "no spending wallet enabled".to_string(),
        app_core::mixed::ChangeDefault::Wallet(id) => {
            let label = st
                .funding_wallets
                .iter()
                .find(|fw| &fw.id == id)
                .map(|fw| fw.label.clone())
                .unwrap_or_else(|| id.clone());
            format!("{label} is paying")
        }
    };
    st.view.change.change_default_reason = default_reason.into();
    let notebook_line = addr_short(&st.ident.as_ref().map(|i| i.address.clone()).unwrap_or_default());
    st.view.change.change_notebook_line = notebook_line.into();
    let spending_line = if st.spending_capable && spending_enabled {
        if let (Some(src), Some(store)) = (st.spending_source.as_ref(), st.store.as_ref()) {
            src.derive(1, store.spending.next_change)
                .ok()
                .map(|d| format!("{} · change #{}", addr_short(&d.address), store.spending.next_change))
                .unwrap_or_default()
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    st.view.change.change_spending_line = spending_line.into();
    let choice = st.change_place();
    st.view.ui.change_choice = choice.clone().into();

    let label = if choice == "spending" {
        "a fresh spending address".to_string()
    } else if choice == "notebook" {
        "your notebook address".to_string()
    } else if choice == "custom" {
        let addr = st.view.ui.change_address.to_string();
        if addr.trim().is_empty() {
            "custom address".to_string()
        } else {
            // Typed text: cut by characters, a byte can be the middle of one.
            format!("{}…", addr.chars().take(14).collect::<String>())
        }
    } else if let Some(id) = choice.strip_prefix("wallet:") {
        st.funding_wallets
            .iter()
            .find(|fw| fw.id == id)
            .map(|fw| format!("{} change", fw.label))
            .unwrap_or_else(|| "external wallet".to_string())
    } else {
        "your address".to_string()
    };
    st.view.ui.change_dest_label = label.into();
}
}

impl State {
pub fn on_change_pick(&mut self, choice: String) {
        println!("cb: change-pick {choice}");
        self.change_choice = choice.to_string();
        self.view.ui.change_choice = choice.clone().into();
        if choice.as_str() != "custom" {
            self.view.ui.change_address = "".into();
            self.view.change.change_error = "".into();
        }
        // Change has no Settings default — `update_change_label` computes
        // the app's own resolved default (spending/notebook/wallet:<id>)
        // fresh for the CURRENT selection, so it must run before this
        // comparison; "custom" never matches (an explicit address is
        // always a deviation from any resolved default).
        self.update_change_label();
        let is_default = choice.as_str() == self.view.change.change_default_choice.as_str();
        self.set_compose_override("change", choice.as_str(), is_default);
        self.refresh_compose();
        // Picked on Pay from, where Change is one section, the user stays there.
        if choice.as_str() != "custom" && self.view.ui.screen != Route::PayFrom {
            self.view.ui.screen = Route::Compose;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChangeAction, TestHost};
    use app_core::notes_core::Network;
    use std::collections::HashMap;
    use std::sync::Arc;

    /// The place opened last and the choice after a pick there.
    fn pick(from: Route, choice: &str) -> (Route, String) {
        let mut st =
            State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        st.view.ui.screen = from;
        st.dispatch_change(ChangeAction::ChangePick(choice.into()));
        (st.view.ui.screen, st.view.ui.change_choice.clone())
    }

    #[test]
    fn a_pick_on_pay_from_stays_there() {
        for choice in ["notebook", "spending", "custom"] {
            assert_eq!(pick(Route::PayFrom, choice), (Route::PayFrom, choice.to_string()));
        }
    }

    #[test]
    fn a_typed_address_with_other_letters_is_cut_between_them() {
        let mut st =
            State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        st.change_choice = "custom".into();
        st.view.ui.change_address = "bcrt1qqqqqqqqé🙂 and more".into();
        st.update_change_label();
        assert_eq!(st.view.ui.change_dest_label, "bcrt1qqqqqqqqé…");
    }

    /// The Change screen, and the short sheet over the note, as before.
    #[test]
    fn a_pick_elsewhere_goes_back_to_the_note() {
        assert_eq!(pick(Route::Change, "notebook").0, Route::Compose);
        assert_eq!(pick(Route::Change, "custom").0, Route::Change);
        assert_eq!(pick(Route::Compose, "spending").0, Route::Compose);
    }
}
