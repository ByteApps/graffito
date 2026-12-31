//! The texts of writing, reviewing and sending a note of the new notebooks. One function for each
//! typed fact of `view/nbk_write.rs`, without a rest arm. A doubt or a warning stands at the
//! BEGINNING of its text, so that a narrow row never cuts it off.

use super::commas;
use super::notebooks::{notice, sats, waits_for, NOT_KNOWN_YET};
use crate::view::*;

/// From here on a fee is high, in sats for 1,000 vB. The same number as
/// `app_core::notebook_confirm::HIGH_FEE_PER_KVB` (`app/nbk_write_contract_tests.rs`).
pub const HIGH_FEE_PER_KVB: u64 = 500_000;

pub const PERMANENT: &str = "This is permanent. Nobody can take it back.";
pub const YOUR_NOTE: &str = "Your note";
pub const EXACTLY_THIS: &str = "Anyone will see exactly this";
pub const ASK_FOR_CARD: &str = "Ask for their card";
pub const SEND_AGAIN: &str = "Send again";
pub const SPEED_UP: &str = "Speed up";
pub const CHECK_AGAIN: &str = "Check again";
/// Under the field of an address, about the one that was given last. Never with what was typed.
pub const ADDRESS_NOT_USABLE: &str = "This address cannot be paid. Check it.";
pub const ADDRESS_IS_THERE: &str = "This address is in the list already.";
pub const CHANGE_FEE: &str = "Change fee";
pub const BACK_TO_NOTEBOOK: &str = "Back to notebook";
/// Beside a button that is off: [`text_missing`] says it at the place of the text.
pub const TEXT_NOT_READ_BACK: &str = "The text could not be read back. Go back and try again.";
pub const PREPARING: &str = "Preparing…";
pub const REVIEW_FEE: &str = "Review higher fee";
pub const ONLY_THE_FEE: &str = "Only the fee changes. The text and who gets it stay the same.";

/// "Ana", "Ana and Ben", "Ana, Ben and Mia".
pub fn names(all: &[String]) -> String {
    match all {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

/// "you and Ana", "you, Ana and Ben".
fn you_and(all: &[String]) -> String {
    let with_you: Vec<String> = std::iter::once("you".to_string()).chain(all.iter().cloned()).collect();
    names(&with_you)
}

// --- writing ---

/// `unlocked`: the recipients of whom there is no card that can be used. With one of them a note
/// to contacts is not private, and the line never says that it is.
pub fn readers_line(readers: NbkReaders, to: &[String], unlocked: &[String]) -> String {
    match readers {
        NbkReaders::Contacts if !unlocked.is_empty() => {
            format!("Not private yet. There is no contact card of {} that can be used.", names(unlocked))
        }
        NbkReaders::NotChosen => "Choose who can read this.".into(),
        NbkReaders::Everyone => "Public. Anyone can read this, forever.".into(),
        NbkReaders::Contacts => format!("Private. Only {} can read it.", you_and(to)),
        NbkReaders::Myself => "Private. Only you can read it.".into(),
    }
}

/// `without`: the recipients without a contact card. `to_compare`: those whose new card was not
/// compared yet. `to_ask`: those whose card is not used any more, and of whom there is no new one.
pub fn readers_detail(readers: NbkReaders, without: &[String], to_compare: &[String], to_ask: &[String]) -> String {
    if readers != NbkReaders::Everyone {
        return String::new();
    }
    let whose = |all: &[String]| names(&all.iter().map(|n| format!("{n}’s")).collect::<Vec<_>>());
    let card = |all: &[String]| if all.len() == 1 { "contact card" } else { "contact cards" };
    let why = |all: &[String], what: &str| (!all.is_empty()).then(|| format!("{what} {}", card(all)));
    let all: Vec<String> = [
        why(without, &format!("do not have {}", whose(without))),
        why(to_compare, &format!("have not compared {} new", whose(to_compare))),
        why(to_ask, &format!("need {} new", whose(to_ask))),
    ].into_iter().flatten().collect();
    if all.is_empty() { String::new() } else { format!("You {}, so a private note is not possible yet.", names(&all)) }
}

/// Beside "Private" while it cannot be chosen, in one line. Empty: it can be.
pub fn private_off(without: &[String], to_compare: &[String], to_ask: &[String]) -> String {
    let whose = |all: &[String]| names(&all.iter().map(|n| format!("{n}’s")).collect::<Vec<_>>());
    let card = |all: &[String]| if all.len() == 1 { "contact card" } else { "contact cards" };
    let no = if without.is_empty() { String::new() } else { format!("You do not have {} {}.", whose(without), card(without)) };
    let new = if to_compare.is_empty() { String::new() } else { format!("You have not compared {} new {}.", whose(to_compare), card(to_compare)) };
    let ask = if to_ask.is_empty() { String::new() } else { new_card_of(to_ask) };
    [no, new, ask].into_iter().filter(|said| !said.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Under somebody who gets the note or could get it. Only without a card is a note public by itself:
/// while a new card is not compared the page stays private and takes no review.
pub fn recipient_card(card: NbkHasCard) -> &'static str {
    match card {
        NbkHasCard::Yes => "",
        NbkHasCard::No => "No contact card · the note would be public",
        NbkHasCard::HasToBeCompared => "New card not compared · no private note yet",
    }
}

/// In place of [`recipient_card`] when the card of a contact is not used any more and there is no new one
/// that could be compared.
pub const ASK_FOR_NEW_CARD: &str = "Ask for their new card · no private note yet";

/// The same with the names, where it is not said beside somebody.
fn new_card_of(all: &[String]) -> String {
    let whose = names(&all.iter().map(|n| format!("{n}’s")).collect::<Vec<_>>());
    format!("Ask for {whose} new {} · no private note yet", if all.len() == 1 { "card" } else { "cards" })
}

/// There is a card of `name`, and it is not used before the owner has compared it. `to_ask`: there is no
/// new one yet.
pub fn compare_first(name: &str, to_ask: bool) -> NbkNotice {
    if to_ask {
        let text = format!("The contact card of {name} cannot be used now, so a private note is not possible yet.");
        return notice("Ask for the new contact card first", &text, NbkWayOut::Nothing);
    }
    let text = format!("You have not compared {name}’s new contact card, so a private note is not possible yet.");
    notice("Compare the contact card first", &text, NbkWayOut::Nothing)
}

/// [`compare_first`] in short.
pub fn compare_first_short(name: &str, to_ask: bool) -> String {
    if to_ask {
        return new_card_of(&[name.to_string()]);
    }
    format!("Compare {name}’s new contact card first.")
}

pub fn review_button(readers: NbkReaders) -> &'static str {
    match readers {
        NbkReaders::NotChosen => "Review note",
        NbkReaders::Everyone => "Review public note",
        NbkReaders::Contacts | NbkReaders::Myself => "Review private note",
    }
}

pub fn password_text(state: NbkPasswordState) -> &'static str {
    match state {
        NbkPasswordState::Off => "",
        NbkPasswordState::Empty => {
            "Type a password. It is an extra lock on a private note: whoever reads it needs the password too."
        }
        NbkPasswordState::Weak => {
            "Easy to guess. Use a longer password. If it is lost, nobody can open the note, not even you."
        }
        NbkPasswordState::Differs => "The two passwords are not the same.",
        NbkPasswordState::Typed => {
            "Tell it to the readers in another way. If it is lost, nobody can open the note, not even you."
        }
    }
}

pub fn password_cost_label(cost: NbkPasswordCost) -> &'static str {
    match cost {
        NbkPasswordCost::Standard => "Standard",
        NbkPasswordCost::Strong => "Strong",
        NbkPasswordCost::Maximum => "Maximum",
    }
}

