//! Screen.note — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

/// Repaint screen 5's locked-note unlock block for the note `on_open_note`
/// just resolved.
///
/// - Not locked (`n.locked` is `None`, whether it's a plaintext note or an
///   already-unlocked one): everything hidden.
/// - A SELF-note (`locked.is_self()`, plans/PLAN-graffito-self-pw.md): checked
///   FIRST — unlike a directed note, the author always holds the enc key
///   `unlock_self` needs, so there is no `SenderCannotReopen` case here at
///   all. `FLAG_PW` shows the password field (+ Unlock button, unchanged
///   shape); `FLAG_MLKEM` alone (no password) still needs an Unlock button
///   to try the already-loaded imported key, which the DIRECTED-note
///   "nothing can help" caption-only block never offered — see
///   `note-unlock-show-button`.
/// - `FLAG_PW` set, and NOT a sender-side ML-KEM note (see below): a
///   passphrase can genuinely unlock it — show the field + Unlock button.
/// - Otherwise (locked, no password layer to type, OR an own note carrying
///   `FLAG_MLKEM`): nothing the user can type will help, so an explanatory
///   caption replaces the input entirely. An own note with `FLAG_MLKEM`
///   (with or without `FLAG_PW` alongside it) is `unlock_sent`'s
///   `SenderCannotReopen` case UNCONDITIONALLY — the sender never held the
///   recipient's decapsulation key, so no password will ever complete it,
///   which is why this case is checked FIRST (among directed notes) and
///   short-circuits past the password branch even when `FLAG_PW` is also
///   set.
pub fn refresh_note_unlock_ui(v: &mut crate::Views, n: &app_core::store::NoteRecord) {
    use app_core::notes_core::envelope::{FLAG_MLKEM, FLAG_PW};

    // Multi-recipient pq notes (plans/PLAN-graffito-multi-pq.md) populate
    // `locked_multi` instead of `locked` (never both) — this block treats
    // them identically to a single-recipient directed pq note in every way
    // that matters here: never self (FLAG_MULTI always implies
    // FLAG_DIRECTED), and the same password/ML-KEM/SenderCannotReopen
    // captions apply verbatim (`pq_flags`/`received` drive all of that,
    // not the locked-body shape).
    let locked = n.locked.is_some() || n.locked_multi.is_some();
    v.ui.note_locked = locked;
    v.note.note_unlock_busy = false;
    v.ui.note_unlock_show_button = false;
    if !locked {
        v.note.note_unlock_needs_password = false;
        v.ui.note_unlock_caption = "".into();
        v.note.note_unlock_passphrase = "".into();
        return;
    }
    let is_self =
        n.locked.as_ref().map(app_core::notes_core::pq::LockedBody::is_self).unwrap_or(false);
    if is_self {
        let needs_password = n.pq_flags & FLAG_PW != 0;
        let needs_mlkem = n.pq_flags & FLAG_MLKEM != 0;
        v.note.note_unlock_needs_password = needs_password;
        v.ui.note_unlock_caption = if needs_mlkem && needs_password {
                "Also needs your quantum key to reopen — you'll be asked if it isn't \
                 loaded. Losing either the password or the key loses this note forever."
                    .to_string()
            } else if needs_mlkem {
                "Needs your quantum key to reopen (Settings → Quantum keys). Losing it \
                 loses this note forever, even with your recovery phrase or key backup."
                    .to_string()
            } else {
                String::new()
            }
            .into();
        v.ui.note_unlock_show_button = true;
        v.note.note_unlock_passphrase = "".into();
        return;
    }
    let sender_kem_locked = !n.received && (n.pq_flags & FLAG_MLKEM != 0);
    if sender_kem_locked {
        v.note.note_unlock_needs_password = false;
        v.ui.note_unlock_caption = "Can't re-read this note — it's sealed to the recipient's key.".into();
    } else if n.pq_flags & FLAG_PW != 0 {
        v.note.note_unlock_needs_password = true;
        v.ui.note_unlock_caption = "".into();
    } else {
        v.note.note_unlock_needs_password = false;
        v.ui.note_unlock_caption = "Sealed to a quantum key this device doesn't hold.".into();
    }
    v.note.note_unlock_passphrase = "".into();
}

