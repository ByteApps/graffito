//! Contract tests for the read-path additions (2026-12-13): structured note
//! rows and detail, activity amounts, the sender filter, the publish signal,
//! the QR zoom and the public-keys row state. Each test builds a stub `State`
//! with a real (in-memory key) notebook and a hand-made store; nothing
//! touches the network or the real keychain.

use super::*;
use crate::{ActivityKind, NoteStatus as Status, QrZoomTarget, Route, TestHost};
use app_core::notes_core::Network;
use app_core::store::{LedgerUtxo, NoteRecord, NoteStatus, OutPointRef, TxInput, TxRecord};
use crate::app::util::counters;
use crate::fixture;
use std::collections::HashMap;
use std::sync::Arc;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const ALICE: &str = "bcrt1p-alice-sender-address-fixture";
const BOB: &str = "bcrt1p-bob-sender-address-fixture";
const CAROL: &str = "bcrt1p-carol-sender-address-fixture";

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

fn notebook() -> (State, Arc<TestHost>) {
    let host = Arc::new(TestHost::new());
    let mut st =
        State::stub(host.clone(), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!(
        "graffito-readpath-tests-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir;
    st.activate(ABANDON, false).expect("activate in-memory");
    // A multi-notebook seed lists no notebook until one is created.
    let (account, index) = (st.account, st.nb_index);
    st.notebooks.as_mut().expect("index").ensure(account, index);
    (st, host)
}

fn rec(id: &str, status: NoteStatus, received: bool, sender: Option<&str>, text: Option<&str>) -> NoteRecord {
    NoteRecord {
        note_id: id.into(),
        status,
        text: text.map(String::from),
        private: false,
        directed: received,
        received,
        sender: sender.map(String::from),
        recipient: None,
        recipients: vec![],
        txids: vec![id.into()],
        height: if status == NoteStatus::Confirmed { Some(214_000) } else { None },
        blocktime: if status == NoteStatus::Confirmed { Some(1_765_000_000) } else { None },
        created_at: None,
        spent: vec![],
        raw_hex: None,
        fee: None,
        vsize: None,
        change_to: None,
        gift_amount: None,
        funded_by: None,
        dropped: false,
        pq_flags: 0,
        locked: None,
        locked_multi: None,
    }
}

fn push(st: &mut State, n: NoteRecord) {
    st.store.as_mut().unwrap().notes.push(n);
}

fn spent_op() -> OutPointRef {
    OutPointRef { txid: "ab".repeat(32), vout: 0 }
}

/// The ledger coin `spent_op` refers to (what a bump rebuilds its inputs from).
fn add_ledger(st: &mut State) {
    st.store.as_mut().unwrap().utxos.push(LedgerUtxo {
        txid: "ab".repeat(32),
        vout: 0,
        value: 200_000,
        height: Some(1),
        pending_spend: true,
    });
}

fn host_saves(_host: &TestHost) -> usize {
    counters::saves()
}

fn row<'a>(st: &'a State, id: &str) -> &'a crate::NoteItem {
    st.view.ui.notes.iter().find(|n| n.id == id).unwrap_or_else(|| panic!("row {id}"))
}

// ---- note rows ------------------------------------------------------------

#[test]
fn note_status_maps_the_record_and_a_received_unconfirmed_note_is_never_confirmed() {
    let (mut st, _) = notebook();
    push(&mut st, rec("a-own-pending", NoteStatus::Pending, false, None, Some("p")));
    push(&mut st, rec("b-recv-pending", NoteStatus::Pending, true, Some(ALICE), Some("r")));
    push(&mut st, rec("c-confirmed", NoteStatus::Confirmed, true, Some(ALICE), Some("c")));
    push(&mut st, rec("d-orphaned", NoteStatus::Orphaned, false, None, Some("o")));
    let mut dropped = rec("e-dropped", NoteStatus::Pending, false, None, Some("d"));
    dropped.dropped = true;
    push(&mut st, dropped);
    st.update_home();
    assert_eq!(row(&st, "a-own-pending").status, Status::Pending);
    assert_eq!(row(&st, "b-recv-pending").status, Status::Pending, "received + unconfirmed");
    assert_eq!(row(&st, "b-recv-pending").height, 0);
    assert_eq!(row(&st, "c-confirmed").status, Status::Confirmed);
    assert_eq!(row(&st, "d-orphaned").status, Status::Orphaned);
    assert_eq!(row(&st, "e-dropped").status, Status::Dropped);
}

#[test]
fn note_rows_carry_sender_time_height_and_flags_from_the_record() {
    let (mut st, _) = notebook();
    st.contacts.push(app_core::store::Contact {
        address: ALICE.into(),
        name: "Alice".into(),
        network: "regtest".into(),
        updated_at: 0,
        synced: false,
        mlkem_ek: None,
    });
    let mut recv = rec("r1", NoteStatus::Confirmed, true, Some(ALICE), Some("  hello there \n"));
    recv.private = true;
    push(&mut st, recv);
    let mut own = rec("o1", NoteStatus::Pending, false, None, Some("mine"));
    own.created_at = Some(1_765_555_555);
    push(&mut st, own);
    push(&mut st, rec("r2", NoteStatus::Pending, true, Some(BOB), Some("fresh")));
    let mut locked = rec("l1", NoteStatus::Confirmed, true, Some(BOB), None);
    locked.locked = Some(app_core::notes_core::pq::LockedBody {
        pq_flags: 1,
        body: vec![1, 2, 3],
        sender_x: [1; 32],
        recipient_x: [2; 32],
        outpoint: [3; 36],
    });
    push(&mut st, locked);
    st.update_home();
    let own_addr = st.ident.as_ref().unwrap().address.clone();

    let r = row(&st, "r1");
    assert_eq!((r.sender_label.as_str(), r.sender_address.as_str()), ("Alice", ALICE));
    assert_eq!((r.is_own, r.is_private_note, r.is_directed, r.is_locked_note), (false, true, true, false));
    assert_eq!((r.time_unix, r.height), (1_765_000_000, 214_000), "confirmed: block time and height");
    assert_eq!(r.body_preview, "hello there", "the text without the meta line, trimmed");

    let o = row(&st, "o1");
    assert_eq!((o.sender_label.as_str(), o.sender_address.as_str()), ("", own_addr.as_str()));
    assert!(o.is_own);
    assert_eq!(o.time_unix, 1_765_555_555, "own unconfirmed: compose time");

    let f = row(&st, "r2");
    assert_eq!(f.time_unix, 0, "received unconfirmed: no time is stored");
    assert_eq!(f.sender_label, "", "not a saved contact");

    let l = row(&st, "l1");
    assert!(l.is_locked_note && l.locked);
    assert_eq!(l.body_preview, "", "locked: no body");
}

// ---- note detail ------------------------------------------------------------

#[test]
fn note_view_splits_body_parties_and_actions_from_the_detail_string() {
    let (mut st, _) = notebook();
    let own_addr = st.ident.as_ref().unwrap().address.clone();
    let mut own = rec("own-pending", NoteStatus::Pending, false, None, Some("two to go"));
    own.directed = true;
    own.recipients = vec![ALICE.into(), BOB.into()];
    own.raw_hex = Some("0200".into());
    own.fee = Some(300);
    own.vsize = Some(150);
    own.created_at = Some(1_765_500_000);
    own.spent = vec![spent_op()];
    push(&mut st, own);
    add_ledger(&mut st);
    push(&mut st, rec("recv-pending", NoteStatus::Pending, true, Some(ALICE), Some("hi")));
    st.on_open_note("own-pending".into());
    let v = &st.view.note;
    assert_eq!(v.note_body, "two to go");
    assert!(v.note_detail.starts_with("two to go\n\nid: "), "combined string unchanged: {}", v.note_detail);
    assert_eq!(v.note_status, Status::Pending);
    assert!(v.note_is_own && v.note_is_directed && !v.note_is_locked);
    assert_eq!(v.note_sender.address, own_addr);
    assert_eq!(v.note_recipients.iter().map(|p| p.address.as_str()).collect::<Vec<_>>(), [ALICE, BOB]);
    assert_eq!(v.note_time_unix, 1_765_500_000);
    assert!(!v.note_bumpable, "a multi-recipient note cannot be fee-bumped (bump_fee_build refuses it)");
    assert!(v.note_can_resend, "but its stored tx can be sent again");
    assert_eq!(v.note_txid, "own-pending");

    st.on_open_note("recv-pending".into());
    let v = &st.view.note;
    assert_eq!(v.note_status, Status::Pending);
    assert!(!v.note_is_own);
    assert_eq!(v.note_sender.address, ALICE);
    assert!(!v.note_bumpable, "a received note is never bumpable");
    assert!(!v.note_can_resend);
}

