//! The Graffito state machine: `State`, its handlers, the action dispatch
//! and the worker-result queue. Toolkit-free: it builds `Views` and
//! `Effect`s and asks the platform for things through [`crate::app::Host`]; a
//! front end (the Slint app today, the native bridge next) mirrors the views
//! and performs the effects. Moved here verbatim from the Slint app crate.

pub mod boot;
pub mod dispatch;
pub mod driver;
pub mod pending;
pub mod screens;
pub mod util;

pub use graffito_platform::keychain;

/// For integration tests that drive a real app or write the keychain: force
/// and check the in-memory backend first (see
/// `tests/keychain_tests_force_memory.rs`). `force_memory_keychain` refuses
/// to run in a build without test hooks, and in such a build (release,
/// without `ui-test-hooks`) this module does not exist at all, so a test that
/// needs it fails to compile instead of reaching the real keychain.
#[cfg(any(debug_assertions, feature = "ui-test-hooks"))]
#[doc(hidden)]
pub mod test_keychain {
    pub use graffito_platform::{force_memory_keychain, memory_keychain_forced, real_keychain_calls};
}
use crate::qr;


/// Whether the test-only environment switches that touch secrets are
/// honoured: debug builds, or a build with the `ui-test-hooks` feature
/// (UI automation only, never a store build). In a release build APP_KEY,
/// GRAFFITO_KEYCHAIN_MEMORY, APP_TEST_SHOW_WORDS and CN_PREVIEW are ignored, so
/// whoever can set the app's environment can't swap in a different key,
/// divert key storage to memory, or print the recovery words.
pub fn test_hooks_enabled() -> bool {
    graffito_platform::test_hooks_enabled()
}

/// APP_KEY (key material for automation and dev), only when
/// [`test_hooks_enabled`].
pub fn app_key_env() -> Option<String> {
    if test_hooks_enabled() {
        std::env::var("APP_KEY").ok()
    } else {
        None
    }
}

/// CN_PREVIEW (design-preview harness: boot into a fixture screen), only
/// when [`test_hooks_enabled`].
pub fn preview_env() -> Option<String> {
    if test_hooks_enabled() {
        std::env::var("CN_PREVIEW").ok()
    } else {
        None
    }
}

pub use pending::*;
pub use screens::*;
pub use util::*;

use crate::Route;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use app_core::bitcoin;
use app_core::chain::{
    explorer_presets, explorer_tx_url, node_backend_label, node_presets,
    scan_change_chain, scan_change_chain_watch, AddrStats, AnyTransport, ChainClient, ChangeCoin,
    NodeStatus, Transport, TxLookupStatus,
};
use app_core::compose::ComposeRequest;
use app_core::funding::{FundingSource, FundingUtxo, FundingWallet};
use app_core::identity::{
    active_notebook_spks, generate_mnemonic, generate_mnemonic_with_salt, index_fp8,
    parse_key_material, realize, realize_change, AppIdentity,
};
use app_core::notebooks::{NotebookIndex, SpendingAddr};
use app_core::psbt_build::{
    build_funded_sweep_psbt, build_funding_psbt, build_watch_bump_psbt, build_watch_note_psbt_multi,
    build_watch_spend_psbt, predict_keyspend_vsize, sign_own_taproot_inputs, BuiltPsbt,
    FundingPlan, NoteParams, WatchCoin,
};
use app_core::psbt_finalize::{
    finalize_extract, parse_psbt, summarize, validate_signed, OutputRole, SummaryContext,
};
use app_core::notes_core::address::{p2tr_script_pubkey, Recipient};
use app_core::notes_core::bundle::{estimate_note_cost, FeeRates};
use app_core::notes_core::Network;
use app_core::store::{NoteStatus, Store, DEFAULT_CHUNK};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use zeroize::{Zeroize, Zeroizing};
use crate::Host;

pub const KEYCHAIN_ACCOUNT: &str = "identity-key";
/// An externally imported ML-KEM secret key (Settings → Quantum keys →
/// "Import a key"), Keychain-stored exactly like `KEYCHAIN_ACCOUNT` (crash-
/// safe two-phase write, local-only — never synced) but under its own
/// account: one slot, overwriting replaces whatever was there.
pub const PQ_IMPORTED_ACCOUNT: &str = "pq-imported";

/// Opened by Settings → About & help → "Source code".
pub const SOURCE_URL: &str = "https://github.com/ByteApps/graffito";
/// Minimum (and default) sats sent to a directed-note recipient.
pub const DUST_SATS: u64 = app_core::notes_core::DUST_LIMIT;

/// Settings → "Compose defaults" (plans/PLAN-graffito-compose-simplify.md): the
/// policy every fresh compose session starts from — set once in Settings,
/// shown on Compose as small indicators, and never itself changed by a
/// per-note sheet (a sheet only OVERRIDES the current note; see
/// `State::compose_overrides` and `State::apply_compose_defaults`).
/// Persisted under the `"compose"` key in config.json. No serde derive here
/// (this crate has no direct `serde` dependency, only `serde_json` — every
/// other config.json field in this file is hand-parsed the same way, see
/// `boot.rs`): [`ComposeDefaults::from_json`]/[`ComposeDefaults::to_json`]
/// read/write each field individually, missing-key-per-field so an old
/// config (or the whole "compose" section missing, pre-2026-09-07) loads
/// every field at its documented default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComposeDefaults {
    /// New notes default to Private (true) or Public (false).
    pub visibility_private: bool,
    /// 0=economy, 1=normal, 2=fast, 3=custom (see `fee_rate` below).
    pub fee_tier: i32,
    /// Only consulted when `fee_tier == 3`; a live network rate is used for
    /// tiers 0-2 (same as today), so this stays whatever the user last
    /// typed into a Custom rate box.
    pub fee_rate: String,
    /// Sats gifted to each directed-note recipient. Hard-gated at the
    /// 330-sat taproot dust limit — never persisted below it (see
    /// `on_set_compose_default_gift`).
    pub gift_sats: u64,
    /// "notebook" | "spending" | "ask" (ask = resolve today's balance-based
    /// heuristic, then open the Pay-from sheet so the choice is conscious).
    pub pay_from: String,
    /// "fewest" | "consolidate" — mirrors `PayFrom.coin-strategy`'s 0/1.
    pub coins: String,
    /// Quantum encryption (ML-KEM hybrid) default: `false` = on whenever a
    /// key is available (today's default), `true` = off. Replaces the old
    /// top-level `pq_mlkem_off` config key one-for-one — see
    /// `boot::compose_defaults_from_config`'s migration.
    pub pq_mlkem_off: bool,
}

impl Default for ComposeDefaults {
    fn default() -> Self {
        ComposeDefaults {
            visibility_private: true,
            fee_tier: 1,
            fee_rate: String::new(),
            gift_sats: DUST_SATS,
            pay_from: "notebook".to_string(),
            coins: "fewest".to_string(),
            pq_mlkem_off: false,
        }
    }
}

impl ComposeDefaults {
    /// Parse the `"compose"` object from a loaded config.json — every field
    /// missing or the wrong type falls back to [`ComposeDefaults::default`]'s
    /// value for that field alone (never the whole struct), so a config from
    /// an older or newer build round-trips whatever it DOES recognize.
    pub fn from_json(v: &serde_json::Value) -> Self {
        let d = ComposeDefaults::default();
        ComposeDefaults {
            visibility_private: v
                .get("visibility_private")
                .and_then(|x| x.as_bool())
                .unwrap_or(d.visibility_private),
            fee_tier: v.get("fee_tier").and_then(|x| x.as_i64()).map(|n| n as i32).unwrap_or(d.fee_tier),
            fee_rate: v
                .get("fee_rate")
                .and_then(|x| x.as_str())
                .map(str::to_string)
                .unwrap_or(d.fee_rate),
            gift_sats: v.get("gift_sats").and_then(|x| x.as_u64()).unwrap_or(d.gift_sats),
            pay_from: v
                .get("pay_from")
                .and_then(|x| x.as_str())
                .map(str::to_string)
                .unwrap_or(d.pay_from),
            coins: v.get("coins").and_then(|x| x.as_str()).map(str::to_string).unwrap_or(d.coins),
            pq_mlkem_off: v.get("pq_mlkem_off").and_then(|x| x.as_bool()).unwrap_or(d.pq_mlkem_off),
        }
    }

    fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "visibility_private": self.visibility_private,
            "fee_tier": self.fee_tier,
            "fee_rate": self.fee_rate,
            "gift_sats": self.gift_sats,
            "pay_from": self.pay_from,
            "coins": self.coins,
            "pq_mlkem_off": self.pq_mlkem_off,
        })
    }
}

// ---- About / Help / Privacy / Q&A / disclaimer copy (info screens 24/25) ----

pub const DISCLAIMER: &str = "Graffito is free software provided \"as is\", without warranty of any kind. You alone control your keys and funds. The authors accept no liability for any loss of funds or data — from lost or leaked keys, fees, failed or malformed transactions, or bugs. Bitcoin transactions are irreversible and on-chain data is public and permanent. This is a hot wallet: keep only small, note-fee amounts here and use it at your own risk.";

pub const ABOUT_INTRO: &str = "Graffito writes short personal notes onto the Bitcoin blockchain, signed by keys that never leave your device. Notes can be public, or private — encrypted so only you (or a chosen recipient) can read them. Read them back on any device from your key alone.";
pub const ABOUT_FOOTER: &str = "Companion & viewer:\nbyteapps.com/graffito/companion";



pub const PRIVACY: &str = "Graffito collects no personal data, has no accounts, and runs no servers of its own.\n\nYour keys stay in your device's secure keychain — and in iCloud Keychain only if you turn on iCloud backup.\n\nTo read the chain and broadcast, the app talks to the Bitcoin node / block explorer you choose in Settings. That server sees the addresses you look up and your IP address.\n\nNotes you publish are stored on the public Bitcoin blockchain. Private-note contents are encrypted so only you (or a note's intended recipient) can read them, but the fact that a transaction exists, its timing, and its amounts are public and permanent.";

pub const HELP: &str = "Getting started\n\n1. Create a new key (12/18/24 words) or import one — a BIP-39 phrase, xprv, WIF, or hex — by typing it, scanning a QR, or loading a file. You can also import an account xpub as a watch-only notebook.\n\n2. Fund your notebook's address with a small amount for fees. This is a hot wallet — keep only note-fee amounts here.\n\n3. Write a note, pick a fee, and broadcast. Notes can be public, private to you, or directed to another address.\n\n4. Read your notes back any time — they live on-chain. Recover everything on a new device from your recovery phrase or iCloud backup.\n\nTip: for real savings, keep your bitcoin on a hardware wallet and import it here as watch-only.";

pub const FAQ: &str = "Q.  What is Graffito?\nA.  A way to write short personal notes onto the Bitcoin blockchain, signed by keys that stay on your device. A note can be public (anyone can read it) or private (encrypted for you or a chosen recipient).\n\nQ.  Is my money safe here?\nA.  This is a hot wallet — its keys live on an online device. Keep only small, note-fee amounts here; hold savings on a hardware wallet and import it as watch-only.\n\nQ.  Can I recover my notes and funds?\nA.  Yes. Your recovery phrase is a standard BIP-39 seed — re-import it (or restore from iCloud backup) in Graffito to bring back your notes and funds. Your funds sit at taproot addresses, so any taproot-capable wallet can recover the funds too; but only Graffito (or a compatible app) can decrypt and read your private notes.\n\nQ.  Are my private notes really private?\nA.  Yes — a private note's contents are encrypted so only you or the intended recipient can read them (public notes are readable by anyone). Either way, the transaction itself — that it happened, when, and for how much — is public and permanent.\n\nQ.  Who can see my activity?\nA.  Anyone who has your address or public keys can see this notebook's balance and full transaction history. The block explorer you pick also sees your IP. Share your public keys only with people you trust.";



















/// The last OBSERVED outcome of pushing `State.contacts` to iCloud's KV
/// store (contacts sync-status UI, 2026-07-20). Global, not per-contact —
/// `NSUbiquitousKeyValueStore.synchronize()` covers the whole blob in one
/// call, so every synced contact necessarily shares one status; the
/// picker just maps it onto each `synced` row (`refresh_contacts`).
/// `Unknown` only appears before the first `save_contacts`/boot-init call
/// ever runs — in practice `run()` stamps a real value before the window
/// is even shown, so the UI should never actually render it, but it's the
/// harmless neutral default for `Cell::new`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SyncStatus {
    Unknown,
    Ok,
    Failed,
}

/// [`State::pq_recipient_cache`]'s value: whether the cached contact has a
/// key on file at all (outer `Option`), and if so, whether the stored
/// armor parsed (inner `Result`).
pub type PqRecipientCacheEntry = (String, Option<Result<(app_core::passphrase::MlKemLevel, String), String>>);

/// An external-wallet activation scan running on a worker thread.
#[derive(Clone, Debug)]
pub struct FundingActivation {
    pub gen: u64,
    pub id: String,
    /// The screen the user tapped from; a result lands only if still there.
    pub origin: Route,
}

/// [`State::welcome_busy`]: what Welcome is waiting for. Published as the
/// one boolean `OnboardingView::welcome_busy` (anything but `Idle`); the
/// transition table is in `docs/plans/native-ui-contracts.md`, "Welcome busy".
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum WelcomeBusy {
    /// Nothing in flight: a Welcome action is accepted (on Welcome).
    Idle,
    /// A synchronous Welcome action (a create door, a pick, import) is
    /// running inside the current call. Never published: it ends before the
    /// call returns.
    Running,
    /// `RestoreSavedKey` was accepted and its keychain read runs on a worker;
    /// ended by [`State::finish_restore`].
    Restore,
    /// A create tapped while only the boot check guarded it is held in
    /// [`State::held_create`]; ended when the check answers (run, confirm or
    /// drop) or the hold is dropped.
    Held,
}

/// One step of a create tapped while the boot check of the saved wallet was
/// pending ([`State::held_create`]). Only the word count and the door are
/// kept: a salt is read from the view when the step replays, never copied.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum HeldCreate {
    /// `OnboardingAction::DoorCreate` (to the entropy-source picker).
    Door(i32),
    /// `OnboardingAction::DoorCreateDevice`.
    Device(i32),
    /// `OnboardingAction::DoorCreateDice`.
    Dice(i32),
    /// `OnboardingAction::DoorCreateWithSalt`.
    Salt(i32),
    /// `EntropySourceAction::PickEntropySource`, held only right after a
    /// held `Door` (iOS "Roll dice" sends the two together).
    Pick(String),
}

