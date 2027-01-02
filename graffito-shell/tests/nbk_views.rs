//! What the views of the new notebooks may hold and say, over all of their fixtures.

use graffito_shell::*;

#[path = "common/nbk_strings.rs"]
mod nbk_strings;
use nbk_strings::Strings;

fn all() -> Vec<(&'static str, Views)> {
    let out: Vec<_> = fixture_names().iter().filter(|n| n.starts_with("nbk-")).map(|n| (*n, fixture(n).unwrap())).collect();
    assert_eq!(out.len(), 218);
    out
}

fn has_word(text: &str, word: &str) -> bool {
    text.to_lowercase().split(|c: char| !c.is_alphabetic()).any(|w| w == word)
}

/// Never a key, a descriptor or the bytes of a transaction, an id only in its own fields, and an
/// address only on "Add bitcoin", on a review and where the owner paid it.
#[test]
fn no_view_holds_a_key_a_descriptor_or_a_transaction() {
    let mut ids = 0;
    for (name, v) in all() {
        let strings = Strings::of(&v);
        assert_eq!(strings.wrong(), None, "{name}");
        ids += strings.ids.len();
    }
    assert!(ids > 50, "{ids}");
}

/// The check above finds a private key wherever it stands, also one that is as long as an id.
#[test]
fn a_key_in_a_view_is_found() {
    let views = |name: &str| fixture(name).unwrap();
    let key = "1f".repeat(32);
    type Put = fn(&mut Views) -> &mut String;
    let fields: [(&str, Put); 41] = [
        ("nbk-list", |v| &mut v.nbk_list.rows[0].name),
        ("nbk-list", |v| &mut v.nbk_list.rows[0].snippet),
        ("nbk-list", |v| &mut v.nbk_list.new_text),
        ("nbk-notebook", |v| &mut v.nbk.name),
        ("nbk-notebook", |v| &mut v.nbk.notes[0].text),
        ("nbk-notebook", |v| &mut v.nbk.notes[0].from_line),
        ("nbk-notebook", |v| &mut v.nbk.notes[0].from_detail),
        ("nbk-notebook", |v| &mut v.nbk.notice.text),
        ("nbk-notebook-waiting", |v| &mut v.nbk.waiting[0].text),
        ("nbk-notebook-waiting", |v| &mut v.nbk.waiting[0].paid[0].line),
        ("nbk-notebook-lost", |v| &mut v.nbk.lost[0].paid[0].address),
        ("nbk-notebook-missing", |v| &mut v.nbk.missing.cards[0].name),
        ("nbk-add-bitcoin", |v| &mut v.nbk_add_bitcoin.address),
        ("nbk-write", |v| &mut v.nbk_write.recipients[0].line),
        ("nbk-write", |v| &mut v.nbk_write.recipients[0].key),
        ("nbk-write", |v| &mut v.nbk_write.readers_line),
        ("nbk-write", |v| &mut v.nbk_write.costs.lines[1].label),
        ("nbk-write-too-long", |v| &mut v.nbk_write.refused_notice.text),
        ("nbk-review", |v| &mut v.nbk_review.what_line),
        ("nbk-review", |v| &mut v.nbk_review.outputs[2].address),
        ("nbk-review-high-fee", |v| &mut v.nbk_review.warnings[0].text),
        ("nbk-review-pay-again", |v| &mut v.nbk_review.question.text),
        ("nbk-sent", |v| &mut v.nbk_sent.text),
        ("nbk-faster", |v| &mut v.nbk_faster.same_text),
        ("nbk-own-card", |v| &mut v.nbk_own_card.card_name),
        ("nbk-own-card", |v| &mut v.nbk_own_card.words.words[7]),
        ("nbk-own-card-restored", |v| &mut v.nbk_own_card.not_made_here[0].line),
        ("nbk-record-card", |v| &mut v.nbk_record_card.permanent),
        ("nbk-record-card-gone-cards", |v| &mut v.nbk_record_card.question.cards[0].name),
        ("nbk-card-settings", |v| &mut v.nbk_card_settings.cost_text),
        ("nbk-contacts", |v| &mut v.nbk_contacts.rows[0].person.name),
        ("nbk-add-contact", |v| &mut v.nbk_add_contact.card_name),
        ("nbk-add-contact-same-name", |v| &mut v.nbk_add_contact.same_name_text),
        ("nbk-contact", |v| &mut v.nbk_contact.proposed_name),
        ("nbk-contact-stopped", |v| &mut v.nbk_contact.stopped_notice.text),
        ("nbk-compare", |v| &mut v.nbk_compare.if_different),
        ("nbk-note-page", |v| &mut v.nbk_note_page.sender_text),
        ("nbk-note-page-about", |v| v.nbk_note_page.about.address.as_mut().unwrap()),
        ("nbk-close", |v| &mut v.nbk_close.stays.text),
        ("nbk-step-review-end", |v| &mut v.nbk_step_review.review.outputs[1].address),
        ("nbk-received-sats", |v| &mut v.nbk_received_sats.lines[0].label),
    ];
    for (i, (name, put)) in fields.into_iter().enumerate() {
        for bad in [key.clone(), key.to_uppercase(), format!("See {key}."), key[..32].into(), format!("K{}", "w".repeat(51))] {
            let mut v = views(name);
            *put(&mut v) = bad.clone();
            assert!(Strings::of(&v).wrong().is_some(), "{name}, field {i}: {} characters", bad.len());
        }
    }
    // What was typed is looked at too, and a name is never a whole address.
    let mut v = views("nbk-write");
    v.nbk_write.text = key.as_str().into();
    assert!(Strings::of(&v).wrong().is_some());
    let mut v = views("nbk-write-address");
    assert!(v.nbk_write.recipients[0].line.starts_with("bcrt1") && Strings::of(&v).wrong().is_none());
    v.nbk_write.readers_line = "To bcrt1qd7spv5q28348xl4myc8zmh983w5jx32cs707jh".into();
    assert!(Strings::of(&v).wrong().is_some());
    // In the field of an id only what looks like one: one digit more or less, or capitals, is wrong.
    for (id, fits) in [(key.clone(), true), (key[1..].into(), false), (format!("{key}0"), false), (key.to_uppercase(), false)] {
        let mut v = views("nbk-notebook");
        v.nbk.notes[0].id = id;
        assert_eq!(Strings::of(&v).wrong().is_none(), fits);
    }
}

