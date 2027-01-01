//! Accessibility identifiers: the one list every platform sets on its
//! elements and every flow spec (`graffito-shell/flows`) names.
//!
//! Generated, never typed per platform:
//!
//! - `screen.<route>`: one per [`Route`] (kebab-case fixture name).
//! - `modal.<name>`: one per [`Modal`] (kebab-case, no `modal-` prefix).
//! - `<global>.<action>`: one per variant of every `…Action` enum in
//!   `action.rs` (both kebab-case; the global is the enum name without
//!   `Action`). The action source is parsed at compile time through
//!   `include_str!`, so a new variant becomes a new identifier by itself.
//! - [`EXTRA_IDS`]: the small explicit table of elements that are not
//!   actions but that flows read or type into (fields, labels, list rows).
//!   A row or key suffix is written `<n>` (an index) or `<key>` (a stable
//!   key) in the table and in the sorted list; [`id_is_known`] accepts a
//!   concrete id such as `home.note-row.3` against it.
//!
//! The sorted list is snapshotted in `tests/snapshots/ids.txt`.
//! Contract: `docs/plans/native-ui-contracts.md`, "Contract 3".

use crate::fixture::route_name;
use crate::modal::Modal;
use crate::route::Route;

const ACTION_SRC: &str = include_str!("action.rs");

/// Every route, in declaration order.
pub const ROUTES: [Route; 47] = [
    Route::Onboarding,
    Route::ImportKey,
    Route::BackupWords,
    Route::Quiz,
    Route::Home,
    Route::Note,
    Route::Compose,
    Route::Contacts,
    Route::Settings,
    Route::AccountPicker,
    Route::Coins,
    Route::Activity,
    Route::FundingWallet,
    Route::ExportPsbt,
    Route::ImportSignedPsbt,
    Route::FundingWallets,
    Route::Sweep,
    Route::Notebooks,
    Route::PublicKeys,
    Route::PrivateKeys,
    Route::PayFrom,
    Route::Change,
    Route::Terms,
    Route::Info,
    Route::Confirm,
    Route::EntropySource,
    Route::Dice,
    Route::QuantumKeys,
    Route::NbkList,
    Route::NbkNotebook,
    Route::NbkAddBitcoin,
    Route::NbkWrite,
    Route::NbkReview,
    Route::NbkSent,
    Route::NbkFaster,
    Route::NbkOwnCard,
    Route::NbkRecordCard,
    Route::NbkCardSettings,
    Route::NbkContacts,
    Route::NbkAddContact,
    Route::NbkContact,
    Route::NbkCompare,
    Route::NbkNotePage,
    Route::NbkClose,
    Route::NbkStepReview,
    Route::NbkBitcoin,
    Route::NbkReceivedSats,
];

