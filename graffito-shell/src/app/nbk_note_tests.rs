//! The page of one note, driven by the actions of the client: notes that Ana and a stranger wrote on
//! devices of their own.

use app_core::notebook_confirm::Paid;
use app_core::notebook_send::{write, NewNote, To};
use app_core::notes_core::note_format::card::CardHash;
use app_core::notes_core::pq::PwCost;

use super::super::super::super::nbk_facts::Facts;
use super::super::super::super::nbk_work::{BeforeJudgement, Tried, WhileOpening};
use super::*;

const TEXT: &str = "the lake is frozen over now";
const PASSWORD: &str = "blue kettle under snow";

/// `phrase` writes to the first address of notebook 0, for all to read.
fn public_note(server: &Server, phrase: &str, text: &str, height: Option<u64>) -> String {
    public_note_to(server, phrase, 0, text, height)
}

fn public_note_to(server: &Server, phrase: &str, number: u32, text: &str, height: Option<u64>) -> String {
    let note = made_with(phrase, 0, server, |writer, _, book| {
        let to = [Paid { script: notebook(number).address(0, 1).unwrap().spk, sats: 1_000 }];
        let Ok(prepared) = write(writer, book, &NewNote::Public { text, to: &to }, two_sats()) else { panic!() };
        prepared.send(book, writer.keys).unwrap().into_bytes()
    });
    server.has(note.clone(), height);
    note.compute_txid().to_string()
}

/// `phrase` writes to the holder of `card`.
fn private_note(server: &Server, phrase: &str, card: &PlacedCard, password: Option<&str>, height: u64) -> String {
    private_note_with(server, phrase, card, password, height, true)
}

/// `proof`: the card of the writer promises the sender proof.
fn private_note_with(server: &Server, phrase: &str, card: &PlacedCard, password: Option<&str>, height: u64, proof: bool) -> String {
    let note = made_with(phrase, 0, server, |writer, _, book| {
        book.set_proof(writer.keys, proof).unwrap();
        let to = [To { card: Some(&card.card), sats: 1_000 }];
        let password = password.map(|password| (password, PwCost::Standard));
        let note = NewNote::Private { text: TEXT, to: &to, password, introduce: true };
        let prepared = match write(writer, book, &note, two_sats()) { Ok(made) => made, Err(why) => panic!("{why:?}") };
        prepared.send(book, writer.keys).unwrap().into_bytes()
    });
    server.has(note.clone(), Some(height));
    note.compute_txid().to_string()
}

/// Ana is a contact, not compared, and has the own card. She wrote a note to it.
fn ana_wrote(password: Option<&str>) -> (Case, String) {
    let mut c = knows_ana();
    c.app.tap(NbkAction::Contacts);
    c.goes_back();
    c.app.tap(NbkAction::Open(0));
    let mine = placed(&c.has_card(NbkCardForm::Whole));
    let id = private_note(&c.server, THEIRS, &mine, password, 105);
    c.does(NbkAction::Refresh);
    assert_eq!(c.screen(), Route::NbkNotebook);
    (c, id)
}

