//! From what the engine says of contact cards to the types of `view/nbk_cards.rs`. No key here.
//!
//! No function here has a rest arm: something new in the engine stops this from compiling.

use app_core::notebook_cards as engine;
use app_core::notebook_state::{ContactChain, Latest, Stands};
use app_core::notes_core::note_format::build::MIN_CHANGE;
use app_core::notes_core::note_format::card::CardError;
use app_core::notes_core::note_format::hand_over::HandOverError;

use super::nbk_facts::id_text;
use super::nbk_review::{own_cards, refused};
use crate::copy::notebooks_cards as text;
use crate::view::*;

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

fn why_record(why: engine::WhyRecord) -> NbkWhyRecord {
    match why {
        engine::WhyRecord::ChainIsNotOpen => NbkWhyRecord::ChainIsNotOpen,
        engine::WhyRecord::WithoutProof => NbkWhyRecord::WithoutProof,
        engine::WhyRecord::CannotName => NbkWhyRecord::CannotName,
    }
}

pub(super) fn no_card(why: &engine::NoCard) -> NbkNoCard {
    use engine::NoCard as N;
    match why {
        N::Refused(why) => NbkNoCard::Refused { why: refused(why) },
        N::CardsNotKnown(why) => NbkNoCard::CardsNotKnown { why: own_cards(why) },
        N::GoneCardNotTold => NbkNoCard::GoneCardNotTold,
        N::ProofSetting => NbkNoCard::ProofSetting,
        N::PayMailboxFirst(index) => NbkNoCard::PayAddressFirst { index: *index, least: MIN_CHANGE },
        N::PaymentWaits(index) => NbkNoCard::PaymentWaits { index: *index },
        N::Card(why) => NbkNoCard::Fault { why: fault(*why) },
        N::NoCardYet => NbkNoCard::NoCardYet,
        N::RecordFirst(why) => NbkNoCard::RecordFirst { why: why_record(*why) },
        N::NotThisCard => NbkNoCard::NotThisCard,
    }
}

pub(super) fn still_waits(why: &engine::StillWaits) -> NbkStillWaits {
    match why {
        engine::StillWaits::RecordInABlock => NbkStillWaits::CardInABlock,
        engine::StillWaits::PaymentInABlock(index) => NbkStillWaits::PaymentInABlock { index: *index },
    }
}

pub(super) fn not_taken(why: engine::NotTaken) -> NbkNotTaken {
    match why {
        engine::NotTaken::Ours => NbkNotTaken::Ours,
        engine::NotTaken::OfContact(contact) => NbkNotTaken::OfContact { contact },
        engine::NotTaken::NamedBy(contact) => NbkNotTaken::NamedBy { contact },
        engine::NotTaken::OldKeys => NbkNotTaken::OldKeys,
        engine::NotTaken::StoppedBefore => NbkNotTaken::StoppedBefore,
    }
}

/// The other contact in it.
pub(super) fn other_in(why: NbkNotTaken) -> Option<u32> {
    match why {
        NbkNotTaken::OfContact { contact } | NbkNotTaken::NamedBy { contact } => Some(contact),
        NbkNotTaken::Ours | NbkNotTaken::OldKeys | NbkNotTaken::StoppedBefore => None,
    }
}

pub(super) fn why_asked(why: engine::WhyAsked) -> NbkWhyAsked {
    match why {
        engine::WhyAsked::NewContact => NbkWhyAsked::NewContact,
        engine::WhyAsked::ChainBroken => NbkWhyAsked::ChainBroken,
        engine::WhyAsked::ChainEnded => NbkWhyAsked::ChainEnded,
        engine::WhyAsked::OtherChain => NbkWhyAsked::OtherChain,
        engine::WhyAsked::WithoutProof => NbkWhyAsked::WithoutProof,
        engine::WhyAsked::NotTheNextCard => NbkWhyAsked::NotTheNextCard,
        engine::WhyAsked::NotTaken(why) => NbkWhyAsked::NotTaken { why: not_taken(why) },
    }
}

pub(super) fn contacts_see(see: engine::ContactsSee) -> NbkContactsSee {
    match see {
        engine::ContactsSee::FirstCard => NbkContactsSee::FirstCard,
        engine::ContactsSee::NothingNew => NbkContactsSee::NothingNew,
        engine::ContactsSee::TakesItsPlace { when_handed_over } => NbkContactsSee::TakesItsPlace { when_shared: when_handed_over },
        engine::ContactsSee::Asked(why) => NbkContactsSee::Asked { why: why_asked(why) },
        engine::ContactsSee::NotKnown => NbkContactsSee::NotKnown,
    }
}

pub(super) fn chain_over(over: engine::Over) -> NbkContactChain {
    match over {
        engine::Over::Broken => NbkContactChain::Broken,
        engine::Over::Ended => NbkContactChain::Ended,
    }
}

pub(super) fn contact_chain(chain: ContactChain) -> NbkContactChain {
    match chain {
        ContactChain::Checked => NbkContactChain::Checked,
        ContactChain::Waiting => NbkContactChain::Waiting,
        ContactChain::NotChecked => NbkContactChain::NotChecked,
        ContactChain::NotRecorded => NbkContactChain::NotRecorded,
        ContactChain::ServerContradictsItself => NbkContactChain::ServerContradictsItself,
        ContactChain::Broken => NbkContactChain::Broken,
        ContactChain::Ended => NbkContactChain::Ended,
    }
}

pub(super) fn own_chain(latest: &Latest) -> NbkOwnChain {
    let stands = match latest.stands {
        Stands::Open => NbkStands::Open,
        Stands::Ended => NbkStands::Ended,
        Stands::Broken => NbkStands::Broken,
        Stands::PassedOn => NbkStands::PassedOn,
    };
    NbkOwnChain { stands, by: id_text(&latest.by), waits: latest.waits, text: text::own_chain(stands, latest.waits) }
}

pub(super) fn not_accepted(why: engine::NotAccepted) -> NbkNotAccepted {
    use engine::NotAccepted as N;
    match why {
        N::Refused(HandOverError::Unreadable) => NbkNotAccepted::Unreadable,
        N::Refused(HandOverError::Card(why)) => NbkNotAccepted::Fault { why: fault(why) },
        N::Refused(HandOverError::NotThatTransaction) => NbkNotAccepted::NotThatTransaction,
        N::Refused(HandOverError::NotRecorded) => NbkNotAccepted::NotRecorded,
        N::NotSigned => NbkNotAccepted::NotSigned,
        N::OwnMailbox => NbkNotAccepted::OwnAddress,
        N::Unfinished(why) => NbkNotAccepted::Unfinished { why: unfinished(why) },
        N::Number => NbkNotAccepted::WrongContact,
        N::MixedUp => NbkNotAccepted::MixedUp,
    }
}

fn unfinished(why: engine::Unfinished) -> NbkUnfinished {
    use engine::Unfinished as U;
    match why {
        U::NotFound => NbkUnfinished::NotFound,
        U::NoAnswer => NbkUnfinished::NoAnswer,
        U::WrongAnswer => NbkUnfinished::WrongAnswer,
        U::WaitsForABlock => NbkUnfinished::WaitsForABlock,
        U::ChainNotChecked => NbkUnfinished::ChainNotChecked,
        U::ChainWaits => NbkUnfinished::ChainWaits,
        U::ServerContradictsItself => NbkUnfinished::ServerContradictsItself,
    }
}
