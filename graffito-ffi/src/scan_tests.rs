//! Scanner tests: QR images made with the `qrcode` crate are fed to
//! `ScanSession::push_frame`, in fixture mode (the result is recorded as an
//! action) and in real mode (the result lands in the shell).

use super::*;
use crate::scan::{decode_frame, MAX_SIDE};
use graffito_shell::*;
use qrcode::{Color, QrCode};
use std::sync::Arc;

/// A luma frame of `data`'s QR code: 6 px modules, a 4-module quiet zone, and
/// `pad` extra bytes per row (the camera's `rowStride - width`).
fn frame(data: &[u8], pad: usize) -> (Vec<u8>, u32, u32, u32) {
    let code = QrCode::new(data).expect("qr");
    let n = code.width();
    let (scale, quiet) = (6usize, 4usize);
    let side = (n + 2 * quiet) * scale;
    let stride = side + pad;
    let mut luma = vec![0xAAu8; stride * side];
    for y in 0..side {
        for x in 0..side {
            let (mx, my) = (x / scale, y / scale);
            let dark = mx >= quiet
                && my >= quiet
                && mx < quiet + n
                && my < quiet + n
                && code[(mx - quiet, my - quiet)] == Color::Dark;
            luma[y * stride + x] = if dark { 0 } else { 255 };
        }
    }
    (luma, side as u32, side as u32, stride as u32)
}

pub(crate) fn push(s: &ScanSession, data: &[u8], pad: usize) -> ScanStep {
    let (l, w, h, st) = frame(data, pad);
    s.push_frame(l, w, h, st)
}

fn fixture(name: &str) -> (Arc<GraffitoApp>, Arc<ScanSession>) {
    let app = GraffitoApp::new_fixture(name.into()).unwrap();
    let s = app.scan_session();
    (app, s)
}

pub(crate) const ADDR: &str = "tb1qw508d6qejxtdg4y5r3zarvary0c5xw7kxpjzsx";

#[test]
fn a_plain_address_routes_to_the_contact_picker() {
    let (app, s) = fixture("scanner-contact");
    assert!(app.ui().scanning);
    assert_eq!(app.modals().scan_purpose, Some(ScanPurpose::Contact));
    assert_eq!(push(&s, format!("bitcoin:{ADDR}?amount=1").as_bytes(), 0), ScanStep::Done);
    assert_eq!(app.dispatched(), vec![Action::Contacts(ContactsAction::PickContact(ADDR.into()))]);
    assert!(!app.ui().scanning);
    assert_eq!(app.modals().scan_purpose, None);
    // Frames after Done change nothing.
    assert_eq!(push(&s, ADDR.as_bytes(), 0), ScanStep::Done);
    assert_eq!(app.dispatched().len(), 1);
}

#[test]
fn row_stride_wider_than_the_width_decodes() {
    let (app, s) = fixture("scanner-change");
    assert_eq!(push(&s, ADDR.as_bytes(), 37), ScanStep::Done);
    assert_eq!(app.dispatched(), vec![Action::Ui(UiAction::ComposeChanged)]);
}

#[test]
fn a_frame_without_a_qr_continues_and_dispatches_nothing() {
    let (app, s) = fixture("scanner-contact");
    let blank = vec![200u8; 320 * 240];
    assert_eq!(s.push_frame(blank, 320, 240, 320), ScanStep::Continue { progress: 0.0 });
    assert!(app.dispatched().is_empty());
    assert!(app.ui().scanning);
}

#[test]
fn a_bad_buffer_fails_without_panicking() {
    let (_app, s) = fixture("scanner-contact");
    assert!(matches!(s.push_frame(vec![0; 10], 320, 240, 320), ScanStep::Failed { .. }));
    assert!(matches!(s.push_frame(vec![0; 100], 10, 10, 5), ScanStep::Failed { .. }));
    assert!(matches!(s.push_frame(vec![], 0, 0, 0), ScanStep::Failed { .. }));
}

#[test]
fn a_session_with_no_scan_open_fails() {
    let app = GraffitoApp::new_fixture("home".into()).unwrap();
    let s = app.scan_session();
    assert!(matches!(push(&s, ADDR.as_bytes(), 0), ScanStep::Failed { .. }));
    assert!(matches!(app.inject_scan(ADDR.into()), ScanStep::Failed { .. }));
}

