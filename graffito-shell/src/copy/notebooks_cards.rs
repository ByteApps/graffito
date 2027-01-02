//! The texts of contact cards, contacts, who sent a note, closing a notebook and the bitcoin of all
//! notebooks. One function for each typed fact of `view/nbk_cards.rs`, without a rest arm. A doubt
//! or a warning stands at the BEGINNING of its text. "Another wallet" is another app with the same
//! phrase, and is the only use of that word here.

use super::notebooks::{checked_when_open, from_line, name_server, notice, sats, stays_closed, waits_for, NOT_KNOWN_YET, PICKED};
use super::commas;
use super::notebooks_write::{check_again, question, refused as send_refused, waits_short, CHECK_AGAIN};
use crate::view::*;

pub const NOT_A_PHRASE: &str = "These eight words are not a recovery phrase.";

/// The import screen, when eight words were pasted or scanned, or the field was left with them.
/// They may also be the first eight of a phrase.
pub const IMPORT_HAS_CHECK_WORDS: &str =
    "Eight words are not a whole recovery phrase. They may be the check words of a contact card.";

pub fn locked() -> NbkNotice {
    notice("Locked", "Unlock to see this.", NbkWayOut::Unlock)
}

/// The contacts are not there: why.
pub fn contacts_not_read(why: NbkNotReadable) -> NbkNotice {
    let text = match why {
        NbkNotReadable::Opening => return NbkNotice::default(),
        NbkNotReadable::Locked => return locked(),
        NbkNotReadable::NewerApp => "A newer version of Graffito saved them. Update Graffito to use them.",
        NbkNotReadable::FileMissing | NbkNotReadable::FileSetAside => {
            "Their file is damaged and was put aside. Ask your contacts for their cards again, and compare the words."
        }
        NbkNotReadable::DiskRefused => "This device did not read or save them. Nothing was changed. Try again.",
    };
    notice("Your contacts are not there", text, NbkWayOut::Nothing)
}

/// A card is checked with a notebook, and there is none.
pub fn no_notebook_yet() -> NbkNotice {
    notice("No notebook yet", "Make a notebook first. Then you can add contacts.", NbkWayOut::Nothing)
}

pub fn name_refused() -> NbkNotice {
    notice("This name does not fit", "Use a name of at most 40 characters on one line.", NbkWayOut::Nothing)
}

/// For a new name of a contact. Never which of the two is meant.
pub fn name_of_another(name: &str) -> NbkNotice {
    let text = format!("You already have a contact named {name}. With the same name you could write to the wrong one.");
    notice("Another contact has this name", &text, NbkWayOut::Nothing)
}

/// "It is my card" did not get into the file of the contacts, so the card is not shared.
pub fn answer_not_saved(why: NbkNotReadable) -> NbkNotice {
    let text = match why {
        NbkNotReadable::Opening => return NbkNotice::default(),
        NbkNotReadable::Locked => return locked(),
        NbkNotReadable::NewerApp => "A newer version of Graffito saved what this belongs to. Update Graffito, then answer again.",
        NbkNotReadable::FileMissing | NbkNotReadable::FileSetAside | NbkNotReadable::DiskRefused => {
            "This device did not save it. Your card is not shared yet. Answer again."
        }
    };
    notice("Your answer was not saved", text, NbkWayOut::Nothing)
}

pub const CARD_NOT_SAVED: &str = "The card was not saved as a file.";
pub const PREPARING: &str = "Preparing…";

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
        NbkStands::Ended => "The server shows this notebook as closed. Your contacts need your card again.",
        NbkStands::Broken => "The server shows that another app used the newest bitcoin of this notebook. Your contacts need your card again.",
        NbkStands::PassedOn => "Warning: the server shows that what this notebook sent last gives its place to somebody else. Your contacts could take their notes for yours.",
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

/// The pages that ask for a transaction which is no note.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Card,
    Closing,
    Moving,
}

/// A reason of another page. It cannot come up here, so it is said as what it would be.
fn does_not_fit() -> NbkNotice {
    let text = "It gave a reason that does not belong to this page. Nothing was sent. Close Graffito and open it again.";
    notice("Something went wrong in Graffito", text, NbkWayOut::Nothing)
}

