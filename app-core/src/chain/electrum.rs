//! Electrum protocol chain backend (`../../plans/PLAN-graffito-electrum.md`) — a
//! plain-TCP, newline-delimited JSON-RPC 2.0 client for a personal
//! `electrs`/ElectrumX server (romanz electrs, the same server Sparrow and
//! btc-rpc-explorer already use). Selected by the `electrum+tcp://host:port`
//! URL scheme in [`super::transport::AnyTransport::new`] — `electrum+ssl://`
//! is refused there with a clear error (TLS + cert pinning is a follow-up,
//! out of scope here).
//!
//! Same seam as [`super::core_rpc::CoreRpcTransport`]: [`Transport`]
//! receives Esplora-shaped PATHS and this translator synthesizes an
//! Esplora-shaped JSON body from Electrum RPC calls — `ChainClient`, the
//! scan functions, `netq`, `store`, `compose`, and the whole UI layer stay
//! untouched. Unlike Core RPC this needs NO credentials, NO watch wallet,
//! and NO descriptor imports/rescans — electrs already indexes every
//! scripthash, so an address lookup is a direct
//! `blockchain.scripthash.*` call with no import step.
//!
//! **Shared code, not copies**: the verbose-tx→Esplora conversion, the
//! funded/spent stats fold, the tx-list pagination, and the fee-tier
//! helpers all live in [`super::esplora_shape`] (extracted from
//! `core_rpc.rs`) and are called from here unchanged — a Core-shaped
//! verbose tx (bitcoind's `getrawtransaction verbosity=2` /
//! electrs' `blockchain.transaction.get [txid, true]`) is the SAME shape
//! either backend answers with.
//!
//! Wire facts this file encodes (probed live 2026-09-06 against the Pi's
//! mainnet electrs — see the plan doc's table): one TCP connection per
//! call (a fresh stream per request, reconnecting on any I/O error — v1
//! choice per the plan, simplest correct thing) or per group of calls
//! ([`ElectrumTransport::call_together`]); a connect timeout of 10s
//! and a read/write timeout of 30s; missing-tx error code `2` maps to an
//! esplora-shaped `"404: …"` (so [`super::client::ChainClient::tx_lookup_status`]
//! reads it as [`super::transport::TxLookupStatus::NotFound`]); a broadcast
//! rejection maps to `"400: <reason>"` (so
//! `crate::friendly_broadcast_err` renders it identically to the other two
//! backends).

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::str::FromStr;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use bitcoin::Address;
use serde::{Deserialize, Serialize};
use notes_core::note_format::parse::{split_outpoint, Outpoint, Txid};
use sha2::{Digest, Sha256};

use crate::Error;

use super::core_rpc::colons_only_in_ipv6;
use super::esplora_shape;
use super::places::{self, contradiction, tx_from_hex, txid_from_hex, txid_hex, BlockPlace, RawTx, Spender, TxPlace};
use super::transport::Transport;

/// Connect timeout for a fresh Electrum TCP stream.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Read/write timeout on an established Electrum stream — an electrs
/// query, including the pathological "fetch every parent for prevout
/// resolution" case, should never legitimately take anywhere near this
/// long; a dead/unreachable server should fail an operation, not hang it.
const RW_TIMEOUT: Duration = Duration::from_secs(30);

/// The most request lines in a group ([`ElectrumTransport::call_together`]).
const MOST_LINES: usize = 20;

/// The most transactions of a script that are looked at for the one that spends a coin.
/// Anybody can add to them by paying the script.
const MOST_CANDIDATES: usize = 200;

/// One JSON-RPC call's outcome, kept distinct from [`Error`] so
/// [`ElectrumTransport::transaction_get`] can pattern-match on the RPC
/// error CODE (electrs' code `2` = "no such transaction") before it
/// collapses down to the crate-wide [`Error`] shape everything else uses —
/// exactly the shape `core_rpc.rs`'s `RpcOutcome` already uses for the
/// identical reason.
enum ElectrumOutcome {
    Ok(serde_json::Value),
    /// A well-formed JSON-RPC error response — `code` is the server's own
    /// numeric error code (electrs mirrors bitcoind's negative/small-int
    /// codes for the calls this crate uses).
    RpcError { code: Option<i64>, message: String },
    /// The request never reached a server, or no full/parseable response
    /// came back — mirrors [`Error::Transport`]'s "safe to retry" class.
    Transport(String),
}

/// Why no answer was read, with the text of an [`Error::Transport`].
enum NoAnswer {
    /// Nothing came within the read timeout.
    TooLate(String),
    Failed(String),
}

impl NoAnswer {
    fn text(self) -> String {
        match self {
            NoAnswer::TooLate(m) | NoAnswer::Failed(m) => m,
        }
    }
}

/// The next line of a connection that answers a request. A line carrying
/// "method" and no "id" is an unsolicited notification (e.g. a
/// headers-subscribe push), never the answer to what was asked: skipped.
fn read_answer(reader: &mut BufReader<TcpStream>) -> Result<serde_json::Value, NoAnswer> {
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).map_err(|e| {
            let text = format!("electrum read: {e}");
            // Which of the two a read timeout is depends on the platform.
            match e.kind() {
                ErrorKind::WouldBlock | ErrorKind::TimedOut => NoAnswer::TooLate(text),
                _ => NoAnswer::Failed(text),
            }
        })?;
        if n == 0 {
            return Err(NoAnswer::Failed("electrum: connection closed with no response".into()));
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let v: serde_json::Value =
            serde_json::from_str(trimmed).map_err(|e| NoAnswer::Failed(format!("electrum response: {e}")))?;
        if v.get("method").is_some() && v.get("id").is_none() {
            continue;
        }
        return Ok(v);
    }
}

fn outcome_of(answer: &serde_json::Value) -> ElectrumOutcome {
    if let Some(err) = answer.get("error").filter(|e| !e.is_null()) {
        let code = err.get("code").and_then(|c| c.as_i64());
        let message = err.get("message").and_then(|m| m.as_str()).unwrap_or("electrum error").to_string();
        return ElectrumOutcome::RpcError { code, message };
    }
    ElectrumOutcome::Ok(answer.get("result").cloned().unwrap_or(serde_json::Value::Null))
}

fn result_of(outcome: ElectrumOutcome) -> Result<serde_json::Value, Error> {
    match outcome {
        ElectrumOutcome::Ok(v) => Ok(v),
        ElectrumOutcome::RpcError { code, message } => {
            Err(Error::Http(format!("electrum [{}]: {message}", code.unwrap_or(-1))))
        }
        ElectrumOutcome::Transport(m) => Err(Error::Transport(m)),
    }
}

/// [`result_of`] for `blockchain.transaction.get`, whose code 2 is a `"404: …"`
/// ([`ElectrumTransport::transaction_get`]).
fn tx_result_of(txid: &str, outcome: ElectrumOutcome) -> Result<serde_json::Value, Error> {
    match outcome {
        ElectrumOutcome::RpcError { code: Some(2), .. } => {
            Err(Error::Http(format!("404: no such transaction: {txid}")))
        }
        other => result_of(other),
    }
}

/// `None` if the server answered with an error: it did not say. No answer stays an error.
fn told(outcome: ElectrumOutcome) -> Result<Option<serde_json::Value>, Error> {
    match outcome {
        ElectrumOutcome::RpcError { .. } => Ok(None),
        other => result_of(other).map(Some),
    }
}

/// Whether a `listunspent` result has this output.
fn lists_unspent(unspent: &serde_json::Value, txid: &str, vout: u32) -> Result<bool, Error> {
    let bad = || no_result("blockchain.scripthash.listunspent");
    let mut found = false;
    for coin in unspent.as_array().ok_or_else(bad)? {
        let made_by = coin.get("tx_hash").and_then(|v| v.as_str()).ok_or_else(bad)?;
        let index = coin.get("tx_pos").and_then(|v| v.as_u64()).ok_or_else(bad)?;
        found |= made_by == txid && index == u64::from(vout);
    }
    Ok(found)
}

/// An answer that is not what the method gives. Never read as "nothing there": a
/// restore would hide money.
fn no_result(method: &str) -> Error {
    Error::Json(format!("electrum: an answer without its result ({method})"))
}

/// The text of `/tx/:txid/hex`.
fn hex_text(raw: serde_json::Value) -> Result<String, Error> {
    raw.as_str().map(str::to_string).ok_or_else(|| no_result("blockchain.transaction.get"))
}

/// The id and height of each entry of a `get_history` result.
fn history_entries(history: &serde_json::Value) -> Result<Vec<(String, i64)>, Error> {
    let bad = || no_result("blockchain.scripthash.get_history");
    let entry = |e: &serde_json::Value| Some((e.get("tx_hash")?.as_str()?.to_string(), e.get("height")?.as_i64()?));
    history.as_array().ok_or_else(bad)?.iter().map(|e| entry(e).ok_or_else(bad)).collect()
}

/// The text of `/address/:a` from its `get_history` and `get_balance` results
/// ([`ElectrumTransport::address_stats_route`]).
fn stats_text(history: &serde_json::Value, balance: &serde_json::Value) -> Result<String, Error> {
    let entries = history_entries(history)?;
    let chain_n = entries.iter().filter(|(_, height)| *height > 0).count();
    let mem_n = entries.len() - chain_n;
    let sats = |name: &str| {
        let number = balance.get(name).and_then(|v| v.as_i64());
        number.ok_or_else(|| no_result("blockchain.scripthash.get_balance"))
    };
    let (confirmed, unconfirmed) = (sats("confirmed")?, sats("unconfirmed")?);
    let chain_funded = confirmed.max(0) as u64;
    let (mempool_funded, mempool_spent) =
        if unconfirmed >= 0 { (unconfirmed as u64, 0u64) } else { (0u64, unconfirmed.unsigned_abs()) };
    Ok(serde_json::json!({
        "chain_stats": {"tx_count": chain_n, "funded_txo_sum": chain_funded, "spent_txo_sum": 0},
        "mempool_stats": {"tx_count": mem_n, "funded_txo_sum": mempool_funded, "spent_txo_sum": mempool_spent},
    })
    .to_string())
}

/// What a path asks, if it can be asked in a group.
enum Question {
    /// `/address/:a`: two request lines.
    Stats { scripthash: String },
    /// `/tx/:txid/hex`: one.
    TxHex { txid: String },
}

impl Question {
    /// `None`: the path is asked alone, with [`Transport::get_text`]. So is a
    /// transaction id that is none: the lines of a group have a known length.
    fn of(path: &str) -> Option<Self> {
        if let Some(address) = path.strip_prefix("/address/") {
            let scripthash = scripthash_for_address(address)?;
            return Some(Question::Stats { scripthash });
        }
        let txid = path.strip_prefix("/tx/")?.strip_suffix("/hex")?;
        let is_id = txid.len() == 64 && txid.bytes().all(|b| b.is_ascii_hexdigit());
        is_id.then(|| Question::TxHex { txid: txid.into() })
    }

    fn lines(&self) -> usize {
        match self {
            Question::Stats { .. } => 2,
            Question::TxHex { .. } => 1,
        }
    }
}

/// `server.features`'s `genesis_hash` + `server.version`'s server/protocol
/// strings + the current tip height, folded into one status the app can
/// render (and use for the network check — see [`network_matches_genesis`]
/// below, called with the network's own expected hash: this app's
/// `Network::Testnet4` intentionally does NOT share `bitcoin::Network`'s
/// testnet3 genesis, so the comparison is a plain string match the CALLER
/// supplies both sides of, never keyed off `bitcoin::Network` here).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElectrumStatus {
    pub server_version: String,
    pub protocol: String,
    pub tip_height: u64,
    /// Hex genesis block hash, exactly as `server.features` reports it.
    pub genesis_hash: String,
}

/// Pure, case-insensitive genesis-hash comparison — deliberately NOT a
/// `bitcoin::Network`-keyed method (see [`ElectrumStatus`]'s doc comment):
/// this app's `Network::Testnet4` encodes addresses as `bitcoin::Network::
/// Testnet` (`derive.rs`), so keying a genesis check off `bitcoin::Network`
/// here would compare a testnet4 server's genesis against the WRONG
/// (testnet3) expected hash. The caller resolves `expected_genesis_hex`
/// from its own `Network` and hands both strings in.
pub fn network_matches_genesis(genesis_hash: &str, expected_genesis_hex: &str) -> bool {
    genesis_hash.trim().eq_ignore_ascii_case(expected_genesis_hex.trim())
}

/// Electrum protocol chain backend — see the module doc comment.
pub struct ElectrumTransport {
    /// Without the brackets of an IPv6 address ([`Self::host_port`] adds them).
    host: String,
    port: u16,
    /// [`RW_TIMEOUT`]; tests set a short one.
    rw_timeout: Duration,
    next_id: AtomicU64,
    /// U7 request counter — see
    /// [`super::transport::Transport::request_count`].
    request_count: AtomicU32,
}

impl std::fmt::Debug for ElectrumTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ElectrumTransport").field("host", &self.host).field("port", &self.port).finish()
    }
}

impl ElectrumTransport {
    /// `rest` is the base URL with the `electrum+` prefix already stripped
    /// by [`super::transport::AnyTransport::new`] — e.g. `tcp://host:port`.
    /// `electrum+ssl://` is refused one layer up, before this ever runs. An
    /// error names the problem and quotes no part of the URL.
    pub fn new(rest: &str) -> Result<Self, Error> {
        let after = rest
            .strip_prefix("tcp://")
            .ok_or_else(|| Error::Http("electrum+ URL: only the tcp scheme is supported".into()))?;
        // Tolerate (and ignore) a stray trailing path/slash, same tolerance
        // `CoreRpcTransport::new` gives its own RPC endpoint.
        let authority = after.split('/').next().unwrap_or(after);
        let (host, port) =
            authority.rsplit_once(':').ok_or_else(|| Error::Http("electrum+tcp URL missing a port".into()))?;
        // The brackets of an IPv6 host are URL syntax: no resolver takes them.
        let host = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(host);
        if host.is_empty() {
            return Err(Error::Http("electrum+tcp URL missing a host".into()));
        }
        let port: u16 = port.parse().map_err(|_| Error::Http("electrum+tcp URL: invalid port".into()))?;
        if host.contains('@') || !colons_only_in_ipv6(host) {
            return Err(Error::Http("electrum+tcp URL: invalid host".into()));
        }
        Ok(ElectrumTransport {
            host: host.to_string(),
            port,
            rw_timeout: RW_TIMEOUT,
            next_id: AtomicU64::new(1),
            request_count: AtomicU32::new(0),
        })
    }

