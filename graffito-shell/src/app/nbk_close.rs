//! Closing a notebook, the sats that came with notes, and the bitcoin of all notebooks, on the shell
//! thread. The work is in `nbk_steps.rs`; the review and what follows it are those of a card
//! ([`Signed`], [`State::send_step`]).
//!
//! Every amount is what the engine said: before the review of a transaction that nobody signed, and
//! on the review of the signed bytes. Nothing is added up here. A question is asked before
//! anything is signed, and only the answer to it becomes an agreement.

use app_core::notes_core::address::Recipient;

use super::super::super::nbk_facts::not_read;
use super::super::super::nbk_work::{Estimated, Goal, RestTo, StepWanted};
use super::super::*;
use super::{Signed, State};
use crate::copy::notebooks::{name_server, notice_names_server};
use crate::copy::notebooks_cards as text;
use crate::copy::notebooks_write::{question, PREPARING};
use crate::secret::Secret;

/// The page "Close notebook", or that about the sats that came with notes.
pub(super) struct Step {
    number: u32,
    choice: Choice,
    /// The number of the estimate that was asked for last, until it is there.
    asking: Option<u64>,
    said: Option<Result<Box<Estimated>, NbkRefused>>,
    /// Why the last review was not made, or not sent.
    refused: Option<NbkRefused>,
    /// The lost ones that `NbkAsk::PayAgain` is about now. Empty: it is not open.
    asked: Vec<Txid>,
}

enum Choice {
    Close {
        to: NbkCloseTo,
        address: Secret,
        /// Of that address, if it can be paid on this network.
        script: Option<Vec<u8>>,
    },
    Received,
}

impl Step {
    fn new(number: u32, choice: Choice) -> Self {
        Step { number, choice, asking: None, said: None, refused: None, asked: Vec::new() }
    }

    /// The page that it is on.
    pub fn page(&self) -> Route {
        match self.choice {
            Choice::Close { .. } => Route::NbkClose,
            Choice::Received => Route::NbkReceivedSats,
        }
    }

    /// What was said is about something else now: no answer to it counts, and no yes is left.
    pub fn starts_anew(&mut self) {
        (self.asking, self.said, self.refused, self.asked) = Default::default();
    }

    /// `None`: the owner has not chosen where the bitcoin goes.
    fn goal(&self) -> Option<Goal> {
        Some(match &self.choice {
            Choice::Received => Goal::MoveReceived,
            Choice::Close { to: NbkCloseTo::NotChosen, .. } => return None,
            Choice::Close { to: NbkCloseTo::Notebook { number }, .. } => Goal::Close(RestTo::Notebook(*number)),
            Choice::Close { to: NbkCloseTo::Address, script, .. } => Goal::Close(RestTo::Script(script.clone()?)),
        })
    }

    /// What is missing on the page itself.
    fn lacks(&self) -> Option<NbkRefused> {
        match &self.choice {
            _ if self.goal().is_some() => None,
            Choice::Close { to: NbkCloseTo::Address, address, .. } if !address.as_str().trim().is_empty() => Some(NbkRefused::Recipients),
            Choice::Close { .. } | Choice::Received => Some(NbkRefused::NobodyChosen),
        }
    }
}

#[cfg(test)]
impl super::Cards {
    /// A page that took an address that it should not take.
    pub fn close_to_for_tests(&mut self, to: Vec<u8>) {
        if let Some(Step { choice: Choice::Close { script, .. }, .. }) = &mut self.step {
            *script = Some(to);
        }
    }

    /// What the page says it would do, as if the server had said so.
    pub fn estimates_for_tests(&mut self, said: Estimated) {
        self.step.as_mut().expect("the page is open").said = Some(Ok(Box::new(said)));
    }

    /// The last review of the page was refused.
    pub fn refuses_step_for_tests(&mut self, why: NbkRefused) {
        self.step.as_mut().expect("the page is open").refused = Some(why);
    }
}

/// Whether the review is still offered: the engine makes the step that comes first, or what failed
/// can be over by now. Everything else has a way out in its notice.
fn may_try(why: &NbkRefused) -> bool {
    matches!(
        why,
        NbkRefused::JoinFirst | NbkRefused::PayToNotebookFirst | NbkRefused::LookAgain | NbkRefused::ServerMissing | NbkRefused::NoRandomNumbers
    )
}