/// Why a card, the end of a notebook or a move inside of it was not made. The page of writing has
/// its own texts: only those that say nothing of a note are used from there, each by its name.
fn refused_on(page: Page, why: &NbkRefused) -> NbkNotice {
    use NbkWayOut::{AddBitcoin, Nothing, TryAgain};
    use Page::*;
    let too_little = |of_a_card: NbkNotice| match page {
        Card => of_a_card,
        Closing => notice(
            "This notebook cannot be closed now",
            "Its bitcoin does not cover the network fee, or it waits for a block. Try again later, or when fees are lower.",
            TryAgain,
        ),
        Moving => notice(
            "The sats cannot be moved now",
            "They do not cover the network fee, or they wait for a block. Try again later, or when fees are lower.",
            TryAgain,
        ),
    };
    // These open something on other pages. On the two that move bitcoin they would do nothing.
    let elsewhere = |said: NbkNotice| match said.way_out {
        NbkWayOut::LookAtLost | NbkWayOut::NameCard | NbkWayOut::RecordCard if page != Card => {
            NbkNotice { button: String::new(), way_out: Nothing, ..said }
        }
        _ => said,
    };
    match why {
        NbkRefused::Locked => locked(),
        NbkRefused::EmptyMailboxFirst if page == Card => notice(
            "One step comes first",
            "Before you make a new card, the sats that came with notes have to move inside this notebook. That costs a network fee.",
            Nothing,
        ),
        NbkRefused::EmptyMailboxFirst
        | NbkRefused::NoMoreCards
        | NbkRefused::SearchFirst
        | NbkRefused::JoinFirst
        | NbkRefused::ServerMissing
        | NbkRefused::TooFarBack
        | NbkRefused::NotSigned
        | NbkRefused::ProgramError => send_refused(why, ""),
        // The field for it is on the page of the notebook.
        NbkRefused::NotebookWaits { why: NbkWhy::CardNameNeeded } | NbkRefused::OwnCardsWait { why: NbkWhy::CardNameNeeded } if page == Closing => notice(
            "This notebook cannot be closed yet",
            "Graffito could not find the name on your contact card. Go back to the notebook and type it there, or make a new card.",
            Nothing,
        ),
        NbkRefused::NotebookWaits { why } => elsewhere(check_again(*why, waits_for(*why, NbkStops::Everything).notice)),
        NbkRefused::OwnCardsWait { why } => elsewhere(check_again(*why, waits_for(*why, NbkStops::PrivateNotes).notice)),
        NbkRefused::RecordCardFirst => elsewhere(why_record(NbkWhyRecord::ChainIsNotOpen)),
        NbkRefused::LookAgain => {
            let text = match page {
                Card => "Look again before you make the card.",
                Closing => "Look again before you close it.",
                Moving => "Look again before you move anything.",
            };
            notice("This notebook has changed", text, TryAgain)
        }
        NbkRefused::PayToNotebookFirst => notice(
            "One step comes first",
            "Your bitcoin has to move inside this notebook, which costs a network fee.",
            Nothing,
        ),
        NbkRefused::WaitForABlock => match page {
            Closing => notice(
                "Wait for a block",
                "Something this notebook sent has to be in a block before it can be closed. That can take a while.",
                TryAgain,
            ),
            Card | Moving => send_refused(why, ""),
        },
        NbkRefused::NoBitcoin => too_little(notice(
            "No bitcoin yet",
            "Recording a card costs a small network fee. Add bitcoin to this notebook first.",
            AddBitcoin,
        )),
        NbkRefused::NotEnoughBitcoin => {
            too_little(notice("Not enough bitcoin", "This card costs more than this notebook has.", AddBitcoin))
        }
        // The newest bitcoin lies on the card: `BuildError::NewestCoin`.
        NbkRefused::BitcoinNotReady if page == Moving => notice(
            "The sats cannot be moved yet",
            "The newest bitcoin of this notebook lies on your contact card. The next thing you send from this notebook moves it on.",
            Nothing,
        ),
        NbkRefused::BitcoinNotReady => too_little(send_refused(why, "")),
        NbkRefused::NobodyChosen => match page {
            Closing => notice("", "Choose where the bitcoin goes.", Nothing),
            Card | Moving => does_not_fit(),
        },
        NbkRefused::Recipients | NbkRefused::OtherNetwork => match page {
            Closing => notice(
                "This address cannot be used",
                "Check that all of it is there, and that it is for this Bitcoin network. It cannot be an address of this notebook. To use another notebook of yours, choose it above.",
                Nothing,
            ),
            Card | Moving => does_not_fit(),
        },
        NbkRefused::AmountsTooHigh => {
            let text = "The server shows amounts that cannot be right. Nothing was sent. Look again, or use another server.";
            notice("The sats do not add up", text, TryAgain)
        }
        NbkRefused::TooLarge => {
            notice("Too large", "The network does not pass on a transaction of this size. Nothing was sent.", Nothing)
        }
        NbkRefused::NoRandomNumbers => {
            notice("This device gave no random numbers", "Without them nothing can be signed. Nothing was sent.", Nothing)
        }
        NbkRefused::NotWhatWasMeant { .. } => {
            let text = match page {
                Card => "What Graffito made is not the card you asked for. This is an error in Graffito, not yours.",
                Closing | Moving => "What Graffito made is not what you asked for. This is an error in Graffito, not yours.",
            };
            notice("Nothing was sent", text, Nothing)
        }
        // Of a text, a password, a recipient or a higher fee: these pages have none.
        NbkRefused::TextEmpty
        | NbkRefused::TextNotAllowed
        | NbkRefused::TextTooLong
        | NbkRefused::PasswordEmpty | NbkRefused::PasswordsDiffer
        | NbkRefused::NoContactCard { .. }
        | NbkRefused::TooLittle { .. }
        | NbkRefused::NotEnoughMemory
        | NbkRefused::NotTheNewest
        | NbkRefused::InABlock
        | NbkRefused::NotFromHere
        | NbkRefused::FeeTooLow { .. }
        | NbkRefused::NotReplaceable => does_not_fit(),
    }
}

/// For the sats that came with notes.
pub fn move_refused(why: &NbkRefused) -> NbkNotice {
    refused_on(Page::Moving, why)
}

