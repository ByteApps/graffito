//! The own card and the contacts of the new notebooks, on the shell thread: which page is open,
//! what is typed there, and what the pages say. The work is in `nbk_people.rs` and `nbk_own.rs`.
//!
//! An answer or a tap counts only for what its page showed: the card by its hash, the question
//! with its cards, the look by its number. "Compared" comes only from the owner's tap, and what is
//! shown of a contact is what was saved. What a page holds goes when it is left
//! ([`State::settle_cards`]) and at a lock, except for a card out of a file ([`Picked`]).

use app_core::notebook_cards::NotAccepted;
use app_core::notebook_store::clean_contact_name;
use app_core::notes_core::note_format::card::CardHash;
use app_core::notes_core::note_format::contact::PlacedCard;
use app_core::notes_core::note_format::hand_over::CardPointer;
use app_core::notes_core::note_format::parse::Txid;

use super::super::nbk_card_facts::{not_accepted, other_in};
use super::super::nbk_facts::set_sender;
use super::super::nbk_work::{CardGiven, CardLook, GivenCard, Known, NewCardWanted, OwnCardPage, People};
use super::write::Person;
use super::*;
use crate::copy::notebooks::{name_server, notice_names_server};
use crate::copy::notebooks_cards as text;
use crate::copy::notebooks_write::question;
use crate::secret::Secret;

/// Closing a notebook, the sats that came with notes, and the bitcoin of all.
#[path = "nbk_close.rs"]
mod close;

/// No card, link or file is longer (docs/NOTE-FORMAT.md 7.7): what is, no worker sees.
const LONGEST_CARD: usize = 4_096;

/// The page to record a card.
struct Recording {
    number: u32,
    which: NbkWhichCard,
    form: NbkCardForm,
    /// Back leads there.
    from: Route,
    name: Secret,
    refused: Option<NbkNoCard>,
    /// The question about the gone cards is open.
    asks_gone: bool,
    /// The lost ones that `NbkAsk::PayAgain` is about now. Empty: it is not open.
    asked: Vec<Txid>,
    /// The gone cards that the owner said yes to before that question, or before what is being made.
    despite: Vec<CardHash>,
}

impl Recording {
    /// No question is open, and no yes is left of one.
    fn ask_nothing(&mut self) {
        (self.asks_gone, self.asked, self.despite) = Default::default();
    }

    /// The card was refused for the sats that came with notes: those are moved first.
    fn waits_for_received(&self) -> bool {
        self.refused == Some(NbkNoCard::Refused { why: NbkRefused::EmptyMailboxFirst })
    }
}

/// The page for a card that came in.
struct Adding {
    turn: u64,
    /// The notebook that looks: [`Job::Card`].
    reader: u32,
    whose: Option<u32>,
    text: Secret,
    looked: Option<CardLook>,
    looking: bool,
    name: Secret,
    /// Why the last tap on "add" did nothing.
    bad_name: bool,
    /// It was behind a note.
    behind_note: bool,
}

/// What came of the file picker, when the app was away meanwhile, as on Android each time. That lock
/// comes after the pick and empties the page. So this one thing outlives it: the notebooks look at it
/// as soon as they are open again, and it goes when the owner leaves the page or erases. A key that
/// was picked by mistake is never here: only a whole card is.
struct Picked {
    whose: Option<u32>,
    /// `None`: the owner chose no file.
    found: Option<Result<Box<PlacedCard>, NbkNotAccepted>>,
}

/// The page of one contact.
struct Page {
    number: u32,
    /// What was typed. `None`: the saved name.
    name: Option<Secret>,
    bad_name: bool,
    ask: NbkContactAsk,
}

/// A card or a step that a worker signs or has signed, by the number of that wish.
struct Signed {
    turn: u64,
    number: u32,
    /// The page that asked for it. Back leads there.
    from: Route,
    /// The transaction whose high fee the owner said yes to.
    high_fee: Option<Txid>,
}

#[derive(Default)]
pub(super) struct Cards {
    people: People,
    not_saved: Option<NbkNotReadable>,
    /// With the number of the notebook. The page is empty until the worker has said it.
    own: Option<(u32, Option<Box<OwnCardPage>>)>,
    /// "Not now", until the page is opened again.
    not_now: bool,
    asks_proof_off: bool,
    recording: Option<Recording>,
    /// "Close notebook", or the sats that came with notes.
    step: Option<close::Step>,
    making: Option<Signed>,
    reviewed: Option<Signed>,
    adding: Option<Adding>,
    picked: Option<Picked>,
    page: Option<Page>,
    comparing: Option<u32>,
}

impl Cards {
    /// The notebooks are closed: nothing that a worker holds is there any more.
    pub fn close(&mut self) {
        (self.own, self.making, self.reviewed) = (None, None, None);
        if let Some(step) = &mut self.step {
            step.starts_anew();
        }
        self.people = People::default(); // they can be those of another network next
        if let Some(adding) = &mut self.adding {
            // And what a server did not say is not said of the next one.
            let of_server = CardLook::is_of_server;
            let asked = adding.looking || adding.looked.as_ref().is_some_and(|look| matches!(look, CardLook::Asks { .. }) || of_server(look));
            (adding.looking, adding.looked) = (false, asked.then_some(CardLook::LookAgain).or(adding.looked.take()));
        }
    }

    pub fn lock(&mut self) {
        *self = Cards { picked: self.picked.take(), ..Cards::default() };
    }

    #[cfg(test)]
    pub fn people_for_tests(&self) -> People {
        self.people.clone()
    }

    #[cfg(test)]
    pub fn has_picked(&self) -> bool {
        self.picked.is_some()
    }

    /// The number of the look on the page.
    #[cfg(test)]
    pub fn look_for_tests(&self) -> Option<u64> {
        self.adding.as_ref().map(|adding| adding.turn)
    }

