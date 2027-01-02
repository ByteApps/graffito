//! Screen.confirm — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;
use crate::secret::Secret;

/// `ConfirmCtx.prevouts` for a notebook compose's spent coins — every input
/// is this notebook's own single address (coin control only ever selects
/// among this notebook's own UTXOs, so one address covers every entry).
/// `spent` is `NoteTx.spent_outpoints` — internal (non-reversed) txid
/// bytes, matching `compose::record_composed_note`'s own reversal.
pub fn notebook_prevouts(
    store: &Store,
    address: &str,
    name: &str,
    spent: &[([u8; 32], u32)],
) -> HashMap<String, app_core::confirm::PrevoutInfo> {
    spent
        .iter()
        .map(|(txid, vout)| {
            let mut d = *txid;
            d.reverse();
            let txid_hex = hex::encode(d);
            let value =
                store.utxos.iter().find(|u| u.txid == txid_hex && u.vout == *vout).map(|u| u.value).unwrap_or(0);
            (
                format!("{txid_hex}:{vout}"),
                app_core::confirm::PrevoutInfo {
                    value,
                    address: Some(address.to_string()),
                    source: format!("Notebook · {name}"),
                },
            )
        })
        .collect()
}

/// `ConfirmCtx.prevouts` from already-known inputs whose value is already
/// in hand (gathered while building a sweep/consolidate tx, unlike
/// `notebook_prevouts`'s compose-path shape which must look values up) —
/// every entry gets the SAME address + source label. Multi-source flows
/// (wallet sweep, wconsol) build the map entry-by-entry themselves instead
/// (each input needs its OWN owning notebook's label).
pub fn labeled_prevouts(
    inputs: &[app_core::store::TxInput],
    address: Option<&str>,
    source: &str,
) -> HashMap<String, app_core::confirm::PrevoutInfo> {
    inputs
        .iter()
        .map(|inp| {
            (
                format!("{}:{}", inp.txid, inp.vout),
                app_core::confirm::PrevoutInfo {
                    value: inp.value,
                    address: address.map(str::to_string),
                    source: source.to_string(),
                },
            )
        })
        .collect()
}

/// The derived display facts `show_confirm` publishes next to the rows
/// (`ConfirmView::confirm_private` etc.). Everything here reads the decoded
/// [`app_core::confirm::TxSummary`] (byte truth); `ctx` only supplies the
/// contact name for an address the bytes already identified as a recipient.
pub(crate) struct ConfirmFacts {
    pub private: bool,
    pub directed: bool,
    pub recipient_name: String,
    pub total_sats: String,
    pub gift_sats: String,
    pub other_sats: String,
}

/// Grouped sats, "" for zero.
fn nonzero(sats: u64) -> String {
    if sats == 0 { String::new() } else { commas(sats) }
}

pub(crate) fn confirm_facts(sum: &app_core::confirm::TxSummary, ctx: &app_core::confirm::ConfirmCtx) -> ConfirmFacts {
    let recipient_rows = sum.outputs.iter().filter(|o| o.kind == "recipient").count();
    // A name only for exactly ONE recipient output that has a contact name.
    let recipient_name = if recipient_rows != 1 {
        String::new()
    } else if !ctx.recipients.is_empty() {
        ctx.recipients.first().and_then(|(_, n)| n.clone()).unwrap_or_default()
    } else {
        ctx.recipient_name.clone().unwrap_or_default()
    };
    ConfirmFacts {
        private: sum.private_note,
        directed: recipient_rows > 0,
        recipient_name,
        // No fee means the input amounts are unknown or inconsistent (e.g. a
        // stored record whose coins are pruned reads 0): no total either.
        total_sats: sum.fee.and(sum.total_leaving).map(commas).unwrap_or_default(),
        // Only a note gives a gift: a sweep labels its destination
        // "recipient" too, and carries no note header.
        gift_sats: if sum.note_flags.is_some() { nonzero(sum.recipient_total) } else { String::new() },
        other_sats: nonzero(sum.other_total),
    }
}

/// The text the user typed for the PRIVATE note `pending` is about to
/// publish, or `None` when Review must not show one
/// (`ConfirmView::confirm_note_plaintext`).
///
/// Binding: the three compose payloads carry `text` next to the signed
/// `raw_hex` because ONE handler call built both — the text is the exact
/// `&str` handed to the sealing builder (`compose_note`, the spending
/// PSBT builder, `sealed_note_payloads[_multi]`), captured at sign time,
/// never re-read from the live draft. On top of that, every condition here
/// is checked against the decoded bytes (`sum`, from `pending.raw_hex`):
/// - the signed header says private (FLAG_PRIVATE), and the payload agrees;
/// - the payload's txid is the decoded tx's txid; for a notebook compose
///   the `ComposedNote` that sealed the text must also hold these very
///   bytes (`composed.tx.raw_hex == pending.raw_hex`).
///
/// `show_confirm` then also re-opens the signed bytes ([`reopen_own_note`],
/// via `State::plaintext_reopens`) for a note without an ML-KEM or passphrase
/// layer and shows nothing unless they yield exactly this text.
///
/// Every other payload (externally-signed PSBT, sweep, consolidate,
/// rebroadcast, bump) is not this session's freshly sealed draft and gets
/// `None`. A public note gets `None` too: its text is already shown,
/// decoded or previewed, as `confirm_note`.
pub(crate) fn compose_plaintext(pending: &PendingBroadcast, sum: &app_core::confirm::TxSummary) -> Option<String> {
    if !sum.private_note || pending.txid != sum.txid {
        return None;
    }
    let text = match &pending.payload {
        PendingPayload::Compose { composed, text, private, .. } => {
            (*private && composed.tx.raw_hex == pending.raw_hex && composed.tx.txid_hex == sum.txid).then_some(text)
        }
        PendingPayload::ComposeSpending { text, private, .. } | PendingPayload::ComposeMixed { text, private, .. } => {
            private.then_some(text)
        }
        _ => None,
    }?;
    (!text.is_empty()).then(|| String::clone(text))
}

/// Byte truth for the reviewed plaintext: re-open the note in the signed tx
/// `raw_hex` the way this device opens its own sent notes from the chain
/// (`bundle::extract_notes`, author side) and return the text it yields, or
/// `None` when it does not open. `to` is the single directed recipient, if
/// any. Only meaningful for a note with neither FLAG_PW nor FLAG_MLKEM: an
/// ML-KEM layer is sealed to the recipient (the sender can never re-open it)
/// and a passphrase layer would need the password kept through Review plus a
/// second Argon2id run, so those stay bound by construction only.
pub(in crate::app) fn reopen_own_note(
    raw_hex: &str,
    identity: &app_core::notes_core::bundle::Identity,
    network: app_core::notes_core::Network,
    to: Option<&str>,
) -> Option<Zeroizing<String>> {
    use app_core::bitcoin;
    use app_core::notes_core::bundle::{extract_notes, OnchainTx, SyncBundle};
    let tx: bitcoin::Transaction = bitcoin::consensus::encode::deserialize_hex(raw_hex).ok()?;
    let btc = app_core::derive::btc_network(network);
    let first = tx.input.first()?.previous_output;
    let payloads = tx
        .output
        .iter()
        .filter_map(|o| app_core::notes_core::tx::op_return_payload(o.script_pubkey.as_bytes()).map(hex::encode))
        .collect();
    let output_addrs = tx
        .output
        .iter()
        .filter(|o| !o.script_pubkey.is_op_return())
        .filter_map(|o| bitcoin::Address::from_script(&o.script_pubkey, btc).ok().map(|a| a.to_string()))
        .collect();
    let onchain = OnchainTx {
        txid: tx.compute_txid().to_string(),
        height: None,
        blocktime: None,
        spends_from_self: true, // this device authored it
        payloads,
        pays_self: false,
        sender: None,
        author_candidates: Vec::new(),
        recipient: to.map(str::to_string),
        input_prevout_spks: Vec::new(),
        output_addrs,
        first_input_outpoint: Some(format!("{}:{}", first.txid, first.vout)),
    };
    let bundle = SyncBundle { notes_onchain: vec![onchain], ..Default::default() };
    extract_notes(&bundle, identity, network).into_iter().next()?.text.map(Zeroizing::new)
}

