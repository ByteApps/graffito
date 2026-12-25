// ---------------------------------------------------------------------------
// In-process UI-flow test: a note paid only by an external wallet.
// ---------------------------------------------------------------------------
//
// Compose -> "Build transaction to sign" -> the other wallet signs -> import ->
// Confirm -> broadcast result. Everything is read back from the built
// transaction, by the recipients' own stores, and from this wallet's store.
// Keys are public test phrases. No network: coins are put where a scan leaves
// them, except in the one test that scans a loopback fake server.

use super::ui_flow_history_streaming::common::{esplora_server::EsploraFakeServer, InSpec, OutSpec, ScenarioBuilder};
use crate::*;
use app_core::notes_core::bundle::{Identity, OnchainTx, SyncBundle};
use app_core::notes_core::envelope::{decode_note, FLAG_DIRECTED, FLAG_MLKEM, FLAG_MULTI, FLAG_PRIVATE, FLAG_PW};
use app_core::store::Store;

const MNEMONIC: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
/// The wallet that pays: not this device's.
const PAYER: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
const ONE_WALLET: &str = "Only one external wallet can pay for a note";
const NET: Network = Network::Regtest;

fn payer() -> app_core::identity::KeyMaterial {
    parse_key_material(PAYER, NET).unwrap()
}

/// The account of the test phrase without its private key: public notes only.
fn watch_only() -> String {
    app_core::keyexport::export_formats(MNEMONIC, NET, 0, 0).unwrap().descriptor.unwrap()
}

fn payer_wallet(account: u32) -> FundingWallet {
    let d = app_core::spending::funding_descriptor(&payer(), NET, account).unwrap();
    FundingWallet::create(&d, &format!("Desk {account}"), NET).unwrap()
}

/// Coin `n`: its txid is `n` repeated, received at the payer's address `n`.
fn coin(account: u32, n: u8, value: u64) -> FundingUtxo {
    let address = payer_wallet(account).source(NET).unwrap().derive(0, n.into()).unwrap().address;
    FundingUtxo { txid: hex::encode([n; 32]), vout: 0, value, address, chain: 0, index: n.into(), confirmed: true }
}

