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
    // The gate stays CLOSED (money actions refuse below) but the UI button is
    // tappable: a disabled one could never reach the refusal that retries.
    assert!(st.fees_gate_blocks(), "money actions must stay gated after a failed fetch");
    assert!(!st.view.ui.fees_pending, "a failed fetch must leave the button tappable so a tap can retry");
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

/// Answers the Esplora fee route with a node that has NO estimate (all-zero
/// tiers, what an Esplora-shaped server returns for a fresh node).
fn empty_estimate_node() -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut c) = conn else { break };
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let n = c.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let body = if req.contains("/v1/fees/recommended") {
                    r#"{"fastestFee":0,"halfHourFee":0,"hourFee":0,"economyFee":0,"minimumFee":0}"#
                } else {
                    r#"{}"#
                };
                let _ = write!(
                    c,
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    url
}

#[test]
fn a_node_with_no_fee_estimate_means_the_minimum_rate_known_not_a_gate() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let url = empty_estimate_node();
    let (mut st, _id) = state_with_wallet(&url);
    st.view.ui.screen = Route::Coins;
    st.view.compose.fee_tier = 1;
    st.refresh_fees_price();
    drain_while(&mut st, |s| s.fees_inflight.is_some());
    assert!(!st.fees_failed, "an ANSWER with no estimate is not a failed fetch");
    let f = st.fees.clone().expect("fees are KNOWN after an answer with no estimates");
    assert_eq!((f.fastest, f.half_hour, f.hour, f.economy), (MIN_RELAY_SAT_VB, MIN_RELAY_SAT_VB, MIN_RELAY_SAT_VB, MIN_RELAY_SAT_VB));
    assert!(st.fees_no_estimate);
    assert!(!st.fees_gate_blocks(), "no estimate must not gate money actions");
    st.update_fees_gate();
    assert!(!st.view.ui.fees_pending);
    assert_eq!(st.view.ui.status.as_str(), FEES_NO_ESTIMATE_STATUS);
    assert!(!st.fees_gate_refuses("test"));
    // Consolidate proceeds past the fee gate (it stops later, on its own
    // preconditions — never on the rates).
    st.view.ui.status = "".into();
    st.on_spending_consolidate_open();
    assert!(
        !st.view.ui.status.as_str().contains("fee rates"),
        "consolidate was refused for fees: {:?}",
        st.view.ui.status.as_str()
    );
    // The tier-derived rate is the minimum, shown as such.
    st.view.ui.screen = Route::Compose;
    st.fees_landed();
    assert_eq!(st.view.compose.rate_text.as_str(), "1");
}

#[test]
fn a_real_estimate_clears_the_no_estimate_status() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, _id) = state_with_wallet("http://127.0.0.1:1");
    st.view.ui.screen = Route::Coins;
    st.fees_inflight = Some(1);
    st.apply_fees_result(1, "http://127.0.0.1:1".into(), Network::Regtest, FeesResult { fees: Ok(FeeRates::default()), usd: Ok(None) });
    assert_eq!(st.view.ui.status.as_str(), FEES_NO_ESTIMATE_STATUS);
    st.fees_inflight = Some(2);
    st.apply_fees_result(2, "http://127.0.0.1:1".into(), Network::Regtest, FeesResult { fees: Ok(FeeRates { hour: 4.0, ..Default::default() }), usd: Ok(None) });
    assert!(!st.fees_no_estimate);
    assert_eq!(st.view.ui.status.as_str(), "");
}

#[test]
fn a_lost_fetch_does_not_wedge_the_gate_forever() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, _id) = state_with_wallet("http://127.0.0.1:1");
    st.fees_inflight = Some(9);
    st.fees_inflight_since = Some(Instant::now() - FEES_FETCH_DEADLINE - Duration::from_secs(1));
    st.refresh_fees_price();
    assert!(st.fees_inflight.is_some() && st.fees_inflight != Some(9), "an abandoned fetch was not replaced");
    // A late result of the abandoned generation is dropped.
    st.apply_fees_result(9, "http://127.0.0.1:1".into(), Network::Regtest, FeesResult { fees: Ok(FeeRates { hour: 4.0, ..Default::default() }), usd: Ok(None) });
    assert!(st.fees.is_none());
}

/// Found on the emulator (2026-12-18, WaveFiveARealModeTest): once the user
/// sets a node, nothing started a fee fetch (screens only prefetch on open,
/// and the disabled Combine button could not tap the retry), so the gate
/// stayed closed. A waiting gate now starts the fetch itself.
#[test]
fn setting_a_node_starts_the_fee_fetch_without_any_screen_open() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = fee_node();
    let (mut st, _id) = state_with_wallet(&url);
    st.view.ui.screen = Route::Coins;
    st.view.compose.fee_tier = 1;
    assert!(st.fees_inflight.is_none(), "no fetch before the gate looks");
    st.update_fees_gate();
    assert!(st.fees_inflight.is_some(), "a waiting gate must start the fetch itself");
    assert!(st.view.ui.fees_pending);
    release.store(true, Ordering::SeqCst);
    drain_while(&mut st, |s| s.fees_inflight.is_some());
    st.update_fees_gate();
    assert_eq!(st.fees.as_ref().map(|f| f.hour), Some(4.0));
    assert!(!st.view.ui.fees_pending, "the gate opens once this node's rates land");
}

/// Switching node drops rates cached for the old one and fetches again; a
/// failed fetch is never retried in a loop (only on the user's tap).
#[test]
fn switching_node_drops_the_old_rates_and_a_failure_does_not_loop() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = fee_node();
    release.store(true, Ordering::SeqCst);
    let (mut st, _id) = state_with_wallet(&url);
    st.view.ui.screen = Route::Coins;
    st.view.compose.fee_tier = 1;
    st.update_fees_gate();
    drain_while(&mut st, |s| s.fees_inflight.is_some());
    assert!(st.fees.is_some());
    // Point the network at a node that refuses: the old rates must go.
    let (dead, dead_release) = slow_node();
    dead_release.store(true, Ordering::SeqCst); // answers 500 at once
    let net = st.network.as_str().to_string();
    st.node_urls.insert(net, dead);
    st.update_fees_gate();
    assert!(st.fees.is_none(), "rates from the previous node must not price this one");
    assert!(st.fees_inflight.is_some(), "the new node's fetch starts at once");
    drain_while(&mut st, |s| s.fees_inflight.is_some());
    assert!(st.fees_failed);
    let gen = st.fees_fetch_gen;
    st.update_fees_gate();
    st.update_fees_gate();
    assert_eq!(st.fees_fetch_gen, gen, "a failed fetch must not retry on every publish");
}
