//! Contacts opened from Settings (`SettingsAction::OpenContacts`,
//! `ui.pick_mode` = "manage"): the list is edited there and nothing in it
//! picks a recipient or a destination. Every step is the action a client
//! sends, back included; nothing touches the network.

use super::money_text_tests::{end_scan, end_spending_scan_of, end_wallet_scan_over, fail_spending_scan, pass_spending_scan};
use super::*;
use crate::scan::Outcome;
use crate::{
    Action, ComposeAction, ContactsAction, Effect, HomeAction, ModalsAction, NotebooksAction, Route, ScanPurpose, SettingsAction,
    ShellTab, TestHost, UiAction,
};
use app_core::notes_core::bundle::Identity;
use app_core::notes_core::pq::{export_public, MlKemAlg, MlKemKeypair};
use app_core::notes_core::Network;
use std::collections::HashMap;
use std::sync::Arc;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

/// A throwaway regtest address.
fn address(seed: u8) -> String {
    Identity::from_app_seed(&[seed; 32]).unwrap().address(Network::Regtest)
}

fn key_armor() -> String {
    export_public(MlKemAlg::MlKem768, &MlKemKeypair::from_seed(MlKemAlg::MlKem768, &[7u8; 64]).ek())
}

struct App {
    st: State,
}

impl App {
    /// The notebook list, no notebook opened yet.
    fn list() -> App {
        static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let mut st =
            State::stub(Arc::new(TestHost::new()), Network::Regtest, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new());
        st.data_dir = std::env::temp_dir().join(format!(
            "graffito-contacts-manage-{}-{}",
            std::process::id(),
            DIRS.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&st.data_dir);
        std::fs::create_dir_all(&st.data_dir).unwrap();
        let mut app = App { st };
        app.send(UiAction::OpenNotebooks);
        app
    }

    /// The same with a notebook open.
    fn notebook() -> App {
        let mut app = App::list();
        app.st.activate(ABANDON, false).expect("activate");
        app
    }

    fn send(&mut self, a: impl Into<Action>) {
        match a.into() {
            Action::Ui(UiAction::NavBack) => {
                assert!(self.st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}), "back was not handled");
            }
            Action::Ui(a) => self.st.dispatch_ui(a),
            Action::Settings(a) => self.st.dispatch_settings(a),
            Action::Contacts(a) => self.st.dispatch_contacts(a),
            Action::Modals(a) => self.st.dispatch_modals(a),
            Action::Home(a) => self.st.dispatch_home(a),
            Action::Compose(a) => self.st.dispatch_compose(a),
            Action::Notebooks(a) => self.st.dispatch_notebooks(a),
            _ => panic!("not an action of these tests"),
        }
        for Effect::Invoke(a) in std::mem::take(&mut self.st.effects) {
            self.send(a);
        }
    }

    /// Settings, then its Contacts row.
    fn manage(&mut self) {
        self.send(NotebooksAction::SettingsOpen);
        self.send(SettingsAction::OpenContacts);
        self.assert_managing();
    }

    fn pick(&mut self, a: &str) {
        self.send(ContactsAction::PickContact(a.into()));
    }

    /// The camera: the overlay, then what a decoded frame hands the shell.
    fn scan(&mut self, a: &str) {
        self.send(ContactsAction::ContactScan);
        assert_eq!(self.st.view.modals.scan_purpose, Some(ScanPurpose::Contact));
        Outcome::Contact(a.into()).apply(&mut self.st);
        for Effect::Invoke(a) in std::mem::take(&mut self.st.effects) {
            self.send(a);
        }
    }

    /// A contact saved the way it is saved here.
    fn save(&mut self, a: &str, name: &str) {
        self.pick(a);
        assert_eq!(self.st.view.ui.rename_address, a);
        self.send(ModalsAction::SaveRename(name.into()));
    }

    fn assert_managing(&self) {
        assert_eq!(self.st.view.ui.screen, Route::Contacts);
        assert_eq!(self.st.view.ui.pick_mode, "manage");
    }

    /// (address, name) of the rows on screen.
    fn rows(&self) -> Vec<(String, String)> {
        self.st.view.ui.contacts.iter().map(|c| (c.address.clone(), c.name.clone())).collect()
    }

    /// Everything a pick would change.
    fn picked(&self) -> impl PartialEq + std::fmt::Debug {
        let ui = &self.st.view.ui;
        (
            self.st.to_address.clone(),
            self.st.to_addresses_extra.clone(),
            ui.to_label.clone(),
            ui.directed,
            ui.compose_return,
            ui.sweep_dest.clone(),
            self.st.view.sweep.sweep_to_label.clone(),
            self.st.view.compose.compose_text.clone(),
        )
    }
}

