//! The contract of cards, contacts, who sent a note, closing and the bitcoin of all notebooks
//! (`view/nbk_cards.rs`) before the engine is wired in: each fact and each refusal of the engine has
//! one here, back works, and nothing pasted is printed.
//!
//! As in `nbk_contract_tests.rs`, the functions below have no rest arm: a new variant in the engine
//! stops this from compiling. They are a sketch of what the wiring needs, not the wiring.

use super::nbk_contract_tests::{boot, every_action};
use super::nbk_write_contract_tests::{after, n, own_cards, refused, shown_id, what, why_stays};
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

/// The page of the own card, out of what is handed over. The card is there as a `Secret` alone.
fn own_card(found: &cards::HandOver) -> NbkOwnCardView {
    let mut page = NbkOwnCardView { number: 0, name: "Diary".into(), ..Default::default() };
    match found {
        cards::HandOver::Ready(ready) => {
            let cards::ToHandOver { form, code, number, name, has_promise, made_here, place: at } = &**ready;
            let (form, link) = match form {
                cards::Form::Pointer(link) => (NbkCardForm::Whole, link),
                cards::Form::File { file: _, link } => (NbkCardForm::Hash, link),
            };
            page.state = NbkOwnCardState::Ready;
            (page.form, page.link) = (form, link.as_str().into());
            page.words = NbkCheckWords::of(*code);
            (page.card_number, page.card_name) = (Some(*number), name.clone());
            (page.sender_proof, page.made_here, page.place) = (*has_promise, *made_here, place(*at));
            if !made_here {
                page.question = text::card_question(NbkCardAsk::FoundCard, "Diary", Vec::new());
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
fn looked(what: &Result<cards::Looked, cards::NotAccepted>) -> NbkAddContactView {
    let mut page = NbkAddContactView::default();
    page.looked = match what {
        Err(why) => NbkLooked::NotAccepted { why: not_accepted(*why) },
        Ok(cards::Looked::YourOwn) => NbkLooked::YourOwn,
        Ok(cards::Looked::AlreadyHeld { contact, in_use }) => NbkLooked::AlreadyHeld { person: person(*contact), in_use: *in_use },
        Ok(cards::Looked::OfContact(contact)) => NbkLooked::OfContact { person: person(*contact) },
        Ok(cards::Looked::Takes(takes)) => NbkLooked::Takes { person: person(takes.contact()) },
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

/// What a refresh and a look along the chain say of a contact.
fn contact(of: &engine::Contact, state: &engine::ContactState, followed: Option<&cards::Followed>) -> NbkContactView {
    let engine::ContactState { contact, chain, taken: _, not_taken: refused } = state;
    let (chain, refused) = match followed {
        Some(cards::Followed { chain, takes: _, not_taken }) => (*chain, *not_taken),
        None => (*chain, *refused),
    };
    NbkContactView {
        person: Some(person(*contact)),
        compared: if of.is_compared() { NbkCompared::Compared } else { NbkCompared::NotCompared },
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

/// The marks of the book. One sender at most, and no date.
fn by_you(marks: &store::Marks, picked: Option<u32>) -> NbkByYou {
    let store::Marks { read: _, hidden: _, verified_by_you, sender } = marks;
    match (verified_by_you, sender) {
        (_, Some(_)) => picked.map_or(NbkByYou::Nothing, |c| NbkByYou::Picked { person: person(c) }),
        (true, None) => NbkByYou::Verified,
        (false, None) => NbkByYou::Nothing,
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
    let _: fn(&Result<cards::Looked, cards::NotAccepted>) -> NbkAddContactView = looked;
    let _: fn(&engine::Contact, &engine::ContactState, Option<&cards::Followed>) -> NbkContactView = contact;
    let _: fn(&Result<pay::Moving, send::Refusal>) -> (NbkReceived, NbkStays, Option<NbkRefused>) = moving;
    // What of them can be made here.
    let of = |what| looked(&Ok(what)).looked;
    assert_eq!(of(cards::Looked::YourOwn), NbkLooked::YourOwn);
    assert_eq!(of(cards::Looked::OfContact(3)), NbkLooked::OfContact { person: person(3) });
    assert_eq!(of(cards::Looked::AlreadyHeld { contact: 3, in_use: false }), NbkLooked::AlreadyHeld { person: person(3), in_use: false });
    assert_eq!(late(cards::Late), NbkLooked::LookAgain);
    let new = engine::Contact { number: 4, cards: Vec::new(), trust: Default::default() };
    let state = |chain, not_taken| engine::ContactState { contact: 4, chain, taken: Vec::new(), not_taken };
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
    let ready = |form, made_here| {
        let to = cards::ToHandOver {
            form,
            code: ["one", "two", "three", "four", "five", "six", "seven", "eight"],
            number: 1,
            name: "Sam".into(),
            has_promise: true,
            made_here,
            place: engine::Place::InBlock { height: 9, confirmations: None },
        };
        own_card(&cards::HandOver::Ready(Box::new(to)))
    };
    let link = || cards::Form::File { file: vec![1], link: "the long link".into() };
    let page = ready(link(), true);
    assert!(page.can_share && page.form == NbkCardForm::Hash && page.link.as_str() == "the long link");
    assert_eq!((page.words.words.len(), page.place), (8, NbkPlace::InBlock { height: 9, confirmations: None }));
    assert_eq!(ready(cards::Form::Pointer("short".into()), true).form, NbkCardForm::Whole);
    let both = vec![cards::StillWaits::RecordInABlock, cards::StillWaits::PaymentInABlock(20)];
    let waits = own_card(&cards::HandOver::Waits(both));
    assert!(waits.waits.len() == 2 && waits.notice.text.contains("in a block"));
    for page in [ready(link(), false), waits] {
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
    let copied = text::looked(&NbkLooked::OfContact { person: person(1) }, None).1;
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
        let said = text::why_asked(why_asked(why), "Ana", "Ben");
        assert_eq!(said.is_empty(), why == cards::WhyAsked::NewContact, "{why:?}");
        if matches!(why, cards::WhyAsked::ChainBroken | cards::WhyAsked::ChainEnded | cards::WhyAsked::OtherChain) {
            assert!(said.starts_with("The server "), "{said}");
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
}

#[test]
fn every_chain_has_its_words() {
    use engine::{ContactChain as C, Stands};
    let all = [C::Checked, C::Waiting, C::NotChecked, C::NotRecorded, C::ServerContradictsItself, C::Broken, C::Ended];
    let mut said: Vec<_> = all.map(|c| text::contact_chain(contact_chain(c))).to_vec();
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
        let (said, button) = text::card_behind(what);
        assert!(said.starts_with("Not "), "{said}");
        assert_eq!(!button.is_empty(), there, "{what:?}");
    }
}

/// A mark is of one note, has no date, and never makes it proven.
#[test]
fn a_mark_of_the_owner_proves_nothing() {
    let mut marks = store::Marks::default();
    assert_eq!(by_you(&marks, None), NbkByYou::Nothing);
    marks.verified_by_you = true;
    assert_eq!(by_you(&marks, None), NbkByYou::Verified);
    marks.sender = Some([1; 32]);
    assert_eq!(by_you(&marks, Some(1)), NbkByYou::Picked { person: person(1) });
    for from in [NbkFrom::Unknown, NbkFrom::SaysItIsFrom { person: person(1) }, NbkFrom::NotebookOf { person: person(1) }] {
        for by_you in [NbkByYou::Verified, NbkByYou::Picked { person: person(1) }] {
            for compared in [NbkCompared::NoContact, NbkCompared::NotCompared, NbkCompared::Compared] {
                let note = NbkNote::sent_by(from.clone(), None, by_you.clone());
                let (title, said) = text::sender(&note, compared);
                assert!(!note.proven && title != "Sender confirmed" && title != "Words not compared", "{title}");
                assert!(["The app ", "This public note does not"].iter().any(|doubt| said.starts_with(doubt)), "{said}");
                assert!(text::compare_button(&note, compared).is_empty());
            }
        }
    }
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

/// A pasted card, a name and an address (each can be anything that was in the clipboard) are in the
/// actions, and `Debug` of an action, as a log would print it, has none of them.
#[test]
fn no_action_prints_what_was_pasted() {
    let typed = [
        NbkAction::CardText("PRIVATE WORDS".into()),
        NbkAction::CardName("PRIVATE WORDS".into()),
        NbkAction::ContactName("PRIVATE WORDS".into()),
        NbkAction::CloseToAddress("PRIVATE WORDS".into()),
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
