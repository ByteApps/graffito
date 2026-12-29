//! Screen.import-key — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

/// The plain-language failure for text that is not importable. Never echoes
/// the text and never says which word is wrong (the old text did, by index).
pub(crate) const PHRASE_INVALID: &str = "This isn't a valid recovery phrase. Check each word for typos.";
pub(crate) const KEY_INVALID: &str = "This isn't a valid key.";

fn plain_import_error(e: &app_core::Error, text: &str) -> String {
    use app_core::Error as E;
    match e {
        E::MnemonicWordCount(_) | E::Mnemonic(_) => PHRASE_INVALID.into(),
        _ if text.split_whitespace().nth(1).is_some() => PHRASE_INVALID.into(),
        _ => KEY_INVALID.into(),
    }
}

/// Longest text the import line classifies at all (characters); longer is
/// `Invalid` before any per-word work. An account descriptor with key
/// origins stays far below it.
pub const IMPORT_MAX_CHARS: usize = 4096;
/// Most words a recovery phrase can have.
const PHRASE_MAX_WORDS: usize = 24;
/// What `Incomplete` says while the text could still become a key or a
/// phrase but has no finished word to count yet.
pub const KEEP_TYPING: &str = "Keep typing…";

/// `t` lowercased as `str::to_lowercase` does it (but for the final sigma,
/// which no key or word has), in a wipe-on-drop buffer allocated once at its
/// final size: a lowercase form can be longer than the letter, and
/// `to_lowercase` would then grow a plain `String` and free an unwiped part.
/// Not `to_ascii_lowercase`: the parser's own lowercasing is Unicode, so a
/// Kelvin sign counts as a `k` here too.
fn lowercased(t: &str) -> Zeroizing<String> {
    let cap = t.chars().flat_map(char::to_lowercase).map(char::len_utf8).sum();
    let mut out = Zeroizing::new(String::with_capacity(cap));
    out.extend(t.chars().flat_map(char::to_lowercase));
    out
}

/// What the import line says about text that did not parse yet, when it is
/// not wrong, only unfinished: `Some(text)` for `ImportFeedbackKind::
/// Incomplete`, `None` for `Invalid`. Rules, simplest first; it never shows a
/// count of 0 and never echoes a word:
/// - over [`IMPORT_MAX_CHARS`] characters or more than 24 words: `None`,
///   decided before any per-word lookup;
/// - several tokens: every token but the last must be a finished BIP-39 word
///   and the last a word or the start of one; the count N is the finished
///   words ("N of 12 words" for N < 12, 18 for 12 <= N < 18, 24 for
///   18 <= N < 24; a finished 12, 18 or 24 is the parser's job, so `None`);
/// - ONE token: a finished word of at least 3 letters is "1 of 12 words"; a
///   key in progress (an xprv/tprv/xpub/tpub shorter than a full key, an
///   unfinished `tr(`/`[` descriptor, hex shorter than 64 characters, a WIF
///   start) or a letters-only start of a word is [`KEEP_TYPING`]; anything
///   else is `None`.
pub(in crate::app) fn phrase_progress(text: &str) -> Option<String> {
    if text.len() > IMPORT_MAX_CHARS {
        return None;
    }
    let lang = bip39::Language::English;
    let mut tokens = text.split_whitespace();
    // The typed words are key material: each lowercased copy wipes on drop.
    let mut words: Vec<Zeroizing<String>> = Vec::new();
    for t in &mut tokens {
        if words.len() == PHRASE_MAX_WORDS {
            return None;
        }
        words.push(lowercased(t));
    }
    let (last, head) = words.split_last()?;
    let finished_word = |w: &str| lang.find_word(w).is_some();
    if head.is_empty() {
        let l = last.as_str();
        if l.len() >= 3 && l.chars().all(|c| c.is_ascii_alphabetic()) && finished_word(last) {
            return Some("1 of 12 words".into());
        }
        let key_start = ((l.starts_with("xprv") || l.starts_with("tprv") || l.starts_with("xpub") || l.starts_with("tpub")) && l.len() < 111)
            || ((l.starts_with("tr(") || l.starts_with('[')) && !l.ends_with(')'))
            || (l.chars().all(|c| c.is_ascii_hexdigit()) && l.len() < 64)
            || (l.len() < 51 && l.starts_with(['5', 'k', 'l', 'c', '9']) && l.chars().all(|c| c.is_ascii_alphanumeric()));
        let word_start = l.chars().all(|c| c.is_ascii_alphabetic()) && lang.words_by_prefix_iter(l).next().is_some();
        return (key_start || word_start).then(|| KEEP_TYPING.to_string());
    }
    if !head.iter().all(|w| finished_word(w)) {
        return None;
    }
    let matches: Vec<&str> = lang.words_by_prefix_iter(last).collect();
    if matches.is_empty() || !last.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let complete_last = matches.contains(&last.as_str());
    let finished = if complete_last { words.len() } else { words.len() - 1 };
    let target = match finished {
        n if n < 12 => 12,
        n if n < 18 => 18,
        n if n < 24 => 24,
        _ => return None,
    };
    if complete_last && matches!(finished, 12 | 18 | 24) {
        return None;
    }
    Some(format!("{finished} of {target} words"))
}