/// Elements that are not actions but that flows read or type into:
/// `(id, what it is)`. `<n>` stands for a row index, `<key>` for a stable
/// key (txid, address, notebook name). Rows are listed with the data they
/// show as `<row>.<field>`.
pub const EXTRA_IDS: &[(&str, &str)] = &[
    ("account-picker.name-field", "field: new notebook name (notebook mode)"),
    ("account-picker.row.<n>", "row: account in the picker"),
    ("activity.row.<n>", "row: one transaction"),
    ("activity.row.<n>.status", "label: pending, confirmed, ..."),
    ("backup-words.advanced-toggle", "toggle: Advanced section (own randomness for Regenerate)"),
    ("backup-words.salt-field", "field: your own randomness for Regenerate (secret)"),
    ("backup-words.words", "label: the recovery phrase (secret)"),
    ("coins.row.<n>", "row: one coin"),
    ("coins.summary", "label: coin count and value"),
    ("compose.larger-pieces", "button: the bottom bar's \"Use larger pieces\" for an oversize note"),
    ("compose.passphrase-field", "field: private-note passphrase"),
    ("compose.recipient-field", "field: recipient address"),
    ("compose.text-field", "field: note text"),
    ("confirm.summary", "label: txid, fee, size of the transaction to sign"),
    ("contacts.row.<n>", "row: one contact"),
    ("contacts.row.<n>.name", "label: contact name"),
    ("dice.count", "label: rolls so far"),
    ("dice.face.<n>", "button: die face 1 to 6"),
    ("dice.fingerprint", "label: SHA-256 of the rolls, dice only (secret)"),
    ("dice.only-switch", "switch: dice only, without this device's randomness"),
    ("dice.warning", "label: the one warning about the rolls"),
    ("entropy-source.device-row", "row: use this device's randomness"),
    ("entropy-source.dice-row", "row: roll dice"),
    ("export-psbt.base64", "label: the PSBT as base64"),
    ("funding-wallet.descriptor-field", "field: funding wallet descriptor or account"),
    ("funding-wallets.row.<key>", "row: one saved funding wallet"),
    ("home.address", "label: the notebook's receive address"),
    ("import-signed-psbt.field", "field: the signed PSBT text"),
    ("home.balance", "label: balance and block height (\"N sats, block H\")"),
    ("home.notebook-title", "label: current notebook name"),
    ("home.note-row.<n>", "row: one note in the list"),
    ("home.note-row.<n>.status", "label: pending, confirmed, locked"),
    ("home.note-row.<n>.text", "label: note text preview"),
    ("import-key.feedback", "label: what the typed key is, or why it is refused"),
    ("import-key.field", "field: key material to import"),
    ("import-key.suggestion.<n>", "button: autocomplete word <n> (0-based) for the last typed word"),
    ("modal.bump-dialog.rate-field", "field: replacement fee rate"),
    ("modal.fund-rename.field", "field: funding wallet name"),
    ("modal.nb-rename.field", "field: notebook name"),
    ("modal.rename-address.field", "field: contact name"),
    ("modal.restore-from-backup.account-field", "field: account number of the key read from the backup"),
    ("modal.restore-from-backup.network.<key>", "row: one network to open that key on"),
    ("modal.restore-from-backup.refused", "label: why the network or the account was refused"),
    ("modal.scanning.hint", "label: scan overlay hint"),
    ("modal.toast.text", "label: toast text"),
    ("note.detail", "label: full note text"),
    ("note.passphrase-field", "field: passphrase to unlock a private note"),
    ("note.status", "label: pending, confirmed, locked"),
    ("note.txid", "label: transaction id"),
    ("notebooks.row.<n>", "row: one notebook"),
    ("notebooks.row.<n>.balance", "label: notebook balance"),
    ("notebooks.row.<n>.name", "label: notebook name"),
    ("pay-from.coin-row.<n>", "row: one coin to spend"),
    ("private-keys.value", "label: the revealed private key (secret)"),
    ("public-keys.value", "label: the revealed public key"),
    ("quantum-keys.import-field", "field: quantum key to import"),
    ("quantum-keys.private-value", "label: the quantum private key (secret)"),
    ("quantum-keys.public-value", "label: the quantum public key"),
    ("onboarding.create-12", "menu item: Create with 12 words"),
    ("onboarding.create-18", "menu item: Create with 18 words"),
    ("onboarding.create-dice", "menu item: Create with dice rolls"),
    ("onboarding.more-options", "button: opens the More options menu"),
    ("onboarding.more-options-menu", "menu: the More options items"),
    ("onboarding.own-randomness", "menu item: Add your own randomness"),
    ("onboarding.progress", "status: One moment (shown after 400 ms busy)"),
    ("onboarding.randomness-field", "field: your own randomness (secret)"),
    ("onboarding.saved-key-notice", "label: a saved key was found on this device"),
    ("onboarding.key-lost-card", "card: the saved wallet's key is gone from the phone's key store"),
    ("onboarding.key-lost-restore", "button: Restore from backup (opens Import)"),
    ("onboarding.key-lost-create", "button: Create a new key (asks to confirm first)"),
    ("onboarding.key-lost-confirm", "dialog: confirm replacing the saved wallet file"),
    ("onboarding.key-lost-confirm-create", "button: confirm and create a new wallet"),
    ("quiz.answer-field", "field: the quiz answer"),
    ("quiz.word-field-1", "field: first asked word"),
    ("quiz.word-field-2", "field: second asked word"),
    ("quiz.word-field-3", "field: third asked word"),
    ("quiz.prompt", "label: which words are asked"),
    ("settings.key-storage", "label: where the phone reports the key is kept"),
    ("settings.network", "label: selected network"),
    ("settings.node-address-field", "field: node URL"),
    ("settings.node-health", "label: result of the node health check"),
    ("settings.node-health-caveat", "label: caveat about a working node connection"),
    ("settings.node-pass-field", "field: Core RPC password (secret)"),
    ("settings.node-user-field", "field: Core RPC user"),
    ("sweep.address-field", "field: destination address"),
    ("sweep.rate-field", "field: fee rate"),
    ("activity.row-menu", "menu: per-row actions of an activity row"),
    ("home.from-chip", "button: opens the sender filter sheet (the From chip)"),
    ("home.published-notice", "label: the note-published notice, shown once per HomeView.published_seq change"),
    ("home.receive", "button: opens the receive sheet"),
    ("home.receive-sheet", "sheet: receive address and QR"),
    ("home.sender-row.<key>", "row: one sender in the sender sheet, keyed by SenderItem.key"),
    ("home.sender-sheet", "sheet: sender filter"),
    ("home.sender-sheet.done", "button: closes the sender sheet"),
    ("home.show-all-senders", "button: clears the sender filter (ShowOnlySenders with an empty list)"),
    ("note.copy-txid", "button: copies the transaction id"),
    ("note.overflow", "button: the note's overflow menu"),
    ("note.send-again", "button: send the stored transaction again"),
    ("note.share", "button: shares the note"),
    ("note.share-confirm", "button: confirms sharing a private note"),
    ("note.speed-up", "button: speed up (fee bump), only while NoteView.note_bumpable"),
    ("notebooks.archived-toggle", "toggle: show or hide archived notebooks"),
    ("notebooks.row-menu", "menu: per-row actions of a notebook row"),
    ("public-keys.copy", "button: copies a public key row"),
    ("public-keys.share", "button: shares a public key row"),
    ("ui.set-screen-lock", "button: opens the phone's own screen lock setting"),
    ("ui.sheet-close", "button: closes the open bottom sheet"),
    ("ui.status", "label: the status line"),
    // Wave 6 (keys).
    ("private-keys.format.<key>", "chip: show one private key format (recovery, xprv, hex, wif)"),
    ("private-keys.notebook-row.<n>", "row: the notebook whose hex or WIF key is shown"),
    ("private-keys.qr", "image: QR code of the shown private key or SeedQR (secret)"),
    ("private-keys.seedqr-toggle", "button: shows the recovery phrase as SeedQR or as words"),
    ("quantum-keys.advanced-toggle", "toggle: Advanced section (level, separate key, import)"),
    ("quantum-keys.error", "label: why generating or importing a quantum key failed"),
    ("quantum-keys.extra-field", "field: extra entropy mixed into Generate (secret)"),
    ("quantum-keys.fingerprint", "label: fingerprint of the seed-derived quantum key"),
    ("quantum-keys.level.<key>", "card: ML-KEM parameter level (512, 768, 1024)"),
    ("quantum-keys.my-key", "label: level and fingerprint of the separate quantum key"),
    ("quantum-keys.remove-key", "button: asks to remove the separate quantum key"),
    ("quantum-keys.remove-confirm", "dialog: confirms removing the separate quantum key"),
    ("quantum-keys.remove-cancel", "button: keeps the separate quantum key"),
    ("modal.pq-imported-private.qr", "image: QR code of the exported quantum private key (secret)"),
    // The new notebooks. <key> is the number of a notebook or the id of a transaction.
    ("nbk.row.<key>", "row: one notebook in the list"),
    ("nbk.new-reason", "label: why no new notebook can be made"),
    ("nbk.status", "label: the status notice of the list or of a notebook"),
    ("nbk.bitcoin", "label: the bitcoin in the notebook, or that it is not known yet"),
    ("nbk.note.<key>", "row: one note"),
    ("nbk.note.<key>.from", "label: who the note is from, as far as that is known"),
    ("nbk.waits-for.<n>", "row: one thing the notebook waits for before it can write"),
    ("nbk.waiting.<key>", "row: an own transaction in no block"),
    ("nbk.lost.<key>", "row: an own transaction that was lost"),
    ("nbk.address", "label: the address to add bitcoin to"),
    ("nbk.address-notice", "label: about a used address, or why there is none"),
    ("nbk.address-qr", "image: QR code of that address"),
    // Writing, reviewing and sending. <key> is `NbkRecipient::key`.
    ("nbk.to.<key>", "row: one recipient of the note"),
    ("nbk.readers", "label: who can read the note"),
    ("nbk.readers-detail", "label: why the note cannot be private"),
    ("nbk.cost", "label: about what the note costs"),
    ("nbk.password-text", "label: what the password does, or that it is easy to guess"),
    ("nbk.warning.<n>", "row: one warning before the note is sent"),
    ("nbk.change-fee", "button: opens the choice of the network fee"),
    ("nbk.refused", "label: what to do before it can be reviewed or sent"),
    ("nbk.go-back", "button: back from a page that has nothing to review or to send"),
    ("nbk.what", "label: what the signed transaction is and who can read it"),
    ("nbk.review-text", "label: the note as it was read from the signed transaction"),
    ("nbk.cost-line.<n>", "row: one line of the costs"),
    ("nbk.first-note", "label: why the first private note to a contact costs more"),
    ("nbk.details", "row: opens the inputs and outputs"),
    ("nbk.output.<n>", "row: one output of the transaction"),
    ("nbk.input.<n>", "row: one input of the transaction"),
    ("nbk.question", "dialog: a question before going on"),
    ("nbk.answer.<n>", "button: one answer to that question"),
    ("nbk.sending", "label: what is known about the note that was sent"),
    // Contact cards and contacts. <contact> is `NbkPerson::contact`, <number> that of a notebook.
    ("nbk.card-notice", "label: why there is no card to share or to add"),
    ("nbk.card-qr", "image: QR code of the own card, still or moving"),
    ("nbk.word.<n>", "label: one of the eight check words, with its number from 1"),
    ("nbk.not-a-phrase", "label: that the check words are not a recovery phrase"),
    ("nbk.contacts-see", "label: what contacts get to see of a new card"),
    ("nbk.sender-proof", "switch: whether private notes carry the sender proof"),
    ("nbk.contact.<contact>", "row: one contact"),
    ("nbk.pick.<contact>", "row: one contact to pick as the sender of a note"),
    ("nbk.add.<n>", "button: one way to add the card"),
    ("nbk.compared", "label: whether the check words of a contact were compared"),
    ("nbk.stopped", "label: why new cards of a contact are not taken over"),
    // One note.
    ("nbk.sender", "label: who the note is from, with the doubt first"),
    ("nbk.sender-text", "label: what is known about that, and what to do"),
    ("nbk.sender-address", "label: the address that the note was sent from"),
    ("nbk.about-sender-button", "button: opens what is known about the sender, beside what is said of them"),
    ("nbk.password-error", "label: why the password did not open the note"),
    // Closing, received sats and the bitcoin of all notebooks.
    ("nbk.close-to.<number>", "row: a notebook that can take the bitcoin"),
    ("nbk.close-address", "field: the address that can take the bitcoin"),
    ("nbk.sum.<n>", "row: one line of the amounts"),
    ("nbk.stays", "label: what stays behind"),
    ("nbk.arrives", "label: what the chosen place gets"),
    ("nbk.total", "label: what all notebooks have"),
    ("nbk.bitcoin-row.<number>", "row: what one notebook has"),
    ("nbk.phrase-line.<n>", "label: what to know about the recovery phrase"),
];

