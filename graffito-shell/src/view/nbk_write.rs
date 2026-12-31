//! Writing, reviewing and sending a note of the new notebooks
//! (`docs/plans/native-ui-contracts.d/2026-12-29-02-new-notebooks-write.md`). Native-only: no
//! Slint twin.
//!
//! Every text of a note and every password is a [`Secret`] here, also a public text: `Debug` shows
//! only how long it is. [`NbkWriteView`] has what was typed. [`NbkReviewView`] never has: what the
//! note is, its text, whom it pays and what leaves are read from the signed bytes
//! (`app_core::notebook_confirm::Facts`). These are NOT from the bytes, and each says so at its
//! field: `of`, `costs.stays`, the `fiat` of a line, `stays`, `after`, `first`, `brings_card` (each
//! with its text), and of the warnings all but `HighFee` and the two `LockedUntil`. The amounts of
//! the inputs, and with them the fee, come from the transactions that they spend from, and the names
//! of recipients from the contacts. The texts next to the facts come from
//! `crate::copy::notebooks_write`.
//!
//! As in [`super::nbk`], `Debug` also withholds the names of people, the addresses, and every text
//! that can have one of them in it: it shows how long they are.
//!
//! The first version pays with the coins of the notebook alone, with a key on this device.

use super::{NbkNotice, NbkPaid, NbkPerson, NbkSent, NbkWhy};
use crate::secret::Secret;
use core::fmt;

/// `Debug` of a notice that can name somebody: its text is withheld.
pub(super) struct NoticeShape<'a>(pub(super) &'a NbkNotice);

impl fmt::Debug for NoticeShape<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkNotice { title, text, button, way_out } = self.0;
        f.debug_struct("NbkNotice")
            .field("title", title)
            .field("text_len", &text.len())
            .field("button", button)
            .field("way_out", way_out)
            .finish()
    }
}

// --- why not ---

/// Why the finished bytes are not what was meant (`notebook_confirm::Problem`): an error of the
/// program, never a question. Numbers count inputs or outputs, or the recipients, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkProblem {
    NotWhatWasBuilt,
    /// The worst one: anyone could read what was meant to be private.
    PublicNotPrivate,
    OtherKind,
    PaymentRecord,
    CannotSend { why: NbkCannotSend },
    Password,
    Text,
    CardRecord,
    DataOutput { output: u32 },
    RecipientMissing { recipient: u32 },
    NotMeant { output: u32 },
    RecipientOrder,
    RecipientAmount { recipient: u32 },
    UnknownAddress { output: u32 },
    Change { output: u32 },
    CoinTwice { input: u32 },
    NotOurCoin { input: u32 },
    AmountUnknown { input: u32 },
    Amount { input: u32 },
    Signature { input: u32 },
    NewestCoin,
    Amounts,
}

/// Why the bytes are nothing that may be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkCannotSend {
    NotANote,
    /// No reader could read it.
    CannotRead,
    BadCard,
}

/// Why there is no note to review, or why a fee cannot be raised. Nothing was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkRefused {
    // What the page itself knows, before anything is made.
    Locked,
    NobodyChosen,
    TextEmpty,
    /// It has a control character that the format does not allow.
    TextNotAllowed,
    TextTooLong,
    PasswordEmpty,
    /// The two that were typed are not the same.
    PasswordsDiffer,
    // The notebook.
    /// See [`super::NbkWaitsFor`]: the same reason stands on the page of the notebook.
    NotebookWaits { why: NbkWhy },
    /// As above, and only private notes to contacts wait: it is about the own contact cards.
    OwnCardsWait { why: NbkWhy },
    /// The notebook has changed since: look again.
    LookAgain,
    RecordCardFirst,
    /// A coin has to be paid to the notebook first.
    PayToNotebookFirst,
    /// The bitcoin lies on the mailbox of a card.
    EmptyMailboxFirst,
    NoMoreCards,
    SearchFirst,
    JoinFirst,
    WaitForABlock,
    // The recipients.
    NoContactCard { recipient: u32 },
    TooLittle { recipient: u32, least: u64 },
    /// One cannot be paid, or stands there twice, or there are too many.
    Recipients,
    /// A card is for another Bitcoin network.
    OtherNetwork,
    // Bitcoin.
    NoBitcoin,
    /// There is some, and none of it can be used now.
    BitcoinNotReady,
    NotEnoughBitcoin,
    AmountsTooHigh,
    /// More than the servers of the network pass on.
    TooLarge,
    // The server.
    /// It did not give all that is needed to be sure.
    ServerMissing,
    /// More payments came in behind a coin than can be asked for.
    TooFarBack,
    // This device.
    NoRandomNumbers,
    NotEnoughMemory,
    // Raising a fee.
    NotTheNewest,
    InABlock,
    /// Another device sent it, or it was sent before a restore.
    NotFromHere,
    /// `least`: in sats for 1,000 vB.
    FeeTooLow { least: u64 },
    NotReplaceable,
    // Errors of the program.
    NotSigned,
    /// Nothing is sent in another form instead.
    NotWhatWasMeant { problems: Vec<NbkProblem> },
    ProgramError,
}