pub fn bring_card_text(bring: NbkBringCard) -> String {
    let costs = |extra: Option<u64>| match extra {
        Some(n) => format!("Costs about {} more.", sats(n)),
        None => "Costs more. How much is not known yet.".into(),
    };
    match bring {
        NbkBringCard::NotOffered => String::new(),
        NbkBringCard::Offered { extra } => {
            format!("{} Sends your contact card in this note, so that they can write to you privately.", costs(extra))
        }
        NbkBringCard::Chosen { extra } => format!("{} Your contact card goes along in this note.", costs(extra)),
    }
}

pub fn fee_speed_label(speed: NbkFeeSpeed) -> &'static str {
    match speed {
        NbkFeeSpeed::Economy => "Economy",
        NbkFeeSpeed::Normal => "Normal",
        NbkFeeSpeed::Fast => "Fast",
        NbkFeeSpeed::Custom => "Custom",
    }
}

fn cost_label(kind: NbkCostKind, to: &[String]) -> String {
    match kind {
        NbkCostKind::NetworkFee => "Network fee".into(),
        NbkCostKind::SentTo if to.is_empty() => "Sent to others".into(),
        NbkCostKind::SentTo => format!("Sent to {}", names(to)),
        NbkCostKind::Total => "Total".into(),
        NbkCostKind::StaysInNotebook => "Stays in your notebook".into(),
    }
}

/// The whole cost, with its lines. `total` is what the owner has less afterwards: `Facts::leaving`
/// on a review, never added up here. No line for recipients when there is none.
pub fn costs(
    fee: Option<u64>,
    per_kvb: Option<u64>,
    to: &[String],
    to_recipients: Option<u64>,
    total: Option<u64>,
    has: Option<u64>,
) -> NbkCosts {
    costs_with_rest(fee, per_kvb, to, to_recipients, total, has.zip(total).and_then(|(h, t)| h.checked_sub(t)))
}

/// The same where the engine itself says what stays: at the end of a notebook.
pub fn costs_with_rest(
    fee: Option<u64>,
    per_kvb: Option<u64>,
    to: &[String],
    to_recipients: Option<u64>,
    total: Option<u64>,
    stays: Option<u64>,
) -> NbkCosts {
    let line = |kind, amount: Option<u64>| NbkCostLine {
        kind,
        label: cost_label(kind, to),
        amount: amount.map_or_else(|| NOT_KNOWN_YET.into(), sats),
        fiat: String::new(),
        detail: String::new(),
    };
    let mut lines = vec![line(NbkCostKind::NetworkFee, fee)];
    if to_recipients != Some(0) {
        lines.push(line(NbkCostKind::SentTo, to_recipients));
    }
    lines.push(line(NbkCostKind::Total, total));
    lines.push(line(NbkCostKind::StaysInNotebook, stays));
    NbkCosts { fee, fee_per_kvb: per_kvb, to_recipients, total, stays, lines }
}

