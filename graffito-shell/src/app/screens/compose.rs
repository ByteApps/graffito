//! Screen.compose — handlers moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;

/// What a note paid by an external wallet costs ([`State::external_cost`]).
pub struct ExternalCost {
    pub chunks: usize,
    pub vsize: u64,
    /// At the chosen rate; `folded` is the leftover too small for change, which
    /// the transaction pays on top.
    pub fee: u64,
    pub folded: u64,
    pub change: u64,
    /// The gifts, our own dust output and `fee`.
    pub needed: u64,
    pub recipients: usize,
    pub gift: u64,
    pub sent: u64,
}

pub fn note_est(
    store: &Store,
    text_len: usize,
    private: bool,
    n_inputs: usize,
    recipient_spk_len: Option<usize>,
    change_spk_len: Option<usize>,
) -> Result<(usize, usize), app_core::notes_core::Error> {
    note_est_at(store.chunk_size, text_len, private, n_inputs, recipient_spk_len, change_spk_len)
}

/// `note_est` at an arbitrary chunk size — used to test whether a note that
/// doesn't fit at the current setting would fit at Standard.
pub fn note_est_at(
    chunk_size: usize,
    text_len: usize,
    private: bool,
    n_inputs: usize,
    recipient_spk_len: Option<usize>,
    change_spk_len: Option<usize>,
) -> Result<(usize, usize), app_core::notes_core::Error> {
    let (chunks, vsize) =
        estimate_note_cost(text_len, private, chunk_size, n_inputs, recipient_spk_len)?;
    let vsize = change_spk_len.map_or(vsize, |l| (vsize as i64 + l as i64 - 34).max(0) as usize);
    Ok((chunks, vsize))
}

/// Multi-recipient (2+ chips) analog of `note_est`: notes-core's
/// `estimate_note_cost` only takes a single optional recipient spk length
/// (and is hardwired to `multi_count: None`) — so this computes the body
/// length matching `multi_body`'s framing (plans/PLAN-pnte-redesign.md: the
/// recipient count lives in the envelope HEADER now, not a body-leading
/// byte — `text` verbatim public, `count×WRAP_LEN || SEAL_OVERHEAD+text`
/// private) and calls notes-core's own public `envelope::payload_lens_for`
/// for the chunking arithmetic (never reimplemented here — that's exactly
/// the drift `estimate_note_cost` itself avoids by doing the same), then
/// feeds the result to `tx::estimate_vsize_multi`. This is a PREVIEW
/// convenience only — the universal confirm screen prices the ACTUAL
/// signed tx regardless, so an approximation here can never desync what
/// gets broadcast from what the user confirmed.
pub fn multi_note_est(
    text_len: usize,
    private: bool,
    chunk_size: usize,
    n_inputs: usize,
    recipient_spk_lens: &[usize],
    change_spk_len: Option<usize>,
) -> Result<(usize, usize), app_core::notes_core::Error> {
    use app_core::notes_core::{crypt, dm, envelope, tx};
    let n = recipient_spk_lens.len();
    let body_len = if private { n * dm::WRAP_LEN + crypt::SEAL_OVERHEAD + text_len } else { text_len };
    let flags = envelope::FLAG_DIRECTED
        | envelope::FLAG_MULTI
        | if private { envelope::FLAG_PRIVATE } else { 0 };
    let payload_lens = envelope::payload_lens_for(flags, Some(n as u8), body_len, chunk_size)?;
    let vsize = tx::estimate_vsize_multi(n_inputs.max(1), &payload_lens, recipient_spk_lens, true);
    let vsize = change_spk_len.map_or(vsize, |l| (vsize as i64 + l as i64 - 34).max(0) as usize);
    Ok((payload_lens.len(), vsize))
}

/// Single call site for the compose preview's cost estimate: delegates to
/// the ordinary single-recipient `note_est` for 0 or 1 recipients (today's
/// exact byte-identical estimator) and to `multi_note_est` for 2+ — so
/// every existing caller (self-notes, ordinary directed notes) is
/// unaffected.
pub fn compose_est(
    store: &Store,
    text_len: usize,
    private: bool,
    n_inputs: usize,
    recipient_spk_lens: &[usize],
    change_spk_len: Option<usize>,
) -> Result<(usize, usize), app_core::notes_core::Error> {
    if recipient_spk_lens.len() >= 2 {
        multi_note_est(text_len, private, store.chunk_size, n_inputs, recipient_spk_lens, change_spk_len)
    } else {
        note_est(store, text_len, private, n_inputs, recipient_spk_lens.first().copied(), change_spk_len)
    }
}

/// Multi-recipient pq analog of [`multi_note_est`]: same framing
/// arithmetic, but through `pq::multi_pq_overhead` (plans/PLAN-graffito-multi-pq.md)
/// so the extra prefix bytes (shared PW block + per-recipient ML-KEM
/// ciphertexts, mixed levels included) show up in the live cost preview
/// exactly like the single-recipient pq estimator does.
pub fn multi_note_est_pq(
    text_len: usize,
    chunk_size: usize,
    n_inputs: usize,
    recipient_spk_lens: &[usize],
    change_spk_len: Option<usize>,
    pq_flags: u8,
    algs: &[app_core::notes_core::pq::MlKemAlg],
) -> Result<(usize, usize), app_core::notes_core::Error> {
    use app_core::notes_core::{crypt, dm, envelope, pq, tx};
    let n = recipient_spk_lens.len();
    let overhead = pq::multi_pq_overhead(pq_flags, Some(algs));
    let body_len = n * dm::WRAP_LEN + crypt::SEAL_OVERHEAD + text_len + overhead;
    let flags = envelope::FLAG_DIRECTED | envelope::FLAG_MULTI | envelope::FLAG_PRIVATE | pq_flags;
    let payload_lens = envelope::payload_lens_for(flags, Some(n as u8), body_len, chunk_size)?;
    let vsize = tx::estimate_vsize_multi(n_inputs.max(1), &payload_lens, recipient_spk_lens, true);
    let vsize = change_spk_len.map_or(vsize, |l| (vsize as i64 + l as i64 - 34).max(0) as usize);
    Ok((payload_lens.len(), vsize))
}

/// `compose_est`, pq-aware: when `pq.0` carries nonzero flags, prices the
/// note through notes-core's pq-aware estimators (`estimate_note_cost_pq`
/// for a self-note/single recipient, [`multi_note_est_pq`] for 2+) instead
/// of the ordinary non-pq ones — so the compose screen's live cost card
/// shows the extra prefix bytes a pq layer adds seamlessly, without a
/// separate line. `pq = (0, _, _)` (nothing on, or the section doesn't
/// apply) delegates to `compose_est` unchanged — every non-pq compose
/// stays byte-identical to before this function existed.
pub fn compose_est_pq(
    store: &Store,
    text_len: usize,
    private: bool,
    n_inputs: usize,
    recipient_spk_lens: &[usize],
    change_spk_len: Option<usize>,
    pq: (u8, Option<app_core::notes_core::pq::MlKemAlg>, Vec<app_core::notes_core::pq::MlKemAlg>),
) -> Result<(usize, usize), app_core::notes_core::Error> {
    let (pq_flags, alg, multi_algs) = pq;
    if pq_flags == 0 {
        return compose_est(store, text_len, private, n_inputs, recipient_spk_lens, change_spk_len);
    }
    if recipient_spk_lens.len() >= 2 {
        return multi_note_est_pq(
            text_len, store.chunk_size, n_inputs, recipient_spk_lens, change_spk_len, pq_flags, &multi_algs,
        );
    }
    let (chunks, vsize) = app_core::notes_core::bundle::estimate_note_cost_pq(
        text_len,
        store.chunk_size,
        n_inputs,
        recipient_spk_lens.first().copied(),
        pq_flags,
        alg,
    )?;
    let vsize = change_spk_len.map_or(vsize, |l| (vsize as i64 + l as i64 - 34).max(0) as usize);
    Ok((chunks, vsize))
}

/// Whether the composed note can go out as one standard tx, and if not, whether
/// bumping the chunk size to Standard would rescue it.
pub enum FitCheck {
    /// Broadcastable at the current chunk-size setting.
    Ok,
    /// Over the limit now, but would fit at Standard (the user is on a smaller
    /// setting whose 255-chunk cap binds first) — offer to switch.
    FitsAtStandard,
    /// Over even at Standard: the ~100 kB per-tx network wall. No setting helps.
    HardWall,
}

pub fn fit_check(
    store: &Store,
    text_len: usize,
    private: bool,
    n_inputs: usize,
    recipient_spk_len: Option<usize>,
    change_spk_len: Option<usize>,
) -> FitCheck {
    let fits = |chunk: usize| {
        note_est_at(chunk, text_len, private, n_inputs, recipient_spk_len, change_spk_len)
            .map(|(_, vsize)| vsize <= MAX_STANDARD_TX_VSIZE)
            .unwrap_or(false) // Err = >255 chunks → treat as over-limit
    };
    if fits(store.chunk_size) {
        FitCheck::Ok
    } else if store.chunk_size < DEFAULT_CHUNK && fits(DEFAULT_CHUNK) {
        FitCheck::FitsAtStandard
    } else {
        FitCheck::HardWall
    }
}

/// "N" sats the selection lacks for the note (thousands separators, no unit), "" when funds suffice or the
/// need is not a sats comparison (`required` None: external-only readiness).
pub fn shortfall_text(required: Option<u64>, selected: u64, enough: bool) -> String {
    match required {
        Some(r) if !enough && r > selected => commas(r - selected),
        _ => String::new(),
    }
}

/// How many CHARACTERS must be cut from `text` for it to fit one standard transaction at `chunk_size`
/// (binary search over the byte length, then counted in chars so multi-byte text is not over-reported).
/// "" when not even a one-byte note fits (nothing sensible to say) or the text already fits.
pub fn oversize_over_chars(
    chunk_size: usize,
    text: &str,
    private: bool,
    n_inputs: usize,
    recipient_spk_len: Option<usize>,
    change_spk_len: Option<usize>,
) -> String {
    let fits = |len: usize| {
        note_est_at(chunk_size, len, private, n_inputs, recipient_spk_len, change_spk_len)
            .map(|(_, vsize)| vsize <= MAX_STANDARD_TX_VSIZE)
            .unwrap_or(false)
    };
    if text.len() < 2 || fits(text.len()) || !fits(1) {
        return String::new();
    }
    let (mut lo, mut hi) = (1usize, text.len()); // lo fits, hi does not
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    while !text.is_char_boundary(lo) {
        lo -= 1;
    }
    let over = text.chars().count() - text[..lo].chars().count();
    if over == 0 {
        String::new()
    } else {
        commas(over as u64)
    }
}

/// Suggested coin selection over every SPENDABLE coin — unconfirmed
/// included (Sal 2026-07-25). The old rule auto-selected CONFIRMED coins
/// only, which left a freshly funded notebook (and, right after a note, its
/// own unconfirmed change) with an empty selection and a red
/// Required/Selected line, forcing a manual tap every time on a slow
/// network. Only `pending_spend` (locked by one of our own pending spends)
/// still excludes a coin — the same set the panel lists as spendable, so
/// the suggestion can now always cover what the panel shows. Every row
/// carries a confirmed/unconfirmed badge (`CoinPickRow`), so a chained-on
/// unconfirmed parent is visible, not silent. The spending-wallet panel has
/// always auto-selected regardless of confirmation
/// (`spending_compose_ui`) — this aligns the notebook path with it.
/// `consolidate` = pick
/// SMALLEST coins first (sweeps dust up into the change); otherwise LARGEST
/// first (fewest inputs, lowest fee). Stops once the note + fee is covered.
/// `recipient_spk_lens` replaces the old singular `spk_len` (additive,
/// 2026-07 multi-recipient): 0 entries = self-note, 1 = an ordinary
/// directed note (byte-identical to before via `compose_est`'s
/// delegation), 2+ = a multi-recipient note priced through
/// `multi_note_est`. `sent` is the TOTAL sats sent to every recipient
/// (gift × recipient count), not a single recipient's gift.
#[allow(clippy::too_many_arguments)]
pub fn suggested_coins(
    store: &Store,
    text_len: usize,
    private: bool,
    rate: f64,
    recipient_spk_lens: &[usize],
    change_spk_len: Option<usize>,
    sent: u64,
    consolidate: bool,
) -> Vec<(String, u32)> {
    let mut coins: Vec<&app_core::store::LedgerUtxo> = store
        .utxos
        .iter()
        .filter(|u| !u.pending_spend)
        .collect();
    if consolidate {
        coins.sort_by_key(|a| a.value); // smallest first
    } else {
        coins.sort_by_key(|b| std::cmp::Reverse(b.value)); // largest first
    }
    let mut chosen = Vec::new();
    let mut total = 0u64;
    for u in coins {
        chosen.push((u.txid.clone(), u.vout));
        total += u.value;
        if let Ok((_, vsize)) =
            compose_est(store, text_len.max(1), private, chosen.len(), recipient_spk_lens, change_spk_len)
        {
            let fee = (vsize as f64 * rate).ceil() as u64;
            if total >= fee + sent {
                break;
            }
        }
    }
    chosen
}

/// Everything [`app_core::mixed::assemble_mixed_note_psbt`] needs that comes
/// from the CURRENT cross-wallet selection + change choice — built by the
/// ONE args-builder ([`mixed_compose_args`]) shared by the compose preview
/// (`mixed_compose_ui`) and the send path (`on_compose_send_mixed` stage A),
/// so the two can structurally never disagree about what would be built
/// (Sal's TestFlight build-20 bug, 2026-07-18: the preview dry-ran the
/// spending-only builder — unconditional dust, spending-only weights —
/// while Sign built the anchored mixed shape).
pub struct MixedComposeArgs {
    pub coins: Vec<app_core::mixed::MixedCoin>,
    pub wallets_map: HashMap<String, FundingSource>,
    /// Chain-1 index → that leaf's own P2TR scriptPubKey, for every UNIQUE
    /// index among the selected `CoinSource::Change` coins (taproot-change
    /// unit 5) — the map `assemble_mixed_note_psbt_multi_ext` needs since
    /// the builder itself has no key material. Empty when no change coin
    /// is selected (every existing caller's shape, unaffected).
    pub change_spks: HashMap<u32, Vec<u8>>,
    pub change_default: app_core::mixed::ChangeDefault,
    pub change_override: Option<Vec<u8>>,
    pub change_index: u32,
}

/// The ONE authoritative Pay-from verdict (Sal's iPhone bug cluster,
/// 2026-07-18: sufficiency was being evaluated per-wallet-PANEL — whichever
/// of `refresh_compose`'s three branches happened to be `payfrom_active_source`
/// at the time — instead of on the TRUE cross-wallet selection, so a
/// well-funded selection could render red, or the "Required" figure could go
/// blank, depending purely on which section was last tapped). Computed fresh
/// from `mixed_selected` (the cross-wallet memory — what actually gets
/// spent), NEVER from `payfrom_active_source` (a last-touched/visibility
/// concern, orthogonal to what's selected). Every consumer renders from
/// this: the summary card, the single insufficiency message, the compose
/// "Pay from" row (label + amount + tint), and the Sign gate
/// (`spend_enough`). Panel captions stay neutral always — see
/// `payfrom_panel_coins`, unchanged.
pub struct PayfromState {
    /// The exact fee-plus-outputs figure this selection's SHAPE needs, when
    /// one can be estimated numerically. `None` only for a lone external
    /// wallet, whose real cost is "whatever the wallet pays" — never an
    /// invented sats figure (unchanged design intent).
    pub required: Option<u64>,
    /// Always non-empty — "~N sats" for numeric shapes, a descriptive line
    /// ("funded by <wallet>") for the external-only shape.
    pub required_line: String,
    /// True cross-wallet total, regardless of which source is active/expanded.
    pub selected: u64,
    /// The single sufficiency verdict every consumer renders from.
    pub enough: bool,
    /// "Notebook" | "Spending wallet" | the external wallet's label | "N wallets".
    pub source_label: String,
    /// Machine-readable selection shape — drives the Sign-button DISPATCH
    /// inputs too (Sal's TestFlight-build-13 follow-up, 2026-07-18): see
    /// `sync_and_finalize_payfrom`'s alignment step.
    pub shape: PayfromShape,
}

/// Which single compose path (or the mixed one) the CURRENT cross-wallet
/// selection actually needs. `External` carries the full source key
/// ("wallet:<id>").
#[derive(Clone, PartialEq, Eq)]
pub enum PayfromShape {
    Empty,
    Notebook,
    Spending,
    External(String),
    Mixed,
}

/// Fill the compose screen's structured cost-breakdown card (Sal's
/// build-17 follow-up, 2026-07-18: replace the single wrapped cost-line
/// string with key:value sections). Empty strings hide their row;
/// `fold_total` is `(folded_leftover, byte-true_total_fee)` when the
/// dust-rule fold prediction fired — it populates the "Leftover (dust
/// rule)" and "Total" rows (Total == Fee otherwise, so both stay hidden).
/// Clears `cost_line`: the plain accent text only renders while the card
/// is empty (error/status messaging goes through [`set_cost_status`]).
pub fn set_cost_card(
    v: &mut crate::Views,
    size: String,
    fee: String,
    gift: String,
    dust: String,
    fold_total: Option<(u64, u64)>,
    gift_recipients: usize,
    fee_total_sats: u64,
    gift_total_sats: u64,
) {
    v.compose.cost_line = "".into();
    v.compose.cost_size = size.into();
    v.compose.cost_fee = fee.into();
    v.compose.cost_gift = gift.into();
    v.compose.cost_dust = dust.into();
    // Headline total INCLUDING the gift(s): the tx's total fee (nominal +
    // any folded leftover) + gift sats. `ui.cost_total` below stays fee +
    // fold only.
    v.compose.gift_recipient_count = gift_recipients as i32;
    v.compose.cost_total_with_gift = cost_total_with_gift(fee_total_sats, gift_total_sats).into();
    match fold_total {
        Some((folded, total)) => {
            v.ui.cost_fold = format!("+{} sats", commas(folded)).into();
            v.ui.cost_total = format!("~{} sats", commas(total)).into();
        }
        None => {
            v.ui.cost_fold = "".into();
            v.ui.cost_total = "".into();
        }
    }
}

/// `compose.cost_total_with_gift`: "~N sats", same format as `ui.cost_total`.
pub fn cost_total_with_gift(fee_total_sats: u64, gift_total_sats: u64) -> String {
    format!("~{} sats", commas(fee_total_sats + gift_total_sats))
}

/// ERROR/status text under the rate box ("Too large to broadcast…",
/// "~N sats fee minimum", why an external wallet cannot pay): plain
/// accent `cost_line` text, structured card hidden — these render exactly
/// as they did before the card existed.
pub fn set_cost_status(v: &mut crate::Views, text: String) {
    v.compose.cost_size = "".into();
    v.compose.cost_fee = "".into();
    v.compose.cost_gift = "".into();
    v.compose.cost_dust = "".into();
    v.compose.cost_total_with_gift = "".into();
    v.compose.gift_recipient_count = 0;
    v.ui.cost_fold = "".into();
    v.ui.cost_total = "".into();
    v.compose.cost_line = text.into();
}

/// The tx builders fold sub-dust change into the fee (notes-core rule: a
/// leftover below the 330-sat dust minimum can't be an output, and the
/// builder never burns MORE than dust — larger leftovers force a change
/// output). Without this note the confirm screen shows a fee visibly above
/// rate×vsize with no explanation — Sal hit exactly that on testnet4
/// (single 330-sat coin → whole coin to fee) and asked if dust was
/// forgotten. The byte-truth fee row (e.g. "330 sats · 3.2 sat/vB") stays
/// untouched elsewhere on the screen — this banner is what keeps that
/// figure from reading as an inflated/expensive fee: it splits it into the
/// real network fee at the user's chosen rate (`nominal = ceil(vsize×rate)`)
/// and the sub-dust leftover riding along on top (Sal 2026-07-18: "every
/// fee label must split honestly ... so it's not misleading as being
/// expensive to use this app"). Appends to the warn banner AFTER
/// show_confirm populated it; only when the confirm screen actually
/// navigated.
pub fn note_subdust_fold_warn(v: &mut crate::Views, change: u64, fee: u64, vsize: u64, rate: f64) {
    if change != 0 || v.ui.screen != Route::Confirm {
        return;
    }
    let nominal = (vsize as f64 * rate).ceil() as u64;
    let folded = fee.saturating_sub(nominal);
    if folded == 0 {
        return;
    }
    println!("cb: confirm subdust-fold folded={folded}");
    let msg = format!(
        "network fee ~{} sats at your rate · +{} sats leftover below the {} sat dust minimum (too small to form a change output)",
        commas(nominal),
        commas(folded),
        DUST_SATS
    );
    let existing = v.ui.confirm_warn.to_string();
    v.ui.confirm_warn = if existing.is_empty() { msg } else { format!("{existing}; {msg}") };
}

/// Debug-only per-refresh timing (Android input-watchdog investigation,
/// 2026-09-15): `refresh_compose` does payfrom/fee/PQ estimation work that
/// can run into tens of ms, and on Android that runs on `android_main` —
/// the SAME thread that drains the NativeActivity input queue — so the
/// cost of every edit-driven refresh matters for how many keystrokes a
/// typing burst can lose. An RAII guard rather than hand-instrumenting
/// every early `return` in `refresh_compose_inner` below: it logs on drop,
/// so every exit path is covered for free. `#[cfg(debug_assertions)]`
/// throughout — never in a release build.
#[cfg(debug_assertions)]
pub struct ComposeRefreshStopwatch {
    pub start: std::time::Instant,
    pub from: &'static str,
}

#[cfg(debug_assertions)]
impl ComposeRefreshStopwatch {
    fn new(from: &'static str) -> Self {
        Self { start: std::time::Instant::now(), from }
    }
}

#[cfg(debug_assertions)]
impl Drop for ComposeRefreshStopwatch {
    fn drop(&mut self) {
        println!("cb: compose-refresh ms={} from={}", self.start.elapsed().as_millis(), self.from);
    }
}

/// The payer of a note that coins of several sources pay for, or coins of the
/// change chain, for [`State::change_paid_by`].
pub(in crate::app) const MIX: &str = "mix";

/// Why the leftover cannot go where Change says: a line of `copy`, or a typed
/// address that does not parse.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::app) enum ChangeRefused {
    Line(&'static str),
    Invalid,
}

impl ChangeRefused {
    fn words(self, network: Network) -> String {
        match self {
            Self::Line(why) => why.into(),
            Self::Invalid => format!("change address isn't a valid {} address", network.as_str()),
        }
    }
}

impl State {
/// The active external funding wallet's Activity pill value
/// (`"wallet:<label>"`), or `None` if no funding wallet is active — used
/// when recording a note an external wallet paid for.
pub fn active_funding_pill(&self) -> Option<String> {
    let st = self;
    let id = st.active_funding_id.as_ref()?;
    let fw = st.funding_wallets.iter().find(|f| &f.id == id)?;
    Some(format!("wallet:{}", fw.label))
}

/// Refresh the compose screen's removable To-chips (`AppWindow.to-chips`)
/// from `st.to_addresses_extra`, resolving each address to its contact
/// name (if any) the same way the confirm screen's `recipient_name`
/// lookup does. Called whenever the extra-recipient list changes: a fresh
/// primary pick (cleared), `on_add_chip` (appended), `on_remove_chip`
/// (removed).
pub fn refresh_to_chips(&mut self) {
    let st = self;
    let rows: Vec<crate::ContactItem> = st
        .to_addresses_extra
        .iter()
        .map(|a| {
            let name = st
                .contacts
                .iter()
                .find(|c| &c.address == a && !c.name.is_empty())
                .map(|c| c.name.clone())
                .unwrap_or_default();
            crate::ContactItem { address: a.clone().into(), name: name.into(), synced: false, sync_status: 0, pq: false }
        })
        .collect();
    st.view.compose.to_chips = rows;
}

/// Multi-select: append `addr` to `st.to_addresses_extra` (validated,
/// normalized/lowercased the same way `pick_contact_core` handles a typo'd
/// address case, deduped against BOTH the primary `to_address` and the
/// existing extras, capped at 255 total recipients — the UI selection cap;
/// notes-core's own compose-time 1..=255 dedupe is the wire-level
/// backstop). Touches the contact (recency) and returns to compose
/// (screen 6), reusing the SAME `refresh_compose` the primary picker uses
/// so the cost line/preview updates immediately.
pub fn add_recipient_chip(&mut self, addr: &str) {
    let st = self;
    let mut a = normalize_addr(addr);
    if a == "self" || a.is_empty() {
        st.view.ui.status = "pick an address".into();
        return;
    }
    let parsed = match Recipient::parse(st.network, &a) {
        Ok(r) => r,
        Err(_) => {
            let lower = a.to_lowercase();
            match Recipient::parse(st.network, &lower) {
                Ok(r) => {
                    a = lower;
                    r
                }
                Err(_) => {
                    println!("cb: add-chip err=bad-address");
                    st.view.ui.status = crate::copy::invalid_address(st.network.as_str()).into();
                    return;
                }
            }
        }
    };
    // Same inline error pattern as the single-recipient compose path
    // (notes-core's `Error::RecipientNotTaproot`, surfaced when Sign is
    // tapped) — checked proactively here too, before it's even added as a
    // chip, since private+non-taproot is knowable immediately.
    if st.view.compose.compose_private && parsed.p2tr_x.is_none() {
        println!("cb: add-chip err=not-taproot");
        st.view.ui.status = "private directed notes need a taproot (bc1p…) recipient".into();
        return;
    }
    let already = st.to_address.as_deref() == Some(a.as_str()) || st.to_addresses_extra.iter().any(|x| x == &a);
    st.picking_extra = false;
    st.view.ui.picking_extra = false;
    if already {
        println!("cb: add-chip dup");
        st.view.ui.status = "already added".into();
        st.view.ui.screen = Route::Compose;
        return;
    }
    let total = 1 + st.to_addresses_extra.len();
    if total >= 255 {
        println!("cb: add-chip err=limit");
        st.view.ui.status = "recipient limit reached (255)".into();
        st.view.ui.screen = Route::Compose;
        return;
    }
    st.touch_contact(&a);
    st.save_contacts();
    st.refresh_contacts();
    st.to_addresses_extra.push(a.clone());
    println!("cb: add-chip to={a} n={}", st.to_addresses_extra.len());
    println!("cb: add-chip n={}", st.to_addresses_extra.len() + 1);
    st.refresh_to_chips();
    st.view.ui.screen = Route::Compose;
    st.refresh_compose();
}

/// Funding-unification: default "Pay from" to the spending wallet ONLY when
/// the setting is on AND it actually has spendable balance (Sal
/// 2026-07-16) — an enabled-but-empty spending wallet still defaults to
/// Notebook. Balance is whatever's cached this session; an unscanned wallet
/// reads as 0 and falls through to Notebook too (never guess a positive
/// balance we haven't confirmed). A watch identity has no spending wallet
/// at all. Shared by `pick_contact_core` (fresh compose session) and
/// `apply_spending_refresh_result` (CHANGE 5: a landed scan re-resolves
/// the default for a user already sitting on compose, as long as they
/// haven't made an explicit pick yet this session — `payfrom_manual`).
pub fn resolve_payfrom_default(&mut self) {
    let st = self;
    let spending_balance: u64 = st.spending_coins.iter().map(|c| c.value).sum();
    let spending_default = st.spending_capable
        && !st.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false)
        && st.store.as_ref().map(|s| s.spending.enabled).unwrap_or(false)
        && spending_balance > 0;
    let default_source = if spending_default { "spending" } else { "notebook" };
    st.payfrom_active_source = default_source.to_string();
    st.apply_pay_from(default_source);
}

