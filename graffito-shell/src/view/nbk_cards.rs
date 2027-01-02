//! Contact cards, contacts, who sent a note, closing a notebook and the bitcoin of all notebooks
//! (`docs/plans/native-ui-contracts.d/2026-12-29-03-new-notebooks-cards.md`). Native-only: no
//! Slint twin.
//!
//! What was typed or pasted (a card, a name, an address) is a [`Secret`] here, and so is what is
//! handed over of the own card. `Debug` of these views withholds names of people and cards,
//! addresses, check words, cards and every text that can have one of them in it: it shows how long
//! they are. The texts next to the facts come from `crate::copy::notebooks_cards`; decide on the
//! facts, never on a text.
//!
//! What is proven about the sender of a note is [`NbkNote::proven`] and nothing here: a contact
//! whose words were compared, a mark of the owner and a card behind a note do not prove it.
//!
//! `app/nbk_cards.rs` fills those of the own card and of contacts, `app/nbk_note.rs` that of one note,
//! `app/nbk_close.rs` those of closing, of the received sats and of the bitcoin of all. What a lock
//! leaves of them is in `app/nbk.rs`.

use super::nbk_write::NoticeShape;
use super::{
    NbkAfter, NbkAsk, NbkCard, NbkClosed, NbkFields, NbkHasCard, NbkNote, NbkNotice, NbkPerson, NbkPlace, NbkQuestion,
    NbkRefused, NbkReviewView, NbkStatus, NbkStays, NbkWhat, NbkWhy,
};
use crate::copy::notebooks_cards as text;
use crate::qr::QrMatrix;
use crate::secret::Secret;
use core::fmt;

/// `Debug` that takes the struct apart without `..`: a new field has to be put on one side. The
/// first list is printed, of the second only how long each is, of the notices all but the text.
macro_rules! debug_withholds {
    ($name:ident { $($shown:ident),* ; $($long:ident),* ; $($notice:ident),* }) => {
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                let $name { $($shown,)* $($long,)* $($notice,)* } = self;
                f.debug_struct(stringify!($name))
                    $(.field(stringify!($shown), $shown))*
                    $(.field(concat!(stringify!($long), "_len"), &$long.len()))*
                    $(.field(stringify!($notice), &NoticeShape($notice)))*
                    .finish()
            }
        }
    };
}

// --- cards ---

/// The eight check words of a card (NOTE-FORMAT 7.5), always all of them, in order and with their
/// numbers from 1. `Debug` withholds them.
#[derive(Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCheckWords {
    /// Eight, or none.
    pub words: Vec<String>,
    /// That they are not a recovery phrase. Shown wherever the words are; empty exactly without
    /// them.
    pub not_a_phrase: String,
}
debug_withholds!(NbkCheckWords { ; words, not_a_phrase ; });

impl NbkCheckWords {
    /// The one way to fill both.
    pub fn of(words: [&str; 8]) -> Self {
        NbkCheckWords { words: words.map(String::from).to_vec(), not_a_phrase: text::NOT_A_PHRASE.into() }
    }
}

/// What of the own card stands on the chain, for anyone to read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkCardForm {
    /// Only its fingerprint. The card itself goes as a file, a long link or a moving code.
    #[default]
    Hash,
    /// The whole card, with its name. It goes as a short link or a still code.
    Whole,
    /// The fingerprint behind a public note. No page offers it yet.
    HashBehindNote,
}

/// Which own card is recorded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWhichCard {
    /// The first one, or the one after the present one, with other keys and another address.
    #[default]
    Next,
    /// The present one once more: another name, the sender proof turned on or off, the whole card
    /// instead of its fingerprint, or a chain that is not open any more.
    Again,
}

/// Whether private notes carry the sender proof.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkSenderProof {
    #[default]
    On,
    Off,
    /// On, after a restore. It is NOT known whether the owner had turned it off before, and no text
    /// says that it was. Asked once: [`NbkCardAsk::ProofAfterRestore`].
    OnAskOnce,
}

/// Why the own card has to be recorded again before it is of use to anybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWhyRecord {
    ChainIsNotOpen,
    /// It lacks the promise of a sender proof although that is on: somebody else may have recorded it.
    WithoutProof,
    CannotName,
}

/// What is wrong inside of a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkCardFault {
    Length,
    OtherNetwork,
    PrivacyKey,
    ProofKey,
    NextCard,
    /// Too long, or not on one line.
    Name,
}

/// Why no own card was made or handed over. Nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNoCard {
    /// As for every other transaction of the notebook, also `Locked`.
    Refused { why: NbkRefused },
    /// It is not known which own cards there are.
    CardsNotKnown { why: NbkWhy },
    /// A card is gone, may still arrive, and the owner was not told: [`NbkCardAsk::GoneCards`].
    GoneCardNotTold,
    /// The setting and the card that is to be made do not say the same.
    ProofSetting,
    /// The address with this number has to get at least `least` sats first (the engine only names the
    /// address; the amount is its constant `MIN_CHANGE`), or a restore would not
    /// find what is sent to the new card.
    PayAddressFirst { index: u32, least: u64 },
    /// That payment is in no block yet.
    PaymentWaits { index: u32 },
    Fault { why: NbkCardFault },
    /// This notebook has no card.
    NoCardYet,
    RecordFirst { why: NbkWhyRecord },
    /// An error of the program.
    NotThisCard,
}

impl NbkNoCard {
    /// Whether the same card can be asked for once more, as [`NbkRefused::needs_a_change`] says it of a
    /// note: it can be over by itself, by the next look or by what the owner does elsewhere.
    pub(crate) fn can_pass(&self) -> bool {
        match self {
            NbkNoCard::Refused { why: NbkRefused::Locked } => false,
            NbkNoCard::Refused { why } => !why.needs_a_change(),
            NbkNoCard::CardsNotKnown { .. } | NbkNoCard::GoneCardNotTold | NbkNoCard::ProofSetting => true,
            NbkNoCard::PayAddressFirst { .. } | NbkNoCard::PaymentWaits { .. } => true,
            NbkNoCard::Fault { .. } | NbkNoCard::NoCardYet | NbkNoCard::RecordFirst { .. } | NbkNoCard::NotThisCard => false,
        }
    }
}

/// What a card waits for before it can be shared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkStillWaits {
    /// Its transaction is in no block. If that is replaced, the card has to be recorded again.
    CardInABlock,
    /// The payment to the address with this number.
    PaymentInABlock { index: u32 },
}

/// An own card that a restore found on the chain. The owner looks at name and sender proof:
/// somebody with the recovery phrase can have recorded it.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkRestoredCard {
    pub number: u8,
    pub name: String,
    pub sender_proof: bool,
    pub line: String,
}
debug_withholds!(NbkRestoredCard { number, sender_proof ; name, line ; });

