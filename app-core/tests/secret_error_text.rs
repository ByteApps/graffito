//! No error from reading key text shows any of that text: errors reach the
//! status line and the log. All keys here are published test vectors.

use app_core::funding::FundingSource;
use app_core::identity::parse_key_material;
use app_core::notes_core::{pq::import_private, Network};
use app_core::pgp_import::parse_mlkem_key;

const PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
/// BIP-32 test vector 1, the master key.
const XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
/// BIP-32 test vector 1, m/0'.
const XPUB: &str = "xpub68Gmy5EdvgibQVfPdqkBBCHxA5htiqg55crXYuXoQRKfDBFA1WEjWgP6LHhwBZeNK1VTsfTFUHCdrfp1bgwQ9xv5ski8PX9rL2dZXvgGDnw";
const WIF: &str = "KwDiBf89QgGbjEhKnhXJuH7LrciVrZi3qYjgd9M7rFU73sVHnoWn";
const HEX: &str = "0c28fca386c7a227600b2fe50b7cae11ec86d3bf1fbe471be89827e19d72aa1d";

/// The first run of 6 characters of `secret` that `text` shows, if any.
fn shown<'a>(text: &str, secret: &'a str) -> Option<&'a str> {
    (0..secret.len().saturating_sub(5)).filter_map(|i| secret.get(i..i + 6)).find(|w| text.contains(w))
}

#[test]
fn no_error_shows_the_key_text_it_was_given() {
    let with = |s: &str, at: usize, c: &str| format!("{}{c}{}", &s[..at], &s[at + 1..]);
    let mut inputs = vec![
        PHRASE.replace("about", "abandon"),
        PHRASE.replace("about", "zzsecretzz"),
        PHRASE.rsplit_once(' ').unwrap().0.to_string(),
        with(HEX, 5, "g"),
        HEX[..60].to_string(),
        "f".repeat(64),
        format!("{HEX}é"),
        format!("tr({XPRV}/<0;1>/*)"),
        format!("tr({WIF})"),
        format!("wpkh({XPRV}/0/*)"),
        format!("tr({XPUB},pk({XPRV}))"),
        format!("tr({XPRV},pk({XPUB}))"),
        format!("[d34db33f/86'/0'/0']{XPRV}{XPUB}"),
        format!("{PHRASE} {XPUB}"),
        format!("-----BEGIN GRAFFITO ML-KEM-768 SECRET KEY-----\n\n{HEX}\n-----END GRAFFITO ML-KEM-768 SECRET KEY-----"),
        format!("-----BEGIN PGP PRIVATE KEY BLOCK-----\n\n{HEX}\n-----END PGP PRIVATE KEY BLOCK-----"),
    ];
    for key in [XPRV, WIF] {
        inputs.extend([key.to_string(), with(key, 30, "0"), with(key, 30, "2"), key[..key.len() - 4].to_string(), format!("{key}{key}")]);
    }
    let mut errors = 0;
    for input in &inputs {
        let mut texts = Vec::new();
        for net in [Network::Mainnet, Network::Testnet4] {
            texts.extend(parse_key_material(input, net).err().map(|e| format!("{e} {e:?}")));
            texts.extend(FundingSource::parse(input, net).err().map(|e| format!("{e} {e:?}")));
        }
        texts.extend(import_private(input).err().map(|e| format!("{e} {e:?}")));
        texts.extend(parse_mlkem_key(input).err().map(|e| format!("{e} {e:?}")));
        for text in texts {
            errors += 1;
            // Every word or run of the input, except the armor's own lines.
            for secret in input.lines().filter(|l| !l.starts_with("-----")) {
                assert_eq!(shown(&text, secret), None, "the error is: {text}");
            }
        }
    }
    assert!(errors > inputs.len() * 3, "the inputs must fail: {errors}");
    // negative control
    assert_eq!(shown("unexpected «KwDiBf89»", WIF), Some("KwDiBf"));
}
