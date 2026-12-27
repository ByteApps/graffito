//! What still works, with the same answers, once the session key is gone: the
//! address lists, "is this output ours", the scan inputs and the record of a
//! finished consolidation all come from `State::wallet_public`.

use super::money_text_tests::wallet;
use super::*;
use crate::Route;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

/// Build and sign a wallet consolidation into notebook `dest` through the real
/// handlers, forget the key, then let the broadcast result land. Returns the
/// transaction id.
fn consolidate_then_forget_the_key(st: &mut State, dest: u32) -> String {
    let (snap, txid) = consolidation(st, dest);
    st.keys.material.clear();
    st.apply_wconsol_broadcast_result(WConsolBroadcastResult { snap, result: Ok(txid.clone()) });
    txid
}

/// The first half: signed, not sent, with its transaction id.
fn consolidation(st: &mut State, dest: u32) -> (WConsolSnapshot, String) {
    st.fees = Some(FeeRates { fastest: 2.0, half_hour: 2.0, hour: 2.0, economy: 2.0, minimum: 1.0 });
    st.fees_fetched_at = Some(std::time::Instant::now());
    st.on_consolidate_wallet_open();
    let mut wc = st.wconsol.take().unwrap_or_else(|| panic!("{}", st.view.ui.status));
    wc.dest_index = dest;
    wc.dest_addr = st.nb_addrs[dest as usize].1.clone();
    wc.rate = 2.0;
    st.build_wconsol_confirm(wc);
    let pending = st.pending_broadcast.take().unwrap_or_else(|| panic!("{}", st.view.ui.status));
    let PendingPayload::WConsol { snap } = pending.payload else { panic!("kind {}", pending.kind) };
    let (txid, _) = decode_txid_vsize(&pending.raw_hex).unwrap();
    (snap, txid)
}

fn saved(st: &State, index: usize) -> Store {
    Store::load(&st.store_path_for(&st.nb_addrs[index].2)).unwrap()
}

#[test]
fn a_finished_consolidation_is_recorded_without_the_key() {
    for dest in [0usize, 1] {
        let mut st = wallet(ABANDON, &[50_000, 20_000], &[30_000], &[]);
        st.home_notes_shown = NOTES_WINDOW + 7;
        st.spending_scanned = true;
        let txid = consolidate_then_forget_the_key(&mut st, dest as u32);
        assert!(!st.has_material(), "landing the result needed the key");
        assert_eq!(st.view.ui.screen, Route::Notebooks);
        assert!(st.view.ui.status.starts_with("consolidated"), "{}", st.view.ui.status);

        let record = saved(&st, dest).txs.pop().expect("recorded in the destination");
        assert_eq!((record.kind.as_str(), record.txids.as_slice()), ("consolidate", &[txid.clone()][..]));
        assert_eq!(record.input_indexes, vec![0, 0, 1], "dest {dest}");
        assert!(saved(&st, 1 - dest).txs.is_empty(), "dest {dest}: the source has no record");
        for index in [0usize, 1] {
            let utxos = saved(&st, index).utxos;
            let (new, old): (Vec<_>, Vec<_>) = utxos.iter().partition(|u| u.txid == txid);
            assert_eq!(new.len(), usize::from(index == dest), "dest {dest} notebook {index}");
            assert!(!old.is_empty() && old.iter().all(|u| u.pending_spend), "dest {dest} notebook {index}: locked");
        }
        // The open notebook shows what its file says, not the older copy.
        let open = st.store.as_ref().unwrap();
        assert_eq!(open.txs.len(), usize::from(dest == 0), "dest {dest}");
        assert!(open.utxos.iter().filter(|u| u.txid != txid).all(|u| u.pending_spend), "dest {dest}");

        // Opening the wallet again with its key changes nothing.
        let look = |st: &mut State| {
            st.update_notebook_list();
            let files: Vec<_> =
                st.nb_addrs.iter().map(|(.., fp8)| std::fs::read(st.store_path_for(fp8)).unwrap()).collect();
            let wallet_level = (st.home_notes_shown, st.spending_scanned, st.spending_source.is_some());
            let lists = format!("{:?} {:?} {:?}", st.view.notebooks, st.nb_addrs, st.xacct_addrs);
            (files, serde_json::to_string(st.store.as_ref().unwrap()).unwrap(), wallet_level, lists)
        };
        let before = look(&mut st);
        st.activate(ABANDON, false).unwrap();
        let after = look(&mut st);
        assert_eq!(before.0, after.0, "dest {dest}: store files");
        assert_eq!(before.1, after.1, "dest {dest}: open store");
        assert_eq!(before.2, after.2, "dest {dest}: wallet lists");
        assert_eq!(before.3, after.3, "dest {dest}: notebook list");
    }
}

