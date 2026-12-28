//! PSBTs and signatures for the transactions of the new note format, which
//! `notes_core::note_format::build` puts together (docs/NOTE-FORMAT.md 4). All
//! inputs are coins of one [`Notebook`]. No network and no files.
//!
//! What the CALLER does, in this order:
//!
//! 1. [`AddressBook::reserve_change`](crate::notebook_account::AddressBook::reserve_change),
//!    then save the book. The script of that address is the change of the
//!    transaction. For a replacement the address of the old one is used again.
//! 2. Build, then [`sign`]; or [`psbt`] for an external signer, and
//!    `Unsigned::check_signed` on what comes back.
//!    An emptying step and the joins before an end can be several transactions, each
//!    with an address of its own: these steps are done for one, then
//!    `empty_mailboxes` or `join_before_end` is asked for the next. Until all joins
//!    are in blocks, `end` answers `BuildError::NotInABlock`.
//! 3. `mark_sent` with the id of the reservation for the change, and `mark_used` for
//!    every other address of the notebook that is paid. Then save the book. Only then
//!    hand the bytes to the network. If a payment turned out to have no change,
//!    `release_change` with that id instead of `mark_sent`.
//!    A replacement has no reservation of its own: if that of the transaction it
//!    replaces is still pending, `mark_sent` with that id, otherwise `mark_used` for
//!    the change; never `release_change` before that. If it has no change and the old
//!    reservation is settled, there is nothing to release; one still pending is
//!    released only when nobody can broadcast the old transaction any more.
//!    If a payment had no change, so that its reservation was released, and the payment
//!    that replaces it may have one (a higher fee can add coins), the replacement takes
//!    a reservation of its own as in step 1, settled as for a first transaction.
//!
//! Nothing here looks at the book, so a step left out is not noticed.

use bitcoin::hashes::Hash;
use bitcoin::{Psbt, Txid};
use miniscript::psbt::{PsbtInputExt, PsbtOutputExt};
use notes_core::note_format::build::Unsigned;
use notes_core::note_format::coins::{Coin, Place};
use notes_core::note_format::parse::{outpoint, split_outpoint};

use crate::funding::FundingUtxo;
use crate::identity::KeyMaterial;
use crate::notebook_account::{Notebook, CHANGE};
use crate::psbt_build::sign_own_wpkh_inputs;
use crate::psbt_finalize::finalize_extract;
use crate::Error;

fn err(text: &str) -> Error {
    Error::Funding(text.into())
}

/// A coin of a scan of [`Notebook::source`], as the note format takes it.
pub fn coin(found: &FundingUtxo) -> Result<Coin, Error> {
    let txid: Txid = found
        .txid
        .parse()
        .map_err(|_| err("not a transaction id"))?;
    let chain = u32::try_from(found.chain).map_err(|_| err("no such address in a notebook"))?;
    Ok(Coin {
        outpoint: outpoint(&txid.to_byte_array(), found.vout),
        sats: found.value,
        place: Place {
            chain,
            index: found.index,
        },
        confirmed: found.confirmed,
    })
}

/// The unsigned PSBT, with the BIP-84 key origin of every input and of the change.
/// `change_index` is the address on the note chain that was reserved for it.
///
/// Refused if the change goes anywhere else (1.3): who signs that gives the
/// notebook's chain away.
pub fn psbt(notebook: &Notebook, tx: &Unsigned, change_index: u32) -> Result<Psbt, Error> {
    let bytes = tx.transaction().serialize_legacy();
    let unsigned: bitcoin::Transaction =
        bitcoin::consensus::deserialize(&bytes).map_err(|_| err("not a transaction"))?;
    let mut psbt =
        Psbt::from_unsigned_tx(unsigned).map_err(|_| err("not an unsigned transaction"))?;
    for (input, coin) in psbt.inputs.iter_mut().zip(tx.inputs()) {
        let (chain, index) = place(coin)?;
        input.witness_utxo = Some(bitcoin::TxOut {
            value: bitcoin::Amount::from_sat(coin.sats),
            script_pubkey: notebook.address(chain, index)?.spk.into(),
        });
        input
            .update_with_descriptor_unchecked(&notebook.source().definite(chain, index)?)
            .map_err(|_| err("no key origin for a coin"))?;
    }
    if let Some(change) = tx.change() {
        if change.script_pubkey != notebook.address(CHANGE, change_index)?.spk {
            return Err(err("the change does not go to the notebook"));
        }
        psbt.outputs[tx.recipients().len()]
            .update_with_descriptor_unchecked(&notebook.source().definite(CHANGE, change_index)?)
            .map_err(|_| err("no key origin for the change"))?;
    }
    Ok(psbt)
}

fn place(coin: &Coin) -> Result<(usize, u32), Error> {
    let chain =
        usize::try_from(coin.place.chain).map_err(|_| err("no such address in a notebook"))?;
    Ok((chain, coin.place.index))
}

/// A signed transaction that was read again and is what was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// What goes to the network, AFTER the book is saved.
    pub raw_hex: String,
    /// The id as explorers show it.
    pub txid: String,
}

/// Signs every input with the notebook's own keys, each derived for its input and
/// wiped. The finished bytes are parsed again and compared with what was asked
/// for; if anything differs, no signature leaves this function.
pub fn sign(
    notebook: &Notebook,
    material: &KeyMaterial,
    tx: &Unsigned,
    change_index: u32,
) -> Result<Signed, Error> {
    let mut psbt = psbt(notebook, tx, change_index)?;
    let mut coins = Vec::with_capacity(tx.inputs().len());
    for coin in tx.inputs() {
        let (chain, index) = place(coin)?;
        let (txid, vout) = split_outpoint(&coin.outpoint);
        coins.push(FundingUtxo {
            txid: Txid::from_byte_array(txid).to_string(),
            vout,
            value: coin.sats,
            address: notebook.address(chain, index)?.address,
            chain,
            index,
            confirmed: coin.confirmed,
        });
    }
    // Refuses the key of another notebook before anything is signed.
    let first = coins.first().ok_or_else(|| err("no coins"))?;
    drop(notebook.private_key(material, first.chain, first.index)?);

    let signed = sign_own_wpkh_inputs(
        &mut psbt,
        material,
        notebook.network(),
        notebook.number(),
        &coins,
    )?;
    if signed != coins.len() {
        return Err(err("not every coin was signed for"));
    }
    // Checks each signature against the script and the amount of its coin.
    let (raw_hex, txid, _) = finalize_extract(psbt)?;
    let raw = hex::decode(&raw_hex).map_err(|_| err("not a transaction"))?;
    tx.check_signed(&raw)
        .map_err(|e| Error::Funding(e.to_string()))?;
    Ok(Signed { raw_hex, txid })
}

#[cfg(test)]
#[path = "notebook_tx_tests.rs"]
mod tests;
