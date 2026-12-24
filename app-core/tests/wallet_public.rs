//! `WalletPublic` answers every address question the way the key itself does:
//! compared with the seed-derived functions for every kind of key, on both
//! coin types, on chains 0 and 1.

use app_core::identity::{active_notebook_spks, parse_key_material, realize, realize_change, WalletPublic};
use app_core::keyexport::export_formats;
use app_core::notebooks::NotebookIndex;
use app_core::notes_core::address::p2tr_script_pubkey;
use app_core::notes_core::Network;
use app_core::spending::{can_derive_spending, derive_spending_key, source_window_spks, window_spks};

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
                let formats = export_formats(&text, net, account, 3).unwrap();
                assert_eq!(public.descriptor, formats.descriptor, "{at}");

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
                    let window = source_window_spks(src, 8).unwrap();
                    assert_eq!(window, window_spks(&key, net, account, 8).unwrap(), "{at}");
                    assert_eq!(window.len(), 16, "{at}");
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
}

/// A watch-only wallet keeps its own rules: no spending wallet, no change
/// leaf to sign for, a fixed descriptor has one address.
#[test]
fn watch_only_equals_the_descriptor() {
    let net = Network::Mainnet;
    let ranged = export_formats(MNEMONIC, net, 0, 0).unwrap().descriptor.unwrap();
    let src = app_core::funding::FundingSource::parse(&ranged, net).unwrap();
    let fixed = src.definite(0, 0).unwrap().to_string();
    for text in [ranged, fixed] {
        let key = parse_key_material(&text, net).unwrap();
        let public = WalletPublic::new(&text, net, 0).unwrap();
        assert_eq!(public.multi_notebook, key.is_multi_notebook());
        assert!(!public.hierarchical && public.spending.is_none());
        assert_eq!(public.descriptor.as_deref(), Some(text.as_str()));
        for i in [0u32, 1, 5] {
            let want = realize(&key, net, 0, i).ok().map(|id| (id.output_x(), id.address));
            assert_eq!(public.notebook(i).ok().map(|l| (l.output_x, l.address)), want, "0/{i}");
            assert!(public.change(i).is_err());
        }
        assert_eq!(public.change_source().unwrap().is_ranged(), key.is_multi_notebook());
    }
}