/// Compose open on a note to `readers`, with the payer's wallet saved and its
/// coins listed in Pay from, none of them chosen.
fn drafting(tag: &str, material: &str, private: bool, readers: &[u8], coins: &[(u8, u64)]) -> (State, AppWindow, String) {
    let node_urls = HashMap::from([("regtest".to_string(), "http://127.0.0.1:1".to_string())]);
    let mut st = State::test_stub(NET, node_urls, HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!("graffito-ui-external-{tag}-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    st.data_dir = dir;
    st.activate(material, false).expect("activate");
    if !st.ident.as_ref().unwrap().is_watch() {
        st.ensure_notebook(0);
    }
    st.fees_fetched_at = Some(std::time::Instant::now());
    let fw = payer_wallet(0);
    let id = fw.id.clone();
    st.funding_wallets.push(fw);

    let app = AppWindow::new().expect("AppWindow");
    app.global::<Ui>().set_pick_mode("compose".into());
    match readers.split_first() {
        None => st.pick_contact_core(&app, "self"),
        Some((first, rest)) => {
            st.on_pick_contact(&app, addr(*first).into());
            for r in rest {
                st.on_add_recipient_open(&app);
                st.on_pick_contact(&app, addr(*r).into());
            }
        }
    }
    app.global::<Compose>().set_compose_private(private);
    app.global::<Compose>().set_compose_text("hello".into());
    app.global::<Compose>().set_rate_text("2".into());
    st.payfrom_wallet_coins.insert(id.clone(), coins.iter().map(|(n, v)| coin(0, *n, *v)).collect());
    st.refresh_compose(&app);
    (st, app, id)
}

fn tap(st: &mut State, app: &AppWindow, id: &str, n: u8) {
    st.on_toggle_coin(app, format!("wallet:{id}").into(), format!("{}:0", hex::encode([n; 32])).into());
}

fn reader(n: u8) -> Identity {
    Identity::from_app_seed(&[n; 32]).unwrap()
}

fn addr(n: u8) -> String {
    reader(n).address(NET)
}

/// The Compose button that is up for this payer, as compose.slint wires it.
fn sign_enabled(app: &AppWindow) -> bool {
    let ui = app.global::<Ui>();
    assert!(!ui.get_mixed_linkage_hint() && ui.get_fund_external(), "the external wallet's button is up");
    ui.get_funding_ready() && ui.get_spend_enough() && app.global::<Compose>().get_gift_valid()
}

fn sign(st: &mut State, app: &AppWindow) -> bitcoin::Transaction {
    assert!(sign_enabled(app));
    st.on_fund_build(app);
    assert_eq!(app.global::<Ui>().get_screen(), Screen::ExportPsbt, "{}", app.global::<Ui>().get_status());
    st.built_psbt.as_ref().unwrap().psbt.unsigned_tx.clone()
}

/// The app's own back, by its key.
fn back(app: &AppWindow) {
    let text: SharedString = slint::platform::Key::Back.into();
    app.window().dispatch_event(slint::platform::WindowEvent::KeyPressed { text: text.clone() });
    app.window().dispatch_event(slint::platform::WindowEvent::KeyReleased { text });
}

fn refused(st: &mut State, app: &AppWindow, words: &str) {
    assert_eq!(app.global::<Ui>().get_screen(), Screen::Compose);
    let before = st.built_psbt.as_ref().map(|b| b.txid.clone());
    st.on_fund_build(app);
    let status = app.global::<Ui>().get_status();
    assert_eq!(st.built_psbt.as_ref().map(|b| b.txid.clone()), before, "something was built");
    assert!(status.contains(words), "{status:?} says not {words:?}");
    assert_eq!(app.global::<Ui>().get_screen(), Screen::Compose);
}

fn spent(tx: &bitcoin::Transaction) -> Vec<String> {
    tx.input.iter().map(|i| i.previous_output.txid.to_string()[..2].to_string()).collect()
}

fn paid_to(tx: &bitcoin::Transaction, address: &str) -> Vec<u64> {
    let spk = Recipient::parse(NET, address).unwrap().spk;
    tx.output.iter().filter(|o| o.script_pubkey.as_bytes() == spk).map(|o| o.value.to_sat()).collect()
}

fn payloads(tx: &bitcoin::Transaction) -> Vec<Vec<u8>> {
    let op = |o: &bitcoin::TxOut| app_core::notes_core::tx::op_return_payload(o.script_pubkey.as_bytes()).map(<[u8]>::to_vec);
    tx.output.iter().filter_map(op).collect()
}

/// The transaction as a scan hands it to the wallet at `me`.
fn bundle(tx: &bitcoin::Transaction, me: &str) -> SyncBundle {
    let outputs: Vec<String> = tx
        .output
        .iter()
        .filter_map(|o| bitcoin::Address::from_script(&o.script_pubkey, bitcoin::Network::Regtest).ok())
        .map(|a| a.to_string())
        .collect();
    let others: Vec<String> = outputs.iter().filter(|a| a.starts_with("bcrt1p") && *a != me).cloned().collect();
    let note = OnchainTx {
        txid: tx.compute_txid().to_string(),
        height: Some(1),
        blocktime: Some(1),
        spends_from_self: false,
        payloads: payloads(tx).iter().map(hex::encode).collect(),
        pays_self: true,
        sender: None,
        author_candidates: others.clone(),
        recipient: others.first().cloned(),
        input_prevout_spks: Vec::new(),
        output_addrs: outputs,
        first_input_outpoint: Some(tx.input[0].previous_output.to_string()),
    };
    SyncBundle { network: "regtest".into(), full: true, tip_height: 1, notes_onchain: vec![note], ..Default::default() }
}

/// What reader `n` reads after their own scan.
fn reads(tx: &bitcoin::Transaction, n: u8) -> Option<String> {
    let me = reader(n);
    let mut store = Store::new(&me.output_x, NET);
    store.apply_bundle(&bundle(tx, &me.address(NET)), &me, NET, &[], &[], &[]).unwrap();
    store.notes.first()?.text.clone()
}

/// The other wallet signs, its file is imported, and the node takes it.
fn sign_outside_and_broadcast(st: &mut State, app: &AppWindow) -> String {
    let mut psbt = st.built_psbt.as_ref().unwrap().psbt.clone();
    let coins = st.funding_coins.clone();
    app_core::psbt_build::sign_own_wpkh_inputs(&mut psbt, &payer(), NET, 0, &coins).unwrap();
    st.load_signed_psbt(app, psbt.to_string().as_bytes());
    assert_eq!(app.global::<Ui>().get_screen(), Screen::Confirm, "{}", app.global::<Ui>().get_status());
    assert_eq!(app.global::<Ui>().get_confirm_warn(), "", "every output is recognised");
    let p = st.pending_broadcast.clone().unwrap();
    let snap = PsbtBroadcastSnapshot {
        identity_addr: st.ident.as_ref().unwrap().address.clone(),
        txid: p.txid.clone(),
        raw: p.raw_hex,
        vsize: p.vsize,
    };
    st.node_urls.clear(); // no rescan: it would hold the scan lane other tests share
    st.apply_psbt_broadcast_result(app, PsbtBroadcastResult { snap, result: Ok(p.txid.clone()) });
    p.txid
}

#[test]
fn every_recipient_is_paid_the_chosen_gift_and_reads_the_note() {
    i_slint_backend_testing::init_no_event_loop();
    for (i, (readers, private)) in
        [(&[9u8][..], false), (&[9][..], true), (&[9, 10, 11][..], false), (&[9, 10, 11][..], true)].into_iter().enumerate()
    {
        let (mut st, app, id) = drafting(&format!("gift{i}"), MNEMONIC, private, readers, &[(1, 60_000)]);
        st.on_set_compose_gift(&app, "1500".into());
        tap(&mut st, &app, &id, 1);
        assert_eq!(app.global::<Compose>().get_pill_gift(), "Gift 1500");
        let tx = sign(&mut st, &app);
        for n in readers {
            assert_eq!(paid_to(&tx, &addr(*n)), [1_500], "private={private}, reader {n} of {}", readers.len());
            assert_eq!(reads(&tx, *n).as_deref(), Some("hello"), "private={private}, reader {n} of {}", readers.len());
        }
        let flags = FLAG_DIRECTED
            | if readers.len() > 1 { FLAG_MULTI } else { 0 }
            | if private { FLAG_PRIVATE } else { 0 };
        assert_eq!(decode_note(&payloads(&tx)).unwrap().flags, flags);
        if private {
            assert_eq!(reads(&tx, 12), None, "nobody else reads it");
        }
    }
}

/// Coins 2 and 3 of three, chosen by tapping; the private note is bound to the
/// first of the two.
#[test]
fn only_the_chosen_coins_are_spent() {
    i_slint_backend_testing::init_no_event_loop();
    for private in [true, false] {
        let material = if private { MNEMONIC.to_string() } else { watch_only() };
        let (mut st, app, id) =
            drafting(&format!("coins{private}"), &material, private, &[9, 10], &[(1, 50_000), (2, 30_000), (3, 20_000)]);
        for n in [1, 3, 2, 1] {
            tap(&mut st, &app, &id, n);
        }
        assert!(app.global::<Ui>().get_spend_title().contains("2/3 coins · 50,000 sats"));
        let tx = sign(&mut st, &app);
        assert_eq!(spent(&tx), ["02", "03"]);
        assert_eq!(reads(&tx, 9).as_deref(), Some("hello"));
    }
}

/// Deselecting the last coin leaves none chosen, and nothing is built.
#[test]
fn no_chosen_coin_means_no_coin() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("none", MNEMONIC, false, &[9], &[(1, 50_000), (2, 30_000)]);
    tap(&mut st, &app, &id, 1);
    tap(&mut st, &app, &id, 1);
    assert!(st.mixed_coins_for(&format!("wallet:{id}")).is_empty());
    assert!(!sign_enabled(&app));
    refused(&mut st, &app, "no coins selected");
}

#[test]
fn the_fee_and_change_shown_are_those_of_the_transaction() {
    i_slint_backend_testing::init_no_event_loop();
    // The second leftover is too small for a change output.
    for (i, value) in [50_000u64, 4_000].into_iter().enumerate() {
        let (mut st, app, id) = drafting(&format!("fee{i}"), MNEMONIC, false, &[9, 10], &[(1, value), (2, 70_000)]);
        st.on_set_compose_gift(&app, "1500".into());
        tap(&mut st, &app, &id, 1);
        let tx = sign(&mut st, &app);
        let out: u64 = tx.output.iter().map(|o| o.value.to_sat()).sum();
        let line = app.global::<ExportPsbt>().get_psbt_cost_line();
        assert!(line.starts_with(&format!("fee {} sats · 1 input", value - out)), "{line} for {}", value - out);
        assert!(line.ends_with("2 × 1500 = 3000 sats to 2 recipients"), "{line}");
        let own = payer_wallet(0).source(NET).unwrap().derive(1, 0).unwrap().address;
        assert_eq!(paid_to(&tx, &own).len(), usize::from(value == 50_000));
        assert_eq!(app.global::<Ui>().get_change_dest_label(), "Desk 0 change");
    }
}

#[test]
fn change_goes_where_compose_says_or_is_refused() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("change", MNEMONIC, false, &[9], &[(1, 50_000)]);
    tap(&mut st, &app, &id, 1);
    st.on_change_pick(&app, "notebook".into());
    assert_eq!(app.global::<Ui>().get_change_dest_label(), "your notebook address");
    refused(&mut st, &app, "goes back to that wallet or to an address you enter");
    st.on_change_pick(&app, "custom".into());
    app.global::<Ui>().set_change_address(addr(12).into());
    st.refresh_compose(&app);
    let tx = sign(&mut st, &app);
    assert_eq!(paid_to(&tx, &addr(12)).len(), 1);
}

