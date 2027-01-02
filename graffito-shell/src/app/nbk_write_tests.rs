//! Writing in a new notebook, from the empty page to what the server took: driven by the actions
//! of the client, against the server of `nbk_tests.rs`. It counts what was given to that server.

use app_core::notes_core::note_format::card::Card;

use super::super::write::Person;
use super::acts::allow;
use super::super::super::nbk_work::AfterSave;
use super::*;

const TEXT: &str = "Ask about the blue door";
/// Long enough not to be called weak, and of this test alone.
const GOOD: &str = "vN7#qLw2!tRz9@xKb4$mGd6%yHs8^cJf3&pW5*uEn1+";
const OTHER_PHRASE: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
const POSTED: &str = "/tx";

/// An address of nobody here.
fn stranger(n: u8) -> String {
    let script = bitcoin::ScriptBuf::from_bytes([&[0, 20][..], &[n; 20]].concat());
    bitcoin::Address::from_script(&script, bitcoin::Network::Regtest).unwrap().to_string()
}

/// A contact card that somebody else made.
fn card(number: usize) -> Card {
    use app_core::notebook_keys::{CardsToMake, NotebookKeys};
    static CARDS: std::sync::OnceLock<Vec<Card>> = std::sync::OnceLock::new();
    CARDS.get_or_init(|| {
        let material = parse_key_material(OTHER_PHRASE, Network::Regtest).unwrap();
        let keys = NotebookKeys::from_key(&material, Network::Regtest, 0).unwrap();
        let own = CardsToMake::of(&material, keys.notebook()).unwrap().make().unwrap();
        [0, 1].map(|n| own.card(n, "Ana", true).unwrap().card().clone()).to_vec()
    })[number].clone()
}

fn ana(number: usize) -> Person {
    Person { number: 1, name: "Ana".into(), card: Some(card(number)), hash: [number as u8; 32], to_compare: false, to_ask: false }
}

fn txid(tx: &bitcoin::Transaction) -> String {
    tx.compute_txid().to_string()
}

fn inputs(tx: &bitcoin::Transaction) -> Vec<bitcoin::OutPoint> {
    tx.input.iter().map(|input| input.previous_output).collect()
}

/// The page of writing is open and has asked the server all that it asks.
fn writing() -> Case {
    let mut c = found();
    c.does(NbkAction::WriteNote);
    c
}

impl Case {
    fn w(&self) -> &NbkWriteView {
        &self.app.st.view.nbk_write
    }

    fn r(&self) -> &NbkReviewView {
        &self.app.st.view.nbk_review
    }

    fn s(&self) -> &NbkSentView {
        &self.app.st.view.nbk_sent
    }

    fn at(&self) -> Route {
        self.app.st.view.ui.screen
    }

    fn types(&mut self, text: &str) {
        self.app.tap(NbkAction::NoteText(text.into()));
    }

    fn prices(&mut self) -> u64 {
        self.until("a price", |c| c.w().costs.fee.is_some() && !c.app.st.keys.nbk.write.is_pricing());
        self.w().costs.fee.unwrap()
    }

    /// Taps "review", and waits for the page.
    fn reviews(&mut self) {
        self.app.tap(NbkAction::ReviewNote);
        self.until("the review", |c| c.at() == Route::NbkReview && !c.r().id.is_empty());
        self.until("all is done", Case::still);
    }

    /// Sends what is on the page. The answer is heard, and the notebook was looked at again.
    fn sends(&mut self) -> String {
        let id = self.r().id.clone();
        self.app.tap(NbkAction::Send(id.clone()));
        self.until("an answer", |c| c.s().state != NbkSending::Sending);
        self.until("a look", |c| c.page().waiting.iter().any(|w| w.id == id));
        self.quiet();
        self.until("all is done", Case::still);
        id
    }

    fn says(&mut self, ask: NbkAsk, answer: NbkAnswer) {
        let id = if self.at() == Route::NbkReview { self.r().id.clone() } else { String::new() };
        self.app.tap(NbkAction::Answer(id, ask, answer));
    }

    fn back(&mut self) {
        self.app.tap(UiAction::NavBack);
    }

    /// Nothing was given to the server, and nothing of what was typed or signed is on a page.
    fn nothing_left(&self) {
        assert!(self.server.sent().is_empty());
        let v = &self.app.st.view;
        assert!(v.nbk_write.text.is_empty() && v.nbk_write.password.is_empty() && v.nbk_write.password_again.is_empty());
        assert!(v.nbk_write.recipients.is_empty() && v.nbk_write.fields == NbkFields::Clear);
        assert_eq!(*v.nbk_review, NbkReviewView::default());
        assert!(v.nbk_sent.paid.is_empty() && v.nbk_sent.what_line.is_empty() && v.nbk_sent.state != NbkSending::Sending);
        assert_eq!(*v.nbk_faster, NbkFasterView::default());
        assert!(!format!("{v:?}").contains(TEXT));
    }

    /// Change addresses that are taken for something that was not sent.
    fn taken(&self) -> usize {
        self.open().pending_change(0)
    }
}

// --- writing ---

#[test]
fn a_note_starts_private_and_its_cost_is_known_without_a_server() {
    let mut c = writing();
    let w = c.w().clone();
    assert_eq!((w.readers, w.password_state, w.bring_card), (NbkReaders::Myself, NbkPasswordState::Off, NbkBringCard::NotOffered));
    assert!(w.shows_private_text && w.fields == NbkFields::Typing && w.review_button == "Review private note");
    assert_eq!((w.refused, w.costs.fee), (Some(NbkRefused::TextEmpty), None));
    let asked = c.server.asked.lock().unwrap().len();
    c.types(TEXT);
    let short = c.prices();
    c.types(&TEXT.repeat(8));
    c.until("a higher price", |c| c.w().costs.fee > Some(short));
    c.types(TEXT);
    c.until("the first price", |c| c.w().costs.fee == Some(short));
    assert!(c.w().can_review && c.w().cost_line.starts_with("Costs about "));
    assert_eq!(c.server.asked.lock().unwrap().len(), asked, "somebody types, and no server hears of it");

    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
    c.until("the higher fee", |c| c.w().costs.fee.is_some_and(|fee| fee > 2 * short));
    c.app.tap(NbkAction::FeeRate(2_000));
    c.until("the same rate", |c| c.w().costs.fee == Some(short));
    c.app.tap(NbkAction::FeeRate(900));
    assert_eq!(c.w().refused, Some(NbkRefused::FeeTooLow { least: 1_000 }));
    c.app.tap(NbkAction::FeeRate(600_000));
    assert!(c.w().warnings.iter().any(|w| w.why == NbkWarn::HighFee));
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Normal));
    c.reviews();
    assert_eq!(c.r().costs.fee, Some(short), "the estimate is what it then costs");
}

/// Without a card a private note is not possible, and it never becomes public by itself.
#[test]
fn a_private_note_stays_private_until_the_owner_says_otherwise() {
    use NbkAsk::NoLongerPrivate;
    // Nothing on the page yet: it says "public" before anything is typed.
    let mut c = writing();
    c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
    assert_eq!((c.w().readers, c.w().question.ask), (NbkReaders::Everyone, NbkAsk::Nothing));
    assert!(!c.w().shows_private_text && c.w().readers_line.contains("Anyone") && c.w().review_button == "Review public note");
    assert_eq!(c.w().recipients[0].sats, 294);
    // What has no card cannot be private again, and a public note has no password.
    c.app.tap(NbkAction::SetReaders(NbkReaders::Contacts));
    c.app.tap(NbkAction::PasswordOn(true));
    assert_eq!((c.w().readers, c.w().password_state), (NbkReaders::Everyone, NbkPasswordState::Off));
    let key = c.w().recipients[0].key.clone();
    c.app.tap(NbkAction::RemoveRecipient(key));
    c.app.tap(NbkAction::SetReaders(NbkReaders::Myself));
    assert_eq!(c.w().readers, NbkReaders::Myself);

    // With a text on it the page asks.
    c.types(TEXT);
    for answer in [NbkAnswer::NotNow, NbkAnswer::KeepPrivate, NbkAnswer::MakePublic] {
        c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
        assert_eq!((c.w().readers, c.w().question.ask, c.w().can_review), (NbkReaders::Contacts, NoLongerPrivate, false), "{answer:?}");
        assert_eq!(c.w().refused, Some(NbkRefused::NoContactCard { recipient: 0 }));
        c.does(NbkAction::ReviewNote);
        assert_eq!(c.at(), Route::NbkWrite);
        c.says(NbkAsk::PayAgain, NbkAnswer::MakePublic); // an answer to another question
        assert_eq!(c.w().question.ask, NoLongerPrivate);
        c.says(NoLongerPrivate, answer);
        match answer {
            NbkAnswer::NotNow => {
                assert_eq!((c.w().readers, c.w().can_review), (NbkReaders::Contacts, false));
                c.does(NbkAction::ReviewNote);
                assert_eq!(c.at(), Route::NbkWrite);
                let key = c.w().recipients[0].key.clone();
                c.app.tap(NbkAction::RemoveRecipient(key));
            }
            NbkAnswer::KeepPrivate => assert!(c.w().readers == NbkReaders::Myself && c.w().recipients.is_empty()),
            _ => assert_eq!(c.w().readers, NbkReaders::Everyone),
        }
        assert_eq!(c.w().text.as_str(), TEXT);
    }
}

#[test]
fn a_recipient_that_cannot_be_paid_is_refused_without_its_text() {
    let mut c = writing();
    c.types(TEXT);
    for wrong in ["", "PRIVATE KEY", "bc1qw508d6qejxtdg4y5r3zarvary0c5xw7kv8f3t4"] {
        c.app.tap(NbkAction::AddAddress(wrong.into()));
        assert_eq!(c.w().address_refused.text, "This address cannot be paid. Check it.", "{wrong}");
        // The note without it is as good as before.
        assert_eq!(c.w().refused, None, "{wrong}");
        assert!(c.w().recipients.is_empty());
        assert!(nbk_strings::Strings::of(&c.app.st.view).all_but_ids().all(|said| !said.contains("PRIVATE KEY")));
    }
    assert_eq!(c.w().address_refused.count, 3);
    c.app.tap(NbkAction::SetReaders(NbkReaders::Everyone));
    c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
    c.app.tap(NbkAction::AddAddress(stranger(7).to_uppercase().as_str().into()));
    let twice = NbkAddressRefused { count: 4, text: "This address is in the list already.".into() };
    assert_eq!((c.w().recipients.len(), c.w().address_refused.clone()), (1, twice));
    // It is of that address, whatever else changes, until one is taken.
    c.types("Another text");
    assert_eq!(c.w().address_refused.text, "This address is in the list already.");
    c.app.tap(NbkAction::AddAddress(stranger(8).as_str().into()));
    assert_eq!(c.w().address_refused, NbkAddressRefused { count: 4, text: String::new() });
    c.app.tap(NbkAction::RemoveRecipient(c.w().recipients[1].key.clone()));
    let key = c.w().recipients[0].key.clone();
    c.app.tap(NbkAction::RecipientSats(key.clone(), 293));
    assert_eq!(c.w().refused, Some(NbkRefused::TooLittle { recipient: 0, least: 294 }));
    c.app.tap(NbkAction::RecipientSats(key.clone(), 1_000_000));
    c.until("too much", |c| c.w().refused == Some(NbkRefused::NotEnoughBitcoin));
    c.app.tap(NbkAction::RecipientSats(key, 1_000));
    let fee = c.prices();
    assert_eq!((c.w().costs.total, c.w().costs.stays), (Some(fee + 1_000), Some(24_300 - fee - 1_000)));
}

/// Whatever else holds the note up, the address is answered.
#[test]
fn a_wrong_address_is_answered_while_the_notebook_waits() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.server.takes(Takes::NoAnswer { has_it: false });
    c.sends();
    c.back();
    c.does(NbkAction::WriteNote);
    c.app.tap(NbkAction::AddAddress("nowhere".into()));
    assert_eq!(c.w().refused, Some(NbkRefused::NotebookWaits { why: NbkWhy::EarlierNotSure }));
    assert_eq!(c.w().refused_notice.button, "Check again");
    assert_eq!(c.w().address_refused, NbkAddressRefused { count: 1, text: "This address cannot be paid. Check it.".into() });
}

