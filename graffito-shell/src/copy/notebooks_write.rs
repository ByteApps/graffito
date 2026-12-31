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
/// compared yet.
pub fn readers_detail(readers: NbkReaders, without: &[String], to_compare: &[String]) -> String {
    if readers != NbkReaders::Everyone {
        return String::new();
    }
    let whose = |all: &[String]| names(&all.iter().map(|n| format!("{n}’s")).collect::<Vec<_>>());
    let card = |all: &[String]| if all.len() == 1 { "contact card" } else { "contact cards" };
    match (without, to_compare) {
        ([], []) => String::new(),
        (no, []) => format!("You do not have {} {}, so a private note is not possible yet.", whose(no), card(no)),
        ([], new) => format!("You have not compared {} new {}, so a private note is not possible yet.", whose(new), card(new)),
        (no, new) => format!(
            "You do not have {} {} and have not compared {} new {}, so a private note is not possible yet.",
            whose(no), card(no), whose(new), card(new)
        ),
    }
}

/// There is a card of `name`, and it is not used before the owner has compared it.
pub fn compare_first(name: &str) -> NbkNotice {
    let text = format!("You have not compared {name}’s new contact card, so a private note is not possible yet.");
    notice("Compare the contact card first", &text, NbkWayOut::Nothing)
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
    let stays = has.zip(total).and_then(|(h, t)| h.checked_sub(t));
    let line = |kind, amount: Option<u64>| NbkCostLine {
        kind,
        label: cost_label(kind, to),
        amount: amount.map_or_else(|| NOT_KNOWN_YET.into(), sats),
        fiat: String::new(),
    };
    let mut lines = vec![line(NbkCostKind::NetworkFee, fee)];
    if to_recipients != Some(0) {
        lines.push(line(NbkCostKind::SentTo, to_recipients));
    }
    lines.push(line(NbkCostKind::Total, total));
    lines.push(line(NbkCostKind::StaysInNotebook, stays));
    NbkCosts { fee, fee_per_kvb: per_kvb, to_recipients, total, stays, lines }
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
        NbkRefused::NotebookWaits { why } => waits_for(*why, NbkStops::Everything).notice,
        NbkRefused::OwnCardsWait { why } => waits_for(*why, NbkStops::PrivateNotes).notice,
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
        NbkRefused::SearchFirst => notice("A search comes first", "Search the whole notebook, then try again. If this comes again after that, use another server.", SearchAgain),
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
            "What Graffito made is not what you wrote. This is an error in Graffito, not yours.",
            Nothing,
        ),
        NbkRefused::ProgramError => {
            notice("Something went wrong in Graffito", "Nothing was sent. Close Graffito and open it again.", Nothing)
        }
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
            format!("The network does not take it before block {}.", commas(u64::from(height) + 1)),
        ),
        NbkWarn::LockedUntilTime { .. } => own("It has to wait", "The network does not take it before a later time."),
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
    NbkWarning { why, title, text }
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
            ("This note is no longer private", text, &[KeepPrivate, AskForCard, MakePublic])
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
        " It uses the key of an earlier note again: whoever gets that key or opens that note needs only the password to read this one."
    } else {
        " It uses the key of an earlier note again: whoever gets that key or opens that note can read this one too."
    }
}

/// `to`: the names out of the outputs, or the address in short where there is no name.
pub fn what_line(what: &NbkWhat, to: &[String]) -> String {
    let locked = |password: bool| if password { " They need the password too." } else { "" };
    match what {
        NbkWhat::Nothing => String::new(),
        NbkWhat::Public { .. } if to.is_empty() => "Public note. Anyone can read it, forever.".into(),
        NbkWhat::Public { .. } => format!("Public note to {}. Anyone can read it, forever.", names(to)),
        NbkWhat::ToContacts { recipients: _, password, with_earlier_key } => {
            let again = if *with_earlier_key { earlier_key(*password) } else { "" };
            format!("Private note to {}. Only {} can read it.{}{again}", names(to), you_and(to), locked(*password))
        }
        NbkWhat::Myself { password: false } => "Private note to yourself. Only you can read it.".into(),
        NbkWhat::Myself { password: true } => {
            "Private note to yourself. Only you can read it, and only with the password.".into()
        }
        NbkWhat::Card { .. } => "Your contact card. Anyone can read it, forever.".into(),
        NbkWhat::CardHash { .. } => "The fingerprint of your contact card. Anyone can see it, forever.".into(),
        NbkWhat::Payment { .. } if to.is_empty() => "A payment inside your own notebooks.".into(),
        NbkWhat::Payment { .. } => format!("A payment to {}.", names(to)),
        NbkWhat::End => "This closes your notebook. Anyone can see that.".into(),
        NbkWhat::CannotSend { .. } => "This cannot be sent.".into(),
    }
}

/// What strangers learn all the same.
pub fn what_detail(what: &NbkWhat) -> &'static str {
    match what {
        NbkWhat::ToContacts { .. } => {
            "Anyone can still see that this notebook sent something to an address, and when."
        }
        NbkWhat::Myself { .. } => "Anyone can still see that this notebook wrote something, and when.",
        NbkWhat::Public { behind: NbkBehind::CardHash { .. } | NbkBehind::CardPointer { .. } } => {
            "It also names your contact card, for anyone to see."
        }
        NbkWhat::Nothing
        | NbkWhat::Public { behind: NbkBehind::Nothing }
        | NbkWhat::Card { .. }
        | NbkWhat::CardHash { .. }
        | NbkWhat::Payment { .. }
        | NbkWhat::End
        | NbkWhat::CannotSend { .. } => "",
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

/// `name`: of the contact.
pub fn first_note(first: NbkFirstNote, name: &str) -> NbkNotice {
    let NbkFirstNote::Yes { later } = first else {
        return NbkNotice::default();
    };
    let later = later.map_or_else(|| "Later ones cost less.".into(), |n| format!("Later ones cost about {}.", sats(n)));
    let text = format!(
        "The first private note to {name} costs more, because it also carries what {name} needs to read your notes. {later}\n\n\
         Later notes to this contact are cheaper because they reuse one key from your first note. If someone else gets \
         that key or opens that first note, they can read all notes to this contact until the key is renewed."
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
