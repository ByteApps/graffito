//! A note paid only by an external wallet carries what Compose shows (its
//! recipients, the gift, the fee), and one that cannot be carried is refused in
//! words before anything is built. Everything is read back from the built
//! transaction, by the recipients' own stores and by this device after the
//! broadcast and the scan that follows it. Keys are public test phrases; nothing
//! touches the network.

use super::money_text_tests::wallet;
use super::pay_sources_tests::{found, pay_from, sign_outside, toggle, use_wallet, ABANDON, THREE};
use super::*;
use crate::{ComposeAction, ContactsAction, FundingWalletsAction, PayFromAction, Route, UiAction};
use app_core::notes_core::bundle::{Identity, OnchainTx, SyncBundle};
use app_core::notes_core::envelope::{decode_note, FLAG_DIRECTED, FLAG_MLKEM, FLAG_MULTI, FLAG_PRIVATE, FLAG_PW};
use app_core::notes_core::pq::{MlKemAlg, MlKemKeypair};
use app_core::store::Store;

/// The phrase of the wallet that pays: not this device's.
const PAYER: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
const PASS: &str = "correct horse battery staple";

fn payer() -> app_core::identity::KeyMaterial {
    parse_key_material(PAYER, Network::Regtest).unwrap()
}

pub(super) fn payer_wallet() -> FundingWallet {
    let d = app_core::spending::funding_descriptor(&payer(), Network::Regtest, 0).unwrap();
    FundingWallet::create(&d, "Desk", Network::Regtest).unwrap()
}

/// A keyed wallet writes a note while its notebook pays.
fn drafting(material: &str) -> (State, String) {
    let (from, _) = pay_from("http://127.0.0.1:1");
    let mut st = wallet(material, &[90_000], &[], &[]);
    st.fees = from.fees.clone();
    st.view.compose = from.view.compose.clone();
    st.pq_pw_cost = app_core::notes_core::pq::PwCost::Standard;
    let fw = payer_wallet();
    let id = fw.id.clone();
    st.funding_wallets.push(fw);
    st.view.ui.screen = Route::PayFrom;
    st.view.compose.compose_text = "hello".into();
    st.resolve_payfrom_default();
    st.refresh_compose();
    assert_eq!(st.payfrom_active_source, "notebook");
    (st, id)
}

/// The wallet is put to use, and pays.
pub(super) fn pay_outside(st: &mut State, id: &str, coins: &[(u8, u64)]) {
    st.view.ui.screen = Route::PayFrom;
    use_wallet(st, id, found(coins));
    st.funding = Some(payer_wallet().source(Network::Regtest).unwrap());
    st.refresh_compose();
}

pub(super) fn reader(n: u8) -> Identity {
    Identity::from_app_seed(&[n; 32]).unwrap()
}

pub(super) fn kem(n: u8) -> MlKemKeypair {
    MlKemKeypair::from_seed(if n % 2 == 0 { MlKemAlg::MlKem768 } else { MlKemAlg::MlKem1024 }, &[n; 64])
}

/// Contacts with (or without) a quantum key become the note's recipients.
fn address_to(st: &mut State, readers: &[u8], with_kem: bool) {
    let addrs: Vec<String> = readers.iter().map(|n| reader(*n).address(Network::Regtest)).collect();
    for (n, a) in readers.iter().zip(&addrs) {
        st.contacts.push(app_core::store::Contact {
            address: a.clone(),
            name: format!("Reader {n}"),
            network: "regtest".into(),
            updated_at: 0,
            synced: false,
            mlkem_ek: with_kem.then(|| app_core::notes_core::pq::export_public(kem(*n).alg(), kem(*n).ek())),
        });
    }
    st.to_address = addrs.first().cloned();
    st.to_addresses_extra = addrs.iter().skip(1).cloned().collect();
    st.pq_recipient_cache = None;
    st.refresh_compose();
}

fn lock_with(st: &mut State, pass: &str) {
    st.dispatch_compose(ComposeAction::SetPassphraseEnabled(true));
    st.view.compose.pq_passphrase_text = pass.to_string().into();
    st.dispatch_compose(ComposeAction::PqPassphraseChanged(pass.to_string().into()));
}

fn built(st: &State) -> &BuiltPsbt {
    st.built_psbt.as_ref().unwrap_or_else(|| panic!("nothing built: {}", st.view.ui.status))
}

fn payloads(tx: &bitcoin::Transaction) -> Vec<Vec<u8>> {
    tx.output
        .iter()
        .filter_map(|o| app_core::notes_core::tx::op_return_payload(o.script_pubkey.as_bytes()).map(<[u8]>::to_vec))
        .collect()
}

fn flags(st: &State) -> u8 {
    decode_note(&payloads(&built(st).psbt.unsigned_tx)).expect("a note").flags
}

/// What the transaction pays to `address`.
fn paid_to(st: &State, address: &str) -> Vec<u64> {
    let spk = Recipient::parse(Network::Regtest, address).unwrap().spk;
    built(st).psbt.unsigned_tx.output.iter().filter(|o| o.script_pubkey.as_bytes() == spk).map(|o| o.value.to_sat()).collect()
}

/// The transaction as the scanner (`chain::client::classify_tx`) hands it to
/// the wallet at `me`: the payer's address is the sender.
fn scanned(tx: &bitcoin::Transaction, me: &str) -> OnchainTx {
    let outputs: Vec<String> = tx
        .output
        .iter()
        .filter_map(|o| bitcoin::Address::from_script(&o.script_pubkey, bitcoin::Network::Regtest).ok())
        .map(|a| a.to_string())
        .collect();
    let taproot = |a: &&String| a.starts_with("bcrt1p") && a.as_str() != me;
    OnchainTx {
        txid: tx.compute_txid().to_string(),
        height: Some(1),
        blocktime: Some(1),
        spends_from_self: false,
        payloads: payloads(tx).iter().map(hex::encode).collect(),
        pays_self: true,
        sender: Some(payer_wallet().source(Network::Regtest).unwrap().derive(0, 0).unwrap().address),
        author_candidates: outputs.iter().filter(taproot).cloned().collect(),
        recipient: outputs.iter().find(taproot).cloned(),
        input_prevout_spks: Vec::new(),
        output_addrs: outputs,
        first_input_outpoint: Some(tx.input[0].previous_output.to_string()),
    }
}

fn scan(store: &mut Store, me: &Identity, note: OnchainTx) {
    let bundle = SyncBundle { network: "regtest".into(), full: true, tip_height: 1, notes_onchain: vec![note], ..Default::default() };
    store.apply_bundle(&bundle, me, Network::Regtest, &[], &[], &[]).unwrap();
}

/// The transaction as reader `n`'s own scan sees it, put into their store.
/// `first_input` other than the real one stands for a note moved elsewhere.
fn received(st: &State, n: u8, first_input: Option<String>) -> Store {
    let me = reader(n);
    let mut note = scanned(&built(st).psbt.unsigned_tx, &me.address(Network::Regtest));
    note.first_input_outpoint = first_input.or(note.first_input_outpoint);
    let mut store = Store::new(&me.output_x, Network::Regtest);
    scan(&mut store, &me, note);
    store
}

