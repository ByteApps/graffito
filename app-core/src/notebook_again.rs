//! Around the writing of a note ([`super`]): the same note once more after a send of which nobody
//! knows whether it arrived ([`send_again`]), what a note costs before anything is signed
//! ([`cost`]), what a waiting one cost ([`paid_before`]), and the text that the signed bytes have
//! ([`Prepared::inside`]).

use notes_core::note_format::MAX_OUTPUT_BYTES;
use notes_core::tx::Transaction;
use zeroize::Zeroizing;

use super::*;
use crate::notebook_state::{chain_beside, coins_beside, lacking_beside};

/// A transaction that the book has as not sure ([`Book::not_sure`]) once more: the same bytes of
/// the text, the same recipients, input 0, other coins and change address. So only one of the two
/// can be in a block. What is known to the server is raised with [`speed_up`] instead.
///
/// Also the last version of a note whose older one still waits at the server, after a higher fee
/// that did not get there ([`Book::older_one_waits`]). It takes the place of all of them.
///
/// The fee rate is `fee_rate`, or the least one with which a server that has the first one takes
/// this one in its place. Everything is judged as if the first one had not been made, so the state
/// of the last refresh may say that it is not in the scan.
///
/// Only a note or an own card. Nothing changes in the book before [`Prepared::send`], and if that
/// is never called the first one is as unsure as before.
pub fn send_again<T: Transport>(
    from: &Writer<'_, T>,
    book: &mut Book,
    note: &Txid,
    fee_rate: FeeRate,
) -> Result<Prepared, Refusal> {
    let of = book.moment();
    from.is_one(book)?;
    let entry = book.journal().iter().find(|entry| entry.txid() == *note).ok_or(Refusal::NotFromHere)?.clone();
    if !book.not_sure().any(|open| open.txid() == *note) && !book.older_one_waits(note, from.scan) {
        return Err(Refusal::LookAgain);
    }
    if matches!(entry.meant(), SentAs::Payment | SentAs::End) {
        return Err(BuildError::NotReplaceable.into());
    }
    // Its other versions go with it: one of them all can be in a block.
    let (versions, others): (Vec<Entry>, Vec<Entry>) =
        book.journal().iter().cloned().partition(|e| spends_the_same(e.transaction(), entry.transaction()));
    let builds_on = |other: &ParsedTx| {
        let made_by = |input: &notes_core::note_format::parse::ParsedInput| split_outpoint(&input.spends).0;
        other.inputs().iter().any(|input| versions.iter().any(|v| v.txid() == made_by(input)))
    };
    // The server can have a version of it, and what somebody else built on that.
    if others.iter().any(|e| builds_on(e.transaction())) || from.scan.transactions.values().any(|t| builds_on(&t.tx)) {
        return Err(Refusal::NotTheNewest);
    }
    let ids: Vec<Txid> = versions.iter().map(Entry::txid).collect();
    if ids.iter().any(|id| from.scan.transactions.get(id).is_some_and(|t| t.height.is_some())) {
        return Err(Refusal::InABlock);
    }
    let missing = lacking_beside(from.scan, book, &others)?;
    if !missing.steps.is_empty() || !missing.cards.is_empty() {
        return Err(NoAnswer::ScanIncomplete.into());
    }
    let coins = coins_beside(from.scan, &others, &ids)?;
    // The step that it followed is still the newest one, or there is still no open chain.
    let first = entry.transaction().inputs()[0].spends;
    let chain = chain_beside(from.scan, from.keys.notebook(), book, &others, &ids)?.for_writing()?;
    let goes_on = match chain {
        OpenChain::At(newest) => newest == first,
        OpenChain::None => true,
    };
    if !goes_on || !coins.iter().any(|coin| coin.outpoint == first) {
        return Err(Refusal::LookAgain);
    }
    let mut least = 0;
    for version in &versions {
        least = least.max(from.paid(version, &coins)?.least_rate()?);
    }
    let rate = if fee_rate.fee(1_000) < least { FeeRate::per_kvb(least).ok_or(BuildError::Amounts)? } else { fee_rate };
    let paid = from.paid(&entry, &coins)?;
    Old { entry, chain, coins, paid, of }.replaced(from, book, rate)
}

