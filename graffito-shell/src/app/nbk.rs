//! The new notebooks in the shell (`view/nbk.rs`, unit 14 of the notebook shell plan): what is
//! open, what runs, and what the views say. Only with `AppConfig::new_notebooks`; without it
//! nothing here does anything.
//!
//! [`State::settle_notebooks`] runs before every publish and compares the wallet that is open with
//! the notebooks that are. So no handler that changes the wallet, the network or the server, locks
//! or erases has to know of them. The work is in `nbk_work.rs`, on workers; what they say comes
//! back through [`State::notebooks_said`], and counts only for the notebooks it was made for.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use app_core::chain::{AnyTransport, ChainClient, NoIndex};
use app_core::notebook_account::Notebook;
use app_core::notes_core::note_format::card::CardHash;
use app_core::notes_core::note_format::parse::Txid;

use super::nbk_facts::{set_row_status, set_status, Facts};
use super::nbk_work::{hold_disk, next_number, About, Act, ActEnd, Did, End, Given, Job, News, Open, Sendings, Server, Shown, Unsaved, What};
use super::pending::{open_client, post, scan_lane_submit, NetOpGuard};
use super::screens::core_node_key;
use super::State;
use crate::copy::notebooks as text;
use crate::view::*;
use crate::{NbkAction, Route};

/// Writing, reviewing and sending.
#[path = "nbk_write.rs"]
mod write;

/// The own card and the contacts.
#[path = "nbk_cards.rs"]
mod cards;

/// The page of one note.
#[path = "nbk_note.rs"]
mod note;

/// How long a job waits before it asks a node again that searches or loads.
const ASK_AGAIN: Duration = if cfg!(test) { Duration::from_millis(50) } else { Duration::from_secs(20) };

/// How many refreshes follow by themselves until the owner refreshes or opens the page. One gets to 256
/// notes even if no card opens any of them, and to thousands that open: so this is for 10,000 at least.
/// A server can make up new notes for ever.
const GOES_ON: u32 = 40;

/// A notebook that the list shows.
struct Row {
    facts: Facts,
    /// While a job looks at it.
    looking: Option<NbkStatus>,
    /// Received notes are left, and the next refresh gets to more of them.
    goes_on: bool,
}

/// The notebooks of the wallet that is open. The keys are in [`Open`], which goes at the lock.
#[derive(Default)]
pub(in crate::app) struct Notebooks {
    /// `AppConfig::new_notebooks`
    on: bool,
    /// Whose `rows` are kept, also while locked. `None`: no wallet with a seed is open.
    about: Option<About>,
    open: Option<Unlocked>,
    /// The files are read. Before that a job waits in `wanted`.
    ready: bool,
    wanted: BTreeSet<Job>,
    /// They could not be opened: why. Tried again when the owner asks.
    failed: Option<NbkStatus>,
    /// Asked for and not ended.
    busy: BTreeSet<Job>,
    /// Asked for while the same job ran, with something that this one may not have seen any more: they
    /// start once more when it ends. The owner has no way to stop a job but a lock, which ends these too.
    again: BTreeSet<Job>,
    /// They come again when the owner's node has searched further. Nothing of them runs or keeps
    /// keys meanwhile. With the number of the wait: a job that was started again by hand is not
    /// started by an earlier wait too.
    waiting: BTreeMap<Job, u64>,
    waits: u64,
    /// The server that is set, also while locked. All pages name it by this.
    server: Option<String>,
    rows: BTreeMap<u32, Row>,
    /// What the last search for notebooks said.
    list: NbkStatus,
    /// That one stopped with as many new notebooks as searches add by themselves.
    more: bool,
    /// It found no further one, and nobody saw the owner's node end that search.
    maybe_more: bool,
    /// Why the last new notebook was not made, until the next search for notebooks.
    no_new: Option<NbkWhyNoNew>,
    /// Asked for on the disk and not ended.
    doing: BTreeSet<Act>,
    /// The last word of the owner on who sent a note, by notebook and note, while an earlier mark in that
    /// notebook is being saved. By the card, as in [`Given::Mark`].
    marks: BTreeMap<(u32, Txid), Option<(bool, CardHash)>>,
    /// The notebook of the open page.
    shown: Option<u32>,
    /// Its page is on the screen, as the views were filled last. Only then the opened private texts
    /// are in them; [`Facts::page`] keeps those until the lock, so that nothing is asked for again
    /// when the owner comes back.
    page_open: bool,
    /// How many refreshes followed by themselves: see [`GOES_ON`]. Only the owner starts it again, so it
    /// stays at a lock and when the page is left.
    went_on: u32,
    /// What "Add bitcoin" shows.
    adding: Option<Adding>,
    /// Writing: what is typed, and the review on the page.
    write: Box<write::Writes>,
    /// The own card and the contacts: what is on their pages.
    cards: Box<cards::Cards>,
    /// The note of the open page.
    note: Option<note::Page>,
    /// The rename dialog is about this one, and not about an old notebook.
    renaming: Option<u32>,
    /// Over a lock and a change of the server, for as long as `about` is the same.
    unsaved: Unsaved,
    /// Also of the other pages, and over another wallet.
    pub(super) sendings: Sendings,
    /// [`Facts::lacking`], as the last look said.
    lacking: BTreeSet<u32>,
    /// The page of all bitcoin has searched by itself for what was sent until this [`Sendings::count`].
    searched_for: u64,
    /// The views do not say all of the above yet.
    stale: bool,
}

