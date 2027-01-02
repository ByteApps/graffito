//! The own card and the contacts, driven by the actions of the client against the server of
//! `nbk_tests.rs`. Somebody else is a second phrase with a device of its own.

use app_core::notebook_cards::{record_card, NewCard, RecordAs, SenderProof, Which};
use app_core::notes_core::note_format::contact::PlacedCard;
use app_core::notes_core::note_format::hand_over::CardPointer;
use app_core::notes_core::note_format::parse::ParsedTx;

use super::super::super::nbk_work::{CardGiven, GivenCard};
use super::acts::{allow, id};
use super::*;

/// The page of one note.
#[path = "nbk_note_tests.rs"]
mod note;

/// Somebody else.
const THEIRS: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
/// And one who copies.
const COPIER: &str = "letter advice cage absurd amount doctor acoustic avoid letter advice cage above";
const CONTACTS: &str = "nbk-cards-regtest-73c5da0a.json";
const LOCKED: NbkStatus = NbkStatus::NotReadable { why: NbkNotReadable::Locked };

fn sats_for(server: &Server, phrase: &str, number: u32) {
    let of = Notebook::from_key(&parse_key_material(phrase, Network::Regtest).unwrap(), Network::Regtest, number).unwrap();
    let mut tx = payment_to(0, 1);
    tx.input[0].previous_output.txid = bitcoin::Txid::from_byte_array([phrase.as_bytes()[3].wrapping_add(number as u8); 32]);
    tx.output[0].script_pubkey = of.address(0, 1).unwrap().spk.into();
    server.has(tx, Some(100));
}

/// A card of `phrase`, in a block. `which`: the next one, or the same again.
fn their_card(server: &Server, phrase: &str, name: &str, record: RecordAs<'_>, height: u64) -> bitcoin::Transaction {
    let tx = made_with(phrase, 0, server, |writer, own, book| {
        let new = NewCard { which: Which::Next, name, record, proof: SenderProof::On, despite_gone: &[] };
        let prepared = match record_card(writer, own, book, &new, two_sats()) {
            Ok(prepared) => prepared,
            Err(why) => panic!("{why:?}"),
        };
        prepared.send(book, writer.keys).unwrap().into_bytes()
    });
    server.has(tx.clone(), Some(height));
    tx
}

fn parsed(tx: &bitcoin::Transaction) -> ParsedTx {
    ParsedTx::parse(&bitcoin::consensus::serialize(tx)).unwrap()
}

fn link_to(tx: &bitcoin::Transaction) -> String {
    CardPointer { network: Network::Regtest, txid: parsed(tx).txid() }.to_text()
}

/// The card in a transaction that has it whole.
fn placed(tx: &bitcoin::Transaction) -> PlacedCard {
    CardPointer { network: Network::Regtest, txid: parsed(tx).txid() }.card_in(&parsed(tx)).unwrap()
}

/// Ana has a card in a block. The link to it.
fn anas_card(server: &Server) -> String {
    sats_for(server, THEIRS, 0);
    link_to(&their_card(server, THEIRS, "Ana", RecordAs::Whole, 101))
}

/// The same, and notebook 0 is open.
fn with_ana() -> (Case, String) {
    let c = found();
    let link = anas_card(&c.server);
    (c, link)
}

/// Ana is a contact, not compared.
pub(super) fn knows_ana() -> Case {
    let mut c = found();
    c.meets_ana();
    c
}

impl Case {
    pub(super) fn meets_ana(&mut self) {
        let link = anas_card(&self.server);
        self.gives(&link);
        self.adds(NbkAddAs::WithoutComparing);
    }

    fn o(&self) -> &NbkOwnCardView {
        &self.app.st.view.nbk_own_card
    }

    fn a(&self) -> &NbkAddContactView {
        &self.app.st.view.nbk_add_contact
    }

    fn p(&self) -> &NbkContactView {
        &self.app.st.view.nbk_contact
    }

    fn rec(&self) -> &NbkRecordCardView {
        &self.app.st.view.nbk_record_card
    }

    fn set(&self) -> &NbkCardSettingsView {
        &self.app.st.view.nbk_card_settings
    }

    fn step_page(&self) -> &NbkStepReviewView {
        &self.app.st.view.nbk_step_review
    }

    fn screen(&self) -> Route {
        self.app.st.view.ui.screen
    }

    fn goes_back(&mut self) {
        self.app.tap(UiAction::NavBack);
    }

    /// Name, whether compared, and whether the chain stopped.
    fn people(&self) -> Vec<(&str, bool, bool)> {
        let rows = &self.app.st.view.nbk_contacts.rows;
        rows.iter().map(|row| (row.person.name.as_str(), row.compared == NbkCompared::Compared, row.stopped)).collect()
    }

    /// Opens the page for a card, pastes it and waits for what comes of it.
    fn gives(&mut self, text: &str) {
        self.app.tap(NbkAction::AddContactCard(None));
        self.pastes(text);
    }

    fn pastes(&mut self, text: &str) {
        self.app.tap(NbkAction::CardText(text.into()));
        self.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
    }

    /// Taps "add", and the page of the contact opens.
    fn adds(&mut self, how: NbkAddAs) {
        assert_eq!(self.a().looked, NbkLooked::Asks, "{:?}", self.a().notice);
        self.app.tap(NbkAction::AddCard(self.a().card.clone(), how));
        self.until("the contact", |c| c.screen() == Route::NbkContact && c.still());
    }

    /// The page to record a card, with a name on it.
    fn records(&mut self, form: NbkCardForm, name: &str) {
        self.app.tap(NbkAction::RecordCard(NbkWhichCard::Next, form));
        self.app.tap(NbkAction::CardName(name.into()));
    }

    fn reviews_card(&mut self) {
        self.app.tap(NbkAction::ReviewCard);
        self.until("the review", |c| c.screen() == Route::NbkStepReview);
        self.until("all is done", Case::still);
    }

    fn sends_step(&mut self) {
        let id = self.step_page().review.id.clone();
        self.app.tap(NbkAction::SendStep(id.clone()));
        self.until("an answer", |c| c.app.st.view.nbk_sent.state != NbkSending::Sending);
        // The book is told after the answer, and only then the shell looks.
        self.until("the book", |c| c.app.st.keys.nbk.rows.values().any(|row| row.facts.page.waiting.iter().any(|w| w.id == id)));
        self.quiet();
        self.until("all is done", Case::still);
    }

    /// The first card goes out and is in a block.
    fn has_card(&mut self, form: NbkCardForm) -> bitcoin::Transaction {
        self.records(form, "Mia");
        self.reviews_card();
        self.sends_step();
        let tx = self.server.sent().last().unwrap().clone();
        self.server.has(tx.clone(), Some(102));
        self.goes_back();
        tx
    }

    /// Pages, state and files have nothing of a card or a contact.
    fn no_card_left(&self) {
        let v = &self.app.st.view;
        assert!(v.nbk_contacts.rows.is_empty() && v.nbk_add_contact.card_text.is_empty() && v.nbk_add_contact.words.words.is_empty());
        assert!(v.nbk_contact.person.is_none() && v.nbk_contact.name.is_empty() && v.nbk_compare.words.words.is_empty());
        assert!(v.nbk_own_card.link.is_empty() && v.nbk_own_card.words.words.is_empty() && v.nbk_own_card.qr.is_empty());
        assert!(v.nbk_record_card.card_name.is_empty() && v.nbk_step_review.review.id.is_empty());
        assert!(self.app.st.keys.nbk.write.people.is_empty() && self.app.st.keys.nbk.cards.is_empty());
    }
}

// --- the own card ---

#[test]
fn the_first_card_is_reviewed_and_paid_like_a_note_and_shared_once_it_is_in_a_block() {
    let mut c = found();
    c.does(NbkAction::OwnCard);
    assert_eq!((c.screen(), c.o().state, c.o().refused.clone()), (Route::NbkOwnCard, NbkOwnCardState::Refused, Some(NbkNoCard::NoCardYet)));
    assert!(c.o().record_button == "Make a contact card…" && !c.o().can_share, "{}", c.o().record_button);
    c.app.tap(NbkAction::SaveCardFile);
    assert!(!c.host.calls().iter().any(|call| matches!(call, crate::HostCall::SaveFile(_))));

    c.records(NbkCardForm::Whole, "Mia");
    assert_eq!((c.screen(), c.rec().form, c.rec().can_review), (Route::NbkRecordCard, NbkCardForm::Whole, true));
    assert!(c.rec().permanent.contains("Mia"), "{}", c.rec().permanent);
    c.reviews_card();
    let page = c.step_page().clone();
    assert!(page.can_send && page.contacts_see == Some(NbkContactsSee::FirstCard), "{:?}", page.contacts_see);
    assert!(c.server.sent().is_empty(), "nothing leaves before the tap");
    // Another id does nothing, and the right one goes once.
    c.app.tap(NbkAction::SendStep("00".repeat(32)));
    c.quiet();
    assert_eq!((c.screen(), c.server.sent().len()), (Route::NbkStepReview, 0));
    c.app.tap(NbkAction::SendStep(page.review.id.clone()));
    c.app.tap(NbkAction::SendStep(page.review.id.clone()));
    c.until("an answer", |c| c.app.st.view.nbk_sent.state != NbkSending::Sending);
    c.quiet();
    assert_eq!(c.server.sent().len(), 1);
    let tx = c.server.sent()[0].clone();
    assert_eq!(tx.compute_txid().to_string(), page.review.id);
    assert_eq!(placed(&tx).card.name(), "Mia");

    // It waits for a block: nobody gets it before.
    c.goes_back();
    c.does(NbkAction::OwnCard);
    assert_eq!((c.o().state, c.o().can_share, c.o().link.is_empty()), (NbkOwnCardState::Waits, false, true), "{:?}", c.o().refused);
    c.server.has(tx.clone(), Some(102));
    c.does(NbkAction::OwnCard);
    assert!(c.o().state == NbkOwnCardState::Ready && c.o().can_share && c.o().made_here, "{:?}", c.o().refused);
    assert_eq!((c.o().link.as_str(), c.o().words.words.len()), (link_to(&tx).as_str(), 8));
    c.app.tap(NbkAction::SaveCardFile);
    let saved = c.host.calls().iter().any(|call| matches!(call, crate::HostCall::SaveFileLen(1..)));
    assert!(saved);
}

#[test]
fn a_card_whose_hash_is_recorded_goes_as_its_file() {
    let mut c = found();
    let tx = c.has_card(NbkCardForm::Hash);
    c.does(NbkAction::OwnCard);
    assert_eq!((c.o().state, c.o().form), (NbkOwnCardState::Ready, NbkCardForm::Hash), "{:?}", c.o().refused);
    let card = PlacedCard::from_link(c.o().link.as_str(), Network::Regtest).unwrap();
    assert_eq!(card.check_carrier(&parsed(&tx)), Ok(()));
    let page = c.app.st.keys.nbk.cards_own_file();
    assert_eq!(PlacedCard::from_file(&page, Network::Regtest).unwrap(), card);
    // The whole card is offered then, with the name that it has.
    assert!(!c.o().publish_button.is_empty());
    c.app.tap(NbkAction::RecordCard(NbkWhichCard::Again, NbkCardForm::Whole));
    assert_eq!(c.rec().card_name.as_str(), "Mia");
    // The one behind a note has no page.
    c.goes_back();
    c.app.tap(NbkAction::RecordCard(NbkWhichCard::Next, NbkCardForm::HashBehindNote));
    assert_eq!(c.screen(), Route::NbkOwnCard);
}

#[test]
fn a_refused_card_says_why_and_leaves_no_address_taken() {
    let mut c = found();
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, &"x".repeat(33));
    c.does(NbkAction::ReviewCard);
    assert_eq!((c.screen(), c.rec().refused.clone()), (Route::NbkRecordCard, Some(NbkNoCard::Fault { why: NbkCardFault::Name })));
    assert!(!c.rec().can_review);
    c.does(NbkAction::ReviewCard); // nothing new was typed
    assert_eq!(c.screen(), Route::NbkRecordCard);
    // Another name, and back from the review: the bytes are gone.
    c.app.tap(NbkAction::CardName("Mia".into()));
    c.reviews_card();
    assert_eq!(c.open().pending_change(0), 1);
    let id = c.step_page().review.id.clone();
    c.goes_back();
    assert_eq!((c.screen(), c.rec().card_name.as_str()), (Route::NbkRecordCard, "Mia"));
    c.until("the address is free", |c| c.open().pending_change(0) == 0);
    c.app.tap(NbkAction::SendStep(id));
    c.quiet();
    assert!(c.server.sent().is_empty());
    // Back while it is signed: what comes is dropped.
    c.waits_with_the_keys(NbkAction::ReviewCard);
    c.goes_back();
    c.server.holds(None);
    c.until("all is done", Case::still);
    c.until("the address is free", |c| c.open().pending_change(0) == 0);
    assert_eq!((c.screen(), c.step_page().review.id.as_str()), (Route::NbkOwnCard, ""));
    // The server says nothing, or no.
    c.records(NbkCardForm::Hash, "Mia");
    c.server.broken.store(true, Ordering::SeqCst);
    c.does(NbkAction::ReviewCard);
    assert!(matches!(c.rec().refused, Some(NbkNoCard::Refused { .. })), "{:?}", c.rec().refused);
}

/// The disk refuses at the tap: nothing goes out, and the page to record says so.
#[test]
fn a_card_that_the_disk_does_not_take_is_not_sent() {
    let mut c = found();
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    c.reviews_card();
    let folder = c.app.st.data_dir.join("nbk-local");
    allow(&folder, false);
    let id = c.step_page().review.id.clone();
    c.app.tap(NbkAction::SendStep(id));
    c.until("the answer", |c| c.screen() == Route::NbkRecordCard && c.still());
    allow(&folder, true);
    assert!(matches!(c.rec().refused, Some(NbkNoCard::Refused { .. })) && c.server.sent().is_empty());
    // Back leads to a page that says something.
    c.goes_back();
    assert_eq!(c.screen(), Route::NbkOwnCard);
    c.until("the own card", |c| c.o().state != NbkOwnCardState::default() && c.still());
    assert_eq!((c.o().state, c.o().refused.clone()), (NbkOwnCardState::Refused, Some(NbkNoCard::NoCardYet)));
}