/// Settings → "Compose defaults" (plans/PLAN-graffito-compose-simplify.md): stamp
/// `st.compose_defaults` onto every per-note Compose/session field and
/// clear the override set — the ONE place a fresh compose session (via
/// `pick_contact_core`) and the gear card's "Reset this note to defaults"
/// row (`on_compose_reset_overrides`) both go through, so the two can never
/// disagree about what "the defaults" means. Deliberately does NOT touch
/// recipient/screen/text/coin-selection scratch — callers that need a
/// genuinely fresh compose session reset those themselves around this call.
/// Pay-from is handled separately by `apply_compose_default_payfrom` (it
/// needs the live spending-balance heuristic for "ask", which this
/// function has no async/scan side effects to trigger).
pub fn apply_compose_defaults(&mut self) {
    let st = self;
    let d = st.compose_defaults.clone();
    let watch = st.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false);
    st.view.compose.compose_private = d.visibility_private && !watch;
    let f = st.fees.clone().unwrap_or_default();
    let rate = match d.fee_tier {
        0 => f.economy,
        2 => f.fastest,
        3 => d.fee_rate.trim().parse::<f64>().unwrap_or(1.0),
        _ => f.hour,
    }
    .max(1.0);
    st.view.compose.fee_tier = d.fee_tier;
    st.view.compose.rate_text = format!("{rate}").into();
    st.view.compose.gift_sats = d.gift_sats.to_string().into();
    st.view.compose.gift_error = "".into();
    st.view.compose.gift_valid = true;
    st.consolidate_coins = d.coins == "consolidate";
    st.coins_overridden = false;
    st.view.pay_from.coin_strategy = if st.consolidate_coins { 1 } else { 0 };
    // The ML-KEM hybrid's per-session sticky opt-out (`pq_mlkem_user_off`,
    // read by `refresh_compose_pq`) re-stamps from the DEFAULT every time —
    // this is the fix for the plan's called-out bug ("the ML-KEM switch
    // persists across composes"): a per-note toggle (`on_pq_mlkem_toggled`)
    // can change it for THIS note, but the next note always starts here.
    st.pq_mlkem_user_off = d.pq_mlkem_off;
    st.compose_overrides.clear();
    st.view.compose.sheet_kind = "".into();
    st.view.compose.card_open = false;
    st.refresh_compose_override_flags();
}

/// The "Pay from" half of the defaults — separate from
/// [`apply_compose_defaults`] because both non-"spending" settings defer to
/// the existing balance-based heuristic (`resolve_payfrom_default`), which
/// may kick an async spending-wallet scan. `"notebook"` (the Settings
/// default) is BYTE-IDENTICAL to pre-compose-simplify behavior — every
/// fresh compose already called `resolve_payfrom_default` unconditionally,
/// so this setting changes nothing for anyone who never touches it.
/// `"spending"` is the one setting that actually forces a source, skipping
/// the heuristic. `"ask"` runs the same heuristic as "notebook" and ALSO
/// auto-opens the Pay-from sheet once it settles, so choosing a source
/// stays a conscious per-note action rather than a silent default (a
/// scoped simplification of "ask each time" — see the compose-simplify
/// plan's Settings table).
pub fn apply_compose_default_payfrom(&mut self) {
    let st = self;
    match st.compose_defaults.pay_from.as_str() {
        "spending" if st.spending_capable && !st.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false) => {
            st.payfrom_active_source = "spending".to_string();
            st.apply_pay_from("spending");
        }
        "ask" => {
            st.resolve_payfrom_default();
            st.view.compose.sheet_kind = "payfrom".into();
        }
        _ => {
            st.resolve_payfrom_default();
        }
    }
}

/// `cb: compose-effective …` — logged once per fresh compose session
/// (`pick_contact_core`'s tail), after every default has settled: the
/// exact policy this note starts from, for a suite to assert against
/// without screenshotting pills.
pub fn compose_effective_log(&self) -> String {
    let st = self;
    let visibility = if st.view.compose.compose_private { "private" } else { "public" };
    let fee = fee_tier_name(st.view.compose.fee_tier);
    let gift = st.view.compose.gift_sats.to_string();
    let pay_from = st.view.ui.pay_from.to_string();
    let coins = if st.consolidate_coins { "consolidate" } else { "fewest" };
    let pq = if st.pq_mlkem_user_off { "off" } else { "on" };
    let pw = if st.view.compose.pq_passphrase_enabled { st.pq_pw_cost.as_str() } else { "none" };
    format!("visibility={visibility} fee={fee} gift={gift} pay-from={pay_from} coins={coins} pq={pq} pw={pw}")
}

/// Gear card (top-right, Format C) — open/close + row taps. `card-open`
/// toggling is self-handled in slint for the common case; this callback
/// exists purely so the open transition is LOGGED (`cb: compose-card open`)
/// — a close (tap-outside or re-tap) is silent, matching the plan's log
/// list, which names only the open transition.
pub fn on_compose_card_toggle(&mut self) {
    let opening = !self.view.compose.card_open;
    self.view.compose.card_open = opening;
    if opening {
        println!("cb: compose-card open");
    }
}

/// A gear-card row tap (also reached directly from the matching status
/// pill): close the card and open that row's per-note sheet.
pub fn on_compose_card_row(&mut self, key: String) {
    println!("cb: compose-card row={key}");
    self.view.compose.card_open = false;
    self.view.compose.sheet_kind = key.to_string();
    // "Make this my default" is unchecked every time a sheet opens — this
    // is the ONE choke point every sheet-opening tap (pill or gear-card
    // row) runs through.
    self.view.compose.promote_default = false;
    // The old "Security" collapsible (now split into the passphrase and
    // quantum sheets) fired this on open — preserved for the lazy
    // self-note imported-key load (`ensure_pq_imported_loaded`) and the
    // `cb: pq-panel open` line a suite may still grep.
    if key.as_str() == "passphrase" || key.as_str() == "quantum" {
        self.on_pq_panel_toggled(true);
    }
}

/// "Add funds" (beside "Not enough funds"): open the receive-address QR zoom for the active notebook over
/// Compose / Pay from. Closing the zoom (back) lands on the same screen — it is an overlay, not a route.
pub fn on_compose_add_funds(&mut self) {
    if !matches!(self.view.ui.screen, Route::Compose | Route::PayFrom) || self.view.ui.address.is_empty() {
        return;
    }
    println!("cb: open-qr-zoom title=Receive address (add-funds)");
    self.view.ui.qr_zoom_title = "Receive address".to_string();
    self.view.ui.qr_zoom_value = self.view.ui.address.clone();
    self.view.ui.qr_zoom_qr = self.view.home.address_qr.clone();
    self.view.ui.qr_zoom_open = true;
}

/// "Change fee" (shown beside a node fee-too-low refusal): leave Review the
/// way ConfirmCancel does, then open the fee sheet like a tap on the fee pill.
pub fn on_compose_change_fee(&mut self) {
    if self.view.ui.screen == Route::Confirm {
        if self.wallet_tx_busy {
            return;
        }
        self.on_confirm_cancel();
    }
    self.on_compose_card_row("fee".to_string());
}

/// A per-note sheet's Done button (2026-09-07 round 3). When
/// `Compose.promote-default` is checked, this ALSO writes the Settings
/// default — through the SAME handler/log line the Settings row itself
/// uses (`on_set_compose_default_*`) — before closing, then drops this
/// note's override key (the value now equals the default it just became,
/// so `set_compose_override`'s `is_default = true` path removes it and
/// logs `cb: compose-override <key>=default` if one was set). Never on
/// "change" (no Settings default exists for it) and, on "passphrase",
/// only for the cost pills — the enable switch/text have no default to
/// promote to.
pub fn on_compose_sheet_done(&mut self) {
    let kind = self.view.compose.sheet_kind.to_string();
    let promote = self.view.compose.promote_default;
    if promote {
        match kind.as_str() {
            "visibility" => {
                let private = self.view.compose.compose_private;
                let v = if private { "private" } else { "public" };
                self.on_set_compose_default_visibility(v.into());
                self.set_compose_override("visibility", v, true);
            }
            "fee" => {
                let tier = self.view.compose.fee_tier;
                let tier_name = fee_tier_name(tier);
                let rate = self.view.compose.rate_text.to_string();
                self.on_set_compose_default_fee(tier_name.into(), rate.into());
                self.set_compose_override("fee", tier_name, true);
            }
            "gift" => {
                // Same dust-gate refusal as the Settings row and the
                // sheet's own field — but surfaced on the COMPOSE sheet's
                // error (`Compose.gift-error`), and the sheet stays open
                // (never closed) on refusal. The raw field text is
                // re-validated here rather than trusting `gift-valid`,
                // since the field's two-way binding can hold an untyped
                // value the user never committed via Return/blur.
                let t = self.view.compose.gift_sats.to_string();
                match t.trim().parse::<u64>() {
                    Ok(n) if n >= DUST_SATS => {
                        self.on_set_compose_default_gift(t.clone().into());
                        self.view.compose.gift_error = "".into();
                        self.view.compose.gift_valid = true;
                        self.set_compose_override("gift", &n.to_string(), true);
                    }
                    _ => {
                        println!("cb: compose-override gift=err below-dust");
                        self.view.compose.gift_error = crate::copy::gift_below_dust(DUST_SATS).into();
                        self.view.compose.gift_valid = false;
                        return; // keep the sheet open — do not close on refusal
                    }
                }
            }
            "payfrom" => {
                let src = self.view.ui.pay_from.to_string();
                self.on_set_compose_default_payfrom(src.clone().into());
                self.set_compose_override("payfrom", &src, true);
            }
            "quantum" => {
                let on = self.view.compose.pq_mlkem_enabled;
                let v = if on { "on" } else { "off" };
                self.on_set_compose_default_pq_mlkem(v.into());
                self.set_compose_override("quantum", v, true);
            }
            "passphrase" => {
                // ONLY the cost pill promotes; it already persists + logs
                // (`cb: pq-pw-cost <cost>`) on every tap, so this just
                // re-runs the SAME handler over the current value — no new
                // log-contract line, matching the Settings row's own
                // "existing cb: pq-pw-cost" contract. The enable switch and
                // the typed text are never promoted (no Settings default
                // exists for either).
                let cost = self.pq_pw_cost.as_str().to_string();
                self.on_pq_pw_cost_changed(cost.into());
            }
            _ => {}
        }
    }
    self.view.compose.promote_default = false;
    self.view.compose.sheet_kind = "".into();
}

pub fn on_compose_reset_overrides(&mut self) {
    println!("cb: compose-reset-overrides");
    self.apply_compose_defaults();
    self.apply_compose_default_payfrom();
    self.refresh_compose();
}

pub fn on_compose_edit_defaults(&mut self) {
    println!("cb: compose-card edit-defaults");
    self.view.compose.card_open = false;
    self.view.compose.sheet_kind = "".into();
    // Sal's explicit ask: this opens ONLY the compose-defaults subset, not
    // the full Settings screen — `open_settings_screen(true)` sets
    // `Settings.settings-compose-only` (settings.slint hides every other
    // card) and logs `cb: settings-open subset=compose` instead of the
    // plain line the notebook-list gear uses.
    self.open_settings_screen(true);
    // `open_settings_screen` always aims Settings' own Back at
    // Notebooks/Home — point it at Compose instead so the round trip lands
    // back where it started (app.slint's nav-back has a matching
    // `Screen.compose` branch that fires `compose-defaults-return` on the
    // way there).
    self.view.ui.return_screen = Route::Compose;
}

/// Settings → Back, when it was opened from Compose's "Edit compose
/// defaults…" row: re-apply every default the CURRENT session hasn't
/// overridden (an override, once made, survives the round trip untouched —
/// per-note sheets don't reset just because Settings changed the policy)
/// and recompute the estimate, so a changed default is visible immediately
/// without leaving Compose.
pub fn on_compose_defaults_return(&mut self) {
    let st = self;
    let d = st.compose_defaults.clone();
    if !st.compose_overrides.contains("visibility") {
        let watch = st.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false);
        st.view.compose.compose_private = d.visibility_private && !watch;
    }
    if !st.compose_overrides.contains("fee") {
        let f = st.fees.clone().unwrap_or_default();
        let rate = match d.fee_tier {
            0 => f.economy,
            2 => f.fastest,
            3 => d.fee_rate.trim().parse::<f64>().unwrap_or(1.0),
            _ => f.hour,
        }
        .max(1.0);
        st.view.compose.fee_tier = d.fee_tier;
        st.view.compose.rate_text = format!("{rate}").into();
    }
    if !st.compose_overrides.contains("gift") {
        st.view.compose.gift_sats = d.gift_sats.to_string().into();
    }
    if !st.compose_overrides.contains("payfrom") {
        st.apply_compose_default_payfrom();
    }
    if !st.compose_overrides.contains("quantum") {
        st.pq_mlkem_user_off = d.pq_mlkem_off;
    }
    st.consolidate_coins = if st.compose_overrides.contains("payfrom") { st.consolidate_coins } else { d.coins == "consolidate" };
    st.refresh_compose();
}

/// Repaint the compose screen's locktime panel from `st`'s current
/// effective policy (override if the panel set one this session, else the
/// device default) — called on every fresh compose session AND after
/// every `on_set_compose_locktime` tap, so the panel always reflects
/// exactly what the next Sign would build with.
pub fn refresh_compose_locktime_panel(&mut self) {
    let st = self;
    let policy = st.tx_lock_time_override.unwrap_or(st.lock_time_policy);
    let tip = st.store.as_ref().map(|s| s.tip_height);
    let (mode, height, effective, warn) = locktime_panel_values(policy, tip);
    st.view.compose.compose_locktime_mode = mode.into();
    st.view.compose.compose_locktime_height = height.into();
    st.view.compose.compose_locktime_effective = effective.into();
    st.view.compose.compose_locktime_warn = warn.into();
}

/// Whether the compose screen's post-quantum "Security" section applies at
/// all — private (any recipient count since plans/PLAN-graffito-multi-pq.md,
/// 2026-09-06; single-recipient-only before) + a KEYED identity
/// (watch-only can't seal anything). Who pays does not matter here: only the
/// notebook's own builder carries the layers (see
/// `ComposeRequest::pq_password`'s doc), and with any other payer they stay
/// shown and Sign refuses them (`other_payer_may_build`,
/// `external_problem`). Covers BOTH a directed note (`st.to_address` set)
/// and a self-note (`st.to_address` empty) since plans/PLAN-graffito-self-pw.md —
/// before that, self-notes were excluded entirely. Shared by the panel
/// visibility condition (app.slint mirrors this exact logic) and every
/// Rust caller that needs to know whether pq layers are even reachable
/// right now.
pub fn pq_compose_eligible(&self) -> bool {
    let st = self;
    st.view.compose.compose_private
        && st.ident.as_ref().map(|i| !i.is_watch()).unwrap_or(false)
}

/// Coins of more than one external wallet are chosen. One file for one signer
/// carries one wallet's inputs.
pub fn two_external_wallets(&self) -> bool {
    let mut wallets = self.mixed_selected.iter().map(|(s, ..)| s).filter(|s| s.starts_with("wallet:"));
    wallets.next().is_some_and(|first| wallets.any(|s| s != first))
}

/// Why a note paid by an external wallet cannot be built as Compose shows it,
/// apart from its text and its price.
pub fn external_problem(&self) -> Option<String> {
    if self.two_external_wallets() {
        return Some(crate::copy::ONE_EXTERNAL_WALLET.into());
    }
    if let Err(why) = self.external_pick() {
        return Some(why.into());
    }
    // Its file spends the external wallet's coins and no others.
    if self.payfrom_state().shape == PayfromShape::Mixed {
        return Some(crate::copy::EXTERNAL_COINS_ONLY.into());
    }
    if self.has_layers() {
        return Some(crate::copy::LAYERS_NEED_NOTEBOOK.into());
    }
    self.external_change().err().map(|why| why.words(self.network))
}

/// [`Self::change_paid_by`] for the external wallet in use.
fn external_change(&self) -> Result<Option<Recipient>, ChangeRefused> {
    self.change_paid_by(&self.active_external())
}

/// The external wallet in use as a payer: "wallet:<id>", or "" without one.
fn active_external(&self) -> String {
    self.active_funding_id.as_ref().map(|id| format!("wallet:{id}")).unwrap_or_default()
}

/// The address of a "custom" change choice as typed; `None` for any other choice.
fn typed_change(&self) -> Option<String> {
    (self.change_choice == "custom").then(|| normalize_addr(&self.view.ui.change_address))
}

/// Where a "custom" change choice sends the leftover; `None` for any other
/// choice. The one reading of that address; whether the payer can send it there
/// is for [`Self::change_paid_by`].
fn custom_change(&self) -> Result<Option<Recipient>, ChangeRefused> {
    match self.typed_change() {
        None => Ok(None),
        Some(typed) if typed.is_empty() => Err(ChangeRefused::Line(crate::copy::CHANGE_ADDRESS_EMPTY)),
        Some(typed) => Recipient::parse(self.network, &typed).map(Some).map_err(|_| ChangeRefused::Invalid),
    }
}

/// Where the leftover goes when `payer` pays ("notebook", "spending" or
/// "wallet:<id>" alone, or [`MIX`]); `None` is the place of [`Self::change_place`],
/// which for one payer alone is that payer. The one rule for the preview, Sign
/// and the questions before it: a place that the builder of `payer` cannot pay is
/// refused, never replaced by another. A payer alone can send it nowhere else but
/// to a typed address, and a watch-only notebook not even there.
pub(in crate::app) fn change_paid_by(&self, payer: &str) -> Result<Option<Recipient>, ChangeRefused> {
    match self.change_choice.as_str() {
        "custom" => {
            let to = self.custom_change()?;
            let watch = self.ident.as_ref().is_some_and(|i| i.is_watch());
            if watch && payer == "notebook" { Err(ChangeRefused::Line(crate::copy::WATCH_CHANGE)) } else { Ok(to) }
        }
        _ if payer == MIX && self.mix_can_pay(&self.change_place()) => Ok(None),
        "" if payer != MIX => Ok(None),
        own if own == payer => Ok(None),
        _ if payer.starts_with("wallet:") || payer.is_empty() => Err(ChangeRefused::Line(crate::copy::EXTERNAL_CHANGE)),
        _ => Err(ChangeRefused::Line(crate::copy::OWN_CHANGE)),
    }
}

/// Whether the builder of a mix knows an address of `place`: always one of the
/// notebook, and of an external wallet only while its coins are in the mix.
fn mix_can_pay(&self, place: &str) -> bool {
    match place.strip_prefix("wallet:") {
        Some(id) => self.funding.is_some()
            && self.active_funding_id.as_deref() == Some(id)
            && self.mixed_selected.iter().any(|(source, ..)| source == place),
        None => place != "spending" || self.spending_source.is_some(),
    }
}

/// [`Self::change_paid_by`] for the preview: the typed address if there is one,
/// and the line about the change while it is refused. The Change section gets
/// the reason, and the verdict about the coins is left alone.
fn change_preview(&mut self, payer: &str) -> (Option<Recipient>, Option<String>) {
    let (to, error, line) = match self.change_paid_by(payer) {
        Ok(to) => (to, String::new(), None),
        Err(why) => {
            let (error, line) = self.change_refused_lines(why);
            (None, error, Some(line))
        }
    };
    self.view.change.change_error = error;
    (to, line)
}

/// The preview's (error in the Change section, line about the change) while the
/// place is refused. An address not typed yet is no error there.
fn change_refused_lines(&self, why: ChangeRefused) -> (String, String) {
    match why {
        ChangeRefused::Line(crate::copy::CHANGE_ADDRESS_EMPTY) => (String::new(), "Change: enter an address".into()),
        ChangeRefused::Line(why) => (why.into(), why.into()),
        ChangeRefused::Invalid => (format!("Not a valid {} address.", self.network.as_str()), "Change: ⚠ invalid".into()),
    }
}

/// Whether the note has a passphrase or quantum layer as Compose shows it. Then
/// only the notebook alone can pay: the scanner takes the first input's address
/// for the writer of a layered note, so with another payer's coin first neither
/// the recipient nor this wallet after a restore could open it. A mix has the
/// notebook's coins first (`mixed_compose_args`), but is sealed without layers.
pub(in crate::app) fn has_layers(&self) -> bool {
    let c = &self.view.compose;
    let quantum = if self.to_address.is_some() {
        c.pq_mlkem_enabled
    } else {
        self.wants_quantum_key() && matches!(self.quantum_key_state(), QuantumKeyState::Ready | QuantumKeyState::Saved)
    };
    self.pq_compose_eligible() && (c.pq_passphrase_enabled || quantum)
}

/// The step before anything is built for a note that the spending wallet or
/// several sources ([`MIX`]) pay for. `false`, and the status says why: the note
/// has a layer, is too large (read again from the note as it is now), its change
/// place is refused, or whether it has the quantum layer could not be read. That
/// comes last: nothing is asked about a note that is refused anyway.
fn other_payer_may_build(&mut self, payer: &str) -> bool {
    self.refresh_compose_pq();
    if self.has_layers() {
        self.view.ui.status = crate::copy::LAYERS_NEED_NOTEBOOK.into();
        return false;
    }
    self.refresh_compose_from("send");
    if self.compose_oversize {
        self.view.ui.status = crate::copy::NOTE_TOO_LARGE.into();
        return false;
    }
    if let Err(why) = self.change_paid_by(payer) {
        self.view.ui.status = why.words(self.network);
        return false;
    }
    self.no_quantum_key_for_sign()
}

/// Whether `text` is more than one transaction can carry, given its
/// `cost`: too many chunks for a note (no cost), or too large to be relayed.
fn too_large(text: &str, cost: Option<&ExternalCost>) -> bool {
    !text.is_empty() && cost.is_none_or(|c| c.vsize > MAX_STANDARD_TX_VSIZE as u64)
}

/// The price of the note Compose shows when `coins` coins of the active
/// external wallet, worth `total`, pay for it. `None`: no wallet, or a recipient
/// or text that no transaction can carry.
pub fn external_cost(&self, coins: usize, total: u64) -> Option<ExternalCost> {
    let (input, own_change) = match self.funding.as_ref()?.kind {
        app_core::funding::FundingKind::Taproot =>
            (bitcoin::transaction::InputWeightPrediction::P2TR_KEY_DEFAULT_SIGHASH, 34),
        app_core::funding::FundingKind::Wpkh => (bitcoin::transaction::InputWeightPrediction::P2WPKH_MAX, 22),
    };
    let change_len = self.custom_change().ok().flatten().map_or(own_change, |r| r.spk.len());
    self.funded_cost(&vec![input; coins.max(1)], change_len, true, total)
}

/// The price of the note Compose shows, without a layer, for any payer but the
/// notebook alone: the arithmetic of `assemble_funded_note_psbt` and
/// `assemble_mixed_note_psbt_multi_ext`, on lengths. `None`: a recipient or
/// text that no transaction can carry.
fn funded_cost(
    &self,
    weights: &[bitcoin::transaction::InputWeightPrediction],
    change_len: usize,
    dust_to_self: bool,
    total: u64,
) -> Option<ExternalCost> {
    use app_core::notes_core::{crypt, dm, envelope};
    let net = self.network;
    let to = self.compose_pq_recipient_addrs();
    let extra: Vec<&str> = to.iter().skip(1).map(String::as_str).collect();
    let spk_lens: Vec<usize> = app_core::compose::parse_dedupe_recipients(net, to.first().map(String::as_str), &extra)
        .ok()?
        .iter()
        .map(|r| r.spk.len())
        .collect();
    let n = spk_lens.len();
    let gift = if n == 0 { 0 } else { self.compose_gift() };
    let private = self.view.compose.compose_private;
    let mut body = self.view.compose.compose_text.len().max(1);
    let (mut flags, count) = (0, (n >= 2).then_some(n as u8));
    if private {
        flags |= envelope::FLAG_PRIVATE;
        body += crypt::SEAL_OVERHEAD + if n >= 2 { n * dm::WRAP_LEN } else { 0 };
    }
    if n > 0 {
        flags |= envelope::FLAG_DIRECTED | if n >= 2 { envelope::FLAG_MULTI } else { 0 };
    }
    let chunk = self.store.as_ref().map(|s| s.chunk_size).unwrap_or(DEFAULT_CHUNK);
    let payloads: Vec<Vec<u8>> =
        envelope::payload_lens_for(flags, count, body, chunk).ok()?.into_iter().map(|l| vec![0; l]).collect();
    let rate: f64 = self.view.compose.rate_text.trim().parse().unwrap_or(1.0);
    // At 1 sat/vB the fee is the size.
    let with = app_core::mixed::estimate_funded_fee_multi(weights, &payloads, &spk_lens, change_len, dust_to_self, 1.0);
    let without = app_core::mixed::estimate_funded_fee_no_change_multi(weights, &payloads, &spk_lens, dust_to_self, 1.0);
    let fee = |vsize: u64| (vsize as f64 * rate).ceil().max(0.0) as u64;
    let sent = gift * n as u64;
    let fixed = sent + if dust_to_self { DUST_SATS } else { 0 }; // the gifts and our own dust output
    let change = total.checked_sub(fixed + fee(with)).filter(|c| *c >= DUST_SATS);
    let vsize = if change.is_some() { with } else { without };
    Some(ExternalCost {
        chunks: payloads.len(),
        vsize,
        fee: fee(vsize),
        folded: if change.is_some() { 0 } else { total.saturating_sub(fixed + fee(vsize)) },
        change: change.unwrap_or(0),
        needed: fixed + fee(vsize),
        recipients: n,
        gift,
        sent,
    })
}

/// The gift for each recipient, never below the dust minimum.
fn compose_gift(&self) -> u64 {
    self.view.compose.gift_sats.trim().parse::<u64>().unwrap_or(DUST_SATS).max(DUST_SATS)
}

/// Every directed recipient address for the current compose (primary `to`
/// plus `to_addresses_extra`, in that order) — empty for a self-note.
/// Shared by the pq gating below and by [`on_compose_send`]'s Sign-time ek
/// resolution so both use the exact same recipient order.
pub fn compose_pq_recipient_addrs(&self) -> Vec<String> {
    match &self.to_address {
        Some(addr) => {
            let mut v = vec![addr.clone()];
            v.extend(self.to_addresses_extra.iter().cloned());
            v
        }
        None => Vec::new(),
    }
}

/// Resolve every one of `addrs`' stored ML-KEM contact key (PLAN-graffito-
/// multi-pq.md) — in the SAME order as `addrs`. ALL-OR-NOTHING: `Ok` only
/// when every address carries a valid, parseable key; otherwise `Err`
/// names how many are missing/unreadable (a note that is pq for one
/// recipient and not another would be a false promise — see the plan's
/// "Behaviour" section). Self-notes never call this (they resolve
/// `State.pq_imported` instead, unchanged).
pub fn resolve_pq_mlkem_eks(
    &self,
    addrs: &[String],
) -> Result<Vec<(app_core::notes_core::pq::MlKemAlg, Vec<u8>)>, String> {
    let net = self.network.as_str();
    let mut out = Vec::with_capacity(addrs.len());
    let mut missing = 0usize;
    for addr in addrs {
        let armor = self
            .contacts
            .iter()
            .find(|c| &c.address == addr && (c.network == net || c.network.is_empty()))
            .and_then(|c| c.mlkem_ek.clone());
        match armor.as_deref().map(app_core::notes_core::pq::import_public) {
            Some(Ok(pair)) => out.push(pair),
            _ => missing += 1,
        }
    }
    if missing > 0 {
        return Err(if addrs.len() == 1 {
            "recipient has no quantum key — add one in Contacts".to_string()
        } else {
            format!("{missing} of {} recipients lack a quantum key", addrs.len())
        });
    }
    Ok(out)
}

