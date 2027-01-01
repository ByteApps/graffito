//! Unlock, then continue, through the driver's own dispatch: every tap that
//! needs the missing seed asks once and then finishes; anything else that can
//! happen meanwhile leaves the wallet, the screen and the key store alone.

use super::money_text_tests::{add_spending, open_sweep, wallet};
use super::review_plaintext_tests::{fill_draft, funded, funded_with_spending};
use super::cloud_key_tests::{stamp, FakeBackup};
use super::unlock::needs_seed;
use super::*;
use crate::app::boot_keys::{QuantumAnswer, ScriptedQuantum, SCRIPTED_QUANTUM, SCRIPTED_UNLOCKS};
use crate::driver::Ctx;
use crate::*;
use app_core::notes_core::pq::{MlKemAlg, MlKemKeypair};

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
pub(super) const OTHER: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";

pub(super) type Answer = Result<Option<Zeroizing<String>>, String>;

pub(super) fn key(text: &str) -> Answer {
    Ok(Some(text.to_string().into()))
}

/// An app whose key store answers when the test says so.
pub(super) struct App {
    pub(super) st: State,
    pub(super) ctx: Ctx,
}

impl App {
    /// `st` with its seed gone from memory.
    pub(super) fn locked(st: State) -> App {
        let ctx = Ctx::stub(true, st.poster.clone());
        SCRIPTED_UNLOCKS.with(|s| *s.borrow_mut() = Some(Vec::new()));
        let mut app = App { st, ctx };
        app.st.settle_screens();
        app.st.keys.material.clear();
        app
    }

    /// The driver's step: the handler, its effects, the settling before a publish.
    pub(super) fn effects(&mut self) {
        self.st.settle_screens();
        while !self.st.effects.is_empty() {
            for Effect::Invoke(a) in std::mem::take(&mut self.st.effects) {
                self.st.dispatch_action(a, &self.ctx);
            }
            self.st.settle_screens();
        }
    }

    pub(super) fn tap(&mut self, a: impl Into<Action>) {
        self.st.dispatch_action(a.into(), &self.ctx);
        self.effects();
    }

    /// The wallet generation of each question since [`App::locked`].
    fn questions(&self) -> Vec<u64> {
        SCRIPTED_UNLOCKS.with(|s| s.borrow().clone().unwrap())
    }

    pub(super) fn asked(&self) -> usize {
        self.questions().len()
    }

    /// The key store answers its last question.
    pub(super) fn answer(&mut self, r: Answer) {
        let gen = *self.questions().last().expect("a question");
        self.st.finish_unlock(gen, r);
        self.effects();
    }

    pub(super) fn status(&self) -> &str {
        &self.st.view.ui.status
    }
}