/// Says at the fee how much of it is for the own contact card, if it goes along and that is known.
pub fn card_in_the_fee(costs: &mut NbkCosts, bring: NbkBringCard) {
    let extra = match bring {
        NbkBringCard::Chosen { extra } => extra,
        NbkBringCard::NotOffered | NbkBringCard::Offered { .. } => None,
    };
    let fee = costs.fee;
    let line = costs.lines.iter_mut().find(|line| line.kind == NbkCostKind::NetworkFee);
    if let (Some(line), Some(extra)) = (line, extra.filter(|extra| fee.is_some_and(|fee| *extra <= fee))) {
        line.detail = format!("{} of it are for your contact card.", sats(extra));
    }
}

/// "Costs about 926 sats". Empty while it is not known.
pub fn cost_line(costs: &NbkCosts) -> String {
    costs.total.map_or_else(String::new, |n| format!("Costs about {}", sats(n)))
}

/// "Network fee and 294 sats sent to Ben"
pub fn cost_detail(costs: &NbkCosts, to: &[String]) -> String {
    match (costs.total, costs.to_recipients) {
        (None, _) | (_, None) => String::new(),
        (Some(_), Some(0)) => "Network fee".into(),
        (Some(_), Some(n)) if to.is_empty() => format!("Network fee and {} sent to others", sats(n)),
        (Some(_), Some(n)) => format!("Network fee and {} sent to {}", sats(n), names(to)),
    }
}

// --- why not ---

/// `name`: of the recipient that the reason is about, if it is about one.
pub fn refused(why: &NbkRefused, name: &str) -> NbkNotice {
    use NbkWayOut::*;
    let them = if name.is_empty() { "one of the recipients" } else { name };
    match why {
        NbkRefused::Locked => notice("Locked", "Unlock to write in this notebook.", Unlock),
        NbkRefused::NobodyChosen => notice("", "Choose who can read this.", Nothing),
        NbkRefused::TextEmpty => notice("", "Write a note to review it.", Nothing),
        NbkRefused::TextNotAllowed => {
            notice("A character cannot be sent", "The text has an invisible character. Delete it, or type the text again.", Nothing)
        }
        NbkRefused::TextTooLong => notice("Too long", "This note does not fit in one transaction. Make it shorter.", Nothing),
        NbkRefused::PasswordsDiffer => notice("", "Type the same password in both fields.", Nothing),
        NbkRefused::PasswordEmpty => notice("", "Type a password, or turn it off.", Nothing),
        NbkRefused::NotebookWaits { why } => check_again(*why, waits_for(*why, NbkStops::Everything).notice),
        NbkRefused::OwnCardsWait { why } => check_again(*why, waits_for(*why, NbkStops::PrivateNotes).notice),
        NbkRefused::LookAgain => notice("This notebook has changed", "Look again before you send.", TryAgain),
        NbkRefused::RecordCardFirst => notice(
            "Your contact card has to be recorded again",
            "Contacts could not check a note by the old one.",
            RecordCard,
        ),
        NbkRefused::PayToNotebookFirst => notice(
            "One step comes first",
            "Your bitcoin lies where no note can start. It has to move inside this notebook, which costs a network fee.",
            Nothing,
        ),
        NbkRefused::EmptyMailboxFirst => notice(
            "One step comes first",
            "Your bitcoin came in through your contact card. It has to move inside this notebook, which costs a network fee.",
            Nothing,
        ),
        NbkRefused::NoMoreCards => {
            notice("No more contact cards", "This notebook cannot make another one. Use a new notebook.", Nothing)
        }
        NbkRefused::SearchFirst => notice("A search comes first", "Search the whole notebook, then try again. If you see this again, use another server.", SearchAgain),
        NbkRefused::JoinFirst => notice(
            "One step comes first",
            "The bitcoin of this notebook is in too many pieces. They have to be joined, which costs a network fee.",
            Nothing,
        ),
        NbkRefused::WaitForABlock => {
            notice("Wait for a block", "Something this notebook sent has to be in a block first.", TryAgain)
        }
        NbkRefused::NoContactCard { .. } => notice(
            "No contact card",
            &format!("You do not have the contact card of {them}, so a private note is not possible yet."),
            Nothing,
        ),
        NbkRefused::TooLittle { least, .. } => {
            notice("Too few sats", &format!("Send at least {} to {them}.", sats(*least)), Nothing)
        }
        NbkRefused::Recipients => notice(
            "It cannot go to these recipients",
            "One of them cannot be paid or is there twice, or there are too many.",
            Nothing,
        ),
        NbkRefused::OtherNetwork => {
            notice("Another network", "One of the contact cards is for another Bitcoin network.", Nothing)
        }
        NbkRefused::NoBitcoin => {
            notice("No bitcoin yet", "Each note costs a small network fee. Add bitcoin to this notebook first.", AddBitcoin)
        }
        NbkRefused::BitcoinNotReady => notice(
            "Your bitcoin cannot be used yet",
            "It is too little, or it waits for a block. Add bitcoin, or try again later.",
            AddBitcoin,
        ),
        NbkRefused::NotEnoughBitcoin => {
            notice("Not enough bitcoin", "This note costs more than this notebook has.", AddBitcoin)
        }
        NbkRefused::AmountsTooHigh => notice("Too many sats", "There is not that much bitcoin.", Nothing),
        NbkRefused::TooLarge => {
            notice("Too large", "The network does not pass on a transaction of this size. Make the note shorter.", Nothing)
        }
        NbkRefused::ServerMissing => notice(
            "The server did not answer everything",
            "Something that is needed to be sure is missing. Nothing was sent.",
            TryAgain,
        ),
        NbkRefused::TooFarBack => notice(
            "Your bitcoin could not be checked",
            "Too many payments came in behind it to ask for all of them. Nothing was sent.",
            Nothing,
        ),
        NbkRefused::NoRandomNumbers => {
            notice("This device gave no random numbers", "Without them a note cannot be private. Nothing was sent.", Nothing)
        }
        NbkRefused::NotEnoughMemory => notice(
            "Not enough memory",
            "This device cannot make the password that strong now. Close other apps, or choose a lower strength.",
            Nothing,
        ),
        NbkRefused::NotTheNewest => notice(
            "It cannot be sped up",
            "Only the newest thing you sent can be, and only if nothing uses its bitcoin.",
            Nothing,
        ),
        NbkRefused::InABlock => notice("Already in a block", "There is nothing to speed up.", Nothing),
        NbkRefused::NotFromHere => notice(
            "It cannot be sped up here",
            "Another device sent it, or it was sent before a restore.",
            Nothing,
        ),
        NbkRefused::FeeTooLow { least } => {
            notice("Fee too low", &format!("Choose at least {}.", rate(*least)), Nothing)
        }
        NbkRefused::NotReplaceable => {
            notice("It cannot be sped up", "Graffito cannot raise the fee of this one.", Nothing)
        }
        NbkRefused::NotSigned => notice("It could not be signed", "Nothing was sent. Close Graffito and open it again.", Nothing),
        NbkRefused::NotWhatWasMeant { .. } => notice(
            "Nothing was sent",
            "Graffito made something other than what you wrote. That is an error in Graffito, not yours. Go back and try again.",
            Nothing,
        ),
        NbkRefused::ProgramError => {
            notice("Something went wrong in Graffito", "Nothing was sent. Close Graffito and open it again.", Nothing)
        }
    }
}

