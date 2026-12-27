//! A descriptor in typed, scanned or picked text is found whole: hardened
//! steps written with an apostrophe (`86'`) and with `h` add the same wallet.

use super::funding_activation_tests::{slow_node, LOCK};
use super::*;
use crate::scan::{Fed, ScanPurpose, ScanRouter};
use crate::{Action, FundingWalletScreenAction as Screen, FundingWalletsAction, TestHost};
use app_core::funding::FundingSource;
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

pub(super) const TPUB: &str = "tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX";
/// BIP-32 test vector 1, the master key.
const XPRV: &str = "xprv9s21ZrQH143K3QTDL4LXw2F7HEK3wJUD2nW2nRk4stbPy6cq3jPPqjiChkVvvNKmPGJxWUtg6LnF5kejMRNNU3TGtRBeJgk33yuGBxrMPHi";
pub(super) const NET: Network = Network::Regtest;

static EPOCH: AtomicU64 = AtomicU64::new(9_700);

pub(super) fn quoted() -> String {
    format!("tr([73c5da0a/86'/1'/0']{TPUB}/<0;1>/*)")
}

pub(super) fn segwit() -> String {
    format!("wpkh([73c5da0a/84'/1'/0']{TPUB}/<0;1>/*)")
}

/// Add external wallet, opened by its button.
pub(super) fn add_screen() -> (State, Arc<TestHost>) {
    let host = Arc::new(TestHost::new());
    let mut st = State::stub(host.clone(), NET, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
    st.poster = Poster::with_epoch(Arc::new(|| {}), EPOCH.fetch_add(1, Ordering::SeqCst));
    st.data_dir = std::env::temp_dir().join(format!("graffito-desctext-{}-{}", std::process::id(), st.poster.epoch));
    std::fs::create_dir_all(&st.data_dir).unwrap();
    run(&mut st, FundingWalletsAction::AddFundingWallet);
    assert_eq!(st.view.ui.screen, Route::FundingWallet);
    (st, host)
}

/// Run one action the way the driver does: the handler, then its effects.
pub(super) fn run(st: &mut State, a: impl Into<Action>) {
    st.dispatch_for_test(a.into());
    settle(st);
}

fn settle(st: &mut State) {
    for e in std::mem::take(&mut st.effects) {
        let crate::Effect::Invoke(a) = e;
        st.dispatch_for_test(a);
    }
}

fn typed(text: &str) -> State {
    let (mut st, _) = add_screen();
    st.view.funding_wallet_screen.funding_descriptor = text.into(); // what the field sends
    run(&mut st, Screen::FundingChanged(text.into()));
    st
}

fn scanned(text: &str) -> State {
    let (mut st, _) = add_screen();
    let Ok(Fed::Done(out)) = ScanRouter::new(ScanPurpose::Funding).feed(text.as_bytes()) else { panic!("one code is enough") };
    out.apply(&mut st);
    settle(&mut st);
    st
}

pub(super) fn picked(text: &str) -> State {
    let (mut st, host) = add_screen();
    host.next_pick(text);
    run(&mut st, Screen::FundingFile);
    st
}

/// The feedback line under the field, for a descriptor that is accepted.
fn accepted(st: &State) -> String {
    let v = &st.view.funding_wallet_screen;
    assert!(v.funding_valid, "refused: {}", v.funding_feedback);
    v.funding_feedback.to_string()
}

fn first_address(desc: &str) -> String {
    FundingSource::parse(desc, NET).unwrap().derive(0, 0).unwrap().address
}

#[test]
fn an_apostrophe_and_an_h_give_the_same_first_address() {
    for d in [quoted(), segwit()] {
        let want = first_address(&d);
        for form in [d.clone(), d.replace('\'', "h")] {
            for text in [form.clone(), format!("  {form}\n"), format!("{{\"desc\": \"{form}\", \"x\": 1}}"), format!("{{'desc': '{form}', 'x': 1}}")] {
                for st in [typed(&text), scanned(&text), picked(&text)] {
                    assert!(accepted(&st).ends_with(&want), "{text}");
                }
                // The field holds the descriptor alone after a scan or a file.
                for st in [scanned(&text), picked(&text)] {
                    assert_eq!(st.view.funding_wallet_screen.funding_descriptor, form);
                }
            }
        }
    }
}

#[test]
fn save_adds_the_wallet_with_the_whole_descriptor() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = slow_node();
    let mut st = typed(&format!("'{}'", quoted()));
    st.node_urls.insert(NET.as_str().to_string(), url);
    run(&mut st, Screen::FundingUse);
    let saved: Vec<_> = st.funding_wallets.iter().map(|w| w.descriptor.clone()).collect();
    release.store(true, Ordering::SeqCst);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while st.funding_act.is_some() && std::time::Instant::now() < deadline {
        st.drain_pending(&mut |_| {}, &mut |_| {});
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(saved, [quoted()]);
    assert_eq!(first_address(&saved[0]), first_address(&quoted().replace('\'', "h")));
}

#[test]
fn a_checksum_is_kept_and_a_wrong_one_is_refused() {
    // The library writes the fixed descriptor with apostrophes and a checksum.
    let d = FundingSource::parse(&quoted(), NET).unwrap().definite(0, 0).unwrap().to_string();
    let (body, sum) = d.split_once('#').expect("a checksum");
    assert!(body.contains("/86'/1'/0'") && sum.len() == 8, "{d}");
    for text in [d.clone(), format!("'{d}'"), format!("[\"{d}\"]"), format!("{d},"), format!("{d}.")] {
        assert_eq!(extract_descriptor(&text), d);
        assert_eq!(extract_all_descriptors(&text), [&*d]);
        assert!(accepted(&typed(&text)).ends_with(&first_address(&quoted())));
    }
    let last = if sum.ends_with('q') { "p" } else { "q" };
    for bad in [format!("{body}#{}{last}", &sum[..7]), format!("{body}#{}", &sum[..7]), format!("{d}q"), format!("{body}#")] {
        assert_eq!(extract_descriptor(&bad), bad, "a wrong checksum is not dropped");
        assert!(!typed(&bad).view.funding_wallet_screen.funding_valid, "{bad}");
    }
}

#[test]
fn two_descriptors_in_one_file_are_both_added() {
    let (a, b) = (quoted(), segwit());
    for text in [
        format!("{a}\n{b}\n"),
        format!("{{\"a\":\"{a}\",\"b\":\"{b}\"}}"),
        format!("{{'a':'{a}','b':'{b}'}}"),
        format!("['{b}','{a}']"),
        format!("{a},{b}"),
        format!("{{\"text\":\"{a}\\n{b}\"}}"), // line breaks escaped by JSON
    ] {
        assert_eq!(extract_all_descriptors(&text), [&*a, &*b], "{text}");
        let st = picked(&text);
        let saved: Vec<_> = st.funding_wallets.iter().map(|w| &*w.descriptor).collect();
        assert_eq!(saved, [&*a, &*b]);
        assert_eq!(st.view.ui.screen, Route::FundingWallets);
    }
}

#[test]
fn an_unclosed_descriptor_ends_as_before_but_not_inside_its_origin() {
    let whole = quoted();
    let open = whole.trim_end_matches(')');
    for (text, want) in [
        (open.to_string(), open),
        (format!("{open} and more)"), open),
        (format!("{{\"d\":\"{open}\"}}"), open),
        (format!("'{open}'"), open),
        (format!("{open},x"), open),
        (format!("{open}}}"), open),
        ("tr([73c5da0a/86'/1".to_string(), "tr([73c5da0a/86'/1"),
    ] {
        assert_eq!(extract_descriptor(&text), want, "{text}");
        assert!(!typed(&text).view.funding_wallet_screen.funding_valid);
    }
    // It does not take the next one with it.
    for text in [format!("{open}\n{}", segwit()), format!("['{open}','{}']", segwit()), format!("[\"{open}\",\"{}\"]", segwit())] {
        assert_eq!(extract_all_descriptors(&text), [open, &*segwit()], "{text}");
    }
}

/// `wpkh(..)` inside `sh(..)` and `tr(..)` inside `rawtr(..)` alone would be
/// wallets with other addresses: the whole form is found, and refused.
#[test]
fn the_inside_of_another_form_is_not_a_wallet() {
    let nested = format!("sh({})", segwit());
    let raw = format!("raw{}", quoted());
    for form in [nested.clone(), nested.replace('\'', "h"), raw.clone(), raw.replace('\'', "h"), format!("w{nested}")] {
        for text in [form.clone(), format!("{{\"d\":\"{form}\"}}"), format!("{{'d':'{form}'}}")] {
            assert_eq!(extract_descriptor(&text), form);
            assert_eq!(extract_all_descriptors(&text), [&*form]);
            for st in [typed(&text), scanned(&text), picked(&text)] {
                assert!(!st.view.funding_wallet_screen.funding_valid, "{text}");
            }
        }
    }
    for text in [format!("sh( {})", segwit()), format!("sh(\n{}\n)", segwit())] {
        assert_eq!(extract_all_descriptors(&text), ["sh("], "a blank inside: refused, and the search goes on");
        assert!(!typed(&text).view.funding_wallet_screen.funding_valid);
    }
    let file = format!("{nested}\n{}", quoted());
    assert_eq!(extract_all_descriptors(&file), [&*quoted(), &*nested]);
    let st = picked(&file);
    assert_eq!(st.funding_wallets.iter().map(|w| &*w.descriptor).collect::<Vec<_>>(), [&*quoted()]);
}

/// A script tree is part of the address: found whole, and refused by name.
#[test]
fn a_script_tree_is_refused_and_not_cut_off() {
    const WHY: &str = "funding: unsupported descriptor type: taproot with a script tree";
    let tree = format!("tr([73c5da0a/86'/1'/0']{TPUB}/<0;1>/*,{{pk({TPUB}/<2;3>/*),pk({TPUB}/<4;5>/*)}})");
    for form in [tree.clone(), tree.replace('\'', "h")] {
        for text in [form.clone(), format!("\"{form}\""), format!("'{form}',")] {
            assert_eq!(extract_descriptor(&text), form);
            for mut st in [typed(&text), scanned(&text), picked(&text)] {
                assert!(!st.view.funding_wallet_screen.funding_valid);
                assert_eq!(st.view.funding_wallet_screen.funding_feedback, WHY);
                run(&mut st, Screen::FundingUse);
                assert_eq!(st.view.ui.status, WHY);
                assert!(st.funding_wallets.is_empty());
            }
        }
    }
    // In a file with others, only the others are added.
    let st = picked(&format!("{tree}\n{}", segwit()));
    assert_eq!(st.funding_wallets.iter().map(|w| &*w.descriptor).collect::<Vec<_>>(), [&*segwit()]);
}

/// Only adding refuses: a wallet already saved with a script tree is used as before.
#[test]
fn a_saved_wallet_with_a_script_tree_is_still_used() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (url, release) = slow_node();
    let (mut st, _) = add_screen();
    st.node_urls.insert(NET.as_str().to_string(), url);
    let mut old = FundingWallet::create(&quoted(), "", NET).unwrap();
    old.descriptor = format!("tr({TPUB}/<0;1>/*,pk({TPUB}/<2;3>/*))");
    let id = old.id.clone();
    st.funding_wallets.push(old);
    run(&mut st, FundingWalletsAction::UseFundingWallet(id));
    let (status, started) = (st.view.ui.status.clone(), st.funding_act.is_some());
    release.store(true, Ordering::SeqCst);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while st.funding_act.is_some() && std::time::Instant::now() < deadline {
        st.drain_pending(&mut |_| {}, &mut |_| {});
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(started, "its scan starts: {status}");
}

/// The import of a watch-only notebook takes the text as it is.
#[test]
fn the_watch_only_import_takes_an_apostrophe() {
    use app_core::identity::{parse_key_material, KeyMaterial};
    let first = |s: &str| match parse_key_material(s, NET) {
        Ok(KeyMaterial::Xpub(src)) => src.derive(0, 0).unwrap().address,
        Ok(_) => panic!("not watch-only"),
        Err(e) => panic!("{e}"),
    };
    let origin = format!("[73c5da0a/86'/1'/0']{TPUB}");
    for s in [quoted(), origin] {
        assert_eq!(first(&s), first_address(&quoted()));
        assert_eq!(first(&s.replace('\'', "h")), first_address(&quoted()));
    }
}

/// The first run of 6 characters of the private key that `text` shows.
fn shown(text: &str) -> Option<&'static str> {
    (0..XPRV.len() - 5).map(|i| &XPRV[i..i + 6]).find(|w| text.contains(w))
}

