//! One transaction, checked by 9.2: it is the one that was asked for, and the owner of a
//! coin signed it at the input that spends this coin.
//!
//! What it does not say: that the transaction is in a block, or that its other inputs
//! are signed.

use k256::ecdsa::signature::hazmat::PrehashVerifier;
use k256::ecdsa::{Signature, VerifyingKey};

use super::parse::{Outpoint, ParsedTx, Txid};
use super::shape::is_p2wpkh;
use crate::keys::{double_sha256, hash160};
use crate::tx::{write_varint, TxOut};
use crate::wpkh::{p2wpkh_script_code, SIGHASH_ALL};

/// A transaction signed at one input. Only the check of 9.2 makes one, so what takes it
/// never takes an unchecked transaction. This compiles:
///
/// ```
/// use notes_core::note_format::{parse::ParsedTx, signed::Signed};
/// fn go_on(_: &Signed) {}
/// fn step(txid: &[u8; 32], raw: &[u8], before: &ParsedTx) {
///     go_on(&Signed::check(txid, raw, 0, before).unwrap());
/// }
/// ```
///
/// and this does not:
///
/// ```compile_fail,E0308
/// use notes_core::note_format::{parse::ParsedTx, signed::Signed};
/// fn go_on(_: &Signed) {}
/// fn step(raw: &[u8]) {
///     go_on(&ParsedTx::parse(raw).unwrap());
/// }
/// ```
///
/// ```compile_fail,E0451
/// use notes_core::note_format::{parse::ParsedTx, signed::Signed};
/// fn made_by_hand(tx: ParsedTx) -> Signed {
///     Signed { tx, input: 0 }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    tx: ParsedTx,
    input: usize,
}

/// Why a transaction does not pass 9.2.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotSigned {
    /// The bytes are no transaction, or one with another id.
    OtherTransaction,
    /// There is no such input, or no input that spends the coin.
    NoSuchInput,
    /// The transaction given for the coin did not make it.
    OtherCoin,
    /// The coin is not P2WPKH.
    NotP2wpkh,
    /// The input does not have an empty script and two parts of witness.
    Witness,
    /// The signature does not end in `01`.
    SighashType,
    /// Not 33 bytes of a public key whose hash is in the script.
    Key,
    /// Not in the encoding of BIP-66, or not valid.
    Signature,
}

/// The transaction with the id `asked`, from the bytes a source gave for it.
pub(super) fn fetched(asked: &Txid, raw: &[u8]) -> Option<ParsedTx> {
    let tx = ParsedTx::parse(raw).ok()?;
    (tx.txid() == *asked).then_some(tx)
}

impl Signed {
    /// 9.2 for input `input`. `before` is the transaction that this input spends.
    pub fn check(
        asked: &Txid,
        raw: &[u8],
        input: usize,
        before: &ParsedTx,
    ) -> Result<Self, NotSigned> {
        let tx = fetched(asked, raw).ok_or(NotSigned::OtherTransaction)?;
        Self::at(tx, input, before)
    }

    /// The same for the input that spends `coin`, an output of `before`.
    pub fn check_spend(
        asked: &Txid,
        raw: &[u8],
        coin: &Outpoint,
        before: &ParsedTx,
    ) -> Result<Self, NotSigned> {
        let tx = fetched(asked, raw).ok_or(NotSigned::OtherTransaction)?;
        let input = tx.inputs().iter().position(|i| i.spends == *coin);
        Self::at(tx, input.ok_or(NotSigned::NoSuchInput)?, before)
    }

    /// Steps 2 to 4 of 9.2, for a transaction that is the one asked for.
    pub(super) fn at(tx: ParsedTx, input: usize, before: &ParsedTx) -> Result<Self, NotSigned> {
        let spending = tx.inputs().get(input).ok_or(NotSigned::NoSuchInput)?;
        // `None` too if `before` has another id than the one the input names.
        let coin = before.output_at(&spending.spends);
        let coin = coin.ok_or(NotSigned::OtherCoin)?;
        if !is_p2wpkh(&coin.script_pubkey) {
            return Err(NotSigned::NotP2wpkh);
        }
        // Consensus wants the script empty (BIP-141). The signature does not cover it but
        // the id does, so anybody could make a second transaction out of a signed one.
        let ([signature, key], []) = (&spending.witness[..], &spending.script_sig[..]) else {
            return Err(NotSigned::Witness);
        };
        let Some((&SIGHASH_ALL, der)) = signature.split_last() else {
            return Err(NotSigned::SighashType);
        };
        let key_hash = hash160(key);
        // 02 or 03: the library also reads keys that start with 05, no node does.
        if key.len() != 33 || !matches!(key[0], 2 | 3) || key_hash != coin.script_pubkey[2..] {
            return Err(NotSigned::Key);
        }
        let key = VerifyingKey::from_sec1_bytes(key).map_err(|_| NotSigned::Key)?;
        let signature = read_signature(der).ok_or(NotSigned::Signature)?;
        let hash = signature_hash(&tx, input, &key_hash, coin);
        key.verify_prehash(&hash, &signature)
            .map_err(|_| NotSigned::Signature)?;
        Ok(Signed { tx, input })
    }