impl NbkRefused {
    /// Whether a refusal of the last review keeps the button off until the owner changes something.
    /// Everything else can be over by itself, or by what the owner does elsewhere, so the same note can
    /// be reviewed again: the reason is shown, and the next review finds out.
    pub(crate) fn needs_a_change(&self) -> bool {
        use NbkRefused as R;
        match self {
            R::NobodyChosen | R::TextEmpty | R::TextNotAllowed | R::TextTooLong | R::PasswordEmpty | R::PasswordsDiffer => true,
            R::NoContactCard { .. } | R::TooLittle { .. } | R::Recipients | R::OtherNetwork => true,
            R::NotTheNewest | R::InABlock | R::NotFromHere | R::FeeTooLow { .. } | R::NotReplaceable => true,
            R::NotSigned | R::NotWhatWasMeant { .. } | R::ProgramError => true,
            R::Locked | R::NotebookWaits { .. } | R::OwnCardsWait { .. } | R::LookAgain | R::RecordCardFirst => false,
            R::PayToNotebookFirst | R::EmptyMailboxFirst | R::NoMoreCards | R::SearchFirst | R::JoinFirst => false,
            R::WaitForABlock | R::NoBitcoin | R::BitcoinNotReady | R::NotEnoughBitcoin => false,
            // Of the server's fee, or of the coins of now. That of a typed fee is found before.
            R::AmountsTooHigh | R::TooLarge => false,
            R::ServerMissing | R::TooFarBack | R::NoRandomNumbers | R::NotEnoughMemory => false,
        }
    }
}

// --- what it costs ---

/// What a line of the costs is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkCostKind {
    NetworkFee,
    /// To one recipient, or to all of them together. It is theirs and never part of the fee.
    SentTo,
    Total,
    StaysInNotebook,
}

#[derive(Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCostLine {
    pub kind: NbkCostKind,
    pub label: String,
    /// "632 sats", or "Not known yet".
    pub amount: String,
    /// "about $0.41", from the price that a server gave: never from the bytes. Empty: it is not
    /// known.
    pub fiat: String,
    /// "3,186 sats of it are for your contact card.", in small under the line. Empty: nothing more.
    pub detail: String,
}

impl fmt::Debug for NbkCostLine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkCostLine { kind, label, amount, fiat, detail } = self;
        f.debug_struct("NbkCostLine")
            .field("kind", kind)
            .field("label_len", &label.len())
            .field("amount", amount)
            .field("fiat", fiat)
            .field("detail", detail)
            .finish()
    }
}

/// The whole cost. `None` is "not known", never shown as 0.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCosts {
    pub fee: Option<u64>,
    /// Sats for 1,000 vB.
    pub fee_per_kvb: Option<u64>,
    /// What all recipients get together.
    pub to_recipients: Option<u64>,
    /// What the owner has less afterwards. On a review it is `Facts::leaving` and is never added up
    /// from the two above: something else could leave too.
    pub total: Option<u64>,
    /// What the notebook has afterwards. Not from the bytes: from what the notebook had.
    pub stays: Option<u64>,
    /// All of them, ready to show, with the total and what stays.
    pub lines: Vec<NbkCostLine>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkFeeSpeed {
    Economy,
    #[default]
    Normal,
    Fast,
    /// The rate of [`NbkAction::FeeRate`](crate::NbkAction::FeeRate).
    Custom,
}

// --- questions ---

/// A question over the page. It is answered with `NbkAction::Answer`; back is `NotNow`. No answer
/// ever sends: it takes the question away, and only then `NbkAction::Send` is taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkAsk {
    #[default]
    Nothing,
    /// The draft was private and could not stay so. It never becomes public by itself.
    NoLongerPrivate,
    /// The first public note ever.
    FirstPublicNote,
    /// A payment was lost and may still arrive. Also on the page to record a card.
    PayAgain,
    /// The fee of the review is 500 sat/vB or more. After `FirstPublicNote`, if both are asked.
    HighFee,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkAnswer {
    /// Nothing is sent. After `NoLongerPrivate` the draft stays private and cannot be reviewed.
    /// After the other three the review is closed and what was signed is dropped: back to the page it
    /// came from, with the draft as it was. The lost payment stays in `NbkView::lost`, and the next
    /// review asks again. On a review of `NbkReviewOf::SendAgain` only the new bytes are dropped:
    /// see there.
    NotNow,
    /// Takes back what made it impossible: the recipient without a card, or the card.
    KeepPrivate,
    AskForCard,
    MakePublic,
    /// "I understand": to `FirstPublicNote` and `HighFee`.
    Understood,
    /// Both could go through. The warning stays on the review, and `NbkAction::Send` is still up to
    /// the owner.
    PayAgain,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkAnswerButton {
    pub answer: NbkAnswer,
    pub label: String,
}

#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkQuestion {
    pub ask: NbkAsk,
    pub title: String,
    pub text: String,
    /// In the order to show them. Empty exactly for `NbkAsk::Nothing`.
    pub answers: Vec<NbkAnswerButton>,
}

