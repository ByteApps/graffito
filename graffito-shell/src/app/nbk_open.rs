//! One note on the workers' side: a try with a password, the card behind it, and what the owner says
//! of it.
//!
//! A typed password is in [`Said`] until the job takes it, and is dropped right after the try, right
//! or wrong, or when its page is left. The text of an open note is in the session of the notebook and
//! in the facts to show, both of which go at the lock.
//!
//! The try is a job of the lane although it asks no server: only there may a notebook be out of the
//! vault ([`Open::outside`]), so a lock wipes the others at once, and one Argon2 runs at a time. The one
//! that is out goes when that Argon2 is done, and nothing is said of it then.

use app_core::notebook_cards::{self as engine, Behind, WhyNot};
use app_core::notebook_state::PasswordError;
use app_core::notebook_store::Marks;
use app_core::notes_core::note_format::contact::PlacedCard;
use zeroize::Zeroizing;

use super::super::nbk_facts::closed;
use super::acts::good_book;
use super::*;
use crate::secret::Secret;
use crate::view::{NbkCardBehind, NbkClosed, NbkNotAccepted, NbkNotePassword, NbkUnfinished};

/// For the [`Job::Password`] that comes next. No `Debug`.
pub(in crate::app) struct Typed {
    /// The notebook of the note.
    pub number: u32,
    pub turn: u64,
    pub note: Txid,
    pub password: Secret,
}

/// What came of it. No `Debug`.
pub(in crate::app) enum Tried {
    Open(Zeroizing<String>),
    /// Something else than the password is missing.
    Closed(NbkClosed),
    No(NbkNotePassword),
}

fn tried(what: Result<(), PasswordError>, text: impl FnOnce() -> Option<String>) -> Tried {
    match what {
        Ok(()) => text().map_or(Tried::No(NbkNotePassword::LookAgain), |text| Tried::Open(Zeroizing::new(text))),
        Err(PasswordError::Wrong) => Tried::No(NbkNotePassword::Wrong),
        Err(PasswordError::OutOfMemory) => Tried::No(NbkNotePassword::NotEnoughMemory),
        Err(PasswordError::NoSuchNote) => Tried::No(NbkNotePassword::LookAgain),
        Err(PasswordError::Closed(why)) => match closed(why) {
            NbkClosed::PasswordNeeded => Tried::No(NbkNotePassword::Asked),
            why => Tried::Closed(why),
        },
    }
}

fn behind(what: &Behind) -> NbkCardBehind {
    match what {
        Behind::Proven(_) => NbkCardBehind::SameNotebook,
        Behind::Hint(_) => NbkCardBehind::Hint,
        Behind::NotCheckable(WhyNot::OnlyTheHash) => NbkCardBehind::OnlyTheHash,
        Behind::NotCheckable(WhyNot::NoCard) => NbkCardBehind::NoCard,
        Behind::NotCheckable(WhyNot::NotChecked) => NbkCardBehind::NotChecked,
    }
}

/// Why the owner's node could not find a transaction that is not of an own notebook, if that is what
/// kept it from an answer. A call that failed says nothing of the index.
pub(super) fn why_not_found(net: &ChainClient<Asked<'_>>, server: &Server<'_>) -> Option<NoIndex> {
    net.transport.cannot_say.get().then(|| (server.no_index)()).flatten()
}

impl Open {
    pub fn says_password(&self, typed: Typed) {
        self.says().typed = Some(typed);
    }

    /// For the [`Job::Behind`] that comes next.
    pub fn says_behind(&self, number: u32, turn: u64, note: Txid) {
        self.says().behind = Some((number, turn, note));
    }

    /// The page was left: what no job has taken yet is gone.
    pub fn drop_note(&self) {
        let mut said = self.says();
        (said.typed, said.behind) = (None, None);
    }

    // Each takes it out and lets go of `said` before the work.
    fn next_typed(&self, number: u32) -> Option<Typed> {
        self.says().typed.take_if(|typed| typed.number == number)
    }

    fn next_behind(&self, number: u32) -> Option<(u64, Txid)> {
        self.says().behind.take_if(|(of, ..)| *of == number).map(|(_, turn, note)| (turn, note))
    }

    /// No server is asked. The next refresh says who the note is from.
    pub fn try_passwords(&self, number: u32) -> Result<(), Trouble> {
        while let Some(Typed { turn, note, password, .. }) = self.next_typed(number) {
            let done = self.outside(number, |held| {
                let super::Held { keys, session, scan: Some(scan), .. } = held else { return Err(Trouble::NoAnswer) };
                while_opening(self.id, false);
                self.go_on()?;
                let done = session.open_with_password(scan, keys, &note, password.as_str());
                drop(password);
                while_opening(self.id, true);
                self.go_on()?; // that took seconds
                Ok(tried(done, || session.text(&note).map(str::to_owned)))
            });
            let tried = match done {
                Err(Trouble::Over) => return Err(Trouble::Over),
                Err(_) => Tried::No(NbkNotePassword::LookAgain),
                Ok(tried) => tried,
            };
            println!("cb: nbk note open={}", matches!(tried, Tried::Open(_)));
            self.say(News::Tried { number, turn, note, tried });
        }
        Ok(())
    }

    // --- the card behind it ---

    pub(super) fn look_behind(&self, server: &Server<'_>, number: u32) -> Result<(), Trouble> {
        while let Some((turn, note)) = self.next_behind(number) {
            let net = self.net(server);
            let found = match self.card_behind(&net, number, &note) {
                Err(Trouble::Over) => return Err(Trouble::Over),
                Err(_) => NbkCardBehind::NotChecked,
                Ok(found) => behind(&found),
            };
            println!("cb: nbk behind {found:?}");
            let no_index = if found == NbkCardBehind::NotChecked { why_not_found(&net, server) } else { None };
            self.say(News::Behind(turn, found, no_index));
        }
        Ok(())
    }