#[test]
fn note_bumpable_needs_an_own_pending_note_with_a_stored_tx_and_a_known_fee() {
    let (mut st, _) = notebook();
    let mut no_fee = rec("no-fee", NoteStatus::Pending, false, None, Some("a"));
    no_fee.raw_hex = Some("0200".into());
    push(&mut st, no_fee);
    let mut no_raw = rec("no-raw", NoteStatus::Pending, false, None, Some("b"));
    no_raw.fee = Some(100);
    no_raw.vsize = Some(100);
    push(&mut st, no_raw);
    let mut done = rec("done", NoteStatus::Confirmed, false, None, Some("c"));
    done.raw_hex = Some("0200".into());
    done.fee = Some(100);
    done.vsize = Some(100);
    push(&mut st, done);
    let mut orphan = rec("orphan", NoteStatus::Orphaned, false, None, Some("d"));
    orphan.raw_hex = Some("0200".into());
    orphan.fee = Some(100);
    orphan.vsize = Some(100);
    push(&mut st, orphan);
    for (id, bump, resend) in
        [("no-fee", false, true), ("no-raw", false, false), ("done", false, false), ("orphan", false, false)]
    {
        st.on_open_note(id.into());
        assert_eq!((st.view.note.note_bumpable, st.view.note.note_can_resend), (bump, resend), "{id}");
    }
}

// ---- activity ---------------------------------------------------------------

fn tx(kind: &str, dest: &str, value: u64, fee: u64) -> TxRecord {
    TxRecord {
        kind: kind.into(),
        txids: vec![format!("{kind}-tx")],
        status: NoteStatus::Pending,
        value,
        fee,
        vsize: 150,
        created_at: Some(1_765_400_000),
        raw_hex: Some("0200".into()),
        dest: dest.into(),
        inputs: vec![TxInput { txid: "aa".into(), vout: 0, value: value + fee }],
        dest_spk_hex: String::new(),
        input_accounts: vec![],
        input_indexes: vec![],
        mixed_inputs: false,
        dropped: false,
    }
}

#[test]
fn activity_amounts_are_signed_from_the_wallet_and_zero_when_unknown() {
    let (mut st, _) = notebook();
    let mut public = rec("n-public", NoteStatus::Pending, false, None, Some("p"));
    public.fee = Some(300);
    let mut sent = rec("n-sent", NoteStatus::Confirmed, false, None, Some("s"));
    sent.directed = true;
    sent.recipient = Some(ALICE.into());
    sent.fee = Some(400);
    sent.gift_amount = Some(330);
    let mut recovered = rec("n-recovered", NoteStatus::Confirmed, false, None, Some("x"));
    recovered.directed = true; // chain-recovered: no fee, no gift
    let mut custom_change = rec("n-change", NoteStatus::Pending, false, None, Some("y"));
    custom_change.fee = Some(250);
    custom_change.change_to = Some(BOB.into());
    let mut recv = rec("n-recv", NoteStatus::Confirmed, true, Some(ALICE), Some("z"));
    recv.fee = Some(111); // never meaningful for a received note
    for n in [public, sent, recovered, custom_change, recv] {
        push(&mut st, n);
    }
    let store = st.store.as_mut().unwrap();
    store.txs.push(tx("sweep", "bcrt1p-elsewhere", 50_000, 200));
    store.txs.push(tx("consolidate", "self", 80_000, 150));
    st.update_activity();
    let by = |r: &str| st.view.ui.activity.iter().find(|a| a.ref_id == r).unwrap_or_else(|| panic!("{r}"));
    let check = |r: &str, amount: i64, fee: i64, kind: ActivityKind| {
        let a = by(r);
        assert_eq!((a.amount_sats, a.fee_sats, a.activity_kind), (amount, fee, kind), "{r}");
    };
    check("n-public", -300, 300, ActivityKind::NotePublished);
    check("n-sent", -730, 400, ActivityKind::NoteSent);
    check("n-recovered", 0, 0, ActivityKind::NoteSent);
    check("n-change", 0, 250, ActivityKind::NotePublished);
    check("n-recv", 0, 111, ActivityKind::NoteReceived);
    check("sweep-tx", -50_200, 200, ActivityKind::Sweep);
    check("consolidate-tx", -150, 150, ActivityKind::Consolidate);
    assert_eq!(by("n-public").status_kind, Status::Pending);
    assert_eq!(by("n-sent").status_kind, Status::Confirmed);
    assert_eq!(by("n-sent").time_unix, 1_765_000_000, "block time");
    assert_eq!(by("sweep-tx").time_unix, 1_765_400_000);
    assert_eq!(by("sweep-tx").notebook_label, by("sweep-tx").notebook);
    assert!(st.view.ui.activity.iter().all(|a| a.amount_sats <= 0), "nothing here ever reports a gain");
}

// ---- sender filter ----------------------------------------------------------

fn three_senders() -> (State, Arc<TestHost>) {
    let (mut st, host) = notebook();
    push(&mut st, rec("a1", NoteStatus::Confirmed, true, Some(ALICE), Some("from alice")));
    push(&mut st, rec("b1", NoteStatus::Confirmed, true, Some(BOB), Some("from bob")));
    push(&mut st, rec("c1", NoteStatus::Confirmed, true, Some(CAROL), Some("from carol")));
    st.update_home();
    (st, host)
}

fn excluded(st: &State) -> Vec<String> {
    let mut v = st.store.as_ref().unwrap().excluded_senders.clone();
    v.sort();
    v
}

#[test]
fn show_only_senders_hides_the_rest_with_one_save_and_one_view_update() {
    let (mut st, host) = three_senders();
    let (saves, repaints) = (counters::saves(), counters::home_updates());
    st.on_show_only_senders(vec![ALICE.into()]);
    assert_eq!(counters::saves() - saves, 1, "exactly one store save (counted in save_store_file)");
    assert_eq!(counters::home_updates() - repaints, 1, "exactly one home repaint");
    let _ = &host;
    assert_eq!(excluded(&st), vec![BOB.to_string(), CAROL.to_string()]);
    assert!(st.view.home.filter_only_mode);
    assert_eq!(st.view.home.notes_total, 1);
    assert_eq!(st.view.ui.notes.len(), 1);
    assert_eq!(st.view.ui.notes[0].sender_address, ALICE);
    assert_eq!(st.view.home.hidden_senders_label, "2 senders hidden");
    let shown: Vec<_> = st.view.ui.senders.iter().filter(|s| !s.excluded).map(|s| s.key.clone()).collect();
    assert_eq!(shown, vec![ALICE.to_string()]);
}

#[test]
fn a_new_sender_stays_hidden_while_the_only_filter_is_on() {
    let (mut st, host) = three_senders();
    st.on_show_only_senders(vec![ALICE.into()]);
    let dave = "bcrt1p-dave-new-sender-fixture";
    push(&mut st, rec("d1", NoteStatus::Confirmed, true, Some(dave), Some("late arrival")));
    st.update_home();
    assert!(excluded(&st).contains(&dave.to_string()), "the new sender joined the exclusion list");
    assert_eq!(st.view.ui.notes.len(), 1, "only Alice's note is listed");
    assert!(st.view.home.filter_only_mode);
    // A manual toggle ENDS only-mode; the exclusion list stays as it is.
    st.on_toggle_sender(dave.into(), false);
    assert!(!st.view.home.filter_only_mode);
    assert_eq!(st.view.ui.notes.len(), 2, "Alice and the sender just shown");
    assert_eq!(excluded(&st), vec![BOB.to_string(), CAROL.to_string()]);
    let fay = "bcrt1p-fay-after-toggle-fixture";
    push(&mut st, rec("f1", NoteStatus::Confirmed, true, Some(fay), Some("shows again")));
    st.update_home();
    assert!(st.view.ui.notes.iter().any(|n| n.id == "f1"), "after the mode ended new senders show");
    st.on_show_only_senders(vec![ALICE.into()]);
    // Outside only-mode a new sender shows up by default (the old rule).
    st.on_show_only_senders(vec![]);
    assert!(!st.view.home.filter_only_mode);
    assert!(excluded(&st).is_empty());
    let erin = "bcrt1p-erin-new-sender-fixture";
    push(&mut st, rec("e1", NoteStatus::Confirmed, true, Some(erin), Some("visible")));
    let before = host_saves(&host);
    st.update_home();
    assert_eq!(host_saves(&host), before, "no save without a change");
    assert!(st.view.ui.notes.iter().any(|n| n.id == "e1"));
}

