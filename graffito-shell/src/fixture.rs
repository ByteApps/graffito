//! Named, deterministic fixture states: complete [`Views`] values a front end
//! can load by name to show a screen or a modal with realistic content,
//! without any wallet, network, clock or randomness.
//!
//! Everything is INVENTED. Addresses are regtest-shaped (`bcrt1p…`) and were
//! derived once from the public all-"abandon" BIP-39 test vector; txids come
//! from a fixed splitmix64 expansion; names are placeholders. Recovery-phrase
//! fixtures are the public test vector or obviously fake word lists.
//!
//! Names: one per [`Route`] (the kebab-case screen name, e.g. `quantum-keys`)
//! and one per modal (`modal-<kebab-name>`). [`fixture_names`] lists them.

use crate::modal::Modal;
use crate::items::*;
use crate::qr::{qr_matrix, secret_qr_matrix};
use crate::route::Route;
use crate::view::Views;

/// Every route with its fixture name (the names `--render` has always used).
pub const SCREENS: [(Route, &str); 47] = [
    (Route::Onboarding, "onboarding"),
    (Route::ImportKey, "import-key"),
    (Route::BackupWords, "backup-words"),
    (Route::Quiz, "quiz"),
    (Route::Home, "home"),
    (Route::Note, "note"),
    (Route::Compose, "compose"),
    (Route::Contacts, "contacts"),
    (Route::Settings, "settings"),
    (Route::AccountPicker, "account-picker"),
    (Route::Coins, "coins"),
    (Route::Activity, "activity"),
    (Route::FundingWallet, "funding-wallet"),
    (Route::ExportPsbt, "export-psbt"),
    (Route::ImportSignedPsbt, "import-signed-psbt"),
    (Route::FundingWallets, "funding-wallets"),
    (Route::Sweep, "sweep"),
    (Route::Notebooks, "notebooks"),
    (Route::PublicKeys, "public-keys"),
    (Route::PrivateKeys, "private-keys"),
    (Route::PayFrom, "pay-from"),
    (Route::Change, "change"),
    (Route::Terms, "terms"),
    (Route::Info, "info"),
    (Route::Confirm, "confirm"),
    (Route::EntropySource, "entropy-source"),
    (Route::Dice, "dice"),
    (Route::QuantumKeys, "quantum-keys"),
    (Route::NbkList, "nbk-list"),
    (Route::NbkNotebook, "nbk-notebook"),
    (Route::NbkAddBitcoin, "nbk-add-bitcoin"),
    (Route::NbkWrite, "nbk-write"),
    (Route::NbkReview, "nbk-review"),
    (Route::NbkSent, "nbk-sent"),
    (Route::NbkFaster, "nbk-faster"),
    (Route::NbkOwnCard, "nbk-own-card"),
    (Route::NbkRecordCard, "nbk-record-card"),
    (Route::NbkCardSettings, "nbk-card-settings"),
    (Route::NbkContacts, "nbk-contacts"),
    (Route::NbkAddContact, "nbk-add-contact"),
    (Route::NbkContact, "nbk-contact"),
    (Route::NbkCompare, "nbk-compare"),
    (Route::NbkNotePage, "nbk-note-page"),
    (Route::NbkClose, "nbk-close"),
    (Route::NbkStepReview, "nbk-step-review"),
    (Route::NbkBitcoin, "nbk-bitcoin"),
    (Route::NbkReceivedSats, "nbk-received-sats"),
];

/// Every modal fixture name, in the order `ui/app.slint` stacks them, plus
/// the revealed state of the private-key modal and the splash cover.
pub const MODALS: &[&str] = &[
    "modal-scanning",
    "modal-fund-rename",
    "modal-rename-address",
    "modal-nb-rename",
    "modal-confirm-remove-address",
    "modal-dice-clear-confirm",
    "modal-pq-backup-confirm",
    "modal-pq-replace-confirm",
    "modal-pq-export-private-confirm",
    "modal-pq-imported-private",
    "modal-reset-confirm",
    "modal-oversize",
    "modal-bump-dialog",
    "modal-qr-zoom",
    "modal-toast",
    "modal-splash",
    "modal-onboarding-replace-confirm",
    "modal-import-question",
    "modal-ask-google-backup",
    "modal-replace-google-backup",
    "modal-remove-other-google-backup",
    "modal-restore-from-backup",
];

/// Extra screen-state fixtures: a named state of a route that the plain
/// `route_name` fixture does not show. Listed after the modals so every
/// earlier fixture keeps its position.
pub const VARIANTS: &[&str] = &[
    // First-run Terms: the accept gate (`terms_accept_mode`), not the
    // read-only re-view the plain `terms` fixture shows.
    "terms-accept",
    // Welcome with a saved key found: "Continue with saved key" is primary.
    "onboarding-saved-key",
    // Quiz after a failed Verify: word 7 wrong.
    "quiz-one-wrong",
    // Import key with a valid 12-word phrase typed (Import enabled) and with
    // an invalid entry (message shown, Import disabled).
    "import-key-valid",
    "import-key-invalid",
    // Account picker as Settings opens it ("switch"): ten rows loaded, more
    // available; and the same while the next page is being derived.
    "account-picker-switch",
    "account-picker-loading",
    // Read-path states (2026-12-13): the note screen for an own pending
    // note, an own confirmed directed note with two recipients, a received
    // unconfirmed note, a locked note and an orphaned one; home with an
    // "only these senders" filter on, and with the filter hiding every row.
    "note-own-pending",
    "note-sent-two-recipients",
    "note-received-unconfirmed",
    "note-locked",
    "note-orphaned",
    "home-only-filter",
    "home-filtered-empty",
    // Import key with a partial phrase typed: not wrong, not finished.
    "import-key-incomplete",
    // Settings states (2026-12-14): the Bitcoin Core node row picked with
    // fixture credentials and a warning in the health line, the Electrum
    // server row picked and healthy, and the custom compose fee rate.
    "settings-core-node",
    "settings-electrum-node",
    "contacts-sweep",
    // Contacts opened from Settings, to edit the list (2026-12-26).
    "contacts-manage",
    // Failure and edge states for design review (2026-12-14): no contacts yet,
    // a typed address the shell refused, a Core check that could not reach the
    // node and one the node answered with a refusal, a custom Esplora URL set,
    // and a gift below the dust limit.
    "contacts-empty",
    "contacts-invalid-address",
    "settings-core-unreachable",
    "settings-core-rejected",
    "settings-custom-node-set",
    // Wave 4 states (2026-12-14): Pay-from with the notebook section open on
    // real coin rows (the plain pay-from fixture has none), and a public
    // draft in Compose (the compose fixture's draft is private).
    "pay-from-coins",
    "compose-public",
    // Wave 5 states (2026-12-15): the spending-wallet segment of Coins with
    // its coin list, and the sweep and consolidate form with the data the
    // shell fills in once a destination is picked (the plain sweep fixture
    // carries only the funding summary).
    "coins-spending",
    "sweep-ready",
    "consolidate-ready",
    // Wave 5B states (2026-12-15): the external wallet list with nothing saved,
    // the add screen blank and with a refused entry, a PSBT too long for one
    // QR frame, and a signed PSBT the shell refused.
    "funding-wallets-empty",
    "funding-wallet-blank",
    "funding-wallet-invalid",
    "export-psbt-multiframe",
    "import-signed-psbt-error",
    // Native QR scanner (2026-12-15): the scan overlay open for each routed
    // purpose, and an animated signed-PSBT scan part-way through.
    "scanner-contact",
    "scanner-change",
    "scanner-funding",
    "scanner-psbt-progress",
    // Change with the custom-address field open (its Scan QR code button).
    "change-custom",
    // The key scan open over the import screen (capture-proof; the field is
    // empty, no key in the fixture).
    "scanner-import-key",
    // Review of a PRIVATE directed note this session just sealed
    // (2026-12-14): the typed text under "Your note (encrypted on-chain)"
    // and who can read it. The plain `confirm` fixture is a public note and
    // carries no plaintext.
    "confirm-private",
    // Welcome after the phone's key store lost the saved wallet's key
    // (2026-12-18): the persistent key-lost card, no saved-key door.
    "onboarding-key-lost",
    // Wave 6 key states (2026-12-15): Private keys right after the shell's
    // auth step with no format picked yet (nothing secret on screen), the
    // recovery phrase picked, and a notebook's WIF picked (notebook picker
    // and QR). Quantum keys with the seed-derived key only, and with a
    // separate "my quantum key" present. Secret values are the existing
    // reveal phrase or obviously fake placeholders, never key-shaped.
    "private-keys-hidden",
    "private-keys-recovery",
    "private-keys-wif",
    "quantum-keys-no-key",
    "quantum-keys-has-key",
    // Welcome while busy (2026-12-20): "Continue with saved key" was tapped
    // and its keychain read is in flight (`welcome_busy`), so every Welcome
    // action is greyed out. Lets clients test the busy state without timing.
    "onboarding-busy",
    // The saved quantum key on a private note to myself (2026-12-24): in
    // memory, the same with protection off, not known yet, not readable, and
    // lost; and Quantum keys with the lost one.
    "compose-self-ready",
    "compose-self-off",
    "compose-self-checking",
    "compose-self-unread",
    "compose-self-lost",
    "quantum-keys-lost",
    // The dice screen (2026-12-27): with the device's randomness mixed in,
    // before the first roll and after 12; the dice only, after 46 rolls, and
    // after 99 with the warning about a repeat or a run.
    "dice-mixed-empty",
    "dice-mixed",
    "dice-only",
    "dice-only-pattern",
    // An import stopped at the question about repeated words, and at the one
    // about the saved key that follows it (`modal-import-question` is the
    // published example).
    "import-question-repeated",
    "import-question-replace",
    // Welcome with Android's cloud backup: a removal still pending; a saved
    // key from the backup, with no screen lock, and one that cannot be opened;
    // and the replace confirmation over it on a phone with no screen lock.
    "welcome-removing-previous-key",
    "welcome-saved-key-from-backup",
    "welcome-saved-key-backup-no-lock",
    "welcome-saved-key-backup-damaged",
    "modal-replace-saved-key-backup-no-lock",
    // The Google backup switch on the recovery phrase, import and Settings pages,
    // and the second body of its question (the first is a modal above).
    "backup-words-google-checking",
    "backup-words-google-on",
    "backup-words-google-no-lock",
    "backup-words-google-not-ready",
    "import-google-no-play-services",
    "import-google-off",
    "import-google-not-ready",
    "settings-google-on",
    "settings-google-on-no-play-services",
    "settings-google-on-not-ready",
    "settings-google-off",
    "settings-google-off-no-lock",
    "settings-google-off-not-ready",
    "settings-google-copy-from-before",
    "settings-google-saving",
    "settings-google-removing",
    "settings-google-removing-unknown",
    "settings-google-removing-no-lock",
    "settings-google-removed",
    "settings-google-different-key",
    "settings-google-unreadable",
    // The lines of an erase in Settings.
    "settings-erase-checking",
    "settings-erase-too-long",
    "settings-erase-not-saved",
    "settings-erase-not-confirmed",
    "modal-ask-google-backup-copy-there",
    // The restore's two questions: a key that names a test network, each refusal,
    // Confirm running; then Welcome after an end that opened nothing.
    "modal-restore-from-backup-test-key",
    "modal-restore-from-backup-account-refused",
    "modal-restore-from-backup-network-refused",
    "modal-restore-from-backup-confirming",
    "welcome-restore-ended",
    "welcome-restore-not-stored",
    "welcome-restore-stored-not-opened",
    // The new notebooks: `fixture_notebooks::STATES`.
    "nbk-list-empty", "nbk-list-searching", "nbk-list-search-stopped", "nbk-list-states",
    "nbk-list-locked", "nbk-list-two-unused", "nbk-list-making", "nbk-list-archived", "nbk-list-long",
    "nbk-notebook-empty", "nbk-notebook-searching", "nbk-notebook-search-stopped",
    "nbk-notebook-server-searching", "nbk-notebook-unreachable", "nbk-notebook-node-too-old",
    "nbk-notebook-node-deleted-blocks", "nbk-notebook-locked", "nbk-notebook-opening",
    "nbk-notebook-newer-app", "nbk-notebook-file-missing", "nbk-notebook-file-set-aside",
    "nbk-notebook-senders", "nbk-notebook-closed-notes", "nbk-notebook-waiting", "nbk-notebook-lost",
    "nbk-notebook-waits-search", "nbk-notebook-waits-cards", "nbk-notebook-waits-file",
    "nbk-notebook-cards-gone", "nbk-notebook-missing", "nbk-notebook-missing-unsure", "nbk-notebook-long", "nbk-add-bitcoin-used",
    "nbk-add-bitcoin-used-anyway", "nbk-add-bitcoin-shown-again", "nbk-add-bitcoin-incoming",
    "nbk-add-bitcoin-none", "nbk-add-bitcoin-locked", "nbk-add-bitcoin-long",
    // Writing, reviewing, sending: `fixture_notebooks_write::STATES`.
    "nbk-notebook-faster", "nbk-write-empty", "nbk-write-several", "nbk-write-public",
    "nbk-write-one-without-card", "nbk-write-address", "nbk-write-myself", "nbk-write-password",
    "nbk-write-password-weak", "nbk-write-bring-card", "nbk-write-bring-card-on", "nbk-write-high-fee", "nbk-write-used-before",
    "nbk-write-too-long", "nbk-write-no-bitcoin", "nbk-write-waits", "nbk-write-locked",
    "nbk-write-no-longer-private", "nbk-write-long", "nbk-review-first", "nbk-review-public",
    "nbk-review-public-nobody", "nbk-review-first-public", "nbk-review-myself", "nbk-review-password",
    "nbk-review-brings-card", "nbk-review-high-fee", "nbk-review-waits-own", "nbk-review-waits-others",
    "nbk-review-new-chain", "nbk-review-pay-again", "nbk-review-locked-until", "nbk-review-send-again",
    "nbk-review-higher-fee", "nbk-review-stays", "nbk-review-problem", "nbk-review-text-not-shown",
    "nbk-review-long", "nbk-sent-sending", "nbk-sent-not-sure", "nbk-sent-server-refused",
    "nbk-faster-too-low", "nbk-faster-in-a-block", "nbk-faster-not-the-newest",
    // Cards, contacts, one note, closing: `fixture_notebooks_cards::STATES`.
    "nbk-own-card-published", "nbk-own-card-none", "nbk-own-card-waits", "nbk-own-card-found",
    "nbk-own-card-restored", "nbk-own-card-record-first", "nbk-own-card-passed-on",
    "nbk-own-card-locked", "nbk-own-card-long", "nbk-record-card-first", "nbk-record-card-again",
    "nbk-record-card-gone-cards", "nbk-record-card-name-too-long", "nbk-record-card-pay-first",
    "nbk-record-card-no-bitcoin", "nbk-record-card-locked", "nbk-record-card-sats-first", "nbk-card-settings-off",
    "nbk-card-settings-turn-off", "nbk-card-settings-after-restore",
    "nbk-card-settings-without-proof", "nbk-card-settings-sats-first", "nbk-contacts-empty",
    "nbk-contacts-long", "nbk-add-contact-paste", "nbk-add-contact-looking",
    "nbk-add-contact-same-name", "nbk-add-contact-next-card", "nbk-add-contact-next-not-taken",
    "nbk-add-contact-own", "nbk-add-contact-held", "nbk-add-contact-old",
    "nbk-add-contact-of-contact", "nbk-add-contact-takes",
    "nbk-add-contact-takes-not-compared", "nbk-add-contact-look-again",
    "nbk-add-contact-unreadable", "nbk-add-contact-waits", "nbk-add-contact-no-name",
    "nbk-add-contact-locked", "nbk-add-contact-long", "nbk-contact-compared", "nbk-contact-stopped",
    "nbk-contact-stopped-before", "nbk-contact-same-notebook", "nbk-contact-broken",
    "nbk-contact-ended", "nbk-contact-new-name", "nbk-contact-remove", "nbk-contact-words-differ",
    "nbk-contact-locked", "nbk-compare-locked", "nbk-note-page-not-compared", "nbk-note-page-says",
    "nbk-note-page-unknown", "nbk-note-page-pick", "nbk-note-page-verified", "nbk-note-page-picked",
    "nbk-note-page-about", "nbk-note-page-about-unknown", "nbk-note-page-waiting",
    "nbk-note-page-names-another", "nbk-note-page-own", "nbk-note-page-locked",
    "nbk-note-page-marked-waiting", "nbk-note-page-asks-password", "nbk-note-page-wrong-password",
    "nbk-note-page-no-memory", "nbk-note-page-opening", "nbk-note-page-look-again",
    "nbk-note-page-opened", "nbk-note-page-closed-again",
    "nbk-close-not-chosen", "nbk-close-address", "nbk-close-bad-address", "nbk-close-waiting",
    "nbk-close-join-first", "nbk-close-wait-for-a-block", "nbk-close-search-first",
    "nbk-close-locked",
    "nbk-close-pay-again", "nbk-close-preparing", "nbk-close-join-preparing", "nbk-close-estimating", "nbk-close-only-address",
    "nbk-close-server-missing", "nbk-close-no-bitcoin", "nbk-close-waits", "nbk-close-nothing-known",
    "nbk-close-long",
    "nbk-step-review-hash", "nbk-step-review-asked",
    "nbk-step-review-note-and-card", "nbk-step-review-end", "nbk-step-review-end-address",
    "nbk-step-review-join", "nbk-step-review-received", "nbk-step-review-wrong",
    "nbk-bitcoin-not-known", "nbk-bitcoin-empty", "nbk-bitcoin-long",
    "nbk-bitcoin-searching", "nbk-bitcoin-first-search", "nbk-bitcoin-unreachable",
    "nbk-bitcoin-end-not-seen", "nbk-bitcoin-none-found", "nbk-bitcoin-more",
    "nbk-bitcoin-not-asked", "nbk-bitcoin-locked",
    "nbk-received-sats-too-small",
    "nbk-received-sats-nothing", "nbk-received-sats-more-steps",
    "nbk-received-sats-wait-for-a-block", "nbk-received-sats-not-asked",
    "nbk-received-sats-pay-again", "nbk-backup-words",
];

