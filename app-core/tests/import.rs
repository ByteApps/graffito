//! Import-format matrix: WIF/hex equivalence, network awareness,
//! rejection cases, mnemonic create.

use app_core::identity::{generate_mnemonic, parse_key_material, realize, KeyMaterial};
use app_core::notes_core::Network;
use app_core::Error;
use bitcoin::key::PrivateKey;
use bitcoin::secp256k1::SecretKey;

#[test]
fn wif_and_hex_same_key_same_address() {
    let key = [7u8; 32];
    let wif = PrivateKey::new(SecretKey::from_slice(&key).unwrap(), bitcoin::Network::Testnet);

    let via_wif = realize(
        &parse_key_material(&wif.to_wif(), Network::Testnet4).unwrap(),
        Network::Testnet4,
            0,
        0,
    )
    .unwrap();
    let via_hex = realize(
        &parse_key_material(&hex::encode(key), Network::Testnet4).unwrap(),
        Network::Testnet4,
            0,
        0,
    )
    .unwrap();

    assert_eq!(via_wif.kind, "wif");
    assert_eq!(via_hex.kind, "hex");
    assert_eq!(via_wif.address, via_hex.address);
    assert!(via_wif.address.starts_with("tb1p"));

    // Same raw key on regtest: same x-only program, regtest HRP.
    let via_hex_rt = realize(
        &parse_key_material(&hex::encode(key), Network::Regtest).unwrap(),
        Network::Regtest,
            0,
        0,
    )
    .unwrap();
    assert!(via_hex_rt.address.starts_with("bcrt1p"));
}

#[test]
fn network_mismatches_rejected() {
    let key = [7u8; 32];
    let main_wif =
        PrivateKey::new(SecretKey::from_slice(&key).unwrap(), bitcoin::Network::Bitcoin).to_wif();
    assert!(matches!(
        parse_key_material(&main_wif, Network::Testnet4),
        Err(Error::WifNetwork)
    ));

    // tprv offered while on mainnet.
    let seed = [9u8; 64];
    let tprv = bitcoin::bip32::Xpriv::new_master(bitcoin::Network::Testnet, &seed).unwrap();
    assert!(matches!(
        parse_key_material(&tprv.to_string(), Network::Mainnet),
        Err(Error::XprvNetwork)
    ));
    // ... and accepted on testnet4.
    assert!(matches!(
        parse_key_material(&tprv.to_string(), Network::Testnet4),
        Ok(KeyMaterial::Xprv(_))
    ));
}

/// 18-word mnemonics (a BIP-85 length prime-bip85 emits) import like 12/24.
#[test]
fn eighteen_word_mnemonic_imports() {
    let m = bip39::Mnemonic::from_entropy_in(bip39::Language::English, &[0xA5u8; 24]).unwrap();
    let parsed = parse_key_material(&m.to_string(), Network::Mainnet).unwrap();
    assert!(matches!(parsed, KeyMaterial::Mnemonic(_)));
    let ident = realize(&parsed, Network::Mainnet, 0, 0).unwrap();
    assert!(ident.address.starts_with("bc1p"));
}

#[test]
fn malformed_inputs_rejected() {
    // 15-word mnemonics are valid BIP-39 but not accepted here.
    let fifteen = ["abandon"; 15].join(" ");
    assert!(matches!(
        parse_key_material(&fifteen, Network::Mainnet),
        Err(Error::MnemonicWordCount(15))
    ));

    // Bad checksum.
    let twelve = ["abandon"; 12].join(" ");
    assert!(matches!(
        parse_key_material(&twelve, Network::Mainnet),
        Err(Error::Mnemonic(_))
    ));

    // Hex: wrong length, and out-of-range scalar.
    assert!(matches!(
        parse_key_material(&"ab".repeat(16), Network::Mainnet),
        Err(Error::HexLength(16))
    ));
    assert!(matches!(
        parse_key_material(&"ff".repeat(32), Network::Mainnet),
        Err(Error::InvalidKey)
    ));

    assert!(matches!(
        parse_key_material("not a key at all!!", Network::Mainnet),
        Err(Error::MnemonicWordCount(5))
    ));
    assert!(matches!(
        parse_key_material("garbage1string", Network::Mainnet),
        Err(Error::UnrecognizedFormat)
    ));
}

#[test]
fn generated_mnemonics_are_valid_and_distinct() {
    for words in [12usize, 18, 24] {
        let m = generate_mnemonic(words).unwrap();
        assert_eq!(m.word_count(), words);
        // Round-trips through the importer.
        let parsed = parse_key_material(&m.to_string(), Network::Mainnet).unwrap();
        realize(&parsed, Network::Mainnet, 0, 0).unwrap();
    }
    let a = generate_mnemonic(12).unwrap();
    let b = generate_mnemonic(12).unwrap();
    assert_ne!(a.to_string(), b.to_string(), "entropy source is not varying");

    assert!(matches!(generate_mnemonic(15), Err(Error::MnemonicWordCount(15))));
}