/// The rule itself, for one input, over a draft with two recipients and a
/// destination of "send all" that were there before.
fn never_picks(input: fn(&mut App, &str)) {
    let (saved, new) = (address(4), address(2)); // address 4: saved by the picker below
    let mut app = App::notebook();
    app.send(SettingsAction::SweepOpen);
    app.pick(&address(5));
    app.send(HomeAction::ComposeOpen);
    app.pick(&address(3));
    app.send(ComposeAction::AddRecipientOpen);
    app.pick(&address(4));
    app.st.view.compose.compose_text = "draft".into();
    app.manage();
    assert!(app.rows().iter().any(|(a, _)| *a == saved));
    let before = app.picked();
    for a in [saved.as_str(), new.as_str(), "self", "", "bc1qnotanaddress"] {
        input(&mut app, a);
        app.assert_managing();
        assert_eq!(app.picked(), before, "{a:?} picked something");
        let valid = a == saved || a == new;
        assert_eq!(app.st.view.ui.rename_address, if valid { a } else { "" }, "the editor");
        assert_eq!(app.st.view.ui.status.is_empty(), a != "bc1qnotanaddress", "only a bad address says so");
        app.send(UiAction::CancelRename);
    }
    assert!(!app.rows().iter().any(|(a, _)| *a == new), "nothing is saved without Save");
}

#[test]
fn a_tapped_row_never_picks() {
    never_picks(|app, a| app.pick(a));
}

/// Typed: the field's text is in the view before the button sends it.
#[test]
fn a_typed_address_never_picks() {
    never_picks(|app, a| {
        let typed = format!("  {a} ");
        app.st.view.ui.contact_input = typed.clone();
        app.pick(&typed);
    });
}

#[test]
fn a_scanned_address_never_picks() {
    never_picks(|app, a| app.scan(a));
}

/// A tap or a scan that is still on its way when the user goes back.
#[test]
fn a_late_input_after_back_picks_nobody() {
    let mut app = App::notebook();
    app.manage();
    let before = app.picked();
    app.send(UiAction::NavBack);
    app.pick(&address(1));
    app.scan(&address(1));
    assert_eq!(app.st.view.ui.screen, Route::Settings);
    assert_eq!(app.st.view.ui.rename_address, "");
    assert_eq!(app.picked(), before);
}

#[test]
fn back_returns_to_settings_and_settings_to_where_it_was() {
    let mut app = App::list();
    app.manage();
    app.pick("bc1qnotanaddress");
    assert!(!app.st.view.ui.status.is_empty());
    app.st.view.ui.contact_input = "bc1qnotanaddress".into();
    app.send(UiAction::NavBack);
    assert_eq!(app.st.view.ui.screen, Route::Settings);
    assert_eq!((app.st.view.ui.status.as_str(), app.st.view.ui.contact_input.as_str()), ("", ""));
    app.send(UiAction::NavBack);
    assert_eq!(app.st.view.ui.screen, Route::Notebooks);
}

/// Also with no notebook open, where `update_home` repaints nothing.
#[test]
fn save_cancel_remove_and_scan_cancel_stay_on_contacts() {
    let a = address(1);
    for mut app in [App::list(), App::notebook()] {
        app.manage();
        app.save(&a, "Alice");
        app.assert_managing();
        assert_eq!(app.rows(), [(a.clone(), "Alice".to_string())]);

        // A saved contact opens with what it has, and Save keeps it. In capitals
        // too, as a QR code holds it.
        app.st.contacts[0].synced = true;
        app.scan(&format!("bitcoin:{}?amount=1", a.to_uppercase()));
        assert_eq!(app.st.view.ui.rename_address, a);
        assert_eq!(app.st.view.modals.rename_input, "Alice");
        assert!(app.st.view.modals.rename_synced);
        app.send(ModalsAction::SaveRename("Bob".into()));
        app.assert_managing();
        assert_eq!(app.rows(), [(a.clone(), "Bob".to_string())]);
        assert!(app.st.contacts[0].synced);

        app.pick(&a);
        app.send(UiAction::NavBack); // the dialog's cancel
        app.assert_managing();
        assert_eq!(app.st.view.ui.rename_address, "");

        app.send(ContactsAction::ContactScan);
        app.send(UiAction::NavBack); // the scanner's cancel
        app.assert_managing();
        assert!(!app.st.view.ui.scanning);

        app.send(ContactsAction::ConfirmRemove(a.clone(), "Bob".into()));
        app.send(UiAction::CancelRemove);
        app.assert_managing();
        app.send(ContactsAction::ConfirmRemove(a.clone(), "Bob".into()));
        app.send(ModalsAction::RemoveContact(a.clone()));
        app.assert_managing();
        assert!(app.rows().is_empty());
    }
}

/// The editor sets the quantum key before the name: a refused key adds nobody.
#[test]
fn a_new_contact_can_be_saved_with_a_quantum_key() {
    let a = address(1);
    let mut app = App::list();
    app.manage();
    app.pick(&a);
    app.send(UiAction::ContactPqSet("not a key".into()));
    assert!(!app.st.view.modals.rename_pq_error.is_empty());
    assert!(app.st.contacts.is_empty());
    app.send(UiAction::ContactPqSet(key_armor()));
    assert_eq!(app.st.view.modals.rename_pq_error, "");
    assert!(!app.st.view.ui.rename_pq_display.is_empty());
    app.send(ModalsAction::SaveRename("Alice".into()));
    app.assert_managing();
    assert!(app.st.view.ui.contacts[0].pq);
    assert_eq!(app.rows(), [(a, "Alice".to_string())]);
}