/// A card record on the chain of this notebook that was not made on this device, and that is not
/// taken for an own card.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCardNotMadeHere {
    /// The id of its transaction.
    pub id: String,
    /// Empty: only a fingerprint is there, or it has no name. It proves nothing.
    pub name: String,
    pub line: String,
}
debug_withholds!(NbkCardNotMadeHere { id ; name, line ; });

/// How the chain with the newest own card stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkStands {
    Open,
    Ended,
    Broken,
    /// The change went to somebody else, and with it the chain.
    PassedOn,
}

#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkOwnChain {
    pub stands: NbkStands,
    /// The id of the transaction that made it so.
    pub by: String,
    /// It is in no block: as long as that holds, the owner can still replace it.
    pub waits: bool,
    /// Empty for an open one.
    pub text: String,
}

/// What a contact gets to see who has the card before this one and follows this notebook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkContactsSee {
    /// There was no card before.
    FirstCard,
    /// The same card once more.
    NothingNew,
    /// Their app takes it over. `when_shared`: only once they are given it.
    TakesItsPlace { when_shared: bool },
    /// Their app asks, and they have to compare the words again.
    Asked { why: NbkWhyAsked },
    /// Expect that they are asked.
    NotKnown,
}

/// Why a card is not taken over without asking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWhyAsked {
    NewContact,
    /// What the server shows, and it can hide the truth. A text says what was found, not that it
    /// happened. The same for the next two.
    ChainBroken,
    ChainEnded,
    OtherChain,
    /// The card before promises the sender proof, and this one does not.
    WithoutProof,
    NotTheNextCard,
    NotTaken { why: NbkNotTaken },
}

/// Why the next card of a contact was not taken over. Nothing more is taken over for this contact
/// until the owner accepts a card by hand. The reason is known when it is found; later only
/// `StoppedBefore` is, since the engine does not save it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNotTaken {
    /// It has a key or an address of this notebook itself.
    Ours,
    /// It has a key or the address of a card of this other contact: one of the two is a copy, or
    /// both are the same notebook. Which cannot be told, and no text says it.
    OfContact { contact: u32 },
    /// This other contact's card names the same next one. As above.
    NamedBy { contact: u32 },
    /// It has a key or the address of another card that this contact had.
    OldKeys,
    StoppedBefore,
}

// --- questions about the own card ---

/// A question about the own cards of one notebook, over the page. Answered with
/// `NbkAction::AnswerCard`. No answer sends or records anything.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkCardAsk {
    #[default]
    Nothing,
    TurnOffProof,
    /// Once after a restore. The sender proof is on until the owner says otherwise.
    ProofAfterRestore,
    /// Cards that are gone may still arrive. A yes counts only for the cards in
    /// [`NbkCardQuestion::cards`].
    GoneCards,
    /// The present card was found by a restore and not made on this device.
    FoundCard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkCardAnswer {
    /// Also back. Nothing changes: the sender proof stays as it is, and after a restore it is on
    /// and is asked about again; no card is made or shared.
    NotNow,
    /// The sender proof is on. It settles the question after a restore.
    KeepOn,
    /// After `ProofAfterRestore` it only asks `TurnOffProof`. There it sets the setting to off, and
    /// that is all: the card on the chain stays as it is until the owner records it again.
    TurnOff,
    /// Go on to the review of the new card although these cards may still arrive.
    AllTheSame,
    /// The found card is the owner's: it can be shared.
    ItIsMine,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCardAnswerButton {
    pub answer: NbkCardAnswer,
    pub label: String,
}

#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCardQuestion {
    pub ask: NbkCardAsk,
    pub title: String,
    pub text: String,
    /// What the question is about. Their `key`s go back in the answer: another list counts for
    /// nothing. Empty for the sender proof.
    pub cards: Vec<NbkCard>,
    /// In the order to show them. The first one changes nothing. Empty exactly for `Nothing`.
    pub answers: Vec<NbkCardAnswerButton>,
}

impl NbkCardQuestion {
    /// Whether `NbkAction::AnswerCard` with these is an answer to this question: the same question,
    /// exactly the cards that were shown, and one of its answers. A question about cards without a
    /// card takes none, since nobody could say what was answered.
    pub fn takes(&self, ask: NbkCardAsk, keys: &[String], answer: NbkCardAnswer) -> bool {
        let about_cards = match ask {
            NbkCardAsk::Nothing => return false,
            NbkCardAsk::TurnOffProof | NbkCardAsk::ProofAfterRestore => false,
            NbkCardAsk::GoneCards | NbkCardAsk::FoundCard => true,
        };
        self.ask == ask
            && about_cards != keys.is_empty()
            && self.cards.iter().map(|c| &c.key).eq(keys)
            && self.answers.iter().any(|a| a.answer == answer)
    }
}

/// The names of the cards are withheld here, although [`NbkCard`] shows them.
impl fmt::Debug for NbkCardQuestion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkCardQuestion { ask, title, text, cards, answers } = self;
        f.debug_struct("NbkCardQuestion")
            .field("ask", ask)
            .field("title", title)
            .field("text_len", &text.len())
            .field("cards_len", &cards.len())
            .field("answers", answers)
            .finish()
    }
}

// --- the pages of the own card ---

/// What there is of the own card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkOwnCardState {
    #[default]
    NotKnown,
    /// See [`NbkOwnCardView::refused`]: also when there is none yet.
    Refused,
    /// See [`NbkOwnCardView::waits`].
    Waits,
    Ready,
}

/// Page "My contact card" (`Route::NbkOwnCard`).
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkOwnCardView {
    pub number: u32,
    pub name: String,
    pub state: NbkOwnCardState,
    /// "People who have this card can send you private notes. …" Empty unless `Ready`.
    pub intro: String,
    /// From 0, not shown.
    pub card_number: Option<u8>,
    /// The name on the card, which anybody who gets the card reads. Another one takes a new record.
    pub card_name: String,
    pub form: NbkCardForm,
    /// The card that was read back has the promise of a sender proof.
    pub sender_proof: bool,
    /// False: a restore found it. Then [`NbkCardAsk::FoundCard`] is asked before it can be shared.
    pub made_here: bool,
    /// The owner said "It is my card" about THIS card. NO SOURCE yet: the engine does not keep it.
    pub accepted: bool,
    /// Where its record is.
    pub place: NbkPlace,
    /// What is shared: the short or the long link. Empty unless [`Self::can_share`].
    pub link: Secret,
    /// The parts of the QR code, one after the other in a loop; a still code has one. NO SOURCE yet
    /// for more than one: the engine gives the whole link. Empty unless `can_share`.
    pub qr: Vec<QrMatrix>,
    /// How to hold it. Empty without a code.
    pub qr_text: String,
    /// To read to the other person. Empty unless `can_share`.
    pub words: NbkCheckWords,
    /// [`Self::may_share`]. While it is false there is nothing to share here.
    pub can_share: bool,
    /// All that it waits for.
    pub waits: Vec<NbkStillWaits>,
    pub refused: Option<NbkNoCard>,
    /// Why there is nothing to share: it waits, or it was refused. With `Ready`: the last answer was not
    /// saved, and the question is there still.
    pub notice: NbkNotice,
    /// "Make a contact card…", "Record it again…". Empty: not offered.
    pub record_button: String,
    /// "Put your card on Bitcoin", and what that gives. Empty: it is there, or there is no card.
    pub publish_button: String,
    pub publish_text: String,
    /// After a restore, all own cards that were found, and what to look for.
    pub restored: Vec<NbkRestoredCard>,
    pub restored_text: String,
    pub not_made_here: Vec<NbkCardNotMadeHere>,
    pub not_made_here_text: String,
    /// `None`: there is none yet, or it is not known.
    pub chain: Option<NbkOwnChain>,
    pub question: NbkCardQuestion,
}
debug_withholds!(NbkOwnCardView {
    number, name, state, intro, card_number, form, sender_proof, made_here, accepted, place, link, qr_text, words, can_share, waits,
    refused, record_button, publish_button, publish_text, restored, restored_text, not_made_here, not_made_here_text, chain, question;
    card_name, qr;
    notice
});

