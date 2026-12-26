//! "Still saved, and the same text", for a phone that is locked: the key store
//! then refuses to open the item, and [`KEY_LOCKED`] alone says nothing about
//! it. It counts only with a proof this process has from before: a store or a
//! load that had both the sealed file and its text.
//!
//! | after [`KEY_LOCKED`] | answer |
//! |---|---|
//! | no proof, or a store, a delete or a failed open since the check began | the error (keep) |
//! | the phone does not say that it is locked: the refusal has another reason | the error (keep), also from then on: the proof is gone until the item was opened again |
//! | the file is not byte for byte the proven one, or cannot be read | the error (keep) |
//! | the key is not positively there | the error (keep) |
//! | all of it holds | the caller compares its text with the proven one |
//!
//! Every other answer of the key store is passed on as it is. Platform-independent
//! like `outcome`, so that host tests run the decision; only Android has proofs.
//!
//! In memory only, and never the text: the sealed file as it is on disk, and a
//! [`TextMark`].

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::outcome::{account_class, LoadOutcome, KEY_LOCKED};

/// Tells whether a text is the one it was made from: SHA-256 over a random key
/// of its own and the text (outer whitespace aside). No `Debug`, and it is never
/// written anywhere.
///
/// It gives nothing away to whoever reads this memory: all it can do is confirm
/// a guess of the whole text, which is a private key or a phrase, and the public
/// key of that is in memory too and confirms the same guess. A text that could
/// be guessed, the node's password, never gets one ([`Proofs::proven`]).
#[derive(Clone)]
pub struct TextMark {
    key: [u8; 32],
    hash: [u8; 32],
}

impl TextMark {
    /// `None` without randomness.
    fn of(text: &str) -> Option<TextMark> {
        let mut key = [0u8; 32];
        getrandom::getrandom(&mut key).ok()?;
        Some(TextMark { key, hash: Self::hash(&key, text.trim()) })
    }

    pub fn is_of(&self, text: &str) -> bool {
        self.hash == Self::hash(&self.key, text.trim())
    }

    /// The key, the length, the text, and zeros up to whole blocks, in a buffer
    /// that is wiped. What the hasher itself leaves in memory is not known.
    fn hash(key: &[u8; 32], text: &str) -> [u8; 32] {
        let len = (key.len() + 8 + text.len()).next_multiple_of(64);
        let mut buf = Zeroizing::new(Vec::with_capacity(len));
        buf.extend_from_slice(key);
        buf.extend_from_slice(&(text.len() as u64).to_be_bytes());
        buf.extend_from_slice(text.as_bytes());
        buf.resize(len, 0);
        Sha256::digest(&*buf).into()
    }
}

/// What the key store says the saved item is, for the caller to compare with
/// the text it holds.
#[derive(Clone, Copy)]
pub enum SavedItem<'a> {
    /// The text, just opened.
    Opened(&'a str),
    /// It cannot be opened while the phone is locked, but it is the one that was
    /// opened or sealed before.
    Proven(&'a TextMark),
}

impl SavedItem<'_> {
    pub fn is(&self, text: &str) -> bool {
        match self {
            SavedItem::Opened(saved) => saved.trim() == text.trim(),
            SavedItem::Proven(mark) => mark.is_of(text),
        }
    }
}

struct Proof {
    /// The file: IV and ciphertext. A fresh IV each time, so two stores never
    /// give the same one.
    blob: Vec<u8>,
    mark: TextMark,
}

struct Entry {
    /// Goes up whenever what was known stops counting, so that a load or a check
    /// from before that decides nothing.
    turn: u64,
    proof: Option<Proof>,
}

/// The proofs of this process, one per account.
pub struct Proofs(Mutex<BTreeMap<String, Entry>>);