/// A refused key is said in the importer's own sentence, for a new contact and
/// for a saved one.
#[test]
fn a_refused_quantum_key_is_said_without_a_prefix() {
    let mut app = App::list();
    app.manage();
    for saved in [false, true] {
        app.pick(&address(1));
        app.send(UiAction::ContactPqSet("not a key".into()));
        let said = app.st.view.modals.rename_pq_error.clone();
        assert!(said.starts_with("This doesn't look like"), "saved={saved}: {said}");
        app.send(ModalsAction::SaveRename("Alice".into()));
        assert_eq!(app.st.contacts.len(), 1);
    }
}

/// The text may be a private key, pasted by mistake: what is wrong with it is
/// said in one plain sentence, for a new contact and for a saved one, and
/// printed as a fixed token.
#[test]
fn a_damaged_quantum_key_shows_and_prints_nothing_of_itself() {
    const CHILD: &str = "GRAFFITO_DAMAGED_KEY_CHILD";
    const PUBLIC: &str = include_str!("../../../app-core/tests/fixtures/pgp/throwaway-public.asc");
    const SECRET: &str = include_str!("../../../app-core/tests/fixtures/pgp/throwaway-secret.asc");
    if std::env::var(CHILD).is_err() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "app::contacts_manage_tests::a_damaged_quantum_key_shows_and_prints_nothing_of_itself"])
            .args(["--nocapture", "--test-threads=1"])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "child failed: {text}");
        let said: Vec<&str> = text.lines().filter(|l| l.contains("contact-pq-key")).collect();
        assert_eq!(said, ["cb: contact-pq-key err=refused"; 2 * 2 * 5]);
        for piece in ["~", "0x", "126, ", "Wlpa", "base64", "malformed", "Could not parse"] {
            assert!(!text.contains(piece), "{piece:?} is in the log: {text}");
        }
        return;
    }
    let mut app = App::list();
    app.manage();
    for saved in [false, true] {
        app.pick(&address(1));
        assert_eq!(app.st.contacts.len(), saved as usize);
        for (kind, key) in [("PUBLIC", PUBLIC), ("PRIVATE", SECRET)] {
            let start = key.find("\n\n").unwrap() + 2;
            let middle = start + 700;
            let native = |body: &str| format!("-----BEGIN GRAFFITO ML-KEM {kind} KEY-----\n{body}\n-----END GRAFFITO ML-KEM {kind} KEY-----\n");
            for text in [
                format!("{}~{}", &key[..middle], &key[middle + 1..]),
                format!("{}\n-----END PGP {kind} KEY BLOCK-----\n", &key[..middle]),
                format!("{}A{}", &key[..start], &key[start + 1..]), // no packet header
                native("WlpaWlpa~lpa"),
                native("AVpaWlpaWlpa"), // no such level
            ] {
                app.send(UiAction::ContactPqSet(text.clone()));
                assert_eq!(app.st.view.modals.rename_pq_error, crate::copy::QUANTUM_KEY_NOT_A_KEY, "{text}");
            }
        }
        app.send(ModalsAction::SaveRename("Alice".into()));
        assert!(app.st.contacts[0].mlkem_ek.is_none());
    }
}

/// The editor can be opened with any text; only an address is added.
#[test]
fn text_that_is_no_address_is_not_added() {
    let mut app = App::list();
    app.manage();
    app.send(UiAction::StartRename("bc1qnotanaddress".into(), String::new(), false));
    app.send(UiAction::ContactPqSet(key_armor()));
    app.send(ModalsAction::SaveRename("Alice".into()));
    assert!(app.st.contacts.is_empty());
}

/// What the picker left behind (a refused address) is gone.
#[test]
fn opening_clears_the_field_and_its_message() {
    let mut app = App::notebook();
    app.send(HomeAction::ComposeOpen);
    app.scan("bc1qnotanaddress");
    assert!(!app.st.view.ui.status.is_empty() && !app.st.view.ui.contact_input.is_empty());
    app.send(SettingsAction::OpenContacts);
    app.assert_managing();
    assert_eq!((app.st.view.ui.status.as_str(), app.st.view.ui.contact_input.as_str()), ("", ""));
}

/// Outside manage mode the editor still adds nobody.
#[test]
fn the_picker_editor_adds_nobody() {
    let mut app = App::notebook();
    app.send(HomeAction::ComposeOpen);
    app.send(UiAction::StartRename(address(1), String::new(), false));
    app.send(UiAction::ContactPqSet(key_armor()));
    app.send(ModalsAction::SaveRename("Alice".into()));
    assert!(app.st.contacts.is_empty());
}