/// `Foo​Bar` to `foo-bar`.
pub fn kebab(camel: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in camel.chars() {
        if c.is_ascii_uppercase() {
            if prev_lower {
                out.push('-');
            }
            out.push(c.to_ascii_lowercase());
            prev_lower = false;
        } else {
            out.push(c);
            prev_lower = c.is_ascii_lowercase() || c.is_ascii_digit();
        }
    }
    out
}

/// `screen.<route>`.
pub fn screen_id(r: Route) -> String {
    format!("screen.{}", route_name(r))
}

/// `modal.<name>`.
pub fn modal_id(m: Modal) -> String {
    format!("modal.{}", m.fixture_name().trim_start_matches("modal-"))
}

/// `(enum name without "Action", variant names)` for every per-global
/// action enum in `action.rs`, in source order.
pub fn action_variants() -> Vec<(String, Vec<String>)> {
    let mut out = Vec::new();
    let mut cur: Option<(String, Vec<String>)> = None;
    for line in ACTION_SRC.lines() {
        if let Some(rest) = line.strip_prefix("pub enum ") {
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
            cur = name
                .strip_suffix("Action")
                .filter(|g| !g.is_empty())
                .map(|g| (g.to_string(), Vec::new()));
            continue;
        }
        if line == "}" {
            if let Some(done) = cur.take() {
                out.push(done);
            }
            continue;
        }
        if let Some((_, vs)) = cur.as_mut() {
            let indented4 = line.starts_with("    ") && !line.starts_with("     ");
            let t = line.trim_start();
            if indented4 && t.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
                let v: String = t.chars().take_while(|c| c.is_alphanumeric()).collect();
                vs.push(v);
            }
        }
    }
    out
}