impl State {
    pub(super) fn on_step(&mut self, a: NbkAction) {
        match a {
            NbkAction::CloseNotebook if self.view.ui.screen == Route::NbkNotebook => self.open_closing(),
            NbkAction::CloseToNotebook(other) => {
                if self.keys.nbk.takes_the_rest(other) {
                    self.choose_rest(NbkCloseTo::Notebook { number: other }, Secret::default(), None);
                }
            }
            NbkAction::CloseToAddress(typed) => {
                let script = Recipient::parse(self.network, typed.as_str()).ok().map(|to| to.spk);
                self.choose_rest(NbkCloseTo::Address, typed, script);
            }
            NbkAction::ReceivedSats if self.leads_to_received() => {
                let nbk = &mut self.keys.nbk;
                let Some(number) = nbk.shown.filter(|number| nbk.rows.contains_key(number)) else { return };
                nbk.cards.step = Some(Step::new(number, Choice::Received));
                self.view.ui.screen = Route::NbkReceivedSats;
                self.ask_estimate();
            }
            NbkAction::ReviewClose | NbkAction::MoveReceived => {
                let page = if matches!(a, NbkAction::ReviewClose) { Route::NbkClose } else { Route::NbkReceivedSats };
                self.review_step(page);
            }
            _ => {}
        }
    }

    /// From the settings of the card always, and from the page to record one only if that waits for it.
    fn leads_to_received(&self) -> bool {
        match self.view.ui.screen {
            Route::NbkCardSettings => true,
            Route::NbkRecordCard => self.keys.nbk.cards.recording.as_ref().is_some_and(super::Recording::waits_for_received),
            _ => false,
        }
    }

    fn open_closing(&mut self) {
        let nbk = &mut self.keys.nbk;
        let Some(number) = nbk.shown.filter(|number| nbk.rows.contains_key(number)) else { return };
        // Without another one there is only one choice.
        let to = if nbk.others_for_the_rest(number).is_empty() { NbkCloseTo::Address } else { NbkCloseTo::NotChosen };
        let choice = Choice::Close { to, address: Secret::default(), script: None };
        nbk.cards.step = Some(Step::new(number, choice));
        self.view.ui.screen = Route::NbkClose;
    }

    fn choose_rest(&mut self, chosen: NbkCloseTo, typed: Secret, of_it: Option<Vec<u8>>) {
        let cards = &mut self.keys.nbk.cards;
        let Some(step) = cards.step.as_mut().filter(|_| self.view.ui.screen == Route::NbkClose) else { return };
        let Choice::Close { to, address, script } = &mut step.choice else { return };
        if *to == chosen && *address == typed && (chosen != NbkCloseTo::Address || step.said.is_some() || step.asking.is_some()) {
            return; // the same once more
        }
        (*to, *address, *script) = (chosen, typed, of_it);
        cards.making = None; // it would go somewhere else
        self.ask_estimate();
    }

    /// What the step on the page would do. Nothing is signed for it.
    fn ask_estimate(&mut self) {
        let nbk = &mut self.keys.nbk;
        let Some(step) = &mut nbk.cards.step else { return };
        step.starts_anew();
        let (number, Some(goal)) = (step.number, step.goal()) else { return };
        let turn = nbk.write.next_turn();
        step.asking = Some(turn);
        nbk.says(|open| open.says_estimate(StepWanted { turn, number, notebook: String::new(), goal, agreed: Vec::new() }));
        self.start_card_job(Job::Step(number));
    }

    pub(in super::super) fn estimated(&mut self, turn: u64, said: Result<Box<Estimated>, NbkRefused>) {
        if let Some(step) = self.keys.nbk.cards.step.as_mut().filter(|step| step.asking == Some(turn)) {
            (step.asking, step.said) = (None, Some(said));
        }
    }

    /// Somebody looked at the notebook, as the notice said: what comes next is asked anew.
    pub(in super::super) fn step_looked(&mut self, number: u32) {
        let cards = &self.keys.nbk.cards;
        let is_on_page = cards.step.as_ref().is_some_and(|step| step.number == number && step.page() == self.view.ui.screen);
        // A question or a review that is being made is about what the owner sees.
        if is_on_page && cards.making.is_none() && cards.step.as_ref().is_some_and(|step| step.asked.is_empty() && step.asking.is_none()) {
            self.ask_estimate();
        }
    }

    /// The notebooks are open again: after another server with the choice of before, after a lock
    /// without it. No server is asked by an unlock.
    pub(super) fn step_again(&mut self) {
        match (self.view.ui.screen, self.keys.nbk.cards.step.is_some()) {
            (Route::NbkClose | Route::NbkReceivedSats, true) => self.ask_estimate(),
            (Route::NbkClose, false) => {
                self.view.ui.screen = Route::NbkNotebook;
                self.open_closing();
            }
            (Route::NbkReceivedSats, false) => self.view.ui.screen = Route::NbkNotebook,
            _ => {}
        }
    }