/// The button of a notebook that waits for an answer of the server looks once more, and tries nothing that
/// failed.
pub(super) fn check_again(why: NbkWhy, notice: NbkNotice) -> NbkNotice {
    let waits = matches!(why, NbkWhy::SentNotFound | NbkWhy::SignatureWrong | NbkWhy::OrderNotKnown | NbkWhy::EarlierNotSure | NbkWhy::ServerProofWrong);
    if waits { NbkNotice { button: CHECK_AGAIN.into(), ..notice } } else { notice }
}

/// Beside the button, in one line: what to do about it, and not only what is wrong. `name` as in
/// [`refused`].
pub fn refused_short(why: &NbkRefused, name: &str) -> String {
    let them = if name.is_empty() { "one of the recipients" } else { name };
    match why {
        NbkRefused::Locked => "Unlock to write in this notebook.".into(),
        NbkRefused::NobodyChosen => "Choose who can read this.".into(),
        NbkRefused::TextEmpty => "Write a note to review it.".into(),
        NbkRefused::TextNotAllowed => "Delete the invisible character, or type the text again.".into(),
        NbkRefused::TextTooLong => "The note is too long. Make it shorter.".into(),
        NbkRefused::PasswordsDiffer => "Type the same password in both fields.".into(),
        NbkRefused::PasswordEmpty => "Type a password, or turn it off.".into(),
        NbkRefused::NotebookWaits { why } | NbkRefused::OwnCardsWait { why } => waits_short(*why).into(),
        NbkRefused::LookAgain => "Look again at this notebook before you send.".into(),
        NbkRefused::RecordCardFirst => "Record your contact card again first.".into(),
        NbkRefused::PayToNotebookFirst | NbkRefused::EmptyMailboxFirst => "Move your bitcoin inside this notebook first.".into(),
        NbkRefused::NoMoreCards => "Use a new notebook.".into(),
        NbkRefused::SearchFirst => "Search the whole notebook first.".into(),
        NbkRefused::JoinFirst => "Join the bitcoin of this notebook first.".into(),
        NbkRefused::WaitForABlock => "Wait until what you sent before is in a block.".into(),
        NbkRefused::NoContactCard { .. } => format!("You need the contact card of {them} first."),
        NbkRefused::TooLittle { least, .. } => format!("Send at least {} to {them}.", sats(*least)),
        NbkRefused::Recipients => "Change who gets it.".into(),
        NbkRefused::OtherNetwork => "Use contact cards for this Bitcoin network.".into(),
        NbkRefused::NoBitcoin => "Add bitcoin to this notebook first.".into(),
        NbkRefused::BitcoinNotReady => "Add bitcoin, or wait for a block.".into(),
        NbkRefused::NotEnoughBitcoin => "Add more bitcoin to this notebook first.".into(),
        NbkRefused::AmountsTooHigh => "Choose fewer sats.".into(),
        NbkRefused::TooLarge => "The note is too large. Make it shorter.".into(),
        NbkRefused::ServerMissing => "The server did not answer everything. Try again.".into(),
        NbkRefused::TooFarBack => "Your bitcoin could not be checked, so there is no review.".into(),
        NbkRefused::NoRandomNumbers => "This device gave no random numbers. Try again.".into(),
        NbkRefused::NotEnoughMemory => "Close other apps, or choose a lower strength.".into(),
        NbkRefused::InABlock => "It is in a block already. Go back.".into(),
        NbkRefused::NotTheNewest | NbkRefused::NotFromHere | NbkRefused::NotReplaceable => "It cannot be sped up. Go back.".into(),
        NbkRefused::FeeTooLow { least } => format!("Choose at least {}.", rate(*least)),
        NbkRefused::NotWhatWasMeant { .. } => "Graffito made an error with this note. Change it and try again.".into(),
        NbkRefused::NotSigned | NbkRefused::ProgramError => "Close Graffito and open it again.".into(),
    }
}

