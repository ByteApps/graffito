//! The contract of writing, reviewing and sending (`view/nbk_write.rs`) before the engine is wired
//! in: each fact of the engine has one here, back works, and nothing typed is printed.
//!
//! As in `nbk_contract_tests.rs`, the functions below have no rest arm: a new variant in the engine
//! stops this from compiling. They are a sketch of what the wiring needs, not the wiring.

use super::nbk_contract_tests::{boot, every_action, no_answer, store_refused};
use super::*;
use crate::copy::notebooks_write as text;
use crate::view::*;
use crate::NbkAction;
use app_core::notebook_confirm as confirm;
use app_core::notebook_pay as pay;
use app_core::notebook_send as send;
use app_core::notebook_state as engine;
use app_core::notebook_store as store;
use app_core::notes_core::note_format::self_note::SealError;
use app_core::notes_core::note_format::{BuildError, WriteError};
use app_core::notes_core::pq::PwCost;

pub(super) fn n(i: usize) -> u32 {
    u32::try_from(i).unwrap()
}

fn cannot_send(why: confirm::CannotSend) -> NbkCannotSend {
    match why {
        confirm::CannotSend::NotANote => NbkCannotSend::NotANote,
        confirm::CannotSend::CannotRead(_) => NbkCannotSend::CannotRead,
        confirm::CannotSend::BadCard => NbkCannotSend::BadCard,
    }
}

fn problem(what: confirm::Problem) -> NbkProblem {
    use confirm::Problem as P;
    match what {
        P::NotWhatWasBuilt => NbkProblem::NotWhatWasBuilt,
        P::PublicNotPrivate => NbkProblem::PublicNotPrivate,
        P::OtherKind => NbkProblem::OtherKind,
        P::PaymentRecord => NbkProblem::PaymentRecord,
        P::CannotSend(why) => NbkProblem::CannotSend { why: cannot_send(why) },
        P::Password => NbkProblem::Password,
        P::Text => NbkProblem::Text,
        P::CardRecord => NbkProblem::CardRecord,
        P::DataOutput(i) => NbkProblem::DataOutput { output: n(i) },
        P::RecipientMissing(i) => NbkProblem::RecipientMissing { recipient: n(i) },
        P::NotMeant(i) => NbkProblem::NotMeant { output: n(i) },
        P::RecipientOrder => NbkProblem::RecipientOrder,
        P::RecipientAmount(i) => NbkProblem::RecipientAmount { recipient: n(i) },
        P::UnknownAddress(i) => NbkProblem::UnknownAddress { output: n(i) },
        P::Change(i) => NbkProblem::Change { output: n(i) },
        P::CoinTwice(i) => NbkProblem::CoinTwice { input: n(i) },
        P::NotOurCoin(i) => NbkProblem::NotOurCoin { input: n(i) },
        P::AmountUnknown(i) => NbkProblem::AmountUnknown { input: n(i) },
        P::Amount(i) => NbkProblem::Amount { input: n(i) },
        P::Signature(i) => NbkProblem::Signature { input: n(i) },
        P::NewestCoin => NbkProblem::NewestCoin,
        P::Amounts => NbkProblem::Amounts,
    }
}

fn not_written(why: &WriteError) -> NbkRefused {
    match why {
        WriteError::Empty => NbkRefused::TextEmpty,
        WriteError::ControlCharacter => NbkRefused::TextNotAllowed,
        WriteError::PayloadTooLarge | WriteError::TooLong => NbkRefused::TextTooLong,
        WriteError::NotARecord => NbkRefused::ProgramError,
    }
}

fn not_sealed(why: &SealError) -> NbkRefused {
    match why {
        SealError::Text(why) => not_written(why),
        SealError::EmptyPassword => NbkRefused::PasswordEmpty,
        SealError::NoRandomBytes => NbkRefused::NoRandomNumbers,
        SealError::OutOfMemory => NbkRefused::NotEnoughMemory,
        SealError::Recipients => NbkRefused::Recipients,
        SealError::OtherNetwork => NbkRefused::OtherNetwork,
        SealError::SenderProof | SealError::Check => NbkRefused::ProgramError,
    }
}

