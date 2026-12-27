//! What the money screens say, against what the transaction does: the gift on
//! Review, the "Send all funds out" estimate, the Combine headline and the
//! refusal texts. Each test drives the real handlers on a stub `State` with a
//! public test mnemonic; nothing touches the network.

use super::*;
use crate::{Route, TestHost};
use app_core::notes_core::Network;
use app_core::store::LedgerUtxo;
use std::collections::HashMap;
use std::sync::Arc;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
/// Account-level public key only: a watch-only wallet.
const TPUB: &str = "tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX";
const RATE: &str = "7";

fn coin(n: u8, value: u64) -> LedgerUtxo {
    LedgerUtxo { txid: hex::encode([n; 32]), vout: 0, value, height: Some(1), pending_spend: false }
}

/// Notebook 1 open with `first`'s coins, Notebook 2 on disk with `second`'s,
/// and `change` on the change chain.
pub(super) fn wallet(material: &str, first: &[u64], second: &[u64], change: &[u64]) -> State {
    let mut st =
        State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    st.data_dir = test_dir("money-text");
    st.node_urls.insert("regtest".into(), "http://127.0.0.1:1".into());
    st.activate(material, false).expect("activate");
    st.ensure_notebook(0);
    st.ensure_notebook(1);
    let km = parse_key_material(material, Network::Regtest).unwrap();
    st.nb_addrs = [0u32, 1]
        .iter()
        .map(|i| {
            let id = realize(&km, Network::Regtest, 0, *i).unwrap();
            (*i, id.address.clone(), hex::encode(&id.output_x()[..4]))
        })
        .collect();
    let mut other = st.store.clone().unwrap();
    other.address = st.nb_addrs[1].1.clone();
    other.utxos = second.iter().enumerate().map(|(i, v)| coin(0x20 + i as u8, *v)).collect();
    save_store_file(&*st.host, &other, &st.store_path_for(&st.nb_addrs[1].2.clone()));
    st.store.as_mut().unwrap().utxos = first.iter().enumerate().map(|(i, v)| coin(0x10 + i as u8, *v)).collect();
    st.change_coins = change
        .iter()
        .enumerate()
        .map(|(i, v)| app_core::chain::ChangeCoin {
            index: i as u32,
            address: String::new(),
            script_pubkey_hex: String::new(),
            txid: hex::encode([0x30 + i as u8; 32]),
            vout: 1,
            value: *v,
            confirmed: true,
        })
        .collect();
    st
}

/// Move to `account` with its public data, without `activate`'s reset of the
/// session lists these tests set up.
fn set_account(st: &mut State, account: u32) {
    st.account = account;
    let public = WalletPublic::new(&st.material_for_test().unwrap(), st.network, account).unwrap();
    st.wallet_public = Some(Arc::new(public));
}

pub(super) fn add_spending(st: &mut State, value: u64) {
    st.spending_capable = true;
    st.store.as_mut().unwrap().spending.enabled = true;
    st.ensure_spending_source();
    let address = st.spending_source.clone().unwrap().derive(0, 0).unwrap().address;
    st.spending_coins =
        vec![FundingUtxo { txid: "ab".repeat(32), vout: 0, value, address, chain: 0, index: 0, confirmed: true }];
}

/// A key nobody holds, as a regtest address: the generator's x, or 2G's.
fn stranger(second: bool) -> String {
    let x = if second {
        "c6047f9441ed7d6d3045406e95c07cd85c778e4b8cef3ca7abac09b95c709ee5"
    } else {
        "79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"
    };
    let x: [u8; 32] = hex::decode(x).unwrap().try_into().unwrap();
    app_core::notes_core::address::taproot_address(Network::Regtest, &x)
}

pub(super) fn open_sweep(st: &mut State, kind: &str) {
    st.view.ui.sweep_kind = kind.into();
    let dest = if kind == "consolidate" { st.ident.as_ref().unwrap().address.clone() } else { stranger(false) };
    st.set_sweep_dest(dest);
    st.view.sweep.sweep_tier = 3;
    st.view.sweep.sweep_rate_text = RATE.into();
    st.on_sweep_rate_changed();
}

// ---- the sweep estimate against the built transaction ------------------------

/// (inputs, sats to the destination, fee) of what the send really built: the
/// signed transaction on Review, or the unsigned PSBT for an outside signer.
fn built(st: &mut State) -> (usize, u64, u64) {
    st.on_sweep_send();
    if let Some(p) = &st.pending_broadcast {
        let tx: bitcoin::Transaction = bitcoin::consensus::encode::deserialize_hex(&p.raw_hex).unwrap();
        let PendingPayload::Sweep { snap } = &p.payload else {
            let PendingPayload::Consolidate { snap } = &p.payload else { panic!("kind {}", p.kind) };
            return (tx.input.len(), tx.output[0].value.to_sat(), snap.fee);
        };
        return (tx.input.len(), tx.output[0].value.to_sat(), snap.fee);
    }
    let b = st.built_psbt.as_ref().unwrap_or_else(|| panic!("nothing was built: {}", st.view.ui.status));
    let tx = &b.psbt.unsigned_tx;
    (tx.input.len(), tx.output[0].value.to_sat(), b.fee)
}

/// The numbers the estimate must show are the transaction's own.
fn assert_estimate_is_the_transaction(what: &str, mut st: State, kind: &str, want_inputs: usize) {
    open_sweep(&mut st, kind);
    let line = st.view.sweep.sweep_cost_line.clone();
    let rows = st.view.sweep.sweep_coins.len();
    let (inputs, received, fee) = built(&mut st);
    assert_eq!(inputs, want_inputs, "{what}: the send's own coin set");
    assert_eq!(rows, inputs, "{what}: every coin it spends is listed");
    let want = if kind == "consolidate" {
        format!("combines {inputs} coins → 1 · fee ~{fee} sats · keeps {received}")
    } else {
        format!("sweeps {} sats · fee ~{fee} sats · destination receives {received}", received + fee)
    };
    assert_eq!(line, want, "{what}");
}

#[test]
fn the_sweep_estimate_prices_the_coins_the_send_spends() {
    let w = |m: &str| wallet(m, &[50_000, 20_000], &[30_000], &[9_000, 8_000]);
    assert_estimate_is_the_transaction("keyed sweep: notebooks and change", w(ABANDON), "sweep", 5);
    let mut st = w(ABANDON);
    add_spending(&mut st, 40_000);
    assert_estimate_is_the_transaction("keyed sweep with the spending wallet", st, "sweep", 6);
    assert_estimate_is_the_transaction("keyed combine: this notebook only", w(ABANDON), "consolidate", 2);
    assert_estimate_is_the_transaction("watch-only sweep", w(TPUB), "sweep", 5);
    assert_estimate_is_the_transaction("watch-only combine: every notebook", w(TPUB), "consolidate", 5);
    // The estimate and the signing builder size a transaction with different
    // functions: equal for any input count, across the varint step at 253.
    for n in 1..300 {
        for len in [22, 34] {
            assert_eq!(
                predict_keyspend_vsize(n, std::iter::once(len)),
                app_core::notes_core::tx::estimate_sweep_vsize(n, len) as u64,
                "{n} inputs, {len}"
            );
        }
    }
}

/// A scan that lands while the form is open repaints it.
#[test]
fn a_finished_scan_updates_the_open_estimate() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    open_sweep(&mut st, "sweep");
    assert!(st.view.sweep.sweep_cost_line.starts_with("sweeps 50000 sats"));
    let found = wallet(ABANDON, &[], &[], &[9_000]).change_coins;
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
        change: Ok(found),
    });
    assert!(st.view.sweep.sweep_cost_line.starts_with("sweeps 59000 sats"), "{}", st.view.sweep.sweep_cost_line);
}

/// The same for a scan of the open notebook alone.
#[test]
fn a_finished_notebook_scan_updates_the_open_estimate() {
    use app_core::notes_core::bundle::{BundleUtxo, SyncBundle};
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    open_sweep(&mut st, "sweep");
    assert!(st.view.sweep.sweep_cost_line.starts_with("sweeps 50000 sats"));
    let found = |n: u8, value| BundleUtxo { txid: hex::encode([n; 32]), vout: 0, value, height: Some(1), owner_address: None };
    let bundle = SyncBundle {
        network: "regtest".into(),
        full: true,
        tip_height: 2,
        utxos: vec![found(0x51, 50_000), found(0x52, 7_000)],
        ..Default::default()
    };
    st.apply_refresh_result(RefreshResult {
        address: st.ident.as_ref().unwrap().address.clone(),
        bundle: Some(Ok(bundle)),
        new_stats: None,
        statuses: Vec::new(),
        dropped_lookup: HashMap::new(),
        dropped_unspent: HashMap::new(),
        paths: 1,
        pages: 1,
    });
    assert!(st.view.sweep.sweep_cost_line.starts_with("sweeps 57000 sats"), "{}", st.view.sweep.sweep_cost_line);
}

#[test]
fn a_fee_only_the_change_coins_can_pay_is_not_called_uncovered() {
    let mut st = wallet(ABANDON, &[400], &[], &[100_000]);
    open_sweep(&mut st, "sweep");
    assert!(!st.view.sweep.sweep_cost_line.starts_with("balance "), "{}", st.view.sweep.sweep_cost_line);
    st.on_sweep_send();
    assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.ui.status);
}

#[test]
fn an_estimate_the_send_would_refuse_reads_as_a_problem() {
    // One coin, 111 vB at 7 sat/vB = 777: nothing left, a dust remainder, and just enough.
    for (value, ok) in [(700u64, false), (777 + 329, false), (777 + 330, true)] {
        let mut st = wallet(ABANDON, &[value], &[], &[]);
        open_sweep(&mut st, "sweep");
        let line = st.view.sweep.sweep_cost_line.clone();
        st.on_sweep_send();
        assert_eq!(st.view.ui.screen == Route::Confirm, ok, "{value}: {}", st.view.ui.status);
        // `sweepCostIsProblem` on Android looks for this prefix.
        assert_eq!(line.starts_with("balance "), !ok, "{value}: {line}");
    }
}

/// A custom rate no coin can pay is refused: no overflow, no payable-looking fee.
#[test]
fn a_huge_fee_rate_reads_as_a_problem() {
    for rate in ["1e30", "99999999999999999999"] {
        // The wallet pays its own fee.
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        open_sweep(&mut st, "sweep");
        st.view.sweep.sweep_rate_text = rate.into();
        st.on_sweep_rate_changed();
        let line = &st.view.sweep.sweep_cost_line;
        assert!(line.starts_with("balance 50000 sats can't cover"), "{rate}: {line}");

        // A funding wallet pays it.
        add_spending(&mut st, 500_000);
        st.funding = st.spending_source.clone();
        st.funding_coins = st.spending_coins.clone();
        st.view.sweep.sweep_fund_external = true;
        st.on_sweep_rate_changed();
        let line = &st.view.sweep.sweep_cost_line;
        assert!(line.starts_with("external wallet holds 500000 sats — fee needs"), "{rate}: {line}");
    }
}

