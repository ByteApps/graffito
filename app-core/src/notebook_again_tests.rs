use super::super::tests::*;
use super::*;
use crate::notebook_state::tests::*;
use crate::notebook_store::{Answer, StoreError};

fn again(now: &Now, app: &mut App, note: &Txid, per_kvb: u64) -> Result<Prepared, Refusal> {
    now.with(app, |writer, book| send_again(writer, book, note, FeeRate::per_kvb(per_kvb).unwrap()))
}

/// Saved in the book, and no server ever says that it has it.
fn unsure(app: &mut App, note: Prepared) -> (Txid, Vec<u8>) {
    let raw = note.send(&mut app.book, keys(app.n)).unwrap().into_bytes();
    (ParsedTx::parse(&raw).unwrap().txid(), raw)
}

fn four<'a>(to_bo: &'a [To<'a>], paid: &'a [Paid]) -> [NewNote<'a>; 4] {
    let locked = NewNote::Private { text: SECRET, to: to_bo, password: PASSWORD, introduce: false };
    [NewNote::Public { text: "for all", to: paid }, myself(SECRET), private(SECRET, to_bo), locked]
}

/// Every kind, three times: each version spends all coins of the ones before, so that one of them
/// all can be in a block, and nothing else of it changes.
#[test]
fn an_unsure_note_goes_again_from_the_same_coins() {
    let bo = card(BO, 0, true);
    let (to_bo, paid) = ([to(bo.card())], [Paid { script: stranger(), sats: 700 }]);
    let (world, _, _) = with_card(true);
    for (i, note) in four(&to_bo, &paid).iter().enumerate() {
        let (mut world, mut app) = (world.clone(), App::new(ANA));
        let first = write_now(&world, &mut app, note).unwrap();
        let before = first.facts().fee_per_kvb().unwrap();
        let (mut id, mut raw) = unsure(&mut app, first);
        for round in 0..2 {
            let now = Now::of(&world, &mut app);
            // Nothing else can be written.
            assert_eq!(now.write(&mut app, note).unwrap_err(), Refusal::NoAnswer(NoAnswer::NotInScan), "{i}");
            let new = again(&now, &mut app, &id, 1_000).unwrap();
            assert_eq!(new.replaces(), Some(&id));
            assert!(new.facts().fee_per_kvb().unwrap() > before + 900, "{i}: a server that has the first one takes it");
            let (new_id, new_raw) = unsure(&mut app, new);
            let (a, b) = (ParsedTx::parse(&raw).unwrap(), ParsedTx::parse(&new_raw).unwrap());
            let coins = |tx: &ParsedTx| tx.inputs().iter().map(|input| input.spends).collect::<Vec<_>>();
            assert_eq!(coins(&a), coins(&b), "{i} {round}");
            let outputs = |tx: &ParsedTx| tx.outputs().iter().map(|o| o.script_pubkey.clone()).collect::<Vec<_>>();
            assert_eq!(outputs(&a), outputs(&b), "{i} {round}");
            check_with_bitcoin(&world, &new_raw);
            (id, raw) = (new_id, new_raw);
        }
        world.put(raw, None);
        app.book.answer(keys(ANA), &[(id, Answer::Waiting)]).unwrap();
        let state = Now::of(&world, &mut app);
        assert_eq!(split_outpoint(&goes_on_at(&state.state)).0, id, "{i}: one chain");
    }
}

/// The rate of the owner, if it is higher.
#[test]
fn it_goes_again_with_the_rate_that_was_chosen() {
    let (world, mut app, _) = with_card(true);
    let note = write_now(&world, &mut app, &myself(SECRET)).unwrap();
    let (id, _) = unsure(&mut app, note);
    let new = again(&Now::of(&world, &mut app), &mut app, &id, 9_000).unwrap();
    assert!((9_000..9_100).contains(&new.facts().fee_per_kvb().unwrap()));
}

