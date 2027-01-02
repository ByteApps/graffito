//! The fixtures of contact cards, contacts, who sent a note, closing and the bitcoin of all
//! notebooks: each draft and each state of `view/nbk_cards.rs`. Everything is invented, as in
//! [`crate::fixture_notebooks`]; the check words belong to no card and to no
//! recovery phrase, and the links and names, which the views hold as `Secret`, lead nowhere.

use crate::copy::notebooks as list_text;
use crate::copy::notebooks_cards as text;
use crate::copy::notebooks_write as write_text;
use crate::fixture_notebooks::{id, list, notebook, person, A1, A3, A5, ALL_SATS, LONG_NAME, LONG_PERSON};
use crate::fixture_notebooks_write::{data, output, review};
use crate::qr::qr_matrix;
use crate::route::Route;
use crate::view::*;

/// The states next to the twelve pages that have a route of their own. In the order of
/// `fixture::VARIANTS`.
pub(crate) const STATES: &[&str] = &[
    "nbk-own-card-published", "nbk-own-card-none", "nbk-own-card-waits", "nbk-own-card-found",
    "nbk-own-card-restored", "nbk-own-card-record-first", "nbk-own-card-passed-on", "nbk-own-card-locked",
    "nbk-own-card-long",
    "nbk-record-card-first", "nbk-record-card-again", "nbk-record-card-gone-cards", "nbk-record-card-name-too-long",
    "nbk-record-card-pay-first", "nbk-record-card-no-bitcoin", "nbk-record-card-locked", "nbk-record-card-sats-first",
    "nbk-card-settings-off", "nbk-card-settings-turn-off", "nbk-card-settings-after-restore",
    "nbk-card-settings-without-proof", "nbk-card-settings-sats-first",
    "nbk-contacts-empty", "nbk-contacts-long",
    "nbk-add-contact-paste", "nbk-add-contact-looking", "nbk-add-contact-same-name", "nbk-add-contact-next-card",
    "nbk-add-contact-next-not-taken", "nbk-add-contact-own", "nbk-add-contact-held", "nbk-add-contact-old",
    "nbk-add-contact-of-contact", "nbk-add-contact-takes",
    "nbk-add-contact-takes-not-compared", "nbk-add-contact-look-again",
    "nbk-add-contact-unreadable", "nbk-add-contact-waits", "nbk-add-contact-no-name", "nbk-add-contact-locked",
    "nbk-add-contact-long",
    "nbk-contact-compared", "nbk-contact-stopped", "nbk-contact-stopped-before", "nbk-contact-same-notebook",
    "nbk-contact-broken", "nbk-contact-ended", "nbk-contact-new-name", "nbk-contact-remove",
    "nbk-contact-words-differ", "nbk-contact-locked",
    "nbk-compare-locked",
    "nbk-note-page-not-compared", "nbk-note-page-says", "nbk-note-page-unknown", "nbk-note-page-pick",
    "nbk-note-page-verified", "nbk-note-page-picked", "nbk-note-page-about", "nbk-note-page-about-unknown",
    "nbk-note-page-waiting", "nbk-note-page-names-another", "nbk-note-page-own", "nbk-note-page-locked",
    "nbk-note-page-marked-waiting", "nbk-note-page-asks-password", "nbk-note-page-wrong-password",
    "nbk-note-page-no-memory", "nbk-note-page-opening", "nbk-note-page-look-again",
    "nbk-note-page-opened", "nbk-note-page-closed-again",
    "nbk-close-not-chosen", "nbk-close-address", "nbk-close-bad-address", "nbk-close-waiting", "nbk-close-join-first",
    "nbk-close-wait-for-a-block", "nbk-close-search-first", "nbk-close-locked",
    "nbk-close-pay-again", "nbk-close-preparing", "nbk-close-join-preparing", "nbk-close-estimating", "nbk-close-only-address",
    "nbk-close-server-missing", "nbk-close-no-bitcoin", "nbk-close-waits", "nbk-close-nothing-known",
    "nbk-close-long",

    "nbk-step-review-hash", "nbk-step-review-asked", "nbk-step-review-note-and-card", "nbk-step-review-end",
    "nbk-step-review-end-address", "nbk-step-review-join", "nbk-step-review-received", "nbk-step-review-wrong",
    "nbk-bitcoin-not-known", "nbk-bitcoin-empty", "nbk-bitcoin-long",
    "nbk-bitcoin-searching", "nbk-bitcoin-first-search", "nbk-bitcoin-unreachable",
    "nbk-bitcoin-end-not-seen", "nbk-bitcoin-none-found", "nbk-bitcoin-more",
    "nbk-bitcoin-not-asked", "nbk-bitcoin-locked",

    "nbk-received-sats-too-small", "nbk-received-sats-nothing", "nbk-received-sats-more-steps",
    "nbk-received-sats-wait-for-a-block", "nbk-received-sats-not-asked", "nbk-received-sats-pay-again",
    "nbk-backup-words",
];

const MY_WORDS: [&str; 8] = ["river", "lamp", "orbit", "maple", "garden", "ticket", "ocean", "pencil"];
const ANA_WORDS: [&str; 8] = ["castle", "frost", "pilot", "engine", "saddle", "window", "coral", "tunnel"];
const OTHER_WORDS: [&str; 8] = ["stone", "violin", "harbor", "mountain", "mushroom", "rocket", "island", "velvet"];
const LONG_LINK: &str = "https://example.invalid/card#the-whole-card-would-stand-here";
const SHORT_LINK: &str = "https://example.invalid/c#a-short-pointer";
const HAS: u64 = 24_300;

// --- the own card ---

