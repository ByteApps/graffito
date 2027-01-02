//! The texts of the new notebooks. One function for each typed fact of `view/nbk.rs`, without a
//! rest arm, so that a new fact cannot be without its text.

use super::commas;
use crate::view::*;

pub const NOT_KNOWN_YET: &str = "Not known yet";
pub const PRIVATE_NOTE: &str = "Private note";
pub const NO_NOTES_YET: &str = "No notes yet";
pub const NO_NOTEBOOKS_YET: &str = "No notebooks yet";
/// Instead of that beside [`notebooks_end_not_seen`].
pub const NO_NOTEBOOKS_FOUND: &str = "No notebooks found";
pub const COPY_ADDRESS: &str = "Copy address";
pub const COPY_NEW_ADDRESS: &str = "Copy new address";
pub const USE_OLD_ADDRESS: &str = "Use the old address anyway";
/// Not "did not arrive": one that the owner let go was in a block once.
pub const GONE_CARDS_TITLE: &str = "Contact cards not on the chain";
pub const GONE_CARDS: &str = "A search of the whole notebook did not find these cards. Each may still arrive.";
pub const MISSING_TITLE: &str = "Not found in a full search";
/// While nothing can be let go: it is not known.
pub const MISSING_UNSURE_TITLE: &str = "Not found, but maybe still there";
pub const MISSING: &str = "They were in a block before. Let them go only if another server does not have them either. Your contacts may need your new contact card after that.";
pub const LET_GO_TITLE: &str = "Let these go?";
pub const LET_GO: &str = "Ask another server first: it may have them. If you let them go, this notebook goes on without them, and your contacts may need your new contact card.";
const EMPTY_NO_BITCOIN: &str =
    "This notebook has no bitcoin yet. Add some to write your first note. Each note costs a small network fee.";
const EMPTY_WITH_BITCOIN: &str = "Each note costs a small network fee.";

/// "24,300 sats"
pub fn sats(n: u64) -> String {
    if n == 1 { "1 sat".into() } else { format!("{} sats", commas(n)) }
}

pub fn bitcoin_line(known: Option<u64>) -> String {
    known.map_or_else(|| NOT_KNOWN_YET.into(), sats)
}

/// "24,300 sats · 12 notes"
pub fn row_line(known_sats: Option<u64>, notes: Option<u32>) -> String {
    let count = |n: u32| if n == 1 { "1 note".into() } else { format!("{} notes", commas(n.into())) };
    match (known_sats, notes) {
        (Some(s), Some(n)) => format!("{} · {}", sats(s), count(n)),
        (Some(s), None) => sats(s),
        (None, _) => NOT_KNOWN_YET.into(),
    }
}

/// `text`: of the newest note, used only for a public one.
pub fn snippet(newest: NbkNewest, text: &str) -> String {
    match newest {
        NbkNewest::NotKnown => String::new(),
        NbkNewest::NoNotes => NO_NOTES_YET.into(),
        NbkNewest::Private => PRIVATE_NOTE.into(),
        NbkNewest::Public => text.into(),
    }
}

pub(super) fn notice(title: &str, text: &str, way_out: NbkWayOut) -> NbkNotice {
    let button = match way_out {
        NbkWayOut::Nothing => "",
        NbkWayOut::Unlock => "Unlock",
        NbkWayOut::TryAgain => "Try again",
        NbkWayOut::SearchAgain => "Search again",
        NbkWayOut::AddBitcoin => "Add bitcoin",
        NbkWayOut::LookAtLost => "Look at it",
        NbkWayOut::NameCard => "Type the name",
        NbkWayOut::RecordCard => "Record the card again",
        NbkWayOut::LookFurther => "Look for more",
        NbkWayOut::Settings => "Use another server",
    };
    NbkNotice { title: title.into(), text: text.into(), button: button.into(), way_out }
}

/// `text` of the new notebooks, as it is said of this server. The texts are written for "the server";
/// only the owner's own node is "your node". Never for a text with a name or a note in it.
pub fn name_server(text: &str, own_node: bool) -> String {
    if own_node { text.replace("The server", "Your node").replace("the server", "your node") } else { text.into() }
}

