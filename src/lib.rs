//! M6 shell: onboarding (import / create+quiz), home + notes, compose
//! with live cost, contacts picker, settings. Every callback emits a
//! `cb:` log-contract line (grep targets for the M7 UI e2e).
//!
//! Env overrides for tests: APP_DATA_DIR, APP_KEY (bypasses keychain),
//! APP_NETWORK, CN_PREVIEW (design-fixture boot). The ones that touch
//! secrets or bypass normal boot (APP_KEY, GRAFFITO_KEYCHAIN_MEMORY,
//! APP_TEST_SHOW_WORDS, CN_PREVIEW) work only when
//! [`test_hooks_enabled`]; a shipped release build ignores them.


mod camera;
mod editops;
mod effects;
mod icloud;
#[cfg(all(target_os = "macos", debug_assertions))]
mod inject;
mod nav_back;
mod pending;
mod platform;
mod preview;
mod qr;
mod shell_sync;
mod state_sync;
mod util;

// The state machine lives in `graffito-shell`; this crate is the Slint
// adapter (window sync, effects, timers, `run()`), the per-OS `platform`
// shims and the tests.
#[allow(unused_imports)]
pub(crate) use graffito_shell::app::*;
pub(crate) use graffito_platform::keychain;
#[allow(unused_imports)]
pub(crate) use pending::*;
#[allow(unused_imports)]
pub(crate) use util::*;
pub(crate) use state_sync::StateSync;
#[cfg(test)]
pub(crate) use state_sync::StateTestExt;

#[allow(unused_imports)]
use graffito_shell::{UiAction, ModalsAction, TermsAction, SettingsAction, BackupWordsAction, ImportKeyAction, QuizAction, HomeAction, NoteAction, ComposeAction, ChangeAction, PayFromAction, SweepAction, FundingWalletScreenAction, ExportPsbtAction, ConfirmAction, CoinsAction, AccountPickerAction, PrivateKeysAction, QuantumKeysAction, ActivityAction, OnboardingAction, DiceAction, EntropySourceAction, ContactsAction, FundingWalletsAction, ImportSignedPsbtAction, NotebooksAction, Route, Secret};
#[allow(unused_imports)]
use std::cell::RefCell;
#[allow(unused_imports)]
use std::collections::HashMap;
#[allow(unused_imports)]
use std::path::PathBuf;
#[allow(unused_imports)]
use std::rc::Rc;

#[allow(unused_imports)]
use app_core::bitcoin;
#[allow(unused_imports)]
use app_core::chain::{
    explorer_presets, explorer_tx_url, node_backend_label, node_presets,
    scan_change_chain, scan_change_chain_watch, AddrStats, AnyTransport, ChainClient, ChangeCoin,
    NodeStatus, Transport, TxLookupStatus,
};
#[allow(unused_imports)]
use app_core::compose::ComposeRequest;
#[allow(unused_imports)]
use app_core::funding::{FundingSource, FundingUtxo, FundingWallet};
#[allow(unused_imports)]
use app_core::identity::{
    active_notebook_spks, generate_mnemonic, generate_mnemonic_with_salt, index_fp8,
    parse_key_material, realize, realize_change, AppIdentity,
};
#[allow(unused_imports)]
use app_core::notebooks::{NotebookIndex, SpendingAddr};
#[allow(unused_imports)]
use app_core::psbt_build::{
    build_funded_sweep_psbt, build_funding_psbt, build_watch_bump_psbt, build_watch_note_psbt_multi,
    build_watch_spend_psbt, predict_keyspend_vsize, sign_own_taproot_inputs, BuiltPsbt,
    FundingPlan, NoteParams, WatchCoin,
};
#[allow(unused_imports)]
use app_core::psbt_finalize::{
    finalize_extract, parse_psbt, summarize, validate_signed, OutputRole, SummaryContext,
};
#[allow(unused_imports)]
use app_core::notes_core::address::{p2tr_script_pubkey, Recipient};
#[allow(unused_imports)]
use app_core::notes_core::bundle::{estimate_note_cost, FeeRates};
#[allow(unused_imports)]
use app_core::notes_core::Network;
#[allow(unused_imports)]
use app_core::store::{NoteStatus, Store, DEFAULT_CHUNK};
#[allow(unused_imports)]
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
#[allow(unused_imports)]
use std::sync::Arc;

#[allow(unused_imports)]
use slint::{ComponentHandle, SharedString};
// Model trait methods (`row_count`, `row_data`) used through `crate::*` by the tests.
#[cfg(test)]
#[allow(unused_imports)]
#[allow(unused_imports)]
use slint::Model;
#[allow(unused_imports)]
use zeroize::{Zeroize, Zeroizing};

slint::include_modules!();

/// The `Screen` enum's kebab-case names — the ONE table (U2,
/// plans/PLAN-graffito-app-arch.md) driving `--render`'s CLI parser, its PNG
/// file names, and the `cb: sys-back` log line. Order matches the enum's
/// declaration (types.slint), which is the app's historical screen-number
/// order.
const SCREENS: &[(Screen, &str)] = &[
    (Screen::Onboarding, "onboarding"),
    (Screen::ImportKey, "import-key"),
    (Screen::BackupWords, "backup-words"),
    (Screen::Quiz, "quiz"),
    (Screen::Home, "home"),
    (Screen::Note, "note"),
    (Screen::Compose, "compose"),
    (Screen::Contacts, "contacts"),
    (Screen::Settings, "settings"),
    (Screen::AccountPicker, "account-picker"),
    (Screen::Coins, "coins"),
    (Screen::Activity, "activity"),
    (Screen::FundingWallet, "funding-wallet"),
    (Screen::ExportPsbt, "export-psbt"),
    (Screen::ImportSignedPsbt, "import-signed-psbt"),
    (Screen::FundingWallets, "funding-wallets"),
    (Screen::Sweep, "sweep"),
    (Screen::Notebooks, "notebooks"),
    (Screen::PublicKeys, "public-keys"),
    (Screen::PrivateKeys, "private-keys"),
    (Screen::PayFrom, "pay-from"),
    (Screen::Change, "change"),
    (Screen::Terms, "terms"),
    (Screen::Info, "info"),
    (Screen::Confirm, "confirm"),
    (Screen::EntropySource, "entropy-source"),
    (Screen::Dice, "dice"),
    (Screen::QuantumKeys, "quantum-keys"),
];

fn screen_name(screen: Screen) -> &'static str {
    SCREENS.iter().find(|(s, _)| *s == screen).map(|(_, n)| *n).unwrap_or("?")
}

