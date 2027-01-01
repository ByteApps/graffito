//! The page of one note, on the shell thread: its text, who sent it, what the owner says of that, and
//! its password. The work is in `nbk_open.rs`.
//!
//! The page is made anew from the facts of its notebook at every paint, and is there only while its
//! route is: at a lock, at an erase and when it is left, text, names and password are gone. A tap
//! counts only for the note and the person that the page showed. A mark is of one note, is shown only
//! after it was saved, and never says that a sender is proven.

use app_core::notes_core::note_format::parse::Txid;

use super::super::nbk_facts::id_text;
use super::super::nbk_work::{GivenCard, Tried, Typed};
use super::*;
use crate::copy::notebooks::name_server;
use crate::copy::notebooks_cards as text;
use crate::secret::Secret;

/// The note of the open page. No text, no name and no password.
pub(super) struct Page {
    number: u32,
    id: String,
    about: bool,
    picking: bool,
    behind: NbkCardBehind,
    /// Why the owner's node cannot find it, beside `NotChecked`.
    no_index: Option<NoIndex>,
    /// `Working`, or what the last try came to. `NotNeeded`: there was none.
    password: NbkNotePassword,
    /// Of what was asked last. An answer to an earlier question is dropped.
    turn: u64,
    /// The owner sees it: saving that was started.
    read: bool,
}

impl Page {
    fn new(number: u32, id: String) -> Self {
        Page {
            number, id,
            about: false, picking: false, behind: NbkCardBehind::NotAsked, no_index: None, password: NbkNotePassword::NotNeeded, turn: 0,
            read: false,
        }
    }

    /// The notebooks are closed: only which note it is stays.
    pub fn close(&mut self) {
        *self = Page::new(self.number, std::mem::take(&mut self.id));
    }

    #[cfg(test)]
    pub fn is_idle(&self) -> bool {
        !self.about && !self.picking && self.behind == NbkCardBehind::NotAsked && self.password == NbkNotePassword::NotNeeded && self.turn == 0
    }
}

/// Who it is from can be asked: it is a note of somebody else, and it is open.
fn has_a_sender(note: &NbkNote) -> bool {
    note.closed.is_none() && note.from != NbkFrom::Myself && matches!(note.kind, NbkKind::Public | NbkKind::Private { .. })
}

impl Notebooks {
    fn note_of(&self, page: &Page) -> Option<(NbkNote, NbkCompared)> {
        let facts = &self.rows.get(&page.number)?.facts;
        let mut note = facts.page.notes.iter().find(|note| note.id == page.id)?.clone();
        self.cards.name_sender(&mut note, facts.marks.get(&page.id));
        note.name_server(self.own_node());
        let compared = self.cards.compared_sender(&note);
        Some((note, compared))
    }

    fn note_page(&self, page: &Page) -> Option<NbkNoteView> {
        let (note, compared) = self.note_of(page)?;
        let mut view = NbkNoteView { number: page.number, name: self.rows[&page.number].facts.row.name.clone(), ..Default::default() };
        if page.picking && NbkMark::of(&note) == NbkMark::Pick {
            view.pick = self.cards.everybody();
        }
        if !view.pick.is_empty() {
            view.picking = true;
            (view.pick_title, view.pick_text) = (text::WHO_SENT.into(), text::ONLY_THIS_NOTE.into());
        }
        if page.about && has_a_sender(&note) {
            let behind = if note.from == NbkFrom::Unknown { page.behind } else { NbkCardBehind::NotAsked };
            let (behind_text, behind_button) = text::card_behind(behind, note.not_sure);
            view.about = NbkAboutSender {
                open: true,
                behind,
                behind_text: match page.no_index.filter(|_| behind == NbkCardBehind::NotChecked) {
                    Some(why) => text::node_cannot_find_behind(why == NoIndex::Unfinished).into(),
                    None => name_server(behind_text, self.own_node()),
                },
                behind_button: behind_button.into(),
                write_button: proven_sender(&note).map_or_else(String::new, |person| text::write_to(&person.name)),
                ..Default::default()
            };
        }
        view.set_note(note, compared);
        if page.password != NbkNotePassword::NotNeeded {
            view.set_password(page.password, Secret::default()); // the worker has it, and nobody else
        }
        Some(view)
    }
}

