//! Small pure helpers shared across screens — moved out of `lib.rs` verbatim (U4,
//! plans/PLAN-graffito-app-arch.md).

use crate::app::*;
use app_core::chain::NodeCreds;

/// The ONE way a store reaches disk (audit M1). `Store::save` writes a temp
/// file and renames it over the target, so the backup-exclusion flag — which
/// lives on the file, not the path — is destroyed on every save and has to be
/// re-applied here. Routing every write through this is what keeps decrypted
/// note text out of unencrypted device backups; a `store.save(...)` called
/// directly would silently re-enrol that notebook.
///
/// Save failures stay swallowed, exactly as every call site already did:
/// the store is a chain-derived cache, and a failed write leaves the previous
/// file intact (temp-then-rename).
pub fn save_store_file(host: &dyn crate::Host, store: &app_core::store::Store, path: &std::path::Path) {
    #[cfg(test)]
    counters::STORE_SAVES.with(|c| c.set(c.get() + 1));
    if store.save(path).is_ok() {
        host.exclude_from_backup(path);
    }
}

/// "tb1p2ylq…q7ax" — the row/label short form of an address.
pub fn addr_short(a: &str) -> String {
    if a.len() > 14 {
        format!("{}…{}", &a[..9], &a[a.len() - 4..])
    } else {
        a.to_string()
    }
}

pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Unix MILLISECONDS — the clock for contacts-tombstones' `updated_at`/
/// `deleted_at` timestamps (`app_core::contacts` needs finer resolution
/// than `now()`'s seconds so two touches in the same second still order
/// correctly). The only place this crate calls `SystemTime::now()` for
/// that feature — every `app_core::contacts` function stays clock-free
/// and takes timestamps as parameters (see that module's doc for the
/// cross-device wall-clock assumption this relies on).
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub fn spendable_inputs(store: &Store) -> Vec<app_core::store::TxInput> {
    store
        .utxos
        .iter()
        .filter(|u| !u.pending_spend)
        .map(|u| app_core::store::TxInput { txid: u.txid.clone(), vout: u.vout, value: u.value })
        .collect()
}

/// "R.R sat/vB · F sats" (or just "F sats" without a known vsize).
pub fn fee_line_str(fee: Option<u64>, vsize: Option<u64>) -> String {
    match (fee, vsize) {
        (Some(f), Some(v)) if v > 0 => format!("{:.1} sat/vB · {f} sats", f as f64 / v as f64),
        (Some(f), _) => format!("{f} sats"),
        _ => "—".into(),
    }
}

/// "replaced N×" when a tx was RBF-bumped (>1 txids), else empty.
pub fn replaced_label(txid_count: usize) -> String {
    if txid_count > 1 {
        format!("replaced {}×", txid_count - 1)
    } else {
        String::new()
    }
}

/// Activity's funding-source pill (funding-unification M3): `NoteRecord.
/// funded_by` is `Some("spending")` for the internal BIP-84 spending
/// wallet or `Some("wallet:<label>")` for an external funding wallet;
/// `None` (every pre-M3 record, and every notebook-funded note) shows no
/// pill at all — byte-identical to today's Activity row.
pub fn funded_pill(funded_by: Option<&str>) -> String {
    match funded_by {
        Some("spending") => "spending wallet".to_string(),
        Some(s) => s.strip_prefix("wallet:").map(str::to_string).unwrap_or_default(),
        None => String::new(),
    }
}

/// "New fee ~N sats (+D)" for a proposed rate over a tx of `vsize`.
pub fn new_fee_line(rate: f64, vsize: u64, old_fee: u64) -> String {
    let new_fee = (rate * vsize as f64).ceil() as u64;
    let delta = new_fee.saturating_sub(old_fee);
    format!("New fee ~{new_fee} sats  (+{delta} over current)")
}

/// Current rate (sat/vB), fee, vsize for a pending tx referenced by the
/// activity list (note_id if is_note, else txid).
pub fn tx_rate(store: &Store, ref_id: &str, is_note: bool) -> Option<(f64, u64, u64)> {
    if is_note {
        let n = store.notes.iter().find(|n| n.note_id == ref_id)?;
        let (f, v) = (n.fee?, n.vsize?);
        (v > 0).then(|| (f as f64 / v as f64, f, v))
    } else {
        let t = store.txs.iter().find(|t| t.txids.iter().any(|x| x == ref_id))?;
        (t.vsize > 0).then(|| (t.fee as f64 / t.vsize as f64, t.fee, t.vsize))
    }
}

/// Graffito companion note.html permalink, or empty on regtest.
pub fn note_web_url(network: Network, address: &str, note_id: &str) -> String {
    match network {
        Network::Regtest => String::new(),
        net => format!(
            "https://byteapps.com/graffito/companion/note.html?address={address}&network={}&note={note_id}",
            net.as_str()
        ),
    }
}

pub fn normalize_addr(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if let Some(rest) = s.strip_prefix("bitcoin:").or_else(|| s.strip_prefix("BITCOIN:")) {
        s = rest.to_string();
    }
    if let Some(q) = s.find('?') {
        s.truncate(q);
    }
    s
}