/// Build screen 5's detail text block for note `n` — shared by
/// `on_open_note` (the normal, store-backed render, `text_override: None`)
/// and `on_unlock_note`'s SELF-note view-only path (plans/PLAN-graffito-self-pw.md),
/// which passes the just-decrypted plaintext as `text_override` WITHOUT
/// writing it into `n.text`/the store: a self-pq note's second factor stays
/// load-bearing on every future open, so nothing about this render may
/// persist. `text_override` always wins over `n.text` when present (it is
/// only ever passed when `n.text` is `None`, but preferring it here keeps
/// the precedence explicit rather than accidental).
pub fn format_note_detail(n: &app_core::store::NoteRecord, watch: bool, text_override: Option<&str>) -> String {
    let short_id = &n.note_id[..8.min(n.note_id.len())];
    format!(
        "{}\n\nid: {}…\nkind: {}{}{}\ntxids: {}\nheight: {}\n{}{}",
        text_override.or(n.text.as_deref()).unwrap_or(if n.locked.is_some() || n.locked_multi.is_some() {
            "(locked — see below to unlock)"
        } else if watch && n.private {
            "(private — the key that reads this note isn't on this device)"
        } else {
            "(not decryptable)"
        }),
        short_id,
        if n.received { "received" } else { "own" },
        if n.directed { " · directed" } else { "" },
        if n.private { " · private" } else { " · public" },
        n.txids.join(", "),
        n.height.map(|h| h.to_string()).unwrap_or_else(|| "unconfirmed".into()),
        n.sender.as_deref().map(|a| format!("from: {a}\n")).unwrap_or_default(),
        // Multi-recipient note: list EVERY recipient (one per line,
        // output order); the singular field only names the first.
        if n.recipients.is_empty() {
            n.recipient.as_deref().map(|a| format!("to: {a}\n")).unwrap_or_default()
        } else {
            format!("to ({}): {}\n", n.recipients.len(), n.recipients.join("\n    "))
        },
    )
}

/// Typed lifecycle of a note record (`NoteItem.status`): a pending note the
/// mempool lost is `Dropped`. Mapped from the record's status, never from
/// its height, so a received unconfirmed note is never `Confirmed`.
pub fn note_status_of(n: &app_core::store::NoteRecord) -> crate::NoteStatus {
    use app_core::store::NoteStatus as S;
    match n.status {
        S::Pending if n.dropped => crate::NoteStatus::Dropped,
        S::Pending => crate::NoteStatus::Pending,
        S::Confirmed => crate::NoteStatus::Confirmed,
        S::Orphaned => crate::NoteStatus::Orphaned,
    }
}

/// Unix seconds for a note: block time when confirmed (local compose time
/// when the record has no block time), local compose time otherwise; 0 when
/// the record holds neither (a received unconfirmed note).
pub fn note_time_unix(n: &app_core::store::NoteRecord) -> i64 {
    let t = if n.status == app_core::store::NoteStatus::Confirmed {
        n.blocktime.or(n.created_at)
    } else {
        n.created_at.or(n.blocktime)
    };
    t.map(|t| t.min(i64::MAX as u64) as i64).unwrap_or(0)
}

/// The note's text alone: empty while locked or when it cannot be decrypted.
/// `text_override` is the just-unlocked text of a view-only self-note.
pub fn note_body(n: &app_core::store::NoteRecord, text_override: Option<&str>) -> String {
    if text_override.is_none() && (n.locked.is_some() || n.locked_multi.is_some()) {
        return String::new();
    }
    text_override.or(n.text.as_deref()).unwrap_or("").to_string()
}