/// The open notebook's file cannot be read after the send: the store in memory
/// stays, and the status does not say that the list is up to date.
#[test]
fn a_consolidation_whose_list_cannot_be_read_again_says_so() {
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[30_000], &[]);
    // A directory in its place: neither the write nor the read works.
    let path = st.store_path_for(&st.nb_addrs[0].2);
    let _ = std::fs::remove_file(&path);
    std::fs::create_dir(&path).unwrap();
    consolidate_then_forget_the_key(&mut st, 1);
    assert_eq!(st.view.ui.status, crate::copy::COMBINED_NOT_REFRESHED);
    assert_eq!(st.view.ui.screen, Route::Notebooks);
    assert_eq!(st.store.as_ref().unwrap().utxos.len(), 2, "kept");
}

/// The file is unreadable when the consolidation ends and readable later: no
/// save of the older copy in memory reaches it, until the notebook is opened
/// again from it.
#[test]
fn a_file_that_could_not_be_read_again_is_not_overwritten() {
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[30_000], &[]);
    let path = st.store_path_for(&st.nb_addrs[0].2);
    let _ = std::fs::remove_file(&path);
    std::fs::create_dir(&path).unwrap();
    consolidate_then_forget_the_key(&mut st, 1);
    std::fs::remove_dir(&path).unwrap();
    let mut newer = st.store.clone().unwrap();
    newer.utxos.push(app_core::store::LedgerUtxo { txid: "e".repeat(64), vout: 7, value: 1, height: None, pending_spend: false });
    newer.save(&path).unwrap();
    let on_disk = std::fs::read(&path).unwrap();

    // The open notebook's own save, and a result that is recorded in it as in
    // any notebook of the wallet.
    st.save_store();
    assert_eq!(std::fs::read(&path).unwrap(), on_disk, "save_store");
    let fp8 = st.nb_addrs[0].2.clone();
    let open = st.notebook_store(0).unwrap();
    st.save_notebook(&open, &fp8);
    assert_eq!(std::fs::read(&path).unwrap(), on_disk, "save_notebook");
    // Another notebook is saved as before.
    let other = st.store_path_for(&st.nb_addrs[1].2);
    let store = st.notebook_store(1).unwrap();
    std::fs::remove_file(&other).unwrap();
    st.save_notebook(&store, &st.nb_addrs[1].2);
    assert!(other.exists());

    st.activate(ABANDON, false).unwrap();
    assert_eq!(st.store.as_ref().unwrap().utxos.len(), newer.utxos.len(), "opened from the file");
    st.store.as_mut().unwrap().utxos.clear();
    st.save_store();
    assert!(saved(&st, 0).utxos.is_empty(), "and saved again");
}

/// With no file there is nothing to keep: the store in memory is saved.
#[test]
fn a_missing_file_is_written_again() {
    let mut st = wallet(ABANDON, &[50_000], &[30_000], &[]);
    let path = st.store_path_for(&st.nb_addrs[0].2);
    let _ = std::fs::remove_file(&path);
    assert!(!st.reload_active_store());
    st.save_store();
    st.store.as_mut().unwrap().utxos.clear();
    st.save_store();
    assert!(saved(&st, 0).utxos.is_empty());
}

/// A broadcast result lands on the open notebook through the real path.
#[test]
fn a_second_consolidation_does_not_overwrite_an_unread_file() {
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[30_000], &[]);
    let path = st.store_path_for(&st.nb_addrs[0].2);
    let _ = std::fs::remove_file(&path);
    std::fs::create_dir(&path).unwrap();
    let (snap, _) = consolidation(&mut st, 0);
    let result = |txid: &str| WConsolBroadcastResult { snap: snap.clone(), result: Ok(txid.repeat(64)) };
    st.apply_wconsol_broadcast_result(result("a"));
    assert_eq!(st.view.ui.status, crate::copy::COMBINED_NOT_REFRESHED);
    std::fs::remove_dir(&path).unwrap();
    // What another writer left there, and no store of ours any more.
    std::fs::write(&path, "not read").unwrap();
    st.apply_wconsol_broadcast_result(result("b"));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "not read");
}

