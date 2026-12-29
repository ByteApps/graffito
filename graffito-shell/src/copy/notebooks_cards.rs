//! The texts of contact cards, contacts, who sent a note, closing a notebook and the bitcoin of all
//! notebooks. One function for each typed fact of `view/nbk_cards.rs`, without a rest arm. A doubt
//! or a warning stands at the BEGINNING of its text. "Another wallet" is another app with the same
//! phrase, and is the only use of that word here.

use super::notebooks::{from_detail, from_line, notice, sats, waits_for, NOT_KNOWN_YET};
use super::notebooks_write::refused as send_refused;
use crate::view::*;

pub const NOT_A_PHRASE: &str = "These eight words are not a recovery phrase.";

pub fn locked() -> NbkNotice {
    notice("Locked", "Unlock to see this.", NbkWayOut::Unlock)
}

fn or_unnamed(name: &str) -> &str {
    if name.is_empty() { "this person" } else { name }
}

// --- the own card ---

pub const MAKE_CARD: &str = "Make a contact card…";
pub const RECORD_AGAIN: &str = "Record it again…";
pub const PUT_ON_BITCOIN: &str = "Put your card on Bitcoin";
pub const PUT_ON_BITCOIN_TEXT: &str = "A short link and a still code. Costs sats.";
pub const LOOK_AT_RESTORED: &str = "These cards were found on the chain. Check each name: somebody with your recovery phrase could have recorded one.";
pub const NOT_MADE_HERE: &str = "You did not make these cards here. Do not share them.";

pub fn own_card_intro(notebook: &str) -> String {
    format!("People who have this card can send you private notes. It is for the notebook “{notebook}”.")
}

/// `parts`: of the code.
pub fn qr_text(parts: usize) -> &'static str {
    match parts {
        0 => "",
        1 => "Let them scan this.",
        _ => "Let them scan this. The code moves, so hold it until their phone has read all of it.",
    }
}

/// `named`: with its name, "Card 2" where it has none. Cards are counted from 1 for the owner.
pub fn restored_line(number: u8, name: &str, sender_proof: bool) -> String {
    let named = if name.is_empty() { format!("Card {}, without a name", u32::from(number) + 1) } else { format!("Card {}, “{name}”", u32::from(number) + 1) };
    let proof = if sender_proof { "with sender proof" } else { "without sender proof" };
    format!("{named}, {proof}")
}

pub fn not_made_here_line(name: &str) -> String {
    if name.is_empty() { "A card without a known name".into() } else { format!("Says “{name}”") }
}

pub fn own_chain(stands: NbkStands, waits: bool) -> String {
    let what = match stands {
        NbkStands::Open => return String::new(),
        NbkStands::Ended => "This notebook was closed. Your contacts need your card again.",
        NbkStands::Broken => "Another app used the newest bitcoin of this notebook. Your contacts need your card again.",
        NbkStands::PassedOn => "Warning: what this notebook sent last gives its place to somebody else. Your contacts could take their notes for yours.",
    };
    let until = if waits { " It is in no block yet, so it can still be replaced." } else { "" };
    format!("{what}{until}")
}

pub fn still_waits(waits: &[NbkStillWaits]) -> NbkNotice {
    let one = |w: &NbkStillWaits| match w {
        NbkStillWaits::CardInABlock => "You can share your card once it is in a block. If something takes its place, it has to be recorded again.",
        NbkStillWaits::PaymentInABlock { .. } => "A payment inside this notebook has to be in a block first.",
    };
    if waits.is_empty() {
        return NbkNotice::default();
    }
    notice("Your card waits for a block", &waits.iter().map(one).collect::<Vec<_>>().join(" "), NbkWayOut::Nothing)
}

pub fn why_record(why: NbkWhyRecord) -> NbkNotice {
    let text = match why {
        NbkWhyRecord::ChainIsNotOpen => "Contacts could not check a note by the present one.",
        NbkWhyRecord::WithoutProof => "The present one lacks the sender proof, although it is on. Somebody else may have recorded it.",
        NbkWhyRecord::CannotName => "Graffito does not know the name on the present one.",
    };
    notice("Your contact card has to be recorded again", text, NbkWayOut::RecordCard)
}

fn fault(why: NbkCardFault) -> &'static str {
    match why {
        NbkCardFault::Length => "It is not a whole card.",
        NbkCardFault::OtherNetwork => "It is for another Bitcoin network.",
        NbkCardFault::PrivacyKey | NbkCardFault::ProofKey => "A key in it is not valid.",
        NbkCardFault::NextCard => "What it says of the next card is not valid.",
        NbkCardFault::Name => "Its name is too long or not on one line.",
    }
}