impl HeldCreate {
    fn words(&self) -> Option<i32> {
        match self {
            HeldCreate::Door(w) | HeldCreate::Device(w) | HeldCreate::Dice(w) | HeldCreate::Salt(w) => Some(*w),
            HeldCreate::Pick(_) => None,
        }
    }
}

/// [`State::create_replace_ack`]: which create confirmation the user
/// accepted. A saved-wallet acknowledgement does not cover a later key-lost
/// state (that warning says something different).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum CreateReplaceAck {
    None,
    /// Accepted while a saved wallet was present and not key-lost.
    SavedWallet,
    /// Accepted while key-lost.
    KeyLost,
}

pub struct State {
    pub data_dir: PathBuf,
    pub network: Network,
    /// The BIP-86 wallet account (Settings-level context; rev 3). Its
    /// notebooks are receive-chain address indexes — see `nb_index`.
    pub account: u32,
    /// Active notebook: the receive-chain address index within `account`.
    pub nb_index: u32,
    /// Device-level Settings (config.json, NOT the per-identity store): the
    /// custom Bitcoin-node / block-explorer URLs, keyed by network. Device-
    /// level so switching identity keeps them; per-network because a custom
    /// URL only makes sense on the chain it serves. Absent key = network
    /// default (mempool.space).
    pub node_urls: HashMap<String, String>,
    pub explorers: HashMap<String, String>,
    /// Bitcoin Core RPC "Save credentials" switch (config.json, per network
    /// — same device-level convention as `node_urls`/`explorers`): true
    /// persists to the Keychain (today's unconditional default behavior);
    /// false keeps credentials in `core_rpc_session_creds` only. An absent
    /// key (every pre-U10 config, and every network never touched) means
    /// true, so nobody who already saved credentials sees a change (plan
    /// §2.4 / U10, `core_rpc_should_persist`).
    pub core_rpc_save_creds: HashMap<String, bool>,
    /// Session-only Bitcoin Core RPC credentials — populated ONLY while
    /// `core_rpc_save_creds` is false for that network. Never serialized to
    /// config.json and never read by the launch path; gone on relaunch.
    /// `Zeroizing` wipes the password on drop (switch flipped back to
    /// persist-on, replaced with new text, or process exit).
    pub(crate) core_rpc_session_creds: HashMap<String, (String, Zeroizing<String>)>,
    /// U11 defense-in-depth: networks whose config.json node URL carried
    /// inline `user:pass@` userinfo when it was LOADED (a hand-edited,
    /// migrated, or pre-`on_set_node_custom`-stripping config) —
    /// `migrate_inline_node_creds` stashes the creds into
    /// `core_rpc_session_creds` at load time (safe: in-memory only) and
    /// records the network here; `flush_core_rpc_migration` (called from
    /// `refresh_node_health`, a Settings-only lazy point, NEVER the launch
    /// path) routes them to the Keychain if this network's "Save
    /// credentials" switch is on, exactly like a freshly typed credential.
    pub core_rpc_migrate_pending: std::collections::HashSet<String>,
    /// Device-level note-size limit (config.json). Some = the user chose
    /// one in Settings; applied to every notebook's store on activate, so
    /// the wallet-level Settings pill really is wallet-wide. None = each
    /// store keeps its own (legacy per-store value or the default).
    pub chunk: Option<usize>,
    /// nLockTime policy (anti-fee-sniping), device-level exactly like
    /// `chunk`: owned here + config.json, mirrored onto every store on
    /// activate so the Settings control is genuinely wallet-wide.
    pub lock_time_policy: app_core::notes_core::tx::LockTimePolicy,
    /// Per-tx locktime OVERRIDE set on the compose (screen 6) or sweep/
    /// consolidate (screen 16) collapsible panel — an override of
    /// `lock_time_policy` for THIS transaction only, never a replacement
    /// for it. `None` = use the device default; `Some(policy)` = the panel
    /// picked one. Reset to `None` every time either flow is (re)opened
    /// (`reset_tx_lock_time_override`), and NEVER written to config.json or
    /// any store — `State` itself isn't serialized, so this can't survive
    /// past the screen it was set on by construction, not by discipline.
    pub tx_lock_time_override: Option<app_core::notes_core::tx::LockTimePolicy>,
    pub(crate) ident: Option<AppIdentity>,
    pub store: Option<Store>,
    /// Home's notes-list window (history-scaling): how many rows of the
    /// active notebook's full sorted/filtered note list the user has
    /// expanded to via `notes-load-more` — starts at `NOTES_WINDOW`,
    /// grows by `NOTES_WINDOW_STEP` per load-more, reset to
    /// `NOTES_WINDOW` on every `activate()` (a notebook/account/identity
    /// switch) so a full repaint mid-scan never collapses an expanded
    /// list back down on its own. See `update_home_notes`.
    pub home_notes_shown: usize,
    /// "Only these senders" filter (`HomeAction::ShowOnlySenders`): per
    /// notebook address, the sender keys the user chose to see. While an
    /// entry exists, a sender not listed stays hidden when it first appears
    /// (`enforce_only_senders`). In memory only: the store persists just the
    /// exclusion list, and its format is not changed for this.
    pub only_senders: HashMap<String, Vec<String>>,
    /// Ids of own notes recorded before their first broadcast and whose
    /// broadcast failed this session: the first later rebroadcast (or
    /// speed-up) that the network accepts is the note's publish
    /// (`HomeView.published_seq`). In memory only: after a restart the record
    /// cannot tell "never accepted", so such a note is not signalled.
    pub unaccepted: std::collections::HashSet<String>,
    /// The route last settled by `settle_screens` (driver only): lets it see
    /// a change of route and clear what must not outlive a screen.
    pub settled_route: Route,
    /// Toolkit-free view state (`graffito-shell`): what Rust wants the
    /// `Ui`/`Modals`/`Info`/`Terms` globals to show. Mirrored into Slint by
    /// [`State::sync_out`] after every handler; the UI-writable (`in-out`)
    /// fields are refreshed from Slint by [`State::sync_in`] before it.
    /// Initialised from the live window in `run()`.
    pub view: crate::Views,
    /// The last state mirrored to Slint (or read back from it). `sync_out`
    /// pushes only the fields where `view` differs from this.
    pub pushed: crate::Views,
    /// What the last handler asked the front end to do besides changing
    /// `view` (re-enter an action, …). The adapter performs and clears it
    /// right after [`State::sync_out`] has pushed the view.
    pub effects: Vec<crate::Effect>,
    /// Handle worker threads use to hand a finished result back to the UI
    /// thread (`pending::post`).
    pub poster: pending::Poster,
    /// Host services (clipboard, file dialogs, URLs, bundle metadata).
    pub host: Arc<dyn crate::Host>,
    /// When true `default_node_base` withholds the network default node. Only
    /// the test stub sets it, so a flow test that switches to mainnet/signet
    /// can never queue a real scan; `boot` leaves it false.
    pub offline_default_node: bool,
    pub fees: Option<FeeRates>,
    pub usd: Option<f64>,
    /// Session cache stamp for [`refresh_fees_price`] (network-efficiency,
    /// 2026-07-23): `fees`/`usd` are only read by the fee-showing screens
    /// (compose/sweep/consolidate/pay-from/bump), not the scan path, so
    /// they're fetched lazily on those screens' open — this stamps WHEN,
    /// so a repeat open within ~60s is a free cache hit instead of another
    /// pair of requests. `None` = never fetched this session.
    pub fees_fetched_at: Option<std::time::Instant>,
    /// Generation of the fee/price fetch running on a worker, if any (at most
    /// one; a duplicate request while it runs is coalesced). A result whose
    /// generation is not this one is dropped.
    pub fees_inflight: Option<u64>,
    pub fees_fetch_gen: u64,
    /// The last fetch failed and `fees` is still unknown: money actions stay
    /// gated (unless the user picked a custom rate) and a plain status shows.
    pub fees_failed: bool,
    /// The (network, node base) the current `fees` came from. When the user
    /// switches node or network the cached rates belong to the old one, so
    /// `update_fees_gate` drops them and fetches again.
    pub fees_node: Option<(Network, String)>,
    /// The last fetch succeeded but the node gave no usable estimate: `fees` holds the
    /// minimum relay rate ([`pending::MIN_RELAY_SAT_VB`]) and the UI says so.
    pub fees_no_estimate: bool,
    /// When the in-flight fetch started (watchdog, [`pending::FEES_FETCH_DEADLINE`]).
    pub fees_inflight_since: Option<std::time::Instant>,
    /// Speed-up the user asked for before any fee rate was known; opened when
    /// the fetch lands (ref, is_note, screen it was asked from).
    pub bump_after_fees: Option<(String, bool, Route)>,
    pub to_address: Option<String>, // None = self-note
    /// Multi-recipient directed notes: EXTRA recipient addresses beyond
    /// `to_address` (the compose screen's removable To-chips). Empty =
    /// today's ordinary single-recipient flow. Notebook-funded compose
    /// only (`pay_from == "notebook"`) — hidden/disabled for watch-only
    /// and for the spending/mixed/external funding paths (a later unit;
    /// see the PR description). Reset by `pick_contact_core` (a fresh
    /// primary pick starts a fresh recipient list) and on any compose-
    /// session reset.
    pub to_addresses_extra: Vec<String>,
    /// True while the send-to picker (screen 7) was opened via "+ Add
    /// recipient" on compose — `on_pick_contact` appends to
    /// `to_addresses_extra` instead of replacing the primary recipient,
    /// and Back returns to compose (screen 6) instead of home.
    pub picking_extra: bool,
    /// Post-quantum compose layers (screen 6 "Security" collapsible) —
    /// per-compose-session state, reset by `pick_contact_core` exactly
    /// like every other field on this list. `true` ONLY while the current
    /// `pq-passphrase-text` window text is exactly what
    /// `passphrase::generate` last produced for THIS session, unedited
    /// since (`on_pq_passphrase_changed` flips it false on any edit that
    /// doesn't match) — see `passphrase::SecurityChoice::passphrase_verified`'s
    /// doc for why an unverified estimate must never count.
    pub pq_passphrase_verified: bool,
    /// Argon2id preset for the passphrase layer of the note being composed
    /// (the compose panel's "Unlock cost" pills). Persisted in config.json
    /// like `pq_level`; the note itself still records the parameters it was
    /// sealed with, so this is only the default for the NEXT note.
    pub pq_pw_cost: app_core::notes_core::pq::PwCost,
    /// The user switched the ML-KEM hybrid OFF by hand. The hybrid defaults
    /// ON whenever a quantum key is available (2026-09-05); this keeps a
    /// deliberate opt-out from being re-enabled on the next recipient change
    /// or the next run (persisted in config.json as `pq_mlkem_off`).
    pub pq_mlkem_user_off: bool,
    /// Settings → "Compose defaults" (plans/PLAN-graffito-compose-simplify.md):
    /// the policy a fresh compose session starts from. `apply_compose_defaults`
    /// stamps every field below onto the live Compose globals; nothing here
    /// is itself mutated by a per-note sheet.
    pub compose_defaults: ComposeDefaults,
    /// Which per-note settings the CURRENT compose session has overridden
    /// away from `compose_defaults` (compose-simplify plan's Format-C
    /// "quiet marker" — an accent tint on the pill/card row, and what gates
    /// the gear card's "Reset this note to defaults" row). Keys: "visibility",
    /// "fee", "gift", "payfrom", "change", "passphrase", "quantum". Cleared
    /// by `apply_compose_defaults` (every fresh compose session) and by
    /// `on_compose_reset_overrides` (the gear card's reset row) — an
    /// override otherwise NEVER survives past the note it was made for, by
    /// construction, not by discipline.
    pub compose_overrides: std::collections::HashSet<&'static str>,
    /// The last text `passphrase::generate()` produced this session, so
    /// `on_pq_passphrase_changed` can tell "still exactly the generated
    /// phrase" (stays verified) from "the user touched it" (reverts to
    /// unverified) without re-running generate or trusting the toggle
    /// alone. `None` before the first Generate tap this session.
    pub(crate) pq_passphrase_generated: Option<String>,
    /// Resolved recipient's ML-KEM display, cached by address so it's only
    /// reparsed when the recipient actually changes (parsing armor on
    /// every repaint would be wasted work — `pqkeys::contact_pq_display`'s
    /// own doc comment asks for this). Outer `Option` on the value =
    /// whether that contact has a key on file at all; inner `Result` =
    /// whether the stored armor parsed.
    pub pq_recipient_cache: Option<PqRecipientCacheEntry>,
    /// Settings → "Quantum keys" (screen 29): device-level default ML-KEM
    /// parameter level for THIS notebook's derived receive key
    /// (config.json "pq_level"). Absent config key (every pre-C2 config)
    /// => `MlKemLevel::DEFAULT` (768) — matches the compose Security
    /// section's own picker default. Distinct from the compose screen's
    /// per-note `pq-mlkem-enabled` toggle: this only picks WHICH level the
    /// Quantum keys screen shows/exports; compose always seals to whatever
    /// level the RECIPIENT's stored contact key declares.
    pub pq_level: app_core::passphrase::MlKemLevel,
    /// An externally IMPORTED ML-KEM secret key, cached in-session only —
    /// loaded from the `pq-imported` Keychain account ONLY when the user
    /// opens the Quantum keys screen or taps Unlock on a locked note
    /// (`ensure_pq_imported_loaded`; LAUNCH-PATH rule — never at boot or
    /// from a scan). `mlkem_secrets_for` appends its decapsulation secret
    /// to a notebook's own derived candidates so a scan/unlock can also
    /// open notes sealed to this imported key. Zeroized on drop
    /// (`MlKemKeypair`'s own `Drop`); `None` before the first load/import
    /// this session, or after "Remove imported key".
    pub(crate) pq_imported: Option<app_core::notes_core::pq::MlKemKeypair>,
    /// "My quantum key" replace guard (plans/PLAN-graffito-quantum-key.md):
    /// Generate/Import over an EXISTING `pq_imported` key routes through a
    /// confirm modal instead of acting immediately — this remembers WHICH
    /// action to actually run once the user confirms
    /// (`on_pq_replace_confirm`), and is cleared on confirm or cancel. The
    /// pending action's own input (the generate level/extra fields, or the
    /// import text) stays live in the Slint UI properties across the round
    /// trip — nothing sensitive is stashed here.
    pub pq_pending_replace: Option<PqReplaceKind>,
    /// Coin control: selected inputs (display-txid, vout) for the compose
    /// in progress; `coins_overridden` = the user has touched the set (so
    /// stop auto-suggesting).
    pub selected_coins: Vec<(String, u32)>,
    pub coins_overridden: bool,
    /// Coin-suggestion strategy: false = fewest coins (largest-first),
    /// true = consolidate (smallest-first).
    pub consolidate_coins: bool,
    pub(crate) material: Option<Zeroizing<String>>, // session cache: avoids re-prompting Touch ID
    /// Bitcoin Core RPC ranged-watch descriptors (U7,
    /// `../plans/PLAN-graffito-app-core-rpc.md` §2.2's "ranged descriptor
    /// import" finally gets a caller) for the ACTIVE (identity, account,
    /// network) — computed ONCE by `activate()` from `material` via
    /// `app_core::chain::identity_watch_descriptors` and cloned into every
    /// `open_client_watched` call from here, rather than re-derived (a
    /// handful of secp256k1 scalar multiplications each) on every one of
    /// `open_client`'s ~24 call sites. Empty for single-key (WIF/hex)
    /// material or when nothing is active — those addresses/identities are
    /// unaffected: `open_client_watched` degrades to the plain per-address
    /// `addr()` fallback exactly like `open_client` always has. Irrelevant
    /// (never read) for an Esplora backend.
    pub core_rpc_watch: Vec<app_core::chain::WatchDescriptor>,
    /// iCloud Keychain backup opt-in: when true the key is stored as a
    /// synchronizable Keychain item (syncs across the user's Apple devices and
    /// survives reinstall). Reflects the current stored item's sync state.
    pub icloud_backup: bool,
    /// First-run disclaimer accepted (config.json "terms_accepted"). When false
    /// the app opens on the accept gate (screen 24) before anything else.
    pub terms_accepted: bool,
    /// The user has opted into unlocking the saved key automatically
    /// (config.json "auto_unlock"). Set once they restore a saved key or save
    /// a new one; cleared by reset-identity. Even when true the unlock runs
    /// AFTER the first frame — never on the launch path, or the Face ID
    /// prompt blocks launch and the watchdog kills the app.
    pub auto_unlock: bool,
    /// Settings → "Block screenshots", the EFFECTIVE value: the saved choice
    /// if there is one, else the front end's build-type default
    /// (`BootOptions::block_screenshots_default`: on in a native Android
    /// release build, off elsewhere). While on, the native front ends hide
    /// their secret screens from capture.
    pub block_screenshots: bool,
    /// The user's saved choice (config.json "block_screenshots"); `None` =
    /// never chosen. Only `on_set_block_screenshots` sets it, and only a
    /// `Some` is written back, so an unrelated config save never freezes the
    /// build default into a "choice" (Fable B1, 2026-12-18).
    pub block_screenshots_saved: Option<bool>,
    /// A saved identity exists in the keychain (probed WITHOUT unlocking it).
    /// Drives onboarding's "Restore saved key" door.
    pub saved_key_present: bool,
    /// Finished Welcome create and restore actions this session; the driver
    /// copies it into `view.onboarding.welcome_answers` as it publishes (see
    /// [`State::welcome_answered`]). Kept off `view` so a refused create still
    /// leaves the view as it was, which the create-guard tests assert.
    pub welcome_answers: u64,
    /// What the user confirmed with `OnboardingAction::CreateAcknowledgeReplace`
    /// (or its alias `KeyLostAcknowledgeReplace`): that a new wallet replaces
    /// the saved wallet. While [`State::create_replaces_saved`] holds every
    /// create is refused without it, and while key-lost only a key-lost
    /// acknowledgement counts. Cleared when the guard stops applying
    /// ([`State::settle_create_guard`]), when key-lost ends
    /// ([`State::end_key_lost`]) and when an identity activates. Never
    /// published, never persisted.
    pub(crate) create_replace_ack: CreateReplaceAck,
    /// A boot check of the saved wallet is in flight: the auto-unlock (opted
    /// in) or the presence probe (not opted in) was started and its result
    /// has not arrived. Until then a saved wallet counts as present, so a
    /// create in that window is guarded too, without an extra keychain call.
    /// Cleared by `apply_unlock_result` / `apply_saved_key_probe`.
    pub(crate) boot_check_pending: bool,
    /// What Welcome is waiting for; published as `OnboardingView::welcome_busy`
    /// by [`State::settle_create_guard`]. Set when a Welcome action is
    /// accepted, cleared by [`State::answer_welcome`] (panic-safe; through it
    /// [`State::finish_restore`]) and when a held create is answered.
    pub(crate) welcome_busy: WelcomeBusy,
    /// A create tapped while ONLY the pending boot check guarded it (no saved
    /// wallet known yet): held instead of dropped, and released by
    /// [`State::release_held_create`] when the check answers. Empty, or one
    /// door optionally followed by one pick. Never published, never persisted.
    pub(crate) held_create: Vec<HeldCreate>,
    pub(crate) pending_import: Option<Zeroizing<String>>, // hierarchical import awaiting account pick
    /// A freshly generated recovery phrase between the create door and the
    /// quiz. Zeroized on drop; `clear_pending_mnemonic` drops it on every
    /// exit from the create flow (quiz pass, activating any other key,
    /// identity reset) so a stale phrase never outlives its create.
    pub(crate) pending_mnemonic: Option<Zeroizing<String>>,
    /// Dice rolls typed on screen 28. These ARE the seed for a dice
    /// identity, so they are held Zeroizing and never logged — only the
    /// count and the (public, on-screen) hash ever reach a log line.
    pub(crate) dice_rolls: Zeroizing<String>,
    /// Word count picked on the onboarding door, carried through screen 27.
    pub new_word_count: usize,
    pub quiz_indices: Vec<usize>,
    /// Edge-tracks whether the current compose draft is over the broadcast
    /// ceiling, so the "too large" dialog pops once on crossing — not on
    /// every keystroke while the draft stays too big.
    pub compose_oversize: bool,
    /// Last-logged sub-dust fold amount (0 sats) for the compose cost-line
    /// prediction — a last-value guard so `cb: compose-est fold=<S>` prints
    /// once per distinct value instead of on every keystroke while a fold
    /// keeps holding at the same figure (honest-fee-label feature,
    /// 2026-07-18).
    pub compose_fold_shown: u64,
    /// Last-logged (dust_to_self, fee) pair from the MIXED compose preview
    /// (`mixed_compose_ui`) — same last-value guard style as
    /// `compose_fold_shown`, so `cb: compose-est shape=mixed dust=<n>
    /// fee=<n>` prints once per distinct value instead of every keystroke.
    /// The e2e asserts this line's fee equals the confirm screen's
    /// byte-truth fee for the same compose (TestFlight build-20 fix,
    /// 2026-07-18).
    pub mixed_est_shown: Option<(u64, u64)>,
    /// External-funding session (screens 12–14). The parsed funding source,
    /// its scanned spendable coins + next change index, the built unsigned
    /// PSBT, its animated-UR export frames, and the imported signed PSBT.
    pub funding: Option<FundingSource>,
    pub funding_coins: Vec<FundingUtxo>,
    pub funding_change_index: u32,
    pub built_psbt: Option<BuiltPsbt>,
    pub ur_frames: Vec<String>,
    pub signed_psbt: Option<bitcoin::Psbt>,
    /// Saved watch-only funding wallets (device-level, persisted); and which
    /// one is currently active for the compose in progress.
    pub funding_wallets: Vec<FundingWallet>,
    pub active_funding_id: Option<String>,
    /// Watch-only external-sign flow in progress: what the built PSBT on
    /// the sign screen is (sweep/consolidate/bump) and how to record it
    /// after broadcast. None while the sign screen serves external funding.
    pub watch_spend: Option<WatchSpend>,
    /// Chain data behind an open watch-mode bump dialog (fetched once at
    /// open; confirm rebuilds from it).
    pub watch_bump: Option<WatchBump>,
    /// Watch-mode compose awaiting external signature (screen 13/14).
    pub watch_note: Option<WatchNote>,
    /// Notebook index of the active identity (address-indexes-as-
    /// notebooks, per account: names + archive flags,
    /// `notebooks-<net>-<fp8>.json`), plus its filename key and the
    /// derived (index, address, store-fp8) cache — for the ACTIVE
    /// account — the list and sender labels read; rebuilt on activate,
    /// never per frame.
    pub notebooks: Option<NotebookIndex>,
    pub notebooks_fp8: Option<String>,
    pub nb_addrs: Vec<(u32, String, String)>,
    /// Cross-account self addresses: (account, address) for every OTHER
    /// account's listed notebooks (rev-3 follow-up 3, Sal 2026-07-12) —
    /// `sender_label` reads it so a directed note from a sibling account
    /// labels "Self · account N" instead of a bare address. Rebuilt on
    /// activate from the index file (cheap — it lists them all).
    pub xacct_addrs: Vec<(u32, String)>,
    /// Receive-chain gap discovery is due: activate() found a FRESH index
    /// file for multi-notebook material (a seed re-import). Consumed by
    /// `maybe_start_discovery` — the probe itself runs on a worker thread,
    /// never inline on the (iOS-watchdogged) launch path.
    pub discovery_pending: bool,
    /// Wallet-level consolidate in progress: sources snapshotted at open,
    /// destination + fee filled in by the picker, consumed by confirm.
    pub wconsol: Option<WConsol>,
    /// Private-keys reveal session (screen 19): populated by a FRESH
    /// `keychain::reveal_secret` at the Settings entry point (never from
    /// the cached `material`), so every distinct format the picker can
    /// switch to is already derived — `private-select` just reads a
    /// field, no re-derivation/re-auth. Dropped (zeroized) on hide/back/
    /// reset. Public keys never touch this — they derive from `material`.
    pub(crate) reveal_formats: Option<app_core::keyexport::ExportFormats>,
    /// Funding-unification M3: whether the active identity's key material
    /// can derive a BIP-84 spending wallet (mnemonic / master xprv) —
    /// computed once per `activate()`, gates the Settings toggle and the
    /// compose "Pay from · Spending wallet" option. Watch/WIF/hex/
    /// account-xprv identities are never capable.
    pub spending_capable: bool,
    /// The identity's spending wallet, once derived + scanned this
    /// session: the descriptor-backed source (scanning + funded-note
    /// assembly reuse the exact same `FundingSource` machinery external
    /// funding wallets use — see app-core `spending.rs`), its spendable
    /// coins, and whether a scan has completed at least once (gates the
    /// UI from showing a stale "0 sats" before the first scan finishes).
    pub spending_source: Option<FundingSource>,
    pub spending_coins: Vec<FundingUtxo>,
    pub spending_scanned: bool,
    /// Taproot CHANGE-chain coins (`m/86'/{coin}'/{account}'/1/{index}`,
    /// [`app_core::identity::realize_change`]) for the ACTIVE account —
    /// account-level (one change chain per account), not per-notebook.
    /// Gap-walked alongside every wallet-stores rescan
    /// ([`scan_change_chain`], gap 1 — external taproot wallets allocate
    /// change sequentially, so the app's own usage never leaves a gap) and
    /// folded into the Coins screen's unified coin list, each row tagged
    /// "change" (Sal's decision: ONE balance, not a separate segment —
    /// see `update_wallet_coins`). Empty for watch/WIF/hex identities
    /// (`scan_change_chain` is a no-op for non-hierarchical material).
    /// The wallet Sweep consumes these too (unit 4, see
    /// `../plans/PLAN-graffito-app-taproot-change.md`): `build_sweep_confirm`
    /// derives each unique chain-1 index's owner via `realize_change` and
    /// folds its coins into the swept inputs, signed by that owner's own
    /// tweaked key — same own-coin discipline as notebook coins. Compose /
    /// pay-from ALSO consumes them now (unit 5): change coins fold into the
    /// Pay-from "Notebook" panel (tagged, `payfrom_panel_coins`), tracked
    /// under a DISTINCT `"change"` key in `mixed_selected` (their signing
    /// owner is per-index, unlike the notebook's one fixed leaf), and any
    /// selection containing one forces the mixed compose path
    /// (`payfrom_state`'s `PayfromShape::Mixed`) — see
    /// `mixed_compose_args`/`on_compose_send_mixed`. Watch-only still
    /// doesn't consume them (a later unit; `change_coins` is empty for
    /// watch material anyway, `realize_change` errors on it).
    pub change_coins: Vec<ChangeCoin>,
    /// The `(fp8, network, account)` context `change_coins` was last scanned
    /// under (taproot-change unit 7 fix). Change coins are ACCOUNT-level —
    /// shared by every notebook of the account — so `activate()` must NOT
    /// wipe them on a mere notebook switch within the SAME context (no
    /// wallet-stores rescan follows a plain notebook open, so a wipe left the
    /// compose Pay-from panel unable to offer change coins; the regtest e2e
    /// caught it). `activate()` clears `change_coins` only when this context
    /// changes; the wallet-stores apply stamps it whenever it repopulates.
    pub change_coins_ctx: Option<(String, Network, u32)>,
    /// U7 (`plans/PLAN-graffito-history-scaling.md`): `(paths, pages)` from
    /// the most recently applied [`pending::RefreshResult`] — the same
    /// numbers `apply_refresh_result` logs as `cb: refresh paths=<n>
    /// pages=<p> address=<12>`, kept here purely so a test can assert on it
    /// without scraping stdout. Overwritten by every `apply_refresh_result`
    /// call (single-notebook `refresh_async` only — the wallet-wide
    /// multi-notebook scan has no single client to count and doesn't touch
    /// this field).
    pub last_scan_paths: Option<(u32, u32)>,
    /// New notes applied by this scan's PARTIAL pages so far, folded into
    /// the terminal `cb: refresh notes=… new=…` line (suites assert
    /// `new=[1-9]` after a compose; the final full apply skips what a
    /// partial page already decoded, so it alone would print `new=0`).
    pub scan_partial_new: usize,
    /// Settings → "Sweep notebook funds here": the spending-wallet receive
    /// index the sweep destination was set to, so the broadcast handler
    /// can mark it used on success (fresh-address discipline). None for
    /// every other sweep destination.
    pub pending_spending_sweep_index: Option<u32>,
    /// Cross-wallet coin selection for the Pay-from screen (funding-
    /// unification UI rework, 2026-07-16): (source key, txid, vout). Source
    /// key uses the convention `pay_from`/`use-funding-wallet` already use:
    /// "notebook" | "spending" | "wallet:<id>" | "change" (taproot-change
    /// unit 5 — a chain-1 coin's owner is per-INDEX, unlike the notebook's
    /// one fixed leaf, so it gets its own key even though its rows render
    /// inside the SAME "Notebook" panel — see `payfrom_panel_coins`). A
    /// note may spend coins tagged with different source keys in ONE tx.
    /// This is a per-source MEMORY the existing single-source scratch state
    /// (`selected_coins`/`coins_overridden`) mirrors into/out of whenever
    /// the active source (`payfrom_active_source`) changes — so every
    /// existing single-source compute/send path keeps working on
    /// `selected_coins` unmodified, and re-expanding a previously-touched
    /// wallet row restores exactly what was selected there. "change" is
    /// NEVER mirrored into `selected_coins` (mirrors "wallet:<id>"'s
    /// treatment — see `on_toggle_coin`/`sync_and_finalize_payfrom`).
    pub mixed_selected: Vec<(String, String, u32)>,
    /// Which EXTERNAL WALLET row is expanded on the Pay-from screen — ""
    /// = none. Independent-expand rework (2026-07-18, Sal's iPhone
    /// feedback): Notebook/Spending got their own booleans below
    /// (`nb_expanded`/`sp_expanded`) that toggle without touching this or
    /// each other; external wallets stay an accordion AMONG THEMSELVES
    /// only (a pre-existing scope boundary — this app only ever keeps ONE
    /// external wallet's coins scanned/cached at a time, see
    /// `payfrom_wallet_coins`). A header tap here ONLY flips this string —
    /// it never selects/deselects coins or changes which source is the
    /// compose engine's active pay-from (`payfrom_active_source` below);
    /// that's `on_toggle_coin`'s job now, triggered by an actual coin tap.
    pub payfrom_expanded_source: String,
    /// Pay-from screen: is the Notebook section visually expanded?
    /// Independent of `sp_expanded`/`payfrom_expanded_source` — see the
    /// doc comment above. Re-derived (never persisted) every time the
    /// screen opens: every source holding a selected coin starts expanded.
    pub nb_expanded: bool,
    /// Pay-from screen: is the Spending-wallet section visually expanded?
    /// See `nb_expanded`.
    pub sp_expanded: bool,
    /// The compose engine's ACTIVE pay-from source — drives `pay_from`/
    /// `fund_external`/`spend_from_wallet` and which of `refresh_compose`'s
    /// three branches computes the live fee/change preview
    /// (`spend_coins`/`spend_title`/`spend_enough`/`cost_line`) that feeds
    /// the compose screen's compact row and the Pay-from screen's summary
    /// card. Renamed off `payfrom_expanded_source` in the independent-
    /// expand rework (2026-07-18): visibility and "active" are now two
    /// separate concerns — this only ever changes via `resolve_payfrom_default`
    /// (fresh compose session) or an explicit coin tap (`on_toggle_coin`),
    /// NEVER a mere header tap that only shows/hides a section.
    pub payfrom_active_source: String,
    /// Per-wallet coin cache for the Pay-from screen's independently-
    /// expandable external-wallet rows (2026-07-18 rework) — separate from
    /// `funding_coins`/`active_funding_id` (the SINGLE "real" active
    /// external source the compose/broadcast plumbing reads) so merely
    /// expanding a row to LOOK at a wallet can never clobber a DIFFERENT
    /// wallet's live selection. Populated by `payfrom_scan_wallet_for_display`
    /// on first expand; cleared at the start of every fresh compose session.
    pub payfrom_wallet_coins: std::collections::HashMap<String, Vec<FundingUtxo>>,
    /// Re-entrancy guard for `sync_and_finalize_payfrom`'s dispatch
    /// alignment (it re-runs `refresh_compose` once after switching the
    /// active source to match the verdict's shape — TestFlight-13 fix,
    /// 2026-07-18).
    pub payfrom_aligning: bool,
    /// Explicit change destination pick made this compose session (screen
    /// 21) — "" = unset, `app_core::mixed::resolve_change_default` applies.
    /// Never overridden by a refresh once chosen; cleared with the rest of
    /// the compose draft on open/broadcast.
    pub change_choice: String,
    /// Async sign+broadcast (2026-07-16): true while any of the three
    /// compose send paths (notebook/spending/mixed) has a build+broadcast
    /// in flight on a worker thread — re-entrancy guard so a double-tap on
    /// Sign can't double-broadcast, and drives the button's disabled
    /// "Signing…"/"Broadcasting…" state.
    pub compose_busy: bool,
    /// Activity screen (2026-07-16): the ref_id of a Rebroadcast/Speed-up
    /// currently in flight on a worker thread, if any — only that row's
    /// button shows the busy state and is disabled; other rows stay
    /// tappable. None when nothing is in flight.
    pub act_pending_ref: Option<String>,
    /// In-flight `activate_funding_wallet` scan (off the shell thread), if any.
    pub funding_act: Option<FundingActivation>,
    /// Generation counter for `funding_act`; a stale generation's result is dropped.
    pub funding_act_gen: u64,
    /// In-flight Pay-from header-tap wallet scan (off the shell thread), if any.
    pub payfrom_scan: Option<FundingActivation>,
    pub payfrom_scan_gen: u64,
    /// In-flight "Refresh balance" scan on the External wallets list, if any.
    pub refresh_scan: Option<FundingActivation>,
    pub refresh_scan_gen: u64,
    /// In-flight watch-mode bump fetch (`fetch_tx_io`) on a worker: (gen, ref id).
    pub bump_fetch: Option<(u64, String)>,
    pub bump_fetch_gen: u64,
    /// CHANGE 5 (activate()-spending-cache fix, 2026-07-17): true once the
    /// user has EXPLICITLY picked a "Pay from" source this compose session
    /// (the compact picker or the Pay-from screen's row tap) — guards a
    /// landed `spending_refresh_async` scan from yanking the default back
    /// to "spending" out from under a deliberate "notebook" pick. Reset to
    /// false at the start of every fresh compose session (`pick_contact_core`).
    pub payfrom_manual: bool,
    /// CHANGE 4 (async wallet-tx broadcast, 2026-07-17): true while a
    /// consolidate / sweep / wallet-consolidate / psbt-broadcast has a
    /// `client.broadcast()` in flight on a worker thread — re-entrancy
    /// guard so a double-tap can't double-broadcast (mirrors
    /// `compose_busy`, kept separate since the two never overlap but
    /// represent different flows).
    pub wallet_tx_busy: bool,
    /// Re-entrancy guard for `wallet_stores_refresh_async` — the Coins
    /// screen's and notebook-list's ↻ (TODO(watchdog) fix, 2026-07-20: both
    /// used to rescan every active notebook synchronously on the UI thread,
    /// same freeze class the auto-refresh timer had before it moved to
    /// `refresh_async`). True while a wallet-wide rescan is in flight on a
    /// worker thread; a second tap is ignored rather than queued (simpler
    /// than overlapping store-file writes) — see
    /// `apply_wallet_stores_refresh_result`'s own (fp8, network, account)
    /// staleness guard for the identity-switch-mid-scan case.
    /// Scan-freshness gate (2026-07-21, the stale-sign-window follow-up to
    /// the 429-politeness work): tracks in-flight notebook refreshes
    /// (`refresh_async`), spending-wallet scans (`spending_refresh_async`),
    /// and a wallet-wide stores refresh (`wallet_stores_refresh_async`) —
    /// the pure counter/flag bookkeeping lives in
    /// `app_core::scan_gate::ScanGate` (host-tested there), this field is
    /// just where `State` holds one. Incremented/set on the UI thread right
    /// before each worker spawn; decremented/cleared once per drained
    /// result in the apply half (BEFORE its staleness guard, so a
    /// stale-dropped result still releases its slot). Money-flow Sign
    /// buttons (compose + sweep/consolidate, screen 16) disable while
    /// `wallet-scan-busy` — signing against a mid-scan coin cache builds a
    /// tx that broadcasts into missing-inputs (loud + fund-safe, but
    /// user-hostile; the window grows as public-host pacing slows scans).
    /// Full serialization is the deferred network-operation-queue item in
    /// plans/PLAN-graffito-app.md.
    pub scan_gate: app_core::scan_gate::ScanGate,
    /// The universal confirm screen (26) session in progress, if any — see
    /// [`PendingBroadcast`]. `show_confirm` sets it, `on_confirm_broadcast`
    /// consumes it, `on_confirm_cancel` drops it (leaving zero trace: stage
    /// A never mutates the store, so cancel is just a navigation).
    pub pending_broadcast: Option<PendingBroadcast>,
    /// DEVICE-LEVEL contacts (iCloud-contacts feature, 2026-07-20): ONE
    /// address book shared across every notebook/identity/network on this
    /// device — superseding the old per-notebook `Store.contacts` as the
    /// source of truth (that field stays on `Store` only for serde back-
    /// compat with existing store files; nothing reads it anymore).
    /// Persisted to `data_dir/contacts.json` (`save_contacts`) and mirrored
    /// to iCloud's `NSUbiquitousKeyValueStore` (`icloud.rs`) so it survives
    /// uninstall/reinstall and stays live across the user's iOS + Mac. Same
    /// recents rule as the old per-notebook list (front = latest use,
    /// dedupe by address) but a bigger cap (100) since this is now one
    /// list for the whole device. See `State::touch_contact`/
    /// `name_contact`/`remove_contact`/`save_contacts` and
    /// `load_or_migrate_contacts` (the one-time union-from-every-store
    /// migration for existing installs).
    pub contacts: Vec<app_core::store::Contact>,
    /// Tombstones for `(address, network)` contacts DELETED on this or
    /// another device (contacts-tombstones feature, 2026-07-20) — the
    /// synced record of "this was removed", so a device that still has an
    /// older copy of a deleted contact drops it on the next merge instead
    /// of resurrecting it. Together with `contacts` this is exactly the
    /// `app_core::contacts::ContactState` this device tracks; same
    /// persistence (`contacts.json`) and iCloud KV sync path as
    /// `contacts` — see that module's doc for the full merge design
    /// (wall-clock assumption, 90-day GC).
    pub tombstones: Vec<app_core::contacts::Tombstone>,
    /// Last-observed outcome of an iCloud contacts push (sync-status UI,
    /// 2026-07-20) — see `SyncStatus`. Interior mutability because
    /// `save_contacts` is `&self` (called from dozens of sites that only
    /// hold a shared borrow) but still needs to record the write's
    /// outcome; `Cell` is enough since `SyncStatus` is a plain `Copy` enum,
    /// no need for `RefCell`'s borrow machinery. Runtime-only: NOT
    /// serialized to `contacts.json` (a fresh boot always re-derives it —
    /// see `run()`'s init and `icloud::available()`).
    pub last_sync: std::cell::Cell<SyncStatus>,
}