/// The kebab-case fixture name of a route.
pub fn route_name(r: Route) -> &'static str {
    SCREENS.iter().find(|(x, _)| *x == r).map(|(_, n)| *n).unwrap_or("?")
}

/// Route of a screen fixture name.
pub fn route_by_name(name: &str) -> Option<Route> {
    SCREENS.iter().find(|(_, n)| *n == name).map(|(r, _)| *r)
}

/// All fixture names: the 47 screens, then the modals, then [`VARIANTS`].
pub fn fixture_names() -> &'static [&'static str] {
    NAMES
}

const NAMES: &[&str] = &[
    "onboarding", "import-key", "backup-words", "quiz", "home", "note", "compose", "contacts",
    "settings", "account-picker", "coins", "activity", "funding-wallet", "export-psbt",
    "import-signed-psbt", "funding-wallets", "sweep", "notebooks", "public-keys", "private-keys",
    "pay-from", "change", "terms", "info", "confirm", "entropy-source", "dice", "quantum-keys",
    "modal-scanning", "modal-fund-rename", "modal-rename-address", "modal-nb-rename",
    "modal-confirm-remove-address", "modal-dice-clear-confirm", "modal-pq-backup-confirm",
    "modal-pq-replace-confirm", "modal-pq-export-private-confirm", "modal-pq-imported-private",
    "modal-reset-confirm", "modal-oversize", "modal-bump-dialog", "modal-qr-zoom", "modal-toast",
    "modal-splash", "modal-onboarding-replace-confirm", "modal-import-question",
    "modal-ask-google-backup", "modal-replace-google-backup", "modal-remove-other-google-backup", "modal-restore-from-backup", "terms-accept", "onboarding-saved-key", "quiz-one-wrong", "import-key-valid",
    "import-key-invalid", "account-picker-switch", "account-picker-loading", "note-own-pending",
    "note-sent-two-recipients", "note-received-unconfirmed", "note-locked", "note-orphaned",
    "home-only-filter", "home-filtered-empty", "import-key-incomplete", "settings-core-node",
    "settings-electrum-node", "contacts-sweep", "contacts-manage", "contacts-empty", "contacts-invalid-address",
    "settings-core-unreachable", "settings-core-rejected", "settings-custom-node-set",
    "pay-from-coins", "compose-public", "coins-spending", "sweep-ready", "consolidate-ready",
    "funding-wallets-empty", "funding-wallet-blank",
    "funding-wallet-invalid", "export-psbt-multiframe", "import-signed-psbt-error",
    "scanner-contact", "scanner-change", "scanner-funding", "scanner-psbt-progress",
    "change-custom", "scanner-import-key",
        "confirm-private", "onboarding-key-lost",
    "private-keys-hidden", "private-keys-recovery", "private-keys-wif", "quantum-keys-no-key", "quantum-keys-has-key",
    "onboarding-busy",
    "compose-self-ready", "compose-self-off", "compose-self-checking", "compose-self-unread", "compose-self-lost",
    "quantum-keys-lost",
    "dice-mixed-empty", "dice-mixed", "dice-only", "dice-only-pattern",
    "import-question-repeated", "import-question-replace",
    "welcome-removing-previous-key", "welcome-saved-key-from-backup", "welcome-saved-key-backup-no-lock", "welcome-saved-key-backup-damaged", "modal-replace-saved-key-backup-no-lock",
    "backup-words-google-checking", "backup-words-google-on", "backup-words-google-no-lock", "backup-words-google-not-ready",
    "import-google-no-play-services", "import-google-off", "import-google-not-ready", "settings-google-on",
    "settings-google-on-no-play-services", "settings-google-on-not-ready", "settings-google-off", "settings-google-off-no-lock",
    "settings-google-off-not-ready", "settings-google-copy-from-before", "settings-google-saving", "settings-google-removing",
    "settings-google-removing-unknown", "settings-google-removing-no-lock", "settings-google-removed", "settings-google-different-key",
    "settings-google-unreadable", "settings-erase-checking", "settings-erase-too-long", "settings-erase-not-saved", "settings-erase-not-confirmed",
    "modal-ask-google-backup-copy-there",
    "modal-restore-from-backup-test-key", "modal-restore-from-backup-account-refused", "modal-restore-from-backup-network-refused",
    "modal-restore-from-backup-confirming", "welcome-restore-ended", "welcome-restore-not-stored", "welcome-restore-stored-not-opened",
    "nbk-list", "nbk-notebook", "nbk-add-bitcoin", "nbk-list-empty", "nbk-list-searching",
    "nbk-list-search-stopped", "nbk-list-states", "nbk-list-locked", "nbk-list-two-unused",
    "nbk-list-making", "nbk-list-archived", "nbk-list-long", "nbk-notebook-empty",
    "nbk-notebook-searching", "nbk-notebook-search-stopped", "nbk-notebook-server-searching",
    "nbk-notebook-unreachable", "nbk-notebook-node-too-old", "nbk-notebook-node-deleted-blocks",
    "nbk-notebook-locked", "nbk-notebook-opening", "nbk-notebook-newer-app",
    "nbk-notebook-file-missing", "nbk-notebook-file-set-aside", "nbk-notebook-senders",
    "nbk-notebook-closed-notes", "nbk-notebook-waiting", "nbk-notebook-lost",
    "nbk-notebook-waits-search", "nbk-notebook-waits-cards", "nbk-notebook-waits-file",
    "nbk-notebook-cards-gone", "nbk-notebook-missing", "nbk-notebook-missing-unsure", "nbk-notebook-long", "nbk-add-bitcoin-used",
    "nbk-add-bitcoin-used-anyway", "nbk-add-bitcoin-shown-again", "nbk-add-bitcoin-incoming",
    "nbk-add-bitcoin-none", "nbk-add-bitcoin-locked", "nbk-add-bitcoin-long",
    "nbk-write", "nbk-review", "nbk-sent", "nbk-faster", "nbk-notebook-faster", "nbk-write-empty",
    "nbk-write-several", "nbk-write-public", "nbk-write-one-without-card", "nbk-write-address",
    "nbk-write-myself", "nbk-write-password", "nbk-write-password-weak", "nbk-write-bring-card",
    "nbk-write-bring-card-on",
    "nbk-write-high-fee", "nbk-write-used-before", "nbk-write-too-long", "nbk-write-no-bitcoin",
    "nbk-write-waits", "nbk-write-locked", "nbk-write-no-longer-private", "nbk-write-long",
    "nbk-review-first", "nbk-review-public", "nbk-review-public-nobody", "nbk-review-first-public",
    "nbk-review-myself", "nbk-review-password", "nbk-review-brings-card", "nbk-review-high-fee",
    "nbk-review-waits-own", "nbk-review-waits-others", "nbk-review-new-chain", "nbk-review-pay-again",
    "nbk-review-locked-until", "nbk-review-send-again", "nbk-review-higher-fee", "nbk-review-stays",
    "nbk-review-problem", "nbk-review-text-not-shown", "nbk-review-long", "nbk-sent-sending",
    "nbk-sent-not-sure", "nbk-sent-server-refused", "nbk-faster-too-low", "nbk-faster-in-a-block",
    "nbk-faster-not-the-newest",
    "nbk-own-card", "nbk-record-card", "nbk-card-settings", "nbk-contacts", "nbk-add-contact",
    "nbk-contact", "nbk-compare", "nbk-note-page", "nbk-close", "nbk-step-review", "nbk-bitcoin",
    "nbk-received-sats", "nbk-own-card-published", "nbk-own-card-none", "nbk-own-card-waits",
    "nbk-own-card-found", "nbk-own-card-restored", "nbk-own-card-record-first",
    "nbk-own-card-passed-on", "nbk-own-card-locked", "nbk-own-card-long", "nbk-record-card-first",
    "nbk-record-card-again", "nbk-record-card-gone-cards", "nbk-record-card-name-too-long",
    "nbk-record-card-pay-first", "nbk-record-card-no-bitcoin", "nbk-record-card-locked", "nbk-record-card-sats-first",
    "nbk-card-settings-off", "nbk-card-settings-turn-off", "nbk-card-settings-after-restore",
    "nbk-card-settings-without-proof", "nbk-card-settings-sats-first", "nbk-contacts-empty",
    "nbk-contacts-long", "nbk-add-contact-paste", "nbk-add-contact-looking",
    "nbk-add-contact-same-name", "nbk-add-contact-next-card", "nbk-add-contact-next-not-taken",
    "nbk-add-contact-own", "nbk-add-contact-held", "nbk-add-contact-old",
    "nbk-add-contact-of-contact", "nbk-add-contact-takes",
    "nbk-add-contact-takes-not-compared", "nbk-add-contact-look-again",
    "nbk-add-contact-unreadable", "nbk-add-contact-waits", "nbk-add-contact-no-name",
    "nbk-add-contact-locked", "nbk-add-contact-long", "nbk-contact-compared", "nbk-contact-stopped",
    "nbk-contact-stopped-before", "nbk-contact-same-notebook", "nbk-contact-broken",
    "nbk-contact-ended", "nbk-contact-new-name", "nbk-contact-remove", "nbk-contact-words-differ",
    "nbk-contact-locked", "nbk-compare-locked", "nbk-note-page-not-compared", "nbk-note-page-says",
    "nbk-note-page-unknown", "nbk-note-page-pick", "nbk-note-page-verified", "nbk-note-page-picked",
    "nbk-note-page-about", "nbk-note-page-about-unknown", "nbk-note-page-waiting",
    "nbk-note-page-names-another", "nbk-note-page-own", "nbk-note-page-locked",
    "nbk-note-page-marked-waiting", "nbk-note-page-asks-password", "nbk-note-page-wrong-password",
    "nbk-note-page-no-memory", "nbk-note-page-opening", "nbk-note-page-look-again",
    "nbk-note-page-opened", "nbk-note-page-closed-again",
    "nbk-close-not-chosen", "nbk-close-address", "nbk-close-bad-address", "nbk-close-waiting",
    "nbk-close-join-first", "nbk-close-wait-for-a-block", "nbk-close-search-first",
    "nbk-close-locked",
    "nbk-close-pay-again", "nbk-close-preparing", "nbk-close-join-preparing", "nbk-close-estimating", "nbk-close-only-address",
    "nbk-close-server-missing", "nbk-close-no-bitcoin", "nbk-close-waits", "nbk-close-nothing-known",
    "nbk-close-long",
    "nbk-step-review-hash", "nbk-step-review-asked",
    "nbk-step-review-note-and-card", "nbk-step-review-end", "nbk-step-review-end-address",
    "nbk-step-review-join", "nbk-step-review-received", "nbk-step-review-wrong",
    "nbk-bitcoin-not-known", "nbk-bitcoin-empty", "nbk-bitcoin-long",
    "nbk-bitcoin-searching", "nbk-bitcoin-first-search", "nbk-bitcoin-unreachable",
    "nbk-bitcoin-end-not-seen", "nbk-bitcoin-none-found", "nbk-bitcoin-more",
    "nbk-bitcoin-not-asked", "nbk-bitcoin-locked",
    "nbk-received-sats-too-small",
    "nbk-received-sats-nothing", "nbk-received-sats-more-steps",
    "nbk-received-sats-wait-for-a-block", "nbk-received-sats-not-asked",
    "nbk-received-sats-pay-again", "nbk-backup-words",
];

