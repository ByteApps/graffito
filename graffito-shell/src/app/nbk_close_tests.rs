//! Closing a notebook, the sats that came with notes and the bitcoin of all notebooks, driven by the
//! actions of the client against the server of `nbk_tests.rs`. What a page says is compared with the
//! bytes that the server got.

use super::*;

const POSTED: &str = "/tx";
/// What everybody else pays here.
const HAS: u64 = 24_300;

/// An address of nobody here.
fn stranger(n: u8) -> (String, bitcoin::ScriptBuf) {
    let script = bitcoin::ScriptBuf::from_bytes([&[0, 20][..], &[n; 20]].concat());
    (bitcoin::Address::from_script(&script, bitcoin::Network::Regtest).unwrap().to_string(), script)
}

fn spk(number: u32, index: u32) -> bitcoin::ScriptBuf {
    notebook(number).address(0, index).unwrap().spk.into()
}

fn mailbox(number: u32) -> bitcoin::ScriptBuf {
    notebook(number).mailbox(0).unwrap().spk.into()
}

/// A payment by somebody else. `n` makes it another one.
fn pays(n: u8, to: bitcoin::ScriptBuf, sats: u64) -> bitcoin::Transaction {
    let mut tx = payment_to(0, 1);
    tx.input[0].previous_output.txid = bitcoin::Txid::from_byte_array([100 + n; 32]);
    tx.output[0] = bitcoin::TxOut { value: bitcoin::Amount::from_sat(sats), script_pubkey: to };
    tx
}

fn id_of(tx: &bitcoin::Transaction) -> String {
    tx.compute_txid().to_string()
}

/// The outputs that have sats. An end also has one with data, which closes the chain of notes.
fn pays_whom(tx: &bitcoin::Transaction) -> Vec<&bitcoin::ScriptBuf> {
    tx.output.iter().filter(|output| output.value.to_sat() > 0).map(|output| &output.script_pubkey).collect()
}

fn paid_out(tx: &bitcoin::Transaction) -> u64 {
    tx.output.iter().map(|output| output.value.to_sat()).sum()
}

/// The page says no reason, no question, and nothing that was signed.
fn nothing_was_done(c: &Case) {
    assert_eq!((c.server.asked_for(POSTED), c.server.sent().len(), c.open().pending_change(0)), (0, 0, 0));
    assert_eq!(*c.app.st.view.nbk_step_review, NbkStepReviewView::default());
}

impl Case {
    fn cl(&self) -> &NbkCloseView {
        &self.app.st.view.nbk_close
    }

    fn re(&self) -> &NbkReceivedSatsView {
        &self.app.st.view.nbk_received_sats
    }

    fn all(&self) -> &NbkBitcoinView {
        &self.app.st.view.nbk_bitcoin
    }

    fn on(&self) -> Route {
        self.app.st.view.ui.screen
    }

    fn step_review(&self) -> &NbkStepReviewView {
        &self.app.st.view.nbk_step_review
    }

    /// "Close notebook" on the page of the notebook, and an address.
    fn closes_to(&mut self, address: &str) {
        self.does(NbkAction::CloseNotebook);
        assert_eq!(self.on(), Route::NbkClose);
        self.does(NbkAction::CloseToAddress(address.into()));
    }

    fn opens_received(&mut self) {
        self.does(NbkAction::CardSettings);
        self.does(NbkAction::ReceivedSats);
        assert_eq!(self.on(), Route::NbkReceivedSats);
    }

    fn makes(&mut self, a: NbkAction) {
        self.app.tap(a);
        self.until("the review", |c| c.on() == Route::NbkStepReview && c.still());
    }

    fn sends_it(&mut self) -> bitcoin::Transaction {
        let id = self.step_review().review.id.clone();
        self.app.tap(NbkAction::SendStep(id.clone()));
        self.until("an answer", |c| c.app.st.view.nbk_sent.state != NbkSending::Sending);
        self.until("the book", |c| c.app.st.keys.nbk.rows.values().any(|row| row.facts.page.waiting.iter().any(|w| w.id == id)));
        self.quiet();
        self.until("all is done", Case::still);
        let sent = self.server.sent().last().unwrap().clone();
        assert_eq!(id_of(&sent), id, "the reviewed one, and no other");
        sent
    }

    fn answers(&mut self, ask: NbkAsk, answer: NbkAnswer) {
        self.app.tap(NbkAction::Answer(String::new(), ask, answer));
    }

    /// Something that never arrived, and may still.
    fn loses_one(&mut self) {
        let signed = id_of(&self.has_signed());
        self.does(NbkAction::GiveUp(signed.clone()));
        self.does(NbkAction::ToldOfLost(vec![signed]));
    }
}

/// Notebook 0 with one coin of `sats`, and what else the chain has.
fn with(sats: u64, more: Vec<(bitcoin::Transaction, Option<u64>)>) -> Case {
    let c = opened();
    let mut chain = vec![(pays(0, spk(0, 1), sats), Some(100))];
    chain.extend(more);
    *c.server.chain.lock().unwrap() = chain;
    finds(c)
}

/// Notebooks 0 and 1, each with bitcoin. The page of notebook 0 is open.
fn two() -> Case {
    with(HAS, vec![(pays(1, spk(1, 1), 5_000), Some(101))])
}

// --- closing ---

/// Before the review everything is what the engine expects, and no byte is signed for it. The review
/// and what the server gets are the same transaction.
#[test]
fn a_notebook_is_closed_to_an_address() {
    let mut c = with(HAS, vec![(pays(1, spk(0, 3), 100), Some(101)), (pays(2, spk(0, 4), 100), Some(101))]);
    c.does(NbkAction::CloseNotebook);
    let page = c.cl().clone();
    assert_eq!((page.can_review, page.refused, page.fee, page.arrives), (false, Some(NbkRefused::NobodyChosen), None, None));
    assert_eq!(page.in_notebook, c.page().sats);
    assert!(page.arriving_text.contains("stays in this notebook"), "{}", page.arriving_text);

    let (address, script) = stranger(7);
    c.does(NbkAction::CloseToAddress(address.as_str().into()));
    let page = c.cl().clone();
    assert_eq!((page.can_review, page.refused.clone(), page.to), (true, None, NbkCloseTo::Address), "{:?}", page.refused);
    assert!(page.lines.iter().filter(|line| line.sum != NbkSum::InNotebook).all(|line| line.amount.starts_with("about ")), "{:?}", page.lines);
    assert_eq!((page.stays.sats, page.stays.coins.len()), (200, 2));
    assert!(page.stays.coins.iter().all(|coin| coin.why == NbkWhyStays::TooSmall) && !page.stays_detail.is_empty());
    nothing_was_done(&c);

    c.makes(NbkAction::ReviewClose);
    let review = c.step_review().clone();
    assert_eq!((c.server.asked_for(POSTED), review.review.what), (0, NbkWhat::End));
    let sent = c.sends_it();
    assert_eq!((pays_whom(&sent), sent.input.len()), (vec![&script], 1));
    let (arrives, fee) = (paid_out(&sent), HAS - paid_out(&sent));
    assert_eq!((review.arrives, review.review.costs.fee), (Some(arrives), Some(fee)));
    assert_eq!((review.review.costs.to_recipients, review.review.costs.total), (Some(arrives), Some(HAS)));
    assert_eq!((review.review.costs.stays, review.review.stays.sats), (Some(200), 200));
    assert_eq!((page.arrives, page.fee), (Some(arrives), Some(fee)), "the estimate was right");

    // Book, keys and notes are still there, and the list has it.
    c.server.has(sent, Some(102));
    c.goes_home();
    c.does(NbkAction::Refresh);
    assert!(c.page().waiting.is_empty() && !c.page().notes.is_empty());
    assert!(c.files().keys().any(|name| name.starts_with("nbk-book")));
    assert!(c.list().rows.iter().chain(&c.list().archived).any(|row| row.number == 0));
}

impl Case {
    /// Back as often as it takes to the page of the notebook.
    fn goes_home(&mut self) {
        for _ in 0..4 {
            if self.on() != Route::NbkNotebook {
                self.app.tap(UiAction::NavBack);
            }
        }
        assert_eq!(self.on(), Route::NbkNotebook);
    }
}

/// Another notebook gets it on the address that it shows, never on its contact card.
#[test]
fn a_notebook_is_closed_to_another_one() {
    let mut c = two();
    c.does(NbkAction::CloseNotebook);
    assert_eq!(c.cl().notebooks.iter().map(|to| to.number).collect::<Vec<_>>(), [1]);
    for other in [0, 7] {
        c.does(NbkAction::CloseToNotebook(other));
        assert_eq!((c.cl().to, c.cl().can_review), (NbkCloseTo::NotChosen, false), "{other}");
    }
    c.does(NbkAction::CloseToNotebook(1));
    assert!(c.cl().can_review, "{:?}", c.cl().refused);
    nothing_was_done(&c);
    c.makes(NbkAction::ReviewClose);
    let review = c.step_review().clone();
    // Only its page asks for another one: these leave the bytes that the owner looks at.
    c.does(NbkAction::ReviewClose);
    c.does(NbkAction::MoveReceived);
    assert_eq!((c.on(), c.step_review() == &review), (Route::NbkStepReview, true));
    let sent = c.sends_it();
    // Address 1 was paid, so it shows the next one.
    assert_eq!(pays_whom(&sent), [&spk(1, 3)]);
    assert_ne!(pays_whom(&sent), [&mailbox(1)]);
    assert_eq!((review.arrives, review.review.costs.to_recipients), (Some(paid_out(&sent)), Some(0)), "nobody else gets it");
}

#[test]
fn an_address_that_cannot_be_used_is_refused() {
    let mut c = two();
    let address = |script: &bitcoin::ScriptBuf, network| bitcoin::Address::from_script(script, network).unwrap().to_string();
    let elsewhere = address(&stranger(7).1, bitcoin::Network::Bitcoin);
    let (own, later) = (address(&spk(0, 1), bitcoin::Network::Regtest), address(&spk(0, 3), bitcoin::Network::Regtest));
    let (box_here, box_there) = (address(&mailbox(0), bitcoin::Network::Regtest), address(&mailbox(1), bitcoin::Network::Regtest));
    c.does(NbkAction::CloseNotebook);
    for text in ["no address", &elsewhere, &own, &later, &box_here, &box_there] {
        c.does(NbkAction::CloseToAddress(text.into()));
        assert_eq!((c.cl().refused.clone(), c.cl().can_review), (Some(NbkRefused::Recipients), false), "{text}");
        assert_eq!(c.cl().address.as_str(), text);
        c.does(NbkAction::ReviewClose);
        assert_eq!(c.on(), Route::NbkClose);
        nothing_was_done(&c);
    }
    // An address of another notebook that is no mailbox is fine.
    c.does(NbkAction::CloseToAddress(address(&spk(1, 3), bitcoin::Network::Regtest).as_str().into()));
    assert!(c.cl().can_review);
}

/// The worker looks once more by itself: whatever the page let through, nothing is signed for it.
#[test]
fn the_worker_refuses_the_addresses_behind_the_page() {
    let mut c = two();
    c.closes_to(&stranger(7).0);
    for (what, script) in [("own", spk(0, 1)), ("own card", mailbox(0)), ("card of another one", mailbox(1))] {
        c.does(NbkAction::CloseToAddress(stranger(7).0.as_str().into()));
        assert!(c.cl().can_review, "{what}");
        c.app.st.keys.nbk.cards.close_to_for_tests(script.into_bytes());
        c.does(NbkAction::ReviewClose);
        assert_eq!((c.on(), c.cl().refused.clone()), (Route::NbkClose, Some(NbkRefused::Recipients)), "{what}");
        nothing_was_done(&c);
        c.does(NbkAction::CloseToAddress(stranger(8).0.as_str().into()));
    }
}