#[test]
fn toggle_sender_still_works_and_does_not_turn_only_mode_on() {
    let (mut st, _) = three_senders();
    st.on_toggle_sender(BOB.into(), true);
    assert_eq!(excluded(&st), vec![BOB.to_string()]);
    assert!(!st.view.home.filter_only_mode);
    assert_eq!(st.view.ui.notes.len(), 2);
    st.on_toggle_sender(BOB.into(), false);
    assert!(excluded(&st).is_empty());
}

// ---- publish signal ---------------------------------------------------------

#[test]
fn published_seq_increments_once_per_accepted_publish_and_not_on_failure() {
    let (mut st, _) = notebook();
    let result = |ok: bool| NotebookComposeResult {
        note_id: "n".into(),
        fee: 1,
        vsize: 1,
        to: None,
        private: false,
        pq_flags: 0,
        result: if ok { Ok("ab".repeat(32)) } else { Err("rejected".into()) },
    };
    assert_eq!(st.view.home.published_seq, 0);
    st.apply_notebook_compose_result(result(true));
    assert_eq!(st.view.home.published_seq, 1);
    st.apply_notebook_compose_result(result(false));
    assert_eq!(st.view.home.published_seq, 1, "a failed broadcast is not a publish");
    st.update_home();
    assert_eq!(st.view.home.published_seq, 1, "repainting never counts");
    st.apply_notebook_compose_result(result(true));
    assert_eq!(st.view.home.published_seq, 2);
}

// ---- QR zoom and public-keys rows -------------------------------------------

#[test]
fn open_qr_zoom_names_the_receive_address_or_the_public_key_row() {
    let (mut st, _) = notebook();
    st.update_home();
    st.view.ui.screen = Route::Home;
    st.on_open_qr_zoom(QrZoomTarget::ReceiveAddress);
    assert!(st.view.ui.qr_zoom_open);
    assert_eq!(st.view.ui.qr_zoom_title, "Receive address");
    assert_eq!(st.view.ui.qr_zoom_value, st.view.ui.address);
    assert!(!st.view.ui.qr_zoom_qr.is_empty());

    st.view.ui.qr_zoom_open = false;
    st.view.public_keys.reveal_public_rows = vec![crate::RevealRow {
        label: "Account xpub".into(),
        value: "tpubFixture".into(),
        qr: crate::qr::qr_matrix("tpubFixture"),
        expanded: false,
    }];
    st.view.ui.screen = Route::PublicKeys;
    st.on_open_qr_zoom(QrZoomTarget::PublicKeyRow(5));
    assert!(!st.view.ui.qr_zoom_open, "an unknown row opens nothing");
    st.on_open_qr_zoom(QrZoomTarget::PublicKeyRow(0));
    assert!(st.view.ui.qr_zoom_open);
    assert_eq!((st.view.ui.qr_zoom_title.as_str(), st.view.ui.qr_zoom_value.as_str()), ("Account xpub", "tpubFixture"));
}

#[test]
fn public_key_row_expanded_state_is_written_by_index() {
    let (mut st, _) = notebook();
    let r = |l: &str| crate::RevealRow { label: l.into(), value: l.into(), qr: Default::default(), expanded: false };
    st.view.public_keys.reveal_public_rows = vec![r("a"), r("b")];
    st.on_set_public_key_row_expanded(1, true);
    st.on_set_public_key_row_expanded(7, true);
    st.on_set_public_key_row_expanded(-1, true);
    let rows = &st.view.public_keys.reveal_public_rows;
    assert_eq!((rows[0].expanded, rows[1].expanded), (false, true));
    st.on_set_public_key_row_expanded(1, false);
    assert!(!st.view.public_keys.reveal_public_rows[1].expanded);
}

// ---- review round: only-mode rules ---------------------------------------------

fn only_entries(st: &State) -> Vec<(String, Vec<String>)> {
    st.only_senders.iter().map(|(k, v)| (k.clone(), v.clone())).collect()
}

#[test]
fn only_mode_never_hides_the_notebooks_own_notes() {
    let (mut st, _) = three_senders();
    let own = st.store.as_ref().unwrap().address.clone();
    push(&mut st, rec("mine-1", NoteStatus::Confirmed, false, None, Some("my own note")));
    st.update_home();
    st.on_show_only_senders(vec![ALICE.into()]);
    assert!(!excluded(&st).contains(&own));
    assert!(st.view.ui.notes.iter().any(|n| n.id == "mine-1"), "own notes stay listed");
    // A publish after the filter was set appears too (compose records an own pending note).
    let mut fresh = rec("mine-2", NoteStatus::Pending, false, None, Some("just published"));
    fresh.created_at = Some(1_765_500_000);
    push(&mut st, fresh);
    st.update_home_notes();
    assert!(st.view.ui.notes.iter().any(|n| n.id == "mine-2"));
    // Even a persisted exclusion of the own key is lifted in only-mode.
    st.store.as_mut().unwrap().set_excluded(&own, true);
    st.update_home_notes();
    assert!(!excluded(&st).contains(&own));
    assert!(st.view.ui.notes.iter().any(|n| n.id == "mine-2"));
}

#[test]
fn a_notebook_without_own_notes_never_gets_its_own_key_excluded() {
    let (mut st, _) = three_senders();
    let own = st.store.as_ref().unwrap().address.clone();
    assert!(st.store.as_ref().unwrap().notes.iter().all(|n| n.received));
    st.on_show_only_senders(vec![BOB.into()]);
    assert!(!excluded(&st).contains(&own));
    assert_eq!(excluded(&st), vec![ALICE.to_string(), CAROL.to_string()]);
    assert_eq!(st.only_senders[&own], vec![BOB.to_string(), own.clone()], "the own key is implicitly allowed");
}

#[test]
fn sibling_self_keys_are_ordinary_senders_in_only_mode() {
    let (mut st, _) = three_senders();
    let sibling = "bcrt1p-my-other-notebook-fixture";
    st.nb_addrs.push((1, sibling.into(), "fp8fp8fp".into()));
    push(&mut st, rec("sib", NoteStatus::Confirmed, true, Some(sibling), Some("from my other notebook")));
    st.on_show_only_senders(vec![ALICE.into()]);
    assert!(excluded(&st).contains(&sibling.to_string()), "documented: a sibling notebook is hidden like any other sender");
}

#[test]
fn only_mode_is_enforced_on_a_streaming_scan_page_too() {
    let (mut st, host) = three_senders();
    st.on_show_only_senders(vec![ALICE.into()]);
    let dave = "bcrt1p-dave-mid-scan-fixture";
    // What apply_refresh_page does after applying a page: only the notes list repaints.
    push(&mut st, rec("page-1", NoteStatus::Confirmed, true, Some(dave), Some("arrived mid-scan")));
    let saves = counters::saves();
    st.update_home_notes();
    assert!(!st.view.ui.notes.iter().any(|n| n.id == "page-1"), "the new sender never appears");
    assert_eq!(counters::saves() - saves, 1, "the exclusion was persisted once");
    assert!(excluded(&st).contains(&dave.to_string()));
    let _ = host;
}