fn proven_sender(note: &NbkNote) -> Option<&NbkPerson> {
    match &note.from {
        NbkFrom::Contact { person, .. } if note.proven => Some(person),
        _ => None,
    }
}

impl State {
    pub(super) fn on_note(&mut self, a: NbkAction) {
        // It opens in a locked notebook too, and says so.
        if let NbkAction::OpenNote(id) = &a {
            return self.open_note(id);
        }
        if let NbkAction::OpenWithPassword(id, _) = &a {
            self.password_after_lock(id);
        }
        if self.keys.nbk.closed().is_some() || self.view.ui.screen != Route::NbkNotePage {
            return;
        }
        // Below, only what the page showed.
        let view = &self.view.nbk_note_page;
        let is_this = |id: &str| view.note.id == id;
        match a {
            NbkAction::AboutSender(id, open) if is_this(&id) => self.show_about(open),
            NbkAction::LookAtSenderCard(id) if is_this(&id) && !view.about.behind_button.is_empty() => self.look_at_sender_card(),
            NbkAction::PickSender(id, open) if is_this(&id) => {
                let picks = open && view.mark == NbkMark::Pick;
                if let Some(page) = &mut self.keys.nbk.note {
                    (page.picking, page.about) = (picks, page.about && !picks);
                }
            }
            NbkAction::MarkVerified(id, contact) if NbkMark::verifies(&view.note, &id, contact) => self.mark_sender(Some((true, contact))),
            NbkAction::MarkFrom(id, contact) if is_this(&id) && view.pick.iter().any(|person| person.contact == contact) => {
                self.mark_sender(Some((false, contact)));
            }
            NbkAction::Unmark(id) if is_this(&id) && view.mark == NbkMark::Undo => self.mark_sender(None),
            NbkAction::OpenWithPassword(id, typed) if view.takes_password(&id) && !typed.is_empty() => self.try_password(typed),
            _ => return,
        }
        self.keys.nbk.stale = true;
    }

    fn open_note(&mut self, id: &str) {
        let nbk = &mut self.keys.nbk;
        let Some(number) = nbk.shown.filter(|_| self.view.ui.screen == Route::NbkNotebook) else { return };
        let there = nbk.rows.get(&number).is_some_and(|row| row.facts.page.notes.iter().any(|note| note.id == id));
        if there {
            nbk.note = Some(Page::new(number, id.into()));
            nbk.stale = true;
            self.view.ui.screen = Route::NbkNotePage;
            self.note_again();
        }
    }

    /// After an unlock no private note is open and no sender is known before a refresh.
    pub(super) fn note_again(&mut self) {
        let nbk = &self.keys.nbk;
        let Some(page) = nbk.note.as_ref().filter(|_| nbk.ready && self.view.ui.screen == Route::NbkNotePage) else { return };
        let number = page.number;
        if nbk.rows.get(&number).is_some_and(|row| row.facts.row.status == NbkStatus::NotAsked) {
            self.look_at_notebooks(Job::One { number, whole: false });
        }
    }

    // --- its password ---

    /// It was typed before a lock, and the unlock that it asked for comes without it, before the note is
    /// there again: the owner is told to type it once more.
    fn password_after_lock(&mut self, id: &str) {
        let note = &self.view.nbk_note_page.note;
        let waits = self.view.ui.screen == Route::NbkNotePage && note.id == id && matches!(note.closed, Some(NbkClosed::Locked | NbkClosed::NotYet));
        if waits && self.keys.nbk.failed.is_none() {
            self.view.ui.status = text::TYPE_AGAIN.into();
        }
    }

    fn try_password(&mut self, password: Secret) {
        self.clear_status_if(text::TYPE_AGAIN);
        let nbk = &mut self.keys.nbk;
        let turn = nbk.write.next_turn();
        let Some((page, note)) = nbk.note.as_mut().and_then(|page| { let id = id_of(&page.id)?; Some((page, id)) }) else { return };
        (page.turn, page.password) = (turn, NbkNotePassword::Working);
        let number = page.number;
        nbk.says(|open| open.says_password(Typed { number, turn, note, password }));
        self.start_opening(number);
    }