/// What reader `n` reads, or `None`.
fn reads(st: &State, n: u8, first_input: Option<String>) -> Option<String> {
    received(st, n, first_input).notes.first()?.text.clone()
}

/// The other device signs; its file comes back and the node takes it.
fn sign_and_publish(st: &mut State) -> String {
    let mut psbt = built(st).psbt.clone();
    let coins = st.funding_coins.clone();
    app_core::psbt_build::sign_own_wpkh_inputs(&mut psbt, &payer(), Network::Regtest, 0, &coins).unwrap();
    st.dispatch_ui(UiAction::PsbtLoaded(psbt.to_string().into()));
    assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.ui.status);
    let p = st.pending_broadcast.clone().unwrap();
    st.apply_psbt_broadcast_result(PsbtBroadcastResult {
        snap: PsbtBroadcastSnapshot {
            identity_addr: st.ident.as_ref().unwrap().address.clone(),
            txid: p.txid.clone(),
            raw: p.raw_hex,
            vsize: p.vsize,
        },
        result: Ok(p.txid.clone()),
    });
    p.txid
}

fn refused(st: &mut State, words: &str) {
    st.built_psbt = None;
    sign_outside(st);
    assert!(st.built_psbt.is_none(), "something was built");
    assert!(st.view.ui.status.contains(words), "{:?} says not {words:?}", st.view.ui.status);
    assert_eq!(st.view.ui.screen, Route::Compose);
}

// ---- each thing Compose shows is in the transaction --------------------------

#[test]
fn every_recipient_is_paid_and_reads_the_note() {
    for private in [false, true] {
        let (mut st, id) = drafting(ABANDON);
        st.view.compose.compose_private = private;
        address_to(&mut st, &[9, 10, 11], false);
        pay_outside(&mut st, &id, &THREE[..1]);
        sign_outside(&mut st);
        for n in [9, 10, 11] {
            assert_eq!(paid_to(&st, &reader(n).address(Network::Regtest)).len(), 1, "private={private} reader {n}");
            assert_eq!(reads(&st, n, None).as_deref(), Some("hello"), "private={private} reader {n}");
        }
        assert_eq!(flags(&st), FLAG_DIRECTED | FLAG_MULTI | if private { FLAG_PRIVATE } else { 0 });
    }
}

#[test]
fn the_gift_is_the_one_shown() {
    for (readers, private) in [(&[9u8][..], false), (&[9][..], true), (&[9, 10, 11][..], false), (&[9, 10, 11][..], true)] {
        let (mut st, id) = drafting(ABANDON);
        st.view.compose.compose_private = private;
        address_to(&mut st, readers, false);
        st.dispatch_compose(ComposeAction::SetComposeGift("1500".into()));
        pay_outside(&mut st, &id, &THREE[..1]);
        assert_eq!(st.view.compose.pill_gift, "Gift 1500");
        sign_outside(&mut st);
        for n in readers {
            assert_eq!(paid_to(&st, &reader(*n).address(Network::Regtest)), [1_500], "private={private} of {}", readers.len());
        }
    }
}

/// Bound to the first chosen coin, for one recipient and for three.
#[test]
fn a_private_note_opens_only_with_its_own_first_coin() {
    for readers in [&[9u8][..], &[9, 10, 11][..]] {
        let (mut st, id) = drafting(ABANDON);
        st.view.compose.compose_private = true;
        address_to(&mut st, readers, false);
        pay_outside(&mut st, &id, THREE);
        toggle(&mut st, &id, 1);
        sign_outside(&mut st);
        let tx = &built(&st).psbt.unsigned_tx;
        assert_eq!(tx.input[0].previous_output.to_string(), format!("{}:0", hex::encode([2; 32])));
        let second = tx.input[1].previous_output.to_string();
        for n in readers {
            assert_eq!(reads(&st, *n, None).as_deref(), Some("hello"));
            assert_eq!(reads(&st, *n, Some(second.clone())), None);
        }
        assert_eq!(reads(&st, 12, None), None, "somebody else");
    }
}

/// Price, size and total on Compose are those of the transaction, on both
/// sides of the point where the leftover is too small for change.
#[test]
fn compose_prices_the_transaction_that_is_built() {
    for (readers, private, coins) in [
        (&[][..], false, &[(1u8, 50_000u64)][..]),
        (&[][..], true, &[(1, 50_000), (2, 700)][..]),
        (&[9u8][..], true, &[(1, 50_000)][..]),
        (&[9, 10, 11][..], false, &[(1, 50_000)][..]),
        (&[9, 10, 11][..], true, &[(1, 5_600)][..]),
        (&[9, 10, 11][..], true, &[(1, 50_000), (2, 60_000)][..]),
    ] {
        let (mut st, id) = drafting(ABANDON);
        st.view.compose.compose_private = private;
        address_to(&mut st, readers, false);
        st.dispatch_compose(ComposeAction::SetComposeGift("1200".into()));
        pay_outside(&mut st, &id, coins);
        assert!(st.view.ui.spend_enough, "{}", st.view.compose.cost_line);
        let (size, total, gift) = (
            st.view.compose.cost_size.clone(),
            st.view.compose.cost_total_with_gift.clone(),
            st.view.compose.cost_gift.clone(),
        );
        sign_outside(&mut st);
        let b = built(&st);
        let sent = 1_200 * readers.len() as u64;
        assert_eq!(b.sent_to_recipient, sent);
        assert_eq!(total, format!("~{} sats", commas(b.fee + sent)), "{readers:?} {private}");
        assert_eq!(gift, gift_row(readers.len(), 1_200, sent));
        let mut signed = b.psbt.clone();
        app_core::psbt_build::sign_own_wpkh_inputs(&mut signed, &payer(), Network::Regtest, 0, &st.funding_coins).unwrap();
        let vsize = finalize_extract(signed).unwrap().2;
        let shown: usize = size.split('~').nth(1).unwrap().trim_end_matches(" vB").parse().unwrap();
        assert!((vsize..=vsize + coins.len()).contains(&shown), "{size} is {vsize}");
        let line = &st.view.export_psbt.psbt_cost_line;
        assert!(line.starts_with(if private { "private note" } else { "public note" }), "{line}");
        assert!(line.contains(&format!("fee {} sats", b.fee)) && line.ends_with(&gift_cost_suffix(readers.len(), 1_200)), "{line}");
    }
}

