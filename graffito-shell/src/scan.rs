//! QR scanning: what each scan is FOR, and what a decoded payload does.
//!
//! The camera and the QR decode belong to the native layer's bridge
//! (`graffito-ffi`'s `ScanSession`); everything after the decode is shell
//! policy and lives here so every front end routes a scan identically (it is
//! the code the Slint app's per-purpose scan threads used to carry).
//!
//! The decoded text never crosses back to the native layer: a [`ScanRouter`]
//! consumes payloads and, when a scan completes, hands back an [`Outcome`]
//! that the shell applies to its own state.

/// What a scan is for. One value per `*Scan` action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum ScanPurpose {
    /// A key or SeedQR for the import screen. Secret material: the screen
    /// asks for `FLAG_SECURE`, the decoded value moves as a [`crate::Secret`]
    /// and the `cb:` line names no length (see
    /// `docs/plans/native-ui-contracts.md`, "Contract additions (scanner)").
    ImportKey,
    /// A recipient address for the contacts picker.
    Contact,
    /// A custom change address for Compose.
    Change,
    /// A funding-wallet descriptor, xpub or account UR.
    Funding,
    /// A signed PSBT (single QR or animated `crypto-psbt`).
    SignedPsbt,
}

impl ScanPurpose {
    /// The overlay hint (the Slint app's strings).
    pub fn hint(self) -> &'static str {
        match self {
            ScanPurpose::ImportKey => "Point your key or SeedQR at the camera",
            ScanPurpose::Contact => "Point the recipient's address QR at the camera",
            ScanPurpose::Change => "Point the change address QR at the camera",
            ScanPurpose::Funding => "Point the external wallet's QR at the camera",
            ScanPurpose::SignedPsbt => "Point the signed-transaction QR at the camera",
        }
    }

    /// True when the scanned content is secret (the screen is hidden from
    /// screenshots meanwhile). Only a key scan.
    pub fn secure(self) -> bool {
        matches!(self, ScanPurpose::ImportKey)
    }

    /// Lower-case name for the `cb:` log.
    pub fn log_name(self) -> &'static str {
        match self {
            ScanPurpose::ImportKey => "import-key",
            ScanPurpose::Contact => "contact",
            ScanPurpose::Change => "change",
            ScanPurpose::Funding => "funding",
            ScanPurpose::SignedPsbt => "signed-psbt",
        }
    }
}

#[cfg(feature = "app")]
pub use routing::*;

#[cfg(feature = "app")]
mod routing {
    use super::ScanPurpose;
    use crate::app::util::{extract_descriptor, is_ur, normalize_addr};
    use crate::app::State;
    use crate::copy::IMPORT_SCAN_UNREADABLE;
    use crate::{ContactsAction, Effect, FundingWalletScreenAction, ImportKeyAction, Secret, UiAction};

    /// What a completed scan asks the shell to do. Holds decoded text, so it
    /// has no `Debug`; the shell consumes it with [`Outcome::apply`].
    pub enum Outcome {
        /// An address for the contacts picker.
        Contact(String),
        /// A change address for Compose.
        Change(String),
        /// A funding account UR: every part, space-joined.
        FundingUr(String),
        /// A funding descriptor or xpub (not a UR).
        FundingDescriptor(String),
        /// A signed PSBT, hex (or whatever a single non-UR QR carried).
        Psbt(String),
        /// Key material for the import screen, exactly what a paste would
        /// carry: a SeedQR as its mnemonic, else the QR's text, trimmed.
        ImportKey(Secret),
        /// A key scan read a QR code with no key text in it.
        ImportUnreadable,
    }

    /// One payload's effect on a scan in progress.
    pub enum Fed {
        /// Keep scanning; the fraction of an animated UR reassembled so far
        /// (0 for scans that have no parts).
        Continue(f32),
        /// The scan is complete.
        Done(Outcome),
    }

    /// Per-scan decoder state (the animated-UR reassemblers).
    pub struct ScanRouter {
        purpose: ScanPurpose,
        account: app_core::ur::UrDecoder,
        psbt: app_core::ur::PsbtUrDecoder,
    }