    /// Identifies this node for the shared [`esplora_shape`] tx-JSON cache
    /// — distinct from `CoreRpcTransport::node_key`'s `http://…` shape, so
    /// the two backends' cache entries can never collide even if pointed
    /// at the same host:port (they never legitimately would be, but the
    /// cache key makes that moot).
    fn node_key(&self) -> String {
        format!("electrum://{}", self.host_port())
    }

    /// `host:port`, an IPv6 host in brackets.
    fn host_port(&self) -> String {
        if self.host.contains(':') {
            format!("[{}]:{}", self.host, self.port)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }

    fn resolve(&self) -> Result<SocketAddr, Error> {
        (self.host.as_str(), self.port)
            .to_socket_addrs()
            .map_err(|e| Error::Transport(format!("electrum resolve {}: {e}", self.host_port())))?
            .next()
            .ok_or_else(|| Error::Transport(format!("electrum: no address for {}", self.host_port())))
    }

    /// One fresh TCP connection, per the plan's v1 choice ("a fresh stream
    /// per request is acceptable for v1; if you keep one stream, guard it
    /// with a Mutex and reconnect on any I/O error") — simplest correct
    /// thing, and it sidesteps ever having to distinguish an unsolicited
    /// notification arriving between calls from one arriving as a
    /// same-connection response (each connection carries one request, or one
    /// group of them: [`Self::call_together`]).
    fn connect(&self) -> Result<TcpStream, Error> {
        let addr = self.resolve()?;
        let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT)
            .map_err(|e| Error::Transport(format!("electrum connect {}: {e}", self.host_port())))?;
        // Best-effort — a platform that refuses to set these still gets a
        // working (if unbounded) connection rather than a hard failure.
        let _ = stream.set_read_timeout(Some(self.rw_timeout));
        let _ = stream.set_write_timeout(Some(self.rw_timeout));
        Ok(stream)
    }

    /// The line of one JSON-RPC 2.0 request, and its id.
    fn request_line(&self, method: &str, params: serde_json::Value) -> (u64, String) {
        #[cfg(debug_assertions)]
        eprintln!("cb: electrum {method}");
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let req = serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        (id, format!("{req}\n"))
    }

    /// Write request lines to a fresh connection. The error is the text of an
    /// [`Error::Transport`].
    fn send(&self, lines: &str) -> Result<BufReader<TcpStream>, String> {
        let mut stream = self.connect().map_err(|e| match e {
            Error::Transport(m) => m,
            e => e.to_string(),
        })?;
        stream.write_all(lines.as_bytes()).map_err(|e| format!("electrum write: {e}"))?;
        Ok(BufReader::new(stream))
    }

    /// One newline-delimited JSON-RPC 2.0 request/response round trip.
    fn call_raw(&self, method: &str, params: serde_json::Value) -> ElectrumOutcome {
        let (_, line) = self.request_line(method, params);
        match self.send(&line).and_then(|mut reader| read_answer(&mut reader).map_err(NoAnswer::text)) {
            Ok(answer) => outcome_of(&answer),
            Err(m) => ElectrumOutcome::Transport(m),
        }
    }

    /// Many requests on one fresh connection: all are written, then the answers
    /// are read, which a server may give in any order. One outcome per request, in
    /// the order asked. An answer that is missing, or whose id was not asked or was
    /// answered before, fails all of them.
    ///
    /// This cannot deadlock (each side waiting for the other to read), because we
    /// never wait in the write: at most [`MOST_LINES`] lines, each under 200 bytes
    /// as [`Question::of`] lets only known lengths in, are below 4 KB. The send
    /// buffer takes that even if the server reads nothing yet, and from then on
    /// we only read.
    fn call_together(&self, requests: Vec<(&str, serde_json::Value)>) -> Result<Vec<ElectrumOutcome>, NoAnswer> {
        let mut lines = String::new();
        let mut waiting = HashMap::new();
        for (at, (method, params)) in requests.into_iter().enumerate() {
            let (id, line) = self.request_line(method, params);
            lines.push_str(&line);
            waiting.insert(id, at);
        }
        let mut reader = self.send(&lines).map_err(NoAnswer::Failed)?;
        let mut answers = BTreeMap::new();
        while !waiting.is_empty() {
            let answer = read_answer(&mut reader)?;
            let asked = answer.get("id").and_then(|id| id.as_u64()).and_then(|id| waiting.remove(&id));
            let at = asked.ok_or_else(|| NoAnswer::Failed("electrum: an answer to no open request".into()))?;
            answers.insert(at, outcome_of(&answer));
        }
        Ok(answers.into_values().collect())
    }

    /// The outcome of each request, in the order asked, in groups. After a group that is
    /// too late the rest goes one by one, as in [`Self::answer_group`].
    fn call_many(&self, requests: Vec<(&str, serde_json::Value)>) -> Result<Vec<ElectrumOutcome>, Error> {
        self.request_count.fetch_add(requests.len() as u32, Ordering::Relaxed);
        let mut outcomes = Vec::new();
        let mut alone = false;
        for group in requests.chunks(MOST_LINES) {
            if !alone {
                match self.call_together(group.to_vec()) {
                    Ok(answers) => {
                        outcomes.extend(answers);
                        continue;
                    }
                    Err(NoAnswer::TooLate(_)) => alone = true,
                    Err(NoAnswer::Failed(m)) => return Err(Error::Transport(m)),
                }
            }
            for (method, params) in group {
                match self.call_raw(method, params.clone()) {
                    ElectrumOutcome::Transport(m) => return Err(Error::Transport(m)),
                    answer => outcomes.push(answer),
                }
            }
        }
        Ok(outcomes)
    }

    /// The transactions with these ids; `None` for one that the server lacks.
    fn raw_txs(&self, txids: &[Txid]) -> Result<Vec<Option<RawTx>>, Error> {
        let ask = |id: &Txid| ("blockchain.transaction.get", serde_json::json!([txid_hex(id), false]));
        let outcomes = self.call_many(txids.iter().map(ask).collect())?;
        let read = |(id, outcome): (&Txid, ElectrumOutcome)| match outcome {
            ElectrumOutcome::RpcError { code: Some(2), .. } => Ok(None),
            other => tx_from_hex(id, &hex_text(result_of(other)?)?).map(Some),
        };
        txids.iter().zip(outcomes).map(read).collect()
    }

    /// The transaction in the history of a script that spends `coin`, which the server
    /// does not list as unspent. `seen` has the transactions that this question has
    /// fetched so far: several coins can have the same script.
    fn spender_in(
        &self,
        history: &serde_json::Value,
        coin: &Outpoint,
        seen: &mut BTreeMap<Txid, Option<RawTx>>,
    ) -> Result<Spender, Error> {
        let made_by = txid_hex(&split_outpoint(coin).0);
        let entries = history_entries(history)?;
        let made_at = entries.iter().find(|(id, _)| *id == made_by).map_or(0, |(_, height)| *height);
        // In a block before that of the coin nothing can spend it.
        let later = entries.iter().filter(|(id, height)| *id != made_by && (*height <= 0 || *height >= made_at));
        let later = later.map(|(id, _)| txid_from_hex(id)).collect::<Result<Vec<_>, _>>()?;
        if later.len() > MOST_CANDIDATES {
            return Ok(Spender::NotKnown);
        }
        for group in later.chunks(MOST_LINES) {
            let missing: Vec<Txid> = group.iter().filter(|id| !seen.contains_key(*id)).copied().collect();
            seen.extend(missing.iter().copied().zip(self.raw_txs(&missing)?));
            for txid in group {
                if let Some((raw, _)) = seen[txid].as_ref().filter(|(_, tx)| places::spends(tx, coin)) {
                    return Ok(Spender::Transaction { txid: *txid, raw: raw.clone() });
                }
            }
        }
        Ok(Spender::NotKnown)
    }

    /// One try of [`Transport::tx_places`]: `None` where the answers do not fit together,
    /// as they do when a block arrives between them.
    fn places_once(&self, txids: &[Txid]) -> Result<Vec<Option<TxPlace>>, Error> {
        let ask = |id: &Txid| ("blockchain.transaction.get", serde_json::json!([txid_hex(id), true]));
        let outcomes = self.call_many(txids.iter().map(ask).collect())?;
        let tip = self.tip_height()?;
        let mut found = vec![Some(TxPlace::NotKnown); txids.len()];
        let mut in_blocks = Vec::new();
        let mut requests = Vec::new();
        for (at, (txid, outcome)) in txids.iter().zip(outcomes).enumerate() {
            let Some(tx) = told(outcome)? else {
                continue;
            };
            let bad = || no_result("blockchain.transaction.get");
            tx_from_hex(txid, tx.get("hex").and_then(|v| v.as_str()).ok_or_else(bad)?)?;
            let confirmations = tx.get("confirmations").and_then(|v| v.as_u64()).unwrap_or(0);
            let Some(hash) = tx.get("blockhash").and_then(|v| v.as_str()).filter(|_| confirmations > 0) else {
                found[at] = Some(TxPlace::Waiting);
                continue;
            };
            let height = (tip + 1).checked_sub(confirmations).and_then(|h| u32::try_from(h).ok());
            let Some(height) = height else {
                found[at] = None;
                continue;
            };
            in_blocks.push((at, height, txid_from_hex(hash)?));
            requests.push(("blockchain.block.header", serde_json::json!([height])));
            requests.push(("blockchain.transaction.get_merkle", serde_json::json!([txid_hex(txid), height])));
        }
        let mut outcomes = self.call_many(requests)?.into_iter();
        let mut next = || outcomes.next().expect("one outcome per request");
        for (at, height, hash) in in_blocks {
            let (header, proof) = (told(next())?, told(next())?);
            let header = header.and_then(|h| hex::decode(h.as_str()?).ok());
            let Some(header) = header.filter(|h| places::header_hash(h) == hash) else {
                found[at] = None;
                continue;
            };
            let position = match proof {
                Some(proof) => {
                    let proof = serde_json::from_value(proof);
                    let proof = proof.map_err(|_| no_result("blockchain.transaction.get_merkle"))?;
                    Some(places::proven_position(&txids[at], height, &header, &proof)?)
                }
                None => None,
            };
            found[at] = Some(TxPlace::InBlock(BlockPlace { height, hash, position }));
        }
        Ok(found)
    }

    /// The texts of a group of paths, as [`Transport::get_text`] gives them.
    ///
    /// A server can work through all lines of a group before it sends the first
    /// answer, so a slow one can be too late for a group and in time for each
    /// question. A group that is too late is asked again one by one, each with its
    /// own timeout, and sets `alone`: the caller sends no further group. Any other
    /// error stays one.
    fn answer_group(&self, group: &[(&String, Question)], alone: &mut bool) -> Result<Vec<String>, Error> {
        if group.is_empty() {
            return Ok(Vec::new());
        }
        let mut requests = Vec::new();
        for (path, question) in group {
            self.count_get(path);
            match question {
                Question::Stats { scripthash } => {
                    requests.push(("blockchain.scripthash.get_history", serde_json::json!([scripthash])));
                    requests.push(("blockchain.scripthash.get_balance", serde_json::json!([scripthash])));
                }
                Question::TxHex { txid } => {
                    requests.push(("blockchain.transaction.get", serde_json::json!([txid, false])));
                }
            }
        }
        let mut outcomes = match self.call_together(requests) {
            Ok(outcomes) => outcomes.into_iter(),
            Err(NoAnswer::TooLate(_)) => {
                *alone = true;
                return group.iter().map(|(path, _)| self.get_text(path)).collect();
            }
            Err(NoAnswer::Failed(m)) => return Err(Error::Transport(m)),
        };
        let mut next = || outcomes.next().expect("one outcome per request");
        let texts = group.iter().map(|(_, question)| match question {
            Question::Stats { .. } => {
                let (history, balance) = (next(), next());
                stats_text(&result_of(history)?, &result_of(balance)?)
            }
            Question::TxHex { txid } => hex_text(tx_result_of(txid, next())?),
        });
        texts.collect()
    }

    /// Trace and count one GET path. Counting is not debug-gated (U7) — see
    /// `HttpTransport::get_text`'s note.
    fn count_get(&self, _path: &str) {
        #[cfg(debug_assertions)]
        eprintln!("cb: http GET {_path}");
        self.request_count.fetch_add(1, Ordering::Relaxed);
    }

    /// [`Self::call_raw`] collapsed to the crate-wide [`Error`] shape —
    /// what every route below uses except [`Self::transaction_get`] (needs
    /// the raw code for the missing-tx → 404 mapping) and
    /// [`Self::broadcast`] (needs the raw message for the 400 mapping).
    fn call(&self, method: &str, params: serde_json::Value) -> Result<serde_json::Value, Error> {
        result_of(self.call_raw(method, params))
    }

    /// `blockchain.headers.subscribe` → tip height. Called with no params
    /// (protocol 1.4's shape — no callback id argument).
    fn tip_height(&self) -> Result<u64, Error> {
        let v = self.call("blockchain.headers.subscribe", serde_json::json!([]))?;
        v.get("height").and_then(|h| h.as_u64()).ok_or_else(|| Error::Json("headers.subscribe: missing height".into()))
    }

    /// `server.version` + `server.features` + the tip — everything the
    /// Settings health line (a later unit) needs.
    pub fn server_status(&self) -> Result<ElectrumStatus, Error> {
        let version = self.call("server.version", serde_json::json!(["graffito", "1.4"]))?;
        let arr = version.as_array().cloned().unwrap_or_default();
        let server_version = arr.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
        let protocol = arr.get(1).and_then(|v| v.as_str()).unwrap_or("").to_string();
        let tip_height = self.tip_height()?;
        let features = self.call("server.features", serde_json::json!([]))?;
        let genesis_hash = features.get("genesis_hash").and_then(|g| g.as_str()).unwrap_or("").to_string();
        Ok(ElectrumStatus { server_version, protocol, tip_height, genesis_hash })
    }

    /// `blockchain.transaction.get [txid, verbose]`, mapping electrs' error
    /// code `2` ("No such mempool or blockchain transaction…") to an
    /// esplora-shaped `"404: …"` — unlike `CoreRpcTransport::
    /// getrawtransaction`'s `-5`, electrs only serves once bitcoind is out
    /// of IBD (plan doc), so code 2 IS positively-established absence,
    /// with no separate txindex/IBD/mempool cross-check needed. The
    /// `"404:"` prefix is load-bearing:
    /// `ChainClient::tx_lookup_status` matches on it verbatim.
    fn transaction_get(&self, txid: &str, verbose: bool) -> Result<serde_json::Value, Error> {
        let method = "blockchain.transaction.get";
        let tx = tx_result_of(txid, self.call_raw(method, serde_json::json!([txid, verbose])))?;
        // The hex of the other form is checked in `hex_text`.
        if verbose && !tx.is_object() {
            return Err(no_result(method));
        }
        Ok(tx)
    }

