//! An external wallet is saved once, however its descriptor is written: `86'`
//! or `86h`, with or without its checksum. The entry in the list keeps its text
//! and its id, and is the one that is used.

use super::descriptor_text_tests::{add_screen, picked, quoted, run, segwit, NET, TPUB};
use super::funding_activation_tests::{slow_node, LOCK};
use super::*;
use crate::{FundingWalletScreenAction as Screen, FundingWalletsAction};
use std::sync::atomic::Ordering;

const ONE: &str = "That wallet is already in your list.";

fn with_h(d: &str) -> String {
    d.replace('\'', "h")
}

/// `quoted()` with its BIP-380 checksum (a wrong one would be refused).
fn summed() -> String {
    format!("{}#f4475440", quoted())
}

fn texts(st: &State) -> Vec<&str> {
    st.funding_wallets.iter().map(|w| &*w.descriptor).collect()
}

fn file(st: &State) -> String {
    std::fs::read_to_string(st.data_dir.join("funding-wallets.json")).unwrap()
}

/// Add external wallet, `text`, Save & use: the id its scan started for. The
/// scan has failed when this returns.
fn use_text(st: &mut State, text: &str) -> String {
    let (url, release) = slow_node();
    st.node_urls.insert(NET.as_str().to_string(), url);
    run(st, FundingWalletsAction::AddFundingWallet);
    st.view.funding_wallet_screen.funding_descriptor = text.into(); // what the field sends
    run(st, Screen::FundingChanged(text.into()));
    run(st, Screen::FundingUse);
    let id = st.funding_act.as_ref().map(|a| a.id.clone());
    let status = st.view.ui.status.clone();
    release.store(true, Ordering::SeqCst);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while st.funding_act.is_some() && std::time::Instant::now() < deadline {
        st.drain_pending(&mut |_| {}, &mut |_| {});
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    id.unwrap_or_else(|| panic!("no scan started: {status}"))
}

#[test]
fn a_pasted_wallet_in_another_spelling_selects_the_saved_one() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let forms = [quoted(), with_h(&quoted()), summed()];
    for first in &forms {
        let (mut st, _) = add_screen();
        let id = use_text(&mut st, first);
        assert_eq!(st.funding_wallets[0].id, id);
        let saved = file(&st);
        for other in &forms {
            assert_eq!(use_text(&mut st, other), id, "the saved wallet is the one used");
            assert_eq!(texts(&st), [first]);
            assert_eq!(file(&st), saved, "what is saved stays as it is");
        }
        // Another wallet is still added.
        assert_ne!(use_text(&mut st, &segwit()), id);
        assert_eq!(texts(&st), [first, &*segwit()]);
    }
}

/// Saved twice before this check: both stay, and each text selects its own.
#[test]
fn a_list_that_has_both_spellings_is_left_alone() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _ = take_all();
    let (mut st, _) = add_screen();
    let both = [quoted(), with_h(&quoted())];
    st.funding_wallets.extend(both.iter().map(|d| FundingWallet::create(d, "", NET).unwrap()));
    let ids: Vec<_> = st.funding_wallets.iter().map(|w| w.id.clone()).collect();
    assert_ne!(ids[0], ids[1]);
    for (d, id) in both.iter().zip(&ids) {
        assert_eq!(&use_text(&mut st, d), id);
    }
    assert_eq!(texts(&st), [&*both[0], &*both[1]]);
}

#[test]
fn a_file_with_one_wallet_in_two_spellings_adds_it_once() {
    let text = format!("{}\n{}\n{}\n", quoted(), with_h(&quoted()), summed());
    assert_eq!(extract_all_descriptors(&text).len(), 3);
    let st = picked(&text);
    assert_eq!(texts(&st), [&*quoted()]);
    assert_eq!(st.view.ui.status, "Added 1 wallet.");
    assert_eq!(st.view.ui.screen, Route::FundingWallets);

    let (mut st, host) = add_screen();
    let pick = |st: &mut State, text: String| {
        host.next_pick(&text);
        run(st, FundingWalletsAction::AddFundingWallet);
        run(st, Screen::FundingFile);
        st.view.ui.status.to_string()
    };
    assert_eq!(pick(&mut st, format!("{}\n{}", quoted(), segwit())), "Added 2 wallets.");
    let saved = file(&st);
    assert_eq!(pick(&mut st, text), ONE);
    assert_eq!(pick(&mut st, with_h(&format!("{}\n{}", quoted(), segwit()))), "Those wallets are already in your list.");
    assert_eq!(pick(&mut st, format!("sh({})\nraw{}", segwit(), quoted())), "No wallet that can be used here was found.");
    // Wallets are there, and each is refused: they have a script tree.
    let trees = [5, 6].map(|n| quoted().replace("/*)", &format!("/*,pk({TPUB}/{n}/*))")));
    assert!(trees.iter().all(|d| FundingWallet::create(d, "", NET).unwrap_err().to_string().contains("script tree")));
    assert_eq!(pick(&mut st, trees.join("\n")), "No wallet that can be used here was found.");
    assert_eq!(texts(&st), [&*quoted(), &*segwit()]);
    assert_eq!(file(&st), saved);
}

/// A hardware wallet's export after the same wallet was typed with `86'`.
#[test]
fn an_export_of_a_saved_wallet_says_it_is_there() {
    let d = with_h(&quoted());
    let mut cbor = vec![0xa1, 0x01, 0x78, u8::try_from(d.len()).unwrap()]; // {1: text}
    cbor.extend_from_slice(d.as_bytes());
    let ur = app_core::ur::encode_ur("crypto-output-descriptor", &cbor, 2_000).remove(0);
    let (mut st, _) = add_screen();
    st.funding_wallets.push(FundingWallet::create(&quoted(), "", NET).unwrap());
    st.view.funding_wallet_screen.funding_descriptor = ur.as_str().into();
    run(&mut st, Screen::FundingUse);
    assert_eq!(st.view.ui.status, ONE);
    assert_eq!(texts(&st), [&*quoted()]);
}