#[test]
fn what_cannot_go_again_is_refused_and_changes_nothing() {
    let (world, mut app, _) = with_card(true);
    let note = write_now(&world, &mut app, &myself(SECRET)).unwrap();
    let (id, raw) = unsure(&mut app, note);
    let now = Now::of(&world, &mut app);
    assert_eq!(again(&now, &mut app, &[7; 32], 2_000).unwrap_err(), Refusal::NotFromHere);
    // Not confirmed by the owner: the first one is as unsure as before.
    let made = again(&now, &mut app, &id, 2_000).unwrap();
    made.discard(&mut app.book, keys(ANA)).unwrap();
    assert_eq!(app.book.not_sure().map(Entry::txid).collect::<Vec<_>>(), [id]);
    assert_eq!(app.open_again().journal().len(), 1);

    // Another device used its coin: a new chain of the old one would be a second one.
    let mut other = world.clone();
    other.public(ANA, None, &[], "from another device");
    let seen = Now::of(&other, &mut app);
    assert_eq!(again(&seen, &mut app, &id, 2_000).unwrap_err(), Refusal::LookAgain);

    // The server has it after all.
    let mut there = world.clone();
    there.put(raw, None);
    app.book.answer(keys(ANA), &[(id, Answer::Waiting)]).unwrap();
    // Also with a scan from before: it is known, and only its fee can be raised.
    let before = Now::of(&world, &mut app);
    assert_eq!(again(&before, &mut app, &id, 2_000).unwrap_err(), Refusal::LookAgain);
    let seen = Now::of(&there, &mut app);
    assert_eq!(again(&seen, &mut app, &id, 2_000).unwrap_err(), Refusal::LookAgain);
}