/// At most this many autocomplete words are offered.
pub(crate) const IMPORT_SUGGESTION_MAX: usize = 6;

/// BIP-39 English words completing the last whitespace-separated token of
/// `text`: empty unless that token is at least two ASCII letters, and empty
/// when it is already the one word it could complete to. Every element is a
/// word from the list verbatim (lowercase letters only), at most
/// `IMPORT_SUGGESTION_MAX` of them.
pub(crate) fn import_suggestion_words(text: &str) -> Vec<&'static str> {
    let last = text.split_whitespace().last().unwrap_or("");
    if last.len() < 2 || !last.chars().all(|c| c.is_ascii_alphabetic()) {
        return Vec::new();
    }
    let prefix = Zeroizing::new(last.to_ascii_lowercase());
    let matches: Vec<&str> = bip39::Language::English.words_by_prefix_iter(&prefix).collect();
    if matches.len() > 1 || (matches.len() == 1 && matches[0] != last) {
        matches.iter().take(IMPORT_SUGGESTION_MAX).copied().collect()
    } else {
        Vec::new()
    }
}

/// Eight whole words of the BIP-39 list and nothing else: what the check
/// words of a contact card (`short_code_words` in notes-core) look like, and
/// never a recovery phrase, which has 12, 18 or 24.
fn is_check_words(text: &str) -> bool {
    text.len() <= IMPORT_MAX_CHARS
        && text.split_whitespace().take(9).count() == 8
        && text.split_whitespace().all(|w| bip39::Language::English.find_word(&lowercased(w)).is_some())
}