/// Left by back and by a tab: the pickers opened next are pickers.
#[test]
fn no_stale_mode_in_a_later_picker() {
    for leave in [UiAction::NavBack, UiAction::SelectTab(ShellTab::Notes)] {
        let mut app = App::notebook();
        app.manage();
        app.send(leave.clone());
        app.send(HomeAction::ComposeOpen);
        assert_eq!(app.st.view.ui.pick_mode, "compose");
        app.pick(&address(1));
        assert_eq!(app.st.view.ui.screen, Route::Compose);
        assert_eq!(app.st.to_address, Some(address(1)));

        app.manage();
        app.send(leave.clone());
        app.send(SettingsAction::SweepOpen);
        app.pick(&address(2));
        assert_eq!(app.st.view.ui.screen, Route::Sweep);
        assert_eq!(app.st.view.ui.sweep_dest, address(2));
        app.send(UiAction::NavBack);
        assert_eq!(app.st.view.ui.pick_mode, "sweep");
        app.send(UiAction::NavBack);
        assert_eq!((app.st.view.ui.screen, app.st.view.ui.pick_mode.as_str()), (Route::Settings, "compose"));
    }
}

/// Compose, its defaults in Settings, Contacts, and back all the way: the
/// draft is as it was, and its own back opens the picker again.
#[test]
fn a_draft_is_the_same_after_a_visit() {
    let mut app = App::notebook();
    app.send(HomeAction::ComposeOpen);
    app.pick(&address(1));
    app.send(ComposeAction::AddRecipientOpen);
    app.pick(&address(2));
    app.st.view.compose.compose_text = "draft".into();
    let before = app.picked();
    let chips = app.st.view.compose.to_chips.clone();
    app.send(ComposeAction::ComposeEditDefaults);
    app.send(SettingsAction::OpenContacts);
    app.save(&address(3), "Carol");
    app.send(UiAction::NavBack);
    assert_eq!(app.st.view.ui.screen, Route::Settings);
    app.send(UiAction::NavBack);
    assert_eq!(app.st.view.ui.screen, Route::Compose);
    assert_eq!(app.picked(), before);
    assert_eq!(app.st.view.compose.to_chips, chips);
    app.send(UiAction::NavBack);
    assert_eq!((app.st.view.ui.screen, app.st.view.ui.pick_mode.as_str()), (Route::Contacts, "compose"));
    app.pick(&address(3));
    assert_eq!((app.st.view.ui.screen, app.st.to_address.clone()), (Route::Compose, Some(address(3))));
}

/// "Add recipient" was open when a tab led to Settings: the visit ends it, and
/// the next note starts with the one recipient that is picked for it.
#[test]
fn a_visit_ends_an_open_add_recipient() {
    let mut app = App::notebook();
    app.send(HomeAction::ComposeOpen);
    app.pick(&address(1));
    app.send(ComposeAction::AddRecipientOpen);
    app.send(UiAction::SelectTab(ShellTab::Settings));
    app.send(SettingsAction::OpenContacts);
    assert!(!app.st.view.ui.picking_extra);
    assert_eq!(app.st.to_address, Some(address(1)));
    app.send(UiAction::NavBack);
    app.send(HomeAction::ComposeOpen);
    app.pick(&address(2));
    assert_eq!(app.st.to_address, Some(address(2)));
    assert!(app.st.to_addresses_extra.is_empty());
}

/// A draft to `to` that waits behind Settings, with Contacts open.
fn draft_behind_contacts(to: &[u8]) -> App {
    let mut app = App::notebook();
    app.send(HomeAction::ComposeOpen);
    app.pick(&address(to[0]));
    for more in &to[1..] {
        app.send(ComposeAction::AddRecipientOpen);
        app.pick(&address(*more));
    }
    app.st.on_set_compose_visibility(true);
    app.send(ComposeAction::ComposeEditDefaults);
    app.send(SettingsAction::OpenContacts);
    app
}

fn back_to_draft(app: &mut App) {
    app.send(UiAction::NavBack);
    app.send(UiAction::NavBack);
    assert_eq!(app.st.view.ui.screen, Route::Compose);
}

fn back_to_contacts(app: &mut App) {
    app.send(ComposeAction::ComposeEditDefaults);
    app.send(SettingsAction::OpenContacts);
}

