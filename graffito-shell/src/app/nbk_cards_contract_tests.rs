//! The contract of cards, contacts, who sent a note, closing and the bitcoin of all notebooks
//! (`view/nbk_cards.rs`) before the engine is wired in: each fact and each refusal of the engine has
//! one here, back works, and nothing pasted is printed.
//!
//! As in `nbk_contract_tests.rs`, the functions below have no rest arm: a new variant in the engine
//! stops this from compiling. They are a sketch of what the wiring needs, not the wiring.

use super::nbk_contract_tests::{boot, closed, every_action};
use super::nbk_review::{after, n, own_cards, refused, shown_id, what, why_stays};
use crate::copy::notebooks_cards as text;
use crate::view::*;
use crate::{NbkAction, Route};
use app_core::notebook_account::CardGap;
use app_core::notebook_cards as cards;
use app_core::notebook_confirm as confirm;
use app_core::notebook_pay as pay;
use app_core::notebook_send as send;
use app_core::notebook_state as engine;
use app_core::notebook_store as store;
use app_core::notes_core::note_format::build::MIN_CHANGE;
use app_core::notes_core::note_format::card::CardError;
use app_core::notes_core::note_format::hand_over::HandOverError;
use app_core::notes_core::note_format::own_cards::PromiseSetting;
use std::sync::atomic::AtomicBool;

fn person(contact: u32) -> NbkPerson {
    NbkPerson { contact, name: format!("Person {contact}") }
}

// --- the own card ---

/// The page chooses, so this goes the other way.
fn which(page: NbkWhichCard) -> cards::Which {
    match page {
        NbkWhichCard::Next => cards::Which::Next,
        NbkWhichCard::Again => cards::Which::Again,
    }
}

fn which_back(of: cards::Which) -> NbkWhichCard {
    match of {
        cards::Which::Next => NbkWhichCard::Next,
        cards::Which::Again => NbkWhichCard::Again,
    }
}

fn form(record: &cards::RecordAs<'_>) -> NbkCardForm {
    match record {
        cards::RecordAs::Whole => NbkCardForm::Whole,
        cards::RecordAs::Hash => NbkCardForm::Hash,
        cards::RecordAs::HashBehind { text: _, to: _ } => NbkCardForm::HashBehindNote,
    }
}

fn proof(setting: store::Proof) -> NbkSenderProof {
    match setting {
        store::Proof::On => NbkSenderProof::On,
        store::Proof::Off => NbkSenderProof::Off,
        store::Proof::OnAskOnce => NbkSenderProof::OnAskOnce,
    }
}

/// What a restore says before there is a book. "Ask" is on until the owner answers.
fn after_restore(says: PromiseSetting) -> NbkSenderProof {
    match says {
        PromiseSetting::On => NbkSenderProof::On,
        PromiseSetting::Ask => NbkSenderProof::OnAskOnce,
    }
}

/// What a card that is made has to say, by the setting.
fn promise(setting: NbkSenderProof) -> cards::SenderProof {
    match setting {
        NbkSenderProof::On | NbkSenderProof::OnAskOnce => cards::SenderProof::On,
        NbkSenderProof::Off => cards::SenderProof::Off,
    }
}

fn fault(why: CardError) -> NbkCardFault {
    match why {
        CardError::Length => NbkCardFault::Length,
        CardError::OtherNetwork => NbkCardFault::OtherNetwork,
        CardError::MlKemKey | CardError::X25519Key => NbkCardFault::PrivacyKey,
        CardError::ProofKey => NbkCardFault::ProofKey,
        CardError::NextCard => NbkCardFault::NextCard,
        CardError::Name => NbkCardFault::Name,
    }
}

fn why_record(why: cards::WhyRecord) -> NbkWhyRecord {
    match why {
        cards::WhyRecord::ChainIsNotOpen => NbkWhyRecord::ChainIsNotOpen,
        cards::WhyRecord::WithoutProof => NbkWhyRecord::WithoutProof,
        cards::WhyRecord::CannotName => NbkWhyRecord::CannotName,
    }
}

fn no_card(why: &cards::NoCard) -> NbkNoCard {
    use cards::NoCard as C;
    match why {
        C::Refused(why) => NbkNoCard::Refused { why: refused(why) },
        C::CardsNotKnown(why) => NbkNoCard::CardsNotKnown { why: own_cards(why) },
        C::GoneCardNotTold => NbkNoCard::GoneCardNotTold,
        C::ProofSetting => NbkNoCard::ProofSetting,
        C::PayMailboxFirst(index) => NbkNoCard::PayAddressFirst { index: *index, least: MIN_CHANGE },
        C::PaymentWaits(index) => NbkNoCard::PaymentWaits { index: *index },
        C::Card(why) => NbkNoCard::Fault { why: fault(*why) },
        C::NoCardYet => NbkNoCard::NoCardYet,
        C::RecordFirst(why) => NbkNoCard::RecordFirst { why: why_record(*why) },
        C::NotThisCard => NbkNoCard::NotThisCard,
    }
}

/// The same two reasons, asked of the address book before a card is made.
fn gap(what: CardGap) -> Option<NbkNoCard> {
    match what {
        CardGap::Ready => None,
        CardGap::PayFirst(index) => Some(NbkNoCard::PayAddressFirst { index, least: MIN_CHANGE }),
        CardGap::WaitFor(index) => Some(NbkNoCard::PaymentWaits { index }),
    }
}

fn still_waits(on: cards::StillWaits) -> NbkStillWaits {
    match on {
        cards::StillWaits::RecordInABlock => NbkStillWaits::CardInABlock,
        cards::StillWaits::PaymentInABlock(index) => NbkStillWaits::PaymentInABlock { index },
    }
}

fn place(at: engine::Place) -> NbkPlace {
    match at {
        engine::Place::Waiting => NbkPlace::Waiting,
        engine::Place::InBlock { height, confirmations } => NbkPlace::InBlock { height, confirmations },
        engine::Place::Final { height } => NbkPlace::Final { height },
    }
}

/// The page of the own card, out of what is handed over. The card is there as a `Secret` alone. `key`:
/// its id, and `accepted`: what the owner said about it. The engine gives neither yet.
fn own_card(found: &cards::HandOver, key: &str, accepted: bool) -> NbkOwnCardView {
    let mut page = NbkOwnCardView { number: 0, name: "Diary".into(), ..Default::default() };
    match found {
        cards::HandOver::Ready(ready) => {
            let cards::ToHandOver { form, file: _, hash: _, code, number, name, has_promise, made_here, place: at } = &**ready;
            let (form, link) = match form {
                cards::Form::Pointer(link) => (NbkCardForm::Whole, link),
                cards::Form::File { link } => (NbkCardForm::Hash, link),
            };
            page.state = NbkOwnCardState::Ready;
            (page.form, page.link) = (form, link.as_str().into());
            page.words = NbkCheckWords::of(*code);
            (page.card_number, page.card_name) = (Some(*number), name.clone());
            (page.sender_proof, page.made_here, page.place) = (*has_promise, *made_here, place(*at));
            page.accepted = accepted;
            if !made_here && !accepted {
                let this = NbkCard { key: key.into(), number: Some(*number), name: name.clone() };
                page.question = text::card_question(NbkCardAsk::FoundCard, "Diary", vec![this]);
            }
        }
        cards::HandOver::Waits(on) => {
            page.state = NbkOwnCardState::Waits;
            page.waits = on.iter().map(|w| still_waits(*w)).collect();
            page.notice = text::still_waits(&page.waits);
        }
    }
    page.settle();
    page
}

fn stands(how: engine::Stands) -> NbkStands {
    match how {
        engine::Stands::Open => NbkStands::Open,
        engine::Stands::Ended => NbkStands::Ended,
        engine::Stands::Broken => NbkStands::Broken,
        engine::Stands::PassedOn => NbkStands::PassedOn,
    }
}

