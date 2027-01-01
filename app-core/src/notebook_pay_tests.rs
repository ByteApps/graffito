//! Tests of `notebook_pay`, in the world and with the helpers of `notebook_send_tests.rs`.
//! Amounts and signatures are held against the bytes with the bitcoin crate, and the state of the
//! chain is what a new scan says after each send.

use std::collections::BTreeSet;

use notes_core::note_format::build::dust_limit;
use notes_core::note_format::coins::Place;
use notes_core::note_format::parse::{split_outpoint, Txid};
use notes_core::note_format::read::Note;
use notes_core::note_format::shape::{classify, Class};

use super::*;
use crate::notebook_account::{CHANGE, RECEIVE};
use crate::notebook_confirm::{Role, What};
use crate::notebook_send::tests::{
    change_of_a_stranger_at, check_with_bitcoin, is_too_late, keys, paid_by_a_stranger, public, sends, sends_beside, sent,
    untouched, with_card, Now,
};
use crate::notebook_send::NewNote;
use crate::notebook_state::tests::{card, goes_on_at, rate, script, stranger, App, Where, World, ANA, BO, TIP};
use crate::notebook_state::{CardList, CardsNotKnown, GoesOn, Stands, WhyNew};
use crate::notebook_store::{Answer, Entry, StoreError};

/// Where what is left of an end goes.
fn elsewhere() -> Vec<u8> {
    [&[0x51, 32][..], &[9; 32]].concat()
}

fn to(sats: u64) -> Paid {
    Paid { script: stranger(), sats }
}

fn pays(now: &Now, app: &mut App, to: &Paid) -> Result<Prepared, Refusal> {
    now.with(app, |writer, book| pay(writer, book, to, rate(2)))
}

fn empties(now: &Now, app: &mut App) -> Result<Moving, Refusal> {
    now.with(app, |writer, book| empty_mailboxes(writer, book, rate(2)))
}

fn joins(now: &Now, app: &mut App) -> Result<Moving, Refusal> {
    now.with(app, |writer, book| join_before_end(writer, book, rate(2)))
}

fn ends(now: &Now, app: &mut App, payouts: &[Paid]) -> Result<Prepared, Refusal> {
    now.with(app, |writer, book| end(writer, book, payouts, &elsewhere(), rate(2)))
}

fn frees(now: &Now, app: &mut App, coin: &Outpoint) -> Result<Prepared, Refusal> {
    now.with(app, |writer, book| pay_to_notebook(writer, book, coin, rate(2)))
}

fn next(moving: Moving) -> Prepared {
    match moving {
        Moving::Next(next) => *next,
        Moving::Nothing(stays) => panic!("nothing to move: {stays:?}"),
    }
}

fn nothing(moving: Moving) -> Stays {
    match moving {
        Moving::Nothing(stays) => stays,
        Moving::Next(_) => panic!("something to move"),
    }
}

/// Somebody pays Ana at these receive addresses. Each call with another `from`.
fn paid_at(world: &mut World, from: u8, to: &[(u32, u64)], at: Where) -> Txid {
    let output = |(index, sats): &(u32, u64)| TxOut { value: *sats, script_pubkey: script(ANA, RECEIVE, *index) };
    world.funding(from, to.iter().map(output).collect(), at)
}

/// Without any coin of Ana.
fn empty_world() -> World {
    let mut world = World::new();
    world.txs.clear();
    world
}

fn sats_of(coins: &[Coin]) -> u64 {
    coins.iter().map(|coin| coin.sats).sum()
}

/// All coins that no block has spent, also those that a waiting transaction spends.
fn all_coins(now: &Now) -> Vec<Coin> {
    now.scan.coins.iter().map(|found| found.coin).collect()
}

fn why(stays: &Stays) -> BTreeSet<(u64, &'static str)> {
    let name = |why| match why {
        WhyStays::TooSmall => "small",
        WhyStays::NotInABlock => "waits",
        WhyStays::LaterCard => "later",
        WhyStays::OnlyAtTheEnd => "end",
        WhyStays::TooMany => "many",
        WhyStays::BeingSpent => "going",
    };
    stays.coins().iter().map(|(coin, why)| (coin.sats, name(*why))).collect()
}

/// What goes out is what came in: spent = paid to others + returned + fee, by the facts alone.
fn adds_up(made: &Prepared) {
    let facts = made.facts();
    let spent: u64 = facts.inputs().iter().map(|input| input.sats.unwrap()).sum();
    let is_ours = |role: &Role| matches!(role, Role::Change | Role::Own { .. });
    let sum = |ours: bool| -> u64 {
        facts.outputs().iter().filter(|o| is_ours(&o.role) == ours).map(|o| o.sats).sum()
    };
    let fee = facts.fee().unwrap();
    assert_eq!(spent, sum(true) + sum(false) + fee);
    assert_eq!(facts.leaving(), Some(sum(false) + fee));
    assert!(facts.may_be_sent() && facts.warnings().is_empty());
    assert!(fee >= 2 * facts.vsize());
}

/// Sends it, and holds the fee of the facts against that of the bytes.
fn goes_out(world: &mut World, app: &mut App, made: Prepared, at: Where) -> Txid {
    goes_out_beside(world, app, made, at, &[])
}

fn goes_out_beside(world: &mut World, app: &mut App, made: Prepared, at: Where, lost: &[Txid]) -> Txid {
    adds_up(&made);
    let fee = made.facts().fee().unwrap();
    let id = sends_beside(world, app, made, at, lost);
    assert_eq!(check_with_bitcoin(world, &world.get(&id).unwrap().raw).0, fee);
    assert_eq!(app.book.addresses().pending_change().count(), 0);
    id
}

/// Every coin is spent or named, none is both, and none is named twice. `behind`: coins that a
/// waiting transaction spends which this one is built on.
fn all_are_accounted_for(now: &Now, made: &Prepared, behind: &[Outpoint]) {
    let mut found: Vec<Outpoint> = made.facts().inputs().iter().map(|input| input.outpoint).collect();
    found.extend(made.stays().coins().iter().map(|(coin, _)| coin.outpoint));
    found.extend(behind);
    found.sort_unstable();
    let mut there: Vec<_> = all_coins(now).iter().map(|coin| coin.outpoint).collect();
    there.sort_unstable();
    assert_eq!(found, there);
}

fn spent_by(world: &World, id: &Txid) -> Vec<Outpoint> {
    world.tx(id).inputs().iter().map(|input| input.spends).collect()
}

fn paid_by(world: &World, id: &Txid) -> Vec<(Vec<u8>, u64)> {
    world.tx(id).outputs().iter().map(|o| (o.script_pubkey.clone(), o.value)).collect()
}

fn journal(app: &App) -> Vec<Txid> {
    app.book.journal().iter().map(Entry::txid).collect()
}

// --- a payment ---

#[test]
fn a_payment_from_other_coins_leaves_the_chain_alone() {
    let (mut world, mut app, _) = with_card(true);
    let newest = world.newest(ANA);
    let now = Now::of(&world, &mut app);
    let made = pays(&now, &mut app, &to(5_000)).unwrap();
    assert_eq!((made.after(), made.starts_chain(), made.replaces()), (After::ChainAsBefore, None, None));
    assert_eq!((made.input_waits(), made.stays()), (None, &Stays::default()));
    assert_eq!(*made.facts().what(), What::Payment { keeps_chain: false });
    let fee = made.facts().fee().unwrap();
    let id = goes_out(&mut world, &mut app, made, None);
    // The largest of the others, and nothing else.
    let others = all_coins(&now).into_iter().filter(|coin| coin.outpoint != newest);
    let largest = others.max_by_key(|coin| coin.sats).unwrap();
    assert_eq!(spent_by(&world, &id), [largest.outpoint]);
    let index = app.book.journal()[0].change_index().unwrap();
    let change = (script(ANA, CHANGE, index), largest.sats - 5_000 - fee);
    assert_eq!(paid_by(&world, &id), [(stranger(), 5_000), change]);
    assert_eq!(classify(world.tx(&id)), Class::Payment);
    assert_eq!(goes_on_at(&app.sees(&world)), newest);
    // A second payment while the first waits takes other coins.
    let made = pays(&Now::of(&world, &mut app), &mut app, &to(5_000)).unwrap();
    let second = goes_out(&mut world, &mut app, made, None);
    assert!(spent_by(&world, &second).iter().all(|coin| *coin != largest.outpoint && *coin != newest));
}

/// The other coins are not enough: the newest one comes first, and the record keeps the chain.
#[test]
fn a_payment_from_the_newest_coin_keeps_a_chain_that_contacts_follow() {
    for whole in [true, false] {
        let (mut world, mut app, _) = with_card(whole);
        // The newest coin waits, so the person is told.
        sent(&mut world, &mut app, &public("one"), None);
        let now = Now::of(&world, &mut app);
        let newest = goes_on_at(&now.state);
        let made = pays(&now, &mut app, &to(350_000)).unwrap();
        assert_eq!((made.after(), made.input_waits()), (After::ChainGoesOn, Some(InputWaits::OnOwn)));
        assert_eq!(*made.facts().what(), What::Payment { keeps_chain: true });
        let id = goes_out(&mut world, &mut app, made, None);
        assert_eq!((spent_by(&world, &id)[0], spent_by(&world, &id).len()), (newest, 4));
        assert_eq!(paid_by(&world, &id)[0], (stranger(), 350_000));
        assert!(matches!(classify(world.tx(&id)), Class::Step { note: Note::Payment, change: 1 }));
        assert_eq!(split_outpoint(&goes_on_at(&app.sees(&world))).0, id);
    }
}