/// [`name_server`] for a whole notice.
pub fn notice_names_server(notice: NbkNotice, own_node: bool) -> NbkNotice {
    NbkNotice { title: name_server(&notice.title, own_node), text: name_server(&notice.text, own_node), ..notice }
}

/// The status in a few words, for a row of the list.
pub fn status_line(status: NbkStatus) -> &'static str {
    match status {
        NbkStatus::NotAsked | NbkStatus::UpToDate => "",
        NbkStatus::Searching { own_node: true, .. } => "Your node is still searching",
        NbkStatus::Searching { own_node: false, .. } => "Still searching",
        NbkStatus::SearchStopped { .. } => "The search stopped",
        NbkStatus::ServerUnreachable { own_node: true } => "Your node does not answer",
        NbkStatus::ServerUnreachable { own_node: false } => "The server does not answer",
        NbkStatus::NodeCannot { .. } => "Your node cannot search for it",
        NbkStatus::NotReadable { why } => match why {
            NbkNotReadable::Locked => "Locked",
            NbkNotReadable::Opening => "Opening",
            NbkNotReadable::NewerApp => "Update Graffito to read it",
            NbkNotReadable::FileMissing | NbkNotReadable::FileSetAside => "Has to be searched again",
            NbkNotReadable::DiskRefused => "Cannot be read now",
        },
        NbkStatus::NeedsOwner => "Needs your answer",
    }
}

/// The status on the page of a notebook.
pub fn status_notice(status: NbkStatus) -> NbkNotice {
    use NbkWayOut::*;
    let looking = |own: bool| match own {
        true => "It is looking for this notebook’s sats and notes.",
        false => "The server is looking for this notebook’s sats and notes.",
    };
    let title = status_line(status);
    match status {
        NbkStatus::NotAsked | NbkStatus::UpToDate => NbkNotice::default(),
        NbkStatus::Searching { first: true, own_node: true } => {
            notice(title, &format!("{} This can take more than an hour.", looking(true)), Nothing)
        }
        NbkStatus::Searching { own_node, .. } => notice(title, looking(own_node), Nothing),
        NbkStatus::SearchStopped { own_node } => {
            let who = if own_node { "Your node" } else { "The server" };
            let text = format!(
                "{who} did not finish looking for this notebook. Sats and notes may be missing until it does."
            );
            notice(title, &text, SearchAgain)
        }
        NbkStatus::ServerUnreachable { .. } => {
            notice(title, "What you see here may be old. Check the connection and try again.", TryAgain)
        }
        NbkStatus::NodeCannot { why: NbkNodeCannot::TooOld } => {
            notice("Your node is too old", "Searching for a notebook needs Bitcoin Core 24 or newer.", Nothing)
        }
        NbkStatus::NodeCannot { why: NbkNodeCannot::OldBlocksDeleted } => notice(
            "Your node deleted old blocks",
            "It cannot look for this notebook’s sats and notes. Use a node that keeps all blocks.",
            Nothing,
        ),
        NbkStatus::NotReadable { why } => match why {
            NbkNotReadable::Locked => notice("Locked", "Unlock to read the private notes in this notebook.", Unlock),
            NbkNotReadable::Opening => notice("Opening", "This takes a moment.", Nothing),
            NbkNotReadable::NewerApp => notice(
                "Update Graffito",
                "A newer version of Graffito wrote this notebook. This version did not change it and cannot write in it.",
                Nothing,
            ),
            NbkNotReadable::FileMissing => {
                notice("This notebook is not on this device yet", "It has to be searched on the chain first.", SearchAgain)
            }
            NbkNotReadable::FileSetAside => notice(
                "This notebook’s file cannot be read",
                "It was kept under another name. The notebook has to be searched on the chain again.",
                SearchAgain,
            ),
            NbkNotReadable::DiskRefused => {
                notice("This notebook cannot be read now", "The storage of this device gave no answer.", TryAgain)
            }
        },
        // The notices of `waits_for` say what.
        NbkStatus::NeedsOwner => NbkNotice::default(),
    }
}