/// Duty 23: no new card while a gone one is untold.
#[test]
fn a_gone_card_is_asked_about_before_a_new_one_is_signed() {
    let mut c = found();
    let tx = c.has_card(NbkCardForm::Hash);
    c.does(NbkAction::Refresh);
    c.server.lacks(&tx);
    c.does(NbkAction::SearchAgain(0));
    let NbkMissing { steps, cards, .. } = c.page().missing.clone();
    c.does(NbkAction::LetGoMissing(steps, cards.into_iter().map(|card| card.key).collect()));
    assert_eq!(c.page().gone_cards.len(), 1);
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    c.does(NbkAction::ReviewCard);
    let question = c.rec().question.clone();
    assert_eq!((c.screen(), question.ask, question.cards.len()), (Route::NbkRecordCard, NbkCardAsk::GoneCards, 1));
    let keys: Vec<String> = question.cards.iter().map(|card| card.key.clone()).collect();
    c.does(NbkAction::ReviewCard); // the question stands
    c.does(NbkAction::AnswerCard(0, NbkCardAsk::GoneCards, vec!["00".repeat(32)], NbkCardAnswer::AllTheSame));
    assert_eq!((c.screen(), c.rec().question.ask), (Route::NbkRecordCard, NbkCardAsk::GoneCards));
    c.does(NbkAction::AnswerCard(0, NbkCardAsk::GoneCards, keys.clone(), NbkCardAnswer::NotNow));
    assert_eq!((c.screen(), c.rec().question.ask), (Route::NbkRecordCard, NbkCardAsk::Nothing));
    c.does(NbkAction::ReviewCard);
    c.app.tap(NbkAction::AnswerCard(0, NbkCardAsk::GoneCards, keys, NbkCardAnswer::AllTheSame));
    c.until("the review", |c| c.screen() == Route::NbkStepReview);
}

/// Notebook 0 with enough bitcoin for a high fee, something lost that the owner was told of, and the
/// page to record a card.
fn a_card_beside_a_loss() -> Case {
    let c = opened();
    let mut coin = payment(0);
    coin.output[0].value = bitcoin::Amount::from_sat(2_000_000);
    *c.server.chain.lock().unwrap() = vec![(coin, Some(100))];
    let mut c = finds(c);
    let signed = c.has_signed().compute_txid().to_string();
    c.does(NbkAction::GiveUp(signed.clone()));
    c.does(NbkAction::ToldOfLost(vec![signed]));
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    c
}

/// Recording a card pays too. So its pages ask what the pages of a note ask, each time anew, and what
/// was answered goes to the book.
#[test]
fn a_card_beside_a_loss_and_at_a_high_fee_needs_both_answers() {
    let mut c = a_card_beside_a_loss();
    c.server.names_a_fee_of(600);
    let says = |c: &mut Case, id: &str, ask, answer| c.app.tap(NbkAction::Answer(id.into(), ask, answer));
    let asks_first = |c: &mut Case| {
        assert!(c.rec().can_review);
        c.does(NbkAction::ReviewCard);
        assert_eq!((c.screen(), c.rec().pay_again.ask, c.rec().can_review), (Route::NbkRecordCard, NbkAsk::PayAgain, false));
        c.does(NbkAction::ReviewCard);
        assert_eq!((c.screen(), c.open().pending_change(0)), (Route::NbkRecordCard, 0), "nothing is signed before the answer");
    };
    let reviews_it = |c: &mut Case| {
        says(c, "", NbkAsk::PayAgain, NbkAnswer::PayAgain);
        c.until("the review", |c| c.screen() == Route::NbkStepReview && c.still());
        let page = c.step_page().clone();
        assert!(page.review.warnings.iter().any(|w| w.why == NbkWarn::BothCouldGoThrough));
        assert_eq!((page.review.question.ask, page.can_send, page.review.can_send), (NbkAsk::HighFee, false, false));
        c.app.tap(NbkAction::SendStep(page.review.id.clone()));
        c.quiet();
        assert_eq!((c.screen(), c.server.asked_for("/tx")), (Route::NbkStepReview, 0));
        page.review.id
    };
    asks_first(&mut c);
    // No answer to another question, and "not now" asks again the next time.
    says(&mut c, "", NbkAsk::HighFee, NbkAnswer::Understood);
    says(&mut c, "", NbkAsk::PayAgain, NbkAnswer::Understood);
    assert_eq!((c.screen(), c.rec().pay_again.ask), (Route::NbkRecordCard, NbkAsk::PayAgain));
    says(&mut c, "", NbkAsk::PayAgain, NbkAnswer::NotNow);
    assert_eq!(c.rec().pay_again, NbkQuestion::default());
    asks_first(&mut c);
    // Another name is another card.
    c.app.tap(NbkAction::CardName("Mia S.".into()));
    assert_eq!(c.rec().pay_again.ask, NbkAsk::Nothing);
    asks_first(&mut c);
    let first = reviews_it(&mut c);
    says(&mut c, &"00".repeat(32), NbkAsk::HighFee, NbkAnswer::Understood);
    assert!(!c.step_page().can_send);
    says(&mut c, &first, NbkAsk::HighFee, NbkAnswer::NotNow);
    assert_eq!(c.screen(), Route::NbkRecordCard);
    c.until("the address is free", |c| c.open().pending_change(0) == 0 && c.still());

    // Both yes are over when the review is left, and at a lock.
    asks_first(&mut c);
    let id = reviews_it(&mut c);
    says(&mut c, &id, NbkAsk::HighFee, NbkAnswer::Understood);
    assert!(c.step_page().can_send && c.step_page().review.question.ask == NbkAsk::Nothing && !c.step_page().review.can_send);
    c.goes_back();
    c.until("the address is free", |c| c.open().pending_change(0) == 0 && c.still());
    asks_first(&mut c);
    let id = reviews_it(&mut c);
    says(&mut c, &id, NbkAsk::HighFee, NbkAnswer::Understood);
    c.leaves();
    c.no_card_left();
    c.comes_back();
    c.unlocks();
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    asks_first(&mut c);
    let id = reviews_it(&mut c);
    says(&mut c, &id, NbkAsk::HighFee, NbkAnswer::Understood);
    c.sends_step();
    assert_eq!((c.server.sent().len(), c.app.st.view.nbk_sent.state), (1, NbkSending::Taken));
    let facts = &c.app.st.keys.nbk.rows[&0].facts;
    assert!(facts.told_lost.is_empty() && facts.page.lost.is_empty(), "the yes was saved with the card");
}

/// Pages that did not know of it: the worker signs nothing beside a loss, which is asked about then, and sends nothing at a high fee.
#[test]
fn a_card_without_the_yes_is_refused_behind_the_pages() {
    let mut c = a_card_beside_a_loss();
    let told = std::mem::take(&mut c.app.st.keys.nbk.rows.get_mut(&0).unwrap().facts.told_lost);
    assert_eq!(told.len(), 1);
    c.does(NbkAction::ReviewCard);
    // The look has told the page, so it asks at once, and the typed name stays.
    assert_eq!((c.screen(), c.rec().pay_again.ask, c.rec().refused.clone()), (Route::NbkRecordCard, NbkAsk::PayAgain, None));
    assert_eq!((c.rec().card_name.as_str(), c.rec().can_review, c.open().pending_change(0)), ("Mia", false, 0));

    c.server.names_a_fee_of(600);
    c.app.tap(NbkAction::Answer(String::new(), NbkAsk::PayAgain, NbkAnswer::PayAgain));
    c.until("the review", |c| c.screen() == Route::NbkStepReview && c.still());
    let page = &mut c.app.st.view.nbk_step_review;
    page.review.question = NbkQuestion::default();
    page.can_send = true;
    let id = page.review.id.clone();
    c.app.tap(NbkAction::SendStep(id));
    c.until("the refusal", |c| c.screen() == Route::NbkRecordCard && c.still());
    assert!(c.rec().refused.is_some() && c.page().waiting.is_empty());
    assert_eq!((c.server.asked_for("/tx"), c.open().pending_change(0)), (0, 0));
    assert_eq!(c.app.st.keys.nbk.rows[&0].facts.told_lost, told, "nothing was sent, so it is asked again");
}

/// The worker says that something lost was not told, and by then nothing is lost any more: the button looks again.
#[test]
fn a_card_beside_a_loss_that_is_over_by_now_asks_for_another_look() {
    let mut c = found();
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    let free = c.takes_the_lane();
    c.app.tap(NbkAction::ReviewCard);
    let turn = c.app.st.keys.nbk.write.next_turn() - 1;
    let why = NbkNoCard::Refused { why: NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold } };
    c.app.st.card_reviewed(turn, Err(why));
    c.app.st.keys.nbk.stale = true;
    c.step();
    assert_eq!((c.rec().refused.clone(), c.rec().refused_notice.way_out), (Some(NbkNoCard::Refused { why: NbkRefused::LookAgain }), NbkWayOut::TryAgain));
    assert_eq!((c.rec().pay_again.ask, c.rec().can_review), (NbkAsk::Nothing, true));
    free.store(true, Ordering::SeqCst);
    c.until("all is done", Case::still);
    c.reviews_card();
}

/// Something is lost while the review of a card is open, and the book refuses to send beside it: the page is
/// back with its name and a button that works, and the next review asks.
#[test]
fn a_loss_found_while_the_review_of_a_card_is_open_comes_back_with_a_way_on() {
    let mut c = found();
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    c.reviews_card();
    c.app.st.step_not_sent(NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold });
    c.step();
    let page = c.rec().clone();
    assert_eq!((c.screen(), page.refused, page.can_review), (Route::NbkRecordCard, Some(NbkNoCard::Refused { why: NbkRefused::LookAgain }), true));
    assert_eq!((page.refused_notice.way_out, page.card_name.as_str()), (NbkWayOut::TryAgain, "Mia"));
    c.until("all is done", Case::still);
    c.app.st.keys.nbk.rows.get_mut(&0).unwrap().facts.told_lost = vec![[7; 32]];
    c.app.tap(NbkAction::ReviewCard);
    assert_eq!((c.screen(), c.rec().pay_again.ask), (Route::NbkRecordCard, NbkAsk::PayAgain));
}

/// The lost one is there after all: nothing is signed for the yes to paying beside it.
#[test]
fn a_card_is_not_signed_for_a_loss_that_is_none_any_more() {
    let mut c = found();
    let signed = c.has_signed();
    c.does(NbkAction::GiveUp(signed.compute_txid().to_string()));
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    c.does(NbkAction::ReviewCard); // also about one that the owner was not told of
    assert_eq!(c.rec().pay_again.ask, NbkAsk::PayAgain);
    c.server.has(signed, None);
    c.does(NbkAction::Answer(String::new(), NbkAsk::PayAgain, NbkAnswer::PayAgain));
    assert_eq!((c.screen(), c.rec().refused.clone()), (Route::NbkRecordCard, Some(NbkNoCard::Refused { why: NbkRefused::LookAgain })));
    assert_eq!(c.open().pending_change(0), 0);
    c.reviews_card();
    assert!(c.step_page().can_send && c.step_page().review.warnings.iter().all(|w| w.why != NbkWarn::BothCouldGoThrough));
}

/// A gone card and a loss: one question after the other, and both answers go along.
#[test]
fn a_gone_card_and_a_loss_are_asked_about_one_after_the_other() {
    let mut c = found();
    let tx = c.has_card(NbkCardForm::Hash);
    c.does(NbkAction::Refresh);
    c.server.lacks(&tx);
    c.does(NbkAction::SearchAgain(0));
    let NbkMissing { steps, cards, .. } = c.page().missing.clone();
    c.does(NbkAction::LetGoMissing(steps, cards.into_iter().map(|card| card.key).collect()));
    let signed = c.has_signed().compute_txid().to_string();
    c.does(NbkAction::GiveUp(signed));
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    let gone = |c: &mut Case| {
        c.does(NbkAction::ReviewCard);
        assert_eq!((c.rec().question.ask, c.rec().pay_again.ask), (NbkCardAsk::GoneCards, NbkAsk::Nothing));
        let keys = c.rec().question.cards.iter().map(|card| card.key.clone()).collect();
        c.does(NbkAction::AnswerCard(0, NbkCardAsk::GoneCards, keys, NbkCardAnswer::AllTheSame));
        assert_eq!((c.rec().question.ask, c.rec().pay_again.ask), (NbkCardAsk::Nothing, NbkAsk::PayAgain));
        assert_eq!((c.screen(), c.rec().can_review), (Route::NbkRecordCard, false));
    };
    gone(&mut c);
    c.app.tap(NbkAction::Answer(String::new(), NbkAsk::PayAgain, NbkAnswer::NotNow));
    gone(&mut c); // the first yes is gone too
    c.app.tap(NbkAction::Answer(String::new(), NbkAsk::PayAgain, NbkAnswer::PayAgain));
    c.until("the review", |c| c.screen() == Route::NbkStepReview && c.still());
    c.app.tap(UiAction::NavBack);
    // The worker is the first to know of the loss: the yes about the gone card stays for what is made then.
    let lost = c.page().lost.iter().map(|lost| lost.id.clone()).collect();
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::ToldOfLost(lost));
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    c.app.st.keys.nbk.rows.get_mut(&0).unwrap().facts.told_lost.clear();
    gone(&mut c);
    c.app.tap(NbkAction::Answer(String::new(), NbkAsk::PayAgain, NbkAnswer::PayAgain));
    c.until("the review", |c| c.screen() == Route::NbkStepReview);
}

/// As a note: until the server has answered, it is not known whether the one before went.
#[test]
fn no_card_is_reviewed_while_a_note_is_sent() {
    let mut c = found();
    c.does(NbkAction::WriteNote);
    c.app.tap(NbkAction::NoteText("a note".into()));
    c.app.tap(NbkAction::ReviewNote);
    c.until("the review", |c| c.screen() == Route::NbkReview && c.still());
    c.server.holds(Some("/tx"));
    c.app.tap(NbkAction::Send(c.app.st.view.nbk_review.id.clone()));
    c.until("it is given to the server", |c| c.server.asked_for("/tx") == 1);
    c.goes_back();
    c.app.tap(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    c.app.tap(NbkAction::ReviewCard);
    let why = NbkRefused::NotebookWaits { why: NbkWhy::EarlierNotSure };
    assert_eq!((c.screen(), c.rec().refused.clone()), (Route::NbkRecordCard, Some(NbkNoCard::Refused { why })));
    assert!(c.rec().can_review && c.rec().review_button != "Preparing…");
    c.server.holds(None);
    c.until("the answer", |c| !c.app.st.keys.nbk.write.is_sending() && c.still());
    c.reviews_card();
}

/// One that a restore found is shared only after the owner said that it is theirs, and that is kept.
#[test]
fn a_card_found_by_a_restore_waits_for_the_owner() {
    let mut c = opened();
    let tx = own_card(&c.server, RecordAs::Whole);
    c.server.has(tx, Some(101));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::OwnCard);
    assert_eq!((c.o().state, c.o().question.ask), (NbkOwnCardState::Ready, NbkCardAsk::FoundCard), "{:?}", c.o().refused);
    assert!(!c.o().can_share && c.o().link.is_empty() && c.o().words.words.is_empty());
    c.app.tap(NbkAction::SaveCardFile);
    assert!(!c.host.calls().iter().any(|call| matches!(call, crate::HostCall::SaveFile(_))));
    let keys: Vec<String> = c.o().question.cards.iter().map(|card| card.key.clone()).collect();
    c.app.tap(NbkAction::AnswerCard(0, NbkCardAsk::FoundCard, vec!["11".repeat(32)], NbkCardAnswer::ItIsMine));
    c.app.tap(NbkAction::AnswerCard(1, NbkCardAsk::FoundCard, keys.clone(), NbkCardAnswer::ItIsMine));
    c.quiet();
    assert!(!c.o().can_share);
    c.app.tap(NbkAction::AnswerCard(0, NbkCardAsk::FoundCard, keys, NbkCardAnswer::ItIsMine));
    c.until("it is shared", |c| c.o().can_share && !c.o().link.is_empty());
    c.leaves();
    c.no_card_left();
    c.comes_back();
    c.unlocks();
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::OwnCard);
    assert!(c.o().can_share && c.o().question.ask == NbkCardAsk::Nothing, "it was saved");
}

