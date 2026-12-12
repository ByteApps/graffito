//! Pure tests of the backup-words grid and the quiz picks (moved with the
//! handlers to `graffito-shell`; kept here so the app suite still runs them).

mod word_grid_tests {
    use crate::*;

    /// The clipboard grid reads in the SAME order as the cells on screen:
    /// down the left column first. Row-major here is the bug Sal hit on iOS.
    #[test]
    fn word_grid_is_column_major() {
        let phrase = "one two three four five six seven eight nine ten eleven twelve";
        let three = word_grid_cols(phrase, 3);
        assert_eq!(
            three.lines().next().unwrap().split_whitespace().collect::<Vec<_>>(),
            vec!["1.", "one", "5.", "five", "9.", "nine"]
        );
        assert_eq!(
            three.lines().nth(3).unwrap().split_whitespace().collect::<Vec<_>>(),
            vec!["4.", "four", "8.", "eight", "12.", "twelve"]
        );
        assert_eq!(three.lines().count(), 4);

        let two = word_grid_cols(phrase, 2);
        assert_eq!(
            two.lines().next().unwrap().split_whitespace().collect::<Vec<_>>(),
            vec!["1.", "one", "7.", "seven"]
        );
        assert_eq!(two.lines().count(), 6);
    }

    /// Every number appears exactly once, against its own word, for all three
    /// seed lengths in both column counts.
    #[test]
    fn word_grid_keeps_every_numbered_word() {
        for count in [12usize, 18, 24] {
            let words: Vec<String> = (1..=count).map(|i| format!("w{i}")).collect();
            let phrase = words.join(" ");
            for cols in [2usize, 3] {
                let grid = word_grid_cols(&phrase, cols);
                let cells: Vec<&str> = grid.split_whitespace().collect();
                assert_eq!(cells.len(), count * 2, "{count} words, {cols} cols");
                for (n, pair) in cells.chunks(2).enumerate() {
                    let i: usize = pair[0].trim_end_matches('.').parse().unwrap();
                    assert_eq!(pair[1], format!("w{i}"), "cell {n} mislabelled");
                }
                assert_eq!(grid.lines().count(), count / cols);
            }
        }
    }
}

mod quiz_pick_tests {
    use crate::*;

    /// The exact shape that hung the old loop: two picks where `last + 3`
    /// wraps onto an existing one.
    #[test]
    fn quiz_picks_terminates_on_the_wrapping_collision() {
        assert_eq!(quiz_picks([9, 9, 9], 12), vec![0, 1, 9]);
        assert_eq!(quiz_picks([0, 9, 9], 12), vec![0, 1, 9]);
    }

    /// Exhaustive over every residue triple for the three seed lengths:
    /// always three distinct ascending positions inside the phrase.
    #[test]
    fn quiz_picks_are_three_distinct_in_range_positions_for_every_input() {
        for count in [12usize, 18, 24] {
            for a in 0..count {
                for b in 0..count {
                    for c in 0..count {
                        let p = quiz_picks([a as u8, b as u8, c as u8], count);
                        assert_eq!(p.len(), 3, "{count} {a} {b} {c}: {p:?}");
                        assert!(p[0] < p[1] && p[1] < p[2], "{count} {a} {b} {c}: {p:?}");
                        assert!(p[2] < count, "{count} {a} {b} {c}: {p:?}");
                    }
                }
            }
        }
    }

    /// Distinct random bytes are used as-is (the common case is untouched).
    #[test]
    fn quiz_picks_keeps_three_distinct_draws() {
        assert_eq!(quiz_picks([5, 2, 11], 12), vec![2, 5, 11]);
        assert_eq!(quiz_picks([200, 13, 77], 24), vec![5, 8, 13]);
    }
}
