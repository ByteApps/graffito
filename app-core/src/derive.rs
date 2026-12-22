//! Key derivation: BIP-86 paths for hierarchical imports and the FROZEN
//! note-encryption rule shared by all four import formats.
//!
//! FROZEN FOREVER once shipped (every private note depends on them):
//! - enc key = HKDF-SHA256(ikm = leaf internal-key secret,
//!   salt = "chain-notes-app/enc/v1", info = "note-enc/v1")
//! - hierarchical path = m/86'/{coin}'/{account}'/0/{index}, coin 0
//!   mainnet / 1 otherwise; notebook `index` on the receive chain
//!   (rev 3 — index 0 IS the pre-notebooks identity, byte-identical)
//! - raw keys (WIF/hex) ARE the leaf secret directly (no hierarchy)

use bitcoin::bip32::{ChildNumber, Xpriv};
use bitcoin::secp256k1::Secp256k1;
use notes_core::bundle::Identity;
use notes_core::Network;
use zeroize::Zeroizing;

use crate::Error;

// GRAFFITO EPOCH (2026-08-18): rebound from b"chain-notes-app/enc/v1" in
// lockstep with notes-core's ENC_APP_SALT (rev 28b7daf) — a deliberate
// crypto epoch break. Notes sealed under the old salt are permanently
// undecryptable. Must stay byte-identical to notes-core's ENC_APP_SALT.
pub const ENC_SALT: &[u8] = b"graffito/enc/v1";
pub const ENC_INFO: &[u8] = b"note-enc/v1";

/// BIP-44 coin type for the BIP-86 path: 0' on mainnet, 1' on every test
/// network (the BIP-44 convention).
pub fn coin_type(network: Network) -> u32 {
    match network {
        Network::Mainnet => 0,
        _ => 1,
    }
}

/// rust-bitcoin network for encoding checks (WIF bytes, xprv prefixes).
/// Testnet4/signet share testnet encodings; regtest differs only in
/// bech32 HRP, which notes-core owns.
pub fn btc_network(network: Network) -> bitcoin::Network {
    match network {
        Network::Mainnet => bitcoin::Network::Bitcoin,
        Network::Testnet4 => bitcoin::Network::Testnet,
        Network::Signet => bitcoin::Network::Signet,
        Network::Regtest => bitcoin::Network::Regtest,
    }
}

// pub(crate): the spending-wallet module (funding-unification M2) reuses
// these for its own BIP-84 path off the SAME master.
pub(crate) fn hardened(i: u32) -> ChildNumber {
    ChildNumber::from_hardened_idx(i).expect("index < 2^31")
}

pub(crate) fn normal(i: u32) -> ChildNumber {
    ChildNumber::from_normal_idx(i).expect("index < 2^31")
}

/// m/86'/{coin}'/{account}'/{chain}/{index} from a master (depth-0) xprv.
/// `chain` 0 = receive (the FROZEN notebook rule below), 1 = change. Added
/// for the change-chain foundation
/// (`../plans/PLAN-graffito-app-taproot-change.md`) — chain-0 behavior is
/// untouched by construction, since [`leaf_from_master`] just delegates
/// here with `chain=0`.
pub fn leaf_from_master_chain(
    master: &Xpriv,
    network: Network,
    account: u32,
    chain: u32,
    index: u32,
) -> Result<Zeroizing<[u8; 32]>, Error> {
    let secp = Secp256k1::new();
    let path = [
        hardened(86),
        hardened(coin_type(network)),
        hardened(account),
        normal(chain),
        normal(index),
    ];
    let leaf = master
        .derive_priv(&secp, &path)
        .map_err(|e| Error::Xprv(e.to_string()))?;
    Ok(Zeroizing::new(leaf.private_key.secret_bytes()))
}

/// The child private key behind a notebook's ML-KEM receive key, at
/// `notes_core::pq::mlkem_child_path` (m/20561'/0'/network'/account'/index',
/// every level hardened) from a master (depth-0) xprv. notes-core then
/// runs it through HKDF (`mlkem_keypair_from_child_key`). See
/// docs/plans/security-2026-12/mlkem-derivation-v2.md. FROZEN once
/// shipped, like the leaf rule below.
pub fn mlkem_child_key(
    master: &Xpriv,
    network: Network,
    account: u32,
    index: u32,
) -> Result<Zeroizing<[u8; 32]>, Error> {
    if master.depth != 0 {
        return Err(Error::XprvDepth(master.depth));
    }
    let path: Vec<ChildNumber> = notes_core::pq::mlkem_child_path(network, account, index)
        .map_err(Error::Notes)?
        .into_iter()
        .map(ChildNumber::from)
        .collect();
    let child = master
        .derive_priv(&Secp256k1::new(), &path)
        .map_err(|e| Error::Xprv(e.to_string()))?;
    Ok(Zeroizing::new(child.private_key.secret_bytes()))
}

