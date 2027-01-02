//! What the owner does with a notebook: each action, what it refuses, a double tap, a lock or an
//! erase in the middle, and a disk that refuses.

use app_core::notebook_cards::RecordAs;

use super::*;

const LOCKED: NbkStatus = NbkStatus::NotReadable { why: NbkNotReadable::Locked };
const REFUSED: NbkStatus = NbkStatus::NotReadable { why: NbkNotReadable::DiskRefused };
const LIST: &str = "nbk-index-regtest-73c5da0a.json";

fn no_new(why: NbkWhyNoNew) -> NbkNew {
    NbkNew::Refused { why }
}

impl Case {
    fn adding(&self) -> &NbkAddBitcoinView {
        &self.app.st.view.nbk_add_bitcoin
    }

    /// Nothing runs any more, on the lane or beside it.
    pub(super) fn still(&self) -> bool {
        let nbk = &self.app.st.keys.nbk;
        nbk.busy.is_empty() && nbk.doing.is_empty() && !nbk.write.asks_before()
    }

    /// The action and all that follows from it.
    pub(super) fn does(&mut self, a: impl Into<crate::Action>) {
        self.app.tap(a.into());
        self.until("all is done", Case::still);
    }

    fn names(&self) -> Vec<(u32, &str)> {
        self.list().rows.iter().map(|row| (row.number, row.name.as_str())).collect()
    }

    fn list_file(&self) -> String {
        String::from_utf8(self.files().remove(LIST).unwrap()).unwrap()
    }

    /// The address is there, and nothing runs.
    fn adds_bitcoin(&mut self) -> String {
        self.does(NbkAction::AddBitcoin);
        assert_eq!(self.app.st.view.ui.screen, Route::NbkAddBitcoin);
        self.adding().address.clone()
    }

    pub(super) fn open(&self) -> Arc<Open> {
        self.app.st.keys.nbk.open.as_ref().unwrap().0.clone()
    }

    /// An own note that is in the book, and not on the server.
    pub(super) fn has_signed(&mut self) -> bitcoin::Transaction {
        let net = open_client(&self.server.url, Network::Regtest, None).unwrap();
        let raw = self.open().signs_a_note(&net, 0);
        self.does(NbkAction::Refresh);
        bitcoin::consensus::deserialize(&raw).unwrap()
    }

    /// Of what waits and of what is lost: id, and what is offered or why.
    fn waits(&self) -> Vec<(String, bool, NbkGiveUp)> {
        self.page().waiting.iter().map(|w| (w.id.clone(), w.sent, w.give_up)).collect()
    }

    pub(super) fn lost(&self) -> Vec<(String, NbkWhyLost)> {
        self.page().lost.iter().map(|lost| (lost.id.clone(), lost.why)).collect()
    }
}

fn address(index: u32) -> String {
    notebook(0).address(0, index).unwrap().address
}

pub(super) fn id(tx: &bitcoin::Transaction) -> String {
    tx.compute_txid().to_string()
}

#[cfg(unix)]
pub(super) fn allow(folder: &std::path::Path, yes: bool) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(if yes { 0o755 } else { 0o555 })).unwrap();
}

// --- a new notebook ---

#[test]
fn a_new_notebook_needs_a_search_first_and_comes_with_its_name() {
    let mut c = opened();
    assert_eq!(c.list().new_notebook, NbkNew::NotAsked, "no search yet");
    c.does(NbkAction::Create("Garden".into()));
    assert_eq!((c.server.asked(), c.files().len()), (0, 1), "only the folder: {:?}", c.files().keys());

    c.does(NbkAction::RefreshList);
    assert_eq!((c.list().new_notebook, c.list().new_text.as_str()), (NbkNew::Ready, ""));
    // Twice, while the first one is being made.
    c.server.opens(false);
    c.app.tap(NbkAction::Create("  Garden ".into()));
    assert_eq!(c.list().new_notebook, NbkNew::Making);
    c.app.tap(NbkAction::Create("Again".into()));
    assert_eq!(c.names(), [(0, "Notebook 1")], "nothing is shown before it is on the disk");
    c.server.opens(true);
    c.until("it is made", Case::still);
    assert_eq!(c.names(), [(0, "Notebook 1"), (1, "Garden")]);
    assert_eq!(c.rows()[1].1, NbkStatus::UpToDate);
    assert!(c.list_file().contains("Garden") && !c.list_file().contains("Again"));
    assert!(c.files().keys().any(|name| name.starts_with("nbk-book") && name.contains("-1.")), "{:?}", c.files().keys());

    // An empty name is that of the number. Then two are not used, and a third one would be lost.
    assert_eq!(c.list().new_notebook, NbkNew::Ready);
    c.does(NbkAction::Create("  ".into()));
    assert_eq!(c.names()[2], (2, "Notebook 3"));
    assert_eq!(c.list().new_notebook, no_new(NbkWhyNoNew::TwoUnused));
    assert!(c.list().new_text.starts_with("Your last two notebooks"));
    let (files, asked) = (c.files(), c.server.asked());
    c.does(NbkAction::Create("Third".into()));
    assert_eq!((c.files(), c.server.asked(), c.list().rows.len()), (files, asked, 3));
    // A payment that only waits changes nothing, one in a block does.
    c.server.has(payment(2), None);
    c.does(NbkAction::RefreshList);
    assert_eq!(c.list().new_notebook, no_new(NbkWhyNoNew::TwoUnused));
    c.server.has(payment(2), Some(105));
    c.does(NbkAction::RefreshList);
    assert_eq!(c.list().new_notebook, NbkNew::Ready);

    c.leaves();
    assert_eq!(c.list().new_notebook, no_new(NbkWhyNoNew::Locked));
    c.comes_back();
    c.unlocks();
    assert_eq!(c.names()[1], (1, "Garden"));
}

/// The number that a restore finds, whatever is known of the others.
#[test]
fn the_next_number_is_one_that_a_restore_finds() {
    let next = |rows: &[Option<bool>]| next_number(&(0..).zip(rows.iter().copied()).collect::<Vec<_>>());
    let (yes, no) = (Some(true), Some(false));
    assert_eq!(next(&[]), Ok(0));
    assert_eq!(next(&[no]), Ok(1));
    assert_eq!(next(&[no, no]), Err(NbkWhyNoNew::TwoUnused));
    assert_eq!(next(&[yes, no, no]), Err(NbkWhyNoNew::TwoUnused));
    assert_eq!(next(&[no, yes, no]), Ok(3));
    assert_eq!(next(&[None, yes]), Ok(2), "that one does not count any more");
    for rows in [[yes, None, no], [yes, no, None], [yes, None, None]] {
        assert_eq!(next(&rows), Err(NbkWhyNoNew::StillSearching), "{rows:?}");
    }
    assert_eq!(next_number(&[(0, yes), (2, yes)]), Ok(1), "the hole");
    assert_eq!(next_number(&[(0, no), (1, no), (2, yes)]), Err(NbkWhyNoNew::TwoUnused));
}

#[test]
fn a_server_that_fails_makes_no_notebook() {
    let mut c = found();
    let files = c.files();
    c.server.broken.store(true, Ordering::SeqCst);
    c.does(NbkAction::Create("Garden".into()));
    assert!(matches!(c.list().new_notebook, NbkNew::Refused { why: NbkWhyNoNew::ServerUnreachable | NbkWhyNoNew::SearchStopped }));
    assert!(!c.list().new_text.is_empty());
    assert_eq!((c.files(), c.names()), (files, vec![(0, "Notebook 1")]));
    // The reason goes with the next search.
    c.server.broken.store(false, Ordering::SeqCst);
    c.does(NbkAction::RefreshList);
    assert_eq!(c.list().new_notebook, NbkNew::Ready);
    c.does(NbkAction::Create("Garden".into()));
    assert_eq!(c.names()[1], (1, "Garden"));
}

/// Another device used the number since the last search: it is not a new one, and says so.
#[test]
fn a_number_that_was_used_meanwhile_is_found_and_not_made() {
    let mut c = found();
    c.server.has(payment(1), Some(105));
    c.does(NbkAction::Create("Garden".into()));
    assert_eq!(c.names(), [(0, "Notebook 1"), (1, "Notebook 2")]);
    assert_eq!(c.list().rows[1].sats, Some(24_300));
    assert_eq!(c.list().new_notebook, no_new(NbkWhyNoNew::SearchStopped));
    assert!(!c.list_file().contains("Garden"));
}

#[test]
fn a_lock_or_an_erase_while_a_notebook_is_made_leaves_none() {
    for erase in [false, true] {
        let mut c = found();
        let files = c.files();
        c.server.opens(false);
        let before = c.server.asked();
        c.app.tap(NbkAction::Create("Garden".into()));
        c.until("a question", |c| c.server.asked() > before);
        if erase { c.erases() } else { c.leaves() }
        c.server.opens(true);
        c.quiet();
        assert_eq!(c.files(), if erase { BTreeMap::new() } else { files }, "erase: {erase}");
        assert_ne!(c.list().new_notebook, NbkNew::Making);
        if !erase {
            c.comes_back();
            c.unlocks();
            assert_eq!(c.names(), [(0, "Notebook 1")]);
        }
    }
}

/// Another server was chosen while the old one was asked. What that one says makes nothing.
#[test]
fn a_change_of_server_while_a_notebook_is_made_leaves_none() {
    let mut c = found();
    let other = Server::start();
    c.server.opens(false);
    let before = c.server.asked();
    c.app.tap(NbkAction::Create("Garden".into()));
    c.until("a question", |c| c.server.asked() > before);
    c.app.st.node_urls.insert("regtest".into(), other.url.clone());
    c.app.effects();
    c.server.opens(true);
    c.quiet();
    c.until("open again", |c| c.list().status == NbkStatus::NotAsked);
    assert_eq!((c.names(), other.asked()), (vec![(0, "Notebook 1")], 0));
    assert!(!c.list_file().contains("Garden"));
}

#[cfg(unix)]
#[test]
fn a_notebook_that_cannot_be_written_is_not_there() {
    let mut c = found();
    let (files, folder) = (c.files(), c.app.st.data_dir.clone());
    allow(&folder, false);
    c.does(NbkAction::Create("Garden".into()));
    allow(&folder, true);
    assert_eq!(c.list().new_notebook, no_new(NbkWhyNoNew::DiskRefused));
    assert_eq!((c.files(), c.names()), (files, vec![(0, "Notebook 1")]));
}

/// The list was lost, or older, and the files of a notebook were not: its book goes on. An empty
/// one would give its addresses again.
#[test]
fn a_number_that_left_files_goes_on_with_them() {
    let mut c = found();
    let older = c.list_file();
    c.does(NbkAction::Create("Garden".into()));
    c.app.tap(NbkAction::Open(1));
    let first = c.adds_bitcoin();
    let book = c.path("nbk-book-regtest-73c5da0a-1");
    let before = std::fs::read(&book).unwrap();
    c.leaves();
    std::fs::write(c.app.st.data_dir.join(LIST), older).unwrap();
    c.comes_back();
    c.unlocks();
    c.does(NbkAction::RefreshList);
    assert_eq!((c.names(), c.list().new_notebook), (vec![(0, "Notebook 1")], NbkNew::Ready));
    c.does(NbkAction::Create("Shed".into()));
    assert_eq!(c.names(), [(0, "Notebook 1"), (1, "Shed")]);
    assert_eq!(std::fs::read(&book).unwrap(), before, "the same book");
    c.app.tap(NbkAction::Open(1));
    assert_eq!(c.adds_bitcoin(), first);
}