/// Draft 08.
fn own_card(form: NbkCardForm, name: &str) -> NbkOwnCardView {
    let parts: Vec<String> = match form {
        NbkCardForm::Whole => vec![SHORT_LINK.into()],
        NbkCardForm::Hash | NbkCardForm::HashBehindNote => (1..=4).map(|n| format!("{LONG_LINK} {n}/4")).collect(),
    };
    let place = NbkPlace::Final { height: 231_100 };
    let whole = form == NbkCardForm::Whole;
    let mut c = NbkOwnCardView {
        number: 0,
        name: "Diary".into(),
        state: NbkOwnCardState::Ready,
        intro: text::own_card_intro("Diary"),
        card_number: Some(0),
        card_name: name.into(),
        form,
        sender_proof: true,
        made_here: true,
        place,
        link: if whole { SHORT_LINK } else { LONG_LINK }.into(),
        qr_text: text::qr_text(parts.len()).into(),
        qr: parts.iter().map(|p| qr_matrix(p)).collect(),
        words: NbkCheckWords::of(MY_WORDS),
        publish_button: if whole { "" } else { text::PUT_ON_BITCOIN }.into(),
        publish_text: if whole { "" } else { text::PUT_ON_BITCOIN_TEXT }.into(),
        chain: Some(NbkOwnChain { stands: NbkStands::Open, by: id(300), waits: false, text: String::new() }),
        ..Default::default()
    };
    c.settle();
    c
}

fn no_own_card(why: NbkNoCard, record: &str) -> NbkOwnCardView {
    NbkOwnCardView {
        number: 0,
        name: "Diary".into(),
        state: NbkOwnCardState::Refused,
        notice: text::no_card(&why),
        refused: Some(why),
        record_button: record.into(),
        ..Default::default()
    }
}

fn restored(number: u8, name: &str, sender_proof: bool) -> NbkRestoredCard {
    NbkRestoredCard { number, name: name.into(), sender_proof, line: text::restored_line(number, name, sender_proof) }
}

fn found_card(n: u64, name: &str) -> NbkCard {
    NbkCard { key: id(n), number: Some(1), name: name.into() }
}

fn own_card_state(name: &str) -> NbkOwnCardView {
    let mut c = own_card(NbkCardForm::Hash, "Sam");
    match name {
        "published" => c = own_card(NbkCardForm::Whole, "Sam"),
        "none" => c = no_own_card(NbkNoCard::NoCardYet, text::MAKE_CARD),
        "waits" => {
            c.state = NbkOwnCardState::Waits;
            c.intro.clear();
            c.place = NbkPlace::Waiting;
            c.waits = vec![NbkStillWaits::CardInABlock, NbkStillWaits::PaymentInABlock { index: 20 }];
            c.notice = text::still_waits(&c.waits);
            (c.publish_button, c.publish_text) = Default::default();
        }
        "found" => {
            c.made_here = false;
            c.sender_proof = false;
            c.question = text::card_question(NbkCardAsk::FoundCard, "Diary", vec![found_card(301, "Sam")]);
        }
        "restored" => {
            // The owner said "It is my card" about it.
            (c.made_here, c.accepted) = (false, true);
            c.restored = vec![restored(0, "Sam", true), restored(1, "", false)];
            c.restored_text = text::LOOK_AT_RESTORED.into();
            c.not_made_here = ["Sam S.", ""]
                .iter()
                .zip(302..)
                .map(|(name, n)| NbkCardNotMadeHere { id: id(n), name: name.to_string(), line: text::not_made_here_line(name) })
                .collect();
            c.not_made_here_text = text::NOT_MADE_HERE.into();
        }
        "record-first" => {
            c = no_own_card(NbkNoCard::RecordFirst { why: NbkWhyRecord::ChainIsNotOpen }, text::RECORD_AGAIN);
            c.chain = Some(NbkOwnChain { stands: NbkStands::Broken, by: id(304), waits: false, text: text::own_chain(NbkStands::Broken, false) });
        }
        "passed-on" => {
            c = no_own_card(NbkNoCard::RecordFirst { why: NbkWhyRecord::ChainIsNotOpen }, text::RECORD_AGAIN);
            c.chain = Some(NbkOwnChain { stands: NbkStands::PassedOn, by: id(304), waits: true, text: text::own_chain(NbkStands::PassedOn, true) });
        }
        "locked" => c.lock(),
        "long" => {
            c = own_card(NbkCardForm::Hash, LONG_PERSON);
            c.name = LONG_NAME.into();
            c.intro = text::own_card_intro(LONG_NAME);
        }
        _ => unreachable!("{name} is in STATES"),
    }
    c.settle();
    c
}

/// Draft 08b. `about`: only drafts know it so far.
fn record_card(which: NbkWhichCard, form: NbkCardForm, name: &str, about: Option<u64>) -> NbkRecordCardView {
    let mut r = NbkRecordCardView {
        number: 0,
        name: "Diary".into(),
        which,
        form,
        title: text::record_title(which, form).into(),
        intro: text::record_intro(which, form).into(),
        what_you_get: text::what_you_get(form),
        fields: NbkFields::Typing,
        card_name: name.into(),
        about,
        cost_line: text::record_cost(about, "Diary"),
        permanent: text::record_permanent(form, name),
        review_button: text::record_button(form).into(),
        ..Default::default()
    };
    r.can_review = r.may_review();
    r
}

fn record_card_state(name: &str) -> NbkRecordCardView {
    use NbkCardForm::{Hash, Whole};
    let mut r = record_card(NbkWhichCard::Next, Hash, "Sam", None);
    let refuse = |r: &mut NbkRecordCardView, why: NbkNoCard| {
        r.refused_notice = text::no_card(&why);
        r.refused = Some(why);
    };
    match name {
        "first" => {}
        "again" => r = record_card(NbkWhichCard::Again, Hash, "Sam S.", Some(312)),
        "gone-cards" => r.question = text::card_question(NbkCardAsk::GoneCards, "Diary", vec![found_card(305, "Sam")]),
        "name-too-long" => {
            r = record_card(NbkWhichCard::Again, Hash, &LONG_PERSON.repeat(9), None);
            refuse(&mut r, NbkNoCard::Fault { why: NbkCardFault::Name });
        }
        "pay-first" => refuse(&mut r, NbkNoCard::PayAddressFirst { index: 20, least: 294 }),
        "no-bitcoin" => {
            r = record_card(NbkWhichCard::Again, Whole, "Sam", Some(3_300));
            refuse(&mut r, NbkNoCard::Refused { why: NbkRefused::NotEnoughBitcoin });
        }
        "sats-first" => {
            refuse(&mut r, NbkNoCard::Refused { why: NbkRefused::EmptyMailboxFirst });
            r.move_received_button = text::MOVE_RECEIVED.into();
        }
        "locked" => r.lock(),
        _ => unreachable!("{name} is in STATES"),
    }
    r.can_review = r.may_review();
    r
}