    /// Nothing of a card, a contact or a typed text is in it.
    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        let Cards { people, not_saved: _, own, not_now: _, asks_proof_off: _, recording, step, making, reviewed, adding, picked, page, comparing } = self;
        people.all.is_empty() && people.mine.is_empty() && own.is_none() && recording.is_none() && step.is_none() && making.is_none()
            && reviewed.is_none() && adding.is_none() && picked.is_none() && page.is_none() && comparing.is_none()
    }

    /// The notebook was searched as the page to record a card said: why the last review was not made is asked
    /// anew by the next one. What was typed wrong stays wrong.
    pub fn searched_for_record(&mut self, number: u32) {
        if let Some(recording) = self.recording.as_mut().filter(|recording| recording.number == number) {
            recording.refused.take_if(|why| why.can_pass());
        }
    }

    /// The notebook has another amount: that it cannot pay for the card is not known any more.
    pub fn bitcoin_changed(&mut self, number: u32) {
        if let Some(recording) = self.recording.as_mut().filter(|recording| recording.number == number) {
            let of_bitcoin = |why: &mut NbkNoCard| {
                matches!(why, NbkNoCard::Refused { why: NbkRefused::NoBitcoin | NbkRefused::NotEnoughBitcoin })
            };
            recording.refused.take_if(of_bitcoin);
        }
    }

    /// Another contact than `besides` with this name.
    fn namesake(&self, name: &str, besides: Option<u32>) -> Option<&Known> {
        self.people.all.iter().find(|known| Some(known.number) != besides && same_name(&known.name, name))
    }

    /// To that of the review on the page, which has this id.
    pub fn agrees_to_high_fee(&mut self, id: Option<Txid>) {
        if let Some(reviewed) = &mut self.reviewed {
            reviewed.high_fee = id;
        }
    }

    fn known(&self, number: u32) -> Option<&Known> {
        self.people.all.iter().find(|known| known.number == number)
    }

    fn person(&self, number: u32) -> Option<NbkPerson> {
        self.known(number).map(|known| NbkPerson { contact: number, name: known.name.clone() })
    }

    /// Puts the names to who sent a note, and what the owner says of it. Somebody who is no contact any
    /// more is nobody, also in a mark.
    pub fn name_sender(&self, note: &mut NbkNote, mark: Option<&(bool, CardHash)>) {
        let named = sender_in(&note.from).map(|person| person.contact);
        let person = named.and_then(|contact| self.person(contact));
        let from = match (&note.from, person) {
            (NbkFrom::Myself, _) => NbkFrom::Myself,
            (NbkFrom::NotOpen { .. }, person) => NbkFrom::NotOpen { notebook_of: person },
            (NbkFrom::Contact { proof, .. }, Some(person)) => NbkFrom::Contact { person, proof: *proof },
            (NbkFrom::NotebookOf { .. }, Some(person)) => NbkFrom::NotebookOf { person },
            (NbkFrom::SaysItIsFrom { .. }, Some(person)) => NbkFrom::SaysItIsFrom { person },
            (NbkFrom::Unknown | NbkFrom::Contact { .. } | NbkFrom::NotebookOf { .. } | NbkFrom::SaysItIsFrom { .. }, _) => NbkFrom::Unknown,
        };
        let not_sure = note.not_sure.filter(|_| named.is_none() || sender_in(&from).is_some());
        let marked = mark.and_then(|(verified, card)| {
            let known = self.people.all.iter().find(|known| known.cards.contains(card))?;
            Some((*verified, self.person(known.number)?))
        });
        let by_you = match marked {
            None => NbkByYou::Nothing,
            Some((true, person)) if named == Some(person.contact) => NbkByYou::Verified,
            Some((_, person)) => NbkByYou::Picked { person },
        };
        set_sender(note, from, not_sure, by_you);
    }

    /// Whether the owner compared the words of the contact that the note names.
    pub fn compared_sender(&self, note: &NbkNote) -> NbkCompared {
        sender_in(&note.from).and_then(|person| self.known(person.contact)).map_or(NbkCompared::NoContact, compared)
    }

    pub fn everybody(&self) -> Vec<NbkPerson> {
        let mut all: Vec<_> = self.people.all.iter().filter_map(|known| self.person(known.number)).collect();
        all.sort_by_key(|person| (person.name.to_lowercase(), person.contact));
        all
    }

    /// The one in use.
    pub fn card_of(&self, contact: u32) -> Option<CardHash> {
        self.known(contact).map(|known| known.hash)
    }
}

/// Whom a note names, proven or not.
fn sender_in(from: &NbkFrom) -> Option<&NbkPerson> {
    match from {
        NbkFrom::Myself | NbkFrom::Unknown | NbkFrom::NotOpen { notebook_of: None } => None,
        NbkFrom::Contact { person, .. } | NbkFrom::NotebookOf { person } | NbkFrom::SaysItIsFrom { person }
        | NbkFrom::NotOpen { notebook_of: Some(person) } => Some(person),
    }
}