pub fn no_card(why: &NbkNoCard) -> NbkNotice {
    use NbkWayOut::*;
    match why {
        NbkNoCard::Refused { why: NbkRefused::Locked } => locked(),
        NbkNoCard::Refused { why: NbkRefused::NotEnoughBitcoin } => {
            notice("Not enough bitcoin", "This card costs more than this notebook has.", AddBitcoin)
        }
        NbkNoCard::Refused { why: NbkRefused::NoBitcoin } => {
            notice("No bitcoin yet", "Recording a card costs a small network fee. Add bitcoin to this notebook first.", AddBitcoin)
        }
        NbkNoCard::Refused { why: NbkRefused::NotWhatWasMeant { .. } } => {
            notice("Nothing was sent", "What Graffito made is not the card you asked for. This is an error in Graffito, not yours.", Nothing)
        }
        NbkNoCard::Refused { why } => send_refused(why, ""),
        NbkNoCard::CardsNotKnown { why } => waits_for(*why, NbkStops::PrivateNotes).notice,
        NbkNoCard::GoneCardNotTold => {
            notice("An earlier card may still arrive", "Look at it before you make another one.", Nothing)
        }
        NbkNoCard::ProofSetting => notice("The sender proof has changed", "Look again before you make the card.", TryAgain),
        NbkNoCard::PayAddressFirst { least, .. } => notice(
            "One step comes first",
            &format!("At least {} have to move inside this notebook, or a restore could miss what is sent to the new card. That also costs a network fee.", sats(*least)),
            Nothing,
        ),
        NbkNoCard::PaymentWaits { .. } => {
            notice("Wait for a block", "A payment inside this notebook has to be in a block before the new card.", TryAgain)
        }
        NbkNoCard::Fault { why: NbkCardFault::Name } => {
            notice("This name does not fit", "Use a shorter name on one line.", Nothing)
        }
        NbkNoCard::Fault { why } => notice("The card could not be made", &format!("{} Nothing was sent.", fault(*why)), Nothing),
        NbkNoCard::NoCardYet => notice(
            "No contact card yet",
            "People need your card to send you private notes. Its fingerprint goes on Bitcoin once, which costs a network fee.",
            Nothing,
        ),
        NbkNoCard::RecordFirst { why } => why_record(*why),
        NbkNoCard::NotThisCard => {
            notice("Something went wrong in Graffito", "The card on the chain is not yours. It is not shared.", Nothing)
        }
    }
}

pub fn record_title(which: NbkWhichCard, form: NbkCardForm) -> &'static str {
    match (which, form) {
        (_, NbkCardForm::Whole) => PUT_ON_BITCOIN,
        (NbkWhichCard::Next, NbkCardForm::Hash | NbkCardForm::HashBehindNote) => "New contact card",
        (NbkWhichCard::Again, NbkCardForm::Hash | NbkCardForm::HashBehindNote) => "Record your card again",
    }
}

/// The free ways are free only from here on: a card is recorded once before any of them.
pub fn record_intro(which: NbkWhichCard, form: NbkCardForm) -> &'static str {
    match (which, form) {
        (_, NbkCardForm::Whole) => "Sharing your card by QR code, file or long link stays free. This is extra.",
        (NbkWhichCard::Next, NbkCardForm::Hash | NbkCardForm::HashBehindNote) => {
            "A new card for this notebook. Notes sent to an old one still reach you. Sharing it is free once it is recorded."
        }
        (NbkWhichCard::Again, NbkCardForm::Hash | NbkCardForm::HashBehindNote) => {
            "The same card once more, with the name and the sender proof as they are now."
        }
    }
}

pub fn what_you_get(form: NbkCardForm) -> Vec<String> {
    match form {
        NbkCardForm::Whole => vec![
            "A link of about 80 characters, instead of about 1,860.".into(),
            "A small QR code that stays still, instead of a moving one. Good for a profile or a business card.".into(),
        ],
        NbkCardForm::Hash | NbkCardForm::HashBehindNote => Vec::new(),
    }
}

/// What anyone will see of it.
pub fn record_permanent(form: NbkCardForm, name: &str) -> String {
    match form {
        NbkCardForm::Whole if name.is_empty() => {
            "Your card is then on Bitcoin for anyone to see, forever. It cannot be deleted.".into()
        }
        NbkCardForm::Whole => {
            format!("Your card, with the name “{name}”, is then on Bitcoin for anyone to see, forever. It cannot be deleted.")
        }
        NbkCardForm::Hash | NbkCardForm::HashBehindNote => {
            "Only its fingerprint is then on Bitcoin, forever. The name stays between you and those you give the card to.".into()
        }
    }
}