/// Draft 09.
fn card_settings(proof: NbkSenderProof, card_has_proof: Option<bool>) -> NbkCardSettingsView {
    let mut s = NbkCardSettingsView {
        number: 0,
        name: "Diary".into(),
        sender_proof: proof,
        proof_text: text::PROOF.into(),
        card_has_proof,
        new_card_text: text::NEW_CARD.into(),
        new_card_button: text::NEW_CARD_BUTTON.into(),
        ..Default::default()
    };
    if card_has_proof == Some(false) {
        (s.about, s.about_per_note) = (Some(312), Some(38));
        s.cost_text = text::proof_cost(s.about, s.about_per_note, "Diary");
    }
    s.can_make_card = s.may_make_card();
    s
}

fn card_settings_state(name: &str) -> NbkCardSettingsView {
    let mut s = card_settings(NbkSenderProof::On, Some(true));
    match name {
        "off" => s = card_settings(NbkSenderProof::Off, Some(false)),
        // Draft 10.
        "turn-off" => s.question = text::card_question(NbkCardAsk::TurnOffProof, "Diary", Vec::new()),
        // Draft 15.
        "after-restore" => {
            s = card_settings(NbkSenderProof::OnAskOnce, Some(false));
            s.question = text::card_question(NbkCardAsk::ProofAfterRestore, "Diary", Vec::new());
        }
        "without-proof" => {
            s = card_settings(NbkSenderProof::On, Some(false));
            s.record_first = Some(NbkWhyRecord::WithoutProof);
            s.record_first_notice = text::why_record(NbkWhyRecord::WithoutProof);
        }
        "sats-first" => {
            let why = NbkNoCard::Refused { why: NbkRefused::EmptyMailboxFirst };
            s.refused_notice = text::no_card(&why);
            s.refused = Some(why);
            s.move_received_button = text::MOVE_RECEIVED.into();
        }
        _ => unreachable!("{name} is in STATES"),
    }
    s.can_make_card = s.may_make_card();
    s
}

// --- contacts ---

fn contact_row(contact: u32, name: &str, compared: NbkCompared, chain: NbkContactChain, stopped: bool) -> NbkContactRow {
    let line = text::contact_line(compared, chain, stopped);
    let waits = matches!(chain, NbkContactChain::Broken | NbkContactChain::Ended | NbkContactChain::NotRecorded);
    NbkContactRow { person: person(contact, name), compared, chain, stopped, to_line: text::to_line(waits, &line), line }
}

fn contacts(rows: Vec<NbkContactRow>) -> NbkContactsView {
    NbkContactsView {
        empty: if rows.is_empty() { text::no_contacts() } else { NbkNotice::default() },
        rows,
        add_button: text::ADD_CONTACT.into(),
    }
}

fn all_contacts() -> NbkContactsView {
    use NbkCompared::{Compared, NotCompared};
    contacts(vec![
        contact_row(1, "Ana", Compared, NbkContactChain::Checked, false),
        contact_row(2, "Ben", NotCompared, NbkContactChain::Checked, false),
        contact_row(3, "Mia", Compared, NbkContactChain::Broken, false),
        contact_row(4, "Noor", NotCompared, NbkContactChain::Ended, false),
        contact_row(5, "Olga", Compared, NbkContactChain::Checked, true),
    ])
}

/// The contacts beside a draft: without those who are in it and have no card, for they are none.
pub(crate) fn contacts_but(draft: &NbkWriteView) -> NbkContactsView {
    let mut all = all_contacts();
    all.rows.retain(|row| !draft.recipients.iter().any(|r| r.person.is_none() && r.line == row.person.name));
    all
}

/// Draft 11 for a new contact, and what is different for one who is there already.
fn asks(name: &str, words: [&str; 8], whose: Option<NbkPerson>, why: NbkWhyAsked, same_name: Option<NbkPerson>) -> NbkAddContactView {
    let looked = NbkLooked::Asks;
    let known = same_name.is_some();
    let new = whose.is_none();
    let (title, body) = text::looked(&looked, same_name.as_ref().map(|p| p.name.as_str()), whose.as_ref().map(|p| p.name.as_str()));
    let taken: Vec<String> = same_name.iter().map(|p| p.name.clone()).collect();
    let theirs = whose.as_ref().map_or(name, |p| p.name.as_str()).to_string();
    let button = |add| NbkAddButton { add, label: text::add_label(add, known, new).into() };
    NbkAddContactView {
        why_text: text::why_asked(why, &theirs, "Ben", false),
        whose,
        fields: NbkFields::Typing,
        looked,
        title,
        text: body,
        card: id(310),
        card_name: name.into(),
        card_has_proof: Some(why != NbkWhyAsked::WithoutProof),
        why: Some(why),
        same_name_text: same_name.as_ref().map_or_else(String::new, |p| text::same_name(&p.name)),
        same_name,
        contact_name: if new { text::second_name(name, &taken) } else { theirs.clone() }.into(),
        contact_name_note: if new && !known { text::NAME_ON_CARD.into() } else { String::new() },
        words: NbkCheckWords::of(words),
        words_title: text::DO_THEY_MATCH.into(),
        words_text: text::compare_with(&theirs),
        words_detail: text::words_detail(&theirs, known),
        buttons: vec![button(NbkAddAs::WordsMatch), button(NbkAddAs::WithoutComparing)],
        without_text: if known { text::SECOND_WITHOUT_COMPARING.into() } else { text::without_comparing(&theirs) },
        leave_button: if known { text::DONT_ADD.into() } else { String::new() },
        ..Default::default()
    }
}

fn looked(what: NbkLooked) -> NbkAddContactView {
    let (title, body) = text::looked(&what, None, None);
    let notice = match what {
        NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { why: NbkUnfinished::WaitsForABlock } } => text::card_waits("Ana"),
        NbkLooked::NotAccepted { why } => text::not_accepted(why),
        _ => NbkNotice::default(),
    };
    let card_text = if what == NbkLooked::NotAsked { "" } else { LONG_LINK }.into();
    NbkAddContactView { fields: NbkFields::Typing, card_text, looked: what, title, text: body, notice, ..Default::default() }
}

