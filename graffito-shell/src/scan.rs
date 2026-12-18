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
    /// asks for `FLAG_SECURE`. Not routed by this unit (see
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
    use crate::app::util::{extract_descriptor, normalize_addr};
    use crate::app::State;
    use crate::{ContactsAction, Effect, FundingWalletScreenAction, UiAction};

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
        parts: Vec<String>,
        psbt: app_core::ur::PsbtUrDecoder,
    }

    fn is_ur(t: &str) -> bool {
        t.len() >= 3 && t[..3].eq_ignore_ascii_case("ur:")
    }

    impl ScanRouter {
        pub fn new(purpose: ScanPurpose) -> Self {
            Self { purpose, account: Default::default(), parts: Vec::new(), psbt: Default::default() }
        }

        pub fn purpose(&self) -> ScanPurpose {
            self.purpose
        }

        /// Route one decoded QR payload. `Err` is a reason the scan cannot
        /// complete at all (a purpose with no routing yet).
        pub fn feed(&mut self, payload: &[u8]) -> Result<Fed, String> {
            let text = String::from_utf8_lossy(payload);
            let t = text.trim();
            if t.is_empty() {
                return Ok(Fed::Continue(self.progress()));
            }
            match self.purpose {
                // Key material is a separate, reviewed unit.
                ScanPurpose::ImportKey => Err("key scan is not routed here".into()),
                ScanPurpose::Contact => Ok(Fed::Done(Outcome::Contact(normalize_addr(t)))),
                ScanPurpose::Change => Ok(Fed::Done(Outcome::Change(normalize_addr(t)))),
                ScanPurpose::Funding => {
                    // An account export can span several QR frames; a plain
                    // descriptor/xpub completes on the first.
                    if is_ur(t) {
                        let complete = self.account.receive(t).unwrap_or(false);
                        self.parts.push(t.to_string());
                        if complete {
                            Ok(Fed::Done(Outcome::FundingUr(self.parts.join(" "))))
                        } else {
                            Ok(Fed::Continue(self.account.progress()))
                        }
                    } else {
                        Ok(Fed::Done(Outcome::FundingDescriptor(extract_descriptor(t))))
                    }
                }
                ScanPurpose::SignedPsbt => {
                    if is_ur(t) {
                        let _ = self.psbt.receive(t);
                        if self.psbt.is_complete() {
                            match self.psbt.psbt_bytes() {
                                Ok(b) => Ok(Fed::Done(Outcome::Psbt(hex::encode(b)))),
                                // A complete sequence of the wrong UR type.
                                Err(_) => Ok(Fed::Continue(0.0)),
                            }
                        } else {
                            Ok(Fed::Continue(self.psbt.progress()))
                        }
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

    impl Outcome {
        /// The action a completed scan hands the shell.
        pub fn into_action(self) -> crate::Action {
            match self {
                Outcome::Contact(a) => ContactsAction::PickContact(a).into(),
                Outcome::Change(_) => UiAction::ComposeChanged.into(),
                Outcome::FundingUr(ur) => UiAction::FundingImportUr(ur).into(),
                Outcome::FundingDescriptor(d) => FundingWalletScreenAction::FundingChanged(d).into(),
                Outcome::Psbt(text) => UiAction::PsbtLoaded(text).into(),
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
    fn empty_payload_continues_and_import_key_routes_nowhere() {
        let mut r = ScanRouter::new(ScanPurpose::Contact);
        assert!(matches!(r.feed(b"  "), Ok(Fed::Continue(_))));
        assert!(ScanRouter::new(ScanPurpose::ImportKey).feed(b"x").is_err());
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

    #[test]
    fn funding_account_ur_joins_every_part() {
        let payload: Vec<u8> = (0..500u32).map(|i| (i * 13 % 255) as u8).collect();
        let parts = app_core::ur::encode_ur("crypto-account", &payload, 100);
        assert!(parts.len() >= 3);
        let mut r = ScanRouter::new(ScanPurpose::Funding);
        let mut out = None;
        for p in &parts {
            if let Fed::Done(o) = r.feed(p.as_bytes()).ok().unwrap() {
                out = Some(o);
            }
        }
        match out.expect("completed") {
            Outcome::FundingUr(s) => assert_eq!(s, parts.join(" ")),
            _ => panic!(),
        }
    }
}