#[test]
fn after_the_broadcast_the_note_is_the_users_own() {
    i_slint_backend_testing::init_no_event_loop();
    for (i, (readers, private)) in
        [(&[][..], true), (&[9u8][..], true), (&[9, 10][..], true), (&[9, 10][..], false)].into_iter().enumerate()
    {
        let (mut st, app, id) = drafting(&format!("own{i}"), MNEMONIC, private, readers, &[(1, 50_000), (2, 9_000)]);
        app.global::<Compose>().set_pq_passphrase_enabled(true); // left on; this payer has no layers
        tap(&mut st, &app, &id, 1);
        assert_ne!(app.global::<Ui>().get_pay_from(), "notebook", "the passphrase row is hidden");
        assert!(!app.global::<Compose>().get_pill_quantum_tappable(), "and so is the quantum one");
        let tx = sign(&mut st, &app);
        assert_eq!(decode_note(&payloads(&tx)).unwrap().flags & (FLAG_PW | FLAG_MLKEM), 0);
        st.watch_note.as_ref().expect("the note waits for the broadcast");
        let fee = st.built_psbt.as_ref().unwrap().fee;
        let txid = sign_outside_and_broadcast(&mut st, &app);

        let me = st.ident.as_ref().unwrap().full().unwrap().clone_fields();
        let mine = st.ident.as_ref().unwrap().address.clone();
        let store = st.store.as_mut().unwrap();
        for scanned in [false, true] {
            if scanned {
                store.apply_bundle(&bundle(&tx, &mine), &me, NET, &[], &[], &[]).unwrap();
            }
            let what = format!("private={private} to {} scanned={scanned}", readers.len());
            assert_eq!(store.notes.len(), 1, "{what}");
            let n = &store.notes[0];
            assert_eq!((n.note_id.as_str(), n.text.as_deref()), (txid.as_str(), Some("hello")), "{what}");
            assert_eq!((n.received, n.private, n.directed), (false, private, !readers.is_empty()), "{what}");
            assert_eq!(n.recipient, readers.first().map(|r| addr(*r)), "{what}");
            let all: Vec<String> = if readers.len() > 1 { readers.iter().map(|r| addr(*r)).collect() } else { Vec::new() };
            assert_eq!(n.recipients, all, "{what}");
            assert_eq!((n.fee, n.gift_amount), (Some(fee), (!readers.is_empty()).then_some(330)), "{what}");
            assert_eq!((n.funded_by.as_deref(), n.pq_flags), (Some("wallet:Desk 0"), 0), "{what}");
        }
    }
}