#[test]
fn an_estimate_with_an_outside_fee_wallet_matches_the_psbt() {
    let mut fund_probe = wallet(ABANDON, &[], &[], &[]);
    add_spending(&mut fund_probe, 1);
    let wpkh = fund_probe.spending_source.clone().unwrap();
    let taproot = FundingSource::parse(TPUB, Network::Regtest).unwrap();
    for (src, material, want_inputs) in
        [(&wpkh, ABANDON, 2 + 1), (&taproot, ABANDON, 2 + 1), (&wpkh, TPUB, 5 + 1), (&taproot, TPUB, 5 + 1)]
    {
        // Plenty (change comes back), a dust remainder, one sat short of the fee with change, too little for any fee.
        for (fund, spare) in [(500_000u64, 0), (0, 100), (0, -1i64), (100, 0)] {
            let mut st = wallet(material, &[50_000, 20_000], &[30_000], &[9_000, 8_000]);
            st.funding = Some(src.clone());
            let coin = |value| FundingUtxo {
                txid: "ef".repeat(32),
                vout: 0,
                value,
                address: src.derive(0, 0).unwrap().address,
                chain: 0,
                index: 0,
                confirmed: true,
            };
            st.funding_coins = vec![coin(500_000)];
            open_sweep(&mut st, "sweep");
            st.view.sweep.sweep_fund_external = true;
            if fund == 0 {
                // Around the fee with a change output: no change is possible, so it all goes to the fee.
                st.update_sweep_screen();
                let line = &st.view.sweep.sweep_cost_line;
                let fee: u64 = line.split("fee ~").nth(1).unwrap().split(' ').next().unwrap().parse().unwrap();
                st.funding_coins = vec![coin(fee.saturating_add_signed(spare))];
            } else {
                st.funding_coins = vec![coin(fund)];
            }
            st.on_toggle_sweep_fund_external(true);
            let line = st.view.sweep.sweep_cost_line.clone();
            st.on_sweep_send();
            if fund == 100 {
                assert!(st.built_psbt.is_none());
                assert!(line.starts_with("external wallet holds 100 sats"), "{line}");
                continue;
            }
            let b = st.built_psbt.as_ref().unwrap_or_else(|| panic!("{line} / {}", st.view.ui.status));
            assert_eq!(b.psbt.unsigned_tx.input.len(), want_inputs);
            assert_eq!(
                line,
                format!(
                    "destination receives {} sats in full · fee ~{} sats from the external wallet ({} sats change back)",
                    b.sent_to_recipient, b.fee, b.change
                )
            );
        }
    }
}

// ---- the gift on Review -------------------------------------------------------

fn note_to_review(st: &mut State, to: Option<&str>, more: Vec<String>, gift: &str) {
    st.view.ui.screen = Route::Compose;
    st.settle_screens();
    st.view.compose.compose_text = "hello".into();
    st.view.compose.compose_private = false;
    st.view.compose.fee_tier = 3;
    st.view.compose.rate_text = "2".into();
    st.view.compose.gift_sats = gift.into();
    st.to_address = to.map(str::to_string);
    st.to_addresses_extra = more;
    st.payfrom_active_source = "notebook".into();
    st.selected_coins = vec![(hex::encode([0x10; 32]), 0)];
    st.refresh_compose_from("test");
    st.on_compose_send();
    assert_eq!(st.view.ui.screen, Route::Confirm, "status: {}", st.view.ui.status);
}

fn sats(s: &str) -> u64 {
    if s.is_empty() { 0 } else { s.replace(',', "").parse().unwrap() }
}

/// Fee + gift + payments to others is the total, on whatever is on Review.
fn assert_adds_up(st: &State) {
    let c = &st.view.confirm;
    let fee = sats(c.confirm_fee_line.split(" sats").next().unwrap());
    assert_eq!(fee + sats(&c.confirm_gift_sats) + sats(&c.confirm_other_sats), sats(&c.confirm_total_sats), "{c:?}");
}

#[test]
fn review_names_the_gift_from_the_signed_bytes() {
    let mut st = wallet(ABANDON, &[200_000], &[], &[]);
    let to = stranger(false);
    note_to_review(&mut st, Some(&to), vec![], "1500");
    assert_eq!(st.view.confirm.confirm_gift_sats, "1,500");
    assert_eq!(st.view.confirm.confirm_other_sats, "");
    assert_adds_up(&st);
    // What is typed after signing changes nothing: the amount is the transaction's.
    let pending = st.pending_broadcast.clone().unwrap();
    st.view.compose.gift_sats = "9999".into();
    let tx: bitcoin::Transaction = bitcoin::consensus::encode::deserialize_hex(&pending.raw_hex).unwrap();
    let spk = Recipient::parse(Network::Regtest, &to).unwrap().spk;
    let paid: u64 = tx.output.iter().filter(|o| o.script_pubkey.as_bytes() == spk).map(|o| o.value.to_sat()).sum();
    assert_eq!(paid, 1_500);

    // Two recipients: the sum.
    st.on_confirm_cancel();
    note_to_review(&mut st, Some(&to), vec![stranger(true)], "400");
    assert_eq!(st.view.confirm.confirm_gift_sats, "800");
    assert_adds_up(&st);

    // A note to yourself gives nothing, and the last review's gift is gone.
    st.on_confirm_cancel();
    note_to_review(&mut st, None, vec![], "400");
    assert_eq!(st.view.confirm.confirm_gift_sats, "");
    assert_adds_up(&st);
}

/// A note to two people paid by an outside wallet, exported and signed there.
fn outside_signed_note() -> (State, bitcoin::Psbt) {
    let mut st = wallet(TPUB, &[], &[], &[]);
    let mut signer = wallet(ABANDON, &[], &[], &[]);
    add_spending(&mut signer, 200_000);
    st.funding = signer.spending_source.clone();
    st.funding_coins = signer.spending_coins.clone();
    st.active_funding_id = Some("outside".into());
    st.mixed_selected = st.funding_coins.iter().map(|c| ("wallet:outside".into(), c.txid.clone(), c.vout)).collect();
    st.view.ui.screen = Route::Compose;
    st.settle_screens();
    st.view.compose.compose_text = "hello".into();
    st.view.compose.compose_private = false;
    st.view.compose.fee_tier = 3;
    st.view.compose.rate_text = "2".into();
    st.view.compose.gift_sats = "400".into();
    st.to_address = Some(stranger(false));
    st.to_addresses_extra = vec![stranger(true)];
    st.on_fund_build();
    let mut psbt = st.built_psbt.as_ref().unwrap_or_else(|| panic!("{}", st.view.ui.status)).psbt.clone();
    let km = parse_key_material(ABANDON, Network::Regtest).unwrap();
    app_core::psbt_build::sign_own_wpkh_inputs(&mut psbt, &km, Network::Regtest, 0, &signer.spending_coins).unwrap();
    (st, psbt)
}

/// The same rows when another device signs: every recipient is a recipient.
#[test]
fn an_outside_signed_note_to_two_people_counts_both_gifts() {
    let (mut st, psbt) = outside_signed_note();
    st.set_confirm_from_psbt(psbt.clone());
    assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.ui.status);
    assert_eq!(st.view.confirm.confirm_gift_sats, "800");
    assert_eq!(st.view.confirm.confirm_other_sats, "");
    assert_eq!(st.view.confirm.confirm_outputs.iter().filter(|r| r.kind == "recipient").count(), 2);
    assert_eq!(st.view.ui.confirm_warn, "", "no stranger is paid");
    assert_adds_up(&st);
    // An address the note was not written to keeps its warning, and is no gift.
    st.watch_note.as_mut().unwrap().recipients.truncate(1);
    st.set_confirm_from_psbt(psbt);
    assert_eq!(st.view.confirm.confirm_gift_sats, "400");
    assert_eq!(st.view.confirm.confirm_other_sats, "400");
    assert!(st.view.ui.confirm_warn.contains("doesn't recognize"), "{}", st.view.ui.confirm_warn);
    assert_adds_up(&st);
}

#[test]
fn a_note_that_leaves_no_change_still_adds_up() {
    // 1 coin of 900: what the fee leaves is below dust, so it goes to the fee.
    let mut st = wallet(ABANDON, &[900], &[], &[]);
    note_to_review(&mut st, Some(&stranger(false)), vec![], "330");
    assert!(st.view.confirm.confirm_outputs.iter().all(|r| r.kind != "change"), "{:?}", st.view.confirm.confirm_outputs);
    assert_eq!(st.view.confirm.confirm_gift_sats, "330");
    assert_eq!(st.view.confirm.confirm_total_sats, "900");
    assert_adds_up(&st);
}

#[test]
fn sending_all_funds_out_is_not_a_gift() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    open_sweep(&mut st, "sweep");
    st.on_sweep_send();
    assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.ui.status);
    assert!(st.view.confirm.confirm_outputs.iter().any(|r| r.kind == "recipient"));
    assert_eq!(st.view.confirm.confirm_gift_sats, "");
}

/// A resend knows no recipient, so the payment reads as "other", with its
/// amount: the rows still add up to the total. With the note's coin pruned
/// from the store the inputs read 0, and no total is shown at all.
#[test]
fn a_resent_note_shows_its_payment_as_other_and_no_false_total() {
    let mut st = wallet(ABANDON, &[200_000], &[], &[]);
    note_to_review(&mut st, Some(&stranger(false)), vec![], "1500");
    let pending = st.pending_broadcast.clone().unwrap();
    let PendingPayload::Compose { composed, text, private, change_to, created_at, .. } = &pending.payload else { panic!() };
    app_core::compose::record_composed_note(
        st.store.as_mut().unwrap(),
        text,
        *private,
        change_to.as_deref(),
        *created_at,
        composed,
    );
    st.on_confirm_cancel();
    st.enter_rebroadcast_confirm(pending.txid.clone(), true, pending.raw_hex.clone());
    assert_eq!(st.view.confirm.confirm_gift_sats, "");
    assert_eq!(st.view.confirm.confirm_other_sats, "1,500");
    assert_adds_up(&st);

    st.on_confirm_cancel();
    st.store.as_mut().unwrap().utxos.clear();
    st.enter_rebroadcast_confirm(pending.txid.clone(), true, pending.raw_hex.clone());
    assert!(st.view.confirm.confirm_fee_line.starts_with("fee unknown"));
    assert_eq!(st.view.confirm.confirm_total_sats, "", "no total from inputs that do not add up");
}

// ---- Combine ------------------------------------------------------------------

fn combine_headline(st: &mut State, dest: u32) -> String {
    st.fees = Some(FeeRates { fastest: 2.0, half_hour: 2.0, hour: 2.0, economy: 2.0, minimum: 1.0 });
    st.fees_fetched_at = Some(std::time::Instant::now());
    st.on_consolidate_wallet_open();
    let addr = st.nb_addrs[dest as usize].1.clone();
    let mut wc = st.wconsol.take().unwrap_or_else(|| panic!("{}", st.view.ui.status));
    wc.dest_index = dest;
    wc.dest_addr = addr;
    wc.rate = 2.0;
    st.build_wconsol_confirm(wc);
    assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.ui.status);
    let raw = st.pending_broadcast.as_ref().unwrap().raw_hex.clone();
    let tx: bitcoin::Transaction = bitcoin::consensus::encode::deserialize_hex(&raw).unwrap();
    let head = st.view.confirm.confirm_context.clone();
    assert!(head.starts_with(&format!("Combine {} coins into one in ", tx.input.len())), "{head}");
    head
}

#[test]
fn the_combine_headline_counts_the_coins_and_names_the_notebook() {
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[30_000], &[]);
    assert_eq!(
        combine_headline(&mut st, 1),
        "Combine 3 coins into one in Notebook 2. Their addresses become publicly linked."
    );
    // One notebook into itself links nothing new.
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[], &[]);
    assert_eq!(combine_headline(&mut st, 0), "Combine 2 coins into one in Notebook 1.");
    // One notebook into another links those two.
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[], &[]);
    assert_eq!(
        combine_headline(&mut st, 1),
        "Combine 2 coins into one in Notebook 2. Their address becomes publicly linked to this notebook."
    );
}

// ---- refusals and results -----------------------------------------------------

