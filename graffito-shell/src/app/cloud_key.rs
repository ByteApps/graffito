//! The key and its cloud backup: here the reading side (what Welcome offers, the
//! restore, and which key the saved choice belongs to), in [`write`] the writes, the
//! clears and the choices. All of it is for Google Block Store
//! (`CloudBackupKind::BlockStore`); with any other kind every function here returns
//! at once, asks nothing and changes nothing. The design is
//! `docs/plans/android-cloud-backup.md`.
//!
//! No call to Block Store is made on the shell thread: it reads the last stamp,
//! and workers ask ([`on_backup_worker`], one at a time). The first question is
//! asked after `BOOT_DEFERRED_DELAY`, by `boot_keys`.

use super::*;
use crate::{Effect, UiAction};
use keychain::{
    backup_id, BackupEntryState as Entry, BackupFields, BackupId, BackupStamp, CloudAvailability as Availability,
    CloudBackupKind as Kind, KeySource, Unsettled,
};
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

pub(in crate::app) mod write;
use write::{Ended, Job, Queue};

/// How long a key read from the backup waits for its network and account.
const RESTORE_WAIT: Duration = Duration::from_secs(5 * 60);

/// The networks its question offers, in the order of Settings.
const RESTORE_NETWORKS: [Network; 4] = [Network::Mainnet, Network::Testnet4, Network::Signet, Network::Regtest];

// ---- the platform ----

/// The platform's calls about the saved key and its backup. Taken on the shell
/// thread and moved into the worker that asks.
#[derive(Clone)]
pub(in crate::app) struct Vault {
    account: &'static str,
    /// Test seam: stands in for the backup, and counts.
    #[cfg_attr(not(test), expect(dead_code, reason = "nothing outside tests"))]
    fake: Fake,
}

#[cfg(test)]
use cloud_key_tests::{fake_here, Fake};
#[cfg(not(test))]
type Fake = ();
#[cfg(not(test))]
fn fake_here() -> Fake {}

macro_rules! in_a_test {
    ($vault:ident, $fake:ident => $answer:expr) => {
        #[cfg(test)]
        if let Some($fake) = &$vault.fake {
            return $answer;
        }
    };
}

impl Vault {
    pub(in crate::app) fn here() -> Vault {
        Vault {
            account: seed_account(),
            fake: fake_here(),
        }
    }

    /// No I/O.
    pub(in crate::app) fn kind(&self) -> Kind {
        in_a_test!(self, f => f.kind());
        keychain::cloud_backup_kind()
    }

    /// The last stamp. No I/O.
    pub(in crate::app) fn stamp(&self) -> BackupStamp {
        in_a_test!(self, f => f.stamp());
        keychain::backup_stamp_cached(self.account)
    }

    pub(in crate::app) fn publish(&self, stamp: BackupStamp) {
        in_a_test!(self, f => f.set(stamp));
        keychain::backup_stamp_publish(self.account, stamp)
    }

    /// WORKER. `entry`: also read what the entry holds.
    pub(in crate::app) fn refresh(&self, entry: bool) -> BackupStamp {
        in_a_test!(self, f => f.refresh(entry));
        match entry {
            true => keychain::backup_stamp_refresh(self.account),
            false => keychain::backup_availability_refresh(self.account),
        }
    }

    /// WORKER, waits for a person.
    fn presence(&self) -> Result<(), String> {
        in_a_test!(self, f => f.presence());
        keychain::presence_gate(boot_keys::BOOT_REASON)
    }

    /// Whether this phone has a saved key of its own. No prompt.
    fn item_present(&self) -> Result<bool, String> {
        in_a_test!(self, f => f.item_present(self.account));
        keychain::item_present(self.account)
    }

    /// WORKER. This phone's own key, after [`Self::presence`]: no second prompt.
    fn read_local(&self) -> Result<Option<Zeroizing<String>>, String> {
        in_a_test!(self, f => f.read_local(self.account));
        keychain::load_secret_protected(self.account, boot_keys::BOOT_REASON)
    }

    /// WORKER, after [`Self::presence`].
    pub(in crate::app) fn read_backup(&self, removed: &[BackupId]) -> Result<Option<Zeroizing<String>>, String> {
        in_a_test!(self, f => f.read_backup(removed));
        keychain::cloud_backup_read_verified(self.account, removed)
    }

    /// WORKER. One store: `wanted` is asked right before it. For a write the key comes
    /// from this phone's own key store, without a prompt, and is wiped here.
    fn run(&self, job: Job, removed: &[BackupId], wanted: impl FnOnce() -> bool) -> Ended {
        match job {
            Job::Write { id, ack } => match keychain::load_secret_quiet(self.account) {
                Ok(Some(text)) if backup_id(&text) == id => {
                    in_a_test!(self, f => Ended::Wrote(f.write(&text, ack, removed, wanted)));
                    Ended::Wrote(keychain::cloud_backup_write(self.account, &text, ack, removed, wanted))
                }
                _ => Ended::KeyNotOpen,
            },
            Job::Clear { id, why, anyway } => {
                in_a_test!(self, f => Ended::Cleared(f.clear(self.account, id, why, anyway, wanted)));
                Ended::Cleared(keychain::cloud_backup_clear(self.account, id, why, anyway, wanted))
            }
        }
    }