/// Whether `payload` is one that can carry a reviewed plaintext at all.
fn carries_plaintext(payload: &PendingPayload) -> bool {
    matches!(
        payload,
        PendingPayload::Compose { .. } | PendingPayload::ComposeSpending { .. } | PendingPayload::ComposeMixed { .. }
    )
}

/// One line on who can read the note in the tx under review
/// (`ConfirmView::confirm_readers`), from the signed header only: `flags` and
/// `multi` are `TxSummary::{note_flags, note_multi_count}`. `recipient_name`
/// is the single named contact (`ConfirmFacts::recipient_name`) or "".
///
/// Truth table (notes-core pq.rs): the sender re-opens a directed note from
/// the chain through the static-static ECDH secret, with the password when
/// FLAG_PW is set; FLAG_MLKEM is encapsulated to the RECIPIENT's key, which
/// the sender never holds, so the sender cannot decrypt it from the chain
/// (`SenderCannotReopen`). A self note's ML-KEM layer is the author's own
/// personal quantum key, so the author still reads it — with that key and
/// the seed. Empty for a tx with no decodable note header.
pub(crate) fn readers_line(flags: Option<u8>, multi: Option<u8>, recipient_name: &str) -> String {
    use app_core::notes_core::envelope::{FLAG_DIRECTED, FLAG_MLKEM, FLAG_PRIVATE, FLAG_PW};
    let Some(flags) = flags else { return String::new() };
    if flags & FLAG_PRIVATE == 0 {
        return "Anyone can read it on the blockchain, forever.".to_string();
    }
    let pw = flags & FLAG_PW != 0;
    let kem = flags & FLAG_MLKEM != 0;
    if flags & FLAG_DIRECTED == 0 {
        return match (kem, pw) {
            (false, false) => "Only you can read it, with your recovery phrase or key backup.",
            (false, true) => "Only you can read it, with your recovery phrase or key backup, and this password.",
            (true, false) => "Only you can read it, with your recovery phrase or key backup, and your quantum key.",
            (true, true) => "Only you can read it, with your recovery phrase or key backup, your quantum key and this password.",
        }
        .to_string();
    }
    let who = match multi {
        Some(n) => format!("the {n} recipients"),
        // Quoted, so a contact named e.g. "everyone" reads as a name and
        // never as a claim about who can read the note.
        None if !recipient_name.is_empty() => format!("\u{201c}{recipient_name}\u{201d}"),
        None => "the recipient".to_string(),
    };
    let pw_tail = if pw { ", with this password" } else { "" };
    if kem {
        format!("Only {who} can read it{pw_tail}. You can't decrypt it from the chain after sending.")
    } else {
        format!("Only you and {who} can read it{pw_tail}.")
    }
}