impl fmt::Debug for NbkQuestion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkQuestion { ask, title, text, answers } = self;
        f.debug_struct("NbkQuestion")
            .field("ask", ask)
            .field("title", title)
            .field("text_len", &text.len())
            .field("answers", answers)
            .finish()
    }
}

// --- writing ---

/// Who can read the note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkReaders {
    /// Nobody was chosen as a recipient, and neither was "only me" or "anyone".
    #[default]
    NotChosen,
    /// Anyone, forever. What a note to somebody without a contact card starts as.
    Everyone,
    /// The recipients and the owner. Only if every recipient has a contact card.
    Contacts,
    /// Only the owner.
    Myself,
}

impl NbkReaders {
    /// THE definition of [`NbkWriteView::shows_private_text`]: only what is for everyone is shown.
    pub fn hides_page(self) -> bool {
        match self {
            NbkReaders::Everyone => false,
            NbkReaders::NotChosen | NbkReaders::Contacts | NbkReaders::Myself => true,
        }
    }
}

/// Whether the recipient has a card to seal a private note for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkHasCard {
    No,
    Yes,
    /// There was one, and it is not used until the owner has compared the new one.
    HasToBeCompared,
}

#[derive(Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkRecipient {
    /// Opaque: what the actions take. Never shown.
    pub key: String,
    /// `None`: only an address.
    pub person: Option<NbkPerson>,
    /// The name, or the address in short.
    pub line: String,
    pub card: NbkHasCard,
    /// What they get.
    pub sats: u64,
    /// This address was paid before.
    pub used_before: bool,
    /// "No contact card · the note would be public", or for a contact whose card is not used any more
    /// "Ask for their new card · no private note yet". Empty: there is one.
    pub card_text: String,
}

impl fmt::Debug for NbkRecipient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkRecipient { key, person, line, card, sats, used_before, card_text } = self;
        f.debug_struct("NbkRecipient")
            .field("key", key)
            .field("person", person)
            .field("line_len", &line.len())
            .field("card", card)
            .field("sats", sats)
            .field("used_before", used_before)
            .field("card_text", card_text)
            .finish()
    }
}

/// Why the address that was given last was not taken. It is about that one alone: the note without it can be
/// reviewed. The client shows it until what is typed there changes or the field is closed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkAddressRefused {
    /// How many were refused since the page was opened. Another number is another refusal, also with the
    /// same text.
    pub count: u32,
    /// Without what was typed. Empty: the last one was taken, or none was given.
    pub text: String,
}

/// What a speed costs now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkSpeedRate {
    pub speed: NbkFeeSpeed,
    /// Sats for 1,000 vB.
    pub per_kvb: u64,
}

/// How hard it is to try passwords. More of it takes longer to open, on every device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkPasswordCost {
    Standard,
    #[default]
    Strong,
    Maximum,
}

/// The extra lock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkPasswordState {
    #[default]
    Off,
    /// On, and nothing typed yet.
    Empty,
    /// Easy to guess. The note can still be sent.
    Weak,
    Typed,
    /// The two fields do not have the same. The note cannot be reviewed.
    Differs,
}

/// Whether the note brings the own contact card. That costs more and is the owner's choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkBringCard {
    /// The notebook has no card, or the note is not to contacts.
    #[default]
    NotOffered,
    /// `extra`: what it adds to the fee. `None`: not known.
    Offered { extra: Option<u64> },
    Chosen { extra: Option<u64> },
}

/// What the client does with its two fields, for the text and for the password. It never writes a
/// later snapshot over what is typed, so without this a lock would leave both on the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkFields {
    /// Empty BOTH fields at once, also what an undo or the keyboard could bring back, and take
    /// nothing in. While Graffito is locked, and after an erase: this is what an empty view says.
    #[default]
    Clear,
    /// The fields own what is typed. They take `text` and `password` once, when the page opens or
    /// when this comes after `Clear`.
    Typing,
}

