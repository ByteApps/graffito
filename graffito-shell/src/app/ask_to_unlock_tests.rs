//! Settings → "Ask to unlock": on Android the boot unlock shows the system
//! prompt before it reads the saved key, unless the user turned that off. No
//! front end that did not say it can ask is changed by it. The same through the
//! real bridge is in `graffito-ffi/src/ask_to_unlock_tests.rs`.

use super::boot::{boot_state, BootOptions};
use super::boot_keys::{read_for_boot, unlock_saved, BootAnswer, WorkerFailed, SCRIPTED_BOOT};
use super::*;
use crate::{Route, SettingsAction, TestHost, UiAction};
use std::time::{Duration, Instant};

const WORDS: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";

type Read = Result<Option<Zeroizing<String>>, String>;

fn words() -> Read {
    Ok(Some(Zeroizing::new(WORDS.to_string())))
}

/// The real boot path (no key store, no network) on `config`; `None`: a fresh
/// install.
fn boot_with(config: Option<serde_json::Value>, can_ask: bool) -> State {
    static DIRS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = DIRS.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("graffito-ask-to-unlock-tests-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    if let Some(config) = config {
        std::fs::write(dir.join("config.json"), config.to_string()).unwrap();
    }
    reboot(&dir, can_ask)
}

fn reboot(dir: &std::path::Path, can_ask: bool) -> State {
    boot_state(
        Arc::new(TestHost::new()),
        BootOptions {
            data_dir: Some(dir.to_path_buf()),
            network: Some("regtest".into()),
            can_ask_to_unlock: can_ask,
            ..Default::default()
        },
    )
}

fn saved(st: &State) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(st.data_dir.join("config.json")).unwrap()).unwrap()
}

/// Whether each boot unlock that `run` starts would ask.
fn started(run: impl FnOnce()) -> Vec<bool> {
    SCRIPTED_BOOT.with(|s| *s.borrow_mut() = Some(Vec::new()));
    run();
    SCRIPTED_BOOT.with(|s| s.borrow_mut().take().unwrap())
}

/// Every config a wallet can have been saved with: only a saved `false` is off.
#[test]
fn it_is_on_unless_a_saved_choice_says_off() {
    let old = serde_json::json!({ "network": "regtest", "terms_accepted": true, "auto_unlock": true });
    let with = |v: serde_json::Value| {
        let mut c = old.clone();
        c["ask_to_unlock"] = v;
        Some(c)
    };
    for (config, on) in [
        (None, true),
        (Some(old.clone()), true),
        (with(serde_json::Value::Null), true),
        (with("false".into()), true),
        (with(0.into()), true),
        (with(true.into()), true),
        (with(false.into()), false),
    ] {
        let st = boot_with(config.clone(), true);
        assert_eq!((st.asks_to_unlock(), st.view.settings.ask_to_unlock), (on, on), "{config:?}");
        let ctx = crate::driver::Ctx::stub(true, st.poster.clone());
        assert_eq!(started(|| unlock_saved(&ctx, st.asks_to_unlock())), [on], "{config:?}");
    }
}

/// A front end that cannot ask reads as it always did, whatever is saved, and
/// the switch does nothing there.
#[test]
fn a_front_end_that_cannot_ask_is_unchanged() {
    assert!(!BootOptions::default().can_ask_to_unlock && !crate::Views::default().settings.ask_to_unlock);
    for choice in [None, Some(true), Some(false)] {
        let mut st = boot_with(choice.map(|on| serde_json::json!({ "network": "regtest", "ask_to_unlock": on })), false);
        for tap in [None, Some(true), Some(false)] {
            if let Some(on) = tap {
                st.dispatch_settings(SettingsAction::SetAskToUnlock(on));
            }
            assert!(!st.asks_to_unlock() && !st.view.settings.ask_to_unlock, "{choice:?} {tap:?}");
            assert_eq!((st.ask_to_unlock_saved, st.ask_off), (choice, AskOff::Idle), "{choice:?} {tap:?}");
        }
        // The read without a prompt keeps its second try after an absence.
        put_off_and_return(&mut st, |cell| read_for_boot(cell, false, words));
    }
}

