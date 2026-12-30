//! Boot sequence: data dir, config/migration load, contacts load/merge,
//! and `State` construction — everything `run()` used to do before
//! constructing the window. Moved verbatim from `run()` (U4,
//! plans/PLAN-graffito-app-arch.md); the only new code is the trailing `st`
//! return.

use crate::app::*;

/// What a front end can pin instead of the process environment. The Slint
/// app passes the default (environment, then `config.json`, then the
/// build-type default); the native bridge passes its own data directory.
#[derive(Clone, Debug, Default)]
pub struct BootOptions {
    /// Replaces `APP_DATA_DIR` and the macOS default. Required on platforms
    /// without `$HOME` (Android).
    pub data_dir: Option<PathBuf>,
    /// Replaces `APP_NETWORK` and the saved `config.json` network when set.
    pub network: Option<String>,
    /// Settings → "Block screenshots" when `config.json` holds no choice:
    /// the native Android app passes `true` for a release build and `false`
    /// for a debuggable (debug / test) build (Sal, 2026-12-18). The Slint app
    /// and the Apple app pass the default, `false`. An explicit saved choice
    /// always wins.
    pub block_screenshots_default: bool,
    /// Whether this front end can ask for the phone's fingerprint or screen
    /// lock before the saved key is read: the native Android app, on a phone
    /// that has a screen lock. `false` everywhere else (the default): then
    /// `"ask_to_unlock"` is not looked at and every read stays as it was.
    pub can_ask_to_unlock: bool,
    /// Whether this front end shows the replace question before an import over
    /// a saved key and sends its answer (`CreateAcknowledgeReplace`) first; an
    /// import without it is then refused. Not needed with `can_ask_to_unlock`,
    /// which includes it. `false` (the default: the Slint app, the Apple app)
    /// until its import screen asks: an import goes through as it always did.
    pub asks_before_import: bool,
    /// Whether this front end shows the questions of the import screen
    /// (`UiView::import_question`) and answers them; it needs neither of the two
    /// above for that. `false` (the default) for one that does not know them: it
    /// could not answer, so an import never stops at one.
    pub asks_import_questions: bool,
    /// Offers the new notebooks (`NbkListView::offered`). `false` (the default)
    /// in every build until they are done: then nothing about them is shown.
    pub new_notebooks: bool,
}

/// The highest account, and the highest notebook: one more is no BIP-32 index, and
/// the derivation of a hardened one panics.
pub(in crate::app) const MAX_INDEX: u32 = 0x7fff_ffff;

/// A saved account or notebook. One out of range counts as not saved: cut to 32
/// bits it would open another account.
fn path_index(saved: u64) -> Option<u32> {
    u32::try_from(saved).ok().filter(|i| *i <= MAX_INDEX)
}

/// [`boot_state`] in the shape the Slint adapter holds it.
pub fn boot(host: Arc<dyn crate::Host>) -> Rc<RefCell<State>> {
    Rc::new(RefCell::new(boot_state(host, BootOptions::default())))
}

