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

use app_core::notebook_account::Notebook;

use super::nbk_facts::{set_row_status, set_status, Facts};
use super::nbk_work::{hold_disk, About, End, Job, News, Open, Server};
use super::pending::{open_client, post, scan_lane_submit, NetOpGuard};
use super::screens::core_node_key;
use super::State;
use crate::copy::notebooks as text;
use crate::view::*;
use crate::{NbkAction, Route};

/// How long a job waits before it asks a node again that searches or loads.
const ASK_AGAIN: Duration = if cfg!(test) { Duration::from_millis(50) } else { Duration::from_secs(20) };

/// A notebook that the list shows.
struct Row {
    facts: Facts,
    /// While a job looks at it.
    looking: Option<NbkStatus>,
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
    /// They come again when the owner's node has searched further. Nothing of them runs or keeps
    /// keys meanwhile. With the number of the wait: a job that was started again by hand is not
    /// started by an earlier wait too.
    waiting: BTreeMap<Job, u64>,
    waits: u64,
    /// The server that `open` works with.
    server: Option<String>,
    rows: BTreeMap<u32, Row>,
    /// What the last search for notebooks said.
    list: NbkStatus,
    /// The notebook of the open page.
    shown: Option<u32>,
    /// The views do not say all of the above yet.
    stale: bool,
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
    pub fn new(on: bool) -> Self {
        Notebooks { on, ..Default::default() }
    }

    fn close(&mut self) {
        self.open = None;
        self.ready = false;
        self.failed = None;
        self.server = None;
        self.wanted.clear();
        self.busy.clear();
        self.waiting.clear();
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
        *self = Notebooks { stale: true, ..Notebooks::new(self.on) };
    }
}

/// The lock of the pages that [`State::paint_notebooks`] does not fill: no name of a person, no
/// check word, nothing that was typed and no review is left, and the clients empty their fields.
/// Only who sent a public note stays, as in the locked notebook.
fn lock_pages(v: &mut Views) {
    v.nbk_write.lock();
    v.nbk_own_card.lock();
    v.nbk_record_card.lock();
    v.nbk_contacts.lock();
    v.nbk_add_contact.lock();
    v.nbk_contact.lock();
    v.nbk_compare.lock();
    v.nbk_note_page.lock();
    v.nbk_close.lock();
    v.nbk_review = NbkReviewView::default();
    *v.nbk_step_review = NbkStepReviewView::default();
    v.nbk_faster = NbkFasterView::default(); // says to whom the note went
    // It can list cards by name. Without it no answer counts.
    v.nbk_card_settings.question = NbkCardQuestion::default();
    v.nbk_card_settings.can_make_card = false;
}

