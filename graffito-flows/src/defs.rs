//! F1-F14, written against the UX the Slint app has today. The source of
//! truth for `graffito-shell/flows/*.json`.
//!
//! Data is invented or public test material only: the all-"abandon" phrase,
//! an all-0x11 hex key, and keys/addresses the `test_material` hook
//! generates at run time. A step that cannot be derived from the app source
//! carries `todo` with what is unknown.

use crate::model::{Args, Flow, Preconditions, Step};
use graffito_shell::fixture::route_name;
use graffito_shell::ids::ROUTES;
use std::collections::BTreeMap;

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const HEX_KEY: &str = "1111111111111111111111111111111111111111111111111111111111111111";

fn pre(node: bool, fresh: bool) -> Preconditions {
    Preconditions { fixture: None, fresh_identity: fresh, node, network: "regtest".into(), note: None }
}

fn row(kv: &[(&str, &str)]) -> Args {
    kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
}

fn flow(id: &str, title: &str, p: Preconditions, steps: Vec<Step>) -> Flow {
    Flow { id: id.into(), title: title.into(), preconditions: p, tables: BTreeMap::new(), steps }
}

/// Terms accepted, the public test identity installed, on the notebook list.
fn login() -> Vec<Step> {
    vec![
        Step::hook("accept_terms_config", &[]),
        Step::hook("login_test_identity", &[("format", "mnemonic")]),
        Step::route("notebooks"),
    ]
}

/// Logged in, node configured, notebook funded and confirmed, on its home.
fn funded() -> Vec<Step> {
    let mut s = login();
    s.extend([
        Step::hook("node_config", &[]),
        Step::tap_args("notebooks.open-notebook", &[("index", "0")]),
        Step::route("home"),
        Step::hook("fund_from_test_wallet", &[("sats", "100000")]),
        Step::hook("mine_blocks", &[("n", "1")]),
        Step::tap("ui.refresh"),
        Step::cb("refresh notes=*").timeout(30000),
        Step::text_contains("home.balance", "100,000 sats"),
    ]);
    s
}

pub fn f01() -> Flow {
    flow("F01", "Create a 12-word seed, back up, pass the quiz, accept terms, land on notebooks", pre(false, true), vec![
        Step::route("terms"),
        Step::shot("f01-terms"),
        Step::tap("terms.accept-terms"),
        Step::cb("accept-terms target=0"),
        Step::route("onboarding"),
        Step::tap_args("onboarding.door-create", &[("words", "12")]),
        Step::cb("door=create words=12"),
        Step::route("entropy-source"),
        Step::tap_args("entropy-source.pick-entropy-source", &[("source", "device")]),
        Step::route("backup-words"),
        Step::text_non_empty("backup-words.words"),
        Step::shot("f01-backup-words"),
        Step::tap("backup-words.backup-continue"),
        Step::route("quiz"),
        Step::type_text("quiz.answer-field", "definitely wrong words here"),
        Step::tap("quiz.quiz-submit"),
        Step::route("quiz"),
        Step::text_non_empty("ui.status").note("a wrong answer surfaces a status message and activates nothing"),
        Step::hook("answer_quiz", &[("words", "backup-words.words"), ("prompt", "quiz.prompt"), ("into", "quiz.answer-field")]),
        Step::tap("quiz.quiz-submit"),
        Step::cb("identity kind=mnemonic account=0 *"),
        Step::route("notebooks"),
        Step::text_equals("notebooks.row.0.name", "Notebook 1"),
        Step::shot("f01-notebooks"),
    ])
}

