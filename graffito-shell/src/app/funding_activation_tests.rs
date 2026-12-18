//! `activate_funding_wallet` runs its scan OFF the shell thread (2026-12-17,
//! real-Pixel freeze on "Add external wallet" → Save): the status and busy
//! flag show before the result, a second Save is ignored, and a result that
//! arrives after the user left the screen (or for a stale generation) never
//! navigates them.

use super::*;
use crate::{Route, TestHost};
use app_core::funding::{FundingScan, FundingUtxo};
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TPUB: &str = "tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX";

pub(super) static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(7_000);

/// A node that holds every request until `release` flips, then answers 500.
pub(super) fn slow_node() -> (String, Arc<AtomicBool>) {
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
                let _ = c.read(&mut buf);
                let deadline = Instant::now() + Duration::from_secs(20);
                while !r.load(Ordering::SeqCst) && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                let _ = c.write_all(b"HTTP/1.1 500 Internal Server Error\r\ncontent-length: 4\r\nconnection: close\r\n\r\nboom");
            });
        }
    });
    (url, release)
}

pub(super) fn state_with_wallet(node: &str) -> (State, String) {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    st.poster = Poster::with_epoch(Arc::new(|| {}), EPOCH.fetch_add(1, Ordering::SeqCst));
    st.node_urls.insert(Network::Regtest.as_str().to_string(), node.to_string());
    let fw = FundingWallet::create(TPUB, "", Network::Regtest).expect("wallet");
    let id = fw.id.clone();
    st.funding_wallets.push(fw);
    st.data_dir = std::env::temp_dir().join(format!("graffito-fundact-{}-{}", std::process::id(), st.poster.epoch));
    std::fs::create_dir_all(&st.data_dir).unwrap();
    st.view.ui.screen = Route::FundingWallet;
    (st, id)
}

fn drain_until_idle(st: &mut State) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while st.funding_act.is_some() && Instant::now() < deadline {
        st.drain_pending(&mut |_| {}, &mut |_| {});
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn scan_with_coin() -> FundingScan {
    FundingScan {
        utxos: vec![FundingUtxo {
            txid: "aa".repeat(32),
            vout: 0,
            value: 12_345,
            address: String::new(),
            chain: 0,
            index: 0,
            confirmed: true,
        }],
        next_change_index: 3,
        used: vec![],
        next_receive_index: 1,
    }
}

#[test]
fn save_shows_status_and_busy_before_the_result_and_a_second_save_is_ignored() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = slow_node();
    let (mut st, id) = state_with_wallet(&url);
    let t0 = Instant::now();
    st.activate_funding_wallet(&id);
    assert!(t0.elapsed() < Duration::from_secs(2), "activate blocked the shell thread");
    assert_eq!(st.view.ui.status.as_str(), "scanning funding wallet…");
    assert!(st.view.funding_wallet_screen.funding_busy, "busy flag not set");
    let gen = st.funding_act_gen;
    st.activate_funding_wallet(&id);
    assert_eq!(st.funding_act_gen, gen, "a duplicate Save started a second scan");
    // Back works while the scan runs.
    st.view.ui.screen = Route::FundingWallets;
    release.store(true, Ordering::SeqCst);
    drain_until_idle(&mut st);
    assert!(st.funding_act.is_none());
    assert!(!st.view.funding_wallet_screen.funding_busy);
    assert_eq!(st.view.ui.screen, Route::FundingWallets, "a late result navigated the user");
    assert!(st.active_funding_id.is_none(), "a late failed scan armed the wallet");
}

#[test]
fn a_failed_scan_reports_and_clears_busy_on_the_same_screen() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = slow_node();
    let (mut st, id) = state_with_wallet(&url);
    st.activate_funding_wallet(&id);
    release.store(true, Ordering::SeqCst);
    drain_until_idle(&mut st);
    assert!(st.view.ui.status.as_str().starts_with("scan failed"), "status: {}", st.view.ui.status);
    assert!(!st.view.funding_wallet_screen.funding_busy);
    assert_eq!(st.view.ui.screen, Route::FundingWallet);
}

#[test]
fn a_successful_result_is_applied_and_returns_to_compose() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, id) = state_with_wallet("http://127.0.0.1:1");
    let src = FundingSource::parse(TPUB, Network::Regtest).unwrap();
    st.funding_act = Some(FundingActivation { gen: 5, id: id.clone(), origin: Route::FundingWallet });
    st.view.funding_wallet_screen.funding_busy = true;
    st.apply_funding_activation(5, id.clone(), false, Route::FundingWallet, src, Ok(scan_with_coin()));
    assert_eq!(st.funding_wallets[0].balance, 12_345);
    assert!(st.funding_wallets[0].scanned);
    assert_eq!(st.active_funding_id.as_deref(), Some(id.as_str()));
    assert_eq!(st.view.ui.screen, Route::Compose);
    assert!(!st.view.funding_wallet_screen.funding_busy);
}

#[test]
fn a_result_after_leaving_the_screen_caches_but_does_not_navigate() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, id) = state_with_wallet("http://127.0.0.1:1");
    let src = FundingSource::parse(TPUB, Network::Regtest).unwrap();
    st.funding_act = Some(FundingActivation { gen: 5, id: id.clone(), origin: Route::FundingWallet });
    st.view.ui.screen = Route::Settings;
    st.apply_funding_activation(5, id, false, Route::FundingWallet, src, Ok(scan_with_coin()));
    assert_eq!(st.view.ui.screen, Route::Settings);
    assert!(st.active_funding_id.is_none());
    assert_eq!(st.funding_wallets[0].balance, 12_345);
}

#[test]
fn a_stale_generation_is_dropped() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut st, id) = state_with_wallet("http://127.0.0.1:1");
    let src = FundingSource::parse(TPUB, Network::Regtest).unwrap();
    st.funding_act = Some(FundingActivation { gen: 6, id: id.clone(), origin: Route::FundingWallet });
    st.apply_funding_activation(5, id, false, Route::FundingWallet, src, Ok(scan_with_coin()));
    assert_eq!(st.view.ui.screen, Route::FundingWallet);
    assert!(st.funding_act.is_some(), "the newer activation was cleared by a stale result");
    assert_eq!(st.funding_wallets[0].balance, 0);
}