/// Page "New note" (`Route::NbkWrite`).
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkWriteView {
    pub number: u32,
    pub name: String,
    /// What is on this page is not for everybody: hide it from screenshots, screen recording and the
    /// app switcher, as [`super::NbkView::shows_private_text`] says it for the notebook. Set only by
    /// [`Self::set_readers`].
    pub shows_private_text: bool,
    /// In the order in which they were chosen.
    pub recipients: Vec<NbkRecipient>,
    pub readers: NbkReaders,
    /// "Private. Only you and Ana can read it." Always shown, over the text field.
    pub readers_line: String,
    /// Why it cannot be private. Empty: it can, or nothing was chosen.
    pub readers_detail: String,
    /// "Ask for their card". Empty: not offered, as long as `NbkAction::AskForCard` does nothing.
    pub ask_card_button: String,
    /// `Clear` comes with an empty `text`, `password` and `password_again`: see [`Self::lock`].
    pub fields: NbkFields,
    /// What was typed.
    pub text: Secret,
    pub password_state: NbkPasswordState,
    /// What was typed. It is saved nowhere, and has to be typed again after every lock.
    pub password: Secret,
    /// The second field (`NbkAction::NotePasswordAgain`), treated in every way as the first one.
    pub password_again: Secret,
    pub password_cost: NbkPasswordCost,
    /// Empty while it is off.
    pub password_text: String,
    pub bring_card: NbkBringCard,
    /// Empty: not offered.
    pub bring_card_text: String,
    pub fee_speed: NbkFeeSpeed,
    pub costs: NbkCosts,
    /// "Costs about 926 sats". Empty: not known yet.
    pub cost_line: String,
    /// "Network fee and 294 sats sent to Ana".
    pub cost_detail: String,
    /// What the owner should know before the review: a high fee, an address used before.
    pub warnings: Vec<NbkWarning>,
    /// "Review private note" or "Review public note", and "Preparing…" while it is signed.
    pub review_button: String,
    /// False: the button is off, and `refused_notice` says why. True with a `refused`: the last
    /// review failed for that reason, and the same note can be reviewed again.
    pub can_review: bool,
    pub refused: Option<NbkRefused>,
    pub refused_notice: NbkNotice,
    pub question: NbkQuestion,
    /// Beside the button: what to do about `refused`, in one line. Empty exactly without `refused`.
    pub refused_short: String,
    /// "You do not have Ben’s contact card.": beside "Private" while that cannot be chosen. Empty: it
    /// can be.
    pub private_off: String,
    /// Beside the field of an address.
    pub address_refused: NbkAddressRefused,
    /// What each speed is now, without `Custom`. Empty: no server has said it.
    pub speed_rates: Vec<NbkSpeedRate>,
}

impl NbkWriteView {
    /// Sets who can read it, and with that [`Self::shows_private_text`]. The one way to set either.
    pub fn set_readers(&mut self, readers: NbkReaders) {
        self.shows_private_text = readers.hides_page();
        self.readers = readers;
    }

    /// The page of a locked Graffito: nothing of the draft is left, and the client empties its
    /// fields.
    pub fn lock(&mut self) {
        *self = NbkWriteView {
            number: self.number,
            name: core::mem::take(&mut self.name),
            fields: NbkFields::Clear,
            refused: Some(NbkRefused::Locked),
            refused_notice: crate::copy::notebooks_write::refused(&NbkRefused::Locked, ""),
            refused_short: crate::copy::notebooks_write::refused_short(&NbkRefused::Locked, ""),
            ..Default::default()
        };
        self.set_readers(NbkReaders::NotChosen);
    }
}

impl fmt::Debug for NbkWriteView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkWriteView {
            number, name, shows_private_text, recipients, readers, readers_line, readers_detail,
            ask_card_button, fields, text, password_state, password, password_again, password_cost,
            password_text, bring_card,
            bring_card_text, fee_speed, costs, cost_line, cost_detail, warnings, review_button, can_review,
            refused, refused_notice, question, refused_short, private_off, address_refused, speed_rates,
        } = self;
        f.debug_struct("NbkWriteView")
            .field("number", number)
            .field("name", name)
            .field("shows_private_text", shows_private_text)
            .field("recipients", recipients)
            .field("readers", readers)
            .field("readers_line_len", &readers_line.len())
            .field("readers_detail_len", &readers_detail.len())
            .field("ask_card_button", ask_card_button)
            .field("fields", fields)
            .field("text", text)
            .field("password_state", password_state)
            .field("password", password)
            .field("password_again", password_again)
            .field("password_cost", password_cost)
            .field("password_text", password_text)
            .field("bring_card", bring_card)
            .field("bring_card_text", bring_card_text)
            .field("fee_speed", fee_speed)
            .field("costs", costs)
            .field("cost_line", cost_line)
            .field("cost_detail_len", &cost_detail.len())
            .field("warnings", warnings)
            .field("review_button", review_button)
            .field("can_review", can_review)
            .field("refused", refused)
            .field("refused_notice", &NoticeShape(refused_notice))
            .field("question", question)
            .field("refused_short_len", &refused_short.len())
            .field("private_off_len", &private_off.len())
            .field("address_refused", address_refused)
            .field("speed_rates", speed_rates)
            .finish()
    }
}