/// Shared entry point. The desktop/iOS bin calls this from `fn main`;
/// the Android cdylib calls it from `android_main` after Slint's
/// android backend is initialized.
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--spike") {
        let result = match args.get(2).map(String::as_str) {
            Some("keychain") => keychain::spike(),
            Some("keychain-auth") => keychain::spike_auth(),
            // Crash-safe two-phase write (H1). The plain one is
            // automation-safe; `-auth` prompts and is human-run.
            #[cfg(target_vendor = "apple")]
            Some("keychain-atomic") => keychain::spike_atomic(),
            #[cfg(target_vendor = "apple")]
            Some("keychain-atomic-auth") => keychain::spike_atomic_auth(),
            #[cfg(target_vendor = "apple")]
            Some("file-protection") => platform::spike_file_protection(),
            #[cfg(target_os = "macos")]
            Some("clipboard") => platform::spike_clipboard(),
            Some("camera") => {
                camera::spike(args.get(3).and_then(|s| s.parse().ok()).unwrap_or(15))
            }
            other => Err(format!("unknown spike {other:?}")),
        };
        if let Err(e) = result {
            eprintln!("cb: spike err={e}");
            std::process::exit(1);
        }
        return;
    }
    // Headless design preview: `--render <out-dir> <screen>[,<screen>...]`
    // renders each screen to a PNG via the software renderer (no window).
    // macOS-only dev tool (the software renderer isn't in the mobile builds).
    // Screen names are the kebab-case `SCREENS` table entries.
    #[cfg(target_os = "macos")]
    {
        if args.get(1).map(String::as_str) == Some("--render") {
            let out_dir = args.get(2).cloned().unwrap_or_else(|| ".".into());
            // Any `graffito_shell::fixture_names()` entry: screens render to
            // `screen-<name>.png`, modals to `modal-<name>.png`.
            let screens: Vec<String> = args
                .get(3)
                .map(|s| s.split(',').map(|n| n.trim().to_string()).filter(|n| graffito_shell::fixture(n).is_some()).collect())
                .unwrap_or_else(|| ["compose", "funding-wallet", "export-psbt", "confirm"].map(String::from).to_vec());
            render_previews(480, 900, &screens, &out_dir);
            return;
        }
    }

    let st = boot::boot(Arc::new(platform::SlintHost));
    // Debug-only, macOS-only UI injection channel (src/inject.rs): install
    // a non-activating winit backend BEFORE the window exists, only when
    // GRAFFITO_INJECT_PORT is set — every other launch is untouched.
    #[cfg(all(target_os = "macos", debug_assertions))]
    inject::maybe_install_platform();
    let window = AppWindow::new().expect("window");
    // Workers wake the UI thread through this handle; `State` is built with a
    // detached one because it exists before the window does.
    st.borrow_mut().poster = pending::slint_poster(window.as_weak());
    // `view`/`pushed` start equal to the live Slint state.
    st.borrow_mut().resync_from_window(&window);
    // Start the injection listener now that there is a window to drive.
    #[cfg(all(target_os = "macos", debug_assertions))]
    inject::maybe_start_server(&window);
    // iCloud UI is Apple-only; Android's keystore is device-bound.
    {
        let mut s = st.borrow_mut();
        s.view.ui.apple_platform = cfg!(target_vendor = "apple");
        s.view.ui.desktop_platform = cfg!(target_os = "macos");
        s.view.ui.biometric_name = if cfg!(target_os = "ios") {
            "Face ID"
        } else if cfg!(target_os = "android") {
            "biometrics"
        } else {
            "Touch ID"
        }
        .into();
    }
    // Back-chevron optical nudge: Roboto's line box differs from the Apple
    // system font's, so Android gets its own calibrated value (see the
    // Metrics global in app.slint; Apple platforms keep the -1.25px default).
    #[cfg(target_os = "android")]
    window.global::<Metrics>().set_back_dy(1.5);
    // Type scale: 1.0 on desktop, base × OS font scale on phones
    // (`platform::type_scale`; every font-size in the UI multiplies by it).
    apply_type_scale(&window);

    // Quantum keys (screen 29) level-picker captions — pinned copy from
    // `passphrase::MlKemLevel::describe()`, set once (never changes at
    // runtime, so no need to re-derive it on every screen open).
    // Each card's caption = the pinned security description + what the level
    // COSTS on-chain (Sal, 2026-09-05): the ML-KEM ciphertext rides in every
    // note sealed to the key, so the level is a fee choice as much as a
    // security one. Relative to 768 so it reads at any fee rate; the compose
    // preview shows the exact sats once the layer is on.
    {
        use app_core::notes_core::pq::MlKemAlg;
        use app_core::passphrase::MlKemLevel;
        let base = MlKemAlg::MlKem768.ct_len() + 1;
        let card = |level: MlKemLevel, alg: MlKemAlg| -> String {
            let bytes = alg.ct_len() + 1;
            let ratio = bytes as f64 / base as f64;
            let rel = if (ratio - 1.0).abs() < 0.01 { "the baseline".to_string() } else { format!("{ratio:.2}× the 768 size") };
            format!("{} On-chain: +{bytes} bytes in every note sealed to this key ({rel}).", level.describe())
        };
        st.borrow_mut().view.quantum_keys.pq_desc_512 = card(MlKemLevel::MlKem512, MlKemAlg::MlKem512);
        st.borrow_mut().view.quantum_keys.pq_desc_768 = card(MlKemLevel::MlKem768, MlKemAlg::MlKem768);
        st.borrow_mut().view.quantum_keys.pq_desc_1024 = card(MlKemLevel::MlKem1024, MlKemAlg::MlKem1024);
    }

    // EditOps global wiring — src/editops.rs (U4, plans/PLAN-graffito-app-arch.md).
    editops::wire(&window);
    // Capture-proof window while a secret is on screen (app.slint decides
    // which screens; this just applies it to the platform window).
    {
        let w = window.as_weak();
        window.global::<Ui>().on_secure_screen_changed(move |on| {
            if let Some(win) = w.upgrade() {
                platform::set_secure_screen(win.window(), on);
            }
        });
    }

    // Boot identity: APP_KEY env (dev/tests) or the keychain.
    //
    // **THE LAUNCH PATH NEVER UNLOCKS THE KEYCHAIN.** `load_secret_protected`
    // on a UserPresence item makes the OS put up Face ID and BLOCKS this
    // thread until the user answers — on the launch path that is a hung
    // launch, and iOS kills the app (black screen → `0x8badf00d`). It is the
    // same rule the post-first-frame network sync below already follows, and
    // it is invisible under Xcode/devicectl because those relax the watchdog:
    // only a home-screen tap shows it. Reported from TestFlight on build 42
    // ("something is blocking a smooth launch, then it asked for Face ID"),
    // though the call has been on this path since 2026-07-09 — it stayed
    // hidden while iCloud backup was on, since a synced item carries no ACL
    // and so never prompts.
    //
    // So boot only PROBES (attributes only, no prompt). What happens next:
    //   - no saved key            → onboarding, exactly as before
    //   - saved key, auto_unlock  → unlock AFTER the first frame (deferred)
    //   - saved key, not opted in → onboarding shows the "Restore saved key"
    //                               door; Face ID fires on that TAP, which is
    //                               user-initiated and can't trip a watchdog
    {
        let mut s = st.borrow_mut();
        let material = match app_key_env() {
            Some(k) => Some(k),
            None => {
                // NOT EVEN A PROBE ON THIS THREAD. `identity_exists` looked
                // safe — attributes only, never kSecReturnData — and was not:
                // SecItemCopyMatching evaluates an item's access control to
                // decide whether it MATCHES, so a UserPresence item drags in
                // LAContext and blocks on XPC. That killed build 44 at launch,
                // in the very code added to stop build 42 doing the same
                // thing. `item_exists` now forbids the auth UI so it answers
                // immediately, but the probe ALSO moved off this thread:
                // after being wrong twice about what blocks, the launch path
                // gets to make no keychain calls at all.
                println!("cb: boot auto-unlock={}", u8::from(s.auto_unlock));
                None
            }
        };
        if let Some(m) = material {
            match s.activate(&m, false) {
                Ok(()) => {
                    // APP_KEY boots (automation, dev) name their notebook via
                    // APP_ACCOUNT/APP_INDEX/config — that's an explicit
                    // choice, so it counts as deliberate notebook creation.
                    // Keychain boots never auto-create: the index is whatever
                    // onboarding and the user left behind.
                    if app_key_env().is_some() {
                        let index = s.nb_index;
                        s.ensure_notebook(index);
                    }
                    // The notebook list is the main screen; the active
                    // notebook's home is one tap in.
                    s.update_home();
                    s.update_notebook_list();
                    s.view.ui.screen = Route::Notebooks;
                    // Initial sync AFTER the first frame. Blocking the launch
                    // path on network I/O gets the app killed by the iOS
                    // launch watchdog (black screen, then 0x8badf00d) when
                    // started from the home screen — devicectl/Xcode launches
                    // relax the watchdog, which masked this. A single-shot
                    // timer lets winit attach the scene and paint first; the
                    // sync itself stays synchronous, same as a manual ↻.
                    let w = window.as_weak();
                    let st_boot = st.clone();
                    slint::Timer::single_shot(std::time::Duration::from_millis(300), move || {
                        if let Some(win) = w.upgrade() {
                            let mut s = st_boot.borrow_mut();
                            s.sync_in(&win);
                            s.refresh_async();
                            // CHANGE 5: boot is an activate()-then-refresh
                            // site too — without this, the spending cache
                            // stays empty until something else triggers a
                            // scan (Settings, or opening compose).
                            s.spending_refresh_async();
                            s.sync_out(&win);
                        }
                    });
                }
                Err(e) => s.view.ui.status = format!("stored key failed: {e}").into(),
            }
        } else if s.auto_unlock {
            // Opted in already, so don't ask again — but still AFTER the first
            // frame. "Automatic" must never mean "during launch": the Face ID
            // prompt blocks, and a user who looks away long enough would be
            // right back at the watchdog kill this whole change exists to fix.
            // OFF the main thread, and only after the first frame. Deferring
            // alone is NOT enough: the crash log for build 42 shows the
            // watchdog budget that ran out is `process-launch`, 20 s of WALL
            // CLOCK — so a main-thread Face ID prompt that the user is slow to
            // answer can still exhaust it even once the UI is up. On a worker
            // thread nothing the user does can block the main thread, so the
            // watchdog cannot fire no matter how long they take. (The system
            // presents the prompt itself; it needs nothing from us.) The
            // result comes back via `post` (U5) — the same trampoline shape
            // the async scans use.
            // Until the result arrives the saved wallet counts as present, so
            // a create in that window asks first (no extra keychain call).
            s.begin_boot_saved_key_check();
            let w = window.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(700), move || {
                let weak = w.clone();
                std::thread::spawn(move || {
                    let r = keychain::load_secret_protected(
                        KEYCHAIN_ACCOUNT,
                        "unlock your Graffito identity",
                    );
                    post_via(&weak, move |st| st.apply_unlock_result(r));
                });
            });
        } else {
            // Not opted in: we still need to know whether to offer the
            // "Restore saved key" door — but off the main thread and after the
            // first frame, same reasoning. The door just appears a moment
            // after onboarding paints. Until the probe answers, a create asks
            // first (no extra keychain call).
            s.begin_boot_saved_key_check();
            let w = window.as_weak();
            slint::Timer::single_shot(std::time::Duration::from_millis(700), move || {
                let weak = w.clone();
                std::thread::spawn(move || {
                    let found = keychain::identity_exists(KEYCHAIN_ACCOUNT);
                    println!("cb: probe saved-key={}", u8::from(found));
                    // Window-only: no State borrow crosses the thread.
                    post_via(&weak, move |s| s.apply_saved_key_probe(found));
                });
            });
        }
    }

    // iCloud state: (a) whether iCloud is available at all (gates the "Back up
    // to iCloud" affordance + its default-on), (b) whether a synced backup
    // already exists (offers a restore door in onboarding). For an EXISTING
    // stored key the toggle reflects that key's real sync state; for a fresh
    // install it defaults ON when iCloud is available.
    {
        let mut s = st.borrow_mut();
        let synced = keychain::is_synced(KEYCHAIN_ACCOUNT);
        let icloud_avail = keychain::icloud_available();
        let has_key = s.has_material();
        s.icloud_backup = if has_key { synced } else { icloud_avail };
        s.view.ui.icloud_backup = s.icloud_backup;
        s.view.ui.icloud_enabled = icloud_avail; // iCloud usable for new backups
    }

    // First-run disclaimer gate: before anything else, a fresh install (or an
    // upgrade that predates the gate) must accept the terms. The key/notebook
    // state was already loaded above, so accepting just reveals the screen the
    // boot would otherwise have shown (list if a key exists, else onboarding).
    st.borrow_mut().view.terms.disclaimer_body = DISCLAIMER.into();
    // The first-run gate: the same call as the native driver's `startup`.
    st.borrow_mut().enter_first_run_terms();

    // System back (Android): the ui-side nav-back() already navigated; this
    // just emits the log-contract line (screen = where back landed us). No
    // state borrow — nav-back may have gone through a state-borrowing
    // callback (go-home etc.) synchronously before this fires.
    window.global::<Ui>().on_back_logged(|handled, screen| {
        println!("cb: sys-back handled={handled} screen={}", screen_name(screen));
    });

    macro_rules! cb {
        ($global:ident, $name:ident, |$w:ident, $s:ident $(, $arg:ident : $ty:ty)*| $body:block) => {{
            let st = st.clone();
            let weak = window.as_weak();
            window.global::<$global>().$name(move |$($arg : $ty),*| {
                let $w = weak.unwrap();
                let mut $s = st.borrow_mut();
                $s.sync_in(&$w);
                $body
                // The native driver's step after every tap.
                $s.look_for_quantum_key_after_tap();
                $s.sync_out(&$w);
            });
        }};
    }

    // Onboarding's "Restore saved key" door. This is the ONLY place a user
    // meets the Face ID prompt for the stored key on a cold start, and it is
    // reached by a tap — so it can block for as long as it likes.
    // Written out rather than via cb!: that macro takes a State borrow for the
    // whole body, and this body sits on a biometric prompt that can last as
    // long as the user does. The prompt waits on a WORKER thread — on Android
    // the native thread is also the input-draining thread, and blocking it
    // trips the 5 s input watchdog (2026-09-05) — and the State borrow happens
    // only in the posted continuation.
    {
        let weak = window.as_weak();
        let st = st.clone();
        window.global::<Onboarding>().on_restore_saved_key(move || {
            println!("cb: restore-saved-key");
            st.borrow_mut().note_unlock_asked();
            let weak = weak.clone();
            std::thread::spawn(move || {
                let r = keychain::load_secret_gated(KEYCHAIN_ACCOUNT, "unlock your Graffito identity");
                post_via(&weak, move |st| {
                    if st.unlock_is_late() {
                        return;
                    }
                    if let Some(m) = apply_restore_result(&mut st.view, r) {
                        st.activate_restored(m, true); // onboarding exit
                    }
                });
            });
        });
    }

    cb!(Onboarding, on_door_import, |w, s| { s.dispatch_onboarding(OnboardingAction::DoorImport) });

    // Creating a seed is now TWO steps: this door only records the length and
    // opens the entropy-source screen (27). Generating immediately would deny
    // the user the one choice they may actually care about — where the
    // randomness came from.
    cb!(Onboarding, on_door_create, |w, s, words: i32| { s.dispatch_onboarding(OnboardingAction::DoorCreate(words)) });
    cb!(Onboarding, on_key_lost_acknowledge_replace, |w, s| { s.dispatch_onboarding(OnboardingAction::KeyLostAcknowledgeReplace) });
    cb!(Onboarding, on_create_acknowledge_replace, |w, s| { s.dispatch_onboarding(OnboardingAction::CreateAcknowledgeReplace) });

    cb!(EntropySource, on_pick_entropy_source, |w, s, kind: SharedString| { s.dispatch_entropy_source(EntropySourceAction::PickEntropySource(kind.to_string())) });

    cb!(Ui, on_dice_roll, |w, s, face: i32| { s.dispatch_ui(UiAction::DiceRoll(face)) });

    cb!(Dice, on_dice_undo, |w, s| { s.dispatch_dice(DiceAction::DiceUndo) });

    cb!(Ui, on_dice_clear, |w, s| { s.dispatch_ui(UiAction::DiceClear) });

    cb!(Dice, on_dice_continue, |w, s| { s.dispatch_dice(DiceAction::DiceContinue) });

    // "New words" (↻) on the backup screen: reroll a fresh mnemonic of the same
    // length, in case the user didn't like the ones shown.
    cb!(BackupWords, on_regenerate_words, |w, s| { s.dispatch_backup_words(BackupWordsAction::RegenerateWords) });

    // iCloud backup toggle (backup screen + Settings). Sets the sync mode; if a
    // key is already stored this session, re-stores it with the new mode.
    cb!(Ui, on_set_icloud_backup, |w, s, enabled: bool| { s.dispatch_ui(UiAction::SetIcloudBackup(enabled)) });

    // Funding-unification M3: "Separate spending wallet" toggle. Persisted
    // per (identity, account) — M3.1: in the notebooks index, shared by
    // every notebook of the account — survives restarts, resets to off on
    // a fresh identity.
    cb!(Settings, on_set_spending_enabled, |w, s, on: bool| { s.dispatch_settings(SettingsAction::SetSpendingEnabled(on)) });

    cb!(Settings, on_spending_refresh, |w, s| { s.dispatch_settings(SettingsAction::SpendingRefresh) });

    // "Scan for existing funds…" manual deep scan (network-efficiency
    // follow-up): gap-20 full discovery for a seed used elsewhere with gaps
    // the shallow automatic scan wouldn't reach.
    cb!(Coins, on_spending_scan_deep, |w, s| { s.dispatch_coins(CoinsAction::SpendingScanDeep) });

    // (`on_restore_icloud` lived here until 2026-07-26. A synced key is a
    // saved key — the same `load_secret_protected` call behind the same
    // onboarding door — so the separate handler only duplicated the door and
    // left different state behind. See `activate_restored`.)

    cb!(BackupWords, on_backup_continue, |w, s| { s.dispatch_backup_words(BackupWordsAction::BackupContinue) });

    cb!(Quiz, on_quiz_submit, |w, s, answer: SharedString| { s.dispatch_quiz(QuizAction::QuizSubmit(graffito_shell::Secret::from(answer.as_str()))) });

    cb!(ImportKey, on_import_changed, |w, s, text: SharedString| { s.dispatch_import_key(ImportKeyAction::ImportChanged(graffito_shell::Secret::from(text.as_str()))) });

    cb!(ImportKey, on_import_confirm, |w, s, text: SharedString| { s.dispatch_import_key(ImportKeyAction::ImportConfirm(graffito_shell::Secret::from(text.as_str()))) });

    // Shared cancel flag for every "Scan QR" path (set by the overlay's Cancel).
    let scan_cancel = Arc::new(AtomicBool::new(false));
    {
        let sc = scan_cancel.clone();
        let weak = window.as_weak();
        let st = st.clone();
        window.global::<Ui>().on_cancel_scan(move || {
            sc.store(true, Ordering::Relaxed);
            if let Some(w) = weak.upgrade() {
                let mut s = st.borrow_mut();
                s.sync_in(&w);
                s.view.ui.scanning = false;
                s.sync_out(&w);
            }
        });
    }
    // Back / escape. The decision is `graffito_shell::back_step`; this runs
    // it and returns the verdict to Slint's key handler. The key handler
    // calls `Ui.back-logged(handled, Ui.screen)` right after, so `sync_out`
    // must have run before this returns (it does). Re-entrancy: both Slint
    // callers (the key handler and the `changed nav-back-nonce` observer)
    // run from the event loop, not under a State borrow; if a borrow is ever
    // outstanding the press is swallowed (true) and retried on the next
    // event-loop turn rather than lost or handed to the platform (false would
    // quit the app on Android).
    nav_back::wire_nav_back(&window, &st, &scan_cancel);
    {
        let weak = window.as_weak();
        let scan_cancel = scan_cancel.clone();
        let st = st.clone();
        window.global::<ImportKey>().on_import_scan(move || {
            println!("cb: import-scan start");
            let weak = weak.clone();
            let cancel = scan_cancel.clone();
            begin_scan(&st, &weak, &cancel, "Point your key or SeedQR at the camera");
            std::thread::spawn(move || {
                let preview = scan_preview(weak.clone());
                let text = match camera::capture_and_decode(30, &cancel, preview) {
                    // The shell router's SeedQR rule, so a printable text QR
                    // of compact length is text here too, not a phrase.
                    Ok(Some(payload)) => match graffito_shell::scan::key_scan_mnemonic(&payload) {
                        Some(m) => app_core::identity::mnemonic_phrase(&m),
                        None => zeroize::Zeroizing::new(String::from_utf8_lossy(&payload).into_owned()),
                    },
                    Ok(None) => zeroize::Zeroizing::new(String::new()),
                    Err(e) => {
                        println!("cb: import-scan err={e}");
                        zeroize::Zeroizing::new(String::new())
                    }
                };
                post_via(&weak, move |s| {
                    s.view.ui.scanning = false;
                    if !text.is_empty() {
                        println!("cb: import-scan ok");
                        s.view.import_key.import_text = text.as_str().into();
                        // The callback re-enters State, so it runs after this job (borrow) ends.
                        s.effects.push(graffito_shell::Effect::Invoke(graffito_shell::ImportKeyAction::ImportChanged(graffito_shell::Secret::from(text.as_str())).into()));
                    } else {
                        s.view.import_key.import_feedback_ok = false;
                        s.view.import_key.import_feedback = "scan: no QR seen".into();
                    }
                });
            });
        });
    }

    // Paste from the system clipboard — Slint's iOS text fields don't surface
    // the native paste menu, so this reads UIPasteboard directly. Deferred to
    // the event loop so import-changed re-runs without a State double-borrow.
    cb!(ImportKey, on_paste_import, |w, s| { s.dispatch_import_key(ImportKeyAction::PasteImport) });

    // Paste into the compose note (appends clipboard to the current text).
    cb!(Ui, on_paste_compose, |w, s| { s.dispatch_ui(UiAction::PasteCompose) });

    cb!(ImportKey, on_import_file, |w, s| { s.dispatch_import_key(ImportKeyAction::ImportFile) });

    cb!(Ui, on_refresh, |w, s| { s.dispatch_ui(UiAction::Refresh) });

    // The ONE async trampoline (U5, plans/PLAN-graffito-app-arch.md): every
    // worker thread that finishes a background job — a scan, a broadcast,
    // a probe, the deferred auto-unlock, an iCloud-contacts merge — posts a
    // boxed closure onto the shared queue (`pending::post`) and invokes
    // this SAME callback from the event loop; `State::apply_pending` runs
    // every queued job in arrival order with full State access. Replaces
    // the 13 separate per-kind trampolines this used to be (one Slint
    // callback + one `on_apply_pending_<kind>` forwarder + one
    // `apply_<kind>_result(s)` drain each).
    // Written out rather than via cb!: worker threads schedule this, so a
    // handler parked in a nested modal loop (holding the State borrow) must
    // defer it, not panic — see `pending::apply_pending_try`.
    {
        let st = st.clone();
        let weak = window.as_weak();
        window.global::<Ui>().on_apply_pending(move || pending::apply_pending_try(&st, &weak));
    }

    cb!(Home, on_open_note, |w, s, id: SharedString| { s.dispatch_home(HomeAction::OpenNote(id.to_string())) });

    // Screen 5's "Unlock" tap. Never logs the typed passphrase — only
    // ok/err, matching the `cb:` log contract's "no secrets in logs" rule.
    cb!(Note, on_unlock_note, |w, s| { s.dispatch_note(NoteAction::UnlockNote) });

    cb!(Note, on_open_note_web, |w, s| { s.dispatch_note(NoteAction::OpenNoteWeb) });

    cb!(Ui, on_copy_text, |w, s, kind: SharedString, text: SharedString| { s.dispatch_ui(UiAction::CopyText(kind.to_string(), graffito_shell::Secret::from(text.as_str()))) });

    cb!(Compose, on_set_fee_tier, |w, s, tier: i32| { s.dispatch_compose(ComposeAction::SetFeeTier(tier)) });

    // ---- compose-simplify (plans/PLAN-graffito-compose-simplify.md): status
    // strip pills, gear card, per-note override sheets. ----
    cb!(Compose, on_card_toggle, |w, s| { s.dispatch_compose(ComposeAction::CardToggle) });
    cb!(Compose, on_change_fee, |w, s| { s.dispatch_compose(ComposeAction::ChangeFee) });
    cb!(Compose, on_add_funds, |w, s| { s.dispatch_compose(ComposeAction::AddFunds) });
    cb!(Compose, on_card_row, |w, s, key: SharedString| { s.dispatch_compose(ComposeAction::CardRow(key.to_string())) });
    cb!(Compose, on_compose_reset_overrides, |w, s| { s.dispatch_compose(ComposeAction::ComposeResetOverrides) });
    cb!(Compose, on_compose_edit_defaults, |w, s| { s.dispatch_compose(ComposeAction::ComposeEditDefaults) });
    cb!(Compose, on_sheet_done, |w, s| { s.dispatch_compose(ComposeAction::SheetDone) });
    cb!(Compose, on_compose_defaults_return, |w, s| { s.dispatch_compose(ComposeAction::ComposeDefaultsReturn) });
    cb!(Compose, on_set_compose_visibility, |w, s, private: bool| { s.dispatch_compose(ComposeAction::SetComposeVisibility(private)) });
    cb!(Compose, on_set_fee_rate, |w, s, t: SharedString| { s.dispatch_compose(ComposeAction::SetFeeRate(t.to_string())) });
    cb!(Compose, on_set_compose_gift, |w, s, t: SharedString| { s.dispatch_compose(ComposeAction::SetComposeGift(t.to_string())) });
    cb!(Compose, on_set_passphrase_enabled, |w, s, on: bool| { s.dispatch_compose(ComposeAction::SetPassphraseEnabled(on)) });

    cb!(Settings, on_open_coins, |w, s| { s.dispatch_settings(SettingsAction::OpenCoins) });

    // Coins screen "spending" segment: scan on first view (data otherwise
    // stays "as of the last scan", matching the notebook segment's rule).
    cb!(Ui, on_set_coins_segment, |w, s, seg: SharedString| { s.dispatch_ui(UiAction::SetCoinsSegment(seg.to_string())) });

    cb!(Ui, on_open_activity, |w, s| { s.dispatch_ui(UiAction::OpenActivity) });

    // Universal confirm screen (2026-07-17): stage A resolves the raw hex
    // (locally cached, or fetched) and hands off to screen 26 —
    // `act_pending_ref` is no longer set here for the broadcast itself
    // (moved to stage B, `on_confirm_broadcast`/`PendingPayload::
    // Rebroadcast`, mirroring `on_act_bump_confirm` below); it's only
    // touched transiently to guard sub-case (b)'s own network fetch
    // against a double-tap, cleared the moment the fetch result lands.
    cb!(Ui, on_act_retry, |w, s, ref_id: SharedString, is_note: bool| { s.dispatch_ui(UiAction::ActRetry(ref_id.to_string(), is_note)) });

    cb!(Activity, on_act_bump_open, |w, s, ref_id: SharedString, is_note: bool| { s.dispatch_activity(ActivityAction::ActBumpOpen(ref_id.to_string(), is_note)) });

    cb!(Modals, on_act_bump_rate_changed, |w, s, rate_s: SharedString| { s.dispatch_modals(ModalsAction::ActBumpRateChanged(rate_s.to_string())) });

    // Universal confirm screen (2026-07-17): the dialog stays for rate
    // entry only — its primary button ("Sign…") now BUILDS + SIGNS the
    // replacement (stage A) and hands off to screen 26 instead of
    // broadcasting directly. `act_pending_ref` moves to stage B
    // (`on_confirm_broadcast`/`PendingPayload::Bump`, the actual
    // broadcast POST) — NOT set here, so it must never gate stage A;
    // `pending_broadcast`/`wallet_tx_busy` are the re-entrancy guard for
    // the build+navigate step instead.
    cb!(Modals, on_act_bump_confirm, |w, s| { s.dispatch_modals(ModalsAction::ActBumpConfirm) });

    cb!(Ui, on_act_explorer, |w, s, url: SharedString| { s.dispatch_ui(UiAction::ActExplorer(url.to_string())) });

    cb!(Settings, on_open_source, |w, s| { s.dispatch_settings(SettingsAction::OpenSource) });

    cb!(Home, on_open_note_web_url, |w, s, url: SharedString| { s.dispatch_home(HomeAction::OpenNoteWebUrl(url.to_string())) });

    cb!(Home, on_compose_open, |w, s| { s.dispatch_home(HomeAction::ComposeOpen) });

    // Send-to picker header "Sync now" (sync-status UI, 2026-07-20).
    cb!(Contacts, on_sync_contacts_now, |w, s| { s.dispatch_contacts(ContactsAction::SyncContactsNow) });

    cb!(Settings, on_sweep_open, |w, s| { s.dispatch_settings(SettingsAction::SweepOpen) });

    // Funding-unification M3: Settings spending-wallet card "Sweep notebook
    // funds here…" — routes through the EXISTING sweep flow (screen 7 →
    // 16), just pre-picking the destination = the spending wallet's next
    // receive address. `pending_spending_sweep_index` tells on_sweep's
    // success handler to mark that address used (fresh-address discipline).
    cb!(Settings, on_spending_sweep_here, |w, s| { s.dispatch_settings(SettingsAction::SpendingSweepHere) });

    // CHANGE 3 (2026-07-17) / universal confirm screen follow-up: the
    // Coins screen's spending segment "Consolidate spending coins…"
    // button IS the trigger now (the confirm modal is gone) — build +
    // sign the all-P2WPKH merge directly (byte-exact mixed estimator, one
    // P2WPKH output at the next fresh spending receive address) and hand
    // off to the universal confirm screen. Stage B
    // (`on_confirm_broadcast`/`PendingPayload::SpendingConsolidate`) is
    // the pre-existing thread-spawn, moved verbatim.
    cb!(Coins, on_spending_consolidate_open, |w, s| { s.dispatch_coins(CoinsAction::SpendingConsolidateOpen) });

    cb!(Ui, on_consolidate_open, |w, s| { s.dispatch_ui(UiAction::ConsolidateOpen) });

    cb!(Coins, on_consolidate_wallet_open, |w, s| { s.dispatch_coins(CoinsAction::ConsolidateWalletOpen) });

    cb!(Sweep, on_set_sweep_tier, |w, s, tier: i32| { s.dispatch_sweep(SweepAction::SetSweepTier(tier)) });

    cb!(Sweep, on_sweep_rate_changed, |w, s| { s.dispatch_sweep(SweepAction::SweepRateChanged) });

    cb!(Sweep, on_toggle_sweep_fund_external, |w, s, on: bool| { s.dispatch_sweep(SweepAction::ToggleSweepFundExternal(on)) });

    cb!(Sweep, on_sweep_send, |w, s| { s.dispatch_sweep(SweepAction::SweepSend) });

    cb!(Contacts, on_pick_contact, |w, s, addr: SharedString| { s.dispatch_contacts(ContactsAction::PickContact(addr.to_string())) });

    cb!(Note, on_reply_to_note, |w, s| { s.dispatch_note(NoteAction::ReplyToNote) });

    cb!(Note, on_reply_all_to_note, |w, s| { s.dispatch_note(NoteAction::ReplyAllToNote) });

    cb!(Compose, on_add_recipient_open, |w, s| { s.dispatch_compose(ComposeAction::AddRecipientOpen) });

    cb!(Compose, on_remove_chip, |w, s, addr: SharedString| { s.dispatch_compose(ComposeAction::RemoveChip(addr.to_string())) });

    {
        let weak = window.as_weak();
        let scan_cancel = scan_cancel.clone();
        let st = st.clone();
        window.global::<Contacts>().on_contact_scan(move || {
            println!("cb: contact-scan start");
            let weak = weak.clone();
            let cancel = scan_cancel.clone();
            begin_scan(&st, &weak, &cancel, "Point the recipient's address QR at the camera");
            std::thread::spawn(move || {
                let preview = scan_preview(weak.clone());
                let text = match camera::capture_and_decode(30, &cancel, preview) {
                    Ok(Some(p)) => String::from_utf8_lossy(&p).to_string(),
                    _ => String::new(),
                };
                post_via(&weak, move |s| {
                    s.view.ui.scanning = false;
                    if text.is_empty() {
                        s.view.ui.status = "scan: no QR seen".into();
                    } else {
                        println!("cb: contact-scan ok");
                        let a = normalize_addr(&text);
                        // Prefill so a failed validation leaves it editable,
                        // then pick directly — a valid scan goes straight
                        // to Compose (the Prime picker behavior).
                        s.view.ui.contact_input = a.clone();
                        // The callback re-enters State: run it after this job (borrow) ends.
                        s.effects.push(graffito_shell::Effect::Invoke(graffito_shell::ContactsAction::PickContact(a).into()));
                    }
                });
            });
        });
    }

    {
        let weak = window.as_weak();
        let scan_cancel = scan_cancel.clone();
        let st = st.clone();
        window.global::<Change>().on_change_scan(move || {
            println!("cb: change-scan start");
            let weak = weak.clone();
            let cancel = scan_cancel.clone();
            begin_scan(&st, &weak, &cancel, "Point the change-address QR at the camera");
            std::thread::spawn(move || {
                let preview = scan_preview(weak.clone());
                let text = match camera::capture_and_decode(30, &cancel, preview) {
                    Ok(Some(p)) => String::from_utf8_lossy(&p).to_string(),
                    _ => String::new(),
                };
                post_via(&weak, move |s| {
                    s.view.ui.scanning = false;
                    if text.is_empty() {
                        s.view.ui.status = "scan: no QR seen".into();
                    } else {
                        println!("cb: change-scan ok");
                        s.view.ui.change_address = normalize_addr(&text).into();
                        s.view.ui.change_expanded = true;
                        // The callback re-enters State: run it after this job (borrow) ends.
                        s.effects.push(graffito_shell::Effect::Invoke(graffito_shell::UiAction::ComposeChanged.into()));
                    }
                });
            });
        });
    }

    // Scan a funding descriptor / xpub / account-UR QR → prefill + validate.
    {
        let weak = window.as_weak();
        let scan_cancel = scan_cancel.clone();
        let st = st.clone();
        window.global::<FundingWalletScreen>().on_funding_scan(move || {
            println!("cb: funding-scan start");
            let weak = weak.clone();
            let cancel = scan_cancel.clone();
            begin_scan(&st, &weak, &cancel, "Point the funding-wallet QR at the camera");
            std::thread::spawn(move || {
                let preview = scan_preview(weak.clone());
                let pweak = weak.clone();
                // Reassemble an animated account UR across frames (a hardware
                // wallet's crypto-account export can span several QR frames); a
                // single non-UR descriptor/xpub QR completes on the first frame.
                let mut dec = app_core::ur::UrDecoder::new();
                let mut parts: Vec<String> = Vec::new();
                let mut single: Option<zeroize::Zeroizing<String>> = None;
                let done = camera::capture_frames(45, &cancel, preview, |payload| {
                    let s = String::from_utf8_lossy(payload);
                    let t = s.trim();
                    if is_ur(t) {
                        let complete = dec.receive(t).unwrap_or(false);
                        parts.push(t.to_string());
                        let p = dec.progress();
                        post_via(&pweak, move |s| s.view.modals.scan_progress = p);
                        complete
                    } else {
                        single = Some(t.to_string().into());
                        true
                    }
                });
                let result: Option<Result<zeroize::Zeroizing<String>, String>> = match done {
                    Ok(true) => match single {
                        Some(d) => Some(Ok(d)),           // non-UR descriptor
                        None if !parts.is_empty() => Some(Err(parts.join(" "))), // UR frames
                        None => None,
                    },
                    _ => None,
                };
                post_via(&weak, move |s| {
                    s.view.ui.scanning = false;
                    match result {
                        Some(Err(ur)) => {
                            println!("cb: funding-scan ur (multi-frame)");
                            // The callback re-enters State: run it after this job (borrow) ends.
                            s.effects.push(graffito_shell::Effect::Invoke(graffito_shell::UiAction::FundingImportUr(ur).into()));
                        }
                        Some(Ok(desc)) => {
                            println!("cb: funding-scan ok");
                            let t = extract_descriptor(&desc);
                            s.view.funding_wallet_screen.funding_descriptor = t.to_string();
                            s.effects.push(graffito_shell::Effect::Invoke(graffito_shell::FundingWalletScreenAction::FundingChanged(t.to_string()).into()));
                        }
                        None => s.view.ui.status = "scan: no complete QR seen".into(),
                    }
                });
            });
        });
    }

    // Scan a signed PSBT QR (single-frame crypto-psbt) → validate + confirm.
    // The decode/validate runs back on the UI thread via the psbt-loaded
    // callback (which has state access), so no Rc crosses the thread boundary.
    {
        let weak = window.as_weak();
        let scan_cancel = scan_cancel.clone();
        let st = st.clone();
        window.global::<ImportSignedPsbt>().on_psbt_import_scan(move || {
            println!("cb: psbt-scan start");
            let weak = weak.clone();
            let cancel = scan_cancel.clone();
            begin_scan(&st, &weak, &cancel, "Point the signed-transaction QR at the camera");
            std::thread::spawn(move || {
                let preview = scan_preview(weak.clone());
                let pweak = weak.clone();
                // Reassemble an animated crypto-psbt UR across frames (a hardware
                // wallet hands the signed PSBT back as a multi-part QR); a single
                // non-UR QR (hex/base64) completes on the first frame.
                let mut dec = app_core::ur::PsbtUrDecoder::new();
                let mut single: Option<String> = None;
                let done = camera::capture_frames(45, &cancel, preview, |payload| {
                    let s = String::from_utf8_lossy(payload);
                    let t = s.trim();
                    if t.to_lowercase().starts_with("ur:") {
                        let _ = dec.receive(t);
                        let p = dec.progress();
                        post_via(&pweak, move |s| s.view.modals.scan_progress = p);
                        dec.is_complete()
                    } else {
                        single = Some(t.to_string());
                        true
                    }
                });
                let result: Option<String> = match done {
                    Ok(true) => single.or_else(|| dec.psbt_bytes().ok().map(hex::encode)),
                    _ => None,
                };
                post_via(&weak, move |s| {
                    s.view.ui.scanning = false;
                    match result {
                        Some(text) => {
                            println!("cb: psbt-scan ok");
                            // The callback re-enters State: run it after this job (borrow) ends.
                            s.effects.push(graffito_shell::Effect::Invoke(graffito_shell::UiAction::PsbtLoaded(text).into()));
                        }
                        None => s.view.ui.status = "scan: no complete PSBT seen".into(),
                    }
                });
            });
        });
    }

    cb!(Ui, on_start_rename, |w, s, addr: SharedString, name: SharedString, synced: bool| { s.dispatch_ui(UiAction::StartRename(addr.to_string(), name.to_string(), synced)) });

    cb!(Modals, on_save_rename, |w, s, name: SharedString| { s.dispatch_modals(ModalsAction::SaveRename(name.to_string())) });

    cb!(Ui, on_cancel_rename, |w, s| { s.dispatch_ui(UiAction::CancelRename) });

    // Contact quantum key: paste/file -> `pqkeys::set_contact_pq_key` ->
    // persist through the normal contacts save path (the field already
    // rides `Contact` serde + the iCloud blob). Applied immediately (not
    // deferred to the dialog's own Save), same as the "Save to iCloud"
    // checkbox — both are contact-record edits independent of the name.
    cb!(Ui, on_contact_pq_set, |w, s, input: SharedString| { s.dispatch_ui(UiAction::ContactPqSet(input.to_string())) });

    cb!(Ui, on_contact_pq_remove, |w, s| { s.dispatch_ui(UiAction::ContactPqRemove) });

    cb!(Modals, on_contact_pq_file, |w, s| { s.dispatch_modals(ModalsAction::ContactPqFile) });

    cb!(Contacts, on_confirm_remove, |w, s, addr: SharedString, name: SharedString| { s.dispatch_contacts(ContactsAction::ConfirmRemove(addr.to_string(), name.to_string())) });

    cb!(Ui, on_cancel_remove, |w, s| { s.dispatch_ui(UiAction::CancelRemove) });

    cb!(Modals, on_remove_contact, |w, s, addr: SharedString| { s.dispatch_modals(ModalsAction::RemoveContact(addr.to_string())) });

    // Debounced (Android input watchdog, `../CLAUDE.md` — and the ANR/
    // dropped-character defect measured on a Pixel 2026-09-15):
    // `refresh_compose()` prices fees/PQ/payfrom on every edit, which can
    // run into tens of ms, and on Android that work runs on `android_main`
    // — the SAME thread that drains the NativeActivity input queue — so a
    // fast typing burst starves it long enough to drop characters (and
    // once, trip the 5s ANR watchdog). Written out rather than via `cb!`
    // (which would re-borrow `st` for the whole body and can't own a
    // persistent `Timer`): the synchronous per-edit bit still runs
    // immediately through `on_compose_changed` (its debug length trace),
    // then a single-shot timer RESTARTED on every call coalesces a typing
    // burst into ONE `refresh_compose_from(w, "edit")` ~150ms after the
    // last keystroke. `Timer::start` is documented to restart if already
    // running, so this is a true debounce, not a queue. Platform-neutral —
    // the same path runs on desktop. Every other `refresh_compose` call
    // site (pills, sheets, pick-contact, Rust callers) is untouched and
    // stays synchronous.
    {
        let compose_debounce = slint::Timer::default();
        let st = st.clone();
        let weak = window.as_weak();
        window.global::<Ui>().on_compose_changed(move || {
            let w = weak.unwrap();
            {
                let mut s = st.borrow_mut();
                s.sync_in(&w);
                s.on_compose_changed();
                s.sync_out(&w);
            }
            let st = st.clone();
            let weak = weak.clone();
            compose_debounce.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(150), move || {
                if let Some(w) = weak.upgrade() {
                    let mut s = st.borrow_mut();
                    s.sync_in(&w);
                    s.refresh_compose_from("edit");
                    s.sync_out(&w);
                }
            });
        });
    }

    // Post-quantum "Security" section (compose screen 6). The Generate
    // button is the ONLY door to a verified (certified quantum-resistant)
    // passphrase — see passphrase::generate's doc and the
    // SecurityChoice::passphrase_verified rule it exists to satisfy.
    cb!(Compose, on_pq_generate_passphrase, |w, s| { s.dispatch_compose(ComposeAction::PqGeneratePassphrase) });

    cb!(Compose, on_pq_passphrase_copy, |w, s| { s.dispatch_compose(ComposeAction::PqPassphraseCopy) });

    // Any edit — typed, pasted, or a generated phrase touched afterward —
    // is verified only when it EXACTLY matches the last generated text;
    // anything else (including reverting back to a substring of it) reads
    // as unverified, matching `passphrase_verified`'s doc: "unedited
    // since".
    // Debounced the same way as `on_compose_changed` above (Android input
    // watchdog) — `on_pq_passphrase_changed` still runs synchronously for
    // its own per-edit log contract (`cb: pq-passphrase len=… verified=…`
    // stays a per-keystroke line), only the `refresh_compose()` it used to
    // call directly is coalesced.
    {
        let pq_passphrase_debounce = slint::Timer::default();
        let st = st.clone();
        let weak = window.as_weak();
        window.global::<Compose>().on_pq_passphrase_changed(move |text: SharedString| {
            let w = weak.unwrap();
            {
                let mut s = st.borrow_mut();
                s.sync_in(&w);
                s.dispatch_compose(ComposeAction::PqPassphraseChanged(Secret::from(text.as_str())));
                s.sync_out(&w);
            }
            let st = st.clone();
            let weak = weak.clone();
            pq_passphrase_debounce.start(slint::TimerMode::SingleShot, std::time::Duration::from_millis(150), move || {
                if let Some(w) = weak.upgrade() {
                    let mut s = st.borrow_mut();
                    s.sync_in(&w);
                    s.refresh_compose_from("passphrase");
                    s.sync_out(&w);
                }
            });
        });
    }

    cb!(Compose, on_pq_mlkem_toggled, |w, s, _on: bool| { s.dispatch_compose(ComposeAction::PqMlkemToggled(_on)) });
    cb!(Compose, on_pq_pw_cost_changed, |w, s, cost: SharedString| { s.dispatch_compose(ComposeAction::PqPwCostChanged(cost.to_string())) });

    // Security panel opened (Sal 2026-08-22, plans/PLAN-graffito-self-pw.md): the
    // sanctioned user-initiated door for lazily loading a SELF-note's
    // imported quantum key this session — the ML-KEM switch itself starts
    // disabled (`pq-mlkem-available` false) until `State.pq_imported` is
    // populated, so it can't be the trigger; opening the panel is the
    // earliest tap available. A no-op on every OTHER repaint path (already
    // cached, or a directed note that never needs this key at all) —
    // `ensure_pq_imported_loaded` itself short-circuits once loaded. Never
    // called on close (LAUNCH-PATH rule: only ever from a deliberate tap).
    cb!(Compose, on_pq_panel_toggled, |w, s, opened: bool| { s.dispatch_compose(ComposeAction::PqPanelToggled(opened)) });

    // Independent-expand rework (2026-07-18): `source` is now passed
    // explicitly by the tapped panel itself (each of the 3 CoinListPanel
    // instances on screen 20 forwards its OWN "notebook"/"spending"/
    // "wallet:<id>" — see app.slint) rather than read from a single
    // "currently expanded" variable, since multiple sections can be
    // expanded at once now. The cross-wallet selection memory
    // (`mixed_selected`) is authoritative; notebook/spending also mirror
    // into the legacy `selected_coins` scratch so their existing fee/
    // change-preview math keeps reading it directly. A coin tap — and ONLY
    // a coin tap, never a header tap — also makes its wallet the compose
    // engine's active/primary pay-from source (Sal's rule: only an
    // explicit pick may do that).
    cb!(PayFrom, on_toggle_coin, |w, s, source: SharedString, outpoint: SharedString| { s.dispatch_pay_from(PayFromAction::ToggleCoin(source.to_string(), outpoint.to_string())) });

    cb!(PayFrom, on_set_coin_strategy, |w, s, strategy: i32| { s.dispatch_pay_from(PayFromAction::SetCoinStrategy(strategy)) });

    // Watchdog fix (2026-07-20): both ↻ taps used to rescan every active
    // notebook synchronously on the UI thread — see
    // `wallet_stores_refresh_async`'s doc comment. The spending-wallet
    // kickoff + notebook-list rebuild now happen in
    // `apply_wallet_stores_refresh_result` once the scan actually lands.
    cb!(Ui, on_refresh_coins, |w, s| { s.dispatch_ui(UiAction::RefreshCoins) });

    // Notebook-list (main screen) header ↻: rescan every active notebook and
    // rebuild the list so balances / note counts / unread badges are current.
    cb!(Ui, on_refresh_notebooks, |w, s| { s.dispatch_ui(UiAction::RefreshNotebooks) });

    // First-run disclaimer accepted → persist + reveal the real first screen.
    cb!(Terms, on_accept_terms, |w, s| { s.dispatch_terms(TermsAction::AcceptTerms) });

    // About / Privacy / Help / Q&A — one info screen, content set per button.
    cb!(Settings, on_open_info, |w, s, kind: slint::SharedString| { s.dispatch_settings(SettingsAction::OpenInfo(kind.to_string())) });

    // ---------- external funding (PSBT) ----------
    cb!(Ui, on_toggle_fund_external, |w, s, on: bool| { s.dispatch_ui(UiAction::ToggleFundExternal(on)) });

    // Funding-unification M3: compose "Pay from" picker — "notebook" or
    // "spending". External wallets are picked via use-funding-wallet
    // directly (they need a scan first, same as before this milestone).
    cb!(Ui, on_set_pay_from, |w, s, kind: SharedString| { s.dispatch_ui(UiAction::SetPayFrom(kind.to_string())) });

    cb!(Ui, on_open_funding, |w, s| { s.dispatch_ui(UiAction::OpenFunding) });

    // funding-unification: compose's compact "Pay from" row → the dedicated
    // picker/coin-control/change-address screen (20). Independent-expand
    // rework (2026-07-18, Sal's iPhone feedback #3): on EVERY open, re-derive
    // which sections start expanded from what's actually selected right now
    // (never persisted across visits) — every source holding at least one
    // selected coin starts open so the user sees it, the rest start
    // collapsed. This is the ONLY place auto-selection-driven expansion
    // happens; a header tap thereafter only shows/hides (`on_payfrom_expand`).
    cb!(Compose, on_open_funding_screen, |w, s| { s.dispatch_compose(ComposeAction::OpenFundingScreen) });

    // Independent-expand rework (2026-07-18, Sal's iPhone feedback #1/#3): a
    // wallet-row tap ONLY toggles that section's visibility — it never
    // selects/deselects coins or changes which source is the compose
    // engine's active pay-from (that's `on_toggle_coin`'s job, triggered by
    // an actual coin tap, or the on-open auto-selection above). Notebook and
    // Spending expand/collapse fully independently of each other and of the
    // external-wallet row(s): opening one never hides another's selection.
    // External wallets stay an accordion AMONG THEMSELVES only — this app
    // only ever keeps ONE external wallet's coins scanned/cached live at a
    // time (`payfrom_wallet_coins`/`funding_coins`, a pre-existing scope
    // boundary) — but expanding one never touches Notebook/Spending.
    cb!(PayFrom, on_payfrom_expand, |w, s, source: SharedString| { s.dispatch_pay_from(PayFromAction::PayfromExpand(source.to_string())) });

    // Change now lives on its own screen (21), reached from a second
    // compose nav row below "Pay from" (funding-unification UI rework).
    cb!(Compose, on_change_open, |w, s| { s.dispatch_compose(ComposeAction::ChangeOpen) });

    cb!(Change, on_change_pick, |w, s, choice: SharedString| { s.dispatch_change(ChangeAction::ChangePick(choice.to_string())) });

    // Screen 20's header ↻: re-scan the notebook + (if enabled) the spending
    // wallet on worker threads, same async/trampoline pattern as
    // refresh_async/spending_refresh_async — never blocks the UI thread.
    // Each landing logs its own `cb: funding-refresh …` (see
    // apply_refresh_result / apply_spending_refresh_result).
    cb!(PayFrom, on_funding_refresh, |w, s| { s.dispatch_pay_from(PayFromAction::FundingRefresh) });

    cb!(FundingWallets, on_add_funding_wallet, |w, s| { s.dispatch_funding_wallets(FundingWalletsAction::AddFundingWallet) });

    cb!(FundingWallets, on_use_funding_wallet, |w, s, id: SharedString| { s.dispatch_funding_wallets(FundingWalletsAction::UseFundingWallet(id.to_string())) });

    cb!(FundingWallets, on_remove_funding_wallet, |w, s, id: SharedString| { s.dispatch_funding_wallets(FundingWalletsAction::RemoveFundingWallet(id.to_string())) });

    cb!(FundingWallets, on_refresh_funding_wallet, |w, s, id: SharedString| { s.dispatch_funding_wallets(FundingWalletsAction::RefreshFundingWallet(id.to_string())) });

    cb!(FundingWallets, on_fund_rename_start, |w, s, id: SharedString, label: SharedString| { s.dispatch_funding_wallets(FundingWalletsAction::FundRenameStart(id.to_string(), label.to_string())) });

    cb!(Modals, on_fund_rename_save, |w, s, text: SharedString| { s.dispatch_modals(ModalsAction::FundRenameSave(text.to_string())) });

    cb!(Ui, on_fund_rename_cancel, |w, s| { s.dispatch_ui(UiAction::FundRenameCancel) });

    cb!(FundingWalletScreen, on_funding_changed, |w, s, text: SharedString| { s.dispatch_funding_wallet_screen(FundingWalletScreenAction::FundingChanged(text.to_string())) });

    cb!(FundingWalletScreen, on_funding_use, |w, s| { s.dispatch_funding_wallet_screen(FundingWalletScreenAction::FundingUse) });

    cb!(FundingWalletScreen, on_funding_file, |w, s| { s.dispatch_funding_wallet_screen(FundingWalletScreenAction::FundingFile) });

    cb!(Ui, on_funding_import_ur, |w, s, text: SharedString| { s.dispatch_ui(UiAction::FundingImportUr(text.to_string())) });

    cb!(Ui, on_funding_clear, |w, s| { s.dispatch_ui(UiAction::FundingClear) });

    cb!(Compose, on_fund_build, |w, s| { s.dispatch_compose(ComposeAction::FundBuild) });

    cb!(ExportPsbt, on_psbt_save, |w, s| { s.dispatch_export_psbt(ExportPsbtAction::PsbtSave) });

    cb!(Ui, on_psbt_copy, |w, s| { s.dispatch_ui(UiAction::PsbtCopy) });

    cb!(ExportPsbt, on_psbt_goto_import, |w, s| { s.dispatch_export_psbt(ExportPsbtAction::PsbtGotoImport) });

    cb!(Ui, on_psbt_loaded, |w, s, text: SharedString| { s.dispatch_ui(UiAction::PsbtLoaded(text.to_string())) });

    cb!(ImportSignedPsbt, on_psbt_import_file, |w, s| { s.dispatch_import_signed_psbt(ImportSignedPsbtAction::PsbtImportFile) });

    cb!(Ui, on_psbt_broadcast, |w, s| { s.dispatch_ui(UiAction::PsbtBroadcast) });

    // ---- Universal confirm screen (26) — stage B ----
    //
    // Every broadcast path lands here now: stage A (each compose/sign
    // callback above) builds + signs synchronously and hands the result to
    // `show_confirm`, which stashes it as `State.pending_broadcast` and
    // navigates to screen 26. Tapping Broadcast there runs stage B: for
    // "psbt" that's the pre-existing `on_psbt_broadcast` handler above,
    // invoked verbatim (`invoke_psbt_broadcast`) — it already manages its
    // own `wallet_tx_busy` and reads `State.signed_psbt`/`watch_note`/
    // `watch_spend`, none of which the confirm screen touched. For the
    // three compose kinds, stage B is the exact record/spawn tail their
    // Stage-A callbacks used to run immediately after signing — moved here
    // so a Cancel tap (before Broadcast) never runs it at all.
    cb!(Confirm, on_confirm_broadcast, |w, s| { s.dispatch_confirm(ConfirmAction::ConfirmBroadcast) });

    cb!(Ui, on_confirm_cancel, |w, s| { s.dispatch_ui(UiAction::ConfirmCancel) });

    cb!(Compose, on_compose_send, |w, s| { s.dispatch_compose(ComposeAction::ComposeSend) });

    // Funding-unification M3: the internal spending-wallet compose path —
    // build the SAME funded-note shape the external path uses
    // (`build_funding_psbt_amount`), sign every P2WPKH input in-process
    // (`sign_own_wpkh_inputs` — no PSBT export/import round trip), and
    // broadcast in one tap. Mirrors `examples/cli.rs`'s `note-spend-funded`
    // recipe exactly.
    cb!(Compose, on_spending_compose_send, |w, s| { s.dispatch_compose(ComposeAction::SpendingComposeSend) });

    // Funding-unification UI rework (2026-07-16): the selection on the
    // Pay-from screen spans more than one wallet — assemble ONE mixed-
    // source PSBT (notebook + spending + at most one external wallet),
    // sign our own inputs in-app, and either broadcast directly (no
    // external coin involved) or route the partially-signed PSBT through
    // the existing external-sign screens 13/14 (the funded-sweep test in
    // app-core's psbt_build already proves that pattern: our own
    // signatures plus an external signer's, on one PSBT).
    cb!(Compose, on_compose_send_mixed, |w, s| { s.dispatch_compose(ComposeAction::ComposeSendMixed) });

    cb!(Notebooks, on_settings_open, |w, s| { s.dispatch_notebooks(NotebooksAction::SettingsOpen) });

    cb!(Settings, on_open_account_picker, |w, s| { s.dispatch_settings(SettingsAction::OpenAccountPicker) });

    cb!(AccountPicker, on_accounts_page, |w, s, delta: i32| { s.dispatch_account_picker(AccountPickerAction::AccountsPage(delta)) });

    cb!(AccountPicker, on_show_more_accounts, |w, s| { s.dispatch_account_picker(AccountPickerAction::ShowMoreAccounts) });
    cb!(AccountPicker, on_show_more_accounts_from, |w, s, n: i32| { s.dispatch_account_picker(AccountPickerAction::ShowMoreAccountsFrom(n)) });
    cb!(AccountPicker, on_pick_account, |w, s, idx: i32| { s.dispatch_account_picker(AccountPickerAction::PickAccount(idx)) });

    cb!(Ui, on_account_cancel, |w, s| { s.dispatch_ui(UiAction::AccountCancel) });

    cb!(Modals, on_reset_identity, |w, s| { s.dispatch_modals(ModalsAction::ResetIdentity) });

    cb!(Ui, on_reveal_hide, |w, s| { s.dispatch_ui(UiAction::RevealHide) });

    cb!(Settings, on_set_network, |w, s, net: SharedString| { s.dispatch_settings(SettingsAction::SetNetwork(net.to_string())) });

    cb!(Settings, on_set_chunk, |w, s, t: SharedString| { s.dispatch_settings(SettingsAction::SetChunk(t.to_string())) });

    // ---- Settings → "Compose defaults" (plans/PLAN-graffito-compose-simplify.md) ----
    cb!(Settings, on_set_compose_default_visibility, |w, s, v: SharedString| { s.dispatch_settings(SettingsAction::SetComposeDefaultVisibility(v.to_string())) });
    cb!(Settings, on_set_compose_default_fee, |w, s, tier: SharedString, rate: SharedString| { s.dispatch_settings(SettingsAction::SetComposeDefaultFee(tier.to_string(), rate.to_string())) });
    cb!(Settings, on_set_compose_default_gift, |w, s, t: SharedString| { s.dispatch_settings(SettingsAction::SetComposeDefaultGift(t.to_string())) });
    cb!(Settings, on_set_compose_default_payfrom, |w, s, kind: SharedString| { s.dispatch_settings(SettingsAction::SetComposeDefaultPayfrom(kind.to_string())) });
    cb!(Settings, on_set_compose_default_coins, |w, s, kind: SharedString| { s.dispatch_settings(SettingsAction::SetComposeDefaultCoins(kind.to_string())) });
    cb!(Settings, on_set_compose_default_pq_mlkem, |w, s, v: SharedString| { s.dispatch_settings(SettingsAction::SetComposeDefaultPqMlkem(v.to_string())) });

    cb!(Settings, on_set_locktime, |w, s, mode: SharedString, height: SharedString| { s.dispatch_settings(SettingsAction::SetLocktime(mode.to_string(), height.to_string())) });

    // Compose screen (6) locktime override panel — a per-tx override of
    // the device policy above, NOT a new setting: never written to
    // config.json/store, reset to the device default every time compose is
    // (re)opened (`pick_contact_core`). Shares `parse_locktime_mode`'s
    // validation and `locktime_caption`'s wording with Settings.
    cb!(Compose, on_set_compose_locktime, |w, s, mode: SharedString, height: SharedString| { s.dispatch_compose(ComposeAction::SetComposeLocktime(mode.to_string(), height.to_string())) });

    // Sweep/consolidate screen (16) locktime override panel — same
    // contract as the compose one above, reset on `set_sweep_dest`/
    // `open_notebook_consolidate`.
    cb!(Sweep, on_set_sweep_locktime, |w, s, mode: SharedString, height: SharedString| { s.dispatch_sweep(SweepAction::SetSweepLocktime(mode.to_string(), height.to_string())) });

    // Compose "too large" dialog: raise the chunk size to Standard and reprice
    // the draft in place. Only offered when the note actually fits at Standard.
    cb!(Modals, on_oversize_bump, |w, s| { s.dispatch_modals(ModalsAction::OversizeBump) });

    // Bitcoin node dropdown: a preset row writes its base (None = network
    // default) to the device config for this network; the two trailing
    // UI-managed rows — "Bitcoin Core" then "Custom…" (U12) — just reveal
    // their own text field (the Slint side already moved node-index) and
    // write nothing yet; the value follows when the user submits it via
    // set-node-address / set-node-custom respectively.
    cb!(Settings, on_set_node_preset, |w, s, i: i32| { s.dispatch_settings(SettingsAction::SetNodePreset(i)) });

    // Bitcoin Core node-address field (U12): normalizes whatever a person
    // typed (bare host, host:port, http(s)://…, or a pasted `bitcoind+…`)
    // into the stored `bitcoind+http(s)://host:port` form via
    // `compose_core_url` — the `bitcoind+` scheme prefix is a storage
    // detail now, never something the user has to type or see. Inline
    // credentials are stripped and routed exactly like `set-node-custom`'s
    // paste path (never stored in the URL). On success the field is
    // rewritten to the canonical `display_core_url` form so what's on
    // screen always matches what got stored; on a malformed input nothing
    // is written and the field is left as typed so the user can fix it.
    cb!(Settings, on_set_node_address, |w, s, t: SharedString| { s.dispatch_settings(SettingsAction::SetNodeAddress(t.to_string())) });
    cb!(Settings, on_set_node_electrum_address, |w, s, t: SharedString| { s.dispatch_settings(SettingsAction::SetNodeElectrumAddress(t.to_string())) });

    cb!(Settings, on_set_node_custom, |w, s, t: SharedString| { s.dispatch_settings(SettingsAction::SetNodeCustom(t.to_string())) });

    // Bitcoin Core RPC credentials (plan §2.4/U6, extended by U10's "Save
    // credentials" switch): persisted in the Keychain ONLY while the switch
    // is on for this network — `keychain::{store,load,delete}_rpc_creds`,
    // under a distinct account namespace from the identity key. Off routes
    // to the session-only slot instead (`route_core_rpc_creds`); the
    // Keychain is never touched in that branch. Never written to
    // config.json, never logged (length only). Clearing both fields
    // deletes/clears the stored or session credential instead of writing
    // an empty one.
    cb!(Settings, on_set_node_core_creds, |w, s, user: SharedString, pass: SharedString| { s.dispatch_settings(SettingsAction::SetNodeCoreCreds(user.to_string(), graffito_shell::Secret::from(pass.as_str()))) });

    // "Save credentials" switch (plan §2.4 / U10): default ON, so nobody who
    // already saved credentials sees a change. Turning it OFF immediately
    // deletes any stored Keychain item for this network — leaving a stale
    // secret behind after the user says "don't save" would be worse than
    // not having the feature — and keeps today's on-screen fields in the
    // session-only slot instead, so the user doesn't lose what they just
    // typed. Turning it back ON persists whatever is in hand (session slot
    // or the on-screen fields) and clears the session copy. A failed
    // Keychain op reverts the on-screen toggle rather than claiming
    // success.
    cb!(Settings, on_set_node_core_save_creds, |w, s, enabled: bool| { s.dispatch_settings(SettingsAction::SetNodeCoreSaveCreds(enabled)) });

    cb!(Settings, on_set_explorer_preset, |w, s, i: i32| { s.dispatch_settings(SettingsAction::SetExplorerPreset(i)) });

    cb!(Settings, on_set_explorer_custom, |w, s, t: SharedString| { s.dispatch_settings(SettingsAction::SetExplorerCustom(t.to_string())) });

    // ---- Public keys (screen 18): derived from the SESSION-CACHED
    // material only — never a fresh biometric. Watch-only identities show
    // whatever public material `export_formats` yields (their `material`
    // IS the xpub/descriptor string itself, so this works unchanged).
    cb!(Settings, on_reveal_public, |w, s| { s.dispatch_settings(SettingsAction::RevealPublic) });

    // ---- Private keys (screen 19): ALWAYS a fresh biometric — never the
    // session cache. Only on success do we derive + navigate; failures
    // surface as a status message on Settings (screen stays 8). Every
    // format this identity supports is derived up front and cached in
    // `s.reveal_formats` so the picker (`private-select`) never re-prompts
    // — but nothing is shown until the user taps a pill (progressive
    // disclosure).
    cb!(Settings, on_reveal_private, |w, s| { s.dispatch_settings(SettingsAction::RevealPrivate) });

    // Switch which single format is on screen (progressive disclosure —
    // only one value visible at a time). Reads the formats derived at
    // reveal-private time; never re-authenticates. Hex/WIF derive from
    // whichever notebook the picker currently has selected (not always
    // the active notebook) so switching back to a pill after picking a
    // different notebook shows the right value.
    cb!(PrivateKeys, on_private_select, |w, s, fmt: SharedString| { s.dispatch_private_keys(PrivateKeysAction::PrivateSelect(fmt.to_string())) });

    // Hex/WIF only: switch the picker's selected notebook and re-derive
    // its leaf key from the session-cached material — NO re-auth. A no-op
    // for recovery/xprv (the picker is hidden for those, and the shown
    // format is index-independent anyway).
    cb!(PrivateKeys, on_private_pick_notebook, |w, s, index: i32| { s.dispatch_private_keys(PrivateKeysAction::PrivatePickNotebook(index)) });

    // ---- Quantum keys (Settings -> screen 29) ----------------------------

    cb!(Settings, on_open_pq_keys, |w, s| { s.dispatch_settings(SettingsAction::OpenPqKeys) });

    cb!(QuantumKeys, on_pq_set_level, |w, s, level: SharedString| { s.dispatch_quantum_keys(QuantumKeysAction::PqSetLevel(level.to_string())) });

    cb!(QuantumKeys, on_pq_copy_public, |w, s| { s.dispatch_quantum_keys(QuantumKeysAction::PqCopyPublic) });

    cb!(QuantumKeys, on_pq_save_public, |w, s| { s.dispatch_quantum_keys(QuantumKeysAction::PqSavePublic) });

    cb!(Modals, on_pq_copy_private, |w, s| { s.dispatch_modals(ModalsAction::PqCopyPrivate) });

    cb!(Modals, on_pq_save_private, |w, s| { s.dispatch_modals(ModalsAction::PqSavePrivate) });

    cb!(QuantumKeys, on_pq_import_paste, |w, s| { s.dispatch_quantum_keys(QuantumKeysAction::PqImportPaste) });

    cb!(QuantumKeys, on_pq_import_file, |w, s| { s.dispatch_quantum_keys(QuantumKeysAction::PqImportFile) });

    // Generate/Import both route through the REPLACE GUARD when a "My
    // quantum key" is already present (plans/PLAN-graffito-quantum-key.md — never
    // silently overwrite): the confirm modal opens instead of acting, and
    // `on_pq_replace_confirm` runs whichever action was pending. The
    // pending action's own input (gen level/extra, or import text) is left
    // untouched in the Slint properties across the round trip.
    cb!(QuantumKeys, on_pq_generate, |w, s| { s.dispatch_quantum_keys(QuantumKeysAction::PqGenerate) });

    cb!(QuantumKeys, on_pq_import_submit, |w, s| { s.dispatch_quantum_keys(QuantumKeysAction::PqImportSubmit) });

    cb!(Ui, on_pq_replace_confirm, |w, s| { s.dispatch_ui(UiAction::PqReplaceConfirm) });

    cb!(Modals, on_pq_replace_cancel, |w, s| { s.dispatch_modals(ModalsAction::PqReplaceCancel) });

    cb!(QuantumKeys, on_pq_import_remove, |w, s| { s.dispatch_quantum_keys(QuantumKeysAction::PqImportRemove) });

    // ---- "My quantum key" export (item 3: public is a plain share, the
    // private armor sits behind an explicit reveal warning and copies via
    // the concealed/expiring clipboard, never the plain one) ----

    cb!(QuantumKeys, on_pq_imported_copy_public, |w, s| { s.dispatch_quantum_keys(QuantumKeysAction::PqImportedCopyPublic) });

    cb!(Modals, on_pq_imported_reveal_private, |w, s| { s.dispatch_modals(ModalsAction::PqImportedRevealPrivate) });

    cb!(Modals, on_pq_imported_copy_private, |w, s| { s.dispatch_modals(ModalsAction::PqImportedCopyPrivate) });

    cb!(Ui, on_pq_imported_hide_private, |w, s| { s.dispatch_ui(UiAction::PqImportedHidePrivate) });

    cb!(Ui, on_copy_value, |w, s, value: SharedString| { s.dispatch_ui(UiAction::CopyValue(value.to_string())) });

    // Spending material (audit M3) — concealed/local-only/expiring clipboard,
    // never the plain broadcast one. Length only, as ever; never the value.
    cb!(PrivateKeys, on_copy_secret, |w, s, value: SharedString| { s.dispatch_private_keys(PrivateKeysAction::CopySecret(graffito_shell::Secret::from(value.as_str()))) });

    cb!(Ui, on_go_home, |w, s| { s.dispatch_ui(UiAction::GoHome) });

    cb!(Ui, on_open_notebooks, |w, s| { s.dispatch_ui(UiAction::OpenNotebooks) });

    cb!(Notebooks, on_open_notebook, |w, s, index: i32| { s.dispatch_notebooks(NotebooksAction::OpenNotebook(index)) });

    cb!(Notebooks, on_create_notebook, |w, s| { s.dispatch_notebooks(NotebooksAction::CreateNotebook) });

    cb!(Notebooks, on_nb_rename_start, |w, s, index: i32, _display: SharedString| { s.dispatch_notebooks(NotebooksAction::NbRenameStart(index, _display.to_string())) });

    cb!(Modals, on_nb_rename_save, |w, s, name: SharedString| { s.dispatch_modals(ModalsAction::NbRenameSave(name.to_string())) });

    cb!(Ui, on_nb_rename_cancel, |w, s| { s.dispatch_ui(UiAction::NbRenameCancel) });

    cb!(Notebooks, on_nb_archive, |w, s, index: i32, archived: bool| { s.dispatch_notebooks(NotebooksAction::NbArchive(index, archived)) });

    cb!(Home, on_toggle_sender, |w, s, key: SharedString, excluded: bool| { s.dispatch_home(HomeAction::ToggleSender(key.to_string(), excluded)) });

    cb!(Ui, on_notes_load_more, |w, s| { s.dispatch_ui(UiAction::NotesLoadMore) });

    let auto_refresh = slint::Timer::default();
    {
        let st = st.clone();
        let weak = window.as_weak();
        auto_refresh.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_secs(60),
            move || {
                if let Some(w) = weak.upgrade() {
                    // `screen` is read from the mirrored view, so the borrow is
                    // taken first; `try_borrow_mut` skips a tick instead of
                    // panicking if a handler is parked in a nested modal loop.
                    if let Ok(mut s) = st.try_borrow_mut() {
                        s.sync_in(&w);
                        if s.view.ui.screen == Route::Home && s.identity().is_some() {
                            // MUST be the async refresh: slint timers keep
                            // firing while the app is BACKGROUNDED, and a
                            // blocking chain call here parks the main thread
                            // inside a timer callback — iOS's scene-update
                            // watchdog then kills the app (0x8BADF00D, the
                            // builds 3–9 "crashed in the background /
                            // after resuming" reports; root-caused from
                            // device .ips logs 2026-07-19).
                            println!("cb: auto-refresh");
                            s.refresh_async();
                        }
                        s.sync_out(&w);
                    }
                }
            },
        );
    }

    // Apply safe-area insets (iOS status bar / Dynamic Island / home
    // indicator; Android status/nav bars). Applied on the very first
    // event-loop ticks (0/100/250 ms) so the layout is positioned correctly
    // from the first painted frame — no visible "slide down" on cold start —
    // with a couple of quick retries covering the window/insets not being
    // ready at tick 0. Then polled at a slow cadence for rotation. No-op on
    // desktop (returns 0,0). The timer is kept alive for the run's lifetime.
    for delay_ms in [0_u64, 16, 50, 100, 250] {
        let w = window.as_weak();
        let st = st.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(delay_ms), move || {
            if let Some(win) = w.upgrade() {
                // `try_borrow_mut`: a handler parked in a nested modal loop
                // still holds the State; skip this tick rather than panic.
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.sync_in(&win);
                    apply_safe_area(&win, &mut s.view);
                    s.sync_out(&win);
                }
            }
        });
    }
    // Fallback: reveal the UI after a short delay no matter what, so the splash
    // cover can never stick if the inset never reports a value.
    {
        let w = window.as_weak();
        let st = st.clone();
        slint::Timer::single_shot(std::time::Duration::from_millis(700), move || {
            if let Some(win) = w.upgrade() {
                if let Ok(mut s) = st.try_borrow_mut() {
                    s.sync_in(&win);
                    s.view.modals.ready = true;
                    s.sync_out(&win);
                }
            }
        });
    }
    let safe_area_timer = slint::Timer::default();
    {
        let w = window.as_weak();
        let st = st.clone();
        safe_area_timer.start(
            slint::TimerMode::Repeated,
            std::time::Duration::from_millis(500),
            move || {
                if let Some(win) = w.upgrade() {
                    if let Ok(mut s) = st.try_borrow_mut() {
                        s.sync_in(&win);
                        apply_safe_area(&win, &mut s.view);
                        s.sync_out(&win);
                    }
                }
            },
        );
    }

    // iCloud-contacts feature: live cross-device sync while this device is
    // already running (boot-time sync happened above, before the window
    // existed). A no-op registration off Apple platforms, or when the OS
    // has no entitlement/iCloud account (see icloud.rs) — the callback can
    // fire on any thread, so it only ever schedules the real work back onto
    // the UI thread via the same `post` (U5) trampoline every other async
    // result uses — this one just has no payload (re-reads the KV store
    // itself once it runs).
    {
        let weak = window.as_weak();
        icloud::start_observer(move || {
            post_via(&weak, |st| st.apply_icloud_contacts_merge());
        });
    }

    // Boot wrote `view` (pushed here, before the window is shown) and, in
    // the CN_PREVIEW dev path only, Slint directly (after the push); re-read everything so
    // `view` and `pushed` again equal the live state before the first event.
    {
        let mut s = st.borrow_mut();
        s.sync_out(&window);
        // Design-preview harness: `CN_PREVIEW=<screen-name>` boots straight
        // into a funding screen with mock data so the UI can be screenshotted
        // and iterated without wiring or clicking through onboarding.
        // Dev-only. It writes Slint directly, so it runs AFTER boot's own
        // view has been pushed (else that sync would overwrite it) and the
        // resync below then adopts it into `view`/`pushed`.
        // Any name in `graffito_shell::fixture_names()`: a screen or a
        // `modal-<name>`.
        // Gated like APP_KEY: ignored in a release build without ui-test-hooks.
        if let Some(scr) = preview_env() {
            preview::apply_fixture(&window, scr.trim());
        }
        s.resync_from_window(&window);
        s.sync_in(&window);
        s.sync_out(&window);
    }

    window.run().expect("event loop");
    let _ = safe_area_timer;
}