/// Everything `run()` does before it builds a window, returning the plain
/// `State` (which is `Send`; the Slint adapter wraps it in `Rc<RefCell>`).
/// Touches no keychain.
pub fn boot_state(host: Arc<dyn crate::Host>, opts: BootOptions) -> State {
    // This crate's unit tests only: a booted State, like `State::stub`, must
    // never reach the developer's real keychain, whichever test runs first.
    #[cfg(test)]
    graffito_platform::force_memory_keychain();
    // Tee `cb:` output to a file in the app container so the cross-device
    // harness has a RECONNECTABLE log channel on a physical iPhone (the
    // devicectl --console stream dies with the wireless link and cannot be
    // re-attached). Debug iOS builds only; a no-op everywhere else. Must run
    // before the first `cb:` line below.
    host.install_cb_log_file();
    let data_dir = opts.data_dir.clone().unwrap_or_else(|| {
        std::env::var("APP_DATA_DIR").map(PathBuf::from).unwrap_or_else(|_| {
            PathBuf::from(std::env::var("HOME").expect("HOME"))
                .join("Library/Application Support/Graffito")
        })
    });
    let _ = std::fs::create_dir_all(&data_dir);
    // Data-at-rest (audit M1). Directory first: every file created inside
    // inherits the protection class, so this one call covers all the
    // temp-then-rename churn that follows. Then re-assert backup exclusion on
    // the store files — the flag dies with the inode each save replaces, and
    // a build that predates `save_store_file` left them all enrolled.
    host.protect_data_dir(&data_dir);
    if let Ok(entries) = std::fs::read_dir(&data_dir) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("store-") && name.ends_with(".json") {
                host.exclude_from_backup(&e.path());
            }
        }
    }
    let config: serde_json::Value = std::fs::read_to_string(data_dir.join("config.json"))
        .ok()
        .and_then(|c| serde_json::from_str(&c).ok())
        .unwrap_or(serde_json::Value::Null);
    // Each source is parsed BEFORE falling to the next: an unknown name in an
    // earlier source (a typo in APP_NETWORK, a stale config value) must not
    // hide a valid later one, and never silently becomes the build default
    // when a later source is valid.
    let network = pick_network([
        opts.network.clone(),
        std::env::var("APP_NETWORK").ok(),
        config.get("network").and_then(|v| v.as_str()).map(String::from),
    ])
    // First-run default only: release builds — the ones shipped to iOS / Mac /
    // Android — start a fresh install on MAINNET; dev/debug builds start on
    // testnet4 for safe testing.
    .unwrap_or(if cfg!(debug_assertions) {
        Network::Testnet4
    } else {
        Network::Mainnet
    });
    let account: u32 = std::env::var("APP_ACCOUNT")
        .ok()
        .and_then(|a| a.parse().ok())
        .and_then(path_index)
        .or_else(|| config.get("account").and_then(|v| v.as_u64()).and_then(path_index))
        .unwrap_or(0);
    let nb_index: u32 = std::env::var("APP_INDEX")
        .ok()
        .and_then(|a| a.parse().ok())
        .and_then(path_index)
        .or_else(|| config.get("index").and_then(|v| v.as_u64()).and_then(path_index))
        .unwrap_or(0);
    let chunk: Option<usize> =
        config.get("chunk").and_then(|v| v.as_u64()).map(|v| v as usize);
    let terms_accepted = config
        .get("terms_accepted")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let auto_unlock = config.get("auto_unlock").and_then(|v| v.as_bool()).unwrap_or(false);
    // Absent (no saved choice) => the front end's build-type default.
    let block_screenshots_saved = saved_block_screenshots(&config);
    let block_screenshots = block_screenshots_saved.unwrap_or(opts.block_screenshots_default);
    // Absent => on, also for a wallet saved before the setting existed.
    let ask_to_unlock_saved = saved_ask_to_unlock(&config);
    // Absent (every pre-2026-07-27 config) => Tip: existing installs adopt
    // anti-fee-sniping on upgrade rather than silently keeping locktime 0.
    let lock_time_policy: app_core::notes_core::tx::LockTimePolicy = config
        .get("locktime")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    // Quantum keys (screen 29) level picker — absent config key (every
    // pre-C2 config) => the same DEFAULT (768) the picker pre-selects.
    let pq_level: app_core::passphrase::MlKemLevel = config
        .get("pq_level")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or(app_core::passphrase::MlKemLevel::DEFAULT);
    // Compose "Unlock cost" preset for the passphrase layer — persisted like
    // the ML-KEM level; absent (every earlier config) => PwCost::DEFAULT.
    let pq_pw_cost = config
        .get("pq_pw_cost")
        .and_then(|v| v.as_str())
        .and_then(app_core::notes_core::pq::PwCost::parse)
        .unwrap_or(app_core::notes_core::pq::PwCost::DEFAULT);
    // Settings → "Compose defaults" (plans/PLAN-graffito-compose-simplify.md): the
    // policy a fresh compose session starts from — see `compose_defaults_from_config`.
    let compose_defaults_migrated = config.get("compose").is_none();
    let compose_defaults: ComposeDefaults = compose_defaults_from_config(&config);
    // Compose sessions start with pq_mlkem_user_off mirroring the default —
    // `apply_compose_defaults` (called on every fresh compose) re-stamps
    // this every time too; seeding it here just means a boot with no
    // compose session yet already reflects the configured default.
    let pq_mlkem_user_off = compose_defaults.pq_mlkem_off;
    // Device-level per-network Settings (Bitcoin node / block explorer URLs).
    let str_map = |key: &str| -> HashMap<String, String> {
        config
            .get(key)
            .and_then(|v| v.as_object())
            .map(|o| {
                o.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string())))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut node_urls = str_map("nodes");
    let mut explorers = str_map("explorers");
    // "Save credentials" switch per network (plan §2.4 / U10) — a preference,
    // not a secret, so it lives in config.json exactly like `nodes`/
    // `explorers` above. Absent key (every pre-U10 config) => true per
    // network via `core_rpc_should_persist`'s default, so this map can stay
    // empty rather than needing every known network pre-filled.
    let core_rpc_save_creds = parse_core_rpc_save_creds(&config);
    // U11 defense-in-depth: a `config.json` written by an older build (or
    // hand-edited/migrated) can still carry `bitcoind+http://user:pass@
    // host:port` verbatim — `on_set_node_custom`'s stripping only ever ran
    // on a URL typed/pasted THIS session. Clean every loaded entry now; the
    // extracted creds go straight into the in-memory session slot (safe,
    // zero Keychain calls) and their network into
    // `core_rpc_migrate_pending` for `flush_core_rpc_migration` to route to
    // the Keychain LATER, from `refresh_node_health` — never here, or the
    // boot/launch path would make a Keychain call (the exact mistake that
    // crashed builds 42/44).
    let migrated = migrate_inline_node_creds(&mut node_urls);
    let core_rpc_old_login_void = config
        .get("core_rpc_old_login_void")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let mut core_rpc_session_creds: HashMap<String, keychain::RpcLogin> = HashMap::new();
    let mut core_rpc_migrate_pending: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (net, user, pass) in migrated.creds {
        core_rpc_migrate_pending.insert(net.clone());
        let node = node_urls.get(&net).and_then(|u| core_node_key(u));
        core_rpc_session_creds.insert(net, keychain::RpcLogin { user, pass, node });
    }
    // Not "a credential was found": a userinfo without a `:` is stripped too.
    let core_rpc_migrated = migrated.rewritten;
    // The same for a login saved in a block explorer address; that one is dropped.
    let explorers_cleaned = strip_explorer_logins(&mut explorers);
    let funding_wallets = load_funding_wallets(&data_dir);
    // Device-level contacts (iCloud-contacts feature): load or, on an
    // existing install's first boot under this scheme, migrate from every
    // per-notebook store — see `load_or_migrate_contacts`. Tombstone-aware
    // (contacts-tombstones feature) since that function's tolerant parse
    // handles both v1 (bare array, every existing install today) and v2.
    let contacts_json_existed = data_dir.join("contacts.json").exists();
    let initial_state = load_or_migrate_contacts(&data_dir);

    let mut st = State {
        data_dir,
        network,
        account,
        nb_index,
        lock_time_policy,
        tx_lock_time_override: None,
        node_urls,
        explorers,
        core_rpc_save_creds,
        core_rpc_login_asked: Default::default(),
        keys: KeyState {
            core_rpc_session_creds,
            core_rpc_login_dropped: Default::default(),
            pq_passphrase_generated: None,
            pq_imported: None,
            pq_look: Default::default(),
            pending_unlock: None,
            reveal_asked: false,
            person_ask: None,
            person_pass: None,
            import_asked: None,
            material: Default::default(),
            pending_import: None,
            pending_mnemonic: None,
            dice_rolls: Zeroizing::new(String::new()),
            reveal_formats: None,
            cloud: cloud_key::CloudKey::from_config(&config),
            nbk: nbk::Notebooks::new(opts.new_notebooks),
        },
        core_rpc_migrate_pending,
        core_rpc_old_login_void,
        ident: None,
        store: None,
        home_notes_shown: NOTES_WINDOW,
        only_senders: Default::default(),
        unaccepted: Default::default(),
        settled_route: Route::default(),
        view: Default::default(),
        pushed: Default::default(),
        effects: Vec::new(),
        poster: crate::app::pending::Poster::detached(),
        host: host.clone(),
        offline_default_node: cfg!(test),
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
        pq_pw_cost,
        pq_mlkem_user_off,
        compose_defaults,
        compose_overrides: std::collections::HashSet::new(),
        pq_recipient_cache: None,
        pq_level,
        pq_pending_replace: None,
        selected_coins: Vec::new(),
        coins_overridden: false,
        consolidate_coins: false,
        core_rpc_watch: Vec::new(),
        icloud_backup: false,
        terms_accepted,
        auto_unlock,
        block_screenshots,
        block_screenshots_saved,
        can_ask_to_unlock: opts.can_ask_to_unlock,
        asks_before_import: opts.asks_before_import,
        asks_import_questions: opts.asks_import_questions,
        import_arrived: false,
        ask_to_unlock_saved,
        ask_off: AskOff::Idle,
        saved_key_present: false,
        welcome_answers: 0,
        create_replace_ack: CreateReplaceAck::None,
        boot_check_pending: false,
        boot_unlock_owed: None,
        unlock_asked: None,
        seed_store_failures: 0,
        unlock_unproven: false,
        welcome_busy: WelcomeBusy::Idle,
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
        funding_wallets,
        active_funding_id: None,
        watch_spend: None,
        watch_bump: None,
        watch_note: None,
        chunk,
        notebooks: None,
        notebooks_fp8: None,
        nb_addrs: Vec::new(),
        xacct_addrs: Vec::new(),
        wallet_public: None,
        wallet_gen: 0,
        discovery_pending: false,
        wconsol: None,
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
        coins_known: CoinsKnown::default(),
        payfrom_pick_gone: None,
        contacts_scan_failed: String::new(),
        refresh_scan: None,
        refresh_scan_gen: 0,
        bump_fetch: None,
        bump_fetch_gen: 0,
        payfrom_manual: false,
        wallet_tx_busy: false,
        scan_gate: app_core::scan_gate::ScanGate::new(),
        spending_scan_follows: false,
        spending_scan_joined: None,
        pending_broadcast: None,
        contacts: initial_state.contacts,
        tombstones: initial_state.tombstones,
        // Real value stamped right below, before the window is shown —
        // see the sync-status init just after this block.
        last_sync: std::cell::Cell::new(SyncStatus::Unknown),
    };
    // U11 defense-in-depth, continued: `node_urls` above was already
    // cleaned of inline creds before `State` was built, but the ON-DISK
    // config.json still has the old (credential-carrying) text until it's
    // rewritten — do that now. A plain file write, not a Keychain/network
    // call, so it's safe on the launch path; the Keychain side
    // (`flush_core_rpc_migration`) is deliberately NOT called here.
    st.view.nbk_list.offered = opts.new_notebooks;
    st.view.settings.block_screenshots = st.block_screenshots;
    st.view.settings.ask_to_unlock = st.asks_to_unlock();
    if core_rpc_migrated || explorers_cleaned {
        st.save_config();
        if core_rpc_migrated {
            println!("cb: core-rpc-migrate config-resaved");
        }
        if explorers_cleaned {
            println!("cb: explorer-login-removed config-resaved");
        }
    } else if compose_defaults_migrated {
        // No prior "compose" object (every pre-2026-09-07 config, or one
        // whose only compose-relevant key was the legacy top-level
        // `pq_mlkem_off`) — resave now so the next boot reads the migrated
        // object directly rather than re-deriving it from the removed key
        // every time (config_payload never writes "pq_mlkem_off" again).
        st.save_config();
        println!("cb: compose-defaults-migrate config-resaved");
    }
    // Contacts boot sequence (iCloud-contacts feature): persist a fresh
    // migration (so `contacts.json` exists from here on and the union is
    // never redone), then merge in whatever the OTHER device last synced to
    // iCloud — sync-on-boot, independent of the live observer below (which
    // covers a change that arrives WHILE this device is already running).
    // Tombstone-aware (contacts-tombstones feature): a deletion synced from
    // the other device while this one was closed is applied right here.
    {
        let s = &mut st;
        // Read the OTHER device's blob and merge BEFORE any save, so a fresh
        // migration's (all-unsynced) synced_only push can never clobber an
        // existing cloud blob before we've merged it in. Every incoming
        // contact is synced by definition (opt-in-sync): mark it so it stays
        // flagged synced locally after the merge.
        let local = s.contact_state();
        let mut incoming = app_core::contacts::parse_contacts_blob(
            s.host.icloud_load_blob().as_deref().unwrap_or(""),
        );
        mark_incoming_synced(&mut incoming);
        let merged = app_core::contacts::merge_state(&local, &incoming, now_ms());
        let changed = merged.contacts != s.contacts || merged.tombstones != s.tombstones;
        if changed {
            s.contacts = merged.contacts;
            s.tombstones = merged.tombstones;
            println!(
                "cb: icloud-contacts merged n={} tombstones={}",
                s.contacts.len(),
                s.tombstones.len()
            );
        }
        // Persist if we changed anything OR this is the first boot on the
        // global-contacts scheme (so contacts.json exists from here on and the
        // one-time store migration is never redone). save_contacts pushes the
        // synced-only subset — after the merge above, an existing cloud blob is
        // already reflected locally, so this push is safe.
        if changed || !contacts_json_existed {
            s.save_contacts();
        }
        // Sync-status UI (2026-07-20): stamp a real status from
        // `icloud::available()` before the window ever shows, so a synced
        // contact's row always has a status icon at first paint — not just
        // the `Unknown` `Cell` default. `save_contacts` above already set a
        // (numerically identical) value when it ran, but this covers the
        // "nothing changed, no write happened" boot path too.
        s.last_sync.set(if s.host.icloud_available() { SyncStatus::Ok } else { SyncStatus::Failed });
    }
    st
}