impl Proofs {
    pub const fn new() -> Self {
        Proofs(Mutex::new(BTreeMap::new()))
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Entry>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Before a load or a check looks at anything; what it finds goes with it.
    pub fn turn(&self, account: &str) -> u64 {
        self.lock().get(account).map_or(0, |e| e.turn)
    }

    /// A store or a delete begins: nothing counts until it has ended well. Also
    /// for a store that fails, since it may have put another key next to the file.
    /// The new turn is for [`Self::proven`].
    pub fn forget(&self, account: &str) -> u64 {
        let mut all = self.lock();
        let e = all.entry(account.to_string()).or_insert(Entry { turn: 0, proof: None });
        e.turn += 1;
        e.proof = None;
        e.turn
    }

    /// A load or a check of `turn` did not open the item, and not because the phone
    /// is locked: what was proven may be out of date.
    pub fn doubted(&self, account: &str, turn: u64) {
        if self.turn(account) == turn {
            self.forget(account);
        }
    }

    /// `blob`, read or written in `turn`, holds `text`. Only for the wallet's own
    /// keys: nobody asks about the node's login, and its password may be guessable.
    pub fn proven(&self, account: &str, turn: u64, blob: &[u8], text: &str) {
        if !matches!(account_class(account), "seed" | "quantum") {
            return;
        }
        let Some(mark) = TextMark::of(text) else { return };
        let mut all = self.lock();
        let e = all.entry(account.to_string()).or_insert(Entry { turn: 0, proof: None });
        if e.turn == turn {
            e.proof = Some(Proof { blob: blob.to_vec(), mark });
        }
    }

    /// The answer of `saved_item_is` (the table above). `read` is the load,
    /// `locked` asks the phone itself, `blob` reads the file and `key` looks for
    /// its key without using it; these three run only after [`KEY_LOCKED`]. The
    /// turn is looked at after them, so a store or a delete that began meanwhile is noticed.
    pub fn check(
        &self,
        account: &str,
        same: &mut dyn FnMut(SavedItem) -> bool,
        read: impl FnOnce() -> Result<Option<Zeroizing<String>>, String>,
        locked: impl FnOnce() -> bool,
        blob: impl FnOnce() -> Option<Vec<u8>>,
        key: impl FnOnce() -> LoadOutcome,
    ) -> Result<bool, String> {
        let turn = self.turn(account);
        let answer = read();
        if !matches!(&answer, Err(e) if e == KEY_LOCKED) {
            return super::opened_is(answer, same);
        }
        if !locked() {
            self.doubted(account, turn);
            return Err(KEY_LOCKED.to_string());
        }
        let on_disk = blob();
        let key_there = key() == LoadOutcome::Decrypted;
        let mark = self
            .lock()
            .get(account)
            .filter(|e| e.turn == turn && key_there)
            .and_then(|e| e.proof.as_ref())
            .filter(|p| on_disk.as_ref() == Some(&p.blob))
            .map(|p| p.mark.clone());
        match mark {
            Some(mark) => Ok(same(SavedItem::Proven(&mark))),
            None => Err(KEY_LOCKED.to_string()),
        }
    }
}

impl Default for Proofs {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::outcome::{LostReason, KEY_LOST};

    const SEED: &str = "identity-key";
    const QUANTUM: &str = "pq-imported";
    const ABANDON: &str = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about";
    const OTHER: &str = "legal winner thank year wave sausage worth useful legal winner thank yellow";
    const BLOB: &[u8] = b"iv and ciphertext";

    fn sealed(account: &str) -> Proofs {
        let p = Proofs::new();
        let turn = p.forget(account);
        p.proven(account, turn, BLOB, ABANDON);
        p
    }

    fn locked() -> Result<Option<Zeroizing<String>>, String> {
        Err(KEY_LOCKED.into())
    }

    fn there() -> Option<Vec<u8>> {
        Some(BLOB.to_vec())
    }

    /// The caller holds `text`.
    fn ask(p: &Proofs, account: &str, text: &str) -> Result<bool, String> {
        p.check(account, &mut |s| s.is(text), locked, || true, there, || LoadOutcome::Decrypted)
    }

    fn keeps(r: Result<bool, String>) {
        assert_eq!(r, Err(KEY_LOCKED.into()));
    }