#[test]
fn an_empty_wallet_is_told_what_to_do() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    st.on_consolidate_wallet_open();
    assert_eq!(st.view.ui.status, "Combining needs at least 2 coins in your notebooks. Refresh, or add funds first.");
    let mut st = wallet(ABANDON, &[], &[], &[]);
    open_sweep(&mut st, "sweep");
    // The cost line is matched by prefix on Android: unchanged.
    assert_eq!(st.view.sweep.sweep_cost_line, "nothing to sweep — no spendable coins");
    st.on_sweep_send();
    assert_eq!(st.view.ui.status, "There are no coins to send. Add funds, or refresh the Wallet tab.");
}

#[test]
fn a_scan_result_counts_notes_in_words() {
    assert_eq!(crate::copy::up_to_date(0), "Up to date · 0 notes");
    assert_eq!(crate::copy::up_to_date(1), "Up to date · 1 note");
    assert_eq!(crate::copy::up_to_date(1_200), "Up to date · 1,200 notes");
}

#[test]
fn a_refused_broadcast_says_what_happened_and_what_to_do() {
    let base = "http://alice:hunter2@10.0.0.5:8332";
    let say = |e: &str| broadcast_refused("Could not publish", e, base, None, "");
    assert_eq!(
        say("http: 400 Bad Request: bad-txns-in-belowout"),
        "Could not publish: Your node said “400 Bad Request: bad-txns-in-belowout”. Check your node in Settings, then try again."
    );
    assert_eq!(
        say("transport: error sending request for url (http://alice:hunter2@10.0.0.5:8332/)"),
        "Could not publish: 10.0.0.5:8332 can't be reached. Check your connection and try again."
    );
    assert_eq!(
        broadcast_refused("Could not publish", "transport: reset", "", None, ""),
        "Could not publish: Your node can't be reached. Check your connection and try again."
    );
    // The fee refusal keeps the exact sentence the "Change fee" button depends on.
    assert_eq!(say("http: 400: min relay fee not met, 1 < 2"), format!("Could not publish: {}", crate::copy::NODE_FEE_TOO_LOW));
    assert_eq!(say("http: 429 Too Many Requests: <html>"), "Could not publish: The server is busy. Wait a moment and try again.");
    assert_eq!(say("http:"), "Could not publish: Your node refused it and gave no reason. Check your node in Settings, then try again.");
}

#[test]
fn a_refusal_never_repeats_a_url_or_a_login() {
    for raw in [
        "http: 502: upstream http://alice:hunter2@10.0.0.5:8332/wallet failed",
        "http: 502: upstream http://alice:hunter2 with spaces@10.0.0.5:8332/ failed",
        "http: 502: alice:hunter2@10.0.0.5 failed",
        "bad node url: bitcoind+http://alice:hunter2@10.0.0.5",
        "HTTP: 502: see (https://10.0.0.5/hunter2?x=alice)",
        "http: 502: alice:hunter2 with spaces@10.0.0.5",
        "http: 502: alice: hunter2 with spaces@10.0.0.5 failed",
        "http: 502: the alice b:hunter2 with spaces@10.0.0.5 failed",
        "alice:hunter2 with spaces@10.0.0.5",
        "http: 502: alice:hunter2 with spaces@10.0.0.5 via http://proxy/ failed",
        "http: 502: alice:hunter2 with spaces@10.0.0.5 or http://alice:hunter2 with spaces@10.0.0.5/",
    ] {
        let s = broadcast_refused("Could not publish", raw, "http://alice:hunter2@10.0.0.5:8332", None, "");
        for bad in ["hunter2", "alice", "://", "@", "with spaces"] {
            assert!(!s.contains(bad), "{bad} in {s}");
        }
        assert!(s.starts_with("Could not publish: "), "{s}");
    }
    // What is no login stays readable.
    for (raw, want) in [
        ("http: 502: alice:hunter2 with spaces@10.0.0.5 failed", "http: 502: failed"),
        ("http: 502: upstream http://alice:hunter2 with spaces@10.0.0.5/ failed", "http: 502: upstream failed"),
        ("http: 400 Bad Request: bad-txns-in-belowout", "http: 400 Bad Request: bad-txns-in-belowout"),
    ] {
        assert_eq!(without_addresses(raw), want);
    }
}

/// What can't work is not offered: a known refusal of a saved note never says
/// to send the same bytes again, on the status and on the toast.
#[test]
fn a_known_refusal_of_a_saved_note_gives_one_advice_that_can_work() {
    let fee = "Your node turned this note down because the fee is too low.";
    let on_network = "Already broadcast — this transaction is already on the network. Refresh to see the latest state.";
    let not_final = "Not final yet — try again once its timelock has passed.";
    let spent = "Inputs missing or already spent — this transaction can't be sent. Refresh to see the latest state.";
    let again = " The note is saved. Send it again from this list.";
    // (refusal, without a saved note, with one, sending again can work)
    for (e, plain, saved, resend) in [
        (
            "http: 400: min relay fee not met, 1 < 2",
            format!("{fee} Go back and choose a higher fee."),
            format!("{fee} The note is saved. If it has Speed up, use that to raise the fee. If not, write it again with a higher fee."),
            false,
        ),
        ("http: 400: txn-already-known", on_network.into(), on_network.into(), false),
        (
            "http: 400: bad-txns-inputs-missingorspent",
            spent.into(),
            "Its coins are already spent, so this note can't be sent. Write it again to publish it.".into(),
            false,
        ),
        ("http: 400: non-final", not_final.into(), not_final.into(), false),
        (
            "transport: reset",
            "10.0.0.5:8332 can't be reached. Check your connection and try again.".into(),
            format!("10.0.0.5:8332 can't be reached.{again}"),
            true,
        ),
        ("http: 429: busy", "The server is busy. Wait a moment and try again.".into(), format!("The server is busy.{again}"), true),
        (
            "http: 400: bad-txns-in-belowout",
            "Your node said “400: bad-txns-in-belowout”. Check your node in Settings, then try again.".into(),
            format!("Your node said “400: bad-txns-in-belowout”.{again}"),
            true,
        ),
    ] {
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        st.node_urls.insert("regtest".into(), "http://10.0.0.5:8332".into());
        assert_eq!(st.broadcast_refused("Could not publish", e, ""), format!("Could not publish: {plain}"));
        st.apply_notebook_compose_result(NotebookComposeResult {
            note_id: "n1".into(),
            fee: 1,
            vsize: 1,
            to: None,
            private: false,
            pq_flags: 0,
            result: Err(e.into()),
        });
        assert_eq!(st.view.ui.screen, Route::Activity);
        assert_eq!(st.view.ui.status, format!("Could not publish: {saved}"));
        let toast = if resend { again } else { " The note is saved." };
        assert_eq!(st.view.ui.toast_text, format!("Could not publish.{toast}"), "{e}");
        // Activity has no "Change fee" button for this flag to show.
        st.refresh_status_flags();
        assert!(!st.view.ui.status_fee_too_low);
    }
}

/// An error body is cut at 120 characters, at any point of a login in it.
#[test]
fn a_login_cut_off_before_its_host_is_not_shown() {
    let login = "alice:hunter2 wïth spaces";
    let (user, pass) = login.split_once(':').unwrap();
    let saved = (user.to_string(), zeroize::Zeroizing::new("hunter2  wïth spaces".to_string()));
    for scheme in ["http://", ""] {
        for shown in 1..=login.chars().count() {
            let cut: String = login.chars().take(shown).collect();
            let raw = format!("http: 502: upstream {scheme}{}", cut.trim_end());
            for (base, saved) in [
                ("http://alice:hunter2 wïth spaces@10.0.0.5:8332", None),
                ("bitcoind+http://10.0.0.5:8332", Some(&saved)),
            ] {
                assert_eq!(request_failed(&raw, base, saved), "http: 502: upstream", "{shown}");
                assert_eq!(
                    broadcast_refused("Could not publish", &raw, base, saved, ""),
                    "Could not publish: Your node said “502: upstream”. Check your node in Settings, then try again.",
                    "{shown}"
                );
            }
            // Without the login at hand, the scheme and the colon give it away.
            if !scheme.is_empty() && shown > user.len() {
                assert_eq!(without_addresses(&raw), "http: 502: upstream", "{shown}");
            }
        }
    }
    // The parts alone go too; other words that hold them stay.
    let base = "bitcoind+http://10.0.0.5:8332";
    let said = |raw: &str, saved: &(String, zeroize::Zeroizing<String>)| request_failed(raw, base, Some(saved));
    assert_eq!(said(&format!("http: 401: user alice, password {pass}, malice"), &saved), "http: 401: user , password , malice");
    let short = ("a".to_string(), zeroize::Zeroizing::new("b".to_string()));
    assert_eq!(said("http: 400: bad-txns-in-belowout", &short), "http: 400: bad-txns-in-belowout");
    assert_eq!(said("http: 400: bad fees", &(String::new(), zeroize::Zeroizing::new(String::new()))), "http: 400: bad fees");
}

/// The stored login of a Bitcoin Core node reaches the rule above.
#[test]
fn the_stored_node_login_is_kept_off_the_screen() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    st.node_urls.insert("regtest".into(), "bitcoind+http://10.0.0.5:8332".into());
    st.core_rpc_migrate_pending.insert("regtest".into());
    st.keys.core_rpc_session_creds.insert("regtest".into(), super::node_url_tests::old_login("alice", "hunter2"));
    fail_spending_scan(&mut st, "http: 401: no such login alice:hunt");
    assert_eq!(st.view.ui.status, crate::copy::spending_scan_failed(crate::copy::SPENDING_LOGIN_REFUSED));
    assert_eq!(st.request_failed("http: 401: no such login alice:hunt"), "http: 401: no such login");
    st.apply_act_retry_result(ActRetryResult { ref_id: "n1".into(), result: Err("http: 401: no such login alice:hunt".into()) });
    assert!(st.view.ui.status.starts_with("Could not send again: Your node said “401: no such login”."), "{}", st.view.ui.status);
}

/// The scans of an outside wallet and the fetch before a speed-up show no
/// server text with a login.
#[test]
fn an_outside_wallet_scan_or_a_speed_up_fetch_shows_no_login() {
    let url = "http://alice:hunter2 with spaces@10.0.0.5:8332/";
    let src = FundingSource::parse(TPUB, Network::Regtest).unwrap();
    for (raw, want) in [
        (format!("http: 502: upstream {url} failed"), "http: 502: upstream failed"),
        ("http: 502: upstream alice:hunter2 wi".into(), "http: 502: upstream"),
        (format!("transport: error sending request for url ({url}): reset"), "couldn't reach 10.0.0.5:8332"),
    ] {
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        st.dispatch_ui(crate::UiAction::OpenActivity);
        assert_eq!(st.view.ui.screen, Route::Activity);
        st.node_urls.insert("regtest".into(), "http://alice:hunter2 with spaces@10.0.0.5:8332".into());
        let fw = app_core::funding::FundingWallet::create(TPUB, "", Network::Regtest).unwrap();
        let id = fw.id.clone();
        st.funding_wallets = vec![fw];
        let origin = st.view.ui.screen;
        let act = || Some(FundingActivation { gen: 7, id: id.clone(), origin });

        for (scanned, prefix) in [(true, "scan failed: "), (false, "")] {
            st.funding_act = act();
            st.apply_funding_activation(7, id.clone(), false, origin, src.clone(), Err((scanned, raw.clone())));
            assert_eq!(st.view.ui.status, format!("{prefix}{want}"));
        }
        st.view.ui.status = String::new();
        st.refresh_scan = act();
        st.apply_funding_refresh(7, id.clone(), Err(raw.clone()));
        assert_eq!(st.view.ui.status, format!("scan failed: {want}"));

        st.view.ui.status = String::new();
        st.payfrom_scan = act();
        st.apply_payfrom_wallet_scan(7, id.clone(), Err(raw.clone()));
        assert_eq!(st.view.ui.status, format!("scan failed: {want}"));

        st.bump_fetch = Some((7, "n1".into()));
        st.apply_watch_bump_fetch(7, "n1".into(), true, Err(raw));
        assert_eq!(st.view.ui.status, format!("can't fetch the pending tx: {want}"));
    }
}

