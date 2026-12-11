# ML-KEM receive keys: derive from a hardened BIP-32 child, not the secp256k1 leaf

Status: ACCEPTED and built (maintainer said "build it", 2026-12-11; then
asked to drop the old keys and to use a child private key instead of the
seed directly, same day). See "As built" at the end.

## Intent
Before this change each notebook's ML-KEM receive key was
`HKDF(salt="graffito/mlkem/v1", ikm=leaf_secret)`, where `leaf_secret` is
the BIP-86 secp256k1 private key at m/86'/c'/a'/0/i. So anyone who learns
that one elliptic-curve secret also gets the ML-KEM key, and the
post-quantum layer adds nothing in exactly the case it exists for:
- A quantum attacker (or a future classical break of secp256k1) who has
  the account xpub, e.g. from a watch-only / `crypto-hdkey` export
  (app-core/src/ur_account.rs), recovers the account xprv and with it
  every notebook's leaf and every ML-KEM key.
- Classically today: account xpub + any one leaf private key reveals the
  account xprv (non-hardened BIP-32), and again every ML-KEM key.

## Decisions from the maintainer
- Build it.
- Graffito is not publicly released, so drop the old leaf-derived keys
  entirely: no v1 derivation, no decrypt-only fallback, no version flag.
  This holds even for the Play 0.1.17 test build ("Fine to drop the old
  keys anyway").
- Use a child private key, not the BIP-39 seed or master directly. No
  preference on path numbers.

## As built (2026-12-11)
```text
child  = CKDpriv(master, m/20561'/0'/network'/account'/index')
seed64 = HKDF-SHA256(salt = "graffito/mlkem/bip32", ikm = child.key)
           .expand(info = "mlkem-seed" || alg_id(1), 64)
MlKemKeypair::from_seed(alg, &seed64)
```
- **Purpose 20561'.** 0x5051, "PQ" in ASCII. BIP-43 asks schemes to use
  their BIP number and reserves 10001-19999 for SLIPs; 20561 is above both
  and clear of every purpose in wide use (44', 45', 48', 49', 84', 86',
  BIP-85's 83696968'). It is not registered anywhere; if the scheme is
  ever written up as a SLIP or BIP, the number should move into that
  range before the first public release, because it is frozen after.
- **Key type 0'.** Leaves room for another post-quantum key (an ML-DSA
  signing key, say) under the same purpose without a new number.
- **Network level.** mainnet 0', testnet4 1', signet 2', regtest 3'
  (`notes_core::pq::mlkem_network_id`). BIP-86 gives every test network
  coin type 1, which would have given them all the same key; this level
  keeps them apart (reviewer finding).
- **Account and notebook levels.** The notebook's BIP-86 account and
  index, hardened, so each notebook has its own key.
- **Every level hardened**, so neither an on-chain leaf, a shared account
  xpub nor any sibling key reaches the child; only the master private key
  does. The seed and master are never fed to HKDF; HKDF sees only the
  child key. alg_id in `info` makes the three ML-KEM levels independent.
- **Code.** notes-core: `mlkem_child_path`, `mlkem_seed_from_child_key`,
  `mlkem_keypair_from_child_key`, `mlkem_keypair_from_master` (uses
  notes-core's own BIP-32, for the device app). app-core:
  `derive::mlkem_child_key` (bitcoin crate), held by
  `identity::MlKemRoot`, which keeps only the child key, never the master.
  `pqkeys::receive_keypair` and `receive_secrets` return only this key.
- **No master (account xprv, WIF, hex):** no derived receive key. These
  users can generate a random "My quantum key" in the app, which already
  exists.
- **Removed:** the leaf derivation (`mlkem_seed_from_leaf`,
  `mlkem_keypair_from_leaf`, `pqkeys::derive_keypair`/`derive_secrets`),
  its pinned vectors and every fallback that tried it. The CLI examples
  now use the new key too.
- **Tests.** notes-core tests/pq.rs: path shape and range checks, HKDF
  over the child key only (independent HKDF), only a depth-0 master
  works, every coordinate (master, network including each test network,
  account, index, level) changes the key, a note opens with its own key
  and not another notebook's, and `pinned_derivation_vectors_per_level`
  pinning the child key and each level's ek prefix from BIP-32 test
  vector 1's seed. app-core `pqkeys::receive_key_tests`: the app's key
  matches the path written out by hand, the bitcoin crate and notes-core's
  BIP-32 agree on the pinned child key, the key is not the on-chain
  leaf's, each network differs, mnemonic and master xprv agree, no-master
  material and watch-only get nothing, secrets come in level order, and a
  sealed note opens.

## Risks
- **Frozen once shipped.** Contacts store the public key. Changing the
  path, salt, info or purpose after release silently breaks every note
  sent to the old key. The pinned vectors exist to stop that; never update
  them to make a test pass.
- **Unregistered purpose number.** Another app could pick 20561' too.
  Nothing breaks for graffito, but a wallet that walks unknown purposes
  could show these keys as secp256k1 accounts. Low impact; they hold no
  coins.
- **Test-build users lose old notes.** Anyone with the Play 0.1.17 build
  who received ML-KEM-only notes can no longer open them after upgrading.
  The maintainer accepted this.
- **Notes sent before a contact re-imports.** A contact who stored the old
  public key keeps sealing to it until they import the new one. Before
  release this only affects testers.
- **No-master imports lose their derived key.** They must use a generated
  quantum key, which is backed up separately from the seed words.
- **Shared master xpub.** Would expose nothing here, because every level is
  hardened, but graffito never exports one anyway.
- **Passport Prime.** The shelved device app pins notes-core; if it ships
  it must use `mlkem_keypair_from_master` to match.

## Follow-ups (not in this change)
- Tell testers to send contacts their new quantum key.
- A note with both ML-KEM and a password re-runs Argon2id once per secret
  tried (three levels); derive the password key once in notes-core.