/// Nobody can follow a chain without a card: no record, and the person learns that it stops.
#[test]
fn a_payment_from_the_newest_coin_without_a_card_stops_the_chain() {
    let (mut world, mut app) = (World::new(), App::new(ANA));
    sent(&mut world, &mut app, &public("one"), Some((201, 1)));
    let now = Now::of(&world, &mut app);
    let made = pays(&now, &mut app, &to(350_000)).unwrap();
    assert_eq!(made.after(), After::ChainStops);
    assert_eq!(*made.facts().what(), What::Payment { keeps_chain: false });
    // Fewer coins do: the chain is not touched, with a card or without.
    let small = pays(&now, &mut app, &to(5_000)).unwrap();
    assert_eq!(small.after(), After::ChainAsBefore);
    small.discard(&mut app.book, keys(ANA)).unwrap();
    let id = goes_out(&mut world, &mut app, made, None);
    assert_eq!(classify(world.tx(&id)), Class::Payment);
    let state = app.sees(&world);
    assert!(state.goes_on == GoesOn::NewChain(WhyNew::Broken));
    assert_eq!(state.latest.unwrap().stands, Stands::Broken);
}

/// Another device recorded two cards in one block, and the server does not say in which order. So
/// this book has none of them. "No card in the book" is not "no card": the record is written.
#[test]
fn a_card_that_only_the_chain_has_keeps_the_record() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    world.records(ANA, Some((200, 2)), &card(ANA, 1, true), true);
    let mut app = App::new(ANA);
    let (scan, mut server) = (world.scan(ANA), world.server());
    server.no_positions = true;
    let state = app.asks(&scan, &server);
    assert!(matches!(state.cards, CardList::NotKnown(CardsNotKnown::NoAnswer(NoAnswer::PlaceNotKnown))));
    assert_eq!(app.book.cards().cards().count(), 0);
    let now = Now { scan, server, state };
    let made = pays(&now, &mut app, &to(350_000)).unwrap();
    assert_eq!((made.after(), made.facts().what()), (After::ChainGoesOn, &What::Payment { keeps_chain: true }));
}

/// Less than the least change goes to the fee, and the address that was reserved is free again.
#[test]
fn a_payment_without_a_change_gives_the_address_back() {
    let mut world = empty_world();
    let mut app = App::new(ANA);
    paid_at(&mut world, 9, &[(1, 100_000)], Some((150, 1)));
    let now = Now::of(&world, &mut app);
    let next_index = app.book.addresses().next_change().unwrap();
    // One input and one output: 110 vB with signatures of 72 bytes.
    let made = pays(&now, &mut app, &to(100_000 - 220 - 293)).unwrap();
    assert_eq!((made.after(), made.facts().outputs().len()), (After::ChainAsBefore, 1));
    assert_eq!(made.facts().fee(), Some(220 + 293));
    goes_out(&mut world, &mut app, made, None);
    assert_eq!(app.book.journal()[0].change_index(), None);
    assert_eq!(app.book.addresses().next_change().unwrap(), next_index);
}

/// Coins of mailboxes and coins that wait are money that a payment does not use.
#[test]
fn a_payment_takes_no_mailbox_and_nothing_that_waits() {
    let (mut world, mut app, _) = with_card(true);
    paid_at(&mut world, 9, &[(0, 900_000), (4, 900_000), (220, 900_000)], Some((150, 1)));
    paid_at(&mut world, 10, &[(11, 900_000)], None);
    let now = Now::of(&world, &mut app);
    let why = pays(&now, &mut app, &to(500_000)).unwrap_err();
    assert_eq!(why, Refusal::Build(BuildError::NotEnoughMoney));
    untouched(&app);
    let made = pays(&now, &mut app, &to(350_000)).unwrap();
    assert!(made.facts().inputs().iter().all(|input| input.sats.unwrap() < 200_000));
}