#[test]
fn coins_of_two_external_wallets_are_refused() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, a) = drafting("two", MNEMONIC, false, &[9], &[(1, 50_000)]);
    let other = payer_wallet(1);
    let b = other.id.clone();
    st.funding_wallets.push(other);
    st.payfrom_wallet_coins.insert(b.clone(), vec![coin(1, 7, 40_000)]);
    tap(&mut st, &app, &a, 1);
    tap(&mut st, &app, &b, 7);
    assert!(!sign_enabled(&app));
    assert!(app.global::<Compose>().get_cost_line().contains(ONE_WALLET));
    refused(&mut st, &app, ONE_WALLET);
    // Either one can be taken out again, and the other pays.
    tap(&mut st, &app, &a, 1);
    assert_eq!(spent(&sign(&mut st, &app)), ["07"]);
    back(&app);
    tap(&mut st, &app, &a, 1);
    refused(&mut st, &app, ONE_WALLET);
    st.on_remove_funding_wallet(&app, b.into());
    assert_eq!(spent(&sign(&mut st, &app)), ["01"]);
}

/// "Use" in the list of external wallets: all its coins pay, the change is
/// said to go to that wallet, and it takes over from the notebook.
#[test]
fn a_wallet_put_to_use_pays_with_its_coins_and_takes_its_change() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("use", MNEMONIC, false, &[9], &[]);
    st.payfrom_wallet_coins.clear();
    let src = payer_wallet(0).source(NET).unwrap();
    let mut b = ScenarioBuilder::new(NET, 100);
    for i in 0..2 {
        let from = b.taproot_addr("from");
        let to = src.derive(0, i).unwrap().address;
        b.add_tx(vec![InSpec::External { address: from, value: 60_000 }], vec![OutSpec::Pay { address: to, value: 30_000 }], Some(1));
    }
    let server = EsploraFakeServer::start(std::sync::Arc::new(std::sync::Mutex::new(b.build())));
    st.node_urls.insert("regtest".into(), server.base_url());
    st.store.as_mut().unwrap().utxos.push(app_core::store::LedgerUtxo {
        txid: "33".repeat(32),
        vout: 0,
        value: 50_000,
        height: Some(1),
        pending_spend: false,
    });
    st.refresh_compose(&app);
    st.on_open_funding(&app);
    st.on_use_funding_wallet(&app, id.as_str().into());
    assert_eq!(app.global::<Ui>().get_screen(), Screen::Compose, "{}", app.global::<Ui>().get_status());
    assert_eq!(app.global::<Ui>().get_change_dest_label(), "Desk 0 change");
    let tx = sign(&mut st, &app);
    assert_eq!(tx.input.len(), 2);
    assert!(!spent(&tx).contains(&"33".to_string()), "no notebook coin");
}