/// The draft's quantum layer is the contact's key of now: added, removed, and
/// gone with the contact.
#[test]
fn a_waiting_draft_uses_the_key_the_contact_has_now() {
    let a = address(1);
    let mut app = draft_behind_contacts(&[1]);
    let layer = |app: &App| (app.st.view.compose.pq_mlkem_available, app.st.view.compose.pq_mlkem_enabled, app.st.pq_pill_state().0);
    let off = (false, false, "No quantum key".to_string());
    let on = (true, true, "Quantum protection 768".to_string());
    assert_eq!(layer(&app), off);
    let set = |app: &mut App| {
        app.pick(&a);
        app.send(UiAction::ContactPqSet(key_armor()));
        app.send(ModalsAction::SaveRename(String::new()));
        back_to_draft(app);
    };
    set(&mut app);
    assert_eq!(layer(&app), on, "key added");
    back_to_contacts(&mut app);
    app.pick(&a);
    app.send(UiAction::ContactPqRemove);
    app.send(ModalsAction::SaveRename(String::new()));
    back_to_draft(&mut app);
    assert_eq!(layer(&app), off, "key removed");
    back_to_contacts(&mut app);
    set(&mut app);
    assert_eq!(layer(&app), on);
    back_to_contacts(&mut app);
    app.send(ContactsAction::ConfirmRemove(a.clone(), String::new()));
    app.send(ModalsAction::RemoveContact(a.clone()));
    back_to_draft(&mut app);
    assert_eq!(layer(&app), off, "contact removed");
    assert_eq!(app.st.to_address, Some(a));
}

/// Names follow the list, recipients do not move.
#[test]
fn a_waiting_draft_shows_the_names_of_now() {
    let (a, b) = (address(1), address(2));
    let mut app = draft_behind_contacts(&[1, 2]);
    let to = (app.st.to_address.clone(), app.st.to_addresses_extra.clone());
    let shown = |app: &App| (app.st.view.ui.to_label.clone(), app.st.view.compose.to_chips[0].name.clone());
    app.save(&a, "Alice");
    app.save(&b, "Bob");
    back_to_draft(&mut app);
    assert_eq!(shown(&app), ("Alice".to_string(), "Bob".to_string()));
    back_to_contacts(&mut app);
    for x in [&a, &b] {
        app.send(ContactsAction::ConfirmRemove(x.clone(), String::new()));
        app.send(ModalsAction::RemoveContact(x.clone()));
    }
    back_to_draft(&mut app);
    assert_eq!(shown(&app), (a.clone(), String::new()));
    assert_eq!((app.st.to_address.clone(), app.st.to_addresses_extra.clone()), to);
}

/// A note to yourself keeps its label.
#[test]
fn a_waiting_note_to_self_keeps_its_label() {
    let mut app = App::notebook();
    app.send(HomeAction::ComposeOpen);
    app.pick("self");
    let label = app.st.view.ui.to_label.clone();
    back_to_contacts(&mut app);
    app.save(&address(1), "Alice");
    back_to_draft(&mut app);
    assert_eq!(app.st.view.ui.to_label, label);
}

/// `left` places short of a full list, with Contacts open.
fn nearly_full(left: usize) -> App {
    let mut app = App::list();
    for i in 0..CONTACTS_CAP - left {
        app.st.touch_contact(&format!("contact {i}"));
    }
    app.manage();
    app
}

#[test]
fn a_full_list_refuses_a_new_contact_and_drops_nobody() {
    let a = address(1);
    // Refused before the editor opens.
    let mut app = nearly_full(0);
    let before = app.st.contacts.clone();
    app.pick(&a);
    assert_eq!((app.st.view.ui.rename_address.as_str(), app.st.view.ui.status.as_str()), ("", crate::copy::CONTACTS_FULL));
    assert_eq!(app.st.contacts, before);
    // The editor opened by itself: Save, and the quantum key.
    app.send(UiAction::StartRename(a.clone(), String::new(), false));
    app.send(UiAction::ContactPqSet(key_armor()));
    assert_eq!(app.st.view.modals.rename_pq_error, crate::copy::CONTACTS_FULL);
    assert_eq!(app.st.contacts, before);
    app.send(ModalsAction::SaveRename("Alice".into()));
    assert_eq!(app.st.view.ui.status, crate::copy::CONTACTS_FULL);
    assert_eq!(app.st.contacts, before);
    app.assert_managing();
    // One that is saved can still be edited.
    app.save(&before[5].address, "Eve");
    assert_eq!((app.st.contacts.len(), app.st.contacts[5].name.as_str()), (CONTACTS_CAP, "Eve"));
    // The last place can be used.
    let mut app = nearly_full(1);
    app.save(&a, "Alice");
    assert_eq!(app.st.contacts.len(), CONTACTS_CAP);
}