type Case = (&'static str, fn() -> State, fn() -> Action, fn(&State) -> bool);

fn on(mut st: State, screen: Route) -> State {
    st.view.ui.screen = screen;
    st
}

fn draft(private: bool) -> State {
    let mut st = funded_with_spending();
    fill_draft(&mut st, "hello", private, None);
    st.keys.pq_look.set(PqSaved::No); // Compose has asked
    st
}

fn sweep(kind: &str) -> State {
    let mut st = on(wallet(ABANDON, &[50_000, 20_000], &[], &[]), Route::Sweep);
    open_sweep(&mut st, kind);
    st
}

fn with_fees(st: &mut State) {
    st.fees = Some(FeeRates { fastest: 2.0, half_hour: 2.0, hour: 2.0, economy: 2.0, minimum: 1.0 });
    st.fees_fetched_at = Some(std::time::Instant::now());
}

fn combine_wallet() -> State {
    let mut st = wallet(ABANDON, &[50_000, 20_000], &[], &[]);
    with_fees(&mut st);
    st.on_consolidate_wallet_open();
    assert_eq!(st.view.account_picker.account_pick_mode, "wconsol", "{}", st.view.ui.status);
    st
}

fn combine_spending() -> State {
    let mut st = on(wallet(ABANDON, &[50_000], &[], &[]), Route::Coins);
    two_spending_coins(&mut st);
    st
}

pub(in crate::app) fn two_spending_coins(st: &mut State) {
    add_spending(st, 90_000);
    with_fees(st);
    let mut second = st.spending_coins[0].clone();
    second.vout = 1;
    st.spending_coins.push(second);
}

fn accounts(mode: &str) -> State {
    let mut st = on(funded(), Route::Settings);
    st.on_open_account_picker();
    if mode == "notebook" {
        st.on_create_notebook();
    }
    st
}

fn record(raw_hex: Option<String>, input_indexes: Vec<u32>, input_accounts: Vec<u32>) -> app_core::store::TxRecord {
    app_core::store::TxRecord {
        kind: "consolidate".into(),
        txids: vec!["ef".repeat(32)],
        status: app_core::store::NoteStatus::Pending,
        value: 1,
        fee: 1,
        vsize: 1,
        created_at: None,
        raw_hex,
        dest: String::new(),
        inputs: Vec::new(),
        dest_spk_hex: String::new(),
        input_accounts,
        input_indexes,
        dropped: false,
        mixed_inputs: false,
    }
}

/// Activity, with an unconfirmed transaction whose two inputs belong to
/// `input_accounts` (notebook 0 of each), as old versions recorded it.
fn activity(input_accounts: Vec<u32>) -> State {
    let mut st = sweep("consolidate");
    st.on_sweep_send();
    let raw = st.pending_broadcast.take().expect("signed").raw_hex;
    let inputs = |u: &app_core::store::LedgerUtxo| app_core::store::TxInput { txid: u.txid.clone(), vout: u.vout, value: u.value };
    let store = st.store.as_mut().unwrap();
    let mut rec = record(Some(raw), Vec::new(), input_accounts);
    rec.inputs = store.utxos.iter().map(inputs).collect();
    assert_eq!(rec.inputs.len(), 2);
    store.txs = vec![rec];
    on(st, Route::Activity)
}

fn retry() -> Action {
    UiAction::ActRetry("ef".repeat(32), false).into()
}

/// The Speed up dialog of a transaction signed by the notebooks `indexes`.
fn speed_up(indexes: Vec<u32>, rate: &str) -> State {
    let mut st = funded();
    st.store.as_mut().unwrap().txs.push(record(None, indexes, Vec::new()));
    st.view.ui.bump_ref = "ef".repeat(32);
    st.view.modals.bump_rate = rate.into();
    st
}

fn reviews(st: &State, kind: &str) -> bool {
    st.view.ui.screen == Route::Confirm && st.pending_broadcast.as_ref().is_some_and(|p| p.kind == kind)
}

/// Every tap that needs the seed: where it is made, and how it shows it is done.
const NEEDING: &[Case] = &[
    ("open notebook", || on(funded(), Route::Notebooks), || NotebooksAction::OpenNotebook(0).into(), |s| s.view.ui.screen == Route::Home),
    ("create notebook", || accounts("notebook"), || AccountPickerAction::PickAccount(3).into(), |s| s.nb_index == 3),
    ("spending send", || draft(true), || ComposeAction::SpendingComposeSend.into(), |s| reviews(s, "compose-spending")),
    (
        "mixed send",
        || {
            let mut st = draft(false);
            st.mixed_selected = vec![("notebook".into(), "cd".repeat(32), 0), ("spending".into(), "ab".repeat(32), 0)];
            st
        },
        || ComposeAction::ComposeSendMixed.into(),
        |s| reviews(s, "compose-mixed"),
    ),
    ("sweep", || sweep("sweep"), || SweepAction::SweepSend.into(), |s| reviews(s, "sweep")),
    ("combine wallet", combine_wallet, || AccountPickerAction::PickAccount(0).into(), |s| s.view.ui.screen == Route::Confirm),
    ("combine spending", combine_spending, || CoinsAction::SpendingConsolidateOpen.into(), |s| s.view.ui.screen == Route::Confirm),
    ("network", || on(funded(), Route::Settings), || SettingsAction::SetNetwork("signet".into()).into(), |s| {
        s.network == Network::Signet && s.ident.as_ref().unwrap().address.starts_with("tb1")
    }),
    ("iCloud", || on(funded(), Route::Settings), || UiAction::SetIcloudBackup(true).into(), |s| s.icloud_backup && s.view.ui.icloud_backup),
    ("account list", || on(funded(), Route::Settings), || SettingsAction::OpenAccountPicker.into(), |s| {
        s.view.account_picker.accounts.len() == 5
    }),
    ("more accounts", || accounts("switch"), || AccountPickerAction::ShowMoreAccounts.into(), |s| {
        s.view.account_picker.accounts.len() == 10 && !s.view.account_picker.accounts_loading
    }),
    ("account page", || accounts("switch"), || AccountPickerAction::AccountsPage(1).into(), |s| s.view.account_picker.account_page == 1),
    ("switch account", || accounts("switch"), || AccountPickerAction::PickAccount(1).into(), |s| s.account == 1),
    ("public keys", || on(funded(), Route::Settings), || SettingsAction::RevealPublic.into(), |s| {
        s.view.public_keys.reveal_public_rows.len() == 2
    }),
    ("retry of another account's", || activity(vec![0, 1]), retry, |s| {
        let other = app_core::keyexport::export_formats(ABANDON, Network::Regtest, 1, 0).unwrap().leaf_wif.unwrap();
        let other = realize(&parse_key_material(&other, Network::Regtest).unwrap(), Network::Regtest, 0, 0).unwrap().address;
        reviews(s, "rebroadcast") && s.view.confirm.confirm_inputs.iter().any(|r| r.address_full == other)
    }),
];

#[test]
fn every_tap_that_needs_the_seed_asks_once_and_finishes() {
    for (what, start, tap, done) in NEEDING {
        let mut app = App::locked(start());
        app.tap(tap());
        assert_eq!((app.asked(), app.status()), (1, copy::UNLOCK_WAITING), "{what}");
        assert!(!done(&app.st), "{what}: ran before the answer");
        // An effect that was queued before the answer has no part in it.
        app.st.effects.push(Effect::Invoke(UiAction::CancelRename.into()));
        app.st.finish_unlock(app.st.wallet_gen, key(ABANDON));
        // The answer itself ran the tap: nothing is left that a later worker
        // result could get in front of, or that could ask again.
        assert!(app.st.keys.pending_unlock.is_none(), "{what}");
        assert!(!app.st.effects.contains(&Effect::Invoke(tap())), "{what}: queued");
        assert!(done(&app.st) || *what == "more accounts", "{what}: not run by the answer: {}", app.status());
        app.effects();
        assert!(done(&app.st), "{what}: {}", app.status());
        assert_eq!(app.asked(), 1, "{what}: one prompt");
        assert_eq!(app.st.keys.material.origin(), Some(SeedOrigin::KeyStore), "{what}");
        assert_ne!(app.status(), copy::UNLOCK_WAITING, "{what}");
    }
}

/// The same taps with the seed in memory ask nothing, and neither does a
/// watch-only wallet or no wallet.
#[test]
fn nothing_is_asked_with_the_seed_in_hand_or_without_one_to_have() {
    const TPUB: &str = "tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX";
    for (what, start, tap, done) in NEEDING {
        let mut app = App::locked(start());
        app.st.keys.material.set(ABANDON.to_string().into(), SeedOrigin::KeyStore);
        if *what == "iCloud" {
            app.st.view.ui.icloud_backup = true; // the front end moved it
        }
        app.tap(tap());
        assert!(app.asked() == 0 && done(&app.st), "{what}: {}", app.status());

        let mut st = start();
        st.activate(TPUB, false).unwrap();
        assert!(!needs_seed(&tap(), &st), "{what}: watch-only");
        st.forget_wallet();
        assert!(!needs_seed(&tap(), &st), "{what}: no wallet");
    }
}

/// What must not move when a tap is given up.
fn state_of(app: &App) -> impl PartialEq + std::fmt::Debug {
    let s = &app.st;
    let notebooks: Vec<u32> = s.notebooks.as_ref().unwrap().active(s.account).map(|m| m.index).collect();
    (
        (s.view.ui.screen, s.network, s.account, s.nb_index, s.icloud_backup, s.view.ui.icloud_backup),
        (s.ident.as_ref().unwrap().address.clone(), notebooks, s.pending_broadcast.is_some(), s.wconsol.is_some()),
        s.view.account_picker.clone(),
    )
}

#[test]
fn a_tap_that_is_not_unlocked_changes_nothing_and_never_asks_again() {
    let answers: [(Answer, &str); 6] = [
        (Err("cancelled".into()), copy::UNLOCK_CANCELLED),
        (Err(keychain::KEY_LOCKED.into()), copy::UNLOCK_CANCELLED),
        (Ok(None), copy::UNLOCK_NO_KEY),
        (Err("busy".into()), copy::SAVED_KEY_UNREAD),
        (key(OTHER), copy::UNLOCK_OTHER_WALLET),
        (Err(keychain::KEY_LOST.into()), copy::KEYSTORE_KEY_LOST_TITLE),
    ];
    for (what, start, tap, done) in NEEDING {
        for (answer, line) in &answers {
            let mut app = App::locked(start());
            let before = state_of(&app);
            if *what == "iCloud" {
                app.st.view.ui.icloud_backup = true; // the front end moved it
            }
            app.tap(tap());
            app.answer(answer.clone());
            assert_eq!(state_of(&app), before, "{what}: {line}");
            assert_eq!((app.status(), app.asked()), (*line, 1), "{what}");
            assert!(!done(&app.st) && !app.st.has_material(), "{what}: {line}");
            assert_eq!(app.st.view.onboarding.key_lost, *line == copy::KEYSTORE_KEY_LOST_TITLE, "{what}");
            app.tap(tap()); // the user may try again
            assert_eq!(app.asked(), 2, "{what}: {line}");
        }
    }
}

/// The master private keys of [`ABANDON`] and [`OTHER`] (test networks).
const ABANDON_MASTER: &str = "tprv8ZgxMBicQKsPe5YMU9gHen4Ez3ApihUfykaqUorj9t6FDqy3nP6eoXiAo2ssvpAjoLroQxHqr3R5nE3a5dU3DHTjTgJDd7zrbniJr6nrCzd";
const OTHER_MASTER: &str = "tprv8ZgxMBicQKsPdmJDTZGgBJBD9GSh9T19Y5X3Yph6QxF1LkWqkBDqqw7S8zrEB3KK8MV5eEv5TsyqbMM937JryFRftXC6rDoXtVohzzQovoo";

/// Whatever kind of key the wallet was imported as, its own text opens it and
/// no other text does: another phrase, another form of the very same key, its
/// public key, another account.
#[test]
fn only_the_open_wallets_own_key_is_accepted() {
    let forms = |phrase, account| app_core::keyexport::export_formats(phrase, Network::Regtest, account, 0).unwrap();
    let (first, fifth) = (forms(ABANDON, 0), forms(ABANDON, 5));
    let xprv = |f: &app_core::keyexport::ExportFormats| f.account_xprv.as_ref().unwrap().to_string();
    let wif = |f: &app_core::keyexport::ExportFormats| f.leaf_wif.as_ref().unwrap().to_string();
    let hex = |f: &app_core::keyexport::ExportFormats| f.leaf_hex.as_ref().unwrap().to_string();
    // The wallet, the account it is open on, its text.
    let wallets: [(&str, u32, String); 10] = [
        ("phrase", 0, ABANDON.into()),
        ("phrase, account 5", 5, ABANDON.into()),
        ("master xprv", 0, ABANDON_MASTER.into()),
        ("master xprv, account 5", 5, ABANDON_MASTER.into()),
        ("account xprv", 0, xprv(&first)),
        ("xprv of account 5", 0, xprv(&fifth)),
        ("WIF", 0, wif(&first)),
        ("WIF of account 5", 0, wif(&fifth)),
        ("hex", 0, hex(&first)),
        ("hex of account 5", 0, hex(&fifth)),
    ];
    let other = forms(OTHER, 0);
    let strangers = [
        OTHER.to_string(), OTHER_MASTER.into(), xprv(&other), wif(&other), hex(&other),
        first.account_xpub.clone().unwrap(), "not a key".into(),
    ];
    for (what, account, own) in &wallets {
        let locked = || {
            let mut st = funded();
            st.forget_wallet();
            st.account = *account;
            st.activate(own, false).unwrap();
            st.ensure_notebook(0);
            let mut app = App::locked(on(st, Route::Notebooks));
            app.tap(NotebooksAction::OpenNotebook(0));
            assert_eq!(app.asked(), 1, "{what}");
            app
        };
        let mut app = locked();
        let address = app.st.ident.as_ref().unwrap().address.clone();
        app.answer(key(own));
        assert_eq!(app.st.view.ui.screen, Route::Home, "{what}: {}", app.status());
        assert!(app.st.keys.material.holds(own), "{what}");
        assert_eq!((app.st.ident.as_ref().unwrap().address.clone(), app.st.account), (address, *account), "{what}");

        let texts = wallets.iter().map(|(_, _, text)| text).chain(&strangers).filter(|text| *text != own);
        for (n, text) in texts.enumerate() {
            let mut app = locked();
            app.answer(key(text));
            assert_eq!((app.status(), app.st.view.ui.screen), (copy::UNLOCK_OTHER_WALLET, Route::Notebooks), "{what}: text {n}");
            assert!(!app.st.has_material(), "{what}: text {n}");
        }
    }
}

/// Worker results that land in the same step as the answer, before it: the
/// checks see what they changed, and the tap is given up.
#[test]
fn a_change_in_the_same_step_as_the_answer_discards_the_tap() {
    type Change = fn(&mut App);
    let changes: [(&str, Change); 4] = [
        ("screen", |a| a.st.dispatch_action(UiAction::SelectTab(ShellTab::Notes).into(), &a.ctx)),
        ("dialog", |a| a.st.dispatch_action(UiAction::OpenResetConfirm.into(), &a.ctx)),
        ("wallet", |a| {
            a.st.activate(OTHER, false).unwrap();
            a.st.keys.material.clear();
        }),
        // The two test networks share their addresses.
        ("network", |a| {
            let before = a.st.ident.as_ref().unwrap().address.clone();
            a.st.network = Network::Testnet4;
            a.st.activate(ABANDON, false).unwrap();
            a.st.keys.material.clear();
            assert_eq!(a.st.ident.as_ref().unwrap().address, before);
        }),
    ];
    for (what, change) in changes {
        let mut st = on(funded(), Route::Settings);
        st.on_set_network("signet".into());
        assert_eq!(st.network, Network::Signet);
        let mut app = App::locked(st);
        app.st.view.ui.icloud_backup = !app.st.icloud_backup; // the front end moved it
        app.tap(UiAction::SetIcloudBackup(app.st.view.ui.icloud_backup));
        change(&mut app); // no publish in between
        app.st.finish_unlock(app.st.wallet_gen, key(ABANDON));
        assert_eq!(app.status(), copy::UNLOCK_CANCELLED, "{what}");
        assert!(!app.st.has_material() && app.st.keys.pending_unlock.is_none(), "{what}");
        assert_eq!(app.st.view.ui.icloud_backup, app.st.icloud_backup, "{what}: the switch went back");
        app.effects();
        assert_eq!(app.asked(), 1, "{what}");
    }
}

/// A toast is not a dialog: one that fades or appears while the prompt is up
/// leaves the tap waiting.
#[test]
fn a_toast_during_the_prompt_does_not_drop_the_tap() {
    for shown_first in [true, false] {
        let mut app = App::locked(on(funded(), Route::Settings));
        if shown_first {
            app.tap(UiAction::SyncBusyToast);
        }
        assert_eq!(app.st.view.ui.toast_open, shown_first);
        app.tap(SettingsAction::SetNetwork("signet".into()));
        match shown_first {
            true => app.st.view.ui.toast_open = false, // its last tick
            false => app.tap(UiAction::SyncBusyToast),
        }
        app.effects();
        assert_eq!(app.status(), copy::UNLOCK_WAITING, "shown first: {shown_first}");
        app.answer(key(ABANDON));
        assert_eq!(app.st.network, Network::Signet, "shown first: {shown_first}");
    }
}

/// While the reveal of the private keys has its prompt up, a tap that needs
/// the seed puts up no second one; and the other way round.
#[test]
fn a_reveal_and_a_seed_tap_never_ask_together() {
    let mut app = App::locked(on(funded(), Route::Settings));
    // An epoch of its own: the read's real answer reaches no test.
    app.st.poster = Poster::with_epoch(Arc::new(|| {}), 0x5EED);
    app.tap(SettingsAction::RevealPrivate);
    let network = || SettingsAction::SetNetwork("signet".into());
    app.tap(network());
    app.st.view.ui.icloud_backup = !app.st.icloud_backup; // the front end moved it
    app.tap(UiAction::SetIcloudBackup(app.st.view.ui.icloud_backup));
    assert_eq!((app.asked(), app.st.network), (0, Network::Regtest));
    assert!(app.st.keys.pending_unlock.is_none());
    assert_eq!(app.st.view.ui.icloud_backup, app.st.icloud_backup, "the switch went back");
    app.st.apply_reveal_private(Err("cancelled".into()));
    app.tap(network());
    assert_eq!(app.asked(), 1, "asks once the reveal is answered");
    app.tap(SettingsAction::RevealPrivate);
    assert!(!app.st.keys.reveal_asked, "no reveal while the tap waits");
    app.answer(Err("cancelled".into()));

    app.tap(SettingsAction::RevealPrivate);
    assert!(app.st.keys.reveal_asked);
    app.tap(UiAction::OpenResetConfirm);
    app.tap(ModalsAction::ResetIdentity); // drops that answer
    assert!(!app.st.keys.reveal_asked);
}

/// Settings is open while the key store answers: the line under it follows.
#[test]
fn the_answer_updates_the_key_storage_line() {
    use keychain::SecurityLevel::{Tee, Unknown};
    let report = |level| REPORTED_KEY_PROTECTION.with(|c| c.set(Some((level, false, false))));
    let line = |app: &App| app.st.view.settings.key_storage_line.to_string();
    for (before, answer, want) in [
        (Tee, Err(keychain::KEY_LOST.to_string()), ""),
        (Unknown, Err("cancelled".into()), copy::KEY_STORAGE_TEE),
        (Unknown, key(ABANDON), copy::KEY_STORAGE_TEE),
    ] {
        report(before);
        let mut app = App::locked(funded());
        app.tap(UiAction::SelectTab(ShellTab::Settings));
        app.tap(SettingsAction::OpenAccountPicker);
        assert_eq!(line(&app), if before == Tee { copy::KEY_STORAGE_TEE } else { "" });
        report(Tee);
        app.answer(answer);
        assert_eq!(line(&app), want);
    }
}

/// Leaving the screen, a dialog on it, or the wallet gives the tap up, also
/// when the user is back before the answer.
#[test]
fn an_answer_after_the_user_moved_on_is_discarded() {
    let mut app = App::locked(on(funded(), Route::Settings));
    app.tap(SettingsAction::SetNetwork("signet".into()));
    app.tap(UiAction::SelectTab(ShellTab::Notes));
    assert_eq!(app.status(), copy::UNLOCK_CANCELLED, "one line");
    app.tap(UiAction::SelectTab(ShellTab::Settings));
    app.answer(key(ABANDON));
    assert_eq!((app.st.network, app.st.has_material()), (Network::Regtest, false), "screen");

    let mut app = App::locked(on(funded(), Route::Settings));
    app.st.view.ui.show_reset_confirm = true;
    app.tap(SettingsAction::SetNetwork("signet".into()));
    app.tap(UiAction::NavBack); // closes the dialog, same screen
    app.answer(key(ABANDON));
    assert_eq!((app.st.network, app.st.has_material()), (Network::Regtest, false), "dialog");

    let mut app = App::locked(on(funded(), Route::Settings));
    app.tap(SettingsAction::SetNetwork("signet".into()));
    app.tap(UiAction::OpenResetConfirm);
    app.tap(ModalsAction::ResetIdentity);
    assert!(app.st.keys.pending_unlock.is_none());
    app.answer(key(ABANDON));
    assert!(app.st.ident.is_none() && !app.st.has_material() && app.st.network == Network::Regtest, "reset");
    // The next wallet's own question is not answered by the old one.
    app.st.activate(ABANDON, false).unwrap();
    app.st.keys.material.clear();
    app.st.view.ui.screen = Route::Settings;
    app.tap(SettingsAction::SetNetwork("signet".into()));
    let old = app.questions()[0];
    app.st.finish_unlock(old, key(ABANDON));
    app.effects();
    assert!(!app.st.has_material() && app.st.network == Network::Regtest, "old question");

    let mut app = App::locked(on(funded(), Route::Settings));
    app.tap(SettingsAction::SetNetwork("signet".into()));
    app.st.activate(OTHER, false).unwrap();
    app.answer(key(OTHER)); // now the right key, but for another wallet's tap
    assert!(app.st.keys.material.holds(OTHER) && app.st.network == Network::Regtest, "another wallet");
}

/// Two taps are one prompt and one run, whatever the second one is; a reveal,
/// which has a prompt of its own, waits too.
#[test]
fn a_second_tap_while_waiting_is_ignored() {
    let mut app = App::locked(on(funded(), Route::Settings));
    app.tap(SettingsAction::SetNetwork("signet".into()));
    app.tap(SettingsAction::SetNetwork("signet".into()));
    app.tap(SettingsAction::OpenAccountPicker);
    app.tap(SettingsAction::RevealPrivate);
    assert_eq!((app.asked(), app.status()), (1, copy::UNLOCK_WAITING));
    app.answer(key(ABANDON));
    assert_eq!((app.st.network, app.st.view.ui.screen), (Network::Signet, Route::Settings));
    app.answer(key(OTHER)); // an answer nobody waits for
    assert!(app.st.keys.material.holds(ABANDON));
}

/// A send from notebook coins alone, and what runs on its own or only shows
/// public data, asks nothing.
#[test]
fn notebook_sends_scans_and_public_screens_ask_nothing() {
    // The queue is shared by all tests of this process.
    let _g = super::funding_activation_tests::LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut st = funded();
    fill_draft(&mut st, "hello", true, None);
    st.payfrom_active_source = "notebook".into();
    st.keys.pq_look.saved = PqSaved::No;
    let mut app = App::locked(st);
    app.tap(ComposeAction::ComposeSend);
    assert!(reviews(&app.st, "compose"), "{}", app.status());
    let mut app = App::locked(sweep("consolidate"));
    app.tap(SweepAction::SweepSend);
    assert_eq!(app.asked(), 0, "one notebook combined");

    let mut app = App::locked(accounts("switch"));
    for a in [
        Action::from(UiAction::Refresh),
        UiAction::RefreshNotebooks.into(),
        UiAction::RefreshCoins.into(),
        SettingsAction::SpendingRefresh.into(),
        CoinsAction::SpendingScanDeep.into(),
        AccountPickerAction::ShowMoreAccountsFrom(5).into(),
        NotebooksAction::CreateNotebook.into(),
        UiAction::SelectTab(ShellTab::Wallet).into(),
        UiAction::SelectTab(ShellTab::Settings).into(),
        SettingsAction::SetNetwork("regtest".into()).into(), // the network it is on
    ] {
        app.tap(a);
    }
    // The minute timer, and the results of scans.
    app.st.refresh_async();
    app.st.spending_refresh_async();
    app.st.drain_pending(&mut |_| {}, &mut |_| {});
    app.effects();
    assert_eq!(app.asked(), 0);
    assert!(!app.st.has_material());
    // The only read an unlock makes is the gated one, and only from a tap.
    let boot_keys = include_str!("boot_keys.rs");
    let body = boot_keys.split("fn unlock_for_tap").nth(1).unwrap().split("\n}\n").next().unwrap();
    assert!(body.contains("keychain::load_secret_gated(KEYCHAIN_ACCOUNT, crate::copy::UNLOCK_REASON)"));
    assert_eq!(body.matches("keychain::").count(), 1);
    assert_eq!(include_str!("unlock.rs").matches("unlock_for_tap(").count(), 1);
}

/// For each action of the new notebooks: whether anything answers it yet, and whether the key is
/// asked for once something does. Without a rest arm: a new action has to be decided here. Whoever
/// wires one in sets its first value, and then `needs_seed` has to say what the second one says.
fn decided(a: &NbkAction) -> (bool, bool) {
    const NOT_YET: bool = false;
    const WIRED: bool = true;
    match a {
        NbkAction::Unlock => (WIRED, true),
        // The secrets of the notebook make its account, open its book or sign for it.
        NbkAction::Create(_) | NbkAction::GiveUp(_) | NbkAction::ToldOfLost(_)
        | NbkAction::ToldOfCards(_) | NbkAction::LetGoMissing(..) | NbkAction::NameCard(_) => (WIRED, true),
        // Their page shows that Graffito is locked, with the button for `Unlock`.
        NbkAction::RefreshList | NbkAction::LookFurther | NbkAction::Open(_) | NbkAction::Refresh | NbkAction::SearchAgain(_)
        | NbkAction::AddBitcoin => (WIRED, false),
        // It has both addresses already, or none.
        NbkAction::UseOldAddress => (WIRED, false),
        // Only the list of notebooks.
        NbkAction::RenameStart(_) | NbkAction::Archive(..) => (WIRED, false),
        // These make a note and sign it, or open the book of what was sent.
        NbkAction::ReviewNote | NbkAction::Send(_) | NbkAction::SendAgain(_) => (WIRED, true),
        // They change only the draft, and `ReviewNote` comes after them. The pages show that Graffito
        // is locked.
        NbkAction::WriteNote | NbkAction::AddContact(_) | NbkAction::AddAddress(_) | NbkAction::RemoveRecipient(_)
        | NbkAction::RecipientSats(..) | NbkAction::SetReaders(_) | NbkAction::NoteText(_) | NbkAction::PasswordOn(_)
        | NbkAction::NotePassword(_) | NbkAction::PasswordCost(_) | NbkAction::BringCard(_) | NbkAction::FeeSpeed(_)
        | NbkAction::FeeRate(_) | NbkAction::NotePasswordAgain(_) | NbkAction::Answer(..) | NbkAction::Faster(_) => (WIRED, false),
        NbkAction::AskForCard(_) => (NOT_YET, false),
        // They make or read the own card, sign, send, or write in the book of the notebook.
        NbkAction::OwnCard | NbkAction::SaveCardFile | NbkAction::ReviewCard | NbkAction::SetSenderProof(_)
        | NbkAction::AnswerCard(..) | NbkAction::SendStep(_) => (WIRED, true),
        // They sign what is looked at next, or count what lies on the contact cards.
        NbkAction::ReviewClose | NbkAction::MoveReceived | NbkAction::ReceivedSats => (WIRED, true),
        // They open a note, or write in the book of the notebook.
        NbkAction::OpenWithPassword(..) | NbkAction::MarkVerified(..) | NbkAction::MarkFrom(..) | NbkAction::Unmark(_) => (WIRED, true),
        // Its page says that Graffito is locked.
        NbkAction::OpenNote(_) | NbkAction::AboutSender(..) | NbkAction::LookAtSenderCard(_) | NbkAction::PickSender(..) => (WIRED, false),
        // They open a page, which shows that Graffito is locked, or change what was typed or the contacts.
        NbkAction::RecordCard(..) | NbkAction::CardName(_) | NbkAction::CardSettings | NbkAction::Contacts
        | NbkAction::AddContactCard(_) | NbkAction::CardText(_) | NbkAction::CardFile
        | NbkAction::ContactName(_) | NbkAction::AddCard(..) | NbkAction::OpenContact(_)
        | NbkAction::SaveContactName(_) | NbkAction::RemoveContact(_) | NbkAction::CompareWords(_)
        | NbkAction::WordsSaid(..) | NbkAction::AnswerContact(..) | NbkAction::WriteTo(_) => (WIRED, false),
        // They choose where the bitcoin would go, and `ReviewClose` comes after them. The bitcoin of all
        // is what the list says too.
        NbkAction::CloseNotebook | NbkAction::CloseToNotebook(_) | NbkAction::CloseToAddress(_) | NbkAction::AllBitcoin => (WIRED, false),
    }
}

/// Without the flag nothing would come of a prompt, so none asks. With it, those that are wired in
/// ask as decided, and the others still do nothing.
#[test]
fn each_action_of_the_new_notebooks_has_a_decision_about_the_key() {
    for on_here in [false, true] {
        let mut app = App::locked(on(funded(), Route::NbkList));
        app.st.keys.nbk = super::nbk::Notebooks::new(on_here);
        app.st.view.nbk_list.offered = true;
        app.effects();
        assert!(needs_seed(&NotebooksAction::OpenNotebook(0).into(), &app.st), "a wallet that is locked");
        for a in super::nbk_contract_tests::every_action() {
            let (answers, asks) = decided(&a);
            let answers = answers && on_here;
            assert_eq!(needs_seed(&a.clone().into(), &app.st), answers && asks, "{a:?}");
            if !answers {
                let before = app.st.view.clone();
                app.tap(a.clone());
                assert!(app.asked() == 0 && app.st.view == before, "{a:?} does something: decide about the key");
            }
        }
    }
}

/// The cloud backup's two answers that will save the key ask for it, from their own
/// dialog and only if a backup can be written; the ones that remove a copy, look or
/// close do not.
#[test]
fn only_the_cloud_backup_answers_that_save_the_key_ask_for_it() {
    use graffito_platform::keychain::{BackupEntryState as Entry, CloudAvailability as Availability, CloudBackupKind};
    const TPUB: &str = "tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX";
    type Dialog = fn(&mut UiView);
    let none: Dialog = |_| {};
    let ask: Dialog = |u| u.show_cloud_backup_ask = true;
    let replace: Dialog = |u| u.show_replace_cloud_backup = true;
    let back_up = || UiAction::AnswerCloudBackupAsk(CloudBackupAskAnswer::BackUp);
    let backup = FakeBackup::install(CloudBackupKind::BlockStore);
    for availability in
        [Availability::Available, Availability::NoScreenLock, Availability::NotReady, Availability::NoPlayServices, Availability::Unknown]
    {
        backup.set(stamp(availability, Entry::None));
        let can = availability == Availability::Available;
        for (a, dialog, asks) in [
            (back_up(), ask, can),
            (back_up(), replace, false),
            (back_up(), none, false),
            (UiAction::ConfirmReplaceCloudBackup, replace, can),
            (UiAction::ConfirmReplaceCloudBackup, ask, false),
            (UiAction::ConfirmReplaceCloudBackup, none, false),
            // On gives a copy away; off only removes one.
            (UiAction::SetIcloudBackup(true), none, can),
            (UiAction::SetIcloudBackup(false), none, false),
            (UiAction::AnswerCloudBackupAsk(CloudBackupAskAnswer::NoThanks), ask, false),
            (UiAction::AnswerCloudBackupAsk(CloudBackupAskAnswer::Dismissed), ask, false),
            (UiAction::RemoveOtherCloudBackup, none, false),
            (UiAction::ConfirmRemoveOtherCloudBackup, none, false),
            (UiAction::KeepCloudBackupOff, none, false),
            (UiAction::CancelCloudBackupQuestion, replace, false),
            // A restored key was read before its questions: never a second prompt.
            (UiAction::ConfirmRestore("mainnet".into(), "0".into()), none, false),
            (UiAction::CancelRestore, none, false),
        ] {
            let case = format!("{a:?} {availability:?}");
            let route = if dialog as usize == ask as usize { Route::Notebooks } else { Route::Settings };
            let mut app = App::locked(on(funded(), route));
            app.st.owe_backup_ask_for_test(ABANDON);
            dialog(&mut app.st.view.ui);
            app.effects();
            app.tap(a.clone());
            assert_eq!((app.asked(), app.st.keys.pending_unlock.is_some()), (asks as usize, asks), "{case}");
            if asks {
                app.answer(key(ABANDON));
                assert!(app.st.has_material() && app.st.keys.pending_unlock.is_none(), "{case}");
            }
            assert_eq!(app.asked(), asks as usize, "{case}: once");

            let mut st = on(funded(), Route::Settings);
            st.activate(TPUB, false).unwrap();
            dialog(&mut st.view.ui);
            assert!(!needs_seed(&a.clone().into(), &st), "{case}: watch-only");
            st.forget_wallet();
            dialog(&mut st.view.ui);
            assert!(!needs_seed(&a.clone().into(), &st), "{case}: no wallet");
        }
    }
    assert!(!needs_seed(&UiAction::RefreshCloudBackup.into(), &on(funded(), Route::Settings)));
    // Without Google's backup the switch asks both ways, as it always did.
    for kind in [CloudBackupKind::IcloudKeychain, CloudBackupKind::None] {
        backup.at().kind = kind;
        for to in [true, false] {
            assert!(needs_seed(&UiAction::SetIcloudBackup(to).into(), &on(funded(), Route::Settings)), "{kind:?} {to}");
        }
    }
}

/// A tap that waits for the key on a cloud backup dialog goes with the dialog,
/// also when it is open again before the answer. While it stays open the answer
/// counts. What closes one is not the point here: the test takes the flag down.
#[test]
fn a_tap_waiting_on_a_cloud_backup_dialog_is_dropped_when_it_closes() {
    type Dialog = (Modal, Route, fn(&mut UiView, bool), Action);
    let dialogs: [Dialog; 3] = [
        (
            Modal::AskGoogleBackup,
            Route::Notebooks,
            |u, open| u.show_cloud_backup_ask = open,
            UiAction::AnswerCloudBackupAsk(CloudBackupAskAnswer::BackUp).into(),
        ),
        (
            Modal::ReplaceGoogleBackup,
            Route::Settings,
            |u, open| u.show_replace_cloud_backup = open,
            UiAction::ConfirmReplaceCloudBackup.into(),
        ),
        // Its own answers need no key; any other waiting tap goes too.
        (
            Modal::RemoveOtherGoogleBackup,
            Route::Settings,
            |u, open| u.show_remove_other_cloud_backup = open,
            SettingsAction::OpenAccountPicker.into(),
        ),
    ];
    use graffito_platform::keychain::{BackupEntryState, CloudAvailability, CloudBackupKind};
    let backup = FakeBackup::install(CloudBackupKind::BlockStore);
    backup.set(stamp(CloudAvailability::Available, BackupEntryState::None));
    for (modal, screen, show, tap) in dialogs {
        for closes in [true, false] {
            let mut app = App::locked(on(funded(), screen));
            app.st.owe_backup_ask_for_test(ABANDON);
            show(&mut app.st.view.ui, true);
            assert_eq!(super::unlock::dialogs(&app.st.view), vec![modal]);
            app.tap(tap.clone());
            assert_eq!((app.asked(), app.status()), (1, copy::UNLOCK_WAITING), "{modal:?}");
            if closes {
                show(&mut app.st.view.ui, false);
                app.effects();
                assert_eq!(app.status(), copy::UNLOCK_CANCELLED, "{modal:?}");
                show(&mut app.st.view.ui, true);
            }
            app.answer(key(ABANDON));
            assert_eq!(app.st.has_material(), !closes, "{modal:?}: closes={closes}");
        }
    }
}

/// System back over a cloud backup dialog is that dialog's No. It stays on the
/// screen and asks for no key.
#[test]
fn back_over_a_cloud_backup_dialog_stays_on_the_screen() {
    let dialogs: [(Route, fn(&mut UiView)); 3] = [
        (Route::Notebooks, |u| u.show_cloud_backup_ask = true),
        (Route::Settings, |u| u.show_replace_cloud_backup = true),
        (Route::Settings, |u| u.show_remove_other_cloud_backup = true),
    ];
    for (i, (screen, open)) in dialogs.into_iter().enumerate() {
        let mut app = App::locked(on(funded(), screen));
        open(&mut app.st.view.ui);
        assert!(app.st.nav_back(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}), "{i}: not handled");
        app.effects();
        assert_eq!((app.st.view.ui.screen, app.asked()), (screen, 0), "{i}");
    }
}