#[test]
fn an_animated_psbt_reports_progress_then_loads_once_complete() {
    let psbt: Vec<u8> = (0..900u32).map(|i| (i * 31 % 253) as u8).collect();
    let parts = app_core::ur::encode_psbt(&psbt, 150);
    assert!(parts.len() >= 3, "{} parts", parts.len());
    let (app, s) = fixture("scanner-psbt-progress");
    // Out of order and repeated: last part first, then the first twice.
    let order = [parts.len() - 1, 0, 0];
    let mut progress = 0.0f32;
    for i in order {
        match push(&s, parts[i].as_bytes(), 0) {
            ScanStep::Continue { progress: p } => {
                assert!(p >= progress);
                progress = p;
            }
            other => panic!("expected Continue, got {other:?}"),
        }
    }
    assert!(progress > 0.0, "progress {progress}");
    assert!(app.dispatched().is_empty());
    let mut last = ScanStep::Continue { progress: 0.0 };
    for p in &parts {
        last = push(&s, p.as_bytes(), 0);
        if last == ScanStep::Done {
            break;
        }
    }
    assert_eq!(last, ScanStep::Done);
    assert_eq!(app.dispatched(), vec![Action::Ui(UiAction::PsbtLoaded(hex::encode(&psbt)))]);
}

#[test]
fn a_multi_part_account_ur_routes_to_the_funding_import() {
    let payload: Vec<u8> = (0..400u32).map(|i| (i * 11 % 251) as u8).collect();
    let parts = app_core::ur::encode_ur("crypto-account", &payload, 100);
    assert!(parts.len() >= 3);
    let (app, s) = fixture("scanner-funding");
    let mut last = ScanStep::Continue { progress: 0.0 };
    for p in &parts {
        last = push(&s, p.as_bytes(), 0);
    }
    assert_eq!(last, ScanStep::Done);
    let sent = app.dispatched();
    let [Action::Ui(UiAction::FundingImportUr(ur))] = sent.as_slice() else { panic!("{sent:?}") };
    assert_eq!(app_core::ur::decode_ur_string(ur).unwrap(), ("crypto-account".to_string(), payload));
}

#[test]
fn a_descriptor_that_is_not_a_ur_routes_to_funding_changed() {
    let (app, s) = fixture("scanner-funding");
    let d = "wpkh([73c5da0a/84h/1h/0h]tpubD6NzVbkrYhZ4XgiXtGrdW5XDAPFCL9h7we1vwNCpn8tGbBcgfVYjXyhWo4E1xkh56hjod1RhGjxbaTLV3X4FyWuejifB9jusQ46QzG87VKp/0/*)";
    assert_eq!(push(&s, d.as_bytes(), 0), ScanStep::Done);
    assert_eq!(app.dispatched(), vec![Action::FundingWalletScreen(FundingWalletScreenAction::FundingChanged(d.into()))]);
}

#[test]
fn inject_scan_routes_each_purpose() {
    for (fx, expect) in [
        ("scanner-contact", Action::Contacts(ContactsAction::PickContact(ADDR.into()))),
        ("scanner-change", Action::Ui(UiAction::ComposeChanged)),
        ("scanner-funding", Action::FundingWalletScreen(FundingWalletScreenAction::FundingChanged(ADDR.into()))),
        ("scanner-psbt-progress", Action::Ui(UiAction::PsbtLoaded(ADDR.into()))),
    ] {
        let app = GraffitoApp::new_fixture(fx.into()).unwrap();
        assert_eq!(app.inject_scan(ADDR.into()), ScanStep::Done, "{fx}");
        assert_eq!(app.dispatched(), vec![expect], "{fx}");
        assert!(!app.ui().scanning, "{fx}");
    }
}

// ---- key scans (public test vectors only: BIP-39, BIP-32, the bitcoin wiki) ----

pub(crate) const LEGAL: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const WIF: &str = "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ";
const XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";

/// The BIP-39 test-vector entropy of `words` (16 x 0x7f, 16 x 0x00).
fn entropy(words: &str) -> Vec<u8> {
    match words {
        LEGAL => vec![0x7f; 16],
        ABANDON => vec![0; 16],
        _ => panic!("not a test vector"),
    }
}

/// The compact SeedQR payload of `words`, made with the encode helper.
pub(crate) fn compact(words: &str) -> Vec<u8> {
    let m = app_core::seedqr::decode_compact(&entropy(words)).unwrap();
    assert_eq!(m.to_string(), words, "the vector");
    let c = app_core::seedqr::encode_compact(&m);
    assert_eq!(c, entropy(words));
    c
}

/// The standard (digit) SeedQR payload of `words`.
fn standard(words: &str) -> String {
    app_core::seedqr::encode_standard(&app_core::seedqr::decode_compact(&entropy(words)).unwrap())
}

fn imported(words: &str) -> Vec<Action> {
    vec![Action::ImportKey(ImportKeyAction::ImportChanged(Secret::from(words)))]
}

