//! The new notebooks (`docs/plans/native-ui-contracts.d/2026-12-29-01-new-notebooks.md`):
//! the list, one notebook and "Add bitcoin". Native-only: no Slint twin.
//!
//! What a screen has to decide on is a typed fact here. The texts next to it come from
//! `crate::copy::notebooks` and are ready to show. Nothing in these views is a key, a
//! descriptor or the bytes of a transaction; an address is only in [`NbkAddBitcoinView`].
//!
//! Until the engine is wired in, only `NbkListView::offered` is ever set outside of fixtures.

use crate::qr::QrMatrix;

/// Why a notebook cannot be read now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNotReadable {
    /// Graffito is locked.
    Locked,
    /// Unlocked, and its cards and keys are being made.
    Opening,
    /// A newer version of the app wrote its file. It was not touched.
    NewerApp,
    /// This device has no file of it: it is searched on the chain first.
    FileMissing,
    /// Its file could not be read and has another name now: it is searched on the chain first.
    FileSetAside,
    /// The disk refused, or did not answer.
    DiskRefused,
}

/// Why a node of the owner can never search for a notebook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNodeCannot {
    /// Older than Bitcoin Core 24.
    TooOld,
    /// It has deleted old blocks.
    OldBlocksDeleted,
}

/// How things stand with a notebook, or with the search for notebooks. `own_node`: the server is
/// the owner's own node, which alone may be called "your node".
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkStatus {
    /// Nobody was asked since the app started.
    #[default]
    NotAsked,
    UpToDate,
    /// `first`: the server never searched for it before. On an own node that can take more than
    /// an hour.
    Searching { first: bool, own_node: bool },
    /// The server ended the search before it was done. Sats and notes may be missing.
    SearchStopped { own_node: bool },
    /// No answer. What is shown is from the last time.
    ServerUnreachable { own_node: bool },
    /// Trying again does not help.
    NodeCannot { why: NbkNodeCannot },
    NotReadable { why: NbkNotReadable },
    /// The owner has to look at something or answer: see [`NbkView::waits_for`],
    /// [`NbkView::lost`], [`NbkView::gone_cards`] and [`NbkView::missing`].
    NeedsOwner,
}

/// What a notice offers. The client shows the button of [`NbkNotice::button`] for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWayOut {
    /// Nothing to press: it ends by itself, or not here.
    #[default]
    Nothing,
    /// `NbkAction::Unlock`.
    Unlock,
    /// `NbkAction::Refresh`, on the list `NbkAction::RefreshList`.
    TryAgain,
    /// `NbkAction::SearchAgain`: the whole notebook.
    SearchAgain,
    /// `NbkAction::AddBitcoin`.
    AddBitcoin,
    /// Shows [`NbkView::lost`], then `NbkAction::ToldOfLost`.
    LookAtLost,
    /// Asks for the name that the card had: `NbkAction::NameCard`.
    NameCard,
    /// Records the contact card again. No action yet: contact cards are a later part.
    RecordCard,
}

/// A text with an optional button. Empty `title` and `text`: nothing to show. Empty `button`: none.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkNotice {
    pub title: String,
    pub text: String,
    pub button: String,
    pub way_out: NbkWayOut,
}

/// What the newest note of a notebook is, for its row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNewest {
    #[default]
    NotKnown,
    NoNotes,
    /// Its text is never in the list.
    Private,
    Public,
}

/// A row of the list.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkRow {
    /// The number of the notebook: what the actions take. Never the place in the list.
    pub number: u32,
    pub name: String,
    /// `None`: never searched, so not known. Never shown as 0.
    pub sats: Option<u64>,
    /// `None` as for `sats`.
    pub notes: Option<u32>,
    /// "24,300 sats · 12 notes" or "Not known yet".
    pub line: String,
    pub newest: NbkNewest,
    /// Under the name: the text of a public note, "Private note" or "No notes yet".
    pub snippet: String,
    /// `None`: not known while Graffito is locked.
    pub unread: Option<u32>,
    pub status: NbkStatus,
    /// The status in a few words. Empty when up to date.
    pub status_line: String,
}