/// An address that this notebook has paid before is said on the review.
#[test]
fn an_address_that_was_paid_before_is_said() {
    let (address, script) = stranger(7);
    let mut c = with(HAS, vec![]);
    let before = made_elsewhere(&c.server, |writer, _, book| {
        let paid = app_core::notebook_confirm::Paid { script: script.to_bytes(), sats: 3_000 };
        let Ok(end) = app_core::notebook_pay::end(writer, book, &[paid], spk(1, 1).as_bytes(), two_sats()) else { panic!() };
        end.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(before, Some(102));
    c.server.has(pays(3, spk(0, 3), HAS), Some(103));
    c.does(NbkAction::Refresh);
    c.closes_to(&address);
    c.makes(NbkAction::ReviewClose);
    assert!(c.step_review().review.warnings.iter().any(|w| matches!(w.why, NbkWarn::AddressUsedBefore { .. })), "{:?}", c.step_review().review.warnings);
    c.app.tap(UiAction::NavBack);
    c.does(NbkAction::CloseToAddress(stranger(8).0.as_str().into()));
    c.makes(NbkAction::ReviewClose);
    assert!(c.step_review().review.warnings.iter().all(|w| !matches!(w.why, NbkWarn::AddressUsedBefore { .. })));
}

/// Nothing is there to close, or not enough for the fee, or it is not in a block.
#[test]
fn what_cannot_be_closed_now_says_why() {
    let mut c = with(200, vec![]);
    c.closes_to(&stranger(7).0);
    let page = c.cl().clone();
    assert!(!page.can_review && page.refused.is_some() && !page.refused_notice.title.is_empty() && !page.refused_short.is_empty());
    nothing_was_done(&c);
    // It gets some, and the look at the notebook is enough for the page.
    c.server.has(pays(4, spk(0, 3), HAS), Some(102));
    c.does(NbkAction::Refresh);
    assert!(c.cl().can_review, "{:?}", c.cl().refused);
}

/// Bitcoin that is not in a block yet stays, and the page says so.
#[test]
fn what_is_not_in_a_block_stays_behind() {
    // The server is asked whose coins that payment waits on.
    let before = pays(1, stranger(9).1, 9_500);
    let mut waits = pays(2, spk(0, 3), 9_000);
    waits.input[0].previous_output = bitcoin::OutPoint { txid: before.compute_txid(), vout: 0 };
    let mut c = with(HAS, vec![(before, Some(99)), (waits, None)]);
    c.closes_to(&stranger(7).0);
    let page = c.cl().clone();
    assert!(page.can_review, "{:?}", page.refused);
    assert_eq!(page.stays.coins.iter().map(|coin| (coin.sats, coin.why)).collect::<Vec<_>>(), [(9_000, NbkWhyStays::NotInABlock)]);
    assert!(page.stays_detail.contains("not in a block"), "{}", page.stays_detail);
    c.makes(NbkAction::ReviewClose);
    assert_eq!(c.step_review().review.stays.sats, 9_000);
    assert_eq!(c.sends_it().input.len(), 1);
}

/// Bitcoin of a step before that is in no block yet: the end waits for it, and says so.
#[test]
fn closing_waits_for_the_block_of_an_own_step() {
    let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
    c.opens_received();
    c.makes(NbkAction::MoveReceived);
    let step = c.sends_it();
    c.goes_home();
    c.does(NbkAction::Refresh);
    c.closes_to(&stranger(7).0);
    assert_eq!((c.cl().refused.clone(), c.cl().can_review), (Some(NbkRefused::WaitForABlock), false));
    c.does(NbkAction::ReviewClose);
    assert_eq!((c.on(), c.server.sent().len()), (Route::NbkClose, 1));
    c.server.has(step, Some(102));
    c.does(NbkAction::Refresh);
    c.makes(NbkAction::ReviewClose);
    assert_eq!(c.step_review().review.what, NbkWhat::End);
    assert_eq!(pays_whom(&c.sends_it()), [&stranger(7).1]);
}

/// A closed notebook that gets bitcoin is on the page of all bitcoin, also when it was archived.
#[test]
fn a_closed_notebook_that_gets_bitcoin_is_shown() {
    let mut c = two();
    c.closes_to(&stranger(7).0);
    c.makes(NbkAction::ReviewClose);
    let sent = c.sends_it();
    c.server.has(sent, Some(102));
    c.goes_home();
    c.does(NbkAction::Refresh);
    c.does(NbkAction::Archive(0, true));
    c.does(NbkAction::AllBitcoin);
    assert_eq!(c.on(), Route::NbkBitcoin);
    let rows = |c: &Case| c.all().rows.iter().map(|row| (row.number, row.sats, row.archived)).collect::<Vec<_>>();
    assert_eq!((rows(&c), c.all().total), (vec![(0, Some(0), true), (1, Some(5_000), false)], Some(5_000)));
    c.app.tap(UiAction::NavBack);
    c.server.has(pays(5, spk(0, 3), 700), Some(103));
    c.does(NbkAction::AllBitcoin);
    assert_eq!((rows(&c), c.all().total, c.all().not_known), (vec![(0, Some(700), true), (1, Some(5_000), false)], Some(5_700), 0));
}

/// Paying a lost one again is asked before anything is signed, each time.
#[test]
fn a_loss_is_asked_about_before_an_end_is_signed() {
    let mut c = with(2_000_000, vec![]);
    c.loses_one();
    c.server.names_a_fee_of(600);
    let ended = |c: &mut Case, id: &str, answer| c.app.tap(NbkAction::Answer(id.into(), NbkAsk::HighFee, answer));
    c.closes_to(&stranger(7).0);
    let asks = |c: &mut Case| {
        assert!(c.cl().can_review, "{:?}", c.cl().refused);
        c.does(NbkAction::ReviewClose);
        assert_eq!((c.on(), c.cl().pay_again.ask, c.cl().can_review), (Route::NbkClose, NbkAsk::PayAgain, false));
        c.does(NbkAction::ReviewClose);
        nothing_was_done(c);
    };
    asks(&mut c);
    c.answers(NbkAsk::HighFee, NbkAnswer::PayAgain); // to another question
    c.answers(NbkAsk::PayAgain, NbkAnswer::Understood);
    assert_eq!(c.cl().pay_again.ask, NbkAsk::PayAgain);
    c.answers(NbkAsk::PayAgain, NbkAnswer::NotNow);
    c.until("all is done", Case::still);
    nothing_was_done(&c);
    asks(&mut c);
    // Another address is another payment.
    c.does(NbkAction::CloseToAddress(stranger(8).0.as_str().into()));
    assert_eq!(c.cl().pay_again.ask, NbkAsk::Nothing);
    asks(&mut c);
    c.answers(NbkAsk::PayAgain, NbkAnswer::PayAgain);
    c.until("the review", |c| c.on() == Route::NbkStepReview && c.still());
    let page = c.step_review().clone();
    assert!(page.review.warnings.iter().any(|w| w.why == NbkWarn::BothCouldGoThrough));
    assert_eq!((page.review.question.ask, page.can_send), (NbkAsk::HighFee, false));
    c.does(NbkAction::SendStep(page.review.id.clone()));
    assert_eq!((c.on(), c.server.asked_for(POSTED)), (Route::NbkStepReview, 0));
    ended(&mut c, &page.review.id, NbkAnswer::NotNow);
    c.until("the bytes are gone", |c| c.still() && c.open().pending_change(0) == 0);
    assert_eq!(c.on(), Route::NbkClose);
    asks(&mut c);
    c.answers(NbkAsk::PayAgain, NbkAnswer::PayAgain);
    c.until("the review", |c| c.on() == Route::NbkStepReview && c.still());
    let id = c.step_review().review.id.clone();
    ended(&mut c, &id, NbkAnswer::Understood);
    assert_eq!(pays_whom(&c.sends_it()), [&stranger(8).1]);
}

/// Pages that forgot to ask: nothing is signed beside a loss.
#[test]
fn a_loss_that_the_page_does_not_know_is_asked_about() {
    let mut c = with(HAS, vec![]);
    c.loses_one();
    c.closes_to(&stranger(7).0);
    let told = std::mem::take(&mut c.app.st.keys.nbk.rows.get_mut(&0).unwrap().facts.told_lost);
    assert_eq!(told.len(), 1);
    c.does(NbkAction::ReviewClose);
    // The worker refused, and the look that it began with has told the page: it asks now.
    assert_eq!((c.on(), c.cl().pay_again.ask, c.cl().can_review), (Route::NbkClose, NbkAsk::PayAgain, false));
    nothing_was_done(&c);
}

/// The review ends with its page, with another choice, with another server and with a lock.
#[test]
fn a_review_of_an_end_is_dropped_when_it_is_left() {
    let mut c = two();
    c.closes_to(&stranger(7).0);
    c.makes(NbkAction::ReviewClose);
    let first = c.step_review().review.id.clone();
    c.app.tap(UiAction::NavBack);
    assert_eq!((c.on(), c.cl().can_review), (Route::NbkClose, true));
    c.until("the bytes are gone", Case::still);
    c.does(NbkAction::SendStep(first.clone()));
    nothing_was_done(&c);
    // It is being made while the owner chooses another one.
    c.app.tap(NbkAction::ReviewClose);
    assert_eq!((c.cl().can_review, c.cl().review_button.as_str()), (false, "Review"), "that it is made is said beside the button");
    c.app.tap(NbkAction::CloseToNotebook(1));
    c.until("all is done", Case::still);
    assert_eq!((c.on(), c.cl().can_review), (Route::NbkClose, true));
    nothing_was_done(&c);
    // And while the page is left.
    c.app.tap(NbkAction::ReviewClose);
    c.app.tap(UiAction::NavBack);
    c.until("all is done", Case::still);
    assert_eq!((c.on(), *c.cl() == NbkCloseView::default()), (Route::NbkNotebook, true));
    nothing_was_done(&c);
}

/// Another server: the choice stays, the signed bytes do not.
#[test]
fn another_server_ends_the_review_of_an_end() {
    let mut c = two();
    c.closes_to(&stranger(7).0);
    c.makes(NbkAction::ReviewClose);
    let id = c.step_review().review.id.clone();
    let other = Server::start();
    *other.chain.lock().unwrap() = c.server.chain.lock().unwrap().clone();
    c.app.st.node_urls.insert("regtest".into(), other.url.clone());
    c.until("open again", |c| c.on() != Route::NbkStepReview && c.still() && c.cl().can_review);
    assert_eq!((c.on(), c.cl().to, c.cl().address.as_str()), (Route::NbkClose, NbkCloseTo::Address, stranger(7).0.as_str()));
    c.does(NbkAction::SendStep(id));
    assert_eq!((other.asked_for(POSTED), c.open().pending_change(0)), (0, 0));
    nothing_was_done(&c);
    c.makes(NbkAction::ReviewClose);
    c.app.tap(NbkAction::SendStep(c.step_review().review.id.clone()));
    c.until("it is there", |_| other.sent().len() == 1);
    assert!(c.server.sent().is_empty());
}

/// A lock on each page: nothing typed or signed is left, and nobody is asked for a server after it.
#[test]
fn a_lock_ends_closing_on_each_page() {
    let (address, _) = stranger(7);
    for reviewed in [false, true] {
        let mut c = two();
        c.closes_to(&address);
        let typed: &crate::secret::Secret = &c.cl().address; // what is pasted by mistake can be a key
        assert_eq!(typed.as_str(), address);
        assert!(!format!("{:?}", c.app.st.view).contains(&address));
        assert!(!format!("{:?}", NbkAction::CloseToAddress(address.as_str().into())).contains(&address));
        if reviewed {
            c.makes(NbkAction::ReviewClose);
        }
        c.leaves();
        assert!(c.cl().address.is_empty() && !c.cl().can_review && c.app.st.keys.nbk.cards.is_empty());
        assert_eq!(*c.app.st.view.nbk_step_review, NbkStepReviewView::default());
        c.comes_back();
        c.unlocks();
        c.until("all is done", Case::still);
        assert!(c.cl().address.is_empty() && !c.cl().can_review, "{:?}", c.cl());
        c.does(NbkAction::ReviewClose);
        nothing_was_done(&c);
    }
}

/// While the server is asked for the estimate, and gives none.
#[test]
fn without_a_server_there_is_no_estimate_and_it_can_be_tried_again() {
    let mut c = two();
    c.server.broken.store(true, Ordering::SeqCst);
    c.closes_to(&stranger(7).0);
    assert!(c.cl().refused.is_some(), "{:?}", c.cl());
    assert_eq!((c.cl().fee, c.cl().arrives), (None, None));
    nothing_was_done(&c);
    c.server.broken.store(false, Ordering::SeqCst);
    c.does(NbkAction::Refresh);
    c.until("the estimate", |c| c.cl().can_review && c.cl().fee.is_some());
}

/// The server says nothing: the end waits, and is never made a second time by itself.
#[test]
fn an_end_without_an_answer_offers_no_second_one() {
    for (how_said, how) in [("no answer", Takes::NoAnswer { has_it: false }), ("refused", Takes::Refuses)] {
        let mut c = two();
        c.closes_to(&stranger(7).0);
        c.makes(NbkAction::ReviewClose);
        c.server.takes(how);
        let id = c.step_review().review.id.clone();
        c.app.tap(NbkAction::SendStep(id.clone()));
        c.until("an answer", |c| !matches!(c.app.st.view.nbk_sent.state, NbkSending::Sending | NbkSending::Nothing));
        c.quiet();
        c.until("all is done", Case::still);
        let sent = &c.app.st.view.nbk_sent;
        assert!(sent.again_button.is_empty(), "{sent:?}");
        c.goes_home();
        c.does(NbkAction::Refresh);
        let waiting = c.page().waiting.clone();
        assert!(waiting.iter().all(|w| w.offer != NbkOffer::SendAgain), "{waiting:?}");
        c.does(NbkAction::CloseNotebook);
        c.does(NbkAction::CloseToAddress(stranger(8).0.as_str().into()));
        let before = c.server.asked_for(POSTED);
        c.does(NbkAction::ReviewClose);
        assert_eq!((c.on(), c.server.asked_for(POSTED)), (Route::NbkClose, before));
        // The way on: the server does not have it, so it is given up, and a new end asks first.
        c.goes_home();
        c.does(NbkAction::GiveUp(id.clone()));
        assert!(c.page().waiting.is_empty() && c.page().lost.iter().any(|lost| lost.id == id), "{how_said}");
        c.closes_to(&stranger(8).0);
        assert!(c.cl().can_review, "{how_said}: {:?}", c.cl().refused);
        c.does(NbkAction::ReviewClose);
        assert_eq!(c.cl().pay_again.ask, NbkAsk::PayAgain);
        c.server.takes(Takes::Yes);
        c.answers(NbkAsk::PayAgain, NbkAnswer::PayAgain);
        c.until("the review", |c| c.on() == Route::NbkStepReview && c.still());
        assert_eq!(pays_whom(&c.sends_it()), [&stranger(8).1]);
    }
}

/// As for a note: an end is given up, and another one paid beside it, only after a server that has every
/// block that was named before. One that another server named for a payment counts too, over a lock.
#[test]
fn an_end_is_not_given_up_at_a_server_that_is_behind() {
    let mut c = two();
    c.closes_to(&stranger(7).0);
    c.makes(NbkAction::ReviewClose);
    c.server.takes(Takes::NoAnswer { has_it: false });
    let id = c.step_review().review.id.clone();
    c.app.tap(NbkAction::SendStep(id.clone()));
    c.until("an answer", |c| !matches!(c.app.st.view.nbk_sent.state, NbkSending::Sending | NbkSending::Nothing));
    c.quiet();
    c.until("all is done", Case::still);
    c.goes_home();
    let claimed = pays(5, spk(0, 3), 700);
    c.server.has(claimed.clone(), Some(107));
    c.others_look();
    c.server.lacks(&claimed);
    for _ in 0..2 {
        c.server.ends_at(Some(106));
        c.does(NbkAction::SearchAgain(0));
        let waiting = c.page().waiting.clone();
        assert_eq!(waiting.iter().map(|w| (w.id.as_str(), w.sent, w.give_up)).collect::<Vec<_>>(), [(id.as_str(), false, NbkGiveUp::NotOffered)]);
        c.does(NbkAction::GiveUp(id.clone()));
        assert!(c.page().waiting.len() == 1 && c.page().lost.is_empty());
        c.closes_to(&stranger(8).0);
        c.does(NbkAction::ReviewClose);
        assert_eq!((c.on(), c.cl().can_review, c.cl().pay_again.ask), (Route::NbkClose, false, NbkAsk::Nothing));
        c.goes_home();
        c.leaves();
        c.comes_back();
        c.unlocks_again();
        c.until("all is done", Case::still);
    }
    c.server.ends_at(Some(107));
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.page().waiting[0].give_up, NbkGiveUp::Offered);
    c.does(NbkAction::GiveUp(id.clone()));
    assert!(c.page().waiting.is_empty() && c.page().lost.iter().any(|lost| lost.id == id));
    c.closes_to(&stranger(8).0);
    c.does(NbkAction::ReviewClose);
    assert_eq!((c.on(), c.cl().pay_again.ask), (Route::NbkClose, NbkAsk::PayAgain));
}

/// More coins than one transaction takes: first they are joined, and that is said.
#[test]
fn many_coins_are_joined_first() {
    let mut many = pays(1, spk(0, 1), 5_000);
    many.output = vec![many.output[0].clone(); 1_001];
    let mut c = with(HAS, vec![(many, Some(101))]);
    c.closes_to(&stranger(7).0);
    assert_eq!((c.cl().refused.clone(), c.cl().can_review), (Some(NbkRefused::JoinFirst), true));
    assert_eq!(c.cl().arrives, None);
    c.makes(NbkAction::ReviewClose);
    let page = c.step_review().clone();
    assert_eq!((page.review.what, page.arrives), (NbkWhat::Payment { keeps_chain: false }, None));
    let sent = c.sends_it();
    assert!(sent.output.iter().all(|output| output.script_pubkey != stranger(7).1));
}

/// The only coin is the change of somebody else's note, which can start nothing. It moves inside the
/// notebook first, on a review that says so, and the end is a transaction of its own after that.
#[test]
fn a_coin_that_can_end_nothing_moves_inside_the_notebook_first() {
    const THEIRS: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
    let c = opened();
    let theirs = Notebook::from_key(&parse_key_material(THEIRS, Network::Regtest).unwrap(), Network::Regtest, 0).unwrap();
    let funds = pays(1, theirs.address(0, 1).unwrap().spk.into(), HAS);
    *c.server.chain.lock().unwrap() = vec![(funds, Some(99))];
    let mut change = made_with(THEIRS, 0, &c.server, |writer, _, book| {
        let note = app_core::notebook_send::NewNote::Public { text: "not yours", to: &[] };
        let Ok(made) = app_core::notebook_send::write(writer, book, &note, two_sats()) else { panic!() };
        made.send(book, writer.keys).unwrap().into_bytes()
    });
    change.output[0].script_pubkey = spk(0, 1);
    let (coin, has) = (bitcoin::OutPoint { txid: change.compute_txid(), vout: 0 }, change.output[0].value.to_sat());
    c.server.has(change, Some(100));
    let mut c = finds(c);
    assert_eq!(c.page().sats, Some(has));

    c.closes_to(&stranger(7).0);
    let page = c.cl().clone();
    assert_eq!((page.refused, page.can_review), (Some(NbkRefused::PayToNotebookFirst), true));
    assert_eq!((page.fee, page.arrives), (None, None), "nothing is said of an end that is not next");
    assert_eq!((page.refused_notice.button.as_str(), page.refused_notice.way_out), ("", NbkWayOut::Nothing));
    assert!(page.refused_notice.text.contains("network fee") && page.refused_short.contains("network fee"));
    nothing_was_done(&c);

    c.makes(NbkAction::ReviewClose);
    let review = c.step_review().clone();
    assert_eq!((review.review.what, review.arrives, review.send_button.as_str()), (NbkWhat::Payment { keeps_chain: false }, None, "Move bitcoin"));
    assert_eq!(review.review.after, NbkAfter::AskAgain);
    let step = c.sends_it();
    let out = paid_out(&step);
    assert_eq!((step.input.len(), step.input[0].previous_output), (1, coin));
    assert_eq!((review.review.costs.fee, review.review.costs.stays), (Some(has - out), Some(out)));
    assert!(step.output.iter().all(|output| output.script_pubkey != stranger(7).1), "it is not the end yet");

    c.goes_home();
    c.server.has(step.clone(), Some(102));
    c.does(NbkAction::Refresh);
    c.closes_to(&stranger(7).0);
    assert_eq!((c.cl().refused.clone(), c.cl().can_review), (None, true));
    c.makes(NbkAction::ReviewClose);
    assert_eq!(c.step_review().review.what, NbkWhat::End);
    let end = c.sends_it();
    assert_eq!((pays_whom(&end), end.input[0].previous_output.txid), (vec![&stranger(7).1], step.compute_txid()));
}

/// The owner's node was not seen to search to the end: what it did not find would stay without a word.
/// So nothing is offered or signed before a whole search, and the button of the notice makes one.
#[test]
fn a_search_that_nobody_saw_end_comes_before_closing() {
    let mut c = two();
    c.node_looks(true, None, false);
    c.does(NbkAction::CloseNotebook);
    let free = c.takes_the_lane();
    c.app.tap(NbkAction::CloseToAddress(stranger(7).0.as_str().into()));
    c.node_does(Job::Step(0), None, false);
    free.store(true, Ordering::SeqCst);
    c.until("all is done", Case::still);
    let page = c.cl().clone();
    assert_eq!((page.refused, page.can_review, page.fee, page.arrives), (Some(NbkRefused::SearchFirst), false, None, None));
    assert_eq!(page.refused_notice.way_out, NbkWayOut::SearchAgain);
    c.does(NbkAction::ReviewClose);
    assert_eq!(c.on(), Route::NbkClose);
    nothing_was_done(&c);
    c.does(NbkAction::SearchAgain(0));
    assert_eq!((c.on(), c.cl().refused.clone(), c.cl().can_review), (Route::NbkClose, None, true));

    // The review looks for itself, and that search is not seen to end either.
    let free = c.takes_the_lane();
    c.app.tap(NbkAction::ReviewClose);
    c.node_does(Job::Step(0), None, false);
    free.store(true, Ordering::SeqCst);
    c.until("all is done", Case::still);
    assert_eq!((c.on(), c.cl().refused.clone(), c.cl().can_review), (Route::NbkClose, Some(NbkRefused::SearchFirst), false));
    nothing_was_done(&c);
    c.does(NbkAction::SearchAgain(0));
    c.makes(NbkAction::ReviewClose);
    assert_eq!(pays_whom(&c.sends_it()), [&stranger(7).1]);
}

/// The fee of the server rises after the estimate. The page said "about"; the review has the fee of the
/// signed bytes, before anything is sent, and these are what goes out.
#[test]
fn the_review_shows_the_fee_that_is_signed_and_not_the_one_of_before() {
    let mut c = two();
    c.closes_to(&stranger(7).0);
    let before = c.cl().clone();
    assert!(before.fee.is_some() && before.arrives.is_some());
    c.server.names_a_fee_of(9);
    c.makes(NbkAction::ReviewClose);
    let review = c.step_review().clone();
    assert_eq!(c.server.asked_for(POSTED), 0);
    assert!(review.review.costs.fee > before.fee && review.arrives < before.arrives, "{before:?}");
    assert!(review.arrives_line.contains(&crate::copy::notebooks::sats(review.arrives.unwrap())));
    let out = paid_out(&c.sends_it());
    assert_eq!((review.review.costs.fee, review.arrives), (Some(HAS - out), Some(out)));
    // It holds the lock of these tests.
    drop(c);

    let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
    c.opens_received();
    let before = c.re().clone();
    assert!(before.fee.is_some());
    c.server.names_a_fee_of(9);
    c.makes(NbkAction::MoveReceived);
    let review = c.step_review().clone();
    assert!(review.review.costs.fee > before.fee, "{before:?}");
    let sent = c.sends_it();
    let spent: u64 = c.server.chain.lock().unwrap().iter()
        .filter(|(tx, _)| sent.input.iter().any(|input| input.previous_output.txid == tx.compute_txid()))
        .map(|(tx, _)| tx.output[0].value.to_sat()).sum();
    assert_eq!(review.review.costs.fee, Some(spent - paid_out(&sent)));
}

/// A look at the notebook while the review is open, from the client or of a job that ran: the page and
/// the bytes stay the same ones, also when bitcoin arrived that they do not have.
#[test]
fn a_look_while_the_review_is_open_changes_neither_the_page_nor_the_bytes() {
    let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
    for received in [true, false] {
        let action = if received {
            c.opens_received();
            NbkAction::MoveReceived
        } else {
            c.closes_to(&stranger(7).0);
            NbkAction::ReviewClose
        };
        c.makes(action);
        let shown = c.step_review().clone();
        c.does(NbkAction::Refresh);
        assert_eq!((c.on(), c.step_review() == &shown), (Route::NbkStepReview, true));
        let later = pays(4 + u8::from(received), spk(0, 3 + 2 * u32::from(received)), 7_000);
        c.server.has(later.clone(), Some(103));
        c.does(NbkAction::Refresh);
        assert_eq!((c.on(), c.step_review() == &shown), (Route::NbkStepReview, true));
        let posted = c.server.asked_for(POSTED);
        let sent = c.sends_it();
        assert_eq!((id_of(&sent), c.server.asked_for(POSTED)), (shown.review.id, posted + 1));
        assert!(sent.input.iter().all(|input| input.previous_output.txid != later.compute_txid()), "without what came later");
        c.goes_home();
        c.server.has(sent, Some(104));
        c.does(NbkAction::Refresh);
    }
}

/// Another device spends the coin while the review is open. The bytes of the page are late: nothing goes
/// out, and never others in their place. The page says to look again, and the next review is a new one.
#[test]
fn a_look_that_makes_the_review_late_sends_nothing() {
    let mut c = two();
    c.closes_to(&stranger(7).0);
    c.makes(NbkAction::ReviewClose);
    let shown = c.step_review().clone();
    let elsewhere = own_note(&c.server);
    c.server.has(elsewhere, Some(102));
    c.does(NbkAction::Refresh);
    assert!(c.step_review() == &shown, "it says what its button would send");
    c.app.tap(NbkAction::SendStep(shown.review.id.clone()));
    c.until("it is refused", |c| c.on() == Route::NbkClose && c.still());
    assert_eq!((c.cl().refused.clone(), c.cl().refused_notice.way_out), (Some(NbkRefused::LookAgain), NbkWayOut::TryAgain));
    nothing_was_done(&c);
    c.does(NbkAction::SendStep(shown.review.id.clone()));
    nothing_was_done(&c);
    c.does(NbkAction::Refresh);
    assert_eq!((c.cl().refused.clone(), c.cl().can_review), (None, true));
    c.makes(NbkAction::ReviewClose);
    assert_ne!(c.step_review().review.id, shown.review.id);
    assert_eq!(pays_whom(&c.sends_it()), [&stranger(7).1]);
}

/// The worker says that something lost was not told, and by then nothing is lost any more: there is nothing
/// to ask about, so the button looks again and does not point at a question that is not there.
#[test]
fn a_loss_that_is_over_by_now_asks_for_another_look() {
    let mut c = two();
    c.closes_to(&stranger(7).0);
    let free = c.takes_the_lane();
    c.app.tap(NbkAction::ReviewClose);
    let turn = c.app.st.keys.nbk.write.next_turn() - 1;
    c.app.st.step_reviewed(turn, Err(NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold }));
    c.app.st.keys.nbk.stale = true;
    c.step();
    assert_eq!((c.cl().refused.clone(), c.cl().refused_notice.way_out), (Some(NbkRefused::LookAgain), NbkWayOut::TryAgain));
    free.store(true, Ordering::SeqCst);
    c.until("all is done", Case::still);
    assert_eq!(c.on(), Route::NbkClose, "what was made meanwhile is dropped");
    c.does(NbkAction::Refresh);
    assert_eq!((c.cl().refused.clone(), c.cl().can_review), (None, true));
    nothing_was_done(&c);
}