/// Settings → "Block screenshots": `config.json`'s `"block_screenshots"`.
/// A saved `true` / `false` wins; a missing key, `null`, or a value of
/// another type reads as `default` (on in a native Android release build,
/// off in a debug / test build and in every other front end).
pub fn block_screenshots_from_config(config: &serde_json::Value, default: bool) -> bool {
    saved_block_screenshots(config).unwrap_or(default)
}

/// The saved "Block screenshots" choice, if any: only a JSON bool counts.
pub fn saved_block_screenshots(config: &serde_json::Value) -> Option<bool> {
    config.get("block_screenshots").and_then(|v| v.as_bool())
}

/// The saved "Ask to unlock" choice, if any: only a JSON bool counts, so
/// anything else reads as "never chosen", which is on.
pub fn saved_ask_to_unlock(config: &serde_json::Value) -> Option<bool> {
    config.get("ask_to_unlock").and_then(|v| v.as_bool())
}

/// Settings → "Compose defaults" (plans/PLAN-graffito-compose-simplify.md): parse
/// the loaded `config.json` value into a [`ComposeDefaults`]. A config with
/// a `"compose"` object (every build from 2026-09-07 on) parses it
/// field-by-field via [`ComposeDefaults::from_json`]. A config predating
/// the feature migrates the ONE overlapping legacy key — the top-level
/// `"pq_mlkem_off"` bool (2026-09-05) — into `pq_mlkem_off` and takes every
/// other field from [`ComposeDefaults::default`] (the exact table in the
/// plan). Extracted to its own function (rather than inlined in `boot()`)
/// so a test can exercise the migration directly against a hand-built
/// `serde_json::Value`, the same reasoning `State::config_payload` already
/// documents for why it isn't a private closure.
pub fn compose_defaults_from_config(config: &serde_json::Value) -> ComposeDefaults {
    match config.get("compose") {
        Some(v) => ComposeDefaults::from_json(v),
        None => {
            let legacy_pq_mlkem_off = config.get("pq_mlkem_off").and_then(|v| v.as_bool()).unwrap_or(false);
            ComposeDefaults { pq_mlkem_off: legacy_pq_mlkem_off, ..ComposeDefaults::default() }
        }
    }
}

