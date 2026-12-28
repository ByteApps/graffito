//! Tests of `notebook_tx`, with a published test phrase. Signatures, ids and
//! sizes are held against the bitcoin crate.

use std::collections::HashMap;

use bitcoin::hashes::Hash;
use bitcoin::secp256k1::{Message, Secp256k1};
use bitcoin::sighash::{EcdsaSighashType, SighashCache};
use notes_core::bip32::Xprv;
use notes_core::note_format::build::{
    empty_mailboxes, end, pay_to_notebook, payment, Draft, FeeRate, Payment,
};
use notes_core::note_format::card_record::WrittenCards;
use notes_core::note_format::coins::{
    end_input, note_input, replacement_input, Cards, EndInput, Facts, FirstInput, NoteInput,
    OpenChain,
};
use notes_core::note_format::own_cards::OwnCards;
use notes_core::note_format::parse::ParsedTx;
use notes_core::note_format::read::Note;
use notes_core::note_format::self_note::{open_self_note, SelfNoteKey};
use notes_core::note_format::shape::{classify, passes_on_to, Class};
use notes_core::note_format::BuildError;
use notes_core::tx::TxOut;
use notes_core::Network;

use super::*;
use crate::identity::parse_key_material;
use crate::notebook_account::{AddressBook, RECEIVE};

const PHRASE: &str =
    "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const NET: Network = Network::Regtest;

fn phrase() -> KeyMaterial {
    parse_key_material(PHRASE, NET).unwrap()
}

fn notebook() -> Notebook {
    Notebook::from_key(&phrase(), NET, 0).unwrap()
}

fn rate(sats: u64) -> FeeRate {
    FeeRate::per_vb(sats).unwrap()
}

fn script(chain: usize, index: u32) -> Vec<u8> {
    notebook().address(chain, index).unwrap().spk
}

fn friend(sats: u64) -> TxOut {
    TxOut {
        value: sats,
        script_pubkey: [&[0, 20][..], &[7; 20]].concat(),
    }
}

/// A made-up chain of transactions, and the unspent coins of the notebook in it.
struct World {
    txs: HashMap<[u8; 32], ParsedTx>,
    coins: Vec<Coin>,
}

impl World {
    /// A transaction of somebody else that pays these addresses.
    fn new(paid: &[(usize, u32, u64)]) -> Self {
        let outputs = paid.iter().map(|&(chain, index, sats)| bitcoin::TxOut {
            value: bitcoin::Amount::from_sat(sats),
            script_pubkey: script(chain, index).into(),
        });
        let funding = bitcoin::Transaction {
            version: bitcoin::transaction::Version::ONE,
            lock_time: bitcoin::absolute::LockTime::ZERO,
            input: vec![bitcoin::TxIn::default()],
            output: outputs.collect(),
        };
        let mut world = World {
            txs: HashMap::new(),
            coins: Vec::new(),
        };
        for (vout, &(chain, index, value)) in paid.iter().enumerate() {
            let found = FundingUtxo {
                txid: funding.compute_txid().to_string(),
                vout: vout as u32,
                value,
                address: String::new(),
                chain,
                index,
                confirmed: true,
            };
            world.coins.push(coin(&found).unwrap());
        }
        let tx = ParsedTx::parse(&bitcoin::consensus::serialize(&funding)).unwrap();
        world.txs.insert(tx.txid(), tx);
        world
    }