/// Somebody else wrote the list meanwhile: what they wrote stays.
#[test]
fn a_new_notebook_does_not_undo_what_another_wrote() {
    let mut c = found();
    let theirs = c.list_file().replace("Notebook 1", "Diary");
    std::fs::write(c.app.st.data_dir.join(LIST), theirs).unwrap();
    c.does(NbkAction::Create("Garden".into()));
    let ours = c.list_file();
    assert!(ours.contains("Diary") && ours.contains("Garden"), "{ours}");
}

// --- its name, the archive ---

fn save(name: &str) -> ModalsAction {
    ModalsAction::NbRenameSave(name.into())
}

#[test]
fn a_notebook_gets_another_name_through_the_dialog() {
    let mut c = found();
    let old = c.app.st.notebooks.clone();
    c.app.tap(NbkAction::RenameStart(7));
    assert_eq!(c.app.st.view.ui.nb_rename_index, -1, "there is no such notebook");
    let asked = c.server.asked();
    c.app.tap(NbkAction::RenameStart(0));
    assert_eq!((c.app.st.view.ui.nb_rename_index, c.app.st.view.modals.nb_rename_input.as_str()), (0, "Notebook 1"));
    c.does(save("  Diary "));
    assert_eq!(c.app.st.view.ui.nb_rename_index, -1);
    assert_eq!((c.names(), c.page().name.as_str()), (vec![(0, "Diary")], "Diary"));
    assert!(c.list_file().contains("Diary"));
    c.app.tap(NbkAction::RenameStart(0));
    c.does(save(" "));
    assert_eq!(c.names(), [(0, "Notebook 1")]);
    assert_eq!(c.server.asked(), asked, "no server is asked for it");
    let is_as_before = |c: &Case| serde_json::to_string(&c.app.st.notebooks).unwrap() == serde_json::to_string(&old).unwrap();
    assert!(is_as_before(&c), "the old notebook 0 has its own name");

    // The way back, and then the dialog is that of the old notebooks again.
    c.app.tap(NbkAction::RenameStart(0));
    c.app.tap(UiAction::NbRenameCancel);
    c.does(save("Nobody"));
    assert_eq!(c.names(), [(0, "Notebook 1")]);
    c.app.tap(NbkAction::RenameStart(0));
    c.app.st.on_nb_rename_start(0, "".into());
    c.does(save("Old one"));
    assert_eq!(c.names(), [(0, "Notebook 1")]);

    // A lock closes it, also a short one that the shell hears of when it is over.
    c.app.tap(NbkAction::RenameStart(0));
    let alive = Arc::new(AtomicBool::new(true));
    crate::app::away::leave(&c.app.st.keys.material, &c.app.st.poster, &alive, LONG, |_, _| Ok(false));
    c.app.st.keys.material.come_back();
    c.step();
    assert_eq!(c.app.st.view.ui.nb_rename_index, -1);
    c.until("open again", |c| c.list().status == NbkStatus::NotAsked);
    c.app.tap(NbkAction::RenameStart(0));
    c.leaves();
    let ui = &c.app.st.view;
    assert_eq!((ui.ui.nb_rename_index, ui.modals.nb_rename_input.as_str()), (-1, ""));
    c.app.tap(NbkAction::RenameStart(0));
    assert_eq!(c.app.st.view.ui.nb_rename_index, -1, "locked");
}

#[test]
fn the_archive_takes_a_notebook_and_gives_it_back() {
    let mut c = found();
    c.app.tap(NbkAction::Archive(0, true));
    c.app.tap(NbkAction::Archive(0, true));
    c.until("it is written", Case::still);
    assert!(c.list().rows.is_empty());
    assert_eq!((c.list().archived.len(), c.list().archived[0].sats), (1, Some(24_300)), "its bitcoin stays in sight");
    c.leaves();
    c.comes_back();
    c.unlocks();
    assert_eq!((c.list().rows.len(), c.list().archived.len()), (0, 1));
    c.does(NbkAction::Archive(0, false));
    assert_eq!((c.names(), c.list().archived.len()), (vec![(0, "Notebook 1")], 0));
    c.leaves();
    let files = c.files();
    c.does(NbkAction::Archive(0, true));
    assert_eq!((c.files(), c.list().rows.len()), (files, 1), "not while it is locked");
}

#[cfg(unix)]
#[test]
fn a_name_that_cannot_be_written_is_not_shown() {
    let mut c = found();
    let folder = c.app.st.data_dir.clone();
    c.app.tap(NbkAction::RenameStart(0));
    allow(&folder, false);
    c.does(save("Diary"));
    assert_eq!((c.names(), c.page().status), (vec![(0, "Notebook 1")], REFUSED));
    c.does(NbkAction::Archive(0, true));
    allow(&folder, true);
    assert_eq!((c.names(), c.list().archived.len()), (vec![(0, "Notebook 1")], 0));
}

// --- an address ---

/// The first address was paid in block 100.
#[test]
fn an_address_is_on_the_disk_before_it_is_shown_and_stays_until_it_is_paid() {
    let mut c = found();
    let book = c.path("nbk-book");
    let shown = |c: &Case| c.adding().state;
    let first = std::fs::read(&book).unwrap();
    // No server answers: the address does not need one.
    c.server.opens(false);
    c.app.tap(NbkAction::AddBitcoin);
    assert_eq!((shown(&c), c.adding().address.as_str()), (NbkAddress::NotAsked, ""));
    c.until("an address", |c| shown(c) != NbkAddress::NotAsked);
    c.server.opens(true);
    c.until("the look", Case::still);
    let page = c.adding();
    assert_eq!((shown(&c), &page.address, page.name.as_str()), (NbkAddress::New, &address(3), "Notebook 1"));
    assert!(page.address_qr != Default::default() && page.intro.contains("Notebook 1") && page.copy_button == "Copy address");
    assert!(page.incoming.is_empty() && page.old_address_button.is_empty());
    let handed_out = std::fs::read(&book).unwrap();
    assert_ne!(handed_out, first);
    // Again and again: the same one, and nothing is written.
    for _ in 0..2 {
        c.app.tap(NbkAction::AddBitcoin);
        assert_eq!(c.adds_bitcoin(), address(3));
    }
    assert_eq!(std::fs::read(&book).unwrap(), handed_out);
    c.app.tap(NbkAction::UseOldAddress);
    assert_eq!((shown(&c), &c.adding().address), (NbkAddress::New, &address(3)), "there is no old one");

    c.leaves();
    assert_eq!((shown(&c), c.adding().address.as_str()), (NbkAddress::NotYet { why: NbkNoAddress::Locked }, ""));
    assert!(c.app.st.keys.nbk.adding.as_ref().unwrap().shown.is_none(), "it is asked for again");
    c.comes_back();
    c.unlocks();
    c.until("the address again", |c| shown(c) == NbkAddress::New);
    assert_eq!(c.adding().address, address(3));
}

#[test]
fn a_paid_address_gives_a_fresh_one_and_the_old_one_only_when_asked() {
    let mut c = found();
    assert_eq!(c.adds_bitcoin(), address(3));
    let paid = payment_to(0, 3);
    c.server.has(paid.clone(), None);
    c.does(NbkAction::Refresh);
    let page = c.adding();
    assert_eq!((page.state, &page.address), (NbkAddress::FreshAfterUsed, &address(5)));
    assert_eq!((page.old_address_button.as_str(), page.copy_button.as_str()), ("Use the old address anyway", "Copy new address"));
    let [on_its_way] = &page.incoming[..] else { panic!("{:?}", page.incoming) };
    assert_eq!((on_its_way.id.as_str(), on_its_way.sats), (id(&paid).as_str(), 24_300));

    let files = c.files();
    c.does(NbkAction::UseOldAddress);
    assert_eq!((c.adding().state, &c.adding().address), (NbkAddress::UsedAnyway, &address(3)));
    assert!(!c.adding().notice.text.is_empty() && c.files() == files);
    c.server.has(paid.clone(), Some(105));
    c.does(NbkAction::Refresh);
    assert_eq!((c.adding().state, c.adding().incoming.len()), (NbkAddress::UsedAnyway, 0), "it is in a block");
    assert_eq!(c.adds_bitcoin(), address(5), "the fresh one again");
}

/// Every address that a restore looks at waits for a payment: there is no other one. When the
/// payments are gone the first one is shown again, with a word about it. Only a search of the whole
/// notebook says so.
#[test]
fn addresses_of_payments_that_are_gone_are_shown_again() {
    let mut c = found();
    c.adds_bitcoin();
    let paid: Vec<_> = (3..=21).step_by(2).map(|index| payment_to(0, index)).collect();
    paid.iter().for_each(|tx| c.server.has(tx.clone(), None));
    c.does(NbkAction::SearchAgain(0));
    let none = NbkAddress::NotYet { why: NbkNoAddress::TooManyUnpaid };
    assert_eq!((c.adding().state, c.adding().address.as_str(), c.adding().incoming.len()), (none, "", 10));
    paid.iter().for_each(|tx| c.server.lacks(tx));
    c.does(NbkAction::Refresh);
    assert_eq!(c.adding().state, none, "a quick look is not enough");
    c.does(NbkAction::SearchAgain(0));
    assert_eq!((c.adding().state, &c.adding().address), (NbkAddress::ShownAgain, &address(3)));
    let paid = paid[0].clone();
    // Nobody looks at the page: nothing is handed out.
    c.app.tap(UiAction::NavBack);
    let book = c.files();
    c.server.has(paid, Some(106));
    c.does(NbkAction::Refresh);
    c.app.tap(NbkAction::Open(0));
    let saved = |files: &BTreeMap<String, Vec<u8>>| {
        let (_, book) = files.iter().find(|(name, _)| name.starts_with("nbk-book")).unwrap();
        String::from_utf8_lossy(book).into_owned()
    };
    let shown = |book: &str| book.split("\"top_up\"").nth(1).map(|rest| rest[..20].to_string());
    assert_eq!(shown(&saved(&c.files())), shown(&saved(&book)));
}