fn not_built(why: &BuildError) -> NbkRefused {
    match why {
        BuildError::MissingTransaction(_)
        | BuildError::NotThatTransaction
        | BuildError::NoAnswer
        | BuildError::AskNext { .. } => NbkRefused::ServerMissing,
        BuildError::SeveralSpends => NbkRefused::NotebookWaits { why: NbkWhy::TwoSpends },
        BuildError::JoinFirst => NbkRefused::JoinFirst,
        BuildError::NotInABlock(_) => NbkRefused::WaitForABlock,
        BuildError::Recipient => NbkRefused::Recipients,
        BuildError::Amounts => NbkRefused::AmountsTooHigh,
        BuildError::NotEnoughMoney => NbkRefused::NotEnoughBitcoin,
        BuildError::TooLarge => NbkRefused::TooLarge,
        BuildError::NotReplaceable => NbkRefused::NotReplaceable,
        BuildError::Text(why) => not_written(why),
        BuildError::Seal(why) => not_sealed(why),
        // The engine chooses the coins and the change, so none of these comes from the owner.
        BuildError::NotAnOwnChain
        | BuildError::ChainIsOpen(_)
        | BuildError::NewestCoin(_)
        | BuildError::NotAStep
        | BuildError::UnknownCoin
        | BuildError::SameCoinTwice
        | BuildError::ChangeScript
        | BuildError::CardHashWithoutCard
        | BuildError::Differs(_) => NbkRefused::ProgramError,
    }
}

pub(super) fn own_cards(why: &engine::CardsNotKnown) -> NbkWhy {
    match why {
        engine::CardsNotKnown::NoAnswer(why) => no_answer(*why),
        engine::CardsNotKnown::CannotName => NbkWhy::CardNameNeeded,
        engine::CardsNotKnown::LacksOne => NbkWhy::CardMissing,
        engine::CardsNotKnown::Store(why) => store_refused(why),
    }
}

pub(super) fn refused(why: &send::Refusal) -> NbkRefused {
    use send::Refusal as R;
    match why {
        R::NoAnswer(why) => NbkRefused::NotebookWaits { why: no_answer(*why) },
        R::LookAgain => NbkRefused::LookAgain,
        R::OtherNotebook => NbkRefused::ProgramError,
        R::NoContactCard(i) => NbkRefused::NoContactCard { recipient: n(*i) },
        R::OwnCard(why) => NbkRefused::OwnCardsWait { why: own_cards(why) },
        R::RecordCardFirst => NbkRefused::RecordCardFirst,
        R::TooLittle { recipient, least } => NbkRefused::TooLittle { recipient: n(*recipient), least: *least },
        R::PayToNotebookFirst(_) => NbkRefused::PayToNotebookFirst,
        R::EmptyMailboxFirst => NbkRefused::EmptyMailboxFirst,
        R::AddMoneyFirst => NbkRefused::BitcoinNotReady,
        R::NoCoin => NbkRefused::NoBitcoin,
        R::NoMoreCards => NbkRefused::NoMoreCards,
        R::SearchFirst => NbkRefused::SearchFirst,
        R::JoinFirst => NbkRefused::JoinFirst,
        R::WaitForABlock(_) => NbkRefused::WaitForABlock,
        R::NotTheNewest => NbkRefused::NotTheNewest,
        R::InABlock => NbkRefused::InABlock,
        R::NotFromHere => NbkRefused::NotFromHere,
        R::FeeTooLow { least } => NbkRefused::FeeTooLow { least: *least },
        R::TooFarBack => NbkRefused::TooFarBack,
        R::Build(why) => not_built(why),
        R::Store(why) => NbkRefused::NotebookWaits { why: store_refused(why) },
        R::NotSigned => NbkRefused::NotSigned,
        R::NotWhatWasMeant(all) => NbkRefused::NotWhatWasMeant { problems: all.iter().map(|p| problem(*p)).collect() },
    }
}