/// One sat decides, and it is the sat that decides whether the builder can.
#[test]
fn the_chosen_coins_are_enough_exactly_when_the_note_can_be_built() {
    let (mut st, id) = drafting(ABANDON);
    address_to(&mut st, &[9, 10, 11], false);
    st.dispatch_compose(ComposeAction::SetComposeGift("5000".into()));
    pay_outside(&mut st, &id, &[(1, 10_000)]);
    assert!(!st.view.ui.spend_enough, "less than the three gifts");
    let short: u64 = st.view.compose.shortfall_sats.replace(',', "").parse().unwrap();
    assert!(st.view.compose.cost_line.contains(&st.view.compose.shortfall_sats), "{}", st.view.compose.cost_line);
    refused(&mut st, "sats short for this note");
    pay_outside(&mut st, &id, &[(1, 10_000 + short - 1)]);
    assert!(!st.view.ui.spend_enough);
    refused(&mut st, "1 sats short");
    pay_outside(&mut st, &id, &[(1, 10_000 + short)]);
    assert!(st.view.ui.spend_enough);
    sign_outside(&mut st);
    assert_eq!((built(&st).change, built(&st).sent_to_recipient), (0, 15_000));
}

#[test]
fn a_note_too_large_for_one_transaction_is_refused() {
    let (mut st, id) = drafting(ABANDON);
    pay_outside(&mut st, &id, &[(1, 5_000_000)]);
    st.view.compose.compose_text = "x".repeat(120_000);
    refused(&mut st, "too large");
    assert!(st.view.compose.cost_line.contains("too large") && !st.view.ui.spend_enough);
    st.view.compose.compose_text = "hello".into();
    sign_outside(&mut st);
    built(&st);
}

// ---- after the broadcast ----------------------------------------------------

/// Recorded as the user's own note with its recipients, and still that, once
/// and readable, after the scan that finds it on the chain.
#[test]
fn the_note_is_kept_and_opens_again_after_the_scan() {
    for (readers, private) in [(&[][..], true), (&[9u8][..], true), (&[9, 10, 11][..], true), (&[][..], false), (&[9][..], false), (&[9, 10, 11][..], false)] {
        let (mut st, id) = drafting(ABANDON);
        st.view.compose.compose_private = private;
        address_to(&mut st, readers, false);
        st.dispatch_compose(ComposeAction::SetComposeGift("700".into()));
        pay_outside(&mut st, &id, &THREE[..1]);
        sign_outside(&mut st);
        let tx = built(&st).psbt.unsigned_tx.clone();
        let fee = built(&st).fee;
        let published = st.view.home.published_seq;
        let txid = sign_and_publish(&mut st);
        assert_eq!(st.view.home.published_seq, published + 1);
        assert_eq!(st.view.confirm.confirm_private, private);
        assert_eq!(st.view.confirm.confirm_gift_sats, if readers.is_empty() { String::new() } else { commas(700 * readers.len() as u64) });
        let me = st.ident.as_ref().unwrap().full().unwrap().clone_fields();
        let addrs: Vec<String> = readers.iter().map(|n| reader(*n).address(Network::Regtest)).collect();
        let mut store = st.store.clone().unwrap();
        for scanned_too in [false, true] {
            if scanned_too {
                scan(&mut store, &me, scanned(&tx, &me.address(Network::Regtest)));
            }
            let own: Vec<_> = store.notes.iter().filter(|n| !n.received).collect();
            assert_eq!(own.len(), 1);
            let rec = own[0];
            assert_eq!((rec.note_id.as_str(), rec.private, rec.directed, rec.pq_flags), (txid.as_str(), private, !readers.is_empty(), 0));
            assert_eq!(rec.text.as_deref(), Some("hello"));
            assert_eq!(rec.recipient.as_ref(), addrs.first());
            assert_eq!(rec.recipients, if addrs.len() > 1 { addrs.clone() } else { Vec::new() });
            assert_eq!((rec.fee, rec.funded_by.as_deref()), (Some(fee), Some("wallet:Desk")));
            assert_eq!(store.notes.len(), 1, "found again, not twice: {readers:?} private={private}");
        }
        if private {
            // The chain alone is enough: a restored wallet reads it too.
            let mut fresh = Store::new(&me.output_x, Network::Regtest);
            scan(&mut fresh, &me, scanned(&tx, &me.address(Network::Regtest)));
            assert_eq!(fresh.notes[0].text.as_deref(), Some("hello"), "{readers:?}");
        }
    }
}

/// Review names the people the note was built for, whatever the draft says now.
#[test]
fn review_names_the_recipients_of_the_built_note() {
    let (mut st, id) = drafting(ABANDON);
    address_to(&mut st, &[9], false);
    pay_outside(&mut st, &id, &THREE[..1]);
    sign_outside(&mut st);
    st.to_address = None;
    sign_and_publish(&mut st);
    assert!(st.view.confirm.confirm_directed);
    assert_eq!(st.view.confirm.confirm_recipient_name, "Reader 9");
    assert_eq!(st.view.ui.confirm_warn, "");
}

// ---- refused before anything is built ---------------------------------------

/// Whoever scans such a transaction takes the payer for its writer, so the
/// note would open for nobody. When this fails because it does open, the
/// refusal below can go.
#[test]
fn a_layered_note_paid_by_another_wallet_opens_for_nobody() {
    let (mut st, id) = drafting(ABANDON);
    pay_outside(&mut st, &id, &THREE[..1]);
    let me = st.ident.as_ref().unwrap().full().unwrap().clone_fields();
    let to: Vec<Recipient> = [9, 10].iter().map(|n| Recipient::parse(Network::Regtest, &reader(*n).address(Network::Regtest)).unwrap()).collect();
    let source = payer_wallet().source(Network::Regtest).unwrap();
    let plan = FundingPlan { source: &source, coins: &st.funding_coins.clone(), change_index: 0, fee_rate: 2.0, change_override: None };
    let np = NoteParams { identity: &me, text: "hello", private: true, recipient: None, max_op_return_bytes: DEFAULT_CHUNK, network: Network::Regtest };
    let pw = app_core::notes_core::pq::PwLayer { password: PASS, cost: app_core::notes_core::pq::PwCost::Standard };
    st.built_psbt = Some(app_core::psbt_build::build_funding_psbt_multi_pq(&plan, &np, &to, None, Some(pw), 330, 0).unwrap());
    let mut store = received(&st, 9, None);
    let txid = store.notes[0].note_id.clone();
    assert!(store.unlock_note(&txid, &reader(9), &[], Some(PASS)).is_err());
}

#[test]
fn a_passphrase_is_refused_and_never_left_out() {
    for readers in [&[][..], &[9u8][..], &[9, 10, 11][..]] {
        let (mut st, id) = drafting(ABANDON);
        st.view.compose.compose_private = true;
        address_to(&mut st, readers, false);
        lock_with(&mut st, PASS); // typed while the notebook pays
        pay_outside(&mut st, &id, &THREE[..1]);
        assert!(st.view.compose.pill_passphrase_on);
        refused(&mut st, crate::copy::LAYERS_NEED_NOTEBOOK);
        st.dispatch_compose(ComposeAction::SetPassphraseEnabled(false));
        sign_outside(&mut st);
        assert_eq!(flags(&st) & (FLAG_PW | FLAG_MLKEM), 0);
    }
}

