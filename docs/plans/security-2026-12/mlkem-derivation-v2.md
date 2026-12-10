# ML-KEM receive keys v2: derive from the seed, not the secp256k1 leaf

Status: PROPOSED. Needs the maintainer's decision before any code, because
it changes a FROZEN-once-shipped derivation in notes-core.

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
