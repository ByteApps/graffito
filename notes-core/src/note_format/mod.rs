//! The note format of `docs/NOTE-FORMAT.md`: data outputs, public text and
//! record headers, and the transactions that carry them. The format is a DRAFT
//! and nothing calls this module yet.
//!
//! - [`output`]: payloads to data output scripts and back (4.3, 4.5).
//! - [`text`]: which text is valid and how it is cut (5.2, 5.3).
//! - [`record`]: the header of a record, and the records without a body of
//!   their own section (6.1 to 6.3).
//! - [`read`]: what a list of payloads is (5.1, 6.4).
//! - [`self_note`]: the private self-note: its key, sealing and opening (3, 8).
//! - [`contact_note`]: the private note to contacts: the key of its sender, sealing
//!   and opening (3.2, 8.6, 8.7).
//! - [`inner`]: what stands inside one, and the tags of the sender proof (8.5).
//! - [`pair_note`]: the note under a pair key, and which key a writer may use (8.10).
//! - [`sender`]: who a received one is from (8.7, 9.6).
//!
//! - [`parse`]: a transaction from its bytes, also one of another wallet.
//! - [`shape`]: the shape of a transaction, and what the whole of it is (4.4).
//! - [`coins`]: which coin may be input 0, and where a chain stands (4.2, 9.7).
//! - [`build`]: unsigned transactions, and the check of the signed one (4.1,
//!   4.6, 6.3).
//!
//! - [`xwing`]: the key pair behind a card, and sealing to one (3.2, 8.9).
//! - [`card`]: the contact card, its checks, hash and card code (7.1 to 7.5).
//! - [`own_cards`]: the 256 cards of a notebook from the phrase (3.1, 3.2, 7.3),
//!   and which of them a restored notebook has recorded (3.3, 7.8).
//! - [`card_record`]: which card records count (7.6), and those the app wrote.
//! - [`contact`]: when a contact's card is replaced, and the promise (7.6, 7.8).
//! - [`hand_over`]: pointer, card file and card link (7.7).
//!
//! - [`signed`]: whether a transaction is signed where it spends a coin (9.2).
//! - [`walk`]: the proof that a note belongs to a contact's chain (9.3).
//! - [`hint`]: the way back from a note of an unknown sender to a card (9.4).
//!
//! Not here: which of two open chains of a notebook goes on (9.7). [`card_record::in_order`]
//! gives the order for it.
//!
//! Every function takes any bytes and never panics. The only copies made while
//! reading are of input that passed the limit of [`MAX_PAYLOAD_BYTES`].

pub mod build;
pub mod card;
pub mod card_record;
pub mod coins;
pub mod contact;
pub mod contact_note;
pub mod hand_over;
pub mod hint;
pub mod inner;
mod kdf;
pub mod output;
pub mod own_cards;
pub mod pair_note;
pub mod parse;
mod password;
mod paths;
pub mod read;
pub mod record;
mod sealing;
pub mod self_note;
pub mod sender;
pub mod shape;
pub mod signed;
pub mod text;
pub mod walk;
pub mod xwing;

/// The most payload bytes a writer puts into one data output (4.5).
pub const MAX_OUTPUT_BYTES: usize = 80;
/// The most payload bytes, of all data outputs together, that are read (6.4).
pub const MAX_PAYLOAD_BYTES: usize = 100_000;
/// The most bytes that all data output scripts of one transaction have (6.5).
pub const MAX_SCRIPT_BYTES: usize = 100_000;

/// Why nothing was written. Holds no part of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WriteError {
    /// There is no text, or a payload has no bytes.
    Empty,
    /// The text has a control character that 5.2 does not allow.
    ControlCharacter,
    /// A payload has more than [`MAX_OUTPUT_BYTES`].
    PayloadTooLarge,
    /// The scripts have more than [`MAX_SCRIPT_BYTES`] together.
    TooLong,
    /// The bytes are not a record that can stand alone.
    NotARecord,
}

impl core::fmt::Display for WriteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            WriteError::Empty => "the note is empty",
            WriteError::ControlCharacter => "the text has a control character",
            WriteError::PayloadTooLarge => "a data output is too large",
            WriteError::TooLong => "the note is too long for one transaction",
            WriteError::NotARecord => "not a record",
        })
    }
}

impl std::error::Error for WriteError {}