impl NbkOwnCardView {
    /// THE definition of [`Self::can_share`]. A card that is not known to be the owner's is not shared,
    /// also when nothing is asked.
    pub fn may_share(&self) -> bool {
        self.state == NbkOwnCardState::Ready
            && (self.made_here || self.accepted)
            && self.question.ask == NbkCardAsk::Nothing
    }

    /// No link, no code, no check word and no name is left.
    pub fn lock(&mut self) {
        let why = locked_card();
        *self = NbkOwnCardView {
            number: self.number,
            name: core::mem::take(&mut self.name),
            state: NbkOwnCardState::Refused,
            notice: text::no_card(&why),
            refused: Some(why),
            ..Default::default()
        };
    }

    /// Settles [`Self::can_share`], and takes away what could be shared if it is not to be.
    pub fn settle(&mut self) {
        self.can_share = self.may_share();
        if !self.can_share {
            self.link = Secret::default();
            self.qr.clear();
            self.qr_text.clear();
            self.words = NbkCheckWords::default();
        }
    }
}

/// Page to record an own card (`Route::NbkRecordCard`): the first one, a new one, the same one again
/// or the whole card. Nothing here was signed.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkRecordCardView {
    pub number: u32,
    pub name: String,
    pub which: NbkWhichCard,
    pub form: NbkCardForm,
    pub title: String,
    pub intro: String,
    /// "What you get", one line each. Empty: nothing beside the card itself.
    pub what_you_get: Vec<String>,
    /// `Clear` comes with an empty `card_name`: see [`Self::lock`].
    pub fields: NbkFields,
    /// What was typed as the name on the card. It can stay empty.
    pub card_name: Secret,
    /// The setting of the notebook. The card promises the same.
    pub sender_proof: NbkSenderProof,
    /// About what it costs. An estimate that has NO SOURCE yet: `None` is not known, never 0. What it
    /// costs is on the review.
    pub about: Option<u64>,
    pub cost_line: String,
    /// What anyone will see of it, forever.
    pub permanent: String,
    /// "Publish card…" or "Review new card".
    pub review_button: String,
    /// [`Self::may_review`]. True with a `refused`: the last review failed for that reason, and the
    /// same card can be reviewed again.
    pub can_review: bool,
    pub refused: Option<NbkNoCard>,
    pub refused_notice: NbkNotice,
    pub question: NbkCardQuestion,
    /// `NbkAsk::PayAgain` or nothing: something was lost and may still arrive, and this would be paid
    /// beside it. Asked after `question`, before anything is signed, and answered with
    /// `NbkAction::Answer` and an empty id, as on the page of writing.
    pub pay_again: NbkQuestion,
    /// As [`NbkCardSettingsView::move_received_button`], after a review that was refused for it.
    pub move_received_button: String,
}
debug_withholds!(NbkRecordCardView {
    number, name, which, form, title, intro, what_you_get, fields, card_name, sender_proof, about, cost_line,
    review_button, can_review, refused, question, pay_again, move_received_button;
    permanent;
    refused_notice
});

impl NbkRecordCardView {
    /// THE definition of [`Self::can_review`].
    pub fn may_review(&self) -> bool {
        self.refused.as_ref().is_none_or(NbkNoCard::can_pass)
            && self.question.ask == NbkCardAsk::Nothing
            && self.pay_again.ask == NbkAsk::Nothing
    }

    /// As [`super::NbkWriteView::lock`].
    pub fn lock(&mut self) {
        let why = locked_card();
        *self = NbkRecordCardView {
            number: self.number,
            name: core::mem::take(&mut self.name),
            refused_notice: text::no_card(&why),
            refused: Some(why),
            ..Default::default()
        };
    }
}

fn locked_card() -> NbkNoCard {
    NbkNoCard::Refused { why: NbkRefused::Locked }
}

/// Page "Card settings" (`Route::NbkCardSettings`).
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCardSettingsView {
    pub number: u32,
    pub name: String,
    pub sender_proof: NbkSenderProof,
    /// What it does. The same whether it is on or off.
    pub proof_text: String,
    /// What the present card on the chain promises. `None`: there is no card, or it is not known.
    /// It can differ from the setting until the card is recorded again.
    pub card_has_proof: Option<bool>,
    /// About what recording the card again costs, and what a private note costs more with the proof.
    /// Estimates that have NO SOURCE yet: `None` is not known, never 0.
    pub about: Option<u64>,
    pub about_per_note: Option<u64>,
    pub cost_text: String,
    /// The card has to be recorded again, and why. The button is that of `NbkNotice::way_out`.
    pub record_first: Option<NbkWhyRecord>,
    pub record_first_notice: NbkNotice,
    pub new_card_text: String,
    /// "Make a new card…"
    pub new_card_button: String,
    /// [`Self::may_make_card`]
    pub can_make_card: bool,
    pub refused: Option<NbkNoCard>,
    pub refused_notice: NbkNotice,
    pub question: NbkCardQuestion,
    /// "Move received sats…": the next card waits for that. It opens `Route::NbkReceivedSats` with
    /// `NbkAction::ReceivedSats`. Empty: it does not wait for it, or it is not known.
    pub move_received_button: String,
}
debug_withholds!(NbkCardSettingsView {
    number, name, sender_proof, proof_text, card_has_proof, about, about_per_note, cost_text, record_first, new_card_text,
    new_card_button, can_make_card, refused, question, move_received_button;
    ;
    record_first_notice, refused_notice
});