/// Group digits with thousands separators: 143473 → "143,473".
pub fn commas(n: u64) -> String {
    let s = n.to_string();
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in b.iter().enumerate() {
        if i > 0 && (b.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(*c as char);
    }
    out
}

/// The structured cost card's "To recipient" row value (Sal, 2026-07-19):
/// "+G sats" for exactly one recipient (unchanged copy), "N × G = T sats"
/// for 2+ (uniform gift × N) — shared by every compose preview that shows a
/// gift row (notebook, mixed, spending) so the wording never drifts between
/// paths. `total` is the byte-true sum the builder actually paid, not
/// `gift * n_recipients` recomputed here (they're equal for a uniform gift,
/// but passing it through keeps this a pure formatter).
pub fn gift_row(n_recipients: usize, gift: u64, total: u64) -> String {
    match n_recipients {
        0 => String::new(),
        1 => format!("+{} sats", commas(total)),
        n => format!("{n} × {} = {} sats", commas(gift), commas(total)),
    }
}

/// " · G sats to recipient" (single) or " · N × G = T sats to N recipients"
/// (multi) — the ×N fee-copy rule (Sal, 2026-07-19) for the plain "sign
/// with your external wallet" cost strings on the PSBT-sign screen (mixed/
/// watch-note build paths, which don't use the structured cost card).
/// Empty for a self-note (`n_recipients == 0`).
pub fn gift_cost_suffix(n_recipients: usize, gift: u64) -> String {
    match n_recipients {
        0 => String::new(),
        1 => format!(" · {gift} sats to recipient"),
        n => format!(" · {n} × {gift} = {} sats to {n} recipients", gift * n as u64),
    }
}

/// The bare host from a Bitcoin-node base URL, e.g.
/// `https://mempool.space/testnet4/api` → `mempool.space`. Falls back to
/// "your node" when `base_url` is empty/unparseable (no node configured, or
/// the setting changed between the broadcast attempt and this being shown).
pub fn host_of(base_url: &str) -> String {
    let (base_url, _) = app_core::chain::split_url_userinfo(base_url);
    let rest = base_url.split_once("://").map_or(base_url.as_str(), |(_, r)| r);
    match rest.split('/').next().filter(|h| !h.is_empty()) {
        Some(h) => h.to_string(),
        None => "your node".to_string(),
    }
}

/// Turn a raw HTTP-error-class message into a short, calm, user-safe status
/// line. A rate-limited esplora/mempool.space answers `429 Too Many
/// Requests` with an HTML body — before this helper, that landed verbatim
/// on screen ("http: 429 Too Many Requests:
/// <html>..."). Two rules: a 429 anywhere in the raw text becomes a calm
/// retry message (no status-code jargon); anything else has everything
/// from the first `<` onward stripped (so no future HTML error page can
/// ever reach the screen), its whitespace collapsed, and is capped at
/// ~120 chars — a defensive fallback, not just for HTML, in case a server
/// ever answers with an unexpectedly large body.
///
/// Pure and UI-independent (host-tested below); every call site keeps the
/// FULL raw error in its `cb:`/println! debug log and only feeds the
/// user-visible `set_status` text through this.
/// Byte offset of the first `<` that opens an HTML tag (`<html`, `</body`,
/// `<!DOCTYPE`) — `None` when every `<` is plain text (a comparison in a
/// rejection body). Shared rule with app-core's `trim_error_body`.
pub fn html_tag_start(s: &str) -> Option<usize> {
    s.match_indices('<').find_map(|(i, _)| {
        let next = s[i + 1..].chars().next()?;
        (next.is_ascii_alphabetic() || next == '/' || next == '!').then_some(i)
    })
}

/// The recognisable cause (timeout / DNS / refused / TLS) that a transport
/// error's chain names; `None` otherwise.
fn transport_cause(raw: &str) -> Option<&'static str> {
    let lower = raw.to_ascii_lowercase();
    if !(lower.starts_with("transport:") || lower.contains("error sending request")) {
        return None;
    }
    Some(if lower.contains("timed out") || lower.contains("timeout") || lower.contains("deadline has elapsed") {
        "timed out"
    } else if lower.contains("dns error")
        || lower.contains("failed to lookup")
        || lower.contains("name or service not known")
        || lower.contains("nodename nor servname")
        || lower.contains("no address associated")
        || lower.contains("name resolution")
    {
        "name lookup failed"
    } else if lower.contains("connection refused") {
        "connection refused"
    } else if lower.contains("certificate") || lower.contains("tls") || lower.contains("ssl") || lower.contains("handshake") {
        "secure connection failed"
    } else {
        return None;
    })
}

/// "couldn't reach <host>: <cause>" for a transport error with a
/// [`transport_cause`]; `None` otherwise.
fn friendly_transport_err(raw: &str) -> Option<String> {
    let cause = transport_cause(raw)?;
    // Host from the "(scheme://host…)" reqwest puts in the message, if any.
    let host = raw.find("://").map(|i| {
        // The userinfo goes first, by the one splitting rule for a node URL.
        let url = raw[i + 3..].split(char::is_whitespace).next().unwrap_or("");
        let (url, _) = app_core::chain::split_url_userinfo(&format!("http://{url}"));
        let rest = &url["http://".len()..];
        let end = rest.find(['/', ')', '?']).unwrap_or(rest.len());
        rest[..end].to_string()
    });
    Some(match host.filter(|h| !h.is_empty()) {
        Some(h) => format!("couldn't reach {h}: {cause}"),
        None => format!("couldn't reach the server: {cause}"),
    })
}

/// Whether `raw` is a rate limit. Anchored to the Error formats, NOT a bare
/// `contains("429")` — server rejection bodies embed literal sat amounts ("min
/// relay fee not met, 429 < 1000") that must never masquerade as one.
/// app-core's `trim_error_body` guarantees an HTTP-status message starts with
/// the numeric code (`429: …`), and `Error::Http`'s Display prefixes `http: `
/// — so a real rate limit is only ever `429…` or `http: 429…`.
fn is_rate_limited(raw: &str) -> bool {
    raw.starts_with("429") || raw.starts_with("http: 429")
}

pub fn friendly_net_err(raw: &str) -> String {
    if is_rate_limited(raw) {
        return "server is busy — retrying shortly".to_string();
    }
    // Transport failures (no HTTP status at all): name the host only — never
    // the path or query — and say the common causes plainly.
    if let Some(msg) = friendly_transport_err(raw) {
        return msg;
    }
    // Strip from the first '<' that actually opens a tag (`<html`, `</`,
    // `<!DOCTYPE`) — a bare comparison in a rejection body ("min relay fee
    // not met, 429 < 1000") must survive intact.
    let stripped = match html_tag_start(raw) {
        Some(i) => &raw[..i],
        None => raw,
    };
    let collapsed = stripped.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return "server error — try again shortly".to_string();
    }
    if collapsed.chars().count() > 120 {
        collapsed.chars().take(120).collect::<String>() + "..."
    } else {
        collapsed
    }
}