/// A log or a panic message with a view in it has no note and no name of a person.
#[test]
fn debug_withholds_the_text_the_names_and_who_was_paid() {
    let person = || NbkPerson { contact: 1, name: "Xerxes-Quill".into() };
    let contact = || NbkFrom::Contact { person: person(), proof: NbkProof::SenderProof };
    let mut notes = Vec::new();
    for from in [
        contact(), NbkFrom::NotebookOf { person: person() }, NbkFrom::SaysItIsFrom { person: person() },
        NbkFrom::NotOpen { notebook_of: Some(person()) },
        NbkFrom::Contact { person: person(), proof: NbkProof::ChainNamesAnotherCard },
    ] {
        for by_you in [NbkByYou::Nothing, NbkByYou::Verified, NbkByYou::Picked { person: person() }] {
            let mut n = NbkNote::sent_by(from.clone(), None, by_you);
            assert!(n.from_line.contains("Xerxes-Quill"));
            n.text = "Marmalade under the stairs".into();
            notes.push(n);
        }
    }
    let mut v = fixture("nbk-notebook-waiting").unwrap();
    v.nbk.set_notes(notes);
    let to = "bcrt1qmarmalade";
    v.nbk.waiting[0].paid = vec![NbkPaid { person: Some(person()), address: to.into(), sats: 5, line: format!("Xerxes-Quill {to}") }];
    for printed in [format!("{v:?}"), format!("{v:#?}")] {
        for (what, secret) in [("name", "Xerxes"), ("text", "armalade"), ("text", "stairs")] {
            assert!(!printed.contains(secret), "Debug shows a {what}");
        }
        assert!(printed.contains("proven") && printed.contains("text_len"));
    }
}

/// The same for the pages of writing, over all of their fixtures: each name and each address that is
/// anywhere in them, also inside of a sentence.
#[test]
fn debug_of_writing_withholds_who_a_note_goes_to() {
    let (mut names, mut addresses) = (0, 0);
    for (name, v) in all() {
        let printed = [writing(&v), format!("{:#?} {:#?} {:#?}", v.nbk_write, v.nbk_review, v.nbk_faster)];
        let of_write = v.nbk_write.recipients.iter().map(|r| r.line.clone());
        let of_review = v.nbk_review.outputs.iter().filter_map(|o| match &o.role {
            NbkOutputRole::Recipient { name } => name.clone(),
            _ => None,
        });
        for who in of_write.chain(of_review) {
            assert!(Strings::of(&v).names.iter().any(|t| t.contains(&who)));
            assert!(printed.iter().all(|p| !p.contains(&who)), "{name}: {who}");
            names += 1;
        }
        for o in v.nbk_review.outputs.iter().filter(|o| !o.address.is_empty()) {
            assert!(printed.iter().all(|p| !p.contains(&o.address)), "{name}: {}", o.address);
            addresses += 1;
        }
        // The fixtures speak only of Ana, Ben and Mia where no field has the name.
        assert!(!["Ana", "Ben", "Mia"].iter().any(|n| printed.iter().any(|p| has_word(p, &n.to_lowercase()))), "{name}");
    }
    assert!(names > 40 && addresses > 40, "{names} {addresses}");
    let card = NbkWhat::Card { number: 2, name: "Xerxes-Quill".into(), sender_proof: true };
    let review = NbkReviewView { what: card, ..Default::default() };
    for printed in [format!("{review:?}"), format!("{review:#?}")] {
        assert!(!printed.contains("Xerxes") && printed.contains("name_len: 12"), "{printed}");
    }
}

/// `proven` and `shows_private_text` are what the types say, in every fixture.
#[test]
fn the_two_facts_about_notes_are_never_out_of_step() {
    let (mut proven, mut private) = ([0, 0], [0, 0]);
    for (name, v) in all() {
        for n in &v.nbk.notes {
            let same = NbkNote::closed_from(n.from.clone(), n.not_sure, n.by_you.clone(), n.closed);
            assert_eq!((n.proven, &n.from_line, &n.from_detail), (same.proven, &same.from_line, &same.from_detail), "{name}");
            assert_eq!(n.row_detail, same.row_detail, "{name}");
            assert_eq!(n.proven, n.from_line.starts_with("From"), "{name}: {}", n.from_line);
            proven[n.proven as usize] += 1;
        }
        let open = v.nbk.notes.iter().any(|n| matches!(n.kind, NbkKind::Private { .. }) && n.closed.is_none());
        assert_eq!(v.nbk.shows_private_text, open, "{name}");
        private[open as usize] += 1;
    }
    assert!(proven.iter().chain(&private).all(|n| *n > 0), "{proven:?} {private:?}");
    let shows = |name| fixture(name).unwrap().nbk.shows_private_text;
    assert!(shows("nbk-notebook") && !shows("nbk-notebook-locked") && !shows("nbk-notebook-closed-notes"));

    let public = NbkNote { text: "Hello".into(), ..Default::default() };
    let mut b = NbkView::default();
    b.set_notes(vec![public.clone(), NbkNote { kind: NbkKind::Private { password: true }, ..public.clone() }]);
    assert!(b.shows_private_text);
    b.set_notes(vec![public]);
    assert!(!b.shows_private_text);
}