/// Speed up asks only for a transaction signed by several notebooks.
#[test]
fn speed_up_asks_only_for_other_notebooks_keys() {
    for (indexes, want) in [(vec![0, 1], 1), (vec![], 0)] {
        let mut app = App::locked(speed_up(indexes, "2"));
        app.tap(ModalsAction::ActBumpConfirm);
        assert_eq!(app.asked(), want);
    }
}

/// A tap its handler refuses before it reads the seed does not ask first.
#[test]
fn a_tap_that_is_refused_anyway_asks_nothing() {
    fn with(mut st: State, f: fn(&mut State)) -> State {
        f(&mut st);
        st
    }
    fn no_node(st: &mut State) {
        st.node_urls.clear();
        assert!(st.base_url().is_none());
    }
    let send = || Action::from(SweepAction::SweepSend);
    let pick = || Action::from(AccountPickerAction::PickAccount(0));
    let combine = || Action::from(CoinsAction::SpendingConsolidateOpen);
    let bump = || Action::from(ModalsAction::ActBumpConfirm);
    let cases: Vec<(&str, State, Action)> = vec![
        ("sweep, bad address", with(sweep("sweep"), |s| s.view.ui.sweep_dest = "nope".into()), send()),
        ("sweep, no rate", with(sweep("sweep"), |s| s.view.sweep.sweep_rate_text = "0".into()), send()),
        ("sweep, fees not here", with(sweep("sweep"), |s| s.view.sweep.sweep_tier = 1), send()),
        ("sweep, no node", with(sweep("sweep"), no_node), send()),
        ("combine wallet, busy", with(combine_wallet(), |s| s.wallet_tx_busy = true), pick()),
        ("combine wallet, fees not here", with(combine_wallet(), |s| s.fees = None), pick()),
        ("combine spending, fees not here", with(combine_spending(), |s| s.fees = None), combine()),
        ("combine spending, no node", with(combine_spending(), no_node), combine()),
        ("speed up, not a number", speed_up(vec![0, 1], "x"), bump()),
        ("speed up, below the minimum", speed_up(vec![0, 1], "1.5"), bump()),
        ("speed up, no node", with(speed_up(vec![0, 1], "2"), no_node), bump()),
        ("speed up, mixed", with(speed_up(vec![0, 1], "2"), |s| s.store.as_mut().unwrap().txs[0].mixed_inputs = true), bump()),
        ("speed up, another one runs", with(speed_up(vec![0, 1], "2"), |s| s.act_pending_ref = Some("x".into())), bump()),
        ("retry, this account only", activity(vec![0, 0]), retry()),
        ("retry, by notebook", with(activity(vec![0, 1]), |s| s.store.as_mut().unwrap().txs[0].input_indexes = vec![0, 1]), retry()),
        ("retry, busy", with(activity(vec![0, 1]), |s| s.wallet_tx_busy = true), retry()),
        ("retry, nothing to fetch it from", with(activity(vec![0, 1]), |s| {
            s.store.as_mut().unwrap().txs[0].raw_hex = None;
            no_node(s);
        }), retry()),
    ];
    for (what, st, tap) in cases {
        let mut app = App::locked(st);
        app.st.poster = Poster::with_epoch(Arc::new(|| {}), 0x5EED);
        app.tap(tap);
        assert_eq!(app.asked(), 0, "{what}");
        assert_ne!(app.status(), copy::UNLOCK_NEEDED, "{what}: got as far as the seed");
    }
}