/// Repaint the compose screen's "Security" section from current UI toggle
/// state + the resolved recipient's contact key, and return the pq flags/
/// alg the cost estimate and (at Sign time) `ComposeRequest` should use —
/// `(0, None)` when the section doesn't apply or neither layer is on, so
/// every non-pq compose stays byte-identical to before this feature.
/// Called from `refresh_compose` on every relevant compose change (mirrors
/// `refresh_compose_locktime_panel`'s pattern).
/// Return: `(pq_flags, single_alg, multi_algs)` — `single_alg` is the
/// resolved level for a self-note or ORDINARY (one-recipient) directed
/// note, `Some` only when the ML-KEM layer is actually ON; `multi_algs` is
/// non-empty ONLY for a 2+-recipient directed note with ML-KEM on, one alg
/// per recipient in recipient order (plans/PLAN-graffito-multi-pq.md — mixed
/// levels across recipients are allowed). `(0, None, vec![])` when the
/// section doesn't apply or neither layer is on, so every non-pq compose
/// stays byte-identical to before this feature. Called from
/// `refresh_compose` on every relevant compose change (mirrors
/// `refresh_compose_locktime_panel`'s pattern).
pub fn refresh_compose_pq(
    &mut self,
) -> (u8, Option<app_core::notes_core::pq::MlKemAlg>, Vec<app_core::notes_core::pq::MlKemAlg>) {
    let st = self;
    use app_core::notes_core::envelope::{FLAG_MLKEM, FLAG_PW};
    use app_core::passphrase::{self, SecurityChoice};

    if !st.pq_compose_eligible() {
        // Hidden on screen 6 (same condition, mirrored in app.slint) — keep
        // the outward-facing props at their inert defaults so nothing
        // stale lingers if the section becomes reachable again mid-session
        // (e.g. the user removes an extra recipient chip).
        st.view.ui.pq_quantum_resistant = false;
        st.view.compose.pq_security_label = "".into();
        st.view.compose.pq_mlkem_available = false;
        st.view.compose.pq_mlkem_caption = "".into();
        st.view.compose.pq_key_state = QuantumKeyState::None;
        return (0, None, Vec::new());
    }

    let private = true; // pq_compose_eligible already required this
    let directed = st.to_address.is_some();
    let recipient_addrs = st.compose_pq_recipient_addrs();
    let is_multi = recipient_addrs.len() >= 2;

    let key_state = if directed { QuantumKeyState::None } else { st.quantum_key_state() };
    st.view.compose.pq_key_state = key_state;

    // ---- ML-KEM availability ----
    let (mlkem_available, mlkem_level, mlkem_caption, multi_algs) = if directed && is_multi {
        // Multi-recipient (2026-09-06, plans/PLAN-graffito-multi-pq.md):
        // ALL-OR-NOTHING across every recipient — recomputed each refresh
        // (a handful of linear contact lookups, cheap enough to skip the
        // single-recipient cache's optimization).
        match st.resolve_pq_mlkem_eks(&recipient_addrs) {
            Ok(eks) => {
                let algs: Vec<app_core::notes_core::pq::MlKemAlg> =
                    eks.iter().map(|(alg, _)| *alg).collect();
                let caption = algs
                    .iter()
                    .map(|a| app_core::pqkeys::from_pq_alg(*a).name())
                    .collect::<Vec<_>>()
                    .join(" · ");
                // The combined-label call below only takes ONE level (it
                // names the mechanism, not every recipient's choice) — the
                // first recipient's is representative; `mlkem_caption`
                // above is what the user actually reads.
                let first_level = app_core::pqkeys::from_pq_alg(algs[0]);
                (true, Some(first_level), caption, algs)
            }
            Err(msg) => (false, None, msg, Vec::new()),
        }
    } else if directed {
        // Directed note: cached per resolved recipient address (unchanged).
        let addr = st.to_address.clone().unwrap_or_default();
        let recompute = st.pq_recipient_cache.as_ref().map(|(a, _)| a.as_str()) != Some(addr.as_str());
        if recompute {
            let net = st.network.as_str();
            let display = st
                .contacts
                .iter()
                .find(|c| c.address == addr && (c.network == net || c.network.is_empty()))
                .and_then(|c| c.mlkem_ek.as_deref())
                .map(app_core::pqkeys::contact_pq_display);
            st.pq_recipient_cache = Some((addr.clone(), display));
        }
        let resolved = st.pq_recipient_cache.as_ref().and_then(|(_, d)| d.as_ref());
        let (available, level, caption) = match resolved {
            Some(Ok((level, line))) => (true, Some(*level), line.clone()),
            Some(Err(e)) => (false, None, format!("couldn't read this contact's quantum key: {e}")),
            None => (false, None, "recipient has no quantum key — add one in Contacts".to_string()),
        };
        (available, level, caption, Vec::new())
    } else {
        // Self-note (plans/PLAN-graffito-self-pw.md): the ONLY eligible key is an
        // imported/randomly-generated quantum key living outside the seed
        // tree (`State.pq_imported`) — NEVER the notebook's seed-derived
        // receive key, which shares the same leaf secret as the enc key it
        // would be layered over and so buys nothing (notes-core's `pq.rs`
        // "Self-note pq layers" doc calls this out explicitly). No
        // recipient-keyed cache applies here.
        st.pq_recipient_cache = None;
        // Not in memory: the level is not known yet, so the cost below is
        // without the layer until Sign has read the key. The switch works, so
        // that the layer can be turned off.
        let level = st.keys.pq_imported.as_ref().map(|kp| app_core::pqkeys::from_pq_alg(kp.alg()));
        let caption = match key_state {
            // Off: losing the key does not lose this note, and Sign does not
            // read it. Lost keeps its own text, which names the way out.
            QuantumKeyState::Ready | QuantumKeyState::Saved | QuantumKeyState::Unread if st.pq_mlkem_user_off => {
                crate::copy::QUANTUM_KEY_NOT_USED
            }
            QuantumKeyState::Ready => crate::copy::QUANTUM_KEY_READY,
            QuantumKeyState::Saved => crate::copy::QUANTUM_KEY_SAVED,
            QuantumKeyState::Lost => crate::copy::QUANTUM_KEY_LOST,
            // The next Sign goes on without the layer, not only "tries again".
            QuantumKeyState::Unread if st.keys.pq_look.gone => crate::copy::QUANTUM_KEY_GONE,
            QuantumKeyState::Unread => crate::copy::QUANTUM_KEY_UNREAD_RETRY,
            QuantumKeyState::Checking if st.pq_mlkem_user_off && st.quantum_ask().is_none() => {
                crate::copy::QUANTUM_KEY_CHECKED_WHEN_ON
            }
            QuantumKeyState::Checking if st.pq_mlkem_user_off => crate::copy::QUANTUM_KEY_CHECKING,
            QuantumKeyState::Checking => crate::copy::QUANTUM_KEY_CHECKING_ON,
            QuantumKeyState::None => "add a quantum key first (Settings → Quantum keys) to add this layer",
        };
        let (available, caption) = (key_state != QuantumKeyState::None, caption.to_string());
        (available, level, caption, Vec::new())
    };
    st.view.compose.pq_mlkem_available = mlkem_available;
    st.view.compose.pq_mlkem_caption = mlkem_caption.into();
    // Hybrid by DEFAULT (2026-09-05): whenever a quantum key is available
    // for this note — the recipient published one, or this is a self-note
    // and the notebook has one — the ML-KEM layer starts ON. The classical
    // ECDH/seed key is the only quantum-weak primitive in a private note,
    // and having the key but not using it was the worst of both. A manual
    // switch-off, or the default "off", sticks (`pq_mlkem_user_off`): the
    // switch shows that and nothing else, whichever of them changed it.
    let mlkem_on = mlkem_available && !st.pq_mlkem_user_off;
    st.view.compose.pq_mlkem_enabled = mlkem_on;

    // ---- passphrase layer ----
    let passphrase_on = st.view.compose.pq_passphrase_enabled;
    let passphrase_text = zeroize::Zeroizing::new(st.view.compose.pq_passphrase_text.as_str().to_string());
    let (passphrase_bits, strength_line) = if passphrase_on {
        let strength = if st.pq_passphrase_verified {
            passphrase::check_generated()
        } else {
            passphrase::check(&passphrase_text)
        };
        // A typed phrase under ~45 estimated bits is called out as WEAK
        // outright (red, not amber): zxcvbn's ceiling for typed input is
        // ~64 bits, so 45 separates "thin but deliberate" multi-word
        // phrases from single words + trivial suffixes that any cracker
        // enumerates. The device app applies the same idea through its
        // simpler passphrase::typed_is_weak gate.
        let weak = !st.pq_passphrase_verified
            && !passphrase_text.is_empty()
            && strength.bits < 45.0;
        st.view.compose.pq_passphrase_weak = weak;
        let line = if st.pq_passphrase_verified {
            format!("{:.0}-bit generated phrase", strength.bits)
        } else if weak {
            format!(
                "weak (~{:.0} bits) — easily brute-forced; use Generate or add more words",
                strength.bits
            )
        } else if passphrase_text.trim().is_empty() {
            // Empty (or whitespace-only) field — zxcvbn's estimate isn't
            // meaningful yet, so there's no number to show at all.
            format!("Can't rate a typed phrase — Generate makes ~{:.0} bits", passphrase::GENERATED_BITS)
        } else {
            format!(
                "~{:.0} bits, estimated — Generate makes ~{:.0} bits",
                strength.bits,
                passphrase::GENERATED_BITS,
            )
        };
        (Some(strength.bits), line)
    } else {
        (None, String::new())
    };
    st.view.compose.pq_passphrase_verified = passphrase_on && st.pq_passphrase_verified;
    st.view.compose.pq_passphrase_strength_line = strength_line.into();
    st.view.compose.pq_pw_cost = st.pq_pw_cost.as_str().into();
    st.view.compose.pq_pw_cost_caption = pw_cost_caption(st.pq_pw_cost).into();

    // ---- combined label (Rust-computed, never reimplemented in slint) --
    let choice = SecurityChoice {
        private,
        directed,
        passphrase_bits,
        passphrase_verified: st.pq_passphrase_verified,
        mlkem: if mlkem_on { mlkem_level } else { None },
    };
    // `security_label` is total over `SecurityChoice` — the self-note
    // layered cases included (they used to be patched over the label right
    // here, and the patch went stale; the whole table is pinned in
    // app-core/tests/security_label_contract.rs). Nothing to override.
    let (quantum_resistant, label) = passphrase::describe(&choice);
    st.view.ui.pq_quantum_resistant = quantum_resistant;
    st.view.compose.pq_security_label = label.into();

    let flags = (if passphrase_on { FLAG_PW } else { 0 }) | (if mlkem_on && mlkem_level.is_some() { FLAG_MLKEM } else { 0 });
    let alg = if mlkem_on { mlkem_level.map(app_core::pqkeys::pq_alg) } else { None };
    let multi_algs = if mlkem_on { multi_algs } else { Vec::new() };
    (flags, alg, multi_algs)
}

/// Recompute the whole compose screen from state: coin list + selection,
/// spend total, live cost, change preview, change-address validation, and
/// the feasibility gate on the Sign button.
/// Apply a "Pay from" picker selection on compose (funding-unification
/// M3): "notebook" (today's path, default) or "spending" (the identity's
/// own BIP-84 wallet). External wallets go through [`activate_funding_wallet`]
/// instead (it sets `pay-from` to `"wallet:<id>"` itself, since picking one
/// also has to scan it). Kicks a background scan the first time "spending"
/// is chosen this session.
pub fn apply_pay_from(&mut self, kind: &str) {
    let st = self;
    match kind {
        "spending" => {
            st.view.ui.pay_from = "spending".into();
            st.view.compose.pay_from_label = "Spending wallet".into();
            st.view.ui.fund_external = false;
            st.view.ui.spend_from_wallet = true;
            if !st.spending_scanned {
                st.spending_refresh_async();
            }
        }
        _ => {
            st.view.ui.pay_from = "notebook".into();
            st.view.compose.pay_from_label = "Notebook".into();
            st.view.ui.fund_external = false;
            st.view.ui.spend_from_wallet = false;
        }
    }
    st.view.ui.pay_from_balance = st.balance_text_for(kind).into();
}

/// Coins remembered under `source` in the cross-wallet selection memory
/// (funding-unification UI rework) — source key convention: "notebook" |
/// "spending" | "wallet:<id>".
pub fn mixed_coins_for(&self, source: &str) -> Vec<(String, u32)> {
    let st = self;
    st.mixed_selected
        .iter()
        .filter(|(s, _, _)| s == source)
        .map(|(_, t, v)| (t.clone(), *v))
        .collect()
}

/// The coins chosen from external wallet `id`, in the order its panel lists
/// them. The one reading of that choice: the coin panel, the verdict
/// ([`Self::payfrom_state`]) and the built transaction all take it from here.
pub fn chosen_wallet_coins(&self, id: &str) -> Vec<FundingUtxo> {
    let chosen: std::collections::HashSet<(String, u32)> =
        self.mixed_coins_for(&format!("wallet:{id}")).into_iter().collect();
    let pool = if self.active_funding_id.as_deref() == Some(id) {
        Some(&self.funding_coins)
    } else {
        self.payfrom_wallet_coins.get(id)
    };
    pool.into_iter().flatten().filter(|c| chosen.contains(&(c.txid.clone(), c.vout))).cloned().collect()
}

/// What a note paid only by the active external wallet spends: exactly the
/// chosen coins, or why it cannot. Nothing chosen never means every coin.
pub fn external_pick(&self) -> Result<Vec<FundingUtxo>, &'static str> {
    let Some(id) = self.active_funding_id.as_deref() else { return Err(crate::copy::NO_COINS_SELECTED) };
    let chosen = self.mixed_coins_for(&format!("wallet:{id}")).len();
    let coins = self.chosen_wallet_coins(id);
    if coins.len() < chosen || (chosen == 0 && self.payfrom_pick_gone.as_deref() == Some(id)) {
        return Err(crate::copy::CHOSEN_COINS_GONE);
    }
    if coins.is_empty() {
        return Err(crate::copy::NO_COINS_SELECTED);
    }
    Ok(coins)
}

/// Replace `source`'s entries in the cross-wallet selection memory with
/// `coins` — keeps it in sync with the legacy single-source scratch state
/// (`selected_coins`) whenever the active source's selection changes.
pub fn mixed_sync_source(&mut self, source: &str, coins: &[(String, u32)]) {
    let st = self;
    st.mixed_selected.retain(|(s, _, _)| s != source);
    for (t, v) in coins {
        st.mixed_selected.push((source.to_string(), t.clone(), *v));
    }
}

/// Resolve the mixed-compose builder arguments from the live selection.
/// `Err` for coins of two external wallets, and for a change place that
/// [`Self::change_paid_by`] refuses.
pub fn mixed_compose_args(&self) -> Result<MixedComposeArgs, String> {
    let change = self.change_paid_by(MIX).map_err(|why| why.words(self.network))?;
    self.mixed_args_with_change(change.map(|r| r.spk))
}

/// [`Self::mixed_compose_args`] with the change already read, so that its `Err`
/// never is about the change.
fn mixed_args_with_change(&self, change_override: Option<Vec<u8>>) -> Result<MixedComposeArgs, String> {
    let st = self;
    // `funding` holds one wallet: the other's coins could not be spent.
    if st.two_external_wallets() {
        return Err(crate::copy::ONE_EXTERNAL_WALLET.into());
    }

    // Partition the cross-wallet selection into per-source coins.
    let notebook_sel = st.mixed_coins_for("notebook");
    let spending_sel = st.mixed_coins_for("spending");
    let wallet_key = st
        .mixed_selected
        .iter()
        .find_map(|(src, _, _)| src.strip_prefix("wallet:").map(|_| src.clone()));
    let wallet_sel = wallet_key.as_deref().map(|k| st.mixed_coins_for(k)).unwrap_or_default();

    let mut coins: Vec<app_core::mixed::MixedCoin> = Vec::new();
    if let Some(store) = st.store.as_ref() {
        for (txid, vout) in &notebook_sel {
            if let Some(u) =
                store.utxos.iter().find(|u| &u.txid == txid && u.vout == *vout && !u.pending_spend)
            {
                coins.push(app_core::mixed::MixedCoin {
                    source: app_core::mixed::CoinSource::Notebook,
                    txid: u.txid.clone(),
                    vout: u.vout,
                    value: u.value,
                    chain: 0,
                    index: 0,
                });
            }
        }
    }
    for (txid, vout) in &spending_sel {
        if let Some(c) = st.spending_coins.iter().find(|c| &c.txid == txid && c.vout == *vout) {
            coins.push(app_core::mixed::MixedCoin {
                source: app_core::mixed::CoinSource::Spending,
                txid: c.txid.clone(),
                vout: c.vout,
                value: c.value,
                chain: c.chain,
                index: c.index,
            });
        }
    }
    let mut wallets_map: HashMap<String, FundingSource> = HashMap::new();
    if let Some(wk) = wallet_key.as_deref() {
        if let (Some(id), Some(src)) = (wk.strip_prefix("wallet:"), st.funding.clone()) {
            for (txid, vout) in &wallet_sel {
                if let Some(c) = st.funding_coins.iter().find(|c| &c.txid == txid && c.vout == *vout) {
                    coins.push(app_core::mixed::MixedCoin {
                        source: app_core::mixed::CoinSource::Wallet(id.to_string()),
                        txid: c.txid.clone(),
                        vout: c.vout,
                        value: c.value,
                        chain: c.chain,
                        index: c.index,
                    });
                }
            }
            wallets_map.insert(id.to_string(), src);
        }
    }

    // Taproot CHANGE-chain coins (unit 5, see
    // `../plans/PLAN-graffito-app-taproot-change.md`): same account, chain 1
    // instead of the notebooks' chain 0 — `CoinSource::Change` carries the
    // chain-1 index (needed to derive the signing owner later); the
    // builder-side `change_spks` map is built here from the UNIQUE indexes
    // actually selected, from the wallet's public data,
    // mirroring `build_sweep_confirm`'s change-idents loop.
    let change_sel = st.mixed_coins_for("change");
    let mut change_spks: HashMap<u32, Vec<u8>> = HashMap::new();
    if !change_sel.is_empty() {
        // None for a network or account that is not the active one.
        if let Some(wallet) = st.wallet_public() {
            for (txid, vout) in &change_sel {
                if let Some(c) = st.change_coins.iter().find(|c| &c.txid == txid && c.vout == *vout) {
                    coins.push(app_core::mixed::MixedCoin {
                        source: app_core::mixed::CoinSource::Change,
                        txid: c.txid.clone(),
                        vout: c.vout,
                        value: c.value,
                        chain: 1,
                        index: c.index,
                    });
                    if let std::collections::hash_map::Entry::Vacant(e) = change_spks.entry(c.index) {
                        if let Ok(leaf) = wallet.change(c.index) {
                            e.insert(leaf.spk());
                        }
                    }
                }
            }
        }
    }

    // Change: an explicit "custom" pick (`change_override`) overrides.
    let choice = st.change_place();
    let change_default = match choice.as_str() {
        "spending" => app_core::mixed::ChangeDefault::Spending,
        c if c.starts_with("wallet:") => {
            app_core::mixed::ChangeDefault::Wallet(c.trim_start_matches("wallet:").to_string())
        }
        _ => app_core::mixed::ChangeDefault::Notebook,
    };
    let change_index = st.store.as_ref().map(|s| s.spending.next_change).unwrap_or(0);

    Ok(MixedComposeArgs { coins, wallets_map, change_spks, change_default, change_override, change_index })
}

/// Build a source's OWN coin list + "N coins selected · X sats" caption for
/// the Pay-from screen's independently-expandable sections (2026-07-18
/// rework: every expanded section now renders its own data, so opening one
/// wallet never hides another's — see `nb_expanded`/`sp_expanded`/
/// `payfrom_expanded_source`). Deliberately separate from the legacy
/// singular `spend-coins`/`spend-title` (untouched — still driven by
/// whichever source is `payfrom_active_source` and feeds the live fee/
/// change preview via `refresh_compose`'s three branches). Selection
/// membership is read from the cross-wallet memory (`mixed_selected`) —
/// read-only, never mutates it. An external wallet's coins come from
/// `funding_coins` when it's the currently-active one, else the display-
/// only peek cache (`payfrom_wallet_coins`) populated by
/// `payfrom_scan_wallet_for_display` — empty (not yet scanned) shows as a
/// zero-coin panel, never a stale/wrong wallet's coins.
///
/// Taproot CHANGE-chain coins (unit 5, see
/// `../plans/PLAN-graffito-app-taproot-change.md`): folded into the
/// `"notebook"` panel's row list — Sal's "one unified balance" rule, same
/// philosophy as the Coins screen (`update_wallet_coins`'s `notebook:
/// "change"` tag) — but their SELECTION membership is tracked under a
/// DISTINCT `"change"` key in `mixed_selected` (a change coin's signing
/// owner is per chain-1 INDEX, unlike the notebook's one fixed leaf, so
/// `mixed_compose_args` must be able to tell them apart), and each row
/// carries `tag: "change"` so `CoinListPanel` badges it.
pub fn payfrom_panel_coins(&self, source: &str) -> (Vec<crate::SpendCoin>, String) {
    let st = self;
    let net = st.network;
    let exb = st.explorer_base();
    let sel: std::collections::HashSet<(String, u32)> = st.mixed_coins_for(source).into_iter().collect();
    let row = |txid: &str, vout: u32, value: u64, confirmed: bool, selected: bool, tag: &str| crate::SpendCoin {
        outpoint: format!("{txid}:{vout}").into(),
        value: value.to_string().into(),
        confirmed,
        selected,
        txid_short: txid[..8.min(txid.len())].to_string().into(),
        explorer: explorer_tx_url(exb.as_deref(), net, txid).into(),
        tag: tag.into(),
    };
    let mut coins: Vec<crate::SpendCoin> = Vec::new();
    match source {
        "notebook" => {
            if let Some(store) = st.store.as_ref() {
                let mut spendable: Vec<&app_core::store::LedgerUtxo> =
                    store.utxos.iter().filter(|u| !u.pending_spend).collect();
                spendable.sort_by_key(|a| a.value);
                for u in spendable {
                    let selected = sel.contains(&(u.txid.clone(), u.vout));
                    coins.push(row(&u.txid, u.vout, u.value, u.height.is_some(), selected, ""));
                }
            }
            // Fold in taproot CHANGE-chain coins (unit 5): SAME account,
            // chain 1 — tagged into the SAME panel per Sal's "one unified
            // balance" rule, but their selection lives under the DISTINCT
            // "change" key (see this function's doc comment above).
            let chg_sel: std::collections::HashSet<(String, u32)> =
                st.mixed_coins_for("change").into_iter().collect();
            let mut change_sorted: Vec<&ChangeCoin> = st.change_coins.iter().collect();
            change_sorted.sort_by_key(|a| a.value);
            for c in change_sorted {
                let selected = chg_sel.contains(&(c.txid.clone(), c.vout));
                coins.push(row(&c.txid, c.vout, c.value, c.confirmed, selected, "change"));
            }
        }
        "spending" => {
            for c in &st.spending_coins {
                let selected = sel.contains(&(c.txid.clone(), c.vout));
                coins.push(row(&c.txid, c.vout, c.value, c.confirmed, selected, ""));
            }
        }
        _ => {
            if let Some(id) = source.strip_prefix("wallet:") {
                let cached: Vec<FundingUtxo> = if st.active_funding_id.as_deref() == Some(id) {
                    st.funding_coins.clone()
                } else {
                    st.payfrom_wallet_coins.get(id).cloned().unwrap_or_default()
                };
                for c in &cached {
                    let selected = sel.contains(&(c.txid.clone(), c.vout));
                    coins.push(row(&c.txid, c.vout, c.value, c.confirmed, selected, ""));
                }
            }
        }
    }
    let sel_count = coins.iter().filter(|c| c.selected).count();
    let sel_total: u64 =
        coins.iter().filter(|c| c.selected).filter_map(|c| c.value.parse::<u64>().ok()).sum();
    let plural = if sel_count == 1 { "" } else { "s" };
    let title = format!("{sel_count} coin{plural} selected · {} sats", commas(sel_total));
    (coins, title)
}

/// Refresh the Pay-from screen's per-section coin lists — Notebook and
/// Spending only (external wallets are handled per-row inside
/// `refresh_funding_list`, since they're a dynamic list). Pure read +
/// render, called after every state change that could affect what an
/// expanded section shows (open, header-tap expand, a coin toggle, a
/// landed scan) — cheap (bounded by UTXO count), never touches selection.
pub fn update_payfrom_panels(&mut self) {
    let st = self;
    let (nb_coins, nb_title) = st.payfrom_panel_coins("notebook");
    st.view.pay_from.nb_panel_coins = nb_coins;
    st.view.pay_from.nb_panel_title = nb_title.into();
    let (sp_coins, sp_title) = st.payfrom_panel_coins("spending");
    st.view.pay_from.sp_panel_coins = sp_coins;
    st.view.pay_from.sp_panel_title = sp_title.into();
}

/// Scan a saved wallet PURELY to populate its Pay-from screen coin list
/// (independent-expand rework, 2026-07-18) — the header-tap counterpart to
/// `activate_funding_wallet` that never makes the wallet the active/primary
/// funding source and never defaults its selection to "every coin" (that
/// default-to-all-on-expand was Sal's iPhone complaint #3). Only an actual
/// coin tap (`on_toggle_coin`, via `promote_wallet_active`) or a remembered
/// selection from earlier this session puts anything in `mixed_selected`.
/// A no-op once this wallet is either the live active one or already
/// peek-cached — re-expanding just shows what's already there.
pub fn payfrom_scan_wallet_for_display(&mut self, id: &str) {
    if self.active_funding_id.as_deref() == Some(id) || self.payfrom_wallet_coins.contains_key(id) {
        return;
    }
    self.start_payfrom_scan(id);
}

/// The scan behind an external wallet's panel in Pay from: the first look
/// ([`Self::payfrom_scan_wallet_for_display`]) and the rescan the user asks for
/// (`PayFromAction::RescanWallet`). One at a time: a second ask for the wallet
/// being scanned is ignored, another wallet takes over.
pub fn start_payfrom_scan(&mut self, id: &str) {
    let st = self;
    let net = st.network;
    let Some(idx) = st.funding_wallets.iter().position(|fw| fw.id == id) else { return };
    let descriptor = st.funding_wallets[idx].descriptor.clone();
    let src = match FundingSource::parse(&descriptor, net) {
        Ok(src) => src,
        Err(e) => {
            st.view.ui.status = format!("{e}").into();
            return;
        }
    };
    let Some(base) = st.base_url() else {
        st.view.ui.status = "no Bitcoin node — set one in Settings".into();
        return;
    };
    // A second header tap on the wallet already scanning is ignored.
    if st.payfrom_scan.as_ref().map(|a| a.id.as_str()) == Some(id) {
        return;
    }
    st.view.ui.status = "scanning funding wallet…".into();
    let creds = st.core_rpc_creds_for(&base, net);
    st.payfrom_scan_gen += 1;
    let gen = st.payfrom_scan_gen;
    let origin = st.view.ui.screen;
    st.payfrom_scan = Some(FundingActivation { gen, id: id.to_string(), origin });
    st.refresh_funding_list();
    let poster = st.poster.clone();
    let id_owned = id.to_string();
    // Never block the shell thread on the scan: worker + `post` back, the
    // same shape as `activate_funding_wallet`.
    std::thread::spawn(move || {
        let _net_guard = NetOpGuard::new(poster.clone());
        let result = open_client(&base, net, creds)
            .and_then(|client| client.scan_funding(&src, 20))
            .map_err(|e| format!("{e}"));
        post(&poster, move |st| {
            // An answer about another network or from another node says nothing here.
            if st.network != net || st.base_url().as_deref() != Some(base.as_str()) {
                st.drop_payfrom_scan(gen);
            } else {
                st.apply_payfrom_wallet_scan(gen, id_owned, result);
            }
        });
    });
}

/// End scan `gen` without using its answer.
fn drop_payfrom_scan(&mut self, gen: u64) {
    if self.payfrom_scan.as_ref().map(|a| a.gen) != Some(gen) {
        return;
    }
    println!("cb: payfrom wallet scan stale-drop");
    self.payfrom_scan = None;
    self.view.ui.status = "".into();
    self.refresh_funding_list();
}

/// Put a scan's coins where wallet `id`'s panel reads them, and take the chosen
/// coins that are gone out of the selection. The active wallet's coins and
/// change index are also what the next build and Review's change label read, so
/// they move only while the user is choosing (Pay from, Compose, Change) and no
/// build or send runs: a transaction already built or on Review keeps what it was
/// built from.
fn take_payfrom_coins(&mut self, id: &str, scan: app_core::funding::FundingScan) {
    let choosing = matches!(self.view.ui.screen, Route::PayFrom | Route::Compose | Route::Change)
        && !self.compose_busy
        && !self.wallet_tx_busy;
    let active = self.active_funding_id.as_deref() == Some(id);
    if !choosing && (active || self.payfrom_wallet_coins.contains_key(id)) {
        println!("cb: payfrom wallet scan coins kept");
        return;
    }
    let source = format!("wallet:{id}");
    let chosen = self.mixed_coins_for(&source);
    let left: Vec<(String, u32)> =
        chosen.iter().filter(|(t, v)| scan.utxos.iter().any(|c| &c.txid == t && c.vout == *v)).cloned().collect();
    if left.len() < chosen.len() {
        println!("cb: payfrom wallet scan chosen-gone={}", chosen.len() - left.len());
        self.mixed_sync_source(&source, &left);
        if self.payfrom_active_source == source {
            self.selected_coins = left.clone();
        }
        if active && left.is_empty() {
            self.payfrom_pick_gone = Some(id.to_string());
        }
    }
    if active {
        self.funding_coins = scan.utxos;
        self.funding_change_index = scan.next_change_index;
    } else {
        self.payfrom_wallet_coins.insert(id.to_string(), scan.utxos);
    }
    if active || !chosen.is_empty() {
        self.refresh_compose();
    }
}