#[test]
fn a_password_is_typed_twice_and_again_after_every_lock() {
    let mut c = writing();
    c.types(TEXT);
    c.app.tap(NbkAction::NotePassword(GOOD.into())); // it is off
    assert!(c.w().password.is_empty());
    c.app.tap(NbkAction::PasswordOn(true));
    assert_eq!((c.w().password_state, c.w().refused.clone()), (NbkPasswordState::Empty, Some(NbkRefused::PasswordEmpty)));
    c.app.tap(NbkAction::NotePassword("ana1".into()));
    assert_eq!((c.w().password_state, c.w().refused.clone()), (NbkPasswordState::Weak, Some(NbkRefused::PasswordsDiffer)));
    c.app.tap(NbkAction::NotePassword(GOOD.into()));
    assert_eq!(c.w().password_state, NbkPasswordState::Typed);
    c.app.tap(NbkAction::NotePasswordAgain("another".into()));
    assert_eq!((c.w().password_state, c.w().refused.clone()), (NbkPasswordState::Differs, Some(NbkRefused::PasswordsDiffer)));
    c.does(NbkAction::ReviewNote);
    assert_eq!(c.at(), Route::NbkWrite);
    c.app.tap(NbkAction::NotePasswordAgain(GOOD.into()));
    c.app.tap(NbkAction::PasswordCost(NbkPasswordCost::Standard));
    let fee = c.prices();
    c.reviews();
    assert_eq!(c.r().what, NbkWhat::Myself { password: true });
    assert_eq!((c.r().text.as_str(), c.r().text_from, c.r().costs.fee), (TEXT, NbkTextFrom::OpenedAgain, Some(fee)));

    c.leaves();
    c.nothing_left();
    c.comes_back();
    c.unlocks();
    assert_eq!(c.at(), Route::NbkNotebook, "there is no review any more");
    c.does(NbkAction::WriteNote);
    assert!(c.w().password_state == NbkPasswordState::Off && c.w().password.is_empty() && c.w().text.is_empty());
}

// --- the review ---

#[test]
fn the_review_says_what_the_signed_bytes_say_and_exactly_these_are_sent() {
    let mut c = writing();
    c.types("  Ask about the blue door\r\nand the key ");
    c.reviews();
    let r = c.r().clone();
    assert_eq!((&r.what, r.text_from), (&NbkWhat::Myself { password: false }, NbkTextFrom::OpenedAgain));
    // As it was sealed, and not as it was typed.
    assert!(r.text.as_str().contains("blue door\nand the key") && !r.text.as_str().contains('\r'), "{}", r.text.as_str());
    assert!(r.shows_private_text && r.can_send && r.send_button == "Send private note" && r.first == NbkFirstNote::No);
    let fee = r.costs.fee.unwrap();
    assert_eq!((r.costs.total, r.costs.stays), (Some(fee), Some(24_300 - fee)));
    // The server says that the chain is at 110; what this notebook has seen ends at 100.
    assert_eq!(r.lock_time, NbkLockTime::Height { height: 110 });
    assert_eq!(r.details_line, format!("1 in, {} out, not before block 111", r.outputs.len()));
    assert!(c.server.sent().is_empty(), "nothing leaves before the tap");

    // Another id, and then the right one twice at once.
    c.app.tap(NbkAction::Send("00".repeat(32)));
    assert_eq!(c.at(), Route::NbkReview);
    c.app.tap(NbkAction::Send(r.id.clone()));
    assert_eq!((c.at(), c.s().state), (Route::NbkSent, NbkSending::Sending));
    c.app.tap(NbkAction::Send(r.id.clone()));
    c.until("the server has it", |c| c.s().state == NbkSending::Taken);
    c.until("it is on the page", |c| c.page().waiting.iter().any(|w| w.id == r.id && w.sent));
    c.app.tap(NbkAction::Send(r.id.clone()));
    c.until("all is done", Case::still);
    c.quiet();
    let [sent] = &c.server.sent()[..] else { panic!("sent once") };
    assert_eq!(txid(sent), r.id);
    let outputs: Vec<_> = sent.output.iter().map(|output| output.value.to_sat()).collect();
    assert_eq!(outputs, r.outputs.iter().map(|output| output.sats).collect::<Vec<_>>());
    assert_eq!((c.s().what, c.s().paid.len(), c.s().faster_button.as_str()), (Some(NbkSent::Myself { password: false }), 0, "Speed up"));
    c.back();
    assert!(c.page().notes.iter().any(|note| note.id == r.id && note.text == r.text.as_str()));
    // The next note starts with an empty page.
    c.does(NbkAction::WriteNote);
    assert!(c.w().text.is_empty());
}

/// The first public note is asked about, and no answer sends.
#[test]
fn a_public_note_is_said_to_be_public_and_waits_for_the_answer() {
    let mut c = writing();
    c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
    c.types(TEXT);
    c.reviews();
    let r = c.r().clone();
    assert!(matches!(r.what, NbkWhat::Public { .. }) && !r.shows_private_text && r.text_label == "Anyone will see exactly this");
    assert_eq!((r.question.ask, r.can_send, r.send_button.as_str()), (NbkAsk::FirstPublicNote, false, "Publish public note"));
    assert_eq!(r.costs.total, Some(r.costs.fee.unwrap() + 294), "what leaves is more than the fee");
    c.app.tap(NbkAction::Send(r.id.clone()));
    assert_eq!(c.at(), Route::NbkReview);
    c.app.tap(NbkAction::Answer("another".into(), NbkAsk::FirstPublicNote, NbkAnswer::Understood));
    assert!(!c.r().can_send);
    // Not now: back to the draft as it was.
    c.says(NbkAsk::FirstPublicNote, NbkAnswer::NotNow);
    assert_eq!((c.at(), c.w().text.as_str(), c.w().recipients.len()), (Route::NbkWrite, TEXT, 1));
    c.reviews();
    assert_ne!(c.r().question.ask, NbkAsk::Nothing);
    c.says(NbkAsk::FirstPublicNote, NbkAnswer::Understood);
    assert!(c.r().can_send && c.server.sent().is_empty(), "the owner still has to send it");
    c.sends();
    assert_eq!(c.s().paid.iter().map(|paid| (paid.address.clone(), paid.sats)).collect::<Vec<_>>(), [(stranger(7), 294)]);
    // Nobody is asked twice, and the address is one that was paid before.
    c.back();
    c.does(NbkAction::WriteNote);
    c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
    c.types("again");
    c.prices();
    assert!(c.w().recipients[0].used_before && c.w().warnings.iter().any(|w| w.why == NbkWarn::AddressUsedBefore { recipient: 0 }));
    c.reviews();
    assert_eq!(c.r().question.ask, NbkAsk::Nothing);
    let warnings: Vec<_> = c.r().warnings.iter().map(|w| w.why).collect();
    assert!(warnings.contains(&NbkWarn::InputWaitsOnOwn) && warnings.contains(&NbkWarn::AddressUsedBefore { recipient: 0 }));
}

/// Whatever leaves the page or changes the draft: the review is gone, its id sends nothing, and
/// its change address is free. On the page itself nothing changes the draft.
#[test]
fn a_review_ends_with_its_draft_and_its_page() {
    let mut c = writing();
    c.types(TEXT);
    let ways: [(&str, fn(&mut Case)); 6] = [
        ("back", |_| {}),
        ("the text", |c| c.types("another text")),
        ("the readers", |c| c.app.tap(NbkAction::SetReaders(NbkReaders::Everyone))),
        ("the fee", |c| c.app.tap(NbkAction::FeeRate(3_000))),
        ("another tab", |c| c.app.tap(UiAction::SelectTab(crate::ShellTab::Settings))),
        ("the server", |c| {
            let other = c.server.url.replace("127.0.0.1", "localhost");
            c.app.st.node_urls.insert("regtest".into(), other);
            c.app.effects();
            c.until("open again", |c| !matches!(c.list().status, NbkStatus::NotReadable { .. }));
        }),
    ];
    for (what, change) in ways {
        c.app.tap(NbkAction::Open(0));
        c.does(NbkAction::WriteNote);
        c.until("ready", |c| c.w().can_review);
        c.reviews();
        if c.r().question.ask != NbkAsk::Nothing {
            c.says(NbkAsk::FirstPublicNote, NbkAnswer::Understood);
        }
        let review = c.r().clone();
        assert!(review.can_send, "{what}");
        c.types("typed on another page");
        c.app.tap(NbkAction::FeeRate(9_000));
        c.app.tap(NbkAction::AddAddress(stranger(9).as_str().into()));
        assert_eq!((c.at(), c.r()), (Route::NbkReview, &review), "{what}");
        if !matches!(what, "another tab" | "the server") {
            c.back();
            assert_eq!(c.at(), Route::NbkWrite);
        }
        change(&mut c);
        assert!(c.r().id.is_empty(), "{what}: {:?}", c.r());
        c.app.tap(NbkAction::Send(review.id.clone()));
        c.until("the address is free", |c| c.taken() == 0);
        assert!(c.server.sent().is_empty() && c.at() != Route::NbkSent, "{what}");
    }
}

/// The owner goes back while it is being signed: the page does not come after them.
#[test]
fn a_review_that_comes_too_late_is_dropped() {
    let mut c = writing();
    c.types(TEXT);
    c.waits_with_the_keys(NbkAction::ReviewNote);
    assert!(!c.w().can_review && c.w().review_button == "Preparing…");
    c.app.tap(NbkAction::ReviewNote);
    c.types("another text");
    c.server.holds(None);
    c.until("all is done", Case::still);
    assert_eq!((c.at(), c.r().id.as_str()), (Route::NbkWrite, ""));
    // And one that is asked for meanwhile is of the new text.
    c.waits_with_the_keys(NbkAction::ReviewNote);
    c.types("the third text");
    c.app.tap(NbkAction::ReviewNote);
    c.server.holds(None);
    c.until("the review", |c| !c.r().id.is_empty());
    assert_eq!(c.r().text.as_str(), "the third text");
    c.until("only its address is taken", |c| c.taken() == 1);
}

// --- a contact ---

/// Sealed for the card, with the name on the review, and only as long as that is the card.
#[test]
fn a_note_to_a_contact_goes_with_the_card_that_it_was_reviewed_with() {
    let mut c = super::cards::knows_ana();
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::Refresh); // nothing new is said of her after this
    c.does(NbkAction::WriteNote);
    let in_use = c.app.st.keys.nbk.write.people[0].clone();
    let other = Person { number: 0, ..ana(1) };
    c.app.st.keys.nbk.write.people = vec![other.clone(), Person { number: 2, name: "Ben".into(), to_compare: true, ..ana(1) }];
    c.app.tap(NbkAction::AddContact(9)); // nobody
    assert!(c.w().recipients.is_empty());
    c.app.tap(NbkAction::AddContact(0));
    c.app.tap(NbkAction::AddContact(0));
    assert_eq!((c.w().recipients.len(), c.w().readers), (1, NbkReaders::Contacts));
    c.types(TEXT);
    let first = c.prices();
    c.reviews();
    let r = c.r().clone();
    assert_eq!(r.what, NbkWhat::ToContacts { recipients: 1, password: false, with_earlier_key: false });
    assert!(r.what_line.starts_with("Private note to Ana. Only you and Ana can read it."), "{}", r.what_line);
    assert_eq!((r.what_text.as_str(), r.what_detail.contains("key")), ("", false));
    assert!(matches!(r.first, NbkFirstNote::Yes { .. }) && r.first_note.text.contains("Ana") && r.text.as_str() == TEXT);
    assert_eq!((r.costs.fee, r.costs.to_recipients), (Some(first), Some(294)));

    // The card is another one before the tap.
    c.app.st.keys.nbk.write.people[0] = in_use.clone();
    c.app.tap(NbkAction::Send(r.id.clone()));
    assert_eq!((c.at(), c.r().refused.clone(), c.r().can_send), (Route::NbkReview, Some(NbkRefused::LookAgain), false));
    c.app.tap(NbkAction::Send(r.id));
    c.until("the address is free", |c| c.taken() == 0);
    assert!(c.server.sent().is_empty());
    c.back();
    // Or while it is being signed.
    c.app.tap(NbkAction::FeeRate(2_000));
    c.until("ready", |c| c.w().can_review && c.still());
    c.waits_with_the_keys(NbkAction::ReviewNote);
    c.app.st.keys.nbk.write.people[0] = other;
    c.server.holds(None);
    c.until("the review", |c| !c.r().id.is_empty());
    c.app.tap(NbkAction::Send(c.r().id.clone()));
    assert_eq!((c.at(), c.r().refused.clone()), (Route::NbkReview, Some(NbkRefused::LookAgain)));
    c.app.st.keys.nbk.write.people[0] = in_use.clone();
    c.until("the address is free", |c| c.taken() == 0);
    c.back();
    // Or it has to be compared: then there is none.
    c.app.st.keys.nbk.write.people[0].to_compare = true;
    c.app.tap(NbkAction::FeeRate(2_000));
    assert_eq!(c.w().refused, Some(NbkRefused::NoContactCard { recipient: 0 }));
    assert_eq!(c.w().recipients[0].card, NbkHasCard::HasToBeCompared);
    c.app.st.keys.nbk.write.people[0].to_compare = false;
    c.app.tap(NbkAction::FeeRate(2_000));
    c.reviews();
    c.sends();
    let paid = bitcoin::ScriptBuf::from_bytes(in_use.card.unwrap().mailbox_script());
    assert!(c.server.sent()[0].output.iter().any(|output| output.script_pubkey == paid));
}

