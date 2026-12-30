//! Tests of `notebook_send`, in the made-up world of `notebook_state_tests.rs`. Signatures, sizes
//! and fees are held against the bitcoin crate, and every kind is opened by those it is for.

use std::collections::BTreeSet;

use bitcoin::hashes::Hash;
use bitcoin::secp256k1::{Message, Secp256k1};
use bitcoin::sighash::{EcdsaSighashType, SighashCache};
use notes_core::note_format::contact_note::{open_received_note, SealedNote};
use notes_core::note_format::output::read_output;
use notes_core::note_format::pair_note::RENEW_AFTER;
use notes_core::note_format::WriteError;

use super::*;
use crate::notebook_confirm::{LockTime, What};
use crate::notebook_scan::search_notebook;
use crate::notebook_state::tests::{
    card, goes_on_at, rate, script, stranger, who, App, Server, Where, World, ANA, BO, CY, NET, PASSWORD, TIP,
};
use crate::notebook_state::{By, Contact, HeldCard, Sender};
use crate::notebook_store::Answer;

pub(crate) const SECRET: &str = "the garden key is under the blue pot";

const NAME: &str = "Ana of the harbour";

pub(crate) fn keys(n: usize) -> &'static NotebookKeys {
    &who(n).keys
}

/// One refresh, and what is asked with it.
pub(crate) struct Now {
    pub(crate) scan: NotebookScan,
    pub(crate) server: Server,
    pub(crate) state: NotebookState,
}

impl Now {
    pub(crate) fn of(world: &World, app: &mut App) -> Self {
        let (scan, server) = (world.scan(app.n), world.server());
        let state = app.asks(&scan, &server);
        server.asked.borrow_mut().clear();
        Now { scan, server, state }
    }

    pub(crate) fn with<R>(&self, app: &mut App, ask: impl FnOnce(&Writer<'_, &Server>, &mut Book) -> R) -> R {
        let n = app.n;
        let net = ChainClient::new(&self.server, NET);
        let writer = Writer {
            net: &net,
            material: &who(n).material,
            keys: keys(n),
            session: &app.session,
            state: &self.state,
            scan: &self.scan,
            own: &|script| who(n).places.get(script).map(|at| (keys(n).notebook(), *at)),
            contact: &|_| None,
        };
        ask(&writer, &mut app.book)
    }

    pub(crate) fn write(&self, app: &mut App, note: &NewNote<'_>) -> Result<Prepared, Refusal> {
        self.with(app, |writer, book| write(writer, book, note, rate(2)))
    }

    pub(crate) fn speed_up(&self, app: &mut App, note: &Txid, per_kvb: u64) -> Result<Prepared, Refusal> {
        let fee_rate = FeeRate::per_kvb(per_kvb).unwrap();
        self.with(app, |writer, book| speed_up(writer, book, note, fee_rate))
    }
}

pub(crate) fn write_now(world: &World, app: &mut App, note: &NewNote<'_>) -> Result<Prepared, Refusal> {
    Now::of(world, app).write(app, note)
}

/// The person confirms, and the network has it.
pub(crate) fn sends(world: &mut World, app: &mut App, note: Prepared, at: Where) -> Txid {
    sends_beside(world, app, note, at, &[])
}

/// The person said yes to this one although `lost` may still arrive.
pub(crate) fn sends_beside(world: &mut World, app: &mut App, note: Prepared, at: Where, lost: &[Txid]) -> Txid {
    let id = crate::chain::places::txid_from_hex(note.facts().txid()).unwrap();
    let agreed = Agreed { lost, high_fee: None };
    let bytes = note.send_agreed(&mut app.book, keys(app.n), &agreed).unwrap().into_bytes();
    // The next start of the app knows of it already.
    assert_eq!(app.open_again().journal().last().unwrap().txid(), id);
    check_with_bitcoin(world, &bytes);
    assert_eq!(world.put(bytes, at), id);
    let answer = at.map_or(Answer::Waiting, |at| Answer::InBlock { confirmations: TIP - at.0 + 1 });
    app.book.answer(keys(app.n), &[(id, answer)]).unwrap();
    id
}

pub(crate) fn sent(world: &mut World, app: &mut App, note: &NewNote<'_>, at: Where) -> Txid {
    let note = write_now(world, app, note).unwrap();
    sends(world, app, note, at)
}

fn output_of(world: &World, coin: &bitcoin::OutPoint) -> (Vec<u8>, u64) {
    let output = &world.tx(&coin.txid.to_byte_array()).outputs()[coin.vout as usize];
    (output.script_pubkey.clone(), output.value)
}

/// Checks each signature as a node does. Gives the fee and the size.
pub(crate) fn check_with_bitcoin(world: &World, raw: &[u8]) -> (u64, u64) {
    let tx: bitcoin::Transaction = bitcoin::consensus::deserialize(raw).unwrap();
    let secp = Secp256k1::verification_only();
    let mut cache = SighashCache::new(&tx);
    let mut coins = 0;
    for (i, input) in tx.input.iter().enumerate() {
        let (spk, sats) = output_of(world, &input.previous_output);
        let (spk, amount) = (bitcoin::ScriptBuf::from(spk), bitcoin::Amount::from_sat(sats));
        let hash = cache.p2wpkh_signature_hash(i, &spk, amount, EcdsaSighashType::All).unwrap();
        let signature = bitcoin::ecdsa::Signature::from_slice(&input.witness[0]).unwrap();
        assert_eq!(signature.sighash_type, EcdsaSighashType::All);
        let key = bitcoin::PublicKey::from_slice(&input.witness[1]).unwrap();
        assert_eq!(spk.as_bytes()[2..], key.wpubkey_hash().unwrap().to_byte_array());
        secp.verify_ecdsa(&Message::from_digest(hash.to_byte_array()), &signature.signature, &key.inner).unwrap();
        assert_eq!(input.sequence.0, 0xffff_fffd);
        coins += sats;
    }
    assert_eq!(tx.lock_time.to_consensus_u32(), TIP);
    let paid: u64 = tx.output.iter().map(|output| output.value.to_sat()).sum();
    (coins - paid, tx.vsize() as u64)
}

fn knows(app: App, card: &notes_core::note_format::contact::PlacedCard) -> App {
    let mut app = app;
    app.contacts.push(Contact { number: 7, cards: vec![HeldCard { card: card.clone(), by_hand: true }], trust: Default::default() });
    app
}

pub(crate) fn public(text: &str) -> NewNote<'_> {
    NewNote::Public { text, to: &[] }
}

pub(crate) fn myself(text: &str) -> NewNote<'_> {
    NewNote::Myself { text, password: None }
}

pub(crate) fn to(card: &Card) -> To<'_> {
    To { card: Some(card), sats: 600 }
}

pub(crate) fn private<'a>(text: &'a str, to: &'a [To<'a>]) -> NewNote<'a> {
    NewNote::Private { text, to, password: None, introduce: false }
}

/// The book as it was before: nothing in the journal, no address taken.
pub(crate) fn untouched(app: &App) {
    assert!(app.book.journal().is_empty());
    assert_eq!(app.book.addresses().pending_change().count(), 0);
}

/// A notebook of Ana with a recorded card.
pub(crate) fn with_card(whole: bool) -> (World, App, Txid) {
    let mut world = World::new();
    let id = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), whole);
    (world, App::new(ANA), id)
}

fn data_of(world: &World, id: &Txid) -> Vec<Vec<u8>> {
    let is_data = |script: &[u8]| read_output(script) != notes_core::note_format::output::DataOutput::Other;
    let outputs = world.tx(id).outputs().iter();
    outputs.filter(|o| is_data(&o.script_pubkey)).map(|o| o.script_pubkey.clone()).collect()
}

fn note_of(world: &World, id: &Txid) -> Note {
    match classify(world.tx(id)) {
        Class::Step { note, .. } => note,
        _ => panic!("no step"),
    }
}

// --- the kinds ---