fn own_chain(latest: &engine::Latest) -> NbkOwnChain {
    let engine::Latest { stands: how, by, waits } = latest;
    let stands = stands(*how);
    NbkOwnChain { stands, by: shown_id(by), waits: *waits, text: text::own_chain(stands, *waits) }
}

// --- what contacts see, and the cards of others ---

fn not_taken(why: cards::NotTaken) -> NbkNotTaken {
    match why {
        cards::NotTaken::Ours => NbkNotTaken::Ours,
        cards::NotTaken::OfContact(contact) => NbkNotTaken::OfContact { contact },
        cards::NotTaken::NamedBy(contact) => NbkNotTaken::NamedBy { contact },
        cards::NotTaken::OldKeys => NbkNotTaken::OldKeys,
        cards::NotTaken::StoppedBefore => NbkNotTaken::StoppedBefore,
    }
}

fn why_asked(why: cards::WhyAsked) -> NbkWhyAsked {
    match why {
        cards::WhyAsked::NewContact => NbkWhyAsked::NewContact,
        cards::WhyAsked::ChainBroken => NbkWhyAsked::ChainBroken,
        cards::WhyAsked::ChainEnded => NbkWhyAsked::ChainEnded,
        cards::WhyAsked::OtherChain => NbkWhyAsked::OtherChain,
        cards::WhyAsked::WithoutProof => NbkWhyAsked::WithoutProof,
        cards::WhyAsked::NotTheNextCard => NbkWhyAsked::NotTheNextCard,
        cards::WhyAsked::NotTaken(why) => NbkWhyAsked::NotTaken { why: not_taken(why) },
    }
}

fn contacts_see(see: cards::ContactsSee) -> NbkContactsSee {
    match see {
        cards::ContactsSee::FirstCard => NbkContactsSee::FirstCard,
        cards::ContactsSee::NothingNew => NbkContactsSee::NothingNew,
        cards::ContactsSee::TakesItsPlace { when_handed_over } => NbkContactsSee::TakesItsPlace { when_shared: when_handed_over },
        cards::ContactsSee::Asked(why) => NbkContactsSee::Asked { why: why_asked(why) },
        cards::ContactsSee::NotKnown => NbkContactsSee::NotKnown,
    }
}

fn unfinished(why: cards::Unfinished) -> NbkUnfinished {
    match why {
        cards::Unfinished::NotFound => NbkUnfinished::NotFound,
        cards::Unfinished::NoAnswer => NbkUnfinished::NoAnswer,
        cards::Unfinished::WrongAnswer => NbkUnfinished::WrongAnswer,
        cards::Unfinished::WaitsForABlock => NbkUnfinished::WaitsForABlock,
        cards::Unfinished::ChainNotChecked => NbkUnfinished::ChainNotChecked,
        cards::Unfinished::ChainWaits => NbkUnfinished::ChainWaits,
        cards::Unfinished::ServerContradictsItself => NbkUnfinished::ServerContradictsItself,
    }
}

fn not_accepted(why: cards::NotAccepted) -> NbkNotAccepted {
    match why {
        cards::NotAccepted::Refused(why) => match why {
            HandOverError::Unreadable => NbkNotAccepted::Unreadable,
            HandOverError::Card(why) => NbkNotAccepted::Fault { why: fault(why) },
            HandOverError::NotThatTransaction => NbkNotAccepted::NotThatTransaction,
            HandOverError::NotRecorded => NbkNotAccepted::NotRecorded,
        },
        cards::NotAccepted::NotSigned => NbkNotAccepted::NotSigned,
        cards::NotAccepted::OwnMailbox => NbkNotAccepted::OwnAddress,
        cards::NotAccepted::Unfinished(why) => NbkNotAccepted::Unfinished { why: unfinished(why) },
        cards::NotAccepted::Number => NbkNotAccepted::WrongContact,
        cards::NotAccepted::MixedUp => NbkNotAccepted::MixedUp,
    }
}

/// All that a look at a card gives. `Late` comes when it is added.
fn looked(what: &Result<cards::Looked, cards::NotAccepted>, contacts: &[engine::Contact]) -> NbkAddContactView {
    let mut page = NbkAddContactView::default();
    page.looked = match what {
        Err(why) => NbkLooked::NotAccepted { why: not_accepted(*why) },
        Ok(cards::Looked::YourOwn) => NbkLooked::YourOwn,
        Ok(cards::Looked::AlreadyHeld { contact, in_use }) => NbkLooked::AlreadyHeld { person: person(*contact), in_use: *in_use },
        Ok(cards::Looked::OfContact(contact)) => NbkLooked::OfContact { person: person(*contact) },
        Ok(cards::Looked::Takes(takes)) => {
            // Taking a card does not change whether the words were compared, so it is asked of the contact.
            let of = contacts.iter().find(|c| c.number == takes.contact());
            NbkLooked::Takes { person: person(takes.contact()), compared: of.map_or(NbkCompared::NotCompared, compared) }
        }
        Ok(cards::Looked::Asks(asks)) => {
            page.whose = match asks.whose() {
                cards::For::NewContact(_) => None,
                cards::For::Contact(contact) => Some(person(contact)),
            };
            page.why = Some(why_asked(asks.why()));
            page.same_keys = asks.same_keys();
            page.words = NbkCheckWords::of(asks.code());
            page.card_name = asks.card().name().into();
            page.card_has_proof = Some(asks.card().has_promise());
            NbkLooked::Asks
        }
    };
    page
}

fn late(_: cards::Late) -> NbkLooked {
    NbkLooked::LookAgain
}

/// Where a card comes from: pasted, scanned or a link, a file, or with a note.
fn given(from: &cards::Given<'_>) -> NbkAction {
    match from {
        cards::Given::Text(text) => NbkAction::CardText((*text).into()),
        cards::Given::File(_) => NbkAction::CardFile,
        cards::Given::Transaction(id) => NbkAction::LookAtSenderCard(shown_id(id)),
        cards::Given::Card(_) => NbkAction::LookAtSenderCard(String::new()),
    }
}

fn contact_chain(how: engine::ContactChain) -> NbkContactChain {
    match how {
        engine::ContactChain::Checked => NbkContactChain::Checked,
        engine::ContactChain::Waiting => NbkContactChain::Waiting,
        engine::ContactChain::NotChecked => NbkContactChain::NotChecked,
        engine::ContactChain::NotRecorded => NbkContactChain::NotRecorded,
        engine::ContactChain::ServerContradictsItself => NbkContactChain::ServerContradictsItself,
        engine::ContactChain::Broken => NbkContactChain::Broken,
        engine::ContactChain::Ended => NbkContactChain::Ended,
    }
}

fn compared(of: &engine::Contact) -> NbkCompared {
    if of.is_compared() { NbkCompared::Compared } else { NbkCompared::NotCompared }
}

/// What a refresh and a look along the chain say of a contact.
fn contact(of: &engine::Contact, state: &engine::ContactState, followed: Option<&cards::Followed>) -> NbkContactView {
    let engine::ContactState { contact, chain, in_use_is_gone: _, taken: _, not_taken: refused } = state;
    let (chain, refused) = match followed {
        Some(cards::Followed { chain, takes: _, not_taken }) => (*chain, *not_taken),
        None => (*chain, *refused),
    };
    NbkContactView {
        person: Some(person(*contact)),
        compared: compared(of),
        chain: contact_chain(chain),
        stopped: of.is_stopped() || refused.is_some(),
        not_taken: refused.map(not_taken),
        ..Default::default()
    }
}