/// The owner's node began to search its chain during the search: then it lists nothing, and no payment
/// is gone for that. The job comes again.
#[test]
fn a_node_that_searches_by_now_shows_no_payment_as_gone() {
    let mut c = found();
    c.adds_bitcoin();
    let paid: Vec<_> = (3..=21).step_by(2).map(|index| payment_to(0, index)).collect();
    paid.iter().for_each(|tx| c.server.has(tx.clone(), None));
    c.does(NbkAction::SearchAgain(0));
    paid.iter().for_each(|tx| c.server.lacks(tx));
    let files = c.files();
    for searches in [true, false] {
        let net = open_client(&c.server.url, Network::Regtest, None).unwrap();
        let open = c.open();
        let server = Server_ {
            net: &net, watch: &|_| Ok(()), searches: &|| searches, height: &|| None,
            searched_whole: &|_| Ok(true), no_index: &|| None, own_node: true, chosen: true,
        };
        let job = Job::One { number: 0, whole: true };
        let mut end = End { poster: c.app.st.poster.clone(), id: open.id, job, list: None, waits: false };
        open.run(&server, &mut end);
        assert_eq!((end.waits, c.files() == files), (searches, searches));
        end.waits = false;
        drop((end, open));
        c.step();
    }
    c.until("the address", Case::still);
    assert_eq!(c.adding().state, NbkAddress::ShownAgain);
}

#[cfg(unix)]
#[test]
fn an_address_that_cannot_be_saved_is_not_shown() {
    let mut c = found();
    let folder = c.app.st.data_dir.join("nbk-local");
    allow(&folder, false);
    c.does(NbkAction::AddBitcoin);
    allow(&folder, true);
    assert_eq!((c.adding().state, c.adding().address.as_str()), (NbkAddress::NotYet { why: NbkNoAddress::DiskRefused }, ""));
    assert_eq!(c.adding().address_qr, Default::default());
    c.does(NbkAction::Refresh);
    assert_eq!((c.adding().state, &c.adding().address), (NbkAddress::New, &address(3)));
}

/// A job has the notebook out and waits for its server. The address waits for that, and a lock or
/// an erase ends both: nothing is written or shown after it.
#[test]
fn a_lock_ends_an_address_that_waits_for_a_job() {
    for erase in [false, true] {
        let mut c = found();
        let signed = c.has_signed();
        let hold: &'static str = Box::leak(format!("/tx/{}", id(&signed)).into_boxed_str());
        c.server.holds(Some(hold));
        let before = c.server.asked_for(hold);
        c.app.tap(NbkAction::Refresh);
        c.until("the question", |c| c.server.asked_for(hold) > before);
        c.app.tap(NbkAction::AddBitcoin);
        let files = c.files();
        let open = Arc::downgrade(&c.open());
        // A second tap starts no second one: the first one asks again when it is done.
        assert!(!c.app.st.keys.nbk.adding.as_ref().unwrap().again);
        c.app.tap(NbkAction::AddBitcoin);
        assert!(c.app.st.keys.nbk.adding.as_ref().unwrap().again && c.app.st.keys.nbk.doing.len() == 1);
        if erase { c.erases() } else { c.leaves() }
        c.until("nobody has the keys but the job", |_| open.strong_count() <= 1);
        c.server.holds(None);
        c.quiet();
        assert!(c.adding().address.is_empty());
        assert_eq!(c.files(), if erase { BTreeMap::new() } else { files }, "erase: {erase}");
    }
}

// --- what was sent ---

#[test]
fn what_never_arrived_is_given_up_and_stays_until_the_owner_saw_it() {
    let mut c = found();
    let signed = c.has_signed();
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::Offered)]);
    assert!(c.page().waiting[0].text.contains("may still arrive"));
    assert_eq!(c.page().waiting[0].give_up_title, "Give up this note?");
    // Something else, and nothing at all.
    for wrong in ["", "a", &"ab".repeat(32)] {
        c.does(NbkAction::GiveUp(wrong.into()));
        c.does(NbkAction::ToldOfLost(vec![id(&signed), wrong.into()]));
    }
    assert_eq!((c.waits().len(), c.lost().len()), (1, 0));

    c.app.tap(NbkAction::GiveUp(id(&signed)));
    c.app.tap(NbkAction::GiveUp(id(&signed)));
    c.until("it is given up", Case::still);
    assert_eq!((c.waits(), c.lost()), (vec![], vec![(id(&signed), NbkWhyLost::GivenUp)]));
    assert!(c.page().lost[0].text.contains("may still arrive"), "{}", c.page().lost[0].text);
    assert_eq!(c.page().status, NbkStatus::NeedsOwner);
    // As long as nobody says that they saw it, also after a lock.
    c.does(NbkAction::Refresh);
    c.leaves();
    c.does(NbkAction::ToldOfLost(vec![id(&signed)]));
    c.comes_back();
    c.unlocks();
    c.does(NbkAction::ToldOfLost(vec![id(&signed)]));
    c.does(NbkAction::Refresh);
    assert_eq!(c.lost().len(), 1, "it was not on the page when that was said");
    c.does(NbkAction::ToldOfLost(vec!["ab".repeat(32)]));
    assert_eq!(c.lost().len(), 1);
    c.does(NbkAction::ToldOfLost(vec![id(&signed)]));
    assert_eq!((c.lost(), c.page().status), (vec![], NbkStatus::UpToDate));
}

/// The server had it since the book was opened: it can be on its way, so it is not given up.
#[test]
fn what_the_server_had_is_given_up_only_after_a_restart() {
    let mut c = found();
    let signed = c.has_signed();
    c.server.has(signed.clone(), None);
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), [(id(&signed), true, NbkGiveUp::NotOffered)]);
    c.server.lacks(&signed);
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::AfterRestart)]);
    c.app.tap(NbkAction::GiveUp(id(&signed)));
    assert!(c.still(), "it is not offered, so nothing starts");
    assert_eq!((c.waits().len(), c.lost().len()), (1, 0));
    c.leaves();
    c.comes_back();
    c.unlocks();
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::Offered)]);
}

/// "Not known" can mean that the server cannot say. Then nothing is offered, and what an earlier
/// answer showed does not count any more.
#[test]
fn a_server_that_cannot_say_lets_nothing_be_given_up() {
    let mut c = found();
    c.server.is_blind(true);
    let signed = c.has_signed();
    let unsure = [(id(&signed), false, NbkGiveUp::NotOffered)];
    assert_eq!(c.waits(), unsure);
    c.app.tap(NbkAction::GiveUp(id(&signed)));
    assert!(c.still(), "it is not offered, so nothing starts");
    // The act looks again: the page can be older.
    c.open().act(0, Given::GiveUp(signed.compute_txid().to_byte_array()));
    c.until("all is done", Case::still);
    assert_eq!((c.waits().len(), c.lost().len()), (1, 0));
    c.server.is_blind(false);
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::Offered)]);
    c.server.is_blind(true);
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), unsure);
}

/// The history of an address lists it, so the server has it, whatever it says of its place.
#[test]
fn what_a_search_lists_is_not_given_up() {
    for height in [None, Some(109)] {
        let mut c = found();
        let signed = c.has_signed();
        c.server.has(signed.clone(), height);
        c.server.is_blind(true);
        c.does(NbkAction::Refresh);
        assert_eq!(c.waits(), [(id(&signed), true, NbkGiveUp::NotOffered)]);
        c.server.lacks(&signed);
        c.server.is_blind(false);
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::AfterRestart)], "it had it");
    }
}

/// Between two questions it arrives, in a deep block: it did not take its own place, and the server
/// has shown nothing wrong.
#[test]
fn a_transaction_does_not_replace_itself() {
    let proof_is_wrong = |c: &Case| c.page().waits_for.iter().any(|w| w.why == NbkWhy::ServerProofWrong);
    let mut c = found();
    let signed = c.has_signed();
    c.server.has(signed.clone(), Some(101));
    for hidden in [None, Some(&signed)] {
        c.server.hides(hidden);
        c.server.faults.lock().unwrap().late = Some(format!("/tx/{}", id(&signed)));
        c.does(NbkAction::Refresh);
        assert!(c.server.faults.lock().unwrap().late.is_none(), "it was asked");
        assert!(!proof_is_wrong(&c), "hidden: {}", hidden.is_some());
        assert_eq!((c.waits().len(), c.lost().len()), (1, 0));
    }
    c.server.hides(None);
    c.does(NbkAction::Refresh);
    assert_eq!((c.waits().len(), c.lost().len(), c.page().notes.len()), (0, 0, 1));

    // The same for the payment that it uses.
    drop(c);
    let mut c = opened();
    let root = payment(7);
    let paid = pays_with(&root, 0, 1, true);
    c.server.lacks(&payment(0));
    c.server.has(root, Some(90));
    c.server.has(paid.clone(), Some(101));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    let signed = c.has_signed();
    c.server.hides(Some(&paid));
    c.does(NbkAction::Refresh);
    assert!(!proof_is_wrong(&c));
    assert_eq!((c.waits().len(), c.waits()[0].0.clone(), c.lost().len()), (1, id(&signed), 0));
}

/// Another transaction in a deep block used the same coin. The page says so without the owner.
#[test]
fn what_another_one_replaced_is_lost() {
    let mut c = found();
    let signed = c.has_signed();
    let other = own_note(&c.server);
    c.server.has(other, Some(101));
    c.does(NbkAction::Refresh);
    assert_eq!((c.waits(), c.lost()), (vec![], vec![(id(&signed), NbkWhyLost::CoinSpent { confirmations: 10 })]));
}

/// Somebody pays with the coin of `from`, which is on the first address of notebook 7, to `address`
/// of notebook `number`.
fn pays_with(from: &bitcoin::Transaction, number: u32, address: u32, signed: bool) -> bitcoin::Transaction {
    use bitcoin::sighash::{EcdsaSighashType, SighashCache};
    let mut tx = payment_to(number, address);
    tx.input[0].previous_output = bitcoin::OutPoint { txid: from.compute_txid(), vout: 0 };
    if signed {
        let material = parse_key_material(PHRASE, Network::Regtest).unwrap();
        let key = notebook(7).private_key(&material, 0, 1).unwrap();
        let (secp, secret) = (bitcoin::secp256k1::Secp256k1::new(), bitcoin::secp256k1::SecretKey::from_slice(&*key.seckey).unwrap());
        let coin = &from.output[0];
        let hash = SighashCache::new(&tx).p2wpkh_signature_hash(0, &coin.script_pubkey, coin.value, EcdsaSighashType::All);
        let message = bitcoin::secp256k1::Message::from_digest(hash.unwrap().to_byte_array());
        let signature = bitcoin::ecdsa::Signature::sighash_all(secp.sign_ecdsa(&message, &secret));
        tx.input[0].witness = bitcoin::Witness::p2wpkh(&signature, &secret.public_key(&secp));
    }
    tx
}

/// The payment that its coin came from was replaced in a deep block by one to somebody else. Only a
/// signature proves that: without it the way out is the owner's.
#[test]
fn what_uses_a_payment_that_never_was_is_lost() {
    for proven in [false, true] {
        let mut c = opened();
        let root = payment(7);
        let paid = pays_with(&root, 0, 1, true);
        c.server.lacks(&payment(0));
        c.server.has(root.clone(), Some(90));
        c.server.has(paid.clone(), Some(109));
        c.does(NbkAction::RefreshList);
        c.app.tap(NbkAction::Open(0));
        let signed = c.has_signed();
        c.server.lacks(&paid);
        c.server.has(pays_with(&root, 8, 1, proven), Some(101));
        c.does(NbkAction::Refresh);
        let lost = (id(&signed), NbkWhyLost::CoinNeverMade { confirmations: 10 });
        let waits = (id(&signed), false, NbkGiveUp::Offered);
        assert_eq!((c.waits(), c.lost()), if proven { (vec![], vec![lost]) } else { (vec![waits], vec![]) });
    }
}