#[test]
fn show_all_ends_the_mode_and_a_toggle_ends_it_too_and_no_entry_is_ever_empty() {
    let (mut st, _) = three_senders();
    let own = st.store.as_ref().unwrap().address.clone();
    st.on_show_only_senders(vec![ALICE.into()]);
    assert!(st.view.home.filter_only_mode);
    st.on_show_only_senders(vec![]);
    assert!(!st.view.home.filter_only_mode && excluded(&st).is_empty(), "empty list = show everyone");
    assert_eq!(st.view.ui.notes.len(), 3);
    st.on_show_only_senders(vec![ALICE.into()]);
    st.on_toggle_sender(CAROL.into(), false);
    assert!(!st.view.home.filter_only_mode && st.only_senders.is_empty());
    assert_eq!(excluded(&st), vec![BOB.to_string()], "the exclusion list stays as it was");
    // Only the own key requested: still a non-empty allow list, never "mode on, nothing allowed".
    st.on_show_only_senders(vec![own.clone()]);
    assert!(only_entries(&st).iter().all(|(_, v)| !v.is_empty()));
    assert_eq!(st.view.ui.notes.len(), 0, "no own notes yet, and the others are hidden");
    st.on_show_only_senders(vec![]);
    assert!(only_entries(&st).is_empty());
}

#[test]
fn only_mode_entries_die_with_a_reset_an_archive_and_a_gone_notebook() {
    let (mut st, _) = three_senders();
    let own = st.store.as_ref().unwrap().address.clone();
    st.on_show_only_senders(vec![ALICE.into()]);
    // Archiving the notebook drops its entry.
    st.nb_addrs.push((0, own.clone(), "fp8fp8fp".into()));
    st.on_nb_archive(0, true);
    assert!(st.only_senders.is_empty(), "archived notebook");
    // An entry for a notebook that is no longer listed is dropped on activate().
    st.only_senders.insert("bcrt1p-removed-notebook".into(), vec![ALICE.into()]);
    let material = ABANDON.to_string();
    st.activate(&material, false).unwrap();
    assert!(!st.only_senders.contains_key("bcrt1p-removed-notebook"));
    // Reset clears everything.
    st.only_senders.insert(own, vec![ALICE.into()]);
    st.unaccepted.insert("x".into());
    st.on_open_reset_confirm();
    st.on_reset_identity();
    assert!(st.only_senders.is_empty() && st.unaccepted.is_empty());
}

// ---- review round: bump / resend predicates -------------------------------------

fn bump_note(id: &str) -> NoteRecord {
    let mut n = rec(id, NoteStatus::Pending, false, None, Some("bump me"));
    n.raw_hex = Some("0200".into());
    n.fee = Some(300);
    n.vsize = Some(150);
    n.spent = vec![spent_op()];
    n.created_at = Some(1_765_500_000);
    n
}

#[test]
fn note_bumpable_equals_what_bump_fee_build_accepts() {
    let (mut st, _) = notebook();
    add_ledger(&mut st);
    let mut cases: Vec<(&str, NoteRecord, bool)> = Vec::new();
    cases.push(("ok", bump_note("c-ok"), true));
    let mut two = bump_note("c-two");
    two.directed = true;
    two.recipients = vec![ALICE.into(), BOB.into()];
    cases.push(("two recipients", two, false));
    let mut pq = bump_note("c-pq");
    pq.pq_flags = 1;
    cases.push(("pq", pq, false));
    let mut notext = bump_note("c-notext");
    notext.text = None;
    cases.push(("no text", notext, false));
    let mut spending = bump_note("c-spending");
    spending.spent = vec![];
    spending.funded_by = Some("spending".into());
    cases.push(("spending-funded", spending, false));
    let mut mixed = bump_note("c-mixed");
    mixed.funded_by = Some("mixed".into());
    cases.push(("mixed", mixed, false));
    let mut ext = bump_note("c-ext");
    ext.funded_by = Some("wallet:Signer".into());
    cases.push(("external wallet", ext, false));
    let mut missing = bump_note("c-missing");
    missing.spent = vec![OutPointRef { txid: "cd".repeat(32), vout: 1 }];
    cases.push(("input not in ledger", missing, false));
    let mut nofee = bump_note("c-nofee");
    nofee.fee = None;
    cases.push(("no fee", nofee, false));
    let mut recv = bump_note("c-recv");
    recv.received = true;
    cases.push(("received", recv, false));
    let mut done = bump_note("c-done");
    done.status = NoteStatus::Confirmed;
    cases.push(("confirmed", done, false));
    let identity = st.ident.as_ref().unwrap().full().unwrap().clone_fields();
    for (name, n, want) in cases {
        let id = n.note_id.clone();
        push(&mut st, n);
        st.on_open_note(id.clone());
        let built = app_core::compose::bump_fee_build(st.store.as_ref().unwrap(), &identity, Network::Regtest, &id, 5.0, None);
        assert_eq!(built.is_ok(), want, "{name}: the builder");
        assert_eq!(st.view.note.note_bumpable, want, "{name}: the view equals the builder");
        // And the Speed-up handler refuses before opening its dialog.
        st.view.ui.show_bump_dialog = false;
        st.on_act_bump_open(id.clone(), true);
        assert_eq!(st.view.ui.show_bump_dialog, want, "{name}: the handler");
    }
}

fn watch() -> (State, Arc<TestHost>) {
    let host = Arc::new(TestHost::new());
    let mut st =
        State::stub(host.clone(), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!("graffito-readpath-watch-{}-{}", std::process::id(), DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)));
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir;
    st.activate(fixture::DESCRIPTOR, false).expect("watch identity");
    assert!(st.ident.as_ref().unwrap().is_watch());
    (st, host)
}

#[test]
fn watch_only_resend_and_bump_follow_the_node_not_the_stored_tx() {
    let (mut st, _) = watch();
    // A chain-recovered pending own note: no raw tx, no fee.
    let n = rec("w-recovered", NoteStatus::Pending, false, None, Some("seen on chain"));
    push(&mut st, n);
    st.on_open_note("w-recovered".into());
    assert!(!st.view.note.note_bumpable && !st.view.note.note_can_resend, "no node configured: nothing is accepted");
    st.node_urls.insert("regtest".into(), "http://127.0.0.1:1".into());
    st.on_open_note("w-recovered".into());
    assert!(st.view.note.note_bumpable, "watch_bump_open fetches the tx from the node");
    assert!(st.view.note.note_can_resend, "on_act_retry case (b) fetches the raw tx from the node");
    assert!(!st.view.note.note_pending, "note_pending (Slint) still means: pending AND a stored raw tx");
    // A received note is neither.
    push(&mut st, rec("w-recv", NoteStatus::Pending, true, Some(ALICE), Some("x")));
    st.on_open_note("w-recv".into());
    assert!(!st.view.note.note_bumpable && !st.view.note.note_can_resend);
}

#[test]
fn keyed_chain_recovered_note_can_be_sent_again_via_the_node_but_not_bumped() {
    let (mut st, _) = notebook();
    push(&mut st, rec("k-recovered", NoteStatus::Pending, false, None, Some("seen on chain")));
    st.on_open_note("k-recovered".into());
    assert!(!st.view.note.note_can_resend, "no raw tx and no node");
    st.node_urls.insert("regtest".into(), "http://127.0.0.1:1".into());
    st.on_open_note("k-recovered".into());
    assert!(st.view.note.note_can_resend, "case (b): fetched from the node");
    assert!(!st.view.note.note_bumpable, "a keyed bump needs the stored fee and inputs");
}

fn dropped_note(id: &str, received: bool, raw: bool) -> app_core::store::NoteRecord {
    let mut n = rec(id, NoteStatus::Pending, received, if received { Some(ALICE) } else { None }, Some("lost"));
    n.dropped = true;
    n.raw_hex = raw.then(|| "0200".to_string());
    n
}