fn behind(what: &cards::Behind) -> NbkCardBehind {
    match what {
        cards::Behind::Proven(_) => NbkCardBehind::SameNotebook,
        cards::Behind::Hint(_) => NbkCardBehind::Hint,
        cards::Behind::NotCheckable(why) => match why {
            cards::WhyNot::OnlyTheHash => NbkCardBehind::OnlyTheHash,
            cards::WhyNot::NoCard => NbkCardBehind::NoCard,
            cards::WhyNot::NotChecked => NbkCardBehind::NotChecked,
        },
    }
}

/// The marks of the book. One sender at most, and no date. `marked`: the contact whose card is in
/// `Marks::sender`, which is saved with both marks. `named`: whom the note names now. A mark whose
/// contact is not known, or that was saved without one, is of nobody: it would follow the name.
fn by_you(marks: &store::Marks, marked: Option<u32>, named: Option<u32>) -> NbkByYou {
    let store::Marks { read: _, hidden: _, verified_by_you, sender } = marks;
    match (sender, marked) {
        (Some(_), Some(c)) if *verified_by_you && named == Some(c) => NbkByYou::Verified,
        (Some(_), Some(c)) => NbkByYou::Picked { person: person(c) },
        (Some(_), None) | (None, _) => NbkByYou::Nothing,
    }
}

/// What a try with a password comes to: how the page goes on, and why the note is closed if that is
/// something else than its password.
fn tried(what: Result<(), engine::PasswordError>) -> (NbkNotePassword, Option<NbkClosed>) {
    use engine::PasswordError as P;
    match what {
        Ok(()) => (NbkNotePassword::Opened, None),
        Err(P::Wrong) => (NbkNotePassword::Wrong, None),
        Err(P::OutOfMemory) => (NbkNotePassword::NotEnoughMemory, None),
        Err(P::NoSuchNote) => (NbkNotePassword::LookAgain, None),
        Err(P::Closed(why)) => match closed(why) {
            NbkClosed::PasswordNeeded => (NbkNotePassword::Asked, None),
            other => (NbkNotePassword::NotNeeded, Some(other)),
        },
    }
}

// --- closing and received sats ---

fn staying(of: &pay::Stays) -> NbkStays {
    let coins: Vec<_> = of.coins().iter().map(|(coin, why)| NbkStayingCoin { sats: coin.sats, why: why_stays(*why) }).collect();
    let counted = coins.iter().filter(|c| c.why != NbkWhyStays::BeingSpent).count();
    NbkStays { sats: of.sats(), text: text::close_stays(counted, of.sats()), coins }
}

fn moving(what: &Result<pay::Moving, send::Refusal>) -> (NbkReceived, NbkStays, Option<NbkRefused>) {
    match what {
        Err(why) => (NbkReceived::Refused, NbkStays::default(), Some(refused(why))),
        Ok(pay::Moving::Nothing(left)) if left.coins().is_empty() => (NbkReceived::Nothing, NbkStays::default(), None),
        Ok(pay::Moving::Nothing(left)) => (NbkReceived::TooSmall, staying(left), None),
        Ok(pay::Moving::Next(prepared)) => match after(prepared.after()) {
            NbkAfter::ThenCard { more } => (NbkReceived::CanMove { more }, staying(prepared.stays()), None),
            // A step with nothing after it. Received sats never end the notebook: the wiring has
            // nothing to offer then, and it is an error of the program.
            NbkAfter::ChainGoesOn | NbkAfter::ChainAsBefore | NbkAfter::ChainStops | NbkAfter::AskAgain => {
                (NbkReceived::CanMove { more: 0 }, staying(prepared.stays()), None)
            }
            NbkAfter::ThenEnd { .. } | NbkAfter::Ended => (NbkReceived::Refused, NbkStays::default(), Some(NbkRefused::ProgramError)),
        },
    }
}

/// These need a server, a wallet or both to be made. That they take every variant is what counts.
#[test]
fn the_facts_that_need_a_server_have_a_place_too() {
    let _: fn(&Result<cards::Looked, cards::NotAccepted>, &[engine::Contact]) -> NbkAddContactView = looked;
    let _: fn(&engine::Contact, &engine::ContactState, Option<&cards::Followed>) -> NbkContactView = contact;
    let _: fn(&Result<pay::Moving, send::Refusal>) -> (NbkReceived, NbkStays, Option<NbkRefused>) = moving;
    // What of them can be made here.
    let of = |what| looked(&Ok(what), &[]).looked;
    assert_eq!(of(cards::Looked::YourOwn), NbkLooked::YourOwn);
    assert_eq!(of(cards::Looked::OfContact(3)), NbkLooked::OfContact { person: person(3) });
    assert_eq!(of(cards::Looked::AlreadyHeld { contact: 3, in_use: false }), NbkLooked::AlreadyHeld { person: person(3), in_use: false });
    assert_eq!(late(cards::Late), NbkLooked::LookAgain);
    let new = engine::Contact { number: 4, cards: Vec::new(), trust: Default::default() };
    let state = |chain, not_taken| engine::ContactState { contact: 4, chain, in_use_is_gone: false, taken: Vec::new(), not_taken };
    let checked = engine::ContactChain::Checked;
    let view = contact(&new, &state(checked, None), None);
    assert!(view.compared == NbkCompared::NotCompared && !view.stopped && view.chain == NbkContactChain::Checked);
    let view = contact(&new, &state(checked, Some(cards::NotTaken::OfContact(5))), None);
    assert!(view.stopped && view.not_taken == Some(NbkNotTaken::OfContact { contact: 5 }));
    let followed = cards::Followed { chain: engine::ContactChain::Ended, takes: None, not_taken: None };
    assert_eq!(contact(&new, &state(checked, None), Some(&followed)).chain, NbkContactChain::Ended);
    // Nothing to move, and too small, are not the same.
    assert_eq!(moving(&Ok(pay::Moving::Nothing(pay::Stays::default()))).0, NbkReceived::Nothing);
    let (state, _, why) = moving(&Err(send::Refusal::SearchFirst));
    assert_eq!((state, why), (NbkReceived::Refused, Some(NbkRefused::SearchFirst)));
}

/// Every refusal of a card has a text, no two reasons share one unless they are one, and none of the
/// engine's own words ("money", "mailbox") gets to the screen.
#[test]
fn each_refusal_of_an_own_card_has_a_text() {
    use cards::NoCard as C;
    use send::Refusal as R;
    let all = [
        C::Refused(R::NoCoin), C::Refused(R::Build(app_core::notes_core::note_format::BuildError::NotEnoughMoney)),
        C::Refused(R::NoMoreCards), C::Refused(R::EmptyMailboxFirst), C::Refused(R::SearchFirst),
        C::Refused(R::NotWhatWasMeant(Vec::new())), C::CardsNotKnown(engine::CardsNotKnown::CannotName),
        C::CardsNotKnown(engine::CardsNotKnown::LacksOne), C::GoneCardNotTold, C::ProofSetting, C::PayMailboxFirst(20),
        C::PaymentWaits(20), C::Card(CardError::Name), C::Card(CardError::Length), C::Card(CardError::OtherNetwork),
        C::Card(CardError::MlKemKey), C::Card(CardError::NextCard), C::NoCardYet, C::RecordFirst(cards::WhyRecord::ChainIsNotOpen),
        C::RecordFirst(cards::WhyRecord::WithoutProof), C::RecordFirst(cards::WhyRecord::CannotName), C::NotThisCard,
    ];
    let mut texts = Vec::new();
    for why in &all {
        let notice = text::no_card(&no_card(why));
        let said = format!("{} {}", notice.title, notice.text);
        assert!(!notice.title.is_empty() && !notice.text.is_empty(), "{why:?}");
        assert_eq!(notice.button.is_empty(), notice.way_out == NbkWayOut::Nothing, "{why:?}");
        assert!(!said.to_lowercase().contains("money") && !said.to_lowercase().contains("mailbox"), "{why:?}: {said}");
        assert!(!texts.contains(&said), "{why:?} says what another one says");
        texts.push(said);
    }
    for (kem, other) in [(CardError::MlKemKey, CardError::X25519Key)] {
        assert_eq!(fault(kem), fault(other), "both halves of one key");
    }
    assert_eq!(fault(CardError::ProofKey), NbkCardFault::ProofKey);
    // The address book gives the same reasons as the refusal.
    assert_eq!(gap(CardGap::Ready), None);
    assert_eq!(gap(CardGap::PayFirst(20)), Some(no_card(&C::PayMailboxFirst(20))));
    assert_eq!(gap(CardGap::WaitFor(20)), Some(no_card(&C::PaymentWaits(20))));
}