/// Each of the four that write the book, on the page that shows what it is about.
fn before_each_change() -> [(&'static str, fn() -> (Case, NbkAction)); 4] {
    fn give_up() -> (Case, NbkAction) {
        let mut c = found();
        let signed = c.has_signed();
        (c, NbkAction::GiveUp(id(&signed)))
    }
    fn told_of_lost() -> (Case, NbkAction) {
        let (mut c, give_up) = give_up();
        c.does(give_up);
        let lost = c.lost().into_iter().map(|(id, _)| id).collect();
        (c, NbkAction::ToldOfLost(lost))
    }
    fn let_go() -> (Case, NbkAction) {
        let mut c = found();
        let card = own_card(&c.server, RecordAs::Whole);
        c.server.has(card.clone(), Some(101));
        c.does(NbkAction::Refresh);
        c.server.lacks(&card);
        c.does(NbkAction::SearchAgain(0));
        let missing = c.page().missing.clone();
        assert!(!missing.steps.is_empty());
        (c, NbkAction::LetGoMissing(missing.steps, missing.cards.into_iter().map(|card| card.key).collect()))
    }
    fn told_of_cards() -> (Case, NbkAction) {
        let (mut c, let_go) = let_go();
        c.does(let_go);
        let gone: Vec<_> = c.page().gone_cards.iter().map(|card| card.key.clone()).collect();
        assert_eq!(gone.len(), 1);
        (c, NbkAction::ToldOfCards(gone))
    }
    [("give up", give_up), ("told of lost", told_of_lost), ("let go", let_go), ("told of cards", told_of_cards)]
}

/// All that the four are about.
fn shown(c: &Case) -> (Vec<NbkWaiting>, Vec<NbkLost>, Vec<NbkCard>, NbkMissing) {
    let page = c.page().clone();
    (page.waiting, page.lost, page.gone_cards, page.missing)
}

#[cfg(unix)]
#[test]
fn what_cannot_be_written_in_the_book_is_not_shown_as_done() {
    for (what, make) in before_each_change() {
        let (mut c, action) = make();
        let folder = c.app.st.data_dir.join("nbk-local");
        let (before, files) = (shown(&c), c.files());
        allow(&folder, false);
        c.does(action.clone());
        allow(&folder, true);
        assert_eq!((c.page().status, c.files()), (REFUSED, files), "{what}");
        assert!(shown(&c) == before, "{what}: {:?}", shown(&c));
        c.does(action.clone());
        // The search for what is missing was used up by the first try: it is shown again first.
        if shown(&c) == before {
            c.does(action);
        }
        assert!(shown(&c) != before, "{what}");
    }
}

/// The change waits until the job gives the notebook back, and is made then: two that have the same
/// book would undo each other.
#[test]
fn a_change_waits_for_the_job_that_has_the_notebook() {
    let (mut c, give_up) = before_each_change()[0].1();
    c.waits_with_the_keys(NbkAction::Refresh);
    let files = c.files();
    c.app.tap(give_up);
    // As long as it would take to open the notebook a second time, and to write.
    let end = Instant::now() + Duration::from_secs(4);
    while Instant::now() < end {
        c.step();
        assert!(c.files() == files && c.lost().is_empty() && !c.app.st.keys.nbk.doing.is_empty());
        std::thread::sleep(Duration::from_millis(20));
    }
    c.server.holds(None);
    c.until("both are done", Case::still);
    assert_eq!((c.waits().len(), c.lost().len()), (0, 1));
}

/// A job has the notebook out and waits for its server, and the change waits for the job.
#[test]
fn a_lock_or_an_erase_ends_a_change_that_waits_for_a_job() {
    for (what, make) in before_each_change() {
        for erase in [false, true] {
            let (mut c, action) = make();
            let open = c.waits_with_the_keys(NbkAction::Refresh);
            let files = c.files();
            c.app.tap(action);
            assert_eq!(c.app.st.keys.nbk.doing.len(), 1, "{what}");
            if erase { c.erases() } else { c.leaves() }
            c.until("nobody has the keys but the job", |_| open.strong_count() <= 1);
            c.server.holds(None);
            c.quiet();
            assert_eq!(c.files(), if erase { BTreeMap::new() } else { files }, "{what}, erase: {erase}");
        }
    }
}

/// A step and a card that were final are not there any more. Exactly these are let go, and then the
/// card is one that is gone, until the owner saw that too.
#[test]
fn what_a_whole_search_lacks_is_let_go_only_as_it_was_shown() {
    let mut c = found();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.does(NbkAction::Refresh);
    assert_eq!(c.page().missing, NbkMissing::default());
    c.server.lacks(&card);
    c.does(NbkAction::SearchAgain(0));
    let NbkMissing { steps, cards, text, title, step_lines, ask_title, ask_text, can_let_go: true } = c.page().missing.clone() else { panic!() };
    assert_eq!((title.as_str(), ask_title.as_str()), ("Not found in a full search", "Let these go?"));
    assert!(ask_text.starts_with("Ask another server first") && ask_text.contains("new contact card"));
    assert_eq!(step_lines, [NbkMissingStep { id: id(&card), line: "Your contact card".into(), paid: vec![] }]);
    assert_eq!((&steps, cards.len(), cards[0].name.as_str()), (&vec![id(&card)], 1, "Mia"));
    assert!(text.contains("new contact card"));
    let keys = vec![cards[0].key.clone()];
    for (steps, keys) in [(steps.clone(), vec![]), (vec![], keys.clone()), (vec!["ab".repeat(32)], keys.clone())] {
        c.app.tap(NbkAction::LetGoMissing(steps, keys));
        assert!(c.still(), "that is not what the page shows, so nothing starts");
        assert_eq!(c.page().missing.steps.len(), 1);
    }
    c.app.tap(NbkAction::LetGoMissing(steps.clone(), keys.clone()));
    c.app.tap(NbkAction::LetGoMissing(steps, keys.clone()));
    c.until("they are let go", Case::still);
    assert_eq!(c.page().missing, NbkMissing::default());

    let gone: Vec<_> = c.page().gone_cards.iter().map(|card| (card.key.clone(), card.name.clone())).collect();
    assert_eq!(gone, [(keys[0].clone(), "Mia".to_string())]);
    assert_eq!(c.page().gone_cards_title, "Contact cards not on the chain");
    c.does(NbkAction::ToldOfCards(vec!["ab".repeat(32)]));
    assert_eq!(c.page().gone_cards.len(), 1);
    c.does(NbkAction::ToldOfCards(keys));
    assert!(c.page().gone_cards.is_empty() && c.page().gone_cards_text.is_empty() && c.page().gone_cards_title.is_empty());
}

/// What it was is known from the scan before, through every look that lacks it, until a lock: the
/// files have only its id.
#[test]
fn a_missing_step_is_named_as_long_as_the_app_knows_it() {
    let mut c = found();
    let note = own_note(&c.server);
    c.server.has(note.clone(), Some(101));
    c.does(NbkAction::Refresh);
    c.server.lacks(&note);
    c.does(NbkAction::Refresh);
    let step = |line: &str| [NbkMissingStep { id: id(&note), line: line.into(), paid: vec![] }];
    for _ in 0..2 {
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.page().missing.steps, [id(&note)]);
        assert_eq!(c.page().missing.step_lines, step("Private note to yourself"));
    }
    c.leaves();
    assert_eq!(c.page().missing, NbkMissing::default());
    c.comes_back();
    c.unlocks();
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.page().missing.step_lines, step(""), "only the id is left");
}

/// A search that finds nothing is not enough: the server has to show that it does not have it. A node
/// whose own search was stopped does not list what is in its chain.
#[test]
fn what_a_search_does_not_find_is_let_go_only_if_the_server_lacks_it() {
    let mut c = found();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.does(NbkAction::Refresh);
    c.server.hides(Some(&card));
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.page().status, NbkStatus::NeedsOwner, "it is missed");
    assert_eq!(c.page().missing, NbkMissing::default(), "the server has it");
    c.server.lacks(&card);
    c.server.is_blind(true);
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.page().missing, NbkMissing::default(), "it cannot say");
    c.server.is_blind(false);
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.page().missing.steps, [id(&card)]);
}

/// It says of a coin that was spent later that nobody spent it, and of what came later that it is not
/// there. That stays so when it is asked again: its own result is then the last one.
#[test]
fn a_server_that_is_behind_shows_nothing_as_absent() {
    let mut c = found();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.does(NbkAction::Refresh);
    c.server.ends_at(Some(100));
    for _ in 0..2 {
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.page().status, NbkStatus::NeedsOwner, "it is missed");
        assert_eq!(c.page().missing, NbkMissing::default());
    }
    // It has all blocks, and the card is in none of them.
    c.server.lacks(&card);
    c.server.ends_at(Some(101));
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.page().missing.steps, [id(&card)]);

    // The same for a note that was sent, and that no server had since the unlock.
    drop(c);
    let mut c = found();
    let signed = c.has_signed();
    let unsure = [(id(&signed), false, NbkGiveUp::NotOffered)];
    c.server.has(payment_to(0, 3), Some(106));
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::Offered)]);
    c.server.has(signed.clone(), Some(107));
    c.server.ends_at(Some(105));
    for _ in 0..2 {
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.waits(), unsure);
    }
    c.server.lacks(&signed);
    c.server.ends_at(Some(106));
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::Offered)]);
}

/// Neither a chain that is much too long nor a block that is much too high shuts the way out for
/// good.
#[test]
fn a_height_that_was_much_too_high_does_not_stay() {
    let mut c = found();
    let signed = c.has_signed();
    let (offered, unsure) = ([(id(&signed), false, NbkGiveUp::Offered)], [(id(&signed), false, NbkGiveUp::NotOffered)]);
    c.server.ends_at(Some(9_000_000));
    c.does(NbkAction::SearchAgain(0));
    c.server.ends_at(None);
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), offered, "it only said so");

    // A payment in such a block, and then the right one.
    c.server.has(payment_to(0, 3), Some(9_000_000));
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.waits(), unsure);
    c.server.has(payment_to(0, 3), Some(106));
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.waits(), offered);

    // One that never was: after a whole search and the next unlock.
    c.server.has(payment_to(0, 5), Some(9_000_000));
    c.does(NbkAction::SearchAgain(0));
    c.server.lacks(&payment_to(0, 5));
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.waits(), unsure);
    c.leaves();
    c.comes_back();
    c.unlocks();
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), offered);
}