/// The status of the search for notebooks, over the list.
pub fn list_notice(status: NbkStatus) -> NbkNotice {
    let mut out = status_notice(status);
    match status {
        NbkStatus::Searching { first, own_node } => {
            out.text = match (own_node, first) {
                (true, true) => "It is looking for your notebooks. This can take more than an hour.",
                (true, false) => "It is looking for your notebooks.",
                (false, _) => "The server is looking for your notebooks.",
            }
            .into();
        }
        NbkStatus::SearchStopped { .. } => {
            return notice(status_line(status), "Notebooks may be missing until a search is done.", NbkWayOut::TryAgain);
        }
        NbkStatus::NodeCannot { why: NbkNodeCannot::OldBlocksDeleted } => {
            out.text = "It cannot look for your notebooks. Use a node that keeps all blocks.".into();
        }
        NbkStatus::NotReadable { why } => match why {
            NbkNotReadable::Locked => out.text = "Unlock to look for new notes.".into(),
            NbkNotReadable::NewerApp => {
                out.text = "A newer version of Graffito wrote your list of notebooks. This version did not change it.".into();
            }
            NbkNotReadable::DiskRefused => out.title = "Your notebooks cannot be read now".into(),
            NbkNotReadable::FileMissing | NbkNotReadable::FileSetAside => {
                return notice(
                    "Your list of notebooks has to be made again",
                    "Your notebooks have to be searched on the chain.",
                    NbkWayOut::TryAgain,
                );
            }
            NbkNotReadable::Opening => {}
        },
        NbkStatus::NotAsked
        | NbkStatus::UpToDate
        | NbkStatus::ServerUnreachable { .. }
        | NbkStatus::NodeCannot { why: NbkNodeCannot::TooOld }
        | NbkStatus::NeedsOwner => {}
    }
    out
}

/// The search added as many notebooks as it does without being asked again.
pub fn more_notebooks() -> NbkNotice {
    notice(
        "There may be more notebooks",
        "The search found many and stopped. Look for more only if you know you have more.",
        NbkWayOut::LookFurther,
    )
}

/// Why there is no new notebook. Empty unless refused.
pub fn new_text(new: NbkNew) -> &'static str {
    let NbkNew::Refused { why } = new else { return "" };
    match why {
        NbkWhyNoNew::TwoUnused => "Your last two notebooks are still unused. Add bitcoin to one of them first. A restore stops looking after two unused ones.",
        NbkWhyNoNew::Locked => "Unlock to make a new notebook.",
        NbkWhyNoNew::StillSearching => "You can make a new notebook when the search is done.",
        NbkWhyNoNew::SearchStopped => "The search stopped, so it is not known which notebooks are used. Search again first.",
        NbkWhyNoNew::ServerUnreachable => "The server does not answer, so it is not known which notebooks are used.",
        NbkWhyNoNew::NodeCannot => "Your node cannot search for notebooks, so it is not known which are used.",
        NbkWhyNoNew::NewerApp => "Update Graffito to make a new notebook.",
        NbkWhyNoNew::DiskRefused => "The storage of this device gave no answer. Try again.",
    }
}

/// A note that is damaged, and one that no card opens: neither an unlock nor a password helps.
pub fn stays_closed(closed: Option<NbkClosed>) -> bool {
    match closed {
        Some(NbkClosed::Damaged | NbkClosed::NotForUs) => true,
        None | Some(NbkClosed::Locked | NbkClosed::PasswordNeeded | NbkClosed::NoPairKeyYet | NbkClosed::NotYet) => false,
    }
}

/// Whether opening a closed note also checks who sent it: it is on the chain of the contact, and it can
/// still be opened. A damaged note and one that no card opens stay closed, so their doubt stays too, and
/// so does that of an open note whose sender was not found.
pub fn checked_when_open(from: &NbkFrom, not_sure: Option<NbkNotSure>, closed: Option<NbkClosed>) -> bool {
    closed.is_some() && !stays_closed(closed) && not_sure.is_none() && matches!(from, NbkFrom::NotOpen { notebook_of: Some(_) })
}