/// Which modals `ui/app.slint` would draw for these views, by fixture name.
/// Mirrors its `if …: …Modal { }` conditions (the private-key reveal is a
/// state of the export-private modal and reports as its own name).
pub fn open_modals(v: &Views) -> Vec<Modal> {
    let mut out = Vec::new();
    let u = &v.ui;
    if u.scanning {
        out.push(Modal::Scanning);
    }
    if !u.fund_rename_id.is_empty() {
        out.push(Modal::FundRename);
    }
    if !u.rename_address.is_empty() {
        out.push(Modal::RenameAddress);
    }
    if u.nb_rename_index >= 0 {
        out.push(Modal::NbRename);
    }
    if !u.confirm_remove_address.is_empty() {
        out.push(Modal::ConfirmRemoveAddress);
    }
    if u.show_dice_clear_confirm {
        out.push(Modal::DiceClearConfirm);
    }
    if u.pq_show_backup_confirm {
        out.push(Modal::PqBackupConfirm);
    }
    if u.pq_show_replace_confirm {
        out.push(Modal::PqReplaceConfirm);
    }
    if u.pq_show_export_private_confirm {
        out.push(if v.modals.pq_imported_private_value.is_empty() {
            Modal::PqExportPrivateConfirm
        } else {
            Modal::PqImportedPrivate
        });
    }
    if u.show_reset_confirm {
        out.push(Modal::ResetConfirm);
    }
    if u.show_oversize_modal {
        out.push(Modal::Oversize);
    }
    if u.show_bump_dialog {
        out.push(Modal::BumpDialog);
    }
    if u.qr_zoom_open {
        out.push(Modal::QrZoom);
    }
    if u.toast_open {
        out.push(Modal::Toast);
    }
    if !v.modals.ready {
        out.push(Modal::Splash);
    }
    if v.onboarding.pending_create_words > 0 {
        out.push(Modal::OnboardingReplaceConfirm);
    }
    if u.import_question != crate::ImportQuestion::None {
        out.push(Modal::ImportQuestion);
    }
    if u.show_cloud_backup_ask {
        out.push(Modal::AskGoogleBackup);
    }
    if u.show_replace_cloud_backup {
        out.push(Modal::ReplaceGoogleBackup);
    }
    if u.show_remove_other_cloud_backup {
        out.push(Modal::RemoveOtherGoogleBackup);
    }
    if u.show_restore_from_backup {
        out.push(Modal::RestoreFromBackup);
    }
    out
}

/// The fixture called `name`, or `None` for an unknown name.
pub fn fixture(name: &str) -> Option<Views> {
    if let Some(route) = route_by_name(name) {
        let mut v = base();
        v.ui.screen = route;
        screen_data(&mut v);
        return Some(v);
    }
    if name == "terms-accept" {
        let mut v = base();
        v.ui.screen = Route::Terms;
        v.ui.terms_accept_mode = true;
        return Some(v);
    }
    if let Some(mut v) = variant(name) {
        // The one fixture that is meant to have no contacts.
        if name != "contacts-empty" {
            screen_data(&mut v);
        }
        return Some(v);
    }
    modal(name)
}

/// The dice screen after `count` rolls, for 24 words, with the device's
/// randomness mixed in.
fn dice_mixed(v: &mut Views, count: i32) {
    v.ui.screen = Route::Dice;
    v.ui.new_word_count = 24;
    v.ui.dice_count = count;
    v.dice.dice_mode = crate::DiceMode::Mixed;
    v.dice.dice_needed = 0;
    v.dice.dice_goal = 99;
    v.dice.dice_missing = 0;
    v.dice.dice_ready = true;
}

/// The same with the dice only. The fingerprint is made up.
fn dice_only(v: &mut Views, count: i32) {
    v.ui.screen = Route::Dice;
    v.ui.new_word_count = 24;
    v.ui.dice_count = count;
    v.ui.dice_hash = "9f2c41d7a0b83e5c61f4d2a7b9083ce1".into();
    v.dice.dice_hash2 = "4a7e10c5d83b92f6a1e0c47d5b2983fa".into();
    v.dice.dice_mode = crate::DiceMode::DiceOnly;
    v.dice.dice_needed = 99;
    v.dice.dice_goal = 99;
    v.dice.dice_missing = (99 - count).max(0);
    v.dice.dice_ready = count >= 99;
}

/// Three words over and over; not a valid phrase (its checksum is wrong).
const REPEATED_WORDS: &str = "zebra ocean zebra ladder ocean zebra ladder zebra ocean zebra ladder zebra";

/// The import screen with `words` typed and stopped at `question`.
fn import_question(v: &mut Views, words: &str, question: crate::ImportQuestion) {
    v.ui.screen = Route::ImportKey;
    v.import_key.import_text = words.into();
    v.import_key.import_feedback = "12-word recovery phrase · OK — opens your notebooks".into();
    v.import_key.import_feedback_ok = true;
    v.import_key.import_ready = true;
    v.import_key.import_feedback_kind = crate::ImportFeedbackKind::Valid("12-word recovery phrase".into());
    v.ui.import_question = question;
}

/// Welcome with a saved key that only the cloud backup holds.
fn saved_key_from_backup(v: &mut Views) {
    v.ui.screen = Route::Onboarding;
    v.onboarding.saved_key_present = true;
    v.onboarding.saved_key_from_backup = true;
    v.onboarding.saved_key_note = crate::copy::saved_key_from_backup_note(true);
    v.onboarding.set_create_replaces_saved(true);
    v.onboarding.create_replace_warning = crate::copy::SAVED_KEY_BACKUP_REPLACE_WARNING.into();
}

/// The two questions about a key read from the backup, over Welcome.
fn restore_questions(v: &mut Views, network: &str) {
    saved_key_from_backup(v);
    v.ui.show_restore_from_backup = true;
    v.ui.restore_network = network.into();
    v.ui.restore_networks = ["mainnet", "testnet4", "signet", "regtest"].map(String::from).into();
}

/// The fixtures of a restore from the backup; false for another name.
fn restore(v: &mut Views, name: &str) -> bool {
    use crate::copy::*;
    match name {
        // A recovery phrase, which names no network.
        "modal-restore-from-backup" => restore_questions(v, "mainnet"),
        "modal-restore-from-backup-test-key" => restore_questions(v, "testnet4"),
        "modal-restore-from-backup-account-refused" => {
            restore_questions(v, "mainnet");
            v.ui.restore_refused = RESTORE_ACCOUNT_REFUSED.into();
        }
        "modal-restore-from-backup-network-refused" => {
            restore_questions(v, "testnet4");
            v.ui.restore_refused = RESTORE_NETWORK_REFUSED.into();
        }
        "modal-restore-from-backup-confirming" => {
            restore_questions(v, "mainnet");
            v.ui.restore_confirming = true;
        }
        "welcome-restore-ended" => {
            saved_key_from_backup(v);
            v.ui.status = RESTORE_ENDED.into();
        }
        "welcome-restore-not-stored" => {
            saved_key_from_backup(v);
            v.ui.status = KEY_NOT_SAVED_LOCKED.into();
        }
        // This phone's own key from now on: the line about it is the client's own.
        "welcome-restore-stored-not-opened" => {
            v.ui.screen = Route::Onboarding;
            v.onboarding.saved_key_present = true;
            v.onboarding.set_create_replaces_saved(true);
            v.ui.status = RESTORE_STORED_NOT_OPENED.into();
        }
        _ => return false,
    }
    true
}

/// The Google backup switch: `enabled`, `on` and the text of its state.
fn google_switch(v: &mut Views, screen: Route, enabled: bool, on: bool, note: &str) {
    v.ui.screen = screen;
    v.ui.cloud_backup_label = crate::copy::GOOGLE_BACKUP_SWITCH.into();
    v.ui.icloud_enabled = enabled;
    v.ui.icloud_backup = on;
    v.ui.cloud_backup_note = note.into();
}

