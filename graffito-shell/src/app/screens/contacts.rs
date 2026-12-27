//! Screen.contacts — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;
use app_core::pgp_import::ImportError;

/// What the contact editor says about a quantum key it refused. As on Quantum
/// keys, the parser's detail is not shown: the text may be a private key.
pub(in crate::app) fn refused_contact_key(e: ImportError) -> String {
    match e {
        ImportError::ParseFailed(_) | ImportError::WrongAlg(_) => crate::copy::QUANTUM_KEY_NOT_A_KEY.into(),
        e => e.to_string(),
    }
}

/// Every contact in the iCloud KV blob is there BECAUSE it's synced —
/// stamp `synced = true` on each incoming contact before merging, so a
/// contact that lives in the cloud stays flagged synced locally (and
/// `merge_state` carries that flag through when incoming wins). See the
/// opt-in-sync rule in `app_core::contacts`.
pub fn mark_incoming_synced(state: &mut app_core::contacts::ContactState) {
    for c in &mut state.contacts {
        c.synced = true;
    }
}

/// Boot-time source for the device-level contacts list (iCloud-contacts
/// feature, 2026-07-20; tombstone-aware since contacts-tombstones,
/// 2026-07-20): if `contacts.json` already exists, it's authoritative —
/// just load it via the same tolerant parse the iCloud blob uses
/// (`app_core::contacts::parse_contacts_blob`, which accepts both the
/// current v2 shape and a bare v1 array — every existing install's
/// `contacts.json` on disk today is a bare array, predating tombstones
/// entirely, so it loads with an empty tombstone list). Otherwise this is
/// an existing install's FIRST boot on the global-contacts scheme: union
/// every per-notebook `store-*.json`'s `contacts` (by address, preferring
/// whichever copy has a non-empty name) so nobody's existing contacts
/// vanish — this migration path predates tombstones too, so it always
/// produces an empty tombstone list. `contacts.json` itself is written by
/// the caller via `State::save_contacts` once the (possibly-migrated)
/// state is in place — this function only READS.
pub fn load_or_migrate_contacts(data_dir: &std::path::Path) -> app_core::contacts::ContactState {
    let path = data_dir.join("contacts.json");
    if let Ok(text) = std::fs::read_to_string(&path) {
        return app_core::contacts::parse_contacts_blob(&text);
    }
    let mut merged: Vec<app_core::store::Contact> = Vec::new();
    let Ok(entries) = std::fs::read_dir(data_dir) else {
        return app_core::contacts::ContactState { contacts: merged, tombstones: Vec::new() };
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with("store-") && name.ends_with(".json")) {
            continue;
        }
        let Ok(store) = Store::load(&entry.path()) else { continue };
        // Every pre-existing store's `contacts` predates the network tag,
        // so `c.network` deserializes as "" via serde-default no matter
        // which network the store is actually for — stamp the STORE's own
        // `network` field here instead of trusting the (always-blank)
        // per-contact tag, so migrated contacts land correctly tagged
        // rather than as untagged wildcards. Dedup key is (address,
        // network): a testnet4 store and a signet store both listing the
        // same `tb1…` string must stay two distinct migrated contacts.
        let net = store.network.clone();
        for mut c in store.contacts {
            c.network = net.clone();
            match merged.iter_mut().find(|m| m.address == c.address && m.network == c.network) {
                Some(existing) => {
                    if existing.name.is_empty() && !c.name.is_empty() {
                        existing.name = c.name;
                    }
                }
                None => merged.push(c),
            }
        }
    }
    app_core::contacts::ContactState { contacts: merged, tombstones: Vec::new() }
}

