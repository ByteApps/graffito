//! The contract of the new notebooks (`view/nbk.rs`) before the engine is wired in: the flag, the
//! actions that do nothing yet, back, and that each fact of the engine has exactly one here.
//!
//! The functions below have no rest arm: a new variant in the engine stops this from compiling.
//! They are a sketch of what the wiring needs, not the wiring.

use super::boot::{boot_state, BootOptions};
use super::nbk_facts::is_whole;
use super::*;
use crate::copy::notebooks as text;
use crate::view::*;
use crate::{NbkAction, TestHost};
use app_core::notebook_cards::WhyRecord;
use app_core::notebook_state as engine;
use app_core::notebook_store as store;
use app_core::notes_core::note_format::parse::ParsedTx;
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
        AskForCard("a".into()), ReviewNote, Send("a".into()), Answer("a".into(), NbkAsk::PayAgain, NbkAnswer::PayAgain),
        SendAgain("a".into()), Faster("a".into()),
        OwnCard, SaveCardFile, RecordCard(NbkWhichCard::Next, NbkCardForm::Hash), CardName("a".into()), ReviewCard, CardSettings,
        SetSenderProof(false), AnswerCard(0, NbkCardAsk::TurnOffProof, Vec::new(), NbkCardAnswer::TurnOff), Contacts,
        AddContactCard(None), CardText("a".into()), CardFile, ContactName("a".into()), AddCard("a".into(), NbkAddAs::WordsMatch),
        OpenContact(1), SaveContactName(1), RemoveContact(1), CompareWords(1), WordsSaid(1, "a".into(), NbkWordsSaid::Match),
        AnswerContact(1, NbkContactAsk::Remove, NbkContactAnswer::Remove), WriteTo(1), OpenNote("a".into()),
        AboutSender("a".into(), true), LookAtSenderCard("a".into()), PickSender("a".into(), true), MarkVerified("a".into(), 1),
        MarkFrom("a".into(), 1), Unmark("a".into()), CloseNotebook, CloseToNotebook(1), CloseToAddress("a".into()), ReviewClose,
        ReceivedSats, MoveReceived, SendStep("a".into()), AllBitcoin, OpenWithPassword("a".into(), "b".into()), LookFurther, NotePasswordAgain("b".into()),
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