/// A card can be shared only when nothing waits and nothing is asked, and until then nothing of it
/// is on the page.
#[test]
fn a_card_is_shared_only_when_it_is_in_a_block_and_known_to_be_the_owners() {
    let key = "c4".repeat(32);
    let ready = |form, made_here, accepted| {
        let to = cards::ToHandOver {
            form,
            file: vec![1],
            hash: [1; 32],
            code: ["one", "two", "three", "four", "five", "six", "seven", "eight"],
            number: 1,
            name: "Sam".into(),
            has_promise: true,
            made_here,
            place: engine::Place::InBlock { height: 9, confirmations: None },
        };
        own_card(&cards::HandOver::Ready(Box::new(to)), &key, accepted)
    };
    let link = || cards::Form::File { link: "the long link".into() };
    let page = ready(link(), true, false);
    assert!(page.can_share && page.form == NbkCardForm::Hash && page.link.as_str() == "the long link");
    assert_eq!((page.words.words.len(), page.place), (8, NbkPlace::InBlock { height: 9, confirmations: None }));
    assert_eq!(ready(cards::Form::Pointer("short".into()), true, false).form, NbkCardForm::Whole);
    let both = vec![cards::StillWaits::RecordInABlock, cards::StillWaits::PaymentInABlock(20)];
    let waits = own_card(&cards::HandOver::Waits(both), &key, false);
    assert!(waits.waits.len() == 2 && waits.notice.text.contains("in a block"));
    // A restore found it: it is shared once the owner said that it is theirs, and not because nothing
    // is asked any more.
    let found = ready(link(), false, false);
    let mut nothing_asked = found.clone();
    nothing_asked.question = NbkCardQuestion::default();
    assert!(!nothing_asked.may_share());
    assert!(ready(link(), false, true).can_share);
    // The answer is about the card that was shown, and about no other one.
    let (q, shown) = (&found.question, vec![key.clone()]);
    use NbkCardAnswer::ItIsMine;
    assert_eq!(q.cards.iter().map(|c| c.key.clone()).collect::<Vec<_>>(), shown);
    assert!(q.takes(NbkCardAsk::FoundCard, &shown, ItIsMine));
    for other in [vec![], vec!["d5".repeat(32)], [shown.clone(), shown.clone()].concat()] {
        assert!(!q.takes(NbkCardAsk::FoundCard, &other, ItIsMine), "{other:?}");
    }
    assert!(!q.takes(NbkCardAsk::GoneCards, &shown, ItIsMine) && !q.takes(NbkCardAsk::FoundCard, &shown, NbkCardAnswer::AllTheSame));
    assert!(!text::card_question(NbkCardAsk::FoundCard, "Diary", Vec::new()).takes(NbkCardAsk::FoundCard, &[], ItIsMine));
    let off = text::card_question(NbkCardAsk::TurnOffProof, "Diary", Vec::new());
    assert!(off.takes(NbkCardAsk::TurnOffProof, &[], NbkCardAnswer::TurnOff) && !off.takes(NbkCardAsk::TurnOffProof, &shown, NbkCardAnswer::TurnOff));
    for page in [found, waits] {
        assert!(!page.can_share && page.link.is_empty() && page.qr.is_empty() && page.words == NbkCheckWords::default());
    }
    for at in [engine::Place::Waiting, engine::Place::Final { height: 9 }] {
        assert_eq!(place(at) == NbkPlace::Waiting, at == engine::Place::Waiting);
    }
}

/// After a restore the sender proof is on and asked about once, with every answer but one it stays
/// on, and the card says what the setting says.
#[test]
fn a_restore_leaves_the_sender_proof_on() {
    assert_eq!(after_restore(PromiseSetting::Ask), proof(store::Proof::OnAskOnce));
    assert_eq!(after_restore(PromiseSetting::On), NbkSenderProof::default());
    for setting in [store::Proof::On, store::Proof::OnAskOnce, store::Proof::Off] {
        assert_eq!(promise(proof(setting)) == cards::SenderProof::On, setting.is_on(), "{setting:?}");
    }
    let q = text::card_question(NbkCardAsk::ProofAfterRestore, "Diary", Vec::new());
    assert!(q.text.starts_with("Graffito cannot know whether you had turned it off"));
    assert_eq!(q.answers[0].answer, NbkCardAnswer::KeepOn);
    // The other answer has "…": it only asks the next question.
    assert!(q.answers[1].answer == NbkCardAnswer::TurnOff && q.answers[1].label.ends_with('…'));
    for page in [NbkWhichCard::Next, NbkWhichCard::Again] {
        assert_eq!(which_back(which(page)), page);
    }
    let behind = cards::RecordAs::HashBehind { text: "", to: &[] };
    let forms = [cards::RecordAs::Whole, cards::RecordAs::Hash, behind].map(|r| form(&r));
    assert_eq!(forms, [NbkCardForm::Whole, NbkCardForm::Hash, NbkCardForm::HashBehindNote]);
}

const NOT_TAKEN: [cards::NotTaken; 5] = [
    cards::NotTaken::Ours, cards::NotTaken::OfContact(2), cards::NotTaken::NamedBy(2), cards::NotTaken::OldKeys,
    cards::NotTaken::StoppedBefore,
];

/// The text of each reason why a next card is refused says that nothing more is taken over until the
/// owner accepts a card, and never which of two contacts is the copy.
#[test]
fn a_refused_next_card_stops_all_and_accuses_nobody() {
    let mut texts = Vec::new();
    for why in NOT_TAKEN {
        let said = text::not_taken(Some(not_taken(why)), "Ana", "Ben").text;
        assert!(said.contains("nothing new is taken over until you accept a card yourself"), "{said}");
        let two = matches!(why, cards::NotTaken::OfContact(_) | cards::NotTaken::NamedBy(_));
        assert_eq!(two, said.contains("Ben") && said.contains("can’t say which") && said.contains("the same notebook"), "{said}");
        assert!(!texts.contains(&said), "{said}");
        texts.push(said);
    }
    assert_eq!(text::not_taken(None, "Ana", ""), text::not_taken(Some(NbkNotTaken::StoppedBefore), "Ana", ""));
    let copied = text::looked(&NbkLooked::OfContact { person: person(1) }, None, None).1;
    assert!(copied.contains("can’t say which") && copied.contains("remove Person 1"));
}

fn every_why_asked() -> Vec<cards::WhyAsked> {
    use cards::WhyAsked::*;
    let mut all = vec![NewContact, ChainBroken, ChainEnded, OtherChain, WithoutProof, NotTheNextCard];
    all.extend(NOT_TAKEN.map(NotTaken));
    all
}

