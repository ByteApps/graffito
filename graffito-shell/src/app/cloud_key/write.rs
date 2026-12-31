//! The writing side of the key's cloud backup: when its record is stored, when it is
//! cleared, and the user's choices about it. `docs/plans/android-cloud-backup.md`,
//! section 3, has the rules.
//!
//! - [`next_job`] is the whole policy, a function of what is known. The driver asks it
//!   before every publish ([`State::drive_backup`]), so nothing else starts a store.
//! - One question or one job runs at a time ([`super::Probe`]), on a worker.
//! - Before a job is sent, the marker that names it is on disk, or nothing is sent.
//! - A worker asks once more right before its store whether a choice came in between.
//! - A write takes the key from this phone's own key store, on the worker, and only the
//!   key it is for: the shell thread hands out none.
//! - "No choice" never stores and never clears. A write that fails ends in it, never in
//!   an off that nobody chose.

use super::*;
use crate::copy;
use crate::CloudBackupAskAnswer as Answer;
use keychain::{BackupClear, BackupWrite, ClearFor};
use std::sync::atomic::AtomicU64;

/// Stores for one key that did not read back, in one process, before it gives up.
const MISSES: u8 = 3;
/// Jobs in a row without a new question, so that no mistake here can store for ever.
const IN_A_ROW: u8 = 4;
/// How often a held store is looked for by itself, after 2, 4, 8, ... seconds.
const LOOKS: u8 = 5;

/// One store. Copies of ids only, never key text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Job {
    /// The record of this phone's own key, over the record `ack` if that is there.
    Write { id: BackupId, ack: Option<BackupId> },
    /// The tombstone. `anyway`: also where nothing is left to clear.
    Clear { id: BackupId, why: ClearFor, anyway: bool },
}

impl Job {
    fn marker(self) -> Unsettled {
        match self {
            Job::Write { id, .. } => Unsettled::Write(id),
            Job::Clear { id, .. } => Unsettled::Clear(id),
        }
    }
}

/// How it ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Ended {
    Wrote(BackupWrite),
    /// Nothing was sent: this phone's saved key did not open, or is another one.
    KeyNotOpen,
    Cleared(BackupClear),
}

/// What [`next_job`] knows.
#[derive(Clone, Copy)]
pub(in crate::app) struct Look<'a> {
    pub fields: &'a BackupFields,
    pub stamp: BackupStamp,
    /// The key that was opened in this process.
    pub verified: Option<BackupId>,
    /// The saved key is lost, or did not open a moment ago: the record may be the only
    /// copy of it.
    pub shut: bool,
    /// The marker comes from an earlier process, whose store may still land, and no store
    /// of this one has ended well.
    pub inherited: bool,
    /// The record the user has just agreed to replace.
    pub ack: Option<BackupId>,
    /// [`MISSES`].
    pub gave_up: bool,
}

/// What the user chose for the bound key. `None`: nothing, also while the one question
/// about it is open.
fn choice(f: &BackupFields) -> Option<(BackupId, bool)> {
    let (id, on) = (f.key_backup_id?, f.key_cloud_backup?);
    (on || f.key_backup_ask != Some(id)).then_some((id, on))
}

/// The one store that is due, if any.
pub(in crate::app) fn next_job(l: &Look) -> Option<Job> {
    let (f, state, availability) = (l.fields, l.stamp.state, l.stamp.availability);
    if !l.stamp.fresh || !availability.answered() || matches!(state, Entry::Unread | Entry::Synced) {
        return None;
    }
    let listed = |id: &BackupId| f.key_backup_removed.contains(id);
    let named = match state {
        Entry::Live(id) | Entry::Foreign(id) => Some(id),
        _ => None,
    };
    let own = choice(f).filter(|_| !l.shut);
    let left_behind = l.inherited && f.key_backup_unsettled.is_some();

    if let Some((id, true)) = own.filter(|_| availability == Availability::Available && !l.gave_up) {
        let free = named.is_none_or(|there| there == id || listed(&there) || l.ack == Some(there));
        let done = state == Entry::Live(id) && f.key_backup_written_here == Some(id) && !left_behind;
        if l.verified == Some(id) && free && !done {
            return Some(Job::Write { id, ack: l.ack });
        }
    }
    if let Some(id) = named.filter(listed) {
        return Some(Job::Clear { id, why: ClearFor::Removed, anyway: false });
    }
    let nothing_there = matches!(state, Entry::None | Entry::Cleared);
    if let Some((id, on)) = own {
        let why = match on {
            false => Some(ClearFor::TurnedOff),
            true => (availability == Availability::NoScreenLock).then_some(ClearFor::LockGone),
        };
        if let Some(why) = why.filter(|_| state == Entry::Live(id) || (left_behind && nothing_there)) {
            return Some(Job::Clear { id, why, anyway: left_behind });
        }
    }
    match f.key_backup_unsettled {
        Some(Unsettled::Clear(id)) if left_behind && nothing_there && listed(&id) => {
            Some(Job::Clear { id, why: ClearFor::Removed, anyway: true })
        }
        _ => None,
    }
}

/// No rule would store over this entry, now or once the check, the key and the user's
/// unlock allow it: the marker has done its work.
fn is_settled(l: &Look) -> bool {
    let availability = match l.stamp.availability {
        Availability::NoScreenLock => Availability::NoScreenLock,
        _ => Availability::Available,
    };
    let later = Look {
        stamp: BackupStamp { availability, ..l.stamp },
        verified: l.fields.key_backup_id,
        shut: false,
        gave_up: false,
        ..*l
    };
    l.stamp.availability.answered() && !l.inherited && l.stamp.state != Entry::Unread && next_job(&later).is_none()
}