/// The page "Add bitcoin".
struct Adding {
    number: u32,
    /// `None`: asked for.
    shown: Option<Result<Shown, NbkNoAddress>>,
    /// The owner wants the used one.
    old: bool,
    /// Something was seen while the address was asked for: ask once more.
    again: bool,
}

/// The shell's hold on [`Open`]: without it no worker goes on.
struct Unlocked(Arc<Open>);

impl Drop for Unlocked {
    fn drop(&mut self) {
        println!("cb: nbk closed");
        self.0.close();
    }
}

impl Notebooks {
    /// The server that the notebooks ask is the owner's own node.
    fn own_node(&self) -> bool {
        self.server.as_ref().is_some_and(|url| core_node_key(url).is_some())
    }

    pub fn new(on: bool) -> Self {
        Notebooks { on, ..Default::default() }
    }

    fn close(&mut self) {
        self.open = None;
        self.ready = false;
        self.failed = None;
        self.wanted.clear();
        self.busy.clear();
        self.again.clear();
        self.waiting.clear();
        self.doing.clear();
        self.marks.clear();
        self.write.close();
        self.cards.close();
        if let Some(note) = &mut self.note {
            note.close();
        }
        (self.more, self.maybe_more, self.no_new) = (false, false, None);
        self.lacking.clear();
        if let Some(adding) = &mut self.adding {
            (adding.shown, adding.old, adding.again) = (None, false, false);
        }
        for row in self.rows.values_mut() {
            row.looking = None;
            row.facts.lock();
            // Nobody is asked again before the owner does.
            if matches!(row.facts.row.status, NbkStatus::Searching { .. }) {
                set_row_status(&mut row.facts.row, NbkStatus::NotAsked);
            }
        }
        self.stale = true;
    }

    /// Nothing of this wallet is left here.
    pub fn forget(&mut self) {
        *self = Notebooks { stale: true, sendings: self.sendings.clone(), ..Notebooks::new(self.on) };
    }
}

/// The lock of the pages that [`State::paint_notebooks`] does not fill: no name of a person, no
/// check word, nothing that was typed and no review is left, and the clients empty their fields.
/// Only who sent a public note stays, as in the locked notebook.
fn lock_pages(v: &mut Views, own_node: bool) {
    v.nbk_write.lock();
    v.nbk_own_card.lock();
    v.nbk_record_card.lock();
    v.nbk_contacts.lock();
    v.nbk_add_contact.lock();
    v.nbk_contact.lock();
    v.nbk_compare.lock();
    v.nbk_note_page.lock();
    v.nbk_close.lock();
    v.nbk_received_sats.lock();
    *v.nbk_review = NbkReviewView::default();
    *v.nbk_step_review = NbkStepReviewView::default();
    *v.nbk_faster = NbkFasterView::default(); // says to whom the note went
    write::lock_sent(&mut v.nbk_sent, own_node);
    // It can list cards by name. Without it no answer counts.
    v.nbk_card_settings.question = NbkCardQuestion::default();
    v.nbk_card_settings.can_make_card = false;
}

/// Another wallet or network: nothing on these pages is about it.
fn forget_pages(v: &mut Views) {
    lock_pages(v, false); // what it says of the server goes too
    v.nbk_add_bitcoin = Default::default();
    v.nbk_write = Default::default();
    v.nbk_sent = Default::default();
    (v.nbk_own_card, v.nbk_record_card, v.nbk_card_settings) = Default::default();
    (v.nbk_contacts, v.nbk_add_contact, v.nbk_contact, v.nbk_compare) = Default::default();
    (v.nbk_note_page, v.nbk_close) = Default::default();
    (v.nbk_bitcoin, v.nbk_received_sats) = Default::default();
}

impl State {
    /// Before every publish.
    pub(in crate::app) fn settle_notebooks(&mut self) {
        if !self.keys.nbk.on {
            return;
        }
        let watch = self.ident.as_ref().is_none_or(|ident| ident.is_watch());
        let about = self.notebooks_fp8.clone().filter(|_| !watch).map(|phrase| About { phrase, network: self.network });
        if self.keys.nbk.about != about {
            self.end_renaming();
            forget_pages(&mut self.view);
            self.keys.nbk.forget();
            self.keys.nbk.about = about.clone();
        }
        // Wherever a wallet opens, a tab leads or back goes to the list of notebooks, it is this one.
        // A wallet without a recovery phrase has no new notebooks: it stays with the old list.
        if about.is_some() && self.view.ui.screen == Route::Notebooks {
            self.view.ui.screen = Route::NbkList;
        }
        let own_node = self.keys.nbk.own_node(); // of the server till now
        let unlocked = self.has_material() && !self.keys.material.is_away();
        if about.is_some() && !unlocked {
            self.end_renaming();
            self.keys.nbk.write.lock();
            self.keys.nbk.cards.lock();
            lock_pages(&mut self.view, own_node); // also what came back after the lock
        }
        let server = self.base_url();
        let nbk = &mut self.keys.nbk;
        if nbk.open.is_some() && (!unlocked || nbk.server != server) {
            nbk.close();
        }
        if nbk.server != server {
            nbk.server = server;
            nbk.stale |= about.is_some();
        }
        if let Some(about) = about.filter(|_| unlocked && nbk.open.is_none() && nbk.failed.is_none()) {
            self.open_notebooks(about);
        }
        self.settle_writing(own_node);
        self.settle_cards();
        self.settle_note();
        // After what can lead back to the page.
        let page_open = self.view.ui.screen == Route::NbkNotebook;
        if std::mem::replace(&mut self.keys.nbk.page_open, page_open) != page_open && self.keys.nbk.shown.is_some() {
            self.keys.nbk.stale = true;
        }
        self.go_on_with_notes();
        self.search_for_what_was_sent();
        if std::mem::take(&mut self.keys.nbk.stale) {
            self.paint_notebooks();
        }
    }