    /// A prevout not inlined on `vin[].prevout` (a mempool input) is
    /// resolved by fetching the parent tx directly — mirrors
    /// `CoreRpcTransport::resolve_prevout`, sharing its body via
    /// [`esplora_shape::prevout_from_verbose_parent`].
    fn resolve_prevout(&self, parent_txid: &str, vout: u64) -> (Option<String>, u64) {
        let Ok(parent) = self.transaction_get(parent_txid, true) else {
            return (None, 0);
        };
        esplora_shape::prevout_from_verbose_parent(&parent, vout)
    }

    /// `blockchain.transaction.get [txid, true]` → the esplora tx shape,
    /// through the shared [`esplora_shape::verbose_tx_to_esplora_json`] and
    /// the shared confirmed-tx cache (see that module's doc comment for
    /// the safety rule: only a CONFIRMED result is ever cached).
    fn esplora_tx_json(&self, txid: &str, tip: u64) -> Result<serde_json::Value, Error> {
        let cache_key = (self.node_key(), txid.to_string());
        if let Some(cached) = esplora_shape::tx_json_cache_get(&cache_key) {
            return Ok(cached);
        }
        let raw = self.transaction_get(txid, true)?;
        let result =
            esplora_shape::verbose_tx_to_esplora_json(txid, &raw, tip, |ptxid, v| self.resolve_prevout(ptxid, v));
        let confirmed = result.get("status").and_then(|s| s.get("confirmed")).and_then(|c| c.as_bool()).unwrap_or(false);
        esplora_shape::tx_json_cache_maybe_insert(cache_key, confirmed, &result);
        Ok(result)
    }

    /// `blockchain.block.header [height]` → an 80-byte header hex, from
    /// which `block_time` is the little-endian u32 at bytes 68..72 (the
    /// block header's `nTime` field, per the standard 80-byte layout:
    /// version 0..4, prev-hash 4..36, merkle-root 36..68, time 68..72,
    /// bits 72..76, nonce 76..80). `None` on any failure — callers treat
    /// that as "no block_time available", never a hard error (matches
    /// `CoreRpcTransport::utxo_route`'s existing tolerance for a missing
    /// `block_time`).
    fn block_time(&self, height: u64) -> Option<u64> {
        let raw = self.call("blockchain.block.header", serde_json::json!([height])).ok()?;
        let hex_str = raw.as_str()?;
        let bytes = hex::decode(hex_str).ok()?;
        if bytes.len() < 72 {
            return None;
        }
        let t = u32::from_le_bytes(bytes[68..72].try_into().ok()?);
        Some(t as u64)
    }

    /// `address`'s LIGHTWEIGHT history order via `scripthash` — ONE
    /// `blockchain.scripthash.get_history` call, no `transaction.get` at
    /// all: newest first, mempool entries (electrs reports `height <= 0`
    /// for these — 0 = mempool with a confirmed parent, -1 = mempool with
    /// an unconfirmed parent) in the server's own order, then confirmed
    /// entries descending by height (most-recently-mined first) — mirrors
    /// `CoreRpcTransport::wallet_tx_order`'s mempool-then-
    /// descending-confirmations shape (equivalent to descending height at
    /// a fixed tip). Each entry carries `confirmed` (`height > 0`) so a
    /// caller can run [`esplora_shape::paginate_order`] — the window
    /// SELECTION step — before fetching any tx JSON at all
    /// (`../../plans/PLAN-graffito-history-scaling.md`, "Where the O(N)
    /// lives" item 1: the old code fetched + prevout-resolved the
    /// address's ENTIRE history before slicing out the page the caller
    /// asked for). Backs `/address/:a/txs` and `/address/:a/txs/chain/
    /// :after`; `/address/:a` (stats) no longer walks this at all — see
    /// [`Self::address_stats_route`].
    fn address_order(&self, scripthash: &str) -> Result<Vec<(String, bool)>, Error> {
        let history = self.call("blockchain.scripthash.get_history", serde_json::json!([scripthash]))?;
        let mut entries = history_entries(&history)?;
        entries.sort_by(|a, b| {
            let a_mem = a.1 <= 0;
            let b_mem = b.1 <= 0;
            match (a_mem, b_mem) {
                (true, true) => std::cmp::Ordering::Equal,
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                (false, false) => b.1.cmp(&a.1),
            }
        });
        Ok(entries.into_iter().map(|(txid, height)| (txid, height > 0)).collect())
    }

    /// `GET /address/:a` — U2 (`../../plans/PLAN-graffito-history-scaling.md`):
    /// counts come straight from `get_history` (EXACT — electrs' scripthash
    /// index already carries every tx that touches this address on EITHER
    /// side, input or output, so bucketing its entries by `height` needs no
    /// per-tx fetch at all), and the funded/spent SUMS come from
    /// `blockchain.scripthash.get_balance` — zero `transaction.get` calls,
    /// versus the old path's one full-history fetch (+ prevout resolution)
    /// per call, including on the quiet 60s refresh tick this route backs.
    ///
    /// **Consumer-visible change, reported per the plan's instructions**:
    /// `funded_txo_sum`/`spent_txo_sum` are no longer the old esplora-exact
    /// definition (lifetime sum of confirmed-tx outputs TO this address /
    /// lifetime sum of confirmed-tx inputs FROM this address, bucketed by
    /// the SPENDING tx's own confirmed-ness — see the removed
    /// `fold_address_stats` call this route used to make). They now report
    /// `get_balance`'s CURRENT net balance split: `chain_funded` = the
    /// confirmed balance, `mempool_funded`/`mempool_spent` = the
    /// unconfirmed balance (Electrum's protocol allows this to go
    /// negative — "spending confirmed funds via an unconfirmed tx" — which
    /// is reported as `mempool_spent` instead of a negative `funded`).
    /// `spent_txo_sum` under `chain_stats` is always `0` now (no cheap
    /// Electrum call gives a lifetime confirmed-spent sum without exactly
    /// the per-tx walk this unit removes).
    ///
    /// The only two consumers are `Store.addr_stats`'s equality-based
    /// change fingerprint and `ChainClient::address_used`'s `tx_count > 0`
    /// check (never a UI display — grepped repo-wide for this unit).
    /// `tx_count` keeps its EXACT old definition (one increment per tx in
    /// the address's history, same entries as before), so `address_used()`
    /// is byte-for-byte unaffected. The sums stay TRUTHFUL for
    /// fingerprinting: they change whenever the address's current balance
    /// changes, and `tx_count` alone already changes on every other kind of
    /// history event a same-value-swap could hide from a balance-only
    /// comparison (a new tx always adds one more `get_history` entry, in
    /// either bucket).
    fn address_stats_route(&self, scripthash: &str) -> Result<String, Error> {
        let history = self.call("blockchain.scripthash.get_history", serde_json::json!([scripthash]))?;
        let balance = self.call("blockchain.scripthash.get_balance", serde_json::json!([scripthash]))?;
        stats_text(&history, &balance)
    }

    /// `GET /address/:a/utxo` → `blockchain.scripthash.listunspent` —
    /// values are already sats (the Electrum protocol convention, unlike
    /// Core's BTC-float RPC), and `block_time` is resolved per confirmed
    /// coin via [`Self::block_time`] (Core's own `utxo_route` has no cheap
    /// way to do this and stays without one — see
    /// [`esplora_shape::confirmed_status`]'s doc comment).
    fn utxo_route(&self, scripthash: &str) -> Result<String, Error> {
        let method = "blockchain.scripthash.listunspent";
        let result = self.call(method, serde_json::json!([scripthash]))?;
        let coin = |u: &serde_json::Value| {
            let (txid, vout) = (u.get("tx_hash")?.as_str()?, u.get("tx_pos")?.as_u64()?);
            let (value, height) = (u.get("value")?.as_u64()?, u.get("height")?.as_i64()?);
            let confirmed_height = if height > 0 { Some(height as u64) } else { None };
            let block_time = confirmed_height.and_then(|h| self.block_time(h));
            let status = esplora_shape::confirmed_status(confirmed_height, block_time);
            Some(serde_json::json!({"txid": txid, "vout": vout, "value": value, "status": status}))
        };
        let coins = result.as_array().ok_or_else(|| no_result(method))?;
        let items = coins.iter().map(|u| coin(u).ok_or_else(|| no_result(method)));
        let items: Vec<serde_json::Value> = items.collect::<Result<_, _>>()?;
        Ok(serde_json::to_string(&items).unwrap())
    }

    /// `GET /address/:a/txs[/chain/:after]` — page-aware
    /// (`../../plans/PLAN-graffito-history-scaling.md` item 1): computes the
    /// page's txids from [`Self::address_order`]'s lightweight tuples via
    /// [`esplora_shape::paginate_order`] FIRST, then calls
    /// [`Self::esplora_tx_json`] (with its cache + prevout resolution) only
    /// for the ≤ 25/50 txids that page actually needs — never the
    /// address's whole history, which is what the old
    /// fetch-everything-then-`paginate_txs` shape did.
    fn txs_route(&self, scripthash: &str, after: Option<&str>, chain_only: bool) -> Result<String, Error> {
        let tip = self.tip_height()?;
        let order = self.address_order(scripthash)?;
        let page_txids = esplora_shape::paginate_order(order, after, chain_only);
        let mut items = Vec::with_capacity(page_txids.len());
        for txid in page_txids {
            items.push(self.esplora_tx_json(&txid, tip)?);
        }
        Ok(serde_json::to_string(&items).unwrap())
    }

    /// `GET /v1/fees/recommended` → `blockchain.estimatefee` for 1/3/6/144
    /// blocks, floored to `blockchain.relayfee` and forced non-increasing
    /// via the SAME shared helpers `CoreRpcTransport::fee_estimates_route`
    /// uses, then the same quiet-mempool collapse from
    /// `mempool.get_fee_histogram`'s summed vsize.
    fn fee_estimates_route(&self) -> Result<String, Error> {
        let sat_vb = |blocks: u64| -> Option<u64> {
            let v = self.call("blockchain.estimatefee", serde_json::json!([blocks])).ok()?;
            let btc_per_kvb = v.as_f64()?;
            // `-1` is electrs' explicit "no estimate available" — never a
            // real (negative) fee rate.
            if btc_per_kvb < 0.0 {
                return None;
            }
            Some(esplora_shape::btc_per_kvb_to_sat_vb(btc_per_kvb))
        };
        let relay_min = self
            .call("blockchain.relayfee", serde_json::json!([]))
            .ok()
            .and_then(|v| v.as_f64())
            .map(esplora_shape::btc_per_kvb_to_sat_vb)
            .unwrap_or(1);
        let histogram = self.call("mempool.get_fee_histogram", serde_json::json!([])).ok();
        let mempool_vbytes: Option<u64> = histogram.as_ref().and_then(|h| h.as_array()).map(|arr| {
            arr.iter()
                .filter_map(|pair| pair.as_array())
                .filter_map(|p| p.get(1))
                .filter_map(|v| v.as_u64())
                .sum()
        });
        let mempool_loaded = histogram.is_some();
        let fastest = sat_vb(1).unwrap_or(esplora_shape::FASTEST_FALLBACK_SAT_VB);
        let half_hour = sat_vb(3).unwrap_or(esplora_shape::HALF_HOUR_FALLBACK_SAT_VB);
        let hour = sat_vb(6).unwrap_or(esplora_shape::HOUR_FALLBACK_SAT_VB);
        let economy = sat_vb(144).unwrap_or(esplora_shape::ECONOMY_FALLBACK_SAT_VB);
        let (fastest, half_hour, hour, economy) =
            esplora_shape::clamp_fee_tiers(fastest, half_hour, hour, economy, relay_min);
        let (fastest, half_hour, hour, economy) = esplora_shape::quiet_mempool_tiers(
            (fastest, half_hour, hour, economy),
            mempool_vbytes,
            mempool_loaded,
            relay_min,
        );
        Ok(serde_json::json!({
            "fastestFee": fastest,
            "halfHourFee": half_hour,
            "hourFee": hour,
            "economyFee": economy,
            "minimumFee": relay_min,
        })
        .to_string())
    }

    /// `blockchain.transaction.broadcast [hex]` — a rejection maps to
    /// `"400: <reason>"`, matching the shape `crate::friendly_broadcast_err`
    /// already renders for the other two backends.
    fn broadcast(&self, hex: &str) -> Result<String, Error> {
        match self.call_raw("blockchain.transaction.broadcast", serde_json::json!([hex])) {
            ElectrumOutcome::Ok(v) => v
                .as_str()
                .map(str::to_string)
                .ok_or_else(|| Error::Json("electrum broadcast: did not return a txid".into())),
            ElectrumOutcome::RpcError { message, .. } => Err(Error::Http(format!("400: {message}"))),
            ElectrumOutcome::Transport(m) => Err(Error::Transport(m)),
        }
    }
}

/// scripthash = sha256(scriptPubKey), byte-reversed, hex — the Electrum
/// protocol's addressing scheme. Parses `address` PERMISSIVELY
/// (`assume_checked`, plan doc): [`ElectrumTransport::new`] receives no
/// network at construction (same as `CoreRpcTransport`, which also never
/// validates network at the transport layer), so a wrong-network address
/// is not distinguishable here from a right-network one — only a
/// syntactically unparseable string is. `None` on parse failure is the
/// caller's signal to short-circuit to the same empty shapes
/// `CoreRpcTransport::ensure_address_watched` returns for an invalid
/// address.
fn scripthash_for_address(address: &str) -> Option<String> {
    let addr = Address::from_str(address.trim()).ok()?.assume_checked();
    Some(scripthash(addr.script_pubkey().as_bytes()))
}

fn scripthash(script: &[u8]) -> String {
    let mut bytes: Vec<u8> = Sha256::digest(script).to_vec();
    bytes.reverse();
    hex::encode(bytes)
}

impl Transport for ElectrumTransport {
    fn source_name(&self) -> Option<String> {
        Some(self.node_key())
    }