/// Every kind, one after the other in one chain. Whom it is for reads it, and says who sent it.
#[test]
fn every_kind_is_written_and_read_by_whom_it_is_for() {
    let (mut world, mut app, ana_card) = with_card(true);
    let (bo, cy) = (card(BO, 0, true), card(CY, 0, true));
    let (to_bo, to_both) = ([to(bo.card())], [to(bo.card()), to(cy.card())]);
    let locked = |text, to| NewNote::Private { text, to, password: PASSWORD, introduce: false };
    let paid = [Paid { script: bo.card().mailbox_script(), sats: 700 }];
    let notes = [
        ("for all", NewNote::Public { text: "for all", to: &paid }),
        ("mine", myself("mine")),
        ("mine, locked", NewNote::Myself { text: "mine, locked", password: PASSWORD }),
        ("before the key, locked", locked("before the key, locked", &to_bo)),
        ("the first", private("the first", &to_bo)),
        ("the second", private("the second", &to_bo)),
        ("the third, locked", locked("the third, locked", &to_bo)),
        ("for both", private("for both", &to_both)),
    ];
    let mut sent_notes = Vec::new();
    for (i, (text, note)) in notes.iter().enumerate() {
        let newest = world.newest(ANA);
        let prepared = write_now(&world, &mut app, note).unwrap();
        let facts = prepared.facts();
        assert!(facts.may_be_sent() && facts.warnings().is_empty());
        assert_eq!((prepared.starts_chain(), prepared.replaces()), (None, None));
        let recipients = match note {
            NewNote::Public { to, .. } => to.len(),
            NewNote::Private { to, .. } => to.len(),
            NewNote::Myself { .. } => 0,
        };
        let is_right = match (facts.what(), note) {
            (What::Public { text: read, behind: None }, NewNote::Public { .. }) => read.as_str() == *text,
            (What::ToContacts { recipients: n, password: read, with_earlier_key }, NewNote::Private { password, .. }) => {
                assert_eq!(*with_earlier_key, ["the second", "the third, locked"].contains(text), "{i}");
                (*n, *read) == (recipients, password.is_some())
            }
            (What::Myself { password: read }, NewNote::Myself { password, .. }) => *read == password.is_some(),
            _ => false,
        };
        assert!(is_right, "{i}");
        let (fee, vsize) = (facts.fee().unwrap(), facts.vsize());
        assert!(fee >= 2 * vsize && fee <= 2 * (vsize + 1), "{i}: {fee} for {vsize}");
        let id = sends(&mut world, &mut app, prepared, Some((201 + i as u32, 1)));
        assert_eq!(world.tx(&id).inputs()[0].spends, newest);
        world.sides[ANA].chain = OpenChain::At(notes_core::note_format::shape::passes_on_to(world.tx(&id)).unwrap());
        sent_notes.push((id, *text));
    }
    // No address was used twice, and no reservation is left.
    let change = |(id, _): &(Txid, &str)| {
        let coin = notes_core::note_format::shape::passes_on_to(world.tx(id)).unwrap();
        world.tx(id).output_at(&coin).unwrap().script_pubkey.clone()
    };
    let changes: BTreeSet<_> = sent_notes.iter().map(change).collect();
    assert_eq!((app.book.addresses().pending_change().count(), changes.len()), (0, notes.len()));

    let ana = world.placed(ANA, 0, &ana_card);
    let mut readers = [App::new(ANA), knows(App::new(BO), &ana), knows(App::new(CY), &ana)];
    for reader in &mut readers {
        let (scan, _) = (world.scan(reader.n), reader.sees(&world));
        for (id, text) in &sent_notes {
            if text.ends_with("locked") && (reader.n == ANA || (reader.n == BO && !text.starts_with("mine"))) {
                reader.session.open_with_password(&scan, keys(reader.n), id, PASSWORD.unwrap().0).unwrap();
            }
        }
        let state = reader.sees(&world);
        for (id, text) in &sent_notes {
            let is_for = match reader.n {
                ANA => *text != "for all",
                BO => !text.starts_with("mine") && *text != "for all",
                _ => *text == "for both",
            };
            assert_eq!(reader.session.text(id), is_for.then_some(*text));
            let row = state.notes.iter().find(|row| row.txid == *id);
            if is_for && reader.n != ANA {
                assert_eq!(row.unwrap().sender, Sender::Contact { contact: 7, by: By::Tag }, "{text}");
            }
        }
        if reader.n == ANA {
            assert_eq!(goes_on_at(&state), world.newest(ANA));
        }
    }
}

/// The own card comes with the note, as its transaction or whole, for who does not know it. A
/// pair key has no room for it, so there is a new first note.
#[test]
fn a_note_brings_the_own_card_when_it_is_asked_to() {
    for whole in [true, false] {
        let (mut world, mut app, carrier) = with_card(whole);
        let bo = card(BO, 0, true);
        let to_bo = [to(bo.card())];
        sent(&mut world, &mut app, &private("hello", &to_bo), Some((201, 1)));
        for introduce in [true, false] {
            let note = NewNote::Private { text: SECRET, to: &to_bo, password: None, introduce };
            let note = write_now(&world, &mut app, &note).unwrap();
            let What::ToContacts { with_earlier_key, .. } = note.facts().what() else { panic!() };
            assert_eq!(*with_earlier_key, !introduce);
            if introduce {
                let id = sends(&mut world, &mut app, note, Some((202, 1)));
                let sealed = SealedNote::of(world.tx(&id)).unwrap();
                let mine = |s: &[u8]| who(BO).places.contains_key(s);
                let opened = open_received_note(&sealed, keys(BO).cards(), 0, &mine, None).unwrap();
                let content = opened.content();
                let placed = world.placed(ANA, 0, &carrier);
                assert_eq!(content.card_transaction(), whole.then_some(&carrier));
                assert!(content.whole_card() == (!whole).then_some(&placed));
            }
        }
    }
}

// --- the refusals ---

/// The first question of all. Nothing is reserved, and the server is not even asked.
#[test]
fn without_an_answer_nothing_is_written() {
    let (mut world, mut app, _) = with_card(true);
    let old = sent(&mut world, &mut app, &public("one"), None);
    let mut now = Now::of(&world, &mut app);
    let bo = card(BO, 0, true);
    let to_bo = [to(bo.card())];
    let all = [
        NoAnswer::NotInScan,
        NoAnswer::TwoSpends,
        NoAnswer::NotSigned,
        NoAnswer::PlaceNotKnown,
        NoAnswer::ScanIncomplete,
    ];
    for why in all {
        now.state.goes_on = GoesOn::NoAnswer(why);
        for note in [public("two"), myself("two"), private("two", &to_bo)] {
            assert_eq!(now.write(&mut app, &note).unwrap_err(), Refusal::NoAnswer(why));
        }
        assert_eq!(now.speed_up(&mut app, &old, 9_000).unwrap_err(), Refusal::NoAnswer(why));
    }
    assert!(now.server.asked.borrow().is_empty());
    assert_eq!((app.book.journal().len(), app.book.addresses().pending_change().count()), (1, 0));
}

/// The owner turned the sender proof on, and the present card does not promise it: a note without
/// the proof would go out, and nobody would say so.
#[test]
fn no_private_note_without_the_proof_that_is_on() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let mut app = App::new(ANA);
    let bo = card(BO, 0, true);
    let to_bo = [to(bo.card())];
    for (on, introduce, password) in [(true, false, None), (true, true, PASSWORD), (false, false, None)] {
        app.book.set_proof(keys(ANA), on).unwrap();
        let note = NewNote::Private { text: SECRET, to: &to_bo, password, introduce };
        let written = write_now(&world, &mut app, &note);
        assert_eq!(written.err(), on.then_some(Refusal::RecordCardFirst), "{on} {introduce}");
    }
    app.book.set_proof(keys(ANA), true).unwrap();
    assert!(write_now(&world, &mut app, &myself("mine")).is_ok());
}

/// A contact without a card, and an own card that is not known, or not on this chain.
#[test]
fn a_private_note_without_a_known_card_is_refused() {
    let (bo, cy) = (card(BO, 0, true), card(CY, 0, true));
    let (mut world, mut app, _) = with_card(true);
    let one_missing = [to(bo.card()), To { card: None, sats: 600 }];
    let now = Now::of(&world, &mut app);
    for password in [None, PASSWORD] {
        for introduce in [false, true] {
            let note = NewNote::Private { text: SECRET, to: &one_missing, password, introduce };
            assert_eq!(now.write(&mut app, &note).unwrap_err(), Refusal::NoContactCard(1));
        }
    }
    let to_both = [to(bo.card()), to(cy.card())];
    let note = private(SECRET, &to_both);

    // The chain broke. The card is recorded again before a private note, also after a public one.
    let mut broken = world.clone();
    let newest = broken.newest(ANA);
    broken.moves(ANA, Some((201, 1)), &newest);
    let mut other = App::new(ANA);
    assert_eq!(write_now(&broken, &mut other, &note).unwrap_err(), Refusal::RecordCardFirst);
    let first = write_now(&broken, &mut other, &public("a new chain")).unwrap();
    assert_eq!(first.starts_chain(), Some(WhyNew::Broken));
    sends(&mut broken, &mut other, first, Some((202, 1)));
    assert_eq!(write_now(&broken, &mut other, &note).unwrap_err(), Refusal::RecordCardFirst);

    // Nobody knows the name of the newest card. What names no card can be written.
    let hash = world.records(ANA, Some((201, 1)), &who(ANA).own.card(1, "Forgotten", true).unwrap(), false);
    let now = Now::of(&world, &mut app);
    let not_known = Refusal::OwnCard(CardsNotKnown::CannotName);
    assert_eq!(now.write(&mut app, &note).unwrap_err(), not_known);
    // Also when only the book says so.
    let mut state = now.state.clone();
    state.cards = CardList::Known;
    let hidden = Now { state, scan: now.scan.clone(), server: now.server.clone() };
    assert_eq!(hidden.write(&mut app, &note).unwrap_err(), not_known);
    for note in [public("for all"), myself("mine")] {
        let note = now.write(&mut app, &note).unwrap();
        assert_eq!(split_outpoint(&note.facts().inputs()[0].outpoint).0, hash);
        note.discard(&mut app.book, keys(ANA)).unwrap();
    }
    // Or only the state.
    let (world, mut app, _) = with_card(true);
    let mut now = Now::of(&world, &mut app);
    now.state.cards = CardList::NotKnown(CardsNotKnown::LacksOne);
    assert_eq!(now.write(&mut app, &note).unwrap_err(), Refusal::OwnCard(CardsNotKnown::LacksOne));
    untouched(&app);
}