/// The fields once the user has chosen for `id`, the key that is open. `None`: no choice.
/// `now`: a backup can be written; else an on waits, and has no marker of its own yet.
pub(in crate::app) fn with_choice(f: &BackupFields, id: BackupId, on: Option<bool>, now: bool) -> BackupFields {
    let mut f = match f.key_backup_id == Some(id) {
        true => f.clone(),
        // The save of the unlock failed.
        false => bound(f, id, Bind::Unlocked, Availability::Unknown),
    };
    f.key_cloud_backup = on;
    f.key_backup_ask = None;
    match on {
        Some(true) => {
            f.key_backup_removed.retain(|listed| *listed != id);
            if now {
                f.key_backup_unsettled = Some(Unsettled::Write(id));
            }
        }
        Some(false) => f.key_backup_unsettled = Some(Unsettled::Clear(id)),
        None => {}
    }
    f
}

/// The fields once this phone's key is erased. `erased`: its id, for the backup goes too;
/// `None` for one that is lost or did not open, whose record may be the only copy and stays.
pub(in crate::app) fn unbound(f: &BackupFields, erased: Option<BackupId>) -> BackupFields {
    let mut removed = f.key_backup_removed.clone();
    if let Some(id) = erased.filter(|id| !removed.contains(id)) {
        removed.push(id);
    }
    let suspended = match f.key_backup_id {
        Some(id) if erased.is_none() => turned_off(f, id).then_some(id),
        Some(_) => None,
        None => f.key_backup_suspended_off,
    };
    let left = f.key_backup_unsettled.filter(|m| {
        let (Unsettled::Write(of) | Unsettled::Clear(of)) = m;
        Some(*of) != f.key_backup_id || removed.contains(of)
    });
    BackupFields {
        key_backup_removed: removed,
        key_backup_cleared_here: f.key_backup_cleared_here,
        key_backup_suspended_off: suspended,
        key_backup_unsettled: erased.map(Unsettled::Clear).or(left),
        ..Default::default()
    }
}

/// What the queue remembers. In memory only: a new process starts from the marker.
#[derive(Default)]
pub(super) struct Queue {
    /// Goes up with every change of the fields. A worker sends nothing for an old one.
    turn: Arc<AtomicU64>,
    /// [`Look::inherited`], whether or not the marker is set anew meanwhile.
    inherited: bool,
    /// The fields hold the bind of a stored key that no save is known to have written.
    pub(super) bind_is_due: bool,
    /// The entry was read after the marker was set.
    read_since: bool,
    /// Nothing more by itself until the next question or a choice.
    rest: bool,
    in_a_row: u8,
    misses: u8,
    /// The saved key did not open for a job, and how often.
    shut: (bool, u8),
    /// The next write is the user's own: refused, it asks, and a failure is said.
    pub(super) by_user: bool,
    ack: Option<BackupId>,
    looks: u8,
    /// The entry was read since the screen lock was seen to be gone.
    read_without_lock: bool,
    /// The record that the open question is about.
    asked_about: Option<BackupId>,
    /// The backup of the open key is on and nobody was asked about another record: if one
    /// is in its place, say so, once.
    pub(super) tell_if_kept_out: bool,
    /// The one question was shown and is not to come back in this process.
    ask_is_over: bool,
}

/// How long a confirmed erase waits for the look at the saved key.
const ERASE_LOOK_WAIT: Duration = Duration::from_secs(10);

impl Queue {
    /// At the start: a marker on disk is an earlier process's.
    pub(super) fn of(fields: &BackupFields) -> Queue {
        Queue { inherited: fields.key_backup_unsettled.is_some(), ..Default::default() }
    }

    /// A choice, or another key: what went wrong before does not count for it.
    pub(super) fn start_anew(&mut self) {
        self.turn.fetch_add(1, Ordering::SeqCst);
        (self.rest, self.in_a_row, self.misses, self.shut) = (false, 0, 0, (false, 0));
        (self.read_since, self.ack) = (false, None);
    }

    /// The saved key opened, so it opens for a job too. `other`: not the one before.
    pub(super) fn key_opened(&mut self, other: bool) {
        match other {
            true => self.start_anew(),
            false => self.shut = (false, 0),
        }
    }

    /// The question of a worker is answered: one more try for what did not go well.
    fn answered(&mut self) {
        (self.rest, self.in_a_row) = (false, 0);
        if self.shut.1 < MISSES {
            self.shut.0 = false;
        }
    }
}