    /// WORKER. The saved key opens, without a prompt, and is the one with this id.
    fn opens(&self, id: BackupId) -> bool {
        #[cfg(test)]
        if let Some(f) = &self.fake {
            f.opens(); // noted, and then the real one, with the keychain in memory
        }
        matches!(keychain::load_secret_quiet(self.account), Ok(Some(text)) if backup_id(&text) == id)
    }

    fn remove_invalidated(&self) -> Result<bool, String> {
        in_a_test!(self, f => f.remove_invalidated());
        keychain::remove_invalidated_key(self.account)
    }
}

/// Run `ask` when no other call to the backup is running: the platform wants one
/// at a time. On a worker.
pub(in crate::app) fn on_backup_worker<T>(ask: impl FnOnce() -> T) -> T {
    static ONE: Mutex<()> = Mutex::new(());
    let _turn = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    ask()
}

/// What the tap on "Continue with saved key" found, after ONE prompt.
pub(in crate::app) enum TapRead {
    /// This phone's own key, or why there is none.
    Local(HeldAnswer),
    /// It has no saved key: the backup is asked next.
    NoLocalKey,
}

/// The tap's own worker: the person, then this phone's own key. A key store that
/// gives no answer is not "none".
pub(in crate::app) fn read_for_tap(vault: &Vault, cell: &SeedCell) -> TapRead {
    let found = match vault.presence().and_then(|()| vault.item_present()) {
        Ok(true) => vault.read_local(),
        Ok(false) => return TapRead::NoLocalKey,
        Err(e) => Err(e),
    };
    TapRead::Local(cell.hold_for_return(found))
}

// ---- what is remembered ----

/// Whether the backup is being asked.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Probe {
    /// Not yet in this process: the first question waits for the first frame. Its
    /// answer always ends this, a failed worker's too; it is dropped only with a
    /// driver that stopped, and the `State` is that driver's own and goes with it. The
    /// Slint app has a `State` and no driver, and no Block Store.
    #[default]
    Early,
    Idle,
    Running {
        /// Asked for once more meanwhile.
        again: bool,
        /// It reads the entry too; a job always does.
        entry: bool,
    },
}

/// A key read from the backup that waits for its network and account. No `Debug`.
struct RestoreAsk {
    /// Wiped where it is when the app leaves the screen ([`SeedCell::leave`]).
    held: HeldAnswer,
    network: Network,
    /// Why the last Confirm was refused, or empty.
    refused: &'static str,
    /// Confirm was accepted; its work comes after the next publish.
    confirming: bool,
}

type Place = (Network, u32, u32);

/// What the shell knows about the backup of the key. The ids are not secret, but
/// never shown and never logged.
#[derive(Default)]
pub(in crate::app) struct CloudKey {
    /// As in `config.json`. Memory is never ahead of it, but for the bind of a key
    /// that is stored already: every later save carries that one.
    fields: BackupFields,
    /// The id of the open wallet's key, computed from its text in this process.
    verified: Option<BackupId>,
    /// The key store said that this phone has no saved key.
    no_local_key: bool,
    /// The user moved the switch on the recovery phrase or the import page.
    touched: bool,
    /// The key that the import page named then. `None`: it named none yet, and the
    /// move counts for whichever comes.
    touched_for: Option<BackupId>,
    /// The record that "Replace the saved key?" was answered about.
    replace_ok: Option<BackupId>,
    /// While a new network or account waits for the store: what the config keeps
    /// until then.
    place: Option<Place>,
    restore: Option<RestoreAsk>,
    /// Which [`RestoreAsk`] a time limit is for.
    restore_turn: u64,
    /// The key that is being restored: it may be stored where no key is.
    restoring: Option<BackupId>,
    /// The key store has taken the key of the running change.
    stored: bool,
    /// The entry as it was when a tap could not open it.
    unopened: Option<Entry>,
    probe: Probe,
    queue: Queue,
    /// A confirmed erase waits for the look at the saved key: which look, and its mark.
    erasing: Option<(u64, person::EraseMark)>,
    erase_turn: u64,
}

impl CloudKey {
    pub(in crate::app) fn from_config(config: &serde_json::Value) -> CloudKey {
        let fields = BackupFields::load(config);
        let queue = Queue::of(&fields);
        CloudKey { fields, queue, ..Default::default() }
    }

    /// The wallet is forgotten; what is on disk stays.
    pub(in crate::app) fn forget_wallet(&mut self) {
        self.verified = None;
        self.restore = None;
        self.replace_ok = None;
        (self.touched, self.touched_for) = (false, None);
    }

    fn is_listed(&self, id: BackupId) -> bool {
        self.fields.key_backup_removed.contains(&id)
    }
}

// ---- which key the choice belongs to ----

/// How a key came to be the saved one.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Bind {
    /// Created here, or imported.
    New {
        /// What the page's switch shows.
        switch: bool,
        touched: bool,
        /// The entry may hold this very key: an import, and it does or was not read.
        may_be_there: bool,
    },
    Restored,
    /// Read from this phone's own key store.
    Unlocked,
}