pub fn no_card(why: &NbkNoCard) -> NbkNotice {
    use NbkWayOut::{Nothing, TryAgain};
    match why {
        NbkNoCard::Refused { why } => refused_on(Page::Card, why),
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
            "Contacts who have your card need this one from you. Their app then takes it without asking.".into()
        }
        NbkContactsSee::Asked { why } => {
            let because = match why {
                NbkWhyAsked::NewContact => "it is new to them",
                NbkWhyAsked::ChainBroken => "the server shows that another app used the newest bitcoin of this notebook",
                NbkWhyAsked::ChainEnded => "the server shows this notebook as closed",
                NbkWhyAsked::OtherChain => "it does not follow from the card they have",
                NbkWhyAsked::WithoutProof => "it has no sender proof, and the card they have has one",
                NbkWhyAsked::NotTheNextCard => "it is not the next one after the card they have",
                NbkWhyAsked::NotTaken { .. } => "their app does not accept it by itself",
            };
            format!("Contacts have to compare the check words: {because}. Give them this card.")
        }
        NbkContactsSee::NotKnown => "It is not known what contacts see. Expect that they have to compare the check words.".into(),
    }
}

// --- card settings and questions ---

/// Under the switch "Sender proof".
pub const PROOF: &str = "Lets your contacts check that your private notes are from you.";
/// The same where nothing beside it says what it is about.
const PROOF_ALONE: &str = "Sender proof lets your contacts check that your private notes are from you.";
/// Opens the page of the sats that came with notes, where the next card has to wait for them.
pub const MOVE_RECEIVED: &str = "Move received sats…";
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
            format!("Graffito cannot know whether you had turned it off before. {PROOF_ALONE} {SHARED_PHRASE}"),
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
pub const BACK_TO_NOTE: &str = "Back to note";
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

/// The same for a second contact of one name: the name would say the wrong one.
pub const SECOND_WITHOUT_COMPARING: &str = "Notes from this contact will then show “Words not compared”. You can compare later.";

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

/// Why it is asked for a contact who is there already. `other`: of `NbkNotTaken`. The server is named
/// here, before the names of people are in the text.
pub fn why_asked(why: NbkWhyAsked, name: &str, other: &str, own_node: bool) -> String {
    let server = name_server("The server", own_node);
    let found = match why {
        NbkWhyAsked::NewContact => return String::new(),
        NbkWhyAsked::ChainBroken => format!("Another app seems to have used the notebook of {name}."),
        NbkWhyAsked::ChainEnded => format!("{server} shows that {name} closed the notebook."),
        NbkWhyAsked::OtherChain => format!("{server} does not show that this card comes from the notebook of {name}."),
        NbkWhyAsked::WithoutProof => format!("This card has no sender proof, and the one you have of {name} has it."),
        NbkWhyAsked::NotTheNextCard => format!("This is not the next card after the one you have of {name}."),
        NbkWhyAsked::NotTaken { why } => return not_taken(Some(why), name, other).text,
    };
    format!("{found} Compare the words before you use it.")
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
    notice("Their next card was not accepted", &text, NbkWayOut::Nothing)
}

/// Nothing failed: the same card is checked once more.
fn not_checked_yet(text: &str) -> NbkNotice {
    NbkNotice { button: CHECK_AGAIN.into(), ..notice("Not checked yet", text, NbkWayOut::TryAgain) }
}

pub fn not_accepted(why: NbkNotAccepted) -> NbkNotice {
    use NbkWayOut::Nothing;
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
                NbkUnfinished::ChainNotChecked => "There is more to check. Check again to go on.",
                NbkUnfinished::ChainWaits => "Something of the notebook it comes from waits for a block.",
                NbkUnfinished::ServerContradictsItself => "The server’s answers do not fit together.",
            };
            not_checked_yet(text)
        }
        NbkNotAccepted::WrongContact | NbkNotAccepted::MixedUp => {
            notice("Something went wrong in Graffito", "No card was added. Close Graffito and open it again.", Nothing)
        }
    }
}

/// Instead of [`not_accepted`], with the name on the card. It names no server.
pub fn card_waits(name: &str) -> NbkNotice {
    let waits = not_accepted(NbkNotAccepted::Unfinished { why: NbkUnfinished::WaitsForABlock });
    if name.is_empty() {
        return waits;
    }
    NbkNotice { text: format!("The name written on the card is “{name}”. {}", waits.text), ..waits }
}

/// Instead of [`not_accepted`]: the owner's own node answered, and cannot find what is not of an own
/// notebook.
pub fn node_cannot_find_card(still_building: bool) -> NbkNotice {
    let text = match still_building {
        false => "Your node cannot find the transaction of this card: it has no transaction index. Turn it on (txindex=1), or use another server for this.",
        true => "Your node cannot find the transaction of this card yet: it is still building its transaction index. Check again when it is done, or use another server for this.",
    };
    not_checked_yet(text)
}