/// `raw` with every address taken out: a node or a proxy in front of it can
/// echo the URL it was asked for, with the login in it. Every word with a
/// "://" goes, and with an "@" anywhere so does all text up to the last one (a
/// user name and a password may contain spaces): from the scheme when that is
/// the first thing with a colon, else from the start. Only an `http: 502:`
/// prefix is sure not to be part of a login. A long body is cut off, maybe
/// before the "@": after the last "@", a "://" word with a colon in it (a login
/// or a port, nobody can tell) goes with all that follows. A cut-off login
/// without a scheme looks like any text: only [`plain_reason`] finds it.
pub(crate) fn without_addresses(raw: &str) -> String {
    let words: Vec<&str> = raw.split_whitespace().collect();
    let kind = words.first().is_some_and(|w| ["http:", "transport:"].contains(&w.to_ascii_lowercase().as_str()));
    let code = words.get(usize::from(kind)).is_some_and(|w| {
        let digits = w.trim_end_matches(':');
        digits.len() == 3 && digits.bytes().all(|b| b.is_ascii_digit())
    });
    let prefix = usize::from(kind) + usize::from(code);
    let login_start = words
        .iter()
        .skip(prefix)
        .position(|w| w.contains(':'))
        .map(|i| i + prefix)
        .filter(|i| words[*i].find(':') == words[*i].find("://"))
        .unwrap_or(prefix);
    let login_end = words.iter().rposition(|w| w.contains('@'));
    let after_login = login_end.map_or(0, |end| end + 1);
    let cut_off = words
        .iter()
        .skip(after_login)
        .position(|w| w.split_once("://").is_some_and(|(_, rest)| rest.contains(':')))
        .map_or(words.len(), |i| i + after_login);
    words[..cut_off]
        .iter()
        .enumerate()
        .filter(|(i, w)| {
            let in_login = login_end.is_some_and(|end| login_start <= *i && *i <= end);
            !(in_login || w.contains("://") || w.contains('@'))
        })
        .map(|(_, w)| *w)
        .collect::<Vec<_>>()
        .join(" ")
}

/// `text` without `secret`. Under four characters only where it stands alone,
/// so that a short one does not eat other words; `whole` asks for that always.
fn without_secret(text: &str, secret: &str, whole: bool) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    let whole = whole || secret.chars().count() < 4;
    let mut out = String::new();
    let mut from = 0;
    for (i, _) in text.match_indices(secret) {
        let end = i + secret.len();
        let alone = !text[..i].ends_with(char::is_alphanumeric) && !text[end..].starts_with(char::is_alphanumeric);
        if alone || !whole {
            out.push_str(&text[from..i]);
            from = end;
        }
    }
    out.push_str(&text[from..]);
    out
}

/// `text` without the start of `secret` that it ends in, if any. A start of up
/// to `loose` bytes counts only as a word of its own.
fn without_cut_off<'a>(text: &'a str, secret: &str, loose: usize) -> &'a str {
    let ends = secret.char_indices().map(|(i, c)| i + c.len_utf8()).rev();
    for end in ends {
        if let Some(rest) = text.strip_suffix(&secret[..end]) {
            if end > loose || !rest.ends_with(char::is_alphanumeric) {
                return rest;
            }
        }
    }
    text
}

/// The server's own words in `e`, without a URL or a login. The login of this
/// node, from `base_url` and from `saved`, is looked for by value, also when
/// the text was cut off inside it; [`without_addresses`] takes out the rest.
fn plain_reason<'a>(e: &str, base_url: &str, saved: impl IntoIterator<Item = &'a NodeCreds>) -> String {
    // Collapsed like the error body (`trim_error_body`), or spaces would hide it.
    let collapse = |s: &str| Zeroizing::new(s.split_whitespace().collect::<Vec<_>>().join(" "));
    let text = collapse(e);
    let start = ["http: ", "transport: "].into_iter().find(|p| text.starts_with(p)).map_or(0, str::len);
    let (kind, said) = text.split_at(start);
    let mut said = said.to_string();
    let (_, own) = app_core::chain::split_url_userinfo(base_url);
    // The longer password first, or a shorter one inside it would leave its rest.
    let mut logins: Vec<&NodeCreds> = own.iter().chain(saved.into_iter().map(|l| l as &NodeCreds)).collect();
    logins.sort_by_key(|(_, pass)| std::cmp::Reverse(pass.len()));
    for (user, pass) in &logins {
        let (user, pass) = (collapse(user), collapse(pass));
        let both = Zeroizing::new(format!("{}:{}", *user, *pass));
        said = without_cut_off(&said, &both, user.len()).to_string();
        said = without_cut_off(&said, &pass, pass.len()).to_string();
        said = without_secret(&said, &both, false);
        said = without_secret(&said, &pass, false);
    }
    // After every password: one may contain a user name.
    for (user, _) in &logins {
        said = without_secret(&said, &collapse(user), true);
    }
    without_addresses(&format!("{kind}{said}"))
}

/// How app-core starts the transport errors of a server that did answer. It
/// files them there because the request is safe to send again: a Bitcoin node
/// that rescans its wallet or sends a redirect, and an Electrum server whose answer is no JSON.
/// `a_node_that_answered_is_not_called_unreachable` ties them to app-core.
const RESCANNING: &str = "your node is rescanning its wallet";
const ANSWERED: [&str; 3] = [RESCANNING, app_core::chain::NODE_REDIRECTED, "electrum response: "];