/// Compose goes on showing the protection the note had; Sign refuses it until
/// it is turned off.
#[test]
fn quantum_protection_is_refused_and_never_left_out() {
    for readers in [&[][..], &[9u8][..], &[9, 10, 11][..]] {
        let (mut st, id) = drafting(ABANDON);
        st.view.compose.compose_private = true;
        if readers.is_empty() {
            st.keys.pq_imported = Some(kem(8));
        }
        address_to(&mut st, readers, true);
        let shown = st.view.compose.pill_quantum.clone();
        assert!(shown.starts_with("Quantum protection "), "{shown}");
        pay_outside(&mut st, &id, &THREE[..1]);
        assert_eq!(st.view.compose.pill_quantum, shown);
        assert!(st.view.compose.pill_quantum_tappable, "it can be turned off");
        refused(&mut st, crate::copy::LAYERS_NEED_NOTEBOOK);
        st.dispatch_compose(ComposeAction::PqMlkemToggled(false));
        sign_outside(&mut st);
        assert_eq!(flags(&st) & (FLAG_PW | FLAG_MLKEM), 0);
    }
}

#[test]
fn coins_of_two_external_wallets_are_refused() {
    for material in [ABANDON, super::pay_sources_tests::TPUB] {
        let (mut st, id) = if material == ABANDON { drafting(ABANDON) } else { pay_from("http://127.0.0.1:1") };
        st.view.compose.compose_text = "hello".into();
        let other = FundingWallet::create(super::pay_sources_tests::TPUB, "Other", Network::Regtest).unwrap();
        let (a, b) = if material == ABANDON { (id, other.id.clone()) } else { (id, payer_wallet().id) };
        st.funding_wallets.push(if material == ABANDON { other } else { payer_wallet() });
        use_wallet(&mut st, &a, found(&THREE[..1]));
        st.payfrom_wallet_coins.insert(b.clone(), found(&[(7, 90_000)]).utxos);
        st.view.ui.screen = Route::PayFrom;
        toggle(&mut st, &b, 7);
        assert!(!st.view.ui.spend_enough, "{material}");
        assert_eq!(st.view.compose.cost_line, crate::copy::ONE_EXTERNAL_WALLET);
        refused(&mut st, crate::copy::ONE_EXTERNAL_WALLET);
        // With a notebook coin too: the mixed path says the same.
        if material == ABANDON {
            let nb = st.store.as_ref().unwrap().utxos[0].txid.clone();
            let vout = st.store.as_ref().unwrap().utxos[0].vout;
            st.dispatch_pay_from(PayFromAction::ToggleCoin("notebook".into(), format!("{nb}:{vout}")));
            assert!(!st.view.ui.spend_enough);
            // It is not said of a change address, and nobody typed one.
            let said = |st: &State| (st.view.compose.cost_line.clone(), st.view.change.change_error.clone());
            assert_eq!(said(&st), (crate::copy::ONE_EXTERNAL_WALLET.into(), String::new()));
            st.dispatch_compose(ComposeAction::ComposeSendMixed);
            assert_eq!(st.view.ui.status, crate::copy::ONE_EXTERNAL_WALLET);
            // An address that is not valid either has its own line.
            st.dispatch_change(crate::ChangeAction::ChangePick("custom".into()));
            st.view.ui.change_address = "bcrt1nonsense".into();
            st.refresh_compose();
            assert_eq!(said(&st), (crate::copy::ONE_EXTERNAL_WALLET.into(), "Not a valid regtest address.".into()));
            st.dispatch_change(crate::ChangeAction::ChangePick("notebook".into()));
            st.change_choice.clear(); // as before the pick
            st.refresh_compose();
            st.dispatch_pay_from(PayFromAction::ToggleCoin("notebook".into(), format!("{nb}:{vout}")));
        }
        toggle(&mut st, &b, 7);
        sign_outside(&mut st);
        assert_eq!(built(&st).psbt.inputs.len(), 1);
    }
}

#[test]
fn change_goes_where_it_is_said_to_go_or_is_refused() {
    let (mut st, id) = drafting(ABANDON);
    pay_outside(&mut st, &id, &THREE[..1]);
    for place in ["notebook", "spending"] {
        st.dispatch_change(crate::ChangeAction::ChangePick(place.into()));
        change_says(&st, crate::copy::EXTERNAL_CHANGE, place);
        refused(&mut st, crate::copy::EXTERNAL_CHANGE);
    }
    st.dispatch_change(crate::ChangeAction::ChangePick(format!("wallet:{id}")));
    change_is_fine(&st, "its own");
    sign_outside(&mut st);
    assert!(built(&st).change > 0);
}

/// Nothing there, or nothing but blanks or a prefix.
pub(super) const NOT_TYPED: [&str; 3] = ["", " \t\n ", " bitcoin: "];

/// While Change names a place that Sign refuses, the Change section says so in
/// the words of Sign, and nothing says it of the coins.
pub(super) fn change_says(st: &State, words: &str, what: &str) {
    let v = &st.view;
    assert_eq!((v.change.change_error.as_str(), v.ui.change_amount.as_str()), (words, words), "{what}");
    assert_eq!((v.ui.spend_enough, v.compose.coins_refused), (true, false), "{what}: the coins do cover it");
    assert_eq!(v.compose.shortfall_sats, "", "{what}");
}

/// Change names a place that Sign pays.
pub(super) fn change_is_fine(st: &State, what: &str) {
    let v = &st.view;
    assert_eq!(v.change.change_error, "", "{what}");
    assert!(v.ui.change_amount.starts_with("Change to ") && v.ui.spend_enough, "{what}: {}", v.ui.change_amount);
}

/// "Custom address" is picked in Change and `typed` is in its field.
fn change_to(st: &mut State, typed: &str) {
    st.dispatch_change(crate::ChangeAction::ChangePick("custom".into()));
    st.view.ui.change_address = typed.into();
    st.dispatch_ui(UiAction::ComposeChanged);
    st.refresh_compose();
}

/// Sign with a custom change address that is not there or not valid: the words,
/// nothing built or signed, and no other place named for the change.
fn no_other_place(st: &mut State, sign: ComposeAction, what: &str) {
    let says = "change address isn't a valid regtest address";
    let words = NOT_TYPED.map(|typed| (typed, crate::copy::CHANGE_ADDRESS_EMPTY));
    for (typed, words) in words.into_iter().chain([("bcrt1nonsense", says)]) {
        change_to(st, typed);
        let empty = words != says;
        st.view.ui.screen = Route::Compose;
        st.view.ui.status = String::new();
        st.dispatch_compose(sign.clone());
        assert!(st.built_psbt.is_none() && st.pending_broadcast.is_none(), "{what} {typed:?}: something was built");
        assert_eq!((st.view.ui.status.as_str(), st.view.ui.screen), (words, Route::Compose), "{what} {typed:?}");
        assert!(st.view.ui.spend_enough, "{what} {typed:?}: the coins do cover it");
        assert_eq!(st.view.change.change_error.is_empty(), empty, "{what} {typed:?}");
        let line = if empty { "Change: enter an address" } else { "Change: ⚠ invalid" };
        assert_eq!(st.view.ui.change_amount, line, "{what} {typed:?}");
    }
}

