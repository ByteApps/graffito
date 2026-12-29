//! What the views of the new notebooks may hold and say, over all of their fixtures.

use graffito_shell::*;

fn all() -> Vec<(&'static str, Views)> {
    let out: Vec<_> = fixture_names().iter().filter(|n| n.starts_with("nbk-")).map(|n| (*n, fixture(n).unwrap())).collect();
    assert_eq!(out.len(), 41);
    out
}

fn has_word(text: &str, word: &str) -> bool {
    text.to_lowercase().split(|c: char| !c.is_alphabetic()).any(|w| w == word)
}

/// An address only on "Add bitcoin", and never a key, a descriptor or the bytes of a transaction.
#[test]
fn no_view_holds_a_key_a_descriptor_or_a_transaction() {
    for (name, v) in all() {
        let others = format!("{:?} {:?}", v.nbk_list, v.nbk);
        let page = format!("{:?}", v.nbk_add_bitcoin);
        assert!(!others.contains("bcrt1"), "{name}: an address");
        for text in [&others, &page] {
            for bad in ["xprv", "xpub", "tprv", "tpub", "vprv", "vpub", "zprv", "zpub", "wpkh(", "wsh(", "tr(", "/84'"] {
                assert!(!text.contains(bad), "{name}: {bad}");
            }
            let hex = text.split(|c: char| !c.is_ascii_hexdigit()).map(str::len).max().unwrap();
            assert!(hex <= 64, "{name}: {hex} hex digits are more than an id");
        }
    }
}

/// The words of the design, in what the fixtures show and in the source of all texts.
#[test]
fn the_texts_keep_to_the_words() {
    let source = include_str!("../src/copy/notebooks.rs");
    for word in ["money", "balance", "wallet", "taproot", "prefix"] {
        assert!(!has_word(source, word), "copy/notebooks.rs: {word}");
        for (name, v) in all() {
            assert!(!has_word(&format!("{:?} {:?} {:?}", v.nbk_list, v.nbk, v.nbk_add_bitcoin), word), "{name}: {word}");
        }
    }
}

/// Not known is not nothing: no "0 sats" for a notebook that was never searched.
#[test]
fn what_is_not_known_is_never_a_zero() {
    let mut seen = 0;
    for (name, v) in all() {
        for r in v.nbk_list.rows.iter().filter(|r| r.sats.is_none()) {
            assert_eq!(r.line, "Not known yet", "{name}");
            seen += 1;
        }
        if v.ui.screen == Route::NbkNotebook && v.nbk.sats.is_none() {
            assert_eq!(v.nbk.bitcoin_line, "Not known yet", "{name}");
            assert_eq!(v.nbk.empty, NbkNotice::default(), "{name}: says that there are no notes");
            seen += 1;
        }
    }
    assert!(seen > 10, "{seen}");
}

/// The list does not show a private note, and a refused button says why.
#[test]
fn rows_and_reasons_are_filled() {
    for (name, v) in all() {
        for r in &v.nbk_list.rows {
            if r.newest == NbkNewest::Private {
                assert_eq!(r.snippet, "Private note", "{name}");
            }
        }
        let refused = matches!(v.nbk_list.new_notebook, NbkNew::Refused { .. });
        assert_eq!(refused, !v.nbk_list.new_text.is_empty(), "{name}");
        for notice in [&v.nbk_list.notice, &v.nbk.notice, &v.nbk.empty, &v.nbk_add_bitcoin.notice] {
            assert_eq!(notice.button.is_empty(), notice.way_out == NbkWayOut::Nothing, "{name}: {notice:?}");
        }
        if v.nbk_list.notice.way_out == NbkWayOut::TryAgain {
            assert_eq!(v.nbk_list.notice.button, "Try again", "{name}: the list has no search of one notebook");
        }
        for n in v.nbk.notes.iter() {
            assert!(!n.text.is_empty() && !n.from_line.is_empty() && !n.place_line.is_empty(), "{name}: {n:?}");
            assert!(n.block_time.is_none() || n.place != NbkPlace::Waiting, "{name}: a time without a block");
        }
        for w in &v.nbk.waits_for {
            assert!(!w.notice.title.is_empty() && !w.notice.text.is_empty(), "{name}: {w:?}");
            assert_eq!(w.notice.button.is_empty(), w.notice.way_out == NbkWayOut::Nothing, "{name}: {w:?}");
        }
        let a = &v.nbk_add_bitcoin;
        assert_eq!(a.address.is_empty(), a.address_qr.is_empty(), "{name}");
        if !a.address.is_empty() {
            assert_eq!(a.address_qr, qr_matrix(&a.address.to_uppercase()), "{name}");
        }
    }
}

/// No fixture from before shows anything of them.
#[test]
fn older_fixtures_are_as_before() {
    for name in fixture_names().iter().filter(|n| !n.starts_with("nbk-")) {
        let v = fixture(name).unwrap();
        let d = Views::default();
        assert!((v.nbk_list, v.nbk, v.nbk_add_bitcoin) == (d.nbk_list, d.nbk, d.nbk_add_bitcoin), "{name}");
    }
}
