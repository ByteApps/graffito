//! The shell's secret state, kept out of `mod.rs` so the key reviewer
//! sees every change to it (docs/REVIEW.md section 4): the cached key
//! material, the staged recovery phrase and pending import, the dice rolls,
//! the imported ML-KEM key, the revealed key formats, the generated
//! passphrase and the session-only RPC credentials, all held by one
//! [`KeyState`] on `State`; `activate()`, which stores the seed; the keychain
//! accounts; the test-hook gate for APP_KEY; `CloneFields`; and the
//! randomness hook. Moved from `mod.rs` unchanged, except that the fields
//! are reached through `State::keys`.

use super::*;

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

pub const KEYCHAIN_ACCOUNT: &str = "identity-key";
/// An externally imported ML-KEM secret key (Settings → Quantum keys →
/// "Import a key"), Keychain-stored exactly like `KEYCHAIN_ACCOUNT` (crash-
/// safe two-phase write, local-only — never synced) but under its own
/// account: one slot, overwriting replaces whatever was there.
pub const PQ_IMPORTED_ACCOUNT: &str = "pq-imported";

/// The secret fields of `State`. No `Debug`, no `Clone`: the secrets never
/// print and are never copied wholesale. Every field is visible inside
/// `crate::app` only, so `crate::driver` cannot read one
/// (`tests/secret_fields_contract.rs`).
pub struct KeyState {
    /// Session-only Bitcoin Core RPC credentials — populated ONLY while
    /// `core_rpc_save_creds` is false for that network, or while a login taken
    /// out of a saved URL waits in `core_rpc_migrate_pending`. Never serialized to
    /// config.json and never read by the launch path; gone on relaunch.
    /// `Zeroizing` wipes the password on drop (switch flipped back to
    /// persist-on, replaced with new text, or process exit).
    pub(in crate::app) core_rpc_session_creds: HashMap<String, keychain::RpcLogin>,
    /// The login dropped or replaced for each network because the node changed:
    /// a late error of the old node still gets it hidden, also after a new one is
    /// saved. Never sent, never written.
    pub(in crate::app) core_rpc_login_dropped: HashMap<String, keychain::RpcLogin>,
    /// The last text `passphrase::generate()` produced this session, so
    /// `on_pq_passphrase_changed` can tell "still exactly the generated
    /// phrase" (stays verified) from "the user touched it" (reverts to
    /// unverified) without re-running generate or trusting the toggle
    /// alone. `None` before the first Generate tap this session.
    pub(in crate::app) pq_passphrase_generated: Option<Zeroizing<String>>,
    /// An externally IMPORTED ML-KEM secret key, cached in-session only —
    /// loaded from the `pq-imported` Keychain account ONLY when the user
    /// opens the Quantum keys screen or taps Unlock on a locked note
    /// (`ensure_pq_imported_loaded`; LAUNCH-PATH rule — never at boot or
    /// from a scan). `mlkem_secrets_for` appends its decapsulation secret
    /// to a notebook's own derived candidates so a scan/unlock can also
    /// open notes sealed to this imported key. Zeroized on drop
    /// (`MlKemKeypair`'s own `Drop`); `None` before the first load/import
    /// this session, or after "Remove imported key".
    pub(in crate::app) pq_imported: Option<app_core::notes_core::pq::MlKemKeypair>,
    pub(in crate::app) material: Option<Zeroizing<String>>, // session cache: avoids re-prompting Touch ID
    pub(in crate::app) pending_import: Option<Zeroizing<String>>, // hierarchical import awaiting account pick
    /// A freshly generated recovery phrase between the create door and the
    /// quiz. Zeroized on drop; `clear_pending_mnemonic` drops it on every
    /// exit from the create flow (quiz pass, activating any other key,
    /// identity reset) so a stale phrase never outlives its create.
    pub(in crate::app) pending_mnemonic: Option<Zeroizing<String>>,
    /// Dice rolls typed on screen 28. These ARE the seed for a dice
    /// identity, so they are held Zeroizing and never logged — only the
    /// count and the (public, on-screen) hash ever reach a log line.
    pub(in crate::app) dice_rolls: Zeroizing<String>,
    /// Private-keys reveal session (screen 19): populated by a FRESH
    /// `keychain::reveal_secret` at the Settings entry point (never from
    /// the cached `material`), so every distinct format the picker can
    /// switch to is already derived — `private-select` just reads a
    /// field, no re-derivation/re-auth. Dropped (zeroized) on hide/back/
    /// reset. Public keys never touch this — they derive from `material`.
    pub(in crate::app) reveal_formats: Option<app_core::keyexport::ExportFormats>,
}