fn compared(known: &Known) -> NbkCompared {
    if known.compared { NbkCompared::Compared } else { NbkCompared::NotCompared }
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

impl State {
    pub(super) fn on_cards(&mut self, a: NbkAction) {
        // Nothing here is for a notebook that is not open, or while the files are being read.
        if self.keys.nbk.closed().is_some() {
            return;
        }
        match a {
            NbkAction::OwnCard => self.open_own_card(Route::NbkOwnCard),
            NbkAction::CardSettings => self.open_own_card(Route::NbkCardSettings),
            NbkAction::SaveCardFile => self.save_card_file(),
            NbkAction::RecordCard(which, form) => self.open_recording(which, form),
            NbkAction::CardName(name) => {
                if let Some(recording) = &mut self.keys.nbk.cards.recording {
                    (recording.name, recording.refused) = (name, None);
                    recording.ask_nothing();
                    self.keys.nbk.cards.making = None; // it would be another name
                }
            }
            NbkAction::ReviewCard => self.review_card(),
            NbkAction::SetSenderProof(on) => self.set_sender_proof(on),
            NbkAction::AnswerCard(number, ask, keys, answer) => self.answer_card(number, ask, &keys, answer),
            NbkAction::SendStep(id) => self.send_step(&id),
            NbkAction::Contacts => self.view.ui.screen = Route::NbkContacts,
            NbkAction::AddContactCard(whose) => self.open_adding(whose),
            NbkAction::CardText(text) => self.look_at_text(text),
            NbkAction::CardFile => self.look_at_file(),
            NbkAction::ContactName(name) => self.type_contact_name(name),
            NbkAction::AddCard(card, add) => self.add_card(&card, add),
            NbkAction::OpenContact(number) => self.open_contact(number),
            NbkAction::SaveContactName(number) => self.save_contact_name(number),
            NbkAction::RemoveContact(number) => self.ask_about(number, NbkContactAsk::Remove),
            NbkAction::CompareWords(number) => self.open_comparing(number),
            NbkAction::WordsSaid(number, card, said) => self.words_said(number, &card, said),
            NbkAction::AnswerContact(number, ask, answer) => self.answer_contact(number, ask, answer),
            NbkAction::WriteTo(number) => self.write_to(number),
            a @ (NbkAction::CloseNotebook | NbkAction::CloseToNotebook(_) | NbkAction::CloseToAddress(_)
            | NbkAction::ReviewClose | NbkAction::ReceivedSats | NbkAction::MoveReceived) => self.on_step(a),
            _ => return,
        }
        self.keys.nbk.stale = true;
    }

    /// Before every publish: what a page holds lives as long as the page.
    pub(super) fn settle_cards(&mut self) {
        let screen = self.view.ui.screen;
        let cards = &mut self.keys.nbk.cards;
        let mut left = false;
        if screen == Route::NbkRecordCard {
            if let Some(recording) = &cards.recording {
                self.view.ui.return_screen = recording.from;
            }
        }
        if !matches!(screen, Route::NbkRecordCard | Route::NbkStepReview | Route::NbkSent) {
            left |= cards.recording.take().is_some();
        }
        if !matches!(screen, Route::NbkOwnCard | Route::NbkCardSettings | Route::NbkRecordCard | Route::NbkStepReview) {
            left |= cards.own.take().is_some();
            (cards.not_now, cards.asks_proof_off) = (false, false);
        }
        // Until it is known that the reviewed one went out.
        let on_step = |step: &close::Step| screen == step.page() || matches!(screen, Route::NbkStepReview | Route::NbkSent);
        left |= cards.step.take_if(|step| !on_step(step)).is_some();
        if !matches!(screen, Route::NbkContact | Route::NbkCompare) {
            left |= cards.page.take().is_some();
        }
        if screen != Route::NbkCompare {
            cards.comparing = None;
        }
        cards.making.take_if(|making| making.from != screen); // what comes of it is dropped then
        let reviewed = cards.reviewed.take_if(|_| screen != Route::NbkStepReview);
        let adding = cards.adding.take_if(|_| screen != Route::NbkAddContact);
        cards.picked.take_if(|_| screen != Route::NbkAddContact);
        if let Some(Signed { turn, number, .. }) = reviewed {
            self.drop_bytes(number, turn);
        }
        if adding.is_some() {
            self.beside("nbk-card-drop", |open| open.drop_card());
        }
        // Also when the notebooks were closed: another server, or a lock.
        if self.keys.nbk.cards.reviewed.is_none() && !self.view.nbk_step_review.review.id.is_empty() {
            *self.view.nbk_step_review = NbkStepReviewView::default();
        }
        self.keys.nbk.stale |= left || adding.is_some();
        // Back from the page to record, after a card that was not sent: it is asked for anew.
        let is_empty = matches!(screen, Route::NbkOwnCard | Route::NbkCardSettings) && self.keys.nbk.cards.own.is_none();
        if is_empty && self.keys.nbk.closed().is_none() {
            self.open_own_card(screen);
            self.keys.nbk.stale = true;
        }
    }

    /// The notebooks are open again. No server is asked by that: the pages of the own card need one.
    pub(super) fn cards_again(&mut self) {
        if let Some(step) = self.keys.nbk.cards.step.as_ref().filter(|_| self.view.ui.screen == Route::NbkStepReview) {
            self.view.ui.screen = step.page(); // what was signed is gone, what was chosen is not
        }
        match self.view.ui.screen {
            Route::NbkOwnCard | Route::NbkCardSettings | Route::NbkRecordCard | Route::NbkStepReview => self.view.ui.screen = Route::NbkNotebook,
            Route::NbkAddContact => self.adding_again(),
            Route::NbkClose | Route::NbkReceivedSats => self.step_again(),
            Route::NbkContact | Route::NbkCompare if self.keys.nbk.cards.page.is_none() => self.view.ui.screen = Route::NbkContacts,
            _ => {}
        }
    }

    fn adding_again(&mut self) {
        let picked = self.keys.nbk.cards.picked.take();
        if self.keys.nbk.cards.adding.is_none() {
            self.open_adding(picked.as_ref().and_then(|picked| picked.whose));
        }
        let found = picked.and_then(|picked| picked.found);
        match (&self.keys.nbk.cards.adding, found) {
            (Some(_), Some(found)) => self.look_at_found(found),
            (Some(_), None) => {}
            (None, _) => self.open_adding(None), // that contact is not there any more
        }
    }

    /// A job for cards, with what it is about already said. Without a server its answer comes now.
    pub(super) fn start_card_job(&mut self, job: Job) {
        if self.base_url().is_none() {
            self.card_job_without_answer(job);
        } else if !self.keys.nbk.busy.contains(&job) {
            self.look_at_notebooks(job);
        } // the one that runs goes on with this
    }

    /// The job ended. What came too late for it starts another one.
    pub(super) fn card_job_ended(&mut self, job: Job) {
        if self.keys.nbk.open.as_ref().is_some_and(|open| open.0.has_card_job(job)) {
            self.look_at_notebooks(job);
        } else {
            self.card_job_without_answer(job);
        }
    }

    fn card_job_without_answer(&mut self, job: Job) {
        let cards = &mut self.keys.nbk.cards;
        let no_server = NbkNoCard::Refused { why: NbkRefused::ServerMissing };
        match job {
            Job::OwnCard(number) => {
                if let Some((_, page @ None)) = cards.own.as_mut().filter(|(of, _)| *of == number) {
                    *page = Some(Box::new(OwnCardPage::refused(number, no_server)));
                }
            }
            Job::ReviewCard(number) => {
                if let Some(making) = cards.making.as_ref().filter(|making| making.number == number) {
                    let turn = making.turn;
                    self.card_reviewed(turn, Err(no_server));
                }
            }
            Job::Card(number) => {
                if let Some(turn) = cards.adding.as_ref().filter(|adding| adding.looking && adding.reader == number).map(|adding| adding.turn) {
                    let why = NbkNotAccepted::Unfinished { why: NbkUnfinished::NoAnswer };
                    self.card_looked(turn, CardLook::NotAccepted(why));
                }
            }
            Job::Behind(_) => self.note_without_answer(job),
            Job::Step(number) => self.step_without_answer(number),
            _ => {}
        }
    }

    // --- the own card ---

    fn open_own_card(&mut self, page: Route) {
        let nbk = &mut self.keys.nbk;
        let Some(number) = nbk.shown.filter(|number| nbk.rows.contains_key(number)) else { return };
        nbk.cards.own = Some((number, None));
        (nbk.cards.not_now, nbk.cards.asks_proof_off, nbk.cards.not_saved) = (false, false, None);
        self.view.ui.screen = page;
        self.start_card_job(Job::OwnCard(number));
    }

    /// The book has changed: what the page of the own card said is not so any more, and is asked anew.
    pub(super) fn own_card_again(&mut self, number: u32) {
        let own = self.keys.nbk.cards.own.as_mut().filter(|(of, _)| *of == number);
        let Some((_, page)) = own else { return };
        *page = None;
        if self.base_url().is_none() {
            self.card_job_without_answer(Job::OwnCard(number));
        } else {
            self.look_again(Job::OwnCard(number)); // one that runs can have seen the book of before
        }
    }

    pub(super) fn own_card_said(&mut self, number: u32, page: Box<OwnCardPage>) {
        if let Some((_, there)) = self.keys.nbk.cards.own.as_mut().filter(|(of, _)| *of == number) {
            *there = Some(page);
        }
    }

    fn save_card_file(&mut self) {
        let view = &self.view.nbk_own_card;
        if self.view.ui.screen != Route::NbkOwnCard || !view.can_share || !view.may_share() {
            return;
        }
        let Some((_, Some(page))) = &self.keys.nbk.cards.own else { return };
        if page.file.is_empty() || self.host.save_file("contact.graffito-card", &page.file, false).is_err() {
            println!("cb: nbk card file not saved");
            self.view.ui.status = text::CARD_NOT_SAVED.into();
        }
    }

    fn open_recording(&mut self, which: NbkWhichCard, form: NbkCardForm) {
        let from = if self.view.ui.screen == Route::NbkCardSettings { Route::NbkCardSettings } else { Route::NbkOwnCard };
        let asks = match self.view.ui.screen {
            Route::NbkCardSettings => !self.view.nbk_card_settings.can_make_card,
            Route::NbkOwnCard => self.view.nbk_own_card.question.ask != NbkCardAsk::Nothing,
            Route::NbkNotebook | Route::NbkWrite => false,
            _ => return,
        };
        let nbk = &mut self.keys.nbk;
        let Some(number) = nbk.shown.filter(|number| nbk.rows.contains_key(number)) else { return };
        // The one behind a note has no page yet.
        if asks || form == NbkCardForm::HashBehindNote {
            return;
        }
        // The same card again keeps its name: contacts are asked if it is another one.
        let own = nbk.rows[&number].facts.own_card.as_ref().filter(|_| which == NbkWhichCard::Again);
        let name = Secret::from(own.map_or("", |(_, name)| name.as_str()));
        let comes_back = nbk.cards.own.is_none();
        nbk.cards.recording = Some(Recording { number, which, form, from, name, refused: None, asks_gone: false, asked: Vec::new(), despite: Vec::new() });
        if comes_back {
            self.open_own_card(from); // from the notebook: back leads to the own card
        }
        self.view.ui.return_screen = from;
        self.view.ui.screen = Route::NbkRecordCard;
    }

    fn review_card(&mut self) {
        let nbk = &mut self.keys.nbk;
        if self.view.ui.screen != Route::NbkRecordCard || nbk.cards.making.is_some() {
            return;
        }
        let Some(recording) = &mut nbk.cards.recording else { return };
        let is_refused = recording.refused.as_ref().is_some_and(|why| !why.can_pass());
        if is_refused || recording.asks_gone || !recording.asked.is_empty() {
            return;
        }
        recording.refused = None; // what the last one failed of can be over
        // Until the server answers, it is not known whether that one was sent.
        if nbk.write.is_sending() {
            recording.refused = Some(NbkNoCard::Refused { why: NbkRefused::NotebookWaits { why: NbkWhy::EarlierNotSure } });
            return;
        }
        if nbk.rows.get(&recording.number).is_some_and(|row| !row.facts.page.gone_cards.is_empty()) {
            recording.asks_gone = true; // nothing is signed before the answer
            return;
        }
        self.sign_card_or_ask(Vec::new());
    }

    /// As before each note: nothing is signed beside something lost without a yes.
    fn sign_card_or_ask(&mut self, despite: Vec<CardHash>) {
        let nbk = &mut self.keys.nbk;
        let Some(number) = nbk.cards.recording.as_ref().map(|recording| recording.number) else { return };
        let lost = nbk.may_still_arrive(number);
        match &mut nbk.cards.recording {
            Some(recording) if !lost.is_empty() => (recording.asked, recording.despite) = (lost, despite),
            _ => self.sign_card(despite, Vec::new()),
        }
    }

    /// The answer to `NbkAsk::PayAgain` on the page to record a card: about those that it was asked of.
    pub(super) fn answer_beside_lost(&mut self, ask: NbkAsk, answer: NbkAnswer) {
        let recording = self.keys.nbk.cards.recording.as_mut().filter(|page| ask == NbkAsk::PayAgain && !page.asked.is_empty());
        let Some(recording) = recording else { return };
        let (agreed, despite) = (std::mem::take(&mut recording.asked), std::mem::take(&mut recording.despite));
        match answer {
            NbkAnswer::PayAgain => self.sign_card(despite, agreed),
            NbkAnswer::NotNow => {}
            _ => (recording.asked, recording.despite) = (agreed, despite), // no answer to this
        }
    }

    /// Asks a worker for the signed bytes and their page. Nothing leaves the device.
    fn sign_card(&mut self, despite: Vec<CardHash>, agreed: Vec<Txid>) {
        let nbk = &mut self.keys.nbk;
        let Some(recording) = &mut nbk.cards.recording else { return };
        recording.despite = despite.clone(); // a loss that the worker finds is asked about with it
        let Recording { number, which, form, name, .. } = recording;
        let (number, Some(row)) = (*number, nbk.rows.get(number)) else { return };
        let turn = nbk.write.next_turn();
        nbk.cards.making = Some(Signed { turn, number, from: Route::NbkRecordCard, high_fee: None });
        let wanted = NewCardWanted {
            turn,
            number,
            notebook: row.facts.row.name.clone(),
            which: *which,
            form: *form,
            name: name.clone(),
            proof: row.facts.proof != NbkSenderProof::Off,
            despite,
            agreed,
        };
        nbk.says(|open| open.says_new_card(wanted));
        self.start_card_job(Job::ReviewCard(number));
    }

    /// The answer of a worker. If the owner has gone on since, its bytes are dropped.
    pub(super) fn card_reviewed(&mut self, turn: u64, made: Result<Box<NbkStepReviewView>, NbkNoCard>) {
        let making = self.keys.nbk.cards.making.take_if(|making| making.turn == turn);
        match (making, made) {
            (Some(signed), Ok(page)) => self.show_step(signed, page),
            (Some(signed), Err(why)) => {
                // As `step_reviewed`: the look has found something lost that the page did not know, so it is asked now.
                let asks = matches!(why, NbkNoCard::Refused { why: NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold } });
                let lost = if asks { self.keys.nbk.may_still_arrive(signed.number) } else { Vec::new() };
                let why = if asks && lost.is_empty() { NbkNoCard::Refused { why: NbkRefused::LookAgain } } else { why };
                if let Some(recording) = &mut self.keys.nbk.cards.recording {
                    (recording.refused, recording.asked) = (Some(why).filter(|_| lost.is_empty()), lost);
                }
            }
            (None, Ok(page)) => self.drop_bytes(page.review.number, turn),
            (None, Err(_)) => {}
        }
    }

    fn show_step(&mut self, signed: Signed, mut page: Box<NbkStepReviewView>) {
        page.contacts_see_text = name_server(&page.contacts_see_text, self.keys.nbk.own_node());
        (self.view.ui.return_screen, self.view.ui.screen) = (signed.from, Route::NbkStepReview);
        self.keys.nbk.cards.reviewed = Some(signed);
        self.view.nbk_step_review = page;
    }

    /// Sends the review that is on the page, once. Every other id does nothing.
    fn send_step(&mut self, id: &str) {
        let page = &self.view.nbk_step_review;
        if self.view.ui.screen != Route::NbkStepReview || !page.can_send || !page.may_send() || page.review.id != id {
            return;
        }
        let Some(Signed { turn, number, high_fee, .. }) = self.keys.nbk.cards.reviewed.take() else { return };
        let page = std::mem::take(&mut *self.view.nbk_step_review);
        let Some(url) = self.base_url() else {
            self.drop_bytes(number, turn);
            return self.step_not_sent(NbkRefused::ServerMissing);
        };
        self.give_to_server(url, (number, turn), &page.review, high_fee, true);
    }

    /// Nothing went out: the page that made it is there again, and says why.
    pub(super) fn step_not_sent(&mut self, why: NbkRefused) {
        if let Some(recording) = &mut self.keys.nbk.cards.recording {
            // As `step_is_back`: the next review asks about what was lost meanwhile.
            let asks = why == NbkRefused::NotebookWaits { why: NbkWhy::LostNotTold };
            recording.refused = Some(NbkNoCard::Refused { why: if asks { NbkRefused::LookAgain } else { why } });
            self.view.ui.screen = Route::NbkRecordCard;
        } else if self.step_is_back(&why) {
        } else if self.view.ui.screen == Route::NbkSent {
            self.view.ui.screen = Route::NbkNotebook;
        }
        self.keys.nbk.stale = true;
    }

    fn set_sender_proof(&mut self, on: bool) {
        let nbk = &mut self.keys.nbk;
        if self.view.ui.screen != Route::NbkCardSettings {
            return;
        }
        let Some(number) = nbk.shown else { return };
        if on {
            nbk.cards.asks_proof_off = false;
            self.act(number, Given::Proof(true));
        } else {
            nbk.cards.asks_proof_off = true; // nothing changes before the answer
        }
    }

    fn answer_card(&mut self, number: u32, ask: NbkCardAsk, keys: &[String], answer: NbkCardAnswer) {
        let v = &self.view;
        let (of, question) = match v.ui.screen {
            Route::NbkOwnCard => (v.nbk_own_card.number, &v.nbk_own_card.question),
            Route::NbkRecordCard => (v.nbk_record_card.number, &v.nbk_record_card.question),
            Route::NbkCardSettings => (v.nbk_card_settings.number, &v.nbk_card_settings.question),
            _ => return,
        };
        if of != number || !question.takes(ask, keys, answer) {
            return;
        }
        let cards = &mut self.keys.nbk.cards;
        match (ask, answer) {
            (NbkCardAsk::TurnOffProof, NbkCardAnswer::TurnOff) => {
                cards.asks_proof_off = false;
                self.act(number, Given::Proof(false));
            }
            (NbkCardAsk::TurnOffProof | NbkCardAsk::ProofAfterRestore, NbkCardAnswer::KeepOn) => {
                (cards.asks_proof_off, cards.not_now) = (false, true);
                self.act(number, Given::Proof(true)); // it settles the question after a restore
            }
            (NbkCardAsk::ProofAfterRestore, NbkCardAnswer::TurnOff) => cards.asks_proof_off = true,
            (NbkCardAsk::GoneCards, NbkCardAnswer::AllTheSame) => {
                if let Some(recording) = &mut cards.recording {
                    recording.asks_gone = false;
                }
                self.sign_card_or_ask(keys.iter().filter_map(|key| key_of(key)).collect());
            }
            (NbkCardAsk::GoneCards, NbkCardAnswer::NotNow) => {
                if let Some(recording) = &mut cards.recording {
                    recording.asks_gone = false;
                }
            }
            (NbkCardAsk::FoundCard, NbkCardAnswer::ItIsMine) => {
                if let Some(card) = keys.first().and_then(|key| key_of(key)) {
                    self.beside("nbk-contact", move |open| open.people_say(|people| {
                        people.set_mine(card);
                        Ok(())
                    }));
                }
            }
            (_, NbkCardAnswer::NotNow) => (cards.not_now, cards.asks_proof_off) = (true, false),
            _ => {}
        }
    }

    // --- a card that came in ---

    /// The notebook that a card is checked with: the open one, or the first.
    fn reader(&self) -> Option<u32> {
        let nbk = &self.keys.nbk;
        nbk.shown.filter(|number| nbk.rows.contains_key(number)).or_else(|| nbk.rows.keys().next().copied())
    }

    pub(super) fn open_adding(&mut self, whose: Option<u32>) {
        let cards = &mut self.keys.nbk.cards;
        if whose.is_some_and(|number| cards.known(number).is_none()) {
            return;
        }
        cards.adding = Some(Adding {
            turn: 0,
            reader: 0,
            whose,
            text: Secret::default(),
            looked: None,
            looking: false,
            name: Secret::default(),
            bad_name: false,
            behind_note: false,
        });
        (self.view.ui.return_screen, self.view.ui.screen) = (Route::NbkContacts, Route::NbkAddContact);
    }

    fn look_at_text(&mut self, given: Secret) {
        let network = self.network;
        let Some(adding) = self.keys.nbk.cards.adding.as_mut() else { return };
        let same = adding.text == given && (adding.looking || matches!(adding.looked, Some(CardLook::Asks { .. })));
        if same {
            return;
        }
        let trimmed = given.as_str().trim();
        // What is no card is said without a server, and it is not kept: a key can be pasted here.
        let read = match trimmed.len() {
            ..=LONGEST_CARD => CardPointer::read(trimmed, network).map(drop).or_else(|_| PlacedCard::from_link(trimmed, network).map(drop)),
            _ => Err(app_core::notes_core::note_format::hand_over::HandOverError::Unreadable),
        };
        let is_empty = trimmed.is_empty();
        match read {
            Ok(()) => self.look_at_given(GivenCard::Text(given.clone()), given),
            Err(why) => {
                (adding.turn, adding.looking) = (0, false);
                (adding.text, adding.name) = Default::default();
                adding.looked = (!is_empty).then(|| CardLook::NotAccepted(not_accepted(NotAccepted::Refused(why))));
            }
        }
    }

    fn look_at_file(&mut self) {
        if self.view.ui.screen != Route::NbkAddContact {
            return;
        }
        let before = self.keys.material.absences();
        // What is no card is dropped here, and its bytes are wiped: any file can be picked.
        let found = match self.host.pick_file(&[("Contact card", &["graffito-card"])], false) {
            Ok(Some(file)) if file.data.len() <= LONGEST_CARD => {
                let card = PlacedCard::from_file(&file.data, self.network);
                Some(card.map(Box::new).map_err(|why| not_accepted(NotAccepted::Refused(why))))
            }
            Ok(None) => None,
            Ok(Some(_)) | Err(_) => Some(Err(NbkNotAccepted::Unreadable)),
        };
        if self.keys.material.absences() != before {
            let whose = self.keys.nbk.cards.adding.as_ref().and_then(|adding| adding.whose);
            self.keys.nbk.cards.picked = Some(Picked { whose, found });
        } else if let Some(found) = found {
            self.look_at_found(found);
        }
    }

    fn look_at_found(&mut self, found: Result<Box<PlacedCard>, NbkNotAccepted>) {
        match found {
            // As a link, so that the same one can be checked again without the file.
            Ok(card) => {
                let link = card.to_link().into();
                self.look_at_given(GivenCard::Card(card), link);
            }
            Err(why) => {
                if let Some(adding) = &mut self.keys.nbk.cards.adding {
                    (adding.turn, adding.looking) = (0, false);
                    adding.looked = Some(CardLook::NotAccepted(why));
                }
            }
        }
    }

    fn look_at_given(&mut self, given: GivenCard, text: Secret) {
        if let Some(reader) = self.reader() { // else the page says that there is no notebook
            self.look_at_given_with(reader, given, text);
        }
    }

    pub(super) fn look_at_given_with(&mut self, reader: u32, given: GivenCard, text: Secret) {
        let nbk = &mut self.keys.nbk;
        let turn = nbk.write.next_turn();
        let Some(adding) = &mut nbk.cards.adding else { return };
        (adding.turn, adding.reader, adding.looking, adding.looked, adding.bad_name) = (turn, reader, true, None, false);
        (adding.text, adding.name) = (text, Secret::default());
        adding.behind_note = matches!(given, GivenCard::BehindNote(_));
        let whose = adding.whose;
        nbk.says(|open| open.says_card_given(CardGiven { number: reader, turn, given, whose }));
        self.start_card_job(Job::Card(reader));
    }

    pub(super) fn card_looked(&mut self, turn: u64, looked: CardLook) {
        let cards = &mut self.keys.nbk.cards;
        let taken: Vec<String> = cards.people.all.iter().map(|known| known.name.clone()).collect();
        let saved = cards.adding.as_ref().and_then(|adding| adding.whose).and_then(|whose| cards.known(whose)).map(|known| known.name.clone());
        let Some(adding) = cards.adding.as_mut().filter(|adding| adding.turn == turn) else { return };
        if let CardLook::Asks { name, .. } = &looked {
            adding.name = saved.unwrap_or_else(|| text::second_name(name, &taken)).into();
        }
        (adding.looking, adding.looked) = (false, Some(looked));
    }

    fn type_contact_name(&mut self, name: Secret) {
        let cards = &mut self.keys.nbk.cards;
        match self.view.ui.screen {
            Route::NbkAddContact => {
                if let Some(adding) = &mut cards.adding {
                    (adding.name, adding.bad_name) = (name, false);
                }
            }
            Route::NbkContact => {
                if let Some(page) = &mut cards.page {
                    (page.name, page.bad_name) = (Some(name), false);
                }
            }
            _ => {}
        }
    }

    /// Only the card on the page, and as one of its buttons says.
    fn add_card(&mut self, card: &str, add: NbkAddAs) {
        let view = &self.view.nbk_add_contact;
        let offered = view.card == card && view.buttons.iter().any(|button| button.add == add);
        let Some(hash) = key_of(card).filter(|_| self.view.ui.screen == Route::NbkAddContact && offered) else { return };
        let Some(adding) = &mut self.keys.nbk.cards.adding else { return };
        if !matches!(&adding.looked, Some(CardLook::Asks { card, .. }) if *card == hash) {
            return;
        }
        let Some(name) = clean_contact_name(adding.name.as_str()) else {
            adding.bad_name = true;
            return;
        };
        // A second tap finds no card to add.
        (adding.looked, adding.looking) = (None, true);
        let (turn, compared) = (adding.turn, add == NbkAddAs::WordsMatch);
        if !self.beside("nbk-contact", move |open| open.accept_card(turn, &hash, &name, compared)) {
            self.card_looked(turn, CardLook::LookAgain);
        }
    }

    pub(super) fn card_added(&mut self, turn: u64, contact: u32) {
        if self.keys.nbk.cards.adding.as_ref().is_some_and(|adding| adding.turn == turn) {
            self.keys.nbk.cards.adding = None;
            self.open_contact(contact);
        }
        // Who sent the notes that are there goes by the new card.
        if let Some(number) = self.reader() {
            self.look_again(Job::One { number, whole: false });
        }
    }

    // --- the contacts ---

    /// They are what was saved. A review that was sealed for another card is gone with it.
    pub(super) fn people_said(&mut self, people: People) {
        let person = |known: &Known| Person {
            number: known.number, name: known.name.clone(), card: Some(known.card.clone()), hash: known.hash,
            to_compare: known.asks_for_card(), to_ask: known.asks_for_card(),
        };
        let for_notes = people.all.iter().map(person).collect();
        (self.keys.nbk.cards.people, self.keys.nbk.cards.not_saved) = (people, None);
        self.set_people(for_notes);
    }

    pub(super) fn people_not_saved(&mut self, why: NbkNotReadable) {
        self.keys.nbk.cards.not_saved = Some(why);
    }

    fn open_contact(&mut self, number: u32) {
        let cards = &mut self.keys.nbk.cards;
        if cards.known(number).is_some() {
            cards.page = Some(Page { number, name: None, bad_name: false, ask: NbkContactAsk::Nothing });
            cards.not_saved = None;
            self.view.ui.screen = Route::NbkContact;
        }
    }

    fn save_contact_name(&mut self, number: u32) {
        let on_page = self.view.ui.screen == Route::NbkContact;
        let Some(page) = self.keys.nbk.cards.page.as_mut().filter(|page| on_page && page.number == number) else { return };
        let Some(typed) = &page.name else { return };
        let Some(name) = clean_contact_name(typed.as_str()) else {
            page.bad_name = true;
            return;
        };
        self.beside("nbk-contact", move |open| open.people_say(|people| people.rename(number, &name)));
    }

    fn ask_about(&mut self, number: u32, ask: NbkContactAsk) {
        let on_page = self.view.ui.screen == Route::NbkContact;
        if let Some(page) = self.keys.nbk.cards.page.as_mut().filter(|page| on_page && page.number == number) {
            page.ask = ask;
        }
    }

    fn answer_contact(&mut self, number: u32, ask: NbkContactAsk, answer: NbkContactAnswer) {
        let on_page = self.view.ui.screen == Route::NbkContact && ask != NbkContactAsk::Nothing;
        let page = self.keys.nbk.cards.page.as_mut().filter(|page| on_page && page.number == number && page.ask == ask);
        let Some(page) = page else { return };
        page.ask = NbkContactAsk::Nothing;
        if answer == NbkContactAnswer::Remove {
            self.beside("nbk-contact", move |open| open.people_say(|people| {
                people.remove(number);
                Ok(())
            }));
        }
    }

    fn open_comparing(&mut self, number: u32) {
        let from = self.view.ui.screen;
        let note = &self.view.nbk_note_page;
        let of_note = from == Route::NbkNotePage && !note.compare_button.is_empty() && sender_in(&note.note.from).is_some_and(|person| person.contact == number);
        let of_contact = from == Route::NbkContact && self.view.nbk_contact.person.as_ref().is_some_and(|person| person.contact == number)
            && !self.view.nbk_contact.compare_button.is_empty();
        if of_note || of_contact {
            self.keys.nbk.cards.comparing = Some(number);
            (self.view.ui.return_screen, self.view.ui.screen) = (from, Route::NbkCompare);
        }
    }

    /// Only about the card whose words the owner saw.
    fn words_said(&mut self, number: u32, card: &str, said: NbkWordsSaid) {
        let view = &self.view.nbk_compare;
        let saw = view.card == card && view.person.as_ref().is_some_and(|person| person.contact == number);
        let Some(hash) = key_of(card).filter(|_| saw && self.view.ui.screen == Route::NbkCompare) else { return };
        // The page says what is saved, and not what was tapped.
        self.view.ui.screen = Route::NbkContact;
        match said {
            NbkWordsSaid::Match if self.view.ui.return_screen == Route::NbkNotePage => self.view.ui.screen = Route::NbkNotePage,
            NbkWordsSaid::Differ if self.keys.nbk.cards.page.is_none() => self.open_contact(number),
            _ => {}
        }
        match said {
            NbkWordsSaid::Match => {
                self.beside("nbk-contact", move |open| open.people_say(|people| people.code_was_compared(number, &hash)));
            }
            NbkWordsSaid::Differ => self.ask_about(number, NbkContactAsk::WordsDiffer),
        }
    }

    fn write_to(&mut self, number: u32) {
        let note = &self.view.nbk_note_page;
        let of_note = self.view.ui.screen == Route::NbkNotePage && !note.about.write_button.is_empty()
            && sender_in(&note.note.from).is_some_and(|person| person.contact == number);
        let known = self.keys.nbk.cards.known(number);
        // As the page of the contact says: nothing is sealed for the card of somebody who has to give a new
        // one. From a note it is the page of writing that says so, and seals nothing for that card.
        let of_contact = self.view.ui.screen == Route::NbkContact && !known.is_some_and(Known::asks_for_card);
        let offered = (of_note || of_contact) && known.is_some();
        let Some(reader) = self.reader().filter(|_| offered) else { return };
        self.keys.nbk.shown = Some(reader);
        self.on_write(NbkAction::WriteNote);
        self.on_write(NbkAction::AddContact(number));
    }

    // --- the pages ---

    pub(super) fn paint_cards(&mut self) {
        let nbk = &self.keys.nbk;
        // What a lock or an erase left on the pages stays.
        if nbk.open.is_none() {
            return;
        }
        let gone = |cards: &Cards| cards.people.why != Some(NbkNotReadable::Opening) && cards.page.as_ref().is_some_and(|page| cards.known(page.number).is_none());
        if gone(&nbk.cards) && matches!(self.view.ui.screen, Route::NbkContact | Route::NbkCompare) {
            self.view.ui.screen = Route::NbkContacts; // it was removed
            self.keys.nbk.cards.page = None;
        }
        let (nbk, own_node) = (&self.keys.nbk, self.keys.nbk.own_node());
        let (contacts, own, settings) = (nbk.contacts_page(), nbk.own_page(), nbk.settings_page(self));
        let recording = nbk.cards.recording.as_ref().and_then(|page| nbk.recording_page(page));
        let adding = nbk.cards.adding.as_ref().map(|adding| nbk.cards.adding_page(adding, self.reader().is_some(), own_node));
        let page = nbk.cards.page.as_ref().map(|page| nbk.cards.contact_page(page, own_node));
        let comparing = nbk.cards.comparing.and_then(|number| nbk.cards.known(number)).map(comparing_page);
        self.view.nbk_contacts = contacts;
        *self.view.nbk_own_card = own.unwrap_or_default();
        *self.view.nbk_card_settings = settings.unwrap_or_default();
        *self.view.nbk_record_card = recording.unwrap_or_default();
        *self.view.nbk_add_contact = adding.unwrap_or_default();
        *self.view.nbk_contact = page.unwrap_or_default();
        self.view.nbk_compare = comparing.unwrap_or_default();
        self.paint_step();
    }
}