/// Apply `f` to a scratch copy of the live view of the window and diff-push the
/// result: the `State`-less render/preview paths' way to change view-covered
/// properties.
fn edit_view(w: &AppWindow, f: impl FnOnce(&mut graffito_shell::Views)) {
    let mut before = shell_sync::pull_all(w);
    let mut v = before.clone();
    f(&mut v);
    shell_sync::push(w, &mut before, &v);
}

/// Render each screen to `<out_dir>/screen-<name>.png` via the software
/// renderer, with no on-screen window — for headless design iteration.
/// macOS-only.
#[cfg(target_os = "macos")]
fn render_previews(w: u32, h: u32, screens: &[String], out_dir: &str) {
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType, Rgb565Pixel};
    use std::rc::Rc;

    std::fs::create_dir_all(out_dir).expect("create out_dir");

    struct HeadlessPlatform {
        win: Rc<MinimalSoftwareWindow>,
    }
    impl slint::platform::Platform for HeadlessPlatform {
        fn create_window_adapter(
            &self,
        ) -> Result<Rc<dyn slint::platform::WindowAdapter>, slint::PlatformError> {
            Ok(self.win.clone())
        }
    }

    let win = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(HeadlessPlatform { win: win.clone() }))
        .expect("set_platform");
    let app = AppWindow::new().expect("window");
    win.set_size(slint::PhysicalSize::new(w, h));
    // No safe-area pass runs headless — lift the splash cover directly.
    edit_view(&app, |v| v.modals.ready = true);
    // `APP_TYPE_SCALE=1.6 scripts/render-all.sh out` previews every screen
    // at the phone type-scale cap on a Mac (unset = 1.0, the byte-identity
    // baseline).
    app.global::<Metrics>().set_type_scale(platform::type_scale());
    app.global::<Metrics>().set_word_columns(platform::word_columns());

    for name in screens {
        let name = name.as_str();
        preview::apply_fixture(&app, name);
        slint::platform::update_timers_and_animations();
        win.request_redraw();
        let mut buf = vec![Rgb565Pixel(0); (w * h) as usize];
        win.draw_if_needed(|renderer| {
            renderer.render(&mut buf, w as usize);
        });
        // Rgb565 → RGB8.
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for px in &buf {
            let v = px.0;
            let r = ((v >> 11) & 0x1f) as u8;
            let g = ((v >> 5) & 0x3f) as u8;
            let b = (v & 0x1f) as u8;
            rgb.push((r << 3) | (r >> 2));
            rgb.push((g << 2) | (g >> 4));
            rgb.push((b << 3) | (b >> 2));
        }
        let file_stem = if name.starts_with("modal-") { name.to_string() } else { format!("screen-{name}") };
        let path = format!("{out_dir}/{file_stem}.png");
        let file = std::fs::File::create(&path).expect("create png");
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgb).unwrap();
        eprintln!("rendered screen {name} -> {path}");
    }
}