/// Why there is no new notebook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWhyNoNew {
    /// The last two notebooks have nothing in a block. A restore stops after two like that, and
    /// would not find a third.
    TwoUnused,
    Locked,
    /// It is not known yet whether the last two are used.
    StillSearching,
    SearchStopped,
    ServerUnreachable,
    NodeCannot,
    /// A newer version of the app wrote the list of notebooks.
    NewerApp,
    DiskRefused,
}

/// Whether "New notebook" works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNew {
    /// Not known yet: the button is off, without a reason.
    #[default]
    NotAsked,
    Ready,
    /// One is being made.
    Making,
    /// The button is off and [`NbkListView::new_text`] says why.
    Refused { why: NbkWhyNoNew },
}

/// Page "Notebooks" (`Route::NbkList`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkListView {
    /// This build shows the new notebooks (`AppConfig::new_notebooks`). False: none of their
    /// pages opens and the actions do nothing.
    pub offered: bool,
    /// Of the search for notebooks. Each row has its own.
    pub status: NbkStatus,
    pub notice: NbkNotice,
    pub rows: Vec<NbkRow>,
    pub archived: Vec<NbkRow>,
    /// Shown instead of `rows` when there is none.
    pub empty_text: String,
    pub new_notebook: NbkNew,
    /// Under the button. Empty unless refused.
    pub new_text: String,
}

/// A contact with the name that the owner gave.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkPerson {
    /// The app's own number for the contact.
    pub contact: u32,
    pub name: String,
}

/// By what a contact was proven to be the sender.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkProof {
    /// The sender proof.
    SenderProof,
    /// The chain of the contact's notes alone.
    Chain,
    /// As `Chain`, and the note names another card. Shown with a warning; a reply goes to the
    /// contact, never to the named card.
    ChainNamesAnotherCard,
}

/// Who a note is from, as far as that is known. Only `Contact` is proven. Show
/// [`NbkNote::from_line`], never a name out of here by itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkFrom {
    #[default]
    Unknown,
    /// This notebook.
    Myself,
    Contact { person: NbkPerson, proof: NbkProof },
    /// Sent from the notebook of the contact. The sender cannot be checked.
    NotebookOf { person: NbkPerson },
    /// The note says so. The sender cannot be checked.
    SaysItIsFrom { person: NbkPerson },
    /// Private and not open: what it says of its sender is not known yet.
    NotOpen { notebook_of: Option<NbkPerson> },
}

/// Why the sender is not proven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNotSure {
    /// In no block yet. The only one that can come with `NbkFrom::Contact`.
    Waiting,
    NotChecked,
    ServerContradictsItself,
    ChainBroken,
    ChainEnded,
    SeveralContacts,
    NotOnChain,
}

/// What the owner said about the sender. It proves nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkByYou {
    #[default]
    Nothing,
    /// "Verified by you".
    Verified,
    /// The owner picked this contact.
    Picked { person: NbkPerson },
}

/// Where a transaction stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkPlace {
    /// In no block.
    #[default]
    Waiting,
    /// `confirmations`: `None` when the server did not say how long the chain is.
    InBlock { height: u64, confirmations: Option<u32> },
    Final { height: u64 },
}

/// What a row of the notes is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkKind {
    #[default]
    Public,
    Private { password: bool },
    /// The own contact card, or its hash.
    Card,
    /// The end of the notebook.
    End,
    /// Of a later version of the format.
    CannotRead,
}

/// Why a private note is not open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkClosed {
    Locked,
    PasswordNeeded,
    /// The first note, which brings the key, was not found or not opened yet.
    NoPairKeyYet,
    Damaged,
    NotForUs,
    /// Not tried yet: see [`NbkView::unfinished`].
    NotYet,
}