/// One-line preview of a note body: whitespace runs (line breaks included)
/// collapse to one space, then at most [`PREVIEW_CHARS`] characters, cut at a
/// character boundary.
pub fn note_preview(body: &str) -> String {
    body.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(PREVIEW_CHARS).collect()
}

/// Length cap of `NoteItem.body_preview`, in characters.
pub const PREVIEW_CHARS: usize = 280;

/// The sender of a note as the read-path views report it.
pub struct SenderInfo {
    pub label: String,
    pub address: String,
    pub kind: crate::SenderKind,
}

impl State {
/// Who sent `n`, for `NoteItem.sender_*` and `NoteView.note_sender*`: an own
/// note is `Own` (no label; the address is the notebook's); a received note
/// with no sender is `Unknown`; a sender that is one of the user's own other
/// notebooks or accounts is `SelfOther` with the sender sheet's
/// "Self · <notebook>" label (`sender_label`); a saved contact is `Contact`
/// with its name; any other address is `Address` with no label.
pub fn sender_info(&self, store: &app_core::store::Store, n: &app_core::store::NoteRecord) -> SenderInfo {
    use crate::SenderKind as K;
    if !n.received {
        return SenderInfo { label: String::new(), address: store.address.clone(), kind: K::Own };
    }
    let Some(addr) = n.sender.clone().filter(|a| !a.is_empty()) else {
        return SenderInfo { label: String::new(), address: String::new(), kind: K::Unknown };
    };
    let is_self = self.nb_addrs.iter().any(|(_, a, _)| *a == addr) || self.xacct_addrs.iter().any(|(_, a)| *a == addr);
    if is_self {
        let label = self.sender_label(&addr);
        return SenderInfo { label, address: addr, kind: K::SelfOther };
    }
    let name = self.contact_name(&addr);
    let kind = if name.is_empty() { K::Address } else { K::Contact };
    SenderInfo { label: name, address: addr, kind }
}

/// Whether Speed up would be accepted for `n` (see `fill_note_structured`):
/// the one rule behind `NoteView.note_bumpable` and the Activity row's
/// `bumpable`.
pub fn note_bumpable(&self, store: &app_core::store::Store, n: &app_core::store::NoteRecord) -> bool {
    let watch = self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false);
    let own_pending = !n.received && n.status == app_core::store::NoteStatus::Pending;
    if !own_pending {
        return false;
    }
    if watch {
        self.base_url().is_some() && !n.txids.is_empty()
    } else {
        app_core::compose::bump_refusal(store, n).is_ok()
    }
}