/// The book has the hash of a card and not which transaction carries it: nobody can be asked for it,
/// so nothing is let go.
#[test]
fn a_card_without_a_known_carrier_is_not_let_go() {
    let mut c = opened();
    let card = own_card(&c.server, RecordAs::Hash);
    c.server.has(card.clone(), Some(101));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    assert!(c.asks_for_a_name(), "so the list of cards does not have it");
    c.server.lacks(&card);
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.page().status, NbkStatus::NeedsOwner, "it is missed");
    assert_eq!(c.page().missing, NbkMissing::default());
}

/// The server that the app comes with is nobody's choice: it lets nothing go.
#[test]
fn only_a_server_of_the_owner_says_that_something_is_missing() {
    let mut c = found();
    let note = own_note(&c.server);
    c.server.has(note.clone(), Some(101));
    c.does(NbkAction::Refresh);
    c.server.lacks(&note);
    for chosen in [false, true] {
        let net = open_client(&c.server.url, Network::Regtest, None).unwrap();
        let watch = |_: &[&Notebook]| Ok(());
        let open = c.open();
        let mut end = End { poster: c.app.st.poster.clone(), id: open.id, job: Job::One { number: 0, whole: true }, list: None, waits: false };
        open.run(&Server_ { net: &net, watch: &watch, searches: &|| false, height: &|| Some(110), searched_whole: &|_| Ok(true), no_index: &|| None, own_node: false, chosen }, &mut end);
        drop((end, open));
        c.step();
        assert_eq!(!c.page().missing.steps.is_empty(), chosen);
    }
}

use super::super::super::nbk_work::Server as Server_;

impl Case {
    /// One look with the owner's node, which said of its own search that it went well or did not.
    pub(super) fn node_looks(&mut self, whole: bool, no_index: Option<NoIndex>, searched_whole: bool) {
        self.node_does(Job::One { number: 0, whole }, no_index, searched_whole);
    }

    pub(super) fn node_does(&mut self, job: Job, no_index: Option<NoIndex>, searched_whole: bool) {
        self.server_does(job, no_index, &|| Ok(searched_whole), true);
    }

    fn server_does(&mut self, job: Job, no_index: Option<NoIndex>, searched_whole: &dyn Fn() -> Result<bool, app_core::Error>, chosen: bool) {
        let net = open_client(&self.server.url, Network::Regtest, None).unwrap();
        let open = self.open();
        let height = || net.tip_height().ok();
        let server = Server_ {
            net: &net, watch: &|_| Ok(()), searches: &|| false, height: &height,
            searched_whole: &|_| searched_whole(), no_index: &|| no_index, own_node: chosen, chosen,
        };
        let mut end = End { poster: self.app.st.poster.clone(), id: open.id, job, list: None, waits: false };
        open.run(&server, &mut end);
        drop((end, open));
        self.step();
    }

    pub(super) fn locks_and_unlocks(&mut self) {
        self.leaves();
        self.comes_back();
        self.app.tap(NbkAction::Unlock);
        self.app.answer(key(PHRASE));
        self.until("open again", |c| !matches!(c.list().status, NbkStatus::NotReadable { .. }));
    }
}

const NO_INDEX: &str = "Turn on its transaction index (txindex=1), or use another server for this.";
const UNFINISHED: &str = "it is still building its transaction index.";

/// A final card is not found any more, and another note has its coin: the node has no word for either.
#[test]
fn a_node_without_an_index_says_why_nothing_can_be_let_go() {
    let mut c = found();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.does(NbkAction::Refresh);
    c.server.lacks(&card);
    let note = own_note(&c.server);
    c.server.has(note, Some(102));
    c.server.has_no_index(true);
    for (why, says) in [(NoIndex::Missing, NO_INDEX), (NoIndex::Unfinished, UNFINISHED)] {
        c.node_looks(true, Some(why), true);
        let NbkMissing { steps, cards, text, can_let_go, title, step_lines, ask_title, ask_text } = c.page().missing.clone();
        assert_eq!((&steps, cards.len(), can_let_go), (&vec![id(&card)], 1, false));
        assert_eq!((title.as_str(), ask_title + &ask_text), (text::MISSING_UNSURE_TITLE, String::new()), "nothing is asked");
        assert_eq!(step_lines[0].line, "Your contact card");
        assert!(text.contains(says) && text.contains("cannot say") && text.contains("whether they are gone"), "{text}");
        c.app.tap(NbkAction::LetGoMissing(steps, vec![cards[0].key.clone()]));
        assert!(c.still(), "it is not offered, so nothing starts");
        c.node_looks(false, Some(why), true);
        assert_eq!(c.page().missing.text, text, "a quick look says the same");
    }
    // It has one by now, or does not say: nothing is said to be missing in the node.
    c.node_looks(false, None, true);
    assert_eq!(c.page().missing, NbkMissing::default());
    c.node_looks(true, None, true);
    assert_eq!(c.page().missing, NbkMissing::default());
    // A node that is behind, or has the card, has another reason.
    c.server.ends_at(Some(100));
    c.node_looks(true, Some(NoIndex::Missing), true);
    assert_eq!(c.page().missing, NbkMissing::default());
    c.server.ends_at(None);
    c.server.has(card.clone(), Some(101));
    c.server.hides(Some(&card));
    c.node_looks(true, Some(NoIndex::Missing), true);
    assert_eq!(c.page().missing, NbkMissing::default());
    c.server.lacks(&card);
    c.node_looks(true, Some(NoIndex::Missing), true);
    assert!(!c.page().missing.text.is_empty() && !c.page().missing.can_let_go);

    // Another server, which has an index.
    c.server.has_no_index(false);
    c.does(NbkAction::SearchAgain(0));
    let missing = c.page().missing.clone();
    assert!(missing.can_let_go && missing.text == text::MISSING);
    c.does(NbkAction::LetGoMissing(missing.steps, vec![missing.cards[0].key.clone()]));
    assert_eq!(c.page().missing, NbkMissing::default());
}

/// The payment that it uses is gone too, so no coin shows anything.
#[test]
fn a_node_without_an_index_says_why_nothing_can_be_given_up() {
    let mut c = found();
    let signed = c.has_signed();
    let text = |c: &Case| c.page().waiting[0].text.clone();
    c.server.lacks(&payment(0));
    c.server.has_no_index(true);
    for (why, says) in [(NoIndex::Missing, NO_INDEX), (NoIndex::Unfinished, UNFINISHED)] {
        c.node_looks(false, Some(why), true);
        assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::NotOffered)]);
        assert!(text(&c).starts_with("It is not known whether this was sent. Your node cannot say") && text(&c).contains(says) && text(&c).contains("whether this is gone"), "{}", text(&c));
    }
    c.node_looks(false, None, true);
    assert_eq!(text(&c), "It is not known whether this was sent.");
    // Behind: more than an index is missing.
    c.server.ends_at(Some(99));
    c.node_looks(false, Some(NoIndex::Missing), true);
    assert_eq!(text(&c), "It is not known whether this was sent.");
    c.server.ends_at(None);
    // The coin is there and nobody spent it: that shows it without an index.
    c.server.has(payment(0), Some(100));
    c.node_looks(false, Some(NoIndex::Missing), true);
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::Offered)]);
    c.server.lacks(&payment(0));
    c.node_looks(false, Some(NoIndex::Missing), true);
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::NotOffered)]);
    // Another server, which has an index.
    c.server.has_no_index(false);
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::Offered)]);
}

/// Quick looks, whole searches and locks all miss the step: its coin still shows that it is not there,
/// also in a node without an index.
#[test]
fn the_coins_of_a_missed_step_are_kept_for_the_server_that_can_show_it() {
    let mut c = found();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.does(NbkAction::Refresh);
    c.server.lacks(&card);
    c.server.has_no_index(true);
    for _ in 0..2 {
        c.does(NbkAction::Refresh);
        c.locks_and_unlocks();
        c.node_looks(true, Some(NoIndex::Missing), true);
        let missing = c.page().missing.clone();
        assert!(missing.steps == [id(&card)] && missing.can_let_go, "{missing:?}");
    }
}

/// The answer to the node's own search was lost, so somebody can have stopped it: what is not found is
/// only not found.
#[test]
fn a_search_that_nobody_saw_end_shows_nothing_as_gone() {
    let mut c = found();
    c.adds_bitcoin();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    let paid: Vec<_> = (3..=21).step_by(2).map(|index| payment_to(0, index)).collect();
    paid.iter().for_each(|tx| c.server.has(tx.clone(), None));
    c.does(NbkAction::SearchAgain(0));
    paid.iter().chain([&card]).for_each(|tx| c.server.lacks(tx));
    for seen in [false, true] {
        c.node_looks(true, None, seen);
        assert_eq!(c.page().status, NbkStatus::NeedsOwner, "the card is missed");
        let NbkMissing { steps, cards, text, can_let_go, .. } = c.page().missing.clone();
        assert_eq!((&steps, cards.len(), can_let_go), (&vec![id(&card)], 1, seen));
        assert_eq!(text, if seen { text::MISSING } else { text::MISSING_UNSEEN_END });
        if !seen {
            c.until("the address", Case::still);
            c.app.tap(NbkAction::LetGoMissing(steps, vec![cards[0].key.clone()]));
            assert!(c.still(), "it is not offered, so nothing starts");
            c.node_looks(false, None, seen);
            assert_eq!(c.page().missing.text, text, "a quick look says the same");
            // It has the card all the same: nothing is said to be missing.
            c.server.has(card.clone(), Some(101));
            c.server.hides(Some(&card));
            c.node_looks(true, None, seen);
            assert_eq!(c.page().missing, NbkMissing::default());
            c.server.lacks(&card);
            // An index would not help either, so it is not what is said.
            c.server.has_no_index(true);
            c.node_looks(true, Some(NoIndex::Missing), seen);
            assert_eq!(c.page().missing.text, text);
            c.server.has_no_index(false);
        }
        c.until("the address", Case::still);
        assert_eq!(c.adding().state == NbkAddress::ShownAgain, seen);
    }
}

/// That the node could not be asked for it now is not that nobody saw the end: then trying again helps.
#[test]
fn a_failed_question_about_the_search_is_no_unseen_end() {
    let mut c = found();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.does(NbkAction::Refresh);
    c.server.lacks(&card);
    let job = Job::One { number: 0, whole: true };
    c.server_does(job, None, &|| Err(app_core::Error::Transport("no".into())), true);
    assert_eq!((c.page().status, &c.page().missing), (NbkStatus::ServerUnreachable { own_node: true }, &NbkMissing::default()));
    c.node_looks(true, None, false);
    assert_eq!(c.page().missing.text, text::MISSING_UNSEEN_END);
}