/// Title and text of the page. The rest of `Asks` stands beside the words. `whose`: the contact whose next
/// card this is.
pub fn looked(what: &NbkLooked, same_name: Option<&str>, whose: Option<&str>) -> (String, String) {
    let one = |title: &str, text: &str| (title.to_string(), text.to_string());
    match what {
        NbkLooked::NotAsked => one(ADD_CONTACT, "Paste a contact card or its link, or open a file."),
        NbkLooked::Looking => one("Checking the card", "Checking that this card is on Bitcoin."),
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
                "It has something of the card of {}. One of the two has copied the other, or both are the same notebook. Graffito can’t say which. If you remove {}, you can check this card again.",
                person.name, person.name
            ),
        ),
        NbkLooked::Takes { person, compared: NbkCompared::Compared } => {
            ("A new card".into(), format!("It is the next card of {}. You do not have to compare the words again.", person.name))
        }
        NbkLooked::Takes { person, compared: NbkCompared::NotCompared | NbkCompared::NoContact } => (
            "A new card".into(),
            format!("Words not compared. It is the next card of {0}, and you have not checked that the one you have is really from {0}.", person.name),
        ),
        NbkLooked::Asks => match (same_name, whose) {
            (_, Some(name)) => (ADD_CONTACT.into(), format!("You received a new contact card for your contact {name}.")),
            (Some(name), None) => (format!("You already have a contact named {name}"), self::same_name(name)),
            (None, None) => one(ADD_CONTACT, "You received a contact card."),
        },
        NbkLooked::NotAccepted { .. } => (String::new(), String::new()),
        NbkLooked::LookAgain => one("Your contacts have changed", "Check the card again."),
    }
}

/// The text of [`looked`] for a card that was behind a note, after the doubt.
pub fn card_behind_note(what: &NbkLooked, text: &str) -> String {
    const BEHIND: &str = "This card was behind a note, and anyone can write any name on a card. This card does not prove who sent the note.";
    let nobody = if *what == NbkLooked::Asks { "Not a contact of yours. " } else { "" };
    format!("{nobody}{BEHIND} {text}").trim_end().into()
}

// --- contacts ---

pub const COMPARE_WORDS: &str = "Compare words";
/// On the page of a contact. The words of a notebook that has ended help with nothing: its card is not
/// used any more.
pub fn compare_words(compared: NbkCompared, chain: NbkContactChain) -> &'static str {
    match compared {
        NbkCompared::NotCompared if chain != NbkContactChain::Ended => COMPARE_WORDS,
        NbkCompared::NotCompared | NbkCompared::Compared | NbkCompared::NoContact => "",
    }
}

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

/// No server is named in a text with the name of a person. What is known only from it is said to look so.
pub fn contact_chain(chain: NbkContactChain, name: &str, own_node: bool) -> String {
    let said = match chain {
        NbkContactChain::NotChecked => "Not checked yet.",
        NbkContactChain::Checked => "",
        NbkContactChain::Waiting => "Something of this notebook waits for a block.",
        NbkContactChain::NotRecorded => "The server shows another card or none in its transaction. Ask for the card again.",
        NbkContactChain::ServerContradictsItself => "Not checked. The server’s answers do not fit together.",
        NbkContactChain::Broken => return format!("New notes from {name} cannot be checked. Ask {name} for the new card."),
        NbkContactChain::Ended => return format!("This notebook looks closed. Ask {name} for the card of another one."),
    };
    name_server(said, own_node)
}

/// Beside "Write to", while no private note is sealed for the card in use.
pub fn write_refused(name: &str) -> String {
    format!("Add the new card of {name} first. The one you have cannot be used for private notes.")
}

/// A doubt about the person comes first and is always there, then the most pressing of the rest.
pub fn contact_line(compared: NbkCompared, chain: NbkContactChain, stopped: bool) -> String {
    let of_chain = match chain {
        NbkContactChain::Broken | NbkContactChain::NotRecorded => "Ask for the new card",
        NbkContactChain::Ended => "The server shows their notebook as closed",
        NbkContactChain::NotChecked | NbkContactChain::Checked | NbkContactChain::Waiting | NbkContactChain::ServerContradictsItself => "",
    };
    let rest = if stopped { "Their next card was not accepted" } else { of_chain };
    match compared {
        NbkCompared::NotCompared if rest.is_empty() => "Words not compared".into(),
        NbkCompared::NotCompared => format!("Words not compared · {rest}"),
        NbkCompared::Compared | NbkCompared::NoContact => rest.into(),
    }
}

/// In the list of who can get a note. `waits`: no private note is sealed for the card in use, and there is
/// no new one.
pub fn to_line(waits: bool, line: &str) -> String {
    if waits { super::notebooks_write::ASK_FOR_NEW_CARD.into() } else { line.into() }
}

pub fn proposed_name(proposed: &str) -> String {
    format!("The newest card says “{proposed}”. The name here stays until you change it.")
}

pub fn if_different(name: &str) -> String {
    format!("If they are different, this card is not from {name}. {}", after_different(name))
}

fn after_different(name: &str) -> String {
    format!("Remove the contact and ask {name} for the card again. Private notes you already sent to this card can be read by whoever made it.")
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
        NbkContactAsk::WordsDiffer => ("The words are different", format!("This card is not from {name}. {}", after_different(name))),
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
pub const ONLY_THIS_NOTE: &str = "Only this note is marked. Graffito cannot check your choice.";
pub const SENT_FROM: &str = "Sent from this address";

pub const MARK_NOT_SAVED: &str = "The mark was not saved. Try again.";

pub fn mark_button(mark: NbkMark) -> &'static str {
    match mark {
        NbkMark::Nothing => "",
        NbkMark::Verify => "Mark as verified",
        NbkMark::Pick => "Mark who sent it…",
        NbkMark::Undo => "Remove my mark",
    }
}

