//! Scanned bundles compressed by miniz_oxide 0.8.9 and by zlib (which the
//! companion page's `CompressionStream` runs) must stay readable after a
//! library update. Nothing compares or hashes compressed bytes, so what a new
//! version writes may differ; what it reads may not.

use notes_core::bundle::{decode_scanned, SyncBundle, SCAN_MAGIC};

const JSON: &str = r#"{"network":"regtest","tip_height":7,"utxos":[{"txid":"0000000000000000000000000000000000000000000000000000000000000009","vout":0,"value":546},{"txid":"000000000000000000000000000000000000000001234567890abcdef1234570","vout":1,"value":1546},{"txid":"000000000000000000000000000000000000000002468acf121579bde2468ad7","vout":2,"value":2546},{"txid":"00000000000000000000000000000000000000000369d0369b20369cd369d03e","vout":0,"value":3546},{"txid":"0000000000000000000000000000000000000000048d159e242af37bc48d15a5","vout":1,"value":4546},{"txid":"000000000000000000000000000000000000000005b05b05ad35b05ab5b05b0c","vout":2,"value":5546}],"feerate":1.5,"notes":["hello hello hello hello hello hello hello hello hello hello hello hello hello hello hello hello hello hello hello hello "]}"#;

/// `JSON` from miniz_oxide 0.8.9, level 6 (one block with its own code tables).
const FROM_MINIZ_0_8: &str = concat!(
    "bd925b0ac2301045b722f31da479354db72222794c6db118a9a90ae2de4d23f4ab3f5630849b5c0873c29d79c219e33d",
    "0c27a861c063c46b0402b1bb1c5aec8e6d845a1118e3235ca1de3d213e3a9f5e16bf2d9d10b730a6e245ba987e44a8a5",
    "285fe47b00655cc85255ba30d6796cb257c50ca03380ae24305156c6a5c2542a6d3d66efd54c603381ad24f052fb492c",
    "9bd4f98fc78590f84a82a83c953a7d9d99862bebb237722125b192206ddec6f37cd88f770b29c989b027d0200e264e8d",
    "d94a02e790462f8d18b4d8f761f37f85fdeb0d",
);

/// `JSON` from zlib, level 6, raw deflate.
const FROM_ZLIB: &str = concat!(
    "bd92cb0ac23010457f45661da479354d7f4544f298da6231525315c47f378dd055375630843bb910e6849b79c219e33d",
    "0c27a861c063c46b0402b1bb1c5aec8e6d845a1118e3235ca1de3d213e3a9f6e16bf2d9d10b730a6e6453a987e44a8a5",
    "285fe47b00655cc85255ba30d6796cb257c50ca03380ae24305156c6a5c6542a6d3d66efd54c603381ad24f052fb492c",
    "9bd4f98fc78590f84a82a83c953a3d9d99862bebb237722125b192206ddec6f35cecc7bb8594e444d81368100713a78f",
    "d94a02e790462f8d18b4d8f761f37f85fdeb0d",
);

/// 400 times `{` from miniz_oxide 0.8.9: a distance table with a single code,
/// the edge case of the table check.
const ONE_DISTANCE_CODE: &str = "edc0310100000040b0e0caabe1305889";

fn scanned(deflated: &str) -> Vec<u8> {
    [SCAN_MAGIC.as_slice(), &hex::decode(deflated).unwrap()].concat()
}

#[test]
fn old_compressed_bundles_are_read() {
    assert_eq!(decode_scanned(&scanned(FROM_MINIZ_0_8)).unwrap(), JSON);
    assert_eq!(decode_scanned(&scanned(FROM_ZLIB)).unwrap(), JSON);
    assert_eq!(
        decode_scanned(&scanned(ONE_DISTANCE_CODE)).unwrap(),
        "{".repeat(400)
    );
    assert_eq!(SyncBundle::from_json(JSON).unwrap().utxos().len(), 6);
}

#[test]
fn a_cut_bundle_is_refused() {
    for stream in [FROM_MINIZ_0_8, FROM_ZLIB] {
        let whole = scanned(stream);
        for n in 0..whole.len() {
            assert!(
                decode_scanned(&whole[..n]).is_err(),
                "{n} of {} bytes",
                whole.len()
            );
        }
    }
}

/// A flipped bit may give another text (deflate has no checksum), never a panic.
#[test]
fn a_damaged_bundle_does_not_panic() {
    let whole = scanned(FROM_MINIZ_0_8);
    let mut refused = 0;
    for bit in SCAN_MAGIC.len() * 8..whole.len() * 8 {
        let mut d = whole.clone();
        d[bit / 8] ^= 1 << (bit % 8);
        refused += decode_scanned(&d).is_err() as usize;
    }
    assert!(refused > 0);
}