/// What a scan could not say here, Settings says after Back, by its own rules.
#[test]
fn a_scan_that_fails_meanwhile_is_shown_on_settings_after_back() {
    let found = || Some(Ok(app_core::notes_core::bundle::SyncBundle { network: "regtest".into(), full: true, tip_height: 2, ..Default::default() }));
    let down = "transport: operation timed out";
    let notes = |app: &mut App| end_scan(&mut app.st, Some(Err(down.into())));
    // One notebook and the change chain, of a scan of the whole wallet.
    let whole = |app: &mut App, open, other, change| {
        let shown = app.st.view.ui.status.clone();
        end_wallet_scan_over(&mut app.st, &shown, open, other, change);
    };
    let spending = |app: &mut App, follows: bool| {
        app.st.spending_scan_follows = follows;
        fail_spending_scan(&mut app.st, "timed out");
    };
    // The text on Settings after a visit with `scans`, over the field's own message.
    let after = |scans: &dyn Fn(&mut App)| {
        let mut app = App::notebook();
        app.manage();
        app.pick("bc1qnotanaddress");
        let own = app.st.view.ui.status.clone();
        assert!(!own.is_empty());
        scans(&mut app);
        assert_eq!(app.st.view.ui.status, own, "Contacts keeps its own message");
        app.send(UiAction::NavBack);
        assert_eq!(app.st.view.ui.screen, Route::Settings);
        let said = app.st.view.ui.status.clone();
        // Said once: another visit starts without it.
        app.send(SettingsAction::OpenContacts);
        app.send(UiAction::NavBack);
        assert_eq!(app.st.view.ui.status, "");
        said
    };
    let failed = crate::copy::SYNC_FAILED_SETTINGS;
    assert_eq!(after(&|_| {}), "");
    assert_eq!(after(&notes), failed);
    assert_eq!(after(&|a| whole(a, Err(down), Ok(()), Ok(()))), failed);
    assert_eq!(after(&|a| whole(a, Ok(()), Err(down), Ok(()))), failed);
    assert_eq!(after(&|a| whole(a, Ok(()), Ok(()), Err(down))), failed);
    let refused = after(&|a| {
        a.st.store.as_mut().unwrap().identity_fingerprint = "00".repeat(32);
        whole(a, Ok(()), Ok(()), Ok(()));
    });
    assert!(refused.starts_with("Couldn't update your notes: "), "{refused}");
    for follows in [false, true] {
        let said = after(&|a| spending(a, follows));
        assert!(said.starts_with("Couldn't update your spending wallet: "), "follows={follows}: {said}");
    }
    // Only a good scan of the same kind ends it.
    for running in [crate::copy::SYNCING, crate::copy::SCANNING_SPENDING] {
        assert_eq!(after(&|a| (notes(a), a.st.set_sync_status(running)).1), failed, "{running}");
    }
    assert_eq!(after(&|a| (notes(a), end_scan(&mut a.st, found())).1), "");
    assert_eq!(after(&|a| (notes(a), whole(a, Ok(()), Ok(()), Ok(()))).1), "");
    assert_eq!(after(&|a| (notes(a), pass_spending_scan(&mut a.st)).1), failed);
    assert_eq!(after(&|a| (spending(a, true), pass_spending_scan(&mut a.st)).1), "");
    assert!(after(&|a| (spending(a, true), end_scan(&mut a.st, found())).1).starts_with("Couldn't update your spending wallet: "));
}

/// Contacts read from contacts.json, latest use first; `change` gets each one's place.
fn with_contacts(app: &mut App, n: usize, change: impl Fn(usize, &mut app_core::store::Contact)) -> Vec<app_core::store::Contact> {
    let contacts: Vec<_> = (0..n)
        .map(|i| {
            let (address, network) = (format!("contact {i}"), "regtest".to_string());
            let mut c = app_core::store::Contact { address, name: String::new(), network, updated_at: 1, synced: false, mlkem_ek: None };
            change(i, &mut c);
            c
        })
        .collect();
    let state = app_core::contacts::ContactState { contacts: contacts.clone(), tombstones: Vec::new() };
    std::fs::write(app.st.contacts_path(), app_core::contacts::serialize_contacts_blob(&state)).unwrap();
    app.st.contacts = load_or_migrate_contacts(&app.st.data_dir).contacts;
    assert_eq!(app.st.contacts, contacts);
    contacts
}

fn addresses(app: &App) -> Vec<String> {
    app.st.contacts.iter().map(|c| c.address.clone()).collect()
}

/// Writing to somebody new in a full list: the least recently used contact
/// that is only an address goes, of whatever network. One with a name, a
/// quantum key or the iCloud mark stays, however old, and nothing tells the
/// other devices to delete the one that went.
#[test]
fn a_new_recipient_takes_the_place_of_the_oldest_plain_contact_only() {
    let mut app = App::notebook();
    let before = with_contacts(&mut app, CONTACTS_CAP, |i, c| match i {
        99 => (c.name, c.network) = ("Alice".into(), "testnet4".into()),
        98 => c.mlkem_ek = Some(key_armor()),
        97 => c.synced = true,
        96 => c.network = "testnet4".into(),
        _ => {}
    });
    app.send(HomeAction::ComposeOpen);
    app.pick(&address(1));
    let mut want: Vec<String> = before.iter().map(|c| c.address.clone()).collect();
    want.remove(96);
    want.insert(0, address(1));
    assert_eq!(addresses(&app), want);
    // A second recipient: the next oldest, not the one just added.
    app.send(ComposeAction::AddRecipientOpen);
    app.pick(&address(2));
    assert_eq!(app.st.to_addresses_extra, [address(2)]);
    assert_eq!(want.remove(96), "contact 95");
    want.insert(0, address(2));
    assert_eq!(addresses(&app), want);
    assert_eq!(app.st.contacts[97..], before[97..]);
    assert!(app.st.tombstones.is_empty());
    // One that is in the list already costs nobody the place.
    app.st.touch_contact("contact 50");
    want.retain(|a| a != "contact 50");
    want.insert(0, "contact 50".into());
    assert_eq!(addresses(&app), want);
}

