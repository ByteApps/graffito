# Native UI: UX review and decisions

Status: DECIDED (2026-12-11) by Claude, at Sal's direction to judge the
proposals against the requirements already given: the app should feel
simple, natural and intuitive; each platform uses its own newest native look;
every feature and the Rust core stay. Companion to
`native-ui-migration.md`, whose "UX rethink" section this completes. Plan
only; no code has changed.

## How this was reviewed

- All 28 Slint screens rendered with `scripts/render-all.sh` (28 PNGs,
  480×900) and read one by one, with the `.slint` sources for labels and the
  repo's `CLAUDE.md` for how each flow behaves.
- Tap and decision counts below come from reading the screens and sources.
  I did not drive the running app, so treat them as approximate; they are
  re-counted on the native builds in each wave.
- No user testing. These are judgments, and the plan's pre-cutover test with
  people who have not seen the app is what can overturn them.

One finding concerns the verification loop, not the design: **8 of the 28
baseline renders are empty or nearly empty** (terms, notebooks, home, note,
activity, coins, account-picker, public-keys), because `preview_mock` only
fills some screens. A comparison against a blank screen proves nothing, so
the shared fixture is extended to give every screen realistic content before
it is used as a baseline. That is its own change with its own new set of
reference renders; the byte-identical check for the shell extraction then
runs against that set.

## Who the app is for

The Settings footer says "For bitcoiners by bitcoiners", and the features
(coin control, external signers, descriptors, dice entropy) confirm it. So
"simple" here does not mean hiding Bitcoin. It means a newcomer can write and
read a note without meeting any of it, and an expert finds every tool where
a wallet user would look. Standard Bitcoin terms stay where they are the
standard; app-invented or developer terms go.

## What makes it feel complicated today

1. **First run opens with an expert's menu.** Five doors, the first being
   "Import a key" with "mnemonic, xprv, WIF, or 32-byte hex … BIP-85 child",
   then a second screen asking where randomness should come from.
2. **Nothing tells a new user the next step.** After creating a key the app
   shows a notebook list, then an empty notebook reading "No notes yet —
   fund the address above, then compose". Why money is needed, how much, and
   how to add it are not said.
3. **Settings is fourteen sections in one scroll**, each headed by a
   paragraph: Identity, iCloud backup, Network, Bitcoin node, Block explorer,
   Note size limit, Compose defaults, Transaction locktime, Coins, Separate
   spending wallet, Sweep wallet, Dangerous area, Quantum keys, About & help.
   Money actions and key exports sit between preferences.
4. **Compose shows its machinery.** Five status pills, a gear, a six-row
   cost table with "Dust to self" and "Leftover (dust rule)", an encryption
   algorithm caption, and a button labelled "Sign + review…".
5. **One job spread over several screens**: pay-from and change; export
   PSBT and import signed PSBT; public keys, private keys, quantum keys,
   iCloud backup and the recovery words.
6. **Words that describe the implementation**: Identity, Spot check,
   Dangerous area, Funding wallets, Note size limit, 80 compat, chunk.
7. **Text does the work layout should do.** Most screens explain themselves
   in small grey paragraphs.

## Structure

Three top-level areas, the same on every platform:

| Area | Holds |
|---|---|
| **Notes** | Notebooks, a notebook's notes, a note, writing a note |
| **Wallet** | Balance, receive, coins, transactions, combining coins, sending funds out, external wallets, the spending wallet |
| **Settings** | Keys and backup, quantum protection, network and node, writing defaults, contacts, advanced, help |

- **iPhone:** a three-tab bar (Notes, Wallet, Settings); the write button
  floats above it on the Notes tab.
- **Mac:** sidebar with a Notebooks section and a Wallet section (Coins,
  Transactions, External wallets); Settings in the standard Settings window.
- **Android:** a three-item navigation bar; the write button is the FAB on
  Notes.

This replaces the Notes / Activity / Settings tabs sketched in the migration
plan. Activity becomes "Transactions" inside Wallet, because it is the money
view; a note's own status moves onto the note.

## Decisions

A = accepted, M = accepted with a change, R = rejected, D = deferred.

### Flows

