//! `HomeView.needs_funding` (true only when it is known that nothing can pay)
//! and `PayFromAction::RescanWallet`. Scan answers go through the real apply
//! handlers; nothing touches the network except a local node that never answers
//! well. Keys are the public test mnemonic.

use super::funding_activation_tests::{slow_node, state_with_wallet, LOCK};
use super::money_text_tests::wallet;
use super::*;
use crate::{ComposeAction, PayFromAction, Route};
use app_core::chain::ChangeCoin;
use app_core::funding::{FundingScan, FundingUtxo};
use app_core::notes_core::bundle::{BundleUtxo, SyncBundle};
use std::sync::atomic::Ordering;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const TPUB: &str = "tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX";

// ---- needs_funding -----------------------------------------------------------

/// The open notebook's scan ends with these coins, or fails.
fn notebook_scan(st: &mut State, coins: Result<&[u64], &str>) {
    let bundle = coins.map_err(str::to_string).map(|c| SyncBundle {
        network: st.network.as_str().into(),
        full: true,
        tip_height: 10,
        utxos: c
            .iter()
            .enumerate()
            .map(|(i, v)| BundleUtxo { txid: hex::encode([0x40 + i as u8; 32]), vout: 0, value: *v, height: Some(1), owner_address: None })
            .collect(),
        ..Default::default()
    });
    st.apply_refresh_result(RefreshResult {
        address: st.ident.as_ref().unwrap().address.clone(),
        bundle: Some(bundle),
        new_stats: None,
        statuses: Vec::new(),
        dropped_lookup: HashMap::new(),
        dropped_unspent: HashMap::new(),
        paths: 1,
        pages: 1,
    });
}

fn change_scan(st: &mut State, change: Result<Vec<ChangeCoin>, String>) {
    st.apply_wallet_stores_refresh_result(WalletStoresRefreshResult {
        purpose: WalletStoresPurpose::Notebooks,
        fp8: st.notebooks_fp8.clone().unwrap(),
        network: st.network,
        account: st.account,
        current_index: None,
        current_address: None,
        current_statuses: Vec::new(),
        current_dropped_lookup: HashMap::new(),
        current_dropped_unspent: HashMap::new(),
        results: Vec::new(),
        change,
    });
}

fn spending_scan(st: &mut State, scan: Result<FundingScan, String>) {
    let r = SpendingRefreshResult { fp8: st.notebooks_fp8.clone().unwrap(), network: st.network, account: st.account, scan };
    st.apply_spending_refresh_result(r);
}

fn found(coins: &[(u8, u64)]) -> FundingScan {
    FundingScan {
        utxos: coins
            .iter()
            .map(|(n, value)| FundingUtxo {
                txid: hex::encode([*n; 32]),
                vout: 0,
                value: *value,
                address: String::new(),
                chain: 0,
                index: 0,
                confirmed: true,
            })
            .collect(),
        next_change_index: 5,
        used: Vec::new(),
        next_receive_index: 0,
    }
}

/// An empty wallet whose scans all answered: the one state that needs funding.
fn empty_and_scanned() -> State {
    let mut st = wallet(ABANDON, &[], &[], &[]);
    st.view.ui.screen = Route::Home;
    notebook_scan(&mut st, Ok(&[]));
    change_scan(&mut st, Ok(Vec::new()));
    assert!(st.view.home.needs_funding, "{:?}", st.coins_known);
    st
}

#[test]
fn a_truly_empty_wallet_needs_funding() {
    empty_and_scanned();
}

#[test]
fn a_funded_notebook_needs_none_until_it_is_known_to_be_empty_again() {
    let mut st = empty_and_scanned();
    notebook_scan(&mut st, Ok(&[10_000]));
    assert_eq!(st.store.as_ref().unwrap().balance(), 10_000);
    assert!(!st.view.home.needs_funding);
    // Locked by a transaction on its way: not gone for sure.
    st.store.as_mut().unwrap().utxos[0].pending_spend = true;
    st.update_home();
    assert!(!st.view.home.needs_funding);
}

