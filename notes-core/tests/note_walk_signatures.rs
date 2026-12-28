//! The check of one signed transaction (`note_format::signed`, 9.2 in
//! docs/NOTE-FORMAT.md) against rust-bitcoin and libsecp256k1. Other wallets write the
//! transactions that a reader checks, so version, lock time, sequence numbers and the
//! other inputs are what they like.

use bitcoin::absolute::LockTime;
use bitcoin::consensus::encode::serialize;
use bitcoin::hashes::{sha256, Hash};
use bitcoin::secp256k1::{ecdsa, Message, PublicKey, Secp256k1, SecretKey};
use bitcoin::sighash::{EcdsaSighashType, SighashCache};
use bitcoin::transaction::Version;
use bitcoin::{
    Amount, CompressedPublicKey, OutPoint, ScriptBuf, Sequence, Transaction, TxIn, TxOut, Witness,
};
use notes_core::note_format::parse::ParsedTx;
use notes_core::note_format::signed::{NotSigned, Signed};

fn hash(label: &str, i: usize) -> [u8; 32] {
    sha256::Hash::hash(format!("{label} {i}").as_bytes()).to_byte_array()
}

fn number(label: &str, i: usize) -> u32 {
    u32::from_le_bytes(hash(label, i)[..4].try_into().unwrap())
}

struct Owner(SecretKey);

impl Owner {
    fn public(&self) -> PublicKey {
        self.0.public_key(&Secp256k1::new())
    }

    fn script(&self) -> ScriptBuf {
        ScriptBuf::new_p2wpkh(&CompressedPublicKey(self.public()).wpubkey_hash())
    }

    /// The witness for input `at`, with the signature hash of rust-bitcoin.
    fn sign(&self, tx: &Transaction, at: usize, sats: u64, kind: EcdsaSighashType) -> Witness {
        let mut cache = SighashCache::new(tx);
        let amount = Amount::from_sat(sats);
        let hash = cache.p2wpkh_signature_hash(at, &self.script(), amount, kind);
        let message = Message::from_digest(hash.unwrap().to_byte_array());
        let signature = Secp256k1::new().sign_ecdsa(&message, &self.0);
        let signature = [&signature.serialize_der()[..], &[kind as u8]].concat();
        Witness::from_slice(&[signature, self.public().serialize().to_vec()])
    }
}

fn input(spends: OutPoint, sequence: u32) -> TxIn {
    TxIn {
        previous_output: spends,
        sequence: Sequence(sequence),
        ..TxIn::default()
    }
}

fn output(sats: u64, script_pubkey: ScriptBuf) -> TxOut {
    TxOut {
        value: Amount::from_sat(sats),
        script_pubkey,
    }
}

fn check(tx: &Transaction, at: usize, before: &Transaction) -> Result<usize, NotSigned> {
    let txid = tx.compute_txid().to_byte_array();
    let before = ParsedTx::parse(&serialize(before)).unwrap();
    Signed::check(&txid, &serialize(tx), at, &before).map(|signed| signed.input())
}