    /// The open page has received notes that the last refresh did not get to: the next refresh. One at a
    /// time, at most [`GOES_ON`], and none after an error or after one that got no further.
    fn go_on_with_notes(&mut self) {
        let nbk = &mut self.keys.nbk;
        let Some(number) = nbk.shown.filter(|_| self.view.ui.screen == Route::NbkNotebook) else { return };
        if nbk.open.is_none() || !nbk.ready || !nbk.busy.is_empty() || !nbk.waiting.is_empty() || nbk.went_on >= GOES_ON {
            return;
        }
        let Some(row) = nbk.rows.get_mut(&number) else { return };
        let good = matches!(row.facts.page.status, NbkStatus::UpToDate | NbkStatus::NeedsOwner);
        if good && std::mem::take(&mut row.goes_on) {
            nbk.went_on += 1;
            self.look_at_notebooks(Job::One { number, whole: false });
        }
    }

    /// The app leaves the screen: the notebooks and their pages, at once, also if it is back before the next publish.
    pub(in crate::app) fn lock_notebooks(&mut self) {
        let own_node = self.keys.nbk.own_node();
        if self.keys.nbk.open.is_some() {
            self.keys.nbk.close();
        }
        if self.keys.nbk.about.is_some() {
            self.end_renaming();
            self.keys.nbk.write.lock();
            self.keys.nbk.cards.lock();
            lock_pages(&mut self.view, own_node);
        }
    }

    /// The dialog goes with what it is about.
    fn end_renaming(&mut self) {
        if self.keys.nbk.renaming.take().is_some() {
            self.on_nb_rename_cancel();
        }
    }

    /// Every file of the new notebooks, of all wallets on this device: also in a build that does
    /// not offer them. `false`: one is left, and the caller says so. Never refused: a process that
    /// holds the files is waited for 2 s at most, on this thread, and then they go all the same.
    /// Before that, a worker that is in the middle of a file waits for that process as long: 4 s in
    /// all, and what the disk takes. No worker asks a server or the key store meanwhile.
    pub(in crate::app) fn erase_notebooks(&mut self) -> bool {
        self.end_renaming();
        self.keys.nbk.forget();
        // A worker writes before this or not at all.
        let _held = hold_disk();
        let gone = app_core::notebook_store::erase_all(&self.data_dir);
        if let Err(why) = &gone {
            println!("cb: nbk erase err={why:?}");
        }
        gone.is_ok()
    }