/// The user turned the backup of `id` off. While the one question about it is open
/// (`key_backup_ask`), its off is nobody's choice.
fn turned_off(f: &BackupFields, id: BackupId) -> bool {
    f.key_backup_suspended_off == Some(id)
        || (f.key_backup_id == Some(id) && f.key_cloud_backup == Some(false) && f.key_backup_ask != Some(id))
}

/// The fields once `id` is the saved key. One value, saved whole.
pub(in crate::app) fn bound(f: &BackupFields, id: BackupId, how: Bind, availability: Availability) -> BackupFields {
    let same = f.key_backup_id == Some(id);
    let replaced = f.key_backup_replacing.filter(|old| *old != id);
    if same && how == Bind::Unlocked {
        // An answer left by a change that never happened: not taken.
        return BackupFields { key_backup_replacing: None, ..f.clone() };
    }
    let available = availability == Availability::Available;
    let not_ready = availability == Availability::NotReady;
    // Only the switch, moved on by hand, takes an earlier off back.
    let keeps_off = turned_off(f, id) && !matches!(how, Bind::New { switch: true, touched: true, .. });
    let on = match how {
        _ if keeps_off => Some(false),
        // Shown off and not moved, from before a backup could be written: nobody chose.
        Bind::New { switch, touched, .. } if available => (switch || touched).then_some(switch),
        Bind::New { switch: true, touched: true, .. } => Some(true),
        Bind::New { may_be_there: true, .. } => None,
        // Moved on by hand: written once a backup can be. Off is what the user chose, or
        // what the one question is about. Else nobody
        // chose, and a later import of this key must not take it for a choice.
        Bind::New { touched, .. } => (touched || not_ready).then_some(false),
        Bind::Restored => (available || not_ready).then_some(true),
        Bind::Unlocked => None,
    };
    let ask = matches!(how, Bind::New { touched: false, .. }) && not_ready && !keeps_off;

    let mut removed = f.key_backup_removed.clone();
    if on == Some(true) {
        removed.retain(|listed| *listed != id);
    }
    if let Some(old) = replaced.filter(|old| !removed.contains(old)) {
        removed.push(old);
    }
    // The marker of the key before goes with it, unless it is to be removed.
    let gone = f.key_backup_id.filter(|old| *old != id && !removed.contains(old));
    let left = f.key_backup_unsettled.filter(|m| {
        let (Unsettled::Write(of) | Unsettled::Clear(of)) = m;
        Some(*of) != gone
    });
    let there = matches!(how, Bind::New { may_be_there: true, .. });
    let unsettled = match on {
        // Not ready, nothing is stored yet.
        Some(true) if available => Some(Unsettled::Write(id)),
        _ if replaced.is_some() => replaced.map(Unsettled::Clear),
        Some(false) if keeps_off || there => Some(Unsettled::Clear(id)),
        _ => left,
    };
    BackupFields {
        key_backup_id: Some(id),
        key_cloud_backup: on,
        key_backup_written_here: f.key_backup_written_here.filter(|_| same && how != Bind::Restored),
        key_backup_removed: removed,
        key_backup_replacing: None,
        // About a copy that Google may still have online, so it outlives an erase and any
        // choice: a write that lands takes it off, and another key drops it.
        key_backup_cleared_here: f.key_backup_cleared_here.filter(|cleared| same || *cleared == id),
        key_backup_suspended_off: None,
        key_backup_unsettled: unsettled,
        key_backup_ask: ask.then_some(id),
    }
}

// ---- the restore's two questions ----

/// The network a key opens on, where its text names one; `open` is the phone's.
/// `None`: it opens on none.
pub(in crate::app) fn network_of(text: &str, open: Network) -> Option<Network> {
    let opens = |n| parse_key_material(text, n).is_ok();
    match (opens(Network::Mainnet), opens(Network::Testnet4)) {
        (true, _) => Some(Network::Mainnet),
        (false, true) if open != Network::Mainnet => Some(open),
        (false, true) => Some(Network::Testnet4),
        (false, false) => None,
    }
}

/// An account as the user types it: `0` to `2147483647`, no sign, no leading zero.
pub(in crate::app) fn account_of(text: &str) -> Option<u32> {
    let plain = text.bytes().all(|b| b.is_ascii_digit()) && (text == "0" || !text.starts_with('0'));
    text.parse().ok().filter(|n| plain && *n <= boot::MAX_INDEX)
}

/// Why no wallet is open after Confirm. Before anything has changed, but for
/// [`Self::NotStored`], which put everything back, and [`Self::StoredNotOpened`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum RestoreRefused {
    /// No key waits any more (time, another screen, the background).
    NothingWaits,
    Account,
    /// The key does not open on this network.
    Network,
    /// `ui.status` says why.
    NotStored,
    /// The key IS saved on this phone, with the network and account; only the wallet
    /// did not open. `ui.status` says so, and Welcome offers this phone's own key.
    StoredNotOpened,
}

impl RestoreRefused {
    /// What the screen says. `None`: `ui.status` has the reason already.
    fn line(self) -> Option<&'static str> {
        match self {
            Self::NothingWaits => Some(crate::copy::RESTORE_ENDED),
            Self::Account => Some(crate::copy::RESTORE_ACCOUNT_REFUSED),
            Self::Network => Some(crate::copy::RESTORE_NETWORK_REFUSED),
            Self::NotStored => None,
            Self::StoredNotOpened => Some(crate::copy::stored_not_opened()),
        }
    }
}

