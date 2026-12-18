//! Scanner tests: QR images made with the `qrcode` crate are fed to
//! `ScanSession::push_frame`, in fixture mode (the result is recorded as an
//! action) and in real mode (the result lands in the shell).

use super::*;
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
    assert_eq!(app.dispatched(), vec![Action::Ui(UiAction::FundingImportUr(parts.join(" ")))]);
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

#[test]
fn a_key_scan_is_not_routed() {
    let mut views = graffito_shell::fixture("scanner-contact").unwrap();
    views.modals.scan_purpose = Some(ScanPurpose::ImportKey);
    views.modals.scan_secure = true;
    let app = GraffitoApp::start(views, true);
    let s = app.scan_session();
    assert!(matches!(push(&s, ADDR.as_bytes(), 0), ScanStep::Failed { .. }));
    assert!(app.dispatched().is_empty());
}