/// Each page of writing says one thing: beside the button, at the head and in what can be chosen.
#[test]
fn the_pages_of_writing_agree_with_themselves() {
    let (mut refused, mut without, mut unread) = (0, 0, 0);
    for (name, v) in all() {
        let (w, r, f) = (&v.nbk_write, &v.nbk_review, &v.nbk_faster);
        assert_eq!(w.refused.is_none(), w.refused_short.is_empty(), "{name}");
        assert_eq!(f.refused.is_none(), f.refused_short.is_empty(), "{name}");
        assert_eq!(r.refused.is_some(), !r.back_button.is_empty(), "{name}");
        if r.refused.is_some() {
            assert!(!r.refused_short.is_empty() && r.id.is_empty() && r.send_button.is_empty() && r.costs.lines.is_empty(), "{name}");
            refused += 1;
        }
        // Somebody without a card that can be used.
        let off = w.recipients.iter().any(|to| to.card != NbkHasCard::Yes);
        assert_eq!(off, !w.private_off.is_empty(), "{name}");
        for to in &w.recipients {
            assert_eq!(to.card == NbkHasCard::Yes, to.card_text.is_empty(), "{name}");
            // Each contact has a card, and there it says the same.
            assert!(to.card != NbkHasCard::No || to.person.is_none(), "{name}");
            let row = v.nbk_contacts.rows.iter().find(|row| row.person.name == to.line);
            assert!(to.card != NbkHasCard::No || row.is_none(), "{name}: {} has a card", to.line);
            if let Some(row) = row {
                assert_eq!(Some(row.person.contact), to.person.as_ref().map(|p| p.contact), "{name}");
                assert!(to.card_text.is_empty() || row.to_line == to.card_text, "{name}: {} and {}", row.to_line, to.card_text);
            }
            without += u32::from(to.card == NbkHasCard::No);
        }
        // The fee says what of it is for the card, exactly when it goes along.
        let detail = w.costs.lines.iter().any(|line| !line.detail.is_empty());
        assert_eq!(detail, matches!(w.bring_card, NbkBringCard::Chosen { extra: Some(_) }), "{name}");
        if !r.id.is_empty() {
            let is_note = matches!(r.what, NbkWhat::Public { .. } | NbkWhat::ToContacts { .. } | NbkWhat::Myself { .. });
            assert_eq!(is_note && r.text_from == NbkTextFrom::NotShown, !r.text_missing.is_empty(), "{name}");
            assert!(!r.can_send || !r.is_unread(), "{name}");
            unread += u32::from(!r.text_missing.is_empty());
        }
        if !f.name.is_empty() {
            assert_eq!(f.back_button.is_empty(), f.speeds.contains(&f.fee_speed) && !f.costs.lines.is_empty(), "{name}");
            assert_eq!(f.back_button.is_empty(), !f.review_button.is_empty(), "{name}");
        }
        assert_eq!(v.nbk_sent.what_line.is_empty(), v.nbk_sent.what.is_none(), "{name}");
    }
    assert!(refused > 0 && without > 0 && unread > 0, "{refused} {without} {unread}");
}

fn writing(v: &Views) -> String {
    format!("{:?} {:?} {:?} {:?}", v.nbk_write, v.nbk_review, v.nbk_sent, v.nbk_faster)
}

/// The words of the design, in what the fixtures show and in the source of all texts.
#[test]
fn the_texts_keep_to_the_words() {
    // "Another wallet" is another app with the same phrase. The word is nowhere else.
    let theirs = |t: &str| t.replace("nother wallet", "nother app");
    let cards = theirs(include_str!("../src/copy/notebooks_cards.rs"));
    let sources = [include_str!("../src/copy/notebooks.rs"), include_str!("../src/copy/notebooks_write.rs"), &cards];
    let shown: Vec<_> = all().into_iter().map(|(name, v)| (name, Strings::of(&v))).collect();
    for word in ["money", "balance", "wallet", "taproot", "prefix"] {
        assert!(sources.iter().all(|s| !has_word(s, word)), "copy: {word}");
        for (name, strings) in &shown {
            assert!(!strings.all_but_ids().any(|t| has_word(&theirs(t), word)), "{name}: {word}");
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
        for notice in [
            &v.nbk_list.notice, &v.nbk.notice, &v.nbk.empty, &v.nbk_add_bitcoin.notice, &v.nbk_own_card.notice,
            &v.nbk_record_card.refused_notice, &v.nbk_card_settings.refused_notice, &v.nbk_card_settings.record_first_notice,
            &v.nbk_contacts.empty, &v.nbk_add_contact.notice, &v.nbk_contact.notice, &v.nbk_contact.stopped_notice,
            &v.nbk_compare.notice, &v.nbk_close.refused_notice, &v.nbk_step_review.review.refused_notice,
            &v.nbk_received_sats.refused_notice,
        ] {
            assert_eq!(notice.button.is_empty(), notice.way_out == NbkWayOut::Nothing, "{name}: {notice:?}");
        }
        if v.nbk_list.notice.way_out == NbkWayOut::TryAgain {
            assert_eq!(v.nbk_list.notice.button, "Try again", "{name}: the list has no search of one notebook");
        }
        for n in v.nbk.notes.iter() {
            assert!(!n.text.is_empty() && !n.from_line.is_empty() && !n.place_line.is_empty(), "{name}: {n:?}");
            assert!(n.block_time.is_none() || n.place != NbkPlace::Waiting, "{name}: a time without a block");
        }
        assert_eq!(v.nbk.gone_cards.is_empty(), v.nbk.gone_cards_title.is_empty() && v.nbk.gone_cards_text.is_empty(), "{name}");
        let missing = &v.nbk.missing;
        assert_eq!(missing.title.is_empty(), missing.text.is_empty(), "{name}");
        for asked in [&missing.ask_title, &missing.ask_text] {
            assert_eq!(asked.is_empty(), !missing.can_let_go, "{name}: a question only where they can be let go");
        }
        assert!(!missing.can_let_go || !missing.text.is_empty(), "{name}");
        assert!(missing.steps.iter().eq(missing.step_lines.iter().map(|step| &step.id)), "{name}: a line for each step");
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
        assert!(writing(&v) == writing(&d) && closing(&v) == closing(&d), "{name}");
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
            assert_eq!(w.shows_private_text, w.readers != NbkReaders::Everyone, "{name}");
            assert!(w.shows_private_text || w.password.is_empty(), "{name}");
        }
        if v.ui.screen == Route::NbkReview {
            assert_eq!(r.shows_private_text, !matches!(r.what, NbkWhat::Public { .. }), "{name}");
            *(if r.shows_private_text { &mut hidden } else { &mut open }) += 1;
        }
    }
    assert!(open > 2 && hidden > 10, "{open} {hidden}");

    let mut w = NbkWriteView::default();
    let mut r = NbkReviewView::default();
    w.set_readers(NbkReaders::Myself);
    r.set_what(NbkWhat::Myself { password: false });
    assert!(w.shows_private_text && r.shows_private_text);
    w.set_readers(NbkReaders::Everyone);
    r.set_what(NbkWhat::Public { behind: NbkBehind::Nothing });
    assert!(!w.shows_private_text && !r.shows_private_text);
}