/// Something is lost while the review is open, and the book refuses to send beside it. The page is back with
/// a button that works, and the next review is made anew.
#[test]
fn a_loss_found_while_the_review_is_open_comes_back_with_a_way_on() {
    let mut c = two();
    c.closes_to(&stranger(7).0);
    c.makes(NbkAction::ReviewClose);
    c.app.st.step_not_sent(NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold });
    c.app.st.keys.nbk.stale = true;
    c.step();
    let page = c.cl().clone();
    assert_eq!((c.on(), page.refused, page.can_review), (Route::NbkClose, Some(NbkRefused::LookAgain), true));
    assert_eq!(page.refused_notice.way_out, NbkWayOut::TryAgain);
    nothing_was_done(&c);
    c.does(NbkAction::Refresh);
    c.makes(NbkAction::ReviewClose);
    assert_eq!(pays_whom(&c.sends_it()), [&stranger(7).1]);
}

/// The buttons of what the two pages say after a refusal, each driven from its page: the page is made
/// anew. `no_page_of_cards_or_closing_speaks_of_writing_a_note` has every reason, and that it offers
/// nothing else.
#[test]
fn every_button_of_a_refusal_does_something() {
    let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
    let waits = |why| NbkRefused::NotebookWaits { why };
    for closes in [true, false] {
        if closes { c.closes_to(&stranger(7).0) } else { c.opens_received() }
        let page = |c: &Case| if closes {
            (c.cl().refused.clone(), c.cl().refused_notice.clone(), c.cl().can_review)
        } else {
            (c.re().refused.clone(), c.re().refused_notice.clone(), c.re().can_move)
        };
        let at = c.on();
        for (why, action) in [
            (NbkRefused::LookAgain, NbkAction::Refresh), (NbkRefused::ServerMissing, NbkAction::Refresh),
            (NbkRefused::WaitForABlock, NbkAction::Refresh), (NbkRefused::NoBitcoin, NbkAction::Refresh),
            (NbkRefused::AmountsTooHigh, NbkAction::Refresh), (waits(NbkWhy::ServerProofWrong), NbkAction::Refresh),
            (NbkRefused::SearchFirst, NbkAction::SearchAgain(0)), (waits(NbkWhy::ScanIncomplete), NbkAction::SearchAgain(0)),
        ] {
            c.app.st.keys.nbk.cards.refuses_step_for_tests(why.clone());
            c.app.st.keys.nbk.stale = true;
            c.step();
            let (refused, notice, _) = page(&c);
            let offers = if matches!(action, NbkAction::Refresh) { NbkWayOut::TryAgain } else { NbkWayOut::SearchAgain };
            assert_eq!((refused, notice.way_out, notice.button.is_empty()), (Some(why.clone()), offers, false));
            c.does(action);
            assert_eq!((c.on(), page(&c).0, page(&c).2), (at, None, true), "{why:?}");
        }
        c.goes_home();
    }
    // What is wrong with what Graffito made is answered by going back, and that starts anew.
    c.closes_to(&stranger(7).0);
    c.app.st.keys.nbk.cards.refuses_step_for_tests(NbkRefused::NotWhatWasMeant { problems: Vec::new() });
    c.app.st.keys.nbk.stale = true;
    c.step();
    assert!(!c.cl().can_review && c.cl().refused_notice.button.is_empty() && c.cl().refused_short.contains("Go back"));
    c.app.tap(UiAction::NavBack);
    c.closes_to(&stranger(7).0);
    assert_eq!((c.cl().refused.clone(), c.cl().can_review), (None, true));
}