/// A write of the key that fails between the question and the answer: the seed
/// is used, but it does not count as one that can be read back.
#[test]
fn a_failed_store_during_the_prompt_is_remembered() {
    let mut app = App::locked(on(funded(), Route::Notebooks));
    app.tap(NotebooksAction::OpenNotebook(0));
    FAIL_NEXT_SEED_STORE.with(|f| f.set(true));
    app.st.store_seed(ABANDON).unwrap_err();
    app.answer(key(ABANDON));
    assert_eq!(app.st.view.ui.screen, Route::Home);
    assert_eq!(app.st.keys.material.origin(), Some(SeedOrigin::SessionOnly));
}

/// The key list of an open reveal comes from that reveal, not from the cell.
#[test]
fn an_open_reveal_needs_no_second_unlock() {
    let mut app = App::locked(on(funded(), Route::Settings));
    app.st.apply_reveal_private(key(ABANDON));
    app.tap(PrivateKeysAction::PrivateSelect("wif".into()));
    app.tap(PrivateKeysAction::PrivatePickNotebook(1));
    let want = app_core::keyexport::export_formats(ABANDON, Network::Regtest, 0, 1).unwrap().leaf_wif.unwrap();
    assert_eq!(app.st.view.private_keys.reveal_private_value.as_str(), want.as_str());
    assert_eq!(app.asked(), 0);
}

// ---- the saved quantum key on a private note to myself ----

fn kp(seed: u8) -> MlKemKeypair {
    MlKemKeypair::from_seed(MlKemAlg::MlKem768, &[seed; 64])
}

pub(super) fn armor(seed: u8) -> Answer {
    Ok(Some(app_core::pqkeys::export_private_armor(&kp(seed)).to_string().into()))
}

/// A fresh launch on Home. The key store holds `item`; `prompts` is whether
/// reading it can ask the user something (Apple) or not (Android).
pub(super) fn launched(prompts: bool, item: Answer) -> App {
    let mut st = on(funded(), Route::Home);
    with_fees(&mut st);
    let app = App::locked(st);
    SCRIPTED_QUANTUM.with(|s| *s.borrow_mut() = Some(ScriptedQuantum { prompts, asked: Vec::new(), item, reads: 0, store_err: None, removed: 0, keeps: false }));
    app
}

/// The questions to the key store so far: whether each one reads the key.
pub(super) fn asks() -> Vec<bool> {
    SCRIPTED_QUANTUM.with(|s| s.borrow().as_ref().unwrap().asked.iter().map(|(_, loads)| *loads).collect())
}

pub(super) fn reads() -> usize {
    SCRIPTED_QUANTUM.with(|s| s.borrow().as_ref().unwrap().reads)
}

fn removed() -> usize {
    SCRIPTED_QUANTUM.with(|s| s.borrow().as_ref().unwrap().removed)
}

/// The key store holds `item` from here on; the next store fails with `store_err`.
fn holds(item: Answer, store_err: Option<&str>) {
    SCRIPTED_QUANTUM.with(|s| {
        let mut s = s.borrow_mut();
        let q = s.as_mut().unwrap();
        (q.item, q.store_err) = (item, store_err.map(String::from));
    });
}

pub(super) fn lost() -> Answer {
    Err(keychain::KEY_LOST.to_string())
}

impl App {
    pub(super) fn open_note_to_self(&mut self) {
        self.tap(ContactsAction::PickContact("self".into()));
        assert_eq!(self.st.view.ui.screen, Route::Compose, "{}", self.status());
        self.st.view.compose.compose_text = "hello".into();
        self.tap(UiAction::ComposeChanged);
        self.st.refresh_compose_from("edit");
    }