impl State {
/// Push the device-level contacts list into the "Send to" recents list.
/// Kept separate from `update_home` so it can be called the moment a
/// contact is added (pick-contact) — otherwise a freshly-used address only
/// appears after the next full home refresh, not when you press Back from
/// compose.
///
/// Storage/sync is fully GLOBAL (`State.contacts` spans every notebook/
/// identity/network on this device — iCloud-contacts feature, 2026-07-20),
/// but the PICKER only SHOWS contacts TAGGED for the ACTIVE network (or
/// left untagged by legacy data) — so a testnet4 contact doesn't clutter a
/// mainnet compose, and critically a testnet4 contact never bleeds into a
/// signet compose either, since the two networks share the same `tb1…`
/// address prefix and an address-parse filter can't tell them apart (only
/// the explicit `Contact::network` tag can) — while the underlying synced
/// list still carries every network's contacts together.
pub fn refresh_contacts(&mut self) {
    let st = self;
    let net = st.network.as_str();
    // Global (not per-contact): one `synchronize()` call covers the whole
    // blob, so every synced row shares the same last-observed outcome.
    let sync_status = match st.last_sync.get() {
        SyncStatus::Unknown => 1,
        SyncStatus::Ok => 2,
        SyncStatus::Failed => 3,
    };
    let contacts: Vec<crate::ContactItem> = st
        .contacts
        .iter()
        .filter(|c| c.network == net || c.network.is_empty())
        .map(|c| crate::ContactItem {
            address: c.address.clone().into(),
            name: c.name.clone().into(),
            synced: c.synced,
            sync_status: if c.synced { sync_status } else { 0 },
            pq: c.mlkem_ek.is_some(),
        })
        .collect();
    st.view.ui.contacts = contacts;
}

/// The rename dialog's "Quantum key" display line for the contact at
/// `addr` on the active network — `""` when the contact has no key on
/// file (or isn't found at all), else `pqkeys::contact_pq_display`'s
/// "<level> · <fingerprint>" (armor that fails to re-parse degrades to
/// empty too — the dialog's own "Set" flow is what would have rejected a
/// bad paste in the first place, so this should never actually hit that
/// branch in practice).
pub fn contact_pq_display_for(&self, addr: &str) -> String {
    let st = self;
    let net = st.network.as_str();
    st.contacts
        .iter()
        .find(|c| c.address == addr && (c.network == net || c.network.is_empty()))
        .and_then(|c| c.mlkem_ek.as_deref())
        .and_then(|armor| app_core::pqkeys::contact_pq_display(armor).ok())
        .map(|(_, line)| line)
        .unwrap_or_default()
}

/// Apply an iCloud KV change that synced in from the user's OTHER device
/// (`icloud::start_observer`'s callback, via [`post`] — this runs on the
/// UI thread with full `State` access, same shape as every other posted
/// job). Reads whatever's in the KV store RIGHT NOW (not what triggered the
/// notification — there's no payload, just "something changed"), merges
/// it into the live state (tombstone-aware — see `app_core::contacts`),
/// persists + re-syncs only if that actually changed anything, and
/// refreshes the picker so a change made on the other device (including a
/// DELETION) shows up here without a restart.
pub fn apply_icloud_contacts_merge(&mut self) {
    let st = self;
    let local = st.contact_state();
    let mut incoming =
        app_core::contacts::parse_contacts_blob(st.host.icloud_load_blob().as_deref().unwrap_or(""));
    mark_incoming_synced(&mut incoming);
    let merged = app_core::contacts::merge_state(&local, &incoming, now_ms());
    if merged.contacts != st.contacts || merged.tombstones != st.tombstones {
        st.contacts = merged.contacts;
        st.tombstones = merged.tombstones;
        println!(
            "cb: icloud-contacts merged n={} tombstones={}",
            st.contacts.len(),
            st.tombstones.len()
        );
        st.save_contacts();
        st.refresh_contacts();
    }
}

/// Pull the latest contacts from iCloud and merge them in before showing
/// the send-to picker (screen 7), so a contact named/synced on the user's
/// OTHER device appears the moment they open the picker — not only after a
/// restart or a live observer notification. `icloud::load_blob` calls
/// `synchronize()` (a local-cache sync, not a blocking network round trip),
/// so this is cheap enough to call directly on the UI thread. Every
/// incoming contact is synced by definition — mark it before merging.
pub fn pull_icloud_contacts_on_open(&mut self) {
    let st = self;
    let local = st.contact_state();
    let mut incoming =
        app_core::contacts::parse_contacts_blob(st.host.icloud_load_blob().as_deref().unwrap_or(""));
    mark_incoming_synced(&mut incoming);
    let merged = app_core::contacts::merge_state(&local, &incoming, now_ms());
    if merged.contacts != st.contacts || merged.tombstones != st.tombstones {
        st.contacts = merged.contacts;
        st.tombstones = merged.tombstones;
        println!(
            "cb: icloud-contacts pull-on-open merged n={} tombstones={}",
            st.contacts.len(),
            st.tombstones.len()
        );
        st.save_contacts();
    }
    st.refresh_contacts();
}

/// Manual "Sync now" — the send-to picker header button (sync-status UI,
/// 2026-07-20). Same re-merge `pull_icloud_contacts_on_open` does, but
/// then FORCES a push regardless of whether the local blob already
/// matches what's in the cloud: the whole point of a manual tap is to
/// reassure the user their contacts really did (or didn't) reach iCloud
/// right now, so a silent no-op here would defeat the feature — unlike
/// `save_contacts`'s normal change-gated push, used everywhere else to
/// avoid needless sync churn between two devices that just merged the
/// same result. Stamps `last_sync` from the push's own outcome (falling
/// back to `st.host.icloud_available()`, same rule `save_contacts` uses) and
/// refreshes the picker so every synced row's icon updates immediately.
pub fn sync_contacts_now(&mut self) {
    let st = self;
    let local = st.contact_state();
    let mut incoming =
        app_core::contacts::parse_contacts_blob(st.host.icloud_load_blob().as_deref().unwrap_or(""));
    mark_incoming_synced(&mut incoming);
    let merged = app_core::contacts::merge_state(&local, &incoming, now_ms());
    if merged.contacts != st.contacts || merged.tombstones != st.tombstones {
        st.contacts = merged.contacts;
        st.tombstones = merged.tombstones;
    }
    let state = st.contact_state();
    if let Ok(json) = serde_json::to_string_pretty(&state) {
        let _ = std::fs::write(st.contacts_path(), json);
    }
    let synced = state.synced_only();
    let blob = app_core::contacts::serialize_contacts_blob(&synced);
    let accepted = st.host.icloud_save_blob(&blob);
    let ok = accepted || st.host.icloud_available();
    st.last_sync.set(if ok { SyncStatus::Ok } else { SyncStatus::Failed });
    println!(
        "cb: icloud-contacts sync-now status={} n={}",
        if ok { "ok" } else { "failed" },
        synced.contacts.len()
    );
    st.refresh_contacts();
}

/// The ONE sanctioned recipient-setting path for normal (non-sweep) compose:
/// validates/normalizes `addr`, saves it to contacts (creates-if-absent +
/// bumps recency), refreshes recents, sets `to-label`/`to-address`/
/// `directed`, resets every compose-session field (fee tier, coin
/// selection, change choice, gift amount, pay-from default), and lands on
/// screen 6. Shared by the normal contact picker (`on_pick_contact`) and
/// Reply (`on_reply_to_note`) so both go through identical logic.
pub fn pick_contact_core(&mut self, addr: &str) {
    let st = self;
    // Lands on compose (screen 6), which shows fee tiers + the USD cost
    // line — lazily (re)fetch before the cost-line math below reads
    // `st.fees`/`st.usd` (network-efficiency, 2026-07-23).
    st.refresh_fees_price();
    if addr == "self" {
        st.to_address = None;
        // Uniform To section (Sal, 2026-07-19): the row shows just the
        // name/address now — the "To" CAPTION above it carries that label,
        // so the value itself drops the "To: " prefix.
        st.view.ui.to_label = "Self (my notebook)".into();
        st.view.ui.directed = false;
        println!("cb: pick-contact to=self");
    } else {
        let mut a = normalize_addr(addr);
        if Recipient::parse(st.network, &a).is_err() {
            let lower = a.to_lowercase();
            if Recipient::parse(st.network, &lower).is_ok() {
                a = lower;
            } else {
                println!("cb: pick-contact err=bad-address");
                st.view.ui.status = crate::copy::invalid_address(st.network.as_str()).into();
                return;
            }
        }
        println!("cb: pick-contact to={a}");
        st.touch_contact(&a);
        st.save_contacts();
        // Rebuild the recents now so the address is in the list when the
        // user presses Back from compose.
        st.refresh_contacts();
        // Show the contact's name when it has one — same resolution the
        // extra-recipient chips use (a raw address next to a named chip
        // read as inconsistent; Sal 2026-07-19). The address stays
        // verifiable on the byte-truth confirm screen.
        st.view.ui.to_label = st.recipient_label(&a);
        st.to_address = Some(a);
        st.view.ui.directed = true;
    }
    // Settings → "Compose defaults" (plans/PLAN-graffito-compose-simplify.md):
    // stamp the policy onto this fresh session — replaces the old
    // hardcoded fee-tier(1)/gift(dust)/coin-strategy(fewest) literals AND
    // the sticky `pq_mlkem_user_off` (the exact bug the plan calls out —
    // it used to persist across composes; `apply_compose_defaults`
    // re-stamps it from the default every time). Pay-from is resolved
    // separately below since "ask" needs the live balance heuristic.
    st.apply_compose_defaults();
    st.view.ui.change_address = "".into();
    st.view.ui.change_expanded = false;
    st.view.ui.spend_expanded = false;
    st.selected_coins.clear();
    st.view.ui.status = "".into();
    st.view.ui.payfrom_expanded = false;
    // Funding-unification UI rework: fresh compose session, fresh
    // cross-wallet coin memory + change pick (an explicit change choice
    // from a PRIOR note must never leak into this one).
    st.mixed_selected.clear();
    st.change_choice.clear();
    st.view.ui.change_choice = "".into();
    st.payfrom_manual = false; // a fresh compose session — see resolve_payfrom_default
    // Independent-expand rework (2026-07-18): visual expansion + the
    // external-wallet peek cache are per-compose-session UI state, never
    // carried over from a prior note.
    st.nb_expanded = false;
    st.sp_expanded = false;
    st.payfrom_expanded_source.clear();
    st.payfrom_wallet_coins.clear();
    st.payfrom_pick_gone = None;
    // A fresh primary pick starts a fresh recipient list — extra
    // multi-select chips from a PRIOR compose must never leak into this
    // one (mirrors every other per-compose-session reset above).
    st.to_addresses_extra.clear();
    st.picking_extra = false;
    st.view.ui.picking_extra = false;
    st.refresh_to_chips();
    st.apply_compose_default_payfrom();
    // A fresh compose session — the locktime override never survives past
    // the screen it was set on (see `reset_tx_lock_time_override`'s doc
    // comment).
    st.reset_tx_lock_time_override();
    st.view.compose.compose_locktime_expanded = false;
    st.refresh_compose_locktime_panel();
    // Post-quantum layers: a fresh compose session starts fresh too — a
    // passphrase or ML-KEM choice from a PRIOR note must never leak into
    // this one, same rule as every other field reset above.
    st.view.compose.pq_expanded = false;
    st.view.compose.pq_passphrase_enabled = false;
    st.view.compose.pq_passphrase_text = "".into();
    st.view.compose.pq_mlkem_enabled = false;
    st.pq_passphrase_verified = false;
    st.clear_pq_passphrase_generated();
    st.pq_recipient_cache = None;
    st.quantum_new_draft();
    st.view.ui.screen = Route::Compose;
    st.refresh_compose();
    // Logged once per fresh compose session, after every default has
    // settled (plans/PLAN-graffito-compose-simplify.md).
    println!("cb: compose-effective {}", st.compose_effective_log());
}
}

