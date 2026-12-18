//! `refresh_fees_price` runs OFF the shell thread (2026-12-17, last
//! tap-reachable network call: opening Compose froze up to 30 s on a slow
//! network). Opening a fee screen returns at once; every money action that
//! prices off the rates is gated until they land (or the user types a custom
//! rate); landing re-derives the tier rates and repaints; a failed fetch says
//! so plainly and keeps the gate closed.

use super::funding_activation_tests::{slow_node, state_with_wallet, LOCK};
use super::*;
use crate::Route;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Holds every request until `release`, then answers the Esplora fee/price
/// routes with real figures (fastest 9, hour 4, economy 2 sat/vB).
pub(super) fn fee_node() -> (String, Arc<AtomicBool>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let release = Arc::new(AtomicBool::new(false));
    let r = release.clone();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut c) = conn else { break };
            let r = r.clone();
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let n = c.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let deadline = Instant::now() + Duration::from_secs(20);
                while !r.load(Ordering::SeqCst) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                let body = if req.contains("/v1/fees/recommended") {
                    r#"{"fastestFee":9,"halfHourFee":6,"hourFee":4,"economyFee":2,"minimumFee":1}"#
                } else {
                    r#"{"USD":50000}"#
                };
                let _ = write!(
                    c,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    (url, release)
}

fn drain_while(st: &mut State, busy: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while busy(st) && Instant::now() < deadline {
        st.drain_pending(&mut |_| {}, &mut |_| {});
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn opening_a_fee_screen_returns_at_once_and_money_actions_wait_for_the_rates() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = fee_node();
    let (mut st, _id) = state_with_wallet(&url);
    st.view.ui.screen = Route::Compose;
    st.view.compose.fee_tier = 1;
    st.view.compose.rate_text = "1".into();
    let t0 = Instant::now();
    st.refresh_fees_price();
    assert!(t0.elapsed() < Duration::from_secs(2), "opening a fee screen blocked the shell thread");
    assert!(st.fees_inflight.is_some());
    assert!(st.fees.is_none());
    // A second open while the first is in flight is coalesced.
    let gen = st.fees_fetch_gen;
    st.refresh_fees_price();
    assert_eq!(st.fees_fetch_gen, gen, "a duplicate open started a second fetch");
    // The UI gate is up, and every money action refuses with a plain status.
    st.update_fees_gate();
    assert!(st.view.ui.fees_pending);
    st.on_compose_send();
    assert_eq!(st.view.ui.status.as_str(), "loading fee rates — one moment");
    st.on_spending_compose_send();
    assert_eq!(st.view.ui.status.as_str(), "loading fee rates — one moment");
    st.on_compose_send_mixed();
    st.view.ui.screen = Route::Sweep;
    st.on_sweep_send();
    assert_eq!(st.view.ui.status.as_str(), "loading fee rates — one moment");
    st.view.ui.screen = Route::Coins;
    st.view.ui.status = "".into();
    st.on_spending_consolidate_open();
    assert_eq!(st.view.ui.status.as_str(), "loading fee rates — one moment");
    // The rates land: tier-derived rates are re-stamped, the gate opens.
    st.view.ui.screen = Route::Compose;
    st.view.sweep.sweep_tier = 0;
    release.store(true, Ordering::SeqCst);
    drain_while(&mut st, |s| s.fees_inflight.is_some());
    assert!(st.fees.is_some());
    assert_eq!(st.usd, Some(50_000.0));
    assert_eq!(st.view.compose.rate_text.as_str(), "4", "normal tier = the fetched hour rate");
    assert_eq!(st.view.sweep.sweep_rate_text.as_str(), "2", "economy tier = the fetched economy rate");
    st.update_fees_gate();
    assert!(!st.view.ui.fees_pending);
    assert!(!st.fees_gate_refuses("test"));
}

#[test]
fn a_custom_rate_needs_no_fetch() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, _id) = state_with_wallet("http://127.0.0.1:1");
    assert!(st.fees.is_none());
    st.view.ui.screen = Route::Compose;
    st.view.compose.fee_tier = 1;
    assert!(st.fees_gate_blocks());
    st.view.compose.fee_tier = 3;
    st.view.compose.rate_text = "7".into();
    assert!(!st.fees_gate_blocks(), "a typed compose rate must not wait for the fetch");
    st.on_compose_send();
    assert_ne!(st.view.ui.status.as_str(), "loading fee rates — one moment");
    st.view.ui.screen = Route::Sweep;
    st.view.sweep.sweep_tier = 1;
    assert!(st.fees_gate_blocks());
    st.view.sweep.sweep_tier = 3;
    st.view.sweep.sweep_rate_text = "7".into();
    assert!(!st.fees_gate_blocks(), "a typed sweep rate must not wait for the fetch");
    // No node configured: nothing can be broadcast, so nothing is gated.
    st.node_urls.clear();
    st.view.sweep.sweep_tier = 1;
    assert!(!st.fees_gate_blocks());
}