/// Fill the structured twins of the detail text (`NoteView.note_status` …
/// `note_can_resend`) for note `id` from its record.
///
/// `note_bumpable` is exactly what Speed up accepts: a keyed notebook asks
/// `app_core::compose::bump_refusal` (the predicate `bump_fee_build` and
/// `on_act_bump_open` use), a watch-only one what `watch_bump_open` needs (an
/// own pending note with a txid and a configured node; chain-recovered
/// records have no raw tx and no fee). `note_can_resend` is what
/// `on_act_retry` accepts for an own pending note: the stored raw tx
/// (case a), else a configured node to fetch it from (case b) — except a
/// Dropped note, which needs the stored tx (the node cannot return it).
/// `keep_unlocked`: leave `note_body` / `note_is_locked` alone (a view-only
/// self-note unlock that must not be re-locked by a refresh).
pub fn fill_note_structured(&mut self, id: &str, keep_unlocked: bool) {
    let Some(store) = self.store.as_ref() else { return };
    let Some(n) = store.notes.iter().find(|n| n.note_id == id).cloned() else { return };
    let own_pending = !n.received && n.status == app_core::store::NoteStatus::Pending;
    let has_raw = n.raw_hex.as_deref().map(|r| !r.is_empty()).unwrap_or(false);
    let node = self.base_url().is_some() && !n.txids.is_empty();
    let bumpable = self.note_bumpable(store, &n);
    // An own pending note that cannot be sped up says why (one line, no note content): otherwise a missing
    // Speed up has no trace (Wave 5A's first real-mode run).
    if own_pending && !bumpable && !self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false) {
        if let Err(e) = app_core::compose::bump_refusal(store, &n) {
            println!("cb: note-bump refused id={} reason={e}", n.note_id);
        }
    }
    // A Dropped note (the mempool lost it) needs its cached raw tx: the node no
    // longer has it, so case (b) could only fail.
    let can_resend = own_pending && (has_raw || (node && !n.dropped));
    let info = self.sender_info(store, &n);
    let recipients: Vec<crate::NoteParty> = if !n.recipients.is_empty() {
        n.recipients.clone()
    } else {
        n.recipient.clone().into_iter().collect()
    }
    .into_iter()
    .map(|a| crate::NoteParty { label: self.contact_name(&a), address: a })
    .collect();
    let v = &mut self.view.note;
    v.note_status = note_status_of(&n);
    v.note_is_own = !n.received;
    v.note_is_private = n.private;
    if !keep_unlocked {
        v.note_is_locked = n.locked.is_some() || n.locked_multi.is_some();
        v.note_body = note_body(&n, None);
    }
    v.note_is_directed = n.directed;
    v.note_height = n.height.map(|h| h.min(i32::MAX as u64) as i32).unwrap_or(0);
    v.note_time_unix = note_time_unix(&n);
    v.note_sender = crate::NoteParty { label: info.label, address: info.address };
    v.note_sender_kind = info.kind;
    v.note_recipients = recipients;
    v.note_bumpable = bumpable;
    v.note_can_resend = can_resend;
}

/// Re-derive the structured fields of the open note after the store's notes
/// changed (a scan page, a confirmation), so a pending note does not stay
/// "pending" or bumpable under the user's eyes.
pub fn refresh_open_note(&mut self) {
    if self.view.ui.screen != Route::Note {
        return;
    }
    let id = self.view.ui.note_view_id.to_string();
    let locked_now = self
        .store
        .as_ref()
        .and_then(|s| s.notes.iter().find(|n| n.note_id == id))
        .map(|n| n.locked.is_some() || n.locked_multi.is_some())
        .unwrap_or(false);
    // A view-only unlocked self-note is still `locked` in the store.
    let keep = locked_now && !self.view.ui.note_locked;
    self.fill_note_structured(&id, keep);
}

/// Forget what a closed Note screen held: the full text (`note_body`), the
/// detail string (it carries a view-only unlocked self-note's text) and the
/// typed passphrase. Re-opening the note re-fills them.
pub(in crate::app) fn clear_note_secrets(&mut self) {
    self.view.note.note_body = String::new();
    self.view.note.note_detail = String::new();
    self.view.note.note_unlock_passphrase = "".into();
}

/// Run by the driver before every publish: what must not outlive a screen.
/// - Leaving the Note screen clears its secrets; coming back to it (Reply
///   then Back) with nothing left re-opens the note by `note_view_id`.
/// - The QR zoom closes on any route change, and its title, value and QR are
///   cleared whenever it is closed.
/// - The Review screen's plaintext of a private note is dropped unless
///   Review is up with its bound compose payload (`settle_confirm_plaintext`).
/// Derived status flags: `status_fee_too_low` is true exactly while the
/// status line carries the node's fee refusal, so it clears with the status.
/// `status_erase_failed` and `pq_import_error_kind` follow their lines in the same way.
pub fn refresh_status_flags(&mut self) {
    self.view.ui.status_fee_too_low = self.view.ui.status.contains(crate::copy::NODE_FEE_TOO_LOW);
    self.view.ui.status_erase_failed = crate::copy::is_failed_erase(&self.view.ui.status);
    let q = &mut self.view.quantum_keys;
    q.pq_import_error_kind = crate::QuantumMessageKind::of(&q.pq_import_error);
}