impl State {
/// Post-broadcast bookkeeping for a watch-mode compose: record the public
/// note as Pending with the same ledger effects as a keyed compose —
/// inputs locked, change (last vout) spendable unconfirmed, raw hex kept
/// for rebroadcast until confirmation.
pub fn record_watch_note(&mut self, wn: &WatchNote, txid: &str, raw: &str, vsize: u64) {
    let st = self;
    let Some(store) = st.store.as_mut() else { return };
    // A mixed-source compose (funding-unification UI rework) always carries
    // a dust-to-self output BEFORE change; a genuine watch compose never
    // does (it already spends from self) — shifts the change vout by one.
    // Multi-recipient (2+): as many recipient outputs as `wn.recipients`
    // carries, in place of the single 0/1 slot — everything else about the
    // vout arithmetic (dust-to-self, then change) is unaffected by count.
    let recipient_outputs =
        if wn.recipients.len() >= 2 { wn.recipients.len() } else { usize::from(wn.recipient.is_some()) };
    let change_vout = wn.chunks + recipient_outputs + usize::from(wn.dust_to_self);
    let change = (wn.change > 0).then(|| app_core::store::LedgerUtxo {
        txid: txid.to_string(),
        vout: change_vout as u32,
        value: wn.change,
        height: None,
        pending_spend: false,
    });
    store.record_signed(
        app_core::store::NoteRecord {
            // plans/PLAN-pnte-redesign.md: the note id IS the txid.
            note_id: txid.to_string(),
            status: NoteStatus::Pending,
            text: Some(wn.text.to_string()),
            private: wn.private,
            directed: wn.recipient.is_some(),
            received: false,
            sender: None,
            recipient: wn.recipient.clone(),
            recipients: wn.recipients.clone(),
            txids: vec![txid.to_string()],
            height: None,
            blocktime: None,
            created_at: Some(now()),
            spent: wn.spent.clone(),
            raw_hex: Some(raw.to_string()),
            fee: Some(wn.fee),
            vsize: Some(vsize),
            change_to: None,
            gift_amount: wn.recipient.is_some().then_some(wn.gift),
            funded_by: wn.funded.clone(),
            dropped: false,
            // No note on this screen has a passphrase or quantum layer: a
            // watch identity has no key to seal with, and the paths with an
            // external wallet refuse one (`State::external_problem`).
            pq_flags: 0,
            locked: None,
            locked_multi: None,
        },
        change,
    );
    // Touch every recipient (multi: all of them; single: just the one) —
    // same "recents list reflects the whole To list" rule the notebook
    // path's `record_composed_note` follows. The chip-add flow already
    // touches contacts at PICK time (`on_add_recipient`), so this is a
    // redundant (idempotent — `touch_contact` just bumps recency) safety
    // net, not the only place it happens.
    if wn.recipients.is_empty() {
        if let Some(addr) = &wn.recipient {
            st.touch_contact(addr);
        }
    } else {
        for addr in &wn.recipients {
            st.touch_contact(addr);
        }
    }
    // Taproot CHANGE-chain coins (unit-5 follow-up): a keyed mixed compose
    // that ALSO pulled an external funding wallet signed its change inputs
    // in-app, then routed through this external-sign path — prune them from
    // the runtime cache on broadcast success (same treatment as
    // `record_watch_spend`/`WatchSpend.change_spent`), so the next compose
    // doesn't re-offer an already-spent coin before the next chain-1 rescan.
    if !wn.change_spent.is_empty() {
        st.change_coins
            .retain(|c| !wn.change_spent.iter().any(|(t, v)| t == &c.txid && *v == c.vout));
    }
    st.save_store();
    st.save_contacts();
}

/// Post-broadcast bookkeeping for a watch-mode external-sign spend: sweep/
/// consolidate become TxRecords (Activity lifecycle + rebroadcast/RBF), a
/// bump rides on the record it replaces; spent coins get pending-locked.
pub fn record_watch_spend(&mut self, ws: &WatchSpend, txid: &str, raw: &str, vsize: u64) {
    let st = self;
    if st.store.is_none() {
        return;
    }
    match &ws.bump_ref {
        Some((ref_id, is_note)) => {
            let store = st.store.as_mut().expect("checked above");
            if *is_note {
                if let Some(n) = store.notes.iter_mut().find(|n| n.note_id == *ref_id) {
                    if !n.txids.contains(&txid.to_string()) {
                        n.txids.push(txid.to_string());
                    }
                    n.fee = Some(ws.fee);
                    n.vsize = Some(vsize);
                }
            } else if let Some(t) =
                store.txs.iter_mut().find(|t| t.txids.iter().any(|x| x == ref_id))
            {
                if !t.txids.contains(&txid.to_string()) {
                    t.txids.push(txid.to_string());
                }
                t.fee = ws.fee;
                t.vsize = vsize;
                t.raw_hex = Some(raw.to_string());
            }
        }
        None => {
            // Wallet-level (rev 3): inputs may span notebooks — lock each
            // one in ITS OWN store (the active store in memory, siblings on
            // disk), mirroring the keyed sweep's bookkeeping.
            let active_index = st.ident.as_ref().map(|i| i.index);
            let mut owners: Vec<u32> = ws.input_indexes.clone();
            owners.sort_unstable();
            owners.dedup();
            if owners.is_empty() {
                owners.push(active_index.unwrap_or(0)); // legacy single-notebook shape
            }
            let lock = |store: &mut Store, index: u32| {
                for (i, input) in ws.inputs.iter().enumerate() {
                    let owner = ws.input_indexes.get(i).copied().unwrap_or(index);
                    if owner != index {
                        continue;
                    }
                    if let Some(u) =
                        store.utxos.iter_mut().find(|u| u.txid == input.txid && u.vout == input.vout)
                    {
                        u.pending_spend = true;
                    }
                }
            };
            for index in &owners {
                if active_index == Some(*index) {
                    if let Some(store) = st.store.as_mut() {
                        lock(store, *index);
                    }
                } else if let Some(mut store) = st.notebook_store(*index) {
                    lock(&mut store, *index);
                    if let Some((_, _, fp8)) = st.nb_addrs.iter().find(|(a, ..)| *a == *index) {
                        save_store_file(&*st.host, &store, &st.store_path_for(fp8));
                    }
                }
            }
            // The TxRecord lands in the destination store for a consolidate-
            // to-notebook (plus its unconfirmed coin, so the balance shows
            // before the next scan); sweeps/legacy keep it in the ACTIVE
            // store — Activity is wallet-wide either way.
            let record = |store: &mut Store| {
                store.record_tx(
                    ws.kind,
                    txid.to_string(),
                    ws.value,
                    ws.fee,
                    vsize,
                    raw.to_string(),
                    ws.dest.clone(),
                    ws.inputs.clone(),
                    ws.dest_spk_hex.clone(),
                    now(),
                );
                if let Some(rec) = store.txs.last_mut() {
                    rec.input_indexes = ws.input_indexes.clone();
                    // Unit 6: a change-including watch spend is non-bumpable
                    // (see `WatchSpend.change_spent`'s doc comment) — same
                    // `mixed_inputs` flag keyed CHANGE 2 sweeps use, so the
                    // Activity screen's Speed-up affordance hides itself the
                    // same way (`ActivityItem.bumpable = !t.mixed_inputs`).
                    rec.mixed_inputs = !ws.change_spent.is_empty();
                }
            };
            match ws.dest_index {
                Some(dest) if active_index != Some(dest) => {
                    if let Some(mut dstore) = st.notebook_store(dest) {
                        record(&mut dstore);
                        dstore.utxos.push(app_core::store::LedgerUtxo {
                            txid: txid.to_string(),
                            vout: 0,
                            value: ws.value,
                            height: None,
                            pending_spend: false,
                        });
                        if let Some((_, _, fp8)) = st.nb_addrs.iter().find(|(a, ..)| *a == dest) {
                            save_store_file(&*st.host, &dstore, &st.store_path_for(fp8));
                        }
                    }
                }
                Some(_) => {
                    // Destination IS the active notebook.
                    if let Some(store) = st.store.as_mut() {
                        record(store);
                        store.utxos.push(app_core::store::LedgerUtxo {
                            txid: txid.to_string(),
                            vout: 0,
                            value: ws.value,
                            height: None,
                            pending_spend: false,
                        });
                    }
                }
                None => {
                    if let Some(store) = st.store.as_mut() {
                        record(store);
                    }
                }
            }
            // Taproot CHANGE-chain coins (unit 6): pruned from the runtime
            // cache so they're not re-offered before the next wallet-stores
            // refresh re-scans chain 1 and finds them gone — same treatment
            // as the keyed sweep's `SweepSnapshot.change_spent`.
            if !ws.change_spent.is_empty() {
                st.change_coins.retain(|c| {
                    !ws.change_spent.iter().any(|(t, v)| t == &c.txid && *v == c.vout)
                });
            }
        }
    }
    st.save_store();
}

/// Every scriptPubKey this account controls: every ACTIVE notebook's own
/// address (not just the current one — a directed self-note from a sibling
/// notebook must still classify as "self", same rule `xacct_addrs`/
/// `sender_label` already follow) plus every spending-wallet address
/// handed out so far (`Store::spending_self_spks`). Feeds
/// `ConfirmCtx.self_spks`/`spending_spks` for every compose path; PSBT-path
/// callers reuse it too. A change output going to an address not yet
/// recorded as "used" (the spending wallet's NEXT receive/change index, or
/// a freshly discovered one) must be added by the caller on top of this —
/// see the spending/mixed compose call sites below.
pub fn confirm_self_spks(&self) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let st = self;
    let mut self_spks = st.notebook_spks_for();
    let spending_spks = st.store.as_ref().map(|s| s.spending_self_spks()).unwrap_or_default();
    self_spks.extend(spending_spks.iter().cloned());
    (self_spks, spending_spks)
}

/// The DISPLAY-OWNER anchor set (notes-core rev 6e36a23) for the CURRENT
/// identity's account — every ACTIVE notebook's own spk, in index order,
/// fed to `Store::apply_bundle`/`apply_bundle_watch` alongside a scan.
/// `confirm_self_spks` adds the spending wallet's addresses to it, which
/// must never be in this set. Empty when there's no wallet or notebooks
/// index yet —
/// `Store::apply_bundle*` treat an empty slice as a strict no-op.
pub fn notebook_spks_for(&self) -> Vec<Vec<u8>> {
    let st = self;
    match (&st.notebooks, st.wallet_public()) {
        (Some(ix), Some(wallet)) => wallet.active_notebook_spks(ix),
        _ => Vec::new(),
    }
}

/// The derived spending-address classification window (Unit A / RC1): both
/// chains' scriptPubKeys for indexes `0..max(SPENDING_WINDOW_MIN,
/// discovered_next_index + SPENDING_WINDOW_BUFFER)`, where
/// `discovered_next_index` is the account's spending section's
/// `next_receive`/`next_change` high-water mark
/// (`NotebookIndex::spending_for`, history-based and already correct — see
/// the PLAN's RC1 analysis). Fed to `Store::apply_bundle`/
/// `apply_bundle_watch` as `extra_spending_spks` alongside a scan, UNIONED
/// with (never replacing) the store's own recorded-`used` snapshot — this
/// is what fixes a spending-wallet-funded self-note classifying as
/// "Unknown" after a fresh install or on a disk-loaded non-active store,
/// where that snapshot is empty or stale.
///
/// Empty for a watch-only or non-hierarchical wallet (no spending wallet)
/// or when there's no notebooks index / wallet loaded yet.
pub fn spending_window_spks_for(&self) -> Vec<Vec<u8>> {
    let st = self;
    let (Some(ix), Some(source)) = (&st.notebooks, st.wallet_public().and_then(|w| w.spending.as_ref())) else {
        return Vec::new();
    };
    let section = ix.spending_for(st.account);
    let discovered_next_index = section.next_receive.max(section.next_change);
    let upto = SPENDING_WINDOW_MIN.max(discovered_next_index.saturating_add(SPENDING_WINDOW_BUFFER));
    app_core::spending::source_window_spks(source, upto).unwrap_or_default()
}