/// The published BIP-39 vectors (see `notes-core/tests/vectors/BIP39-LICENSE.txt`)
/// through the import itself: the phrase is taken as it is, and with one word
/// changed, dropped, doubled or moved only when BIP-39's checksum allows it.
#[test]
fn published_phrases_import_and_changed_ones_do_not() {
    use app_core::identity::mnemonic_phrase;
    let all: Vec<[String; 4]> =
        serde_json::from_str(include_str!("../../notes-core/tests/vectors/bip39_english.json")).unwrap();
    let read = |s: &str| match parse_key_material(s, Network::Mainnet) {
        Ok(KeyMaterial::Mnemonic(m)) => Ok(m),
        Ok(_) => panic!("not taken as a phrase"),
        Err(e) => Err(e),
    };
    for [entropy, phrase, seed, _] in &all {
        let spaced = format!("\n {}\t", phrase.replace(' ', " \u{a0}\r\n"));
        for text in [phrase.clone(), phrase.to_uppercase(), spaced, phrase.replace(' ', "\u{3000}")] {
            let m = read(&text).unwrap();
            assert_eq!(mnemonic_phrase(&m).as_str(), phrase);
            assert_eq!(&hex::encode(m.to_entropy()), entropy);
            assert_eq!(&hex::encode(m.to_seed("TREZOR")), seed);
        }
        let words: Vec<&str> = phrase.split(' ').collect();
        let n = words.len();
        assert!(matches!(read(&words[1..].join(" ")), Err(Error::MnemonicWordCount(k)) if k == n - 1));
        assert!(matches!(read(&format!("{phrase} about")), Err(Error::MnemonicWordCount(k)) if k == n + 1));
        for odd in ["abandn", "abandon,", "abando\u{301}n", "\u{ff41}bandon", "abandon\u{200b}", "aband", "xyzzy", "\u{e9}cole"] {
            let mut w = words.clone();
            w[1] = odd;
            assert!(matches!(read(&w.join(" ")), Err(Error::Mnemonic(_))), "{odd:?}");
        }
        // Of the 2048 last words exactly those with the right checksum bits.
        let mut w = words.clone();
        let good = bip39::Language::English.word_list().iter().filter(|last| {
            w[n - 1] = last;
            read(&w.join(" ")).is_ok()
        });
        assert_eq!(good.count(), 2048 >> (n / 3), "{n} words");
    }
}

const K: &str = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
const J: &str = "xpub6ERApfZwUNrhLCkDtcHTcxd75RbzS1ed54G1LkBUHQVHQKqhMkhgbmJbZRkrgZw4koxb5JaHWkY4ALHY2grBGRjaDMzQLcgJvLJuZZvRcEL";
const T: &str = "tpubDC5FSnBiZDMmhiuCmWAYsLwgLYrrT9rAqvTySfuCCrgsWz8wxMXUS9Tb9iVMvcRbvFcAHGkMD5Kx8koh4GquNGNTfohfk7pgjhaPCdXpoba";

/// What an external wallet's text means: `None` when it is refused, else the
/// scripts of the first two receive addresses and of the first change address.
fn wallet_scripts(text: &str) -> Option<[String; 3]> {
    let f = app_core::funding::FundingSource::parse(text, Network::Mainnet).ok()?;
    let spk = |chain, i| hex::encode(f.derive(chain, i).unwrap().spk);
    Some([spk(0, 0), spk(0, 1), spk(1, 0)])
}