    impl ScanRouter {
        pub fn new(purpose: ScanPurpose) -> Self {
            Self { purpose, account: app_core::ur::UrDecoder::for_accounts(), psbt: Default::default() }
        }

        pub fn purpose(&self) -> ScanPurpose {
            self.purpose
        }

        /// Route one decoded QR payload. `Err` is a reason the scan cannot
        /// complete at all (a purpose with no routing yet).
        pub fn feed(&mut self, payload: &[u8]) -> Result<Fed, String> {
            // Before the lossy conversion below: a compact SeedQR is binary,
            // and a key must not be copied into a plain `String`.
            if self.purpose == ScanPurpose::ImportKey {
                return Ok(Fed::Done(import_key(payload)));
            }
            let text = String::from_utf8_lossy(payload);
            let t = text.trim();
            if t.is_empty() {
                return Ok(Fed::Continue(self.progress()));
            }
            match self.purpose {
                ScanPurpose::ImportKey => unreachable!("routed above"),
                ScanPurpose::Contact => Ok(Fed::Done(Outcome::Contact(normalize_addr(t)))),
                ScanPurpose::Change => Ok(Fed::Done(Outcome::Change(normalize_addr(t)))),
                ScanPurpose::Funding => {
                    // An account export can span several QR frames; a plain
                    // descriptor/xpub completes on the first.
                    if is_ur(t) {
                        // A frame that is refused changes nothing.
                        let _ = self.account.receive(t);
                        Ok(match self.account.whole() {
                            Some(ur) => Fed::Done(Outcome::FundingUr(ur)),
                            None => Fed::Continue(self.account.progress()),
                        })
                    } else {
                        Ok(Fed::Done(Outcome::FundingDescriptor(extract_descriptor(t).to_string())))
                    }
                }
                ScanPurpose::SignedPsbt => {
                    if is_ur(t) {
                        // A frame that is refused changes nothing.
                        let _ = self.psbt.receive(t);
                        Ok(match self.psbt.psbt_bytes() {
                            Ok(b) => Fed::Done(Outcome::Psbt(hex::encode(b))),
                            Err(_) => Fed::Continue(self.psbt.progress()),
                        })
                    } else {
                        Ok(Fed::Done(Outcome::Psbt(t.to_string())))
                    }
                }
            }
        }

        fn progress(&self) -> f32 {
            match self.purpose {
                ScanPurpose::Funding => self.account.progress(),
                ScanPurpose::SignedPsbt => self.psbt.progress(),
                _ => 0.0,
            }
        }
    }

    /// A key scan's payload, as the Slint import scan read it
    /// (`src/lib.rs`, `on_import_scan`): a SeedQR (standard digits or compact
    /// entropy bytes, see [`key_scan_mnemonic`]) becomes its mnemonic,
    /// anything else is the QR's text, trimmed. Unlike the Slint path, bytes that are neither a SeedQR nor
    /// UTF-8 are refused instead of written into the field lossily.
    fn import_key(payload: &[u8]) -> Outcome {
        if let Some(m) = key_scan_mnemonic(payload) {
            return Outcome::ImportKey(Secret::from(app_core::identity::mnemonic_phrase(&m)));
        }
        match std::str::from_utf8(payload).map(str::trim) {
            // Borrowed from the payload: the one copy is the `Secret`.
            Ok(t) if !t.is_empty() => Outcome::ImportKey(Secret::from(t)),
            _ => Outcome::ImportUnreadable,
        }
    }

    /// A key scan's SeedQR, if the payload is one. Shared by both front
    /// ends (this router and the Slint `on_import_scan`) so a QR imports the
    /// same way everywhere.
    ///
    /// `seedqr::decode` reads ANY 16/24/32-byte payload as compact entropy,
    /// so a printable text QR of that length (a hex id, a UUID, base64, a
    /// Wi-Fi password) would become a valid phrase over entropy the QR's
    /// author chose, where a paste of the same text is refused. A payload
    /// that is entirely ASCII text (printable 0x20..=0x7E, plus tab, LF and
    /// CR, so `echo 'fifteen-chars!!' | qrencode`'s trailing newline still
    /// reads as text) is therefore never compact: it is routed as text, so
    /// paste validation rejects it. A genuine 12-word compact SeedQR is all
    /// such bytes with probability (98/256)^16, about 2.1e-7, and that user
    /// can still type the words. Non-ASCII UTF-8 text is not covered.
    pub fn key_scan_mnemonic(payload: &[u8]) -> Option<bip39::Mnemonic> {
        let text = payload.iter().all(|&b| (0x20..=0x7e).contains(&b) || matches!(b, b'\t' | b'\n' | b'\r'));
        if text && matches!(payload.len(), 16 | 24 | 32) {
            return None;
        }
        app_core::seedqr::decode(payload).ok()
    }