/// `ConfirmCtx.prevouts` for a STORED pending record's inputs — used by
/// Speed-up and Rebroadcast, where the tx was already built earlier (not
/// freshly composed this session, so there's no fresh coin list in hand).
/// A note spend is always this notebook's own single address (coin
/// control only ever spends one notebook's own UTXOs). A sweep/consolidate
/// record resolves each input's owning notebook from
/// `TxRecord.input_indexes`/`input_accounts` where available (multi-key
/// wallet ops); an input with no resolvable owner (a mixed notebook+
/// spending-wallet record has none at all — see `TxRecord.mixed_inputs`)
/// gets an empty source/no address — honest partial disclosure, never a
/// fabricated one; the confirm module renders that as "source unknown".
pub fn stored_record_prevouts(&self, ref_id: &str, is_note: bool) -> HashMap<String, app_core::confirm::PrevoutInfo> {
    let st = self;
    let Some(store) = st.store.as_ref() else { return HashMap::new() };
    if is_note {
        let Some(rec) = store.notes.iter().find(|n| n.note_id == ref_id) else { return HashMap::new() };
        let name = st.notebook_display_name(st.ident.as_ref().map(|i| i.index).unwrap_or(0));
        let addr = st.ident.as_ref().map(|i| i.address.clone()).unwrap_or_default();
        return rec
            .spent
            .iter()
            .map(|op| {
                let value = store
                    .utxos
                    .iter()
                    .find(|u| u.txid == op.txid && u.vout == op.vout)
                    .map(|u| u.value)
                    .unwrap_or(0);
                (
                    format!("{}:{}", op.txid, op.vout),
                    app_core::confirm::PrevoutInfo {
                        value,
                        address: Some(addr.clone()),
                        source: format!("Notebook · {name}"),
                    },
                )
            })
            .collect();
    }
    let Some(rec) = store.txs.iter().find(|t| t.txids.iter().any(|x| x == ref_id)) else {
        return HashMap::new();
    };
    // This account's notebooks need no key. Only an old record that spent
    // from ANOTHER account does, parsed when the first such input is met.
    let material = std::cell::LazyCell::new(|| {
        st.seed_for("input-owner").and_then(|m| parse_key_material(&m, st.network).ok())
    });
    let address_of = |acct: u32, idx: u32| {
        if acct == st.account {
            st.wallet_public()?.notebook(idx).ok().map(|l| l.address)
        } else {
            realize(material.as_ref()?, st.network, acct, idx).ok().map(|i| i.address)
        }
    };
    rec.inputs
        .iter()
        .enumerate()
        .map(|(i, inp)| {
            let owner = if !rec.input_indexes.is_empty() {
                rec.input_indexes.get(i).map(|idx| (st.account, *idx))
            } else if !rec.input_accounts.is_empty() {
                rec.input_accounts.get(i).map(|acct| (*acct, 0u32))
            } else {
                None
            };
            let info = match owner.and_then(|(acct, idx)| Some((acct, idx, address_of(acct, idx)?))) {
                Some((acct, idx, address)) => app_core::confirm::PrevoutInfo {
                    value: inp.value,
                    address: Some(address),
                    source: if acct == st.account {
                        format!("Notebook · {}", st.notebook_display_name(idx))
                    } else {
                        format!("Notebook · account {acct}")
                    },
                },
                None => app_core::confirm::PrevoutInfo { value: inp.value, address: None, source: String::new() },
            };
            (format!("{}:{}", inp.txid, inp.vout), info)
        })
        .collect()
}

/// `ConfirmCtx.expected_change` for a note's Speed-up/Rebroadcast: a note
/// composed with a custom (non-self) change address persists it on the
/// record (`NoteRecord.change_to`) specifically so RBF/rebroadcast keep
/// classifying it correctly — without this, a bumped/rebroadcast note's
/// custom-change output would wrongly read "other" (foreign) and trip the
/// paranoid warning on every legitimate replacement. Sweep/consolidate
/// records have no custom-change concept, so `None` for those.
pub fn stored_record_expected_change(&self, ref_id: &str, is_note: bool) -> Option<String> {
    let st = self;
    if !is_note {
        return None;
    }
    st.store.as_ref()?.notes.iter().find(|n| n.note_id == ref_id)?.change_to.clone()
}

/// Populate the universal confirm screen (26) from a signed raw tx +
/// [`app_core::confirm::ConfirmCtx`], and stash `pending` for the
/// Broadcast/Cancel taps. `summarize_signed_tx` decodes `pending.raw_hex`
/// itself (the paranoid byte-truth rule); `ctx` only supplies lookups. On a
/// decode error, sets `status` and does NOT navigate — the caller stays
/// wherever it was (compose/sign/etc).
pub fn show_confirm(&mut self, pending: PendingBroadcast, ctx: app_core::confirm::ConfirmCtx) {
    let st = self;
    let sum = match app_core::confirm::summarize_signed_tx(&pending.raw_hex, &ctx) {
        Ok(s) => s,
        Err(e) => {
            println!("cb: confirm summarize err={e}");
            st.view.ui.status = format!("confirm: {e}").into();
            return;
        }
    };
    let to_rows = |rows: &[app_core::confirm::SummaryRow]| -> Vec<crate::PsbtRow> {
        rows.iter()
            .map(|r| crate::PsbtRow {
                title: r.title.clone().into(),
                subtitle: r.subtitle.clone().into(),
                amount: r.amount.clone().into(),
                kind: r.kind.clone().into(),
                detail: r.detail.clone().into(),
                address_full: r.address_full.clone(),
            })
            .collect()
    };
    st.view.confirm.confirm_inputs = to_rows(&sum.inputs);
    st.view.confirm.confirm_outputs = to_rows(&sum.outputs);
    st.view.confirm.confirm_note = ctx.note_preview.clone().unwrap_or_default().into();
    st.view.confirm.confirm_fee_line = sum.fee_line.clone().into();
    st.view.confirm.confirm_locktime_line = sum.lock_time_line.clone().into();
    st.view.ui.confirm_warn = sum.warn.clone().unwrap_or_default().into();
    st.view.confirm.confirm_txid = sum.txid.clone().into();
    st.view.confirm.confirm_context = pending.context.clone().into();
    let facts = confirm_facts(&sum, &ctx);
    st.view.confirm.confirm_private = facts.private;
    st.view.confirm.confirm_directed = facts.directed;
    st.view.confirm.confirm_network = st.network.as_str().to_string();
    st.view.confirm.confirm_readers = readers_line(sum.note_flags, sum.note_multi_count, &facts.recipient_name);
    st.view.confirm.confirm_recipient_name = facts.recipient_name;
    st.view.confirm.confirm_total_sats = facts.total_sats;
    st.view.confirm.confirm_gift_sats = facts.gift_sats;
    st.view.confirm.confirm_other_sats = facts.other_sats;
    // Always assigned (empty when not bound), so a previous review's text
    // can never survive into this one. Never logged.
    st.view.confirm.confirm_note_plaintext = compose_plaintext(&pending, &sum)
        .filter(|text| st.plaintext_reopens(&pending, sum.note_flags, text))
        .map(Secret::from)
        .unwrap_or_default();
    println!(
        "cb: confirm show kind={} txid={} fee={} vsize={} inputs={} outputs={} lock_time={} warn={}",
        pending.kind,
        sum.txid,
        sum.fee.map(|f| f.to_string()).unwrap_or_else(|| "?".to_string()),
        sum.vsize,
        sum.inputs.len(),
        sum.outputs.len(),
        sum.lock_time,
        i32::from(sum.warn.is_some()),
    );
    let return_screen = st.view.ui.screen;
    st.view.ui.status = "".into();
    st.pending_broadcast = Some(PendingBroadcast { return_screen, ..pending });
    st.view.ui.screen = Route::Confirm;
}