impl Notebooks {
    #[cfg(test)]
    pub fn cards_own_file(&self) -> Vec<u8> {
        self.cards.own.as_ref().and_then(|(_, page)| page.as_ref()).map_or_else(Vec::new, |page| page.file.clone())
    }

    fn no_card(&self, why: &NbkNoCard) -> NbkNotice {
        notice_names_server(text::no_card(why), self.own_node())
    }

    fn contacts_page(&self) -> NbkContactsView {
        let people = &self.cards.people;
        if people.why == Some(NbkNotReadable::Opening) {
            return NbkContactsView::default(); // not known yet, so not "no contacts"
        }
        let row = |known: &Known| {
            let line = name_server(&text::contact_line(compared(known), known.chain, known.stopped), self.own_node());
            NbkContactRow {
                person: NbkPerson { contact: known.number, name: known.name.clone() },
                compared: compared(known),
                chain: known.chain,
                stopped: known.stopped,
                to_line: text::to_line(known.asks_for_card(), &line),
                line,
            }
        };
        let mut rows: Vec<_> = people.all.iter().map(row).collect();
        rows.sort_by_key(|row| (row.person.name.to_lowercase(), row.person.contact));
        let empty = match people.why {
            Some(why) if rows.is_empty() => text::contacts_not_read(why),
            // Those that are there now are new ones, and the others are still lost.
            Some(NbkNotReadable::FileSetAside) => text::contacts_not_read(NbkNotReadable::FileSetAside),
            _ if rows.is_empty() => text::no_contacts(),
            _ => NbkNotice::default(),
        };
        NbkContactsView { rows, empty, add_button: text::ADD_CONTACT.into() }
    }