#[test]
fn a_payment_that_cannot_be_made_is_refused_and_reserves_nothing() {
    let (world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let taproot = Paid { script: elsewhere(), sats: 329 };
    let data = Paid { script: vec![0x6a, 1, 7], sats: 5_000 };
    let no_script = Paid { script: Vec::new(), sats: 5_000 };
    let build = Refusal::Build;
    for (i, (to, why)) in [
        (to(293), Refusal::TooLittle { recipient: 0, least: 294 }),
        (to(0), Refusal::TooLittle { recipient: 0, least: 294 }),
        (taproot, Refusal::TooLittle { recipient: 0, least: 330 }),
        (data, build(BuildError::Recipient)),
        (no_script, build(BuildError::Recipient)),
        (to(u64::MAX), build(BuildError::NotEnoughMoney)),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(pays(&now, &mut app, &to).unwrap_err(), why, "{i}");
        untouched(&app);
    }
    // The least is enough.
    let least = pays(&now, &mut app, &to(294)).unwrap();
    least.discard(&mut app.book, keys(ANA)).unwrap();
    // The fee alone is more than there is.
    let high = now.with(&mut app, |w, book| pay(w, book, &to(5_000), rate(9_999))).unwrap_err();
    assert_eq!(high, build(BuildError::NotEnoughMoney));
    untouched(&app);

    let mut app = App::new(ANA);
    let now = Now::of(&empty_world(), &mut app);
    assert_eq!(pays(&now, &mut app, &to(5_000)).unwrap_err(), Refusal::NoCoin);
    untouched(&app);
}

// --- what all of them ask first ---

/// Each of them with the coins that it needs.
type Ask = fn(&Now, &mut App) -> Result<Prepared, Refusal>;
const ALL: [(&str, Ask); 3] = [
    ("pay", |now, app| pays(now, app, &to(5_000))),
    ("empty", |now, app| empties(now, app).map(next)),
    ("end", |now, app| ends(now, app, &[])),
];

fn with_mailbox_coin() -> (World, App) {
    let (mut world, app, _) = with_card(true);
    // The mailbox of card 0, which is made, is emptied before card 1.
    paid_at(&mut world, 9, &[(0, 50_000)], Some((150, 1)));
    (world, app)
}

#[test]
fn without_an_answer_nothing_is_made() {
    let (world, mut app) = with_mailbox_coin();
    let mut now = Now::of(&world, &mut app);
    let right = now.state.clone();
    for no_answer in [NoAnswer::NotInScan, NoAnswer::TwoSpends, NoAnswer::NotSigned, NoAnswer::ScanIncomplete] {
        now.state.goes_on = GoesOn::NoAnswer(no_answer);
        let refused = Refusal::NoAnswer(no_answer);
        for (name, ask) in ALL {
            assert_eq!(ask(&now, &mut app).unwrap_err(), refused, "{name}");
        }
        assert_eq!(joins(&now, &mut app).unwrap_err(), refused);
        assert_eq!(frees(&now, &mut app, &[1; 36]).unwrap_err(), refused);
    }
    assert!(now.server.asked.borrow().is_empty());
    untouched(&app);
    // "No chain" is held against the coins.
    now.state = right;
    now.state.goes_on = GoesOn::NewChain(WhyNew::First);
    for (name, ask) in ALL {
        let why = ask(&now, &mut app);
        // The coin of the mailbox is on no chain, so it may leave.
        if name == "empty" {
            why.unwrap().discard(&mut app.book, keys(ANA)).unwrap();
        } else {
            assert!(matches!(why, Err(Refusal::Build(BuildError::ChainIsOpen(_)))), "{name}");
        }
        untouched(&app);
    }
}

/// The book cannot be written, before and after.
#[test]
fn without_the_disk_nothing_goes_out() {
    let (world, mut app) = with_mailbox_coin();
    let now = Now::of(&world, &mut app);
    for (name, ask) in ALL {
        let made = app.without_disk(|app| ask(&now, app));
        // An end reserves nothing, so the disk is asked when it is sent.
        assert_eq!(matches!(made, Err(Refusal::Store(StoreError::Disk(_)))), name != "end", "{name}");
        untouched(&app);
        let made = ask(&now, &mut app).unwrap();
        let failed = app.without_disk(|app| made.send(&mut app.book, keys(ANA)));
        assert!(matches!(failed, Err(StoreError::Disk(_))), "{name}");
        assert!(journal(&app).is_empty() && app.open_again().journal().is_empty(), "{name}");
        app.book = app.open_again();
        let made = ask(&now, &mut app).unwrap();
        assert_eq!(app.book.addresses().pending_change().count(), usize::from(name != "end"), "{name}");
        made.discard(&mut app.book, keys(ANA)).unwrap();
        untouched(&app);
    }
}

/// Whatever is held is late when anything else has gone out, also what shares no coin with it.
#[test]
fn what_is_held_does_not_go_out_after_another_send() {
    let write: Ask = |now, app| now.write(app, &public("a note"));
    let all = [ALL[0], ALL[1], ALL[2], ("write", write)];
    for (i, (_, held)) in all.iter().enumerate() {
        for (j, (_, first)) in all.iter().enumerate().filter(|(j, _)| *j != i || i == 0) {
            let (mut world, mut app) = with_mailbox_coin();
            let now = Now::of(&world, &mut app);
            let held = held(&now, &mut app).unwrap();
            let first = first(&now, &mut app).unwrap();
            let id = sends(&mut world, &mut app, first, None);
            is_too_late(&mut app, held);
            assert_eq!(journal(&app), [id], "{i} after {j}");
        }
    }
}

/// An earlier send that is not sure, and one that is lost and was not told.
#[test]
fn an_open_question_of_the_journal_comes_first() {
    let (mut world, mut app) = with_mailbox_coin();
    let one = Now::of(&world, &mut app).write(&mut app, &public("one")).unwrap();
    let bytes = one.send(&mut app.book, keys(ANA)).unwrap().into_bytes();
    let before = world.clone();
    let one = world.put(bytes, None);
    let now = Now::of(&world, &mut app);
    for (name, ask) in ALL {
        assert_eq!(ask(&now, &mut app).unwrap_err(), Refusal::Store(StoreError::Waits), "{name}");
    }
    app.book.give_up(keys(ANA), one).unwrap();
    let now = Now::of(&before, &mut app);
    for (name, ask) in &ALL[..2] {
        assert_eq!(ask(&now, &mut app).unwrap_err(), Refusal::Store(StoreError::TellFirst), "{name}");
    }
    // The end spends the coin of the lost one: only one of the two can be in a block.
    ends(&now, &mut app, &[]).unwrap().discard(&mut app.book, keys(ANA)).unwrap();
    app.book.told(keys(ANA), &[one]).unwrap();
    for (name, ask) in ALL {
        assert!(ask(&now, &mut app).is_ok(), "{name}");
    }
}

/// An end with a higher fee would pay less than the person confirmed.
#[test]
fn the_fee_of_an_end_is_not_raised() {
    let (mut world, mut app) = with_mailbox_coin();
    let made = ends(&Now::of(&world, &mut app), &mut app, &[]).unwrap();
    let id = sends(&mut world, &mut app, made, None);
    let why = Now::of(&world, &mut app).speed_up(&mut app, &id, 50_000).unwrap_err();
    assert_eq!(why, Refusal::Build(BuildError::NotReplaceable));
}

/// Coins, keys and scan of two notebooks.
#[test]
fn what_is_not_of_one_notebook_makes_nothing() {
    let (world, mut app) = with_mailbox_coin();
    let mut now = Now::of(&world, &mut app);
    now.scan = world.scan(BO);
    for (name, ask) in ALL {
        assert_eq!(ask(&now, &mut app).unwrap_err(), Refusal::OtherNotebook, "{name}");
    }
    untouched(&app);
}

// --- a coin that is paid to the notebook ---

/// The only coin is a stranger's change. It moves, and then it starts a chain.
#[test]
fn a_coin_that_starts_nothing_is_paid_to_the_notebook_first() {
    for at in [Some((150, 1)), None] {
        let (mut world, id) = change_of_a_stranger_at(1);
        world.is_at(&id, at);
        let mut app = App::new(ANA);
        let now = Now::of(&world, &mut app);
        let Err(Refusal::PayToNotebookFirst(coin)) = now.write(&mut app, &public("x")) else { panic!() };
        // An end asks for the same.
        assert_eq!(ends(&now, &mut app, &[]).unwrap_err(), Refusal::PayToNotebookFirst(coin));
        assert_eq!(joins(&now, &mut app).unwrap_err(), Refusal::PayToNotebookFirst(coin));
        untouched(&app);
        let made = frees(&now, &mut app, &coin.outpoint).unwrap();
        assert_eq!((made.after(), made.starts_chain()), (After::AskAgain, None));
        assert_eq!(made.input_waits(), at.is_none().then_some(InputWaits::OnOthers));
        assert_eq!(made.facts().leaving(), made.facts().fee());
        let fee = made.facts().fee().unwrap();
        adds_up(&made);
        // A second one, made from the same state, is late.
        let held = frees(&now, &mut app, &coin.outpoint).unwrap();
        let bytes = made.send(&mut app.book, keys(ANA)).unwrap().into_bytes();
        is_too_late(&mut app, held);
        let moved = world.put(bytes, at.map(|_| (TIP, 1)));
        app.book.answer(keys(ANA), &[(moved, Answer::Waiting)]).unwrap();
        assert_eq!(spent_by(&world, &moved), [coin.outpoint]);
        let index = app.book.journal()[0].change_index().unwrap();
        assert_eq!(paid_by(&world, &moved), [(script(ANA, CHANGE, index), coin.sats - fee)]);
        assert_eq!(classify(world.tx(&moved)), Class::Payment);
        let note = Now::of(&world, &mut app).write(&mut app, &public("x")).unwrap();
        assert_eq!(note.starts_chain(), Some(WhyNew::First));
        assert_eq!(split_outpoint(&note.facts().inputs()[0].outpoint).0, moved);
    }
}

/// On a mailbox a note asks to empty it, and an end asks for this.
#[test]
fn an_end_can_ask_for_a_coin_of_a_mailbox() {
    let (mut world, _) = change_of_a_stranger_at(0);
    let mut app = App::new(ANA);
    let now = Now::of(&world, &mut app);
    assert_eq!(now.write(&mut app, &public("x")).unwrap_err(), Refusal::EmptyMailboxFirst);
    let Err(Refusal::PayToNotebookFirst(coin)) = ends(&now, &mut app, &[]) else { panic!() };
    let made = frees(&now, &mut app, &coin.outpoint).unwrap();
    let moved = goes_out(&mut world, &mut app, made, None);
    // The end waits for it.
    let now = Now::of(&world, &mut app);
    let Err(Refusal::WaitForABlock(waits)) = ends(&now, &mut app, &[]) else { panic!() };
    assert_eq!(split_outpoint(&waits.outpoint).0, moved);
    world.is_at(&moved, Some((160, 1)));
    let made = ends(&Now::of(&world, &mut app), &mut app, &[]).unwrap();
    goes_out(&mut world, &mut app, made, None);
}

#[test]
fn only_the_coin_that_is_asked_for_is_paid_to_the_notebook() {
    let (world, mut app) = with_mailbox_coin();
    let now = Now::of(&world, &mut app);
    // Every coin of a notebook that needs none moved, the newest one of the chain too.
    for coin in all_coins(&now) {
        assert_eq!(frees(&now, &mut app, &coin.outpoint).unwrap_err(), Refusal::LookAgain);
    }
    let (world, _) = change_of_a_stranger_at(1);
    let mut app = App::new(ANA);
    let now = Now::of(&world, &mut app);
    assert_eq!(frees(&now, &mut app, &[7; 36]).unwrap_err(), Refusal::LookAgain);
    let coin = all_coins(&now)[0].outpoint;
    let high = now.with(&mut app, |w, book| pay_to_notebook(w, book, &coin, rate(9_999))).unwrap_err();
    assert_eq!(high, Refusal::Build(BuildError::NotEnoughMoney));
    untouched(&app);
}

// --- a higher fee ---

/// The fee and the size of a transaction of the world, by the bitcoin crate.
fn cost(world: &World, id: &Txid) -> (u64, u64) {
    check_with_bitcoin(world, &world.get(id).unwrap().raw)
}

/// What it asks for at least, and that it asks for it.
fn least_for(now: &Now, app: &mut App, id: &Txid) -> u64 {
    let Err(Refusal::FeeTooLow { least }) = now.speed_up(app, id, 1) else { panic!() };
    assert_eq!(now.speed_up(app, id, least - 1).unwrap_err(), Refusal::FeeTooLow { least });
    least
}

/// Raises the fee of `old` to `per_kvb`, sends it, and holds it against the old one: all coins of
/// it, and what nodes ask for by BIP-125.
fn raised(world: &mut World, app: &mut App, old: &Txid, per_kvb: u64) -> Txid {
    let (old_fee, _) = cost(world, old);
    let made = Now::of(world, app).speed_up(app, old, per_kvb).unwrap();
    assert_eq!((made.replaces(), made.starts_chain(), made.stays()), (Some(old), None, &Stays::default()));
    let new = goes_out(world, app, made, None);
    let (fee, size) = cost(world, &new);
    assert!(fee >= old_fee + size, "{old_fee} to {fee} for {size}");
    let (before, now) = (spent_by(world, old), spent_by(world, &new));
    assert!(before.iter().all(|coin| now.contains(coin)));
    // The server drops the old one.
    *world = world.without(old);
    new
}

/// What moves inside the notebook: the same coins to the same address, twice, and only the fee is
/// another one. A move that a note or an end asked for, the emptying step, and a payment of all.
#[test]
fn coins_that_moved_get_a_higher_fee() {
    let empty: Ask = |now, app| empties(now, app).map(next);
    let free: Ask = |now, app| {
        let coin = all_coins(now)[0].outpoint;
        frees(now, app, &coin)
    };
    for (which, ask) in [empty, free].into_iter().enumerate() {
        let (mut world, mut app) = match which {
            0 => with_mailbox_coin(),
            _ => (change_of_a_stranger_at(1).0, App::new(ANA)),
        };
        let made = ask(&Now::of(&world, &mut app), &mut app).unwrap();
        let mut old = goes_out(&mut world, &mut app, made, None);
        let goes_on = Now::of(&world, &mut app).state.goes_on;
        for more in [0, 7] {
            let least = least_for(&Now::of(&world, &mut app), &mut app, &old);
            let (fee, size) = cost(&world, &old);
            assert_eq!(least, (fee * 1_000).div_ceil(size) + 1_000);
            let (coins, paid) = (spent_by(&world, &old), paid_by(&world, &old));
            let now = Now::of(&world, &mut app);
            let made = now.speed_up(&mut app, &old, least + more).unwrap();
            assert_eq!(made.after(), After::AskAgain);
            made.discard(&mut app.book, keys(ANA)).unwrap();
            old = raised(&mut world, &mut app, &old, least + more);
            assert_eq!(spent_by(&world, &old), coins);
            let [(to, sats)] = paid_by(&world, &old).try_into().unwrap();
            assert!(to == paid[0].0 && sats < paid[0].1);
        }
        assert!(Now::of(&world, &mut app).state.goes_on == goes_on);
        // What is left has to pay for itself: 68 vB of the next transaction.
        let sats = paid_by(&world, &old)[0].1 + cost(&world, &old).0;
        let too_high = (sats * 1_000) / (110 + 68) + 1;
        let now = Now::of(&world, &mut app);
        let why = now.speed_up(&mut app, &old, too_high).unwrap_err();
        assert_eq!(why, Refusal::Build(BuildError::NotEnoughMoney));
        assert!(now.speed_up(&mut app, &old, too_high - 20).is_ok());
    }
}

/// The payee gets the same, once, and the change goes where it went.
#[test]
fn a_payment_from_other_coins_gets_a_higher_fee() {
    let (mut world, mut app, _) = with_card(true);
    let newest = world.newest(ANA);
    let made = pays(&Now::of(&world, &mut app), &mut app, &to(98_000)).unwrap();
    let old = goes_out(&mut world, &mut app, made, None);
    let (first, paid) = (spent_by(&world, &old), paid_by(&world, &old));
    let least = least_for(&Now::of(&world, &mut app), &mut app, &old);
    let one = raised(&mut world, &mut app, &old, least);
    assert_eq!(spent_by(&world, &one), first);
    let now_paid = paid_by(&world, &one);
    assert_eq!((&now_paid[0], &now_paid[1].0), (&paid[0], &paid[1].0));
    assert_eq!(classify(world.tx(&one)), Class::Payment);
    // More than the change has: another coin comes behind the first, and that is no new payment.
    let two = raised(&mut world, &mut app, &one, 20_000);
    assert_eq!((spent_by(&world, &two)[0], spent_by(&world, &two).len()), (first[0], 2));
    assert_eq!((&paid_by(&world, &two)[0], &paid_by(&world, &two)[1].0), (&paid[0], &paid[1].0));
    let state = app.sees(&world);
    assert_eq!(goes_on_at(&state), newest);
    // Only one of the three can be in a block. When it is final, nothing is left to be told.
    let block = [(two, Answer::InBlock { confirmations: 6 })];
    app.book.answer(keys(ANA), &block).unwrap();
    assert!(app.book.journal().is_empty() && app.book.lost().is_empty());
}

/// Money comes in while the payment waits. A payment that is planned again would take the larger
/// coin alone, and then both could get into blocks: the payee would be paid twice.
#[test]
fn a_higher_fee_cannot_pay_twice() {
    for with_record in [false, true] {
        let (mut world, mut app, _) = with_card(true);
        let sats = if with_record { 350_000 } else { 98_000 };
        let made = pays(&Now::of(&world, &mut app), &mut app, &to(sats)).unwrap();
        let old = goes_out(&mut world, &mut app, made, None);
        paid_at(&mut world, 9, &[(9, 900_000), (11, 800_000)], Some((TIP, 1)));
        let coins = spent_by(&world, &old);
        let new = raised(&mut world, &mut app, &old, 9_000);
        assert_eq!((spent_by(&world, &new), paid_by(&world, &new)[0].clone()), (coins, (stranger(), sats)));
    }
}

/// With the record: it stays a step, at the same input 0 and with the same record.
#[test]
fn a_payment_with_the_record_gets_a_higher_fee() {
    let (mut world, mut app, _) = with_card(true);
    sent(&mut world, &mut app, &public("one"), Some((201, 1)));
    let made = pays(&Now::of(&world, &mut app), &mut app, &to(350_000)).unwrap();
    let old = goes_out(&mut world, &mut app, made, None);
    let (coins, paid) = (spent_by(&world, &old), paid_by(&world, &old));
    let now = Now::of(&world, &mut app);
    let least = least_for(&now, &mut app, &old);
    let made = now.speed_up(&mut app, &old, least).unwrap();
    assert_eq!((made.after(), made.facts().what()), (After::ChainGoesOn, &What::Payment { keeps_chain: true }));
    made.discard(&mut app.book, keys(ANA)).unwrap();
    let new = raised(&mut world, &mut app, &old, least);
    let now_paid = paid_by(&world, &new);
    assert_eq!((spent_by(&world, &new), &now_paid[0], &now_paid[2]), (coins, &paid[0], &paid[2]));
    assert_eq!((&now_paid[1].0, now_paid.len()), (&paid[1].0, 3));
    assert_eq!(split_outpoint(&goes_on_at(&app.sees(&world))).0, new);
    // All coins are in it, so a fee above its change cannot be paid.
    let high = Now::of(&world, &mut app).speed_up(&mut app, &new, 200_000).unwrap_err();
    assert_eq!(high, Refusal::Build(BuildError::NotEnoughMoney));
}

/// A step is not replaced by what is no step (8.11), also when no card is known any more.
#[test]
fn a_payment_with_the_record_keeps_it() {
    let (mut world, mut app) = (World::new(), App::new(ANA));
    sent(&mut world, &mut app, &public("one"), Some((201, 1)));
    let mut now = Now::of(&world, &mut app);
    now.state.cards = CardList::NotKnown(CardsNotKnown::CannotName);
    let made = pays(&now, &mut app, &to(350_000)).unwrap();
    assert_eq!(made.after(), After::ChainGoesOn);
    let old = goes_out(&mut world, &mut app, made, None);
    let new = raised(&mut world, &mut app, &old, 9_000);
    assert!(matches!(classify(world.tx(&new)), Class::Step { note: Note::Payment, .. }));
}

/// The one that stopped the chain is made as if it had not: the newest coin is still input 0, and
/// it stays an ordinary payment.
#[test]
fn a_payment_that_stopped_the_chain_gets_a_higher_fee() {
    let (mut world, mut app) = (World::new(), App::new(ANA));
    let note = sent(&mut world, &mut app, &public("one"), Some((201, 1)));
    let made = pays(&Now::of(&world, &mut app), &mut app, &to(350_000)).unwrap();
    assert_eq!(made.after(), After::ChainStops);
    let old = goes_out(&mut world, &mut app, made, None);
    let now = Now::of(&world, &mut app);
    let made = now.speed_up(&mut app, &old, 9_000).unwrap();
    assert_eq!((made.after(), made.facts().what()), (After::ChainStops, &What::Payment { keeps_chain: false }));
    made.discard(&mut app.book, keys(ANA)).unwrap();
    let new = raised(&mut world, &mut app, &old, 9_000);
    assert_eq!(split_outpoint(&spent_by(&world, &new)[0]).0, note);
    assert_eq!(classify(world.tx(&new)), Class::Payment);
    assert!(app.sees(&world).goes_on == GoesOn::NewChain(WhyNew::Broken));
}

/// The other coins do for the payment and not for its higher fee: the newest one comes first, and
/// the record with it (4.6). The person sees that it is another kind now.
#[test]
fn a_higher_fee_can_take_the_newest_coin_with_the_record() {
    let start = || {
        let (mut world, mut app, _) = with_card(true);
        let made = pays(&Now::of(&world, &mut app), &mut app, &to(298_000)).unwrap();
        assert_eq!(made.after(), After::ChainAsBefore);
        let old = goes_out(&mut world, &mut app, made, None);
        (world, app, old)
    };
    let (mut world, mut app, old) = start();
    let newest = world.newest(ANA);
    let made = Now::of(&world, &mut app).speed_up(&mut app, &old, 9_000).unwrap();
    assert_eq!((made.after(), made.facts().what()), (After::ChainGoesOn, &What::Payment { keeps_chain: true }));
    made.discard(&mut app.book, keys(ANA)).unwrap();
    // Not while it waits: nodes do not have to take a replacement with a further waiting coin.
    let (mut waits, mut other, waiting) = start();
    sent(&mut waits, &mut other, &public("one"), None);
    let why = Now::of(&waits, &mut other).speed_up(&mut other, &waiting, 9_000).unwrap_err();
    assert_eq!(why, Refusal::Build(BuildError::NotEnoughMoney));

    let new = raised(&mut world, &mut app, &old, 9_000);
    assert_eq!((spent_by(&world, &new)[0], spent_by(&world, &new).len()), (newest, 4));
    assert_eq!(split_outpoint(&goes_on_at(&app.sees(&world))).0, new);
}

/// The first had no change, so its address was given back. The second one needs a coin more and
/// has a change: it takes an address of its own.
#[test]
fn a_higher_fee_can_bring_a_change() {
    let mut world = empty_world();
    let mut app = App::new(ANA);
    paid_at(&mut world, 9, &[(1, 100_000), (3, 50_000)], Some((150, 1)));
    let made = pays(&Now::of(&world, &mut app), &mut app, &to(100_000 - 220 - 100)).unwrap();
    let old = goes_out(&mut world, &mut app, made, None);
    assert_eq!((paid_by(&world, &old).len(), app.book.journal()[0].change_index()), (1, None));
    // Discarded, the address is free again.
    let free = app.book.addresses().next_change().unwrap();
    let made = Now::of(&world, &mut app).speed_up(&mut app, &old, 9_000).unwrap();
    assert_eq!(app.book.addresses().pending_change().count(), 1);
    made.discard(&mut app.book, keys(ANA)).unwrap();
    assert_eq!(app.book.addresses().next_change().unwrap(), free);
    let new = raised(&mut world, &mut app, &old, 9_000);
    let index = app.book.journal().last().unwrap().change_index().unwrap();
    assert_eq!(paid_by(&world, &new)[0], (stranger(), 100_000 - 320));
    assert_eq!((paid_by(&world, &new)[1].0.clone(), index), (script(ANA, CHANGE, free), free));
    assert_eq!(app.book.addresses().next_change().unwrap(), free + 1);
}

/// Without its change a payment is smaller, so a higher rate alone can be less than nodes ask for:
/// the old fee and as much again as the new size at the least rate.
#[test]
fn a_payment_that_loses_its_change_still_pays_enough_more() {
    let mut world = empty_world();
    let mut app = App::new(ANA);
    paid_at(&mut world, 9, &[(1, 10_000); 10], Some((150, 1)));
    // Ten coins and two outputs at 9 sats: 751 vB of 72-byte signatures.
    let change = 600;
    let at_9 = |now: &Now, app: &mut App, sats| now.with(app, |w, book| pay(w, book, &to(sats), rate(9)));
    let now = Now::of(&world, &mut app);
    let made = at_9(&now, &mut app, 90_500).unwrap();
    let had = made.facts().outputs()[1].sats;
    made.discard(&mut app.book, keys(ANA)).unwrap();
    let made = at_9(&now, &mut app, 90_500 + had - change).unwrap();
    assert_eq!((made.facts().inputs().len(), made.facts().outputs()[1].sats), (10, change));
    let old = goes_out(&mut world, &mut app, made, None);
    let (fee, _) = cost(&world, &old);
    let now = Now::of(&world, &mut app);
    let rate_alone = fee * 1_000 / (cost(&world, &old).1) + 1_001;
    // Every coin is in it: at this rate it could go out without its change, for 600 sats more.
    let Err(Refusal::FeeTooLow { least }) = now.speed_up(&mut app, &old, rate_alone) else { panic!() };
    assert!(least > rate_alone);
    assert_eq!(now.speed_up(&mut app, &old, least).unwrap_err(), Refusal::Build(BuildError::NotEnoughMoney));
    // With one coin more it goes at just that rate.
    paid_at(&mut world, 10, &[(3, 9_000)], Some((151, 1)));
    let new = raised(&mut world, &mut app, &old, least);
    assert_eq!(spent_by(&world, &new).len(), 11);
}

/// And once more after that: it is still a payment to the payee, and no move of all its coins to an
/// address of the notebook.
#[test]
fn a_payment_that_lost_its_change_is_raised_as_a_payment() {
    let mut world = empty_world();
    let mut app = App::new(ANA);
    paid_at(&mut world, 9, &[(1, 10_000); 10], Some((150, 1)));
    let now = Now::of(&world, &mut app);
    // Its change is some 1,240 sats: too little for the next rate, and enough for the higher fee.
    let sats = 92_000;
    let made = now.with(&mut app, |w, book| pay(w, book, &to(sats), rate(9))).unwrap();
    assert_eq!((made.facts().inputs().len(), made.facts().outputs().len()), (10, 2));
    let old = goes_out(&mut world, &mut app, made, None);
    let new = raised(&mut world, &mut app, &old, 10_900);
    assert_eq!(paid_by(&world, &new), [(stranger(), sats)]);
    assert_eq!(app.book.journal().last().unwrap().change_index(), None);
    paid_at(&mut world, 10, &[(3, 30_000)], Some((151, 1)));
    let last = raised(&mut world, &mut app, &new, 15_000);
    assert_eq!((paid_by(&world, &last)[0].clone(), classify(world.tx(&last))), ((stranger(), sats), Class::Payment));
}

/// What another transaction spends from stays, and so does what is in a block, what this device
/// did not send, and all but the last version.
#[test]
fn only_what_nothing_rests_on_gets_a_higher_fee() {
    let (mut world, mut app) = (World::new(), App::new(ANA));
    let made = pays(&Now::of(&world, &mut app), &mut app, &to(5_000)).unwrap();
    let paid = goes_out(&mut world, &mut app, made, None);
    let mut in_block = world.clone();
    in_block.is_at(&paid, Some((TIP, 1)));
    assert_eq!(Now::of(&in_block, &mut app).speed_up(&mut app, &paid, 9_000).unwrap_err(), Refusal::InABlock);
    let mut other = App::new(ANA);
    let why = Now::of(&world, &mut other).speed_up(&mut other, &paid, 9_000).unwrap_err();
    assert_eq!(why, Refusal::NotFromHere);

    // The server still has the first version too.
    let before = world.clone();
    let new = raised(&mut world, &mut app, &paid, 9_000);
    let mut both = before.clone();
    both.put(world.get(&new).unwrap().raw.clone(), None);
    let now = Now::of(&both, &mut app);
    assert_eq!(now.speed_up(&mut app, &paid, 50_000).unwrap_err(), Refusal::NotTheNewest);
    let again = now.speed_up(&mut app, &new, 50_000).unwrap();
    // A held one is late after another send, here as everywhere.
    let note = now.write(&mut app, &public("x")).unwrap();
    let id = sends(&mut world, &mut app, note, None);
    is_too_late(&mut app, again);
    // That note stands on the change of the payment, or beside it.
    let now = Now::of(&world, &mut app);
    let built_on_it = world.tx(&id).inputs().iter().any(|input| split_outpoint(&input.spends).0 == new);
    assert!(!built_on_it);
    assert!(now.speed_up(&mut app, &new, 50_000).is_ok());

    // Somebody uses the change of it.
    let (mut world, _) = change_of_a_stranger_at(1);
    let mut app = App::new(ANA);
    let now = Now::of(&world, &mut app);
    let made = frees(&now, &mut app, &all_coins(&now)[0].outpoint).unwrap();
    let moved = goes_out(&mut world, &mut app, made, None);
    sent(&mut world, &mut app, &public("x"), None);
    let why = Now::of(&world, &mut app).speed_up(&mut app, &moved, 9_000).unwrap_err();
    assert_eq!(why, Refusal::NotTheNewest);
}

/// The end waits for a payment that waits: a higher fee is the way out, and giving up is none as
/// long as the server has it.
#[test]
fn a_higher_fee_ends_the_wait_of_an_end() {
    let (mut world, mut app, _) = with_card(true);
    let made = pays(&Now::of(&world, &mut app), &mut app, &to(5_000)).unwrap();
    let old = goes_out(&mut world, &mut app, made, None);
    assert!(matches!(ends(&Now::of(&world, &mut app), &mut app, &[]), Err(Refusal::WaitForABlock(_))));
    assert_eq!(app.book.give_up(keys(ANA), old).unwrap_err(), StoreError::Refused("the server has had it"));
    let new = raised(&mut world, &mut app, &old, 9_000);
    world.is_at(&new, Some((TIP, 1)));
    app.book.answer(keys(ANA), &[(new, Answer::InBlock { confirmations: 1 })]).unwrap();
    let now = Now::of(&world, &mut app);
    let made = ends(&now, &mut app, &[]).unwrap();
    all_are_accounted_for(&now, &made, &[]);
    assert_eq!(*made.stays(), Stays::default());
}

/// A card is gone, and the owner was not told of it yet. A payment from the newest coin has no
/// record then. That breaks no chain that a contact follows: the newest coin is the one that the
/// card was recorded from, so only one of the two can be in a block, and what was written behind
/// the card would show that it is not gone.
#[test]
fn a_payment_after_a_card_is_gone_breaks_no_chain_of_a_contact() {
    for told in [false, true] {
        let mut world = World::new();
        let mut app = App::new(ANA);
        let one = world.public(ANA, Some((200, 1)), &[], "one");
        let origin = world.newest(ANA);
        let without = world.clone();
        let carrier = world.records(ANA, Some((TIP - 2, 1)), &card(ANA, 0, true), true);
        assert!(app.sees(&world).cards == CardList::MadeAgain);
        // With a note behind the card nothing is gone: the record is written.
        let mut after = world.clone();
        after.public(ANA, None, &[], "two");
        let state = app.sees(&after.without(&carrier));
        assert!(state.gone_cards.is_empty() && state.goes_on == GoesOn::NoAnswer(NoAnswer::ScanIncomplete));

        let now = Now::of(&without, &mut app);
        assert_eq!((now.state.gone_cards.len(), goes_on_at(&now.state)), (1, origin));
        if told {
            let seen = [now.state.gone_cards[0].card];
            app.book.told_of_cards(keys(ANA), &seen).unwrap();
        }
        let now = Now::of(&without, &mut app);
        assert!(!now.with(&mut app, |writer, book| writer.may_have_card(book)));
        let made = pays(&now, &mut app, &to(350_000)).unwrap();
        assert_eq!((made.after(), made.facts().inputs()[0].outpoint), (After::ChainStops, origin));
        assert_eq!(split_outpoint(&origin).0, one);
        // The card is there after all: the held payment is late, and was a rival of it.
        assert!(made.facts().inputs().iter().any(|input| input.outpoint == world.tx(&carrier).inputs()[0].spends));
        let state = app.sees(&world);
        assert_eq!((goes_on_at(&state), state.cards), (world.newest(ANA), CardList::MadeAgain));
        is_too_late(&mut app, made);
        // And from other coins the chain is not touched.
        let made = pays(&Now::of(&world, &mut app), &mut app, &to(5_000)).unwrap();
        assert_eq!(made.after(), After::ChainAsBefore);
        let made = pays(&Now::of(&world, &mut app), &mut app, &to(350_000)).unwrap();
        assert_eq!(made.after(), After::ChainGoesOn);
    }
}

// --- emptying mailboxes ---

/// The coins of the mailboxes up to the next card go to the notebook, and the others are named.
#[test]
fn mailboxes_are_emptied_before_the_next_card() {
    let (mut world, mut app, _) = with_card(true);
    // Cards 0 and 1 (the next one), then those of card 2 and of a card that is far away.
    let coins = [(0, 50_000), (2, 40_000), (2, 136), (4, 30_000), (40, 20_000)];
    paid_at(&mut world, 9, &coins, Some((150, 1)));
    paid_at(&mut world, 10, &[(0, 10_000), (0, 135)], None);
    let newest = world.newest(ANA);
    let now = Now::of(&world, &mut app);
    let all = sats_of(&all_coins(&now));
    let made = next(empties(&now, &mut app).unwrap());
    let named = [(136, "small"), (30_000, "later"), (20_000, "later"), (10_000, "waits"), (135, "small")];
    let named = BTreeSet::from(named);
    assert_eq!((why(made.stays()), made.stays().sats()), (named.clone(), 60_271));
    assert_eq!((made.after(), made.input_waits()), (After::ThenCard { more: 0 }, None));
    assert_eq!(made.facts().leaving(), made.facts().fee());
    let fee = made.facts().fee().unwrap();
    let id = goes_out(&mut world, &mut app, made, None);
    let index = app.book.journal()[0].change_index().unwrap();
    assert_eq!(paid_by(&world, &id), [(script(ANA, CHANGE, index), 90_000 - fee)]);
    assert_eq!(spent_by(&world, &id).len(), 2);

    let now = Now::of(&world, &mut app);
    assert_eq!(goes_on_at(&now.state), newest);
    assert_eq!(sats_of(&all_coins(&now)), all + 90_000 - fee);
    // The coins of the first one are on their way. They come back if it is dropped.
    let named = named.into_iter().chain([(50_000, "going"), (40_000, "going")]).collect();
    // Nothing more to move: the same coins are named, and no address is taken.
    let next_index = app.book.addresses().next_change().unwrap();
    assert_eq!(why(&nothing(empties(&now, &mut app).unwrap())), named);
    assert_eq!(app.book.addresses().pending_change().count(), 0);
    assert_eq!(app.book.addresses().next_change().unwrap(), next_index);
}

/// Without a chain too, as [`Refusal::EmptyMailboxFirst`] asks for it.
#[test]
fn a_notebook_with_mailbox_coins_only_can_be_emptied() {
    let mut world = empty_world();
    paid_at(&mut world, 9, &[(0, 50_000)], Some((150, 1)));
    let mut app = App::new(ANA);
    let now = Now::of(&world, &mut app);
    assert_eq!(now.write(&mut app, &public("x")).unwrap_err(), Refusal::EmptyMailboxFirst);
    let made = next(empties(&now, &mut app).unwrap());
    goes_out(&mut world, &mut app, made, None);
    assert!(Now::of(&world, &mut app).write(&mut app, &public("x")).is_ok());

    let mut app = App::new(ANA);
    assert_eq!(empties(&Now::of(&empty_world(), &mut app), &mut app).unwrap_err(), Refusal::NoCoin);
}

/// Another wallet put the newest coin on a mailbox. Moving it would break the chain.
#[test]
fn the_newest_coin_is_not_emptied_with_a_mailbox() {
    let mut world = World::new();
    let id = world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    world.made_wrong(ANA, &id, |tx| tx.output[0].script_pubkey = script(ANA, RECEIVE, 0).into());
    let mut app = App::new(ANA);
    let now = Now::of(&world, &mut app);
    let newest = goes_on_at(&now.state);
    assert_eq!(empties(&now, &mut app).unwrap_err(), Refusal::Build(BuildError::NewestCoin(newest)));
    untouched(&app);
}

#[test]
fn after_the_last_card_mailboxes_are_emptied_by_the_end_only() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 255, true), true);
    paid_at(&mut world, 9, &[(0, 50_000)], Some((150, 1)));
    let mut app = App::new(ANA);
    let now = Now::of(&world, &mut app);
    assert_eq!(empties(&now, &mut app).unwrap_err(), Refusal::NoMoreCards);
    let made = ends(&now, &mut app, &[]).unwrap();
    assert_eq!(made.facts().inputs().len(), 5);
}