#[test]
fn change_coins_alone_can_pay() {
    let mut st = empty_and_scanned();
    let c = wallet(ABANDON, &[], &[], &[9_000]).change_coins;
    change_scan(&mut st, Ok(c));
    assert!(!st.view.home.needs_funding);
}

#[test]
fn the_spending_wallet_counts_only_while_it_is_on() {
    let mut st = empty_and_scanned();
    assert!(st.spending_capable);
    st.store.as_mut().unwrap().spending.enabled = true;
    st.update_home();
    assert!(!st.view.home.needs_funding, "on, not scanned yet");
    spending_scan(&mut st, Ok(found(&[])));
    assert!(st.view.home.needs_funding, "on and empty");
    spending_scan(&mut st, Ok(found(&[(1, 7_000)])));
    assert!(!st.view.home.needs_funding, "on, with a coin");
    st.store.as_mut().unwrap().spending.enabled = false;
    st.update_home();
    assert!(st.view.home.needs_funding, "off: Pay from does not offer it");
}

#[test]
fn an_external_wallet_counts_when_it_has_coins_or_was_never_scanned() {
    let mut st = empty_and_scanned();
    let fw = FundingWallet::create(TPUB, "", Network::Regtest).unwrap();
    let id = fw.id.clone();
    st.funding_wallets.push(fw);
    st.refresh_funding_list();
    assert!(!st.view.home.needs_funding, "never scanned");
    for (coins, needs) in [(found(&[]), true), (found(&[(1, 50_000)]), false)] {
        st.refresh_scan = Some(FundingActivation { gen: 4, id: id.clone(), origin: Route::FundingWallets });
        st.apply_funding_refresh(4, id.clone(), Ok(coins));
        assert_eq!(st.view.home.needs_funding, needs);
    }
}

#[test]
fn an_unfinished_scan_is_no_answer() {
    let mut st = wallet(ABANDON, &[], &[], &[]);
    st.update_home();
    assert!(!st.view.home.needs_funding, "nothing scanned");
    notebook_scan(&mut st, Ok(&[]));
    assert!(!st.view.home.needs_funding, "the change chain is not scanned");
    // The other notebook opens: its own scan has not ended.
    let mut st = empty_and_scanned();
    st.ident.as_mut().unwrap().address = st.nb_addrs[1].1.clone();
    st.update_home();
    assert!(!st.view.home.needs_funding, "another notebook's answer");
}

#[test]
fn a_failed_scan_is_no_answer() {
    let mut st = empty_and_scanned();
    notebook_scan(&mut st, Err("no route"));
    assert!(!st.view.home.needs_funding, "notebook");
    notebook_scan(&mut st, Ok(&[]));
    assert!(st.view.home.needs_funding);
    change_scan(&mut st, Err("no route".into()));
    assert!(!st.view.home.needs_funding, "change chain");
    change_scan(&mut st, Ok(Vec::new()));
    st.store.as_mut().unwrap().spending.enabled = true;
    spending_scan(&mut st, Ok(found(&[])));
    assert!(st.view.home.needs_funding);
    spending_scan(&mut st, Err("no route".into()));
    assert!(!st.view.home.needs_funding, "spending wallet");
}

/// A send can leave change that no scan has seen yet.
#[test]
fn a_broadcast_ends_what_was_known() {
    let mut st = empty_and_scanned();
    st.pending_broadcast = built_and_on_review().pending_broadcast;
    assert!(st.pending_broadcast.is_some());
    st.on_confirm_broadcast();
    assert!(!st.view.home.needs_funding);
    assert_eq!(st.coins_known, CoinsKnown::default());
}

fn built_and_on_review() -> State {
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[], &[]);
    super::money_text_tests::open_sweep(&mut st, "sweep");
    st.fees = Some(FeeRates { fastest: 2.0, half_hour: 2.0, hour: 2.0, economy: 2.0, minimum: 1.0 });
    st.on_sweep_send();
    st
}

// ---- PayFromAction::RescanWallet ---------------------------------------------