    fn get_text(&self, path: &str) -> Result<String, Error> {
        self.count_get(path);
        if path == "/blocks/tip/height" {
            return Ok(self.tip_height()?.to_string());
        }
        if path == "/v1/fees/recommended" {
            return self.fee_estimates_route();
        }
        if path == "/v1/prices" {
            // No server here knows the price — same as Core RPC; both
            // call sites already degrade via `if let Ok(...)`.
            return Err(Error::Http("electrum has no price oracle".into()));
        }
        if let Some(rest) = path.strip_prefix("/address/") {
            let mut parts = rest.splitn(2, '/');
            let address = parts.next().unwrap_or("");
            if address.is_empty() {
                return Err(Error::Http("404: address missing".into()));
            }
            let sub = parts.next();
            let Some(scripthash) = scripthash_for_address(address) else {
                // Syntactically invalid — same empty-shape short-circuit
                // `CoreRpcTransport` uses for the identical case.
                return match sub {
                    None => Ok(serde_json::json!({
                        "chain_stats": {"tx_count": 0, "funded_txo_sum": 0, "spent_txo_sum": 0},
                        "mempool_stats": {"tx_count": 0, "funded_txo_sum": 0, "spent_txo_sum": 0},
                    })
                    .to_string()),
                    Some("utxo") | Some("txs") => Ok("[]".to_string()),
                    Some(s) if s.starts_with("txs/chain/") => Ok("[]".to_string()),
                    Some(other) => Err(Error::Http(format!("404: no route /address/.../{other}"))),
                };
            };
            return match sub {
                None => self.address_stats_route(&scripthash),
                Some("utxo") => self.utxo_route(&scripthash),
                Some("txs") => self.txs_route(&scripthash, None, false),
                Some(s) if s.starts_with("txs/chain/") => {
                    let after = &s["txs/chain/".len()..];
                    self.txs_route(&scripthash, Some(after), true)
                }
                Some(other) => Err(Error::Http(format!("404: no route /address/.../{other}"))),
            };
        }
        if let Some(rest) = path.strip_prefix("/tx/") {
            if let Some(txid) = rest.strip_suffix("/hex") {
                return hex_text(self.transaction_get(txid, false)?);
            }
            let tip = self.tip_height()?;
            return self.esplora_tx_json(rest, tip).map(|v| v.to_string());
        }
        Err(Error::Http(format!("404: no route for {path}")))
    }

    /// Address numbers and raw transactions go out in groups: over a slow link
    /// the wait is the round trip, not the work. Everything else goes one by one,
    /// and so does the rest of the list after a group whose answers came too late.
    /// [`Transport::request_count`] counts each path once, and once more if it is
    /// asked again after such a group.
    fn get_texts(&self, paths: &[String]) -> Result<Vec<String>, Error> {
        let mut texts = Vec::with_capacity(paths.len());
        let mut group: Vec<(&String, Question)> = Vec::new();
        let mut alone = false;
        for path in paths {
            let question = Question::of(path);
            let lines: usize = group.iter().map(|(_, q)| q.lines()).sum();
            if question.as_ref().is_none_or(|q| lines + q.lines() > MOST_LINES) {
                texts.extend(self.answer_group(&std::mem::take(&mut group), &mut alone)?);
            }
            match question {
                Some(question) if !alone => group.push((path, question)),
                _ => texts.push(self.get_text(path)?),
            }
        }
        texts.extend(self.answer_group(&group, &mut alone)?);
        Ok(texts)
    }

    /// The script of a coin is in the transaction that made it. Whether the coin is
    /// unspent, and what else its script is in, then takes one more round trip. "Nobody"
    /// is only what the server lists as unspent.
    fn spenders(&self, coins: &[Outpoint]) -> Result<Vec<Spender>, Error> {
        let made_by: Vec<Txid> = coins.iter().map(|coin| split_outpoint(coin).0).collect();
        let made = self.raw_txs(&made_by)?;
        let script = |(coin, tx): (&Outpoint, &Option<RawTx>)| {
            tx.as_ref().and_then(|(_, tx)| tx.output_at(coin)).map(|output| scripthash(&output.script_pubkey))
        };
        let scripts: Vec<Option<String>> = coins.iter().zip(&made).map(script).collect();
        let ask = |script: &String| {
            let params = serde_json::json!([script]);
            [("blockchain.scripthash.listunspent", params.clone()), ("blockchain.scripthash.get_history", params)]
        };
        let mut seen = BTreeMap::new();
        let mut outcomes = self.call_many(scripts.iter().flatten().flat_map(ask).collect())?.into_iter();
        let mut found = Vec::new();
        for (coin, script) in coins.iter().zip(&scripts) {
            if script.is_none() {
                found.push(Spender::NotKnown);
                continue;
            }
            let mut next = || told(outcomes.next().expect("one outcome per request"));
            let (unspent, history) = (next()?, next()?);
            let (made_by, vout) = split_outpoint(coin);
            found.push(match (unspent, history) {
                (Some(unspent), _) if lists_unspent(&unspent, &txid_hex(&made_by), vout)? => Spender::Nobody,
                (_, Some(history)) => self.spender_in(&history, coin, &mut seen)?,
                _ => Spender::NotKnown,
            });
        }
        Ok(found)
    }

    fn tx_places(&self, txids: &[Txid]) -> Result<Vec<TxPlace>, Error> {
        let mut found = self.places_once(txids)?;
        if found.contains(&None) {
            found = self.places_once(txids)?;
        }
        let places = found.into_iter().map(|place| place.ok_or_else(contradiction)).collect::<Result<Vec<_>, _>>()?;
        // Such a server has an index: what it does not know is not there.
        for (txid, _) in txids.iter().zip(&places).filter(|(_, place)| !matches!(place, TxPlace::InBlock(_))) {
            esplora_shape::tx_json_cache_forget(&self.node_key(), txid);
        }
        Ok(places)
    }

    fn post_text(&self, path: &str, body: String) -> Result<String, Error> {
        #[cfg(debug_assertions)]
        eprintln!("cb: http POST {path}");
        // Not debug-gated (U7) — see `HttpTransport::get_text`'s note.
        self.request_count.fetch_add(1, Ordering::Relaxed);
        if path != "/tx" {
            return Err(Error::Http(format!("404: no POST route for {path}")));
        }
        self.broadcast(body.trim())
    }