/// The first source that names a known network, in priority order. A source
/// that is present but unknown is skipped, not treated as an answer.
pub fn pick_network(sources: [Option<String>; 3]) -> Option<Network> {
    sources.into_iter().flatten().find_map(|s| Network::from_str_opt(&s))
}

#[cfg(test)]
mod network_tests {
    use super::*;

    #[test]
    fn each_source_is_parsed_before_falling_to_the_next() {
        let some = |s: &str| Some(s.to_string());
        assert_eq!(pick_network([some("Testnet4"), some("signet"), None]), Some(Network::Signet));
        assert_eq!(pick_network([None, some("main"), some("regtest")]), Some(Network::Regtest));
        assert_eq!(pick_network([some("testnet3"), None, None]), None);
        assert_eq!(pick_network([some("mainnet"), some("signet"), None]), Some(Network::Mainnet));
    }
}

#[cfg(test)]
mod memory_keychain_tests {
    use super::*;

    /// Set for the child process of the test below.
    const CHILD: &str = "GRAFFITO_TEST_BOOT_STATE_CHILD";

    /// A `State` from [`boot_state`] can not reach the real keychain, with no
    /// stub before it. The force is process-wide and is never taken back, so
    /// in this process any other test may have set it: the check runs in a
    /// new process that runs this test alone.
    #[test]
    fn a_booted_state_forces_the_memory_keychain_by_itself() {
        if std::env::var_os(CHILD).is_some() {
            assert!(!graffito_platform::memory_keychain_forced(), "something forced it before the boot");
            let dir = crate::app::test_dir::test_dir("boot-memory-keychain");
            let opts =
                BootOptions { data_dir: Some(dir.clone()), network: Some("regtest".into()), ..Default::default() };
            let _st = boot_state(Arc::new(crate::TestHost::new()), opts);
            let _ = std::fs::remove_dir_all(&dir);
            assert!(graffito_platform::memory_keychain_forced(), "boot_state left the real keychain in reach");
            return;
        }
        let module = module_path!().split_once("::").unwrap().1;
        let name = format!("{module}::a_booted_state_forces_the_memory_keychain_by_itself");
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name.as_str(), "--exact", "--nocapture"])
            .env(CHILD, "1")
            // Only for a run where the force is missing; it does not set the flag.
            .env("GRAFFITO_KEYCHAIN_MEMORY", "1")
            .output()
            .unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "{said}");
        // A name that matches no test also ends with success.
        assert!(said.contains("1 passed"), "the child ran no test: {said}");
    }
}
