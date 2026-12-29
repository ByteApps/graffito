//! What the views of the new notebooks may hold and say, over all of their fixtures.

use graffito_shell::*;

fn all() -> Vec<(&'static str, Views)> {
    let out: Vec<_> = fixture_names().iter().filter(|n| n.starts_with("nbk-")).map(|n| (*n, fixture(n).unwrap())).collect();
    assert_eq!(out.len(), 88);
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
        // A review shows the whole addresses of the outputs; nothing else of writing has one.
        let write = format!("{:?} {:?} {:?}", v.nbk_write, v.nbk_sent, v.nbk_faster);
        let review = format!("{:?}", v.nbk_review);
        let but_outputs = format!("{:?}", NbkReviewView { outputs: Vec::new(), ..v.nbk_review.clone() });
        for a in ["bcrt1qd7spv5q28348xl4myc8zmh983w5jx32cs707jh", "bcrt1qynpgs6wap6h9uvy7j0xlesew2w82qn039tzepj", "bcrt1qr7scvm07ta0ldzlrmk7rnmc9lk356yarcts3za"] {
            assert!(!write.contains(a) && !but_outputs.contains(a), "{name}: a whole address");
        }
        assert!(!others.contains("bcrt1"), "{name}: an address");
        for text in [&others, &page, &write, &review] {
            for bad in ["xprv", "xpub", "tprv", "tpub", "vprv", "vpub", "zprv", "zpub", "wpkh(", "wsh(", "tr(", "/84'"] {
                assert!(!text.contains(bad), "{name}: {bad}");
            }
            let hex = text.split(|c: char| !c.is_ascii_hexdigit()).map(str::len).max().unwrap();
            assert!(hex <= 64, "{name}: {hex} hex digits are more than an id");
        }
    }
}

fn writing(v: &Views) -> String {
    format!("{:?} {:?} {:?} {:?}", v.nbk_write, v.nbk_review, v.nbk_sent, v.nbk_faster)
}

