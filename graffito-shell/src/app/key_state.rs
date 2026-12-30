//! The shell's secret state, kept out of `mod.rs` so the key reviewer
//! sees every change to it (docs/REVIEW.md section 4): the cached key
//! material, the staged recovery phrase and pending import, the dice rolls,
//! the imported ML-KEM key, the revealed key formats, the generated
//! passphrase and the session-only RPC credentials, all held by one
//! [`KeyState`] on `State`; `activate()`, which stores the seed; the keychain
//! accounts; the test-hook gate for APP_KEY; `CloneFields`; and the
//! randomness hook. Moved from `mod.rs` unchanged, except that the fields
//! are reached through `State::keys`.

use super::*;
use crate::UiView;

/// For integration tests that drive a real app or write the keychain: force
/// and check the in-memory backend first (see
/// `tests/keychain_tests_force_memory.rs`). `force_memory_keychain` refuses
/// to run in a build without test hooks, and in such a build (release,
/// without `ui-test-hooks`) this module does not exist at all, so a test that
/// needs it fails to compile instead of reaching the real keychain.
#[cfg(any(debug_assertions, feature = "ui-test-hooks"))]
#[doc(hidden)]
pub mod test_keychain {
    pub use graffito_platform::{force_memory_keychain, memory_keychain_forced, real_keychain_calls};
}

/// Whether the test-only environment switches that touch secrets are
/// honoured: debug builds, or a build with the `ui-test-hooks` feature
/// (UI automation only, never a store build). In a release build APP_KEY,
/// GRAFFITO_KEYCHAIN_MEMORY, APP_TEST_SHOW_WORDS and CN_PREVIEW are ignored, so
/// whoever can set the app's environment can't swap in a different key,
/// divert key storage to memory, or print the recovery words.
pub fn test_hooks_enabled() -> bool {
    graffito_platform::test_hooks_enabled()
}

/// APP_KEY (key material for automation and dev), only when
/// [`test_hooks_enabled`].
pub fn app_key_env() -> Option<String> {
    if test_hooks_enabled() {
        std::env::var("APP_KEY").ok()
    } else {
        None
    }
}

pub const KEYCHAIN_ACCOUNT: &str = "identity-key";
/// An externally imported ML-KEM secret key (Settings → Quantum keys →
/// "Import a key"), Keychain-stored exactly like `KEYCHAIN_ACCOUNT` (crash-
/// safe two-phase write, local-only — never synced) but under its own
/// account: one slot, overwriting replaces whatever was there.
pub const PQ_IMPORTED_ACCOUNT: &str = "pq-imported";

/// Where the text given to [`State::activate_from`] comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum SeedSource {
    /// A create or an import: written to the key store first.
    Save,
    /// Just read from the key store.
    ReadBack,
    /// Neither: `APP_KEY`, or a text whose origin nobody noted.
    InHand,
    /// A [`SeedCopy`] with this origin.
    Copied(SeedOrigin),
}

/// Whether the key store holds an imported or generated quantum key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::app) enum PqSaved {
    #[default]
    NotAsked,
    /// Asked, without an answer that can be trusted.
    Unknown,
    No,
    Yes,
    /// It is there and can never be opened again ([`keychain::is_key_lost`]).
    Lost,
}

/// The one question to the key store about the quantum key that still counts.
pub(in crate::app) struct PqAsk {
    seq: u64,
    /// It reads the key; otherwise it only asks whether there is one.
    pub(in crate::app) loads: bool,
    /// The notebook that was open then.
    pub(in crate::app) address: Option<String>,
}

/// See `KeyState::pq_look`. No secret in it.
#[derive(Default)]
pub(in crate::app) struct PqLook {
    pub(in crate::app) saved: PqSaved,
    pub(in crate::app) ask: Option<PqAsk>,
    /// Questions so far. Never reset, so no late answer passes for a new one.
    asks: u64,
    /// The key store showed a key. Until a Sign was refused because it is not
    /// found any more, "nothing found" is not "no key".
    pub(in crate::app) seen: bool,
    /// The last read was for a Sign of this draft, and it was refused because of
    /// that.
    pub(in crate::app) gone: bool,
    /// The erase of the wallet before could not show that its key is gone. In
    /// memory only: after a relaunch nothing says so.
    pub(in crate::app) left: bool,
}

impl PqLook {
    /// A new question, in place of any other; its number goes with the answer.
    pub(in crate::app) fn start(&mut self, loads: bool, address: Option<String>) -> u64 {
        self.asks += 1;
        self.ask = Some(PqAsk { seq: self.asks, loads, address });
        self.asks
    }

    /// Question `seq`, if nothing has replaced or ended it since.
    pub(in crate::app) fn end(&mut self, seq: u64) -> Option<PqAsk> {
        self.ask.take_if(|a| a.seq == seq)
    }

    /// Another draft: nothing was refused for this one. The key counts as seen
    /// again, so this note is not signed without it before a refusal either.
    pub(in crate::app) fn new_draft(&mut self) {
        self.seen |= std::mem::take(&mut self.gone);
    }

    /// The saved key changed, or its wallet is gone: no answer still on its way counts.
    pub(in crate::app) fn set(&mut self, saved: PqSaved) {
        self.seen = match saved {
            PqSaved::Yes | PqSaved::Lost => true,
            PqSaved::Unknown => self.seen,
            PqSaved::NotAsked | PqSaved::No => false,
        };
        self.gone = false;
        self.left = false;
        self.saved = saved;
        self.ask = None;
    }
}