/// Let `result` land as the broadcast worker sends it.
fn land(st: &mut State, isolated: bool, result: WConsolBroadcastResult) {
    st.wallet_poster().post(move |st| st.apply_wconsol_broadcast_result(result));
    if isolated {
        st.drain_pending_isolated(&mut |_| {}, &mut |_| {});
    } else {
        st.drain_pending(&mut |_| {}, &mut |_| {});
    }
}

/// The file can be read again when the next result comes: that result is
/// recorded in what the file holds, with its coin locks, and saved. While it
/// cannot, the file stays as it is and the status says that nothing was saved.
#[test]
fn a_result_after_an_unread_file_is_recorded_in_the_fresh_copy() {
    let _g = super::funding_activation_tests::LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    for isolated in [true, false] {
        let mut st = wallet(ABANDON, &[50_000, 20_000], &[30_000], &[]);
        st.save_store();
        let path = st.store_path_for(&st.nb_addrs[0].2);
        let (snap, _) = consolidation(&mut st, 0);
        let result = |txid: &str| WConsolBroadcastResult { snap: snap.clone(), result: Ok(txid.repeat(64)) };
        // What another writer left: a coin more than the open copy has.
        let mut newer = st.store.clone().unwrap();
        newer.utxos.push(app_core::store::LedgerUtxo { txid: "e".repeat(64), vout: 7, value: 1, height: None, pending_spend: false });
        std::fs::write(&path, "not read").unwrap();
        assert!(!st.reload_active_store());

        land(&mut st, isolated, result("a"));
        let want = format!("{} {}", crate::copy::COMBINED_NOT_REFRESHED, crate::copy::NOTEBOOK_NOT_SAVED);
        assert_eq!(st.view.ui.status, want);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "not read");

        newer.save(&path).unwrap();
        land(&mut st, isolated, result("b"));
        assert!(st.view.ui.status.starts_with("consolidated"), "{}", st.view.ui.status);
        assert!(!st.view.ui.status.contains(crate::copy::NOTEBOOK_NOT_SAVED));
        let saved = saved(&st, 0);
        assert!(saved.utxos.iter().any(|u| u.vout == 7), "the other writer's coin");
        assert!(saved.txs.iter().any(|t| t.txids.contains(&"b".repeat(64))), "the transaction");
        let own = &snap.source_locks.iter().find(|(i, _)| *i == 0).unwrap().1;
        assert_eq!(own.len(), 2);
        for (txid, vout) in own {
            assert!(saved.utxos.iter().any(|u| (&u.txid, u.vout) == (txid, *vout) && u.pending_spend), "locked");
        }
    }
}

/// The same for a tap that changes the notebook.
#[test]
fn a_tap_after_an_unread_file_is_saved_or_says_it_is_not() {
    let mut st = wallet(ABANDON, &[50_000], &[30_000], &[]);
    let ctx = crate::driver::Ctx::stub(true, st.poster.clone());
    let path = st.store_path_for(&st.nb_addrs[0].2);
    let good = st.store.clone().unwrap();
    std::fs::write(&path, "not read").unwrap();
    assert!(!st.reload_active_store());
    let hide = |st: &mut State, who: &str| {
        st.dispatch_action(crate::HomeAction::ToggleSender(who.into(), true).into(), &ctx);
    };

    st.view.ui.status = "Done".into();
    for who in ["one", "two"] {
        hide(&mut st, who);
        assert_eq!(st.view.ui.status, format!("Done. {}", crate::copy::NOTEBOOK_NOT_SAVED), "said once");
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "not read");

    good.save(&path).unwrap();
    st.view.ui.status.clear();
    hide(&mut st, "three");
    assert_eq!(saved(&st, 0).excluded_senders, ["three"]);
    assert_eq!(st.view.ui.status, "");
}