/// The two request failures that are no broadcast: the login goes, the host stays.
#[test]
fn a_failed_scan_or_fetch_names_the_host_and_no_login() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    st.node_urls.insert("regtest".into(), "http://alice:hunter2 with spaces@10.0.0.5:8332".into());
    let url = "http://alice:hunter2 with spaces@10.0.0.5:8332/";
    for (raw, want) in [
        (format!("transport: error sending request for url ({url}): operation timed out"), "couldn't reach 10.0.0.5:8332: timed out"),
        (format!("transport: error sending request for url ({url}): reset"), "couldn't reach 10.0.0.5:8332"),
        (format!("http: 502: upstream {url} failed"), "http: 502: upstream failed"),
        ("http: 502: alice:hunter2 with spaces@10.0.0.5:8332 failed".into(), "http: 502: failed"),
        ("http: 404: not found".into(), "http: 404: not found"),
    ] {
        fail_spending_scan(&mut st, &raw);
        let why = if raw.starts_with("transport") { crate::copy::SPENDING_OFFLINE } else { crate::copy::SPENDING_SERVER_ERROR };
        assert_eq!(st.view.ui.status, crate::copy::spending_scan_failed(why));
        assert_eq!(st.request_failed(&raw), want);
        let identity_addr = st.ident.as_ref().unwrap().address.clone();
        st.apply_rebroadcast_fetch_result(RebroadcastFetchResult {
            ref_id: "n1".into(),
            is_note: true,
            identity_addr,
            result: Err(raw),
        });
        assert_eq!(st.view.ui.status, format!("couldn't rebroadcast: {want}"));
    }
}

/// A server that takes any number of requests and gives each the same `reply`.
fn answering_server(reply: String) -> std::net::SocketAddr {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut c) = conn else { break };
            let mut got = Vec::new();
            let mut buf = [0u8; 2048];
            // Until the end of the one JSON object in the request; a GET has none.
            while !got.ends_with(b"}") && !got.ends_with(b"}\n") && !(got.starts_with(b"GET") && got.ends_with(b"\r\n\r\n")) {
                match c.read(&mut buf) {
                    Ok(n) if n > 0 => got.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
            let _ = c.write_all(reply.as_bytes());
        }
    });
    addr
}

/// app-core files two answers under "transport": a node that rescans its
/// wallet, and an Electrum server that sends no JSON. The errors here come from
/// the real transports, so new words in app-core fail this test.
#[test]
fn a_node_that_answered_is_not_called_unreachable() {
    use app_core::chain::{AnyTransport, Transport};
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    let address = st.ident.as_ref().unwrap().address.clone();

    let body = r#"{"result":{"ismine":true,"scanning":{"duration":5,"progress":0.42}},"error":null}"#;
    let node = answering_server(format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    ));
    let core = AnyTransport::new(&format!("bitcoind+http://{node}"), Some(("u".into(), zeroize::Zeroizing::new("p".into())))).unwrap();
    let rescan = core.get_text(&format!("/address/{address}/utxo")).unwrap_err().to_string();
    let electrum = AnyTransport::new(&format!("electrum+tcp://{}", answering_server("<html>\n".into())), None).unwrap();
    let no_json = electrum.get_text("/blocks/tip/height").unwrap_err().to_string();
    let moved = "HTTP/1.1 302 Found\r\nlocation: http://b.example/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
    let moved = format!("bitcoind+http://{}", answering_server(moved.into()));
    let redirect = AnyTransport::new(&moved, None).unwrap().get_text("/blocks/tip/height").unwrap_err().to_string();
    let host = moved.strip_prefix("bitcoind+http://").unwrap();
    let redirect_said = format!("your node answered with a redirect: {host}");
    assert_eq!(super::util::friendly_net_err(&redirect), format!("transport: {redirect_said}"));
    let health = super::check_core_node(super::open_client(&moved, Network::Regtest, None));
    assert_eq!(health, (crate::copy::SERVER_ANSWERED_ERROR.to_string(), String::new(), true));
    assert!(rescan.starts_with("transport: ") && no_json.starts_with("transport: "), "{rescan} / {no_json}");

    st.node_urls.insert("regtest".into(), "bitcoind+http://10.0.0.5:8332".into());
    st.core_rpc_migrate_pending.insert("regtest".into());
    st.keys.core_rpc_session_creds.insert("regtest".into(), super::node_url_tests::old_login("alice", "hunter2"));
    let again = " The note is saved. Send it again from this list.";
    for (raw, scan, sentence, advice) in [
        (
            rescan.clone(),
            "your node is rescanning its wallet — 42% done, try again shortly",
            "Your node is rescanning its wallet — 42% done, try again shortly.",
            "",
        ),
        (
            no_json,
            "electrum response: expected value at line 1 column 1",
            "Electrum response: expected value at line 1 column 1.",
            " Check your node in Settings, then try again.",
        ),
        (
            redirect.clone(),
            &redirect_said,
            &format!("Your node answered with a redirect: {host}."),
            " Check your node in Settings, then try again.",
        ),
        // Neither a login nor a URL gets through on this way either.
        (
            format!("{rescan} http://alice:hunter2@10.0.0.5:8332/ alice:hunt"),
            "your node is rescanning its wallet — 42% done, try again shortly",
            "Your node is rescanning its wallet — 42% done, try again shortly.",
            "",
        ),
    ] {
        fail_spending_scan(&mut st, &raw);
        let why = if scan.starts_with("your node is rescanning") { format!("{scan}.") } else { crate::copy::SPENDING_SERVER_ERROR.into() };
        assert_eq!(st.view.ui.status, crate::copy::spending_scan_failed(&why));
        assert_eq!(st.request_failed(&raw), scan);
        assert_eq!(st.broadcast_refused("Could not publish", &raw, ""), format!("Could not publish: {sentence}{advice}"));
        assert_eq!(st.broadcast_refused("Could not publish", &raw, again.trim()), format!("Could not publish: {sentence}{again}"));
        assert_eq!(broadcast_refused_toast("Could not send again", &raw), "Could not send again.");
    }
    // What stands in the host's place and is none goes the way of a server's words.
    let own = "transport: your node answered with a redirect";
    for (tail, shown) in [
        (": 10.0.0.5:8332", ": 10.0.0.5:8332"),
        (": [::1]:8332", ": [::1]:8332"),
        (": alice:hunter2", ""),
        (": the login hunter2", ": the login"),
        ("", ""),
    ] {
        assert_eq!(st.request_failed(&format!("{own}{tail}")), format!("your node answered with a redirect{shown}"), "{tail}");
    }
    // A login made of words of that message takes none of them out.
    for (user, pass) in [("wallet", "node"), ("done", "try again shortly"), ("42", "your node is rescanning")] {
        st.keys.core_rpc_session_creds.insert("regtest".into(), super::node_url_tests::old_login(user, pass));
        fail_spending_scan(&mut st, &format!("{rescan} {user}:{pass}"));
        assert_eq!(
            st.view.ui.status,
            "Couldn't update your spending wallet: your node is rescanning its wallet — 42% done, try again shortly.",
            "{user}"
        );
        assert_eq!(st.request_failed(&redirect), redirect_said, "{user}");
    }
}

/// "Check your connection" is advice only when the node was not reached.
#[test]
fn a_toast_blames_the_connection_only_when_the_node_was_not_reached() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    for (e, advice) in [
        ("transport: reset", " Check your connection and try again."),
        ("http: 400: bad-txns-in-belowout", ""),
        ("http: 400: bad-txns-inputs-missingorspent", ""),
    ] {
        st.apply_act_retry_result(ActRetryResult { ref_id: "n1".into(), result: Err(e.into()) });
        assert_eq!(st.view.ui.toast_text, format!("Could not send again.{advice}"), "{e}");
        st.apply_act_bump_result(ActBumpResult {
            ref_id: "n1".into(),
            txid: "ab".repeat(32),
            fee: 1,
            new_rate: 1.0,
            result: Err(e.into()),
        });
        assert_eq!(st.view.ui.toast_text, format!("Could not speed up.{advice}"), "{e}");
        let snap = SpendingConsolidateSnapshot {
            fp8: st.notebooks_fp8.clone().unwrap(),
            network: st.network,
            account: st.account,
            dest_index: 0,
            dest_addr: String::new(),
            dest_spk_hex: String::new(),
            value: 1,
            fee: 1,
            vsize: 1,
            raw_hex: String::new(),
            spent: vec![],
        };
        st.apply_spending_consolidate_result(SpendingConsolidateResult { snap, result: Err(e.into()) });
        assert_eq!(st.view.ui.toast_text, format!("Could not combine coins.{advice}"), "{e}");
    }
}

/// Each result handler really uses the new texts (not only the helper).
#[test]
fn the_result_handlers_show_the_plain_texts() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    let refused = || Err("http: 400: bad-txns-in-belowout".to_string());
    st.apply_notebook_compose_result(NotebookComposeResult {
        note_id: "n1".into(),
        fee: 1,
        vsize: 1,
        to: None,
        private: false,
        pq_flags: 0,
        result: refused(),
    });
    assert_eq!(
        st.view.ui.status,
        "Could not publish: Your node said “400: bad-txns-in-belowout”. The note is saved. Send it again from this list."
    );
    st.apply_act_retry_result(ActRetryResult { ref_id: "n1".into(), result: refused() });
    assert!(st.view.ui.status.starts_with("Could not send again: Your node said"), "{}", st.view.ui.status);
}

/// The end of a scan of the open notebook.
pub(super) fn end_scan(st: &mut State, bundle: Option<Result<app_core::notes_core::bundle::SyncBundle, String>>) {
    let address = st.ident.as_ref().unwrap().address.clone();
    st.apply_refresh_result(RefreshResult {
        address,
        bundle,
        new_stats: None,
        statuses: Vec::new(),
        dropped_lookup: HashMap::new(),
        dropped_unspent: HashMap::new(),
        paths: 1,
        pages: 1,
    });
}

/// A scan of the spending wallet that failed.
pub(super) fn fail_spending_scan(st: &mut State, why: &str) {
    end_spending_scan(st, Err(why.into()));
}

/// One that went well and found nothing.
pub(super) fn pass_spending_scan(st: &mut State) {
    let none = app_core::funding::FundingScan { utxos: vec![], next_change_index: 0, used: vec![], next_receive_index: 0 };
    end_spending_scan(st, Ok(none));
}

fn end_spending_scan(st: &mut State, scan: Result<app_core::funding::FundingScan, String>) {
    end_spending_scan_of(st, st.account, scan);
}

pub(super) fn end_spending_scan_of(st: &mut State, account: u32, scan: Result<app_core::funding::FundingScan, String>) {
    let r = SpendingRefreshResult { fp8: st.notebooks_fp8.clone().unwrap(), network: st.network, account, scan };
    st.apply_spending_refresh_result(r);
}

/// Back, as the driver's `NavBack` runs it.
pub(super) fn back(st: &mut State) {
    assert!(st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}));
}