/// Pay from is open on an unlocked wallet with one saved external wallet.
fn pay_from(node: &str) -> (State, String) {
    let mut st = wallet(TPUB, &[], &[], &[]);
    st.node_urls.insert("regtest".into(), node.into());
    st.fees = Some(FeeRates { fastest: 2.0, half_hour: 2.0, hour: 2.0, economy: 2.0, minimum: 1.0 });
    let fw = FundingWallet::create(TPUB, "", Network::Regtest).unwrap();
    let id = fw.id.clone();
    st.funding_wallets.push(fw);
    st.view.compose.compose_private = false; // a watch-only wallet writes public notes
    st.view.compose.fee_tier = 3;
    st.view.compose.rate_text = "2".into();
    st.view.ui.screen = Route::PayFrom;
    (st, id)
}

/// The answer of a scan started now, through the slot the real worker uses.
fn land(st: &mut State, id: &str, r: Result<FundingScan, String>) {
    st.payfrom_scan_gen += 1;
    let gen = st.payfrom_scan_gen;
    st.payfrom_scan = Some(FundingActivation { gen, id: id.into(), origin: Route::PayFrom });
    st.apply_payfrom_wallet_scan(gen, id.into(), r);
}

fn panel(st: &State) -> Vec<(String, bool)> {
    st.view.ui.funding_wallets[0].coins.iter().map(|c| (c.outpoint[..2].to_string(), c.selected)).collect()
}

fn toggle(st: &mut State, id: &str, n: u8) {
    st.dispatch_pay_from(PayFromAction::ToggleCoin(format!("wallet:{id}"), format!("{}:0", hex::encode([n; 32]))));
}

fn on(n: u8) -> (String, bool) {
    (hex::encode([n]), true)
}

fn off(n: u8) -> (String, bool) {
    (hex::encode([n]), false)
}

#[test]
fn a_wallet_scanned_empty_is_scanned_again() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = slow_node();
    let (mut st, id) = state_with_wallet(&url);
    st.view.ui.screen = Route::PayFrom;
    land(&mut st, &id, Ok(found(&[])));
    let gen = st.payfrom_scan_gen;
    st.dispatch_pay_from(PayFromAction::PayfromExpand(format!("wallet:{id}")));
    assert_eq!(st.payfrom_scan_gen, gen, "a look does not scan twice");
    st.dispatch_pay_from(PayFromAction::RescanWallet(id.clone()));
    assert_eq!(st.payfrom_scan_gen, gen + 1);
    assert!(st.view.ui.funding_wallets[0].busy);
    st.dispatch_pay_from(PayFromAction::RescanWallet(id.clone()));
    assert_eq!(st.payfrom_scan_gen, gen + 1, "a second tap started a second scan");
    // The worker's failure lands: the row is free again and says why.
    release.store(true, Ordering::SeqCst);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while st.payfrom_scan.is_some() && std::time::Instant::now() < end {
        st.drain_pending(&mut |_| {}, &mut |_| {});
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!st.view.ui.funding_wallets[0].busy);
    assert!(st.view.ui.status.starts_with("scan failed"), "{}", st.view.ui.status);
}

/// The node or the network changed while the worker was out.
#[test]
fn an_answer_from_another_node_is_dropped() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = slow_node();
    let (mut st, id) = state_with_wallet(&url);
    st.view.ui.screen = Route::PayFrom;
    st.dispatch_pay_from(PayFromAction::RescanWallet(id));
    st.node_urls.insert("regtest".into(), "http://127.0.0.1:1".into());
    release.store(true, Ordering::SeqCst);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while st.payfrom_scan.is_some() && std::time::Instant::now() < end {
        st.drain_pending(&mut |_| {}, &mut |_| {});
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(st.payfrom_scan.is_none());
    assert_eq!(st.view.ui.status, "", "the other node's failure is not this one's");
}

#[test]
fn an_unknown_wallet_does_nothing() {
    let (mut st, _) = pay_from("http://127.0.0.1:1");
    let before = format!("{:?}", st.view);
    st.dispatch_pay_from(PayFromAction::RescanWallet("nobody".into()));
    assert!(st.payfrom_scan.is_none() && st.payfrom_scan_gen == 0);
    assert_eq!(format!("{:?}", st.view), before);
}