/// Speed-up of a payment signed by several notebooks when the text in the cell
/// opens no wallet: one sentence, and nothing of the text or of its parser.
#[test]
fn a_speed_up_with_a_key_that_does_not_open_says_so_in_a_sentence() {
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[30_000], &[]);
    let txid = consolidate_then_forget_the_key(&mut st, 0);
    for text in ["zebrawords abandon", "xprvQqq", "wpkh(Qqq)"] {
        st.keys.material.set(Zeroizing::new(text.to_string()), seed_cell::SeedOrigin::SessionOnly);
        st.view.ui.show_bump_dialog = false;
        st.on_act_bump_open(txid.clone(), false);
        assert!(st.view.ui.show_bump_dialog, "{}", st.view.ui.status);
        st.view.modals.bump_rate = "9".into();
        st.dispatch_modals(crate::ModalsAction::ActBumpConfirm);
        assert_eq!(st.view.modals.bump_error, crate::copy::KEY_NOT_OPENED, "{text}");
        assert!(st.view.ui.show_bump_dialog && st.pending_broadcast.is_none());
    }
    // An account public key opens, and cannot sign.
    let tpub = super::descriptor_text_tests::TPUB.to_string();
    st.keys.material.set(Zeroizing::new(tpub), seed_cell::SeedOrigin::SessionOnly);
    st.dispatch_modals(crate::ModalsAction::ActBumpConfirm);
    assert_eq!(st.view.modals.bump_error, crate::copy::WATCH_ONLY_NO_SPEED_UP);
    assert!(st.view.ui.show_bump_dialog && st.pending_broadcast.is_none());
    st.keys.material.set(Zeroizing::new(ABANDON.to_string()), seed_cell::SeedOrigin::SessionOnly);
    st.dispatch_modals(crate::ModalsAction::ActBumpConfirm);
    assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.modals.bump_error);
}

/// Review of a stored transaction, opened by Rebroadcast (nothing is signed),
/// names the notebooks that pay and the one that receives.
#[test]
fn review_names_our_own_outputs_without_the_key() {
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[30_000], &[]);
    let txid = consolidate_then_forget_the_key(&mut st, 0);
    let raw = st.store.as_ref().unwrap().txs.last().unwrap().raw_hex.clone().unwrap();
    let review = |st: &mut State| {
        st.enter_rebroadcast_confirm(txid.clone(), false, raw.clone());
        assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.ui.status);
        (format!("{:?}", st.view.confirm.confirm_inputs), format!("{:?}", st.view.confirm.confirm_outputs), st.view.ui.confirm_warn.clone())
    };
    let without = review(&mut st);
    let sources = without.0.clone();
    assert_eq!(sources.matches("Notebook · Notebook 1").count(), 2, "{sources}");
    assert_eq!(sources.matches("Notebook · Notebook 2").count(), 1, "{sources}");
    assert_eq!(st.view.confirm.confirm_outputs.len(), 1);
    assert_eq!(st.view.confirm.confirm_outputs[0].subtitle, "change · your notebook", "{}", without.1);
    assert!(without.2.is_empty(), "{}", without.2);
    st.activate(ABANDON, false).unwrap();
    assert_eq!(review(&mut st), without);
}

/// Every public answer the shell uses equals the one derived from the key.
#[test]
fn public_answers_equal_the_key_and_outlive_it() {
    let mut st = wallet(ABANDON, &[50_000], &[30_000], &[9_000]);
    let (net, key) = (st.network, parse_key_material(ABANDON, st.network).unwrap());
    st.keys.material.clear();

    let ours: Vec<_> =
        [0u32, 1].iter().map(|i| p2tr_script_pubkey(&realize(&key, net, 0, *i).unwrap().output_x())).collect();
    assert_eq!(st.notebook_spks_for(), ours);
    assert_eq!(st.confirm_self_spks().0, ours);
    let window = st.spending_window_spks_for();
    assert!(!window.is_empty());
    let upto = window.len() as u32 / 2;
    assert_eq!(window, app_core::spending::window_spks(&key, net, 0, upto).unwrap());

    let rows = st.index_rows_from(0, 5);
    assert_eq!(rows.len(), 5);
    for row in &rows {
        assert_eq!(row.address, realize(&key, net, 0, row.index as u32).unwrap().address);
    }
    st.ensure_notebook(4);
    assert_eq!(st.nb_addrs.last().unwrap().1, rows[4].address);
    st.update_notebook_list();
    assert!(st.view.notebooks.can_create_notebook);
    st.update_settings_identity();
    assert!(st.view.settings.settings_hierarchical);

    // What the three scans walk.
    let public = st.wallet_public().unwrap();
    let change = public.change_source().unwrap().derive(1, 0).unwrap();
    assert_eq!(change.address, realize_change(&key, net, 0, 0).unwrap().address);
    assert_eq!(public.notebook(0).unwrap().address, rows[0].address);
    let first = app_core::spending::derive_spending_key(&key, net, 0, 0, 0).unwrap();
    st.ensure_spending_source();
    assert_eq!(st.spending_source.as_ref().unwrap().derive(0, 0).unwrap().address, first.address);
}