/// An address behind that of the last card, by another wallet with the phrase.
#[test]
fn a_mailbox_of_no_card_is_named_as_such() {
    let (mut world, mut app, _) = with_card(true);
    // The search goes that far only behind used addresses without a large gap.
    let used: Vec<_> = (0..25).map(|i| (20 * i + 19, 1_000)).chain([(510, 7_000), (512, 8_000)]).collect();
    paid_at(&mut world, 9, &used, Some((150, 1)));
    let now = Now::of(&world, &mut app);
    assert_eq!(why(&nothing(empties(&now, &mut app).unwrap())), BTreeSet::from([(7_000, "later"), (8_000, "end")]));
}

// --- the end ---

/// All that is there goes where the person said, and what stays is named.
#[test]
fn an_end_sends_all_and_names_what_stays() {
    let (mut world, mut app, _) = with_card(true);
    // Mailboxes of this, of the next and of a later card.
    paid_at(&mut world, 9, &[(0, 50_000), (2, 40_000), (40, 30_000), (9, 136), (4, 137)], Some((150, 1)));
    paid_at(&mut world, 10, &[(11, 20_000), (0, 10_000), (13, 100)], None);
    let newest = world.newest(ANA);
    let now = Now::of(&world, &mut app);
    let all = all_coins(&now);
    let payouts = [to(10_000), Paid { script: card(BO, 0, true).card().mailbox_script(), sats: 600 }];
    let made = ends(&now, &mut app, &payouts).unwrap();
    assert_eq!((made.after(), made.input_waits(), made.starts_chain()), (After::Ended, None, None));
    assert_eq!(*made.facts().what(), What::End);
    let named = BTreeSet::from([(136, "small"), (20_000, "waits"), (10_000, "waits"), (100, "small")]);
    assert_eq!((why(made.stays()), made.stays().sats()), (named, 30_236));
    all_are_accounted_for(&now, &made, &[]);
    let spent: u64 = made.facts().inputs().iter().map(|input| input.sats.unwrap()).sum();
    assert_eq!(made.facts().inputs()[0].outpoint, newest);
    assert_eq!(spent + made.stays().sats(), sats_of(&all));

    let fee = made.facts().fee().unwrap();
    assert_eq!(made.facts().leaving(), Some(spent));
    let id = goes_out(&mut world, &mut app, made, None);
    let mut paid = paid_by(&world, &id);
    assert_eq!(paid.pop().unwrap().1, 0);
    let rest = (elsewhere(), spent - 10_600 - fee);
    assert_eq!(paid, [(stranger(), 10_000), (payouts[1].script.clone(), 600), rest]);
    assert_eq!(classify(world.tx(&id)), Class::End { note: Note::End });
    assert_eq!((app.book.journal()[0].change_index(), journal(&app)), (None, vec![id]));
    let state = app.sees(&world);
    assert!(state.goes_on == GoesOn::NewChain(WhyNew::Ended));
    assert_eq!(state.latest.unwrap().stands, Stands::Ended);
}

