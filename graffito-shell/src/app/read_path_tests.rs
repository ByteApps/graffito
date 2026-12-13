//! Contract tests for the read-path additions (2026-12-13): structured note
//! rows and detail, activity amounts, the sender filter, the publish signal,
//! the QR zoom and the public-keys row state. Each test builds a stub `State`
//! with a real (in-memory key) notebook and a hand-made store; nothing
//! touches the network or the real keychain.

use super::*;
use crate::{ActivityKind, NoteStatus as Status, QrZoomTarget, TestHost};
use app_core::notes_core::Network;
use app_core::store::{NoteRecord, NoteStatus, TxInput, TxRecord};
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

fn host_saves(host: &TestHost) -> usize {
    host.calls().iter().filter(|c| matches!(c, crate::HostCall::ExcludeFromBackup)).count()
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
    push(&mut st, own);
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
    assert!(v.note_bumpable && v.note_can_resend, "own pending with stored tx, fee and size");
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
    let before = host_saves(&host);
    st.on_show_only_senders(vec![ALICE.into()]);
    assert_eq!(host_saves(&host) - before, 1, "exactly one store save");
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
    // Showing the sender explicitly keeps it shown on the next pass.
    st.on_toggle_sender(dave.into(), false);
    st.update_home();
    assert_eq!(st.view.ui.notes.len(), 2);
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