/// And the end comes after the block of the last join. Every look asks for each of a thousand coins,
/// so this takes minutes: run it by hand.
#[test]
#[ignore = "takes minutes: a thousand coins"]
fn after_the_joins_comes_the_end() {
    let mut many = pays(1, spk(0, 1), 5_000);
    many.output = vec![many.output[0].clone(); 1_001];
    let mut c = with(HAS, vec![(many, Some(101))]);
    c.closes_to(&stranger(7).0);
    c.makes(NbkAction::ReviewClose);
    let id = c.step_review().review.id.clone();
    c.app.tap(NbkAction::SendStep(id));
    c.takes_long();
    let join = c.server.sent()[0].clone();
    c.goes_home();
    c.server.has(join.clone(), None);
    c.app.tap(NbkAction::Refresh);
    c.takes_long();
    c.app.tap(NbkAction::CloseNotebook);
    c.app.tap(NbkAction::CloseToAddress(stranger(7).0.as_str().into()));
    c.takes_long();
    assert_eq!((c.cl().refused.clone(), c.cl().can_review), (Some(NbkRefused::WaitForABlock), false));
    c.server.has(join, Some(102));
    c.app.tap(NbkAction::Refresh);
    c.takes_long();
    assert!(c.cl().can_review && c.cl().refused.is_none(), "{:?}", c.cl().refused);
    c.app.tap(NbkAction::ReviewClose);
    c.takes_long();
    assert_eq!((c.on(), &c.step_review().review.what), (Route::NbkStepReview, &NbkWhat::End));
    let id = c.step_review().review.id.clone();
    c.app.tap(NbkAction::SendStep(id));
    c.takes_long();
    let sent = c.server.sent();
    assert_eq!((pays_whom(&sent[1]), sent.len()), (vec![&stranger(7).1], 2));
}

impl Case {
    /// Until nothing runs, for more than the usual time.
    fn takes_long(&mut self) {
        let start = Instant::now();
        loop {
            self.step();
            std::thread::sleep(Duration::from_millis(20));
            if self.still() && self.app.st.view.nbk_sent.state != NbkSending::Sending {
                return;
            }
            assert!(start.elapsed() < LONG * 30, "it does not end");
        }
    }
}

// --- the sats that came with notes ---