/// Apply a finished [`Self::start_payfrom_scan`]. A stale generation is
/// dropped; a result that lands after the user left the Pay-from screen never
/// navigates or changes the active funding source, and a failed one keeps the
/// coins the panel had.
pub fn apply_payfrom_wallet_scan(&mut self, gen: u64, id: String, result: Result<app_core::funding::FundingScan, String>) {
    let st = self;
    if st.payfrom_scan.as_ref().map(|a| a.gen) != Some(gen) {
        println!("cb: payfrom wallet scan stale-drop");
        return;
    }
    let origin = st.payfrom_scan.take().map(|a| a.origin);
    let still_here = origin == Some(st.view.ui.screen);
    let Some(idx) = st.funding_wallets.iter().position(|fw| fw.id == id) else {
        st.view.ui.status = "".into();
        return;
    };
    match result {
        Ok(scan) => {
            st.funding_wallets[idx].balance = scan.utxos.iter().map(|c| c.value).sum();
            st.funding_wallets[idx].coins = scan.utxos.len();
            st.funding_wallets[idx].scanned = true;
            st.funding_wallets[idx].next_change_index = scan.next_change_index;
            st.save_funding_wallets();
            let empty = scan.utxos.is_empty();
            st.take_payfrom_coins(&id, scan);
            st.view.ui.status = if empty && still_here { "wallet has no spendable coins yet".to_string() } else { String::new() }.into();
        }
        Err(e) => {
            println!("cb: payfrom wallet scan err={e}");
            st.view.ui.status = if still_here { format!("scan failed: {}", st.request_failed(&e)) } else { String::new() }.into();
        }
    }
    st.update_payfrom_panels();
    st.refresh_funding_list();
}

/// Make a wallet the compose engine's active/primary pay-from source —
/// counterpart to `apply_pay_from`'s notebook/spending cases, called from
/// `on_toggle_coin` right after a coin tap (never from a mere expand).
/// Promotes the display-only peek cache (`payfrom_wallet_coins`) into the
/// SINGLE live `funding_coins`/`funding`/`active_funding_id` the rest of
/// the external-funding plumbing reads, unless this wallet is already the
/// live one (then its current scan is left untouched — never reverted to a
/// possibly-stale peek snapshot). Never auto-selects coins: by the time
/// this runs, the caller has already synced the just-toggled selection into
/// `mixed_selected`.
pub fn promote_wallet_active(&mut self, id: &str) {
    let st = self;
    let net = st.network;
    let Some(idx) = st.funding_wallets.iter().position(|fw| fw.id == id) else { return };
    if st.active_funding_id.as_deref() != Some(id) {
        let descriptor = st.funding_wallets[idx].descriptor.clone();
        let src = match FundingSource::parse(&descriptor, net) {
            Ok(src) => src,
            Err(e) => {
                st.view.ui.status = format!("{e}").into();
                return;
            }
        };
        // The other wallet's coins stay known: some of them may still be chosen.
        if let (Some(old), false) = (st.active_funding_id.clone(), st.funding_coins.is_empty()) {
            st.payfrom_wallet_coins.insert(old, std::mem::take(&mut st.funding_coins));
        }
        st.funding_coins = st.payfrom_wallet_coins.get(id).cloned().unwrap_or_default();
        st.funding_change_index = st.funding_wallets[idx].next_change_index;
        st.funding = Some(src);
        st.active_funding_id = Some(id.to_string());
    }
    let label = st.funding_wallets[idx].label.clone();
    let balance = st.funding_wallets[idx].balance;
    st.view.ui.fund_external = true;
    st.view.ui.spend_from_wallet = false;
    st.view.ui.pay_from = format!("wallet:{id}").into();
    st.view.compose.pay_from_label = label.clone().into();
    st.view.ui.pay_from_balance = format!("{} sats", commas(balance)).into();
    println!("cb: pay-from wallet:{label}");
}

/// Note how a scan of the open notebook's own coins ended. `stats` are the
/// totals the same scan read for its address, if it got them.
pub fn mark_notebook_coins(&mut self, good: bool, stats: Option<&AddrStats>) {
    let open = self.ident.as_ref().map(|i| (self.network, i.address.clone()));
    self.coins_known.notebook = open.filter(|_| good);
    self.coins_known.notebook_unused = good
        && stats.is_some_and(|s| {
            [s.chain_tx_count, s.chain_funded, s.chain_spent, s.mempool_tx_count, s.mempool_funded, s.mempool_spent]
                .iter()
                .all(|n| *n == 0)
        });
}

/// Whether it is known that no source of Pay from can pay for a note: the same
/// sources as [`Self::payfrom_state`], asked for any coin instead of the chosen
/// ones. A coin locked by a transaction on its way still counts, because that
/// money is not gone for sure. External wallets are scanned only when the user
/// asks, so their last answer counts, as in the Pay-from rows; one never
/// scanned is unknown. No network, no keys.
pub fn nothing_can_pay(&self) -> bool {
    let (Some(ident), Some(store)) = (&self.ident, &self.store) else { return false };
    let known = &self.coins_known;
    let notebook = known.notebook.as_ref().is_some_and(|(n, a)| *n == self.network && *a == ident.address)
        && store.utxos.is_empty();
    // A single-key wallet has no change chain to scan.
    let has_change_chain = self.wallet_public.as_ref().is_none_or(|w| w.change_source().is_some());
    // The change chain is scanned only on request. Change comes from notes the
    // notebooks wrote, so a wallet whose only notebook was never used has none.
    // With a second notebook the open one says nothing about it.
    let one_notebook = self.notebooks.as_ref().is_some_and(|ix| ix.books(self.account).len() == 1);
    let never_used = notebook && known.notebook_unused && one_notebook;
    let change = self.change_coins.is_empty() && (known.change || !has_change_chain || never_used);
    let spending =
        !(self.spending_capable && store.spending.enabled) || (known.spending && self.spending_coins.is_empty());
    let external = self.funding_wallets.iter().all(|fw| fw.scanned && fw.coins == 0)
        && self.funding_coins.is_empty()
        && self.payfrom_wallet_coins.values().all(Vec::is_empty);
    notebook && change && spending && external
}

/// Repaint `HomeView.needs_funding`. Called wherever a coin list is repainted.
pub fn update_needs_funding(&mut self) {
    self.view.home.needs_funding = self.nothing_can_pay();
}

pub fn payfrom_state(&self) -> PayfromState {
    let st = self;
    let net = st.network;

    // ---- partition the TRUE cross-wallet selection — never the legacy
    // single-source `selected_coins` scratch, which only ever mirrors
    // whichever source is `payfrom_active_source`. ----
    let nb_sel = st.mixed_coins_for("notebook");
    let nb_total: u64 = st
        .store
        .as_ref()
        .map(|store| {
            nb_sel
                .iter()
                .filter_map(|(t, v)| store.utxos.iter().find(|u| &u.txid == t && u.vout == *v).map(|u| u.value))
                .sum()
        })
        .unwrap_or(0);
    let sp_sel = st.mixed_coins_for("spending");
    let sp_total: u64 = sp_sel
        .iter()
        .filter_map(|(t, v)| st.spending_coins.iter().find(|c| &c.txid == t && c.vout == *v).map(|c| c.value))
        .sum();
    // Taproot CHANGE-chain coins (unit 5, see
    // `../plans/PLAN-graffito-app-taproot-change.md`): tracked under their own
    // "change" key in `mixed_selected` (see `payfrom_panel_coins`'s doc),
    // even though their rows render inside the "Notebook" panel.
    let chg_sel = st.mixed_coins_for("change");
    let chg_total: u64 = chg_sel
        .iter()
        .filter_map(|(t, v)| st.change_coins.iter().find(|c| &c.txid == t && c.vout == *v).map(|c| c.value))
        .sum();
    let mut wallet_sources: Vec<String> = st
        .mixed_selected
        .iter()
        .filter(|(s, _, _)| s.starts_with("wallet:"))
        .map(|(s, _, _)| s.clone())
        .collect();
    wallet_sources.sort();
    wallet_sources.dedup();
    let ext_total: u64 = wallet_sources
        .iter()
        .flat_map(|src| st.chosen_wallet_coins(src.strip_prefix("wallet:").unwrap_or("")))
        .map(|c| c.value)
        .sum();

    let selected = nb_total + sp_total + ext_total + chg_total;
    // A change coin is always this identity's OWN coin — never a distinct
    // "group" the way an external wallet is — but it DOES need the mixed
    // builder (no single-source Sign button covers it), so it still counts
    // toward the group tally that decides whether a single-source branch
    // below applies (taproot-change unit 5).
    let groups =
        [nb_total > 0, sp_total > 0, ext_total > 0, chg_total > 0].into_iter().filter(|b| *b).count();

    // ---- shared compose context ----
    let text = st.view.compose.compose_text.to_string();
    let text_for_est: String = if text.is_empty() { "x".to_string() } else { text.clone() };
    let private = st.view.compose.compose_private;
    let rate: f64 = st.view.compose.rate_text.trim().parse().unwrap_or(1.0);
    let recipient = st.to_address.as_deref().and_then(|a| Recipient::parse(net, a).ok());
    let gift = if recipient.is_some() {
        st.view.compose.gift_sats.trim().parse::<u64>().unwrap_or(DUST_SATS).max(DUST_SATS)
    } else {
        0
    };
    // Multi-recipient: every chip's spk length (uniform gift each) — empty
    // when self-note, one entry for an ordinary directed note (unchanged
    // estimate via `compose_est`'s delegation), 2+ for a real multi note.
    let recipient_spk_lens: Vec<usize> = match recipient.as_ref() {
        Some(r) => {
            let mut v = vec![r.spk.len()];
            v.extend(st.to_addresses_extra.iter().filter_map(|a| Recipient::parse(net, a).ok()).map(|x| x.spk.len()));
            v
        }
        None => Vec::new(),
    };
    // `gift` is already 0 for a self-note, so this is 0 there regardless
    // of the `.max(1)` below (empty `recipient_spk_lens`).
    let total_sent = gift * recipient_spk_lens.len().max(1) as u64;
    // A refused change place is not about the coins, which is what `enough` says
    // to a front end ("not enough funds"): Sign and the Change section say it.
    let custom_change_spk_len = st.custom_change().ok().flatten().map(|r| r.spk.len());

    // Fee estimate for a "funded" shape (spending / mixed): reuses the real
    // sealer (`sealed_note_payloads`, the same primitive `build_funding_psbt_amount`/
    // `assemble_mixed_note_psbt` call internally) for accurate payload sizes,
    // then `estimate_funded_fee`/`estimate_funded_fee_no_change` for the
    // weight/fee math — WITHOUT their insufficiency gate, so a number
    // always comes back. Returns (fee_with_change, fee_no_change): the pair
    // `app_core::mixed::predict_fold` needs to tell whether THIS selection
    // would fold a sub-dust leftover into the fee (honest-fee-label,
    // 2026-07-18). `dust_to_self` mirrors `assemble_mixed_note_psbt`'s own
    // input-anchored skip (2026-07-18 dust-skip rework): callers pass
    // `false` when the selection includes a notebook coin, so the preview
    // stays byte-exact with the real build either way.
    let funded_fee_pair = |input_weights: &[bitcoin::transaction::InputWeightPrediction], change_spk_len: usize, dust_to_self: bool| -> Option<(u64, u64)> {
        let identity = st.ident.as_ref().and_then(|i| i.full())?.clone_fields();
        let chunk = st.store.as_ref().map(|s| s.chunk_size).unwrap_or(DEFAULT_CHUNK);
        // Multi-recipient: `recipient_spk_lens` (computed above) already
        // carries every chip's spk length — go through the multi sealer
        // when there are 2+ distinct recipients so the payload/chunk count
        // this estimate uses matches what the real multi build would emit
        // (a FLAG_MULTI body is a different size than a single-recipient
        // one for the same text).
        let payloads = if recipient_spk_lens.len() >= 2 {
            let extra_recipients: Vec<&str> = st.to_addresses_extra.iter().map(String::as_str).collect();
            let recipients =
                app_core::compose::parse_dedupe_recipients(net, st.to_address.as_deref(), &extra_recipients).ok()?;
            let content_key = [0u8; 32]; // preview only — lengths don't depend on the seal
            app_core::notes_core::bundle::sealed_note_payloads_multi(
                &identity, &text_for_est, private, &recipients, [0u8; 36], content_key, chunk,
            )
            .ok()?
            .0
        } else {
            app_core::notes_core::bundle::sealed_note_payloads(
                &identity, &text_for_est, private, recipient.as_ref(), [0u8; 36], chunk,
            )
            .ok()?
            .0
        };
        let fee_wc = app_core::mixed::estimate_funded_fee_multi(input_weights, &payloads, &recipient_spk_lens, change_spk_len, dust_to_self, rate);
        let fee_nc = app_core::mixed::estimate_funded_fee_no_change_multi(input_weights, &payloads, &recipient_spk_lens, dust_to_self, rate);
        Some((fee_wc, fee_nc))
    };

    let (required, required_line, source_label): (Option<u64>, String, String);
    let shape: PayfromShape;
    if groups == 0 {
        // Nothing selected in ANY source — estimate the minimal 1-input
        // self-funded shape (what auto-suggest will land on): never leave
        // the line blank just because the user hasn't picked a coin yet.
        // No fold prediction here — there's no real selection yet to fold
        // FROM (`in_value` would be 0), so this stays the plain estimate.
        let change_len = custom_change_spk_len.or(Some(34));
        let fee = st
            .store
            .as_ref()
            .and_then(|store| compose_est(store, text_for_est.len(), private, 1, &recipient_spk_lens, change_len).ok())
            .map(|(_, vsize)| (vsize as f64 * rate).ceil().max(0.0) as u64);
        required = fee.map(|f| f + total_sent);
        source_label = if st.payfrom_active_source == "spending" { "Spending wallet".to_string() } else { "Notebook".to_string() };
        required_line = required.map(|r| format!("~{} sats", commas(r))).unwrap_or_else(|| "~0 sats".to_string());
        shape = PayfromShape::Empty;
    } else if nb_total > 0 && groups == 1 {
        // Notebook-only — same self-funded estimator the plain compose path
        // already uses (no dust-to-self: change naturally returns to the
        // notebook, which already keeps the note discoverable). Sub-dust
        // fold prediction (honest-fee-label, 2026-07-18): `required` stays
        // the NOMINAL fee (what the no-change shape actually needs), and
        // the line notes the folded leftover separately so it never reads
        // as an inflated/expensive fee.
        let change_len = custom_change_spk_len.unwrap_or(34);
        let vsize = st
            .store
            .as_ref()
            .and_then(|store| {
                compose_est(store, text_for_est.len(), private, nb_sel.len().max(1), &recipient_spk_lens, Some(change_len)).ok()
            })
            .map(|(_, vsize)| vsize);
        let fee_wc = vsize.map(|v| (v as f64 * rate).ceil().max(0.0) as u64);
        let fold = vsize.and_then(|v| app_core::mixed::predict_notebook_fold(nb_total, total_sent, v, change_len, rate));
        let nominal = fold.map(|(n, _)| n).or(fee_wc);
        required = nominal.map(|f| f + total_sent);
        source_label = "Notebook".to_string();
        required_line = fold_required_line(required, fold);
        shape = PayfromShape::Notebook;
    } else if sp_total > 0 && groups == 1 {
        // Spending-only — same funded shape `spending_compose_ui` builds for
        // real (dust-to-self ALWAYS), just never gated on affordability.
        // Same fold treatment as the notebook branch above, via the funded
        // (with-change/no-change) estimator pair.
        let weights: Vec<_> = std::iter::repeat_n(
            bitcoin::transaction::InputWeightPrediction::P2WPKH_MAX,
            sp_sel.len().max(1),
        )
        .collect();
        let change_len = custom_change_spk_len.unwrap_or(22); // BIP84 p2wpkh spk is always 22 bytes
        // Spending-only can never include a notebook coin (groups == 1,
        // nb_total == 0 by this branch's own guard) — dust-to-self always
        // rides, same as `assemble_funded_note_psbt`'s unconditional rule.
        let fees = funded_fee_pair(&weights, change_len, true);
        // `total_sent` (not `gift`) is the fixed non-fee output total when
        // 2+ recipients are chipped in — uniform gift × N (Sal, 2026-07-19).
        let fixed_out = total_sent + DUST_SATS; // recipients + the ALWAYS dust-to-self output
        let fold = fees.and_then(|(fee_wc, fee_nc)| app_core::mixed::predict_fold(sp_total, fixed_out, fee_wc, fee_nc, false));
        let nominal = fold.map(|(n, _)| n).or_else(|| fees.map(|(wc, _)| wc));
        required = nominal.map(|f| f + total_sent + DUST_SATS);
        source_label = "Spending wallet".to_string();
        required_line = fold_required_line(required, fold);
        shape = PayfromShape::Spending;
    } else if ext_total > 0 && groups == 1 {
        // External-only: the price of the transaction `on_fund_build` makes.
        // Guarded on `ext_total > 0` (taproot-change unit 5): a change-ONLY
        // selection is ALSO `groups == 1` (its own single group) but has no
        // wallet source at all — it must fall through to the Mixed branch
        // below, the only builder that knows `CoinSource::Change`.
        let id = wallet_sources.first().and_then(|s| s.strip_prefix("wallet:"));
        let label = id
            .and_then(|id| st.funding_wallets.iter().find(|fw| fw.id == id))
            .map(|fw| fw.label.clone())
            .unwrap_or_else(|| "External wallet".to_string());
        let many = wallet_sources.len() > 1;
        let coins = id.map(|id| st.chosen_wallet_coins(id).len()).unwrap_or(0);
        let cost = if many { None } else { st.external_cost(coins, ext_total) };
        required = cost.as_ref().map(|c| c.needed);
        required_line = match &cost {
            Some(c) => fold_required_line(required, (c.folded > 0 && ext_total >= c.needed).then_some((c.fee, c.folded))),
            None if many => "one external wallet".to_string(),
            None => format!("funded by {label}"),
        };
        source_label = if many { format!("{} external wallets", wallet_sources.len()) } else { label };
        shape = PayfromShape::External(wallet_sources.first().cloned().unwrap_or_default());
    } else {
        // Mixed: 2+ source groups in ONE tx — the real mixed builder
        // (`assemble_mixed_note_psbt`) is the only correct sizer for this
        // shape (per-source input weights + the funded output shape), reused
        // here via `estimate_funded_fee` (same weights/outputs, no
        // insufficiency gate).
        let mut weights: Vec<bitcoin::transaction::InputWeightPrediction> = Vec::new();
        weights.extend(std::iter::repeat_n(bitcoin::transaction::InputWeightPrediction::P2TR_KEY_DEFAULT_SIGHASH, nb_sel.len()));
        weights.extend(std::iter::repeat_n(bitcoin::transaction::InputWeightPrediction::P2WPKH_MAX, sp_sel.len()));
        // Taproot CHANGE-chain coins (unit 5) are P2TR key-path, same
        // weight as a notebook coin.
        weights.extend(std::iter::repeat_n(bitcoin::transaction::InputWeightPrediction::P2TR_KEY_DEFAULT_SIGHASH, chg_sel.len()));
        for src in &wallet_sources {
            let id = src.strip_prefix("wallet:").unwrap_or("");
            let taproot = st.funding_wallets.iter().find(|fw| fw.id == id).map(|fw| fw.kind == "taproot").unwrap_or(true);
            let iw = if taproot {
                bitcoin::transaction::InputWeightPrediction::P2TR_KEY_DEFAULT_SIGHASH
            } else {
                bitcoin::transaction::InputWeightPrediction::P2WPKH_MAX
            };
            weights.extend(std::iter::repeat_n(iw, st.mixed_coins_for(src).len()));
        }
        let spending_enabled = st.spending_capable && st.store.as_ref().map(|s| s.spending.enabled).unwrap_or(false);
        // `chg_total == 0` (taproot-change unit 5): a change coin is this
        // identity's OWN coin, so its presence disqualifies the "only an
        // external wallet participates" default just like a notebook coin
        // would — `resolve_change_default` then falls back to Notebook.
        let single_external = if wallet_sources.len() == 1 && nb_total == 0 && sp_total == 0 && chg_total == 0 {
            wallet_sources.first().and_then(|s| s.strip_prefix("wallet:"))
        } else {
            None
        };
        let default_change =
            app_core::mixed::resolve_change_default(spending_enabled, sp_total > 0, single_external);
        let change_len = custom_change_spk_len.unwrap_or(match &default_change {
            app_core::mixed::ChangeDefault::Spending => 22,
            app_core::mixed::ChangeDefault::Notebook => 34,
            app_core::mixed::ChangeDefault::Wallet(id) => st
                .funding_wallets
                .iter()
                .find(|fw| &fw.id == id)
                .map(|fw| if fw.kind == "taproot" { 34 } else { 22 })
                .unwrap_or(34),
        });
        // Input-anchored skip (2026-07-18 dust-skip rework; extended to
        // Change by taproot-change unit 5): a notebook OR change-chain coin
        // in this mixed selection means the tx is already input-anchored —
        // both are this identity's own coin — `assemble_mixed_note_psbt`
        // omits dust-to-self, so the preview must too, or the
        // Required/Leftover figures drift from the real build's fee.
        let has_self_input = nb_total > 0 || chg_total > 0;
        let dust_sats = if has_self_input { 0 } else { DUST_SATS };
        let fees = funded_fee_pair(&weights, change_len, !has_self_input);
        // `total_sent` (not `gift`) is the fixed non-fee output total when
        // 2+ recipients are chipped in — uniform gift × N (Sal, 2026-07-19).
        let fixed_out = total_sent + dust_sats; // recipients (if any) + dust-to-self, when present
        let fold = fees.and_then(|(fee_wc, fee_nc)| app_core::mixed::predict_fold(selected, fixed_out, fee_wc, fee_nc, false));
        let nominal = fold.map(|(n, _)| n).or_else(|| fees.map(|(wc, _)| wc));
        required = nominal.map(|f| f + total_sent + dust_sats);
        // A notebook and/or change-chain-only mix is still ONE wallet (two
        // chains of the same account, taproot-change unit 5) — "N wallets"
        // only describes a genuine cross-wallet mix (spending and/or an
        // external wallet participating).
        source_label =
            if sp_total == 0 && ext_total == 0 { "Notebook".to_string() } else { format!("{groups} wallets") };
        required_line = fold_required_line(required, fold);
        shape = PayfromShape::Mixed;
    }

    // One wallet signs one file. An external-only choice without a price (its
    // wallet is not loaded) pays for nothing; without text there is no note.
    let enough = !st.two_external_wallets()
        && required.is_some_and(|r| selected >= r)
        && !(matches!(shape, PayfromShape::External(_)) && text.is_empty());

    PayfromState { required, required_line, selected, enough, source_label, shape }
}

/// Recompute the mixed-source bookkeeping after `refresh_compose`'s active-
/// source branch runs: mirror its (possibly just auto-suggested) selection
/// into the cross-wallet memory, flag the linkage hint when the total
/// selection spans more than one wallet, and resolve the Change screen's
/// current destination label. Also the ONE place [`payfrom_state`] is
/// computed and fanned out to every consumer (summary card, insufficiency
/// message, compose row, Sign gate) — see its doc comment for why this
/// replaced each branch setting `spend_enough`/`payfrom_required_line`
/// independently (Sal's iPhone bug cluster, 2026-07-18).
pub fn sync_and_finalize_payfrom(&mut self) {
    let st = self;
    // Mirror the active source's scratch selection into the cross-wallet
    // memory — ONLY for notebook/spending, the two sources whose compose
    // branches actually maintain `selected_coins`. External wallets keep
    // their entries via `on_toggle_coin` + `choose_used_wallet_coins`'s
    // default-all seeding; mirroring the (necessarily stale) scratch under
    // a "wallet:<id>" key would clobber the wallet's real selection with
    // another source's coin list (a latent 3f29024 hazard, closed in the
    // TestFlight-13 dispatch fix, 2026-07-18).
    let active = st.payfrom_active_source.clone();
    if active == "notebook" || active == "spending" {
        let coins = st.selected_coins.clone();
        st.mixed_sync_source(&active, &coins);
    }

    let pf = st.payfrom_state();
    // The note-size ceiling (`compose_oversize`, set by the notebook
    // branch's `fit_check`) is a hard broadcast-legality gate independent of
    // fund sufficiency — AND it in here rather than duplicating it into
    // every branch's own `enough` computation.
    let enough = pf.enough && !st.compose_oversize;
    st.view.ui.spend_enough = enough;
    // A wallet with its own keys signs a mix with one external wallet, so there
    // only the price counts; a watch-only one never does. `Mixed` counts only
    // coins that still exist, of every source whichever is active, and a change
    // coin alone is one too. The other refusals of `external_problem` (layers,
    // change place) come at Sign and leave `enough` alone.
    st.view.compose.coins_refused = !enough
        && (st.two_external_wallets()
            || (pf.shape == PayfromShape::Mixed && st.ident.as_ref().and_then(|i| i.full()).is_none()));
    // What the selection lacks for this note: only a sats comparison can say (an external-only
    // selection has no up-front cost), and only while it really falls short.
    st.view.compose.shortfall_sats = shortfall_text(pf.required, pf.selected, pf.enough);
    if !st.compose_oversize {
        st.view.compose.oversize_offer_bump = false;
        st.view.compose.oversize_over_chars = String::new();
    }
    st.view.pay_from.payfrom_required_line = pf.required_line.into();
    st.view.ui.payfrom_selected_line = format!("{} sats", commas(pf.selected)).into();
    st.view.compose.payfrom_source_label = pf.source_label.clone().into();
    // The linkage hint doubles as the Sign-button dispatch selector for the
    // mixed path — derived from the verdict's shape, same source of truth
    // as everything else here.
    st.view.ui.mixed_linkage_hint = pf.shape == PayfromShape::Mixed;
    println!(
        "cb: payfrom state src={} required={} selected={} enough={}",
        pf.source_label,
        pf.required.map(|r| r.to_string()).unwrap_or_else(|| "?".to_string()),
        pf.selected,
        if enough { 1 } else { 0 },
    );

    // ---- Dispatch alignment (Sal's TestFlight-build-13 follow-up,
    // 2026-07-18): the Sign button in app.slint picks its send callback
    // from `mixed-linkage-hint` + `pay-from`/`fund-external`/
    // `spend-from-wallet`, which until now were LAST-TAPPED state — e.g.
    // deselecting the spending wallet's final coin (a tap ON the spending
    // source) left `pay-from` = "spending" while the actual selection was
    // notebook-only, so Sign invoked the spending branch, which bailed red
    // "no coins selected" despite a green globally-sufficient verdict.
    // Whenever the verdict's shape names ONE source, force the dispatch
    // inputs (and the active-source scratch the compose branches read) to
    // that source — payfrom_state is the single source of truth for which
    // send path runs, structurally. Empty/Mixed leave the flags alone
    // (Empty can't Sign — enough=0; Mixed dispatches via the hint,
    // ignoring `pay-from`). Re-runs `refresh_compose` once after a switch
    // so the preview lines come from the branch that will actually send;
    // `payfrom_aligning` guards the recursion (the inner pass finds the
    // flags agreeing and falls through).
    let desired: Option<String> = match &pf.shape {
        PayfromShape::Notebook => Some("notebook".to_string()),
        PayfromShape::Spending => Some("spending".to_string()),
        PayfromShape::External(key) => Some(key.clone()),
        PayfromShape::Empty | PayfromShape::Mixed => None,
    };
    if let Some(src) = desired {
        let flags_agree = st.view.ui.pay_from.as_str() == src
            && st.payfrom_active_source == src
            && st.view.ui.fund_external == src.starts_with("wallet:")
            && st.view.ui.spend_from_wallet == (src == "spending");
        if !flags_agree && !st.payfrom_aligning {
            st.payfrom_aligning = true;
            println!("cb: payfrom align src={src}");
            st.payfrom_active_source = src.clone();
            if let Some(id) = src.strip_prefix("wallet:") {
                let id = id.to_string();
                st.promote_wallet_active(&id);
            } else {
                // Seed the scratch from the source's remembered selection so
                // the branch (and the send path) spends exactly what the
                // verdict counted — never a re-auto-suggest.
                st.selected_coins = st.mixed_coins_for(&src);
                st.coins_overridden = true;
                st.apply_pay_from(&src);
            }
            st.refresh_compose();
            st.payfrom_aligning = false;
            return;
        }
    }
    st.refresh_compose_pills();
    st.update_change_label();
}