impl State {
    fn look(&self, stamp: BackupStamp) -> Look<'_> {
        let c = &self.keys.cloud;
        Look {
            fields: &c.fields,
            stamp,
            verified: c.verified.filter(|_| self.ident.is_some()),
            shut: c.queue.shut.0 || self.view.onboarding.key_lost,
            inherited: c.queue.inherited,
            ack: c.queue.ack,
            gave_up: c.queue.misses >= MISSES,
        }
    }

    /// Before every publish: start what is due, or take the marker off once a read shows
    /// that nothing is.
    pub(super) fn drive_backup(&mut self, vault: &Vault, stamp: BackupStamp) {
        self.tell_kept_out(stamp);
        let queue = &self.keys.cloud.queue;
        if self.keys.cloud.probe != Probe::Idle || queue.rest {
            return;
        }
        if let Some(job) = next_job(&self.look(stamp)) {
            return self.send_backup_job(vault.clone(), job);
        }
        if self.keys.cloud.fields.key_backup_unsettled.is_none() || !stamp.availability.answered() {
            return;
        }
        if !queue.read_since {
            return self.ask_backup(vault.clone(), true);
        }
        let fields = self.settled_fields(self.keys.cloud.fields.clone(), stamp);
        self.save_after_job(fields);
    }

    fn tell_kept_out(&mut self, stamp: BackupStamp) {
        let on = choice(&self.keys.cloud.fields).is_some_and(|c| c.1);
        let other = self.others_record(stamp).filter(|there| self.keys.cloud.queue.ack != Some(*there));
        let kept_out = on && stamp.fresh && self.backup_key().is_some() && other.is_some();
        if self.keys.cloud.queue.tell_if_kept_out && kept_out {
            self.keys.cloud.queue.tell_if_kept_out = false;
            let unreadable = matches!(stamp.state, Entry::Foreign(_));
            show_toast(&mut self.view, if unreadable { copy::GOOGLE_NOT_BACKED_UP_UNREADABLE } else { copy::GOOGLE_NOT_BACKED_UP });
        }
    }

    /// `fields` without the marker, if the entry leaves nothing to do.
    fn settled_fields(&self, mut fields: BackupFields, stamp: BackupStamp) -> BackupFields {
        if fields.key_backup_unsettled.is_some() && is_settled(&Look { fields: &fields, ..self.look(stamp) }) {
            if let (Some(Unsettled::Clear(id)), Entry::Cleared) = (fields.key_backup_unsettled, stamp.state) {
                fields.key_backup_cleared_here = Some(id);
            }
            fields.key_backup_unsettled = None;
        }
        fields
    }

    fn save_after_job(&mut self, fields: BackupFields) {
        if fields == self.keys.cloud.fields {
            return;
        }
        if let Err(e) = self.save_backup_fields(fields) {
            println!("cb: cloud backup config err={:?}", e.kind());
            self.keys.cloud.queue.rest = true; // memory is as the disk: the next question sees it again
        }
    }

    /// The marker is on disk before anything is sent, and with it a binding whose own
    /// save failed.
    fn send_backup_job(&mut self, vault: Vault, job: Job) {
        let c = &mut self.keys.cloud;
        c.queue.in_a_row += 1;
        if c.queue.in_a_row > IN_A_ROW {
            println!("cb: cloud backup rests");
            c.queue.rest = true;
            return;
        }
        let fields = BackupFields { key_backup_unsettled: Some(job.marker()), ..c.fields.clone() };
        if fields != c.fields || c.queue.bind_is_due {
            if let Err(e) = self.save_backup_fields(fields) {
                println!("cb: cloud backup marker err={:?}", e.kind());
                self.keys.cloud.queue.rest = true;
                return;
            }
        }
        let c = &mut self.keys.cloud;
        c.queue.read_since = false;
        c.probe = Probe::Running { again: false, entry: true };
        let (turn, mine) = (c.queue.turn.clone(), c.queue.turn.load(Ordering::SeqCst));
        let removed = c.fields.key_backup_removed.clone();
        let run = move || vault.run(job, &removed, || turn.load(Ordering::SeqCst) == mine);
        boot_keys::run_backup_job(&self.poster, run, move |s, ended| s.backup_job_ended(job, ended));
    }

    /// `None`: the worker failed, so it is not known whether anything was sent.
    fn backup_job_ended(&mut self, job: Job, ended: Option<Ended>) {
        let again = matches!(self.keys.cloud.probe, Probe::Running { again: true, .. });
        self.keys.cloud.probe = Probe::Idle;
        let stamp = Vault::here().stamp();
        let mut fields = self.keys.cloud.fields.clone();
        let queue = &mut self.keys.cloud.queue;
        queue.read_since = ended.is_some() && stamp.state != Entry::Unread;
        let by_user = queue.by_user;
        let (mut failed, mut not_known) = (false, false);
        let (mut toast, mut replace) = (None, None);
        match (job, ended) {
            (_, None) => queue.rest = true,
            (job, Some(Ended::KeyNotOpen | Ended::Cleared(BackupClear::OwnKeyNotOpen))) => {
                queue.shut = (true, queue.shut.1.saturating_add(1));
                if let Job::Write { id, .. } = job {
                    failed = by_user && fields.key_backup_id == Some(id) && fields.key_cloud_backup == Some(true);
                    queue.by_user = false;
                }
            }
            (Job::Write { id, .. }, Some(Ended::Wrote(did))) => {
                let still = fields.key_backup_id == Some(id) && fields.key_cloud_backup == Some(true);
                match did {
                    BackupWrite::Stored => {
                        (queue.inherited, queue.misses, queue.ack, queue.by_user) = (false, 0, None, false);
                        queue.tell_if_kept_out = false;
                        if still && !by_user && fields.key_backup_cleared_here == Some(id) {
                            toast = Some(copy::GOOGLE_BACK_ON);
                        }
                        if fields.key_backup_id == Some(id) {
                            fields.key_backup_written_here = Some(id);
                            fields.key_backup_cleared_here.take_if(|cleared| *cleared == id);
                        }
                    }
                    BackupWrite::Overtaken => {}
                    BackupWrite::NotNow(availability) => queue.rest = !availability.answered(),
                    BackupWrite::OtherRecord(other) => {
                        (queue.ack, queue.by_user) = (None, false);
                        if still && by_user {
                            fields.key_cloud_backup = None;
                            replace = Some(other);
                        }
                    }
                    BackupWrite::NotAKeyText | BackupWrite::Failed(_) => {
                        (queue.ack, queue.by_user, queue.rest) = (None, false, true);
                        // No choice: an off would be one, and could clear a record later.
                        if still {
                            fields.key_cloud_backup = None;
                        }
                        failed = still;
                    }
                    BackupWrite::NotReadBack | BackupWrite::Pending | BackupWrite::Unsettled => {
                        // Not read back: the store itself has ended well.
                        queue.inherited &= did != BackupWrite::NotReadBack;
                        queue.misses += 1;
                        queue.rest = true;
                        not_known = still && queue.misses == MISSES;
                    }
                }
            }
            (Job::Clear { id, why, .. }, Some(Ended::Cleared(did))) => match did {
                BackupClear::Cleared => {
                    queue.inherited = false;
                    let about_own = fields.key_backup_cleared_here.is_some_and(|c| fields.key_backup_id == Some(c));
                    if why.own_key() || !about_own {
                        fields.key_backup_cleared_here = Some(id);
                    }
                    fields.key_backup_written_here.take_if(|written| *written == id);
                    if why == ClearFor::LockGone {
                        toast = Some(copy::GOOGLE_NO_LOCK_SNACKBAR);
                    }
                }
                BackupClear::NothingToClear | BackupClear::Overtaken | BackupClear::OwnKeyNotOpen => {}
                BackupClear::NotNow(availability) => queue.rest = !availability.answered(),
                BackupClear::NotReadBack => (queue.inherited, queue.rest) = (false, true),
                BackupClear::Pending | BackupClear::Unsettled | BackupClear::Failed(_) => queue.rest = true,
            },
            (Job::Write { .. }, Some(Ended::Cleared(_))) | (Job::Clear { .. }, Some(Ended::Wrote(_))) => {
                debug_assert!(false, "the answer of another job");
                queue.rest = true;
            }
        }
        if self.keys.cloud.queue.read_since {
            fields = self.settled_fields(fields, stamp);
        }
        self.save_after_job(fields);
        if let Some(other) = replace.filter(|_| self.ident.is_some()) {
            self.ask_to_replace_backup(other);
        }
        let text = match (failed, not_known) {
            (true, _) => Some(copy::GOOGLE_TURN_ON_FAILED),
            (_, true) => Some(copy::GOOGLE_NOT_KNOWN), // it may have landed, and the choice stays on
            _ => toast,
        };
        if let Some(text) = text {
            show_toast(&mut self.view, text);
        }
        self.look_for_held_store(stamp);
        if again {
            self.on_refresh_cloud_backup();
        }
    }

    /// The entry could not be read, perhaps because a store is held: look again by
    /// itself a few times, and after that whenever the app comes back.
    fn look_for_held_store(&mut self, stamp: BackupStamp) {
        let queue = &mut self.keys.cloud.queue;
        if stamp.state != Entry::Unread {
            queue.looks = 0;
        } else if self.keys.cloud.fields.key_backup_unsettled.is_some() && queue.looks < LOOKS {
            queue.looks += 1;
            let wait = Duration::from_secs(1 << queue.looks);
            boot_keys::look_at_backup_after(&self.poster, wait);
        }
    }

    /// A worker's question is answered; `entry`: it read the entry, `well`: it did not
    /// fail itself.
    pub(super) fn backup_question_answered(&mut self, vault: Vault, entry: bool, well: bool) {
        let stamp = vault.stamp();
        let queue = &mut self.keys.cloud.queue;
        queue.answered();
        queue.rest = !well || (entry && stamp.state == Entry::Unread); // else asked again for ever
        if !well {
            return;
        }
        queue.read_since |= entry && stamp.state != Entry::Unread;
        let no_lock = stamp.availability == Availability::NoScreenLock;
        let read = no_lock && (queue.read_without_lock || entry);
        queue.read_without_lock = no_lock;
        self.look_for_held_store(stamp);
        // The lock is gone: is a record there that has to go? The last read may be old.
        let on = choice(&self.keys.cloud.fields).is_some_and(|c| c.1);
        if no_lock && !read && on && self.keys.cloud.probe == Probe::Idle && next_job(&self.look(stamp)).is_none() {
            self.ask_backup(vault, true);
        }
    }

    // ---- the choices ----

    /// The open wallet's key, if a choice can be made about its backup.
    fn backup_key(&self) -> Option<BackupId> {
        self.keys.cloud.verified.filter(|_| self.ident.is_some() && !self.view.onboarding.key_lost)
    }

    /// Another key's or a foreign record that nobody has agreed to remove.
    fn others_record(&self, stamp: BackupStamp) -> Option<BackupId> {
        match stamp.state {
            Entry::Live(id) | Entry::Foreign(id) => {
                (Some(id) != self.keys.cloud.verified && !self.keys.cloud.is_listed(id)).then_some(id)
            }
            _ => None,
        }
    }

    /// Save the choice; the next publish starts what it asks for, or a later one, once a
    /// backup can be written. `false`: not saved, and the user is told.
    fn choose_backup(&mut self, id: BackupId, on: Option<bool>) -> bool {
        let now = self.backup_available();
        let fields = with_choice(&self.keys.cloud.fields, id, on, now);
        if let Err(e) = self.save_backup_fields(fields) {
            println!("cb: cloud backup choice err={:?}", e.kind());
            let line = if on == Some(true) { copy::GOOGLE_TURN_ON_FAILED } else { copy::GOOGLE_CHOICE_NOT_SAVED };
            if on.is_some() {
                show_toast(&mut self.view, line);
            }
            return false;
        }
        println!("cb: cloud backup choice={}", on.map_or("none", |on| if on { "on" } else { "off" }));
        let queue = &mut self.keys.cloud.queue;
        queue.start_anew();
        // What waits is written much later, and then no question opens by itself.
        queue.by_user = on == Some(true) && now;
        queue.tell_if_kept_out = on == Some(true) && !now;
        true
    }

    /// The switch with a wallet open, and "Back up" of the one question. The saved key is
    /// not touched, and the switch shows what is, not what was tapped. A yes counts too
    /// when the check no longer says one: the write waits for it.
    pub(super) fn switch_backup(&mut self, on: bool) {
        let stamp = Vault::here().stamp();
        let Some(id) = self.backup_key() else { return };
        match self.others_record(stamp).filter(|_| on && self.backup_available()) {
            Some(other) => self.ask_to_replace_backup(other),
            None => drop(self.choose_backup(id, Some(on))),
        }
    }

    fn ask_to_replace_backup(&mut self, other: BackupId) {
        self.keys.cloud.queue.asked_about = Some(other);
        self.view.ui.show_replace_cloud_backup = true;
    }

    /// `UiAction::ConfirmReplaceCloudBackup`: the choice is saved first, then the write
    /// may replace that one record. Another one that came meanwhile is asked about anew.
    pub(in crate::app) fn on_confirm_replace_backup(&mut self) {
        if !std::mem::take(&mut self.view.ui.show_replace_cloud_backup) {
            return;
        }
        let other = self.keys.cloud.queue.asked_about.take();
        if let Some(id) = self.backup_key() {
            if self.choose_backup(id, Some(true)) {
                self.keys.cloud.queue.ack = other;
            }
        }
    }

    /// `UiAction::RemoveOtherCloudBackup`: asks.
    pub(in crate::app) fn on_remove_other_backup(&mut self) {
        let other = self.others_record(Vault::here().stamp()).filter(|_| self.backup_key().is_some());
        if other.is_some() {
            self.keys.cloud.queue.asked_about = other;
            self.view.ui.show_remove_other_cloud_backup = true;
        }
    }

    pub(in crate::app) fn on_confirm_remove_other_backup(&mut self) {
        if !std::mem::take(&mut self.view.ui.show_remove_other_cloud_backup) {
            return;
        }
        let Some(other) = self.keys.cloud.queue.asked_about.take() else { return };
        if self.backup_key().is_none() || Some(other) == self.keys.cloud.verified {
            return;
        }
        let mut fields = self.keys.cloud.fields.clone();
        if !fields.key_backup_removed.contains(&other) {
            fields.key_backup_removed.push(other);
        }
        fields.key_backup_unsettled = Some(Unsettled::Clear(other));
        match self.save_backup_fields(fields) {
            Ok(()) => self.keys.cloud.queue.start_anew(),
            Err(e) => {
                println!("cb: cloud backup remove err={:?}", e.kind());
                show_toast(&mut self.view, copy::GOOGLE_CHOICE_NOT_SAVED);
            }
        }
    }

    pub(in crate::app) fn on_cancel_backup_question(&mut self) {
        self.view.ui.show_replace_cloud_backup = false;
        self.view.ui.show_remove_other_cloud_backup = false;
        self.keys.cloud.queue.asked_about = None;
    }

    /// `UiAction::KeepCloudBackupOff`, where it is offered.
    pub(in crate::app) fn on_keep_backup_off(&mut self) {
        if let Some(id) = self.backup_key().filter(|_| self.view.ui.cloud_backup_can_keep_off) {
            self.choose_backup(id, Some(false));
        }
    }

    // ---- the one question ----

    /// Over the notebooks list, once, for a key that was made before a backup could be
    /// written. It starts no question to the backup of its own.
    fn show_backup_ask(&mut self, stamp: BackupStamp) {
        let c = &self.keys.cloud;
        let about = c.fields.key_backup_ask.filter(|id| Some(*id) == c.fields.key_backup_id && Some(*id) == self.backup_key());
        let here = matches!(self.view.ui.screen, Route::Notebooks | Route::NbkList) && about.is_some();
        if self.view.ui.show_cloud_backup_ask {
            self.view.ui.show_cloud_backup_ask = here;
            return;
        }
        let waits = self.keys.pending_unlock.is_some() || self.keys.person_ask.is_some();
        let ready = stamp.fresh && stamp.availability == Availability::Available;
        if here && ready && !waits && !c.queue.ask_is_over && unlock::dialogs(&self.view).is_empty() {
            let there = stamp.state == Entry::Live(about.expect("`here`"));
            self.view.ui.show_cloud_backup_ask = true;
            self.view.ui.cloud_backup_ask_body = if there { copy::GOOGLE_ASK_BODY_COPY_THERE } else { copy::GOOGLE_ASK_BODY }.into();
        }
    }

    /// The open wallet's key is `text`, and the question about it is not answered.
    #[cfg(test)]
    pub(in crate::app) fn owe_backup_ask_for_test(&mut self, text: &str) {
        let id = backup_id(text);
        self.keys.cloud.verified = Some(id);
        self.keys.cloud.fields =
            BackupFields { key_backup_id: Some(id), key_cloud_backup: Some(false), key_backup_ask: Some(id), ..Default::default() };
    }

    /// Every answer counts as asked. Only "No thanks" under the text that names a copy is
    /// an off.
    pub(in crate::app) fn on_answer_backup_ask(&mut self, answer: Answer) {
        if !std::mem::take(&mut self.view.ui.show_cloud_backup_ask) {
            return;
        }
        self.keys.cloud.queue.ask_is_over = true;
        let named_a_copy = self.view.ui.cloud_backup_ask_body == copy::GOOGLE_ASK_BODY_COPY_THERE;
        let Some(id) = self.backup_key() else { return };
        let stamp = Vault::here().stamp();
        match answer {
            Answer::BackUp => {
                if self.backup_available() && self.others_record(stamp).is_some() {
                    self.choose_backup(id, None);
                }
                self.switch_backup(true); // another key's record is asked about first
            }
            Answer::NoThanks if named_a_copy => drop(self.choose_backup(id, Some(false))),
            Answer::NoThanks | Answer::Dismissed => drop(self.choose_backup(id, None)),
        }
    }

    // ---- the erase ----

    /// The key that is saved on this phone, as far as it was ever seen here.
    fn saved_key_id(&self) -> Option<BackupId> {
        self.keys.cloud.verified.or(self.keys.cloud.fields.key_backup_id)
    }

    /// A confirmed erase still looks at the saved key; the tap that asks gets a line. One
    /// for another network, wallet or page is over: its answer would erase nothing.
    pub(in crate::app) fn erase_is_waiting(&mut self) -> bool {
        let mark = self.erase_mark();
        self.keys.cloud.erasing.take_if(|(_, m)| *m != mark);
        let waits = self.keys.cloud.erasing.is_some();
        if waits {
            println!("cb: reset-identity waits");
            self.view.ui.status = copy::ERASE_CHECKING.into();
        }
        waits
    }

    /// A confirmed erase, where the key may have a copy in the backup: that one goes only
    /// if the saved key opens now, or it may be the last. A worker looks, and the erase goes
    /// on with its answer. `false`: there is nothing to look at.
    pub(in crate::app) fn look_before_erase(&mut self) -> bool {
        let looks = self.shows_google_backup() && !self.view.onboarding.key_lost;
        let Some(id) = self.saved_key_id().filter(|_| looks) else { return false };
        self.view.ui.show_reset_confirm = false; // answered; a second tap finds no question
        self.view.ui.status = copy::ERASE_CHECKING.into();
        self.keys.cloud.erase_turn += 1;
        let turn = self.keys.cloud.erase_turn;
        self.keys.cloud.erasing = Some((turn, self.erase_mark()));
        let vault = Vault::here();
        boot_keys::look_at_saved_key(&self.poster, move || vault.opens(id), move |s, opens| s.finish_erase(turn, id, opens));
        boot_keys::end_erase_look_after(&self.poster, ERASE_LOOK_WAIT, turn);
        true
    }

    /// Any answer but "it opens and is this key" leaves the copy, and the erase goes on.
    /// Only for the wallet and the screen it was confirmed on.
    fn finish_erase(&mut self, turn: u64, id: BackupId, opens: bool) {
        let Some((_, mark)) = self.keys.cloud.erasing.take_if(|(t, _)| *t == turn) else { return };
        if mark != self.erase_mark() {
            println!("cb: reset-identity stale-drop");
            return; // no line about it on a page it does not belong to
        }
        self.erase_wallet(opens && self.saved_key_id() == Some(id));
    }

    /// The key store does not answer. The erase would call the same one on this thread, so
    /// it ends here, and an answer that still comes finds its turn gone.
    pub(in crate::app) fn erase_look_timed_out(&mut self, turn: u64) {
        let Some((_, mark)) = self.keys.cloud.erasing.take_if(|(t, _)| *t == turn) else { return };
        println!("cb: reset-identity look timed out");
        if mark == self.erase_mark() {
            self.view.ui.status = copy::ERASE_CHECK_TOO_LONG.into();
        }
    }

    /// Before every publish: "is checking" stands only while the look runs, and only for
    /// the wallet and the screen of the erase.
    pub(super) fn settle_erase(&mut self) {
        if self.view.ui.status != copy::ERASE_CHECKING {
            return;
        }
        let mark = self.erase_mark();
        if !self.keys.cloud.erasing.as_ref().is_some_and(|(_, m)| *m == mark) {
            self.view.ui.status.clear();
        }
    }

    /// Whether the erase has to say that it leaves a copy where it is.
    pub(in crate::app) fn erase_leaves_copy(&self, opened: bool) -> bool {
        self.shows_google_backup() && !opened && self.copy_of_saved_key_may_be_there()
    }

    /// Before this phone's key is erased: its binding ends, and if the saved key `opened` a
    /// moment ago, its id is saved as one whose copy goes. The copy of any other stays: it
    /// may be the only one. `false`: not saved, so nothing may be deleted.
    pub(in crate::app) fn give_up_backup_key(&mut self, opened: bool) -> bool {
        if !self.shows_google_backup() {
            return true;
        }
        let erased = self.saved_key_id().filter(|_| opened && !self.view.onboarding.key_lost);
        let fields = unbound(&self.keys.cloud.fields, erased);
        match self.save_backup_fields(fields) {
            Ok(()) => {
                self.keys.cloud.queue.start_anew();
                true
            }
            Err(e) => {
                println!("cb: reset-identity config err={:?}", e.kind());
                false
            }
        }
    }

    /// `UiView::cloud_backup_copy_may_be_there`, for the question before an erase: false only
    /// if a read showed that no copy of the saved key is there, no store about it is open and
    /// none was removed on this phone: Google's copy online stays until the phone's next
    /// backup, which nobody can see.
    /// Wider than [`Self::copy_of_saved_key_may_be_there`]: a record this build cannot read
    /// may be this key's, and so may any, while the id of the saved key is not known. No I/O.
    pub(super) fn backup_may_hold_saved_key(&self, stamp: BackupStamp) -> bool {
        // The erase leaves the copy of a lost key alone.
        if self.ident.is_none() || self.view.onboarding.key_lost {
            return false;
        }
        let saved = self.saved_key_id();
        let ours = |of: BackupId| saved.is_none_or(|id| id == of);
        let open_store = self.keys.cloud.fields.key_backup_unsettled.is_some_and(|m| {
            let (Unsettled::Write(of) | Unsettled::Clear(of)) = m;
            ours(of)
        });
        let found = match stamp.state {
            Entry::None | Entry::Cleared => false,
            Entry::Live(there) => ours(there),
            Entry::Unread | Entry::Foreign(_) | Entry::Synced => true,
        };
        // Turned off, or paused for the screen lock: the copy online may not be gone yet.
        let removed_here = saved.is_some() && self.keys.cloud.fields.key_backup_cleared_here == saved;
        !stamp.fresh || found || open_store || removed_here
    }

    pub(super) fn copy_of_saved_key_may_be_there(&self) -> bool {
        self.saved_key_id().is_some_and(|id| match Vault::here().stamp().state {
            Entry::Unread => true,
            Entry::Live(there) => there == id,
            _ => self.keys.cloud.fields.key_backup_unsettled == Some(Unsettled::Write(id)),
        })
    }

    // ---- what the screens show ----

    /// Welcome, without a key on this phone: a record that the user gave up is still
    /// there, or was when it was last looked at.
    pub(super) fn removes_previous_key(&self, stamp: BackupStamp) -> bool {
        let c = &self.keys.cloud;
        let there = matches!(stamp.state, Entry::Live(id) | Entry::Foreign(id) if c.is_listed(id));
        let due = matches!(c.fields.key_backup_unsettled, Some(Unsettled::Clear(id)) if c.is_listed(id));
        self.ident.is_none() && c.no_local_key && (there || due)
    }

    /// Everything about the switch: `on` as the caller has worked it out for the two pages
    /// of a new key.
    pub(super) fn show_backup_state(&mut self, stamp: BackupStamp, on: bool, off_before: bool, kept_out: bool) {
        self.show_backup_ask(stamp);
        let open = self.ident.is_some();
        let shown = match open {
            true => self.settings_words(stamp),
            false => first_run_words(stamp, on, off_before, kept_out),
        };
        // By the choice, not by what the switch shows: the risk is there while it shows off.
        let fields = &self.keys.cloud.fields;
        let chosen_on = self.backup_key().is_some_and(|id| choice(fields) == Some((id, true)));
        let removed_before = fields.key_backup_cleared_here.is_some() && fields.key_backup_cleared_here == fields.key_backup_id;
        let id = self.backup_key();
        let there = id.is_some_and(|id| stamp.state == Entry::Live(id));
        // Off and free to move, or off for the screen lock, which its text says: nothing asks
        // to turn it off. With no lock a copy goes by itself, if the saved key opens.
        let shows_off = !shown.on && (shown.enabled || shown.no_lock);
        let info = match chosen_on {
            false => "",
            true if shown.goes_for_the_lock => copy::GOOGLE_ON_NO_LOCK_DETAIL,
            true if shown.no_lock && there => copy::GOOGLE_ON_NO_LOCK_KEPT_DETAIL,
            true if shows_off && removed_before => copy::GOOGLE_ON_REMOVED_BEFORE_DETAIL,
            true if shows_off => copy::GOOGLE_ON_NOT_THERE_DETAIL,
            true => copy::GOOGLE_ON_SETTINGS_DETAIL,
        };
        self.icloud_backup = shown.on;
        let ui = &mut self.view.ui;
        ui.icloud_backup = shown.on;
        ui.icloud_enabled = shown.enabled;
        ui.cloud_backup_label = copy::GOOGLE_BACKUP_SWITCH.into();
        ui.cloud_backup_note = shown.note;
        ui.cloud_backup_info = info.into();
        ui.cloud_backup_removing = shown.removing;
        ui.cloud_backup_can_set_lock = shown.no_lock;
        ui.cloud_backup_can_keep_off = shown.can_keep_off;
        ui.cloud_backup_other_key = shown.other_key;
    }

    /// For the open wallet's key. Only the binding seen in this process counts, and the
    /// switch is on only while the record is there.
    fn settings_words(&self, stamp: BackupStamp) -> Shown {
        let Some(id) = self.backup_key() else { return Shown::default() };
        let f = &self.keys.cloud.fields;
        let ours = f.key_backup_id == Some(id);
        let chosen = choice(f).filter(|_| ours).map(|c| c.1);
        let there = stamp.state == Entry::Live(id);
        let shut = self.look(stamp).shut;
        let gave_up = self.keys.cloud.queue.misses >= MISSES;
        let availability = stamp.availability;
        let available = availability == Availability::Available;
        let no_lock = availability == Availability::NoScreenLock;
        let cleared = ours && f.key_backup_cleared_here == Some(id) && !there;
        let clears = f.key_backup_unsettled == Some(Unsettled::Clear(id)) && !shut;
        let other_key = self.others_record(stamp).is_some();
        if !stamp.fresh {
            return Shown { note: copy::GOOGLE_CHECKING.into(), ..Default::default() };
        }
        // A key that does not open takes no copy away.
        let goes = (there || clears) && !shut;
        let for_the_lock = chosen == Some(true) && no_lock && (goes || cleared);
        let removing = chosen == Some(false) && goes && availability != Availability::NoPlayServices;
        let removed = chosen == Some(false) && cleared && f.key_backup_unsettled.is_none();
        let kept;
        let note = match availability {
            _ if for_the_lock && goes => copy::GOOGLE_REMOVING_NO_LOCK,
            _ if for_the_lock => copy::GOOGLE_REMOVED_NO_LOCK,
            _ if removing => copy::GOOGLE_REMOVING,
            _ if other_key && matches!(stamp.state, Entry::Foreign(_)) => copy::GOOGLE_UNREADABLE,
            _ if other_key => copy::GOOGLE_DIFFERENT_KEY,
            _ if removed && availability.answered() => copy::GOOGLE_REMOVED,
            Availability::NotReady if there => {
                return Shown {
                    note: format!("{} {}", copy::GOOGLE_NOT_READY, copy::GOOGLE_NOT_READY_COPY_KEPT),
                    can_keep_off: chosen != Some(false),
                    ..Default::default()
                }
            }
            Availability::NoScreenLock if chosen.is_some() && there => {
                return Shown {
                    note: format!("{} {}", copy::GOOGLE_NO_LOCK_SETTINGS, copy::GOOGLE_NOT_READY_COPY_KEPT),
                    no_lock,
                    can_keep_off: chosen == Some(true),
                    ..Default::default()
                }
            }
            Availability::NotReady => copy::GOOGLE_NOT_READY,
            Availability::NoPlayServices if chosen == Some(true) => copy::GOOGLE_NO_PLAY_SERVICES_INTENT_ON,
            Availability::NoPlayServices => copy::GOOGLE_NO_PLAY_SERVICES,
            Availability::Unknown => copy::GOOGLE_CHECK_FAILED_SETTINGS,
            Availability::NoScreenLock if chosen.is_none() && there => copy::GOOGLE_COPY_FROM_BEFORE,
            Availability::NoScreenLock => copy::GOOGLE_NO_LOCK_SETTINGS,
            Availability::Available => match chosen {
                Some(true) if gave_up => copy::GOOGLE_NOT_KNOWN,
                Some(true) if shut && !there => copy::GOOGLE_KEY_NOT_OPEN,
                Some(true) if shut && f.key_backup_unsettled == Some(Unsettled::Write(id)) => {
                    kept = format!("{} {}", copy::GOOGLE_KEY_NOT_OPEN, copy::GOOGLE_NOT_READY_COPY_KEPT);
                    &kept
                }
                Some(true) if !there || f.key_backup_unsettled == Some(Unsettled::Write(id)) => copy::GOOGLE_SAVING,
                Some(true) => copy::GOOGLE_ON_SETTINGS,
                None if there => copy::GOOGLE_COPY_FROM_BEFORE,
                // A store may still land, or a key that did not open keeps a clear waiting.
                _ if f.key_backup_unsettled.is_some() || there || cleared => copy::GOOGLE_NOTHING_FOUND,
                _ => copy::GOOGLE_OFF_NEVER,
            },
        };
        Shown {
            on: available && there && chosen == Some(true),
            enabled: available,
            note: note.into(),
            removing: for_the_lock,
            goes_for_the_lock: for_the_lock && goes,
            no_lock,
            can_keep_off: (chosen == Some(true) && !available) || (chosen.is_none() && there),
            other_key,
        }
    }
}