    fn own_page(&self) -> Option<NbkOwnCardView> {
        let (number, page) = self.cards.own.as_ref()?;
        let name = self.rows.get(number)?.facts.row.name.clone();
        let Some(page) = page else { return Some(NbkOwnCardView { number: *number, name, ..Default::default() }) };
        let (mut view, own_node) = (page.view.clone(), self.own_node());
        view.notice = notice_names_server(view.notice, own_node);
        if let Some(chain) = &mut view.chain {
            chain.text = name_server(&chain.text, own_node);
        }
        if view.state == NbkOwnCardState::Ready {
            view.intro = text::own_card_intro(&name);
        }
        view.accepted = page.hash.is_some_and(|hash| self.cards.people.mine.contains(&hash));
        if let Some(hash) = page.hash.filter(|_| !view.made_here && !view.accepted && !self.cards.not_now) {
            let card = NbkCard { key: hex::encode(hash), number: view.card_number, name: view.card_name.clone() };
            view.question = text::card_question(NbkCardAsk::FoundCard, &name, vec![card]);
        }
        if let Some(why) = self.cards.not_saved.filter(|_| view.state == NbkOwnCardState::Ready) {
            view.notice = text::answer_not_saved(why);
        }
        view.name = name;
        view.settle();
        Some(view)
    }

