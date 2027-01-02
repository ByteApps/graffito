//! What the owner does with a new notebook: make one, name it, put it away, take an address, give
//! something up, say that a loss was seen. All of it is written before it is shown.
//!
//! Only [`Open::create`] asks a server. The others are an [`Act`], each on a thread of its own and
//! not on the lane of the scans, so that an address does not wait for the search of a node.

use app_core::notebook_account::{next_notebook_to_restore, RECEIVE};
use app_core::notebook_keys::NotebookKeys;
use app_core::notebook_store::{Book, Marks, StoreError};
use app_core::notes_core::note_format::card::CardHash;
use app_core::notes_core::note_format::parse::Txid;

use super::super::nbk_facts::{is_in_a_block, FromBook};
use super::super::pending::{post, Poster};
use super::{Held, HeldBook, News, Open, Server, Trouble, Vault, NEW_ONES, TRIES};
use crate::view::{NbkGiveUp, NbkNoAddress, NbkWhyNoNew};

/// The same act of the same notebook runs once at a time.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::app) enum What {
    Address,
    Rename,
    Archive,
    GiveUp,
    ToldOfLost,
    ToldOfCards,
    LetGoMissing,
    Proof,
    Read,
    Mark,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(in crate::app) struct Act {
    pub number: u32,
    pub what: What,
}

/// An act with what it is about: exactly what the owner saw or typed.
pub(in crate::app) enum Given {
    Address,
    Rename(String),
    Archive(bool),
    GiveUp(Txid),
    ToldOfLost(Vec<Txid>),
    ToldOfCards(Vec<CardHash>),
    LetGoMissing(Vec<Txid>, Vec<CardHash>),
    /// The sender proof on or off.
    Proof(bool),
    /// The owner has seen this note.
    Read(Txid),
    /// Who sent this note, as the owner says: whether the note named the contact, and the card of that
    /// contact. `None`: nothing any more.
    Mark(Txid, Option<(bool, CardHash)>),
}

impl Given {
    pub fn what(&self) -> What {
        match self {
            Given::Address => What::Address,
            Given::Rename(_) => What::Rename,
            Given::Archive(_) => What::Archive,
            Given::GiveUp(_) => What::GiveUp,
            Given::ToldOfLost(_) => What::ToldOfLost,
            Given::ToldOfCards(_) => What::ToldOfCards,
            Given::LetGoMissing(..) => What::LetGoMissing,
            Given::Proof(_) => What::Proof,
            Given::Read(_) => What::Read,
            Given::Mark(..) => What::Mark,
        }
    }
}

/// The address to pay to, saved as shown.
#[derive(Clone, PartialEq, Eq)]
pub(in crate::app) struct Shown {
    pub address: String,
    /// A payment to it was seen and is gone.
    pub again: bool,
    /// The one before it, if that was paid.
    pub before: Option<String>,
}

pub(in crate::app) enum Did {
    Address(u32, Result<Shown, NbkNoAddress>),
    /// Name, and whether it is put away.
    Listed(u32, String, bool),
    /// The book changed. What follows from that only a refresh says; `whole`: of everything.
    Book { number: u32, now: Box<FromBook>, whole: bool },
    /// What the book has of this note now.
    Marks(u32, Txid, Marks),
}

/// Says that an act ended, however it did.
pub(in crate::app) struct ActEnd {
    pub poster: Poster,
    pub id: u64,
    pub act: Act,
}

impl Drop for ActEnd {
    fn drop(&mut self) {
        let (id, act) = (self.id, self.act);
        post(&self.poster, move |st| st.notebooks_said(id, News::Acted(act)));
    }
}

/// The number of the next new notebook. `rows`: each number of the list, and whether something of
/// it is in a block (`None`: not known). A restore looks at one after the other and stops behind
/// two that are not used, so a notebook behind those would not be found again.
pub(in crate::app) fn next_number(rows: &[(u32, Option<bool>)]) -> Result<u32, NbkWhyNoNew> {
    let (mut used, mut known) = (Vec::new(), Vec::new());
    while let Some(number) = next_notebook_to_restore(&used) {
        let Some((_, in_a_block)) = rows.iter().find(|(n, _)| *n == number) else { return Ok(number) };
        used.push(*in_a_block == Some(true));
        known.push(in_a_block.is_some());
    }
    if known.iter().rev().take(2).all(|known| *known) { Err(NbkWhyNoNew::TwoUnused) } else { Err(NbkWhyNoNew::StillSearching) }
}

pub(in crate::app) fn no_new(why: &Trouble) -> NbkWhyNoNew {
    match why {
        Trouble::Over => NbkWhyNoNew::Locked, // nobody hears it
        Trouble::Unreachable => NbkWhyNoNew::ServerUnreachable,
        Trouble::Stopped | Trouble::NoAnswer => NbkWhyNoNew::SearchStopped,
        Trouble::NodeBusy(_) => NbkWhyNoNew::StillSearching,
        Trouble::NodeCannot(_) => NbkWhyNoNew::NodeCannot,
        Trouble::Newer => NbkWhyNoNew::NewerApp,
        Trouble::Store(_) => NbkWhyNoNew::DiskRefused,
    }
}

