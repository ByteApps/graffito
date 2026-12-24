//! Review shows the typed text of a PRIVATE note (2026-12-14): the text is
//! bound to the tx this session's compose just sealed, and it never outlives
//! that review. Each test drives the real compose -> confirm handlers on a
//! stub `State` with an in-memory key; nothing touches the network.

use super::*;
use crate::{Route, TestHost};
use app_core::notes_core::Network;
use app_core::store::LedgerUtxo;
use std::collections::HashMap;
use std::sync::Arc;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const SECRET_TEXT: &str = "meet at the north gate, 7pm";

static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A keyed regtest notebook with one confirmed 200,000-sat coin and a node
/// URL set (never contacted: compose builds and signs offline, and the
/// broadcast worker thread's result is never applied here).
pub(super) fn funded() -> State {
    let host = Arc::new(TestHost::new());
    let mut st = State::stub(host, Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    let dir = std::env::temp_dir().join(format!(
        "graffito-review-plaintext-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    st.data_dir = dir;
    st.activate(ABANDON, false).expect("activate in-memory");
    let (account, index) = (st.account, st.nb_index);
    st.notebooks.as_mut().expect("index").ensure(account, index);
    st.node_urls.insert("regtest".into(), "http://127.0.0.1:1".into());
    st.store.as_mut().unwrap().utxos.push(LedgerUtxo {
        txid: "cd".repeat(32),
        vout: 0,
        value: 200_000,
        height: Some(1),
        pending_spend: false,
    });
    st
}

/// Type `text`, pick private/public, Sign: lands on Review.
fn compose_to_review(st: &mut State, text: &str, private: bool) {
    st.view.ui.screen = Route::Compose;
    st.settle_screens();
    st.view.compose.compose_text = text.into();
    st.view.compose.compose_private = private;
    st.view.compose.fee_tier = 3; // a custom rate: the fee gate (#123) waits on fetched rates otherwise
    st.view.compose.rate_text = "2".into();
    st.payfrom_active_source = "notebook".into();
    st.selected_coins = vec![("cd".repeat(32), 0)];
    st.refresh_compose_from("test");
    st.on_compose_send();
    assert_eq!(st.view.ui.screen, Route::Confirm, "status: {}", st.view.ui.status);
    st.settle_screens(); // the driver runs this before every publish
}

#[test]
fn a_private_draft_shows_its_text_on_review_and_a_public_one_does_not() {
    let mut st = funded();
    compose_to_review(&mut st, SECRET_TEXT, true);
    assert!(st.view.confirm.confirm_private, "byte truth: FLAG_PRIVATE");
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), SECRET_TEXT);
    assert_eq!(st.view.confirm.confirm_note, "Private note (encrypted)", "the placeholder is unchanged");
    assert_eq!(st.view.confirm.confirm_readers, "Only you can read it, with your recovery phrase or key backup.");
    // The signed bytes carry ciphertext, not the text.
    let raw = st.pending_broadcast.as_ref().unwrap().raw_hex.clone();
    assert!(!raw.contains(&hex::encode(SECRET_TEXT)), "the tx is not plaintext");
    // Never in a Debug rendering of the Review view (logs, crash text,
    // snapshots). (The compose draft itself, `compose_text`, is a plain
    // String the user is still editing; that is unchanged by this field.)
    assert!(!format!("{:?}", st.view.confirm).contains(SECRET_TEXT));
    assert!(format!("{:?}", st.view.confirm).contains("<redacted, 27 bytes>"));

    st.on_confirm_cancel();
    compose_to_review(&mut st, "hello, chain", false);
    assert!(!st.view.confirm.confirm_private);
    assert!(st.view.confirm.confirm_note_plaintext.is_empty(), "public: shown as confirm_note instead");
    assert_eq!(st.view.confirm.confirm_note, "hello, chain");
    assert_eq!(st.view.confirm.confirm_readers, "Anyone can read it on the blockchain, forever.");
}

#[test]
fn cancel_clears_the_plaintext() {
    let mut st = funded();
    compose_to_review(&mut st, SECRET_TEXT, true);
    assert!(!st.view.confirm.confirm_note_plaintext.is_empty());
    st.on_confirm_cancel();
    assert!(st.view.confirm.confirm_note_plaintext.is_empty());
    assert!(st.view.confirm.confirm_readers.is_empty());
    assert_eq!(st.view.ui.screen, Route::Compose);
}

#[test]
fn publish_clears_the_plaintext_before_the_broadcast_result() {
    let mut st = funded();
    compose_to_review(&mut st, SECRET_TEXT, true);
    st.on_confirm_broadcast();
    assert!(st.pending_broadcast.is_none(), "the compose payload is consumed");
    assert!(st.view.confirm.confirm_note_plaintext.is_empty(), "gone at the Publish tap");
}

#[test]
fn leaving_review_by_any_route_clears_the_plaintext() {
    let mut st = funded();
    compose_to_review(&mut st, SECRET_TEXT, true);
    // A path that changes the screen without the cancel handler.
    st.view.ui.screen = Route::Home;
    st.settle_screens();
    assert!(st.view.confirm.confirm_note_plaintext.is_empty());
}

#[test]
fn a_review_whose_pending_tx_changed_drops_the_plaintext() {
    let mut st = funded();
    compose_to_review(&mut st, SECRET_TEXT, true);
    // Another tx took over Review (e.g. a different pending), still on
    // screen: the text belongs to the old txid only.
    st.view.confirm.confirm_txid = "00".repeat(32);
    st.settle_screens();
    assert!(st.view.confirm.confirm_note_plaintext.is_empty());
}

#[test]
fn a_stale_draft_edit_after_signing_never_changes_what_review_shows() {
    let mut st = funded();
    compose_to_review(&mut st, SECRET_TEXT, true);
    // The draft field changes while Review is up: Review keeps the text
    // that was sealed, captured at sign time.
    st.view.compose.compose_text = "something else entirely".into();
    st.settle_screens();
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), SECRET_TEXT);
}