/// The newest coin may wait, because the end is right behind it. Another own coin may not.
#[test]
fn an_end_waits_for_own_coins_but_the_newest() {
    let (mut world, mut app, _) = with_card(true);
    sent(&mut world, &mut app, &public("one"), None);
    let made = ends(&Now::of(&world, &mut app), &mut app, &[]).unwrap();
    assert_eq!(made.input_waits(), Some(InputWaits::OnOwn));
    made.discard(&mut app.book, keys(ANA)).unwrap();

    let made = pays(&Now::of(&world, &mut app), &mut app, &to(5_000)).unwrap();
    let paid = goes_out(&mut world, &mut app, made, None);
    let now = Now::of(&world, &mut app);
    let Err(Refusal::WaitForABlock(coin)) = ends(&now, &mut app, &[]) else { panic!() };
    assert_eq!((split_outpoint(&coin.outpoint).0, coin.confirmed), (paid, false));
    // Nothing to join, and still the end says itself that it waits. The coins that the payment
    // spends are named, that of the note before it is not: the end is behind that one.
    let going = nothing(joins(&now, &mut app).unwrap());
    let coins: Vec<_> = going.coins().iter().map(|(coin, why)| (coin.outpoint, *why)).collect();
    assert_eq!(coins, [(spent_by(&world, &paid)[0], WhyStays::BeingSpent)]);
    assert_eq!(going.sats(), 0);
    assert_eq!(app.book.addresses().pending_change().count(), 0);

    // Its block comes.
    let mut there = world.clone();
    there.is_at(&paid, Some((TIP, 1)));
    let answer = |app: &mut App| {
        app.book.answer(keys(ANA), &[(paid, Answer::InBlock { confirmations: 1 })]).unwrap();
        ends(&Now::of(&there, app), app, &[])
    };
    assert!(answer(&mut app).is_ok());

    // It never comes: the server dropped it. The person gives it up and is told, and the end goes.
    let gone = world.without(&paid);
    app.book = app.open_again();
    let first = journal(&app)[0];
    app.book.answer(keys(ANA), &[(first, Answer::Waiting), (paid, Answer::NotKnown)]).unwrap();
    let refused = ends(&Now::of(&gone, &mut app), &mut app, &[]).unwrap_err();
    assert_eq!(refused, Refusal::NoAnswer(NoAnswer::NotInScan));
    app.book.give_up(keys(ANA), paid).unwrap();
    app.book.told(keys(ANA), &[paid]).unwrap();
    let made = ends(&Now::of(&gone, &mut app), &mut app, &[]).unwrap();
    assert_eq!(made.facts().inputs().len(), 4);
}