#[test]
fn a_dropped_own_note_can_be_sent_again_only_from_its_stored_tx() {
    let (mut st, _) = notebook();
    push(&mut st, dropped_note("d-raw", false, true));
    push(&mut st, dropped_note("d-noraw", false, false));
    push(&mut st, dropped_note("d-recv", true, true));
    st.on_open_note("d-raw".into());
    assert_eq!(st.view.note.note_status, Status::Dropped);
    assert!(st.view.note.note_can_resend, "own Dropped with the cached raw tx");
    st.on_open_note("d-noraw".into());
    assert!(!st.view.note.note_can_resend, "no raw tx and no node");
    // A configured node does not help: it cannot return a tx it dropped.
    st.node_urls.insert("regtest".into(), "http://127.0.0.1:1".into());
    st.on_open_note("d-noraw".into());
    assert_eq!(st.view.note.note_status, Status::Dropped);
    assert!(!st.view.note.note_can_resend, "case (b) is not offered for a Dropped note");
    st.on_open_note("d-recv".into());
    assert!(!st.view.note.note_can_resend, "a received note is never resendable");
}

#[test]
fn an_accepted_resend_returns_a_dropped_note_to_pending_and_a_rejected_one_says_what_to_do() {
    let (mut st, _) = notebook();
    push(&mut st, dropped_note("d1", false, true));
    st.on_open_note("d1".into());
    assert_eq!(st.view.note.note_status, Status::Dropped);
    st.apply_act_retry_result(ActRetryResult { ref_id: "d1".into(), result: Err("bad-txns-inputs-missingorspent".into()) });
    assert!(st.store.as_ref().unwrap().notes.iter().any(|n| n.note_id == "d1" && n.dropped), "rejected: still Dropped");
    assert_eq!(
        st.view.ui.status.as_str(),
        "This note can't be sent again: its coins were spent. Write it again to publish it."
    );
    st.apply_act_retry_result(ActRetryResult { ref_id: "d1".into(), result: Ok("ab".repeat(32)) });
    assert!(!st.store.as_ref().unwrap().notes.iter().any(|n| n.note_id == "d1" && n.dropped));
    assert_eq!(st.view.note.note_status, Status::Pending, "the open note follows");
    assert!(st.view.note.note_can_resend);
}

// ---- review round: stale note, secrets, zoom ---------------------------------------

#[test]
fn the_open_note_follows_the_store_without_reopening() {
    let (mut st, _) = notebook();
    push(&mut st, bump_note("live"));
    add_ledger(&mut st);
    st.on_open_note("live".into());
    assert_eq!(st.view.note.note_status, Status::Pending);
    assert!(st.view.note.note_bumpable);
    {
        let n = st.store.as_mut().unwrap().notes.iter_mut().find(|n| n.note_id == "live").unwrap();
        n.status = NoteStatus::Confirmed;
        n.height = Some(214_600);
        n.blocktime = Some(1_765_600_123);
        n.raw_hex = None;
    }
    st.update_home();
    assert_eq!(st.view.ui.screen, Route::Note, "still on the note");
    assert_eq!(st.view.note.note_status, Status::Confirmed);
    assert_eq!((st.view.note.note_height, st.view.note.note_time_unix), (214_600, 1_765_600_123));
    assert!(!st.view.note.note_bumpable && !st.view.note.note_can_resend);
}

#[test]
fn leaving_the_note_screen_clears_its_text_and_passphrase_and_returning_reopens_it() {
    let (mut st, _) = notebook();
    push(&mut st, rec("secret-note", NoteStatus::Confirmed, true, Some(ALICE), Some("only for the open screen")));
    st.on_open_note("secret-note".into());
    st.settle_screens();
    st.view.note.note_unlock_passphrase = "hunter2".into();
    assert_eq!(st.view.note.note_body, "only for the open screen");
    assert!(st.view.note.note_detail.contains("only for the open screen"));
    // Leave (what a route change does), then settle as the driver does before a publish.
    st.view.ui.screen = Route::Compose;
    st.settle_screens();
    assert_eq!(st.view.note.note_body, "");
    assert_eq!(st.view.note.note_detail, "");
    assert!(st.view.note.note_unlock_passphrase.as_str().is_empty());
    // Back from a reply: nothing left, so the note is opened again by id.
    st.view.ui.screen = Route::Note;
    st.settle_screens();
    assert_eq!(st.view.note.note_body, "only for the open screen");
    assert!(st.view.note.note_detail.contains("only for the open screen"));
    // Reset clears it too.
    st.on_open_reset_confirm();
    st.on_reset_identity();
    assert_eq!(st.view.note.note_body, "");
}

#[test]
fn qr_zoom_is_route_scoped_and_closes_and_clears_on_any_route_change() {
    let (mut st, _) = notebook();
    st.update_home();
    st.view.public_keys.reveal_public_rows = vec![crate::RevealRow { label: "xpub".into(), value: "tpubX".into(), qr: crate::qr::qr_matrix("tpubX"), expanded: false }];
    st.view.ui.screen = Route::Settings;
    st.on_open_qr_zoom(QrZoomTarget::ReceiveAddress);
    assert!(!st.view.ui.qr_zoom_open, "no notebook is open on Settings");
    st.view.ui.screen = Route::Home;
    st.on_open_qr_zoom(QrZoomTarget::PublicKeyRow(0));
    assert!(!st.view.ui.qr_zoom_open, "public-key rows exist only on the public keys screen");
    st.settle_screens();
    st.on_open_qr_zoom(QrZoomTarget::ReceiveAddress);
    assert!(st.view.ui.qr_zoom_open);
    st.settle_screens();
    assert!(st.view.ui.qr_zoom_open, "same route: stays open");
    st.view.ui.screen = Route::Note;
    st.settle_screens();
    assert!(!st.view.ui.qr_zoom_open, "a route change closes it");
    assert!(st.view.ui.qr_zoom_title.is_empty() && st.view.ui.qr_zoom_value.is_empty() && st.view.ui.qr_zoom_qr.is_empty());
    // Closing it directly clears the fields too.
    st.view.ui.screen = Route::PublicKeys;
    st.settle_screens();
    st.on_open_qr_zoom(QrZoomTarget::PublicKeyRow(0));
    assert_eq!(st.view.ui.qr_zoom_value, "tpubX");
    st.view.ui.qr_zoom_open = false;
    st.settle_screens();
    assert!(st.view.ui.qr_zoom_value.is_empty());
}

// ---- review round: rows ---------------------------------------------------------------

#[test]
fn body_preview_is_one_line_capped_at_280_characters_and_the_title_keeps_the_text() {
    let (mut st, _) = notebook();
    let long = format!("first line\nsecond   line\r\n{}", "é".repeat(400));
    push(&mut st, rec("long", NoteStatus::Confirmed, true, Some(ALICE), Some(&long)));
    st.update_home();
    let r = row(&st, "long");
    assert!(r.body_preview.starts_with("first line second line é"), "{}", r.body_preview);
    assert!(!r.body_preview.contains('\n') && !r.body_preview.contains('\r'));
    assert_eq!(r.body_preview.chars().count(), 280);
    assert!(r.title.contains('\n') && r.title.chars().count() > 280, "Slint's title keeps the whole text");
    st.on_open_note("long".into());
    assert_eq!(st.view.note.note_body, long, "the open note carries the full text");
}

#[test]
fn sender_key_label_and_kind_come_from_the_record_and_the_sender_sheet_sources() {
    let (mut st, _) = notebook();
    st.contacts.push(app_core::store::Contact { address: ALICE.into(), name: "Alice".into(), network: "regtest".into(), updated_at: 0, synced: false, mlkem_ek: None });
    let sibling = "bcrt1p-my-other-notebook-fixture";
    st.nb_addrs.push((1, sibling.into(), "fp8fp8fp".into()));
    push(&mut st, rec("own", NoteStatus::Confirmed, false, None, Some("mine")));
    push(&mut st, rec("alice", NoteStatus::Confirmed, true, Some(ALICE), Some("a")));
    push(&mut st, rec("bob", NoteStatus::Confirmed, true, Some(BOB), Some("b")));
    push(&mut st, rec("sib", NoteStatus::Confirmed, true, Some(sibling), Some("s")));
    push(&mut st, rec("nobody", NoteStatus::Confirmed, true, None, Some("n")));
    st.update_home();
    let own_addr = st.ident.as_ref().unwrap().address.clone();
    use crate::SenderKind as K;
    let check = |id: &str, key: &str, kind: K, label: &str, addr: &str| {
        let r = row(&st, id);
        assert_eq!((r.sender_key.as_str(), r.sender_kind, r.sender_label.as_str(), r.sender_address.as_str()), (key, kind, label, addr), "{id}");
        // The key is exactly what the filter sheet lists.
        assert!(st.view.ui.senders.iter().any(|s| s.key == r.sender_key), "{id}: key {} is a sender-sheet key", r.sender_key);
    };
    check("own", &own_addr, K::Own, "", &own_addr);
    check("alice", ALICE, K::Contact, "Alice", ALICE);
    check("bob", BOB, K::Address, "", BOB);
    let sheet_label = st.view.ui.senders.iter().find(|s| s.key == sibling).unwrap().label.clone();
    assert!(sheet_label.starts_with("Self · "));
    check("sib", sibling, K::SelfOther, &sheet_label, sibling);
    check("nobody", "unknown", K::Unknown, "", "");
    // The filter takes those keys: hide the unknown sender alone.
    st.on_show_only_senders(vec![ALICE.into()]);
    assert!(st.view.ui.notes.iter().all(|n| n.sender_key == ALICE || n.sender_key == own_addr));
    st.on_open_note("sib".into());
    assert_eq!(st.view.note.note_sender_kind, K::SelfOther);
}

