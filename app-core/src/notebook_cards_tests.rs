//! Tests of `notebook_cards`, in the made-up world of `notebook_state_tests.rs`. Ana makes cards
//! with the app, Bo and Cy look at them through a server that can be told to lie.

use notes_core::note_format::card::short_code;
use notes_core::note_format::shape::passes_on_to;

use super::*;
use crate::chain::places::Spender;
use crate::notebook_account::RECEIVE;
use crate::notebook_confirm::{Behind as BehindText, What};
use crate::notebook_scan::search_notebook;
use crate::notebook_send::tests::{is_too_late, keys, public, sends, untouched, with_card, Now};
use crate::notebook_send::{NewNote, To};
use crate::notebook_state::tests::{
    card, rate, script, stranger, who, App, Named, Server, Where, World, ANA, ANA2, BO, CY, NET,
};
use crate::notebook_state::{NoAnswer, Sender};
use crate::notebook_store::Proof;

const NAME: &str = "Ana of the harbour";

// --- Ana makes cards ---

fn new(which: Which, record: RecordAs<'_>) -> NewCard<'_> {
    NewCard { which, name: "Ana", record, proof: SenderProof::On, despite_gone: &[] }
}

const NEXT: NewCard<'static> =
    NewCard { which: Which::Next, name: "Ana", record: RecordAs::Whole, proof: SenderProof::On, despite_gone: &[] };
const AGAIN: NewCard<'static> = NewCard { which: Which::Again, ..NEXT };

fn makes(now: &Now, app: &mut App, new: &NewCard<'_>) -> Result<PreparedCard, NoCard> {
    let own = &who(app.n).own;
    now.with(app, |writer, book| record_card(writer, own, book, new, rate(2)))
}

fn make(world: &World, app: &mut App, new: &NewCard<'_>) -> Result<PreparedCard, NoCard> {
    let now = Now::of(world, app);
    makes(&now, app, new)
}

/// Refused, and nothing is reserved or written down.
fn refused(world: &World, app: &mut App, new: &NewCard<'_>) -> NoCard {
    let now = Now::of(world, app);
    let journal = app.book.journal().len();
    let cards = app.book.cards().cards().count();
    let why = makes(&now, app, new).unwrap_err();
    assert_eq!(app.book.addresses().pending_change().count(), 0);
    assert_eq!(app.book.journal().len(), journal);
    assert_eq!(app.book.cards().cards().count(), cards);
    why
}

/// Makes, sends and records a card. What it said that contacts will see comes with it.
fn records(world: &mut World, app: &mut App, new: &NewCard<'_>, at: Where) -> (Txid, ContactsSee) {
    let made = make(world, app, new).unwrap();
    let sees = made.contacts_see();
    assert_eq!(made.card().name(), new.name);
    let before = app.book.cards().cards().count();
    // Not in the book before it is sent.
    let own_id = made.facts().txid().to_owned();
    assert!(app.book.journal().iter().all(|entry| crate::chain::places::txid_hex(&entry.txid()) != own_id));
    let hash = made.card().hash(&made.facts().inputs()[0].outpoint);
    let id = sends(world, app, made.prepared, at);
    assert_eq!(app.book.cards().cards().count(), before + 1);
    // Both in one write: the next start has both.
    assert_eq!(app.open_again().carrier(&hash), Some(&id));
    (id, sees)
}

fn gives(world: &World, app: &mut App) -> Result<HandOver, NoCard> {
    let now = Now::of(world, app);
    now.with(app, |writer, book| hand_over(writer, book))
}

fn ready(world: &World, app: &mut App) -> ToHandOver {
    match gives(world, app).unwrap() {
        HandOver::Ready(ready) => *ready,
        HandOver::Waits(still) => panic!("{still:?}"),
    }
}

fn first_of(world: &World, app: &mut App) -> Option<WhyRecord> {
    let now = Now::of(world, app);
    now.with(app, |writer, book| record_first(writer, book)).unwrap()
}

/// The text that is handed over.
fn text_of(given: &ToHandOver) -> &str {
    match &given.form {
        Form::Pointer(text) => text,
        Form::File { link, .. } => link,
    }
}

fn note(world: &mut World, app: &mut App, at: Where) -> Txid {
    let note = Now::of(world, app).write(app, &public("a note")).unwrap();
    sends(world, app, note, at)
}

fn private_to_bo(world: &World, app: &mut App) -> Result<Prepared, Refusal> {
    let bo = card(BO, 0, true);
    let to = [To { card: Some(bo.card()), sats: 600 }];
    let note = NewNote::Private { text: "for Bo", to: &to, password: None, introduce: false };
    Now::of(world, app).write(app, &note)
}

/// Another wallet with the phrase uses the newest coin of Ana.
fn breaks(world: &mut World, app: &mut App, at: Where) {
    let state = Now::of(world, app).state;
    let newest = crate::notebook_state::tests::goes_on_at(&state);
    let tx = world.tx(&split_outpoint(&newest).0).clone();
    let place = who(ANA).places[&tx.output_at(&newest).unwrap().script_pubkey];
    let coin = notes_core::note_format::coins::Coin {
        outpoint: newest,
        sats: tx.output_at(&newest).unwrap().value,
        place,
        confirmed: true,
    };
    world.sides[ANA].coins.push(coin);
    world.sides[ANA].change = 60;
    world.moves(ANA, at, &newest);
}

// --- Bo looks ---

/// Accepted by hand, and not compared yet.
fn contact(number: u32, card: PlacedCard) -> Contact {
    Contact { number, cards: vec![HeldCard { card, by_hand: true }], trust: Trust::default() }
}

/// Bo's notebook before anybody wrote to it.
fn bos_scan() -> &'static NotebookScan {
    static SCAN: std::sync::OnceLock<NotebookScan> = std::sync::OnceLock::new();
    SCAN.get_or_init(|| World::new().scan(BO))
}

/// `own`, `scan` and `keys` are Bo's.
fn bo_reads<'a>(net: &'a ChainClient<Named<'a>>, contacts: &'a [Contact]) -> Reader<'a, Named<'a>> {
    static BOOK: std::sync::OnceLock<AddressBook> = std::sync::OnceLock::new();
    let addresses = BOOK.get_or_init(|| AddressBook::new(keys(BO).notebook()).unwrap());
    Reader { net, keys: keys(BO), own: &who(BO).own, scan: bos_scan(), addresses, contacts, others: &|_| false }
}

struct Looks {
    contacts: Vec<Contact>,
    walks: CardWalks,
}

impl Looks {
    fn new() -> Self {
        Looks { contacts: Vec::new(), walks: CardWalks::new() }
    }

    /// Bo has this card of Ana as contact 7.
    fn with(card: PlacedCard) -> Self {
        Looks { contacts: vec![contact(7, card)], ..Self::new() }
    }

    fn at(&mut self, server: &Server, given: Given<'_>, whose: For) -> Result<Looked, NotAccepted> {
        self.from("a", server, given, whose)
    }

    fn from(&mut self, source: &str, server: &Server, given: Given<'_>, whose: For) -> Result<Looked, NotAccepted> {
        let net = ChainClient::new(Named(source, server), NET);
        look_at_card(&bo_reads(&net, &self.contacts), &mut self.walks, given, whose)
    }

    fn follows(&mut self, server: &Server, contact: u32) -> Followed {
        let net = ChainClient::new(Named("a", server), NET);
        follow_contact(&bo_reads(&net, &self.contacts), &mut self.walks, contact).unwrap()
    }

    /// The numbers of the cards of a contact, and which were accepted by hand.
    fn held(&self, contact: u32) -> Vec<(u8, bool)> {
        let contact = self.contacts.iter().find(|c| c.number == contact).unwrap();
        contact.cards.iter().map(|held| (held.card.card.number(), held.by_hand)).collect()
    }
}

fn asks(looked: Result<Looked, NotAccepted>) -> Asks {
    match looked {
        Ok(Looked::Asks(asks)) => *asks,
        other => panic!("{other:?}"),
    }
}

fn takes(looked: Result<Looked, NotAccepted>) -> Takes {
    match looked {
        Ok(Looked::Takes(takes)) => takes,
        other => panic!("{other:?}"),
    }
}

const AS_NEW: For = For::NewContact(7);
const AS_ANA: For = For::Contact(7);

fn unfinished(why: Unfinished) -> NotAccepted {
    NotAccepted::Unfinished(why)
}

// --- the first card ---

/// In each form: made, recorded, waited for, handed over, looked at and accepted.
#[test]
fn a_first_card_goes_from_ana_to_bo() {
    let paid = [Paid { script: stranger(), sats: 700 }];
    let forms = [RecordAs::Whole, RecordAs::Hash, RecordAs::HashBehind { text: "hello", to: &paid }];
    for (i, form) in forms.into_iter().enumerate() {
        let (mut world, mut app) = (World::new(), App::new(ANA));
        assert_eq!(gives(&world, &mut app).err(), Some(NoCard::NoCardYet));
        assert_eq!(first_of(&world, &mut app), None);

        // Not confirmed by the person: nothing stays.
        let made = make(&world, &mut app, &new(Which::Next, form)).unwrap();
        assert!(made.card().has_promise() && made.facts().may_be_sent());
        made.discard(&mut app.book, keys(ANA)).unwrap();
        untouched(&app);
        assert!(matches!(app.book.cards().present(), Present::NoCard(_)));

        let made = make(&world, &mut app, &new(Which::Next, form)).unwrap();
        let own = made.card().clone();
        let is_right = match made.facts().what() {
            What::Card(card) => i == 0 && *card == own,
            What::CardHash(hash) => i == 1 && hash.card.as_ref() == Some(&own),
            What::Public { text, behind: Some(BehindText::CardHash(hash)) } => {
                i == 2 && text.as_str() == "hello" && hash.card.as_ref() == Some(&own)
            }
            _ => false,
        };
        assert!(is_right, "{i}");
        assert_eq!(made.prepared().after(), After::ChainGoesOn);
        made.discard(&mut app.book, keys(ANA)).unwrap();
        let (id, sees) = records(&mut world, &mut app, &new(Which::Next, form), None);
        assert_eq!(sees, ContactsSee::FirstCard);

        let HandOver::Waits(still) = gives(&world, &mut app).unwrap() else { panic!() };
        assert_eq!(still, [StillWaits::RecordInABlock]);
        world.is_at(&id, Some((300, 1)));
        let given = ready(&world, &mut app);
        assert_eq!((given.number, given.name.as_str(), given.has_promise, given.made_here), (0, "Ana", true, true));
        assert!(matches!(given.place, Place::Final { height: 300 }));
        assert_eq!(matches!(given.form, Form::Pointer(_)), i == 0);
        let origin = world.tx(&id).inputs()[0].spends;
        assert_eq!(given.code, short_code_words(&own.hash(&origin)));
        assert_eq!(short_code(&own.hash(&origin)).len(), 8);

        let mut bo = Looks::new();
        let mut ways = vec![Given::Text(text_of(&given))];
        // Also of one that is whole on the chain.
        ways.push(Given::File(&given.file));
        assert_eq!(given.hash, own.hash(&origin));
        for way in ways {
            let found = asks(bo.at(&world.server(), way, AS_NEW));
            assert_eq!((found.whose(), found.why(), found.same_keys()), (AS_NEW, WhyAsked::NewContact, false));
            assert_eq!((found.code(), found.card().name()), (given.code, "Ana"));
        }
        let found = asks(bo.at(&world.server(), Given::Text(text_of(&given)), AS_NEW));
        found.by_hand(&mut bo.contacts).unwrap();
        assert_eq!(bo.held(7), [(0, true)]);
        assert_eq!(bo.contacts[0].cards[0].card, PlacedCard { card: own, origin, carrier: id });

        // A later note is on the chain of that card.
        let mut bo_app = App::new(BO);
        bo_app.contacts = bo.contacts.clone();
        let note = world_note_to_bo(&mut world, &mut app);
        let state = bo_app.sees(&world);
        let row = state.notes.iter().find(|row| row.txid == note).unwrap();
        assert!(matches!(row.sender, Sender::Contact { contact: 7, .. }), "{i}");
    }
}

fn world_note_to_bo(world: &mut World, app: &mut App) -> Txid {
    let note = private_to_bo(world, app).unwrap();
    sends(world, app, note, Some((400, 1)))
}

// --- no new card ---

#[test]
fn without_an_answer_no_card_is_made() {
    let (world, mut app, _) = with_card(true);
    let mut now = Now::of(&world, &mut app);
    now.state.goes_on = GoesOn::NoAnswer(NoAnswer::TwoSpends);
    for new in [NEXT, AGAIN] {
        let why = makes(&now, &mut app, &new).unwrap_err();
        assert_eq!(why, NoCard::Refused(Refusal::NoAnswer(NoAnswer::TwoSpends)));
    }
    let given = now.with(&mut app, |writer, book| hand_over(writer, book).err());
    assert_eq!(given, Some(NoCard::Refused(Refusal::NoAnswer(NoAnswer::TwoSpends))));
    untouched(&app);
}

/// The state, the list in the book, and a list that was dropped: each alone is enough.
#[test]
fn no_card_while_the_own_cards_are_not_known() {
    let (world, mut app, _) = with_card(true);
    let mut now = Now::of(&world, &mut app);
    let all = [
        CardsNotKnown::LacksOne,
        CardsNotKnown::NoAnswer(NoAnswer::PlaceNotKnown),
        CardsNotKnown::Store(StoreError::Waits),
    ];
    for why in all {
        now.state.cards = CardList::NotKnown(why.clone());
        for new in [NEXT, AGAIN] {
            assert_eq!(makes(&now, &mut app, &new).unwrap_err(), NoCard::CardsNotKnown(why.clone()));
        }
        let given = now.with(&mut app, |writer, book| hand_over(writer, book).err());
        assert_eq!(given, Some(NoCard::CardsNotKnown(why)));
    }
    untouched(&app);

    // The record of a card waits and is given up: the book drops its list. The state is older.
    let (world, mut app, _) = with_card(true);
    let made = make(&world, &mut app, &NEXT).unwrap();
    let bytes = made.send(&mut app.book, keys(ANA)).unwrap().into_bytes();
    let id = ParsedTx::parse(&bytes).unwrap().txid();
    app.book.give_up(keys(ANA), id).unwrap();
    app.book.told(keys(ANA), &[id]).unwrap();
    assert!(app.book.cards_to_find());
    let mut now = Now::of(&world, &mut app);
    if !app.book.cards_to_find() {
        // The refresh made the list again, so it is dropped once more behind its back.
        let made = makes(&now, &mut app, &NEXT).unwrap();
        let bytes = made.send(&mut app.book, keys(ANA)).unwrap().into_bytes();
        let id = ParsedTx::parse(&bytes).unwrap().txid();
        app.book.give_up(keys(ANA), id).unwrap();
        app.book.told(keys(ANA), &[id]).unwrap();
    }
    assert!(app.book.cards_to_find());
    now.state.cards = CardList::Known;
    for new in [NEXT, AGAIN] {
        let why = makes(&now, &mut app, &new).unwrap_err();
        assert_eq!(why, NoCard::CardsNotKnown(CardsNotKnown::LacksOne));
    }
}