    fn settings_page(&self, state: &State) -> Option<NbkCardSettingsView> {
        let (number, own) = self.cards.own.as_ref()?;
        let facts = &self.rows.get(number)?.facts;
        let name = facts.row.name.clone();
        let moves_first = own.as_ref().is_some_and(|page| page.moves_first);
        let own = own.as_ref().and_then(|page| page.view.refused.clone());
        let lacks_proof = matches!(facts.own_card, Some((false, _))) && facts.proof != NbkSenderProof::Off;
        let record_first = match own {
            Some(NbkNoCard::RecordFirst { why }) => Some(why),
            _ => lacks_proof.then_some(NbkWhyRecord::WithoutProof),
        };
        let refused = state.notebook_waits(*number, true).map(|why| match why {
            NbkRefused::OwnCardsWait { why } => NbkNoCard::CardsNotKnown { why },
            why => NbkNoCard::Refused { why },
        });
        // One whose newest card cannot be named is recorded again: that is the way out.
        let refused = refused.filter(|why| *why != NbkNoCard::CardsNotKnown { why: NbkWhy::CardNameNeeded });
        // Only the next card waits for the sats that came with notes, and not the same one once more.
        let moves_first = refused.is_none() && record_first.is_none() && moves_first;
        let refused = refused.or_else(|| moves_first.then_some(NbkNoCard::Refused { why: NbkRefused::EmptyMailboxFirst }));
        let ask = match facts.proof {
            NbkSenderProof::On | NbkSenderProof::OnAskOnce if self.cards.asks_proof_off => NbkCardAsk::TurnOffProof,
            NbkSenderProof::OnAskOnce if !self.cards.not_now => NbkCardAsk::ProofAfterRestore,
            _ => NbkCardAsk::Nothing,
        };
        let mut view = NbkCardSettingsView {
            number: *number,
            sender_proof: facts.proof,
            proof_text: text::PROOF.into(),
            card_has_proof: facts.own_card.as_ref().map(|(proof, _)| *proof),
            cost_text: if facts.proof == NbkSenderProof::Off { text::proof_cost(None, None, &name) } else { String::new() },
            record_first,
            record_first_notice: record_first.map(text::why_record).unwrap_or_default(),
            new_card_text: text::NEW_CARD.into(),
            new_card_button: if facts.own_card.is_some() { text::NEW_CARD_BUTTON } else { text::MAKE_CARD }.into(),
            refused_notice: refused.as_ref().map(|why| self.no_card(why)).unwrap_or_default(),
            refused,
            question: text::card_question(ask, &name, Vec::new()),
            move_received_button: if moves_first { text::MOVE_RECEIVED.into() } else { String::new() },
            name,
            ..Default::default()
        };
        view.can_make_card = view.may_make_card();
        Some(view)
    }