fn behind(record: &Option<confirm::Behind>) -> NbkBehind {
    match record {
        None => NbkBehind::Nothing,
        Some(confirm::Behind::CardHash(hash)) => NbkBehind::CardHash { known: hash.card.is_some() },
        Some(confirm::Behind::CardPointer(id)) => NbkBehind::CardPointer { id: shown_id(id) },
    }
}

/// As explorers show it.
pub(super) fn shown_id(id: &[u8; 32]) -> String {
    id.iter().rev().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn what(is: &confirm::What) -> NbkWhat {
    use confirm::What as W;
    match is {
        W::Public { text: _, behind: record } => NbkWhat::Public { behind: behind(record) },
        W::ToContacts { recipients, password, with_earlier_key } => NbkWhat::ToContacts {
            recipients: n(*recipients),
            password: *password,
            with_earlier_key: *with_earlier_key,
        },
        W::Myself { password } => NbkWhat::Myself { password: *password },
        W::Card(card) => NbkWhat::Card { number: card.number(), name: card.name().into(), sender_proof: card.has_promise() },
        W::CardHash(hash) => NbkWhat::CardHash { known: hash.card.is_some() },
        W::Payment { keeps_chain } => NbkWhat::Payment { keeps_chain: *keeps_chain },
        W::End => NbkWhat::End,
        W::CannotSend(why) => NbkWhat::CannotSend { why: cannot_send(*why) },
    }
}

fn role(of: &confirm::Role) -> NbkOutputRole {
    match of {
        confirm::Role::Data { bytes } => NbkOutputRole::Data { bytes: bytes.map(n) },
        confirm::Role::Recipient { name } => NbkOutputRole::Recipient { name: name.clone() },
        confirm::Role::Change => NbkOutputRole::Change,
        confirm::Role::Own { notebook, place: _ } => NbkOutputRole::Own { notebook: *notebook },
        confirm::Role::Unknown => NbkOutputRole::Unknown,
    }
}

fn lock_time(at: confirm::LockTime) -> NbkLockTime {
    match at {
        confirm::LockTime::None => NbkLockTime::Nothing,
        confirm::LockTime::Height(height) => NbkLockTime::Height { height },
        confirm::LockTime::Time(time) => NbkLockTime::Time { time },
    }
}

fn warning(why: confirm::Warning) -> NbkWarn {
    match why {
        confirm::Warning::HighFee => NbkWarn::HighFee,
        confirm::Warning::LockedUntilHeight(height) => NbkWarn::LockedUntilHeight { height },
        confirm::Warning::LockedUntilTime(time) => NbkWarn::LockedUntilTime { time },
    }
}

fn waits(on: send::InputWaits) -> NbkWarn {
    match on {
        send::InputWaits::OnOwn => NbkWarn::InputWaitsOnOwn,
        send::InputWaits::OnOthers => NbkWarn::InputWaitsOnOthers,
    }
}

/// The first chain of a notebook is nothing to warn about.
fn starts_chain(why: engine::WhyNew) -> Option<NbkWarn> {
    match why {
        engine::WhyNew::First => None,
        engine::WhyNew::Ended => Some(NbkWarn::ChainEnded),
        engine::WhyNew::Broken => Some(NbkWarn::ChainBroken),
        engine::WhyNew::PassedOn => Some(NbkWarn::ChainPassedOn),
    }
}

pub(super) fn after(what: pay::After) -> NbkAfter {
    match what {
        pay::After::ChainGoesOn => NbkAfter::ChainGoesOn,
        pay::After::ChainAsBefore => NbkAfter::ChainAsBefore,
        pay::After::ChainStops => NbkAfter::ChainStops,
        pay::After::AskAgain => NbkAfter::AskAgain,
        pay::After::ThenCard { more } => NbkAfter::ThenCard { more: n(more) },
        pay::After::ThenEnd { more } => NbkAfter::ThenEnd { more: n(more) },
        pay::After::Ended => NbkAfter::Ended,
    }
}

pub(super) fn why_stays(why: pay::WhyStays) -> NbkWhyStays {
    match why {
        pay::WhyStays::TooSmall => NbkWhyStays::TooSmall,
        pay::WhyStays::NotInABlock => NbkWhyStays::NotInABlock,
        pay::WhyStays::TooMany => NbkWhyStays::TooMany,
        pay::WhyStays::BeingSpent => NbkWhyStays::BeingSpent,
        pay::WhyStays::LaterCard => NbkWhyStays::LaterCard,
        pay::WhyStays::OnlyAtTheEnd => NbkWhyStays::OnlyAtTheEnd,
    }
}

/// The other way round: a strength that the page offers and the engine does not have, or the
/// other way, stops this from compiling.
fn cost(chosen: NbkPasswordCost) -> PwCost {
    match chosen {
        NbkPasswordCost::Standard => PwCost::Standard,
        NbkPasswordCost::Strong => PwCost::Strong,
        NbkPasswordCost::Maximum => PwCost::Maximum,
    }
}

fn cost_back(of: PwCost) -> NbkPasswordCost {
    match of {
        PwCost::Standard => NbkPasswordCost::Standard,
        PwCost::Strong => NbkPasswordCost::Strong,
        PwCost::Maximum => NbkPasswordCost::Maximum,
    }
}

/// What the page offers for each kind of note that the engine writes.
fn readers(note: &send::NewNote<'_>) -> NbkReaders {
    match note {
        send::NewNote::Public { text: _, to: _ } => NbkReaders::Everyone,
        send::NewNote::Private { text: _, to: _, password: _, introduce: _ } => NbkReaders::Contacts,
        send::NewNote::Myself { text: _, password: _ } => NbkReaders::Myself,
    }
}

fn every_problem() -> Vec<confirm::Problem> {
    use confirm::Problem::*;
    vec![
        NotWhatWasBuilt, PublicNotPrivate, OtherKind, PaymentRecord, CannotSend(confirm::CannotSend::NotANote), Password,
        Text, CardRecord, DataOutput(1), RecipientMissing(1), NotMeant(1), RecipientOrder, RecipientAmount(1),
        UnknownAddress(1), Change(1), CoinTwice(1), NotOurCoin(1), AmountUnknown(1), Amount(1), Signature(1), NewestCoin,
        Amounts,
    ]
}

/// The limit of the texts is that of the engine, and so is the strength chosen first.
#[test]
fn the_numbers_are_those_of_the_engine() {
    assert_eq!(text::HIGH_FEE_PER_KVB, confirm::HIGH_FEE_PER_KVB);
    assert!(text::warning(NbkWarn::HighFee, "").text.contains(&text::rate(confirm::HIGH_FEE_PER_KVB)));
    assert!(cost(NbkPasswordCost::default()) == PwCost::DEFAULT);
    for of in [PwCost::Standard, PwCost::Strong, PwCost::Maximum] {
        assert!(cost(cost_back(of)) == of);
    }
}

/// The total is what the engine says leaves, also where that is more than the fee and the
/// recipients.
#[test]
fn the_total_is_not_added_up_from_its_parts() {
    let of = |leaving| text::costs(Some(600), Some(2_000), &[], Some(294), leaving, Some(10_000));
    assert_eq!((of(Some(1_000)).total, of(Some(1_000)).stays), (Some(1_000), Some(9_000)));
    assert_eq!((of(None).total, of(None).stays), (None, None));
}

/// No two problems of the engine look the same here, and each says that nothing was sent.
#[test]
fn each_problem_of_the_engine_has_one_fact() {
    let mut facts: Vec<_> = every_problem().into_iter().map(|p| format!("{:?}", problem(p))).collect();
    facts.sort();
    facts.dedup();
    assert_eq!(facts.len(), 22);
    let refusal = send::Refusal::NotWhatWasMeant(every_problem());
    let notice = text::refused(&refused(&refusal), "");
    assert_eq!((notice.title.as_str(), notice.way_out), ("Nothing was sent", NbkWayOut::Nothing));
    assert!(matches!(refused(&refusal), NbkRefused::NotWhatWasMeant { problems } if problems.len() == 22));
}

/// Every refusal has a text, and none of the engine's own words ("money") gets to the screen.
#[test]
fn each_refusal_of_the_engine_has_a_text() {
    use send::Refusal as R;
    let kind = std::io::ErrorKind::Other;
    let mut all = vec![
        R::NoAnswer(engine::NoAnswer::NotInScan), R::LookAgain, R::OtherNotebook, R::NoContactCard(0),
        R::OwnCard(engine::CardsNotKnown::CannotName), R::OwnCard(engine::CardsNotKnown::LacksOne),
        R::OwnCard(engine::CardsNotKnown::NoAnswer(engine::NoAnswer::TwoSpends)),
        R::OwnCard(engine::CardsNotKnown::Store(store::StoreError::Busy)), R::RecordCardFirst,
        R::TooLittle { recipient: 0, least: 294 }, R::EmptyMailboxFirst, R::AddMoneyFirst, R::NoCoin, R::NoMoreCards,
        R::SearchFirst, R::JoinFirst, R::NotTheNewest, R::InABlock, R::NotFromHere, R::FeeTooLow { least: 3_000 },
        R::TooFarBack, R::Store(store::StoreError::Disk(kind)), R::Store(store::StoreError::Waits),
        R::Store(store::StoreError::TellFirst), R::NotSigned, R::NotWhatWasMeant(Vec::new()),
    ];
    let built = [
        BuildError::MissingTransaction([1; 32]), BuildError::NotThatTransaction, BuildError::NoAnswer, BuildError::SeveralSpends,
        BuildError::NotAnOwnChain, BuildError::JoinFirst, BuildError::NotAStep, BuildError::UnknownCoin,
        BuildError::SameCoinTwice, BuildError::Recipient, BuildError::ChangeScript, BuildError::Amounts,
        BuildError::NotEnoughMoney, BuildError::TooLarge, BuildError::NotReplaceable, BuildError::CardHashWithoutCard,
        BuildError::Differs("a test"),
    ];
    let words = [WriteError::Empty, WriteError::ControlCharacter, WriteError::PayloadTooLarge, WriteError::TooLong, WriteError::NotARecord];
    let sealed = [
        SealError::EmptyPassword, SealError::NoRandomBytes, SealError::OutOfMemory, SealError::Recipients,
        SealError::OtherNetwork, SealError::SenderProof, SealError::Check,
    ];
    all.extend(built.map(R::Build));
    all.extend(words.map(|w| R::Build(BuildError::Text(w))));
    all.extend(sealed.map(|s| R::Build(BuildError::Seal(s))));
    for why in &all {
        let notice = text::refused(&refused(why), "Ana");
        assert!(!notice.text.is_empty(), "{why:?}");
        assert_eq!(notice.button.is_empty(), notice.way_out == NbkWayOut::Nothing, "{why:?}");
        assert!(!format!("{notice:?}").to_lowercase().contains("money"), "{why:?}");
    }
    let one = |why: &send::Refusal| text::refused(&refused(why), "Ana").text;
    assert!(one(&R::TooLittle { recipient: 0, least: 294 }).contains("294 sats to Ana"));
    assert!(one(&R::FeeTooLow { least: 3_001 }).contains("3.1 sat/vB"), "a least rate is rounded up");
    // The same trouble with the own cards stops private notes only.
    assert_eq!(refused(&R::OwnCard(engine::CardsNotKnown::LacksOne)), NbkRefused::OwnCardsWait { why: NbkWhy::CardMissing });
}

/// Each kind of transaction: who can read it, whether the page is hidden, and the button.
#[test]
fn what_the_bytes_say_decides_the_words_and_the_button() {
    use confirm::What as W;
    let line = |is: &W, to: &[&str]| text::what_line(&what(is), &to.iter().map(|t| t.to_string()).collect::<Vec<_>>());
    let contacts = |password| W::ToContacts { recipients: 2, password, with_earlier_key: false };
    assert_eq!(line(&contacts(false), &["Ana", "Ben"]), "Private note to Ana and Ben. Only you, Ana and Ben can read it.");
    assert!(line(&contacts(true), &["Ana", "Ben"]).ends_with("They need the password too."));
    // A key that is used again is said, and what the password still does.
    let again = |password| line(&W::ToContacts { recipients: 1, password, with_earlier_key: true }, &["Ana"]);
    assert!(again(false).starts_with("Private note to Ana. ") && again(false).ends_with("can read this one too."));
    assert!(again(true).contains("They need the password too. It uses the key") && again(true).ends_with("needs only the password to read this one."));
    for private in [contacts(false), contacts(true), W::Myself { password: false }, W::Myself { password: true }] {
        assert_eq!(text::send_button(&what(&private)), "Send private note");
        assert!(what(&private).hides_page());
    }
    // These are sent from other pages, or not at all.
    for other in [W::Payment { keeps_chain: true }, W::End, W::CannotSend(confirm::CannotSend::NotANote), W::CannotSend(confirm::CannotSend::BadCard)] {
        assert_eq!(text::send_button(&what(&other)), "");
        assert!(what(&other).hides_page());
    }
    // Nobody can make a `PublicText` out of the engine, so the public one is named here.
    let public = |behind| NbkWhat::Public { behind };
    assert_eq!(text::send_button(&public(NbkBehind::Nothing)), "Publish public note");
    assert!(!public(NbkBehind::Nothing).hides_page());
    let pointer = behind(&Some(confirm::Behind::CardPointer(std::array::from_fn(|i| i as u8))));
    assert!(matches!(&pointer, NbkBehind::CardPointer { id } if id.starts_with("1f1e") && id.ends_with("0100")));
    assert!(text::what_detail(&public(pointer)).contains("contact card"));
    assert_eq!(behind(&None), NbkBehind::Nothing);
}

/// The rest of `Facts` and of `Prepared`: nothing is lost on the way, and every warning says so in
/// its title.
#[test]
fn the_other_facts_of_the_engine_have_one_each() {
    use confirm::{LockTime, Role, Warning};
    let mut warnings = vec![
        warning(Warning::HighFee), warning(Warning::LockedUntilHeight(9)), warning(Warning::LockedUntilTime(9)),
        waits(send::InputWaits::OnOwn), waits(send::InputWaits::OnOthers),
    ];
    let new = [engine::WhyNew::First, engine::WhyNew::Ended, engine::WhyNew::Broken, engine::WhyNew::PassedOn];
    warnings.extend(new.into_iter().filter_map(starts_chain));
    assert_eq!(warnings.len(), 8, "only the first chain is no warning");
    for (i, why) in warnings.iter().enumerate() {
        let said = text::warning(*why, "Ana");
        assert!(!said.title.is_empty() && !said.text.is_empty(), "{why:?}");
        assert!(!warnings[..i].contains(why), "{why:?} twice");
    }
    assert!(text::warning(NbkWarn::LockedUntilHeight { height: 9 }, "").text.contains("block 10"));

    let roles = [
        Role::Data { bytes: Some(80) }, Role::Data { bytes: None }, Role::Recipient { name: Some("Ana".into()) },
        Role::Recipient { name: None }, Role::Change, Role::Unknown,
    ];
    let mut lines: Vec<_> = roles.iter().map(|r| text::output_line(&role(r), 294)).collect();
    lines.dedup();
    assert_eq!(lines.len(), 6);
    assert_eq!(text::output_line(&NbkOutputRole::Own { notebook: 1 }, 294), "294 sats to another address of yours");

    assert_eq!(lock_time(LockTime::None), NbkLockTime::Nothing);
    assert_eq!(lock_time(LockTime::Height(9)), NbkLockTime::Height { height: 9 });
    assert_eq!(lock_time(LockTime::Time(9)), NbkLockTime::Time { time: 9 });

    use pay::{After, WhyStays};
    let next = [After::ChainGoesOn, After::ChainAsBefore, After::ChainStops, After::AskAgain, After::ThenCard { more: 1 }, After::ThenEnd { more: 2 }, After::Ended];
    let said: Vec<_> = next.into_iter().map(|a| text::after_text(after(a))).collect();
    assert_eq!(said.iter().filter(|t| t.is_empty()).count(), 2, "{said:?}");
    let stay = [WhyStays::TooSmall, WhyStays::NotInABlock, WhyStays::TooMany, WhyStays::BeingSpent, WhyStays::LaterCard, WhyStays::OnlyAtTheEnd];
    let mut said: Vec<_> = stay.into_iter().map(|w| text::why_stays(why_stays(w))).collect();
    said.sort();
    said.dedup();
    assert_eq!(said.len(), 6);
}

/// A note to contacts, to oneself and to everybody, as the engine takes them.
#[test]
fn each_kind_of_note_has_its_button() {
    let to: [send::To<'_>; 0] = [];
    let private = send::NewNote::Private { text: "a", to: &to, password: None, introduce: true };
    for (note, button) in [
        (send::NewNote::Public { text: "a", to: &[] }, "Review public note"),
        (private, "Review private note"),
        (send::NewNote::Myself { text: "a", password: Some(("b", cost(NbkPasswordCost::Strong))) }, "Review private note"),
    ] {
        let page = readers(&note);
        assert_eq!(text::review_button(page), button);
        assert_eq!(page.hides_page(), button == "Review private note");
    }
}

/// The real back from each page, and from a review to the page it was opened from.
#[test]
fn back_leaves_each_page_to_where_it_came_from() {
    let stop = std::sync::atomic::AtomicBool::new(false);
    for (name, way) in [
        ("nbk-write", &[Route::NbkNotebook, Route::NbkList][..]),
        ("nbk-review", &[Route::NbkWrite, Route::NbkNotebook]),
        ("nbk-review-higher-fee", &[Route::NbkFaster, Route::NbkNotebook]),
        ("nbk-review-send-again", &[Route::NbkNotebook, Route::NbkList]),
        ("nbk-sent", &[Route::NbkNotebook, Route::NbkList]),
        ("nbk-faster", &[Route::NbkNotebook, Route::NbkList]),
    ] {
        let mut st = boot(true);
        st.view = crate::fixture(name).unwrap();
        for to in way {
            assert!(st.nav_back(&stop, &mut |_| {}), "{name}");
            assert_eq!(st.view.ui.screen, *to, "{name}");
        }
    }
}

/// "Send again" and then no: the earlier entry is as it was, the notebook waits for it, and only
/// that one can be sent. With the real answer and the real back; whoever wires `Answer` keeps this.
#[test]
fn leaving_a_send_again_review_leaves_the_earlier_entry_not_sure() {
    let mut st = boot(true);
    st.view = crate::fixture("nbk-review-send-again").unwrap();
    let NbkReviewOf::SendAgain { id: earlier } = st.view.nbk_review.of.clone() else { panic!("not a send-again") };
    let review = st.view.nbk_review.id.clone();
    assert_ne!(review, earlier, "the new bytes are others than the stored ones");
    let before = st.view.nbk.clone();
    st.dispatch_nbk(NbkAction::Answer(review, NbkAsk::FirstPublicNote, NbkAnswer::NotNow));
    assert!(st.view.ui.screen == Route::NbkNotebook || st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}));
    let v = &st.view;
    assert!(v.ui.screen == Route::NbkNotebook && v.nbk == before);
    let [one] = &v.nbk.waiting[..] else { panic!("one entry waits") };
    assert!(one.id == earlier && !one.sent && one.offer == NbkOffer::SendAgain);
    assert!(v.nbk.waits_for.iter().any(|w| w.why == NbkWhy::EarlierNotSure && w.stops == NbkStops::Everything));
}

/// Text, password and a pasted address (which can be anything that was in the clipboard) are in the
/// actions, and `Debug` of an action, as a log would print it, has none of them.
#[test]
fn no_action_prints_the_text_or_the_password() {
    let typed = [
        NbkAction::NoteText("PRIVATE WORDS".into()),
        NbkAction::NotePassword("PRIVATE WORDS".into()),
        NbkAction::AddAddress("PRIVATE WORDS".into()),
    ];
    for action in typed {
        assert!(every_action().iter().any(|a| std::mem::discriminant(a) == std::mem::discriminant(&action)));
        for said in [format!("{action:?}"), format!("{:?}", crate::Action::Nbk(action.clone())), format!("{action:#?}")] {
            assert!(!said.contains("PRIVATE") && said.contains("redacted"), "{said}");
        }
    }
}