/// What helps, or what to wait for. The whole of it is in `notebooks::waits_for`.
pub(super) fn waits_short(why: NbkWhy) -> &'static str {
    match why {
        NbkWhy::SentNotFound => "Look again for what you sent before.",
        NbkWhy::TwoSpends => "Wait until one of your two transactions is in a block.",
        NbkWhy::SignatureWrong => "Look again at this notebook first.",
        NbkWhy::OrderNotKnown | NbkWhy::ServerProofWrong => "Look again, or use another server.",
        NbkWhy::ScanIncomplete | NbkWhy::CardMissing | NbkWhy::AddressesWrong => "Search the whole notebook again first.",
        NbkWhy::ChainEnded | NbkWhy::ChainBroken | NbkWhy::ChainPassedOn => "Give your contacts your new contact card.",
        NbkWhy::CardsMadeAgain => "Look first whether your contact cards are yours.",
        NbkWhy::CardNameNeeded => "Type the name on your contact card first.",
        NbkWhy::CardChainNotOpen | NbkWhy::CardWithoutProof => "Record your contact card again first.",
        NbkWhy::DiskRefused | NbkWhy::BackupNotOff => "This notebook could not be saved. Try again.",
        NbkWhy::FilesBusy => "Close the other copy of Graffito first.",
        NbkWhy::FileChanged => "This notebook has to be read again. Try again.",
        NbkWhy::EarlierNotSure => "Wait until it is known whether your last note was sent.",
        NbkWhy::LostNotTold => "Look first at what was lost.",
        NbkWhy::ProgramError => "Close Graffito and open it again.",
    }
}

/// "2.5 sat/vB". `per_kvb`: sats for 1,000 vB. Rounded up, so that a least rate is enough.
pub fn rate(per_kvb: u64) -> String {
    let tenths = per_kvb.div_ceil(100);
    match tenths % 10 {
        0 => format!("{} sat/vB", commas(tenths / 10)),
        rest => format!("{}.{rest} sat/vB", commas(tenths / 10)),
    }
}

// --- warnings and questions ---

/// `name`: of the recipient that the warning is about, if it is about one.
pub fn warning(why: NbkWarn, name: &str) -> NbkWarning {
    let of_chain = |why| {
        let n = waits_for(why, NbkStops::Nothing).notice;
        (n.title, n.text)
    };
    let own = |title: &str, text: &str| (title.to_string(), text.to_string());
    let (title, text) = match why {
        NbkWarn::HighFee => own(
            "High network fee",
            "It is 500 sat/vB or more, far above what is usual. Choose a lower one unless you are in a hurry.",
        ),
        NbkWarn::LockedUntilHeight { height } => (
            "It has to wait".into(),
            format!("It can be sent now, but the network takes it only from block {} on.", commas(u64::from(height) + 1)),
        ),
        NbkWarn::LockedUntilTime { .. } => own("It has to wait", "It can be sent now, but the network takes it only from a later time on."),
        NbkWarn::InputWaitsOnOwn => own(
            "It may be lost with something you sent before",
            "It uses bitcoin of a transaction of yours that is in no block yet. If that one is replaced, this one is gone too.",
        ),
        NbkWarn::InputWaitsOnOthers => own(
            "Somebody else can still make this disappear",
            "It uses a payment to you that is in no block yet. Whoever sent it can replace it, and then this one is gone too. Wait for a block to be safe.",
        ),
        NbkWarn::ChainEnded => of_chain(NbkWhy::ChainEnded),
        NbkWarn::ChainBroken => of_chain(NbkWhy::ChainBroken),
        NbkWarn::ChainPassedOn => of_chain(NbkWhy::ChainPassedOn),
        NbkWarn::AddressUsedBefore { .. } => {
            let whose = if name.is_empty() { "This address was".into() } else { format!("The address of {name} was") };
            ("Used before".into(), format!("{whose} paid before. Using it again makes it easier to link the payments."))
        }
        NbkWarn::BothCouldGoThrough => own("Both could go through", BOTH),
    };
    NbkWarning { why, title, text, button: String::new() }
}

/// On a page whose fee is chosen behind a tap: the warning has that tap.
pub fn high_fee_to_change() -> NbkWarning {
    NbkWarning { button: CHANGE_FEE.into(), ..warning(NbkWarn::HighFee, "") }
}

const BOTH: &str = "An earlier payment was lost, but it may still arrive. If you pay again, both could go through.";