/// `e` without its "transport: ", when that server did answer ([`ANSWERED`]).
fn answered(e: &str) -> Option<&str> {
    e.strip_prefix("transport: ").filter(|said| ANSWERED.iter().any(|a| said.starts_with(a)))
}

/// Splits what a server that [`answered`] said into app-core's own rescan
/// sentence ("… — 42% done, try again shortly"; "" for other answers) and the
/// rest. An error of a redirect is app-core's own up to its end when that is a
/// host, and else up to the host's place. Neither can hold a login, so
/// [`plain_reason`], which would take a user name like "wallet" or "node" out
/// of them, reads only the rest.
fn split_rescan_message(said: &str) -> (&str, &str) {
    if let Some(tail) = said.strip_prefix(app_core::chain::NODE_REDIRECTED) {
        let host = tail.strip_prefix(": ").is_some_and(app_core::chain::is_host_port);
        return said.split_at(if host { said.len() } else { said.len() - tail.len() });
    }
    let end = said.strip_prefix(RESCANNING).and_then(|r| r.strip_prefix(" — ")).and_then(|r| {
        let r = r.trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix("% done, try again shortly")?;
        Some(said.len() - r.len())
    });
    said.split_at(end.unwrap_or(0))
}

/// [`plain_reason`] for a server that [`answered`].
fn answered_reason<'a>(said: &str, base_url: &str, saved: impl IntoIterator<Item = &'a NodeCreds>) -> String {
    let (own, rest) = split_rescan_message(said);
    let rest = plain_reason(rest, base_url, saved);
    let gap = if rest.starts_with(':') { "" } else { " " };
    format!("{own}{gap}{rest}").trim().trim_end_matches(':').to_string()
}

/// Whether the node refused a broadcast because its fee is too low.
pub(crate) fn is_fee_refusal(e: &str) -> bool {
    !is_unreachable(e) && map_broadcast_rejection(e) == Some(crate::copy::NODE_FEE_TOO_LOW)
}

/// Whether `e` says that the server was not reached at all, so that checking
/// the connection can help.
fn is_unreachable(e: &str) -> bool {
    e.to_ascii_lowercase().starts_with("transport: ") && answered(e).is_none()
}

/// Why a request to `base_url` failed, without a URL or a login. A server that
/// was not reached is named by its host, taken from `base_url`: the URL in the
/// error itself can hold a login that no rule can split off for sure. `saved`
/// is the login stored for that server ([`State::request_failed`] looks it up).
pub(crate) fn request_failed<'a>(e: &str, base_url: &str, saved: impl IntoIterator<Item = &'a NodeCreds>) -> String {
    if let Some(said) = answered(e) {
        return friendly_net_err(&answered_reason(said, base_url, saved));
    }
    match transport_cause(e) {
        Some(cause) => format!("couldn't reach {}: {cause}", host_of(base_url)),
        None if is_unreachable(e) => format!("couldn't reach {}", host_of(base_url)),
        None => friendly_net_err(&plain_reason(e, base_url, saved)),
    }
}

/// The toast beside [`broadcast_refused`]'s status for a send from Activity.
/// It says to check the connection only when that is what failed.
pub(crate) fn broadcast_refused_toast(what: &str, e: &str) -> String {
    let advice = if is_unreachable(e) { " Check your connection and try again." } else { "" };
    format!("{what}.{advice}")
}

/// The status for a broadcast that did not go through: what failed (`what`,
/// e.g. "Could not publish"), why, and what to do. A known refusal keeps the
/// one phrase [`map_broadcast_rejection`] gives it, any other keeps the node's
/// own reason, never a URL or a login (`saved` as in [`request_failed`]).
/// `next` is the advice of a screen that lists the saved, unsent note and can
/// send it again; "" keeps the default. It is used only where sending the same
/// bytes again can work: a known refusal has its own advice for that note. The
/// `cb:` log line at each call site keeps the raw error.
pub fn broadcast_refused<'a>(what: &str, e: &str, base_url: &str, saved: impl IntoIterator<Item = &'a NodeCreds>, next: &str) -> String {
    let lower = e.to_ascii_lowercase();
    let or_next = |advice| if next.is_empty() { advice } else { next };
    let (why, advice) = if is_unreachable(e) {
        let host = host_of(base_url);
        // "your node" when no address is known: it starts the sentence.
        let host = if host == "your node" { "Your node" } else { host.as_str() };
        (format!("{host} can't be reached."), or_next("Check your connection and try again."))
    } else if app_core::chain::is_node_address_error(e) {
        // The address does not parse: nothing was sent, and no node said this.
        (crate::copy::NODE_ADDRESS_INVALID.to_string(), "Check it in Settings.")
    } else if let Some(said) = answered(e) {
        let why = sentence(&friendly_net_err(&answered_reason(said, base_url, saved)));
        // The rescan message already says when to try again.
        (why, or_next(if said.starts_with(RESCANNING) { "" } else { "Check your node in Settings, then try again." }))
    } else if !next.is_empty() && map_broadcast_rejection(e) == Some(crate::copy::NODE_FEE_TOO_LOW) {
        // The list has no "Change fee" button, so `ui.status_fee_too_low` stays off.
        (crate::copy::NODE_FEE_TOO_LOW_SAVED.to_string(), "")
    } else if !next.is_empty() && is_missing_inputs_rejection(e) {
        (crate::copy::NOTE_COINS_SPENT_SAVED.to_string(), "")
    } else if map_broadcast_rejection(e) == Some(crate::copy::NODE_FEE_TOO_LOW) {
        // `ui.status_fee_too_low` looks for this exact sentence, which ends in its own advice.
        (crate::copy::NODE_FEE_TOO_LOW.to_string(), "")
    } else if let Some(known) = map_broadcast_rejection(e) {
        // The "not final" phrase already says when to try again.
        (sentence(known), if known.starts_with("not final") { "" } else { "Refresh to see the latest state." })
    } else if lower.starts_with("429") || lower.starts_with("http: 429") {
        ("The server is busy.".to_string(), or_next("Wait a moment and try again."))
    } else {
        let reason = friendly_net_err(&plain_reason(e, base_url, saved));
        let why = match reason.strip_prefix("http:").map(|said| said.trim_matches([':', '.', ' '])) {
            Some("") => "Your node refused it and gave no reason.".to_string(),
            Some(said) => format!("Your node said \u{201c}{said}\u{201d}."),
            None => sentence(&reason),
        };
        (why, or_next("Check your node in Settings, then try again."))
    };
    format!("{what}: {why} {advice}").trim_end().to_string()
}

