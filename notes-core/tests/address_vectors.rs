//! The published vectors of BIP-173 and BIP-350, copied from the texts at
//! bitcoin/bips commit 79c931ea (both BSD-2-Clause): the address decoder that
//! every recipient, sweep and change address goes through, and the bech32
//! library under it.

use std::str::FromStr;

use bech32::primitives::decode::CheckedHrpstring;
use bech32::{Bech32, Bech32m};
use notes_core::address::{address_from_spk, address_to_script_pubkey, p2tr_script_pubkey, p2wpkh_script_pubkey};
use notes_core::Network;

/// BIP-350, "valid segwit addresses and the scriptPubKey" (the v0 ones are
/// BIP-173's own).
const VALID: [(&str, &str); 8] = [
    ("BC1QW508D6QEJXTDG4Y5R3ZARVARY0C5XW7KV8F3T4", "0014751e76e8199196d454941c45d1b3a323f1433bd6"),
    ("tb1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3q0sl5k7", "00201863143c14c5166804bd19203356da136c985678cd4d27a1b8c6329604903262"),
    ("bc1pw508d6qejxtdg4y5r3zarvary0c5xw7kw508d6qejxtdg4y5r3zarvary0c5xw7kt5nd6y", "5128751e76e8199196d454941c45d1b3a323f1433bd6751e76e8199196d454941c45d1b3a323f1433bd6"),
    ("BC1SW50QGDZ25J", "6002751e"),
    ("bc1zw508d6qejxtdg4y5r3zarvaryvaxxpcs", "5210751e76e8199196d454941c45d1b3a323"),
    ("tb1qqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesrxh6hy", "0020000000c4a5cad46221b2a187905e5266362b99d5e91c6ce24d165dab93e86433"),
    ("tb1pqqqqp399et2xygdj5xreqhjjvcmzhxw4aywxecjdzew6hylgvsesf3hn0c", "5120000000c4a5cad46221b2a187905e5266362b99d5e91c6ce24d165dab93e86433"),
    ("bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqzk5jj0", "512079be667ef9dcbbac55a06295ce870b07029bfcdb2dce28d959f2815b16f81798"),
];

/// BIP-350, "invalid segwit addresses".
const INVALID_350: [&str; 15] = [
    "tc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq5zuyut",
    "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqh2y7hd",
    "tb1z0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vqglt7rf",
    "BC1S0XLXVLHEMJA6C4DQV22UAPCTQUPFHLXM9H8Z3K2E72Q4K9HCZ7VQ54WELL",
    "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kemeawh",
    "tb1q0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq24jc47",
    "bc1p38j9r5y49hruaue7wxjce0updqjuyyx0kh56v8s25huc6995vvpql3jow4",
    "BC130XLXVLHEMJA6C4DQV22UAPCTQUPFHLXM9H8Z3K2E72Q4K9HCZ7VQ7ZWS8R",
    "bc1pw5dgrnzv",
    "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7v8n0nx0muaewav253zgeav",
    "BC1QR508D6QEJXTDG4Y5R3ZARVARYV98GJ9P",
    "tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vq47Zagq",
    "bc1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7v07qwwzcrf",
    "tb1p0xlxvlhemja6c4dqv22uapctqupfhlxm9h8z3k2e72q4k9hcz7vpggkg4j",
    "bc1gmk9yu",
];

/// BIP-173, "invalid segwit addresses".
const INVALID_173: [&str; 10] = [
    "tc1qw508d6qejxtdg4y5r3zarvary0c5xw7kg3g4ty",
    "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t5",
    "BC13W508D6QEJXTDG4Y5R3ZARVARY0C5XW7KN40WF2",
    "bc1rw5uspcuh",
    "bc10w508d6qejxtdg4y5r3zarvary0c5xw7kw508d6qejxtdg4y5r3zarvary0c5xw7kw5rljs90",
    "BC1QR508D6QEJXTDG4Y5R3ZARVARYV98GJ9P",
    "tb1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3q0sL5k7",
    "bc1zw508d6qejxtdg4y5r3zarvaryvqyzf3du",
    "tb1qrp33g0q5c5txsp9arysrx4k6zdkfs4nce4xj0gdcccefvpysxf3pjxtptv",
    "bc1gmk9yu",
];

/// The v1 to v16 addresses of BIP-173 with the Bech32 checksum, which BIP-350
/// takes back.
const TAKEN_BACK: [&str; 3] = [
    "bc1pw508d6qejxtdg4y5r3zarvary0c5xw7kw508d6qejxtdg4y5r3zarvary0c5xw7k7grplx",
    "BC1SW50QA3JX3S",
    "bc1zw508d6qejxtdg4y5r3zarvaryvg6kdaj",
];