/// Another device can have used the number, and the node's search ended before it came to that. The
/// notebook is made, says so, and is searched whole with each unlock, until a search was seen to end.
#[test]
fn a_notebook_whose_search_nobody_saw_end_is_searched_again() {
    let says_so = |c: &Case| c.says_not_all(true);
    let looks = |c: &mut Case, seen| c.node_does(Job::One { number: 1, whole: false }, None, seen);
    for seen in [true, false] {
        let mut c = found();
        c.open().says_name("Garden".into());
        c.node_does(Job::Create, None, seen);
        assert_eq!(c.names()[1], (1, "Garden"));
        c.app.tap(NbkAction::Open(1));
        assert_eq!((says_so(&c), c.page().status), (!seen, NbkStatus::UpToDate));
        // Theirs, past the next addresses, where a quick look does not ask.
        c.server.has(payment_to(1, 9), Some(105));
        looks(&mut c, seen);
        assert_eq!(c.page().sats, Some(0));
        c.locks_and_unlocks();
        looks(&mut c, seen);
        assert_eq!((c.page().sats, says_so(&c)), (Some(if seen { 0 } else { 24_300 }), !seen));
        // Another server says it for good.
        c.does(NbkAction::SearchAgain(1));
        assert_eq!((c.page().sats, says_so(&c)), (Some(24_300), false));
        c.server.has(payment_to(1, 17), Some(106));
        c.locks_and_unlocks();
        looks(&mut c, false);
        assert_eq!((c.page().sats, says_so(&c)), (Some(24_300), false), "a quick look again");
    }
    // One that such a search found: more of it can be missing.
    let mut c = opened();
    c.node_does(Job::List, None, false);
    c.app.tap(NbkAction::Open(0));
    assert!(says_so(&c) && c.page().sats == Some(24_300));
    let net = open_client(&c.server.url, Network::Regtest, None).unwrap();
    let refusal = c.open().why_not_closed(&net, 0);
    assert_eq!(refusal, Some(app_core::notebook_send::Refusal::SearchFirst), "it is not closed after that search");
    c.does(NbkAction::SearchAgain(0));
    assert!(!says_so(&c));
}

impl Case {
    /// That some of the open notebook may be missing. `here`: because of the node that is set now.
    fn says_not_all(&self, here: bool) -> bool {
        assert!(!self.page().waits_for.contains(&text::search_end_not_seen(!here)));
        self.page().waits_for.contains(&text::search_end_not_seen(here))
    }

    /// Notebook 0, found with a search that nobody saw end.
    fn found_without_an_end() -> Case {
        let mut c = opened();
        c.node_does(Job::List, None, false);
        c.app.tap(NbkAction::Open(0));
        assert!(c.says_not_all(true));
        c
    }

    fn uses(&mut self, server: &Server) {
        self.app.st.node_urls.insert("regtest".into(), server.url.clone());
        self.until("open again", |c| c.list().status == NbkStatus::NotAsked);
    }
}

/// Only a whole search up to all blocks that were seen says that nothing else is missing. Which server
/// makes it does not matter: a notebook is also restored from any.
#[test]
fn a_server_that_is_behind_does_not_settle_a_search_that_nobody_saw_end() {
    for chosen in [false, true] {
        let mut c = Case::found_without_an_end();
        c.server.has(payment_to(0, 3), Some(107));
        c.node_looks(true, None, false);
        let looks = |c: &mut Case| c.server_does(Job::One { number: 0, whole: true }, None, &|| Ok(true), chosen);
        c.server.ends_at(Some(105));
        for _ in 0..2 {
            looks(&mut c);
            assert!(c.says_not_all(false), "of this server it is only known that it did not settle it");
            c.locks_and_unlocks();
            assert!(c.says_not_all(false));
        }
        c.server.ends_at(None);
        looks(&mut c);
        assert!(!c.says_not_all(false), "chosen: {chosen}");
        c.locks_and_unlocks();
        assert!(!c.says_not_all(false));
    }
}

/// A card that the book has is not found: then this search did not find all.
#[test]
fn a_search_that_lacks_a_card_does_not_settle_one_that_nobody_saw_end() {
    let mut c = Case::found_without_an_end();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.node_looks(true, None, false);
    c.server.lacks(&card);
    c.does(NbkAction::SearchAgain(0));
    assert!(c.says_not_all(false) && c.page().missing.can_let_go);
    c.server.has(card, Some(101));
    c.does(NbkAction::SearchAgain(0));
    assert!(!c.says_not_all(false));
}

/// After a change of the server nothing that was said of the one before is said of the next one.
#[test]
fn another_server_is_not_blamed_for_the_search_of_the_node_before() {
    let mut c = Case::found_without_an_end();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.node_looks(true, None, false);
    c.server.lacks(&card);
    c.node_looks(true, None, false);
    assert_eq!(c.page().missing.text, text::MISSING_UNSEEN_END);
    let next = Server::start();
    next.has(card, Some(101));
    let old = c.server.url.clone();
    c.uses(&next);
    let texts = |c: &Case| format!("{:?} {:?} {:?} {:?}", c.page().waits_for, c.page().missing, c.page().waiting, c.page().empty);
    assert!(c.says_not_all(false) && !texts(&c).contains("Your node") && !texts(&c).contains("for this."), "{}", texts(&c));
    next.broken.store(true, Ordering::SeqCst);
    c.does(NbkAction::Refresh);
    assert!(c.says_not_all(false), "it did not answer");
    next.broken.store(false, Ordering::SeqCst);
    c.does(NbkAction::Refresh);
    assert!(!c.says_not_all(false) && c.page().missing == NbkMissing::default());
    assert_ne!(old, next.url);
}

/// Without notes the page does not say that there are none, also after a lock, as long as it is not known.
#[test]
fn an_empty_notebook_says_that_not_everything_may_be_there() {
    let mut c = Case::found_without_an_end();
    let title = |c: &Case| c.page().empty.title.clone();
    assert_eq!((title(&c).as_str(), c.page().notes.len()), ("No notes found", 0));
    c.locks_and_unlocks();
    assert_eq!((title(&c).as_str(), c.page().status), ("No notes found", NbkStatus::NotAsked));
    assert_eq!(c.page().waits_for[0].notice.way_out, NbkWayOut::SearchAgain);
    c.does(NbkAction::Refresh);
    assert_eq!((title(&c).as_str(), c.says_not_all(false)), (text::NO_NOTES_YET, false));
    c.locks_and_unlocks();
    assert_eq!(c.page().empty, NbkNotice::default());
}

/// The same for the list, when that search found no notebook at all.
#[test]
fn an_empty_list_says_that_not_every_notebook_may_be_there() {
    for seen in [true, false] {
        let mut c = opened();
        c.server.lacks(&payment(0));
        c.node_does(Job::List, None, seen);
        let shown = |c: &Case| (c.list().status, c.list().empty_text.clone(), c.list().notice.clone());
        let (text, notice) = if seen { (text::NO_NOTEBOOKS_YET, NbkNotice::default()) } else { (text::NO_NOTEBOOKS_FOUND, text::notebooks_end_not_seen()) };
        assert_eq!(shown(&c), (NbkStatus::UpToDate, text.into(), notice));
        c.does(NbkAction::RefreshList);
        assert_eq!(shown(&c), (NbkStatus::UpToDate, text::NO_NOTEBOOKS_YET.into(), NbkNotice::default()), "another server");
        c.node_does(Job::List, None, seen);
        c.server.has(payment(0), Some(100));
        c.node_does(Job::List, None, false);
        assert_eq!((c.list().rows.len(), &c.list().notice), (1, &NbkNotice::default()));
    }
}

/// The search that is held for closing a notebook is the same one, so on such a node it never is enough.
#[test]
fn closing_after_a_search_that_nobody_saw_end_needs_another_server() {
    use app_core::notebook_send::Refusal;
    let mut c = found();
    let refusal = |c: &Case| c.open().why_not_closed(&open_client(&c.server.url, Network::Regtest, None).unwrap(), 0);
    for _ in 0..2 {
        c.node_looks(true, None, false);
        assert_eq!(refusal(&c), Some(Refusal::SearchFirst));
    }
    let said = crate::copy::notebooks_write::refused(&NbkRefused::SearchFirst, "").text;
    assert!(said.contains("see this again, use another server"), "{said}");
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(refusal(&c), None);
}

/// The server that the app comes with names a lower block for a payment. That opens no way out on a
/// server of the owner that is behind.
#[test]
fn only_a_server_of_the_owner_puts_the_highest_block_lower() {
    for chosen in [false, true] {
        let mut c = found();
        let signed = c.has_signed();
        c.server.has(payment_to(0, 3), Some(107));
        c.does(NbkAction::SearchAgain(0));
        c.server.has(payment_to(0, 3), Some(103));
        c.server_does(Job::One { number: 0, whole: true }, None, &|| Ok(true), chosen);
        c.server.lacks(&payment_to(0, 3));
        for _ in 0..2 {
            c.server.ends_at(Some(105));
            c.does(NbkAction::Refresh);
            // The last look, by a server of the owner, may put it lower.
            let give_up = if chosen { NbkGiveUp::Offered } else { NbkGiveUp::NotOffered };
            assert_eq!(c.waits(), [(id(&signed), false, give_up)], "chosen: {chosen}");
            c.locks_and_unlocks();
        }
    }
}

const MADE_UP: u64 = 1_000_000_000;

impl Case {
    /// The server that the app comes with looks at all of notebook 0.
    pub(super) fn others_look(&mut self) {
        self.server_does(Job::One { number: 0, whole: true }, None, &|| Ok(true), false);
    }

    /// Notebook 0 with something that the server lacks: a note that was not sent, or a card that was final.
    fn found_with_one_gone(card: bool) -> (Case, String) {
        let mut c = found();
        if !card {
            let signed = c.has_signed();
            return (c, id(&signed));
        }
        let tx = own_card(&c.server, RecordAs::Whole);
        c.server.has(tx.clone(), Some(101));
        c.does(NbkAction::Refresh);
        c.server.lacks(&tx);
        (c, id(&tx))
    }

    /// Whether that one can be given up or let go. It is searched whole for the second.
    fn offers(&self, gone: &str) -> bool {
        let missing = &self.page().missing;
        assert!(self.waits().iter().all(|(id, sent, _)| id == gone && !sent));
        self.waits().iter().any(|(_, _, give_up)| *give_up == NbkGiveUp::Offered) || (missing.can_let_go && missing.steps == [gone])
    }
}

/// The server that the app comes with names a payment in a block that no chain has, or makes the block of
/// a real one so high. That shuts the way out only as long as it is asked: not on a server of the owner,
/// with a quick look or a whole search, nor after a lock.
#[test]
fn a_made_up_block_ends_with_a_server_of_the_owner() {
    for (card, made_up, whole) in [(false, true, false), (false, false, false), (false, false, true), (true, true, true)] {
        let case = format!("card: {card}, made up: {made_up}, whole: {whole}");
        let (mut c, gone) = Case::found_with_one_gone(card);
        let looks = || if whole { NbkAction::SearchAgain(0) } else { NbkAction::Refresh };
        c.does(looks());
        assert!(c.offers(&gone), "{case}");
        let paid = if made_up { payment_to(0, 3) } else { payment(0) };
        c.server.has(paid.clone(), Some(MADE_UP));
        for _ in 0..2 {
            c.server.says_it_ends_at(Some(MADE_UP));
            c.others_look();
            c.server.says_it_ends_at(None);
            c.others_look();
            assert!(!c.offers(&gone), "{case}");
            c.locks_and_unlocks();
        }

        if made_up { c.server.lacks(&paid) } else { c.server.has(paid, Some(100)) }
        for _ in 0..2 {
            c.does(looks());
            assert!(c.offers(&gone), "{case}");
            c.locks_and_unlocks();
        }
        let book = std::fs::read_to_string(c.path("nbk-book")).unwrap();
        assert!(!book.contains(&MADE_UP.to_string()), "{case}");
        if !card {
            // The other server can give up too, once it says nothing like that any more.
            c.others_look();
            assert!(c.offers(&gone), "{case}");
        }
    }
}