pub fn f02() -> Flow {
    let mut f = flow("F02", "Import matrix: mnemonic, hex, WIF, xprv, dice (mirrors ui_flow_matrix_s1 to s6)", pre(false, true), vec![
        Step::hook("accept_terms_config", &[]),
        Step::repeat("import_formats", vec![
            Step::route("onboarding"),
            Step::tap("onboarding.door-import"),
            Step::cb("door=import"),
            Step::route("import-key"),
            Step::hook("test_material", &[("format", "${format}"), ("into", "import-key.field")]),
            Step::tap("import-key.import-confirm"),
            Step::cb("identity kind=* account=* index=* network=regtest address=*"),
            Step::route("${route}"),
            Step::shot("f02-import-${format}"),
            Step::hook("wipe_identity", &[]),
        ]),
        Step::route("onboarding"),
        // Dice door (s6): 50 rolls are enough for 12 words.
        Step::tap_args("onboarding.door-create", &[("words", "12")]),
        Step::route("entropy-source"),
        Step::tap_args("entropy-source.pick-entropy-source", &[("source", "dice")]),
        Step::route("dice"),
        Step::repeat("dice_rolls", vec![Step::tap("dice.face.${face}")]),
        Step::tap("dice.dice-continue"),
        Step::cb("dice-continue rolls=50 words=* entropy=*"),
        Step::route("backup-words"),
        Step::tap("backup-words.backup-continue"),
        Step::route("quiz"),
        Step::hook("answer_quiz", &[("words", "backup-words.words"), ("prompt", "quiz.prompt"), ("into", "quiz.answer-field")]),
        Step::tap("quiz.quiz-submit"),
        Step::route("notebooks"),
        Step::text_equals("notebooks.row.0.name", "Notebook 1"),
    ]);
    f.tables.insert(
        "import_formats".into(),
        vec![
            row(&[("format", "mnemonic"), ("route", "notebooks")]),
            row(&[("format", "hex"), ("route", "home")]),
            row(&[("format", "wif"), ("route", "home")]),
            // A root (depth 0) key imports like a phrase: account 0, its first
            // notebook, the notebook list (no account picker since 2026-07-22).
            row(&[("format", "xprv"), ("route", "notebooks")]),
        ],
    );
    f.tables.insert(
        "dice_rolls".into(),
        (0..50).map(|i| row(&[("face", &((i % 6) + 1).to_string())])).collect(),
    );
    // Material the rows type (documented here so the data is in one place):
    // mnemonic = the public all-abandon phrase, hex = all 0x11 bytes.
    f.preconditions.note = Some(format!(
        "test_material mnemonic = \"{ABANDON}\"; hex = \"{HEX_KEY}\"; wif and xprv are generated at run time (xprv is a root, depth 0, key)"
    ));
    f
}

pub fn f03() -> Flow {
    let mut s = login();
    s.extend([
        Step::tap("notebooks.settings-open"),
        Step::route("settings"),
        Step::tap_args("settings.set-network", &[("network", "regtest")]),
        Step::text_equals("settings.network", "regtest"),
        // The preset is an index into `<network presets…>, "Bitcoin Core", ...`;
        // regtest has no Esplora presets, so Bitcoin Core is index 0.
        Step::tap_args("settings.set-node-preset", &[("index", "0")]),
        Step::type_text("settings.node-address-field", "$NODE_URL"),
        Step::type_text("settings.node-user-field", "$NODE_USER"),
        Step::type_text("settings.node-pass-field", "$NODE_PASS"),
        Step::tap("settings.set-node-core-creds"),
        Step::cb("set-node-core-creds ok user_len=* pass_len=* persist=*"),
        Step::tap("settings.set-node-address"),
        Step::wait_for("settings.node-health", 30000),
        Step::text_non_empty("settings.node-health"),
        Step::text_contains("settings.node-health", "TODO")
            .todo("format_node_status (settings.rs): all-clear is \"connected · tip N\", otherwise a joined list of warnings (no txindex, pruned, IBD, rescanning); which one a given node yields is a property of the node, so pin the test node's configuration first"),
        Step::shot("f03-settings-node"),
    ]);
    flow("F03", "Settings: regtest, Core RPC node with credentials, health check", pre(true, true), s)
}

pub fn f04() -> Flow {
    let mut s = funded();
    s.extend([
        Step::text_contains("home.balance", " sats · block "),
        Step::shot("f04-funded-home"),
    ]);
    flow("F04", "Fund the notebook from the test wallet, sync, balance and block height shown", pre(true, true), s)
}

pub fn f05() -> Flow {
    let mut s = funded();
    s.extend([
        Step::tap("home.compose-open"),
        Step::cb("compose-open"),
        Step::route("compose"),
        Step::tap_args("compose.set-compose-visibility", &[("visibility", "public")]),
        Step::type_text("compose.text-field", "hello regtest"),
        Step::cb("compose-text len=13"),
        Step::tap("compose.compose-send"),
        Step::cb("compose id=* txid=* fee=* vsize=* to=* private=false*broadcast=ok").timeout(60000)
            .note("inferred: a key-holding identity broadcasts directly; watch-only identities go through the confirm screen"),
        Step::hook("mine_blocks", &[("n", "1")]),
        Step::tap("ui.refresh"),
        Step::cb("refresh notes=*").timeout(30000),
        Step::route("home"),
        Step::text_contains("home.note-row.0.text", "hello regtest"),
        Step::text_contains("home.note-row.0.status", "confirmed"),
        Step::shot("f05-public-note-confirmed"),
    ]);
    flow("F05", "Public note: compose, confirm, broadcast, mine, note shows confirmed with the same text", pre(true, true), s)
}