/// The one line that names a sender. A name that is not proven never stands alone, and what is said
/// against it comes FIRST: a row that is cut off must not read as "From Ana".
pub fn from_line(from: &NbkFrom, not_sure: Option<NbkNotSure>, by_you: &NbkByYou, closed: Option<NbkClosed>) -> String {
    match (from, by_you) {
        (NbkFrom::Myself, _) => "You".into(),
        (NbkFrom::Contact { person, .. }, _) if from.is_proven(not_sure) => format!("From {}", person.name),
        (NbkFrom::Contact { person, .. }, _) => format!("Not proven yet: {}", person.name),
        (
            NbkFrom::Unknown | NbkFrom::NotebookOf { .. } | NbkFrom::SaysItIsFrom { .. } | NbkFrom::NotOpen { .. },
            NbkByYou::Picked { person },
        ) => format!("Picked by you: {}", person.name),
        (NbkFrom::Unknown | NbkFrom::NotOpen { notebook_of: None }, NbkByYou::Nothing | NbkByYou::Verified) => {
            "Unknown sender".into()
        }
        (NbkFrom::NotebookOf { person } | NbkFrom::SaysItIsFrom { person }, NbkByYou::Verified) => {
            format!("Verified by you: {}", person.name)
        }
        (NbkFrom::SaysItIsFrom { person }, NbkByYou::Nothing) => format!("Says it’s from {}", person.name),
        (NbkFrom::NotOpen { notebook_of: Some(person) }, NbkByYou::Nothing | NbkByYou::Verified)
            if checked_when_open(from, not_sure, closed) =>
        {
            format!("Not checked yet: {}’s notebook", person.name)
        }
        (NbkFrom::NotebookOf { person }, NbkByYou::Nothing)
        | (NbkFrom::NotOpen { notebook_of: Some(person) }, NbkByYou::Nothing | NbkByYou::Verified) => {
            format!("Not proven: {}’s notebook", person.name)
        }
    }
}

/// The start of [`from_detail`] for a name that the owner picked.
pub const PICKED: &str = "You picked this name. The sender cannot be checked.";

/// The warning or the reason under [`from_line`]. Never empty where that names somebody who is not
/// proven.
pub fn from_detail(from: &NbkFrom, not_sure: Option<NbkNotSure>, by_you: &NbkByYou, closed: Option<NbkClosed>) -> String {
    let picked = matches!(by_you, NbkByYou::Picked { .. });
    let mut out = match from {
        NbkFrom::Contact { person, proof: NbkProof::ChainNamesAnotherCard } => names_another_card(person),
        NbkFrom::Contact { proof: NbkProof::SenderProof | NbkProof::Chain, .. } | NbkFrom::Myself => String::new(),
        _ if picked => PICKED.into(),
        NbkFrom::NotOpen { notebook_of: Some(person) } if checked_when_open(from, not_sure, closed) => {
            format!("Sent from {}’s notebook. The sender is checked when the note is open.", person.name)
        }
        NbkFrom::NotebookOf { person } | NbkFrom::NotOpen { notebook_of: Some(person) } => {
            format!("Sent from {}’s notebook. The sender cannot be checked.", person.name)
        }
        NbkFrom::SaysItIsFrom { .. } => "The sender cannot be checked.".into(),
        NbkFrom::Unknown | NbkFrom::NotOpen { notebook_of: None } => String::new(),
    };
    let why = why_not_sure(not_sure);
    if !out.is_empty() && !why.is_empty() {
        out.push(' ');
    }
    out + why
}

fn names_another_card(person: &NbkPerson) -> String {
    format!("This note names another contact card. A reply goes to {}, not to that card.", person.name)
}