    #[test]
    fn a_proven_item_counts_while_locked_and_only_for_its_own_text() {
        for account in [SEED, QUANTUM] {
            let p = sealed(account);
            for _ in 0..2 {
                assert_eq!(ask(&p, account, ABANDON), Ok(true), "a check uses nothing up");
            }
            assert_eq!(ask(&p, account, &format!(" {ABANDON}\n")), Ok(true));
            assert_eq!(ask(&p, account, OTHER), Ok(false));
        }
        keeps(ask(&sealed(SEED), QUANTUM, ABANDON));
    }

    #[test]
    fn without_a_proof_or_with_another_file_or_no_key_it_is_kept() {
        keeps(ask(&Proofs::new(), SEED, ABANDON));
        let p = sealed(SEED);
        let with = |blob: Option<Vec<u8>>, key| p.check(SEED, &mut |_| panic!("nothing to compare"), locked, || true, || blob, || key);
        keeps(with(Some(b"iv and ciphertexT".to_vec()), LoadOutcome::Decrypted));
        keeps(with(None, LoadOutcome::Decrypted));
        for key in [LoadOutcome::KeyLost(LostReason::AliasMissing), LoadOutcome::Failed, LoadOutcome::Locked, LoadOutcome::NotFound] {
            keeps(with(there(), key));
        }
        assert_eq!(ask(&p, SEED, ABANDON), Ok(true));
    }

    /// The Keystore says "locked" for more than the phone's lock. After that a lock
    /// is no answer either, until the item was opened again.
    #[test]
    fn a_refusal_on_a_phone_that_is_not_locked_is_kept() {
        let p = sealed(SEED);
        keeps(p.check(SEED, &mut |_| panic!("nothing to compare"), locked, || false, || panic!("the file"), || panic!("the key")));
        keeps(ask(&p, SEED, ABANDON));
        p.proven(SEED, p.turn(SEED), &there().unwrap(), ABANDON);
        assert_eq!(ask(&p, SEED, ABANDON), Ok(true));
    }

    /// Only the lock's own answer is looked at twice.
    #[test]
    fn every_other_answer_stays_as_it_is() {
        let p = sealed(SEED);
        let with = |r: Result<Option<Zeroizing<String>>, String>| {
            p.check(SEED, &mut |s| s.is(ABANDON), || r, || panic!("the phone"), || panic!("the file"), || panic!("the key"))
        };
        assert_eq!(with(Ok(Some(ABANDON.to_string().into()))), Ok(true));
        assert_eq!(with(Ok(Some(OTHER.to_string().into()))), Ok(false));
        assert_eq!(with(Ok(None)), Ok(false));
        for e in [KEY_LOST, "cancelled", "java exception", "the phone is locked :: x"] {
            assert_eq!(with(Err(e.into())), Err(e.into()));
        }
    }

    /// A store or an erase that begins at any point of the check, whether or not
    /// it has ended by then; the file still looks the same.
    #[test]
    fn a_store_or_an_erase_during_the_check_keeps_it() {
        for ends in [false, true] {
            for at in 0..4 {
                let p = sealed(SEED);
                let begin = |step| {
                    if step == at {
                        let turn = p.forget(SEED);
                        if ends {
                            p.proven(SEED, turn, BLOB, ABANDON);
                        }
                    }
                };
                keeps(p.check(
                    SEED,
                    &mut |_| panic!("nothing to compare"),
                    || { begin(0); locked() },
                    || { begin(1); true },
                    || { begin(2); there() },
                    || { begin(3); LoadOutcome::Decrypted },
                ));
                assert_eq!(ask(&p, SEED, ABANDON).is_ok(), ends, "the next check goes by what is proven then");
            }
        }
    }

