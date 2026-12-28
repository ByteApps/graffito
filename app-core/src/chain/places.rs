//! Who spent a coin, and which block a transaction is in and where: what each kind of
//! server answers, the questions to an Esplora server, and the checks of an answer.
//! Electrum and Core ask in their own files ([`super::Transport::spenders`],
//! [`super::Transport::tx_places`]).
//!
//! "Not known" is an answer of its own here. A server that lacks a transaction, or that
//! cannot say who spent a coin, never counts as one that said "nobody".

use std::collections::BTreeMap;

use bitcoin::hashes::{sha256d, Hash};
use notes_core::note_format::parse::{split_outpoint, Outpoint, ParsedTx, Txid};
use serde::Deserialize;

use crate::Error;

use super::transport::Transport;

/// Who spent a coin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spender {
    /// This transaction, waiting or in a block, with its bytes.
    Transaction { txid: Txid, raw: Vec<u8> },
    /// The server has the coin and says that nothing spends it, no waiting transaction
    /// either.
    Nobody,
    /// The server does not have the coin, or cannot say. Never the same as
    /// [`Spender::Nobody`].
    NotKnown,
}

/// Where a transaction is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxPlace {
    InBlock(BlockPlace),
    /// The server has the transaction, and it is in no block of the best chain.
    Waiting,
    /// The server does not have the transaction, or cannot say.
    NotKnown,
}

/// A place in the best chain, on the word of the server: whether the chain has this
/// block is not checked. The position is checked against the header where the server
/// gives a merkle proof, so the two at least fit together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockPlace {
    pub height: u32,
    /// In the order of the bytes, as a [`Txid`].
    pub hash: [u8; 32],
    /// 0 is the block's first transaction. `None`: the server does not say. Two
    /// transactions of one block are then in no known order.
    pub position: Option<u32>,
}

/// The id in the order of the bytes, from the hex that servers write.
pub(crate) fn txid_from_hex(text: &str) -> Result<Txid, Error> {
    let mut id = [0; 32];
    hex::decode_to_slice(text, &mut id).map_err(|_| Error::Json("a transaction id that is none".into()))?;
    id.reverse();
    Ok(id)
}

pub(crate) fn txid_hex(id: &Txid) -> String {
    let mut id = *id;
    id.reverse();
    hex::encode(id)
}

/// A transaction and its bytes.
pub(super) type RawTx = (Vec<u8>, ParsedTx);

/// Read a transaction that a server gave for `txid`: an error if it is another one.
pub(super) fn tx_from_hex(txid: &Txid, text: &str) -> Result<RawTx, Error> {
    let not_it = || Error::Json("the server's transaction is not the one that was asked for".into());
    let raw = hex::decode(text.trim()).map_err(|_| not_it())?;
    let tx = ParsedTx::parse(&raw).map_err(|_| not_it())?;
    if tx.txid() != *txid {
        return Err(not_it());
    }
    Ok((raw, tx))
}

pub(super) fn spends(tx: &ParsedTx, coin: &Outpoint) -> bool {
    tx.inputs().iter().any(|input| input.spends == *coin)
}

/// The check of every backend's answer: a spender has the id it is named by, and spends
/// the coin.
pub(super) fn check_spender(coin: &Outpoint, spender: &Spender) -> Result<(), Error> {
    if let Spender::Transaction { txid, raw } = spender {
        let fits = ParsedTx::parse(raw).is_ok_and(|tx| tx.txid() == *txid && spends(&tx, coin));
        if !fits {
            return Err(Error::Json("the server named a transaction that does not spend the coin".into()));
        }
    }
    Ok(())
}

pub(super) fn contradiction() -> Error {
    Error::Json("the server's answers about a block do not fit together".into())
}

/// A merkle proof, in the form that Esplora and Electrum both write.
#[derive(Debug, Deserialize)]
pub(super) struct Proof {
    block_height: u32,
    merkle: Vec<String>,
    pos: u32,
}

pub(super) fn header_hash(header: &[u8]) -> [u8; 32] {
    sha256d::Hash::hash(header).to_byte_array()
}

/// The position that `proof` shows for `txid` in the block with this header.
pub(super) fn proven_position(txid: &Txid, height: u32, header: &[u8], proof: &Proof) -> Result<u32, Error> {
    if header.len() != 80 || proof.block_height != height {
        return Err(contradiction());
    }
    let mut hash = *txid;
    let mut at = proof.pos;
    for other in &proof.merkle {
        let other = txid_from_hex(other)?;
        // The last one of an odd row is paired with itself, on the left. On the right
        // it would be a second position for the same transaction.
        if at & 1 == 1 && other == hash {
            return Err(contradiction());
        }
        let pair = if at & 1 == 0 { [hash, other] } else { [other, hash] };
        hash = header_hash(&pair.concat());
        at >>= 1;
    }
    if at != 0 || hash != header[36..68] {
        return Err(contradiction());
    }
    Ok(proof.pos)
}

// ---- Esplora ----