/// The fee is what the fixtures `nbk-write-bring-card`, `-on` and `nbk-review-brings-card` show: for a
/// text of 100 characters at 2 sat/vB, as every private note there. The switch, the costs under it and
/// the review say one number, also for somebody who has the key for later notes already, and whether the
/// whole card goes along (only its hash is on the chain, as in the fixtures) or a pointer to it.
#[test]
fn what_the_card_costs_is_in_the_costs_when_it_goes_along() {
    use app_core::notebook_cards::RecordAs;
    let pointer = costs_with_and_without_the_card(RecordAs::Whole);
    let fees = costs_with_and_without_the_card(RecordAs::Hash);
    assert_eq!((pointer[0].0, pointer[1].0), (fees[0].0, fees[1].0), "without the card it is the same note");
    assert!(pointer[0].1 < fees[0].1 && pointer[1].1 < fees[1].1, "{pointer:?} {fees:?}");
    let shown = |name: &str| crate::fixture(name).unwrap();
    let NbkBringCard::Offered { extra } = shown("nbk-write-bring-card").nbk_write.bring_card else { panic!() };
    assert_eq!((shown("nbk-write-bring-card").nbk_write.costs.fee, extra), (Some(fees[0].0), Some(fees[0].1)), "the fixtures: {fees:?}, with a pointer {pointer:?}");
    let with = Some(fees[0].0 + fees[0].1);
    assert_eq!(data_outputs(&shown("nbk-review-brings-card").nbk_review), fees[0].2);
    assert_eq!((shown("nbk-write-bring-card-on").nbk_write.costs.fee, shown("nbk-review-brings-card").nbk_review.costs.fee), (with, with));
}

fn data_outputs(r: &NbkReviewView) -> usize {
    r.outputs.iter().filter(|out| matches!(out.role, NbkOutputRole::Data { .. })).count()
}

/// The fee without the own card, what it costs more with it, and in how many outputs its data is then: of
/// the first note to Ana and of the second.
fn costs_with_and_without_the_card(record: app_core::notebook_cards::RecordAs<'_>) -> Vec<(u64, u64, usize)> {
    let mut c = opened();
    let card = own_card(&c.server, record);
    c.server.has(card, Some(105));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    if c.page().waits_for.iter().any(|w| w.why == NbkWhy::CardNameNeeded) {
        c.does(NbkAction::NameCard("Mia".into()));
    }
    c.meets_ana();
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    let of_the_page = |view: &NbkWriteView| (view.costs.fee.unwrap(), view.costs.total.unwrap(), view.costs.stays.unwrap());
    let in_small = |costs: &NbkCosts| costs.lines.iter().map(|line| line.detail.clone()).collect::<Vec<_>>();
    let mut fees = Vec::new();
    for is_first in [true, false] {
        c.does(NbkAction::WriteNote);
        c.types(&"a".repeat(100));
        c.app.tap(NbkAction::FeeRate(2_000));
        c.app.tap(NbkAction::AddContact(0));
        c.until("the offer", |c| matches!(c.w().bring_card, NbkBringCard::Offered { extra: Some(1..) }) && c.still());
        let NbkBringCard::Offered { extra: Some(extra) } = c.w().bring_card else { panic!() };
        let without = of_the_page(c.w());
        assert!(in_small(&c.w().costs).iter().all(String::is_empty), "it does not go along");
        c.app.tap(NbkAction::BringCard(true));
        c.until("the price with it", |c| c.w().bring_card == NbkBringCard::Chosen { extra: Some(extra) } && c.w().costs.fee > Some(without.0));
        let with = of_the_page(c.w());
        assert_eq!((with.0 - without.0, with.1 - without.1, without.2 - with.2), (extra, extra, extra));
        let sats = crate::copy::notebooks::sats(extra);
        assert!(c.w().bring_card_text.contains(&sats));
        assert_eq!(in_small(&c.w().costs)[0], format!("{sats} of it are for your contact card."));
        assert!(in_small(&c.w().costs)[1..].iter().all(String::is_empty));
        c.reviews();
        let r = c.r();
        assert_eq!((r.brings_card, r.costs.fee, r.costs.total, r.costs.stays), (NbkGoesAlong::OwnCard, Some(with.0), Some(with.1), Some(with.2)));
        assert!(matches!(r.what, NbkWhat::ToContacts { with_earlier_key: false, .. }), "with the card the key is never used again");
        assert_eq!(in_small(&r.costs)[0], format!("{sats} of it are for your contact card."), "of the signed one too");
        assert!(r.first_note.text.starts_with("This note also carries what Ana needs"), "a later one with the card brings a new key too");
        fees.push((without.0, extra, data_outputs(r)));
        // Back, and without it.
        c.back();
        c.app.tap(NbkAction::BringCard(false));
        c.until("the price without it", |c| c.w().costs.fee == Some(without.0) && c.still());
        c.reviews();
        assert_eq!(matches!(c.r().what, NbkWhat::ToContacts { with_earlier_key: false, .. }), is_first);
        c.sends();
        let sent = c.server.sent().last().unwrap().clone();
        c.server.has(sent.clone(), Some(106));
        c.server.chain.lock().unwrap().retain(|(tx, height)| *tx != sent || height.is_some());
        c.back();
        c.does(NbkAction::Refresh);
    }
    fees
}

/// What the review says of a note that brings a key ("This note also carries …") is true of the first one to
/// Ana and of a later one with the own card: each has a new key, and the note after it uses it and costs less.
#[test]
fn the_note_after_one_that_brings_a_key_costs_less() {
    let mut c = opened();
    let card = own_card(&c.server, app_core::notebook_cards::RecordAs::Whole);
    c.server.has(card, Some(105));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    if c.page().waits_for.iter().any(|w| w.why == NbkWhy::CardNameNeeded) {
        c.does(NbkAction::NameCard("Mia".into()));
    }
    c.meets_ana();
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    let mut fees = Vec::new();
    for (n, (with_card, brings_key)) in [(false, true), (false, false), (true, true), (false, false)].into_iter().enumerate() {
        c.does(NbkAction::WriteNote);
        c.types(&"a".repeat(100));
        c.app.tap(NbkAction::FeeRate(2_000));
        c.app.tap(NbkAction::AddContact(0));
        c.until("the offer", |c| matches!(c.w().bring_card, NbkBringCard::Offered { .. }) && c.still());
        c.app.tap(NbkAction::BringCard(with_card));
        c.reviews();
        let r = c.r().clone();
        assert_eq!(r.what, NbkWhat::ToContacts { recipients: 1, password: false, with_earlier_key: !brings_key }, "note {n}");
        assert_eq!(r.first_note.text.starts_with("This note also carries what Ana needs"), brings_key, "note {n}");
        assert_eq!(r.what_text.starts_with("It uses the key of an earlier note again"), !brings_key, "note {n}");
        fees.push(r.costs.fee.unwrap());
        c.sends();
        let sent = c.server.sent().last().unwrap().clone();
        c.server.has(sent.clone(), Some(106 + n as u64));
        c.server.chain.lock().unwrap().retain(|(tx, height)| *tx != sent || height.is_some());
        c.back();
        c.does(NbkAction::Refresh);
    }
    assert!(fees[1] < fees[0] && fees[3] < fees[2] && fees[3] == fees[1], "{fees:?}");
}

/// With an own card that is known the page offers to bring it, and it is off.
#[test]
fn the_own_card_goes_along_only_when_the_owner_wants_it() {
    let mut c = opened();
    let card = own_card(&c.server, app_core::notebook_cards::RecordAs::Whole);
    c.server.has(card, Some(105));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    if c.page().waits_for.iter().any(|w| w.why == NbkWhy::CardNameNeeded) {
        c.does(NbkAction::NameCard("Mia".into()));
    }
    c.meets_ana();
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    c.does(NbkAction::WriteNote);
    c.types(TEXT);
    c.prices();
    assert_eq!(c.w().bring_card, NbkBringCard::NotOffered, "it is for nobody else");
    c.app.tap(NbkAction::AddContact(0));
    c.until("the offer", |c| matches!(c.w().bring_card, NbkBringCard::Offered { extra: Some(1..) }));
    let without = c.prices();
    let NbkBringCard::Offered { extra: Some(extra) } = c.w().bring_card else { panic!() };
    c.app.tap(NbkAction::BringCard(true));
    c.until("the price with it", |c| c.w().costs.fee == Some(without + extra));
    c.reviews();
    assert_eq!((c.r().brings_card, c.r().costs.fee), (NbkGoesAlong::OwnCard, Some(without + extra)));
    // It is read from the bytes, so also when they go again.
    c.server.takes(Takes::NoAnswer { has_it: false });
    let id = c.sends();
    c.app.tap(NbkAction::SendAgain(id));
    c.until("the review", |c| !c.r().id.is_empty());
    assert_eq!(c.r().brings_card, NbkGoesAlong::OwnCard);
}

/// With the card the bitcoin does not reach, so there is no estimate. The choice is still there, and
/// can be taken back: without the card the note is affordable.
#[test]
fn a_card_that_costs_too_much_can_be_left_out_again() {
    let mut c = opened();
    let card = own_card(&c.server, app_core::notebook_cards::RecordAs::Whole);
    c.server.has(card, Some(105));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    if c.page().waits_for.iter().any(|w| w.why == NbkWhy::CardNameNeeded) {
        c.does(NbkAction::NameCard("Mia".into()));
    }
    c.app.st.keys.nbk.write.people = vec![ana(0)];
    c.does(NbkAction::WriteNote);
    c.types(TEXT);
    c.app.tap(NbkAction::AddContact(1));
    c.until("the offer", |c| matches!(c.w().bring_card, NbkBringCard::Offered { extra: Some(1..) }));
    c.prices();
    let costs = c.w().costs.clone();
    // What stays is just enough for a change, so nothing is left for the card.
    let least = app_core::notes_core::note_format::build::MIN_CHANGE;
    let all = costs.to_recipients.unwrap() + costs.stays.unwrap() - least;
    let key = c.w().recipients[0].key.clone();
    c.app.tap(NbkAction::RecipientSats(key, all));
    c.until("the price", |c| c.w().costs.to_recipients == Some(all) && c.w().can_review && c.still());
    let without = c.prices();
    c.app.tap(NbkAction::BringCard(true));
    c.until("the refusal", |c| c.w().refused == Some(NbkRefused::NotEnoughBitcoin) && c.still());
    assert_eq!((c.w().bring_card, c.w().costs.fee), (NbkBringCard::Chosen { extra: None }, None));
    assert!(!c.w().bring_card_text.is_empty() && !c.w().can_review);
    c.app.tap(NbkAction::BringCard(false));
    assert_eq!(c.w().bring_card, NbkBringCard::NotOffered, "not known yet");
    assert_eq!(c.prices(), without);
    assert!(c.w().can_review && c.w().refused.is_none());
    // Or the owner keeps it, and pays less.
    c.app.tap(NbkAction::BringCard(true));
    c.until("the refusal", |c| c.w().refused.is_some() && c.still());
    c.app.tap(NbkAction::RecipientSats(c.w().recipients[0].key.clone(), 1_000));
    c.until("the price with it", |c| matches!(c.w().bring_card, NbkBringCard::Chosen { extra: Some(1..) }));
}