// --- reviewing ---

/// The record behind a public text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkBehind {
    #[default]
    Nothing,
    /// `known`: the hash is that of the card that was meant.
    CardHash { known: bool },
    /// It points to a card on the chain: the id of that transaction.
    CardPointer { id: String },
}

/// What the signed bytes are (`notebook_confirm::What`).
#[derive(Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWhat {
    /// There are none.
    #[default]
    Nothing,
    /// Anyone can read it, forever.
    Public { behind: NbkBehind },
    ToContacts {
        recipients: u32,
        password: bool,
        /// Sealed with the key of an earlier note.
        with_earlier_key: bool,
    },
    Myself { password: bool },
    // The next four are reviewed on pages of a later part.
    Card { number: u8, name: String, sender_proof: bool },
    CardHash { known: bool },
    Payment { keeps_chain: bool },
    End,
    CannotSend { why: NbkCannotSend },
}

impl fmt::Debug for NbkWhat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NbkWhat::Nothing => f.write_str("Nothing"),
            NbkWhat::Public { behind } => f.debug_struct("Public").field("behind", behind).finish(),
            NbkWhat::ToContacts { recipients, password, with_earlier_key } => f
                .debug_struct("ToContacts")
                .field("recipients", recipients)
                .field("password", password)
                .field("with_earlier_key", with_earlier_key)
                .finish(),
            NbkWhat::Myself { password } => f.debug_struct("Myself").field("password", password).finish(),
            NbkWhat::Card { number, name, sender_proof } => f
                .debug_struct("Card")
                .field("number", number)
                .field("name_len", &name.len())
                .field("sender_proof", sender_proof)
                .finish(),
            NbkWhat::CardHash { known } => f.debug_struct("CardHash").field("known", known).finish(),
            NbkWhat::Payment { keeps_chain } => f.debug_struct("Payment").field("keeps_chain", keeps_chain).finish(),
            NbkWhat::End => f.write_str("End"),
            NbkWhat::CannotSend { why } => f.debug_struct("CannotSend").field("why", why).finish(),
        }
    }
}

impl NbkWhat {
    /// THE definition of [`NbkReviewView::shows_private_text`]. What cannot be named is hidden too.
    pub fn hides_page(&self) -> bool {
        match self {
            NbkWhat::Public { .. } => false,
            NbkWhat::Nothing
            | NbkWhat::ToContacts { .. }
            | NbkWhat::Myself { .. }
            | NbkWhat::Card { .. }
            | NbkWhat::CardHash { .. }
            | NbkWhat::Payment { .. }
            | NbkWhat::End
            | NbkWhat::CannotSend { .. } => true,
        }
    }
}

/// Where the text on the page comes from. Never from what was typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkTextFrom {
    /// `text` is empty: it could not be read back, or there is none.
    #[default]
    NotShown,
    /// It stands readable in the signed bytes.
    SignedBytes,
    /// The sealed part of the signed bytes was opened again.
    OpenedAgain,
}

/// What an output of the transaction is.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkOutputRole {
    /// `bytes`: `None` if it is malformed.
    Data { bytes: Option<u32> },
    /// `name`: `None` if no contact has the address.
    Recipient { name: Option<String> },
    /// Back to this notebook.
    Change,
    /// Another address of the owner, in the notebook with this number.
    Own { notebook: u32 },
    /// Nobody knows the address.
    Unknown,
}

impl fmt::Debug for NbkOutputRole {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NbkOutputRole::Data { bytes } => f.debug_struct("Data").field("bytes", bytes).finish(),
            NbkOutputRole::Recipient { name } => {
                f.debug_struct("Recipient").field("name_len", &name.as_ref().map(String::len)).finish()
            }
            NbkOutputRole::Change => f.write_str("Change"),
            NbkOutputRole::Own { notebook } => f.debug_struct("Own").field("notebook", notebook).finish(),
            NbkOutputRole::Unknown => f.write_str("Unknown"),
        }
    }
}

#[derive(Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkOutput {
    pub role: NbkOutputRole,
    pub sats: u64,
    /// Whole, as in the bytes. Empty: it has none.
    pub address: String,
    pub line: String,
}