/// What contacts see of a new card, and why a card is asked about. What a server shows is said as
/// what the server shows.
#[test]
fn every_reason_to_ask_has_a_text() {
    use cards::ContactsSee as S;
    let mut see = vec![S::FirstCard, S::NothingNew, S::TakesItsPlace { when_handed_over: false }, S::TakesItsPlace { when_handed_over: true }, S::NotKnown];
    see.extend(every_why_asked().into_iter().map(S::Asked));
    let mut texts: Vec<_> = see.iter().map(|s| text::contacts_see(contacts_see(*s))).collect();
    assert!(texts.iter().all(|t| !t.is_empty()));
    texts.sort();
    texts.dedup();
    // All of `NotTaken` is one thing to say about the own card.
    assert_eq!(texts.len(), 5 + 6 + 1);
    for why in every_why_asked() {
        let said = text::why_asked(why_asked(why), "Ana", "Ben", false);
        assert_eq!(said.is_empty(), why == cards::WhyAsked::NewContact, "{why:?}");
        // Only the server says so, and the text does not know it either.
        match why {
            cards::WhyAsked::ChainEnded | cards::WhyAsked::OtherChain => assert!(said.starts_with("The server "), "{said}"),
            cards::WhyAsked::ChainBroken => assert!(said.starts_with("Another app seems to have used "), "{said}"),
            _ => {}
        }
    }
}

#[test]
fn every_reason_against_a_given_card_has_a_text() {
    use cards::{NotAccepted as N, Unfinished as U};
    let unfinished = [
        U::NotFound, U::NoAnswer, U::WrongAnswer, U::WaitsForABlock, U::ChainNotChecked, U::ChainWaits, U::ServerContradictsItself,
    ];
    let mut all = vec![
        N::Refused(HandOverError::Unreadable), N::Refused(HandOverError::Card(CardError::OtherNetwork)),
        N::Refused(HandOverError::NotThatTransaction), N::Refused(HandOverError::NotRecorded), N::NotSigned, N::OwnMailbox,
        N::Number,
    ];
    all.extend(unfinished.map(N::Unfinished));
    let mut texts = Vec::new();
    for why in all {
        let notice = text::not_accepted(not_accepted(why));
        assert!(!notice.title.is_empty() && !texts.contains(&notice.text), "{why:?}");
        // Only what can still change is offered again.
        assert_eq!(notice.way_out == NbkWayOut::TryAgain, matches!(why, N::Unfinished(_)), "{why:?}");
        texts.push(notice.text);
    }
    // Both are errors of the program.
    assert_eq!(text::not_accepted(not_accepted(N::MixedUp)), text::not_accepted(not_accepted(N::Number)));
    let waits = text::not_accepted(not_accepted(N::Unfinished(U::WaitsForABlock))).text;
    assert!(waits.starts_with("A card can be added only when it is in a block."));
    let named = text::card_waits("Ana");
    assert_eq!((named.text, named.way_out), (format!("The name written on the card is “Ana”. {waits}"), NbkWayOut::TryAgain));
    assert_eq!(text::card_waits("").text, waits);
}

#[test]
fn every_chain_has_its_words() {
    use engine::{ContactChain as C, Stands};
    let all = [C::Checked, C::Waiting, C::NotChecked, C::NotRecorded, C::ServerContradictsItself, C::Broken, C::Ended];
    let mut said: Vec<_> = all.map(|c| text::contact_chain(contact_chain(c), "Ana", false)).to_vec();
    assert!(said[0].is_empty() && said[1..].iter().all(|t| !t.is_empty()));
    said.dedup();
    assert_eq!(said.len(), 7);
    for how in [Stands::Open, Stands::Ended, Stands::Broken, Stands::PassedOn] {
        for waits in [false, true] {
            let chain = own_chain(&engine::Latest { stands: how, by: [7; 32], waits });
            assert_eq!(chain.text.is_empty(), how == Stands::Open);
            assert_eq!(chain.text.contains("can still be replaced"), waits && how != Stands::Open);
            assert_eq!(chain.by.len(), 64);
        }
    }
}

/// None of the answers about a card behind a note proves who sent it: the button is there only when
/// there is a card, and the text begins with the doubt.
#[test]
fn a_card_behind_a_note_proves_no_sender() {
    use cards::{Behind, WhyNot};
    let _: fn(&Behind) -> NbkCardBehind = behind;
    let not = [WhyNot::OnlyTheHash, WhyNot::NoCard, WhyNot::NotChecked].map(|w| behind(&Behind::NotCheckable(w)));
    for (what, there) in [(NbkCardBehind::SameNotebook, true), (NbkCardBehind::Hint, true), (not[0], false), (not[1], false), (not[2], false)] {
        for not_sure in [
            None, Some(NbkNotSure::Waiting), Some(NbkNotSure::NotChecked), Some(NbkNotSure::ServerContradictsItself),
            Some(NbkNotSure::ChainBroken), Some(NbkNotSure::ChainEnded), Some(NbkNotSure::SeveralContacts), Some(NbkNotSure::NotOnChain),
        ] {
            let (said, button) = text::card_behind(what, not_sure);
            assert!(said.starts_with("Not "), "{said}");
            assert_eq!(!button.is_empty(), there, "{what:?}");
            // That it is nobody the owner knows is said only when that was looked at.
            let is_known = matches!(not_sure, None | Some(NbkNotSure::NotOnChain | NbkNotSure::ChainBroken | NbkNotSure::ChainEnded));
            assert_eq!(said.contains("Not a contact of yours"), what == NbkCardBehind::SameNotebook && is_known, "{not_sure:?}: {said}");
        }
    }
}

/// A mark is of one note, has no date, and never makes it proven.
#[test]
fn a_mark_of_the_owner_proves_nothing() {
    let mut marks = store::Marks::default();
    assert_eq!(by_you(&marks, None, Some(1)), NbkByYou::Nothing);
    marks.sender = Some([1; 32]);
    assert_eq!(by_you(&marks, Some(1), None), NbkByYou::Picked { person: person(1) });
    // "Verified" stays with the one whom the note named then.
    marks.verified_by_you = true;
    assert_eq!(by_you(&marks, Some(1), Some(1)), NbkByYou::Verified);
    assert_eq!(by_you(&marks, Some(1), Some(2)), NbkByYou::Picked { person: person(1) });
    marks.sender = None;
    assert_eq!(by_you(&marks, None, Some(1)), NbkByYou::Nothing);
    for from in [NbkFrom::Unknown, NbkFrom::SaysItIsFrom { person: person(1) }, NbkFrom::NotebookOf { person: person(1) }] {
        for by_you in [NbkByYou::Verified, NbkByYou::Picked { person: person(1) }] {
            for compared in [NbkCompared::NoContact, NbkCompared::NotCompared, NbkCompared::Compared] {
                let note = NbkNote::sent_by(from.clone(), None, by_you.clone());
                let (title, said) = text::sender(&note, compared);
                assert!(!note.proven && title != "Sender confirmed" && title != "Words not compared", "{title}");
                assert!(["Graffito could not confirm it.", "This public note does not"].iter().any(|doubt| said.starts_with(doubt)), "{said}");
                assert!(text::compare_button(&note, compared).is_empty());
            }
        }
    }
    // What the engine found against a name that the owner picked stands under it too, as in the list.
    let picked = |not_sure| {
        let mut note = NbkNote::sent_by(NbkFrom::Unknown, not_sure, NbkByYou::Picked { person: person(1) });
        note.name_server(true);
        text::sender(&note, NbkCompared::NoContact)
    };
    let first = "Graffito could not confirm it. You marked this note as from Person 1.";
    assert_eq!(picked(None), ("Picked by you".to_string(), first.to_string()));
    for (why, says) in [
        (NbkNotSure::Waiting, "Not proven before it is in a block."),
        (NbkNotSure::NotChecked, "Not checked yet."),
        (NbkNotSure::ServerContradictsItself, "Not proven. Your node’s answers do not fit together."),
        (NbkNotSure::SeveralContacts, "It fits more than one of your contacts."),
        (NbkNotSure::NotOnChain, "It does not come from the notebook of any contact card you have."),
    ] {
        assert_eq!(picked(Some(why)).1, format!("{first} {says}"));
    }
    // A sender who is only not proven YET: the page says that as the list does, names the same person
    // first, and the mark can be taken back.
    for proof in [NbkProof::SenderProof, NbkProof::Chain, NbkProof::ChainNamesAnotherCard] {
        for by_you in [NbkByYou::Verified, NbkByYou::Picked { person: person(2) }] {
            let from = NbkFrom::Contact { person: person(1), proof };
            let note = NbkNote::sent_by(from, Some(NbkNotSure::Waiting), by_you.clone());
            for compared in [NbkCompared::NotCompared, NbkCompared::Compared] {
                let (title, said) = text::sender(&note, compared);
                assert_eq!(title, "Not proven yet: Person 1");
                assert_eq!(title, note.from_line, "the list says the same");
                let (doubt, mark) = (said.find("Graffito can’t confirm this is from Person 1"), said.find("You marked this note"));
                assert!(doubt.is_some() && doubt < mark, "{said}");
                assert_eq!(said.contains("Person 2"), by_you != NbkByYou::Verified, "{said}");
            }
            assert_eq!(NbkMark::of(&note), NbkMark::Undo);
            let unmarked = NbkNote { by_you: NbkByYou::Nothing, ..note };
            assert_eq!(NbkMark::of(&unmarked), NbkMark::Nothing);
        }
    }
    // Closed again by a lock, it can still be taken back.
    let closed = NbkNote { kind: NbkKind::Private { password: true }, ..NbkNote::sent_by(NbkFrom::NotOpen { notebook_of: None }, None, NbkByYou::Picked { person: person(2) }) };
    assert!(NbkMark::of(&closed) == NbkMark::Undo && text::sender(&closed, NbkCompared::NoContact).1.ends_with("from Person 2."));
}