/// Stage A for a Rebroadcast (`on_act_retry`), once the raw hex is in hand
/// (cached locally, or freshly fetched for a chain-recovered/watch record
/// with none cached — both sub-cases converge here): summarize + hand off
/// to the universal confirm screen. Stage B
/// (`on_confirm_broadcast`/`PendingPayload::Rebroadcast`) is the
/// pre-existing broadcast thread-spawn, moved verbatim.
pub fn enter_rebroadcast_confirm(&mut self, ref_id: String, is_note: bool, raw_hex: String) {
    let st = self;
    let net = st.network;
    let (txid, vsize) = decode_txid_vsize(&raw_hex).unwrap_or_default();
    let prevouts = st.stored_record_prevouts(&ref_id, is_note);
    let expected_change = st.stored_record_expected_change(&ref_id, is_note);
    let (self_spks, spending_spks) = st.confirm_self_spks();
    let ctx = app_core::confirm::ConfirmCtx {
        network: app_core::derive::btc_network(net),
        prevouts,
        self_spks,
        spending_spks,
        expected_change,
        recipient: None,
        recipient_name: None,
        recipients: Vec::new(),
        note_preview: None,
        tip_height: st.confirm_tip_height(),
    };
    let pending = PendingBroadcast {
        kind: "rebroadcast",
        raw_hex,
        txid,
        vsize,
        context: format!("Rebroadcast · {}", net.as_str()),
        return_screen: Route::Activity, // overwritten by show_confirm
        payload: PendingPayload::Rebroadcast { ref_id },
    };
    st.show_confirm(pending, ctx);
}

/// Validate + summarize a signed PSBT into the confirmation screen.
/// Validate a signed PSBT, finalize it to raw broadcastable bytes, and hand
/// it to the universal confirm screen (kind "psbt" — external-wallet-funded
/// notes AND every watch-only spend share this path). `State.signed_psbt`/
/// `built_psbt`/`watch_note`/`watch_spend` are left exactly as before: they
/// already carry everything `on_psbt_broadcast`'s stage-B needs, untouched
/// by the confirm screen's navigation.
///
/// The amounts and addresses of the inputs are the ones of the PSBT this app
/// built, never the returned file's: a file that names others is refused, and
/// ours are written into it before it is finalized and kept. Nothing checks
/// the signature of an input the signer finalized itself, so it proves none.
pub fn set_confirm_from_psbt(&mut self, mut psbt: bitcoin::Psbt) {
    let st = self;
    let Some(built) = st.built_psbt.as_ref() else {
        st.view.ui.status = "build a transaction first".into();
        return;
    };
    if let Err(e) = validate_signed(&psbt, &built.txid) {
        st.view.ui.status = format!("{e}").into();
        return;
    }
    // Same unsigned txid, so the same inputs in the same order.
    for (theirs, ours) in psbt.inputs.iter_mut().zip(&built.psbt.inputs) {
        let Some(own) = &ours.witness_utxo else {
            st.view.ui.status = crate::copy::SIGNED_COIN_UNKNOWN.into();
            return;
        };
        if theirs.witness_utxo.as_ref().is_some_and(|o| o != own) {
            st.view.ui.status = crate::copy::SIGNED_COINS_DIFFER.into();
            return;
        }
        theirs.witness_utxo = Some(own.clone());
    }
    let Some(output_x) = st.ident.as_ref().map(|i| i.output_x()) else { return };
    // Watch spends label their destination as the recipient; the funding
    // flow labels the compose recipient + the funding wallet's change.
    let recipient_addr = match &st.watch_spend {
        Some(ws) => Some(ws.dest.clone()),
        // The one the note was built for, not the draft's of now.
        None => match &st.watch_note {
            Some(wn) => wn.recipient.clone(),
            None => st.to_address.clone(),
        },
    };
    let change_addr = match &st.watch_spend {
        Some(_) => None,
        None => st
            .funding
            .as_ref()
            .and_then(|src| src.derive(1, st.funding_change_index).ok())
            .map(|d| d.address),
    };
    // Only used here to pull the (public) note text back out / detect
    // whether this tx carries a note at all — the OUTPUTS list itself now
    // comes from the raw-hex decode below, not this PSBT-level summary.
    let sum_ctx = SummaryContext {
        identity_output_x: output_x,
        network: st.network,
        recipient_addr: recipient_addr.as_deref(),
        change_addr: change_addr.as_deref(),
    };
    let sum = match summarize(&psbt, &sum_ctx) {
        Ok(s) => s,
        Err(e) => {
            st.view.ui.status = format!("{e}").into();
            return;
        }
    };
    let mut note_text = String::new();
    let mut has_note = false;
    for o in &sum.outputs {
        if let OutputRole::Note { text, .. } = &o.role {
            has_note = true;
            if let Some(t) = text {
                note_text = t.clone();
            }
        }
    }
    let note_preview = has_note.then(|| {
        if note_text.is_empty() { "Private note (encrypted)".to_string() } else { note_text.clone() }
    });
    // Sweep/consolidate/bump carry no OP_RETURN at all — label them from
    // `watch_spend` instead of the (note-shaped) public/private/directed
    // formula.
    let context = if has_note {
        note_context(recipient_addr.is_some(), note_text.is_empty(), st.network)
    } else {
        match &st.watch_spend {
            Some(ws) if ws.kind == "bump" => format!("Speed up · {}", st.network.as_str()),
            Some(ws) => {
                let label = match ws.kind {
                    "sweep" => "Sweep",
                    "consolidate" => "Consolidate",
                    other => other,
                };
                format!("{label} to {}", short_addr(&ws.dest))
            }
            None => format!("Transaction · {}", st.network.as_str()),
        }
    };

    // Prevout lookups from witness_utxo, which holds our own values (above) — every
    // input here was funded externally (a watch identity's own coin,
    // signed off-device, or a separate funding wallet's coin), so there's
    // one source label for the whole tx: the active funding wallet's
    // label when known, else a generic "external signer".
    let source_label = st.active_funding_pill()
        .and_then(|s| s.strip_prefix("wallet:").map(str::to_string))
        .unwrap_or_else(|| "external signer".to_string());
    let btc_net = app_core::derive::btc_network(st.network);
    let mut prevouts: HashMap<String, app_core::confirm::PrevoutInfo> = HashMap::new();
    for (i, txin) in psbt.unsigned_tx.input.iter().enumerate() {
        let wu = psbt.inputs.get(i).and_then(|pi| pi.witness_utxo.as_ref());
        let value = wu.map(|o| o.value.to_sat()).unwrap_or(0);
        let address = wu.and_then(|o| bitcoin::Address::from_script(&o.script_pubkey, btc_net).ok()).map(|a| a.to_string());
        prevouts.insert(
            format!("{}:{}", txin.previous_output.txid, txin.previous_output.vout),
            app_core::confirm::PrevoutInfo { value, address, source: source_label.clone() },
        );
    }

    let (raw, txid, vsize) = match finalize_extract(psbt.clone()) {
        Ok(x) => x,
        Err(e) => {
            st.view.ui.status = format!("{e}").into();
            return;
        }
    };

    let (self_spks, spending_spks) = st.confirm_self_spks();
    let contact_name = |a: &str| -> Option<String> {
        st.contacts.iter().find(|c| c.address == a && !c.name.is_empty()).map(|c| c.name.clone())
    };
    let recipient_name = recipient_addr.as_deref().and_then(contact_name);
    // Every recipient of a multi-recipient note, as the in-app signing paths
    // pass them (empty otherwise). With the first alone, the others read as
    // payments to strangers and the gift row counted one person.
    let recipients: Vec<(String, Option<String>)> = match &st.watch_note {
        Some(wn) if st.watch_spend.is_none() => wn.recipients.iter().map(|a| (a.clone(), contact_name(a))).collect(),
        _ => Vec::new(),
    };
    let confirm_ctx = app_core::confirm::ConfirmCtx {
        network: btc_net,
        prevouts,
        self_spks,
        spending_spks,
        expected_change: change_addr,
        recipient: recipient_addr,
        recipient_name,
        recipients,
        note_preview,
        tip_height: st.confirm_tip_height(),
    };

    st.signed_psbt = Some(psbt);
    st.view.ui.psbt_signed = true;
    let pending = PendingBroadcast {
        kind: "psbt",
        raw_hex: raw,
        txid,
        vsize,
        context,
        return_screen: Route::ImportSignedPsbt, // overwritten by show_confirm
        payload: PendingPayload::Psbt,
    };
    st.show_confirm(pending, confirm_ctx);
}
}