pub fn f06() -> Flow {
    let mut s = funded();
    s.extend([
        Step::tap("home.compose-open"),
        Step::route("compose"),
        Step::tap_args("compose.set-compose-visibility", &[("visibility", "private")]),
        Step::tap_args("compose.set-passphrase-enabled", &[("enabled", "true")]),
        Step::type_text("compose.passphrase-field", "regtest passphrase"),
        Step::type_text("compose.text-field", "private regtest note"),
        Step::tap("compose.compose-send"),
        Step::cb("compose id=* txid=* fee=* vsize=* to=* private=true*broadcast=ok").timeout(60000),
        Step::hook("mine_blocks", &[("n", "1")]),
        Step::hook("relaunch", &[]),
        Step::hook("stub_auth", &[("result", "ok")]),
        Step::tap("onboarding.restore-saved-key")
            .todo("whether a relaunch lands on the restore door or auto-unlocks depends on config.auto_unlock; cb: boot auto-unlock=N tells which"),
        Step::tap_args("home.open-note", &[("index", "0")]),
        Step::cb("open-note id=* status=* decrypted=*"),
        Step::route("note"),
        Step::type_text("note.passphrase-field", "regtest passphrase"),
        Step::tap("note.unlock-note"),
        Step::cb("unlock-note ok*"),
        Step::text_equals("note.detail", "private regtest note"),
        Step::shot("f06-private-note-unlocked"),
    ]);
    flow("F06", "Private self-note with a passphrase; relaunch; unlock", pre(true, true), s)
}

pub fn f07() -> Flow {
    let mut s = funded();
    s.extend([
        // note to a contact
        Step::tap("home.compose-open"),
        Step::route("compose"),
        Step::hook("test_material", &[("format", "address"), ("into", "compose.recipient-field")]),
        Step::type_text("compose.text-field", "hello contact"),
        Step::tap("compose.compose-send"),
        Step::cb("compose-request private=* directed=true recipients=1 *"),
        Step::cb("compose id=* txid=* fee=* vsize=* to=* private=* broadcast=ok").timeout(60000),
        // multi-recipient
        Step::tap("home.compose-open"),
        Step::route("compose"),
        Step::hook("test_material", &[("format", "address"), ("into", "compose.recipient-field")]),
        Step::tap("compose.add-recipient-open"),
        Step::hook("test_material", &[("format", "address"), ("into", "compose.recipient-field")]),
        Step::type_text("compose.text-field", "hello both"),
        Step::tap("compose.compose-send"),
        Step::cb("compose-request private=* directed=true recipients=2 *"),
        Step::hook("mine_blocks", &[("n", "1")]),
        // reply all, as a recipient
        Step::hook("login_test_identity", &[("format", "recipient-of-last-note")])
            .todo("how a second test identity (a recipient of the multi-recipient note) is installed and synced is not defined by any Slint test; ui_flow_multi_reply_all builds the state in-process"),
        Step::tap_args("home.open-note", &[("index", "0")]),
        Step::route("note"),
        Step::tap("note.reply-all-to-note"),
        Step::cb("reply-all to=* n=*"),
        Step::route("compose"),
    ]);
    flow("F07", "Note to a contact; multi-recipient note; reply all", pre(true, true), s)
}

pub fn f08() -> Flow {
    let mut s = funded();
    s.extend([
        Step::tap("home.compose-open"),
        Step::route("compose"),
        Step::type_text("compose.text-field", "speed me up"),
        Step::tap("compose.compose-send"),
        Step::cb("compose id=* txid=* fee=* vsize=* to=* private=* broadcast=ok").timeout(60000),
        Step::tap("ui.open-activity"),
        Step::cb("open-activity"),
        Step::route("activity"),
        Step::text_contains("activity.row.0.status", "pending"),
        Step::tap_args("activity.act-bump-open", &[("index", "0")]),
        Step::cb("bump-open ref=* old=* min=*"),
        Step::modal("bump-dialog"),
        Step::tap("modals.act-bump-confirm"),
        Step::cb("act-bump ref=* txid=* fee=* rate=* ok").timeout(60000),
        Step::hook("mine_blocks", &[("n", "1")]),
        Step::tap("ui.refresh"),
        Step::cb("refresh notes=*").timeout(30000),
        Step::text_contains("activity.row.0.status", "confirmed"),
    ]);
    flow("F08", "Activity: pending, speed up (RBF), mine, confirmed", pre(true, true), s)
}