/// Settings pins the status and has no refresh button: a scan that runs or
/// ends there says nothing, except a failure, without "tap refresh". The
/// other screens keep the texts they had.
#[test]
fn a_scan_that_ends_on_settings_shows_only_a_failure_it_can_act_on() {
    use app_core::notes_core::bundle::SyncBundle;
    let found = || Some(Ok(SyncBundle { network: "regtest".into(), full: true, tip_height: 2, ..Default::default() }));
    let refused = "Bytes per piece must be 20 to 100000";
    let failed = "Couldn't reach the network. Check your connection or your node in Settings.";
    let settings = || {
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Settings));
        assert_eq!((st.view.ui.screen, st.view.ui.status.as_str()), (Route::Settings, ""));
        st
    };

    // Progress and success, with nothing on screen and with the screen's own message.
    let mut st = settings();
    for own in ["", refused] {
        if !own.is_empty() {
            st.dispatch_settings(crate::SettingsAction::SetChunk("5".into()));
        }
        assert_eq!(st.view.ui.status, own);
        for text in [crate::copy::SYNCING, crate::copy::SCANNING_SPENDING] {
            st.set_sync_status(text);
            assert_eq!(st.view.ui.status, own, "{text}");
        }
        end_scan(&mut st, found());
        assert_eq!(st.view.ui.status, own, "after a scan");
        end_scan(&mut st, None);
        assert_eq!(st.view.ui.status, own, "after a scan with nothing new");
    }

    // A failure shows, without the button that is not there, until a scan goes well.
    let mut st = settings();
    end_scan(&mut st, Some(Err("transport: operation timed out".into())));
    assert_eq!(st.view.ui.status, failed);
    end_scan(&mut st, found());
    assert_eq!(st.view.ui.status, "");
    fail_spending_scan(&mut st, "timed out");
    assert!(st.view.ui.status.starts_with("Couldn't update your spending wallet: "), "{}", st.view.ui.status);
    assert!(!st.view.ui.status.contains("refresh"), "{}", st.view.ui.status);

    // Only a scan of the same kind clears it: a network switch runs both.
    let spending_failure = st.view.ui.status.clone();
    st.set_sync_status(crate::copy::SYNCING);
    end_scan(&mut st, found());
    end_scan(&mut st, None);
    assert_eq!(st.view.ui.status, spending_failure);
    pass_spending_scan(&mut st);
    assert_eq!(st.view.ui.status, "");
    end_scan(&mut st, Some(Err("transport: operation timed out".into())));
    st.set_sync_status(crate::copy::SCANNING_SPENDING);
    pass_spending_scan(&mut st);
    assert_eq!(st.view.ui.status, failed);
    end_scan(&mut st, None);
    assert_eq!(st.view.ui.status, "");

    // So does a scan whose results the store refuses (here: another identity's).
    let own_x = std::mem::replace(&mut st.store.as_mut().unwrap().identity_fingerprint, "00".repeat(32));
    end_scan(&mut st, found());
    let status = st.view.ui.status.clone();
    assert!(status.starts_with("Couldn't update your notes: ") && status.contains("different identity"), "{status}");
    st.store.as_mut().unwrap().identity_fingerprint = own_x;
    end_scan(&mut st, found());
    assert_eq!(st.view.ui.status, "");

    // A failure replaces the screen's own message, and goes with the next good scan.
    st.dispatch_settings(crate::SettingsAction::SetChunk("5".into()));
    assert_eq!(st.view.ui.status, refused);
    end_scan(&mut st, Some(Err("transport: operation timed out".into())));
    assert_eq!(st.view.ui.status, failed);
    end_scan(&mut st, found());
    assert_eq!(st.view.ui.status, "");

    // Back from a sub-screen keeps its status, but not a scan's.
    let sub = |st: &mut State| {
        st.dispatch_settings(crate::SettingsAction::OpenPqKeys);
        assert_eq!(st.view.ui.screen, Route::QuantumKeys);
    };
    sub(&mut st);
    st.set_sync_status(crate::copy::SYNCING);
    assert_eq!(st.view.ui.status, "syncing…", "other screens are unchanged");
    back(&mut st);
    assert_eq!((st.view.ui.screen, st.view.ui.status.as_str()), (Route::Settings, ""));
    sub(&mut st);
    end_scan(&mut st, Some(Err("transport: operation timed out".into())));
    back(&mut st);
    assert_eq!(st.view.ui.status, failed);

    // The control: the notebook's own screen says what it always said.
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    st.dispatch_notebooks(crate::NotebooksAction::OpenNotebook(0));
    assert_eq!(st.view.ui.screen, Route::Home);
    end_scan(&mut st, found());
    assert_eq!(st.view.ui.status, "Up to date · 0 notes");
    end_scan(&mut st, None);
    assert_eq!(st.view.ui.status, "Up to date");
    end_scan(&mut st, Some(Err("transport: operation timed out".into())));
    assert_eq!(st.view.ui.status, "couldn't reach the network — tap refresh to retry");
}

/// Opening Settings starts the first scan of the spending wallet. Its progress
/// is not left there, on either way in; a failure still shows.
#[test]
fn opening_settings_leaves_no_scan_progress_there() {
    // No other test scans this wallet: the scan lane is shared, and would
    // skip a second scan of the same one without a status.
    const OWN: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
    let tab = |st: &mut State| st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Settings));
    let defaults = |st: &mut State| st.on_compose_edit_defaults();
    for (account, open) in [(0, &tab as &dyn Fn(&mut State)), (1, &defaults)] {
        let mut st = wallet(OWN, &[50_000], &[], &[]);
        set_account(&mut st, account);
        st.store.as_mut().unwrap().spending.enabled = true;
        assert!(st.spending_capable && !st.spending_scanned && !st.scan_gate.spending_busy());
        open(&mut st);
        assert!(st.scan_gate.spending_busy(), "the scan started");
        assert_eq!((st.view.ui.screen, st.view.ui.status.as_str()), (Route::Settings, ""));
        fail_spending_scan(&mut st, "transport: operation timed out");
        assert_eq!(st.view.ui.status, crate::copy::spending_scan_failed(crate::copy::SPENDING_OFFLINE));
    }
}

/// A spending wallet that is off is scanned no more, so its failure goes with
/// it; another message stays.
#[test]
fn turning_the_spending_wallet_off_drops_its_scan_failure() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Settings));
    let off = || crate::SettingsAction::SetSpendingEnabled(false);
    fail_spending_scan(&mut st, "timed out");
    assert!(st.view.ui.status.starts_with("Couldn't update your spending wallet: "), "{}", st.view.ui.status);
    st.dispatch_settings(off());
    assert_eq!(st.view.ui.status, "");
    end_scan(&mut st, Some(Err("transport: operation timed out".into())));
    let notebooks = st.view.ui.status.clone();
    assert!(crate::copy::is_sync_failure(&notebooks), "{notebooks}");
    st.dispatch_settings(off());
    assert_eq!(st.view.ui.status, notebooks);
}

// ---- the coins of a transaction signed elsewhere ------------------------------

/// The signer finalized its inputs itself: only the witness is left.
fn finalized(mut psbt: bitcoin::Psbt) -> bitcoin::Psbt {
    for i in psbt.inputs.iter_mut() {
        let (key, sig) = i.partial_sigs.iter().next().map(|(k, s)| (*k, *s)).unwrap();
        i.final_script_witness = Some(bitcoin::Witness::p2wpkh(&sig, &key.inner));
        i.partial_sigs.clear();
    }
    psbt
}

/// Review shows the amounts of the transaction this app built. A returned file
/// with other ones is refused, also when its inputs are finalized (nothing
/// checks those signatures); one without them reads the same as an honest one.
#[test]
fn review_never_takes_an_amount_from_the_signed_file() {
    let refused = "The coins in this signed file don't match the transaction you exported, so it can't be checked. Export the transaction again and sign that file.";
    let row = |st: &State| {
        let c = &st.view.confirm;
        (c.confirm_fee_line.clone(), c.confirm_total_sats.clone(), format!("{:?}", c.confirm_inputs))
    };
    for finalize in [false, true] {
        let ready = || {
            let (st, psbt) = outside_signed_note();
            (st, if finalize { finalized(psbt) } else { psbt })
        };
        let (mut st, psbt) = ready();
        let fee = st.built_psbt.as_ref().unwrap().fee;
        assert!(fee > 100, "{fee}");
        st.set_confirm_from_psbt(psbt);
        assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.ui.status);
        let honest = row(&st);
        assert!(honest.0.starts_with(&format!("{} sats", commas(fee))), "{honest:?}");

        // Lowered by less than the fee, raised, and another address.
        let other = Recipient::parse(Network::Regtest, &stranger(true)).unwrap().spk;
        let changes: [&dyn Fn(&mut bitcoin::TxOut); 3] = [
            &|o| o.value -= bitcoin::Amount::from_sat(100),
            &|o| o.value += bitcoin::Amount::from_sat(1_000),
            &|o| o.script_pubkey = other.clone().into(),
        ];
        for (n, change) in changes.iter().enumerate() {
            let (mut st, mut psbt) = ready();
            change(psbt.inputs[0].witness_utxo.as_mut().unwrap());
            let before = st.view.ui.screen;
            st.set_confirm_from_psbt(psbt);
            assert_eq!(st.view.ui.status, refused, "finalized {finalize}, change {n}");
            assert_eq!(st.view.ui.screen, before);
            assert!(st.pending_broadcast.is_none() && st.signed_psbt.is_none() && !st.view.ui.psbt_signed);
        }

        // Removed: ours are used, for Review and for the file that is sent.
        let (mut st, mut psbt) = ready();
        psbt.inputs[0].witness_utxo = None;
        st.set_confirm_from_psbt(psbt);
        assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.ui.status);
        assert_eq!(row(&st), honest);
        assert_adds_up(&st);
        let ours = st.built_psbt.as_ref().unwrap().psbt.inputs[0].witness_utxo.clone();
        assert!(ours.is_some());
        assert_eq!(st.signed_psbt.as_ref().unwrap().inputs[0].witness_utxo, ours);

        // Removed, with an invented funding transaction in its place.
        let (mut st, mut psbt) = ready();
        let own = psbt.inputs[0].witness_utxo.take().unwrap();
        let mut invented = psbt.unsigned_tx.clone();
        let out = bitcoin::TxOut { value: own.value - bitcoin::Amount::from_sat(100), ..own };
        invented.output = vec![out; psbt.unsigned_tx.input[0].previous_output.vout as usize + 1];
        psbt.inputs[0].non_witness_utxo = Some(invented);
        st.set_confirm_from_psbt(psbt);
        assert_eq!((st.view.ui.screen, st.view.ui.status.as_str()), (Route::Confirm, ""));
        assert_eq!(row(&st), honest, "finalized {finalize}: an invented funding transaction");

        // Not known here either: no fee can be shown, so nothing is.
        let (mut st, psbt) = ready();
        st.built_psbt.as_mut().unwrap().psbt.inputs[0].witness_utxo = None;
        st.set_confirm_from_psbt(psbt);
        assert_ne!(st.view.ui.screen, Route::Confirm);
        assert_eq!(st.view.ui.status, "The amount of a coin in this transaction is missing, so its fee can't be shown. Make the transaction again.");
    }
}

/// A login typed without its `@` reads as a host and a port: no error quotes it.
#[test]
fn a_node_address_error_never_quotes_what_was_typed() {
    for typed in ["alice:s3cret", "[::1]:s3cret", "[::1]s3cret", "http://alice:s3cret", "alice:s3cret://h", "s3cret 1://h"] {
        let core = compose_core_url(typed, Network::Regtest).unwrap_err();
        assert!(!core.contains("s3cret") && !core.contains("alice"), "{typed}: {core}");
        let electrum = compose_electrum_url(&typed.replace("http://", "tcp://"), Network::Regtest).unwrap_err();
        assert!(!electrum.contains("s3cret") && !electrum.contains("alice"), "{typed}: {electrum}");
    }
    assert_eq!(compose_core_url("alice:s3cret", Network::Regtest).unwrap_err(), "invalid port");
    assert_eq!(compose_electrum_url("alice:s3cret", Network::Regtest).unwrap_err(), "invalid port");
}