/// Cap for the device-level contacts list — mirrors
/// `app_core::contacts::MERGE_CAP` (the iCloud merge cap); kept as its own
/// constant here since local mutations (touch/name) don't go through the
/// merge function.
pub const CONTACTS_CAP: usize = 100;

/// A build+sign result awaiting the user's explicit "Broadcast" tap on the
/// universal confirm screen (26). `raw_hex`/`txid` are the byte-truth of
/// the signed tx (already decoded once by `show_confirm`'s
/// `summarize_signed_tx` call — stage B doesn't re-derive them, just POSTs
/// `raw_hex`). `payload` carries exactly what each `kind` needs to finish:
/// record-then-broadcast for the notebook path, or (for every other path)
/// the same fields its pre-existing async broadcast thread already closed
/// over, now deferred from "right after Sign" to "right after Broadcast".
///
/// Cloned (not taken) out of `State` at the Broadcast tap — `on_psbt_broadcast`
/// (the "psbt" kind's stage B) reads `State.signed_psbt` directly and
/// manages its own retry, so leaving this in place lets a failed PSBT POST
/// be retried by tapping Broadcast again. Every other kind drops it
/// (`on_confirm_broadcast` sets `pending_broadcast = None` once stage B
/// fires): the notebook kind's record is one-shot (its existing failure
/// path redirects to Activity/Rebroadcast instead), and the spending/mixed
/// kinds' failure path returns to compose (screen 6, draft intact) to
/// rebuild rather than re-POST possibly-stale signed bytes.
#[derive(Clone)]
pub struct PendingBroadcast {
    pub kind: &'static str, // "compose" | "compose-spending" | "compose-mixed" | "psbt" |
    // "sweep" | "consolidate" | "wconsol" | "spending-consolidate" | "bump" | "rebroadcast"
    pub raw_hex: String,
    pub txid: String,
    pub vsize: usize,
    /// The confirm screen's one-liner caption (`confirm-context`), e.g.
    /// "Public note · testnet4" / "Sweep to bc1q…" — computed by the
    /// caller (it knows things `summarize_signed_tx`'s byte-truth view
    /// deliberately doesn't, like the human note-kind label) and just
    /// carried through by `show_confirm`.
    pub context: String,
    pub return_screen: Route,
    pub payload: PendingPayload,
}

