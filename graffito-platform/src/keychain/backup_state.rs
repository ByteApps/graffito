//! The words of the cloud backup that the shell sees: on every platform, and
//! also while the `block-store` feature is off, when nothing but
//! [`super::cloud_backup_kind`] and the carried fields matters.

use super::backup_record::BackupId;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Which cloud backup of the key this build has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudBackupKind {
    IcloudKeychain,
    BlockStore,
    None,
}

/// Whether a backup can be written now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CloudAvailability {
    /// The service is there, says that a backup is end-to-end encrypted, and the
    /// phone has a screen lock.
    Available,
    /// The service is there and the phone has no screen lock. The only answer that
    /// may end in a clear nobody asked for.
    NoScreenLock,
    /// A lock is set and the service says "not end-to-end encrypted": also its
    /// normal answer right after a restore. No verdict.
    NotReady,
    /// No Google Play services, or no bridge to them. For iCloud: not signed in.
    NoPlayServices,
    /// No answer.
    Unknown,
}

impl CloudAvailability {
    /// `Available`, `NoScreenLock` or `NotReady`: a clear may be sent.
    pub fn answered(self) -> bool {
        matches!(self, Self::Available | Self::NoScreenLock | Self::NotReady)
    }

    /// The word in a log line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Available => "available",
            Self::NoScreenLock => "no-screen-lock",
            Self::NotReady => "not-ready",
            Self::NoPlayServices => "no-play-services",
            Self::Unknown => "unknown",
        }
    }
}

/// What the last read of the entry found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupEntryState {
    /// Not read yet, or the last read gave no answer: a record may be there.
    Unread,
    /// No entry.
    None,
    /// The record of the key with this id.
    Live(BackupId),
    /// A record this build cannot read, by its token: perhaps of a newer build, also
    /// where it begins like ours.
    Foreign(BackupId),
    Cleared,
    /// iCloud: an item syncs. Which key it holds is not known.
    Synced,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackupStamp {
    pub availability: CloudAvailability,
    pub state: BackupEntryState,
    /// `false` until the first probe has ended.
    pub fresh: bool,
}

impl BackupStamp {
    pub(super) const UNASKED: BackupStamp =
        BackupStamp { availability: CloudAvailability::Unknown, state: BackupEntryState::Unread, fresh: false };
}

/// The last stamp of each account. No I/O.
pub(super) struct Stamps(Mutex<BTreeMap<String, (BackupStamp, u64)>>);

impl Stamps {
    pub(super) const fn new() -> Self {
        Stamps(Mutex::new(BTreeMap::new()))
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, (BackupStamp, u64)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn get(&self, account: &str) -> BackupStamp {
        self.lock().get(account).map_or(BackupStamp::UNASKED, |s| s.0)
    }

    /// Whatever a probe that is still running finds is older than this.
    pub(super) fn publish(&self, account: &str, stamp: BackupStamp) {
        let mut all = self.lock();
        let turn = all.get(account).map_or(0, |s| s.1);
        all.insert(account.to_string(), (stamp, turn + 1));
    }

    /// Run `probe`, which gets the stamp before it, and publish what it found,
    /// unless something was published meanwhile: then that is the answer.
    pub(super) fn refresh(&self, account: &str, probe: impl FnOnce(BackupStamp) -> BackupStamp) -> BackupStamp {
        let (before, turn) = self.lock().get(account).copied().unwrap_or((BackupStamp::UNASKED, 0));
        let found = probe(before);
        let mut all = self.lock();
        match all.get(account) {
            Some((newer, now)) if *now != turn => *newer,
            _ => {
                all.insert(account.to_string(), (found, turn + 1));
                found
            }
        }
    }
}

/// Where a restored key was read, which decides whether it has to be stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    Local,
    Backup,
}

/// [`super::cloud_backup_read_verified`]: there is no record to restore, or not a
/// whole one.
pub const BACKUP_DAMAGED: &str = "backup damaged";
/// [`super::cloud_backup_read_verified`]: the read gave no answer; trying again may
/// help.
pub const BACKUP_NO_ANSWER: &str = "the backup gave no answer";

/// How a write ended. Only [`Self::Failed`] is a failed write; after everything
/// else that is not [`Self::Stored`] the user's choice stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupWrite {
    /// The store ended well and the entry reads back byte for byte.
    Stored,
    /// Nothing was sent, or the service refused it as "not now".
    NotNow(CloudAvailability),
    /// Nothing was sent: the entry is another key's, or foreign, and nobody has
    /// agreed to replace it.
    OtherRecord(BackupId),
    /// Nothing was sent: this text cannot be kept in a record.
    NotAKeyText,
    /// Nothing was sent: right before the store the caller no longer wanted it.
    Overtaken,
    /// The store ended well, but the entry does not read back as written, or
    /// could not be read.
    NotReadBack,
    /// No answer in time. The store is held and may still land
    /// ([`LateStore`]).
    Pending,
    /// The connection was lost: it may or may not have landed. The stamp has what
    /// the entry held right after.
    Unsettled,
    /// The service refused, with its status code if there was one.
    Failed(Option<i32>),
}