/// The newest record is a hash that fits no card. No next card, but the last known one again.
#[test]
fn when_the_newest_card_has_no_name_the_known_one_is_recorded_again() {
    for known in [false, true] {
        let mut world = World::new();
        if known {
            world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
            world.records(ANA, Some((201, 1)), &card(ANA, 1, true), true);
        }
        world.records(ANA, Some((202, 1)), &who(ANA).own.card(2, "Forgotten", true).unwrap(), false);
        let mut app = App::new(ANA);
        let not_known = NoCard::CardsNotKnown(CardsNotKnown::CannotName);
        assert_eq!(refused(&world, &mut app, &NEXT), not_known);
        assert_eq!(first_of(&world, &mut app), Some(WhyRecord::CannotName));
        assert_eq!(gives(&world, &mut app).err(), Some(NoCard::RecordFirst(WhyRecord::CannotName)));
        assert!(private_to_bo(&world, &mut app).is_err());
        // Also when only the book says so.
        let mut now = Now::of(&world, &mut app);
        now.state.cards = CardList::Known;
        assert_eq!(makes(&now, &mut app, &NEXT).unwrap_err(), not_known);

        let again = NewCard { name: "Ana again", ..AGAIN };
        let made = make(&world, &mut app, &again).unwrap();
        assert_eq!((made.card().number(), made.card().has_promise()), (u8::from(known), true));
        assert_eq!(made.contacts_see(), ContactsSee::NotKnown);
        sends(&mut world, &mut app, made.prepared, Some((203, 1)));
        assert_eq!(first_of(&world, &mut app), None);
        assert_eq!(ready(&world, &mut app).name, "Ana again");
        assert!(private_to_bo(&world, &mut app).is_ok());
    }
}

/// A card that is gone may still arrive: no other one before the owner was told, or said yes to
/// exactly that.
#[test]
fn no_card_while_a_gone_one_is_not_told() {
    let gone = || {
        let mut world = World::new();
        world.sides[ANA].coins.truncate(1);
        let empty = world.clone();
        world.records(ANA, None, &card(ANA, 0, true), true);
        let mut app = App::new(ANA);
        app.sees(&world);
        (empty, app)
    };
    // Only a search that was just made can say that it is gone.
    let looks = |world: &World, app: &mut App| {
        let (scan, server) = (search_notebook(world, keys(ANA).notebook()).unwrap().0.into_scan(), world.server());
        let state = app.asks(&scan, &server);
        Now { scan, server, state }
    };
    let (world, mut app) = gone();
    let now = looks(&world, &mut app);
    let hash = now.state.gone_cards[0].card;
    for new in [NEXT, NewCard { despite_gone: &[[7; 32]], ..NEXT }] {
        assert_eq!(makes(&now, &mut app, &new).unwrap_err(), NoCard::GoneCardNotTold);
    }
    untouched(&app);
    // With a yes the number of the hidden card is not used twice.
    let yes = NewCard { despite_gone: &[hash], ..NEXT };
    let made = makes(&now, &mut app, &yes).unwrap();
    assert_eq!(made.card().number(), 1);
    made.discard(&mut app.book, keys(ANA)).unwrap();
    // Told: it is as if it had not been.
    app.book.told_of_cards(keys(ANA), &[hash]).unwrap();
    assert!(makes(&now, &mut app, &NEXT).is_ok());
}

/// 141 vB for the reach of an ordinary wallet, before the card and not after it.
#[test]
fn no_card_beyond_the_reach_of_a_wallet() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 13, true), true);
    let mut app = App::new(ANA);
    let mark = |app: &mut App, paid: Option<bool>| {
        let before = app.book.addresses().clone();
        let mut after = before.clone();
        after.mark_used(RECEIVE, 7, true).unwrap();
        if let Some(confirmed) = paid {
            after.mark_used(RECEIVE, 26, confirmed).unwrap();
        }
        app.book.scanned(keys(ANA), &before, after).unwrap();
    };
    // The highest index that was paid is 7, so 27 is within reach, and mailbox 28 is not.
    mark(&mut app, None);
    assert_eq!(refused(&world, &mut app, &NEXT), NoCard::PayMailboxFirst(26));
    let to = TxOut { value: 294, script_pubkey: script(ANA, RECEIVE, 26) };
    let id = world.funding(11, vec![to], None);
    mark(&mut app, Some(false));
    assert_eq!(refused(&world, &mut app, &NEXT), NoCard::PaymentWaits(26));
    world.is_at(&id, Some((250, 1)));
    mark(&mut app, Some(true));
    let made = make(&world, &mut app, &NEXT).unwrap();
    // The payment is too small to be moved, and is named.
    assert_eq!((made.card().number(), made.prepared().stays().sats()), (14, 294));
}

/// So far ahead that the payment would not be found either: refused, by the address book itself.
#[test]
fn no_card_far_beyond_the_reach_of_a_wallet() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 13, true), true);
    let why = refused(&world, &mut App::new(ANA), &NEXT);
    assert!(matches!(why, NoCard::Refused(Refusal::Store(StoreError::Addresses(_)))), "{why:?}");
}

/// A card that was made is not handed over either before the payment is in a block.
#[test]
fn a_card_out_of_reach_is_not_handed_over() {
    let mut world = World::new();
    world.records(ANA, None, &card(ANA, 14, true), true);
    let mut app = App::new(ANA);
    let before = app.book.addresses().clone();
    let mut after = before.clone();
    after.mark_used(RECEIVE, 7, true).unwrap();
    app.book.scanned(keys(ANA), &before, after.clone()).unwrap();
    assert_eq!(gives(&world, &mut app).err(), Some(NoCard::PayMailboxFirst(26)));
    let before = after.clone();
    after.mark_used(RECEIVE, 26, false).unwrap();
    app.book.scanned(keys(ANA), &before, after).unwrap();
    let HandOver::Waits(still) = gives(&world, &mut app).unwrap() else { panic!() };
    assert_eq!(still, [StillWaits::RecordInABlock, StillWaits::PaymentInABlock(26)]);
}

#[test]
fn no_card_before_the_mailboxes_are_empty() {
    let (mut world, mut app, _) = with_card(true);
    let on = |index: u32, value| TxOut { value, script_pubkey: script(ANA, RECEIVE, index) };
    world.funding(9, vec![on(0, 600), on(2, 100)], Some((250, 1)));
    assert_eq!(refused(&world, &mut app, &NEXT), NoCard::Refused(Refusal::EmptyMailboxFirst));
    // The card once more needs no other mailbox.
    make(&world, &mut app, &AGAIN).unwrap().discard(&mut app.book, keys(ANA)).unwrap();
    let now = Now::of(&world, &mut app);
    let moved = now.with(&mut app, |writer, book| empty_mailboxes(writer, book, rate(2)));
    let Ok(Moving::Next(moved)) = moved else { panic!() };
    sends(&mut world, &mut app, *moved, None);
    let made = make(&world, &mut app, &NEXT).unwrap();
    // What is too small stays, and is named.
    assert_eq!((made.prepared().stays().sats(), made.card().number()), (100, 1));
}

#[test]
fn after_the_last_card_there_is_no_other() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 255, true), true);
    let mut app = App::new(ANA);
    assert_eq!(refused(&world, &mut app, &NEXT), NoCard::Refused(Refusal::NoMoreCards));
    assert_eq!(make(&world, &mut app, &AGAIN).unwrap().card().number(), 255);
}

#[test]
fn a_card_that_cannot_be_made_is_refused() {
    let (world, mut app, _) = with_card(true);
    let long = "x".repeat(33);
    for name in ["two\nlines", "a\u{0}b", &long] {
        let why = refused(&world, &mut app, &NewCard { name, ..NEXT });
        assert_eq!(why, NoCard::Card(CardError::Name));
    }
    let small = [Paid { script: stranger(), sats: 100 }];
    let behind = |text, to| new(Which::Next, RecordAs::HashBehind { text, to });
    let why = refused(&world, &mut app, &behind("x", &small));
    assert_eq!(why, NoCard::Refused(Refusal::TooLittle { recipient: 0, least: 294 }));
    assert!(matches!(refused(&world, &mut app, &behind("", &[])), NoCard::Refused(Refusal::Build(_))));
    let failed = app.without_disk(|app| make(&world, app, &NEXT));
    assert!(matches!(failed, Err(NoCard::Refused(Refusal::Store(StoreError::Disk(_))))));
    untouched(&app);
    assert_eq!(refused(&World::new(), &mut App::new(ANA), &AGAIN), NoCard::NoCardYet);

    // The cards of another notebook, also one of the same person.
    let now = Now::of(&world, &mut app);
    for other in [BO, 2] {
        let own = &who(other).own;
        let why = now.with(&mut app, |writer, book| record_card(writer, own, book, &NEXT, rate(2)).unwrap_err());
        assert_eq!(why, NoCard::Refused(Refusal::OtherNotebook));
    }
    untouched(&app);
}

/// A book that does not take the card gives no bytes.
#[test]
fn a_card_that_is_not_written_down_is_not_sent() {
    let (world, mut app) = (World::new(), App::new(ANA));
    let made = make(&world, &mut app, &NEXT).unwrap();
    let failed = app.without_disk(|app| made.send(&mut app.book, keys(ANA)));
    assert!(matches!(failed, Err(StoreError::Disk(_))));
    assert!(app.book.journal().is_empty() && app.open_again().cards().cards().next().is_none());
}

/// A card goes through the same questions as a note: a loss that it would go beside, and a high fee.
#[test]
fn a_card_needs_the_same_yes_as_a_note() {
    let mut world = World::new();
    for n in 2..4 {
        world.funding(n, vec![notes_core::tx::TxOut { value: 900_000, script_pubkey: script(ANA, RECEIVE, 1) }], Some((150, 1)));
    }
    let mut app = App::new(ANA);
    let own = &who(ANA).own;
    // A payment that was given up, and the person was told.
    let now = Now::of(&world, &mut app);
    let lost = now.write(&mut app, &public("lost")).unwrap();
    let spent: Vec<_> = lost.facts().inputs().iter().map(|input| input.outpoint).collect();
    let bytes = lost.send(&mut app.book, keys(ANA)).unwrap().into_bytes();
    let lost = ParsedTx::parse(&bytes).unwrap().txid();
    app.book.give_up(keys(ANA), lost).unwrap();
    app.book.told(keys(ANA), &[lost]).unwrap();

    let mut now = Now::of(&world, &mut app);
    now.scan.coins.retain(|found| !spent.contains(&found.coin.outpoint)); // it takes another coin
    let make = |app: &mut App| now.with(app, |writer, book| record_card(writer, own, book, &NEXT, rate(600))).unwrap();
    let id_of = |made: &PreparedCard| crate::chain::places::txid_from_hex(made.facts().txid()).unwrap();
    let beside = [lost];
    for (yes, high, why) in [
        (&[][..], true, StoreError::LostNotAgreed),
        (&beside[..], false, StoreError::HighFeeNotAgreed),
    ] {
        let made = make(&mut app);
        let agreed = Agreed { lost: yes, high_fee: high.then(|| id_of(&made)) };
        assert_eq!(made.send_agreed(&mut app.book, keys(ANA), &agreed).unwrap_err(), why);
        assert!(app.book.journal().is_empty() && app.book.cards().cards().next().is_none());
        assert_eq!(app.book.addresses().pending_change().count(), 0);
    }
    let made = make(&mut app);
    assert_eq!(made.send(&mut app.book, keys(ANA)).unwrap_err(), StoreError::LostNotAgreed);
    let made = make(&mut app);
    let agreed = Agreed { lost: &beside, high_fee: Some(id_of(&made)) };
    made.send_agreed(&mut app.book, keys(ANA), &agreed).unwrap();
    assert!(app.book.lost().is_empty() && app.open_again().cards().cards().count() == 1);
}

// --- a card that is held ---