/// Every contact is worth keeping: the note goes to the new recipient all the
/// same, who is not stored, and a deletion of that contact stays known.
#[test]
fn a_list_of_saved_contacts_is_kept_whole_and_the_draft_goes_on() {
    let mut app = App::notebook();
    let before = with_contacts(&mut app, CONTACTS_CAP, |i, c| match i % 3 {
        0 => c.name = "Alice".into(),
        1 => c.mlkem_ek = Some(key_armor()),
        _ => c.synced = true,
    });
    app.st.remove_contact(&address(1));
    let deleted = app.st.tombstones.clone();
    assert_eq!(deleted.len(), 1);
    app.send(HomeAction::ComposeOpen);
    app.pick(&address(1));
    app.send(ComposeAction::AddRecipientOpen);
    app.pick(&address(2));
    let ui = &app.st.view.ui;
    assert_eq!((ui.screen, ui.status.as_str(), ui.to_label.as_str()), (Route::Compose, "", address(1).as_str()));
    assert_eq!((app.st.to_address.clone(), app.st.to_addresses_extra.clone()), (Some(address(1)), vec![address(2)]));
    assert_eq!(app.st.contacts, before);
    assert_eq!(app.st.tombstones, deleted);
    let saved = load_or_migrate_contacts(&app.st.data_dir);
    assert_eq!((saved.contacts, saved.tombstones), (before, deleted));
}

/// More than the limit, from an older version or a merge: nothing is cut for
/// that, and a new recipient takes one place.
#[test]
fn a_list_over_the_limit_is_not_cut_down_to_it() {
    let mut app = App::notebook();
    let before = with_contacts(&mut app, CONTACTS_CAP + 5, |_, _| {});
    app.st.pull_icloud_contacts_on_open();
    assert_eq!(app.st.contacts, before);
    app.st.touch_contact("contact 104");
    assert_eq!(app.st.contacts.len(), CONTACTS_CAP + 5);
    app.send(HomeAction::ComposeOpen);
    app.pick(&address(1));
    let mut want = vec![address(1), "contact 104".to_string()];
    want.extend((0..103).map(|i| format!("contact {i}")));
    assert_eq!(addresses(&app), want);
}

/// Scans that end meanwhile say nothing here, whatever is shown.
#[test]
fn a_background_scan_leaves_the_message_alone() {
    let found = || Some(Ok(app_core::notes_core::bundle::SyncBundle { network: "regtest".into(), full: true, tip_height: 2, ..Default::default() }));
    let mut app = App::notebook();
    app.manage();
    for own in ["", "bc1qnotanaddress"] {
        app.pick(own);
        let shown = app.st.view.ui.status.clone();
        assert_eq!(shown.is_empty(), own.is_empty());
        let says = |app: &App, what: &str| assert_eq!(app.st.view.ui.status, shown, "{what}");
        for text in [crate::copy::SYNCING, crate::copy::SCANNING_SPENDING] {
            app.st.set_sync_status(text);
            says(&app, text);
        }
        end_scan(&mut app.st, found());
        says(&app, "notes found");
        end_scan(&mut app.st, None);
        says(&app, "nothing new");
        end_scan(&mut app.st, Some(Err("transport: operation timed out".into())));
        says(&app, "notes failed");
        fail_spending_scan(&mut app.st, "timed out");
        says(&app, "spending failed");
        pass_spending_scan(&mut app.st);
        says(&app, "spending done");
        end_spending_scan_of(&mut app.st, 7, Err("timed out".into()));
        says(&app, "another account's");
        for account in [app.st.account, 7] {
            app.st.apply_wallet_stores_refresh_result(WalletStoresRefreshResult {
                purpose: WalletStoresPurpose::Coins,
                fp8: app.st.notebooks_fp8.clone().unwrap(),
                network: app.st.network,
                account,
                current_index: None,
                current_address: None,
                current_statuses: Vec::new(),
                current_dropped_lookup: HashMap::new(),
                current_dropped_unspent: HashMap::new(),
                results: Vec::new(),
                change: Err("timed out".into()),
            });
            says(&app, "the whole wallet");
        }
    }
}