/// Whatever other servers say later, a server of the owner that is behind shows nothing as gone: not
/// below a block that such a server named, and not a little below one that only another server named.
#[test]
fn a_made_up_block_does_not_hide_a_true_one() {
    // The payment that each made-up block is of (3: the true one), and its height. The last two are so that
    // the true one lies between them, and the upper one goes first.
    let (same, other, around) = (vec![(3, MADE_UP)], vec![(5, MADE_UP)], vec![(4, 106), (5, 106 + 2016)]);
    let cases = [
        (false, true, false, same.clone()), (true, true, true, other.clone()), (true, false, false, same.clone()), (false, false, true, other),
        (false, false, true, same), (false, false, true, around.clone()), (true, false, false, around),
    ];
    for (card, chosen, locks, made_up) in cases {
        let case = format!("card: {card}, chosen: {chosen}, locks: {locks}, made up: {made_up:?}");
        let (mut c, gone) = Case::found_with_one_gone(card);
        c.server.has(payment_to(0, 3), Some(107));
        c.server_does(Job::One { number: 0, whole: true }, None, &|| Ok(true), chosen);
        // It has the true one no more, and names one that is made up.
        c.server.lacks(&payment_to(0, 3));
        for (index, height) in &made_up {
            c.server.has(payment_to(0, *index), Some(*height));
        }
        c.server.says_it_ends_at(made_up.last().map(|(_, height)| *height));
        for _ in 0..2 {
            c.others_look();
            if locks { c.locks_and_unlocks() }
        }
        c.server.says_it_ends_at(None);
        made_up.iter().for_each(|(index, _)| c.server.lacks(&payment_to(0, *index)));
        for end in [105, 105, 106] {
            c.server.ends_at(Some(end));
            c.does(NbkAction::SearchAgain(0));
            assert!(!c.offers(&gone), "{case}");
            if locks { c.locks_and_unlocks() }
        }
        c.server.ends_at(Some(107));
        c.does(NbkAction::SearchAgain(0));
        assert!(c.offers(&gone), "{case}");
    }
}

/// The server that the app comes with names other blocks at each look, for a real payment and for many that
/// it made up. The book does not grow with that, and the true block that it named before still counts at a
/// server of the owner that is behind.
#[test]
fn a_server_that_names_other_blocks_at_each_look_does_not_fill_the_book() {
    let (mut c, gone) = Case::found_with_one_gone(false);
    c.server.has(payment_to(0, 3), Some(107));
    c.others_look();
    let made_up: Vec<_> = (0..30u32).map(|n| {
        let mut tx = payment_to(0, 3);
        tx.input[0].previous_output.vout = 1_000 + n;
        tx
    }).collect();
    let mut sizes = Vec::new();
    for look in 0..12 {
        // Below and above the true one, and no height twice.
        for (n, tx) in made_up.iter().enumerate() {
            let height = 1_000 + 100 * look + n as u64;
            c.server.has(tx.clone(), Some(if n == 0 { 106 } else { height }));
        }
        c.server.has(payment(0), Some(50_000 + look));
        c.server.says_it_ends_at(Some(60_000));
        c.others_look();
        let book = std::fs::read_to_string(c.path("nbk-book")).unwrap();
        let saved: serde_json::Value = serde_json::from_str(&book[book.find('\n').unwrap()..]).unwrap();
        sizes.push((saved["claims"].as_array().unwrap().len(), book.len()));
        if look % 4 == 3 { c.locks_and_unlocks() }
    }
    let bytes = sizes[6..].iter().map(|(_, bytes)| *bytes);
    assert!(sizes[6..].iter().all(|(claims, _)| *claims == 65), "{sizes:?}");
    assert!(bytes.clone().max().unwrap() - bytes.min().unwrap() < 100, "{sizes:?}");

    // A server of the owner has none of it, and is behind.
    c.server.says_it_ends_at(None);
    c.server.has(payment(0), Some(100));
    made_up.iter().chain([&payment_to(0, 3)]).for_each(|tx| c.server.lacks(tx));
    for _ in 0..2 {
        c.server.ends_at(Some(105));
        c.does(NbkAction::SearchAgain(0));
        assert!(!c.offers(&gone));
        c.locks_and_unlocks();
    }
    c.server.ends_at(Some(105 + 2016));
    c.does(NbkAction::SearchAgain(0));
    assert!(c.offers(&gone), "at the latest when the chain has grown so far");
}

/// Somebody else wrote the book meanwhile, with a claim about a payment whose block is known here as a
/// lower one. It counts from then on, also in what is written next.
#[test]
fn a_claim_in_a_book_that_was_read_again_counts() {
    let (mut c, gone) = Case::found_with_one_gone(false);
    c.server.has(payment_to(0, 3), Some(107));
    c.others_look();
    let theirs = std::fs::read(c.path("nbk-book")).unwrap();
    c.server.has(payment_to(0, 3), Some(103));
    c.does(NbkAction::SearchAgain(0));
    c.server.lacks(&payment_to(0, 3));
    c.server.ends_at(Some(105));
    c.does(NbkAction::SearchAgain(0));
    assert!(c.offers(&gone), "a server of the owner named the lower block");
    std::fs::write(c.path("nbk-book"), theirs).unwrap();
    // Something new, so that the book has to be written.
    c.server.has(payment_to(0, 4), Some(104));
    for _ in 0..2 {
        c.does(NbkAction::SearchAgain(0));
        assert!(!c.offers(&gone));
        c.locks_and_unlocks();
    }
    c.server.ends_at(Some(107));
    c.does(NbkAction::SearchAgain(0));
    assert!(c.offers(&gone));
}

/// The server that the app comes with names the block of the highest payment above the end of its own
/// chain. That block is not saved, and the one that was saved stays.
#[test]
fn a_block_above_the_end_of_a_chain_does_not_drop_the_saved_one() {
    let mut c = found();
    let signed = c.has_signed();
    let paid = payment_to(0, 3);
    c.server.has(paid.clone(), Some(107));
    c.does(NbkAction::SearchAgain(0));
    c.server.has(paid.clone(), Some(108));
    c.server.says_it_ends_at(Some(107));
    c.server_does(Job::One { number: 0, whole: true }, None, &|| Ok(true), false);
    c.server.says_it_ends_at(None);
    c.server.lacks(&paid);
    c.locks_and_unlocks();
    // The first look writes a scan without the payment: from then on only the book has its block.
    for _ in 0..3 {
        c.server.ends_at(Some(105));
        c.does(NbkAction::Refresh);
        assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::NotOffered)]);
        c.locks_and_unlocks();
    }
    c.server.ends_at(Some(107));
    c.does(NbkAction::Refresh);
    assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::Offered)], "the block above the end was not saved");
}

/// The page of a server that is behind is the same after a lock: the book has the highest block.
#[test]
fn a_server_that_is_behind_shows_nothing_as_absent_after_a_lock() {
    let mut c = found();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    c.does(NbkAction::Refresh);
    c.server.ends_at(Some(100));
    for _ in 0..3 {
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.page().missing, NbkMissing::default());
        c.locks_and_unlocks();
    }
    c.server.lacks(&card);
    c.server.ends_at(Some(101));
    c.does(NbkAction::SearchAgain(0));
    assert_eq!(c.page().missing.steps, [id(&card)]);

    // A note that was in a young block, which only its own place says, or a payment beside it.
    for only_the_place in [false, true] {
        drop(c);
        c = found();
        let signed = c.has_signed();
        if only_the_place {
            c.server.has(signed.clone(), Some(107));
            c.server.hides(Some(&signed));
        } else {
            c.server.has(payment_to(0, 3), Some(107));
        }
        c.does(NbkAction::SearchAgain(0));
        c.server.ends_at(Some(105));
        for look in 0..3 {
            c.does(NbkAction::SearchAgain(0));
            let had_it = only_the_place && look == 0; // since the unlock
            assert_eq!(c.waits(), [(id(&signed), had_it, NbkGiveUp::NotOffered)]);
            c.locks_and_unlocks();
        }
        c.server.lacks(&signed);
        c.server.ends_at(Some(107));
        c.does(NbkAction::Refresh);
        assert_eq!(c.waits(), [(id(&signed), false, NbkGiveUp::Offered)]);
    }
}

/// The app ends right after the book was written: the block is in that write, with the payment.
#[test]
fn the_highest_block_is_in_the_write_of_what_was_seen_in_it() {
    let mut c = found();
    let signed = c.has_signed();
    c.server.has(payment_to(0, 3), Some(107));
    let stop = AfterBook::stops();
    c.app.tap(NbkAction::Refresh);
    c.until("the book is written", |_| stop.is_there());
    c.leaves();
    drop(stop);
    c.quiet();
    c.comes_back();
    c.unlocks();
    for (ends, give_up) in [(105, NbkGiveUp::NotOffered), (107, NbkGiveUp::Offered)] {
        c.server.ends_at(Some(ends));
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.waits(), [(id(&signed), false, give_up)]);
    }
}

/// The same for a notebook that was just found: a server without its card shows nothing.
#[test]
fn a_found_notebook_has_its_highest_block_from_the_first_write() {
    let mut c = opened();
    let card = own_card(&c.server, RecordAs::Whole);
    c.server.has(card.clone(), Some(101));
    let stop = AfterBook::stops();
    c.app.tap(NbkAction::RefreshList);
    c.until("the book is written", |_| stop.is_there());
    c.leaves();
    drop(stop);
    c.quiet();
    c.comes_back();
    c.unlocks();
    c.app.tap(NbkAction::Open(0));
    c.server.lacks(&card);
    for (ends, missing) in [(100, vec![]), (101, vec![id(&card)])] {
        c.server.ends_at(Some(ends));
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.page().missing.steps, missing);
    }
}

/// After a reorganisation the payment is in a lower block, or in none: then the way out is open again
/// as soon as the new chain is as long as the old one was, also after a lock.
#[test]
fn a_reorganisation_does_not_shut_the_way_out() {
    for lower in [Some(103), None] {
        let mut c = found();
        let signed = c.has_signed();
        let (offered, unsure) = ([(id(&signed), false, NbkGiveUp::Offered)], [(id(&signed), false, NbkGiveUp::NotOffered)]);
        c.server.has(payment_to(0, 3), Some(107));
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.waits(), offered);
        match lower {
            Some(height) => c.server.has(payment_to(0, 3), Some(height)),
            None => c.server.lacks(&payment_to(0, 3)),
        }
        c.locks_and_unlocks();
        c.server.ends_at(Some(105));
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.waits(), if lower.is_some() { offered.clone() } else { unsure });
        c.locks_and_unlocks();
        c.server.ends_at(Some(if lower.is_some() { 105 } else { 107 }));
        c.does(NbkAction::SearchAgain(0));
        assert_eq!(c.waits(), offered, "{lower:?}");
    }
}