/// The vectors of BIP-382 and BIP-386 for the two forms we take, and those of
/// BIP-380 and BIP-389 for keys and checksums (bitcoin/bips commit 79c931ea,
/// all BSD-2-Clause).
#[test]
fn published_descriptors() {
    const P: &str = "03a34b99f22c790c4e36b2b3c2c35a36db06226e41c692fc82b8b56ac1c540c5bd";
    const X69: &str = "xpub69H7F5d8KSRgmmdJg2KhpAK8SR3DjMwAdkxj3ZuxV27CprR9LgpeyGmXUbC6wb7ERfvrnKZjXoUmmDznezpbZb7ap6r1D3tgFxHmwMkQTPH";
    for (text, scripts) in [
        (format!("wpkh({P})"), vec!["00149a1c78a507689f6f54b847ad1cef1e614ee23f1e"]),
        (
            format!("wpkh([ffffffff/13']{X69}/1/2/*)"),
            vec!["0014326b2249e3a25d5dc60935f044ee835d090ba859", "0014af0bd98abc2f2cae66e36896a39ffe2d32984fb7", "00141fa798efd1cbf95cebf912c031b8a4a6e9fb9f27"],
        ),
        (format!("tr({})", &P[2..]), vec!["512077aab6e066f8a7419c5ab714c12c67d25007ed55a43cadcacb4d7a970a093f11"]),
        (
            format!("tr({},pk(669b8afcec803a0d323e9a17f3ea8e68e8abe5a278020a929adbec52421adbd0))", &P[2..]),
            vec!["512017cf18db381d836d8923b1bdb246cfcd818da1a9f0e6e7907f187f0b2f937754"],
        ),
    ] {
        let f = app_core::funding::FundingSource::parse(&text, Network::Mainnet).unwrap();
        for (i, spk) in scripts.iter().enumerate() {
            assert_eq!(&hex::encode(f.derive(0, i as u32).unwrap().spk), spk, "{text}");
        }
    }
    // BIP-389: a multipath descriptor is the two it stands for.
    let both = wallet_scripts(&format!("wpkh([ffffffff/13h]{X69}/<1;3>/2/*)")).unwrap();
    let one = wallet_scripts(&format!("wpkh([ffffffff/13h]{X69}/1/2/*)")).unwrap();
    let three = wallet_scripts(&format!("wpkh([ffffffff/13h]{X69}/3/2/*)")).unwrap();
    assert_eq!(both, [one[0].clone(), one[1].clone(), three[0].clone()]);

    // Private keys, uncompressed keys, other forms, and BIP-380's invalid keys.
    const C: &str = "0260b2003c386519fc9eadf2b5cf124dd8eea4c4e68d5e154050a9346ea98ce600";
    const U: &str = "04a34b99f22c790c4e36b2b3c2c35a36db06226e41c692fc82b8b56ac1c540c5bd5b8dec5235a0fa8722476c7709c02559e3aa73aa03918ba2d492eea75abea235";
    const W: &str = "L4rK1yDtCWekvXuE6oXD9jCYfFNV2cWRpVuPLBcCU2z8TrisoyY1";
    const V: &str = "xprvA1RpRA33e1JQ7ifknakTFpgNXPmW2YvmhqLQYMmrj4xJXXWYpDPS3xz7iAxn8L39njGVyuoseXzU6rcxFLJ8HFsTjSyQbLYnMpCqE2VbFWc";
    let mut refused = vec![format!("wsh(tr({}))", &P[2..]), format!("sh(tr({}))", &P[2..]), format!("wsh(pkh({P}))"), format!("sh(wpkh({P}))"), format!("wpkh(wsh(pkh({P})))"), "raw(deadbeef)#89f8spxm".into()];
    let keys = [
        U.to_string(),
        W.into(),
        "5KYZdUEo39z3FPrtuX2QbbwGnNP5zTd7yyr2SC1j299sBCnWjss".into(),
        V.into(),
        format!("[deadbeef/0h/1h/2h]{V}/3/4/5/*"),
        format!("[deadbeef/0h/0h/0h/*]{C}"),
        format!("[deadbeef/0h/0h/0h/]{C}"),
        format!("[deadbef/0h/0h/0h]{C}"),
        format!("[deadbeeef/0h/0h/0h]{C}"),
        format!("[deadbeef/0f/0f/0f]{C}"),
        format!("[deadbeef/-0/-0/-0]{C}"),
        format!("[deadbeef/0H/0H/0H]{C}"),
        format!("{W}/0"),
        format!("{J}/2147483648"),
        format!("{J}/1aa"),
        format!("[aaaaaaaa][aaaaaaaa]{J}/0"),
        format!("aaaaaaaa]{J}/0"),
        format!("[gaaaaaaa]{J}/0"),
        "[deadbeef]".into(),
        format!("{J}/<0;1>/<2;3>"),
        format!("[deadbeef/<0;1>]{J}/0"),
        format!("{J}/<>/*"),
        format!("{J}/0>/*"),
        format!("{J}/<0/*"),
        format!("{J}/<0;>/*"),
    ];
    refused.extend(keys.iter().flat_map(|k| [format!("tr({k})"), format!("wpkh({k})")]));
    for text in &refused {
        assert_eq!(wallet_scripts(text), None, "{text}");
    }
    let compressed = [C.to_string(), format!("[deadbeef/0h/0h/0h]{C}"), format!("[deadbeef/0'/0'/0']{C}"), format!("[deadbeef/0'/0h/0']{C}")];
    for k in &compressed {
        assert_eq!(wallet_scripts(&format!("wpkh({k})")), wallet_scripts(&format!("wpkh({C})")), "{k}");
        assert!(wallet_scripts(&format!("wpkh({k})")).is_some());
    }
}