pub fn record_button(form: NbkCardForm) -> &'static str {
    match form {
        NbkCardForm::Whole => "Publish card…",
        NbkCardForm::Hash | NbkCardForm::HashBehindNote => "Review card…",
    }
}

/// "Costs, once, from “Diary”: about 3,300 sats"
pub fn record_cost(about: Option<u64>, notebook: &str) -> String {
    match about {
        Some(n) => format!("Costs, once, from “{notebook}”: about {}", sats(n)),
        None => format!("Costs a network fee, once, from “{notebook}”. How much is not known yet."),
    }
}

pub fn contacts_see(see: NbkContactsSee) -> String {
    match see {
        NbkContactsSee::FirstCard => "This is your first card. Share it when it is in a block.".into(),
        NbkContactsSee::NothingNew => "Contacts who have your card see nothing new.".into(),
        NbkContactsSee::TakesItsPlace { when_shared: false } => "Contacts who have your card get this one by themselves.".into(),
        NbkContactsSee::TakesItsPlace { when_shared: true } => {
            "Contacts who have your card need this one from you. They do not have to compare the words again.".into()
        }
        NbkContactsSee::Asked { why } => {
            let because = match why {
                NbkWhyAsked::NewContact => "it is new to them",
                NbkWhyAsked::ChainBroken => "another app used the newest bitcoin of this notebook",
                NbkWhyAsked::ChainEnded => "this notebook was closed",
                NbkWhyAsked::OtherChain => "it does not follow from the card they have",
                NbkWhyAsked::WithoutProof => "it has no sender proof, and the card they have has one",
                NbkWhyAsked::NotTheNextCard => "it is not the next one after the card they have",
                NbkWhyAsked::NotTaken { .. } => "their app does not accept it by itself",
            };
            format!("Contacts have to compare the check words again: {because}. Give them this card.")
        }
        NbkContactsSee::NotKnown => "It is not known what contacts see. Expect that they have to compare the check words again.".into(),
    }
}

// --- card settings and questions ---

pub const PROOF: &str = "Lets your contacts check that your private notes are from you.";
pub const NEW_CARD: &str = "Makes a new card for this notebook. Notes sent to the old one still reach you.";
pub const NEW_CARD_BUTTON: &str = "Make a new card…";
/// The owner's words, whole and unchanged.
pub const TURN_OFF_PROOF: &str = "If this phrase is also used in another wallet, someone else’s private notes could show as yours. Your contacts will need a new card from you. Private notes get slightly smaller.";
const SHARED_PHRASE: &str = "If this phrase is also used in another wallet, someone else’s private notes could show as yours.";

/// About turning it on, or recording a card that lacks it.
pub fn proof_cost(about: Option<u64>, per_note: Option<u64>, notebook: &str) -> String {
    match about.zip(per_note) {
        Some((once, more)) => format!(
            "Turning it on costs about {} once, from “{notebook}”, then about {} more per private note. You review it next.",
            sats(once),
            sats(more)
        ),
        None => format!("Turning it on costs a network fee once, from “{notebook}”, and a little more per private note. You review it next."),
    }
}

pub fn card_answer(answer: NbkCardAnswer, ask: NbkCardAsk) -> &'static str {
    match answer {
        NbkCardAnswer::NotNow => "Not now",
        NbkCardAnswer::KeepOn if ask == NbkCardAsk::ProofAfterRestore => "On (recommended)",
        NbkCardAnswer::KeepOn => "Keep it on",
        NbkCardAnswer::TurnOff if ask == NbkCardAsk::ProofAfterRestore => "Turn it off…",
        NbkCardAnswer::TurnOff => "Turn off",
        NbkCardAnswer::AllTheSame => "Go on",
        NbkCardAnswer::ItIsMine => "It is my card",
    }
}

/// `cards`: those that the question is about.
pub fn card_question(ask: NbkCardAsk, notebook: &str, cards: Vec<NbkCard>) -> NbkCardQuestion {
    use NbkCardAnswer::*;
    let (title, text, answers): (String, String, &[NbkCardAnswer]) = match ask {
        NbkCardAsk::Nothing => return NbkCardQuestion::default(),
        NbkCardAsk::TurnOffProof => ("Turn off sender proof?".into(), TURN_OFF_PROOF.into(), &[KeepOn, TurnOff]),
        NbkCardAsk::ProofAfterRestore => (
            format!("Sender proof is on for “{notebook}”"),
            format!("Graffito cannot know whether you had turned it off before. {PROOF} {SHARED_PHRASE}"),
            &[KeepOn, TurnOff],
        ),
        NbkCardAsk::GoneCards => (
            "An earlier card may still arrive".into(),
            "These cards are not on the chain any more. If one arrives after you make a new card, your contacts could get two cards with one number.".into(),
            &[NotNow, AllTheSame],
        ),
        NbkCardAsk::FoundCard => (
            "Is this your card?".into(),
            "It was not made on this device. It was found on the chain, and somebody with your recovery phrase could have recorded it. Check the name and the sender proof before you share it.".into(),
            &[NotNow, ItIsMine],
        ),
    };
    let answers = answers.iter().map(|a| NbkCardAnswerButton { answer: *a, label: card_answer(*a, ask).into() }).collect();
    NbkCardQuestion { ask, title, text, cards, answers }
}