/// Why no transaction was built, chosen for or let through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildError {
    /// The transaction with this id is needed and could not be fetched. Nothing is
    /// written without it (4.2).
    MissingTransaction(parse::Txid),
    /// A transaction was given that is not the one asked for, or it has no such
    /// output.
    NotThatTransaction,
    /// The source did not say whether a coin is spent.
    NoAnswer,
    /// Two transactions spend one coin, both in blocks or both waiting.
    SeveralSpends,
    /// The walk back from `coin`, a coin of the notebook, has no answer yet; it goes
    /// on at `next` (see [`coins::AsInput0::AskNext`]). Keep the answer for the
    /// transaction that made `coin`, in [`coins::Facts::checked`] or
    /// [`coins::Facts::not_allowed`], and ask again.
    AskNext {
        coin: parse::Outpoint,
        next: parse::Outpoint,
    },
    /// What was named as the newest coin is not that of an own chain.
    NotAnOwnChain,
    /// No open chain was named, but this coin is the newest of one.
    ChainIsOpen(parse::Outpoint),
    /// The chain's newest coin lies on a mailbox that would be emptied, which would
    /// break the chain. A note or a payment from it moves it to the note chain.
    NewestCoin(parse::Outpoint),
    /// More coins than one end takes: first [`build::join_before_end`].
    JoinFirst,
    /// The end waits until this coin, which the notebook paid to itself, is in a block.
    NotInABlock(parse::Outpoint),
    /// The transaction is no step of a chain.
    NotAStep,
    /// A coin was named that is not among the coins.
    UnknownCoin,
    SameCoinTwice,
    /// A recipient cannot be paid: no script, a data script, or less than nodes
    /// relay to it.
    Recipient,
    /// The change is not P2WPKH, or not where the replaced transaction has it.
    ChangeScript,
    /// The amounts are more than there can be.
    Amounts,
    NotEnoughMoney,
    /// More than common nodes relay (6.5), or more inputs than
    /// [`build::MAX_INPUTS`].
    TooLarge,
    /// Not a step of this app whose fee can be raised.
    NotReplaceable,
    /// The text or the record cannot be written.
    Text(WriteError),
    /// A card hash was given without its card.
    CardHashWithoutCard,
    /// The note was not sealed.
    Seal(self_note::SealError),
    /// The finished transaction is not what was asked for. It must not go out.
    Differs(&'static str),
}

impl core::fmt::Display for BuildError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            BuildError::MissingTransaction(_) => "an earlier transaction is missing",
            BuildError::NotThatTransaction => "not the transaction that was asked for",
            BuildError::NoAnswer => "not known whether a coin is spent",
            BuildError::SeveralSpends => "two transactions spend the same coin",
            BuildError::AskNext { .. } => "the chain is not checked to its start yet",
            BuildError::NotAnOwnChain => "not a chain of this notebook",
            BuildError::ChainIsOpen(_) => "the notebook has an open chain",
            BuildError::NewestCoin(_) => "this would break the notebook's chain",
            BuildError::JoinFirst => "too many coins for one transaction",
            BuildError::NotInABlock(_) => "some money is not in a block yet",
            BuildError::NotAStep => "not a note",
            BuildError::UnknownCoin => "a coin is not known",
            BuildError::SameCoinTwice => "a coin is there twice",
            BuildError::Recipient => "a recipient cannot be paid",
            BuildError::ChangeScript => "not the address for the change",
            BuildError::Amounts => "the amounts are too large",
            BuildError::NotEnoughMoney => "not enough money",
            BuildError::TooLarge => "too large for one transaction",
            BuildError::NotReplaceable => "the fee of this transaction cannot be raised",
            BuildError::CardHashWithoutCard => "the card itself is needed for its hash",
            BuildError::Text(e) => return e.fmt(f),
            BuildError::Seal(e) => return e.fmt(f),
            BuildError::Differs(what) => {
                return write!(f, "the finished transaction differs in {what}")
            }
        })
    }
}

impl std::error::Error for BuildError {}

#[cfg(test)]
mod build_tests;
#[cfg(test)]
mod card_tests;
#[cfg(test)]
mod chain_tests;
#[cfg(test)]
mod contact_note_tests;
#[cfg(test)]
mod contact_tests;
#[cfg(test)]
mod pair_note_tests;
#[cfg(test)]
mod self_note_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod walk_tests;
