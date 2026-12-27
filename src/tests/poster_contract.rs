//! `State.poster` is how worker threads wake the UI thread. `State` is built
//! before the window exists, so it starts detached; `run()` must attach it,
//! or no worker result ever reaches the screen.

use crate::pending::{slint_poster, Poster};
use crate::AppWindow;
use slint::ComponentHandle;

#[test]
fn run_attaches_the_poster_right_after_creating_the_window() {
    let src = include_str!("../lib.rs");
    let run = src.find("pub fn run(").or_else(|| src.find("fn run(")).expect("run()");
    let body = &src[run..];
    let window = body.find("AppWindow::new()").expect("run() creates the window");
    let attach = body
        .find(".poster = pending::slint_poster(window.as_weak())")
        .expect("run() must attach State.poster to the window");
    assert!(attach > window, "the poster is attached after the window exists");
    let between = &body[window..attach];
    assert!(
        !between.contains("refresh_async") && !between.contains("Timer"),
        "nothing may start work between creating the window and attaching the poster"
    );
}

#[test]
fn a_poster_built_from_a_window_is_attached_and_a_detached_one_is_not() {
    i_slint_backend_testing::init_no_event_loop();
    let app = AppWindow::new().expect("window");
    assert!(slint_poster(app.as_weak()).is_attached());
    assert!(!Poster::detached().is_attached());
}

/// A code of another type must not end or block the scan of an account.
#[test]
fn the_slint_account_scan_takes_account_codes_only() {
    let lib = include_str!("../lib.rs");
    assert!(lib.contains("UrDecoder::for_accounts()") && !lib.contains("ur::UrDecoder::new()"));
}