#[test]
fn a_refused_private_key_is_in_no_message() {
    for d in [
        format!("tr([73c5da0a/86'/1'/0']{XPRV}/<0;1>/*)"),
        format!("tr([73c5da0a/86'/1'/0']{XPRV}/<0;1>/*"),
        format!("wpkh({XPRV}/84'/1'/0'/0/*)#abcdefgh"),
        format!("sh(wpkh([73c5da0a/49'/1'/0']{XPRV}/0/*))"),
    ] {
        for text in [d.clone(), format!("{{'d':'{d}'}}")] {
            for mut st in [typed(&text), scanned(&text), picked(&text)] {
                assert!(!st.view.funding_wallet_screen.funding_valid);
                assert!(!st.view.funding_wallet_screen.funding_feedback.is_empty());
                assert_eq!(shown(&st.view.funding_wallet_screen.funding_feedback), None);
                run(&mut st, Screen::FundingUse);
                assert!(!st.view.ui.status.is_empty());
                assert_eq!(shown(&st.view.ui.status), None);
                assert!(st.funding_wallets.is_empty());
            }
            for got in std::iter::once(extract_descriptor(&text)).chain(extract_all_descriptors(&text)) {
                assert!(text.as_bytes().as_ptr_range().contains(&got.as_ptr()), "a slice of the input");
            }
        }
    }
    assert_eq!(shown(&format!("bad: {XPRV}")), Some(&XPRV[..6])); // negative control
}