// --- sending ---

/// What became of it is not known: the notebook waits, and "Send again" is the same coins.
#[test]
fn after_no_answer_the_same_note_goes_again_and_nothing_else() {
    for how in [Takes::NoAnswer { has_it: false }, Takes::Refuses, Takes::Pretends, Takes::Lies] {
        let mut c = writing();
        c.types(TEXT);
        c.reviews();
        c.server.takes(how);
        let id = c.sends();
        let state = if how == Takes::Refuses { NbkSending::ServerRefused } else { NbkSending::NotSure };
        assert_eq!((c.s().state, c.s().again_button.as_str()), (state, "Send again"));
        let first = c.server.sent();
        assert!(first.iter().all(|tx| txid(tx) == id), "only the reviewed bytes");
        // Nothing else can be written meanwhile.
        c.back();
        c.does(NbkAction::WriteNote);
        c.types("another one");
        assert_eq!(c.w().refused, Some(NbkRefused::NotebookWaits { why: NbkWhy::EarlierNotSure }));
        c.does(NbkAction::ReviewNote);
        assert_eq!(c.at(), Route::NbkWrite);
        c.back();

        c.app.tap(NbkAction::SendAgain("00".repeat(32)));
        assert_eq!(c.at(), Route::NbkNotebook);
        // Looked at and left: the first one is as before.
        c.app.tap(NbkAction::SendAgain(id.clone()));
        c.until("the review", |c| !c.r().id.is_empty());
        assert_eq!((c.r().of.clone(), c.r().text.as_str()), (NbkReviewOf::SendAgain { id: id.clone() }, TEXT));
        c.back();
        assert_eq!(c.at(), Route::NbkNotebook);
        c.does(NbkAction::Refresh);
        assert!(c.page().waiting.iter().any(|w| w.id == id && w.offer == NbkOffer::SendAgain) && c.page().waiting.len() == 1);
        assert_eq!(c.server.sent().len(), first.len());

        c.app.tap(NbkAction::SendAgain(id.clone()));
        c.until("the review", |c| !c.r().id.is_empty());
        c.server.takes(Takes::Yes);
        let again = c.sends();
        assert_ne!(again, id);
        let sent = c.server.sent();
        assert_eq!((sent.len(), inputs(&sent[first.len()])), (first.len() + 1, inputs(&first[0])));
        assert_eq!(c.s().state, NbkSending::Taken);
        c.back();
        assert_eq!(c.page().notes.iter().filter(|note| note.text == TEXT).count(), 1);
    }
}

/// "Your node" only while it is the owner's own that was asked, also when another one is set or the
/// app leaves the screen before the answer.
#[test]
fn the_pages_of_writing_name_the_owners_node() {
    for (own, leaves) in [(true, true), (true, false), (false, true), (false, false)] {
        let (mut c, _node) = if own { let (c, node) = loading_node(); (c, Some(node)) } else { (opened(), None) };
        let (is, is_not) = if own { ("Your node", "The server") } else { ("The server", "Your node") };
        let named = |title: &str, text: &str| {
            let all = format!("{title} {text}");
            assert!(all.contains(is) && !all.contains(is_not), "own: {own}: {all}");
        };
        c.app.st.keys.nbk.rows.insert(0, Row { facts: Facts::default(), looking: None, goes_on: false });
        c.app.tap(NbkAction::Open(0));
        c.app.tap(NbkAction::WriteNote);
        assert_eq!(c.at(), Route::NbkWrite);
        c.types(TEXT);
        c.app.st.keys.nbk.write.refuses(NbkRefused::ServerMissing);
        c.app.st.keys.nbk.stale = true;
        c.step();
        named(&c.w().refused_notice.title, "");

        let sending = |c: &mut Case| {
            c.app.st.keys.nbk.write.now_sends("1");
            c.app.st.view.nbk_sent = NbkSentView { id: "1".into(), state: NbkSending::Sending, ..Default::default() };
        };
        for state in [NbkSending::Taken, NbkSending::NotSure, NbkSending::ServerRefused] {
            sending(&mut c);
            c.app.st.sent("1", state);
            assert_eq!(c.s().state, state);
            named(&c.s().title, &c.s().text);
        }
        sending(&mut c);
        if leaves {
            c.leaves();
        } else {
            let other = if own { c.server.url.clone() } else { "bitcoind+http://127.0.0.1:1".into() };
            c.app.st.node_urls.insert("regtest".into(), other);
            c.step();
        }
        assert_eq!(c.s().state, NbkSending::NotSure);
        named(&c.s().title, &c.s().text);
        if leaves {
            // Also what is said while nothing is open.
            sending(&mut c);
            c.app.st.sent("1", NbkSending::ServerRefused);
            named(&c.s().title, &c.s().text);
        }
    }
    // A name is no server.
    let about = super::super::write::refused_notice(&NbkRefused::NoContactCard { recipient: 0 }, "the server", true);
    assert!(about.text.contains("the server") || about.title.contains("the server"), "{about:?}");
}

/// What the server answers is not believed when it names something else, also before the look.
#[test]
fn an_answer_with_another_id_is_no_yes() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.server.takes(Takes::Lies);
    c.server.holds(Some(TIP)); // the look waits
    let id = c.r().id.clone();
    c.app.tap(NbkAction::Send(id));
    c.until("an answer", |c| c.s().state != NbkSending::Sending);
    assert_eq!(c.s().state, NbkSending::NotSure);
}

/// The answer is lost and the server has it: the look afterwards says so, and nobody sends it again.
#[test]
fn a_server_that_took_it_without_a_word_is_believed_by_the_look() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.server.takes(Takes::NoAnswer { has_it: true });
    let id = c.sends();
    c.until("the look says it", |c| c.s().state == NbkSending::Taken);
    assert!(c.page().waiting.iter().any(|w| w.id == id && w.sent && w.offer == NbkOffer::Faster));
}

#[cfg(unix)]
#[test]
fn what_the_disk_does_not_take_is_not_sent() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    let folder = c.app.st.data_dir.join("nbk-local");
    allow(&folder, false);
    c.app.tap(NbkAction::Send(c.r().id.clone()));
    c.until("the refusal", |c| c.r().refused.is_some());
    allow(&folder, true);
    assert_eq!(c.r().refused, Some(NbkRefused::NotebookWaits { why: NbkWhy::DiskRefused }));
    assert!(c.at() == Route::NbkReview && !c.r().can_send && c.server.sent().is_empty());
    assert_eq!(c.server.asked_for(POSTED), 0);
    c.back();
    assert_eq!((c.at(), c.w().text.as_str()), (Route::NbkWrite, TEXT));
    c.reviews();
    c.sends();
    assert_eq!(c.server.sent().len(), 1);
}

/// Only the fee: the text, whom it pays and the coins stay, and only the newest one can be raised.
#[test]
fn speed_up_changes_the_fee_and_nothing_else() {
    let mut c = writing();
    c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
    c.types(TEXT);
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Economy));
    c.reviews();
    c.says(NbkAsk::FirstPublicNote, NbkAnswer::Understood);
    let id = c.sends();
    let old = c.r().costs.fee;
    assert_eq!(old, None, "nothing is left on the review");
    c.app.tap(NbkAction::Faster("00".repeat(32)));
    assert_eq!(c.at(), Route::NbkSent);
    c.app.tap(NbkAction::Faster(id.clone()));
    let f = |c: &Case| c.app.st.view.nbk_faster.clone();
    c.until("what it cost", |c| f(c).old_fee.is_some() && c.still());
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Economy));
    assert!(matches!(f(&c).refused, Some(NbkRefused::FeeTooLow { least }) if Some(least) == f(&c).least_per_kvb));
    c.does(NbkAction::ReviewNote);
    assert_eq!(c.at(), Route::NbkFaster);
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
    let page = f(&c);
    assert!(page.can_review && page.costs.to_recipients == Some(294));
    c.reviews();
    let r = c.r().clone();
    assert_eq!(r.of, NbkReviewOf::HigherFee { id: id.clone(), old_fee: page.old_fee.unwrap() });
    assert!(r.costs.fee.unwrap().abs_diff(page.costs.fee.unwrap()) <= 5 && r.costs.fee > page.old_fee);
    assert_eq!((r.text.as_str(), r.costs.stays, r.question.ask), (TEXT, Some(24_300 - r.costs.fee.unwrap() - 294), NbkAsk::Nothing));
    // Left once, and it goes back to where the fee is chosen.
    c.back();
    assert_eq!(c.at(), Route::NbkFaster);
    c.reviews();
    let new = c.sends();
    let [one, two] = &c.server.sent()[..] else { panic!() };
    assert!(txid(one) == id && txid(two) == new && inputs(one) == inputs(two));
    assert_eq!(one.output.iter().map(|o| &o.script_pubkey).collect::<Vec<_>>(), two.output.iter().map(|o| &o.script_pubkey).collect::<Vec<_>>());
    c.server.has(two.clone(), Some(106));
    c.server.chain.lock().unwrap().retain(|(tx, height)| tx != two || height.is_some());
    c.does(NbkAction::Refresh);
    assert!(c.page().waiting.iter().all(|w| w.offer != NbkOffer::Faster), "it is in a block");
}

/// Only what is enough is offered, and one of it is chosen until the owner chooses. Without an
/// estimate there is an own rate alone, and it starts with the least that is enough.
#[test]
fn speed_up_offers_only_what_is_enough() {
    let mut c = writing();
    c.types(TEXT);
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Economy));
    c.reviews();
    let id = c.sends();
    c.app.tap(NbkAction::Faster(id));
    let f = |c: &Case| c.app.st.view.nbk_faster.clone();
    c.until("what it cost", |c| f(c).old_fee.is_some() && c.still());
    let page = f(&c);
    let (old, least) = (page.old_fee.unwrap(), page.least_per_kvb.unwrap());
    assert_eq!((page.old_fee_per_kvb, least), (Some(1_000), 2_000));
    // The server says 1, 2 or 3, and 5.
    assert!(!page.speeds.contains(&NbkFeeSpeed::Economy) && page.speeds.ends_with(&[NbkFeeSpeed::Fast, NbkFeeSpeed::Custom]), "{:?}", page.speeds);
    assert!(page.can_review && page.refused.is_none() && page.fee_speed == page.speeds[0], "{page:?}");
    let more = page.costs.fee.unwrap() - old;
    assert_eq!(page.costs_title, format!("New cost: {} more", crate::copy::notebooks::sats(more)));
    assert_eq!(page.fee_hint, "At least 2 sat/vB. It is 1 sat/vB now.");

    for (rate, least_is) in [(500, false), (1_999, false), (2_000, true)] {
        c.app.tap(NbkAction::FeeRate(rate));
        let page = f(&c);
        assert_eq!((page.fee_speed, page.can_review), (NbkFeeSpeed::Custom, least_is), "{rate}");
        assert_eq!(page.refused, (!least_is).then_some(NbkRefused::FeeTooLow { least }), "{rate}");
        assert_eq!(page.refused_short, if least_is { "" } else { "Choose at least 2 sat/vB." });
        assert_eq!(page.fee_hint, "At least 2 sat/vB. It is 1 sat/vB now.");
    }

    // No estimate, and nothing chosen yet.
    c.app.st.keys.nbk.write.forgets_rates();
    c.app.st.keys.nbk.stale = true;
    c.step();
    let page = f(&c);
    assert_eq!((page.speeds, page.fee_speed, page.costs.fee_per_kvb, page.can_review), (vec![NbkFeeSpeed::Custom], NbkFeeSpeed::Custom, Some(least), true));
}