#[test]
fn a_looked_at_wallet_shows_what_the_rescan_found() {
    let (mut st, id) = pay_from("http://127.0.0.1:1");
    land(&mut st, &id, Ok(found(&[])));
    assert!(panel(&st).is_empty());
    land(&mut st, &id, Ok(found(&[(1, 5_000)])));
    assert_eq!(panel(&st), [off(1)], "a look chooses nothing");
    assert!(st.active_funding_id.is_none());
    land(&mut st, &id, Err("no route".into()));
    assert_eq!(panel(&st), [off(1)], "a failed scan keeps the coins");
    assert!(st.view.ui.status.starts_with("scan failed: "), "{}", st.view.ui.status);
}

#[test]
fn the_active_wallet_drops_a_chosen_coin_that_is_gone() {
    let (mut st, id) = pay_from("http://127.0.0.1:1");
    land(&mut st, &id, Ok(found(&[(1, 5_000), (2, 6_000)])));
    toggle(&mut st, &id, 1);
    toggle(&mut st, &id, 2);
    assert_eq!(st.active_funding_id.as_deref(), Some(id.as_str()));
    land(&mut st, &id, Err("no route".into()));
    assert_eq!(panel(&st), [on(1), on(2)]);
    land(&mut st, &id, Ok(found(&[(2, 6_000), (3, 7_000)])));
    assert_eq!(panel(&st), [on(2), off(3)], "a new coin is not chosen by itself");
    assert_eq!(st.view.ui.payfrom_selected_line, "6,000 sats");
}

/// An empty selection normally means every coin; not after the user's own went.
#[test]
fn when_every_chosen_coin_is_gone_nothing_else_is_chosen_or_built() {
    let (mut st, id) = pay_from("http://127.0.0.1:1");
    st.view.compose.compose_text = "hello".into();
    land(&mut st, &id, Ok(found(&[(1, 50_000)])));
    toggle(&mut st, &id, 1);
    assert!(st.view.ui.spend_enough);
    land(&mut st, &id, Ok(found(&[(3, 70_000)])));
    st.refresh_compose();
    assert_eq!(panel(&st), [off(3)]);
    assert!(!st.view.ui.spend_enough);
    st.view.ui.screen = Route::Compose;
    st.dispatch_compose(ComposeAction::FundBuild);
    assert!(st.built_psbt.is_none());
    assert_eq!(st.view.ui.status, crate::copy::CHOSEN_COINS_GONE);
    st.view.ui.screen = Route::PayFrom;
    toggle(&mut st, &id, 3);
    assert_eq!(panel(&st), [on(3)]);
    st.dispatch_compose(ComposeAction::FundBuild);
    assert!(st.built_psbt.is_some(), "{}", st.view.ui.status);
}

/// The answer lands after the transaction was built: it pays what it paid, and
/// the change address Review names is still the one it was built with.
#[test]
fn a_late_answer_leaves_a_built_transaction_alone() {
    let (mut st, id) = pay_from("http://127.0.0.1:1");
    st.view.compose.compose_text = "hello".into();
    land(&mut st, &id, Ok(found(&[(1, 50_000)])));
    toggle(&mut st, &id, 1);
    st.view.ui.screen = Route::Compose;
    st.dispatch_compose(ComposeAction::FundBuild);
    assert_eq!(st.view.ui.screen, Route::ExportPsbt, "{}", st.view.ui.status);
    let before = |st: &State| {
        (
            st.built_psbt.as_ref().unwrap().to_base64(),
            st.view.export_psbt.psbt_base64.clone(),
            st.funding_change_index,
            st.funding_coins.iter().map(|c| c.txid.clone()).collect::<Vec<_>>(),
            st.mixed_selected.clone(),
        )
    };
    let was = before(&st);
    let mut late = found(&[(3, 70_000)]);
    late.next_change_index = 9;
    land(&mut st, &id, Ok(late.clone()));
    assert_eq!(before(&st), was);
    // Back to choosing: the same answer is taken.
    super::money_text_tests::back(&mut st);
    assert_eq!(st.view.ui.screen, Route::Compose);
    land(&mut st, &id, Ok(late));
    assert_eq!(st.funding_change_index, 9);
    assert_eq!(panel(&st), [off(3)]);
}