    fn recording_page(&self, page: &Recording) -> Option<NbkRecordCardView> {
        let facts = &self.rows.get(&page.number)?.facts;
        let name = facts.row.name.clone();
        let ask = if page.asks_gone { NbkCardAsk::GoneCards } else { NbkCardAsk::Nothing };
        let gone = if page.asks_gone { facts.page.gone_cards.clone() } else { Vec::new() };
        let making = self.cards.making.is_some();
        let mut view = NbkRecordCardView {
            number: page.number,
            which: page.which,
            form: page.form,
            title: text::record_title(page.which, page.form).into(),
            intro: text::record_intro(page.which, page.form).into(),
            what_you_get: text::what_you_get(page.form),
            fields: NbkFields::Typing,
            card_name: page.name.clone(),
            sender_proof: facts.proof,
            cost_line: text::record_cost(None, &name),
            permanent: text::record_permanent(page.form, page.name.as_str().trim()),
            review_button: if making { text::PREPARING } else { text::record_button(page.form) }.into(),
            refused_notice: page.refused.as_ref().map(|why| self.no_card(why)).unwrap_or_default(),
            refused: page.refused.clone(),
            question: text::card_question(ask, &name, gone),
            pay_again: question(if page.asked.is_empty() { NbkAsk::Nothing } else { NbkAsk::PayAgain }, &[]),
            move_received_button: if page.waits_for_received() { text::MOVE_RECEIVED.into() } else { String::new() },
            name,
            ..Default::default()
        };
        view.can_review = view.may_review() && !making;
        Some(view)
    }
}

