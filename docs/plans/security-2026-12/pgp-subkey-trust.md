# PGP import: check the ML-KEM subkey's binding, revocation and expiry

Part of the Dec 2026 security audit follow-up.

## Intent
`pgp_import` took the first algorithm-35 (ML-KEM-768+X25519) subkey it
found and used it for note encryption without checking any signature.
Anyone could graft their own ML-KEM subkey under a contact's certificate
(the fingerprint shown is the contact's primary key), or keep using a
subkey its owner revoked or let expire.

## Plan
`app-core/src/pgp_import.rs`, new `check_subkey_trust`, run before the ek
or secret is extracted, for public and secret certificates:
1. Primary key carries a valid key revocation -> refuse.
2. Only signatures that verify against the PRIMARY key over THIS subkey
   count; any valid subkey revocation -> refuse.
3. No valid binding signature -> refuse.
4. Newest valid binding has a key expiration time in the past -> refuse.
5. Certificates whose primary key is the ML-KEM key (cannot sign, so
   nothing is bound) -> refuse. RFC 9980 only puts ML-KEM in subkeys.
New `ImportError::Untrusted(reason)` with a user-facing message.
6. A subkey that fails 1-4 is skipped, not fatal: a certificate whose
   owner revoked an old ML-KEM subkey and added a new one imports the new
   one. `Untrusted` is returned only when no ML-KEM subkey passes
   (review finding, 2026-12-11).

Out of scope: primary-key expiry and user-ID validity. Who the primary key
belongs to stays with the fingerprint check in the UI.

## Tests (fail with the check stubbed out, pass with it)
- `subkey_bound_by_a_different_primary_is_rejected` (grafted subkey)
- `revoked_subkey_is_rejected` (public and secret armor)
- `expired_subkey_is_rejected`
- `subkey_without_binding_signature_is_rejected`
- `a_bad_subkey_before_a_valid_one_is_skipped` (revoked or unbound first
  subkey, valid second one; public and secret armor)
- `properly_bound_subkey_is_still_accepted`, plus all existing import tests

## Risks
- Too strict: a real certificate with an unusual but valid binding (for
  example one rpgp can't verify) would be refused. The error says why, and
  the user can import the key as graffito-native armor instead.
- Too loose: primary-key expiry and user-ID validity are not checked, so
  an expired certificate whose subkey binding is still valid is accepted.
- When several ML-KEM subkeys pass, the first valid one is used, not the
  newest. Certificates with more than one live ML-KEM subkey are rare.
- Depends on rpgp 0.20's signature verification being correct.

## Done when
`cargo test -p app-core --lib` passes.