// --- somebody else's card ---

pub const ADD_CONTACT: &str = "Add contact";
pub const DONT_ADD: &str = "Don’t add";
pub const DO_THEY_MATCH: &str = "Do the words match?";
pub const NAME_ON_CARD: &str = "The name written on the card. You can change it.";

pub fn no_contacts() -> NbkNotice {
    notice("No contacts yet", "Ask somebody for their contact card. With it you can send private notes to them.", NbkWayOut::Nothing)
}

/// Whom to ask, before the words are shown.
pub fn compare_with(name: &str) -> String {
    let who = or_unnamed(name);
    format!("Ask {who} for the check words on their card, in person or by phone. Compare them with these:")
}

/// `known`: there is a contact of this name already.
pub fn words_detail(name: &str, known: bool) -> String {
    let who = or_unnamed(name);
    if known {
        return "If they are different, do not add this card.".into();
    }
    format!("If they are different, go back. This card is not from {who}.\n\nA card alone does not show who a person is. Comparing the words does more than the name can.")
}

pub fn without_comparing(name: &str) -> String {
    format!("Notes from {} will then show “Words not compared”. You can compare later.", or_unnamed(name))
}

pub fn add_label(add: NbkAddAs, known: bool, new: bool) -> &'static str {
    match add {
        NbkAddAs::WordsMatch if !new => "Words match, use this card",
        NbkAddAs::WordsMatch if known => "Words match, add as second contact",
        NbkAddAs::WordsMatch => "Words match, add contact",
        NbkAddAs::WithoutComparing if !new => "Use it without comparing",
        NbkAddAs::WithoutComparing => "Add without comparing",
    }
}

pub fn same_name(name: &str) -> String {
    format!("This card is for a different notebook. It may be {name}’s, or someone else using the name. Your contact {name} stays as it is.")
}

/// "Ana 2": the first number that no contact has.
pub fn second_name(name: &str, taken: &[String]) -> String {
    if !taken.iter().any(|t| t == name) {
        return name.into();
    }
    (2..).map(|n| format!("{name} {n}")).find(|n| !taken.contains(n)).unwrap_or_default()
}

/// Why it is asked for a contact who is there already. `other`: of `NbkNotTaken`.
pub fn why_asked(why: NbkWhyAsked, name: &str, other: &str) -> String {
    let found = match why {
        NbkWhyAsked::NewContact => return String::new(),
        NbkWhyAsked::ChainBroken => format!("The server shows that another app used the notebook of {name}."),
        NbkWhyAsked::ChainEnded => format!("The server shows that {name} closed the notebook."),
        NbkWhyAsked::OtherChain => format!("The server does not show that this card comes from the notebook of {name}."),
        NbkWhyAsked::WithoutProof => format!("This card has no sender proof, and the one you have of {name} has it."),
        NbkWhyAsked::NotTheNextCard => format!("This is not the next card after the one you have of {name}."),
        NbkWhyAsked::NotTaken { why } => return not_taken(Some(why), name, other).text,
    };
    format!("{found} Compare the words again before you use it.")
}

pub fn same_keys() -> &'static str {
    "It has the same keys as the card you have. That does not show who recorded it."
}

/// `None`: it is not known any more why. Never which of two contacts is the copy.
pub fn not_taken(why: Option<NbkNotTaken>, name: &str, other: &str) -> NbkNotice {
    let because = match why {
        Some(NbkNotTaken::Ours) => "it has something of your own card".to_string(),
        Some(NbkNotTaken::OfContact { .. }) => format!(
            "it has something of the card of {}. One of the two has copied the other, or both are the same notebook. Graffito can’t say which",
            or_unnamed(other)
        ),
        Some(NbkNotTaken::NamedBy { .. }) => format!(
            "the card of {} names the same next card. One of the two has copied the other, or both are the same notebook. Graffito can’t say which",
            or_unnamed(other)
        ),
        Some(NbkNotTaken::OldKeys) => "it has something of an older card".into(),
        Some(NbkNotTaken::StoppedBefore) | None => "one was not accepted before".into(),
    };
    let text = format!("The next card of {name} was not accepted: {because}. The card you have stays in use, and nothing new is taken over until you accept a card yourself.");
    notice("New cards are not taken over", &text, NbkWayOut::Nothing)
}