impl State {
    /// Whether a key phrase / key is cached for the session (no Touch ID
    /// re-prompt). The material itself never leaves `State`.
    pub fn has_material(&self) -> bool {
        self.keys.material.is_some()
    }

    /// Test-only borrow of the cached key material.
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    #[doc(hidden)]
    pub fn material_for_test(&self) -> Option<&str> {
        self.keys.material.as_ref().map(|m| m.as_str())
    }

    /// Test-only borrow of the staged (not yet confirmed) recovery phrase.
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    #[doc(hidden)]
    pub fn pending_mnemonic_for_test(&self) -> Option<&str> {
        self.keys.pending_mnemonic.as_ref().map(|m| m.as_str())
    }

    /// Drop (and so zeroize) the staged recovery phrase. Called on every exit
    /// from the create flow: the quiz pass, a successful activation of any
    /// other key (import, saved-key restore or auto-unlock, account-picker
    /// switch), an identity reset, and back from the backup words to Welcome.
    /// Never on navigation inside the create flow (backup words, quiz,
    /// regenerate), which still needs it.
    pub(in crate::app) fn clear_pending_mnemonic(&mut self) {
        drop(self.keys.pending_mnemonic.take());
        // The write-it-down grid holds the same words (`set_backup_words`);
        // both are wipe-on-drop types, so replacing them zeroizes the copy.
        self.view.ui.backup_words = Default::default();
        self.view.ui.backup_word_list = Default::default();
        // The quiz answer is three words of the same phrase.
        self.view.quiz.quiz_answer = Default::default();
    }

    /// Drop (and so zeroize) the last generated note passphrase: a fresh
    /// compose session starts without one.
    pub(in crate::app) fn clear_pq_passphrase_generated(&mut self) {
        self.keys.pq_passphrase_generated = None;
    }

    /// Test-only borrow of the dice rolls (they ARE the seed).
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    #[doc(hidden)]
    pub fn dice_rolls_for_test(&self) -> &str {
        self.keys.dice_rolls.as_str()
    }

    /// Test-only borrow of the imported ML-KEM keypair.
    #[cfg(any(test, debug_assertions, feature = "ui-test-hooks"))]
    #[doc(hidden)]
    pub fn pq_imported_for_test(&self) -> Option<&app_core::notes_core::pq::MlKemKeypair> {
        self.keys.pq_imported.as_ref()
    }