    impl Outcome {
        /// The action a completed scan hands the shell; `None` when it only
        /// shows a notice ([`Outcome::notice`]).
        pub fn into_action(self) -> Option<crate::Action> {
            Some(match self {
                Outcome::Contact(a) => ContactsAction::PickContact(a).into(),
                Outcome::Change(_) => UiAction::ComposeChanged.into(),
                Outcome::FundingUr(ur) => UiAction::FundingImportUr(ur).into(),
                Outcome::FundingDescriptor(d) => FundingWalletScreenAction::FundingChanged(d).into(),
                Outcome::Psbt(text) => UiAction::PsbtLoaded(text).into(),
                Outcome::ImportKey(k) => ImportKeyAction::ImportChanged(k).into(),
                Outcome::ImportUnreadable => return None,
            })
        }

        /// The import screen's notice this outcome sets, if any.
        pub fn notice(&self) -> Option<&'static str> {
            match self {
                Outcome::ImportUnreadable => Some(IMPORT_SCAN_UNREADABLE),
                _ => None,
            }
        }

        /// Apply on the shell thread: close the scan overlay, set the view
        /// fields the Slint handler set, and queue the follow-up action.
        pub fn apply(self, s: &mut State) {
            s.view.ui.scanning = false;
            s.view.modals.scan_purpose = None;
            match self {
                Outcome::Contact(a) => {
                    // Prefill so a failed validation leaves it editable, then
                    // pick directly: a valid scan goes straight to Compose.
                    s.view.ui.contact_input = a.clone();
                    s.effects.push(Effect::Invoke(ContactsAction::PickContact(a).into()));
                }
                Outcome::Change(a) => {
                    s.view.ui.change_address = a;
                    s.view.ui.change_expanded = true;
                    s.effects.push(Effect::Invoke(UiAction::ComposeChanged.into()));
                }
                Outcome::FundingUr(ur) => {
                    s.effects.push(Effect::Invoke(UiAction::FundingImportUr(ur).into()));
                }
                Outcome::FundingDescriptor(d) => {
                    s.view.funding_wallet_screen.funding_descriptor = d.clone();
                    s.effects.push(Effect::Invoke(FundingWalletScreenAction::FundingChanged(d).into()));
                }
                Outcome::Psbt(text) => {
                    s.effects.push(Effect::Invoke(UiAction::PsbtLoaded(text).into()));
                }
                // The paste path (`on_paste_import`): the field's text, then
                // the live detection, deferred so it runs after this job.
                Outcome::ImportKey(k) => {
                    s.view.import_key.import_notice = "".into();
                    s.view.import_key.import_text = k.clone();
                    s.import_arrived = true;
                    s.effects.push(Effect::Invoke(ImportKeyAction::ImportChanged(k).into()));
                }
                Outcome::ImportUnreadable => {
                    s.view.import_key.import_notice = IMPORT_SCAN_UNREADABLE.into();
                }
            }
        }
    }

    impl State {
        /// Open the scan overlay for `purpose` (the Slint `begin_scan`).
        pub fn begin_scan(&mut self, purpose: ScanPurpose) {
            self.view.modals.scan_hint = purpose.hint().into();
            self.view.modals.scan_progress = 0.0;
            self.view.modals.scan_purpose = Some(purpose);
            self.view.modals.scan_secure = purpose.secure();
            self.view.ui.scanning = true;
        }
    }
}

#[cfg(all(test, feature = "app"))]
mod tests {
    use super::*;
    use crate::app::State;
    use crate::{Effect, ImportKeyAction, Secret};