impl State {
    /// The backup is Google Block Store. No I/O.
    pub(in crate::app) fn shows_google_backup(&self) -> bool {
        Vault::here().kind() == Kind::BlockStore
    }

    pub(in crate::app) fn save_backup_fields_into(&self, config: &mut serde_json::Value) {
        if let Some(config) = config.as_object_mut() {
            self.keys.cloud.fields.save_into(config);
        }
    }

    /// Save `fields`, and take them over only if that went well. The network and
    /// the account of a change that is not stored yet stay out.
    fn save_backup_fields(&mut self, fields: BackupFields) -> std::io::Result<()> {
        let mut config = self.config_payload();
        if let Some((network, account, index)) = self.keys.cloud.place {
            config["network"] = network.as_str().into();
            config["account"] = account.into();
            config["index"] = index.into();
        }
        if let Some(config) = config.as_object_mut() {
            fields.save_into(config);
        }
        self.write_config(&config)?;
        self.keys.cloud.fields = fields;
        self.keys.cloud.queue.bind_is_due = false;
        Ok(())
    }

    /// `config.json` whole or not at all, where the backup's fields count.
    pub(in crate::app) fn write_config(&self, config: &serde_json::Value) -> std::io::Result<()> {
        let path = self.data_dir.join("config.json");
        match self.shows_google_backup() {
            true => app_core::secret_file::write_atomic(&path, config.to_string().as_bytes()),
            false => std::fs::write(path, config.to_string()),
        }
    }

    // ---- store, then bind ----

    /// The network and account that count until the key is stored.
    pub(in crate::app) fn keep_place(&mut self, place: Option<(u32, u32)>) {
        self.keys.cloud.place = place.map(|(account, index)| (self.network, account, index));
    }

    /// The step before the key store takes another key: what the user agreed to
    /// replace is saved first, or nothing is stored. Then a saved item that can
    /// never be opened again gives up its dead key, which could not seal.
    pub(in crate::app) fn before_seed_store(&mut self) -> Result<(), SeedNotStored> {
        let vault = Vault::here();
        self.keys.cloud.stored = false;
        if vault.kind() != Kind::BlockStore {
            return Ok(());
        }
        // The copy of a lost key may be the last one: that answer is no yes to it
        // (and was about no record, [`State::offered_record`]). And a yes to a new
        // key is none to a restore, given before it or while its key waited.
        let agreed = self.create_replace_ack == CreateReplaceAck::SavedWallet && self.keys.cloud.restoring.is_none();
        let replacing = self.keys.cloud.replace_ok.filter(|_| agreed);
        let fields = BackupFields { key_backup_replacing: replacing, ..self.keys.cloud.fields.clone() };
        if let Err(e) = self.save_backup_fields(fields) {
            println!("cb: store-seed config err={:?}", e.kind());
            return Err(SeedNotStored::Failed);
        }
        if let Err(e) = vault.remove_invalidated() {
            println!("cb: store-seed dead-key err={e}");
            self.forget_replacing();
            return Err(SeedNotStored::Failed);
        }
        Ok(())
    }

    /// The key store took no key: the old one is still the saved one.
    pub(in crate::app) fn forget_replacing(&mut self) {
        if self.shows_google_backup() && self.keys.cloud.fields.key_backup_replacing.is_some() {
            let fields = BackupFields { key_backup_replacing: None, ..self.keys.cloud.fields.clone() };
            let _ = self.save_backup_fields(fields); // left there, the next unlock drops it
        }
    }

    /// The key store has the key. Whatever fails from here on puts nothing back.
    pub(in crate::app) fn seed_is_stored(&mut self) {
        self.keys.cloud.stored = true;
        self.keys.cloud.place = None;
        self.keys.cloud.no_local_key = false;
    }

    /// The key store has `text`: from here on every save carries its binding.
    /// `true`: one is due now.
    pub(in crate::app) fn bind_stored_seed(&mut self, text: &str) -> bool {
        let vault = Vault::here();
        if vault.kind() != Kind::BlockStore {
            return false;
        }
        let (id, stamp) = (backup_id(text), vault.stamp());
        let how = if self.keys.cloud.restoring == Some(id) {
            Bind::Restored
        } else {
            let made_here = self.keys.pending_mnemonic.as_ref().is_some_and(|m| m.as_str() == text);
            Bind::New {
                switch: self.icloud_backup,
                touched: self.keys.cloud.touched,
                may_be_there: !made_here && matches!(stamp.state, Entry::Unread | Entry::Live(_))
                    && !matches!(stamp.state, Entry::Live(other) if other != id),
            }
        };
        let cloud = &mut self.keys.cloud;
        cloud.fields = bound(&cloud.fields, id, how, stamp.availability);
        cloud.verified = Some(id);
        (cloud.touched, cloud.touched_for) = (false, None);
        cloud.replace_ok = None;
        cloud.unopened = None;
        cloud.queue.start_anew();
        cloud.queue.by_user = false;
        cloud.queue.tell_if_kept_out = matches!(how, Bind::New { .. });
        cloud.queue.bind_is_due = true;
        true
    }