#[test]
fn a_held_card_does_not_go_out_after_another_send() {
    let (mut world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let first = makes(&now, &mut app, &NEXT).unwrap();
    let second = makes(&now, &mut app, &NewCard { name: "Anna", ..NEXT }).unwrap();
    let third = now.write(&mut app, &public("a note")).unwrap();
    sends(&mut world, &mut app, first.prepared, None);
    let cards = app.book.cards().cards().count();
    let journal = app.book.journal().len();
    assert_eq!(second.send(&mut app.book, keys(ANA)).unwrap_err(), StoreError::Changed);
    assert_eq!((app.book.cards().cards().count(), app.book.journal().len()), (cards, journal));
    is_too_late(&mut app, third);

    // A note goes first.
    let (mut world, mut app, _) = with_card(true);
    let now = Now::of(&world, &mut app);
    let held = makes(&now, &mut app, &NEXT).unwrap();
    let next = now.write(&mut app, &public("a note")).unwrap();
    sends(&mut world, &mut app, next, None);
    assert_eq!(held.send(&mut app.book, keys(ANA)).unwrap_err(), StoreError::Changed);
    assert_eq!(app.book.cards().cards().count(), 1);
}

/// The owner turns the proof off while the confirm screen shows a card that promises it.
#[test]
fn a_held_card_does_not_outlive_the_setting_of_the_proof() {
    let (world, mut app, _) = with_card(true);
    let held = make(&world, &mut app, &NEXT).unwrap();
    app.book.set_proof(keys(ANA), false).unwrap();
    assert_eq!(held.send(&mut app.book, keys(ANA)).unwrap_err(), StoreError::Changed);
    untouched(&app);
}

/// The owner is told of a gone card while a card is held that was made in spite of it.
#[test]
fn a_held_card_does_not_outlive_the_list_of_gone_ones() {
    let mut world = World::new();
    world.sides[ANA].coins.truncate(1);
    let empty = world.clone();
    world.records(ANA, None, &card(ANA, 0, true), true);
    let mut app = App::new(ANA);
    app.sees(&world);
    let (scan, server) = (search_notebook(&empty, keys(ANA).notebook()).unwrap().0.into_scan(), empty.server());
    let state = app.asks(&scan, &server);
    let now = Now { scan, server, state };
    let hash = now.state.gone_cards[0].card;
    let held = makes(&now, &mut app, &NewCard { despite_gone: &[hash], ..NEXT }).unwrap();
    app.book.told_of_cards(keys(ANA), &[hash]).unwrap();
    assert_eq!(held.send(&mut app.book, keys(ANA)).unwrap_err(), StoreError::Changed);
    untouched(&app);
}

// --- the sender proof ---

#[test]
fn a_card_without_the_promise_takes_two_answers() {
    assert_eq!(SenderProof::default(), SenderProof::On);
    let off = NewCard { proof: SenderProof::Off, ..NEXT };
    let (world, mut app) = (World::new(), App::new(ANA));
    assert_eq!(refused(&world, &mut app, &off), NoCard::ProofSetting);
    app.book.set_proof(keys(ANA), false).unwrap();
    assert_eq!(refused(&world, &mut app, &NEXT), NoCard::ProofSetting);
    assert!(!make(&world, &mut app, &off).unwrap().card().has_promise());
}

/// Whoever has the spending key records the public card without the promise. After a restore the
/// setting stays on, and that card is not handed over before it is recorded again.
#[test]
fn a_restore_does_not_turn_the_proof_off() {
    let mut world = World::new();
    world.records(ANA, Some((200, 1)), &card(ANA, 0, true), true);
    world.records(ANA, Some((201, 1)), &card(ANA, 0, false), true);
    let mut app = App::new(ANA);
    assert_eq!(first_of(&world, &mut app), Some(WhyRecord::WithoutProof));
    assert!(app.book.proof().is_on() && app.book.proof() != Proof::Off);
    let not_yet = NoCard::RecordFirst(WhyRecord::WithoutProof);
    assert_eq!(gives(&world, &mut app).err(), Some(not_yet));
    assert_eq!(refused(&world, &mut app, &NewCard { proof: SenderProof::Off, ..AGAIN }), NoCard::ProofSetting);
    let (_, sees) = records(&mut world, &mut app, &AGAIN, Some((202, 1)));
    // Who holds the one without it takes the promise over by itself (7.8).
    assert_eq!(sees, ContactsSee::TakesItsPlace { when_handed_over: false });
    assert!(ready(&world, &mut app).has_promise);
    // An owner who did turn it off hands such a card over.
    app.book.set_proof(keys(ANA), false).unwrap();
    let off = NewCard { proof: SenderProof::Off, ..AGAIN };
    let (_, sees) = records(&mut world, &mut app, &off, Some((203, 1)));
    assert_eq!(sees, ContactsSee::Asked(WhyAsked::WithoutProof));
    assert!(!ready(&world, &mut app).has_promise);
}

/// A card that a restore found is named as such.
#[test]
fn a_restored_card_is_told_from_one_made_here() {
    let (world, mut app, _) = with_card(true);
    let given = ready(&world, &mut app);
    assert!(!given.made_here);
}

// --- another card, and what contacts see ---

/// What Ana is told that contacts will see is what Bo sees, in every case.
#[test]
fn contacts_see_what_the_owner_was_told() {
    let asked = |why| ContactsSee::Asked(why);
    let by_itself = ContactsSee::TakesItsPlace { when_handed_over: false };
    let handed_over = ContactsSee::TakesItsPlace { when_handed_over: true };
    let hash = RecordAs::Hash;
    let behind = RecordAs::HashBehind { text: "my new card", to: &[] };
    let off = SenderProof::Off;
    let anna = "Anna";
    let cases: [(&str, bool, NewCard<'_>, ContactsSee); 11] = [
        ("next, whole", true, NEXT, by_itself),
        ("next, hash", true, NewCard { record: hash, ..NEXT }, handed_over),
        ("next, behind a text", true, NewCard { record: behind, ..NEXT }, handed_over),
        ("next, other name", true, NewCard { name: anna, ..NEXT }, by_itself),
        ("next, without the proof", true, NewCard { proof: off, ..NEXT }, asked(WhyAsked::WithoutProof)),
        ("again", true, NewCard { record: hash, ..AGAIN }, ContactsSee::NothingNew),
        ("again, whole", true, AGAIN, ContactsSee::NothingNew),
        ("again, other name", true, NewCard { name: anna, record: hash, ..AGAIN }, asked(WhyAsked::NotTheNextCard)),
        ("again, without the proof", true, NewCard { proof: off, ..AGAIN }, asked(WhyAsked::WithoutProof)),
        ("after a break", false, AGAIN, asked(WhyAsked::ChainBroken)),
        ("next after a break", false, NEXT, asked(WhyAsked::ChainBroken)),
    ];
    for (case, open, new, told) in cases {
        let (mut world, mut app, first) = with_card(true);
        let bo_holds = world.placed(ANA, 0, &first);
        note(&mut world, &mut app, Some((210, 1)));
        if !open {
            breaks(&mut world, &mut app, Some((220, 1)));
        }
        if new.proof == off {
            app.book.set_proof(keys(ANA), false).unwrap();
        }
        let (id, sees) = records(&mut world, &mut app, &new, Some((230, 1)));
        assert_eq!(sees, told, "{case}");
        let given = ready(&world, &mut app);

        let mut bo = Looks::with(bo_holds);
        let server = world.server();
        let followed = bo.follows(&server, 7);
        // The same card once more moves to the later record, and nobody is asked.
        let without_asking = told == by_itself || told == ContactsSee::NothingNew;
        assert_eq!(followed.takes.is_some_and(|takes| !takes.cards().is_empty()), without_asking, "{case}");
        let looked = bo.at(&server, Given::Text(text_of(&given)), AS_ANA);
        match told {
            ContactsSee::TakesItsPlace { .. } | ContactsSee::NothingNew => {
                let takes = takes(looked);
                assert_eq!((takes.contact(), takes.cards().len()), (7, 1), "{case}");
                assert_eq!(takes.cards()[0].carrier, id);
                takes.put(&mut bo.contacts).unwrap();
                assert_eq!(bo.held(7), [(0, true), (new_number(&new), false)], "{case}");
            }
            ContactsSee::Asked(why) => {
                let asks = asks(looked);
                assert_eq!((asks.why(), asks.whose()), (why, AS_ANA), "{case}");
                assert_eq!(asks.same_keys(), new.which == Which::Again, "{case}");
                assert_eq!(asks.code(), given.code);
                asks.by_hand(&mut bo.contacts).unwrap();
                assert_eq!(bo.held(7).last(), Some(&(new_number(&new), true)), "{case}");
            }
            other => panic!("{other:?}"),
        }
    }
}

fn new_number(new: &NewCard<'_>) -> u8 {
    u8::from(new.which == Which::Next)
}

/// Several cards, one after the other, and a note that waits in between.
#[test]
fn every_card_opens_what_the_one_before_said() {
    let (mut world, mut app, first) = with_card(true);
    let mut bo = Looks::with(world.placed(ANA, 0, &first));
    for number in 1..4 {
        let at = Some((200 + 10 * u32::from(number), 1));
        let form = if number == 2 { RecordAs::Hash } else { RecordAs::Whole };
        let (id, _) = records(&mut world, &mut app, &new(Which::Next, form), at);
        assert_eq!(app.book.cards().cards().last().unwrap().card().card().number(), number);
        if number == 2 {
            // Bo is given the one in between: only its hash is on the chain.
            let given = ready(&world, &mut app);
            let takes = takes(bo.at(&world.server(), Given::Text(text_of(&given)), AS_ANA));
            assert_eq!(takes.cards().iter().map(|c| c.card.number()).collect::<Vec<_>>(), [1, 2]);
            takes.put(&mut bo.contacts).unwrap();
            assert_eq!(bo.contacts[0].cards.last().unwrap().card.carrier, id);
        }
    }
    let takes = bo.follows(&world.server(), 7).takes.unwrap();
    takes.put(&mut bo.contacts).unwrap();
    assert_eq!(bo.held(7), [(0, true), (1, false), (2, false), (3, false)]);
    let followed = bo.follows(&world.server(), 7);
    assert!(followed.chain == ContactChain::Checked && followed.takes.is_none());
}

/// Without the promise too: the card that Bo has, once more on its own chain, is not a new one.
#[test]
fn the_same_card_without_the_promise_is_held_already() {
    let mut world = World::new();
    let first = world.records(ANA, Some((200, 1)), &card(ANA, 0, false), true);
    let again = world.records(ANA, Some((210, 1)), &card(ANA, 0, false), true);
    let mut bo = Looks::with(world.placed(ANA, 0, &first));
    let looked = bo.at(&world.server(), Given::Transaction(again), AS_ANA);
    assert!(matches!(looked, Ok(Looked::AlreadyHeld { contact: 7, in_use: true })), "{looked:?}");
}

/// Ana's chain broke: no private note and no card for anybody, until she records it again.
#[test]
fn after_a_break_the_card_is_recorded_before_a_private_note() {
    let (mut world, mut app, first) = with_card(true);
    assert_eq!(first_of(&world, &mut app), None);
    note(&mut world, &mut app, Some((210, 1)));
    breaks(&mut world, &mut app, Some((220, 1)));
    let bo_holds = world.placed(ANA, 0, &first);
    for with_note in [false, true] {
        if with_note {
            // A public note starts another chain, without the card.
            note(&mut world, &mut app, Some((221, 1)));
        }
        assert_eq!(private_to_bo(&world, &mut app).unwrap_err(), Refusal::RecordCardFirst);
        assert_eq!(first_of(&world, &mut app), Some(WhyRecord::ChainIsNotOpen));
        assert_eq!(gives(&world, &mut app).err(), Some(NoCard::RecordFirst(WhyRecord::ChainIsNotOpen)));
    }
    records(&mut world, &mut app, &AGAIN, Some((222, 1)));
    assert_eq!(first_of(&world, &mut app), None);
    assert!(private_to_bo(&world, &mut app).is_ok());
    let mut bo = Looks::with(bo_holds);
    let followed = bo.follows(&world.server(), 7);
    assert_eq!(followed.chain, ContactChain::Broken);
    // Nothing but that is saved.
    let takes = followed.takes.unwrap();
    assert!(takes.cards().is_empty() && takes.over == Some(Over::Broken) && !takes.stops);
}

/// The end of the notebook is no break.
#[test]
fn after_the_end_contacts_are_asked() {
    let (mut world, mut app, first) = with_card(true);
    world.ends(ANA, Some((210, 1)));
    let mut bo = Looks::with(world.placed(ANA, 0, &first));
    let (_, sees) = records(&mut world, &mut app, &AGAIN, Some((222, 1)));
    assert_eq!(sees, ContactsSee::Asked(WhyAsked::ChainEnded));
    let given = ready(&world, &mut app);
    let asks = asks(bo.at(&world.server(), Given::Text(text_of(&given)), AS_ANA));
    assert_eq!((asks.why(), asks.same_keys()), (WhyAsked::ChainEnded, true));
    assert_eq!(bo.follows(&world.server(), 7).chain, ContactChain::Ended);
}

/// A chain that is over stays so, whatever a server says later: until a person accepts a card by hand,
/// also the same one once more, which has to be compared again.
#[test]
fn a_chain_that_is_over_is_remembered_until_a_card_by_hand() {
    for (over, why) in [(Over::Broken, WhyAsked::ChainBroken), (Over::Ended, WhyAsked::ChainEnded)] {
        let (mut world, mut app, first) = with_card(true);
        let ana = world.placed(ANA, 0, &first);
        let before = world.clone();
        let (mut with_next, mut her_app, same) = with_card(true);
        assert_eq!(first, same);
        let (next, _) = records(&mut with_next, &mut her_app, &NEXT, Some((230, 1)));
        match over {
            Over::Broken => breaks(&mut world, &mut app, Some((210, 1))),
            Over::Ended => { world.ends(ANA, Some((210, 1))); }
        }
        let mut bo = Looks::with(ana.clone());
        bo.contacts[0].code_was_compared(&ana.card.hash(&ana.origin)).unwrap();
        let earlier = bo.contacts.clone();
        let late = Asks { whose: AS_ANA, card: ana.clone(), before: vec![], why, same_keys: true, of: Seen::of(&earlier) };

        // Both ways find it, and it is saved with the contact.
        refreshed(&world, &bo.contacts).1.take_over(&mut bo.contacts).unwrap();
        let mut followed = Looks { contacts: earlier, walks: CardWalks::new() };
        followed.follows(&world.server(), 7).takes.unwrap().put(&mut followed.contacts).unwrap();
        assert!(followed.follows(&world.server(), 7).takes.is_none(), "it is known by now");
        for contacts in [&bo.contacts, &followed.contacts] {
            assert_eq!((contacts[0].chain_is_over(), contacts[0].is_compared()), (Some(over), true));
        }
        bo.contacts = saved_and_read(&bo.contacts);
        let quiet = Server { no_spenders: true, ..world.server() };
        for server in [&quiet, &before.server()] {
            let mut bo_app = App::new(BO);
            bo_app.contacts = bo.contacts.clone();
            let state = bo_app.asks(&before.scan(BO), server);
            assert!(Over::of(state.contacts[0].chain).is_none());
            state.take_over(&mut bo.contacts).unwrap();
            assert_eq!(bo.contacts[0].chain_is_over(), Some(over));
        }
        assert_eq!(late.by_hand(&mut bo.contacts), Err(Late), "a look from before it was over");

        // The card in use once more: only when its chain is not over, to its end.
        let looked = bo.at(&world.server(), Given::Card(&ana), AS_ANA);
        assert!(matches!(looked, Ok(Looked::AlreadyHeld { contact: 7, in_use: true })), "{looked:?}");
        bo.walks = CardWalks::new();
        let looked = bo.at(&quiet, Given::Card(&ana), AS_ANA);
        assert!(matches!(looked, Err(NotAccepted::Unfinished(_))), "{looked:?}");
        let looked = bo.at(&before.server(), Given::Card(&ana), For::NewContact(8));
        assert!(matches!(looked, Ok(Looked::AlreadyHeld { contact: 7, in_use: true })), "{looked:?}");
        let again = asks(bo.at(&before.server(), Given::Card(&ana), AS_ANA));
        assert_eq!((again.why(), again.same_keys(), again.card_hash()), (why, true, ana.card.hash(&ana.origin)));
        let mut same = bo.contacts.clone();
        again.by_hand(&mut same).unwrap();
        assert!(same[0].cards.len() == 1 && same[0].trust == Trust::default(), "once, and to be compared");
        let mut bo_app = App::new(BO);
        bo_app.contacts = same.clone();
        bo_app.sees(&before).take_over(&mut same).unwrap();
        assert_eq!(same[0].chain_is_over(), None);

        // The next card on that chain is not taken over without asking either.
        let asked = asks(bo.at(&with_next.server(), Given::Transaction(next), AS_ANA));
        assert_eq!(asked.why(), why);
        asked.by_hand(&mut bo.contacts).unwrap();
        assert_eq!((bo.held(7), bo.contacts[0].chain_is_over()), (vec![(0, true), (1, true)], None));
    }
}

/// While a chain counts as over, a server that shows more of it brings no card: only a person takes the
/// next one, and with it what came before it.
#[test]
fn a_chain_that_is_over_brings_no_card_without_asking() {
    let (mut world, mut app, first) = with_card(true);
    let ana = world.placed(ANA, 0, &first);
    let (next, _) = records(&mut world, &mut app, &NEXT, Some((230, 1)));
    let (third, _) = records(&mut world, &mut app, &NEXT, Some((240, 1)));
    let mut bo = Looks::with(ana);
    assert_eq!(refreshed(&world, &bo.contacts).1.contacts[0].taken.len(), 2, "and else it does");
    bo.contacts[0].set_over(Over::Broken);
    let (_, state) = refreshed(&world, &bo.contacts);
    assert_eq!((state.contacts[0].taken.len(), state.contacts[0].not_taken), (0, None));
    state.take_over(&mut bo.contacts).unwrap();
    let followed = bo.follows(&world.server(), 7);
    assert!(followed.takes.is_none() && followed.not_taken.is_none());
    assert!(bo.contacts[0].cards.len() == 1 && !bo.contacts[0].is_stopped());
    for (given, held) in [(next, vec![(0, true), (1, true)]), (third, vec![(0, true), (1, false), (2, true)])] {
        let mut bo = Looks { contacts: bo.contacts.clone(), walks: CardWalks::new() };
        let asked = asks(bo.at(&world.server(), Given::Transaction(given), AS_ANA));
        assert_eq!(asked.why(), WhyAsked::ChainBroken);
        asked.by_hand(&mut bo.contacts).unwrap();
        assert_eq!((bo.held(7), bo.contacts[0].chain_is_over()), (held, None));
    }
}

/// That a server does not have the card where it has to be is remembered until one has it there, or a
/// person takes another. No answer is none of these.
#[test]
fn a_card_that_is_not_in_its_transaction_is_remembered_until_it_is_seen_there() {
    let (mut world, mut app, first) = with_card(true);
    let ana = world.placed(ANA, 0, &first);
    let gone = world.without(&first);
    let mut bo = Looks::with(ana.clone());
    let mut followed = Looks::with(ana);
    let one_more = |contacts: &mut Vec<Contact>, server: &Server| {
        let mut app = App::new(BO);
        app.contacts = contacts.clone();
        let state = app.asks(&world.scan(BO), server);
        state.take_over(contacts).unwrap();
        state.contacts[0].chain
    };
    assert_eq!(one_more(&mut bo.contacts, &gone.server()), ContactChain::NotRecorded);
    followed.follows(&gone.server(), 7).takes.unwrap().put(&mut followed.contacts).unwrap();
    assert!(followed.follows(&gone.server(), 7).takes.is_none(), "it is known by now");
    assert!(bo.contacts[0].is_not_recorded() && followed.contacts[0].is_not_recorded());

    bo.contacts = saved_and_read(&bo.contacts);
    let quiet = Server { no_spenders: true, silent: [first].into(), ..world.server() };
    assert_eq!(one_more(&mut bo.contacts, &quiet), ContactChain::NotChecked);
    assert!(followed.follows(&quiet, 7).takes.is_none());
    assert!(bo.contacts[0].is_not_recorded(), "no answer takes nothing back");
    let mut by_hand = Looks { contacts: bo.contacts.clone(), walks: CardWalks::new() };

    assert_eq!(one_more(&mut bo.contacts, &world.server()), ContactChain::Checked);
    followed.follows(&world.server(), 7).takes.unwrap().put(&mut followed.contacts).unwrap();
    assert!(!bo.contacts[0].is_not_recorded() && !followed.contacts[0].is_not_recorded());

    breaks(&mut world, &mut app, Some((210, 1)));
    let (after, _) = records(&mut world, &mut app, &AGAIN, Some((222, 1)));
    asks(by_hand.at(&world.server(), Given::Transaction(after), AS_ANA)).by_hand(&mut by_hand.contacts).unwrap();
    assert!(!by_hand.contacts[0].is_not_recorded());
}

/// Another own notebook is as much the owner's as the one that looks.
#[test]
fn a_card_with_something_of_another_own_notebook_is_not_taken_over() {
    let theirs = script(ANA2, RECEIVE, 3);
    let (world, mut bo, [one, two]) = cys_next_names(theirs.clone());
    let (server, others) = (world.server(), |card: &Card| card.mailbox_script() == theirs);
    let net = ChainClient::new(Named("a", &server), NET);
    let before = bo.contacts.clone();
    let reader = Reader { others: &others, ..bo_reads(&net, &before) };
    let looked = look_at_card(&reader, &mut bo.walks, Given::Transaction(one), AS_ANA);
    assert_eq!(looked.unwrap_err(), NotAccepted::OwnMailbox);
    let asked = asks(look_at_card(&reader, &mut bo.walks, Given::Transaction(two), AS_ANA));
    assert_eq!((asked.why(), asked.before.len()), (WhyAsked::NotTaken(NotTaken::Ours), 0));
    let followed = follow_contact(&reader, &mut bo.walks, 7).unwrap();
    assert_eq!(followed.not_taken, Some(NotTaken::Ours));
    followed.takes.unwrap().put(&mut bo.contacts).unwrap();
    assert!(bo.contacts[0].is_stopped() && bo.contacts[0].cards.len() == 1);
}

// --- a card that comes in ---

/// Ana's card 0 as Bo gets it, whole or as a file.
fn from_ana(whole: bool) -> (World, PlacedCard) {
    let (world, _, id) = with_card(whole);
    let placed = world.placed(ANA, 0, &id);
    (world, placed)
}

fn pointer(card: &PlacedCard) -> String {
    CardPointer { network: NET, txid: card.carrier }.to_text()
}

#[test]
fn what_is_no_card_is_refused() {
    let (world, card) = from_ana(false);
    let server = world.server();
    let mut bo = Looks::new();
    let refused = |why| NotAccepted::Refused(why);
    let other_net = |net| CardPointer { network: net, txid: card.carrier }.to_text();
    let (file, link) = (card.to_file(), card.to_link());
    for text in ["", "graffito:card/", "graffito:card/f/", "hello", &link[..link.len() - 1], &link[9..]] {
        assert_eq!(bo.at(&server, Given::Text(text), AS_NEW).unwrap_err(), refused(HandOverError::Unreadable));
    }
    let wrong_net = refused(HandOverError::Card(CardError::OtherNetwork));
    for net in [notes_core::Network::Mainnet, notes_core::Network::Testnet4] {
        assert_eq!(bo.at(&server, Given::Text(&other_net(net)), AS_NEW).unwrap_err(), wrong_net);
    }
    let mut mainnet = file.clone();
    mainnet[4] ^= 1;
    assert_eq!(bo.at(&server, Given::File(&mainnet), AS_NEW).unwrap_err(), wrong_net);
    let all = [notes_core::Network::Mainnet, notes_core::Network::Testnet4, notes_core::Network::Signet];
    let read = all.iter().find_map(|net| PlacedCard::from_file(&mainnet, *net).ok()).unwrap();
    assert_eq!(bo.at(&server, Given::Card(&read), AS_NEW).unwrap_err(), wrong_net);
    // Nobody was asked for any of these.
    assert!(server.asked.borrow().iter().all(|path| path == "/blocks/tip/height"));

    // Another name, promise, origin, or a key of somebody else, with the right transaction.
    let bos = who(CY).own.card(0, "Ana", true).unwrap();
    let mut others = vec![
        PlacedCard { card: card.card.with_promise(false), ..card.clone() },
        PlacedCard { card: who(ANA).own.card(0, "Anna", true).unwrap().card().clone(), ..card.clone() },
        PlacedCard { card: bos.card().clone(), ..card.clone() },
    ];
    let mut origin = card.clone();
    origin.origin[0] ^= 1;
    others.push(origin);
    for other in &others {
        for given in [Given::File(&other.to_file()), Given::Text(&other.to_link()), Given::Card(other)] {
            assert_eq!(bo.at(&server, given, AS_NEW).unwrap_err(), refused(HandOverError::NotRecorded));
        }
    }
    // A pointer to a hash, and to a transaction without a card.
    for txid in [card.carrier, split_outpoint(&card.origin).0] {
        let why = bo.at(&server, Given::Transaction(txid), AS_NEW).unwrap_err();
        assert_eq!(why, refused(HandOverError::NotRecorded));
    }
    assert!(bo.at(&server, Given::File(&file), AS_NEW).is_ok());
}

/// No answer is no card, and no reason to throw it away.
#[test]
fn an_answer_that_is_missing_or_made_up_gives_no_card() {
    for whole in [true, false] {
        let (world, card) = from_ana(whole);
        let link = if whole { pointer(&card) } else { card.to_link() };
        let before = split_outpoint(&card.origin).0;
        let mut bo = Looks::new();
        let mut ask = |change: &dyn Fn(&mut Server)| {
            let mut server = world.server();
            change(&mut server);
            bo.at(&server, Given::Text(&link), AS_NEW).unwrap_err()
        };
        for id in [card.carrier, before] {
            assert_eq!(ask(&|s| s.txs.retain(|t| t.tx.txid() != id)), unfinished(Unfinished::NotFound));
            assert_eq!(ask(&|s| s.silent.extend([id])), unfinished(Unfinished::NoAnswer));
            let other = world.txs[1].raw.clone();
            assert_eq!(ask(&|s| drop(s.bytes.insert(id, other.clone()))), unfinished(Unfinished::WrongAnswer));
            assert_eq!(ask(&|s| drop(s.bytes.insert(id, vec![1, 2]))), unfinished(Unfinished::WrongAnswer));
        }
        assert_eq!(ask(&|s| s.tip = None), unfinished(Unfinished::NoAnswer));
        let waits = |s: &mut Server| {
            s.txs.iter_mut().filter(|t| t.tx.txid() == card.carrier).for_each(|t| t.at = None);
        };
        assert_eq!(ask(&waits), unfinished(Unfinished::WaitsForABlock));
        // The id does not cover the signature, so a server can take it away.
        let mut unsigned: bitcoin::Transaction =
            bitcoin::consensus::deserialize(&world.get(&card.carrier).unwrap().raw).unwrap();
        unsigned.input[0].witness.clear();
        let unsigned = bitcoin::consensus::serialize(&unsigned);
        assert_eq!(ask(&|s| drop(s.bytes.insert(card.carrier, unsigned.clone()))), NotAccepted::NotSigned);
    }
}

#[test]
fn an_own_card_and_a_held_one_are_told_apart() {
    let mut world = World::new();
    let bos = world.records(BO, Some((200, 1)), &card(BO, 0, true), true);
    let ana = world.records(ANA, Some((201, 1)), &card(ANA, 0, true), true);
    let (bos, ana) = (world.placed(BO, 0, &bos), world.placed(ANA, 0, &ana));
    let server = world.server();
    let mut bo = Looks::new();
    assert!(matches!(bo.at(&server, Given::Text(&pointer(&bos)), AS_NEW), Ok(Looked::YourOwn)));
    // Also with another name, on the chain of somebody else.
    let mut copied = world.clone();
    let copy = who(BO).own.card(0, "Somebody", true).unwrap();
    let copy = copied.records(ANA, Some((202, 1)), &copy, true);
    assert!(matches!(bo.at(&copied.server(), Given::Transaction(copy), AS_NEW), Ok(Looked::YourOwn)));

    let mut bo = Looks::with(ana.clone());
    for whose in [For::NewContact(8), AS_ANA] {
        let looked = bo.at(&server, Given::Text(&pointer(&ana)), whose);
        assert!(matches!(looked, Ok(Looked::AlreadyHeld { contact: 7, in_use: true })));
    }
    // An older one never comes back into use.
    let next = world.records(ANA, Some((203, 1)), &card(ANA, 1, true), true);
    let next = world.placed(ANA, 1, &next);
    bo.contacts[0].cards.push(HeldCard { card: next.clone(), by_hand: false });
    let looked = bo.at(&world.server(), Given::Text(&pointer(&ana)), AS_ANA);
    assert!(matches!(looked, Ok(Looked::AlreadyHeld { contact: 7, in_use: false })));

    // The numbers have to be right.
    let server = world.server();
    for (whose, contacts) in [(AS_NEW, 1), (For::Contact(8), 1)] {
        assert_eq!(bo.contacts.len(), contacts);
        assert_eq!(bo.at(&server, Given::Card(&next), whose).unwrap_err(), NotAccepted::Number);
    }
    let cys_scan = world.scan(CY);
    let contacts = [contact(7, ana)];
    let net = ChainClient::new(Named("a", &server), NET);
    let cys_book = AddressBook::new(keys(CY).notebook()).unwrap();
    let bos_book = bo_reads(&net, &contacts).addresses;
    for (own, scan, addresses, is_right) in [
        (&who(CY).own, bos_scan(), bos_book, false),
        (&who(BO).own, &cys_scan, bos_book, false),
        (&who(BO).own, bos_scan(), &cys_book, false),
        (&who(BO).own, bos_scan(), bos_book, true),
    ] {
        let reader = Reader { own, scan, addresses, ..bo_reads(&net, &contacts) };
        let looked = look_at_card(&reader, &mut CardWalks::new(), Given::Card(&next), AS_ANA);
        assert_eq!(looked.err(), (!is_right).then_some(NotAccepted::MixedUp));
        let followed = follow_contact(&reader, &mut CardWalks::new(), 7);
        assert_eq!(followed.err(), (!is_right).then_some(NotAccepted::MixedUp));
    }
}

/// A card with an address of this notebook as its mailbox and foreign keys: notes to it would come
/// back, and somebody else could read them.
#[test]
fn a_card_with_an_own_mailbox_is_refused() {
    let (mut world, ..) = with_card(true);
    let mut bytes = card(ANA, 1, true).card().as_bytes().to_vec();
    bytes[2..22].copy_from_slice(&script(BO, RECEIVE, 6)[2..]);
    let forged = forged(&mut world, ANA, &bytes);
    let looked = Looks::new().at(&world.server(), Given::Transaction(forged), AS_NEW);
    assert_eq!(looked.unwrap_err(), NotAccepted::OwnMailbox);
}

/// One of them writes these bytes as a card, with a program of their own.
fn forged(world: &mut World, n: usize, bytes: &[u8]) -> Txid {
    forged_at(world, n, 300, bytes)
}

fn forged_at(world: &mut World, n: usize, height: u32, bytes: &[u8]) -> Txid {
    let id = world.records(n, Some((height, 1)), &card(n, 9, true), true);
    let record = [&[0xff, 1, 3][..], bytes].concat();
    let forged = world.made_wrong(n, &id, |tx| {
        let data = tx.output.iter_mut().filter(|o| o.script_pubkey.is_op_return());
        for (output, part) in data.zip(record.chunks(80)) {
            let push = bitcoin::script::PushBytesBuf::try_from(part.to_vec()).unwrap();
            output.script_pubkey = bitcoin::ScriptBuf::new_op_return(push);
        }
    });
    // The chain goes on at the change of this one.
    let (old, new) = (world.newest(n), passes_on_to(world.tx(&forged)).unwrap());
    let side = &mut world.sides[n];
    side.coins.iter_mut().filter(|coin| coin.outpoint == old).for_each(|coin| coin.outpoint = new);
    side.chain = notes_core::note_format::coins::OpenChain::At(new);
    forged
}

/// All cards of Cy, each with the commitment to the next, where these numbers name another
/// mailbox: what a contact can prepare with a program of their own.
fn cys_cards_with(mailboxes: &[(usize, Vec<u8>)]) -> OwnCards {
    let mut all: Vec<[u8; 20]> =
        (0..256).map(|number| script(CY, RECEIVE, 2 * number)[2..].try_into().unwrap()).collect();
    for (number, mailbox) in mailboxes {
        all[*number] = mailbox[2..].try_into().unwrap();
    }
    OwnCards::from_keys(keys(CY).cards(), &all.try_into().unwrap()).unwrap()
}

/// Bo has a card of Ana as contact 8 and one of Cy as contact 7. Cy's next card names a mailbox
/// that is not Cy's, and Cy recorded it on Cy's own chain, as every next card is.
fn cys_next_names(mailbox: Vec<u8>) -> (World, Looks, [Txid; 2]) {
    let (mut world, _, first) = with_card(true);
    let cards = cys_cards_with(&[(1, mailbox)]);
    let mut record = |number, at| world.records(CY, Some((at, 1)), &cards.card(number, "Cy", true).unwrap(), true);
    let (zero, one, two) = (record(0, 210), record(1, 220), record(2, 230));
    let mut bo = Looks::with(placed_at(&world, &zero));
    bo.contacts.push(contact(8, world.placed(ANA, 0, &first)));
    (world, bo, [one, two])
}

/// Bo's app with these contacts, after one refresh.
fn refreshed(world: &World, contacts: &[Contact]) -> (App, crate::notebook_state::NotebookState) {
    let mut app = App::new(BO);
    app.contacts = contacts.to_vec();
    let state = app.sees(world);
    (app, state)
}

/// What is taken over without asking passes what a card that is handed over has to pass. A card
/// that was refused does not come back when the reason is gone.
#[test]
fn a_next_card_with_an_address_of_somebody_else_is_not_taken_over() {
    let ours = (NotTaken::Ours, Some(NotAccepted::OwnMailbox));
    let mailboxes = [
        (script(BO, RECEIVE, 2), ours),
        (script(BO, RECEIVE, 1), ours),
        (script(BO, crate::notebook_account::CHANGE, 0), ours),
        // The mailbox of card 200.
        (script(BO, RECEIVE, 400), ours),
        (script(ANA, RECEIVE, 0), (NotTaken::OfContact(8), None)),
    ];
    for (i, (mailbox, (why, by_hand))) in mailboxes.into_iter().enumerate() {
        let (world, mut bo, [one, two]) = cys_next_names(mailbox);
        let server = world.server();
        match bo.at(&server, Given::Transaction(one), AS_ANA) {
            Ok(Looked::OfContact(8)) => assert_eq!(by_hand, None, "{i}"),
            looked => assert_eq!(looked.err(), by_hand, "{i}"),
        }
        let asked = asks(bo.at(&server, Given::Transaction(two), AS_ANA));
        assert_eq!(asked.why(), WhyAsked::NotTaken(why), "{i}");

        let zero = bo.contacts[0].cards[0].card.clone();
        bo.contacts[0].code_was_compared(&zero.card.hash(&zero.origin)).unwrap();
        let (mut app, state) = refreshed(&world, &bo.contacts);
        assert_eq!((state.contacts[0].taken.len(), state.contacts[0].not_taken), (0, Some(why)), "{i}");
        assert_eq!((state.contacts[1].taken.len(), state.contacts[1].not_taken), (0, None), "{i}");
        let followed = bo.follows(&server, 7);
        assert_eq!((followed.chain, followed.not_taken), (ContactChain::Checked, Some(why)), "{i}");

        state.take_over(&mut app.contacts).unwrap();
        followed.takes.unwrap().put(&mut bo.contacts).unwrap();
        for contacts in [&mut app.contacts, &mut bo.contacts] {
            assert!(contacts[0].cards.len() == 1 && contacts[0].is_stopped() && !contacts[1].is_stopped());
            contacts.remove(1);
        }
        let again = app.sees(&world);
        assert_eq!((again.contacts[0].taken.len(), again.contacts[0].not_taken), (0, Some(NotTaken::StoppedBefore)));
        let followed = bo.follows(&server, 7);
        assert!(followed.takes.is_none() && followed.not_taken == Some(NotTaken::StoppedBefore), "{i}");

        // The way out: a person accepts a later one.
        let asked = asks(bo.at(&server, Given::Transaction(two), AS_ANA));
        assert_eq!(asked.why(), WhyAsked::NotTaken(NotTaken::StoppedBefore));
        asked.by_hand(&mut bo.contacts).unwrap();
        assert_eq!(bo.held(7), [(0, true), (2, true)], "{i}");
        assert!(!bo.contacts[0].is_stopped() && !bo.contacts[0].is_compared());
        let followed = bo.follows(&server, 7);
        assert!(followed.takes.is_none() && followed.not_taken.is_none());
    }
}

/// An address that the notebook gave since the last scan is its own as well.
#[test]
fn an_address_that_is_newer_than_the_scan_is_our_own() {
    for (chain, index) in [(RECEIVE, 31), (crate::notebook_account::CHANGE, 31)] {
        let own = script(BO, chain, index);
        assert!(!bos_scan().is_own(&own));
        let (world, bo, [one, _]) = cys_next_names(own);
        let mut app = App::new(BO);
        let refused = |app: &mut App| {
            app.contacts = bo.contacts.clone();
            app.asks(bos_scan(), &world.server()).contacts[0].not_taken
        };
        // Not within reach: the notebook cannot have given it.
        assert_eq!(refused(&mut app), None);
        let before = app.book.addresses().clone();
        let mut after = before.clone();
        after.mark_used(chain, 15, true).unwrap();
        app.book.scanned(keys(BO), &before, after).unwrap();
        assert_eq!(refused(&mut app), Some(NotTaken::Ours));

        // Followed and handed over.
        let server = world.server();
        let net = ChainClient::new(Named("a", &server), NET);
        let reader = Reader { addresses: app.book.addresses(), ..bo_reads(&net, &bo.contacts) };
        let followed = follow_contact(&reader, &mut CardWalks::new(), 7).unwrap();
        assert_eq!(followed.not_taken, Some(NotTaken::Ours));
        let looked = look_at_card(&reader, &mut CardWalks::new(), Given::Transaction(one), AS_ANA);
        assert_eq!(looked.unwrap_err(), NotAccepted::OwnMailbox);
    }
}

/// A key of this notebook in a card with another mailbox.
#[test]
fn a_card_with_an_own_key_is_refused() {
    let own = card(BO, 3, true).card().as_bytes().to_vec();
    for part in [22..22 + 1216, 1238..1270] {
        let (mut world, ..) = with_card(true);
        let mut bytes = card(CY, 1, true).card().as_bytes().to_vec();
        bytes[part.clone()].copy_from_slice(&own[part]);
        let forged = forged(&mut world, CY, &bytes);
        let looked = Looks::new().at(&world.server(), Given::Transaction(forged), AS_NEW);
        assert_eq!(looked.unwrap_err(), NotAccepted::OwnMailbox);
    }
}

/// A card that has a key of an older one of the same contact is none that this format makes.
#[test]
fn a_next_card_with_an_old_mailbox_is_not_taken_over() {
    let mut world = World::new();
    let cards = cys_cards_with(&[(2, script(CY, RECEIVE, 0))]);
    let mut record = |number, at| world.records(CY, Some((at, 1)), &cards.card(number, "Cy", true).unwrap(), true);
    let (zero, _, two) = (record(0, 210), record(1, 220), record(2, 230));
    let mut bo = Looks::with(placed_at(&world, &zero));
    let (mut app, state) = refreshed(&world, &bo.contacts);
    state.take_over(&mut app.contacts).unwrap();
    let asked = asks(bo.at(&world.server(), Given::Transaction(two), AS_ANA));
    assert_eq!(asked.why(), WhyAsked::NotTaken(NotTaken::OldKeys));
    let followed = bo.follows(&world.server(), 7);
    followed.takes.unwrap().put(&mut bo.contacts).unwrap();
    for (contact, why) in [(&app.contacts[0], state.contacts[0].not_taken), (&bo.contacts[0], followed.not_taken)] {
        assert_eq!(why, Some(NotTaken::OldKeys));
        assert_eq!(contact.cards.last().unwrap().card.card.number(), 1);
    }
    // What came before the refused card comes with one by hand, and nothing else.
    let mut bo = Looks::with(placed_at(&world, &zero));
    let asked = asks(bo.at(&world.server(), Given::Transaction(two), AS_ANA));
    asked.by_hand(&mut bo.contacts).unwrap();
    assert_eq!(bo.held(7), [(0, true), (1, false), (2, true)]);
}

/// Cy's card says that Ana's card 1 comes next, as Ana's own card 0 does, and Cy records a copy of
/// it on Cy's chain.
fn cy_names_anas_next(anas_promise: bool) -> (World, PlacedCard, [Txid; 3]) {
    let mut world = World::new();
    let ana = world.records(ANA, Some((200, 1)), &card(ANA, 0, anas_promise), true);
    let ana = world.placed(ANA, 0, &ana);
    let mut bytes = card(CY, 0, true).card().as_bytes().to_vec();
    bytes[1270..1302].copy_from_slice(&ana.card.as_bytes()[1270..1302]);
    let cy = forged(&mut world, CY, &bytes);
    let copy = world.records(CY, Some((310, 1)), &card(ANA, 1, anas_promise), true);
    let real = world.records(ANA, Some((320, 1)), &card(ANA, 1, anas_promise), true);
    (world, ana, [cy, copy, real])
}

/// Two contacts name the same card: neither gets it without asking, whatever their order, and the
/// person can still accept the real one.
#[test]
fn a_card_that_two_contacts_name_is_asked_about() {
    let (world, ana, [cy, copy, real]) = cy_names_anas_next(true);
    let server = world.server();
    let cy = contact(7, placed_at(&world, &cy));
    let ana = contact(8, ana);
    for contacts in [vec![cy.clone(), ana.clone()], vec![ana.clone(), cy.clone()]] {
        let mut bo = Looks { contacts, ..Looks::new() };
        let (mut app, state) = refreshed(&world, &bo.contacts);
        for (found, contact) in state.contacts.iter().zip(&bo.contacts) {
            let other = 15 - contact.number;
            assert_eq!((found.taken.len(), found.not_taken), (0, Some(NotTaken::NamedBy(other))));
        }
        state.take_over(&mut app.contacts).unwrap();
        assert!(app.contacts.iter().all(|contact| contact.is_stopped() && contact.cards.len() == 1));
        assert_eq!(bo.follows(&server, 7).not_taken, Some(NotTaken::NamedBy(8)));
        assert_eq!(bo.follows(&server, 8).not_taken, Some(NotTaken::NamedBy(7)));

        // Each is on the chain of one of them.
        assert!(matches!(bo.at(&server, Given::Transaction(copy), For::Contact(8)), Ok(Looked::OfContact(7))));
        let asked = asks(bo.at(&server, Given::Transaction(real), For::Contact(8)));
        assert_eq!(asked.why(), WhyAsked::NotTaken(NotTaken::NamedBy(7)));
        asked.by_hand(&mut bo.contacts).unwrap();
        assert_eq!(bo.held(8), [(0, true), (1, true)]);
        assert_eq!(bo.follows(&server, 7).not_taken, Some(NotTaken::OfContact(8)));
    }
    // Ana is no contact yet: her card is not said to be Cy's, and Cy's copy is.
    let mut bo = Looks { contacts: vec![cy], ..Looks::new() };
    let asked = asks(bo.at(&server, Given::Transaction(real), For::NewContact(8)));
    assert_eq!(asked.why(), WhyAsked::NotTaken(NotTaken::NamedBy(7)));
    assert!(matches!(bo.at(&server, Given::Transaction(copy), For::NewContact(8)), Ok(Looked::OfContact(7))));
    asked.by_hand(&mut bo.contacts).unwrap();
    assert_eq!(bo.held(8), [(1, true)]);
    // While the server does not say how Cy's chain goes on, there is no answer.
    let quiet = Server { no_spenders: true, ..world.server() };
    let mut bo = Looks { contacts: vec![bo.contacts[0].clone()], ..Looks::new() };
    let looked = bo.at(&quiet, Given::Transaction(real), For::NewContact(8));
    assert_eq!(looked.unwrap_err(), unfinished(Unfinished::ChainNotChecked));
}

/// Somebody who is no contact copied what B's card says of the next one, and is a contact too. B's
/// next card is still called B's, wherever the other one stands in the list.
#[test]
fn a_contact_who_names_the_card_too_does_not_hide_whose_it_is() {
    let (mut world, ana, [cy, copy, real]) = cy_names_anas_next(true);
    let server = world.server();
    let (cy, ana) = (contact(7, placed_at(&world, &cy)), contact(8, ana));
    let third = world.records(ANA2, Some((330, 1)), &card(ANA2, 0, true), true);
    let third = contact(9, placed_at(&world, &third));
    for contacts in [vec![cy.clone(), ana.clone(), third.clone()], vec![third.clone(), ana.clone(), cy.clone()]] {
        for whose in [For::NewContact(6), For::Contact(9)] {
            let mut bo = Looks { contacts: contacts.clone(), ..Looks::new() };
            let looked = bo.at(&world.server(), Given::Transaction(real), whose);
            assert!(matches!(looked, Ok(Looked::OfContact(8))), "{looked:?}");
            let looked = bo.at(&world.server(), Given::Transaction(copy), whose);
            assert!(matches!(looked, Ok(Looked::OfContact(7))), "{looked:?}");
        }
        // One chain has no answer: it is not said to be nobody's, and the proof of the other counts.
        let coin = |contact: &Contact| passes_on_to(world.tx(&contact.cards[0].card.carrier)).unwrap();
        let silent = [(&ana, real, None), (&ana, copy, Some(7)), (&cy, real, Some(8)), (&cy, copy, None)];
        for (silent, given, of) in silent {
            let mut server = server.clone();
            server.spender.insert(coin(silent), Spender::NotKnown);
            let looked = Looks { contacts: contacts.clone(), ..Looks::new() }
                .at(&server, Given::Transaction(given), For::NewContact(6));
            match (looked, of) {
                (Ok(Looked::OfContact(found)), Some(of)) => assert_eq!(found, of),
                (looked, _) => assert_eq!((looked.err(), of), (Some(unfinished(Unfinished::ChainNotChecked)), None)),
            }
        }
    }
    // The next step of a chain that names it waits. The card is in a block, so it is not after that
    // step, and nobody can hold it up by letting a step wait: the person is asked, and told who.
    let after = cy.cards[0].card.carrier;
    let step = split_outpoint(&world.tx(&copy).inputs()[0].spends).0;
    assert_eq!(step, after);
    world.is_at(&copy, None);
    let named = WhyAsked::NotTaken(NotTaken::NamedBy(7));
    for (contacts, whose) in [(vec![cy.clone()], For::NewContact(6)), (vec![cy, ana], For::Contact(8))] {
        let mut bo = Looks { contacts, ..Looks::new() };
        let asked = asks(bo.at(&world.server(), Given::Transaction(real), whose));
        assert_eq!((asked.whose(), asked.why()), (whose, named));
        asked.by_hand(&mut bo.contacts).unwrap();
    }
}

// --- one result, whatever the way ---

/// What a chain has in the place of its next card. All but the hash can be made by everybody with
/// a program of their own.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    Own,
    /// The own one, and only its hash is on the chain.
    OwnHash,
    /// That of somebody else with the same number.
    Copy(usize),
    /// An own one with the mailbox of this card of somebody else.
    Mailbox(usize, usize),
}

/// Ana, Cy and Ana's other notebook, each with a chain. Bo has card 0 of each.
struct Chains {
    world: World,
    /// The records after card 0.
    later: Vec<Vec<Txid>>,
    contacts: Vec<Contact>,
}

const THREE: [usize; 3] = [ANA, CY, ANA2];

impl Chains {
    /// Each one can copy from those before it.
    fn new(chains: [&[Part]; 3]) -> Self {
        use sha2::Digest;
        let mut world = World::new();
        let mut made: BTreeMap<usize, Vec<Vec<u8>>> = BTreeMap::new();
        let (mut later, mut contacts) = (Vec::new(), Vec::new());
        for (n, parts) in THREE.into_iter().zip(chains) {
            let mut cards: Vec<Vec<u8>> = Vec::new();
            for (number, part) in parts.iter().enumerate() {
                let mut own = card(n, number as u8, true).card().as_bytes().to_vec();
                match part {
                    Part::Own | Part::OwnHash => {}
                    Part::Copy(of) => own.clone_from(&made[of][number]),
                    Part::Mailbox(of, which) => own[2..22].copy_from_slice(&made[of][*which][2..22]),
                }
                cards.push(own);
            }
            for at in (1..cards.len()).rev().filter(|at| !matches!(parts[at - 1], Part::Copy(_))) {
                let next = sha2::Sha256::digest([&b"graffito/r1/next-card\0"[..], &cards[at][..1302]].concat());
                cards[at - 1][1270..1302].copy_from_slice(&next);
            }
            let height = |at: usize| 200 + 10 * at as u32 + n as u32;
            let ids: Vec<Txid> = cards.iter().zip(parts).enumerate().map(|(at, (bytes, part))| match part {
                Part::OwnHash => world.records(n, Some((height(at), 1)), &card(n, at as u8, true), false),
                _ => forged_at(&mut world, n, height(at), bytes),
            }).collect();
            made.insert(n, cards);
            contacts.push(contact(n as u32, placed_at(&world, &ids[0])));
            later.push(ids[1..].to_vec());
        }
        Chains { world, later, contacts }
    }

    /// While only so many records of each are there.
    fn with(&self, shown: [usize; 3]) -> World {
        let hidden: Vec<Txid> =
            self.later.iter().zip(shown).flat_map(|(ids, shown)| ids.iter().skip(shown).copied()).collect();
        let mut world = self.world.clone();
        world.txs.retain(|t| !hidden.contains(&t.tx.txid()));
        world
    }

    /// The cards up to the last one that has another behind it and only its hash on the chain are
    /// handed over: else nobody could go on. Gives how many of each.
    fn hand_over_hidden(&mut self, chains: [&[Part]; 3]) -> [usize; 3] {
        let server = self.world.server();
        let mut bo = Looks { contacts: self.contacts.clone(), ..Looks::new() };
        let mut handed = [0; 3];
        for (at, parts) in chains.into_iter().enumerate() {
            let n = THREE[at];
            handed[at] = parts[..parts.len() - 1].iter().rposition(|part| *part == Part::OwnHash).unwrap_or(0);
            for (number, part) in parts.iter().enumerate().take(handed[at] + 1).skip(1) {
                let id = self.later[at][number - 1];
                let card = match part {
                    Part::OwnHash => self.world.placed(n, number as u8, &id),
                    _ => placed_at(&self.world, &id),
                };
                let looked = bo.at(&server, Given::Card(&card), For::Contact(n as u32));
                takes(looked).put(&mut bo.contacts).unwrap();
            }
        }
        self.contacts = bo.contacts;
        handed
    }

    fn in_order(&self, order: &[usize]) -> Vec<Contact> {
        order.iter().map(|at| self.contacts[*at].clone()).collect()
    }
}

/// The number, the transactions of the cards, and whether the next one was refused.
type Held = Vec<(u32, Vec<Txid>, bool)>;

fn what_they_hold(contacts: &[Contact]) -> Held {
    let cards = |contact: &Contact| contact.cards.iter().map(|held| held.card.carrier).collect();
    let mut all: Held = contacts.iter().map(|c| (c.number, cards(c), c.is_stopped())).collect();
    all.sort();
    // Whatever the way: no two can be mistaken for each other.
    for (i, a) in contacts.iter().enumerate() {
        for b in &contacts[i + 1..] {
            let share = |x: &HeldCard| b.cards.iter().any(|y| share_a_key(&x.card.card, &y.card.card));
            assert!(!a.cards.iter().any(share), "{all:?}");
        }
    }
    all
}

/// One refresh of an app that was just started, put to these contacts, and why it stopped, by
/// number.
fn refresh_once(app: &mut App, server: &Server, contacts: &mut [Contact]) -> Vec<(u32, Option<NotTaken>)> {
    app.session = crate::notebook_state::Session::new(keys(BO));
    app.contacts = contacts.to_vec();
    let state = app.asks(bos_scan(), server);
    state.take_over(contacts).unwrap();
    let mut why: Vec<_> = state.contacts.iter().map(|found| (found.contact, found.not_taken)).collect();
    why.sort_by_key(|(number, _)| *number);
    why
}

/// A refresh finds for each contact what a look along the chain of that one finds.
fn same_as_followed(app: &mut App, server: &Server, contacts: &[Contact]) -> Result<(), String> {
    app.session = crate::notebook_state::Session::new(keys(BO));
    app.contacts = contacts.to_vec();
    let state = app.asks(bos_scan(), server);
    let mut bo = Looks { contacts: contacts.to_vec(), ..Looks::new() };
    let ids = |cards: &[PlacedCard]| cards.iter().map(|card| card.carrier).collect::<Vec<_>>();
    for found in &state.contacts {
        let followed = bo.follows(server, found.contact);
        let there = followed.takes.as_ref().map(|takes| ids(takes.cards())).unwrap_or_default();
        let (one, other) =
            ((found.chain, ids(&found.taken), found.not_taken), (followed.chain, there, followed.not_taken));
        if one != other {
            return Err(format!("contact {}: a refresh finds {one:?}, a look {other:?}", found.contact));
        }
    }
    Ok(())
}

const ORDERS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];