/// The Google backup fixtures; false for another name.
#[rustfmt::skip]
fn google_backup(v: &mut Views, name: &str) -> bool {
    use crate::copy::*;
    use Route::{BackupWords, ImportKey, Settings};
    match name {
        "backup-words-google-checking" => google_switch(v, BackupWords, false, false, GOOGLE_CHECKING),
        "backup-words-google-on" => google_switch(v, BackupWords, true, true, GOOGLE_ON_FIRST_RUN),
        "backup-words-google-no-lock" => {
            google_switch(v, BackupWords, false, false, GOOGLE_NO_LOCK_FIRST_RUN);
            v.ui.cloud_backup_can_set_lock = true;
        }
        "backup-words-google-not-ready" => google_switch(v, BackupWords, false, false, GOOGLE_NOT_READY),
        "import-google-no-play-services" => google_switch(v, ImportKey, false, false, GOOGLE_NO_PLAY_SERVICES),
        "import-google-off" => google_switch(v, ImportKey, true, false, GOOGLE_OFF_NEVER),
        "import-google-not-ready" => google_switch(v, ImportKey, false, false, GOOGLE_NOT_READY),
        "settings-google-on" => {
            google_switch(v, Settings, true, true, GOOGLE_ON_SETTINGS);
            v.ui.cloud_backup_info = GOOGLE_ON_SETTINGS_DETAIL.into();
        }
        "settings-google-on-no-play-services" => {
            google_switch(v, Settings, false, false, GOOGLE_NO_PLAY_SERVICES_INTENT_ON);
            v.ui.cloud_backup_info = GOOGLE_ON_SETTINGS_DETAIL.into();
            v.ui.cloud_backup_can_keep_off = true;
        }
        // Right after a restore: the copy is there, and the choice is on though the switch shows off.
        "settings-google-on-not-ready" => {
            google_switch(v, Settings, false, false, &format!("{GOOGLE_NOT_READY} {GOOGLE_NOT_READY_COPY_KEPT}"));
            v.ui.cloud_backup_info = GOOGLE_ON_SETTINGS_DETAIL.into();
            v.ui.cloud_backup_can_keep_off = true;
        }
        "settings-google-off" => google_switch(v, Settings, true, false, GOOGLE_OFF_NEVER),
        "settings-google-off-no-lock" => {
            google_switch(v, Settings, false, false, GOOGLE_NO_LOCK_SETTINGS);
            v.ui.cloud_backup_can_set_lock = true;
        }
        "settings-google-off-not-ready" => google_switch(v, Settings, false, false, GOOGLE_NOT_READY),
        "settings-google-copy-from-before" => {
            google_switch(v, Settings, true, false, GOOGLE_COPY_FROM_BEFORE);
            v.ui.cloud_backup_can_keep_off = true;
        }
        "settings-google-saving" => {
            google_switch(v, Settings, true, true, GOOGLE_SAVING);
            v.ui.cloud_backup_info = GOOGLE_ON_SETTINGS_DETAIL.into();
        }
        // Turned off by the user.
        "settings-google-removing" => google_switch(v, Settings, true, false, GOOGLE_REMOVING),
        "settings-google-removing-unknown" => google_switch(v, Settings, false, false, GOOGLE_REMOVING),
        // Removed because the screen lock is gone; the choice is still on.
        "settings-google-removing-no-lock" => {
            google_switch(v, Settings, false, false, GOOGLE_REMOVING_NO_LOCK);
            v.ui.cloud_backup_info = GOOGLE_ON_NO_LOCK_DETAIL.into();
            v.ui.cloud_backup_removing = true;
            v.ui.cloud_backup_can_set_lock = true;
            v.ui.cloud_backup_can_keep_off = true;
        }
        "settings-google-removed" => google_switch(v, Settings, true, false, GOOGLE_REMOVED),
        "settings-google-different-key" | "modal-replace-google-backup" | "modal-remove-other-google-backup" => {
            google_switch(v, Settings, true, false, GOOGLE_DIFFERENT_KEY);
            v.ui.cloud_backup_other_key = true;
            v.ui.show_replace_cloud_backup = name == "modal-replace-google-backup";
            v.ui.show_remove_other_cloud_backup = name == "modal-remove-other-google-backup";
        }
        "settings-google-unreadable" => {
            google_switch(v, Settings, true, false, GOOGLE_UNREADABLE);
            v.ui.cloud_backup_other_key = true;
        }
        "settings-erase-checking" | "settings-erase-too-long" | "settings-erase-not-saved" | "settings-erase-not-confirmed" => {
            google_switch(v, Settings, true, true, GOOGLE_ON_SETTINGS);
            v.ui.cloud_backup_info = GOOGLE_ON_SETTINGS_DETAIL.into();
            v.ui.status = match name {
                "settings-erase-checking" => ERASE_CHECKING,
                "settings-erase-too-long" => ERASE_CHECK_TOO_LONG,
                "settings-erase-not-saved" => ERASE_NOT_STARTED,
                _ => KEYS_NOT_ERASED,
            }
            .into();
            v.ui.status_erase_failed = is_failed_erase(&v.ui.status);
        }
        "modal-ask-google-backup" | "modal-ask-google-backup-copy-there" => {
            let there = name == "modal-ask-google-backup-copy-there";
            google_switch(v, Route::Notebooks, true, false, if there { GOOGLE_COPY_FROM_BEFORE } else { GOOGLE_OFF_NEVER });
            v.ui.cloud_backup_can_keep_off = there;
            v.ui.show_cloud_backup_ask = true;
            v.ui.cloud_backup_ask_body = if there { GOOGLE_ASK_BODY_COPY_THERE } else { GOOGLE_ASK_BODY }.into();
        }
        _ => return false,
    }
    // As the shell says it: with a wallet open, unless it is known that there is no copy and none was removed here.
    let no_copy = ["settings-google-off", "settings-google-off-no-lock", "settings-google-off-not-ready",
        "settings-google-different-key", "modal-replace-google-backup", "modal-remove-other-google-backup", "modal-ask-google-backup"];
    v.ui.cloud_backup_copy_may_be_there = !matches!(v.ui.screen, BackupWords | ImportKey) && !no_copy.contains(&name);
    true
}

/// The screen-state variants after `terms-accept` (see [`VARIANTS`]).
fn variant(name: &str) -> Option<Views> {
    let mut v = base();
    if crate::fixture_notebooks::state(&mut v, name) || crate::fixture_notebooks_write::state(&mut v, name)
        || crate::fixture_notebooks_cards::state(&mut v, name)
    {
        return Some(v);
    }
    match name {
        "onboarding-saved-key" => {
            v.ui.screen = Route::Onboarding;
            v.onboarding.saved_key_present = true;
            v.onboarding.set_create_replaces_saved(true);
        }
        "welcome-removing-previous-key" => {
            v.ui.screen = Route::Onboarding;
            v.onboarding.saved_key_note = crate::copy::GOOGLE_REMOVING_PREVIOUS.into();
        }
        "welcome-saved-key-from-backup" => saved_key_from_backup(&mut v),
        "welcome-saved-key-backup-no-lock" => {
            saved_key_from_backup(&mut v);
            v.onboarding.saved_key_note = crate::copy::saved_key_from_backup_note(false);
            v.onboarding.saved_key_blocked_reason = crate::copy::SAVED_KEY_BACKUP_NO_LOCK.into();
        }
        "welcome-saved-key-backup-damaged" => {
            saved_key_from_backup(&mut v);
            v.onboarding.saved_key_note = crate::copy::SAVED_KEY_BACKUP_DAMAGED.into();
            v.onboarding.saved_key_damaged = true;
        }
        "modal-replace-saved-key-backup-no-lock" => {
            saved_key_from_backup(&mut v);
            v.onboarding.saved_key_note = crate::copy::saved_key_from_backup_note(false);
            v.onboarding.saved_key_blocked_reason = crate::copy::SAVED_KEY_BACKUP_NO_LOCK.into();
            v.onboarding.create_replace_warning = format!(
                "{}\n\n{}",
                crate::copy::SAVED_KEY_BACKUP_REPLACE_NO_LOCK,
                crate::copy::SAVED_KEY_BACKUP_REPLACE_WARNING
            );
            v.onboarding.pending_create_words = 24;
        }
        _ if google_backup(&mut v, name) || restore(&mut v, name) => {}
        "onboarding-busy" => {
            v.ui.screen = Route::Onboarding;
            v.onboarding.saved_key_present = true;
            v.onboarding.set_create_replaces_saved(true);
            v.onboarding.welcome_busy = true;
        }
        "onboarding-key-lost" => {
            v.ui.screen = Route::Onboarding;
            v.onboarding.saved_key_present = false;
            v.onboarding.set_key_lost();
            v.onboarding.set_create_replaces_saved(true);
        }
        "quiz-one-wrong" => {
            v.ui.screen = Route::Quiz;
            v.quiz.quiz_answer = "thank wave pledge".into();
            v.quiz.quiz_wrong_positions = vec![7];
            v.ui.status = "mismatch — check your written words and try again".into();
        }
        "import-key-valid" => {
            v.ui.screen = Route::ImportKey;
            v.import_key.import_text = BACKUP_PHRASE.into();
            v.import_key.import_feedback = "12-word recovery phrase · OK — opens your notebooks".into();
            v.import_key.import_feedback_ok = true;
            v.import_key.import_ready = true;
            v.import_key.import_feedback_kind =
                crate::ImportFeedbackKind::Valid("12-word recovery phrase".into());
        }
        "import-key-invalid" => {
            // A phrase with a word that is not in the list: plain language,
            // no word named, no position.
            v.ui.screen = Route::ImportKey;
            v.import_key.import_text = "legal winner thank yellow zzzz".into();
            let msg = "This isn't a valid recovery phrase. Check each word for typos.";
            v.import_key.import_feedback = msg.into();
            v.import_key.import_feedback_ok = false;
            v.import_key.import_ready = false;
            v.import_key.import_feedback_kind = crate::ImportFeedbackKind::Invalid(msg.into());
        }
        "import-key-incomplete" => {
            v.ui.screen = Route::ImportKey;
            v.import_key.import_text = "legal winner thank".into();
            v.import_key.import_feedback = "3 of 12 words".into();
            v.import_key.import_feedback_ok = false;
            v.import_key.import_ready = false;
            v.import_key.import_feedback_kind = crate::ImportFeedbackKind::Incomplete("3 of 12 words".into());
        }
        "settings-core-node" => {
            v.ui.screen = Route::Settings;
            // Regtest offers no preset: [Bitcoin Core, Electrum server, Custom…].
            v.ui.node_index = 0;
            v.ui.node_is_core = true;
            v.ui.node_backend_label = "Bitcoin Core".into();
            v.ui.node_address_text = "192.168.1.10:18443".into();
            v.settings.node_core_user = "fixture-user".into();
            // A made-up placeholder, never a real credential.
            v.settings.node_core_pass = "fixture-not-a-password".into();
            v.settings.node_core_save_creds = true;
            v.settings.node_health_text = crate::copy::core_connected(4603);
            v.settings.node_health_caveat = crate::copy::CAVEAT_NO_TXINDEX.into();
            v.ui.node_health_warn = true;
        }
        "settings-electrum-node" => {
            v.ui.screen = Route::Settings;
            v.ui.node_index = 1;
            v.ui.node_is_electrum = true;
            v.ui.node_backend_label = "Electrum server".into();
            v.ui.node_address_text = "192.168.1.10:60401".into();
            v.settings.node_health_text = crate::copy::electrum_connected("electrs 0.10.9", 4603);
            v.ui.node_health_warn = false;
            v.settings.compose_default_fee_tier = "custom".into();
            v.settings.compose_default_fee_rate = "3".into();
        }
        "pay-from-coins" => {
            // Pay-from, notebook section expanded, shaped like
            // `payfrom_panel_coins("notebook")`: store coins by ascending
            // value; the title and the section balance (`balance_text_for`
            // is the store's balance, 8,000 + 20,000) are derived from the
            // same numbers. No change-chain coin here: the real balance
            // does not count one, so a fixture with one contradicts itself.
            v.ui.screen = Route::PayFrom;
            v.ui.pay_from = "notebook".into();
            let coin = |seed: u64, value: &str, confirmed: bool, selected: bool, tag: &str| SpendCoin {
                outpoint: format!("{}:0", txid(seed)).into(),
                value: value.into(),
                confirmed,
                selected,
                txid_short: txid(seed)[..8].to_string().into(),
                explorer: String::new(),
                tag: tag.into(),
            };
            v.pay_from.nb_expanded = true;
            v.pay_from.nb_panel_coins = vec![
                coin(301, "8000", true, false, ""),
                coin(302, "20000", false, true, ""),
            ];
            v.pay_from.nb_panel_title = "1 coin selected · 20,000 sats".into();
            v.pay_from.funding_notebook_balance = "28,000 sats".into();
        }
        "coins-spending" => {
            // Coins on the spending-wallet segment: shaped like `update_spending_ui`
            // (balance line "<sats> sats · <n> coins", rows with a short address and
            // bare-digit value).
            v.ui.screen = Route::Coins;
            v.ui.spending_capable = true;
            v.ui.spending_enabled = true;
            v.ui.coins_segment = "spending".into();
            v.ui.spending_balance_line = "91,500 sats · 3 coins".into();
            let row = |a: &str, val: &str, st: &str| SpendingCoinItem { address: a.into(), value: val.into(), status: st.into() };
            v.coins.spending_coins_list = vec![
                row("bcrt1q8c6f…q3w9ds", "50000", "confirmed"),
                row("bcrt1qm2tz…x7kp4a", "36500", "confirmed"),
                row("bcrt1qv9ey…n0hj2c", "5000", "unconfirmed"),
            ];
        }
        "sweep-ready" | "consolidate-ready" => {
            // The form as `set_sweep_dest` / `open_notebook_consolidate` leave it, then
            // `update_sweep_screen`: tier Normal, the rate, the cost line, every coin
            // (value as bare digits, ascending) and the locktime panel closed.
            v.ui.screen = Route::Sweep;
            let consolidate = name == "consolidate-ready";
            v.ui.sweep_kind = if consolidate { "consolidate" } else { "sweep" }.into();
            v.ui.sweep_dest = if consolidate { A0 } else { SENDER_A }.into();
            v.sweep.sweep_to_label = if consolidate {
                format!("Consolidate within Daily notes · {}", addr_short(A0))
            } else {
                format!("Everything to: Contact A · {SENDER_A}")
            };
            v.sweep.sweep_dest_note = String::new();
            v.sweep.sweep_tier = 1;
            v.sweep.sweep_rate_text = "2".into();
            v.sweep.sweep_fund_external = false;
            v.sweep.sweep_inputs_expanded = false;
            v.sweep.sweep_locktime_mode = "tip".into();
            v.sweep.sweep_locktime_height = String::new();
            v.sweep.sweep_locktime_effective = "Locktime 146209 (chain height)".into();
            v.sweep.sweep_locktime_expanded = false;
            v.sweep.sweep_locktime_warn = String::new();
            let coin = |seed: u64, value: &str, confirmed: bool| SpendCoin {
                outpoint: format!("{}:0", txid(seed)),
                value: value.into(),
                confirmed,
                selected: true,
                txid_short: txid(seed)[..8].to_string(),
                explorer: format!("https://explorer.invalid/regtest/tx/{}", txid(seed)),
                tag: String::new(),
            };
            v.sweep.sweep_coins = vec![
                coin(304, "9870", false),
                coin(303, "52000", true),
                coin(302, "64220", true),
                coin(301, "120000", true),
            ];
            v.sweep.sweep_inputs_title = "Inputs · 4 coins · 246090 sats (all)".into();
            v.sweep.sweep_cost_line = if consolidate {
                "combines 4 coins → 1 · fee ~536 sats · keeps 245554".into()
            } else {
                "sweeps 246090 sats · fee ~290 sats · destination receives 245800".into()
            };
        }
        "compose-public" => {
            // The compose fixture with the visibility flipped to Public, and
            // every field `refresh_compose_pills` derives from it: the pill
            // and gear-card value, and the quantum pill and row, which are
            // muted and untappable off a private note (`pq_pill_state`).
            v.ui.screen = Route::Compose;
            v.compose.compose_private = false;
            v.compose.pill_visibility = "Public".into();
            v.compose.card_visibility_value = "Public".into();
            v.compose.pill_quantum = "PQ off".into();
            v.compose.pill_quantum_muted = true;
            v.compose.pill_quantum_tappable = false;
            v.compose.card_quantum_value = "PQ off".into();
            v.compose.card_quantum_muted = true;
        }
        "compose-self-ready" => compose_self(&mut v, QuantumKeyState::Ready, true),
        "compose-self-off" => compose_self(&mut v, QuantumKeyState::Ready, false),
        "compose-self-checking" => compose_self(&mut v, QuantumKeyState::Checking, true),
        "compose-self-unread" => compose_self(&mut v, QuantumKeyState::Unread, true),
        "compose-self-lost" => compose_self(&mut v, QuantumKeyState::Lost, true),
        "quantum-keys-lost" => {
            quantum_keys_variant(&mut v, false);
            v.ui.pq_import_fp = crate::copy::QUANTUM_KEY_LOST_CARD.into();
            v.quantum_keys.pq_import_error = crate::copy::QUANTUM_KEY_LOST_REMOVE.into();
            v.quantum_keys.pq_import_error_kind = QuantumMessageKind::KeyState;
            v.quantum_keys.pq_key_state = QuantumKeyState::Lost;
        }
        "dice-mixed-empty" => dice_mixed(&mut v, 0),
        "dice-mixed" => dice_mixed(&mut v, 12),
        "dice-only" => dice_only(&mut v, 46),
        "dice-only-pattern" => {
            dice_only(&mut v, 99);
            v.dice.dice_warning = crate::copy::DICE_PATTERN.into();
            v.dice.dice_warning_kind = crate::DiceWarningKind::Pattern;
        }
        "import-question-repeated" => {
            import_question(&mut v, REPEATED_WORDS, crate::ImportQuestion::RepeatedWords);
            v.ui.import_question_title = crate::copy::IMPORT_REPEATED_TITLE.into();
            v.ui.import_question_text = crate::copy::IMPORT_REPEATED_TEXT.into();
        }
        "import-question-replace" => {
            import_question(&mut v, REPEATED_WORDS, crate::ImportQuestion::ReplaceKey);
            v.onboarding.saved_key_present = true;
            v.onboarding.set_create_replaces_saved(true);
            v.ui.import_question_title = v.onboarding.create_replace_title.clone();
            v.ui.import_question_text = v.onboarding.create_replace_warning.clone();
        }
        "funding-wallets-empty" => {
            v.ui.screen = Route::FundingWallets;
            v.ui.funding_wallets = Vec::new();
        }
        "funding-wallet-blank" => {
            v.ui.screen = Route::FundingWallet;
            v.funding_wallet_screen.funding_descriptor = String::new();
            v.funding_wallet_screen.funding_feedback = String::new();
            v.funding_wallet_screen.funding_valid = false;
        }
        "funding-wallet-invalid" => {
            v.ui.screen = Route::FundingWallet;
            v.funding_wallet_screen.funding_descriptor = "tr(not-a-key)".into();
            v.funding_wallet_screen.funding_feedback = "not a valid descriptor, xpub or wallet export".into();
            v.funding_wallet_screen.funding_valid = false;
        }
        "export-psbt-multiframe" => {
            v.ui.screen = Route::ExportPsbt;
            v.export_psbt.psbt_frame_label = "frame 1 / 6".into();
        }
        "import-signed-psbt-error" => {
            v.ui.screen = Route::ImportSignedPsbt;
            v.ui.status = "import: this PSBT is not signed, or was not made by this app".into();
        }
        "change-custom" => {
            v.ui.screen = Route::Change;
            v.ui.change_choice = "custom".into();
        }
        "scanner-contact" | "scanner-change" | "scanner-funding" | "scanner-psbt-progress"
        | "scanner-import-key" => {
            let (screen, purpose, progress) = match name {
                "scanner-import-key" => (Route::ImportKey, crate::ScanPurpose::ImportKey, 0.0),
                "scanner-contact" => (Route::Contacts, crate::ScanPurpose::Contact, 0.0),
                "scanner-change" => (Route::Change, crate::ScanPurpose::Change, 0.0),
                "scanner-funding" => (Route::FundingWallet, crate::ScanPurpose::Funding, 0.0),
                _ => (Route::ImportSignedPsbt, crate::ScanPurpose::SignedPsbt, 0.5),
            };
            v.ui.screen = screen;
            v.ui.scanning = true;
            v.modals.scan_purpose = Some(purpose);
            v.modals.scan_secure = purpose.secure();
            v.modals.scan_hint = purpose.hint().into();
            v.modals.scan_progress = progress;
        }
        "contacts-empty" => {
            v.ui.screen = Route::Contacts;
            v.ui.contacts = Vec::new();
        }
        "contacts-invalid-address" => {
            v.ui.screen = Route::Contacts;
            v.ui.contacts = fixture_contacts();
            v.ui.contact_input = "bc1qnotanaddress".into();
            v.ui.status = crate::copy::invalid_address("regtest").into();
        }
        "settings-core-unreachable" | "settings-core-rejected" => {
            v.ui.screen = Route::Settings;
            v.ui.node_index = 0;
            v.ui.node_is_core = true;
            v.ui.node_backend_label = "Bitcoin Core".into();
            v.ui.node_address_text = "192.168.1.10:18443".into();
            v.settings.node_core_user = "fixture-user".into();
            v.settings.node_core_pass = "fixture-not-a-password".into();
            v.settings.node_health_text = if name == "settings-core-unreachable" {
                crate::copy::NODE_UNREACHABLE.to_string()
            } else {
                crate::copy::NODE_CREDENTIALS_REJECTED.to_string()
            };
            v.ui.node_health_warn = true;
        }
        "confirm-private" => {
            v.ui.screen = Route::Confirm;
            let c = &mut v.confirm;
            c.confirm_context = "Directed note · regtest".into();
            c.confirm_note = "Private note (encrypted)".into();
            c.confirm_note_plaintext = "Bring the spare hardware wallet on Thursday, and the cable that fits it.".into();
            c.confirm_private = true;
            c.confirm_readers = "Only you and \u{201c}Bob\u{201d} can read it.".into();
            if let Some(row) = c.confirm_outputs.iter_mut().find(|r| r.kind == "note") {
                row.title = "PNTE103·····································".into();
                row.subtitle = "OP_RETURN · PNTE note · encrypted · 131 bytes".into();
                row.detail = "504e5445313033".into();
            }
        }
        "settings-custom-node-set" => {
            v.ui.screen = Route::Settings;
            v.settings.node_custom_text = "https://mempool.example/api".into();
            v.settings.compose_default_gift = "100".into();
            v.settings.compose_default_gift_error = crate::copy::gift_below_dust(330);
        }
        "contacts-sweep" | "contacts-manage" => {
            v.ui.screen = Route::Contacts;
            v.ui.pick_mode = if name == "contacts-sweep" { "sweep" } else { "manage" }.into();
            v.ui.contacts = fixture_contacts();
        }
        "account-picker-switch" | "account-picker-loading" => {
            v.ui.screen = Route::AccountPicker;
            v.account_picker.account_pick_mode = "switch".into();
            v.account_picker.nb_create_name = String::new();
            let addrs = [A0, A1, A2, A3, A4, A0, A1, A2, A3, A4];
            v.account_picker.accounts = addrs
                .iter()
                .enumerate()
                .map(|(i, a)| AccountItem {
                    index: i as i32,
                    address: (*a).into(),
                    active: i == 1,
                    pill: String::new(),
                    balance: String::new(),
                })
                .collect();
            v.account_picker.account_page = 1;
            v.account_picker.accounts_can_load_more = true;
            v.account_picker.accounts_loading = name == "account-picker-loading";
        }
        "note-own-pending" | "note-sent-two-recipients" | "note-received-unconfirmed" | "note-locked"
        | "note-orphaned" => {
            note_variant(&mut v, name);
        }
        "home-only-filter" => {
            v.ui.screen = Route::Home;
            // Only Contact A is chosen; the notebook's own key is always
            // shown too (only-mode never hides own notes), sender B is hidden.
            for s in &mut v.ui.senders {
                s.excluded = s.key != SENDER_A && s.key != A0;
            }
            v.ui.notes.retain(|n| n.sender_key == SENDER_A || n.sender_key == A0);
            v.home.notes_total = v.ui.notes.len() as i32;
            v.home.hidden_senders_label = "1 sender hidden".into();
            v.home.filter_expanded = true;
            v.home.filter_only_mode = true;
        }
        "home-filtered-empty" => {
            v.ui.screen = Route::Home;
            for s in &mut v.ui.senders {
                s.excluded = true;
            }
            v.ui.notes.clear();
            v.home.notes_total = 0;
            v.home.hidden_senders_label = "3 senders hidden".into();
            v.home.filter_expanded = true;
        }
        "private-keys-hidden" | "private-keys-recovery" | "private-keys-wif" => {
            private_keys_variant(&mut v, name);
        }
        "quantum-keys-no-key" | "quantum-keys-has-key" => {
            quantum_keys_variant(&mut v, name == "quantum-keys-has-key");
        }
        _ => return None,
    }
    Some(v)
}