    /// The saved key was just read and opens the wallet: the choice on disk is for
    /// this key, or it is no choice.
    pub(in crate::app) fn bind_unlocked_seed(&mut self, text: &str) {
        let vault = Vault::here();
        if vault.kind() != Kind::BlockStore {
            return;
        }
        let id = backup_id(text);
        self.keys.cloud.queue.key_opened(self.keys.cloud.verified != Some(id));
        self.keys.cloud.verified = Some(id);
        self.keys.cloud.no_local_key = false;
        let fields = bound(&self.keys.cloud.fields, id, Bind::Unlocked, vault.stamp().availability);
        if fields != self.keys.cloud.fields {
            if let Err(e) = self.save_backup_fields(fields) {
                println!("cb: backup bind err={:?}", e.kind()); // the next unlock binds
            }
        }
    }

    // ---- what is asked, and when ----

    /// The records that are not handed out.
    pub(in crate::app) fn removed_records(&self) -> Vec<BackupId> {
        self.keys.cloud.fields.key_backup_removed.clone()
    }

    /// The key store's own answer to whether this phone has a saved key.
    pub(in crate::app) fn note_local_key(&mut self, there: bool) {
        self.keys.cloud.no_local_key = !there;
    }

    /// The tap on "Continue with saved key" found that this phone has no saved key,
    /// whatever the start said: from here on the backup decides what Welcome shows. A
    /// lost key stays lost. Not from an answer that a wallet has overtaken.
    pub(in crate::app) fn no_key_for_tap(&mut self) {
        if self.ident.is_some() || self.unlock_asked.as_ref().is_some_and(|asked| asked.gen != self.wallet_gen) {
            return;
        }
        self.saved_key_present = false;
        self.view.onboarding.saved_key_present = false;
        self.note_local_key(false);
    }

    /// `UiAction::RefreshCloudBackup`: the app is back on the screen, or a page
    /// with the switch opened. Nothing before the first question of the start.
    pub(in crate::app) fn on_refresh_cloud_backup(&mut self) {
        let vault = Vault::here();
        if vault.kind() != Kind::BlockStore {
            return;
        }
        match self.keys.cloud.probe {
            Probe::Early => {}
            Probe::Running { entry, .. } => self.keys.cloud.probe = Probe::Running { again: true, entry },
            Probe::Idle => {
                // Reading the entry brings the key into this process: only while
                // Welcome looks for one, or when it was never read.
                let state = vault.stamp().state;
                let looks = self.ident.is_none() && self.keys.cloud.no_local_key && !matches!(state, Entry::Live(_));
                self.ask_backup(vault, looks || state == Entry::Unread);
            }
        }
    }

    fn ask_backup(&mut self, vault: Vault, entry: bool) {
        self.keys.cloud.probe = Probe::Running { again: false, entry };
        boot_keys::refresh_backup(&self.poster, vault, entry);
    }

    /// A worker has asked the backup: the stamp says what is known. `well`: it did not
    /// fail itself, which leaves the stamp as it was.
    pub(in crate::app) fn backup_asked(&mut self, well: bool) {
        let (again, entry) = match self.keys.cloud.probe {
            Probe::Running { again, entry } => (again, entry),
            Probe::Early | Probe::Idle => (false, true),
        };
        self.keys.cloud.probe = Probe::Idle;
        println!("cb: cloud backup {}", Vault::here().stamp().availability.as_str());
        self.backup_question_answered(Vault::here(), entry, well);
        if again {
            self.on_refresh_cloud_backup();
        }
    }

    /// Whether a backup can be written, by the last answer.
    pub(in crate::app) fn backup_available(&self) -> bool {
        Vault::here().stamp().availability == Availability::Available
    }

    /// Where the switch of a new key starts: on if a backup can be written.
    pub(in crate::app) fn start_backup_switch(&mut self) {
        (self.keys.cloud.touched, self.keys.cloud.touched_for) = (false, None);
        let avail = match self.shows_google_backup() {
            true => self.backup_available(),
            false => keychain::icloud_available(),
        };
        self.icloud_backup = avail;
        self.view.ui.icloud_backup = avail;
        self.view.ui.icloud_enabled = avail;
    }

    /// The switch, where the backup is Google's: `true` when it was handled. It
    /// never touches the saved key.
    pub(in crate::app) fn set_google_backup(&mut self, on: bool) -> bool {
        if !self.shows_google_backup() {
            return false;
        }
        if self.ident.is_none() {
            self.icloud_backup = on;
            self.keys.cloud.touched = true;
            let import = &self.view.import_key;
            let named = self.view.ui.screen == Route::ImportKey && import.import_ready;
            self.keys.cloud.touched_for = named.then(|| backup_id(import.import_text.as_str()));
        } else {
            self.switch_backup(on);
        }
        self.view.ui.icloud_backup = self.icloud_backup;
        true
    }

    /// The import page names a key with `text`: a switch moved for another one starts
    /// again where the switch of a new key does.
    pub(in crate::app) fn import_names_key(&mut self, text: &str) {
        let other = |of: BackupId| of != backup_id(text);
        if self.keys.cloud.touched && self.keys.cloud.touched_for.is_some_and(other) {
            self.start_backup_switch();
        }
    }