#[test]
fn an_external_wallet_does_not_pay_without_the_change_address() {
    let (mut st, id) = drafting(ABANDON);
    pay_outside(&mut st, &id, &THREE[..1]);
    no_other_place(&mut st, ComposeAction::FundBuild, "external");
}

#[test]
fn an_external_wallet_does_not_pay_for_a_watch_only_one_without_the_change_address() {
    let (mut st, id) = drafting(super::pay_sources_tests::TPUB);
    pay_outside(&mut st, &id, &THREE[..1]);
    no_other_place(&mut st, ComposeAction::FundBuild, "watch-only, external");
}

#[test]
fn the_notebook_does_not_pay_without_the_change_address() {
    let (mut st, _) = drafting(ABANDON);
    no_other_place(&mut st, ComposeAction::ComposeSend, "notebook");
}

#[test]
fn a_watch_only_notebook_does_not_pay_without_the_change_address() {
    let (mut st, _) = drafting(super::pay_sources_tests::TPUB);
    no_other_place(&mut st, ComposeAction::ComposeSend, "watch-only notebook");
}

/// The address gets all that is left, and the paying wallet nothing.
#[test]
fn a_typed_change_address_gets_the_leftover_of_an_external_wallet() {
    for material in [ABANDON, super::pay_sources_tests::TPUB] {
        let (mut st, id) = drafting(material);
        pay_outside(&mut st, &id, &THREE[..1]);
        let address = reader(12).address(Network::Regtest);
        change_to(&mut st, &format!(" bitcoin:{address}?label=x "));
        sign_outside(&mut st);
        let change = built(&st).change;
        assert!(change > 0, "{material}");
        assert_eq!(paid_to(&st, &address), [change], "{material}");
        let own = payer_wallet().source(Network::Regtest).unwrap().derive(1, st.funding_change_index).unwrap().address;
        assert!(paid_to(&st, &own).is_empty(), "{material}");
    }
}

/// The notebook pays its leftover to itself or to a typed address. Any other
/// place is refused, also a typed one when the file of a watch-only notebook
/// cannot carry it.
#[test]
fn the_notebook_refuses_a_change_place_it_does_not_pay() {
    let address = reader(12).address(Network::Regtest);
    for material in [ABANDON, super::pay_sources_tests::TPUB] {
        let (mut st, id) = drafting(material);
        let sign = |st: &mut State| {
            st.view.ui.screen = Route::Compose;
            st.dispatch_compose(ComposeAction::ComposeSend);
            let raw = st.pending_broadcast.take().map(|p| p.raw_hex);
            let tx = raw.map(|raw| bitcoin::consensus::encode::deserialize_hex::<bitcoin::Transaction>(&raw).unwrap());
            tx.or(st.built_psbt.take().map(|b| b.psbt.unsigned_tx))
        };
        let paid = |tx: &bitcoin::Transaction, to: &str| {
            let spk = Recipient::parse(Network::Regtest, to).unwrap().spk;
            tx.output.iter().any(|o| o.script_pubkey.as_bytes() == spk)
        };
        for place in ["spending".into(), format!("wallet:{id}")] {
            st.dispatch_change(crate::ChangeAction::ChangePick(place.clone()));
            change_says(&st, crate::copy::OWN_CHANGE, &format!("{material} {place}"));
            assert!(sign(&mut st).is_none(), "{material} {place}: something was built");
            assert_eq!(st.view.ui.status, crate::copy::OWN_CHANGE, "{material} {place}");
        }
        st.dispatch_change(crate::ChangeAction::ChangePick("notebook".into()));
        change_is_fine(&st, material);
        let own = st.ident.as_ref().unwrap().address.clone();
        assert!(paid(&sign(&mut st).expect("built"), &own), "{material}");
        change_to(&mut st, &address);
        match material == ABANDON {
            true => change_is_fine(&st, "typed"),
            false => change_says(&st, crate::copy::WATCH_CHANGE, "watch-only, typed"),
        }
        let tx = sign(&mut st);
        if material == ABANDON {
            let tx = tx.expect("built");
            assert!(paid(&tx, &address) && !paid(&tx, &own));
        } else {
            assert!(tx.is_none(), "watch-only: something was built");
            assert_eq!(st.view.ui.status, crate::copy::WATCH_CHANGE);
            st.dispatch_change(crate::ChangeAction::ChangePick("notebook".into()));
            change_is_fine(&st, "watch-only, back to the notebook");
            assert!(paid(&sign(&mut st).expect("built"), &own));
        }
    }
}

/// A second external wallet beside the payer's: its id.
fn add_other(st: &mut State) -> String {
    let other = FundingWallet::create(super::pay_sources_tests::TPUB, "Other", Network::Regtest).unwrap();
    let id = other.id.clone();
    st.funding_wallets.push(other);
    id
}

fn sources(st: &State) -> Vec<&str> {
    st.mixed_selected.iter().map(|(s, ..)| s.as_str()).collect()
}

/// A mix pays its leftover to an external wallet only while that wallet is in
/// it: any other one is refused before the seed is asked for.
#[test]
fn a_mix_pays_change_only_to_the_external_wallet_in_it() {
    let (mut st, desk) = drafting(ABANDON);
    let other = add_other(&mut st);
    pay_outside(&mut st, &desk, &THREE[..1]);
    super::money_text_tests::add_spending(&mut st, 90_000);
    st.spending_scanned = true;
    st.dispatch_pay_from(PayFromAction::ToggleCoin("spending".into(), format!("{}:0", "ab".repeat(32))));
    st.view.ui.screen = Route::Compose;
    st.keys.pq_look.set(PqSaved::No); // Compose has asked
    let mut app = super::unlock_tests::App::locked(st);
    app.tap(crate::ChangeAction::ChangePick(format!("wallet:{other}")));
    change_says(&app.st, crate::copy::OWN_CHANGE, "not in the mix");
    app.tap(ComposeAction::ComposeSendMixed);
    assert_eq!((app.asked(), app.status()), (0, crate::copy::OWN_CHANGE), "not in the mix");
    assert!(app.st.built_psbt.is_none() && app.st.keys.pending_unlock.is_none());
    app.tap(crate::ChangeAction::ChangePick(format!("wallet:{desk}")));
    change_is_fine(&app.st, "in the mix");
    app.tap(ComposeAction::ComposeSendMixed);
    assert_eq!((app.asked(), app.status()), (1, crate::copy::UNLOCK_WAITING), "in the mix");
}