/// What the switch and its surroundings show.
#[derive(Default)]
struct Shown {
    on: bool,
    enabled: bool,
    note: String,
    removing: bool,
    /// `removing`, and the copy is not gone yet.
    goes_for_the_lock: bool,
    no_lock: bool,
    can_keep_off: bool,
    other_key: bool,
}

/// On the recovery phrase and the import page. `off_before`: this very key's backup was
/// turned off earlier, which is why the switch is off.
/// `kept_out`: another key's record is in the place of this one's, and nobody agreed to
/// replace it.
fn first_run_words(stamp: BackupStamp, on: bool, off_before: bool, kept_out: bool) -> Shown {
    let note = match stamp.availability {
        _ if !stamp.fresh => copy::GOOGLE_CHECKING,
        Availability::Available if on && kept_out && matches!(stamp.state, Entry::Foreign(_)) => copy::GOOGLE_FIRST_RUN_UNREADABLE,
        Availability::Available if on && kept_out => copy::GOOGLE_FIRST_RUN_OTHER_KEY,
        Availability::Available if on => copy::GOOGLE_ON_FIRST_RUN,
        Availability::Available if off_before => copy::GOOGLE_TURNED_OFF_EARLIER,
        Availability::Available => copy::GOOGLE_OFF_NEVER,
        Availability::NoScreenLock => copy::GOOGLE_NO_LOCK_FIRST_RUN,
        Availability::NotReady => copy::GOOGLE_NOT_READY,
        Availability::NoPlayServices => copy::GOOGLE_NO_PLAY_SERVICES,
        Availability::Unknown => copy::GOOGLE_CHECK_FAILED_FIRST_RUN,
    };
    Shown {
        on,
        enabled: stamp.availability == Availability::Available,
        note: note.into(),
        no_lock: stamp.fresh && stamp.availability == Availability::NoScreenLock,
        ..Default::default()
    }
}
