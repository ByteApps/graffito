# Graffito design guide

The living guide for how the native Graffito apps (SwiftUI on iOS, iPadOS and
macOS; Jetpack Compose on Android; one shared Rust shell) should look, read
and behave today. Implementers build to it and the design reviewer checks
against it.

- `docs/plans/` holds frozen records of how decisions were reached
  ([native-ui-ux.md](plans/native-ui-ux.md),
  [native-ui-migration.md](plans/native-ui-migration.md)). Where a plan and
  the code differ, the code is current and this guide says so.
- [DESIGN-REVIEW.md](DESIGN-REVIEW.md) is the reviewer's checklist and the
  checks learned from past rounds. This guide does not repeat them.
- Where this guide says "not decided", ask before inventing. Then record the
  answer here.

## Who it is for

Bitcoiners. "Simple" does not mean hiding Bitcoin. It means a newcomer can
write and read a note without meeting any Bitcoin machinery, and an expert
finds every tool where a wallet user would look. Standard Bitcoin terms stay
(coins, PSBT, xpub, descriptor); app-invented or developer terms go
(plan: `native-ui-ux.md`, "Who the app is for").

The six common tasks every screen change is measured against:

1. First note from a fresh install (create a key, funds arrive from elsewhere).
2. A note to an existing contact.
3. Read a newly received note.
4. See the recovery phrase again.
5. See the balance and coins.
6. Send all funds out.

Fewer taps and fewer expert choices on these six is the goal; a newcomer
makes no expert choice on the first.

## Principles

- **Native controls first.** Use the control the platform provides. Build a
  custom view only where none exists (QR from its module matrix, dice grid,
  recovery-word grid). A hand-built copy of a platform control is rejected
  (migration plan, "Design").
- **Each platform in its own newest look.** iOS and macOS 26 glass on the
  navigation and control layer only, never on content. Android Material 3
  Expressive.
- **Layout does the explaining, not grey paragraphs.** A one-sentence
  explainer sits behind an info button at the term (`native-ui-ux.md`,
  decision 21).
- **Explain money where it matters.** An empty notebook says a note costs a
  small network fee and how to fund it. Cost is one line that expands.
- **Irreversible actions confirm.** Publish, reset, reveal a key and send all
  keep an explicit final step. Destructive rows are red and confirm.
- **Secrets are capture-proof and never copied casually.** Recovery words
  have no regenerate action. Private keys show behind device authentication,
  one format at a time. Screenshot blocking is a Settings switch, off by
  default.
- **Every error says what happened and what to do.**
- **Light and dark both supported.**
- **Addresses, txids, keys and PSBTs are monospaced and middle-truncated.**
- **The shell owns logic and words that both platforms share** (security
  copy, statuses, errors). A front end draws views and sends actions.
  See [ARCHITECTURE.md](ARCHITECTURE.md).

## Words

Checked against the Kotlin and Swift sources and `graffito-shell/src` on this
branch. Use the left column.

| Use | Avoid (superseded) | Notes |
|---|---|---|
| key | identity, seed (in everyday copy) | Settings title and reset row: "Use a different key…" (Android). The shell still has an internal action doc "Switch identity"; it is not user-facing. |
| recovery phrase | mnemonic, entropy, RNG | Apple's navigation title is "Write these words down" and its copy says "recovery words"; both are in use. Not decided which wins. |
| Check your backup | Spot check | Both platforms. |
| I already have a key | Import a key (as the headline) | Both platforms. The import screen can say "Import key". |
| Publish note (a note), Send (funds) | Broadcast, Sign + review | Android's confirm button. Review is the screen title. |
| Review | Sign + review… | Android. Watch-only path: "Sign on another device". |
| Send again | Rebroadcast | The plan and Android use it. The shell's internal doc comments still say Rebroadcast. |
| Speed up | bump (user-facing) | Text button on a pending note. |
| Transactions | Activity | Android screen title. Apple's route is still named `activity` in code only. |
| Wallet | Coins (as the area name) | Third of three tabs. |
| External wallets | Funding wallets | |
| Combine coins ("Consolidate") and Send all funds ("Sweep") | Consolidate wallet…, Sweep wallet… | Android uses the plain words with the old term as caption. Apple screens not built yet. |
| Quantum keys (object), Quantum protection (setting) | Post-quantum key | Both names are in the Android code. |
| Writing defaults, Note size, Transaction details | Compose defaults, Note size limit, 80 compat | Android. |
| Pay from | Pay with | Stays. |
| My notebook | (empty To field) | The To field's first token. |