/// The payload binding itself, against decoded summaries: only a compose
/// payload whose private flag, txid and (for a notebook compose) signed
/// bytes match the reviewed tx yields text.
#[test]
fn only_a_matching_private_compose_payload_yields_text() {
    let mut st = funded();
    compose_to_review(&mut st, SECRET_TEXT, true);
    let pending = st.pending_broadcast.clone().unwrap();
    let (self_spks, spending_spks) = st.confirm_self_spks();
    let ctx = app_core::confirm::ConfirmCtx {
        network: bitcoin::Network::Regtest,
        prevouts: Default::default(),
        self_spks,
        spending_spks,
        expected_change: None,
        recipient: None,
        recipient_name: None,
        recipients: Vec::new(),
        note_preview: None,
        tip_height: None,
    };
    let sum = app_core::confirm::summarize_signed_tx(&pending.raw_hex, &ctx).unwrap();
    assert_eq!(compose_plaintext(&pending, &sum).as_deref(), Some(SECRET_TEXT));

    // Same bytes, but an externally-signed PSBT / rebroadcast / bump payload.
    for payload in [
        PendingPayload::Psbt,
        PendingPayload::Rebroadcast { ref_id: pending.txid.clone() },
    ] {
        let p = PendingBroadcast { payload, ..pending.clone() };
        assert_eq!(compose_plaintext(&p, &sum), None, "{}", p.kind);
    }
    // A notebook compose payload whose ComposedNote holds OTHER bytes.
    let mut other = pending.clone();
    if let PendingPayload::Compose { composed, .. } = &mut other.payload {
        composed.tx.raw_hex.push_str("00");
    }
    assert_eq!(compose_plaintext(&other, &sum), None, "sealed bytes differ from the reviewed bytes");
    // A pending whose txid is not the decoded tx's.
    let wrong_txid = PendingBroadcast { txid: "11".repeat(32), ..pending.clone() };
    assert_eq!(compose_plaintext(&wrong_txid, &sum), None);
    // The bytes say public: never text, whatever the payload claims.
    let mut public_sum = app_core::confirm::summarize_signed_tx(&pending.raw_hex, &ctx).unwrap();
    public_sum.private_note = false;
    assert_eq!(compose_plaintext(&pending, &public_sum), None);
    // Spending/mixed payloads: private flag and txid must agree.
    let spending = |private: bool| PendingBroadcast {
        kind: "compose-spending",
        payload: PendingPayload::ComposeSpending {
            text: Zeroizing::new(SECRET_TEXT.into()),
            private,
            to: None,
            recipients: Vec::new(),
            gift: 0,
            built_fee: 0,
            built_change: 0,
            spent_outpoints: Vec::new(),
            change_index: 0,
            change_raw: String::new(),
            source: app_core::funding::FundingSource::parse(crate::fixture::DESCRIPTOR, Network::Regtest).unwrap(),
        },
        ..pending.clone()
    };
    assert_eq!(compose_plaintext(&spending(true), &sum).as_deref(), Some(SECRET_TEXT));
    assert_eq!(compose_plaintext(&spending(false), &sum), None);
}

