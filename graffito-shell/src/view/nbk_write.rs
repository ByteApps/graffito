//! Writing, reviewing and sending a note of the new notebooks
//! (`docs/plans/native-ui-contracts.d/2026-12-29-02-new-notebooks-write.md`). Native-only: no
//! Slint twin.
//!
//! Every text of a note and every password is a [`Secret`] here, also a public text: `Debug` shows
//! only how long it is. [`NbkWriteView`] has what was typed. [`NbkReviewView`] has ONLY what the
//! signed bytes say (`app_core::notebook_confirm::Facts`); the few fields that the bytes cannot
//! show say so. The texts next to the facts come from `crate::copy::notebooks_write`.
//!
//! The first version pays with the coins of the notebook alone, with a key on this device.
//! Nothing fills these views yet outside of fixtures.

use super::{NbkNotice, NbkPerson, NbkSent, NbkWhy};
use crate::secret::Secret;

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

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCostLine {
    pub kind: NbkCostKind,
    pub label: String,
    /// "632 sats", or "Not known yet".
    pub amount: String,
    /// "about $0.41". Empty: the price is not known.
    pub fiat: String,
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
    /// Fee and recipients: what the owner has less afterwards.
    pub total: Option<u64>,
    /// What the notebook has afterwards.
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

/// A question over the page. It is answered with `NbkAction::Answer`; back is `NotNow`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkAsk {
    #[default]
    Nothing,
    /// The draft was private and could not stay so. It never becomes public by itself.
    NoLongerPrivate,
    /// The first public note ever.
    FirstPublicNote,
    /// A payment was lost and may still arrive.
    PayAgain,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkAnswer {
    /// Nothing is sent and nothing changes. After `NoLongerPrivate` the draft stays private and
    /// cannot be reviewed.
    NotNow,
    /// Takes back what made it impossible: the recipient without a card, or the card.
    KeepPrivate,
    AskForCard,
    MakePublic,
    /// "I understand"
    Understood,
    /// Both could go through.
    PayAgain,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkAnswerButton {
    pub answer: NbkAnswer,
    pub label: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkQuestion {
    pub ask: NbkAsk,
    pub title: String,
    pub text: String,
    /// In the order to show them. Empty exactly for `NbkAsk::Nothing`.
    pub answers: Vec<NbkAnswerButton>,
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

/// Whether the recipient has a card to seal a private note for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkHasCard {
    No,
    Yes,
    /// There was one, and it is not used until the owner has compared the new one.
    HasToBeCompared,
}

#[derive(Clone, Debug, PartialEq)]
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

/// Page "New note" (`Route::NbkWrite`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkWriteView {
    pub number: u32,
    pub name: String,
    /// What is on this page is not for everybody: hide it from screenshots and the app switcher.
    /// False only while `readers` is `Everyone`.
    pub private_text: bool,
    /// In the order in which they were chosen.
    pub recipients: Vec<NbkRecipient>,
    pub readers: NbkReaders,
    /// "Private. Only you and Ana can read it." Always shown, over the text field.
    pub readers_line: String,
    /// Why it cannot be private. Empty: it can, or nothing was chosen.
    pub readers_detail: String,
    /// "Ask for their card". Empty: not offered.
    pub ask_card_button: String,
    /// What was typed.
    pub text: Secret,
    pub password_state: NbkPasswordState,
    /// What was typed. It is saved nowhere.
    pub password: Secret,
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
    /// "Review private note" or "Review public note".
    pub review_button: String,
    /// False: the button is off, and `refused_notice` says why.
    pub can_review: bool,
    pub refused: Option<NbkRefused>,
    pub refused_notice: NbkNotice,
    pub question: NbkQuestion,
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
#[derive(Clone, Debug, Default, PartialEq, Eq)]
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
#[derive(Clone, Debug, PartialEq, Eq)]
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

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkOutput {
    pub role: NbkOutputRole,
    pub sats: u64,
    /// Whole, as in the bytes. Empty: it has none.
    pub address: String,
    pub line: String,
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

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkWarning {
    pub why: NbkWarn,
    /// The warning itself is the title.
    pub title: String,
    pub text: String,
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
    SendAgain { id: String },
    /// It replaces `id` with a higher fee. Text and recipients are the same.
    HigherFee { id: String, old_fee: u64 },
}

/// Page "Review" (`Route::NbkReview`). Back goes to `UiView::return_screen` if that is
/// `NbkFaster` or `NbkNotebook`, otherwise to the page of writing.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkReviewView {
    pub number: u32,
    pub name: String,
    /// As [`NbkWriteView::private_text`]. False only for `NbkWhat::Public`.
    pub private_text: bool,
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
    /// "1 in, 4 out"
    pub details_line: String,
    /// All of them are shown, in this order, over the button.
    pub warnings: Vec<NbkWarning>,
    /// Why the first private note to somebody costs more, and what that means later. Empty: it
    /// is none. The bytes do not show this: it is what the builder was asked.
    pub first_note: NbkNotice,
    /// The note brings the own contact card. Empty: it does not. The bytes do not show this
    /// either.
    pub brings_card_text: String,
    pub stays: NbkStays,
    pub after: NbkAfter,
    /// Empty: nothing to do.
    pub after_text: String,
    /// "Send private note" or "Publish public note". Empty: nothing to send here.
    pub send_button: String,
    /// False if there is any problem: then nothing is sent, in no form.
    pub can_send: bool,
    pub refused: Option<NbkRefused>,
    pub refused_notice: NbkNotice,
    pub question: NbkQuestion,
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
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkSentView {
    pub number: u32,
    pub name: String,
    pub id: String,
    /// `None`: nothing was sent.
    pub what: Option<NbkSent>,
    pub state: NbkSending,
    pub title: String,
    pub text: String,
    /// "Send again". Empty: not offered.
    pub again_button: String,
}

/// Page "Speed up" (`Route::NbkFaster`): only the fee of a note that waits is raised.
#[derive(Clone, Debug, Default, PartialEq)]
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
    pub can_review: bool,
    pub refused: Option<NbkRefused>,
    pub refused_notice: NbkNotice,
}