/// Everything around the key: checksum (the cases of BIP-380), white space,
/// letters, path steps, wildcards and keys of two networks.
#[test]
fn a_descriptor_is_taken_or_refused_as_listed() {
    let plain = format!("tr({K}/<0;1>/*)");
    let same = wallet_scripts(&plain).unwrap();
    assert_eq!(same[0], "5120a60869f0dbcf1dc659c9cecbaf8050135ea9e8cdc487053f1dc6880949dc684c");
    let sum = "#fxqmx45h";
    let bare = plain.as_str();
    let origin = |step: &str| format!("tr([73c5da0a/86{step}/0{step}/0{step}]{K}/<0;1>/*)");
    for text in [
        K.to_string(),
        format!("  {K}\n"),
        format!("{bare}{sum}"),
        format!("\t{bare}{sum} "),
        origin("'"),
        origin("h"),
        format!("tr([73C5DA0A/86'/0h/0']{K}/<0;1>/*)"),
        format!("tr([73c5da0a]{K}/<0;1>/*)"),
        format!("tr({K}/<0;1;2>/*)"),
        format!("tr({K}/<00;01>/*)"),
    ] {
        assert_eq!(wallet_scripts(&text).as_ref(), Some(&same), "{text}");
    }
    let one_chain = wallet_scripts(&format!("tr({K}/0/*)")).unwrap();
    assert_eq!(one_chain, [same[0].clone(), same[1].clone(), same[0].clone()]);
    let swapped = wallet_scripts(&format!("tr({K}/<1;0>/*)")).unwrap();
    assert_eq!((&swapped[0], &swapped[2]), (&same[2], &same[0]));

    let good = &sum[1..];
    let mut refused = vec![
        format!("{bare}#"),
        format!("{bare}{sum}x"),
        format!("{bare}#{}", &good[1..]),
        format!("{bare}##{}", &good[1..]),
        format!("{bare}{sum}{sum}"),
        format!("{bare}{sum}#"),
        format!("{bare}#{}", good.to_uppercase()),
        format!("{bare} {sum}"),
        format!("{bare}# {}", &good[1..]),
        format!("{bare}#\u{e9}{}", &good[2..]),
        format!("tr({K}/<0;2>/*){sum}"),
        format!("tr({K}/<0;1>/*"),
        format!("{bare})"),
        format!("({bare})"),
        format!("tr{{{K}/<0;1>/*}}"),
        format!("TR({K}/<0;1>/*)"),
        format!("tr( {K}/<0;1>/*)"),
        format!("tr({K}/<0;1>/* )"),
        format!("tr({K}/<0;1>/*,)"),
        format!("tr({K}/<0;1>/*,{{}})"),
        format!("tr(,{K})"),
        format!("wpkh({K}/0/*,{J}/0/*)"),
        "tr()".into(),
        "wpkh()".into(),
        String::new(),
        format!("pkh({K}/0/*)"),
        format!("sh(wpkh({K}/0/*))"),
        format!("wsh(pk({K}/0/*))"),
    ];
    for path in ["/", "//0/*", "/0//*", "/0/*/", "/0/*/1", "/<0;1>/<0;1>/*", "/<0;1>/*/0", "/0H/*", "/*H", "/2147483648/*", "/-1/*", "/m/0/*", "/ 0/*", "/0/**", "/0h/*", "/0'/*", "/0/*h", "/0/*'", "/<0h;1h>/*", "/<0;1>/*h", "/<0;1h>/*"] {
        refused.push(format!("tr({K}{path})"));
        refused.push(format!("wpkh([73c5da0a/84'/0'/0']{K}{path})"));
    }
    // Deeper than BIP-32 can go: the key is at depth 3.
    refused.push(format!("tr({K}{}/*)", "/0".repeat(252)));
    assert!(wallet_scripts(&format!("tr({K}{}/*)", "/0".repeat(251))).is_some());
    for c in ('\0'..' ').chain(['\u{7f}', '\u{a0}', '\u{200b}', '\u{2019}', '\u{e9}']) {
        refused.push(format!("tr({K}{c}/<0;1>/*)"));
        refused.push(format!("tr({c}{K}/<0;1>/*)"));
        refused.push(format!("tr({K}/<0;1>/*){c}{sum}"));
    }
    for text in &refused {
        assert_eq!(wallet_scripts(text), None, "{text:?}");
    }
    // The network of the key is not looked at here (the import does that).
    let both = [K, T].map(|k| wallet_scripts(&format!("wpkh({k}/<0;1>/*)")));
    assert!(both[0].is_some() && both[1].is_some() && both[0] != both[1]);
}