pub fn not_accepted(why: NbkNotAccepted) -> NbkNotice {
    use NbkWayOut::{Nothing, TryAgain};
    let no = |text: &str| notice("This card cannot be used", text, Nothing);
    match why {
        NbkNotAccepted::Unreadable => no("It is not a contact card, or part of it is missing. Copy or scan all of it."),
        NbkNotAccepted::Fault { why } => no(fault(why)),
        NbkNotAccepted::NotThatTransaction => no("It does not belong to the transaction that it names."),
        NbkNotAccepted::NotRecorded => no("The transaction that it names has another card or none."),
        NbkNotAccepted::NotSigned => no("Its transaction is not signed as it has to be. Another server may give another answer."),
        NbkNotAccepted::OwnAddress => no("It has something of your own card and is not yours. Do not trust whoever sent it."),
        NbkNotAccepted::Unfinished { why } => {
            let text = match why {
                NbkUnfinished::NotFound => "The server does not have its transaction.",
                NbkUnfinished::NoAnswer => "The server did not answer.",
                NbkUnfinished::WrongAnswer => "The server gave a wrong answer.",
                NbkUnfinished::WaitsForABlock => "A card can be added only when it is in a block. This one waits for one.",
                NbkUnfinished::ChainNotChecked => "There is more to check. Try again to go on.",
                NbkUnfinished::ChainWaits => "Something of the notebook it comes from waits for a block.",
                NbkUnfinished::ServerContradictsItself => "The server’s answers do not fit together.",
            };
            notice("Not checked yet", text, TryAgain)
        }
        NbkNotAccepted::WrongContact | NbkNotAccepted::MixedUp => {
            notice("Something went wrong in Graffito", "No card was added. Close Graffito and open it again.", Nothing)
        }
    }
}

/// Title and text of the page. The rest of `Asks` stands beside the words.
pub fn looked(what: &NbkLooked, same_name: Option<&str>) -> (String, String) {
    let one = |title: &str, text: &str| (title.to_string(), text.to_string());
    match what {
        NbkLooked::NotAsked => one(ADD_CONTACT, "Paste a contact card or its link, scan its code, or open a file."),
        NbkLooked::Looking => one("Looking at the card", "The server is asked for its transaction."),
        NbkLooked::YourOwn => one("This is your own card", "It is a card of this notebook."),
        NbkLooked::AlreadyHeld { person, in_use: true } => {
            ("You have this card already".into(), format!("It is the card of {}.", person.name))
        }
        NbkLooked::AlreadyHeld { person, in_use: false } => {
            ("This is an old card".into(), format!("{} has a newer one, and that stays in use.", person.name))
        }
        NbkLooked::OfContact { person } => (
            "This card cannot be told from another one".into(),
            format!(
                "It has something of the card of {}. One of the two has copied the other, or both are the same notebook. Graffito can’t say which. If you remove {}, you can look at this card again.",
                person.name, person.name
            ),
        ),
        NbkLooked::Takes { person } => {
            ("A new card".into(), format!("It is the next card of {}. You do not have to compare the words again.", person.name))
        }
        NbkLooked::Asks => match same_name {
            Some(name) => ("You already have a contact with this name".into(), self::same_name(name)),
            None => one(ADD_CONTACT, "You received a contact card."),
        },
        NbkLooked::NotAccepted { .. } => (String::new(), String::new()),
        NbkLooked::LookAgain => one("Your contacts have changed", "Look at the card again."),
    }
}

// --- contacts ---

pub const COMPARE_WORDS: &str = "Compare words";
pub const REMOVE_CONTACT: &str = "Remove contact";
pub const LOOK_AT_NEW_CARD: &str = "Add their new card…";

pub fn compared(compared: NbkCompared, name: &str) -> String {
    match compared {
        NbkCompared::NoContact => String::new(),
        NbkCompared::NotCompared => {
            format!("Words not compared. You added the card of {name} without checking that it is really from {name}.")
        }
        NbkCompared::Compared => format!("You compared the check words with {name}."),
    }
}

pub fn contact_chain(chain: NbkContactChain) -> &'static str {
    match chain {
        NbkContactChain::NotChecked => "Not checked yet.",
        NbkContactChain::Checked => "",
        NbkContactChain::Waiting => "Something of this notebook waits for a block.",
        NbkContactChain::NotRecorded => "The card is not in its transaction. Ask for the card again.",
        NbkContactChain::ServerContradictsItself => "Not checked. The server’s answers do not fit together.",
        NbkContactChain::Broken => "New notes from this notebook cannot be checked. Ask for the new card.",
        NbkContactChain::Ended => "This notebook was closed. Ask for the card of another one.",
    }
}