/// The owner marks what they saw: another note, or the same one when it names somebody else by then,
/// is not marked.
#[test]
fn a_mark_does_not_go_to_another_sender() {
    let note = |from| NbkNote { id: "a".into(), ..NbkNote::sent_by(from, None, NbkByYou::Nothing) };
    let names = [|c| NbkFrom::SaysItIsFrom { person: person(c) }, |c| NbkFrom::NotebookOf { person: person(c) }];
    for of in names {
        let seen = note(of(1));
        assert!(NbkMark::verifies(&seen, "a", 1));
        assert!(!NbkMark::verifies(&seen, "b", 1) && !NbkMark::verifies(&seen, "a", 2) && !NbkMark::verifies(&note(of(2)), "a", 1));
        let marked = NbkNote { by_you: NbkByYou::Verified, ..note(of(1)) };
        assert!(!NbkMark::verifies(&marked, "a", 1));
    }
    let now_unknown = [NbkFrom::Unknown, NbkFrom::Contact { person: person(1), proof: NbkProof::Chain }, NbkFrom::NotOpen { notebook_of: Some(person(1)) }];
    assert!(now_unknown.into_iter().all(|from| !NbkMark::verifies(&note(from), "a", 1)));
}

/// Each answer of the engine to a password has a state, and only the note on the page takes one.
#[test]
fn a_password_opens_the_note_on_the_page_and_is_gone_then() {
    use engine::{Closed as C, PasswordError as P};
    let page = || {
        let mut n = NbkNoteView::default();
        let note = NbkNote {
            id: "a".into(),
            kind: NbkKind::Private { password: true },
            closed: Some(NbkClosed::PasswordNeeded),
            ..NbkNote::sent_by(NbkFrom::NotOpen { notebook_of: None }, None, NbkByYou::Nothing)
        };
        n.set_note(note, NbkCompared::NoContact);
        n
    };
    let n = page();
    assert!(n.password_state == NbkNotePassword::Asked && n.fields == NbkFields::Typing && n.shows_private_text);
    assert!(n.takes_password("a") && !n.takes_password("b"));
    let after = |what| {
        let mut n = page();
        n.set_password(NbkNotePassword::Working, "blue kettle".into());
        assert!(!n.takes_password("a") && n.password.as_str() == "blue kettle" && n.password_text.starts_with("Opening"));
        let (state, why) = tried(what);
        if state == NbkNotePassword::Opened || why.is_some() {
            let mut note = n.note.clone();
            note.closed = why;
            n.set_note(note, NbkCompared::NoContact);
        } else {
            n.set_password(state, "blue kettle".into());
        }
        assert_eq!(n.password_state, state, "{what:?}");
        n
    };
    let mut errors = Vec::new();
    for (what, again) in [
        (Err(P::Wrong), true), (Err(P::OutOfMemory), true), (Err(P::NoSuchNote), false), (Err(P::Closed(C::PasswordNeeded)), true),
        (Err(P::Closed(C::Damaged)), false), (Err(P::Closed(C::Locked)), false), (Ok(()), false),
    ] {
        let n = after(what);
        assert_eq!(n.takes_password("a"), again, "{what:?}");
        // The password stays only where it can be sent once more.
        assert_eq!((n.password.is_empty(), n.fields), if again { (false, NbkFields::Typing) } else { (true, NbkFields::Clear) }, "{what:?}");
        errors.push(n.password_error.clone());
        // Another note has nothing of it, nor does a lock leave any.
        let (mut other, mut locked) = (n.clone(), n.clone());
        other.set_note(NbkNote { id: "b".into(), ..page().note }, NbkCompared::NoContact);
        assert!(other.password.is_empty() && other.password_state == NbkNotePassword::Asked);
        locked.lock();
        assert!(locked.password.is_empty() && locked.fields == NbkFields::Clear && !locked.shows_private_text && locked.open_button.is_empty());
        assert_eq!(locked.password_text, "After that, this note needs its password again.");
    }
    // Wrong and damaged cannot be told apart, and the text says so.
    assert!(errors[0].contains("does not open the note") && errors[0].contains("damaged"));
    assert!(errors[1].contains("memory") && !errors[1].contains("password") && errors[3].is_empty() && errors[6].is_empty());
    // A refresh of the same note keeps what is going on.
    let mut n = after(Err(P::Wrong));
    n.set_note(page().note, NbkCompared::NoContact);
    assert!(n.password_state == NbkNotePassword::Wrong && !n.password.is_empty());
}

/// Every refusal of the shell, also those that the page of a card or of closing cannot get.
fn every_refusal() -> Vec<NbkRefused> {
    use NbkRefused::*;
    let all = vec![
        Locked, NobodyChosen, TextEmpty, TextNotAllowed, TextTooLong, PasswordEmpty, NotebookWaits { why: NbkWhy::TwoSpends },
        OwnCardsWait { why: NbkWhy::CardMissing }, LookAgain, RecordCardFirst, PayToNotebookFirst, EmptyMailboxFirst, NoMoreCards,
        SearchFirst, JoinFirst, WaitForABlock, NoContactCard { recipient: 0 }, TooLittle { recipient: 0, least: 294 }, Recipients,
        OtherNetwork, NoBitcoin, BitcoinNotReady, NotEnoughBitcoin, AmountsTooHigh, TooLarge, ServerMissing, TooFarBack,
        NoRandomNumbers, NotEnoughMemory, NotTheNewest, InABlock, NotFromHere, FeeTooLow { least: 1 }, NotReplaceable, NotSigned,
        NotWhatWasMeant { problems: Vec::new() }, ProgramError, PasswordsDiffer,
    ];
    let nr = |r: &NbkRefused| match r {
        Locked => 0, NobodyChosen => 1, TextEmpty => 2, TextNotAllowed => 3, TextTooLong => 4, PasswordEmpty => 5, NotebookWaits { .. } => 6,
        OwnCardsWait { .. } => 7, LookAgain => 8, RecordCardFirst => 9, PayToNotebookFirst => 10, EmptyMailboxFirst => 11, NoMoreCards => 12,
        SearchFirst => 13, JoinFirst => 14, WaitForABlock => 15, NoContactCard { .. } => 16, TooLittle { .. } => 17, Recipients => 18,
        OtherNetwork => 19, NoBitcoin => 20, BitcoinNotReady => 21, NotEnoughBitcoin => 22, AmountsTooHigh => 23, TooLarge => 24,
        ServerMissing => 25, TooFarBack => 26, NoRandomNumbers => 27, NotEnoughMemory => 28, NotTheNewest => 29, InABlock => 30,
        NotFromHere => 31, FeeTooLow { .. } => 32, NotReplaceable => 33, NotSigned => 34, NotWhatWasMeant { .. } => 35, ProgramError => 36, PasswordsDiffer => 37,
    };
    assert_eq!(all.iter().map(nr).collect::<Vec<_>>(), (0..38).collect::<Vec<_>>(), "one is missing");
    all
}