/// Compose's status-strip pill labels + the gear card's row values
/// (plans/PLAN-graffito-compose-simplify.md, Format C) — Rust-computed, never
/// reimplemented in slint, same discipline as `pq-security-label`. Reuses
/// the SAME text for a pill and its gear-card row (a deliberate scope
/// simplification: the plan's mock shows slightly different wording per
/// surface — e.g. a card row's "None" vs a pill's "Quantum off" — but one
/// Rust-computed string per setting keeps the two surfaces structurally
/// unable to disagree, which matters more than matching the mock's exact
/// off-state noun). Called from `sync_and_finalize_payfrom`'s tail, the
/// ONE choke point every `refresh_compose` branch (mixed / external /
/// spending / notebook / empty-text) already funnels through.
pub fn refresh_compose_pills(&mut self) {
    let st = self;

    st.view.compose.pill_visibility = if st.view.compose.compose_private { "Private".into() } else { "Public".into() };

    let tier = fee_tier_name(st.view.compose.fee_tier);
    let cost_fee = st.view.compose.cost_fee.to_string();
    // "~151 sats (~$0.00)" -> "~151 sats" — neither surface below shows the
    // USD aside (the structured cost card already does).
    let fee_short = cost_fee.split(" (").next().unwrap_or("").trim().to_string();
    // 2026-09-07 follow-up 4 (Sal): the pill shows the EFFECTIVE RATE, not
    // the tier name — "normal" means nothing on the note itself; the
    // number that actually applies does. Whole numbers render without a
    // decimal ("1 sat/vB"), everything else at one decimal ("1.5 sat/vB").
    let rate_label = format_rate_sat_vb(st.view.compose.rate_text.as_str());
    st.view.compose.pill_fee = rate_label.clone().into();
    // The gear card keeps the fuller "normal · 1 sat/vB · ~239 sats" form —
    // tier · rate · cost — since the card has room to name the tier too.
    st.view.compose.card_fee_value = if fee_short.is_empty() {
            format!("{tier} · {rate_label}")
        } else {
            format!("{tier} · {rate_label} · {fee_short}")
        }
        .into();

    st.view.compose.pill_gift = format!("Gift {}", st.view.compose.gift_sats).into();
    st.view.compose.pill_payfrom = st.view.compose.payfrom_source_label.to_string();

    let pw_on = st.view.compose.pq_passphrase_enabled;
    let pw_label = pw_cost_short(st.pq_pw_cost);
    st.view.compose.pill_passphrase_on = pw_on;
    st.view.compose.pill_passphrase = if pw_on { format!("Passphrase · {pw_label} ✓") } else { "Passphrase".to_string() }.into();

    let (q_label, q_muted, q_tappable) = st.pq_pill_state();
    st.view.compose.pill_quantum = q_label.into();
    st.view.compose.pill_quantum_muted = q_muted;
    st.view.compose.pill_quantum_tappable = q_tappable;

    // ---- gear-card row values (Format C exactly, 2026-09-07 follow-up,
    // refined the same day: the values speak for themselves — "Private"/
    // "Public", "None"/"Strong", "None"/"768+1024"/"No quantum key" — so the
    // redundant ✓ was removed; the row's own label plus the value text is
    // enough, and MenuValueRow keeps its chevron + tap-to-sheet behavior). ----
    st.view.compose.card_visibility_value = if st.view.compose.compose_private { "Private".into() } else { "Public".into() };

    // The row's own label ("Passphrase") already says what this is — the
    // value is just the cost name.
    st.view.compose.card_passphrase_value = if pw_on { pw_label.to_string().into() } else { "None".into() };

    let (cq_value, cq_muted) = st.pq_card_row_value();
    st.view.compose.card_quantum_value = cq_value.into();
    st.view.compose.card_quantum_muted = cq_muted;
}

/// The gear card's Quantum row value (Format C): `(value, muted)`. Distinct
/// from [`pq_pill_state`]'s pill wording: the row's own label ("Quantum
/// encryption") already says what this is, so the value is bare "None"
/// instead of "Quantum off", and the level(s) alone instead of a leading "PQ "
/// on every state.
pub fn pq_card_row_value(&self) -> (String, bool) {
    let st = self;
    let (label, muted, _eligible) = st.pq_pill_state();
    if muted {
        // "No quantum key" / "no PQ key · X of Y" — identical wording to the
        // pill; there is no "off" state to distinguish here.
        return (label, true);
    }
    let available = st.view.compose.pq_mlkem_available;
    let enabled = st.view.compose.pq_mlkem_enabled;
    if available && enabled {
        // The row's own label ("Quantum encryption") already says what
        // this is — the value is just the level(s), e.g. "768" / "768+1024"
        // (`label` is "PQ <levels>" from `pq_pill_state`; strip the
        // redundant "PQ " prefix).
        (label.trim_start_matches("Quantum protection ").to_string(), false)
    } else {
        ("None".to_string(), false)
    }
}

/// The quantum ("PQ …") status-strip pill / gear-card row value: `(label,
/// muted, eligible)`. `eligible` is `pq_compose_eligible` verbatim — false
/// means PQ fundamentally cannot apply to this note (public, watch-only,
/// or not notebook-funded), and the strip/card hide the row entirely
/// rather than show a pill with nothing useful behind it. Once eligible,
/// EVERY state (including "no PQ key on file") stays tappable — opening
/// the quantum sheet, whose caption explains why (points at Contacts for
/// the missing-key case, same wording the old Security panel showed).
pub fn pq_pill_state(&self) -> (String, bool, bool) {
    let st = self;
    if !st.pq_compose_eligible() {
        return ("Quantum off".to_string(), true, false);
    }
    let addrs = st.compose_pq_recipient_addrs();
    let available = st.view.compose.pq_mlkem_available;
    let enabled = st.view.compose.pq_mlkem_enabled;
    if addrs.len() >= 2 {
        let have = addrs.iter().filter(|a| st.resolve_pq_mlkem_eks(std::slice::from_ref(*a)).is_ok()).count();
        if have < addrs.len() {
            return (format!("No quantum key · {have} of {}", addrs.len()), true, true);
        }
        if !enabled {
            return ("Quantum off".to_string(), false, true);
        }
        let mut levels: Vec<&'static str> = Vec::new();
        for addr in &addrs {
            if let Ok(pairs) = st.resolve_pq_mlkem_eks(std::slice::from_ref(addr)) {
                if let Some((alg, _)) = pairs.first() {
                    let short = pq_level_short(app_core::pqkeys::from_pq_alg(*alg));
                    if !levels.contains(&short) {
                        levels.push(short);
                    }
                }
            }
        }
        return (format!("Quantum protection {}", levels.join("+")), false, true);
    }
    if !addrs.is_empty() {
        if !available {
            return ("No quantum key".to_string(), true, true);
        }
        if !enabled {
            return ("Quantum off".to_string(), false, true);
        }
        let level = st
            .pq_recipient_cache
            .as_ref()
            .and_then(|(_, d)| d.as_ref())
            .and_then(|r| r.as_ref().ok())
            .map(|(level, _)| pq_level_short(*level))
            .unwrap_or("");
        return (format!("Quantum protection {level}"), false, true);
    }
    // Self-note: eligible only when a "My quantum key" is present.
    let problem = match st.view.compose.pq_key_state {
        QuantumKeyState::Lost => crate::copy::QUANTUM_KEY_LOST_CARD,
        QuantumKeyState::Unread => crate::copy::QUANTUM_KEY_UNREAD_CARD,
        QuantumKeyState::Checking => crate::copy::QUANTUM_KEY_CHECKING,
        _ => "",
    };
    if enabled && !problem.is_empty() {
        return (problem.to_string(), true, true);
    }
    if !available {
        return ("No quantum key".to_string(), true, true);
    }
    (if enabled { "Quantum protection on".to_string() } else { "Quantum off".to_string() }, false, true)
}

/// Short "<n> sats" figure for the compose compact "Pay from" row and the
/// funding screen's Notebook row — deliberately terse (no coin count) so it
/// always elides cleanly at iPhone width. `kind` is a `pay-from` value:
/// "notebook" | "spending" | "wallet:<id>".
pub fn balance_text_for(&self, kind: &str) -> String {
    let st = self;
    if let Some(id) = kind.strip_prefix("wallet:") {
        return st
            .funding_wallets
            .iter()
            .find(|fw| fw.id == id)
            .map(|fw| format!("{} sats", commas(fw.balance)))
            .unwrap_or_else(|| "watch-only".to_string());
    }
    if kind == "spending" {
        return if !st.spending_scanned {
            "scanning…".to_string()
        } else {
            let total: u64 = st.spending_coins.iter().map(|c| c.value).sum();
            format!("{} sats", commas(total))
        };
    }
    st.store.as_ref().map(|s| format!("{} sats", commas(s.balance()))).unwrap_or_default()
}

/// Plain `refresh_compose` — every one of the ~28 non-edit call sites
/// (pills, sheets, pick-contact, Rust callers touching state directly)
/// keeps calling this unchanged and stays synchronous; tagged "other" in
/// the debug timing trace. Edit-driven callers (the Note field, the
/// passphrase field) go through [`refresh_compose_from`] instead, via the
/// debounce timers wired in `run()`.
pub fn refresh_compose(&mut self) {
    self.refresh_compose_from("other");
}

/// Same as [`Self::refresh_compose`], tagged for the debug timing trace —
/// `from` names what triggered this refresh (`"edit"`, `"passphrase"`,
/// `"other"`, …).
pub fn refresh_compose_from(&mut self, from: &'static str) {
    #[cfg(debug_assertions)]
    let _t = ComposeRefreshStopwatch::new(from);
    self.refresh_compose_inner();
}

pub fn refresh_compose_inner(&mut self) {
    let st = self;
    // Keep the locktime panel's caption/warning fresh against the current
    // tip even if the store's scan advances while compose stays open (the
    // panel's mode/height reflect `st`, not the other way around, so
    // recomputing here is always idempotent with whatever the user picked).
    st.refresh_compose_locktime_panel();
    // Post-quantum layers: repaint the Security section from current
    // toggle state + the resolved recipient's key, and thread the
    // resulting flags/alg into the cost preview below (`pq_est` is `(0,
    // None)`, a strict no-op, whenever the section doesn't apply or
    // neither layer is on).
    let pq_est = st.refresh_compose_pq();
    let net = st.network;
    let text = st.view.compose.compose_text.to_string();
    let private = st.view.compose.compose_private;
    let rate: f64 = st.view.compose.rate_text.trim().parse().unwrap_or(1.0);
    // Keep the compact "Pay from" row's balance current regardless of which
    // branch below runs (notebook / spending / external).
    st.view.ui.pay_from_balance = st.balance_text_for(st.view.ui.pay_from.as_str()).into();
    // MIXED selection (TestFlight build-20 fix, 2026-07-18): a selection
    // spanning 2+ wallets dispatches Sign to `on_compose_send_mixed`
    // (`assemble_mixed_note_psbt`), so its preview must dry-run THAT
    // builder — routing by the last-active single-source flags rendered a
    // different builder's card (spending's unconditional dust-to-self +
    // spending-only input weights vs the anchored mixed build the confirm
    // screen then truthfully decoded). Mirror the active source's scratch
    // selection first (the same idempotent first step
    // `sync_and_finalize_payfrom` performs) so the shape check sees the
    // current selection, and refresh the resolved change default so the
    // dry-run prices the same change destination Sign will use. Watch
    // identities can't mix (no full key) — they fall through unchanged.
    {
        let active = st.payfrom_active_source.clone();
        if active == "notebook" || active == "spending" {
            let coins = st.selected_coins.clone();
            st.mixed_sync_source(&active, &coins);
        }
    }
    if st.ident.as_ref().and_then(|i| i.full()).is_some()
        && st.payfrom_state().shape == PayfromShape::Mixed
    {
        st.update_change_label();
        st.mixed_compose_ui(&text);
        st.sync_and_finalize_payfrom();
        return;
    }
    // External-funding mode: the coin panel shows the funding wallet's coins,
    // not the self-funded store coins. Handled on its own isolated path.
    if st.view.ui.fund_external {
        st.funding_compose_ui(&text);
        st.sync_and_finalize_payfrom();
        return;
    }
    // Internal spending-wallet mode (funding-unification M3): same idea,
    // but the source is the identity's OWN BIP-84 wallet, signed in-app.
    if st.view.ui.spend_from_wallet {
        st.spending_compose_ui(&text);
        st.sync_and_finalize_payfrom();
        return;
    }
    let spk_len = st
        .to_address
        .as_deref()
        .and_then(|a| Recipient::parse(net, a).ok())
        .map(|r| r.spk.len());
    // Multi-recipient: every chip's spk length (uniform gift each) — empty
    // for a self-note, one entry for an ordinary directed note (byte-
    // identical estimate via `compose_est`'s <=1 delegation), 2+ for a
    // real multi-recipient note.
    let recipient_spk_lens: Vec<usize> = match spk_len {
        Some(l) => {
            let mut v = vec![l];
            v.extend(st.to_addresses_extra.iter().filter_map(|a| Recipient::parse(net, a).ok()).map(|r| r.spk.len()));
            v
        }
        None => Vec::new(),
    };
    let n_recipients = recipient_spk_lens.len();
    // Directed notes send a "gift" to EACH recipient (>= dust); self-notes send 0.
    let gift = st.view.compose.gift_sats.trim().parse::<u64>().unwrap_or(DUST_SATS).max(DUST_SATS);
    let sent = if spk_len.is_some() { gift * n_recipients.max(1) as u64 } else { 0 };

    // Change-address destination label + validation. A valid custom change
    // address also yields its scriptPubKey length so the fee/change preview
    // sizes the real change output (not the assumed taproot one).
    let (custom, refused_line) = st.change_preview("notebook");
    let change_refused = refused_line.is_some();
    let change_spk_len = custom.as_ref().map(|r| r.spk.len());
    let change_line = match (refused_line, custom) {
        (Some(line), _) => line,
        (None, Some(r)) => format!("Change to {}…", &r.address[..14.min(r.address.len())]),
        (None, None) => "Change to your address".to_string(),
    };

    // Pay-from screen summary card / Sign gate: computed ONCE, centrally, by
    // `payfrom_state` inside `sync_and_finalize_payfrom` below — from the
    // TRUE cross-wallet selection, not from whichever branch happens to run
    // here. This function still computes its own `cost_line`/`change_amount`
    // preview text (compose-screen display, unrelated to the Pay-from
    // cluster) but no longer sets `spend_enough`/`payfrom_required_line`
    // itself (Sal's iPhone bug cluster, 2026-07-18).
    let consolidate = st.consolidate_coins;
    let Some(store) = &st.store else { return };
    // Auto-suggest a selection until the user overrides it.
    if !st.coins_overridden {
        st.selected_coins = suggested_coins(
            store,
            text.len(),
            private,
            rate,
            &recipient_spk_lens,
            change_spk_len,
            sent,
            consolidate,
        );
    }
    let store = st.store.as_ref().unwrap();
    let exb = st.explorer_base();
    let sel: std::collections::HashSet<(String, u32)> = st.selected_coins.iter().cloned().collect();

    let mut coins: Vec<crate::SpendCoin> = Vec::new();
    let (mut sel_total, mut sel_count) = (0u64, 0usize);
    // Spendable coins, sorted by amount low → high.
    let mut spendable: Vec<&app_core::store::LedgerUtxo> =
        store.utxos.iter().filter(|u| !u.pending_spend).collect();
    spendable.sort_by_key(|a| a.value);
    for u in spendable {
        let selected = sel.contains(&(u.txid.clone(), u.vout));
        if selected {
            sel_total += u.value;
            sel_count += 1;
        }
        coins.push(crate::SpendCoin {
            outpoint: format!("{}:{}", u.txid, u.vout).into(),
            value: u.value.to_string().into(),
            confirmed: u.height.is_some(),
            selected,
            txid_short: u.txid[..8.min(u.txid.len())].to_string().into(),
            explorer: explorer_tx_url(exb.as_deref(), net, &u.txid).into(),
            tag: "".into(),
        });
    }
    st.view.ui.spend_coins = coins;
    let plural = if sel_count == 1 { "" } else { "s" };
    st.view.ui.spend_title = format!("Spending {sel_count} coin{plural} · {sel_total} sats").into();

    if text.is_empty() {
        // The rate box + cost line are always visible now (fee-tier
        // redesign, 2026-07-16) — with no text yet, show the minimum
        // one-chunk estimate (text_len=1, the shortest possible note) so
        // the line still reads as a real (labeled) estimate instead of
        // going blank.
        let n = sel_count.max(1);
        let est_fee = compose_est_pq(store, 1, private, n, &recipient_spk_lens, change_spk_len, pq_est)
            .ok()
            .map(|(_, vsize)| (vsize as f64 * rate).ceil().max(0.0) as u64);
        let min_line = est_fee
            .map(|fee| format!("~{} sats fee minimum", commas(fee)))
            .unwrap_or_default();
        set_cost_status(&mut st.view, min_line);
        st.view.ui.change_amount = change_line;
        st.compose_oversize = false;
        st.sync_and_finalize_payfrom();
        return;
    }
    let n = sel_count.max(1);
    let est = compose_est_pq(store, text.len(), private, n, &recipient_spk_lens, change_spk_len, pq_est);
    // fit_check stays the single-recipient shape on purpose: the >255-
    // chunk/100kB-vsize ceiling it guards is dominated by the TEXT/chunk
    // count, which multi-recipient outputs don't change (recipients add a
    // fixed handful of vB each — `est` above already prices them exactly;
    // this only decides whether the oversize dialog shows, so an N-
    // recipient note stays governed by the same body-size wall as N=1).
    let fit = fit_check(store, text.len(), private, n, spk_len, change_spk_len);
    let over = !matches!(fit, FitCheck::Ok);
    match est {
        Ok((chunks, vsize)) if !over => {
            let change_len = change_spk_len.unwrap_or(34);
            // Sub-dust fold prediction (honest-fee-label, 2026-07-18): when
            // the leftover after this selection's fee can't clear the dust
            // minimum, the real builder folds it into the fee instead of a
            // change output — mirror that HERE so the preview shows the
            // vsize/fee the tx will ACTUALLY have (the no-change shape), not
            // the with-change one that won't be built.
            let fold = app_core::mixed::predict_notebook_fold(sel_total, sent, vsize, change_len, rate);
            let (vsize, fee, change) = match fold {
                Some((nominal, _)) => {
                    (app_core::mixed::notebook_vsize_no_change(vsize, change_len), nominal, 0)
                }
                None => {
                    let fee = (vsize as f64 * rate).ceil() as u64;
                    (vsize, fee, sel_total.saturating_sub(fee + sent))
                }
            };
            let usd = usd_suffix(st.usd, fee);
            let fold_amount = fold.map(|(_, folded)| folded).unwrap_or(0);
            if fold_amount != st.compose_fold_shown {
                if fold_amount > 0 {
                    println!("cb: compose-est fold={fold_amount}");
                }
                st.compose_fold_shown = fold_amount;
            }
            // "+330 sats" for one recipient (unchanged copy); "N × G = T
            // sats" for a multi-recipient note (uniform gift × N — Sal,
            // 2026-07-19) — shared formatter, see `gift_row`.
            let gift_line = gift_row(n_recipients, gift, sent);
            set_cost_card(
                &mut st.view,
                format!("{chunks} chunk{} · ~{vsize} vB", if chunks == 1 { "" } else { "s" }),
                format!("~{} sats{usd}", commas(fee)),
                gift_line,
                String::new(), // no dust-to-self on the self-funded notebook shape
                fold.map(|(nominal, folded)| (folded, nominal + folded)),
                n_recipients,
                fold.map(|(nominal, folded)| nominal + folded).unwrap_or(fee),
                sent,
            );
            st.view.ui.change_amount =
                if change_refused { change_line } else { format!("{change_line} · ~{change} sats") };
        }
        // Over the per-tx broadcast ceiling: vsize > 100 kB (Ok arm) or the
        // body needs > 255 chunks (Err arm). Sign is gated off via
        // `compose_oversize` (ANDed into `spend_enough` centrally below) —
        // the dialog below offers the fix.
        Ok((chunks, vsize)) => {
            set_cost_status(
                &mut st.view,
                format!("{chunks} chunk(s) · ~{vsize} vB — too large to broadcast"),
            );
        }
        Err(_) => {
            set_cost_status(&mut st.view, "Too large to broadcast (> 255 chunks)".to_string());
        }
    }

    // Edge-trigger the "too large" dialog: pop once when the draft first
    // crosses the ceiling, not on every keystroke while it stays over.
    if over && !st.compose_oversize {
        match fit {
            FitCheck::FitsAtStandard => {
                st.view.modals.oversize_offer_bump = true;
                st.view.modals.oversize_message = "This note doesn't fit at your current chunk size. \
                     Switch to Standard (a single large chunk) to fit it in one transaction?"
                        .into();
                st.view.ui.show_oversize_modal = true;
            }
            FitCheck::HardWall => {
                st.view.modals.oversize_offer_bump = false;
                st.view.modals.oversize_message = "This note is too large to broadcast. A single Bitcoin transaction \
                     can't exceed ~100 kB (the network relay limit), whatever the chunk \
                     size. Shorten the note, or split it across several notes. \
                     Multi-transaction notes are planned for a future release."
                        .into();
                st.view.ui.show_oversize_modal = true;
            }
            FitCheck::Ok => {}
        }
    }
    // Mirror the oversize facts into the Compose view for the native bar: whether a larger chunk size
    // would fit (the same offer the dialog makes) and how many characters to cut at the CURRENT size.
    st.view.compose.oversize_offer_bump = over && matches!(fit, FitCheck::FitsAtStandard);
    st.view.compose.oversize_over_chars = if over {
        oversize_over_chars(store.chunk_size, &text, private, n, spk_len, change_spk_len)
    } else {
        String::new()
    };
    st.compose_oversize = over;
    st.sync_and_finalize_payfrom();
}

/// Summary card = which wallet + how much (its first receive address is a
/// recognisable handle for a multi-address wallet). `src`: the active one, or
/// `None` to ask for one.
pub(crate) fn funding_summary(&self, src: Option<&FundingSource>) -> String {
    let Some(src) = src else { return "Set an external wallet".into() };
    let addr0 = src.derive(0, 0).map(|d| d.address).unwrap_or_default();
    let n = self.funding_coins.len();
    let total: u64 = self.funding_coins.iter().map(|c| c.value).sum();
    format!("{} · {} · {n} coin{} · {total} sats", src.kind.label(), short_addr(&addr0), if n == 1 { "" } else { "s" })
}

/// External-funding variant of the compose coin panel: show the funding
/// wallet's scanned coins and a source summary, instead of the self-funded
/// store coins. Coin selection (funding-unification UI rework): every coin
/// when the wallet is put to use, then the user's — same tap-to-toggle
/// pattern the notebook/spending panels use, tracked in the cross-wallet
/// selection memory keyed "wallet:<id>" so a mixed compose can spend only
/// SOME of an external wallet's coins.
pub fn funding_compose_ui(&mut self, text: &str) {
    let st = self;
    let net = st.network;
    let n = st.funding_coins.len();
    let ready = st.funding.is_some() && n > 0;
    st.view.ui.funding_ready = ready;

    st.view.sweep.funding_summary = st.funding_summary(st.funding.as_ref());

    // Only what is chosen, never "all" for an empty choice: using a wallet
    // chooses its coins (`choose_used_wallet_coins`), rendering it does not.
    let chosen = st.active_funding_id.as_deref().map(|id| st.chosen_wallet_coins(id)).unwrap_or_default();
    let sel: std::collections::HashSet<(&str, u32)> = chosen.iter().map(|c| (c.txid.as_str(), c.vout)).collect();

    let exb = st.explorer_base();
    let coins: Vec<crate::SpendCoin> = st
        .funding_coins
        .iter()
        .map(|c| crate::SpendCoin {
            outpoint: format!("{}:{}", c.txid, c.vout).into(),
            value: c.value.to_string().into(),
            confirmed: c.confirmed,
            selected: sel.contains(&(c.txid.as_str(), c.vout)),
            txid_short: c.txid[..8.min(c.txid.len())].to_string().into(),
            explorer: explorer_tx_url(exb.as_deref(), net, &c.txid).into(),
            tag: "".into(),
        })
        .collect();
    let sel_count = chosen.len();
    let sel_total: u64 = chosen.iter().map(|c| c.value).sum();
    st.view.ui.spend_coins = coins;
    st.view.ui.spend_title = format!("Funding {sel_count}/{n} coin{} · {} sats", if n == 1 { "" } else { "s" }, commas(sel_total)).into();
    // `spend_enough`/`payfrom_required_line` are set from `payfrom_state`,
    // which has its price from the same `external_cost`.
    let cost = st.external_cost(sel_count, sel_total);
    st.compose_oversize = sel_count > 0 && st.funding.is_some() && Self::too_large(text, cost.as_ref());
    // Why these coins cannot pay, which is also why Sign is off.
    let refused = match st.external_pick() {
        _ if st.two_external_wallets() => Some(crate::copy::ONE_EXTERNAL_WALLET),
        _ if st.funding.is_none() => None, // Sign opens the wallet list
        Err(why) => Some(why),
        Ok(_) if st.payfrom_state().shape == PayfromShape::Mixed => Some(crate::copy::EXTERNAL_COINS_ONLY),
        Ok(_) => None,
    };
    st.view.compose.oversize_offer_bump = false;
    st.view.compose.oversize_over_chars = String::new();
    match cost {
        _ if refused.is_some() => set_cost_status(&mut st.view, refused.unwrap_or_default().into()),
        _ if text.is_empty() || sel_count == 0 => set_cost_status(&mut st.view, String::new()),
        _ if st.compose_oversize => set_cost_status(&mut st.view, crate::copy::NOTE_TOO_LARGE.into()),
        Some(c) if sel_total < c.needed =>
            set_cost_status(&mut st.view, crate::copy::external_coins_short(&commas(c.needed - sel_total))),
        Some(c) => {
            let usd = usd_suffix(st.usd, c.fee);
            set_cost_card(
                &mut st.view,
                format!("{} chunk{} · ~{} vB", c.chunks, if c.chunks == 1 { "" } else { "s" }, c.vsize),
                format!("~{} sats{usd}", commas(c.fee)),
                gift_row(c.recipients, c.gift, c.sent),
                format!("+{} sats", commas(DUST_SATS)),
                (c.folded > 0).then_some((c.folded, c.fee + c.folded)),
                c.recipients,
                c.fee + c.folded,
                c.sent,
            );
        }
        None => {}
    }

    // Change: the funding wallet's own, unless a custom address is chosen.
    let payer = st.active_external();
    st.view.ui.change_amount = match st.change_preview(&payer) {
        (_, Some(line)) => line,
        (Some(r), None) => format!("Change to {}…", &r.address[..14.min(r.address.len())]),
        (None, None) => "Change to funding wallet".into(),
    };
}

