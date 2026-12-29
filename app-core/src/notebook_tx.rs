//! PSBTs and signatures for the transactions of the new note format, which
//! `notes_core::note_format::build` puts together (docs/NOTE-FORMAT.md 4). All
//! inputs are coins of one [`Notebook`]. No network and no files.
//!
//! What the CALLER does, in this order:
//!
//! 1. [`Book::reserve`](crate::notebook_store::Book::reserve), which saves the book. The script of that address is the change of the
//!    transaction. For a replacement the address of the old one is used again.
//! 2. Build, then [`sign`] and [`Signed::read`], which gives the [`Facts`] of the confirm
//!    screen.
//!    An emptying step and the joins before an end can be several transactions, each
//!    with an address of its own: these steps are done for one, then
//!    `empty_mailboxes` or `join_before_end` is asked for the next. Until all joins
//!    are in blocks, `end` answers `BuildError::NotInABlock`.
//! 3. [`Book::save_send`](crate::notebook_store::Book::save_send): `mark_sent` with the id of
//!    the reservation for the change, `mark_used` for every other address of the notebook that
//!    is paid, and the book is saved. Only then it gives the bytes for the network. If a payment
//!    turned out to have no change, `release_change` with that id instead of `mark_sent`.
//!    A replacement has no reservation of its own: if that of the transaction it
//!    replaces is still pending, `mark_sent` with that id, otherwise `mark_used` for
//!    the change; never `release_change` before that. If it has no change and the old
//!    reservation is settled, there is nothing to release; one still pending is
//!    released only when nobody can broadcast the old transaction any more.
//!    If a payment had no change, so that its reservation was released, and the payment
//!    that replaces it may have one (a higher fee can add coins), the replacement takes
//!    a reservation of its own as in step 1, settled as for a first transaction.
//!
//! Nothing here looks at the book.

use bitcoin::hashes::Hash;
use bitcoin::{Psbt, Txid};
use miniscript::psbt::{PsbtInputExt, PsbtOutputExt};
use notes_core::note_format::build::Unsigned;
use notes_core::note_format::coins::{Coin, Place};
use notes_core::note_format::parse::{outpoint, split_outpoint};

use crate::funding::FundingUtxo;
use crate::identity::KeyMaterial;
use crate::notebook_account::{Notebook, CHANGE};
use crate::notebook_confirm::{self, Facts, Lookups, Meant};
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
///
/// Only for [`sign`]. External signers are not in the first version, so no PSBT of a notebook
/// leaves this crate: signed elsewhere, its bytes could reach the network without
/// [`notebook_confirm::read`]. Who makes this public for them has to close that way first.
pub(crate) fn psbt(notebook: &Notebook, tx: &Unsigned, change_index: u32) -> Result<Psbt, Error> {
    let bytes = tx.transaction().serialize_legacy();
    let mut psbt = with_coins(notebook, &bytes, tx.inputs())?;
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

/// `coins` are those of the inputs, in the same order.
fn with_coins(notebook: &Notebook, bytes: &[u8], coins: &[Coin]) -> Result<Psbt, Error> {
    let unsigned: bitcoin::Transaction =
        bitcoin::consensus::deserialize(bytes).map_err(|_| err("not a transaction"))?;
    let mut psbt =
        Psbt::from_unsigned_tx(unsigned).map_err(|_| err("not an unsigned transaction"))?;
    for (input, coin) in psbt.inputs.iter_mut().zip(coins) {
        let (chain, index) = place(coin)?;
        input.witness_utxo = Some(bitcoin::TxOut {
            value: bitcoin::Amount::from_sat(coin.sats),
            script_pubkey: notebook.address(chain, index)?.spk.into(),
        });
        input
            .update_with_descriptor_unchecked(&notebook.source().definite(chain, index)?)
            .map_err(|_| err("no key origin for a coin"))?;
    }
    Ok(psbt)
}

fn place(coin: &Coin) -> Result<(usize, u32), Error> {
    let chain =
        usize::try_from(coin.place.chain).map_err(|_| err("no such address in a notebook"))?;
    Ok((chain, coin.place.index))
}

/// A signed transaction that was read again and is what was asked for. It gives its bytes to
/// nobody but [`crate::notebook_confirm`]: what goes to the network are the bytes that were
/// checked against what the person meant, from
/// [`Book::save_send`](crate::notebook_store::Book::save_send). This compiles:
///
/// ```
/// use app_core::notebook_confirm::{Facts, Lookups, Meant};
/// use app_core::notebook_tx::Signed;
/// use notes_core::note_format::build::Unsigned;
/// fn check(signed: &Signed, built: &Unsigned, meant: &Meant<'_>, known: &Lookups<'_>) -> Facts {
///     signed.read(built, meant, known).unwrap()
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0616
/// use app_core::chain::{ChainClient, Transport};
/// use app_core::notebook_tx::Signed;
/// fn send<T: Transport>(net: &ChainClient<T>, signed: &Signed) {
///     let _ = net.broadcast(&hex::encode(&signed.raw));
/// }
/// ```
///
/// Nor does this: nobody outside gets the PSBT, to sign and finish it another way.
///
/// ```compile_fail,E0603
/// use app_core::notebook_tx::psbt;
/// ```
///
/// `Debug` shows of the bytes only how many.
#[derive(Clone)]
pub struct Signed {
    raw: Vec<u8>,
    txid: String,
}

impl core::fmt::Debug for Signed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Signed")
            .field("raw_len", &self.raw.len())
            .field("txid", &self.txid)
            .finish()
    }
}