/// The compose estimate spends a change coin from its own address (chain 1),
/// with or without the key.
#[test]
fn a_change_coin_keeps_its_script_without_the_key() {
    let mut st = wallet(ABANDON, &[50_000], &[], &[9_000, 8_000]);
    let key = parse_key_material(ABANDON, st.network).unwrap();
    st.keys.material.clear();
    let coin = st.change_coins[1].clone();
    st.mixed_sync_source("change", &[(coin.txid, coin.vout)]);
    let args = st.mixed_compose_args().unwrap();
    let want = p2tr_script_pubkey(&realize_change(&key, st.network, 0, 1).unwrap().output_x());
    assert_eq!(args.change_spks.get(&1), Some(&want));
}

#[test]
fn public_data_never_answers_for_another_wallet() {
    let mut st = wallet(ABANDON, &[], &[], &[]);
    assert!(st.wallet_public().is_some());
    st.network = Network::Mainnet;
    assert!(st.wallet_public().is_none(), "another network");
    st.network = Network::Regtest;
    st.account = 1;
    assert!(st.wallet_public().is_none(), "another account");
    st.account = 0;
    st.on_open_reset_confirm();
    st.on_reset_identity();
    assert!(st.wallet_public.is_none(), "an identity reset keeps nothing");
    assert!(st.notebook_spks_for().is_empty() && st.index_rows_from(0, 5).is_empty());
}

/// What `st` still holds of a wallet: every `needle` a view shows, and every
/// wallet field that is not empty.
fn traces(st: &State, needles: &[String]) -> Vec<String> {
    let view = format!("{:?}", st.view);
    let mut found: Vec<String> = needles.iter().filter(|n| view.contains(n.as_str())).map(|n| format!("view: {n}")).collect();
    let mut left = |name: &str, held: bool| {
        if held {
            found.push(name.into());
        }
    };
    left("ident", st.ident.is_some());
    left("store", st.store.is_some());
    left("material", st.has_material());
    left("reveal_formats", st.keys.reveal_formats.is_some());
    left("wallet_public", st.wallet_public.is_some());
    left("core_rpc_watch", !st.core_rpc_watch.is_empty());
    left("spending_capable", st.spending_capable || st.view.ui.spending_capable);
    left("spending_source", st.spending_source.is_some());
    left("spending_coins", !st.spending_coins.is_empty() || st.spending_scanned);
    left("change_coins", !st.change_coins.is_empty() || st.change_coins_ctx.is_some());
    left("notebooks", st.notebooks.is_some() || st.notebooks_fp8.is_some());
    left("addresses", !st.nb_addrs.is_empty() || !st.xacct_addrs.is_empty());
    left("selection", !st.selected_coins.is_empty() || !st.mixed_selected.is_empty());
    left("pending_broadcast", st.pending_broadcast.is_some() || st.wconsol.is_some());
    left("scan positions", st.last_scan_paths.is_some() || st.pending_spending_sweep_index.is_some());
    left("unaccepted", !st.unaccepted.is_empty() || st.act_pending_ref.is_some());
    found
}

