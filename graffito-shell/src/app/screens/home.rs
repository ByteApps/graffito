//! Screen.home — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

/// Home's notes-list initial window (history-scaling U-notes-window):
/// thousands of notes must not instantiate thousands of Slint rows.
/// `update_home_notes` still builds the FULL sorted, sender-filtered
/// list every call (cheap — no Slint elements involved) but only
/// publishes this many rows on first paint of a (re)activated notebook.
pub const NOTES_WINDOW: usize = 200;
/// Rows revealed per `notes-load-more` tap or auto-scroll-near-bottom.
pub const NOTES_WINDOW_STEP: usize = 100;

impl State {
pub fn go_home_or_list(&mut self) {
    let st = self;
    let listed = st
        .ident
        .as_ref()
        .and_then(|i| st.notebooks.as_ref().map(|ix| ix.get(i.account, i.index).is_some()))
        .unwrap_or(false);
    if listed {
        st.update_home();
        st.view.ui.screen = Route::Home;
    } else {
        st.update_notebook_list();
        st.view.ui.screen = Route::Notebooks;
    }
}

/// The sender sheet (`ui.senders`), the "N senders hidden" pill and the
/// only-mode flag, from the store's current exclusion list. Run by every pass
/// that can change that list, so the sheet is never stale.
pub fn refresh_sender_filter(&mut self) {
    let st = self;
    let Some(store) = &st.store else { return };
    st.view.home.filter_only_mode = st.only_senders.contains_key(&store.address);
    let senders: Vec<crate::SenderItem> = store
        .senders()
        .into_iter()
        .map(|(key, count)| crate::SenderItem {
            label: st.sender_label(&key).into(),
            sub: format!("{count} note{}", if count == 1 { "" } else { "s" }).into(),
            excluded: store.is_excluded(&key),
            key: key.into(),
        })
        .collect();
    let hidden = senders.iter().filter(|s| s.excluded).count();
    st.view.ui.senders = senders;
    st.view.home.hidden_senders_label = match hidden {
            0 => String::new(),
            1 => "1 sender hidden".into(),
            n => format!("{n} senders hidden"),
        }
        .into();
}

pub fn update_home(&mut self) {
    #[cfg(test)]
    crate::app::util::counters::HOME_UPDATES.with(|c| c.set(c.get() + 1));
    let st = self;
    if st.ident.is_none() || st.store.is_none() {
        return;
    }
    st.update_identity_flags();
    // "Only these senders" mode: a sender first seen since the last pass
    // joins the exclusion list (one save, only when something changed).
    if st.enforce_only_senders() {
        st.save_store();
    }
    st.refresh_sender_filter();
    let Some(ident) = &st.ident else { return };
    let Some(store) = &st.store else { return };
    st.view.home.notebook_title = st.notebook_display_name(ident.index).into();
    st.view.ui.address = ident.address.as_str().into();
    let address_qr = qr::qr_matrix(&ident.address.to_uppercase());
    if !address_qr.is_empty() {
        st.view.home.address_qr = address_qr;
    }
    st.view.home.balance_line = format!("{} sats · block {}", commas(store.balance()), commas(store.tip_height))
            .into();
    st.update_home_notes();
    st.refresh_contacts();
    // Not the node and explorer fields: a scan ends here while the user types
    // in them. They are loaded when Settings opens and when what they show changes.
    st.update_settings_identity();
    st.update_wallet_coins();
    st.update_spending_ui();
}

/// The notes-list half of `update_home`, carved out so it can also be
/// re-run on its own (a `notes-load-more` tap/auto-scroll, and — the
/// next unit — a streaming scan calling this after each page) without
/// redoing the balance/senders/QR/cascade work above.
///
/// Builds the FULL sorted (unconfirmed-first), sender-filtered
/// `Vec<NoteItem>` exactly as `update_home` always did — that part is
/// cheap; it never instantiates a Slint element. What changed is that
/// only a WINDOW of it (`home_notes_shown` rows, a PREFIX of the full
/// list) is published to `Ui.notes`. `home_notes_shown` starts at
/// `NOTES_WINDOW` and grows by `NOTES_WINDOW_STEP` per `on_notes_load_more`
/// (reset to `NOTES_WINDOW` on notebook switch, in `activate()`).
///
/// The window is published through `view.ui.notes`; `shell_sync::push` keeps
/// ONE `VecModel` behind `Ui.notes` across calls: when the rows already
/// published are still an unchanged PREFIX of the new window (the ordinary
/// load-more case, and a same-content repaint), only the NEW rows are
/// `extend()`-ed in — no reset, so already-painted rows never flash or lose
/// the Flickable's scroll position. Anything else (content genuinely
/// changed, or the window shrank) falls back to a full `set_vec()` replace.
pub fn update_home_notes(&mut self) {
    // Every path that repaints the notes (home, streaming scan pages)
    // passes here: a sender first seen while an "only" filter is on is
    // excluded BEFORE the list is built.
    if self.enforce_only_senders() {
        self.save_store();
        // The exclusion list moved: the sheet and the pill follow in this pass.
        self.refresh_sender_filter();
    }
    let st = self;
    let Some(ident) = &st.ident else { return };
    let Some(store) = &st.store else { return };
    let watch = ident.is_watch();
    let address = ident.address.clone();
    let net = st.network;
    let mut items: Vec<crate::NoteItem> = store
        .notes
        .iter()
        .rev()
        .filter(|n| !store.is_excluded(&store.sender_key(n)))
        .map(|n| {
            let badge = match n.status {
                NoteStatus::Pending => "pending",
                NoteStatus::Confirmed => "confirmed",
                NoteStatus::Orphaned => "orphaned",
            };
            let kind = match (n.received, n.directed, n.private) {
                (true, _, true) => "received private",
                (true, _, false) => "received",
                (false, true, true) => "sent private",
                (false, true, false) => "sent",
                (false, false, true) => "private",
                (false, false, false) => "public",
            };
            let sender = st.sender_info(store, n);
            crate::NoteItem {
                id: n.note_id.clone().into(),
                title: n
                    .text
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .unwrap_or(if n.locked.is_some() {
                        "(locked — tap to unlock)"
                    } else if watch && n.private {
                        "(private — key not on this device)"
                    } else {
                        "(not decryptable)"
                    })
                    .into(),
                badge: badge.into(),
                meta: format!(
                    "{kind}{}",
                    n.height.map(|h| format!(" · block {h}")).unwrap_or_default()
                )
                .into(),
                web_url: note_web_url(net, &address, &n.note_id).into(),
                private: n.private,
                locked: n.locked.is_some(),
                sender_label: sender.label.clone(),
                sender_address: sender.address.clone(),
                time_unix: note_time_unix(n),
                height: n.height.map(|h| h.min(i32::MAX as u64) as i32).unwrap_or(0),
                status: note_status_of(n),
                is_own: !n.received,
                is_private_note: n.private,
                is_locked_note: n.locked.is_some() || n.locked_multi.is_some(),
                is_directed: n.directed,
                body_preview: note_preview(&note_body(n, None)),
                sender_key: store.sender_key(n),
                sender_kind: sender.kind,
            }
        })
        .collect();
    items.sort_by_key(|i| i.badge == "confirmed");

    let total = items.len();
    let shown = st.home_notes_shown.min(total);
    let window = &items[..shown];

    // `shell_sync::push_notes` appends to the retained model when `window`
    // extends the rows already published (no reset, no scroll jump).
    st.view.ui.notes = window.to_vec();
    st.view.home.notes_total = total as i32;
    st.view.home.notes_more = (total - shown) as i32;
    // The open Note screen's structured fields follow the same store.
    st.refresh_open_note();
}
}