fn add_contact_state(name: &str) -> NbkAddContactView {
    let ana = || person(1, "Ana");
    let new = NbkWhyAsked::NewContact;
    match name {
        "paste" => looked(NbkLooked::NotAsked),
        "looking" => looked(NbkLooked::Looking),
        // Draft 22.
        "same-name" => asks("Ana", OTHER_WORDS, None, new, Some(ana())),
        "next-card" => NbkAddContactView { same_keys: true, ..asks("Ana", OTHER_WORDS, Some(ana()), NbkWhyAsked::ChainBroken, None) },
        "next-not-taken" => {
            let why = NbkWhyAsked::NotTaken { why: NbkNotTaken::NamedBy { contact: 2 } };
            asks("Ana", OTHER_WORDS, Some(ana()), why, None)
        }
        "own" => looked(NbkLooked::YourOwn),
        "held" => looked(NbkLooked::AlreadyHeld { person: ana(), in_use: true }),
        "old" => looked(NbkLooked::AlreadyHeld { person: ana(), in_use: false }),
        "of-contact" => looked(NbkLooked::OfContact { person: ana() }),
        "takes" => looked(NbkLooked::Takes { person: ana(), compared: NbkCompared::Compared }),
        "takes-not-compared" => looked(NbkLooked::Takes { person: ana(), compared: NbkCompared::NotCompared }),
        "look-again" => looked(NbkLooked::LookAgain),
        "unreadable" => looked(NbkLooked::NotAccepted { why: NbkNotAccepted::Unreadable }),
        "waits" => looked(NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { why: NbkUnfinished::WaitsForABlock } }),
        "no-name" => asks("", OTHER_WORDS, None, new, None),
        "locked" => {
            let mut a = asks("Ana", ANA_WORDS, None, new, None);
            a.lock();
            a
        }
        "long" => asks(&LONG_PERSON.repeat(2), OTHER_WORDS, None, new, None),
        _ => unreachable!("{name} is in STATES"),
    }
}

/// Draft 19 when `compared` says so.
fn contact(name: &str, compared: NbkCompared, chain: NbkContactChain) -> NbkContactView {
    let open = !matches!(chain, NbkContactChain::Broken | NbkContactChain::Ended | NbkContactChain::NotRecorded);
    NbkContactView {
        person: Some(person(1, name)),
        fields: NbkFields::Typing,
        name: name.into(),
        compared,
        compared_text: text::compared(compared, name),
        compare_button: text::compare_words(compared, chain).into(),
        card_has_proof: true,
        chain,
        chain_text: text::contact_chain(chain, name, false),
        new_card_button: if open { String::new() } else { text::LOOK_AT_NEW_CARD.into() },
        can_get_private: Some(if open { NbkHasCard::Yes } else { NbkHasCard::HasToBeCompared }),
        write_button: text::write_to(name),
        remove_button: text::REMOVE_CONTACT.into(),
        write_refused: if open { String::new() } else { text::write_refused(name) },
        ..Default::default()
    }
}

fn stopped(why: Option<NbkNotTaken>) -> NbkContactView {
    let other = why.filter(|w| matches!(w, NbkNotTaken::OfContact { .. } | NbkNotTaken::NamedBy { .. })).map(|_| person(2, "Ben"));
    NbkContactView {
        stopped: true,
        not_taken: why,
        stopped_notice: text::not_taken(why, "Ana", other.as_ref().map_or("", |p| p.name.as_str())),
        other,
        new_card_button: text::LOOK_AT_NEW_CARD.into(),
        ..contact("Ana", NbkCompared::Compared, NbkContactChain::Checked)
    }
}

fn contact_state(name: &str) -> NbkContactView {
    use NbkCompared::{Compared, NotCompared};
    let mut c = contact("Ana", NotCompared, NbkContactChain::Checked);
    match name {
        "compared" => c = contact("Ana", Compared, NbkContactChain::Checked),
        "stopped" => c = stopped(Some(NbkNotTaken::OldKeys)),
        "stopped-before" => c = stopped(None),
        "same-notebook" => c = stopped(Some(NbkNotTaken::OfContact { contact: 2 })),
        "broken" => c = contact("Ana", Compared, NbkContactChain::Broken),
        "ended" => c = contact("Ana", NotCompared, NbkContactChain::Ended),
        "new-name" => {
            c = contact("Ana", Compared, NbkContactChain::Checked);
            c.proposed_name = "Ana-Maria".into();
            c.proposed_name_text = text::proposed_name("Ana-Maria");
        }
        "remove" => c.question = text::contact_question(NbkContactAsk::Remove, "Ana"),
        "words-differ" => c.question = text::contact_question(NbkContactAsk::WordsDiffer, "Ana"),
        "locked" => c.lock(),
        _ => unreachable!("{name} is in STATES"),
    }
    c
}

/// Draft 19b.
fn compare() -> NbkCompareView {
    NbkCompareView {
        person: Some(person(1, "Ana")),
        card: id(311),
        words: NbkCheckWords::of(ANA_WORDS),
        text: text::compare_with("Ana"),
        if_different: text::if_different("Ana"),
        match_button: text::words_said(NbkWordsSaid::Match).into(),
        differ_button: text::words_said(NbkWordsSaid::Differ).into(),
        notice: NbkNotice::default(),
    }
}

// --- one note ---

fn page(note: NbkNote, compared: NbkCompared) -> NbkNoteView {
    let mut n = NbkNoteView { number: 0, name: "Diary".into(), ..Default::default() };
    n.set_note(note, compared);
    n
}

/// A note of `fixture_notebooks::notebook`, so that the list and the page show the same.
fn from_list(place: usize) -> NbkNote {
    notebook().notes.swap_remove(place)
}

/// The same note with another sender.
fn sent_by(place: usize, from: NbkFrom, not_sure: Option<NbkNotSure>, by_you: NbkByYou) -> NbkNote {
    closed_from(place, from, not_sure, by_you, None)
}

fn closed_from(place: usize, from: NbkFrom, not_sure: Option<NbkNotSure>, by_you: NbkByYou, closed: Option<NbkClosed>) -> NbkNote {
    let n = from_list(place);
    let sender = NbkNote::closed_from(from, not_sure, by_you, closed);
    NbkNote {
        closed,
        from: sender.from,
        not_sure,
        by_you: sender.by_you,
        proven: sender.proven,
        from_line: sender.from_line,
        from_detail: sender.from_detail,
        row_detail: sender.row_detail,
        ..n
    }
}