impl State {
pub fn on_sync_contacts_now(&mut self) {
        self.sync_contacts_now();
    }

/// `SettingsAction::OpenContacts`: the list to edit it. `return_screen` is not
/// touched: it says where Settings itself goes back to.
pub fn on_open_contacts(&mut self) {
        println!("cb: open-contacts");
        // An editor or a question left open is not about this visit.
        self.on_cancel_rename();
        self.on_cancel_remove();
        self.set_pick_mode("manage");
        self.contacts_scan_failed.clear();
        self.picking_extra = false;
        self.view.ui.picking_extra = false;
        self.pull_icloud_contacts_on_open();
        self.view.ui.contact_input = "".into();
        self.view.ui.status = "".into();
        self.view.ui.screen = Route::Contacts;
    }

/// Whether Contacts is on screen to edit the list (opened from Settings).
pub(in crate::app) fn managing_contacts(&self) -> bool {
        self.view.ui.screen == Route::Contacts && self.view.ui.pick_mode == "manage"
    }

fn saved_contact(&self, addr: &str) -> Option<&app_core::store::Contact> {
        let net = self.network.as_str();
        self.contacts.iter().find(|c| c.address == addr && (c.network == net || c.network.is_empty()))
    }

/// The one spelling of `addr` to edit: a saved contact's own, else the address
/// in lower case where that is one (bech32, which a QR code often holds in
/// capitals), else as it is. Base58 has a meaning in its letter case and keeps
/// it. `None`: not an address of this network.
fn contact_address(&self, addr: &str) -> Option<String> {
        let a = normalize_addr(addr);
        if self.saved_contact(&a).is_some() {
            return Some(a);
        }
        let lower = a.to_lowercase();
        if Recipient::parse(self.network, &lower).is_ok() {
            // The picker can have saved it in capitals.
            let net = self.network.as_str();
            let saved = self
                .contacts
                .iter()
                .find(|c| c.address.eq_ignore_ascii_case(&lower) && (c.network == net || c.network.is_empty()));
            return Some(saved.map_or(lower, |c| c.address.clone()));
        }
        Recipient::parse(self.network, &a).is_ok().then_some(a)
    }

/// Manage mode: open the contact editor for `addr`, saved or not. Nothing is
/// saved here: an address that is new is added by Save
/// ([`State::add_managed_contact`]), so Cancel leaves no trace. While the
/// editor is open for one contact, no other takes its place.
fn edit_contact(&mut self, addr: &str) {
        let a = normalize_addr(addr);
        if a.is_empty() || a == "self" || !self.view.ui.rename_address.is_empty() {
            println!("cb: manage-contact ignored");
            return;
        }
        let Some(a) = self.contact_address(&a) else {
            println!("cb: manage-contact err=bad-address");
            self.view.ui.status = crate::copy::invalid_address(self.network.as_str()).into();
            return;
        };
        if self.saved_contact(&a).is_none() && self.contacts.len() >= CONTACTS_CAP {
            println!("cb: manage-contact err=full");
            self.view.ui.status = crate::copy::CONTACTS_FULL.into();
            return;
        }
        self.view.ui.contact_input = "".into();
        self.on_start_rename(a, String::new(), false);
    }

/// `StartRename` in manage mode: which contact the editor opens for, with its
/// saved name and "synced". `None`: the editor is open already.
pub(in crate::app) fn managed_rename(&self, addr: String, name: String, synced: bool) -> Option<(String, String, bool)> {
        if !self.managing_contacts() {
            return Some((addr, name, synced));
        }
        if !self.view.ui.rename_address.is_empty() {
            println!("cb: rename-start ignored");
            return None;
        }
        let addr = self.contact_address(&addr).unwrap_or(addr);
        Some(match self.saved_contact(&addr) {
            Some(c) => (addr, c.name.clone(), c.synced),
            None => (addr, name, synced),
        })
    }

/// Open Contacts in `mode`. A scan still open on the other side of "manage" is
/// dropped (its session finds no scan open), so what it reads can neither pick
/// somebody nor open the editor.
pub(in crate::app) fn set_pick_mode(&mut self, mode: &str) {
        if mode == "manage" || self.view.ui.pick_mode == "manage" {
            self.view.ui.scanning = false;
            self.view.modals.scan_purpose = None;
        }
        self.view.ui.pick_mode = mode.into();
    }

/// Only a real address can be added: `StartRename` brings any text.
fn is_new_managed_contact(&self, addr: &str) -> bool {
        self.managing_contacts() && self.saved_contact(addr).is_none() && Recipient::parse(self.network, addr).is_ok()
    }

/// Save in the editor, manage mode: a new address becomes a contact first, so
/// that the name has something to go on. The picker adds contacts by itself
/// and keeps ignoring an address it does not have. `Err` when the list is full:
/// adding one here never drops another.
pub(in crate::app) fn add_managed_contact(&mut self, addr: &str) -> Result<(), &'static str> {
        if self.is_new_managed_contact(addr) {
            if self.contacts.len() >= CONTACTS_CAP {
                return Err(crate::copy::CONTACTS_FULL);
            }
            self.touch_contact(addr);
        }
        Ok(())
    }