#[test]
fn received_sats_are_moved_to_the_rest() {
    let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101)), (pays(2, mailbox(0), 100), Some(101))]);
    let has = c.page().sats;
    c.opens_received();
    let page = c.re().clone();
    assert_eq!((page.state, page.notes, page.sats, page.can_move), (NbkReceived::CanMove { more: 0 }, Some(1), Some(6_000), true), "{page:?}");
    assert_eq!(page.lines.iter().map(|line| line.amount.starts_with("about ")).collect::<Vec<_>>(), [false, true, true]);
    assert_eq!(page.stays.sats, 100);
    nothing_was_done(&c);
    c.makes(NbkAction::MoveReceived);
    let review = c.step_review().clone();
    let sent = c.sends_it();
    let out = paid_out(&sent);
    let spent: u64 = sent.input.iter().map(|input| if input.previous_output.txid == pays(0, spk(0, 1), HAS).compute_txid() { HAS } else { 6_000 }).sum();
    assert_eq!((review.review.costs.fee, review.arrives), (Some(spent - out), None));
    assert_eq!(page.fee, review.review.costs.fee);
    assert_eq!(review.review.costs.stays, has.map(|has| has - (spent - out)));
    assert!(sent.output.iter().all(|output| notebook(0).address(1, 0).unwrap().spk == output.script_pubkey.as_bytes()
        || (0..20).any(|n| notebook(0).address(1, n).unwrap().spk == output.script_pubkey.as_bytes())), "only change of the notebook");
}

/// The next card waits for the sats that came with notes. The settings know it and lead there, the page
/// to record a card leads there once it was refused for it, and both are left by the real way back.
/// After the move nothing stands in the way of the card.
#[test]
fn the_next_card_waits_for_received_sats_and_leads_to_them() {
    let first = Some(NbkNoCard::Refused { why: NbkRefused::EmptyMailboxFirst });
    let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
    c.does(NbkAction::CardSettings);
    let settings = |c: &Case| (*c.app.st.view.nbk_card_settings).clone();
    let set = settings(&c);
    assert_eq!((set.refused.clone(), set.can_make_card, set.move_received_button.as_str()), (first.clone(), false, "Move received sats…"));
    c.does(NbkAction::RecordCard(NbkWhichCard::Next, NbkCardForm::Hash));
    assert_eq!(c.on(), Route::NbkCardSettings, "no page that could only refuse");
    c.does(NbkAction::ReceivedSats);
    assert!(c.on() == Route::NbkReceivedSats && c.re().can_move);
    c.does(UiAction::NavBack);
    assert_eq!((c.on(), settings(&c)), (Route::NbkCardSettings, set), "back, and the same as before");

    // Without the settings, from the page of the own card.
    c.does(NbkAction::OwnCard);
    c.does(NbkAction::RecordCard(NbkWhichCard::Next, NbkCardForm::Hash));
    let record = |c: &Case| (*c.app.st.view.nbk_record_card).clone();
    assert!(record(&c).refused.is_none() && record(&c).move_received_button.is_empty());
    c.does(NbkAction::ReceivedSats);
    assert_eq!(c.on(), Route::NbkRecordCard, "nothing was refused yet");
    c.does(NbkAction::ReviewCard);
    assert_eq!((c.on(), record(&c).refused, record(&c).move_received_button.as_str()), (Route::NbkRecordCard, first, "Move received sats…"));
    nothing_was_done(&c);
    c.does(NbkAction::ReceivedSats);
    assert!(c.on() == Route::NbkReceivedSats && c.re().can_move);
    c.makes(NbkAction::MoveReceived);
    c.does(UiAction::NavBack);
    assert_eq!((c.on(), c.server.asked_for(POSTED)), (Route::NbkReceivedSats, 0));
    c.makes(NbkAction::MoveReceived);
    let moved = c.sends_it();
    c.server.has(moved, Some(103));
    c.does(UiAction::NavBack);
    c.does(NbkAction::Refresh);
    c.does(NbkAction::CardSettings);
    assert!(settings(&c).refused.is_none() && settings(&c).move_received_button.is_empty());
    if settings(&c).question.ask == NbkCardAsk::ProofAfterRestore {
        c.does(NbkAction::AnswerCard(0, NbkCardAsk::ProofAfterRestore, vec![], NbkCardAnswer::KeepOn));
    }
    c.does(NbkAction::RecordCard(NbkWhichCard::Next, NbkCardForm::Hash));
    c.makes(NbkAction::ReviewCard);
    assert!(c.step_review().can_send);
}

/// What is not known there stops nothing: only a lock does. A notebook that is not on the list cannot be read.
#[test]
fn whether_sats_move_first_is_not_known_without_the_notebook() {
    let c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
    let net = open_client(&c.server.url, Network::Regtest, None).unwrap();
    let watch = |_: &[&Notebook]| Ok(());
    let server = super::super::super::nbk_work::Server { net: &net, watch: &watch, searches: &|| false, height: &|| None, searched_whole: &|_| Ok(true), no_index: &|| None, own_node: false, chosen: false };
    let open = c.open();
    assert!(matches!(open.moves_first(&server, 0), Ok(true)));
    assert!(matches!(open.moves_first(&server, 99), Ok(false)));
}

/// The page to record a card offers to add bitcoin until some came, and then the review again.
#[test]
fn a_card_that_could_not_be_paid_can_be_reviewed_when_bitcoin_came() {
    let mut c = with(300, vec![]);
    c.does(NbkAction::OwnCard);
    c.does(NbkAction::RecordCard(NbkWhichCard::Next, NbkCardForm::Hash));
    c.does(NbkAction::CardName("Mia".into()));
    let record = |c: &Case| (*c.app.st.view.nbk_record_card).clone();
    for came in [false, true] {
        c.does(NbkAction::ReviewCard);
        let page = record(&c);
        assert_eq!((c.on(), page.refused_notice.way_out), (Route::NbkRecordCard, NbkWayOut::AddBitcoin), "{:?}", page.refused);
        if came {
            c.server.has(pays(1, spk(0, 1), HAS), Some(102));
        }
        c.does(NbkAction::Refresh);
        let sats = c.app.st.keys.nbk.rows[&0].facts.row.sats;
        assert_eq!((record(&c).refused.is_none(), record(&c).can_review), (came, true), "{sats:?}: {:?}", record(&c).refused);
    }
    c.makes(NbkAction::ReviewCard);
    assert!(c.step_review().can_send);
    drop(c); // one wallet at a time
    // The way to add it leads to the notebook, and the page is a new one from there.
    let mut c = with(300, vec![]);
    c.does(NbkAction::OwnCard);
    c.does(NbkAction::RecordCard(NbkWhichCard::Next, NbkCardForm::Hash));
    c.does(NbkAction::CardName("Mia".into()));
    c.does(NbkAction::ReviewCard);
    c.does(NbkAction::AddBitcoin);
    c.does(UiAction::NavBack);
    assert_eq!(c.on(), Route::NbkNotebook);
}

/// What came in too small to move is no reason, nor is what waits for a block, and nobody is asked for a fee
/// when nothing came in on a card.
#[test]
fn only_sats_that_can_be_moved_hold_the_next_card() {
    for (more, asks) in [(vec![], false), (vec![(pays(1, mailbox(0), 100), Some(101))], true), (vec![(pays(1, mailbox(0), 6_000), None)], true)] {
        let mut c = with(HAS, more);
        let before = c.server.asked_for("/v1/fees/recommended");
        c.does(NbkAction::CardSettings);
        let set = &c.app.st.view.nbk_card_settings;
        assert!(set.refused.is_none() && set.move_received_button.is_empty(), "{:?}", set.refused);
        assert_eq!(c.server.asked_for("/v1/fees/recommended") > before, asks);
    }
}

#[test]
fn received_sats_that_cannot_be_moved_say_why() {
    let state = |more| {
        let mut c = with(HAS, more);
        c.opens_received();
        c.does(NbkAction::MoveReceived);
        nothing_was_done(&c);
        assert!(!c.re().can_move && c.on() == Route::NbkReceivedSats);
        c.re().clone()
    };
    let page = state(vec![]);
    assert_eq!((page.state, page.notes), (NbkReceived::Nothing, Some(0)));
    assert_eq!((page.move_button.as_str(), page.leave_button.as_str()), ("", "OK"));
    // They may have been moved before.
    assert!(page.intro.starts_with("No sats from received notes are left to move in “"), "{}", page.intro);
    let page = state(vec![(pays(1, mailbox(0), 100), Some(101)), (pays(2, mailbox(0), 90), Some(101))]);
    assert_eq!((page.state, page.notes, page.sats), (NbkReceived::TooSmall, Some(2), Some(190)));
    let page = state(vec![(pays(1, mailbox(0), 6_000), None)]);
    assert_eq!((page.state, page.refused), (NbkReceived::Refused, Some(NbkRefused::WaitForABlock)));
}

#[test]
fn a_loss_is_asked_about_before_received_sats_are_moved() {
    let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
    c.loses_one();
    c.opens_received();
    let asks = |c: &mut Case| {
        c.does(NbkAction::MoveReceived);
        assert_eq!((c.on(), c.re().pay_again.ask, c.re().can_move), (Route::NbkReceivedSats, NbkAsk::PayAgain, false), "{:?}", c.re());
        nothing_was_done(c);
    };
    asks(&mut c);
    c.answers(NbkAsk::PayAgain, NbkAnswer::NotNow);
    nothing_was_done(&c);
    asks(&mut c);
    c.answers(NbkAsk::PayAgain, NbkAnswer::PayAgain);
    c.until("the review", |c| c.on() == Route::NbkStepReview && c.still());
    c.sends_it();
}

/// The question says "again" only if what is lost was a move. Of a lost note the words leave it open.
#[test]
fn a_lost_move_is_asked_about_as_a_move() {
    for was_a_move in [true, false] {
        let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
        if was_a_move {
            c.opens_received();
            c.makes(NbkAction::MoveReceived);
            c.server.takes(Takes::NoAnswer { has_it: false });
            let moved = c.step_review().review.id.clone();
            c.app.tap(NbkAction::SendStep(moved.clone()));
            c.until("an answer", |c| !matches!(c.app.st.view.nbk_sent.state, NbkSending::Sending | NbkSending::Nothing));
            c.quiet();
            c.until("all is done", Case::still);
            c.server.takes(Takes::Yes);
            c.goes_home();
            // The look that offers it begins after the answer: nothing ran yet when the page said so.
            c.until("it is offered", |c| c.page().waiting.iter().any(|w| w.id == moved && w.give_up == NbkGiveUp::Offered) && c.still());
            c.does(NbkAction::GiveUp(moved.clone()));
            assert_eq!(c.lost().len(), 1, "{:?}", c.page().waiting);
            c.does(NbkAction::ToldOfLost(vec![moved]));
        } else {
            c.loses_one();
        }
        c.opens_received();
        c.does(NbkAction::MoveReceived);
        let asked = c.re().pay_again.clone();
        assert_eq!(asked.ask, NbkAsk::PayAgain, "{:?}", c.re());
        let (starts, button) = if was_a_move { ("An earlier move seems lost", "Move again") } else { ("An earlier transaction seems lost", "Move anyway") };
        assert!(asked.text.starts_with(starts) && asked.text.contains("it may still arrive"), "{}", asked.text);
        assert!(asked.text.ends_with("both could go through."), "{}", asked.text);
        assert_eq!((asked.answers[1].answer, asked.answers[1].label.as_str()), (NbkAnswer::PayAgain, button));
        // The page to close it says "again" of a move too. Else it asks as every page that pays.
        c.goes_home();
        c.closes_to(&stranger(7).0);
        c.does(NbkAction::ReviewClose);
        let asked = &c.cl().pay_again;
        assert_eq!((asked.title.as_str(), asked.answers[1].label.as_str()), ("Both could go through", if was_a_move { "Move again" } else { "Pay again" }));
    }
}

