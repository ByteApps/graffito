//! Screen.entropy-source — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;
use app_core::identity::generate_mnemonic;

impl State {
pub fn on_pick_entropy_source(&mut self, kind: String) {
        // Reached only through `DoorCreate`, which is guarded too; checked
        // again so no create path skips the replace acknowledgement.
        if self.create_refused_or_checking() {
            return;
        }
        self.view.ui.status = "".into();
        let words = self.new_word_count;
        println!("cb: entropy-source {kind} words={words}");
        match kind.as_str() {
            "dice" => {
                // Deliberately does NOT reset the rolls: the back chevron on
                // the dice screen lands here, so wiping on entry meant a
                // mis-tap silently destroyed several minutes of rolling with
                // no warning and no undo. A fresh sequence starts at
                // `door_create` (a genuinely new seed) or via "Start over",
                // which now confirms.
                self.view.backup_words.seed_from_dice = true;
                // Only `DoorCreateDiceMixed` mixes; see `on_door_create_dice`.
                self.view.dice.dice_mode = crate::DiceMode::DiceOnly;
                self.update_dice_ui();
                self.view.ui.screen = Route::Dice;
            }
            _ => match generate_mnemonic(words) {
                Ok(m) => {
                    self.view.backup_words.seed_from_dice = false;
                    self.stage_new_mnemonic(app_core::identity::mnemonic_phrase(&m));
                }
                Err(e) => self.view.ui.status = format!("{e}").into(),
            },
        }
    }
}
