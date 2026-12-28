//! Screen.backup-words — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;
use app_core::identity::generate_mnemonic_with_salt;

impl State {
pub fn on_regenerate_words(&mut self) {
        // Late, after Continue or Back: the quiz is about the words the user
        // wrote down, and nothing else shows a new phrase.
        if self.view.ui.screen != Route::BackupWords {
            println!("cb: regenerate-words refused route");
            return;
        }
        // Mints a new phrase, so it is a create: the same guard as the doors
        // (the quiz would otherwise activate it over a saved wallet with no
        // acknowledgement).
        if self.create_refused() {
            return;
        }
        let count = self
            .keys.pending_mnemonic
            .as_ref()
            .map(|m| m.split(' ').count())
            .unwrap_or(12);
        let salt = Zeroizing::new(self.view.backup_words.entropy_salt.as_str().to_string());
        match generate_mnemonic_with_salt(count, &salt) {
            Ok(m) => {
                // The words are written into one wipe-on-drop string sized
                // for the longest phrase, so it never reallocates (no
                // `Display`, which grows a plain `String` and frees unwiped
                // prefixes), and the `Mnemonic` (bip39's `zeroize` feature:
                // `ZeroizeOnDrop`) wipes its word indices as it is dropped here.
                let words = app_core::identity::mnemonic_phrase(&m);
                drop(m);
                let phrase: &str = words.as_str();
                if crate::app::screens::backup_words::test_hooks_show_words() {
                    println!("cb-test: words={phrase}");
                }
                println!("cb: regenerate-words count={count}");
                set_backup_words(&*self.host, &mut self.view, phrase);
                self.keys.pending_mnemonic = Some(words);
            }
            Err(e) => self.view.ui.status = format!("{e}").into(),
        }
    }

pub fn on_backup_continue(&mut self) {
        let Some(phrase) = self.keys.pending_mnemonic.clone() else { return };
        let count = phrase.split(' ').count();
        let mut idx = [0u8; 3];
        // `idx` is NOT key material — it only selects which 3 of the
        // already-generated words the backup quiz asks the user to
        // retype. A failure here still leaves a valid (if predictable,
        // zeroed) selection, so we log and carry on rather than fail the
        // backup flow or reach for a fallback RNG.
        if getrandom_fill(&mut idx).is_err() {
            println!("cb: backup-quiz entropy err");
        }
        let picks = quiz_picks(idx, count);
        if crate::app::screens::backup_words::test_hooks_show_words() {
            println!("cb-test: quiz={} {} {}", picks[0] + 1, picks[1] + 1, picks[2] + 1);
        }
        self.view.quiz.quiz_prompt = format!(
                "Type words #{}, #{} and #{} (space separated):",
                picks[0] + 1,
                picks[1] + 1,
                picks[2] + 1
            )
            .into();
        self.view.quiz.quiz_positions = picks.iter().map(|i| *i as i32 + 1).collect();
        self.view.quiz.quiz_wrong_positions = Vec::new();
        self.quiz_indices = picks;
        self.view.quiz.quiz_answer = "".into();
        self.view.ui.screen = Route::Quiz;
    }
}

/// UI-automation hook: print the new recovery words (and quiz picks) to
/// stdout so the e2e run can pass the backup quiz. It prints the SEED, so
/// it only exists in debug builds or builds with the `ui-test-hooks`
/// feature; a shipped release build ignores APP_TEST_SHOW_WORDS.
pub fn test_hooks_show_words() -> bool {
    crate::app::test_hooks_enabled() && std::env::var("APP_TEST_SHOW_WORDS").is_ok()
}

/// Three DISTINCT, ascending word positions for the backup quiz from three
/// random bytes. Collisions are resolved by walking forward from the last
/// pick until a free position turns up — the previous loop pushed
/// `(last + 3) % count` unconditionally and dedup'd, which never terminates
/// once that slot is already taken (e.g. picks `[0, 9]` on a 12-word seed
/// keep producing 0): the app's UI thread hung in the quiz step, caught
/// 2026-09-06 when `cargo test --lib` spun for 30 minutes in
/// `create_seed_backup_quiz_lands_on_notebook_list_named_notebook_1`.
/// Total function for every `count >= 3`.
pub fn quiz_picks(idx: [u8; 3], count: usize) -> Vec<usize> {
    let count = count.max(3);
    let mut picks: Vec<usize> = idx.iter().map(|b| (*b as usize) % count).collect();
    picks.sort_unstable();
    picks.dedup();
    while picks.len() < 3 {
        let mut next = (picks.last().copied().unwrap_or(0) + 3) % count;
        while picks.contains(&next) {
            next = (next + 1) % count;
        }
        picks.push(next);
        picks.sort_unstable();
        picks.dedup();
    }
    picks
}

/// The numbered backup-word grid the Copy button puts on the clipboard.
/// COLUMN-MAJOR, `Metrics.word-columns` wide (3 desktop / 2 phone) — it must
/// read in the same order as the `WordGrid` cells on screen, which have run
/// 1..rows down the left column since 2026-09-05. It was row-major until
/// 2026-09-10, so a pasted phrase listed its words in a different order from
/// the one the user was looking at (Sal, iOS pass).
pub fn set_backup_words(host: &dyn crate::Host, v: &mut crate::Views, phrase: &str) {
    v.ui.backup_words = word_grid(host, phrase).into();
    v.ui.backup_word_list = phrase.split(' ').filter(|s| !s.is_empty()).map(String::from).collect::<crate::SecretList>();
}