impl State {
/// `text` is the typed key or phrase, borrowed from its wipe-on-drop holder
/// (the action's `Secret`); this handler makes no plain copy of it.
pub fn on_import_changed(&mut self, text: &str) {
        let arrived = std::mem::take(&mut self.import_arrived);
        self.view.import_key.import_notice = "".into();
        self.import_text_changed(text); // may say that a waiting Confirm was given up
        let t = text.trim();
        if t.is_empty() {
            self.view.import_key.import_feedback = "".into();
            self.view.import_key.import_suggestions = "".into();
            self.view.import_key.import_suggestion_words = Default::default();
            self.view.import_key.import_feedback_ok = false;
            self.view.import_key.import_ready = false;
            self.view.import_key.import_feedback_kind = crate::ImportFeedbackKind::Empty;
            return;
        }
        if t.len() > IMPORT_MAX_CHARS {
            // Far longer than any key or phrase: no parsing, no per-word work.
            let msg = KEY_INVALID.to_string();
            self.view.import_key.import_suggestions = "".into();
            self.view.import_key.import_suggestion_words = Default::default();
            self.view.import_key.import_ready = false;
            self.view.import_key.import_feedback_ok = false;
            self.view.import_key.import_feedback_kind = crate::ImportFeedbackKind::Invalid(msg.clone());
            self.view.import_key.import_feedback = msg.into();
            return;
        }
        // Word autocomplete for the mnemonic path: the structured word list
        // for native chips, and the Slint app's display line built from it.
        let words = import_suggestion_words(t);
        let sugg = if words.is_empty() { String::new() } else { format!("… {}", words.join(" · ")) };
        self.view.import_key.import_suggestions = sugg.into();
        self.view.import_key.import_suggestion_words = words.into_iter().map(String::from).collect();
        // A root key (phrase or master xprv) opens account 0 and lands on the
        // notebook list, never an account picker.
        let parsed = parse_key_material(t, self.network);
        let (fb, ok) = match &parsed {
            Ok(m) if is_hierarchical(t, self.network) => {
                // The phrase says what it is in the user's words ("12-word
                // recovery phrase"), never the internal kind name.
                let what = match m {
                    app_core::identity::KeyMaterial::Mnemonic(_) => format!("{} ·", import_label(m, t)),
                    _ => m.kind().to_string(),
                };
                (format!("{what} OK — opens your notebooks"), true)
            }
            Ok(m) => match realize(m, self.network, 0, 0) {
                Ok(p) => {
                    let a = &p.address;
                    let label = if m.is_watch() {
                        "account xpub OK — watch-only: public notes and balance, no signing"
                    } else {
                        "OK"
                    };
                    let kind_prefix = if m.is_watch() { String::new() } else { format!("{} ", m.kind()) };
                    (format!("{kind_prefix}{label} · {}…{}", &a[..12.min(a.len())], &a[a.len().saturating_sub(6)..]), true)
                }
                Err(e) => (plain_import_error(&e, t), false),
            },
            Err(e) => (plain_import_error(e, t), false),
        };
        // Structured twin of the text: the human label comes from the parsed
        // material; a failure is Incomplete (a phrase still being typed) or
        // Invalid, whose message is the text itself.
        let kind = match parsed {
            Ok(m) if ok => crate::ImportFeedbackKind::Valid(import_label(&m, t)),
            Err(_) => match phrase_progress(t) {
                Some(label) => crate::ImportFeedbackKind::Incomplete(label),
                None => crate::ImportFeedbackKind::Invalid(fb.clone()),
            },
            _ => crate::ImportFeedbackKind::Invalid(fb.clone()),
        };
        let fb = match &kind {
            crate::ImportFeedbackKind::Incomplete(label) => label.clone(),
            _ => fb,
        };
        self.view.import_key.import_ready = ok;
        if ok {
            self.import_names_key(t);
        }
        self.view.import_key.import_feedback_kind = kind;
        self.view.import_key.import_feedback_ok = ok;
        self.view.import_key.import_feedback = fb.into();
        if arrived {
            self.hint_at_check_words(t);
        }
    }

/// The field lost the focus or its keyboard: nobody is typing in it now.
pub fn on_import_field_left(&mut self) {
        // Before the copy of the text: only the new notebooks have the hint.
        if !self.keys.nbk.is_on() {
            return;
        }
        if self.view.ui.screen == Route::ImportKey {
            let text = self.view.import_key.import_text.clone();
            self.hint_at_check_words(text.as_str());
        }
    }

/// Says of eight words that they look like a card's, in the place of "8 of 12
/// words". Not while someone types: a phrase has eight words on its way to
/// twelve. The next `on_import_changed` replaces it.
fn hint_at_check_words(&mut self, text: &str) {
        if self.keys.nbk.is_on() && is_check_words(text) {
            let hint = crate::copy::notebooks_cards::IMPORT_HAS_CHECK_WORDS;
            self.view.import_key.import_feedback_kind = crate::ImportFeedbackKind::Invalid(hint.into());
            self.view.import_key.import_feedback = hint.into();
        }
    }

/// Show a failure that leaves the import text unchanged (clipboard empty,
/// file unreadable) as `import_notice`.
fn import_invalid(&mut self, msg: String) {
        // The text in the field is unchanged, so what it says about itself
        // (ready, feedback) is too; the failure is the screen's notice line.
        self.view.import_key.import_notice = msg;
    }

/// `text` is borrowed from its wipe-on-drop holder, as in `on_import_changed`.
/// Every way of importing ends here: typed, pasted, a file and a scan only fill
/// the field.
pub fn on_import_confirm(&mut self, text: &str) {
        self.confirm_import(text, false);
    }

/// `phrase_ok`: the question about this phrase has been answered with yes.
pub(in crate::app) fn confirm_import(&mut self, text: &str, phrase_ok: bool) {
        self.close_import_question();
        // Sal 2026-07-22: a SEED (hierarchical: mnemonic/xprv) no longer
        // branches into the account picker — it activates account 0 directly,
        // auto-creates its first notebook, and lands on the notebook LIST.
        // Single-key imports (WIF/hex) are unchanged: activate() adds their one
        // intrinsic notebook and they land on its home.
        let parsed = parse_key_material(text.trim(), self.network);
        if let Err(e) = &parsed {
            // Text that does not parse gets the same plain message as the
            // live line. The parser's own error text said which word was
            // wrong ("unknown word (word 3)") and passes on upstream xprv,
            // WIF and hex error text nobody has vetted, so it never reaches
            // the view or the log.
            println!("cb: import err=invalid");
            let msg = plain_import_error(e, text.trim());
            // An earlier valid text may have set it; this text is not importable.
            self.view.import_key.import_ready = false;
            self.view.import_key.import_feedback_ok = false;
            self.view.import_key.import_feedback_kind = crate::ImportFeedbackKind::Invalid(msg.clone());
            self.view.import_key.import_feedback = msg;
            return;
        }
        self.import_names_key(text.trim());
        let hierarchical = is_hierarchical(text.trim(), self.network);
        let concern = parsed.as_ref().ok().and_then(app_core::phrase_check::phrase_concern);
        drop(parsed);
        if self.phrase_is_asked_about(text.trim(), concern, phrase_ok) {
            return;
        }
        if self.import_waits_for_person(text.trim(), phrase_ok) {
            return;
        }
        match self.activate_at(0, 0, text.trim(), SeedSource::Save) {
            Ok(()) => {
                println!("cb: import ok");
                // A different key is live: a phrase staged on a create door
                // must not outlive it.
                self.clear_pending_mnemonic();
                self.view.import_key.import_text = "".into();
                self.view.import_key.import_suggestions = "".into();
                self.view.import_key.import_suggestion_words = Default::default();
                self.view.import_key.import_ready = false;
                self.view.import_key.import_feedback_kind = crate::ImportFeedbackKind::Empty;
                if hierarchical {
                    self.ensure_first_onboarded_notebook();
                    self.update_notebook_list();
                    self.view.ui.screen = Route::Notebooks;
                    self.refresh_async();
                    self.spending_refresh_async();
                } else {
                    self.view.ui.screen = Route::Home;
                    self.update_home();
                    self.refresh_async();
                }
            }
            Err(e) => {
                // A fixed token: the error's text stays in the view only.
                println!("cb: import err=activate");
                self.import_failed();
                // Not `import_invalid`: the text itself parsed, so a retry
                // (a keychain hiccup) must stay possible.
                self.view.import_key.import_feedback_ok = false;
                self.view.import_key.import_feedback_kind =
                    crate::ImportFeedbackKind::Invalid(e.to_string());
                self.view.import_key.import_feedback = e.to_string().into();
            }
        }
    }

pub fn on_paste_import(&mut self) {
        self.close_import_question();
        match self.host.clipboard_text() {
            Some(text) => {
                self.view.import_key.import_notice = "".into();
                // The view is pushed when this handler returns; the deferred
                // invoke then runs against the pushed text.
                self.view.import_key.import_text = text.as_str().into();
                self.import_arrived = true;
                self.effects.push(crate::Effect::Invoke(
                    crate::ImportKeyAction::ImportChanged(crate::Secret::from(text.as_str())).into(),
                ));
            }
            None => {
                self.import_invalid(crate::copy::IMPORT_CLIPBOARD_EMPTY.into());
            }
        }
    }

pub fn on_import_file(&mut self) {
        self.close_import_question();
        // The file is a key: it moves as a secret.
        let picked = self
            .host
            .pick_file(&[], true)
            .and_then(|f| f.map(|f| f.into_text()).transpose());
        if let Some(read) = picked.transpose() {
            match read {
                Ok(text) => {
                    self.view.import_key.import_notice = "".into();
                    println!("cb: import-file");
                    self.view.import_key.import_text = text.trim().into();
                    // Deferred like the paste path: `import-changed` is
                    // itself a State-borrowing handler, so invoking it from
                    // inside this one would re-borrow State and panic.
                    self.effects.push(crate::Effect::Invoke(
                        crate::ImportKeyAction::ImportChanged(crate::Secret::from(text.trim())).into(),
                    ));
                }
                Err(_) => {
                    self.import_invalid(crate::copy::IMPORT_FILE_UNREADABLE.into());
                }
            }
        }
    }
}