/// Every way through one world has to take what one refresh takes. Gives in how many orders of
/// arrival a card came before what speaks against it.
fn every_way(app: &mut App, parts: [&[Part]; 3]) -> Result<usize, String> {
    let mut chains = Chains::new(parts);
    let handed = chains.hand_over_hidden(parts);
    let all = [0, 1, 2].map(|n| chains.later[n].len());
    let mut known: BTreeMap<[usize; 3], Held> = BTreeMap::new();
    let mut at_once = |app: &mut App, shown: [usize; 3]| {
        let new = || {
            let mut contacts = chains.contacts.clone();
            refresh_once(app, &chains.with(shown).server(), &mut contacts);
            what_they_hold(&contacts)
        };
        known.entry(shown).or_insert_with(new).clone()
    };
    let right = at_once(app, all);
    let server = chains.world.server();
    let same = |way: &str, held: &Held| {
        if *held == right { Ok(()) } else { Err(format!("{parts:?}, {way}: {held:?}, not {right:?}")) }
    };
    let mut why = None;
    let mut compared = Vec::new();
    for order in ORDERS {
        let mut contacts = chains.in_order(&order);
        let found = refresh_once(app, &server, &mut contacts);
        same("order", &what_they_hold(&contacts))?;
        if *why.get_or_insert_with(|| found.clone()) != found {
            return Err(format!("{parts:?}: {why:?}, {found:?}"));
        }

        let mut bo = Looks { contacts: chains.in_order(&order), ..Looks::new() };
        for number in order.iter().chain(&order).map(|at| THREE[*at] as u32) {
            if let Some(takes) = bo.follows(&server, number).takes {
                takes.put(&mut bo.contacts).unwrap();
            }
        }
        same("followed", &what_they_hold(&bo.contacts))?;

        // Handed over one by one. A refusal is not remembered here.
        let mut bo = Looks { contacts: chains.in_order(&order), ..Looks::new() };
        for at in order {
            for id in &chains.later[at][handed[at]..] {
                let now = what_they_hold(&bo.contacts);
                if !compared.contains(&now) {
                    same_as_followed(app, &server, &bo.contacts).map_err(|wrong| format!("{parts:?}: {wrong}"))?;
                    compared.push(now);
                }
                match bo.at(&server, Given::Transaction(*id), For::Contact(THREE[at] as u32)) {
                    Ok(Looked::Takes(takes)) => takes.put(&mut bo.contacts).unwrap(),
                    Ok(Looked::Asks(_) | Looked::OfContact(_)) | Err(NotAccepted::Refused(_)) => break,
                    looked => panic!("{looked:?}"),
                }
            }
        }
        let mut held = what_they_hold(&bo.contacts);
        held.iter_mut().zip(&right).for_each(|(held, right)| held.2 = right.2);
        same("handed over", &held)?;
    }

    // The records come one after the other, with a refresh after each.
    let mut too_late = 0;
    for (i, order) in ORDERS.into_iter().enumerate() {
        let one_each: Vec<usize> = [order, order].concat();
        let in_a_row = order.iter().flat_map(|at| [*at, *at]).collect();
        let (mut shown, mut contacts) = (handed, chains.contacts.clone());
        let (mut before, mut is_taken_back) = (at_once(app, shown), false);
        for at in if i % 2 == 0 { one_each } else { in_a_row } {
            if shown[at] == all[at] {
                continue;
            }
            shown[at] += 1;
            refresh_once(app, &chains.with(shown).server(), &mut contacts);
            let now = at_once(app, shown);
            is_taken_back |= before.iter().zip(&now).any(|(b, n)| !n.1.starts_with(&b.1));
            before = now;
        }
        // Also here no two share a card.
        let held = what_they_hold(&contacts);
        if is_taken_back {
            too_late += 1;
        } else {
            same(&format!("one by one {order:?}"), &held)?;
        }
    }
    Ok(too_late)
}