/// The pages of cards, of closing and of moving say nothing of a note that is written, and a reason
/// has the text for "cannot come up here" only where the engine really has no way to it.
#[test]
fn no_page_of_cards_or_closing_speaks_of_writing_a_note() {
    use crate::view::NbkWhy as Y;
    // What a notebook or a card means for later notes. It is true on every page.
    let of_later = [
        "contacts could not check a note by the present one.", "contacts could not check a note by the old one.",
        "your next note opens it again.", "does not say that your notes carry a sender proof",
        // Where the sats are from, and not what the owner does.
        "the sats that came with notes",
    ];
    let whys = [
        Y::SentNotFound, Y::TwoSpends, Y::SignatureWrong, Y::OrderNotKnown, Y::ScanIncomplete, Y::ChainEnded, Y::ChainBroken,
        Y::ChainPassedOn, Y::CardsMadeAgain, Y::CardNameNeeded, Y::CardMissing, Y::CardChainNotOpen, Y::CardWithoutProof,
        Y::DiskRefused, Y::FilesBusy, Y::BackupNotOff, Y::FileChanged, Y::EarlierNotSure, Y::LostNotTold, Y::ServerProofWrong,
        Y::AddressesWrong, Y::ProgramError,
    ];
    // Each one once: 22 differ, and `each_reason_of_the_engine_has_one_fact` counts them in the source.
    let source = include_str!("../view/nbk.rs").split("pub enum NbkWhy {\n").nth(1).unwrap().split("\n}\n").next().unwrap();
    let mut listed: Vec<_> = source.lines().map(str::trim).filter(|l| !l.starts_with("//")).map(|l| l.trim_end_matches(',')).collect();
    let mut here: Vec<_> = whys.iter().map(|w| format!("{w:?}")).collect();
    listed.sort();
    here.sort();
    assert_eq!(here, listed);
    let waits = whys.into_iter().flat_map(|why| [NbkRefused::NotebookWaits { why }, NbkRefused::OwnCardsWait { why }]);
    let mut do_not_fit = [Vec::new(), Vec::new(), Vec::new()];
    // The pages that move bitcoin offer only what works from them: `every_button_of_a_refusal_does_something`.
    for why in every_refusal().into_iter().chain(waits.clone()) {
        for n in [text::close_refused(&why), text::move_refused(&why)] {
            assert_eq!(n.button.is_empty(), n.way_out == NbkWayOut::Nothing, "{why:?}");
            assert_eq!(n.way_out == NbkWayOut::Unlock, why == NbkRefused::Locked, "{why:?}");
            let works = [NbkWayOut::Nothing, NbkWayOut::Unlock, NbkWayOut::TryAgain, NbkWayOut::SearchAgain];
            assert!(works.contains(&n.way_out), "{why:?}: {n:?}");
        }
    }
    for why in every_refusal().into_iter().chain(waits) {
        let card = text::no_card(&NbkNoCard::Refused { why: why.clone() });
        for (nr, n) in [card, text::close_refused(&why), text::move_refused(&why)].into_iter().enumerate() {
            assert!(!n.text.is_empty(), "{nr}, {why:?}");
            if n.text.starts_with("It gave a reason that does not belong") {
                do_not_fit[nr].push(why.clone());
            }
            let said = of_later.iter().fold(format!("{} {}", n.title, n.text).to_lowercase(), |said, ok| said.replace(ok, ""));
            for word in said.split(|c: char| !c.is_alphabetic()) {
                let bad = ["note", "notes", "write", "wrote", "password", "recipient", "recipients", "readers", "sped"];
                assert!(!bad.contains(&word), "{nr}, {why:?}: {said}");
            }
        }
    }
    // Of a text, a password, a contact who reads, an amount beside the rest, or a higher fee. None of these
    // has any part in `cards::record_card`, `pay::end` with the rest alone, `pay::join_before_end` or
    // `pay::empty_mailboxes`. Whatever is added here needs the same reason.
    use NbkRefused::*;
    let never = [
        TextEmpty, TextNotAllowed, TextTooLong, PasswordEmpty, NoContactCard { recipient: 0 }, TooLittle { recipient: 0, least: 294 },
        NotEnoughMemory, NotTheNewest, InABlock, NotFromHere, FeeTooLow { least: 1 }, NotReplaceable, PasswordsDiffer,
    ];
    let of = |more: &[NbkRefused], page: &[NbkRefused]| page.len() == never.len() + more.len() && never.iter().chain(more).all(|w| page.contains(w));
    // Only closing takes an address.
    let no_address = [NobodyChosen, Recipients, OtherNetwork];
    assert!(of(&no_address, &do_not_fit[0]), "{:?}", do_not_fit[0]);
    assert!(of(&[], &do_not_fit[1]), "{:?}", do_not_fit[1]);
    assert!(of(&no_address, &do_not_fit[2]), "{:?}", do_not_fit[2]);
    assert_eq!(text::close_refused(&NobodyChosen).text, "Choose where the bitcoin goes.");
}

/// "Again" only to who compared before, a server's word as the server's, and a doubt about a person
/// is never hidden behind the state of a chain.
#[test]
fn a_doubt_about_a_person_stays_and_a_server_is_named() {
    let takes = |compared| text::looked(&NbkLooked::Takes { person: person(1), compared }, None, None).1;
    assert!(takes(NbkCompared::Compared).contains("compare the words again"));
    for never in [NbkCompared::NotCompared, NbkCompared::NoContact] {
        assert!(takes(never).starts_with("Words not compared.") && !takes(never).contains("again"));
    }
    for why in every_why_asked() {
        assert!(!text::why_asked(why_asked(why), "Ana", "Ben", false).contains("ords again"), "{why:?}");
        assert!(!text::contacts_see(NbkContactsSee::Asked { why: why_asked(why) }).contains("again"), "{why:?}");
    }
    use engine::ContactChain as C;
    for chain in [C::Checked, C::Waiting, C::NotChecked, C::NotRecorded, C::ServerContradictsItself, C::Broken, C::Ended] {
        for stopped in [false, true] {
            let line = |compared| text::contact_line(compared, contact_chain(chain), stopped);
            assert!(line(NbkCompared::NotCompared).starts_with("Words not compared"), "{chain:?}");
            assert!(line(NbkCompared::NotCompared).ends_with(&line(NbkCompared::Compared)), "{chain:?}");
        }
    }
    let ended = [
        text::own_chain(NbkStands::Ended, false), text::own_chain(NbkStands::Broken, false),
        text::contacts_see(NbkContactsSee::Asked { why: NbkWhyAsked::ChainEnded }), text::why_asked(NbkWhyAsked::ChainEnded, "Ana", "", false),
        text::own_chain(NbkStands::PassedOn, true), text::contacts_see(NbkContactsSee::Asked { why: NbkWhyAsked::ChainBroken }),
        crate::copy::notebooks::from_detail(&NbkFrom::Unknown, Some(NbkNotSure::ChainEnded), &NbkByYou::Nothing, None),
    ];
    assert!(ended.iter().all(|said| said.to_lowercase().contains("the server shows")), "{ended:?}");
    // Where no server is named, it only seems so.
    assert!(text::contact_chain(NbkContactChain::Ended, "Ana", false).starts_with("This notebook looks closed."));
}