impl fmt::Debug for NbkOutput {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkOutput { role, sats, address, line } = self;
        f.debug_struct("NbkOutput")
            .field("role", role)
            .field("sats", sats)
            .field("address_len", &address.len())
            .field("line_len", &line.len())
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkInput {
    /// The id of the transaction that it spends from, and which output of it.
    pub id: String,
    pub output: u32,
    /// It is a coin of this notebook.
    pub ours: bool,
    /// `None`: not known, or it did not pass its check.
    pub sats: Option<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkLockTime {
    #[default]
    Nothing,
    /// Not in a block of this height or a lower one.
    Height { height: u32 },
    /// In seconds since 1970.
    Time { time: u32 },
}

/// What the owner is told and may still send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWarn {
    /// From 500 sat/vB on.
    HighFee,
    LockedUntilHeight { height: u32 },
    LockedUntilTime { time: u32 },
    // The rest is not from the bytes: it is what the notebook knows.
    /// It spends bitcoin of an own transaction that is in no block.
    InputWaitsOnOwn,
    /// The stronger one: of somebody else's payment, who can replace it.
    InputWaitsOnOthers,
    /// The note starts a new chain, so contacts need the card again.
    ChainEnded,
    ChainBroken,
    ChainPassedOn,
    /// The address of this recipient was paid before.
    AddressUsedBefore { recipient: u32 },
    /// It is paid in place of a payment that was lost and may still arrive.
    BothCouldGoThrough,
}

#[derive(Clone, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkWarning {
    pub why: NbkWarn,
    /// The warning itself is the title.
    pub title: String,
    pub text: String,
    /// "Change fee", on the page of writing: it opens the choice of the fee. Empty: none.
    pub button: String,
}

impl fmt::Debug for NbkWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkWarning { why, title, text, button } = self;
        f.debug_struct("NbkWarning")
            .field("why", why)
            .field("title", title)
            .field("text_len", &text.len())
            .field("button", button)
            .finish()
    }
}

/// Why a coin of the notebook does not go along.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWhyStays {
    TooSmall,
    NotInABlock,
    TooMany,
    /// Another transaction spends it already. Not part of [`NbkStays::sats`].
    BeingSpent,
    LaterCard,
    OnlyAtTheEnd,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkStayingCoin {
    pub sats: u64,
    pub why: NbkWhyStays,
}

/// Coins that cannot go along now. Not what stays in the notebook: that is [`NbkCosts::stays`].
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkStays {
    /// Without those that are being spent.
    pub sats: u64,
    pub coins: Vec<NbkStayingCoin>,
    /// Empty: none.
    pub text: String,
}

/// What it does to the chain of the notebook, and what comes next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkAfter {
    #[default]
    ChainGoesOn,
    ChainAsBefore,
    ChainStops,
    /// It is a step of something else, which is asked again.
    AskAgain,
    ThenCard { more: u32 },
    ThenEnd { more: u32 },
    Ended,
}

/// Why the owner looks at this transaction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkReviewOf {
    #[default]
    NewNote,
    /// The same note again, from the same coins, because it is not known whether it was sent:
    /// `id` is the earlier transaction. Only one of the two can get into a block.
    ///
    /// Leaving this review, by back or `NbkAnswer::NotNow`, settles nothing about the earlier one:
    /// it stays not-sure (`NbkWaiting::sent` is false), the notebook goes on waiting, its stored
    /// signed bytes are NOT dropped, and all that can be sent is `NbkAction::SendAgain` of that
    /// `id`. `NbkAsk::PayAgain` never stands on this review: it pays from the same coins.
    SendAgain { id: String },
    /// It replaces `id` with a higher fee. Text and recipients are the same.
    HigherFee { id: String, old_fee: u64 },
}

/// Whether it carries the key for later private notes to somebody: the first one does, one with the own
/// contact card, and one that renews the key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkFirstNote {
    #[default]
    No,
    /// `later`: what a later note to them costs. `None`: not known.
    Yes { later: Option<u64> },
}

/// What goes along with a private note besides its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkGoesAlong {
    #[default]
    Nothing,
    /// The own contact card.
    OwnCard,
}