    fn open_notebooks(&mut self, about: About) {
        let cell = self.keys.material.downgrade();
        let unsaved = self.keys.nbk.unsaved.clone();
        let open = Arc::new(Open::new(about, self.poster.clone(), cell, self.data_dir.clone(), self.host.clone(), unsaved, self.keys.nbk.sendings.clone()));
        let worker = Arc::downgrade(&open);
        self.keys.nbk.open = Some(Unlocked(open));
        self.keys.nbk.stale = true;
        let work = move || {
            if let Some(open) = worker.upgrade() {
                open.open_all();
            }
        };
        if crate::app::pending::worker("nbk-open").spawn(work).is_err() {
            self.keys.nbk.close();
            self.keys.nbk.failed = Some(NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused });
        }
    }

    /// The actions of the new notebooks.
    pub(in crate::app) fn on_nbk(&mut self, a: NbkAction) {
        if !self.keys.nbk.on {
            return;
        }
        match a {
            NbkAction::RefreshList => {
                self.scan_again_after_failure();
                self.try_to_open_again();
                if !self.keys.nbk.busy.contains(&Job::Further) {
                    self.look_at_notebooks(Job::List);
                }
            }
            NbkAction::LookFurther => {
                if self.keys.nbk.more && !self.keys.nbk.looks_at_list() {
                    self.look_at_notebooks(Job::Further);
                }
            }
            // The seed is here by now ([`State::unlock_first`]).
            NbkAction::Unlock => self.try_to_open_again(),
            NbkAction::Open(number) => {
                if self.keys.nbk.rows.contains_key(&number) {
                    (self.keys.nbk.shown, self.keys.nbk.went_on) = (Some(number), 0);
                    self.keys.nbk.stale = true;
                    self.view.ui.screen = Route::NbkNotebook;
                }
            }
            NbkAction::Refresh => {
                if let Some(number) = self.keys.nbk.shown {
                    self.keys.nbk.went_on = 0;
                    self.look_at_notebooks(Job::One { number, whole: false });
                }
            }
            NbkAction::SearchAgain(number) => {
                if self.keys.nbk.rows.contains_key(&number) {
                    self.keys.nbk.went_on = 0;
                    self.look_at_notebooks(Job::One { number, whole: true });
                }
            }
            NbkAction::Create(name) => {
                if self.keys.nbk.new_one(self.keys.nbk.closed()) == NbkNew::Ready {
                    self.keys.nbk.says(|open| open.says_name(name));
                    self.look_at_notebooks(Job::Create);
                }
            }
            NbkAction::RenameStart(number) => {
                let nbk = &mut self.keys.nbk;
                if let Some(row) = nbk.rows.get(&number).filter(|_| nbk.ready) {
                    let name = row.facts.row.name.clone();
                    if let Ok(index) = i32::try_from(number) {
                        nbk.renaming = Some(number);
                        (self.view.ui.nb_rename_index, self.view.modals.nb_rename_input) = (index, name.into());
                    }
                }
            }
            NbkAction::Archive(number, away) => {
                self.act(number, Given::Archive(away));
            }
            NbkAction::AddBitcoin => {
                if let Some(number) = self.keys.nbk.shown.filter(|number| self.keys.nbk.rows.contains_key(number)) {
                    self.keys.nbk.adding = Some(Adding { number, shown: None, old: false, again: false });
                    self.keys.nbk.stale = true;
                    self.view.ui.screen = Route::NbkAddBitcoin;
                    self.ask_for_address();
                    // Whether the address was paid meanwhile, and what is on its way.
                    self.look_at_notebooks(Job::One { number, whole: false });
                }
            }
            NbkAction::UseOldAddress => {
                if let Some(adding) = &mut self.keys.nbk.adding {
                    adding.old = matches!(&adding.shown, Some(Ok(Shown { before: Some(_), .. })));
                    self.keys.nbk.stale = true;
                }
            }
            // Below, only what the open page shows: what it does not, the owner did not see.
            NbkAction::GiveUp(id) => {
                let offered = |page: &NbkView| page.waiting.iter().any(|w| w.id == id && w.give_up == NbkGiveUp::Offered);
                if let (Some(number), Some(id)) = (self.keys.nbk.shows(offered), id_of(&id)) {
                    self.act(number, Given::GiveUp(id));
                }
            }
            NbkAction::ToldOfLost(mut ids) => {
                let number = self.keys.nbk.shows(|page| {
                    ids.retain(|id| page.lost.iter().any(|lost| lost.id == *id));
                    !ids.is_empty()
                });
                if let Some(number) = number {
                    self.act(number, Given::ToldOfLost(ids.iter().filter_map(|id| id_of(id)).collect()));
                }
            }
            NbkAction::ToldOfCards(mut keys) => {
                let number = self.keys.nbk.shows(|page| {
                    keys.retain(|key| page.gone_cards.iter().any(|card| card.key == *key));
                    !keys.is_empty()
                });
                if let Some(number) = number {
                    self.act(number, Given::ToldOfCards(keys.iter().filter_map(|key| key_of(key)).collect()));
                }
            }
            NbkAction::LetGoMissing(steps, cards) => {
                let same = |page: &NbkView| {
                    let shown: BTreeSet<_> = page.missing.cards.iter().map(|card| &card.key).collect();
                    page.missing.can_let_go
                        && steps.iter().collect::<BTreeSet<_>>() == page.missing.steps.iter().collect()
                        && cards.iter().collect::<BTreeSet<_>>() == shown
                };
                if let Some(number) = self.keys.nbk.shows(same) {
                    let steps = steps.iter().filter_map(|id| id_of(id)).collect();
                    self.act(number, Given::LetGoMissing(steps, cards.iter().filter_map(|key| key_of(key)).collect()));
                }
            }
            NbkAction::NameCard(name) => {
                let asked = |page: &NbkView| page.waits_for.iter().any(|w| w.why == NbkWhy::CardNameNeeded);
                if let Some(number) = self.keys.nbk.shows(asked).filter(|_| !name.trim().is_empty()) {
                    self.keys.nbk.says(|open| open.says_card(number, name));
                    self.look_again(Job::One { number, whole: false });
                }
            }
            a @ (NbkAction::WriteNote
            | NbkAction::AddContact(_)
            | NbkAction::AddAddress(_)
            | NbkAction::RemoveRecipient(_)
            | NbkAction::RecipientSats(..)
            | NbkAction::SetReaders(_)
            | NbkAction::NoteText(_)
            | NbkAction::PasswordOn(_)
            | NbkAction::NotePassword(_)
            | NbkAction::PasswordCost(_)
            | NbkAction::BringCard(_)
            | NbkAction::FeeSpeed(_)
            | NbkAction::FeeRate(_)
            | NbkAction::NotePasswordAgain(_)
            | NbkAction::ReviewNote
            | NbkAction::Send(_)
            | NbkAction::Answer(..)
            | NbkAction::SendAgain(_)
            | NbkAction::Faster(_)) => self.on_write(a),
            a @ (NbkAction::OwnCard | NbkAction::SaveCardFile | NbkAction::RecordCard(..) | NbkAction::CardName(_)
            | NbkAction::ReviewCard | NbkAction::CardSettings | NbkAction::SetSenderProof(_) | NbkAction::AnswerCard(..)
            | NbkAction::SendStep(_) | NbkAction::Contacts | NbkAction::AddContactCard(_) | NbkAction::CardText(_)
            | NbkAction::CardFile | NbkAction::ContactName(_) | NbkAction::AddCard(..) | NbkAction::OpenContact(_)
            | NbkAction::SaveContactName(_) | NbkAction::RemoveContact(_) | NbkAction::CompareWords(_)
            | NbkAction::WordsSaid(..) | NbkAction::AnswerContact(..) | NbkAction::WriteTo(_)
            | NbkAction::CloseNotebook | NbkAction::CloseToNotebook(_) | NbkAction::CloseToAddress(_) | NbkAction::ReviewClose
            | NbkAction::ReceivedSats | NbkAction::MoveReceived) => self.on_cards(a),
            a @ (NbkAction::OpenNote(_) | NbkAction::AboutSender(..) | NbkAction::LookAtSenderCard(_) | NbkAction::PickSender(..)
            | NbkAction::MarkVerified(..) | NbkAction::MarkFrom(..) | NbkAction::Unmark(_)
            | NbkAction::OpenWithPassword(..)) => self.on_note(a),
            NbkAction::AllBitcoin => self.open_all_bitcoin(),
            NbkAction::AskForCard(_) => {} // not wired yet
        }
        self.settle_notebooks();
    }

    /// "Save" in the rename dialog. `false`: it is about an old notebook.
    pub(in crate::app) fn rename_new_notebook(&mut self, name: &str) -> bool {
        let Some(number) = self.keys.nbk.renaming else { return false };
        let name = name.trim();
        let name = if name.is_empty() { app_core::notebooks::default_name(number) } else { name.into() };
        // The dialog stays while the last name is being written.
        if self.act(number, Given::Rename(name)) {
            self.end_renaming();
        }
        true
    }

    /// The rename dialog of the old notebooks opens, or a dialog was closed.
    pub(in crate::app) fn not_renaming_new_notebook(&mut self) {
        self.keys.nbk.renaming = None;
    }

    /// Does `given` on a thread of its own: it writes. `false`: not now.
    fn act(&mut self, number: u32, given: Given) -> bool {
        let nbk = &mut self.keys.nbk;
        let Some(Unlocked(open)) = nbk.open.as_ref().filter(|_| nbk.ready && nbk.rows.contains_key(&number)) else { return false };
        let act = Act { number, what: given.what() };
        if !nbk.doing.insert(act) {
            return false;
        }
        let end = ActEnd { poster: self.poster.clone(), id: open.id, act };
        let open = Arc::downgrade(open);
        let work = move || {
            let _end = end;
            if let Some(open) = open.upgrade() {
                open.act(number, given);
            }
        };
        // Without a thread `end` says that it ended.
        crate::app::pending::worker("nbk-act").spawn(work).is_ok()
    }

    fn ask_for_address(&mut self) {
        if let Some(number) = self.keys.nbk.adding.as_ref().map(|adding| adding.number) {
            let asked = self.act(number, Given::Address);
            if let Some(adding) = &mut self.keys.nbk.adding {
                adding.again = !asked;
            }
        }
    }

    /// Only while its page is open: nothing is handed out that nobody sees.
    fn asks_for_address(&self, number: u32) -> bool {
        self.view.ui.screen == Route::NbkAddBitcoin
            && self.keys.nbk.adding.as_ref().is_some_and(|adding| adding.number == number && !adding.old)
    }

    /// The list shows what a scan of the old notebooks or of the spending wallet says too. If one failed,
    /// a refresh of the list is the only one there.
    fn scan_again_after_failure(&mut self) {
        let status = &self.view.ui.status;
        if self.view.ui.screen != Route::NbkList || !crate::copy::is_sync_failure(status) {
            return;
        }
        if crate::copy::is_notes_sync_failure(status) {
            self.on_refresh_notebooks();
        } else {
            self.spending_refresh_async();
        }
    }

    fn try_to_open_again(&mut self) {
        if self.keys.nbk.failed.is_some() {
            self.keys.nbk.close();
            self.settle_notebooks();
        }
    }

    /// As [`Self::look_at_notebooks`]. If the same job runs, it can be past what this one is for: then
    /// once more when it ends.
    fn look_again(&mut self, what: Job) {
        if self.keys.nbk.busy.contains(&what) {
            self.keys.nbk.again.insert(what);
        } else {
            self.look_at_notebooks(what);
        }
    }

    /// Starts `what` on the one lane that all scans share, so there is one search at a time. The
    /// same job is not started twice, and one that comes before the files are read waits.
    fn look_at_notebooks(&mut self, what: Job) {
        let nbk = &mut self.keys.nbk;
        let Some(Unlocked(open)) = nbk.open.as_ref().filter(|_| nbk.failed.is_none()) else { return };
        if !nbk.ready {
            nbk.wanted.insert(what);
            return;
        }
        if nbk.busy.contains(&what) {
            println!("cb: nbk busy");
            return;
        }
        let (open, network) = (open.clone(), open.about.network);
        let Some(url) = self.base_url() else {
            let status = NbkStatus::ServerUnreachable { own_node: false };
            self.keys.nbk.did_not_run(what, status);
            self.keys.nbk.stale = true;
            return;
        };
        let login = self.core_rpc_login_source(network);
        let own_node = core_node_key(&url).is_some();
        let chosen = self.node_urls.contains_key(network.as_str());
        if matches!(what, Job::List | Job::Further) {
            let nbk = &mut self.keys.nbk;
            (nbk.more, nbk.maybe_more, nbk.no_new) = (false, false, None);
        }
        self.keys.nbk.busy.insert(what);
        self.keys.nbk.waiting.remove(&what);
        self.keys.nbk.stale = true;
        let mut end = End { poster: self.poster.clone(), id: open.id, job: what, list: None, waits: false };
        let key = format!("nbk{}/{what:?}", open.id);
        // A job that waits behind another one does not keep the keys.
        let open = Arc::downgrade(&open);
        let job = move || {
            let Some(open) = open.upgrade() else { return };
            let _busy = NetOpGuard::new(open.poster.clone());
            match open_client(&url, network, login.creds_for(&url)) {
                Ok(net) => {
                    let watch = |notebooks: &[&Notebook]| net.register_notebooks(notebooks, 0);
                    let searches = || node_searches(&net);
                    let height = || complete_height(&net);
                    let (searched_whole, no_index) = (|notebook: &Notebook| net.searched_whole(notebook), || no_index(&net));
                    let server = Server {
                        net: &net, watch: &watch, searches: &searches, height: &height,
                        searched_whole: &searched_whole, no_index: &no_index, own_node, chosen,
                    };
                    open.run(&server, &mut end);
                }
                Err(why) => open.no_server(why, own_node, &mut end),
            }
        };
        scan_lane_submit(key, job);
    }

    /// What a worker says. Nothing, if it is not of the notebooks that are open now.
    pub(in crate::app) fn notebooks_said(&mut self, id: u64, news: News) {
        let nbk = &mut self.keys.nbk;
        if nbk.open.as_ref().is_none_or(|open| open.0.id != id) {
            println!("cb: nbk stale-drop");
            return;
        }
        nbk.stale = true;
        match news {
            News::Opened(Err(why)) => {
                nbk.failed = Some(why);
                nbk.wanted.clear();
            }
            News::Opened(Ok((facts, list))) => {
                (nbk.ready, nbk.list) = (true, list);
                // What was kept while locked is from the same files, and older.
                nbk.rows = facts.into_iter().map(|facts| (facts.row.number, Row { facts, looking: None, goes_on: false })).collect();
                for job in std::mem::take(&mut nbk.wanted) {
                    self.look_at_notebooks(job);
                }
                if self.keys.nbk.adding.as_ref().is_some_and(|adding| self.asks_for_address(adding.number)) {
                    self.ask_for_address();
                }
                self.write_again();
                self.cards_again();
                self.note_again();
            }
            News::Looking(number, status) => {
                if let Some(row) = nbk.rows.get_mut(&number) {
                    row.looking = Some(status);
                }
            }
            News::Lacking(lacking) => nbk.lacking = lacking,
            News::Seen(mut facts) => {
                if let Some(lacking) = facts.lacking.take() {
                    nbk.lacking = lacking;
                }
                let number = facts.row.number;
                let before = nbk.rows.get(&number).map(|row| &row.facts);
                let goes_on = facts.gets_further(before);
                if before.is_some_and(|before| before.row.sats != facts.row.sats) {
                    nbk.cards.bitcoin_changed(number);
                }
                nbk.rows.insert(number, Row { facts: *facts, looking: None, goes_on });
                self.follow_sent(number);
                if self.asks_for_address(number) {
                    self.ask_for_address();
                }
            }
            News::Rates(rates) => self.can_price(rates),
            News::CanPrice => self.can_price(None),
            News::Priced(version, priced) => self.priced(version, priced),
            News::Before(turn, before) => self.before(turn, before),
            News::Reviewed(turn, made) => self.reviewed(turn, made),
            News::NotSent(id, why) => self.not_sent(&id, why),
            News::Sent(id, state) => self.sent(&id, state),
            News::People(people) => self.people_said(people),
            News::PeopleNotSaved(why) => self.people_not_saved(why),
            News::CardLooked(turn, looked) => self.card_looked(turn, *looked),
            News::Tried { number, turn, note, tried } => self.password_tried(number, turn, &note, tried),
            News::Behind(turn, found, no_index) => self.behind_said(turn, found, no_index),
            News::NotMarked => self.view.ui.status = crate::copy::notebooks_cards::MARK_NOT_SAVED.into(),
            News::Did(Did::Marks(number, note, marks)) => self.marked(number, &note, &marks),
            News::CardAdded(turn, contact) => self.card_added(turn, contact),
            News::OwnCard(number, page) => self.own_card_said(number, page),
            News::CardReviewed(turn, made) => self.card_reviewed(turn, made),
            News::Estimated(turn, said) => self.estimated(turn, said),
            News::StepReviewed(turn, made) => self.step_reviewed(turn, made),
            News::More => nbk.more = true,
            News::MaybeMore => nbk.maybe_more = true,
            News::Made(done) => nbk.no_new = done.err(),
            News::Did(Did::Address(number, shown)) => {
                if let Some(adding) = nbk.adding.as_mut().filter(|adding| adding.number == number) {
                    adding.shown = Some(shown);
                }
            }
            News::Did(Did::Listed(number, name, archived)) => {
                if let Some(row) = nbk.rows.get_mut(&number) {
                    row.facts.name(&name, archived);
                }
            }
            News::Did(Did::Book { number, now, whole }) => {
                if let Some(row) = nbk.rows.get_mut(&number) {
                    row.facts.set_book(*now);
                }
                self.look_again(Job::One { number, whole });
                self.own_card_again(number);
            }
            News::Acted(act) => {
                nbk.doing.remove(&act);
                let again = nbk.adding.as_ref().is_some_and(|adding| adding.again && adding.number == act.number);
                if act.what == What::Address && again && self.asks_for_address(act.number) {
                    self.ask_for_address();
                }
                if act.what == What::Mark {
                    self.save_marks(act.number);
                }
            }
            News::Failed(number, status) => nbk.set_status(number, status),
            News::Ended(job, list) => {
                nbk.busy.remove(&job);
                nbk.list = list.unwrap_or(nbk.list);
                if list == Some(NbkStatus::UpToDate) {
                    nbk.no_new = None; // also if it was refused after this search was asked for
                }
                if nbk.busy.is_empty() && nbk.waiting.is_empty() {
                    nbk.rows.values_mut().for_each(|row| row.looking = None);
                }
                match job {
                    Job::Review(number) => self.review_ended(number),
                    Job::OwnCard(_) | Job::ReviewCard(_) | Job::Card(_) | Job::Behind(_) | Job::Step(_) => self.card_job_ended(job),
                    Job::Password(number) => self.password_job_ended(number),
                    Job::One { number, whole } => {
                        self.step_looked(number);
                        // Searched as the notice of that page said. A quick look comes often, and the page is
                        // empty while it asks.
                        if whole && matches!(self.view.ui.screen, Route::NbkOwnCard | Route::NbkCardSettings) {
                            self.own_card_again(number);
                        } else if whole {
                            self.keys.nbk.cards.searched_for_record(number);
                        }
                    }
                    Job::List | Job::Further | Job::Create | Job::Write(_) => {}
                }
                if self.keys.nbk.again.remove(&job) {
                    self.look_at_notebooks(job);
                }
            }
            News::Waits(job) => {
                nbk.busy.remove(&job);
                nbk.again.remove(&job); // it comes again
                // The owner's wish for more is in the list by now. It must not start the count
                // again with every question.
                let job = if job == Job::Further { Job::List } else { job };
                nbk.waits += 1;
                let (wait, poster) = (nbk.waits, self.poster.clone());
                nbk.waiting.insert(job, wait);
                let sleep = move || {
                    std::thread::sleep(ASK_AGAIN);
                    post(&poster, move |st| st.notebooks_said(id, News::AskAgain(job, wait)));
                };
                if crate::app::pending::worker("nbk-wait").spawn(sleep).is_err() {
                    nbk.waiting.remove(&job);
                    nbk.did_not_run(job, NbkStatus::SearchStopped { own_node: true });
                }
            }
            News::AskAgain(job, wait) => {
                if nbk.waiting.get(&job) == Some(&wait) {
                    self.look_at_notebooks(job);
                }
            }
        }
    }

    fn paint_notebooks(&mut self) {
        let nbk = &self.keys.nbk;
        let own_node = nbk.own_node();
        let closed = nbk.closed();
        let status = match closed {
            Some(why) => why,
            None if nbk.looks_at_list() => NbkStatus::Searching { first: nbk.rows.is_empty(), own_node },
            None => nbk.list,
        };
        let stopped_there = nbk.more && matches!(status, NbkStatus::SearchStopped { .. });
        let notice = if stopped_there { text::more_notebooks() } else { text::list_notice(status) };
        let new_notebook = nbk.new_one(closed);
        let new_text = text::name_server(text::new_text(new_notebook), own_node);
        let mut list = NbkListView { offered: true, status, notice, new_notebook, new_text, ..Default::default() };
        for row in nbk.rows.values() {
            let mut shown = row.facts.row.clone();
            if let Some(status) = closed.or(row.looking) {
                set_row_status(&mut shown, status);
            }
            if row.facts.archived { &mut list.archived } else { &mut list.rows }.push(shown);
        }
        if list.rows.is_empty() && status == NbkStatus::UpToDate {
            list.empty_text = text::NO_NOTEBOOKS_YET.into();
            if nbk.maybe_more && list.archived.is_empty() {
                (list.empty_text, list.notice) = (text::NO_NOTEBOOKS_FOUND.into(), text::notebooks_end_not_seen());
            }
        }
        let page = nbk.shown.and_then(|number| nbk.rows.get(&number)).map(|row| {
            let mut page = row.facts.page.clone();
            page.notes.iter_mut().for_each(|note| nbk.cards.name_sender(note, row.facts.marks.get(&note.id)));
            if let Some(status) = closed.or(row.looking) {
                set_status(&mut page, status);
            }
            page.name_server(own_node);
            if !nbk.page_open {
                page.close_private_texts();
            }
            page
        });
        let adding = nbk.adding.as_ref().and_then(|adding| Some(adding.page(&nbk.rows.get(&adding.number)?.facts, closed)));
        (self.view.nbk_list, self.view.nbk) = (list, page.unwrap_or_default());
        self.view.nbk_add_bitcoin = adding.unwrap_or_default();
        self.view.nbk_bitcoin = self.keys.nbk.all_bitcoin();
        self.paint_writing();
        self.paint_cards();
        self.paint_note();
    }
}