impl Open {
    /// Makes a notebook with the name of [`Open::says_name`].
    pub(super) fn create(&self, server: &Server<'_>) -> Result<(), NbkWhyNoNew> {
        let Some(name) = self.says().new.take() else { return Ok(()) };
        for _ in 0..TRIES {
            match self.try_to_create(server, &name) {
                // Somebody else wrote the list: its next number can be another one.
                Err(Trouble::Store(StoreError::Changed)) => self.read_list_again().map_err(|why| no_new(&why))?,
                Err(why) => return Err(no_new(&why)),
                Ok(done) => return done,
            }
        }
        Err(NbkWhyNoNew::DiskRefused)
    }

    fn try_to_create(&self, server: &Server<'_>, name: &str) -> Result<Result<(), NbkWhyNoNew>, Trouble> {
        let (files, rows) = {
            let vault = self.vault()?;
            let used = |number| vault.held.get(&number).and_then(|held| held.scan.as_ref()).map(is_in_a_block);
            let rows: Vec<_> = vault.index.notebooks.iter().map(|row| (row.number, used(row.number))).collect();
            (vault.files.clone().ok_or(Trouble::Newer)?, rows)
        };
        let number = match next_number(&rows) {
            Ok(number) => number,
            Err(why) => return Ok(Err(why)),
        };
        let name = match name.trim() {
            "" => app_core::notebooks::default_name(number),
            name => name.into(),
        };
        // Another device can have made it.
        let asked = self.sendings.count();
        let (scan, certain) = self.look_for(server, number)?;
        let Some(never_used) = scan.never_used() else {
            if self.vault()?.index.found >= NEW_ONES {
                self.say(News::More);
            } else {
                self.put_in(server, number, scan, certain, None, asked)?;
            }
            return Err(Trouble::Stopped);
        };
        // With a file it is one that was made here before, and `put_in` goes on with that.
        if !files.has_left(number)? {
            let keys = NotebookKeys::from_key(&self.material()?, self.about.network, number).map_err(|_| Trouble::Over)?;
            let mut vault = self.vault()?;
            let Vault { index, slot: Some(slot), .. } = &mut *vault else { return Err(Trouble::Newer) };
            // On the owner's node this can also be a search that ended early: the book says so.
            let never_used = if certain { never_used } else { never_used.end_not_seen() };
            files.new_notebook(&keys, slot, index, never_used, &name)?;
        }
        println!("cb: nbk made");
        // It is there. What its first look says is said of the notebook.
        match self.put_in(server, number, scan, certain, Some(&name), asked) {
            Err(why) if !why.is_of_server() => Err(why),
            _ => Ok(Ok(())),
        }
    }

    fn read_list_again(&self) -> Result<(), Trouble> {
        let mut vault = self.vault()?;
        let files = vault.files.clone().ok_or(Trouble::Newer)?;
        vault.read_list(&files)
    }

    // --- without a server ---

    pub fn act(&self, number: u32, given: Given) {
        let done = match given {
            Given::Address => {
                self.address(number);
                return;
            }
            Given::Rename(name) => self.change_row(number, |row_name, _| *row_name = name.clone()),
            Given::Archive(away) => self.change_row(number, |_, archived| *archived = away),
            Given::GiveUp(id) => self.change_book(number, false, |held| {
                // It can be settled by now, or the server had it: the page says which.
                let offered = matches!(&held.book, HeldBook::Good(book) if held.not_there.give_up(book, id) == NbkGiveUp::Offered);
                let (keys, book) = good_book(held)?;
                if offered { Ok(book.give_up(keys, id)?) } else { Ok(()) }
            }),
            Given::ToldOfLost(ids) => self.change_book(number, false, |held| {
                let (keys, book) = good_book(held)?;
                Ok(book.told(keys, &ids)?)
            }),
            Given::ToldOfCards(cards) => self.change_book(number, false, |held| {
                let (keys, book) = good_book(held)?;
                Ok(book.told_of_cards(keys, &cards)?)
            }),
            Given::Proof(on) => self.change_book(number, false, |held| {
                let (keys, book) = good_book(held)?;
                Ok(book.set_proof(keys, on)?)
            }),
            Given::Read(id) => self.mark(number, id, |marks| marks.read = true),
            Given::Mark(id, says) => {
                let set = |marks: &mut Marks| (marks.verified_by_you, marks.sender) = (says.is_some_and(|(named, _)| named), says.map(|(_, card)| card));
                self.mark(number, id, set).inspect_err(|why| {
                    if !matches!(why, Trouble::Over) {
                        self.say(News::NotMarked);
                    }
                })
            }
            Given::LetGoMissing(steps, cards) => self.change_book(number, true, |held| {
                // Exactly these, or nothing: then the search that follows says what is missing.
                let Some(agreed) = held.not_there.settled.take().and_then(|missing| missing.agreed(&steps, &cards)) else { return Ok(()) };
                let (keys, book) = good_book(held)?;
                Ok(book.drop_missing(keys, agreed)?)
            }),
        };
        match done {
            Ok(()) => {}
            Err(why) => {
                println!("cb: nbk act refused");
                if let Some(status) = why.status(false) {
                    self.say(News::Failed(number, status));
                }
            }
        }
    }