    /// Needs no server, so it is not started by [`State::look_at_notebooks`].
    fn start_opening(&mut self, number: u32) {
        let (job, poster) = (Job::Password(number), self.poster.clone());
        let nbk = &mut self.keys.nbk;
        let Some(Unlocked(open)) = nbk.open.as_ref().filter(|_| !nbk.busy.contains(&job)) else { return }; // the one that runs goes on with this
        nbk.busy.insert(job);
        let end = End { poster, id: open.id, job, list: None, waits: false };
        let key = format!("nbk{}/{job:?}", open.id);
        let open = Arc::downgrade(open);
        scan_lane_submit(key, move || {
            let _end = end;
            if let Some(open) = open.upgrade() {
                let _ = open.try_passwords(number); // over: nobody hears it
            }
        });
    }

    /// The note is open now, also if its page was left meanwhile: the list shows it until the lock.
    pub(super) fn password_tried(&mut self, number: u32, turn: u64, note: &Txid, tried: Tried) {
        let nbk = &mut self.keys.nbk;
        let mut state = NbkNotePassword::NotNeeded;
        let is_open = matches!(tried, Tried::Open(_));
        let what = match &tried {
            Tried::Open(text) => Some(Ok(text.as_str())),
            Tried::Closed(why) => Some(Err(*why)),
            Tried::No(why) => { state = *why; None }
        };
        if let (Some(row), Some(what)) = (nbk.rows.get_mut(&number), what) {
            row.facts.set_text(&id_text(note), what);
        }
        drop(tried); // wiped: only the facts have the text now
        if let Some(page) = nbk.note.as_mut().filter(|page| page.turn == turn) {
            page.password = state;
        }
        if is_open {
            self.look_at_notebooks(Job::One { number, whole: false }); // it says who sent it
        }
    }

    // --- who sent it ---

    fn show_about(&mut self, open: bool) {
        let note = &self.view.nbk_note_page.note;
        let (shown, asks) = (open && has_a_sender(note), note.from == NbkFrom::Unknown);
        let Some(page) = &mut self.keys.nbk.note else { return };
        // A second tap asks nothing, and a card that was found is not looked for again.
        let known = page.about || !matches!(page.behind, NbkCardBehind::NotAsked | NbkCardBehind::NotChecked);
        (page.about, page.picking) = (shown, page.picking && !shown);
        let Some(id) = id_of(&page.id).filter(|_| shown && asks && !known) else { return };
        let number = page.number;
        let turn = self.keys.nbk.write.next_turn();
        if let Some(page) = &mut self.keys.nbk.note {
            (page.turn, page.behind, page.no_index) = (turn, NbkCardBehind::NotAsked, None);
        }
        self.keys.nbk.says(|open| open.says_behind(number, turn, id));
        self.start_card_job(Job::Behind(number));
    }

    pub(super) fn behind_said(&mut self, turn: u64, found: NbkCardBehind, no_index: Option<NoIndex>) {
        if let Some(page) = self.keys.nbk.note.as_mut().filter(|page| page.turn == turn) {
            (page.behind, page.no_index) = (found, no_index);
        }
    }

    /// The job is gone without an answer.
    pub(super) fn note_without_answer(&mut self, job: Job) {
        let Some(page) = &mut self.keys.nbk.note else { return };
        match job {
            Job::Password(number) if page.number == number && page.password == NbkNotePassword::Working => {
                page.password = NbkNotePassword::Asked;
            }
            Job::Behind(number) if page.number == number && page.about && page.behind == NbkCardBehind::NotAsked => {
                page.behind = NbkCardBehind::NotChecked;
            }
            _ => {}
        }
    }

    pub(super) fn password_job_ended(&mut self, number: u32) {
        let job = Job::Password(number);
        if self.keys.nbk.open.as_ref().is_some_and(|open| open.0.has_card_job(job)) {
            self.start_opening(number);
        } else {
            self.note_without_answer(job);
        }
    }

    fn look_at_sender_card(&mut self) {
        let Some((number, note)) = self.keys.nbk.note.as_ref().and_then(|page| Some((page.number, id_of(&page.id)?))) else { return };
        self.open_adding(None);
        self.view.ui.return_screen = Route::NbkNotePage;
        self.look_at_given_with(number, GivenCard::BehindNote(note), Secret::default());
    }