/// The toast for a note that is saved but was not sent. It offers to send the
/// same note again only when that can work, like [`broadcast_refused`].
pub(crate) fn note_saved_toast(e: &str) -> String {
    let known = !is_unreachable(e) && map_broadcast_rejection(e).is_some();
    let next = if known { "The note is saved." } else { crate::copy::NOTE_SAVED_SEND_AGAIN };
    format!("Could not publish. {next}")
}

impl State {
    /// The login held and the one it replaced, to keep them off the screen: the
    /// error may come from the node stored before. Not read when the server was not
    /// reached (that text has no server words) or is another kind.
    fn login_to_hide(&self, e: &str, base_url: &str) -> Vec<NodeCreds> {
        if is_unreachable(e) || !takes_login(base_url) {
            return Vec::new();
        }
        let dropped = self.keys.core_rpc_login_dropped.get(self.network.as_str()).cloned();
        dropped.into_iter().chain(self.held_core_rpc_login(self.network)).map(|l| (l.user, l.pass)).collect()
    }

    /// [`request_failed`] for a request to the active network's node.
    pub(crate) fn request_failed(&self, e: &str) -> String {
        let base = self.base_url().unwrap_or_default();
        request_failed(e, &base, &self.login_to_hide(e, &base))
    }

    /// `ui.status` for a notebook scan that failed with `e`: only a server that
    /// was not reached is called so, any other error keeps its reason.
    pub(crate) fn notes_scan_failed(&self, e: &str) -> String {
        if is_unreachable(e) {
            crate::copy::SYNC_FAILED.to_string()
        } else if is_rate_limited(e) {
            crate::copy::notes_scan_failed(crate::copy::NOTES_SERVER_BUSY)
        } else {
            crate::copy::notes_scan_failed(&self.request_failed(e))
        }
    }

    /// `ui.status` for a scan of the spending wallet that failed with `e`: what
    /// kind of failure it was, without the server's own words.
    pub(crate) fn spending_scan_failed(&self, e: &str) -> String {
        use crate::copy;
        let login = self.base_url().is_some_and(|b| takes_login(&b));
        let why = if is_unreachable(e) {
            copy::SPENDING_OFFLINE
        } else if is_rate_limited(e) {
            copy::NOTES_SERVER_BUSY
        } else if app_core::chain::is_node_address_error(e) {
            copy::SPENDING_ADDRESS_INVALID
        } else if login && ["http: 401", "http: 403"].iter().any(|s| e.starts_with(s)) {
            copy::SPENDING_LOGIN_REFUSED
        } else if let Some(said) = answered(e).filter(|said| said.starts_with(RESCANNING)) {
            let (own, _) = split_rescan_message(said);
            return copy::spending_scan_failed(&format!("{}.", if own.is_empty() { RESCANNING } else { own }));
        } else if answered(e).is_some() || e.starts_with("http: ") || e.starts_with("response: ") {
            copy::SPENDING_SERVER_ERROR
        } else {
            copy::SPENDING_NOT_FINISHED
        };
        copy::spending_scan_failed(why)
    }

    /// [`broadcast_refused`] for a broadcast to the active network's node.
    pub(crate) fn broadcast_refused(&self, what: &str, e: &str, next: &str) -> String {
        let base = self.base_url().unwrap_or_default();
        broadcast_refused(what, e, &base, &self.login_to_hide(e, &base), next)
    }
}

/// `s` with a capital first letter and a full stop.
pub(crate) fn sentence(s: &str) -> String {
    let mut c = s.chars();
    let mut out: String = c.next().map(|f| f.to_uppercase().collect()).unwrap_or_default();
    out.push_str(c.as_str());
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// True when the node refused a broadcast because the tx's inputs are gone
/// (spent elsewhere, or never existed on this chain).
pub fn is_missing_inputs_rejection(e: &str) -> bool {
    let lower = e.to_ascii_lowercase();
    ["missing inputs", "missingorspent", "bad-txns-inputs-missingorspent"].iter().any(|s| lower.contains(s))
}

/// U5 (`../plans/PLAN-graffito-app-core-rpc.md` §2.1/§2.4): Bitcoin Core's
/// rejection vocabulary — `testmempoolaccept` reject-reason tokens
/// (`"txn-already-known"`, `"min relay fee not met, ..."`,
/// `"bad-txns-inputs-missingorspent"`, `"non-final"`) and
/// `sendrawtransaction` RPC-error messages (codes -25/-26/-27, forwarded
/// verbatim by [`app_core::chain::CoreRpcTransport`]'s generic `rpc()`
/// path) — reads nothing like mempool.space's own rejection bodies. Left
/// alone, the exact same underlying condition (already broadcast, fee too
/// low, a missing input, a non-final locktime) would show the user two
/// completely different raw strings depending purely on which backend
/// they picked. This recognizes both vocabularies — real Esplora/
/// mempool.space bodies already tend to embed plain English for these
/// cases; Core's are short machine tokens or terse RPC messages — and
/// collapses the common ones to ONE calm, backend-agnostic phrase, so the
/// UI reads identically either way. Matched case-insensitively against the
/// FULL error text (whatever prefix `Error`'s `Display`/`trim_error_body`
/// put in front of it) rather than anchored to a position, since Core and
/// Esplora don't even agree on where in the string the reason token sits.
/// `None` for anything not recognized — the existing pass-through/
/// [`friendly_net_err`] path handles those exactly as before.
pub fn map_broadcast_rejection(e: &str) -> Option<&'static str> {
    let lower = e.to_ascii_lowercase();
    const ALREADY: &[&str] = &[
        "txn-already-known",
        "already-known",
        "already in block chain",
        "already have transaction",
        "already in the mempool",
        "already in mempool",
    ];
    const LOW_FEE: &[&str] = &[
        "min relay fee not met",
        "insufficient fee",
        "min-relay-fee-not-met",
        "mempool min fee not met",
    ];
    const MISSING_INPUTS: &[&str] =
        &["missing inputs", "missingorspent", "bad-txns-inputs-missingorspent"];
    const NON_FINAL: &[&str] =
        &["non-final", "non-bip68-final", "bad-txns-nonfinal", "transaction is not final"];

    if ALREADY.iter().any(|s| lower.contains(s)) {
        Some("already broadcast — this transaction is already on the network")
    } else if LOW_FEE.iter().any(|s| lower.contains(s)) {
        Some(crate::copy::NODE_FEE_TOO_LOW)
    } else if MISSING_INPUTS.iter().any(|s| lower.contains(s)) {
        Some("inputs missing or already spent — this transaction can't be sent")
    } else if NON_FINAL.iter().any(|s| lower.contains(s)) {
        Some("not final yet — try again once its timelock has passed")
    } else {
        None
    }
}

