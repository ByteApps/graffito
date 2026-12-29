//! The contract of the new notebooks (`view/nbk.rs`) before the engine is wired in: the flag, the
//! actions that do nothing yet, back, and that each fact of the engine has exactly one here.
//!
//! The functions below have no rest arm: a new variant in the engine stops this from compiling.
//! They are a sketch of what the wiring needs, not the wiring.

use super::boot::{boot_state, BootOptions};
use super::*;
use crate::copy::notebooks as text;
use crate::view::*;
use crate::{NbkAction, TestHost};
use app_core::notebook_state as engine;
use app_core::notebook_store as store;
use std::sync::Arc;

pub(super) fn boot(new_notebooks: bool) -> State {
    let dir = test_dir("nbk-contract-tests");
    let options =
        BootOptions { data_dir: Some(dir), network: Some("regtest".into()), new_notebooks, ..Default::default() };
    boot_state(Arc::new(TestHost::new()), options)
}

pub(super) fn every_action() -> Vec<NbkAction> {
    use NbkAction::*;
    let some = || vec!["a".to_string()];
    vec![
        RefreshList, Unlock, Open(0), Create("Diary".into()), RenameStart(0), Archive(0, true), Refresh, SearchAgain(0),
        AddBitcoin, UseOldAddress, GiveUp("a".into()), ToldOfLost(some()), ToldOfCards(some()),
        LetGoMissing(some(), some()), NameCard("Mia".into()),
        WriteNote, AddContact(1), AddAddress("a".into()), RemoveRecipient("a".into()), RecipientSats("a".into(), 294),
        SetReaders(NbkReaders::Everyone), NoteText("a".into()), PasswordOn(true), NotePassword("a".into()),
        PasswordCost(NbkPasswordCost::Maximum), BringCard(true), FeeSpeed(NbkFeeSpeed::Fast), FeeRate(2_000),
        AskForCard("a".into()), ReviewNote, Send("a".into()), Answer(NbkAsk::PayAgain, NbkAnswer::PayAgain),
        SendAgain("a".into()), Faster("a".into()),
    ]
}

/// No build offers them by itself, and the flag changes nothing but its own field.
#[test]
fn the_flag_is_off_by_default_and_sets_only_its_own_field() {
    assert!(!BootOptions::default().new_notebooks);
    let (off, mut on) = (boot(false), boot(true));
    assert_eq!(off.view.nbk_list, NbkListView::default());
    assert!(on.view.nbk_list.offered);
    on.view.nbk_list.offered = false;
    assert!(on.view == off.view, "the flag changed something else");
}

/// Also with the flag on.
#[test]
fn no_action_answers_yet() {
    let names: Vec<_> = crate::ids::action_variants().into_iter().filter(|(e, _)| e == "Nbk").flat_map(|(_, v)| v).collect();
    assert_eq!(every_action().len(), names.len(), "every_action is not every action: {names:?}");
    for on in [false, true] {
        let mut st = boot(on);
        let before = st.view.clone();
        for action in every_action() {
            st.dispatch_nbk(action.clone());
            assert!(st.view == before, "{action:?} changed a view");
        }
    }
}

/// The real back, from the page of "Add bitcoin" down to the list, which is a root.
#[test]
fn back_goes_to_the_notebook_and_then_to_the_list() {
    let mut st = boot(true);
    st.view = crate::fixture("nbk-add-bitcoin").unwrap();
    let stop = std::sync::atomic::AtomicBool::new(false);
    let mut back = || {
        let moved = st.nav_back(&stop, &mut |_| {});
        (moved, st.view.ui.screen)
    };
    assert_eq!(back(), (true, Route::NbkNotebook));
    assert_eq!(back(), (true, Route::NbkList));
    assert_eq!(back(), (false, Route::NbkList));
}

pub(super) fn no_answer(why: engine::NoAnswer) -> NbkWhy {
    match why {
        engine::NoAnswer::NotInScan => NbkWhy::SentNotFound,
        engine::NoAnswer::TwoSpends => NbkWhy::TwoSpends,
        engine::NoAnswer::NotSigned => NbkWhy::SignatureWrong,
        engine::NoAnswer::PlaceNotKnown => NbkWhy::OrderNotKnown,
        engine::NoAnswer::ScanIncomplete => NbkWhy::ScanIncomplete,
    }
}