/// The answer is not in the file: the page says it, and asks again.
#[cfg(unix)]
#[test]
fn it_is_my_card_that_was_not_saved_is_said() {
    let mut c = opened();
    let tx = own_card(&c.server, RecordAs::Whole);
    c.server.has(tx, Some(101));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::OwnCard);
    let keys: Vec<String> = c.o().question.cards.iter().map(|card| card.key.clone()).collect();
    let mine = NbkAction::AnswerCard(0, NbkCardAsk::FoundCard, keys, NbkCardAnswer::ItIsMine);
    let folder = c.app.st.data_dir.join("nbk-local");
    assert!(c.o().notice.title.is_empty());
    allow(&folder, false);
    c.app.tap(mine.clone());
    c.until("the reason", |c| !c.o().notice.title.is_empty());
    allow(&folder, true);
    assert!(!c.o().can_share && c.o().question.ask == NbkCardAsk::FoundCard && !c.o().notice.text.is_empty());
    c.goes_back();
    c.does(NbkAction::OwnCard);
    assert!(c.o().notice.title.is_empty() && c.o().question.ask == NbkCardAsk::FoundCard);
    c.app.tap(mine);
    c.until("it is shared", |c| c.o().can_share);
    assert!(c.o().notice.title.is_empty());
}

/// "Record it again, it has no sender proof" is over once the proof is off, on both pages.
#[test]
fn nothing_has_to_be_recorded_again_once_the_proof_is_off() {
    let mut c = found();
    let off = |c: &mut Case| {
        c.does(NbkAction::SetSenderProof(false));
        c.does(NbkAction::AnswerCard(0, NbkCardAsk::TurnOffProof, vec![], NbkCardAnswer::TurnOff));
        assert_eq!(c.set().sender_proof, NbkSenderProof::Off);
    };
    c.does(NbkAction::CardSettings);
    off(&mut c);
    c.has_card(NbkCardForm::Whole);
    c.does(NbkAction::Refresh);
    c.does(NbkAction::CardSettings);
    c.does(NbkAction::SetSenderProof(true));
    // The settings are opened anew, so that the server has said what is wrong with the card.
    c.goes_back();
    c.does(NbkAction::CardSettings);
    assert_eq!(c.set().record_first, Some(NbkWhyRecord::WithoutProof));
    off(&mut c);
    assert_eq!(c.set().record_first, None);
    c.goes_back();
    c.does(NbkAction::OwnCard);
    assert!(c.o().can_share, "{:?}", c.o().refused);
}

/// The page of the own card stays open below that of recording, and says what is so when it is back.
#[test]
fn the_page_of_the_own_card_follows_the_book() {
    let mut c = found();
    c.does(NbkAction::CardSettings);
    c.does(NbkAction::SetSenderProof(false));
    c.does(NbkAction::AnswerCard(0, NbkCardAsk::TurnOffProof, vec![], NbkCardAnswer::TurnOff));
    c.has_card(NbkCardForm::Whole);
    c.does(NbkAction::Refresh);
    c.does(NbkAction::OwnCard);
    assert!(c.o().can_share, "{:?}", c.o().refused);
    let proof = |c: &mut Case, on: bool| {
        c.app.st.act(0, Given::Proof(on)); // the settings, saved while the page is open again
        c.until("the book", |c| c.app.st.keys.nbk.doing.is_empty());
        c.until("a look", |c| c.o().state != NbkOwnCardState::default() && c.still());
    };
    proof(&mut c, true);
    assert_eq!(c.o().refused, Some(NbkNoCard::RecordFirst { why: NbkWhyRecord::WithoutProof }));
    assert!(!c.o().can_share);
    proof(&mut c, false);
    assert!(c.o().refused.is_none() && c.o().can_share);
}

/// The same on the page to record one: "try again" is the review once more, and after a search the old
/// reason is gone.
#[test]
fn a_record_that_the_server_did_not_answer_can_be_reviewed_later() {
    let mut c = found();
    c.does(NbkAction::OwnCard);
    c.records(NbkCardForm::Hash, "Mia");
    for by_search in [true, false] {
        c.server.broken.store(true, Ordering::SeqCst);
        c.does(NbkAction::ReviewCard);
        assert!(c.screen() == Route::NbkRecordCard && c.rec().refused.is_some() && c.rec().can_review);
        c.server.broken.store(false, Ordering::SeqCst);
        if by_search {
            c.does(NbkAction::SearchAgain(0));
            assert_eq!((c.rec().refused.clone(), c.rec().card_name.as_str()), (None, "Mia"));
        }
    }
    c.reviews_card();
    c.goes_back();
    // What was typed is still wrong after a search.
    c.app.tap(NbkAction::CardName("x".repeat(33).into()));
    c.does(NbkAction::ReviewCard);
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.rec().refused, Some(NbkNoCard::Fault { why: NbkCardFault::Name }));
}

/// "Try again" of a server that did not answer asks for the card once more, and so does the end of a
/// search that the page asked for. A quick look at the notebook alone never brought it back.
#[test]
fn the_own_card_is_there_again_once_the_server_answers() {
    let mut c = found();
    c.has_card(NbkCardForm::Whole);
    let no_server = Some(NbkNoCard::Refused { why: NbkRefused::ServerMissing });
    for again in [NbkAction::OwnCard, NbkAction::SearchAgain(0)] {
        c.server.broken.store(true, Ordering::SeqCst);
        c.does(NbkAction::OwnCard);
        assert_eq!((c.screen(), c.o().refused.clone(), c.o().notice.way_out), (Route::NbkOwnCard, no_server.clone(), NbkWayOut::TryAgain));
        c.does(again.clone());
        assert!(!c.o().can_share && c.o().refused.is_some(), "the server is still away");
        c.server.broken.store(false, Ordering::SeqCst);
        c.does(again);
        assert!(c.screen() == Route::NbkOwnCard && c.o().can_share && c.o().refused.is_none(), "{:?}", c.o().refused);
        c.goes_back();
    }
    // The settings say what the page of the card found out, and it is asked anew there too.
    c.server.broken.store(true, Ordering::SeqCst);
    c.does(NbkAction::CardSettings);
    c.server.broken.store(false, Ordering::SeqCst);
    c.does(NbkAction::SearchAgain(0));
    assert!(c.screen() == Route::NbkCardSettings && c.app.st.keys.nbk.cards_own_file().is_empty() == c.o().link.is_empty());
    assert!(c.o().refused.is_none() && !c.o().link.is_empty(), "{:?}", c.o().refused);
}

#[test]
fn the_sender_proof_is_on_and_goes_off_only_after_the_warning() {
    let mut c = found();
    c.does(NbkAction::CardSettings);
    // After a restore it is on, and the owner is asked once.
    assert_eq!((c.screen(), c.set().sender_proof), (Route::NbkCardSettings, NbkSenderProof::OnAskOnce));
    assert!(c.set().question.ask == NbkCardAsk::ProofAfterRestore && !c.set().can_make_card);
    c.does(NbkAction::AnswerCard(0, NbkCardAsk::ProofAfterRestore, vec![], NbkCardAnswer::KeepOn));
    assert_eq!((c.set().sender_proof, c.set().question.ask), (NbkSenderProof::On, NbkCardAsk::Nothing));
    c.does(NbkAction::SetSenderProof(false));
    assert_eq!((c.set().sender_proof, c.set().question.ask), (NbkSenderProof::On, NbkCardAsk::TurnOffProof));
    assert_eq!(c.set().question.text, crate::copy::notebooks_cards::TURN_OFF_PROOF);
    c.does(NbkAction::AnswerCard(0, NbkCardAsk::ProofAfterRestore, vec![], NbkCardAnswer::TurnOff));
    assert_eq!(c.set().question.ask, NbkCardAsk::TurnOffProof);
    c.does(NbkAction::AnswerCard(0, NbkCardAsk::TurnOffProof, vec![], NbkCardAnswer::KeepOn));
    assert_eq!((c.set().sender_proof, c.set().question.ask), (NbkSenderProof::On, NbkCardAsk::Nothing));
    c.does(NbkAction::SetSenderProof(false));
    c.does(NbkAction::AnswerCard(0, NbkCardAsk::TurnOffProof, vec![], NbkCardAnswer::TurnOff));
    assert_eq!(c.set().sender_proof, NbkSenderProof::Off);
    assert!(!c.set().cost_text.is_empty());
    c.leaves();
    c.comes_back();
    c.unlocks();
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::CardSettings);
    assert_eq!(c.set().sender_proof, NbkSenderProof::Off, "it was saved");
    // The new card has no promise then.
    c.records(NbkCardForm::Whole, "Mia");
    c.reviews_card();
    c.sends_step();
    assert!(!placed(&c.server.sent()[0]).card.has_promise());
    c.does(NbkAction::CardSettings);
    c.does(NbkAction::SetSenderProof(true));
    assert_eq!(c.set().sender_proof, NbkSenderProof::On);
    // Its card says otherwise: it is recorded again first, with the same name.
    let tx = c.server.sent()[0].clone();
    c.server.has(tx, Some(102));
    c.goes_back();
    c.does(NbkAction::Refresh);
    c.does(NbkAction::OwnCard);
    assert_eq!(c.o().refused, Some(NbkNoCard::RecordFirst { why: NbkWhyRecord::WithoutProof }));
    assert!(!c.o().can_share && c.o().link.is_empty());
    c.app.tap(NbkAction::RecordCard(NbkWhichCard::Again, NbkCardForm::Whole));
    assert_eq!(c.rec().card_name.as_str(), "Mia");
    c.reviews_card();
    c.sends_step();
    assert!(placed(&c.server.sent()[1]).card.has_promise());
}

// --- a card that comes in ---

#[test]
fn a_new_contact_has_the_words_on_the_page_and_is_compared_only_by_the_tap() {
    for how in [NbkAddAs::WordsMatch, NbkAddAs::WithoutComparing] {
        let (mut c, link) = with_ana();
        c.app.tap(NbkAction::Contacts);
        c.gives(&format!("  {link}\n"));
        let a = c.a().clone();
        assert_eq!((a.looked.clone(), a.why, a.words.words.len()), (NbkLooked::Asks, Some(NbkWhyAsked::NewContact), 8), "{:?}", a.notice);
        assert!(c.people().is_empty() && !c.files().contains_key(CONTACTS), "nothing is saved before the tap");
        c.app.tap(NbkAction::AddCard("22".repeat(32), how)); // not the one on the page
        c.quiet();
        assert!(c.people().is_empty());
        c.app.tap(NbkAction::ContactName("a\nb".into()));
        c.app.tap(NbkAction::AddCard(a.card.clone(), how));
        assert!(c.a().looked == NbkLooked::Asks && !c.a().notice.title.is_empty(), "this is no name");
        c.app.tap(NbkAction::ContactName("Ana from work".into()));
        c.app.tap(NbkAction::AddCard(a.card.clone(), how));
        c.app.tap(NbkAction::AddCard(a.card.clone(), how));
        c.until("the contact", |c| c.screen() == Route::NbkContact && c.still());
        let compared = how == NbkAddAs::WordsMatch;
        assert_eq!(c.people(), [("Ana from work", compared, false)]);
        assert_eq!(c.p().proposed_name, "Ana");
        assert_eq!(c.p().compare_button.is_empty(), compared);

        // The same card again is told, and changes nothing.
        let file = c.files()[CONTACTS].clone();
        c.gives(&link);
        assert!(matches!(&c.a().looked, NbkLooked::AlreadyHeld { person, in_use: true } if person.contact == 0), "{:?}", c.a().looked);
        assert_eq!(c.files()[CONTACTS], file);
        // And it is there after a lock.
        c.leaves();
        c.no_card_left();
        assert_eq!(c.list().status, LOCKED);
        c.comes_back();
        c.unlocks();
        assert_eq!(c.people(), [("Ana from work", compared, false)]);
    }
}

#[test]
fn a_hostile_card_is_refused_and_nothing_of_it_is_kept() {
    let (mut c, link) = with_ana();
    let asked = |c: &Case| c.server.asked.lock().unwrap().len();
    c.app.tap(NbkAction::AddContactCard(None));
    let before = asked(&c);
    // No server hears of what is no card, and it is not kept.
    let main = CardPointer { network: Network::Mainnet, txid: [7; 32] }.to_text();
    for text in ["x".repeat(2_000_000), PHRASE.into(), main, format!("{link}q"), "graffito:card/f/AAAA".into()] {
        c.pastes(&text);
        assert!(matches!(c.a().looked, NbkLooked::NotAccepted { .. }), "{:?}", c.a().looked);
        assert!(c.a().card_text.is_empty() && c.a().card.is_empty() && !c.a().notice.text.is_empty());
    }
    c.app.tap(NbkAction::CardText("".into()));
    assert_eq!((c.a().looked.clone(), asked(&c)), (NbkLooked::NotAsked, before));

    let ana = placed(&c.server.chain.lock().unwrap().iter().find(|(tx, _)| link_to(tx) == link).unwrap().0);
    // Renamed: the file is not what was recorded.
    let mut renamed = ana.to_file();
    let at = renamed.windows(3).rposition(|name| name == b"Ana").unwrap();
    renamed[at..at + 3].copy_from_slice(b"Eva");
    let renamed = PlacedCard::from_file(&renamed, Network::Regtest).unwrap();
    assert_eq!(renamed.card.name(), "Eva");
    c.pastes(&renamed.to_link());
    assert_eq!(c.a().looked, NbkLooked::NotAccepted { why: NbkNotAccepted::NotRecorded });
    // One that is on no server.
    let nowhere = CardPointer { network: Network::Regtest, txid: [7; 32] }.to_text();
    c.pastes(&nowhere);
    assert_eq!(c.a().looked, NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { why: NbkUnfinished::WrongAnswer } });
    // A payment is no card.
    c.pastes(&link_to(&payment(0)));
    assert!(matches!(c.a().looked, NbkLooked::NotAccepted { .. }));
    assert!(c.people().is_empty() && !c.files().contains_key(CONTACTS));
}