    /// The key store answers question `n` (from 0).
    pub(super) fn quantum(&mut self, n: usize, r: QuantumAnswer) {
        let seq = SCRIPTED_QUANTUM.with(|s| s.borrow().as_ref().unwrap().asked[n].0);
        self.st.finish_quantum_key(seq, r);
        self.effects();
    }

    /// Sign, and answer the read it starts, if it starts one.
    pub(super) fn sign(&mut self, r: Answer) {
        let before = asks().len();
        self.tap(ComposeAction::ComposeSend);
        if asks().len() > before {
            assert_eq!((asks()[before..].to_vec(), self.status()), (vec![true], copy::QUANTUM_KEY_READING));
            self.tap(ComposeAction::ComposeSend); // a second tap is ignored
            self.quantum(before, QuantumAnswer::Read(r));
        }
        assert_eq!(self.asked(), 0, "the seed is not needed");
    }

    /// The note on Review, recorded as Broadcast does: the quantum key it opens
    /// with, or `None` for a note without the layer.
    pub(super) fn sealed_to(&self) -> Option<u8> {
        assert!(reviews(&self.st, "compose"), "{}", self.status());
        let Some(PendingPayload::Compose { composed, .. }) = self.st.pending_broadcast.as_ref().map(|p| &p.payload) else {
            panic!("a composed note")
        };
        if composed.pq_flags & app_core::notes_core::envelope::FLAG_MLKEM == 0 {
            assert_eq!(composed.pq_flags, 0);
            return None;
        }
        let id = self.st.ident.as_ref().unwrap().full().unwrap().clone_fields();
        let mut store = self.st.store.clone().unwrap();
        app_core::compose::record_composed_note(&mut store, "hello", true, None, 1, composed);
        let open = |seed| store.unlock_note_view(&composed.note_id, &id, Some(&kp(seed).secret()), None);
        let opened: Vec<u8> = [7, 8].into_iter().filter(|s| open(*s).is_ok_and(|t| t == "hello")).collect();
        assert_eq!(opened.len(), 1, "opens with one key and not with the other");
        Some(opened[0])
    }

    fn card(&self) -> &str {
        &self.st.view.compose.pill_quantum
    }
}

/// A fresh launch, a note to myself, Sign: sealed to the saved key although
/// no screen that reads it was opened. Where reading it can prompt, it is only
/// read at Sign, and Review has the cost with the layer.
#[test]
fn a_saved_quantum_key_is_used_without_opening_its_panel() {
    for prompts in [false, true] {
        let mut app = launched(prompts, armor(7));
        app.open_note_to_self();
        assert_eq!(asks(), [!prompts], "asked once: read, or only looked for");
        assert_eq!(app.card(), copy::QUANTUM_KEY_CHECKING);
        let plain = app.st.view.ui.change_amount.clone();
        app.quantum(0, if prompts { QuantumAnswer::Present(Ok(true)) } else { QuantumAnswer::Read(armor(7)) });
        assert_eq!((app.card(), app.st.view.compose.pq_mlkem_enabled), ("Quantum protection on", true));
        assert_eq!(app.st.view.ui.change_amount == plain, prompts, "the cost has the layer once the key is read");
        app.sign(armor(7));
        assert_eq!(app.sealed_to(), Some(7));
        assert_ne!(app.st.view.ui.change_amount, plain);
        assert_eq!((asks().len(), reads()), (1 + usize::from(prompts), 0), "read once, never on the caller's thread");
    }
}

/// Sign while the first read is still running waits for that one.
#[test]
fn a_sign_during_the_read_waits_for_it() {
    let mut app = launched(false, armor(7));
    app.open_note_to_self();
    app.tap(ComposeAction::ComposeSend);
    app.tap(ComposeAction::CardRow("quantum".into())); // the panel does not read it a second time
    app.tap(ComposeAction::SheetDone);
    assert_eq!((asks(), reads(), app.st.view.ui.screen), (vec![true], 0, Route::Compose));
    app.quantum(0, QuantumAnswer::Read(armor(7)));
    assert_eq!((app.sealed_to(), asks().len(), reads()), (Some(7), 1, 0));

    // An answer about presence that comes after Sign asked for the key itself.
    let mut app = launched(true, armor(7));
    app.open_note_to_self();
    app.tap(ComposeAction::ComposeSend);
    app.quantum(0, QuantumAnswer::Present(Ok(false)));
    assert!(!reviews(&app.st, "compose"));
    app.quantum(1, QuantumAnswer::Read(armor(7)));
    assert_eq!(app.sealed_to(), Some(7));
}

/// A key that cannot be read, or an answer that says nothing: never signed as
/// if there were none. Nothing found where nothing was seen: signed as before.
#[test]
fn an_unreadable_quantum_key_refuses_and_a_failed_probe_is_not_no_key() {
    let bad = [Err("busy".to_string()), Err("cancelled".to_string()), Ok(Some("not a key".to_string().into()))];
    for prompts in [false, true] {
        for seen in [Ok(true), Err("no answer".to_string())] {
            for r in bad.iter().cloned() {
                let mut app = launched(prompts, r.clone());
                app.open_note_to_self();
                app.quantum(0, if prompts { QuantumAnswer::Present(seen.clone()) } else { QuantumAnswer::Read(r.clone()) });
                app.sign(r);
                assert_eq!((app.status(), app.st.view.ui.screen), (copy::QUANTUM_KEY_UNREAD, Route::Compose));
                assert_eq!(asks().len(), 2);
                app.sign(armor(7)); // it can be tried again
                assert_eq!(app.sealed_to(), Some(7));
            }
        }
    }
    // The probe failed and there is no key after all.
    let mut app = launched(true, Ok(None));
    app.open_note_to_self();
    app.quantum(0, QuantumAnswer::Present(Err("no answer".into())));
    assert_eq!(app.card(), copy::QUANTUM_KEY_UNREAD_CARD);
    app.sign(Ok(None));
    assert_eq!((app.sealed_to(), app.card()), (None, "No quantum key"));
    // It was there and is gone: said once, before a note goes without it.
    let mut app = launched(true, Ok(None));
    app.open_note_to_self();
    app.quantum(0, QuantumAnswer::Present(Ok(true)));
    app.sign(Ok(None));
    assert_eq!((app.status(), app.card()), (copy::QUANTUM_KEY_GONE, copy::QUANTUM_KEY_UNREAD_CARD));
    // The status goes; the explanation still says what the next Sign does.
    assert_eq!((app.state(), app.st.view.compose.pq_mlkem_caption.as_str()), (QuantumKeyState::Unread, copy::QUANTUM_KEY_GONE));
    app.sign(Ok(None)); // a new answer
    assert_eq!((app.sealed_to(), app.card()), (None, "No quantum key"));
}

/// Compose's line about the refused Sign is about that draft: it stays with it
/// and is not shown on the next one, which is refused once itself before it
/// goes without the key.
#[test]
fn a_new_draft_does_not_say_that_nothing_was_signed() {
    let caption = |app: &App| app.st.view.compose.pq_mlkem_caption.clone();
    let mut app = launched(true, Ok(None));
    app.open_note_to_self();
    app.quantum(0, QuantumAnswer::Present(Ok(true)));
    for _ in 0..2 {
        app.sign(Ok(None));
        assert_eq!((app.status(), caption(&app).as_str()), (copy::QUANTUM_KEY_GONE, copy::QUANTUM_KEY_GONE));
        app.tap(ComposeAction::ComposeResetOverrides); // the same draft
        app.tap(ComposeAction::ComposeEditDefaults);
        app.tap(UiAction::NavBack);
        assert_eq!((app.st.view.ui.screen, caption(&app).as_str()), (Route::Compose, copy::QUANTUM_KEY_GONE));
        app.tap(UiAction::NavBack);
        app.open_note_to_self();
        assert_eq!(caption(&app), copy::QUANTUM_KEY_UNREAD_RETRY);
    }
    app.sign(Ok(None));
    app.sign(Ok(None));
    assert_eq!(app.sealed_to(), None);
}

/// Seen, then not found by the panel or by Quantum keys: that is no answer to
/// Sign, which still refuses once.
#[test]
fn a_key_that_was_seen_is_not_forgotten_by_opening_the_panel() {
    for screen in [false, true] {
        let mut app = launched(true, Ok(None));
        app.open_note_to_self();
        app.quantum(0, QuantumAnswer::Present(Ok(true)));
        if screen {
            app.tap(SettingsAction::OpenPqKeys);
            assert_eq!(app.st.view.quantum_keys.pq_import_error, copy::QUANTUM_KEY_UNREAD_REPLACE);
            app.open_note_to_self();
        } else {
            app.tap(ComposeAction::CardRow("quantum".into()));
            app.tap(ComposeAction::PqPanelToggled(true));
            app.tap(ComposeAction::SheetDone);
        }
        assert!(reads() > 0);
        assert_eq!((app.st.keys.pq_look.saved, app.card()), (PqSaved::Unknown, copy::QUANTUM_KEY_UNREAD_CARD), "screen={screen}");
        app.sign(Ok(None));
        assert_eq!((app.status(), app.st.view.ui.screen), (copy::QUANTUM_KEY_GONE, Route::Compose), "screen={screen}");
    }
}

/// A failed store: the store may hold either key, so the one in memory does not
/// count. Sign seals to what is saved, or refuses.
#[test]
fn after_a_failed_store_sign_uses_what_is_saved() {
    let import = |app: &mut App| {
        app.st.view.quantum_keys.pq_import_text = armor(8).unwrap().unwrap().as_str().into();
        app.tap(QuantumKeysAction::PqImportSubmit);
    };
    let generate = |app: &mut App| app.tap(QuantumKeysAction::PqGenerate);
    // Only the exact refusal of a locked phone says so.
    let longer = format!("{} :: x", keychain::KEY_LOCKED);
    let failures = [
        ("disk full", copy::QUANTUM_KEY_NOT_SAVED),
        (longer.as_str(), copy::QUANTUM_KEY_NOT_SAVED),
        (keychain::KEY_LOCKED, copy::QUANTUM_KEY_NOT_SAVED_LOCKED),
    ];
    let ways = [("import", &import as &dyn Fn(&mut App)), ("generate", &generate)];
    for ((what, make), (store_err, says)) in ways.into_iter().flat_map(|w| failures.map(|f| (w, f))) {
        let what = format!("{what}: {store_err}");
        for (now, sealed) in [(armor(7), Some(7)), (armor(8), Some(8)), (Err("busy".into()), None), (Ok(None), None)] {
            let mut app = launched(true, armor(7));
            app.tap(SettingsAction::OpenPqKeys);
            assert!(!app.st.view.ui.pq_import_fp.is_empty());
            let wallet = |app: &App| (app.st.has_material(), app.st.ident.as_ref().map(|i| i.address.to_string()));
            let before = wallet(&app);
            make(&mut app);
            assert!(app.st.view.ui.pq_show_replace_confirm, "{what}");
            holds(now.clone(), Some(store_err));
            app.tap(UiAction::PqReplaceConfirm);
            assert_eq!(app.st.view.quantum_keys.pq_import_error, says, "{what}");
            assert_eq!(wallet(&app), before, "{what}");
            assert!(app.st.keys.pq_imported.is_none() && app.st.view.ui.pq_import_fp.is_empty(), "{what}");
            // A second try may replace a key: asked again.
            make(&mut app);
            assert!(app.st.view.ui.pq_show_replace_confirm, "{what}");
            app.tap(ModalsAction::PqReplaceCancel);
            app.open_note_to_self();
            let refusal = if now == Ok(None) { copy::QUANTUM_KEY_GONE } else { copy::QUANTUM_KEY_UNREAD };
            app.sign(now);
            match sealed {
                Some(_) => assert_eq!(app.sealed_to(), sealed, "{what}"),
                None => assert_eq!((app.status(), app.st.view.ui.screen), (refusal, Route::Compose), "{what}"),
            }
        }
    }
}