/// The human label of valid import material ("12-word recovery phrase").
pub(in crate::app) fn import_label(m: &app_core::identity::KeyMaterial, _text: &str) -> String {
    use app_core::identity::KeyMaterial as K;
    match m {
        K::Mnemonic(m) => format!("{}-word recovery phrase", m.word_count()),
        K::Xprv(_) => "Private key (xprv)".into(),
        K::Wif(_) => "Private key (WIF)".into(),
        K::Hex(_) => "Private key (hex)".into(),
        K::Xpub(_) => "Account public key (watch-only)".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every character lowercases as `str::to_lowercase` does it, and a text
    /// whose lowercase form is longer never regrows its buffer.
    #[test]
    fn lowercased_matches_std_in_one_allocation() {
        for c in (0..=0x10ffffu32).filter_map(char::from_u32) {
            let s = c.to_string();
            assert_eq!(lowercased(&s).as_str(), s.to_lowercase(), "{c:?}");
        }
        for s in ["", "ABANDON", "zoo\u{23a}", &"\u{23a}\u{130}K".repeat(40)] {
            let got = lowercased(s);
            assert_eq!(got.as_str(), s.to_lowercase());
            assert_eq!(got.capacity(), String::with_capacity(got.len()).capacity(), "{s:?}: the buffer was regrown");
        }
    }

    /// The import line's answers for non-ASCII text, as they were with
    /// `str::to_lowercase`; ASCII-only lowercasing changes all but the last.
    #[test]
    fn phrase_progress_lowercases_unicode() {
        assert_eq!(phrase_progress("\u{212a}it").as_deref(), Some("1 of 12 words"));
        assert_eq!(phrase_progress("\u{212a}it aban").as_deref(), Some("1 of 12 words"));
        assert_eq!(phrase_progress("abandon \u{212a}it").as_deref(), Some("2 of 12 words"));
        // 4 + 36 characters: 76 bytes as typed, 112 lowercased, so past the
        // length of a key in progress.
        assert_eq!(phrase_progress(&format!("xprv{}", "\u{23a}".repeat(36))), None);
        assert_eq!(phrase_progress("caf\u{e9} zoo"), None);
    }
}
