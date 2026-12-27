//! The note format of `docs/NOTE-FORMAT.md`: data outputs, public text and
//! record headers. The format is a DRAFT and nothing calls this module yet.
//!
//! - [`output`]: payloads to data output scripts and back (4.3, 4.5).
//! - [`text`]: which text is valid and how it is cut (5.2, 5.3).
//! - [`record`]: the header of a record, and the records without a body of
//!   their own section (6.1 to 6.3).
//! - [`read`]: what a list of payloads is (5.1, 6.4).
//! - [`self_note`]: the private self-note: its key, sealing and opening (3, 8).
//!
//! Not here: the shape of the transaction (4.4). A caller checks it first and
//! passes what it found: the payloads and the scripts of the recipient outputs.
//! The sequence numbers of the inputs mean nothing (4.2).
//!
//! Every function takes any bytes and never panics. The only copies made while
//! reading are of input that passed the limit of [`MAX_PAYLOAD_BYTES`].

mod kdf;
pub mod output;
mod password;
pub mod read;
pub mod record;
pub mod self_note;
pub mod text;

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

#[cfg(test)]
mod self_note_tests;
#[cfg(test)]
mod tests;