/// What Import, Paste and From file say when they fail: a sentence of ours. The
/// parser's and the system's own words are not shown.
#[test]
fn a_failed_quantum_import_says_so_in_our_words() {
    let mut app = launched(true, Ok(None));
    let host = std::sync::Arc::new(crate::TestHost::new());
    app.st.host = host.clone();
    app.tap(SettingsAction::OpenPqKeys);
    app.tap(QuantumKeysAction::PqImportPaste);
    assert_eq!(app.st.view.quantum_keys.pq_import_error, copy::QUANTUM_KEY_CLIPBOARD_EMPTY);
    host.fail_next_pick("EACCES (Permission denied)");
    app.tap(QuantumKeysAction::PqImportFile);
    assert_eq!(app.st.view.quantum_keys.pq_import_error, copy::QUANTUM_KEY_FILE_UNREADABLE);

    // No key at all, a key cut short, one that is not base64, an unknown level.
    let key = armor(8).unwrap().unwrap();
    let (head, body) = key.trim().split_once('\n').unwrap();
    let footer = body.lines().last().unwrap();
    let unknown_level = format!("{head}\n{}\n{footer}", "/".repeat(88));
    for text in ["hello", head, &format!("{head}\n!!!!\n{footer}"), &unknown_level] {
        app.st.view.quantum_keys.pq_import_text = text.into();
        app.tap(QuantumKeysAction::PqImportSubmit);
        assert_eq!(app.st.view.quantum_keys.pq_import_error, copy::QUANTUM_KEY_NOT_A_KEY, "{text}");
        assert!(app.st.keys.pq_imported.is_none());
    }
    // A key of another kind keeps the line that says what is wrong with it.
    let level = app_core::passphrase::MlKemLevel::MlKem768;
    let (kp, _) = app_core::pqkeys::generate_native_private(level, b"").unwrap();
    app.st.view.quantum_keys.pq_import_text = app_core::pqkeys::export_public_armor(&kp).as_str().into();
    app.tap(QuantumKeysAction::PqImportSubmit);
    assert!(app.st.view.quantum_keys.pq_import_error.starts_with("public key only"));
}

/// Every explanation of a key that this note will use, or may, says what losing
/// it means and that a backup helps.
#[test]
fn a_note_that_uses_the_quantum_key_says_what_losing_it_means() {
    for text in [copy::QUANTUM_KEY_READY, copy::QUANTUM_KEY_SAVED, copy::QUANTUM_KEY_CHECKING_ON, copy::QUANTUM_KEY_UNREAD_RETRY] {
        assert!(text.ends_with("If you lose your quantum key and its backup, you can't read this note, even with your recovery phrase or wallet key."), "{text}");
    }
    assert!(copy::QUANTUM_KEY_CHECKING_ON.starts_with(copy::QUANTUM_KEY_CHECKING));
}

/// The saved key could not be read when Quantum keys opened: it says so, and
/// neither Generate nor Import takes its place without asking.
#[test]
fn an_unread_key_is_not_replaced_without_asking() {
    for item in [Err("read blob: permission denied".to_string()), lost()] {
        let mut app = launched(true, item.clone());
        app.tap(SettingsAction::OpenPqKeys);
        assert!(!app.st.view.quantum_keys.pq_import_error.is_empty());
        app.tap(QuantumKeysAction::PqGenerate);
        assert!(app.st.view.ui.pq_show_replace_confirm && app.st.keys.pq_imported.is_none());
        app.tap(ModalsAction::PqReplaceCancel);
        app.st.view.quantum_keys.pq_import_text = armor(8).unwrap().unwrap().as_str().into();
        app.tap(QuantumKeysAction::PqImportSubmit);
        assert!(app.st.view.ui.pq_show_replace_confirm && app.st.keys.pq_imported.is_none());
        app.tap(UiAction::PqReplaceConfirm);
        assert!(app.st.keys.pq_imported.is_some());
    }
    let mut app = launched(true, Ok(None));
    app.tap(SettingsAction::OpenPqKeys);
    assert_eq!(app.st.view.quantum_keys.pq_import_error, "");
    app.tap(QuantumKeysAction::PqGenerate);
    assert!(app.st.keys.pq_imported.is_some(), "nothing to replace");
}

/// "Off" chosen under "Edit defaults" while the key is not read: the switch, the
/// card and Sign all say off. And on again, on the same way.
#[test]
fn off_in_the_defaults_is_off_for_sign() {
    let defaults = |app: &mut App, to: &str| {
        app.tap(ComposeAction::ComposeEditDefaults);
        assert_eq!(app.st.view.ui.screen, Route::Settings);
        app.tap(SettingsAction::SetComposeDefaultPqMlkem(to.into()));
        app.tap(UiAction::NavBack);
        assert_eq!(app.st.view.ui.screen, Route::Compose);
    };
    for r in [Ok(true), Err("no answer".to_string())] {
        let mut app = launched(true, armor(7));
        app.open_note_to_self();
        app.quantum(0, QuantumAnswer::Present(r.clone()));
        assert!(app.st.view.compose.pq_mlkem_enabled);
        defaults(&mut app, "off");
        assert_eq!((app.st.view.compose.pq_mlkem_enabled, app.card()), (false, "Quantum off"));
        app.sign(armor(7));
        assert_eq!((app.sealed_to(), asks().len(), reads()), (None, 1, 0));

        let mut app = launched(true, armor(7));
        app.open_note_to_self();
        app.quantum(0, QuantumAnswer::Present(r));
        defaults(&mut app, "off");
        defaults(&mut app, "on");
        app.sign(armor(7));
        assert_eq!(app.sealed_to(), Some(7));
    }
}

/// A key that can never be opened again: its own line, never a note without the
/// layer, never removed by itself; the layer can be turned off, and the key
/// removed, although it is not in memory.
#[test]
fn a_lost_quantum_key_says_so_and_can_be_removed() {
    for prompts in [false, true] {
        let mut app = launched(prompts, lost());
        app.open_note_to_self();
        app.quantum(0, if prompts { QuantumAnswer::Present(Ok(true)) } else { QuantumAnswer::Read(lost()) });
        for _ in 0..3 {
            app.sign(lost());
            assert_eq!((app.status(), app.st.view.ui.screen), (copy::QUANTUM_KEY_LOST, Route::Compose));
        }
        let c = &app.st.view.compose;
        assert_eq!((c.pill_quantum.as_str(), c.pq_mlkem_caption.as_str()), (copy::QUANTUM_KEY_LOST_CARD, copy::QUANTUM_KEY_LOST));
        assert!(c.pq_mlkem_available, "it can be turned off");
        assert_eq!(removed(), 0);
        app.tap(ComposeAction::PqMlkemToggled(false));
        app.sign(lost());
        assert_eq!(app.sealed_to(), None);

        let mut app = launched(prompts, lost());
        app.tap(SettingsAction::OpenPqKeys);
        assert_eq!(app.st.view.ui.pq_import_fp, copy::QUANTUM_KEY_LOST_CARD, "the front ends show Remove");
        assert_eq!(app.st.view.quantum_keys.pq_import_error, copy::QUANTUM_KEY_LOST_REMOVE);
        app.tap(QuantumKeysAction::PqImportedCopyPublic);
        assert_eq!(removed(), 0);
        app.tap(QuantumKeysAction::PqImportRemove);
        assert_eq!((removed(), app.st.view.ui.pq_import_fp.as_str()), (1, ""));
        app.open_note_to_self();
        app.quantum(0, if prompts { QuantumAnswer::Present(Ok(false)) } else { QuantumAnswer::Read(Ok(None)) });
        app.sign(Ok(None));
        assert_eq!(app.sealed_to(), None);
    }
    // The front end that calls the Sign handler itself.
    let mut app = launched(true, lost());
    app.st.pick_contact_core("self");
    app.st.view.compose.compose_text = "hello".into();
    app.st.on_compose_send();
    assert_eq!((app.status(), app.st.view.ui.screen), (copy::QUANTUM_KEY_LOST, Route::Compose));
}

/// A front end without the driver, which calls the handlers itself: the same
/// question when Compose opens, once, and the card shows it.
#[test]
fn a_front_end_without_the_driver_asks_when_compose_opens() {
    for prompts in [false, true] {
        let mut app = launched(prompts, armor(7));
        app.st.look_for_quantum_key_after_tap();
        assert_eq!(asks().len(), 0, "not on Home");
        app.st.pick_contact_core("self");
        app.st.view.compose.compose_text = "hello".into();
        app.st.look_for_quantum_key_after_tap();
        app.st.look_for_quantum_key_after_tap();
        assert_eq!((asks(), app.card()), (vec![!prompts], copy::QUANTUM_KEY_CHECKING));
        app.st.on_compose_send(); // before the answer
        assert_eq!((app.sealed_to(), reads()), (Some(7), 1));
        app.quantum(0, if prompts { QuantumAnswer::Present(Ok(false)) } else { QuantumAnswer::Read(armor(8)) });
        assert_eq!(app.st.keys.pq_look.saved, PqSaved::Yes, "a late answer does not undo the read");
    }
}

/// No key saved: one question when the note is opened, none for typing, for
/// Sign or for the next note, and none at all before a note is opened.
#[test]
fn without_a_quantum_key_nothing_changes() {
    for prompts in [false, true] {
        let mut app = launched(prompts, Ok(None));
        app.st.refresh_compose(); // what boot, timers and scans do
        app.tap(UiAction::ApplyPending);
        app.tap(UiAction::OpenActivity);
        assert_eq!((asks().len(), reads()), (0, 0), "nothing asked before Compose");
        app.open_note_to_self();
        app.quantum(0, if prompts { QuantumAnswer::Present(Ok(false)) } else { QuantumAnswer::Read(Ok(None)) });
        assert_eq!((app.card(), app.st.view.compose.pq_mlkem_available), ("No quantum key", false));
        for _ in 0..5 {
            app.tap(UiAction::ComposeChanged);
            app.st.refresh_compose_from("edit");
        }
        app.sign(Ok(None));
        assert_eq!((app.sealed_to(), asks().len(), reads()), (None, 1, 0));
        app.st.pending_broadcast = None;
        app.open_note_to_self();
        assert_eq!(asks().len(), 1);
    }
}

/// Switched off, public, to somebody else: no question, no layer. Switched
/// back on or back to private: asked then.
#[test]
fn an_opt_out_and_other_notes_never_ask() {
    let mut app = launched(true, armor(7));
    app.st.compose_defaults.pq_mlkem_off = true;
    app.open_note_to_self();
    app.sign(armor(7));
    assert_eq!((app.sealed_to(), asks().len(), reads()), (None, 0, 0));

    let mut app = launched(true, armor(7));
    app.open_note_to_self();
    app.quantum(0, QuantumAnswer::Present(Ok(true)));
    app.st.view.compose.pq_mlkem_enabled = false; // the front end moved it
    app.tap(ComposeAction::PqMlkemToggled(false));
    assert_eq!(app.card(), "Quantum off");
    app.sign(armor(7));
    assert_eq!((app.sealed_to(), asks().len(), reads()), (None, 1, 0));

    let mut app = launched(false, armor(7));
    app.st.compose_defaults.visibility_private = false;
    app.open_note_to_self();
    app.tap(ComposeAction::ComposeSend);
    assert!(reviews(&app.st, "compose"), "{}", app.status());
    assert_eq!(asks().len(), 0, "a public note");
    app.tap(UiAction::ConfirmCancel);
    app.tap(ComposeAction::SetComposeVisibility(true));
    assert_eq!(asks(), [true], "private now");

    let mut app = launched(false, armor(7));
    let to = app.st.ident.as_ref().unwrap().address.clone();
    app.tap(ContactsAction::PickContact(to));
    app.st.view.compose.compose_text = "hello".into();
    app.tap(ComposeAction::ComposeSend);
    assert_eq!((asks().len(), reads()), (0, 0), "a note to an address");
}