    /// The job ended, or never ran, and said nothing of it.
    pub(super) fn step_without_answer(&mut self, number: u32) {
        let cards = &mut self.keys.nbk.cards;
        let Some(step) = cards.step.as_mut().filter(|step| step.number == number) else { return };
        if step.asking.take().is_some() {
            step.said = Some(Err(NbkRefused::ServerMissing));
        }
        if let Some(turn) = cards.making.as_ref().filter(|making| making.from == step.page()).map(|making| making.turn) {
            self.step_reviewed(turn, Err(NbkRefused::ServerMissing));
        }
    }

    fn review_step(&mut self, page: Route) {
        let Some(step) = self.keys.nbk.cards.step.as_ref().filter(|_| self.view.ui.screen == page) else { return };
        let number = step.number;
        // As the page is now, which can be newer than the one that was seen.
        let offered = match page {
            Route::NbkClose => self.close_page(step).is_some_and(|view| view.can_review),
            Route::NbkReceivedSats => {
                self.received_page(step).is_some_and(|view| view.can_move && matches!(view.state, NbkReceived::CanMove { .. }))
            }
            _ => false,
        };
        if !offered {
            return;
        }
        // Nothing is signed beside something lost without a yes.
        let lost = self.keys.nbk.may_still_arrive(number);
        match &mut self.keys.nbk.cards.step {
            Some(step) if !lost.is_empty() => step.asked = lost,
            _ => self.sign_step(Vec::new()),
        }
    }

    /// The answer to `NbkAsk::PayAgain`: about those that it was asked of.
    pub(in super::super) fn answer_step(&mut self, ask: NbkAsk, answer: NbkAnswer) {
        let step = self.keys.nbk.cards.step.as_mut().filter(|step| ask == NbkAsk::PayAgain && !step.asked.is_empty());
        let Some(step) = step.filter(|step| step.page() == self.view.ui.screen) else { return };
        match answer {
            NbkAnswer::PayAgain => {
                let agreed = std::mem::take(&mut step.asked);
                self.sign_step(agreed);
            }
            NbkAnswer::NotNow => step.asked.clear(),
            _ => {} // no answer to this
        }
    }

    /// Asks a worker for the signed bytes and their page. Nothing leaves the device.
    fn sign_step(&mut self, agreed: Vec<Txid>) {
        let nbk = &mut self.keys.nbk;
        let Some(step) = &mut nbk.cards.step else { return };
        let (number, Some(goal), Some(row)) = (step.number, step.goal(), nbk.rows.get(&step.number)) else { return };
        let turn = nbk.write.next_turn();
        (step.refused, step.asking) = (None, None);
        nbk.cards.making = Some(Signed { turn, number, from: step.page(), high_fee: None });
        let notebook = row.facts.row.name.clone();
        nbk.says(|open| open.says_step(StepWanted { turn, number, notebook, goal, agreed }));
        self.start_card_job(Job::Step(number));
    }