/// `behind`: of an unknown sender only.
fn about(address: &str, proven: Option<&str>, behind: NbkCardBehind) -> NbkAboutSender {
    let (behind_text, behind_button) = text::card_behind(behind, None);
    NbkAboutSender {
        open: true,
        address: Some(address.into()),
        address_label: text::SENT_FROM.into(),
        address_note: text::address_note(proven.is_some()).into(),
        behind,
        behind_text: behind_text.into(),
        behind_button: behind_button.into(),
        write_button: proven.map_or_else(String::new, text::write_to),
    }
}

/// Drafts 37 to 37c: a note with a password, before it is opened.
fn asks_password(state: NbkNotePassword, typed: &str) -> NbkNoteView {
    let kind = NbkKind::Private { password: true };
    let closed = Some(NbkClosed::PasswordNeeded);
    let from = NbkFrom::NotOpen { notebook_of: Some(person(1, "Ana")) };
    let note = NbkNote { kind, text: list_text::note_text(kind, closed, ""), ..closed_from(1, from, None, NbkByYou::Nothing, closed) };
    let mut n = page(note, NbkCompared::NoContact);
    n.set_password(state, typed.into());
    n
}

fn opened_with_password() -> NbkNoteView {
    page(NbkNote { kind: NbkKind::Private { password: true }, ..from_list(1) }, NbkCompared::Compared)
}

fn note_state(name: &str) -> NbkNoteView {
    use NbkCompared::{Compared, NoContact, NotCompared};
    let ana = || person(1, "Ana");
    let contact = |proof| NbkFrom::Contact { person: ana(), proof };
    let nothing = NbkByYou::Nothing;
    match name {
        // Drafts 12b, 13, 13b, 13c, 14 and 14b.
        "not-compared" => page(from_list(1), NotCompared),
        "says" => page(from_list(2), Compared),
        "unknown" => page(from_list(3), NoContact),
        "pick" => NbkNoteView {
            picking: true,
            pick: vec![ana(), person(2, "Ben")],
            pick_title: text::WHO_SENT.into(),
            pick_text: text::ONLY_THIS_NOTE.into(),
            ..page(from_list(3), NoContact)
        },
        "verified" => page(from_list(4), Compared),
        "picked" => page(sent_by(3, NbkFrom::Unknown, None, NbkByYou::Picked { person: ana() }), NoContact),
        // Drafts 25 and 25b. The engine gives no address yet, so only these two have one.
        "about" => NbkNoteView { about: about(A3, Some("Ana"), NbkCardBehind::NotAsked), ..page(from_list(1), Compared) },
        "about-unknown" => NbkNoteView { about: about(A5, None, NbkCardBehind::SameNotebook), ..page(from_list(3), NoContact) },
        "waiting" => page(
            NbkNote { place: NbkPlace::Waiting, place_line: list_text::place_line(NbkPlace::Waiting), block_time: None, ..sent_by(1, contact(NbkProof::SenderProof), Some(NbkNotSure::Waiting), nothing) },
            Compared,
        ),
        "marked-waiting" => page(
            NbkNote {
                place: NbkPlace::Waiting,
                place_line: list_text::place_line(NbkPlace::Waiting),
                block_time: None,
                ..sent_by(1, contact(NbkProof::SenderProof), Some(NbkNotSure::Waiting), NbkByYou::Picked { person: person(2, "Ben") })
            },
            Compared,
        ),
        "asks-password" => asks_password(NbkNotePassword::Asked, ""),
        "wrong-password" => asks_password(NbkNotePassword::Wrong, "blue kettle"),
        "no-memory" => asks_password(NbkNotePassword::NotEnoughMemory, "blue kettle"),
        "opening" => asks_password(NbkNotePassword::Working, "blue kettle"),
        "look-again" => asks_password(NbkNotePassword::LookAgain, ""),
        "opened" => opened_with_password(),
        "closed-again" => {
            let mut n = opened_with_password();
            n.lock();
            n
        }
        "names-another" => page(sent_by(1, contact(NbkProof::ChainNamesAnotherCard), None, nothing), Compared),
        "own" => page(from_list(5), NoContact),
        "locked" => {
            let mut n = page(from_list(1), Compared);
            n.about = about(A3, Some("Ana"), NbkCardBehind::NotAsked);
            n.lock();
            n
        }
        _ => unreachable!("{name} is in STATES"),
    }
}

// --- closing ---

fn stays(coins: &[(u64, NbkWhyStays)], line: &str) -> NbkStays {
    let being = |w: NbkWhyStays| w == NbkWhyStays::BeingSpent;
    NbkStays {
        sats: coins.iter().filter(|c| !being(c.1)).map(|c| c.0).sum(),
        coins: coins.iter().map(|(sats, why)| NbkStayingCoin { sats: *sats, why: *why }).collect(),
        text: line.into(),
    }
}

/// Draft 17. The numbers are given one by one, as the engine will.
fn close(to: NbkCloseTo) -> NbkCloseView {
    let small = NbkWhyStays::TooSmall;
    let (has, fee, left, arrives) = (Some(HAS), Some(1_300), Some(588), Some(22_412));
    let mut c = NbkCloseView {
        number: 0,
        name: "Diary".into(),
        title: text::close_title("Diary"),
        intro: text::CLOSE_INTRO.into(),
        to,
        notebooks: vec![
            NbkCloseChoice { number: 1, name: "Letters with Ana".into() },
            NbkCloseChoice { number: 2, name: "Shop log".into() },
        ],
        fields: NbkFields::Typing,
        in_notebook: has,
        fee,
        arrives,
        lines: vec![
            text::sum_line(NbkSum::InNotebook, has),
            text::sum_line(NbkSum::NetworkFee, fee),
            text::sum_line(NbkSum::StaysBehind, left),
            text::sum_line(NbkSum::Arrives, arrives),
        ],
        stays: closing_stays(&[(294, small), (294, small)]),
        stays_detail: text::close_stays_detail(&stays(&[(294, small)], "")),
        arriving_text: text::CLOSE_ARRIVING.into(),
        contacts_text: text::CLOSE_CONTACTS.into(),
        review_button: text::REVIEW.into(),
        can_review: true,
        ..Default::default()
    };
    if to == NbkCloseTo::Address {
        c.address = A5.into();
    }
    c
}