/// Paid by an external wallet, which cannot carry the layer: Sign first has a
/// worker look whether there is a key, never reads it, and refuses if there is
/// one or it cannot tell. Without a key it builds the note.
#[test]
fn a_note_paid_outside_waits_for_the_quantum_key_too() {
    use super::pay_sources_tests::{found, use_wallet, TPUB};
    for (there, says) in [
        (Err("busy".to_string()), copy::QUANTUM_KEY_UNREAD),
        (Ok(true), copy::LAYERS_NEED_NOTEBOOK),
        (Ok(false), ""),
    ] {
        let mut app = launched(false, armor(7));
        app.open_note_to_self();
        app.quantum(0, QuantumAnswer::Read(Err("busy".into()))); // not known yet
        let fw = FundingWallet::create(TPUB, "", app.st.network).unwrap();
        let id = fw.id.clone();
        app.st.funding_wallets.push(fw);
        app.st.view.ui.screen = Route::PayFrom;
        use_wallet(&mut app.st, &id, found(&[(1, 50_000)]));
        app.st.view.ui.screen = Route::Compose;
        let asked = asks().len();
        app.tap(ComposeAction::FundBuild);
        assert_eq!((asks()[asked..].to_vec(), app.status()), (vec![false], copy::QUANTUM_KEY_READING));
        app.quantum(asked, QuantumAnswer::Present(there));
        assert_eq!((app.st.built_psbt.is_none(), app.status()), (!says.is_empty(), says));
        assert_eq!((reads(), app.asked()), (0, 0), "never read, and no seed");
        assert!(app.st.keys.pq_imported.is_none());
        // Known to be saved: refused at once, without another read.
        if says == copy::LAYERS_NEED_NOTEBOOK {
            app.tap(ComposeAction::FundBuild);
            assert_eq!((asks().len(), app.status()), (asked + 1, says));
        }
    }
}

/// The key is removed or replaced while a note is being written: what was
/// asked before does not count, and Sign uses what is saved now.
#[test]
fn a_quantum_key_changed_during_the_draft_is_the_one_that_counts() {
    // Removed while the read runs; its late answer brings nothing back.
    let mut app = launched(false, armor(7));
    app.open_note_to_self();
    app.tap(ComposeAction::ComposeSend);
    app.st.on_pq_import_remove();
    assert!(app.st.keys.pending_unlock.is_none(), "the tap does not wait for ever");
    app.quantum(0, QuantumAnswer::Read(armor(7)));
    assert!(app.st.keys.pq_imported.is_none());
    app.sign(Ok(None)); // asks again: the removal may have failed
    assert_eq!((app.sealed_to(), asks().len()), (None, 2));

    // Another key saved while the old one is being read.
    let mut app = launched(false, armor(7));
    app.open_note_to_self();
    app.st.keys.pq_imported = Some(kp(8)); // what an import does once it is stored
    app.st.quantum_key_changed(PqSaved::Yes);
    app.quantum(0, QuantumAnswer::Read(armor(7)));
    app.sign(armor(7));
    assert_eq!((app.sealed_to(), asks().len()), (Some(8), 1));

    // In memory once, then not: read again.
    app.tap(UiAction::ConfirmCancel);
    app.st.keys.pq_imported = None;
    app.sign(armor(8));
    assert_eq!(app.sealed_to(), Some(8));
}

/// The answer for a wallet that was reset, or for another notebook, is dropped.
#[test]
fn a_late_quantum_key_is_dropped() {
    for reset in [true, false] {
        let mut app = launched(false, armor(7));
        app.open_note_to_self();
        app.tap(ComposeAction::ComposeSend);
        if reset {
            app.st.forget_wallet();
            assert_eq!(app.st.keys.pq_look.saved, PqSaved::NotAsked);
        }
        app.st.activate(OTHER, false).unwrap();
        app.quantum(0, QuantumAnswer::Read(armor(7)));
        assert!(app.st.keys.pq_imported.is_none() && app.st.keys.pending_unlock.is_none(), "reset={reset}");
        assert_eq!(app.st.keys.pq_look.saved, PqSaved::NotAsked);
        assert!(app.st.pending_broadcast.is_none());
    }
    // A note in the other notebook does not wait for that answer: it asks itself.
    let mut app = launched(false, armor(7));
    app.open_note_to_self();
    app.st.activate(OTHER, false).unwrap();
    app.st.store.as_mut().unwrap().utxos = funded().store.unwrap().utxos;
    app.open_note_to_self();
    app.quantum(0, QuantumAnswer::Read(armor(8)));
    app.quantum(1, QuantumAnswer::Read(armor(7)));
    app.sign(armor(7));
    assert_eq!((app.sealed_to(), asks().len()), (Some(7), 2));
}

/// A front end that calls the Sign handler itself, past the driver's step.
#[test]
fn the_sign_handler_alone_never_drops_the_layer() {
    for (item, sealed) in [(armor(7), Some(7)), (Ok(None), None)] {
        let mut app = launched(true, item);
        app.st.pick_contact_core("self");
        app.st.view.compose.compose_text = "hello".into();
        app.st.on_compose_send();
        assert_eq!((app.sealed_to(), reads(), asks().len()), (sealed, 1, 0));
    }
    let mut app = launched(true, Err("busy".into()));
    app.st.pick_contact_core("self");
    app.st.view.compose.compose_text = "hello".into();
    app.st.on_compose_send();
    assert_eq!((app.status(), app.st.view.ui.screen), (copy::QUANTUM_KEY_UNREAD, Route::Compose));
}

// ---- the typed state of the saved quantum key ----

impl App {
    /// The typed state, after checking that the rest of Compose agrees with it
    /// and that "none" is only said when Sign would not use a key.
    fn state(&self) -> QuantumKeyState {
        let c = &self.st.view.compose;
        assert_eq!(c.pq_mlkem_available, c.pq_key_state != QuantumKeyState::None);
        let used = self.st.wants_quantum_key() && (self.st.keys.pq_imported.is_some() || self.st.quantum_key_missing());
        assert!(!(used && c.pq_key_state == QuantumKeyState::None), "Sign would use the key");
        c.pq_key_state
    }
}

/// Every state of the key on a note to myself, reached by taps and answers. Each
/// is painted as its fixture shows it, the whole Compose view compared.
#[test]
fn compose_says_which_state_the_quantum_key_is_in() {
    let same = |app: &App, name: &str| {
        let mut f = crate::fixture(name).unwrap();
        // The fixtures leave the locktime panel, closed here, unpainted.
        f.compose.compose_locktime_height = app.st.view.compose.compose_locktime_height.clone();
        f.compose.compose_locktime_effective = app.st.view.compose.compose_locktime_effective.clone();
        assert_eq!(format!("{:#?}", app.st.view.compose), format!("{:#?}", f.compose), "{name}");
        assert_eq!(app.st.view.ui.to_label, f.ui.to_label, "{name}");
        assert_eq!(app.st.view.ui.pq_quantum_resistant, f.ui.pq_quantum_resistant, "{name}");
    };
    let open = |prompts: bool, item: Answer| {
        let mut app = launched(prompts, item);
        app.open_note_to_self();
        app.st.view.compose.compose_text = crate::fixture("compose").unwrap().compose.compose_text;
        app.tap(UiAction::ComposeChanged);
        app.st.refresh_compose_from("edit");
        assert_eq!(app.state(), QuantumKeyState::Checking);
        same(&app, "compose-self-checking");
        app
    };
    for prompts in [false, true] {
        let answer = |r: Answer, there: Result<bool, String>| if prompts { QuantumAnswer::Present(there) } else { QuantumAnswer::Read(r) };

        let mut app = open(prompts, armor(7));
        app.quantum(0, answer(armor(7), Ok(true)));
        if prompts {
            assert_eq!((app.state(), app.st.view.compose.pq_mlkem_caption.as_str()), (QuantumKeyState::Saved, copy::QUANTUM_KEY_SAVED));
            app.tap(ComposeAction::PqPanelToggled(true));
        }
        assert_eq!(app.state(), QuantumKeyState::Ready);
        same(&app, "compose-self-ready");
        app.tap(ComposeAction::PqMlkemToggled(false));
        assert_eq!(app.state(), QuantumKeyState::Ready);
        same(&app, "compose-self-off");

        let mut app = open(prompts, Err("busy".into()));
        app.quantum(0, answer(Err("busy".into()), Err("no answer".into())));
        assert_eq!(app.state(), QuantumKeyState::Unread);
        same(&app, "compose-self-unread");
        app.tap(ComposeAction::ComposeSend); // asked again
        assert_eq!((app.state(), app.status()), (QuantumKeyState::Checking, copy::QUANTUM_KEY_READING));
        app.quantum(1, QuantumAnswer::Read(Err("busy".into())));
        assert_eq!((app.state(), app.status()), (QuantumKeyState::Unread, copy::QUANTUM_KEY_UNREAD));

        let mut app = open(prompts, lost());
        app.quantum(0, answer(lost(), Err("no answer".into())));
        app.tap(ComposeAction::PqPanelToggled(true));
        assert_eq!(app.state(), QuantumKeyState::Lost);
        same(&app, "compose-self-lost");

        let mut app = open(prompts, Ok(None));
        app.quantum(0, answer(Ok(None), Ok(false)));
        assert_eq!((app.state(), app.card()), (QuantumKeyState::None, "No quantum key"));
        app.sign(Ok(None));
        assert_eq!(app.sealed_to(), None);
    }
}

/// Nothing asked and no question out, but Sign would read the key and use it:
/// the option is there. Without the driver no look follows the tap.
#[test]
fn a_key_nobody_asked_about_is_not_shown_as_none() {
    let mut app = launched(true, armor(7));
    app.st.pick_contact_core("self");
    app.st.view.compose.compose_text = "hello".into();
    app.st.refresh_compose();
    assert!(app.st.keys.pq_look.saved == PqSaved::NotAsked && asks().is_empty());
    assert_eq!((app.state(), app.card()), (QuantumKeyState::Checking, copy::QUANTUM_KEY_CHECKING));
    assert!(app.st.view.compose.pq_mlkem_available && app.st.view.compose.pq_mlkem_enabled);
    app.st.on_compose_send();
    assert_eq!((app.sealed_to(), app.state()), (Some(7), QuantumKeyState::Ready));

    // Off by default: nothing is asked, and it can still be turned on.
    let mut app = launched(true, armor(7));
    app.st.compose_defaults.pq_mlkem_off = true;
    app.open_note_to_self();
    assert_eq!((app.state(), app.card(), asks().len()), (QuantumKeyState::Checking, "Quantum off", 0));
    assert_eq!(app.st.view.compose.pq_mlkem_caption, copy::QUANTUM_KEY_CHECKED_WHEN_ON);
    app.tap(ComposeAction::PqMlkemToggled(true));
    assert_eq!((asks().len(), app.st.view.compose.pq_mlkem_caption.as_str()), (1, copy::QUANTUM_KEY_CHECKING_ON));
    app.quantum(0, QuantumAnswer::Present(Ok(true)));
    app.sign(armor(7));
    assert_eq!(app.sealed_to(), Some(7));

    // A note that cannot use the saved key says nothing about it.
    app.tap(UiAction::ConfirmCancel);
    app.tap(ComposeAction::SetComposeVisibility(false));
    assert_eq!(app.state(), QuantumKeyState::None);
}