/// The end of [`from_detail`]: no name is in it.
pub fn why_not_sure(not_sure: Option<NbkNotSure>) -> &'static str {
    match not_sure {
        None => "",
        Some(NbkNotSure::Waiting) => "Not proven before it is in a block.",
        Some(NbkNotSure::NotChecked) => "Not checked yet.",
        Some(NbkNotSure::ServerContradictsItself) => "Not proven. The server’s answers do not fit together.",
        Some(NbkNotSure::ChainBroken) => "New notes from this notebook cannot be checked. Ask for the new card.",
        Some(NbkNotSure::ChainEnded) => "The server shows this notebook as closed.",
        Some(NbkNotSure::SeveralContacts) => "It fits more than one of your contacts.",
        Some(NbkNotSure::NotOnChain) => "It does not come from the notebook of any contact card you have.",
    }
}

/// What a row of the notes says under [`from_line`]: of [`from_detail`] only what that line does not
/// say in other words. That a name is not proven is in the line in every state, so nothing here has
/// to say it.
pub fn row_detail(from: &NbkFrom, not_sure: Option<NbkNotSure>) -> String {
    if let NbkFrom::Contact { person, proof: NbkProof::ChainNamesAnotherCard } = from {
        return names_another_card(person);
    }
    match not_sure {
        // "Not proven yet", "Not proven", "Says it’s from", or the owner's own word; and the row says "Pending".
        None | Some(NbkNotSure::Waiting | NbkNotSure::NotChecked | NbkNotSure::NotOnChain) => "",
        Some(
            NbkNotSure::ServerContradictsItself | NbkNotSure::ChainBroken | NbkNotSure::ChainEnded | NbkNotSure::SeveralContacts,
        ) => why_not_sure(not_sure),
    }
    .into()
}

pub fn kind_line(kind: NbkKind) -> &'static str {
    match kind {
        NbkKind::Public => "Public",
        NbkKind::Private { .. } => "Private",
        NbkKind::Card | NbkKind::End | NbkKind::CannotRead => "",
    }
}

/// What is shown for a note: `text` only if it is one that can be read.
pub fn note_text(kind: NbkKind, closed: Option<NbkClosed>, text: &str) -> String {
    match kind {
        NbkKind::Card => return "Your contact card".into(),
        NbkKind::End => return "You closed this notebook".into(),
        NbkKind::CannotRead => return "A note this version cannot read.".into(),
        NbkKind::Public | NbkKind::Private { .. } => {}
    }
    match closed {
        None => text,
        Some(NbkClosed::Locked) => "Unlock to read this note.",
        Some(NbkClosed::PasswordNeeded) => "This note needs a password.",
        Some(NbkClosed::NoPairKeyYet) => "It cannot be read before the first note of this contact is found.",
        Some(NbkClosed::Damaged) => "This note is damaged and cannot be read.",
        Some(NbkClosed::NotForUs) => "No contact card of this notebook opens this note.",
        Some(NbkClosed::NotYet) => "Not opened yet.",
    }
    .into()
}

pub fn place_line(place: NbkPlace) -> String {
    match place {
        NbkPlace::Waiting => "Pending".into(),
        NbkPlace::InBlock { height, .. } | NbkPlace::Final { height } => format!("Block {}", commas(height)),
    }
}

/// Instead of the notes when there is none. Nothing while that is not known. `lacks`: some may not have
/// been found, and [`NbkView::waits_for`] says why.
pub fn empty(status: NbkStatus, known_sats: Option<u64>, lacks: bool) -> NbkNotice {
    match (status, known_sats) {
        (NbkStatus::UpToDate | NbkStatus::NotAsked, _) if lacks => {
            notice("No notes found", "This notebook may have notes that were not found.", NbkWayOut::Nothing)
        }
        (NbkStatus::UpToDate, Some(0)) => notice(NO_NOTES_YET, EMPTY_NO_BITCOIN, NbkWayOut::AddBitcoin),
        (NbkStatus::UpToDate, Some(_)) => notice(NO_NOTES_YET, EMPTY_WITH_BITCOIN, NbkWayOut::Nothing),
        _ => NbkNotice::default(),
    }
}