#[test]
fn what_other_wallets_sign_is_read_as_they_sign_it() {
    let sequences = [0xffff_ffff, 0xffff_fffe, 0xffff_fffd, 0, 144];
    for i in 0..60 {
        let owner = Owner(SecretKey::from_slice(&hash("key", i)).unwrap());
        let inputs = 1 + i % 4;
        let sats = u64::from(number("sats", i));
        // Each input spends the second output of its own transaction.
        let befores: Vec<Transaction> = (0..inputs)
            .map(|n| Transaction {
                version: Version::TWO,
                lock_time: LockTime::ZERO,
                input: vec![input(OutPoint::null(), n as u32)],
                output: vec![
                    output(5, ScriptBuf::new()),
                    output(sats + n as u64, owner.script()),
                ],
            })
            .collect();
        let spend = |(n, tx): (usize, &Transaction)| {
            input(OutPoint::new(tx.compute_txid(), 1), sequences[(i + n) % 5])
        };
        // Up to 300 outputs, so that the number of them takes three bytes too.
        let outputs = if i % 7 == 0 { 300 } else { 1 + i % 3 };
        let script = ScriptBuf::from(vec![0x6a; [22, 0, 300][i % 3]]);
        let mut tx = Transaction {
            version: Version([2, 1, 3, -1][i % 4]),
            lock_time: LockTime::from_consensus(if i % 3 == 0 { 0 } else { number("time", i) }),
            input: befores.iter().enumerate().map(spend).collect(),
            output: vec![output(sats, script); outputs],
        };
        for n in 0..inputs {
            tx.input[n].witness = owner.sign(&tx, n, sats + n as u64, EcdsaSighashType::All);
        }
        for (n, before) in befores.iter().enumerate() {
            assert_eq!(check(&tx, n, before), Ok(n), "{i}");
            let mut changed = tx.clone();
            changed.lock_time = LockTime::from_consensus(number("other time", i));
            assert_eq!(check(&changed, n, before), Err(NotSigned::Signature));
            let mut changed = tx.clone();
            changed.version = Version(7);
            assert_eq!(check(&changed, n, before), Err(NotSigned::Signature));
            let mut changed = tx.clone();
            changed.input[inputs - 1].sequence = Sequence(7);
            assert_eq!(check(&changed, n, before), Err(NotSigned::Signature));
            let mut changed = tx.clone();
            changed.output[0].value += Amount::from_sat(1);
            assert_eq!(check(&changed, n, before), Err(NotSigned::Signature));
        }
        // Valid signatures of other types, relabelled as SIGHASH_ALL too.
        for kind in [
            EcdsaSighashType::None,
            EcdsaSighashType::Single,
            EcdsaSighashType::AllPlusAnyoneCanPay,
        ] {
            let witness = owner.sign(&tx, 0, sats, kind);
            let mut other = tx.clone();
            other.input[0].witness = witness.clone();
            assert_eq!(check(&other, 0, &befores[0]), Err(NotSigned::SighashType));
            let mut signature = witness[0].to_vec();
            *signature.last_mut().unwrap() = 1;
            other.input[0].witness = Witness::from_slice(&[&signature[..], &witness[1]]);
            assert_eq!(check(&other, 0, &befores[0]), Err(NotSigned::Signature));
        }
    }
}

/// For every byte of a signature, and with all numbers made longer or shorter, the
/// encodings we take are those that libsecp256k1 takes and writes the same again.
#[test]
fn the_encodings_are_those_of_libsecp256k1() {
    let owner = Owner(SecretKey::from_slice(&hash("key", 0)).unwrap());
    let before = Transaction {
        version: Version::TWO,
        lock_time: LockTime::ZERO,
        input: vec![input(OutPoint::null(), 0)],
        output: vec![output(9_000, owner.script())],
    };
    let secp = Secp256k1::new();
    let (mut taken, mut refused) = (0, 0);
    for i in 0..6 {
        let mut tx = Transaction {
            input: vec![input(OutPoint::new(before.compute_txid(), 0), i)],
            ..before.clone()
        };
        let mut hashes = SighashCache::new(&tx);
        let amount = Amount::from_sat(9_000);
        let all = EcdsaSighashType::All;
        let digest = hashes.p2wpkh_signature_hash(0, &owner.script(), amount, all);
        let message = Message::from_digest(digest.unwrap().to_byte_array());
        let good = owner.sign(&tx, 0, 9_000, all)[0].to_vec();
        let good = &good[..good.len() - 1];

        let mut tries = vec![good.to_vec()];
        for at in 0..good.len() {
            for value in [0, 1, 2, 0x1f, 0x20, 0x21, 0x22, 0x7f, 0x80, 0x81, 0xff] {
                let mut bent = good.to_vec();
                bent[at] = value;
                tries.push(bent);
            }
            tries.push(good[..at].to_vec());
            // A zero more or a byte less, with the lengths set right.
            let r_len = usize::from(good[3]);
            for (len_at, end) in [(3, 4 + r_len), (5 + r_len, good.len())] {
                if at > len_at && at < end {
                    let mut longer = good.to_vec();
                    longer.insert(at, 0);
                    longer[len_at] += 1;
                    longer[1] += 1;
                    tries.push(longer);
                    let mut shorter = good.to_vec();
                    shorter.remove(at);
                    shorter[len_at] -= 1;
                    shorter[1] -= 1;
                    tries.push(shorter);
                }
            }
        }
        for der in tries {
            let theirs = ecdsa::Signature::from_der(&der).ok();
            let theirs = theirs.filter(|sig| sig.serialize_der()[..] == der[..]);
            let theirs = theirs.is_some_and(|mut sig| {
                sig.normalize_s();
                secp.verify_ecdsa(&message, &sig, &owner.public()).is_ok()
            });
            let signature = [&der[..], &[1]].concat();
            let key = owner.public().serialize();
            tx.input[0].witness = Witness::from_slice(&[&signature[..], &key]);
            let ours = check(&tx, 0, &before).is_ok();
            assert_eq!(ours, theirs, "{}", hex::encode(&der));
            *if ours { &mut taken } else { &mut refused } += 1;
        }
    }
    assert!(taken >= 6 && refused > 3_000, "{taken} {refused}");
}