/// A locked page has nothing of the draft, and says that the client has to empty its own fields. An
/// empty view, as after an erase, says the same.
#[test]
fn a_lock_empties_what_was_typed_here_and_in_the_client() {
    for (name, v) in all() {
        let w = &v.nbk_write;
        if v.ui.screen == Route::NbkWrite {
            assert_eq!(w.fields == NbkFields::Clear, w.refused == Some(NbkRefused::Locked), "{name}");
        }
        assert!(w.fields == NbkFields::Typing || (w.text.is_empty() && w.password.is_empty()), "{name}");
    }
    let mut w = fixture("nbk-write-password").unwrap().nbk_write;
    assert!(!w.text.is_empty() && !w.password.is_empty() && !w.recipients.is_empty());
    w.lock();
    assert!(w.text.is_empty() && w.password.is_empty() && w.recipients.is_empty() && w.readers_line.is_empty());
    assert!(w.fields == NbkFields::Clear && w.shows_private_text && !w.can_review);
    assert_eq!(w.refused_notice.way_out, NbkWayOut::Unlock);
    assert_eq!(NbkWriteView::default().fields, NbkFields::Clear);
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
            // In the fixtures nobody has a new card that could be compared: it has to be asked for.
            let to_ask = w.recipients.iter().any(|r| r.card == NbkHasCard::HasToBeCompared);
            assert_eq!(w.readers_detail.contains("new contact card"), to_ask, "{name}: {}", w.readers_detail);
            let said = [&w.readers_detail, &w.private_off, &w.refused_short, &w.refused_notice.text];
            assert!(said.into_iter().chain(w.recipients.iter().map(|r| &r.card_text)).all(|t| !t.contains("ompare")), "{name}");
            assert_eq!(w.can_review, w.refused.is_none(), "{name}");
            assert_eq!(w.can_review, w.refused_notice == NbkNotice::default(), "{name}");
            // A private note only if everybody has a card that can be used.
            assert!(w.readers != NbkReaders::Contacts || all_have_one || !w.can_review, "{name}");
        }
        if v.ui.screen == Route::NbkReview {
            assert_eq!(r.can_send, r.refused.is_none() && r.question.ask == NbkAsk::Nothing, "{name}");
            assert_eq!(r.can_send, r.may_send(), "{name}");
        }
        if v.ui.screen == Route::NbkReview && r.refused.is_none() {
            let public = matches!(r.what, NbkWhat::Public { .. });
            assert_eq!(r.send_button, if public { "Publish public note" } else { "Send private note" }, "{name}");
            assert!(r.what_line.starts_with(if public { "Public note" } else { "Private note" }), "{name}");
            assert!(!public || r.what_line.ends_with("Anyone can read it, forever."), "{name}");
            assert_eq!(r.first == NbkFirstNote::No, r.first_note == NbkNotice::default(), "{name}");
            assert_eq!(r.brings_card == NbkGoesAlong::Nothing, r.brings_card_text.is_empty(), "{name}");
            let again = matches!(r.what, NbkWhat::ToContacts { with_earlier_key: true, .. });
            assert_eq!(again, r.what_text.contains("It uses the key of an earlier note again"), "{name}");
            assert!(!r.what_detail.contains("key"), "{name}: it is not said in small");
            let password = matches!(r.what, NbkWhat::ToContacts { password: true, .. } | NbkWhat::Myself { password: true });
            assert_eq!(password, r.what_line.ends_with(", with a password."), "{name}: {}", r.what_line);
            assert_eq!(password, r.what_text.starts_with("Only you") && r.what_text.contains("the password."), "{name}: {}", r.what_text);
            let card = r.costs.lines.iter().any(|l| l.detail.ends_with("of it are for your contact card."));
            assert_eq!(card, r.brings_card == NbkGoesAlong::OwnCard, "{name}");
            assert!(!r.what_line.contains("key"), "{name}: the heading says who can read it, and no more");
            assert_eq!(r.text.is_empty(), r.text_from == NbkTextFrom::NotShown, "{name}");
        }
    }
}

/// The pages after the review do not say who alone can read a note: that a key is used again is said on the
/// review, and would be missing there.
#[test]
fn only_the_review_says_who_can_read_a_note() {
    let (mut sent, mut faster) = (0, 0);
    for (name, v) in all() {
        for (line, count) in [(&v.nbk_sent.what_line, &mut sent), (&v.nbk_faster.what_line, &mut faster)] {
            assert!(!line.contains("Only"), "{name}: {line}");
            *count += line.starts_with("Private note to ") as u32;
        }
    }
    assert!(sent > 0 && faster > 0, "{sent} {faster}");
}

/// `NbkAction::AskForCard` does nothing yet, so no page offers it.
#[test]
fn asking_for_a_card_is_not_offered_yet() {
    for (name, v) in all() {
        assert_eq!(v.nbk_write.ask_card_button, "", "{name}");
        for q in [&v.nbk_write.question, &v.nbk_review.question] {
            assert!(q.answers.iter().all(|a| a.answer != NbkAnswer::AskForCard), "{name}");
        }
    }
}