pub fn sent_line(what: NbkSent) -> &'static str {
    match what {
        NbkSent::Public => "Public note",
        NbkSent::ToContacts { .. } => "Private note",
        NbkSent::Myself { .. } => "Private note to yourself",
        NbkSent::Card | NbkSent::CardHash => "Your contact card",
        NbkSent::Payment => "Payment",
        NbkSent::End => "Closing this notebook",
    }
}

/// "1,000 sats to Ana". The address where nobody is known by it.
pub fn paid_line(person: Option<&NbkPerson>, address: &str, n: u64) -> String {
    match person {
        Some(person) => format!("{} to {}", sats(n), person.name),
        None if address.is_empty() => format!("{} to something without an address", sats(n)),
        None => format!("{} to {address}", sats(n)),
    }
}

/// "Private note to Ana and Ben". Without the names if one of those it paid is not known by name:
/// then [`NbkMissingStep::paid`] says it.
pub fn missing_line(what: NbkSent, paid: &[NbkPaid]) -> String {
    let names: Option<Vec<&str>> = paid.iter().map(|p| p.person.as_ref().map(|p| p.name.as_str())).collect();
    let what = sent_line(what);
    match names.as_deref() {
        None | Some([]) => what.into(),
        Some([one]) => format!("{what} to {one}"),
        Some([all @ .., last]) => format!("{what} to {} and {last}", all.join(", ")),
    }
}

/// The question before `NbkAction::GiveUp`. Under it stands [`waiting_text`].
pub fn give_up_title(what: NbkSent) -> &'static str {
    match what {
        NbkSent::Public | NbkSent::ToContacts { .. } | NbkSent::Myself { .. } => "Give up this note?",
        NbkSent::Card | NbkSent::CardHash => "Give up this contact card?",
        NbkSent::Payment => "Give up this payment?",
        NbkSent::End => "Give up closing this notebook?",
    }
}

pub fn waiting_text(sent: bool, give_up: NbkGiveUp) -> &'static str {
    match (sent, give_up) {
        (true, _) => "Waits for a block.",
        (false, NbkGiveUp::NotOffered) => "It is not known whether this was sent.",
        (false, NbkGiveUp::Offered) => "It is not known whether this was sent. You can give it up, but it may still arrive.",
        (false, NbkGiveUp::AfterRestart) => "It is not known whether this will arrive. Start Graffito again to give it up.",
    }
}

/// Why nothing can be given up or let go here, and what helps. `what`: "this is" or "they are".
fn cannot_say(what: &str, still_building: bool) -> String {
    match still_building {
        false => format!("Your node cannot say whether {what} gone. Turn on its transaction index (txindex=1), or use another server for this."),
        true => format!("Your node cannot say yet whether {what} gone: it is still building its transaction index. Try again when it is done, or use another server for this."),
    }
}

/// Instead of [`waiting_text`].
pub fn waiting_cannot_say(still_building: bool) -> String {
    format!("{} {}", waiting_text(false, NbkGiveUp::NotOffered), cannot_say("this is", still_building))
}

/// Instead of [`MISSING`]: the answer to the node's own search of its chain was lost, as when that takes
/// longer than Graffito waits, and the node keeps no word of how it ended. To search again with it does
/// not help.
pub const MISSING_UNSEEN_END: &str = "They were in a block before, and may still be there. Your node started a search of its whole chain for this notebook, but Graffito did not get the result. Searching again with this node does not help. Use another server for this.";

/// Instead of [`MISSING`].
pub fn missing_cannot_say(still_building: bool) -> String {
    format!("They were in a block before. {}", cannot_say("they are", still_building))
}