pub(super) fn store_refused(why: &store::StoreError) -> NbkWhy {
    match why {
        store::StoreError::Disk(_) => NbkWhy::DiskRefused,
        store::StoreError::Busy => NbkWhy::FilesBusy,
        store::StoreError::Backup(_) => NbkWhy::BackupNotOff,
        store::StoreError::Changed => NbkWhy::FileChanged,
        store::StoreError::Waits => NbkWhy::EarlierNotSure,
        store::StoreError::TellFirst => NbkWhy::LostNotTold,
        store::StoreError::NotShown(_) => NbkWhy::ServerProofWrong,
        store::StoreError::Refused(_) => NbkWhy::ProgramError,
        store::StoreError::Addresses(_) => NbkWhy::AddressesWrong,
    }
}

fn goes_on(so: &engine::GoesOn) -> Option<(NbkWhy, NbkStops)> {
    match so {
        engine::GoesOn::At(_) | engine::GoesOn::NewChain(engine::WhyNew::First) => None,
        engine::GoesOn::NewChain(engine::WhyNew::Ended) => Some((NbkWhy::ChainEnded, NbkStops::Nothing)),
        engine::GoesOn::NewChain(engine::WhyNew::Broken) => Some((NbkWhy::ChainBroken, NbkStops::UntilSeen)),
        engine::GoesOn::NewChain(engine::WhyNew::PassedOn) => Some((NbkWhy::ChainPassedOn, NbkStops::UntilSeen)),
        engine::GoesOn::NoAnswer(why) => Some((no_answer(*why), NbkStops::Everything)),
    }
}

fn cards(list: &engine::CardList) -> Option<(NbkWhy, NbkStops)> {
    let why = match list {
        engine::CardList::Known => return None,
        engine::CardList::MadeAgain => return Some((NbkWhy::CardsMadeAgain, NbkStops::Nothing)),
        engine::CardList::NotKnown(why) => match why {
            engine::CardsNotKnown::NoAnswer(why) => no_answer(*why),
            engine::CardsNotKnown::CannotName => NbkWhy::CardNameNeeded,
            engine::CardsNotKnown::LacksOne => NbkWhy::CardMissing,
            engine::CardsNotKnown::Store(why) => store_refused(why),
        },
    };
    Some((why, NbkStops::PrivateNotes))
}

/// `GoesOn`, `CardList` and a refused store: each reason has its own fact, and each fact but the
/// two of the contact card (`notebook_cards::WhyRecord`, on a branch of its own) comes from one.
#[test]
fn each_reason_of_the_engine_has_one_fact() {
    use engine::{CardList, CardsNotKnown, GoesOn, NoAnswer, WhyNew};
    use store::StoreError;
    let none = [NoAnswer::NotInScan, NoAnswer::TwoSpends, NoAnswer::NotSigned, NoAnswer::PlaceNotKnown, NoAnswer::ScanIncomplete];
    let refused = || {
        let kind = std::io::ErrorKind::Other;
        vec![
            StoreError::Disk(kind), StoreError::Busy, StoreError::Backup(kind), StoreError::Changed, StoreError::Waits,
            StoreError::TellFirst, StoreError::NotShown(store::NotShown(Vec::new())), StoreError::Refused("a test"),
            StoreError::Addresses(app_core::Error::Store("a test".into())),
        ]
    };
    let chain = none.iter().map(|w| GoesOn::NoAnswer(*w)).chain([WhyNew::Ended, WhyNew::Broken, WhyNew::PassedOn].map(GoesOn::NewChain));
    let mut facts: Vec<NbkWhy> = chain.map(|g| goes_on(&g).expect("a reason").0).collect();
    facts.extend([CardList::MadeAgain, CardList::NotKnown(CardsNotKnown::CannotName), CardList::NotKnown(CardsNotKnown::LacksOne)].iter().map(|c| cards(c).expect("a reason").0));
    facts.extend(refused().iter().map(store_refused));
    let mut shown: Vec<String> = facts.iter().map(|w| format!("{w:?}")).collect();
    shown.sort();
    let all = shown.len();
    shown.dedup();
    assert_eq!((all, shown.len()), (20, 20), "two reasons share a fact");

    assert_eq!(goes_on(&GoesOn::NewChain(WhyNew::First)), None);
    assert_eq!(cards(&CardList::Known), None);
    // The same reason stops less when it is only about the cards.
    for why in none {
        assert_eq!(cards(&CardList::NotKnown(CardsNotKnown::NoAnswer(why))), Some((no_answer(why), NbkStops::PrivateNotes)));
    }
    for why in refused() {
        let fact = store_refused(&why);
        assert_eq!(cards(&CardList::NotKnown(CardsNotKnown::Store(why))), Some((fact, NbkStops::PrivateNotes)));
    }
}