/// Whether the owner's node searches its chain now, or does not say. Other servers have no search.
fn node_searches(net: &ChainClient<AnyTransport>) -> bool {
    match &net.transport {
        AnyTransport::Core(node) => !node.preflight().is_ok_and(|node| node.wallet_scanning == Some(false)),
        _ => false,
    }
}

/// How long the chain of the server is. `None`: it does not say, or a node knows of blocks that it
/// does not have yet.
fn complete_height(net: &ChainClient<AnyTransport>) -> Option<u64> {
    match &net.transport {
        AnyTransport::Core(node) => node.complete_height().ok()?,
        _ => net.tip_height().ok(),
    }
}

/// Why the owner's node cannot say that something is not there. Other servers can.
fn no_index(net: &ChainClient<AnyTransport>) -> Option<NoIndex> {
    match &net.transport {
        AnyTransport::Core(node) => node.no_index().ok()?,
        _ => None,
    }
}

/// As `id_text` wrote it.
fn id_of(id: &str) -> Option<Txid> {
    let mut bytes = key_of(id)?;
    bytes.reverse();
    Some(bytes)
}

fn key_of(key: &str) -> Option<[u8; 32]> {
    hex::decode(key).ok()?.try_into().ok()
}

impl Adding {
    /// `closed`: why no notebook is open.
    fn page(&self, facts: &Facts, closed: Option<NbkStatus>) -> NbkAddBitcoinView {
        let (state, address) = match (closed, &self.shown) {
            (Some(NbkStatus::NotReadable { why }), _) => match why {
                NbkNotReadable::Opening => (NbkAddress::NotAsked, None),
                NbkNotReadable::Locked => (NbkAddress::NotYet { why: NbkNoAddress::Locked }, None),
                NbkNotReadable::NewerApp => (NbkAddress::NotYet { why: NbkNoAddress::NewerApp }, None),
                NbkNotReadable::FileMissing | NbkNotReadable::FileSetAside | NbkNotReadable::DiskRefused => {
                    (NbkAddress::NotYet { why: NbkNoAddress::DiskRefused }, None)
                }
            },
            (Some(_), _) | (None, None) => (NbkAddress::NotAsked, None),
            (None, Some(Err(why))) => (NbkAddress::NotYet { why: *why }, None),
            (None, Some(Ok(Shown { address, again, before }))) => match before {
                Some(before) if self.old => (NbkAddress::UsedAnyway, Some(before)),
                // Whoever has it could link the payments: this comes before the other one.
                _ if *again => (NbkAddress::ShownAgain, Some(address)),
                Some(_) => (NbkAddress::FreshAfterUsed, Some(address)),
                None => (NbkAddress::New, Some(address)),
            },
        };
        let name = facts.row.name.clone();
        let mut page = NbkAddBitcoinView {
            number: self.number,
            state,
            address_note: text::address_note(state).into(),
            notice: text::address_notice(state),
            incoming: facts.incoming.clone(),
            ..Default::default()
        };
        if let Some(address) = address {
            page.intro = text::add_intro(&name);
            page.address = address.clone();
            page.address_qr = crate::qr::qr_matrix(&address.to_uppercase());
            page.copy_button = text::COPY_ADDRESS.into();
        }
        if state == NbkAddress::FreshAfterUsed {
            page.old_address_button = text::USE_OLD_ADDRESS.into();
            page.copy_button = text::COPY_NEW_ADDRESS.into();
        }
        page.name = name;
        page
    }
}