/// Every speed that is offered says what it is, with what the page counts for the chosen one.
#[test]
fn every_offered_speed_has_its_rate() {
    for (name, v) in all() {
        let (w, f) = (&v.nbk_write, &v.nbk_faster);
        if v.ui.screen == Route::NbkFaster {
            let with_rate: Vec<_> = f.speed_rates.iter().map(|of| of.speed).collect();
            let offered: Vec<_> = f.speeds.iter().copied().filter(|speed| *speed != NbkFeeSpeed::Custom).collect();
            assert_eq!(with_rate, offered, "{name}");
        }
        for (rates, speed, costs) in [(&w.speed_rates, w.fee_speed, &w.costs), (&f.speed_rates, f.fee_speed, &f.costs)] {
            let of_it = rates.iter().find(|of| of.speed == speed).map(|of| of.per_kvb);
            assert!(of_it.is_none() || costs.fee_per_kvb.is_none() || costs.fee_per_kvb == of_it, "{name}: {of_it:?} {:?}", costs.fee_per_kvb);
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
        // A refused one has nothing on it.
        if v.ui.screen == Route::NbkReview && r.refused.is_none() {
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
    assert_eq!(seen, [NbkAsk::NoLongerPrivate, NbkAsk::FirstPublicNote, NbkAsk::HighFee, NbkAsk::PayAgain]);
    let pay = fixture("nbk-review-pay-again").unwrap().nbk_review;
    assert!(pay.question.title == "Both could go through" && pay.question.text.contains("may still arrive"));
}

/// "Send again" is offered exactly where it is not known whether something arrived.
#[test]
fn send_again_only_when_it_is_not_sure() {
    let mut reviews = 0;
    for (name, v) in all() {
        let s = &v.nbk_sent;
        let unsure = matches!(s.state, NbkSending::NotSure | NbkSending::ServerRefused);
        assert_eq!(s.again_button, if unsure { "Send again" } else { "" }, "{name}");
        assert!(!unsure || s.text.contains("only one of the two can count"), "{name}");
        for w in &v.nbk.waiting {
            assert_eq!(w.offer == NbkOffer::SendAgain, !w.sent, "{name}");
        }
        // That uses the same coins, so it is no second payment.
        if let NbkReviewOf::SendAgain { id } = &v.nbk_review.of {
            let r = &v.nbk_review;
            assert!(r.question.ask != NbkAsk::PayAgain && !r.warnings.iter().any(|w| w.why == NbkWarn::BothCouldGoThrough), "{name}");
            assert!(v.nbk.waiting.iter().any(|w| w.id == *id && !w.sent), "{name}: the earlier one still waits");
            reviews += 1;
        }
    }
    assert_eq!(reviews, 1);
}

/// The first version signs here, with the coins of the notebook: no field says anything else.
#[test]
fn there_is_no_field_for_other_signers_or_payers() {
    let source = include_str!("../src/view/nbk_write.rs").to_lowercase();
    for bad in ["psbt", "watch", "signer", "external", "xpub", "descriptor", "seed"] {
        assert!(!source.contains(bad), "{bad}");
    }
}

// --- cards, contacts, who sent a note, closing ---

fn closing(v: &Views) -> String {
    format!(
        "{:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        v.nbk_own_card, v.nbk_record_card, v.nbk_card_settings, v.nbk_contacts, v.nbk_add_contact, v.nbk_contact, v.nbk_compare,
        v.nbk_note_page, v.nbk_close, v.nbk_step_review, v.nbk_bitcoin, v.nbk_received_sats, v.nbk_phrase
    )
}

/// The owner's words, whole. A change of them is a decision of the owner.
#[test]
fn turning_off_the_sender_proof_says_exactly_this() {
    let q = fixture("nbk-card-settings-turn-off").unwrap().nbk_card_settings.question;
    assert_eq!(q.title, "Turn off sender proof?");
    assert_eq!(
        q.text,
        "If this phrase is also used in another wallet, someone else’s private notes could show as yours. \
         Your contacts will need a new card from you. Private notes get slightly smaller."
    );
    assert_eq!(q.answers.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["Keep it on", "Turn off"]);
}

/// Names, addresses, check words, cards and what was typed are in the views, and in no `Debug` of
/// them.
#[test]
fn debug_of_cards_and_contacts_withholds_all_of_them() {
    let mut seen = [0; 4];
    for (name, v) in all() {
        // A notebook may be called after somebody, and its name is shown. "AllTheSame" is an answer.
        let printed = [closing(&v), format!("{v:#?}")].map(|p| p.replace("Letters with Ana", "").replace("AllTheSame", ""));
        let absent = |secret: &str| printed.iter().all(|p| !p.contains(secret));
        for w in [&v.nbk_own_card.words, &v.nbk_add_contact.words, &v.nbk_compare.words] {
            assert!(w.words.iter().all(|w| absent(&format!("\"{w}\""))), "{name}: a check word");
            seen[0] += w.words.len();
        }
        let typed = [
            &v.nbk_own_card.link, &v.nbk_record_card.card_name, &v.nbk_add_contact.card_text, &v.nbk_add_contact.contact_name,
            &v.nbk_contact.name, &v.nbk_close.address, &v.nbk_note_page.password,
        ];
        for secret in typed.into_iter().filter(|s| !s.is_empty()) {
            assert!(absent(secret.as_str()), "{name}: what was typed");
            seen[1] += 1;
        }
        if let Some(address) = &v.nbk_note_page.about.address {
            assert!(absent(address), "{name}: an address");
            seen[2] += 1;
        }
        for person in ["Ana", "Ben", "Mia", "Sam", "Noor", "Olga", "Alexandrina"] {
            assert!(!has_word(&printed[0], &person.to_lowercase()), "{name}: {person}");
            seen[3] += usize::from(Strings::of(&v).rest.iter().any(|t| t.contains(person)));
        }
    }
    assert!(seen[0] >= 80 && seen[1] > 30 && seen[2] >= 2 && seen[3] > 60, "{seen:?}");
}

/// The id of a card is printed, so it is one: never the card, its link or its name.
#[test]
fn the_id_of_a_card_is_never_the_card() {
    let mut seen = 0;
    for (name, v) in all() {
        for id in [&v.nbk_add_contact.card, &v.nbk_compare.card].into_iter().filter(|c| !c.is_empty()) {
            assert!(id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')), "{name}");
            assert!(format!("{v:?}").contains(id.as_str()), "{name}: Debug prints it");
            seen += 1;
        }
        // Where the card itself is, it is a Secret.
        assert!(v.nbk_add_contact.card_text.is_empty() || !format!("{v:?}").contains(v.nbk_add_contact.card_text.as_str()), "{name}");
    }
    assert!(seen > 6, "{seen}");
}

/// All of them are made and cloned by value: on the shell's thread (2 MiB), and on the thread of the
/// client that starts or asks (about 1 MiB on Android, 512 KiB in the background on Apple). A debug
/// build took less than 96 KiB for either when they had 9,984 bytes (2026-12-29).
#[test]
fn all_views_together_stay_small() {
    let size = std::mem::size_of::<Views>();
    assert!(size <= 11 * 1024, "{size} bytes: box the new view");
}

/// All eight words or none, and always with the line that they are no recovery phrase.
#[test]
fn the_check_words_are_never_shown_in_part_or_without_their_line() {
    let mut pages = 0;
    for (name, v) in all() {
        for w in [&v.nbk_own_card.words, &v.nbk_add_contact.words, &v.nbk_compare.words] {
            assert!(matches!(w.words.len(), 0 | 8), "{name}");
            assert_eq!(w.not_a_phrase, if w.words.is_empty() { "" } else { "These eight words are not a recovery phrase." }, "{name}");
            pages += w.words.len() / 8;
        }
        // Wherever a card can be added, its words are there, and the text says what to do if they differ.
        let a = &v.nbk_add_contact;
        assert_eq!(a.looked == NbkLooked::Asks, a.words.words.len() == 8, "{name}");
        assert_eq!(a.looked == NbkLooked::Asks, !a.buttons.is_empty() && !a.card.is_empty() && a.why.is_some(), "{name}");
        assert_eq!(a.looked == NbkLooked::Asks, a.words_detail.starts_with("If they are different"), "{name}");
        assert_eq!(a.same_name.is_some(), a.same_name_text.contains("someone else using the name"), "{name}");
    }
    assert!(pages > 10, "{pages}");
    let same = fixture("nbk-add-contact-same-name").unwrap().nbk_add_contact;
    assert!(same.contact_name.as_str() == "Ana 2" && same.text.ends_with("Your contact Ana stays as it is."));
}

/// The link, the code and the words are there only when the card can be shared.
#[test]
fn nothing_is_shared_before_it_is_in_a_block() {
    let (mut yes, mut no) = (0, 0);
    for (name, v) in all() {
        let c = &v.nbk_own_card;
        assert_eq!(c.can_share, c.may_share(), "{name}");
        assert!([!c.link.is_empty(), !c.qr.is_empty(), !c.words.words.is_empty(), !c.qr_text.is_empty()] == [c.can_share; 4], "{name}");
        assert_eq!(c.qr_text.contains("moves"), c.qr.len() > 1, "{name}");
        assert!(!c.can_share || ((c.made_here || c.accepted) && c.place != NbkPlace::Waiting), "{name}");
        if v.ui.screen == Route::NbkOwnCard {
            *(if c.can_share { &mut yes } else { &mut no }) += 1;
        }
    }
    assert!(yes >= 4 && no >= 5, "{yes} {no}");
}

/// The first answer changes nothing, no answer sends, and while a question is open the action behind
/// it is refused.
#[test]
fn questions_about_cards_have_a_way_back_and_stop_the_page() {
    let (mut cards, mut contacts) = (Vec::new(), Vec::new());
    for (name, v) in all() {
        let (own, rec, set) = (&v.nbk_own_card, &v.nbk_record_card, &v.nbk_card_settings);
        for (q, goes_on) in [(&own.question, own.can_share), (&rec.question, rec.can_review), (&set.question, set.can_make_card)] {
            assert_eq!(q.ask == NbkCardAsk::Nothing, *q == NbkCardQuestion::default(), "{name}");
            if let Some(first) = q.answers.first() {
                assert!(!goes_on && matches!(first.answer, NbkCardAnswer::NotNow | NbkCardAnswer::KeepOn), "{name}");
                assert_eq!(q.cards.is_empty(), matches!(q.ask, NbkCardAsk::TurnOffProof | NbkCardAsk::ProofAfterRestore), "{name}");
                cards.push(q.ask);
            }
        }
        assert_eq!(rec.can_review, rec.may_review() && v.ui.screen == Route::NbkRecordCard, "{name}");
        assert_eq!(set.can_make_card, set.may_make_card() && v.ui.screen == Route::NbkCardSettings, "{name}");
        let q = &v.nbk_contact.question;
        assert_eq!(q.ask == NbkContactAsk::Nothing, *q == NbkContactQuestion::default(), "{name}");
        if let Some(first) = q.answers.first() {
            assert_eq!(first.answer, NbkContactAnswer::NotNow, "{name}");
            contacts.push(q.ask);
        }
    }
    use NbkCardAsk::*;
    assert_eq!(cards, [FoundCard, GoneCards, TurnOffProof, ProofAfterRestore]);
    assert_eq!(contacts, [NbkContactAsk::Remove, NbkContactAsk::WordsDiffer]);
}

/// A lock leaves nothing of what was typed, pasted, opened or found, and the client empties its fields.
#[test]
fn a_lock_empties_the_pages_of_cards_too() {
    for (name, v) in all() {
        let (r, a, c, x) = (&v.nbk_record_card, &v.nbk_add_contact, &v.nbk_contact, &v.nbk_close);
        for (fields, typed) in [
            (r.fields, vec![&r.card_name]), (a.fields, vec![&a.card_text, &a.contact_name]), (c.fields, vec![&c.name]), (x.fields, vec![&x.address]),
        ] {
            assert!(fields == NbkFields::Typing || typed.iter().all(|t| t.is_empty()), "{name}");
        }
    }
    let page = |name| fixture(name).unwrap();
    let mut r = *page("nbk-record-card").nbk_record_card;
    let mut a = *page("nbk-add-contact").nbk_add_contact;
    let mut c = *page("nbk-contact-same-notebook").nbk_contact;
    let mut x = *page("nbk-close-address").nbk_close;
    assert!(!r.card_name.is_empty() && !a.contact_name.is_empty() && c.other.is_some() && !x.address.is_empty());
    r.lock();
    a.lock();
    c.lock();
    x.lock();
    for notice in [&r.refused_notice, &a.notice, &c.notice, &x.refused_notice] {
        assert_eq!(notice.way_out, NbkWayOut::Unlock);
    }
    assert!(!r.can_review && !x.can_review && x.refused == Some(NbkRefused::Locked));
    assert_eq!(a, NbkAddContactView { notice: a.notice.clone(), ..Default::default() });
    assert_eq!(c, NbkContactView { notice: c.notice.clone(), ..Default::default() });
    assert_eq!([r.fields, a.fields, c.fields, x.fields], [NbkFields::Clear; 4]);

    let mut n = *page("nbk-note-page-about").nbk_note_page;
    let (text, id) = (n.note.text.clone(), n.note.id.clone());
    assert!(n.shows_private_text && n.note.proven);
    n.lock();
    assert!(!n.shows_private_text && !n.note.proven && n.note.id == id && n.note.closed == Some(NbkClosed::Locked));
    assert!(n.about == NbkAboutSender::default() && !format!("{:?}", n.note).contains("Ana") && n.note.text != text);
    let mut public = *page("nbk-note-page-pick").nbk_note_page;
    public.lock();
    assert!(!public.picking && public.pick.is_empty() && public.note.text.contains("I can lend you"));
}

/// After a lock no page of cards names a contact or keeps a card. One exception: who sent a public note,
/// as in the locked notebook.
#[test]
fn a_lock_leaves_no_contact_on_a_page() {
    let mut named = 0;
    for (name, mut v) in all() {
        let people = ["Ana", "Ben", "Mia", "Noor", "Olga", "Alexandrina"];
        let public = v.nbk_note_page.note.kind == NbkKind::Public;
        (v.nbk, v.nbk_list, v.nbk_write, v.nbk_review) = Default::default();
        (v.nbk_step_review, v.nbk_bitcoin, v.nbk_faster, v.nbk_sent) = Default::default();
        // Names of notebooks, which a lock leaves.
        for notebook in [&mut v.nbk_own_card.name, &mut v.nbk_record_card.name, &mut v.nbk_close.name, &mut v.nbk_note_page.name] {
            notebook.clear();
        }
        let count = |v: &Views| Strings::of(v).rest.iter().filter(|t| people.iter().any(|p| t.contains(p))).count();
        named += count(&v);
        v.nbk_own_card.lock();
        v.nbk_record_card.lock();
        v.nbk_contacts.lock();
        v.nbk_add_contact.lock();
        v.nbk_contact.lock();
        v.nbk_compare.lock();
        v.nbk_note_page.lock();
        v.nbk_close.lock();
        assert!(count(&v) == 0 || public, "{name}");
        assert!(v.nbk_note_page.pick.is_empty() && v.nbk_contacts.rows.is_empty(), "{name}");
        assert!(v.nbk_own_card.link.is_empty() && v.nbk_own_card.qr.is_empty() && v.nbk_own_card.card_name.is_empty(), "{name}");
        for words in [&v.nbk_own_card.words, &v.nbk_add_contact.words, &v.nbk_compare.words] {
            assert!(words.words.is_empty(), "{name}");
        }
    }
    assert!(named > 100, "{named}");
}

/// What is proven of a sender is `NbkNote::proven` alone. Everything else begins with the doubt.
#[test]
fn a_note_page_confirms_only_what_is_proven() {
    let mut titles = std::collections::BTreeSet::new();
    for (name, v) in all().into_iter().filter(|(_, v)| v.ui.screen == Route::NbkNotePage) {
        let n = &v.nbk_note_page;
        let other_card = matches!(n.note.from, NbkFrom::Contact { proof: NbkProof::ChainNamesAnotherCard, .. });
        assert_eq!(n.sender_title == "Sender confirmed", n.note.proven && n.compared == NbkCompared::Compared && !other_card, "{name}");
        // The page says the same of a closed note as the list would.
        let same = NbkNote::closed_from(n.note.from.clone(), n.note.not_sure, n.note.by_you.clone(), n.note.closed);
        assert_eq!((&n.note.from_line, &n.note.from_detail), (&same.from_line, &same.from_detail), "{name}");
        assert_eq!(n.mark, NbkMark::of(&n.note), "{name}");
        assert_eq!(n.mark == NbkMark::Nothing, n.mark_button.is_empty(), "{name}");
        let open = matches!(n.note.kind, NbkKind::Private { .. }) && n.note.closed.is_none();
        assert_eq!(n.shows_private_text, open || n.fields == NbkFields::Typing, "{name}");
        // A field for the password only where that is what is missing, and nothing typed beside "Clear".
        let asked = n.note.closed == Some(NbkClosed::PasswordNeeded);
        assert!(n.fields == NbkFields::Clear || asked, "{name}");
        assert!(n.fields == NbkFields::Typing || n.password.is_empty(), "{name}");
        assert_eq!(n.fields == NbkFields::Typing, !n.password_title.is_empty(), "{name}");
        assert_eq!(n.takes_password(&n.note.id), !n.open_button.is_empty(), "{name}");
        assert_eq!(n.picking, !n.pick.is_empty(), "{name}");
        assert_eq!(n.about.address.is_some(), !n.about.address_note.is_empty(), "{name}");
        assert_eq!(!n.about.write_button.is_empty(), n.about.open && n.note.proven, "{name}");
        // The list says the same, for the notes that are in it.
        if let Some(row) = v.nbk.notes.iter().find(|r| r.id == n.note.id && r.from == n.note.from && r.by_you == n.note.by_you) {
            assert!(row.not_sure != n.note.not_sure || row.proven == n.note.proven, "{name}");
        }
        titles.insert(n.sender_title.clone());
    }
    for title in ["Sender confirmed", "Names another contact card", "Words not compared", "Says it’s from Ana", "Unknown sender", "Verified by you", "You"] {
        assert!(titles.contains(title), "{title}: {titles:?}");
    }
    let waiting = fixture("nbk-note-page-waiting").unwrap().nbk_note_page;
    assert!(waiting.sender_title.starts_with("Not proven yet") && waiting.sender_text.starts_with("Not proven"), "{}", waiting.sender_text);
    let another = fixture("nbk-note-page-names-another").unwrap().nbk_note_page;
    assert!(another.sender_text.starts_with("This note names another contact card."), "{}", another.sender_text);
}

/// "Mark as verified" is for one note: the other one of the same person has no mark.
#[test]
fn a_mark_is_for_one_note_and_not_for_its_sender() {
    let v = fixture("nbk-note-page-verified").unwrap();
    let marked = &v.nbk_note_page;
    assert!(marked.mark == NbkMark::Undo && marked.sender_text.contains("You marked this note"));
    let others: Vec<_> = v.nbk.notes.iter().filter(|n| n.from == marked.note.from && n.id != marked.note.id).collect();
    assert_eq!(others.len(), 1);
    assert!(others[0].by_you == NbkByYou::Nothing && NbkMark::of(others[0]) == NbkMark::Verify);
    let pick = fixture("nbk-note-page-pick").unwrap().nbk_note_page;
    assert!(pick.pick_text.starts_with("Only this note is marked."));
}

/// What is not known is "Not known yet", and what cannot go along is never part of what arrives.
#[test]
fn closing_shows_each_amount_as_it_was_given() {
    for (name, v) in all() {
        let (c, r) = (&v.nbk_close, &v.nbk_received_sats);
        for l in c.lines.iter().chain(&r.lines) {
            let known = match l.sum {
                NbkSum::InNotebook => c.in_notebook,
                NbkSum::NetworkFee => c.fee.or(r.fee),
                NbkSum::StaysBehind => Some(c.stays.sats),
                NbkSum::Arrives => c.arrives,
                NbkSum::FromReceived => r.sats,
                NbkSum::AddedToTheRest => r.added,
            };
            assert_eq!(l.amount == "Not known yet", known.is_none(), "{name}: {}", l.label);
            // Nothing is signed yet, so what the fee changes is an estimate, and it says so.
            let is_exact = known.is_none() || matches!(l.sum, NbkSum::InNotebook | NbkSum::FromReceived);
            assert_eq!(l.amount.starts_with("about "), !is_exact, "{name}: {}", l.label);
        }
        if v.ui.screen == Route::NbkClose {
            let tied = c.stays.coins.iter().any(|s| s.why == NbkWhyStays::BeingSpent);
            assert_eq!(tied, !c.waiting_text.is_empty(), "{name}");
            let counted: u64 = c.stays.coins.iter().filter(|s| s.why != NbkWhyStays::BeingSpent).map(|s| s.sats).sum();
            assert_eq!(c.stays.sats, counted, "{name}");
            if let (Some(has), Some(fee), Some(arrives)) = (c.in_notebook, c.fee, c.arrives) {
                assert_eq!(has, fee + arrives + counted, "{name}: what is tied up is not counted in the notebook");
            }
            assert_eq!(c.refused.is_some(), !c.refused_short.is_empty(), "{name}");
            assert!(c.refused == Some(NbkRefused::Locked) || c.arriving_text.contains("stays in this notebook"), "{name}");
        }
    }
}

/// The review of a card, a step or an end has the facts of the signed bytes, and one button.
#[test]
fn the_review_of_a_step_has_its_own_button() {
    let mut seen = std::collections::BTreeSet::new();
    for (name, v) in all().into_iter().filter(|(_, v)| v.ui.screen == Route::NbkStepReview) {
        let (s, r) = (&v.nbk_step_review, &v.nbk_step_review.review);
        assert_eq!(s.can_send, s.may_send(), "{name}");
        assert!(r.send_button.is_empty() && !r.can_send, "{name}: only `SendStep` sends it");
        assert_eq!(s.can_send, r.refused.is_none(), "{name}");
        assert_eq!(s.contacts_see.is_some(), !s.contacts_see_text.is_empty(), "{name}");
        assert_eq!(s.arrives.is_some(), r.what == NbkWhat::End, "{name}");
        if let Some(n) = s.arrives {
            assert!(r.outputs.iter().any(|o| o.sats == n), "{name}: it is the value of an output");
        }
        let ins: u64 = r.inputs.iter().map(|i| i.sats.unwrap()).sum();
        assert_eq!(ins - r.outputs.iter().map(|o| o.sats).sum::<u64>(), r.costs.fee.unwrap(), "{name}");
        assert_eq!(*v.nbk_review, NbkReviewView::default(), "{name}");
        // The flag of the review inside counts for the page: only what everyone can read is not hidden.
        assert_eq!(r.shows_private_text, !matches!(r.what, NbkWhat::Public { .. }), "{name}");
        seen.insert(s.send_button.clone());
    }
    let all: Vec<_> = seen.iter().map(String::as_str).collect();
    assert_eq!(all, ["Close notebook", "Move bitcoin", "Publish card", "Publish note and record card", "Record card"]);
}

/// A sum of which a part is not known is not known: it is never shown as a smaller one.
#[test]
fn the_bitcoin_of_all_notebooks_is_whole_or_not_known() {
    let of = |name| fixture(name).unwrap().nbk_bitcoin;
    assert_eq!((of("nbk-bitcoin").total, of("nbk-bitcoin").total_line.as_str()), (Some(34_345), "All notebooks: 34,345 sats"));
    let part = of("nbk-bitcoin-not-known");
    assert!(part.total.is_none() && part.not_known == 2 && part.total_line == "All notebooks: Not known yet");
    assert_eq!(part.not_known_text, "The total is not complete. 2 notebooks have to be searched, or could not be read.");
    let row = |sats, is_sure| NbkBitcoinRow { number: 0, name: String::new(), sats, line: String::new(), archived: true, is_sure };
    let b = NbkBitcoinView::of(vec![row(Some(u64::MAX), true), row(Some(1), true)], None, NbkWhyNotSure::Search);
    assert!(!b.notice.title.is_empty() && b.not_known == 0);
    assert!(b.total.is_none(), "it does not wrap around");
    // What was empty the last time is not said to be empty now, and what it had is said to be of then.
    let b = NbkBitcoinView::of(vec![row(Some(0), false), row(Some(700), false), row(Some(0), true), row(None, true)], None, NbkWhyNotSure::Search);
    let said: Vec<_> = b.rows.iter().map(|r| (r.sats, r.line.as_str(), r.is_sure)).collect();
    assert_eq!(said, [(None, "Not known yet", false), (Some(700), "Last seen: 700 sats", false), (Some(0), "0 sats", true), (None, "Not known yet", false)]);
    assert_eq!((b.total, b.not_known), (None, 3));
}

/// A sum is there exactly without a reason against it, and "no notebooks" is said only with the sum of 0.
#[test]
fn a_sum_of_all_notebooks_has_no_reason_against_it() {
    let (mut known, mut unknown) = (0, 0);
    for (name, v) in all().into_iter().filter(|(_, v)| v.ui.screen == Route::NbkBitcoin) {
        let b = &v.nbk_bitcoin;
        assert_eq!(b.total.is_some(), b.notice == NbkNotice::default(), "{name}");
        assert!(b.total.is_none() || b.rows.iter().all(|row| row.is_sure), "{name}");
        assert_eq!(!b.empty_text.is_empty(), b.total.is_some() && b.rows.is_empty(), "{name}");
        assert!(b.rows.iter().all(|row| row.is_sure || row.sats != Some(0)), "{name}");
        assert!(!b.is_searching || b.notice.button.is_empty(), "{name}");
        *(if b.total.is_some() { &mut known } else { &mut unknown }) += 1;
    }
    assert_eq!((known, unknown), (3, 9));
}