/// Two notes that say they are from Ana, whose card promises no proof, and the server hides what
/// connects them with it.
fn ana_says() -> (Case, String, String) {
    let mut c = found();
    sats_for(&c.server, THEIRS, 0);
    let hers = made_with(THEIRS, 0, &c.server, |writer, own, book| {
        book.set_proof(writer.keys, false).unwrap();
        let new = NewCard { which: Which::Next, name: "Ana", record: RecordAs::Whole, proof: SenderProof::Off, despite_gone: &[] };
        let Ok(prepared) = record_card(writer, own, book, &new, two_sats()) else { panic!() };
        prepared.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(hers.clone(), Some(101));
    c.gives(&link_to(&hers));
    c.adds(NbkAddAs::WithoutComparing);
    c.shows();
    let mine = placed(&c.has_card(NbkCardForm::Whole));
    let hidden = made_with(THEIRS, 0, &c.server, |writer, _, book| {
        let Ok(prepared) = write(writer, book, &NewNote::Myself { text: "for me", password: None }, two_sats()) else { panic!() };
        prepared.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(hidden.clone(), Some(106));
    let [first, second] = [107, 108].map(|height| private_note_with(&c.server, THEIRS, &mine, None, height, false));
    c.server.lacks(&hidden);
    c.does(NbkAction::Refresh);
    (c, first, second)
}

impl Case {
    fn n(&self) -> &NbkNoteView {
        &self.app.st.view.nbk_note_page
    }

    fn row(&self, id: &str) -> NbkNote {
        self.page().notes.iter().find(|note| note.id == id).unwrap().clone()
    }

    /// The page of notebook 0, from wherever.
    fn shows(&mut self) {
        while self.screen() != Route::NbkList && self.screen() != Route::NbkNotebook {
            self.goes_back();
        }
        self.app.tap(NbkAction::Open(0));
    }

    fn reads(&mut self, id: &str) {
        self.shows();
        self.notes(NbkAction::OpenNote(id.into()));
        assert_eq!((self.screen(), self.n().note.id.as_str()), (Route::NbkNotePage, id));
    }

    /// The action and what follows from it. Every page on the way keeps to the rules.
    fn notes(&mut self, a: NbkAction) {
        self.app.tap(a);
        self.holds_to_its_word();
        self.until("all is done", Case::still);
        self.holds_to_its_word();
    }

    fn holds_to_its_word(&self) {
        let n = self.n();
        assert_eq!(self.screen() == Route::NbkNotePage, !n.note.id.is_empty());
        if n.note.id.is_empty() {
            return assert!(*n == NbkNoteView::default());
        }
        assert!(n.password.is_empty(), "the worker has it, and no view");
        let other_card = matches!(n.note.from, NbkFrom::Contact { proof: NbkProof::ChainNamesAnotherCard, .. });
        let compared = n.note.proven && n.compared == NbkCompared::Compared;
        assert_eq!(n.sender_title == "Sender confirmed", compared && !other_card);
        assert_eq!(n.sender_title == "Names another contact card", compared && other_card);
        assert_eq!((n.mark, n.mark == NbkMark::Nothing), (NbkMark::of(&n.note), n.mark_button.is_empty()));
        let open = matches!(n.note.kind, NbkKind::Private { .. }) && n.note.closed.is_none();
        assert_eq!(n.shows_private_text, open || n.fields == NbkFields::Typing);
        assert_eq!(n.picking, !n.pick.is_empty());
        assert_eq!(!n.about.write_button.is_empty(), n.about.open && n.note.proven);
        assert!(n.about.open || n.about.behind_text.is_empty());
        assert!(!n.note.text.is_empty(), "never an empty text");
    }

    fn tries(&mut self, id: &str, password: &str) {
        self.notes(NbkAction::OpenWithPassword(id.into(), password.into()));
    }

    /// Neither text nor password is in any page or in the state of the page of the note.
    fn has_forgotten(&self, what: &str) {
        for view in self.page().notes.iter().map(|note| &note.text).chain([&self.n().note.text]) {
            assert!(!view.contains(TEXT), "{what}");
        }
        assert!(self.n().password.is_empty() && self.app.st.keys.nbk.note.as_ref().is_none_or(|page| page.is_idle()), "{what}");
        assert!(!self.n().about.open && !self.n().picking, "{what}");
    }

    fn sender(&self) -> (&str, &str) {
        (&self.n().sender_title, &self.n().sender_text)
    }

    /// The book of notebook 0 as it is on the disk.
    fn book_file(&self) -> Vec<u8> {
        self.files().into_iter().find(|(name, _)| name.starts_with("nbk-book")).unwrap().1
    }
}

// --- the text ---

#[test]
fn a_note_is_open_only_on_its_page_and_is_read_then() {
    let (mut c, id) = ana_wrote(None);
    let unread = |c: &Case| c.list().rows[0].unread;
    assert!(c.row(&id).unread && unread(&c) == Some(1));
    // Only a note of the page, and only from there.
    c.app.tap(NbkAction::OpenNote("00".repeat(32)));
    assert_eq!(c.screen(), Route::NbkNotebook);
    c.goes_back();
    c.app.tap(NbkAction::OpenNote(id.clone()));
    assert_eq!(c.screen(), Route::NbkList);
    c.reads(&id);
    assert!(c.n().note.text == TEXT && c.n().shows_private_text && c.n().password_state == NbkNotePassword::NotNeeded);
    assert!(c.n().note.proven && c.sender().0 == "Words not compared", "{:?}", c.sender());
    assert!(!c.row(&id).unread && unread(&c) == Some(0));
    c.goes_back();
    assert_eq!((c.screen(), c.n().note.text.as_str()), (Route::NbkNotebook, ""));
    // Locked: the page stays, and says why there is no text.
    c.reads(&id);
    c.leaves();
    c.has_forgotten("lock");
    assert!(c.n().note.closed == Some(NbkClosed::Locked) && c.n().note.text == "Unlock to read this note." && !c.n().shows_private_text);
    c.comes_back();
    c.unlocks();
    c.until("all is done", Case::still);
    assert_eq!((c.screen(), c.n().note.text.as_str()), (Route::NbkNotePage, TEXT));
    assert!(!c.row(&id).unread, "it was saved");
    c.reads(&id);
    c.erases();
    c.has_forgotten("erase");
    assert!(c.n().note.id.is_empty() && c.files().is_empty() && c.app.st.keys.nbk.note.is_none());
}

/// It opens in a locked notebook, without a prompt, and asks no server.
#[test]
fn a_note_of_a_locked_notebook_says_that_it_is_locked() {
    let (mut c, id) = ana_wrote(None);
    c.leaves();
    c.comes_back();
    let asked = c.server.asked();
    c.app.tap(NbkAction::OpenNote(id.clone()));
    assert_eq!((c.app.asked(), c.screen(), c.n().note.closed), (0, Route::NbkNotePage, Some(NbkClosed::Locked)));
    for a in [NbkAction::AboutSender(id.clone(), true), NbkAction::PickSender(id.clone(), true), NbkAction::LookAtSenderCard(id)] {
        c.app.tap(a);
        assert!(!c.n().about.open && !c.n().picking && c.screen() == Route::NbkNotePage);
    }
    assert_eq!((c.server.asked(), c.app.asked()), (asked, 0));
}

/// A read mark that the disk refuses leaves the note unread, and does not try for ever.
#[test]
fn a_note_that_could_not_be_saved_as_read_stays_unread() {
    let (mut c, id) = ana_wrote(None);
    let folder = c.app.st.data_dir.join("nbk-local");
    allow(&folder, false);
    c.reads(&id);
    allow(&folder, true);
    assert!(c.row(&id).unread && c.n().note.text == TEXT);
    c.reads(&id);
    assert!(!c.row(&id).unread);
}

/// The note is not on the chain any more: its page closes, and the notebook shows all that it has at once.
#[test]
fn the_page_of_a_note_that_is_gone_closes() {
    let (mut c, private) = ana_wrote(None);
    let id = public_note(&c.server, THEIRS, "Hello from the lake", Some(106));
    c.does(NbkAction::Refresh);
    c.reads(&id);
    let tx = c.server.chain.lock().unwrap().iter().find(|(tx, _)| tx.compute_txid().to_string() == id).unwrap().0.clone();
    c.server.lacks(&tx);
    c.app.tap(NbkAction::SearchAgain(0));
    c.until("it closes", |c| c.screen() == Route::NbkNotebook);
    assert_eq!((c.n().note.id.as_str(), c.row(&private).text.as_str()), ("", TEXT));
}

/// "Your node" where it is the owner's own that was asked, and never in a name.
#[test]
fn the_page_of_a_note_names_the_owners_node() {
    let mut people = knows_ana().app.st.keys.nbk.cards.people_for_tests(); // one wallet at a time
    people.all[0].name = "the server".into();
    for own in [true, false] {
        let (mut c, _node) = if own { let (c, node) = loading_node(); (c, Some(node)) } else { (found(), None) };
        let (is, is_not) = if own { ("our node", "he server") } else { ("he server", "our node") };
        let named = |text: &str| assert!(text.contains(is) && !text.contains(is_not), "own: {own}: {text}");
        let free = c.takes_the_lane();
        let id = "11".repeat(32);
        let shows = |c: &mut Case, from: NbkFrom, not_sure| {
            let note = NbkNote { id: id.clone(), kind: NbkKind::Public, text: "a text".into(), ..NbkNote::sent_by(from, Some(not_sure), NbkByYou::Nothing) };
            let mut facts = Facts::default();
            facts.page.set_notes(vec![note]);
            c.app.st.keys.nbk.rows.insert(0, Row { facts, looking: None, goes_on: false });
            c.app.st.keys.nbk.stale = true;
            c.step();
        };
        c.app.st.people_said(people.clone());
        shows(&mut c, NbkFrom::Unknown, NbkNotSure::ServerContradictsItself);
        c.app.tap(NbkAction::Open(0));
        c.app.tap(NbkAction::OpenNote(id.clone()));
        named(&c.n().sender_text);
        named(&c.n().note.from_detail);
        c.app.tap(NbkAction::AboutSender(id.clone(), true));
        let turn = c.app.st.keys.nbk.write.next_turn() - 1;
        c.app.st.behind_said(turn, NbkCardBehind::Hint, None);
        c.app.st.keys.nbk.stale = true;
        c.step();
        named(&c.n().about.behind_text);
        // The name of a contact is no server.
        let person = NbkPerson { contact: 0, name: String::new() };
        shows(&mut c, NbkFrom::NotebookOf { person }, NbkNotSure::ChainEnded);
        let text = c.n().sender_text.clone();
        let start = format!("Sent from the server’s notebook. The sender cannot be checked. {} shows this notebook as closed. ", if own { "Your node" } else { "The server" });
        let rest = text.strip_prefix(&start).unwrap_or_else(|| panic!("{text}"));
        assert!(rest.starts_with("Graffito can’t confirm this is from the server. Ask the server another way"), "{rest}");
        free.store(true, Ordering::SeqCst);
    }
}

// --- a note with a password ---

#[test]
fn a_password_opens_one_note_until_the_lock_and_is_kept_nowhere() {
    let (mut c, id) = ana_wrote(Some(PASSWORD));
    let other = { let mine = placed(&c.server.sent()[0]); private_note(&c.server, THEIRS, &mine, Some(PASSWORD), 106) };
    c.shows();
    c.does(NbkAction::Refresh);
    c.reads(&id);
    assert_eq!((c.n().password_state, c.n().note.closed), (NbkNotePassword::Asked, Some(NbkClosed::PasswordNeeded)));
    // Who sent it is checked with the opening, and until then nothing says that it was tried in vain.
    assert!(c.n().note.from_line.starts_with("Not checked yet: Ana") && c.sender().1.ends_with("The sender is checked when the note is open."), "{:?}", c.sender());
    assert!(c.sender().0 == "Not open yet" && c.n().note.unread && c.n().shows_private_text, "{:?}", c.sender());
    // An empty one, and one for another note.
    c.tries(&id, "");
    c.tries(&other, PASSWORD);
    assert_eq!(c.n().password_state, NbkNotePassword::Asked);
    let asked = c.server.asked();
    c.tries(&id, "blue kettle");
    assert_eq!((c.n().password_state, c.server.asked()), (NbkNotePassword::Wrong, asked), "no server is asked");
    assert!(!c.n().password_error.is_empty() && !c.n().open_button.is_empty() && c.n().note.unread);
    // Twice: once is enough.
    c.app.tap(NbkAction::OpenWithPassword(id.clone(), PASSWORD.into()));
    assert_eq!((c.n().password_state, c.n().open_button.as_str()), (NbkNotePassword::Working, ""));
    c.tries(&id, "blue kettle");
    assert_eq!((c.n().password_state, c.n().note.text.as_str(), c.n().fields), (NbkNotePassword::Opened, TEXT, NbkFields::Clear));
    assert!(c.n().note.proven && !c.row(&id).unread, "the refresh says who sent it");
    assert_eq!(c.row(&other).closed, Some(NbkClosed::PasswordNeeded), "one password, one note");
    // Open until the lock, then it is asked for again.
    c.reads(&other);
    c.reads(&id);
    assert_eq!(c.n().password_state, NbkNotePassword::Opened);
    c.leaves();
    c.has_forgotten("lock");
    assert!(c.n().password_text.contains("needs its password again"));
    c.comes_back();
    c.unlocks();
    c.until("all is done", Case::still);
    assert_eq!((c.n().password_state, c.n().note.closed), (NbkNotePassword::Asked, Some(NbkClosed::PasswordNeeded)));
    for bytes in c.files().values() {
        let is_in = |what: &str| bytes.windows(what.len()).any(|at| at == what.as_bytes());
        assert!(!is_in(PASSWORD) && !is_in(TEXT));
    }
}

/// The notebook shows what was opened only while its own page is on the screen, and nothing is asked
/// for again when the owner comes back, or when a refresh follows by itself. A lock ends it each time.
#[test]
fn a_note_opened_with_a_password_stays_open_over_pages_and_refreshes_and_over_no_lock() {
    let (mut c, id) = ana_wrote(Some(PASSWORD));
    c.reads(&id);
    for _ in 0..2 {
        assert_eq!(c.n().password_state, NbkNotePassword::Asked);
        c.tries(&id, PASSWORD);
        assert_eq!((c.n().password_state, c.n().note.text.as_str()), (NbkNotePassword::Opened, TEXT));
        assert!(c.row(&id).closed == Some(NbkClosed::NotYet) && !c.page().shows_private_text, "its own page alone has the text");
        c.goes_back();
        assert_eq!((c.screen(), c.row(&id).text.as_str()), (Route::NbkNotebook, TEXT));
        c.goes_back();
        assert_eq!((c.screen(), c.row(&id).text.as_str()), (Route::NbkList, "Not opened yet."));
        c.reads(&id);
        assert_eq!((c.n().password_state, c.n().note.text.as_str()), (NbkNotePassword::Opened, TEXT));
        c.goes_back();
        // The next refresh starts by itself.
        let asked = c.server.asked();
        c.app.st.keys.nbk.rows.get_mut(&0).unwrap().goes_on = true;
        c.step();
        assert!(c.looks_now());
        c.until("all is done", Case::still);
        assert!(c.server.asked() > asked && c.row(&id).text == TEXT);
        c.reads(&id);
        assert_eq!((c.n().password_state, c.n().note.text.as_str()), (NbkNotePassword::Opened, TEXT));
        c.leaves();
        c.has_forgotten("lock");
        c.comes_back();
        c.unlocks_again();
        c.until("all is done", Case::still);
        assert_eq!(c.screen(), Route::NbkNotePage);
    }
}

/// The sats that came with a private note move to the rest, and then the notebook is closed. The note stays
/// what it was: open until the lock, from the same sender, and the same password opens it after that.
#[test]
fn a_received_note_stays_when_its_sats_move_and_when_the_notebook_is_closed() {
    let (mut c, id) = ana_wrote(Some(PASSWORD));
    c.reads(&id);
    c.tries(&id, PASSWORD);
    let said = |c: &Case| (c.n().note.text.clone(), c.n().note.from.clone(), c.n().note.proven, c.n().note.unread, c.sender().0.to_string());
    let before = said(&c);
    assert!(before.0 == TEXT && before.2, "{}", before.4);
    let sats = |c: &Case| c.page().sats.unwrap();
    let had = sats(&c);
    c.server.says_it_ends_at(Some(120)); // so that what goes out here gets final

    c.goes_back();
    c.does(NbkAction::CardSettings);
    c.does(NbkAction::ReceivedSats);
    let page = c.app.st.view.nbk_received_sats.clone();
    assert_eq!((page.state, page.notes, page.sats), (NbkReceived::CanMove { more: 0 }, Some(1), Some(1_000)), "{page:?}");
    let address = bitcoin::ScriptBuf::from_bytes([&[0, 20][..], &[7; 20]].concat());
    let address = bitcoin::Address::from_script(&address, bitcoin::Network::Regtest).unwrap().to_string();
    for (height, a) in [(110, NbkAction::MoveReceived), (111, NbkAction::ReviewClose)] {
        if a == NbkAction::ReviewClose {
            c.does(NbkAction::CloseNotebook);
            c.does(NbkAction::CloseToAddress(address.as_str().into()));
        }
        c.app.tap(a);
        c.until("the review", |c| c.screen() == Route::NbkStepReview && c.still());
        c.sends_step();
        c.server.has(c.server.sent().last().unwrap().clone(), Some(height));
        c.shows();
        c.does(NbkAction::Refresh);
        assert!(sats(&c) < had && c.page().waiting.is_empty(), "{height}: it is final");
        c.reads(&id);
        assert_eq!(said(&c), before, "{height}");
        c.goes_back();
    }
    assert_eq!(sats(&c), 0);
    c.reads(&id);
    c.leaves();
    c.has_forgotten("lock");
    c.comes_back();
    c.unlocks_again();
    c.until("all is done", Case::still);
    assert_eq!((c.screen(), c.n().password_state), (Route::NbkNotePage, NbkNotePassword::Asked));
    c.tries(&id, PASSWORD);
    assert_eq!(said(&c), before, "after a lock");
}

/// The server is gone. The note opens all the same, and until it is known who sent it that is said.
#[test]
fn a_note_that_opens_without_a_server_names_its_sender_only_after_the_doubt() {
    let (mut c, id) = ana_wrote(Some(PASSWORD));
    c.reads(&id);
    c.server.broken.store(true, Ordering::SeqCst);
    c.tries(&id, PASSWORD);
    assert_eq!((c.n().note.text.as_str(), c.n().note.not_sure), (TEXT, Some(NbkNotSure::NotChecked)));
    assert!(!c.n().note.proven && c.sender().0.starts_with("Not proven") && c.sender().1.contains("Not checked yet."), "{:?}", c.sender());
    assert!(c.row(&id).from_line.starts_with("Not proven: Ana"), "{}", c.row(&id).from_line);
    c.server.broken.store(false, Ordering::SeqCst);
    c.notes(NbkAction::Refresh);
    assert!(c.n().note.proven && c.n().note.text == TEXT);
    // And with no server at all: what is closed says so.
    c.app.st.node_urls.remove("regtest");
    c.app.effects();
    c.until("open again", |c| !matches!(c.list().status, NbkStatus::NotReadable { .. }));
    assert!(c.app.st.base_url().is_none());
    c.notes(NbkAction::OpenWithPassword(id.clone(), PASSWORD.into()));
    assert_eq!((c.n().note.id.clone(), c.n().note.closed, c.n().note.text.as_str()), (id, Some(NbkClosed::NotYet), "Not opened yet."));
}

/// A lock, an erase or back, while the password waits for the lane and while it is tried.
#[test]
fn nothing_is_said_of_a_password_after_a_lock_an_erase_or_back() {
    // `Some`: it runs, and stands before or after the password was tried.
    for at in [None, Some(false), Some(true)] {
        let running = at.is_some();
        for how in ["lock", "erase", "back"] {
            let (mut c, id) = ana_wrote(Some(PASSWORD));
            c.reads(&id);
            let file = c.book_file();
            let free = (!running).then(|| c.takes_the_lane());
            let stop = at.map(|tried| WhileOpening::stops(&c.open(), tried));
            c.app.tap(NbkAction::OpenWithPassword(id.clone(), PASSWORD.into()));
            if let Some(stop) = &stop {
                c.until("the worker has it", |_| stop.is_there());
            }
            assert_eq!(c.n().password_state, NbkNotePassword::Working);
            let open = Arc::downgrade(&c.open());
            match how {
                "lock" => c.leaves(),
                "erase" => c.erases(),
                _ => c.goes_back(),
            }
            c.has_forgotten(how);
            if how != "back" {
                assert!(open.upgrade().is_none_or(|open| open.kept() == Some(0)), "the keys of the others went at once");
            } else if !running {
                assert!(!c.open().has_card_job(Job::Password(0)), "a password that no job took");
            }
            drop(stop);
            if let Some(free) = free {
                free.store(true, Ordering::SeqCst);
            }
            c.quiet();
            if how == "back" {
                c.until("all is done", Case::still);
                // The try had begun: the list has it open, as after every right password.
                assert_eq!(c.row(&id).closed.is_none(), running);
                assert_eq!((c.screen(), c.n().note.id.as_str()), (Route::NbkNotebook, ""));
                continue;
            }
            c.until("no worker has the keys", |_| open.upgrade().is_none());
            c.has_forgotten(how);
            if how == "lock" {
                assert_eq!(c.book_file(), file);
                c.comes_back();
                c.unlocks();
                c.until("all is done", Case::still);
                assert_eq!(c.row(&id).closed, Some(NbkClosed::PasswordNeeded));
            }
        }
    }
}

/// Another note opens while the password of the first is tried: the answer is not about it.
#[test]
fn a_late_answer_does_not_touch_the_page_of_another_note() {
    let (mut c, id) = ana_wrote(Some(PASSWORD));
    let other = { let mine = placed(&c.server.sent()[0]); private_note(&c.server, THEIRS, &mine, Some("another one"), 106) };
    c.does(NbkAction::Refresh);
    c.reads(&id);
    let stop = WhileOpening::stops(&c.open(), false);
    c.app.tap(NbkAction::OpenWithPassword(id.clone(), PASSWORD.into()));
    c.until("the worker has it", |_| stop.is_there());
    c.goes_back();
    c.app.tap(NbkAction::OpenNote(other.clone()));
    c.app.tap(NbkAction::OpenWithPassword(other.clone(), "another one".into()));
    assert_eq!(c.n().password_state, NbkNotePassword::Working);
    // An answer to an earlier question, before the one to this.
    c.app.st.password_tried(0, 0, &id_of(&id).unwrap(), Tried::No(NbkNotePassword::Wrong));
    c.app.st.keys.nbk.stale = true;
    c.step();
    assert_eq!((c.n().note.id.clone(), c.n().password_state), (other.clone(), NbkNotePassword::Working));
    drop(stop);
    c.until("open", |c| c.n().password_state != NbkNotePassword::Working && c.still());
    assert_eq!((c.n().note.id.clone(), c.n().password_state), (other, NbkNotePassword::Opened));
    c.goes_back();
    assert_eq!((c.row(&id).closed, c.row(&id).text.as_str()), (None, TEXT), "it was the right one: open in the list");
}

/// The note of another notebook is opened while a password of the first is tried. That job leaves the
/// new one alone, ends, and the job of the other notebook opens it.
#[test]
fn a_password_goes_to_the_job_of_its_notebook() {
    let (mut c, id) = ana_wrote(Some(PASSWORD));
    sats_for(&c.server, PHRASE, 1);
    let own = made_with(PHRASE, 1, &c.server, |writer, _, book| {
        let note = NewNote::Myself { text: "for me alone", password: Some(("another one", PwCost::Standard)) };
        let Ok(prepared) = write(writer, book, &note, two_sats()) else { panic!() };
        prepared.send(book, writer.keys).unwrap().into_bytes()
    });
    c.server.has(own.clone(), Some(107));
    c.does(NbkAction::RefreshList);
    c.reads(&id);
    let stop = WhileOpening::stops(&c.open(), false);
    c.app.tap(NbkAction::OpenWithPassword(id.clone(), PASSWORD.into()));
    c.until("the worker has it", |_| stop.is_there());
    c.goes_back();
    c.app.tap(NbkAction::Open(1));
    let other = own.compute_txid().to_string();
    c.app.tap(NbkAction::OpenNote(other.clone()));
    assert_eq!(c.n().password_state, NbkNotePassword::Asked, "{:?}", c.n().note);
    // The job of this one waits behind the other, which would take it.
    c.app.tap(NbkAction::OpenWithPassword(other.clone(), "another one".into()));
    assert!(c.open().has_card_job(Job::Password(1)) && !c.open().has_card_job(Job::Password(0)));
    drop(stop);
    c.until("all is done", |c| c.n().password_state != NbkNotePassword::Working && c.still());
    assert_eq!((c.n().number, c.n().password_state, c.n().note.text.as_str()), (1, NbkNotePassword::Opened, "for me alone"));
    assert!([0, 1].iter().all(|n| !c.open().has_card_job(Job::Password(*n))));
}

/// It was typed before the lock. The unlock that it asks for finds no note yet: it goes nowhere, and the
/// owner hears that they have to type it again.
#[test]
fn a_password_that_comes_with_the_unlock_is_not_lost_without_a_word() {
    let (mut c, id) = ana_wrote(Some(PASSWORD));
    c.reads(&id);
    c.leaves();
    c.comes_back();
    c.app.tap(NbkAction::OpenWithPassword(id.clone(), PASSWORD.into()));
    assert_eq!((c.app.asked(), c.app.status().contains("again")), (1, false));
    let waits = c.app.st.keys.pending_unlock.as_ref().and_then(|p| p.waiting());
    let Some(crate::Action::Nbk(NbkAction::OpenWithPassword(of, typed))) = waits else { panic!("the tap waits") };
    assert!(*of == id && typed.is_empty(), "nothing typed waits for the prompt");
    c.is_open_again();
    c.until("all is done", Case::still);
    assert_eq!((c.n().password_state, c.app.status()), (NbkNotePassword::Asked, "Graffito was locked. Type the password of the note again."));
    c.has_forgotten("it is not kept");
    assert!(!c.open().has_card_job(Job::Password(0)));
    // What it says goes with the page too.
    let said = c.app.status().to_string();
    c.goes_back();
    assert_eq!(c.app.status(), "");
    c.reads(&id);
    c.app.st.view.ui.status = said.as_str().into();
    c.tries(&id, PASSWORD);
    assert_eq!((c.n().note.text.as_str(), c.app.status()), (TEXT, ""));
}

/// Damaged, or for nobody here: the reason stands in the place of the text.
#[test]
fn what_no_password_opens_says_why() {
    let (mut c, id) = ana_wrote(Some(PASSWORD));
    c.reads(&id);
    let note = id_of(&id).unwrap();
    for (why, text) in [(NbkClosed::Damaged, "damaged"), (NbkClosed::NotForUs, "No contact card"), (NbkClosed::NoPairKeyYet, "first note")] {
        c.app.st.password_tried(0, 0, &note, Tried::Closed(why));
        c.app.st.keys.nbk.stale = true;
        c.step();
        c.holds_to_its_word();
        assert!(c.n().note.closed == Some(why) && c.n().note.text.contains(text) && c.n().password_state == NbkNotePassword::NotNeeded);
        // Also in what the page is drawn from, and not only after the next refresh.
        let note = c.app.st.keys.nbk.rows[&0].facts.page.notes.iter().find(|note| note.id == id).unwrap().clone();
        let anew = NbkNote::closed_from(note.from.clone(), note.not_sure, note.by_you.clone(), Some(why));
        assert_eq!((&note.from_line, &note.from_detail, &note.row_detail), (&anew.from_line, &anew.from_detail, &anew.row_detail), "{why:?}");
        assert_eq!(note.from_detail.contains("is checked when"), why == NbkClosed::NoPairKeyYet, "{}", note.from_detail);
        assert!(!c.n().shows_private_text);
        let stays = why != NbkClosed::NoPairKeyYet;
        assert_eq!(c.sender().0, if stays { "Cannot be opened" } else { "Not open yet" }, "{why:?}");
        assert!(!stays || !c.sender().1.contains("pen the note") && c.sender().1.ends_with("What it says of its sender cannot be read."), "{:?}", c.sender());
    }
}

// --- who sent it ---

#[test]
fn a_mark_is_saved_once_for_one_note_and_can_be_taken_back() {
    let (mut c, id, second) = ana_says();
    c.reads(&id);
    assert_eq!(c.n().mark, NbkMark::Verify, "{:?}", c.n().note.from);
    assert!(c.sender().1.contains("can’t confirm"), "{:?}", c.sender());
    let file = c.book_file();
    // Another person, another note, and what is not offered.
    for a in [NbkAction::MarkVerified(id.clone(), 7), NbkAction::MarkVerified(second.clone(), 0), NbkAction::MarkFrom(id.clone(), 0), NbkAction::Unmark(id.clone())] {
        c.notes(a);
    }
    c.notes(NbkAction::PickSender(id.clone(), true));
    assert!(!c.n().picking && c.book_file() == file);
    // The tap alone shows nothing; the second one finds the mark being saved.
    c.app.tap(NbkAction::MarkVerified(id.clone(), 0));
    assert_eq!(c.n().note.by_you, NbkByYou::Nothing);
    c.notes(NbkAction::MarkVerified(id.clone(), 0));
    assert_eq!((c.n().note.by_you.clone(), c.n().mark, c.n().note.proven), (NbkByYou::Verified, NbkMark::Undo, false));
    assert!(c.sender().1.contains("You marked this note") && c.sender().0 != "Sender confirmed");
    assert_eq!(c.row(&second).by_you, NbkByYou::Nothing, "a mark is for one note");
    // It outlives a lock.
    c.leaves();
    c.comes_back();
    c.unlocks();
    c.until("all is done", Case::still);
    assert_eq!(c.n().note.by_you, NbkByYou::Verified);
    c.notes(NbkAction::Unmark(id.clone()));
    assert_eq!((c.n().note.by_you.clone(), c.n().mark), (NbkByYou::Nothing, NbkMark::Verify));
    assert!(!c.row(&id).unread, "taking it back leaves the note read");
    // Whoever is no contact any more is named by no mark.
    c.notes(NbkAction::MarkVerified(id.clone(), 0));
    c.app.tap(NbkAction::Contacts);
    c.app.tap(NbkAction::OpenContact(0));
    c.app.tap(NbkAction::RemoveContact(0));
    c.app.tap(NbkAction::AnswerContact(0, NbkContactAsk::Remove, NbkContactAnswer::Remove));
    c.until("nobody", |c| c.people().is_empty());
    c.reads(&id);
    assert_eq!((c.n().note.from.clone(), c.n().note.by_you.clone(), c.sender().0), (NbkFrom::Unknown, NbkByYou::Nothing, "Unknown sender"));
}

#[test]
fn a_mark_that_the_disk_refuses_is_said_and_not_shown() {
    let (mut c, id, _) = ana_says();
    c.reads(&id);
    let (folder, file) = (c.app.st.data_dir.join("nbk-local"), c.book_file());
    allow(&folder, false);
    c.notes(NbkAction::MarkVerified(id.clone(), 0));
    allow(&folder, true);
    assert_eq!((c.n().note.by_you.clone(), c.app.status()), (NbkByYou::Nothing, "The mark was not saved. Try again."));
    assert!(c.book_file() == file);
    c.notes(NbkAction::MarkVerified(id, 0));
    assert_eq!(c.n().note.by_you, NbkByYou::Verified);
}

/// The lock comes between the tap and the write.
#[test]
fn a_mark_is_not_written_after_a_lock() {
    let (mut c, id, _) = ana_says();
    c.reads(&id);
    let file = c.book_file();
    let open = c.waits_with_the_keys(NbkAction::Refresh); // it has the notebook
    c.app.tap(NbkAction::MarkVerified(id, 0));
    c.leaves();
    c.server.holds(None);
    c.until("no worker has the keys", |_| open.upgrade().is_none());
    assert!(c.book_file() == file && c.n().note.by_you == NbkByYou::Nothing);
}

/// "This was …": the owner picks a contact for a note that names nobody.
#[test]
fn a_picked_sender_is_only_the_owners_word() {
    let mut c = knows_ana();
    sats_for(&c.server, COPIER, 0);
    let id = public_note(&c.server, COPIER, "It is me, Ana", Some(103));
    c.shows();
    c.does(NbkAction::Refresh);
    c.reads(&id);
    assert_eq!((c.n().note.from.clone(), c.n().mark), (NbkFrom::Unknown, NbkMark::Pick));
    c.notes(NbkAction::MarkFrom(id.clone(), 0)); // the list was not open
    assert_eq!(c.n().note.by_you, NbkByYou::Nothing);
    c.notes(NbkAction::PickSender(id.clone(), true));
    assert_eq!(c.n().pick.iter().map(|person| person.name.as_str()).collect::<Vec<_>>(), ["Ana"]);
    c.notes(NbkAction::MarkFrom(id.clone(), 5));
    c.notes(NbkAction::PickSender(id.clone(), false));
    assert!(!c.n().picking);
    c.notes(NbkAction::PickSender(id.clone(), true));
    c.notes(NbkAction::MarkFrom(id.clone(), 0));
    assert!(matches!(&c.n().note.by_you, NbkByYou::Picked { person } if person.name == "Ana"));
    assert!(!c.n().note.proven && !c.n().picking && c.sender().1.starts_with("Graffito could not confirm it."), "{:?}", c.sender());
    assert_eq!(c.row(&id).from_line, "Picked by you: Ana");
}

impl Case {
    fn picks(&mut self, id: &str, contact: u32) {
        self.app.tap(NbkAction::PickSender(id.into(), true));
        assert!(self.n().picking);
        self.app.tap(NbkAction::MarkFrom(id.into(), contact));
        assert!(!self.n().picking);
    }

    fn picked(&self, id: &str) -> String {
        match self.row(id).by_you {
            NbkByYou::Picked { person } => person.name,
            _ => String::new(),
        }
    }
}

/// Ana and Ben are contacts, and somebody else wrote two notes.
fn two_to_pick_from() -> (Case, String, String) {
    let mut c = knows_ana();
    sats_for(&c.server, COPIER, 0);
    let first = public_note(&c.server, COPIER, "It is me", Some(103));
    let second = public_note(&c.server, COPIER, "Me again", Some(104));
    c.shows();
    c.does(NbkAction::Refresh);
    let mut people = c.app.st.keys.nbk.cards.people_for_tests();
    let mut ben = people.all[0].clone();
    (ben.number, ben.name, ben.hash, ben.cards) = (1, "Ben".into(), [2; 32], vec![[2; 32]]);
    people.all.push(ben);
    c.app.st.people_said(people);
    c.reads(&second);
    c.reads(&first);
    (c, first, second)
}

/// The owner picks again, and goes on to the next note, while the first mark is still being saved.
#[test]
fn the_last_choice_of_a_sender_is_saved_for_each_note() {
    let (mut c, first, second) = two_to_pick_from();
    let open = c.open();
    let disk = hold_disk();
    c.picks(&first, 0);
    c.until("it waits for the disk", |_| open.waits_for_the_disk());
    c.picks(&first, 0);
    c.picks(&first, 1);
    c.goes_back();
    c.app.tap(NbkAction::OpenNote(second.clone()));
    c.picks(&second, 1);
    c.picks(&second, 0);
    assert_eq!((c.picked(&first), c.picked(&second)), (String::new(), String::new()), "nothing is shown before it is saved");
    drop((disk, open));
    c.until("all is saved", Case::still);
    assert_eq!((c.picked(&first), c.picked(&second)), ("Ben".into(), "Ana".into()));
    assert!(c.app.st.keys.nbk.marks.is_empty());
    // It is what the book has: taking one back leaves the other.
    c.notes(NbkAction::Unmark(second.clone()));
    assert_eq!((c.picked(&first), c.picked(&second)), ("Ben".into(), String::new()));
}

/// Those that wait when the lock comes are not saved, not even after the next unlock.
#[test]
fn a_choice_that_waits_ends_with_a_lock() {
    let (mut c, first, second) = two_to_pick_from();
    let file = c.book_file();
    let open = c.open();
    let disk = hold_disk();
    c.picks(&first, 0);
    c.until("it waits for the disk", |_| open.waits_for_the_disk());
    c.picks(&first, 1);
    c.goes_back();
    c.app.tap(NbkAction::OpenNote(second.clone()));
    c.picks(&second, 0);
    assert_eq!(c.app.st.keys.nbk.marks.len(), 2);
    c.leaves();
    assert!(c.app.st.keys.nbk.marks.is_empty());
    drop(disk);
    c.until("no key is left", |_| open.kept() == Some(0));
    assert!(c.book_file() == file);
    drop(open);
    c.comes_back();
    c.unlocks();
    c.until("all is done", Case::still);
    assert_eq!((c.picked(&first), c.picked(&second)), (String::new(), String::new()));
}

/// A mark names a card. "Verified" is said only while the note names whoever has it, now or before.
#[test]
fn a_mark_never_moves_to_another_person() {
    let mut c = knows_ana();
    their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 105);
    c.shows();
    c.does(NbkAction::Refresh);
    let mut people = c.app.st.keys.nbk.cards.people_for_tests();
    assert_eq!((people.all[0].cards.len(), people.all[0].cards[1]), (2, people.all[0].hash));
    let mut ben = people.all[0].clone();
    (ben.number, ben.name, ben.cards) = (1, "Ben".into(), vec![[2; 32]]);
    let card = people.all[0].cards[0];
    people.all.push(ben);
    c.app.st.people_said(people);
    let named = |contact, mark: Option<(bool, CardHash)>| {
        let person = NbkPerson { contact, name: String::new() };
        let mut note = NbkNote::sent_by(NbkFrom::NotebookOf { person }, None, NbkByYou::Nothing);
        c.app.st.keys.nbk.cards.name_sender(&mut note, mark.as_ref());
        note.by_you
    };
    let ana = NbkByYou::Picked { person: NbkPerson { contact: 0, name: "Ana".into() } };
    assert_eq!(named(0, Some((true, card))), NbkByYou::Verified);
    assert_eq!(named(1, Some((true, card))), ana);
    assert_eq!(named(0, Some((false, card))), ana);
    assert_eq!((named(0, Some((true, [9; 32]))), named(0, None)), (NbkByYou::Nothing, NbkByYou::Nothing));
}

/// The contact is removed, and somebody else is taken under the same name: the mark is about neither.
/// With the card that was marked it is there again.
#[test]
fn a_mark_is_about_the_card_and_not_about_the_name() {
    let (mut c, id, _) = ana_says();
    c.reads(&id);
    c.notes(NbkAction::MarkVerified(id.clone(), 0));
    assert_eq!(c.row(&id).by_you, NbkByYou::Verified);
    c.app.tap(NbkAction::Contacts);
    c.app.tap(NbkAction::OpenContact(0));
    c.app.tap(NbkAction::RemoveContact(0));
    c.app.tap(NbkAction::AnswerContact(0, NbkContactAsk::Remove, NbkContactAnswer::Remove));
    c.until("nobody", |c| c.people().is_empty() && c.still());
    assert_eq!(c.row(&id).by_you, NbkByYou::Nothing);

    sats_for(&c.server, COPIER, 0);
    let copy = their_card(&c.server, COPIER, "Ana", RecordAs::Whole, 106);
    c.gives(&link_to(&copy));
    c.adds(NbkAddAs::WordsMatch);
    c.shows();
    c.does(NbkAction::Refresh);
    assert_eq!((c.people(), c.row(&id).from, c.row(&id).by_you), (vec![("Ana", true, false)], NbkFrom::Unknown, NbkByYou::Nothing));

    let first = c.server.chain.lock().unwrap().iter().find(|(_, height)| *height == Some(101)).unwrap().0.clone();
    c.gives(&link_to(&first));
    c.adds(NbkAddAs::WithoutComparing);
    c.shows();
    c.does(NbkAction::Refresh);
    assert_eq!(c.row(&id).by_you, NbkByYou::Verified);
}

/// The round picture in the notebook's list: the two actions right after each other.
#[test]
fn about_the_sender_opens_from_the_list_with_the_page() {
    let (mut c, id) = ana_wrote(None);
    c.shows();
    c.app.tap(NbkAction::AboutSender(id.clone(), true));
    assert_eq!((c.screen(), c.n().about.open), (Route::NbkNotebook, false), "alone it does nothing there");
    c.app.tap(NbkAction::OpenNote(id.clone()));
    c.app.tap(NbkAction::AboutSender(id, true));
    assert_eq!((c.screen(), c.n().about.open), (Route::NbkNotePage, true));
}

/// From the page of a note to the words and to a letter, for the one it proves to be from.
#[test]
fn the_words_and_a_letter_start_from_a_proven_sender() {
    let (mut c, id) = ana_wrote(None);
    c.reads(&id);
    c.notes(NbkAction::WriteTo(0)); // the sheet is not open
    c.notes(NbkAction::CompareWords(3));
    assert_eq!(c.screen(), Route::NbkNotePage);
    c.app.tap(NbkAction::CompareWords(0));
    assert_eq!((c.screen(), c.n().note.text.as_str()), (Route::NbkCompare, ""));
    c.goes_back();
    assert_eq!((c.screen(), c.n().note.text.as_str()), (Route::NbkNotePage, TEXT));
    c.app.tap(NbkAction::CompareWords(0));
    let card = c.app.st.view.nbk_compare.card.clone();
    c.app.tap(NbkAction::WordsSaid(0, card.clone(), NbkWordsSaid::Differ));
    assert_eq!((c.screen(), c.p().question.ask), (Route::NbkContact, NbkContactAsk::WordsDiffer));
    c.reads(&id);
    c.app.tap(NbkAction::CompareWords(0));
    c.app.tap(NbkAction::WordsSaid(0, card, NbkWordsSaid::Match));
    c.until("compared", |c| c.sender().0 == "Sender confirmed");
    assert_eq!(c.screen(), Route::NbkNotePage);
    c.notes(NbkAction::AboutSender(id.clone(), true));
    assert!(c.n().about.behind == NbkCardBehind::NotAsked && c.n().about.address.is_none());
    c.app.tap(NbkAction::WriteTo(0));
    assert_eq!((c.screen(), c.app.st.view.nbk_write.recipients.len()), (Route::NbkWrite, 1));
    assert!(c.n().note.text.is_empty());
}

/// Her notebook is closed since. On her page the words help with nothing any more; here they still say
/// whether this note is from her.
#[test]
fn the_words_can_be_compared_for_a_note_of_a_notebook_that_has_ended() {
    let (mut c, id) = ana_wrote(None);
    c.reads(&id);
    let ends = |c: &mut Case| {
        let mut people = c.app.st.keys.nbk.cards.people_for_tests();
        people.all[0].chain = NbkContactChain::Ended;
        c.app.st.people_said(people);
        c.app.st.keys.nbk.stale = true;
        c.step();
    };
    ends(&mut c);
    assert_eq!((c.sender().0, c.n().compare_button.as_str()), ("Words not compared", "Compare words"));
    c.app.tap(NbkAction::CompareWords(0));
    assert_eq!((c.screen(), c.app.st.view.nbk_compare.words.words.len()), (Route::NbkCompare, 8));
    let card = c.app.st.view.nbk_compare.card.clone();
    c.app.tap(NbkAction::WordsSaid(0, card, NbkWordsSaid::Match));
    c.until("compared", |c| c.sender().0 == "Sender confirmed");
    assert_eq!((c.screen(), c.n().compare_button.as_str()), (Route::NbkNotePage, ""));
}

/// Her chain is over since. The page of a note has no place to say why a letter cannot be private, so it
/// leads to the page of writing, which says it and seals nothing for that card.
#[test]
fn a_letter_from_a_note_is_not_sealed_for_a_card_that_is_over() {
    use NbkContactChain::*;
    for chain in [NotRecorded, Broken, Ended] {
        let (mut c, id) = ana_wrote(None);
        c.reads(&id);
        c.notes(NbkAction::AboutSender(id.clone(), true));
        let mut people = c.app.st.keys.nbk.cards.people_for_tests();
        people.all[0].chain = chain;
        c.app.st.people_said(people);
        c.app.st.keys.nbk.stale = true;
        c.step();
        assert!(c.n().note.proven && !c.n().about.write_button.is_empty(), "{chain:?}");
        c.app.tap(NbkAction::WriteTo(0));
        c.app.tap(NbkAction::NoteText("Only for you".into()));
        let w = &c.app.st.view.nbk_write;
        assert_eq!((c.screen(), w.recipients[0].card, w.can_review), (Route::NbkWrite, NbkHasCard::HasToBeCompared, false), "{chain:?}");
        assert!(!w.private_off.is_empty(), "{chain:?}");
        c.app.tap(NbkAction::ReviewNote);
        assert!(c.screen() == Route::NbkWrite && c.app.st.view.nbk_review.id.is_empty(), "{chain:?}");
    }
}

// --- the card behind it ---

/// A stranger has a card and wrote a note. It is looked at like every card that comes in.
#[test]
fn a_strangers_card_is_shown_with_the_doubt_and_back_leads_to_the_note() {
    let mut c = found();
    sats_for(&c.server, THEIRS, 0);
    their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 101);
    let id = public_note(&c.server, THEIRS, "Hello from the lake", Some(103));
    c.does(NbkAction::Refresh);
    c.reads(&id);
    c.notes(NbkAction::LookAtSenderCard(id.clone())); // nothing was found yet
    assert_eq!(c.screen(), Route::NbkNotePage);
    c.notes(NbkAction::AboutSender("00".repeat(32), true));
    assert!(!c.n().about.open);
    c.app.tap(NbkAction::AboutSender(id.clone(), true));
    assert_eq!((c.n().about.open, c.n().about.behind), (true, NbkCardBehind::NotAsked));
    c.until("found", |c| c.still());
    assert_eq!(c.n().about.behind, NbkCardBehind::SameNotebook);
    assert!(c.n().about.behind_text.starts_with("Not a contact of yours.") && !format!("{:?}", c.n().about).contains("Ana"));
    c.app.tap(NbkAction::LookAtSenderCard(id.clone()));
    c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
    assert_eq!((c.screen(), c.a().looked.clone(), c.a().card_name.as_str()), (Route::NbkAddContact, NbkLooked::Asks, "Ana"));
    assert!(c.a().text.contains("does not prove who sent the note") && c.a().leave_button == "Back to note" && c.a().words.words.len() == 8);
    assert!(c.n().note.id.is_empty() && c.people().is_empty());
    c.goes_back();
    assert!(c.screen() == Route::NbkNotePage && c.n().about.open && c.n().about.behind == NbkCardBehind::SameNotebook);
    assert!(c.a().card.is_empty());
    c.app.tap(NbkAction::LookAtSenderCard(id.clone()));
    c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
    c.adds(NbkAddAs::WithoutComparing);
    c.reads(&id);
    assert!(c.n().note.from_line.contains("Ana"));
    // A pasted card on such a page is no card of the note.
    c.app.tap(NbkAction::AddContactCard(None));
    assert_eq!((c.a().leave_button.as_str(), c.a().text.contains("behind a note")), ("", false));
    c.goes_back();
    assert_eq!(c.screen(), Route::NbkContacts);
}

/// Whatever came of it: the doubt, and the way back.
#[test]
fn every_outcome_of_a_card_behind_a_note_has_the_doubt_and_the_way_back() {
    use super::super::super::super::nbk_work::CardLook;
    let mut c = knows_ana();
    sats_for(&c.server, COPIER, 0);
    their_card(&c.server, COPIER, "Ben", RecordAs::Whole, 102);
    let id = public_note(&c.server, COPIER, "Hello from the hill", Some(103));
    c.shows();
    c.does(NbkAction::Refresh);
    let why = NbkNotAccepted::Unfinished { why: NbkUnfinished::ChainNotChecked };
    let outcomes: [(CardLook, &str); 9] = [
        (CardLook::YourOwn, "It is a card of this notebook."),
        (CardLook::AlreadyHeld { contact: 0, in_use: true }, "It is the card of Ana."),
        (CardLook::AlreadyHeld { contact: 0, in_use: false }, "Ana has a newer one"),
        (CardLook::OfContact(0), "It has something of the card of Ana."),
        (CardLook::Takes(0), "Words not compared."),
        (CardLook::NotAccepted(why), ""),
        (CardLook::Waits { name: "Ben".into() }, ""),
        (CardLook::LookAgain, "Check the card again."),
        (CardLook::NotSaved(NbkNotReadable::DiskRefused), "Check the card again."),
    ];
    let mut named = 0;
    for (look, says) in outcomes {
        c.reads(&id);
        c.notes(NbkAction::AboutSender(id.clone(), true));
        c.app.tap(NbkAction::LookAtSenderCard(id.clone()));
        assert_eq!((c.a().looked.clone(), c.a().text.contains("behind a note")), (NbkLooked::Looking, false));
        c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
        assert!(c.a().looked == NbkLooked::Asks && c.a().text.starts_with("Not a contact of yours. This card was behind a note"), "{:?}", c.a().notice);
        let turn = c.app.st.keys.nbk.write.next_turn() - 1;
        c.app.st.card_looked(turn, look);
        c.app.st.keys.nbk.stale = true;
        c.step();
        let (text, looked) = (&c.a().text, &c.a().looked);
        assert!(text.starts_with("This card was behind a note") && text.contains("does not prove who sent the note.") && text.contains(says), "{looked:?}: {text}");
        assert_eq!((c.a().leave_button.as_str(), looked == &NbkLooked::Asks), ("Back to note", false));
        if c.a().notice.text.contains("Ben") {
            // "Add another card": the card of the note is dropped, and the way back stays.
            c.app.tap(NbkAction::CardText("".into()));
            assert_eq!((c.screen(), c.a().looked.clone(), c.a().leave_button.as_str()), (Route::NbkAddContact, NbkLooked::NotAsked, ""));
            named += 1;
        }
        c.goes_back();
        assert_eq!(c.screen(), Route::NbkNotePage);
    }
    assert_eq!(named, 1, "the card that waits is named");
}

#[test]
fn a_card_behind_a_note_that_is_not_there_says_which_way() {
    for (record, want) in [(Some(RecordAs::Hash), NbkCardBehind::OnlyTheHash), (None, NbkCardBehind::NoCard)] {
        let mut c = found();
        sats_for(&c.server, THEIRS, 0);
        if let Some(record) = record {
            their_card(&c.server, THEIRS, "Ana", record, 101);
        }
        let id = public_note(&c.server, THEIRS, "Hello from the lake", Some(103));
        c.does(NbkAction::Refresh);
        c.reads(&id);
        c.server.broken.store(true, Ordering::SeqCst);
        c.notes(NbkAction::AboutSender(id.clone(), true));
        let first = c.n().about.behind;
        c.server.broken.store(false, Ordering::SeqCst);
        c.notes(NbkAction::AboutSender(id.clone(), false));
        assert!(!c.n().about.open);
        c.notes(NbkAction::AboutSender(id.clone(), true));
        assert_eq!(c.n().about.behind, want);
        assert!(first == NbkCardBehind::NotChecked || first == want, "{first:?}");
        assert!(c.n().about.behind_button.is_empty() && !c.n().about.behind_text.is_empty());
        c.notes(NbkAction::LookAtSenderCard(id));
        assert_eq!(c.screen(), Route::NbkNotePage);
    }
}

/// Notebooks 0 and 1 have a note of the same stranger each.
fn two_with_a_strangers_note() -> (Case, String, String) {
    let mut c = found();
    sats_for(&c.server, PHRASE, 1);
    sats_for(&c.server, THEIRS, 0);
    their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 101);
    let first = public_note(&c.server, THEIRS, "Hello from the lake", Some(103));
    let second = public_note_to(&c.server, THEIRS, 1, "Hello from the hill", Some(104));
    c.does(NbkAction::RefreshList);
    (c, first, second)
}

impl Case {
    fn reads_in(&mut self, number: u32, id: &str) {
        while self.screen() != Route::NbkList && self.screen() != Route::NbkNotebook {
            self.goes_back();
        }
        self.app.tap(NbkAction::Open(number));
        self.app.tap(NbkAction::OpenNote(id.into()));
        assert_eq!((self.n().number, self.n().note.id.as_str(), &self.n().note.from), (number, id, &NbkFrom::Unknown));
    }

    fn no_question_is_left(&mut self) {
        self.quiet();
        self.until("all is done", Case::still);
        assert!([0, 1].iter().all(|n| !self.open().has_card_job(Job::Behind(*n)) && !self.open().has_card_job(Job::Card(*n))));
        assert!(!self.app.st.keys.nbk.busy.iter().any(|job| matches!(job, Job::Behind(_) | Job::Card(_))), "none starts again");
    }
}

/// The look for the first notebook still waits when the owner asks about a note of the second.
#[test]
fn a_look_for_a_card_goes_to_the_job_of_its_notebook() {
    let (mut c, first, second) = two_with_a_strangers_note();
    let free = c.takes_the_lane();
    c.reads_in(0, &first);
    c.app.tap(NbkAction::AboutSender(first, true));
    c.reads_in(1, &second);
    c.app.tap(NbkAction::AboutSender(second.clone(), true));
    assert!(c.open().has_card_job(Job::Behind(1)) && !c.open().has_card_job(Job::Behind(0)));
    free.store(true, Ordering::SeqCst);
    c.until("an answer", |c| c.n().about.behind != NbkCardBehind::NotAsked);
    assert_eq!((c.n().number, c.n().about.behind), (1, NbkCardBehind::SameNotebook));
    c.no_question_is_left();
}

/// The same for the card itself, which has to be judged with the notebook of its note.
#[test]
fn a_card_behind_a_note_goes_to_the_job_of_its_notebook() {
    let (mut c, first, second) = two_with_a_strangers_note();
    c.reads_in(0, &first);
    c.notes(NbkAction::AboutSender(first.clone(), true));
    let free = c.takes_the_lane();
    c.app.tap(NbkAction::LookAtSenderCard(first));
    assert_eq!(c.a().looked, NbkLooked::Looking);
    c.reads_in(1, &second);
    c.app.tap(NbkAction::AboutSender(second.clone(), true));
    let turn = c.app.st.keys.nbk.write.next_turn() - 1;
    c.app.st.behind_said(turn, NbkCardBehind::SameNotebook, None);
    c.app.st.keys.nbk.stale = true;
    c.step();
    c.app.tap(NbkAction::LookAtSenderCard(second));
    assert!(c.open().has_card_job(Job::Card(1)) && !c.open().has_card_job(Job::Card(0)));
    let stop = BeforeJudgement::stops(&c.open());
    free.store(true, Ordering::SeqCst);
    // The job of the first one ends. It says nothing of this look.
    c.until("the first has ended", |c| stop.is_there() && !c.app.st.keys.nbk.busy.contains(&Job::Card(0)));
    assert_eq!(c.a().looked, NbkLooked::Looking);
    drop(stop);
    c.until("a look", |c| c.a().looked != NbkLooked::Looking && c.still());
    assert_eq!((c.a().looked.clone(), c.a().card_name.as_str()), (NbkLooked::Asks, "Ana"));
    c.no_question_is_left();
}

/// A note that was just opened with a password: before the refresh nobody knows whether its sender is a
/// contact.
#[test]
fn a_sender_that_is_not_checked_is_not_called_a_stranger() {
    let mut c = found();
    let free = c.takes_the_lane();
    let id = "11".repeat(32);
    for (not_sure, is_known) in [(NbkNotSure::NotChecked, false), (NbkNotSure::NotOnChain, true)] {
        let note = NbkNote {
            id: id.clone(), kind: NbkKind::Private { password: true }, text: TEXT.into(),
            ..NbkNote::sent_by(NbkFrom::Unknown, Some(not_sure), NbkByYou::Nothing)
        };
        let mut facts = Facts::default();
        facts.page.set_notes(vec![note]);
        c.app.st.keys.nbk.rows.insert(0, Row { facts, looking: None, goes_on: false });
        c.app.st.keys.nbk.stale = true;
        c.step();
        c.reads_in(0, &id);
        c.app.tap(NbkAction::AboutSender(id.clone(), true));
        let turn = c.app.st.keys.nbk.write.next_turn() - 1;
        c.app.st.behind_said(turn, NbkCardBehind::SameNotebook, None);
        c.app.st.keys.nbk.stale = true;
        c.step();
        let said = &c.n().about.behind_text;
        assert_eq!(said.contains("Not a contact of yours"), is_known, "{said}");
        assert!(said.contains("signed the note") && !c.n().about.behind_button.is_empty());
    }
    free.store(true, Ordering::SeqCst);
}

/// Such a node cannot find the card of a contact: a public note is not checked, and not one of a stranger.
/// A private one names its sender itself, so nothing changes there. Nor is it said that the card is gone.
#[test]
fn a_node_without_an_index_does_not_make_a_contact_a_stranger() {
    let (mut c, private) = ana_wrote(None);
    let public = public_note(&c.server, THEIRS, "Hello from the lake", Some(106));
    c.does(NbkAction::Refresh);
    let from = [&private, &public].map(|id| c.row(id).from.clone());
    assert!(from.iter().all(|from| matches!(from, NbkFrom::Contact { .. })), "{from:?}");
    let ana = c.server.chain.lock().unwrap().iter().find(|(_, height)| *height == Some(101)).unwrap().0.clone();
    c.server.lacks(&ana);
    c.server.has_no_index(true);
    for whole in [false, true] {
        c.locks_and_unlocks();
        c.node_looks(whole, Some(NoIndex::Missing), true);
        assert_eq!(c.row(&private).from, from[0]);
        let note = c.row(&public);
        assert_eq!((&note.not_sure, note.proven), (&Some(NbkNotSure::NotChecked), false), "{note:?}");
        assert!(note.from_detail.ends_with("Not checked yet."), "{}", note.from_detail);
        assert_eq!(c.app.st.view.nbk_contacts.rows[0].chain, NbkContactChain::NotChecked);
    }
    c.server.has_no_index(false);
    c.server.has(ana, Some(101));
    c.does(NbkAction::Refresh);
    assert_eq!([&private, &public].map(|id| c.row(id).from.clone()), from);
    assert_eq!(c.app.st.view.nbk_contacts.rows[0].chain, NbkContactChain::Checked);
}

/// The transactions of a stranger are not in the wallet that such a node watches. The sheet says what
/// helps, and only for this reason.
#[test]
fn a_node_without_an_index_says_why_it_cannot_find_the_card_behind_a_note() {
    let mut c = found();
    sats_for(&c.server, THEIRS, 0);
    let theirs = their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 101);
    let id = public_note(&c.server, THEIRS, "Hello from the lake", Some(103));
    c.does(NbkAction::Refresh);
    c.server.lacks(&theirs);
    c.server.has_no_index(true);
    c.reads(&id);
    c.notes(NbkAction::AboutSender(id.clone(), true));
    let turn = c.app.st.keys.nbk.write.next_turn() - 1; // it counts on with each call
    let looks = |c: &mut Case, no_index| {
        c.open().says_behind(0, turn, id_of(&id).unwrap());
        c.node_does(Job::Behind(0), no_index, true);
        assert_eq!(c.n().about.behind, NbkCardBehind::NotChecked);
        c.n().about.behind_text.clone()
    };
    let other = "Not checked. Something is missing, or it is too far back.";
    assert_eq!(c.n().about.behind_text, other, "another server");
    for (why, says) in [(NoIndex::Missing, "it has no transaction index. Turn it on (txindex=1)"), (NoIndex::Unfinished, "it is still building its transaction index.")] {
        let text = looks(&mut c, Some(why));
        assert!(text.contains("Your node cannot find") && text.contains(says), "{text}");
    }
    c.server.faults.lock().unwrap().overloaded = true;
    assert_eq!(looks(&mut c, Some(NoIndex::Missing)), other, "a question that failed");
    c.server.faults.lock().unwrap().overloaded = false;
    assert_eq!(looks(&mut c, None), other);
}