impl Notebooks {
    /// Why no notebook is open.
    fn closed(&self) -> Option<NbkStatus> {
        match (&self.about, &self.open, self.failed) {
            (None, ..) => Some(NbkStatus::NotAsked),
            (_, _, Some(why)) => Some(why),
            (_, None, _) => Some(NbkStatus::NotReadable { why: NbkNotReadable::Locked }),
            _ if !self.ready => Some(NbkStatus::NotReadable { why: NbkNotReadable::Opening }),
            _ => None,
        }
    }

    fn looks_at_list(&self) -> bool {
        [Job::List, Job::Further].iter().any(|job| self.busy.contains(job) || self.waiting.contains_key(job))
    }

    /// Whether "New notebook" works. A new one comes only behind a search for all of them: a
    /// number that another device uses would be given twice.
    fn new_one(&self, closed: Option<NbkStatus>) -> NbkNew {
        let refused = |why| NbkNew::Refused { why };
        match closed.unwrap_or(self.list) {
            NbkStatus::NotReadable { why } => match why {
                NbkNotReadable::Locked => refused(NbkWhyNoNew::Locked),
                NbkNotReadable::NewerApp => refused(NbkWhyNoNew::NewerApp),
                NbkNotReadable::DiskRefused => refused(NbkWhyNoNew::DiskRefused),
                NbkNotReadable::Opening | NbkNotReadable::FileMissing | NbkNotReadable::FileSetAside => NbkNew::NotAsked,
            },
            _ if self.looks_at_list() => refused(NbkWhyNoNew::StillSearching),
            _ if self.busy.contains(&Job::Create) => NbkNew::Making,
            NbkStatus::NotAsked | NbkStatus::NeedsOwner => NbkNew::NotAsked,
            NbkStatus::Searching { .. } => refused(NbkWhyNoNew::StillSearching),
            NbkStatus::SearchStopped { .. } => refused(NbkWhyNoNew::SearchStopped),
            NbkStatus::ServerUnreachable { .. } => refused(NbkWhyNoNew::ServerUnreachable),
            NbkStatus::NodeCannot { .. } => refused(NbkWhyNoNew::NodeCannot),
            NbkStatus::UpToDate => {
                let rows: Vec<_> = self.rows.iter().map(|(number, row)| (*number, row.facts.used)).collect();
                match (self.no_new, next_number(&rows)) {
                    (Some(why), _) | (None, Err(why)) => refused(why),
                    (None, Ok(_)) => NbkNew::Ready,
                }
            }
        }
    }