/// The mixed Sign with the seed locked: coins of two external wallets are
/// refused before anything is asked, and with one of them the seed is asked for.
#[test]
fn coins_of_two_external_wallets_are_refused_before_the_seed() {
    for own in ["spending", "change"] {
        let (mut st, desk) = drafting(ABANDON);
        let other = add_other(&mut st);
        pay_outside(&mut st, &desk, &THREE[..1]);
        st.payfrom_wallet_coins.insert(other.clone(), found(&[(7, 90_000)]).utxos);
        super::money_text_tests::add_spending(&mut st, 90_000);
        st.spending_scanned = true;
        st.change_coins = vec![app_core::chain::ChangeCoin {
            index: 0,
            address: String::new(),
            script_pubkey_hex: String::new(),
            txid: "ef".repeat(32),
            vout: 1,
            value: 40_000,
            confirmed: true,
        }];
        let (panel, coin) = match own {
            "spending" => ("spending", format!("{}:0", "ab".repeat(32))),
            _ => ("notebook", format!("{}:1", "ef".repeat(32))),
        };
        st.dispatch_pay_from(PayFromAction::ToggleCoin(panel.into(), coin));
        toggle(&mut st, &other, 7);
        assert!(sources(&st).contains(&own) && st.two_external_wallets(), "{:?}", sources(&st));
        st.view.ui.screen = Route::Compose;
        st.keys.pq_look.set(PqSaved::No); // Compose has asked
        let mut app = super::unlock_tests::App::locked(st);
        app.tap(ComposeAction::ComposeSendMixed);
        assert_eq!((app.asked(), app.status()), (0, crate::copy::ONE_EXTERNAL_WALLET), "{own}");
        assert!(app.st.keys.pending_unlock.is_none() && app.st.pending_broadcast.is_none(), "{own}");
        assert!(app.st.built_psbt.is_none() && app.st.view.ui.screen == Route::Compose, "{own}");
        toggle(&mut app.st, &other, 7);
        app.tap(ComposeAction::ComposeSendMixed);
        assert_eq!((app.asked(), app.status()), (1, crate::copy::UNLOCK_WAITING), "{own}: one wallet");
    }
}

#[test]
fn another_external_wallet_put_to_use_replaces_the_first() {
    let (mut st, desk) = drafting(ABANDON);
    let other = add_other(&mut st);
    use_wallet(&mut st, &other, found(&[(7, 90_000)]));
    assert_eq!(sources(&st), [format!("wallet:{other}")]);
    pay_outside(&mut st, &desk, &THREE[..2]);
    assert_eq!(sources(&st), [format!("wallet:{desk}"), format!("wallet:{desk}")]);
    assert!(st.view.ui.spend_enough, "{}", st.view.compose.cost_line);
    sign_outside(&mut st);
    assert_eq!(built(&st).psbt.inputs.len(), 2);
}

#[test]
fn a_removed_external_wallet_leaves_no_coin_chosen() {
    // The one that pays: nothing is left, and the choice of the other stays.
    for remove_the_payer in [false, true] {
        let (mut st, desk) = drafting(ABANDON);
        let other = add_other(&mut st);
        pay_outside(&mut st, &desk, &THREE[..1]);
        st.payfrom_wallet_coins.insert(other.clone(), found(&[(7, 90_000)]).utxos);
        toggle(&mut st, &other, 7); // on purpose: both, and the other is the active one
        assert_eq!(st.view.compose.cost_line, crate::copy::ONE_EXTERNAL_WALLET);
        let (gone, left) = if remove_the_payer { (&other, &desk) } else { (&desk, &other) };
        st.dispatch_funding_wallets(FundingWalletsAction::RemoveFundingWallet(gone.clone()));
        assert_eq!(sources(&st), [format!("wallet:{left}")]);
        assert!(!st.payfrom_wallet_coins.contains_key(gone));
        assert!(st.view.ui.spend_enough, "{}", st.view.compose.cost_line);
        assert_eq!(st.active_funding_id.as_ref(), Some(left));
        sign_outside(&mut st);
        assert_eq!(built(&st).psbt.inputs.len(), 1);
    }
}

#[test]
fn compose_says_why_an_external_wallet_without_a_choice_cannot_pay() {
    let (mut st, id) = drafting(ABANDON);
    pay_outside(&mut st, &id, &THREE[..1]);
    toggle(&mut st, &id, 1);
    assert!(!st.view.ui.spend_enough);
    assert_eq!(st.view.compose.cost_line, crate::copy::NO_COINS_SELECTED);
    toggle(&mut st, &id, 1);
    use_wallet(&mut st, &id, found(&[(4, 80_000)])); // the chosen one is gone
    assert!(!st.view.ui.spend_enough);
    assert_eq!(st.view.compose.cost_line, crate::copy::CHOSEN_COINS_GONE);
    toggle(&mut st, &id, 4);
    assert!(st.view.ui.spend_enough && st.view.compose.cost_line != crate::copy::CHOSEN_COINS_GONE);
}

/// The file for the other device has only its coins, so a choice with the
/// notebook's or the spending wallet's is not turned into one without them.
#[test]
fn an_external_file_is_refused_while_other_coins_are_chosen() {
    for spending in [false, true] {
        let (mut st, id) = drafting(ABANDON);
        super::money_text_tests::add_spending(&mut st, 90_000);
        pay_outside(&mut st, &id, &THREE[..1]);
        let nb = &st.store.as_ref().unwrap().utxos[0];
        let (source, coin) =
            if spending { ("spending", format!("{}:0", "ab".repeat(32))) } else { ("notebook", format!("{}:{}", nb.txid, nb.vout)) };
        let other = PayFromAction::ToggleCoin(source.into(), coin);
        st.dispatch_pay_from(other.clone());
        assert!(st.view.ui.mixed_linkage_hint, "{source}");
        refused(&mut st, crate::copy::EXTERNAL_COINS_ONLY);
        st.dispatch_pay_from(other);
        sign_outside(&mut st);
        assert_eq!(built(&st).psbt.inputs.len(), 1, "{source}");
    }
}

/// "The coins you chose are gone" is said of one choice, and ends with it.
#[test]
fn chosen_coins_gone_ends_with_the_choice() {
    let gone = || {
        let (mut st, id) = drafting(ABANDON);
        pay_outside(&mut st, &id, &THREE[..1]);
        use_wallet(&mut st, &id, found(&[(4, 80_000)]));
        assert_eq!(st.payfrom_pick_gone.as_ref(), Some(&id));
        (st, id)
    };
    let (mut st, id) = gone();
    st.dispatch_funding_wallets(FundingWalletsAction::RemoveFundingWallet(id));
    assert_eq!(st.payfrom_pick_gone, None, "removed");
    let (mut st, _) = gone();
    st.dispatch_ui(UiAction::FundingClear);
    assert_eq!(st.payfrom_pick_gone, None, "cleared");
    let (mut st, _) = gone();
    st.dispatch_contacts(ContactsAction::PickContact("self".into()));
    assert_eq!(st.payfrom_pick_gone, None, "a new note");
    let (mut st, _) = gone();
    st.dispatch_settings(crate::SettingsAction::SetNetwork("testnet4".into()));
    assert_eq!((st.network, &st.payfrom_pick_gone), (Network::Testnet4, &None), "another network");
    let (mut st, _) = gone();
    st.dispatch_settings(crate::SettingsAction::OpenAccountPicker);
    st.dispatch_account_picker(crate::AccountPickerAction::PickAccount(1));
    assert_eq!((st.account, &st.payfrom_pick_gone), (1, &None), "another account");
    let (mut st, _) = gone();
    st.activate(PAYER, false).unwrap();
    assert_eq!(st.payfrom_pick_gone, None, "another wallet");
}