/// The same when the card is looked at to add it.
#[test]
fn a_node_without_an_index_says_why_it_cannot_look_at_the_card_behind_a_note() {
    let mut c = found();
    sats_for(&c.server, THEIRS, 0);
    let theirs = their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 101);
    let id = public_note(&c.server, THEIRS, "Hello from the lake", Some(103));
    c.does(NbkAction::Refresh);
    c.reads(&id);
    c.notes(NbkAction::AboutSender(id.clone(), true));
    c.notes(NbkAction::LookAtSenderCard(id.clone()));
    assert_eq!(c.a().looked, NbkLooked::Asks);
    c.server.lacks(&theirs);
    c.server.has_no_index(true);
    let looks = |c: &mut Case, no_index| {
        let turn = c.app.st.keys.nbk.cards.look_for_tests().unwrap();
        c.open().says_card_given(CardGiven { number: 0, turn, given: GivenCard::BehindNote(id_of(&id).unwrap()), whose: None });
        c.node_does(Job::Card(0), no_index, true);
        c.a().notice.text.clone()
    };
    assert!(looks(&mut c, Some(NoIndex::Missing)).starts_with("Your node cannot find the transaction of this card"));
    assert!(!looks(&mut c, None).contains("Your node"));
}

/// Nobody can be asked. The look ends with that, and does not start again by itself.
#[test]
fn a_look_for_a_card_without_an_answer_ends() {
    let mut c = found();
    sats_for(&c.server, THEIRS, 0);
    let id = public_note(&c.server, THEIRS, "Hello from the lake", Some(103));
    c.does(NbkAction::Refresh);
    c.app.st.node_urls.insert("regtest".into(), "electrum+tcp://127.0.0.1:1".into());
    c.app.effects();
    c.until("open again", |c| !matches!(c.list().status, NbkStatus::NotReadable { .. }));
    c.until("all is done", Case::still);
    c.reads(&id);
    assert_eq!(c.n().note.from, NbkFrom::Unknown);
    c.app.tap(NbkAction::AboutSender(id.clone(), true));
    c.until("an answer", |c| c.n().about.behind != NbkCardBehind::NotAsked);
    assert_eq!(c.n().about.behind, NbkCardBehind::NotChecked);
    let job = Job::Behind(0);
    assert!(!c.open().has_card_job(job));
    c.quiet();
    assert!(!c.app.st.keys.nbk.busy.contains(&job));
}