/// An address that does not parse was never sent to: no node said anything.
#[test]
fn a_broadcast_to_a_bad_node_address_says_to_check_it() {
    use app_core::chain::{AnyTransport, Transport};
    for base in [
        "http://alice:s3cret",
        "http://alice:s3cret:80",
        "bitcoind+alice",
        "bitcoind+http://alice:s3cret",
        "bitcoind+http://:8332",
        "bitcoind+s3cret://h",
        "electrum+tcp://alice:s3cret",
        "electrum+tcp://s3cret",
        "electrum+http://alice:s3cret",
    ] {
        let raw = AnyTransport::new(base, None).and_then(|t| t.post_text("/tx", String::new())).unwrap_err().to_string();
        for next in ["", "Send it again from Activity."] {
            assert_eq!(
                broadcast_refused("Could not publish", &raw, base, None, next),
                "Could not publish: The node address isn't valid. Check it in Settings.",
                "{base}"
            );
        }
    }
}

/// The same for an address that was saved as typed: the scans that then fail
/// name the problem only. The errors come from the real transports.
#[test]
fn a_scan_with_a_bad_node_address_never_quotes_it() {
    use app_core::chain::{AnyTransport, Transport};
    for (typed, why) in [
        ("bitcoind+http://alice:s3cret", "http: bitcoind+ URL: invalid port"),
        ("bitcoind+http://[::1]:s3cret", "http: bitcoind+ URL: invalid port"),
        ("bitcoind+http://alice:s3cret:8332", "http: bitcoind+ URL: invalid host"),
        ("bitcoind+s3cret://h", "http: unsupported bitcoind+ scheme"),
        ("electrum+tcp://alice:s3cret", "http: electrum+tcp URL: invalid port"),
        ("electrum+tcp://alice:s3cret:50001", "http: electrum+tcp URL: invalid host"),
        ("electrum+tcp://s3cret", "http: electrum+tcp URL missing a port"),
        ("electrum+http://alice:s3cret", "http: electrum+ URL: only the tcp scheme is supported"),
        ("http://alice:s3cret", "http: node URL: builder error: invalid port number"),
        ("http://alice:s3cret:80", "http: node URL: builder error: invalid port number"),
    ] {
        let raw = AnyTransport::new(typed, None).and_then(|t| t.get_text("/blocks/tip/height")).unwrap_err().to_string();
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        st.node_urls.insert("regtest".into(), typed.into());
        st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Wallet));
        end_scan(&mut st, Some(Err(raw.clone())));
        assert_eq!(st.view.ui.status, format!("Couldn't refresh your notes: {why}"), "{typed}");
        end_wallet_scan(&mut st, Err(&raw), Err(&raw), Err(&raw));
        assert_eq!(st.view.ui.status, format!("Couldn't refresh your notes: {why}"), "{typed}");
        fail_spending_scan(&mut st, &raw);
        assert_eq!(st.view.ui.status, crate::copy::spending_scan_failed(crate::copy::SPENDING_ADDRESS_INVALID), "{typed}");
    }
}

// ---- a scan of the whole wallet -----------------------------------------------

/// The end of a refresh on the Wallet tab: the open notebook, the other one,
/// and the change chain.
fn end_wallet_scan(st: &mut State, open: Result<(), &str>, other: Result<(), &str>, change: Result<(), &str>) {
    st.set_sync_status(crate::copy::SYNCING);
    let shown = st.view.ui.status.to_string();
    end_wallet_scan_over(st, &shown, open, other, change);
}

/// The same with `shown` on screen when it ends.
pub(super) fn end_wallet_scan_over(st: &mut State, shown: &str, open: Result<(), &str>, other: Result<(), &str>, change: Result<(), &str>) {
    use app_core::notes_core::bundle::SyncBundle;
    let found = |r: Result<(), &str>| {
        r.map(|_| SyncBundle { network: "regtest".into(), full: true, tip_height: 2, ..Default::default() }).map_err(str::to_string)
    };
    let r = WalletStoresRefreshResult {
        purpose: WalletStoresPurpose::Coins,
        fp8: st.notebooks_fp8.clone().unwrap(),
        network: st.network,
        account: st.account,
        current_index: Some(0),
        current_address: st.ident.as_ref().map(|i| i.address.clone()),
        current_statuses: Vec::new(),
        current_dropped_lookup: HashMap::new(),
        current_dropped_unspent: HashMap::new(),
        results: vec![
            NotebookBundleResult { index: 0, bundle: found(open) },
            NotebookBundleResult { index: 1, bundle: found(other) },
        ],
        change: change.map(|_| Vec::new()).map_err(str::to_string),
    };
    st.view.ui.status = shown.into();
    st.apply_wallet_stores_refresh_result(r);
}

#[test]
fn a_failed_refresh_of_the_wallet_tab_says_so_until_one_goes_well() {
    let failed = "couldn't reach the network — tap refresh to retry";
    let down = || Err("transport: operation timed out");
    for (open, other, change) in [(down(), down(), down()), (Ok(()), down(), Ok(())), (Ok(()), Ok(()), down())] {
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Wallet));
        assert_eq!(st.view.ui.screen, Route::Coins);
        end_wallet_scan(&mut st, open, other, change);
        assert_eq!(st.view.ui.status, failed, "{open:?} {other:?} {change:?}");

        // The spending wallet's scan follows on its own; it does not hide this.
        st.show_spending_scan(SpendingScanStart::AfterNotebooks);
        assert_eq!(st.view.ui.status, failed);
        pass_spending_scan(&mut st);
        assert_eq!(st.view.ui.status, failed);
        // Unless it fails too.
        fail_spending_scan(&mut st, "transport: operation timed out");
        assert_eq!(st.view.ui.status, crate::copy::spending_scan_failed(crate::copy::SPENDING_OFFLINE));

        end_wallet_scan(&mut st, Ok(()), Ok(()), Ok(()));
        assert_eq!(st.view.ui.status, "", "the next good scan clears it");
        // The control: the spending scan still speaks when nothing failed.
        st.set_sync_status(crate::copy::SCANNING_SPENDING);
        assert_eq!(st.view.ui.status, "scanning spending wallet…");
        pass_spending_scan(&mut st);
        assert_eq!(st.view.ui.status, "");
    }
    // Settings pins the status and has no refresh button.
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Settings));
    fail_spending_scan(&mut st, "transport: operation timed out");
    end_wallet_scan(&mut st, Ok(()), down(), Ok(()));
    assert_eq!(st.view.ui.status, "Couldn't reach the network. Check your connection or your node in Settings.");
    end_wallet_scan(&mut st, Ok(()), Ok(()), Ok(()));
    assert_eq!(st.view.ui.status, "");
}

/// A refresh of the Wallet tab can end after the user has moved on. Only a
/// screen with a refresh of its own, or Settings, gives its result; any other
/// keeps its own message and loses only this scan's progress.
#[test]
fn a_wallet_refresh_that_ends_on_a_form_leaves_its_status_alone() {
    let down = || Err("transport: operation timed out");
    let on_tab = |tab| {
        let mut st = wallet(ABANDON, &[50_000], &[60_000], &[]);
        st.dispatch_ui(crate::UiAction::SelectTab(tab));
        st
    };
    let sweep = || {
        let mut st = on_tab(crate::ShellTab::Wallet);
        open_sweep(&mut st, "sweep");
        assert_eq!(st.view.ui.screen, Route::Sweep);
        st
    };
    let compose = || {
        let mut st = on_tab(crate::ShellTab::Notes);
        st.dispatch_notebooks(crate::NotebooksAction::OpenNotebook(0));
        st.dispatch_home(crate::HomeAction::ComposeOpen);
        st.on_pick_contact("self".into());
        assert_eq!(st.view.ui.screen, Route::Compose);
        st
    };
    let review = || {
        let mut st = wallet(ABANDON, &[50_000], &[60_000], &[]);
        note_to_review(&mut st, None, vec![], "");
        assert_eq!(st.view.ui.screen, Route::Confirm);
        st
    };
    let forms: [&dyn Fn() -> State; 3] = [&sweep, &compose, &review];
    for form in forms {
        let mut st = form();
        for (open, other, change) in
            [(down(), down(), down()), (down(), Ok(()), Ok(())), (Ok(()), down(), Ok(())), (Ok(()), Ok(()), down()), (Ok(()), Ok(()), Ok(()))]
        {
            for own in ["", "The form's own message"] {
                let what = format!("{:?} {open:?} {other:?} {change:?}", st.view.ui.screen);
                end_wallet_scan_over(&mut st, own, open, other, change);
                assert_eq!(st.view.ui.status, own, "{what}");
                end_wallet_scan(&mut st, open, other, change);
                assert_eq!(st.view.ui.status, "", "{what}: the progress text goes");
            }
        }
        // A failure carried over from another screen goes with the next good scan.
        end_wallet_scan_over(&mut st, crate::copy::SYNC_FAILED, Ok(()), Ok(()), Ok(()));
        assert_eq!(st.view.ui.status, "");
        // Results that the store refuses are a failure too.
        st.store.as_mut().unwrap().identity_fingerprint = "00".repeat(32);
        end_wallet_scan_over(&mut st, "The form's own message", Ok(()), Ok(()), Ok(()));
        assert_eq!(st.view.ui.status, "The form's own message");
    }

    // With the spending wallet on, its scan follows on its own and is as quiet.
    // No other test scans these accounts: the scan lane is shared.
    let mut account = 100;
    for form in forms {
        let mut st = form();
        st.store.as_mut().unwrap().spending.enabled = true;
        let mut follow = |st: &mut State, own: &str| {
            account += 1;
            set_account(st, account);
            end_wallet_scan_over(st, own, Ok(()), Ok(()), Ok(()));
            assert!(st.scan_gate.spending_busy(), "the scan that follows started");
            assert_eq!(st.view.ui.status, own, "{:?}: at its start", st.view.ui.screen);
        };
        for own in ["", "The form's own message"] {
            for passes in [true, false] {
                follow(&mut st, own);
                if passes { pass_spending_scan(&mut st) } else { fail_spending_scan(&mut st, "transport: operation timed out") }
                assert_eq!(st.view.ui.status, own, "{:?} passes={passes}", st.view.ui.screen);
            }
        }
        // Progress carried over from another screen goes, whatever the end; an
        // older failure of this scan goes with a good one.
        follow(&mut st, "");
        st.view.ui.status = crate::copy::SCANNING_SPENDING.into();
        fail_spending_scan(&mut st, "transport: operation timed out");
        assert_eq!(st.view.ui.status, "");
        follow(&mut st, "");
        st.view.ui.status = crate::copy::spending_scan_failed("timed out");
        pass_spending_scan(&mut st);
        assert_eq!(st.view.ui.status, "");
        // The control: one asked for directly joins it and is shown.
        follow(&mut st, "");
        st.spending_refresh_async();
        assert_eq!(st.view.ui.status, crate::copy::SCANNING_SPENDING);
        fail_spending_scan(&mut st, "transport: operation timed out");
        assert_eq!(st.view.ui.status, crate::copy::spending_scan_failed(crate::copy::SPENDING_OFFLINE));
    }

    // The controls: the screens with a refresh, and Settings in its own words.
    let home = || {
        let mut st = on_tab(crate::ShellTab::Notes);
        st.dispatch_notebooks(crate::NotebooksAction::OpenNotebook(0));
        st
    };
    let activity = || {
        let mut st = home();
        st.dispatch_ui(crate::UiAction::OpenActivity);
        st
    };
    for (mut st, screen, want) in [
        (on_tab(crate::ShellTab::Notes), Route::Notebooks, crate::copy::SYNC_FAILED),
        (home(), Route::Home, crate::copy::SYNC_FAILED),
        (on_tab(crate::ShellTab::Wallet), Route::Coins, crate::copy::SYNC_FAILED),
        (activity(), Route::Activity, crate::copy::SYNC_FAILED),
        (on_tab(crate::ShellTab::Settings), Route::Settings, crate::copy::SYNC_FAILED_SETTINGS),
    ] {
        assert_eq!(st.view.ui.screen, screen);
        end_wallet_scan(&mut st, Ok(()), down(), Ok(()));
        assert_eq!(st.view.ui.status, want, "{screen:?}");
    }
}