/// A payment without a change waits, and one that another wallet with the phrase made. Neither
/// leaves a coin that the end could wait for, and both can be dropped after it.
#[test]
fn an_end_and_a_join_name_what_a_waiting_transaction_spends() {
    let (mut world, mut app, _) = with_card(true);
    paid_at(&mut world, 9, &[(0, 50_000), (9, 40_000)], Some((150, 1)));
    let now = Now::of(&world, &mut app);
    let largest = all_coins(&now).into_iter().max_by_key(|coin| coin.sats).unwrap();
    let made = pays(&now, &mut app, &to(largest.sats - 220)).unwrap();
    assert_eq!(made.facts().outputs().len(), 1);
    let paid = goes_out(&mut world, &mut app, made, None);
    assert_eq!(spent_by(&world, &paid), [largest.outpoint]);
    // The other wallet sends the coins of the mailbox and of the top-up away.
    let theirs = |world: &mut World, index: u32, sats: u64| {
        let of_9 = world.txs.iter().find(|t| t.tx.outputs().iter().any(|o| o.value == sats)).unwrap().tx.clone();
        let vout = of_9.outputs().iter().position(|o| o.value == sats).unwrap();
        let place = Place { chain: 0, index };
        let coin = Coin { outpoint: of_9.outpoint(vout).unwrap(), sats, place, confirmed: true };
        world.sides[ANA].coins.push(coin);
        let id = world.moves(ANA, None, &coin.outpoint);
        world.made_wrong(ANA, &id, |tx| tx.output[0].script_pubkey = stranger().into());
        coin
    };
    let mailbox = theirs(&mut world, 0, 50_000);
    let top_up = theirs(&mut world, 9, 40_000);

    let now = Now::of(&world, &mut app);
    let made = ends(&now, &mut app, &[]).unwrap();
    let named: BTreeSet<_> = made.stays().coins().iter().map(|(coin, why)| (coin.outpoint, *why as u8)).collect();
    let going = WhyStays::BeingSpent as u8;
    let all = [largest.outpoint, mailbox.outpoint, top_up.outpoint];
    assert_eq!(named, all.iter().map(|coin| (*coin, going)).collect());
    assert_eq!(made.stays().sats(), 0);
    all_are_accounted_for(&now, &made, &[]);
    assert_eq!(nothing(joins(&now, &mut app).unwrap()), *made.stays());
    // The emptying step names that of the mailbox alone.
    let empty = nothing(empties(&now, &mut app).unwrap());
    assert_eq!(why(&empty), BTreeSet::from([(50_000, "going")]));

    // They are dropped after the end: just these coins are back.
    let before = world.clone();
    goes_out(&mut world, &mut app, made, Some((TIP, 1)));
    for t in before.txs.iter().filter(|t| t.at.is_none()) {
        world = world.without(&t.tx.txid());
    }
    let back: BTreeSet<_> = world.scan(ANA).coins.iter().map(|found| found.coin.outpoint).collect();
    assert_eq!(back, BTreeSet::from(all));
}