/// `update_home` repaints the list only while a notebook is open; Settings
/// opens Contacts without one too. A draft that waits behind Settings shows
/// the names as they are now; whom it goes to does not change.
pub(in crate::app) fn refresh_managed_contacts(&mut self) {
        if self.managing_contacts() {
            self.refresh_contacts();
            if let Some(a) = &self.to_address {
                self.view.ui.to_label = self.recipient_label(a);
            }
            self.refresh_to_chips();
        }
    }

/// What compose calls the recipient `addr`: the contact's name, else the address.
fn recipient_label(&self, addr: &str) -> String {
        let named = self.contacts.iter().find(|c| c.address == addr && !c.name.is_empty());
        named.map_or_else(|| addr.to_string(), |c| c.name.clone())
    }

/// [`State::add_managed_contact`] for a quantum public key, which the editor sets before the name:
/// a key that is refused adds nobody.
pub(in crate::app) fn add_managed_contact_for_key(&mut self, addr: &str, key: &str) -> Result<(), String> {
        if self.is_new_managed_contact(addr) {
            let mut nobody = app_core::store::Contact {
                address: String::new(),
                name: String::new(),
                network: String::new(),
                updated_at: 0,
                synced: false,
                mlkem_ek: None,
            };
            app_core::pqkeys::set_contact_pq_key(&mut nobody, key).map_err(refused_contact_key)?;
            self.add_managed_contact(addr)?;
        }
        Ok(())
    }