/// Each kind of transaction has one page that sends it, never both and never none but for what
/// cannot be sent or has no page yet.
#[test]
fn what_is_no_note_is_sent_from_its_own_page() {
    use confirm::What as W;
    let steps = [pay::After::AskAgain, pay::After::ThenCard { more: 1 }, pay::After::ThenEnd { more: 1 }];
    let review = |is: &W, next: pay::After| {
        let mut r = NbkReviewView { id: "a".into(), after: after(next), ..Default::default() };
        r.set_what(what(is));
        r.send_button = crate::copy::notebooks_write::send_button(&r.what).into();
        r
    };
    for next in steps {
        let page = NbkStepReviewView::of(review(&W::Payment { keeps_chain: true }, next), None, None);
        assert!(page.can_send && page.send_button == "Move bitcoin", "{next:?}");
    }
    let end = NbkStepReviewView::of(review(&W::End, pay::After::Ended), None, Some(9));
    assert!(end.can_send && end.send_button == "Close notebook" && end.arrives_line == "Arrives: 9 sats");
    // A payment to somebody has no page, and a note keeps its own.
    for (is, next) in [
        (W::Payment { keeps_chain: true }, pay::After::ChainGoesOn), (W::Payment { keeps_chain: false }, pay::After::ChainStops),
        (W::Myself { password: false }, pay::After::ChainGoesOn), (W::CannotSend(confirm::CannotSend::NotANote), pay::After::ChainGoesOn),
    ] {
        let page = NbkStepReviewView::of(review(&is, next), None, None);
        assert!(!page.can_send && page.send_button.is_empty(), "{is:?}");
        assert!(page.review.send_button.is_empty() && !page.review.can_send && !page.review.may_send(), "{is:?}");
    }
    // A refusal, a question or no id takes the button's effect away.
    let of = |change: fn(&mut NbkReviewView)| {
        let mut r = review(&W::End, pay::After::Ended);
        change(&mut r);
        NbkStepReviewView::of(r, None, None).can_send
    };
    assert!(of(|_| {}));
    assert!(!of(|r| r.id.clear()));
    assert!(!of(|r| r.refused = Some(NbkRefused::ProgramError)));
    assert!(!of(|r| r.question.ask = NbkAsk::PayAgain));
}

/// Bitcoin that a waiting transaction uses is counted apart, and the end does not wait for it.
#[test]
fn an_end_names_what_is_tied_up() {
    assert!(text::close_waiting(None).is_empty());
    let said = text::close_waiting(Some(4_000));
    assert!(said.starts_with("4,000 sats are tied up") && said.contains("does not wait for them"), "{said}");
    assert!(staying(&pay::Stays::default()) == NbkStays::default());
    assert!(text::CLOSE_ARRIVING.contains("stays in this notebook"));
    for why in [send::Refusal::JoinFirst, send::Refusal::SearchFirst, send::Refusal::NoCoin, send::Refusal::EmptyMailboxFirst] {
        assert!(!text::close_refused(&refused(&why)).title.is_empty(), "{why:?}");
    }
    assert_eq!(n(3), 3);
}

/// The real back from each page, and from a page to the one it was opened from.
#[test]
fn back_leaves_each_page_of_cards_to_where_it_came_from() {
    use Route::*;
    let stop = AtomicBool::new(false);
    for (name, way) in [
        ("nbk-own-card", &[NbkNotebook, NbkList][..]),
        ("nbk-record-card", &[NbkOwnCard, NbkNotebook]),
        ("nbk-card-settings", &[NbkNotebook]),
        ("nbk-contacts", &[NbkList]),
        ("nbk-add-contact", &[NbkContacts, NbkList]),
        ("nbk-contact", &[NbkContacts]),
        ("nbk-compare", &[NbkContact, NbkContacts]),
        ("nbk-note-page", &[NbkNotebook]),
        ("nbk-close", &[NbkNotebook]),
        ("nbk-step-review", &[NbkRecordCard]),
        ("nbk-step-review-end", &[NbkClose, NbkNotebook]),
        ("nbk-step-review-received", &[NbkReceivedSats, NbkCardSettings, NbkNotebook]),
        ("nbk-bitcoin", &[NbkList]),
    ] {
        let mut st = boot(true);
        st.view = crate::fixture(name).unwrap();
        for to in way {
            assert!(st.nav_back(&stop, &mut |_| {}), "{name}");
            assert_eq!(st.view.ui.screen, *to, "{name}");
        }
    }
    for (name, from) in [("nbk-record-card", NbkCardSettings), ("nbk-compare", NbkNotePage)] {
        let mut st = boot(true);
        st.view = crate::fixture(name).unwrap();
        st.view.ui.return_screen = from;
        assert!(st.nav_back(&stop, &mut |_| {}));
        assert_eq!(st.view.ui.screen, from, "{name}");
    }
}

/// The real back from each page with a field takes what was typed there. The other pages stay.
#[test]
fn back_clears_what_was_typed() {
    let stop = AtomicBool::new(false);
    let typed = |v: &crate::Views| {
        [
            &v.nbk_record_card.card_name, &v.nbk_add_contact.card_text, &v.nbk_add_contact.contact_name, &v.nbk_contact.name,
            &v.nbk_close.address, &v.nbk_note_page.password,
        ]
        .iter()
        .filter(|s| !s.is_empty())
        .count()
    };
    let mut seen = std::collections::BTreeSet::new();
    for name in crate::fixture_names().iter().filter(|n| n.starts_with("nbk-")) {
        let mut st = boot(true);
        st.view = crate::fixture(name).unwrap();
        let page = st.view.ui.screen;
        if typed(&st.view) == 0 || page == Route::NbkCompare {
            continue;
        }
        assert!(st.nav_back(&stop, &mut |_| {}) && st.view.ui.screen != page, "{name}");
        assert_eq!(typed(&st.view), 0, "{name}");
        let v = &st.view;
        let fields = [v.nbk_record_card.fields, v.nbk_add_contact.fields, v.nbk_contact.fields, v.nbk_close.fields, v.nbk_note_page.fields];
        assert_eq!(fields, [NbkFields::Clear; 5], "{name}");
        seen.insert(format!("{page:?}"));
    }
    assert_eq!(seen.len(), 5, "{seen:?}");
}

/// A pasted card, a name and an address (each can be anything that was in the clipboard) are in the
/// actions, and `Debug` of an action, as a log would print it, has none of them.
#[test]
fn no_action_prints_what_was_pasted() {
    let typed = [
        NbkAction::CardText("PRIVATE WORDS".into()),
        NbkAction::CardName("PRIVATE WORDS".into()),
        NbkAction::ContactName("PRIVATE WORDS".into()),
        NbkAction::CloseToAddress("PRIVATE WORDS".into()),
        NbkAction::OpenWithPassword("a".into(), "PRIVATE WORDS".into()),
        given(&cards::Given::Text("PRIVATE WORDS")),
    ];
    for action in typed {
        assert!(every_action().iter().any(|a| std::mem::discriminant(a) == std::mem::discriminant(&action)));
        for said in [format!("{action:?}"), format!("{:?}", crate::Action::Nbk(action.clone())), format!("{action:#?}")] {
            assert!(!said.contains("PRIVATE") && said.contains("redacted"), "{said}");
        }
    }
    assert_eq!(given(&cards::Given::File(&[1])), NbkAction::CardFile);
    assert_eq!(given(&cards::Given::Transaction([0; 32])), NbkAction::LookAtSenderCard("00".repeat(32)));
}