/// The card of somebody else is not in the wallet that such a node watches, so it cannot find it. That
/// is said, and not that the server did not answer or that the card is not there.
#[test]
fn a_node_without_an_index_says_why_it_cannot_find_a_card() {
    let (mut c, link) = with_ana();
    let ana = c.server.chain.lock().unwrap().iter().find(|(tx, _)| link_to(tx) == link).unwrap().0.clone();
    c.server.lacks(&ana);
    c.server.has_no_index(true);
    c.gives(&link);
    let no_answer = NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { why: NbkUnfinished::NoAnswer } };
    assert_eq!((&c.a().looked, c.a().notice.text.as_str()), (&no_answer, "The server did not answer."), "another server");
    let looks = |c: &mut Case, no_index| {
        let given = CardGiven { number: 0, turn: c.app.st.keys.nbk.cards.look_for_tests().unwrap(), given: GivenCard::Text(link.as_str().into()), whose: None };
        c.open().says_card_given(given);
        c.node_does(Job::Card(0), no_index, true);
        c.a().notice.text.clone()
    };
    for (why, says) in [(NoIndex::Missing, "it has no transaction index. Turn it on (txindex=1)"), (NoIndex::Unfinished, "it is still building its transaction index.")] {
        let text = looks(&mut c, Some(why));
        assert!(text.starts_with("Your node cannot find the transaction of this card") && text.contains(says), "{text}");
        assert_eq!(c.a().looked, no_answer);
    }
    assert_eq!(looks(&mut c, None), "The server did not answer.");
    // The index is not to blame for a question that failed.
    c.server.faults.lock().unwrap().overloaded = true;
    assert_eq!(looks(&mut c, Some(NoIndex::Missing)), "The server did not answer.");
    c.server.faults.lock().unwrap().overloaded = false;
    // It is there: the index does not matter then.
    c.server.has(ana, Some(101));
    // Also if the node has it, and only cannot say in which block.
    c.server.faults.lock().unwrap().blind = true;
    assert!(looks(&mut c, Some(NoIndex::Missing)).starts_with("Your node cannot find"));
    c.server.faults.lock().unwrap().blind = false;
    looks(&mut c, Some(NoIndex::Missing));
    assert_eq!(c.a().looked, NbkLooked::Asks);
}

/// What the server before could not say about a card is not said of the next one.
#[test]
fn a_look_that_a_server_could_not_finish_is_not_said_of_the_next_one() {
    use super::super::super::nbk_work::CardLook;
    let (mut c, link) = with_ana();
    c.gives(&link);
    let turn = c.app.st.keys.nbk.cards.look_for_tests().unwrap();
    c.app.st.card_looked(turn, CardLook::NodeCannotSay(NoIndex::Missing));
    c.app.st.keys.nbk.stale = true;
    c.step();
    assert!(c.a().notice.text.contains("use another server for this"));
    let next = Server::start();
    c.app.st.node_urls.insert("regtest".into(), next.url.clone());
    c.until("open again", |c| c.list().status == NbkStatus::NotAsked);
    assert_eq!(c.a().looked, NbkLooked::LookAgain);
    assert!(!c.a().notice.text.contains("another server"), "{}", c.a().notice.text);
}

/// An own card that went out from its page, beside a contact: when it is gone, its coin still shows
/// that, also in a node without an index and after a lock. And the contact, whose card such a node
/// cannot find, is only not checked.
#[test]
fn a_card_from_its_page_keeps_what_shows_later_that_it_is_gone() {
    for form in [NbkCardForm::Whole, NbkCardForm::Hash] {
        let mut c = knows_ana();
        let ana = c.server.chain.lock().unwrap().iter().find(|(_, height)| *height == Some(101)).unwrap().0.clone();
        c.app.tap(NbkAction::Open(0));
        let card = c.has_card(form);
        c.app.tap(NbkAction::Open(0));
        c.does(NbkAction::Refresh);
        c.server.lacks(&card);
        c.server.lacks(&ana);
        c.server.has_no_index(true);
        for _ in 0..2 {
            c.locks_and_unlocks();
            c.app.tap(NbkAction::Open(0));
            // Behind the block of the card, which is in the book.
            c.server.ends_at(Some(101));
            c.node_looks(true, Some(NoIndex::Missing), true);
            assert_eq!(c.page().missing, NbkMissing::default(), "{form:?}");
            c.server.ends_at(None);
            c.node_looks(true, Some(NoIndex::Missing), true);
            let missing = c.page().missing.clone();
            assert!(missing.steps == [id(&card)] && missing.cards.len() == 1 && missing.can_let_go, "{form:?} {missing:?}");
            let people = &c.app.st.view.nbk_contacts.rows;
            assert_eq!((people.len(), people[0].chain), (1, NbkContactChain::NotChecked));
            // So a note is sealed for it as before, and no new card is asked for.
            let ana = &c.app.st.keys.nbk.write.people[0];
            assert!(!ana.to_compare && !ana.to_ask && people[0].to_line != crate::copy::notebooks_write::ASK_FOR_NEW_CARD);
        }
        c.server.has_no_index(false);
        c.server.has(ana, Some(101));
        c.does(NbkAction::Refresh);
        assert_eq!(c.app.st.view.nbk_contacts.rows[0].chain, NbkContactChain::Checked);
    }
}

/// Somebody records the card of somebody else under another name.
#[test]
fn a_copied_card_is_no_card_of_the_copier() {
    let (mut c, link) = with_ana();
    let ana = placed(&c.server.chain.lock().unwrap().iter().find(|(tx, _)| link_to(tx) == link).unwrap().0);
    sats_for(&c.server, COPIER, 0);
    let theirs = placed(&their_card(&c.server, COPIER, "Eve", RecordAs::Whole, 102));
    // Ana's card at the place of the copier, and the card of the copier at Ana's place.
    let copied = PlacedCard { card: ana.card.clone(), ..theirs.clone() };
    for wrong in [copied, PlacedCard { card: theirs.card, ..ana }] {
        c.gives(&wrong.to_link());
        assert_eq!(c.a().looked, NbkLooked::NotAccepted { why: NbkNotAccepted::NotRecorded });
    }
    assert!(c.people().is_empty());
}

#[test]
fn an_own_card_is_no_contact_also_not_that_of_another_notebook() {
    let mut c = found();
    let own = c.has_card(NbkCardForm::Whole);
    c.gives(&link_to(&own));
    assert_eq!(c.a().looked, NbkLooked::YourOwn, "{:?}", c.a().notice);
    c.goes_back();
    // Notebook 1 is found, and has one too.
    c.server.has(payment(1), Some(100));
    let other = made_with(PHRASE, 1, &c.server, |writer, own, book| {
        let new = NewCard { which: Which::Next, name: "Mia", record: RecordAs::Whole, proof: SenderProof::On, despite_gone: &[] };
        let Ok(made) = record_card(writer, own, book, &new, two_sats()) else { panic!() };
        made.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(other.clone(), Some(103));
    c.does(NbkAction::RefreshList);
    assert_eq!(c.rows().len(), 2);
    c.gives(&link_to(&other));
    assert_eq!(c.a().looked, NbkLooked::NotAccepted { why: NbkNotAccepted::OwnAddress });
    assert!(c.people().is_empty());
}

/// Duty: only a card in a block. A server that is late, fails, or is gone adds nobody.
#[test]
fn a_look_that_ends_late_or_not_at_all_adds_nobody() {
    let (mut c, link) = with_ana();
    let tx = c.server.chain.lock().unwrap().iter().find(|(tx, _)| link_to(tx) == link).unwrap().0.clone();
    c.server.has(tx.clone(), None);
    c.gives(&link);
    assert_eq!(c.a().looked, NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { why: NbkUnfinished::WaitsForABlock } });
    c.server.has(tx, Some(101));
    c.server.broken.store(true, Ordering::SeqCst);
    c.pastes(&link);
    assert!(matches!(c.a().looked, NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { .. } }), "{:?}", c.a().looked);
    c.server.broken.store(false, Ordering::SeqCst);
    // The page is left while the server thinks: nothing opens, nothing is kept.
    c.server.opens(false);
    c.app.tap(NbkAction::CardText(link.as_str().into()));
    assert_eq!(c.a().looked, NbkLooked::Looking);
    c.goes_back();
    c.app.tap(NbkAction::AddContactCard(None));
    c.server.opens(true);
    c.until("all is done", Case::still);
    assert_eq!((c.a().looked.clone(), c.a().card.as_str()), (NbkLooked::NotAsked, ""));
    // Two cards one after the other: only the last counts.
    c.server.opens(false);
    let nowhere = CardPointer { network: Network::Regtest, txid: [7; 32] }.to_text();
    c.app.tap(NbkAction::CardText(nowhere.as_str().into()));
    c.app.tap(NbkAction::CardText(link.as_str().into()));
    c.server.opens(true);
    c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
    assert_eq!(c.a().looked, NbkLooked::Asks);
    // Without a server.
    c.server.broken.store(true, Ordering::SeqCst);
    c.pastes(&nowhere);
    assert!(matches!(c.a().looked, NbkLooked::NotAccepted { .. }), "{:?}", c.a().looked);
    assert!(c.people().is_empty());
}

/// A card that waits for a block is named, however it came. The same one can be checked again, also without
/// its file, and it can be dropped for another one. What is behind it in the page stays: for whom it is.
#[test]
fn a_card_that_waits_is_named_and_can_be_checked_again_or_dropped() {
    const WAITS: NbkLooked = NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { why: NbkUnfinished::WaitsForABlock } };
    for came in ["pointer", "link", "file"] {
        for whose in [None, Some(0)] {
            let mut c = if whose.is_some() { knows_ana() } else { found() };
            sats_for(&c.server, COPIER, 0);
            let next = their_card(&c.server, COPIER, "Eve", RecordAs::Whole, 120);
            c.server.has(next.clone(), None);
            c.app.tap(NbkAction::AddContactCard(whose));
            match came {
                "pointer" => c.app.tap(NbkAction::CardText(CardPointer { network: Network::Regtest, txid: parsed(&next).txid() }.to_text().as_str().into())),
                "link" => c.app.tap(NbkAction::CardText(placed(&next).to_link().as_str().into())),
                _ => {
                    c.host.next_pick_bytes(&placed(&next).to_file());
                    c.app.tap(NbkAction::CardFile);
                }
            }
            for _ in 0..2 {
                c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
                assert_eq!(c.a().looked, WAITS, "{came}");
                assert!(c.a().notice.text.starts_with("The name written on the card is “Eve”."), "{came}: {}", c.a().notice.text);
                assert!(!format!("{:?}", c.a()).contains("Eve") && !c.a().card_text.is_empty() && c.a().buttons.is_empty());
                c.app.tap(NbkAction::CardText(c.a().card_text.as_str().into()));
                assert_eq!(c.a().looked, NbkLooked::Looking);
            }
            c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
            c.app.tap(NbkAction::CardText("".into()));
            assert_eq!((c.a().looked.clone(), c.a().whose.as_ref().map(|person| person.contact)), (NbkLooked::NotAsked, whose));
            assert!(c.a().card_text.is_empty() && c.a().notice.text.is_empty() && c.a().title == "Add contact");
            c.server.has(next.clone(), Some(121));
            c.pastes(&placed(&next).to_link());
            assert_eq!(c.a().looked, NbkLooked::Asks, "{came}");
        }
    }
}

/// A card takes a name that turns the direction of a text around. The notice leaves it out then.
#[test]
fn a_card_that_waits_is_not_named_by_what_turns_the_text_around() {
    let mut c = found();
    sats_for(&c.server, COPIER, 0);
    let next = their_card(&c.server, COPIER, "Eve\u{202e}anA", RecordAs::Whole, 120);
    c.server.has(next.clone(), None);
    c.app.tap(NbkAction::AddContactCard(None));
    c.pastes(&placed(&next).to_link());
    assert!(matches!(c.a().looked, NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { why: NbkUnfinished::WaitsForABlock } }), "{:?}", c.a().looked);
    assert_eq!(c.a().notice, crate::copy::notebooks_cards::card_waits(""));
}

#[test]
fn a_contact_that_the_disk_does_not_take_is_not_there() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    let folder = c.app.st.data_dir.join("nbk-local");
    allow(&folder, false);
    c.app.tap(NbkAction::AddCard(c.a().card.clone(), NbkAddAs::WordsMatch));
    c.until("the answer", |c| c.a().looked != NbkLooked::Looking);
    allow(&folder, true);
    assert_eq!((c.screen(), c.a().looked.clone()), (Route::NbkAddContact, NbkLooked::LookAgain));
    assert!(!c.a().notice.text.is_empty() && c.people().is_empty());
    c.pastes(&link);
    c.adds(NbkAddAs::WordsMatch);
    assert_eq!(c.people(), [("Ana", true, false)]);
}

// --- a contact ---

#[test]
fn a_contact_is_renamed_compared_and_removed_by_the_owner() {
    let mut c = knows_ana();
    assert_eq!(c.people(), [("Ana", false, false)]);
    c.app.tap(NbkAction::ContactName("x\u{202e}".into()));
    c.app.tap(NbkAction::SaveContactName(0));
    assert!(!c.p().notice.title.is_empty());
    c.app.tap(NbkAction::ContactName("Anna".into()));
    c.app.tap(NbkAction::SaveContactName(1)); // somebody else
    c.quiet();
    assert_eq!(c.people(), [("Ana", false, false)]);
    c.app.tap(NbkAction::SaveContactName(0));
    c.until("the name", |c| c.people() == [("Anna", false, false)]);

    // The words: only "they match" for the card on the page counts.
    c.app.tap(NbkAction::CompareWords(0));
    let compare = c.app.st.view.nbk_compare.clone();
    assert_eq!((c.screen(), compare.words.words.len()), (Route::NbkCompare, 8));
    c.app.tap(NbkAction::WordsSaid(0, "33".repeat(32), NbkWordsSaid::Match));
    assert_eq!(c.screen(), Route::NbkCompare);
    c.goes_back();
    c.app.tap(NbkAction::WordsSaid(0, compare.card.clone(), NbkWordsSaid::Match)); // not on its page
    c.quiet();
    assert_eq!((c.screen(), c.people()), (Route::NbkContact, vec![("Anna", false, false)]));
    c.app.tap(NbkAction::CompareWords(0));
    c.app.tap(NbkAction::WordsSaid(0, compare.card.clone(), NbkWordsSaid::Differ));
    assert_eq!((c.screen(), c.p().question.ask), (Route::NbkContact, NbkContactAsk::WordsDiffer));
    c.app.tap(NbkAction::AnswerContact(0, NbkContactAsk::Remove, NbkContactAnswer::Remove)); // another question
    c.app.tap(NbkAction::AnswerContact(0, NbkContactAsk::WordsDiffer, NbkContactAnswer::NotNow));
    c.app.tap(NbkAction::CompareWords(0));
    c.app.tap(NbkAction::WordsSaid(0, compare.card, NbkWordsSaid::Match));
    c.until("compared", |c| c.people() == [("Anna", true, false)]);

    c.app.tap(NbkAction::AnswerContact(0, NbkContactAsk::Remove, NbkContactAnswer::Remove)); // nobody asked
    c.app.tap(NbkAction::RemoveContact(0));
    assert_eq!(c.p().question.ask, NbkContactAsk::Remove);
    c.app.tap(NbkAction::AnswerContact(0, NbkContactAsk::Remove, NbkContactAnswer::Remove));
    c.until("nobody", |c| c.people().is_empty());
    assert_eq!(c.screen(), Route::NbkContacts);
    assert!(c.app.st.keys.nbk.write.people.is_empty());
}