/// Which read is which, by source: the test key store has no prompt that could
/// tell them apart.
#[test]
fn asking_is_the_gated_read_and_not_asking_the_plain_one() {
    let keys = include_str!("boot_keys.rs");
    let body = keys.split("fn read_saved(asks: bool)").nth(1).unwrap().split("\n}\n").next().unwrap();
    assert!(body.contains("true => keychain::load_secret_gated(KEYCHAIN_ACCOUNT, BOOT_REASON),"), "{body}");
    assert!(body.contains("false => keychain::load_secret_protected(KEYCHAIN_ACCOUNT, BOOT_REASON),"), "{body}");
    // Both boot unlocks read through it.
    assert_eq!(keys.matches("read_saved(asks)").count(), 2);
}

/// Welcome with a boot unlock on its way.
fn asked(st: &mut State) -> Arc<AtomicBool> {
    st.view.ui.screen = Route::Onboarding;
    st.begin_boot_saved_key_check();
    Arc::new(AtomicBool::new(true))
}

/// The worker answers while the app is away, and then the app comes back: the
/// boot unlock runs once more, and asks if the setting says so.
fn put_off_and_return(st: &mut State, answer: impl FnOnce(&SeedCell) -> BootAnswer) {
    let alive = asked(st);
    st.keys.material.leave();
    let r = answer(&st.keys.material);
    let away = started(|| st.apply_boot_answer(Ok(r), &alive));
    assert!(away.is_empty(), "not while away");
    assert!(st.view.onboarding.saved_key_present && st.view.ui.status.is_empty(), "the door, and no word of a cancel");
    st.keys.material.come_back();
    let asks = st.asks_to_unlock();
    assert_eq!(started(|| st.unlock_on_return(&alive)), [asks]);
    assert!(st.boot_check_pending);
}

/// Away before the prompt: nothing is asked behind another app, and the return
/// shows the first prompt.
#[test]
fn a_prompt_waits_for_the_app_to_be_on_screen() {
    let mut st = boot_with(None, true);
    put_off_and_return(&mut st, |cell| read_for_boot(cell, true, || panic!("a prompt while away")));
}

/// Started on a locked phone, without asking: the saved key does not open yet,
/// and the return reads it again. The same answer before the app has heard that it
/// is behind the lock screen leaves the door, and the next return reads once. Any
/// other error is no reason to read again.
#[test]
fn a_boot_read_that_the_locked_phone_refused_runs_again_at_the_return() {
    let refused = |cell: &SeedCell, e: &str| read_for_boot(cell, false, || Err(e.to_string()));
    let mut st = boot_with(None, false);
    put_off_and_return(&mut st, |cell| refused(cell, keychain::KEY_LOCKED));

    for (away, e, line) in [(false, keychain::KEY_LOCKED, crate::copy::NOT_UNLOCKED), (true, "busy", crate::copy::SAVED_KEY_UNREAD)] {
        let mut st = boot_with(None, false);
        let alive = asked(&mut st);
        if away {
            st.keys.material.leave();
        }
        let r = refused(&st.keys.material, e);
        assert!(started(|| st.apply_boot_answer(Ok(r), &alive)).is_empty(), "{e}: never in a loop");
        assert!(st.view.onboarding.saved_key_present && !st.view.onboarding.key_lost, "{e}: the door");
        assert_eq!(st.view.ui.status.as_str(), line);
        for again in [e == keychain::KEY_LOCKED, false] {
            st.keys.material.leave();
            assert!(started(|| st.unlock_on_return(&alive)).is_empty(), "{e}: not while away");
            st.keys.material.come_back();
            assert_eq!(started(|| st.unlock_on_return(&alive)).len(), usize::from(again), "{e}");
            assert_eq!(st.view.ui.status.as_str(), if again || e == keychain::KEY_LOCKED { "" } else { line });
        }
    }
}