impl NbkCardSettingsView {
    /// THE definition of [`Self::can_make_card`].
    pub fn may_make_card(&self) -> bool {
        self.refused.is_none() && self.question.ask == NbkCardAsk::Nothing
    }
}

// --- contacts ---

/// Whether the owner compared the check words of this contact's card. It is about the card, and
/// says nothing about any one note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkCompared {
    /// There is no contact.
    #[default]
    NoContact,
    NotCompared,
    /// On the owner's word.
    Compared,
}

/// How the chain of a contact's present card stands, on the word of the server.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkContactChain {
    #[default]
    NotChecked,
    Checked,
    Waiting,
    /// The transaction of the card does not have it.
    NotRecorded,
    ServerContradictsItself,
    Broken,
    Ended,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkContactRow {
    pub person: NbkPerson,
    pub compared: NbkCompared,
    pub chain: NbkContactChain,
    /// The next card was not accepted, and nothing is taken over until the owner accepts one.
    pub stopped: bool,
    /// "Words not compared" first, wherever that is so, then the most pressing of the other two.
    pub line: String,
    /// In place of `line` where somebody is chosen as a recipient: first whether a private note is
    /// possible, "New card not compared · no private note yet".
    pub to_line: String,
}

/// Page "Contacts" (`Route::NbkContacts`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkContactsView {
    pub rows: Vec<NbkContactRow>,
    /// Instead of the rows when there is none. With rows it stands above them: the contacts of before
    /// were lost, and these are new. Until the next unlock.
    pub empty: NbkNotice,
    pub add_button: String,
}

impl NbkContactsView {
    /// No name of a contact is left.
    pub fn lock(&mut self) {
        *self = NbkContactsView { empty: text::locked(), ..Default::default() };
    }
}

/// Why a card that was given is not accepted. Nothing of it is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNotAccepted {
    Unreadable,
    Fault { why: NbkCardFault },
    NotThatTransaction,
    NotRecorded,
    NotSigned,
    /// It has an address or a key of this notebook, and is no card of it.
    OwnAddress,
    /// No answer yet: the same card can be looked at again.
    Unfinished { why: NbkUnfinished },
    /// An error of the program. The same for the next one.
    WrongContact,
    MixedUp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkUnfinished {
    NotFound,
    NoAnswer,
    WrongAnswer,
    /// The card itself is in no block. `NbkAddContactView::notice` has its name. Only "check again" and "add
    /// another card" (`NbkAction::CardText`, empty) are offered, and no field for a card.
    WaitsForABlock,
    ChainNotChecked,
    ChainWaits,
    ServerContradictsItself,
}

/// What became of a card that was given.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkLooked {
    /// None was given.
    #[default]
    NotAsked,
    Looking,
    YourOwn,
    /// A contact has it. `in_use`: it is the newest one of that contact.
    AlreadyHeld { person: NbkPerson, in_use: bool },
    /// It has something of a card of this contact: one of the two is a copy, or both are the same
    /// notebook. Never said which. Without this contact the card is looked at again.
    OfContact { person: NbkPerson },
    /// It is the next card of this contact, and nothing has to be asked. `compared`: of the contact.
    /// Taking the card does not change it, and the text begins with the doubt if there is one.
    Takes { person: NbkPerson, compared: NbkCompared },
    /// The owner decides, after comparing the words: see [`NbkAddContactView::why`].
    Asks,
    NotAccepted { why: NbkNotAccepted },
    /// The contacts have changed since: it is looked at again.
    LookAgain,
}

/// How a card is added.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkAddAs {
    /// "Words match": the owner says that all eight are the same.
    WordsMatch,
    /// Notes then say "Words not compared".
    WithoutComparing,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkAddButton {
    pub add: NbkAddAs,
    pub label: String,
}

/// Page "Add contact" (`Route::NbkAddContact`): a card that came in as text, link, file, code or
/// with a note.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkAddContactView {
    /// The contact for whom it is looked at. `None`: somebody new.
    pub whose: Option<NbkPerson>,
    /// `Clear` comes with both fields empty: see [`Self::lock`].
    pub fields: NbkFields,
    /// The pasted card or link, or the card of a file as a link. It goes back in `NbkAction::CardText` to
    /// check the same card again.
    pub card_text: Secret,
    pub looked: NbkLooked,
    pub title: String,
    pub text: String,
    /// The id of the card that is on the page, 64 hex digits (its hash). NEVER the card itself, its
    /// link or its name: `Debug` prints this field. It goes back in `NbkAction::AddCard`. Empty unless
    /// `Asks`.
    pub card: String,
    /// Written on the card by whoever made it. It proves nothing.
    pub card_name: String,
    /// What the card promises. `None`: there is no card to ask about.
    pub card_has_proof: Option<bool>,
    /// Why it is asked. `None` unless `Asks`.
    pub why: Option<NbkWhyAsked>,
    /// Empty for a new contact.
    pub why_text: String,
    /// It has the same keys as the card of the contact in `whose`, which is recorded elsewhere. That
    /// does not say who recorded it.
    pub same_keys: bool,
    /// Another contact has this name already. Said before the words. From the contacts of the
    /// app, not from the card.
    pub same_name: Option<NbkPerson>,
    pub same_name_text: String,
    /// The name for the contact, as typed. It starts as the name on the card, or with a number after
    /// it if there is one of that name.
    pub contact_name: Secret,
    pub contact_name_note: String,
    pub words: NbkCheckWords,
    /// "Do the words match?", and whom to ask.
    pub words_title: String,
    pub words_text: String,
    /// What to do if they differ, and that a card alone does not show who a person is.
    pub words_detail: String,
    /// Empty unless `Asks`.
    pub buttons: Vec<NbkAddButton>,
    /// What notes say after adding it without comparing.
    pub without_text: String,
    /// "Don’t add". Empty: only back.
    pub leave_button: String,
    pub notice: NbkNotice,
}
debug_withholds!(NbkAddContactView {
    whose, fields, card_text, looked, card, card_has_proof, why, same_keys, same_name, contact_name, words,
    words_title, buttons, leave_button;
    title, text, card_name, why_text, same_name_text, contact_name_note, words_text, words_detail, without_text;
    notice
});

impl NbkAddContactView {
    /// Nothing that was pasted, typed or found is left, and the client empties its fields.
    pub fn lock(&mut self) {
        *self = NbkAddContactView { notice: text::locked(), ..Default::default() };
    }
}

/// A question about one contact. Answered with `NbkAction::AnswerContact`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkContactAsk {
    #[default]
    Nothing,
    Remove,
    /// The owner said that the check words differ.
    WordsDiffer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkContactAnswer {
    /// Also back. The contact stays, and its words are as compared or not compared as before.
    NotNow,
    /// The contact and its cards leave this app. Notes stay.
    Remove,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkContactAnswerButton {
    pub answer: NbkContactAnswer,
    pub label: String,
}

#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkContactQuestion {
    pub ask: NbkContactAsk,
    pub title: String,
    pub text: String,
    pub answers: Vec<NbkContactAnswerButton>,
}
debug_withholds!(NbkContactQuestion { ask, title, answers ; text ; });