pub fn answer_label(answer: NbkAnswer) -> &'static str {
    match answer {
        NbkAnswer::NotNow => "Cancel",
        NbkAnswer::KeepPrivate => "Keep it private",
        NbkAnswer::AskForCard => ASK_FOR_CARD,
        NbkAnswer::MakePublic => "Make it public",
        NbkAnswer::Understood => "I understand",
        NbkAnswer::PayAgain => "Pay again",
    }
}

/// `without`: the recipients of whom there is no card that can be used.
pub fn question(ask: NbkAsk, without: &[String]) -> NbkQuestion {
    use NbkAnswer::*;
    let (title, text, answers): (&str, String, &[NbkAnswer]) = match ask {
        NbkAsk::Nothing => return NbkQuestion::default(),
        NbkAsk::NoLongerPrivate => {
            let who = if without.is_empty() { "one of the recipients".into() } else { names(without) };
            let text = format!("There is no contact card of {who} to lock it for. If you make it public, anyone can read it, forever.");
            // `AskForCard` comes back when `NbkAction::AskForCard` does something.
            ("This note is no longer private", text, &[KeepPrivate, MakePublic])
        }
        NbkAsk::FirstPublicNote => (
            "Your first public note",
            "Public notes are written into Bitcoin. They cannot be deleted or changed.".into(),
            &[NotNow, Understood],
        ),
        NbkAsk::PayAgain => ("Both could go through", BOTH.into(), &[NotNow, PayAgain]),
        NbkAsk::HighFee => (
            "High network fee",
            "It is 500 sat/vB or more, far above what is usual. Look at the network fee before you send.".into(),
            &[NotNow, Understood],
        ),
    };
    let answers = answers.iter().map(|a| NbkAnswerButton { answer: *a, label: answer_label(*a).into() }).collect();
    NbkQuestion { ask, title: title.into(), text, answers }
}

// --- reviewing ---

/// What it means that one key is used again (NOTE-FORMAT 8.10).
fn earlier_key(password: bool) -> &'static str {
    if password {
        "It uses the key of an earlier note again: whoever gets that key or opens that note needs only the password to read this one."
    } else {
        "It uses the key of an earlier note again: whoever gets that key or opens that note can read this one too."
    }
}

/// So many names stand in the heading. All of them are in the line of the costs ([`costs`]).
const NAMED: usize = 3;

/// "Private note to Ana", also on the page after sending and on that of a higher fee. Who else could read
/// it is said on the review ([`what_text`]), so these never say who alone can.
pub fn private_note_to(to: &[String]) -> String {
    if to.len() > NAMED { format!("Private note to {} people", to.len()) } else { format!("Private note to {}", names(to)) }
}

pub const PRIVATE_NOTE_TO_YOURSELF: &str = "Private note to yourself";

/// "Only you and Ana can read it"
fn only_they(to: &[String]) -> String {
    format!("Only {} can read it", if to.len() > NAMED { "you and they".into() } else { you_and(to) })
}

/// `to`: the names out of the outputs, or the address in short where there is no name.
pub fn what_line(what: &NbkWhat, to: &[String]) -> String {
    match what {
        NbkWhat::Nothing => String::new(),
        NbkWhat::Public { .. } if to.is_empty() => "Public note. Anyone can read it, forever.".into(),
        NbkWhat::Public { .. } if to.len() > NAMED => format!("Public note to {} people. Anyone can read it, forever.", to.len()),
        NbkWhat::Public { .. } => format!("Public note to {}. Anyone can read it, forever.", names(to)),
        NbkWhat::ToContacts { recipients: _, password: true, with_earlier_key: _ } => format!("{}, with a password.", private_note_to(to)),
        NbkWhat::ToContacts { recipients: _, password: false, with_earlier_key: _ } => format!("{}. {}.", private_note_to(to), only_they(to)),
        NbkWhat::Myself { password: true } => format!("{PRIVATE_NOTE_TO_YOURSELF}, with a password."),
        NbkWhat::Myself { password: false } => format!("{PRIVATE_NOTE_TO_YOURSELF}. Only you can read it."),
        NbkWhat::Card { .. } => "Your contact card. Anyone can read it, forever.".into(),
        NbkWhat::CardHash { .. } => "The fingerprint of your contact card. Anyone can see it, forever.".into(),
        NbkWhat::Payment { .. } if to.is_empty() => "A payment inside your own notebooks.".into(),
        NbkWhat::Payment { .. } => format!("A payment to {}.", names(to)),
        NbkWhat::End => "This closes your notebook. Anyone can see that.".into(),
        NbkWhat::CannotSend { .. } => "This cannot be sent.".into(),
    }
}

/// Under the heading, as large as the rest of the page: who can read a note with a password, and who else
/// could read this one. Empty: the heading says all of it.
pub fn what_text(what: &NbkWhat, to: &[String]) -> String {
    match what {
        NbkWhat::ToContacts { recipients: _, password, with_earlier_key } => {
            let locked = password.then(|| format!("{}, and they need the password.", only_they(to)));
            let again = with_earlier_key.then(|| earlier_key(*password).to_string());
            locked.into_iter().chain(again).collect::<Vec<_>>().join(" ")
        }
        NbkWhat::Myself { password: true } => "Only you can read it, and only with the password.".into(),
        NbkWhat::Nothing
        | NbkWhat::Public { .. }
        | NbkWhat::Myself { password: false }
        | NbkWhat::Card { .. }
        | NbkWhat::CardHash { .. }
        | NbkWhat::Payment { .. }
        | NbkWhat::End
        | NbkWhat::CannotSend { .. } => String::new(),
    }
}