impl Signed {
    /// The id as explorers show it.
    pub fn txid(&self) -> &str {
        &self.txid
    }

    /// [`notebook_confirm::read`] on these bytes. `built` is what was signed.
    pub fn read(
        &self,
        built: &Unsigned,
        meant: &Meant<'_>,
        known: &Lookups<'_>,
    ) -> Result<Facts, Error> {
        notebook_confirm::read(&self.raw, built, meant, known)
    }

    #[cfg(test)]
    pub(crate) fn raw_for_test(&self) -> &[u8] {
        &self.raw
    }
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
    let (raw, txid) = signed_bytes(notebook, material, psbt(notebook, tx, change_index)?, tx.inputs())?;
    tx.check_signed(&raw)
        .map_err(|e| Error::Funding(e.to_string()))?;
    Ok(Signed { raw, txid })
}

/// The size in vB of a transaction that this notebook has signed before, by its bytes without
/// witnesses and the coins of its inputs in the same order. Its signatures are made again, the
/// same as then: a signature has no random part. Only the size leaves this function.
pub(crate) fn signed_vsize(
    notebook: &Notebook,
    material: &KeyMaterial,
    unsigned: &[u8],
    coins: &[Coin],
) -> Result<u64, Error> {
    let psbt = with_coins(notebook, unsigned, coins)?;
    let (raw, _) = signed_bytes(notebook, material, psbt, coins)?;
    let tx: bitcoin::Transaction =
        bitcoin::consensus::deserialize(&raw).map_err(|_| err("not a transaction"))?;
    Ok(tx.vsize() as u64)
}

/// The whole transaction and its id.
fn signed_bytes(
    notebook: &Notebook,
    material: &KeyMaterial,
    mut psbt: Psbt,
    inputs: &[Coin],
) -> Result<(Vec<u8>, String), Error> {
    let mut coins = Vec::with_capacity(inputs.len());
    for coin in inputs {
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
    if signed != coins.len() || signed != psbt.inputs.len() {
        return Err(err("not every coin was signed for"));
    }
    // Checks each signature against the script and the amount of its coin.
    let (raw_hex, txid, _) = finalize_extract(psbt)?;
    let raw = hex::decode(&raw_hex).map_err(|_| err("not a transaction"))?;
    Ok((raw, txid))
}

#[cfg(test)]
#[path = "notebook_tx_tests.rs"]
mod tests;
