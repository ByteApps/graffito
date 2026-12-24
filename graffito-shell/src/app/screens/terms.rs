//! Screen.terms — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
pub fn on_accept_terms(&mut self) {
        self.terms_accepted = true;
        self.save_config();
        // `target` stays the old int purely for the log line below, which is
        // NOT part of U2's log-contract change (only `cb: sys-back` is) —
        // `target_screen` is the real Screen value passed to the window.
        // A wallet stays open while it is locked.
        let open = self.has_material() || self.ident.is_some();
        let target = if open { 17 } else { 0 };
        let target_screen = if open { Route::Notebooks } else { Route::Onboarding };
        self.view.ui.terms_accept_mode = false;
        self.view.ui.screen = target_screen;
        println!("cb: accept-terms target={target}");
    }
}