    /// The notebook of the open page, if the page is as `sees` wants it. A locked one has nothing
    /// to do on it.
    fn shows(&self, sees: impl FnOnce(&NbkView) -> bool) -> Option<u32> {
        let number = self.shown.filter(|_| self.ready)?;
        sees(&self.rows.get(&number)?.facts.page).then_some(number)
    }

    /// For the job that comes next.
    fn says(&self, say: impl FnOnce(&Open)) {
        if let Some(Unlocked(open)) = &self.open {
            say(open);
        }
    }

    fn did_not_run(&mut self, job: Job, status: NbkStatus) {
        match job {
            Job::Create => self.no_new = Some(NbkWhyNoNew::ServerUnreachable), // there is no server
            Job::List | Job::Further => self.list = status,
            Job::One { number, .. } | Job::Write(number) => self.set_status(number, status),
            // The page says it.
            Job::Review(_) | Job::OwnCard(_) | Job::ReviewCard(_) | Job::Card(_) | Job::Password(_) | Job::Behind(_) | Job::Step(_) => {}
        }
    }

    fn set_status(&mut self, number: u32, status: NbkStatus) {
        if let Some(row) = self.rows.get_mut(&number) {
            row.looking = None;
            row.facts.is_whole = false;
            set_row_status(&mut row.facts.row, status);
            set_status(&mut row.facts.page, status);
        }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }
}

#[cfg(test)]
#[path = "nbk_tests.rs"]
mod tests;