/// The server says other fees while the page is shown. The tap signs what stood there: the speed, its rate
/// and the sum. What the owner chooses then is of now.
#[test]
fn a_new_answer_about_fees_does_not_change_what_speed_up_shows() {
    let mut c = writing();
    c.types(TEXT);
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Economy));
    c.reviews();
    let id = c.sends();
    c.app.tap(NbkAction::Faster(id));
    let f = |c: &Case| c.app.st.view.nbk_faster.clone();
    c.until("what it cost", |c| f(c).can_review && c.still());
    let shown = f(&c);
    let rate = |page: &NbkFasterView, speed| page.speed_rates.iter().find(|of| of.speed == speed).map(|of| of.per_kvb);
    assert_eq!(rate(&shown, shown.fee_speed), shown.costs.fee_per_kvb);
    // Also when that speed would not be enough any more, and the first that is offered would be another.
    for fees in [40, 1] {
        c.server.names_a_fee_of(fees);
        let asked = c.server.asked_for("/v1/fees/recommended");
        c.app.st.look_at_notebooks(Job::Write(0));
        c.until("the fees of now", |c| c.server.asked_for("/v1/fees/recommended") > asked && c.still());
        let page = f(&c);
        assert_eq!((page.fee_speed, &page.costs, page.can_review), (shown.fee_speed, &shown.costs, true), "{fees}");
        assert_eq!(rate(&page, page.fee_speed), shown.costs.fee_per_kvb, "{fees}");
        let of_now = rate(&page, NbkFeeSpeed::Fast);
        assert!(shown.fee_speed == NbkFeeSpeed::Fast || of_now == (fees == 40).then_some(40_000), "{of_now:?}");
    }
    c.reviews();
    assert_eq!(c.r().costs.fee_per_kvb.unwrap() / 100, shown.costs.fee_per_kvb.unwrap() / 100);
    c.back();
    // Chosen now: with what it is now.
    c.server.names_a_fee_of(40);
    c.app.st.look_at_notebooks(Job::Write(0));
    c.until("the fees of now", |c| rate(&f(c), NbkFeeSpeed::Fast) == Some(40_000) && c.still());
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
    assert_eq!(f(&c).costs.fee_per_kvb, Some(40_000));
}

/// As long as it is not known what the note cost, the page has nothing to review, and a tap that comes all
/// the same signs nothing.
#[test]
fn speed_up_signs_nothing_before_it_is_known_what_the_note_cost() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    let id = c.sends();
    c.app.tap(NbkAction::Faster(id));
    c.until("what it cost", |c| c.app.st.view.nbk_faster.can_review && c.still());
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
    c.app.st.keys.nbk.write.forgets_what_it_cost();
    c.does(NbkAction::ReviewNote);
    assert_eq!((c.at(), c.r().id.as_str()), (Route::NbkFaster, ""));
    assert!(!c.app.st.view.nbk_faster.can_review);
}

/// What cannot be raised has no fee to choose: the way back is all there is, and it works.
#[test]
fn what_cannot_be_sped_up_has_only_a_way_back() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    let id = c.sends();
    for why in [NbkRefused::InABlock, NbkRefused::NotTheNewest, NbkRefused::NotFromHere, NbkRefused::NotReplaceable] {
        c.app.tap(NbkAction::Faster(id.clone()));
        c.until("what it cost", |c| c.app.st.view.nbk_faster.old_fee.is_some() && c.still());
        let (turn, ..) = c.app.st.keys.nbk.write.next_before().unwrap();
        c.app.st.before(turn, Some(Err(why.clone())));
        c.app.st.keys.nbk.stale = true;
        c.step();
        let page = c.app.st.view.nbk_faster.clone();
        assert_eq!((page.refused.clone(), page.back_button.as_str()), (Some(why), "Back to notebook"));
        assert!(page.speeds.is_empty() && page.costs.lines.is_empty() && page.review_button.is_empty() && !page.can_review);
        assert!(!page.refused_notice.text.is_empty() && !page.what_line.is_empty());
        c.app.tap(NbkAction::ReviewNote);
        assert_eq!(c.at(), Route::NbkFaster);
        c.back();
        assert_eq!(c.at(), Route::NbkNotebook);
    }
}

/// Each question about what the note cost runs on a thread of its own. What was found before a look does
/// not take the place of what was found after it, however late it comes; nor does that of an earlier visit.
#[test]
fn a_late_answer_about_what_a_note_cost_is_not_shown() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    let id = c.sends();
    c.app.tap(NbkAction::Faster(id.clone()));
    c.until("what it cost", |c| c.app.st.view.nbk_faster.can_review && c.still());
    let was_good = |c: &Case| Some(Ok(c.open().before(0, id_of(&id).unwrap()).unwrap().unwrap()));
    let asks = |c: &mut Case| c.app.st.keys.nbk.write.next_before().unwrap().0;
    let (first, second) = (asks(&mut c), asks(&mut c));
    c.app.st.before(second, Some(Err(NbkRefused::InABlock)));
    let late = was_good(&c);
    c.app.st.before(first, late);
    c.app.st.keys.nbk.stale = true;
    c.step();
    assert_eq!(c.app.st.view.nbk_faster.refused, Some(NbkRefused::InABlock));
    assert!(!c.app.st.view.nbk_faster.can_review);
    // One that is not known takes nothing away.
    let third = asks(&mut c);
    c.app.st.before(third, None);
    c.app.st.keys.nbk.stale = true;
    c.step();
    assert_eq!(c.app.st.view.nbk_faster.refused, Some(NbkRefused::InABlock));

    let left = asks(&mut c);
    c.back();
    c.app.tap(NbkAction::Faster(id.clone()));
    c.app.st.before(left, Some(Err(NbkRefused::NotTheNewest)));
    c.until("what it cost", Case::still);
    assert!(c.app.st.view.nbk_faster.can_review && c.app.st.view.nbk_faster.refused.is_none());
}

/// The password is kept nowhere, so the text cannot be read again when the note goes a second time.
/// That is said, and stops neither.
#[test]
fn a_note_with_a_password_goes_again_without_its_text() {
    for higher_fee in [false, true] {
        let mut c = writing();
        c.app.tap(NbkAction::PasswordOn(true));
        c.app.tap(NbkAction::NotePassword(GOOD.into()));
        c.app.tap(NbkAction::NotePasswordAgain(GOOD.into()));
        c.app.tap(NbkAction::PasswordCost(NbkPasswordCost::Standard));
        c.types(TEXT);
        c.reviews();
        assert!(c.r().text_missing.is_empty() && c.r().can_send && c.r().text.as_str() == TEXT);
        if !higher_fee {
            c.server.takes(Takes::NoAnswer { has_it: false });
        }
        let id = c.sends();
        c.server.takes(Takes::Yes);
        if higher_fee {
            c.app.tap(NbkAction::Faster(id.clone()));
            c.until("what it cost", |c| c.app.st.view.nbk_faster.can_review && c.still());
            c.reviews();
        } else {
            c.app.tap(NbkAction::SendAgain(id.clone()));
            c.until("the review", |c| !c.r().id.is_empty());
        }
        let r = c.r().clone();
        assert_eq!((r.text_from, r.text.as_str(), r.can_send), (NbkTextFrom::NotShown, "", true));
        assert!(r.text_missing.contains("locked with its password") && r.text_missing.contains("the same text as before"));
        let before = c.server.sent().len();
        c.sends();
        assert_eq!(c.server.sent().len(), before + 1);
    }
}

/// A new note whose text could not be read out of its bytes is not sent, whoever asks, and says so.
/// The making refuses it already (`is_meant`): this is the page and the action behind it.
#[test]
fn a_new_note_that_nobody_could_read_is_not_sent() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    let read = c.r().clone();
    assert!(read.may_send() && !read.is_unread());
    c.app.st.view.nbk_review.text_from = NbkTextFrom::NotShown;
    assert!(c.r().can_send && !c.r().may_send(), "the button of before is not what decides");
    c.app.tap(NbkAction::Send(read.id.clone()));
    assert_eq!((c.at(), c.server.asked_for(POSTED)), (Route::NbkReview, 0));
    // One that is no new note can go, and what is no note is not held up by it.
    let mut again = c.r().clone();
    again.of = NbkReviewOf::SendAgain { id: read.id.clone() };
    assert!(again.may_send());
    let mut step = NbkReviewView { of: NbkReviewOf::NewNote, ..c.r().clone() };
    step.set_what(NbkWhat::CardHash { known: true });
    assert!(!step.is_unread());
}

/// The review that was refused has one way, and it leads to where the note can be made again.
#[test]
fn a_refused_review_leads_back_to_what_it_was_made_of() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.open().set_proof(0, false);
    c.app.tap(NbkAction::Send(c.r().id.clone()));
    c.until("the refusal", |c| c.r().refused.is_some());
    assert_eq!((c.r().back_button.as_str(), c.r().refused_short.is_empty()), ("Back to the note", false));
    // "Try again" would read the notebook again, and the page would stay as it is.
    assert_eq!((c.r().refused_notice.button.as_str(), c.r().refused_notice.way_out), ("", NbkWayOut::Nothing));
    assert!(!c.r().refused_notice.text.is_empty());
    c.back();
    assert_eq!((c.at(), c.w().text.as_str()), (Route::NbkWrite, TEXT));
    c.reviews();
    assert!(c.r().back_button.is_empty() && c.r().refused_short.is_empty() && c.r().can_send);
    // A higher fee goes back to the fee, and "send again" to the notebook.
    let id = c.sends();
    assert_eq!(c.s().what_line, "Private note to yourself");
    c.app.tap(NbkAction::Faster(id.clone()));
    c.until("what it cost", |c| c.app.st.view.nbk_faster.can_review && c.still());
    c.reviews();
    c.open().set_proof(0, true);
    c.app.tap(NbkAction::Send(c.r().id.clone()));
    c.until("the refusal", |c| c.r().refused.is_some());
    assert_eq!(c.r().back_button, "Back to the fee");
    c.back();
    assert_eq!(c.at(), Route::NbkFaster);
}

/// What Graffito made is not what was written: "go back and try again" is true. The draft is there,
/// and it can be reviewed again when the page is opened again.
#[test]
fn after_an_error_of_the_program_the_same_note_can_be_tried_again() {
    let mut c = writing();
    c.types(TEXT);
    c.prices();
    c.app.st.keys.nbk.write.refuses(NbkRefused::NotWhatWasMeant { problems: vec![NbkProblem::Text] });
    c.app.st.keys.nbk.stale = true;
    c.step();
    assert!(!c.w().can_review && c.w().refused_notice.text.ends_with("Go back and try again."));
    assert_eq!(c.w().refused_short, "Graffito made an error with this note. Change it and try again.");
    c.back();
    assert_eq!(c.at(), Route::NbkNotebook);
    c.does(NbkAction::WriteNote);
    assert_eq!((c.w().text.as_str(), c.w().refused.clone(), c.w().can_review), (TEXT, None, true));
    c.reviews();
    assert!(c.r().can_send);
}

/// First it is said that the lost one may still arrive, and only an explicit yes pays beside it.
#[test]
fn paying_again_after_a_loss_needs_a_yes_every_time() {
    let mut c = writing();
    c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
    c.types(TEXT);
    c.reviews();
    c.says(NbkAsk::FirstPublicNote, NbkAnswer::Understood);
    c.server.takes(Takes::NoAnswer { has_it: false });
    let id = c.sends();
    c.back();
    c.does(NbkAction::GiveUp(id.clone()));
    assert_eq!(c.lost().len(), 1);
    c.server.takes(Takes::Yes);
    let given = c.server.sent().len();
    c.does(NbkAction::WriteNote);
    c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
    c.types(TEXT);
    for round in 0..2 {
        c.until("ready", |c| c.w().can_review);
        c.app.tap(NbkAction::ReviewNote);
        assert_eq!((c.at(), c.w().question.ask), (Route::NbkWrite, NbkAsk::PayAgain), "{round}");
        assert!(c.w().question.text.contains("may still arrive") && c.w().question.text.contains("both could go through"));
        c.does(NbkAction::ReviewNote);
        assert!(c.r().id.is_empty() && c.taken() == 0, "nothing is signed before the answer");
        if round == 0 {
            c.says(NbkAsk::PayAgain, NbkAnswer::NotNow);
            assert_eq!((c.lost().len(), c.w().text.as_str()), (1, TEXT));
        }
    }
    c.says(NbkAsk::PayAgain, NbkAnswer::PayAgain);
    c.until("the review", |c| !c.r().id.is_empty());
    assert!(c.r().warnings.iter().any(|w| w.why == NbkWarn::BothCouldGoThrough) && c.r().can_send);
    assert_eq!(c.server.sent().len(), given, "the yes sends nothing");
    // The owner leaves. The next one asks again, although the loss is not on the page any more.
    c.back();
    c.until("ready", |c| c.w().can_review && c.still());
    c.app.tap(NbkAction::ReviewNote);
    assert_eq!(c.w().question.ask, NbkAsk::PayAgain);
    c.says(NbkAsk::PayAgain, NbkAnswer::PayAgain);
    c.until("the review", |c| !c.r().id.is_empty());
    c.sends();
    assert_eq!(c.server.sent().len(), given + 1);
}