/// The refusal is handled only after the return, which found nothing owed: it is
/// read again at once, wherever the absence began. Refused again with the app on
/// screen all the time, it waits for the next return, so there is no loop.
#[test]
fn a_refusal_that_the_return_overtook_is_read_again_at_once() {
    let locked = || Err(keychain::KEY_LOCKED.to_string());
    for (what, leaves_at, returns_at) in [
        ("away before the read", 0, 2),
        ("away before the read, back during it", 0, 1),
        ("left during the read", 1, 2),
        ("left and back during the read", 1, 1),
        ("left after the read", 2, 2),
    ] {
        let mut st = boot_with(None, false);
        let alive = asked(&mut st);
        let cell = st.keys.material.clone();
        let step = |at| {
            if at == leaves_at {
                cell.leave();
            }
            if at == returns_at {
                cell.come_back();
            }
        };
        step(0);
        let r = read_for_boot(&cell, false, || {
            step(1);
            locked()
        });
        step(2);
        assert!(started(|| st.unlock_on_return(&alive)).is_empty(), "{what}: the return owes nothing yet");
        assert_eq!(started(|| st.apply_boot_answer(Ok(r), &alive)).len(), 1, "{what}: at once");
        assert!(st.boot_check_pending && st.view.ui.status.is_empty(), "{what}");

        let again = read_for_boot(&cell, false, locked);
        assert!(started(|| st.apply_boot_answer(Ok(again), &alive)).is_empty(), "{what}: not in a loop");
        assert_eq!(st.view.ui.status.as_str(), crate::copy::NOT_UNLOCKED, "{what}");
        cell.leave();
        cell.come_back();
        assert_eq!(started(|| st.unlock_on_return(&alive)).len(), 1, "{what}: the next return");
    }
}

/// The same answer for a wallet that was reset meanwhile, or after a tap on the
/// door that the user cancelled: nothing is read again, whatever the status says.
#[test]
fn a_late_refused_boot_read_owes_nothing() {
    for absence in [false, true] {
        for tapped in [false, true] {
            let mut st = boot_with(None, false);
            let alive = asked(&mut st);
            let r = read_for_boot(&st.keys.material, false, || Err(keychain::KEY_LOCKED.into()));
            match tapped {
                true => st.finish_restore(Err("cancelled".into())),
                false => {
                    st.wallet_gen += 1;
                    st.view.ui.status = crate::copy::NOT_UNLOCKED.into();
                }
            }
            if absence {
                st.keys.material.leave();
                st.keys.material.come_back();
            }
            let what = format!("absence={absence} tapped={tapped}");
            assert!(started(|| st.apply_boot_answer(Ok(r), &alive)).is_empty(), "{what}");
            assert_eq!((st.boot_unlock_owed, st.view.ui.status.as_str()), (None, crate::copy::NOT_UNLOCKED), "{what}");
            assert!(!st.boot_check_pending, "{what}");
        }
    }
}

/// The phone's own PIN screen stops the app. Its answer is kept until the app
/// is back, and the return starts no second prompt, before the answer is
/// handled or after.
#[test]
fn the_prompts_own_stop_drops_nothing_and_asks_nothing_again() {
    let mut st = boot_with(None, true);
    let alive = asked(&mut st);
    let cell = st.keys.material.clone();
    let (stopped, back) = (cell.clone(), cell.clone());
    let returns = std::thread::spawn(move || {
        while !back.is_away() {
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(50));
        back.come_back();
    });
    let r = read_for_boot(&cell, true, move || {
        stopped.leave();
        words()
    });
    returns.join().unwrap();
    assert!(started(|| st.unlock_on_return(&alive)).is_empty(), "the answer is on its way");
    assert!(started(|| st.apply_boot_answer(Ok(r), &alive)).is_empty());
    assert!(st.ident.is_some() && st.has_material(), "the wallet is open");
    assert!(started(|| st.unlock_on_return(&alive)).is_empty());
}