#[test]
fn the_key_scan_fixture_is_secure_over_an_empty_import_screen() {
    let app = GraffitoApp::new_fixture("scanner-import-key".into()).unwrap();
    assert_eq!(app.route(), Route::ImportKey);
    assert!(app.ui().scanning);
    let m = app.modals();
    assert_eq!(m.scan_purpose, Some(ScanPurpose::ImportKey));
    assert!(m.scan_secure);
    assert_eq!(m.scan_hint, ScanPurpose::ImportKey.hint());
    assert!(app.import_key().import_text.is_empty(), "no key in a fixture");
}

#[test]
fn a_key_qr_in_every_accepted_form_routes_to_the_import_field() {
    let cases: Vec<(Vec<u8>, &str)> = vec![
        (standard(LEGAL).into_bytes(), LEGAL),
        (compact(LEGAL), LEGAL),
        (standard(ABANDON).into_bytes(), ABANDON),
        (compact(ABANDON), ABANDON),
        (format!(" {ABANDON}\n").into_bytes(), ABANDON),
        (WIF.as_bytes().to_vec(), WIF),
        (XPRV.as_bytes().to_vec(), XPRV),
    ];
    for (i, (payload, want)) in cases.iter().enumerate() {
        let (app, s) = fixture("scanner-import-key");
        assert_eq!(push(&s, payload, i), ScanStep::Done, "case {i}");
        assert_eq!(app.dispatched(), imported(want), "case {i}");
        assert!(!app.ui().scanning, "case {i}");
        assert_eq!(app.modals().scan_purpose, None, "case {i}");
        assert_eq!(app.import_key().import_notice, "", "case {i}");
    }
}

#[test]
fn a_qr_with_no_key_is_refused_and_writes_nothing_into_the_field() {
    // 17 bytes that are neither UTF-8 nor a compact SeedQR (16/24/32 bytes).
    let blob: Vec<u8> = (0..17u8).map(|i| 0x80 | i).collect();
    let (app, s) = fixture("scanner-import-key");
    assert_eq!(push(&s, &blob, 0), ScanStep::Done);
    assert!(app.dispatched().is_empty(), "no import action");
    assert!(app.import_key().import_text.is_empty());
    assert_eq!(app.import_key().import_notice, graffito_shell::copy::IMPORT_SCAN_UNREADABLE);
    assert!(!app.ui().scanning, "the scanner closes so the notice shows");
}

#[test]
fn inject_scan_routes_a_key_scan_too() {
    let app = GraffitoApp::new_fixture("scanner-import-key".into()).unwrap();
    assert_eq!(app.inject_scan(LEGAL.into()), ScanStep::Done);
    assert_eq!(app.dispatched(), imported(LEGAL));
    assert!(!app.ui().scanning);
    let app = GraffitoApp::new_fixture("scanner-import-key".into()).unwrap();
    assert_eq!(app.inject_scan(standard(ABANDON)), ScanStep::Done);
    assert_eq!(app.dispatched(), imported(ABANDON));
}

/// Every byte of `v`'s allocation (length and spare capacity) is zero.
fn whole_capacity_zero(v: &Vec<u8>) -> bool {
    // SAFETY: call only after `Zeroize` has run on `v`: it zeroes the spare
    // capacity, so every byte up to `capacity` is initialised; before that,
    // bytes past `len` may be uninitialised and reading them is UB. The
    // pointer and capacity are the live allocation's.
    unsafe { std::slice::from_raw_parts(v.as_ptr(), v.capacity()) }.iter().all(|&b| b == 0)
}

#[test]
fn a_failed_grid_decode_wipes_what_it_wrote() {
    // A decode that writes part of a key and then fails, as rqrr's can.
    let mut payload = Vec::with_capacity(8192);
    let ok = crate::scan::decode_into(&mut payload, |p| {
        p.extend_from_slice(LEGAL.as_bytes());
        false
    });
    assert!(!ok);
    assert!(payload.is_empty());
    assert_eq!(payload.capacity(), 8192, "the same allocation, not a fresh one");
    assert!(whole_capacity_zero(&payload), "a failed decode left key bytes behind");
    // A successful decode keeps its content for routing.
    let mut payload = Vec::with_capacity(64);
    assert!(crate::scan::decode_into(&mut payload, |p| {
        p.extend_from_slice(b"key");
        true
    }));
    assert_eq!(payload, b"key");
}

#[test]
fn decoded_payloads_are_wiped_after_routing_whatever_the_purpose() {
    // A real frame through the real decoder, then the push_frame wipe.
    let (luma, w, h, st) = frame(LEGAL.as_bytes(), 0);
    let mut payloads = decode_frame(&luma, w, h, st).unwrap();
    assert_eq!(payloads.len(), 1);
    let seen = crate::scan::use_then_wipe(&mut payloads, |p| p[0].clone());
    assert_eq!(seen, LEGAL.as_bytes(), "routing saw the payload");
    assert!(payloads[0].is_empty());
    assert!(payloads[0].capacity() >= LEGAL.len());
    assert!(whole_capacity_zero(&payloads[0]), "a decoded payload outlived its routing");
}