    /// Whether the switch needs the key when it is moved: iCloud stores the item anew
    /// both ways, Google's gets a copy of the key when it is turned on.
    pub(in crate::app) fn backup_switch_needs_key(&self, on: bool) -> bool {
        !self.shows_google_backup() || (on && self.backup_available())
    }

    // ---- what the screens show ----

    /// The entry has not been read, on a phone without a key of its own: a new key
    /// may replace one there, so the question comes first.
    pub(in crate::app) fn backup_unread(&self) -> bool {
        self.ident.is_none()
            && self.keys.cloud.no_local_key
            && self.shows_google_backup()
            && Vault::here().stamp().state == Entry::Unread
    }

    /// The record that Welcome offers: a phone without a key of its own, and not
    /// one the user removed.
    fn offered_record(&self, stamp: BackupStamp) -> Option<BackupId> {
        let looks = self.ident.is_none() && self.keys.cloud.no_local_key && !self.view.onboarding.key_lost;
        match stamp.state {
            Entry::Live(id) if looks && !self.keys.cloud.is_listed(id) => Some(id),
            _ => None,
        }
    }

    /// The user agreed to replace the saved key: which record that was about.
    pub(in crate::app) fn note_replace_ok(&mut self) {
        let vault = Vault::here();
        self.keys.cloud.replace_ok = match vault.kind() {
            Kind::BlockStore => self.offered_record(vault.stamp()),
            _ => None,
        };
    }

    pub(in crate::app) fn forget_replace_ok(&mut self) {
        self.keys.cloud.replace_ok = None;
    }

    /// Before every publish, ahead of the create guard, which reads it.
    pub(in crate::app) fn settle_cloud_key(&mut self) {
        let vault = Vault::here();
        if vault.kind() != Kind::BlockStore {
            return;
        }
        self.settle_restore();
        self.settle_erase();
        self.show_restore();
        let stamp = vault.stamp();
        self.drive_backup(&vault, stamp);
        self.show_offer(stamp);
        self.show_backup_switch(stamp);
        self.view.ui.cloud_backup_copy_may_be_there = self.backup_may_hold_saved_key(stamp);
    }

    /// The two questions, while a key waits; the key itself never.
    fn show_restore(&mut self) {
        let network = self.restore_network();
        let ask = self.keys.cloud.restore.as_ref().filter(|_| network.is_some());
        let (refused, confirming) = ask.map_or(("", false), |r| (r.refused, r.confirming));
        let ui = &mut self.view.ui;
        ui.show_restore_from_backup = network.is_some();
        ui.restore_network = network.map_or("", |n| n.as_str()).into();
        ui.restore_networks = network.map(|_| RESTORE_NETWORKS.map(|n| n.as_str().into()).into()).unwrap_or_default();
        ui.restore_refused = refused.into();
        ui.restore_confirming = confirming;
    }

    fn show_offer(&mut self, stamp: BackupStamp) {
        self.keys.cloud.unopened.take_if(|then| *then != stamp.state);
        let offered = self.offered_record(stamp).is_some();
        let damaged = offered && self.keys.cloud.unopened.is_some();
        let locked_out = offered && !damaged && stamp.availability == Availability::NoScreenLock;
        let removing = !offered && self.removes_previous_key(stamp);
        // The restore turns the backup on without another word.
        let keeps_on = offered && self.offered_record(stamp).is_some_and(|id| {
            bound(&self.keys.cloud.fields, id, Bind::Restored, stamp.availability).key_cloud_backup == Some(true)
        });
        let o = &mut self.view.onboarding;
        if offered || o.saved_key_from_backup {
            o.saved_key_present = offered;
        }
        o.saved_key_from_backup = offered;
        o.saved_key_damaged = damaged;
        o.saved_key_note = match (offered, damaged) {
            (false, _) if removing => crate::copy::GOOGLE_REMOVING_PREVIOUS.into(),
            (false, _) => String::new(),
            (true, true) => crate::copy::SAVED_KEY_BACKUP_DAMAGED.into(),
            (true, false) => crate::copy::saved_key_from_backup_note(keeps_on),
        };
        o.saved_key_blocked_reason = if locked_out { crate::copy::SAVED_KEY_BACKUP_NO_LOCK } else { "" }.into();
    }

    /// The question before a new key replaces the one in the backup, or this phone's own,
    /// whose copy in the backup then stays.
    pub(in crate::app) fn show_backup_replace_warning(&mut self) {
        let own = self.shows_google_backup() && !self.keys.cloud.no_local_key && self.copy_of_saved_key_may_be_there();
        let o = &mut self.view.onboarding;
        if own && o.create_replaces_saved && !o.saved_key_from_backup {
            o.create_replace_warning = format!("{}\n\n{}", o.create_replace_warning, crate::copy::SAVED_WALLET_COPY_STAYS);
        }
        if !o.saved_key_from_backup || !o.create_replaces_saved || o.key_lost {
            return;
        }
        o.create_replace_warning = match o.saved_key_blocked_reason.is_empty() {
            true => crate::copy::SAVED_KEY_BACKUP_REPLACE_WARNING.into(),
            false => {
                format!("{}\n\n{}", crate::copy::SAVED_KEY_BACKUP_REPLACE_NO_LOCK, crate::copy::SAVED_KEY_BACKUP_REPLACE_WARNING)
            }
        };
    }