    /// `None`: take it back. Else whether the note named this contact, and the contact: with the card
    /// in use now, so that the mark never goes to somebody who gets the same number or name.
    fn mark_sender(&mut self, says: Option<(bool, u32)>) {
        let nbk = &mut self.keys.nbk;
        let mark = match says {
            None => None,
            Some((verified, contact)) => match nbk.cards.card_of(contact) {
                Some(card) => Some((verified, card)),
                None => return, // removed since
            },
        };
        let Some(page) = &mut nbk.note else { return };
        page.picking = false;
        if let (number, Some(id)) = (page.number, id_of(&page.id)) {
            nbk.marks.insert((number, id), mark); // in the place of an earlier choice that still waits
            self.save_marks(number);
        }
    }

    /// One after the other: the next one when this one has ended. A lock drops those that wait.
    pub(super) fn save_marks(&mut self, number: u32) {
        let nbk = &mut self.keys.nbk;
        if nbk.doing.contains(&Act { number, what: What::Mark }) {
            return;
        }
        let Some(note) = nbk.marks.keys().find(|(of, _)| *of == number).copied() else { return };
        let Some(mark) = nbk.marks.remove(&note) else { return };
        if !self.act(number, Given::Mark(note.1, mark)) {
            self.view.ui.status = text::MARK_NOT_SAVED.into();
        }
    }

    pub(super) fn marked(&mut self, number: u32, note: &Txid, marks: &app_core::notebook_store::Marks) {
        if let Some(row) = self.keys.nbk.rows.get_mut(&number) {
            row.facts.set_marks(&id_text(note), marks);
        }
    }

    // --- the page ---

    /// Before every publish: what the page holds lives as long as the page. From the card behind the
    /// note and from the check words back leads here, so then only what is shown goes.
    pub(super) fn settle_note(&mut self) {
        if self.view.ui.screen != Route::NbkNotePage {
            self.clear_status_if(text::TYPE_AGAIN);
        }
        let ui = &mut self.view.ui;
        let on_page = ui.screen == Route::NbkNotePage;
        let comes_back = matches!(ui.screen, Route::NbkAddContact | Route::NbkCompare) && ui.return_screen == Route::NbkNotePage;
        let nbk = &mut self.keys.nbk;
        if nbk.note.is_some() && !on_page {
            nbk.says(|open| open.drop_note());
            match &mut nbk.note {
                Some(page) if comes_back => (page.picking, page.password) = (false, NbkNotePassword::NotNeeded),
                page => *page = None,
            }
        }
        let is_there = |page: &Page| {
            nbk.rows.get(&page.number).is_some_and(|row| row.facts.page.notes.iter().any(|note| note.id == page.id))
        };
        if on_page && !nbk.note.as_ref().is_some_and(is_there) {
            // It is not in the notebook any more.
            (ui.screen, nbk.note) = (Route::NbkNotebook, None);
        }
        let on_page = ui.screen == Route::NbkNotePage;
        nbk.stale |= self.view.nbk_note_page.note.id.is_empty() == nbk.note.as_ref().is_some_and(|_| on_page);
    }

    pub(super) fn paint_note(&mut self) {
        let nbk = &self.keys.nbk;
        let on_page = self.view.ui.screen == Route::NbkNotePage;
        let view = nbk.note.as_ref().filter(|_| on_page).and_then(|page| nbk.note_page(page));
        *self.view.nbk_note_page = view.unwrap_or_default();
        self.save_as_read();
    }

    /// The owner sees the note, and not that it is closed.
    fn save_as_read(&mut self) {
        let note = &self.view.nbk_note_page.note;
        if !note.unread || note.closed.is_some() || !self.keys.nbk.ready {
            return;
        }
        let Some(page) = self.keys.nbk.note.as_ref().filter(|page| !page.read) else { return };
        if let (number, Some(id)) = (page.number, id_of(&page.id)) {
            // While another one is being saved: when that has ended.
            let started = self.act(number, Given::Read(id));
            if let Some(page) = &mut self.keys.nbk.note {
                page.read = started;
            }
        }
    }
}
