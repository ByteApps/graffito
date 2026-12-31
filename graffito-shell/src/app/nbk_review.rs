//! From the engine to the review page of a new notebook: every fact of the signed bytes, and why
//! there are none, in the words of `view/nbk_write.rs`. Runs on a worker (`nbk_send.rs`).
//!
//! No function here has a rest arm: something new in the engine stops this from compiling.

use app_core::notebook_confirm as confirm;
use app_core::notebook_pay as pay;
use app_core::notebook_send as send;
use app_core::notebook_state as engine;
use app_core::notes_core::note_format::parse::split_outpoint;
use app_core::notes_core::note_format::self_note::SealError;
use app_core::notes_core::note_format::{BuildError, WriteError};
use app_core::notes_core::pq::PwCost;

use super::nbk_facts::{no_answer, store_refused};
use crate::copy::notebooks_write as text;
use crate::secret::Secret;
use crate::view::*;

pub(super) fn n(i: usize) -> u32 {
    u32::try_from(i).unwrap_or(u32::MAX)
}

pub(super) fn cannot_send(why: confirm::CannotSend) -> NbkCannotSend {
    match why {
        confirm::CannotSend::NotANote => NbkCannotSend::NotANote,
        confirm::CannotSend::CannotRead(_) => NbkCannotSend::CannotRead,
        confirm::CannotSend::BadCard => NbkCannotSend::BadCard,
    }
}