/// Whatever ends a prompt without a key leaves the saved key's door and one
/// line, and no return shows another prompt; a tap on the door does, and works.
#[test]
fn a_prompt_that_gave_no_key_leaves_the_door_and_is_not_repeated() {
    type End = fn(&State) -> Result<BootAnswer, WorkerFailed>;
    let ends: [(&str, End, &str); 4] = [
        ("cancelled, timed out or not shown", |st| Ok(read_for_boot(&st.keys.material, true, || Err("cancelled".into()))), crate::copy::NOT_UNLOCKED),
        ("an error", |st| Ok(read_for_boot(&st.keys.material, true, || Err("busy".into()))), crate::copy::SAVED_KEY_UNREAD),
        ("the worker died", |_| Err(WorkerFailed), crate::copy::SAVED_KEY_UNREAD),
        ("passed, and the app stayed away", |st| {
            let t0 = Instant::now();
            let r = read_for_boot(&st.keys.material, true, || {
                st.keys.material.leave();
                words()
            });
            assert!(t0.elapsed() < Duration::from_secs(20), "it waits a while, not for ever");
            Ok(r)
        }, crate::copy::NOT_UNLOCKED),
    ];
    for (what, end, line) in ends {
        let mut st = boot_with(None, true);
        let alive = asked(&mut st);
        let r = end(&st);
        let prompts = started(|| {
            st.apply_boot_answer(r, &alive);
            for _ in 0..2 {
                st.keys.material.leave();
                st.settle_screens();
                st.keys.material.come_back();
                st.unlock_on_return(&alive);
            }
        });
        assert!(prompts.is_empty(), "{what}");
        assert!(st.ident.is_none() && !st.boot_check_pending && st.view.onboarding.saved_key_present, "{what}: the door");
        assert_eq!(st.view.ui.status, line, "{what}");
        assert!(st.begin_restore_saved_key(), "{what}: the door can be tapped");
        st.finish_restore(words());
        assert!(st.ident.is_some() && st.view.ui.screen == Route::Notebooks, "{what}: and opens the wallet");
    }
}

/// Nothing to open at launch, with the setting on: no prompt. A lost key shows
/// its card and no door; nothing saved shows neither. The gated read is run as
/// Android runs it (`outcome.rs` pins that by source), on its own answers.
#[test]
fn a_launch_with_nothing_to_open_asks_nothing() {
    use graffito_platform::keychain::{classify_load, load_behind_prompt, KeystoreFault};
    for (blob, key, prompts, card, door) in [(true, false, 0, true, false), (false, false, 0, false, false), (true, true, 1, false, true)] {
        let mut st = boot_with(None, true);
        assert!(st.asks_to_unlock());
        let alive = asked(&mut st);
        let shown = std::cell::Cell::new(0);
        let r = read_for_boot(&st.keys.material, true, || {
            load_behind_prompt(
                KEYCHAIN_ACCOUNT,
                || classify_load(blob, key, KeystoreFault::None),
                || {
                    shown.set(shown.get() + 1);
                    Err("cancelled".into())
                },
                || panic!("read without a passed prompt"),
            )
        });
        assert!(started(|| st.apply_boot_answer(Ok(r), &alive)).is_empty());
        let v = &st.view.onboarding;
        assert_eq!((shown.get(), v.key_lost, v.saved_key_present), (prompts, card, door), "blob={blob} key={key}");
        assert!(!st.boot_check_pending && st.ident.is_none());
        assert_eq!(st.view.ui.status.is_empty(), prompts == 0, "{}", st.view.ui.status);
    }
}

/// Off waits for the boot check and for a restore: either can have its own
/// prompt up.
#[test]
fn off_is_refused_while_the_boot_check_or_a_restore_runs() {
    let mut st = boot_with(None, true);
    let alive = asked(&mut st);
    let off = |st: &mut State| {
        st.dispatch_settings(SettingsAction::SetAskToUnlock(false));
        st.ask_off
    };
    assert_eq!(off(&mut st), AskOff::Idle, "the boot check");
    let r = read_for_boot(&st.keys.material, true, || Err("cancelled".into()));
    st.apply_boot_answer(Ok(r), &alive);
    assert!(st.begin_restore_saved_key());
    assert_eq!(off(&mut st), AskOff::Idle, "a restore");
    st.finish_restore(Err("cancelled".into()));
    assert!(st.asks_to_unlock() && st.view.settings.ask_to_unlock);
    assert_eq!(off(&mut st), AskOff::Asked, "nothing else is running");
}