/// Duty 8: the next card is taken over by the chain and saved with the trust. The words stay
/// compared, since the compared card named the next one. Those of a card by hand do not.
#[test]
fn the_next_card_of_a_contact_is_taken_over_and_one_by_hand_is_not_compared() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    c.adds(NbkAddAs::WordsMatch);
    assert_eq!(c.people(), [("Ana", true, false)]);
    let next = their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 105);
    c.does(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    assert_eq!(c.people(), [("Ana", true, false)]);
    let mailbox = |c: &Case| c.app.st.keys.nbk.write.people[0].card.as_ref().unwrap().mailbox_script();
    assert_eq!(mailbox(&c), placed(&next).card.mailbox_script());
    // The earlier one is known, and nobody is there twice.
    c.gives(&link);
    assert!(matches!(c.a().looked, NbkLooked::AlreadyHeld { in_use: false, .. }), "{:?}", c.a().looked);
    c.leaves();
    c.comes_back();
    c.unlocks();
    assert_eq!((c.people(), mailbox(&c)), (vec![("Ana", true, false)], placed(&next).card.mailbox_script()));

    // A card of another chain for the same contact: asked, and then it has to be compared.
    sats_for(&c.server, COPIER, 0);
    let other = their_card(&c.server, COPIER, "Ana", RecordAs::Whole, 106);
    c.app.tap(NbkAction::AddContactCard(Some(0)));
    c.pastes(&link_to(&other));
    assert_eq!((c.a().looked.clone(), c.a().why), (NbkLooked::Asks, Some(NbkWhyAsked::OtherChain)));
    assert_eq!(mailbox(&c), placed(&next).card.mailbox_script(), "not before the tap");
    c.adds(NbkAddAs::WithoutComparing);
    assert_eq!((c.people(), mailbox(&c)), (vec![("Ana", false, false)], placed(&other).card.mailbox_script()));
}