/// Only the spending wallet's scan that follows a refresh on its own keeps
/// quiet about itself. One that the user starts says that it runs and ends as
/// it always did, also when it joins the one that follows. The scans are
/// started by the app's own actions; only their ends are made here.
#[test]
fn a_spending_scan_the_user_starts_is_shown_after_a_failed_refresh() {
    // No other test scans these accounts: the scan lane is shared.
    const OWN: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
    let failed = crate::copy::SYNC_FAILED;
    let running = crate::copy::SCANNING_SPENDING;
    let on_wallet = |account: u32| {
        let mut st = wallet(OWN, &[50_000], &[], &[]);
        set_account(&mut st, account);
        st.store.as_mut().unwrap().spending.enabled = true;
        st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Wallet));
        assert_eq!(st.view.ui.screen, Route::Coins);
        assert!(st.spending_capable && !st.scan_gate.spending_busy());
        st
    };
    let status = |st: &State| st.view.ui.status.to_string();
    let fail_refresh = |st: &mut State| end_wallet_scan(st, Ok(()), Err("transport: operation timed out"), Ok(()));
    let deep = |st: &mut State| st.dispatch_coins(crate::CoinsAction::SpendingScanDeep);
    let segment = |st: &mut State| st.on_set_coins_segment("spending".into());

    // The one that follows keeps the failure, while it runs and at its end.
    let mut st = on_wallet(20);
    fail_refresh(&mut st);
    assert!(st.scan_gate.spending_busy(), "the scan that follows started");
    assert_eq!(status(&st), failed);
    pass_spending_scan(&mut st);
    assert_eq!(status(&st), failed);

    for (account, start) in [(21, &deep as &dyn Fn(&mut State)), (22, &segment)] {
        // The user joins the one that follows: it is shown, and its success clears.
        let mut st = on_wallet(account);
        fail_refresh(&mut st);
        start(&mut st);
        assert_eq!(status(&st), running);
        pass_spending_scan(&mut st);
        assert_eq!(status(&st), "");

        // The user starts one while a failure is on screen and none runs.
        let mut st = on_wallet(account + 10);
        st.set_sync_status(failed);
        start(&mut st);
        assert!(st.scan_gate.spending_busy());
        assert_eq!(status(&st), running);
        // A refresh that fails meanwhile is newer: this scan's success keeps it.
        fail_refresh(&mut st);
        assert_eq!(status(&st), failed);
        pass_spending_scan(&mut st);
        assert_eq!(status(&st), failed);

        // Alone, its success clears and its failure shows.
        for (n, passes) in [(20, true), (30, false)] {
            let mut st = on_wallet(account + n);
            st.set_sync_status(failed);
            start(&mut st);
            assert_eq!(status(&st), running);
            if passes {
                pass_spending_scan(&mut st);
                assert_eq!(status(&st), "");
            } else {
                fail_spending_scan(&mut st, "transport: operation timed out");
                assert_eq!(status(&st), crate::copy::spending_scan_failed(crate::copy::SPENDING_OFFLINE));
            }
        }
    }

    // A second start of a running scan leaves another message alone.
    let mut st = on_wallet(23);
    deep(&mut st);
    st.view.ui.status = "Another message".into();
    deep(&mut st);
    assert_eq!(status(&st), "Another message");
}

/// After a switch of the account, the refresh of the new one joins the scan of
/// the old one, whose result is dropped. The new account's own scan follows
/// then; when it can't, or nobody asked for one, the progress text goes. A
/// status that has replaced it stays.
#[test]
fn a_refresh_that_joined_another_accounts_scan_really_ends() {
    // No other test scans these accounts: the scan lane is shared.
    const OWN: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
    let running = crate::copy::SCANNING_SPENDING;
    let pick = |st: &mut State, account: u32| {
        st.dispatch_settings(crate::SettingsAction::OpenAccountPicker);
        st.dispatch_account_picker(crate::AccountPickerAction::PickAccount(account as i32));
        assert_eq!((st.account, st.view.ui.screen), (account, Route::Notebooks));
    };
    let old_ends = |st: &mut State, old: u32| end_spending_scan_of(st, old, Err("timed out".into()));
    // `old`'s scan runs, after a refresh of the Wallet tab.
    let scanning = |old: u32| {
        let mut st = wallet(OWN, &[50_000], &[], &[]);
        for account in [old + 1, old] {
            pick(&mut st, account);
            st.store.as_mut().unwrap().spending.enabled = true;
            st.save_spending();
        }
        st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Wallet));
        assert!(!st.scan_gate.spending_busy());
        end_wallet_scan(&mut st, Ok(()), Ok(()), Ok(()));
        assert!(st.scan_gate.spending_busy());
        assert_eq!(st.view.ui.status, running);
        st
    };
    let switched = |old: u32| {
        let mut st = scanning(old);
        pick(&mut st, old + 1);
        assert!(st.store.as_ref().unwrap().spending.enabled && st.scan_gate.spending_busy());
        assert_eq!(st.view.ui.status, running, "it joined");
        st
    };

    // Its own scan runs, and ends as any other.
    let mut st = switched(60);
    old_ends(&mut st, 60);
    assert!(st.scan_gate.spending_busy(), "a scan of the new account runs");
    assert_eq!(st.view.ui.status, running);
    pass_spending_scan(&mut st);
    assert!(st.spending_scanned && !st.scan_gate.spending_busy());
    assert_eq!(st.view.ui.status, "");

    // Another message stays when that scan starts.
    let mut st = switched(62);
    st.view.ui.status = "Another message".into();
    old_ends(&mut st, 62);
    assert!(st.scan_gate.spending_busy());
    assert_eq!(st.view.ui.status, "Another message");

    // The wallet is off by then: no scan, and no text about one.
    for (old, shown, want) in [(64, running, ""), (66, "Another message", "Another message")] {
        let mut st = switched(old);
        st.store.as_mut().unwrap().spending.enabled = false;
        st.view.ui.status = shown.into();
        old_ends(&mut st, old);
        assert!(!st.scan_gate.spending_busy());
        assert_eq!(st.view.ui.status, want);
    }

    // Asked for by the old account only: nothing more is scanned.
    let mut st = scanning(68);
    st.dispatch_coins(crate::CoinsAction::SpendingScanDeep);
    set_account(&mut st, 69);
    st.activate(OWN, false).unwrap();
    old_ends(&mut st, 68);
    assert!(!st.scan_gate.spending_busy());
    assert_eq!(st.view.ui.status, "");

    // Back on the old account before its scan ends: that result counts.
    let mut st = switched(70);
    pick(&mut st, 70);
    pass_spending_scan(&mut st);
    assert!(st.spending_scanned && !st.scan_gate.spending_busy());
}

/// A wallet scan that was fetched but that the store refuses (here: another
/// identity's) has failed too.
#[test]
fn a_wallet_scan_the_store_refuses_says_so() {
    for tab in [crate::ShellTab::Wallet, crate::ShellTab::Settings] {
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        st.dispatch_ui(crate::UiAction::SelectTab(tab));
        let own = std::mem::replace(&mut st.store.as_mut().unwrap().identity_fingerprint, "00".repeat(32));
        end_wallet_scan(&mut st, Ok(()), Ok(()), Ok(()));
        assert!(st.view.ui.status.starts_with("Couldn't update your notes: "), "{}", st.view.ui.status);
        st.store.as_mut().unwrap().identity_fingerprint = own;
        end_wallet_scan(&mut st, Ok(()), Ok(()), Ok(()));
        assert_eq!(st.view.ui.status, "");
    }
}

/// A node that answers that it rescans was reached: the notes' scans say so,
/// like the spending wallet's.
#[test]
fn a_notes_refresh_during_a_rescan_names_the_rescan() {
    let raw = "transport: your node is rescanning its wallet — 42% done, try again shortly";
    let want = "Couldn't refresh your notes: your node is rescanning its wallet — 42% done, try again shortly";
    for tab in [crate::ShellTab::Wallet, crate::ShellTab::Settings] {
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        st.dispatch_ui(crate::UiAction::SelectTab(tab));
        end_scan(&mut st, Some(Err(raw.into())));
        assert_eq!(st.view.ui.status, want);
        end_wallet_scan(&mut st, Ok(()), Ok(()), Ok(()));
        assert_eq!(st.view.ui.status, "");
        end_wallet_scan(&mut st, Err(raw), Err(raw), Err(raw));
        assert_eq!(st.view.ui.status, want);
        end_wallet_scan(&mut st, Ok(()), Ok(()), Ok(()));
        assert_eq!(st.view.ui.status, "");
    }
}

/// A node or server that answers with an error was reached: the notes' scans
/// give its reason, without the login or a URL. Only one that was not reached
/// gets the connection text. The HTTP errors come from the real transport.
#[test]
fn a_notes_refresh_the_node_refused_is_not_called_offline() {
    use app_core::chain::{AnyTransport, Transport};
    let answer = |scheme: &str, status: &str, body: &str| {
        let len = body.len();
        let reply = format!("HTTP/1.1 {status}\r\ncontent-length: {len}\r\nconnection: close\r\n\r\n{body}");
        let node = format!("{scheme}://{}", answering_server(reply));
        let login = ("alice".into(), zeroize::Zeroizing::new("hunter2".into()));
        AnyTransport::new(&node, Some(login)).unwrap().get_text("/blocks/tip/height").unwrap_err().to_string()
    };
    let refresh = crate::copy::SYNC_FAILED;
    let settings = crate::copy::SYNC_FAILED_SETTINGS;
    for (raw, on_wallet, on_settings) in [
        (
            answer("bitcoind+http", "401 Unauthorized", ""),
            "Couldn't refresh your notes: http: 401: bitcoind rejected the RPC username or password",
            None,
        ),
        (
            answer("http", "401 Unauthorized", "no such login alice:hunter2"),
            "Couldn't refresh your notes: http: 401: no such login",
            None,
        ),
        (
            answer("bitcoind+http", "500 Internal Server Error", "Work queue depth exceeded"),
            "Couldn't refresh your notes: http: 500: non-JSON response from bitcoind",
            None,
        ),
        ("http: 429".into(), "Couldn't refresh your notes: the server is busy. Wait a moment and try again.", None),
        (
            "http: 500: upstream http://alice:hunter2@10.0.0.5:8332/ failed".into(),
            "Couldn't refresh your notes: http: 500: upstream failed",
            None,
        ),
        ("transport: error sending request for url (http://alice:hunter2@10.0.0.5:8332/): reset".into(), refresh, Some(settings)),
    ] {
        for (tab, want) in [(crate::ShellTab::Wallet, on_wallet), (crate::ShellTab::Settings, on_settings.unwrap_or(on_wallet))] {
            let mut st = wallet(ABANDON, &[50_000], &[], &[]);
            st.node_urls.insert("regtest".into(), "bitcoind+http://10.0.0.5:8332".into());
            st.core_rpc_migrate_pending.insert("regtest".into());
            let login = super::node_url_tests::old_login("alice", "hunter2");
            st.keys.core_rpc_session_creds.insert("regtest".into(), login);
            st.dispatch_ui(crate::UiAction::SelectTab(tab));
            for wallet_wide in [false, true] {
                if wallet_wide {
                    end_wallet_scan(&mut st, Ok(()), Err(&raw), Ok(()));
                } else {
                    end_scan(&mut st, Some(Err(raw.clone())));
                }
                assert_eq!(st.view.ui.status, want, "{raw} wallet_wide={wallet_wide}");
                assert!(crate::copy::is_sync_failure(want) && crate::copy::is_notes_sync_failure(want), "{want}");
                // The spending wallet's scan that follows does not hide it.
                st.show_spending_scan(SpendingScanStart::AfterNotebooks);
                pass_spending_scan(&mut st);
                assert_eq!(st.view.ui.status, want);
                end_wallet_scan(&mut st, Ok(()), Ok(()), Ok(()));
                assert_eq!(st.view.ui.status, "", "the next good scan clears it");
            }
        }
    }
}