/// Android entry point. NativeActivity (via android-activity, which
/// Slint's backend wraps) calls this instead of `fn main`. There is no
/// `HOME` and no CLI args on Android, so we point the store at the app's
/// private internal storage before handing off to the shared `run()`.
#[cfg(target_os = "android")]
static ANDROID_APP: std::sync::RwLock<Option<slint::android::AndroidApp>> = std::sync::RwLock::new(None);

/// The CURRENT `AndroidApp` handle, stashed by `android_main`, so `platform::
/// safe_area_insets` can read the window insets / content rect (status-bar
/// and nav-bar). A RwLock, not a OnceLock: `android_main` runs AGAIN, with a
/// NEW `AndroidApp`, every time the NativeActivity is recreated (a font-size
/// or other configuration change — `fontScale` is deliberately not in the
/// manifest's `configChanges`), and the old handle's activity reference is
/// dead after that — `getRootWindowInsets` on it is null forever and its
/// content rect reads (0, 0), which is how the header ended up under the
/// status bar after a font-size change (Sal's Pixel, 2026-09-05).
#[cfg(target_os = "android")]
pub(crate) fn android_app() -> Option<slint::android::AndroidApp> {
    ANDROID_APP.read().ok().and_then(|g| g.clone())
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: slint::android::AndroidApp) {
    if let Some(path) = app.internal_data_path() {
        std::env::set_var("APP_DATA_DIR", path);
    }
    // Same values the keystore backend always read (internal data path via
    // APP_DATA_DIR, the Activity from the AndroidApp); registered again on
    // every run because the Activity is recreated with a new AndroidApp.
    graffito_platform::android::set_host(graffito_platform::android::HostHandles {
        activity: app.activity_as_ptr().cast(),
        data_dir: app.internal_data_path().unwrap_or_default(),
    });
    // Keep the CURRENT handle for safe-area insets (see `android_app`);
    // AndroidApp is a cheap clonable handle.
    *ANDROID_APP.write().expect("android app lock") = Some(app.clone());
    // Stash the JavaVM + Activity so the keystore/camera JNI backends can
    // reach them (ndk-context is populated by android-activity at startup;
    // this is a belt-and-suspenders no-op if already set).
    slint::android::init(app).expect("slint android init");
    run();
}

/// U1 flow test addition (`plans/PLAN-graffito-history-scaling.md`): `pending`'s
/// `QUEUE`/`SCAN_LANE` statics are process-global, so any test that spawns a
/// REAL background scan worker (`refresh_async` et al.) and then drains
/// jobs from `QUEUE` itself must serialize against every OTHER test that
/// also posts/drains it directly (the pre-existing FIFO ordering test in
/// `pending`'s own module, and the scan-gate-balance test alongside it) —
/// `cargo test`'s default parallel test threads would otherwise let two
/// such tests interleave posts into the SAME global `Vec`. Only tests that
/// touch those statics need to acquire this; every other test in this
/// binary (the vast majority, deliberately kept network-free — see e.g.
/// `ui_flow_app_notebooks.rs`'s header) never contends for it.
#[cfg(test)]
pub(crate) static QUEUE_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests;