pub fn settle_screens(&mut self) {
    self.settle_away();
    self.settle_notebooks();
    self.settle_pending_unlock();
    self.settle_person_ask();
    self.settle_left_quantum_key();
    self.refresh_status_flags();
    self.settle_create_guard();
    self.settle_import_question();
    self.update_fees_gate();
    let (was, now) = (self.settled_route, self.view.ui.screen);
    if was == Route::Note && now != Route::Note {
        self.clear_note_secrets();
    } else if was != Route::Note && now == Route::Note && self.view.note.note_detail.is_empty() {
        let id = self.view.ui.note_view_id.to_string();
        if !id.is_empty() {
            self.on_open_note(id);
        }
    }
    if was != now && now == Route::Sweep {
        // Back from the list of external wallets, which may have changed.
        self.update_sweep_screen();
    }
    if was != now && self.view.ui.qr_zoom_open {
        self.view.ui.qr_zoom_open = false;
    }
    if !self.view.ui.qr_zoom_open
        && (!self.view.ui.qr_zoom_title.is_empty()
            || !self.view.ui.qr_zoom_value.is_empty()
            || !self.view.ui.qr_zoom_qr.is_empty())
    {
        self.view.ui.qr_zoom_title = String::new();
        self.view.ui.qr_zoom_value = String::new();
        self.view.ui.qr_zoom_qr = Default::default();
    }
    self.settle_confirm_plaintext();
    self.settled_route = self.view.ui.screen;
}

/// Sender-filter label rules, in priority order: "Self · <notebook>" when
/// the sender is one of the ACTIVE account's addresses (this notebook's
/// own notes, or directed notes from a sibling notebook),
/// "Self · account N" when it belongs to another of our accounts (rev-3
/// follow-up 3 — accounts are separate wallets, but the sender is still
/// us), the contact name when known, else the short address form.
pub fn sender_label(&self, key: &str) -> String {
    let st = self;
    if let Some((index, ..)) = st.nb_addrs.iter().find(|(_, a, _)| a == key) {
        return format!("Self · {}", st.notebook_display_name(*index));
    }
    if let Some((acct, _)) = st.xacct_addrs.iter().find(|(_, a)| a == key) {
        return format!("Self · account {acct}");
    }
    if let Some(c) = st.contacts.iter().find(|c| c.address == key && !c.name.is_empty()) {
        return c.name.clone();
    }
    addr_short(key)
}
}

