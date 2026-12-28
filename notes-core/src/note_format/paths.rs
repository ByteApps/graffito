//! The paths of 3.1 and the numbers of the networks (2.3). A change here
//! makes every key of a notebook another one.

use crate::bip32::{Xprv, HARDENED};
use crate::pq::PQ_PURPOSE;
use crate::seeds::coin_type;
use crate::{Error, Network};

/// Branch `20561'/1'` is the note format. `20561'/0'` has other keys, and `20561'/2'`
/// is for files that only this app reads (app-core, `notebook_keys.rs`).
const NOTE_FORMAT_BRANCH: u32 = 1;
/// The branches under a notebook.
pub(super) const CARD_KEYS: u32 = 0;
pub(super) const SELF_NOTE_KEY: u32 = 1;
pub(super) const COPY_KEY: u32 = 2;
pub(super) const PROOF_KEYS: u32 = 3;

/// `m/20561'/1'/net'/n'`. Every level is wiped when the next one is made.
pub(super) fn note_keys(master: &Xprv, network: Network, notebook: u32) -> Result<Xprv, Error> {
    let net = u32::from(network_byte(network));
    notebook_path(master, [PQ_PURPOSE, NOTE_FORMAT_BRANCH, net, notebook])
}

/// `m/84'/coin'/n'/0`, the parent of the mailboxes.
pub(super) fn receive_chain(master: &Xprv, network: Network, notebook: u32) -> Result<Xprv, Error> {
    notebook_path(master, [84, coin_type(network), notebook])?.derive_normal(0)
}

/// The last level is the notebook, and all are hardened.
fn notebook_path<const N: usize>(master: &Xprv, levels: [u32; N]) -> Result<Xprv, Error> {
    if master.depth != 0 {
        return Err(Error::Derivation("note keys: needs the BIP-32 master"));
    }
    if levels[N - 1] & HARDENED != 0 {
        return Err(Error::Derivation("note keys: notebook out of range"));
    }
    master.derive_path(&levels.map(|level| level | HARDENED))
}

/// The network as 2.3 numbers it. Never renumbered.
pub(super) fn network_byte(network: Network) -> u8 {
    match network {
        Network::Mainnet => 0,
        Network::Testnet4 => 1,
        Network::Signet => 2,
        Network::Regtest => 3,
    }
}