// --- the lock and the erase ---

/// In each phase: nothing is left, nothing goes out afterwards, and the id of before sends nothing.
#[test]
fn a_lock_or_an_erase_in_any_phase_ends_all_of_it() {
    let phases: [(&str, fn(&mut Case)); 3] = [
        ("typing", |c| c.types(TEXT)),
        ("signing", |c| { c.waits_with_the_keys(NbkAction::ReviewNote); }),
        ("reviewing", Case::reviews),
    ];
    for (phase, goes_there) in phases {
        for erase in [false, true] {
            let mut c = writing();
            c.app.tap(NbkAction::PasswordOn(true));
            c.app.tap(NbkAction::NotePassword(GOOD.into()));
            c.app.tap(NbkAction::NotePasswordAgain(GOOD.into()));
            c.app.tap(NbkAction::PasswordCost(NbkPasswordCost::Standard));
            c.types(TEXT);
            goes_there(&mut c);
            let (id, open) = (c.r().id.clone(), Arc::downgrade(&c.open()));
            if erase { c.erases() } else { c.leaves() }
            c.nothing_left();
            c.server.holds(None);
            c.until("no worker has the keys", |_| open.upgrade().is_none());
            c.nothing_left();
            if erase {
                assert_eq!(c.files().len(), 0, "{phase}: {:?}", c.files().keys());
                continue;
            }
            c.comes_back();
            // The tap of before, after the prompt.
            c.app.tap(NbkAction::Send(id));
            c.app.answer(key(PHRASE));
            c.until("open again", |c| !matches!(c.list().status, NbkStatus::NotReadable { .. }));
            c.quiet();
            assert!(c.server.sent().is_empty(), "{phase}");
            assert_eq!(c.taken(), 0, "{phase}");
        }
    }
}

/// The book has it, and the server was asked or not: afterwards it is not known, and "Send again"
/// is there.
#[test]
fn a_lock_while_it_is_sent_leaves_it_not_sure() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.server.holds(Some(POSTED));
    let id = c.r().id.clone();
    let open = Arc::downgrade(&c.open());
    c.app.tap(NbkAction::Send(id.clone()));
    c.until("it is given to the server", |c| c.server.asked_for(POSTED) == 1);
    c.server.takes(Takes::Refuses);
    assert!(c.s().what_line.starts_with("Private note to "), "{}", c.s().what_line);
    c.leaves();
    // Both say whom a note went to.
    assert_eq!((c.s().state, c.s().paid.len(), c.s().what_line.as_str()), (NbkSending::NotSure, 0, ""));
    c.server.holds(None);
    c.until("no worker has the keys", |_| open.upgrade().is_none());
    assert_eq!(c.s().state, NbkSending::NotSure, "nobody says anything after the lock");
    c.comes_back();
    c.unlocks();
    c.app.tap(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    assert!(c.page().waiting.iter().any(|w| w.id == id && !w.sent && w.offer == NbkOffer::SendAgain));
    assert_eq!(c.server.sent().len(), 1);
}

/// The setting of the sender proof is another one than the reviewed bytes had.
#[test]
fn a_changed_sender_proof_ends_the_review() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.open().set_proof(0, false);
    c.app.tap(NbkAction::Send(c.r().id.clone()));
    c.until("the refusal", |c| c.r().refused.is_some());
    assert_eq!((c.r().refused.clone(), c.at()), (Some(NbkRefused::LookAgain), Route::NbkReview));
    assert!(c.server.sent().is_empty() && c.taken() == 0);
}

/// Saved, and locked before a byte went out: none goes out afterwards.
#[test]
fn a_lock_between_the_save_and_the_server_sends_nothing() {
    for erase in [false, true] {
        let mut c = writing();
        c.types(TEXT);
        c.reviews();
        let (id, open) = (c.r().id.clone(), Arc::downgrade(&c.open()));
        let stop = AfterSave::stop();
        c.app.tap(NbkAction::Send(id.clone()));
        c.until("the book is saved", |_| stop.is_there());
        if erase { c.erases() } else { c.leaves() }
        drop(stop);
        c.until("no worker has the keys", |_| open.upgrade().is_none());
        assert_eq!((c.server.asked_for(POSTED), c.server.sent().len()), (0, 0));
        if erase {
            assert_eq!(c.files().len(), 0, "{:?}", c.files().keys());
            continue;
        }
        c.comes_back();
        c.unlocks();
        c.app.tap(NbkAction::Open(0));
        c.does(NbkAction::Refresh);
        assert!(c.page().waiting.iter().any(|w| w.id == id && w.offer == NbkOffer::SendAgain));
        assert!(c.server.sent().is_empty());
    }
}

/// Another server while it is being sent: nobody hears the answer, and the page does not wait.
#[test]
fn another_server_while_it_is_sent_leaves_it_not_sure() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.server.holds(Some(POSTED));
    c.app.tap(NbkAction::Send(c.r().id.clone()));
    c.until("it is given to the server", |c| c.server.asked_for(POSTED) == 1);
    let other = c.server.url.replace("127.0.0.1", "localhost");
    c.app.st.node_urls.insert("regtest".into(), other);
    c.app.effects();
    assert_eq!((c.s().state, c.s().again_button.as_str()), (NbkSending::NotSure, "Send again"));
    c.server.holds(None);
}

/// Unlocked on the page of writing: the page is empty, and no server hears of the unlock.
#[test]
fn an_unlock_on_the_page_of_writing_asks_no_server() {
    let mut c = writing();
    c.types(TEXT);
    c.prices();
    let asked = c.server.asked.lock().unwrap().len();
    c.leaves();
    c.comes_back();
    c.unlocks();
    c.quiet();
    assert_eq!((c.at(), c.w().text.as_str(), c.w().fields), (Route::NbkWrite, "", NbkFields::Typing));
    c.types("another text");
    c.quiet();
    assert_eq!(c.server.asked.lock().unwrap().len(), asked);
    assert!(c.w().costs.fee.is_none() && c.w().can_review, "not known, and no reason against it");
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
    c.reviews();
    assert_eq!((c.r().text.as_str(), c.r().costs.fee_per_kvb), ("another text", Some(5_000)), "as fast as was chosen");
}

/// The page of a higher fee says to whom a note went. After the lock there is nothing of it.
#[test]
fn a_lock_or_an_erase_on_the_page_of_a_higher_fee_empties_it() {
    for (erase, signing) in [(false, false), (false, true), (true, false), (true, true)] {
        let mut c = writing();
        c.types(TEXT);
        c.reviews();
        let id = c.sends();
        c.app.tap(NbkAction::Faster(id));
        c.until("what it cost", |c| c.app.st.view.nbk_faster.old_fee.is_some() && c.still());
        c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
        if signing {
            c.waits_with_the_keys(NbkAction::ReviewNote);
        }
        let open = Arc::downgrade(&c.open());
        if erase { c.erases() } else { c.leaves() }
        assert_eq!(*c.app.st.view.nbk_faster, NbkFasterView::default());
        c.server.holds(None);
        c.until("no worker has the keys", |_| open.upgrade().is_none());
        if !erase {
            c.comes_back();
            c.unlocks();
            c.quiet();
            assert_eq!((c.at(), c.taken()), (Route::NbkNotebook, 0));
        }
        assert!(c.r().id.is_empty() && c.server.sent().len() == 1);
    }
}

/// The server has the bytes and has not answered: after the erase nothing of it is left or said.
#[test]
fn an_erase_while_it_is_sent_leaves_nothing() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.server.holds(Some(POSTED));
    let open = Arc::downgrade(&c.open());
    c.app.tap(NbkAction::Send(c.r().id.clone()));
    c.until("it is given to the server", |c| c.server.asked_for(POSTED) == 1);
    c.erases();
    c.server.holds(None);
    c.until("no worker has the keys", |_| open.upgrade().is_none());
    c.step();
    assert_eq!((c.files().len(), c.s()), (0, &NbkSentView::default()), "{:?}", c.files().keys());
}

/// A server that cannot be reached: the review says so, and what is unknown is not made up.
#[test]
fn without_a_server_nothing_is_signed_and_nothing_is_guessed() {
    let mut c = found();
    c.server.broken.store(true, Ordering::SeqCst);
    c.does(NbkAction::WriteNote);
    c.types(TEXT);
    c.until("all is done", Case::still);
    assert_eq!((c.w().costs.fee, c.w().cost_line.as_str()), (None, ""));
    c.app.tap(NbkAction::ReviewNote);
    c.until("the refusal", |c| c.w().refused.is_some());
    assert_eq!((c.at(), c.w().refused.clone(), c.taken()), (Route::NbkWrite, Some(NbkRefused::ServerMissing), 0));
    assert_eq!(c.w().text.as_str(), TEXT);
    // It is there again: the same note, without a change. Another failure is said again.
    assert!(c.w().can_review && !c.w().refused_notice.text.is_empty());
    c.app.tap(NbkAction::ReviewNote);
    assert!(c.w().refused.is_none() && !c.w().can_review, "the reason of before is over");
    c.until("the refusal", |c| c.w().refused.is_some());
    c.until("all is done", Case::still);
    c.server.broken.store(false, Ordering::SeqCst);
    c.reviews();
    assert_eq!(c.r().text.as_str(), TEXT);
    let id = c.sends();
    // And so on the page of a higher fee.
    c.app.tap(NbkAction::Faster(id));
    c.until("what it cost", |c| c.app.st.view.nbk_faster.old_fee.is_some() && c.still());
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
    c.server.broken.store(true, Ordering::SeqCst);
    c.app.tap(NbkAction::ReviewNote);
    c.until("the refusal", |c| c.app.st.view.nbk_faster.refused.is_some());
    c.until("all is done", Case::still);
    assert!(c.at() == Route::NbkFaster && c.app.st.view.nbk_faster.can_review);
    c.server.broken.store(false, Ordering::SeqCst);
    c.reviews();
    assert!(matches!(c.r().of, NbkReviewOf::HigherFee { .. }));
}

/// No price, text or name is in what the app prints of these pages.
#[test]
fn nothing_typed_is_in_the_debug_of_the_state() {
    let mut c = writing();
    c.app.st.keys.nbk.write.people = vec![ana(0)];
    c.app.tap(NbkAction::AddContact(1));
    c.types(TEXT);
    c.reviews();
    let said = format!("{:?}", c.app.st.view);
    assert!(!said.contains(TEXT) && !said.contains("Ana"));
    let addresses: Vec<_> = c.r().outputs.iter().map(|output| &output.address).filter(|a| !a.is_empty()).collect();
    assert!(!addresses.is_empty() && addresses.iter().all(|a| !said.contains(a.as_str())));
}

// --- what a server, a loss or a slip can do ---

fn is_used_before(c: &Case) -> bool {
    c.r().warnings.iter().any(|w| matches!(w.why, NbkWarn::AddressUsedBefore { .. }))
}

/// "Both could go through" is asked after a lock too, on the page or away from it, and until a yes
/// was saved. After that it is over.
#[test]
fn a_loss_that_the_owner_was_told_of_is_asked_about_after_a_lock() {
    for on_the_page in [false, true] {
        let mut c = writing();
        c.types(TEXT);
        c.reviews();
        c.server.takes(Takes::NoAnswer { has_it: false });
        let id = c.sends();
        c.back();
        c.does(NbkAction::GiveUp(id.clone()));
        c.does(NbkAction::ToldOfLost(vec![id]));
        assert!(c.lost().is_empty());
        c.server.takes(Takes::Yes);
        let given = c.server.sent().len();
        if on_the_page {
            c.does(NbkAction::WriteNote);
        }
        c.leaves();
        c.comes_back();
        c.unlocks();
        if !on_the_page {
            c.app.tap(NbkAction::Open(0));
            c.does(NbkAction::WriteNote);
        }
        c.types(TEXT);
        c.app.tap(NbkAction::ReviewNote);
        assert_eq!((c.at(), c.w().question.ask), (Route::NbkWrite, NbkAsk::PayAgain), "{on_the_page}");
        c.says(NbkAsk::PayAgain, NbkAnswer::PayAgain);
        c.until("the review", |c| !c.r().id.is_empty());
        // A yes that nothing was sent with is over with the lock.
        c.leaves();
        c.comes_back();
        c.app.tap(NbkAction::Unlock);
        c.app.answer(key(PHRASE));
        c.until("open again", |c| !matches!(c.list().status, NbkStatus::NotReadable { .. }));
        c.app.tap(NbkAction::Open(0));
        c.does(NbkAction::WriteNote);
        c.types(TEXT);
        c.app.tap(NbkAction::ReviewNote);
        assert_eq!(c.w().question.ask, NbkAsk::PayAgain);
        c.says(NbkAsk::PayAgain, NbkAnswer::PayAgain);
        c.until("the review", |c| !c.r().id.is_empty());
        c.sends();
        assert_eq!((c.server.sent().len(), c.s().state), (given + 1, NbkSending::Taken));
        c.back();
        c.does(NbkAction::WriteNote);
        c.types("the next one");
        c.reviews();
        assert!(c.r().warnings.iter().all(|w| w.why != NbkWarn::BothCouldGoThrough));
    }
}