/// All of them end with the same warning: nothing here is proof that it cannot arrive.
pub fn lost_text(why: NbkWhyLost) -> String {
    let seen = |n: u32| if n == 1 { "1 confirmation".into() } else { format!("{} confirmations", commas(n.into())) };
    let what = match why {
        NbkWhyLost::CoinSpent { confirmations } => {
            format!("Another transaction used its bitcoin, with {}.", seen(confirmations))
        }
        NbkWhyLost::CoinNeverMade { confirmations } => {
            format!("The payment it uses was replaced by another one, with {}.", seen(confirmations))
        }
        NbkWhyLost::BuiltOnLost => "It uses bitcoin of another one that was lost.".into(),
        NbkWhyLost::GivenUp => "You gave it up.".into(),
    };
    format!("{what} It may still arrive, so be careful before you send it again.")
}

/// The notebook was made or restored from a search of the owner's node that nobody saw end, and no
/// other one has settled that. It stops nothing. `here`: the server that is set now is that node, and it
/// was so again. Then to search again with it does not help, and there is no button. Otherwise nothing is
/// said of the server: that search can be of another one.
pub fn search_end_not_seen(here: bool) -> NbkWaitsFor {
    let (text, way_out) = match here {
        true => ("Your node started a search of its chain for this notebook, but Graffito did not get the result. If another device with your recovery phrase has used this notebook, some of it may be missing here. Use another server once to check.", NbkWayOut::Nothing),
        false => ("It is not known whether an earlier search found all of this notebook. If another device with your recovery phrase has used it, some of it may be missing here. Search again to check. If you see this again after that, use another server.", NbkWayOut::SearchAgain),
    };
    NbkWaitsFor { why: NbkWhy::ScanIncomplete, stops: NbkStops::Nothing, notice: notice("Maybe not everything was found", text, way_out) }
}

/// The same for the search for notebooks that found none.
pub fn notebooks_end_not_seen() -> NbkNotice {
    notice("Maybe not everything was found", "Your node started a search of its chain for your notebooks, but Graffito did not get the result. If you have used your recovery phrase before, notebooks may be missing here. Use another server once to check.", NbkWayOut::Nothing)
}

pub fn waits_for(why: NbkWhy, stops: NbkStops) -> NbkWaitsFor {
    use NbkWayOut::*;
    let (title, text, way_out) = match why {
        NbkWhy::SentNotFound => (
            "Something you sent was not found",
            "The server does not show it. Look again. If it never shows it, you can give it up.",
            TryAgain,
        ),
        NbkWhy::TwoSpends => (
            "Two transactions use the same bitcoin",
            "Only one of them can count. This ends when one is in a block.",
            Nothing,
        ),
        NbkWhy::SignatureWrong => {
            ("A transaction could not be checked", "It came without a right signature. Look again.", TryAgain)
        }
        NbkWhy::OrderNotKnown => (
            "The order of two transactions is not known",
            "Both are in one block, and the server did not say which came first. Look again, or use another server.",
            TryAgain,
        ),
        NbkWhy::ScanIncomplete => (
            "Something of this notebook is missing",
            "The server does not show everything it should. Search the whole notebook again.",
            SearchAgain,
        ),
        NbkWhy::ChainEnded => (
            "The server shows this notebook as closed",
            "Your next note opens it again. Contacts then need your new contact card.",
            Nothing,
        ),
        NbkWhy::ChainBroken => (
            "Another app used this notebook",
            "It has the same recovery phrase. If that was not you, somebody else may have your phrase. Contacts need your new contact card.",
            Nothing,
        ),
        NbkWhy::ChainPassedOn => (
            "Your change went to somebody else",
            "Another app with your recovery phrase sent it. If that was not you, somebody else may have your phrase. Contacts need your new contact card and should not trust the old one.",
            Nothing,
        ),
        NbkWhy::CardsMadeAgain => (
            "Your contact cards were found again",
            "They come from the chain. Look whether each one is yours.",
            Nothing,
        ),
        NbkWhy::CardNameNeeded => (
            "What was the name on your contact card?",
            "The chain does not show it. Type it as it was, or record a card again.",
            NameCard,
        ),
        NbkWhy::CardMissing => (
            "One of your contact cards was not found",
            "The server does not show it. Search the whole notebook again.",
            SearchAgain,
        ),
        NbkWhy::CardChainNotOpen => (
            "Your contact card has to be recorded again",
            "Contacts could not check a note by the old one.",
            RecordCard,
        ),
        NbkWhy::CardWithoutProof => (
            "Your contact card has to be recorded again",
            "The old one does not say that your notes carry a sender proof. If you did not record it like that, somebody else may have your recovery phrase.",
            RecordCard,
        ),
        NbkWhy::DiskRefused => {
            ("This notebook could not be saved", "The storage of this device gave no answer.", TryAgain)
        }
        NbkWhy::FilesBusy => ("This notebook is in use", "Another copy of Graffito has it open.", TryAgain),
        NbkWhy::BackupNotOff => (
            "This notebook could not be saved",
            "The system did not let Graffito keep it out of the backup of this device.",
            TryAgain,
        ),
        NbkWhy::FileChanged => ("This notebook has changed", "It has to be read again.", TryAgain),
        NbkWhy::EarlierNotSure => (
            "Something you sent is not sure yet",
            "It is not known whether it was sent. You can send again when that is known.",
            TryAgain,
        ),
        NbkWhy::LostNotTold => {
            ("Something you sent was lost", "Look at it before you send anything else.", LookAtLost)
        }
        NbkWhy::ServerProofWrong => (
            "The server’s answers do not fit together",
            "It says that something you sent cannot arrive, but does not show it. Look again, or use another server.",
            TryAgain,
        ),
        NbkWhy::AddressesWrong => (
            "The addresses of this notebook do not fit",
            "Search the whole notebook again.",
            SearchAgain,
        ),
        NbkWhy::ProgramError => {
            ("Something went wrong in Graffito", "Close Graffito and open it again.", Nothing)
        }
    };
    NbkWaitsFor { why, stops, notice: notice(title, text, way_out) }
}