/// Broadcast-failure sites see a stringified `app_core::Error` (workers
/// already `.map_err(|e| format!("{e}"))` before crossing the thread
/// boundary — see the `client.broadcast()` call sites). A TRANSPORT-class
/// failure (`app_core::Error::Transport`, tagged by its Display impl with a
/// "transport: " prefix — chain.rs already retried it once and it still
/// didn't reach a server) reads as raw reqwest text like `error sending
/// request for url (...)`, which is Greek to a user on a weak connection;
/// swap it for a plain-language message naming the node host instead.
/// A recognized rejection condition (U5: already-broadcast, fee too low, a
/// missing input, a non-final locktime — [`map_broadcast_rejection`]) gets
/// ONE calm phrase regardless of which backend produced it. Anything else
/// — an unrecognized server rejection (`Error::Http`, e.g. "400 Bad
/// Request: bad-txns-in-belowout"), a local build/sign error, ... — goes
/// through [`friendly_net_err`] (a plain rejection like "400 Bad Request:
/// foo" passes through that untouched too; it only bites on a 429 or a
/// stray HTML body).
///
/// Applied ONLY at user-facing `set_status`/toast broadcast-failure sites;
/// every `cb:`/println! log line keeps the raw error verbatim (the
/// debugging contract — see the workspace CLAUDE.md's log-contract note).
pub fn friendly_broadcast_err(e: &str, base_url: &str) -> String {
    match e.strip_prefix("transport: ") {
        Some(_raw) => format!("network error reaching {} — check your connection", host_of(base_url)),
        None => match map_broadcast_rejection(e) {
            Some(msg) => msg.to_string(),
            None => friendly_net_err(e),
        },
    }
}

pub(in crate::app) fn is_hierarchical(material_str: &str, network: Network) -> bool {
    parse_key_material(material_str, network).map(|m| m.is_hierarchical()).unwrap_or(false)
}

/// Populate the Settings screen's identity/network/note-size fields from
/// current state. Called by `update_home` (fresh whenever a notebook home
/// renders) AND by `on_settings_open` — so Settings is correct even when the
/// user reaches it WITHOUT first visiting a notebook's home. Onboarding now
/// lands on the notebook LIST (Sal 2026-07-21), not a home; before this,
/// `settings-hierarchical` (which gates the "Change account…" row) and the
/// note-size field were only ever set by `update_home`, so a fresh
/// hierarchical import that never opened a home showed no "Change account…"
/// row and a stale chunk value.
/// One line under the locktime pills spelling out what the current policy
/// would actually put on the wire — "chain height" is only meaningful if
/// the user knows which height we last scanned to.
pub fn locktime_caption(
    policy: app_core::notes_core::tx::LockTimePolicy,
    tip: Option<u64>,
) -> String {
    use app_core::notes_core::tx::LockTimePolicy;
    match policy {
        LockTimePolicy::Tip => match tip.filter(|h| *h > 0) {
            Some(h) => format!(
                "New transactions get locktime {h}, the height of your last scan."
            ),
            None => "Nothing scanned yet, so locktime stays 0 until the first sync.".to_string(),
        },
        LockTimePolicy::Zero => {
            "New transactions get locktime 0 — simplest, but stands out from most wallets."
                .to_string()
        }
        LockTimePolicy::Custom { height } => format!("New transactions get locktime {height}."),
    }
}

/// Parse a locktime mode pill + custom-height text into a `LockTimePolicy`,
/// the same validation `on_set_locktime` (device Settings) always used —
/// factored out so the compose (screen 6) and sweep/consolidate (screen
/// 16) override panels share IDENTICAL parsing/validation, not a second
/// hand-copied version. `None` = invalid (a custom height that doesn't
/// parse, or is `>= 500_000_000` — read by consensus as a UNIX timestamp,
/// never what someone typing a block height means).
pub fn parse_locktime_mode(mode: &str, height: &str) -> Option<app_core::notes_core::tx::LockTimePolicy> {
    use app_core::notes_core::tx::LockTimePolicy;
    match mode {
        "zero" => Some(LockTimePolicy::Zero),
        "custom" => match height.trim().parse::<u32>() {
            Ok(h) if h < 500_000_000 => Some(LockTimePolicy::Custom { height: h }),
            _ => None,
        },
        _ => Some(LockTimePolicy::Tip),
    }
}