/// The look of the review itself finds the loss: nothing is signed, and the next tap asks.
#[test]
fn a_loss_that_the_review_finds_is_asked_about_first() {
    let mut c = found();
    let signed = c.has_signed();
    c.server.has(signed.clone(), None);
    c.does(NbkAction::Refresh);
    c.does(NbkAction::WriteNote);
    c.types(TEXT);
    c.until("ready", |c| c.w().can_review);
    c.server.lacks(&signed);
    let other = own_note(&c.server);
    c.server.has(other, Some(101));
    c.app.tap(NbkAction::ReviewNote);
    c.until("the refusal", |c| c.w().refused.is_some() && c.still());
    assert_eq!(c.w().refused, Some(NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold }));
    assert_eq!((c.taken(), c.lost().len()), (0, 1));
    c.app.tap(NbkAction::ReviewNote);
    assert_eq!((c.w().question.ask, c.w().refused.clone()), (NbkAsk::PayAgain, None));
}

/// The page did not know of a loss that is in the book: the worker signs nothing without the yes.
#[test]
fn a_worker_signs_nothing_beside_a_loss_without_the_yes() {
    let mut c = found();
    let signed = c.has_signed();
    c.does(NbkAction::GiveUp(txid(&signed)));
    c.does(NbkAction::ToldOfLost(vec![txid(&signed)]));
    c.does(NbkAction::WriteNote);
    c.types(TEXT);
    let told = std::mem::take(&mut c.app.st.keys.nbk.rows.get_mut(&0).unwrap().facts.told_lost);
    assert_eq!(told.len(), 1);
    c.app.tap(NbkAction::ReviewNote);
    c.until("the refusal", |c| c.w().refused.is_some() && c.still());
    assert_eq!(c.w().refused, Some(NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold }));
    assert_eq!((c.at(), c.taken()), (Route::NbkWrite, 0));
    c.app.tap(NbkAction::ReviewNote);
    assert_eq!(c.w().question.ask, NbkAsk::PayAgain);
}

/// A tap that is late names another turn. What the owner looks at now is still there.
#[test]
fn a_send_of_another_turn_leaves_the_bytes_of_this_one() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    let (id, open) = (c.r().id.clone(), c.open());
    let net = open_client(&c.server.url, Network::Regtest, None).unwrap();
    let watch = |_: &[&Notebook]| Ok(());
    let server = super::super::super::nbk_work::Server { net: &net, watch: &watch, searches: &|| false, height: &|| None, searched_whole: &|_| Ok(true), no_index: &|| None, own_node: false, chosen: false };
    let sending = || c.app.st.keys.nbk.sendings.starts(&c.app.st.poster);
    open.send(&server, 0, 0, &id, None, sending());
    open.send(&server, 0, u64::MAX, &id, None, sending());
    drop(open);
    c.step();
    assert!(c.server.sent().is_empty() && c.r().can_send);
    assert_eq!(c.sends(), id);
    assert_eq!((c.server.sent().len(), c.s().state), (1, NbkSending::Taken));
}

/// As long as the server has not answered, it is not known whether that one went.
#[test]
fn nothing_is_reviewed_while_another_one_is_sent() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.server.holds(Some(POSTED));
    let id = c.r().id.clone();
    c.app.tap(NbkAction::Send(id.clone()));
    c.until("it is given to the server", |c| c.server.asked_for(POSTED) == 1);
    c.back();
    c.app.tap(NbkAction::WriteNote);
    c.types("another one");
    assert_eq!(c.w().refused, Some(NbkRefused::NotebookWaits { why: NbkWhy::EarlierNotSure }));
    c.app.tap(NbkAction::ReviewNote);
    assert!(c.at() == Route::NbkWrite && !c.w().can_review && c.w().review_button != "Preparing…");
    c.server.holds(None);
    c.until("it can be written", |c| c.w().can_review && c.still());
    c.reviews();
    assert_eq!((c.server.sent().len(), c.r().text.as_str()), (1, "another one"));
}

/// A server can name any fee. From 500 sat/vB on nothing goes out without a yes to it.
#[test]
fn a_high_fee_of_the_server_needs_a_yes() {
    let c = opened();
    let mut coin = payment(0);
    coin.output[0].value = bitcoin::Amount::from_sat(2_000_000);
    *c.server.chain.lock().unwrap() = vec![(coin, Some(100))];
    c.server.names_a_fee_of(600);
    let mut c = finds(c);
    c.does(NbkAction::WriteNote);
    c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
    c.types(TEXT);
    let asks = |c: &mut Case, ask: NbkAsk| {
        let r = c.r().clone();
        assert_eq!((r.question.ask, r.can_send, r.refused), (ask, false, None));
        let given = c.server.asked_for(POSTED);
        c.app.tap(NbkAction::Send(r.id));
        c.quiet();
        assert_eq!((c.at(), c.server.asked_for(POSTED)), (Route::NbkReview, given));
    };
    c.reviews();
    asks(&mut c, NbkAsk::FirstPublicNote);
    c.says(NbkAsk::HighFee, NbkAnswer::Understood);
    asks(&mut c, NbkAsk::FirstPublicNote);
    c.says(NbkAsk::FirstPublicNote, NbkAnswer::Understood);
    asks(&mut c, NbkAsk::HighFee);
    c.says(NbkAsk::HighFee, NbkAnswer::NotNow);
    assert_eq!(c.at(), Route::NbkWrite);
    c.reviews();
    asks(&mut c, NbkAsk::HighFee);
    c.says(NbkAsk::HighFee, NbkAnswer::Understood);
    c.server.takes(Takes::NoAnswer { has_it: false });
    let id = c.sends();
    let given = c.server.sent().len();
    // "Send again" takes the fee of the server, and so does a higher one.
    c.server.takes(Takes::Yes);
    c.app.tap(NbkAction::SendAgain(id));
    c.until("the review", |c| !c.r().id.is_empty());
    asks(&mut c, NbkAsk::HighFee);
    c.says(NbkAsk::HighFee, NbkAnswer::Understood);
    let id = c.sends();
    c.server.names_a_fee_of(900);
    c.app.tap(NbkAction::Faster(id));
    c.until("what it cost", |c| c.app.st.view.nbk_faster.old_fee.is_some() && c.still());
    c.reviews();
    asks(&mut c, NbkAsk::HighFee);
    c.says(NbkAsk::HighFee, NbkAnswer::Understood);
    c.sends();
    assert_eq!(c.server.sent().len(), given + 2);
}

/// The worker sends nothing for a page that forgot to ask: the book wants the yes to these bytes.
#[test]
fn a_high_fee_without_the_yes_is_not_sent_by_the_worker() {
    let c = opened();
    let mut coin = payment(0);
    coin.output[0].value = bitcoin::Amount::from_sat(2_000_000);
    *c.server.chain.lock().unwrap() = vec![(coin, Some(100))];
    c.server.names_a_fee_of(600);
    let mut c = finds(c);
    c.does(NbkAction::WriteNote);
    c.types(TEXT);
    c.reviews();
    assert_eq!(c.r().question.ask, NbkAsk::HighFee);
    let id = c.r().id.clone();
    let review = &mut c.app.st.view.nbk_review;
    review.question = NbkQuestion::default();
    review.can_send = true;
    c.app.tap(NbkAction::Send(id));
    c.until("the refusal", |c| c.r().refused.is_some());
    assert_eq!((c.server.asked_for(POSTED), c.taken()), (0, 0));
    assert!(c.page().waiting.is_empty() && c.at() == Route::NbkReview);
}

/// The lost one is there after all, and the owner has said yes to paying beside it. It may be the
/// same payment, so nothing is signed, and they look again.
#[test]
fn a_yes_about_a_loss_that_is_none_any_more_signs_nothing() {
    let mut c = found();
    let signed = c.has_signed();
    c.does(NbkAction::GiveUp(txid(&signed)));
    c.does(NbkAction::ToldOfLost(vec![txid(&signed)]));
    c.does(NbkAction::WriteNote);
    c.types(TEXT);
    c.until("ready", |c| c.w().can_review && c.still());
    c.app.tap(NbkAction::ReviewNote);
    assert_eq!(c.w().question.ask, NbkAsk::PayAgain);
    c.server.has(signed, None);
    c.says(NbkAsk::PayAgain, NbkAnswer::PayAgain);
    c.until("the refusal", |c| c.w().refused.is_some() && c.still());
    assert_eq!((c.w().refused.clone(), c.at(), c.taken()), (Some(NbkRefused::LookAgain), Route::NbkWrite, 0));
}

/// Ana's new card has to be compared. The page does not go public because of that.
#[test]
fn a_card_that_has_to_be_compared_makes_nothing_public() {
    let mut c = writing();
    c.app.st.keys.nbk.write.people = vec![Person { to_compare: true, ..ana(0) }];
    c.app.tap(NbkAction::AddContact(1));
    c.types(TEXT);
    let w = c.w().clone();
    assert_eq!((w.readers, w.question.ask, w.can_review), (NbkReaders::Contacts, NbkAsk::Nothing, false));
    assert_eq!(w.refused, Some(NbkRefused::NoContactCard { recipient: 0 }));
    assert!(w.review_button == "Review private note" && w.refused_notice.text.contains("compared Ana"), "{:?}", w.refused_notice);
    // Without a new one there is nothing to compare, and it says so everywhere.
    c.app.st.keys.nbk.write.people[0].to_ask = true;
    c.types("Another text");
    let ask = c.w().clone();
    assert_eq!((ask.recipients[0].card_text.as_str(), ask.recipients[0].card), ("Ask for their new card · no private note yet", NbkHasCard::HasToBeCompared));
    assert_eq!((ask.refused_short.as_str(), ask.private_off.as_str()), ("Ask for Ana’s new card · no private note yet", "Ask for Ana’s new card · no private note yet"));
    assert!(!format!("{:?}{:?}", ask.refused_notice.title, ask.refused_notice.text).contains("ompare") && !ask.can_review);
    c.app.st.keys.nbk.write.people[0].to_ask = false;
    c.types(TEXT);
    c.does(NbkAction::ReviewNote);
    assert_eq!((c.at(), c.taken()), (Route::NbkWrite, 0));
    // Compared: it can go, sealed for that card.
    c.app.st.keys.nbk.write.people[0].to_compare = false;
    c.app.tap(NbkAction::FeeRate(2_000));
    c.reviews();
    assert!(matches!(c.r().what, NbkWhat::ToContacts { recipients: 1, .. }));
    c.back();
    // Public only when the owner says it.
    let people = &mut c.app.st.keys.nbk.write.people;
    (people[0].to_compare, people[0].to_ask) = (true, true);
    c.app.tap(NbkAction::SetReaders(NbkReaders::Everyone));
    assert_eq!(c.w().readers_detail, "You need Ana’s new contact card, so a private note is not possible yet.");
    c.reviews();
    assert!(matches!(c.r().what, NbkWhat::Public { .. }));
}