/// Private keys after the shell's auth step (`apply_reveal_private`): every
/// format available, the account's notebooks in the hex/WIF picker, and the
/// one picked format's value (none for `private-keys-hidden`). The values are
/// the existing reveal phrase or obviously fake placeholders, not keys.
fn private_keys_variant(v: &mut Views, name: &str) {
    v.ui.screen = Route::PrivateKeys;
    v.ui.reveal_fingerprint = "73c5da0a · account 0".into();
    let p = &mut v.private_keys;
    p.reveal_has_recovery = true;
    p.reveal_has_xprv = true;
    p.reveal_has_hex = true;
    p.reveal_has_wif = true;
    p.reveal_nb_rows = [("Daily notes", A0), ("Receipts", A1), ("Travel log", A2)]
        .iter()
        .enumerate()
        .map(|(i, (n, a))| NbPickRow { index: i as i32, name: (*n).into(), addr: addr_short(a) })
        .collect();
    p.reveal_nb_index = 0;
    p.reveal_show_seedqr = false;
    p.reveal_private_value = "".into();
    p.reveal_private_qr = Default::default();
    p.reveal_word_list = Default::default();
    p.reveal_seedqr_image = Default::default();
    match name {
        "private-keys-recovery" => {
            v.ui.reveal_private_format = "recovery".into();
            p.reveal_word_list = REVEAL_PHRASE.split_whitespace().map(String::from).collect();
            p.reveal_private_value = REVEAL_PHRASE.into();
            p.reveal_seedqr_image = secret_qr_matrix("FIXTURE-NOT-A-SEEDQR-placeholder");
        }
        "private-keys-wif" => {
            v.ui.reveal_private_format = "wif".into();
            p.reveal_nb_index = 1;
            let fake = "FIXTURE-NOT-A-KEY-wif-placeholder";
            p.reveal_private_value = fake.into();
            p.reveal_private_qr = secret_qr_matrix(fake);
        }
        // Nothing picked yet: the screen shows the format choices only.
        _ => v.ui.reveal_private_format = "".into(),
    }
}

/// Quantum keys as `update_pq_keys_screen` paints them: the level picker at
/// the 768 default with its pinned captions (`quantum_level_captions`), the
/// seed-derived key's fingerprint, and with [has_key] a separate "my quantum
/// key" (`ui.pq_import_fp`, its source line and its public QR). Fingerprints
/// are invented; the QR encodes an obviously fake placeholder.
fn quantum_keys_variant(v: &mut Views, has_key: bool) {
    v.ui.screen = Route::QuantumKeys;
    let q = &mut v.quantum_keys;
    q.pq_key_level = "768".into();
    q.pq_key_fingerprint = "3f9a 51c2 0be4 7d18".into();
    q.pq_desc_512 = "Lowest parameter size; offers security roughly comparable to AES-128. On-chain: +769 bytes in every note sealed to this key (0.71× the 768 size).".into();
    q.pq_desc_768 = "Standard recommendation for most general applications; provides security comparable to AES-192. On-chain: +1089 bytes in every note sealed to this key (the baseline).".into();
    q.pq_desc_1024 = "Highest parameter size; offers security comparable to AES-256 for maximum long-term protection. On-chain: +1569 bytes in every note sealed to this key (1.44× the 768 size).".into();
    if has_key {
        v.ui.pq_import_fp = "ML-KEM-768 · 8c27 e0d4 a913 5b66".into();
        v.ui.pq_import_source = "Generated on this device".into();
        q.pq_imported_public_qr = qr_matrix("FIXTURE-NOT-A-KEY-mlkem-public-placeholder");
        q.pq_key_state = QuantumKeyState::Ready;
    }
}