    /// The answer of a worker. If the owner has gone on since, its bytes are dropped.
    pub(in super::super) fn step_reviewed(&mut self, turn: u64, made: Result<Box<NbkStepReviewView>, NbkRefused>) {
        let nbk = &mut self.keys.nbk;
        let making = nbk.cards.making.take_if(|making| making.turn == turn);
        match (making, made) {
            (Some(signed), Ok(page)) => self.show_step(signed, page),
            (None, Ok(page)) => self.drop_bytes(page.review.number, turn),
            (Some(signed), Err(why)) => {
                // The look has found something lost that the page did not know: it is asked now.
                let asks = why == NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold };
                let lost = if asks { nbk.may_still_arrive(signed.number) } else { Vec::new() };
                // Nothing is there to ask about: it is over by now, and another look says so.
                let why = if asks && lost.is_empty() { NbkRefused::LookAgain } else { why };
                if let Some(step) = &mut nbk.cards.step {
                    (step.refused, step.asked) = (Some(why).filter(|_| lost.is_empty()), lost);
                }
            }
            (None, Err(_)) => {}
        }
    }

    /// Nothing of the reviewed step went out: its page is there again, and says why. `false`: there is none.
    pub(super) fn step_is_back(&mut self, why: &NbkRefused) -> bool {
        let Some(step) = &mut self.keys.nbk.cards.step else { return false };
        // A look found something lost while the review was open. The next review asks about it.
        let asks = *why == NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold };
        step.refused = Some(if asks { NbkRefused::LookAgain } else { why.clone() });
        self.view.ui.screen = step.page();
        true
    }

    // --- the pages ---

    pub(super) fn paint_step(&mut self) {
        let step = self.keys.nbk.cards.step.as_ref();
        let (close, received) = (step.and_then(|step| self.close_page(step)), step.and_then(|step| self.received_page(step)));
        *self.view.nbk_close = close.unwrap_or_default();
        *self.view.nbk_received_sats = received.unwrap_or_default();
    }

    /// Why nothing can be reviewed now, whatever was chosen; and then why this cannot.
    fn why_no_step(&self, step: &Step) -> (Option<NbkRefused>, Option<NbkRefused>) {
        let waits = self.notebook_waits(step.number, false);
        let said = || step.said.as_ref().and_then(|said| said.as_ref().err());
        (waits, step.lacks().or_else(|| step.refused.as_ref().or_else(said).cloned()))
    }

    fn close_page(&self, step: &Step) -> Option<NbkCloseView> {
        let Choice::Close { to, address, .. } = &step.choice else { return None };
        let nbk = &self.keys.nbk;
        let (facts, own_node) = (&nbk.rows.get(&step.number)?.facts, nbk.own_node());
        let (waits, refused) = self.why_no_step(step);
        let making = nbk.cards.making.is_some();
        let offered = waits.is_none() && refused.as_ref().map_or(step.said.is_some(), may_try);
        let can_review = step.goal().is_some() && offered && !making && step.asked.is_empty();
        let refused = waits.or(refused);
        let said = step.said.as_ref().and_then(|said| said.as_ref().ok()).filter(|_| refused.is_none());
        let (fee, arrives) = (said.map(|said| said.fee), said.map(|said| said.arrives));
        let mut stays = said.map(|said| said.stays.clone()).unwrap_or_default();
        let behind = stays.coins.iter().filter(|coin| coin.why != NbkWhyStays::BeingSpent).count();
        stays.text = text::close_stays(&stays.coins, stays.sats);
        let mut lines = vec![text::sum_line(NbkSum::InNotebook, facts.row.sats), text::sum_line(NbkSum::NetworkFee, fee)];
        lines.extend((behind > 0).then(|| text::sum_line(NbkSum::StaysBehind, Some(stays.sats))));
        lines.push(text::sum_line(NbkSum::Arrives, arrives));
        let some_waits = !facts.incoming.is_empty() || !facts.page.waiting.is_empty();
        let (notice, short) = match &refused {
            None => Default::default(),
            Some(NbkRefused::NobodyChosen) if *to == NbkCloseTo::Address => (text::close_refused(&NbkRefused::NobodyChosen), text::CLOSE_NO_ADDRESS.into()),
            Some(why) => match text::close_too_little(why, facts.row.sats, some_waits) {
                Some((notice, short)) => (notice, short.into()),
                None => (text::close_refused(why), text::close_refused_short(why)),
            },
        };
        Some(NbkCloseView {
            number: step.number,
            name: facts.row.name.clone(),
            title: text::close_title(&facts.row.name),
            intro: text::CLOSE_INTRO.into(),
            to: *to,
            notebooks: nbk.others_for_the_rest(step.number),
            fields: NbkFields::Typing,
            address: address.clone(),
            in_notebook: facts.row.sats,
            fee,
            arrives,
            lines,
            stays_detail: text::close_stays_detail(&stays),
            stays,
            waiting_text: text::close_waiting(said.and_then(|said| said.being_spent)),
            arriving_text: text::CLOSE_ARRIVING.into(),
            contacts_text: text::CLOSE_CONTACTS.into(),
            // Also while it is made: the page says that beside the button.
            review_button: text::REVIEW.into(),
            can_review,
            refused_notice: notice_names_server(notice, own_node),
            refused_short: name_server(&short, own_node),
            refused,
            pay_again: match &step.asked {
                lost if lost.is_empty() => NbkQuestion::default(),
                lost if lost.iter().all(|id| facts.lost_moves.contains(id)) => text::move_again(true),
                _ => question(NbkAsk::PayAgain, &[]),
            },
        })
    }

    fn received_page(&self, step: &Step) -> Option<NbkReceivedSatsView> {
        let Choice::Received = step.choice else { return None };
        let nbk = &self.keys.nbk;
        let (facts, own_node) = (&nbk.rows.get(&step.number)?.facts, nbk.own_node());
        let (waits, refused) = self.why_no_step(step);
        let mut refused = waits.or(refused);
        let said = step.said.as_ref().and_then(|said| said.as_ref().ok()).filter(|_| refused.is_none());
        let state = match said {
            _ if refused.is_some() => NbkReceived::Refused,
            None => NbkReceived::NotAsked,
            Some(said) if said.coins > 0 => NbkReceived::CanMove { more: said.more },
            Some(said) if said.unconfirmed || said.being_spent.is_some() => {
                refused = Some(NbkRefused::WaitForABlock);
                NbkReceived::Refused
            }
            Some(said) if said.small.0 > 0 => NbkReceived::TooSmall,
            Some(_) => NbkReceived::Nothing,
        };
        let moves = said.filter(|_| matches!(state, NbkReceived::CanMove { .. }));
        let (notes, sats) = match (state, said) {
            (NbkReceived::CanMove { .. }, Some(said)) => (Some(said.coins), Some(said.spent)),
            (NbkReceived::TooSmall | NbkReceived::Nothing, Some(said)) => (Some(said.small.0), Some(said.small.1)),
            _ => (None, None),
        };
        let (fee, added) = (moves.map(|said| said.fee), moves.map(|said| said.arrives));
        let name = &facts.row.name;
        let (title, intro) = text::received(state, name, notes, sats);
        let (go, leave) = text::received_buttons(state);
        let asked = &step.asked;
        let making = nbk.cards.making.is_some();
        Some(NbkReceivedSatsView {
            number: step.number,
            name: name.clone(),
            state,
            title: title.into(),
            intro,
            notes,
            sats,
            fee,
            added,
            lines: text::received_lines(state, sats, fee, added),
            stays: said.map(|said| said.stays.clone()).unwrap_or_default(),
            warning: if moves.is_some() { text::RECEIVED_WARNING.into() } else { String::new() },
            detail: text::received_detail(state).into(),
            move_button: if making && !go.is_empty() { PREPARING } else { go }.into(),
            leave_button: leave.into(),
            refused_notice: refused.as_ref().map(|why| notice_names_server(text::move_refused(why), own_node)).unwrap_or_default(),
            refused,
            can_move: moves.is_some() && !making && asked.is_empty(),
            pay_again: if asked.is_empty() { NbkQuestion::default() } else { text::move_again(asked.iter().all(|id| facts.lost_moves.contains(id))) },
            steps_text: text::received_steps(state),
        })
    }

    // --- the bitcoin of all notebooks ---

    pub(in super::super) fn open_all_bitcoin(&mut self) {
        if self.keys.nbk.about.is_none() {
            return; // no wallet with notebooks
        }
        self.view.ui.screen = Route::NbkBitcoin;
        self.try_to_open_again();
        self.search_all();
    }

    /// The page of all bitcoin, when nothing runs any more: something was sent since the last answers were asked
    /// for, so all are asked once more. Once for each sending, whatever comes of it.
    pub(in super::super) fn search_for_what_was_sent(&mut self) {
        let nbk = &mut self.keys.nbk;
        let now = nbk.sendings.count();
        let runs = nbk.sendings.on_the_way() || !nbk.busy.is_empty() || !nbk.waiting.is_empty();
        if self.view.ui.screen != Route::NbkBitcoin || !nbk.ready || runs || nbk.searched_for == now {
            return;
        }
        nbk.searched_for = now;
        if nbk.rows.values().any(|row| row.facts.is_whole && row.facts.asked != now) {
            self.search_all();
        }
    }

    fn search_all(&mut self) {
        self.keys.nbk.stale = true;
        if !self.keys.nbk.busy.contains(&Job::Further) {
            self.look_at_notebooks(Job::List);
        }
        // That one leaves the archived ones out, and one that was closed can get bitcoin again.
        let archived = self.keys.nbk.rows.iter().filter(|(_, row)| row.facts.archived).map(|(number, _)| *number);
        for number in archived.collect::<Vec<_>>() {
            self.look_at_notebooks(Job::One { number, whole: false });
        }
    }
}