    #[cfg(test)]
    pub(super) fn for_test(tx: ParsedTx, input: usize) -> Self {
        Signed { tx, input }
    }

    pub fn tx(&self) -> &ParsedTx {
        &self.tx
    }

    /// The input whose signature was checked: `j` in 9.3.
    pub fn input(&self) -> usize {
        self.input
    }

    /// The coin that this input spends.
    pub fn spends(&self) -> &Outpoint {
        &self.tx.inputs()[self.input].spends
    }

    pub(super) fn into_tx(self) -> ParsedTx {
        self.tx
    }
}

/// The hash that input `input` signs with SIGHASH_ALL (BIP-143). Version, sequence
/// numbers and lock time are those of the transaction: the other one, in `wpkh.rs`, is
/// for transactions this app builds and has them fixed.
fn signature_hash(tx: &ParsedTx, input: usize, key_hash: &[u8; 20], coin: &TxOut) -> [u8; 32] {
    let (mut coins, mut sequences, mut outputs) = (Vec::new(), Vec::new(), Vec::new());
    for i in tx.inputs() {
        coins.extend_from_slice(&i.spends);
        sequences.extend_from_slice(&i.sequence.to_le_bytes());
    }
    for o in tx.outputs() {
        outputs.extend_from_slice(&o.value.to_le_bytes());
        write_varint(&mut outputs, o.script_pubkey.len() as u64);
        outputs.extend_from_slice(&o.script_pubkey);
    }
    let script = p2wpkh_script_code(key_hash);
    let parts: [&[u8]; 11] = [
        &tx.version().to_le_bytes(),
        &double_sha256(&coins),
        &double_sha256(&sequences),
        &tx.inputs()[input].spends,
        &[script.len() as u8],
        &script,
        &coin.value.to_le_bytes(),
        &tx.inputs()[input].sequence.to_le_bytes(),
        &double_sha256(&outputs),
        &tx.lock_time().to_le_bytes(),
        &u32::from(SIGHASH_ALL).to_le_bytes(),
    ];
    double_sha256(&parts.concat())
}

/// Reads a signature as nodes do. The encoding is that of BIP-66, which every block
/// keeps to, so anything else is refused here and not left to a library.
///
/// The larger of the two possible `s` is taken. Nodes do not relay it, but a block may have
/// it: BIP-146, which would have forbidden that, never came into force. And anybody on the
/// way, a miner too, can turn `s` into `n - s` without the key, and the id stays. To refuse
/// it would let them end a proof. To take it proves the same, since nobody without the key
/// finds either. The library verifies the smaller one only, so `s` is brought to that first.
fn read_signature(der: &[u8]) -> Option<Signature> {
    let (&[0x30, len], numbers) = der.split_first_chunk()? else {
        return None;
    };
    if usize::from(len) != numbers.len() {
        return None;
    }
    let (r, rest) = read_number(numbers)?;
    let (s, rest) = read_number(rest)?;
    if !rest.is_empty() {
        return None;
    }
    // Refuses 0 and what is not below the order of the curve.
    Some(Signature::from_scalars(r, s).ok()?.normalize_s())
}

/// One number of a signature, and the bytes behind it: positive, and in the shortest form.
fn read_number(bytes: &[u8]) -> Option<([u8; 32], &[u8])> {
    let (&[0x02, len], rest) = bytes.split_first_chunk()? else {
        return None;
    };
    let (number, rest) = rest.split_at_checked(usize::from(len))?;
    let is_high = |byte: Option<&u8>| byte.is_some_and(|b| b & 0x80 != 0);
    if number.is_empty() || is_high(number.first()) {
        return None;
    }
    let digits = match number {
        [0, digits @ ..] if !digits.is_empty() => {
            // The zero stands only before a number that would look negative.
            if !is_high(digits.first()) {
                return None;
            }
            digits
        }
        digits => digits,
    };
    let mut out = [0; 32];
    out[32_usize.checked_sub(digits.len())?..].copy_from_slice(digits);
    Some((out, rest))
}
