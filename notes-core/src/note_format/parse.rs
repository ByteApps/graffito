//! A transaction as others write it. [`crate::decode`] takes only what this
//! app builds; a reader of the note format does not look at sequence numbers
//! (4.2) and meets inputs of other wallets.

use crate::decode::{checked_usize, Reader};
use crate::keys::double_sha256;
use crate::tx::{varint_len, TxOut};
use crate::Error;

/// An outpoint as it stands in an input: the transaction id in internal byte
/// order, then the output index in little-endian (2.1). Coins of equal value are
/// ordered by these bytes.
pub type Outpoint = [u8; 36];
/// A transaction id in internal byte order.
pub type Txid = [u8; 32];

/// No block holds a larger transaction.
const MAX_BYTES: usize = 4_000_000;

pub fn outpoint(txid: &Txid, vout: u32) -> Outpoint {
    let mut out = [0; 36];
    out[..32].copy_from_slice(txid);
    out[32..].copy_from_slice(&vout.to_le_bytes());
    out
}

/// The transaction id and the output index of an outpoint.
pub fn split_outpoint(outpoint: &Outpoint) -> (Txid, u32) {
    let (txid, vout) = outpoint.split_at(32);
    (
        txid.try_into().expect("32 bytes"),
        u32::from_le_bytes(vout.try_into().expect("4 bytes")),
    )
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedInput {
    pub spends: Outpoint,
    pub script_sig: Vec<u8>,
    pub sequence: u32,
    pub witness: Vec<Vec<u8>>,
}

/// A transaction read from its bytes. It cannot be changed, so its id is always
/// the hash of what was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedTx {
    txid: Txid,
    version: i32,
    lock_time: u32,
    inputs: Vec<ParsedInput>,
    outputs: Vec<TxOut>,
}

impl ParsedTx {
    /// Reads any transaction, with witness or without. The bytes are all of it.
    pub fn parse(raw: &[u8]) -> Result<Self, Error> {
        if raw.len() > MAX_BYTES {
            return Err(Error::Decode("transaction too large"));
        }
        let mut r = Reader::new(raw);
        let version = r.i32_le()?;
        let mut body = 4;
        let mut n_in = count(&mut r)?;
        // No transaction has zero inputs, so this is the marker of BIP-144.
        let segwit = n_in == 0;
        if segwit {
            if r.u8()? != 1 {
                return Err(Error::Decode("unsupported segwit flag"));
            }
            body = 6;
            n_in = count(&mut r)?;
        }
        if n_in == 0 {
            return Err(Error::Decode("a transaction without inputs"));
        }

        // Every list grows by what was read, never by the count that is claimed.
        let mut inputs = Vec::new();
        for _ in 0..n_in {
            inputs.push(ParsedInput {
                spends: r.take(36)?.try_into().expect("36 bytes"),
                script_sig: bytes(&mut r)?,
                sequence: r.u32_le()?,
                witness: Vec::new(),
            });
        }
        let mut outputs = Vec::new();
        for _ in 0..count(&mut r)? {
            outputs.push(TxOut {
                value: r.u64_le()?,
                script_pubkey: bytes(&mut r)?,
            });
        }
        let body = &raw[body..raw.len() - r.remaining()];
        if segwit {
            for input in &mut inputs {
                for _ in 0..count(&mut r)? {
                    input.witness.push(bytes(&mut r)?);
                }
            }
        }
        let lock_time = r.u32_le()?;
        if r.remaining() != 0 {
            return Err(Error::Decode("trailing bytes after transaction"));
        }
        let hashed = [&raw[..4], body, &lock_time.to_le_bytes()].concat();
        Ok(ParsedTx {
            txid: double_sha256(&hashed),
            version,
            lock_time,
            inputs,
            outputs,
        })
    }

    pub fn txid(&self) -> Txid {
        self.txid
    }

    pub fn version(&self) -> i32 {
        self.version
    }

    pub fn lock_time(&self) -> u32 {
        self.lock_time
    }

    /// At least one.
    pub fn inputs(&self) -> &[ParsedInput] {
        &self.inputs
    }

    pub fn outputs(&self) -> &[TxOut] {
        &self.outputs
    }

    /// The outpoint of output `index`.
    pub fn outpoint(&self, index: usize) -> Option<Outpoint> {
        let vout = u32::try_from(index).ok()?;
        (index < self.outputs.len()).then(|| outpoint(&self.txid, vout))
    }

    /// The output that `spent` names, if it is one of this transaction.
    pub fn output_at(&self, spent: &Outpoint) -> Option<&TxOut> {
        let (txid, vout) = split_outpoint(spent);
        let index = usize::try_from(vout).ok()?;
        self.outputs.get(index).filter(|_| txid == self.txid)
    }
}

/// A count or length. The network refuses one that is not in the shortest form,
/// and the id would not be the hash of the bytes a node keeps.
fn count(r: &mut Reader) -> Result<usize, Error> {
    let before = r.remaining();
    let n = checked_usize(r.varint()?)?;
    if before - r.remaining() != varint_len(n) {
        return Err(Error::Decode("count not in its shortest form"));
    }
    Ok(n)
}

fn bytes(r: &mut Reader) -> Result<Vec<u8>, Error> {
    let len = count(r)?;
    Ok(r.take(len)?.to_vec())
}