/// A notebook that never made a card names none, and says so (8.5).
#[test]
fn without_any_own_card_a_private_note_names_none() {
    let (mut world, mut app) = (World::new(), App::new(ANA));
    let bo = card(BO, 0, true);
    let to_bo = [to(bo.card())];
    let note = NewNote::Private { text: SECRET, to: &to_bo, password: None, introduce: true };
    let note = write_now(&world, &mut app, &note).unwrap();
    assert_eq!(note.starts_chain(), Some(WhyNew::First));
    let id = sends(&mut world, &mut app, note, Some((201, 1)));
    let sealed = SealedNote::of(world.tx(&id)).unwrap();
    let mine = |s: &[u8]| who(BO).places.contains_key(s);
    let opened = open_received_note(&sealed, keys(BO).cards(), 0, &mine, None).unwrap();
    assert_eq!((opened.content().text(), opened.content().claimed_card()), (SECRET, None));
}

#[test]
fn what_cannot_be_written_is_refused_and_reserves_nothing() {
    let (world, mut app, _) = with_card(true);
    let bo = card(BO, 0, true);
    let now = Now::of(&world, &mut app);
    let wrong = |e| Refusal::Build(e);
    let seal = |e| wrong(BuildError::Seal(e));
    let paid = |sats| [Paid { script: stranger(), sats }];
    let twice = [to(bo.card()), to(bo.card())];
    let small = [to(bo.card()), To { card: Some(bo.card()), sats: 293 }];
    let empty = Some(("", PwCost::Standard));
    let (dust, all, most) = (paid(293), paid(99_999_999), paid(u64::MAX));
    let two_much = [most[0].clone(), most[0].clone()];
    let nothing_there = [Paid { script: Vec::new(), sats: 5_000 }];
    let cases = [
        (public(""), wrong(BuildError::Text(WriteError::Empty))),
        (public("a\u{0}b"), wrong(BuildError::Text(WriteError::ControlCharacter))),
        (myself(""), seal(SealError::Text(WriteError::Empty))),
        (NewNote::Myself { text: SECRET, password: empty }, seal(SealError::EmptyPassword)),
        (private(SECRET, &[]), seal(SealError::Recipients)),
        (private(SECRET, &twice), seal(SealError::Recipients)),
        (private(SECRET, &small), Refusal::TooLittle { recipient: 1, least: 294 }),
        (NewNote::Public { text: "x", to: &dust }, Refusal::TooLittle { recipient: 0, least: 294 }),
        (NewNote::Public { text: "x", to: &all }, wrong(BuildError::NotEnoughMoney)),
        (NewNote::Public { text: "x", to: &most }, wrong(BuildError::NotEnoughMoney)),
        (NewNote::Public { text: "x", to: &two_much }, wrong(BuildError::Amounts)),
        (NewNote::Public { text: "x", to: &nothing_there }, wrong(BuildError::Recipient)),
    ];
    for (i, (note, why)) in cases.iter().enumerate() {
        assert_eq!(now.write(&mut app, note).unwrap_err(), *why, "{i}");
        untouched(&app);
    }
    // The address book cannot be written: nothing is made.
    let failed = app.without_disk(|app| now.write(app, &public("x")));
    assert!(matches!(failed, Err(Refusal::Store(StoreError::Disk(_)))));
    untouched(&app);
}

/// The coins of a notebook that has written nothing yet.
#[test]
fn a_notebook_without_a_coin_for_the_note_says_why() {
    let pays = |place: Option<(usize, u32)>, sats: u64, at: Where| {
        let mut world = World::new();
        world.txs.clear();
        if let Some((chain, index)) = place {
            world.funding(9, vec![TxOut { value: sats, script_pubkey: script(ANA, chain, index) }], at);
        }
        write_now(&world, &mut App::new(ANA), &public("x")).unwrap_err()
    };
    let there = Some((150, 1));
    assert_eq!(pays(None, 0, None), Refusal::NoCoin);
    assert_eq!(pays(Some((RECEIVE, 0)), 50_000, there), Refusal::EmptyMailboxFirst);
    assert_eq!(pays(Some((RECEIVE, 0)), 50_000, None), Refusal::AddMoneyFirst);
    assert_eq!(pays(Some((RECEIVE, 0)), 100, there), Refusal::AddMoneyFirst);
    assert_eq!(pays(Some((RECEIVE, 1)), 300, there), Refusal::Build(BuildError::NotEnoughMoney));

    let (world, id) = change_of_a_stranger();
    let why = write_now(&world, &mut App::new(ANA), &public("x")).unwrap_err();
    assert!(matches!(why, Refusal::PayToNotebookFirst(coin) if split_outpoint(&coin.outpoint).0 == id));
}

/// The change of Bo's note lies on an address of Ana: it starts nothing.
fn change_of_a_stranger() -> (World, Txid) {
    change_of_a_stranger_at(1)
}

/// It is on this receive address, and the only coin of Ana.
pub(crate) fn change_of_a_stranger_at(index: u32) -> (World, Txid) {
    let mut world = World::new();
    world.txs.retain(|t| t.tx.outputs()[0].script_pubkey != script(ANA, RECEIVE, 1));
    let coins = world.sides[BO].coins.clone();
    let first = world.first(BO);
    let draft = Draft::public(first, Vec::new(), "not Ana's", None).unwrap();
    let built = draft.build(&coins, Cards::Next(0), script(BO, CHANGE, 0), rate(2), 0).unwrap();
    let signed = sign(keys(BO).notebook(), &who(BO).material, &built, 0).unwrap();
    let id = world.put(signed.raw_for_test().to_vec(), None);
    let id = world.made_wrong(BO, &id, |tx| tx.output[0].script_pubkey = script(ANA, RECEIVE, index).into());
    world.is_at(&id, Some((150, 1)));
    (world, id)
}

/// What stands behind the 200th step counts for the coin that was asked for, in both ways.
#[test]
fn the_end_of_a_long_walk_is_the_answer() {
    let (good_world, _, good) = with_card(true);
    let (bad_world, bad) = change_of_a_stranger();
    let coin = notes_core::note_format::parse::outpoint(&[7; 32], 0);
    for (world, behind, is_good) in [(bad_world, bad, false), (good_world, good, true)] {
        let mut app = App::new(ANA);
        let now = Now::of(&world, &mut app);
        let next = notes_core::note_format::shape::passes_on_to(world.tx(&behind)).unwrap();
        let asked = now.with(&mut app, |writer, book| {
            Known::new(writer, book).ask(|facts| {
                match (facts.checked.contains(&[7; 32]), facts.not_allowed.contains(&[7; 32])) {
                    (false, false) => Err(BuildError::AskNext { coin, next }),
                    (checked, not_allowed) => Ok((checked, not_allowed)),
                }
            })
        });
        assert_eq!(asked, Ok((is_good, !is_good)));
    }
}

/// A server that always has one transaction more behind the last one. A scan of an honest one has
/// all of them.
#[test]
fn a_walk_that_a_server_feeds_has_an_end() {
    let most = STEPS_BACK + 1;
    let walk = |steps: usize| {
        let mut world = World::new();
        world.sides[ANA].coins.truncate(1);
        for i in 0..steps as u32 {
            world.public(ANA, Some((200 + i, 1)), &[], "x");
        }
        let coin = world.newest(ANA);
        let mut app = App::new(ANA);
        let mut now = Now::of(&world, &mut app);
        now.scan.transactions.retain(|id, _| *id == split_outpoint(&coin).0);
        let asked = now.with(&mut app, |writer, book| {
            Known::new(writer, book).ask(|facts| match as_input_0(&coin, facts, STEPS_BACK)? {
                AsInput0::AskNext(next) if facts.checked.is_empty() => Err(BuildError::AskNext { coin, next }),
                found => Ok(found),
            })
        });
        let fetched = now.server.asked.borrow().len();
        (asked, fetched)
    };
    // The payment before the first step is fetched as well.
    assert_eq!(walk(most), (Ok(AsInput0::Continues), most));
    assert_eq!(walk(most + 1), (Err(Refusal::TooFarBack), most));
}