/// Internal-spending-wallet variant of the compose coin panel (funding-
/// unification M3, coin control added funding-unification/M4): shows the
/// identity's OWN BIP-84 spending-wallet coins with the SAME tap-to-toggle
/// coin control as the notebook path (`selected_coins`/`coins_overridden`,
/// shared with [`refresh_compose`]'s notebook branch — default is every
/// scanned coin until the user overrides it) and a LIVE cost/change preview
/// from a dry-run of the exact same funded-note assembly the broadcast path
/// uses (`psbt_build::build_funding_psbt_amount`), spending only the
/// SELECTED coins, so the preview and the real build can never disagree.
pub fn spending_compose_ui(&mut self, text: &str) {
    let st = self;
    let net = st.network;
    // `spend_enough`/`payfrom_required_line` are no longer set anywhere in
    // this function — `payfrom_state` (called centrally in
    // `sync_and_finalize_payfrom` right after this returns) now computes
    // both from the TRUE cross-wallet selection, using the same funded-shape
    // math this function's `build_funding_psbt_amount` dry-run uses, minus
    // its insufficiency gate (Sal's iPhone bug cluster, 2026-07-18).
    st.compose_oversize = false; // until the note is measured below
    let n = st.spending_coins.len();
    if !st.coins_overridden {
        st.selected_coins = st.spending_coins.iter().map(|c| (c.txid.clone(), c.vout)).collect();
    }
    let sel: std::collections::HashSet<(String, u32)> = st.selected_coins.iter().cloned().collect();
    let exb = st.explorer_base();
    let coins: Vec<crate::SpendCoin> = st
        .spending_coins
        .iter()
        .map(|c| crate::SpendCoin {
            outpoint: format!("{}:{}", c.txid, c.vout).into(),
            value: c.value.to_string().into(),
            confirmed: c.confirmed,
            selected: sel.contains(&(c.txid.clone(), c.vout)),
            txid_short: c.txid[..8.min(c.txid.len())].to_string().into(),
            explorer: explorer_tx_url(exb.as_deref(), net, &c.txid).into(),
            tag: "".into(),
        })
        .collect();
    let sel_count = coins.iter().filter(|c| c.selected).count();
    let sel_total: u64 = st
        .spending_coins
        .iter()
        .filter(|c| sel.contains(&(c.txid.clone(), c.vout)))
        .map(|c| c.value)
        .sum();
    st.view.ui.spend_coins = coins;
    st.view.ui.spend_title = format!(
            "Spending wallet · {sel_count}/{n} coin{} · {} sats",
            if n == 1 { "" } else { "s" },
            commas(sel_total)
        )
        .into();

    // Change destination: a fresh spending-wallet address, unless a custom
    // address is chosen.
    let (custom, refused_line) = st.change_preview("spending");
    // While the address is refused, the size is that with this wallet's own change.
    let custom_line = custom.as_ref().map(|r| format!("Change to {}…", &r.address[..14.min(r.address.len())]));
    let change_override_spk = custom.map(|r| r.spk);

    // Without a coin the note is not measured: Sign is off for want of funds,
    // and the builder refuses an empty selection whatever the size.
    let weights = vec![bitcoin::transaction::InputWeightPrediction::P2WPKH_MAX; sel_count];
    let change_len = change_override_spk.as_ref().map_or(22, Vec::len);
    if sel_count > 0 && Self::too_large(text, st.funded_cost(&weights, change_len, true, sel_total).as_ref()) {
        st.compose_oversize = true;
        st.view.compose.oversize_offer_bump = false;
        st.view.compose.oversize_over_chars = String::new();
        set_cost_status(&mut st.view, crate::copy::NOTE_TOO_LARGE.into());
        st.view.ui.change_amount = refused_line.unwrap_or_default();
        return;
    }
    if let Some(line) = refused_line {
        set_cost_status(&mut st.view, String::new());
        st.view.ui.change_amount = line;
        return;
    }
    if n == 0 {
        set_cost_status(&mut st.view, String::new());
        st.view.ui.change_amount = "Spending wallet has no coins yet — fund its receive address in Settings.".into();
        return;
    }
    if sel_count == 0 {
        set_cost_status(&mut st.view, String::new());
        st.view.ui.change_amount = "No coins selected — select at least one below.".into();
        return;
    }
    if text.is_empty() {
        set_cost_status(&mut st.view, String::new());
        st.view.ui.change_amount =
            custom_line.unwrap_or_else(|| "Change to a fresh spending-wallet address".to_string());
        return;
    }
    let (Some(source), Some(store), Some(identity)) = (
        st.spending_source.as_ref(),
        st.store.as_ref(),
        st.ident.as_ref().and_then(|i| i.full()).map(|i| i.clone_fields()),
    ) else {
        set_cost_status(&mut st.view, String::new());
        return;
    };
    let recipient = st.to_address.as_deref().and_then(|a| Recipient::parse(net, a).ok());
    let gift = if recipient.is_some() {
        st.view.compose.gift_sats.trim().parse::<u64>().unwrap_or(DUST_SATS).max(DUST_SATS)
    } else {
        0
    };
    // Multi-recipient: every chip's spk (uniform gift each) — mirrors the
    // notebook path's preview (`refresh_compose`'s `recipient_spk_lens`).
    let extra_recipients: Vec<&str> = st.to_addresses_extra.iter().map(String::as_str).collect();
    let recipients = app_core::compose::parse_dedupe_recipients(net, st.to_address.as_deref(), &extra_recipients)
        .unwrap_or_default();
    let n_recipients = recipients.len();
    let rate: f64 = st.view.compose.rate_text.trim().parse().unwrap_or(1.0);
    let change_index = store.spending.next_change;
    // Spend exactly the coins selected in the coin-control list below —
    // mirrors the notebook path's `compose_*_exact`.
    let selected_coins: Vec<app_core::funding::FundingUtxo> = st
        .spending_coins
        .iter()
        .filter(|c| sel.contains(&(c.txid.clone(), c.vout)))
        .cloned()
        .collect();
    let plan = FundingPlan {
        source,
        coins: &selected_coins,
        change_index,
        fee_rate: rate,
        change_override: change_override_spk,
    };
    let np = NoteParams {
        identity: &identity,
        text,
        private: st.view.compose.compose_private,
        recipient: recipient.as_ref(),
        max_op_return_bytes: store.chunk_size,
        network: net,
    };
    let build_result = if n_recipients >= 2 {
        app_core::psbt_build::build_funding_psbt_multi(&plan, &np, &recipients, gift, st.effective_lock_time())
    } else {
        app_core::psbt_build::build_funding_psbt_amount(&plan, &np, gift, st.effective_lock_time())
    };
    match build_result {
        Ok(built) => {
            // Sub-dust fold prediction (honest-fee-label, 2026-07-18):
            // `built.change == 0` means the REAL build already chose the
            // no-change shape — split its fee into the nominal figure
            // (what that shape actually costs at the chosen rate) and the
            // sub-dust leftover folded in on top, so the line never reads
            // as an inflated/expensive fee.
            let fold = if built.change == 0 {
                let weights: Vec<_> = std::iter::repeat_n(
                    bitcoin::transaction::InputWeightPrediction::P2WPKH_MAX,
                    selected_coins.len().max(1),
                )
                .collect();
                let payload_and_lens = if n_recipients >= 2 {
                    let mut content_key = [0u8; 32]; // preview only — lengths don't depend on the seal
                    app_core::notes_core::bundle::sealed_note_payloads_multi(
                        &identity, text, st.view.compose.compose_private, &recipients, [0u8; 36], content_key,
                        store.chunk_size,
                    )
                    .ok()
                    .map(|(p, spks)| (p, spks.iter().map(|s| s.len()).collect::<Vec<usize>>()))
                    .inspect(|_| content_key.zeroize())
                } else {
                    app_core::notes_core::bundle::sealed_note_payloads(
                        &identity, text, st.view.compose.compose_private, recipient.as_ref(), [0u8; 36],
                        store.chunk_size,
                    )
                    .ok()
                    .map(|(p, spk)| {
                        let lens = spk.map(|s| vec![s.len()]).unwrap_or_default();
                        (p, lens)
                    })
                };
                payload_and_lens.map(|(payloads, recipient_spk_lens)| {
                    // Spending-only path: never a notebook coin, so
                    // dust-to-self is always present (matches
                    // `build_funding_psbt_amount`'s unconditional rule).
                    let nominal = app_core::mixed::estimate_funded_fee_no_change_multi(
                        &weights,
                        &payloads,
                        &recipient_spk_lens,
                        true,
                        rate,
                    );
                    (nominal, built.fee.saturating_sub(nominal))
                })
                .filter(|(_, folded)| *folded > 0)
            } else {
                None
            };
            let fold_amount = fold.map(|(_, f)| f).unwrap_or(0);
            if fold_amount != st.compose_fold_shown {
                if fold_amount > 0 {
                    println!("cb: compose-est fold={fold_amount}");
                }
                st.compose_fold_shown = fold_amount;
            }
            let fee_shown = fold.map(|(nominal, _)| nominal).unwrap_or(built.fee);
            let usd = usd_suffix(st.usd, fee_shown);
            set_cost_card(
                &mut st.view,
                String::new(), // funded shape: no chunk/vsize estimate on this path
                format!("~{} sats{usd}", commas(fee_shown)),
                gift_row(n_recipients, gift, built.sent_to_recipient),
                // Row hidden when the built tx carries no dust-to-self —
                // always present on THIS (spending-only) shape today, but
                // conditional so the card can never claim an output the
                // build doesn't contain (TestFlight build-20 audit).
                if built.dust_to_self > 0 { format!("+{} sats", commas(built.dust_to_self)) } else { String::new() },
                // Total = the byte-true fee the tx pays (nominal + leftover).
                fold.map(|(_, folded)| (folded, built.fee)),
                n_recipients,
                built.fee,
                built.sent_to_recipient,
            );
            let to = custom_line.unwrap_or_else(|| "Change to a fresh spending-wallet address".to_string());
            st.view.ui.change_amount = format!("{to} · ~{} sats", commas(built.change));
        }
        Err(e) => {
            set_cost_status(&mut st.view, String::new());
            st.view.ui.change_amount = format!("{e}").into();
        }
    }
}

/// MIXED-selection compose preview (TestFlight build-20 fix, 2026-07-18):
/// when the cross-wallet selection spans 2+ sources, Sign dispatches to
/// `on_compose_send_mixed` (`assemble_mixed_note_psbt`) — so the cost card
/// must dry-run THAT builder with THE SAME arguments ([`mixed_compose_args`],
/// the shared seam) instead of whichever single-source branch happened to be
/// `payfrom_active_source` (Sal's report: a spending-active mixed selection
/// rendered spending_compose_ui's card — unconditional dust-to-self,
/// spending-only inputs — while the confirm screen showed the anchored mixed
/// build with no dust output and a different fee). Rendering mirrors
/// `spending_compose_ui`'s Ok arm: fee/fold via the anchored-aware
/// estimators, dust row from `built.dust_to_self` (hidden when 0), Total =
/// byte-true fee. Logs `cb: compose-est shape=mixed dust=<n> fee=<n>` per
/// distinct value (same guard style as the fold line) — the e2e pins that
/// fee to the confirm screen's `fee=` for the same compose.
pub fn mixed_compose_ui(&mut self, text: &str) {
    let st = self;
    let net = st.network;
    st.compose_oversize = false; // until the note is measured below
    let (custom, refused_line) = st.change_preview(MIX);
    let custom_dest = custom.as_ref().map(|r| format!("{}…", &r.address[..14.min(r.address.len())]));
    let args = match st.mixed_args_with_change(custom.map(|r| r.spk)) {
        Ok(a) => a,
        Err(why) => {
            // The note is not measured: only one of the two wallets has its
            // coins at hand. The builder takes the same arguments, so it
            // refuses before the size matters.
            set_cost_status(&mut st.view, why);
            st.view.ui.change_amount = refused_line.unwrap_or_default();
            return;
        }
    };
    let change_dest = if let Some(dest) = custom_dest {
        dest
    } else {
        match &args.change_default {
            app_core::mixed::ChangeDefault::Spending => "a fresh spending-wallet address".to_string(),
            app_core::mixed::ChangeDefault::Notebook => "your notebook address".to_string(),
            app_core::mixed::ChangeDefault::Wallet(_) => "the funding wallet".to_string(),
        }
    };
    let change_refused = refused_line.is_some();
    let change_line = refused_line.unwrap_or_else(|| format!("Change to {change_dest}"));
    if text.is_empty() {
        set_cost_status(&mut st.view, String::new());
        st.view.ui.change_amount = change_line;
        return;
    }
    let weights: Vec<bitcoin::transaction::InputWeightPrediction> = args
        .coins
        .iter()
        .map(|c| match &c.source {
            app_core::mixed::CoinSource::Notebook => {
                bitcoin::transaction::InputWeightPrediction::P2TR_KEY_DEFAULT_SIGHASH
            }
            app_core::mixed::CoinSource::Spending => {
                bitcoin::transaction::InputWeightPrediction::P2WPKH_MAX
            }
            app_core::mixed::CoinSource::Wallet(id) => match args.wallets_map.get(id).map(|s| s.kind) {
                Some(app_core::funding::FundingKind::Wpkh) => {
                    bitcoin::transaction::InputWeightPrediction::P2WPKH_MAX
                }
                _ => bitcoin::transaction::InputWeightPrediction::P2TR_KEY_DEFAULT_SIGHASH,
            },
            app_core::mixed::CoinSource::Change => {
                bitcoin::transaction::InputWeightPrediction::P2TR_KEY_DEFAULT_SIGHASH
            }
        })
        .collect();
    let change_len = args.change_override.as_ref().map_or_else(
        || match &args.change_default {
            app_core::mixed::ChangeDefault::Spending => 22,
            app_core::mixed::ChangeDefault::Notebook => 34,
            app_core::mixed::ChangeDefault::Wallet(id) => match args.wallets_map.get(id).map(|s| s.kind) {
                Some(app_core::funding::FundingKind::Wpkh) => 22,
                _ => 34,
            },
        },
        Vec::len,
    );
    // A coin of this wallet's own among the inputs makes the dust output needless.
    let own_coin = |c: &app_core::mixed::MixedCoin| {
        matches!(c.source, app_core::mixed::CoinSource::Notebook | app_core::mixed::CoinSource::Change)
    };
    let dust_to_self = !args.coins.iter().any(own_coin);
    let total: u64 = args.coins.iter().map(|c| c.value).sum();
    if Self::too_large(text, st.funded_cost(&weights, change_len, dust_to_self, total).as_ref()) {
        st.compose_oversize = true;
        st.view.compose.oversize_offer_bump = false;
        st.view.compose.oversize_over_chars = String::new();
        set_cost_status(&mut st.view, crate::copy::NOTE_TOO_LARGE.into());
        st.view.ui.change_amount = change_line;
        return;
    }
    if change_refused {
        set_cost_status(&mut st.view, String::new());
        st.view.ui.change_amount = change_line;
        return;
    }
    let Some(identity) = st.ident.as_ref().and_then(|i| i.full()).map(|i| i.clone_fields()) else {
        set_cost_status(&mut st.view, String::new());
        return;
    };
    let recipient = st.to_address.as_deref().and_then(|a| Recipient::parse(net, a).ok());
    let gift = if recipient.is_some() {
        st.view.compose.gift_sats.trim().parse::<u64>().unwrap_or(DUST_SATS).max(DUST_SATS)
    } else {
        0
    };
    // Multi-recipient: every chip's spk (uniform gift each) — mirrors
    // `on_compose_send_mixed`'s send path.
    let extra_recipients: Vec<&str> = st.to_addresses_extra.iter().map(String::as_str).collect();
    let recipients = app_core::compose::parse_dedupe_recipients(net, st.to_address.as_deref(), &extra_recipients)
        .unwrap_or_default();
    let n_recipients = recipients.len();
    let rate: f64 = st.view.compose.rate_text.trim().parse().unwrap_or(1.0);
    let chunk = st.store.as_ref().map(|s| s.chunk_size).unwrap_or(DEFAULT_CHUNK);
    // Preview outpoint is all-zero, like every other preview dry-run —
    // payload LENGTHS (all the fee math consumes) don't depend on the AAD.
    let sealed = if n_recipients >= 2 {
        let content_key = [0u8; 32]; // preview only — lengths don't depend on the seal
        app_core::notes_core::bundle::sealed_note_payloads_multi(
            &identity, text, st.view.compose.compose_private, &recipients, [0u8; 36], content_key, chunk,
        )
    } else {
        app_core::notes_core::bundle::sealed_note_payloads(
            &identity, text, st.view.compose.compose_private, recipient.as_ref(), [0u8; 36], chunk,
        )
        .map(|(p, spk)| (p, spk.into_iter().collect::<Vec<Vec<u8>>>()))
    };
    let Ok((payloads, recipient_spks)) = sealed else {
        set_cost_status(&mut st.view, String::new());
        return;
    };
    let recipient_spk_lens: Vec<usize> = recipient_spks.iter().map(|s| s.len()).collect();
    let recipients_out: Vec<(Vec<u8>, u64)> = recipient_spks.into_iter().map(|spk| (spk, gift)).collect();
    match app_core::mixed::assemble_mixed_note_psbt_multi_ext(
        &args.coins,
        p2tr_script_pubkey(&identity.output_x),
        st.spending_source.as_ref(),
        &args.wallets_map,
        &args.change_spks,
        &payloads,
        &recipients_out,
        &args.change_default,
        args.change_override.clone(),
        args.change_index,
        rate,
        st.effective_lock_time(),
    ) {
        Ok(built) => {
            // Sub-dust fold prediction — `built.change == 0` means the REAL
            // build already chose the no-change shape; split its fee into
            // the nominal figure and the folded leftover, exactly like the
            // spending branch, but with per-coin input weights and the
            // anchored-aware dust flag (`built.dust_to_self > 0`).
            let fold = if built.change == 0 {
                let nominal = app_core::mixed::estimate_funded_fee_no_change_multi(
                    &weights,
                    &payloads,
                    &recipient_spk_lens,
                    built.dust_to_self > 0,
                    rate,
                );
                Some((nominal, built.fee.saturating_sub(nominal))).filter(|(_, folded)| *folded > 0)
            } else {
                None
            };
            let fold_amount = fold.map(|(_, f)| f).unwrap_or(0);
            if fold_amount != st.compose_fold_shown {
                if fold_amount > 0 {
                    println!("cb: compose-est fold={fold_amount}");
                }
                st.compose_fold_shown = fold_amount;
            }
            // The preview==confirm pin: `fee` here is the byte-true total
            // fee the built tx pays — the confirm screen's `fee=` decodes
            // the same figure from the raw tx, and the e2e asserts equality.
            if st.mixed_est_shown != Some((built.dust_to_self, built.fee)) {
                println!("cb: compose-est shape=mixed dust={} fee={}", built.dust_to_self, built.fee);
                st.mixed_est_shown = Some((built.dust_to_self, built.fee));
            }
            let fee_shown = fold.map(|(nominal, _)| nominal).unwrap_or(built.fee);
            let usd = usd_suffix(st.usd, fee_shown);
            set_cost_card(
                &mut st.view,
                String::new(), // funded shape: no chunk/vsize estimate on this path
                format!("~{} sats{usd}", commas(fee_shown)),
                gift_row(n_recipients, gift, built.sent_to_recipient),
                // Anchored (a notebook coin spends) → no dust output → row hidden.
                if built.dust_to_self > 0 { format!("+{} sats", commas(built.dust_to_self)) } else { String::new() },
                fold.map(|(_, folded)| (folded, built.fee)),
                n_recipients,
                built.fee,
                built.sent_to_recipient,
            );
            st.view.ui.change_amount = format!("Change to {change_dest} · ~{} sats", commas(built.change)).into();
        }
        Err(e) => {
            set_cost_status(&mut st.view, String::new());
            st.view.ui.change_amount = format!("{e}").into();
        }
    }
}
}

/// The "(~$X.XX)" fee-line suffix — hidden ENTIRELY (empty string) when no
/// price is known. `st.usd` is `None` by construction on Bitcoin Core and
/// Electrum backends (`ChainClient::btc_usd()` errors — no price oracle —
/// and `refresh_fees_price` now clears `st.usd` on that Err rather than
/// leaving a stale Esplora-session price behind) and, defensively, whenever
/// the price or the resulting figure isn't a genuine positive dollar amount
/// — never a "$0.00" or "$-0.00" placeholder (the latter is IEEE-754
/// negative zero rendering as "-0.00" under `{:.2}`, exactly what a stray
/// `Some(-0.0)`/`Some(0.0)` would have produced here before this guard).
pub fn usd_suffix(usd: Option<f64>, fee_sats: u64) -> String {
    let Some(price) = usd else { return String::new() };
    if !price.is_finite() || price <= 0.0 || fee_sats == 0 {
        return String::new();
    }
    let dollars = fee_sats as f64 * price / 1e8;
    if !dollars.is_finite() || dollars <= 0.0 {
        return String::new();
    }
    format!(" (~${dollars:.2})")
}

/// Fee-tier index <-> name — shared by the compose fee sheet, the Settings
/// "Compose defaults" row, and `compose-effective`/`compose-override`
/// logging, so all three always agree on what "normal" means.
pub fn fee_tier_name(i: i32) -> &'static str {
    match i {
        0 => "economy",
        2 => "fast",
        3 => "custom",
        _ => "normal",
    }
}

/// "1 sat/vB" / "1.5 sat/vB" — the fee status-strip pill's text (2026-09-07
/// follow-up 4): whole numbers render without a decimal, everything else
/// at exactly one. `rate_text` is `Compose.rate-text`, which every tier
/// pick keeps in sync with the live/typed rate — parse failures (should
/// never happen; the field is a validated number field) fall back to the
/// literal text so the pill never goes blank.
pub fn format_rate_sat_vb(rate_text: &str) -> String {
    match rate_text.trim().parse::<f64>() {
        Ok(r) if (r - r.round()).abs() < 0.001 => format!("{} sat/vB", r.round() as i64),
        Ok(r) => format!("{r:.1} sat/vB"),
        Err(_) => format!("{} sat/vB", rate_text.trim()),
    }
}

pub fn fee_tier_index(name: &str) -> i32 {
    match name {
        "economy" => 0,
        "fast" => 2,
        "custom" => 3,
        _ => 1,
    }
}

impl State {
/// Set or clear the override marker for `key` for THIS compose session
/// (plans/PLAN-graffito-compose-simplify.md's Format-C "quiet marker" — an
/// accent tint on the pill/card-row value, and what gates the gear card's
/// "Reset this note to defaults" row). `is_default` is the caller's OWN
/// equality check against that setting's default (each compares
/// differently — numeric for gift, a bool for visibility/quantum, the
/// app's own computed default for change — so this stays one choke point
/// for the bookkeeping + logging rather than owning every comparison
/// itself): an override that lands back on the default must not count as
/// an override (2026-09-07 follow-up — the repro was the passphrase
/// switch on then off again, which left the pill tinted and the reset row
/// showing on a note that was exactly at its defaults). Logs
/// `cb: compose-override <key>=<value>` when marking an override, and
/// `cb: compose-override <key>=default` only when a PREVIOUSLY-set
/// override is dropped this way (never for a value that was already at
/// its default — there's nothing to "drop"). `key` is one of "visibility"
/// | "fee" | "gift" | "payfrom" | "change" | "passphrase" | "quantum" —
/// see `State::compose_overrides`'s doc.
pub fn set_compose_override(&mut self, key: &'static str, value: &str, is_default: bool) {
    if is_default {
        if self.compose_overrides.remove(key) {
            println!("cb: compose-override {key}=default");
        }
    } else {
        self.compose_overrides.insert(key);
        println!("cb: compose-override {key}={value}");
    }
    self.refresh_compose_override_flags();
}

/// Repaint every `Compose.ov-*`/`has-overrides` flag from
/// `self.compose_overrides` — called after every mark AND after a reset,
/// so the gear card / pills never lag the underlying set.
pub fn refresh_compose_override_flags(&mut self) {
    let ov = self.compose_overrides.clone();
    self.view.compose.ov_visibility = ov.contains("visibility");
    self.view.compose.ov_fee = ov.contains("fee");
    self.view.compose.ov_gift = ov.contains("gift");
    self.view.compose.ov_payfrom = ov.contains("payfrom");
    self.view.compose.ov_change = ov.contains("change");
    self.view.compose.ov_passphrase = ov.contains("passphrase");
    self.view.compose.ov_quantum = ov.contains("quantum");
    self.view.compose.has_overrides = !ov.is_empty();
}

pub fn on_set_fee_tier(&mut self, tier: i32) {
        let f = self.fees.clone().unwrap_or_default();
        let rate = match tier {
            0 => f.economy,
            2 => f.fastest,
            _ => f.hour,
        }
        .max(1.0);
        self.view.compose.fee_tier = tier;
        // Custom (tier 3, also reached by editing the always-visible rate
        // box) keeps whatever the field already holds — Rust never
        // overwrites it while tier == 3 (same rule as sweep's
        // on_set_sweep_tier), so auto-selecting custom on edit can't fight
        // the user's typing.
        if tier != 3 {
            self.view.compose.rate_text = format!("{rate}").into();
        }
        println!("cb: fee-tier {tier} rate={rate}");
        // Back-to-default check: tier alone decides it for economy/normal/
        // fast (the rate is always the live network figure for those); a
        // pill tap landing on tier 3 (custom) also needs the rate to match
        // the default's — `on_set_fee_rate` is the only other place tier 3
        // is reached, and it does the analogous check for its own edits.
        let is_default = tier == self.compose_defaults.fee_tier
            && (tier != 3 || self.view.compose.rate_text.as_str() == self.compose_defaults.fee_rate);
        self.set_compose_override("fee", fee_tier_name(tier), is_default);
        self.refresh_compose();
    }

    /// The fee sheet's own sat/vB field — the always-editable Custom rate
    /// (the compose.slint pill row already lets a tap set tier 3, but the
    /// rate itself only used to fire the generic `Ui.compose-changed()`
    /// with no override marker; the sheet routes here instead).
    pub fn on_set_fee_rate(&mut self, t: String) {
        self.view.compose.fee_tier = 3;
        self.view.compose.rate_text = t.to_string();
        println!("cb: fee-tier 3 rate={t}");
        // Same rule as the tier pill: default only if tier 3 IS the
        // default AND this rate matches the default's.
        let is_default =
            self.compose_defaults.fee_tier == 3 && t.trim() == self.compose_defaults.fee_rate.trim();
        self.set_compose_override("fee", &format!("custom rate={t}"), is_default);
        self.refresh_compose();
    }

    /// Visibility sheet: Private/Public. Watch-only identities have no
    /// sealing key — the sheet hides the Private row for them, but this
    /// still refuses defensively rather than trusting the UI gate alone.
    pub fn on_set_compose_visibility(&mut self, private: bool) {
        let watch = self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false);
        let private = private && !watch;
        self.view.compose.compose_private = private;
        println!("cb: compose-visibility {}", if private { "private" } else { "public" });
        let is_default = private == self.compose_defaults.visibility_private;
        self.set_compose_override("visibility", if private { "private" } else { "public" }, is_default);
        self.refresh_compose();
    }

    /// Gift sheet: the hard dust gate (330 sats) — refuses to KEEP a lower
    /// value rather than silently clamping it, so the user sees why (mirrors
    /// `on_set_compose_default_gift`'s Settings-side refusal exactly).
    pub fn on_set_compose_gift(&mut self, t: String) {
        match t.trim().parse::<u64>() {
            Ok(n) if n >= DUST_SATS => {
                self.view.compose.gift_sats = n.to_string().into();
                self.view.compose.gift_error = "".into();
                self.view.compose.gift_valid = true;
                println!("cb: compose-gift {n}");
                let is_default = n == self.compose_defaults.gift_sats;
                self.set_compose_override("gift", &n.to_string(), is_default);
            }
            _ => {
                println!("cb: compose-override gift=err below-dust");
                self.view.compose.gift_error = crate::copy::gift_below_dust(DUST_SATS).into();
                self.view.compose.gift_valid = false;
            }
        }
        self.refresh_compose();
    }

    /// Passphrase sheet's enable switch — the ONLY place that toggles
    /// `pq-passphrase-enabled` now (compose.slint used to bind it two-way
    /// straight to the Switch, which meant the enable event and every text
    /// keystroke both funneled through the same `pq-passphrase-changed`
    /// line with no way to mark just the enable as an override).
    pub fn on_set_passphrase_enabled(&mut self, on: bool) {
        self.view.compose.pq_passphrase_enabled = on;
        println!("cb: pq-passphrase enabled={on}");
        // No Settings default exists for this layer — every fresh compose
        // starts with it off (`apply_compose_defaults`), so "off" IS the
        // default, always.
        self.set_compose_override("passphrase", if on { "on" } else { "off" }, !on);
        self.refresh_compose();
    }

