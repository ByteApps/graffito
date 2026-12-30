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
        nbk.busy.is_empty() && nbk.doing.is_empty()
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

fn id(tx: &bitcoin::Transaction) -> String {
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
    let NbkMissing { steps, cards, text } = c.page().missing.clone();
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
    c.does(NbkAction::ToldOfCards(vec!["ab".repeat(32)]));
    assert_eq!(c.page().gone_cards.len(), 1);
    c.does(NbkAction::ToldOfCards(keys));
    assert!(c.page().gone_cards.is_empty() && c.page().gone_cards_text.is_empty());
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
        open.run(&Server_ { net: &net, watch: &watch, own_node: false, chosen }, &mut end);
        drop((end, open));
        c.step();
        assert_eq!(!c.page().missing.steps.is_empty(), chosen);
    }
}

use super::super::super::nbk_work::Server as Server_;

/// The chain has only the hash of the card, so its name is not known.
#[test]
fn the_name_of_the_card_is_asked_for_and_used_once() {
    let mut c = opened();
    let card = own_card(&c.server, RecordAs::Hash);
    c.server.has(card, Some(101));
    c.does(NbkAction::RefreshList);
    c.app.tap(NbkAction::Open(0));
    let asks = |c: &Case| c.page().waits_for.iter().any(|w| w.why == NbkWhy::CardNameNeeded);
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