/// `<global>.<action>` for every action variant.
pub fn action_ids() -> Vec<String> {
    action_variants()
        .into_iter()
        .flat_map(|(g, vs)| {
            let g = kebab(&g);
            vs.into_iter().map(move |v| format!("{g}.{}", kebab(&v)))
        })
        .collect()
}

/// The full, sorted, duplicate-free identifier list.
pub fn accessibility_ids() -> Vec<String> {
    let mut ids: Vec<String> = ROUTES.iter().map(|r| screen_id(*r)).collect();
    ids.extend(Modal::ALL.iter().map(|m| modal_id(*m)));
    ids.extend(action_ids());
    ids.extend(EXTRA_IDS.iter().map(|(id, _)| id.to_string()));
    ids.sort();
    ids.dedup();
    ids
}

/// Which family an identifier of the list belongs to.
pub fn id_kind(id: &str) -> &'static str {
    if id.starts_with("screen.") {
        "screen"
    } else if EXTRA_IDS.iter().any(|(e, _)| *e == id) {
        "element"
    } else if id.starts_with("modal.") && Modal::ALL.iter().any(|m| modal_id(*m) == id) {
        "modal"
    } else {
        "action"
    }
}

/// True if `id` is in `known` (the list from [`accessibility_ids`]) either
/// literally or as a concrete instance of a `<n>` / `<key>` pattern.
pub fn id_is_known(known: &[String], id: &str) -> bool {
    if known.binary_search_by(|k| k.as_str().cmp(id)).is_ok() {
        return true;
    }
    known.iter().filter(|k| k.contains('<')).any(|k| pattern_matches(k, id))
}