/// Page of one contact (`Route::NbkContact`).
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkContactView {
    /// `None`: no such contact, or locked.
    pub person: Option<NbkPerson>,
    /// `Clear` comes with an empty `name`: see [`Self::lock`].
    pub fields: NbkFields,
    /// The field for the name, as typed.
    pub name: Secret,
    pub compared: NbkCompared,
    /// "Words not compared. …" The doubt is first.
    pub compared_text: String,
    /// Empty: not offered, and `CompareWords` does nothing here. So it is when the notebook of the card has
    /// ended.
    pub compare_button: String,
    pub card_has_proof: bool,
    /// The newest card has another name than the contact. A proposal: the name stays until the owner
    /// changes it. Empty: none.
    pub proposed_name: String,
    pub proposed_name_text: String,
    pub chain: NbkContactChain,
    /// Empty: nothing to say.
    pub chain_text: String,
    /// The next card was not accepted. Nothing is taken over until the owner accepts one by hand.
    pub stopped: bool,
    /// Why, if it was found now. `None` with `stopped`: not known any more.
    pub not_taken: Option<NbkNotTaken>,
    /// The other contact in `not_taken`.
    pub other: Option<NbkPerson>,
    pub stopped_notice: NbkNotice,
    /// "Look at their new card…". Empty: not offered.
    pub new_card_button: String,
    /// Whether a private note can be sealed for them. `None`: not known, or locked.
    pub can_get_private: Option<NbkHasCard>,
    pub write_button: String,
    pub remove_button: String,
    pub notice: NbkNotice,
    pub question: NbkContactQuestion,
    /// Beside `write_button`, why it does nothing now: no private note is sealed for the card in use.
    /// Empty: it can be tapped.
    pub write_refused: String,
}
debug_withholds!(NbkContactView {
    person, fields, name, compared, compare_button, card_has_proof, chain, stopped, not_taken, other,
    new_card_button, can_get_private, remove_button, question;
    compared_text, chain_text, proposed_name, proposed_name_text, write_button, write_refused;
    stopped_notice, notice
});

impl NbkContactView {
    pub fn lock(&mut self) {
        *self = NbkContactView { notice: text::locked(), ..Default::default() };
    }
}

/// What the owner says about the check words of a contact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWordsSaid {
    Match,
    /// Only asks [`NbkContactAsk::WordsDiffer`].
    Differ,
}

/// Page "Compare words" (`Route::NbkCompare`) for a card that a contact has.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCompareView {
    pub person: Option<NbkPerson>,
    /// The id of the card whose words these are: as [`NbkAddContactView::card`], NEVER the card itself.
    /// It goes back in `NbkAction::WordsSaid`, so that a card that came since is not taken for the
    /// compared one.
    pub card: String,
    pub words: NbkCheckWords,
    pub text: String,
    /// What to do if they differ, and what that means for notes that were sent.
    pub if_different: String,
    pub match_button: String,
    pub differ_button: String,
    pub notice: NbkNotice,
}
debug_withholds!(NbkCompareView {
    person, card, words, match_button, differ_button ; text, if_different ; notice
});

impl NbkCompareView {
    pub fn lock(&mut self) {
        *self = NbkCompareView { notice: text::locked(), ..Default::default() };
    }
}

// --- who sent a note ---

/// What the owner can say about the sender of THIS note. Never of all notes of somebody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkMark {
    /// The sender is proven, or it is the owner's own note, or a note that cannot be read.
    #[default]
    Nothing,
    /// "Mark as verified": the note names a contact.
    Verify,
    /// "Mark who sent it…": nobody is named.
    Pick,
    /// It is marked. `Unmark` takes it back.
    Undo,
}

impl NbkMark {
    /// THE definition of [`NbkNoteView::mark`].
    pub fn of(note: &NbkNote) -> Self {
        use super::{NbkByYou, NbkFrom, NbkKind};
        if note.proven || !matches!(note.kind, NbkKind::Public | NbkKind::Private { .. }) {
            return NbkMark::Nothing;
        }
        match (&note.from, &note.by_you) {
            (NbkFrom::Myself, _) => NbkMark::Nothing,
            // A mark can always be taken back, whatever is known of the sender by now.
            (_, NbkByYou::Verified | NbkByYou::Picked { .. }) => NbkMark::Undo,
            // A contact is only not proven yet: a block settles it.
            (NbkFrom::Contact { .. } | NbkFrom::NotOpen { .. }, NbkByYou::Nothing) => NbkMark::Nothing,
            (NbkFrom::NotebookOf { .. } | NbkFrom::SaysItIsFrom { .. }, NbkByYou::Nothing) => NbkMark::Verify,
            (NbkFrom::Unknown, NbkByYou::Nothing) => NbkMark::Pick,
        }
    }

    /// Whether `NbkAction::MarkVerified` with these is about `note` as it is now. If the note names
    /// somebody else than the owner saw, it does nothing.
    pub fn verifies(note: &NbkNote, id: &str, contact: u32) -> bool {
        use super::NbkFrom;
        let named = match &note.from {
            NbkFrom::NotebookOf { person } | NbkFrom::SaysItIsFrom { person } => Some(person.contact),
            NbkFrom::Unknown | NbkFrom::Myself | NbkFrom::Contact { .. } | NbkFrom::NotOpen { .. } => None,
        };
        Self::of(note) == NbkMark::Verify && note.id == id && named == Some(contact)
    }
}

/// The card behind a note of an unknown sender. Whoever it belongs to is a stranger in every case,
/// and none of these says who sent the note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkCardBehind {
    #[default]
    NotAsked,
    /// The notebook of this card signed the note.
    SameNotebook,
    /// The server led to a card, and nothing connects it with the note.
    Hint,
    /// Only its fingerprint is on the chain.
    OnlyTheHash,
    NoCard,
    NotChecked,
}

/// The sheet "About the sender".
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkAboutSender {
    pub open: bool,
    /// The address that the note was sent from. NO SOURCE yet: the engine does not give one.
    /// `None`: not known, and then the sheet has nothing about an address.
    pub address: Option<String>,
    pub address_label: String,
    /// What an address does not say. Never empty beside one.
    pub address_note: String,
    pub behind: NbkCardBehind,
    /// Empty for `NotAsked`.
    pub behind_text: String,
    /// "Check this card". Empty: there is none to look at.
    pub behind_button: String,
    /// "Write to Ana". Only for a proven contact. Empty: not offered.
    pub write_button: String,
}