/// The secret fields of `State`. No `Debug`, no `Clone`: the secrets never
/// print and are never copied wholesale. Every field is visible inside
/// `crate::app` only, so `crate::driver` cannot read one
/// (`tests/secret_fields_contract.rs`).
pub struct KeyState {
    /// Session-only Bitcoin Core RPC credentials — populated ONLY while
    /// `core_rpc_save_creds` is false for that network, or while a login taken
    /// out of a saved URL waits in `core_rpc_migrate_pending`. Never serialized to
    /// config.json and never read by the launch path; gone on relaunch.
    /// `Zeroizing` wipes the password on drop (switch flipped back to
    /// persist-on, replaced with new text, or process exit).
    pub(in crate::app) core_rpc_session_creds: HashMap<String, keychain::RpcLogin>,
    /// The login dropped or replaced for each network because the node changed:
    /// a late error of the old node still gets it hidden, also after a new one is
    /// saved. Never sent, never written.
    pub(in crate::app) core_rpc_login_dropped: HashMap<String, keychain::RpcLogin>,
    /// The last text `passphrase::generate()` produced this session, so
    /// `on_pq_passphrase_changed` can tell "still exactly the generated
    /// phrase" (stays verified) from "the user touched it" (reverts to
    /// unverified) without re-running generate or trusting the toggle
    /// alone. `None` before the first Generate tap this session.
    pub(in crate::app) pq_passphrase_generated: Option<Zeroizing<String>>,
    /// An externally IMPORTED ML-KEM secret key, cached in-session only —
    /// loaded from the `pq-imported` Keychain account ONLY when the user
    /// opens the Quantum keys screen, taps Unlock on a locked note
    /// (`ensure_pq_imported_loaded`), or writes or signs a private note to
    /// self (`look_for_quantum_key`, `quantum_key_first`; LAUNCH-PATH rule —
    /// never at boot or from a scan). `mlkem_secrets_for` appends its decapsulation secret
    /// to a notebook's own derived candidates so a scan/unlock can also
    /// open notes sealed to this imported key. Zeroized on drop
    /// (`MlKemKeypair`'s own `Drop`); `None` before the first load/import
    /// this session, or after "Remove imported key".
    pub(in crate::app) pq_imported: Option<app_core::notes_core::pq::MlKemKeypair>,
    /// What is known about the saved quantum key while `pq_imported` is empty:
    /// a note must not be signed as if there were none unless that is known.
    pub(in crate::app) pq_look: PqLook,
    /// The tap that waits for the seed ([`State::unlock_first`]). It can carry
    /// secret text, so it lives here; gone with the wallet.
    pub(in crate::app) pending_unlock: Option<unlock::PendingUnlock>,
    /// A reveal of the private keys waits for its own prompt.
    pub(in crate::app) reveal_asked: bool,
    /// The prompt before the saved key is replaced or removed, with the tap that
    /// waits for it: it can carry a typed key or recovery words.
    pub(in crate::app) person_ask: Option<person::PersonAsk>,
    /// That prompt was passed: one permission, for one write or one erase.
    pub(in crate::app) person_pass: Option<person::PersonPass>,
    /// An import stopped at a question on the import screen, with its text.
    pub(in crate::app) import_asked: Option<person::ImportAsked>,
    pub(in crate::app) material: SeedCell, // the session's only copy of the seed: avoids re-prompting Touch ID
    pub(in crate::app) pending_import: Option<Zeroizing<String>>, // hierarchical import awaiting account pick
    /// A freshly generated recovery phrase between the create door and the
    /// quiz. Zeroized on drop; `clear_pending_mnemonic` drops it on every
    /// exit from the create flow (quiz pass, activating any other key,
    /// identity reset) so a stale phrase never outlives its create.
    pub(in crate::app) pending_mnemonic: Option<Zeroizing<String>>,
    /// Dice rolls typed on screen 28. These ARE the seed for a dice
    /// identity, so they are held Zeroizing and never logged — only the
    /// count and the (public, on-screen) hash ever reach a log line.
    pub(in crate::app) dice_rolls: Zeroizing<String>,
    /// Private-keys reveal session (screen 19): populated by a FRESH
    /// `keychain::reveal_secret` at the Settings entry point (never from
    /// the cached `material`), so every distinct format the picker can
    /// switch to is already derived — `private-select` just reads a
    /// field, no re-derivation/re-auth. Dropped (zeroized) on hide/back/
    /// reset. Public keys never touch this — they derive from `material`.
    pub(in crate::app) reveal_formats: Option<app_core::keyexport::ExportFormats>,
    /// The backup of the key: whose choice is saved, and a restored key that waits.
    pub(in crate::app) cloud: cloud_key::CloudKey,
    /// The new notebooks: their keys, cards and opened notes while they are unlocked.
    pub(in crate::app) nbk: nbk::Notebooks,
}

/// Why [`State::store_seed`] did not save the key. The key store's own error is
/// only in the log, so no screen can show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum SeedNotStored {
    /// Refused before the key store was touched, with the line that says so.
    Refused(&'static str),
    /// The key store refused because the phone is locked: nothing was written.
    Locked,
    /// The write failed. What the key store holds now is not known.
    Failed,
}