/// To the sat what the note then costs, and neither the book nor a random number is touched.
#[test]
fn the_cost_is_known_before_anything_is_signed() {
    let bo = card(BO, 0, true);
    let (to_bo, paid) = ([to(bo.card())], [Paid { script: stranger(), sats: 700 }]);
    let (world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let introduced = NewNote::Private { text: SECRET, to: &to_bo, password: None, introduce: true };
    let own = NewNote::Myself { text: SECRET, password: PASSWORD };
    for (i, note) in four(&to_bo, &paid).iter().chain([&introduced, &own]).enumerate() {
        let said = now.with(&mut app, |writer, book| cost(writer, book, note, rate(2))).unwrap();
        untouched(&app);
        let made = now.write(&mut app, note).unwrap();
        // A signature can be a byte shorter than it is counted.
        assert_eq!(Some(said.fee), made.facts().fee(), "{i}");
        made.discard(&mut app.book, keys(ANA)).unwrap();
    }
    // A record is in outputs of 80 bytes, and the password can begin another one.
    for len in (0..90).step_by(7) {
        let text = "x".repeat(1 + len);
        let own = NewNote::Myself { text: &text, password: PASSWORD };
        let said = now.with(&mut app, |writer, book| cost(writer, book, &own, rate(2))).unwrap();
        let made = now.write(&mut app, &own).unwrap();
        assert_eq!(Some(said.fee), made.facts().fee(), "{len}");
        made.discard(&mut app.book, keys(ANA)).unwrap();
    }
    let ask = |app: &mut App, note: &NewNote<'_>| now.with(app, |writer, book| cost(writer, book, note, rate(2)));
    let nobody = [To { card: None, sats: 600 }];
    assert_eq!(ask(&mut app, &private(SECRET, &nobody)).unwrap_err(), Refusal::NoContactCard(0));
    let empty = NewNote::Myself { text: SECRET, password: Some(("", PwCost::Standard)) };
    assert_eq!(ask(&mut app, &empty).unwrap_err(), BuildError::Seal(SealError::EmptyPassword).into());
    let too_much = [Paid { script: stranger(), sats: 90_000_000 }];
    let why = ask(&mut app, &NewNote::Public { text: "x", to: &too_much }).unwrap_err();
    assert_eq!(why, Refusal::Build(BuildError::NotEnoughMoney));
}

/// Out of the bytes: also for the later note under the key of the first one.
#[test]
fn the_text_is_read_out_of_the_signed_bytes() {
    let bo = card(BO, 0, true);
    let to_bo = [to(bo.card())];
    let (mut world, mut app, _) = with_card(true);
    sent(&mut world, &mut app, &private("the first", &to_bo), Some((201, 1)));
    let now = Now::of(&world, &mut app);
    let locked = NewNote::Private { text: SECRET, to: &to_bo, password: PASSWORD, introduce: false };
    let introduced = NewNote::Private { text: SECRET, to: &to_bo, password: None, introduce: true };
    let (own, later) = (myself(SECRET), private(SECRET, &to_bo));
    for (note, password, with_card) in [(own, None, false), (later, None, false), (introduced, None, true), (locked, PASSWORD.map(|p| p.0), false)] {
        let made = now.write(&mut app, &note).unwrap();
        let read = |password| made.inside(&app.session, &now.scan, keys(ANA), password).map(|inside| (inside.text.to_string(), inside.with_card));
        assert_eq!(read(password), Some((SECRET.into(), with_card)));
        if password.is_some() {
            assert_eq!((read(None), read(Some("another one"))), (None, None));
        }
        // The keys of another notebook do not open it.
        assert!(made.inside(&Session::new(keys(BO)), &now.scan, keys(BO), password).is_none());
        made.discard(&mut app.book, keys(ANA)).unwrap();
    }
}

/// What the page of a higher fee says is what the replacement then needs.
#[test]
fn the_least_higher_fee_is_known_before() {
    let (mut world, mut app, _) = with_card(true);
    let id = sent(&mut world, &mut app, &myself(SECRET), None);
    let (fee, size) = check_with_bitcoin(&world, &world.get(&id).unwrap().raw);
    let now = Now::of(&world, &mut app);
    let before = now.with(&mut app, |writer, book| paid_before(writer, book, &id)).unwrap();
    assert_eq!((before.fee, before.rate), (fee, (fee * 1_000).div_ceil(size)));
    assert_eq!(now.speed_up(&mut app, &id, before.least - 1).unwrap_err(), Refusal::FeeTooLow { least: before.least });
    now.speed_up(&mut app, &id, before.least).unwrap();
    let old = sent(&mut world, &mut app, &myself("later"), None);
    assert_ne!(old, id);
    let now = Now::of(&world, &mut app);
    let why = now.with(&mut app, |writer, book| paid_before(writer, book, &id)).unwrap_err();
    assert_eq!(why, Refusal::NotTheNewest);
}

/// The higher fee did not get to the server and the older version still waits there. The whole
/// notebook waits, and the way out is the new one once more, in the place of both.
#[test]
fn a_higher_fee_that_did_not_arrive_goes_again() {
    let bo = card(BO, 0, true);
    let (to_bo, paid) = ([to(bo.card())], [Paid { script: stranger(), sats: 700 }]);
    let (world, _, _) = with_card(true);
    for (i, note) in four(&to_bo, &paid).iter().enumerate() {
        let (mut world, mut app) = (world.clone(), App::new(ANA));
        let old = sent(&mut world, &mut app, note, None);
        let new = Now::of(&world, &mut app).speed_up(&mut app, &old, 9_000).unwrap();
        let (new, raw) = unsure(&mut app, new);
        // The server is asked: it has the old one, and not the new one. Also after a restart.
        for restart in [false, true] {
            if restart {
                app.book = app.open_again();
            }
            app.book.answer(keys(ANA), &[(old, Answer::Waiting), (new, Answer::NotKnown)]).unwrap();
            let now = Now::of(&world, &mut app);
            assert!(app.book.older_one_waits(&new, &now.scan) && !app.book.older_one_waits(&old, &now.scan));
            assert_eq!(now.write(&mut app, note).unwrap_err(), Refusal::NoAnswer(NoAnswer::NotInScan));
            assert_eq!(now.speed_up(&mut app, &old, 50_000).unwrap_err(), Refusal::NoAnswer(NoAnswer::NotInScan));
            // Only the last version.
            assert_eq!(again(&now, &mut app, &old, 50_000).unwrap_err(), Refusal::LookAgain);
        }
        let now = Now::of(&world, &mut app);
        let third = again(&now, &mut app, &new, 1_000).unwrap();
        assert!(third.facts().fee_per_kvb().unwrap() >= 9_900, "{i}: a server that has the second one takes it");
        let (third, third_raw) = unsure(&mut app, third);
        let tx = |raw: &[u8]| ParsedTx::parse(raw).unwrap();
        let coins = |tx: &ParsedTx| tx.inputs().iter().map(|input| input.spends).collect::<Vec<_>>();
        assert!(coins(&tx(&third_raw)) == coins(&tx(&raw)) && coins(world.tx(&old)) == coins(&tx(&raw)), "{i}");
        check_with_bitcoin(&world, &third_raw);
        world = world.without(&old);
        world.put(third_raw, None);
        app.book.answer(keys(ANA), &[(third, Answer::Waiting), (old, Answer::NotKnown), (new, Answer::NotKnown)]).unwrap();
        let now = Now::of(&world, &mut app);
        assert_eq!(split_outpoint(&goes_on_at(&now.state)).0, third, "{i}: one chain");
        assert!(app.book.journal().iter().all(|entry| !app.book.older_one_waits(&entry.txid(), &now.scan)));
    }

    // The old one is in a block: nothing takes its place any more.
    let (mut world, mut app, _) = with_card(true);
    let old = sent(&mut world, &mut app, &myself(SECRET), None);
    let new = Now::of(&world, &mut app).speed_up(&mut app, &old, 9_000).unwrap();
    let (new, _) = unsure(&mut app, new);
    app.book.answer(keys(ANA), &[(old, Answer::Waiting), (new, Answer::NotKnown)]).unwrap();
    let before = Now::of(&world, &mut app);
    world.is_at(&old, Some((TIP, 1)));
    let now = Now::of(&world, &mut app);
    assert!(!app.book.older_one_waits(&new, &now.scan));
    assert!(again(&now, &mut app, &new, 20_000).is_err());
    // Somebody else with the phrase has built on it.
    let mut other = world.clone();
    other.is_at(&old, None);
    sent(&mut other, &mut App::new(ANA), &public("from another device"), None);
    let seen = Now::of(&other, &mut app);
    assert_eq!(again(&seen, &mut app, &new, 20_000).unwrap_err(), Refusal::NotTheNewest);
    again(&before, &mut app, &new, 20_000).unwrap();
}

/// A server that says another amount for a coin, or does not name it: no signature is made with
/// it, the entry stays as it was, and with an honest answer it goes.
#[test]
fn a_dishonest_server_gets_no_second_version() {
    let (world, mut app, _) = with_card(true);
    let note = write_now(&world, &mut app, &myself(SECRET)).unwrap();
    let (id, raw) = unsure(&mut app, note);
    let coin = ParsedTx::parse(&raw).unwrap().inputs()[0].spends;
    type Change = fn(&mut Vec<crate::notebook_scan::ScannedCoin>, usize);
    let changes: [(&str, Change); 4] = [
        ("more", |coins, at| coins[at].coin.sats += 5_000),
        ("less", |coins, at| coins[at].coin.sats -= 1_000),
        ("nothing", |coins, at| coins[at].coin.sats = 0),
        ("no coin", |coins, at| {
            coins.remove(at);
        }),
    ];
    for (what, change) in changes {
        let mut now = Now::of(&world, &mut app);
        let at = now.scan.coins.iter().position(|found| found.coin.outpoint == coin).unwrap();
        change(&mut now.scan.coins, at);
        let why = again(&now, &mut app, &id, 2_000).unwrap_err();
        assert!(matches!(why, Refusal::NotWhatWasMeant(_) | Refusal::LookAgain | Refusal::Build(BuildError::Amounts) | Refusal::NotSigned), "{what}: {why:?}");
        let [entry] = app.book.journal() else { panic!("{what}") };
        assert!(entry.txid() == id && app.book.not_sure().count() == 1 && app.book.addresses().pending_change().count() == 0);
    }
    again(&Now::of(&world, &mut app), &mut app, &id, 2_000).unwrap();
}

/// A payment from another coin was lost, and the person was told. What takes the place of a waiting
/// note pays nobody anew, so both ways to do that go through without a question, for every kind of note.
#[test]
fn a_told_loss_beside_it_asks_nothing_of_what_takes_the_place_of_a_note() {
    let bo = card(BO, 0, true);
    let (to_bo, paid) = ([to(bo.card())], [Paid { script: stranger(), sats: 700 }]);
    let (world, _, _) = with_card(true);
    for (i, note) in four(&to_bo, &paid).iter().enumerate() {
        let (mut world, mut app) = (world.clone(), App::new(ANA));
        let old = sent(&mut world, &mut app, note, None);
        let other = Paid { script: script(BO, 0, 7), sats: 5_000 };
        let lost = Now::of(&world, &mut app).with(&mut app, |writer, book| crate::notebook_pay::pay(writer, book, &other, rate(2))).unwrap();
        let (lost, lost_raw) = unsure(&mut app, lost);
        app.book.give_up(keys(ANA), lost).unwrap();
        app.book.told(keys(ANA), &[lost]).unwrap();
        let spends = |raw: &[u8]| ParsedTx::parse(raw).unwrap().inputs().iter().map(|input| input.spends).collect::<Vec<_>>();
        assert!(spends(&lost_raw).iter().all(|coin| split_outpoint(coin).0 != old), "{i}: nor is it built on the note");
        let still_lost = |app: &App, raw: &[u8]| {
            assert!(spends(raw).iter().all(|coin| !spends(&lost_raw).contains(coin) && split_outpoint(coin).0 != lost), "{i}: they share nothing");
            assert_eq!(app.book.lost().iter().map(|l| (l.entry.txid(), l.is_told())).collect::<Vec<_>>(), [(lost, true)], "{i}");
        };
        // A new note does need the yes.
        let now = Now::of(&world, &mut app);
        let new = now.write(&mut app, note).unwrap();
        assert_eq!(new.send(&mut app.book, keys(ANA)).unwrap_err(), StoreError::LostNotAgreed, "{i}");

        let higher = Now::of(&world, &mut app).speed_up(&mut app, &old, 9_000).unwrap();
        let (higher, raw) = unsure(&mut app, higher);
        still_lost(&app, &raw);
        world = world.without(&old);
        app.book.answer(keys(ANA), &[(old, Answer::NotKnown), (higher, Answer::NotKnown)]).unwrap();
        let now = Now::of(&world, &mut app);
        let third = again(&now, &mut app, &higher, 1_000).unwrap();
        let (_, raw) = unsure(&mut app, third);
        still_lost(&app, &raw);
    }
}