/// The server refuses the higher fee and keeps the version before. The page says that this one did
/// not go, and "Send again" gets out of it.
#[test]
fn a_higher_fee_that_was_refused_can_go_again() {
    for how in [Takes::Refuses, Takes::NoAnswer { has_it: false }] {
        let mut c = writing();
        c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
        c.types(TEXT);
        c.reviews();
        c.says(NbkAsk::FirstPublicNote, NbkAnswer::Understood);
        let old = c.sends();
        let faster = |c: &mut Case, id: &str| {
            c.app.tap(NbkAction::Faster(id.into()));
            c.until("what it cost", |c| c.app.st.view.nbk_faster.old_fee.is_some() && c.still());
            c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
            c.reviews();
            assert!(!is_used_before(c), "it is the same address of the same note");
        };
        faster(&mut c, &old);
        c.server.takes(how);
        let new = c.sends();
        c.does(NbkAction::Refresh);
        let given = c.server.sent().len();
        let state = if how == Takes::Refuses { NbkSending::ServerRefused } else { NbkSending::NotSure };
        assert_eq!((c.s().state, c.s().again_button.as_str(), c.s().faster_button.as_str()), (state, "Send again", ""));
        let of = |c: &Case, id: &str| {
            let waiting = c.page().waiting.iter().find(|w| w.id == id).unwrap();
            (waiting.sent, waiting.offer, waiting.give_up)
        };
        assert!(of(&c, &old).0 && of(&c, &old).1 != NbkOffer::SendAgain);
        assert_eq!(of(&c, &new), (false, NbkOffer::SendAgain, NbkGiveUp::NotOffered));
        c.app.tap(NbkAction::SendAgain(old.clone()));
        assert_eq!(c.at(), Route::NbkSent);

        c.app.tap(NbkAction::SendAgain(new.clone()));
        c.until("the review", |c| !c.r().id.is_empty());
        let r = c.r().clone();
        assert!(!is_used_before(&c) && r.of == NbkReviewOf::SendAgain { id: new.clone() });
        assert_eq!(r.costs.stays, Some(24_300 - r.costs.fee.unwrap() - 294), "{r:?}");
        c.server.takes(Takes::Yes);
        let third = c.sends();
        let sent = c.server.sent();
        assert!(sent.len() == given + 1 && sent.iter().all(|tx| inputs(tx) == inputs(&sent[0])));
        assert_eq!(c.s().state, NbkSending::Taken);
        // Nothing holds the notebook up any more, and the newest one can be raised once more.
        assert!(c.page().waiting.iter().all(|w| w.sent), "{:?}", c.page().waiting);
        c.server.names_a_fee_of(20);
        faster(&mut c, &third);
        c.sends();
        assert_eq!((c.s().state, c.page().notes.iter().filter(|note| note.text == TEXT).count()), (NbkSending::Taken, 1));
        // A second note to that address does say so.
        c.back();
        c.server.names_a_fee_of(2);
        c.does(NbkAction::WriteNote);
        c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
        c.types("another one");
        c.reviews();
        assert!(is_used_before(&c));
    }
}

/// The server hides the coin of the note between the two sends: nothing is signed for it, and the
/// note waits as before.
#[test]
fn a_server_that_hides_the_coin_gets_no_second_version() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    c.server.takes(Takes::NoAnswer { has_it: false });
    let id = c.sends();
    c.server.takes(Takes::Yes);
    let given = (c.server.asked_for(POSTED), c.taken());
    let coins = std::mem::take(&mut *c.server.chain.lock().unwrap());
    c.app.tap(NbkAction::SendAgain(id.clone()));
    c.until("the refusal", |c| c.r().refused.is_some() && c.still());
    assert!(!c.r().can_send && c.r().refused != Some(NbkRefused::ProgramError), "{:?}", c.r().refused);
    assert_eq!((c.server.asked_for(POSTED), c.taken()), given);
    c.back();
    assert!(c.page().waiting.iter().any(|w| w.id == id && w.offer == NbkOffer::SendAgain));
    *c.server.chain.lock().unwrap() = coins;
    c.app.tap(NbkAction::SendAgain(id));
    c.until("the review", |c| !c.r().id.is_empty());
    c.sends();
    assert_eq!(c.s().state, NbkSending::Taken);
}

// --- where writing meets what a lock and an absence are ---

/// A send has the vault while it writes the book, and the lock does not wait for that. The keys and
/// what else was signed go when the write ends; nothing is saved and nothing goes out.
#[test]
fn a_lock_while_a_send_has_the_vault_leaves_no_key() {
    for erase in [false, true] {
        let mut c = writing();
        c.types(TEXT);
        c.reviews();
        let (id, open, files) = (c.r().id.clone(), c.open(), c.files());
        assert_eq!(open.kept(), Some(1));
        let disk = hold_disk();
        c.app.tap(NbkAction::Send(id));
        c.until("it waits for the disk", |_| open.waits_for_the_disk());
        c.leaves();
        assert_eq!(open.kept(), None, "the lock waited");
        drop(disk);
        c.until("the write ends, and no key is left", |_| open.kept() == Some(0));
        if erase {
            c.erases();
        }
        let last = Arc::downgrade(&open);
        drop(open);
        c.until("no worker has the keys", |_| last.upgrade().is_none());
        assert_eq!((c.server.asked_for(POSTED), c.files()), (0, if erase { BTreeMap::new() } else { files }));
    }
}

/// The same after the save: the look at the end of a send takes the vault again, and not after a lock.
#[test]
fn a_lock_after_the_save_leaves_no_key_with_the_send() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    let open = c.open();
    c.server.holds(Some(POSTED));
    c.app.tap(NbkAction::Send(c.r().id.clone()));
    c.until("it is given to the server", |c| c.server.asked_for(POSTED) == 1);
    assert_eq!(open.kept(), Some(1));
    c.leaves();
    assert_eq!(open.kept(), Some(0), "the send has only the bytes");
    c.server.holds(None);
    let last = Arc::downgrade(&open);
    drop(open);
    c.until("no worker has the keys", |_| last.upgrade().is_none());
}

/// A note was lost to the own card, and the owner was told. Then the card is gone from the chain and
/// is let go. The note may still arrive, now more than before: the next one asks, also after a lock.
#[test]
fn a_told_loss_is_asked_about_after_what_ended_it_was_let_go() {
    let mut c = found();
    let signed = c.has_signed();
    let card = own_card(&c.server, app_core::notebook_cards::RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.does(NbkAction::Refresh);
    assert_eq!(c.lost(), [(txid(&signed), NbkWhyLost::CoinSpent { confirmations: 10 })]);
    c.does(NbkAction::ToldOfLost(vec![txid(&signed)]));
    c.server.lacks(&card);
    c.does(NbkAction::SearchAgain(0));
    let missing = c.page().missing.clone();
    assert_eq!(missing.steps, [txid(&card)]);
    let keys: Vec<_> = missing.cards.into_iter().map(|card| card.key).collect();
    c.does(NbkAction::LetGoMissing(missing.steps, keys.clone()));
    c.does(NbkAction::ToldOfCards(keys));
    assert!(c.page().missing == NbkMissing::default() && c.lost().is_empty() && c.page().waiting.is_empty());
    for locked in [false, true] {
        if locked {
            c.leaves();
            c.comes_back();
            c.unlocks();
            c.app.tap(NbkAction::Open(0));
        }
        c.does(NbkAction::WriteNote);
        c.types(TEXT);
        c.app.tap(NbkAction::ReviewNote);
        assert_eq!((c.at(), c.w().question.ask), (Route::NbkWrite, NbkAsk::PayAgain), "{locked}");
        c.says(NbkAsk::PayAgain, NbkAnswer::NotNow);
        c.back();
    }
    c.does(NbkAction::WriteNote);
    c.types(TEXT);
    c.app.tap(NbkAction::ReviewNote);
    c.says(NbkAsk::PayAgain, NbkAnswer::PayAgain);
    c.until("the review", |c| !c.r().id.is_empty());
    c.sends();
    assert_eq!((c.s().state, c.server.sent().len()), (NbkSending::Taken, 1));
}

/// The server refused the higher fee, and later it cannot say any more what it has: that shows no
/// absence of the older one. The new one is still not sent, is not given up, and goes again.
#[test]
fn a_higher_fee_that_was_refused_is_not_sent_for_a_server_that_cannot_say() {
    let mut c = writing();
    c.types(TEXT);
    c.reviews();
    let old = c.sends();
    c.app.tap(NbkAction::Faster(old.clone()));
    c.until("what it cost", |c| c.app.st.view.nbk_faster.old_fee.is_some() && c.still());
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
    c.reviews();
    c.server.takes(Takes::Refuses);
    let new = c.sends();
    let first = c.server.sent()[0].clone();
    c.server.is_blind(true);
    c.server.hides(Some(&first));
    c.does(NbkAction::SearchAgain(0));
    let of = |c: &Case, id: &str| c.page().waiting.iter().find(|w| w.id == id).map(|w| (w.sent, w.offer, w.give_up)).unwrap();
    assert_eq!(of(&c, &new), (false, NbkOffer::SendAgain, NbkGiveUp::NotOffered), "{:?}", c.page().waiting);
    assert_eq!((c.s().state, c.s().again_button.as_str()), (NbkSending::ServerRefused, "Send again"));
    c.does(NbkAction::GiveUp(new.clone()));
    assert!(c.lost().is_empty());
    c.server.takes(Takes::Yes);
    c.app.tap(NbkAction::SendAgain(new));
    c.until("the review", |c| !c.r().id.is_empty());
    c.server.is_blind(false);
    c.server.hides(None);
    c.sends();
    assert_eq!(c.s().state, NbkSending::Taken);
    let sent = c.server.sent();
    assert!(sent.iter().all(|tx| inputs(tx) == inputs(&first)));
}

/// A payment from another coin was lost, and the owner was told. "Speed up" and "Send again" pay
/// nobody anew: neither asks, both go out, and the next new note asks all the same.
#[test]
fn a_loss_beside_it_asks_nothing_of_a_higher_fee_and_of_the_same_note_again() {
    let c = opened();
    c.server.has(payment_to(0, 3), Some(100)); // not of a mailbox, so a payment can take it
    let mut c = finds(c);
    c.does(NbkAction::WriteNote);
    c.app.tap(NbkAction::AddAddress(stranger(7).as_str().into()));
    c.types(TEXT);
    c.reviews();
    c.says(NbkAsk::FirstPublicNote, NbkAnswer::Understood);
    let old = c.sends();
    let net = open_client(&c.server.url, Network::Regtest, None).unwrap();
    let to = app_core::notebook_confirm::Paid { script: [&[0, 20][..], &[9; 20]].concat(), sats: 5_000 };
    let lost: bitcoin::Transaction = bitcoin::consensus::deserialize(&c.open().signs_a_payment(&net, 0, &to)).unwrap();
    c.does(NbkAction::Refresh);
    c.does(NbkAction::GiveUp(txid(&lost)));
    c.does(NbkAction::ToldOfLost(vec![txid(&lost)]));
    let is_told = |c: &Case| c.app.st.keys.nbk.rows[&0].facts.told_lost.len() == 1 && c.lost().is_empty();
    assert!(is_told(&c));
    let asks_nothing = |c: &Case| {
        assert!(c.r().question.ask == NbkAsk::Nothing && c.r().can_send);
        assert!(c.r().warnings.iter().all(|w| w.why != NbkWarn::BothCouldGoThrough));
    };

    c.app.tap(NbkAction::Faster(old.clone()));
    c.until("what it cost", |c| c.app.st.view.nbk_faster.old_fee.is_some() && c.still());
    c.app.tap(NbkAction::FeeSpeed(NbkFeeSpeed::Fast));
    c.reviews();
    asks_nothing(&c);
    c.server.takes(Takes::NoAnswer { has_it: false });
    let higher = c.sends();
    c.does(NbkAction::Refresh);
    assert!(is_told(&c));
    c.app.tap(NbkAction::SendAgain(higher));
    c.until("the review", |c| !c.r().id.is_empty() && c.still());
    asks_nothing(&c);
    c.server.takes(Takes::Yes);
    c.sends();
    let sent = c.server.sent();
    assert!(c.s().state == NbkSending::Taken && inputs(&sent[0]) == inputs(sent.last().unwrap()));
    assert!(inputs(&lost).iter().all(|coin| !inputs(&sent[0]).contains(coin) && sent.iter().all(|tx| coin.txid != tx.compute_txid())));

    c.back();
    assert!(is_told(&c));
    c.does(NbkAction::WriteNote);
    c.types("another one");
    c.app.tap(NbkAction::ReviewNote);
    assert_eq!(c.w().question.ask, NbkAsk::PayAgain);
}