/// What waits behind the end is in a block when the end is, so its coins cannot come back. And a
/// payment that this app replaced spends nothing.
#[test]
fn an_end_does_not_name_what_cannot_come_back() {
    let (mut world, mut app, _) = with_card(true);
    let before = world.newest(ANA);
    sent(&mut world, &mut app, &public("one"), None);
    let now = Now::of(&world, &mut app);
    let made = ends(&now, &mut app, &[]).unwrap();
    assert_eq!(*made.stays(), Stays::default());
    all_are_accounted_for(&now, &made, &[before]);
    made.discard(&mut app.book, keys(ANA)).unwrap();
    // One step further back.
    let first = goes_on_at(&now.state);
    sent(&mut world, &mut app, &public("two"), None);
    let now = Now::of(&world, &mut app);
    let made = ends(&now, &mut app, &[]).unwrap();
    assert_eq!(*made.stays(), Stays::default());
    all_are_accounted_for(&now, &made, &[before, first]);
}

/// Another wallet's transaction can never get into a block, because one of its two coins went with
/// another one. The other coin is free: it goes with the end and is not named.
#[test]
fn a_coin_of_a_transaction_that_lost_goes_with_the_end() {
    let (mut world, mut app, _) = with_card(true);
    let [one, two] = [world.sides[ANA].coins[1], world.sides[ANA].coins[2]];
    let both = world.moves(ANA, None, &one.outpoint);
    world.made_wrong(ANA, &both, |tx| {
        let mut input = tx.input[0].clone();
        input.previous_output = bitcoin::consensus::deserialize(&two.outpoint).unwrap();
        tx.input.push(input);
        tx.output[0].script_pubkey = stranger().into();
    });
    let now = Now::of(&world, &mut app);
    let made = ends(&now, &mut app, &[]).unwrap();
    assert_eq!(why(made.stays()).len(), 2);
    made.discard(&mut app.book, keys(ANA)).unwrap();

    world.sides[ANA].coins.push(two);
    let won = world.moves(ANA, Some((TIP, 1)), &two.outpoint);
    world.made_wrong(ANA, &won, |tx| tx.output[0].script_pubkey = stranger().into());
    let now = Now::of(&world, &mut app);
    let made = ends(&now, &mut app, &[]).unwrap();
    assert_eq!(*made.stays(), Stays::default());
    all_are_accounted_for(&now, &made, &[]);
    assert!(made.facts().inputs().iter().any(|input| input.outpoint == one.outpoint));
}

/// Room for 1,000 coins, and joining does not pay: those that stay are in blocks and large enough.
#[test]
fn coins_beyond_the_limit_are_named_as_such() {
    let (mut world, mut app, _) = with_card(true);
    // One coin is left, the newest one. A large one would make a join pay.
    let made = pays(&Now::of(&world, &mut app), &mut app, &to(350_000)).unwrap();
    goes_out(&mut world, &mut app, made, Some((TIP, 1)));
    // At 9 sats a coin costs 612. A join of 1,000 would leave 1,000 less 44 vB: less than it costs.
    paid_at(&mut world, 9, &[(9, 613); 1_001], Some((150, 1)));
    paid_at(&mut world, 10, &[(11, 612)], Some((150, 2)));
    let now = Now::of(&world, &mut app);
    let made = now.with(&mut app, |w, book| end(w, book, &[], &elsewhere(), rate(9))).unwrap();
    assert_eq!(made.facts().inputs().len(), 1_000);
    // One place is that of the newest coin.
    let many = made.stays().coins().iter().filter(|(_, why)| *why == WhyStays::TooMany).count();
    assert_eq!((many, made.stays().coins().len()), (2, 3));
    assert_eq!(why(made.stays()), BTreeSet::from([(613, "many"), (612, "small")]));
    all_are_accounted_for(&now, &made, &[]);
    let joins = now.with(&mut app, |w, book| join_before_end(w, book, rate(9))).unwrap();
    assert_eq!(nothing(joins), *made.stays());

    // The emptying step has no such limit: what stays there would leave too little.
    paid_at(&mut world, 11, &[(0, 137)], Some((150, 3)));
    let now = Now::of(&world, &mut app);
    assert_eq!(why(&nothing(empties(&now, &mut app).unwrap())), BTreeSet::from([(137, "small")]));
}

/// The only coin waits on somebody else, who can still take it back.
#[test]
fn an_end_from_a_payment_that_waits_is_a_warning() {
    let mut world = empty_world();
    paid_by_a_stranger(&mut world, None);
    let mut app = App::new(ANA);
    let made = ends(&Now::of(&world, &mut app), &mut app, &[]).unwrap();
    assert_eq!((made.input_waits(), made.after()), (Some(InputWaits::OnOthers), After::Ended));
}

/// A quick look can lack a coin, and then nobody names it.
#[test]
fn an_end_needs_a_search_of_the_whole_notebook() {
    let (world, mut app, _) = with_card(true);
    let mut now = Now::of(&world, &mut app);
    now.scan = world.quick(ANA, &now.scan);
    assert_eq!(ends(&now, &mut app, &[]).unwrap_err(), Refusal::SearchFirst);
    // The others do without.
    assert!(pays(&now, &mut app, &to(5_000)).is_ok());
}

/// A server gives a spend of a coin with a signature that is not right. The coin is in no list of
/// coins, so it would stay without a word.
#[test]
fn a_coin_whose_spend_is_in_doubt_stops_what_names_all_coins() {
    let (mut world, mut app) = with_mailbox_coin();
    let mut theirs = world.clone();
    let id = world.txs.last().unwrap().tx.txid();
    let coin = Coin {
        outpoint: world.tx(&id).outpoint(0).unwrap(),
        sats: 50_000,
        place: Place { chain: 0, index: 0 },
        confirmed: true,
    };
    theirs.sides[ANA].coins.push(coin);
    let spender = theirs.moves(ANA, None, &coin.outpoint);
    let mut tx: bitcoin::Transaction = bitcoin::consensus::deserialize(&theirs.get(&spender).unwrap().raw).unwrap();
    tx.input[0].witness.clear();
    world.put(bitcoin::consensus::serialize(&tx), None);
    let now = Now::of(&world, &mut app);
    assert!(matches!(now.state.goes_on, GoesOn::At(_)));
    let in_doubt = Refusal::NoAnswer(NoAnswer::NotSigned);
    assert_eq!(ends(&now, &mut app, &[]).unwrap_err(), in_doubt);
    assert_eq!(joins(&now, &mut app).unwrap_err(), in_doubt);
    assert_eq!(empties(&now, &mut app).unwrap_err(), in_doubt);
    // A payment only does not use it.
    assert!(pays(&now, &mut app, &to(5_000)).is_ok());
}