/// A reset through the real action leaves nothing of the old wallet, and a
/// scan result that arrives after it does not put any of it back.
#[test]
fn a_reset_leaves_nothing_of_the_old_wallet() {
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[30_000], &[9_000]);
    let (fp8, network, account) = (st.notebooks_fp8.clone().unwrap(), st.network, st.account);
    let public = st.wallet_public().unwrap().clone();
    let spend = public.spending.as_ref().unwrap().derive(0, 0).unwrap();
    let spend_coin = FundingUtxo {
        txid: "4".repeat(64),
        vout: 0,
        value: 7_000,
        address: spend.address.clone(),
        chain: 0,
        index: 0,
        confirmed: true,
    };
    let scan = || SpendingRefreshResult {
        fp8: fp8.clone(),
        network,
        account,
        scan: Ok(app_core::funding::FundingScan {
            utxos: vec![spend_coin.clone()],
            next_change_index: 1,
            used: Vec::new(),
            next_receive_index: 1,
        }),
    };
    let change = st.change_coins.clone();
    let stores = || WalletStoresRefreshResult {
        purpose: WalletStoresPurpose::Coins,
        fp8: fp8.clone(),
        network,
        account,
        current_index: None,
        current_address: None,
        current_statuses: Vec::new(),
        current_dropped_lookup: HashMap::new(),
        current_dropped_unspent: HashMap::new(),
        results: Vec::new(),
        change: Ok(change.clone()),
    };

    // Fill the screens and the session through the real handlers and results.
    st.on_nb_rename_start(0, String::new());
    st.on_nb_rename_save("Label-of-the-old-wallet".into());
    st.update_home();
    st.update_notebook_list();
    st.update_settings_identity();
    st.apply_spending_refresh_result(scan());
    st.apply_wallet_stores_refresh_result(stores());
    st.update_spending_ui();
    st.on_reveal_public();
    st.update_wallet_coins();
    st.fees = Some(FeeRates { fastest: 2.0, half_hour: 2.0, hour: 2.0, economy: 2.0, minimum: 1.0 });
    st.fees_fetched_at = Some(std::time::Instant::now());
    st.on_consolidate_wallet_open();
    let mut wc = st.wconsol.take().unwrap_or_else(|| panic!("{}", st.view.ui.status));
    (wc.dest_addr, wc.rate) = (st.nb_addrs[0].1.clone(), 2.0);
    st.build_wconsol_confirm(wc);
    let raw = st.pending_broadcast.as_ref().unwrap_or_else(|| panic!("{}", st.view.ui.status)).raw_hex.clone();
    st.selected_coins = vec![(spend_coin.txid.clone(), 0)];
    st.mixed_selected = vec![("spending".into(), spend_coin.txid.clone(), 0)];
    st.last_scan_paths = Some((3, 4));
    st.act_pending_ref = Some(spend_coin.txid.clone());

    let short = |s: &str| s[..14].to_string();
    let mut needles = vec![
        "Label-of-the-old-wallet".to_string(),
        public.descriptor.clone().unwrap(),
        short(&spend.address),
        short(&public.change(0).unwrap().address),
        decode_txid_vsize(&raw).unwrap().0[..8].to_string(),
        "10101010".into(),
        "20202020".into(),
        "30303030".into(),
        "44444444".into(),
    ];
    needles.extend(st.nb_addrs.iter().map(|(_, a, _)| short(a)));
    let before = traces(&st, &needles);
    assert!(before.len() > 18, "the setup shows too little to prove anything: {before:?}");

    st.load_backend_settings();
    let node = (st.view.ui.node_options.clone(), st.view.ui.node_index);
    assert!(!node.0.is_empty());
    // The counters the front ends compare: none may go back in a session.
    st.view.home.published_seq = 3;
    st.view.onboarding.welcome_answers = 4;
    st.view.ui.toast_nonce = 5;
    st.view.ui.focus_back_scope_nonce = 6;
    st.view.ui.nav_back_nonce = 7;
    let counters = |st: &State| {
        [
            ("published_seq", st.view.home.published_seq as i64),
            ("welcome_answers", st.view.onboarding.welcome_answers as i64),
            ("toast_nonce", st.view.ui.toast_nonce.into()),
            ("focus_back_scope_nonce", st.view.ui.focus_back_scope_nonce.into()),
            ("nav_back_nonce", st.view.ui.nav_back_nonce.into()),
        ]
    };
    let counted = counters(&st);
    st.on_open_reset_confirm();
    st.dispatch_modals(crate::ModalsAction::ResetIdentity);
    assert_eq!(st.view.ui.screen, Route::Onboarding);
    assert_eq!(traces(&st, &needles), Vec::<String>::new(), "after the reset");
    for ((name, was), (_, now)) in counted.into_iter().zip(counters(&st)) {
        assert!(now >= was, "the reset took {name} back from {was} to {now}");
    }

    st.apply_spending_refresh_result(scan());
    st.apply_wallet_stores_refresh_result(stores());
    assert_eq!(traces(&st, &needles), Vec::<String>::new(), "after late scan results");
    assert_eq!(st.view.ui.screen, Route::Onboarding);

    // What belongs to the device stays, and a new wallet starts clean.
    assert_eq!(st.node_urls["regtest"], "http://127.0.0.1:1");
    assert_eq!((&st.view.ui.node_options, st.view.ui.node_index), (&node.0, node.1));
    st.activate(&"07".repeat(32), false).unwrap();
    assert!(!st.spending_capable && st.spending_coins.is_empty() && st.change_coins.is_empty());
}