/// Only for a note that a contact sent, proven or waiting for a block. Also when their notebook has ended,
/// unlike [`compare_words`]: nothing new is written to that card, but the note is here, and only the words
/// say whether the card that it is proven by is really theirs.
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
    let detail = &note.from_detail;
    let with = |text: String| if detail.is_empty() { text } else { format!("{detail} {text}").trim_end().to_string() };
    let own = |title: &str, text: String| (title.to_string(), text);
    // After a doubt, never in its place.
    let marked = match &note.by_you {
        NbkByYou::Nothing => String::new(),
        NbkByYou::Verified => " You marked this note yourself.".into(),
        NbkByYou::Picked { person } => format!(" You marked this note as from {}.", person.name),
    };
    let person = match &note.from {
        NbkFrom::Myself => return own("You", String::new()),
        // That it is checked when it is open is said already.
        NbkFrom::NotOpen { .. } if checked_when_open(&note.from, note.not_sure, note.closed) && !matches!(note.by_you, NbkByYou::Picked { .. }) => {
            return own("Not open yet", with(marked.trim_start().into()))
        }
        NbkFrom::NotOpen { .. } if stays_closed(note.closed) => {
            return own("Cannot be opened", with(format!("What it says of its sender cannot be read.{marked}")))
        }
        NbkFrom::NotOpen { .. } => return own("Not open yet", with(format!("Open the note to see what it says of its sender.{marked}"))),
        NbkFrom::Unknown => None,
        NbkFrom::Contact { person, .. } | NbkFrom::NotebookOf { person } | NbkFrom::SaysItIsFrom { person } => Some(person),
    };
    if note.proven {
        let name = person.map_or("", |p| p.name.as_str());
        return match compared {
            NbkCompared::Compared => {
                let other_card = matches!(note.from, NbkFrom::Contact { proof: NbkProof::ChainNamesAnotherCard, .. });
                let title = if other_card { "Names another contact card" } else { "Sender confirmed" };
                own(title, with(format!("Sent from the notebook on the card of {name}. You compared its check words.")))
            }
            NbkCompared::NotCompared | NbkCompared::NoContact => {
                own("Words not compared", with(format!("Sent from the notebook on the card of {name}. You have not checked that this card is really from {name}.")))
            }
        };
    }
    let doubt = |person: &NbkPerson| {
        let name = &person.name;
        let title = from_line(&note.from, note.not_sure, &note.by_you, note.closed);
        (title, with(format!("Graffito can’t confirm this is from {name}. Ask {name} another way before you trust it.{marked}")))
    };
    // The engine says who it is and that it is not proven yet: no mark of the owner comes before that.
    if let NbkFrom::Contact { person, .. } = &note.from {
        return doubt(person);
    }
    match (&note.by_you, person) {
        (NbkByYou::Picked { person }, _) => {
            // The rest is why, with the name of the server as on this page.
            let why = detail.trim_start_matches(PICKED);
            let text = format!("Graffito could not confirm it. You marked this note as from {}.{why}", person.name);
            own("Picked by you", text)
        }
        (NbkByYou::Verified, Some(_)) => own("Verified by you", "Graffito could not confirm it. You marked this note.".into()),
        (NbkByYou::Nothing | NbkByYou::Verified, None) => {
            let what = match note.kind {
                NbkKind::Private { .. } | NbkKind::Card | NbkKind::End | NbkKind::CannotRead => "This note does not show who wrote it.",
                NbkKind::Public => "This public note does not say who wrote it.",
            };
            own("Unknown sender", with(format!("{what} If you think you know, ask that person another way before you trust it.")))
        }
        (NbkByYou::Nothing, Some(person)) => doubt(person),
    }
}

pub fn address_note(proven: bool) -> &'static str {
    if proven {
        "Notebooks use a new address each time. To reply, write to the contact instead of paying this address."
    } else {
        "An address doesn’t show who someone is."
    }
}

/// Text and button. `not_sure`: of the unknown sender. Before the contacts were looked at, or with no
/// clear answer, it can be one of them.
pub fn card_behind(behind: NbkCardBehind, not_sure: Option<NbkNotSure>) -> (&'static str, &'static str) {
    const LOOK: &str = "Check this card";
    match behind {
        NbkCardBehind::NotAsked => ("", ""),
        NbkCardBehind::SameNotebook => match not_sure {
            None | Some(NbkNotSure::NotOnChain | NbkNotSure::ChainBroken | NbkNotSure::ChainEnded) => {
                ("Not a contact of yours. The notebook with this card signed the note. Compare the check words to learn whose it is.", LOOK)
            }
            Some(NbkNotSure::NotChecked | NbkNotSure::Waiting | NbkNotSure::ServerContradictsItself | NbkNotSure::SeveralContacts) => {
                ("Not known whose card this is. The notebook with this card signed the note. Compare the check words to learn whose it is.", LOOK)
            }
        },
        NbkCardBehind::Hint => ("Not proven. The server led to a card, but nothing shows that the note belongs to it.", LOOK),
        NbkCardBehind::OnlyTheHash => ("Not known. There is a card, and only its owner can show it.", ""),
        NbkCardBehind::NoCard => ("Not known. The notebook that sent it has no card.", ""),
        NbkCardBehind::NotChecked => ("Not checked. Something is missing, or it is too far back.", ""),
    }
}

/// Instead of [`card_behind`] for `NotChecked`: as [`node_cannot_find_card`].
pub fn node_cannot_find_behind(still_building: bool) -> &'static str {
    match still_building {
        false => "Not checked. Your node cannot find the transactions of others: it has no transaction index. Turn it on (txindex=1), or use another server for this.",
        true => "Not checked. Your node cannot find the transactions of others yet: it is still building its transaction index. Try again when it is done, or use another server for this.",
    }
}