    /// A stub `State` (in-memory host, nothing written: these tests only
    /// open the overlay and apply an outcome).
    fn stub() -> State {
        use std::collections::HashMap;
        State::stub(
            std::sync::Arc::new(crate::TestHost::new()),
            app_core::notes_core::Network::Regtest,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        )
    }

    fn done(f: Result<Fed, String>) -> Outcome {
        match f.ok().expect("routed") {
            Fed::Done(o) => o,
            Fed::Continue(_) => panic!("expected Done"),
        }
    }

    #[test]
    fn contact_and_change_normalise_a_bip21_uri() {
        let mut r = ScanRouter::new(ScanPurpose::Contact);
        match done(r.feed(b"bitcoin:tb1qabc?amount=1")) {
            Outcome::Contact(a) => assert_eq!(a, "tb1qabc"),
            _ => panic!(),
        }
        let mut r = ScanRouter::new(ScanPurpose::Change);
        match done(r.feed(b"  tb1qxyz ")) {
            Outcome::Change(a) => assert_eq!(a, "tb1qxyz"),
            _ => panic!(),
        }
    }

    #[test]
    fn funding_descriptor_passes_through_extraction() {
        let mut r = ScanRouter::new(ScanPurpose::Funding);
        match done(r.feed(br#"{"d":"wpkh([a/1]xpub6/0/*)#abc"}"#)) {
            Outcome::FundingDescriptor(d) => assert_eq!(d, "wpkh([a/1]xpub6/0/*)#abc"),
            _ => panic!(),
        }
    }

    #[test]
    fn empty_payload_continues() {
        let mut r = ScanRouter::new(ScanPurpose::Contact);
        assert!(matches!(r.feed(b"  "), Ok(Fed::Continue(_))));
    }

    // Public test vectors only (BIP-39 / BIP-32 / bitcoin wiki), never a real key.
    const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    const LEGAL: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";

    fn key(payload: &[u8]) -> Secret {
        match done(ScanRouter::new(ScanPurpose::ImportKey).feed(payload)) {
            Outcome::ImportKey(k) => k,
            _ => panic!("expected a key"),
        }
    }

    #[test]
    fn a_key_scan_reads_both_seedqr_forms_as_the_mnemonic() {
        for words in [ABANDON, LEGAL] {
            let m = bip39::Mnemonic::parse(words).unwrap();
            let standard = app_core::seedqr::encode_standard(&m);
            assert!(standard.bytes().all(|b| b.is_ascii_digit()));
            assert_eq!(key(standard.as_bytes()).as_str(), words);
            let compact = app_core::seedqr::encode_compact(&m);
            assert_eq!(compact.len(), 16);
            assert_eq!(key(&compact).as_str(), words);
        }
    }

    #[test]
    fn a_key_scan_passes_text_keys_through_trimmed() {
        let wif = "5HueCGU8rMjxEXxiPuD5BDku4MkFqeZyd4dZ1jvhTVqvbTLvyTJ";
        let xprv = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
        for (raw, want) in [
            (format!("  {ABANDON}\n"), ABANDON),
            (wif.to_string(), wif),
            (format!("{xprv}\r\n"), xprv),
        ] {
            assert_eq!(key(raw.as_bytes()).as_str(), want);
        }
    }

    #[test]
    fn a_key_scan_refuses_an_empty_or_binary_qr_without_a_key() {
        for bad in [&b""[..], b"   ", &[0xff, 0xfe, 0x00, 0x80, 0x81][..]] {
            assert!(matches!(done(ScanRouter::new(ScanPurpose::ImportKey).feed(bad)), Outcome::ImportUnreadable));
        }
        // Any 16 bytes are a valid compact SeedQR; a 17-byte binary blob is
        // not, and is refused rather than written into the field lossily.
        let blob: Vec<u8> = (0..17u8).map(|i| 0x80 | i).collect();
        assert!(matches!(done(ScanRouter::new(ScanPurpose::ImportKey).feed(&blob)), Outcome::ImportUnreadable));
    }

    #[test]
    fn a_printable_text_qr_of_compact_length_is_text_not_a_seedqr() {
        // A 32-char hex id, a 16-char ASCII string and a 24-char base64
        // string: each is 32/16/24 bytes, the compact SeedQR lengths.
        for text in [
            "0123456789abcdef0123456789abcdef",
            "Wifi-Pass_2024!!",
            "QUJDREVGR0hJSktMTU5PUFFS",
        ] {
            assert!(matches!(text.len(), 16 | 24 | 32), "{text}");
            assert!(app_core::seedqr::decode(text.as_bytes()).is_ok(), "the hazard is real: {text}");
            assert!(key_scan_mnemonic(text.as_bytes()).is_none(), "{text}");
            let k = key(text.as_bytes());
            assert_eq!(k.as_str(), text, "routed as the QR's text");
            for net in [app_core::notes_core::Network::Mainnet, app_core::notes_core::Network::Testnet4] {
                assert!(app_core::identity::parse_key_material(k.as_str(), net).is_err(), "{text} is Invalid like a paste");
            }
        }
        // Text with a trailing newline (`echo … | qrencode`), CRLF or a tab
        // is still text: 15 + LF, 22 + CRLF and 31 + TAB land on 16/24/32.
        for text in [
            "fifteen-chars!!\n",
            "twenty-two-characters!\r\n",
            "thirty-one-characters-of-text!!\t",
        ] {
            assert!(matches!(text.len(), 16 | 24 | 32), "{text:?}");
            assert!(app_core::seedqr::decode(text.as_bytes()).is_ok(), "the hazard is real: {text:?}");
            assert!(key_scan_mnemonic(text.as_bytes()).is_none(), "{text:?}");
            let k = key(text.as_bytes());
            assert_eq!(k.as_str(), text.trim(), "routed as the QR's text");
            for net in [app_core::notes_core::Network::Mainnet, app_core::notes_core::Network::Testnet4] {
                assert!(app_core::identity::parse_key_material(k.as_str(), net).is_err(), "{text:?} is Invalid like a paste");
            }
        }
        // Binary entropy (non-printable bytes) is still a compact SeedQR.
        let m = bip39::Mnemonic::parse(LEGAL).unwrap();
        assert_eq!(key(&app_core::seedqr::encode_compact(&m)).as_str(), LEGAL);
        let e32: Vec<u8> = (0..32u8).map(|i| i.wrapping_mul(37) ^ 0x80).collect();
        assert_eq!(key(&e32).as_str(), app_core::seedqr::decode_compact(&e32).unwrap().to_string());
    }

    #[test]
    fn a_scanned_key_lands_in_the_import_field_like_a_paste() {
        let mut s = stub();
        s.begin_scan(ScanPurpose::ImportKey);
        assert!(s.view.modals.scan_secure);
        s.view.import_key.import_notice = crate::copy::IMPORT_CLIPBOARD_EMPTY.into();
        let o = done(ScanRouter::new(ScanPurpose::ImportKey).feed(LEGAL.as_bytes()));
        assert!(o.notice().is_none());
        o.apply(&mut s);
        assert!(!s.view.ui.scanning);
        assert_eq!(s.view.modals.scan_purpose, None);
        assert_eq!(s.view.import_key.import_text.as_str(), LEGAL);
        assert_eq!(s.view.import_key.import_notice, "");
        let invoked: Vec<_> = s.effects.iter().map(|Effect::Invoke(a)| a.clone()).collect();
        assert_eq!(invoked, vec![crate::Action::from(ImportKeyAction::ImportChanged(Secret::from(LEGAL)))]);
    }

    #[test]
    fn a_refused_key_scan_leaves_the_field_and_shows_the_notice() {
        let mut s = stub();
        s.view.import_key.import_text = "abandon".into();
        s.begin_scan(ScanPurpose::ImportKey);
        let o = done(ScanRouter::new(ScanPurpose::ImportKey).feed(&[0xff, 0x00]));
        assert_eq!(o.notice(), Some(crate::copy::IMPORT_SCAN_UNREADABLE));
        o.apply(&mut s);
        assert!(!s.view.ui.scanning);
        assert_eq!(s.view.import_key.import_text.as_str(), "abandon", "field unchanged");
        assert_eq!(s.view.import_key.import_notice, crate::copy::IMPORT_SCAN_UNREADABLE);
        assert!(s.effects.is_empty());
        assert!(done(ScanRouter::new(ScanPurpose::ImportKey).feed(b"")).into_action().is_none());
    }

    #[test]
    fn psbt_ur_reassembles_out_of_order_and_repeated() {
        let psbt: Vec<u8> = (0..600u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut parts = app_core::ur::encode_psbt(&psbt, 120);
        assert!(parts.len() >= 3, "got {} parts", parts.len());
        parts.reverse();
        let mut r = ScanRouter::new(ScanPurpose::SignedPsbt);
        let mut last = 0.0f32;
        let mut out = None;
        for p in parts.iter().chain(parts.iter()) {
            match r.feed(p.as_bytes()).ok().unwrap() {
                Fed::Continue(pr) => {
                    assert!(pr >= last);
                    last = pr;
                }
                Fed::Done(o) => {
                    out = Some(o);
                    break;
                }
            }
        }
        assert!(last > 0.0);
        match out.expect("completed") {
            Outcome::Psbt(h) => assert_eq!(h, hex::encode(&psbt)),
            _ => panic!(),
        }
    }

    /// The wrong code first, whole or in parts, then the right one.
    #[test]
    fn a_scan_goes_on_after_a_code_of_another_type() {
        use app_core::ur::{encode_psbt, encode_ur};
        let (psbt, account) = ([7u8; 300], [9u8; 300]);
        for (whole, purpose) in [
            (true, ScanPurpose::SignedPsbt),
            (false, ScanPurpose::SignedPsbt),
            (true, ScanPurpose::Funding),
            (false, ScanPurpose::Funding),
        ] {
            let mut codes = [encode_psbt(&psbt, 100), encode_ur("crypto-account", &account, 100)];
            if purpose == ScanPurpose::SignedPsbt {
                codes.reverse();
            }
            let [mut wrong, right] = codes;
            if whole {
                let (ty, message) = app_core::ur::decode_ur_string(&wrong.join(" ")).unwrap();
                wrong = encode_ur(&ty, &message, message.len());
                assert_eq!(wrong.len(), 1);
            }
            let mut r = ScanRouter::new(purpose);
            for p in &wrong {
                assert!(matches!(r.feed(p.as_bytes()), Ok(Fed::Continue(p)) if p == 0.0), "{purpose:?}");
            }
            let last = right.iter().map(|p| r.feed(p.as_bytes()).ok().unwrap()).last();
            match last {
                Some(Fed::Done(Outcome::Psbt(h))) => assert_eq!(h, hex::encode(psbt)),
                Some(Fed::Done(Outcome::FundingUr(s))) => {
                    assert_eq!(app_core::ur::decode_ur_string(&s).unwrap().1, account);
                }
                _ => panic!("{purpose:?} did not end"),
            }
        }
    }

    #[test]
    fn funding_account_ur_is_reassembled_without_the_refused_frames() {
        let payload: Vec<u8> = (0..500u32).map(|i| (i * 13 % 255) as u8).collect();
        let parts = app_core::ur::encode_ur("crypto-account", &payload, 100);
        assert!(parts.len() >= 3);
        let mut r = ScanRouter::new(ScanPurpose::Funding);
        let mut out = None;
        let other = app_core::ur::encode_ur("crypto-hdkey", &payload[1..], 100);
        for p in &parts {
            // Not a part, a cut one, and one of another code; then ours, twice.
            for refused in ["ur:crypto-account/1-x/aa", &p[..p.len() - 2]] {
                assert!(matches!(r.feed(refused.as_bytes()), Ok(Fed::Continue(_))), "{refused}");
            }
            for p in [p, &other[0], p] {
                if let Fed::Done(o) = r.feed(p.as_bytes()).ok().unwrap() {
                    out = Some(o);
                }
            }
        }
        match out.expect("completed") {
            Outcome::FundingUr(s) => {
                assert_eq!(app_core::ur::decode_ur_string(&s).unwrap(), ("crypto-account".to_string(), payload));
            }
            _ => panic!(),
        }
    }
}