/// A loopback server with `coins` coins at the payer's first addresses.
fn payer_server(st: &mut State, coins: u32) -> EsploraFakeServer {
    let src = payer_wallet(0).source(NET).unwrap();
    let mut b = ScenarioBuilder::new(NET, 100);
    for i in 0..coins {
        let from = b.taproot_addr("from");
        let to = src.derive(0, i).unwrap().address;
        b.add_tx(vec![InSpec::External { address: from, value: 60_000 }], vec![OutSpec::Pay { address: to, value: 30_000 }], Some(1));
    }
    let server = EsploraFakeServer::start(std::sync::Arc::new(std::sync::Mutex::new(b.build())));
    st.node_urls.insert("regtest".into(), server.base_url());
    server
}

fn notebook_coin(st: &mut State) {
    let txid = "33".repeat(32);
    let coin = app_core::store::LedgerUtxo { txid, vout: 0, value: 50_000, height: Some(1), pending_spend: false };
    st.store.as_mut().unwrap().utxos.push(coin);
}

/// The notebook pays, with its own coin, and Sign is up.
fn notebook_pays(st: &State, app: &AppWindow) {
    let ui = app.global::<Ui>();
    assert_eq!((ui.get_pay_from().as_str(), st.payfrom_active_source.as_str()), ("notebook", "notebook"));
    assert!(!ui.get_fund_external() && !ui.get_mixed_linkage_hint() && ui.get_spend_enough());
    assert_eq!(st.mixed_selected, [("notebook".to_string(), "33".repeat(32), 0)]);
}