/// A chain that is over asks for a card by hand: until then nothing is sealed for the old one, also
/// when a server says nothing of it later.
#[test]
fn nothing_is_sealed_for_a_contact_whose_chain_is_over() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    c.adds(NbkAddAs::WordsMatch);
    assert_eq!((c.p().can_get_private, c.p().new_card_button.as_str()), (Some(NbkHasCard::Yes), ""));
    c.app.tap(NbkAction::WriteTo(0));
    c.until("ready to write", Case::still);
    c.app.tap(NbkAction::NoteText("Only for you".into()));
    c.until("ready", |c| c.app.st.view.nbk_write.can_review && c.still());
    // She ends her notebook.
    let away = made_with(THEIRS, 0, &c.server, |writer, _, book| {
        let rest = [&[0, 20][..], &[9; 20]].concat();
        let Ok(made) = app_core::notebook_pay::end(writer, book, &[], &rest, two_sats()) else { panic!() };
        made.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(away, Some(105));
    c.app.tap(NbkAction::ReviewNote);
    c.until("a refusal", |c| c.app.st.view.nbk_write.refused.is_some() && c.still());
    assert_eq!(c.app.st.view.nbk_write.recipients[0].card, NbkHasCard::HasToBeCompared);
    assert!(c.app.st.view.nbk_review.id.is_empty() && c.screen() == Route::NbkWrite);
    c.goes_back();
    c.app.tap(NbkAction::OpenContact(0));
    assert_eq!((c.p().chain, c.p().can_get_private), (NbkContactChain::Ended, Some(NbkHasCard::HasToBeCompared)));
    assert!(!c.p().new_card_button.is_empty());
    // "Write to" says why it does nothing, and does nothing.
    assert!(c.p().write_refused.contains("Add the new card of Ana first."), "{}", c.p().write_refused);
    c.app.tap(NbkAction::WriteTo(0));
    assert_eq!(c.screen(), Route::NbkContact);
    c.server.broken.store(true, Ordering::SeqCst);
    c.app.st.look_at_notebooks(Job::One { number: 0, whole: false });
    c.until("all is done", Case::still);
    c.server.broken.store(false, Ordering::SeqCst);
    assert_eq!(c.p().can_get_private, Some(NbkHasCard::HasToBeCompared));
    // Her new card, by hand, is used again.
    sats_for(&c.server, COPIER, 0);
    let new = their_card(&c.server, COPIER, "Ana", RecordAs::Whole, 106);
    c.app.tap(NbkAction::AddContactCard(Some(0)));
    c.pastes(&link_to(&new));
    c.adds(NbkAddAs::WordsMatch);
    assert_eq!((c.p().can_get_private, c.people()), (Some(NbkHasCard::Yes), vec![("Ana", true, false)]));
    assert_eq!(c.p().write_refused, "");
    c.app.tap(NbkAction::WriteTo(0));
    assert_eq!(c.screen(), Route::NbkWrite);
}

/// Each way a chain can be over, and each that leaves the card in use: the button and the reason
/// beside it always say the same.
#[test]
fn write_to_is_offered_exactly_while_a_private_note_can_be_sealed() {
    use NbkContactChain::*;
    for chain in [NotChecked, Checked, Waiting, ServerContradictsItself, NotRecorded, Broken, Ended] {
        let mut c = knows_ana();
        let mut people = c.app.st.keys.nbk.cards.people_for_tests();
        people.all[0].chain = chain;
        c.app.st.people_said(people);
        c.app.st.keys.nbk.stale = true;
        c.step();
        let is_over = matches!(chain, NotRecorded | Broken | Ended);
        assert_eq!((c.p().write_refused.is_empty(), c.p().can_get_private == Some(NbkHasCard::Yes)), (!is_over, !is_over), "{chain:?}");
        assert!(!is_over || !c.p().new_card_button.is_empty(), "{chain:?}: the button that takes its place");
        match chain {
            Broken => assert_eq!(c.p().chain_text, "New notes from Ana cannot be checked. Ask Ana for the new card."),
            Ended => assert_eq!(c.p().chain_text, "This notebook looks closed. Ask Ana for the card of another one."),
            _ => {}
        }
        // The words of a notebook that has ended help with nothing.
        assert_eq!(c.p().compare_button.is_empty(), chain == Ended, "{chain:?}");
        c.app.tap(NbkAction::CompareWords(0));
        assert_eq!(c.screen(), if chain == Ended { Route::NbkContact } else { Route::NbkCompare }, "{chain:?}");
        if chain != Ended {
            c.goes_back();
        }
        c.app.tap(NbkAction::WriteTo(0));
        assert_eq!(c.screen(), if is_over { Route::NbkContact } else { Route::NbkWrite }, "{chain:?}");
    }
}

/// "Not checked yet", as on a node without a transaction index, stops nothing. Only a card that is not
/// used any more is asked for, and then each page says so.
#[test]
fn only_a_card_that_is_not_used_any_more_is_asked_for() {
    use crate::copy::notebooks_write::ASK_FOR_NEW_CARD;
    use NbkContactChain as C;
    let mut c = knows_ana();
    c.does(NbkAction::Open(0));
    c.does(NbkAction::Refresh); // nothing new is said of her after this
    c.does(NbkAction::WriteNote);
    c.app.tap(NbkAction::AddContact(0));
    for (chain, asks) in [
        (C::NotRecorded, true), (C::NotChecked, false), (C::Broken, true), (C::Checked, false), (C::Ended, true),
        (C::Waiting, false), (C::ServerContradictsItself, false),
    ] {
        let mut people = c.app.st.keys.nbk.cards.people_for_tests();
        people.all[0].chain = chain;
        c.app.st.people_said(people);
        c.app.tap(NbkAction::NoteText(format!("Only for you, {chain:?}").as_str().into()));
        c.until("the page", |c| c.still() && c.app.st.view.nbk_write.can_review != asks);
        let v = &c.app.st.view;
        let (w, row) = (&v.nbk_write, &v.nbk_contacts.rows[0]);
        let said = if asks { ASK_FOR_NEW_CARD } else { "" };
        assert_eq!((row.chain, w.recipients[0].card_text.as_str(), row.to_line == ASK_FOR_NEW_CARD), (chain, said, asks));
        assert_eq!(w.recipients[0].card, if asks { NbkHasCard::HasToBeCompared } else { NbkHasCard::Yes }, "{chain:?}");
        assert_eq!((w.private_off.is_empty(), w.refused_short.is_empty(), w.refused.is_none()), (!asks, !asks, !asks), "{chain:?}");
    }
}

/// What was found is still so after a lock, a restart and with another answer of a server. Nothing is
/// sealed for that card until the owner takes one by hand; the same one is enough.
#[test]
fn a_chain_that_is_over_is_so_after_a_lock_and_a_restart() {
    for (over, broken) in [(NbkContactChain::Ended, false), (NbkContactChain::Broken, true)] {
        let (mut c, link) = with_ana();
        c.gives(&link);
        c.adds(NbkAddAs::WordsMatch);
        let away = made_with(THEIRS, 0, &c.server, |writer, _, book| {
            let rest = [&[0, 20][..], &[9; 20]].concat();
            let Ok(made) = app_core::notebook_pay::end(writer, book, &[], &rest, two_sats()) else { panic!() };
            made.send(book, writer.keys).unwrap().into_bytes()
        });
        if broken {
            // The engine's own tests have a broken chain on a server.
            c.open().people_say(|people| people.change(|all| {
                all[0].set_over(app_core::notebook_cards::Over::Broken);
                Ok(())
            }));
        } else {
            c.server.has(away.clone(), Some(105));
            c.does(NbkAction::Open(0));
            c.does(NbkAction::Refresh);
        }
        let is_over = |c: &mut Case, when: &str| {
            c.app.tap(NbkAction::Contacts);
            c.app.tap(NbkAction::OpenContact(0));
            assert_eq!((c.p().chain, c.p().can_get_private), (over, Some(NbkHasCard::HasToBeCompared)), "{when}");
            assert!(!c.p().new_card_button.is_empty());
            c.app.tap(NbkAction::WriteTo(0));
            assert_eq!(c.screen(), Route::NbkContact, "{when}");
            assert!(c.p().write_refused.starts_with("Add the new card of Ana first."), "{when}");
            // The page of writing takes the contact, and says the same of the card.
            c.app.tap(NbkAction::Open(0));
            c.app.tap(NbkAction::WriteNote);
            c.app.tap(NbkAction::AddContact(0));
            c.until("the page of writing", Case::still);
            assert_eq!(c.app.st.view.nbk_write.recipients[0].card, NbkHasCard::HasToBeCompared, "{when}");
            c.goes_back();
        };
        c.until("it is known", |c| c.app.st.keys.nbk.write.people[0].to_compare);
        is_over(&mut c, "found");

        // A server that says nothing of what comes after the card, and one that denies it.
        for (silent, when) in [(true, "silent"), (false, "denied")] {
            for restart in [false, true] {
                c.leaves();
                c.comes_back();
                if restart {
                    c.app.st.keys.nbk = Notebooks::new(true);
                }
                c.server.lacks(&away);
                c.server.is_blind(silent);
                if restart {
                    c.app.effects();
                }
                c.unlocks_again();
                is_over(&mut c, when);
                c.does(NbkAction::Open(0));
                c.does(NbkAction::Refresh);
                is_over(&mut c, when);
            }
        }

        // The same card by hand: not while the server shows that the chain is over.
        if !broken {
            c.server.has(away.clone(), Some(105));
            c.app.tap(NbkAction::AddContactCard(Some(0)));
            c.pastes(&link);
            assert!(matches!(c.a().looked, NbkLooked::AlreadyHeld { in_use: true, .. }), "{:?}", c.a().looked);
            // The next server does not know of the end. What this one showed is forgotten at the lock.
            c.server.lacks(&away);
            c.leaves();
            c.comes_back();
            c.unlocks_again();
        }
        c.app.tap(NbkAction::AddContactCard(Some(0)));
        c.pastes(&link);
        assert_eq!(c.a().why, Some(if broken { NbkWhyAsked::ChainBroken } else { NbkWhyAsked::ChainEnded }), "{:?}", c.a().looked);
        c.adds(NbkAddAs::WordsMatch);
        assert_eq!((c.p().can_get_private, c.people()), (Some(NbkHasCard::Yes), vec![("Ana", true, false)]));
        c.does(NbkAction::Refresh);
        assert!(!c.app.st.keys.nbk.write.people[0].to_compare);
    }
}

/// The disk refuses while the chain is found to be over: it is known all the same, and saved later.
#[cfg(unix)]
#[test]
fn a_chain_that_is_over_is_known_also_when_the_disk_refuses() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    c.adds(NbkAddAs::WordsMatch);
    let away = made_with(THEIRS, 0, &c.server, |writer, _, book| {
        let rest = [&[0, 20][..], &[9; 20]].concat();
        let Ok(made) = app_core::notebook_pay::end(writer, book, &[], &rest, two_sats()) else { panic!() };
        made.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(away.clone(), Some(105));
    let folder = c.app.st.data_dir.join("nbk-local");
    let before = c.files()[CONTACTS].clone();
    allow(&folder, false);
    c.does(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    allow(&folder, true);
    assert!(c.app.st.keys.nbk.write.people[0].to_compare && c.files()[CONTACTS] == before);
    c.server.lacks(&away);
    // The book is another one: what was seen of the chain so far is gone with the old one.
    std::fs::remove_file(c.path("nbk-book")).unwrap();
    c.does(NbkAction::Refresh);
    assert!(c.app.st.keys.nbk.write.people[0].to_compare && c.files()[CONTACTS] != before);
}

#[test]
fn silence_of_a_server_mends_no_chain() {
    use super::super::super::nbk_work::chain_now;
    use app_core::notebook_state::ContactChain as Found;
    use NbkContactChain::*;
    for (over, found) in [(Broken, Found::Broken), (Ended, Found::Ended)] {
        for later in [Found::NotChecked, Found::Checked, Found::NotRecorded] {
            assert_eq!(chain_now(Some(over), later), over);
        }
        for before in [None, Some(Checked), Some(NotRecorded)] {
            assert_eq!(chain_now(before, found), over);
        }
    }
    for before in [None, Some(Checked)] {
        assert_eq!(chain_now(before, Found::NotChecked), NotChecked);
    }
    // Only who has the card in its transaction says that it is there.
    for silent in [Found::NotChecked, Found::ServerContradictsItself] {
        assert_eq!(chain_now(Some(NotRecorded), silent), NotRecorded);
    }
    assert_eq!((chain_now(Some(NotRecorded), Found::Checked), chain_now(Some(NotRecorded), Found::Waiting)), (Checked, Waiting));
}

/// The disk refuses until the lock. The next unlock knows it all the same, saves it, and a server that
/// says nothing of it changes nothing. An erase leaves nothing of it.
#[cfg(unix)]
#[test]
fn what_the_disk_refused_of_a_chain_is_known_after_a_lock() {
    for (not_there, chain) in [(false, NbkContactChain::Ended), (true, NbkContactChain::NotRecorded)] {
        let (mut c, link) = with_ana();
        c.gives(&link);
        c.adds(NbkAddAs::WordsMatch);
        let hers = c.server.chain.lock().unwrap().iter().find(|(_, height)| *height == Some(101)).unwrap().0.clone();
        let away = made_with(THEIRS, 0, &c.server, |writer, _, book| {
            let rest = [&[0, 20][..], &[9; 20]].concat();
            let Ok(made) = app_core::notebook_pay::end(writer, book, &[], &rest, two_sats()) else { panic!() };
            made.send(book, writer.keys).unwrap().into_bytes()
        });
        if not_there { c.server.lacks(&hers) } else { c.server.has(away.clone(), Some(105)) }
        // What was seen of her chain so far is forgotten.
        c.leaves();
        c.comes_back();
        c.unlocks_again();
        let folder = c.app.st.data_dir.join("nbk-local");
        let before = c.files()[CONTACTS].clone();
        allow(&folder, false);
        c.does(NbkAction::Open(0));
        c.does(NbkAction::Refresh);
        c.until("it is known", |c| c.app.st.keys.nbk.write.people[0].to_compare);
        c.leaves();
        c.server.is_blind(true);
        c.server.lacks(&away);
        c.server.has(hers, Some(101));
        allow(&folder, true);
        assert_eq!(c.files()[CONTACTS], before);
        for round in ["after the lock", "after it was saved and the app started anew"] {
            c.comes_back();
            c.unlocks_again();
            c.app.tap(NbkAction::Contacts);
            c.app.tap(NbkAction::OpenContact(0));
            assert_eq!((c.p().chain, c.p().can_get_private), (chain, Some(NbkHasCard::HasToBeCompared)), "{round}");
            c.app.tap(NbkAction::Open(0));
            c.does(NbkAction::Refresh);
            assert!(c.app.st.keys.nbk.write.people[0].to_compare && c.files()[CONTACTS] != before, "{round}");
            c.leaves();
            c.app.st.keys.nbk = Notebooks::new(true);
        }
        c.comes_back();
        c.unlocks_again();
        // The server has it again, so this one is over. An end is not.
        c.server.is_blind(false);
        c.does(NbkAction::Open(0));
        c.does(NbkAction::Refresh);
        assert_eq!(c.app.st.keys.nbk.write.people[0].to_compare, !not_there);
    }
}

/// What the disk did not take is about one card. A contact who has another one by then does not get it.
#[test]
fn what_was_not_saved_goes_only_to_the_card_that_it_is_about() {
    use super::super::super::nbk_work::put_earlier;
    use app_core::notebook_cards::Over;
    let c = knows_ana();
    let hash = c.app.st.keys.nbk.cards.people_for_tests().all[0].hash;
    c.open().people_say(|people| people.change(|all| {
        for (card, is_this) in [(hash, true), ([7; 32], false)] {
            let put = |chain| {
                let mut all = all.to_vec();
                put_earlier(&mut all, &[(0, (card, chain))].into());
                (all[0].chain_is_over(), all[0].is_not_recorded())
            };
            assert_eq!(put(NbkContactChain::Ended), (is_this.then_some(Over::Ended), false));
            assert_eq!(put(NbkContactChain::NotRecorded), (None, is_this));
        }
        Ok(())
    }));
}

/// The disk refuses while something is found that stops a contact, and is there again when the owner has a
/// next card looked at: the stop is saved first, so it is known to that look and stays with the old card.
#[cfg(unix)]
#[test]
fn a_stop_that_was_not_saved_does_not_go_to_the_next_card() {
    use super::super::super::nbk_work::BeforeJudgement;
    for not_there in [false, true] {
        let (mut c, link) = with_ana();
        c.gives(&link);
        c.adds(NbkAddAs::WordsMatch);
        let hers = c.server.chain.lock().unwrap().iter().find(|(_, height)| *height == Some(101)).unwrap().0.clone();
        let away = ends_hers(&c.server);
        if not_there { c.server.lacks(&hers) } else { c.server.has(away.clone(), Some(105)) }
        c.leaves();
        c.comes_back();
        c.unlocks_again();
        let folder = c.app.st.data_dir.join("nbk-local");
        allow(&folder, false);
        c.does(NbkAction::Open(0));
        c.does(NbkAction::Refresh);
        c.until("it is known", |c| c.app.st.keys.nbk.write.people[0].to_compare);
        // This server knows of no end, and has a next card.
        c.server.lacks(&away);
        c.server.has(hers.clone(), Some(101));
        let next = their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 105);
        if not_there { c.server.lacks(&hers) }
        // While the disk still refuses, the look ends without a card.
        c.app.tap(NbkAction::AddContactCard(Some(0)));
        c.pastes(&link_to(&next));
        assert_eq!(c.a().looked, NbkLooked::LookAgain);
        assert_eq!(c.app.st.keys.nbk.cards.people_for_tests().all[0].cards.len(), 1);
        c.leaves();
        c.comes_back();
        c.unlocks_again();
        c.app.tap(NbkAction::AddContactCard(Some(0)));
        let stop = BeforeJudgement::stops(&c.open());
        c.app.tap(NbkAction::CardText(link_to(&next).as_str().into()));
        c.until("the refresh before the look is over", |_| stop.is_there());
        allow(&folder, true);
        c.server.has(hers, Some(101));
        drop(stop);
        c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
        let ana = c.app.st.keys.nbk.cards.people_for_tests().all[0].clone();
        if not_there {
            assert!(matches!(c.a().looked, NbkLooked::Takes { .. }), "{:?}", c.a().looked);
            assert!(ana.cards.len() == 2 && !ana.asks_for_card(), "{:?}", ana.chain);
        } else {
            assert_eq!((c.a().looked.clone(), c.a().why), (NbkLooked::Asks, Some(NbkWhyAsked::ChainEnded)));
            assert_eq!((ana.cards.len(), ana.chain), (1, NbkContactChain::Ended));
            c.adds(NbkAddAs::WordsMatch);
        }
        assert_eq!(c.app.st.keys.nbk.write.people[0].to_compare, false);
        // Nothing of the old stop comes back.
        c.leaves();
        c.comes_back();
        c.unlocks_again();
        assert!(!c.app.st.keys.nbk.write.people[0].to_compare, "{not_there}");
    }
}

/// She ends her notebook.
fn ends_hers(server: &Server) -> bitcoin::Transaction {
    made_with(THEIRS, 0, server, |writer, _, book| {
        let rest = [&[0, 20][..], &[9; 20]].concat();
        let Ok(made) = app_core::notebook_pay::end(writer, book, &[], &rest, two_sats()) else { panic!() };
        made.send(book, writer.keys).unwrap().into_bytes()
    })
}

/// A card waits for the owner's yes when the chain of the one in use is found to be over, and the disk
/// refuses that. The yes takes it away with the old card, in the same step: nobody sees the new card with
/// it, and it does not come back after a lock.
#[cfg(unix)]
#[test]
fn an_accepted_card_never_has_the_stop_of_the_one_before() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    c.adds(NbkAddAs::WordsMatch);
    sats_for(&c.server, COPIER, 0);
    let other = their_card(&c.server, COPIER, "Ana", RecordAs::Whole, 106);
    c.app.tap(NbkAction::AddContactCard(Some(0)));
    c.pastes(&link_to(&other));
    assert_eq!(c.a().looked, NbkLooked::Asks);
    let folder = c.app.st.data_dir.join("nbk-local");
    allow(&folder, false);
    let away = ends_hers(&c.server);
    c.server.has(away, Some(105));
    c.app.st.look_at_notebooks(Job::One { number: 0, whole: false });
    c.until("it is known", |c| c.app.st.keys.nbk.write.people[0].to_compare && c.still());
    allow(&folder, true);
    // No refresh follows: it would mend what is left over.
    let free = c.takes_the_lane();
    let new = placed(&other);
    let new = new.card.hash(&new.origin);
    c.app.tap(NbkAction::AddCard(c.a().card.clone(), NbkAddAs::WordsMatch));
    let end = Instant::now() + LONG;
    while c.screen() != Route::NbkContact {
        assert!(Instant::now() < end, "timed out");
        // After each word of a worker, and not only after all of them.
        c.app.st.drain_pending(&mut |_| {}, &mut |st| {
            let ana = st.keys.nbk.cards.people_for_tests().all[0].clone();
            assert!(ana.hash != new || !ana.asks_for_card(), "the new card has the stop of the old one");
        });
        c.app.effects();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!((c.p().can_get_private, c.people()), (Some(NbkHasCard::Yes), vec![("Ana", true, false)]));
    c.leaves();
    free.store(true, Ordering::SeqCst);
    c.quiet();
    c.comes_back();
    c.unlocks();
    c.app.tap(NbkAction::Contacts);
    c.app.tap(NbkAction::OpenContact(0));
    assert_eq!((c.p().chain, c.p().can_get_private), (NbkContactChain::NotChecked, Some(NbkHasCard::Yes)));
}

/// The block of the card in use goes, and the chain has the card in another transaction. While the disk
/// refuses that one, the gone one is in use, and nothing is sealed for it.
#[cfg(unix)]
#[test]
fn a_gone_card_is_not_used_until_the_one_instead_is_saved() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    c.adds(NbkAddAs::WordsMatch);
    let next = their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 105);
    c.does(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    let ana = |c: &Case| c.app.st.keys.nbk.cards.people_for_tests().all[0].clone();
    assert_eq!((ana(&c).cards.len(), ana(&c).asks_for_card()), (2, false));
    c.server.lacks(&next);
    let between = made_with(THEIRS, 0, &c.server, |writer, _, book| {
        let note = app_core::notebook_send::NewNote::Myself { text: "for me", password: None };
        let Ok(made) = app_core::notebook_send::write(writer, book, &note, two_sats()) else { panic!() };
        made.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(between, Some(105));
    let again = their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 106);
    assert_ne!(again.compute_txid(), next.compute_txid());
    let forgets = |c: &mut Case| {
        c.leaves();
        c.comes_back();
        c.unlocks_again();
        c.does(NbkAction::Open(0));
        c.does(NbkAction::Refresh);
    };
    let folder = c.app.st.data_dir.join("nbk-local");
    allow(&folder, false);
    for round in ["found", "after a lock"] {
        forgets(&mut c);
        assert_eq!((ana(&c).cards.len(), ana(&c).asks_for_card()), (2, true), "{round}");
        assert!(c.app.st.keys.nbk.write.people[0].to_compare, "{round}");
    }
    allow(&folder, true);
    c.does(NbkAction::Refresh);
    assert_eq!((ana(&c).cards.len(), ana(&c).asks_for_card(), ana(&c).compared), (3, false, true));
    assert_eq!(ana(&c).hash, { let card = placed(&again); card.card.hash(&card.origin) });
}

/// The disk did not take that the chain is over, and the next server shows a next card and no end: the
/// contact does not get it without asking.
#[cfg(unix)]
#[test]
fn a_chain_that_is_over_and_not_saved_gives_no_card() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    c.adds(NbkAddAs::WordsMatch);
    let away = made_with(THEIRS, 0, &c.server, |writer, _, book| {
        let rest = [&[0, 20][..], &[9; 20]].concat();
        let Ok(made) = app_core::notebook_pay::end(writer, book, &[], &rest, two_sats()) else { panic!() };
        made.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(away.clone(), Some(105));
    let folder = c.app.st.data_dir.join("nbk-local");
    allow(&folder, false);
    c.does(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    c.until("it is known", |c| c.app.st.keys.nbk.write.people[0].to_compare);
    let forgets = |c: &mut Case| {
        c.leaves();
        c.comes_back();
        c.unlocks_again();
        c.does(NbkAction::Open(0));
        c.does(NbkAction::Refresh);
        c.app.st.keys.nbk.cards.people_for_tests().all[0].clone()
    };
    allow(&folder, true);
    c.server.lacks(&away);
    their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 105);
    let ana = forgets(&mut c);
    assert_eq!((ana.chain, ana.cards.len(), ana.stopped), (NbkContactChain::Ended, 1, false));
    // After the owner took her card once more by hand it comes.
    c.app.tap(NbkAction::AddContactCard(Some(0)));
    c.pastes(&link);
    c.adds(NbkAddAs::WordsMatch);
    let ana = forgets(&mut c);
    assert_eq!((ana.chain, ana.cards.len()), (NbkContactChain::Checked, 2));
}

/// The review is on the page. What the workers find out about the contact comes before the tap, and the
/// page has not heard it: nothing goes out.
#[test]
fn a_note_is_not_sent_when_its_card_is_not_the_one_in_use_any_more() {
    use app_core::notebook_cards::Over;
    let changes: [(&str, fn(&mut app_core::notebook_store::Contacts)); 5] = [
        ("over", |people| people.change(|all| { all[0].set_over(Over::Broken); Ok(()) }).unwrap()),
        ("not there", |people| people.change(|all| { all[0].set_not_recorded(); Ok(()) }).unwrap()),
        ("removed", |people| people.remove(0)),
        ("another card", |people| people.change(|all| {
            let next = all[0].cards[0].card.clone();
            let next = PlacedCard { origin: [7; 36], ..next };
            all[0].cards.push(app_core::notebook_state::HeldCard { card: next, by_hand: false });
            Ok(())
        }).unwrap()),
        ("only the name", |people| people.rename(0, "Ann").unwrap()),
    ];
    for (what, change) in changes {
        let mut c = knows_ana();
        c.app.tap(NbkAction::WriteTo(0));
        c.app.tap(NbkAction::NoteText("only for Ana".into()));
        c.until("ready", |c| c.app.st.view.nbk_write.can_review && c.still());
        c.app.tap(NbkAction::ReviewNote);
        c.until("the review", |c| c.screen() == Route::NbkReview && c.still());
        let review = c.app.st.view.nbk_review.clone();
        assert!(matches!(review.what, NbkWhat::ToContacts { .. }), "{:?}", review.what);
        c.open().people_say(|people| { change(people); Ok(()) });
        c.app.tap(NbkAction::Send(review.id.clone()));
        c.until("an answer", |c| c.app.st.view.nbk_sent.state != NbkSending::Sending && c.still());
        c.quiet();
        if what == "only the name" {
            assert_eq!(c.server.sent().len(), 1, "{what}");
            continue;
        }
        assert!(c.server.sent().is_empty(), "{what}");
        c.until("the address is free", |c| c.open().pending_change(0) == 0);
    }
}

/// While a job has another notebook in hand, nobody can say that a card has nothing of it.
#[test]
fn no_card_is_judged_while_another_notebook_is_out() {
    let mut c = knows_ana();
    let card = c.app.st.keys.nbk.cards.people_for_tests().all[0].card.clone();
    c.app.tap(NbkAction::Create("Second".into()));
    c.until("a second one", |c| c.app.st.keys.nbk.rows.len() == 2 && c.still());
    assert_eq!(c.open().is_of_another_than_0(&card, 1), (false, true));
    assert_eq!(c.open().is_of_another_than_0(&card, 0), (false, false), "its own does not count");
}

/// What the last look of a refresh found is handed over like that of every other one.
#[test]
fn every_look_of_a_refresh_is_handed_over() {
    use super::super::super::nbk_work::in_rounds;
    for (more, looks) in [(0, 1), (3, 4), (99, 8)] {
        let mut heard = Vec::new();
        let last = in_rounds(&mut 0, |n| Ok(*n), |found: &usize, n: &mut usize| {
            heard.push(*found);
            *n += 1;
            Ok(*n <= more)
        });
        assert!(matches!(last, Ok(last) if last + 1 == looks), "{more}");
        assert_eq!(heard, (0..looks).collect::<Vec<_>>());
    }
}

/// The next card was refused: the page says it, and whose card is in the way.
#[test]
fn a_contact_that_stopped_says_why() {
    let mut c = knows_ana();
    let open = c.open();
    let mut people = c.app.st.keys.nbk.cards.people_for_tests();
    let mut ben = people.all[0].clone();
    (ben.number, ben.name) = (1, "Ben".into());
    (people.all[0].stopped, people.all[0].refused) = (true, Some(NbkNotTaken::NamedBy { contact: 1 }));
    people.all.push(ben);
    c.app.st.people_said(people);
    c.app.st.keys.nbk.stale = true;
    c.step();
    drop(open);
    assert_eq!(c.people(), [("Ana", false, true), ("Ben", false, false)]);
    assert!(c.p().stopped && c.p().other.as_ref().is_some_and(|other| other.name == "Ben"));
    assert!(c.p().stopped_notice.text.contains("Ben") && !c.p().new_card_button.is_empty());
}

#[test]
fn a_card_comes_out_of_a_file_and_no_other_file_does() {
    let (mut c, link) = with_ana();
    c.app.tap(NbkAction::CardFile); // not on its page
    assert!(!c.host.calls().iter().any(|call| matches!(call, crate::HostCall::PickFile)));
    c.app.tap(NbkAction::AddContactCard(None));
    c.app.tap(NbkAction::CardFile); // the owner chose none
    assert_eq!(c.a().looked, NbkLooked::NotAsked);
    for wrong in ["no card".to_string(), "x".repeat(5_000), link] {
        c.host.next_pick(&wrong);
        c.app.tap(NbkAction::CardFile);
        c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
        assert_eq!(c.a().looked, NbkLooked::NotAccepted { why: NbkNotAccepted::Unreadable });
    }
    c.host.fail_next_pick("no");
    c.app.tap(NbkAction::CardFile);
    assert!(matches!(c.a().looked, NbkLooked::NotAccepted { .. }) && c.people().is_empty());
}

/// On Android the file picker puts the app into the background, and that locks. What was picked is
/// looked at when the notebooks are open again, for the contact that it was meant for.
#[test]
fn a_card_picked_while_the_app_was_away_is_looked_at_after_the_lock() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Then { Unlocks, LeavesAgain, GoesBack, Erases }
    let away = |c: &Case, returns: bool| {
        let (cell, poster) = (c.app.st.keys.material.clone(), c.app.st.poster.clone());
        c.host.during_next_pick(move || {
            crate::app::away::leave(&cell, &poster, &Arc::new(AtomicBool::new(true)), LONG, |_, _| Ok(true));
            if returns {
                cell.come_back();
            }
        });
    };
    for then in [Then::Unlocks, Then::LeavesAgain, Then::GoesBack, Then::Erases] {
        for returns in [false, true] {
            let mut c = knows_ana();
            let next = their_card(&c.server, THEIRS, "Ana", RecordAs::Hash, 105);
            let file = {
                // Only its owner has the card behind a hash.
                let material = parse_key_material(THEIRS, Network::Regtest).unwrap();
                let keys = app_core::notebook_keys::NotebookKeys::from_key(&material, Network::Regtest, 0).unwrap();
                let own = app_core::notebook_keys::CardsToMake::of(&material, keys.notebook()).unwrap().make().unwrap();
                let card = own.card(1, "Ana", true).unwrap().card().clone();
                PlacedCard { card, origin: parsed(&next).inputs()[0].spends, carrier: parsed(&next).txid() }.to_file()
            };
            c.app.tap(NbkAction::AddContactCard(Some(0)));
            c.host.next_pick_bytes(&file);
            away(&c, returns);
            c.app.tap(NbkAction::CardFile);
            c.step();
            assert_eq!(c.list().status, LOCKED, "{then:?}");
            assert!(c.a().card.is_empty() && c.a().whose.is_none() && c.app.st.keys.nbk.write.people.is_empty());
            assert!(c.app.st.keys.nbk.cards.has_picked());
            match then {
                Then::Unlocks => {}
                Then::LeavesAgain => c.leaves(), // still the same lock
                Then::GoesBack => {
                    c.goes_back();
                    c.no_card_left();
                }
                Then::Erases => {
                    c.comes_back();
                    c.erases();
                    c.no_card_left();
                    continue;
                }
            }
            c.comes_back();
            c.unlocks();
            c.until("all is done", Case::still);
            assert!(!c.app.st.keys.nbk.cards.has_picked());
            if then == Then::GoesBack {
                c.app.tap(NbkAction::AddContactCard(Some(0)));
                assert_eq!(c.a().looked, NbkLooked::NotAsked);
                continue;
            }
            let person = NbkPerson { contact: 0, name: "Ana".into() };
            assert_eq!(c.a().looked, NbkLooked::Takes { person: person.clone(), compared: NbkCompared::NotCompared }, "{then:?}");
            assert_eq!(c.a().whose, Some(person));
            // It outlived one lock.
            c.leaves();
            c.no_card_left();
        }
    }
    // No card, and no file: the page is there again for the same contact.
    for (picks, looked) in [(Some("no card"), NbkLooked::NotAccepted { why: NbkNotAccepted::Unreadable }), (None, NbkLooked::NotAsked)] {
        let mut c = knows_ana();
        c.app.tap(NbkAction::AddContactCard(Some(0)));
        if let Some(text) = picks {
            c.host.next_pick(text);
        }
        away(&c, true);
        c.app.tap(NbkAction::CardFile);
        c.step();
        assert_eq!(c.list().status, LOCKED);
        c.unlocks();
        c.until("all is done", Case::still);
        assert_eq!((c.a().looked.clone(), c.a().whose.as_ref().map(|person| person.contact)), (looked, Some(0)));
    }
}

/// The next card of a contact has an address of another own notebook. It is not taken over, and the
/// card of before stays in use.
#[test]
fn a_next_card_with_something_of_another_own_notebook_stops() {
    use app_core::notes_core::note_format::own_cards::OwnCards;
    let mut c = found();
    c.server.has(payment(1), Some(100));
    c.does(NbkAction::RefreshList);
    assert_eq!(c.rows().len(), 2);
    sats_for(&c.server, THEIRS, 0);
    // Her program makes a second card with our mailbox. The first one names it.
    let material = parse_key_material(THEIRS, Network::Regtest).unwrap();
    let keys = app_core::notebook_keys::NotebookKeys::from_key(&material, Network::Regtest, 0).unwrap();
    let hers = {
        let mut mailboxes: Vec<[u8; 20]> =
            (0..=255).map(|n| keys.notebook().mailbox(n).unwrap().spk[2..].try_into().unwrap()).collect();
        mailboxes[1] = notebook(1).address(0, 1).unwrap().spk[2..].try_into().unwrap();
        OwnCards::from_keys(keys.cards(), &mailboxes.try_into().unwrap()).unwrap()
    };
    let with_card = |tx: &bitcoin::Transaction, number: u8| {
        let record = [&[0xff, 1, 3][..], hers.card(number, "Ana", true).unwrap().card().as_bytes()].concat();
        let mut tx = tx.clone();
        let data = tx.output.iter_mut().filter(|output| output.script_pubkey.is_op_return());
        for (output, part) in data.zip(record.chunks(80)) {
            let push = bitcoin::script::PushBytesBuf::try_from(part.to_vec()).unwrap();
            output.script_pubkey = bitcoin::ScriptBuf::new_op_return(push);
        }
        tx
    };
    let signed = |mut tx: bitcoin::Transaction, spent: &bitcoin::TxOut| {
        use bitcoin::sighash::{EcdsaSighashType, SighashCache};
        let of = |chain, index| keys.notebook().address(chain, index).unwrap().spk == spent.script_pubkey.as_bytes();
        let (chain, index) = (0..2).flat_map(|chain| (0..20).map(move |index| (chain, index))).find(|(c, i)| of(*c, *i)).unwrap();
        let key = keys.notebook().private_key(&material, chain, index).unwrap();
        let hash = SighashCache::new(&tx)
            .p2wpkh_signature_hash(0, &spent.script_pubkey, spent.value, EcdsaSighashType::All).unwrap();
        let (secp, secret) = (bitcoin::secp256k1::Secp256k1::new(), bitcoin::secp256k1::SecretKey::from_slice(&*key.seckey).unwrap());
        let signature = secp.sign_ecdsa(&bitcoin::secp256k1::Message::from_digest(hash.to_byte_array()), &secret);
        tx.input[0].witness =
            bitcoin::Witness::p2wpkh(&bitcoin::ecdsa::Signature::sighash_all(signature), &secret.public_key(&secp));
        tx
    };
    let real = their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 101);
    c.server.lacks(&real);
    let coin = {
        let chain = c.server.chain.lock().unwrap();
        let from = real.input[0].previous_output;
        chain.iter().find(|(tx, _)| tx.compute_txid() == from.txid).unwrap().0.output[from.vout as usize].clone()
    };
    assert_eq!(real.input.len(), 1);
    let first = signed(with_card(&real, 0), &coin);
    c.server.has(first.clone(), Some(101));
    c.gives(&link_to(&first));
    c.adds(NbkAddAs::WordsMatch);
    let mut second = with_card(&real, 1);
    let at = second.output.iter().position(|output| !output.script_pubkey.is_op_return()).unwrap();
    second.input[0].previous_output = bitcoin::OutPoint { txid: first.compute_txid(), vout: at as u32 };
    let second = signed(second, &first.output[at]);
    c.server.has(second.clone(), Some(105));
    assert_eq!(placed(&second).card.mailbox_script(), notebook(1).address(0, 1).unwrap().spk);
    // After an unlock too, when only notebook 0 is opened.
    c.leaves();
    c.comes_back();
    c.unlocks();
    c.does(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    assert_eq!(c.people(), [("Ana", true, true)]);
    let mailbox = c.app.st.keys.nbk.write.people[0].card.as_ref().unwrap().mailbox_script();
    assert_eq!(mailbox, placed(&first).card.mailbox_script());
    c.app.tap(NbkAction::OpenContact(0));
    assert_eq!(c.p().not_taken, Some(NbkNotTaken::Ours));
    c.app.tap(NbkAction::AddContactCard(Some(0)));
    c.pastes(&link_to(&second));
    assert_eq!(c.a().looked, NbkLooked::NotAccepted { why: NbkNotAccepted::OwnAddress });
}

/// The file could not be read, so everybody is gone. That is said until the next unlock, also beside
/// somebody new.
#[test]
fn lost_contacts_are_said_also_beside_a_new_one() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    c.adds(NbkAddAs::WordsMatch);
    c.leaves();
    std::fs::write(c.path("nbk-cards"), "what is this").unwrap();
    c.comes_back();
    c.unlocks();
    c.app.tap(NbkAction::Contacts);
    let lost = c.app.st.view.nbk_contacts.empty.clone();
    assert!(c.people().is_empty() && lost.text.contains("damaged"), "{}", lost.text);
    c.gives(&link);
    c.adds(NbkAddAs::WordsMatch);
    c.app.tap(NbkAction::Contacts);
    assert_eq!((c.people(), &c.app.st.view.nbk_contacts.empty), (vec![("Ana", true, false)], &lost));
    c.leaves();
    c.comes_back();
    c.unlocks_again();
    assert!(c.people().len() == 1 && c.app.st.view.nbk_contacts.empty.title.is_empty());
}

#[test]
fn a_new_name_that_another_contact_has_is_said_and_not_refused() {
    let mut c = knows_ana();
    sats_for(&c.server, COPIER, 0);
    let ben = their_card(&c.server, COPIER, "Ben", RecordAs::Whole, 106);
    c.gives(&link_to(&ben));
    c.adds(NbkAddAs::WordsMatch);
    assert!(c.p().notice.title.is_empty());
    c.app.tap(NbkAction::ContactName("ben".into()));
    assert!(c.p().notice.title.is_empty(), "it is the same contact");
    c.app.tap(NbkAction::ContactName(" ana ".into()));
    assert!(c.p().notice.text.contains("Ana") && !format!("{:?}", c.p()).contains("Ana"));
    c.app.tap(NbkAction::SaveContactName(1));
    c.until("the name", |c| c.people().iter().any(|(name, ..)| *name == "ana"));
    assert_eq!(c.people().len(), 2);
}

/// Whatever the server says of a card, it is sent once and never called sent without a reason.
#[test]
fn a_server_that_refuses_or_lies_about_a_card_is_not_believed() {
    for how in [Takes::Refuses, Takes::NoAnswer { has_it: false }, Takes::Pretends, Takes::Lies] {
        let mut c = found();
        c.does(NbkAction::OwnCard);
        c.records(NbkCardForm::Whole, "Mia");
        c.reviews_card();
        c.server.takes(how);
        c.sends_step();
        let first = c.server.sent()[0].compute_txid();
        assert!(c.server.sent().iter().all(|tx| tx.compute_txid() == first), "only the reviewed bytes");
        let state = if how == Takes::Refuses { NbkSending::ServerRefused } else { NbkSending::NotSure };
        assert_eq!(c.app.st.view.nbk_sent.state, state);
        c.goes_back();
        c.does(NbkAction::OwnCard);
        assert!(!c.o().can_share && c.o().link.is_empty(), "{:?}", c.o().state);
    }
}

/// Another job has the lane: the look waits and comes after it. And another server in between.
#[test]
fn a_look_waits_for_the_lane_and_ends_with_another_server() {
    let (mut c, link) = with_ana();
    let free = c.takes_the_lane();
    c.app.tap(NbkAction::AddContactCard(None));
    c.app.tap(NbkAction::CardText(link.as_str().into()));
    c.app.tap(NbkAction::CardText(link.as_str().into()));
    assert_eq!(c.a().looked, NbkLooked::Looking);
    free.store(true, Ordering::SeqCst);
    c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
    c.adds(NbkAddAs::WordsMatch);
    let next = their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 105);
    c.app.tap(NbkAction::AddContactCard(None));
    c.server.opens(false);
    c.app.tap(NbkAction::CardText(link_to(&next).as_str().into()));
    let other = c.server.url.replace("127.0.0.1", "localhost");
    c.app.st.node_urls.insert("regtest".into(), other);
    c.app.effects();
    c.server.opens(true);
    c.until("open again", |c| !matches!(c.list().status, NbkStatus::NotReadable { .. }));
    assert_eq!(c.a().looked, NbkLooked::LookAgain);
    c.app.tap(NbkAction::Contacts);
    assert_eq!(c.people(), [("Ana", true, false)]);
}