#[derive(Clone)]
pub enum PendingPayload {
    /// Notebook compose (`on_compose_send`'s keyed non-watch path): stage A
    /// built + signed via `compose::compose_note` (no store mutation).
    /// Stage B calls `compose::record_composed_note` + `save_store()` —
    /// exactly what `compose_and_record` used to do before its POST — then
    /// spawns the SAME broadcast worker pushing `NotebookComposeResult`.
    Compose {
        composed: app_core::compose::ComposedNote,
        /// The typed text, as sealed (Review shows it; zeroized on drop).
        text: Zeroizing<String>,
        private: bool,
        change_to: Option<String>,
        created_at: u64,
        to: Option<String>,
    },
    /// Spending-wallet-funded compose (`on_spending_compose_send`): already
    /// recorded nothing until broadcast success today, so stage B is just
    /// the pre-existing thread-spawn verbatim — this carries exactly the
    /// fields `SpendingComposeResult` needs minus `result`/`raw`/`txid`/
    /// `vsize` (those live on `PendingBroadcast` itself).
    ComposeSpending {
        /// The typed text, as sealed (Review shows it; zeroized on drop).
        text: Zeroizing<String>,
        private: bool,
        to: Option<String>,
        /// Multi-recipient (2+ only, empty for a self-note or an ordinary
        /// single-recipient directed note — same "empty means single"
        /// convention as `ComposedNote.recipients`/`NoteRecord.recipients`).
        recipients: Vec<String>,
        gift: u64,
        built_fee: u64,
        built_change: u64,
        spent_outpoints: Vec<(String, u32)>,
        change_index: u32,
        change_raw: String,
        source: FundingSource,
    },
    /// Mixed-source direct-broadcast compose (`on_compose_send_mixed`'s
    /// no-external-coin tail): same "nothing recorded until broadcast"
    /// shape as spending — stage B is the pre-existing thread-spawn
    /// verbatim.
    ComposeMixed {
        /// The typed text, as sealed (Review shows it; zeroized on drop).
        text: Zeroizing<String>,
        private: bool,
        to: Option<String>,
        /// Multi-recipient (2+ only) — see `ComposeSpending.recipients`.
        recipients: Vec<String>,
        gift: u64,
        built_fee: u64,
        built_change: u64,
        change_default: app_core::mixed::ChangeDefault,
        notebook_spent: Vec<app_core::store::OutPointRef>,
        spent_spending: Vec<(String, u32)>,
        /// Taproot CHANGE-chain coins ridden as inputs (unit 5, see
        /// `../plans/PLAN-graffito-app-taproot-change.md`) — same shape+timing
        /// as `SweepSnapshot.change_spent`: pruned from `State.change_coins`
        /// on broadcast success only (`apply_mixed_compose_result`).
        change_spent: Vec<(String, u32)>,
        payloads_len: usize,
        /// Recipient OUTPUT count (0 = self-note, 1 = ordinary directed
        /// note, 2+ = multi) — drives the change-vout arithmetic in
        /// `apply_mixed_compose_result`; was a `bool` before multi-
        /// recipient support, renamed since "present" no longer captures
        /// how many slots the recipient outputs occupy.
        recipient_count: usize,
        change_index: u32,
        spending_source: Option<FundingSource>,
    },
    /// External-wallet-funded / watch-only signed-PSBT path
    /// (`set_confirm_from_psbt` + `on_psbt_broadcast`): every bookkeeping
    /// field this needs (`State.signed_psbt`/`built_psbt`/`watch_note`/
    /// `watch_spend`) already lives in `State` untouched by the confirm
    /// screen's navigation, so stage B is the pre-existing
    /// `on_psbt_broadcast` body verbatim — this variant carries nothing.
    Psbt,
    /// Wallet-level sweep (`on_sweep_send`'s keyed self-paid tail → the
    /// (removed) sweep-confirm modal used to trigger `on_sweep`, kind
    /// "sweep"): build+sign already ran in stage A; stage B is the
    /// pre-existing `SWEEP_BROADCAST_RESULTS` thread-spawn, moved
    /// verbatim.
    Sweep { snap: SweepSnapshot },
    /// Single-notebook consolidate (`on_sweep_send`'s keyed self-paid
    /// tail, kind "consolidate") — same shape as `Sweep`.
    Consolidate { snap: ConsolidateSnapshot },
    /// Wallet-level consolidate (account picker "wconsol" mode — picking
    /// the destination row IS the trigger now, kind "wconsol").
    WConsol { snap: WConsolSnapshot },
    /// Spending-wallet consolidate ("Consolidate spending coins…", kind
    /// "spending-consolidate").
    SpendingConsolidate { snap: SpendingConsolidateSnapshot },
    /// Activity Speed-up (`on_act_bump_confirm`, kind "bump") — stage A
    /// runs the PURE `bump_*_build` halves only (zero-trace cancel: the
    /// store still points at the ORIGINAL pending tx until Broadcast);
    /// stage B applies the matching `record_bumped_*` mutation +
    /// `save_store()` FIRST (record-before-POST, exactly like the
    /// notebook-compose arm), re-arms `act_pending_ref`, and spawns the
    /// SAME broadcast worker pushing `ActBumpResult`.
    Bump { ref_id: String, fee: u64, new_rate: f64, bumped: BumpedBuild },
    /// Activity Rebroadcast (`on_act_retry`, kind "rebroadcast") — stage A
    /// already resolved the raw hex (locally cached, or via a worker
    /// fetch for chain-recovered/watch records with none cached); stage B
    /// is the pre-existing broadcast thread-spawn pushing `ActRetryResult`.
    Rebroadcast { ref_id: String },
}