impl SeedNotStored {
    /// The line for a new key (the quiz, an import).
    pub(in crate::app) fn line(self) -> &'static str {
        match self {
            Self::Refused(line) => line,
            Self::Locked => crate::copy::KEY_NOT_SAVED_LOCKED,
            Self::Failed => crate::copy::KEY_NOT_SAVED,
        }
    }

    /// The line for the iCloud switch, which writes the same key again.
    pub(in crate::app) fn icloud_line(self) -> &'static str {
        match self {
            Self::Refused(line) => line,
            Self::Locked => crate::copy::ICLOUD_BACKUP_LOCKED,
            Self::Failed => crate::copy::ICLOUD_BACKUP_FAILED,
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Test seam: the next [`State::store_seed`] on this thread fails, with
    /// [`SEED_STORE_ERROR`].
    pub(crate) static FAIL_NEXT_SEED_STORE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Test seam: the next wallet on this thread does not open, once its key is stored.
    pub(crate) static FAIL_NEXT_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static SEED_STORE_ERROR: std::cell::Cell<&'static str> = const { std::cell::Cell::new("store test seam") };
    /// Test seam: the item [`State::store_seed`] writes and an erase deletes on
    /// this thread, so that a test can look at it: every test of the process
    /// shares the key store.
    pub(crate) static SEED_ACCOUNT: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
type AtSeedStore = Box<dyn Fn(&str)>;

#[cfg(test)]
thread_local! {
    /// Test seam: runs right before the key store is written (`"before"`), right
    /// after (`"stored"`), and once the new key's binding was saved (`"bound"`).
    pub(crate) static AT_SEED_STORE: std::cell::RefCell<Option<AtSeedStore>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn at_seed_store(when: &str) {
    AT_SEED_STORE.with(|s| {
        if let Some(f) = s.borrow().as_ref() {
            f(when)
        }
    });
}

/// The key store item of the wallet's key.
pub(in crate::app) fn seed_account() -> &'static str {
    #[cfg(test)]
    if let Some(account) = SEED_ACCOUNT.with(|a| a.get()) {
        return account;
    }
    KEYCHAIN_ACCOUNT
}

impl State {
    /// Whether a key phrase / key is cached for the session (no Touch ID
    /// re-prompt). The material itself never leaves `State`.
    pub fn has_material(&self) -> bool {
        self.keys.material.is_present()
    }

    /// A wiping copy of the seed for `site`, which cannot go on without it.
    /// With a wallet open and no seed, one log line names the site.
    pub(in crate::app) fn seed_for(&self, site: &str) -> Option<SeedCopy> {
        let seed = self.keys.material.copy_with_origin();
        if seed.is_none() && self.ident.is_some() {
            println!("cb: seed missing site={site}");
        }
        seed
    }

    /// [`State::seed_for`] where the screen says nothing of its own: without a
    /// seed the status reads "Unlock needed".
    pub(in crate::app) fn seed_or_say_unlock(&mut self, site: &str) -> Option<SeedCopy> {
        let seed = self.seed_for(site);
        self.say_if_locked();
        seed
    }

    /// "Unlock needed", if a wallet is open and its seed is not in the cell.
    pub(in crate::app) fn say_if_locked(&mut self) {
        if self.ident.is_some() && !self.has_material() {
            self.view.ui.status = crate::copy::UNLOCK_NEEDED.into();
        }
    }

    /// The key store now holds the open wallet's text. Watch-only text keeps
    /// its origin: it is never a seed that can be dropped and read back.
    pub(in crate::app) fn note_seed_stored(&mut self) {
        if self.ident.as_ref().is_some_and(|i| !i.is_watch()) {
            self.keys.material.set_origin(SeedOrigin::KeyStore);
        }
    }

    /// Write the wallet's key to the key store: the one way it gets there. A
    /// failure may leave the store with neither this key nor the one before it
    /// (Apple: the new key, still staged), so from then on the seed in memory
    /// does not count as readable, nor does an answer already asked for.
    ///
    /// Android keeps the old item through every failure (one atomic rename).
    /// Apple does until the new key is staged, and then loses it if the last
    /// step fails. So nothing is written over the open wallet by another one
    /// while its seed is not in memory: the saved item may be the last copy.
    ///
    /// Another key is written over the saved one only as
    /// [`State::may_store_seed`] allows; refused, nothing has changed.
    pub(in crate::app) fn store_seed(&mut self, text: &str) -> Result<(), SeedNotStored> {
        self.may_store_seed(text).map_err(SeedNotStored::Refused)?;
        let synced = self.icloud_backup;
        // Not dropped while the write runs: if it fails, this may be the last copy.
        let before = self.keys.material.origin();
        self.keys.material.set_origin(SeedOrigin::SessionOnly);
        if self.ident.is_some() && !self.has_material() && !self.opens_this_wallet(text) {
            println!("cb: store-seed refused (open wallet not in memory)");
            return Err(SeedNotStored::Refused(crate::copy::UNLOCK_NEEDED));
        }
        self.before_seed_store()?;
        #[cfg(test)]
        at_seed_store("before");
        #[cfg(test)]
        let r = match FAIL_NEXT_SEED_STORE.with(|f| f.replace(false)) {
            true => Err(SEED_STORE_ERROR.with(|e| e.get()).to_string()),
            false => keychain::store_secret_protected(seed_account(), text.trim(), synced),
        };
        #[cfg(not(test))]
        let r = keychain::store_secret_protected(seed_account(), text.trim(), synced);
        if r.is_err() {
            self.forget_replacing();
            self.seed_store_failures += 1;
            // It may have been dropped just before the write began.
            if !self.has_material() && self.opens_this_wallet(text) {
                self.keys.material.set(Zeroizing::new(text.trim().to_string()), SeedOrigin::SessionOnly);
            }
        } else {
            self.seed_is_stored();
            #[cfg(test)]
            at_seed_store("stored");
            if let Some(origin) = before {
                self.keys.material.set_origin(origin);
            }
        }
        r.map_err(|e| {
            println!("cb: store-seed err={e}"); // from the key store alone: it names no key text
            match e == keychain::KEY_LOCKED {
                true => SeedNotStored::Locked,
                false => SeedNotStored::Failed,
            }
        })
    }

    /// What a fresh key store read says about the seed in the cell: gone, lost
    /// or another key there means this one cannot be read back. A match proves
    /// nothing new, and any other error says nothing.
    pub(in crate::app) fn note_seed_read(&mut self, r: &Result<Option<Zeroizing<String>>, String>) {
        let unreadable = match r {
            Ok(Some(stored)) => !self.keys.material.holds(stored),
            Ok(None) => true,
            Err(e) => keychain::is_key_lost(e),
        };
        if unreadable {
            self.keys.material.set_origin(SeedOrigin::SessionOnly);
        }
    }

    /// The saved key is being asked for: remember which wallet is open.
    pub fn note_unlock_asked(&mut self) {
        let mut asked = self.unlock_mark();
        // An answer still outstanding may be the one that arrives first, and
        // the older question is the one a failed write can have overtaken.
        if let Some(before) = &self.unlock_asked {
            asked.store_failures = before.store_failures;
        }
        self.unlock_asked = Some(asked);
    }

    /// Whether the answer that just arrived is for a wallet that was reset, or
    /// that another one has replaced, since it was asked for. The caller then
    /// drops it (what it holds is wiped) and only ends its own waiting state.
    pub fn unlock_is_late(&mut self) -> bool {
        // The second of two answers finds no question left: any failed write
        // of this session then counts against it.
        let asked = self.unlock_asked.take().unwrap_or(unlock::UnlockAsked {
            gen: self.wallet_gen,
            address: None,
            store_failures: 0,
        });
        self.unlock_unproven = asked.store_failures != self.seed_store_failures;
        let open = self.ident.as_ref().map(|i| &i.address);
        let late = asked.gen != self.wallet_gen || (open.is_some() && open != asked.address.as_ref());
        if late {
            println!("cb: unlock stale-drop");
        }
        late
    }

    /// Test-only copy of the cached key material.
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    #[doc(hidden)]
    pub fn material_for_test(&self) -> Option<Zeroizing<String>> {
        self.keys.material.copy()
    }

    /// Test-only borrow of the staged (not yet confirmed) recovery phrase.
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    #[doc(hidden)]
    pub fn pending_mnemonic_for_test(&self) -> Option<&str> {
        self.keys.pending_mnemonic.as_ref().map(|m| m.as_str())
    }

    /// Drop (and so zeroize) the staged recovery phrase. Called on every exit
    /// from the create flow: the quiz pass, a successful activation of any
    /// other key (import, saved-key restore or auto-unlock, account-picker
    /// switch), an identity reset, and back from the backup words to Welcome.
    /// Never on navigation inside the create flow (backup words, quiz,
    /// regenerate), which still needs it.
    pub(in crate::app) fn clear_pending_mnemonic(&mut self) {
        drop(self.keys.pending_mnemonic.take());
        // The write-it-down grid holds the same words (`set_backup_words`);
        // both are wipe-on-drop types, so replacing them zeroizes the copy.
        self.view.ui.backup_words = Default::default();
        self.view.ui.backup_word_list = Default::default();
        // The quiz answer is three words of the same phrase.
        self.view.quiz.quiz_answer = Default::default();
    }

    /// Drop (and so zeroize) the last generated note passphrase: a fresh
    /// compose session starts without one.
    pub(in crate::app) fn clear_pq_passphrase_generated(&mut self) {
        self.keys.pq_passphrase_generated = None;
    }

    /// Test-only borrow of the dice rolls (they ARE the seed).
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    #[doc(hidden)]
    pub fn dice_rolls_for_test(&self) -> &str {
        self.keys.dice_rolls.as_str()
    }

    /// Test-only borrow of the imported ML-KEM keypair.
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    #[doc(hidden)]
    pub fn pq_imported_for_test(&self) -> Option<&app_core::notes_core::pq::MlKemKeypair> {
        self.keys.pq_imported.as_ref()
    }

    pub fn activate(&mut self, material_str: &str, persist: bool) -> Result<(), String> {
        self.activate_from(material_str, if persist { SeedSource::Save } else { SeedSource::InHand })
    }

    /// [`State::activate`] with the wallet's own seed again: another notebook,
    /// account or network.
    pub(in crate::app) fn activate_copy(&mut self, seed: &SeedCopy) -> Result<(), String> {
        self.activate_from(seed, SeedSource::Copied(seed.origin()))
    }

    /// [`State::activate_from`] for another account or notebook. If it is
    /// refused both stay as they were, like the wallet that is open.
    pub(in crate::app) fn activate_at(&mut self, account: u32, index: u32, text: &str, source: SeedSource) -> Result<(), String> {
        let before = (self.account, self.nb_index);
        self.keep_place(Some(before));
        (self.account, self.nb_index) = (account, index);
        let r = match source {
            SeedSource::Save => self.activate_new(text),
            _ => self.activate_from(text, source),
        };
        self.keep_place(None);
        if r.is_err() && !(source == SeedSource::Save && self.seed_was_stored()) {
            (self.account, self.nb_index) = before;
        }
        r
    }

    /// A created or imported key. A panic after the key store took it ends on Welcome
    /// with a line and the door to the saved key, not on a page that cannot go on.
    fn activate_new(&mut self, text: &str) -> Result<(), String> {
        self.forget_seed_stored();
        let run = std::panic::AssertUnwindSafe(|| self.activate_from(text, SeedSource::Save));
        match std::panic::catch_unwind(run) {
            Ok(r) => r,
            Err(payload) if !self.seed_was_stored() => std::panic::resume_unwind(payload),
            Err(payload) => {
                drop(payload);
                self.key_saved_wallet_shut();
                Err(crate::copy::stored_not_opened().to_string())
            }
        }
    }

    /// [`State::activate`], with where the text comes from: the one place that
    /// fills the cell, so the one place that decides its origin. An error is a
    /// line for the screen: what a parser says about a key may repeat its text.
    pub(in crate::app) fn activate_from(&mut self, material_str: &str, source: SeedSource) -> Result<(), String> {
        let st = self;
        let persist = source == SeedSource::Save;
        let material =
            parse_key_material(material_str, st.network).map_err(|_| not_opened("parse"))?;
        let ident =
            realize(&material, st.network, st.account, st.nb_index).map_err(|_| not_opened("derive"))?;
        let public =
            WalletPublic::new(material_str, st.network, st.account).map_err(|_| not_opened("public"))?;
        if persist {
            // Overwrites any existing entry — including one the user just chose to
            // ignore at the "Restore saved key" door. Safe by construction: the
            // two-phase write never leaves the device without a copy (audit H1).
            st.store_seed(material_str).map_err(|e| e.line().to_string())?;
            // A new wallet does not start with the quantum key of the erased one:
            // tried again here, before anything can read it.
            if st.keys.pq_look.left {
                st.keys.pq_look.left = !boot_keys::remove_quantum_key();
            }
            // Saving a key IS the opt-in for automatic unlock, same as restoring
            // one — from here launches unlock on their own (after the first frame).
            st.saved_key_present = true;
            let opted_in = std::mem::replace(&mut st.auto_unlock, true);
            // The two in one save, and at once: which key the backup's choice is for
            // must not wait for the steps below, which can fail.
            if st.bind_stored_seed(material_str.trim()) || !opted_in {
                st.save_config(); // or the opt-in dies with the process
            }
            #[cfg(test)]
            at_seed_store("bound");
        }
        let origin = match source {
            _ if material.is_watch() => SeedOrigin::SessionOnly,
            // A store failed after this answer was asked for.
            SeedSource::ReadBack if st.unlock_unproven => SeedOrigin::SessionOnly,
            SeedSource::Save | SeedSource::ReadBack => SeedOrigin::KeyStore,
            // A seed still held stays what it is; any other text came from
            // outside, unless it was copied before the cell was emptied.
            SeedSource::InHand => st.keys.material.origin_of(material_str).unwrap_or(SeedOrigin::SessionOnly),
            SeedSource::Copied(origin) => st.keys.material.origin_of(material_str).unwrap_or(origin),
        };
        // Refused in the background: the wallet opens all the same, and the next
        // tap that needs the seed asks for it.
        st.keys.material.set(Zeroizing::new(material_str.trim().to_string()), origin);
        // U7 (Bitcoin Core RPC ranged-watch wiring): (re)computed HERE, the
        // established choke point for every (identity, account, network)
        // change (boot, import, restore, network switch, account switch —
        // `activate()` is the sole place all of those funnel through), so the
        // account-level EC derivation this does runs once per such change
        // rather than on every one of `open_client_watched`'s call sites.
        // Cheap to always compute regardless of the active backend — it's only
        // READ when `open_client_watched` finds a Core transport underneath.
        st.core_rpc_watch = app_core::chain::identity_watch_descriptors(&public);
        st.spending_capable = public.spending.is_some();
        st.wallet_public = Some(Arc::new(public));
        st.reset_session_lists();
        // Taproot change-chain coins are per (identity, account, network) — but
        // UNLIKE the spending wallet above, they must survive a mere notebook
        // switch WITHIN the same context: they're account-level (shared by every
        // notebook of the account) and no wallet-stores rescan follows a plain
        // notebook open, so wiping them here left the compose Pay-from panel
        // unable to offer change coins (unit 7 regtest e2e caught this). Clear
        // ONLY when the (fp8, network, account) context actually changes — a
        // genuine identity/account/network switch; a same-context re-activation
        // keeps the last scan's coins until the next wallet-stores refresh
        // replaces them (its `(fp8,network,account)` staleness guard still drops
        // any result from the wrong context).
        let change_ctx = index_fp8(&material, st.network)
            .ok()
            .map(|fp8| (fp8, st.network, st.account));
        if st.change_coins_ctx != change_ctx {
            st.change_coins.clear();
            st.change_coins_ctx = None;
            st.payfrom_pick_gone = None; // said of a note of the other wallet
            st.coins_known.change = false;
        }
        let fp = hex::encode(ident.output_x());
        let path = st
            .data_dir
            .join(format!("store-{}-{}.json", st.network.as_str(), &fp[..8]));
        let store_existed = path.exists();
        let mut store = Store::load(&path).unwrap_or_else(|_| Store::new(&ident.output_x(), st.network));
        // Migrate a legacy per-identity node URL (shipped as `esplora`) into the
        // device-level per-network config, then drop it from the store. Only if
        // this network has no node set yet, so a real config choice always wins.
        // Any userinfo is split off as at boot: a Core node's credential waits
        // in the session slot (no keychain call here) for
        // `flush_core_rpc_migration`; another kind of server takes none. A
        // login already held was not entered for this node, unless it says so;
        // one that an older build saved says nothing, and reading it would be a
        // keychain call, so it is void from here on, in the same config write.
        if let Some(url) = store.node_url.take().map(Zeroizing::new) {
            let net = st.network.as_str().to_string();
            if !st.node_urls.contains_key(&net) {
                let (clean, creds) = split_saved_url_userinfo(&url);
                let node = core_node_key(&clean);
                st.node_urls.insert(net.clone(), clean);
                if node.is_some() {
                    st.core_rpc_old_login_void.insert(net.clone());
                    let held = st.keys.core_rpc_session_creds.get(&net).is_some_and(|l| l.node == node);
                    if let Some((user, pass)) = creds.filter(|_| !held) {
                        st.keys.core_rpc_session_creds.insert(net.clone(), keychain::RpcLogin { user, pass, node });
                        st.core_rpc_migrate_pending.insert(net);
                    }
                }
                st.load_backend_settings(); // the fields show the stored node
            }
        }
        st.stamp_device_settings(&mut store);
        println!(
            "cb: identity kind={} account={} index={} network={} address={}",
            ident.kind,
            ident.account,
            ident.index,
            st.network.as_str(),
            ident.address
        );
        // Notebook index: load (or start) this identity's per-account
        // index→name/archive map (v1 accounts-as-notebooks files migrate on
        // load) and rebuild the (index, address) cache — for the ACTIVE
        // account — the notebook list + sender labels read. Notebooks are
        // created DELIBERATELY (the name-first dialog, an import's account
        // pick — via ensure_notebook); activate() itself adds one only for:
        //   * migration: a pre-notebooks install (no index file yet, but this
        //     leaf already has a store on disk) becomes notebook "Main"
        //     (the one notebook that does not take the default name);
        //   * non-multi-notebook identities (WIF/hex): exactly one intrinsic
        //     notebook — nothing to choose, nothing to create.
        // Saving the (possibly empty) index on first touch marks the identity
        // as initialized, so later boots respect an emptied list.
        let fp8 = index_fp8(&material, st.network).map_err(|_| not_opened("index"))?;
        #[cfg(test)]
        if FAIL_NEXT_OPEN.with(|f| f.replace(false)) {
            return Err(not_opened("test"));
        }
        let ix_path = st
            .data_dir
            .join(format!("notebooks-{}-{}.json", st.network.as_str(), fp8));
        let index_existed = ix_path.exists();
        let mut ix = NotebookIndex::load(&ix_path).unwrap_or_default();
        let migrate = !index_existed && store_existed;
        let mut dirty = !index_existed;
        if (migrate || !material.is_multi_notebook()) && ix.ensure(ident.account, ident.index) {
            if migrate {
                ix.rename(ident.account, ident.index, app_core::notebooks::FIRST_NOTEBOOK_NAME);
            }
            dirty = true;
        }
        if dirty {
            let _ = ix.save(&ix_path);
        }
        st.nb_addrs = ix
            .books(st.account)
            .iter()
            .filter_map(|m| {
                realize(&material, st.network, st.account, m.index)
                    .ok()
                    .map(|i| (m.index, i.address.clone(), hex::encode(&i.output_x()[..4])))
            })
            .collect();
        // Cross-account self labels (rev-3 follow-up 3, Sal 2026-07-12):
        // realize every OTHER account's listed notebooks into an
        // address → account map, so sender_label can say "Self · account N"
        // for directed notes between our own accounts. Cheap — the index file
        // lists exactly what to derive.
        st.xacct_addrs = ix
            .accounts
            .iter()
            .filter(|a| a.account != st.account)
            .flat_map(|a| a.notebooks.iter().map(move |m| (a.account, m.index)))
            .filter_map(|(acct, idx)| {
                realize(&material, st.network, acct, idx).ok().map(|i| (acct, i.address.clone()))
            })
            .collect();
        // Gap discovery is due when this identity's index file is FRESH for
        // multi-notebook material (a seed re-import; rev-3 follow-up 2). The
        // probe itself runs later on a worker thread (maybe_start_discovery)
        // — NEVER here: activate() sits on the iOS-watchdogged launch path.
        if !index_existed && material.is_multi_notebook() {
            st.discovery_pending = true;
        }
        // Funding-unification M3.1: stamp the RUNTIME spending cache from the
        // ACCOUNT-level section in the notebooks index — every notebook of
        // this account (this one included) shares it, so re-activating any of
        // them always reads the same enabled flag / indexes / used list.
        store.spending = ix.spending_for(st.account);
        st.notebooks_fp8 = Some(fp8);
        st.notebooks = Some(ix);
        // A different notebook / key: an "only these senders" filter is per
        // notebook and dies with a notebook that is gone, and the previous
        // note's text must not stay in the Note view.
        let known: Vec<String> = st.nb_addrs.iter().map(|(_, a, _)| a.clone()).collect();
        st.only_senders.retain(|addr, _| known.contains(addr));
        if st.ident.as_ref().map(|i| i.address.as_str()) != Some(ident.address.as_str()) {
            st.clear_note_secrets();
        }
        st.ident = Some(ident);
        st.store = Some(store);
        // The config first: a legacy node URL moved above is still in the store
        // on disk until `save_store`, so a stop in between keeps the URL. A
        // login taken out of it is only in memory until Settings is opened
        // (`flush_core_rpc_migration`): if the app quits before that, it is
        // lost and must be typed again.
        st.save_config();
        st.save_store();
        // The key-lost state ends only here: a new identity was created or
        // imported AND its key saved (`persist`, after `store_secret_protected`
        // succeeded and the whole activation went through). A plain
        // re-activation (notebook / account / network switch, a restore of
        // material already in hand) leaves it, and no status update touches it.
        // A new identity is active: whatever was acknowledged before is about a
        // wallet that is no longer the one on screen.
        st.forget_replace_consent();
        if source == SeedSource::ReadBack {
            st.keys.pq_look.left = false; // the wallet that was to be erased, and its key
        }
        if persist {
            st.end_key_lost();
        }
        Ok(())
    }

    /// The public side of the active wallet (see [`WalletPublic`]): what
    /// address lists, ownership checks and scans read instead of the key.
    /// `None` when nothing is active, and when the network or account has
    /// moved on without an activation, so it never answers for another wallet.
    pub(in crate::app) fn wallet_public(&self) -> Option<&Arc<WalletPublic>> {
        self.wallet_public.as_ref().filter(|w| w.network == self.network && w.account == self.account)
    }

    /// Forget the active wallet: its keys, addresses, descriptors, coins, notes
    /// and everything half-done with them, in the session and on the screens.
    /// Device settings, the node logins, contacts and the external wallets
    /// saved in the config stay.
    ///
    /// Both patterns name every field, so a new field of `State` or `KeyState`
    /// does not compile until it is listed here as kept or cleared. The screens
    /// start over from their defaults, except what `forget_wallet_views` keeps.
    /// The counters of running workers stay (each worker releases its own);
    /// their late results are dropped by the wallet they carry, by the scans
    /// ended here, or by `wallet_gen` ([`pending::WalletPoster`]).
    pub(in crate::app) fn forget_wallet(&mut self) {
        #[rustfmt::skip]
        let State {
            // Kept: the device, not the wallet.
            data_dir: _, network: _, node_urls: _, explorers: _, core_rpc_save_creds: _,
            core_rpc_migrate_pending: _, core_rpc_login_asked: _, core_rpc_old_login_void: _, chunk:
            _, lock_time_policy: _, settled_route: _, pushed: _, effects: _, poster: _, host: _,
            offline_default_node: _, fees: _, usd: _, fees_fetched_at: _, fees_inflight: _,
            fees_fetch_gen: _, fees_failed: _, fees_node: _, fees_no_estimate: _,
            fees_inflight_since: _, pq_pw_cost: _, pq_mlkem_user_off: _, compose_defaults: _,
            pq_level: _, icloud_backup: _, terms_accepted: _, auto_unlock: _, block_screenshots: _,
            block_screenshots_saved: _, can_ask_to_unlock: _, asks_before_import: _, asks_import_questions: _, import_arrived, ask_to_unlock_saved: _, saved_key_present: _, welcome_answers: _,
            create_replace_ack, boot_check_pending: _, unlock_asked: _, seed_store_failures: _, unlock_unproven: _, welcome_busy: _, new_word_count: _,
            funding_wallets: _, funding_act_gen: _, payfrom_scan_gen: _, refresh_scan_gen: _,
            bump_fetch_gen: _, scan_gate: _, spending_scan_follows: _, contacts: _, tombstones: _,
            last_sync: _,
            // Reset below through their own functions.
            view: _, home_notes_shown: _,
            // Cleared.
            ident, store, bump_after_fees, to_address, pq_recipient_cache, pq_pending_replace,
            mixed_est_shown, funding, built_psbt, signed_psbt, active_funding_id, watch_spend,
            watch_bump, watch_note, wallet_public, notebooks, notebooks_fp8, wconsol,
            spending_source, change_coins_ctx, last_scan_paths, pending_spending_sweep_index,
            act_pending_ref, funding_act, payfrom_scan, refresh_scan, bump_fetch,
            spending_scan_joined, pending_broadcast, tx_lock_time_override, only_senders,
            unaccepted, to_addresses_extra, compose_overrides, selected_coins, quiz_indices,
            funding_coins, ur_frames, nb_addrs, xacct_addrs, core_rpc_watch, spending_coins,
            change_coins, mixed_selected, payfrom_expanded_source, payfrom_active_source,
            payfrom_wallet_coins, change_choice, picking_extra, pq_passphrase_verified,
            coins_overridden, consolidate_coins, compose_oversize, discovery_pending, boot_unlock_owed, ask_off,
            spending_capable, spending_scanned, nb_expanded, sp_expanded, payfrom_aligning,
            compose_busy, payfrom_manual, wallet_tx_busy, account, nb_index, compose_fold_shown,
            funding_change_index, scan_partial_new, wallet_gen, keys, coins_known, payfrom_pick_gone,
            contacts_scan_failed,
        } = self;
        *wallet_gen += 1;
        *boot_unlock_owed = None;
        // A prompt that is still up was about this wallet: its answer changes nothing.
        if *ask_off == AskOff::Asked {
            *ask_off = AskOff::Void;
        }
        #[rustfmt::skip]
        let KeyState {
            core_rpc_session_creds: _, core_rpc_login_dropped: _,
            pq_passphrase_generated, pq_imported, material, pending_import, pending_mnemonic,
            dice_rolls, reveal_formats, pq_look, pending_unlock, reveal_asked,
            person_ask, person_pass, import_asked, cloud, nbk,
        } = keys;
        cloud.forget_wallet();
        nbk.forget();
        pq_look.set(PqSaved::NotAsked); // drops an answer still on its way
        *pending_unlock = None; // its answer is dropped by `wallet_gen`
        *reveal_asked = false; // that answer too
        if let Some(ask) = person_ask {
            ask.give_up(); // its prompt may still be up
        }
        *person_pass = None;
        *import_asked = None;
        *create_replace_ack = CreateReplaceAck::None;
        *import_arrived = false;
        *pq_passphrase_generated = None;
        *pq_imported = None; // the reset deletes its item too
        material.clear(); // in place: every handle to the cell is emptied
        *pending_import = None;
        *pending_mnemonic = None;
        *dice_rolls = Zeroizing::new(String::new()); // their mode and fingerprint go in `forget_wallet_views`
        *reveal_formats = None;
        *ident = None;
        *store = None;
        *bump_after_fees = None;
        *to_address = None;
        *pq_recipient_cache = None;
        *pq_pending_replace = None;
        *mixed_est_shown = None;
        *funding = None;
        *built_psbt = None;
        *signed_psbt = None;
        *active_funding_id = None;
        *watch_spend = None;
        *watch_bump = None;
        *watch_note = None;
        *wallet_public = None;
        *notebooks = None;
        *notebooks_fp8 = None;
        *wconsol = None;
        *spending_source = None;
        *change_coins_ctx = None;
        *last_scan_paths = None;
        *pending_spending_sweep_index = None;
        *act_pending_ref = None;
        *funding_act = None;
        *payfrom_scan = None;
        *refresh_scan = None;
        *bump_fetch = None;
        *spending_scan_joined = None;
        *pending_broadcast = None;
        *tx_lock_time_override = None;
        only_senders.clear();
        unaccepted.clear();
        to_addresses_extra.clear();
        compose_overrides.clear();
        selected_coins.clear();
        quiz_indices.clear();
        funding_coins.clear();
        ur_frames.clear();
        nb_addrs.clear();
        xacct_addrs.clear();
        core_rpc_watch.clear();
        spending_coins.clear();
        change_coins.clear();
        mixed_selected.clear();
        payfrom_expanded_source.clear();
        payfrom_active_source.clear();
        payfrom_wallet_coins.clear();
        change_choice.clear();
        *picking_extra = false;
        *pq_passphrase_verified = false;
        *coins_overridden = false;
        *consolidate_coins = false;
        *compose_oversize = false;
        *discovery_pending = false;
        *spending_capable = false;
        *spending_scanned = false;
        *nb_expanded = false;
        *sp_expanded = false;
        *payfrom_aligning = false;
        *compose_busy = false;
        *payfrom_manual = false;
        *wallet_tx_busy = false;
        *account = 0;
        *nb_index = 0;
        *compose_fold_shown = 0;
        *funding_change_index = 0;
        *coins_known = CoinsKnown::default();
        *payfrom_pick_gone = None;
        contacts_scan_failed.clear();
        *scan_partial_new = 0;
        self.reset_session_lists();
        self.forget_wallet_views();
    }

    /// Every screen back to its default, except what belongs to the device or
    /// to work still running.
    fn forget_wallet_views(&mut self) {
        let old = std::mem::take(&mut self.view);
        let v = &mut self.view;
        v.onboarding = old.onboarding;
        v.terms = old.terms;
        v.info = old.info;
        // What this build offers, set once at boot. All else of these pages is the wallet's.
        v.nbk_list.offered = old.nbk_list.offered;
        // Never decreases in a session: clients show a notice when it grows.
        v.home.published_seq = old.home.published_seq;
        v.modals.ready = old.modals.ready;
        v.quantum_keys.pq_key_level = old.quantum_keys.pq_key_level;
        v.quantum_keys.pq_desc_512 = old.quantum_keys.pq_desc_512;
        v.quantum_keys.pq_desc_768 = old.quantum_keys.pq_desc_768;
        v.quantum_keys.pq_desc_1024 = old.quantum_keys.pq_desc_1024;
        v.settings.settings_network = old.settings.settings_network;
        v.settings.block_screenshots = old.settings.block_screenshots;
        v.settings.ask_to_unlock = old.settings.ask_to_unlock;
        v.settings.node_core_save_creds = old.settings.node_core_save_creds;
        v.ui = UiView {
            screen: old.ui.screen,
            net_busy: old.ui.net_busy,
            wallet_scan_busy: old.ui.wallet_scan_busy,
            fees_pending: old.ui.fees_pending,
            toast_nonce: old.ui.toast_nonce,
            safe_top: old.ui.safe_top,
            safe_bottom: old.ui.safe_bottom,
            icloud_enabled: old.ui.icloud_enabled,
            terms_accept_mode: old.ui.terms_accept_mode,
            apple_platform: old.ui.apple_platform,
            desktop_platform: old.ui.desktop_platform,
            biometric_name: old.ui.biometric_name,
            contacts: old.ui.contacts,
            node_is_core: old.ui.node_is_core,
            node_is_electrum: old.ui.node_is_electrum,
            node_backend_label: old.ui.node_backend_label,
            new_word_count: old.ui.new_word_count,
            focus_back_scope_nonce: old.ui.focus_back_scope_nonce,
            nav_back_nonce: old.ui.nav_back_nonce,
            ..Default::default()
        };
        self.load_backend_settings();
        self.update_compose_defaults_ui();
        self.refresh_funding_list();
    }

    /// Session lists that start over with every activation and store reload.
    fn reset_session_lists(&mut self) {
        // Funding-unification M3: the spending wallet's session state is per
        // (identity, account).
        self.spending_source = None;
        self.spending_coins.clear();
        self.spending_scanned = false;
        self.coins_known.spending = false;
        // Home's notes-list window (history-scaling): an expanded list from
        // the PREVIOUSLY active notebook must never leak into a freshly
        // opened one (see `update_home_notes`).
        self.home_notes_shown = NOTES_WINDOW;
    }

    /// The device-level Settings choices every loaded store takes (stores of
    /// users who never touched the note-size pill keep their own value).
    fn stamp_device_settings(&self, store: &mut Store) {
        if let Some(c) = self.chunk {
            store.chunk_size = c;
        }
        store.lock_time = self.lock_time_policy;
    }

    /// Read the open notebook's store again after its file was changed on
    /// disk. The same wallet and notebook stay open, so no key is needed. A
    /// file that cannot be read leaves the store in memory as it is; `false` then.
    #[must_use]
    pub(in crate::app) fn reload_active_store(&mut self) -> bool {
        self.reset_session_lists();
        let Some(Ok(mut store)) = self.store_path().map(|p| Store::load(&p)) else { return false };
        self.stamp_device_settings(&mut store);
        if let Some(ix) = &self.notebooks {
            store.spending = ix.spending_for(self.account);
        }
        self.store = Some(store);
        self.save_store();
        true
    }
}

/// The line for a key no wallet opens from. The log gets only the `step`.
fn not_opened(step: &str) -> String {
    println!("cb: activate err={step}");
    crate::copy::KEY_NOT_OPENED.to_string()
}

pub trait CloneFields {
    fn clone_fields(&self) -> app_core::notes_core::bundle::Identity;
}
impl CloneFields for app_core::notes_core::bundle::Identity {
    fn clone_fields(&self) -> app_core::notes_core::bundle::Identity {
        app_core::notes_core::bundle::Identity {
            internal_x: self.internal_x,
            output_x: self.output_x,
            tweaked_seckey: self.tweaked_seckey,
            enc_key: self.enc_key,
        }
    }
}

pub(in crate::app) fn getrandom_fill(buf: &mut [u8]) -> Result<(), ()> {
    getrandom::getrandom(buf).map_err(|_| ())
}