    fn request_count(&self) -> u32 {
        self.request_count.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::client::ChainClient;
    use super::super::transport::{AnyTransport, TxLookupStatus};
    use std::collections::HashMap;
    use std::sync::Mutex;

    // ---- in-process mock Electrum server ----------------------------

    /// A canned answer: `Ok(result)` or `Err((code, message))` for one
    /// `(method, params)` call.
    type Responder = dyn Fn(&str, &serde_json::Value) -> Result<serde_json::Value, (i64, String)> + Send;

    /// One TCP listener on 127.0.0.1:0, ONE background thread (per the
    /// plan's spec) accepting connections serially and answering each with
    /// `responder`. Newline-delimited JSON-RPC 2.0, tolerant of multiple
    /// requests per connection (our own client never sends more than one,
    /// but nothing about the wire format requires that).
    ///
    /// `calls` (`../../plans/PLAN-graffito-history-scaling.md` item 3) is a
    /// per-method call counter — the load-bearing assertion surface for
    /// "page-aware costs O(page), not O(history)": a test asserts the exact
    /// number of `transaction.get` (etc.) calls a route made, not merely
    /// that it returned the right JSON.
    struct MockElectrumServer {
        addr: std::net::SocketAddr,
        calls: std::sync::Arc<Mutex<HashMap<String, usize>>>,
        /// The number of requests on each connection so far.
        connections: std::sync::Arc<Mutex<Vec<usize>>>,
    }

    impl MockElectrumServer {
        fn start<F>(responder: F) -> Self
        where
            F: Fn(&str, &serde_json::Value) -> Result<serde_json::Value, (i64, String)> + Send + 'static,
        {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind mock electrum server");
            let addr = listener.local_addr().expect("local_addr");
            let responder: Box<Responder> = Box::new(responder);
            let calls: std::sync::Arc<Mutex<HashMap<String, usize>>> = std::sync::Arc::new(Mutex::new(HashMap::new()));
            let calls_thread = calls.clone();
            let connections = std::sync::Arc::new(Mutex::new(Vec::new()));
            let connections_thread = connections.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(stream) = stream else { continue };
                    connections_thread.lock().unwrap().push(0);
                    let mut reader = BufReader::new(stream.try_clone().expect("clone stream"));
                    let mut writer = stream;
                    let mut line = String::new();
                    loop {
                        line.clear();
                        let n = match reader.read_line(&mut line) {
                            Ok(n) => n,
                            Err(_) => break,
                        };
                        if n == 0 {
                            break;
                        }
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        let req: serde_json::Value = match serde_json::from_str(trimmed) {
                            Ok(v) => v,
                            Err(_) => continue,
                        };
                        *connections_thread.lock().unwrap().last_mut().unwrap() += 1;
                        let id = req.get("id").cloned().unwrap_or(serde_json::Value::Null);
                        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("").to_string();
                        let params = req.get("params").cloned().unwrap_or(serde_json::Value::Null);
                        *calls_thread.lock().expect("mock call-counter mutex poisoned").entry(method.clone()).or_insert(0) += 1;
                        let resp = match responder(&method, &params) {
                            Ok(result) => serde_json::json!({"jsonrpc": "2.0", "id": id, "result": result}),
                            Err((code, message)) => {
                                serde_json::json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
                            }
                        };
                        let mut out = serde_json::to_string(&resp).expect("serialize mock response");
                        out.push('\n');
                        if writer.write_all(out.as_bytes()).is_err() {
                            break;
                        }
                    }
                }
            });
            MockElectrumServer { addr, calls, connections }
        }

        fn url(&self) -> String {
            format!("tcp://{}", self.addr)
        }

        /// Real call count for one JSON-RPC method so far — the item-3 call-
        /// count assertion surface.
        fn call_count(&self, method: &str) -> usize {
            self.calls.lock().expect("mock call-counter mutex poisoned").get(method).copied().unwrap_or(0)
        }
    }

    /// A minimal Core-shaped verbose tx: one output paying `address` (BTC
    /// float, converted to sats by the shared conversion), empty vin,
    /// `confirmations` as given (0 = mempool). Good enough for every test
    /// below — none needs a real second input.
    fn verbose_tx(confirmations: u64, address: &str, value_btc: f64, script_type: &str) -> serde_json::Value {
        serde_json::json!({
            "confirmations": confirmations,
            "blocktime": 1_700_000_000u64,
            "vin": [],
            "vout": [{
                "value": value_btc,
                "scriptPubKey": {"address": address, "type": script_type, "hex": "deadbeef"},
            }],
        })
    }

    /// An 80-byte block header hex with `nTime` (LE u32 at bytes 68..72)
    /// set to `time`; every other byte is zero (irrelevant to
    /// `block_time`).
    fn header_hex_with_time(time: u32) -> String {
        let mut bytes = vec![0u8; 80];
        bytes[68..72].copy_from_slice(&time.to_le_bytes());
        hex::encode(bytes)
    }

    /// A real, checksum-valid P2WPKH address (via notes-core's own bech32
    /// encoder, not a hand-copied string) — `scripthash_for_address` must
    /// actually parse it for these tests to exercise the real routes
    /// rather than the invalid-address short-circuit.
    fn test_addr() -> String {
        notes_core::address::p2wpkh_address(notes_core::Network::Mainnet, &[0x11; 20])
    }

    fn test_addr2() -> String {
        notes_core::address::p2wpkh_address(notes_core::Network::Mainnet, &[0x22; 20])
    }

    // ---- server.version/features/tip + genesis compare ---------------

    #[test]
    fn server_status_and_genesis_compare() {
        let genesis = "000000000019d6689c085ae165831e934ff763ae46a2a6c172b3f1b60a8ce26f";
        let srv = MockElectrumServer::start(move |method, _params| match method {
            "server.version" => Ok(serde_json::json!(["electrs/0.10.10", "1.4"])),
            "server.features" => Ok(serde_json::json!({"genesis_hash": genesis, "hosts": {"tcp_port": 50001}})),
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 900_000, "hex": "00"})),
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let status = t.server_status().unwrap();
        assert_eq!(status.server_version, "electrs/0.10.10");
        assert_eq!(status.protocol, "1.4");
        assert_eq!(status.tip_height, 900_000);
        assert_eq!(status.genesis_hash, genesis);

        assert!(network_matches_genesis(&status.genesis_hash, genesis));
        assert!(network_matches_genesis(&status.genesis_hash, &genesis.to_uppercase()));
        assert!(!network_matches_genesis(
            &status.genesis_hash,
            "00000000da84f2bafbbc53dee25a72ae507ff4914b867c565be350b0da8bf043"
        ));
    }

    // ---- address stats: U2 — get_history counts + get_balance sums,
    // ZERO transaction.get (`../../plans/PLAN-graffito-history-scaling.md`) --

    #[test]
    fn address_stats_uses_get_balance_not_transaction_get() {
        let srv = MockElectrumServer::start(|method, _params| match method {
            "blockchain.scripthash.get_history" => Ok(serde_json::json!([
                {"tx_hash": "tx1", "height": 100},
                {"tx_hash": "tx2", "height": 0},
            ])),
            "blockchain.scripthash.get_balance" => Ok(serde_json::json!({"confirmed": 50_000, "unconfirmed": 20_000})),
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text(&format!("/address/{}", test_addr())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["chain_stats"]["tx_count"], 1);
        assert_eq!(v["chain_stats"]["funded_txo_sum"], 50_000);
        assert_eq!(v["chain_stats"]["spent_txo_sum"], 0);
        assert_eq!(v["mempool_stats"]["tx_count"], 1);
        assert_eq!(v["mempool_stats"]["funded_txo_sum"], 20_000);
        assert_eq!(v["mempool_stats"]["spent_txo_sum"], 0);
        assert_eq!(srv.call_count("blockchain.transaction.get"), 0, "U2: stats must never fetch a tx");
        assert_eq!(srv.call_count("blockchain.scripthash.get_balance"), 1);
        assert_eq!(srv.call_count("blockchain.scripthash.get_history"), 1);
    }

    /// Electrum's `get_balance.unconfirmed` can go negative ("spending
    /// confirmed funds via an unconfirmed tx") — must map to
    /// `mempool_spent`, never panic on the `as u64` cast or silently clamp
    /// to a wrong-but-passing zero on both sides.
    #[test]
    fn address_stats_negative_unconfirmed_balance_becomes_mempool_spent() {
        let srv = MockElectrumServer::start(|method, _params| match method {
            "blockchain.scripthash.get_history" => Ok(serde_json::json!([{"tx_hash": "tx1", "height": 0}])),
            "blockchain.scripthash.get_balance" => Ok(serde_json::json!({"confirmed": 0, "unconfirmed": -1500})),
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text(&format!("/address/{}", test_addr())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["mempool_stats"]["funded_txo_sum"], 0);
        assert_eq!(v["mempool_stats"]["spent_txo_sum"], 1500);
        assert_eq!(srv.call_count("blockchain.transaction.get"), 0);
    }

    /// Prevout resolution (a mempool-style input with no inlined
    /// `prevout`) still works — it moved from the old stats fold into
    /// `txs_route`'s per-tx materialization, and still costs exactly one
    /// extra `transaction.get` for the parent, on top of the tx itself.
    #[test]
    fn txs_route_resolves_prevout_for_missing_inline_data() {
        let addr = test_addr();
        let addr_for_mock = addr.clone();
        let srv = MockElectrumServer::start(move |method, params| match method {
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 105, "hex": "00"})),
            "blockchain.scripthash.get_history" => Ok(serde_json::json!([{"tx_hash": "tx1", "height": 100}])),
            "blockchain.transaction.get" => {
                let arr = params.as_array().cloned().unwrap_or_default();
                let txid = arr.first().and_then(|v| v.as_str()).unwrap_or("");
                match txid {
                    "tx1" => {
                        let mut tx = verbose_tx(6, &addr_for_mock, 0.0005, "witness_v0_keyhash");
                        // No inlined prevout — forces resolution via a
                        // parent fetch (like a mempool input's parent).
                        tx["vin"] = serde_json::json!([{"txid": "parent1", "vout": 0}]);
                        Ok(tx)
                    }
                    "parent1" => Ok(verbose_tx(50, &addr_for_mock, 0.0003, "witness_v0_keyhash")),
                    other => Err((2, format!("no such tx {other}"))),
                }
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text(&format!("/address/{}/txs", test_addr())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let items = v.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["vin"][0]["prevout"]["scriptpubkey_address"], addr);
        assert_eq!(items[0]["vin"][0]["prevout"]["value"], 30_000);
        // tx1 itself, plus one parent fetch for the unresolved prevout.
        assert_eq!(srv.call_count("blockchain.transaction.get"), 2);
    }

    // ---- utxo route: block_time from the header -----------------------

    #[test]
    fn utxo_route_resolves_block_time_from_header() {
        let time = 1_700_000_000u32;
        let header = header_hex_with_time(time);
        let srv = MockElectrumServer::start(move |method, params| match method {
            "blockchain.scripthash.listunspent" => Ok(serde_json::json!([
                {"tx_hash": "u1", "tx_pos": 0, "height": 50, "value": 12_345},
                {"tx_hash": "u2", "tx_pos": 1, "height": 0, "value": 6_789},
            ])),
            "blockchain.block.header" => {
                let h = params.as_array().and_then(|a| a.first()).and_then(|v| v.as_u64());
                assert_eq!(h, Some(50));
                Ok(serde_json::json!(header))
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text(&format!("/address/{}/utxo", test_addr())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let items = v.as_array().unwrap();
        assert_eq!(items.len(), 2);
        let u1 = &items[0];
        assert_eq!(u1["value"], 12_345);
        assert_eq!(u1["status"]["confirmed"], true);
        assert_eq!(u1["status"]["block_height"], 50);
        assert_eq!(u1["status"]["block_time"], time as u64);
        let u2 = &items[1];
        assert_eq!(u2["value"], 6_789);
        assert_eq!(u2["status"]["confirmed"], false);
        assert!(u2["status"].get("block_time").is_none());
    }

    // ---- txs route ordering + pagination -----------------------------

    #[test]
    fn txs_route_orders_mempool_first_then_descending_height() {
        let srv = MockElectrumServer::start(|method, params| match method {
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 1_000, "hex": "00"})),
            "blockchain.scripthash.get_history" => Ok(serde_json::json!([
                {"tx_hash": "c_low", "height": 10},
                {"tx_hash": "mem1", "height": 0},
                {"tx_hash": "c_high", "height": 900},
                {"tx_hash": "mem2", "height": -1},
            ])),
            "blockchain.transaction.get" => {
                let arr = params.as_array().cloned().unwrap_or_default();
                let txid = arr.first().and_then(|v| v.as_str()).unwrap_or("");
                let confirmations = match txid {
                    "c_low" => 991,   // tip 1000 - height 10 + 1
                    "c_high" => 101,  // tip 1000 - height 900 + 1
                    _ => 0,
                };
                Ok(verbose_tx(confirmations, &test_addr(), 0.0001, "witness_v0_keyhash"))
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text(&format!("/address/{}/txs", test_addr())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let ids: Vec<&str> = v.as_array().unwrap().iter().map(|t| t["txid"].as_str().unwrap()).collect();
        // Mempool entries first (server order preserved: mem1 then mem2),
        // then confirmed descending by height: c_high (900) before c_low (10).
        assert_eq!(ids, vec!["mem1", "mem2", "c_high", "c_low"]);
    }

    #[test]
    fn txs_chain_pagination_confirmed_only_caps_at_25() {
        let heights: Vec<i64> = (1..=30).collect(); // 30 confirmed txs, heights 1..=30
        let srv = MockElectrumServer::start(move |method, params| match method {
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 1_000, "hex": "00"})),
            "blockchain.scripthash.get_history" => {
                let entries: Vec<serde_json::Value> = heights
                    .iter()
                    .map(|h| serde_json::json!({"tx_hash": format!("c{h}"), "height": h}))
                    .chain(std::iter::once(serde_json::json!({"tx_hash": "mem1", "height": 0})))
                    .collect();
                Ok(serde_json::json!(entries))
            }
            "blockchain.transaction.get" => {
                let arr = params.as_array().cloned().unwrap_or_default();
                let txid = arr.first().and_then(|v| v.as_str()).unwrap_or("");
                let confirmations = if let Some(h) = txid.strip_prefix('c').and_then(|s| s.parse::<u64>().ok()) {
                    1_000 - h + 1
                } else {
                    0
                };
                Ok(verbose_tx(confirmations, &test_addr(), 0.0001, "witness_v0_keyhash"))
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();

        // Plain /txs: mempool + confirmed, capped at 50 (31 total here).
        let json = t.get_text(&format!("/address/{}/txs", test_addr())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v.as_array().unwrap().len(), 31);

        // /txs/chain/:after — confirmed only, 25 max, newest-first (c30 first).
        let json = t.get_text(&format!("/address/{}/txs/chain/c30", test_addr())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let ids: Vec<&str> = v.as_array().unwrap().iter().map(|t| t["txid"].as_str().unwrap()).collect();
        assert_eq!(ids.len(), 25);
        assert_eq!(ids[0], "c29");
        assert!(!ids.contains(&"mem1"));
    }

    // ---- page-aware pagination: exact call counts + byte-identity
    // (`../../plans/PLAN-graffito-history-scaling.md`, "Where the O(N) lives"
    // items 1 + 3) --------------------------------------------------------

    /// A FRESH mock (own port -> its own `TX_JSON_CACHE` key namespace, so
    /// no cross-test cache carryover) with 60 confirmed txs + 2 mempool
    /// txs: the plain `/address/:a/txs` page (cap 50, mempool-first) must
    /// cost EXACTLY 50 `transaction.get` calls — the page's own txs, never
    /// the address's full 62-tx history. This is the direct measurement
    /// behind the "406 calls for N=162" defect this unit fixes.
    #[test]
    fn txs_route_plain_page_costs_exactly_the_page_not_the_history() {
        let heights: Vec<i64> = (1..=60).collect();
        let srv = MockElectrumServer::start(move |method, params| match method {
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 1_000, "hex": "00"})),
            "blockchain.scripthash.get_history" => {
                let entries: Vec<serde_json::Value> = heights
                    .iter()
                    .map(|h| serde_json::json!({"tx_hash": format!("c{h}"), "height": h}))
                    .chain([
                        serde_json::json!({"tx_hash": "mem0", "height": 0}),
                        serde_json::json!({"tx_hash": "mem1", "height": -1}),
                    ])
                    .collect();
                Ok(serde_json::json!(entries))
            }
            "blockchain.transaction.get" => {
                let arr = params.as_array().cloned().unwrap_or_default();
                let txid = arr.first().and_then(|v| v.as_str()).unwrap_or("");
                let confirmations = if let Some(h) = txid.strip_prefix('c').and_then(|s| s.parse::<u64>().ok()) {
                    1_000 - h + 1
                } else {
                    0
                };
                Ok(verbose_tx(confirmations, &test_addr(), 0.0001, "witness_v0_keyhash"))
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text(&format!("/address/{}/txs", test_addr())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        // 62 in history (2 mempool + 60 confirmed), plain /txs caps at 50 —
        // mempool-first, so 2 mempool + 48 confirmed.
        assert_eq!(v.as_array().unwrap().len(), 50);
        assert_eq!(srv.call_count("blockchain.transaction.get"), 50, "must materialize only the 50-item page");
        assert_eq!(srv.call_count("blockchain.scripthash.get_history"), 1);
    }

    /// Same history, but a FRESH mock and a single `/txs/chain/:after`
    /// call (as if this were the very first page a caller ever requested
    /// past some earlier cursor) — must cost exactly 25 `transaction.get`,
    /// never the other 34 confirmed txs beyond the cursor.
    #[test]
    fn txs_route_chain_page_costs_exactly_25_not_the_rest() {
        let heights: Vec<i64> = (1..=60).collect();
        let srv = MockElectrumServer::start(move |method, params| match method {
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 1_000, "hex": "00"})),
            "blockchain.scripthash.get_history" => {
                let entries: Vec<serde_json::Value> =
                    heights.iter().map(|h| serde_json::json!({"tx_hash": format!("c{h}"), "height": h})).collect();
                Ok(serde_json::json!(entries))
            }
            "blockchain.transaction.get" => {
                let arr = params.as_array().cloned().unwrap_or_default();
                let txid = arr.first().and_then(|v| v.as_str()).unwrap_or("");
                let confirmations = if let Some(h) = txid.strip_prefix('c').and_then(|s| s.parse::<u64>().ok()) {
                    1_000 - h + 1
                } else {
                    0
                };
                Ok(verbose_tx(confirmations, &test_addr(), 0.0001, "witness_v0_keyhash"))
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        // Cursor = c60 (the newest confirmed txid) — the next page is
        // c59..c35 (25 items), never touching c34..c1.
        let json = t.get_text(&format!("/address/{}/txs/chain/c60", test_addr())).unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        let ids: Vec<&str> = v.as_array().unwrap().iter().map(|t| t["txid"].as_str().unwrap()).collect();
        assert_eq!(ids.len(), 25);
        assert_eq!(ids[0], "c59");
        assert_eq!(ids[24], "c35");
        assert_eq!(srv.call_count("blockchain.transaction.get"), 25, "must materialize only the 25-item page");
    }

    /// The quiet-tick shape: `/address/:a` twice in a row costs exactly the
    /// same 2 RPCs (`get_history` + `get_balance`) EACH time — no growth
    /// with history size, and no `transaction.get` ever.
    #[test]
    fn address_stats_quiet_tick_costs_two_rpcs_per_call() {
        let srv = MockElectrumServer::start(|method, _params| match method {
            "blockchain.scripthash.get_history" => Ok(serde_json::json!([
                {"tx_hash": "tx1", "height": 100},
                {"tx_hash": "tx2", "height": 0},
            ])),
            "blockchain.scripthash.get_balance" => Ok(serde_json::json!({"confirmed": 50_000, "unconfirmed": 20_000})),
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let _ = t.get_text(&format!("/address/{}", test_addr())).unwrap();
        assert_eq!(srv.call_count("blockchain.scripthash.get_history"), 1);
        assert_eq!(srv.call_count("blockchain.scripthash.get_balance"), 1);
        let _ = t.get_text(&format!("/address/{}", test_addr())).unwrap();
        assert_eq!(srv.call_count("blockchain.scripthash.get_history"), 2);
        assert_eq!(srv.call_count("blockchain.scripthash.get_balance"), 2);
        assert_eq!(srv.call_count("blockchain.transaction.get"), 0);
    }

    /// Item 1's core invariant: the page-aware production route
    /// ([`ElectrumTransport::txs_route`], reached via `get_text`) returns
    /// content BYTE-IDENTICAL to the OLD shape — fetch the address's ENTIRE
    /// lightweight order, materialize all of it, then run the same generic
    /// [`esplora_shape::paginate_txs`] the pre-fix code called directly —
    /// across a history with mempool entries, three txs sharing one block,
    /// and more than 50 confirmed txs, for both the plain `/txs` page and
    /// the `/txs/chain/:after` continuation.
    #[test]
    fn txs_route_page_aware_matches_old_full_fetch_shape() {
        let heights: Vec<i64> = (4..=63).collect(); // 60 confirmed at distinct heights
        let srv = MockElectrumServer::start(move |method, params| match method {
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 1_000, "hex": "00"})),
            "blockchain.scripthash.get_history" => {
                let mut entries = vec![
                    serde_json::json!({"tx_hash": "mem0", "height": 0}),
                    serde_json::json!({"tx_hash": "mem1", "height": -1}),
                    serde_json::json!({"tx_hash": "blk0", "height": 3}),
                    serde_json::json!({"tx_hash": "blk1", "height": 3}),
                    serde_json::json!({"tx_hash": "blk2", "height": 3}),
                ];
                entries.extend(heights.iter().map(|h| serde_json::json!({"tx_hash": format!("c{h}"), "height": h})));
                Ok(serde_json::json!(entries))
            }
            "blockchain.transaction.get" => {
                let arr = params.as_array().cloned().unwrap_or_default();
                let txid = arr.first().and_then(|v| v.as_str()).unwrap_or("").to_string();
                let confirmations: i64 = if txid.starts_with("blk") {
                    1_000 - 3 + 1
                } else if let Some(h) = txid.strip_prefix('c').and_then(|s| s.parse::<i64>().ok()) {
                    1_000 - h + 1
                } else {
                    0
                };
                Ok(verbose_tx(confirmations as u64, &test_addr(), 0.0001, "witness_v0_keyhash"))
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();

        // NEW page-aware production path, via the real `get_text` routes.
        let page1_json = t.get_text(&format!("/address/{}/txs", test_addr())).unwrap();
        let page1: Vec<serde_json::Value> = serde_json::from_str(&page1_json).unwrap();
        let last1 = page1.last().unwrap()["txid"].as_str().unwrap().to_string();
        let page2_json = t.get_text(&format!("/address/{}/txs/chain/{last1}", test_addr())).unwrap();
        let page2: Vec<serde_json::Value> = serde_json::from_str(&page2_json).unwrap();

        // OLD full-fetch shape, reconstructed independently: materialize
        // the WHOLE lightweight order (every txid, not just a page), then
        // paginate the fully-materialized list — exactly what the pre-fix
        // `address_history_json` + `paginate_txs` call used to do.
        let scripthash = scripthash_for_address(&test_addr()).unwrap();
        let order = t.address_order(&scripthash).unwrap();
        let tip = t.tip_height().unwrap();
        let full: Vec<serde_json::Value> =
            order.iter().map(|(txid, _)| t.esplora_tx_json(txid, tip).unwrap()).collect();
        let old_page1 = esplora_shape::paginate_txs(full.clone(), None, false);
        let old_page2 = esplora_shape::paginate_txs(full, Some(&last1), true);

        assert_eq!(page1, old_page1, "page 1 (plain /txs) diverged from the full-fetch shape");
        assert_eq!(page2, old_page2, "page 2 (/txs/chain) diverged from the full-fetch shape");
        assert!(!page1.is_empty() && !page2.is_empty(), "sanity: both pages must be non-trivial");
    }

    // ---- /tx/:id conversion (block_height, nulldata->op_return) -------

    #[test]
    fn tx_conversion_computes_block_height_and_maps_nulldata() {
        let srv = MockElectrumServer::start(|method, params| match method {
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 200, "hex": "00"})),
            "blockchain.transaction.get" => {
                let arr = params.as_array().cloned().unwrap_or_default();
                let verbose = arr.get(1).and_then(|v| v.as_bool()).unwrap_or(false);
                assert!(verbose);
                Ok(verbose_tx(11, &test_addr(), 0.00012345, "nulldata"))
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text("/tx/sometx").unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["status"]["confirmed"], true);
        // tip 200, confirmations 11 -> block_height = 200 - 11 + 1 = 190.
        assert_eq!(v["status"]["block_height"], 190);
        assert_eq!(v["vout"][0]["scriptpubkey_type"], "op_return");
        assert_eq!(v["vout"][0]["value"], 12_345);
    }

    #[test]
    fn tx_hex_route() {
        let srv = MockElectrumServer::start(|method, params| match method {
            "blockchain.transaction.get" => {
                let arr = params.as_array().cloned().unwrap_or_default();
                let verbose = arr.get(1).and_then(|v| v.as_bool()).unwrap_or(true);
                assert!(!verbose);
                Ok(serde_json::json!("deadbeef"))
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let hex_out = t.get_text("/tx/sometx/hex").unwrap();
        assert_eq!(hex_out, "deadbeef");
    }

    // ---- missing tx -> 404 -> TxLookupStatus::NotFound ----------------

    #[test]
    fn missing_tx_maps_to_404_and_not_found() {
        let srv = MockElectrumServer::start(|method, _params| match method {
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 500, "hex": "00"})),
            "blockchain.transaction.get" => Err((2, "No such mempool or blockchain transaction".to_string())),
            other => Err((99, format!("unexpected method {other}"))),
        });
        let transport = AnyTransport::Electrum(ElectrumTransport::new(&srv.url()).unwrap());
        let err = transport.get_text("/tx/missing").unwrap_err();
        match err {
            Error::Http(msg) => assert!(msg.starts_with("404"), "expected 404 prefix, got {msg}"),
            other => panic!("expected Error::Http, got {other:?}"),
        }

        let client = ChainClient::new(transport, notes_core::Network::Mainnet);
        assert_eq!(client.tx_lookup_status("missing"), TxLookupStatus::NotFound);
    }

    /// It was in a block, and is in none after a reorganisation.
    #[test]
    fn what_has_no_block_any_more_is_not_answered_from_the_cache() {
        let srv = MockElectrumServer::start(|method, _params| match method {
            "blockchain.headers.subscribe" => Ok(serde_json::json!({"height": 500, "hex": "00"})),
            "blockchain.transaction.get" => Err((2, "No such mempool or blockchain transaction".to_string())),
            other => Err((99, format!("unexpected method {other}"))),
        });
        let transport = ElectrumTransport::new(&srv.url()).unwrap();
        let id = "ab".repeat(32);
        let kept = serde_json::json!({"txid": id, "status": {"confirmed": true}, "vin": [], "vout": []});
        esplora_shape::tx_json_cache_maybe_insert((transport.node_key(), id.clone()), true, &kept);
        let client = ChainClient::new(AnyTransport::Electrum(transport), notes_core::Network::Mainnet);
        assert_eq!(client.tx_lookup_status(&id), TxLookupStatus::Found(true));
        assert_eq!(client.tx_places(&[[0xab; 32]]).unwrap(), [TxPlace::NotKnown]);
        assert_eq!(client.tx_lookup_status(&id), TxLookupStatus::NotFound);
    }

    // ---- broadcast success + reject -----------------------------------

    #[test]
    fn broadcast_success_and_reject() {
        let srv = MockElectrumServer::start(|method, params| match method {
            "blockchain.transaction.broadcast" => {
                let arr = params.as_array().cloned().unwrap_or_default();
                let hex = arr.first().and_then(|v| v.as_str()).unwrap_or("");
                if hex == "goodhex" {
                    Ok(serde_json::json!("txid123"))
                } else {
                    Err((1, "min relay fee not met".to_string()))
                }
            }
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let txid = t.post_text("/tx", "goodhex".to_string()).unwrap();
        assert_eq!(txid, "txid123");

        let err = t.post_text("/tx", "badhex".to_string()).unwrap_err();
        match err {
            Error::Http(msg) => assert!(msg.starts_with("400:"), "expected 400 prefix, got {msg}"),
            other => panic!("expected Error::Http, got {other:?}"),
        }
    }

    // ---- fee tiers ------------------------------------------------------

    #[test]
    fn fee_tiers_convert_units_and_floor_and_fallback() {
        let srv = MockElectrumServer::start(|method, params| match method {
            "blockchain.estimatefee" => {
                let blocks = params.as_array().and_then(|a| a.first()).and_then(|v| v.as_u64()).unwrap_or(0);
                match blocks {
                    1 => Ok(serde_json::json!(0.00002)),  // 2 sat/vB
                    3 => Ok(serde_json::json!(-1)),        // unavailable -> fallback
                    6 => Ok(serde_json::json!(0.00001)),  // 1 sat/vB
                    144 => Ok(serde_json::json!(-1)),      // unavailable -> fallback
                    _ => Err((1, "bad blocks".into())),
                }
            }
            "blockchain.relayfee" => Ok(serde_json::json!(0.00001)), // 1 sat/vB floor
            "mempool.get_fee_histogram" => Ok(serde_json::json!([])), // present, empty -> quiet
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text("/v1/fees/recommended").unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        // Loaded, quiet (0 vsize < BLOCK_VBYTES) mempool -> every tier
        // collapses to the floor (1).
        assert_eq!(v["fastestFee"], 1);
        assert_eq!(v["halfHourFee"], 1);
        assert_eq!(v["hourFee"], 1);
        assert_eq!(v["economyFee"], 1);
        assert_eq!(v["minimumFee"], 1);
    }

    #[test]
    fn fee_tiers_untouched_without_histogram() {
        let srv = MockElectrumServer::start(|method, params| match method {
            "blockchain.estimatefee" => {
                let blocks = params.as_array().and_then(|a| a.first()).and_then(|v| v.as_u64()).unwrap_or(0);
                match blocks {
                    1 => Ok(serde_json::json!(0.0005)),  // 50 sat/vB
                    3 => Ok(serde_json::json!(0.0004)),  // 40 sat/vB
                    6 => Ok(serde_json::json!(0.0003)),  // 30 sat/vB
                    144 => Ok(serde_json::json!(0.0002)), // 20 sat/vB
                    _ => Err((1, "bad blocks".into())),
                }
            }
            "blockchain.relayfee" => Ok(serde_json::json!(0.00001)),
            // Server errors on the histogram call -> no histogram at all.
            "mempool.get_fee_histogram" => Err((1, "not supported".into())),
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text("/v1/fees/recommended").unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["fastestFee"], 50);
        assert_eq!(v["halfHourFee"], 40);
        assert_eq!(v["hourFee"], 30);
        assert_eq!(v["economyFee"], 20);
    }

    #[test]
    fn fee_tiers_busy_mempool_leaves_estimates_alone() {
        let srv = MockElectrumServer::start(|method, params| match method {
            "blockchain.estimatefee" => {
                let blocks = params.as_array().and_then(|a| a.first()).and_then(|v| v.as_u64()).unwrap_or(0);
                match blocks {
                    1 => Ok(serde_json::json!(0.0005)),
                    3 => Ok(serde_json::json!(0.0004)),
                    6 => Ok(serde_json::json!(0.0003)),
                    144 => Ok(serde_json::json!(0.0002)),
                    _ => Err((1, "bad blocks".into())),
                }
            }
            "blockchain.relayfee" => Ok(serde_json::json!(0.00001)),
            // A big histogram (>= 1_000_000 vsize) means a busy mempool —
            // must not collapse the tiers.
            "mempool.get_fee_histogram" => Ok(serde_json::json!([[50, 2_000_000]])),
            other => Err((99, format!("unexpected method {other}"))),
        });
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let json = t.get_text("/v1/fees/recommended").unwrap();
        let v: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(v["fastestFee"], 50);
        assert_eq!(v["economyFee"], 20);
    }

    // ---- invalid address -> empty shapes, no network call -------------

    #[test]
    fn invalid_address_short_circuits_to_empty_shapes() {
        // Deliberately no server running at this port — a call here would
        // fail loudly, proving the invalid-address path never touches the
        // network at all.
        let t = ElectrumTransport::new("tcp://127.0.0.1:1").unwrap();
        let garbage = "not-a-real-address";

        let stats = t.get_text(&format!("/address/{garbage}")).unwrap();
        let v: serde_json::Value = serde_json::from_str(&stats).unwrap();
        assert_eq!(v["chain_stats"]["tx_count"], 0);

        assert_eq!(t.get_text(&format!("/address/{garbage}/utxo")).unwrap(), "[]");
        assert_eq!(t.get_text(&format!("/address/{garbage}/txs")).unwrap(), "[]");
        assert_eq!(t.get_text(&format!("/address/{garbage}/txs/chain/abc")).unwrap(), "[]");
    }

    // ---- construction / prefix parsing --------------------------------

    #[test]
    fn new_parses_tcp_host_port() {
        let t = ElectrumTransport::new("tcp://127.0.0.1:50001").unwrap();
        assert_eq!(t.host, "127.0.0.1");
        assert_eq!(t.port, 50_001);
    }

    #[test]
    fn new_rejects_missing_tcp_prefix() {
        assert!(ElectrumTransport::new("127.0.0.1:50001").is_err());
        assert!(ElectrumTransport::new("ssl://127.0.0.1:50002").is_err());
    }

    #[test]
    fn new_rejects_missing_port() {
        assert!(ElectrumTransport::new("tcp://127.0.0.1").is_err());
    }

    /// An error names the problem and quotes no part of the URL.
    #[test]
    fn url_errors_quote_no_part_of_the_url() {
        for (url, want) in [
            ("Qzq:Wxw", "electrum+ URL: only the tcp scheme is supported"),
            ("http://Qzq:Wxw", "electrum+ URL: only the tcp scheme is supported"),
            ("tcp://Wxw", "electrum+tcp URL missing a port"),
            ("tcp://:50001", "electrum+tcp URL missing a host"),
            ("tcp://[]:50001", "electrum+tcp URL missing a host"),
            ("tcp://Qzq:Wxw", "electrum+tcp URL: invalid port"),
            ("tcp://[::1]:Wxw", "electrum+tcp URL: invalid port"),
            ("tcp://Qzq:Wxw:50001", "electrum+tcp URL: invalid host"),
            ("tcp://Qzq:Wxw@h:50001", "electrum+tcp URL: invalid host"),
            ("tcp://Wxw@h:50001", "electrum+tcp URL: invalid host"),
        ] {
            let e = ElectrumTransport::new(url).expect_err(url);
            assert_eq!(e.to_string(), format!("http: {want}"), "{url}");
            assert!(super::super::is_node_address_error(&e.to_string()), "{url}");
            let debug = format!("{e:?}");
            assert!(!debug.contains("Qzq") && !debug.contains("Wxw"), "{debug}");
        }
        for (url, host) in [("tcp://::1:50001", "::1"), ("tcp://[::1]:50001", "::1"), ("tcp://fe80::1%en0:1", "fe80::1%en0")] {
            assert_eq!(ElectrumTransport::new(url).expect(url).host, host);
        }
    }

    /// In brackets or not, an IPv6 host resolves, and is one node.
    #[test]
    fn an_ipv6_host_resolves_in_brackets_or_not() {
        for url in ["tcp://[::1]:50001", "tcp://::1:50001"] {
            let t = ElectrumTransport::new(url).expect(url);
            assert_eq!(t.resolve().expect(url), "[::1]:50001".parse::<SocketAddr>().unwrap(), "{url}");
            assert_eq!(t.node_key(), "electrum://[::1]:50001", "{url}");
        }
        assert_eq!(ElectrumTransport::new("tcp://127.0.0.1:1").unwrap().node_key(), "electrum://127.0.0.1:1");
    }

    #[test]
    fn scripthash_is_reversed_sha256_hex() {
        let sh = scripthash_for_address(&test_addr()).expect("valid address");
        assert_eq!(sh.len(), 64);
        assert!(sh.chars().all(|c| c.is_ascii_hexdigit()));
        // A different address must hash differently.
        let sh2 = scripthash_for_address(&test_addr2()).expect("valid address");
        assert_ne!(sh, sh2);
    }

    // ---- many paths at once --------------------------------------------

    /// A made-up address for each number.
    fn addr_no(n: u8) -> String {
        notes_core::address::p2wpkh_address(notes_core::Network::Mainnet, &[n; 20])
    }

    fn stats_paths(numbers: std::ops::Range<u8>) -> Vec<String> {
        numbers.map(|n| format!("/address/{}", addr_no(n))).collect()
    }

    fn hex_path(n: u8) -> String {
        format!("/tx/{}/hex", hex::encode([n; 32]))
    }

    /// Answers that differ for every address and transaction. Address 3 was never
    /// used, 4 has a waiting spend, 5 gets an error; transaction 9 is not there.
    fn made_up(method: &str, params: &serde_json::Value) -> Result<serde_json::Value, (i64, String)> {
        let asked = params[0].as_str().unwrap();
        let is = |n: u8| scripthash_for_address(&addr_no(n)).unwrap() == asked;
        let own = asked.get(..6).and_then(|hex| i64::from_str_radix(hex, 16).ok()).unwrap_or(0);
        match method {
            "blockchain.scripthash.get_history" if is(5) => Err((-32600, "history too large".into())),
            "blockchain.scripthash.get_history" if is(3) => Ok(serde_json::json!([])),
            "blockchain.scripthash.get_history" => Ok(serde_json::json!([
                {"tx_hash": "aa", "height": 100}, {"tx_hash": "bb", "height": own % 2},
            ])),
            "blockchain.scripthash.get_balance" if is(4) => Ok(serde_json::json!({"confirmed": own, "unconfirmed": -own})),
            "blockchain.scripthash.get_balance" => Ok(serde_json::json!({"confirmed": own, "unconfirmed": 0})),
            "blockchain.transaction.get" if asked == hex::encode([9; 32]) => Err((2, "No such transaction".into())),
            "blockchain.transaction.get" => Ok(serde_json::json!(format!("beef{asked}"))),
            other => Err((99, format!("unexpected method {other}"))),
        }
    }

    /// A server for one connection: reads `lines` requests before it answers any,
    /// lets `change` rearrange the answers, sends them and hangs up.
    fn one_group(lines: usize, change: impl FnOnce(&mut Vec<serde_json::Value>) + Send + 'static) -> ElectrumTransport {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("tcp://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut answers = Vec::new();
            for _ in 0..lines {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                answers.push(match made_up(req["method"].as_str().unwrap(), &req["params"]) {
                    Ok(result) => serde_json::json!({"id": req["id"], "result": result}),
                    Err((code, message)) => serde_json::json!({"id": req["id"], "error": {"code": code, "message": message}}),
                });
            }
            change(&mut answers);
            let text: String = answers.iter().map(|a| format!("{a}\n")).collect();
            reader.into_inner().write_all(text.as_bytes()).unwrap();
        });
        ElectrumTransport::new(&url).unwrap()
    }

    /// Each path asked alone, for comparison.
    fn alone(paths: &[String]) -> Vec<Result<String, Error>> {
        let srv = MockElectrumServer::start(made_up);
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        paths.iter().map(|p| t.get_text(p)).collect()
    }

    #[test]
    fn a_list_gives_the_texts_of_the_single_form_in_the_order_asked() {
        let mut paths = stats_paths(1..5);
        paths.push("/address/not-an-address".into());
        paths.push(hex_path(1));
        paths.push(format!("/address/{}/utxo", "not-an-address"));
        paths.push(hex_path(2));
        paths.push("/tx/no-id/hex".into());
        let srv = MockElectrumServer::start(made_up);
        let t = ElectrumTransport::new(&srv.url()).unwrap();
        let texts = t.get_texts(&paths).unwrap();
        assert_eq!(texts, alone(&paths).into_iter().map(Result::unwrap).collect::<Vec<_>>());
        assert_eq!(texts.iter().collect::<std::collections::HashSet<_>>().len(), paths.len(), "made up to differ");
        assert_eq!(t.request_count(), 9, "each path counts, not each group");
        assert_eq!(*srv.connections.lock().unwrap(), [8, 1, 1, 1]);
        assert_eq!(t.get_texts(&[]), Ok(vec![]));
    }

    #[test]
    fn a_list_has_the_errors_of_the_single_form() {
        for (bad, start) in [(stats_paths(5..6).remove(0), "electrum [-32600]"), (hex_path(9), "404: no such")] {
            let srv = MockElectrumServer::start(made_up);
            let t = ElectrumTransport::new(&srv.url()).unwrap();
            let error = t.get_texts(&[hex_path(1), bad.clone(), hex_path(2)]).unwrap_err();
            assert_eq!(Err(error.clone()), alone(&[bad])[0]);
            assert!(matches!(&error, Error::Http(m) if m.starts_with(start)), "{error}");
        }
    }

    #[test]
    fn answers_in_any_order_land_at_their_own_path() {
        let mut paths = stats_paths(1..5);
        paths.extend([hex_path(1), hex_path(2)]);
        let notification = serde_json::json!({"method": "blockchain.headers.subscribe", "params": [{"height": 1}]});
        let t = one_group(10, move |answers| {
            answers.reverse();
            answers.insert(3, notification.clone());
            answers.insert(0, notification);
        });
        let expected: Vec<_> = alone(&paths).into_iter().map(Result::unwrap).collect();
        assert_eq!(t.get_texts(&paths).unwrap(), expected);
    }

    #[test]
    fn a_missing_wrong_or_repeated_answer_fails_the_whole_list() {
        type Change = fn(&mut Vec<serde_json::Value>);
        let changes: [(&str, Change); 6] = [
            ("closed", |a| drop(a.pop())),
            ("closed", |a| drop(a.remove(0))),
            ("no open request", |a| a[2]["id"] = 999_999.into()),
            ("no open request", |a| a[2]["id"] = serde_json::Value::Null),
            ("no open request", |a| a[2] = a[1].clone()),
            ("no open request", |a| a.insert(2, a[1].clone())),
        ];
        for (at, (what, change)) in changes.into_iter().enumerate() {
            let failed = one_group(8, change).get_texts(&stats_paths(1..5));
            assert!(matches!(&failed, Err(Error::Transport(m)) if m.contains(what)), "case {at}: {failed:?}");
        }
    }

    /// Through the client and [`AnyTransport`], as the app asks.
    #[test]
    fn a_hundred_and_twenty_addresses_take_twelve_connections() {
        let srv = MockElectrumServer::start(made_up);
        let client = ChainClient::new(
            AnyTransport::new(&format!("electrum+{}", srv.url()), None).unwrap(),
            notes_core::Network::Mainnet,
        );
        let names: Vec<String> = (10..130).map(addr_no).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let stats = client.address_stats_many(&names).unwrap();
        assert_eq!(*srv.connections.lock().unwrap(), [20; 12]);
        assert_eq!(client.transport.request_count(), 120);
        for at in [0, 9, 10, 119] {
            assert_eq!(stats[at], client.address_stats(names[at]).unwrap());
        }
        srv.connections.lock().unwrap().clear();
        let ids: Vec<String> = (10..70).map(|n| hex::encode([n; 32])).collect();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let raw = client.fetch_tx_hex_many(&ids).unwrap();
        assert_eq!(*srv.connections.lock().unwrap(), [20; 3]);
        assert!(raw.iter().zip(&ids).all(|(raw, id)| *raw == format!("beef{id}")));
    }

    /// What `call_together` says of its size, for the longest address and ids.
    #[test]
    fn a_full_group_is_below_10_kb() {
        let t = ElectrumTransport::new("tcp://127.0.0.1:1").unwrap();
        t.next_id.store(u64::MAX - 100, Ordering::Relaxed);
        let hash = "f".repeat(64);
        for (method, params) in [
            ("blockchain.scripthash.get_history", serde_json::json!([hash])),
            ("blockchain.scripthash.get_balance", serde_json::json!([hash])),
            ("blockchain.transaction.get", serde_json::json!([hash, false])),
        ] {
            assert!(t.request_line(method, params).1.len() * MOST_LINES < 4_000);
        }
        assert!(Question::of(&format!("/tx/{}/hex", "f".repeat(65))).is_none());
    }

    /// The published example account of BIP-84, with the version bytes of an xpub.
    fn example_account() -> bitcoin::bip32::Xpub {
        let account = "zpub6rFR7y4Q2AijBEqTUquhVz398htDFrtymD9xYYfG1m4wAcvPhXNfE3EfH1r1ADqtfSdVCToUG868RvUUkgDKf31mGDtKsAYz2oz2AGutZYs";
        let mut bytes = bitcoin::base58::decode_check(account).unwrap();
        bytes[..4].copy_from_slice(&[0x04, 0x88, 0xb2, 0x1e]);
        bitcoin::bip32::Xpub::from_str(&bitcoin::base58::encode_check(&bytes)).unwrap()
    }

    #[test]
    fn an_error_for_one_address_fails_a_notebook_scan_and_keeps_nothing() {
        use crate::notebook_account::{AddressBook, Notebook, CHANGE, RECEIVE};
        use crate::notebook_scan::{scan_notebook, Reach};
        let notebook = Notebook::from_account_xpub(&example_account(), None, notes_core::Network::Mainnet).unwrap();
        let hash = |chain, index| scripthash_for_address(&notebook.address(chain, index).unwrap().address).unwrap();
        for (bad, fails) in [(hash(CHANGE, 19), true), (hash(RECEIVE, 1_000), false)] {
            let srv = MockElectrumServer::start(move |method, params| match method {
                "blockchain.scripthash.get_history" if params[0] == bad.as_str() => Err((1, "busy".into())),
                "blockchain.scripthash.get_history" => Ok(serde_json::json!([])),
                _ => Ok(serde_json::json!({"confirmed": 0, "unconfirmed": 0})),
            });
            let transport = AnyTransport::Electrum(ElectrumTransport::new(&srv.url()).unwrap());
            let client = ChainClient::new(transport, notes_core::Network::Mainnet);
            let mut book = AddressBook::new(&notebook).unwrap();
            let saved = book.clone();
            let scan = scan_notebook(&client, &notebook, &mut book, None, Reach::Everything);
            assert_eq!(scan.is_err(), fails);
            assert_eq!(book, saved);
            assert_eq!(*srv.connections.lock().unwrap(), [20; 4]);
        }
    }

    /// A server that answers `method` with `answer` in place of its result, or
    /// with no result at all, and everything else as [`made_up`].
    fn odd_server(method: &'static str, answer: Option<serde_json::Value>) -> ElectrumTransport {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("tcp://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut writer = stream.unwrap();
                for line in BufReader::new(writer.try_clone().unwrap()).lines().map_while(Result::ok) {
                    let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                    let mut reply = serde_json::json!({"id": req["id"]});
                    if req["method"] != method {
                        reply["result"] = match req["method"].as_str().unwrap() {
                            "blockchain.headers.subscribe" => serde_json::json!({"height": 200}),
                            other => made_up(other, &req["params"]).unwrap(),
                        };
                    } else if let Some(answer) = &answer {
                        reply["result"] = answer.clone();
                    }
                    if writer.write_all(format!("{reply}\n").as_bytes()).is_err() {
                        break;
                    }
                }
            }
        });
        ElectrumTransport::new(&url).unwrap()
    }

    #[test]
    fn an_answer_without_its_result_is_an_error_and_not_an_empty_address() {
        use serde_json::json;
        let (history, balance) = ("blockchain.scripthash.get_history", "blockchain.scripthash.get_balance");
        let (coins, tx) = ("blockchain.scripthash.listunspent", "blockchain.transaction.get");
        let address = format!("/address/{}", addr_no(1));
        let list = format!("{address}/txs");
        let next = format!("{address}/txs/chain/aa");
        let utxo = format!("{address}/utxo");
        let one_tx = format!("/tx/{}", hex::encode([1; 32]));
        let not_results = [None, Some(json!(null)), Some(json!({})), Some(json!(7))];
        let mut cases = Vec::new();
        for answer in not_results {
            cases.extend([&address, &list, &next].map(|path| (history, answer.clone(), path.clone())));
            cases.push((balance, answer.clone(), address.clone()));
            cases.push((coins, answer.clone(), utxo.clone()));
            cases.push((tx, answer.clone(), hex_path(1)));
            if answer != Some(json!({})) {
                cases.push((tx, answer, one_tx.clone()));
            }
        }
        for entry in [json!({"height": 1}), json!({"tx_hash": "aa"}), json!({"tx_hash": 1, "height": 1}), json!({"tx_hash": "aa", "height": "1"})] {
            let answer = Some(json!([{"tx_hash": "bb", "height": 1}, entry]));
            cases.extend([&address, &list, &next].map(|path| (history, answer.clone(), path.clone())));
        }
        for half in [json!({"confirmed": 1}), json!({"unconfirmed": 1}), json!({"confirmed": "1", "unconfirmed": 0})] {
            cases.push((balance, Some(half), address.clone()));
        }
        for gone in ["tx_hash", "tx_pos", "value", "height"] {
            let mut coin = json!({"tx_hash": "aa", "tx_pos": 0, "value": 5, "height": 0});
            coin.as_object_mut().unwrap().remove(gone);
            cases.push((coins, Some(json!([coin])), utxo.clone()));
        }
        for (method, answer, path) in cases {
            let t = odd_server(method, answer.clone());
            let expected = Error::Json(format!("electrum: an answer without its result ({method})"));
            assert_eq!(t.get_text(&path), Err(expected.clone()), "{path} {answer:?}");
            assert_eq!(t.get_texts(std::slice::from_ref(&path)), Err(expected), "list: {path} {answer:?}");
        }
    }

    #[test]
    fn a_restore_from_a_server_without_results_fails_and_is_no_empty_notebook() {
        use crate::notebook_account::{AddressBook, Notebook};
        use crate::notebook_scan::{scan_notebook, Reach};
        let notebook = Notebook::from_account_xpub(&example_account(), None, notes_core::Network::Mainnet).unwrap();
        for method in ["blockchain.scripthash.get_history", "blockchain.scripthash.get_balance"] {
            for answer in [None, Some(serde_json::Value::Null)] {
                let client = ChainClient::new(odd_server(method, answer), notes_core::Network::Mainnet);
                let mut book = AddressBook::new(&notebook).unwrap();
                let scan = scan_notebook(&client, &notebook, &mut book, None, Reach::Everything);
                assert!(matches!(&scan, Err(Error::Json(m)) if m.contains(method)), "{method}");
            }
        }
    }

    /// What a [`slow_server`] does with a connection.
    #[derive(Clone, Copy, PartialEq)]
    enum Slow {
        /// Answers a question asked alone at once, and of a group only the first
        /// line before the client gives up.
        Groups,
        /// Never answers.
        Dead,
        /// Hangs up without an answer.
        Closes,
    }

    /// A server that is too slow, and for each connection whether it was a group.
    fn slow_server(slow: Slow) -> (ElectrumTransport, std::sync::Arc<Mutex<Vec<bool>>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("tcp://{}", listener.local_addr().unwrap());
        let groups = std::sync::Arc::new(Mutex::new(Vec::new()));
        let seen = groups.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut writer = stream.unwrap();
                let mut reader = BufReader::new(writer.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                // The client writes a group at once.
                seen.lock().unwrap().push(!reader.buffer().is_empty());
                if slow == Slow::Closes {
                    // Read what is left, so that the client sees an end and no reset.
                    let _ = writer.shutdown(std::net::Shutdown::Write);
                } else if slow == Slow::Groups {
                    let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                    let result = made_up(req["method"].as_str().unwrap(), &req["params"]).unwrap();
                    writeln!(writer, "{}", serde_json::json!({"id": req["id"], "result": result})).unwrap();
                }
                // Until the client gives up.
                let _ = std::io::copy(&mut reader, &mut std::io::sink());
            }
        });
        let mut t = ElectrumTransport::new(&url).unwrap();
        t.rw_timeout = Duration::from_millis(500);
        (t, groups)
    }

    #[test]
    fn a_list_goes_on_one_by_one_after_a_group_that_came_too_late() {
        // 30 addresses would be two groups, and the last two paths one more.
        let mut paths = stats_paths(10..40);
        paths.push("/address/not-an-address".into());
        paths.extend([hex_path(1), hex_path(2)]);
        let (t, groups) = slow_server(Slow::Groups);
        let expected: Vec<_> = alone(&paths).into_iter().map(Result::unwrap).collect();
        assert_eq!(t.get_texts(&paths).unwrap(), expected);
        let groups = groups.lock().unwrap();
        assert!(groups[0] && groups[1..].iter().all(|group| !group), "one group, then none: {groups:?}");
        assert_eq!(groups.len(), 1 + 30 * 2 + 2);
        assert_eq!(t.request_count(), 33 + 10, "each path, and those of the group again");
    }

    #[test]
    fn a_dead_server_fails_after_one_group_and_one_question() {
        let (t, groups) = slow_server(Slow::Dead);
        let failed = t.get_texts(&stats_paths(10..40));
        assert!(matches!(&failed, Err(Error::Transport(m)) if m.contains("electrum read")), "{failed:?}");
        assert_eq!(*groups.lock().unwrap(), [true, false]);
        assert_eq!(t.request_count(), 10 + 1);
    }

    #[test]
    fn a_connection_closed_in_a_group_is_an_error_and_nothing_is_asked_again() {
        let (t, groups) = slow_server(Slow::Closes);
        let failed = t.get_texts(&stats_paths(10..40));
        assert!(matches!(&failed, Err(Error::Transport(m)) if m.contains("closed")), "{failed:?}");
        assert_eq!(*groups.lock().unwrap(), [true]);
    }

    // ---- who spent a coin, and the place of a transaction ----

    use super::super::places::tests::{block_of, made, script, strangers, Made};
    use notes_core::Network;
    use serde_json::json;

    /// What a made-up server has: transactions with their heights (0: waiting), each in
    /// the history of the scripts named with it, and the outputs it lists as unspent.
    #[derive(Clone, Default)]
    struct Indexed {
        txs: Vec<(Made, i64)>,
        histories: HashMap<String, Vec<(String, i64)>>,
        unspent: Vec<(String, String, u32)>,
        errors: Vec<&'static str>,
        tip: i64,
    }

    impl Indexed {
        fn add(&mut self, tx: &Made, height: i64, scripts: &[&[u8]]) {
            self.txs.push((tx.clone(), height));
            for script in scripts {
                self.histories.entry(scripthash(script)).or_default().push((tx.id.clone(), height));
            }
        }
        fn unspent(&mut self, script: &[u8], tx: &Made, vout: u32) {
            self.unspent.push((scripthash(script), tx.id.clone(), vout));
        }
        /// The block at this height: header and proofs, in the order of `txs`.
        fn block(&self, height: i64) -> (Vec<u8>, Vec<(String, serde_json::Value)>) {
            let txs: Vec<Made> = self.txs.iter().filter(|(_, h)| *h == height).map(|(t, _)| t.clone()).collect();
            let (header, proofs) = block_of(&txs, height as u32);
            (header, txs.into_iter().map(|t| t.id).zip(proofs).collect())
        }
        fn answer(&self, method: &str, params: &serde_json::Value) -> Result<serde_json::Value, (i64, String)> {
            if self.errors.contains(&method) {
                return Err((1, "no".into()));
            }
            let asked = params[0].as_str().unwrap_or("");
            match method {
                "blockchain.transaction.get" => {
                    let found = self.txs.iter().find(|(t, _)| t.id == asked);
                    let (tx, height) = found.ok_or((2, "No such mempool or blockchain transaction".into()))?;
                    if params[1] == false {
                        return Ok(json!(tx.hex));
                    }
                    if *height <= 0 {
                        return Ok(json!({"hex": tx.hex}));
                    }
                    let block = txid_hex(&places::header_hash(&self.block(*height).0));
                    Ok(json!({"hex": tx.hex, "blockhash": block, "confirmations": self.tip - height + 1}))
                }
                "blockchain.scripthash.get_history" => {
                    let list = self.histories.get(asked).cloned().unwrap_or_default();
                    Ok(list.into_iter().map(|(id, h)| json!({"tx_hash": id, "height": h})).collect())
                }
                "blockchain.scripthash.listunspent" => {
                    let mine = self.unspent.iter().filter(|(script, ..)| script == asked);
                    Ok(mine.map(|(_, id, vout)| json!({"tx_hash": id, "tx_pos": vout, "height": 1, "value": 1000})).collect())
                }
                "blockchain.headers.subscribe" => Ok(json!({"height": self.tip, "hex": ""})),
                "blockchain.block.header" => Ok(json!(hex::encode(self.block(params[0].as_i64().unwrap()).0))),
                "blockchain.transaction.get_merkle" => {
                    let proofs = self.block(params[1].as_i64().unwrap()).1;
                    Ok(proofs.into_iter().find(|(id, _)| id == asked).ok_or((1, "not in the block".to_string()))?.1)
                }
                other => panic!("not expected: {other}"),
            }
        }
        fn serve(self) -> (ChainClient<AnyTransport>, MockElectrumServer) {
            let server = MockElectrumServer::start(move |method, params| self.answer(method, params));
            let transport = AnyTransport::new(&format!("electrum+{}", server.url()), None).unwrap();
            (ChainClient::new(transport, Network::Regtest), server)
        }
    }

    /// A transaction with two coins, and one that spends the second.
    fn two_coins() -> (Made, Made, Indexed) {
        let coins = made(&strangers(1)[0].coin(0), &[&script(1), &script(2)]);
        let spender = made(&coins.coin(1), &[&script(3)]);
        let mut chain = Indexed { tip: 50, ..Indexed::default() };
        chain.add(&coins, 10, &[&script(1), &script(2)]);
        chain.unspent(&script(1), &coins, 0);
        (coins, spender, chain)
    }

    fn named(tx: &Made) -> Spender {
        Spender::Transaction { txid: tx.txid, raw: tx.raw() }
    }

    #[test]
    fn who_spent_a_coin_comes_from_the_history_of_its_script() {
        for height in [0, -1, 10, 12] {
            let (coins, spender, mut chain) = two_coins();
            // Other payments to the script come first.
            for other in &strangers(30)[1..] {
                chain.add(other, 11, &[&script(2)]);
            }
            chain.add(&spender, height, &[&script(2), &script(3)]);
            let (client, server) = chain.serve();
            let lacking = strangers(40).remove(39);
            let asked = [coins.coin(1), coins.coin(0), lacking.coin(0), coins.coin(2)];
            let found = client.who_spent(&asked).unwrap();
            assert_eq!(found, [named(&spender), Spender::Nobody, Spender::NotKnown, Spender::NotKnown]);
            // The coins, their scripts, and two groups of candidates.
            assert_eq!(server.connections.lock().unwrap().len(), 4);
            assert_eq!(client.who_spent(&[]).unwrap(), []);
            // A second coin of the script asks for no transaction again.
            server.connections.lock().unwrap().clear();
            assert_eq!(client.who_spent(&[coins.coin(1), coins.coin(1)]).unwrap(), [named(&spender), named(&spender)]);
            assert_eq!(server.connections.lock().unwrap().len(), 4);
        }
    }

    #[test]
    fn electrum_never_says_nobody_when_it_could_not_tell() {
        // Neither listed as unspent, nor is there a spender.
        let (coins, spender, chain) = two_coins();
        assert_eq!(chain.serve().0.who_spent(&[coins.coin(1)]).unwrap(), [Spender::NotKnown]);
        for refused in ["blockchain.scripthash.get_history", "blockchain.scripthash.listunspent"] {
            let (_, _, mut chain) = two_coins();
            chain.errors.push(refused);
            assert_eq!(chain.serve().0.who_spent(&[coins.coin(1)]).unwrap(), [Spender::NotKnown], "{refused}");
        }
        // The other output of the same script is the one that is unspent.
        let (_, _, mut chain) = two_coins();
        chain.unspent(&script(2), &coins, 0);
        chain.unspent(&script(2), &spender, 1);
        assert_eq!(chain.serve().0.who_spent(&[coins.coin(1)]).unwrap(), [Spender::NotKnown]);
        // More transactions than are looked at, the spender the last one.
        for (others, expected) in [(199, named(&spender)), (200, Spender::NotKnown)] {
            let (_, _, mut chain) = two_coins();
            for other in &strangers(others + 1)[1..] {
                chain.add(other, 11, &[&script(2)]);
            }
            chain.add(&spender, 12, &[&script(2)]);
            assert_eq!(chain.serve().0.who_spent(&[coins.coin(1)]).unwrap(), [expected]);
        }
    }

    #[test]
    fn a_malformed_or_wrong_electrum_answer_about_a_spender_is_an_error() {
        let (coins, spender, chain) = two_coins();
        let ask = |method: &'static str, answer: serde_json::Value| {
            let mut chain = chain.clone();
            chain.add(&spender, 12, &[&script(2)]);
            let server = MockElectrumServer::start(move |m, p| if m == method { Ok(answer.clone()) } else { chain.answer(m, p) });
            let transport = AnyTransport::new(&format!("electrum+{}", server.url()), None).unwrap();
            ChainClient::new(transport, Network::Regtest).who_spent(&[coins.coin(1)])
        };
        for answer in [json!(null), json!({}), json!([{}]), json!([{"tx_hash": coins.id}])] {
            for method in ["blockchain.scripthash.listunspent", "blockchain.scripthash.get_history"] {
                assert!(matches!(ask(method, answer.clone()), Err(Error::Json(_))), "{method} {answer}");
            }
        }
        // Other bytes than those of the id, for the coin and for a candidate.
        assert!(ask("blockchain.transaction.get", json!(spender.hex)).is_err());
        assert!(ask("blockchain.transaction.get", json!(coins.hex)).is_err());
        assert!(ask("blockchain.transaction.get", json!(null)).is_err());
        let dead = AnyTransport::new("electrum+tcp://127.0.0.1:1", None).unwrap();
        let dead = ChainClient::new(dead, Network::Regtest).who_spent(&[coins.coin(1)]);
        assert!(matches!(dead, Err(Error::Transport(_))));
    }

    #[test]
    fn electrum_gives_the_block_and_the_position() {
        let mut chain = Indexed { tip: 50, ..Indexed::default() };
        let txs = strangers(7);
        for tx in &txs[..5] {
            chain.add(tx, 20, &[]);
        }
        chain.add(&txs[5], 0, &[]);
        let hash = places::header_hash(&chain.block(20).0);
        let ids: Vec<Txid> = txs.iter().map(|t| t.txid).collect();
        let at = |position| TxPlace::InBlock(BlockPlace { height: 20, hash, position });
        let mut expected: Vec<TxPlace> = (0..5).map(|n| at(Some(n))).collect();
        expected.extend([TxPlace::Waiting, TxPlace::NotKnown]);
        let (client, server) = chain.clone().serve();
        assert_eq!(client.tx_places(&ids).unwrap(), expected);
        // The transactions, the tip, and one group of headers and proofs.
        assert_eq!(server.connections.lock().unwrap().len(), 3);
        // A server without proofs.
        chain.errors.push("blockchain.transaction.get_merkle");
        assert_eq!(chain.serve().0.tx_places(&ids[..1]).unwrap(), [at(None)]);
    }

    #[test]
    fn a_block_that_arrives_between_two_answers_is_asked_about_again() {
        let mut chain = Indexed { tip: 50, ..Indexed::default() };
        let tx = strangers(1).remove(0);
        chain.add(&tx, 20, &[]);
        let hash = places::header_hash(&chain.block(20).0);
        for (wrong_tips, ends_well) in [(1, true), (2, false)] {
            let chain = chain.clone();
            let tips = std::sync::atomic::AtomicU32::new(0);
            let server = MockElectrumServer::start(move |method, params| {
                if method == "blockchain.headers.subscribe" && tips.fetch_add(1, Ordering::Relaxed) < wrong_tips {
                    return Ok(json!({"height": 51}));
                }
                match (method, params[0].as_i64()) {
                    ("blockchain.block.header", Some(21)) => Ok(json!("00".repeat(80))),
                    ("blockchain.transaction.get_merkle", _) if params[1] == 21 => Err((1, "not in the block".into())),
                    _ => chain.answer(method, params),
                }
            });
            let client = ChainClient::new(ElectrumTransport::new(&server.url()).unwrap(), Network::Regtest);
            let found = client.tx_places(&[tx.txid]);
            if ends_well {
                assert_eq!(found.unwrap(), [TxPlace::InBlock(BlockPlace { height: 20, hash, position: Some(0) })]);
            } else {
                assert!(matches!(found, Err(Error::Json(_))));
            }
        }
    }

    #[test]
    fn a_place_whose_proof_or_transaction_is_another_one_is_an_error() {
        let mut chain = Indexed { tip: 50, ..Indexed::default() };
        let txs = strangers(3);
        for tx in &txs {
            chain.add(tx, 20, &[]);
        }
        let wrong_proof = chain.block(20).1[1].1.clone();
        let wrong_tx = json!({"hex": txs[1].hex, "confirmations": 31});
        let odd = [
            ("blockchain.transaction.get_merkle", wrong_proof),
            ("blockchain.transaction.get_merkle", json!({})),
            ("blockchain.transaction.get", wrong_tx),
            ("blockchain.transaction.get", json!(null)),
            ("blockchain.headers.subscribe", json!({})),
        ];
        for (method, answer) in odd {
            let chain = chain.clone();
            let shown = format!("{method} {answer}");
            let server = MockElectrumServer::start(move |m, p| if m == method { Ok(answer.clone()) } else { chain.answer(m, p) });
            let client = ChainClient::new(ElectrumTransport::new(&server.url()).unwrap(), Network::Regtest);
            assert!(client.tx_places(&[txs[0].txid]).is_err(), "{shown}");
        }
    }
}