/// Another wallet or network: nothing on these pages is about it.
fn forget_pages(v: &mut Views) {
    lock_pages(v);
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
            forget_pages(&mut self.view);
            self.keys.nbk.forget();
            self.keys.nbk.about = about.clone();
        }
        let unlocked = self.has_material() && !self.keys.material.is_away();
        if about.is_some() && !unlocked {
            lock_pages(&mut self.view); // also what came back after the lock
        }
        let server = self.base_url();
        let nbk = &mut self.keys.nbk;
        if nbk.open.is_some() && (!unlocked || nbk.server != server) {
            nbk.close();
        }
        if let Some(about) = about.filter(|_| unlocked && nbk.open.is_none() && nbk.failed.is_none()) {
            nbk.server = server;
            self.open_notebooks(about);
        }
        if std::mem::take(&mut self.keys.nbk.stale) {
            self.paint_notebooks();
        }
    }

    /// The app leaves the screen: the notebooks and their pages, at once, also if it is back before the next publish.
    pub(in crate::app) fn lock_notebooks(&mut self) {
        if self.keys.nbk.open.is_some() {
            self.keys.nbk.close();
        }
        if self.keys.nbk.about.is_some() {
            lock_pages(&mut self.view);
        }
    }

    /// Every file of the new notebooks, of all wallets on this device: also in a build that does
    /// not offer them. `false`: one is left, and the caller says so. Never refused: a process that
    /// holds the files is waited for 2 s at most, on this thread, and then they go all the same.
    /// Before that, a worker that is in the middle of a file waits for that process as long: 4 s in
    /// all, and what the disk takes. No worker asks a server or the key store meanwhile.
    pub(in crate::app) fn erase_notebooks(&mut self) -> bool {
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
        let open = Arc::new(Open::new(about, self.poster.clone(), cell, self.data_dir.clone(), self.host.clone()));
        let worker = Arc::downgrade(&open);
        self.keys.nbk.open = Some(Unlocked(open));
        self.keys.nbk.stale = true;
        let work = move || {
            if let Some(open) = worker.upgrade() {
                open.open_all();
            }
        };
        if std::thread::Builder::new().name("nbk-open".into()).spawn(work).is_err() {
            self.keys.nbk.close();
            self.keys.nbk.failed = Some(NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused });
        }
    }

    /// The actions of the new notebooks. Those of writing, cards and contacts, of "Add bitcoin"
    /// and of the list itself (a new one, its name, the archive) are not wired yet.
    pub(in crate::app) fn on_nbk(&mut self, a: NbkAction) {
        if !self.keys.nbk.on {
            return;
        }
        match a {
            NbkAction::RefreshList => {
                self.try_to_open_again();
                self.look_at_notebooks(Job::List);
            }
            // The seed is here by now ([`State::unlock_first`]).
            NbkAction::Unlock => self.try_to_open_again(),
            NbkAction::Open(number) => {
                if self.keys.nbk.rows.contains_key(&number) {
                    self.keys.nbk.shown = Some(number);
                    self.keys.nbk.stale = true;
                    self.view.ui.screen = Route::NbkNotebook;
                }
            }
            NbkAction::Refresh => {
                if let Some(number) = self.keys.nbk.shown {
                    self.look_at_notebooks(Job::One { number, whole: false });
                }
            }
            NbkAction::SearchAgain(number) => {
                if self.keys.nbk.rows.contains_key(&number) {
                    self.look_at_notebooks(Job::One { number, whole: true });
                }
            }
            NbkAction::Create(_)
            | NbkAction::RenameStart(_)
            | NbkAction::Archive(..)
            | NbkAction::AddBitcoin
            | NbkAction::UseOldAddress
            | NbkAction::GiveUp(_)
            | NbkAction::ToldOfLost(_)
            | NbkAction::ToldOfCards(_)
            | NbkAction::LetGoMissing(..)
            | NbkAction::NameCard(_)
            // Writing and sending.
            | NbkAction::WriteNote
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
            | NbkAction::AskForCard(_)
            | NbkAction::ReviewNote
            | NbkAction::Send(_)
            | NbkAction::Answer(..)
            | NbkAction::SendAgain(_)
            | NbkAction::Faster(_)
            // Cards, contacts, who sent a note, closing, the bitcoin of all.
            | NbkAction::OwnCard
            | NbkAction::SaveCardFile
            | NbkAction::RecordCard(..)
            | NbkAction::CardName(_)
            | NbkAction::ReviewCard
            | NbkAction::CardSettings
            | NbkAction::SetSenderProof(_)
            | NbkAction::AnswerCard(..)
            | NbkAction::Contacts
            | NbkAction::AddContactCard(_)
            | NbkAction::CardText(_)
            | NbkAction::CardFile
            | NbkAction::ContactName(_)
            | NbkAction::AddCard(..)
            | NbkAction::OpenContact(_)
            | NbkAction::SaveContactName(_)
            | NbkAction::RemoveContact(_)
            | NbkAction::CompareWords(_)
            | NbkAction::WordsSaid(..)
            | NbkAction::AnswerContact(..)
            | NbkAction::WriteTo(_)
            | NbkAction::OpenNote(_)
            | NbkAction::AboutSender(..)
            | NbkAction::LookAtSenderCard(_)
            | NbkAction::PickSender(..)
            | NbkAction::MarkVerified(..)
            | NbkAction::MarkFrom(..)
            | NbkAction::Unmark(_)
            | NbkAction::CloseNotebook
            | NbkAction::CloseToNotebook(_)
            | NbkAction::CloseToAddress(_)
            | NbkAction::ReviewClose
            | NbkAction::ReceivedSats
            | NbkAction::MoveReceived
            | NbkAction::SendStep(_)
            | NbkAction::AllBitcoin
            | NbkAction::OpenWithPassword(..) => {}
        }
        self.settle_notebooks();
    }

    fn try_to_open_again(&mut self) {
        if self.keys.nbk.failed.is_some() {
            self.keys.nbk.close();
            self.settle_notebooks();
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
                    open.run(&Server { net: &net, watch: &watch, own_node }, &mut end);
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
                nbk.rows = facts.into_iter().map(|facts| (facts.row.number, Row { facts, looking: None })).collect();
                for job in std::mem::take(&mut nbk.wanted) {
                    self.look_at_notebooks(job);
                }
            }
            News::Looking(number, status) => {
                if let Some(row) = nbk.rows.get_mut(&number) {
                    row.looking = Some(status);
                }
            }
            News::Seen(facts) => {
                nbk.rows.insert(facts.row.number, Row { facts: *facts, looking: None });
            }
            News::Failed(number, status) => nbk.set_status(number, status),
            News::Ended(job, list) => {
                nbk.busy.remove(&job);
                nbk.list = list.unwrap_or(nbk.list);
                if nbk.busy.is_empty() && nbk.waiting.is_empty() {
                    nbk.rows.values_mut().for_each(|row| row.looking = None);
                }
            }
            News::Waits(job) => {
                nbk.busy.remove(&job);
                nbk.waits += 1;
                let (wait, poster) = (nbk.waits, self.poster.clone());
                nbk.waiting.insert(job, wait);
                let sleep = move || {
                    std::thread::sleep(ASK_AGAIN);
                    post(&poster, move |st| st.notebooks_said(id, News::AskAgain(job, wait)));
                };
                if std::thread::Builder::new().name("nbk-wait".into()).spawn(sleep).is_err() {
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
        let own_node = self.base_url().is_some_and(|url| core_node_key(&url).is_some());
        let nbk = &self.keys.nbk;
        let closed = match (&nbk.about, &nbk.open, nbk.failed) {
            (None, ..) => Some(NbkStatus::NotAsked),
            (_, _, Some(why)) => Some(why),
            (_, None, _) => Some(NbkStatus::NotReadable { why: NbkNotReadable::Locked }),
            _ if !nbk.ready => Some(NbkStatus::NotReadable { why: NbkNotReadable::Opening }),
            _ => None,
        };
        let status = match closed {
            Some(why) => why,
            None if nbk.busy.contains(&Job::List) || nbk.waiting.contains_key(&Job::List) => NbkStatus::Searching { first: nbk.rows.is_empty(), own_node },
            None => nbk.list,
        };
        let mut list = NbkListView { offered: true, status, notice: text::list_notice(status), ..Default::default() };
        for row in nbk.rows.values() {
            let mut shown = row.facts.row.clone();
            if let Some(status) = closed.or(row.looking) {
                set_row_status(&mut shown, status);
            }
            if row.facts.archived { &mut list.archived } else { &mut list.rows }.push(shown);
        }
        if list.rows.is_empty() && status == NbkStatus::UpToDate {
            list.empty_text = text::NO_NOTEBOOKS_YET.into();
        }
        let page = nbk.shown.and_then(|number| nbk.rows.get(&number)).map(|row| {
            let mut page = row.facts.page.clone();
            if let Some(status) = closed.or(row.looking) {
                set_status(&mut page, status);
            }
            page
        });
        (self.view.nbk_list, self.view.nbk) = (list, page.unwrap_or_default());
    }
}

impl Notebooks {
    fn did_not_run(&mut self, job: Job, status: NbkStatus) {
        match job {
            Job::List => self.list = status,
            Job::One { number, .. } => self.set_status(number, status),
        }
    }

    fn set_status(&mut self, number: u32, status: NbkStatus) {
        if let Some(row) = self.rows.get_mut(&number) {
            row.looking = None;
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