impl State {
pub fn on_open_note(&mut self, id: String) {
        let Some(store) = &self.store else { return };
        if let Some(n) = store.notes.iter().find(|n| n.note_id.as_str() == id.as_str()) {
            println!("cb: open-note id={} status={:?} decrypted={}", n.note_id, n.status, n.text.is_some());
            let watch = self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false);
            // plans/PLAN-pnte-redesign.md: the note id IS the txid now (64 hex
            // chars, not the old synthetic hex8) — the inline "id:" quick-
            // view line shows just the first 8 chars, same footprint as
            // before; the full id is still available verbatim via the
            // "Copy text" button (copies this whole block) and the
            // dedicated "Copy txid" button (`note-txid`, set below).
            let detail = format_note_detail(n, watch, None);
            self.view.note.note_detail = detail.into();
            self.view.ui.note_view_id = n.note_id.clone().into();
            self.view.note.note_pending = n.status == NoteStatus::Pending && n.raw_hex.is_some();
            self.view.note.note_txid = n.txids.last().cloned().unwrap_or_default().into();
            refresh_note_unlock_ui(&mut self.view, n);
            // Reply-all set ({sender} ∪ recipients minus me) — meaningful
            // for both a received note (sender + other recipients) and an
            // OWN directed note (a shortcut to write the same people again;
            // Sal 2026-07-19). Self-notes have an empty set → no buttons.
            let my_addr = self.ident.as_ref().map(|i| i.address.clone()).unwrap_or_default();
            let full_set = n.reply_set(&my_addr);
            // Reply = the single counterparty: the sender of a received note,
            // or the sole recipient of an own single-recipient directed note.
            // An own multi-recipient note has no single counterparty — it
            // gets Reply all only.
            let reply_addr = if n.received {
                n.sender.clone().unwrap_or_default()
            } else if full_set.len() == 1 {
                full_set[0].clone()
            } else {
                String::new()
            };
            self.view.note.note_reply_address = reply_addr.into();
            let reply_rows: Vec<crate::ContactItem> = full_set
                .iter()
                .map(|a| {
                    let name = self
                        .contacts
                        .iter()
                        .find(|c| &c.address == a && !c.name.is_empty())
                        .map(|c| c.name.clone())
                        .unwrap_or_default();
                    crate::ContactItem { address: a.clone().into(), name: name.into(), synced: false, sync_status: 0, pq: false }
                })
                .collect();
            self.view.note.note_reply_set = reply_rows;
            let web = match self.network {
                Network::Regtest => String::new(),
                net => {
                    let addr = self.ident.as_ref().map(|i| i.address.clone()).unwrap_or_default();
                    format!(
                        "https://byteapps.com/graffito/companion/note.html?address={addr}&network={}&note={}",
                        net.as_str(),
                        n.note_id
                    )
                }
            };
            self.view.note.note_web_url = web.into();
            self.fill_note_structured(&id, false);
            self.view.ui.screen = Route::Note;
        }
    }