/// The most pressing one.
pub fn contact_line(compared: NbkCompared, chain: NbkContactChain, stopped: bool) -> String {
    if stopped {
        return "New cards are not taken over".into();
    }
    match (chain, compared) {
        (NbkContactChain::Broken | NbkContactChain::NotRecorded, _) => "Ask for the new card".into(),
        (NbkContactChain::Ended, _) => "This notebook was closed".into(),
        (_, NbkCompared::NotCompared) => "Words not compared".into(),
        (_, NbkCompared::Compared | NbkCompared::NoContact) => String::new(),
    }
}

pub fn proposed_name(proposed: &str) -> String {
    format!("The newest card says “{proposed}”. The name here stays until you change it.")
}

pub fn if_different(name: &str) -> String {
    format!("If they are different, this card is not from {name}. Remove the contact and ask {name} for the card again. Private notes you already sent to this card can be read by whoever made it.")
}

pub fn words_said(said: NbkWordsSaid) -> &'static str {
    match said {
        NbkWordsSaid::Match => "Words match",
        NbkWordsSaid::Differ => "Words are different: remove contact",
    }
}

pub fn contact_question(ask: NbkContactAsk, name: &str) -> NbkContactQuestion {
    let (title, text) = match ask {
        NbkContactAsk::Nothing => return NbkContactQuestion::default(),
        NbkContactAsk::Remove => ("Remove this contact?", format!("Notes stay. New notes from {name} are then from an unknown sender, and private notes to {name} need the card again.")),
        NbkContactAsk::WordsDiffer => ("The words are different", if_different(name)),
    };
    let answers = [NbkContactAnswer::NotNow, NbkContactAnswer::Remove]
        .map(|answer| NbkContactAnswerButton { answer, label: contact_answer(answer).into() })
        .to_vec();
    NbkContactQuestion { ask, title: title.into(), text, answers }
}

pub fn contact_answer(answer: NbkContactAnswer) -> &'static str {
    match answer {
        NbkContactAnswer::NotNow => "Not now",
        NbkContactAnswer::Remove => REMOVE_CONTACT,
    }
}

// --- who sent a note ---

pub const WHO_SENT: &str = "Who sent this note?";
pub const ONLY_THIS_NOTE: &str = "Only this note is marked. The app cannot check your choice.";
pub const SENT_FROM: &str = "Sent from this address";

pub fn mark_button(mark: NbkMark) -> &'static str {
    match mark {
        NbkMark::Nothing => "",
        NbkMark::Verify => "Mark as verified",
        NbkMark::Pick => "Mark who sent it…",
        NbkMark::Undo => "Undo",
    }
}

/// Only for a note that a contact sent, proven or waiting for a block.
pub fn compare_button(note: &NbkNote, compared: NbkCompared) -> &'static str {
    match (&note.from, compared) {
        (NbkFrom::Contact { .. }, NbkCompared::NotCompared) => COMPARE_WORDS,
        (NbkFrom::Contact { .. }, NbkCompared::NoContact | NbkCompared::Compared) => "",
        (NbkFrom::Unknown | NbkFrom::Myself | NbkFrom::NotebookOf { .. } | NbkFrom::SaysItIsFrom { .. } | NbkFrom::NotOpen { .. }, _) => "",
    }
}

/// Title and text over the note. A title that confirms comes only from `NbkNote::proven`; every
/// other one begins with the doubt, and its text too.
pub fn sender(note: &NbkNote, compared: NbkCompared) -> (String, String) {
    let detail = from_detail(&note.from, note.not_sure, &note.by_you);
    let with = |text: String| if detail.is_empty() { text } else { format!("{detail} {text}").trim_end().to_string() };
    let own = |title: &str, text: String| (title.to_string(), text);
    let person = match &note.from {
        NbkFrom::Myself => return own("You", String::new()),
        NbkFrom::NotOpen { .. } => return own("Not open yet", with("Open the note to see what it says of its sender.".into())),
        NbkFrom::Unknown => None,
        NbkFrom::Contact { person, .. } | NbkFrom::NotebookOf { person } | NbkFrom::SaysItIsFrom { person } => Some(person),
    };
    if note.proven {
        let name = person.map_or("", |p| p.name.as_str());
        return match compared {
            NbkCompared::Compared => own("Sender confirmed", with(format!("Sent from the notebook on the card of {name}. You compared its check words."))),
            NbkCompared::NotCompared | NbkCompared::NoContact => {
                own("Words not compared", with(format!("Sent from the notebook on the card of {name}. You have not checked that this card is really from {name}.")))
            }
        };
    }
    match (&note.by_you, person) {
        (NbkByYou::Picked { person }, _) => {
            own("Verified by you", format!("The app could not confirm it. You marked this note as from {}.", person.name))
        }
        (NbkByYou::Verified, Some(_)) => own("Verified by you", "The app itself could not confirm it. You marked this note.".into()),
        (NbkByYou::Nothing | NbkByYou::Verified, None) => {
            let what = match note.kind {
                NbkKind::Private { .. } | NbkKind::Card | NbkKind::End | NbkKind::CannotRead => "This note does not show who wrote it.",
                NbkKind::Public => "This public note does not say who wrote it.",
            };
            own("Unknown sender", with(format!("{what} If you think you know, ask that person another way before you trust it.")))
        }
        (NbkByYou::Nothing, Some(person)) => {
            let name = &person.name;
            let title = from_line(&note.from, note.not_sure, &note.by_you);
            (title, with(format!("We can’t confirm this is from {name}. Ask {name} another way before you trust it.")))
        }
    }
}