/// `None` for a 404: the server does not have it.
fn unless_404(answer: Result<String, Error>) -> Result<Option<String>, Error> {
    match answer {
        Ok(text) => Ok(Some(text)),
        Err(Error::Http(m)) if m.trim_start().starts_with("404") => Ok(None),
        Err(e) => Err(e),
    }
}

fn read<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, Error> {
    serde_json::from_str(text).map_err(|e| Error::Json(e.to_string()))
}

/// `spent` has no default: an answer without it says nothing.
#[derive(Debug, Deserialize)]
struct OutSpend {
    spent: bool,
    #[serde(default)]
    txid: Option<String>,
}

/// `/tx/:txid/outspends` has one entry for each output, and is a 404 for a transaction
/// that the server lacks. The form for one output, `/outspend/:vout`, says "not spent"
/// for those as well, so it is not asked.
pub(super) fn esplora_spenders<T: Transport + ?Sized>(server: &T, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
    let mut asked: BTreeMap<Txid, Option<Vec<OutSpend>>> = BTreeMap::new();
    let mut found = Vec::new();
    let mut named = Vec::new();
    for coin in coins {
        let (made_by, vout) = split_outpoint(coin);
        if let std::collections::btree_map::Entry::Vacant(entry) = asked.entry(made_by) {
            let text = unless_404(server.get_text(&format!("/tx/{}/outspends", txid_hex(&made_by))))?;
            entry.insert(text.map(|text| read(&text)).transpose()?);
        }
        let output = asked[&made_by].as_ref().and_then(|list| list.get(vout as usize));
        found.push(match output {
            Some(OutSpend { spent: false, txid: None }) => Spender::Nobody,
            Some(OutSpend { spent: true, txid: Some(by) }) => {
                let txid = txid_from_hex(by)?;
                named.push(txid);
                Spender::Transaction { txid, raw: Vec::new() }
            }
            _ => Spender::NotKnown,
        });
    }
    let paths: Vec<String> = named.iter().map(|id| format!("/tx/{}/hex", txid_hex(id))).collect();
    if !paths.is_empty() {
        let mut texts = server.get_texts(&paths)?.into_iter();
        for spender in &mut found {
            if let Spender::Transaction { txid, raw } = spender {
                let text = texts.next().ok_or_else(|| Error::Json("the server did not answer every question".into()))?;
                *raw = tx_from_hex(txid, &text)?.0;
            }
        }
    }
    Ok(found)
}

#[derive(Debug, Deserialize)]
struct PlacedTx {
    txid: String,
    status: PlacedStatus,
}

#[derive(Debug, Deserialize)]
struct PlacedStatus {
    confirmed: bool,
    #[serde(default)]
    block_height: Option<u32>,
    #[serde(default)]
    block_hash: Option<String>,
}

/// Three questions for each transaction, and the header only once for a block. The
/// status comes from `/tx/:txid`: `/tx/:txid/status` says "not confirmed" also for a
/// transaction that the server lacks.
pub(super) fn esplora_places<T: Transport + ?Sized>(server: &T, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
    let mut headers: BTreeMap<[u8; 32], Option<Vec<u8>>> = BTreeMap::new();
    let mut found = Vec::new();
    for txid in txids {
        let id = txid_hex(txid);
        let Some(text) = unless_404(server.get_text(&format!("/tx/{id}")))? else {
            found.push(TxPlace::NotKnown);
            continue;
        };
        let tx: PlacedTx = read(&text)?;
        if txid_from_hex(&tx.txid)? != *txid {
            return Err(Error::Json("the server's transaction is not the one that was asked for".into()));
        }
        found.push(match tx.status {
            PlacedStatus { confirmed: false, .. } => TxPlace::Waiting,
            PlacedStatus { block_height: Some(height), block_hash: Some(hash), .. } => {
                let position = esplora_position(server, txid, height, &hash, &mut headers)?;
                TxPlace::InBlock(BlockPlace { height, hash: txid_from_hex(&hash)?, position })
            }
            _ => TxPlace::NotKnown,
        });
    }
    Ok(found)
}

fn esplora_position<T: Transport + ?Sized>(
    server: &T,
    txid: &Txid,
    height: u32,
    block: &str,
    headers: &mut BTreeMap<[u8; 32], Option<Vec<u8>>>,
) -> Result<Option<u32>, Error> {
    let hash = txid_from_hex(block)?;
    let Some(proof) = unless_404(server.get_text(&format!("/tx/{}/merkle-proof", txid_hex(txid))))? else {
        return Ok(None);
    };
    if let std::collections::btree_map::Entry::Vacant(entry) = headers.entry(hash) {
        let text = unless_404(server.get_text(&format!("/block/{block}/header")))?;
        let header = text.map(|text| hex::decode(text.trim()).map_err(|_| contradiction())).transpose()?;
        entry.insert(header);
    }
    let Some(header) = &headers[&hash] else {
        return Ok(None);
    };
    if header_hash(header) != hash {
        return Err(contradiction());
    }
    proven_position(txid, height, header, &read(&proof)?).map(Some)
}

#[cfg(test)]
#[path = "places_tests.rs"]
pub(super) mod tests;