// --- a note with a password ---

pub const NEEDS_PASSWORD: &str = "This note needs a password.";
pub const OPENING: &str = "Opening…";
pub const TYPE_AGAIN: &str = "Graffito was locked. Type the password of the note again.";

pub fn note_password(state: NbkNotePassword, note: &NbkNote) -> &'static str {
    match state {
        NbkNotePassword::NotNeeded => match (note.kind, note.closed) {
            // Under "Unlock to read this note."
            (NbkKind::Private { password: true }, Some(NbkClosed::Locked)) => "After that, this note needs its password again.",
            _ => "",
        },
        NbkNotePassword::Asked | NbkNotePassword::Wrong | NbkNotePassword::NotEnoughMemory => {
            if note.from == NbkFrom::Myself {
                "You chose it when you wrote the note. Graffito does not have it."
            } else {
                "Ask whoever wrote the note for it. Graffito does not have it."
            }
        }
        NbkNotePassword::Working => "Opening the note. This can take a moment.",
        NbkNotePassword::LookAgain => "",
        NbkNotePassword::Opened => "Opened with the password. The note closes again when Graffito locks.",
    }
}

pub fn password_error(state: NbkNotePassword) -> &'static str {
    match state {
        NbkNotePassword::Wrong => "This password does not open the note. Check capital letters and spaces. If it is right, the note is damaged.",
        NbkNotePassword::NotEnoughMemory => "This device does not have enough memory to open the note now. Close other apps and try again.",
        NbkNotePassword::LookAgain => "This note is not here any more. Go back and look again.",
        NbkNotePassword::NotNeeded | NbkNotePassword::Asked | NbkNotePassword::Working | NbkNotePassword::Opened => "",
    }
}