impl fmt::Debug for NbkAboutSender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkAboutSender { open, address, address_label, address_note, behind, behind_text, behind_button, write_button } = self;
        f.debug_struct("NbkAboutSender")
            .field("open", open)
            .field("address_len", &address.as_ref().map(String::len))
            .field("address_label", address_label)
            .field("address_note", address_note)
            .field("behind", behind)
            .field("behind_text", behind_text)
            .field("behind_button", behind_button)
            .field("write_button_len", &write_button.len())
            .finish()
    }
}

/// Where it stands with the password of the note on the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNotePassword {
    /// The note has none, or something else is missing.
    #[default]
    NotNeeded,
    Asked,
    /// The note is being opened with it. That can take some seconds.
    Working,
    /// It does not open the note: it is wrong, or the note is damaged. That cannot be told apart.
    Wrong,
    /// This device could not work out the key now. That says nothing about the password.
    NotEnoughMemory,
    /// The note is not there any more.
    LookAgain,
    /// The note is open until Graffito locks. The password is kept nowhere.
    Opened,
}

impl NbkNotePassword {
    /// What follows from the note alone.
    fn of(note: &NbkNote) -> Self {
        match (note.kind, note.closed) {
            (super::NbkKind::Private { .. }, Some(NbkClosed::PasswordNeeded)) => NbkNotePassword::Asked,
            (super::NbkKind::Private { password: true }, None) => NbkNotePassword::Opened,
            _ => NbkNotePassword::NotNeeded,
        }
    }

    /// There is a field for it on the page.
    fn is_typed(self) -> bool {
        match self {
            NbkNotePassword::Asked | NbkNotePassword::Working | NbkNotePassword::Wrong | NbkNotePassword::NotEnoughMemory => true,
            NbkNotePassword::NotNeeded | NbkNotePassword::LookAgain | NbkNotePassword::Opened => false,
        }
    }
}

/// Page of one note (`Route::NbkNotePage`).
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkNoteView {
    pub number: u32,
    pub name: String,
    /// As [`super::NbkView::shows_private_text`], and also while there is a field for the password. Set
    /// only by [`Self::set_note`] and [`Self::set_password`].
    pub shows_private_text: bool,
    /// Who it is from and whether that is proven stand here and nowhere else.
    pub note: NbkNote,
    /// Whether the words of the contact in `note.from` were compared. Not a proof about the note.
    pub compared: NbkCompared,
    /// "Sender confirmed", "Words not compared", "Names another contact card" (proven and
    /// compared, and the note names a card that is not the one of this contact), "Unknown sender", "Verified by you", "Picked by you", "You". Of a closed note "Not
    /// open yet", or "Cannot be opened" if it stays closed. Of a name that is not proven
    /// [`NbkNote::from_line`].
    pub sender_title: String,
    pub sender_text: String,
    /// "Compare words". Empty: not offered. Unlike on the page of the contact it stays when their notebook
    /// has ended: the words say whether this note is from them.
    pub compare_button: String,
    /// Set only by [`Self::set_note`].
    pub mark: NbkMark,
    /// Empty for `NbkMark::Nothing`.
    pub mark_button: String,
    /// "Who sent this note?" is open: the contacts to pick from.
    pub picking: bool,
    pub pick: Vec<NbkPerson>,
    /// Only while it is open.
    pub pick_title: String,
    pub pick_text: String,
    pub about: NbkAboutSender,
    /// This and all below are set only by [`Self::set_note`] and [`Self::set_password`].
    pub password_state: NbkNotePassword,
    /// `Clear` comes with an empty `password`: the client empties its field at once.
    pub fields: NbkFields,
    /// What was sent with `NbkAction::OpenWithPassword`, only until the note is open, Graffito is locked
    /// or the owner goes back.
    pub password: Secret,
    /// "This note needs a password.", and "Opening…" while one is tried. Empty: no password is asked for.
    pub password_title: String,
    /// Whom to ask for it, or that the note closes again.
    pub password_text: String,
    /// Why it is not open. Empty: nothing went wrong.
    pub password_error: String,
    /// "Open note". Empty: not offered, and `OpenWithPassword` is refused.
    pub open_button: String,
}
debug_withholds!(NbkNoteView {
    number, name, shows_private_text, note, compared, compare_button, mark, mark_button, picking, pick,
    pick_title, pick_text, about, password_state, fields, password, password_title, password_text, password_error, open_button;
    sender_title, sender_text;
});

impl NbkNoteView {
    /// Sets the note and all that follows from it. The one way to set any of it. What was typed stays
    /// only if it is the same note and it still needs its password.
    pub fn set_note(&mut self, note: NbkNote, compared: NbkCompared) {
        let same = self.note.id == note.id && self.password_state.is_typed() && NbkNotePassword::of(&note).is_typed();
        let (state, typed) = if same {
            (self.password_state, core::mem::take(&mut self.password))
        } else {
            (NbkNotePassword::of(&note), Secret::default())
        };
        self.mark = NbkMark::of(&note);
        self.mark_button = text::mark_button(self.mark).into();
        (self.sender_title, self.sender_text) = text::sender(&note, compared);
        self.compare_button = text::compare_button(&note, compared).into();
        self.compared = compared;
        self.note = note;
        self.set_password(state, typed);
    }

    /// How the opening goes on, and what was typed. A state that does not fit the note is not taken.
    pub fn set_password(&mut self, state: NbkNotePassword, typed: Secret) {
        let of_note = NbkNotePassword::of(&self.note);
        let fits = of_note == NbkNotePassword::Asked && state != NbkNotePassword::Opened && state != NbkNotePassword::NotNeeded;
        let state = if fits { state } else { of_note };
        self.password_state = state;
        self.password = if state.is_typed() { typed } else { Secret::default() };
        self.fields = if state.is_typed() { NbkFields::Typing } else { NbkFields::Clear };
        self.shows_private_text = self.note.is_private_and_open() || state.is_typed();
        self.password_title = match state {
            NbkNotePassword::Working => text::OPENING,
            _ if state.is_typed() => text::NEEDS_PASSWORD,
            _ => "",
        }
        .into();
        self.password_text = text::note_password(state, &self.note).into();
        self.password_error = text::password_error(state).into();
        self.open_button = text::open_button(state).into();
    }

    /// Whether `NbkAction::OpenWithPassword` for `id` is about this page. For another note it does
    /// nothing, and nothing while one is being opened.
    pub fn takes_password(&self, id: &str) -> bool {
        !self.open_button.is_empty() && self.note.id == id
    }

