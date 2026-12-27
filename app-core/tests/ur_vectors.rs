//! The animated-QR format, held against strings that foundation-ur 0.4.0
//! wrote (`fixtures/ur-vectors.txt`). A library update must write the same
//! parts, or a signer device sees another format, and must read the old ones.

use app_core::ur::{decode_ur_string, encode_psbt, PsbtUrDecoder, UrDecoder};
use foundation_ur::Encoder;

const VECTORS: &str = include_str!("fixtures/ur-vectors.txt");

fn lines(case: &str) -> Vec<String> {
    let found: Vec<String> = VECTORS
        .lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(c, _)| *c == case)
        .map(|(_, s)| s.to_string())
        .collect();
    assert!(!found.is_empty(), "no vectors for {case}");
    found
}

/// The PSBT-like message of a vector: the magic, then `n` bytes.
fn message(n: u32) -> Vec<u8> {
    let mut v = b"psbt\xff".to_vec();
    v.extend((0..n).map(|i| (i * 7 % 251) as u8));
    v
}

/// Feed `parts` until complete; the PSBT if it completed.
fn read(parts: impl IntoIterator<Item = String>) -> Option<Vec<u8>> {
    let mut dec = PsbtUrDecoder::new();
    for p in parts {
        if dec.receive(&p).expect("a good part") {
            return Some(dec.psbt_bytes().unwrap());
        }
    }
    None
}

#[test]
fn the_parts_we_write_are_byte_for_byte_the_old_ones() {
    assert_eq!(encode_psbt(&message(40), 200), lines("single"));
    assert_eq!(encode_psbt(&message(595), 50), lines("multi"));

    // What comes after the first round, as a device repeats it: mixed parts.
    let (_, cbor) = decode_ur_string(&lines("multi").join(" ")).unwrap();
    let mut enc = Encoder::new();
    enc.start("crypto-psbt", &cbor, 50);
    for want in lines("multi").into_iter().chain(lines("multi-mixed")) {
        assert_eq!(enc.next_part().to_string(), want);
    }
}

#[test]
fn the_old_parts_are_read() {
    assert_eq!(read(lines("single")).unwrap(), message(40));
    assert_eq!(read(lines("multi")).unwrap(), message(595));
    // As a QR code carries them: upper case.
    assert_eq!(
        read(lines("multi").iter().map(|s| s.to_uppercase())).unwrap(),
        message(595)
    );
    // The account import joins the parts into one text.
    assert_eq!(
        decode_ur_string(&lines("multi").join("\n")).unwrap().0,
        "crypto-psbt"
    );
}

#[test]
fn the_old_mixed_parts_alone_or_with_gaps_are_read() {
    // The camera came in after the first round.
    assert_eq!(read(lines("multi-mixed")).unwrap(), message(595));
    // Every third frame was missed.
    let gaps = lines("multi").into_iter().chain(lines("multi-mixed"));
    let gaps = gaps.enumerate().filter(|(i, _)| i % 3 != 0).map(|(_, s)| s);
    assert_eq!(read(gaps).unwrap(), message(595));
}

#[test]
fn the_progress_never_falls() {
    let mut dec = UrDecoder::new();
    let mut last = dec.progress();
    let mut before_the_end = last;
    assert_eq!(last, 0.0);
    for p in lines("multi") {
        dec.receive(&p).unwrap();
        assert!(dec.progress() >= last && dec.progress() > 0.0);
        last = dec.progress();
        if !dec.is_complete() {
            before_the_end = last;
        }
    }
    assert!(dec.is_complete() && last <= 1.0);
    // A fraction of the whole, not a hundredth of it.
    assert!(before_the_end > 0.5, "{before_the_end}");
}