pub fn on_add_recipient_open(&mut self) {
        // Multi-select stays notebook-funded-compose only (watch-only has
        // no multi-recipient PSBT builder yet — a later unit).
        if self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false) {
            return;
        }
        let total = 1 + self.to_addresses_extra.len();
        if total >= 255 {
            self.view.ui.status = "recipient limit reached (255)".into();
            return;
        }
        println!("cb: add-recipient-open");
        self.picking_extra = true;
        self.view.ui.picking_extra = true;
        self.view.ui.contact_input = "".into();
        self.view.ui.status = "".into();
        self.set_pick_mode("compose");
        self.pull_icloud_contacts_on_open();
        self.view.ui.screen = Route::Contacts;
    }

pub fn on_remove_chip(&mut self, addr: String) {
        let a = addr.to_string();
        self.to_addresses_extra.retain(|x| x != &a);
        println!("cb: remove-chip n={}", self.to_addresses_extra.len() + 1);
        self.refresh_to_chips();
        self.refresh_compose();
    }

pub fn on_pq_generate_passphrase(&mut self) {
        match app_core::passphrase::generate() {
            Ok((phrase, bits)) => {
                let phrase = zeroize::Zeroizing::new(phrase);
                self.view.compose.pq_passphrase_text = phrase.as_str().into();
                self.keys.pq_passphrase_generated = Some(phrase);
                self.pq_passphrase_verified = true;
                println!("cb: pq-generate bits={}", bits as u64);
                self.refresh_compose();
            }
            Err(e) => {
                self.view.ui.status = format!("couldn't generate a passphrase: {e}").into();
            }
        }
    }

    /// Passphrase sheet's Copy button — routes through the CONCEALED/
    /// expiring clipboard path (the same one the security audit added for
    /// spending material, `platform::set_clipboard_secret`), never the
    /// plain `copy-value` path: this text unlocks the note exactly like a
    /// private key would. The sheet disables the button while the field is
    /// empty; this guards it too rather than trusting the UI gate alone.
    pub fn on_pq_passphrase_copy(&mut self) {
        let text = zeroize::Zeroizing::new(self.view.compose.pq_passphrase_text.as_str().to_string());
        if text.is_empty() {
            return;
        }
        let ok = self.host.set_clipboard_secret(&text);
        println!("cb: pq-passphrase copied");
        show_toast(&mut self.view, if ok { "Copied" } else { "Copy failed" });
    }

pub fn on_pq_passphrase_changed(&mut self, text: String) {
        let text = zeroize::Zeroizing::new(text);
        self.pq_passphrase_verified = self.keys.pq_passphrase_generated.as_ref().map(|p| p.as_str()) == Some(text.as_str());
        // `cb: pq-passphrase` is a log CONTRACT (grepped as the LAST len=
        // line after typing a passphrase) — keep it per-edit even though
        // the refresh_compose() it used to trigger synchronously is now
        // debounced (Android input-watchdog fix, 2026-09-15: see `run()`'s
        // `on_pq_passphrase_changed` wiring, which schedules the debounced
        // refresh AFTER calling this method).
        println!("cb: pq-passphrase len={} verified={}", text.chars().count(), self.pq_passphrase_verified);
    }

pub fn on_pq_mlkem_toggled(&mut self, on: bool) {
        // Session-only now (plans/PLAN-graffito-compose-simplify.md): this used to
        // persist to config.json directly, which was the very "ML-KEM
        // switch persists across composes" bug the plan calls out — the
        // DEFAULT lives in `compose_defaults.pq_mlkem_off` (Settings →
        // Compose defaults → "Quantum encryption") now, and
        // `apply_compose_defaults` re-stamps `pq_mlkem_user_off` from it on
        // every fresh compose session, so a per-note toggle here can never
        // outlive the note.
        self.pq_mlkem_user_off = !on;
        println!("cb: pq-mlkem {}", if on { "on" } else { "off" });
        let is_default = self.pq_mlkem_user_off == self.compose_defaults.pq_mlkem_off;
        self.set_compose_override("quantum", if on { "on" } else { "off" }, is_default);
        self.refresh_compose();
    }

    /// "Unlock cost" pills: which Argon2id preset seals the passphrase layer
    /// of the note being composed. The caption spells out what the reader
    /// (and an attacker, per guess) pays.
    pub fn on_pq_pw_cost_changed(&mut self, cost: String) {
        use app_core::notes_core::pq::PwCost;
        if let Some(c) = PwCost::parse(&cost) {
            self.pq_pw_cost = c;
            self.save_config();
            println!("cb: pq-pw-cost {}", c.as_str());
        }
        self.view.compose.pq_pw_cost = self.pq_pw_cost.as_str().into();
        self.view.compose.pq_pw_cost_caption = pw_cost_caption(self.pq_pw_cost).into();
        self.refresh_compose();
    }

pub fn on_pq_panel_toggled(&mut self, opened: bool) {
        println!("cb: pq-panel {}", if opened { "open" } else { "closed" });
        if opened {
            // One read at a time: the running one repaints when it is done.
            if !self.quantum_ask().is_some_and(|q| q.loads) {
                self.ensure_pq_imported_loaded();
            }
            self.refresh_compose();
        }
    }

pub fn on_open_funding_screen(&mut self) {
        println!("cb: funding-open");
        // Screen 20 (pay-from) shows fee tiers via the compose cost line —
        // lazily (re)fetch (network-efficiency, 2026-07-23).
        self.refresh_fees_price();
        self.view.ui.status = "".into();
        self.nb_expanded = !self.mixed_coins_for("notebook").is_empty();
        self.sp_expanded = !self.mixed_coins_for("spending").is_empty();
        self.view.pay_from.nb_expanded = self.nb_expanded;
        self.view.pay_from.sp_expanded = self.sp_expanded;
        println!("cb: payfrom expand wallet=notebook expanded={}", self.nb_expanded);
        println!("cb: payfrom expand wallet=spending expanded={}", self.sp_expanded);
        let wallet_open = self
            .funding_wallets
            .iter()
            .find(|fw| !self.mixed_coins_for(&format!("wallet:{}", fw.id)).is_empty())
            .map(|fw| format!("wallet:{}", fw.id))
            .unwrap_or_default();
        self.payfrom_expanded_source = wallet_open;
        self.view.ui.payfrom_expanded_source = self.payfrom_expanded_source.clone().into();
        if !self.payfrom_expanded_source.is_empty() {
            println!("cb: payfrom expand wallet={} expanded=true", self.payfrom_expanded_source);
        }
        self.update_funding_screen_ui();
        self.update_payfrom_panels();
        self.refresh_funding_list();
        self.view.ui.screen = Route::PayFrom;
    }

pub fn on_change_open(&mut self) {
        self.view.ui.status = "".into();
        self.refresh_funding_list();
        self.update_change_label();
        // Logged AFTER resolution so `default=<choice>` reflects the
        // effective destination (an explicit pick if one was made this
        // session, else app-core's resolved default) — a screenshot-
        // independent way to assert change-default behavior in e2e.
        println!("cb: change-open default={}", self.view.ui.change_choice.clone());
        self.view.ui.screen = Route::Change;
    }

pub fn on_fund_build(&mut self) {
        if self.fees_gate_refuses("fund-build") {
            return;
        }
        // What is shown is what is built: an edit's refresh may still be due.
        self.refresh_compose_from("fund-build");
        let text = self.view.compose.compose_text.to_string();
        let private = self.view.compose.compose_private;
        let rate: f64 = self.view.compose.rate_text.trim().parse().unwrap_or(0.0);
        if text.is_empty() || rate <= 0.0 {
            self.view.ui.status = "empty note or bad fee rate".into();
            return;
        }
        if self.funding.is_none() || self.funding_coins.is_empty() {
            self.view.ui.status = "set an external wallet first".into();
            return;
        }
        if let Some(why) = self.external_problem() {
            self.view.ui.status = why;
            return;
        }
        // Exactly the chosen coins, the first of which a private note is bound to.
        let Ok(coins) = self.external_pick() else { return };
        let net = self.network;
        let to = self.to_address.clone();
        // Everyone in the To list, with the same gift for each.
        let extra_recipients: Vec<&str> = self.to_addresses_extra.iter().map(String::as_str).collect();
        let recipients = match app_core::compose::parse_dedupe_recipients(net, to.as_deref(), &extra_recipients) {
            Ok(rc) => rc,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        let recipient_addrs: Vec<String> =
            if recipients.len() >= 2 { recipients.iter().map(|rc| rc.address.clone()).collect() } else { Vec::new() };
        let gift = if recipients.is_empty() { 0 } else { self.compose_gift() };
        let chunk = self.store.as_ref().map(|st| st.chunk_size).unwrap_or(DEFAULT_CHUNK);
        // The funding wallet's own change, unless a custom address is chosen.
        let Ok(change) = self.external_change() else { return }; // `external_problem` says why
        let change_override = change.map(|r| r.spk);
        // A note to myself has the quantum layer if a key is saved.
        if !self.no_quantum_key_for_sign() {
            return;
        }
        if self.compose_oversize {
            self.view.ui.status = crate::copy::NOTE_TOO_LARGE.into();
            return;
        }
        if !self.view.ui.spend_enough {
            let short = &self.view.compose.shortfall_sats;
            self.view.ui.status = if short.is_empty() {
                "selected coins don't cover the note + fee".into()
            } else {
                crate::copy::external_coins_short(short)
            };
            return;
        }
        let src = self.funding.clone().unwrap();
        let change_index = self.funding_change_index;
        let plan =
            FundingPlan { source: &src, coins: &coins, change_index, fee_rate: rate, change_override };
        if self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false) {
            // Watch identity + funding wallet: PUBLIC note paid entirely by
            // the funding coins; both signatures happen externally. Frozen-
            // scan caveat: a rescan attributes an externally funded PUBLIC
            // note as received-from-funder — the local record keeps it own.
            if private {
                self.view.ui.status = "watch-only identities can only compose public notes".into();
                return;
            }
            let output_x = self.ident.as_ref().map(|i| i.output_x()).unwrap_or_default();
            let recipients_out: Vec<(Vec<u8>, u64)> = recipients.iter().map(|rc| (rc.spk.clone(), gift)).collect();
            match app_core::psbt_build::build_watch_funded_note_psbt_multi(
                &output_x, &plan, &text, &recipients_out, chunk, self.effective_lock_time(),
            ) {
                Ok(built) => {
                    let payload_outputs = built
                        .psbt
                        .unsigned_tx
                        .output
                        .iter()
                        .filter(|o| o.script_pubkey.is_op_return())
                        .count();
                    self.watch_spend = None;
                    self.watch_note = Some(WatchNote {
                        text: Zeroizing::new(text.clone()),
                        recipient: to.clone(),
                        recipients: recipient_addrs,
                        gift,
                        chunks: payload_outputs,
                        fee: built.fee,
                        change: 0, // funding change isn't an own coin
                        spent: Vec::new(),
                        funded: self.active_funding_pill(),
                        is_watch: true,
                        private: false,
                        dust_to_self: false,
                        change_spent: Vec::new(), // watch compose never spends change coins
                    });
                    let n = coins.len();
                    let nr = recipients.len();
                    let cost = format!(
                        "public note · fee {} sats · {n} funding input{} · sign with your external wallet{}",
                        built.fee,
                        if n == 1 { "" } else { "s" },
                        gift_cost_suffix(nr, gift),
                    );
                    // plans/PLAN-pnte-redesign.md: the note id IS the txid.
                    println!(
                        "cb: watch-note-build id={} txid={} fee={} chunks={payload_outputs} funded=1{}",
                        built.txid,
                        built.txid,
                        built.fee,
                        if nr >= 2 { format!(" recipients={nr}") } else { String::new() }
                    );
                    self.show_psbt_sign_screen(built, cost);
                }
                Err(e) => self.view.ui.status = format!("{e}").into(),
            }
            return;
        }
        let Some(identity) = self.ident.as_ref().and_then(|i| i.full()).map(|i| i.clone_fields()) else {
            self.view.ui.status = "no identity".into();
            return;
        };
        let np = NoteParams {
            identity: &identity,
            text: &text,
            private,
            recipient: None, // `recipients` below
            max_op_return_bytes: chunk,
            network: net,
        };
        match app_core::psbt_build::build_funding_psbt_multi(&plan, &np, &recipients, gift, self.effective_lock_time()) {
            Ok(built) => {
                let n = coins.len();
                let nr = recipients.len();
                let cost = format!(
                    "{} note · fee {} sats · {n} input{}{}",
                    if private { "private" } else { "public" },
                    built.fee,
                    if n == 1 { "" } else { "s" },
                    gift_cost_suffix(nr, gift),
                );
                let chunks = built.psbt.unsigned_tx.output.iter().filter(|o| o.script_pubkey.is_op_return()).count();
                println!("cb: fund-build ok recipients={nr} gift={gift} chunks={chunks}");
                self.watch_spend = None; // this sign screen serves external funding
                self.watch_note = Some(WatchNote {
                    text: Zeroizing::new(text),
                    recipient: to,
                    recipients: recipient_addrs,
                    gift,
                    chunks,
                    fee: built.fee,
                    change: 0, // funding change isn't an own coin
                    spent: Vec::new(),
                    funded: self.active_funding_pill(),
                    is_watch: false,
                    private,
                    dust_to_self: true,
                    change_spent: Vec::new(),
                });
                self.show_psbt_sign_screen(built, cost);
            }
            Err(e) => self.view.ui.status = format!("{e}").into(),
        }
    }

pub fn on_compose_send(&mut self) {
        // Async sign+broadcast (2026-07-16): re-entrancy guard so a
        // double-tap on Sign can't double-broadcast.
        if self.compose_busy {
            return;
        }
        // Scan-freshness gate — see on_sweep_send.
        if self.view.ui.wallet_scan_busy {
            println!("cb: sign-gate busy kind=compose");
            self.view.ui.status = "still syncing — one moment".into();
            return;
        }
        if self.fees_gate_refuses("compose") {
            return;
        }
        // Force a synchronous refresh before trusting `spend_enough`/
        // `compose_oversize` below (Android input-watchdog fix, 2026-09-15):
        // edit-driven refreshes are now debounced (~150ms, see `run()`'s
        // `on_compose_changed`/`on_pq_passphrase_changed` wiring), so a Sign
        // tap that lands inside that window would otherwise read a verdict
        // computed against STALE text. Re-running here is idempotent and
        // reads the CURRENT `Compose.compose-text` fresh, same as every
        // other `refresh_compose` call.
        self.refresh_compose_from("send");
        let text = self.view.compose.compose_text.to_string();
        let private = self.view.compose.compose_private;
        let rate: f64 = self.view.compose.rate_text.parse().unwrap_or(0.0);
        if text.is_empty() || rate <= 0.0 {
            self.view.ui.status = "empty note or bad fee rate".into();
            return;
        }
        // Back to the notebook, unless a custom address is chosen.
        let change_to = match self.change_paid_by("notebook") {
            Ok(to) => to.map(|r| r.address),
            Err(why) => {
                self.view.ui.status = why.words(self.network);
                return;
            }
        };
        let net = self.network;
        let to = self.to_address.clone();
        if self.base_url().is_none() {
            self.view.ui.status = "no Bitcoin node — set one in Settings".into();
            return;
        }
        // Never signed without the layer of a saved quantum key by oversight:
        // read it now if no tap has, or refuse.
        if !self.quantum_key_for_sign() {
            return;
        }
        if !self.view.ui.spend_enough {
            self.view.ui.status = "selected coins don't cover the note + fee".into();
            return;
        }
        if self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false) {
            // Watch compose: PUBLIC note as an external-sign PSBT over the
            // selected coins; recorded on broadcast like a keyed compose.
            if private {
                self.view.ui.status = "watch-only identities can only compose public notes".into();
                return;
            }
            let Some(src) = self.ident.as_ref().and_then(|i| i.watch_source()).cloned() else { return };
            let recipient = match to.as_deref() {
                Some(a) => match Recipient::parse(net, a) {
                    Ok(r) => Some(r),
                    Err(e) => {
                        self.view.ui.status = format!("{e}").into();
                        return;
                    }
                },
                None => None,
            };
            let gift = if recipient.is_some() {
                self.view.compose.gift_sats.trim().parse::<u64>().unwrap_or(DUST_SATS).max(DUST_SATS)
            } else {
                0
            };
            // Multi-recipient: the compose screen's extra To-chips, exactly
            // like the notebook path — a watch identity can't compose
            // PRIVATE notes at all (checked above), so no content-key/ECDH
            // concerns here; `public_multi_payloads`/`build_watch_note_psbt_
            // multi` hand-frame the same FLAG_MULTI body a keyed identity's
            // sealer would produce.
            let extra_recipients: Vec<&str> = self.to_addresses_extra.iter().map(String::as_str).collect();
            let recipients = match app_core::compose::parse_dedupe_recipients(net, to.as_deref(), &extra_recipients) {
                Ok(r) => r,
                Err(e) => {
                    self.view.ui.status = format!("{e}").into();
                    return;
                }
            };
            let recipients_out: Vec<(Vec<u8>, u64)> = recipients.iter().map(|r| (r.spk.clone(), gift)).collect();
            let recipient_addrs: Vec<String> =
                if recipients.len() >= 2 { recipients.iter().map(|r| r.address.clone()).collect() } else { Vec::new() };
            let Some(store) = self.store.as_ref() else { return };
            let sel: std::collections::HashSet<(String, u32)> =
                self.selected_coins.iter().cloned().collect();
            let nb = self.ident.as_ref().map(|i| i.index).unwrap_or(0);
            let coins: Vec<WatchCoin> = store
                .utxos
                .iter()
                .filter(|u| !u.pending_spend && sel.contains(&(u.txid.clone(), u.vout)))
                .map(|u| WatchCoin { txid: u.txid.clone(), vout: u.vout, value: u.value, chain: 0, index: nb })
                .collect();
            if coins.is_empty() {
                println!("cb: compose-send bail=no-coins src=watch");
                self.view.ui.status = crate::copy::NO_COINS_SELECTED.into();
                return;
            }
            let chunk = store.chunk_size;
            match build_watch_note_psbt_multi(
                &src, &coins, &text, &recipients_out, chunk, rate, self.effective_lock_time(),
            ) {
                Ok(built) => {
                    let payload_outputs = built
                        .psbt
                        .unsigned_tx
                        .output
                        .iter()
                        .filter(|o| o.script_pubkey.is_op_return())
                        .count();
                    self.watch_spend = None;
                    self.watch_note = Some(WatchNote {
                        text: Zeroizing::new(text.clone()),
                        recipient: to.clone(),
                        recipients: recipient_addrs,
                        gift,
                        chunks: payload_outputs,
                        fee: built.fee,
                        change: built.change,
                        spent: coins
                            .iter()
                            .map(|c| app_core::store::OutPointRef { txid: c.txid.clone(), vout: c.vout })
                            .collect(),
                        funded: None, // spends the notebook's own coins
                        is_watch: true,
                        private: false,
                        dust_to_self: false,
                        change_spent: Vec::new(), // watch compose never spends change coins
                    });
                    let n = recipients.len();
                    let cost = format!(
                        "public note · fee {} sats{} · sign with your external wallet",
                        built.fee,
                        gift_cost_suffix(n, gift)
                    );
                    // plans/PLAN-pnte-redesign.md: the note id IS the txid.
                    println!(
                        "cb: watch-note-build id={} txid={} fee={} chunks={payload_outputs}{}",
                        built.txid,
                        built.txid,
                        built.fee,
                        if n >= 2 { format!(" recipients={n}") } else { String::new() }
                    );
                    self.show_psbt_sign_screen(built, cost);
                }
                Err(e) => self.view.ui.status = format!("{e}").into(),
            }
            return;
        }
        let Some(identity) = self.ident.as_ref().and_then(|i| i.full()).map(|i| i.clone_fields()) else {
            self.view.ui.status = "no identity".into();
            return;
        };
        // Universal confirm screen (2026-07-17): stage A builds + signs
        // via the PURE `compose_note` (split out of `compose_and_record` —
        // see app-core/src/compose.rs) — no store mutation, so a Cancel on
        // screen 26 leaves zero trace. Stage B (`on_confirm_broadcast`)
        // calls `record_composed_note` + `save_store()` at the Broadcast
        // tap — exactly what `compose_and_record` used to do before its
        // own POST — then spawns the SAME broadcast worker below.
        let coins_vec = self.selected_coins.clone();
        let created_at = now();
        let gift_amount = to
            .as_ref()
            .map(|_| self.view.compose.gift_sats.trim().parse::<u64>().unwrap_or(DUST_SATS).max(DUST_SATS));
        // Multi-recipient (notebook-funded compose only, see State::
        // to_addresses_extra): the compose screen's removable To-chips,
        // beyond the primary `to`. Empty for every other pay-from source
        // and for watch-only (the picker's "+ Add recipient" affordance is
        // hidden there) — so this stays the exact single-recipient flow,
        // byte-identical, for every path but this one.
        let extra_recipients: Vec<&str> = self.to_addresses_extra.iter().map(String::as_str).collect();
        // Post-quantum layers (compose screen 6's Security section). Only
        // reachable when the section could even be showing — re-check
        // `pq_compose_eligible` rather than trusting the toggles blindly,
        // since Sign is a separate tap that could race a recipient/private
        // change made after the section last repainted.
        let pq_eligible = self.pq_compose_eligible();
        let pq_password = if pq_eligible && self.view.compose.pq_passphrase_enabled {
            // Wipe-on-drop from the first copy: it travels into app-core's
            // `ComposeRequest.pq_password` as this same `Zeroizing`.
            let p = Zeroizing::new(self.view.compose.pq_passphrase_text.as_str().to_string());
            if p.trim().is_empty() {
                self.view.ui.status = "enter a passphrase, or turn off the passphrase layer".into();
                return;
            }
            Some(p)
        } else {
            None
        };
        // Per-recipient ML-KEM (2026-09-06, plans/PLAN-graffito-multi-pq.md):
        // one `(alg, ek)` per directed recipient, in recipient order (to,
        // then extras) — or the single self-note imported key wrapped in a
        // length-1 Vec (see `ComposeRequest::pq_mlkem`'s doc).
        let pq_mlkem = match to.as_deref() {
            Some(_) if !(pq_eligible && self.view.compose.pq_mlkem_enabled) => None,
            Some(_) => {
                let addrs = self.compose_pq_recipient_addrs();
                match self.resolve_pq_mlkem_eks(&addrs) {
                    Ok(eks) => Some(eks),
                    Err(_) => {
                        self.view.ui.status = "couldn't read a recipient's quantum key — try again, or turn off quantum encryption".into();
                        return;
                    }
                }
            }
            // Self-note (plans/PLAN-graffito-self-pw.md): the imported quantum
            // key ONLY — never the notebook's seed-derived receive key
            // (see `pq_compose_eligible`'s doc), read above. Without the
            // layer only when it is off, or there is known to be no key.
            None if self.quantum_key_missing() => {
                self.view.ui.status = self.quantum_refusal().into();
                return;
            }
            None => {
                let kp = self.keys.pq_imported.as_ref().filter(|_| self.wants_quantum_key());
                kp.map(|kp| vec![(kp.alg(), kp.ek().to_vec())])
            }
        };
        let req = ComposeRequest {
            text: &text,
            private,
            recipient: to.as_deref(),
            extra_recipients: &extra_recipients,
            change_to: change_to.as_deref(),
            coins: (!coins_vec.is_empty()).then_some(coins_vec.as_slice()),
            fee_rate: rate,
            gift_amount,
            lock_time: self.lock_time_override_value(),
            now: created_at,
            pq_password,
            pq_pw_cost: self.pq_pw_cost,
            pq_mlkem,
        };
        // The security shape of what is about to be sealed — the e2e
        // suites assert on it (private/public, directed/multi, pw layer +
        // its cost, ML-KEM level(s)) instead of reading the form. `mlkem=`
        // is `none`, `MlKem<level>` for exactly one recipient (unchanged
        // format), or a comma-separated per-recipient list in recipient
        // order for 2+ (plans/PLAN-graffito-multi-pq.md's log contract).
        let mlkem_log = match req.pq_mlkem.as_ref() {
            None => "none".to_string(),
            Some(eks) if eks.len() == 1 => format!("{:?}", eks[0].0),
            Some(eks) => eks.iter().map(|(alg, _)| format!("{alg:?}")).collect::<Vec<_>>().join(","),
        };
        println!(
            "cb: compose-request private={} directed={} recipients={} pw={} cost={} mlkem={}",
            req.private,
            req.recipient.is_some(),
            req.recipient.is_some() as usize + req.extra_recipients.len(),
            req.pq_password.is_some(),
            req.pq_pw_cost.as_str(),
            mlkem_log,
        );
        let Some(store) = self.store.as_ref() else {
            self.view.ui.status = "no store".into();
            return;
        };
        match app_core::compose::compose_note(store, &identity, net, &req) {
            Ok(composed) => {
                let name = self.notebook_display_name(self.nb_index);
                let identity_addr = self.ident.as_ref().map(|i| i.address.clone()).unwrap_or_default();
                let prevouts = notebook_prevouts(
                    self.store.as_ref().unwrap(),
                    &identity_addr,
                    &name,
                    &composed.tx.spent_outpoints,
                );
                let (self_spks, spending_spks) = self.confirm_self_spks();
                let contact_name = |a: &str| -> Option<String> {
                    self.contacts.iter().find(|c| c.address == a && !c.name.is_empty()).map(|c| c.name.clone())
                };
                let recipient_name = to.as_deref().and_then(contact_name);
                // Multi-recipient: `composed.recipients` is only populated
                // (2+ entries) for an actual multi-recipient note — every
                // other compose (self or ordinary single-recipient) keeps
                // this empty and relies on `recipient`/`recipient_name`
                // above, unchanged.
                let recipients: Vec<(String, Option<String>)> =
                    composed.recipients.iter().map(|a| (a.clone(), contact_name(a))).collect();
                let ctx = app_core::confirm::ConfirmCtx {
                    network: app_core::derive::btc_network(net),
                    prevouts,
                    self_spks,
                    spending_spks,
                    expected_change: change_to.clone(),
                    recipient: to.clone(),
                    recipient_name,
                    recipients,
                    note_preview: Some(if private { "Private note (encrypted)".to_string() } else { text.clone() }),
                    tip_height: self.confirm_tip_height(),
                };
                let (fchange, ffee, fvsize) = (composed.tx.change, composed.tx.fee, composed.tx.vsize);
                let pending = PendingBroadcast {
                    kind: "compose",
                    raw_hex: composed.tx.raw_hex.clone(),
                    txid: composed.tx.txid_hex.clone(),
                    vsize: composed.tx.vsize,
                    context: note_context(to.is_some(), private, net),
                    return_screen: Route::Compose, // overwritten by show_confirm
                    payload: PendingPayload::Compose {
                        composed,
                        text: Zeroizing::new(text.clone()),
                        private,
                        change_to,
                        created_at,
                        to: to.clone(),
                    },
                };
                self.show_confirm(pending, ctx);
                note_subdust_fold_warn(&mut self.view, fchange, ffee, fvsize as u64, rate);
            }
            Err(e) => {
                println!("cb: compose err={e}");
                self.view.ui.status = format!("{e}").into();
            }
        }
    }

