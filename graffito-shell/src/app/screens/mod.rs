//! One module per screen, mirroring `ui/screens/*.slint` (U4,
//! plans/PLAN-graffito-app-arch.md). `pub use X::*;` keeps a
//! module's free helpers/statics/types visible crate-wide without
//! per-caller imports; a module holding only `impl State` methods
//! needs no re-export (inherent methods are visible everywhere).

mod account_picker;
mod activity;
mod backup_words;
mod change;
mod coins;
mod compose;
mod confirm;
mod contacts;
mod dice;
mod entropy_source;
mod export_psbt;
mod funding_wallet;
mod funding_wallets;
mod home;
mod import_key;
mod import_signed_psbt;
mod info;
mod modals;
mod note;
mod notebooks;
mod onboarding;
mod pay_from;
mod private_keys;
mod quantum_keys;
mod quiz;
mod settings;
mod sweep;
mod terms;
mod ui;

pub use account_picker::*;
// The import line's fixed failure messages, pinned by the onboarding tests.
#[cfg(test)]
pub(crate) use import_key::{KEY_INVALID, PHRASE_INVALID};
pub use backup_words::*;
pub use compose::*;
pub use confirm::*;
pub use contacts::*;
pub use funding_wallets::*;
pub use home::*;
pub use info::*;
pub use note::*;
pub use onboarding::*;
pub use quantum_keys::*;
pub use settings::*;
pub use ui::*;