/// Off only once the check is passed; the key store is not part of it.
#[test]
fn it_goes_off_only_after_a_passed_check() {
    let mut st = boot_with(None, true);
    for passed in [false, true] {
        st.dispatch_settings(SettingsAction::SetAskToUnlock(false));
        assert!(st.ask_off == AskOff::Asked && st.asks_to_unlock() && st.view.settings.ask_to_unlock, "still on: {passed}");
        assert!(st.ask_to_unlock_saved.is_none(), "nothing is saved yet: {passed}");
        st.finish_ask_off(passed);
        assert_eq!((st.asks_to_unlock(), st.view.settings.ask_to_unlock), (!passed, !passed));
        assert_eq!(st.view.ui.status, if passed { "" } else { crate::copy::ASK_TO_UNLOCK_KEPT });
    }
    assert_eq!(saved(&st)["ask_to_unlock"], false);
    let mut st = reboot(&st.data_dir.clone(), true);
    assert!(!st.asks_to_unlock(), "off survives a restart");

    // On again: at once, with no check.
    st.dispatch_settings(SettingsAction::SetAskToUnlock(true));
    assert!(st.ask_off == AskOff::Idle && st.view.settings.ask_to_unlock);
    assert_eq!(saved(&st)["ask_to_unlock"], true);

    // A check that is not answered yet does not undo a later "on".
    st.dispatch_settings(SettingsAction::SetAskToUnlock(false));
    st.dispatch_settings(SettingsAction::SetAskToUnlock(true));
    st.dispatch_settings(SettingsAction::SetAskToUnlock(false));
    assert_eq!(st.ask_off, AskOff::Void, "its prompt is still up: no second one");
    st.finish_ask_off(true);
    assert!(st.asks_to_unlock() && st.ask_off == AskOff::Idle);
}

/// Neither way reads the key, by source: the check goes to the host's prompt.
#[test]
fn changing_it_reads_no_key() {
    let settings = include_str!("screens/settings.rs");
    let from = settings.find("pub fn on_set_ask_to_unlock").unwrap();
    let body = &settings[from..from + settings[from..].find("pub fn on_set_spending_enabled").unwrap()];
    assert!(body.contains("boot_keys::confirm_person(") && !body.contains("keychain::"), "{body}");
    let keys = include_str!("boot_keys.rs");
    let check = keys.split("fn confirm_person(").nth(1).unwrap().split("\n}\n").next().unwrap();
    assert!(check.contains("host.authenticate(reason)") && !check.contains("keychain::"), "{check}");
}

/// Never two prompts: not this one over a reveal, nor a reveal over this one.
#[test]
fn it_shares_the_one_prompt_at_a_time() {
    let mut st = boot_with(None, true);
    st.keys.reveal_asked = true;
    st.dispatch_settings(SettingsAction::SetAskToUnlock(false));
    assert_eq!(st.ask_off, AskOff::Idle, "a reveal waits for its prompt");
    st.keys.reveal_asked = false;
    st.dispatch_settings(SettingsAction::SetAskToUnlock(false));
    let ctx = crate::driver::Ctx::stub(true, st.poster.clone());
    st.dispatch_action(SettingsAction::RevealPrivate.into(), &ctx);
    assert!(!st.keys.reveal_asked, "refused while the check is up");
}

/// An unrelated save makes no choice; a reset keeps the one made and its view;
/// and one that cannot be written is not shown as made.
#[test]
fn only_a_choice_is_saved_and_only_a_saved_one_counts() {
    let mut st = boot_with(None, true);
    st.dispatch_settings(SettingsAction::SetChunk("50".into()));
    assert!(saved(&st).get("ask_to_unlock").is_none());
    st.forget_wallet();
    assert!(st.asks_to_unlock() && st.view.settings.ask_to_unlock);

    let dir = std::mem::replace(&mut st.data_dir, "/nonexistent-never-created".into());
    st.dispatch_settings(SettingsAction::SetAskToUnlock(false));
    st.finish_ask_off(true);
    assert!(st.asks_to_unlock() && st.view.settings.ask_to_unlock);
    assert_eq!(st.view.ui.status, crate::copy::ASK_TO_UNLOCK_UNSAVED);
    st.data_dir = dir;
}

// ---- the screen lock comes or goes while the app runs ----------------------------

/// The real dispatch of the native front end.
fn can_ask(st: &mut State, can: bool) {
    let ctx = crate::driver::Ctx::stub(true, st.poster.clone());
    st.dispatch_action(UiAction::SetCanAskToUnlock(can).into(), &ctx);
    st.settle_screens();
}