pub fn open_button(state: NbkNotePassword) -> &'static str {
    match state {
        NbkNotePassword::Asked | NbkNotePassword::Wrong | NbkNotePassword::NotEnoughMemory => "Open note",
        NbkNotePassword::NotNeeded | NbkNotePassword::Working | NbkNotePassword::LookAgain | NbkNotePassword::Opened => "",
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
pub const CLOSE_NOT_IN_A_BLOCK: &str = "Bitcoin that is not in a block yet cannot go along. It stays in this notebook.";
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

/// "Stays behind: 2 small coins · 588 sats". Without those that a waiting transaction uses.
pub fn close_stays(coins: &[NbkStayingCoin], sum: u64) -> String {
    let behind: Vec<_> = coins.iter().map(|coin| coin.why).filter(|why| *why != NbkWhyStays::BeingSpent).collect();
    let small = if behind.iter().all(|why| *why == NbkWhyStays::TooSmall) { "small " } else { "" };
    match behind.len() {
        0 => String::new(),
        1 => format!("Stays behind: 1 {small}coin · {}", sats(sum)),
        n => format!("Stays behind: {n} {small}coins · {}", sats(sum)),
    }
}

/// Instead of [`close_refused`] and its short form, where there is not enough to close it and one reason is
/// sure. `has`: all that is in it. `waits`: something of it waits for a block, so that can be the reason too.
pub fn close_too_little(why: &NbkRefused, has: Option<u64>, waits: bool) -> Option<(NbkNotice, &'static str)> {
    if waits {
        return None;
    }
    let (title, text, short) = match (why, has?) {
        (NbkRefused::NoBitcoin | NbkRefused::NotEnoughBitcoin, 0) => ("This notebook has no bitcoin", "There is nothing to move out.", "It has no bitcoin to move."),
        (NbkRefused::NotEnoughBitcoin, _) => (
            "This notebook cannot be closed now",
            "Its bitcoin does not cover the network fee. Try again when fees are lower.",
            "Its bitcoin does not cover the network fee now.",
        ),
        _ => return None,
    };
    Some((notice(title, text, NbkWayOut::TryAgain), short))
}

/// Beside the button while the address is the choice, and there is none yet.
pub const CLOSE_NO_ADDRESS: &str = "Paste or type the address first.";

/// Why they stay, each reason that applies. What a waiting transaction uses is in [`close_waiting`].
/// An end takes the bitcoin of every contact card along.
pub fn close_stays_detail(stays: &NbkStays) -> String {
    let (mut small, mut waits) = (false, false);
    for coin in &stays.coins {
        match coin.why {
            NbkWhyStays::TooSmall | NbkWhyStays::TooMany => small = true,
            NbkWhyStays::NotInABlock => waits = true,
            NbkWhyStays::BeingSpent | NbkWhyStays::LaterCard | NbkWhyStays::OnlyAtTheEnd => {}
        }
    }
    let said = [(small, CLOSE_SMALL), (waits, CLOSE_NOT_IN_A_BLOCK)];
    said.iter().filter(|(applies, _)| *applies).map(|(_, text)| *text).collect::<Vec<_>>().join(" ")
}

pub fn close_refused(why: &NbkRefused) -> NbkNotice {
    refused_on(Page::Closing, why)
}

/// Beside the button of closing, in one line: what to do about it.
pub fn close_refused_short(why: &NbkRefused) -> String {
    match why {
        NbkRefused::Locked => "Unlock to close this notebook.",
        NbkRefused::NobodyChosen => "Choose where the bitcoin goes.",
        NbkRefused::Recipients | NbkRefused::OtherNetwork => "Check the address.",
        NbkRefused::SearchFirst => "Search the whole notebook first.",
        NbkRefused::JoinFirst => "Closing takes more than one step. This is the first.",
        NbkRefused::PayToNotebookFirst => "One step comes first. It costs a network fee.",
        NbkRefused::WaitForABlock => "Wait until what you sent before is in a block.",
        NbkRefused::NotebookWaits { why: NbkWhy::EarlierNotSure } => "Wait until it is known whether the last one was sent.",
        NbkRefused::NotebookWaits { why: NbkWhy::CardNameNeeded } | NbkRefused::OwnCardsWait { why: NbkWhy::CardNameNeeded } => {
            "Type the card name on the notebook page first."
        }
        NbkRefused::NotebookWaits { why } | NbkRefused::OwnCardsWait { why } => waits_short(*why),
        NbkRefused::LookAgain => "Look again at this notebook first.",
        NbkRefused::NoBitcoin | NbkRefused::NotEnoughBitcoin | NbkRefused::BitcoinNotReady => {
            "Its bitcoin does not cover the network fee now."
        }
        NbkRefused::AmountsTooHigh => "Look again, or use another server.",
        NbkRefused::ServerMissing => "The server did not answer everything. Try again.",
        NbkRefused::TooFarBack => "Your bitcoin could not be checked, so nothing was sent.",
        NbkRefused::NoRandomNumbers => "This device gave no random numbers. Try again.",
        NbkRefused::NotWhatWasMeant { .. } => "Nothing was sent. Go back and try again.",
        NbkRefused::NotSigned | NbkRefused::ProgramError => "Close Graffito and open it again.",
        // The title of the notice says the rest. Most of these cannot come up here: see [`refused_on`].
        NbkRefused::TooLarge
        | NbkRefused::EmptyMailboxFirst
        | NbkRefused::NoMoreCards
        | NbkRefused::RecordCardFirst
        | NbkRefused::TextEmpty
        | NbkRefused::TextNotAllowed
        | NbkRefused::TextTooLong
        | NbkRefused::PasswordEmpty | NbkRefused::PasswordsDiffer
        | NbkRefused::NoContactCard { .. }
        | NbkRefused::TooLittle { .. }
        | NbkRefused::NotEnoughMemory
        | NbkRefused::NotTheNewest
        | NbkRefused::InABlock
        | NbkRefused::NotFromHere
        | NbkRefused::FeeTooLow { .. }
        | NbkRefused::NotReplaceable => "This notebook cannot be closed now.",
    }
    .into()
}

/// Before anything is signed: what is on the page before the review. So all that a fee changes is said
/// to be about so much.
pub fn sum_line(sum: NbkSum, known: Option<u64>) -> NbkSumLine {
    let label = match sum {
        NbkSum::InNotebook => "In this notebook",
        NbkSum::NetworkFee => "Network fee",
        NbkSum::StaysBehind => "Stays behind",
        NbkSum::Arrives => "Arrives",
        NbkSum::FromReceived => "From received notes",
        NbkSum::AddedToTheRest => "Added to the rest",
    };
    let is_estimate = match sum {
        NbkSum::NetworkFee | NbkSum::StaysBehind | NbkSum::Arrives | NbkSum::AddedToTheRest => true,
        NbkSum::InNotebook | NbkSum::FromReceived => false,
    };
    let amount = |n| if is_estimate { format!("about {}", sats(n)) } else { sats(n) };
    NbkSumLine { sum, label: label.into(), amount: known.map_or_else(|| NOT_KNOWN_YET.into(), amount) }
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
        1 => format!("{NOT_COMPLETE}. 1 notebook has to be searched, or could not be read."),
        n => format!("{NOT_COMPLETE}. {n} notebooks have to be searched, or could not be read."),
    }
}

const NOT_COMPLETE: &str = "The total is not complete";

/// The bitcoin of one notebook among all: what was seen last is not said to be there now.
pub fn bitcoin_seen(known: Option<u64>, is_sure: bool) -> String {
    match known {
        Some(n) if !is_sure => format!("Last seen: {}", sats(n)),
        _ => crate::copy::notebooks::bitcoin_line(known),
    }
}

/// Some notebooks are not sure, and no search runs.
pub fn not_all_sure(notebooks: u32) -> NbkNotice {
    let text = match notebooks {
        1 => "1 notebook has to be searched, or could not be read.".into(),
        n => format!("{n} notebooks have to be searched, or could not be read."),
    };
    notice(NOT_COMPLETE, &text, NbkWayOut::TryAgain)
}

/// What the server says of some notebooks does not fit together, or something that was sent is not found.
pub fn no_answer_of(notebooks: u32) -> NbkNotice {
    let text = match notebooks {
        1 => "Something in 1 notebook is not clear yet. Open it to see what.".into(),
        n => format!("Something in {n} notebooks is not clear yet. Open them to see what."),
    };
    notice(NOT_COMPLETE, &text, NbkWayOut::TryAgain)
}