/// The note goes out with other coins after all: its choice ends with it.
#[test]
fn chosen_coins_gone_ends_with_the_broadcast() {
    for kind in ["notebook", "spending", "mixed"] {
        let (mut st, id) = drafting(ABANDON);
        super::money_text_tests::add_spending(&mut st, 90_000);
        pay_outside(&mut st, &id, &THREE[..1]);
        use_wallet(&mut st, &id, found(&[(4, 80_000)]));
        assert!(st.payfrom_pick_gone.is_some());
        let (txid, source) = ("aa".repeat(32), st.spending_source.clone());
        let (text, result) = ("hello".to_string(), Ok(txid.clone()));
        match kind {
            "notebook" => st.apply_notebook_compose_result(NotebookComposeResult {
                note_id: txid, fee: 1, vsize: 1, to: None, private: false, pq_flags: 0, result,
            }),
            "spending" => st.apply_spending_compose_result(SpendingComposeResult {
                text, private: false, to: None, recipients: Vec::new(), gift: 0, raw: String::new(), txid, vsize: 1,
                built_fee: 1, built_change: 0, spent_outpoints: Vec::new(), change_index: 0, change_raw: String::new(),
                source: source.unwrap(), result,
            }),
            _ => st.apply_mixed_compose_result(MixedComposeResult {
                text, private: false, to: None, recipients: Vec::new(), gift: 0, raw: String::new(), txid, vsize: 1,
                built_fee: 1, built_change: 0, change_default: app_core::mixed::ChangeDefault::Notebook,
                notebook_spent: Vec::new(), spent_spending: Vec::new(), change_spent: Vec::new(), payloads_len: 1,
                recipient_count: 0, change_index: 0, spending_source: source, result,
            }),
        }
        assert!(st.mixed_selected.is_empty(), "{kind}: {}", st.view.ui.status);
        assert_eq!(st.payfrom_pick_gone, None, "{kind}");
    }
}

// ---- coins_refused -------------------------------------------------------------

/// (`spend_enough`, `coins_refused`)
fn verdict(st: &State) -> (bool, bool) {
    (st.view.ui.spend_enough, st.view.compose.coins_refused)
}

const PAYS: (bool, bool) = (true, false);
const REFUSED: (bool, bool) = (false, true);
/// Off for a reason that is not the choice of coins.
const OFF: (bool, bool) = (false, false);

fn toggle_notebook(st: &mut State) {
    let u = &st.store.as_ref().unwrap().utxos[0];
    let coin = format!("{}:{}", u.txid, u.vout);
    st.dispatch_pay_from(PayFromAction::ToggleCoin("notebook".into(), coin));
}

fn write(st: &mut State, text: &str) {
    st.view.compose.compose_text = text.into();
    st.refresh_compose();
}

#[test]
fn coins_of_two_external_wallets_are_no_shortfall() {
    let (mut st, desk) = drafting(ABANDON);
    let other = add_other(&mut st);
    pay_outside(&mut st, &desk, &THREE[..1]);
    assert_eq!(verdict(&st), PAYS);
    st.payfrom_wallet_coins.insert(other.clone(), found(&[(7, 90_000)]).utxos);
    // Only external coins.
    toggle(&mut st, &other, 7);
    assert_eq!((verdict(&st), &*st.view.compose.cost_line), (REFUSED, crate::copy::ONE_EXTERNAL_WALLET));
    // The mixed path: a coin of the notebook too, then one external wallet less.
    toggle_notebook(&mut st);
    assert!(st.view.ui.mixed_linkage_hint);
    assert_eq!((verdict(&st), &*st.view.compose.cost_line), (REFUSED, crate::copy::ONE_EXTERNAL_WALLET));
    toggle(&mut st, &other, 7);
    assert!(st.view.ui.mixed_linkage_hint && !st.two_external_wallets());
    assert_eq!(verdict(&st), PAYS);
    // The same with an external coin as the last tap.
    toggle(&mut st, &other, 7);
    assert_eq!(verdict(&st), REFUSED);
    // Back to only external coins, and to one wallet.
    toggle_notebook(&mut st);
    assert_eq!(verdict(&st), REFUSED);
    write(&mut st, "");
    assert_eq!(verdict(&st), REFUSED, "it does not depend on the text");
    write(&mut st, "hello");
    toggle(&mut st, &other, 7);
    assert_eq!(verdict(&st), PAYS);
}

/// A wallet with its own keys signs such a mix, so only the price counts there;
/// a watch-only one never does, whichever coin was chosen last.
#[test]
fn coins_outside_the_external_wallet_are_refused_only_without_keys() {
    let (mut st, desk) = drafting(ABANDON);
    pay_outside(&mut st, &desk, &[(1, 1_000)]);
    toggle_notebook(&mut st);
    assert!(st.view.ui.mixed_linkage_hint);
    assert_eq!(verdict(&st), PAYS);
    assert_eq!(st.external_problem().as_deref(), Some(crate::copy::EXTERNAL_COINS_ONLY), "said of the external file alone");
    st.view.compose.rate_text = "5000".into();
    write(&mut st, "hello");
    assert!(st.view.ui.mixed_linkage_hint && !st.view.compose.shortfall_sats.is_empty());
    assert_eq!(verdict(&st), OFF, "more coins would pay");
    st.view.compose.rate_text = "2".into();
    write(&mut st, "");
    assert!(!verdict(&st).1);

    let (mut st, desk) = pay_from("http://127.0.0.1:1");
    st.store.as_mut().unwrap().utxos = wallet(ABANDON, &[90_000], &[], &[]).store.unwrap().utxos;
    write(&mut st, "hello");
    use_wallet(&mut st, &desk, found(&THREE[..2]));
    assert_eq!(verdict(&st), PAYS);
    toggle_notebook(&mut st);
    assert!(st.view.ui.mixed_linkage_hint);
    assert_eq!((verdict(&st), &*st.view.compose.cost_line), (REFUSED, ""), "the notebook's coin last: no line says why");
    write(&mut st, "");
    assert!(st.view.compose.cost_line.ends_with("sats fee minimum"), "{}", st.view.compose.cost_line);
    assert_eq!(verdict(&st), REFUSED, "an estimate in the line does not change that");
    write(&mut st, "hello");
    toggle(&mut st, &desk, 2);
    assert_eq!((verdict(&st), &*st.view.compose.cost_line), (REFUSED, crate::copy::EXTERNAL_COINS_ONLY), "an external one last");
    toggle_notebook(&mut st);
    assert_eq!(verdict(&st), PAYS);
}

/// A watch-only wallet with a notebook coin and a change coin, nothing chosen,
/// and two external wallets, each with a coin (1 and 7) at hand.
fn watching() -> (State, String, String) {
    let (mut st, a) = pay_from("http://127.0.0.1:1");
    let own = wallet(ABANDON, &[90_000], &[], &[40_000]);
    st.store.as_mut().unwrap().utxos = own.store.unwrap().utxos;
    st.change_coins = own.change_coins;
    st.funding_wallets.push(payer_wallet());
    let b = payer_wallet().id;
    st.payfrom_wallet_coins.insert(a.clone(), found(&THREE[..1]).utxos);
    st.payfrom_wallet_coins.insert(b.clone(), found(&[(7, 90_000)]).utxos);
    st.coins_overridden = true;
    write(&mut st, "hello");
    assert_eq!(verdict(&st), OFF, "nothing chosen");
    (st, a, b)
}