/// One payment takes a thousand coins. With more, all on the page is about the first one, and says so.
#[test]
fn more_received_sats_than_one_payment_moves_are_called_a_part() {
    let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
    c.opens_received();
    let one = c.re().clone();
    assert!(one.steps_text.is_empty() && one.lines[0].label == "From received notes" && one.move_button == "Move and make a new card");
    let said = crate::app::nbk_work::Estimated { coins: 1_000, spent: 294_000, fee: 136_100, arrives: 157_900, more: 2, ..Default::default() };
    c.app.st.keys.nbk.cards.estimates_for_tests(said);
    c.app.st.keys.nbk.stale = true;
    c.step();
    let page = c.re().clone();
    assert_eq!((page.state, page.notes, page.can_move), (NbkReceived::CanMove { more: 2 }, Some(1_000), true));
    assert_eq!(page.steps_text, "This is the first of about 3 payments. Each has its own network fee.");
    assert!(page.intro.starts_with("1,000 of the notes you received in “"), "{}", page.intro);
    assert_eq!((page.lines[0].label.as_str(), page.lines[0].amount.as_str()), ("From the first part", "294,000 sats"));
    assert_eq!(page.move_button, "Move the first part");
    assert!(page.detail.starts_with("You can make your new card when all parts are moved."));
}

/// A high fee is asked about on the review of this page too, and "no" is back on it.
#[test]
fn a_high_fee_for_received_sats_needs_a_yes() {
    let mut c = with(HAS, vec![(pays(1, mailbox(0), 2_000_000), Some(101))]);
    c.server.names_a_fee_of(600);
    c.opens_received();
    for answer in [NbkAnswer::NotNow, NbkAnswer::Understood] {
        c.makes(NbkAction::MoveReceived);
        let page = c.step_review().clone();
        assert_eq!((page.review.question.ask, page.can_send), (NbkAsk::HighFee, false));
        c.does(NbkAction::SendStep(page.review.id.clone()));
        assert_eq!((c.on(), c.server.asked_for(POSTED)), (Route::NbkStepReview, 0));
        c.does(NbkAction::Answer(page.review.id.clone(), NbkAsk::HighFee, answer));
        if answer == NbkAnswer::NotNow {
            c.until("the bytes are gone", |c| c.still() && c.open().pending_change(0) == 0);
            assert_eq!((c.on(), c.re().can_move), (Route::NbkReceivedSats, true));
        }
    }
    c.sends_it();
}

/// Another server while the review is open: the page is there again, with an estimate by that one.
#[test]
fn another_server_ends_the_review_of_received_sats() {
    let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
    c.opens_received();
    c.makes(NbkAction::MoveReceived);
    let id = c.step_review().review.id.clone();
    let other = Server::start();
    *other.chain.lock().unwrap() = c.server.chain.lock().unwrap().clone();
    c.app.st.node_urls.insert("regtest".into(), other.url.clone());
    c.until("open again", |c| c.on() == Route::NbkReceivedSats && c.still() && c.re().can_move);
    c.does(NbkAction::SendStep(id));
    assert_eq!((other.asked_for(POSTED), c.open().pending_change(0)), (0, 0));
    nothing_was_done(&c);
}

#[test]
fn a_lock_ends_the_page_of_received_sats() {
    for reviewed in [false, true] {
        let mut c = with(HAS, vec![(pays(1, mailbox(0), 6_000), Some(101))]);
        c.opens_received();
        if reviewed {
            c.makes(NbkAction::MoveReceived);
        }
        c.leaves();
        assert_eq!((c.re().sats, c.re().can_move, c.app.st.keys.nbk.cards.is_empty()), (None, false, true));
        c.comes_back();
        c.unlocks();
        c.until("all is done", Case::still);
        assert_ne!(c.on(), Route::NbkStepReview);
        c.does(NbkAction::MoveReceived);
        nothing_was_done(&c);
    }
}

// --- the bitcoin of all notebooks ---

/// A book that cannot be read is no notebook without bitcoin, whatever its scan says.
#[test]
fn a_notebook_that_could_not_be_read_is_not_known() {
    let mut c = two();
    c.does(NbkAction::AllBitcoin);
    assert_eq!((c.all().total, c.all().not_known, c.all().not_known_text.as_str()), (Some(HAS + 5_000), 0, ""));
    c.app.tap(UiAction::NavBack);
    c.leaves();
    let books: Vec<_> = c.files().into_keys().filter(|name| name.starts_with("nbk-book")).collect();
    assert_eq!(books.len(), 2);
    let dir = c.app.st.data_dir.join("nbk-local");
    std::fs::write(dir.join(&books[1]), "{").unwrap();
    c.server.broken.store(true, Ordering::SeqCst);
    c.comes_back();
    c.unlocks();
    c.does(NbkAction::AllBitcoin);
    assert_eq!(c.all().rows.len(), 2);
    let unknown: Vec<_> = c.all().rows.iter().filter(|row| row.sats.is_none()).map(|row| row.number).collect();
    // The other one was read, and no server answered for it since the unlock.
    assert_eq!((unknown.len(), c.all().not_known), (1, 2), "{:?}", c.all());
    assert!(c.all().not_known_text.contains("not complete"));
    assert_eq!(c.all().total, None, "a smaller sum is not the whole");
    // Nor can it take the bitcoin of another one.
    let good = 1 - unknown[0];
    c.does(NbkAction::Open(good));
    c.does(NbkAction::CloseNotebook);
    assert!(c.cl().notebooks.is_empty());
    c.does(NbkAction::CloseToNotebook(unknown[0]));
    assert_eq!(c.cl().to, NbkCloseTo::Address, "the only choice stays");
}

/// The page of all bitcoin after a lock says what the locked list says, and none of it is called whole
/// when it is not known.
#[test]
fn a_lock_leaves_on_the_page_of_all_bitcoin_what_the_list_shows() {
    let mut c = two();
    c.does(NbkAction::AllBitcoin);
    c.leaves();
    assert!(c.app.st.keys.nbk.closed().is_some() && c.all().empty_text.is_empty(), "{:?}", c.all());
    let listed: Vec<_> = c.list().rows.iter().map(|row| (row.name.clone(), row.sats)).collect();
    assert_eq!(c.all().rows.iter().map(|row| (row.name.clone(), row.sats)).collect::<Vec<_>>(), listed);
}

impl Case {
    /// There is no sum, nor that there is no notebook; and why, with the way out.
    fn has_no_sum(&self, title: &str, way_out: NbkWayOut) {
        let all = self.all();
        assert_eq!((all.total, all.total_line.as_str(), all.empty_text.as_str()), (None, "All notebooks: Not known yet", ""), "{all:?}");
        assert_eq!((all.notice.title.as_str(), all.notice.way_out), (title, way_out), "{all:?}");
        assert!(all.rows.iter().all(|row| row.is_sure || row.sats != Some(0)), "{all:?}");
    }

    fn has_the_sum(&self, sum: u64) {
        let all = self.all();
        assert_eq!((all.total, &all.notice, all.not_known, all.is_searching), (Some(sum), &NbkNotice::default(), 0, false), "{all:?}");
    }

    fn sure(&self) -> Vec<(u32, bool)> {
        self.all().rows.iter().map(|row| (row.number, row.is_sure)).collect()
    }

    /// As the page of the list does when it is shown: the archived ones are not looked at.
    fn lists(&mut self) {
        self.does(NbkAction::RefreshList);
    }
}

const SEARCHING: &str = "Still searching";

/// While the search runs there is no sum, with notebooks that were known before and without any.
#[test]
fn there_is_no_sum_while_the_search_runs() {
    let mut c = two();
    c.has_the_sum(HAS + 5_000);
    c.app.tap(NbkAction::AllBitcoin);
    assert!(c.app.st.keys.nbk.busy.contains(&Job::List), "it runs");
    c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
    assert!(c.all().is_searching && c.all().rows.len() == 2);
    c.until("all is done", Case::still);
    c.has_the_sum(HAS + 5_000);
    // One notebook alone is looked at.
    c.app.tap(NbkAction::Open(0));
    c.app.tap(NbkAction::Refresh);
    assert!(!c.app.st.keys.nbk.looks_at_list());
    c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
    assert_eq!(c.sure(), [(0, false), (1, true)], "the one that is looked at");
    c.until("all is done", Case::still);
    c.has_the_sum(HAS + 5_000);
    drop(c); // there is one at a time

    let mut c = opened();
    c.server.lacks(&payment(0));
    c.app.tap(NbkAction::AllBitcoin);
    c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
    c.until("all is done", Case::still);
    c.has_the_sum(0);
    assert_eq!(c.all().empty_text, crate::copy::notebooks::NO_NOTEBOOKS_YET);
}

/// A job that waits for the owner's node, or comes once more, is a search that is not done.
#[test]
fn there_is_no_sum_while_a_search_waits() {
    let whole = Job::One { number: 1, whole: true };
    for job in [Job::List, Job::Further, whole, Job::Write(1)] {
        let mut c = two();
        c.app.st.keys.nbk.waiting.insert(job, 99);
        c.app.st.keys.nbk.stale = true;
        c.step();
        c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
        assert_eq!(c.sure(), [(0, true), (1, matches!(job, Job::List | Job::Further))], "{job:?}");
    }
    let mut c = two();
    c.app.st.keys.nbk.again.insert(whole);
    c.app.st.keys.nbk.stale = true;
    c.step();
    c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
}

/// The owner's node was not seen to end the search for notebooks: there can be one more, whatever is in the list.
#[test]
fn there_is_no_sum_when_nobody_saw_the_search_for_notebooks_end() {
    let end_not_seen = "Maybe not everything was found";
    let mut c = opened();
    c.server.lacks(&payment(0));
    c.node_does(Job::List, None, false);
    c.has_no_sum(end_not_seen, NbkWayOut::Settings);
    assert!(c.all().rows.is_empty());
    c.does(NbkAction::AllBitcoin);
    c.has_the_sum(0);
    drop(c);

    let mut c = two();
    c.node_does(Job::List, None, false);
    assert_eq!(c.all().rows.iter().filter(|row| row.is_sure).count(), 2);
    c.has_no_sum(end_not_seen, NbkWayOut::Settings);
    c.node_does(Job::List, None, true);
    // That flag goes with the next search that is started here.
    c.does(NbkAction::AllBitcoin);
    c.has_the_sum(HAS + 5_000);
}

/// The same for the search of one notebook: it can have more than was found.
#[test]
fn there_is_no_sum_when_nobody_saw_the_search_of_a_notebook_end() {
    let mut c = two();
    c.node_does(Job::One { number: 0, whole: true }, None, false);
    c.has_no_sum("Maybe not everything was found", NbkWayOut::Settings);
    assert_eq!(c.all().not_known, 1);
    c.does(NbkAction::SearchAgain(0));
    c.has_the_sum(HAS + 5_000);
}

/// The list leaves the archived ones out, and after an unlock nothing was asked. What was empty before the
/// lock is not said to be empty.
#[test]
fn there_is_no_sum_before_each_notebook_was_looked_at() {
    let mut c = two();
    c.server.lacks(&pays(1, spk(1, 1), 5_000));
    c.does(NbkAction::SearchAgain(1));
    c.does(NbkAction::Archive(1, true));
    c.does(NbkAction::AllBitcoin);
    let sum = c.all().total.expect("all are known");
    c.leaves();
    c.has_no_sum("Locked", NbkWayOut::Unlock);
    assert_eq!(c.sure(), [(0, false), (1, false)]);
    c.comes_back();
    c.unlocks();
    c.until("all is done", Case::still);
    c.has_no_sum("Not searched yet", NbkWayOut::TryAgain);
    assert_eq!(c.all().not_known, 2);
    c.lists();
    c.has_no_sum("The total is not complete", NbkWayOut::TryAgain);
    assert_eq!(c.sure(), [(0, true), (1, false)]);
    c.server.has(pays(9, spk(1, 1), 900), Some(104));
    c.does(NbkAction::AllBitcoin);
    c.has_the_sum(sum + 900);
}