/// The chain has only the hash of the card, so its name is not known.
#[test]
fn the_name_of_the_card_is_asked_for_and_used_once() {
    let mut c = opened();
    let card = own_card(&c.server, RecordAs::Hash);
    c.server.has(card, Some(101));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    let asks = Case::asks_for_a_name;
    assert!(asks(&c), "{:?}", c.page().waits_for);
    let asked = c.server.asked();
    c.does(NbkAction::NameCard("  ".into()));
    assert_eq!(c.server.asked(), asked, "an empty name asks nobody");
    c.does(NbkAction::NameCard("Bea".into()));
    assert!(asks(&c), "another name");
    c.does(NbkAction::NameCard("Mia".into()));
    assert!(!asks(&c), "{:?}", c.page().waits_for);
    let asked = c.server.asked();
    c.does(NbkAction::NameCard("Mia".into()));
    assert_eq!(c.server.asked(), asked, "nobody asks for it any more");
}

#[test]
fn a_note_has_the_time_of_its_block_also_from_the_disk() {
    let mut c = found();
    let note = own_note(&c.server);
    c.server.has(note.clone(), None);
    c.does(NbkAction::Refresh);
    assert_eq!(c.page().notes[0].block_time, None, "it waits");
    c.server.has(note, Some(105));
    c.does(NbkAction::Refresh);
    assert_eq!(c.page().notes[0].block_time, Some(time_of(105)));
    c.leaves();
    assert_eq!((c.page().status, c.page().notes[0].block_time), (LOCKED, Some(time_of(105))));
    c.comes_back();
    c.unlocks();
    assert_eq!(c.page().notes[0].block_time, Some(time_of(105)));
}

/// A wallet whose newest card has only its hash in the chain: its page asks for the name.
fn asks_for_the_name() -> Case {
    let mut c = opened();
    let card = own_card(&c.server, RecordAs::Hash);
    c.server.has(card, Some(101));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    assert!(c.asks_for_a_name());
    c
}

impl Case {
    fn asks_for_a_name(&self) -> bool {
        self.page().waits_for.iter().any(|w| w.why == NbkWhy::CardNameNeeded)
    }
}

/// The page to record a card stands over the own card or its settings, so back from it is not the page that asks
/// for the name. Its button opens the notebook.
#[test]
fn the_button_for_the_name_on_the_page_of_a_card_leads_to_where_it_is_asked() {
    let mut c = asks_for_the_name();
    c.does(NbkAction::OwnCard);
    c.app.tap(NbkAction::RecordCard(NbkWhichCard::Next, NbkCardForm::Hash));
    c.app.tap(NbkAction::CardName("Mia".into()));
    c.does(NbkAction::ReviewCard);
    let page = &c.app.st.view.nbk_record_card;
    assert_eq!((c.app.st.view.ui.screen, page.refused_notice.way_out), (crate::Route::NbkRecordCard, crate::view::NbkWayOut::NameCard), "{page:?}");
    c.app.tap(NbkAction::Open(0));
    assert!(c.app.st.view.ui.screen == crate::Route::NbkNotebook && c.asks_for_a_name());
    assert!(c.app.st.view.nbk_record_card.card_name.is_empty(), "the page is gone");
    c.does(NbkAction::NameCard("Mia".into()));
    assert!(!c.asks_for_a_name());
}

/// The name is asked for once. What came in between is not the owner's to type again.
#[cfg(unix)]
#[test]
fn a_typed_name_stays_until_it_was_used() {
    // The disk refuses.
    let mut c = asks_for_the_name();
    let folder = c.app.st.data_dir.join("nbk-local");
    allow(&folder, false);
    c.does(NbkAction::NameCard("Mia".into()));
    allow(&folder, true);
    assert_eq!(c.page().status, REFUSED);
    c.does(NbkAction::Refresh);
    assert!(!c.asks_for_a_name() && c.page().status == NbkStatus::UpToDate, "{:?}", c.page().waits_for);

    // Somebody else writes the book, after the job did and before the card is written.
    drop(c);
    let mut c = asks_for_the_name();
    let book = c.path("nbk-book");
    let older = std::fs::read(&book).unwrap();
    c.adds_bitcoin();
    c.app.tap(NbkAction::Open(0));
    assert_ne!(std::fs::read(&book).unwrap(), older);
    let stop = AfterBook::stops();
    c.app.tap(NbkAction::NameCard("Mia".into()));
    c.until("the book is written", |_| stop.is_there());
    std::fs::write(&book, older).unwrap();
    drop(stop);
    c.until("all is done", Case::still);
    assert!(!c.asks_for_a_name() && c.page().status == NbkStatus::UpToDate, "{:?}", c.page().waits_for);
}

/// How often notebook 0 is looked at while `work` runs.
fn looks_during(c: &mut Case, work: impl FnOnce(&mut Case)) -> usize {
    let path = format!("/address/{}", paid_address().address);
    let before = c.server.asked_for(&path);
    work(c);
    c.quiet();
    c.until("all is done", Case::still);
    c.quiet();
    c.server.asked_for(&path) - before
}

/// The job is past the name when another one is typed: it runs once more, and with that one.
#[test]
fn a_name_that_is_typed_while_a_job_runs_is_used() {
    let mut c = asks_for_the_name();
    let looks = looks_during(&mut c, |c| {
        c.waits_with_the_keys(NbkAction::NameCard("Bea".into()));
        c.app.tap(NbkAction::NameCard("Mia".into()));
        c.app.tap(NbkAction::NameCard("Mia".into()));
        c.server.holds(None);
    });
    assert!(!c.asks_for_a_name(), "{:?}", c.page().waits_for);
    assert_eq!(looks, 2, "once more, and not again and again");

    // Not after a lock or an erase.
    drop(c);
    for erase in [false, true] {
        let mut c = asks_for_the_name();
        c.waits_with_the_keys(NbkAction::NameCard("Bea".into()));
        c.app.tap(NbkAction::NameCard("Mia".into()));
        assert_eq!(c.app.st.keys.nbk.again.len(), 1);
        if erase { c.erases() } else { c.leaves() }
        assert!(c.app.st.keys.nbk.again.is_empty());
        let looks = looks_during(&mut c, |c| c.server.holds(None));
        assert_eq!(looks, 0, "erase: {erase}");
        if !erase {
            c.comes_back();
            c.unlocks();
            assert_eq!(looks_during(&mut c, |_| {}), 0);
        }
    }
}

/// A change of the book is followed by a look, also if one is on its way. A plain second tap is not.
#[test]
fn a_change_while_a_job_waits_is_followed_by_one_more_look() {
    let (mut c, give_up) = before_each_change()[0].1();
    let looks = looks_during(&mut c, |c| {
        let free = c.takes_the_lane();
        c.app.tap(NbkAction::Refresh);
        c.app.tap(NbkAction::Refresh);
        assert!(c.app.st.keys.nbk.again.is_empty());
        c.app.tap(give_up);
        c.until("it is given up", |c| c.app.st.keys.nbk.doing.is_empty());
        assert_eq!((c.lost().len(), c.app.st.keys.nbk.again.len()), (1, 1));
        free.store(true, Ordering::SeqCst);
    });
    assert_eq!(looks, 2);

    // A job that waits for the owner's node comes again by itself, so not twice.
    let job = Job::One { number: 0, whole: false };
    let nbk = &mut c.app.st.keys.nbk;
    (nbk.busy.insert(job), nbk.again.insert(job));
    let open = nbk.open.as_ref().unwrap().0.id;
    c.app.st.notebooks_said(open, News::Waits(job));
    let nbk = &c.app.st.keys.nbk;
    assert!(nbk.again.is_empty() && nbk.busy.is_empty() && nbk.waiting.contains_key(&job));
}

// --- the key ---

/// Somebody has the vault while they write, and a lock does not wait for that. The keys go when the
/// write ends, although a job still has the notebooks in hand.
#[test]
fn a_lock_during_a_write_leaves_no_key() {
    let archive: fn() -> (Case, NbkAction) = || (found(), NbkAction::Archive(0, true));
    for (what, make) in [("the list", archive), ("the book", before_each_change()[0].1)] {
        let (mut c, action) = make();
        let open = c.open();
        assert_eq!(open.kept(), Some(1));
        let files = c.files();
        let disk = hold_disk();
        c.app.tap(action);
        c.until("it waits for the disk", |_| open.waits_for_the_disk());
        c.leaves();
        assert_eq!(open.kept(), None, "{what}: the lock waited");
        drop(disk);
        c.until("the write ends, and no key is left", |_| open.kept() == Some(0));
        c.quiet();
        assert!(c.files() == files, "{what}");
    }
}

/// The key was asked for, and the action comes before the files are read. The page it was on is gone,
/// so nothing of it happens, and the notebooks open as always.
#[test]
fn an_action_right_after_the_unlock_does_nothing() {
    let create: fn() -> (Case, NbkAction) = || (found(), NbkAction::Create("Garden".into()));
    let name: fn() -> (Case, NbkAction) = || (asks_for_the_name(), NbkAction::NameCard("Mia".into()));
    for (what, make) in before_each_change().into_iter().chain([("create", create), ("name", name)]) {
        let (mut c, action) = make();
        let (mut before, rows, asks) = (shown(&c), c.list().rows.len(), c.asks_for_a_name());
        // What a missing step was is not known after a lock.
        before.3.step_lines.iter_mut().for_each(|step| *step = NbkMissingStep { id: step.id.clone(), ..Default::default() });
        c.leaves();
        c.comes_back();
        let (files, asked) = (c.files(), c.server.asked());
        // It keeps the files closed until the action was there.
        let disk = hold_disk();
        c.app.tap(action);
        assert_eq!(c.app.asked(), 1, "{what}: one prompt");
        c.app.answer(key(PHRASE));
        assert_eq!(c.list().status, NbkStatus::NotReadable { why: NbkNotReadable::Opening }, "{what}");
        let nbk = &c.app.st.keys.nbk;
        assert!(nbk.wanted.is_empty() && c.still(), "{what}");
        drop(disk);
        c.until("open", |c| c.list().status == NbkStatus::NotAsked);
        c.quiet();
        assert_eq!((c.server.asked(), c.app.asked()), (asked, 1), "{what}");
        assert!(c.files() == files, "{what}");
        c.does(NbkAction::SearchAgain(0));
        assert!(shown(&c) == before && c.asks_for_a_name() == asks, "{what}: {:?}", c.page());
        assert_eq!(c.list().rows.len(), rows, "{what}");
    }
}