/// A note of the notebook.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkNote {
    /// The id of its transaction.
    pub id: String,
    pub from: NbkFrom,
    pub not_sure: Option<NbkNotSure>,
    pub by_you: NbkByYou,
    /// "From Ana", "Says it’s from Ana", "You". The only place where a sender is named.
    pub from_line: String,
    /// The warning or the reason under it. Empty: none.
    pub from_detail: String,
    pub kind: NbkKind,
    /// "Private" or "Public"; empty for the other kinds.
    pub kind_line: String,
    /// `Some`: `text` says why it is not open.
    pub closed: Option<NbkClosed>,
    /// The note, or what is shown in its place. The opened text of a private note is here too:
    /// hide the page from screenshots as the note page does.
    pub text: String,
    pub place: NbkPlace,
    /// "Pending" or "Block 231,408".
    pub place_line: String,
    /// The time in the header of its block, in seconds since 1970 UTC. The client shows it in
    /// the phone's own time zone instead of `place_line`. `None`: in no block, or the server did
    /// not say; then `place_line` is shown. A miner sets it, so it can be an hour or two off.
    pub block_time: Option<u64>,
    pub unread: bool,
}

/// What an own transaction was meant to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkSent {
    Public,
    ToContacts { password: bool },
    Myself { password: bool },
    Card,
    CardHash,
    Payment,
    End,
}

/// Whether the owner can give up a transaction of which nothing is heard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkGiveUp {
    #[default]
    NotOffered,
    /// `NbkAction::GiveUp`, after a question: it may still arrive.
    Offered,
    /// The server had it since the app started, so it is refused until the next start.
    AfterRestart,
}

/// What can be done about an own transaction that waits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkOffer {
    #[default]
    Nothing,
    /// "Send again": `NbkAction::SendAgain`. It is not known whether it was sent.
    SendAgain,
    /// "Speed up": `NbkAction::Faster`. Only for the newest one.
    Faster,
}

/// An own transaction that is in no block.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkWaiting {
    /// The id of the transaction.
    pub id: String,
    pub what: NbkSent,
    /// "Private note", "Payment".
    pub what_line: String,
    /// False: it is not known whether it was sent, and nothing else can be sent.
    pub sent: bool,
    pub text: String,
    pub give_up: NbkGiveUp,
    pub offer: NbkOffer,
}

/// Why an own transaction was lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWhyLost {
    /// Another transaction used its bitcoin.
    CoinSpent { confirmations: u32 },
    /// The payment that it uses never happened.
    CoinNeverMade { confirmations: u32 },
    /// It needs one that is lost or was replaced.
    BuiltOnLost,
    /// The owner gave it up. Nothing says that it cannot arrive.
    GivenUp,
}

/// An own transaction that was lost and of which the owner was not told. Any of them may still
/// arrive.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkLost {
    pub id: String,
    pub what: NbkSent,
    pub what_line: String,
    pub why: NbkWhyLost,
    pub text: String,
}

/// An own contact card that is not on the chain any more, or not found.
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkCard {
    /// Opaque. It goes back in `ToldOfCards` or `LetGoMissing`, and is never shown.
    pub key: String,
    /// `None`: the notebook knows neither its number nor its name.
    pub number: Option<u8>,
    pub name: String,
}

/// What the book of the notebook has and a search of the whole notebook did not find.
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkMissing {
    /// Ids of transactions.
    pub steps: Vec<String>,
    pub cards: Vec<NbkCard>,
    /// Empty: nothing is missing.
    pub text: String,
}