/// A server that does not answer, for the list and for one notebook alone. What is shown of it is of before.
#[test]
fn there_is_no_sum_when_the_server_did_not_answer() {
    let mut c = two();
    c.server.broken.store(true, Ordering::SeqCst);
    c.does(NbkAction::AllBitcoin);
    assert!(c.all().total.is_none() && !c.all().is_searching && c.all().notice.way_out == NbkWayOut::TryAgain, "{:?}", c.all());
    c.server.broken.store(false, Ordering::SeqCst);
    c.does(NbkAction::AllBitcoin);
    c.has_the_sum(HAS + 5_000);
    for status in [
        NbkStatus::ServerUnreachable { own_node: false },
        NbkStatus::SearchStopped { own_node: false },
        NbkStatus::NodeCannot { why: NbkNodeCannot::TooOld },
        NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused },
    ] {
        let id = c.open().id;
        c.app.st.notebooks_said(id, News::Failed(1, status));
        c.step();
        assert_eq!(c.list().status, NbkStatus::UpToDate);
        c.has_no_sum("The total is not complete", NbkWayOut::TryAgain);
        assert_eq!((c.all().not_known, c.all().rows[0].is_sure, c.all().rows[1].is_sure), (1, true, false));
        assert_ne!(c.all().rows[1].line, "5,000 sats");
        c.does(NbkAction::AllBitcoin);
        c.has_the_sum(HAS + 5_000);
    }
}

/// The search stopped with more notebooks than it adds by itself.
#[test]
fn there_is_no_sum_while_there_are_more_notebooks() {
    let mut c = two();
    // A search that says it says both. The second is not made by any: the sum must not depend on that.
    for list in [NbkStatus::SearchStopped { own_node: false }, NbkStatus::UpToDate] {
        (c.app.st.keys.nbk.more, c.app.st.keys.nbk.list) = (true, list);
        c.app.st.keys.nbk.stale = true;
        c.step();
        c.has_no_sum("There may be more notebooks", NbkWayOut::LookFurther);
    }
    c.does(NbkAction::LookFurther);
    c.has_the_sum(HAS + 5_000);
}

// --- after a sending ---

impl Case {
    /// All of notebook 0 goes to notebook 1, from the page of all bitcoin and back to the list.
    fn closes_from_the_bitcoin_page(&mut self) -> bitcoin::Transaction {
        self.does(NbkAction::AllBitcoin);
        self.does(NbkAction::Open(0));
        self.does(NbkAction::CloseNotebook);
        self.does(NbkAction::CloseToNotebook(1));
        self.makes(NbkAction::ReviewClose);
        self.sends_it()
    }

    /// The last look at `number` was not whole, or something was sent since it was asked for.
    fn is_not_sure(&self, number: u32) {
        let row = self.all().rows.iter().find(|row| row.number == number).unwrap();
        assert!(!row.is_sure && row.line != "0 sats" && self.all().total.is_none(), "{:?}", self.all());
    }

    /// Nobody asks a server by itself any more.
    fn asks_nothing_more(&mut self) {
        self.quiet();
        self.until("all is done", Case::still);
        let asked = self.server.asked();
        for _ in 0..20 {
            self.app.st.keys.nbk.stale = true;
            self.step();
        }
        self.quiet();
        assert_eq!(self.server.asked(), asked, "a search that nobody asked for");
    }
}

/// Notebook 0 has all, and notebook 1 was used and is empty.
fn one_is_empty() -> Case {
    let mut c = two();
    c.server.lacks(&pays(1, spk(1, 1), 5_000));
    c.does(NbkAction::AllBitcoin);
    c.has_the_sum(HAS);
    assert_eq!(c.all().rows[1].line, "0 sats");
    c
}

/// Only the notebook that paid was looked at since: the one that got it is not said to be empty, and there is
/// no sum, until it was searched too.
#[test]
fn what_was_sent_is_looked_for_before_there_is_a_sum() {
    let mut c = one_is_empty();
    let sent = c.closes_from_the_bitcoin_page();
    assert_eq!(c.sure(), [(0, true), (1, false)]);
    c.is_not_sure(1);
    c.goes_home();
    c.does(NbkAction::Refresh);
    c.is_not_sure(1);
    c.app.tap(UiAction::NavBack);
    c.app.tap(NbkAction::AllBitcoin);
    c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
    c.until("all is done", Case::still);
    c.has_the_sum(paid_out(&sent));
    assert_eq!(c.all().rows[1].sats, Some(paid_out(&sent)));
    c.asks_nothing_more();
}

/// The same for the sats that came with notes, which stay in the notebook: no row is sure until it was searched again.
#[test]
fn every_sending_ends_what_was_sure() {
    let mut c = with(HAS, vec![(pays(1, spk(1, 1), 5_000), Some(101)), (pays(2, mailbox(0), 6_000), Some(101))]);
    c.has_the_sum(HAS + 11_000);
    c.opens_received();
    c.makes(NbkAction::MoveReceived);
    c.sends_it();
    c.is_not_sure(1);
    c.goes_home();
    c.does(NbkAction::AllBitcoin);
    assert!(c.all().total.is_some_and(|sum| sum < HAS + 11_000), "{:?}", c.all());
}

/// A search that ran while it was sent can have asked before the server had it. What it says makes nothing
/// sure, and the page searches once more by itself, and only once.
#[test]
fn an_answer_from_before_the_end_of_a_sending_makes_nothing_sure() {
    let mut c = one_is_empty();
    c.does(NbkAction::Open(0));
    c.does(NbkAction::CloseNotebook);
    c.does(NbkAction::CloseToNotebook(1));
    c.makes(NbkAction::ReviewClose);
    let on_its_way = super::super::super::nbk_work::AfterSave::stop();
    c.app.tap(NbkAction::SendStep(c.step_review().review.id.clone()));
    c.until("it is saved", |_| on_its_way.is_there());
    c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
    c.goes_home();
    c.app.tap(UiAction::NavBack);
    c.does(NbkAction::AllBitcoin);
    assert_eq!(c.sure(), [(0, false), (1, false)], "both were searched, and it is not sent yet");
    c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
    drop(on_its_way);
    c.until("the server has it", |c| c.server.sent().len() == 1);
    c.until("it is found", |c| c.all().total.is_some());
    c.has_the_sum(paid_out(&c.server.sent()[0]));
    c.asks_nothing_more();
}

/// Whatever the server says to it, and if it says nothing: it can have arrived.
#[test]
fn a_sending_without_a_good_answer_ends_what_was_sure_too() {
    for how in [Takes::Refuses, Takes::NoAnswer { has_it: false }, Takes::NoAnswer { has_it: true }, Takes::Lies] {
        let mut c = one_is_empty();
        c.server.takes(how);
        let sent = c.closes_from_the_bitcoin_page();
        c.is_not_sure(1);
        // It arrives later, and only the one that paid is looked at.
        c.server.has(sent.clone(), None);
        c.goes_home();
        c.does(NbkAction::Refresh);
        c.is_not_sure(1);
        c.does(NbkAction::AllBitcoin);
        c.has_the_sum(paid_out(&sent));
    }
}

