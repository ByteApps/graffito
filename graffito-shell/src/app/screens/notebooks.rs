//! Screen.notebooks — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

impl State {
/// The create-notebook flavor of the picker: 5-per-page NOTEBOOK ADDRESS
/// rows (receive indexes of the active account), plus a "notebook" pill
/// for indexes already in the index file and — when a node is configured —
/// a used/new pill with the address's current balance, so recovering an
/// already-used address is a visible, deliberate choice.
pub fn show_notebook_picker(&mut self, page: u32, mode: &str) {
    self.notebook_picker_rows(page.saturating_mul(PAGE_ROWS), false, mode);
}

/// "Show more accounts" in the notebook flavors: append the next batch,
/// probing only the NEW rows.
pub fn append_notebook_picker_rows(&mut self, start: u32, mode: &str) {
    self.notebook_picker_rows(start, true, mode);
}

/// Paint `PAGE_ROWS` notebook-address rows from `start` (replacing the list,
/// or appending to it), then probe the new ones' used/new status off-thread.
fn notebook_picker_rows(&mut self, start: u32, append: bool, mode: &str) {
    let st = self;
    if st.keys.material.is_none() {
        st.view.account_picker.accounts_loading = false;
        return;
    }
    // Paint immediately with local data — the "notebook" pill for indexes
    // already in the index file, plain rows otherwise. The used/new probe
    // is network, so it runs OFF the main thread below; before this, tapping
    // "+ New notebook" hung the UI on up to 5 blocking HTTP calls
    // (Sal 2026-07-13).
    let mut rows = st.index_rows_from(start, PAGE_ROWS);
    let page = start / PAGE_ROWS;
    let mut to_probe: Vec<(u32, String)> = Vec::new(); // (receive index, address)
    for row in &mut rows {
        let index = row.index as u32;
        if st.notebooks.as_ref().and_then(|ix| ix.get(st.account, index)).is_some() {
            row.pill = "notebook".into();
        } else {
            to_probe.push((index, row.address.to_string()));
        }
    }
    let more = more_after(&rows, PAGE_ROWS);
    if append {
        st.view.account_picker.accounts.extend(rows);
    } else {
        st.view.account_picker.accounts = rows;
    }
    st.view.account_picker.account_page = page as i32;
    st.view.account_picker.accounts_can_load_more = more;
    st.view.account_picker.accounts_loading = false;
    st.view.account_picker.account_pick_mode = mode.into();
    st.view.ui.screen = Route::AccountPicker;

    // Probe used/new on a worker thread; results fill the pills in via the
    // shared apply-pending trampoline (offline / no rows → plain rows).
    let Some(base) = st.base_url() else { return };
    if to_probe.is_empty() {
        return;
    }
    let network = st.network;
    let account = st.account;
    let creds = st.core_rpc_creds_for(&base, network);
    let watch = st.core_rpc_watch.clone();
    let weak = st.poster.clone();
    let mode_owned = mode.to_string();
    std::thread::spawn(move || {
        let _net_guard = NetOpGuard::new(weak.clone());
        let mut results: Vec<(u32, &'static str, String)> = Vec::new();
        // A malformed node URL degrades exactly like "offline" below (empty
        // results → plain rows) rather than a new error path.
        if let Ok(client) = open_client_watched(&base, network, creds, &watch) {
            for (index, addr) in &to_probe {
                if let Ok((used, balance)) = client.address_probe(addr) {
                    let pill = if used { "used" } else { "new" };
                    let bal = if used { format!("{} sats", commas(balance)) } else { String::new() };
                    results.push((*index, pill, bal));
                }
            }
        }
        let r = PickerProbeResult { account, mode: mode_owned, rows: results };
        post(&weak, move |st| st.apply_picker_probe_result(r));
    });
}

/// Deliberate notebook creation for receive `index` of the ACTIVE
/// account: add it to the index file (if missing), persist, and extend
/// the address cache. The ONLY entry points are user intent — the create
/// dialog, an import's account pick (notebook 0), and APP_KEY automation
/// boots (their index choice is explicit config).
pub fn ensure_notebook(&mut self, index: u32) {
    let st = self;
    let account = st.account;
    let Some(ix) = st.notebooks.as_mut() else { return };
    if !ix.ensure(account, index) {
        return;
    }
    st.save_notebooks();
    if !st.nb_addrs.iter().any(|(a, ..)| *a == index) {
        if let Some(material_str) = st.keys.material.as_deref() {
            if let Ok(material) = parse_key_material(material_str, st.network) {
                if let Ok(i) = realize(&material, st.network, account, index) {
                    st.nb_addrs.push((
                        index,
                        i.address.clone(),
                        hex::encode(&i.output_x()[..4]),
                    ));
                }
            }
        }
    }
}

/// Build the notebook-list rows (screen 17) from the index plus each
/// notebook's store on disk. Snippet and unread respect that notebook's
/// sender filter, so the row preview matches what opening it reveals.
pub fn update_notebook_list(&mut self) {
    let st = self;
    let Some(ix) = &st.notebooks else { return };
    st.view.notebooks.can_create_notebook = st.keys.material
            .as_deref()
            .map(|m| is_multi_notebook(m, st.network))
            .unwrap_or(false);
    let mut active_rows: Vec<crate::NotebookItem> = Vec::new();
    let mut archived_rows: Vec<crate::NotebookItem> = Vec::new();
    for meta in ix.books(st.account) {
        let Some((_, address, _)) = st.nb_addrs.iter().find(|(a, ..)| *a == meta.index) else {
            continue;
        };
        let store = st.notebook_store(meta.index);
        let (snippet, meta_line, unread) = match &store {
            Some(s) => {
                let visible: Vec<&app_core::store::NoteRecord> = s.visible_notes().collect();
                let snippet = visible
                    .last()
                    .map(|n| {
                        n.text
                            .as_deref()
                            .map(str::trim)
                            .filter(|t| !t.is_empty())
                            .unwrap_or("(encrypted)")
                            .to_string()
                    })
                    .unwrap_or_else(|| "No notes yet".into());
                let meta_line = format!(
                    "{} · {} sats · {} note{}",
                    addr_short(address),
                    commas(s.balance()),
                    visible.len(),
                    if visible.len() == 1 { "" } else { "s" }
                );
                (snippet, meta_line, s.unread_visible_count())
            }
            None => ("No notes yet".into(), format!("{} · not scanned yet", addr_short(address)), 0),
        };
        let row = crate::NotebookItem {
            index: meta.index as i32,
            name: st.notebook_display_name(meta.index).into(),
            snippet: snippet.into(),
            meta: meta_line.into(),
            unread: match unread {
                0 => "".into(),
                1 => "1 new".into(),
                n => format!("{n} new").into(),
            },
            active: st.ident.as_ref().map(|i| i.index) == Some(meta.index),
        };
        if meta.archived {
            archived_rows.push(row);
        } else {
            active_rows.push(row);
        }
    }
    println!("cb: notebooks list n={} archived={}", active_rows.len(), archived_rows.len());
    st.view.ui.notebooks = active_rows;
    // `Notebooks.archived-notebooks` is not part of the shell views: build the
    // Slint rows for it from the shell rows.
    let archived_slint: Vec<crate::NotebookItem> = archived_rows
        .iter()
        .map(|r| crate::NotebookItem {
            index: r.index,
            name: r.name.as_str().into(),
            snippet: r.snippet.as_str().into(),
            meta: r.meta.as_str().into(),
            unread: r.unread.as_str().into(),
            active: r.active,
        })
        .collect();
    st.view.notebooks.archived_notebooks = archived_slint;
    st.view.notebooks.archived_toggle_label = if archived_rows.is_empty() {
            String::new()
        } else {
            format!("Archived ({})", archived_rows.len())
        }
        .into();
}
}

impl State {
pub fn on_settings_open(&mut self) {
        self.open_settings_screen(false);
    }

/// Shared by the normal Settings entry (`on_settings_open`, the notebook
/// list's gear) and Compose's "Edit compose defaults…" row
/// (`on_compose_edit_defaults`, plans/PLAN-graffito-compose-simplify.md), which
/// wants the SAME screen filtered down to just the "Compose defaults" card
/// — `subset_compose` drives `Settings.settings-compose-only` (read by
/// settings.slint to hide every other card) and picks the log line: plain
/// `cb: settings-open` stays byte-identical for the normal entry,
/// `cb: settings-open subset=compose` for the filtered one, so a suite can
/// tell them apart. Back always lands on `return-screen` — Compose for the
/// filtered entry (wired by `on_compose_edit_defaults` after this call, so
/// the round trip re-runs the estimate via `Compose.compose-defaults-return`),
/// Notebooks/Home for the normal one, exactly as before.
pub fn open_settings_screen(&mut self, subset_compose: bool) {
        self.view.ui.return_screen = if self.view.ui.screen == Route::Notebooks { Route::Notebooks } else { Route::Home };
        self.view.settings.settings_compose_only = subset_compose;
        if subset_compose {
            println!("cb: settings-open subset=compose");
        } else {
            println!("cb: settings-open");
        }
        self.clear_reveal();
        self.view.ui.status = "".into();
        self.view.settings.chunk_custom = false;
        self.load_backend_settings();
        self.refresh_node_health();
        // Settings shows identity/network/note-size fields that used to be set
        // only by update_home; onboarding now lands on the list (not a home),
        // so populate them here too or the "Change account…" row (gated on
        // settings-hierarchical) is missing on the first Settings visit.
        self.update_settings_identity();
        self.update_spending_ui();
        if self.spending_capable
            && self.store.as_ref().map(|st| st.spending.enabled).unwrap_or(false)
            && !self.spending_scanned
        {
            self.spending_refresh_async();
        }
        // Fresh entry from the list starts at the top; returning from a Settings
        // sub-screen (via nav-back, which doesn't call this) keeps its position.
        self.view.settings.settings_scroll_y = 0.0;
        self.view.ui.screen = Route::Settings;
        // The spending scan above wrote its progress for the screen we left.
        self.settle_settings_status();
    }

pub fn on_open_notebook(&mut self, index: i32) {
        let Some(material) = self.keys.material.clone() else {
            return;
        };
        self.nb_index = index.max(0) as u32;
        println!("cb: open-notebook index={}", self.nb_index);
        match self.activate(&material, false) {
            Ok(()) => {
                self.update_home();
                self.view.ui.screen = Route::Home; // paint first — the scan runs in the background
                self.refresh_async();
                self.spending_refresh_async(); // CHANGE 5: was missing — Sal's finding
            }
            Err(e) => self.view.ui.status = e.to_string().into(),
        }
    }

pub fn on_create_notebook(&mut self) {
        // Address-first, then name-first: "+ New notebook" opens the
        // account picker (used/new pills + balances) so recovering a used
        // address is a visible choice; the naming dialog follows the pick.
        // Nothing is derived or persisted until the dialog's Create.
        let Some(material) = self.keys.material.clone() else {
            return;
        };
        if !is_multi_notebook(&material, self.network) {
            return; // button is hidden; a stray call must not add phantom rows
        }
        println!("cb: create-notebook picker open");
        self.view.account_picker.nb_create_name = "".into();
        self.show_notebook_picker(0, "notebook");
    }

pub fn on_nb_rename_start(&mut self, index: i32, _display: String) {
        // Prefill the RAW local name (the display name may be the address
        // short form, which must not become a name by accident).
        let raw = self
            .notebooks
            .as_ref()
            .and_then(|ix| ix.get(self.account, index.max(0) as u32))
            .map(|m| m.name.clone())
            .unwrap_or_default();
        self.view.modals.nb_rename_input = raw.into();
        self.view.ui.nb_rename_index = index;
    }

pub fn on_nb_archive(&mut self, index: i32, archived: bool) {
        let index = index.max(0) as u32;
        if self.notebooks.is_none() {
            return;
        }
        if archived {
            // One guard only: funds never disappear from view silently —
            // sweep first. Archiving EVERY notebook is allowed (the list
            // shows its empty state); Restore brings any of them back.
            let balance = self.notebook_store(index).map(|st2| st2.balance()).unwrap_or(0);
            if balance > 0 {
                self.view.ui.status = format!(
                        "this notebook holds {} sats — consolidate the wallet first (Coins)",
                        commas(balance)
                    )
                    .into();
                return;
            }
        }
        let account = self.account;
        if archived {
            // An archived notebook's "only these senders" filter goes with it.
            if let Some((_, addr, _)) = self.nb_addrs.iter().find(|(i, _, _)| *i == index) {
                self.only_senders.remove(addr);
            }
        }
        if let Some(ix) = self.notebooks.as_mut() {
            ix.set_archived(account, index, archived);
            self.save_notebooks();
            println!("cb: archive-notebook index={index} archived={archived}");
        }
        self.view.ui.status = "".into();
        self.update_notebook_list();
    }
}
