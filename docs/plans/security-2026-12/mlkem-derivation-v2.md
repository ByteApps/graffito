# ML-KEM receive keys v2: derive from the seed, not the secp256k1 leaf

Status: ACCEPTED (maintainer said "build it", 2026-12-11). Implemented on
this branch; see "As built" at the end.

## Intent
Today each notebook's ML-KEM receive key is
`HKDF(salt="graffito/mlkem/v1", ikm=leaf_secret)` (notes-core/src/pq.rs,
`mlkem_seed_from_leaf`), where `leaf_secret` is the BIP-86 secp256k1
private key at m/86'/c'/a'/0/i. So anyone who learns that one elliptic-
curve secret also gets the ML-KEM key, and the post-quantum layer adds
nothing in exactly the case it exists for:
- A quantum attacker (or a future classical break of secp256k1) who has
  the account xpub, e.g. from a watch-only / `crypto-hdkey` export
  (app-core/src/ur_account.rs), recovers the account xprv and with it
  every notebook's leaf and every ML-KEM key.
- Classically today: account xpub + any one leaf private key reveals the
  account xprv (non-hardened BIP-32), and again every ML-KEM key.

## Proposal
1. New derivation, versioned, independent of any secp256k1 secret:
   `seed64 = HKDF-SHA256(salt = "graffito/mlkem/v2",
                          ikm  = BIP-39 seed bytes (64),
                          info = "seed/v2" || network(1) || account(4 BE)
                                 || index(4 BE) || alg_id(1))`
   (or, equivalently, a dedicated hardened BIP-32 path whose private key
   is never used on secp256k1 and never exported). Pinned by new frozen
   test vectors; the v1 vectors stay pinned too.
2. Advertise v2: `own_public_key`/share flows hand out the v2 key.
3. Keep v1 decrypt-only: notes already sent to a v1 key must still open.
   The note's ML-KEM prefix carries no key id, so unlock tries v2 then
   v1 (ML-KEM implicit rejection + the AEAD tag make a wrong key fail
   cleanly). Cost: one extra decapsulation on v1 notes.
4. Contacts must be given the new public key; until they re-import it,
   their notes keep going to v1. The UI should say so ("ask contacts to
   update your post-quantum key").
5. Raw-key imports (WIF/hex) have no seed: v2 is not possible there. Either
   keep v1 with a visible warning, or generate a random ML-KEM key stored
   beside the secret (then it must be backed up separately).
6. Passport Prime app pins notes-core from this repo: it is shelved, but
   its derivation would need the same v2 change if it ever ships.

## Questions for the maintainer
- Go ahead with v2 plus v1 decrypt-only (steps 1-4)?
- Raw-key imports: v1 with a warning, or a random stored key?

## Tests (to write first once approved)
- v2 vectors per level, pinned; v1 vectors unchanged.
- v2 key differs from v1 and does not change when only the leaf changes.
- A note sealed to a v1 key still opens after upgrade; a note sealed to
  v2 opens; a wrong key fails.

## As built (2026-12-11)
- **Root: the BIP-32 master, not the raw BIP-39 seed bytes.**
  `ikm = master_secret(32) || master_chain_code(32)`, salt
  `graffito/mlkem/v2`, info `seed/v2 || coin_type(4 BE) || account(4 BE)
  || index(4 BE) || alg_id(1)` (notes-core `mlkem_seed_v2` /
  `mlkem_keypair_v2`). Using the master means a mnemonic and the master
  xprv of the same wallet give the same key, and master-xprv imports get
  v2 too. The master's public key never goes on chain and sits above the
  hardened BIP-86 levels, so neither an on-chain key nor a shared account
  xpub reaches it. Residual: a shared *master* xpub would expose it;
  graffito never exports one.
- **App side:** `identity::MlKemV2Root` is built in `realize` for mnemonic
  and depth-0 xprv material. `pqkeys::receive_keypair` (advertise, show,
  export) returns v2 when there is a root, else v1.
  `pqkeys::receive_secrets` returns v2 then v1, and the app's
  `mlkem_secrets_for` now uses it, so v1 notes keep opening.
- **No master (account xprv, WIF, hex):** keeps v1, unchanged. A warning
  in the UI is a follow-up.
- **Not done here, follow-ups:** telling the user to send contacts the new
  key; the CLI example still uses v1; a note with both ML-KEM and a
  password re-runs Argon2id once per secret tried, so v1 notes of that kind
  now take up to three extra Argon2id runs (fix: derive the password key
  once in notes-core and try each secret against it); Passport Prime.
- **Tests:** notes-core `v2_*` and `pinned_v2_derivation_vectors_per_level`
  (independent HKDF cross-check, every coordinate matters, v1 != v2, v2
  opens its own note and v1 does not); app-core `receive_v2_tests`
  (mnemonic and master xprv agree, no-master material keeps v1, secret
  order, a v1-sealed and a v2-sealed note both open, watch-only gets
  nothing). The v1 vectors are untouched and still pass.