impl State {
pub fn on_unlock_note(&mut self) {
        // User-initiated tap — the LAUNCH-PATH rule's other sanctioned door
        // (besides opening the Quantum keys screen, and — since
        // plans/PLAN-graffito-self-pw.md — the Security panel's own header tap)
        // for loading an imported ML-KEM secret from the Keychain this
        // session. Runs before the borrows below so it never conflicts
        // with them.
        self.ensure_pq_imported_loaded();
        let note_id = self.view.ui.note_view_id.to_string();
        let Some(identity) = self.ident.as_ref().and_then(|i| i.full()) else {
            self.view.ui.status = "no identity".into();
            return;
        };
        let identity = identity.clone_fields();
        let password = zeroize::Zeroizing::new(self.view.note.note_unlock_passphrase.as_str().to_string());
        self.view.note.note_unlock_busy = true;

        // A SELF-note's locked body goes through the VIEW-ONLY path
        // (plans/PLAN-graffito-self-pw.md): `unlock_note`/`unlock_sent` refuse it
        // outright (`is_self()` discriminates in notes-core), so this check
        // must happen before picking which store fn to call at all.
        let is_self = self
            .store
            .as_ref()
            .and_then(|store| store.notes.iter().find(|n| n.note_id == note_id))
            .and_then(|n| n.locked.as_ref())
            .map(app_core::notes_core::pq::LockedBody::is_self)
            .unwrap_or(false);

        if is_self {
            // View-only: NEVER persisted, and `locked` never clears — every
            // future open asks again (the whole point of the second
            // factor). `unlock_note_view` takes `&self`, so nothing here
            // mutates the store — no `save_store()`, unlike the directed
            // path below.
            let mlkem_secret = self.keys.pq_imported.as_ref().map(|kp| kp.secret());
            let result = match self.store.as_ref() {
                Some(store) => store.unlock_note_view(
                    &note_id,
                    &identity,
                    mlkem_secret.as_ref(),
                    Some(password.as_str()),
                ),
                None => Err(app_core::Error::Store("no store".into())),
            };
            self.view.note.note_unlock_busy = false;
            match result {
                Ok(text) => {
                    println!("cb: unlock-note ok view-only");
                    let watch = self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false);
                    if let Some(n) =
                        self.store.as_ref().and_then(|store| store.notes.iter().find(|n| n.note_id == note_id))
                    {
                        let detail = format_note_detail(n, watch, Some(text.as_str()));
                        self.view.note.note_detail = detail.into();
                        self.view.note.note_body = note_body(n, Some(text.as_str()));
                    }
                    self.view.note.note_is_locked = false;
                    self.view.ui.note_locked = false;
                    self.view.note.note_unlock_needs_password = false;
                    self.view.ui.note_unlock_show_button = false;
                    self.view.ui.note_unlock_caption = "".into();
                    self.view.note.note_unlock_passphrase = "".into();
                }
                Err(e) => {
                    println!("cb: unlock-note err={e}");
                    self.view.ui.status = format!("couldn't unlock: {e}").into();
                }
            }
            return;
        }

        let secrets = mlkem_secrets_for(self.ident.as_ref().unwrap(), self.keys.pq_imported.as_ref());
        let result = match self.store.as_mut() {
            Some(store) => store.unlock_note(&note_id, &identity, &secrets, Some(password.as_str())),
            None => Err(app_core::Error::Store("no store".into())),
        };
        self.view.note.note_unlock_busy = false;
        match result {
            Ok(_text) => {
                println!("cb: unlock-note ok");
                self.save_store();
                self.update_home();
                // U4: was `w.global::<Home>().invoke_open_note(...)` — that
                // re-enters the SAME `&mut self` borrow now that on_open_note
                // is a method rather than a fresh `st.borrow_mut()`, so call
                // it directly instead of round-tripping through Slint.
                self.on_open_note(note_id.into());
            }
            Err(e) => {
                println!("cb: unlock-note err={e}");
                self.view.ui.status = format!("couldn't unlock: {e}").into();
            }
        }
    }

pub fn on_open_note_web(&mut self) {
        let url = self.view.note.note_web_url.to_string();
        if url.is_empty() {
            return;
        }
        println!("cb: open-note-web url={url}");
        let _ = self.host.open_url(&url);
    }

pub fn on_reply_to_note(&mut self) {
        let addr = self.view.note.note_reply_address.to_string();
        if addr.is_empty() {
            return;
        }
        println!("cb: reply to={addr}");
        self.view.ui.compose_return = Route::Note;
        self.pick_contact_core(&addr);
    }

pub fn on_reply_all_to_note(&mut self) {
        let addrs: Vec<String> = self.view.note.note_reply_set.iter().map(|c| c.address.to_string()).collect();
        let Some((first, rest)) = addrs.split_first() else { return };
        println!("cb: reply-all to={} n={}", addrs.join(","), addrs.len());
        self.view.ui.compose_return = Route::Note;
        // pick_contact_core resets the compose session (clearing any prior
        // to_addresses_extra) before we seed the rest as extra chips.
        self.pick_contact_core(first);
        self.to_addresses_extra = rest.to_vec();
        self.refresh_to_chips();
        self.refresh_compose();
    }
}
