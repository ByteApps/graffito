//! Contacts opened from Settings (`SettingsAction::OpenContacts`,
//! `ui.pick_mode` = "manage"): the list is edited there and nothing in it
//! picks a recipient or a destination. Every step is the action a client
//! sends, back included; nothing touches the network.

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