/// A private note to myself as `refresh_compose` paints it, with the layer of
/// the saved quantum key switched [on]. Its bytes and fee are only counted once
/// the key is in memory. `unlock_tests` compares these with the shell's own.
fn compose_self(v: &mut Views, key: QuantumKeyState, on: bool) {
    use crate::copy::*;
    v.ui.screen = Route::Compose;
    v.ui.directed = false;
    v.ui.to_label = "Self (my notebook)".into();
    v.ui.pq_quantum_resistant = true;
    v.ui.cost_fold = String::new();
    v.ui.cost_total = String::new();
    let (caption, card, muted) = match key {
        QuantumKeyState::Lost => (QUANTUM_KEY_LOST, QUANTUM_KEY_LOST_CARD, true),
        QuantumKeyState::Unread => (QUANTUM_KEY_UNREAD_RETRY, QUANTUM_KEY_UNREAD_CARD, true),
        QuantumKeyState::Checking => (QUANTUM_KEY_CHECKING_ON, QUANTUM_KEY_CHECKING, true),
        _ if on => (QUANTUM_KEY_READY, "Quantum protection on", false),
        _ => (QUANTUM_KEY_NOT_USED, "Quantum off", false),
    };
    let sealed = on && key == QuantumKeyState::Ready;
    let (size, fee) = if sealed { ("1 chunk · ~1302 vB", "~2,604 sats") } else { ("1 chunk · ~210 vB", "~420 sats") };
    let c = &mut v.compose;
    c.pq_key_state = key;
    c.pq_mlkem_available = true;
    c.pq_mlkem_enabled = on;
    c.pq_mlkem_caption = caption.into();
    c.pq_security_label = if sealed {
        "Quantum-key layer added — losing your quantum key loses this note forever, even with your seed."
    } else {
        "Private note: sealed with a key derived from your seed. Already quantum-resistant — no public-key material ever touches the chain."
    }
    .into();
    c.pq_pw_cost_caption = "Argon2id, 128 MiB × 4 passes — about a second to unlock on a phone. Recommended. No extra on-chain bytes or fee.".into();
    c.pill_quantum = card.into();
    c.pill_quantum_muted = muted;
    c.card_quantum_value = if muted { card } else if on { "on" } else { "None" }.into();
    c.card_quantum_muted = muted;
    c.ov_quantum = !on;
    c.has_overrides = !on;
    c.cost_size = size.into();
    c.cost_fee = fee.into();
    c.cost_gift = String::new();
    c.cost_dust = String::new();
    c.cost_total_with_gift = fee.into();
    c.gift_recipient_count = 0;
    c.card_fee_value = format!("normal · 2 sat/vB · {fee}");
}

/// The note screen for one of the read-path states. Starts from the base
/// note fixture (a received confirmed directed private note) and rewrites the
/// record-derived fields; `note_detail` is built the way the shell does.
fn note_variant(v: &mut Views, name: &str) {
    v.ui.screen = Route::Note;
    let a0 = A0;
    let (id, text, own, directed, private, status, height, age, sender, label, recipients, locked): (
        String,
        &str,
        bool,
        bool,
        bool,
        NoteStatus,
        i32,
        i64,
        &str,
        &str,
        Vec<NoteParty>,
        bool,
    ) = match name {
        "note-own-pending" => (txid(101), "Testing the mempool path before the weekend.", true, false, false, NoteStatus::Pending, 0, 3_600, a0, "", vec![], false),
        "note-sent-two-recipients" => (
            txid(110),
            "Invoice 0042 settled, thanks! Receipt is in the shared folder.",
            true,
            true,
            false,
            NoteStatus::Confirmed,
            214_530,
            90_000,
            a0,
            "",
            vec![
                NoteParty { label: "Contact A".into(), address: SENDER_A.into() },
                NoteParty { label: String::new(), address: SENDER_B.into() },
            ],
            false,
        ),
        "note-received-unconfirmed" => (txid(111), "Landing page copy is ready for review.", false, true, false, NoteStatus::Pending, 0, -1, SENDER_B, "", vec![NoteParty { label: String::new(), address: a0.into() }], false),
        "note-locked" => (txid(104), "", false, true, true, NoteStatus::Confirmed, 214_511, 172_800, SENDER_B, "", vec![NoteParty { label: String::new(), address: a0.into() }], true),
        _ => (txid(112), "Rotate the staging keys before Friday.", true, false, false, NoteStatus::Orphaned, 0, 200_000, a0, "", vec![], false),
    };
    let own_pending = own && status == NoteStatus::Pending;
    let kind = format!(
        "{}{}{}",
        if own { "own" } else { "received" },
        if directed { " · directed" } else { "" },
        if private { " · private" } else { " · public" }
    );
    let from = if own { String::new() } else { format!("from: {sender}\n") };
    let to = match recipients.len() {
        0 => String::new(),
        1 => format!("to: {}\n", recipients[0].address),
        n => format!("to ({n}): {}\n", recipients.iter().map(|r| r.address.as_str()).collect::<Vec<_>>().join("\n    ")),
    };
    let body = if locked { "(locked — see below to unlock)" } else { text };
    v.ui.note_view_id = id.clone();
    v.note.note_detail = format!(
        "{body}\n\nid: {}…\nkind: {kind}\ntxids: {id}\nheight: {}\n{from}{to}",
        &id[..8],
        if height > 0 { height.to_string() } else { "unconfirmed".into() }
    );
    v.note.note_txid = id.clone();
    v.note.note_web_url = format!("https://explorer.invalid/regtest/tx/{id}");
    v.note.note_pending = own_pending;
    // What `on_open_note` produces: Reply goes to the sender of a received
    // note or to the sole recipient of an own one; the reply-all set is
    // {sender} + recipients minus this notebook.
    v.note.note_reply_address = if !own {
        sender.into()
    } else if recipients.len() == 1 {
        recipients[0].address.clone()
    } else {
        String::new()
    };
    let contact = |address: &str, name: &str| ContactItem { address: address.into(), name: name.into(), synced: false, sync_status: 0, pq: false };
    v.note.note_reply_set = if own {
        recipients.iter().map(|r| contact(&r.address, &r.label)).collect()
    } else {
        vec![contact(sender, label)]
    };
    v.note.note_status = status;
    v.note.note_is_own = own;
    v.note.note_is_private = private;
    v.note.note_is_locked = locked;
    v.note.note_is_directed = directed;
    v.note.note_height = height;
    v.note.note_time_unix = if age < 0 { 0 } else { T0 - age };
    v.note.note_body = if locked { String::new() } else { text.into() };
    v.note.note_sender = NoteParty { label: label.into(), address: sender.into() };
    v.note.note_sender_kind = if own {
        SenderKind::Own
    } else if label.is_empty() {
        SenderKind::Address
    } else {
        SenderKind::Contact
    };
    v.note.note_recipients = recipients;
    v.note.note_bumpable = own_pending;
    v.note.note_can_resend = own_pending;
    v.ui.note_locked = locked;
    if locked {
        v.note.note_unlock_needs_password = true;
        v.ui.note_unlock_show_button = true;
    }
}

// ---- invented data -------------------------------------------------------

/// Regtest receive addresses of the public test vector (account 0, indices
/// 0..=4) and of accounts 1 and 2 (index 0): the notebook and two senders.
pub(crate) const A0: &str = "bcrt1p8wpt9v4frpf3tkn0srd97pksgsxc5hs52lafxwru9kgeephvs7rqjeprhg";
const A1: &str = "bcrt1p90h6z3p36n9hrzy7580h5l429uwchyg8uc9sz4jwzhdtuhqdl5eqkcyx0f";
const A2: &str = "bcrt1p40qqa84kpphe5vtcwd8zv7v6w7p62cmupf6f60mf8pxdkcv2455qgtw98j";
const A3: &str = "bcrt1p5z45vylh6vue39806mze8wl7z360ynn0uhxd8cnr5p4swe6n5gts4pf74z";
const A4: &str = "bcrt1p759ss4nwlk93nmljrpp24mqdtcc5e4f6u3nyteq2577m68ryas0qzc3amn";
pub(crate) const SENDER_A: &str = "bcrt1p7d86ep54kqwzyke26cz6uux398tmweaf0valsqtc3aukp22wvzsq7aanpq";
pub(crate) const SENDER_B: &str = "bcrt1pvw5tlt0sh8fljfxp7mzrsa7vcqwm32dnu3n38wag59xre8sglfaq6wkmn0";

/// Account xpub and `tr()` descriptor of account 0 of the public test vector
/// on regtest.
pub(crate) const XPUB: &str = "tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX";
pub(crate) const DESCRIPTOR: &str = "tr([73c5da0a/86'/1'/0']tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX/<0;1>/*)";

/// The terms text (the app pins that its own copy is identical).
pub const DISCLAIMER: &str = "Graffito is free software provided \"as is\", without warranty of any kind. You alone control your keys and funds. The authors accept no liability for any loss of funds or data — from lost or leaked keys, fees, failed or malformed transactions, or bugs. Bitcoin transactions are irreversible and on-chain data is public and permanent. This is a hot wallet: keep only small, note-fee amounts here and use it at your own risk.";

/// The About screen body. The version line is a fixed placeholder: a front
/// end that wants the real one overwrites `info.info_body` (the app does).
pub const ABOUT_BODY: &str = "Graffito writes short personal notes onto the Bitcoin blockchain, signed by keys that never leave your device. Notes can be public, or private — encrypted so only you (or a chosen recipient) can read them. Read them back on any device from your key alone.\n\nVersion 0.1.0\n\nCompanion & viewer:\nbyteapps.com/graffito/companion";

/// Public BIP-39 test phrase for the backup screens' word grid.
const BACKUP_PHRASE: &str = "legal winner thank year wave sausage worth useful dawn absorb pledge yellow";
/// Mixed word lengths on purpose: the reveal grid must keep its columns
/// aligned whatever the words are.
const REVEAL_PHRASE: &str = "upset around cover chalk relief live multiply pool define police crouch exile";

/// Obviously-fake but txid-shaped 64-hex string, fixed per `seed`.
pub(crate) fn txid(seed: u64) -> String {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0xD1B5_4A32_D192_ED03);
    let mut s = String::with_capacity(64);
    for _ in 0..4 {
        x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = x;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        s.push_str(&format!("{z:016x}"));
    }
    s
}

fn short_txid(t: &str) -> String {
    format!("{}…{}", &t[..8], &t[t.len() - 4..])
}

fn addr_short(a: &str) -> String {
    format!("{}…{}", &a[..9], &a[a.len() - 4..])
}

fn commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The desktop (3-column, column-major) numbered word grid.
fn word_grid(phrase: &str) -> String {
    let cols = 3usize;
    let pad = 9usize;
    let words: Vec<&str> = phrase.split(' ').filter(|s| !s.is_empty()).collect();
    let rows = words.len().div_ceil(cols);
    let mut out = String::new();
    for r in 0..rows {
        for c in 0..cols {
            let i = c * rows + r;
            if i >= words.len() {
                continue;
            }
            let last_in_row = c == cols - 1 || i + rows >= words.len();
            if last_in_row {
                out.push_str(&format!("{:>2}. {}\n", i + 1, words[i]));
            } else {
                out.push_str(&format!("{:>2}. {:<pad$} ", i + 1, words[i], pad = pad));
            }
        }
    }
    out
}

fn note(id: &str, title: &str, meta: &str, badge: &str, private: bool, locked: bool) -> NoteItem {
    NoteItem {
        id: id.into(),
        title: title.into(),
        meta: meta.into(),
        badge: badge.into(),
        web_url: String::new(),
        private,
        locked,
        sender_label: String::new(),
        sender_address: String::new(),
        time_unix: 0,
        height: 0,
        status: match badge {
            "confirmed" => NoteStatus::Confirmed,
            "orphaned" => NoteStatus::Orphaned,
            _ => NoteStatus::Pending,
        },
        is_own: true,
        is_private_note: private,
        is_locked_note: locked,
        is_directed: false,
        body_preview: if locked { String::new() } else { title.into() },
        sender_key: String::new(),
        sender_kind: SenderKind::Own,
    }
}

/// Fixed "now" of the fixtures (unix seconds); every sample time is an
/// offset from it.
pub(crate) const T0: i64 = 1_765_600_000;

/// Fill the read-path fields of a fixture note row.
#[allow(clippy::too_many_arguments)]
fn with_party(mut n: NoteItem, own: bool, directed: bool, sender: &str, label: &str, age_secs: i64, height: i32) -> NoteItem {
    n.is_own = own;
    n.is_directed = directed;
    n.sender_address = sender.into();
    n.sender_label = label.into();
    // The filter key is the address (own notes: the notebook's); the kind
    // follows how the shell classifies the sender.
    n.sender_key = if sender.is_empty() { "unknown".into() } else { sender.into() };
    n.sender_kind = if own {
        SenderKind::Own
    } else if sender.is_empty() {
        SenderKind::Unknown
    } else if label.is_empty() {
        SenderKind::Address
    } else {
        SenderKind::Contact
    };
    n.time_unix = if age_secs < 0 { 0 } else { T0 - age_secs };
    n.height = height;
    n
}

#[allow(clippy::too_many_arguments)]
fn activity_row(
    txid: &str,
    is_note: bool,
    kind: &str,
    title: &str,
    fee_line: &str,
    status: &str,
    pending: bool,
    replaced: &str,
    notebook: &str,
    funded: &str,
) -> ActivityItem {
    ActivityItem {
        ref_id: txid.into(),
        is_note,
        kind: kind.into(),
        title: title.into(),
        txid: txid.into(),
        fee_line: fee_line.into(),
        status: status.into(),
        explorer: format!("https://explorer.invalid/regtest/tx/{txid}"),
        pending,
        replaced: replaced.into(),
        notebook: notebook.into(),
        funded: funded.into(),
        busy: false,
        bumpable: true,
        amount_sats: 0,
        fee_sats: 0,
        activity_kind: ActivityKind::NotePublished,
        time_unix: 0,
        status_kind: NoteStatus::Pending,
        notebook_label: notebook.into(),
    }
}