/// A Speed-up's signed-but-not-yet-recorded replacement, built by the pure
/// `app_core::compose::bump_*_build` halves at stage A and applied by the
/// matching `record_bumped_*` at stage B's Broadcast tap. A note bump
/// carries the full [`app_core::compose::ComposedNote`] (its record step
/// also swaps the ledger change UTXO); a sweep/consolidate bump needs only
/// the bare signed tx.
#[derive(Clone)]
pub enum BumpedBuild {
    Note(app_core::compose::ComposedNote),
    Tx(app_core::notes_core::tx::NoteTx),
}

/// One wallet-consolidate session (Coins → "Consolidate into one coin…").
pub struct WConsol {
    /// (notebook index, spendable coins, their value) per source
    /// notebook — all within the ACTIVE account.
    pub sources: Vec<(u32, Vec<app_core::notes_core::tx::Utxo>, u64)>,
    pub dest_index: u32,
    pub dest_addr: String,
    pub rate: f64,
    pub fee: u64,
    pub vsize: u64,
}

/// Watch-mode compose in progress on the sign screen: everything needed
/// to record the (public) note after the externally signed broadcast.
pub struct WatchNote {
    pub text: String,
    pub recipient: Option<String>,
    /// Multi-recipient (2+ only) — see `PendingPayload::ComposeSpending.
    /// recipients`. Covers every path that ends up on the shared PSBT sign
    /// screen with a note payload: `on_compose_send`'s watch branch
    /// (self-funded), `on_fund_build`'s watch branch (externally funded),
    /// and `on_compose_send_mixed`'s external-wallet branch (a keyed mixed
    /// compose that routes through this same screen).
    pub recipients: Vec<String>,
    pub gift: u64,
    pub chunks: usize,
    pub fee: u64,
    pub change: u64,
    pub spent: Vec<app_core::store::OutPointRef>,
    /// Funding-unification M3: `Some("wallet:<label>")` when an external
    /// funding wallet paid (Activity's source pill); `None` for a watch
    /// identity's own-coin self-funded compose. Funding-unification UI
    /// rework: `Some("mixed")` for a keyed mixed-source compose whose
    /// selection included an external wallet.
    pub funded: Option<String>,
    /// True for a genuine watch identity's compose (drives the broadcast
    /// log's `private=false`/`watch=1`, both hardcoded before this field
    /// existed). False for a keyed mixed-source compose routed through the
    /// same sign screen — those keep their real `private` flag.
    pub is_watch: bool,
    /// The real private/public flag — only meaningful when `is_watch` is
    /// false (a genuine watch compose is always public, unconditionally).
    pub private: bool,
    /// Whether the built tx carries a separate dust-to-self output BEFORE
    /// change (funding-unification UI rework's mixed builder always adds
    /// one; a watch identity's self-funded compose never does — it already
    /// spends from self) — shifts the change output's vout by one.
    pub dust_to_self: bool,
    /// Taproot CHANGE-chain coins (chain 1) ridden as inputs by a keyed
    /// mixed compose that ALSO pulled an external funding wallet (unit-5
    /// follow-up): the change inputs are signed in-app before this note is
    /// handed to the external signer, but — like `WatchSpend.change_spent`
    /// (unit 6) — they must be pruned from `State.change_coins` on broadcast
    /// success (`record_watch_note`), or the next compose would re-offer an
    /// already-spent coin until the next chain-1 rescan. Empty for a genuine
    /// watch identity's public-note compose (its coin control never offers
    /// change coins) and for any selection without a change coin.
    pub change_spent: Vec<(String, u32)>,
}

pub struct WatchSpend {
    pub kind: &'static str, // "sweep" | "consolidate" | "bump"
    pub dest: String,
    pub dest_spk_hex: String,
    pub value: u64,
    pub fee: u64,
    pub inputs: Vec<app_core::store::TxInput>,
    /// Owning notebook index per input (parallel to `inputs`) — watch
    /// wallet-level spends span several notebooks (rev-3 follow-up 1):
    /// bookkeeping locks each input in ITS store and the TxRecord carries
    /// `input_indexes` so a later bump re-derives every leaf.
    pub input_indexes: Vec<u32>,
    /// Consolidate-to-notebook: the destination's receive index — the
    /// TxRecord (+ the new unconfirmed coin) lands in THAT store,
    /// mirroring the keyed wallet-consolidate bookkeeping. None = the
    /// record stays in the active store (sweeps leave the wallet; bumps
    /// ride their original record).
    pub dest_index: Option<u32>,
    /// (ref_id, is_note) of the record being replaced when kind == "bump".
    pub bump_ref: Option<(String, bool)>,
    /// (txid, vout) of any taproot CHANGE-chain (chain 1) coins riding as
    /// inputs (unit 6, see `../plans/PLAN-graffito-app-taproot-change.md`) —
    /// pruned from `State.change_coins` on broadcast success, same
    /// treatment `SweepSnapshot.change_spent` gives the keyed sweep.
    /// Non-empty makes the record non-bumpable (mirrors keyed CHANGE 2's
    /// `mixed_inputs`): the bump reconstruction (`fetch_tx_io`'s
    /// address→index resolver) only knows NOTEBOOK addresses, so it can't
    /// safely re-derive a chain-1 leaf — see `watch_bump_open`.
    pub change_spent: Vec<(String, u32)>,
}

pub struct WatchBump {
    pub ref_id: String,
    pub is_note: bool,
    pub txid: String,
    pub coins: Vec<WatchCoin>,
    pub outputs: Vec<(Vec<u8>, u64)>,
    pub old_fee: u64,
    pub vsize: u64,
}







impl State {
    /// Whether a key phrase / key is cached for the session (no Touch ID
    /// re-prompt). The material itself never leaves `State`.
    pub fn has_material(&self) -> bool {
        self.material.is_some()
    }

    /// Test-only borrow of the cached key material.
    #[doc(hidden)]
    pub fn material_for_test(&self) -> Option<&str> {
        self.material.as_ref().map(|m| m.as_str())
    }

    /// Test-only borrow of the staged (not yet confirmed) recovery phrase.
    #[doc(hidden)]
    pub fn pending_mnemonic_for_test(&self) -> Option<&str> {
        self.pending_mnemonic.as_ref().map(|m| m.as_str())
    }

    /// Drop (and so zeroize) the staged recovery phrase. Called on every exit
    /// from the create flow: the quiz pass, a successful activation of any
    /// other key (import, saved-key restore or auto-unlock, account-picker
    /// switch), an identity reset, and back from the backup words to Welcome.
    /// Never on navigation inside the create flow (backup words, quiz,
    /// regenerate), which still needs it.
    pub(crate) fn clear_pending_mnemonic(&mut self) {
        drop(self.pending_mnemonic.take());
        // The write-it-down grid holds the same words (`set_backup_words`);
        // both are wipe-on-drop types, so replacing them zeroizes the copy.
        self.view.ui.backup_words = Default::default();
        self.view.ui.backup_word_list = Default::default();
        // The quiz answer is three words of the same phrase.
        self.view.quiz.quiz_answer = Default::default();
    }

    /// Test-only borrow of the dice rolls (they ARE the seed).
    #[doc(hidden)]
    pub fn dice_rolls_for_test(&self) -> &str {
        self.dice_rolls.as_str()
    }

    /// Test-only borrow of the imported ML-KEM keypair.
    #[doc(hidden)]
    pub fn pq_imported_for_test(&self) -> Option<&app_core::notes_core::pq::MlKemKeypair> {
        self.pq_imported.as_ref()
    }

    /// The active identity, if any. (The field stays crate-private: it holds
    /// key material, so front ends read it through this borrow only.)
    pub fn identity(&self) -> Option<&AppIdentity> {
        self.ident.as_ref()
    }

    /// Per-identity, per-network store file — switching keys or accounts
    /// can never collide notebooks.
    pub fn store_path(&self) -> Option<PathBuf> {
        let fp = hex::encode(self.ident.as_ref()?.output_x());
        Some(
            self.data_dir
                .join(format!("store-{}-{}.json", self.network.as_str(), &fp[..8])),
        )
    }

    /// The Bitcoin-node base URL: the device-level Settings choice for this
    /// network, else the network default. Configured only through the Settings
    /// screen — no env override, so tests exercise the same path a user does.
    fn base_url(&self) -> Option<String> {
        self.node_urls
            .get(self.network.as_str())
            .cloned()
            .or_else(|| self.default_node_base(self.network))
    }

    /// The network-default node base. Unit tests never dial a public node:
    /// a flow test that switches to signet/mainnet (Settings pills) and
    /// activates would otherwise queue a REAL scan on the process-global
    /// `SCAN_LANE`, which (offline or sandboxed) blocks for the transport's
    /// 30 s timeouts and starves every later test that waits for the lane to
    /// go idle. Tests that want a node set `node_urls` explicitly.
    pub fn default_node_base(&self, network: Network) -> Option<String> {
        if self.offline_default_node {
            return None;
        }
        app_core::chain::default_base(network).map(String::from)
    }

    /// The custom block-explorer base for this network (Settings), or None for
    /// the network default — see [`explorer_tx_url`].
    fn explorer_base(&self) -> Option<String> {
        self.explorers.get(self.network.as_str()).cloned()
    }

    /// Whether the "Save credentials" switch is ON for `network` — default
    /// true (an absent config key preserves today's unconditional-Keychain
    /// behavior; only an explicit `false` opts a network out). Plan §2.4 /
    /// U10. Delegates to the free function so the default-true rule is
    /// testable without constructing a `State`.
    fn core_rpc_should_persist(&self, network: Network) -> bool {
        core_rpc_persist_default_true(&self.core_rpc_save_creds, network.as_str())
    }

    pub fn save_store(&self) {
        if let (Some(s), Some(p)) = (&self.store, self.store_path()) {
            save_store_file(&*self.host, s, &p);
        }
    }

    /// Device-level contacts file (NOT per-identity — see `State.contacts`).
    fn contacts_path(&self) -> PathBuf {
        self.data_dir.join("contacts.json")
    }

    /// This device's full synced state (contacts + tombstones) — the
    /// `app_core::contacts::ContactState` `save_contacts`/the merge paths
    /// operate on.
    fn contact_state(&self) -> app_core::contacts::ContactState {
        app_core::contacts::ContactState {
            contacts: self.contacts.clone(),
            tombstones: self.tombstones.clone(),
        }
    }