    #[test]
    fn a_store_that_failed_or_an_item_that_did_not_open_leaves_no_proof() {
        let p = sealed(SEED);
        p.forget(SEED);
        keeps(ask(&p, SEED, ABANDON));
        let p = sealed(SEED);
        p.doubted(SEED, p.turn(SEED));
        keeps(ask(&p, SEED, ABANDON));
        // The other account is not touched, and a second wallet replaces the first.
        let p = sealed(SEED);
        p.forget(QUANTUM);
        assert_eq!(ask(&p, SEED, ABANDON), Ok(true));
        let turn = p.forget(SEED);
        p.proven(SEED, turn, BLOB, OTHER);
        assert_eq!((ask(&p, SEED, ABANDON), ask(&p, SEED, OTHER)), (Ok(false), Ok(true)));
    }

    /// A load that began before a store says nothing about what the store wrote.
    #[test]
    fn a_load_that_a_store_overtook_changes_nothing() {
        let p = sealed(SEED);
        let load = p.turn(SEED);
        let turn = p.forget(SEED);
        p.proven(SEED, load, BLOB, ABANDON);
        keeps(ask(&p, SEED, ABANDON));
        p.proven(SEED, turn, BLOB, OTHER);
        p.doubted(SEED, load);
        assert_eq!(ask(&p, SEED, OTHER), Ok(true));
    }

    /// A password can be guessed, so nothing that could confirm it is kept.
    #[test]
    fn only_the_wallets_keys_are_marked() {
        for account in ["rpc-creds-mainnet", "bridge-test-level", ""] {
            keeps(ask(&sealed(account), account, ABANDON));
        }
    }

    #[test]
    fn a_mark_has_its_own_key_and_tells_texts_apart() {
        let (a, b) = (TextMark::of(ABANDON).unwrap(), TextMark::of(ABANDON).unwrap());
        assert!(a.key != b.key && a.hash != b.hash, "it says nothing to who compares two");
        assert!(a.is_of(ABANDON) && b.is_of(ABANDON));
        for other in [OTHER, "", &ABANDON[1..], &format!("{ABANDON}\0")] {
            assert!(!a.is_of(other));
        }
    }

    /// `android.rs` does not compile here, so by source: a store and a delete
    /// forget before they touch anything, under their lock, and a store has its
    /// proof only once the file is written.
    #[test]
    fn android_forgets_first_and_proves_last() {
        let src = include_str!("android.rs");
        let body = |name: &str| src.split(name).nth(1).unwrap().split("\n}\n").next().unwrap();
        let in_order = |name: &str, parts: &[&str]| {
            let b = body(name);
            let mut at = 0;
            for part in parts {
                at += b[at..].find(part).unwrap_or_else(|| panic!("{name} {part}: {b}")) + part.len();
            }
        };
        in_order("pub fn store_secret_protected(", &["STORE_LOCK.hold()", "PROOFS.forget(account)", "with_env_fault(", "write_atomic(&path, &blob)", "?;", "PROOFS.proven(account, turn, &blob, secret)"]);
        in_order("pub fn delete_secret(", &["STORE_LOCK.hold()", "PROOFS.forget(account)", "remove_file("]);
        in_order("pub fn load_secret_protected(", &["PROOFS.turn(account)", "std::fs::read(", "with_env_fault(", "PROOFS.doubted(account, turn)", "secret_text(pt)?", "PROOFS.proven(account, turn, &blob, &s)"]);
        in_order("fn look_for_key(", &["PROOFS.turn(account)", "load_keystore(", "LoadOutcome::KeyLost(_)", "PROOFS.doubted(account, turn)"]);
        in_order("pub fn saved_item_is(", &["PROOFS.check(", "load_secret_protected(account, \"\")", "phone_is_locked,", "std::fs::read(blob_path(account)).ok()", "look_for_key(account)"]);
        assert_eq!(src.matches("PROOFS.proven(").count(), 2);
        // No answer from the phone: keep the copy here, make no weaker key there.
        assert!(body("fn phone_is_locked(").contains("with_env(device_locked_answer).unwrap_or(false)"));
        in_order("fn device_locked(", &["device_locked_answer(env).unwrap_or_else(", "true"]);
    }
}