/// The compose (screen 6) and sweep/consolidate (screen 16) locktime
/// panels' four display values for a given policy: the mode pill, the
/// custom-height field text (ALWAYS the currently-effective resolved
/// height, even outside Custom mode — mirrors `on_set_locktime`'s own
/// `locktime_text` convention, so tapping Custom starts from a sensible
/// seed instead of a blank field), the effective caption
/// (`locktime_caption` — the ONE wording source, shared with Settings),
/// and the future-tip warning (empty = none). This is the safety content
/// of the whole feature: our inputs signal RBF (nSequence 0xfffffffd), so
/// nLockTime is ENFORCED — a height above the tip makes the tx non-final
/// and the node rejects it outright.
pub fn locktime_panel_values(
    policy: app_core::notes_core::tx::LockTimePolicy,
    tip: Option<u64>,
) -> (String, String, String, String) {
    use app_core::notes_core::tx::LockTimePolicy;
    let tip32 = tip.and_then(|t| u32::try_from(t).ok());
    let resolved = policy.resolve(tip32);
    let mode = policy.as_str().to_string();
    let height_text = resolved.to_string();
    let effective = locktime_caption(policy, tip);
    let warn = match policy {
        LockTimePolicy::Custom { height } if tip32.is_some_and(|t| height > t) => format!(
            "Height {height} is above the current chain tip ({}) — this transaction won't be final, and the node will reject it until block {height}.",
            tip32.unwrap()
        ),
        _ => String::new(),
    };
    (mode, height_text, effective, warn)
}

/// Compute [`PayfromState`] for the CURRENT cross-wallet selection, using
/// whichever of the three real compose branches' math matches this
/// selection's shape (notebook-only / spending-only / external-only /
/// mixed) — the branches already compute the exact fee for their own shape;
/// this never invents a new estimator, it just stops letting the ANSWER
/// depend on which panel happens to be `payfrom_active_source`. The two
/// "funded" shapes (spending, mixed) reuse [`app_core::mixed::estimate_funded_fee`]
/// — the same weight/output math [`app_core::mixed::assemble_mixed_note_psbt`]
/// and `build_funding_psbt_amount` use internally, minus their insufficiency
/// gate (which would otherwise swallow the very fee figure a "you're short"
/// UI needs to show).
/// The Pay-from summary card's "Required" line, honest about a predicted
/// sub-dust fold (2026-07-18): `required` is always the NOMINAL figure
/// (what the shape actually needs at the chosen rate — never the eventual
/// byte-true fee, which includes the folded leftover on top), and a
/// `fold` prediction appends the leftover so the line never reads as an
/// inflated/expensive requirement. `"~0 sats"` when nothing is known yet
/// (unchanged from every branch's previous fallback).
pub fn fold_required_line(required: Option<u64>, fold: Option<(u64, u64)>) -> String {
    match (required, fold) {
        (Some(r), Some((_, folded))) => format!("~{} sats (+{} leftover, dust rule)", commas(r), commas(folded)),
        (Some(r), None) => format!("~{} sats", commas(r)),
        (None, _) => "~0 sats".to_string(),
    }
}

/// Shorten a bech32 address for display: `bcrt1p2caqg…6hrewe`.
pub fn short_addr(a: &str) -> String {
    if a.len() > 20 {
        format!("{}…{}", &a[..10], &a[a.len() - 6..])
    } else {
        a.to_string()
    }
}

/// Whether `t` starts with `ur:` in any ASCII case, looking at those three
/// bytes only: the text may hold a private key, so it is not copied to compare.
pub fn is_ur(t: &str) -> bool {
    t.as_bytes().get(..3).is_some_and(|p| p.eq_ignore_ascii_case(b"ur:"))
}

/// Where the descriptor whose `tr(`/`wpkh(` was found at byte `at` of `t`
/// starts and ends. It ends at the parenthesis that closes it, with the `#`
/// checksum that directly follows (taken whole, so that a wrong one is refused
/// and not dropped). One that is never closed ends at the first blank, quote,
/// comma or `}`; an apostrophe inside `[...]` is a hardened step there
/// (`[73c5da0a/86'/1'/0']`) and ends nothing.
/// A match that is the inside of another form starts at that form's name
/// (`sh(wpkh(..))`, `rawtr(..)`): on its own it would be a wallet with other
/// addresses, whole it is refused.
fn descriptor_range(t: &str, at: usize) -> std::ops::Range<usize> {
    let name_start = |s: &str| s.trim_end_matches(|c: char| c.is_ascii_alphanumeric()).len();
    let before = &t[..at];
    let mut start = before.strip_suffix("raw").map_or(at, str::len);
    if let Some(outer) = before.trim_end().strip_suffix('(') {
        let name = name_start(outer);
        if name < outer.len() {
            start = name;
        }
    }
    let rest = &t[start..];
    let (mut depth, mut in_origin, mut soft_end) = (0usize, false, None);
    for (i, c) in rest.char_indices() {
        let blank_or_quote = c.is_whitespace() || c == '"';
        if soft_end.is_none() && (blank_or_quote || c == ',' || c == '}' || (c == '\'' && !in_origin)) {
            soft_end = Some(i);
        }
        match c {
            _ if blank_or_quote => break, // never inside a descriptor
            '[' => in_origin = true,
            ']' => in_origin = false,
            '(' => depth += 1,
            ')' if depth == 1 => {
                let tail = &rest[i + 1..];
                let checksum = tail.strip_prefix('#').map_or(0, |sum| {
                    1 + sum.find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(sum.len())
                });
                return start..start + i + 1 + checksum;
            }
            ')' => depth = depth.saturating_sub(1),
            _ => {}
        }
    }
    start..start + soft_end.unwrap_or(rest.len())
}