    /// There is no server to ask.
    pub(super) fn no_look_behind(&self, number: u32) {
        if let Some((turn, _)) = self.next_behind(number) {
            self.say(News::Behind(turn, NbkCardBehind::NotChecked, None));
        }
    }

    fn card_behind<T: Transport>(&self, net: &ChainClient<T>, number: u32, note: &Txid) -> Result<Behind, Trouble> {
        let tx = {
            let mut vault = self.vault()?;
            let scan = self.held(&mut vault, number)?.scan.as_ref();
            scan.and_then(|scan| scan.transactions.get(note)).ok_or(Trouble::NoAnswer)?.tx.clone()
        };
        let found = engine::card_behind(net, &tx, self.about.network);
        self.go_on().map(|()| found)
    }

    /// The card itself, looked for once more, for the page of a card that came in. It is judged there
    /// like every other one.
    pub(super) fn card_of_note<T: Transport>(&self, net: &ChainClient<T>, number: u32, note: &Txid) -> Result<Result<PlacedCard, NbkNotAccepted>, Trouble> {
        Ok(match self.card_behind(net, number, note)? {
            Behind::Proven(card) | Behind::Hint(card) => Ok(card),
            Behind::NotCheckable(WhyNot::OnlyTheHash | WhyNot::NoCard) => Err(NbkNotAccepted::NotRecorded),
            Behind::NotCheckable(WhyNot::NotChecked) => Err(NbkNotAccepted::Unfinished { why: NbkUnfinished::ChainNotChecked }),
        })
    }

    // --- what the owner says of it ---

    /// One write, of what the book has now with `change`. Shown only after it.
    pub(super) fn mark(&self, number: u32, note: Txid, change: impl Fn(&mut Marks)) -> Result<(), Trouble> {
        self.with_held(number, |held| {
            let (keys, book) = good_book(held)?;
            let mut marks = book.marks(&note);
            change(&mut marks);
            if marks != book.marks(&note) {
                book.set_marks(keys, note, marks.clone())?;
            }
            self.say(News::Did(Did::Marks(number, note, marks)));
            Ok(())
        })
    }
}

/// A test stops the worker here: [`WhileOpening`].
#[cfg(not(test))]
fn while_opening(_: u64, _: bool) {}

/// Holds the tries with a password in these notebooks, before (`false`) or after the password was
/// tried, with the notebook in hand, until this is dropped.
#[cfg(test)]
pub(in crate::app) struct WhileOpening {
    at: (u64, bool),
    there: Arc<AtomicBool>,
}

#[cfg(test)]
static WHILE_OPENING: Mutex<Vec<((u64, bool), Arc<AtomicBool>)>> = Mutex::new(Vec::new());

#[cfg(test)]
impl WhileOpening {
    pub fn stops(open: &Open, tried: bool) -> Self {
        let (at, there) = ((open.id, tried), Arc::new(AtomicBool::new(false)));
        WHILE_OPENING.lock().unwrap_or_else(PoisonError::into_inner).push((at, there.clone()));
        WhileOpening { at, there }
    }

    pub fn is_there(&self) -> bool {
        self.there.load(Ordering::SeqCst)
    }
}

#[cfg(test)]
impl Drop for WhileOpening {
    fn drop(&mut self) {
        WHILE_OPENING.lock().unwrap_or_else(PoisonError::into_inner).retain(|(at, _)| *at != self.at);
    }
}

#[cfg(test)]
fn while_opening(id: u64, tried: bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let stop = || {
        let all = WHILE_OPENING.lock().unwrap_or_else(PoisonError::into_inner);
        all.iter().find(|(at, _)| *at == (id, tried)).map(|(_, there)| there.clone())
    };
    while let Some(there) = stop().filter(|_| std::time::Instant::now() < end) {
        there.store(true, Ordering::SeqCst);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Every answer of the engine says its reason, and only a text opens the note.
#[test]
fn every_failed_try_says_why() {
    use app_core::notebook_state::Closed;
    let no = |what| match tried(Err(what), || Some("a text".into())) {
        Tried::No(why) => (Some(why), None),
        Tried::Closed(why) => (None, Some(why)),
        Tried::Open(_) => panic!("open"),
    };
    assert_eq!(no(PasswordError::Wrong), (Some(NbkNotePassword::Wrong), None));
    assert_eq!(no(PasswordError::OutOfMemory), (Some(NbkNotePassword::NotEnoughMemory), None));
    assert_eq!(no(PasswordError::NoSuchNote), (Some(NbkNotePassword::LookAgain), None));
    assert_eq!(no(PasswordError::Closed(Closed::PasswordNeeded)), (Some(NbkNotePassword::Asked), None));
    for (engine, shown) in [
        (Closed::Locked, NbkClosed::Locked),
        (Closed::NoPairKeyYet, NbkClosed::NoPairKeyYet),
        (Closed::Damaged, NbkClosed::Damaged),
        (Closed::NotForUs, NbkClosed::NotForUs),
        (Closed::NotYet, NbkClosed::NotYet),
    ] {
        assert_eq!(no(PasswordError::Closed(engine)), (None, Some(shown)));
    }
    assert!(matches!(tried(Ok(()), || None), Tried::No(NbkNotePassword::LookAgain)), "open without a text is not open");
}