#[test]
fn a_note_paid_elsewhere_offers_no_speed_up() {
    i_slint_backend_testing::init_no_event_loop();
    for (i, material) in [MNEMONIC.to_string(), watch_only()].into_iter().enumerate() {
        let (mut st, app, id) = drafting(&format!("bump{i}"), &material, false, &[9], &[(1, 50_000)]);
        st.ensure_notebook(0);
        tap(&mut st, &app, &id, 1);
        sign(&mut st, &app);
        let txid = sign_outside_and_broadcast(&mut st, &app);
        st.update_activity(&app);
        let row = app.global::<Ui>().get_activity().iter().find(|a| a.txid == txid.as_str()).unwrap();
        assert!(row.pending && !row.bumpable, "it can be rebroadcast, not sped up");
        st.on_act_bump_open(&app, row.ref_id, true);
        assert!(app.global::<Ui>().get_status().contains("another wallet paid"), "{}", app.global::<Ui>().get_status());
        assert!(!app.global::<Ui>().get_show_bump_dialog());

        // One the notebook paid for keeps it.
        let own = app_core::store::OutPointRef { txid: "33".repeat(32), vout: 0 };
        let note = &mut st.store.as_mut().unwrap().notes[0];
        (note.spent, note.funded_by) = (vec![own], None);
        st.update_activity(&app);
        assert!(app.global::<Ui>().get_activity().row_data(0).unwrap().bumpable);
    }
}

/// Coins of the notebook, its change chain and the spending wallet, none of
/// them the source touched last.
#[test]
fn a_wallet_put_to_use_leaves_no_other_coin_chosen() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("alone", MNEMONIC, false, &[9], &[]);
    let _server = payer_server(&mut st, 2);
    notebook_coin(&mut st);
    for (n, source) in [(3u8, "notebook"), (4, "change"), (5, "spending")] {
        st.mixed_sync_source(source, &[(hex::encode([n; 32]), 0)]);
    }
    st.payfrom_active_source = "change".into();
    st.on_use_funding_wallet(&app, id.as_str().into());
    let source = format!("wallet:{id}");
    assert_eq!(st.mixed_selected.len(), 2);
    assert!(st.mixed_selected.iter().all(|(s, _, _)| *s == source), "{:?}", st.mixed_selected);
    assert_eq!(sign(&mut st, &app).input.len(), 2);
}

#[test]
fn a_wallet_without_coins_does_not_take_over() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("empty", MNEMONIC, false, &[9], &[]);
    let _server = payer_server(&mut st, 0);
    notebook_coin(&mut st);
    st.refresh_compose(&app);
    st.on_open_funding(&app);
    st.on_use_funding_wallet(&app, id.as_str().into());
    assert_eq!(app.global::<Ui>().get_screen(), Screen::Compose);
    assert!(app.global::<Ui>().get_status().contains("no spendable coins"));
    notebook_pays(&st, &app);
}

#[test]
fn tapping_notebook_in_pay_from_makes_it_pay() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("tapnb", MNEMONIC, false, &[9], &[]);
    let _server = payer_server(&mut st, 2);
    notebook_coin(&mut st);
    st.refresh_compose(&app);
    st.on_use_funding_wallet(&app, id.as_str().into());
    assert!(sign_enabled(&app));
    st.on_set_pay_from(&app, "notebook".into());
    notebook_pays(&st, &app);
}

#[test]
fn external_off_and_on_keeps_the_chosen_coins() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("offon", MNEMONIC, false, &[9], &[(1, 50_000), (2, 30_000)]);
    tap(&mut st, &app, &id, 2);
    st.payfrom_wallet_coins.clear(); // as after "Use", which does not list them there
    for on in [false, true] {
        app.global::<Ui>().set_fund_external(on);
        st.on_toggle_fund_external(&app, on);
    }
    assert_eq!(spent(&sign(&mut st, &app)), ["02"]);
    // Nothing remembered: what is chosen is left alone.
    let chosen = st.mixed_selected.clone();
    st.funding_coins.clear();
    st.payfrom_wallet_coins.clear();
    st.on_toggle_fund_external(&app, true);
    assert_eq!(st.mixed_selected, chosen);
}

#[test]
fn removing_the_paying_wallet_hands_back_to_the_notebook() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("remove", MNEMONIC, false, &[9], &[]);
    let _server = payer_server(&mut st, 1);
    notebook_coin(&mut st);
    st.on_use_funding_wallet(&app, id.as_str().into());
    assert!(sign_enabled(&app));
    st.on_remove_funding_wallet(&app, id.into());
    notebook_pays(&st, &app);
}