fn from(sender: &engine::Sender, person: impl Fn(u32) -> NbkPerson) -> NbkFrom {
    match sender {
        engine::Sender::Myself => NbkFrom::Myself,
        engine::Sender::Contact { contact, by } => NbkFrom::Contact {
            person: person(*contact),
            proof: match by {
                engine::By::Tag => NbkProof::SenderProof,
                engine::By::Chain { names_another_card: false } => NbkProof::Chain,
                engine::By::Chain { names_another_card: true } => NbkProof::ChainNamesAnotherCard,
            },
        },
        engine::Sender::NotebookOf(contact) => NbkFrom::NotebookOf { person: person(*contact) },
        engine::Sender::SaysItIsFrom(contact) => NbkFrom::SaysItIsFrom { person: person(*contact) },
        engine::Sender::Unknown => NbkFrom::Unknown,
        engine::Sender::NotOpen { notebook_of } => NbkFrom::NotOpen { notebook_of: notebook_of.map(person) },
    }
}

fn not_sure(why: engine::NotSure) -> NbkNotSure {
    match why {
        engine::NotSure::Waiting => NbkNotSure::Waiting,
        engine::NotSure::NotChecked => NbkNotSure::NotChecked,
        engine::NotSure::ServerContradictsItself => NbkNotSure::ServerContradictsItself,
        engine::NotSure::ChainBroken => NbkNotSure::ChainBroken,
        engine::NotSure::ChainEnded => NbkNotSure::ChainEnded,
        engine::NotSure::SeveralContacts => NbkNotSure::SeveralContacts,
        engine::NotSure::NotOnChain => NbkNotSure::NotOnChain,
    }
}

fn closed(why: engine::Closed) -> NbkClosed {
    match why {
        engine::Closed::Locked => NbkClosed::Locked,
        engine::Closed::PasswordNeeded => NbkClosed::PasswordNeeded,
        engine::Closed::NoPairKeyYet => NbkClosed::NoPairKeyYet,
        engine::Closed::Damaged => NbkClosed::Damaged,
        engine::Closed::NotForUs => NbkClosed::NotForUs,
        engine::Closed::NotYet => NbkClosed::NotYet,
    }
}

fn kind(what: &engine::What) -> (NbkKind, Option<NbkClosed>) {
    match what {
        engine::What::Public { .. } => (NbkKind::Public, None),
        engine::What::Private { password, closed: why } => (NbkKind::Private { password: *password }, why.map(closed)),
        engine::What::Card => (NbkKind::Card, None),
        engine::What::End => (NbkKind::End, None),
        engine::What::CannotRead => (NbkKind::CannotRead, None),
    }
}

fn place(at: engine::Place) -> NbkPlace {
    match at {
        engine::Place::Waiting => NbkPlace::Waiting,
        engine::Place::InBlock { height, confirmations } => NbkPlace::InBlock { height, confirmations },
        engine::Place::Final { height } => NbkPlace::Final { height },
    }
}

