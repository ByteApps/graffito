//! `WalletPublic` answers every address question the way the key itself does:
//! compared with the seed-derived functions for every kind of key, on both
//! coin types, on chains 0 and 1.

use app_core::identity::{active_notebook_spks, parse_key_material, realize, realize_change, WalletPublic};
use app_core::keyexport::export_formats;
use app_core::notebooks::NotebookIndex;
use app_core::notes_core::address::p2tr_script_pubkey;
use app_core::notes_core::Network;
use app_core::spending::{can_derive_spending, derive_spending_key, source_window_spks};

const MNEMONIC: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const NETWORKS: [Network; 3] = [Network::Mainnet, Network::Testnet4, Network::Regtest];

/// (name, text) for each secret key kind, built from public test vectors.
fn keys(net: Network, account: u32) -> Vec<(&'static str, String)> {
    let btc = app_core::derive::btc_network(net);
    let seed = bip39::Mnemonic::parse(MNEMONIC).unwrap().to_seed("");
    let master = bitcoin::bip32::Xpriv::new_master(btc, &seed).unwrap();
    let sk = bitcoin::secp256k1::SecretKey::from_slice(&[7u8; 32]).unwrap();
    let account_xprv = export_formats(MNEMONIC, net, account, 0).unwrap().account_xprv.unwrap();
    vec![
        ("mnemonic", MNEMONIC.into()),
        ("master xprv", master.to_string()),
        ("account xprv", account_xprv.to_string()),
        ("wif", bitcoin::PrivateKey::new(sk, btc).to_wif()),
        ("hex", "07".repeat(32)),
    ]
}

/// The BIP-86 account xpub of the test mnemonic, derived with the bitcoin
/// crate alone.
fn account_xpub(net: Network, account: u32) -> String {
    use bitcoin::bip32::{ChildNumber, Xpriv, Xpub};
    let secp = bitcoin::secp256k1::Secp256k1::new();
    let seed = bip39::Mnemonic::parse(MNEMONIC).unwrap().to_seed("");
    let coin = if net == Network::Mainnet { 0 } else { 1 };
    let path = [86, coin, account].map(|n| ChildNumber::from_hardened_idx(n).unwrap());
    let master = Xpriv::new_master(app_core::derive::btc_network(net), &seed).unwrap();
    Xpub::from_priv(&secp, &master.derive_priv(&secp, &path).unwrap()).to_string()
}

#[test]
fn every_answer_equals_the_seed_derived_one() {
    let mut ix = NotebookIndex::new();
    for net in NETWORKS {
        for account in [0u32, 1, 7] {
            for i in [0u32, 1, 2, 9] {
                ix.ensure(account, i);
            }
            ix.set_archived(account, 1, true);
            for (kind, text) in keys(net, account) {
                let at = format!("{kind} {} account {account}", net.as_str());
                let key = parse_key_material(&text, net).unwrap();
                let public = WalletPublic::new(&text, net, account).unwrap();

                assert_eq!(public.hierarchical, key.is_hierarchical(), "{at}");
                assert_eq!(public.multi_notebook, key.is_multi_notebook(), "{at}");
                match &public.descriptor {
                    Some(d) => assert!(d.contains(&account_xpub(net, account)), "{at}: {d}"),
                    None => assert!(matches!(kind, "wif" | "hex"), "{at}"),
                }

                for i in [0u32, 1, 2, 5, 41, 999] {
                    let want = realize(&key, net, account, i).unwrap();
                    let got = public.notebook(i).unwrap();
                    assert_eq!(got.address, want.address, "{at} 0/{i}");
                    assert_eq!(got.output_x, want.output_x(), "{at} 0/{i}");
                    assert_eq!(got.spk(), p2tr_script_pubkey(&want.output_x()), "{at} 0/{i}");
                    match realize_change(&key, net, account, i) {
                        Ok(want) => {
                            let got = public.change(i).unwrap();
                            assert_eq!(got.address, want.address, "{at} 1/{i}");
                            assert_eq!(got.output_x, want.output_x(), "{at} 1/{i}");
                            let scanned = public.change_source().unwrap().derive(1, i).unwrap();
                            assert_eq!(scanned.address, want.address, "{at} 1/{i}");
                            assert_eq!(scanned.spk, got.spk(), "{at} 1/{i}");
                        }
                        Err(_) => {
                            assert!(public.change(i).is_err(), "{at}");
                            assert!(public.change_source().is_none(), "{at}");
                        }
                    }
                }
                let spks = active_notebook_spks(&key, net, account, &ix);
                assert_eq!(spks.len(), 3, "{at}: the archived notebook is not counted");
                assert_eq!(public.active_notebook_spks(&ix), spks, "{at}");

                assert_eq!(public.spending.is_some(), can_derive_spending(&key), "{at}");
                if let Some(src) = &public.spending {
                    for (chain, index) in [(0u32, 0u32), (0, 6), (1, 0), (1, 6)] {
                        let want = derive_spending_key(&key, net, account, chain, index).unwrap();
                        let got = src.derive(chain as usize, index).unwrap();
                        assert_eq!(got.address, want.address, "{at} spending {chain}/{index}");
                        assert_eq!(got.spk, want.script_pubkey, "{at} spending {chain}/{index}");
                    }
                    let mut window = source_window_spks(src, 8).unwrap();
                    let mut want: Vec<_> = [0u32, 1]
                        .iter()
                        .flat_map(|chain| (0..8).map(move |i| (*chain, i)))
                        .map(|(c, i)| derive_spending_key(&key, net, account, c, i).unwrap().script_pubkey)
                        .collect();
                    window.sort();
                    want.sort();
                    assert_eq!(window, want, "{at}");
                }
            }
        }
    }
}