/// The words of the design, in what the fixtures show and in the source of all texts.
#[test]
fn the_texts_keep_to_the_words() {
    let sources = [include_str!("../src/copy/notebooks.rs"), include_str!("../src/copy/notebooks_write.rs")];
    for word in ["money", "balance", "wallet", "taproot", "prefix"] {
        assert!(sources.iter().all(|s| !has_word(s, word)), "copy: {word}");
        for (name, v) in all() {
            assert!(!has_word(&format!("{:?} {:?} {:?}", v.nbk_list, v.nbk, v.nbk_add_bitcoin), word), "{name}: {word}");
            assert!(!has_word(&writing(&v), word), "{name}: {word}");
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
        assert!((&v.nbk_list, &v.nbk, &v.nbk_add_bitcoin) == (&d.nbk_list, &d.nbk, &d.nbk_add_bitcoin), "{name}");
        assert!(writing(&v) == writing(&d), "{name}");
    }
}

/// What was typed or opened is in the views, and in no `Debug` of them: not in a log, not in a
/// snapshot.
#[test]
fn no_text_and_no_password_is_ever_printed() {
    let mut seen = std::collections::BTreeSet::new();
    for (name, v) in all() {
        let printed = format!("{v:?} {v:#?}");
        for secret in [&v.nbk_write.text, &v.nbk_write.password, &v.nbk_review.text] {
            if !secret.is_empty() {
                assert!(!printed.contains(secret.as_str()), "{name}");
                seen.insert(secret.as_str().to_string());
            }
        }
    }
    assert!(seen.len() >= 8, "{seen:?}");
}

/// The page says itself whether it has to be hidden: never "no" beside a private text or a
/// password.
#[test]
fn a_page_with_private_text_says_so() {
    let (mut open, mut hidden) = (0, 0);
    for (name, v) in all() {
        let (w, r) = (&v.nbk_write, &v.nbk_review);
        if v.ui.screen == Route::NbkWrite {
            assert_eq!(w.private_text, w.readers != NbkReaders::Everyone, "{name}");
            assert!(w.private_text || w.password.is_empty(), "{name}");
        }
        if v.ui.screen == Route::NbkReview {
            assert_eq!(r.private_text, !matches!(r.what, NbkWhat::Public { .. }), "{name}");
            *(if r.private_text { &mut hidden } else { &mut open }) += 1;
        }
    }
    assert!(open > 2 && hidden > 10, "{open} {hidden}");
}

/// The words of the owner for who can read a note, on the button and over the text.
#[test]
fn the_line_and_the_button_say_the_same() {
    for (name, v) in all() {
        let (w, r) = (&v.nbk_write, &v.nbk_review);
        if v.ui.screen == Route::NbkWrite {
            let all_have_one = w.recipients.iter().all(|r| r.card == NbkHasCard::Yes);
            let (button, line) = match w.readers {
                NbkReaders::NotChosen => ("Review note", "Choose"),
                NbkReaders::Everyone => ("Review public note", "Public. Anyone can read this, forever."),
                // Never "Private" as long as somebody has no card to lock it for.
                NbkReaders::Contacts if !all_have_one => ("Review private note", "Not private yet."),
                NbkReaders::Contacts | NbkReaders::Myself => ("Review private note", "Private. Only "),
            };
            assert_eq!(w.review_button, button, "{name}");
            assert!(w.readers_line.starts_with(line), "{name}: {}", w.readers_line);
            let to_compare = w.recipients.iter().any(|r| r.card == NbkHasCard::HasToBeCompared);
            assert_eq!(w.readers_detail.contains("not compared"), to_compare, "{name}: {}", w.readers_detail);
            assert_eq!(w.can_review, w.refused.is_none(), "{name}");
            assert_eq!(w.can_review, w.refused_notice == NbkNotice::default(), "{name}");
            // A private note only if everybody has a card that can be used.
            assert!(w.readers != NbkReaders::Contacts || all_have_one || !w.can_review, "{name}");
        }
        if v.ui.screen == Route::NbkReview {
            let public = matches!(r.what, NbkWhat::Public { .. });
            assert_eq!(r.send_button, if public { "Publish public note" } else { "Send private note" }, "{name}");
            assert!(r.what_line.starts_with(if public { "Public note" } else { "Private note" }), "{name}");
            assert!(!public || r.what_line.ends_with("Anyone can read it, forever."), "{name}");
            assert_eq!(r.can_send, r.refused.is_none(), "{name}");
            assert_eq!(r.text.is_empty(), r.text_from == NbkTextFrom::NotShown, "{name}");
        }
    }
}

/// The whole cost adds up, the recipients' sats are no part of the fee, and what is not known is
/// never a number.
#[test]
fn the_costs_add_up() {
    for (name, v) in all() {
        for c in [&v.nbk_write.costs, &v.nbk_review.costs, &v.nbk_faster.costs] {
            let line = |kind| c.lines.iter().find(|l| l.kind == kind).map(|l| l.amount.clone());
            if c.lines.is_empty() {
                continue;
            }
            assert!(line(NbkCostKind::NetworkFee).is_some() && line(NbkCostKind::StaysInNotebook).is_some(), "{name}");
            match (c.fee, c.to_recipients) {
                (Some(fee), Some(theirs)) => {
                    assert_eq!(c.total, Some(fee + theirs), "{name}");
                    assert_eq!(line(NbkCostKind::SentTo).is_some(), theirs > 0, "{name}");
                }
                _ => assert_eq!(line(NbkCostKind::Total).unwrap(), "Not known yet", "{name}"),
            }
        }
        let r = &v.nbk_review;
        if v.ui.screen == Route::NbkReview {
            let ins: u64 = r.inputs.iter().map(|i| i.sats.unwrap()).sum();
            let outs: u64 = r.outputs.iter().map(|o| o.sats).sum();
            assert_eq!(ins - outs, r.costs.fee.unwrap(), "{name}: the fee is what the outputs leave");
            assert_eq!(r.details_line, format!("{} in, {} out", r.inputs.len(), r.outputs.len()), "{name}");
        }
    }
}

/// A question has answers and each has a label; the one that does harm is never the first.
#[test]
fn questions_have_a_way_back() {
    let mut seen = Vec::new();
    for (name, v) in all() {
        for q in [&v.nbk_write.question, &v.nbk_review.question] {
            assert_eq!(q.ask == NbkAsk::Nothing, *q == NbkQuestion::default(), "{name}");
            if let Some(first) = q.answers.first() {
                assert!(matches!(first.answer, NbkAnswer::NotNow | NbkAnswer::KeepPrivate), "{name}");
                assert!(q.answers.iter().all(|a| !a.label.is_empty()), "{name}");
                seen.push(q.ask);
            }
        }
    }
    assert_eq!(seen, [NbkAsk::NoLongerPrivate, NbkAsk::FirstPublicNote, NbkAsk::PayAgain]);
    let pay = fixture("nbk-review-pay-again").unwrap().nbk_review;
    assert!(pay.question.title == "Both could go through" && pay.question.text.contains("may still arrive"));
}

/// "Send again" is offered exactly where it is not known whether something arrived.
#[test]
fn send_again_only_when_it_is_not_sure() {
    for (name, v) in all() {
        let s = &v.nbk_sent;
        let unsure = matches!(s.state, NbkSending::NotSure | NbkSending::ServerRefused);
        assert_eq!(s.again_button, if unsure { "Send again" } else { "" }, "{name}");
        assert!(!unsure || s.text.contains("only one of the two can count"), "{name}");
        for w in &v.nbk.waiting {
            assert_eq!(w.offer == NbkOffer::SendAgain, !w.sent, "{name}");
        }
    }
}

/// The first version signs here, with the coins of the notebook: no field says anything else.
#[test]
fn there_is_no_field_for_other_signers_or_payers() {
    let source = include_str!("../src/view/nbk_write.rs").to_lowercase();
    for bad in ["psbt", "watch", "signer", "external", "xpub", "descriptor", "seed"] {
        assert!(!source.contains(bad), "{bad}");
    }
}