/// After an unlock no page of the own card stands there without what it is about; and back from
/// a record that began in the notebook leads to an own card that was asked for.
#[test]
fn no_page_of_the_own_card_is_left_empty() {
    for page in [NbkAction::OwnCard, NbkAction::CardSettings] {
        let mut c = found();
        c.does(page);
        c.leaves();
        c.comes_back();
        c.unlocks();
        c.quiet();
        assert_eq!(c.screen(), Route::NbkNotebook);
    }
    let mut c = found();
    c.app.tap(NbkAction::RecordCard(NbkWhichCard::Next, NbkCardForm::Hash));
    c.goes_back();
    c.until("all is done", Case::still);
    assert_eq!((c.screen(), c.o().refused.clone()), (Route::NbkOwnCard, Some(NbkNoCard::NoCardYet)));
}

/// A name stands at a note only as long as that is a contact, and it is the owner's name for them.
/// What is not proven says so.
#[test]
fn a_note_has_the_name_of_a_contact_and_no_proof_by_it() {
    use app_core::notebook_send::{write, NewNote};
    let (mut c, link) = with_ana();
    let note = made_with(THEIRS, 0, &c.server, |writer, _, book| {
        let to = [app_core::notebook_confirm::Paid { script: notebook(0).address(0, 1).unwrap().spk, sats: 1_000 }];
        let prepared = write(writer, book, &NewNote::Public { text: "Hello from the lake", to: &to }, two_sats());
        let Ok(prepared) = prepared else { panic!() };
        prepared.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(note, Some(103));
    c.does(NbkAction::Refresh);
    let from = |c: &Case| c.page().notes[0].clone();
    assert!(from(&c).from == NbkFrom::Unknown && !from(&c).from_line.contains("Ana"), "{:?}", from(&c));
    c.gives(&link);
    c.adds(NbkAddAs::WithoutComparing);
    assert!(from(&c).from_line.contains("Ana"), "{}", from(&c).from_line);
    assert_eq!(from(&c).proven, from(&c).from.is_proven(from(&c).not_sure));
    c.app.tap(NbkAction::ContactName("Lake friend".into()));
    c.app.tap(NbkAction::SaveContactName(0));
    c.until("the name", |c| c.page().notes[0].from_line.contains("Lake friend"));
    c.app.tap(NbkAction::RemoveContact(0));
    c.app.tap(NbkAction::AnswerContact(0, NbkContactAsk::Remove, NbkContactAnswer::Remove));
    c.until("nobody", |c| c.people().is_empty());
    assert!(from(&c).from == NbkFrom::Unknown && !from(&c).proven && !from(&c).from_line.contains("friend"));
    // In whatever way a note names somebody who is no contact any more.
    let person = NbkPerson { contact: 0, name: "Lake friend".into() };
    for named in [
        NbkFrom::Contact { person: person.clone(), proof: NbkProof::SenderProof },
        NbkFrom::NotebookOf { person: person.clone() },
        NbkFrom::SaysItIsFrom { person: person.clone() },
        NbkFrom::NotOpen { notebook_of: Some(person) },
    ] {
        let mut note = NbkNote::sent_by(named, Some(NbkNotSure::ChainEnded), NbkByYou::Nothing);
        c.app.st.keys.nbk.cards.name_sender(&mut note, None);
        assert_eq!(note, NbkNote::sent_by(note.from.clone(), note.not_sure, NbkByYou::Nothing), "all that is said of a sender goes together");
        assert!(matches!(note.from, NbkFrom::Unknown | NbkFrom::NotOpen { notebook_of: None }) && !note.proven);
        assert!(!note.from_line.contains("friend") && !note.from_detail.contains("friend"));
    }
}

/// "Your node" where it is the owner's own that was asked, and never in a name.
#[test]
fn the_pages_of_cards_and_contacts_name_the_owners_node() {
    use crate::app::nbk_work::{CardLook, OwnCardPage};
    let link = with_ana().1; // one wallet at a time
    let mut people = knows_ana().app.st.keys.nbk.cards.people_for_tests();
    (people.all[0].name, people.all[0].chain) = ("the server".into(), NbkContactChain::NotRecorded);
    for own in [true, false] {
        let (mut c, _node) = if own { let (c, node) = loading_node(); (c, Some(node)) } else { (found(), None) };
        let (is, is_not) = if own { ("our node", "he server") } else { ("he server", "our node") };
        let named = |text: &str| assert!(text.contains(is) && !text.contains(is_not), "own: {own}: {text}");
        let free = c.takes_the_lane();
        c.app.st.keys.nbk.rows.insert(0, Row { facts: Facts::default(), looking: None, goes_on: false });
        let id = c.app.st.keys.nbk.open.as_ref().unwrap().0.id;
        let says = |c: &mut Case, news| {
            c.app.st.notebooks_said(id, news);
            c.app.effects();
        };
        let turn = |c: &mut Case| c.app.st.keys.nbk.write.next_turn() - 1;
        says(&mut c, News::People(people.clone()));

        c.app.tap(NbkAction::Open(0));
        c.app.tap(NbkAction::OwnCard);
        let mut page = OwnCardPage::refused(0, NbkNoCard::CardsNotKnown { why: NbkWhy::ServerProofWrong });
        page.view.chain = Some(NbkOwnChain {
            stands: NbkStands::Broken, by: "1".into(), waits: false, text: crate::copy::notebooks_cards::own_chain(NbkStands::Broken, false),
        });
        says(&mut c, News::OwnCard(0, Box::new(page)));
        named(&c.o().notice.title);
        named(&c.o().chain.as_ref().unwrap().text);

        c.app.tap(NbkAction::RecordCard(NbkWhichCard::Next, NbkCardForm::Hash));
        c.app.tap(NbkAction::ReviewCard);
        let of = turn(&mut c);
        says(&mut c, News::CardReviewed(of, Err(NbkNoCard::Refused { why: NbkRefused::AmountsTooHigh })));
        assert!(c.rec().refused_notice.text.ends_with("or use another server."));
        named(c.rec().refused_notice.text.strip_suffix("or use another server.").unwrap());
        c.app.tap(NbkAction::ReviewCard);
        let of = turn(&mut c);
        let see = NbkContactsSee::Asked { why: NbkWhyAsked::ChainEnded };
        let page = NbkStepReviewView {
            review: NbkReviewView { id: "1".into(), ..Default::default() },
            contacts_see_text: crate::copy::notebooks_cards::contacts_see(see),
            ..Default::default()
        };
        says(&mut c, News::CardReviewed(of, Ok(Box::new(page))));
        named(&c.step_page().contacts_see_text);

        c.app.tap(NbkAction::OpenContact(0));
        named(&c.p().chain_text);
        assert!(c.p().compared_text.contains("the server"), "{}", c.p().compared_text);

        c.app.tap(NbkAction::AddContactCard(Some(0)));
        c.app.tap(NbkAction::CardText(link.as_str().into()));
        assert_eq!(c.a().text, "Checking that this card is on Bitcoin.", "no server is named, so none is named wrong");
        let of = turn(&mut c);
        let start = if own { "Your node shows" } else { "The server shows" };
        for (why, said) in [
            (NbkWhyAsked::ChainEnded, format!("{start} that the server closed the notebook.")),
            (NbkWhyAsked::ChainBroken, "Another app seems to have used the notebook of the server.".into()),
        ] {
            let asks = CardLook::Asks { card: [1; 32], name: "Ana".into(), proof: true, why, same_keys: false, words: NbkCheckWords::default() };
            says(&mut c, News::CardLooked(of, Box::new(asks)));
            assert_eq!(c.a().why_text, format!("{said} Compare the words before you use it."));
        }
        says(&mut c, News::CardLooked(of, Box::new(CardLook::Waits { name: "the server".into() })));
        assert!(c.a().notice.text.starts_with("The name written on the card is “the server”."), "{}", c.a().notice.text);
        let not = CardLook::NotAccepted(NbkNotAccepted::Unfinished { why: NbkUnfinished::NotFound });
        says(&mut c, News::CardLooked(of, Box::new(not)));
        named(&c.a().notice.text);
        free.store(true, Ordering::SeqCst);
    }
}

/// Duty 27: what was sealed for the card of before is not sent.
#[test]
fn another_card_or_no_contact_any_more_ends_the_review_of_a_note() {
    let mut c = knows_ana();
    c.app.tap(NbkAction::WriteTo(0));
    c.until("ready to write", Case::still);
    assert_eq!((c.screen(), c.app.st.view.nbk_write.recipients.len()), (Route::NbkWrite, 1));
    c.app.tap(NbkAction::NoteText("Only for you".into()));
    c.until("ready", |c| c.app.st.view.nbk_write.can_review && c.still());
    c.app.tap(NbkAction::ReviewNote);
    c.until("the review", |c| !c.app.st.view.nbk_review.id.is_empty() && c.still());
    let id = c.app.st.view.nbk_review.id.clone();
    their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 105);
    c.app.st.look_at_notebooks(Job::One { number: 0, whole: false }); // a look that ran meanwhile
    c.until("all is done", Case::still);
    assert_eq!(c.app.st.view.nbk_review.refused, Some(NbkRefused::LookAgain));
    c.app.tap(NbkAction::Send(id));
    c.quiet();
    c.until("the address is free", |c| c.open().pending_change(0) == 0);
    assert!(c.server.sent().is_empty());
}

// --- lock and erase ---

#[test]
fn a_lock_or_an_erase_in_any_phase_leaves_nothing_of_a_card() {
    let phases: [(&str, fn(&mut Case, &str)); 6] = [
        ("looking", |c, link| {
            c.app.tap(NbkAction::AddContactCard(None));
            let before = c.server.asked.lock().unwrap().len();
            c.server.opens(false);
            c.app.tap(NbkAction::CardText(link.into()));
            c.until("a question", |c| c.server.asked.lock().unwrap().len() > before);
        }),
        ("asked", |c, link| c.gives(link)),
        ("contact", |c, link| { c.gives(link); c.adds(NbkAddAs::WordsMatch); }),
        ("own card", |c, _| { c.has_card(NbkCardForm::Whole); c.does(NbkAction::OwnCard); assert!(c.o().can_share); }),
        ("signing", |c, _| {
            c.does(NbkAction::OwnCard);
            c.records(NbkCardForm::Hash, "Mia");
            c.waits_with_the_keys(NbkAction::ReviewCard);
        }),
        ("review", |c, _| { c.does(NbkAction::OwnCard); c.records(NbkCardForm::Hash, "Mia"); c.reviews_card(); }),
    ];
    for (phase, goes_there) in phases {
        for erase in [false, true] {
            let (mut c, link) = with_ana();
            goes_there(&mut c, &link);
            let (id, card) = (c.step_page().review.id.clone(), c.a().card.clone());
            let (open, sent, known) = (Arc::downgrade(&c.open()), c.server.sent().len(), c.people().len());
            if erase { c.erases() } else { c.leaves() }
            c.no_card_left();
            c.server.opens(true);
            c.server.holds(None);
            c.until("no worker has the keys", |_| open.upgrade().is_none());
            c.no_card_left();
            if erase {
                assert_eq!(c.files().len(), 0, "{phase}: {:?}", c.files().keys());
                continue;
            }
            c.comes_back();
            c.app.tap(NbkAction::AddCard(card, NbkAddAs::WordsMatch));
            c.app.tap(NbkAction::SendStep(id));
            if c.app.asked() > 0 { c.app.answer(key(PHRASE)) } else { c.unlocks() }
            c.until("open again", |c| !matches!(c.list().status, NbkStatus::NotReadable { .. }));
            c.quiet();
            assert_eq!((c.server.sent().len(), c.people().len()), (sent, known), "{phase}");
            assert_eq!(c.open().pending_change(0), 0, "{phase}");
        }
    }
}

/// The lock comes between the tap and the write of the contacts.
#[test]
fn a_lock_right_after_a_tap_writes_nothing_later() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    let open = c.open();
    open.close();
    open.accept_card(1, &[0; 32], "Ana", true);
    open.people_say(|people| { people.set_mine([5; 32]); Ok(()) });
    c.quiet();
    assert!(!c.files().contains_key(CONTACTS) && c.people().is_empty());
}

/// Nothing of a card, a contact or a link is in the text of the state.
#[test]
fn no_link_word_or_name_is_in_the_debug_of_the_state() {
    let (mut c, link) = with_ana();
    c.gives(&link);
    let words = c.a().words.words.join(" ");
    let view = format!("{:?}", c.app.st.view);
    assert!(!view.contains(&link));
    assert!(!view.contains(&words) && c.a().words.words.iter().all(|word| !view.contains(&format!("\"{word}\""))));
    c.adds(NbkAddAs::WordsMatch);
    let view = format!("{:?}", c.app.st.view.nbk_contact);
    assert!(!view.contains("Ana") && !view.contains(&link));
}