/// The shared content every screen fixture shows (route left at the
/// default; callers set it). This is the content the design-preview harness
/// has always rendered, so renders do not change.
fn base() -> Views {
    let mut v = Views::default();
    v.modals.ready = true;
    let (a0, a1, a2, a3, a4) = (A0, A1, A2, A3, A4);

    // ---- terms / info ----
    v.terms.disclaimer_body = DISCLAIMER.into();
    v.info.info_title = "About".into();
    v.info.info_body = ABOUT_BODY.into();
    v.info.info_show_slint = true;

    // ---- compose / funding / export / confirm ----
    v.ui.directed = true;
    v.compose.gift_sats = "330".into();
    v.ui.backup_words = word_grid(BACKUP_PHRASE).into();
    v.ui.backup_word_list = BACKUP_PHRASE.split(' ').map(String::from).collect();
    v.private_keys.reveal_word_list = REVEAL_PHRASE.split_whitespace().map(String::from).collect();
    v.ui.reveal_private_format = "recovery".into();
    v.ui.fund_external = true;
    v.ui.funding_ready = true;
    v.sweep.funding_summary = "taproot · bcrt1p2caq…6hrewe · 2 coins · 220,000 sats".into();
    v.ui.change_amount = "Change to funding wallet".into();
    v.funding_wallet_screen.funding_descriptor = "tr([a1b2c3d4/86h/1h/0h]tpub…/<0;1>/*)".into();
    v.funding_wallet_screen.funding_feedback = "Taproot wallet · fingerprint a1b2c3d4 · first address\nbcrt1p2caqg0ht8m7dykfrx2lnrcc85kxs09m3vgur9fl6emljxktnu7es6hrewe".into();
    v.funding_wallet_screen.funding_valid = true;
    v.ui.to_label = "bcrt1pxs94vakt8gnq…rqmeyu58".into();
    v.compose.compose_text = "Happy birthday! Paid from cold storage.".into();
    v.compose.rate_text = "2".into();
    // The fee reads the same on every surface: the pill and the sheet's rate field say 2 sat/vB, the Fee row of
    // the options sheet adds the cost the breakdown shows, and Confirm's own line below says 2.0.
    v.compose.pill_fee = "2 sat/vB".into();
    v.compose.card_fee_value = "normal · 2 sat/vB · ~360 sats".into();
    // Change goes back to the notebook (no spending wallet): the pick `update_change_label` resolves to, never empty.
    v.ui.change_choice = "notebook".into();
    v.ui.change_dest_label = "your notebook address".into();
    v.change.change_default_choice = "notebook".into();
    v.change.change_default_reason = "no spending wallet enabled".into();
    // Worst case on purpose: EVERY row of the structured cost card populated,
    // including the dust-rule fold split.
    v.compose.cost_line = String::new();
    v.compose.cost_size = "1 chunk · ~180 vB".into();
    v.compose.cost_fee = "~360 sats (~$0.26)".into();
    v.compose.cost_gift = "+330 sats".into();
    v.compose.cost_dust = "+330 sats".into();
    v.ui.cost_fold = "+227 sats".into();
    v.ui.cost_total = "~587 sats".into();
    // 587 (fee + folded dust) + one 330-sat gift.
    v.compose.cost_total_with_gift = "~917 sats".into();
    v.compose.gift_recipient_count = 1;

    v.ui.spend_coins = vec![
        SpendCoin { outpoint: "aa:0".into(), value: "200,000".into(), confirmed: true, selected: true, txid_short: "aaaa…aaaa".into(), explorer: String::new(), tag: String::new() },
        SpendCoin { outpoint: "bb:1".into(), value: "20,000".into(), confirmed: false, selected: false, txid_short: "bbbb…bbbb".into(), explorer: String::new(), tag: String::new() },
    ];
    v.ui.spend_title = "Spending 1 coin · 200,000 sats".into();
    v.ui.spend_expanded = true;

    v.export_psbt.psbt_qr = qr_matrix("UR:CRYPTO-PSBT/1-1/HKADCSJNCPFGAXHDMOCKPREVIEWFRAME");
    v.export_psbt.psbt_cost_line = "fee 360 sats · 1 input · 180 vB".into();
    v.export_psbt.psbt_frame_label = "frame 1 / 1".into();
    v.export_psbt.psbt_base64 = "cHNidP8BAFICAAAAAZn4MOCKPREVIEWPSBTBASE64FIXTUREONLYAAAAAAAD9////AUBCDwAAAAAAFgAUMOCKPREVIEWFIXTUREZZZZZZZZAAAAAAAA==".into();

    v.ui.psbt_signed = true;
    let note_text = "Happy birthday! Paid from cold storage.";
    v.confirm.confirm_note = note_text.into();
    v.confirm.confirm_fee_line = "360 sats · 2.0 sat/vB".into();
    v.confirm.confirm_locktime_line = "Locktime 146209 · block height".into();
    v.ui.confirm_warn = String::new();
    v.confirm.confirm_txid = "aaaaaaaabbbbbbbbccccccccddddddddaaaaaaaabbbbbbbbccccccccdddddddd".into();
    v.confirm.confirm_context = "Directed note · regtest".into();
    // Public directed note to a named contact: fee 360 + gift 330 leave the
    // user's wallets (200,000 in - 330 self dust - 198,980 change).
    v.confirm.confirm_private = false;
    v.confirm.confirm_directed = true;
    v.confirm.confirm_network = "regtest".into();
    v.confirm.confirm_recipient_name = "Bob".into();
    v.confirm.confirm_total_sats = "690".into();
    v.confirm.confirm_gift_sats = "330".into();
    v.confirm.confirm_readers = "Anyone can read it on the blockchain, forever.".into();
    // Public: the text is `confirm_note`; no reviewed plaintext.
    v.confirm.confirm_note_plaintext = Default::default();
    v.confirm.confirm_inputs = vec![PsbtRow {
        title: "bcrt1p2caqg0ht8m7dykfrx2lnrcc85kx…".into(),
        subtitle: "aaaaaaaa…aaaaaaaa : 0".into(),
        amount: "200,000".into(),
        kind: "input".into(),
        detail: String::new(),
        address_full: "bcrt1p2caqg0ht8m7dykfrx2lnrcc85kxs09m3vgur9fl6emljxktnu7es6hrewe".into(),
    }];
    v.confirm.confirm_outputs = vec![
        PsbtRow {
            // The note output carries exactly what "Your note" shows.
            title: note_text.into(),
            subtitle: format!("OP_RETURN · PNTE note · public · {} bytes", 8 + note_text.len()).into(),
            amount: String::new(),
            kind: "note".into(),
            detail: format!("PNTE100 {note_text}").bytes().map(|b| format!("{b:02x}")).collect::<String>().into(),
            address_full: String::new(),
        },
        PsbtRow { title: "bcrt1pxs94vakt8gnqrwhuxdscwkx5e…".into(), subtitle: "directed recipient".into(), amount: "330".into(), kind: "recipient".into(), detail: String::new(), address_full: "bcrt1pxs94vakt8gnqrwhuxdscwkx5eu7es6hrewe0q4zv5c3y2f8krqmeyu58".into() },
        PsbtRow { title: "bcrt1p8wpt9v4frpf3tkn0srd97pks…".into(), subtitle: "your notebook (keeps the note yours)".into(), amount: "330".into(), kind: "self".into(), detail: String::new(), address_full: "bcrt1p8wpt9v4frpf3tkn0srd97pksgsxc5hs52lafxwru9kgeephvs7rqjeprhg".into() },
        PsbtRow { title: "bcrt1p2caqg0ht8m7dykfrx2lnrcc…".into(), subtitle: "change back to the funding wallet".into(), amount: "198,980".into(), kind: "change".into(), detail: String::new(), address_full: "bcrt1p2caqg0ht8m7dykfrx2lnrcc85kxs09m3vgur9fl6emljxktnu7es6hrewe".into() },
    ];

    let fw = |id: &str, label: &str, meta: &str, active: bool, change: &str| FundingWalletRow {
        id: id.into(),
        label: label.into(),
        meta: meta.into(),
        active,
        change_addr: change.into(),
        coins: Vec::new(),
        coin_title: String::new(),
        expanded: false,
        busy: false,
    };
    v.ui.funding_wallets = vec![
        fw("aa", "Signer · bc1p5cyxnux…", "taproot · 220,000 sats · 2 coins", true, "bc1p3qkhfe…uhk7"),
        fw("bb", "Sparrow hot wallet", "segwit · 45,000 sats · 1 coin", false, "bc1qm34ls…dqfw"),
        fw("cc", "segwit · tb1qr8k2p9…", "segwit · tap to scan for funds", false, ""),
    ];

    // ---- quiz: words 3, 7 and 11 asked ----
    v.quiz.quiz_prompt = "Type words #3, #7 and #11 (space separated):".into();
    v.quiz.quiz_positions = vec![3, 7, 11];

    // ---- notebooks ----
    v.ui.notebooks = vec![
        NotebookItem {
            index: 0,
            name: "Daily notes".into(),
            snippet: "Mempool looks quiet, sending the batch now.".into(),
            meta: format!("{} · {} sats · 6 notes", addr_short(a0), commas(184_220)),
            unread: String::new(),
            active: true,
        },
        NotebookItem {
            index: 1,
            name: "Receipts".into(),
            snippet: "Invoice 0042 settled, thanks!".into(),
            meta: format!("{} · {} sats · 3 notes", addr_short(a1), commas(52_000)),
            unread: "2 new".into(),
            active: false,
        },
        NotebookItem {
            index: 2,
            name: "Travel log".into(),
            snippet: "(encrypted)".into(),
            meta: format!("{} · {} sats · 1 note", addr_short(a2), commas(9_870)),
            unread: String::new(),
            active: false,
        },
    ];
    v.notebooks.archived_notebooks = vec![NotebookItem {
        index: 3,
        name: "Old experiments".into(),
        snippet: "Scratch test, ignore.".into(),
        meta: format!("{} · {} sats · 2 notes", addr_short(a3), commas(0)),
        unread: String::new(),
        active: false,
    }];
    v.notebooks.archived_toggle_label = "Archived (1)".into();
    v.notebooks.can_create_notebook = true;

    // ---- home ----
    v.home.notebook_title = "Daily notes".into();
    v.ui.address = a0.into();
    v.home.address_qr = qr_matrix(&a0.to_uppercase());
    v.home.balance_line = format!("{} sats · block {}", commas(184_220), commas(214_562));
    let t = |n: u64| txid(100 + n);
    v.ui.notes = vec![
        with_party(note(&t(1), "Testing the mempool path before the weekend.", "public", "pending", false, false), true, false, a0, "", 3_600, 0),
        with_party(note(&t(2), "Invoice 0042 settled, thanks! Receipt is in the shared folder.", "sent private", "pending", true, false), true, true, a0, "", 7_200, 0),
        with_party(note(&t(3), "Bring the spare hardware wallet on Thursday, and the cable that fits it.", "received private · block 214,540", "confirmed", true, false), false, true, SENDER_A, "Contact A", 86_400, 214_540),
        with_party(note(&t(4), "(locked — tap to unlock)", "received private · block 214,511", "confirmed", true, true), false, true, SENDER_B, "", 172_800, 214_511),
        with_party(
            note(
                &t(5),
                "Meeting notes: agreed to move the next review to the 14th. Open items are the fee policy for batched notes, the archive format for old notebooks, and who writes up the recovery drill. Nothing blocking.",
                "public · block 214,498",
                "confirmed",
                false,
                false,
            ),
            true,
            false,
            a0,
            "",
            259_200,
            214_498,
        ),
        with_party(note(&t(6), "gm", "received · block 214,470", "confirmed", false, false), false, true, SENDER_A, "Contact A", 345_600, 214_470),
        with_party(note(&t(7), "Reminder to self: rotate the backup drive.", "private · block 214,402", "confirmed", true, false), true, false, a0, "", 432_000, 214_402),
    ];
    v.home.notes_total = 7;
    v.home.notes_more = 0;
    v.ui.senders = vec![
        SenderItem { key: a0.into(), label: "Self · Daily notes".into(), sub: "4 notes".into(), excluded: false },
        SenderItem { key: SENDER_A.into(), label: "Contact A".into(), sub: "2 notes".into(), excluded: false },
        SenderItem { key: SENDER_B.into(), label: addr_short(SENDER_B), sub: "1 note".into(), excluded: false },
    ];
    v.home.hidden_senders_label = String::new();

    // ---- note: confirmed, private, received directed ----
    let nid = t(3);
    v.ui.note_view_id = nid.clone();
    v.note.note_detail = format!(
        "Bring the spare hardware wallet on Thursday, and the cable that fits it.\n\nid: {}…\nkind: received · directed · private\ntxids: {nid}\nheight: 214540\nfrom: {SENDER_A}\nto: {a0}\n",
        &nid[..8]
    );
    v.note.note_txid = nid.clone();
    v.note.note_web_url = format!("https://explorer.invalid/regtest/tx/{nid}");
    v.note.note_pending = false;
    v.note.note_reply_address = SENDER_A.into();
    v.note.note_reply_set =
        vec![ContactItem { address: SENDER_A.into(), name: "Contact A".into(), synced: false, sync_status: 0, pq: false }];
    v.note.note_status = NoteStatus::Confirmed;
    v.note.note_is_own = false;
    v.note.note_is_private = true;
    v.note.note_is_locked = false;
    v.note.note_is_directed = true;
    v.note.note_height = 214_540;
    v.note.note_time_unix = T0 - 86_400;
    v.note.note_body = "Bring the spare hardware wallet on Thursday, and the cable that fits it.".into();
    v.note.note_sender = NoteParty { label: "Contact A".into(), address: SENDER_A.into() };
    v.note.note_sender_kind = SenderKind::Contact;
    v.note.note_recipients = vec![NoteParty { label: String::new(), address: a0.into() }];
    v.note.note_bumpable = false;
    v.note.note_can_resend = false;

    // ---- activity ----
    let (t1, t2, t3, t4, t5, t6) = (txid(201), txid(202), txid(203), txid(204), txid(205), txid(206));
    v.ui.activity = vec![
        activity_row(&t1, true, "Note · private · sent", "Invoice 0042 settled, thanks! Receipt is in the shared folder.", "2.0 sat/vB · 396 sats", "pending", true, "", "Daily notes", ""),
        activity_row(&t2, true, "Note · public", "Testing the mempool path before the weekend.", "2.0 sat/vB · 312 sats", "pending", true, "replaced 1×", "Daily notes", "spending wallet"),
        activity_row(&t3, false, "Sweep", "To bcrt1qvzy4…f7ku · 61,500 sats", "2.0 sat/vB · 280 sats", "pending", true, "", "Daily notes", ""),
        activity_row(&t4, true, "Note · private · received", "Bring the spare hardware wallet on Thursday, and the cable that fits it.", "2.0 sat/vB · 354 sats", "confirmed", false, "", "Daily notes", ""),
        activity_row(&t5, false, "Consolidate", "Consolidate · 118,430 sats arrived here", "2.0 sat/vB · 520 sats", "confirmed", false, "", "Receipts", ""),
        activity_row(&t6, true, "Note · public", "Meeting notes: agreed to move the next review to the 14th.", "2.0 sat/vB · 298 sats", "confirmed", false, "", "Daily notes", "Signer wallet"),
    ];
    // (amount, fee, kind, age, status): amounts are what the notebook's own
    // coins paid (negative), 0 when unknown or paid by another wallet.
    let extra = [
        (-726, 396, ActivityKind::NoteSent, 3_600, NoteStatus::Pending),
        // Paid by the spending wallet: the notebook's coins paid nothing.
        (0, 312, ActivityKind::NotePublished, 7_200, NoteStatus::Pending),
        (-61_780, 280, ActivityKind::Sweep, 10_800, NoteStatus::Pending),
        // A received note's record holds no fee (its `fee_line` text above is
        // placeholder copy shared with the Slint render).
        (0, 0, ActivityKind::NoteReceived, 86_400, NoteStatus::Confirmed),
        (-520, 520, ActivityKind::Consolidate, 172_800, NoteStatus::Confirmed),
        // Paid by an external funding wallet: the notebook paid nothing.
        (0, 298, ActivityKind::NotePublished, 259_200, NoteStatus::Confirmed),
    ];
    for (row, (amount, fee, kind, age, status)) in v.ui.activity.iter_mut().zip(extra) {
        row.amount_sats = amount;
        row.fee_sats = fee;
        row.activity_kind = kind;
        row.time_unix = T0 - age;
        row.status_kind = status;
    }
    v.activity.activity_summary = "6 transactions · 3 pending".into();

    // ---- coins ----
    let c = |seed: u64, vout: u32| format!("{}:{vout}", short_txid(&txid(seed)));
    let coin = |o: String, val: u64, st: &str, nb: &str| CoinItem { outpoint: o, value: commas(val), status: st.into(), notebook: nb.into() };
    v.ui.coins = vec![
        coin(c(301, 0), 120_000, "confirmed", "Daily notes"),
        coin(c(302, 1), 64_220, "confirmed", "Daily notes"),
        coin(c(303, 0), 52_000, "confirmed", "Receipts"),
        coin(c(304, 2), 9_870, "unconfirmed", "Travel log"),
        coin(c(305, 1), 41_300, "confirmed", "change"),
    ];
    let total: u64 = 120_000 + 64_220 + 52_000 + 9_870 + 41_300;
    v.ui.coins_summary = format!("5 coins · {} sats · 3 notebooks", commas(total));

    // ---- account picker (notebook flow, one full page) ----
    v.account_picker.account_pick_mode = "notebook".into();
    v.account_picker.nb_create_name = "Reading list".into();
    v.account_picker.account_page = 0;
    v.account_picker.accounts_can_load_more = true;
    let acc = |i: i32, address: &str, active: bool, pill: &str, bal: &str| AccountItem { index: i, address: address.into(), active, pill: pill.into(), balance: bal.into() };
    v.account_picker.accounts = vec![
        acc(0, a0, true, "notebook", "184,220 sats"),
        acc(1, a1, false, "notebook", "52,000 sats"),
        acc(2, a2, false, "used", "0 sats"),
        acc(3, a3, false, "used", "9,870 sats"),
        acc(4, a4, false, "new", ""),
    ];

    // ---- public keys: the public test vector's real derivation ----
    v.public_keys.reveal_public_rows = vec![
        RevealRow { label: "Account xpub".into(), value: XPUB.into(), qr: qr_matrix(XPUB), expanded: true },
        RevealRow { label: "Descriptor (tr)".into(), value: DESCRIPTOR.into(), qr: qr_matrix(DESCRIPTOR), expanded: false },
    ];
    v.ui.reveal_fingerprint = "73c5da0a · account 0".into();
    v
}

