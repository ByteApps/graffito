//! Data outputs (4.3, 4.5): `6A` and one push in the shortest form.

use super::record::{Kind, Trailer};
use super::text::{clean_text, split_text};
use super::{WriteError, MAX_OUTPUT_BYTES, MAX_SCRIPT_BYTES};

const OP_RETURN: u8 = 0x6a;
const OP_PUSHDATA1: u8 = 0x4c;
const OP_PUSHDATA2: u8 = 0x4d;
const OP_PUSHDATA4: u8 = 0x4e;

/// What an output script is to the note format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DataOutput<'a> {
    /// The script does not start with `6A`.
    Other,
    /// It starts with `6A`, but what follows is not one shortest-form push of
    /// at least one byte. The transaction is not a note (4.4).
    Malformed,
    /// The pushed bytes. They may be longer than a writer makes them.
    Payload(&'a [u8]),
}

/// Reads one output script.
pub fn read_output(script: &[u8]) -> DataOutput<'_> {
    match script.split_first() {
        Some((&OP_RETURN, push)) => {
            read_push(push).map_or(DataOutput::Malformed, DataOutput::Payload)
        }
        _ => DataOutput::Other,
    }
}

/// The pushed bytes, if `push` is exactly one shortest-form push of one byte
/// or more. Nothing is allocated from the length the push claims.
fn read_push(push: &[u8]) -> Option<&[u8]> {
    let (len, data) = match push {
        [n @ 1..=75, data @ ..] => (usize::from(*n), data),
        [OP_PUSHDATA1, n, data @ ..] if *n > 75 => (usize::from(*n), data),
        [OP_PUSHDATA2, a, b, data @ ..] => {
            let n = u16::from_le_bytes([*a, *b]);
            (usize::from(n), (n > 0xff).then_some(data)?)
        }
        [OP_PUSHDATA4, a, b, c, d, data @ ..] => {
            let n = u32::from_le_bytes([*a, *b, *c, *d]);
            (usize::try_from(n).ok()?, (n > 0xffff).then_some(data)?)
        }
        _ => return None,
    };
    (data.len() == len).then_some(data)
}

/// The script of one data output.
pub fn data_script(payload: &[u8]) -> Result<Vec<u8>, WriteError> {
    let len = match u8::try_from(payload.len()) {
        Ok(0) => return Err(WriteError::Empty),
        Ok(n) if payload.len() <= MAX_OUTPUT_BYTES => n,
        _ => return Err(WriteError::PayloadTooLarge),
    };
    let mut script = Vec::with_capacity(3 + payload.len());
    script.push(OP_RETURN);
    if len > 75 {
        script.push(OP_PUSHDATA1);
    }
    script.push(len);
    script.extend_from_slice(payload);
    Ok(script)
}

/// The data output scripts of a public note, in output order: the text by 5.3,
/// then the record that may follow a text, in an output of its own.
pub fn public_note(text: &str, trailer: Option<Trailer>) -> Result<Vec<Vec<u8>>, WriteError> {
    let text = clean_text(text)?;
    let trailer = trailer.map(|t| t.to_bytes());
    let pieces = split_text(&text).into_iter().map(str::as_bytes);
    scripts(pieces.chain(trailer.iter().map(|t| t.as_slice())))
}

/// The data output scripts of a record that stands alone, in output order:
/// pieces of 80 bytes, the last one with the rest (4.5). Checks the header
/// only, not what its kind asks of the rest.
pub fn record_note(record: &[u8]) -> Result<Vec<Vec<u8>>, WriteError> {
    match Kind::of_record(record) {
        Ok(kind) if kind != Kind::CardPointer => scripts(record.chunks(MAX_OUTPUT_BYTES)),
        _ => Err(WriteError::NotARecord),
    }
}

fn scripts<'a>(payloads: impl Iterator<Item = &'a [u8]>) -> Result<Vec<Vec<u8>>, WriteError> {
    let mut out = Vec::new();
    let mut total = 0;
    for payload in payloads {
        let script = data_script(payload)?;
        total += script.len();
        if total > MAX_SCRIPT_BYTES {
            return Err(WriteError::TooLong);
        }
        out.push(script);
    }
    Ok(out)
}