fn toggle_change(st: &mut State) {
    let coin = format!("{}:{}", st.change_coins[0].txid, st.change_coins[0].vout);
    st.dispatch_pay_from(PayFromAction::ToggleCoin("notebook".into(), coin));
}

/// The refusal goes by what is chosen, not by the external wallet that is active.
#[test]
fn a_mix_is_refused_whichever_external_wallet_is_active() {
    // The coin of the other external wallet goes again, and that one stays active.
    for early in [false, true] {
        let (mut st, a, b) = watching();
        toggle(&mut st, &b, 7);
        assert_eq!(verdict(&st), PAYS);
        if early {
            toggle_notebook(&mut st);
            toggle(&mut st, &a, 1);
        } else {
            toggle(&mut st, &a, 1);
            toggle_notebook(&mut st);
        }
        assert_eq!(verdict(&st), REFUSED);
        toggle(&mut st, &a, 1);
        assert_eq!(st.active_funding_id.as_ref(), Some(&a));
        assert!(st.external_pick().is_err() && !st.two_external_wallets());
        assert_eq!(verdict(&st), REFUSED, "early={early}");
        toggle_notebook(&mut st);
        assert_eq!(verdict(&st), PAYS, "early={early}");
    }
    // It is removed instead.
    let (mut st, a, b) = watching();
    toggle(&mut st, &a, 1);
    toggle_notebook(&mut st);
    toggle(&mut st, &b, 7);
    assert_eq!((verdict(&st), st.active_funding_id.as_ref()), (REFUSED, Some(&b)));
    st.dispatch_funding_wallets(FundingWalletsAction::RemoveFundingWallet(b));
    assert!(sources(&st).contains(&"notebook") && sources(&st).contains(&format!("wallet:{a}").as_str()));
    assert_eq!(verdict(&st), REFUSED, "removed");
    st.view.ui.screen = Route::PayFrom;
    toggle_notebook(&mut st);
    assert_eq!(verdict(&st), PAYS);
}

/// Only the mixed builder spends a change coin, and that needs the keys.
#[test]
fn a_change_coin_is_refused_only_without_keys() {
    let (mut st, a, _) = watching();
    toggle_change(&mut st);
    assert_eq!((sources(&st), verdict(&st)), (vec!["change"], REFUSED));
    toggle_notebook(&mut st);
    assert_eq!(verdict(&st), REFUSED, "with a notebook coin");
    toggle_change(&mut st);
    assert_eq!((sources(&st), verdict(&st)), (vec!["notebook"], PAYS));
    toggle_change(&mut st);
    assert_eq!(verdict(&st), REFUSED);
    toggle_notebook(&mut st);
    toggle(&mut st, &a, 1);
    assert_eq!(verdict(&st), REFUSED, "with an external coin");
    toggle(&mut st, &a, 1);
    toggle_change(&mut st);
    assert_eq!(verdict(&st), OFF, "nothing chosen");

    let mut st = wallet(ABANDON, &[90_000], &[], &[40_000]);
    st.view.ui.screen = Route::PayFrom;
    st.view.compose.rate_text = "2".into();
    st.coins_overridden = true;
    write(&mut st, "hello");
    toggle_change(&mut st);
    assert_eq!((sources(&st), verdict(&st)), (vec!["change"], PAYS));
}

/// A chosen coin that no longer exists is no part of a mix.
#[test]
fn coins_that_are_gone_are_not_refused_without_keys() {
    let (mut st, a, _) = watching();
    toggle(&mut st, &a, 1);
    toggle_notebook(&mut st);
    assert_eq!(verdict(&st), REFUSED);
    st.funding_coins.clear();
    st.payfrom_wallet_coins.clear();
    st.refresh_compose();
    assert!(!verdict(&st).1, "the external one is gone");
    st.store.as_mut().unwrap().utxos.clear();
    st.refresh_compose();
    assert_eq!(verdict(&st), OFF, "both are gone");

    let (mut st, ..) = watching();
    toggle_change(&mut st);
    st.change_coins.clear();
    st.refresh_compose();
    assert_eq!(verdict(&st), OFF, "the change coin is gone");
}

/// What more coins solve, what is not known, and what has a line of its own.
#[test]
fn a_shortfall_or_no_choice_is_not_a_refusal_of_the_coins() {
    let (mut st, desk) = drafting(ABANDON);
    assert_eq!(verdict(&st), PAYS, "the notebook pays");
    pay_outside(&mut st, &desk, &[(1, 400)]);
    assert!(st.view.compose.cost_line.contains("sats short"), "{}", st.view.compose.cost_line);
    assert_eq!(verdict(&st), OFF);
    // A layer or the change place is refused at Sign and does not switch
    // `spend_enough` off, so while it is off the reason is the shortfall.
    st.view.compose.compose_private = true;
    lock_with(&mut st, PASS);
    st.dispatch_change(crate::ChangeAction::ChangePick("notebook".into()));
    assert!(st.has_layers() && st.view.compose.cost_line.contains("sats short"));
    assert_eq!(verdict(&st), OFF);
    pay_outside(&mut st, &desk, &THREE[..1]);
    assert_eq!(st.external_problem().as_deref(), Some(crate::copy::LAYERS_NEED_NOTEBOOK));
    assert_eq!(verdict(&st), PAYS);
    st.dispatch_compose(ComposeAction::SetPassphraseEnabled(false));
    assert_eq!(st.external_problem().as_deref(), Some(crate::copy::EXTERNAL_CHANGE));
    assert_eq!(verdict(&st), PAYS);

    let (mut st, desk) = drafting(ABANDON);
    pay_outside(&mut st, &desk, &THREE[..1]);
    write(&mut st, "");
    assert_eq!(verdict(&st), OFF, "no note yet");
    write(&mut st, &"x".repeat(120_000));
    assert_eq!(verdict(&st), OFF, "too large");
    write(&mut st, "hello");
    st.dispatch_change(crate::ChangeAction::ChangePick("custom".into()));
    st.view.ui.change_address = "bcrt1nonsense".into();
    st.refresh_compose();
    assert_eq!(verdict(&st), PAYS, "the typed address has its own line, and Sign refuses it");
    st.view.ui.change_address = String::new();
    toggle(&mut st, &desk, 1);
    assert_eq!((verdict(&st), &*st.view.compose.cost_line), (OFF, crate::copy::NO_COINS_SELECTED));
    toggle(&mut st, &desk, 1);
    assert_eq!(verdict(&st), PAYS);
    use_wallet(&mut st, &desk, found(&[(4, 80_000)]));
    assert_eq!((verdict(&st), &*st.view.compose.cost_line), (OFF, crate::copy::CHOSEN_COINS_GONE));
}