// ---- modals ----------------------------------------------------------------

/// A modal fixture: the underlying screen's fixture with one modal open.
fn modal(name: &str) -> Option<Views> {
    let mut v = base();
    let screen = |v: &mut Views, r: Route| v.ui.screen = r;
    match name {
        "modal-scanning" => {
            screen(&mut v, Route::Contacts);
            v.ui.scanning = true;
            v.modals.scan_progress = 0.4;
            v.modals.scan_hint = "Point the QR code at the camera".into();
            v.modals.scan_purpose = Some(crate::ScanPurpose::Contact);
        }
        "modal-fund-rename" => {
            screen(&mut v, Route::FundingWallets);
            v.ui.fund_rename_id = "aa".into();
            v.modals.fund_rename_input = "Signer".into();
        }
        "modal-rename-address" => {
            screen(&mut v, Route::Contacts);
            v.ui.contacts = fixture_contacts();
            v.ui.rename_address = SENDER_A.into();
            v.modals.rename_input = "Contact A".into();
            v.modals.rename_synced = true;
            v.modals.rename_pq_input = String::new();
        }
        "modal-nb-rename" => {
            screen(&mut v, Route::Notebooks);
            v.ui.nb_rename_index = 1;
            v.modals.nb_rename_input = "Receipts".into();
        }
        "modal-confirm-remove-address" => {
            screen(&mut v, Route::Contacts);
            v.ui.contacts = fixture_contacts();
            v.ui.confirm_remove_address = SENDER_A.into();
            v.modals.confirm_remove_name = "Contact A".into();
        }
        "modal-dice-clear-confirm" => {
            screen(&mut v, Route::Dice);
            v.ui.dice_count = 40;
            v.ui.show_dice_clear_confirm = true;
        }
        "modal-pq-backup-confirm" => {
            screen(&mut v, Route::QuantumKeys);
            v.ui.pq_show_backup_confirm = true;
        }
        "modal-pq-replace-confirm" => {
            screen(&mut v, Route::QuantumKeys);
            v.ui.pq_import_fp = "a1b2c3d4".into();
            v.quantum_keys.pq_key_state = QuantumKeyState::Ready;
            v.ui.pq_import_source = "Imported key".into();
            v.ui.pq_show_replace_confirm = true;
        }
        "modal-pq-export-private-confirm" => {
            screen(&mut v, Route::QuantumKeys);
            v.ui.pq_show_export_private_confirm = true;
        }
        "modal-pq-imported-private" => {
            screen(&mut v, Route::QuantumKeys);
            v.ui.pq_show_export_private_confirm = true;
            // Obviously fake stand-in, not a key.
            let fake = "FIXTURE-NOT-A-KEY-mlkem-private-placeholder";
            v.modals.pq_imported_private_value = fake.into();
            v.modals.pq_imported_private_qr = secret_qr_matrix(fake);
        }
        "modal-onboarding-replace-confirm" => {
            v.ui.screen = Route::Onboarding;
            v.onboarding.saved_key_present = true;
            v.onboarding.set_create_replaces_saved(true);
            // The create door the user tapped (24 words); the dialog is open.
            v.onboarding.pending_create_words = 24;
        }
        "modal-import-question" => {
            // The first BIP-39 test vector.
            let words = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
            import_question(&mut v, words, crate::ImportQuestion::PublishedPhrase);
            v.ui.import_question_title = crate::copy::IMPORT_PUBLISHED_TITLE.into();
            v.ui.import_question_text = crate::copy::IMPORT_PUBLISHED_TEXT.into();
        }
        "modal-reset-confirm" => {
            screen(&mut v, Route::Settings);
            v.ui.show_reset_confirm = true;
        }
        "modal-oversize" => {
            screen(&mut v, Route::Compose);
            v.ui.show_oversize_modal = true;
            v.modals.oversize_offer_bump = true;
            v.modals.oversize_message = "Too large to broadcast as a standard transaction (412 vB over the 400 vB limit).".into();
        }
        "modal-bump-dialog" => {
            screen(&mut v, Route::Activity);
            v.ui.show_bump_dialog = true;
            v.ui.bump_ref = txid(201);
            v.ui.bump_is_note = true;
            v.modals.bump_kind = "Speed up note".into();
            v.modals.bump_current = "Current fee: 396 sats (2.0 sat/vB)".into();
            v.modals.bump_min = "Minimum new fee: 402 sats".into();
            v.modals.bump_rate = "3".into();
            v.modals.bump_new_fee = "New fee: 594 sats".into();
            v.modals.bump_error = String::new();
        }
        "modal-qr-zoom" => {
            screen(&mut v, Route::Home);
            // The enlarged image itself (`Ui.qr-zoom-image`) is set inside
            // the toolkit from the tapped QR, so it is not part of the views.
            v.ui.qr_zoom_open = true;
        }
        "modal-toast" => {
            screen(&mut v, Route::Home);
            v.ui.toast_text = "Copied".into();
            v.ui.toast_open = true;
            v.ui.toast_nonce = 1;
            v.ui.toast_ticks = 6;
        }
        "modal-splash" => {
            screen(&mut v, Route::Home);
            v.modals.ready = false;
        }
        _ => return None,
    }
    screen_data(&mut v);
    Some(v)
}

/// Realistic data for the screens whose plain fixture would otherwise be empty
/// (Settings and Contacts), applied after the fixture's own state so a variant
/// keeps whatever it set. Regtest, two notebooks, no real node or credential.
fn screen_data(v: &mut Views) {
    match v.ui.screen {
        Route::NbkList | Route::NbkNotebook | Route::NbkAddBitcoin => crate::fixture_notebooks::draft(v),
        Route::NbkWrite | Route::NbkReview | Route::NbkSent | Route::NbkFaster => crate::fixture_notebooks_write::draft(v),
        Route::NbkOwnCard | Route::NbkRecordCard | Route::NbkCardSettings | Route::NbkContacts | Route::NbkAddContact
        | Route::NbkContact | Route::NbkCompare | Route::NbkNotePage | Route::NbkClose | Route::NbkStepReview
        | Route::NbkBitcoin | Route::NbkReceivedSats => crate::fixture_notebooks_cards::draft(v),
        Route::Settings => {
            let s = &mut v.settings;
            if s.settings_network.is_empty() {
                s.settings_network = "regtest".into();
                s.settings_identity = "recovery phrase · regtest · 2 notebooks".into();
                s.settings_hierarchical = true;
                s.reveal_can_public = true;
                s.chunk_text = "100000".into();
                s.locktime_mode = "tip".into();
                s.locktime_text = "0".into();
                s.locktime_effective = "Stamped with the current block height (4603).".into();
                s.explorer_options = vec!["Custom…".into()];
                s.explorer_index = 0;
            }
            if v.ui.node_options.is_empty() {
                v.ui.node_options = vec!["Bitcoin Core".into(), "Electrum server".into(), "Custom…".into()];
                if !v.ui.node_is_core && !v.ui.node_is_electrum {
                    v.ui.node_index = 2;
                }
            }
        }
        Route::Contacts => {
            if v.ui.contacts.is_empty() {
                v.ui.contacts = fixture_contacts();
            }
        }
        _ => {}
    }
}

fn fixture_contacts() -> Vec<ContactItem> {
    vec![
        ContactItem { address: SENDER_A.into(), name: "Contact A".into(), synced: true, sync_status: 0, pq: false },
        ContactItem { address: SENDER_B.into(), name: String::new(), synced: false, sync_status: 0, pq: true },
    ]
}