/// Why there is no sum of all notebooks. Without a server: see [`crate::copy::notebooks::name_server`].
pub fn not_whole(why: NbkNotWhole) -> NbkNotice {
    use crate::copy::notebooks::{list_notice, more_notebooks};
    match why {
        NbkNotWhole::More => more_notebooks(),
        NbkNotWhole::EndNotSeen => notice(
            "Maybe not everything was found",
            "The server started a search, but Graffito did not get the result. There can be more bitcoin than is shown here.",
            NbkWayOut::Settings,
        ),
        NbkNotWhole::Status(NbkStatus::NotReadable { why: NbkNotReadable::Locked }) => {
            notice("Locked", "Unlock to search your notebooks for bitcoin.", NbkWayOut::Unlock)
        }
        // `UpToDate` is no reason. If it comes all the same, it is not said that all is known.
        NbkNotWhole::Status(NbkStatus::NotAsked | NbkStatus::UpToDate | NbkStatus::NeedsOwner) => {
            let said = notice("Not searched yet", "Your notebooks have to be searched before the total is known.", NbkWayOut::TryAgain);
            NbkNotice { button: "Search now".into(), ..said }
        }
        NbkNotWhole::Status(status) => list_notice(status),
    }
}

// --- the sats that came with notes ---

pub const RECEIVED_WARNING: &str = "Moving them shows everyone that these addresses belong to the same person.";
pub const RECEIVED_CARD: &str = "Your contacts then need your new card. Old notes stay readable.";
const RECEIVED_CARD_LATER: &str = "You can make your new card when all parts are moved. Your contacts then need it. Old notes stay readable.";
const RECEIVED_LATER: &str = "The sats stay yours and are counted in this notebook. You can move them later, when there are more or fees are lower.";

pub fn received(state: NbkReceived, notebook: &str, notes: Option<u32>, sum: Option<u64>) -> (&'static str, String) {
    let came = match notes.zip(sum) {
        // What one payment can move, and not all that came.
        Some((n, sum)) if matches!(state, NbkReceived::CanMove { more: 1.. }) => {
            format!("{} of the notes you received in “{notebook}” came with {} together.", commas(n.into()), sats(sum))
        }
        Some((1, n)) => format!("1 note you received in “{notebook}” came with {}.", sats(n)),
        Some((many, n)) => format!("{} notes you received in “{notebook}” came with {} together.", commas(many.into()), sats(n)),
        None => format!("How many sats came with notes in “{notebook}” is not known yet."),
    };
    match state {
        NbkReceived::NotAsked => ("Checking the sats from received notes", String::new()),
        NbkReceived::CanMove { .. } => {
            ("Move the sats from received notes?", format!("{came} You can move them in with the rest of its bitcoin."))
        }
        NbkReceived::TooSmall => ("Too small to move now", format!("{came} Moving so little would cost most of it or more.")),
        NbkReceived::Nothing => ("Nothing to move", format!("No sats from received notes are left to move in “{notebook}”.")),
        NbkReceived::Refused => ("", String::new()),
    }
}

pub fn received_detail(state: NbkReceived) -> &'static str {
    match state {
        NbkReceived::CanMove { more: 0 } => RECEIVED_CARD,
        NbkReceived::CanMove { .. } => RECEIVED_CARD_LATER,
        NbkReceived::TooSmall => RECEIVED_LATER,
        NbkReceived::NotAsked | NbkReceived::Nothing | NbkReceived::Refused => "",
    }
}

/// The sum before the review. Each amount is about the payment that comes now.
pub fn received_lines(state: NbkReceived, sum: Option<u64>, fee: Option<u64>, added: Option<u64>) -> Vec<NbkSumLine> {
    let NbkReceived::CanMove { more } = state else { return Vec::new() };
    let mut first = sum_line(NbkSum::FromReceived, sum);
    if more > 0 {
        first.label = "From the first part".into();
    }
    vec![first, sum_line(NbkSum::NetworkFee, fee), sum_line(NbkSum::AddedToTheRest, added)]
}

/// Under that sum.
pub fn received_steps(state: NbkReceived) -> String {
    match state {
        NbkReceived::CanMove { more: more @ 1.. } => {
            format!("This is the first of about {} payments. Each has its own network fee.", commas(u64::from(more) + 1))
        }
        NbkReceived::CanMove { more: 0 } | NbkReceived::NotAsked | NbkReceived::TooSmall | NbkReceived::Nothing | NbkReceived::Refused => String::new(),
    }
}

/// `NbkAsk::PayAgain` on this page. `of_moves`: all that was lost only moved bitcoin inside the notebook.
/// Else nothing says that there was a move before.
pub fn move_again(of_moves: bool) -> NbkQuestion {
    let (text, label) = match of_moves {
        true => ("An earlier move seems lost, but it may still arrive. If you move again, both could go through.", "Move again"),
        false => ("An earlier transaction seems lost, but it may still arrive. If you move the sats now, both could go through.", "Move anyway"),
    };
    let mut asked = NbkQuestion { text: text.into(), ..question(NbkAsk::PayAgain, &[]) };
    for button in asked.answers.iter_mut().filter(|button| button.answer == NbkAnswer::PayAgain) {
        button.label = label.into();
    }
    asked
}

/// The button that goes on, and the one that leaves.
pub fn received_buttons(state: NbkReceived) -> (&'static str, &'static str) {
    match state {
        NbkReceived::CanMove { more: 0 } => ("Move and make a new card", "Not now"),
        NbkReceived::CanMove { .. } => ("Move the first part", "Not now"),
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
