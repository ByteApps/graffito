//! Slint side of the worker-result queue: the `Poster` wake-up that
//! invokes `Ui::apply-pending`, the busy-retry timer and the window-taking
//! `apply_pending`. The queue itself lives in `graffito-shell`.

use crate::*;
pub(crate) use graffito_shell::app::pending::*;

/// The Slint front end's [`Poster`]: wakes the UI thread through the
/// window's `Weak` and `upgrade_in_event_loop`, invoking `Ui::apply-pending`.
/// A dead window makes the wake a no-op, exactly as before.
pub(crate) fn slint_poster(weak: slint::Weak<AppWindow>) -> Poster {
    // `Weak` is `Send` but not `Sync`; the lock makes the closure `Sync`.
    let weak = std::sync::Mutex::new(weak);
    Poster::new(Arc::new(move || {
        let weak = weak.lock().expect("poster weak").clone();
        let _ = weak.upgrade_in_event_loop(|w| w.global::<Ui>().invoke_apply_pending());
    }))
}

/// [`post`] for adapter code that holds the window's `Weak` rather than a
/// [`Poster`] (the scan workers wired in `run()`).
pub(crate) fn post_via(weak: &slint::Weak<AppWindow>, job: impl FnOnce(&mut State) + Send + 'static) {
    post(&slint_poster(weak.clone()), job)
}

/// True while a retry timer for a busy-`State` apply is already scheduled.
pub(crate) static RETRY_SCHEDULED: AtomicBool = AtomicBool::new(false);

/// The `Ui::apply-pending` callback body. Unlike the `cb!` wrapper it uses
/// `try_borrow_mut`: a handler parked in a nested modal loop (a native file
/// dialog) still holds the `State` borrow, and a worker-thread net-busy
/// transition must not panic there. On failure NOTHING is consumed — jobs
/// stay in [`QUEUE`], [`NET_BUSY_PENDING`] stays set — and a ~50 ms
/// single-shot timer retries (one at a time, so no hot spin and no pile-up).
pub(crate) fn apply_pending_try(st: &std::rc::Rc<std::cell::RefCell<State>>, weak: &slint::Weak<AppWindow>) {
    let Some(w) = weak.upgrade() else { return };
    match st.try_borrow_mut() {
        Ok(mut s) => {
            s.sync_in(&w);
            s.apply_pending(&w);
            s.sync_out(&w);
        }
        Err(_) => {
            if work_pending() && !RETRY_SCHEDULED.swap(true, Ordering::SeqCst) {
                let st = st.clone();
                let weak = weak.clone();
                slint::Timer::single_shot(std::time::Duration::from_millis(50), move || {
                    RETRY_SCHEDULED.store(false, Ordering::SeqCst);
                    apply_pending_try(&st, &weak);
                });
            }
        }
    }
}