    /// Persist `contacts.json` (contacts + tombstones) and mirror it into
    /// iCloud's KV store (a no-op off Apple platforms, or when the OS
    /// entitlement/iCloud account isn't available — see
    /// `icloud::save_blob`). Only WRITES the KV blob when this device's
    /// serialized state actually differs from what's already there, to
    /// avoid needless sync churn between two devices that just merged the
    /// same result.
    ///
    /// Sync-status UI (2026-07-20): every call stamps `self.last_sync` with
    /// what actually happened, since `synchronize()`'s `BOOL` is the only
    /// ground truth the OS gives us that a push reached iCloud (see
    /// `icloud::save_blob`'s doc). Three cases: (1) the blob changed and
    /// `save_blob` ran — its return value IS the verdict; (2) the blob
    /// changed but iCloud is simply unavailable (never reaches `save_blob`
    /// at all, same verdict either way); (3) the blob was UNCHANGED, so no
    /// write happens here at all — that's still a legitimate "in sync"
    /// state as long as iCloud is available, not an error, so it maps to
    /// `Ok`/`Failed` purely off `icloud::available()`.
    fn save_contacts(&self) {
        let state = self.contact_state();
        // LOCAL file keeps the FULL state (unchanged) — every contact, synced flag included.
        if let Ok(json) = serde_json::to_string_pretty(&state) {
            let _ = std::fs::write(self.contacts_path(), json);
        }
        // iCloud gets ONLY the opt-in subset (synced==true contacts + all tombstones).
        let synced = state.synced_only();
        let blob = app_core::contacts::serialize_contacts_blob(&synced);
        let status = if self.host.icloud_load_blob().as_deref() != Some(blob.as_str()) {
            let accepted = self.host.icloud_save_blob(&blob);
            println!("cb: icloud-contacts synced n={}", synced.contacts.len());
            accepted || self.host.icloud_available()
        } else {
            self.host.icloud_available()
        };
        self.last_sync.set(if status { SyncStatus::Ok } else { SyncStatus::Failed });
    }

    /// Device-level contacts, Prime rules: front = latest use, dedupe by
    /// (address, network), cap [`CONTACTS_CAP`]; naming does not bump
    /// recency. Same shape as the old per-notebook `Store::touch_contact`,
    /// just scoped to the whole device (and every network on it) now.
    ///
    /// Identity is (address, network), NOT address alone — testnet4 and
    /// signet share the `tb1…` HRP, so the same address string can be two
    /// genuinely different contacts. This always stamps the address with
    /// the ACTIVE network (`self.network`) at touch time. The existing-
    /// entry match is a bit looser than a strict tuple match, though: it
    /// also matches a LEGACY untagged entry (`network == ""`, from before
    /// this field shipped) for the same address, so touching an old
    /// contact again upgrades it in place (tags it, keeps its name) rather
    /// than leaving a stale blank-tagged duplicate beside a new one.
    ///
    /// Contacts-tombstones (2026-07-20): stamps `updated_at = now_ms()`
    /// and drops any tombstone for this `(address, network)` — re-adding/
    /// touching a contact is an intentional resurrection, and its fresh
    /// `updated_at` is by construction newer than any prior deletion, so
    /// the stale tombstone must not survive to fight the next merge.
    fn touch_contact(&mut self, address: &str) {
        let net = self.network.as_str().to_string();
        let existing = self
            .contacts
            .iter()
            .position(|c| c.address == address && (c.network == net || c.network.is_empty()))
            .map(|i| self.contacts.remove(i));
        let name = existing.as_ref().map(|c| c.name.clone()).unwrap_or_default();
        // Preserve the opt-in sync flag across a re-touch — recency bumps
        // must never silently flip a contact's iCloud-sync opt-in either
        // way. A brand-new contact defaults unsynced (serde-default).
        let synced = existing.as_ref().map(|c| c.synced).unwrap_or(false);
        // Preserve a contact's shared PQ key across a re-touch too — a
        // recency bump (e.g. picking them again in compose) must not lose
        // an ML-KEM key set via Contacts, exactly like `synced` above.
        let mlkem_ek = existing.as_ref().and_then(|c| c.mlkem_ek.clone());
        self.contacts.insert(
            0,
            app_core::store::Contact {
                address: address.to_string(),
                name,
                network: net.clone(),
                updated_at: now_ms(),
                synced,
                mlkem_ek,
            },
        );
        self.contacts.truncate(CONTACTS_CAP);
        self.tombstones
            .retain(|t| !(t.address == address && (t.network == net || t.network.is_empty())));
    }

    /// Same (address, network-or-legacy-blank) match as `touch_contact` —
    /// the rename dialog always opens from a network-filtered picker row,
    /// so "the entry this address means on the active network" is
    /// unambiguous even if the same address string also exists as a
    /// distinct contact on another network. Stamps `updated_at` and clears
    /// any tombstone, same reasoning as `touch_contact`.
    fn name_contact(&mut self, address: &str, name: &str, synced: bool) {
        let net = self.network.as_str().to_string();
        if let Some(c) = self
            .contacts
            .iter_mut()
            .find(|c| c.address == address && (c.network == net || c.network.is_empty()))
        {
            c.name = name.to_string();
            c.updated_at = now_ms();
            c.synced = synced;
        }
        self.tombstones
            .retain(|t| !(t.address == address && (t.network == net || t.network.is_empty())));
    }

    /// Same (address, network-or-legacy-blank) match as `touch_contact` —
    /// removes only the ACTIVE network's entry for this address, never a
    /// same-string contact that belongs to a different network.
    ///
    /// Contacts-tombstones (2026-07-20): deletion is now a first-class
    /// synced event, not just an absence — records/refreshes a
    /// `Tombstone { address, network: <active>, deleted_at: now_ms() }`
    /// so the other device drops its own (older) copy of this contact on
    /// the next merge instead of resurrecting it here. Re-deleting an
    /// already-tombstoned contact just bumps the timestamp (harmless,
    /// idempotent).
    fn remove_contact(&mut self, address: &str) {
        let net = self.network.as_str().to_string();
        self.contacts
            .retain(|c| !(c.address == address && (c.network == net || c.network.is_empty())));
        let now = now_ms();
        match self.tombstones.iter_mut().find(|t| t.address == address && t.network == net) {
            Some(t) => t.deleted_at = now,
            None => self.tombstones.push(app_core::contacts::Tombstone {
                address: address.to_string(),
                network: net,
                deleted_at: now,
            }),
        }
    }

    /// The `nLockTime` to build the next transaction with (anti-fee-sniping):
    /// the active store's policy resolved against the height it last scanned
    /// to. No store loaded (watch/PSBT flows before activate) falls back to 0,
    /// the same "we don't know a height" answer `LockTimePolicy::Tip` gives —
    /// never a guess, since a locktime in the FUTURE makes the transaction
    /// non-final and gets it rejected from the mempool.
    fn lock_time(&self) -> u32 {
        self.store.as_ref().map(|st| st.lock_time()).unwrap_or(0)
    }

    /// The resolved `nLockTime` override, if the compose/sweep panel set
    /// one THIS session — `None` when no override is active, meaning the
    /// caller should fall back to `lock_time()`. Resolved against the same
    /// tip `lock_time()` itself uses, so an override of `LockTimePolicy::Tip`
    /// (picking "Chain height" explicitly) behaves identically to leaving
    /// the device default alone.
    fn lock_time_override_value(&self) -> Option<u32> {
        self.tx_lock_time_override.map(|policy| {
            let tip = self.store.as_ref().and_then(|s| u32::try_from(s.tip_height).ok());
            policy.resolve(tip)
        })
    }

    /// The `nLockTime` THIS build should actually use: the per-tx override
    /// if the compose/sweep panel set one, else the device default
    /// (`lock_time()`) — every non-`ComposeRequest` builder call site
    /// (spending-wallet/mixed/watch compose, keyed + watch sweep/
    /// consolidate, watch bump) reads this instead of calling `lock_time()`
    /// directly, so the override reaches every path the panel is shown on.
    fn effective_lock_time(&self) -> u32 {
        self.lock_time_override_value().unwrap_or_else(|| self.lock_time())
    }

    /// Drop any per-tx locktime override — called every time a compose or
    /// sweep/consolidate flow is (re)opened, so the panel always starts
    /// from the device default and an override can never survive past the
    /// screen it was set on.
    fn reset_tx_lock_time_override(&mut self) {
        self.tx_lock_time_override = None;
    }

    /// The tip height to hand `ConfirmCtx.tip_height` — `None` when there's
    /// no store loaded OR it has never scanned (`tip_height == 0`, the
    /// fresh-`Store::new` default), same "never guess" filter
    /// `locktime_caption` already applies to its own caption. A confirm
    /// screen reached with a genuine tip of 0 is not realistically
    /// reachable (building a tx needs a scanned UTXO set first), so this
    /// only ever suppresses the warning on an honestly-unknown tip, never
    /// a real one.
    fn confirm_tip_height(&self) -> Option<u32> {
        self.store.as_ref().and_then(|s| u32::try_from(s.tip_height).ok()).filter(|h| *h > 0)
    }

    /// The exact `serde_json::Value` `save_config` writes to `config.json`
    /// — extracted to its own method (rather than inlined in `save_config`)
    /// so a test can assert on the REAL production payload instead of a
    /// hand-built mirror that can silently drift from it (U10 review fix:
    /// a mirror-based test kept passing after `save_config` was edited, in
    /// a review experiment, to leak `core_rpc_session_creds` in plaintext
    /// under a new key — see `core_rpc_settings_tests::
    /// config_payload_never_carries_session_credentials`). Deliberately
    /// does NOT take `core_rpc_session_creds` as a parameter anywhere in
    /// this list — the absence is what keeps it out.
    pub fn config_payload(&self) -> serde_json::Value {
        let mut payload = serde_json::json!({
            "network": self.network.as_str(),
            "account": self.account,
            "index": self.nb_index,
            "nodes": self.node_urls,
            "explorers": self.explorers,
            "core_rpc_save_creds": self.core_rpc_save_creds,
            "chunk": self.chunk,
            "terms_accepted": self.terms_accepted,
            "auto_unlock": self.auto_unlock,
            "locktime": self.lock_time_policy,
            "pq_level": self.pq_level,
            "pq_pw_cost": self.pq_pw_cost.as_str(),
            // "pq_mlkem_off" (top-level) is GONE — superseded by
            // "compose.pq_mlkem_off" below (plans/PLAN-graffito-compose-simplify.md).
            // `boot::compose_defaults_from_config` migrates a legacy value on
            // load; once resaved through this function it never comes back.
            "compose": self.compose_defaults.to_json(),
        });
        // Only a choice the user made; absent = "use the build default".
        if let Some(on) = self.block_screenshots_saved {
            payload["block_screenshots"] = serde_json::Value::Bool(on);
        }
        payload
    }

    fn save_config(&self) {
        let _ = std::fs::write(self.data_dir.join("config.json"), self.config_payload().to_string());
    }

    /// Test-only full `State` builder — every field the config-payload
    /// tests don't care about gets the same inert default `run()`'s own
    /// boot literal uses (`None`/empty/`false`), so a fresh test `State`
    /// behaves like a just-booted app with no identity loaded. Only the
    /// fields `config_payload` (or a test wanting to poke at them) reads
    /// are parameters. Kept out of production builds entirely.
    pub fn stub(
        host: Arc<dyn Host>,
        network: Network,
        node_urls: HashMap<String, String>,
        explorers: HashMap<String, String>,
        core_rpc_save_creds: HashMap<String, bool>,
        core_rpc_session_creds: HashMap<String, (String, Zeroizing<String>)>,
    ) -> State {
        // Hermetic by construction: a stub State (headless tests) must never
        // reach the developer's real keychain, whichever handler a test runs
        // and whether or not GRAFFITO_KEYCHAIN_MEMORY is set.
        graffito_platform::force_memory_keychain();
        State {
            data_dir: PathBuf::new(),
            network,
            account: 0,
            nb_index: 0,
            node_urls,
            explorers,
            core_rpc_save_creds,
            core_rpc_session_creds,
            core_rpc_migrate_pending: std::collections::HashSet::new(),
            chunk: None,
            lock_time_policy: Default::default(),
            // Per-tx locktime override: always None in a stub. This builder
            // enumerates every `State` field on purpose, so a new field is a
            // COMPILE error here rather than a silently-defaulted one — which
            // is how this merge (per-tx locktime × the core-rpc config_payload
            // tests) surfaced at all.
            tx_lock_time_override: None,
            ident: None,
            store: None,
            home_notes_shown: NOTES_WINDOW,
            only_senders: HashMap::new(),
            unaccepted: Default::default(),
            settled_route: Route::default(),
            view: Default::default(),
            pushed: Default::default(),
            effects: Vec::new(),
            poster: pending::Poster::detached(),
            host,
            offline_default_node: true,
            fees: None,
            usd: None,
            fees_fetched_at: None,
            fees_inflight: None,
            fees_fetch_gen: 0,
            fees_failed: false,
            fees_node: None,
            fees_no_estimate: false,
            fees_inflight_since: None,
            bump_after_fees: None,
            to_address: None,
            to_addresses_extra: Vec::new(),
            picking_extra: false,
            pq_passphrase_verified: false,
            pq_pw_cost: app_core::notes_core::pq::PwCost::DEFAULT,
            pq_mlkem_user_off: false,
            compose_defaults: ComposeDefaults::default(),
            compose_overrides: std::collections::HashSet::new(),
            pq_passphrase_generated: None,
            pq_recipient_cache: None,
            pq_level: app_core::passphrase::MlKemLevel::DEFAULT,
            pq_imported: None,
            pq_pending_replace: None,
            selected_coins: Vec::new(),
            coins_overridden: false,
            consolidate_coins: false,
            material: None,
            core_rpc_watch: Vec::new(),
            icloud_backup: false,
            terms_accepted: false,
            auto_unlock: false,
            block_screenshots: false,
            block_screenshots_saved: None,
            saved_key_present: false,
            welcome_answers: 0,
            create_replace_ack: CreateReplaceAck::None,
            boot_check_pending: false,
            welcome_busy: WelcomeBusy::Idle,
            held_create: Vec::new(),
            pending_import: None,
            pending_mnemonic: None,
            dice_rolls: Zeroizing::new(String::new()),
            new_word_count: 12,
            quiz_indices: Vec::new(),
            compose_oversize: false,
            compose_fold_shown: 0,
            mixed_est_shown: None,
            funding: None,
            funding_coins: Vec::new(),
            funding_change_index: 0,
            built_psbt: None,
            ur_frames: Vec::new(),
            signed_psbt: None,
            funding_wallets: Vec::new(),
            active_funding_id: None,
            watch_spend: None,
            watch_bump: None,
            watch_note: None,
            notebooks: None,
            notebooks_fp8: None,
            nb_addrs: Vec::new(),
            xacct_addrs: Vec::new(),
            discovery_pending: false,
            wconsol: None,
            reveal_formats: None,
            spending_capable: false,
            spending_source: None,
            spending_coins: Vec::new(),
            spending_scanned: false,
            change_coins: Vec::new(),
            change_coins_ctx: None,
            last_scan_paths: None,
            scan_partial_new: 0,
            pending_spending_sweep_index: None,
            mixed_selected: Vec::new(),
            payfrom_expanded_source: String::new(),
            nb_expanded: false,
            sp_expanded: false,
            payfrom_active_source: String::new(),
            payfrom_wallet_coins: std::collections::HashMap::new(),
            payfrom_aligning: false,
            change_choice: String::new(),
            compose_busy: false,
            act_pending_ref: None,
            funding_act: None,
            funding_act_gen: 0,
            payfrom_scan: None,
            payfrom_scan_gen: 0,
            refresh_scan: None,
            refresh_scan_gen: 0,
            bump_fetch: None,
            bump_fetch_gen: 0,
            payfrom_manual: false,
            wallet_tx_busy: false,
            scan_gate: app_core::scan_gate::ScanGate::new(),
            pending_broadcast: None,
            contacts: Vec::new(),
            tombstones: Vec::new(),
            last_sync: std::cell::Cell::new(SyncStatus::Unknown),
        }
    }