pub fn address_note(proven: bool) -> &'static str {
    if proven {
        "Notebooks use a new address each time. To reply, write to the contact instead of paying this address."
    } else {
        "An address doesn’t show who someone is."
    }
}

/// Text and button.
pub fn card_behind(behind: NbkCardBehind) -> (&'static str, &'static str) {
    const LOOK: &str = "Look at this card";
    match behind {
        NbkCardBehind::NotAsked => ("", ""),
        NbkCardBehind::SameNotebook => ("Not a contact of yours. The notebook with this card signed the note. Compare the check words to learn whose it is.", LOOK),
        NbkCardBehind::Hint => ("Not proven. The server led to a card, but nothing shows that the note belongs to it.", LOOK),
        NbkCardBehind::OnlyTheHash => ("Not known. There is a card, and only its owner can show it.", ""),
        NbkCardBehind::NoCard => ("Not known. The notebook that sent it has no card.", ""),
        NbkCardBehind::NotChecked => ("Not checked. Something is missing, or it is too far back.", ""),
    }
}

pub fn write_to(name: &str) -> String {
    format!("Write to {name}")
}

// --- closing ---

pub const CLOSE_INTRO: &str = "Its bitcoin moves out and the notebook is closed. Your notes stay on Bitcoin, and you can still read them.";
pub const CLOSE_CONTACTS: &str = "Your contacts will see that this notebook was closed. To get private notes again, give them the card of another notebook.";
pub const CLOSE_ARRIVING: &str = "Bitcoin that arrives while you close it stays in this notebook.";
pub const CLOSE_SMALL: &str = "Moving them now would cost more than they hold. They stay yours, and you can move them when fees are lower.";
pub const REVIEW: &str = "Review";

pub fn close_title(name: &str) -> String {
    format!("Close “{name}”?")
}

/// What transactions that wait hold. `None`: nothing.
pub fn close_waiting(held: Option<u64>) -> String {
    held.map_or_else(String::new, |n| {
        format!("{} are tied up in something that waits for a block. Closing does not wait for them. If it never gets into a block, they are back in this notebook.", sats(n))
    })
}

/// "2 small coins · 588 sats". `coins`: without those that a waiting transaction uses.
pub fn close_stays(coins: usize, sum: u64) -> String {
    match coins {
        0 => String::new(),
        1 => format!("Stays behind: 1 coin · {}", sats(sum)),
        n => format!("Stays behind: {n} coins · {}", sats(sum)),
    }
}

pub fn close_refused(why: &NbkRefused) -> NbkNotice {
    use NbkWayOut::Nothing;
    match why {
        NbkRefused::Locked => locked(),
        NbkRefused::NobodyChosen => notice("", "Choose where the bitcoin goes.", Nothing),
        NbkRefused::Recipients => notice("This address cannot be paid", "Check that all of it is there, and that it is for this Bitcoin network.", Nothing),
        NbkRefused::NoBitcoin | NbkRefused::NotEnoughBitcoin | NbkRefused::BitcoinNotReady => notice(
            "This notebook cannot be closed now",
            "Its bitcoin does not cover the network fee, or it waits for a block. Try again later, or when fees are lower.",
            NbkWayOut::TryAgain,
        ),
        NbkRefused::WaitForABlock => notice(
            "Wait for a block",
            "Something this notebook sent has to be in a block before it can be closed. That can take a while.",
            NbkWayOut::TryAgain,
        ),
        NbkRefused::NotWhatWasMeant { .. } => notice(
            "Nothing was sent",
            "What Graffito made is not what you asked for. This is an error in Graffito, not yours.",
            Nothing,
        ),
        other => send_refused(other, ""),
    }
}