fn closing_stays(coins: &[(u64, NbkWhyStays)]) -> NbkStays {
    let all = stays(coins, "");
    NbkStays { text: text::close_stays(&all.coins, all.sats), ..all }
}

/// Nothing is known of what closing would do, but what it holds.
fn close_refused(to: NbkCloseTo, why: NbkRefused) -> NbkCloseView {
    NbkCloseView {
        fee: None,
        arrives: None,
        lines: vec![
            text::sum_line(NbkSum::InNotebook, Some(HAS)),
            text::sum_line(NbkSum::NetworkFee, None),
            text::sum_line(NbkSum::Arrives, None),
        ],
        stays: NbkStays::default(),
        stays_detail: String::new(),
        can_review: false,
        refused_notice: text::close_refused(&why),
        refused_short: text::close_refused_short(&why),
        refused: Some(why),
        ..close(to)
    }
}

fn close_state(name: &str) -> NbkCloseView {
    let letters = NbkCloseTo::Notebook { number: 1 };
    match name {
        "not-chosen" => close_refused(NbkCloseTo::NotChosen, NbkRefused::NobodyChosen),
        "address" => close(NbkCloseTo::Address),
        "bad-address" => NbkCloseView { address: "bcrt1qnot-an-address".into(), ..close_refused(NbkCloseTo::Address, NbkRefused::Recipients) },
        "waiting" => {
            let mut c = close(letters);
            // What is tied up is not counted in the notebook, as on its page: 20,300 = 1,300 fee + 588 too small + what arrives.
            (c.in_notebook, c.arrives) = (Some(20_300), Some(18_412));
            c.lines[0] = text::sum_line(NbkSum::InNotebook, c.in_notebook);
            *c.lines.last_mut().unwrap() = text::sum_line(NbkSum::Arrives, c.arrives);
            let all = [(294, NbkWhyStays::TooSmall), (294, NbkWhyStays::TooSmall), (4_000, NbkWhyStays::BeingSpent)];
            c.stays = closing_stays(&all);
            c.waiting_text = text::close_waiting(Some(4_000));
            c
        }
        "join-first" => NbkCloseView { can_review: true, ..close_refused(letters, NbkRefused::JoinFirst) },
        "join-preparing" => NbkCloseView { review_button: write_text::PREPARING.into(), ..close_refused(letters, NbkRefused::JoinFirst) },
        "wait-for-a-block" => close_refused(letters, NbkRefused::WaitForABlock),
        "search-first" => close_refused(letters, NbkRefused::SearchFirst),
        "server-missing" => NbkCloseView { can_review: true, ..close_refused(letters, NbkRefused::ServerMissing) },
        "no-bitcoin" => {
            let mut c = close_refused(letters, NbkRefused::NotEnoughBitcoin);
            c.in_notebook = Some(600);
            c.lines[0] = text::sum_line(NbkSum::InNotebook, c.in_notebook);
            let (notice, short) = text::close_too_little(&NbkRefused::NotEnoughBitcoin, c.in_notebook, false).expect("the reason is sure");
            (c.refused_notice, c.refused_short) = (notice, short.into());
            c
        }
        // The name is typed on the page of the notebook, so there is no button here.
        "waits" => close_refused(letters, NbkRefused::NotebookWaits { why: NbkWhy::CardNameNeeded }),
        "pay-again" => NbkCloseView { can_review: false, pay_again: write_text::question(NbkAsk::PayAgain, &[]), ..close(letters) },
        "preparing" => NbkCloseView { can_review: false, review_button: write_text::PREPARING.into(), ..close(letters) },
        // The server was asked what it would cost, and has not answered.
        "estimating" => NbkCloseView { refused: None, refused_notice: NbkNotice::default(), refused_short: String::new(), ..close_refused(letters, NbkRefused::NobodyChosen) },
        // There is no other notebook that could take it.
        "only-address" => NbkCloseView {
            notebooks: Vec::new(),
            address: Default::default(),
            refused_short: text::CLOSE_NO_ADDRESS.into(),
            ..close_refused(NbkCloseTo::Address, NbkRefused::NobodyChosen)
        },
        // No server was asked about this notebook since the unlock.
        "nothing-known" => {
            let mut c = close_refused(NbkCloseTo::NotChosen, NbkRefused::NobodyChosen);
            c.in_notebook = None;
            c.lines[0] = text::sum_line(NbkSum::InNotebook, None);
            c
        }
        "long" => {
            let mut c = close(NbkCloseTo::Notebook { number: 9 });
            (c.name, c.title) = (LONG_NAME.into(), text::close_title(LONG_NAME));
            c.notebooks = (1..=9).map(|number| NbkCloseChoice { number, name: if number % 2 == 1 { LONG_NAME.into() } else { "Shop log".into() } }).collect();
            let (fee, left) = (136_100, 588);
            let arrives = ALL_SATS - fee - left;
            (c.in_notebook, c.fee, c.arrives) = (Some(ALL_SATS), Some(fee), Some(arrives));
            c.lines = vec![
                text::sum_line(NbkSum::InNotebook, Some(ALL_SATS)),
                text::sum_line(NbkSum::NetworkFee, Some(fee)),
                text::sum_line(NbkSum::StaysBehind, Some(left)),
                text::sum_line(NbkSum::Arrives, Some(arrives)),
            ];
            c
        }
        "locked" => {
            let mut c = close(NbkCloseTo::Address);
            c.lock();
            c
        }
        _ => unreachable!("{name} is in STATES"),
    }
}

// --- the review of what is no note ---

/// A review without a text of the owner.
fn bytes_of(what: NbkWhat, data_outputs: usize, fee: u64) -> NbkReviewView {
    let mut r = review(what, &[], "", data_outputs, fee);
    r.text_from = NbkTextFrom::NotShown;
    r.text_label = String::new();
    r
}

fn published_card() -> NbkReviewView {
    bytes_of(NbkWhat::Card { number: 0, name: "Sam".into(), sender_proof: true }, 18, 3_300)
}