/// Both ways and whatever is saved: what counts and what Settings shows follow,
/// the saved choice and its file do not.
#[test]
fn a_new_value_counts_at_once_and_is_no_choice() {
    for choice in [None, Some(true), Some(false)] {
        let mut st = boot_with(choice.map(|on| serde_json::json!({ "network": "regtest", "ask_to_unlock": on })), true);
        let file = std::fs::read(st.data_dir.join("config.json")).ok();
        for can in [true, false, false, true, false, true] {
            assert!(started(|| can_ask(&mut st, can)).is_empty(), "it starts no read");
            let on = can && choice != Some(false);
            assert_eq!((st.asks_to_unlock(), st.view.settings.ask_to_unlock), (on, on), "{choice:?} {can}");
            assert_eq!((st.ask_to_unlock_saved, st.ask_off), (choice, AskOff::Idle), "{choice:?} {can}");
        }
        assert!(file == std::fs::read(st.data_dir.join("config.json")).ok(), "{choice:?}: no write");
    }
}

/// The unlock that runs again at the return goes by the value sent before it,
/// also when the shell thread has not come to that action yet.
#[test]
fn the_unlock_at_the_return_goes_by_the_value_sent_before_it() {
    for (before, now) in [(false, true), (true, false)] {
        for handled in [true, false] {
            let mut st = boot_with(None, before);
            let alive = asked(&mut st);
            st.keys.material.leave();
            assert!(started(|| st.apply_boot_answer(Ok(BootAnswer::NotAsked), &alive)).is_empty());
            st.keys.material.note_can_ask(now); // what `Driver::dispatch` does first
            if handled {
                can_ask(&mut st, now);
            }
            st.keys.material.come_back();
            assert_eq!(started(|| st.unlock_on_return(&alive)), [now], "{before} -> {now}, handled: {handled}");
            assert_eq!(st.view.settings.ask_to_unlock, now, "{before} -> {now}, handled: {handled}");
        }
    }
}

/// A prompt that is up keeps its tap and is ended by its own answer only.
#[test]
fn a_prompt_that_is_up_is_not_answered_by_a_new_value() {
    let mut st = boot_with(None, true);
    st.dispatch_settings(SettingsAction::SetAskToUnlock(false));
    assert_eq!(st.ask_off, AskOff::Asked);
    for can in [false, true] {
        can_ask(&mut st, can);
        assert!(st.ask_off == AskOff::Asked && st.prompt_is_up() && st.ask_to_unlock_saved.is_none(), "{can}");
    }
    st.finish_ask_off(false);
    assert!(st.asks_to_unlock() && st.ask_to_unlock_saved.is_none(), "not passed: it stays on");

    // The boot unlock's own prompt.
    let alive = asked(&mut st);
    assert!(started(|| can_ask(&mut st, false)).is_empty());
    assert!(st.boot_check_pending && st.ident.is_none() && !st.has_material(), "still on its way");
    st.apply_boot_answer(Ok(read_for_boot(&st.keys.material, true, || Err("cancelled".into()))), &alive);
    assert!(st.ident.is_none() && st.view.onboarding.saved_key_present, "the door");
}

/// It is no tap: Compose does not look for the quantum key because of it.
#[test]
fn a_new_value_asks_the_key_store_nothing() {
    use super::boot_keys::{ScriptedQuantum, SCRIPTED_QUANTUM};
    let mut st = boot_with(None, true);
    st.activate(WORDS, false).unwrap();
    st.view.ui.screen = Route::Compose;
    assert!(st.wants_quantum_key() && st.keys.pq_look.saved == PqSaved::NotAsked);
    let item = ScriptedQuantum { prompts: false, asked: Vec::new(), item: Ok(None), reads: 0, store_err: None, removed: 0, keeps: false };
    SCRIPTED_QUANTUM.with(|s| *s.borrow_mut() = Some(item));
    let looks = || SCRIPTED_QUANTUM.with(|s| s.borrow().as_ref().map(|q| q.asked.len() + q.reads).unwrap());
    st.keys.material.clear(); // nor is it one that waits for the seed
    can_ask(&mut st, false);
    can_ask(&mut st, true);
    assert!(looks() == 0 && !st.prompt_is_up());
    let ctx = crate::driver::Ctx::stub(true, st.poster.clone());
    st.dispatch_action(UiAction::DiceRoll(1).into(), &ctx);
    assert_eq!(looks(), 1, "a tap does");
    SCRIPTED_QUANTUM.with(|s| *s.borrow_mut() = None);
}