/// What strangers learn all the same.
pub fn what_detail(what: &NbkWhat) -> String {
    match what {
        NbkWhat::ToContacts { .. } => "Anyone can still see that this notebook sent something to an address, and when.".into(),
        NbkWhat::Myself { .. } => "Anyone can still see that this notebook wrote something, and when.".into(),
        NbkWhat::Public { behind: NbkBehind::CardHash { .. } | NbkBehind::CardPointer { .. } } => {
            "It also names your contact card, for anyone to see.".into()
        }
        NbkWhat::Nothing
        | NbkWhat::Public { behind: NbkBehind::Nothing }
        | NbkWhat::Card { .. }
        | NbkWhat::CardHash { .. }
        | NbkWhat::Payment { .. }
        | NbkWhat::End
        | NbkWhat::CannotSend { .. } => String::new(),
    }
}

/// Why the text of a note is not on the review, and what it is all the same. Empty: it is there, or
/// this is no note.
pub fn text_missing(what: &NbkWhat, of: &NbkReviewOf, from: NbkTextFrom) -> String {
    let password = match (from, what) {
        (NbkTextFrom::SignedBytes | NbkTextFrom::OpenedAgain, _) => return String::new(),
        (NbkTextFrom::NotShown, NbkWhat::ToContacts { password, .. } | NbkWhat::Myself { password }) => *password,
        (NbkTextFrom::NotShown, NbkWhat::Public { .. }) => false,
        (
            NbkTextFrom::NotShown,
            NbkWhat::Nothing
            | NbkWhat::Card { .. }
            | NbkWhat::CardHash { .. }
            | NbkWhat::Payment { .. }
            | NbkWhat::End
            | NbkWhat::CannotSend { .. },
        ) => return String::new(),
    };
    let why = if password { "It is locked with its password, which Graffito does not keep." } else { "It could not be opened again." };
    match of {
        NbkReviewOf::NewNote => "The text could not be read back, so this note cannot be sent.".into(),
        // Where it can be read is said when a note can be opened (`NbkAction::OpenNote` does nothing yet).
        NbkReviewOf::SendAgain { .. } | NbkReviewOf::HigherFee { .. } => {
            format!("The text is not shown here. {why} It is the same text as before.")
        }
    }
}

pub fn text_label(what: &NbkWhat, from: NbkTextFrom) -> &'static str {
    match from {
        NbkTextFrom::NotShown => "",
        NbkTextFrom::SignedBytes if matches!(what, NbkWhat::Public { .. }) => EXACTLY_THIS,
        NbkTextFrom::SignedBytes | NbkTextFrom::OpenedAgain => YOUR_NOTE,
    }
}

/// Empty: that is not sent from this page.
pub fn send_button(what: &NbkWhat) -> &'static str {
    match what {
        NbkWhat::Public { .. } => "Publish public note",
        NbkWhat::ToContacts { .. } | NbkWhat::Myself { .. } => "Send private note",
        NbkWhat::Nothing
        | NbkWhat::Card { .. }
        | NbkWhat::CardHash { .. }
        | NbkWhat::Payment { .. }
        | NbkWhat::End
        | NbkWhat::CannotSend { .. } => "",
    }
}

pub fn of_text(of: &NbkReviewOf) -> String {
    match of {
        NbkReviewOf::NewNote => String::new(),
        NbkReviewOf::SendAgain { .. } => {
            "It is not known whether this was sent. This sends it again with the same bitcoin, so only one of the two can count.".into()
        }
        NbkReviewOf::HigherFee { old_fee, .. } => format!("{ONLY_THE_FEE} The fee was {}.", sats(*old_fee)),
    }
}

/// The way back from a review that cannot be sent. `to`: where back goes (`UiView::return_screen`).
pub fn back_button(to: crate::Route) -> &'static str {
    match to {
        crate::Route::NbkFaster => "Back to the fee",
        crate::Route::NbkNotebook => BACK_TO_NOTEBOOK,
        _ => "Back to the note", // as `back.rs` goes
    }
}

// --- a higher fee ---

/// Over the new costs: what it costs more than before. `fee` is the new one.
pub fn new_cost(fee: Option<u64>, old_fee: Option<u64>) -> String {
    match fee.zip(old_fee).and_then(|(new, old)| new.checked_sub(old)) {
        Some(more @ 1..) => format!("New cost: {} more", sats(more)),
        Some(0) | None => "New cost".into(),
    }
}

/// Under the field of an own rate.
pub fn fee_hint(least: u64, now: u64) -> String {
    format!("At least {}. It is {} now.", rate(least), rate(now))
}