/// Page "Review" (`Route::NbkReview`). Back goes to `UiView::return_screen` if that is
/// `NbkFaster` or `NbkNotebook`, otherwise to the page of writing.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkReviewView {
    pub number: u32,
    pub name: String,
    /// As [`NbkWriteView::shows_private_text`]. Set only by [`Self::set_what`].
    pub shows_private_text: bool,
    /// Not from the bytes: from what the owner tapped.
    pub of: NbkReviewOf,
    /// What is the same and what is new. Empty for a new note.
    pub of_text: String,
    /// The id of the transaction: what `NbkAction::Send` takes.
    pub id: String,
    pub what: NbkWhat,
    /// "Private note to Ana. Only you and Ana can read it."
    pub what_line: String,
    /// What strangers see of it.
    pub what_detail: String,
    pub text_from: NbkTextFrom,
    /// "Your note" or "Anyone will see exactly this".
    pub text_label: String,
    /// The text that was read from the signed bytes.
    pub text: Secret,
    /// "This is permanent. Nobody can take it back."
    pub permanent: String,
    pub costs: NbkCosts,
    pub inputs: Vec<NbkInput>,
    pub outputs: Vec<NbkOutput>,
    pub vsize: u64,
    pub lock_time: NbkLockTime,
    /// "1 in, 4 out". With ", not before block 231,409" if the lock height is above every block that
    /// this notebook has seen: only the server says how high the chain is.
    pub details_line: String,
    /// All of them are shown, in this order, over the button.
    pub warnings: Vec<NbkWarning>,
    /// Not from the bytes: it is what the builder was asked.
    pub first: NbkFirstNote,
    /// Why it costs more than a later one, and what that means for those. Empty for
    /// `NbkFirstNote::No`.
    pub first_note: NbkNotice,
    /// Not from the bytes: it is what the builder was asked.
    pub brings_card: NbkGoesAlong,
    /// Empty for `NbkGoesAlong::Nothing`.
    pub brings_card_text: String,
    /// Not from the bytes: from the coins of the notebook.
    pub stays: NbkStays,
    /// Not from the bytes: from the chain of the notebook.
    pub after: NbkAfter,
    /// Empty: nothing to do.
    pub after_text: String,
    /// "Send private note" or "Publish public note". Empty: nothing to send here.
    pub send_button: String,
    /// [`Self::may_send`]. While it is false `NbkAction::Send` is refused, whatever its id.
    pub can_send: bool,
    pub refused: Option<NbkRefused>,
    pub refused_notice: NbkNotice,
    pub question: NbkQuestion,
    /// Beside the button while it is off: what to do. Empty: nothing is wrong, or a question waits.
    pub refused_short: String,
    /// "Back to the note": the main button in place of `send_button`, on and exactly while `refused`
    /// is set. It does what back does.
    pub back_button: String,
    /// Why the text is not there, and what it is all the same. Set exactly for a note with
    /// `NbkTextFrom::NotShown`; for a new one nothing can be sent then.
    pub text_missing: String,
    /// Between `what_line` and `what_detail`, as large as the rest of the page: who can read it if it has a
    /// password, and who else could because a key is used again. Empty: `what_line` says all of it.
    pub what_text: String,
}

impl NbkReviewView {
    /// Sets what the bytes are, and with that [`Self::shows_private_text`]. The one way to set
    /// either.
    pub fn set_what(&mut self, what: NbkWhat) {
        self.shows_private_text = what.hides_page();
        self.what = what;
    }

    /// THE definition of [`Self::can_send`]: there is something to send, nothing is wrong with it,
    /// no question waits for its answer, and no new note goes out whose text nobody could read here.
    pub fn may_send(&self) -> bool {
        !self.id.is_empty()
            && !self.send_button.is_empty()
            && self.refused.is_none()
            && self.question.ask == NbkAsk::Nothing
            && !self.is_unread()
    }

    /// A new note whose text was not read back from its bytes. One that goes again, or with a higher
    /// fee, was read when it was new, and its password is kept nowhere.
    pub fn is_unread(&self) -> bool {
        let is_note = matches!(self.what, NbkWhat::Public { .. } | NbkWhat::ToContacts { .. } | NbkWhat::Myself { .. });
        self.of == NbkReviewOf::NewNote && is_note && self.text_from == NbkTextFrom::NotShown
    }
}

impl fmt::Debug for NbkReviewView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkReviewView {
            number, name, shows_private_text, of, of_text, id, what, what_line, what_detail, text_from,
            text_label, text, permanent, costs, inputs, outputs, vsize, lock_time, details_line, warnings,
            first, first_note, brings_card, brings_card_text, stays, after, after_text, send_button, can_send, refused,
            refused_notice, question, refused_short, back_button, text_missing, what_text,
        } = self;
        f.debug_struct("NbkReviewView")
            .field("number", number)
            .field("name", name)
            .field("shows_private_text", shows_private_text)
            .field("of", of)
            .field("of_text", of_text)
            .field("id", id)
            .field("what", what)
            .field("what_line_len", &what_line.len())
            .field("what_detail", what_detail)
            .field("text_from", text_from)
            .field("text_label", text_label)
            .field("text", text)
            .field("permanent", permanent)
            .field("costs", costs)
            .field("inputs", inputs)
            .field("outputs", outputs)
            .field("vsize", vsize)
            .field("lock_time", lock_time)
            .field("details_line", details_line)
            .field("warnings", warnings)
            .field("first", first)
            .field("first_note", &NoticeShape(first_note))
            .field("brings_card", brings_card)
            .field("brings_card_text", brings_card_text)
            .field("stays", stays)
            .field("after", after)
            .field("after_text", after_text)
            .field("send_button", send_button)
            .field("can_send", can_send)
            .field("refused", refused)
            .field("refused_notice", &NoticeShape(refused_notice))
            .field("question", question)
            .field("refused_short_len", &refused_short.len())
            .field("back_button", back_button)
            .field("text_missing", text_missing)
            .field("what_text_len", &what_text.len())
            .finish()
    }
}