    fn show_backup_switch(&mut self, stamp: BackupStamp) {
        let cloud = &self.keys.cloud;
        let available = stamp.availability == Availability::Available;
        let mut off_before = false;
        let on = self.ident.is_none()
            && match self.view.ui.screen {
                Route::BackupWords | Route::Quiz | Route::ImportKey if cloud.touched => self.icloud_backup,
                Route::BackupWords | Route::Quiz => available,
                // Turned off for this very key before: never shown on and then saved off.
                Route::ImportKey if available && self.view.import_key.import_ready => {
                    off_before = turned_off(&cloud.fields, backup_id(self.view.import_key.import_text.as_str()));
                    !off_before
                }
                Route::ImportKey => available,
                _ => return,
            };
        // A record that the new key does not take the place of: nobody is asked about it.
        let kept_out = self.ident.is_none()
            && match (stamp.state, &self.view.import_key) {
                (Entry::Live(there) | Entry::Foreign(there), import) => {
                    // On the import page only once it names a key.
                    let other = self.view.ui.screen != Route::ImportKey
                        || (import.import_ready && backup_id(import.import_text.as_str()) != there);
                    other && !self.keys.cloud.is_listed(there) && self.offered_record(stamp) != Some(there)
                }
                _ => false,
            };
        self.show_backup_state(stamp, on, off_before, kept_out);
    }

    // ---- the restore ----

    /// The backup's answer to "Continue with saved key" on a phone without a key:
    /// a verified key waits for its network and account ([`State::confirm_restore`]).
    /// Nothing is stored and no setting has changed.
    pub(in crate::app) fn finish_backup_read(&mut self, r: Result<Option<Zeroizing<String>>, String>) {
        self.answer_welcome(|s| {
            if s.unlock_is_late() {
                return;
            }
            let text = match r {
                Err(e) if e == keychain::BACKUP_DAMAGED => return s.backup_not_opened(),
                r => apply_restore_result(&mut s.view, r),
            };
            let Some(text) = text else { return };
            let Some(network) = network_of(&text, s.network) else { return s.backup_not_opened() };
            s.hold_restore(text, network);
            println!("cb: restore waits");
            boot_keys::end_restore_after(&s.poster, RESTORE_WAIT, s.keys.cloud.restore_turn);
        });
    }

    fn hold_restore(&mut self, text: Zeroizing<String>, network: Network) {
        self.keys.cloud.restore_turn += 1;
        let held = self.keys.material.hold(Ok(Some(text)), Duration::ZERO);
        self.keys.cloud.restore = Some(RestoreAsk { held, network, refused: "", confirming: false });
    }

    /// A restore that waits, without the way there.
    #[cfg(test)]
    pub(in crate::app) fn hold_restore_for_test(&mut self, text: &str) {
        self.hold_restore(text.to_string().into(), Network::Mainnet);
    }

    /// Whether one is held at all, wiped or not.
    #[cfg(test)]
    pub(in crate::app) fn waits_for_restore(&self) -> bool {
        self.keys.cloud.restore.is_some()
    }

    /// A look into the slot of the key that waits, which outlives this restore.
    #[cfg(test)]
    pub(in crate::app) fn waiting_restore_for_test(&self) -> Option<impl Fn() -> Option<usize>> {
        self.keys.cloud.restore.as_ref()?.held.watch_for_test()
    }

    /// The record cannot be used. Read once more: it may be gone or another one.
    fn backup_not_opened(&mut self) {
        println!("cb: restore damaged");
        let vault = Vault::here();
        self.keys.cloud.unopened = Some(vault.stamp().state);
        if self.keys.cloud.probe == Probe::Idle {
            self.ask_backup(vault, true);
        }
    }

    /// The network to start with, while a key waits. The account starts at 0.
    pub(in crate::app) fn restore_network(&self) -> Option<Network> {
        self.keys.cloud.restore.as_ref().filter(|r| !r.held.is_empty()).map(|r| r.network)
    }

    /// `UiAction::ConfirmRestore`. It comes twice: the tap only checks the two answers,
    /// and what it leaves behind for after the publish does the work. So the screen
    /// shows that it runs, and a wrong account never looks as if it did. Once no key is
    /// held it does nothing: what became of the key is said already, and a second tap
    /// must not take the line away.
    pub(in crate::app) fn on_confirm_restore(&mut self, network: String, account: String) {
        let Some(runs) = self.keys.cloud.restore.as_ref().map(|r| r.confirming) else { return };
        let named = RESTORE_NETWORKS.into_iter().find(|n| n.as_str() == network);
        let done = match named {
            Some(network) if runs => self.confirm_restore(network, &account),
            _ => self.restore_answers(named, &account).map(|_| ()),
        };
        let line = match done {
            Ok(()) => {
                if let Some(r) = &mut self.keys.cloud.restore {
                    (r.refused, r.confirming) = ("", true);
                    self.effects.push(Effect::Invoke(UiAction::ConfirmRestore(network, account).into()));
                }
                return;
            }
            Err(why) => {
                println!("cb: restore refused {why:?}");
                why.line()
            }
        };
        match (&mut self.keys.cloud.restore, line) {
            (Some(r), line) => (r.refused, r.confirming) = (line.unwrap_or_default(), false),
            (None, Some(line)) => self.view.ui.status = line.into(),
            (None, None) => {}
        }
    }