    /// The text and the password are gone, and so are the sheets. A public note stays.
    pub fn lock(&mut self) {
        self.picking = false;
        self.pick.clear();
        self.pick_title.clear();
        self.pick_text.clear();
        self.about = NbkAboutSender::default();
        if !matches!(self.note.kind, super::NbkKind::Private { .. }) {
            return;
        }
        let from = super::NbkFrom::NotOpen { notebook_of: None };
        let note = NbkNote {
            text: crate::copy::notebooks::note_text(self.note.kind, Some(NbkClosed::Locked), ""),
            closed: Some(NbkClosed::Locked),
            id: core::mem::take(&mut self.note.id),
            kind: self.note.kind,
            kind_line: core::mem::take(&mut self.note.kind_line),
            place: self.note.place,
            place_line: core::mem::take(&mut self.note.place_line),
            block_time: self.note.block_time,
            ..NbkNote::sent_by(from, None, super::NbkByYou::Nothing)
        };
        self.set_note(note, NbkCompared::NoContact);
    }
}

// --- closing ---

/// Where the bitcoin goes when the notebook is closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkCloseTo {
    #[default]
    NotChosen,
    Notebook { number: u32 },
    /// [`NbkCloseView::address`]
    Address,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCloseChoice {
    pub number: u32,
    pub name: String,
}

/// What a line of an amount is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkSum {
    InNotebook,
    NetworkFee,
    /// What cannot go along. Never part of what arrives.
    StaysBehind,
    Arrives,
    FromReceived,
    AddedToTheRest,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkSumLine {
    pub sum: NbkSum,
    pub label: String,
    /// "1,300 sats", or "Not known yet".
    pub amount: String,
}

/// Page "Close notebook" (`Route::NbkClose`). Its amounts are what the engine says of the transaction
/// that it made to look at; NONE is read from signed bytes, and none is worked out from the others.
/// What counts is on the review.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCloseView {
    pub number: u32,
    pub name: String,
    pub title: String,
    pub intro: String,
    pub to: NbkCloseTo,
    /// The other notebooks that can take it.
    pub notebooks: Vec<NbkCloseChoice>,
    /// `Clear` comes with an empty `address`: see [`Self::lock`].
    pub fields: NbkFields,
    /// As typed or pasted.
    pub address: Secret,
    pub in_notebook: Option<u64>,
    pub fee: Option<u64>,
    pub arrives: Option<u64>,
    pub lines: Vec<NbkSumLine>,
    /// What stays behind and why. Coins that a waiting transaction uses are in it, and never in its
    /// sum: closing does not wait for them.
    pub stays: NbkStays,
    /// About the small ones. Empty: none.
    pub stays_detail: String,
    /// What waiting transactions hold, by name. Empty: nothing.
    pub waiting_text: String,
    /// That bitcoin which arrives in the meantime stays in this notebook.
    pub arriving_text: String,
    pub contacts_text: String,
    pub review_button: String,
    pub can_review: bool,
    /// Also `JoinFirst`, `SearchFirst` and `WaitForABlock`: closing can take several steps.
    pub refused: Option<NbkRefused>,
    pub refused_notice: NbkNotice,
    /// Beside the button, in one line: what to do about `refused`. Empty: nothing.
    pub refused_short: String,
    /// `NbkAsk::PayAgain`, before anything is signed: answered with `NbkAction::Answer` and an empty id.
    pub pay_again: NbkQuestion,
}
debug_withholds!(NbkCloseView {
    number, name, title, intro, to, notebooks, fields, address, in_notebook, fee, arrives, lines, stays, stays_detail,
    waiting_text, arriving_text, contacts_text, review_button, can_review, refused, refused_short, pay_again;
    ;
    refused_notice
});

impl NbkCloseView {
    pub fn lock(&mut self) {
        *self = NbkCloseView {
            number: self.number,
            name: core::mem::take(&mut self.name),
            refused: Some(NbkRefused::Locked),
            refused_notice: text::close_refused(&NbkRefused::Locked),
            refused_short: text::close_refused_short(&NbkRefused::Locked),
            ..Default::default()
        };
    }
}

// --- the review of what is no note ---

/// Page of the review of a contact card, a step inside the notebook, or the end of it
/// (`Route::NbkStepReview`). `review` has the facts, read from the signed bytes as on
/// `Route::NbkReview`, and says at each field what is not. Its own button is always empty: this page
/// is sent with `NbkAction::SendStep`, never with `NbkAction::Send`. The question on `review`
/// (`NbkAsk::HighFee`) is answered with `NbkAction::Answer` and the id of `review`.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkStepReviewView {
    pub review: NbkReviewView,
    /// What contacts get to see of a card. NOT from the bytes: from the cards of the notebook.
    /// `None`: it has no card.
    pub contacts_see: Option<NbkContactsSee>,
    pub contacts_see_text: String,
    /// What the chosen place gets when the notebook is closed: the value of that output in the signed
    /// bytes. `None`: nothing is paid out by this one.
    pub arrives: Option<u64>,
    /// Empty without `arrives`.
    pub arrives_line: String,
    /// "Publish card", "Close notebook". Empty: nothing to send.
    pub send_button: String,
    /// [`Self::may_send`]. While it is false `SendStep` is refused, whatever its id.
    pub can_send: bool,
}
debug_withholds!(NbkStepReviewView {
    review, contacts_see, contacts_see_text, arrives, arrives_line, send_button, can_send ; ;
});

impl NbkStepReviewView {
    /// The one way to make one: the button follows from what the bytes are, and `review` loses its own.
    pub fn of(mut review: NbkReviewView, contacts_see: Option<NbkContactsSee>, arrives: Option<u64>) -> Self {
        review.send_button.clear();
        review.can_send = false;
        let mut out = NbkStepReviewView {
            contacts_see,
            contacts_see_text: contacts_see.map_or_else(String::new, text::contacts_see),
            arrives,
            arrives_line: arrives.map_or_else(String::new, text::arrives_line),
            send_button: text::step_button(&review.what, review.after, contacts_see.is_some()).into(),
            can_send: false,
            review,
        };
        out.can_send = out.may_send();
        out
    }

    /// THE definition of [`Self::can_send`].
    pub fn may_send(&self) -> bool {
        let r = &self.review;
        !r.id.is_empty()
            && !self.send_button.is_empty()
            && r.refused.is_none()
            && r.question.ask == NbkAsk::Nothing
            && !matches!(r.what, NbkWhat::Nothing | NbkWhat::CannotSend { .. })
    }
}

// --- the bitcoin of all notebooks ---

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkBitcoinRow {
    pub number: u32,
    pub name: String,
    /// As it was seen last. `None`: not known, never shown as 0. 0 only with [`Self::is_sure`]: what was
    /// empty the last time can have bitcoin by now.
    pub sats: Option<u64>,
    pub line: String,
    pub archived: bool,
    /// A server answered for the whole notebook since the unlock and since anything was sent, the end of that
    /// search was seen, what it said fits together, and no other one runs.
    pub is_sure: bool,
}