#[test]
fn readers_line_is_truthful_for_every_header_shape() {
    use app_core::notes_core::envelope::{FLAG_DIRECTED as D, FLAG_MLKEM as K, FLAG_MULTI as M, FLAG_PRIVATE as P, FLAG_PW as W};
    let cases: &[(Option<u8>, Option<u8>, &str, &str)] = &[
        (None, None, "", ""),
        (Some(0), None, "", "Anyone can read it on the blockchain, forever."),
        (Some(D), None, "Bob", "Anyone can read it on the blockchain, forever."),
        (Some(P), None, "", "Only you can read it, with your recovery phrase or key backup."),
        (Some(P | W), None, "", "Only you can read it, with your recovery phrase or key backup, and this password."),
        (Some(P | K), None, "", "Only you can read it, with your recovery phrase or key backup, and your quantum key."),
        (Some(P | K | W), None, "", "Only you can read it, with your recovery phrase or key backup, your quantum key and this password."),
        (Some(P | D), None, "Bob", "Only you and \u{201c}Bob\u{201d} can read it."),
        (Some(P | D), None, "", "Only you and the recipient can read it."),
        (Some(P | D | W), None, "Bob", "Only you and \u{201c}Bob\u{201d} can read it, with this password."),
        // ML-KEM: the sender cannot re-open (notes-core SenderCannotReopen).
        (Some(P | D | K), None, "Bob", "Only \u{201c}Bob\u{201d} can read it. You can't decrypt it from the chain after sending."),
        (
            Some(P | D | K | W),
            None,
            "",
            "Only the recipient can read it, with this password. You can't decrypt it from the chain after sending.",
        ),
        // A contact name is quoted: a contact called "everyone" can't make
        // the line read as a claim about who can open the note.
        (Some(P | D), None, "everyone", "Only you and \u{201c}everyone\u{201d} can read it."),
        (
            Some(P | D | K),
            None,
            "everyone",
            "Only \u{201c}everyone\u{201d} can read it. You can't decrypt it from the chain after sending.",
        ),
        (Some(P | D | M), Some(3), "", "Only you and the 3 recipients can read it."),
        (
            Some(P | D | M | K),
            Some(2),
            "",
            "Only the 2 recipients can read it. You can't decrypt it from the chain after sending.",
        ),
    ];
    for (flags, multi, name, want) in cases {
        assert_eq!(readers_line(*flags, *multi, name), *want, "flags={flags:?} multi={multi:?} name={name:?}");
    }
    // Negative control: no ML-KEM line ever claims the sender can read it.
    for f in [P | D | K, P | D | K | W, P | D | M | K] {
        assert!(!readers_line(Some(f), None, "Bob").contains("you and"), "{f:#x}");
    }
}

// --- Spending-wallet and mixed-source compose (Fable review of #108) -------
//
// `compose_plaintext` binds these two payloads by `private` + txid only, so
// the property is held by the handlers themselves: they must hand the exact
// sealed `&str` to the payload. These drive the real handlers to Review.