/// How a clear ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackupClear {
    /// The tombstone was stored and reads back byte for byte.
    Cleared,
    /// Nothing was sent: the entry is not a record this clear is for.
    NothingToClear,
    /// Nothing was sent: the saved key of this phone did not open, or is not the
    /// one the clear is for, so the record may be the only copy.
    OwnKeyNotOpen,
    /// Nothing was sent: right before the store the caller no longer wanted it.
    Overtaken,
    /// Nothing was sent: no answer, or a clear for [`ClearFor::LockGone`] on a phone
    /// that has a screen lock.
    NotNow(CloudAvailability),
    NotReadBack,
    Pending,
    Unsettled,
    Failed(Option<i32>),
}

/// Whose record a clear is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearFor {
    /// This phone's own key, whose backup the user has turned off. Its saved item is
    /// opened silently right before the store and has to be this very key.
    TurnedOff,
    /// This phone's own key, with the backup still wanted, because the screen lock is
    /// gone. As [`Self::TurnedOff`], and only if the clear's own check still finds no
    /// screen lock: with one again, "not ready" included, the copy stays.
    LockGone,
    /// A record the user agreed to remove (`key_backup_removed`).
    Removed,
}

impl ClearFor {
    /// For the key this phone has, which has to open before its record goes.
    pub fn own_key(self) -> bool {
        self != ClearFor::Removed
    }
}

/// A store that was not answered in time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LateStore {
    None,
    /// Still unanswered: every other call is refused.
    Pending,
    /// It has ended since, well or not. Stays until the next store.
    Ended { well: bool },
}

/// Set before a store is sent, until a read shows that nothing is left to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsettled {
    Write(BackupId),
    Clear(BackupId),
}

/// The backup fields of `config.json`. None of them is secret, and none is ever
/// shown or logged. Section 2 of the plan has their meaning and the rules for
/// changing them; the shell owns those.
///
/// A build of any other backup kind carries them through unchanged: what
/// [`Self::load`] read, [`Self::save_into`] writes back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupFields {
    /// The key the choice below is for.
    pub key_backup_id: Option<BackupId>,
    /// The user's choice for that key. `None`: no choice, which never clears.
    pub key_cloud_backup: Option<bool>,
    pub key_backup_written_here: Option<BackupId>,
    /// Ids and foreign tokens the user agreed to remove.
    pub key_backup_removed: Vec<BackupId>,
    pub key_backup_replacing: Option<BackupId>,
    pub key_backup_cleared_here: Option<BackupId>,
    pub key_backup_suspended_off: Option<BackupId>,
    pub key_backup_unsettled: Option<Unsettled>,
    pub key_backup_ask: Option<BackupId>,
}

impl BackupFields {
    /// From the whole of `config.json`. A value this build cannot read counts as
    /// absent.
    pub fn load(config: &Value) -> BackupFields {
        let id = |name: &str| config[name].as_str().and_then(BackupId::from_hex);
        let unsettled = config["key_backup_unsettled"].as_str().and_then(|s| {
            let (what, id) = s.split_once(':')?;
            let id = BackupId::from_hex(id)?;
            match what {
                "write" => Some(Unsettled::Write(id)),
                "clear" => Some(Unsettled::Clear(id)),
                _ => None,
            }
        });
        let removed = config["key_backup_removed"].as_array().map(Vec::as_slice).unwrap_or_default();
        BackupFields {
            key_backup_id: id("key_backup_id"),
            key_cloud_backup: config["key_cloud_backup"].as_bool(),
            key_backup_written_here: id("key_backup_written_here"),
            key_backup_removed: removed.iter().filter_map(|v| BackupId::from_hex(v.as_str()?)).collect(),
            key_backup_replacing: id("key_backup_replacing"),
            key_backup_cleared_here: id("key_backup_cleared_here"),
            key_backup_suspended_off: id("key_backup_suspended_off"),
            key_backup_unsettled: unsettled,
            key_backup_ask: id("key_backup_ask"),
        }
    }

    /// Into the payload of `config.json`. What is not set is not there afterwards,
    /// also when the payload still had it, and never written as `false` or empty.
    pub fn save_into(&self, config: &mut Map<String, Value>) {
        for name in ["key_cloud_backup", "key_backup_removed", "key_backup_unsettled"] {
            config.remove(name);
        }
        let ids = [
            ("key_backup_id", self.key_backup_id),
            ("key_backup_written_here", self.key_backup_written_here),
            ("key_backup_replacing", self.key_backup_replacing),
            ("key_backup_cleared_here", self.key_backup_cleared_here),
            ("key_backup_suspended_off", self.key_backup_suspended_off),
            ("key_backup_ask", self.key_backup_ask),
        ];
        for (name, id) in ids {
            match id {
                Some(id) => config.insert(name.into(), id.to_hex().into()),
                None => config.remove(name),
            };
        }
        if let Some(on) = self.key_cloud_backup {
            config.insert("key_cloud_backup".into(), on.into());
        }
        if !self.key_backup_removed.is_empty() {
            let all: Vec<String> = self.key_backup_removed.iter().map(|id| id.to_hex()).collect();
            config.insert("key_backup_removed".into(), all.into());
        }
        if let Some(unsettled) = self.key_backup_unsettled {
            let (what, id) = match unsettled {
                Unsettled::Write(id) => ("write", id),
                Unsettled::Clear(id) => ("clear", id),
            };
            config.insert("key_backup_unsettled".into(), format!("{what}:{}", id.to_hex()).into());
        }
    }
}

#[cfg(test)]
mod tests;
