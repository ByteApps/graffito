//! Animated `crypto-psbt` UR (BCR-2020-006) framing for QR export/import.
//!
//! Uses `foundation-ur` — the exact multipart-UR codec the KeyOS system QR
//! scanner runs — so frames we render are byte-for-byte reassemblable by the
//! Prime app (and, being spec `crypto-psbt`, by Sparrow etc.).
//!
//! Per BCR-2020-006 a `crypto-psbt` UR message is a **CBOR byte string** that
//! wraps the serialized PSBT — NOT the raw PSBT bytes. `foundation-ur` is a
//! raw-payload codec (it byteword-encodes whatever bytes it's given, no CBOR
//! layer), so we add/remove that CBOR bstr wrapper ourselves. This is exactly
//! what the Passport firmware does on both sides (`minicbor` ByteVec on export,
//! `UrValue::from_ur` on import — verified in gui-app-bitcoin), so our QRs
//! interoperate with the stock Bitcoin Wallet and other UR wallets.

use ciborium::value::Value;
use foundation_ur::bytewords::{self, Style};
use foundation_ur::fountain::decoder::Limits;
use foundation_ur::{Decoder, Encoder, UR};

use crate::Error;

/// The UR type for a PSBT (BCR-2020-006).
pub const PSBT_UR_TYPE: &str = "crypto-psbt";

/// Longest message a scan may claim to carry, in bytes.
const MAX_MESSAGE_LEN: usize = 16 * 1024 * 1024;
/// Most parts a message may claim to have. The work per mixed part and the
/// memory of the kept ones grow with it; at 400 bytes a part, this still
/// carries a message of 800 kB.
const MAX_PARTS: usize = 2 * 1024;
/// Mixed parts kept while waiting for more. A camera that comes in after the
/// first round sees mixed parts only, and needs about as many as the message
/// has parts: with the library's own 128, a code of 200 parts can stay unread.
const MAX_MIXED_PARTS: usize = 1024;

/// A decoder with the limits above. Every UR string comes from outside (a
/// camera, a paste, a file), so what we refuse is stated here and does not
/// move with a library update.
fn new_decoder() -> Decoder {
    let mut dec = Decoder::default();
    dec.set_max_message_len(MAX_MESSAGE_LEN);
    dec.set_limits(Limits {
        max_sequence_count: MAX_PARTS,
        max_mixed_parts: MAX_MIXED_PARTS,
        // One new part can solve every kept one at once.
        max_queued_parts: MAX_MIXED_PARTS + 1,
    });
    dec
}

/// Give one part of a UR (in lower case) to `dec`. A UR without part numbers
/// (`ur:type/data`) is the whole message, so it goes in as part 1 of 1 and
/// meets the same limits and the same check of the type. A type that is not in
/// `types` never reaches `dec`, which keeps to the type of its first part.
fn receive_part(dec: &mut Decoder, part: &str, types: Option<&[&str]>) -> Result<(), Error> {
    fn refused(e: impl std::fmt::Debug) -> Error {
        Error::Ur(format!("receive: {e:?}"))
    }
    let ur = UR::parse(part).map_err(|e| Error::Ur(format!("parse: {e:?}")))?;
    if let Some(types) = types.filter(|t| !t.contains(&ur.as_type())) {
        return Err(Error::Ur(format!("UR type {}, expected {}", ur.as_type(), types.join(" or "))));
    }
    match ur {
        UR::SinglePart { ur_type, message } => {
            // The length first: nothing is kept of a message that is too long.
            let len = bytewords::validate(message, Style::Minimal).map_err(refused)?;
            if ur_type.is_empty() || len == 0 || len > MAX_MESSAGE_LEN {
                return Err(Error::Ur(format!("receive: no type, or a message of {len} bytes")));
            }
            let message = bytewords::decode(message, Style::Minimal).map_err(refused)?;
            let mut whole = Encoder::new();
            whole.start(ur_type, &message, len);
            dec.receive(whole.next_part()).map_err(refused)
        }
        ur => dec.receive(ur).map_err(refused),
    }
}