pub fn f09() -> Flow {
    let mut s = funded();
    s.extend([
        // a second coin, so there is something to consolidate
        Step::hook("fund_from_test_wallet", &[("sats", "50000")]),
        Step::hook("mine_blocks", &[("n", "1")]),
        Step::tap("ui.refresh"),
        Step::cb("refresh notes=*").timeout(30000),
        Step::tap("ui.open-notebooks"),
        Step::tap("notebooks.settings-open"),
        Step::tap("settings.open-coins"),
        Step::route("coins"),
        Step::wait_for("coins.row.1", 10000),
        Step::tap("ui.consolidate-open"),
        Step::route("confirm"),
        Step::cb("confirm show kind=*"),
        Step::tap("confirm.confirm-broadcast"),
        Step::cb("consolidate txid=* value=* fee=*").timeout(60000),
        Step::hook("mine_blocks", &[("n", "1")]),
        // sweep to an address
        Step::tap("settings.sweep-open"),
        Step::route("sweep"),
        Step::hook("test_material", &[("format", "address"), ("into", "sweep.address-field")]),
        Step::tap("sweep.sweep-send"),
        Step::route("confirm"),
        Step::tap("confirm.confirm-broadcast"),
        Step::cb("sweep txid=* value=* fee=* notebooks=*").timeout(60000),
    ]);
    flow("F09", "Coins: consolidate; sweep to an address", pre(true, true), s)
}

pub fn f10() -> Flow {
    let mut s = funded();
    s.extend([
        Step::tap("home.compose-open"),
        Step::route("compose"),
        Step::tap("compose.open-funding-screen"),
        Step::hook("test_material", &[("format", "descriptor"), ("into", "funding-wallet.descriptor-field")]),
        Step::tap("funding-wallet-screen.funding-use"),
        Step::cb("funding-refresh notebook=* spending=*")
            .todo("the descriptor import (on_funding_use) prints no cb: line; funding-refresh is logged only when the refresh control's scan lands, so this step needs a refresh tap or a different observable"),
        Step::type_text("compose.text-field", "funded externally"),
        Step::tap("compose.fund-build"),
        Step::route("export-psbt"),
        Step::text_non_empty("export-psbt.base64"),
        Step::hook("psbt_walletprocess", &[("psbt_of", "export-psbt.base64"), ("deliver", "scan")]),
        Step::tap("export-psbt.psbt-goto-import"),
        Step::route("import-signed-psbt"),
        Step::tap("import-signed-psbt.psbt-import-scan"),
        Step::cb("psbt-scan ok"),
        Step::route("confirm"),
        Step::tap("confirm.confirm-broadcast"),
        Step::cb("fund-broadcast txid=* ok").timeout(60000),
    ]);
    flow("F10", "Funding wallet from the test wallet's descriptor; export PSBT; sign with walletprocesspsbt; import; broadcast", pre(true, true), s)
}

pub fn f11() -> Flow {
    let mut s = login();
    s.extend([
        Step::tap("notebooks.settings-open"),
        Step::hook("stub_auth", &[("result", "ok")]),
        Step::tap("settings.reveal-private"),
        Step::route("private-keys"),
        Step::repeat("private_formats", vec![
            Step::tap_args("private-keys.private-select", &[("format", "${format}")]),
            Step::cb("private-select fmt=${format}"),
            Step::text_non_empty("private-keys.value"),
            Step::shot("f11-private-${format}"),
        ]),
        Step::tap("ui.reveal-hide"),
        Step::cb("hide-reveal"),
        // quantum key
        Step::tap("settings.open-pq-keys"),
        Step::route("quantum-keys"),
        Step::tap("quantum-keys.pq-generate"),
        Step::text_non_empty("quantum-keys.public-value"),
        // "Backup private key…" on a generated key opens the backup dialog;
        // Copy works on every platform (Save… is desktop-only).
        Step::tap("ui.open-pq-backup-confirm"),
        Step::modal("pq-backup-confirm"),
        Step::tap("modals.pq-copy-private"),
        Step::tap("ui.nav-back"),
    ]);
    let mut f = flow("F11", "Private keys behind auth (stubbed), one format at a time; quantum key generate and export", pre(false, true), s);
    f.tables.insert(
        "private_formats".into(),
        ["hex", "wif", "xprv", "recovery"].iter().map(|x| row(&[("format", x)])).collect(),
    );
    f
}