/// The scan bounds what the server says of the end of the chain.
#[test]
fn a_tip_that_does_not_fit_the_scan_is_not_known() {
    let bo = card(BO, 0, true);
    let to_bo = [to(bo.card())];
    let (mut world, mut app, _) = with_card(true);
    sent(&mut world, &mut app, &private("the first", &to_bo), Some((201, 1)));
    let mut now = Now::of(&world, &mut app);
    let mut says = |app: &mut App, tip: Option<u32>| {
        now.server.tip = tip;
        let note = now.write(app, &private("the second", &to_bo)).unwrap();
        let What::ToContacts { with_earlier_key, .. } = *note.facts().what() else { panic!() };
        let lock_time = note.facts().lock_time();
        note.discard(&mut app.book, keys(ANA)).unwrap();
        (lock_time, with_earlier_key)
    };
    let last = 201 + RENEW_AFTER - 1;
    for (tip, height, with_earlier_key) in [
        (Some(TIP), Some(TIP), true),
        (Some(last), Some(last), true),
        // A block that the scan has is there.
        (Some(150), Some(201), true),
        (Some(0), Some(201), true),
        (Some(last + 1), None, false),
        (Some(499_999_999), None, false),
        (Some(500_000_000), None, false),
        (Some(u32::MAX), None, false),
        (None, None, false),
    ] {
        let lock_time = height.map_or(LockTime::None, LockTime::Height);
        assert_eq!(says(&mut app, tip), (lock_time, with_earlier_key), "{tip:?}");
    }

    // A tip that is too low does not make an old key young.
    let pays = vec![TxOut { value: 9_000, script_pubkey: script(ANA, RECEIVE, 11) }];
    world.funding(30, pays, Some((201 + RENEW_AFTER, 1)));
    let mut now = Now::of(&world, &mut app);
    now.server.tip = Some(300);
    let note = now.write(&mut app, &private("the third", &to_bo)).unwrap();
    assert!(matches!(note.facts().what(), What::ToContacts { with_earlier_key: false, .. }));
    assert_eq!(note.facts().lock_time(), LockTime::Height(201 + RENEW_AFTER));

    // Nothing is in a block, so nothing bounds it.
    let mut world = World::new();
    world.txs.clear();
    paid_by_a_stranger(&mut world, None);
    let note = write_now(&world, &mut App::new(ANA), &public("one")).unwrap();
    assert_eq!(note.facts().lock_time(), LockTime::None);
}

/// Which mailboxes are of a card that is not made yet.
#[test]
fn the_next_card_is_the_one_after_all_that_were_made() {
    assert_eq!(next_card(&App::new(ANA).book), Cards::Next(0));
    for (number, next) in [(0, Cards::Next(1)), (9, Cards::Next(10)), (255, Cards::AllMade)] {
        let mut world = World::new();
        let id = world.records(ANA, Some((TIP - 1, 1)), &card(ANA, number, true), true);
        let mut app = App::new(ANA);
        app.sees(&world);
        assert_eq!(next_card(&app.book), next);
        // It was not final and is gone. Its record can still arrive.
        let empty = world.without(&id);
        let searched = search_notebook(&empty, keys(ANA).notebook()).unwrap().0;
        app.asks(&searched, &empty.server());
        assert_eq!((app.book.cards().cards().count(), app.book.gone_cards().count()), (0, 1));
        assert_eq!(next_card(&app.book), next);
    }
}