/// Encode serialized PSBT bytes into animated UR fragments — one per QR frame.
/// `max_fragment` bounds each fragment's payload size (tune to QR capacity).
/// A small PSBT yields a single fragment (`ur:crypto-psbt/<bytewords>`); a
/// large one yields a `ur:crypto-psbt/<i>-<n>/…` sequence.
pub fn encode_psbt(psbt_bytes: &[u8], max_fragment: usize) -> Vec<String> {
    // crypto-psbt = a CBOR byte string wrapping the serialized PSBT.
    let mut cbor = Vec::with_capacity(psbt_bytes.len() + 5);
    ciborium::into_writer(&Value::Bytes(psbt_bytes.to_vec()), &mut cbor).expect("cbor bstr");
    encode_ur(PSBT_UR_TYPE, &cbor, max_fragment)
}

/// Frame an already-encoded UR payload (raw CBOR) into animated UR parts — one
/// per QR frame. Used to emit `crypto-account`/`crypto-output-descriptor`/
/// `crypto-hdkey` test QRs whose CBOR the caller built.
pub fn encode_ur(ur_type: &str, payload: &[u8], max_fragment: usize) -> Vec<String> {
    let mut enc = Encoder::new();
    enc.start(ur_type, payload, max_fragment.max(1));
    let n = enc.sequence_count();
    (0..n).map(|_| enc.next_part().to_string()).collect()
}

/// Unwrap a `crypto-psbt` UR message (a CBOR byte string) to the serialized
/// PSBT. Tolerates an already-unwrapped (raw) message for backward-compat.
fn unwrap_crypto_psbt(msg: Vec<u8>) -> Vec<u8> {
    if msg.starts_with(b"psbt\xff") {
        return msg; // raw PSBT, not CBOR-wrapped
    }
    match ciborium::from_reader::<Value, _>(msg.as_slice()) {
        Ok(Value::Bytes(b)) => b,
        _ => msg,
    }
}

/// Decode a UR string (one part, or whitespace/newline-separated multi-part)
/// into its type and reassembled CBOR message bytes. Used to dispatch account
/// exports (`crypto-account`, `crypto-output-descriptor`, `crypto-hdkey`).
pub fn decode_ur_string(s: &str) -> Result<(String, Vec<u8>), Error> {
    let mut dec = new_decoder();
    for part in s.split_whitespace() {
        let lo = part.to_lowercase();
        if !lo.starts_with("ur:") {
            continue;
        }
        receive_part(&mut dec, &lo, None)?;
        if dec.is_complete() {
            break;
        }
    }
    if !dec.is_complete() {
        return Err(Error::Ur("incomplete UR (scan all frames)".into()));
    }
    let ty = dec.ur_type().ok_or_else(|| Error::Ur("no UR type".into()))?.to_string();
    let msg = dec
        .message()
        .map_err(|e| Error::Ur(format!("message: {e:?}")))?
        .map(<[u8]>::to_vec)
        .ok_or_else(|| Error::Ur("no message".into()))?;
    Ok((ty, msg))
}

/// Incrementally reassembles `crypto-psbt` UR fragments scanned from QR frames.
pub struct PsbtUrDecoder {
    inner: Decoder,
}

impl Default for PsbtUrDecoder {
    fn default() -> Self {
        Self { inner: new_decoder() }
    }
}

impl PsbtUrDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Feed one scanned UR string (case-insensitive). Returns `true` once the
    /// whole sequence has been reassembled. Non-UR / foreign-type strings and
    /// malformed parts return `Err` and change nothing, so the caller can keep
    /// scanning.
    pub fn receive(&mut self, part: &str) -> Result<bool, Error> {
        let lowered = part.trim().to_lowercase();
        if !lowered.starts_with("ur:") {
            return Err(Error::Ur("not a UR string".into()));
        }
        receive_part(&mut self.inner, &lowered, Some(&[PSBT_UR_TYPE]))?;
        Ok(self.inner.is_complete())
    }

    pub fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }

    /// Fraction reassembled so far, for a progress indicator (0.0..=1.0).
    pub fn progress(&self) -> f32 {
        self.inner.estimated_percent_complete() as f32
    }

    /// The reassembled PSBT bytes; an error until the sequence is complete.
    pub fn psbt_bytes(&self) -> Result<Vec<u8>, Error> {
        if !self.inner.is_complete() {
            return Err(Error::Ur("sequence incomplete".into()));
        }
        let msg = self
            .inner
            .message()
            .map_err(|e| Error::Ur(format!("message: {e:?}")))?
            .map(<[u8]>::to_vec)
            .ok_or_else(|| Error::Ur("no message".into()))?;
        Ok(unwrap_crypto_psbt(msg))
    }
}