fn pattern_matches(pattern: &str, id: &str) -> bool {
    let pp: Vec<&str> = pattern.split('.').collect();
    let ip: Vec<&str> = id.split('.').collect();
    pp.len() == ip.len()
        && pp.iter().zip(&ip).all(|(p, i)| match *p {
            "<n>" => !i.is_empty() && i.chars().all(|c| c.is_ascii_digit()),
            "<key>" => {
                !i.is_empty() && i.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
            }
            lit => lit == *i,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kebab_cases() {
        assert_eq!(kebab("FundingWalletScreen"), "funding-wallet-screen");
        assert_eq!(kebab("Ui"), "ui");
        assert_eq!(kebab("PqMlkemToggled"), "pq-mlkem-toggled");
    }

    #[test]
    fn routes_list_is_complete_and_distinct() {
        let mut names: Vec<_> = ROUTES.iter().map(|r| route_name(*r)).collect();
        assert!(!names.contains(&"?"));
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 47);
    }

    #[test]
    fn list_is_sorted_unique_and_collision_free() {
        let ids = accessibility_ids();
        let mut s = ids.clone();
        s.sort();
        s.dedup();
        assert_eq!(ids, s);
        let n = ROUTES.len() + Modal::ALL.len() + action_ids().len() + EXTRA_IDS.len();
        assert_eq!(ids.len(), n, "an id is produced twice");
    }

    #[test]
    fn actions_are_parsed_from_every_enum() {
        let v = action_variants();
        assert!(v.len() >= 26, "{} enums", v.len());
        let ids = action_ids();
        for want in ["ui.nav-back", "onboarding.door-create", "backup-words.backup-continue", "compose.compose-send"] {
            assert!(ids.iter().any(|i| i == want), "{want} missing");
        }
    }

    /// The ids the onboarding mockup's native controls need, all in the
    /// generated list (actions come from the enums, the rest from EXTRA_IDS).
    #[test]
    fn onboarding_mockup_ids_exist_once() {
        let ids = accessibility_ids();
        for want in [
            "onboarding.door-create-device",
            "onboarding.door-create-dice",
            "onboarding.door-create-with-salt",
            "onboarding.restore-saved-key",
            "onboarding.more-options",
            "onboarding.more-options-menu",
            "onboarding.create-12",
            "onboarding.create-18",
            "onboarding.create-dice",
            "onboarding.own-randomness",
            "onboarding.randomness-field",
            "onboarding.saved-key-notice",
            "onboarding.key-lost-card",
            "onboarding.key-lost-restore",
            "onboarding.key-lost-create",
            "onboarding.key-lost-confirm",
            "onboarding.key-lost-confirm-create",
            "backup-words.advanced-toggle",
            "backup-words.salt-field",
            "account-picker.name-field",
            "account-picker.show-more-accounts",
            "import-key.paste-import",
            "import-key.import-scan",
            "import-key.import-file",
            "import-key.feedback",
            "quiz.word-field-1",
            "quiz.word-field-2",
            "quiz.word-field-3",
            "entropy-source.device-row",
            "entropy-source.dice-row",
        ] {
            assert_eq!(ids.iter().filter(|i| i.as_str() == want).count(), 1, "{want}");
        }
        // The two entropy-source rows are distinct controls.
        assert_ne!("entropy-source.device-row", "entropy-source.dice-row");
        // New action ids come from the enums, never from the table.
        for generated in ["onboarding.door-create-device", "account-picker.show-more-accounts"] {
            assert!(!EXTRA_IDS.iter().any(|(e, _)| *e == generated), "{generated} hand-typed");
        }
    }

    #[test]
    fn patterns_match_concrete_ids() {
        let k = accessibility_ids();
        assert!(id_is_known(&k, "home.note-row.12"));
        assert!(id_is_known(&k, "home.note-row.0.text"));
        assert!(id_is_known(&k, "funding-wallets.row.my-wallet_1"));
        assert!(!id_is_known(&k, "home.note-row.x"));
        assert!(!id_is_known(&k, "home.note-row"));
        assert!(!id_is_known(&k, "screen.nowhere"));
    }
}