/// A key or a name typed for one contact never lands on another.
#[test]
fn an_open_editor_keeps_its_contact() {
    let (a, b) = (address(1), address(2));
    let mut app = App::list();
    app.manage();
    app.save(&b, "Bob");
    app.pick(&a);
    app.pick(&b);
    app.scan(&b);
    app.pick("bc1qnotanaddress");
    assert_eq!(app.st.view.ui.status, "", "no message behind the editor");
    app.send(UiAction::StartRename(b.clone(), "Bob".into(), false));
    assert_eq!(app.st.view.ui.rename_address, a);
    app.send(UiAction::ContactPqSet(key_armor()));
    app.send(ModalsAction::SaveRename("Alice".into()));
    let of = |x: &str| app.st.contacts.iter().find(|c| c.address == x).unwrap();
    assert_eq!((of(&a).name.as_str(), of(&a).mlkem_ek.is_some()), ("Alice", true));
    assert_eq!((of(&b).name.as_str(), of(&b).mlkem_ek.is_some()), ("Bob", false));
}

#[test]
fn opening_closes_an_editor_left_open() {
    let mut app = App::notebook();
    app.send(HomeAction::ComposeOpen);
    app.send(UiAction::StartRename(address(1), "Alice".into(), true));
    app.send(UiAction::ContactPqSet("not a key".into()));
    app.st.view.modals.rename_pq_input = "typed".into();
    app.send(ContactsAction::ConfirmRemove(address(1), "Alice".into()));
    app.send(SettingsAction::OpenContacts);
    let (ui, m) = (&app.st.view.ui, &app.st.view.modals);
    assert_eq!((ui.rename_address.as_str(), ui.confirm_remove_address.as_str(), ui.rename_pq_display.as_str()), ("", "", ""));
    assert_eq!((m.rename_input.as_str(), m.rename_pq_input.as_str(), m.rename_pq_error.as_str()), ("", "", ""));
    assert!(!m.rename_synced);
    app.pick(&address(2));
    assert_eq!(app.st.view.ui.rename_address, address(2));
}

/// One contact per address, whatever the letter case it comes in.
#[test]
fn letter_case_makes_no_second_contact() {
    let a = address(1);
    for with_key in [false, true] {
        // Saved in lower case, then in capitals, and the other way round.
        for saved_in_capitals in [false, true] {
            let mut app = App::list();
            let saved = if saved_in_capitals { a.to_uppercase() } else { a.clone() };
            app.st.touch_contact(&saved);
            app.st.contacts[0].synced = true;
            app.manage();
            let other = if saved_in_capitals { a.clone() } else { a.to_uppercase() };
            app.send(UiAction::StartRename(other.clone(), String::new(), false));
            assert_eq!(app.st.view.ui.rename_address, saved);
            if with_key {
                app.send(UiAction::ContactPqSet(key_armor()));
            }
            app.send(ModalsAction::SaveRename("Alice".into()));
            assert_eq!(app.rows(), [(saved, "Alice".to_string())]);
            assert!(app.st.contacts[0].synced);
            assert_eq!(app.st.contacts[0].mlkem_ek.is_some(), with_key);
        }
        // New: saved in lower case.
        let mut app = App::list();
        app.manage();
        app.send(UiAction::StartRename(a.to_uppercase(), String::new(), false));
        if with_key {
            app.send(UiAction::ContactPqSet(key_armor()));
        }
        app.send(ModalsAction::SaveRename("Alice".into()));
        assert_eq!(app.rows(), [(a.clone(), "Alice".to_string())]);
    }
    // Base58 is kept letter for letter. (The app sends to bech32 only, so such
    // a contact can be there, but not be added.)
    let base58 = "mfWxJ45yp2SFn7UciZyNpvDKrzbhyfKrY8";
    let mut app = App::list();
    app.st.touch_contact(base58);
    app.manage();
    app.send(UiAction::StartRename(base58.to_lowercase(), String::new(), false));
    assert_eq!(app.st.view.ui.rename_address, base58.to_lowercase(), "not taken for the saved one");
    app.send(ModalsAction::SaveRename("Wrong".into()));
    app.send(UiAction::StartRename(base58.into(), String::new(), false));
    app.send(ModalsAction::SaveRename("Old".into()));
    assert_eq!(app.rows(), [(base58.to_string(), "Old".to_string())]);
}

/// A scan open across the change drops: nothing is left for it to answer.
#[test]
fn opening_the_other_kind_of_contacts_drops_an_open_scan() {
    let openers: [Action; 4] = [
        HomeAction::ComposeOpen.into(),
        SettingsAction::SweepOpen.into(),
        ComposeAction::AddRecipientOpen.into(),
        SettingsAction::OpenContacts.into(),
    ];
    for open in openers {
        let mut app = App::notebook();
        app.manage();
        app.send(ContactsAction::ContactScan);
        app.send(open.clone());
        assert!(!app.st.view.ui.scanning && app.st.view.modals.scan_purpose.is_none(), "{open:?}");
    }
    let mut app = App::notebook();
    app.send(HomeAction::ComposeOpen);
    app.send(ContactsAction::ContactScan);
    app.send(SettingsAction::OpenContacts);
    assert!(!app.st.view.ui.scanning && app.st.view.modals.scan_purpose.is_none());
}