    fn save_funding_wallets(&self) {
        if let Ok(json) = serde_json::to_string_pretty(&self.funding_wallets) {
            let _ = std::fs::write(self.data_dir.join("funding-wallets.json"), json);
        }
    }

    /// The notebook index file of the active identity: keyed by the BIP-32
    /// master fingerprint so every account's notebook shares one index (and
    /// switching identities can never mix indexes).
    fn notebooks_path(&self) -> Option<PathBuf> {
        let fp8 = self.notebooks_fp8.as_ref()?;
        Some(self.data_dir.join(format!("notebooks-{}-{}.json", self.network.as_str(), fp8)))
    }

    fn save_notebooks(&self) {
        if let (Some(ix), Some(p)) = (&self.notebooks, self.notebooks_path()) {
            let _ = ix.save(&p);
        }
    }

    /// Persist a spending-wallet mutation to its ACCOUNT-level home
    /// (funding-unification M3.1): copy the active store's runtime
    /// `spending` cache into the notebooks index entry for the active
    /// account, then save it — so every OTHER notebook of the account
    /// picks up the change the next time it activates (they share ONE
    /// section; see `app_core::notebooks::SpendingSection`). Callers
    /// mutate `store.spending` via the usual `Store::spending_*` methods
    /// FIRST, then call this instead of (or beside) `save_store()`.
    fn save_spending(&mut self) {
        let Some(section) = self.store.as_ref().map(|s| s.spending.clone()) else { return };
        let account = self.account;
        if let Some(ix) = self.notebooks.as_mut() {
            ix.set_spending(account, section);
        }
        self.save_notebooks();
    }

    /// A notebook's display name: its local name, else the 1-based default
    /// "Notebook <index+1>" (never empty — rows and the home title read
    /// this). Every notebook is created named, so the fallback only covers
    /// entries written before that rule.
    fn notebook_display_name(&self, index: u32) -> String {
        let named = self
            .notebooks
            .as_ref()
            .and_then(|ix| ix.get(self.account, index))
            .map(|m| m.name.clone())
            .unwrap_or_default();
        if !named.is_empty() {
            return named;
        }
        app_core::notebooks::default_name(index)
    }

    /// The store file of another (not necessarily active) notebook.
    fn store_path_for(&self, address_output_x_fp8: &str) -> PathBuf {
        self.data_dir
            .join(format!("store-{}-{}.json", self.network.as_str(), address_output_x_fp8))
    }

pub fn activate(&mut self, material_str: &str, persist: bool) -> Result<(), String> {
    let st = self;
    let material =
        parse_key_material(material_str, st.network).map_err(|e| e.to_string())?;
    let ident =
        realize(&material, st.network, st.account, st.nb_index).map_err(|e| e.to_string())?;
    if persist {
        // Overwrites any existing entry — including one the user just chose to
        // ignore at the "Restore saved key" door. Safe by construction: the
        // two-phase write never leaves the device without a copy (audit H1).
        keychain::store_secret_protected(KEYCHAIN_ACCOUNT, material_str.trim(), st.icloud_backup)?;
        // Saving a key IS the opt-in for automatic unlock, same as restoring
        // one — from here launches unlock on their own (after the first frame).
        st.saved_key_present = true;
        if !st.auto_unlock {
            st.auto_unlock = true;
            st.save_config(); // or the opt-in dies with the process
        }
    }
    st.material = Some(Zeroizing::new(material_str.trim().to_string()));
    // U7 (Bitcoin Core RPC ranged-watch wiring): (re)computed HERE, the
    // established choke point for every (identity, account, network)
    // change (boot, import, restore, network switch, account switch —
    // `activate()` is the sole place all of those funnel through), so the
    // account-level EC derivation this does runs once per such change
    // rather than on every one of `open_client_watched`'s call sites.
    // Cheap to always compute regardless of the active backend — it's only
    // READ when `open_client_watched` finds a Core transport underneath.
    st.core_rpc_watch =
        app_core::chain::identity_watch_descriptors(material_str.trim(), st.network, st.account);
    // Funding-unification M3: the spending wallet is per (identity,
    // account) — reset session state on every activate() (boot, network/
    // account switch, identity reset→reimport) and recompute capability
    // from the fresh material. Cheap: no chain call, just a key-type check.
    st.spending_capable = app_core::spending::can_derive_spending(&material);
    st.spending_source = None;
    st.spending_coins.clear();
    st.spending_scanned = false;
    // Home's notes-list window (history-scaling): activate() is the sole
    // choke point for every notebook/account/network/identity switch —
    // an expanded list from the PREVIOUSLY active notebook must never
    // leak into a freshly opened one, so every activation starts
    // collapsed again (see `update_home_notes`).
    st.home_notes_shown = NOTES_WINDOW;
    // Taproot change-chain coins are per (identity, account, network) — but
    // UNLIKE the spending wallet above, they must survive a mere notebook
    // switch WITHIN the same context: they're account-level (shared by every
    // notebook of the account) and no wallet-stores rescan follows a plain
    // notebook open, so wiping them here left the compose Pay-from panel
    // unable to offer change coins (unit 7 regtest e2e caught this). Clear
    // ONLY when the (fp8, network, account) context actually changes — a
    // genuine identity/account/network switch; a same-context re-activation
    // keeps the last scan's coins until the next wallet-stores refresh
    // replaces them (its `(fp8,network,account)` staleness guard still drops
    // any result from the wrong context).
    let change_ctx = index_fp8(&material, st.network)
        .ok()
        .map(|fp8| (fp8, st.network, st.account));
    if st.change_coins_ctx != change_ctx {
        st.change_coins.clear();
        st.change_coins_ctx = None;
    }
    let fp = hex::encode(ident.output_x());
    let path = st
        .data_dir
        .join(format!("store-{}-{}.json", st.network.as_str(), &fp[..8]));
    let store_existed = path.exists();
    let mut store = Store::load(&path).unwrap_or_else(|_| Store::new(&ident.output_x(), st.network));
    // Migrate a legacy per-identity node URL (shipped as `esplora`) into the
    // device-level per-network config, then drop it from the store. Only if
    // this network has no node set yet, so a real config choice always wins.
    if let Some(url) = store.node_url.take() {
        st.node_urls.entry(st.network.as_str().to_string()).or_insert(url);
    }
    // The note-size limit is a device-level Settings choice: apply it to
    // whichever notebook is being activated (stores of users who never
    // touched the pill keep their own value).
    if let Some(c) = st.chunk {
        store.chunk_size = c;
    }
    store.lock_time = st.lock_time_policy;
    println!(
        "cb: identity kind={} account={} index={} network={} address={}",
        ident.kind,
        ident.account,
        ident.index,
        st.network.as_str(),
        ident.address
    );
    // Notebook index: load (or start) this identity's per-account
    // index→name/archive map (v1 accounts-as-notebooks files migrate on
    // load) and rebuild the (index, address) cache — for the ACTIVE
    // account — the notebook list + sender labels read. Notebooks are
    // created DELIBERATELY (the name-first dialog, an import's account
    // pick — via ensure_notebook); activate() itself adds one only for:
    //   * migration: a pre-notebooks install (no index file yet, but this
    //     leaf already has a store on disk) becomes notebook "Main"
    //     (the one notebook that does not take the default name);
    //   * non-multi-notebook identities (WIF/hex): exactly one intrinsic
    //     notebook — nothing to choose, nothing to create.
    // Saving the (possibly empty) index on first touch marks the identity
    // as initialized, so later boots respect an emptied list.
    let fp8 = index_fp8(&material, st.network).map_err(|e| e.to_string())?;
    let ix_path = st
        .data_dir
        .join(format!("notebooks-{}-{}.json", st.network.as_str(), fp8));
    let index_existed = ix_path.exists();
    let mut ix = NotebookIndex::load(&ix_path).unwrap_or_default();
    let migrate = !index_existed && store_existed;
    let mut dirty = !index_existed;
    if (migrate || !material.is_multi_notebook()) && ix.ensure(ident.account, ident.index) {
        if migrate {
            ix.rename(ident.account, ident.index, app_core::notebooks::FIRST_NOTEBOOK_NAME);
        }
        dirty = true;
    }
    if dirty {
        let _ = ix.save(&ix_path);
    }
    st.nb_addrs = ix
        .books(st.account)
        .iter()
        .filter_map(|m| {
            realize(&material, st.network, st.account, m.index)
                .ok()
                .map(|i| (m.index, i.address.clone(), hex::encode(&i.output_x()[..4])))
        })
        .collect();
    // Cross-account self labels (rev-3 follow-up 3, Sal 2026-07-12):
    // realize every OTHER account's listed notebooks into an
    // address → account map, so sender_label can say "Self · account N"
    // for directed notes between our own accounts. Cheap — the index file
    // lists exactly what to derive.
    st.xacct_addrs = ix
        .accounts
        .iter()
        .filter(|a| a.account != st.account)
        .flat_map(|a| a.notebooks.iter().map(move |m| (a.account, m.index)))
        .filter_map(|(acct, idx)| {
            realize(&material, st.network, acct, idx).ok().map(|i| (acct, i.address.clone()))
        })
        .collect();
    // Gap discovery is due when this identity's index file is FRESH for
    // multi-notebook material (a seed re-import; rev-3 follow-up 2). The
    // probe itself runs later on a worker thread (maybe_start_discovery)
    // — NEVER here: activate() sits on the iOS-watchdogged launch path.
    if !index_existed && material.is_multi_notebook() {
        st.discovery_pending = true;
    }
    // Funding-unification M3.1: stamp the RUNTIME spending cache from the
    // ACCOUNT-level section in the notebooks index — every notebook of
    // this account (this one included) shares it, so re-activating any of
    // them always reads the same enabled flag / indexes / used list.
    store.spending = ix.spending_for(st.account);
    st.notebooks_fp8 = Some(fp8);
    st.notebooks = Some(ix);
    // A different notebook / key: an "only these senders" filter is per
    // notebook and dies with a notebook that is gone, and the previous
    // note's text must not stay in the Note view.
    let known: Vec<String> = st.nb_addrs.iter().map(|(_, a, _)| a.clone()).collect();
    st.only_senders.retain(|addr, _| known.contains(addr));
    if st.ident.as_ref().map(|i| i.address.as_str()) != Some(ident.address.as_str()) {
        st.clear_note_secrets();
    }
    st.ident = Some(ident);
    st.store = Some(store);
    st.save_store();
    st.save_config();
    // The key-lost state ends only here: a new identity was created or
    // imported AND its key saved (`persist`, after `store_secret_protected`
    // succeeded and the whole activation went through). A plain
    // re-activation (notebook / account / network switch, a restore of
    // material already in hand) leaves it, and no status update touches it.
    // A new identity is active: whatever was acknowledged before is about a
    // wallet that is no longer the one on screen.
    st.create_replace_ack = CreateReplaceAck::None;
    if persist {
        st.end_key_lost();
    }
    Ok(())
}

/// Leave the key-lost state: the published flag and its copy, and the
/// State-only create acknowledgement with them (it must never outlive the
/// state it acknowledged).
pub(crate) fn end_key_lost(&mut self) {
    self.view.onboarding.clear_key_lost();
    self.create_replace_ack = CreateReplaceAck::None;
    self.settle_create_guard();
}

/// A boot check of the saved wallet is about to run (the auto-unlock, or the
/// presence probe when not opted in): until its result arrives
/// (`apply_unlock_result` / `apply_saved_key_probe`) the saved wallet counts
/// as present (see [`State::create_replaces_saved`]). Sets a flag only; no
/// keychain call. Both boot paths (the driver's `startup`, the Slint `run()`)
/// call it in both branches. Inside that window a create door is held, not
/// run ([`State::create_refused_or_held`], released by
/// [`State::release_held_create`] when the answer lands; `welcome_busy` is
/// published meanwhile) and an acknowledgement is ignored.
pub fn begin_boot_saved_key_check(&mut self) {
    self.boot_check_pending = true;
    self.settle_create_guard();
}

/// The boot presence probe answered (auto-unlock off): publish whether the
/// "Continue with saved key" door shows, and end the boot check.
pub fn apply_saved_key_probe(&mut self, found: bool) {
    self.boot_check_pending = false;
    self.view.onboarding.saved_key_present = found;
    self.release_held_create();
}

/// Whether a create would replace a saved wallet on this phone: the saved
/// wallet was found (the boot probe or the restore door write the view
/// field, `activate` with `persist` and the unlock results the State field),
/// the boot auto-unlock has not answered yet, or the saved wallet's key is
/// reported lost. Every input is already known without a keychain call.
pub(crate) fn create_replaces_saved(&self) -> bool {
    let o = &self.view.onboarding;
    o.key_lost || o.saved_key_present || self.saved_key_present || self.boot_check_pending
}

/// Publish [`State::create_replaces_saved`] (`OnboardingView::create_replaces_saved`
/// and its copy) and drop an acknowledgement the guard no longer covers.
/// Runs before every publish (the driver's `settle_screens`, Slint's
/// `sync_out`), so the client's dialog and the shell's refusal follow the
/// same predicate.
pub fn settle_create_guard(&mut self) {
    let applies = self.create_replaces_saved();
    if !applies && self.create_replace_ack != CreateReplaceAck::None {
        println!("cb: create acknowledge-replace cleared");
        self.create_replace_ack = CreateReplaceAck::None;
    }
    self.view.onboarding.set_create_replaces_saved(applies);
    self.view.onboarding.create_guard_pending = self.boot_check_pending;
    // The replace confirmation belongs to Welcome: a create that ran, or any
    // other way off Welcome, closes it (Slint's own confirm and cancel also
    // zero it). A create held during the boot check dies the same way: any
    // published state off Welcome means the user moved on, and a tap on a
    // screen they have since left must never replay when the check answers.
    if self.view.ui.screen != Route::Onboarding {
        self.view.onboarding.pending_create_words = 0;
        self.drop_held_create();
    }
    self.view.onboarding.welcome_busy = self.welcome_busy != WelcomeBusy::Idle;
}

/// The create guard: while [`State::create_replaces_saved`] holds, a create
/// runs only after `CreateAcknowledgeReplace` (the user saw that a new wallet
/// replaces the saved one); while key-lost, only an acknowledgement given in
/// the key-lost state counts. `true` means refused: the caller returns at
/// once and changes nothing. Evaluated from the source fields, never from
/// the published flag.
pub(crate) fn create_refused(&self) -> bool {
    if self.view.onboarding.key_lost {
        if self.create_replace_ack != CreateReplaceAck::KeyLost {
            println!("cb: door-create refused key-lost");
            return true;
        }
        return false;
    }
    if self.create_replaces_saved() && self.create_replace_ack == CreateReplaceAck::None {
        println!("cb: door-create refused saved-wallet");
        return true;
    }
    false
}

/// Whether the pending boot check is the ONLY thing guarding a create: no
/// saved wallet is known yet, no key-lost, no acknowledgement. A create door
/// tapped now is held ([`State::create_refused_or_held`]), not dropped.
fn only_boot_check_guards(&self) -> bool {
    let o = &self.view.onboarding;
    self.boot_check_pending
        && !(o.key_lost || o.saved_key_present || self.saved_key_present)
        && self.create_replace_ack == CreateReplaceAck::None
}

/// The create doors' guard: exactly [`State::create_refused`], except that a
/// create guarded ONLY by the pending boot check is HELD instead of dropped,
/// so a tap in the ~700 ms before the check answers is never lost. Holding
/// runs nothing and leaves the view as it was, except `welcome_busy`, which
/// stays set until the hold is answered ([`State::release_held_create`],
/// [`State::drop_held_create`]); [`State::answer_welcome`] sees
/// `WelcomeBusy::Held` and neither counts nor clears. `true` means the
/// caller returns at once.
pub(crate) fn create_refused_or_held(&mut self, step: HeldCreate) -> bool {
    if self.only_boot_check_guards() {
        println!("cb: door-create held boot-check");
        self.held_create = vec![step];
        self.welcome_busy = WelcomeBusy::Held;
        return true;
    }
    self.create_refused()
}

/// Answer held actions without running them: one `welcome_answers` bump
/// each (each was sent as its own action) and Welcome is no longer busy. A
/// held `DoorCreateWithSalt` that will not run takes the typed salt with it
/// (the user's own randomness must not wait in the view for a later create).
fn answer_held(&mut self, held: &[HeldCreate]) {
    self.welcome_busy = WelcomeBusy::Idle;
    if held.iter().any(|h| matches!(h, HeldCreate::Salt(_))) {
        self.view.backup_words.entropy_salt = "".into();
    }
    for _ in held {
        self.welcome_answered();
    }
}

/// Forget a held create because the user moved on (a reset, or any publish
/// off Welcome from [`State::settle_create_guard`]): it must never fire
/// later. The held actions are answered, so busy ends.
pub(crate) fn drop_held_create(&mut self) {
    if !self.held_create.is_empty() {
        println!("cb: door-create held dropped");
        let held = std::mem::take(&mut self.held_create);
        self.answer_held(&held);
    }
}

/// The boot check answered (`apply_saved_key_probe`, `apply_unlock_result`):
/// release a create held meanwhile, exactly once. Still on Welcome with no
/// saved wallet, it replays through the doors' own handlers (and guard) and
/// each step is answered by [`State::answer_welcome`]. With a saved wallet
/// (found, an unlock that failed, key-lost) it never runs: the replace
/// confirmation opens for its word count (`pending_create_words`) and the
/// held actions are answered; only the user's acknowledgement plus a new
/// create gets past the guard. Off Welcome (the unlock opened the saved
/// wallet) it is dropped. No keychain call.
pub(crate) fn release_held_create(&mut self) {
    if self.boot_check_pending || self.held_create.is_empty() {
        return;
    }
    let held = std::mem::take(&mut self.held_create);
    if self.view.ui.screen != Route::Onboarding {
        println!("cb: door-create held dropped");
        self.answer_held(&held);
        return;
    }
    if self.create_replaces_saved() {
        match held.first().and_then(HeldCreate::words) {
            Some(w @ (12 | 18 | 24)) => {
                println!("cb: door-create held confirm");
                self.view.onboarding.pending_create_words = w;
            }
            _ => println!("cb: door-create held dropped"),
        }
        self.answer_held(&held);
        return;
    }
    println!("cb: door-create held run");
    // Every held step is answered even if one panics: the first panic stops
    // the rest from RUNNING (they are only counted), then carries on.
    let mut panicked = None;
    for step in held {
        if panicked.is_some() {
            self.welcome_answered();
            continue;
        }
        self.welcome_busy = WelcomeBusy::Running;
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.answer_welcome(|s| match step {
                HeldCreate::Door(w) => s.on_door_create(w),
                HeldCreate::Device(w) => s.on_door_create_device(w),
                HeldCreate::Dice(w) => s.on_door_create_dice(w),
                HeldCreate::Salt(w) => s.on_door_create_with_salt(w),
                HeldCreate::Pick(kind) => s.on_pick_entropy_source(kind),
            })
        }));
        if let Err(p) = r {
            panicked = Some(p);
        }
    }
    self.welcome_busy = WelcomeBusy::Idle;
    if let Some(p) = panicked {
        std::panic::resume_unwind(p);
    }
}

