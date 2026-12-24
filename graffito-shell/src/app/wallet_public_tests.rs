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
    st.keys.material = None;
    st.apply_wconsol_broadcast_result(WConsolBroadcastResult { snap, result: Ok(txid.clone()) });
    txid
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
    st.keys.material = None;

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
    st.keys.material = None;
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
    st.on_reset_identity();
    assert!(st.wallet_public.is_none(), "an identity reset keeps nothing");
    assert!(st.notebook_spks_for().is_empty() && st.index_rows_from(0, 5).is_empty());
}

/// Every place outside the tests that names the session key, with how often.
/// Each one signs, reveals, activates or decrypts. A screen, a check or a scan
/// that only needs addresses reads `wallet_public()`; a new line here needs a
/// reason, and a removed read is removed here.
#[test]
fn only_listed_places_read_the_session_key() {
    const LISTED: &[(&str, usize)] = &[
        ("key_state.rs", 3),              // has_material, the test borrow, activate
        ("pending.rs", 1),                // scan results of other notebooks: private notes
        ("screens/account_picker.rs", 4), // other accounts (hardened), create, switch
        ("screens/coins.rs", 2),          // signing
        ("screens/compose.rs", 3),        // signing
        ("screens/confirm.rs", 1),        // an old record's input from another account
        ("screens/modals.rs", 2),         // Speed up of a sweep; the reset
        ("screens/notebooks.rs", 1),      // open a notebook
        ("screens/quantum_keys.rs", 1),   // a fresh reveal
        ("screens/settings.rs", 3),       // account list, network switch, public keys
        ("screens/sweep.rs", 1),          // signing
        ("screens/ui.rs", 1),             // the iCloud switch stores the key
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
            let n = code.matches("keys.material").count();
            if n > 0 {
                found.push((format!("{dir}{name}"), n));
            }
        }
    }
    found.sort();
    let listed: Vec<(String, usize)> = LISTED.iter().map(|(f, n)| (f.to_string(), *n)).collect();
    assert_eq!(found, listed);
}