#[test]
fn an_end_that_cannot_be_made_is_refused() {
    let (world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let all = sats_of(&all_coins(&now));
    let build = Refusal::Build;
    let too_little = |recipient| Refusal::TooLittle { recipient, least: 294 };
    assert_eq!(ends(&now, &mut app, &[to(5_000), to(293)]).unwrap_err(), too_little(1));
    assert_eq!(ends(&now, &mut app, &[to(all)]).unwrap_err(), build(BuildError::NotEnoughMoney));
    assert_eq!(ends(&now, &mut app, &[to(u64::MAX), to(u64::MAX)]).unwrap_err(), build(BuildError::Amounts));
    // The rest is below what nodes relay to its address. It is never given to the fee.
    let made = ends(&now, &mut app, &[to(5_000)]).unwrap();
    let rest = made.facts().outputs()[1].sats;
    let least = dust_limit(&elsewhere());
    let made = ends(&now, &mut app, &[to(5_000 + rest - least)]).unwrap();
    assert_eq!(made.facts().outputs()[1].sats, least);
    let why = ends(&now, &mut app, &[to(5_000 + rest - least + 1)]).unwrap_err();
    assert_eq!(why, build(BuildError::NotEnoughMoney));
    let nowhere = now.with(&mut app, |w, book| end(w, book, &[], &[], rate(2))).unwrap_err();
    assert_eq!(nowhere, build(BuildError::Recipient));
    let high = now.with(&mut app, |w, book| end(w, book, &[], &elsewhere(), rate(9_999))).unwrap_err();
    assert_eq!(high, build(BuildError::NotEnoughMoney));
    untouched(&app);
    let mut app = App::new(ANA);
    let now = Now::of(&empty_world(), &mut app);
    assert_eq!(ends(&now, &mut app, &[]).unwrap_err(), Refusal::NoCoin);
    assert_eq!(joins(&now, &mut app).unwrap_err(), Refusal::NoCoin);
}

/// After an end the notebook can go on, and what came in meanwhile is there.
#[test]
fn a_notebook_can_start_again_after_its_end() {
    let (mut world, mut app, _) = with_card(true);
    let made = ends(&Now::of(&world, &mut app), &mut app, &[]).unwrap();
    goes_out(&mut world, &mut app, made, Some((300, 1)));
    let nothing_there = Now::of(&world, &mut app);
    assert_eq!(ends(&nothing_there, &mut app, &[]).unwrap_err(), Refusal::NoCoin);
    paid_at(&mut world, 9, &[(11, 50_000)], Some((301, 1)));
    let note = Now::of(&world, &mut app).write(&mut app, &NewNote::Public { text: "again", to: &[] }).unwrap();
    assert_eq!(note.starts_chain(), Some(WhyNew::Ended));
}

// --- more coins than one transaction takes ---

/// Of 1,001 small coins on a mailbox: two transactions empty it, or one join makes room for the end.
#[test]
fn many_coins_take_several_transactions() {
    let (mut world, mut app, _) = with_card(true);
    paid_at(&mut world, 9, &[(0, 2_000); 1_001], Some((150, 1)));
    let newest = world.newest(ANA);
    let now = Now::of(&world, &mut app);
    let all = all_coins(&now);
    let made = next(empties(&now, &mut app).unwrap());
    assert_eq!((made.after(), made.facts().inputs().len()), (After::ThenCard { more: 1 }, 1_000));
    assert_eq!(*made.stays(), Stays::default());
    adds_up(&made);
    made.discard(&mut app.book, keys(ANA)).unwrap();

    assert_eq!(ends(&now, &mut app, &[]).unwrap_err(), Refusal::JoinFirst);
    let made = next(joins(&now, &mut app).unwrap());
    assert_eq!((made.after(), made.facts().inputs().len()), (After::ThenEnd { more: 0 }, 1_000));
    assert_eq!(*made.stays(), Stays::default());
    assert!(made.facts().inputs().iter().all(|input| input.outpoint != newest));
    let roles: Vec<_> = made.facts().outputs().iter().map(|output| output.role.clone()).collect();
    assert_eq!((roles, made.facts().leaving()), (vec![Role::Change], made.facts().fee()));
    let mut fees = made.facts().fee().unwrap();
    // A held join is late as well.
    let note = now.write(&mut app, &public("x")).unwrap();
    let id = sends(&mut world.clone(), &mut app, note, None);
    is_too_late(&mut app, made);
    app.book.give_up(keys(ANA), id).unwrap_err();
    app.book = app.open_again();
    app.book.answer(keys(ANA), &[(id, Answer::NotKnown)]).unwrap();
    app.book.give_up(keys(ANA), id).unwrap();
    app.book.told(keys(ANA), &[id]).unwrap();
    let made = next(joins(&Now::of(&world, &mut app), &mut app).unwrap());
    let joined = goes_out_beside(&mut world, &mut app, made, None, &[id]);

    let now = Now::of(&world, &mut app);
    assert_eq!(goes_on_at(&now.state), newest);
    let going = nothing(joins(&now, &mut app).unwrap());
    assert_eq!((going.coins().len(), going.sats()), (1_000, 0));
    assert!(going.coins().iter().all(|(_, why)| *why == WhyStays::BeingSpent));
    let Err(Refusal::WaitForABlock(coin)) = ends(&now, &mut app, &[]) else { panic!() };
    assert_eq!(split_outpoint(&coin.outpoint).0, joined);
    world.is_at(&joined, Some((TIP, 1)));
    let made = ends(&Now::of(&world, &mut app), &mut app, &[]).unwrap();
    assert_eq!((made.stays(), made.facts().inputs()[0].outpoint), (&Stays::default(), newest));
    fees += made.facts().fee().unwrap();
    let id = goes_out(&mut world, &mut app, made, None);
    // From the first coin to the last address nothing is missing but the fees.
    assert_eq!(paid_by(&world, &id)[0], (elsewhere(), sats_of(&all) - fees));
}

/// A held join is late after every other send, and everything held is late after a join.
#[test]
fn a_held_join_does_not_go_out_after_another_send() {
    let (mut world, app, _) = with_card(true);
    paid_at(&mut world, 9, &[(0, 2_000); 1_001], Some((150, 1)));
    drop(app);
    let join: Ask = |now, app| joins(now, app).map(next);
    let write: Ask = |now, app| now.write(app, &public("a note"));
    for (held, first) in [(join, join), (join, ALL[0].1), (join, ALL[1].1), (join, write), (ALL[0].1, join), (write, join)] {
        let (mut world, mut app) = (world.clone(), App::new(ANA));
        let now = Now::of(&world, &mut app);
        let held = held(&now, &mut app).unwrap();
        let first = first(&now, &mut app).unwrap();
        let id = sends(&mut world, &mut app, first, None);
        is_too_late(&mut app, held);
        assert_eq!(journal(&app), [id]);
    }
}

/// The fee of a join is raised as that of the other moves: all of its 1,000 coins, no other one.
#[test]
fn a_join_gets_a_higher_fee() {
    let (mut world, mut app, _) = with_card(true);
    paid_at(&mut world, 9, &[(0, 2_000); 1_001], Some((150, 1)));
    let made = next(joins(&Now::of(&world, &mut app), &mut app).unwrap());
    let old = goes_out(&mut world, &mut app, made, None);
    // A larger coin comes in meanwhile. A join that is planned again would take it.
    paid_at(&mut world, 10, &[(11, 50_000)], Some((TIP, 1)));
    let (coins, paid) = (spent_by(&world, &old), paid_by(&world, &old));
    let new = raised(&mut world, &mut app, &old, 4_000);
    assert_eq!((spent_by(&world, &new), paid_by(&world, &new).len()), (coins, 1));
    assert_eq!(paid_by(&world, &new)[0].0, paid[0].0);
    let Err(Refusal::WaitForABlock(coin)) = ends(&Now::of(&world, &mut app), &mut app, &[]) else { panic!() };
    assert_eq!(split_outpoint(&coin.outpoint).0, new);
}

/// The bytes are held against what was meant, here as for a note.
#[test]
fn bytes_that_are_not_what_was_meant_are_not_given_out() {
    let (world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let newest = goes_on_at(&now.state);
    let coins = all_coins(&now);
    let newest = *coins.iter().find(|coin| coin.outpoint == newest).unwrap();
    let other = *coins.iter().find(|coin| coin.outpoint != newest.outpoint).unwrap();
    let mut reads = |coin: Coin, to: Vec<u8>| now.with(&mut app, |from, book| {
        let built = move_one(coin, to, rate(2), TIP).unwrap();
        let finishing = Finishing {
            from,
            chain: OpenChain::At(newest.outpoint),
            coins: &coins,
            cards: Cards::Next(1),
            tip: Some(TIP),
            fee_rate: rate(2),
        };
        let mut known = Known::new(from, book);
        read(&finishing, book, &mut known, &built, &INSIDE, Some(5))
    });
    let own = || script(ANA, CHANGE, 5);
    assert!(reads(other, own()).is_ok());
    // The builder takes any coin, and the newest one would break the chain.
    let why = reads(newest, own()).unwrap_err();
    assert_eq!(why, Refusal::NotWhatWasMeant(vec![crate::notebook_confirm::Problem::NewestCoin]));
    // It takes any address as well, and this one is not of the notebook.
    let why = reads(other, stranger());
    assert!(matches!(why, Err(Refusal::NotWhatWasMeant(_) | Refusal::NotSigned)), "{why:?}");
}

// --- before it is asked for ---

/// The page says before what the signed bytes say later, and asking for it leaves nothing.
#[test]
fn an_estimate_is_what_the_bytes_say_and_leaves_nothing() {
    let (mut world, mut app, _) = with_card(true);
    paid_at(&mut world, 9, &[(0, 50_000), (2, 40_000), (2, 136), (4, 30_000)], Some((150, 1)));
    let now = Now::of(&world, &mut app);
    let (moment, next_index) = (app.book.moment(), app.book.addresses().next_change().unwrap());

    let end = now.with(&mut app, |w, book| estimate_end(w, book, &elsewhere(), rate(2))).unwrap();
    let step = now.with(&mut app, |w, book| estimate_emptying(w, book, rate(2))).unwrap();
    assert!(app.book.moment() == moment && app.book.journal().is_empty());
    assert_eq!(app.book.addresses().pending_change().count(), 0);
    assert_eq!(app.book.addresses().next_change().unwrap(), next_index);

    let same = |said: &Estimate, made: &Prepared| {
        let facts = made.facts();
        let spent: Vec<_> = facts.inputs().iter().map(|input| (input.outpoint, input.sats.unwrap())).collect();
        assert_eq!(said.spends.iter().map(|coin| (coin.outpoint, coin.sats)).collect::<Vec<_>>(), spent);
        let paid: Vec<_> = facts.outputs().iter().filter(|o| !matches!(o.role, Role::Data { .. })).map(|o| o.sats).collect();
        assert_eq!(said.spent(), said.fee + said.arrives);
        assert_eq!((said.fee, vec![said.arrives], &said.stays), (facts.fee().unwrap(), paid, made.stays()));
    };
    same(&end, &ends(&now, &mut app, &[]).unwrap());
    let made = next(empties(&now, &mut app).unwrap());
    assert_eq!((step.more, made.after()), (0, After::ThenCard { more: 0 }));
    same(&step, &made);
    made.discard(&mut app.book, keys(ANA)).unwrap();

    // Nothing to move: only what stays, as the step itself says it.
    let (mut world, mut app, _) = with_card(true);
    paid_at(&mut world, 9, &[(0, 136)], Some((150, 1)));
    let now = Now::of(&world, &mut app);
    let step = now.with(&mut app, |w, book| estimate_emptying(w, book, rate(2))).unwrap();
    let stays = nothing(empties(&now, &mut app).unwrap());
    assert_eq!(step, Estimate { stays, ..Estimate::default() });
    assert_eq!(why(&step.stays), [(136, "small")].into());
    assert_eq!((step.stays.of(|why| why == WhyStays::TooSmall), step.stays.of(|why| why == WhyStays::BeingSpent)), ((1, 136), (0, 0)));

    // The refusals are those of the end.
    let mut now = now;
    now.scan = world.quick(ANA, &now.scan);
    let why = now.with(&mut app, |w, book| estimate_end(w, book, &elsewhere(), rate(2))).unwrap_err();
    assert_eq!(why, Refusal::SearchFirst);
}

/// The bitcoin would be in the notebook that was closed by it.
#[test]
fn an_end_does_not_pay_its_own_notebook() {
    let (world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    // A top-up, a change address, one that was not given yet, and mailboxes near and far away.
    for (chain, index) in [(RECEIVE, 1), (CHANGE, 0), (CHANGE, 7), (RECEIVE, 0), (RECEIVE, 510)] {
        let own = script(ANA, chain, index);
        assert!(app.book.gives(&own));
        assert_eq!(keys(ANA).notebook().is_mailbox(&own), chain == RECEIVE && index % 2 == 0);
        let refused = Err(Refusal::Build(BuildError::Recipient));
        assert_eq!(now.with(&mut app, |w, book| end(w, book, &[], &own, rate(2))).map(drop), refused);
        assert_eq!(now.with(&mut app, |w, book| estimate_end(w, book, &own, rate(2))).map(drop), refused);
        let to = [Paid { script: own, sats: 1_000 }];
        assert_eq!(now.with(&mut app, |w, book| end(w, book, &to, &elsewhere(), rate(2))).map(drop), refused);
    }
    assert!(!app.book.gives(&elsewhere()) && !app.book.gives(&script(BO, RECEIVE, 1)));
    untouched(&app);
}