/// A worker started for a wallet that has been reset meanwhile (a broadcast,
/// the reveal that waits for a fingerprint) finds nothing to write to, also
/// when a new wallet is open by then.
#[test]
fn a_late_worker_result_never_reaches_the_next_wallet() {
    let _g = super::funding_activation_tests::LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    for reset in [false, true] {
        let mut st = wallet(ABANDON, &[50_000], &[], &[]);
        st.wallet_poster().post(|st| st.apply_reveal_private(Ok(Some(ABANDON.to_string().into()))));
        if reset {
            st.on_open_reset_confirm();
            st.dispatch_modals(crate::ModalsAction::ResetIdentity);
            st.activate(&"07".repeat(32), false).unwrap();
        }
        let screen = st.view.ui.screen;
        st.drain_pending(&mut |_| {}, &mut |_| {});
        assert_eq!(st.keys.reveal_formats.is_none(), reset);
        assert_eq!(st.view.ui.screen, if reset { screen } else { Route::PrivateKeys });
    }
    // Every worker that carries a wallet's keys or a signed transaction uses it.
    for (file, src, n) in [
        ("confirm.rs", include_str!("screens/confirm.rs"), 9),
        ("settings.rs", include_str!("screens/settings.rs"), 1),
        ("ui.rs", include_str!("screens/ui.rs"), 2),
    ] {
        assert_eq!(src.matches("self.wallet_poster()").count(), n, "{file}");
    }
    assert!(!include_str!("screens/confirm.rs").contains(" post(&"), "a broadcast result without the wallet check");
}

/// Every place outside the tests that names the session key, with how often.
/// Each one signs, reveals, activates or decrypts. A screen, a check or a scan
/// that only needs addresses reads `wallet_public()`; a new line here needs a
/// reason, and a removed read is removed here.
#[test]
fn only_listed_places_read_the_session_key() {
    const LISTED: &[(&str, usize)] = &[
        ("away.rs", 6),                   // the cell the driver made, whether the app is away (two), can it ask, the boot unlock again
        ("boot_keys.rs", 1),              // never the seed: whether the app is away
        ("key_state.rs", 14),             // the cell's own functions, activate, the test copy
        ("pending.rs", 1),                // scan results of other notebooks: private notes
        ("person.rs", 4),                 // never the seed: a handle for the worker, whether the app is away
        ("screens/account_picker.rs", 4), // other accounts (hardened, two), create, switch
        ("screens/coins.rs", 2),          // signing
        ("screens/compose.rs", 3),        // signing
        ("screens/confirm.rs", 1),        // an old record's input from another account
        ("screens/modals.rs", 1),         // Speed up of a sweep
        ("screens/notebooks.rs", 1),      // open a notebook
        ("screens/quantum_keys.rs", 1),   // Private keys, without an open reveal
        ("screens/settings.rs", 5),       // account list, network switch, public keys; a reveal while away (two)
        ("screens/sweep.rs", 1),          // signing
        ("screens/ui.rs", 1),             // the iCloud switch stores the key
        ("unlock.rs", 5),                 // fills the cell with a checked key; handles for the workers, whether away
    ];
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");
    let mut found = Vec::new();
    for dir in ["", "screens/"] {
        for entry in std::fs::read_dir(root.join(dir)).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if !name.ends_with(".rs") || name.ends_with("_tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(root.join(dir).join(&name)).unwrap();
            let code: String = text
                .split("\n#[cfg(test)]\nmod ")
                .next()
                .unwrap()
                .lines()
                .filter(|l| !l.trim_start().starts_with("//"))
                .flat_map(|l| l.split_whitespace())
                .collect();
            let n: usize = ["keys.material", ".seed_for(", ".seed_or_say_unlock("].iter().map(|t| code.matches(t).count()).sum();
            if n > 0 {
                found.push((format!("{dir}{name}"), n));
            }
        }
    }
    found.sort();
    let listed: Vec<(String, usize)> = LISTED.iter().map(|(f, n)| (f.to_string(), *n)).collect();
    assert_eq!(found, listed);
}