/// Quantum keys says the same as its texts, through opening, a removal and an
/// answer that comes while it is open.
#[test]
fn quantum_keys_says_which_state_the_key_is_in() {
    let q = |app: &App| {
        let v = &app.st.view;
        (v.quantum_keys.pq_key_state, v.quantum_keys.pq_import_error.clone(), !v.quantum_keys.pq_imported_public_qr.is_empty())
    };
    let none = (QuantumKeyState::None, String::new(), false);
    let ready = (QuantumKeyState::Ready, String::new(), true);
    let unread = (QuantumKeyState::Unread, copy::QUANTUM_KEY_UNREAD_REPLACE.to_string(), false);
    for (item, want) in [(Ok(None), none.clone()), (armor(7), ready.clone()), (Err("busy".into()), unread)] {
        let mut app = launched(true, item);
        app.tap(SettingsAction::OpenPqKeys);
        assert_eq!(q(&app), want);
    }
    let mut app = launched(true, lost());
    app.tap(SettingsAction::OpenPqKeys);
    let f = crate::fixture("quantum-keys-lost").unwrap();
    assert_eq!(q(&app), (f.quantum_keys.pq_key_state, f.quantum_keys.pq_import_error.clone(), false));
    assert_eq!((app.st.view.ui.pq_import_fp.as_str(), q(&app).0), (f.ui.pq_import_fp.as_str(), QuantumKeyState::Lost));
    app.tap(QuantumKeysAction::PqImportRemove);
    assert_eq!(q(&app), none);
    app.open_note_to_self();
    assert_eq!(app.state(), QuantumKeyState::Checking, "the removal may have failed");

    // Its own read failed; the one Compose had started comes with the key.
    let mut app = launched(false, Err("busy".into()));
    app.open_note_to_self();
    app.tap(SettingsAction::OpenPqKeys);
    assert_eq!((app.st.view.ui.screen, q(&app).2), (Route::QuantumKeys, false));
    app.quantum(0, QuantumAnswer::Read(armor(7)));
    assert_eq!(q(&app), ready);
}

/// The explanation in every state of the key, with the layer on and off: what
/// it says about losing the key and about Sign is only there while it is true.
#[test]
fn the_quantum_caption_is_true_with_the_layer_on_and_off() {
    use QuantumKeyState as K;
    let none = "add a quantum key first (Settings → Quantum keys) to add this layer";
    let present = |r| (true, QuantumAnswer::Present(r));
    let cases = [
        (K::Saved, armor(7), present(Ok(true)), copy::QUANTUM_KEY_SAVED, copy::QUANTUM_KEY_NOT_USED),
        (K::Ready, armor(7), (false, QuantumAnswer::Read(armor(7))), copy::QUANTUM_KEY_READY, copy::QUANTUM_KEY_NOT_USED),
        (K::Unread, armor(7), present(Err("no answer".into())), copy::QUANTUM_KEY_UNREAD_RETRY, copy::QUANTUM_KEY_NOT_USED),
        (K::Lost, lost(), (false, QuantumAnswer::Read(lost())), copy::QUANTUM_KEY_LOST, copy::QUANTUM_KEY_LOST),
        (K::None, Ok(None), present(Ok(false)), none, none),
    ];
    for (state, item, (prompts, answer), when_on, when_off) in cases {
        let mut app = launched(prompts, item.clone());
        app.open_note_to_self();
        app.quantum(0, answer);
        for on in [true, false, true, false] {
            app.tap(ComposeAction::PqMlkemToggled(on));
            let c = &app.st.view.compose;
            assert_eq!((app.state(), c.pq_mlkem_enabled), (state, on && state != K::None));
            assert_eq!(c.pq_mlkem_caption, if on { when_on } else { when_off }, "{state:?} on={on}");
            if !on {
                assert!(!c.pq_mlkem_caption.contains("If you lose your quantum key") && !c.pq_mlkem_caption.contains("when you sign"), "{state:?}");
            }
        }
        app.sign(item);
        assert_eq!((app.sealed_to(), asks().len()), (None, 1), "{state:?}: off is signed without asking for the key");
    }

    // Nothing asked yet, then the question is out.
    let mut app = launched(true, armor(7));
    app.st.compose_defaults.pq_mlkem_off = true;
    app.open_note_to_self();
    for (on, text) in [(false, copy::QUANTUM_KEY_CHECKED_WHEN_ON), (true, copy::QUANTUM_KEY_CHECKING_ON), (false, copy::QUANTUM_KEY_CHECKING)] {
        app.tap(ComposeAction::PqMlkemToggled(on));
        assert_eq!((app.state(), app.st.view.compose.pq_mlkem_caption.as_str()), (K::Checking, text), "on={on}");
    }
}

/// A Sign that waits, for the quantum key or for the seed, is over once Quantum
/// keys is opened from Compose: its answer signs nothing and moves no screen,
/// there or back on the note. Sign works again after it.
#[test]
fn a_waiting_sign_ends_when_quantum_keys_is_opened() {
    for seed in [false, true] {
        for back_first in [false, true] {
            let what = format!("seed={seed} back_first={back_first}");
            // The spending wallet pays only for a note without the layer.
            let mut app = launched(true, if seed { Ok(None) } else { armor(7) });
            app.open_note_to_self();
            app.quantum(0, QuantumAnswer::Present(Ok(!seed)));
            if seed {
                add_spending(&mut app.st, 90_000);
            }
            let sign = || Action::from(if seed { ComposeAction::SpendingComposeSend } else { ComposeAction::ComposeSend });
            app.tap(sign());
            assert_eq!(app.status(), if seed { copy::UNLOCK_WAITING } else { copy::QUANTUM_KEY_READING }, "{what}");
            app.tap(SettingsAction::OpenPqKeys);
            if back_first {
                app.tap(UiAction::NavBack);
            }
            let here = if back_first { Route::Compose } else { Route::QuantumKeys };
            assert_eq!(app.st.view.ui.screen, here, "{what}");
            if seed {
                app.answer(key(ABANDON));
            } else {
                app.quantum(1, QuantumAnswer::Read(armor(7)));
            }
            assert_eq!(app.st.view.ui.screen, here, "{what}");
            assert!(app.st.pending_broadcast.is_none() && app.st.keys.pending_unlock.is_none(), "{what}: signed");

            if !back_first {
                app.tap(UiAction::NavBack);
            }
            app.tap(sign());
            if seed {
                app.answer(key(ABANDON));
            }
            assert!(reviews(&app.st, if seed { "compose-spending" } else { "compose" }), "{what}: {}", app.status());
        }
    }
}

/// Quantum keys opened from Compose comes back to the same note, which then
/// shows the key as it is now; opened from Settings it goes back there.
#[test]
fn back_from_quantum_keys_returns_to_where_it_was_opened() {
    let back = |app: &mut App| {
        app.tap(UiAction::NavBack);
        app.st.view.ui.screen
    };
    let mut app = launched(true, armor(7));
    app.open_note_to_self();
    app.quantum(0, QuantumAnswer::Present(Ok(true)));
    app.tap(ComposeAction::SetComposeGift("777".into()));
    app.tap(ComposeAction::PqMlkemToggled(false));
    let note = |app: &App| {
        let v = &app.st.view;
        (v.compose.compose_text.clone(), v.ui.to_label.clone(), v.compose.gift_sats.clone(), app.st.pq_mlkem_user_off, app.st.compose_overrides.clone())
    };
    let before = note(&app);
    assert_eq!((before.0.as_str(), before.2.as_str(), before.3), ("hello", "777", true));

    // The key is removed there: Compose does not go on saying "ready".
    app.tap(SettingsAction::OpenPqKeys);
    assert_eq!(app.st.view.ui.screen, Route::QuantumKeys);
    app.tap(QuantumKeysAction::PqImportRemove);
    assert_eq!((back(&mut app), app.state()), (Route::Compose, QuantumKeyState::Checking));
    assert_eq!(note(&app), before);

    // A key is made there: Compose has it.
    app.tap(SettingsAction::OpenPqKeys);
    app.tap(QuantumKeysAction::PqGenerate);
    if app.st.view.ui.pq_show_replace_confirm {
        app.tap(UiAction::PqReplaceConfirm);
    }
    assert_eq!((back(&mut app), app.state()), (Route::Compose, QuantumKeyState::Ready));
    assert_eq!(note(&app), before);

    // The key is replaced there, with protection on, and its export is left
    // open: the note is sealed to the new key and nothing secret stays behind.
    let mut app = launched(true, armor(7));
    app.open_note_to_self();
    app.quantum(0, QuantumAnswer::Present(Ok(true)));
    let before = note(&app);
    app.tap(SettingsAction::OpenPqKeys);
    app.st.view.quantum_keys.pq_import_text = armor(8).unwrap().unwrap().as_str().into();
    app.tap(QuantumKeysAction::PqImportSubmit);
    assert!(app.st.view.ui.pq_show_replace_confirm);
    app.tap(UiAction::PqReplaceConfirm);
    app.st.view.quantum_keys.pq_import_text = "pasted".into(); // typed again, not used
    app.st.view.quantum_keys.pq_gen_extra = "dice".into();
    app.tap(UiAction::OpenPqExportPrivateConfirm);
    app.tap(ModalsAction::PqImportedRevealPrivate);
    let export = |app: &App| {
        let m = &app.st.view.modals;
        (!m.pq_imported_private_value.is_empty(), m.pq_imported_private_qr != Default::default())
    };
    assert_eq!(export(&app), (true, true));
    assert_eq!((back(&mut app), export(&app)), (Route::QuantumKeys, (false, false)), "back closes the export first");
    assert!(!app.st.view.ui.pq_show_export_private_confirm);
    assert_eq!((back(&mut app), app.state()), (Route::Compose, QuantumKeyState::Ready));
    let q = &app.st.view.quantum_keys;
    assert!(export(&app) == (false, false) && q.pq_import_text.is_empty() && q.pq_gen_extra.is_empty());
    assert_eq!((note(&app), app.st.view.compose.pq_mlkem_enabled), (before, true));
    app.sign(armor(8));
    assert_eq!(app.sealed_to(), Some(8));
    app.tap(UiAction::ConfirmCancel);

    // A stale origin: left by the tab, then opened from Settings.
    app.tap(SettingsAction::OpenPqKeys);
    app.tap(UiAction::SelectTab(ShellTab::Settings));
    app.tap(SettingsAction::OpenPqKeys);
    assert_eq!(back(&mut app), Route::Settings);

    // Settings opened from Compose keeps its own way back.
    app.open_note_to_self();
    app.tap(ComposeAction::ComposeEditDefaults);
    app.tap(SettingsAction::OpenPqKeys);
    assert_eq!((back(&mut app), back(&mut app)), (Route::Settings, Route::Compose));
}

/// Export hangs on the public QR, and it is the key's only backup: the largest
/// key still fits, imported or generated.
#[test]
fn the_largest_quantum_key_keeps_its_export() {
    let kp = MlKemKeypair::from_seed(MlKemAlg::MlKem1024, &[7; 64]);
    let public = app_core::notes_core::pq::export_public(kp.alg(), kp.ek());
    assert!(public.len() <= 2331, "{} bytes in a version 40 QR", public.len());
    let mut app = launched(true, Ok(Some(app_core::pqkeys::export_private_armor(&kp).to_string().into())));
    app.tap(SettingsAction::OpenPqKeys);
    let q = &app.st.view.quantum_keys;
    assert_eq!((q.pq_key_state, &q.pq_imported_public_qr), (QuantumKeyState::Ready, &crate::qr::qr_matrix(&public)));
    assert!(!q.pq_imported_public_qr.is_empty());

    let mut app = launched(true, Ok(None));
    app.tap(SettingsAction::OpenPqKeys);
    app.tap(QuantumKeysAction::PqSetLevel("1024".into()));
    app.tap(QuantumKeysAction::PqGenerate);
    let q = &app.st.view.quantum_keys;
    assert!(q.pq_key_state == QuantumKeyState::Ready && !q.pq_imported_public_qr.is_empty());
}