/// The import compares the unsigned transaction: another one, signed by the
/// same wallet, goes no further, and no note is recorded.
#[test]
fn another_signed_transaction_is_not_taken_for_the_note() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("other", MNEMONIC, false, &[9], &[(1, 50_000)]);
    tap(&mut st, &app, &id, 1);
    sign(&mut st, &app);
    let mut other = st.built_psbt.as_ref().unwrap().psbt.clone();
    back(&app);
    app.global::<Compose>().set_compose_text("changed".into());
    sign(&mut st, &app);
    app_core::psbt_build::sign_own_wpkh_inputs(&mut other, &payer(), NET, 0, &st.funding_coins).unwrap();
    st.load_signed_psbt(&app, other.to_string().as_bytes());
    assert_eq!(app.global::<Ui>().get_status(), "funding: signed PSBT does not match the built transaction");
    assert_eq!(app.global::<Ui>().get_screen(), Screen::ExportPsbt);
    assert!(st.signed_psbt.is_none() && st.pending_broadcast.is_none() && st.store.as_ref().unwrap().notes.is_empty());
}

/// A watch-only notebook's own pending note, found by a scan: the record names
/// no coins and no payer. Speed up opens, from the node's copy.
#[test]
fn a_watch_only_note_found_by_a_scan_can_be_sped_up() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, id) = drafting("scanned", &watch_only(), false, &[9], &[(1, 50_000)]);
    st.ensure_notebook(0);
    tap(&mut st, &app, &id, 1);
    let tx = sign(&mut st, &app);
    let ident = st.ident.as_ref().unwrap();
    let (me, output_x) = (ident.address.clone(), ident.output_x());

    // The same note, paid by the notebook, in the node's mempool.
    let mut b = ScenarioBuilder::new(NET, 100);
    let mut outs: Vec<OutSpec> = payloads(&tx).into_iter().map(|payload| OutSpec::OpReturn { payload }).collect();
    outs.push(OutSpec::Pay { address: addr(9), value: 1_000 });
    outs.push(OutSpec::Pay { address: me.clone(), value: 48_000 });
    let txid = b.add_tx(vec![InSpec::External { address: me.clone(), value: 50_000 }], outs, None);
    let server = EsploraFakeServer::start(std::sync::Arc::new(std::sync::Mutex::new(b.build())));
    st.node_urls.insert("regtest".into(), server.base_url());

    let mut found = bundle(&tx, &me);
    let n = &mut found.notes_onchain[0];
    (n.txid, n.height, n.blocktime, n.spends_from_self) = (txid.clone(), None, None, true);
    let who = Identity { output_x, ..reader(12) };
    st.store.as_mut().unwrap().apply_bundle(&found, &who, NET, &[], &[], &[]).unwrap();
    let note = &st.store.as_ref().unwrap().notes[0];
    assert!(note.spent.is_empty() && note.funded_by.is_none() && !note.received);

    st.update_activity(&app);
    let row = app.global::<Ui>().get_activity().row_data(0).unwrap();
    assert_eq!(row.txid, txid.as_str());
    assert!(row.bumpable);
    st.on_act_bump_open(&app, row.ref_id, true);
    assert!(app.global::<Ui>().get_show_bump_dialog(), "{}", app.global::<Ui>().get_status());
}

/// Chosen: the notebook's coin 33 and coin 1 of wallet A, which is live, and
/// coin 2 of wallet B.
fn three_sources(tag: &str) -> (State, AppWindow, String, String) {
    let (mut st, app, a) = drafting(tag, MNEMONIC, false, &[9], &[(1, 40_000)]);
    notebook_coin(&mut st);
    let small = app_core::store::LedgerUtxo { txid: "55".repeat(32), vout: 0, value: 1_000, height: Some(1), pending_spend: false };
    st.store.as_mut().unwrap().utxos.push(small);
    st.refresh_compose(&app);
    let other = payer_wallet(1);
    let b = other.id.clone();
    st.funding_wallets.push(other);
    st.payfrom_wallet_coins.insert(b.clone(), vec![coin(1, 2, 30_000)]);
    tap(&mut st, &app, &b, 2);
    tap(&mut st, &app, &a, 1);
    assert_eq!(st.active_funding_id.as_deref(), Some(a.as_str()));
    (st, app, a, b)
}

