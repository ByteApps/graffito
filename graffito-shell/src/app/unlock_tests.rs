//! Unlock, then continue, through the driver's own dispatch: every tap that
//! needs the missing seed asks once and then finishes; anything else that can
//! happen meanwhile leaves the wallet, the screen and the key store alone.

use super::money_text_tests::{add_spending, open_sweep, wallet};
use super::review_plaintext_tests::{fill_draft, funded, funded_with_spending};
use super::unlock::needs_seed;
use super::*;
use crate::app::boot_keys::SCRIPTED_UNLOCKS;
use crate::driver::Ctx;
use crate::*;
use app_core::notes_core::pq::{MlKemAlg, MlKemKeypair};

const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
const OTHER: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";

type Answer = Result<Option<Zeroizing<String>>, String>;

fn key(text: &str) -> Answer {
    Ok(Some(text.to_string().into()))
}

/// An app whose key store answers when the test says so.
struct App {
    st: State,
    ctx: Ctx,
}

impl App {
    /// `st` with its seed gone from memory.
    fn locked(st: State) -> App {
        let ctx = Ctx::stub(true, st.poster.clone());
        SCRIPTED_UNLOCKS.with(|s| *s.borrow_mut() = Some(Vec::new()));
        let mut app = App { st, ctx };
        app.st.settle_screens();
        app.st.keys.material.clear();
        app
    }

    /// The driver's step: the handler, its effects, the settling before a publish.
    fn effects(&mut self) {
        self.st.settle_screens();
        while !self.st.effects.is_empty() {
            for Effect::Invoke(a) in std::mem::take(&mut self.st.effects) {
                self.st.dispatch_action(a, &self.ctx);
            }
            self.st.settle_screens();
        }
    }

    fn tap(&mut self, a: impl Into<Action>) {
        self.st.dispatch_action(a.into(), &self.ctx);
        self.effects();
    }

    /// The wallet generation of each question since [`App::locked`].
    fn questions(&self) -> Vec<u64> {
        SCRIPTED_UNLOCKS.with(|s| s.borrow().clone().unwrap())
    }

    fn asked(&self) -> usize {
        self.questions().len()
    }

    /// The key store answers its last question.
    fn answer(&mut self, r: Answer) {
        let gen = *self.questions().last().expect("a question");
        self.st.finish_unlock(gen, r);
        self.effects();
    }