// --- sending ---

/// What is known about a transaction that was given out. Only a block settles it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkSending {
    #[default]
    Nothing,
    Sending,
    /// The server has it. It is in no block.
    Taken,
    /// No answer. The notebook waits until `NbkAction::SendAgain`.
    NotSure,
    /// The server said no. Another one may have it all the same.
    ServerRefused,
}

/// Page after sending (`Route::NbkSent`).
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkSentView {
    pub number: u32,
    pub name: String,
    pub id: String,
    /// `None`: nothing was sent.
    pub what: Option<NbkSent>,
    /// Whom it pays, as the reviewed bytes had it. Empty: nobody else, or Graffito is locked.
    pub paid: Vec<NbkPaid>,
    pub state: NbkSending,
    pub title: String,
    pub text: String,
    /// "Send again". Empty: not offered.
    pub again_button: String,
    /// "Speed up": `NbkAction::Faster` with `id`. Empty: not offered.
    pub faster_button: String,
    /// What was reviewed: "Private note to Ana". Who could read it was said on the review. Empty: it is no
    /// note, or Graffito is locked.
    pub what_line: String,
}

impl fmt::Debug for NbkSentView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkSentView { number, name, id, what, paid, state, title, text, again_button, faster_button, what_line } = self;
        f.debug_struct("NbkSentView")
            .field("number", number)
            .field("name", name)
            .field("id", id)
            .field("what", what)
            .field("paid", paid)
            .field("state", state)
            .field("title", title)
            .field("text", text)
            .field("again_button", again_button)
            .field("faster_button", faster_button)
            .field("what_line_len", &what_line.len())
            .finish()
    }
}

/// Page "Speed up" (`Route::NbkFaster`): only the fee of a note that waits is raised.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkFasterView {
    pub number: u32,
    pub name: String,
    /// The transaction that waits.
    pub id: String,
    pub what: Option<NbkSent>,
    pub what_line: String,
    pub old_fee: Option<u64>,
    pub old_fee_per_kvb: Option<u64>,
    /// The new fee has to be at least this, in sats for 1,000 vB.
    pub least_per_kvb: Option<u64>,
    pub fee_speed: NbkFeeSpeed,
    /// With the new fee, for the whole note and not for the difference.
    pub costs: NbkCosts,
    /// "Only the fee changes. The text and who gets it stay the same."
    pub same_text: String,
    pub warnings: Vec<NbkWarning>,
    pub review_button: String,
    /// As [`NbkWriteView::can_review`].
    pub can_review: bool,
    pub refused: Option<NbkRefused>,
    pub refused_notice: NbkNotice,
    /// As [`NbkWriteView::refused_short`].
    pub refused_short: String,
    /// What can be chosen: each speed that is enough, and `Custom`. Without an estimate of the server
    /// only that. Empty: what it cost is not known yet, or there is nothing to choose (`back_button`).
    pub speeds: Vec<NbkFeeSpeed>,
    /// "At least 3 sat/vB. It is 2 sat/vB now.": under the field of `Custom`, always.
    pub fee_hint: String,
    /// "New cost: 632 sats more": over `costs`.
    pub costs_title: String,
    /// "Back to notebook": the main button in place of `review_button`, on, when the fee of this one
    /// cannot be raised at all. Then there are no speeds and no costs. It does what back does.
    pub back_button: String,
    /// What each of `speeds` is, without `Custom`. That of `fee_speed` is what was chosen, and no later
    /// answer of a server changes it.
    pub speed_rates: Vec<NbkSpeedRate>,
}

impl fmt::Debug for NbkFasterView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkFasterView {
            number, name, id, what, what_line, old_fee, old_fee_per_kvb, least_per_kvb, fee_speed, costs,
            same_text, warnings, review_button, can_review, refused, refused_notice, refused_short, speeds, fee_hint,
            costs_title, back_button, speed_rates,
        } = self;
        f.debug_struct("NbkFasterView")
            .field("number", number)
            .field("name", name)
            .field("id", id)
            .field("what", what)
            .field("what_line_len", &what_line.len())
            .field("old_fee", old_fee)
            .field("old_fee_per_kvb", old_fee_per_kvb)
            .field("least_per_kvb", least_per_kvb)
            .field("fee_speed", fee_speed)
            .field("costs", costs)
            .field("same_text", same_text)
            .field("warnings", warnings)
            .field("review_button", review_button)
            .field("can_review", can_review)
            .field("refused", refused)
            .field("refused_notice", &NoticeShape(refused_notice))
            .field("refused_short_len", &refused_short.len())
            .field("speeds", speeds)
            .field("fee_hint", fee_hint)
            .field("costs_title", costs_title)
            .field("back_button", back_button)
            .field("speed_rates", speed_rates)
            .finish()
    }
}