/// Incremental UR reassembler — feed scanned frame strings until complete. Get
/// the result with [`Self::whole`].
pub struct UrDecoder {
    inner: Decoder,
    /// The types it takes; `None` is any.
    types: Option<&'static [&'static str]>,
}

impl Default for UrDecoder {
    fn default() -> Self {
        Self { inner: new_decoder(), types: None }
    }
}

impl UrDecoder {
    pub fn new() -> Self {
        Self::default()
    }

    /// For the scan of a wallet's account export, which can span several QR
    /// frames: takes only the types that can be read as one.
    pub fn for_accounts() -> Self {
        Self { types: Some(crate::ur_account::ACCOUNT_UR_TYPES), ..Self::default() }
    }

    /// Feed one scanned UR string; returns `true` once fully reassembled.
    /// Non-UR / malformed / foreign-type frames return `Err` so the caller keeps scanning.
    pub fn receive(&mut self, part: &str) -> Result<bool, Error> {
        let lo = part.trim().to_lowercase();
        if !lo.starts_with("ur:") {
            return Err(Error::Ur("not a UR string".into()));
        }
        receive_part(&mut self.inner, &lo, self.types)?;
        Ok(self.inner.is_complete())
    }

    pub fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }

    /// Fraction reassembled so far, for a progress indicator (0.0..=1.0).
    pub fn progress(&self) -> f32 {
        self.inner.estimated_percent_complete() as f32
    }

    /// The reassembled message as a UR of one part, for [`decode_ur_string`];
    /// `None` until it is complete. So a scan keeps no list of its frames, and
    /// a frame that was refused has no part in the result.
    pub fn whole(&self) -> Option<String> {
        let message = self.inner.message().ok()??;
        encode_ur(self.inner.ur_type()?, message, message.len()).pop()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use foundation_ur::fountain::part::Part;

    fn roundtrip(bytes: &[u8], frag: usize) {
        let frames = encode_psbt(bytes, frag);
        assert!(!frames.is_empty());
        assert!(frames.iter().all(|f| f.to_lowercase().starts_with("ur:crypto-psbt/")));
        let mut dec = PsbtUrDecoder::new();
        let mut done = false;
        for f in &frames {
            done = dec.receive(f).unwrap();
            if done {
                break;
            }
        }
        assert!(done && dec.is_complete());
        assert_eq!(dec.psbt_bytes().unwrap(), bytes);
    }

    #[test]
    fn crypto_psbt_message_is_cbor_wrapped() {
        // Interop contract with the Passport (and Sparrow etc.): the on-wire
        // UR message is a CBOR byte string wrapping the PSBT (BCR-2020-006), the
        // shape `UrValue::from_ur("crypto-psbt", ..)` decodes — not the raw PSBT.
        let psbt = b"psbt\xff\x01\x02\x03";
        let frames = encode_psbt(psbt, 400);
        let (ty, msg) = decode_ur_string(&frames.join(" ")).unwrap();
        assert_eq!(ty, "crypto-psbt");
        match ciborium::from_reader::<Value, _>(msg.as_slice()).unwrap() {
            Value::Bytes(b) => assert_eq!(b, psbt),
            other => panic!("expected CBOR bstr, got {other:?}"),
        }
    }

    #[test]
    fn tolerates_unwrapped_legacy_message() {
        // A raw (non-CBOR) PSBT message still decodes, for backward-compat.
        let psbt = b"psbt\xff\xaa\xbb".to_vec();
        assert_eq!(unwrap_crypto_psbt(psbt.clone()), psbt);
    }

    #[test]
    fn single_and_multi_frame_roundtrip() {
        // Small payload → single frame.
        roundtrip(&[0x70, 0x73, 0x62, 0x74, 0xff, 1, 2, 3, 4], 200);
        // Larger payload with a small fragment size → animated multi-frame.
        let big: Vec<u8> = (0..600u32).map(|i| (i * 7 % 251) as u8).collect();
        let frames = encode_psbt(&big, 50);
        assert!(frames.len() > 1, "expected an animated sequence");
        roundtrip(&big, 50);
    }

    #[test]
    fn rejects_non_ur_and_incomplete() {
        let mut dec = PsbtUrDecoder::new();
        assert!(dec.receive("hello").is_err());
        assert!(dec.psbt_bytes().is_err()); // nothing received yet
    }

    /// One part as text, with any numbers in its header.
    fn forged(sequence: u32, sequence_count: u32, message_length: usize, data: &[u8]) -> String {
        let fragment = Part { sequence, sequence_count, message_length, checksum: 0, data };
        UR::MultiPartDeserialized { ur_type: PSBT_UR_TYPE, fragment }.to_string()
    }

    /// Every way in refuses `part`, and a scan that saw it still completes.
    fn refused(part: &str) {
        assert!(UrDecoder::new().receive(part).is_err(), "{part}");
        assert!(decode_ur_string(part).is_err(), "{part}");
        let mut dec = PsbtUrDecoder::new();
        assert!(dec.receive(part).is_err(), "{part}");
        assert_eq!(dec.progress(), 0.0);
        let psbt = [b"psbt\xff".as_slice(), &[7; 90]].concat();
        for good in encode_psbt(&psbt, 30) {
            let _ = dec.receive(part);
            dec.receive(&good).unwrap();
        }
        assert_eq!(dec.psbt_bytes().unwrap(), psbt);
    }

    #[test]
    fn a_part_that_claims_too_much_is_refused() {
        let parts = MAX_PARTS as u32;
        refused(&forged(1, parts + 1, 100, &[1]));
        refused(&forged(1, u32::MAX, 100, &[1; 100]));
        // Two parts of just over half the limit each.
        let half = vec![1; MAX_MESSAGE_LEN / 2 + 1];
        let part = forged(1, 2, half.len() * 2, &half);
        assert!(UrDecoder::new().receive(&part).is_err());
        // The limits themselves are allowed.
        let part = forged(1, parts, parts as usize, &[1]);
        assert_eq!(UrDecoder::new().receive(&part), Ok(false));
        let full = vec![1; MAX_MESSAGE_LEN / parts as usize + 1];
        let part = forged(1, parts, MAX_MESSAGE_LEN, &full[1..]);
        assert_eq!(UrDecoder::new().receive(&part), Ok(false));
        refused(&forged(1, parts, MAX_MESSAGE_LEN + 1, &full));
    }

    #[test]
    fn a_part_that_contradicts_itself_is_refused() {
        refused(&forged(1, 1, 100, &[1; 10])); // a message longer than its parts
        refused(&forged(1, 1, 5, &[1; 10])); // and shorter
        refused(&forged(0, 1, 10, &[1; 10]));
        refused(&forged(1, 0, 10, &[1; 10]));
        refused(&forged(1, 1, 0, &[]));
        // The numbers in the path are not the ones inside.
        let part = forged(1, 3, 30, &[1; 10]);
        refused(&part.replace("/1-3/", "/1-1/"));
        refused(&part.replace("/1-3/", "/2-3/"));
    }

    fn single(ur_type: &str, message: &[u8]) -> String {
        UR::new(ur_type, message).to_string()
    }

    /// `ur:type/data`, without part numbers.
    #[test]
    fn a_ur_without_part_numbers_is_read_everywhere() {
        let psbt = [b"psbt\xff".as_slice(), &[7; 90]].concat();
        let mut cbor = Vec::new();
        ciborium::into_writer(&Value::Bytes(psbt.clone()), &mut cbor).unwrap();
        let part = single(PSBT_UR_TYPE, &cbor);
        assert_eq!(part.matches('/').count(), 1);
        for part in [part.clone(), part.to_uppercase()] {
            assert_eq!(decode_ur_string(&part).unwrap(), (PSBT_UR_TYPE.to_string(), cbor.clone()));
            let mut dec = PsbtUrDecoder::new();
            assert_eq!((dec.receive(&part), dec.progress()), (Ok(true), 1.0));
            assert_eq!(dec.psbt_bytes().unwrap(), psbt);
            let mut dec = UrDecoder::new();
            assert_eq!(dec.receive(&part), Ok(true));
            assert_eq!(decode_ur_string(&dec.whole().unwrap()).unwrap().1, cbor);
        }
    }

    /// Whole or in parts, a code of another type leaves the scan as it was.
    #[test]
    fn a_code_of_another_type_does_not_stop_a_scan() {
        let psbt = [b"psbt\xff".as_slice(), &[7; 90]].concat();
        let account = |frag| encode_ur("crypto-account", &[9; 90], frag);
        assert!(account(30).len() > 1);
        for other in [vec![single("crypto-account", &[9; 90])], account(90), account(30)] {
            let mut dec = PsbtUrDecoder::new();
            for part in &other {
                let e = Error::Ur("UR type crypto-account, expected crypto-psbt".into());
                assert_eq!(dec.receive(part), Err(e));
            }
            assert!(!dec.is_complete() && dec.progress() == 0.0);
            for part in encode_psbt(&psbt, 30) {
                dec.receive(&part).unwrap();
            }
            assert_eq!(dec.psbt_bytes().unwrap(), psbt);
        }
        for other in [vec![single(PSBT_UR_TYPE, &psbt)], encode_psbt(&psbt, 30)] {
            let mut dec = UrDecoder::for_accounts();
            assert!(other.iter().all(|part| dec.receive(part).is_err()));
            for part in account(30) {
                dec.receive(&part).unwrap();
            }
            assert_eq!(decode_ur_string(&dec.whole().unwrap()).unwrap().0, "crypto-account");
        }
    }

    /// The account scan takes exactly what the reader of an export knows.
    #[test]
    fn the_account_types_are_the_ones_that_are_read() {
        let read = |t: &str| crate::ur_account::descriptors_from_ur(t, &[0xa0], notes_core::Network::Regtest);
        let unknown = |t: &str| matches!(read(t), Err(Error::Ur(e)) if e.starts_with("unsupported UR type"));
        assert!(crate::ur_account::ACCOUNT_UR_TYPES.iter().all(|t| !unknown(t)));
        assert!(unknown(PSBT_UR_TYPE) && unknown("bytes"));
        // Every name in the reader's own match is in the list.
        let source = include_str!("ur_account.rs");
        let arms = source.split("match ur_type {").nth(1).unwrap().split("other =>").next().unwrap();
        let names = arms.lines().filter(|l| l.contains("=>")).flat_map(|l| l.split("=>").next().unwrap().split('"').skip(1).step_by(2));
        let names: Vec<&str> = names.collect();
        assert_eq!(names, crate::ur_account::ACCOUNT_UR_TYPES);
    }

    #[test]
    fn a_ur_without_part_numbers_meets_the_same_limits() {
        let mut long = vec![1; MAX_MESSAGE_LEN + 1];
        assert!(UrDecoder::new().receive(&single("bytes", &long)).is_err());
        long.pop();
        assert_eq!(UrDecoder::new().receive(&single("bytes", &long)), Ok(true));
        // No data, no type, a wrong checksum, half a word.
        let good = single(PSBT_UR_TYPE, &[1, 2, 3]);
        let (head, words) = good.split_once('/').unwrap();
        refused(&single(PSBT_UR_TYPE, &[]));
        refused(&format!("{head}/"));
        refused(&format!("ur:/{words}"));
        refused(&format!("{head}/{}", &words[2..]));
        refused(&good[..good.len() - 1]);
    }

    /// Seen between the parts of another code, it does not take its place.
    #[test]
    fn a_ur_without_part_numbers_does_not_end_another_scan() {
        let message = [9; 90];
        let parts = encode_ur("bytes", &message, 30);
        let mut dec = UrDecoder::new();
        dec.receive(&parts[0]).unwrap();
        assert!(dec.receive(&single("bytes", &[1, 2, 3])).is_err());
        assert!(dec.receive(&single("crypto-account", &message)).is_err());
        assert!(!dec.is_complete() && dec.whole().is_none());
        for part in &parts[1..] {
            dec.receive(part).unwrap();
        }
        assert_eq!(decode_ur_string(&dec.whole().unwrap()).unwrap(), ("bytes".to_string(), message.to_vec()));
    }

    /// 400 parts, and the camera came in after the first round.
    #[test]
    fn a_long_code_is_read_from_mixed_parts_alone() {
        let msg: Vec<u8> = (0..4000u32).map(|i| (i * i % 253) as u8).collect();
        let mut enc = Encoder::new();
        enc.start("bytes", &msg, 10);
        let n = enc.sequence_count();
        assert_eq!(n, 400);
        let mut dec = UrDecoder::new();
        for i in 0..4 * n {
            let part = enc.next_part().to_string();
            if i >= n && dec.receive(&part).unwrap() {
                assert_eq!(dec.inner.message().unwrap(), Some(msg.as_slice()));
                return;
            }
        }
        panic!("not read after {} parts", 3 * n);
    }
}