// ---- Activity -----------------------------------------------------------------

/// Activity has no form to go back to, so a fee that is too low gets advice
/// that works there, for a note and for a plain transaction.
#[test]
fn a_fee_refused_on_activity_never_says_to_go_back() {
    let mut st = wallet(ABANDON, &[200_000], &[], &[]);
    note_to_review(&mut st, Some(&stranger(false)), vec![], "1500");
    let pending = st.pending_broadcast.clone().unwrap();
    let PendingPayload::Compose { composed, text, private, change_to, created_at, .. } = &pending.payload else { panic!() };
    app_core::compose::record_composed_note(st.store.as_mut().unwrap(), text, *private, change_to.as_deref(), *created_at, composed);
    st.on_confirm_cancel();
    st.dispatch_ui(crate::UiAction::OpenActivity);
    let low = || Err("http: 400: min relay fee not met, 1 < 2".to_string());
    for (id, new_id, thing, again) in [
        (pending.txid.clone(), "ab".repeat(32), "note", "write it again"),
        ("ef".repeat(32), "cd".repeat(32), "transaction", "make it again"),
    ] {
        let why = format!("Your node turned this {thing} down because the fee is too low.");
        st.apply_act_retry_result(ActRetryResult { ref_id: id.clone(), result: low() });
        assert_eq!(
            st.view.ui.status,
            format!("Could not send again: {why} If it has Speed up, use that to raise the fee. If not, {again} with a higher fee.")
        );
        st.refresh_status_flags();
        assert!(!st.view.ui.status_fee_too_low, "no Change fee button here");
        // Speed up renames a note to its replacement before it sends that.
        let mut bumped = composed.clone();
        bumped.tx.txid_hex = new_id.clone();
        let renamed = app_core::compose::record_bumped_note(st.store.as_mut().unwrap(), &id, &bumped);
        assert_eq!(renamed.is_some(), thing == "note");
        st.apply_act_bump_result(ActBumpResult { ref_id: id, txid: new_id, fee: 1, new_rate: 1.0, result: low() });
        assert_eq!(st.view.ui.status, format!("Could not speed up: {why} Use Speed up again with a higher fee."));
        st.refresh_status_flags();
        assert!(!st.view.ui.status_fee_too_low);
    }
    // The control: a form keeps its text and its button.
    st.view.ui.status = st.broadcast_refused("Could not publish", "http: 400: min relay fee not met, 1 < 2", "");
    st.refresh_status_flags();
    assert!(st.view.ui.status_fee_too_low);
}

// ---- the sweep form's problem line ---------------------------------------------

/// `sweepCostIsProblem` on Android looks for "nothing to".
#[test]
fn combining_fewer_than_two_coins_reads_as_a_problem() {
    let line = "nothing to combine — needs at least 2 coins";
    for (coins, ok) in [(&[][..], false), (&[50_000][..], false), (&[50_000, 60_000][..], true)] {
        for material in [ABANDON, TPUB] {
            for external in [false, true] {
                let mut st = wallet(material, coins, &[], &[]);
                if external {
                    let mut funder = wallet(ABANDON, &[], &[], &[]);
                    add_spending(&mut funder, 500_000);
                    st.funding = funder.spending_source.clone();
                    st.funding_coins = funder.spending_coins.clone();
                }
                open_sweep(&mut st, "consolidate");
                toggle_external(&mut st, external);
                assert_eq!(st.view.sweep.sweep_cost_line == line, !ok, "{}: {}", coins.len(), st.view.sweep.sweep_cost_line);
                st.on_sweep_send();
                let went = matches!(st.view.ui.screen, Route::Confirm | Route::ExportPsbt);
                assert_eq!(went, ok, "{} external {external}: {}", coins.len(), st.view.ui.status);
            }
        }
    }
    // One coin can still be sent out.
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    open_sweep(&mut st, "sweep");
    assert!(st.view.sweep.sweep_cost_line.starts_with("sweeps 50000 sats"), "{}", st.view.sweep.sweep_cost_line);
}

/// The switch, as a front end moves it: the input, then the action.
fn toggle_external(st: &mut State, on: bool) {
    crate::ViewInput::SweepFundExternal(on).apply(&mut st.view);
    st.dispatch_sweep(crate::SweepAction::ToggleSweepFundExternal(on));
}

#[test]
fn choosing_an_external_wallet_updates_the_cost_line_first() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[]);
    open_sweep(&mut st, "sweep");
    assert!(st.funding.is_none());
    toggle_external(&mut st, true);
    assert_eq!(st.view.ui.screen, Route::FundingWallets);
    assert_eq!(st.view.sweep.sweep_cost_line, "sweeps 50000 sats in full — pick an external wallet for the fee");
}

/// "Pay the fee from another wallet", with a wallet picked from the list it
/// opens: the form knows it, whatever the wallet holds.
#[test]
fn a_wallet_chosen_for_the_fee_is_known_to_the_form() {
    let _g = super::funding_activation_tests::LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let fw = app_core::funding::FundingWallet::create(TPUB, "", Network::Regtest).unwrap();
    let src = FundingSource::parse(TPUB, Network::Regtest).unwrap();
    let choose = |st: &mut State, coins: &[u64]| {
        let from = st.view.ui.screen;
        assert_eq!(from, Route::FundingWallets);
        st.funding_act = Some(FundingActivation { gen: 3, id: fw.id.clone(), origin: from });
        let utxos = coins
            .iter()
            .map(|v| FundingUtxo { txid: "cd".repeat(32), vout: 0, value: *v, address: String::new(), chain: 0, index: 0, confirmed: true })
            .collect();
        let scan = app_core::funding::FundingScan { utxos, next_change_index: 0, used: vec![], next_receive_index: 0 };
        st.apply_funding_activation(3, fw.id.clone(), false, from, src.clone(), Ok(scan));
        st.settle_screens();
        assert_eq!(st.view.ui.screen, Route::Sweep);
    };
    let form = |kind: &str| {
        let mut st = wallet(ABANDON, &[50_000, 60_000], &[], &[]);
        st.funding_wallets = vec![fw.clone()];
        open_sweep(&mut st, kind);
        toggle_external(&mut st, true);
        assert!(!st.view.ui.funding_ready);
        st
    };
    for kind in ["sweep", "consolidate"] {
        let mut st = form(kind);
        choose(&mut st, &[500_000]);
        assert!(st.view.ui.funding_ready, "{kind}");
        assert!(st.view.sweep.funding_summary.contains("1 coin · 500000 sats"), "{}", st.view.sweep.funding_summary);
        assert!(st.view.sweep.sweep_cost_line.starts_with("destination receives 110000 sats"), "{}", st.view.sweep.sweep_cost_line);
        st.on_sweep_send();
        assert_eq!(st.view.ui.screen, Route::ExportPsbt, "{}", st.view.ui.status);

        // Removed from the list, then back: it is to be chosen again.
        let mut st = form(kind);
        choose(&mut st, &[500_000]);
        st.dispatch_ui(crate::UiAction::OpenFunding);
        st.settle_screens(); // the driver's step before each publish
        st.on_remove_funding_wallet(fw.id.clone());
        back(&mut st);
        st.settle_screens();
        assert_eq!((st.view.ui.screen, st.view.ui.funding_ready), (Route::Sweep, false));
        assert!(st.view.sweep.sweep_cost_line.ends_with("pick an external wallet for the fee"), "{}", st.view.sweep.sweep_cost_line);

        // An empty one is chosen too, and the form says what is wrong with it.
        let mut st = form(kind);
        choose(&mut st, &[]);
        assert!(st.view.ui.funding_ready, "{kind}");
        // Android's `sweepCostIsProblem` goes by this start.
        assert!(st.view.sweep.sweep_cost_line.starts_with("balance of the external wallet is 0 sats"), "{}", st.view.sweep.sweep_cost_line);
        assert_eq!(st.view.ui.status, "", "said once");
        st.on_sweep_send();
        assert_eq!(st.view.ui.status, "Balance of the external wallet is 0 sats. Add funds to it or choose another one.");
    }

    // A wallet whose coins are not loaded (a send dropped them) is not called empty.
    let mut st = form("sweep");
    choose(&mut st, &[500_000]);
    st.funding_coins.clear();
    toggle_external(&mut st, false);
    toggle_external(&mut st, true);
    assert_eq!((st.view.ui.screen, st.view.ui.funding_ready), (Route::FundingWallets, false));
    assert!(!st.view.sweep.sweep_cost_line.contains("0 sats."), "{}", st.view.sweep.sweep_cost_line);
}

/// What a failed scan of the spending wallet says, per kind of failure; all of
/// them count as its failure, and a good scan ends them.
#[test]
fn a_failed_spending_scan_says_its_kind_in_a_sentence() {
    use crate::copy::*;
    let core = "bitcoind+http://10.0.0.5:8332";
    let web = "http://10.0.0.5:3000";
    for (node, raw, why) in [
        (core, "transport: operation timed out", SPENDING_OFFLINE),
        (core, "http: 401: non-JSON response from bitcoind", SPENDING_LOGIN_REFUSED),
        (core, "http: 403: forbidden", SPENDING_LOGIN_REFUSED),
        (web, "http: 401: no", SPENDING_SERVER_ERROR), // takes no login
        (web, "http: 429: Too Many Requests", NOTES_SERVER_BUSY),
        (web, "http: 502: <html>hunter2", SPENDING_SERVER_ERROR),
        (web, "response: expected value", SPENDING_SERVER_ERROR),
        (core, "http: bitcoind+ URL: invalid port", SPENDING_ADDRESS_INVALID),
        (core, "transport: your node is rescanning its wallet", "your node is rescanning its wallet."),
        (web, "funding: hunter2", SPENDING_NOT_FINISHED),
    ] {
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        st.node_urls.insert("regtest".into(), node.into());
        st.dispatch_ui(crate::UiAction::SelectTab(crate::ShellTab::Settings));
        fail_spending_scan(&mut st, raw);
        assert_eq!(st.view.ui.status, format!("Couldn't update your spending wallet: {why}"), "{raw}");
        assert!(is_sync_failure(&st.view.ui.status) && !is_notes_sync_failure(&st.view.ui.status), "{raw}");
        pass_spending_scan(&mut st);
        assert_eq!(st.view.ui.status, "", "{raw}");
    }
}

/// The form's fixtures send to the address their label names.
#[test]
fn the_sweep_fixtures_send_where_the_label_says() {
    for (name, dest) in [("sweep-ready", crate::fixture::SENDER_A), ("consolidate-ready", crate::fixture::A0)] {
        let v = crate::fixture::fixture(name).unwrap();
        assert_eq!(v.ui.sweep_dest, dest, "{name}");
        let label = &v.sweep.sweep_to_label;
        assert!(label.ends_with(dest) || label.ends_with(&addr_short(dest)), "{name}: {label}");
    }
}