**Plan-vs-code conflicts**

- Primary welcome button: plan and Apple say "Create my key"; Android says
  "Create a new key". Not decided. Pick one and change the other.
- Recovery words "Copy": the approved mockup and DESIGN-REVIEW.md say no copy
  action. Android has none. Apple's `BackupWordsScreen.swift` still has a Copy
  button. Treat Apple's as a defect until the owner decides.
- Android Settings uses sections "Key and account", "Notes", "Connection",
  "Advanced", "General". The plan's "Keys and backup", "Network" and "Help and
  about" groupings are superseded by these (and the mockup bullet in the
  migration plan, "Design").

## Structure

Three top-level areas on every platform (plan: `native-ui-ux.md`,
"Structure"): **Notes** (notebooks, a notebook's notes, a note, Write,
Review), **Wallet** (balance, receive, coins, Transactions, Combine, Send all
funds, External wallets, the spending wallet), **Settings**.

First run: terms (its own page, own "I understand and accept"), then Welcome
(Create / I already have a key / More options / saved-key row), recovery
words, Check your backup, or Import, or dice. The account picker is a
scrolling list with "Show more accounts".

| | iPhone | Mac | iPad | Android |
|---|---|---|---|---|
| Top level | `TabView`: Notes, Wallet, Settings (`apple/Graffito/RootView_iOS.swift`, `Navigation.swift`) | `NavigationSplitView` sidebar plus a `Settings`-style `TabView` for General and About (`RootView_macOS.swift`) | not decided in code | `ShortNavigationBar`, three items (`ui/Navigation.kt`) |
| Drill-in | `NavigationStack` | split view | not decided | Navigation bound to the shell's route stack |
| Write and Review | sheet over the list (plan) | sheet on the window (plan) | not decided | `ModalBottomSheet` for pickers; Compose is a screen from the FAB; Review is a pushed screen |
| Primary create action | glass button bottom toolbar (plan) | toolbar | not decided | FAB on a notebook's notes, extended FAB on Notebooks |

State of the build today: Android has all screens. Apple has the onboarding
flow, terms, backup words, quiz, dice, import, account picker and info
built; every other route shows `PlaceholderScreen`
(`apple/Graffito/Screens/PlaceholderScreen.swift`). For unbuilt Apple
screens, follow the plan's per-platform notes
(`native-ui-ux.md`, "How each area should feel").

## Control choices

Only what the code does. "Plan" means a plan decision not yet in code.

