//! `Ui.nav-back` wiring (Slint callback that returns a bool).

use crate::*;

/// Register `Ui.nav-back` (hand-wired: it returns a bool to Slint).
/// Re-entrancy: both Slint callers (the key handler and the
/// `changed nav-back-nonce` observer) run from the event loop, not under a
/// State borrow. If a borrow is ever outstanding (a handler parked in a
/// nested modal loop) the press is dropped and swallowed (true, never
/// retried; see the `Err` arm).
/// The key handler calls `Ui.back-logged(handled, Ui.screen)` right after,
/// so `sync_out` runs before this returns.
pub(crate) fn wire_nav_back(
    window: &AppWindow,
    st: &Rc<RefCell<State>>,
    scan_cancel: &Arc<std::sync::atomic::AtomicBool>,
) {
    let weak = window.as_weak();
    let sc = scan_cancel.clone();
    let st = st.clone();
    window.global::<Ui>().on_nav_back(move || {
        let w = weak.unwrap();
        match st.try_borrow_mut() {
            Ok(mut s) => {
                s.sync_in(&w);
                let handled = s.nav_back(&sc, &mut |s: &mut State| {
                    s.sync_out(&w);
                    s.sync_in(&w);
                });
                s.sync_out(&w);
                handled
            }
            // State is borrowed: a handler is parked in a nested modal loop
            // (e.g. a native file dialog). Drop the press: no retry and no
            // timer, because a deferred retry would spin the UI thread until
            // the dialog closes and then fire a stale back navigation.
            // Swallow (true), never false, which would let Android finish
            // the activity while the dialog is up.
            Err(_) => true,
        }
    });
}