/// m/86'/{coin}'/{account}'/0/{index} from a master (depth-0) xprv. FROZEN
/// (see module doc) — delegates to [`leaf_from_master_chain`] with
/// `chain=0`, byte-identical to before the change-chain addition.
pub fn leaf_from_master(
    master: &Xpriv,
    network: Network,
    account: u32,
    index: u32,
) -> Result<Zeroizing<[u8; 32]>, Error> {
    leaf_from_master_chain(master, network, account, 0, index)
}

/// {chain}/{index} below an account-level (depth-3, e.g. 86'/coin'/n')
/// xprv. `chain` 0 = receive, 1 = change.
pub fn leaf_from_account_chain(account: &Xpriv, chain: u32, index: u32) -> Result<Zeroizing<[u8; 32]>, Error> {
    let secp = Secp256k1::new();
    let leaf = account
        .derive_priv(&secp, &[normal(chain), normal(index)])
        .map_err(|e| Error::Xprv(e.to_string()))?;
    Ok(Zeroizing::new(leaf.private_key.secret_bytes()))
}

/// 0/{index} below an account-level (depth-3, e.g. 86'/coin'/n') xprv.
/// FROZEN (see module doc) — delegates to [`leaf_from_account_chain`] with
/// `chain=0`, byte-identical to before the change-chain addition.
pub fn leaf_from_account(account: &Xpriv, index: u32) -> Result<Zeroizing<[u8; 32]>, Error> {
    leaf_from_account_chain(account, 0, index)
}

/// The FROZEN note-encryption key rule — identical for all import formats.
/// The rule LIVES in notes-core now (relocated for the recovery-seeds
/// feature so device bip86 notebooks share this exact code path); this
/// delegation is pinned byte-identical by `enc_key_frozen_vector` and the
/// notes-core-side vector — both implementations were also cross-checked
/// against an independent HKDF at relocation time.
pub fn enc_key_from_leaf(leaf_secret: &[u8; 32]) -> [u8; 32] {
    notes_core::keys::enc_key_from_leaf(leaf_secret)
}

/// Leaf internal-key secret → full notes-core Identity (internal/output
/// x-only keys, BIP-341 tweaked signing key, enc key). Delegates to
/// notes-core's `Identity::from_leaf_secret` — the same constructor the
/// Prime app's bip86 notebooks use, byte-identical by construction.
pub fn identity_from_leaf(leaf_secret: &[u8; 32]) -> Result<Identity, Error> {
    Identity::from_leaf_secret(leaf_secret).map_err(Error::Notes)
}

/// BIP-39 seed (mnemonic + empty passphrase) → BIP-32 master key. The
/// same master [`leaf_from_mnemonic_chain`] walks down from, exposed for
/// the ML-KEM receive key ([`mlkem_child_key`]).
pub fn master_from_mnemonic(mnemonic: &bip39::Mnemonic, network: Network) -> Result<Xpriv, Error> {
    let seed = Zeroizing::new(mnemonic.to_seed(""));
    Xpriv::new_master(btc_network(network), seed.as_ref()).map_err(|e| Error::Xprv(e.to_string()))
}

/// BIP-39 seed bytes (mnemonic + empty passphrase) → leaf secret on
/// `chain`/`index`. `chain` 0 = receive, 1 = change.
pub fn leaf_from_mnemonic_chain(
    mnemonic: &bip39::Mnemonic,
    network: Network,
    account: u32,
    chain: u32,
    index: u32,
) -> Result<Zeroizing<[u8; 32]>, Error> {
    let master = master_from_mnemonic(mnemonic, network)?;
    leaf_from_master_chain(&master, network, account, chain, index)
}

/// BIP-39 seed bytes (mnemonic + empty passphrase) → leaf secret. FROZEN
/// (see module doc) — delegates to [`leaf_from_mnemonic_chain`] with
/// `chain=0`, byte-identical to before the change-chain addition.
pub fn leaf_from_mnemonic(
    mnemonic: &bip39::Mnemonic,
    network: Network,
    account: u32,
    index: u32,
) -> Result<Zeroizing<[u8; 32]>, Error> {
    leaf_from_mnemonic_chain(mnemonic, network, account, 0, index)
}