// ---- review round: publish signal -----------------------------------------------------

#[test]
fn published_seq_counts_spending_mixed_and_watch_publishes_and_not_failures() {
    let (mut st, _) = notebook();
    let source = app_core::funding::FundingSource::parse(fixture::DESCRIPTOR, Network::Regtest).unwrap();
    let spending = |ok: bool, txid: &str| SpendingComposeResult {
        text: "t".into(),
        private: false,
        to: None,
        recipients: vec![],
        gift: 0,
        raw: "0200".into(),
        txid: txid.into(),
        vsize: 100,
        built_fee: 100,
        built_change: 0,
        spent_outpoints: vec![],
        change_index: 0,
        change_raw: String::new(),
        source: source.clone(),
        result: if ok { Ok("echo".into()) } else { Err("no".into()) },
    };
    st.apply_spending_compose_result(spending(false, "s0"));
    assert_eq!(st.view.home.published_seq, 0);
    st.apply_spending_compose_result(spending(true, "s1"));
    assert_eq!(st.view.home.published_seq, 1, "spending-wallet publish");
    let mixed = |ok: bool, txid: &str| MixedComposeResult {
        text: "t".into(),
        private: false,
        to: None,
        recipients: vec![],
        gift: 0,
        raw: "0200".into(),
        txid: txid.into(),
        vsize: 100,
        built_fee: 100,
        built_change: 0,
        change_default: app_core::mixed::ChangeDefault::Notebook,
        notebook_spent: vec![],
        spent_spending: vec![],
        change_spent: vec![],
        payloads_len: 1,
        recipient_count: 0,
        change_index: 0,
        spending_source: None,
        result: if ok { Ok("echo".into()) } else { Err("no".into()) },
    };
    st.apply_mixed_compose_result(mixed(false, "m0"));
    assert_eq!(st.view.home.published_seq, 1);
    st.apply_mixed_compose_result(mixed(true, "m1"));
    assert_eq!(st.view.home.published_seq, 2, "mixed publish");
}

#[test]
fn published_seq_counts_a_watch_publish() {
    let (mut st, _) = watch();
    let addr = st.ident.as_ref().unwrap().address.clone();
    st.watch_note = Some(WatchNote {
        text: Zeroizing::new("watch note".into()),
        recipient: None,
        recipients: vec![],
        gift: 0,
        chunks: 1,
        fee: 100,
        change: 0,
        spent: vec![],
        funded: None,
        is_watch: true,
        private: false,
        dust_to_self: false,
        change_spent: vec![],
    });
    st.apply_psbt_broadcast_result(PsbtBroadcastResult {
        snap: PsbtBroadcastSnapshot { identity_addr: addr, txid: "ee".repeat(32), raw: "0200".into(), vsize: 100 },
        result: Ok("echo".into()),
    });
    assert_eq!(st.view.home.published_seq, 1);
}

#[test]
fn rebroadcast_and_bump_of_an_accepted_note_do_not_publish_again_but_the_first_acceptance_does() {
    let (mut st, _) = notebook();
    let compose = |ok: bool| NotebookComposeResult {
        note_id: "n1".into(),
        fee: 1,
        vsize: 1,
        to: None,
        private: false,
        pq_flags: 0,
        result: if ok { Ok("ab".repeat(32)) } else { Err("rejected".into()) },
    };
    let retry = |id: &str| ActRetryResult { ref_id: id.into(), result: Ok("ab".repeat(32)) };
    // Accepted first time: +1. A later rebroadcast of it adds nothing.
    st.apply_notebook_compose_result(compose(true));
    assert_eq!(st.view.home.published_seq, 1);
    st.apply_act_retry_result(retry("n1"));
    assert_eq!(st.view.home.published_seq, 1, "rebroadcast of an accepted note");
    // A bump of an accepted note adds nothing either.
    let bump = |id: &str| ActBumpResult { ref_id: id.into(), txid: "cd".repeat(32), fee: 2, new_rate: 2.0, result: Ok("cd".repeat(32)) };
    st.apply_act_bump_result(bump("n1"));
    assert_eq!(st.view.home.published_seq, 1, "bump of an accepted note");
    // Recorded, first broadcast rejected: no publish yet; the accepted rebroadcast is it, once.
    let mut failed = compose(false);
    failed.note_id = "n2".into();
    st.apply_notebook_compose_result(failed);
    assert_eq!(st.view.home.published_seq, 1);
    st.apply_act_retry_result(retry("n2"));
    assert_eq!(st.view.home.published_seq, 2, "first acceptance via rebroadcast");
    st.apply_act_retry_result(retry("n2"));
    assert_eq!(st.view.home.published_seq, 2, "and only once");
    // Same through a speed-up.
    let mut failed = compose(false);
    failed.note_id = "n3".into();
    st.apply_notebook_compose_result(failed);
    st.apply_act_bump_result(bump("n3"));
    assert_eq!(st.view.home.published_seq, 3);
}

// ---- review round: fixtures are states the shell can produce --------------------------------

fn fixture_contacts(st: &mut State) {
    st.contacts.push(app_core::store::Contact {
        address: fixture::SENDER_A.into(),
        name: "Contact A".into(),
        network: "regtest".into(),
        updated_at: 0,
        synced: false,
        mlkem_ek: None,
    });
}

const FIXTURE_TEXT_TESTING: &str = "Testing the mempool path before the weekend.";

fn fx_note(id: u64, text: Option<&str>, own: bool, status: NoteStatus, age: i64, height: Option<u64>) -> NoteRecord {
    let mut n = rec(&fixture::txid(id), status, !own, None, text);
    n.height = height;
    n.blocktime = None;
    n.created_at = None;
    if status == NoteStatus::Confirmed {
        n.blocktime = Some((fixture::T0 - age) as u64);
    } else if own {
        n.created_at = Some((fixture::T0 - age) as u64);
    }
    n
}

fn fx_state() -> State {
    let (mut st, _) = notebook();
    assert_eq!(st.ident.as_ref().unwrap().address, fixture::A0, "the fixtures use this key's own address");
    fixture_contacts(&mut st);
    st
}

