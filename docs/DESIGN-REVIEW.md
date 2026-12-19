# Design review profile

Graffito's project profile for the `design-reviewer` subagent. The agent's
general rubric (platform fidelity, ergonomics, ease of use, intuitiveness)
is generic; it reads this file for what is specific to Graffito and lets it
override the general rubric where they differ. When a review round misses
something, add the check to the last list here. The living design guide it
checks against: [docs/DESIGN.md](DESIGN.md). How to run a review:
[docs/native-verify.md](native-verify.md), "Design review"; the merge bar:
[docs/REVIEW.md](REVIEW.md).

## Graffito (branch `native-ui`)

A Bitcoin "notebook": people write short notes that are published on-chain (pending, then confirmed), with a wallet balance, receive, coins and transactions. Onboarding: create a key (12, 18 or 24 words, optionally from dice rolls), write down the recovery phrase, check the backup, import an existing key, and an account picker. It is being ported from a Slint UI (`ui/`) to SwiftUI and Compose.
- Read `docs/plans/native-ui-migration.md` (Design, the approved mockup's decisions, and the verification loop), `docs/plans/native-ui-ux.md` (decisions and targets) and `docs/native-verify.md` in the checkout the brief names. Run directories come from `scripts/native-verify.sh`: `sheets/` and `shots/<platform>/`.
- The six common tasks to count: first note from a fresh install, note to a contact, read a received note, back up or see the recovery phrase, see the balance, move funds out.
- Words: "key" for what you create or import, "recovery phrase" for the words. Keep entropy, RNG, mnemonic, xpub, BIP-86, sweep, consolidate and similar out of everyday screens.
- Recovery phrase safety: no copy to clipboard, no regenerating words after they've been shown, no screenshots of it.
- A newcomer writes and reads a note without meeting Bitcoin machinery; the money a note costs and why funds are needed are explained where they matter.
- Checks learned from earlier rounds (each one was missed once):
  - Before judging anything, confirm every expected screenshot exists and is not black or blank; a missing or black shot is a coverage blocker.
  - Read every screen at the largest font first: an ellipsis on a status, date, label or already-shortened address is a blocker.
  - In a filtered or "Only" state, the chip, the sheet's checkboxes, the hidden count and the visible list must agree; if they don't, say whether the shot could be hand-built test state.
  - Every error or bad state (dropped, orphaned, failed) says what happened and what to do, with the action if one exists.

