//! Graffito shell: toolkit-free view state, routes and actions.
//!
//! No UI toolkit, so it compiles on any host. With default features it has no
//! platform dependencies either; the `app` feature adds the state machine
//! ([`app::State`]) that drives these views, which depends on `app-core` and
//! `graffito-platform` but still never on a toolkit. A front end mirrors
//! [`Views`] into its widgets, turns user input into the `…Action` enums and
//! provides a [`Host`] for the few things only the OS can do. See `docs/plans/native-ui-migration.md`.

#[cfg(feature = "uniffi")]
uniffi::setup_scaffolding!("graffito_shell");

/// Version of the frozen bridge contract (the views, items, routes, actions
/// and fixture snapshots a native front end is built against). Bumped on any
/// NON-additive change; additive changes keep it. Apps compare it at start-up.
/// Rules and log: `docs/plans/native-ui-contracts.md`.
pub const CONTRACT_VERSION: u32 = 2;

pub mod action;
#[cfg(feature = "app")]
pub mod app;
pub mod back;
pub mod copy;
#[cfg(feature = "app")]
pub mod driver;
#[cfg(feature = "uniffi")]
pub mod bridge;
pub mod effect;
pub mod fixture;
mod fixture_notebooks;
mod fixture_notebooks_cards;
mod fixture_notebooks_write;
pub mod host;
pub mod ids;
pub mod input;
pub mod items;
pub mod modal;
pub mod qr;
pub mod route;
pub mod scan;
pub mod secret;
pub mod view;

pub use back::{back_step, BackOp, BackStep, UiPatch};
pub use action::*;
pub use effect::Effect;
pub use host::{FileFilters, Host, HostCall, PickedFile, TestHost};
pub use fixture::{fixture, fixture_names, open_modals};
pub use ids::accessibility_ids;
pub use input::ViewInput;
pub use items::*;
pub use modal::Modal;
pub use route::{NavStack, Route};
pub use qr::{qr_matrix, secret_qr_matrix, QrMatrix, SecretQrMatrix};
pub use scan::ScanPurpose;
pub use secret::{Secret, SecretList};
pub use view::*;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn views_default_matches_slint_declared_defaults() {
        let v = Views::default();
        assert_eq!(v.ui.screen, Route::Onboarding);
        assert_eq!(v.ui.pay_from, "notebook");
        assert_eq!(v.ui.sweep_rate, "1");
        assert_eq!(v.ui.sweep_kind, "sweep");
        assert_eq!(v.ui.pick_mode, "compose");
        assert_eq!(v.ui.coins_segment, "notebook");
        assert_eq!(v.ui.new_word_count, 12);
        assert_eq!(v.ui.nb_rename_index, -1);
        assert!(v.ui.apple_platform);
        assert!(v.ui.desktop_platform);
        assert!(v.ui.spend_enough);
        assert_eq!(v.ui.biometric_name, "Touch ID");
        assert_eq!(v.ui.change_dest_label, "Notebook");
        assert_eq!(v.ui.funding_return, Route::Compose);
        assert_eq!(v.ui.compose_return, Route::Contacts);
        assert_eq!(v.ui.return_screen, Route::Home);
        assert_eq!(v.modals.scan_hint, "Point the QR code at the camera");
        assert!(!v.modals.ready);
        assert!(v.ui.notes.is_empty());
        assert_eq!(v, v.clone());
    }

    #[test]
    fn image_props_are_listed() {
        assert_eq!(
            IMAGE_PROPS_NOT_IN_VIEW,
            &["Ui.qr-zoom-image", "Modals.camera-frame"]
        );
    }
}