/// Leading/trailing spaces on purpose: a handler that trimmed (or otherwise
/// rewrote) the text it stores in the payload shows a different string.
const PADDED_TEXT: &str = "  meet at the north gate, 7pm  ";

/// A recipient: the secp256k1 generator's x as a taproot output key (a
/// valid point, so ECDH sealing succeeds; nobody holds its tweak).
fn recipient_addr() -> String {
    let x: [u8; 32] = hex::decode("79be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798")
        .unwrap()
        .try_into()
        .unwrap();
    app_core::notes_core::address::taproot_address(Network::Regtest, &x)
}

/// `funded()` plus a derived spending wallet holding one confirmed coin.
pub(super) fn funded_with_spending() -> State {
    let mut st = funded();
    st.spending_capable = true;
    st.ensure_spending_source();
    let src = st.spending_source.clone().expect("spending source from the seed");
    let a = src.derive(0, 0).unwrap();
    st.spending_coins.push(app_core::funding::FundingUtxo {
        txid: "ab".repeat(32),
        vout: 0,
        value: 200_000,
        address: a.address,
        chain: 0,
        index: 0,
        confirmed: true,
    });
    st
}

pub(super) fn fill_draft(st: &mut State, text: &str, private: bool, to: Option<&str>) {
    st.view.ui.screen = Route::Compose;
    st.settle_screens();
    st.view.compose.compose_text = text.into();
    st.view.compose.compose_private = private;
    st.view.compose.fee_tier = 3; // a custom rate: the fee gate (#123) waits on fetched rates otherwise
    st.view.compose.rate_text = "2".into();
    st.to_address = to.map(str::to_string);
}

fn spending_to_review(st: &mut State, text: &str, private: bool, to: Option<&str>) {
    fill_draft(st, text, private, to);
    st.on_spending_compose_send();
    assert_eq!(st.view.ui.screen, Route::Confirm, "status: {}", st.view.ui.status);
    assert_eq!(st.pending_broadcast.as_ref().unwrap().kind, "compose-spending");
    st.settle_screens();
}

fn mixed_to_review(st: &mut State, text: &str, private: bool, to: Option<&str>) {
    fill_draft(st, text, private, to);
    st.mixed_selected = vec![("notebook".into(), "cd".repeat(32), 0), ("spending".into(), "ab".repeat(32), 0)];
    st.on_compose_send_mixed();
    assert_eq!(st.view.ui.screen, Route::Confirm, "status: {}", st.view.ui.status);
    assert_eq!(st.pending_broadcast.as_ref().unwrap().kind, "compose-mixed");
    st.settle_screens();
}

#[test]
fn a_spending_funded_private_note_reviews_exactly_its_typed_text() {
    let mut st = funded_with_spending();
    spending_to_review(&mut st, PADDED_TEXT, true, None);
    assert!(st.view.confirm.confirm_private);
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), PADDED_TEXT);
    assert_eq!(st.view.confirm.confirm_readers, "Only you can read it, with your recovery phrase or key backup.");
    st.on_confirm_cancel();

    // Directed to one recipient: still the exact text, re-opened author-side.
    let to = recipient_addr();
    spending_to_review(&mut st, PADDED_TEXT, true, Some(&to));
    assert!(st.view.confirm.confirm_directed);
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), PADDED_TEXT);
    assert_eq!(st.view.confirm.confirm_readers, "Only you and the recipient can read it.");
    st.on_confirm_cancel();

    // Public: shown as `confirm_note`, never as the private plaintext.
    spending_to_review(&mut st, "hello, chain", false, None);
    assert!(st.view.confirm.confirm_note_plaintext.is_empty());
}

#[test]
fn a_mixed_source_private_note_reviews_exactly_its_typed_text() {
    let mut st = funded_with_spending();
    mixed_to_review(&mut st, PADDED_TEXT, true, None);
    assert!(st.view.confirm.confirm_private);
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), PADDED_TEXT);
    st.on_confirm_cancel();

    let to = recipient_addr();
    mixed_to_review(&mut st, PADDED_TEXT, true, Some(&to));
    assert!(st.view.confirm.confirm_directed);
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), PADDED_TEXT);
}