impl Notebooks {
    /// A sending ended, however it did.
    pub(in crate::app) fn sending_ended(&mut self) {
        self.stale = true;
    }

    /// Whether the last answer says all of it: nothing was sent since it was asked for, and no other notebook
    /// has something of it that is not there.
    fn is_whole(&self, row: &Row) -> bool {
        row.facts.is_whole && self.is_of_now(row) && !self.lacking.contains(&row.facts.row.number)
    }

    fn is_of_now(&self, row: &Row) -> bool {
        !self.sendings.on_the_way() && row.facts.asked == self.sendings.count()
    }

    /// The notebooks that can take the bitcoin of `number`: the others in the list whose book can be read.
    fn others_for_the_rest(&self, number: u32) -> Vec<NbkCloseChoice> {
        let good = |row: &&Row| {
            let row = &row.facts;
            row.row.number != number && !row.archived && !row.not_read && !matches!(row.row.status, NbkStatus::NotReadable { .. })
        };
        let choice = |row: &Row| NbkCloseChoice { number: row.facts.row.number, name: row.facts.row.name.clone() };
        self.rows.values().filter(good).map(choice).collect()
    }

    fn takes_the_rest(&self, other: u32) -> bool {
        self.cards.step.as_ref().is_some_and(|step| self.others_for_the_rest(step.number).iter().any(|choice| choice.number == other))
    }

