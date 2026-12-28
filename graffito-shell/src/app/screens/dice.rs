//! Screen.dice — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
/// Repaint the dice screen: counter, remaining, the LIVE hash, and whether
/// Continue is allowed.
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
    let need = dice_min_rolls(s.new_word_count).unwrap_or(99);
    let hex_all = dice_entropy(rolls).map(hex::encode).unwrap_or_default();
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
    s.view.dice.dice_warning = if skewed { crate::copy::DICE_ONE_NUMBER } else { "" }.into();
    s.view.dice.dice_warning_kind = if skewed { crate::DiceWarningKind::OneNumber } else { crate::DiceWarningKind::None };
    s.view.dice.dice_ready = count >= need;
    s.view.dice.dice_goal = need as i32;
    s.view.dice.dice_missing = need.saturating_sub(count) as i32;
}
}

impl State {
pub fn on_dice_undo(&mut self) {
        self.keys.dice_rolls.pop();
        self.update_dice_ui();
    }

pub fn on_dice_continue(&mut self) {
        // Stages a new phrase, so it is a create: the same guard as the doors.
        // The rolls stay, so the user can continue once they confirm.
        if self.create_refused() {
            return;
        }
        let words = self.new_word_count;
        let rolls = self.keys.dice_rolls.clone();
        match app_core::identity::mnemonic_from_dice(&rolls, words) {
            Ok(m) => {
                // Counts only. Never the rolls (they are the seed) and never
                // the hash or any prefix of it: the hash is the seed entropy,
                // shown on screen only and never logged.
                println!("cb: dice-continue rolls={} words={words}", rolls.len());
                self.stage_new_mnemonic(app_core::identity::mnemonic_phrase(&m));
                // The rolls ARE the seed, so drop them the moment the mnemonic
                // exists — holding them for the rest of the session would keep
                // a second copy of the secret in memory for no reason. Nothing
                // can navigate back to the dice screen from here (back on the
                // words screen goes to onboarding), so there is nothing to
                // preserve them for.
                self.keys.dice_rolls = Zeroizing::new(String::new());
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