/// A (possibly inactive) notebook's store (by receive index within the
/// active account), read from its file on disk; the ACTIVE notebook
/// prefers the live in-memory store.
pub fn notebook_store(&self, index: u32) -> Option<Store> {
    let st = self;
    if st.ident.as_ref().map(|i| i.index) == Some(index) {
        if let Some(s) = &st.store {
            return Some(s.clone());
        }
    }
    let (_, _, fp8) = st.nb_addrs.iter().find(|(a, ..)| *a == index)?;
    Store::load(&st.store_path_for(fp8)).ok()
}
}







































pub trait DestLen {
    fn parse_dest_len(&self, net: Network) -> Option<usize>;
}
impl DestLen for String {
    fn parse_dest_len(&self, net: Network) -> Option<usize> {
        Recipient::parse(net, self).ok().map(|r| r.spk.len())
    }
}























































































/// Which action is behind the "My quantum key" replace-guard confirm
/// (`State.pq_pending_replace`) — see that field's doc.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PqReplaceKind {
    Generate,
    Import,
}

























































































impl WalletStoresPurpose {
    fn label(self) -> &'static str {
        match self {
            WalletStoresPurpose::Coins => "refresh-coins",
            WalletStoresPurpose::Notebooks => "refresh-notebooks",
        }
    }
}













// Result of the deferred auto-unlock is posted straight to `post` (U5) —
// no intermediate static needed now that a job only ever exists once there
// IS a result.
















// ---- CHANGE 4: async wallet-tx broadcast (2026-07-17) ----
//
// consolidate / sweep / wallet-consolidate / psbt-broadcast all build+sign
// synchronously (fast, no network) exactly as before; only the
// `client.broadcast()` POST moves to a worker thread — the part that used
// to visibly freeze the confirm button on a slow connection. Each flow's
// `apply_*_result` replays its EXACT pre-existing Ok/Err bookkeeping, once,
// from the worker's result via `post` (U5), which also clears the shared
// busy flag (`State::clear_wallet_tx_busy`) — same shape every compose
// path uses (`State::clear_compose_busy`). `State.wallet_tx_busy` is the
// shared re-entrancy guard; every entry point returns early when it's set.


































// ---- Async compose send (2026-07-16) ----
//
// Each of the three compose send paths (notebook / spending / mixed) builds
// + signs synchronously (fast, no network) exactly as before, then hands
// ONLY the `client.broadcast()` POST to a worker thread — the part that
// used to visibly freeze the Sign button on a slow connection. The UI-
// thread `apply_*_compose_result` functions replay each path's EXACT
// pre-existing Ok/Err bookkeeping, now run once from the worker's result via
// `post` (U5), which also clears the shared busy/progress state
// (`State::clear_compose_busy`). The external/watch/fund-external route is
// untouched — it already hands off to the sign screen instead of
// broadcasting itself.








































/// Automatic (non-deep) spending-wallet scan gap: the app hands out
/// spending addresses itself, sequentially, so its own usage has no gaps —
/// a small look-ahead past the last handed-out index is enough. See
/// [`SPENDING_GAP_DEEP`] for the manual fallback covering a seed that was
/// heavily used in ANOTHER BIP-84 wallet (gappy external usage a shallow
/// walk can't see).
pub const SPENDING_GAP_SHALLOW: u32 = 3;

/// Manual "Scan for existing funds…" deep scan gap — the same gap
/// `discover_indexes`/full notebook discovery use elsewhere in this file.
pub const SPENDING_GAP_DEEP: u32 = 20;

















/// Estimated (chunks, vsize) for a note. `estimate_note_cost` assumes a
/// 34-byte taproot change output; when the change goes to a custom script
/// of `l` bytes, correct the vsize by `l - 34` (outputs aren't
/// witness-discounted, so 1 byte = 1 vB). None → self/taproot change.
/// Bitcoin standardness ceiling on a single transaction: `MAX_STANDARD_TX_WEIGHT`
/// (400_000 WU) / 4 = 100_000 vB. Nodes won't relay a bigger tx, so this — NOT
/// the per-output chunk-size setting — is the hard wall on how much one note can
/// carry. (A note is one tx of ≤255 OP_RETURN chunks.) The chunk setting only
/// decides how the body is sliced across outputs; at a small chunk size the
/// 255-chunk cap binds first, so raising it to Standard can rescue a note.
pub const MAX_STANDARD_TX_VSIZE: usize = 100_000;



























































pub trait CloneFields {
    fn clone_fields(&self) -> app_core::notes_core::bundle::Identity;
}
impl CloneFields for app_core::notes_core::bundle::Identity {
    fn clone_fields(&self) -> app_core::notes_core::bundle::Identity {
        app_core::notes_core::bundle::Identity {
            internal_x: self.internal_x,
            output_x: self.output_x,
            tweaked_seckey: self.tweaked_seckey,
            enc_key: self.enc_key,
        }
    }
}































// ---- Universal confirm screen (26) — infrastructure shared by every
// broadcast path (funding-unification follow-up, 2026-07-17). See
// `app_core::confirm` for the byte-truth summarizer this all feeds; the
// philosophy is the same here: every fact on screen 26 is decoded from the
// SIGNED raw tx about to hit the wire, never from the app's own intent.





/// Spending-self-notes fix window sizing (PLAN-graffito-app-spending-
/// self-notes.md, Unit A / RC1 — LOCKED decision 4): self-extending, no
/// magic cap. `WINDOW_MIN` is the floor for a fresh/lightly-used spending
/// wallet; `WINDOW_BUFFER` covers addresses handed out but not yet recorded
/// as `used` by THIS device (a scan that hasn't landed, or a disk-loaded
/// non-active store). Derivation is pure secp math (no network) — "generous"
/// is nearly free, computed ONCE per scan/apply pass (see call sites) and
/// reused across every notebook, never re-derived per notebook.
pub const SPENDING_WINDOW_MIN: u32 = 100;
pub const SPENDING_WINDOW_BUFFER: u32 = 50;






































pub fn getrandom_fill(buf: &mut [u8]) -> Result<(), ()> {
    getrandom::getrandom(buf).map_err(|_| ())
}

#[cfg(test)]
mod onboarding_contract_tests;
#[cfg(test)]
mod read_path_tests;
#[cfg(test)]
mod review_plaintext_tests;
#[cfg(test)]
mod funding_activation_tests;
#[cfg(test)]
mod fees_async_tests;
#[cfg(test)]
mod async_net_tests;
#[cfg(test)]
mod net_thread_contract_tests;
#[cfg(test)]
mod block_screenshots_tests;
#[cfg(test)]
mod key_lost_tests;
#[cfg(test)]
mod create_guard_tests;
#[cfg(test)]
mod welcome_busy_tests;
#[cfg(test)]
mod pending_mnemonic_tests;

#[cfg(test)]
mod send_probe {
    use super::*;

    /// A later slice drives this state machine from a bridge object that may
    /// move between threads (and sits behind a lock). Nothing in `State` may
    /// stop it being `Send`; this fails to COMPILE if something does.
    #[test]
    fn state_is_send() {
        fn assert_send<T: Send>() {}
        assert_send::<State>();
    }

    /// The same machine built with the recording test host runs a handler and
    /// records the host call, with no OS access.
    #[test]
    fn state_runs_against_the_test_host() {
        let host = Arc::new(crate::TestHost::new());
        let mut st = State::stub(
            host.clone(),
            Network::Regtest,
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
            HashMap::new(),
        );
        st.on_copy_text("address".to_string(), "bcrt1qexample");
        assert_eq!(host.calls(), vec![crate::HostCall::SetClipboardText("bcrt1qexample".to_string())]);
        st.on_copy_text("backup-words".to_string(), "abandon abandon");
        assert_eq!(host.calls()[1], crate::HostCall::SetClipboardSecret(15));
    }
    fn stub(host: Arc<crate::TestHost>) -> State {
        State::stub(host, Network::Mainnet, HashMap::new(), HashMap::new(), HashMap::new(), HashMap::new())
    }

    /// A normally built `State` (`offline_default_node == false`, what `boot`
    /// sets) resolves the public default node on every public network; the
    /// test stub withholds it so flow tests never queue a real scan.
    #[test]
    fn default_node_is_public_unless_the_stub_withholds_it() {
        let mut st = stub(Arc::new(crate::TestHost::new()));
        assert!(st.offline_default_node, "the test stub must withhold the default node");
        for n in [Network::Mainnet, Network::Testnet4, Network::Signet] {
            assert_eq!(st.default_node_base(n), None, "{n:?}: stub");
        }
        st.offline_default_node = false; // what boot() builds
        for n in [Network::Mainnet, Network::Testnet4, Network::Signet] {
            let want = app_core::chain::default_base(n).map(String::from);
            assert!(want.is_some(), "{n:?} has a public default");
            assert_eq!(st.default_node_base(n), want, "{n:?}: normal build");
        }
        // An explicit per-network URL still wins on the stub.
        st.offline_default_node = true;
        st.node_urls.insert(Network::Mainnet.as_str().to_string(), "http://127.0.0.1:1".to_string());
        assert_eq!(st.base_url().as_deref(), Some("http://127.0.0.1:1"));
    }

    /// `boot()` is the only non-stub constructor and must leave the flag off.
    #[test]
    fn boot_does_not_withhold_the_default_node() {
        let src = include_str!("boot.rs");
        assert!(src.contains("offline_default_node: false,"));
    }
}