/// The page is left, or Graffito locks, while the server is asked for the card.
#[test]
fn a_look_for_a_card_ends_with_its_page() {
    for how in ["lock", "erase", "back"] {
        let mut c = found();
        sats_for(&c.server, THEIRS, 0);
        their_card(&c.server, THEIRS, "Ana", RecordAs::Whole, 101);
        let id = public_note(&c.server, THEIRS, "Hello from the lake", Some(103));
        c.does(NbkAction::Refresh);
        c.reads(&id);
        c.server.opens(false);
        c.app.tap(NbkAction::AboutSender(id.clone(), true));
        let open = Arc::downgrade(&c.open());
        match how {
            "lock" => c.leaves(),
            "erase" => c.erases(),
            _ => { c.goes_back(); c.app.tap(NbkAction::OpenNote(id.clone())) }
        }
        c.has_forgotten(how);
        c.server.opens(true);
        c.quiet();
        c.has_forgotten(how);
        if how != "back" {
            c.until("no worker has the keys", |_| open.upgrade().is_none());
        }
    }
}

/// The answers of a worker that come after the page: by the number of the question alone.
#[test]
fn nothing_of_a_note_is_in_the_debug_of_the_state() {
    let (mut c, id) = ana_wrote(Some(PASSWORD));
    c.reads(&id);
    c.tries(&id, PASSWORD);
    c.notes(NbkAction::AboutSender(id, true));
    assert_eq!(c.n().note.text, TEXT);
    let view = format!("{:?}", c.app.st.view);
    assert!(!view.contains(TEXT) && !view.contains(PASSWORD) && !view.contains("Ana"));
    let mut facts = Facts { page: c.page().clone(), ..Facts::default() };
    facts.marks.insert("a".into(), (true, [1; 32]));
    facts.lock();
    assert!(facts.marks.is_empty() && facts.page.notes.is_empty());
}