pub fn on_open_note_web_url(&mut self, url: String) {
        if url.is_empty() {
            return;
        }
        println!("cb: open-note-web-url");
        let _ = self.host.open_url(url.as_str());
    }

pub fn on_compose_open(&mut self) {
        println!("cb: compose-open");
        self.view.ui.pick_mode = "compose".into();
        self.pull_icloud_contacts_on_open();
        self.view.ui.contact_input = "".into();
        self.view.ui.status = "".into();
        self.view.ui.screen = Route::Contacts;
    }

pub fn on_toggle_sender(&mut self, key: String, excluded: bool) {
        let Some(store) = self.store.as_mut() else { return };
        store.set_excluded(key.as_str(), excluded);
        // Any manual toggle ends "only" mode: the exclusion list as it is now
        // simply stays (later new senders show by default again).
        self.only_senders.remove(&store.address);
        let hidden = store.excluded_senders.len();
        println!("cb: toggle-sender excluded={excluded} hidden={hidden}");
        self.save_store();
        self.update_home();
    }

/// `HomeAction::ShowOnlySenders`: show exactly `keys` (empty = everyone).
/// Rewrites the exclusion list in memory, saves the store ONCE and repaints
/// once. A list with at least one key the sheet lists (or the notebook's own)
/// turns "only" mode on for this notebook, so a sender first seen later stays
/// hidden (see `enforce_only_senders`); an empty list, or one with only
/// unknown keys, shows everyone and leaves the mode off.
pub fn on_show_only_senders(&mut self, keys: Vec<String>) {
        let Some(store) = self.store.as_mut() else { return };
        let all: Vec<String> = store.senders().into_iter().map(|(k, _)| k).collect();
        // The notebook's own key is always part of the selection: only-mode
        // never hides the user's own notes, and the allowed list of a notebook
        // in the mode always holds at least that key.
        let own = store.address.clone();
        store.excluded_senders.clear();
        // Only keys the sheet lists (or the notebook's own) count. A list
        // with none of them ("unknown keys only") is "show all": mode off,
        // so the mode can never be on without a sender to allow.
        let valid = keys.iter().any(|k| *k == own || all.contains(k));
        if !valid {
            self.only_senders.remove(&own);
        } else {
            let mut allowed: Vec<String> = keys.iter().filter(|k| **k == own || all.contains(*k)).cloned().collect();
            if !allowed.contains(&own) {
                allowed.push(own.clone());
            }
            for k in &all {
                store.set_excluded(k, !allowed.contains(k));
            }
            self.only_senders.insert(own, allowed);
        }
        println!("cb: show-only-senders n={} hidden={}", keys.len(), store.excluded_senders.len());
        self.save_store();
        self.update_home();
    }

/// In "only" mode, exclude every sender that is not on the allowed list
/// (never the notebook's own key). Returns true when the exclusion list
/// changed (the caller saves). Sibling "Self" keys (this key's other
/// notebooks or accounts) are ordinary senders here.
pub fn enforce_only_senders(&mut self) -> bool {
        let Some(store) = self.store.as_mut() else { return false };
        let Some(allowed) = self.only_senders.get(&store.address) else { return false };
        let own = store.address.clone();
        let mut changed = false;
        for (key, _) in store.senders() {
            if key != own && !allowed.contains(&key) && !store.is_excluded(&key) {
                store.set_excluded(&key, true);
                changed = true;
            }
        }
        if store.is_excluded(&own) {
            store.set_excluded(&own, false);
            changed = true;
        }
        changed
    }

/// A note publish was accepted by the network: bump the counter native
/// front ends watch (`HomeView.published_seq`).
pub fn note_published(&mut self) {
        self.view.home.published_seq += 1;
    }

/// Saved-contact name of `addr`, empty when it is not a named contact.
pub fn contact_name(&self, addr: &str) -> String {
        self.contacts
            .iter()
            .find(|c| c.address == addr && !c.name.is_empty())
            .map(|c| c.name.clone())
            .unwrap_or_default()
    }

/// `Ui.notes-load-more()` — the footer row's tap, and the Flickable's
/// auto-scroll-near-bottom trigger. Grows the shown-rows count by
/// `NOTES_WINDOW_STEP` (clamped to the actual filtered total inside
/// `update_home_notes`) and repaints just the notes list — no cb: line
/// (not part of the UI suites' log contract; the row-count/pill change
/// is the observable).
pub fn on_notes_load_more(&mut self) {
    self.home_notes_shown = self.home_notes_shown.saturating_add(NOTES_WINDOW_STEP);
    self.update_home_notes();
}
}