/// What is taken over depends on what the chains have, not on the order of the contacts, nor on
/// how many looks it took or which. Only what is not there yet cannot count: then the first one
/// has the card, and the later one is refused.
#[test]
fn every_way_takes_the_same_cards() {
    use Part::{Copy, Mailbox, Own, OwnHash};
    let worlds: [[&[Part]; 3]; 12] = [
        [&[Own, Own, OwnHash], &[Own, Own, Own], &[Own, Own, Own]],
        [&[Own, Own, OwnHash], &[Own, Own, Copy(ANA)], &[Own, Own, Own]],
        [&[Own, Own, OwnHash], &[Own, Own, Own], &[Own, Own, Copy(ANA)]],
        [&[Own, Own, OwnHash], &[Own, Copy(ANA)], &[Own, Own, Copy(ANA)]],
        [&[Own, Own, OwnHash], &[Own, Mailbox(ANA, 2), Own], &[Own, Mailbox(ANA, 2), Own]],
        [&[Own, Own, Own], &[Own, Copy(ANA), Copy(ANA)], &[Own, Copy(CY)]],
        [&[Own, Own, Own], &[Own, Mailbox(ANA, 1), Own], &[Own, Mailbox(CY, 2), Own]],
        [&[Own, Own, Own], &[Own, Own, Mailbox(ANA, 1)], &[Own, Mailbox(CY, 1)]],
        // A card is on the way of which the chain has only the hash.
        [&[Own, OwnHash, Own], &[Own, OwnHash, OwnHash, Own], &[Own, Own, OwnHash, Own]],
        [&[Own, OwnHash, Own], &[Own, Own, Copy(ANA)], &[Own, Own, Own]],
        [&[Own, OwnHash, Own, Own], &[Own, Own, Mailbox(ANA, 2)], &[Own, OwnHash, Own]],
        [&[Own, OwnHash, Own], &[Own, Mailbox(ANA, 2), Own], &[Own, Own, Copy(ANA)]],
    ];
    let mut app = App::new(BO);
    let too_late = worlds.map(|parts| every_way(&mut app, parts).unwrap_or_else(|wrong| panic!("{wrong}")));
    // Without a quarrel none is. In most worlds both happen.
    assert_eq!((too_late[0], too_late[8]), (0, 0));
    assert!(too_late.iter().sum::<usize>() > 0 && too_late.iter().any(|late| (1..6).contains(late)), "{too_late:?}");
}