// --- the step before a card ---

/// The next card would be out of the reach of a restore: the page signs the payment that comes first.
#[test]
fn the_payment_before_a_card_is_reviewed_and_sent_like_a_step() {
    let mut c = found();
    let mut more = payment(0);
    more.output[0].value = bitcoin::Amount::from_sat(500_000);
    c.server.lacks(&payment(0));
    c.server.has(more, Some(50));
    // Address 1 was paid, so 21 is within reach: 11 cards, the last one at 20.
    for height in 60..71 {
        let tx = made_with(PHRASE, 0, &c.server, |writer, own, book| {
            let new = NewCard { which: Which::Next, name: "Mia", record: RecordAs::Whole, proof: SenderProof::On, despite_gone: &[] };
            let made = match record_card(writer, own, book, &new, two_sats()) { Ok(made) => made, Err(why) => panic!("{why:?}") };
            made.send(book, writer.keys).unwrap().into_bytes()
        });
        c.server.has(tx, Some(height));
    }
    c.does(NbkAction::SearchAgain(0));
    let asks = |c: &mut Case| {
        c.shows();
        c.records(NbkCardForm::Hash, "Mia");
        c.app.tap(NbkAction::ReviewCard);
        c.until("an answer", |c| c.still() && (c.screen() == Route::NbkStepReview || c.rec().refused.is_some()));
    };
    asks(&mut c);
    assert_eq!(c.rec().refused, None);
    let page = c.step_page().clone();
    assert!(matches!(page.review.what, NbkWhat::Payment { .. }) && page.review.after == NbkAfter::AskAgain, "{:?}", page.review.what);
    assert!(page.can_send && page.send_button == "Move bitcoin" && page.contacts_see.is_none() && !page.review.after_text.is_empty());
    let own: Vec<_> = page.review.outputs.iter().filter(|output| matches!(output.role, NbkOutputRole::Own { .. })).map(|output| output.sats).collect();
    assert_eq!(own, [294], "only to an own address");
    assert!(page.review.outputs.iter().all(|output| !matches!(output.role, NbkOutputRole::Recipient { .. } | NbkOutputRole::Unknown)));
    assert!(c.server.sent().is_empty());
    c.server.takes(Takes::NoAnswer { has_it: false });
    c.sends_step();
    let tx = c.server.sent()[0].clone();
    assert!(c.server.sent().iter().all(|sent| sent.compute_txid().to_string() == page.review.id), "only the reviewed bytes");

    // It did not arrive. Nothing is paid again before the owner said yes, and then the same address is.
    let id = tx.compute_txid().to_string();
    c.shows();
    c.does(NbkAction::GiveUp(id.clone()));
    c.does(NbkAction::ToldOfLost(vec![id]));
    c.server.takes(Takes::Yes);
    let given = c.server.sent().len();
    c.records(NbkCardForm::Hash, "Mia");
    c.app.tap(NbkAction::ReviewCard);
    assert_eq!((c.screen(), c.rec().pay_again.ask), (Route::NbkRecordCard, NbkAsk::PayAgain), "{:?}", c.rec().refused);
    c.app.tap(NbkAction::Answer(String::new(), NbkAsk::PayAgain, NbkAnswer::PayAgain));
    c.until("an answer", |c| c.still() && (c.screen() == Route::NbkStepReview || c.rec().refused.is_some()));
    assert_eq!(c.rec().refused, None);
    let page = c.step_page().clone();
    assert!(matches!(page.review.what, NbkWhat::Payment { .. }) && page.review.warnings.iter().any(|w| w.why == NbkWarn::BothCouldGoThrough));
    c.sends_step();
    let again = c.server.sent().last().unwrap().clone();
    let paid = |tx: &bitcoin::Transaction| tx.output.iter().find(|output| output.value.to_sat() == 294).unwrap().script_pubkey.clone();
    assert_eq!((c.server.sent().len(), paid(&again)), (given + 1, paid(&tx)));
    // It waits for a block, and is not made twice. Then the card can be made.
    asks(&mut c);
    assert!(matches!(c.rec().refused, Some(NbkNoCard::PaymentWaits { .. })), "{:?}", c.rec().refused);
    c.server.has(again, Some(109));
    asks(&mut c);
    assert!(matches!(c.step_page().review.what, NbkWhat::CardHash { .. }), "{:?}", c.rec().refused);
}