/// What a notebook waits for. In this order: what the last refresh found, the own contact cards,
/// its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkWhy {
    /// A transaction that it sent is not found.
    SentNotFound,
    TwoSpends,
    SignatureWrong,
    OrderNotKnown,
    ScanIncomplete,
    /// The next note starts a new chain, because of an end record.
    ChainEnded,
    /// The next note starts a new chain: another app used the newest coin.
    ChainBroken,
    /// The next note starts a new chain: the change went to somebody else.
    ChainPassedOn,
    /// The own cards were found again. The owner looks at them.
    CardsMadeAgain,
    CardNameNeeded,
    CardMissing,
    /// The own card has to be recorded again: its chain is not open.
    CardChainNotOpen,
    /// The own card has to be recorded again: it lacks the promise of a sender proof.
    CardWithoutProof,
    DiskRefused,
    FilesBusy,
    BackupNotOff,
    FileChanged,
    /// It is not sure whether an earlier transaction was sent.
    EarlierNotSure,
    /// The owner was not told yet what was lost.
    LostNotTold,
    /// The server's proof for a lost transaction is wrong.
    ServerProofWrong,
    AddressesWrong,
    /// An error of the program.
    ProgramError,
}

/// What cannot be done as long as a notebook waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkStops {
    /// Nothing: the owner should know.
    Nothing,
    /// Writing, until the owner has seen the text.
    UntilSeen,
    /// Private notes to contacts. Public ones can be written.
    PrivateNotes,
    /// Anything that is sent.
    Everything,
}

#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkWaitsFor {
    pub why: NbkWhy,
    pub stops: NbkStops,
    pub notice: NbkNotice,
}

/// Page of one notebook (`Route::NbkNotebook`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkView {
    pub number: u32,
    pub name: String,
    pub status: NbkStatus,
    pub notice: NbkNotice,
    /// `None`: never searched, so not known. Never shown as 0.
    pub sats: Option<u64>,
    /// "24,300 sats" or "Not known yet".
    pub bitcoin_line: String,
    pub can_add_bitcoin: bool,
    /// The newest first, so a waiting one is at the top. The engine gives the latest last.
    pub notes: Vec<NbkNote>,
    /// Instead of the notes when there is none. Empty while that is not known.
    pub empty: NbkNotice,
    /// Some received notes were not tried yet: refresh again.
    pub unfinished: bool,
    /// The most pressing first. Empty: it can write.
    pub waits_for: Vec<NbkWaitsFor>,
    pub waiting: Vec<NbkWaiting>,
    pub lost: Vec<NbkLost>,
    /// Own cards that are gone and of which the owner was not told. Each may still arrive.
    pub gone_cards: Vec<NbkCard>,
    /// Empty: none.
    pub gone_cards_text: String,
    pub missing: NbkMissing,
}

/// Why there is no address to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNoAddress {
    Locked,
    /// It is not known yet which addresses were used.
    StillSearching,
    /// As many as a restore searches were given out, and none is paid in a block.
    TooManyUnpaid,
    NewerApp,
    DiskRefused,
}

/// What is known about the address that is shown.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkAddress {
    #[default]
    NotAsked,
    /// There is none, and no QR code.
    NotYet { why: NbkNoAddress },
    /// Nothing was ever paid to it.
    New,
    /// A payment to it was seen and is gone. It is shown again, because its place must be filled.
    ShownAgain,
    /// The one before received bitcoin. This is a fresh one. `NbkAction::UseOldAddress` goes back.
    FreshAfterUsed,
    /// The used one, because the owner wants it.
    UsedAnyway,
}

/// A payment to the notebook that is in no block.
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkIncoming {
    pub id: String,
    pub sats: u64,
    pub line: String,
}

/// Page "Add bitcoin" (`Route::NbkAddBitcoin`).
#[derive(Clone, Debug, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkAddBitcoinView {
    pub number: u32,
    pub name: String,
    pub state: NbkAddress,
    /// "Send bitcoin to this address to add it to “Diary”."
    pub intro: String,
    /// Empty while there is none. Copy with `UiAction::CopyText`; the client shares it.
    pub address: String,
    /// The address as a QR code, in capitals as on the old receive page.
    pub address_qr: QrMatrix,
    /// Under the address.
    pub address_note: String,
    /// About a used address, or why there is none.
    pub notice: NbkNotice,
    /// Empty: not offered. `NbkAction::UseOldAddress`.
    pub old_address_button: String,
    /// "Copy address" or "Copy new address".
    pub copy_button: String,
    pub incoming: Vec<NbkIncoming>,
}