impl State {
/// Whether the signed bytes of `pending` re-open to exactly `text`
/// ([`reopen_own_note`]); always true for an ML-KEM or passphrase note,
/// which stays bound by construction. A mismatch logs one line, no text.
pub(crate) fn plaintext_reopens(&self, pending: &PendingBroadcast, flags: Option<u8>, text: &str) -> bool {
    use app_core::notes_core::envelope::{FLAG_MLKEM, FLAG_PW};
    if flags.is_some_and(|f| f & (FLAG_MLKEM | FLAG_PW) != 0) {
        return true;
    }
    let to = match &pending.payload {
        PendingPayload::Compose { to, .. }
        | PendingPayload::ComposeSpending { to, .. }
        | PendingPayload::ComposeMixed { to, .. } => to.as_deref(),
        _ => None,
    };
    let opened = self.ident.as_ref().and_then(|i| i.full()).and_then(|id| reopen_own_note(&pending.raw_hex, id, self.network, to));
    let ok = opened.is_some_and(|o| o.as_str() == text);
    if !ok {
        println!("cb: confirm plaintext-mismatch kind={} txid={}", pending.kind, pending.txid);
    }
    ok
}

/// Drop the reviewed plaintext (`ConfirmView::confirm_note_plaintext`); the
/// replaced `Secret` zeroizes its buffer.
pub fn clear_confirm_plaintext(&mut self) {
    if !self.view.confirm.confirm_note_plaintext.is_empty() {
        self.view.confirm.confirm_note_plaintext = Secret::default();
    }
}

/// Run before every publish (the native driver's `settle_screens`, the
/// Slint app's `sync_out`): the reviewed plaintext lives only while Review
/// is on screen with the compose payload it was bound to still pending.
/// Leaving the screen by any path, Publish (which consumes the payload),
/// cancel, or a different tx taking over Review clears it.
pub fn settle_confirm_plaintext(&mut self) {
    let live = self.view.ui.screen == Route::Confirm
        && self
            .pending_broadcast
            .as_ref()
            .is_some_and(|p| carries_plaintext(&p.payload) && p.txid == self.view.confirm.confirm_txid);
    if !live {
        self.clear_confirm_plaintext();
    }
}

pub fn on_confirm_broadcast(&mut self) {
        if self.wallet_tx_busy {
            return;
        }
        let Some(pending) = self.pending_broadcast.clone() else { return };
        println!("cb: confirm broadcast kind={} txid={}", pending.kind, pending.txid);
        // The coins change with this: what earlier scans said no longer holds.
        self.coins_known = CoinsKnown::default();
        self.update_needs_funding();
        match pending.payload {
            PendingPayload::Psbt => {
                // Self-managed: reads State.signed_psbt directly, sets its
                // own wallet_tx_busy, posts its own PsbtBroadcastResult. Leaving
                // `pending_broadcast` in place lets a failed POST be retried
                // by tapping Broadcast again (re-invokes this same path).
                // U4: `on_psbt_broadcast` is a method now (not a fresh
                // `st.borrow_mut()`), so a direct call replaces the old
                // `drop(s); w.global::<Ui>().invoke_psbt_broadcast();` —
                // sequential method calls on the same `&mut self` need no
                // drop; that dance was only ever for the shared RefCell.
                self.on_psbt_broadcast();
            }
            PendingPayload::Compose { composed, text, private, change_to, created_at, to } => {
                let Some(base) = self.base_url() else {
                    self.view.ui.status = "no Bitcoin node — set one in Settings".into();
                    return;
                };
                let net = self.network;
                // Record-before-POST, moved here from stage A: exactly what
                // `compose_and_record` used to do before its own broadcast
                // call. Recording is one-shot, so drop `pending_broadcast`
                // now — a failed POST is retried from Activity's
                // Rebroadcast (existing `apply_notebook_compose_result`
                // behavior, unchanged), never by re-tapping this button.
                if let Some(store) = self.store.as_mut() {
                    app_core::compose::record_composed_note(
                        store,
                        &text,
                        private,
                        change_to.as_deref(),
                        created_at,
                        &composed,
                    );
                }
                self.save_store();
                // Device-level contacts (iCloud-contacts feature): touch
                // every recipient here too — `record_composed_note` still
                // touches the per-notebook `Store.contacts` internally (kept
                // for serde back-compat; no longer read anywhere), but the
                // recents list the picker actually shows now lives on
                // `State.contacts`.
                if composed.recipients.is_empty() {
                    if let Some(addr) = &to {
                        self.touch_contact(addr);
                    }
                } else {
                    for addr in &composed.recipients {
                        self.touch_contact(addr);
                    }
                }
                self.save_contacts();
                self.pending_broadcast = None;
                self.clear_confirm_plaintext(); // the payload it was bound to is consumed
                self.wallet_tx_busy = true;
                self.view.confirm.wallet_tx_busy = true;
                let note_id = composed.note_id.clone();
                let fee = composed.tx.fee;
                let vsize = composed.tx.vsize;
                let pq_flags = composed.pq_flags;
                let raw = pending.raw_hex.clone();
                let creds = self.core_rpc_creds_for(&base, net);
                let weak = self.poster.clone();
                let wallet = self.wallet_poster();
                let sending = self.keys.nbk.sendings.starts(&self.poster);
                std::thread::spawn(move || {
                    let _net_guard = NetOpGuard::new(weak.clone());
                    let _sending = sending;
                    let result = open_client(&base, net, creds)
                        .map_err(|e| e.to_string())
                        .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
                    let r = NotebookComposeResult { note_id, fee, vsize, to, private, pq_flags, result };
                    wallet.post(move |st| {
                        st.clear_compose_busy();
                        st.apply_notebook_compose_result(r);
                    });
                });
            }
            PendingPayload::ComposeSpending {
                text,
                private,
                to,
                recipients,
                gift,
                built_fee,
                built_change,
                spent_outpoints,
                change_index,
                change_raw,
                source,
            } => {
                let Some(base) = self.base_url() else {
                    self.view.ui.status = "no Bitcoin node — set one in Settings".into();
                    return;
                };
                let net = self.network;
                self.pending_broadcast = None;
                self.clear_confirm_plaintext(); // the payload it was bound to is consumed
                self.wallet_tx_busy = true;
                self.view.confirm.wallet_tx_busy = true;
                let raw = pending.raw_hex.clone();
                let txid = pending.txid.clone();
                let vsize = pending.vsize;
                let creds = self.core_rpc_creds_for(&base, net);
                let weak = self.poster.clone();
                let wallet = self.wallet_poster();
                let sending = self.keys.nbk.sendings.starts(&self.poster);
                std::thread::spawn(move || {
                    let _net_guard = NetOpGuard::new(weak.clone());
                    let _sending = sending;
                    let result = open_client(&base, net, creds)
                        .map_err(|e| e.to_string())
                        .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
                    let r = SpendingComposeResult {
                        // The store records the text once sent; the copy that
                        // waited through Review is wiped when `text` drops.
                        text: (*text).clone(),
                        private,
                        to,
                        recipients,
                        gift,
                        raw,
                        txid,
                        vsize,
                        built_fee,
                        built_change,
                        spent_outpoints,
                        change_index,
                        change_raw,
                        source,
                        result,
                    };
                    wallet.post(move |st| {
                        st.clear_compose_busy();
                        st.apply_spending_compose_result(r);
                    });
                });
            }
            PendingPayload::ComposeMixed {
                text,
                private,
                to,
                recipients,
                gift,
                built_fee,
                built_change,
                change_default,
                notebook_spent,
                spent_spending,
                change_spent,
                payloads_len,
                recipient_count,
                change_index,
                spending_source,
            } => {
                let Some(base) = self.base_url() else {
                    self.view.ui.status = "no Bitcoin node — set one in Settings".into();
                    return;
                };
                let net = self.network;
                self.pending_broadcast = None;
                self.clear_confirm_plaintext(); // the payload it was bound to is consumed
                self.wallet_tx_busy = true;
                self.view.confirm.wallet_tx_busy = true;
                let raw = pending.raw_hex.clone();
                let txid = pending.txid.clone();
                let vsize = pending.vsize;
                let creds = self.core_rpc_creds_for(&base, net);
                let weak = self.poster.clone();
                let wallet = self.wallet_poster();
                let sending = self.keys.nbk.sendings.starts(&self.poster);
                std::thread::spawn(move || {
                    let _net_guard = NetOpGuard::new(weak.clone());
                    let _sending = sending;
                    let result = open_client(&base, net, creds)
                        .map_err(|e| e.to_string())
                        .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
                    let r = MixedComposeResult {
                        // The store records the text once sent; the copy that
                        // waited through Review is wiped when `text` drops.
                        text: (*text).clone(),
                        private,
                        to,
                        recipients,
                        gift,
                        raw,
                        txid,
                        vsize,
                        built_fee,
                        built_change,
                        change_default,
                        notebook_spent,
                        spent_spending,
                        change_spent,
                        payloads_len,
                        recipient_count,
                        change_index,
                        spending_source,
                        result,
                    };
                    wallet.post(move |st| {
                        st.clear_compose_busy();
                        st.apply_mixed_compose_result(r);
                    });
                });
            }
            // ---- sweep / consolidate / wconsol / spending-consolidate:
            // stage A already built + signed (see `build_sweep_confirm`
            // et al.); stage B synchronously returns to the ORIGIN screen
            // (`pending.return_screen`) — mirroring the removed confirm
            // modals, which closed in place while the broadcast ran in the
            // background — then spawns the pre-existing thread-spawn
            // verbatim, posting a job that clears the shared busy flag
            // (`State::clear_wallet_tx_busy`) and applies via their
            // (UNTOUCHED) `apply_*_broadcast_result`.
            PendingPayload::Sweep { snap } => {
                let Some(base) = self.base_url() else {
                    self.view.ui.status = "no Bitcoin node — set one in Settings".into();
                    return;
                };
                let net = self.network;
                self.pending_broadcast = None;
                self.view.ui.screen = pending.return_screen;
                self.wallet_tx_busy = true;
                self.view.confirm.wallet_tx_busy = true;
                let raw = pending.raw_hex.clone();
                let creds = self.core_rpc_creds_for(&base, net);
                let weak = self.poster.clone();
                let wallet = self.wallet_poster();
                let sending = self.keys.nbk.sendings.starts(&self.poster);
                std::thread::spawn(move || {
                    let _net_guard = NetOpGuard::new(weak.clone());
                    let _sending = sending;
                    let result = open_client(&base, net, creds)
                        .map_err(|e| e.to_string())
                        .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
                    let r = SweepBroadcastResult { snap, result };
                    wallet.post(move |st| {
                        st.clear_wallet_tx_busy();
                        st.apply_sweep_broadcast_result(r);
                    });
                });
            }
            PendingPayload::Consolidate { snap } => {
                let Some(base) = self.base_url() else {
                    self.view.ui.status = "no Bitcoin node — set one in Settings".into();
                    return;
                };
                let net = self.network;
                self.pending_broadcast = None;
                self.view.ui.screen = pending.return_screen;
                self.wallet_tx_busy = true;
                self.view.confirm.wallet_tx_busy = true;
                let raw = pending.raw_hex.clone();
                let creds = self.core_rpc_creds_for(&base, net);
                let weak = self.poster.clone();
                let wallet = self.wallet_poster();
                let sending = self.keys.nbk.sendings.starts(&self.poster);
                std::thread::spawn(move || {
                    let _net_guard = NetOpGuard::new(weak.clone());
                    let _sending = sending;
                    let result = open_client(&base, net, creds)
                        .map_err(|e| e.to_string())
                        .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
                    let r = ConsolidateBroadcastResult { snap, result };
                    wallet.post(move |st| {
                        st.clear_wallet_tx_busy();
                        st.apply_consolidate_broadcast_result(r);
                    });
                });
            }
            PendingPayload::WConsol { snap } => {
                let Some(base) = self.base_url() else {
                    self.view.ui.status = "no Bitcoin node for this network — set one in Settings".into();
                    return;
                };
                let net = snap.network;
                self.pending_broadcast = None;
                self.view.ui.screen = pending.return_screen;
                self.wallet_tx_busy = true;
                self.view.confirm.wallet_tx_busy = true;
                let raw = pending.raw_hex.clone();
                let creds = self.core_rpc_creds_for(&base, net);
                let weak = self.poster.clone();
                let wallet = self.wallet_poster();
                let sending = self.keys.nbk.sendings.starts(&self.poster);
                std::thread::spawn(move || {
                    let _net_guard = NetOpGuard::new(weak.clone());
                    let _sending = sending;
                    let result = open_client(&base, net, creds)
                        .map_err(|e| e.to_string())
                        .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
                    let r = WConsolBroadcastResult { snap, result };
                    wallet.post(move |st| {
                        st.clear_wallet_tx_busy();
                        st.apply_wconsol_broadcast_result(r);
                    });
                });
            }
            PendingPayload::SpendingConsolidate { snap } => {
                let Some(base) = self.base_url() else {
                    self.view.ui.status = "no Bitcoin node for this network — set one in Settings".into();
                    return;
                };
                let net = self.network;
                self.pending_broadcast = None;
                self.view.ui.screen = pending.return_screen;
                self.wallet_tx_busy = true;
                self.view.confirm.wallet_tx_busy = true;
                let raw = pending.raw_hex.clone();
                let creds = self.core_rpc_creds_for(&base, net);
                let weak = self.poster.clone();
                let wallet = self.wallet_poster();
                let sending = self.keys.nbk.sendings.starts(&self.poster);
                std::thread::spawn(move || {
                    let _net_guard = NetOpGuard::new(weak.clone());
                    let _sending = sending;
                    let result = open_client(&base, net, creds)
                        .map_err(|e| e.to_string())
                        .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
                    let r = SpendingConsolidateResult { snap, result };
                    wallet.post(move |st| {
                        st.clear_wallet_tx_busy();
                        st.apply_spending_consolidate_result(r);
                    });
                });
            }
            // ---- bump / rebroadcast: stage B re-arms `act_pending_ref`
            // (the Activity row's own busy guard — screen 26 briefly, then
            // back on the Activity screen while the POST runs) and spawns
            // the SAME broadcast worker their (UNTOUCHED) apply_act_*
            // functions already drain.
            PendingPayload::Bump { ref_id, fee, new_rate, bumped } => {
                let Some(base) = self.base_url() else {
                    self.view.ui.status = "no Bitcoin node — set one in Settings".into();
                    return;
                };
                let net = self.network;
                // Record-before-POST, moved here from stage A (zero-trace
                // cancel fix): apply the exact mutation the one-shot
                // bump_* functions used to make — replacement txid append,
                // fee/vsize/raw_hex update, and (notes) the ledger change
                // swap — then save, exactly like the Compose arm. A failed
                // POST leaves a retryable record with the replacement hex
                // in hand (`apply_act_bump_result` behavior, unchanged).
                // plans/PLAN-pnte-redesign.md: a note bump RENAMES the record's
                // id to the replacement's txid (the note id IS the txid),
                // so the busy-row marker below must follow the rename — a
                // sweep/consolidate bump keeps using `ref_id` (its identity
                // is the whole `txids` history, never renamed).
                let mut renamed_note_id: Option<String> = None;
                if let Some(store) = self.store.as_mut() {
                    match &bumped {
                        BumpedBuild::Note(c) => {
                            renamed_note_id = app_core::compose::record_bumped_note(store, &ref_id, c);
                        }
                        BumpedBuild::Tx(tx) => {
                            app_core::compose::record_bumped_tx(store, &ref_id, tx)
                        }
                    }
                }
                if let Some(new_id) = &renamed_note_id {
                    // Everything keyed by the old note id follows the rename:
                    // the open Note screen (it re-opens by `note_view_id` when
                    // the confirm screen returns to it) and the "recorded but
                    // never accepted" mark behind `published_seq`.
                    if self.view.ui.note_view_id.as_str() == ref_id {
                        self.view.ui.note_view_id = new_id.clone().into();
                    }
                    if self.unaccepted.remove(&ref_id) {
                        self.unaccepted.insert(new_id.clone());
                    }
                }
                self.save_store();
                self.pending_broadcast = None;
                self.view.ui.screen = pending.return_screen;
                self.act_pending_ref = Some(renamed_note_id.clone().unwrap_or_else(|| ref_id.clone()));
                self.update_activity();
                let raw = pending.raw_hex.clone();
                let txid = pending.txid.clone();
                let creds = self.core_rpc_creds_for(&base, net);
                let weak = self.poster.clone();
                let wallet = self.wallet_poster();
                let sending = self.keys.nbk.sendings.starts(&self.poster);
                std::thread::spawn(move || {
                    let _net_guard = NetOpGuard::new(weak.clone());
                    let _sending = sending;
                    let result = open_client(&base, net, creds)
                        .map_err(|e| e.to_string())
                        .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
                    let r = ActBumpResult { ref_id, txid, fee, new_rate, result };
                    wallet.post(move |st| st.apply_act_bump_result(r));
                });
            }
            PendingPayload::Rebroadcast { ref_id } => {
                let Some(base) = self.base_url() else {
                    self.view.ui.status = "no Bitcoin node — set one in Settings".into();
                    return;
                };
                let net = self.network;
                self.pending_broadcast = None;
                self.view.ui.screen = pending.return_screen;
                self.act_pending_ref = Some(ref_id.clone());
                self.update_activity();
                let raw = pending.raw_hex.clone();
                let creds = self.core_rpc_creds_for(&base, net);
                let weak = self.poster.clone();
                let wallet = self.wallet_poster();
                let sending = self.keys.nbk.sendings.starts(&self.poster);
                std::thread::spawn(move || {
                    let _net_guard = NetOpGuard::new(weak.clone());
                    let _sending = sending;
                    let result = open_client(&base, net, creds)
                        .map_err(|e| e.to_string())
                        .and_then(|client| client.broadcast(&raw).map_err(|e| format!("{e}")));
                    let r = ActRetryResult { ref_id, result };
                    wallet.post(move |st| st.apply_act_retry_result(r));
                });
            }
        }
    }
}