pub fn f12() -> Flow {
    let mut s = login();
    s.extend([
        Step::tap("notebooks.create-notebook"),
        Step::wait_for("notebooks.row.1", 10000),
        Step::tap_args("notebooks.nb-rename-start", &[("index", "0")]),
        Step::modal("nb-rename"),
        Step::type_text("modal.nb-rename.field", "Renamed"),
        Step::tap("modals.nb-rename-save"),
        Step::text_equals("notebooks.row.0.name", "Renamed"),
        Step::tap("notebooks.settings-open"),
        Step::tap("settings.open-account-picker"),
        Step::route("account-picker"),
        Step::tap_args("account-picker.pick-account", &[("index", "1")]),
        Step::route("notebooks"),
        Step::text_equals("notebooks.row.0.name", "Notebook 1"),
        Step::shot("f12-second-account"),
    ]);
    flow("F12", "Notebooks: new, rename, switch account", pre(false, true), s)
}

pub fn f13() -> Flow {
    let mut s = login();
    s.extend([
        Step::hook("relaunch", &[]),
        Step::cb("boot auto-unlock=*")
            .todo("printed only on a keychain boot (an APP_KEY boot prints nothing)"),
        Step::route("notebooks")
            .todo("a keychain boot lands on notebooks only with config.auto_unlock; otherwise the onboarding restore door shows (src/lib.rs boot comment), so this needs stub_auth plus a restore-saved-key tap once the boot mode is fixed"),
        Step::text_equals("notebooks.row.0.name", "Notebook 1"),
        Step::tap("notebooks.settings-open"),
        Step::tap("ui.open-reset-confirm"),
        Step::modal("reset-confirm"),
        Step::tap("modals.reset-identity"),
        Step::route("onboarding"),
        Step::hook("relaunch", &[]),
        Step::route("onboarding"),
    ]);
    flow("F13", "Relaunch keeps state; reset wipes it", pre(false, true), s)
}

pub fn f14() -> Flow {
    let mut f = flow("F14", "The 28-screen screenshot tour", Preconditions { fixture: Some("home".into()), ..pre(false, false) }, vec![
        Step::repeat("tour", vec![
            Step::hook("load_fixture", &[("name", "${fixture}")]),
            Step::wait_for("screen.${route}", 5000),
            Step::route("${route}"),
            Step::shot("tour-${route}"),
        ]),
    ]);
    f.tables.insert(
        "tour".into(),
        ROUTES.iter().map(|r| row(&[("route", route_name(*r)), ("fixture", route_name(*r))])).collect(),
    );
    f.preconditions.note = Some("rows are generated from the Route enum; each screen is loaded as its named shell fixture".into());
    f
}

/// All fourteen flows, F01 to F14.
pub fn all() -> Vec<Flow> {
    vec![f01(), f02(), f03(), f04(), f05(), f06(), f07(), f08(), f09(), f10(), f11(), f12(), f13(), f14()]
}

/// File stem for a flow: `F01-<kebab title head>`.
pub fn file_stem(f: &Flow) -> String {
    let slug: Vec<&str> = match f.id.as_str() {
        "F01" => vec!["create-seed"],
        "F02" => vec!["import-matrix"],
        "F03" => vec!["settings-node"],
        "F04" => vec!["fund-notebook"],
        "F05" => vec!["public-note"],
        "F06" => vec!["private-note"],
        "F07" => vec!["contact-notes"],
        "F08" => vec!["activity-rbf"],
        "F09" => vec!["coins"],
        "F10" => vec!["funding-wallet-psbt"],
        "F11" => vec!["private-keys"],
        "F12" => vec!["notebooks"],
        "F13" => vec!["relaunch-reset"],
        _ => vec!["screen-tour"],
    };
    format!("{}-{}", f.id, slug.join("-"))
}