    /// The key that waits and its two answers, if it opens with them. Changes nothing.
    fn restore_answers(&mut self, network: Option<Network>, account: &str) -> Result<(Zeroizing<String>, u32), RestoreRefused> {
        self.settle_restore();
        let waits = self.keys.cloud.restore.as_ref().and_then(|r| r.held.copy());
        let text = waits.ok_or(RestoreRefused::NothingWaits)?;
        let account = account_of(account).ok_or(RestoreRefused::Account)?;
        network.and_then(|n| parse_key_material(&text, n).ok()).ok_or(RestoreRefused::Network)?;
        Ok((text, account))
    }

    /// Confirm on the restore screen. Refused, nothing has changed and the key
    /// still waits. Anything that fails before the key store has the key, a panic
    /// too, puts network and account back; after that they stay.
    pub(in crate::app) fn confirm_restore(&mut self, network: Network, account: &str) -> Result<(), RestoreRefused> {
        let (text, account) = self.restore_answers(Some(network), account)?;
        self.keys.cloud.restore = None;

        println!("cb: restore confirmed");
        let before = (self.network, self.account, self.nb_index);
        self.keys.cloud.place = Some(before);
        self.keys.cloud.restoring = Some(backup_id(&text));
        self.keys.cloud.stored = false;
        (self.network, self.account, self.nb_index) = (network, account, 0);
        let done = catch_unwind(AssertUnwindSafe(|| self.activate_saved(text, KeySource::Backup, true)));
        self.keys.cloud.place = None;
        self.keys.cloud.restoring = None;
        if !self.keys.cloud.stored {
            (self.network, self.account, self.nb_index) = before;
        }
        match done {
            Ok(_) => {}
            Err(payload) if !self.keys.cloud.stored => resume_unwind(payload),
            Err(payload) => {
                drop(payload);
                self.key_saved_wallet_shut();
            }
        }
        if !self.keys.cloud.stored {
            return Err(RestoreRefused::NotStored);
        }
        self.view.settings.settings_network = self.network.as_str().into();
        self.load_backend_settings();
        if self.ident.is_none() {
            // The door is to this phone's own key from now on, not to the backup.
            self.view.onboarding.saved_key_present = true;
            self.view.onboarding.saved_key_from_backup = false;
            return Err(RestoreRefused::StoredNotOpened);
        }
        Ok(())
    }

    pub(in crate::app) fn forget_seed_stored(&mut self) {
        self.keys.cloud.stored = false;
    }

    /// The key store took the running change's key.
    pub(in crate::app) fn seed_was_stored(&self) -> bool {
        self.keys.cloud.stored
    }

    /// Something panicked after the key store took the key: the key is saved, and no
    /// wallet may stay half open. Welcome says so and has the door to the saved key;
    /// opening it binds the key if that had not happened yet.
    pub(in crate::app) fn key_saved_wallet_shut(&mut self) {
        eprintln!("cb: stored, then panicked");
        self.clear_pending_mnemonic();
        self.view.import_key.import_text = "".into();
        // Where the saved key is to open, as the config has it.
        let place = (self.account, self.nb_index);
        self.forget_wallet();
        (self.account, self.nb_index) = place;
        self.saved_key_present = true;
        self.view.onboarding.saved_key_present = true;
        self.view.onboarding.saved_key_from_backup = false;
        self.view.ui.screen = Route::Onboarding;
        self.view.ui.status = crate::copy::stored_not_opened().into();
    }

    /// Cancel, and Back: the key is wiped, and nothing else has changed. `false`:
    /// none was waiting.
    pub(in crate::app) fn cancel_restore(&mut self) -> bool {
        let waited = self.keys.cloud.restore.take().is_some();
        if waited {
            println!("cb: restore dropped");
        }
        waited
    }

    /// The time limit of the restore number `turn`.
    pub(in crate::app) fn restore_timed_out(&mut self, turn: u64) {
        if turn == self.keys.cloud.restore_turn && self.cancel_restore() {
            self.view.ui.status = crate::copy::RESTORE_ENDED.into();
        }
    }

    /// It waits on Welcome only, and not once the app was away.
    fn settle_restore(&mut self) {
        let waits = self.view.ui.screen == Route::Onboarding && self.ident.is_none() && self.welcome_busy == WelcomeBusy::Idle;
        let wiped = self.keys.cloud.restore.as_ref().is_some_and(|r| r.held.is_empty());
        let dropped = (wiped || !waits) && self.cancel_restore();
        if dropped && waits {
            self.view.ui.status = crate::copy::RESTORE_ENDED.into(); // the app was away
        }
    }

    /// Whether the restore that runs may store `text`: only on a phone that still has
    /// no key, for certain. Then it writes over nothing, and there is nothing to ask;
    /// else no answer that was given to another question counts for it
    /// ([`State::may_store_seed`]). `None`: no restore runs.
    pub(in crate::app) fn restore_may_store(&self, text: &str) -> Option<bool> {
        let id = self.keys.cloud.restoring?;
        Some(id == backup_id(text) && !self.view.onboarding.key_lost && Vault::here().item_present() == Ok(false))
    }
}
