//! The Pay-from header-tap wallet scan, the External wallets "Refresh
//! balance" scan and the watch-mode bump fetch run OFF the shell thread
//! (2026-12-17, same class of freeze as `funding_activation_tests`): the
//! status and busy flag show before the result, a duplicate tap is ignored,
//! and a stale or left-behind result never navigates or opens a dialog.

use super::funding_activation_tests::{slow_node, state_with_wallet, LOCK};
use super::*;
use crate::Route;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

fn drain_while(st: &mut State, busy: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while busy(st) && Instant::now() < deadline {
        st.drain_pending(&mut |_| {}, &mut |_| {});
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn payfrom_header_tap_shows_status_and_busy_first_and_ignores_a_second_tap() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = slow_node();
    let (mut st, id) = state_with_wallet(&url);
    st.view.ui.screen = Route::PayFrom;
    let t0 = Instant::now();
    st.payfrom_scan_wallet_for_display(&id);
    assert!(t0.elapsed() < Duration::from_secs(2), "the header tap blocked the shell thread");
    assert_eq!(st.view.ui.status.as_str(), "scanning funding wallet…");
    assert!(st.view.ui.funding_wallets[0].busy, "busy flag not set");
    let gen = st.payfrom_scan_gen;
    st.payfrom_scan_wallet_for_display(&id);
    assert_eq!(st.payfrom_scan_gen, gen, "a duplicate tap started a second scan");
    release.store(true, Ordering::SeqCst);
    drain_while(&mut st, |s| s.payfrom_scan.is_some());
    assert!(st.payfrom_scan.is_none());
    assert!(!st.view.ui.funding_wallets[0].busy);
    assert!(st.view.ui.status.as_str().starts_with("scan failed"), "status: {}", st.view.ui.status);
    assert_eq!(st.view.ui.screen, Route::PayFrom);
}

#[test]
fn payfrom_result_after_leaving_is_quiet_and_a_stale_one_is_dropped() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, id) = state_with_wallet("http://127.0.0.1:1");
    st.view.ui.screen = Route::PayFrom;
    st.payfrom_scan = Some(FundingActivation { gen: 3, id: id.clone(), origin: Route::PayFrom });
    st.view.ui.screen = Route::Compose;
    st.apply_payfrom_wallet_scan(3, id.clone(), Err("boom".into()));
    assert_eq!(st.view.ui.screen, Route::Compose);
    assert_eq!(st.view.ui.status.as_str(), "");
    st.payfrom_scan = Some(FundingActivation { gen: 9, id: id.clone(), origin: Route::PayFrom });
    st.apply_payfrom_wallet_scan(3, id, Err("boom".into()));
    assert!(st.payfrom_scan.is_some(), "a stale result cleared the newer scan");
}

#[test]
fn refresh_shows_status_and_busy_first_and_ignores_a_second_tap() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = slow_node();
    let (mut st, id) = state_with_wallet(&url);
    st.view.ui.screen = Route::FundingWallets;
    let t0 = Instant::now();
    st.on_refresh_funding_wallet(id.clone());
    assert!(t0.elapsed() < Duration::from_secs(2), "the refresh blocked the shell thread");
    assert_eq!(st.view.ui.status.as_str(), "scanning…");
    assert!(st.view.ui.funding_wallets[0].busy, "busy flag not set");
    let gen = st.refresh_scan_gen;
    st.on_refresh_funding_wallet(id);
    assert_eq!(st.refresh_scan_gen, gen, "a duplicate tap started a second scan");
    release.store(true, Ordering::SeqCst);
    drain_while(&mut st, |s| s.refresh_scan.is_some());
    assert!(!st.view.ui.funding_wallets[0].busy);
    assert!(st.view.ui.status.as_str().starts_with("scan failed"), "status: {}", st.view.ui.status);
}

#[test]
fn refresh_stale_generation_is_dropped() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, id) = state_with_wallet("http://127.0.0.1:1");
    st.refresh_scan = Some(FundingActivation { gen: 6, id: id.clone(), origin: Route::FundingWallets });
    st.apply_funding_refresh(5, id, Err("x".into()));
    assert!(st.refresh_scan.is_some());
}

#[test]
fn bump_fetch_result_after_leaving_activity_opens_no_dialog_and_clears_busy() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, _id) = state_with_wallet("http://127.0.0.1:1");
    st.bump_fetch = Some((4, "r".into()));
    st.act_pending_ref = Some("r".into());
    st.view.ui.screen = Route::Settings;
    st.apply_watch_bump_fetch(4, "r".into(), true, Ok(("aa".repeat(32), vec![], vec![], false)));
    assert!(st.bump_fetch.is_none());
    assert!(st.act_pending_ref.is_none());
    assert!(!st.view.ui.show_bump_dialog);
    // stale generation: nothing changes
    st.bump_fetch = Some((8, "r".into()));
    st.act_pending_ref = Some("r".into());
    st.apply_watch_bump_fetch(4, "r".into(), true, Err("x".into()));
    assert!(st.bump_fetch.is_some() && st.act_pending_ref.is_some());
}