/// Why the bitcoin of all notebooks is not known as a whole, when it is not for one of the rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NbkNotWhole {
    /// The notebooks are closed, were not searched, or the search for them did not end well.
    Status(NbkStatus),
    /// That search stopped, and there are more notebooks.
    More,
    /// Nobody saw the search of the owner's node end.
    EndNotSeen,
}

/// Why rows are not sure, if it is the same for all of them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NbkWhyNotSure {
    /// Not searched since the unlock or since something was sent, or not read.
    #[default]
    Search,
    EndNotSeen,
    /// A server answered, and what it says of so many notebooks gives no answer. Their pages say what it is.
    NoAnswer(u32),
}

/// Page "Bitcoin" (`Route::NbkBitcoin`): what all notebooks have.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkBitcoinView {
    /// Of all rows. `None` as soon as one is not sure, and while it is not known whether there are more
    /// notebooks: a smaller sum is never shown as the whole. Set only by [`Self::of`].
    pub total: Option<u64>,
    /// "All notebooks: 34,345 sats"
    pub total_line: String,
    /// How many are not sure.
    pub not_known: u32,
    /// Empty: all are sure. [`Self::notice`] says the same with a way out.
    pub not_known_text: String,
    /// Also the archived ones, which can have bitcoin too.
    pub rows: Vec<NbkBitcoinRow>,
    /// Instead of the rows when there is none, and it is known that there is none. Else `notice` says why.
    pub empty_text: String,
    /// Why `total` is not known, and what helps. Empty exactly when it is known. "Try again" is
    /// `NbkAction::AllBitcoin` once more: it also looks at the archived ones.
    pub notice: NbkNotice,
    /// A search runs.
    pub is_searching: bool,
}

impl NbkBitcoinView {
    /// The one way to make one. `not_whole`: as far as it is not about a row. Without it and with every row
    /// sure there is a sum, and only then is it said that there is no notebook.
    pub fn of(mut rows: Vec<NbkBitcoinRow>, not_whole: Option<NbkNotWhole>, why_rows: NbkWhyNotSure) -> Self {
        for row in rows.iter_mut() {
            row.sats = row.sats.filter(|sats| row.is_sure || *sats > 0);
            row.is_sure &= row.sats.is_some();
            row.line = text::bitcoin_seen(row.sats, row.is_sure);
        }
        let not_known = rows.iter().filter(|row| !row.is_sure).count() as u32;
        let sum = || rows.iter().try_fold(0u64, |sum, row| sum.checked_add(row.sats?));
        let total = if not_whole.is_none() && not_known == 0 { sum() } else { None };
        let notice = match (total, not_whole) {
            (Some(_), _) => NbkNotice::default(),
            (None, Some(why)) => text::not_whole(why),
            (None, None) => match why_rows {
                NbkWhyNotSure::EndNotSeen => text::not_whole(NbkNotWhole::EndNotSeen),
                NbkWhyNotSure::NoAnswer(notebooks) => text::no_answer_of(notebooks),
                NbkWhyNotSure::Search => text::not_all_sure(not_known),
            },
        };
        NbkBitcoinView {
            total,
            total_line: text::total_line(total),
            not_known,
            not_known_text: text::not_known_text(not_known),
            empty_text: if rows.is_empty() && total.is_some() { crate::copy::notebooks::NO_NOTEBOOKS_YET.into() } else { String::new() },
            notice,
            is_searching: matches!(not_whole, Some(NbkNotWhole::Status(NbkStatus::Searching { .. }))),
            rows,
        }
    }
}

// --- the sats that came with notes ---

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkReceived {
    #[default]
    NotAsked,
    /// They can go along with the rest. `more`: about how many steps come after this one.
    CanMove { more: u32 },
    /// Moving them would cost more than they bring.
    TooSmall,
    /// There is nothing to move.
    Nothing,
    /// See [`NbkReceivedSatsView::refused`].
    Refused,
}

/// Page about the sats that came with received notes (`Route::NbkReceivedSats`). They lie on the
/// address of the own card and are moved before a new card is made. Amounts as in [`NbkCloseView`].
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkReceivedSatsView {
    pub number: u32,
    pub name: String,
    pub state: NbkReceived,
    pub title: String,
    pub intro: String,
    /// How many payments to the card. Each came with a note, or somebody only paid. `None`: not known.
    pub notes: Option<u32>,
    pub sats: Option<u64>,
    pub fee: Option<u64>,
    /// What the notebook can use more afterwards.
    pub added: Option<u64>,
    pub lines: Vec<NbkSumLine>,
    pub stays: NbkStays,
    /// What it shows to everybody.
    pub warning: String,
    pub detail: String,
    /// "Move and make a new card", or "Move the first part". Opens the review. Empty: not offered.
    pub move_button: String,
    /// "Not now", or "OK" when there is nothing to do. It leaves all as it is, and is back.
    pub leave_button: String,
    pub refused: Option<NbkRefused>,
    pub refused_notice: NbkNotice,
    /// While it is false `MoveReceived` does nothing: a question is open, or the review is being made.
    pub can_move: bool,
    /// As on [`NbkCloseView`], in the words of this page.
    pub pay_again: NbkQuestion,
    /// Under `lines`: that they are about the first of several payments. Empty: one moves all.
    pub steps_text: String,
}
debug_withholds!(NbkReceivedSatsView {
    number, name, state, title, intro, notes, sats, fee, added, lines, stays, warning, detail, move_button, leave_button, refused,
    can_move, pay_again, steps_text;
    ;
    refused_notice
});

impl NbkReceivedSatsView {
    pub fn lock(&mut self) {
        *self = NbkReceivedSatsView {
            number: self.number,
            name: core::mem::take(&mut self.name),
            state: NbkReceived::Refused,
            leave_button: text::received_buttons(NbkReceived::Refused).1.into(),
            refused: Some(NbkRefused::Locked),
            refused_notice: text::move_refused(&NbkRefused::Locked),
            ..Default::default()
        };
    }
}

// --- the page with the recovery phrase ---

/// What the page with the recovery phrase says for the new notebooks. It is never the words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkPhraseFact {
    /// Another app with the phrase could move the bitcoin and write notes.
    OnlyInGraffito,
    /// All of them, on paper.
    OnlyWayBack,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkPhraseLine {
    pub fact: NbkPhraseFact,
    pub title: String,
    pub text: String,
}

/// Beside the old view on `Route::BackupWords`. Empty: the page is as before.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkPhraseView {
    pub lines: Vec<NbkPhraseLine>,
}

/// The rest of [`NbkAfter`] is a note's.
pub(crate) fn is_a_step(after: NbkAfter) -> bool {
    match after {
        NbkAfter::AskAgain | NbkAfter::ThenCard { .. } | NbkAfter::ThenEnd { .. } => true,
        NbkAfter::ChainGoesOn | NbkAfter::ChainAsBefore | NbkAfter::ChainStops | NbkAfter::Ended => false,
    }
}