pub fn on_pick_contact(&mut self, addr: String) {
        // Opened from Settings: whatever the input (a row, a typed address, a
        // scan), it picks nobody. One that arrives late, with Contacts closed
        // already, does nothing.
        if self.view.ui.pick_mode == "manage" {
            if self.managing_contacts() {
                self.edit_contact(addr.as_str());
            }
            return;
        }
        // Sweep mode: the picker chooses the sweep DESTINATION, then opens
        // the compose-like sweep screen (16) instead of compose.
        if self.view.ui.pick_mode.as_str() == "sweep" {
            let mut a = normalize_addr(addr.as_str());
            if a == "self" || a.is_empty() {
                self.view.ui.status = "pick a destination address".into();
                return;
            }
            if Recipient::parse(self.network, &a).is_err() {
                let lower = a.to_lowercase();
                if Recipient::parse(self.network, &lower).is_ok() {
                    a = lower;
                } else {
                    println!("cb: sweep-pick err=bad-address");
                    self.view.ui.status = crate::copy::invalid_address(self.network.as_str()).into();
                    return;
                }
            }
            // A manual pick here always replaces whatever destination was
            // set before (including the spending-wallet shortcut) — don't
            // mark a stale index used for an address the user didn't pick.
            self.pending_spending_sweep_index = None;
            self.set_sweep_dest(a);
            return;
        }
        // Multi-select: the picker was reopened via compose's "+ Add
        // recipient" — append instead of replacing the primary recipient.
        if self.picking_extra {
            self.add_recipient_chip(addr.as_str());
            return;
        }
        self.view.ui.compose_return = Route::Contacts;
        self.pick_contact_core(addr.as_str());
    }

pub fn on_confirm_remove(&mut self, addr: String, name: String) {
        println!("cb: confirm-remove addr={addr}");
        self.view.modals.confirm_remove_name = name.into();
        self.view.ui.confirm_remove_address = addr.into();
    }
}