    fn status(&self) -> &str {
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
    add_spending(&mut st, 90_000);
    with_fees(&mut st);
    let mut second = st.spending_coins[0].clone();
    second.vout = 1;
    st.spending_coins.push(second);
    st
}

fn accounts(mode: &str) -> State {
    let mut st = on(funded(), Route::Settings);
    st.on_open_account_picker();
    if mode == "notebook" {
        st.on_create_notebook();
    }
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
];

#[test]
fn every_tap_that_needs_the_seed_asks_once_and_finishes() {
    for (what, start, tap, done) in NEEDING {
        let mut app = App::locked(start());
        app.tap(tap());
        assert_eq!((app.asked(), app.status()), (1, copy::UNLOCK_WAITING), "{what}");
        assert!(!done(&app.st), "{what}: ran before the answer");
        app.answer(key(ABANDON));
        assert!(done(&app.st), "{what}: {}", app.status());
        assert_eq!(app.asked(), 1, "{what}: one prompt");
        assert_eq!(app.st.keys.material.origin(), Some(SeedOrigin::KeyStore), "{what}");
        assert!(app.st.keys.pending_unlock.is_none() && !app.st.keys.unlock_replays, "{what}");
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
    let answers: [(Answer, &str); 5] = [
        (Err("cancelled".into()), copy::UNLOCK_CANCELLED),
        (Ok(None), copy::UNLOCK_NO_KEY),
        (Err("busy".into()), "keychain: busy"),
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

/// Text that is not the open wallet's own key never fills the cell: another
/// phrase, the notebook's single key, the account's private and public key.
#[test]
fn only_the_open_wallets_own_key_is_accepted() {
    let f = app_core::keyexport::export_formats(ABANDON, Network::Regtest, 0, 0).unwrap();
    let texts = [OTHER, "not a key", &**f.leaf_wif.as_ref().unwrap(), &**f.account_xprv.as_ref().unwrap(), f.account_xpub.as_ref().unwrap()];
    for text in texts {
        let mut app = App::locked(on(funded(), Route::Notebooks));
        app.tap(NotebooksAction::OpenNotebook(0));
        app.answer(key(text));
        assert_eq!((app.status(), app.st.view.ui.screen), (copy::UNLOCK_OTHER_WALLET, Route::Notebooks));
        assert!(!app.st.has_material());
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
    app.st.finish_unlock(app.st.wallet_gen, key(ABANDON));
    assert_eq!(app.st.effects.len(), 1, "run once");
    app.effects();
    assert_eq!((app.st.network, app.st.view.ui.screen), (Network::Signet, Route::Settings));
    app.answer(key(OTHER)); // an answer nobody waits for
    assert!(app.st.keys.material.holds(ABANDON));

    // The seed goes again before the tap runs: it says so, and asks nothing.
    let mut app = App::locked(on(funded(), Route::Notebooks));
    app.tap(NotebooksAction::OpenNotebook(0));
    app.st.finish_unlock(app.st.wallet_gen, key(ABANDON));
    app.st.keys.material.clear();
    app.effects();
    assert_eq!((app.asked(), app.status()), (1, copy::UNLOCK_NEEDED));
}

/// A send from notebook coins alone, and what runs on its own or only shows
/// public data, asks nothing.
#[test]
fn notebook_sends_scans_and_public_screens_ask_nothing() {
    let mut st = funded();
    fill_draft(&mut st, "hello", true, None);
    st.payfrom_active_source = "notebook".into();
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
    let body = boot_keys.split("fn unlock_for_tap").nth(1).unwrap().split("\nimpl Ctx").next().unwrap();
    assert!(body.contains("keychain::load_secret_gated(KEYCHAIN_ACCOUNT, crate::copy::UNLOCK_REASON)"));
    assert_eq!(body.matches("keychain::").count(), 1);
    assert_eq!(include_str!("unlock.rs").matches("unlock_for_tap(").count(), 1);
}

/// Speed up asks only for a transaction signed by several notebooks.
#[test]
fn speed_up_asks_only_for_other_notebooks_keys() {
    for (indexes, want) in [(vec![0, 1], true), (vec![], false)] {
        let mut st = funded();
        st.store.as_mut().unwrap().txs.push(app_core::store::TxRecord {
            kind: "sweep".into(),
            txids: vec!["ef".repeat(32)],
            status: app_core::store::NoteStatus::Pending,
            value: 1,
            fee: 1,
            vsize: 1,
            created_at: None,
            raw_hex: None,
            dest: String::new(),
            inputs: Vec::new(),
            dest_spk_hex: String::new(),
            input_accounts: Vec::new(),
            input_indexes: indexes,
            dropped: false,
            mixed_inputs: false,
        });
        st.view.ui.bump_ref = "ef".repeat(32);
        let mut app = App::locked(st);
        app.tap(ModalsAction::ActBumpConfirm);
        assert_eq!(app.asked(), usize::from(want));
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

/// Sign of a note to myself after the imported quantum key left memory: it is
/// read again, or the note is not signed. Never signed without the layer.
#[test]
fn sign_reads_the_quantum_key_again_or_does_not_sign() {
    let kp = || MlKemKeypair::from_seed(MlKemAlg::MlKem768, &[7; 64]);
    for saved in [true, false] {
        let mut st = funded();
        fill_draft(&mut st, "hello", true, None);
        st.payfrom_active_source = "notebook".into();
        st.keys.pq_imported = Some(kp());
        st.keys.pq_imported_used = true;
        st.refresh_compose();
        assert!(st.view.compose.pq_mlkem_enabled, "the layer is on");
        let mut app = App::locked(st);
        app.st.keys.pq_imported = None;
        app.st.refresh_compose(); // typing meanwhile turns the switch off
        // No other unit test uses this item of the shared test keychain.
        match saved {
            true => keychain::store_secret_protected(PQ_IMPORTED_ACCOUNT, &app_core::pqkeys::export_private_armor(&kp()), false).unwrap(),
            false => keychain::delete_secret(PQ_IMPORTED_ACCOUNT).unwrap(),
        }
        app.tap(ComposeAction::ComposeSend);
        assert_eq!(app.asked(), 0, "the seed is not needed");
        assert_eq!(reviews(&app.st, "compose"), saved, "{}", app.status());
        assert_eq!(app.st.view.compose.pq_mlkem_enabled, saved);
        assert_eq!(app.status() == copy::QUANTUM_KEY_UNREAD, !saved);
        keychain::delete_secret(PQ_IMPORTED_ACCOUNT).unwrap();
    }
}