fn comparing_page(known: &Known) -> NbkCompareView {
    NbkCompareView {
        person: Some(NbkPerson { contact: known.number, name: known.name.clone() }),
        card: hex::encode(known.hash),
        words: known.words.clone(),
        text: text::compare_with(&known.name),
        if_different: text::if_different(&known.name),
        match_button: text::words_said(NbkWordsSaid::Match).into(),
        differ_button: text::words_said(NbkWordsSaid::Differ).into(),
        notice: NbkNotice::default(),
    }
}

impl Cards {
    fn other_name(&self, why: NbkNotTaken) -> Option<NbkPerson> {
        other_in(why).and_then(|number| self.person(number))
    }

    fn adding_page(&self, adding: &Adding, has_reader: bool, own_node: bool) -> NbkAddContactView {
        let whose = adding.whose.and_then(|number| self.person(number));
        let gone = || NbkLooked::LookAgain; // a contact who was removed since
        let looked = match &adding.looked {
            _ if adding.looking => NbkLooked::Looking,
            None => NbkLooked::NotAsked,
            Some(look) => match look {
                CardLook::YourOwn => NbkLooked::YourOwn,
                CardLook::AlreadyHeld { contact, in_use } => {
                    self.person(*contact).map_or_else(gone, |person| NbkLooked::AlreadyHeld { person, in_use: *in_use })
                }
                CardLook::OfContact(contact) => self.person(*contact).map_or_else(gone, |person| NbkLooked::OfContact { person }),
                CardLook::Takes(contact) => self.known(*contact).zip(self.person(*contact)).map_or_else(gone, |(known, person)| {
                    NbkLooked::Takes { person, compared: compared(known) }
                }),
                CardLook::Asks { .. } => NbkLooked::Asks,
                CardLook::NotAccepted(why) => NbkLooked::NotAccepted { why: *why },
                CardLook::Waits { .. } => NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { why: NbkUnfinished::WaitsForABlock } },
                CardLook::NodeCannotSay(_) => NbkLooked::NotAccepted { why: NbkNotAccepted::Unfinished { why: NbkUnfinished::NoAnswer } },
                CardLook::LookAgain | CardLook::NotSaved(_) => NbkLooked::LookAgain,
            },
        };
        let notice = match (&adding.looked, &looked) {
            _ if !has_reader => text::no_notebook_yet(),
            _ if adding.bad_name => text::name_refused(),
            (Some(CardLook::NotSaved(why)), _) => text::contacts_not_read(*why),
            // No server is named, and its name can be anything.
            (Some(CardLook::Waits { name }), _) => text::card_waits(name),
            (Some(CardLook::NodeCannotSay(why)), _) => text::node_cannot_find_card(*why == NoIndex::Unfinished),
            (_, NbkLooked::NotAccepted { why }) => notice_names_server(text::not_accepted(*why), own_node),
            _ => self.people.why.map(text::contacts_not_read).unwrap_or_default(),
        };
        let mut view = NbkAddContactView {
            fields: NbkFields::Typing,
            card_text: adding.text.clone(),
            notice,
            ..Default::default()
        };
        let mut same = None;
        if let (Some(CardLook::Asks { card, name, proof, why, same_keys, words }), NbkLooked::Asks) = (&adding.looked, &looked) {
            // By the name on the card and by the typed one: neither proves anything.
            let same_as = |name: &str| self.namesake(name, adding.whose);
            same = same_as(name).or_else(|| same_as(adding.name.as_str())).and_then(|known| self.person(known.number));
            let is_new = adding.whose.is_none();
            let typed = whose.as_ref().map_or(adding.name.as_str(), |person| person.name.as_str());
            let known = same.is_some();
            let other = match why {
                NbkWhyAsked::NotTaken { why } => self.other_name(*why).map_or(String::new(), |person| person.name),
                _ => String::new(),
            };
            view = NbkAddContactView {
                card: hex::encode(card),
                card_name: name.clone(),
                card_has_proof: Some(*proof),
                why: Some(*why),
                why_text: text::why_asked(*why, whose.as_ref().map_or("", |person| &person.name), &other, own_node),
                same_keys: *same_keys,
                same_name_text: same.as_ref().map_or(String::new(), |person| text::same_name(&person.name)),
                contact_name: adding.name.clone(),
                contact_name_note: text::NAME_ON_CARD.into(),
                words: words.clone(),
                words_title: text::DO_THEY_MATCH.into(),
                words_text: text::compare_with(typed),
                words_detail: text::words_detail(typed, known),
                buttons: [NbkAddAs::WordsMatch, NbkAddAs::WithoutComparing]
                    .map(|add| NbkAddButton { add, label: text::add_label(add, known, is_new).into() })
                    .into(),
                without_text: if known { text::SECOND_WITHOUT_COMPARING.into() } else { text::without_comparing(typed) },
                leave_button: text::DONT_ADD.into(),
                ..view
            };
        }
        (view.title, view.text) = text::looked(
            &looked,
            same.as_ref().map(|person| person.name.as_str()),
            whose.as_ref().map(|person| person.name.as_str()),
        );
        if adding.behind_note && !matches!(looked, NbkLooked::NotAsked | NbkLooked::Looking) {
            view.text = text::card_behind_note(&looked, if looked == NbkLooked::Asks && same.is_none() { "" } else { &view.text });
            view.leave_button = text::BACK_TO_NOTE.into();
        }
        (view.whose, view.looked, view.same_name) = (whose, looked, same);
        view
    }

    fn contact_page(&self, page: &Page, own_node: bool) -> NbkContactView {
        let Some(known) = self.known(page.number) else { return NbkContactView::default() };
        let name = known.name.as_str();
        let other = known.refused.and_then(|why| self.other_name(why));
        let proposed = known.card.name();
        let proposes = !proposed.is_empty() && !same_name(proposed, name);
        let asks_for_card = known.stopped || known.asks_for_card();
        let other_name = other.as_ref().map_or("", |person| &person.name);
        NbkContactView {
            person: self.person(page.number),
            fields: NbkFields::Typing,
            name: page.name.clone().unwrap_or_else(|| name.into()),
            compared: compared(known),
            compared_text: text::compared(compared(known), name),
            compare_button: text::compare_words(compared(known), known.chain).into(),
            card_has_proof: known.card.has_promise(),
            proposed_name: if proposes { proposed.into() } else { String::new() },
            proposed_name_text: if proposes { text::proposed_name(proposed) } else { String::new() },
            chain: known.chain,
            chain_text: text::contact_chain(known.chain, name, own_node),
            stopped: known.stopped,
            not_taken: known.refused,
            stopped_notice: if known.stopped { text::not_taken(known.refused, name, other_name) } else { NbkNotice::default() },
            new_card_button: if asks_for_card { text::LOOK_AT_NEW_CARD } else { "" }.into(),
            can_get_private: Some(if known.asks_for_card() { NbkHasCard::HasToBeCompared } else { NbkHasCard::Yes }),
            write_button: text::write_to(name),
            remove_button: text::REMOVE_CONTACT.into(),
            notice: match self.not_saved {
                Some(why) => text::contacts_not_read(why),
                None if page.bad_name => text::name_refused(),
                // As before a new contact, it is said and not refused.
                None => page.name.as_ref().and_then(|typed| self.namesake(typed.as_str(), Some(page.number)))
                    .map_or_else(NbkNotice::default, |other| text::name_of_another(&other.name)),
            },
            question: text::contact_question(page.ask, name),
            write_refused: if known.asks_for_card() { text::write_refused(name) } else { String::new() },
            other,
        }
    }
}