#[test]
fn decoded_payloads_are_wiped_even_when_routing_panics() {
    let (luma, w, h, st) = frame(LEGAL.as_bytes(), 0);
    let mut payloads = decode_frame(&luma, w, h, st).unwrap();
    assert_eq!(payloads.len(), 1);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::scan::use_then_wipe(&mut payloads, |p| -> () {
            assert_eq!(p[0], LEGAL.as_bytes());
            panic!("routing panicked");
        })
    }));
    assert!(r.is_err(), "the closure panicked");
    assert!(payloads[0].is_empty(), "the wipe ran on unwind");
    assert!(whole_capacity_zero(&payloads[0]), "a panicking route left key bytes behind");
}

/// The stored QR drawings (`graffito-shell/tests/fixtures/qr-matrices.txt`),
/// as name, text and rows of modules.
fn stored_codes() -> Vec<(&'static str, &'static str, Vec<Vec<bool>>)> {
    let text = include_str!("../../graffito-shell/tests/fixtures/qr-matrices.txt");
    let cases: Vec<_> = text
        .split("\n>")
        .skip(1)
        .map(|case| {
            let (head, rows) = case.split_once('\n').unwrap();
            let (name, data) = head.split_once(' ').unwrap();
            let row = |r: &str| r.bytes().map(|b| b == b'#').collect();
            (name, data, rows.lines().map(row).collect())
        })
        .collect();
    assert_eq!(cases.len(), 4);
    cases
}

/// A luma picture of `rows`: 3 px modules, a 4-module quiet zone.
fn picture(rows: &[Vec<bool>]) -> (Vec<u8>, u32) {
    let side = (rows.len() + 8) * 3;
    let mut luma = vec![255u8; side * side];
    for (i, px) in luma.iter_mut().enumerate() {
        let (x, y) = ((i % side) / 3, (i / side) / 3);
        if x >= 4 && y >= 4 && rows.get(y - 4).and_then(|r| r.get(x - 4)) == Some(&true) {
            *px = 0;
        }
    }
    (luma, side as u32)
}

#[test]
fn stored_qr_drawings_are_read() {
    for (name, data, rows) in stored_codes() {
        let (luma, side) = picture(&rows);
        let got = decode_frame(&luma, side, side, side).unwrap();
        assert_eq!(got, vec![data.as_bytes().to_vec()], "{name}");
    }
}

/// A damaged code gives its own text, another reading or nothing; the reader
/// must not panic on it, and must repair the light damage.
#[test]
fn damaged_qr_drawings_do_not_panic() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move |m: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % m as u64) as usize
    };
    let mut read_damaged = |rows: &[Vec<bool>], flips: usize| {
        let n = rows.len();
        let mut r = rows.to_vec();
        for _ in 0..flips {
            let (x, y) = (next(n), next(n));
            r[y][x] = !r[y][x];
        }
        let (luma, side) = picture(&r);
        decode_frame(&luma, side, side, side).unwrap()
    };
    // Four flipped modules: how many of 40 drawings must still be read. With
    // rqrr 0.11 it is 24, 31, 35 and 37.
    let least = [("digits", 20), ("address", 26), ("ur-part", 30), ("descriptor", 32)];
    for ((name, data, rows), (least_name, least)) in stored_codes().into_iter().zip(least) {
        assert_eq!(name, least_name);
        let repaired = (0..40)
            .filter(|_| read_damaged(&rows, 4).iter().any(|p| p == data.as_bytes()))
            .count();
        assert!(repaired >= least, "{name}: {repaired} of 40");
        // From one flipped module up to about one in six.
        for round in 0..60 {
            read_damaged(&rows, 1 + round * rows.len() * rows.len() / 360);
        }
    }
}

#[test]
fn a_frame_size_from_outside_is_checked_before_reading() {
    assert!(decode_frame(&[0; 16], MAX_SIDE + 1, 1, MAX_SIDE + 1).is_err());
    assert!(decode_frame(&[0; 16], 1, MAX_SIDE + 1, 1).is_err());
    assert!(decode_frame(&[0; 16], u32::MAX, u32::MAX, u32::MAX).is_err());
    assert!(decode_frame(&[0; 16], 4, 4, 3).is_err());
    assert!(decode_frame(&[0; 15], 4, 4, 4).is_err());
    assert!(decode_frame(&[0; 16], 4, 4, 4).unwrap().is_empty());
}