#[test]
fn the_home_fixture_rows_are_what_the_shell_builds_from_matching_records() {
    let want = fixture::fixture("home").unwrap().ui.notes;
    let mut st = fx_state();
    let (a, b) = (fixture::SENDER_A, fixture::SENDER_B);
    let mut recs = vec![
        fx_note(101, Some(FIXTURE_TEXT_TESTING), true, NoteStatus::Pending, 3_600, None),
        fx_note(102, Some("Invoice 0042 settled, thanks! Receipt is in the shared folder."), true, NoteStatus::Pending, 7_200, None),
        fx_note(103, Some("Bring the spare hardware wallet on Thursday, and the cable that fits it."), false, NoteStatus::Confirmed, 86_400, Some(214_540)),
        fx_note(104, None, false, NoteStatus::Confirmed, 172_800, Some(214_511)),
        fx_note(105, Some(&want.iter().find(|n| n.id == fixture::txid(105)).unwrap().title), true, NoteStatus::Confirmed, 259_200, Some(214_498)),
        fx_note(106, Some("gm"), false, NoteStatus::Confirmed, 345_600, Some(214_470)),
        fx_note(107, Some("Reminder to self: rotate the backup drive."), true, NoteStatus::Confirmed, 432_000, Some(214_402)),
    ];
    recs[1].directed = true;
    recs[1].private = true;
    recs[1].recipient = Some(a.into());
    recs[2].private = true;
    recs[2].directed = true;
    recs[2].sender = Some(a.into());
    recs[3].private = true;
    recs[3].directed = true;
    recs[3].sender = Some(b.into());
    recs[3].locked = Some(app_core::notes_core::pq::LockedBody { pq_flags: 1, body: vec![1], sender_x: [1; 32], recipient_x: [2; 32], outpoint: [3; 36] });
    recs[5].directed = true;
    recs[5].sender = Some(a.into());
    recs[6].private = true;
    for r in recs {
        push(&mut st, r);
    }
    st.update_home();
    for w in &want {
        let g = row(&st, &w.id);
        assert_eq!(
            (g.status, g.is_own, g.is_directed, g.is_private_note, g.is_locked_note, g.height, g.time_unix),
            (w.status, w.is_own, w.is_directed, w.is_private_note, w.is_locked_note, w.height, w.time_unix),
            "{}: flags, height, time",
            w.id
        );
        assert_eq!(
            (&g.sender_address, &g.sender_label, g.sender_kind, &g.sender_key, &g.body_preview, &g.title),
            (&w.sender_address, &w.sender_label, w.sender_kind, &w.sender_key, &w.body_preview, &w.title),
            "{}: sender and text",
            w.id
        );
    }
}

#[test]
fn the_note_fixtures_are_what_on_open_note_builds_from_matching_records() {
    let (a, b) = (fixture::A0, fixture::SENDER_B);
    let sender_a = fixture::SENDER_A;
    // (fixture name, record builder)
    let own_pending = {
        let mut n = fx_note(101, Some(FIXTURE_TEXT_TESTING), true, NoteStatus::Pending, 3_600, None);
        n.raw_hex = Some("0200".into());
        n.fee = Some(312);
        n.vsize = Some(150);
        n.spent = vec![spent_op()];
        n
    };
    let sent = {
        let mut n = fx_note(110, Some("Invoice 0042 settled, thanks! Receipt is in the shared folder."), true, NoteStatus::Confirmed, 90_000, Some(214_530));
        n.directed = true;
        n.recipients = vec![sender_a.into(), b.into()];
        n.recipient = Some(sender_a.into());
        n
    };
    let recv_unconfirmed = {
        let mut n = fx_note(111, Some("Landing page copy is ready for review."), false, NoteStatus::Pending, 0, None);
        n.directed = true;
        n.sender = Some(b.into());
        n.recipient = Some(a.into());
        n
    };
    let locked = {
        let mut n = fx_note(104, None, false, NoteStatus::Confirmed, 172_800, Some(214_511));
        n.directed = true;
        n.private = true;
        n.sender = Some(b.into());
        n.recipient = Some(a.into());
        n.locked = Some(app_core::notes_core::pq::LockedBody { pq_flags: 1, body: vec![1], sender_x: [1; 32], recipient_x: [2; 32], outpoint: [3; 36] });
        n.pq_flags = 1;
        n
    };
    let orphaned = fx_note(112, Some("Rotate the staging keys before Friday."), true, NoteStatus::Orphaned, 200_000, None);
    let received_confirmed = {
        let mut n = fx_note(103, Some("Bring the spare hardware wallet on Thursday, and the cable that fits it."), false, NoteStatus::Confirmed, 86_400, Some(214_540));
        n.directed = true;
        n.private = true;
        n.sender = Some(sender_a.into());
        n.recipient = Some(a.into());
        n
    };
    let cases = [
        ("note-own-pending", own_pending),
        ("note-sent-two-recipients", sent),
        ("note-received-unconfirmed", recv_unconfirmed),
        ("note-locked", locked),
        ("note-orphaned", orphaned),
        ("note", received_confirmed),
    ];
    for (name, mut record) in cases {
        let want = fixture::fixture(name).unwrap().note;
        let want_ui = fixture::fixture(name).unwrap().ui;
        let mut st = fx_state();
        add_ledger(&mut st);
        let id = record.note_id.clone();
        record.txids = vec![id.clone()];
        push(&mut st, record);
        st.on_open_note(id.clone());
        let got = &st.view.note;
        assert_eq!(want_ui.note_view_id, id, "{name}: id");
        assert_eq!(
            (got.note_status, got.note_is_own, got.note_is_private, got.note_is_locked, got.note_is_directed, got.note_height, got.note_time_unix),
            (want.note_status, want.note_is_own, want.note_is_private, want.note_is_locked, want.note_is_directed, want.note_height, want.note_time_unix),
            "{name}: flags"
        );
        assert_eq!((&got.note_body, &got.note_sender, got.note_sender_kind), (&want.note_body, &want.note_sender, want.note_sender_kind), "{name}: body and sender");
        assert_eq!(got.note_recipients, want.note_recipients, "{name}: recipients");
        assert_eq!((got.note_bumpable, got.note_can_resend, got.note_pending), (want.note_bumpable, want.note_can_resend, want.note_pending), "{name}: actions");
        assert_eq!(got.note_reply_address, want.note_reply_address, "{name}: reply address");
        let addr_name = |v: &[crate::ContactItem]| v.iter().map(|c| (c.address.clone(), c.name.clone())).collect::<Vec<_>>();
        assert_eq!(addr_name(&got.note_reply_set), addr_name(&want.note_reply_set), "{name}: reply set");
        assert_eq!(got.note_txid, want.note_txid, "{name}: txid");
        assert_eq!(got.note_detail.lines().next(), want.note_detail.lines().next(), "{name}: first line of the detail");
    }
}

#[test]
fn the_activity_fixture_rows_are_what_update_activity_builds_from_matching_records() {
    let want = fixture::fixture("activity").unwrap().ui.activity;
    let mut st = fx_state();
    let mut t1 = fx_note(201, Some("Invoice 0042 settled, thanks! Receipt is in the shared folder."), true, NoteStatus::Pending, 3_600, None);
    t1.directed = true;
    t1.private = true;
    t1.recipient = Some(fixture::SENDER_A.into());
    t1.fee = Some(396);
    t1.gift_amount = Some(330);
    let mut t2 = fx_note(202, Some(FIXTURE_TEXT_TESTING), true, NoteStatus::Pending, 7_200, None);
    t2.fee = Some(312);
    t2.funded_by = Some("spending".into());
    let mut t4 = fx_note(204, Some("Bring the spare hardware wallet on Thursday, and the cable that fits it."), false, NoteStatus::Confirmed, 86_400, Some(214_540));
    t4.private = true;
    t4.directed = true;
    t4.sender = Some(fixture::SENDER_A.into());
    let mut t6 = fx_note(206, Some("Meeting notes: agreed to move the next review to the 14th."), true, NoteStatus::Confirmed, 259_200, Some(214_498));
    t6.fee = Some(298);
    t6.funded_by = Some("wallet:Signer wallet".into());
    for n in [t1, t2, t4, t6] {
        push(&mut st, n);
    }
    let mut sweep = tx("sweep", "bcrt1qvzy4…f7ku", 61_500, 280);
    sweep.txids = vec![fixture::txid(203)];
    sweep.created_at = Some((fixture::T0 - 10_800) as u64);
    let mut cons = tx("consolidate", "self", 118_430, 520);
    cons.txids = vec![fixture::txid(205)];
    cons.status = NoteStatus::Confirmed;
    cons.created_at = Some((fixture::T0 - 172_800) as u64);
    let store = st.store.as_mut().unwrap();
    store.txs.push(sweep);
    store.txs.push(cons);
    st.update_activity();
    for w in &want {
        let g = st.view.ui.activity.iter().find(|a| a.ref_id == w.ref_id).unwrap_or_else(|| panic!("row {}", w.ref_id));
        assert_eq!(
            (g.amount_sats, g.fee_sats, g.activity_kind, g.status_kind, g.time_unix),
            (w.amount_sats, w.fee_sats, w.activity_kind, w.status_kind, w.time_unix),
            "{}: amount, fee, kind, status, time",
            w.ref_id
        );
    }
}