pub fn sum_line(sum: NbkSum, known: Option<u64>) -> NbkSumLine {
    let label = match sum {
        NbkSum::InNotebook => "In this notebook",
        NbkSum::NetworkFee => "Network fee",
        NbkSum::StaysBehind => "Stays behind",
        NbkSum::Arrives => "Arrives",
        NbkSum::FromReceived => "From received notes",
        NbkSum::AddedToTheRest => "Added to the rest",
    };
    NbkSumLine { sum, label: label.into(), amount: known.map_or_else(|| NOT_KNOWN_YET.into(), sats) }
}

// --- the review of what is no note ---

/// Empty: that is not sent from this page. `with_card`: the bytes have an own card in them, also
/// behind a public text.
pub fn step_button(what: &NbkWhat, after: NbkAfter, with_card: bool) -> &'static str {
    match what {
        NbkWhat::Card { .. } => "Publish card",
        NbkWhat::CardHash { .. } => "Record card",
        NbkWhat::Public { behind: NbkBehind::CardHash { .. } } if with_card => "Publish note and record card",
        NbkWhat::End => "Close notebook",
        NbkWhat::Payment { .. } if is_a_step(after) => "Move bitcoin",
        // A payment to somebody has no page yet, and a note has its own.
        NbkWhat::Payment { .. }
        | NbkWhat::Nothing
        | NbkWhat::Public { .. }
        | NbkWhat::ToContacts { .. }
        | NbkWhat::Myself { .. }
        | NbkWhat::CannotSend { .. } => "",
    }
}

pub fn arrives_line(n: u64) -> String {
    format!("Arrives: {}", sats(n))
}

// --- the bitcoin of all notebooks ---

pub fn total_line(total: Option<u64>) -> String {
    format!("All notebooks: {}", total.map_or_else(|| NOT_KNOWN_YET.into(), sats))
}

pub fn not_known_text(notebooks: u32) -> String {
    match notebooks {
        0 => String::new(),
        1 => "1 notebook was not searched yet.".into(),
        n => format!("{n} notebooks were not searched yet."),
    }
}

// --- the sats that came with notes ---

pub const RECEIVED_WARNING: &str = "Moving them shows everyone that these addresses belong to the same person.";
pub const RECEIVED_CARD: &str = "Your contacts then need your new card. Old notes stay readable.";
const RECEIVED_LATER: &str = "The sats stay yours and are counted in this notebook. You can move them later, when there are more or fees are lower.";

pub fn received(state: NbkReceived, notebook: &str, notes: Option<u32>, sum: Option<u64>) -> (&'static str, String) {
    let came = match notes.zip(sum) {
        Some((1, n)) => format!("1 note you received in “{notebook}” came with {}.", sats(n)),
        Some((many, n)) => format!("{many} notes you received in “{notebook}” came with {} together.", sats(n)),
        None => format!("How many sats came with notes in “{notebook}” is not known yet."),
    };
    match state {
        NbkReceived::NotAsked => ("", String::new()),
        NbkReceived::CanMove { .. } => {
            ("Move the sats from received notes?", format!("{came} You can move them in with the rest of its bitcoin."))
        }
        NbkReceived::TooSmall => ("Too small to move now", format!("{came} Moving so little would cost most of it or more.")),
        NbkReceived::Nothing => ("Nothing to move", format!("No sats lie on the contact card of “{notebook}”.")),
        NbkReceived::Refused => ("", String::new()),
    }
}

pub fn received_detail(state: NbkReceived) -> &'static str {
    match state {
        NbkReceived::CanMove { .. } => RECEIVED_CARD,
        NbkReceived::TooSmall => RECEIVED_LATER,
        NbkReceived::NotAsked | NbkReceived::Nothing | NbkReceived::Refused => "",
    }
}

/// The button that goes on, and the one that leaves.
pub fn received_buttons(state: NbkReceived) -> (&'static str, &'static str) {
    match state {
        NbkReceived::CanMove { .. } => ("Move and make a new card", "Not now"),
        NbkReceived::NotAsked | NbkReceived::TooSmall | NbkReceived::Nothing | NbkReceived::Refused => ("", "OK"),
    }
}

// --- the page with the recovery phrase ---

pub fn phrase_line(fact: NbkPhraseFact) -> NbkPhraseLine {
    let (title, text) = match fact {
        NbkPhraseFact::OnlyInGraffito => (
            "Use this phrase only in Graffito.",
            "Another wallet using it could move your bitcoin or write notes as you.",
        ),
        NbkPhraseFact::OnlyWayBack => ("All the words, in order, on paper.", "They are the only way back."),
    };
    NbkPhraseLine { fact, title: title.into(), text: text.into() }
}