/// The small case of it. Ana's chain has card 1, and of card 2 only the hash. Cy has the file of
/// card 2, names it, and records a copy.
#[test]
fn a_card_that_is_taken_now_names_the_next_one_too() {
    let chains = Chains::new([
        &[Part::Own, Part::Own, Part::OwnHash],
        &[Part::Own, Part::Own, Part::Copy(ANA)],
        &[Part::Own],
    ]);
    let (server, mut app) = (chains.world.server(), App::new(BO));
    for order in [[0, 1, 2], [2, 1, 0]] {
        let mut contacts = chains.in_order(&order);
        let why = refresh_once(&mut app, &server, &mut contacts);
        assert_eq!(why, [(ANA as u32, None), (ANA2 as u32, None), (CY as u32, Some(NotTaken::NamedBy(ANA as u32)))]);
        let held: Vec<_> = what_they_hold(&contacts).into_iter().map(|(_, cards, _)| cards.len()).collect();
        assert_eq!(held, [2, 1, 2]);
    }
}

/// Nobody can keep the promise of 7.8 from a contact by naming the card that is in use.
#[test]
fn the_promise_arrives_although_somebody_names_the_card() {
    let (mut world, _, [cy, _, real]) = cy_names_anas_next(false);
    let held = placed_at(&world, &real);
    let promise = world.records(ANA, Some((330, 1)), &card(ANA, 1, true), false);
    let mut bo = Looks { contacts: vec![contact(7, placed_at(&world, &cy)), contact(8, held)], ..Looks::new() };
    let (_, state) = refreshed(&world, &bo.contacts);
    assert_eq!((state.contacts[1].taken.len(), state.contacts[1].not_taken), (1, None));
    let followed = bo.follows(&world.server(), 8);
    assert_eq!((followed.takes.unwrap().cards()[0].carrier, followed.not_taken), (promise, None));
}

/// In one refresh two contacts would get cards with the same mailbox. The order decides nothing.
#[test]
fn two_contacts_do_not_get_one_mailbox_at_the_same_time() {
    let (mut world, mut bo, _) = cys_next_names(script(ANA, RECEIVE, 2));
    world.records(ANA, Some((300, 1)), &card(ANA, 1, true), true);
    for _ in 0..2 {
        let (_, state) = refreshed(&world, &bo.contacts);
        for found in &state.contacts {
            assert_eq!((found.taken.len(), found.not_taken), (0, Some(NotTaken::OfContact(15 - found.contact))));
        }
        bo.contacts.reverse();
    }
}

/// The same person in two notebooks: nothing is refused. The same notebook as two contacts: the
/// one with the older card stops before the card that the other one has, and is told; the other
/// one goes on.
#[test]
fn a_person_can_be_two_contacts() {
    let mut world = World::new();
    let mut record = |n, number: u8| {
        let at = 200 + 10 * u32::from(number) + n as u32;
        world.records(n, Some((at, 1)), &card(n, number, true), true)
    };
    let ids: Vec<Txid> = (0..4).map(|number| record(ANA, number)).collect();
    let others: Vec<Txid> = (0..2).map(|number| record(ANA2, number)).collect();
    let server = world.server();
    let mut bo = Looks::new();
    for (number, id) in [(7, ids[0]), (8, others[0]), (9, ids[2])] {
        let asked = asks(bo.at(&server, Given::Transaction(id), For::NewContact(number)));
        assert_eq!(asked.why(), WhyAsked::NewContact);
        asked.by_hand(&mut bo.contacts).unwrap();
    }
    let (mut app, state) = refreshed(&world, &bo.contacts);
    state.take_over(&mut app.contacts).unwrap();
    for number in 7..10 {
        let followed = bo.follows(&server, number);
        assert_eq!(followed.not_taken, (number == 7).then_some(NotTaken::OfContact(9)));
        followed.takes.unwrap().put(&mut bo.contacts).unwrap();
    }
    assert_eq!(state.contacts.iter().map(|found| found.not_taken).collect::<Vec<_>>(), [
        Some(NotTaken::OfContact(9)),
        None,
        None
    ]);
    let refreshed = Looks { contacts: app.contacts, ..Looks::new() };
    for bo in [&bo, &refreshed] {
        assert_eq!(bo.held(7), [(0, true), (1, false)]);
        assert_eq!(bo.held(8), [(0, true), (1, false)]);
        assert_eq!(bo.held(9), [(2, true), (3, false)]);
        assert_eq!(bo.contacts.iter().map(Contact::is_stopped).collect::<Vec<_>>(), [true, false, false]);
    }
}