pub fn word_grid(host: &dyn crate::Host, phrase: &str) -> zeroize::Zeroizing<String> {
    word_grid_cols(phrase, grid_columns(host.word_columns()))
}

/// Columns a host may ask for, as the range the Slint host returns (2 on
/// phones, 3 on desktop); anything else, 0 and negatives included, is clamped.
pub fn grid_columns(raw: i32) -> usize {
    raw.clamp(2, 3) as usize
}

/// Most bytes [`word_grid_cols`] writes for a phrase of up to 24 BIP-39
/// words: per cell a 2-wide number, ". ", the word padded to the widest pad
/// (9, the desktop look; no English BIP-39 word is longer than 8 letters),
/// and one separator (a space, or the row's newline).
pub const WORD_GRID_CAPACITY: usize = 24 * (2 + 2 + 9 + 1);

/// The numbered grid in one wipe-on-drop buffer allocated once at
/// [`WORD_GRID_CAPACITY`] and written in place with `write!`: a growing
/// `String` frees an unwiped prefix of the phrase on every reallocation, and
/// every `format!` temporary would free one word unwiped.
pub fn word_grid_cols(phrase: &str, cols: usize) -> zeroize::Zeroizing<String> {
    use std::fmt::Write as _;
    let cols = cols.max(1);
    // Longest BIP-39 word is 8 chars; the wider pad is the desktop look.
    let pad = if cols == 2 { 8 } else { 9 };
    let words: Vec<&str> = phrase.split(' ').filter(|s| !s.is_empty()).collect();
    let rows = words.len().div_ceil(cols);
    let mut out = zeroize::Zeroizing::new(String::with_capacity(WORD_GRID_CAPACITY));
    for r in 0..rows {
        for c in 0..cols {
            // Same cell index the WordGrid component computes.
            let i = c * rows + r;
            if i >= words.len() {
                continue;
            }
            let last_in_row = c == cols - 1 || i + rows >= words.len();
            // No padding on the last cell of a row: trailing spaces are
            // invisible here and ugly wherever the phrase is pasted.
            // Writing into a `String` cannot fail.
            let _ = if last_in_row {
                writeln!(out, "{:>2}. {}", i + 1, words[i])
            } else {
                write!(out, "{:>2}. {:<pad$} ", i + 1, words[i], pad = pad)
            };
        }
    }
    out
}

#[cfg(test)]
mod grid_tests {
    use super::*;

    #[test]
    fn host_column_counts_are_clamped_to_what_slint_can_return() {
        assert_eq!(grid_columns(0), 2);
        assert_eq!(grid_columns(-1), 2);
        assert_eq!(grid_columns(99), 3);
        assert_eq!(grid_columns(2), 2);
        assert_eq!(grid_columns(3), 3);
    }

    #[test]
    fn the_grid_itself_survives_zero_columns() {
        let g = word_grid_cols("one two three four", 0);
        assert!(g.contains("one") && g.contains("four"));
    }

    /// The formatter before it moved into a pre-sized buffer, kept verbatim
    /// as the reference for the output.
    fn old_word_grid_cols(phrase: &str, cols: usize) -> String {
        let cols = cols.max(1);
        let pad = if cols == 2 { 8 } else { 9 };
        let words: Vec<&str> = phrase.split(' ').filter(|s| !s.is_empty()).collect();
        let rows = words.len().div_ceil(cols);
        let mut out = String::new();
        for r in 0..rows {
            for c in 0..cols {
                let i = c * rows + r;
                if i >= words.len() {
                    continue;
                }
                let last_in_row = c == cols - 1 || i + rows >= words.len();
                if last_in_row {
                    out.push_str(&format!("{:>2}. {}\n", i + 1, words[i]));
                } else {
                    out.push_str(&format!("{:>2}. {:<pad$} ", i + 1, words[i], pad = pad));
                }
            }
        }
        out
    }

    /// The grid fills its one buffer without reallocating (a reallocation
    /// frees an unwiped prefix of the phrase) and writes exactly what the old
    /// `format!` builder did, for 12 and 24 words at 2 and 3 columns.
    #[test]
    fn word_grid_matches_old_output_without_reallocating() {
        let want_cap = String::with_capacity(WORD_GRID_CAPACITY).capacity();
        let mut phrases: Vec<zeroize::Zeroizing<String>> = Vec::new();
        for words in [12usize, 24] {
            // Worst case: every word 8 letters, the longest on the list.
            phrases.push(zeroize::Zeroizing::new(vec!["abstract"; words].join(" ")));
            for _ in 0..8 {
                let m = app_core::identity::generate_mnemonic(words).unwrap();
                phrases.push(app_core::identity::mnemonic_phrase(&m));
            }
        }
        let ones = bip39::Mnemonic::from_entropy(&[0xffu8; 32]).unwrap();
        phrases.push(app_core::identity::mnemonic_phrase(&ones));
        for p in &phrases {
            for cols in [2usize, 3] {
                let got = word_grid_cols(p, cols);
                assert_eq!(got.as_str(), old_word_grid_cols(p, cols), "{cols} cols");
                assert_eq!(got.capacity(), want_cap, "the grid buffer was reallocated ({cols} cols)");
            }
        }
        let longest = bip39::Language::English.word_list().iter().map(|w| w.len()).max();
        assert_eq!(longest, Some(8));
    }
}