/// The end pays `arrives` to `role`; `left` stays behind.
fn end(role: NbkOutputRole, address: &str) -> NbkStepReviewView {
    let (fee, left, arrives) = (1_300, 588, 22_412);
    let mut r = bytes_of(NbkWhat::End, 1, fee);
    let own = matches!(role, NbkOutputRole::Own { .. });
    r.outputs = vec![data(1), output(role, arrives, address)];
    r.inputs[0].sats = Some(fee + arrives);
    r.details_line = write_text::details_line(1, 2);
    let theirs = if own { 0 } else { arrives };
    // What leaves is of the owner, not of this notebook: another notebook of theirs is no loss.
    let to = [format!("{}…{}", &address[..10], &address[address.len() - 5..])];
    r.costs = write_text::costs_with_rest(Some(fee), Some(2_000), &to, Some(theirs), Some(fee + theirs), Some(left));
    r.stays = stays(&[(294, NbkWhyStays::TooSmall), (294, NbkWhyStays::TooSmall)], &write_text::stays_text(left, false));
    r.after = NbkAfter::Ended;
    r.after_text = write_text::after_text(r.after);
    NbkStepReviewView::of(r, None, Some(arrives))
}

fn step(after: NbkAfter) -> NbkStepReviewView {
    let mut r = bytes_of(NbkWhat::Payment { keeps_chain: true }, 1, 900);
    r.after = after;
    r.after_text = write_text::after_text(after);
    NbkStepReviewView::of(r, None, None)
}

/// The page, and the one it was opened from.
fn step_review_state(name: &str) -> (NbkStepReviewView, Route) {
    let hash = || bytes_of(NbkWhat::CardHash { known: true }, 1, 312);
    let of_card = |r, sees| (NbkStepReviewView::of(r, Some(sees), None), Route::NbkRecordCard);
    match name {
        "hash" => of_card(hash(), NbkContactsSee::TakesItsPlace { when_shared: true }),
        "asked" => of_card(hash(), NbkContactsSee::Asked { why: NbkWhyAsked::WithoutProof }),
        "note-and-card" => {
            let what = NbkWhat::Public { behind: NbkBehind::CardHash { known: true } };
            of_card(review(what, &[], "The shop is closed for repairs.", 1, 558), NbkContactsSee::FirstCard)
        }
        "end" => (end(NbkOutputRole::Own { notebook: 1 }, A1), Route::NbkClose),
        "end-address" => (end(NbkOutputRole::Recipient { name: None }, A5), Route::NbkClose),
        "join" => (step(NbkAfter::ThenEnd { more: 1 }), Route::NbkClose),
        "received" => (step(NbkAfter::ThenCard { more: 0 }), Route::NbkReceivedSats),
        "wrong" => {
            let mut r = published_card();
            let why = NbkRefused::NotWhatWasMeant { problems: vec![NbkProblem::CardRecord] };
            r.refused_notice = text::no_card(&NbkNoCard::Refused { why: why.clone() });
            r.refused = Some(why);
            of_card(r, NbkContactsSee::NotKnown)
        }
        _ => unreachable!("{name} is in STATES"),
    }
}

// --- the bitcoin of all notebooks, and the sats that came with notes ---

/// The name, the sats, whether it is archived and whether it is sure. Made as the shell makes it.
fn bitcoin(rows: &[(&str, Option<u64>, bool, bool)], not_whole: Option<NbkNotWhole>) -> NbkBitcoinView {
    let row = |(number, (name, sats, archived, is_sure)): (u32, &(&str, Option<u64>, bool, bool))| NbkBitcoinRow {
        number,
        name: name.to_string(),
        sats: *sats,
        line: String::new(),
        archived: *archived,
        is_sure: *is_sure,
    };
    NbkBitcoinView::of((0..).zip(rows).map(row).collect(), not_whole, NbkWhyNotSure::Search)
}

/// Draft 18, with an archived notebook that is empty. The same, not sure, when `why` says so.
fn all_bitcoin(why: Option<NbkNotWhole>, sure: bool) -> NbkBitcoinView {
    let rows = [("Diary", HAS, false), ("Letters with Ana", 8_140, false), ("Shop log", 1_905, false), ("Travel", 0, false), ("Old diary", 0, true)];
    bitcoin(&rows.map(|(name, sats, archived)| (name, Some(sats), archived, sure)), why)
}

fn bitcoin_state(name: &str) -> NbkBitcoinView {
    let status = |status| Some(NbkNotWhole::Status(status));
    match name {
        "not-known" => bitcoin(&[("Diary", Some(HAS), false, true), ("Travel", Some(8_140), false, false), ("Old diary", None, true, false)], None),
        "empty" => bitcoin(&[], None),
        "long" => bitcoin(&[(LONG_NAME, Some(ALL_SATS), false, true), ("Diary", Some(0), false, true)], None),
        "searching" => all_bitcoin(status(NbkStatus::Searching { first: false, own_node: false }), false),
        "first-search" => bitcoin(&[], status(NbkStatus::Searching { first: true, own_node: false })),
        "unreachable" => all_bitcoin(status(NbkStatus::ServerUnreachable { own_node: false }), false),
        "end-not-seen" => all_bitcoin(Some(NbkNotWhole::EndNotSeen), true),
        "none-found" => bitcoin(&[], Some(NbkNotWhole::EndNotSeen)),
        "more" => all_bitcoin(Some(NbkNotWhole::More), true),
        "not-asked" => all_bitcoin(status(NbkStatus::NotAsked), false),
        "locked" => all_bitcoin(status(NbkStatus::NotReadable { why: NbkNotReadable::Locked }), false),
        _ => unreachable!("{name} is in STATES"),
    }
}

/// Drafts 23 and 23b.
fn received(state: NbkReceived, notes: Option<u32>, amounts: Option<(u64, u64)>) -> NbkReceivedSatsView {
    let sum = notes.map(|n| u64::from(n) * 294);
    let (title, intro) = text::received(state, "Diary", notes, sum);
    let (go, leave) = text::received_buttons(state);
    let moves = matches!(state, NbkReceived::CanMove { .. });
    let (fee, added) = (amounts.map(|a| a.0), amounts.map(|a| a.1));
    NbkReceivedSatsView {
        number: 0,
        name: "Diary".into(),
        state,
        title: title.into(),
        intro,
        notes,
        sats: sum,
        fee,
        added,
        lines: text::received_lines(state, sum, fee, added),
        warning: if moves { text::RECEIVED_WARNING.into() } else { String::new() },
        detail: text::received_detail(state).into(),
        move_button: go.into(),
        leave_button: leave.into(),
        can_move: moves,
        steps_text: text::received_steps(state),
        ..Default::default()
    }
}

