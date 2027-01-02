//! The new notebooks (`docs/plans/native-ui-contracts.d/2026-12-29-01-new-notebooks.md`):
//! the list, one notebook and "Add bitcoin". Native-only: no Slint twin.
//!
//! What a screen has to decide on is a typed fact here. The texts next to it come from
//! `crate::copy::notebooks` and are ready to show. Nothing in these views is a key, a
//! descriptor or the bytes of a transaction. An own address is only in [`NbkAddBitcoinView`], and
//! an address that was paid only in [`NbkPaid`]. `Debug` of [`NbkNote`],
//! [`NbkPerson`] and [`NbkPaid`] withholds the text, the name and to whom something was paid. That
//! of the other types here prints all, also the names of notebooks and of own cards.
//!
//! Until the engine is wired in, only `NbkListView::offered` is ever set outside of fixtures.

use crate::copy::notebooks as text;
use crate::qr::QrMatrix;
use core::fmt;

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
    /// Records the contact card again: `NbkAction::RecordCard`.
    RecordCard,
    /// Only on the list: `NbkAction::LookFurther`.
    LookFurther,
    /// The settings, where the server is chosen: `UiAction::SelectTab`.
    Settings,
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

/// A contact with the name that the owner gave. `Debug` withholds the name.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkPerson {
    /// The app's own number for the contact.
    pub contact: u32,
    pub name: String,
}

impl fmt::Debug for NbkPerson {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkPerson { contact, name } = self;
        f.debug_struct("NbkPerson").field("contact", contact).field("name_len", &name.len()).finish()
    }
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

/// Who a note is from, as far as that is known. This alone does not say that it is proven, not
/// even `Contact`: that is [`NbkNote::proven`]. Show [`NbkNote::from_line`], never a name out of
/// here by itself.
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

impl NbkFrom {
    /// THE definition of [`NbkNote::proven`]: a contact was proven to be the sender, and nothing is
    /// left open. What the owner said about the sender does not count.
    pub fn is_proven(&self, not_sure: Option<NbkNotSure>) -> bool {
        match self {
            NbkFrom::Contact { .. } => not_sure.is_none(),
            NbkFrom::Unknown
            | NbkFrom::Myself
            | NbkFrom::NotebookOf { .. }
            | NbkFrom::SaysItIsFrom { .. }
            | NbkFrom::NotOpen { .. } => false,
        }
    }
}

/// Why the sender is not proven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Enum))]
pub enum NbkNotSure {
    /// In no block yet. The only one that can come with `NbkFrom::Contact`, which is not proven
    /// then either.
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
    /// "Verified by you: Ana".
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

/// A note of the notebook. `Debug` withholds its text and who it is from.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkNote {
    /// The id of its transaction.
    pub id: String,
    pub from: NbkFrom,
    pub not_sure: Option<NbkNotSure>,
    pub by_you: NbkByYou,
    /// The sender is proven to be the contact in `from`. The only fact to show a note as proven by;
    /// never work it out from `from`, `not_sure` or a text. False for the owner's own notes too:
    /// "You" needs no mark. A proven note can still have a warning in `from_detail`.
    pub proven: bool,
    /// "From Ana" if `proven`. Otherwise the doubt is first, so that a row that is cut off still has
    /// it: "Not proven: …", "Says it’s from …". The only place where a sender is named.
    pub from_line: String,
    /// The warning or the reason under it. Empty: none.
    pub from_detail: String,
    pub kind: NbkKind,
    /// "Private" or "Public"; empty for the other kinds.
    pub kind_line: String,
    /// `Some`: `text` says why it is not open.
    pub closed: Option<NbkClosed>,
    /// The note, or what is shown in its place. The opened text of a private note is here too: see
    /// [`NbkView::shows_private_text`].
    pub text: String,
    pub place: NbkPlace,
    /// "Pending" or "Block 231,408".
    pub place_line: String,
    /// The time in the header of its block, in seconds since 1970 UTC. The client shows it in
    /// the phone's own time zone instead of `place_line`. `None`: in no block, or the server did
    /// not say; then `place_line` is shown. A miner sets it, so it can be an hour or two off.
    pub block_time: Option<u64>,
    pub unread: bool,
    /// What a row of the notes shows under `from_line`: the part of `from_detail` that the line does
    /// not say already. Mostly empty. The note's own page and "About the sender" say all of it.
    pub row_detail: String,
}

impl NbkNote {
    /// A note with all that is said of its sender, and nothing else yet. The one way to fill these
    /// seven fields, so that they cannot say different things. Of a closed note: [`Self::closed_from`].
    pub fn sent_by(from: NbkFrom, not_sure: Option<NbkNotSure>, by_you: NbkByYou) -> Self {
        Self::closed_from(from, not_sure, by_you, None)
    }

    /// The same for a note that is `closed`, which is set too. What is said of its sender depends on it.
    pub fn closed_from(from: NbkFrom, not_sure: Option<NbkNotSure>, by_you: NbkByYou, closed: Option<NbkClosed>) -> Self {
        NbkNote {
            proven: from.is_proven(not_sure),
            from_line: text::from_line(&from, not_sure, &by_you, closed),
            from_detail: text::from_detail(&from, not_sure, &by_you, closed),
            row_detail: text::row_detail(&from, not_sure),
            from,
            not_sure,
            by_you,
            closed,
            ..Default::default()
        }
    }

    /// Whether `text` is the opened text of a private note.
    pub fn is_private_and_open(&self) -> bool {
        matches!(self.kind, NbkKind::Private { .. }) && self.closed.is_none()
    }