/// Without the flag none does anything. With it, and no wallet open, none does either.
#[test]
fn no_action_answers_without_the_flag_or_a_wallet() {
    let names: Vec<_> = crate::ids::action_variants().into_iter().filter(|(e, _)| e == "Nbk").flat_map(|(_, v)| v).collect();
    assert_eq!(every_action().len(), names.len(), "every_action is not every action: {names:?}");
    for on in [false, true] {
        let mut st = boot(on);
        st.settle_screens(); // the driver's step before the first publish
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
        // Shut: at a lock, when nobody hears it any more.
        store::StoreError::Busy | store::StoreError::Shut => NbkWhy::FilesBusy,
        store::StoreError::Backup(_) => NbkWhy::BackupNotOff,
        store::StoreError::Changed => NbkWhy::FileChanged,
        store::StoreError::Waits => NbkWhy::EarlierNotSure,
        store::StoreError::TellFirst | store::StoreError::LostNotAgreed => NbkWhy::LostNotTold,
        store::StoreError::NotShown(_) => NbkWhy::ServerProofWrong,
        store::StoreError::HighFeeNotAgreed | store::StoreError::Refused(_) => NbkWhy::ProgramError,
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

/// What a refused store stops. After `Waits` and `TellFirst` the engine sends nothing at all
/// (`Book::may_go`), whatever it was asked for; the rest here is about the cards.
fn card_store_stops(why: &store::StoreError) -> NbkStops {
    match why {
        store::StoreError::Waits | store::StoreError::TellFirst => NbkStops::Everything,
        store::StoreError::Disk(_)
        | store::StoreError::Busy
        | store::StoreError::Shut
        | store::StoreError::Backup(_)
        | store::StoreError::Changed
        | store::StoreError::NotShown(_)
        | store::StoreError::LostNotAgreed // of a send alone, never of the cards
        | store::StoreError::HighFeeNotAgreed
        | store::StoreError::Refused(_)
        | store::StoreError::Addresses(_) => NbkStops::PrivateNotes,
    }
}

/// `notebook_cards::record_first`: the own card is of no use to a contact.
fn record_first(why: WhyRecord) -> (NbkWhy, NbkStops) {
    let why = match why {
        WhyRecord::ChainIsNotOpen => NbkWhy::CardChainNotOpen,
        WhyRecord::WithoutProof => NbkWhy::CardWithoutProof,
        WhyRecord::CannotName => NbkWhy::CardNameNeeded,
    };
    (why, NbkStops::PrivateNotes)
}

fn cards(list: &engine::CardList) -> Option<(NbkWhy, NbkStops)> {
    let why = match list {
        engine::CardList::Known => return None,
        engine::CardList::MadeAgain => return Some((NbkWhy::CardsMadeAgain, NbkStops::Nothing)),
        engine::CardList::NotKnown(why) => match why {
            engine::CardsNotKnown::NoAnswer(why) => no_answer(*why),
            engine::CardsNotKnown::CannotName => NbkWhy::CardNameNeeded,
            engine::CardsNotKnown::LacksOne => NbkWhy::CardMissing,
            engine::CardsNotKnown::Store(why) => return Some((store_refused(why), card_store_stops(why))),
        },
    };
    Some((why, NbkStops::PrivateNotes))
}

/// The bitcoin of a notebook is not sure with a refused answer, a search that nobody saw end, or one whose
/// parts do not fit to each other or to what was sent from here.
#[test]
fn what_makes_a_notebook_not_whole() {
    use engine::{GoesOn, NoAnswer, WhyNew};
    let first = GoesOn::NewChain(WhyNew::First);
    let proof_is_wrong = store::StoreError::NotShown(store::NotShown(Vec::new()));
    for why in [WhyNew::First, WhyNew::Ended, WhyNew::Broken, WhyNew::PassedOn] {
        assert!(is_whole(None, &GoesOn::NewChain(why), false), "{why:?}");
    }
    assert!(!is_whole(Some(&proof_is_wrong), &first, false));
    for why in [NoAnswer::NotInScan, NoAnswer::TwoSpends, NoAnswer::NotSigned, NoAnswer::PlaceNotKnown, NoAnswer::ScanIncomplete] {
        assert!(!is_whole(None, &GoesOn::NoAnswer(why), false), "{why:?}");
    }
    assert!(!is_whole(None, &first, true));
}

/// `GoesOn`, `CardList`, a refused store and `WhyRecord`: each reason has its own fact, and each
/// fact comes from one. Only that a card cannot be named is said by two parts of the engine, and a
/// yes that is missing at the send has no fact of its own: the pages ask for it before.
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

    let record = [WhyRecord::ChainIsNotOpen, WhyRecord::WithoutProof, WhyRecord::CannotName].map(record_first);
    assert!(record.iter().all(|(_, stops)| *stops == NbkStops::PrivateNotes));
    assert_eq!(Some(record[2]), cards(&CardList::NotKnown(CardsNotKnown::CannotName)), "one question, twice asked for");
    shown.extend(record.iter().map(|(why, _)| format!("{why:?}")));
    shown.sort();
    shown.dedup();
    let source = include_str!("../view/nbk.rs");
    let body = source.split("pub enum NbkWhy {\n").nth(1).unwrap().split("\n}\n").next().unwrap();
    let mut listed: Vec<_> = body.lines().map(str::trim).filter(|l| !l.starts_with("//")).map(|l| l.trim_end_matches(',')).collect();
    listed.sort();
    assert_eq!(shown, listed, "a fact that no reason of the engine leads to");

    assert_eq!(goes_on(&GoesOn::NewChain(WhyNew::First)), None);
    assert_eq!(cards(&CardList::Known), None);
    // The same reason stops less when it is only about the cards.
    for why in none {
        assert_eq!(cards(&CardList::NotKnown(CardsNotKnown::NoAnswer(why))), Some((no_answer(why), NbkStops::PrivateNotes)));
    }
    for why in refused() {
        let fact = store_refused(&why);
        let nothing_goes = matches!(fact, NbkWhy::EarlierNotSure | NbkWhy::LostNotTold);
        let stops = if nothing_goes { NbkStops::Everything } else { NbkStops::PrivateNotes };
        assert_eq!(cards(&CardList::NotKnown(CardsNotKnown::Store(why))), Some((fact, stops)));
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

pub(super) fn closed(why: engine::Closed) -> NbkClosed {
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

/// Every sender that the engine can name, of the contact 1.
fn every_sender() -> Vec<engine::Sender> {
    use engine::{By, Sender};
    let by = |by| Sender::Contact { contact: 1, by };
    let all = vec![
        by(By::Tag), by(By::Chain { names_another_card: false }), by(By::Chain { names_another_card: true }), Sender::Myself,
        Sender::NotebookOf(1), Sender::SaysItIsFrom(1), Sender::Unknown, Sender::NotOpen { notebook_of: Some(1) },
        Sender::NotOpen { notebook_of: None },
    ];
    // A new sender stops here from compiling, and joins the list.
    for sender in &all {
        match sender {
            Sender::Contact { by: By::Tag | By::Chain { .. }, .. } | Sender::Myself | Sender::NotebookOf(_)
            | Sender::SaysItIsFrom(_) | Sender::Unknown | Sender::NotOpen { .. } => {}
        }
    }
    all
}

fn every_doubt() -> Vec<Option<engine::NotSure>> {
    use engine::NotSure::*;
    let all = [Waiting, NotChecked, ServerContradictsItself, ChainBroken, ChainEnded, SeveralContacts, NotOnChain];
    for why in all {
        match why {
            Waiting | NotChecked | ServerContradictsItself | ChainBroken | ChainEnded | SeveralContacts | NotOnChain => {}
        }
    }
    all.into_iter().map(Some).chain([None]).collect()
}

fn every_closed() -> [Option<NbkClosed>; 7] {
    use NbkClosed::*;
    [None, Some(Locked), Some(PasswordNeeded), Some(NoPairKeyYet), Some(Damaged), Some(NotForUs), Some(NotYet)]
}

/// What stands before a name that is not proven. Each says so by itself, without what follows.
const DOUBTS: [&str; 6] = ["Not proven yet: ", "Not checked yet: ", "Not proven: ", "Says it’s from ", "Verified by you: ", "Picked by you: "];

/// All combinations: only a proven sender begins like one, any other name comes after the doubt
/// (so a row that is cut off still has it), and there is a reason under it.
#[test]
fn a_name_that_is_not_proven_comes_after_the_doubt() {
    let person = |contact| NbkPerson { contact, name: if contact == 1 { "Ana" } else { "Ben" }.into() };
    let mut seen = std::collections::BTreeMap::<&str, u32>::new();
    for sender in every_sender() {
        for why in every_doubt() {
            for by_you in [NbkByYou::Nothing, NbkByYou::Verified, NbkByYou::Picked { person: person(2) }] {
                for closed in every_closed() {
                    let n = NbkNote::closed_from(from(&sender, person), why.map(not_sure), by_you.clone(), closed);
                    let case = format!("{sender:?} {why:?} {by_you:?} {closed:?}: {:?}, {:?}", n.from_line, n.from_detail);
                    let proven = matches!(sender, engine::Sender::Contact { .. }) && why.is_none();
                    // The row: only what the line above it does not say, and never instead of its doubt.
                    let other_card = matches!(sender, engine::Sender::Contact { by: engine::By::Chain { names_another_card: true }, .. });
                    let adds = matches!(why, Some(
                        engine::NotSure::ServerContradictsItself | engine::NotSure::ChainBroken | engine::NotSure::ChainEnded
                        | engine::NotSure::SeveralContacts
                    ));
                    assert_eq!(!n.row_detail.is_empty(), other_card || adds, "{case}: {:?}", n.row_detail);
                    assert!(n.from_detail.contains(&n.row_detail), "{case}: the page of the note says less");
                    assert_eq!(n.row_detail.contains("Ana") || n.row_detail.contains("Ben"), other_card, "{case}: a name");
                    assert_eq!(n.proven, proven, "{case}");
                    // "It is checked when it is open": only while it is closed, and can be opened.
                    let opens = !matches!(closed, None | Some(NbkClosed::Damaged | NbkClosed::NotForUs));
                    let later = matches!(sender, engine::Sender::NotOpen { notebook_of: Some(_) }) && why.is_none() && opens
                        && !matches!(by_you, NbkByYou::Picked { .. });
                    assert_eq!(n.from_line.starts_with("Not checked yet: "), later, "{case}");
                    assert_eq!(n.from_detail.contains("is checked when the note is open"), later, "{case}");
                    // And "open it" only where that can be done.
                    if matches!(sender, engine::Sender::NotOpen { .. }) && closed.is_some() {
                        let (title, said) = crate::copy::notebooks_cards::sender(&n, NbkCompared::NoContact);
                        assert_eq!(title, if opens { "Not open yet" } else { "Cannot be opened" }, "{case}");
                        assert_eq!(said.contains("cannot be read"), !opens, "{case}: {said}");
                        assert!(opens || !said.contains("Open the note") && !said.contains("when the note is open"), "{case}: {said}");
                        assert!(said.starts_with(&n.from_detail), "{case}: {said}");
                    }
                    assert_eq!(n.from_line.starts_with("From"), proven, "{case}");
                    if let Some(why) = why {
                        let reason = text::from_detail(&NbkFrom::Unknown, Some(not_sure(why)), &NbkByYou::Nothing, closed);
                        assert!(!reason.is_empty() && n.from_detail.ends_with(&reason), "{case}: the reason");
                    }
                    if proven {
                        assert_eq!(n.from_line, "From Ana", "{case}");
                        *seen.entry("proven").or_default() += 1;
                    } else if sender == engine::Sender::Myself {
                        assert_eq!(n.from_line, "You", "{case}");
                    } else if n.from_line != "Unknown sender" {
                        let doubt = DOUBTS.iter().find(|d| n.from_line.starts_with(**d)).unwrap_or_else(|| panic!("{case}"));
                        let name = n.from_line.strip_prefix(doubt).unwrap();
                        assert!(name.starts_with(if *doubt == "Picked by you: " { "Ben" } else { "Ana" }), "{case}");
                        assert!(!n.from_detail.is_empty(), "{case}: no reason");
                        *seen.entry(doubt).or_default() += 1;
                    } else {
                        assert!(!n.from_detail.contains("Ana") && !n.from_detail.contains("Ben"), "{case}");
                    }
                }
            }
        }
    }
    assert_eq!(seen.len(), DOUBTS.len() + 1, "{seen:?}");
}

/// "Your node" for the owner's own node, "the server" for any other: in every text, and in no name.
#[test]
fn every_text_names_the_server_by_whose_it_is() {
    use NbkWhy::*;
    let why_no_new = [
        NbkWhyNoNew::TwoUnused, NbkWhyNoNew::Locked, NbkWhyNoNew::StillSearching, NbkWhyNoNew::SearchStopped,
        NbkWhyNoNew::ServerUnreachable, NbkWhyNoNew::NodeCannot, NbkWhyNoNew::NewerApp, NbkWhyNoNew::DiskRefused,
    ];
    let mut page = NbkView::default();
    page.waits_for = [
        SentNotFound, TwoSpends, SignatureWrong, OrderNotKnown, ScanIncomplete, ChainEnded, ChainBroken, ChainPassedOn, CardsMadeAgain,
        CardNameNeeded, CardMissing, CardChainNotOpen, CardWithoutProof, DiskRefused, FilesBusy, BackupNotOff, FileChanged,
        EarlierNotSure, LostNotTold, ServerProofWrong, AddressesWrong, ProgramError,
    ]
    .map(|why| text::waits_for(why, NbkStops::Nothing))
    .into();
    let person = NbkPerson { contact: 1, name: "the server".into() };
    let notes = every_doubt().into_iter().map(|why| NbkNote::sent_by(NbkFrom::NotebookOf { person: person.clone() }, why.map(not_sure), NbkByYou::Nothing));
    page.set_notes(notes.collect());
    let says = |page: &NbkView, own_node| {
        let mut all: Vec<String> = why_no_new.map(|why| text::name_server(text::new_text(NbkNew::Refused { why }), own_node)).into();
        all.extend(page.waits_for.iter().flat_map(|w| [w.notice.title.clone(), w.notice.text.clone()]));
        // Without the name of the contact, which is no server.
        all.extend(page.notes.iter().flat_map(|n| [n.from_detail.replace("the server’s notebook", ""), n.row_detail.clone()]));
        for status in [
            NbkStatus::Searching { first: true, own_node }, NbkStatus::Searching { first: false, own_node },
            NbkStatus::SearchStopped { own_node }, NbkStatus::ServerUnreachable { own_node },
        ] {
            all.extend([text::status_notice(status), text::list_notice(status)].map(|n| n.title + " " + &n.text));
        }
        all.iter().filter(|t| t.to_lowercase().contains("the server")).count()
    };
    let of_a_server = says(&page, false);
    assert!(of_a_server > 12, "{of_a_server}");
    let before = page.clone();
    page.name_server(false);
    assert!(page == before);
    page.name_server(true);
    assert_eq!(says(&page, true), 0);
    let notes = page.notes.iter().zip(&before.notes);
    assert!(notes.clone().all(|(n, was)| n.from_line == was.from_line && n.from_detail.starts_with("Sent from the server’s notebook.")));
    assert_eq!(notes.filter(|(n, was)| n.row_detail != was.row_detail).count(), 2);
}

/// A question about something that waits says what it is, and is there only while it can be answered.
#[test]
fn giving_up_asks_about_what_it_is() {
    for (what, title) in [
        (NbkSent::Public, "Give up this note?"), (NbkSent::ToContacts { password: true }, "Give up this note?"),
        (NbkSent::Myself { password: false }, "Give up this note?"), (NbkSent::Card, "Give up this contact card?"),
        (NbkSent::CardHash, "Give up this contact card?"), (NbkSent::Payment, "Give up this payment?"),
        (NbkSent::End, "Give up closing this notebook?"),
    ] {
        assert_eq!(text::give_up_title(what), title);
    }
    let page = crate::fixture("nbk-notebook-waiting").unwrap().nbk;
    assert!(page.waiting.iter().all(|w| w.give_up_title.is_empty() == (w.give_up != NbkGiveUp::Offered)));
}

/// The names of those it went to, if all are known.
#[test]
fn a_missing_step_says_what_it_was_and_to_whom() {
    let to = |name: Option<&str>| NbkPaid {
        person: name.map(|name| NbkPerson { contact: 1, name: name.into() }), address: "a".into(), sats: 330, line: String::new(),
    };
    let private = NbkSent::ToContacts { password: false };
    for (what, paid, line) in [
        (private, vec![to(Some("Ana"))], "Private note to Ana"),
        (private, vec![to(Some("Ana")), to(Some("Ben"))], "Private note to Ana and Ben"),
        (private, vec![to(Some("Ana")), to(Some("Ben")), to(Some("Mia"))], "Private note to Ana, Ben and Mia"),
        (private, vec![to(Some("Ana")), to(None)], "Private note"),
        (NbkSent::Myself { password: false }, vec![], "Private note to yourself"),
        (NbkSent::Payment, vec![to(None)], "Payment"),
    ] {
        assert_eq!(text::missing_line(what, &paid), line);
        let step = NbkMissingStep { id: "a".into(), line: line.into(), paid };
        assert!(!format!("{step:?} {step:#?}").contains("Ana"));
    }
}

/// The rest that a sender is said with.
#[test]
fn the_warnings_about_a_sender_say_what_the_engine_found() {
    use engine::{By, NotSure, Sender};
    let person = |contact| NbkPerson { contact, name: "Ana".into() };
    let detail = |s: Sender, why: Option<NotSure>, by_you| NbkNote::sent_by(from(&s, person), why.map(not_sure), by_you).from_detail;
    let other_card = Sender::Contact { contact: 1, by: By::Chain { names_another_card: true } };
    assert!(detail(other_card, None, NbkByYou::Nothing).contains("another contact card"));
    assert_eq!(detail(Sender::NotebookOf(1), None, NbkByYou::Nothing), "Sent from Ana’s notebook. The sender cannot be checked.");
    let picked = NbkByYou::Picked { person: person(2) };
    assert_eq!(detail(Sender::Unknown, None, picked), "You picked this name. The sender cannot be checked.");
    // Only a holder of the phrase can have done these, so it says what else that can mean.
    for why in [NbkWhy::ChainBroken, NbkWhy::ChainPassedOn, NbkWhy::CardWithoutProof] {
        let said = text::waits_for(why, NbkStops::Nothing).notice.text;
        assert!(said.contains("If ") && said.contains("somebody else may have your"), "{why:?}: {said}");
    }
}

/// Whom an own transaction pays: each output but the data and what comes back to the owner.
fn paid(
    tx: &ParsedTx,
    network: bitcoin::Network,
    is_own: impl Fn(&[u8]) -> bool,
    contact: impl Fn(&[u8]) -> Option<NbkPerson>,
) -> Vec<NbkPaid> {
    let others = tx.outputs().iter().filter(|o| !o.script_pubkey.starts_with(&[0x6a]) && !is_own(&o.script_pubkey));
    others
        .map(|o| {
            let script = bitcoin::Script::from_bytes(&o.script_pubkey);
            let address = bitcoin::Address::from_script(script, network).map(|a| a.to_string()).unwrap_or_default();
            let person = contact(&o.script_pubkey);
            NbkPaid { line: text::paid_line(person.as_ref(), &address, o.value), person, address, sats: o.value }
        })
        .collect()
}

/// The engine has whom a waiting or a lost transaction pays: in the transaction that it keeps.
#[test]
fn whom_a_waiting_or_lost_transaction_pays_is_in_the_journal() {
    use bitcoin::{Amount, ScriptBuf, TxOut};
    // This compiles: both carry the transaction.
    let _of_waiting = |e: &store::Entry| paid(e.transaction(), bitcoin::Network::Regtest, |_| false, |_| None);
    let _of_lost = |l: &store::Lost| paid(l.entry.transaction(), bitcoin::Network::Regtest, |_| false, |_| None);

    let script = |n: u8| ScriptBuf::from_bytes([&[0, 20][..], &[n; 20]].concat());
    let out = |sats, script_pubkey| TxOut { value: Amount::from_sat(sats), script_pubkey };
    let tx = bitcoin::Transaction {
        version: bitcoin::transaction::Version::TWO,
        lock_time: bitcoin::absolute::LockTime::ZERO,
        input: vec![bitcoin::TxIn::default()],
        output: vec![out(0, ScriptBuf::from_bytes(vec![0x6a, 1, 7])), out(1_000, script(1)), out(330, script(2)), out(9_000, script(3))],
    };
    let tx = ParsedTx::parse(&bitcoin::consensus::serialize(&tx)).unwrap();
    let ana = |s: &[u8]| (s == script(1).as_bytes()).then(|| NbkPerson { contact: 1, name: "Ana".into() });
    let found = paid(&tx, bitcoin::Network::Regtest, |s| s == script(3).as_bytes(), ana);
    let lines: Vec<_> = found.iter().map(|p| p.line.as_str()).collect();
    let nobody = bitcoin::Address::from_script(&script(2), bitcoin::Network::Regtest).unwrap().to_string();
    assert_eq!(lines, ["1,000 sats to Ana".to_string(), format!("330 sats to {nobody}")]);
    assert_eq!(found.iter().map(|p| p.sats).collect::<Vec<_>>(), [1_000, 330]);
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