    fn change_row(&self, number: u32, mut change: impl FnMut(&mut String, &mut bool)) -> Result<(), Trouble> {
        let files = self.vault()?.files.clone().ok_or(Trouble::Newer)?;
        let mut now = None;
        self.change_list(&files, |index| {
            now = index.notebooks.iter_mut().find(|row| row.number == number).map(|row| {
                change(&mut row.name, &mut row.archived);
                (row.name.clone(), row.archived)
            });
        })?;
        let (name, archived) = now.ok_or(StoreError::Changed)?;
        self.say(News::Did(Did::Listed(number, name, archived)));
        Ok(())
    }

    fn change_book(
        &self,
        number: u32,
        whole: bool,
        mut change: impl FnMut(&mut Held) -> Result<(), Trouble>,
    ) -> Result<(), Trouble> {
        self.with_held(number, |held| {
            change(held)?;
            let Held { keys, book: HeldBook::Good(book), scan, not_there, .. } = held else { return Err(Trouble::NoAnswer) };
            let now = Box::new(FromBook::new(book, scan.as_ref(), keys.notebook(), not_there));
            self.say(News::Did(Did::Book { number, now, whole }));
            Ok(())
        })
    }

    fn address(&self, number: u32) {
        let shown = self.with_held(number, |held| {
            let (keys, book) = good_book(held)?;
            let top = book.top_up(keys)?;
            let text = |index| keys.notebook().address(RECEIVE, index).map(|at| at.address).map_err(StoreError::Addresses);
            let before = top.before.map(text).transpose()?;
            let shown = Shown { address: text(top.index)?, again: book.addresses().is_used(RECEIVE, top.index), before };
            self.say(News::Did(Did::Address(number, Ok(shown))));
            Ok(())
        });
        let Err(why) = shown else { return };
        let why = match why {
            Trouble::Over => return,
            Trouble::Store(StoreError::Addresses(_)) => NbkNoAddress::TooManyUnpaid,
            Trouble::Newer => NbkNoAddress::NewerApp,
            // Its book waits for a search.
            Trouble::NoAnswer => NbkNoAddress::StillSearching,
            Trouble::Unreachable | Trouble::Stopped | Trouble::NodeBusy(_) | Trouble::NodeCannot(_) | Trouble::Store(_) => {
                NbkNoAddress::DiskRefused
            }
        };
        self.say(News::Did(Did::Address(number, Err(why))));
    }

    /// `work` with the notebook, as soon as no job has it out: that is for as long as a server takes
    /// to answer. It says itself what it did: later, a job could have said something newer. If somebody else has written its file, once more with what that says now.
    pub(super) fn with_held<R>(&self, number: u32, mut work: impl FnMut(&mut Held) -> Result<R, Trouble>) -> Result<R, Trouble> {
        self.with_held_beside(number, |held, _| work(held))
    }

    /// The same, with the contacts as they are at that moment.
    pub(super) fn with_held_beside<R>(&self, number: u32, mut work: impl FnMut(&mut Held, &super::people::Held) -> Result<R, Trouble>) -> Result<R, Trouble> {
        let mut vault = self.vault()?;
        while vault.out.contains(&number) {
            vault = self.wait_for_a_job(vault)?;
        }
        let mut read_again = false;
        loop {
            self.held(&mut vault, number)?;
            let Vault { held, people, .. } = &mut *vault;
            let held = held.get_mut(&number).ok_or(Trouble::Over)?;
            match work(held, people) {
                Err(Trouble::Store(StoreError::Changed)) if !read_again => {
                    held.book = HeldBook::No(StoreError::Changed.into());
                    read_again = true;
                }
                done => return done,
            }
        }
    }
}

pub(super) fn good_book(held: &mut Held) -> Result<(&NotebookKeys, &mut Book), Trouble> {
    match &mut held.book {
        HeldBook::Good(book) => Ok((&held.keys, book)),
        HeldBook::Restore(_) => Err(Trouble::NoAnswer),
        HeldBook::No(Trouble::Newer) => Err(Trouble::Newer),
        HeldBook::No(Trouble::Store(why)) => Err(Trouble::Store(why.clone())),
        HeldBook::No(_) => Err(Trouble::Over),
    }
}