    /// See [`NbkView::name_server`]. Only the reason at the end: a name stays as it is.
    pub fn name_server(&mut self, own_node: bool) {
        let why = text::why_not_sure(self.not_sure);
        for said in [&mut self.from_detail, &mut self.row_detail] {
            if let Some(before) = said.strip_suffix(why) {
                *said = format!("{before}{}", text::name_server(why, own_node));
            }
        }
    }
}

impl fmt::Debug for NbkNote {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkNote {
            id, from, not_sure, by_you, proven, from_line, from_detail, kind, kind_line, closed, text, place, place_line,
            block_time, unread, row_detail,
        } = self;
        f.debug_struct("NbkNote")
            .field("id", id)
            .field("from", from)
            .field("not_sure", not_sure)
            .field("by_you", by_you)
            .field("proven", proven)
            .field("from_line_len", &from_line.len())
            .field("from_detail_len", &from_detail.len())
            .field("kind", kind)
            .field("kind_line", kind_line)
            .field("closed", closed)
            .field("text_len", &text.len())
            .field("place", place)
            .field("place_line", place_line)
            .field("block_time", block_time)
            .field("unread", unread)
            .field("row_detail_len", &row_detail.len())
            .finish()
    }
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

/// Somebody whom an own transaction pays. `Debug` shows the amount, not to whom.
#[derive(Clone, PartialEq, Eq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkPaid {
    /// The contact who has the address. `None`: it is of no contact.
    pub person: Option<NbkPerson>,
    /// Empty: what is paid has no address.
    pub address: String,
    pub sats: u64,
    /// "1,000 sats to Ana", or with the address if it is of no contact.
    pub line: String,
}

impl fmt::Debug for NbkPaid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkPaid { person, address, sats, line } = self;
        f.debug_struct("NbkPaid")
            .field("person", person)
            .field("address_len", &address.len())
            .field("sats", sats)
            .field("line_len", &line.len())
            .finish()
    }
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
    /// Whom it pays and how much, without what comes back to the owner. Empty: nobody else.
    pub paid: Vec<NbkPaid>,
    /// False: it is not known whether it was sent, and nothing else can be sent.
    pub sent: bool,
    pub text: String,
    pub give_up: NbkGiveUp,
    /// `SendAgain` exactly while `sent` is false. Both open the review, which shows whom it pays.
    pub offer: NbkOffer,
    /// The title of the question before `NbkAction::GiveUp`: "Give up this note?". `text` is under
    /// it. Empty unless `give_up` is `Offered`.
    pub give_up_title: String,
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
    /// As [`NbkWaiting::paid`]. Show it before the owner sends anything again: both could be paid.
    pub paid: Vec<NbkPaid>,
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

/// One of [`NbkMissing::steps`]. `Debug` withholds to whom it went.
#[derive(Clone, Default, PartialEq)]
#[cfg_attr(feature = "uniffi", derive(uniffi::Record))]
pub struct NbkMissingStep {
    /// The id of its transaction.
    pub id: String,
    /// "Private note to Ana", or only "Private note" if somebody it paid is no contact: see `paid`.
    /// Empty: Graffito does not know any more what it was. Show the id then.
    pub line: String,
    /// As [`NbkWaiting::paid`].
    pub paid: Vec<NbkPaid>,
}

impl fmt::Debug for NbkMissingStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let NbkMissingStep { id, line, paid } = self;
        f.debug_struct("NbkMissingStep").field("id", id).field("line_len", &line.len()).field("paid", paid).finish()
    }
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
    /// Over `text`.
    pub title: String,
    /// One for each of `steps`, in their order.
    pub step_lines: Vec<NbkMissingStep>,
    /// The question before `NbkAction::LetGoMissing`. Empty unless `can_let_go`.
    pub ask_title: String,
    pub ask_text: String,
    /// Whether `NbkAction::LetGoMissing` is offered. False with a text: the owner's node cannot say
    /// that these are gone, and the text says what helps.
    pub can_let_go: bool,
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
    /// The opened text of a private note is in `notes`: hide the page from screenshots, screen
    /// recording and the app switcher, as the note page does. False while Graffito is locked.
    pub shows_private_text: bool,
    /// Some received notes were not tried yet. The shell goes on by itself while the page is open.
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
    /// Over `gone_cards_text`. Empty: none.
    pub gone_cards_title: String,
}

impl NbkView {
    /// "Your node" in place of "the server", if it is the owner's own.
    pub fn name_server(&mut self, own_node: bool) {
        self.notes.iter_mut().for_each(|note| note.name_server(own_node));
        // No name can be in these: `text::waits_for` gets none.
        for NbkWaitsFor { notice, .. } in &mut self.waits_for {
            notice.title = text::name_server(&notice.title, own_node);
            notice.text = text::name_server(&notice.text, own_node);
        }
    }

    /// The private notes as they are before they are opened.
    pub fn close_private_texts(&mut self) {
        let mut notes = std::mem::take(&mut self.notes);
        for note in notes.iter_mut().filter(|note| note.is_private_and_open()) {
            note.closed = Some(NbkClosed::NotYet);
            note.text = text::note_text(note.kind, note.closed, "");
        }
        self.set_notes(notes);
    }

    /// Sets the notes, and with them [`Self::shows_private_text`]. The one way to set either.
    pub fn set_notes(&mut self, notes: Vec<NbkNote>) {
        self.shows_private_text = notes.iter().any(NbkNote::is_private_and_open);
        self.notes = notes;
    }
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
