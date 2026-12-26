//! Screen.quiz — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
/// `answer` is borrowed from the action's `Secret` (typed recovery words), and
/// every lowercased copy of an answer word is wiped on drop.
pub fn on_quiz_submit(&mut self, answer: &str) {
        let Some(phrase) = self.keys.pending_mnemonic.clone() else { return };
        let words: Vec<&str> = phrase.split(' ').collect();
        let expect: Vec<&str> = self.quiz_indices.iter().map(|i| words[*i]).collect();
        // Answer format: a client with one field per position joins them with
        // a single "\n" (empty fields kept, so position k is field k). The
        // newline split is used only when it yields exactly the asked number
        // of fields (trailing empty ones dropped); anything else is split on
        // whitespace, so "w1 w2 w3\n" and "w1 w2\nw3" still work.
        let by_field = || -> Option<Vec<Zeroizing<String>>> {
            if !answer.contains('\n') {
                return None;
            }
            let mut v: Vec<Zeroizing<String>> =
                answer.split('\n').map(|x| Zeroizing::new(x.trim().to_lowercase())).collect();
            while v.last().is_some_and(|s| s.is_empty()) {
                v.pop();
            }
            (v.len() == expect.len()).then_some(v)
        };
        let got: Vec<Zeroizing<String>> = by_field().unwrap_or_else(|| {
            answer.split_whitespace().map(|x| Zeroizing::new(x.to_lowercase())).collect()
        });
        let ok = got.len() == expect.len() && got.iter().zip(&expect).all(|(g, e)| g.as_str() == *e);
        let too_many = got.len() > expect.len();
        println!("cb: quiz ok={ok}");
        // Which asked positions were wrong, 1-based; positions only, never the
        // expected words. A short answer marks every position it lacks; extra
        // words (more entries than positions) mark every asked position.
        let wrong: Vec<i32> = self
            .quiz_indices
            .iter()
            .enumerate()
            .filter(|(k, i)| too_many || got.get(*k).map(|g| g.as_str()) != Some(words[**i]))
            .map(|(_, i)| *i as i32 + 1)
            .collect();
        self.view.quiz.quiz_wrong_positions = wrong;
        if !ok {
            self.view.ui.status = "mismatch — check your written words and try again".into();
            return;
        }
        if self.quiz_waits_for_person(answer) {
            return;
        }
        // A freshly created seed is a NEW identity — start at account 0, never
        // inheriting a persisted account from a previous identity (Sal
        // 2026-07-22; config.account survives an identity reset).
        match self.activate_at(0, 0, &phrase, SeedSource::Save) {
            Ok(()) => {
                self.view.quiz.quiz_wrong_positions = Vec::new();
                self.view.quiz.quiz_positions = Vec::new();
                // The salt did its job; it must not seed the next create.
                self.view.backup_words.entropy_salt = "".into();
                self.clear_pending_mnemonic();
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