/// What a refresh found is not put to contacts that changed since.
#[test]
fn an_old_refresh_changes_no_contact() {
    let (mut world, mut app, first) = with_card(true);
    let ana = contact(7, world.placed(ANA, 0, &first));
    let (next, _) = records(&mut world, &mut app, &NEXT, Some((230, 1)));
    let (_, state) = refreshed(&world, std::slice::from_ref(&ana));
    let mut changed = vec![ana.clone(), contact(8, placed_at(&world, &next))];
    assert_eq!(state.take_over(&mut changed), Err(Late));
    let mut stopped = ana.clone();
    stopped.trust.stopped = true;
    assert_eq!(state.take_over(std::slice::from_mut(&mut stopped)), Err(Late));
    assert!(changed[0].cards.len() == 1 && stopped.cards.len() == 1);
    let mut same = [ana];
    state.take_over(&mut same).unwrap();
    assert_eq!(state.take_over(&mut same), Err(Late));
    assert_eq!(same[0].cards.len(), 2);
}

// --- compared ---

/// "Compared" is of one card. It stays with what comes without asking, and ends with a card by
/// hand, also for one that got into the list in another way.
#[test]
fn compared_is_of_the_card_that_was_compared() {
    let (mut world, mut app, first) = with_card(true);
    let ana = world.placed(ANA, 0, &first);
    let hash = |card: &PlacedCard| card.card.hash(&card.origin);
    let mut bo = Looks::new();
    asks(bo.at(&world.server(), Given::Card(&ana), AS_NEW)).by_hand(&mut bo.contacts).unwrap();
    assert!(!bo.contacts[0].is_compared());
    assert_eq!(bo.contacts[0].code_was_compared(&[7; 32]), Err(Late));
    assert!(!bo.contacts[0].is_compared());
    bo.contacts[0].code_was_compared(&hash(&ana)).unwrap();
    assert!(bo.contacts[0].is_compared());

    records(&mut world, &mut app, &NEXT, Some((220, 1)));
    bo.follows(&world.server(), 7).takes.unwrap().put(&mut bo.contacts).unwrap();
    assert!(bo.contacts[0].is_compared() && bo.contacts[0].cards.len() == 2);
    // The old code was on the screen when the new card came.
    assert_eq!(bo.contacts[0].code_was_compared(&hash(&ana)), Err(Late));

    breaks(&mut world, &mut app, Some((230, 1)));
    let (after, _) = records(&mut world, &mut app, &NEXT, Some((240, 1)));
    let mut other = bo.contacts[0].clone();
    other.cards.push(HeldCard { card: placed_at(&world, &after), by_hand: true });
    assert!(!other.is_compared());
    asks(bo.at(&world.server(), Given::Transaction(after), AS_ANA)).by_hand(&mut bo.contacts).unwrap();
    assert!(!bo.contacts[0].is_compared());
    assert!(bo.contacts[0].trust == Trust::default());
    bo.contacts[0].code_was_compared(&hash(&placed_at(&world, &after))).unwrap();
    assert!(bo.contacts[0].is_compared());

    // A saved form that does not say how a card was accepted: its own code has to be compared.
    let (mut silent, next) = (bo.contacts[0].clone(), world.placed(ANA, 0, &first));
    for (by_hand, is_compared) in [(Some(false), true), (Some(true), false), (None, false)] {
        silent.cards.push(HeldCard::from_saved(next.clone(), by_hand));
        assert_eq!(silent.is_compared(), is_compared, "{by_hand:?}");
        silent.cards.pop();
    }

    // Saved and read again, and what cannot be read.
    let saved = serde_json::to_string(&bo.contacts[0].trust).unwrap();
    let mut read = bo.contacts[0].clone();
    read.trust = serde_json::from_str(&saved).unwrap();
    assert!(read.is_compared() && !read.is_stopped());
    for (text, stopped) in [
        ("{}", false),
        ("null", false),
        ("true", false),
        (r#"{"compared":true}"#, false),
        (r#"{"compared":"yes","stopped":true}"#, true),
        (r#"{"compared":"00","stopped":"maybe","new":1}"#, true),
    ] {
        read.trust = serde_json::from_str(text).unwrap();
        assert_eq!((read.is_compared(), read.is_stopped()), (false, stopped), "{text}");
        assert_eq!(read.chain_is_over(), None, "{text}");
    }
    for (text, over) in [(r#""ended""#, Some(Over::Ended)), (r#""broken""#, Some(Over::Broken)), ("null", None), ("7", Some(Over::Broken))] {
        let trust: Trust = serde_json::from_str(&format!(r#"{{"over":{text}}}"#)).unwrap();
        assert_eq!(trust.over, over, "{text}");
    }
    for (text, is_so) in [("false", false), ("true", true), ("null", true), ("7", true)] {
        let trust: Trust = serde_json::from_str(&format!(r#"{{"not_recorded":{text}}}"#)).unwrap();
        assert!(trust.not_recorded == is_so && !trust.stopped, "{text}");
    }
}

/// A card that belongs with one contact is not put to another, or two would share a chain and no
/// note could be told from either.
#[test]
fn the_card_of_one_contact_is_not_put_to_another() {
    let (mut world, mut app, first) = with_card(true);
    let ana = world.placed(ANA, 0, &first);
    let cys = world.records(CY, Some((202, 1)), &card(CY, 0, true), true);
    let cys = world.placed(CY, 0, &cys);
    let mut bo = Looks::with(ana);
    bo.contacts.push(contact(9, cys));
    let (next, _) = records(&mut world, &mut app, &NewCard { name: "Cy", ..NEXT }, Some((230, 1)));
    let server = world.server();
    for whose in [For::NewContact(8), For::Contact(9)] {
        assert!(matches!(bo.at(&server, Given::Transaction(next), whose), Ok(Looked::OfContact(7))));
    }
    assert!(bo.at(&server, Given::Transaction(next), AS_ANA).is_ok());
    // After a break: the next card, which no chain says is Ana's, and the same one once more.
    breaks(&mut world, &mut app, Some((240, 1)));
    let (after, _) = records(&mut world, &mut app, &NEXT, Some((241, 1)));
    let (again, _) = records(&mut world, &mut app, &AGAIN, Some((242, 1)));
    bo.contacts[0].cards.push(HeldCard { card: placed_at(&world, &next), by_hand: false });
    let asked = asks(bo.at(&world.server(), Given::Transaction(after), For::NewContact(8)));
    assert_eq!(asked.why(), WhyAsked::NotTaken(NotTaken::NamedBy(7)));
    bo.contacts[0].cards.push(HeldCard { card: placed_at(&world, &after), by_hand: true });
    let looked = bo.at(&world.server(), Given::Transaction(again), For::NewContact(8));
    assert!(matches!(looked, Ok(Looked::OfContact(7))), "{looked:?}");
    let mut bytes = card(2, 3, true).card().as_bytes().to_vec();
    bytes[2..22].copy_from_slice(&script(ANA, RECEIVE, 0)[2..]);
    let mixed = forged(&mut world, CY, &bytes);
    let looked = bo.at(&world.server(), Given::Transaction(mixed), For::NewContact(8));
    assert!(matches!(looked, Ok(Looked::OfContact(7))), "{looked:?}");
    // The mailbox of the card in use, with other keys, is not the same card.
    bytes[2..22].copy_from_slice(&script(ANA, RECEIVE, 4)[2..]);
    let mixed = forged(&mut world, 2, &bytes);
    let asks = asks(bo.at(&world.server(), Given::Transaction(mixed), AS_ANA));
    assert!(!asks.same_keys());
}

fn placed_at(world: &World, id: &Txid) -> PlacedCard {
    CardPointer { network: NET, txid: *id }.card_in(world.tx(id)).unwrap()
}

/// Cy copies Ana's public card into a chain of Cy's own. The name and the keys are Ana's, and only
/// the code says that it is another one.
#[test]
fn a_copied_card_is_never_taken_over() {
    let (mut world, _, first) = with_card(true);
    let ana = world.placed(ANA, 0, &first);
    let copy = world.records(CY, Some((210, 1)), &card(ANA, 0, true), true);
    let next = world.records(CY, Some((211, 1)), &card(ANA, 1, true), true);
    let server = world.server();
    let mut bo = Looks::with(ana.clone());
    for (id, same) in [(copy, true), (next, false)] {
        let looked = bo.at(&server, Given::Transaction(id), For::NewContact(8));
        if same {
            assert!(matches!(looked, Ok(Looked::OfContact(7))));
        } else {
            // Ana names this card, and it is not on Ana's chain: Ana can have copied it as well.
            assert_eq!(asks(looked).why(), WhyAsked::NotTaken(NotTaken::NamedBy(7)));
        }
        let asks = asks(bo.at(&server, Given::Transaction(id), AS_ANA));
        assert_eq!((asks.why(), asks.same_keys(), asks.card().name()), (WhyAsked::OtherChain, same, "Ana"));
        assert_ne!(asks.code(), short_code_words(&ana.card.hash(&ana.origin)));
    }
    assert!(bo.follows(&server, 7).takes.is_none());

    // The person puts Cy's copy to a new contact all the same. Then Ana's real one goes to neither
    // by itself, and is taken by hand once that contact is gone.
    asks(bo.at(&server, Given::Transaction(next), For::NewContact(8))).by_hand(&mut bo.contacts).unwrap();
    let real = world.records(ANA, Some((220, 1)), &card(ANA, 1, true), true);
    let server = world.server();
    assert!(matches!(bo.at(&server, Given::Transaction(real), AS_ANA), Ok(Looked::OfContact(8))));
    let followed = bo.follows(&server, 7);
    assert_eq!(followed.not_taken, Some(NotTaken::OfContact(8)));
    followed.takes.unwrap().put(&mut bo.contacts).unwrap();
    bo.contacts.pop();
    asks(bo.at(&server, Given::Transaction(real), AS_ANA)).by_hand(&mut bo.contacts).unwrap();
    assert_eq!(bo.held(7), [(0, true), (1, true)]);
}

/// The contacts as the next start of the app has them.
fn saved_and_read(contacts: &[Contact]) -> Vec<Contact> {
    let card = |held: &HeldCard| {
        let file = PlacedCard::from_file(&held.card.to_file(), NET).unwrap();
        HeldCard::from_saved(file, Some(held.by_hand))
    };
    let trust = |trust: &Trust| serde_json::from_str(&serde_json::to_string(trust).unwrap()).unwrap();
    let read = |contact: &Contact| {
        let cards = contact.cards.iter().map(card).collect();
        Contact { number: contact.number, cards, trust: trust(&contact.trust) }
    };
    contacts.iter().map(read).collect()
}

/// Cy, a contact, has copied the mailbox of a person who is no contact yet, and that of the next
/// card of Ana, who is one. Both are refused. When Cy is removed, also at a later start, both are
/// looked at again and accepted by hand.
#[test]
fn the_way_out_of_a_copied_mailbox_is_to_remove_the_contact() {
    let (mut world, _, first) = with_card(true);
    let cards = cys_cards_with(&[(1, script(ANA, RECEIVE, 2)), (2, script(ANA2, RECEIVE, 0))]);
    let cys = [0, 1, 2].map(|number| {
        let card = cards.card(number, "Cy", true).unwrap();
        world.records(CY, Some((210 + u32::from(number), 1)), &card, true)
    });
    let mut contacts = vec![contact(7, placed_at(&world, &cys[0])), contact(8, world.placed(ANA, 0, &first))];
    let mut app = App::new(BO);
    refresh_once(&mut app, &world.server(), &mut contacts);
    let next = world.records(ANA, Some((300, 1)), &card(ANA, 1, true), true);
    let new = world.records(ANA2, Some((301, 1)), &card(ANA2, 0, true), true);
    let server = world.server();
    let why = refresh_once(&mut app, &server, &mut contacts);
    assert_eq!(why, [(7, None), (8, Some(NotTaken::OfContact(7)))]);

    let mut bo = Looks { contacts: saved_and_read(&contacts), ..Looks::new() };
    assert_eq!(bo.held(7), [(0, true), (1, false), (2, false)]);
    for (id, whose) in [(new, For::NewContact(9)), (next, For::Contact(8))] {
        assert!(matches!(bo.at(&server, Given::Transaction(id), whose), Ok(Looked::OfContact(7))));
    }

    bo.contacts.retain(|contact| contact.number != 7);
    let mut bo = Looks { contacts: saved_and_read(&bo.contacts), ..Looks::new() };
    // That Ana's next card was refused is still remembered.
    assert!(bo.contacts[0].is_stopped());
    assert_eq!(bo.follows(&server, 8).not_taken, Some(NotTaken::StoppedBefore));
    let asked = asks(bo.at(&server, Given::Transaction(new), For::NewContact(9)));
    assert_eq!(asked.why(), WhyAsked::NewContact);
    asked.by_hand(&mut bo.contacts).unwrap();
    let asked = asks(bo.at(&server, Given::Transaction(next), For::Contact(8)));
    assert_eq!(asked.why(), WhyAsked::NotTaken(NotTaken::StoppedBefore));
    asked.by_hand(&mut bo.contacts).unwrap();
    assert_eq!((bo.held(8), bo.held(9)), (vec![(0, true), (1, true)], vec![(0, true)]));
    assert!(bo.contacts.iter().all(|contact| !contact.is_stopped() && !contact.is_compared()));
}

/// Between the look and the yes the contacts changed.
#[test]
fn an_old_look_changes_no_contact() {
    let (mut world, mut app, first) = with_card(true);
    let ana = world.placed(ANA, 0, &first);
    let (next, _) = records(&mut world, &mut app, &NEXT, Some((230, 1)));
    let server = world.server();
    let mut bo = Looks::with(ana.clone());
    let held = takes(bo.at(&server, Given::Transaction(next), AS_ANA));
    let twice = bo.follows(&server, 7).takes.unwrap();
    twice.put(&mut bo.contacts).unwrap();
    assert_eq!(held.put(&mut bo.contacts), Err(Late));
    assert_eq!(bo.held(7), [(0, true), (1, false)]);

    let mut bo = Looks::new();
    let one = asks(bo.at(&server, Given::Card(&ana), AS_NEW));
    let two = asks(bo.at(&server, Given::Card(&ana), For::NewContact(8)));
    one.by_hand(&mut bo.contacts).unwrap();
    assert_eq!(two.by_hand(&mut bo.contacts), Err(Late));
    assert_eq!(bo.contacts.len(), 1);
}

// --- the walk ---

/// A server that hides, does not say or invents. No card is taken over, and none is asked about
/// while there is no whole answer.
#[test]
fn a_server_that_hides_or_invents_moves_no_card() {
    let (mut world, mut app, first) = with_card(true);
    let ana = world.placed(ANA, 0, &first);
    let between = note(&mut world, &mut app, Some((210, 1)));
    let (next, _) = records(&mut world, &mut app, &NEXT, Some((230, 1)));
    let coin = |id: &Txid| passes_on_to(world.tx(id)).unwrap();
    let ask = |change: &dyn Fn(&mut Server)| {
        let mut server = world.server();
        change(&mut server);
        let mut bo = Looks::with(ana.clone());
        let looked = bo.at(&server, Given::Transaction(next), AS_ANA);
        let followed = Looks::with(ana.clone()).follows(&server, 7);
        assert!(followed.takes.is_none());
        (looked, followed.chain)
    };
    let not_checked = |(looked, chain): (Result<Looked, NotAccepted>, ContactChain)| {
        assert_eq!(looked.unwrap_err(), unfinished(Unfinished::ChainNotChecked));
        assert_eq!(chain, ContactChain::NotChecked);
    };
    not_checked(ask(&|s| s.no_spenders = true));
    not_checked(ask(&|s| s.silent.extend([first])));
    not_checked(ask(&|s| drop(s.spender.insert(coin(&between), Spender::NotKnown))));

    // It has no transaction of the card that Bo holds: that chain is not checked.
    let gone = world.without(&first).server();
    let followed = Looks::with(ana.clone()).follows(&gone, 7);
    assert_eq!(followed.chain, ContactChain::NotRecorded);
    let takes = followed.takes.unwrap();
    assert!(takes.cards().is_empty() && takes.over.is_none() && !takes.stops, "only that it is not there");
    // Also for a card that is not the next one: another may come in between.
    let mut more = world.clone();
    let third = more.records(ANA, Some((240, 1)), &card(ANA, 2, true), true);
    let quiet = Server { no_spenders: true, ..more.server() };
    let looked = Looks::with(ana.clone()).at(&quiet, Given::Transaction(third), AS_ANA);
    assert_eq!(looked.unwrap_err(), unfinished(Unfinished::ChainNotChecked));

    // It hides a step: the card counts as one of another chain, so a person is asked.
    let (looked, chain) = ask(&|s| drop(s.spender.insert(coin(&first), Spender::Nobody)));
    assert_eq!((asks(looked).why(), chain), (WhyAsked::OtherChain, ContactChain::Checked));
    // It says that a step waits.
    let (looked, chain) = ask(&|s| {
        s.txs.iter_mut().filter(|t| t.tx.txid() == between).for_each(|t| t.at = None);
    });
    assert_eq!(chain, ContactChain::Waiting);
    assert_eq!(looked.unwrap_err(), unfinished(Unfinished::ChainWaits));
    // It invents a spend, which nobody signed.
    let fake = world.txs.iter().find(|t| t.tx.txid() == split_outpoint(&ana.origin).0).unwrap();
    let told = Spender::Transaction { txid: fake.tx.txid(), raw: fake.raw.clone() };
    let looked = {
        let mut server = world.server();
        server.spender.insert(coin(&first), told);
        Looks::with(ana.clone()).at(&server, Given::Transaction(next), AS_ANA)
    };
    assert_eq!(looked.unwrap_err(), unfinished(Unfinished::ChainNotChecked));
    // A step in a block before the one it spends from.
    let (looked, chain) = ask(&|s| s.places.extend([(between, (150, Some(1)))]));
    assert_eq!(looked.unwrap_err(), unfinished(Unfinished::ServerContradictsItself));
    assert_eq!(chain, ContactChain::ServerContradictsItself);
}

/// The usual order: the chain is followed at a refresh, past the card, and then the card is handed
/// over. And the other way round.
#[test]
fn a_card_that_the_walk_has_passed_is_found() {
    for follows_first in [true, false] {
        let (mut world, mut app, first) = with_card(true);
        let mut bo = Looks::with(world.placed(ANA, 0, &first));
        let (id, _) = records(&mut world, &mut app, &new(Which::Next, RecordAs::Hash), Some((230, 1)));
        let given = ready(&world, &mut app);
        for i in 0..3 {
            note(&mut world, &mut app, Some((240 + i, 1)));
        }
        let server = world.server();
        if follows_first {
            assert!(bo.follows(&server, 7).takes.is_none());
        }
        for _ in 0..2 {
            let takes = takes(bo.at(&server, Given::Text(text_of(&given)), AS_ANA));
            assert_eq!((takes.cards().len(), takes.cards()[0].carrier), (1, id));
            assert!(bo.follows(&server, 7).chain == ContactChain::Checked);
        }
    }
}

/// Card 1 came as a file, and the chain has only its hash. A refresh starts from it and finds card 2.
#[test]
fn a_card_behind_a_hash_is_taken_over() {
    let (mut world, mut app, first) = with_card(true);
    let mut bo = Looks::with(world.placed(ANA, 0, &first));
    records(&mut world, &mut app, &new(Which::Next, RecordAs::Hash), Some((230, 1)));
    let given = ready(&world, &mut app);
    takes(bo.at(&world.server(), Given::Text(text_of(&given)), AS_ANA)).put(&mut bo.contacts).unwrap();
    assert_eq!(bo.held(7), [(0, true), (1, false)]);

    let (third, _) = records(&mut world, &mut app, &NEXT, Some((240, 1)));
    let note = world_note_to_bo(&mut world, &mut app);
    let (mut bo_app, state) = refreshed(&world, &bo.contacts);
    let taken: Vec<_> = state.contacts[0].taken.iter().map(|card| card.carrier).collect();
    assert_eq!((taken, state.contacts[0].not_taken), (vec![third], None));
    same_as_followed(&mut bo_app, &world.server(), &bo.contacts).unwrap();
    // It names card 2, which the contact gets now.
    let row = state.notes.iter().find(|row| row.txid == note).unwrap();
    assert!(matches!(row.sender, Sender::Contact { contact: 7, by: crate::notebook_state::By::Tag }));
    state.take_over(&mut bo.contacts).unwrap();
    assert_eq!(bo.held(7), [(0, true), (1, false), (2, false)]);
    assert!(refreshed(&world, &bo.contacts).1.contacts[0].taken.is_empty());
}

/// What a server made up is no part of the next look, also not when it tells the truth again.
#[test]
fn after_a_lie_the_next_look_is_right() {
    let (mut world, mut app, first) = with_card(true);
    let between = note(&mut world, &mut app, Some((210, 1)));
    let (next, _) = records(&mut world, &mut app, &NEXT, Some((230, 1)));
    let coin = |id: &Txid| passes_on_to(world.tx(id)).unwrap();
    let lies: [&dyn Fn(&mut Server); 4] = [
        &|s| s.places.extend([(between, (150, Some(1)))]),
        &|s| drop(s.spender.insert(coin(&first), Spender::Nobody)),
        &|s| drop(s.spender.insert(coin(&between), Spender::Nobody)),
        &|s| s.no_spenders = true,
    ];
    for (i, lie) in lies.iter().enumerate() {
        let mut bo = Looks::with(world.placed(ANA, 0, &first));
        let mut server = world.server();
        lie(&mut server);
        assert!(!matches!(bo.at(&server, Given::Transaction(next), AS_ANA), Ok(Looked::Takes(_))), "{i}");
        assert!(bo.follows(&server, 7).takes.is_none(), "{i}");
        let takes = takes(bo.at(&world.server(), Given::Transaction(next), AS_ANA));
        assert_eq!(takes.cards().last().unwrap().carrier, next, "{i}");
    }
}

/// 200 steps each time. Until the end is reached there is no answer, and the next look goes on
/// where the last one stopped, but not with what another server said.
#[test]
fn a_long_chain_is_walked_in_parts() {
    let mut world = World::new();
    world.sides[ANA].coins.truncate(1);
    let first = world.records(ANA, Some((150, 1)), &card(ANA, 0, true), true);
    let second = world.records(ANA, Some((151, 1)), &card(ANA, 1, true), true);
    let ana = world.placed(ANA, 0, &first);
    for i in 0..STEPS as u32 {
        world.public(ANA, Some((200 + i, 1)), &[], "x");
    }
    let third = world.records(ANA, Some((900, 1)), &card(ANA, 2, true), true);
    let server = world.server();
    let mut bo = Looks::with(ana.clone());
    let given = Given::Transaction(third);
    let not_yet = unfinished(Unfinished::ChainNotChecked);
    assert_eq!(bo.at(&server, given, AS_ANA).unwrap_err(), not_yet);
    assert!(server.asked.borrow().len() < 5 * STEPS);
    server.asked.borrow_mut().clear();
    // Another server starts at the card again.
    let mut other = Looks { contacts: bo.contacts.clone(), walks: std::mem::take(&mut bo.walks) };
    assert_eq!(other.from("b", &server, given, AS_ANA).unwrap_err(), not_yet);
    assert!(server.asked.borrow().len() > STEPS);

    let mut bo = Looks::with(ana);
    let followed = bo.follows(&server, 7);
    // Card 1 is proven already, and is not given before there is an answer.
    assert!(followed.chain == ContactChain::NotChecked && followed.takes.is_none());
    server.asked.borrow_mut().clear();
    let takes = takes(bo.at(&server, given, AS_ANA));
    assert!(server.asked.borrow().len() < 40, "{}", server.asked.borrow().len());
    let numbers: Vec<_> = takes.cards().iter().map(|card| (card.card.number(), card.carrier)).collect();
    assert_eq!(numbers, [(1, second), (2, third)]);

    // Ana sees the same with a chain that is as long.
    let mut app = App::new(ANA);
    let made = make(&world, &mut app, &NEXT).unwrap();
    assert_eq!(made.contacts_see(), ContactsSee::TakesItsPlace { when_handed_over: false });
    drop(made);
    let mut long = World::new();
    long.sides[ANA].coins.truncate(1);
    long.records(ANA, Some((150, 1)), &card(ANA, 0, true), true);
    for i in 0..=STEPS as u32 {
        long.public(ANA, Some((200 + i, 1)), &[], "x");
    }
    let made = make(&long, &mut App::new(ANA), &NEXT).unwrap();
    assert_eq!(made.contacts_see(), ContactsSee::TakesItsPlace { when_handed_over: false });
}

/// What was taken over before a break stays with the card that the person then accepts by hand.
#[test]
fn a_card_by_hand_brings_what_came_before_it() {
    let (mut world, mut app, first) = with_card(true);
    let mut bo = Looks::with(world.placed(ANA, 0, &first));
    records(&mut world, &mut app, &NEXT, Some((220, 1)));
    breaks(&mut world, &mut app, Some((230, 1)));
    let (after, _) = records(&mut world, &mut app, &NEXT, Some((240, 1)));
    let asks = asks(bo.at(&world.server(), Given::Transaction(after), AS_ANA));
    assert_eq!(asks.why(), WhyAsked::ChainBroken);
    asks.by_hand(&mut bo.contacts).unwrap();
    assert_eq!(bo.held(7), [(0, true), (1, false), (2, true)]);
}

// --- behind a note ---

/// Proven, only a hint, and not checkable are three answers.
#[test]
fn the_card_behind_a_note() {
    let behind = |world: &World, note: &Txid, change: &dyn Fn(&mut Server)| {
        let mut server = world.server();
        change(&mut server);
        let net = ChainClient::new(&server, NET);
        card_behind(&net, world.tx(note), NET)
    };
    let honest = |_: &mut Server| {};
    let (mut world, mut app, first) = with_card(true);
    let id = note(&mut world, &mut app, Some((210, 1)));
    let placed = world.placed(ANA, 0, &first);
    assert!(matches!(behind(&world, &id, &honest), Behind::Proven(card) if card == placed));
    // The same card, but who spent the coin is not said, or the note waits.
    let silent = |s: &mut Server| s.no_spenders = true;
    assert!(matches!(behind(&world, &id, &silent), Behind::Hint(card) if card == placed));
    let mut waits = world.clone();
    waits.is_at(&id, None);
    assert!(matches!(behind(&waits, &id, &honest), Behind::Hint(card) if card == placed));
    let missing = |s: &mut Server| s.silent.extend([first]);
    assert!(matches!(behind(&world, &id, &missing), Behind::NotCheckable(WhyNot::NotChecked)));

    let (mut world, mut app, _) = with_card(false);
    let id = note(&mut world, &mut app, Some((210, 1)));
    assert!(matches!(behind(&world, &id, &honest), Behind::NotCheckable(WhyNot::OnlyTheHash)));
    let (mut world, mut app) = (World::new(), App::new(ANA));
    let id = note(&mut world, &mut app, Some((210, 1)));
    assert!(matches!(behind(&world, &id, &honest), Behind::NotCheckable(WhyNot::NoCard)));
}

// --- nothing is printed ---

#[test]
fn nothing_that_is_printed_shows_a_card() {
    let mut world = World::new();
    let mut app = App::new(ANA);
    let named = NewCard { name: NAME, ..NEXT };
    let made = make(&world, &mut app, &named).unwrap();
    let mut shown = vec![format!("{made:?}")];
    let own = made.card().clone();
    let id = sends(&mut world, &mut app, made.prepared, Some((200, 1)));
    let long = format!("{NAME} and of the lighthouse behind it");
    let why = refused(&world, &mut app, &NewCard { name: &long, ..NEXT });
    shown.push(format!("{why:?} {why}"));
    let mut bo = Looks::new();
    let server = world.server();
    let given = Given::Transaction(id);
    shown.push(format!("{:?}", bo.at(&server, given, AS_NEW)));
    asks(bo.at(&server, given, AS_NEW)).by_hand(&mut bo.contacts).unwrap();
    shown.push(format!("{:?}", bo.at(&server, given, AS_ANA)));
    let (next, _) = records(&mut world, &mut app, &named, Some((201, 1)));
    let server = world.server();
    shown.push(format!("{:?}", bo.at(&server, Given::Transaction(next), AS_ANA)));
    shown.push(format!("{:?}", bo.follows(&server, 7)));
    let net = ChainClient::new(&server, NET);
    shown.push(format!("{:?}", card_behind(&net, world.tx(&next), NET)));
    let mut file = PlacedCard { card: own.clone(), origin: [9; 36], carrier: next }.to_file();
    let why = bo.at(&server, Given::File(&file), AS_ANA).unwrap_err();
    shown.push(format!("{why:?} {why}"));
    file.truncate(900);
    let why = bo.at(&server, Given::File(&file), AS_ANA).unwrap_err();
    shown.push(format!("{why:?} {why}"));
    let origin = world.tx(&id).inputs()[0].spends;
    let secrets = [
        ("the name", NAME.as_bytes().to_vec()),
        ("the key", own.receive_key()[..16].to_vec()),
        ("the mailbox", own.mailbox_script()[2..].to_vec()),
        ("the transaction", id[..16].to_vec()),
        ("the hash", own.hash(&origin)[..16].to_vec()),
    ];
    for (i, shown) in shown.iter().enumerate() {
        for (what, secret) in &secrets {
            let bytes = format!("{secret:?}");
            let forms = [String::from_utf8_lossy(secret).into_owned(), hex::encode(secret), bytes];
            for form in forms {
                assert!(!shown.contains(form.trim_matches(['[', ']'])), "{what} in case {i}");
            }
        }
    }
}