pub(super) fn problem(what: confirm::Problem) -> NbkProblem {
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

pub(super) fn not_written(why: &WriteError) -> NbkRefused {
    match why {
        WriteError::Empty => NbkRefused::TextEmpty,
        WriteError::ControlCharacter => NbkRefused::TextNotAllowed,
        WriteError::PayloadTooLarge | WriteError::TooLong => NbkRefused::TextTooLong,
        WriteError::NotARecord => NbkRefused::ProgramError,
    }
}

pub(super) fn not_sealed(why: &SealError) -> NbkRefused {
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

pub(super) fn not_built(why: &BuildError) -> NbkRefused {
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

pub(super) fn behind(record: &Option<confirm::Behind>) -> NbkBehind {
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

pub(super) fn role(of: &confirm::Role) -> NbkOutputRole {
    match of {
        confirm::Role::Data { bytes } => NbkOutputRole::Data { bytes: bytes.map(n) },
        confirm::Role::Recipient { name } => NbkOutputRole::Recipient { name: name.clone() },
        confirm::Role::Change => NbkOutputRole::Change,
        confirm::Role::Own { notebook, place: _ } => NbkOutputRole::Own { notebook: *notebook },
        confirm::Role::Unknown => NbkOutputRole::Unknown,
    }
}

pub(super) fn lock_time(at: confirm::LockTime) -> NbkLockTime {
    match at {
        confirm::LockTime::None => NbkLockTime::Nothing,
        confirm::LockTime::Height(height) => NbkLockTime::Height { height },
        confirm::LockTime::Time(time) => NbkLockTime::Time { time },
    }
}

pub(super) fn warning(why: confirm::Warning) -> NbkWarn {
    match why {
        confirm::Warning::HighFee => NbkWarn::HighFee,
        confirm::Warning::LockedUntilHeight(height) => NbkWarn::LockedUntilHeight { height },
        confirm::Warning::LockedUntilTime(time) => NbkWarn::LockedUntilTime { time },
    }
}

pub(super) fn waits(on: send::InputWaits) -> NbkWarn {
    match on {
        send::InputWaits::OnOwn => NbkWarn::InputWaitsOnOwn,
        send::InputWaits::OnOthers => NbkWarn::InputWaitsOnOthers,
    }
}

/// The first chain of a notebook is nothing to warn about.
pub(super) fn starts_chain(why: engine::WhyNew) -> Option<NbkWarn> {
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
pub(super) fn cost(chosen: NbkPasswordCost) -> PwCost {
    match chosen {
        NbkPasswordCost::Standard => PwCost::Standard,
        NbkPasswordCost::Strong => PwCost::Strong,
        NbkPasswordCost::Maximum => PwCost::Maximum,
    }
}

/// What is on the review page besides the signed bytes.
pub(super) struct Beside {
    pub number: u32,
    pub name: String,
    pub of: NbkReviewOf,
    /// What was read out of the sealed part of the bytes. Not looked at for a public note.
    pub opened: Option<Secret>,
    /// What the notebook had before.
    pub has: u64,
    /// The highest block that the scan has something in.
    pub highest: Option<u64>,
    pub brings_card: bool,
    /// What of the fee is for that card. `None`: not known.
    pub card_fee: Option<u64>,
    /// Whether an earlier own transaction paid this script.
    pub paid_before: Vec<Vec<u8>>,
    /// The owner pays in place of something that was lost and may still arrive.
    pub pays_again: bool,
    /// The owner has not published anything yet, and was not asked.
    pub first_public: bool,
}

/// The page, out of the facts that were read from the signed bytes.
pub(super) fn page(made: &send::Prepared, beside: Beside) -> NbkReviewView {
    let facts = made.facts();
    let is = what(facts.what());
    let outputs: Vec<NbkOutput> = facts.outputs().iter().map(output).collect();
    let to: Vec<String> = outputs.iter().filter_map(named).collect();

    let mut warnings: Vec<NbkWarning> = facts.warnings().iter().map(|why| text::warning(warning(*why), "")).collect();
    warnings.extend(made.input_waits().map(|on| text::warning(waits(on), "")));
    warnings.extend(made.starts_chain().and_then(starts_chain).map(|why| text::warning(why, "")));
    let people = facts.outputs().iter().zip(&outputs).filter(|(_, shown)| named(shown).is_some());
    for (i, (fact, shown)) in people.enumerate() {
        if beside.paid_before.contains(&fact.script) {
            let name = if let NbkOutputRole::Recipient { name: Some(name) } = &shown.role { name } else { "" };
            warnings.push(text::warning(NbkWarn::AddressUsedBefore { recipient: n(i) }, name));
        }
    }
    if beside.pays_again {
        warnings.push(text::warning(NbkWarn::BothCouldGoThrough, ""));
    }

    let (text_from, body) = match (facts.what(), beside.opened) {
        (confirm::What::Public { text, .. }, _) => (NbkTextFrom::SignedBytes, text.as_str().into()),
        (_, Some(opened)) => (NbkTextFrom::OpenedAgain, opened),
        (_, None) => (NbkTextFrom::NotShown, Secret::default()),
    };
    let theirs = outputs.iter().filter(|output| named(output).is_some()).map(|output| output.sats).sum();
    let lock_time = lock_time(facts.lock_time());
    let (fee, rate, leaving) = (facts.fee(), facts.fee_per_kvb(), facts.leaving());
    let costs = match is {
        // Another notebook of the owner is nobody else, and what is left is what the end leaves.
        NbkWhat::End => {
            let others = outputs.iter().filter(|output| named(output).is_some() && !matches!(output.role, NbkOutputRole::Own { .. }));
            text::costs_with_rest(fee, rate, &to, Some(others.map(|output| output.sats).sum()), leaving, Some(made.stays().sats()))
        }
        _ => text::costs(fee, rate, &to, Some(theirs), leaving, Some(beside.has)),
    };
    let mut details_line = text::details_line(facts.inputs().len(), outputs.len());
    if let NbkLockTime::Height { height } = lock_time {
        if beside.highest.is_none_or(|highest| u64::from(height) > highest) {
            details_line += &text::not_before(height);
        }
    }
    let first = match is {
        NbkWhat::ToContacts { recipients: 1, password: false, with_earlier_key: false } => NbkFirstNote::Yes { later: None },
        _ => NbkFirstNote::No,
    };
    let brings_card = if beside.brings_card { NbkGoesAlong::OwnCard } else { NbkGoesAlong::Nothing };
    let after = after(made.after());
    let mut costs = text::costs(facts.fee(), facts.fee_per_kvb(), &to, Some(theirs), facts.leaving(), Some(beside.has));
    if beside.brings_card {
        text::card_in_the_fee(&mut costs, NbkBringCard::Chosen { extra: beside.card_fee });
    }
    let mut page = NbkReviewView {
        number: beside.number,
        name: beside.name,
        of_text: text::of_text(&beside.of),
        id: facts.txid().into(),
        what_line: text::what_line(&is, &to),
        what_text: text::what_text(&is, &to),
        what_detail: text::what_detail(&is),
        text_missing: text::text_missing(&is, &beside.of, text_from),
        text_from,
        text_label: text::text_label(&is, text_from).into(),
        text: body,
        permanent: text::PERMANENT.into(),
        costs,
        inputs: facts.inputs().iter().map(input).collect(),
        outputs,
        vsize: facts.vsize(),
        lock_time,
        details_line,
        warnings,
        first,
        first_note: text::first_note(first, to.first().map_or("", String::as_str)),
        brings_card,
        brings_card_text: text::brings_card(brings_card).into(),
        stays: stays(made.stays()),
        after,
        after_text: text::after_text(after),
        send_button: text::send_button(&is).into(),
        of: beside.of,
        ..Default::default()
    };
    page.question = if beside.first_public && matches!(is, NbkWhat::Public { .. }) {
        text::question(NbkAsk::FirstPublicNote, &[])
    } else {
        high_fee(&page)
    };
    page.set_what(is);
    if page.is_unread() {
        page.refused_short = text::TEXT_NOT_READ_BACK.into();
    }
    page.can_send = page.may_send();
    page
}

/// The last question of every review: a server or a slip can name any fee, so one from
/// `HIGH_FEE_PER_KVB` on is never sent without a yes.
pub(super) fn high_fee(page: &NbkReviewView) -> NbkQuestion {
    let is_high = page.warnings.iter().any(|warning| warning.why == NbkWarn::HighFee);
    text::question(if is_high { NbkAsk::HighFee } else { NbkAsk::Nothing }, &[])
}

/// Too little for what the draft pays, by an estimate that is made again with every change and look.
pub(super) fn of_the_bitcoin(why: &NbkRefused) -> bool {
    matches!(why, NbkRefused::NoBitcoin | NbkRefused::NotEnoughBitcoin | NbkRefused::AmountsTooHigh | NbkRefused::TooLarge)
}

/// Who is paid by this output, as a name or an address in short. `None`: nobody else.
fn named(output: &NbkOutput) -> Option<String> {
    match &output.role {
        NbkOutputRole::Recipient { name: Some(name) } => Some(name.clone()),
        NbkOutputRole::Recipient { name: None } | NbkOutputRole::Own { .. } | NbkOutputRole::Unknown => Some(short(&output.address)),
        NbkOutputRole::Data { .. } | NbkOutputRole::Change => None,
    }
}

/// "bcrt1qynp…tzepj"
pub(super) fn short(address: &str) -> String {
    match (address.get(..10), address.len().checked_sub(5).and_then(|at| address.get(at..))) {
        (Some(start), Some(end)) if address.len() > 18 => format!("{start}…{end}"),
        _ => address.into(),
    }
}

fn output(fact: &confirm::OutputFact) -> NbkOutput {
    let role = role(&fact.role);
    let line = text::output_line(&role, fact.sats);
    NbkOutput { role, sats: fact.sats, address: fact.address.clone().unwrap_or_default(), line }
}

fn input(fact: &confirm::InputFact) -> NbkInput {
    let (id, output) = split_outpoint(&fact.outpoint);
    NbkInput { id: shown_id(&id), output, ours: fact.place.is_some(), sats: fact.sats }
}

pub(super) fn stays(of: &pay::Stays) -> NbkStays {
    let coins: Vec<_> = of.coins().iter().map(|(coin, why)| NbkStayingCoin { sats: coin.sats, why: why_stays(*why) }).collect();
    let being_spent = coins.iter().any(|coin| coin.why == NbkWhyStays::BeingSpent);
    NbkStays { sats: of.sats(), coins, text: text::stays_text(of.sats(), being_spent) }
}

/// What the page after sending calls it.
pub(super) fn sent_line(review: &NbkReviewView) -> String {
    match &review.what {
        NbkWhat::ToContacts { .. } => text::private_note_to(&review.outputs.iter().filter_map(named).collect::<Vec<_>>()),
        NbkWhat::Myself { .. } => text::PRIVATE_NOTE_TO_YOURSELF.into(),
        _ => review.what_line.clone(),
    }
}

/// Whom the reviewed bytes pay, for the page after sending.
pub(super) fn paid(review: &NbkReviewView) -> Vec<NbkPaid> {
    let theirs = review.outputs.iter().filter(|output| named(output).is_some());
    theirs
        .map(|output| {
            let name = if let NbkOutputRole::Recipient { name: Some(name) } = &output.role { Some(name) } else { None };
            let to = name.unwrap_or(&output.address);
            NbkPaid { person: None, address: output.address.clone(), sats: output.sats, line: format!("{} to {to}", crate::copy::notebooks::sats(output.sats)) }
        })
        .collect()
}

/// What was reviewed, as the journal of the notebook names it.
pub(super) fn sent(is: &NbkWhat) -> Option<NbkSent> {
    match *is {
        NbkWhat::Public { .. } => Some(NbkSent::Public),
        NbkWhat::ToContacts { password, .. } => Some(NbkSent::ToContacts { password }),
        NbkWhat::Myself { password } => Some(NbkSent::Myself { password }),
        NbkWhat::Card { .. } => Some(NbkSent::Card),
        NbkWhat::CardHash { .. } => Some(NbkSent::CardHash),
        NbkWhat::Payment { .. } => Some(NbkSent::Payment),
        NbkWhat::End => Some(NbkSent::End),
        NbkWhat::Nothing | NbkWhat::CannotSend { .. } => None,
    }
}