/// "valid Bech32" and "not valid Bech32" of BIP-173.
const BECH32: [&str; 7] = [
    "A12UEL5L",
    "a12uel5l",
    "an83characterlonghumanreadablepartthatcontainsthenumber1andtheexcludedcharactersbio1tt5tgs",
    "abcdef1qpzry9x8gf2tvdw0s3jn54khce6mua7lmqqqxw",
    "11qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqc8247j",
    "split1checkupstagehandshakeupstreamerranterredcaperred2y9e3w",
    "?1ezyfcl",
];
const NOT_BECH32: [&str; 12] = [
    "\u{20}1nwldj5",
    "\u{7f}1axkwrx",
    "\u{80}1eym55h",
    "an84characterslonghumanreadablepartthatcontainsthenumber1andtheexcludedcharactersbio1569pvx",
    "pzry9x0s0muk",
    "1pzry9x0s0muk",
    "x1b4n0q5v",
    "li1dgmt3",
    "de1lg7wt\u{ff}",
    "A1G7SGD8",
    "10a06t8",
    "1qzzfhee",
];

/// "valid Bech32m" and "not valid Bech32m" of BIP-350.
const BECH32M: [&str; 7] = [
    "A1LQFN3A",
    "a1lqfn3a",
    "an83characterlonghumanreadablepartthatcontainsthetheexcludedcharactersbioandnumber11sg7hg6",
    "abcdef1l7aum6echk45nj3s0wdvt2fg8x9yrzpqzd3ryx",
    "11llllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllllludsr8",
    "split1checkupstagehandshakeupstreamerranterredcaperredlc445v",
    "?1v759aa",
];
const NOT_BECH32M: [&str; 14] = [
    "\u{20}1xj0phk",
    "\u{7f}1g6xzxy",
    "\u{80}1vctc34",
    "an84characterslonghumanreadablepartthatcontainsthetheexcludedcharactersbioandnumber11d6pts4",
    "qyrz8wqd2c9m",
    "1qyrz8wqd2c9m",
    "y1b0jsk6g",
    "lt1igcx5c0",
    "in1muywd",
    "mm1crxm3i",
    "au1s5cgom",
    "M1VUXWEZ",
    "16plkw9",
    "1p2gdwpf",
];

const NETWORKS: [Network; 4] = [Network::Mainnet, Network::Testnet4, Network::Signet, Network::Regtest];

#[test]
fn published_addresses_give_their_script() {
    for (address, script) in VALID {
        let mainnet = address.to_lowercase().starts_with("bc1");
        for net in NETWORKS {
            let ours = address_to_script_pubkey(net, address).ok().map(hex::encode);
            let of_this_net = match net {
                Network::Mainnet => mainnet,
                Network::Testnet4 | Network::Signet => !mainnet,
                Network::Regtest => false,
            };
            assert_eq!(ours.as_deref(), of_this_net.then_some(script), "{address} on {net:?}");
        }
        // rust-bitcoin, with a bech32 of its own, says the same.
        let theirs = bitcoin::Address::from_str(address).unwrap().assume_checked();
        assert_eq!(hex::encode(theirs.script_pubkey().as_bytes()), script, "{address}");
        // The two kinds we write come back as the same text.
        let net = if mainnet { Network::Mainnet } else { Network::Testnet4 };
        let spk = hex::decode(script).unwrap();
        let ours = (spk.len() == 22 && spk[0] == 0) || (spk.len() == 34 && spk[0] == 0x51);
        assert_eq!(address_from_spk(&spk, net), ours.then(|| address.to_lowercase()));
    }
}

#[test]
fn published_wrong_addresses_are_refused() {
    for address in INVALID_350.iter().chain(&INVALID_173).chain(&TAKEN_BACK) {
        for net in NETWORKS {
            assert!(address_to_script_pubkey(net, address).is_err(), "{address} on {net:?}");
        }
    }
}

#[test]
fn published_checksums() {
    let bech32 = |s: &str| CheckedHrpstring::new::<Bech32>(s).is_ok();
    let bech32m = |s: &str| CheckedHrpstring::new::<Bech32m>(s).is_ok();
    for s in BECH32 {
        assert!(bech32(s) && !bech32m(s), "{s}");
    }
    for s in BECH32M {
        assert!(bech32m(s) && !bech32(s), "{s}");
    }
    for s in NOT_BECH32 {
        assert!(!bech32(s), "{s:?}");
    }
    for s in NOT_BECH32M {
        assert!(!bech32m(s), "{s:?}");
    }
}

/// What is around an address, and every single wrong character, is refused.
#[test]
fn a_changed_address_is_refused() {
    let spk = p2tr_script_pubkey(&[7; 32]);
    let v0 = p2wpkh_script_pubkey(&[7; 20]);
    for net in NETWORKS {
        for spk in [&spk, &v0] {
            let good = address_from_spk(spk, net).unwrap();
            assert_eq!(&address_to_script_pubkey(net, &good).unwrap(), spk);
            assert_eq!(&address_to_script_pubkey(net, &good.to_uppercase()).unwrap(), spk);
            for bad in [format!(" {good}"), format!("{good} "), format!("{good}\n"), format!("{good}q"), good.replace('1', ""), String::new()] {
                assert!(address_to_script_pubkey(net, &bad).is_err(), "{bad:?}");
            }
            for i in 0..good.len() {
                for c in "qpzry9x8gf2tvdw0s3jn54khce6mua7l1bioQ -".chars() {
                    let mut bad: Vec<char> = good.chars().collect();
                    if bad[i] == c {
                        continue;
                    }
                    bad[i] = c;
                    let bad: String = bad.into_iter().collect();
                    assert!(address_to_script_pubkey(net, &bad).is_err(), "{bad:?}");
                }
            }
        }
    }
}