pub fn output_line(role: &NbkOutputRole, n: u64) -> String {
    let n = sats(n);
    match role {
        NbkOutputRole::Data { bytes: Some(1) } => "The note, 1 byte".into(),
        NbkOutputRole::Data { bytes: Some(b) } => format!("The note, {} bytes", commas((*b).into())),
        NbkOutputRole::Data { bytes: None } => "Damaged data".into(),
        NbkOutputRole::Recipient { name: Some(name) } => format!("{n} to {name}"),
        NbkOutputRole::Recipient { name: None } => format!("{n} to an address without a name"),
        NbkOutputRole::Change => format!("{n} back to this notebook"),
        NbkOutputRole::Own { .. } => format!("{n} to another address of yours"),
        NbkOutputRole::Unknown => format!("Unknown address: {n}"),
    }
}

/// "1 in, 4 out"
pub fn details_line(inputs: usize, outputs: usize) -> String {
    format!("{inputs} in, {outputs} out")
}

/// Behind [`details_line`]: the lock height, with which the network takes it only in a later block.
pub fn not_before(height: u32) -> String {
    format!(", not before block {}", commas(u64::from(height) + 1))
}

/// Of every note that brings a new key for later ones: the first one to `name`, one with the own contact
/// card, and one after which the old key is not used any more. The key opens no note from before it, so
/// the text speaks of the later ones.
pub fn first_note(first: NbkFirstNote, name: &str) -> NbkNotice {
    let NbkFirstNote::Yes { later } = first else {
        return NbkNotice::default();
    };
    let later = later.map_or_else(|| "Later ones cost less.".into(), |n| format!("Later ones cost about {}.", sats(n)));
    let text = format!(
        "This note also carries what {name} needs to read your notes, so it costs more. {later} Later notes to {name} \
         reuse one key from this note. If someone else gets that key or opens this note, they can read all later notes to \
         {name} until the key is renewed."
    );
    NbkNotice { text, ..Default::default() }
}

pub fn brings_card(what: NbkGoesAlong) -> &'static str {
    match what {
        NbkGoesAlong::Nothing => "",
        NbkGoesAlong::OwnCard => "Your contact card goes along in this note. That is part of the network fee.",
    }
}

/// Empty if none stays behind.
pub fn stays_text(sum: u64, being_spent: bool) -> String {
    let mut out = match sum {
        0 => String::new(),
        n => format!("{} cannot be used now and stay behind.", sats(n)),
    };
    if being_spent {
        out += if out.is_empty() { "" } else { " " };
        out += "Something that waits for a block uses some of your bitcoin already.";
    }
    out
}

pub fn why_stays(why: NbkWhyStays) -> &'static str {
    match why {
        NbkWhyStays::TooSmall => "Costs more than it brings",
        NbkWhyStays::NotInABlock => "Waits for a block",
        NbkWhyStays::TooMany => "Too many pieces for one transaction",
        NbkWhyStays::BeingSpent => "Used by something that waits",
        NbkWhyStays::LaterCard => "Came in through a later contact card",
        NbkWhyStays::OnlyAtTheEnd => "Leaves when you close the notebook",
    }
}

pub fn after_text(after: NbkAfter) -> String {
    let more = |n: u32| if n == 1 { "about 1 more step".to_string() } else { format!("about {} more steps", commas(n.into())) };
    match after {
        NbkAfter::ChainGoesOn | NbkAfter::ChainAsBefore => String::new(),
        NbkAfter::ChainStops => "Your next note starts anew. No contact follows this notebook yet.".into(),
        NbkAfter::AskAgain => "This is one step. Try again what you wanted to do when it is sent.".into(),
        NbkAfter::ThenCard { more: 0 } => "Then you can make the next contact card.".into(),
        NbkAfter::ThenCard { more: n } => format!("There are {} before the next contact card.", more(n)),
        NbkAfter::ThenEnd { more: 0 } => "Nothing is paid out yet. Then you can close this notebook.".into(),
        NbkAfter::ThenEnd { more: n } => format!("Nothing is paid out yet. There are {} before you can close this notebook.", more(n)),
        NbkAfter::Ended => "Your next note opens the notebook again. Contacts then need your contact card again.".into(),
    }
}

// --- sending ---

/// The same for what cannot be made again from the same coins: a step without a text, and the end of a
/// notebook. The look at the notebook says what became of it, and lets the owner give it up.
pub fn sending_step(state: NbkSending) -> (&'static str, &'static str, &'static str) {
    match state {
        NbkSending::Nothing | NbkSending::Sending | NbkSending::Taken => sending(state),
        NbkSending::NotSure => {
            (sending(state).0, "The server did not answer. This notebook waits until it is known. Look at the notebook again later.", "")
        }
        NbkSending::ServerRefused => {
            (sending(state).0, "It may still arrive if another server has it. Look at the notebook again later.", "")
        }
    }
}

/// Title, text and button.
pub fn sending(state: NbkSending) -> (&'static str, &'static str, &'static str) {
    match state {
        NbkSending::Nothing => ("", "", ""),
        NbkSending::Sending => ("Sending", "Keep Graffito open.", ""),
        NbkSending::Taken => ("Sent. Waits for a block.", "The server has it. It is safe when it is in a block.", ""),
        NbkSending::NotSure => (
            "Not known whether it was sent",
            "The server did not answer. This notebook waits until you send it again. That uses the same bitcoin, so only one of the two can count.",
            SEND_AGAIN,
        ),
        NbkSending::ServerRefused => (
            "The server did not take it",
            "It may still arrive if another server has it. Send it again: that uses the same bitcoin, so only one of the two can count.",
            SEND_AGAIN,
        ),
    }
}