/// What a waiting transaction cost, and what raising its fee needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Before {
    pub fee: u64,
    /// In sats for 1,000 vB.
    pub rate: u64,
    /// The least that [`speed_up`] takes, in sats for 1,000 vB.
    pub least: u64,
}

/// For the page on which the owner chooses the higher fee of `note`. The refusals are those of
/// [`speed_up`]. No server is asked, and nothing is made.
pub fn paid_before<T: Transport>(from: &Writer<'_, T>, book: &Book, note: &Txid) -> Result<Before, Refusal> {
    let paid = waiting(from, book, note)?.paid;
    let rate = paid.fee.checked_mul(1_000).ok_or(BuildError::Amounts)?.div_ceil(paid.size.max(1));
    Ok(Before { fee: paid.fee, rate, least: paid.least_rate()? })
}

/// What a note would cost with the coins of now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cost {
    pub fee: u64,
    pub vsize: u64,
}

/// The bytes that a password adds to a record: its salt, and how hard it is to try passwords.
const PASSWORD_ADDS: usize = 19;

/// What `more` bytes add to the size of a record in these outputs: the last one is filled up, and
/// the rest is in a new one.
fn grows_by(built: &Transaction, more: usize) -> u64 {
    // With the amount and the length of the script.
    let size = |payload: usize| 9 + if payload > 75 { 3 } else { 2 } + payload;
    let last = built.outputs.iter().map(|output| &output.script_pubkey).rfind(|script| script.first() == Some(&0x6a));
    let last = last.map_or(0, |script| script.len() - if script.len() > 77 { 3 } else { 2 });
    let all = last + more;
    let after = if all > MAX_OUTPUT_BYTES { size(MAX_OUTPUT_BYTES) + size(all - MAX_OUTPUT_BYTES) } else { size(all) };
    (after - size(last)) as u64
}

/// The cost of `note` before it is made. Nothing is signed, reserved or kept, and a password is
/// not used: the size is that of the note without one, and what a password adds. The refusals are
/// those of [`write`], but those of the signed bytes.
///
/// The server is asked as in [`write`]: with a net that only knows what was asked before, this is
/// quick enough for each change of a text.
pub fn cost<T: Transport>(
    from: &Writer<'_, T>,
    book: &Book,
    note: &NewNote<'_>,
    fee_rate: FeeRate,
) -> Result<Cost, Refusal> {
    let Drafted { draft, coins, cards, .. } = drafted(from, book, note, fee_rate, true)?;
    let change = from.keys.notebook().address(CHANGE, 0).map_err(|_| BuildError::ChangeScript)?.spk;
    let built = draft.build(&coins, cards, change, fee_rate, 0)?;
    let password = match *note {
        NewNote::Public { .. } => None,
        NewNote::Private { password, .. } | NewNote::Myself { password, .. } => password,
    };
    let Some((password, _)) = password else { return Ok(Cost { fee: built.fee(), vsize: built.vsize() }) };
    if password.is_empty() {
        return Err(BuildError::Seal(SealError::EmptyPassword).into());
    }
    let vsize = built.vsize() + grows_by(&built.transaction(), PASSWORD_ADDS);
    Ok(Cost { fee: fee_rate.fee(vsize), vsize })
}

/// What only the owner can read in the signed bytes. No `Debug`: it is secret.
pub struct Inside {
    pub text: Zeroizing<String>,
    /// The note brings the own contact card.
    pub with_card: bool,
}

impl Prepared {
    /// The text of a private note, and whether the own card is with it, opened again out of the signed bytes with the keys of the
    /// notebook: what the confirm screen shows, and never what was typed. `None`: it could not be
    /// opened, or needs the password. A public text is in [`Self::facts`]. With a password this
    /// runs Argon2.
    pub fn inside(
        &self,
        session: &Session,
        scan: &NotebookScan,
        keys: &NotebookKeys,
        password: Option<&str>,
    ) -> Option<Inside> {
        let (text, with_card) = session.text_of_own(scan, keys, self.facts.bytes_to_send()?, password)?;
        Some(Inside { text, with_card })
    }
}

#[cfg(test)]
#[path = "notebook_again_tests.rs"]
mod tests;