#[cfg(test)]
mod confirm_facts_tests {
    use super::*;
    use app_core::confirm::{ConfirmCtx, SummaryRow, TxSummary};

    fn row(kind: &str, amount: &str) -> SummaryRow {
        SummaryRow {
            title: String::new(),
            subtitle: String::new(),
            amount: amount.into(),
            kind: kind.into(),
            detail: String::new(),
            address_full: String::new(),
        }
    }

    fn summary(outputs: Vec<SummaryRow>, private: bool, leaving: Option<u64>) -> TxSummary {
        TxSummary {
            txid: String::new(),
            inputs: Vec::new(),
            outputs,
            total_in: Some(200_000),
            total_out: 199_640,
            fee: Some(360),
            vsize: 180,
            fee_line: String::new(),
            lock_time: 0,
            lock_time_line: String::new(),
            warn: None,
            private_note: private,
            total_leaving: leaving,
            recipient_total: 0,
            other_total: 0,
            note_flags: None,
            note_multi_count: None,
        }
    }

    fn ctx(recipient_name: Option<&str>) -> ConfirmCtx {
        ConfirmCtx {
            network: bitcoin::Network::Regtest,
            prevouts: Default::default(),
            self_spks: Vec::new(),
            spending_spks: Vec::new(),
            expected_change: None,
            recipient: Some("bcrt1x".into()),
            recipient_name: recipient_name.map(str::to_string),
            recipients: Vec::new(),
            note_preview: None,
            tip_height: None,
        }
    }

