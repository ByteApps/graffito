//! Text (5.2, 5.3). The rules of 5.2 hold for the text of private notes too.

use super::{WriteError, MAX_OUTPUT_BYTES};

/// How far back from the limit a cut may lie (5.3, step 2).
const WINDOW: usize = 16;

/// The bytes as text, if they are valid text by 5.2.
pub fn read_text(bytes: &[u8]) -> Option<&str> {
    let text = core::str::from_utf8(bytes).ok()?;
    (!text.is_empty() && !text.contains(is_refused)).then_some(text)
}

/// `char::is_control` is the Unicode class Cc, which is exactly U+0000..001F
/// and U+007F..009F and never changes.
fn is_refused(c: char) -> bool {
    c.is_control() && c != '\n' && c != '\t'
}

/// What a writer makes of typed text: CR LF and a single CR become LF, and
/// nothing else changes. Refuses what is not valid text then, before it copies
/// anything. The result is the only copy it makes, so a caller with private
/// text can wipe it.
pub fn clean_text(text: &str) -> Result<String, WriteError> {
    if text.is_empty() {
        return Err(WriteError::Empty);
    }
    if text.contains(|c| c != '\r' && is_refused(c)) {
        return Err(WriteError::ControlCharacter);
    }
    // The result is never longer than the text, so the buffer never grows and
    // no part of the text stays in an older one.
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                chars.next_if_eq(&'\n');
                out.push('\n');
            }
            c => out.push(c),
        }
    }
    Ok(out)
}

/// Cuts text into the payloads of its data outputs (5.3). The pieces joined
/// are the text. Takes text from [`clean_text`]; it does not check it again.
pub fn split_text(text: &str) -> Vec<&str> {
    split_at_most(text, MAX_OUTPUT_BYTES)
}

/// 5.3 with the limit as a parameter, because the vectors use small ones. The
/// limit is at least 20, so that every window has a cut that is not 0.
pub(super) fn split_at_most(text: &str, limit: usize) -> Vec<&str> {
    let mut pieces = Vec::new();
    let mut rest = text;
    while rest.len() > limit {
        let Some((piece, after)) = cut(rest, limit) else {
            break;
        };
        pieces.push(piece);
        rest = after;
    }
    pieces.push(rest);
    pieces
}

/// The first piece and the rest (5.3, steps 2 and 3).
fn cut(text: &str, limit: usize) -> Option<(&str, &str)> {
    // The best rank wins; among equals the largest position, which comes first.
    let mut best: Option<(u8, &str, &str)> = None;
    for p in (limit.saturating_sub(WINDOW)..=limit).rev() {
        let Some((head, tail)) = text.split_at_checked(p) else {
            continue;
        };
        let (Some(a), Some(c)) = (head.chars().next_back(), tail.chars().next()) else {
            continue;
        };
        let rank = match a {
            '\n' => 0,
            ' ' => 1,
            _ if !joins(a, c) => 2,
            _ => 3,
        };
        if best.is_none_or(|(r, _, _)| rank < r) {
            best = Some((rank, head, tail));
        }
    }
    best.map(|(_, head, tail)| (head, tail))
}

/// The closed list of 5.3. It is part of the format and does not follow Unicode.
fn joins(a: char, c: char) -> bool {
    let flag = |x| matches!(x, '\u{1F1E6}'..='\u{1F1FF}');
    a == '\u{200D}'
        || (flag(a) && flag(c))
        || matches!(c,
            '\u{0300}'..='\u{036F}'
            | '\u{1AB0}'..='\u{1AFF}'
            | '\u{1DC0}'..='\u{1DFF}'
            | '\u{200D}'
            | '\u{20D0}'..='\u{20FF}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FE20}'..='\u{FE2F}'
            | '\u{1F3FB}'..='\u{1F3FF}'
            | '\u{E0020}'..='\u{E007F}'
            | '\u{E0100}'..='\u{E01EF}')
}