pub fn add_intro(name: &str) -> String {
    format!("Send bitcoin to this address to add it to “{name}”.")
}

/// Under the address. A new one stays until it is paid, so it does not say "next time".
pub fn address_note(state: NbkAddress) -> &'static str {
    match state {
        NbkAddress::NotAsked | NbkAddress::NotYet { .. } => "",
        NbkAddress::New => "This address is new. After a payment you get another one.",
        NbkAddress::ShownAgain => "",
        NbkAddress::FreshAfterUsed => "",
        NbkAddress::UsedAnyway => "",
    }
}

pub fn address_notice(state: NbkAddress) -> NbkNotice {
    use NbkWayOut::*;
    const LINKS: &str =
        "That address has already received bitcoin. Using it again makes it easier to link your payments.";
    match state {
        NbkAddress::NotAsked | NbkAddress::New => NbkNotice::default(),
        NbkAddress::NotYet { why } => match why {
            NbkNoAddress::Locked => notice("Locked", "Unlock to get an address.", Unlock),
            NbkNoAddress::StillSearching => {
                notice("No address yet", "You get one when the search for this notebook is done.", Nothing)
            }
            NbkNoAddress::TooManyUnpaid => notice(
                "No new address now",
                "Too many addresses of this notebook wait for a payment. You get a new one when a payment is in a block.",
                TryAgain,
            ),
            NbkNoAddress::NewerApp => {
                notice("Update Graffito", "A newer version of Graffito wrote this notebook.", Nothing)
            }
            NbkNoAddress::DiskRefused => {
                notice("No address now", "The storage of this device gave no answer.", TryAgain)
            }
        },
        NbkAddress::ShownAgain => notice(
            "You have seen this address before",
            "A payment to it was on its way and is gone. Whoever sent it knows this address.",
            Nothing,
        ),
        NbkAddress::FreshAfterUsed => notice("Used before. Here is a fresh one.", LINKS, Nothing),
        NbkAddress::UsedAnyway => notice(
            "Used before",
            "This address has already received bitcoin. Using it again makes it easier to link your payments.",
            Nothing,
        ),
    }
}

pub fn incoming_line(n: u64) -> String {
    format!("{} on the way. Waits for a block.", sats(n))
}
