//! Screen.dice — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
/// Repaint the dice screen: counter, remaining, the LIVE hash, and whether
/// Continue is allowed.
///
/// With the device's randomness mixed in ([`crate::DiceMode::Mixed`]) there is
/// no hash (the key is not made from the rolls alone, so there is nothing to
/// compare), no warning and no minimum: the rolls can only add.
///
/// The hash IS the seed entropy. It is shown on screen deliberately — the
/// user is staring at it, and comparing it to `shasum -a 256` is the entire
/// reason this mode exists — but on screen only. It is never written to a
/// log, not even a prefix. A log has a wider audience than the screen: on
/// Android every build sends stdout to logcat (`graffito-ffi/src/android_log.rs`),
/// and the Slint app's iOS debug builds tee it to a file in the app container. Guarded by
/// `graffito-shell/tests/no_secret_in_logs.rs` and the ffi test
/// `a_dice_create_never_reaches_stdout`.
pub(in crate::app) fn update_dice_ui(&mut self) {
    let s = self;
    use app_core::identity::{dice_face_counts, dice_entropy, dice_min_rolls};
    let rolls: &str = &s.keys.dice_rolls;
    let count = rolls.len();
    let goal = dice_min_rolls(s.new_word_count).unwrap_or(99);
    let mixed = s.view.dice.dice_mode == crate::DiceMode::Mixed;
    let need = if mixed { 0 } else { goal };
    let hex_all = if mixed { String::new() } else { dice_entropy(rolls).map(hex::encode).unwrap_or_default() };
    let (a, b) = hex_all.split_at(hex_all.len().min(32));
    s.view.ui.dice_count = count as i32;
    s.view.dice.dice_needed = need as i32;
    s.view.ui.dice_hash = a.into();
    s.view.dice.dice_hash2 = b.into();

    // Distribution sanity, same spirit as the reference implementations: a
    // face appearing far more than its 1/6 share usually means a loaded die or
    // invented numbers. Only meaningful once there are enough rolls to judge,
    // and it WARNS rather than blocks — an honest 100 rolls really can be
    // lopsided, and refusing would just teach people to fake a nicer-looking
    // sequence.
    let counts = dice_face_counts(rolls);
    let skewed = count >= 20 && counts.iter().any(|&c| c * 10 > count * 3);
    // One line at a time. The pattern comes first: it is the more certain sign,
    // and a long run of one number is often both.
    let (kind, line) = if mixed {
        (crate::DiceWarningKind::None, "")
    } else if app_core::identity::dice_has_pattern(rolls) {
        (crate::DiceWarningKind::Pattern, crate::copy::DICE_PATTERN)
    } else if skewed {
        (crate::DiceWarningKind::OneNumber, crate::copy::DICE_ONE_NUMBER)
    } else {
        (crate::DiceWarningKind::None, "")
    };
    s.view.dice.dice_warning = line.into();
    s.view.dice.dice_warning_kind = kind;
    s.view.dice.dice_ready = count >= need;
    s.view.dice.dice_goal = goal as i32;
    s.view.dice.dice_missing = need.saturating_sub(count) as i32;
}
}

impl State {
/// Drop the rolls, and with them how they were to be used: the next key starts
/// with neither. Clears what is derived from the rolls too (the fingerprint).
pub(in crate::app) fn wipe_dice(&mut self) {
        self.keys.dice_rolls = Zeroizing::new(String::new());
        self.view.dice.dice_mode = crate::DiceMode::DiceOnly;
        self.view.ui.dice_hash = "".into();
        self.view.dice.dice_hash2 = "".into();
    }

/// The "Dice only" switch. The rolls stay.
pub fn on_dice_mode(&mut self, mode: crate::DiceMode) {
        if self.view.ui.screen != Route::Dice {
            return;
        }
        println!("cb: dice-mode {mode:?}");
        self.view.dice.dice_mode = mode;
        self.update_dice_ui();
    }

pub fn on_dice_undo(&mut self) {
        self.keys.dice_rolls.pop();
        self.update_dice_ui();
    }

pub fn on_dice_continue(&mut self) {
        // A tap that comes late (the words are staged, or the user went back)
        // makes no phrase: the rolls may be gone.
        if self.view.ui.screen != Route::Dice {
            println!("cb: dice-continue refused route");
            return;
        }
        // Stages a new phrase, so it is a create: the same guard as the doors.
        // The rolls stay, so the user can continue once they confirm.
        if self.create_refused() {
            return;
        }
        let words = self.new_word_count;
        let rolls = self.keys.dice_rolls.clone();
        let mixed = self.view.dice.dice_mode == crate::DiceMode::Mixed;
        let made = if mixed {
            app_core::identity::mnemonic_from_dice_mixed(&rolls, words)
        } else {
            app_core::identity::mnemonic_from_dice(&rolls, words)
        };
        match made {
            Ok(m) => {
                // Counts only. Never the rolls (they are the seed) and never
                // the hash or any prefix of it: the hash is the seed entropy,
                // shown on screen only and never logged.
                println!("cb: dice-continue rolls={} words={words}", rolls.len());
                // The words screen says "from your dice alone" for the one only.
                self.view.backup_words.seed_from_dice = !mixed;
                self.stage_new_mnemonic(app_core::identity::mnemonic_phrase(&m));
                // Dice only, the rolls ARE the seed, so drop them the moment the mnemonic
                // exists — holding them for the rest of the session would keep
                // a second copy of the secret in memory for no reason. Nothing
                // can navigate back to the dice screen from here (back on the
                // words screen goes to onboarding), so there is nothing to
                // preserve them for.
                self.wipe_dice();
                // The direct-from-Welcome marker has done its job.
                if self.view.ui.return_screen == Route::Onboarding {
                    self.view.ui.return_screen = Route::Home;
                }
            }
            Err(e) => {
                println!("cb: dice-continue err");
                self.view.ui.status = format!("{e}").into();
            }
        }
    }
}