    /// Asks with what this world knows.
    fn with_facts<T>(&self, ask: impl FnOnce(&Facts<'_>) -> T) -> T {
        let own = |s: &[u8]| (0..2).any(|c| (0..8).any(|i| script(c, i) == s));
        let find = |id: &[u8; 32]| self.txs.get(id);
        ask(&Facts {
            transaction: &find,
            is_own: &own,
            cards_written: &WrittenCards::new(NET),
            checked: &[],
            not_allowed: &[],
        })
    }

    fn first(&self, chain: OpenChain) -> FirstInput {
        let cards = Cards::Next(0);
        match self.with_facts(|facts| note_input(chain, &self.coins, cards, rate(1), facts)) {
            Ok(NoteInput::Use(first)) => first,
            other => panic!("{other:?}"),
        }
    }

    /// Signs, holds the result against the bitcoin crate, and applies it.
    fn send(&mut self, tx: &Unsigned, change_index: u32) -> ParsedTx {
        let signed = sign(&notebook(), &phrase(), tx, change_index).unwrap();
        check_with_bitcoin(&signed, tx);
        let read = ParsedTx::parse(signed.raw_for_test()).unwrap();
        self.coins.retain(|c| !tx.inputs().contains(c));
        if let Some(change) = tx.change() {
            self.coins.push(Coin {
                outpoint: read.outpoint(tx.recipients().len()).unwrap(),
                sats: change.value,
                place: Place {
                    chain: 1,
                    index: change_index,
                },
                confirmed: false,
            });
        }
        self.txs.insert(read.txid(), read.clone());
        read
    }
}

fn check_with_bitcoin(signed: &Signed, asked: &Unsigned) {
    let raw = signed.raw_for_test();
    let tx: bitcoin::Transaction = bitcoin::consensus::deserialize(raw).unwrap();
    assert_eq!(tx.compute_txid().to_string(), signed.txid());
    // Not in the text of an error or a log either.
    let shown = format!("{signed:?}");
    let want = format!(
        "Signed {{ raw_len: {}, txid: {:?} }}",
        raw.len(),
        signed.txid()
    );
    assert_eq!(shown, want);
    let secp = Secp256k1::verification_only();
    let mut cache = SighashCache::new(&tx);
    let mut shorter = 0;
    for (i, coin) in asked.inputs().iter().enumerate() {
        let spk = notebook()
            .address(coin.place.chain as usize, coin.place.index)
            .unwrap()
            .spk;
        let amount = bitcoin::Amount::from_sat(coin.sats);
        let hash = cache
            .p2wpkh_signature_hash(
                i,
                bitcoin::Script::from_bytes(&spk),
                amount,
                EcdsaSighashType::All,
            )
            .unwrap();
        let (signature, key) = (
            &tx.input[i].witness[0],
            bitcoin::PublicKey::from_slice(&tx.input[i].witness[1]).unwrap(),
        );
        assert_eq!(spk[2..], key.wpubkey_hash().unwrap().to_byte_array());
        let signature = bitcoin::ecdsa::Signature::from_slice(signature).unwrap();
        assert_eq!(signature.sighash_type, EcdsaSighashType::All);
        let message = Message::from_digest(hash.to_byte_array());
        secp.verify_ecdsa(&message, &signature.signature, &key.inner)
            .unwrap();
        shorter += 72 - tx.input[i].witness[0].len();
        assert_eq!(tx.input[i].sequence.0, 0xffff_fffd);
    }
    // Size and fee, to the byte and to the sat.
    let weight = tx.weight().to_wu() as usize + shorter;
    assert_eq!(asked.vsize(), weight.div_ceil(4) as u64);
    let coins: u64 = asked.inputs().iter().map(|c| c.sats).sum();
    let paid: u64 = tx.output.iter().map(|o| o.value.to_sat()).sum();
    assert_eq!(coins - paid, asked.fee());
}

/// A notebook from its first coin to its end, each kind once, as a caller does it.
#[test]
fn a_whole_chain_is_written_signed_and_read() {
    let mut world = World::new(&[(0, 1, 60_000), (0, 3, 20_000), (0, 0, 9_000)]);
    let mut book = AddressBook::new(&notebook()).unwrap();
    let mut next = || {
        let r = book.reserve_change().unwrap();
        book.mark_sent(r.id).unwrap();
        book.mark_used(CHANGE, r.index, true).unwrap();
        r.index
    };
    let cards = Cards::Next(0);
    let step = |read: &ParsedTx| match classify(read) {
        Class::Step { note, .. } => note,
        other => panic!("{other:?}"),
    };

    let i = next();
    let seed = notes_core::bip39::mnemonic_to_seed(PHRASE, "");
    let cards_of = OwnCards::from_master(&Xprv::from_seed(&seed).unwrap(), NET, 0).unwrap();
    let card = cards_of.card(0, "Ana", false).unwrap();
    let draft = Draft::card_hash(world.first(OpenChain::None), &card).unwrap();
    let tx = draft
        .build(&world.coins, cards, script(1, i), rate(2), 0)
        .unwrap();
    let read = world.send(&tx, i);
    assert!(matches!(step(&read), Note::CardHash(_)));

    let i = next();
    let first = world.first(OpenChain::At(passes_on_to(&read).unwrap()));
    assert!(first.continues());
    let draft = Draft::public(first, vec![friend(294)], &"Hello ".repeat(40), None).unwrap();
    let tx = draft
        .build(&world.coins, cards, script(1, i), rate(3), 800_000)
        .unwrap();
    let read = world.send(&tx, i);
    assert_eq!(
        step(&read),
        Note::Public {
            text: "Hello ".repeat(40),
            trailer: None
        }
    );
    assert_eq!(read.inputs()[0].spends, first.coin().outpoint);

    let i = next();
    let first = world.first(OpenChain::At(passes_on_to(&read).unwrap()));
    let KeyMaterial::Mnemonic(words) = phrase() else {
        panic!()
    };
    let master = Xprv::from_seed(&words.to_seed("")).unwrap();
    let key = SelfNoteKey::from_master(&master, NET, 0).unwrap();
    let draft = Draft::self_note(first, &key, "Only for me", None).unwrap();
    let tx = draft
        .build(&world.coins, cards, script(1, i), rate(2), 0)
        .unwrap();
    let read = world.send(&tx, i);
    let Note::SelfNote { record, .. } = step(&read) else {
        panic!()
    };
    let text = open_self_note(&key, &read.inputs()[0].spends, &record, None).unwrap();
    assert_eq!(text.as_str(), "Only for me");

    // From the other coin, without data; then more than that coin has.
    let mut newest = passes_on_to(&read).unwrap();
    for (sats, class) in [(5_000, "payment"), (30_000, "record")] {
        let i = next();
        let to = friend(sats);
        let pay = Payment {
            to: &to,
            coins: &world.coins,
            cards,
            chain: OpenChain::At(newest),
            has_card: true,
            keep: &[],
        };
        let tx = world
            .with_facts(|facts| payment(&pay, script(1, i), rate(2), 0, facts))
            .unwrap();
        let read = world.send(&tx, i);
        if class == "payment" {
            assert_eq!(classify(&read), Class::Payment);
        } else {
            assert_eq!(step(&read), Note::Payment);
            newest = passes_on_to(&read).unwrap();
        }
    }

    let i = next();
    let chain = OpenChain::At(newest);
    let moves = world.with_facts(|facts| {
        empty_mailboxes(chain, &world.coins, cards, script(1, i), rate(2), 0, facts)
    });
    let moves = moves.unwrap();
    assert_eq!((moves.then, moves.stays), (0, 0));
    let tx = moves.next.unwrap();
    assert_eq!(classify(&world.send(&tx, i)), Class::Payment);

    let asked = world.with_facts(|facts| end_input(chain, &world.coins, cards, rate(1), facts));
    let Ok(EndInput::Use(last)) = asked else {
        panic!("{asked:?}")
    };
    let end_now = |world: &World| {
        let (friends, rest) = (vec![friend(1_000)], friend(0).script_pubkey);
        world.with_facts(|facts| end(last, &world.coins, friends, rest, rate(2), 0, facts))
    };
    // The newest coin may wait, what was moved from the mailbox may not.
    let waits = end_now(&world);
    assert!(matches!(waits, Err(BuildError::NotInABlock(_))));
    world.coins.iter_mut().for_each(|c| c.confirmed = true);
    let ended = end_now(&world).unwrap();
    assert_eq!(ended.stays, 0);
    assert_eq!(
        classify(&world.send(&ended.transaction, 0)),
        Class::End { note: Note::End }
    );
    assert_eq!(world.coins, []);
}

/// The fee of the first note, raised: its input 0 is asked for again.
#[test]
fn a_first_note_is_signed_again_with_a_higher_fee() {
    let mut world = World::new(&[(0, 1, 60_000)]);
    let coins = world.coins.clone();
    let draft = Draft::public(world.first(OpenChain::None), vec![], "Hi", None).unwrap();
    let cards = Cards::Next(0);
    let old = draft
        .build(&coins, cards, script(1, 0), rate(2), 0)
        .unwrap();
    let read = world.send(&old, 0);
    let first = world
        .with_facts(|facts| replacement_input(&read, &coins, cards, facts))
        .unwrap();
    let again = Draft::to_replace(&read, first, &coins).unwrap();
    let new = again
        .build(&coins, cards, script(1, 0), rate(5), 0)
        .unwrap();
    let signed = sign(&notebook(), &phrase(), &new, 0).unwrap();
    check_with_bitcoin(&signed, &new);
    let new = ParsedTx::parse(signed.raw_for_test()).unwrap();
    assert_eq!(classify(&new), classify(&read));
    assert_eq!(new.inputs()[0].spends, read.inputs()[0].spends);
}

/// What an external signer needs, also from the public key alone.
#[test]
fn the_psbt_names_the_keys_of_the_inputs_and_of_the_change() {
    let world = World::new(&[(0, 5, 60_000), (1, 6, 50_000)]);
    let draft = Draft::public(
        world.first(OpenChain::None),
        vec![friend(70_000)],
        "Hi",
        None,
    )
    .unwrap();
    let tx = draft
        .build(&world.coins, Cards::Next(0), script(1, 7), rate(2), 0)
        .unwrap();
    let made = psbt(&notebook(), &tx, 7).unwrap();
    let origin = |keys: &std::collections::BTreeMap<
        bitcoin::secp256k1::PublicKey,
        bitcoin::bip32::KeySource,
    >| {
        assert_eq!(keys.len(), 1);
        let (key, (master, path)) = keys.iter().next().unwrap();
        let script =
            bitcoin::ScriptBuf::new_p2wpkh(&bitcoin::PublicKey::new(*key).wpubkey_hash().unwrap());
        (script.to_bytes(), format!("{master}/{path}"))
    };
    let want = |chain, index| {
        (
            script(chain, index),
            format!("73c5da0a/84'/1'/0'/{chain}/{index}"),
        )
    };
    assert_eq!(made.inputs.len(), 2);
    assert_eq!(origin(&made.inputs[0].bip32_derivation), want(0, 5));
    assert_eq!(origin(&made.inputs[1].bip32_derivation), want(1, 6));
    assert_eq!(
        made.inputs[1].witness_utxo.as_ref().unwrap().value.to_sat(),
        50_000
    );
    assert!(made.outputs[0].bip32_derivation.is_empty());
    assert_eq!(origin(&made.outputs[1].bip32_derivation), want(1, 7));
    assert!(made.outputs[2].bip32_derivation.is_empty());
    assert_eq!(
        bitcoin::consensus::serialize(&made.unsigned_tx),
        tx.transaction().serialize_legacy()
    );

    let (xpub, master) = crate::spending::account_xpub(&phrase(), NET, 0).unwrap();
    let read_only = Notebook::from_account_xpub(&xpub, Some(master), NET).unwrap();
    assert_eq!(psbt(&read_only, &tx, 7).unwrap(), made);
}

#[test]
fn nothing_is_signed_for_another_change_or_with_another_key() {
    let world = World::new(&[(0, 1, 60_000)]);
    let first = world.first(OpenChain::None);
    let build = |change: Vec<u8>| {
        let draft = Draft::public(first, vec![], "Hi", None).unwrap();
        draft
            .build(&world.coins, Cards::Next(0), change, rate(2), 0)
            .unwrap()
    };
    let good = build(script(CHANGE, 4));
    assert!(sign(&notebook(), &phrase(), &good, 4).is_ok());
    // Another index, an address of the receive chain, somebody else's address.
    let refused = |tx: &Unsigned, index| {
        let error = sign(&notebook(), &phrase(), tx, index)
            .unwrap_err()
            .to_string();
        assert_eq!(error, "funding: the change does not go to the notebook");
    };
    refused(&good, 5);
    refused(&build(script(RECEIVE, 4)), 4);
    refused(&build(friend(0).script_pubkey), 4);
    let moved = pay_to_notebook(world.coins[0], friend(0).script_pubkey, rate(2), 0).unwrap();
    refused(&moved, 0);

    let other =
        parse_key_material("zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong", NET).unwrap();
    let error = sign(&notebook(), &other, &good, 4).unwrap_err().to_string();
    assert_eq!(error, "store: this key does not belong to the notebook");
}

#[test]
fn a_coin_of_a_scan_keeps_its_bytes() {
    let found = FundingUtxo {
        txid: format!("{}ff", "00".repeat(31)),
        vout: 258,
        value: 9,
        address: String::new(),
        chain: 1,
        index: 6,
        confirmed: false,
    };
    let c = coin(&found).unwrap();
    // The first byte of the id in internal order is the last one shown.
    assert_eq!(
        (c.outpoint[0], c.outpoint[31], &c.outpoint[32..]),
        (0xff, 0, &[2, 1, 0, 0][..])
    );
    assert_eq!(
        (c.sats, c.place, c.confirmed),
        (9, Place { chain: 1, index: 6 }, false)
    );
    assert!(coin(&FundingUtxo {
        txid: "zz".into(),
        ..found
    })
    .is_err());
}