/// The published BIP-86 addresses, so the comparison above cannot hold by
/// both sides being wrong.
#[test]
fn published_bip86_addresses() {
    let public = WalletPublic::new(MNEMONIC, Network::Mainnet, 0).unwrap();
    assert_eq!(
        public.notebook(0).unwrap().address,
        "bc1p5cyxnuxmeuwuvkwfem96lqzszd02n6xdcjrs20cac6yqjjwudpxqkedrcr"
    );
    assert_eq!(
        public.change(0).unwrap().address,
        "bc1p3qkhfews2uk44qtvauqyr2ttdsw7svhkl9nkm9s9c3x4ax5h60wqwruhk7"
    );
    let xpub = "xpub6BgBgsespWvERF3LHQu6CnqdvfEvtMcQjYrcRzx53QJjSxarj2afYWcLteoGVky7D3UKDP9QyrLprQ3VCECoY49yfdDEHGCtMMj92pReUsQ";
    assert!(public.descriptor.unwrap().contains(xpub));
}

/// A watch-only wallet (a ranged descriptor, a bare account xpub, one fixed
/// address) shows the addresses of the seed it was exported from, and keeps
/// its own rules: no spending wallet, no change leaf to sign for.
#[test]
fn watch_only_shows_the_seeds_addresses() {
    let seed_key = |net| parse_key_material(MNEMONIC, net).unwrap();
    for net in NETWORKS {
        let xpub = account_xpub(net, 0);
        let ranged = export_formats(MNEMONIC, net, 0, 0).unwrap().descriptor.unwrap();
        let src = app_core::funding::FundingSource::parse(&ranged, net).unwrap();
        let fixed = src.definite(0, 0).unwrap().to_string();
        for (kind, text) in [("ranged", ranged), ("xpub", xpub.clone()), ("fixed", fixed)] {
            let at = format!("{kind} {}", net.as_str());
            let many = kind != "fixed";
            let public = WalletPublic::new(&text, net, 0).unwrap();
            assert_eq!(public.multi_notebook, many, "{at}");
            assert!(!public.hierarchical && public.spending.is_none(), "{at}");
            assert!(public.descriptor.as_ref().unwrap().contains(&xpub), "{at}");
            for i in [0u32, 1, 5] {
                let want = realize(&seed_key(net), net, 0, i).unwrap();
                let got = public.notebook(i).ok().map(|l| (l.output_x, l.address));
                assert_eq!(got, (many || i == 0).then(|| (want.output_x(), want.address)), "{at} 0/{i}");
                assert!(public.change(i).is_err(), "{at}");
            }
            let change = public.change_source().unwrap();
            assert_eq!(change.is_ranged(), many, "{at}");
            if many {
                let want = realize_change(&seed_key(net), net, 0, 1).unwrap();
                assert_eq!(change.derive(1, 1).unwrap().address, want.address, "{at} 1/1");
            }
        }
    }
}