| Element | SwiftUI | Compose |
|---|---|---|
| Lists and rows | `Form`, `List`, native list buttons | `LazyColumn` with `ListItem` rows |
| Top bar and title | `.navigationTitle`, large titles | `ScreenScaffold`: `LargeFlexibleTopAppBar`, or `TopAppBar` when `compact` (`ui/ScreenScaffold.kt`) |
| Primary button | `primaryButton()`: orange capsule, black label, min 44 pt; `.glassProminent` on iOS | `Button` (filled), `heightIn(min = 48.dp)` |
| Secondary button | `secondaryButton()`: `.bordered`, label colour | `OutlinedButton`, `FilledTonalButton`, `TextButton` |
| Text input | `TextField`; monospaced for keys and words | `OutlinedTextField` through `ui/ShellField.kt` (syncs with the shell's input sequence; `sensitiveClipboard` for secrets) |
| Confirm of a destructive or irreversible step | `.alert` with a destructive role, `.confirmationDialog` | `AlertDialog` |
| Pickers and detail sheets | `.sheet` (macOS root, QR scan); detents: plan | `ModalBottomSheet` (receive, sender filter, compose options) |
| Disclosures | `DisclosureGroup` ("More options") | expandable `ListItem` ("Transaction details", remembered open) |
| Menus | `Menu` | `DropdownMenu` |
| Filters | not built | `FilterChip` ("From" opens a sheet) |
| Toggles | `Toggle` | `Switch` |
| Refresh | not built | `PullToRefreshBox` |
| Feedback after an action | not decided (plan: inline plus haptic) | `Snackbar` (for example "Note published.") via `LocalScreenSnackbars`; copy feedback not decided |
| Progress | not decided | `CircularProgressIndicator`, `LinearProgressIndicator` |
| QR scanner | `AVCaptureSession` preview in a sheet (`Screens/QRScanner.swift`) | CameraX in `ui/screens/ScannerScreen.kt` |
| QR display | custom, drawn from the module matrix | custom (`ui/QrCode.kt`) |
| Back | system back; `BackButton.swift` on macOS | system and predictive back through `BackHandler` |
| Search | not built | not built; plan: native search plus a sender filter |

## Visual tokens

Both native apps use platform defaults. Neither has a brand palette beyond one
accent. Do not add one without deciding it here first.

| Token | Value | Where |
|---|---|---|
| Brand orange | `#F7931A`, for the primary action only | `apple/Graffito/Theme.swift` (`Color.bitcoinOrange`) |
| Label on orange | black (about 9:1; white would be about 2.2:1) | `Theme.swift` |
| App tint (SwiftUI) | the system accent; orange is not used for controls | `Theme.swift` header comment |
| Launch background | `#0B0F14` | `Assets.xcassets/LaunchBackground.colorset/Contents.json` |
| Android light and dark | Material baseline `lightColorScheme()` and `darkColorScheme()` | `android/native/app/src/main/java/com/byteapps/graffito/ui/Theme.kt` |
| Android dynamic colour | on by default (`dynamic = true`), replaces the baseline | same file; `minSdk` 34 |
| Android orange | not used | no match in the Kotlin sources |

The Slint app (being replaced) carries the old dark-only brand palette in
`ui/theme.slint`: background `#0B0F14`, card `#151B23`, line `#26303C`, text
`#E6EDF3`, muted `#8B98A5`, accent `#F7931A`, good `#3FB950`, warn `#D29922`,
bad `#F85149`. These are history, not a spec for the native apps. Use the
system semantic colours for success, warning and error. Mapping status colours
is not decided.

**Type.** No custom fonts or scale.

- SwiftUI: system text styles (`.largeTitle.bold()`, `.title2.bold()`,
  `.headline`, `.body`, `.subheadline`, `.footnote`); `.system(.body,
  design: .monospaced)` for keys and words (`Screens/FlowComponents.swift`).
- Compose: `MaterialTheme.typography` roles only (`displaySmall`,
  `headlineMedium`, `titleMedium`, `bodyLarge`, `bodyMedium`, `bodySmall`,
  `labelLarge`), no `sp` literals in screens.

**Spacing and shape.** Not a defined scale.

- Compose uses `dp` literals: 16 and 8 for padding and gaps, 12, 24, 4. The
  most common value is 48, the minimum touch target. Corner shapes come from
  Material.
- SwiftUI uses stock padding; macOS sidebar selection is a 10 pt rounded
  rectangle at 25% accent; the onboarding icon tile is a 24 pt continuous
  rounded rectangle.
- A spacing and radius scale is not decided.

## Accessibility baseline

- **Touch targets:** at least 44 pt on Apple, 48 dp on Android
  (`heightIn(min = 48.dp)` on every Android control; Apple's
  `primaryButton()` and `secondaryButton()` rows keep `minHeight` 44 or 32
  inside a 44 row).
- **Font scale:** Dynamic Type and Android font scale to the largest sizes
  with no ellipsis on status, date, label or address. At accessibility sizes
  the layout changes (Apple's onboarding unpins its buttons and stacks;
  `OnboardingScreen.swift`). DESIGN-REVIEW.md has the check.
- **Identifiers:** every control carries a stable id named after its action,
  from the generated list `graffito-shell/src/ids.rs` (snapshot
  `graffito-shell/tests/snapshots/ids.txt`): `onboarding.door-create`,
  `ui.nav-back`, and `screen.<route>` on each screen root. Apple sets it with
  `.driverID(...)` (`apple/Graffito/DriverID.swift`), Android with
  `testTag` through `android/native/app/src/main/java/com/byteapps/graffito/Ids.kt`.
  `IdentifiersTest` rejects any other string. A new control needs an id from
  the shell, not a hand-typed one.
- **Labels:** VoiceOver and TalkBack labels are set alongside the ids
  (`.accessibilityLabel`, `contentDescription`). Icon-only controls always
  have one.
- **Secrets:** words and private keys are redacted wrapper types
  (`RedactedSecret.swift`, `RedactedSecret.kt`), the window is capture-proof
  while shown (Android `ui/SecureWindow.kt`), and the Recents thumbnail is
  blank on Android.
- **Colour:** do not carry meaning by colour alone; label the status.

## Changing this guide

- Edit this file in the same PR as the UI change it describes. A PR that
  changes a word, a control choice or a token without touching this file is
  incomplete.
- Fill in a "not decided" entry only with a decision from the owner, and note
  it in the PR.
- Reviewer findings that are lasting rules go into
  [DESIGN-REVIEW.md](DESIGN-REVIEW.md), in the learned-checks list, not here.
- Do not edit the plans in `docs/plans/` to match; they are records.