    /// Whether the notebook is asked about now, or will be.
    fn looks_at(&self, number: u32) -> bool {
        let is_it = |job: &Job| matches!(job, Job::One { number: n, .. } | Job::Write(n) if *n == number);
        self.busy.iter().any(is_it) || self.again.iter().any(is_it) || self.waiting.keys().any(is_it)
    }

    /// All of them, also the archived ones. What could not be read is not known, whatever it had before, and
    /// what was not searched since the unlock is not sure.
    pub(in super::super) fn all_bitcoin(&self) -> NbkBitcoinView {
        if self.about.is_none() {
            return NbkBitcoinView::default(); // no wallet with notebooks
        }
        let row = |row: &Row| {
            let number = row.facts.row.number;
            let is_read = !row.facts.not_read && !not_read(row.facts.row.status);
            NbkBitcoinRow {
                number,
                name: row.facts.row.name.clone(),
                sats: row.facts.row.sats.filter(|_| is_read),
                line: String::new(),
                archived: row.facts.archived,
                is_sure: is_read && self.is_whole(row) && row.looking.is_none() && !self.looks_at(number),
            }
        };
        let own_node = self.own_node();
        let searches = self.looks_at_list() || self.sendings.on_the_way() || self.rows.iter().any(|(number, row)| row.looking.is_some() || self.looks_at(*number));
        let not_whole = match (self.closed(), self.list) {
            (Some(why), _) => Some(NbkNotWhole::Status(why)),
            _ if searches => Some(NbkNotWhole::Status(NbkStatus::Searching { first: self.rows.is_empty(), own_node })),
            (None, NbkStatus::SearchStopped { .. } | NbkStatus::UpToDate) if self.more => Some(NbkNotWhole::More),
            (None, NbkStatus::UpToDate) => self.maybe_more.then_some(NbkNotWhole::EndNotSeen),
            (None, why) => Some(NbkNotWhole::Status(why)),
        };
        // Another try helps those that got no answer. Where only the end was not seen it does not.
        let unsure = || self.rows.values().filter(|row| !self.is_whole(row));
        let no_answer = unsure().filter(|row| !row.facts.is_whole && !row.facts.end_not_seen).count() as u32;
        let why = if unsure().next().is_none() || unsure().any(|row| !self.is_of_now(row) || !is_answered(row.facts.row.status)) {
            NbkWhyNotSure::Search
        } else if unsure().all(|row| row.facts.end_not_seen) {
            NbkWhyNotSure::EndNotSeen
        } else if no_answer > 0 {
            // What another one lacks then is of these, whose pages say it.
            NbkWhyNotSure::NoAnswer(no_answer)
        } else {
            NbkWhyNotSure::Search
        };
        let mut view = NbkBitcoinView::of(self.rows.values().map(row).collect(), not_whole, why);
        // That one is always about the owner's node, and says itself what it is.
        if view.notice.way_out != NbkWayOut::Settings {
            view.notice = notice_names_server(view.notice, own_node);
        }
        view
    }
}

/// Whether a server answered for the notebook the last time.
fn is_answered(status: NbkStatus) -> bool {
    match status {
        NbkStatus::UpToDate | NbkStatus::NeedsOwner => true,
        NbkStatus::NotAsked
        | NbkStatus::Searching { .. }
        | NbkStatus::SearchStopped { .. }
        | NbkStatus::ServerUnreachable { .. }
        | NbkStatus::NodeCannot { .. }
        | NbkStatus::NotReadable { .. } => false,
    }
}