/// The server took it and shows it later. Both were searched in between, so neither answer is from before the
/// sending: then what one notebook has against the other counts.
#[test]
fn a_notebook_that_lacks_what_another_one_paid_it_is_not_sure() {
    let mut c = one_is_empty();
    c.server.takes(Takes::Pretends);
    let sent = c.closes_from_the_bitcoin_page();
    c.goes_home();
    c.does(NbkAction::AllBitcoin);
    c.is_not_sure(0);
    c.is_not_sure(1);
    c.server.has(sent.clone(), None);
    c.does(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    assert_eq!(c.sure(), [(0, true), (1, false)]);
    c.is_not_sure(1);
    c.does(NbkAction::AllBitcoin);
    c.has_the_sum(paid_out(&sent));
}

impl Case {
    /// Only notebook `number` is looked at, while a job has `out` out. Nothing is sure until that one is back.
    fn looks_while_out(&mut self, number: u32, out: u32) {
        let open = self.open();
        open.while_out(out, || {
            self.does(NbkAction::Open(number));
            self.does(NbkAction::Refresh);
            assert_eq!(self.sure(), [(0, false), (1, false)], "{out} is out");
        });
        let asked = self.server.asked();
        self.until("it is back", Case::still);
        assert_eq!(self.server.asked(), asked, "no server is needed for that");
    }
}

/// The same while a job has one of the two out: neither what that one lacks nor what it has against the other
/// is forgotten.
#[test]
fn a_notebook_that_is_out_does_not_become_sure() {
    let mut c = one_is_empty();
    c.server.takes(Takes::Pretends);
    let sent = c.closes_from_the_bitcoin_page();
    c.goes_home();
    c.does(NbkAction::AllBitcoin);
    c.is_not_sure(1);
    // Only the book of 0 has what 1 lacks.
    c.looks_while_out(1, 0);
    c.is_not_sure(1);
    c.server.has(sent.clone(), None);
    c.looks_while_out(0, 1);
    assert_eq!(c.sure(), [(0, true), (1, false)]);
    c.does(NbkAction::AllBitcoin);
    c.has_the_sum(paid_out(&sent));
}

/// If nobody lacks anything, all are sure again as soon as it is back.
#[test]
fn a_notebook_that_was_out_is_sure_again() {
    for (number, out) in [(0, 1), (1, 0)] {
        let mut c = one_is_empty();
        c.looks_while_out(number, out);
        assert_eq!(c.sure(), [(0, true), (1, true)]);
        c.has_the_sum(HAS);
    }
}

/// The app is left while it is sent, and the answer to it comes after the unlock.
#[test]
fn a_sending_counts_over_a_lock() {
    let mut c = one_is_empty();
    c.does(NbkAction::Open(0));
    c.does(NbkAction::CloseNotebook);
    c.does(NbkAction::CloseToNotebook(1));
    c.makes(NbkAction::ReviewClose);
    c.server.holds(Some(POSTED));
    c.app.tap(NbkAction::SendStep(c.step_review().review.id.clone()));
    c.until("it is on its way", |c| c.server.asked_for(POSTED) == 1);
    c.leaves();
    c.comes_back();
    c.unlocks();
    c.does(NbkAction::AllBitcoin);
    c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
    assert!(c.all().rows.iter().all(|row| !row.is_sure), "{:?}", c.all());
    c.server.holds(None);
    c.until("it is found", |c| c.all().total.is_some());
    c.has_the_sum(paid_out(&c.server.sent()[0]));
    c.asks_nothing_more();
}

/// What was sent is not found, and it pays nobody here: the page says so, and not that it was not searched.
#[test]
fn a_notebook_that_gives_no_answer_says_why_there_is_no_sum() {
    let mut c = two();
    c.server.takes(Takes::Pretends);
    c.closes_to(&stranger(7).0);
    c.makes(NbkAction::ReviewClose);
    c.sends_it();
    c.goes_home();
    c.does(NbkAction::AllBitcoin);
    c.has_no_sum("The total is not complete", NbkWayOut::TryAgain);
    assert_eq!(c.sure(), [(0, false), (1, true)]);
    assert!(c.all().notice.text.contains("Open it to see what"), "{}", c.all().notice.text);
}

impl Case {
    /// The page of the old wallet sends a payment of 7,000 sats to notebook 1.
    fn another_page_sends(&mut self) {
        use crate::app::{PendingBroadcast, PendingPayload};
        let tx = pays(1, spk(1, 3), 7_000);
        self.app.st.pending_broadcast = Some(PendingBroadcast {
            kind: "rebroadcast",
            raw_hex: bitcoin::consensus::encode::serialize_hex(&tx),
            txid: tx.compute_txid().to_string(),
            vsize: tx.vsize(),
            context: String::new(),
            return_screen: Route::NbkList,
            payload: PendingPayload::Rebroadcast { ref_id: String::new() },
        });
        self.app.tap(crate::ConfirmAction::ConfirmBroadcast);
    }

    fn all_are_sent(&self) -> bool {
        !self.app.st.keys.nbk.sendings.on_the_way()
    }
}

/// What the other pages send can pay a notebook too, or spend what it has. While it is on its way each answer
/// is whole for itself, and not sure.
#[test]
fn what_another_page_sends_ends_what_was_sure() {
    let mut c = one_is_empty();
    c.server.holds(Some(POSTED));
    c.another_page_sends();
    c.until("it is on its way", |c| c.server.asked_for(POSTED) == 1);
    c.does(NbkAction::AllBitcoin);
    assert!(c.app.st.keys.nbk.rows.values().all(|row| row.facts.is_whole), "both were searched");
    assert_eq!(c.sure(), [(0, false), (1, false)]);
    c.has_no_sum(SEARCHING, NbkWayOut::Nothing);
    c.server.holds(None);
    c.until("it is found", |c| c.all().total.is_some());
    c.has_the_sum(HAS + 7_000);
    c.asks_nothing_more();
}

/// The look asked before the sending began, and the server answers after it ended. It counts from its question.
#[test]
fn a_look_counts_from_its_first_question() {
    let mut c = one_is_empty();
    c.app.tap(UiAction::NavBack);
    c.server.takes(Takes::Pretends); // the answer lacks it
    c.waits_with_the_keys(NbkAction::RefreshList);
    c.another_page_sends();
    c.until("it is sent", |c| c.server.sent().len() == 1 && c.all_are_sent());
    c.server.holds(None);
    c.until("all is done", Case::still);
    assert!(c.app.st.keys.nbk.rows[&0].facts.is_whole);
    assert!(!c.sure()[0].1, "{:?}", c.all());
}

/// Another network, and back, while it is on its way.
#[test]
fn a_sending_counts_over_another_wallet() {
    let mut c = one_is_empty();
    c.server.holds(Some(POSTED));
    c.another_page_sends();
    c.until("it is on its way", |c| c.server.asked_for(POSTED) == 1);
    c.app.tap(SettingsAction::SetNetwork("signet".into()));
    c.step();
    c.app.tap(SettingsAction::SetNetwork("regtest".into()));
    c.until("the notebooks are open", |c| c.list().rows.len() == 2);
    c.does(NbkAction::AllBitcoin);
    assert!(c.app.st.keys.nbk.rows.values().all(|row| row.facts.is_whole), "both were searched");
    assert_eq!(c.sure(), [(0, false), (1, false)]);
    c.server.holds(None);
    c.until("it is found", |c| c.all().total.is_some());
    c.has_the_sum(HAS + 7_000);
}

/// What is given up is lost: it is waited for no longer, here and where it would have arrived.
#[test]
fn what_is_given_up_ends_the_waiting_of_both() {
    let mut c = one_is_empty();
    c.server.takes(Takes::NoAnswer { has_it: false });
    let sent = c.closes_from_the_bitcoin_page();
    c.goes_home();
    c.does(NbkAction::AllBitcoin);
    c.has_no_sum("The total is not complete", NbkWayOut::TryAgain);
    assert_eq!(c.all().notice.text, "Something in 1 notebook is not clear yet. Open it to see what.");
    c.does(NbkAction::Open(0));
    c.does(NbkAction::Refresh);
    c.does(NbkAction::GiveUp(id_of(&sent)));
    c.does(NbkAction::AllBitcoin);
    c.has_the_sum(HAS);
}

/// No page gives anything to a server without that.
#[test]
fn every_worker_that_sends_counts_as_a_sending() {
    for file in [include_str!("screens/confirm.rs"), include_str!("screens/ui.rs")] {
        for worker in file.split("std::thread::spawn(").skip(1).filter(|worker| worker.contains(".broadcast(")) {
            let before = worker.split(".broadcast(").next().unwrap();
            assert!(before.contains("let _sending = sending;"), "{before}");
        }
    }
    let here = [include_str!("pending.rs"), include_str!("nbk.rs"), include_str!("nbk_work.rs"), include_str!("nbk_write.rs"), include_str!("nbk_acts.rs")];
    assert!(here.iter().all(|file| !file.contains(".broadcast(")));
}

// --- what the page to close a notebook says ---

/// A phrase pasted by mistake is in no text of the page, and is gone as soon as the app is left.
#[test]
fn what_is_typed_by_mistake_is_not_repeated_and_goes_when_the_app_is_left() {
    let mut c = two();
    c.closes_to(PHRASE);
    let page = c.cl();
    assert_eq!(page.refused, Some(NbkRefused::Recipients));
    let stands_there = page.address.as_str() == PHRASE;
    assert!(stands_there, "it can be corrected");
    let says = [&page.refused_notice.title, &page.refused_notice.text, &page.refused_short, &page.title, &page.intro];
    let word = PHRASE.split(' ').next().unwrap();
    assert!(says.iter().all(|text| !text.contains(word)), "{says:?}");
    assert!(!format!("{:?}", c.app.st.view).contains(word));
    // Also where the key store cannot show that it has the phrase, so that the app keeps it.
    let alive = Arc::new(AtomicBool::new(true));
    crate::app::away::leave(&c.app.st.keys.material, &c.app.st.poster, &alive, LONG, |_, _| Ok(false));
    c.step();
    assert!(c.app.st.has_material() && c.cl().address.is_empty() && c.app.st.keys.nbk.cards.is_empty());
    c.comes_back();
    assert!(c.cl().address.is_empty());
}

#[test]
fn the_only_choice_is_made_from_the_start() {
    let mut c = with(HAS, vec![]);
    c.does(NbkAction::CloseNotebook);
    assert_eq!((c.cl().to, c.cl().can_review, c.cl().notebooks.len()), (NbkCloseTo::Address, false, 0));
    assert_eq!((c.cl().refused.clone(), c.cl().refused_short.as_str()), (Some(NbkRefused::NobodyChosen), "Paste or type the address first."));
    c.does(NbkAction::CloseToAddress(stranger(7).0.as_str().into()));
    assert!(c.cl().can_review);
    c.leaves();
    c.comes_back();
    c.unlocks();
    c.until("all is done", Case::still);
    assert_eq!((c.on(), c.cl().to, c.cl().address.as_str()), (Route::NbkClose, NbkCloseTo::Address, ""));
}

/// What a waiting transaction uses is not in the notebook any more, so the sum card adds up without it.
#[test]
fn what_waits_is_beside_the_sum_and_not_in_it() {
    let mut c = with(HAS, vec![]);
    // An end made on another device waits, so nothing of this one is behind it.
    let end = made_elsewhere(&c.server, |writer, _, book| {
        let Ok(end) = app_core::notebook_pay::end(writer, book, &[], spk(1, 1).as_bytes(), two_sats()) else { panic!() };
        end.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(end, None);
    c.server.has(pays(3, spk(0, 3), 50_000), Some(101));
    c.does(NbkAction::Refresh);
    c.closes_to(&stranger(7).0);
    let page = c.cl();
    assert!(page.waiting_text.contains("tied up"), "{page:?}");
    let sum = page.fee.unwrap() + page.arrives.unwrap() + page.stays.sats;
    assert_eq!(page.in_notebook, Some(sum), "{page:?}");
}

/// One reason where one is sure, and both where something of it waits.
#[test]
fn too_little_to_close_says_why() {
    let mut c = with(600, vec![]);
    c.server.names_a_fee_of(20);
    c.closes_to(&stranger(7).0);
    assert_eq!(c.cl().refused, Some(NbkRefused::NotEnoughBitcoin));
    assert_eq!(c.cl().refused_short, "Its bitcoin does not cover the network fee now.");
    assert!(!c.cl().refused_notice.text.contains("block"), "{}", c.cl().refused_notice.text);
    use crate::copy::notebooks_cards::close_too_little;
    assert_eq!(close_too_little(&NbkRefused::NoBitcoin, Some(0), false).unwrap().1, "It has no bitcoin to move.");
    for (why, has, waits) in [(NbkRefused::NotEnoughBitcoin, Some(600), true), (NbkRefused::NoBitcoin, None, false), (NbkRefused::NoBitcoin, Some(600), false), (NbkRefused::WaitForABlock, Some(600), false)] {
        assert_eq!(close_too_little(&why, has, waits), None, "{why:?}");
    }
}

/// An end needs no name of a card, so the page does not wait for it. If the engine ever does, the way there is said
/// here, and not on the page that has the field.
#[test]
fn a_card_without_a_name_does_not_stop_closing() {
    use crate::copy::notebooks_cards::{close_refused, close_refused_short};
    let mut c = opened();
    let card = own_card(&c.server, app_core::notebook_cards::RecordAs::Hash);
    c.server.has(card, Some(101));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    let waits = c.page().waits_for.iter().find(|w| w.why == NbkWhy::CardNameNeeded).expect("it asks for the name").clone();
    assert!(!waits.notice.text.contains("Go back"), "{}", waits.notice.text);
    c.closes_to(&stranger(7).0);
    c.makes(NbkAction::ReviewClose);
    c.sends_it();
    for why in [NbkRefused::NotebookWaits { why: NbkWhy::CardNameNeeded }, NbkRefused::OwnCardsWait { why: NbkWhy::CardNameNeeded }] {
        let notice = close_refused(&why);
        assert!(notice.button.is_empty() && notice.text.contains("Go back to the notebook and type it there"), "{}", notice.text);
        assert_eq!(close_refused_short(&why), "Type the card name on the notebook page first.");
    }
}

/// The button of a search that nobody saw end leads to where the server is chosen. Looking again does not.
#[test]
fn another_server_is_chosen_in_the_settings() {
    let mut c = opened();
    c.server.lacks(&payment(0));
    c.node_does(Job::List, None, false);
    c.does(NbkAction::AllBitcoin);
    c.node_does(Job::List, None, false);
    c.has_no_sum("Maybe not everything was found", NbkWayOut::Settings);
    c.app.tap(UiAction::SelectTab(ShellTab::Settings));
    assert_eq!(c.on(), Route::Settings);
}

/// A notebook that was just found is shown from the disk, before a server answers for it. That says nothing of what
/// another one lacks.
#[test]
fn what_is_read_from_the_disk_makes_no_other_notebook_sure() {
    use super::super::super::nbk_facts::Facts;
    let mut c = one_is_empty();
    c.server.takes(Takes::Pretends);
    c.closes_from_the_bitcoin_page();
    c.goes_home();
    c.does(NbkAction::AllBitcoin);
    c.is_not_sure(1);
    let found = app_core::notebook_store::IndexRow { number: 2, name: "Notebook 3".into(), archived: false, balance_sats: 0, notes: 0 };
    let id = c.open().id;
    c.app.st.notebooks_said(id, News::Seen(Box::new(Facts::from_disk(&found, None, NbkStatus::NotAsked, false))));
    c.step();
    assert_eq!(c.all().rows.len(), 3);
    c.is_not_sure(1);
}