pub fn on_spending_compose_send(&mut self) {
        if self.compose_busy {
            return;
        }
        // Scan-freshness gate — see on_sweep_send.
        if self.view.ui.wallet_scan_busy {
            println!("cb: sign-gate busy kind=spending-compose");
            self.view.ui.status = "still syncing — one moment".into();
            return;
        }
        if self.fees_gate_refuses("spending-compose") {
            return;
        }
        let text = self.view.compose.compose_text.to_string();
        let private = self.view.compose.compose_private;
        let rate: f64 = self.view.compose.rate_text.trim().parse().unwrap_or(0.0);
        if text.is_empty() || rate <= 0.0 {
            self.view.ui.status = "empty note or bad fee rate".into();
            return;
        }
        let net = self.network;
        if self.base_url().is_none() {
            self.view.ui.status = "no Bitcoin node — set one in Settings".into();
            return;
        }
        if !self.other_payer_may_build("spending") {
            return;
        }
        let to = self.to_address.clone();
        let recipient = match to.as_deref() {
            Some(a) => match Recipient::parse(net, a) {
                Ok(r) => Some(r),
                Err(e) => {
                    self.view.ui.status = format!("{e}").into();
                    return;
                }
            },
            None => None,
        };
        // Multi-recipient: the compose screen's extra To-chips — dropped
        // silently on this path before (Sal's report); now built the SAME
        // way the notebook path builds them (`compose::compose_note`).
        let extra_recipients: Vec<&str> = self.to_addresses_extra.iter().map(String::as_str).collect();
        let recipients = match app_core::compose::parse_dedupe_recipients(net, to.as_deref(), &extra_recipients) {
            Ok(r) => r,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        let recipient_addrs: Vec<String> =
            if recipients.len() >= 2 { recipients.iter().map(|r| r.address.clone()).collect() } else { Vec::new() };
        let change_to = match self.change_paid_by("spending") {
            Ok(to) => to,
            Err(why) => {
                self.view.ui.status = why.words(net);
                return;
            }
        };
        let change_raw = change_to.as_ref().map(|r| r.address.clone()).unwrap_or_default();
        let change_override = change_to.map(|r| r.spk);
        let Some(source) = self.spending_source.clone() else {
            self.view.ui.status = "spending wallet not scanned yet".into();
            return;
        };
        if self.spending_coins.is_empty() {
            self.view.ui.status = "spending wallet has no coins — fund it from Settings".into();
            return;
        }
        // Spend exactly the coins selected in the funding screen's coin
        // control — same `selected_coins`/`coins_overridden` state the
        // notebook path uses; unselected defaults to every scanned coin
        // (matches the live preview in `spending_compose_ui`).
        let spending_sel: std::collections::HashSet<(String, u32)> = if self.coins_overridden {
            self.selected_coins.iter().cloned().collect()
        } else {
            self.spending_coins.iter().map(|c| (c.txid.clone(), c.vout)).collect()
        };
        let selected_spending_coins: Vec<app_core::funding::FundingUtxo> = self
            .spending_coins
            .iter()
            .filter(|c| spending_sel.contains(&(c.txid.clone(), c.vout)))
            .cloned()
            .collect();
        if selected_spending_coins.is_empty() {
            println!("cb: compose-send bail=no-coins src=spending");
            self.view.ui.status = crate::copy::NO_COINS_SELECTED.into();
            return;
        }
        let Some(material_str) = self.seed_for("send-spending") else {
            self.view.ui.status = "no identity".into();
            return;
        };
        let Ok(key_material) = parse_key_material(&material_str, net) else {
            self.view.ui.status = "identity parse failed".into();
            return;
        };
        let account = self.account;
        let Some(identity) = self.ident.as_ref().and_then(|i| i.full()).map(|i| i.clone_fields()) else {
            self.view.ui.status = "no identity".into();
            return;
        };
        let Some(change_index) = self.store.as_ref().map(|st| st.spending.next_change) else { return };
        let chunk = self.store.as_ref().map(|st| st.chunk_size).unwrap_or(DEFAULT_CHUNK);
        let gift = if recipient.is_some() {
            self.view.compose.gift_sats.trim().parse::<u64>().unwrap_or(DUST_SATS).max(DUST_SATS)
        } else {
            0
        };
        let plan = FundingPlan {
            source: &source,
            coins: &selected_spending_coins,
            change_index,
            fee_rate: rate,
            change_override,
        };
        let np = NoteParams {
            identity: &identity,
            text: &text,
            private,
            recipient: recipient.as_ref(),
            max_op_return_bytes: chunk,
            network: net,
        };
        let built = if recipients.len() >= 2 {
            app_core::psbt_build::build_funding_psbt_multi(&plan, &np, &recipients, gift, self.effective_lock_time())
        } else {
            app_core::psbt_build::build_funding_psbt_amount(&plan, &np, gift, self.effective_lock_time())
        };
        let built = match built {
            Ok(b) => b,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        let mut psbt = built.psbt.clone();
        match app_core::psbt_build::sign_own_wpkh_inputs(
            &mut psbt,
            &key_material,
            net,
            account,
            &selected_spending_coins,
        ) {
            Ok(n) if n > 0 => {}
            Ok(_) => {
                self.view.ui.status = "no spending-wallet inputs signed".into();
                return;
            }
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        // Captured before `finalize_extract` consumes the PSBT — used below
        // to drop the just-spent coins from the runtime cache the moment the
        // broadcast succeeds (finding 1: a second compose in the same
        // session must never see an already-spent UTXO).
        let spent_outpoints: Vec<(String, u32)> = psbt
            .unsigned_tx
            .input
            .iter()
            .map(|inp| (inp.previous_output.txid.to_string(), inp.previous_output.vout))
            .collect();
        let (raw, txid, vsize) = match finalize_extract(psbt) {
            Ok(x) => x,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        // Universal confirm screen (2026-07-17): nothing is recorded here —
        // that was already true before this refactor (unlike the notebook
        // path) — so stage A just hands the signed tx to the confirm
        // screen. Stage B (`on_confirm_broadcast`) is this exact
        // thread-spawn, moved verbatim to the Broadcast tap.
        let built_fee = built.fee;
        let built_change = built.change;
        let (mut self_spks, mut spending_spks) = self.confirm_self_spks();
        // A custom change override leaves the wallet entirely (classified
        // via `expected_change`, not self); the default spending-wallet
        // change address is freshly derived and not yet "used" bookkeeping,
        // so it must be added on top of `confirm_self_spks`'s set.
        let expected_change = if !change_raw.is_empty() {
            Some(change_raw.clone())
        } else {
            if built_change > 0 {
                if let Ok(d) = source.derive(1, change_index) {
                    self_spks.push(d.spk.clone());
                    spending_spks.push(d.spk);
                }
            }
            None
        };
        let mut prevouts: HashMap<String, app_core::confirm::PrevoutInfo> = HashMap::new();
        for c in &selected_spending_coins {
            prevouts.insert(
                format!("{}:{}", c.txid, c.vout),
                app_core::confirm::PrevoutInfo {
                    value: c.value,
                    address: Some(c.address.clone()),
                    source: "Spending wallet".to_string(),
                },
            );
        }
        let recipient_name = to.as_deref().and_then(|a| {
            self.contacts.iter().find(|c| c.address == a && !c.name.is_empty()).map(|c| c.name.clone())
        });
        let contact_name = |a: &str| -> Option<String> {
            self.contacts.iter().find(|c| c.address == a && !c.name.is_empty()).map(|c| c.name.clone())
        };
        let confirm_recipients: Vec<(String, Option<String>)> =
            recipient_addrs.iter().map(|a| (a.clone(), contact_name(a))).collect();
        let ctx = app_core::confirm::ConfirmCtx {
            network: app_core::derive::btc_network(net),
            prevouts,
            self_spks,
            spending_spks,
            expected_change,
            recipient: to.clone(),
            recipient_name,
            recipients: confirm_recipients,
            note_preview: Some(if private { "Private note (encrypted)".to_string() } else { text.clone() }),
            tip_height: self.confirm_tip_height(),
        };
        let pending = PendingBroadcast {
            kind: "compose-spending",
            raw_hex: raw,
            txid,
            vsize,
            context: note_context(to.is_some(), private, net),
            return_screen: Route::Compose, // overwritten by show_confirm
            payload: PendingPayload::ComposeSpending {
                text: Zeroizing::new(text.clone()),
                private,
                to: to.clone(),
                recipients: recipient_addrs,
                gift,
                built_fee,
                built_change,
                spent_outpoints,
                change_index,
                change_raw,
                source,
            },
        };
        self.show_confirm(pending, ctx);
        note_subdust_fold_warn(&mut self.view, built_change, built_fee, vsize as u64, rate);
    }

pub fn on_compose_send_mixed(&mut self) {
        if self.compose_busy {
            return;
        }
        // Scan-freshness gate — see on_sweep_send.
        if self.view.ui.wallet_scan_busy {
            println!("cb: sign-gate busy kind=mixed-compose");
            self.view.ui.status = "still syncing — one moment".into();
            return;
        }
        if self.fees_gate_refuses("mixed-compose") {
            return;
        }
        let text = self.view.compose.compose_text.to_string();
        let private = self.view.compose.compose_private;
        let rate: f64 = self.view.compose.rate_text.trim().parse().unwrap_or(0.0);
        if text.is_empty() || rate <= 0.0 {
            self.view.ui.status = "empty note or bad fee rate".into();
            return;
        }
        if self.ident.as_ref().map(|i| i.is_watch()).unwrap_or(false) {
            self.view.ui.status = "watch-only identities can't mix sources".into();
            return;
        }
        let net = self.network;
        if self.base_url().is_none() {
            self.view.ui.status = "no Bitcoin node — set one in Settings".into();
            return;
        }
        if !self.other_payer_may_build(MIX) {
            return;
        }
        let to = self.to_address.clone();
        let recipient = match to.as_deref() {
            Some(a) => match Recipient::parse(net, a) {
                Ok(r) => Some(r),
                Err(e) => {
                    self.view.ui.status = format!("{e}").into();
                    return;
                }
            },
            None => None,
        };
        let gift = if recipient.is_some() {
            self.view.compose.gift_sats.trim().parse::<u64>().unwrap_or(DUST_SATS).max(DUST_SATS)
        } else {
            0
        };
        // Multi-recipient: the compose screen's extra To-chips — dropped
        // silently on this path before (Sal's report); now built the SAME
        // way the notebook path builds them.
        let extra_recipients: Vec<&str> = self.to_addresses_extra.iter().map(String::as_str).collect();
        let recipients = match app_core::compose::parse_dedupe_recipients(net, to.as_deref(), &extra_recipients) {
            Ok(r) => r,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        let recipient_addrs: Vec<String> =
            if recipients.len() >= 2 { recipients.iter().map(|r| r.address.clone()).collect() } else { Vec::new() };
        let Some(identity) = self.ident.as_ref().and_then(|i| i.full()).map(|i| i.clone_fields()) else {
            self.view.ui.status = "no identity".into();
            return;
        };
        let notebook_spk = p2tr_script_pubkey(&identity.output_x);

        // Coins + wallets + change resolution come from the SAME args-builder
        // the compose preview (`mixed_compose_ui`) dry-runs — the shared seam
        // that makes preview and send structurally identical (TestFlight
        // build-20 fix, 2026-07-18).
        let MixedComposeArgs { coins, wallets_map, change_spks, change_default, change_override, change_index } =
            match self.mixed_compose_args() {
                Ok(a) => a,
                Err(e) => {
                    self.view.ui.status = e.into();
                    return;
                }
            };

        if coins.is_empty() {
            println!("cb: compose-send bail=no-coins src=mixed");
            self.view.ui.status = crate::copy::NO_COINS_SELECTED.into();
            return;
        }
        // A change-ONLY selection is single-source by `spans_multiple_wallets`'s
        // count (one distinct `CoinSource::Change`), but there IS no other
        // Sign button for it — taproot-change unit 5 — so it must still
        // route here rather than bounce with "use the Sign button on that
        // source instead".
        let has_change = coins.iter().any(|c| matches!(c.source, app_core::mixed::CoinSource::Change));
        if !has_change && !app_core::mixed::spans_multiple_wallets(&coins) {
            println!("cb: compose-send bail=single-source src=mixed");
            self.view.ui.status = "selection is single-source — use the Sign button on that source instead".into();
            return;
        }
        let chunk = self.store.as_ref().map(|st| st.chunk_size).unwrap_or(DEFAULT_CHUNK);

        // plans/PLAN-pnte-redesign.md: a private body's AAD binds the tx's FIRST
        // input's outpoint, not a synthetic id — `coins[0]` becomes that
        // input by construction (`assemble_mixed_note_psbt_multi_ext`
        // iterates `coins` in caller order with no reordering), so it's
        // known before the tx itself is built. `coins` was checked
        // non-empty above.
        let outpoint: [u8; 36] = {
            let c = &coins[0];
            let mut txid = [0u8; 32];
            if let Err(e) = hex::decode_to_slice(&c.txid, &mut txid) {
                self.view.ui.status = format!("bad coin txid: {e}").into();
                return;
            }
            txid.reverse();
            app_core::notes_core::tx::outpoint_bytes(&app_core::notes_core::tx::Utxo {
                txid,
                vout: c.vout,
                value: c.value,
            })
        };

        // Fresh one-shot content key for a private multi-recipient body
        // (notes-core's hybrid seal) — OS TRNG, never persisted/logged,
        // zeroized immediately after use, same convention `compose_note`
        // (the notebook path) follows. Unused (and not drawn) for 0/1
        // recipients — `sealed_note_payloads_multi` ignores it there too.
        let payloads_and_spks = if recipients.len() >= 2 {
            let content_key = match app_core::compose::fresh_content_key() {
                Ok(k) => k,
                Err(e) => {
                    self.view.ui.status = format!("{e}").into();
                    return;
                }
            };
            let mut content_key = content_key;
            let result = app_core::notes_core::bundle::sealed_note_payloads_multi(
                &identity, &text, private, &recipients, outpoint, content_key, chunk,
            );
            content_key.zeroize();
            result.map_err(app_core::Error::from)
        } else {
            app_core::notes_core::bundle::sealed_note_payloads(
                &identity, &text, private, recipient.as_ref(), outpoint, chunk,
            )
            .map(|(p, spk)| (p, spk.into_iter().collect::<Vec<Vec<u8>>>()))
            .map_err(app_core::Error::from)
        };
        let (payloads, recipient_spks) = match payloads_and_spks {
            Ok(p) => p,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        let recipients_out: Vec<(Vec<u8>, u64)> = recipient_spks.into_iter().map(|spk| (spk, gift)).collect();

        let mut built = match app_core::mixed::assemble_mixed_note_psbt_multi_ext(
            &coins,
            notebook_spk,
            self.spending_source.as_ref(),
            &wallets_map,
            &change_spks,
            &payloads,
            &recipients_out,
            &change_default,
            change_override,
            change_index,
            rate,
            self.effective_lock_time(),
        ) {
            Ok(b) => b,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };

        // Sign our own inputs regardless of kind — a no-op (Ok(0)) for
        // whichever kind isn't present in this selection.
        if let Err(e) =
            app_core::psbt_build::sign_own_taproot_inputs(&mut built.psbt, &identity.output_x, &identity.tweaked_seckey)
        {
            self.view.ui.status = format!("{e}").into();
            return;
        }
        // Taproot CHANGE-chain owners (unit 5): group the selected coins by
        // UNIQUE chain-1 index and sign each owner's inputs with its OWN
        // tweaked key — exactly unit 4's `build_sweep_confirm` change-idents
        // loop, at the PSBT level. `realize_change`'s `AppIdentity` (and its
        // `Zeroizing` leaf secret) drops — and zeroizes — at the end of each
        // loop iteration, never escaping this scope.
        if has_change {
            let Some(material_str) = self.seed_for("sign-change") else {
                self.view.ui.status = "no identity".into();
                return;
            };
            let Ok(key_material) = parse_key_material(&material_str, net) else {
                self.view.ui.status = "identity parse failed".into();
                return;
            };
            let mut seen_idx: Vec<u32> = Vec::new();
            for c in coins.iter().filter(|c| matches!(c.source, app_core::mixed::CoinSource::Change)) {
                if seen_idx.contains(&c.index) {
                    continue;
                }
                seen_idx.push(c.index);
                let owner = match realize_change(&key_material, net, self.account, c.index) {
                    Ok(o) => o,
                    Err(e) => {
                        self.view.ui.status = format!("{e}").into();
                        return;
                    }
                };
                let Some(owner_identity) = owner.full() else {
                    self.view.ui.status = "change-chain identity has no key".into();
                    return;
                };
                if let Err(e) = app_core::psbt_build::sign_own_taproot_inputs(
                    &mut built.psbt, &owner_identity.output_x, &owner_identity.tweaked_seckey,
                ) {
                    self.view.ui.status = format!("{e}").into();
                    return;
                }
            }
        }
        let spending_funding_utxos = app_core::mixed::spending_funding_utxos(&coins);
        if !spending_funding_utxos.is_empty() {
            let Some(material_str) = self.seed_for("sign-spending") else {
                self.view.ui.status = "no identity".into();
                return;
            };
            let Ok(key_material) = parse_key_material(&material_str, net) else {
                self.view.ui.status = "identity parse failed".into();
                return;
            };
            if let Err(e) = app_core::psbt_build::sign_own_wpkh_inputs(
                &mut built.psbt, &key_material, net, self.account, &spending_funding_utxos,
            ) {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        }

        let notebook_spent: Vec<app_core::store::OutPointRef> = coins
            .iter()
            .filter(|c| matches!(c.source, app_core::mixed::CoinSource::Notebook))
            .map(|c| app_core::store::OutPointRef { txid: c.txid.clone(), vout: c.vout })
            .collect();
        // Taproot CHANGE-chain coins ridden as inputs (unit 5): NOT part of
        // `store.utxos` (they live in `State.change_coins`, a separate
        // per-account pool), so they're tracked as their own (txid, vout)
        // list — same shape+timing as `SweepSnapshot.change_spent` (unit 4):
        // pruned from `State.change_coins` only on broadcast SUCCESS.
        let change_spent: Vec<(String, u32)> = coins
            .iter()
            .filter(|c| matches!(c.source, app_core::mixed::CoinSource::Change))
            .map(|c| (c.txid.clone(), c.vout))
            .collect();
        let has_external = coins.iter().any(|c| matches!(c.source, app_core::mixed::CoinSource::Wallet(_)));
        // Input-anchored skip (2026-07-18 dust-skip rework; extended to
        // Change by taproot-change unit 5): mirrors
        // `assemble_mixed_note_psbt`'s own `has_self_input` condition
        // exactly, so a bumped/re-read `WatchNote`'s change-vout math
        // (`wn.dust_to_self`) stays byte-true to what the built tx actually
        // contains.
        let has_notebook_input = !notebook_spent.is_empty() || !change_spent.is_empty();

        if has_external {
            // Our own inputs are already signed above; export for the
            // external wallet to complete its own via screens 13/14.
            self.watch_spend = None;
            self.watch_note = Some(WatchNote {
                text: Zeroizing::new(text.clone()),
                recipient: to.clone(),
                recipients: recipient_addrs.clone(),
                gift,
                chunks: payloads.len(),
                fee: built.fee,
                change: built.change,
                spent: notebook_spent,
                funded: Some("mixed".to_string()),
                is_watch: false,
                private,
                dust_to_self: !has_notebook_input,
                change_spent: change_spent.clone(),
            });
            let n = coins.len();
            let nr = recipients.len();
            let sources: std::collections::HashSet<&str> =
                self.mixed_selected.iter().map(|(src, _, _)| src.as_str()).collect();
            println!(
                "cb: compose-mixed build txid={} fee={} inputs={n} sources={} external=1{}",
                built.txid,
                built.fee,
                sources.len(),
                if nr >= 2 { format!(" recipients={nr}") } else { String::new() }
            );
            // `today's copy` here never mentioned the gift at all (even for
            // a single recipient) — preserved for nr <= 1; nr >= 2 appends
            // the ×N total (Sal, 2026-07-19).
            let cost = format!(
                "mixed source · fee {} sats · {n} input{}{} · sign with your external wallet",
                built.fee,
                if n == 1 { "" } else { "s" },
                if nr >= 2 { gift_cost_suffix(nr, gift) } else { String::new() }
            );
            self.show_psbt_sign_screen(built, cost);
            return;
        }

        // No external coin: finalize + hand off to the universal confirm
        // screen. Nothing is recorded here — same "safe to retry from
        // compose on failure" shape as the spending path; stage B
        // (`on_confirm_broadcast`) is this exact thread-spawn, moved
        // verbatim to the Broadcast tap.
        let psbt = built.psbt.clone();
        let (raw, txid, vsize) = match finalize_extract(psbt) {
            Ok(x) => x,
            Err(e) => {
                self.view.ui.status = format!("{e}").into();
                return;
            }
        };
        let spent_spending: Vec<(String, u32)> = coins
            .iter()
            .filter(|c| matches!(c.source, app_core::mixed::CoinSource::Spending))
            .map(|c| (c.txid.clone(), c.vout))
            .collect();
        let spending_source = self.spending_source.clone();
        let built_fee = built.fee;
        let built_change = built.change;
        let payloads_len = payloads.len();
        // `recipients` (the full parsed list, not the "empty means single"
        // `recipient_addrs`) already carries the exact recipient OUTPUT
        // count for every case (0 self-note / 1 ordinary / N multi).
        let recipient_count = recipients.len();

        let identity_addr = self.ident.as_ref().map(|i| i.address.clone()).unwrap_or_default();
        let name = self.notebook_display_name(self.nb_index);
        let mut prevouts: HashMap<String, app_core::confirm::PrevoutInfo> = HashMap::new();
        for c in &coins {
            let key = format!("{}:{}", c.txid, c.vout);
            match &c.source {
                app_core::mixed::CoinSource::Notebook => {
                    prevouts.insert(
                        key,
                        app_core::confirm::PrevoutInfo {
                            value: c.value,
                            address: Some(identity_addr.clone()),
                            source: format!("Notebook · {name}"),
                        },
                    );
                }
                app_core::mixed::CoinSource::Spending => {
                    let addr = self
                        .spending_coins
                        .iter()
                        .find(|sc| sc.txid == c.txid && sc.vout == c.vout)
                        .map(|sc| sc.address.clone());
                    prevouts.insert(
                        key,
                        app_core::confirm::PrevoutInfo {
                            value: c.value,
                            address: addr,
                            source: "Spending wallet".to_string(),
                        },
                    );
                }
                // Taproot CHANGE-chain coin (unit 5): same account, chain 1
                // — tagged "Change" (mirrors the sweep confirm's own
                // `source: "Change"` label from unit 4).
                app_core::mixed::CoinSource::Change => {
                    let addr = self
                        .change_coins
                        .iter()
                        .find(|cc| cc.txid == c.txid && cc.vout == c.vout)
                        .map(|cc| cc.address.clone());
                    prevouts.insert(
                        key,
                        app_core::confirm::PrevoutInfo { value: c.value, address: addr, source: "Change".to_string() },
                    );
                }
                // Unreachable here: `has_external` (Wallet(_) coins present)
                // returned above via the external-sign screen instead.
                app_core::mixed::CoinSource::Wallet(_) => {}
            }
        }
        let (mut self_spks, mut spending_spks) = self.confirm_self_spks();
        // A custom change override (screen 21 "custom") leaves the wallet
        // entirely; the default spending-wallet change address is freshly
        // derived and not yet "used" bookkeeping, so — like the spending
        // path — it must be added on top of `confirm_self_spks`'s set. A
        // notebook-default change needs no augmentation (already covered).
        let custom = self.typed_change();
        let expected_change = if custom.is_some() {
            custom
        } else {
            if change_default == app_core::mixed::ChangeDefault::Spending && built_change > 0 {
                if let Some(src) = self.spending_source.as_ref() {
                    if let Ok(d) = src.derive(1, change_index) {
                        self_spks.push(d.spk.clone());
                        spending_spks.push(d.spk);
                    }
                }
            }
            None
        };
        let recipient_name = to.as_deref().and_then(|a| {
            self.contacts.iter().find(|c| c.address == a && !c.name.is_empty()).map(|c| c.name.clone())
        });
        let contact_name = |a: &str| -> Option<String> {
            self.contacts.iter().find(|c| c.address == a && !c.name.is_empty()).map(|c| c.name.clone())
        };
        let confirm_recipients: Vec<(String, Option<String>)> =
            recipient_addrs.iter().map(|a| (a.clone(), contact_name(a))).collect();
        let ctx = app_core::confirm::ConfirmCtx {
            network: app_core::derive::btc_network(net),
            prevouts,
            self_spks,
            spending_spks,
            expected_change,
            recipient: to.clone(),
            recipient_name,
            recipients: confirm_recipients,
            note_preview: Some(if private { "Private note (encrypted)".to_string() } else { text.clone() }),
            tip_height: self.confirm_tip_height(),
        };
        let pending = PendingBroadcast {
            kind: "compose-mixed",
            raw_hex: raw,
            txid,
            vsize,
            context: note_context(to.is_some(), private, net),
            return_screen: Route::Compose, // overwritten by show_confirm
            payload: PendingPayload::ComposeMixed {
                text: Zeroizing::new(text.clone()),
                private,
                to: to.clone(),
                recipients: recipient_addrs,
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
            },
        };
        self.show_confirm(pending, ctx);
        note_subdust_fold_warn(&mut self.view, built_change, built_fee, vsize as u64, rate);
    }

pub fn on_set_compose_locktime(&mut self, mode: String, height: String) {
        let Some(policy) = parse_locktime_mode(mode.as_str(), height.as_str()) else {
            println!("cb: compose-locktime err=range");
            self.view.ui.status = "locktime must be a block height below 500000000".into();
            return;
        };
        self.tx_lock_time_override = Some(policy);
        let effective = self.effective_lock_time();
        println!("cb: compose-locktime {} effective={effective} ok", policy.as_str());
        self.refresh_compose_locktime_panel();
        self.view.ui.status = "".into();
    }
}

/// "Standard" / "Strong" / "Maximum" — the passphrase status-strip pill's
/// short label (`pq_pw_cost.as_str()` is the lowercase wire form used in
/// `cb:` lines and config.json; this is the ONE display-cased spot).
pub fn pw_cost_short(cost: app_core::notes_core::pq::PwCost) -> &'static str {
    use app_core::notes_core::pq::PwCost;
    match cost {
        PwCost::Standard => "Standard",
        PwCost::Strong => "Strong",
        PwCost::Maximum => "Maximum",
    }
}

/// "512" / "768" / "1024" — the quantum status-strip pill's short label
/// (`MlKemLevel::name()` returns the longer "ML-KEM-768" form).
pub fn pq_level_short(level: app_core::passphrase::MlKemLevel) -> &'static str {
    use app_core::passphrase::MlKemLevel;
    match level {
        MlKemLevel::MlKem512 => "512",
        MlKemLevel::MlKem768 => "768",
        MlKemLevel::MlKem1024 => "1024",
    }
}

/// Caption under the "Unlock cost" pills — the Argon2id parameters in plain
/// words. Memory is the attacker-facing number: every guess has to fill it.
pub fn pw_cost_caption(cost: app_core::notes_core::pq::PwCost) -> String {
    use app_core::notes_core::pq::PwCost;
    let (t, _, _) = cost.params();
    let mib = cost.mib();
    match cost {
        PwCost::Standard => format!("Argon2id, {mib} MiB × {t} passes — quick to unlock; each guess an attacker makes costs the same memory and time. No extra on-chain bytes or fee."),
        PwCost::Strong => format!("Argon2id, {mib} MiB × {t} passes — about a second to unlock on a phone. Recommended. No extra on-chain bytes or fee."),
        PwCost::Maximum => format!("Argon2id, {mib} MiB × {t} passes — a few seconds to unlock, and the most any guess can cost an attacker. No extra on-chain bytes or fee."),
    }
}

#[cfg(test)]
mod cost_total_with_gift_tests {
    use super::*;

    /// Fee 360 + folded 227 (= 587 byte-true fee) + one 330-sat gift = 917;
    /// `ui.cost_total` keeps meaning fee + fold only.
    #[test]
    fn card_total_includes_the_gift_and_cost_total_does_not() {
        let mut v = crate::Views::default();
        set_cost_card(&mut v, String::new(), "~360 sats".into(), "+330 sats".into(), String::new(), Some((227, 587)), 1, 587, 330);
        assert_eq!(v.compose.cost_total_with_gift, "~917 sats");
        assert_eq!(v.compose.gift_recipient_count, 1);
        assert_eq!(v.ui.cost_total, "~587 sats");
        // No fold, two recipients at 330 each, fee 1,200: thousands separator.
        set_cost_card(&mut v, String::new(), "~1,200 sats".into(), "2 × 330 = 660 sats".into(), String::new(), None, 2, 1_200, 660);
        assert_eq!(v.compose.cost_total_with_gift, "~1,860 sats");
        assert_eq!(v.compose.gift_recipient_count, 2);
        assert_eq!(v.ui.cost_total, "");
        // A self-note has no gift: the total is just the fee.
        set_cost_card(&mut v, String::new(), "~151 sats".into(), String::new(), String::new(), None, 0, 151, 0);
        assert_eq!(v.compose.cost_total_with_gift, "~151 sats");
        set_cost_status(&mut v, "x".into());
        assert_eq!(v.compose.cost_total_with_gift, "");
        assert_eq!(v.compose.gift_recipient_count, 0);
    }
}