/// Pull an output descriptor out of pasted text or a wallet-export file:
/// a bare descriptor/xpub passes through; otherwise find an embedded
/// `tr(...)`/`wpkh(...)` token (handles JSON + text wallet exports).
/// A slice of `text`, which may hold a private key: nothing is copied here.
pub fn extract_descriptor(text: &str) -> &str {
    let t = text.trim();
    for pat in ["tr(", "wpkh("] {
        if let Some(i) = t.find(pat) {
            return &t[descriptor_range(t, i)];
        }
    }
    t
}

/// Pull EVERY `tr()`/`wpkh()` descriptor out of pasted text or a wallet-export
/// file — a single export can list several script types. Falls back to the
/// whole trimmed input as one candidate when no `tr(`/`wpkh(` token is present.
/// Slices of `text`, like [`extract_descriptor`].
pub fn extract_all_descriptors(text: &str) -> Vec<&str> {
    let t = text.trim();
    let mut found: Vec<&str> = Vec::new();
    for pat in ["tr(", "wpkh("] {
        let mut from = 0;
        while let Some(rel) = t[from..].find(pat) {
            let at = from + rel;
            let range = descriptor_range(t, at);
            // Past the match itself, also when its outer form ended before it.
            from = range.end.max(at + pat.len());
            let desc = &t[range];
            if !found.contains(&desc) {
                found.push(desc);
            }
        }
    }
    if found.is_empty() {
        vec![t]
    } else {
        found
    }
}

/// The confirm screen's one-liner caption for any note-composing tx:
/// "Public note · testnet4" / "Private note · testnet4" / "Directed note ·
/// testnet4". Directed takes priority in the label — a directed note's own
/// privacy is already visible on its NOTE card and recipient row.
pub fn note_context(directed: bool, private: bool, network: Network) -> String {
    let kind = if directed { "Directed note" } else if private { "Private note" } else { "Public note" };
    format!("{kind} · {}", network.as_str())
}

/// Decode a raw signed tx's txid + vsize directly (no `ConfirmCtx` needed)
/// — used by the rebroadcast path, which has the raw hex in hand (cached
/// or freshly fetched) but no build-time `NoteTx`/`finalize_extract`
/// result to read them from. `None` on malformed hex; the caller falls
/// back to empty/zero, and `show_confirm`'s own decode will independently
/// (and honestly) fail too.
pub fn decode_txid_vsize(raw_hex: &str) -> Option<(String, usize)> {
    let bytes = hex::decode(raw_hex.trim()).ok()?;
    let tx: bitcoin::Transaction = bitcoin::consensus::encode::deserialize(&bytes).ok()?;
    Some((tx.compute_txid().to_string(), tx.vsize()))
}

/// Per-thread counters the tests read (each test runs on its own thread, so
/// the counts are its own): actual store saves and home repaints.
#[cfg(test)]
pub mod counters {
    use std::cell::Cell;
    thread_local! {
        pub static STORE_SAVES: Cell<usize> = const { Cell::new(0) };
        pub static HOME_UPDATES: Cell<usize> = const { Cell::new(0) };
    }
    pub fn saves() -> usize {
        STORE_SAVES.with(|c| c.get())
    }
    pub fn home_updates() -> usize {
        HOME_UPDATES.with(|c| c.get())
    }
}

#[cfg(test)]
#[path = "../../../app-core/tests/common/tls_server.rs"]
mod tls_server;

#[cfg(test)]
mod friendly_transport_tests {
    use super::friendly_net_err;
    use super::tls_server::{response, Server};
    use app_core::chain::{HttpTransport, Transport};
    use std::time::Duration;

    /// The causes are read from the texts of three libraries, so here they
    /// come from requests that fail, not from strings.
    #[test]
    fn the_causes_of_real_errors_are_plain() {
        let said = |base: &str, limit_ms: u64| {
            let e = HttpTransport::with_timeout(base, Duration::from_millis(limit_ms)).get_text("/x").unwrap_err();
            friendly_net_err(&e.to_string())
        };
        assert_eq!(said("http://alice:s3cret@127.0.0.1:1", 5000), "couldn't reach 127.0.0.1:1: connection refused");
        // A label over 63 bytes is refused by the resolver itself: no query.
        let host = "x".repeat(64) + ".invalid";
        assert_eq!(said(&format!("http://{host}"), 5000), format!("couldn't reach {host}: name lookup failed"));
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let at = silent.local_addr().unwrap();
        assert_eq!(said(&format!("http://{at}"), 300), format!("couldn't reach {at}: timed out"));
        let unknown = Server::https("localhost", |_, _| response("200 OK", "", "1"));
        let at = format!("localhost:{}", unknown.port);
        assert_eq!(said(&format!("https://{at}"), 5000), format!("couldn't reach {at}: secure connection failed"));
    }

    #[test]
    fn transport_causes_are_plain_and_name_only_the_host() {
        let base = "transport: error sending request for url (https://mempool.space/api/address/bc1qxyz/utxo)";
        assert_eq!(
            friendly_net_err(&format!("{base}: client error (Connect): dns error: failed to lookup address")),
            "couldn't reach mempool.space: name lookup failed"
        );
        assert_eq!(friendly_net_err(&format!("{base}: operation timed out")), "couldn't reach mempool.space: timed out");
        assert_eq!(
            friendly_net_err(&format!("{base}: client error (Connect): tcp connect error: Connection refused (os error 111)")),
            "couldn't reach mempool.space: connection refused"
        );
        assert_eq!(
            friendly_net_err(&format!("{base}: invalid peer certificate: UnknownIssuer")),
            "couldn't reach mempool.space: secure connection failed"
        );
        assert_eq!(
            friendly_net_err("transport: error sending request for url (http://u:p@10.0.0.5:8332/): Connection refused"),
            "couldn't reach 10.0.0.5:8332: connection refused"
        );
    }

    #[test]
    fn unrecognised_transport_errors_keep_the_length_cap() {
        let long = format!("transport: error sending request {}", "x".repeat(300));
        assert!(friendly_net_err(&long).chars().count() <= 123);
    }
}