/// The notebook's coin 33 and coin `n` of wallet `id` pay: on the screen, and
/// in the transaction.
fn pays_with_the_notebook(st: &mut State, app: &AppWindow, id: &str, n: u8, total: &str) {
    let ui = app.global::<Ui>();
    assert_eq!(st.active_funding_id.as_deref(), Some(id));
    assert_eq!(ui.get_payfrom_selected_line(), total);
    assert!(ui.get_mixed_linkage_hint() && ui.get_spend_enough());
    assert_eq!(ui.get_pay_from(), st.payfrom_active_source.as_str());
    assert!(["notebook".to_string(), format!("wallet:{id}")].contains(&st.payfrom_active_source));
    for row in ui.get_funding_wallets().iter() {
        let chosen: Vec<SharedString> = row.coins.iter().filter(|c| c.selected).map(|c| c.outpoint).collect();
        let expected = if row.id == id { vec![SharedString::from(format!("{}:0", hex::encode([n; 32])))] } else { vec![] };
        assert_eq!((row.active, chosen), (row.id == id, expected));
    }
    st.on_compose_send_mixed(app);
    let built = st.built_psbt.as_ref().unwrap_or_else(|| panic!("{}", ui.get_status()));
    let mut inputs = spent(&built.psbt.unsigned_tx);
    inputs.sort();
    assert_eq!(inputs, [hex::encode([n]), "33".to_string()]);
}

/// The live wallet is removed, with its own coin or the notebook's tapped last.
#[test]
fn the_other_wallets_coin_is_spent_when_one_wallet_stops_paying() {
    i_slint_backend_testing::init_no_event_loop();
    for notebook_last in [false, true] {
        let (mut st, app, a, b) = three_sources(&format!("other{notebook_last}"));
        if notebook_last {
            // Its other coin, on and off again.
            for _ in 0..2 {
                st.on_toggle_coin(&app, "notebook".into(), format!("{}:0", "55".repeat(32)).into());
            }
        }
        st.on_remove_funding_wallet(&app, a.into());
        pays_with_the_notebook(&mut st, &app, &b, 2, "80,000 sats");
    }
}

/// The live wallet's only coin is deselected.
#[test]
fn deselecting_the_live_wallets_coin_makes_the_other_wallet_live() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, a, b) = three_sources("offlive");
    tap(&mut st, &app, &a, 1);
    pays_with_the_notebook(&mut st, &app, &b, 2, "80,000 sats");
}

/// The other wallet's only coin is deselected: the live one stays live.
#[test]
fn deselecting_the_other_wallets_coin_leaves_the_live_one() {
    i_slint_backend_testing::init_no_event_loop();
    let (mut st, app, a, b) = three_sources("offother");
    tap(&mut st, &app, &b, 2);
    pays_with_the_notebook(&mut st, &app, &a, 1, "90,000 sats");
}

/// The notebook's coin is deselected and a change-chain coin chosen: tapping
/// Notebook does not bring the first one back. (Watch-only is where it did:
/// with the key, a chosen change coin skips the suggestion.)
#[test]
fn tapping_notebook_keeps_its_deselected_coins_out() {
    i_slint_backend_testing::init_no_event_loop();
    for (i, material) in [MNEMONIC.to_string(), watch_only()].into_iter().enumerate() {
        let (mut st, app, _) = drafting(&format!("change{i}"), &material, false, &[9], &[]);
        notebook_coin(&mut st);
        let owner = app_core::identity::realize_change(&parse_key_material(MNEMONIC, NET).unwrap(), NET, st.account, 0).unwrap();
        st.change_coins.push(ChangeCoin {
            index: 0,
            address: owner.address.clone(),
            script_pubkey_hex: hex::encode(p2tr_script_pubkey(&owner.output_x())),
            txid: "44".repeat(32),
            vout: 0,
            value: 45_000,
            confirmed: true,
        });
        st.refresh_compose(&app);
        for coin in ["33", "44"] {
            st.on_toggle_coin(&app, "notebook".into(), format!("{}:0", coin.repeat(32)).into());
        }
        let chosen = [("change".to_string(), "44".repeat(32), 0)];
        assert_eq!(st.mixed_selected, chosen);
        st.on_set_pay_from(&app, "notebook".into());
        assert_eq!(st.mixed_selected, chosen);
    }
}