fn sent(as_: store::SentAs) -> NbkSent {
    match as_ {
        store::SentAs::Public => NbkSent::Public,
        store::SentAs::ToContacts { password } => NbkSent::ToContacts { password },
        store::SentAs::Myself { password } => NbkSent::Myself { password },
        store::SentAs::Card => NbkSent::Card,
        store::SentAs::CardHash => NbkSent::CardHash,
        store::SentAs::Payment => NbkSent::Payment,
        store::SentAs::End => NbkSent::End,
    }
}

fn why_lost(why: store::WhyLost) -> NbkWhyLost {
    match why {
        store::WhyLost::CoinSpent { confirmations } => NbkWhyLost::CoinSpent { confirmations },
        store::WhyLost::CoinNeverMade { confirmations } => NbkWhyLost::CoinNeverMade { confirmations },
        store::WhyLost::BuiltOnLost => NbkWhyLost::BuiltOnLost,
        store::WhyLost::GivenUp => NbkWhyLost::GivenUp,
    }
}

/// What a row says of each sender of the engine. Only a proven one is named alone.
#[test]
fn a_name_stands_alone_only_for_a_proven_sender() {
    use engine::{By, NotSure, Sender};
    let person = |contact| NbkPerson { contact, name: "Ana".into() };
    let line = |s: Sender, why: Option<NotSure>, by_you: NbkByYou| text::from_line(&from(&s, person), why.map(not_sure), &by_you);
    let nothing = || NbkByYou::Nothing;
    let by_tag = Sender::Contact { contact: 1, by: By::Tag };
    assert_eq!(line(by_tag, None, nothing()), "From Ana");
    let by_chain = |names_another_card| Sender::Contact { contact: 1, by: By::Chain { names_another_card } };
    assert_eq!(line(by_chain(false), None, nothing()), "From Ana");
    assert_eq!(line(by_chain(false), Some(NotSure::Waiting), nothing()), "From Ana · not proven yet");
    assert!(text::from_detail(&from(&by_chain(true), person), None).contains("another contact card"));

    let why = [
        NotSure::Waiting, NotSure::NotChecked, NotSure::ServerContradictsItself, NotSure::ChainBroken, NotSure::ChainEnded,
        NotSure::SeveralContacts, NotSure::NotOnChain,
    ];
    for unproven in [
        || Sender::NotebookOf(1), || Sender::SaysItIsFrom(1), || Sender::Unknown, || Sender::NotOpen { notebook_of: Some(1) },
        || Sender::NotOpen { notebook_of: None },
    ] {
        for why in why.iter().copied().map(Some).chain([None]) {
            for by_you in [nothing(), NbkByYou::Verified, NbkByYou::Picked { person: person(1) }] {
                let said = line(unproven(), why, by_you);
                assert!(said != "From Ana" && said != "Ana", "{said}");
            }
        }
    }
    assert_eq!(line(Sender::SaysItIsFrom(1), None, NbkByYou::Verified), "From Ana · verified by you");
}

/// The rest of a row of the engine: nothing is lost on the way.
#[test]
fn the_other_facts_of_the_engine_have_one_each() {
    use engine::{Closed, Place, What};
    for (why, want) in [
        (Closed::Locked, "Unlock"), (Closed::PasswordNeeded, "password"), (Closed::NoPairKeyYet, "first note"),
        (Closed::Damaged, "damaged"), (Closed::NotForUs, "No contact card"), (Closed::NotYet, "Not opened yet"),
    ] {
        let (kind, closed) = kind(&What::Private { password: false, closed: Some(why) });
        let said = text::note_text(kind, closed, "THE TEXT");
        assert!(said.contains(want) && !said.contains("THE TEXT"), "{said}");
    }
    let (public, open) = kind(&What::Public { text: String::new(), trailer: None });
    assert_eq!(text::note_text(public, open, "THE TEXT"), "THE TEXT");
    assert_eq!(text::place_line(place(Place::Waiting)), "Pending");
    assert_eq!(text::place_line(place(Place::InBlock { height: 231_408, confirmations: None })), "Block 231,408");
    assert_eq!(text::sent_line(sent(store::SentAs::ToContacts { password: true })), "Private note");
    let never = store::WhyLost::GivenUp;
    assert!(text::lost_text(why_lost(never)).contains("may still arrive"));
}
