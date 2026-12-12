//! Screen.quiz — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
pub fn on_quiz_submit(&mut self, answer: String) {
        let Some(phrase) = self.pending_mnemonic.clone() else { return };
        let words: Vec<&str> = phrase.split(' ').collect();
        let expect: Vec<&str> = self.quiz_indices.iter().map(|i| words[*i]).collect();
        let got: Vec<String> =
            answer.split_whitespace().map(|x| x.to_lowercase()).collect();
        let ok = got == expect;
        println!("cb: quiz ok={ok}");
        // Which asked positions were wrong, 1-based; positions only, never the
        // expected words. A short answer marks every position it lacks.
        let wrong: Vec<i32> = self
            .quiz_indices
            .iter()
            .enumerate()
            .filter(|(k, i)| got.get(*k).map(|g| g.as_str()) != Some(words[**i]))
            .map(|(_, i)| *i as i32 + 1)
            .collect();
        self.view.quiz.quiz_wrong_positions = wrong;
        if !ok {
            self.view.ui.status = "mismatch — check your written words and try again".into();
            return;
        }
        // A freshly created seed is a NEW identity — start at account 0, never
        // inheriting a persisted account from a previous identity (Sal
        // 2026-07-22; config.account survives an identity reset).
        self.account = 0;
        self.nb_index = 0;
        match self.activate(&phrase, true) {
            Ok(()) => {
                self.view.quiz.quiz_wrong_positions = Vec::new();
                self.view.quiz.quiz_positions = Vec::new();
                self.pending_mnemonic = None;
                self.view.ui.status = "".into();
                // Onboarding unification (Sal 2026-07-21, superseding the
                // 2026-07-11 empty-list rule): creating a seed behaves
                // exactly like importing one — the account's notebook 0
                // (the FIRST receive address) is created, auto-named
                // "Notebook 1", and the notebook LIST opens. More
                // notebooks are added from the list later; unwanted ones
                // archive.
                self.ensure_first_onboarded_notebook();
                self.update_notebook_list();
                self.view.ui.screen = Route::Notebooks;
                self.refresh_async();
                self.spending_refresh_async(); // CHANGE 5
            }
            Err(e) => self.view.ui.status = e.to_string().into(),
        }
    }
}