// ---- round 3 ---------------------------------------------------------------------

static FEE_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Open an own pending note on the Note screen, price a speed-up through the
/// real handlers and stop on the confirm screen. Returns the note id.
fn bump_to_confirm(st: &mut State, id: &str) {
    // The fee rates now load off the shell thread and the dialog opens when
    // they land (never at a fallback rate): serve real rates and wait for
    // the posted result, like the app's event loop does.
    let (url, release) = super::fees_async_tests::fee_node();
    release.store(true, std::sync::atomic::Ordering::SeqCst);
    st.node_urls.insert("regtest".into(), url);
    st.poster = Poster::with_epoch(Arc::new(|| {}), 8_100 + id.len() as u64 + FEE_EPOCH.fetch_add(1, std::sync::atomic::Ordering::SeqCst));
    st.on_open_note(id.into());
    st.view.ui.screen = Route::Note;
    st.settle_screens();
    st.on_act_bump_open(id.into(), true);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !st.view.ui.show_bump_dialog && std::time::Instant::now() < deadline {
        st.drain_pending(&mut |_| {}, &mut |_| {});
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(st.view.ui.show_bump_dialog, "the speed-up dialog opened");
    st.view.modals.bump_rate = "50".into();
    st.on_act_bump_confirm();
    assert_eq!(st.view.ui.screen, Route::Confirm, "{}", st.view.modals.bump_error);
}

#[test]
fn a_speed_up_from_the_note_screen_comes_back_to_the_renamed_note() {
    let (mut st, _) = notebook();
    let mut n = bump_note("old-id");
    n.txids = vec!["old-id".into()];
    push(&mut st, n);
    add_ledger(&mut st);
    bump_to_confirm(&mut st, "old-id");
    // The confirm screen returns to the screen the speed-up started on.
    assert_eq!(st.pending_broadcast.as_ref().unwrap().return_screen, Route::Note);
    let new_id = st.pending_broadcast.as_ref().unwrap().txid.clone();
    st.settle_screens(); // the driver runs this before every publish
    assert_eq!(st.view.note.note_body, "", "left the Note screen: cleared");
    st.on_confirm_broadcast();
    assert_eq!(st.view.ui.screen, Route::Note);
    assert_eq!(st.view.ui.note_view_id.as_str(), new_id, "the open note follows its rename");
    assert!(st.store.as_ref().unwrap().notes.iter().all(|n| n.note_id != "old-id"));
    st.settle_screens();
    assert_eq!(st.view.note.note_body, "bump me", "re-opened by the NEW id");
    assert_eq!(st.view.note.note_status, Status::Pending);
    assert_eq!(st.view.note.note_txid, new_id);
    assert!(st.view.note.note_is_own);
}

#[test]
fn the_unaccepted_mark_follows_a_bump_rename_so_a_later_rebroadcast_still_signals() {
    let (mut st, _) = notebook();
    let mut n = bump_note("never-accepted");
    n.txids = vec!["never-accepted".into()];
    push(&mut st, n);
    add_ledger(&mut st);
    st.unaccepted.insert("never-accepted".into());
    bump_to_confirm(&mut st, "never-accepted");
    let new_id = st.pending_broadcast.as_ref().unwrap().txid.clone();
    st.on_confirm_broadcast();
    assert!(st.unaccepted.contains(&new_id) && !st.unaccepted.contains("never-accepted"));
    // The bump's own broadcast fails: still not accepted, still no signal.
    st.apply_act_bump_result(ActBumpResult {
        ref_id: "never-accepted".into(),
        txid: new_id.clone(),
        fee: 2,
        new_rate: 2.0,
        result: Err("rejected".into()),
    });
    assert_eq!(st.view.home.published_seq, 0);
    assert!(st.unaccepted.contains(&new_id));
    // A later rebroadcast of the renamed note is accepted: that is the publish.
    st.apply_act_retry_result(ActRetryResult { ref_id: new_id.clone(), result: Ok("ab".repeat(32)) });
    assert_eq!(st.view.home.published_seq, 1);
    st.apply_act_retry_result(ActRetryResult { ref_id: new_id, result: Ok("ab".repeat(32)) });
    assert_eq!(st.view.home.published_seq, 1, "once");
}

#[test]
fn unknown_keys_only_mean_show_all_and_the_sheet_follows_an_enforcement_pass() {
    let (mut st, _) = three_senders();
    st.on_show_only_senders(vec!["bcrt1p-nobody-fixture".into()]);
    assert!(!st.view.home.filter_only_mode && st.only_senders.is_empty() && excluded(&st).is_empty());
    assert_eq!(st.view.ui.notes.len(), 3);
    st.on_show_only_senders(vec!["bcrt1p-nobody-fixture".into(), ALICE.into()]);
    assert!(st.view.home.filter_only_mode);
    assert!(st.only_senders.values().all(|v| !v.is_empty() && !v.contains(&"bcrt1p-nobody-fixture".to_string())));
    // A streaming page brings a new sender: enforcement hides it AND the sheet
    // and the pill are rebuilt in the same pass.
    let dave = "bcrt1p-dave-mid-scan-fixture";
    push(&mut st, rec("page-1", NoteStatus::Confirmed, true, Some(dave), Some("arrived mid-scan")));
    st.update_home_notes();
    let row = st.view.ui.senders.iter().find(|s| s.key == dave).expect("listed in the sheet");
    assert!(row.excluded, "the sheet shows it hidden");
    assert_eq!(st.view.home.hidden_senders_label.as_str(), "3 senders hidden");
}

#[test]
fn the_activity_row_offers_speed_up_only_where_the_shared_predicate_accepts() {
    let (mut st, _) = notebook();
    let mut ok = bump_note("act-ok");
    ok.txids = vec!["act-ok".into()];
    let mut funded = bump_note("act-funded");
    funded.txids = vec!["act-funded".into()];
    funded.funded_by = Some("spending".into());
    funded.spent = vec![];
    push(&mut st, ok);
    push(&mut st, funded);
    add_ledger(&mut st);
    st.update_activity();
    let b = |id: &str| st.view.ui.activity.iter().find(|a| a.ref_id.as_str() == id).unwrap().bumpable;
    assert!(b("act-ok"));
    assert!(!b("act-funded"), "a funded note is refused by Speed up, so no button");
}

/// A wallet made from a WIF, hex key or xprv has no recovery phrase, so what
/// the app says about reading or losing a note to yourself must name the key
/// backup next to the phrase, in every password and quantum combination.
#[test]
fn self_note_texts_never_promise_a_recovery_phrase_alone() {
    use app_core::notes_core::envelope::{FLAG_MLKEM as K, FLAG_PRIVATE as P, FLAG_PW as W};
    let mut texts = Vec::new();
    for flags in [P, P | W, P | K, P | K | W] {
        texts.push(readers_line(Some(flags), None, ""));
    }
    let (mut st, _) = notebook();
    let mut n = rec("self-locked", NoteStatus::Confirmed, false, None, None);
    n.pq_flags = K;
    n.locked = Some(app_core::notes_core::pq::LockedBody::new_self(K, vec![1], [3; 36]));
    refresh_note_unlock_ui(&mut st.view, &n);
    texts.push(st.view.ui.note_unlock_caption.clone());
    let mut rules: Vec<(&str, &str)> = texts.iter().map(|t| (t.as_str(), "recovery phrase or key backup")).collect();
    // These speak of the quantum key's backup too, so the wallet's own is "wallet key".
    use crate::copy::{QUANTUM_KEY_CHECKING_ON, QUANTUM_KEY_READY, QUANTUM_KEY_SAVED, QUANTUM_KEY_UNREAD_RETRY};
    for t in [QUANTUM_KEY_READY, QUANTUM_KEY_SAVED, QUANTUM_KEY_CHECKING_ON, QUANTUM_KEY_UNREAD_RETRY] {
        rules.push((t, "recovery phrase or wallet key"));
    }
    for (t, both) in rules {
        assert!(t.contains(both), "{t}");
        assert!(!t.replace(both, "").contains("recovery phrase"), "{t}");
    }
}