    pub fn activate(&mut self, material_str: &str, persist: bool) -> Result<(), String> {
        let st = self;
        let material =
            parse_key_material(material_str, st.network).map_err(|e| e.to_string())?;
        let ident =
            realize(&material, st.network, st.account, st.nb_index).map_err(|e| e.to_string())?;
        let public =
            WalletPublic::new(material_str, st.network, st.account).map_err(|e| e.to_string())?;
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
        st.keys.material = Some(Zeroizing::new(material_str.trim().to_string()));
        // U7 (Bitcoin Core RPC ranged-watch wiring): (re)computed HERE, the
        // established choke point for every (identity, account, network)
        // change (boot, import, restore, network switch, account switch —
        // `activate()` is the sole place all of those funnel through), so the
        // account-level EC derivation this does runs once per such change
        // rather than on every one of `open_client_watched`'s call sites.
        // Cheap to always compute regardless of the active backend — it's only
        // READ when `open_client_watched` finds a Core transport underneath.
        st.core_rpc_watch = app_core::chain::identity_watch_descriptors(&public);
        st.spending_capable = public.spending.is_some();
        st.wallet_public = Some(Arc::new(public));
        st.reset_session_lists();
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
        // Any userinfo is split off as at boot: a Core node's credential waits
        // in the session slot (no keychain call here) for
        // `flush_core_rpc_migration`; another kind of server takes none. A
        // login already held was not entered for this node, unless it says so;
        // one that an older build saved says nothing, and reading it would be a
        // keychain call, so it is void from here on, in the same config write.
        if let Some(url) = store.node_url.take().map(Zeroizing::new) {
            let net = st.network.as_str().to_string();
            if !st.node_urls.contains_key(&net) {
                let (clean, creds) = split_saved_url_userinfo(&url);
                let node = core_node_key(&clean);
                st.node_urls.insert(net.clone(), clean);
                if node.is_some() {
                    st.core_rpc_old_login_void.insert(net.clone());
                    let held = st.keys.core_rpc_session_creds.get(&net).is_some_and(|l| l.node == node);
                    if let Some((user, pass)) = creds.filter(|_| !held) {
                        st.keys.core_rpc_session_creds.insert(net.clone(), keychain::RpcLogin { user, pass, node });
                        st.core_rpc_migrate_pending.insert(net);
                    }
                }
                st.load_backend_settings(); // the fields show the stored node
            }
        }
        st.stamp_device_settings(&mut store);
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
        // The config first: a legacy node URL moved above is still in the store
        // on disk until `save_store`, so a stop in between keeps the URL. A
        // login taken out of it is only in memory until Settings is opened
        // (`flush_core_rpc_migration`): if the app quits before that, it is
        // lost and must be typed again.
        st.save_config();
        st.save_store();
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

    /// The public side of the active wallet (see [`WalletPublic`]): what
    /// address lists, ownership checks and scans read instead of the key.
    /// `None` when nothing is active, and when the network or account has
    /// moved on without an activation, so it never answers for another wallet.
    pub(in crate::app) fn wallet_public(&self) -> Option<&Arc<WalletPublic>> {
        self.wallet_public.as_ref().filter(|w| w.network == self.network && w.account == self.account)
    }

    /// Session lists that start over with every activation and store reload.
    fn reset_session_lists(&mut self) {
        // Funding-unification M3: the spending wallet's session state is per
        // (identity, account).
        self.spending_source = None;
        self.spending_coins.clear();
        self.spending_scanned = false;
        // Home's notes-list window (history-scaling): an expanded list from
        // the PREVIOUSLY active notebook must never leak into a freshly
        // opened one (see `update_home_notes`).
        self.home_notes_shown = NOTES_WINDOW;
    }

    /// The device-level Settings choices every loaded store takes (stores of
    /// users who never touched the note-size pill keep their own value).
    fn stamp_device_settings(&self, store: &mut Store) {
        if let Some(c) = self.chunk {
            store.chunk_size = c;
        }
        store.lock_time = self.lock_time_policy;
    }

    /// Read the open notebook's store again after its file was changed on
    /// disk. The same wallet and notebook stay open, so no key is needed. A
    /// file that cannot be read leaves the store in memory as it is.
    pub(in crate::app) fn reload_active_store(&mut self) {
        self.reset_session_lists();
        let Some(Ok(mut store)) = self.store_path().map(|p| Store::load(&p)) else { return };
        self.stamp_device_settings(&mut store);
        if let Some(ix) = &self.notebooks {
            store.spending = ix.spending_for(self.account);
        }
        self.store = Some(store);
        self.save_store();
    }
}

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

pub(in crate::app) fn getrandom_fill(buf: &mut [u8]) -> Result<(), ()> {
    getrandom::getrandom(buf).map_err(|_| ())
}