| # | Proposal | Verdict | Decision |
|---|---|---|---|
| 1 | One welcome with two choices | A | "Create a new key" (24 words, this device's randomness) and "I already have a key". A key found saved on the device is offered above both. "More options" under Create holds 12 and 18 words. Dice are a door of their own, "Create with dice", on a phone with no key, and the first item under "More options" when a key is saved or lost (2026-12-27; `docs/DESIGN.md` has the current dice screen) |
| 2 | Fold terms into the welcome page | R | The disclaimer stays its own first page with its own "I understand and accept". It is a legal acknowledgement; a checkbox would weaken it for one saved tap |
| 3 | Import | M | One field that takes anything, with Paste, Scan and File beside it and the existing live format detection saying what was recognised. The format list leaves the headline and becomes help text |
| 4 | Land in the notebook when there is only one | A | The notebook list is one step back, and is the landing screen as soon as there are two |
| 5 | Guide funding | A (new) | An empty notebook explains in two sentences that a note costs a small network fee, shows the address as QR with Copy and Share, and updates by itself when funds arrive. This is presentation only; no feature is added |
| 6 | Address and QR off the home card | M | A compact balance row with a Receive button stays at the top of the notes list; the full QR lives in the Receive sheet and in the empty state |
| 7 | Senders filter as native search and filter | A | Search field plus a filter menu (chips on Android). The stored rule stays an exclusion set, so new senders always show |
| 8 | Compose on one screen | M | To field with contact suggestions and a scan button; the note; one cost line; one "Options" row. The To field starts with a "My notebook" token the user can replace. An empty field meaning "self" was rejected as invisible behaviour |
| 9 | Pills and gear card | M | Merged into the single Options row, which summarises the note in words ("Private · normal fee · quantum on") and opens a sheet with one row per setting. That sheet is today's gear card; the five pills go. "Reset to defaults" and "Make this my default" stay in the sheet |
| 10 | Cost | A | One line, "Costs about 587 sats (≈ $0.42)", that expands to the breakdown. In the breakdown "Dust to self" becomes "Kept in your notebook" and "Leftover (dust rule)" becomes "Too small to return, added to the fee" |
| 11 | Pay from and Change in one sheet | A | Source, coin selection, then change destination as the last section |
| 12 | Confirm leads with a sentence | M | The sentence and the note text come first, warnings always visible. Inputs, outputs, fee rate and locktime sit in a "Transaction details" disclosure that remembers whether the user keeps it open, since this audience often will |
| 13 | Pending status on the note | A | Status, Speed up and Rebroadcast appear on the note; the same actions remain in Transactions |
| 14 | One Wallet area | A | As in Structure above |
| 15 | Sweep and consolidate | M | Two entries in Wallet that open the same form, as today. Sweep keeps its destination step |
| 16 | External signing as one flow | A | Three steps in one place: show or save the transaction, sign on the other device, scan or load it back. It ends on the normal confirm screen |
| 17 | Keys and backup together | A | Recovery phrase and its backup check, iCloud backup, public keys, and "Export private keys" at the bottom in destructive styling behind authentication. One format on screen at a time, as today |
| 18 | Quantum keys screen | M | Top: "Your quantum key" with Share, level fixed at the 768 default. An Advanced disclosure holds the level picker, the private-key backup, and the separate non-seed key with its import |
| 19 | Smaller Settings | A | Keys and backup; Quantum protection; Network (network, node, explorer); Writing defaults; Contacts; Advanced (account, note size, locktime); Help and about; "Use a different key…" last, in destructive styling |
| 20 | Contacts | M | Picking happens inside the To field. Managing (rename, remove, iCloud sync, a contact's quantum key) gets its own place in Settings so it is not hidden inside compose |
| 21 | Explainers where terms first appear | A | One sentence behind an info button at each term; the long grey paragraphs go |
| 22 | Searchable help | D | Not needed for cutover. The four help texts ship as they are in a native reader |
| 23 | Threads or conversation view | — | Not proposed. It would be a new feature, outside this migration |

### Words

| Today | Verdict | Becomes |
|---|---|---|
| Sign + review… / Build transaction to sign | A | "Review". The watch-only path continues to "Sign on another device" |
| Broadcast | M | "Publish note" for notes, which says what happens and that it is public and permanent; "Send" for moving funds. The details still say the transaction is broadcast |
| Sweep wallet… | A | "Send all funds out", captioned "Sweep" |
| Consolidate wallet… | A | "Combine coins", captioned "Consolidate" |
| Funding wallets | M | "External wallets" (the app already says "+ External wallet…"), not "Other wallets", which says nothing |
| Pay from | R | Stays. It is already plain; "Pay with" is no clearer |
| Quantum keys | R | Stays as the object's name; the Settings entry is "Quantum protection". "Post-quantum key" is longer and no plainer |
| Identity | A | "Your key" |
| Switch identity — new seed or different key… | A | "Use a different key…" |
| Spot check | A | "Check your backup" |
| Dangerous area | A | Dropped; destructive styling and the existing warnings carry it |
| Note size limit, 80 compat | A | Under Advanced as "Note size", with "Compatibility with older relays" as the 80-byte choice |
| Separate spending wallet | M | Name stays; described as "Keep fee money apart from your notebook address" |
| Notebook, Coins, Private, Public, Gift, PSBT, xpub, descriptor, SeedQR | — | Stay |

The `cb:` log names, Rust identifiers and file formats do not change.

## The six common tasks

Approximate, counted from the screens, typing excluded. "Expert choices" are
decisions a newcomer cannot be expected to make.

| Task | Today | After |
|---|---|---|
| First note from a fresh install (create a key; funds arrive from elsewhere) | 9 taps, 2 expert choices, and no hint that funding is needed | 7 taps, none, with the funding step explained |
| Note to an existing contact | about 5 | 4 |
| Read a newly received note | 2 (notebook, note) | 1 with one notebook, else 2 |
| See the recovery phrase again | 3 plus authentication, at the bottom of Settings under "Dangerous area" | 3 plus authentication, first item in Settings |
| See balance and coins | 3 (Settings, scroll, View wallet coins) | 1 (Wallet tab) |
| Send all funds out | about 6, starting in Settings | about 5, starting in Wallet |

The gain is mostly in where things are and what they are called, not in tap
counts.

## Resulting screens

| Area | Full screens | Sheets and dialogs |
|---|---|---|
| First run | Disclaimer, Welcome, Recovery words, Check your backup, Import, Dice | More options |
| Notes | Notebooks, Notes, Note, Write, Review | Options, Pay from (with change), Receive, scan, rename, filters |
| Wallet | Wallet, Coins, Transactions, Send funds / Combine, External wallets, Sign on another device | Add wallet, Speed up |
| Settings | Settings, Keys and backup, Private keys, Public keys, Quantum protection, Network, Writing defaults, Contacts, Advanced, Help reader | Account picker, confirmations |

27 full screens against 28 today, so **the migration plan's "roughly 18
destinations" was wrong** and is corrected there. Screens that stop being
screens: entropy source, pay-from, change, add funding wallet, import signed
PSBT, account picker, and the separate terms and info readers (one reader).
New ones: Wallet, Network, Writing defaults, Advanced, Keys and backup,
which were sections of the Settings scroll.

## How each area should feel

| Area | iPhone | Mac | Android |
|---|---|---|---|
| First run | Full-screen pages, one decision each, one glass button at the bottom | A centred window with the same steps; Return advances | Full-screen pages, one filled button; back steps backwards |
| Notes | Large-title list, swipe a note for Copy and Reply, pull to refresh, search in the bar | Sidebar, list, detail; arrow keys, ⌘F | Collapsing large top bar, swipe actions, pull to refresh, search bar |
| Write | Sheet over the list, keyboard up at once, Review in the top bar, drag down asks keep or discard | Sheet on the window; ⌘N, ⌘Return, Esc asks first | Full screen from the FAB; Review in the top bar; back asks first |
| Review | Pushed inside the sheet; prominent Publish; haptic, then the list with the note pending | Same sheet; Publish is the default button | Pushed; filled Publish; snackbar afterwards |
| Wallet | Balance header, grouped rows, destructive rows red with a confirmation dialog | Sidebar section; toolbar buttons for Combine and Send out | Balance header, list items with supporting text, dialogs |
| External signing | Stepper in one sheet; camera opens in place | Sheet with Open and Save beside the QR | Stepper; camera opens in place |
| Keys | Grid of words, capture blocked, Face ID on reveal | Same, Touch ID or password | Same, `FLAG_SECURE`, biometric prompt |
| Settings | Grouped list, one level of push | Settings window with tabs | List with sections |

## What stays exactly as it is

Every capability; the backup check; authentication before any private key is
shown, one format at a time; the explicit final confirmation before anything
is broadcast; capture-proof secret screens (behind the "Block screenshots"
setting, off by default since 2026-12-18), with the Recents thumbnail always
blank on Android: the native app's minimum is Android 14 (Sal, 2026-12-18,
"yes, set the minimum to Android 14"), the releases still getting security
fixes, and every one can turn the thumbnail off; the dice flow and its live hash;
Compose defaults and per-note overrides that die with the note; the `cb:`
log lines; everything in the three core crates and on chain.

## Effect on the migration plan

- Waves keep their order. Wave 3 (Settings) and wave 5 (Wallet) change
  shape: Settings is built as the short list, Wallet as its own area.
- The shell gains a few routes (Wallet, Network, Writing defaults, Advanced,
  Keys and backup) and loses the ones that became sheets. View state per
  feature is unchanged.
- The fixture extension above is added to M0.
- The feature-parity check and tests F1–F14 are unaffected: they are written
  against tasks and action identifiers.