#[test]
fn what_is_not_of_one_notebook_is_not_written_with() {
    let (world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let bos_scan = world.scan(BO);
    let (bos, mut bo_app) = (Session::new(keys(BO)), App::new(BO));
    let other = Refusal::OtherNotebook;
    for which in 0..4 {
        let why = now.with(&mut app, |w, book| {
            let writer = Writer {
                net: w.net,
                material: if which == 0 { &who(BO).material } else { w.material },
                keys: if which == 1 { keys(BO) } else { w.keys },
                session: if which == 2 { &bos } else { w.session },
                state: w.state,
                scan: if which == 3 { &bos_scan } else { w.scan },
                own: &|_| None,
                contact: w.contact,
            };
            write(&writer, book, &myself("x"), rate(1)).unwrap_err()
        });
        assert_eq!(why, other, "{which}");
    }
    let of_bo = now.with(&mut app, |w, _| write(w, &mut bo_app.book, &myself("x"), rate(1)).unwrap_err());
    assert_eq!(of_bo, other);
    untouched(&app);
    untouched(&bo_app);
}

// --- between the refresh and the send ---

/// A caller goes on with what it knew before the last send: it would write beside it, or in its
/// place without saying so.
#[test]
fn an_old_state_writes_no_second_note_from_the_same_step() {
    for start in [with_card(true), (World::new(), App::new(ANA), [0; 32])] {
        let (mut world, mut app, _) = start;
        let before = Now::of(&world, &mut app);
        sent(&mut world, &mut app, &public("one"), None);
        let journal: Vec<_> = app.book.journal().iter().map(Entry::txid).collect();
        let why = before.write(&mut app, &public("two")).unwrap_err();
        assert_eq!(why, Refusal::NoAnswer(NoAnswer::NotInScan));
        assert_eq!(coins_to_spend(&before.scan, &app.book, &[]).unwrap_err(), NoAnswer::NotInScan);
        // The scan is new and the state is not, and the other way round.
        let after = Now::of(&world, &mut app);
        let mixed = Now { state: before.state.clone(), scan: after.scan.clone(), server: after.server.clone() };
        let why = mixed.write(&mut app, &public("two")).unwrap_err();
        assert!(matches!(why, Refusal::LookAgain | Refusal::Build(BuildError::ChainIsOpen(_))), "{why:?}");
        let mixed = Now { state: after.state, scan: before.scan, server: before.server };
        let why = mixed.write(&mut app, &public("two")).unwrap_err();
        assert_eq!(why, Refusal::NoAnswer(NoAnswer::NotInScan));
        assert_eq!(app.book.journal().iter().map(Entry::txid).collect::<Vec<_>>(), journal);
        assert_eq!(app.book.addresses().pending_change().count(), 0);
    }
}

/// The book learned of a step that this scan does not have, from another device or after a restore.
/// The journal says nothing of it. An old state and its scan fit together, and still do not count.
#[test]
fn an_old_scan_without_a_final_step_is_no_leave_to_write() {
    for start in [with_card(true).0, World::new()] {
        let (mut world, mut app) = (start, App::new(ANA));
        let waiting = sent(&mut world, &mut app, &public("one"), None);
        let before = Now::of(&world, &mut app);
        world.is_at(&waiting, Some((201, 1)));
        app.book.answer(keys(ANA), &[(waiting, Answer::InBlock { confirmations: 800 })]).unwrap();
        world.sides[ANA].chain = OpenChain::At(notes_core::note_format::shape::passes_on_to(world.tx(&waiting)).unwrap());
        world.sides[ANA].coins.clear();
        let place = notes_core::note_format::coins::Place { chain: 1, index: 0 };
        let change = goes_on_at(&before.state);
        let sats = world.tx(&waiting).output_at(&change).unwrap().value;
        world.sides[ANA].coins.push(Coin { outpoint: change, sats, place, confirmed: true });
        world.sides[ANA].change = 5;
        world.public(ANA, Some((202, 1)), &[], "from another device");
        app.sees(&world);
        assert!(app.book.journal().is_empty() && app.book.settled().steps.len() == 1);
        let hidden = Refusal::NoAnswer(NoAnswer::ScanIncomplete);
        assert_eq!(before.write(&mut app, &public("two")).unwrap_err(), hidden);
        assert_eq!(before.speed_up(&mut app, &waiting, 50_000).unwrap_err(), hidden);
        untouched(&app);
        assert!(write_now(&world, &mut app, &public("two")).is_ok());
    }
}

/// Two notes are prepared from one step. The second does not take the place of the first.
#[test]
fn of_two_prepared_notes_one_is_sent() {
    let (mut world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let [one, two] = ["one", "two"].map(|text| now.write(&mut app, &public(text)).unwrap());
    assert_eq!(app.book.addresses().pending_change().count(), 2);
    let one = sends(&mut world, &mut app, one, None);
    assert_eq!(two.send(&mut app.book, keys(ANA)).unwrap_err(), StoreError::Changed);
    assert_eq!(app.book.journal().iter().map(Entry::txid).collect::<Vec<_>>(), [one]);
    assert_eq!(app.book.addresses().pending_change().count(), 0);

    // The same for two replacements, and for one of a note that was replaced meanwhile.
    let now = Now::of(&world, &mut app);
    let [a, b] = [9_000, 20_000].map(|fee| now.speed_up(&mut app, &one, fee).unwrap());
    let a = sends(&mut world, &mut app, a, None);
    assert_eq!(b.send(&mut app.book, keys(ANA)).unwrap_err(), StoreError::Changed);
    assert_eq!(app.book.journal().last().unwrap().txid(), a);
}

/// Nobody gets the bytes, and the book is as it was.
pub(crate) fn is_too_late(app: &mut App, note: Prepared) {
    let ids = |book: &Book| book.journal().iter().map(Entry::txid).collect::<Vec<_>>();
    let before = ids(&app.book);
    assert_eq!(note.send(&mut app.book, keys(app.n)).unwrap_err(), StoreError::Changed);
    assert_eq!((ids(&app.book), ids(&app.open_again())), (before.clone(), before));
    assert_eq!(app.book.addresses().pending_change().count(), 0);
}

/// A waiting note again with a higher fee, and the next note after it. Each is right alone. The
/// second one would put the first one out of the network, or spend what is not there any more.
#[test]
fn a_replacement_and_the_next_note_do_not_both_go() {
    for replacement_first in [false, true] {
        let (mut world, mut app, _) = with_card(true);
        let waits = sent(&mut world, &mut app, &public("one"), None);
        let now = Now::of(&world, &mut app);
        let again = now.speed_up(&mut app, &waits, 9_000).unwrap();
        let next = now.write(&mut app, &public("two")).unwrap();
        assert_eq!(split_outpoint(&next.facts().inputs()[0].outpoint).0, waits);
        let (first, second) = if replacement_first { (again, next) } else { (next, again) };
        sends(&mut world, &mut app, first, None);
        is_too_late(&mut app, second);
    }
}

/// Two first notes, of a scan before a payment came in and of one after it.
fn two_that_share_no_coin(world: &mut World, app: &mut App) -> [Prepared; 2] {
    let one = write_now(world, app, &public("one")).unwrap();
    world.funding(30, vec![TxOut { value: 500_000, script_pubkey: script(ANA, RECEIVE, 11) }], Some((300, 1)));
    let two = write_now(world, app, &public("two")).unwrap();
    assert_eq!([one.starts_chain(), two.starts_chain()], [Some(WhyNew::First); 2]);
    let coins = |note: &Prepared| note.facts().inputs().iter().map(|i| i.outpoint).collect::<BTreeSet<_>>();
    assert!(coins(&one).is_disjoint(&coins(&two)));
    [one, two]
}

/// They would be two chains.
#[test]
fn two_first_notes_that_share_no_coin_do_not_both_go() {
    for turned in [false, true] {
        let (mut world, mut app) = (World::new(), App::new(ANA));
        let mut notes = two_that_share_no_coin(&mut world, &mut app);
        if turned {
            notes.reverse();
        }
        let [first, second] = notes;
        sends(&mut world, &mut app, first, None);
        is_too_late(&mut app, second);
    }
}

/// The journal can be empty again, and what was in it has still been sent.
#[test]
fn a_journal_that_looks_as_before_is_not_the_same() {
    // The other one is final.
    let (mut world, mut app) = (World::new(), App::new(ANA));
    let [one, two] = two_that_share_no_coin(&mut world, &mut app);
    let one = sends(&mut world, &mut app, one, None);
    app.book.answer(keys(ANA), &[(one, Answer::InBlock { confirmations: 6 })]).unwrap();
    assert!(app.book.journal().is_empty());
    is_too_late(&mut app, two);

    // The person gave it up and was told.
    let (mut world, mut app) = (World::new(), App::new(ANA));
    let [one, two] = two_that_share_no_coin(&mut world, &mut app);
    drop(one.send(&mut app.book, keys(ANA)).unwrap());
    let one = app.book.journal()[0].txid();
    app.book.give_up(keys(ANA), one).unwrap();
    app.book.told(keys(ANA), &[one]).unwrap();
    assert!(app.book.journal().is_empty() && app.book.lost().iter().all(crate::notebook_store::Lost::is_told));
    is_too_late(&mut app, two);
}

/// The note that it replaces was given up meanwhile.
#[test]
fn a_replacement_of_what_was_given_up_is_late() {
    let (mut world, mut app, _) = with_card(true);
    let waits = sent(&mut world, &mut app, &public("one"), None);
    let now = Now::of(&world, &mut app);
    app.book = app.open_again();
    let held = now.speed_up(&mut app, &waits, 9_000).unwrap();
    app.book.give_up(keys(ANA), waits).unwrap();
    is_too_late(&mut app, held);
}

/// The book was closed and opened again: its journal is the same, and still nobody knows what
/// happened between.
#[test]
fn a_note_does_not_outlive_the_open_book() {
    let (mut world, mut app, _) = with_card(true);
    let waits = sent(&mut world, &mut app, &public("one"), None);
    let held = Now::of(&world, &mut app).speed_up(&mut app, &waits, 9_000).unwrap();
    app.book = app.open_again();
    is_too_late(&mut app, held);
}

/// Another device wrote meanwhile, and a refresh saw it. One that sees nothing new changes nothing.
#[test]
fn a_refresh_that_sees_another_chain_makes_the_held_note_late() {
    for at in [None, Some((TIP, 1)), Some((202, 1))] {
        let (mut world, mut app, _) = with_card(true);
        let held = write_now(&world, &mut app, &public("one")).unwrap();
        world.public(ANA, at, &[], "from another device");
        app.sees(&world);
        assert!(app.book.journal().is_empty());
        is_too_late(&mut app, held);
    }
    let (mut world, mut app, _) = with_card(true);
    let held = write_now(&world, &mut app, &public("one")).unwrap();
    let other = write_now(&world, &mut app, &public("other")).unwrap();
    other.discard(&mut app.book, keys(ANA)).unwrap();
    app.sees(&world);
    app.book.answer(keys(ANA), &[]).unwrap();
    sends(&mut world, &mut app, held, None);
}

/// Own cards that were found meanwhile: a held private note would name an older one.
#[test]
fn another_list_of_own_cards_makes_the_held_note_late() {
    let (mut world, mut app, _) = with_card(true);
    let bo = card(BO, 0, true);
    let held = write_now(&world, &mut app, &private("hello", &[to(bo.card())])).unwrap();
    world.records(ANA, Some((TIP, 1)), &card(ANA, 1, true), true);
    app.sees(&world);
    assert_eq!(app.book.cards().cards().count(), 2);
    is_too_late(&mut app, held);
}

/// One coin of a waiting note was spent in a block by another device, so the note never comes.
/// Its other coin is free, also while the journal still has the note.
#[test]
fn a_coin_of_a_note_that_never_comes_is_free_again() {
    let (mut world, mut app, _) = with_card(true);
    let paid = [Paid { script: stranger(), sats: 99_000 }];
    let nearly_all = |text| NewNote::Public { text, to: &paid };
    let mut other = world.clone();
    let dead = sent(&mut world, &mut app, &nearly_all("never"), None);
    let [first, second] = world.tx(&dead).inputs() else { panic!() };
    let (first, second) = (first.spends, second.spends);
    let theirs = other.public(ANA, Some((TIP, 1)), &[], "from another device");
    assert_eq!(other.tx(&theirs).inputs()[0].spends, first);
    let note = write_now(&other, &mut app, &nearly_all("again")).unwrap();
    assert_eq!(app.book.journal().iter().map(Entry::txid).collect::<Vec<_>>(), [dead]);
    assert!(note.facts().inputs()[1..].iter().any(|input| input.outpoint == second));
    assert_eq!(note.replaces(), None);
    sends(&mut other, &mut app, note, None);
}

/// The entry is on the disk before the bytes are there, and without it there are none.
#[test]
fn a_book_that_does_not_take_the_note_gives_no_bytes() {
    let (world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let note = now.write(&mut app, &myself(SECRET)).unwrap();
    let failed = app.without_disk(|app| note.send(&mut app.book, keys(ANA)));
    assert!(matches!(failed, Err(StoreError::Disk(_))));
    assert!(app.book.journal().is_empty() && app.open_again().journal().is_empty());

    let note = now.write(&mut app, &myself(SECRET)).unwrap();
    assert!(matches!(note.send(&mut app.book, keys(BO)), Err(StoreError::Refused(_))));
    assert!(app.book.journal().is_empty() && app.open_again().journal().is_empty());

    app.book = app.open_again();
    let note = now.write(&mut app, &myself(SECRET)).unwrap();
    assert_eq!(app.book.addresses().pending_change().count(), 1);
    note.discard(&mut app.book, keys(ANA)).unwrap();
    untouched(&app);
}

/// Before anything is signed: an earlier send is not sure, or the person was not told that it is
/// lost.
#[test]
fn an_open_question_of_the_journal_comes_first() {
    let (mut world, mut app, _) = with_card(true);
    let one = write_now(&world, &mut app, &public("one")).unwrap();
    let bytes = one.send(&mut app.book, keys(ANA)).unwrap().into_bytes();
    let before = world.clone();
    let one = world.put(bytes, None);
    // It is in the scan, and the book has no answer yet.
    let now = Now::of(&world, &mut app);
    assert_eq!(now.write(&mut app, &public("two")).unwrap_err(), Refusal::Store(StoreError::Waits));
    app.book.give_up(keys(ANA), one).unwrap();
    // From the same coin again it can take the place of the lost one, so nobody is paid twice.
    // Behind the one that was given up, and there after all, it would go beside it.
    let why = write_now(&world, &mut app, &public("two")).unwrap_err();
    assert_eq!(why, Refusal::Store(StoreError::TellFirst));
    let again = write_now(&before, &mut app, &public("one, again")).unwrap();
    assert_eq!(again.replaces(), None);
    let mut before = before;
    sends(&mut before, &mut app, again, None);
    assert_eq!(app.book.addresses().pending_change().count(), 0);
}

// --- input 0 ---

/// Somebody pays Ana with a coin that the scan does not have.
pub(crate) fn paid_by_a_stranger(world: &mut World, at: Where) -> (Txid, Txid) {
    let parent = world.funding(20, vec![TxOut { value: 200_000, script_pubkey: stranger() }], Some((90, 1)));
    let raw = world.get(&parent).unwrap().raw.clone();
    let mut tx: bitcoin::Transaction = bitcoin::consensus::deserialize(&raw).unwrap();
    tx.input[0].previous_output = bitcoin::OutPoint { txid: bitcoin::Txid::from_byte_array(parent), vout: 0 };
    tx.output[0].script_pubkey = script(ANA, RECEIVE, 1).into();
    (parent, world.put(bitcoin::consensus::serialize(&tx), at))
}

#[test]
fn a_first_coin_that_waits_is_a_warning() {
    let mut world = World::new();
    world.txs.clear();
    let mut app = App::new(ANA);
    let (parent, id) = paid_by_a_stranger(&mut world, None);
    let first = write_now(&world, &mut app, &public("one")).unwrap();
    assert_eq!(first.input_waits(), Some(InputWaits::OnOthers));
    first.discard(&mut app.book, keys(ANA)).unwrap();

    // Without the transaction before it nothing is written, and none is believed that is another.
    let missing = Refusal::Build(BuildError::MissingTransaction(parent));
    let mut now = Now::of(&world, &mut app);
    now.server.silent = [parent].into();
    assert_eq!(now.write(&mut app, &public("one")).unwrap_err(), missing);
    now.server.silent.clear();
    now.server.bytes = [(parent, world.get(&id).unwrap().raw.clone())].into();
    assert_eq!(now.write(&mut app, &public("one")).unwrap_err(), missing);
    untouched(&app);

    world.is_at(&id, Some((300, 1)));
    let first = write_now(&world, &mut app, &public("one")).unwrap();
    assert_eq!(first.input_waits(), None);
    sends(&mut world, &mut app, first, None);
    let second = write_now(&world, &mut app, &public("two")).unwrap();
    assert_eq!((second.input_waits(), second.starts_chain()), (Some(InputWaits::OnOwn), None));
}

/// More steps than one walk back has, and no card that ends it.
#[test]
fn a_long_chain_without_a_card_goes_on() {
    let mut world = World::new();
    world.sides[ANA].coins.truncate(1);
    for i in 0..(STEPS_BACK as u32 + 3) {
        world.public(ANA, Some((200 + i, 1)), &[], "x");
    }
    let mut app = App::new(ANA);
    let note = write_now(&world, &mut app, &public("on")).unwrap();
    assert_eq!(note.facts().inputs()[0].outpoint, world.newest(ANA));
    // A card that lies further back than one walk is still the card of this chain.
    let mut long = World::new();
    long.sides[ANA].coins.truncate(1);
    long.records(ANA, Some((150, 1)), &card(ANA, 0, true), true);
    for i in 0..(STEPS_BACK as u32 + 3) {
        long.public(ANA, Some((200 + i, 1)), &[], "x");
    }
    let bo = card(BO, 0, true);
    assert!(write_now(&long, &mut App::new(ANA), &private("hello", &[to(bo.card())])).is_ok());

    // And a last step again.
    let id = sends(&mut world, &mut app, note, None);
    assert!(Now::of(&world, &mut app).speed_up(&mut app, &id, 9_000).is_ok());
}

// --- replacing ---

/// Every kind, twice. The bytes of the note, the recipients, input 0 and the change address stay,
/// nodes take it, and there is one chain.
#[test]
fn a_replacement_changes_only_the_fee() {
    let bo = card(BO, 0, true);
    let to_bo = [to(bo.card())];
    let paid = [Paid { script: stranger(), sats: 700 }];
    let locked = NewNote::Private { text: SECRET, to: &to_bo, password: PASSWORD, introduce: false };
    let notes = [NewNote::Public { text: "for all", to: &paid }, myself(SECRET), private(SECRET, &to_bo), locked];
    let (start, _, _) = with_card(true);
    for (i, note) in notes.iter().enumerate() {
        let (mut world, mut app) = (start.clone(), App::new(ANA));
        let before = Now::of(&world, &mut app).scan.transactions.len();
        let mut old = sent(&mut world, &mut app, note, None);
        // The second one replaces a note with an uneven rate, and pays the least.
        for more in [7, 0] {
            let (old_fee, old_size) = check_with_bitcoin(&world, &world.get(&old).unwrap().raw);
            let now = Now::of(&world, &mut app);
            let Refusal::FeeTooLow { least } = now.speed_up(&mut app, &old, 1).unwrap_err() else { panic!() };
            // To the sat: what the old one paid for its real size, and what nodes ask on top.
            assert_eq!(least, (old_fee * 1_000).div_ceil(old_size) + 1_000);
            let why = now.speed_up(&mut app, &old, least - 1).unwrap_err();
            assert_eq!(why, Refusal::FeeTooLow { least });
            let new = now.speed_up(&mut app, &old, least + more).unwrap();
            assert_eq!(new.replaces(), Some(&old));
            assert_eq!(new.input_waits(), None);
            let new = sends(&mut world, &mut app, new, None);
            let (fee, size) = check_with_bitcoin(&world, &world.get(&new).unwrap().raw);
            // BIP-125, rules 3 and 4, and a higher rate.
            assert!(fee >= old_fee + size && fee * old_size > old_fee * size, "{i}");
            assert!(fee <= old_fee + size + old_size, "{i}: {old_fee} to {fee}");
            let (a, b) = (world.tx(&old), world.tx(&new));
            assert_eq!(a.inputs()[0].spends, b.inputs()[0].spends);
            assert_eq!(data_of(&world, &old), data_of(&world, &new));
            let scripts = |tx: &ParsedTx| tx.outputs().iter().map(|o| o.script_pubkey.clone()).collect::<Vec<_>>();
            assert_eq!(scripts(a), scripts(b));
            world = world.without(&old);
            old = new;
        }
        let state = Now::of(&world, &mut app);
        assert_eq!(state.scan.transactions.len(), before + 1);
        assert_eq!(split_outpoint(&goes_on_at(&state.state)).0, old);
    }
}

/// The size of the old one is that of the signatures of this device, whatever a server or a saved
/// scan has in their place.
#[test]
fn the_least_fee_does_not_come_from_foreign_witnesses() {
    let paid = [Paid { script: stranger(), sats: 99_000 }];
    for note in [public("one coin"), NewNote::Public { text: "two coins", to: &paid }] {
        let (mut world, mut app, _) = with_card(true);
        let old = sent(&mut world, &mut app, &note, None);
        let (fee, size) = check_with_bitcoin(&world, &world.get(&old).unwrap().raw);
        let right = Refusal::FeeTooLow { least: (fee * 1_000).div_ceil(size) + 1_000 };
        let edits: [fn(&mut bitcoin::Witness); 3] =
            [|_| (), |witness| witness.push([7; 50_000]), bitcoin::Witness::clear];
        for edit in edits {
            let mut now = Now::of(&world, &mut app);
            let raw = &mut now.scan.transactions.get_mut(&old).unwrap().raw;
            let mut tx: bitcoin::Transaction = bitcoin::consensus::deserialize(raw).unwrap();
            tx.input.iter_mut().for_each(|input| edit(&mut input.witness));
            *raw = bitcoin::consensus::serialize(&tx);
            assert_eq!(now.speed_up(&mut app, &old, 1).unwrap_err(), right);
        }
    }
}

/// A card is recorded again with a higher fee, and stays the present one.
#[test]
fn the_record_of_a_card_can_be_replaced() {
    for whole in [true, false] {
        let mut world = World::new();
        let own = card(ANA, 0, true);
        let mut app = App::new(ANA);
        // As unit 10 will write it.
        let now = Now::of(&world, &mut app);
        let (chain, first) = (OpenChain::None, world.first(ANA));
        let reserved = app.book.reserve(keys(ANA)).unwrap();
        let coins = world.sides[ANA].coins.clone();
        let draft = if whole { Draft::card(first, &own) } else { Draft::card_hash(first, &own) }.unwrap();
        let meant = if whole { Meant::Card(own.card()) } else { Meant::CardHash(own.card()) };
        let facts = now.with(&mut app, |from, book| {
            let (cards, tip, fee_rate) = (Cards::Next(0), Some(TIP), rate(2));
            let finishing = Finishing { from, chain, coins: &coins, cards, tip, fee_rate };
            finishing.finish(book, &Fetched::new(), &draft, &meant, reserved.index).unwrap()
        });
        let sending = app.book.save_send(keys(ANA), &facts, Change::Reserved(reserved), Some(&own)).unwrap();
        let old = world.put(sending.into_bytes(), None);
        app.book.answer(keys(ANA), &[(old, Answer::Waiting)]).unwrap();

        let new = Now::of(&world, &mut app).speed_up(&mut app, &old, 9_000).unwrap();
        let new = sends(&mut world, &mut app, new, None);
        world = world.without(&old);
        let state = app.sees(&world);
        assert_eq!((split_outpoint(&goes_on_at(&state)).0, state.cards), (new, CardList::Known));
        let Present::Card(present) = app.book.cards().present() else { panic!() };
        assert_eq!(*present.card(), own);
        let hash = own.card().hash(present.origin());
        assert_eq!(app.book.carrier(&hash), Some(&new));
    }
}

/// The change alone does not pay the higher fee: another coin comes, and the first one stays.
#[test]
fn a_replacement_adds_coins_behind_the_first() {
    let (mut world, mut app, _) = with_card(true);
    let paid = [Paid { script: stranger(), sats: 99_000 }];
    let old = sent(&mut world, &mut app, &NewNote::Public { text: "nearly all", to: &paid }, None);
    let new = Now::of(&world, &mut app).speed_up(&mut app, &old, 20_000).unwrap();
    assert_eq!(new.facts().inputs().len(), 2);
    assert_eq!(new.facts().inputs()[0].outpoint, world.tx(&old).inputs()[0].spends);
    let new = sends(&mut world, &mut app, new, None);
    // The next one keeps both.
    world = world.without(&old);
    let next = Now::of(&world, &mut app).speed_up(&mut app, &new, 30_000).unwrap();
    let inputs = |tx: &ParsedTx| tx.inputs().iter().map(|i| i.spends).collect::<Vec<_>>();
    let next: Vec<_> = next.facts().inputs().iter().map(|i| i.outpoint).collect();
    assert_eq!(next, inputs(world.tx(&new)));
}

#[test]
fn only_the_newest_note_of_this_device_is_replaced() {
    let (mut world, mut app, carrier) = with_card(true);
    let one = sent(&mut world, &mut app, &public("one"), None);
    let two = sent(&mut world, &mut app, &public("two"), None);
    let now = Now::of(&world, &mut app);
    assert_eq!(now.speed_up(&mut app, &one, 50_000).unwrap_err(), Refusal::NotTheNewest);
    assert_eq!(now.speed_up(&mut app, &[7; 32], 50_000).unwrap_err(), Refusal::NotTheNewest);
    assert_eq!(now.speed_up(&mut app, &carrier, 50_000).unwrap_err(), Refusal::InABlock);
    // The state is older than the scan and says that another coin is the newest one.
    let mut old = Now::of(&world, &mut app);
    let before_two = world.without(&two);
    old.state.goes_on = App::new(ANA).sees(&before_two).goes_on;
    assert_eq!(old.speed_up(&mut app, &two, 50_000).unwrap_err(), Refusal::NotTheNewest);
    // Another device, or the same after a restore, has no journal entry of it.
    let mut other = App::new(ANA);
    assert_eq!(Now::of(&world, &mut other).speed_up(&mut other, &two, 50_000).unwrap_err(), Refusal::NotFromHere);
    for id in [one, two] {
        world.is_at(&id, Some((TIP, 1 + u32::from(id == two))));
    }
    assert_eq!(Now::of(&world, &mut app).speed_up(&mut app, &two, 50_000).unwrap_err(), Refusal::InABlock);

    // Its other output is spent already: who did that would lose the coin.
    let (mut world, mut app, _) = with_card(true);
    let paid = [Paid { script: script(ANA, RECEIVE, 9), sats: 20_000 }];
    let note = sent(&mut world, &mut app, &NewNote::Public { text: "to myself", to: &paid }, None);
    let coin = Coin {
        outpoint: world.tx(&note).outpoint(0).unwrap(),
        sats: 20_000,
        place: notes_core::note_format::coins::Place { chain: 0, index: 9 },
        confirmed: false,
    };
    world.sides[ANA].coins.push(coin);
    world.sides[ANA].change += 1;
    world.moves(ANA, None, &coin.outpoint);
    let now = Now::of(&world, &mut app);
    assert_eq!(split_outpoint(&goes_on_at(&now.state)).0, note);
    assert_eq!(now.speed_up(&mut app, &note, 50_000).unwrap_err(), Refusal::NotTheNewest);

    // One that waits beside the chain, and that nothing is built on.
    let (mut world, mut app, _) = with_card(true);
    let newest = world.newest(ANA);
    let beside = world.sides[ANA].coins.iter().find(|coin| coin.outpoint != newest).unwrap().outpoint;
    let moved = world.moves(ANA, None, &beside);
    let now = Now::of(&world, &mut app);
    assert_eq!(goes_on_at(&now.state), newest);
    // It can have a higher fee, by the device that sent it.
    assert_eq!(now.speed_up(&mut app, &moved, 50_000).unwrap_err(), Refusal::NotFromHere);
}

/// What the old one paid is not there for the new one, and its coins are.
#[test]
fn a_replacement_has_the_coins_of_before() {
    let (mut world, mut app, _) = with_card(true);
    let before = Now::of(&world, &mut app);
    let outpoints = |scan: &NotebookScan, book: &Book, replaced: &[Txid]| -> BTreeSet<_> {
        coins_to_spend(scan, book, replaced).unwrap().iter().map(|coin| coin.outpoint).collect()
    };
    let there = outpoints(&before.scan, &app.book, &[]);
    let paid = [Paid { script: script(ANA, RECEIVE, 9), sats: 20_000 }];
    let note = sent(&mut world, &mut app, &NewNote::Public { text: "to myself", to: &paid }, None);
    let after = Now::of(&world, &mut app);
    assert_eq!(outpoints(&after.scan, &app.book, &[note]), there);
    let now_there = outpoints(&after.scan, &app.book, &[]);
    assert_eq!(now_there.iter().filter(|coin| split_outpoint(coin).0 == note).count(), 2);
    assert!(!now_there.contains(&world.tx(&note).inputs()[0].spends));
}

/// The first note of a notebook is replaced: there is no chain before it, and none beside it.
#[test]
fn the_first_note_of_all_can_be_replaced() {
    let (mut world, mut app) = (World::new(), App::new(ANA));
    let old = sent(&mut world, &mut app, &public("one"), None);
    let new = Now::of(&world, &mut app).speed_up(&mut app, &old, 9_000).unwrap();
    let new = sends(&mut world, &mut app, new, None);
    world = world.without(&old);
    let state = app.sees(&world);
    assert_eq!(split_outpoint(&goes_on_at(&state)).0, new);
    assert!(matches!(note_of(&world, &new), Note::Public { text, .. } if text == "one"));
    assert_eq!(state.notes.len(), 1);
}

// --- what the bytes say ---

/// The facts come from the bytes. If they are not what was meant, there is no note.
#[test]
fn bytes_that_are_not_what_was_meant_are_no_note() {
    let (world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let chain = now.state.goes_on.for_writing().unwrap();
    let coins = coins_to_spend(&now.scan, &app.book, &[]).unwrap();
    let draft = Draft::public(world.first(ANA), Vec::new(), "for all", None).unwrap();
    let mut finish = |meant: &Meant<'_>, chain, index| {
        now.with(&mut app, |from, book| {
            let (cards, tip, fee_rate) = (Cards::Next(1), Some(TIP), rate(2));
            let finishing = Finishing { from, chain, coins: &coins, cards, tip, fee_rate };
            finishing.finish(book, &Fetched::new(), &draft, meant, index)
        })
    };
    let meant = Meant::Public { text: "for all", to: &[], behind: None };
    assert!(finish(&meant, chain, 1).is_ok());
    let why = finish(&Meant::Myself { password: false }, chain, 1).unwrap_err();
    assert_eq!(why, Refusal::NotWhatWasMeant(vec![Problem::PublicNotPrivate]));
    let other = OpenChain::At(coins.iter().find(|c| chain != OpenChain::At(c.outpoint)).unwrap().outpoint);
    let why = finish(&meant, other, 1).unwrap_err();
    assert_eq!(why, Refusal::NotWhatWasMeant(vec![Problem::NewestCoin]));
}

/// No text, password, name or address in what can be printed.
#[test]
fn nothing_that_is_printed_shows_a_secret() {
    let (world, mut app, _) = with_card(true);
    let bo = card(BO, 0, true);
    let to_bo = [to(bo.card())];
    let now = Now::of(&world, &mut app);
    let password = PASSWORD.unwrap().0;
    let notes = [
        public(SECRET),
        NewNote::Myself { text: SECRET, password: PASSWORD },
        NewNote::Private { text: SECRET, to: &to_bo, password: PASSWORD, introduce: true },
    ];
    let mut shown = Vec::new();
    for note in &notes {
        let note = now.write(&mut app, note).unwrap();
        shown.push(format!("{note:?}"));
        note.discard(&mut app.book, keys(ANA)).unwrap();
    }
    let damaged = format!("{SECRET}\u{0}");
    for why in [now.write(&mut app, &myself(&damaged)), now.write(&mut app, &private(&damaged, &to_bo))] {
        let why = why.unwrap_err();
        shown.push(format!("{why:?} {why}"));
    }
    // The name of a card of which only the hash is on the chain.
    let mut named = now.write(&mut app, &myself(SECRET)).unwrap();
    named.card = Some(who(ANA).own.card(1, NAME, true).unwrap());
    shown.push(format!("{named:?}"));
    for (i, shown) in shown.iter().enumerate() {
        for (what, secret) in [("the text", SECRET), ("the password", password), ("the name", NAME)] {
            assert!(secret.len() >= 8);
            let bytes = format!("{:?}", secret.as_bytes());
            let forms = [("plain", secret.to_owned()), ("hex", hex::encode(secret)), ("bytes", bytes)];
            for (form, secret) in forms {
                let secret = secret.trim_matches(['[', ']']);
                assert!(!shown.contains(secret), "{what}, {form}, in case {i}");
            }
        }
    }
}

// --- what was final and is missing ---

/// A server hides the chain, or a deep reorganisation took it. The owner sees what is missing,
/// lets exactly that go, and the notebook goes on.
#[test]
fn what_is_missing_goes_only_when_the_owner_agrees_to_all_of_it() {
    let (mut world, mut app, carrier) = with_card(false);
    let empty = {
        let mut empty = world.clone();
        empty.txs.retain(|t| t.tx.txid() != carrier);
        empty
    };
    let last = world.public(ANA, Some((201, 1)), &[], "two");
    let search = |world: &World| search_notebook(world, keys(ANA).notebook()).unwrap().0;
    app.sees(&world);
    let settled = app.book.settled().clone();
    assert_eq!((settled.steps.len(), settled.cards.len()), (1, 1));
    let hash = *settled.cards.first().unwrap();
    // All is there.
    assert!(what_is_missing(keys(ANA), &search(&world), &app.book).unwrap().is_none());
    // Of another notebook.
    let of_bo = search_notebook(&world, keys(BO).notebook()).unwrap().0;
    assert_eq!(what_is_missing(keys(ANA), &of_bo, &app.book).err(), Some(Refusal::OtherNotebook));
    assert_eq!(what_is_missing(keys(BO), &of_bo, &app.book).err(), Some(Refusal::OtherNotebook));

    let searched = search(&empty);
    let stuck = |app: &mut App| {
        // However often it is asked, and whatever the server is called.
        for source in ["a", "b", "a"] {
            app.source = source;
            let state = app.asks(&searched, &empty.server());
            assert!(state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
        }
        assert_eq!(*app.book.settled(), settled);
    };
    stuck(&mut app);
    let missing = |app: &App| what_is_missing(keys(ANA), &searched, &app.book).unwrap().unwrap();
    let list = missing(&app);
    assert_eq!(list.steps(), &BTreeSet::from([last]));
    assert!(list.cards().len() == 1 && list.cards()[0].card == hash);
    assert!(list.cards()[0].known == Some((0, "Ana".into())));
    // Less, more, or something else than was named.
    let (steps, cards) = ([last], [hash]);
    let wrong: [(&[Txid], &[CardHash]); 5] =
        [(&[], &cards), (&steps, &[]), (&[last, carrier], &cards), (&steps, &[hash, [1; 32]]), (&[carrier], &cards)];
    for (steps, cards) in wrong {
        assert!(missing(&app).agreed(steps, cards).is_none());
    }
    stuck(&mut app);

    // The write fails: nothing is dropped.
    let agreed = missing(&app).agreed(&steps, &cards).unwrap();
    let failed = app.without_disk(|app| app.book.drop_missing(keys(ANA), agreed));
    assert!(matches!(failed, Err(StoreError::Disk(_))));
    stuck(&mut app);
    // More was settled since the owner saw the list.
    let agreed = missing(&app).agreed(&steps, &cards).unwrap();
    let later = crate::notebook_store::Settled { steps: [[9; 32]].into(), cards: [[8; 32]].into() };
    app.book.settle(keys(ANA), later.clone()).unwrap();
    assert_eq!(app.book.drop_missing(keys(ANA), agreed), Err(StoreError::Changed));
    assert!(app.book.settled().steps == later.steps && app.book.settled().cards.len() == 2);
}

/// After the owner let it go, the notebook writes again. The card is told as gone.
#[test]
fn after_the_owner_let_go_the_notebook_goes_on() {
    let (mut world, mut app, carrier) = with_card(false);
    let mut empty = world.without(&carrier);
    let last = world.public(ANA, Some((201, 1)), &[], "two");
    app.sees(&world);
    let hash = *app.book.settled().cards.first().unwrap();
    let searched = search_notebook(&empty, keys(ANA).notebook()).unwrap().0;
    let list = what_is_missing(keys(ANA), &searched, &app.book).unwrap().unwrap();
    app.book.drop_missing(keys(ANA), list.agreed(&[last], &[hash]).unwrap()).unwrap();
    app.book = app.open_again();
    app.session = Session::new(keys(ANA));
    assert!(app.book.settled().steps.is_empty() && app.book.settled().cards.is_empty());
    let state = app.asks(&searched, &empty.server());
    assert!(state.goes_on == GoesOn::NewChain(WhyNew::First));
    assert_eq!(state.gone_cards.iter().map(|gone| gone.card).collect::<Vec<_>>(), [hash]);
    assert!(what_is_missing(keys(ANA), &searched, &app.book).unwrap().is_none());
    let note = write_now(&empty, &mut app, &public("again")).unwrap();
    assert_eq!(note.starts_chain(), Some(WhyNew::First));
    sends(&mut empty, &mut app, note, None);
}

/// The way out for notes that this device sent: one is final, and one was in a block once and is
/// still in the journal. That one is given up first, as the book asks it, then the rest is named.
#[test]
fn own_notes_that_a_server_hides_have_a_way_out() {
    let (mut world, mut app) = (World::new(), App::new(ANA));
    let mut empty = world.clone();
    let last = sent(&mut world, &mut app, &public("one"), Some((201, 1)));
    let young = sent(&mut world, &mut app, &public("two"), Some((TIP, 1)));
    app.sees(&world);
    assert_eq!(app.book.journal().iter().map(Entry::txid).collect::<Vec<_>>(), [young]);
    let searched = search_notebook(&empty, keys(ANA).notebook()).unwrap().0;
    let why = |app: &mut App| app.asks(&searched, &empty.server()).goes_on;
    assert!(why(&mut app) == GoesOn::NoAnswer(NoAnswer::NotInScan));
    let named = what_is_missing(keys(ANA), &searched, &app.book).err();
    assert_eq!(named, Some(Refusal::NoAnswer(NoAnswer::NotInScan)));
    // The server had it since the start of the app. After the next start it may be given up.
    assert!(app.book.give_up(keys(ANA), young).is_err());
    app.book = app.open_again();
    app.book.give_up(keys(ANA), young).unwrap();
    assert!(why(&mut app) == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));
    let list = what_is_missing(keys(ANA), &searched, &app.book).unwrap().unwrap();
    app.book.drop_missing(keys(ANA), list.agreed(&[last], &[]).unwrap()).unwrap();
    assert!(why(&mut app) == GoesOn::NewChain(WhyNew::First));
    // And the person was told that the other one is lost.
    let told_first = write_now(&empty, &mut app, &public("again")).unwrap_err();
    assert_eq!(told_first, Refusal::Store(StoreError::TellFirst));
    app.book.told(keys(ANA), &[young]).unwrap();
    let note = write_now(&empty, &mut app, &public("again")).unwrap();
    sends_beside(&mut empty, &mut app, note, None, &[young]);
}

/// Only what is missing goes. The rest stays, and another question comes first.
#[test]
fn what_is_there_stays_settled() {
    let (mut world, mut app, carrier) = with_card(true);
    let short = world.clone();
    let last = world.public(ANA, Some((201, 1)), &[], "two");
    app.sees(&world);
    let cards = app.book.settled().cards.clone();
    // The ends of two chains.
    let both = crate::notebook_store::Settled { steps: [carrier, last].into(), cards: cards.clone() };
    app.book.settle(keys(ANA), both).unwrap();
    let searched = search_notebook(&short, keys(ANA).notebook()).unwrap().0;
    let list = what_is_missing(keys(ANA), &searched, &app.book).unwrap().unwrap();
    assert!(list.cards().is_empty());
    app.book.drop_missing(keys(ANA), list.agreed(&[last], &[]).unwrap()).unwrap();
    assert!(app.book.settled().steps == [carrier].into() && app.book.settled().cards == cards);
    assert_eq!(goes_on_at(&app.asks(&searched, &short.server())), short.newest(ANA));

    // A transaction of the journal is not in the scan.
    let note = write_now(&short, &mut app, &public("three")).unwrap();
    drop(note.send(&mut app.book, keys(ANA)).unwrap());
    let why = what_is_missing(keys(ANA), &searched, &app.book).err();
    assert_eq!(why, Some(Refusal::NoAnswer(NoAnswer::NotInScan)));
}