#[test]
fn a_stale_draft_edit_never_changes_a_spending_or_mixed_review() {
    let mut st = funded_with_spending();
    spending_to_review(&mut st, PADDED_TEXT, true, None);
    st.view.compose.compose_text = "something else entirely".into();
    st.settle_screens();
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), PADDED_TEXT);
    st.on_confirm_cancel();

    mixed_to_review(&mut st, PADDED_TEXT, true, None);
    st.view.compose.compose_text = "something else entirely".into();
    st.settle_screens();
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), PADDED_TEXT);
}

/// Byte truth: the signed bytes re-open to the typed text, and a payload
/// whose text differs from what was sealed shows nothing on Review.
#[test]
fn review_shows_no_plaintext_when_the_signed_bytes_do_not_reopen_to_it() {
    let mut st = funded_with_spending();
    spending_to_review(&mut st, PADDED_TEXT, true, None);
    let pending = st.pending_broadcast.clone().unwrap();
    let identity = st.ident.as_ref().unwrap().full().unwrap().clone_fields();
    let opened = reopen_own_note(&pending.raw_hex, &identity, Network::Regtest, None).expect("own self note opens");
    assert_eq!(opened.as_str(), PADDED_TEXT);
    let flags = Some(app_core::notes_core::envelope::FLAG_PRIVATE);
    assert!(st.plaintext_reopens(&pending, flags, PADDED_TEXT));
    assert!(!st.plaintext_reopens(&pending, flags, PADDED_TEXT.trim()), "a rewritten text must not pass");

    // The full path: a payload carrying other text than it sealed.
    st.on_confirm_cancel();
    let mut forged = pending.clone();
    if let PendingPayload::ComposeSpending { text, .. } = &mut forged.payload {
        *text = Zeroizing::new("not what was sealed".into());
    }
    let ctx = app_core::confirm::ConfirmCtx {
        network: bitcoin::Network::Regtest,
        prevouts: Default::default(),
        self_spks: Vec::new(),
        spending_spks: Vec::new(),
        expected_change: None,
        recipient: None,
        recipient_name: None,
        recipients: Vec::new(),
        note_preview: Some("Private note (encrypted)".into()),
        tip_height: None,
    };
    st.show_confirm(forged, ctx);
    assert_eq!(st.view.ui.screen, Route::Confirm);
    assert!(st.view.confirm.confirm_private);
    assert!(st.view.confirm.confirm_note_plaintext.is_empty(), "mismatch: no plaintext");
}

/// Multi-recipient (FLAG_MULTI, no pq layer) on all three compose paths: the
/// re-open finds the recipients at `output_addrs[0..count]`, the same rule
/// the chain scan uses, so Review still shows the exact typed text.
#[test]
fn a_multi_recipient_private_note_reviews_its_text_on_every_compose_path() {
    let x2: [u8; 32] = hex::decode("c6047f9441ed7d6d3045406e95c07cd85c778e4b8cef3ca7abac09b95c709ee5")
        .unwrap()
        .try_into()
        .unwrap();
    let second = app_core::notes_core::address::taproot_address(Network::Regtest, &x2);
    let to = recipient_addr();
    let mut st = funded_with_spending();
    st.to_addresses_extra = vec![second];

    spending_to_review(&mut st, PADDED_TEXT, true, Some(&to));
    assert_eq!(st.view.confirm.confirm_readers, "Only you and the 2 recipients can read it.");
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), PADDED_TEXT, "spending");
    st.on_confirm_cancel();

    mixed_to_review(&mut st, PADDED_TEXT, true, Some(&to));
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), PADDED_TEXT, "mixed");
    st.on_confirm_cancel();

    st.mixed_selected.clear();
    st.to_address = Some(to.clone());
    compose_to_review(&mut st, PADDED_TEXT, true);
    assert_eq!(st.view.confirm.confirm_readers, "Only you and the 2 recipients can read it.");
    assert_eq!(st.view.confirm.confirm_note_plaintext.as_str(), PADDED_TEXT, "notebook");
}
