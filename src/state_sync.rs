//! The Slint side of `State`: mirroring the view into the window and back,
//! and draining the worker-result queue around those mirrors. `State`
//! itself lives in `graffito-shell`; these are the only operations on it
//! that name a toolkit type, so they are an extension trait here.

use crate::*;

pub(crate) trait StateSync {
    /// Before a handler body: re-read the UI-writable (`in-out`) properties
    /// into `view`, and copy them into `pushed` too, so a change that
    /// originated in the UI is not pushed back.
    fn sync_in(&mut self, w: &AppWindow);
    /// After a handler body: push every `view` field that differs from
    /// `pushed` into Slint, then record `view` as pushed, then perform the
    /// requested effects.
    fn sync_out(&mut self, w: &AppWindow);
    /// Re-read EVERYTHING from the window into both `view` and `pushed`, so
    /// they equal the live Slint state. Boot code still writes Slint
    /// directly, so this runs after it.
    fn resync_from_window(&mut self, w: &AppWindow);
    /// The ONE `Ui::apply-pending` trampoline target: runs every queued
    /// worker result in FIFO arrival order, each bracketed by
    /// `sync_in`/`sync_out` (and the net-busy dot likewise).
    fn apply_pending(&mut self, w: &AppWindow);
}

impl StateSync for State {
    fn sync_in(&mut self, w: &AppWindow) {
        shell_sync::pull_inout(w, &mut self.view);
        shell_sync::copy_inout(&self.view, &mut self.pushed);
    }

    fn sync_out(&mut self, w: &AppWindow) {
        // The Slint app has no driver `settle_screens`; enforce the Review
        // plaintext's lifetime here so both front ends clear it alike.
        self.settle_confirm_plaintext();
        // A quantum key that an erase may have left is said here too, and before
        // the flags, which read the status.
        self.settle_left_quantum_key();
        // `push` records each field it writes into `pushed`, so unchanged
        // values (incl. secrets) are never re-cloned.
        self.refresh_status_flags();
        // The create guard's published flag and copy, as the driver's
        // `settle_screens` does for the native apps.
        self.settle_create_guard();
        shell_sync::push(w, &mut self.pushed, &self.view);
        for effect in std::mem::take(&mut self.effects) {
            effects::perform(w, effect);
        }
    }

    fn resync_from_window(&mut self, w: &AppWindow) {
        self.view = shell_sync::pull_all(w);
        self.pushed = self.view.clone();
    }

    fn apply_pending(&mut self, w: &AppWindow) {
        self.drain_pending(&mut |s| s.sync_in(w), &mut |s| s.sync_out(w));
    }
}

/// Test-only: the old 5-argument `State::test_stub`, with the app's host.
#[cfg(test)]
pub(crate) trait StateTestExt {
    fn test_stub(
        network: Network,
        node_urls: HashMap<String, String>,
        explorers: HashMap<String, String>,
        core_rpc_save_creds: HashMap<String, bool>,
        core_rpc_session_creds: HashMap<String, (String, Zeroizing<String>)>,
    ) -> State;
}

#[cfg(test)]
impl StateTestExt for State {
    fn test_stub(
        network: Network,
        node_urls: HashMap<String, String>,
        explorers: HashMap<String, String>,
        core_rpc_save_creds: HashMap<String, bool>,
        core_rpc_session_creds: HashMap<String, (String, Zeroizing<String>)>,
    ) -> State {
        State::stub(
            Arc::new(platform::SlintHost),
            network,
            node_urls,
            explorers,
            core_rpc_save_creds,
            core_rpc_session_creds,
        )
    }
}