#[test]
fn a_failed_fetch_says_so_and_keeps_money_actions_gated_until_a_retry_lands() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = slow_node(); // answers 500
    let (mut st, _id) = state_with_wallet(&url);
    st.view.ui.screen = Route::Compose;
    st.view.compose.fee_tier = 1;
    st.refresh_fees_price();
    release.store(true, Ordering::SeqCst);
    drain_while(&mut st, |s| s.fees_inflight.is_some());
    assert!(st.fees.is_none() && st.fees_failed);
    assert_eq!(st.view.ui.status.as_str(), "couldn't load fee rates — enter a custom rate or try again");
    assert!(st.fees_fetched_at.is_none(), "a failure must not stamp the cache");
    st.update_fees_gate();
    assert!(st.view.ui.fees_pending, "money actions must stay gated after a failed fetch");
    st.on_compose_send();
    assert_eq!(st.view.ui.status.as_str(), "couldn't load fee rates — enter a custom rate or try again");
    // The refused tap kicked a retry.
    assert!(st.fees_inflight.is_some(), "a refused money action did not retry the fetch");
    // Custom rate still works.
    st.view.compose.fee_tier = 3;
    st.view.compose.rate_text = "5".into();
    assert!(!st.fees_gate_blocks());
}

#[test]
fn a_stale_or_wrong_node_result_is_dropped() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, _id) = state_with_wallet("http://127.0.0.1:1");
    let ok = || FeesResult { fees: Ok(FeeRates { hour: 4.0, ..Default::default() }), usd: Ok(None) };
    st.fees_inflight = Some(5);
    st.apply_fees_result(4, "http://127.0.0.1:1".into(), Network::Regtest, ok());
    assert!(st.fees.is_none() && st.fees_inflight == Some(5), "a stale generation was applied");
    st.apply_fees_result(5, "http://other:1".into(), Network::Regtest, ok());
    assert!(st.fees.is_none() && st.fees_inflight.is_none(), "a result for another node was applied");
    st.fees_inflight = Some(6);
    st.apply_fees_result(6, "http://127.0.0.1:1".into(), Network::Regtest, ok());
    assert_eq!(st.fees.as_ref().map(|f| f.hour), Some(4.0));
}

#[test]
fn a_speed_up_asked_before_any_rate_opens_when_the_rates_land() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, _id) = state_with_wallet("http://127.0.0.1:1");
    st.view.ui.screen = Route::Activity;
    st.on_act_bump_open("r".into(), true);
    assert_eq!(st.bump_after_fees, Some(("r".into(), true, Route::Activity)));
    assert_eq!(st.view.ui.status.as_str(), "loading fee rates — one moment");
    assert!(!st.view.ui.show_bump_dialog);
    st.fees_inflight = Some(1);
    st.apply_fees_result(
        1,
        "http://127.0.0.1:1".into(),
        Network::Regtest,
        FeesResult { fees: Err("down".into()), usd: Err("down".into()) },
    );
    assert!(st.bump_after_fees.is_none());
    assert_eq!(st.view.ui.status.as_str(), "couldn't load fee rates — try Speed up again");
    assert!(!st.view.ui.show_bump_dialog);
}