fn received_state(name: &str) -> NbkReceivedSatsView {
    match name {
        "too-small" => NbkReceivedSatsView {
            stays: stays(&[(294, NbkWhyStays::TooSmall)], ""),
            ..received(NbkReceived::TooSmall, Some(1), None)
        },
        "nothing" => received(NbkReceived::Nothing, Some(0), None),
        "not-asked" => received(NbkReceived::NotAsked, None, None),
        "pay-again" => NbkReceivedSatsView {
            can_move: false,
            pay_again: text::move_again(true),
            ..received(NbkReceived::CanMove { more: 0 }, Some(6), Some((900, 864)))
        },
        // As many as one payment takes (`MAX_INPUTS`), at 2 sat/vB.
        "more-steps" => received(NbkReceived::CanMove { more: 2 }, Some(1_000), Some((136_100, 157_900))),
        "wait-for-a-block" => {
            let why = NbkRefused::WaitForABlock;
            NbkReceivedSatsView {
                refused_notice: text::move_refused(&why),
                refused: Some(why),
                ..received(NbkReceived::Refused, None, None)
            }
        }
        _ => unreachable!("{name} is in STATES"),
    }
}

fn fill(v: &mut Views, from: Route) {
    match v.ui.screen {
        Route::NbkOwnCard => *v.nbk_own_card = own_card(NbkCardForm::Hash, "Sam"),
        Route::NbkRecordCard => *v.nbk_record_card = record_card(NbkWhichCard::Again, NbkCardForm::Whole, "Sam", Some(3_300)),
        Route::NbkCardSettings => *v.nbk_card_settings = card_settings(NbkSenderProof::On, Some(true)),
        Route::NbkContacts => v.nbk_contacts = all_contacts(),
        Route::NbkAddContact => *v.nbk_add_contact = asks("Ana", ANA_WORDS, None, NbkWhyAsked::NewContact, None),
        Route::NbkContact => *v.nbk_contact = contact("Ana", NbkCompared::NotCompared, NbkContactChain::Checked),
        Route::NbkCompare => {
            *v.nbk_contact = contact("Ana", NbkCompared::NotCompared, NbkContactChain::Checked);
            v.nbk_compare = compare();
        }
        Route::NbkNotePage => *v.nbk_note_page = page(from_list(1), NbkCompared::Compared),
        Route::NbkClose => *v.nbk_close = close(NbkCloseTo::Notebook { number: 1 }),
        Route::NbkStepReview => {
            v.ui.return_screen = from;
            *v.nbk_step_review = NbkStepReviewView::of(published_card(), Some(NbkContactsSee::NothingNew), None);
        }
        Route::NbkBitcoin => v.nbk_bitcoin = all_bitcoin(None, true),
        Route::NbkReceivedSats => *v.nbk_received_sats = received(NbkReceived::CanMove { more: 0 }, Some(6), Some((900, 864))),
        _ => {}
    }
}

/// Fills the page of `v.ui.screen` with its draft, unless a state is there already.
pub(crate) fn draft(v: &mut Views) {
    if v.nbk_list.offered {
        return;
    }
    v.nbk_list = list();
    v.nbk = notebook();
    fill(v, Route::NbkRecordCard);
}

/// The state fixture `name`. False: it is none of [`STATES`].
pub(crate) fn state(v: &mut Views, name: &str) -> bool {
    if !STATES.contains(&name) {
        return false;
    }
    let rest = |page: &str| name.strip_prefix(page);
    if name == "nbk-backup-words" {
        // Draft 16, on the page as it is.
        *v = crate::fixture("backup-words").expect("a fixture of its own");
        v.nbk_list.offered = true;
        v.nbk_phrase.lines = [NbkPhraseFact::OnlyInGraffito, NbkPhraseFact::OnlyWayBack].map(text::phrase_line).to_vec();
        return true;
    }
    v.nbk_list = list();
    v.nbk = notebook();
    if let Some(rest) = rest("nbk-own-card-") {
        v.ui.screen = Route::NbkOwnCard;
        *v.nbk_own_card = own_card_state(rest);
    } else if let Some(rest) = rest("nbk-record-card-") {
        v.ui.screen = Route::NbkRecordCard;
        *v.nbk_record_card = record_card_state(rest);
    } else if let Some(rest) = rest("nbk-card-settings-") {
        v.ui.screen = Route::NbkCardSettings;
        *v.nbk_card_settings = card_settings_state(rest);
    } else if let Some(rest) = rest("nbk-contacts-") {
        v.ui.screen = Route::NbkContacts;
        v.nbk_contacts = match rest {
            "empty" => contacts(Vec::new()),
            _ => contacts((1..=12).map(|n| contact_row(n, &LONG_PERSON.repeat(2), NbkCompared::NotCompared, NbkContactChain::Checked, false)).collect()),
        };
    } else if let Some(rest) = rest("nbk-add-contact-") {
        v.ui.screen = Route::NbkAddContact;
        *v.nbk_add_contact = add_contact_state(rest);
    } else if let Some(rest) = rest("nbk-contact-") {
        v.ui.screen = Route::NbkContact;
        *v.nbk_contact = contact_state(rest);
    } else if name == "nbk-compare-locked" {
        v.ui.screen = Route::NbkCompare;
        v.nbk_compare = compare();
        v.nbk_compare.lock();
    } else if let Some(rest) = rest("nbk-note-page-") {
        v.ui.screen = Route::NbkNotePage;
        *v.nbk_note_page = note_state(rest);
    } else if let Some(rest) = rest("nbk-close-") {
        v.ui.screen = Route::NbkClose;
        *v.nbk_close = close_state(rest);
    } else if let Some(rest) = rest("nbk-step-review-") {
        v.ui.screen = Route::NbkStepReview;
        (*v.nbk_step_review, v.ui.return_screen) = step_review_state(rest);
    } else if let Some(rest) = rest("nbk-bitcoin-") {
        v.ui.screen = Route::NbkBitcoin;
        v.nbk_bitcoin = bitcoin_state(rest);
    } else if let Some(rest) = rest("nbk-received-sats-") {
        v.ui.screen = Route::NbkReceivedSats;
        *v.nbk_received_sats = received_state(rest);
    }
    true
}