    /// The confirm fixture's shape: directed note, gift 330, fee 360 ->
    /// 200,000 in, 330 + 198,980 back to the user -> 690 leaves.
    #[test]
    fn directed_private_note_with_named_contact() {
        let sum = summary(
            vec![row("note", ""), row("recipient", "330"), row("self", "330"), row("change", "198,980")],
            true,
            Some(690),
        );
        let f = confirm_facts(&sum, &ctx(Some("Bob")));
        assert!(f.private && f.directed);
        assert_eq!(f.recipient_name, "Bob");
        assert_eq!(f.total_sats, "690");
    }

    #[test]
    fn self_note_is_not_directed_and_unknown_total_is_empty() {
        let sum = summary(vec![row("note", ""), row("self", "330"), row("change", "1,000")], false, None);
        let f = confirm_facts(&sum, &ctx(Some("Bob")));
        assert!(!f.private && !f.directed);
        assert_eq!(f.recipient_name, "");
        assert_eq!(f.total_sats, "");
    }

    #[test]
    fn several_recipients_carry_no_single_name() {
        let sum = summary(vec![row("recipient", "330"), row("recipient", "330")], true, Some(1_360));
        let mut c = ctx(None);
        c.recipients = vec![("a".into(), Some("Ann".into())), ("b".into(), None)];
        let f = confirm_facts(&sum, &c);
        assert!(f.directed);
        assert_eq!(f.recipient_name, "");
        assert_eq!(f.total_sats, "1,360");
    }
}
