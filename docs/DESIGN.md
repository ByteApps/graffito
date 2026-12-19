# Graffito design guide

How the native Graffito apps look, read and behave: SwiftUI on iPhone, iPad and Mac, Jetpack Compose on Android, over one shared Rust shell ([ARCHITECTURE.md](ARCHITECTURE.md)). Designers and implementers build to this file. The design reviewer checks work against it.

- **Plans are records.** `docs/plans/` ([native-ui-ux.md](plans/native-ui-ux.md), [native-ui-migration.md](plans/native-ui-migration.md)) says how decisions were reached and is not edited to match later changes. Where a plan and this guide differ, this guide is current.
- **[DESIGN-REVIEW.md](DESIGN-REVIEW.md) is the reviewer's checklist**, including the checks learned from past rounds. They are not repeated here.
- **Paths.** Short Kotlin paths (`ui/...`, `Ids.kt`) are under `android/native/app/src/main/java/com/byteapps/graffito/`. The Slint app's `ui/theme.slint` is at the repo root.
- **Every change to this file is reviewed by the `design-reviewer` agent** before it merges, like any UI change.
- An item marked **recommended, pending owner OK** is this guide's proposal. It waits for the owner: do not build it until the owner answers, then replace the mark with the answer. Two of them reverse a decision recorded in the plans (orange on controls, Android dynamic colour) and say so.

## Point of view

The user is a bitcoiner, anywhere from a first-week newcomer to someone who runs a node and signs on a separate device. They write short notes that are published in Bitcoin transactions. A newcomer must be able to write and read a note without meeting Bitcoin machinery. An expert must find every tool where a wallet user would look.

Three mistakes cannot be undone, and the design exists to prevent them:

1. **Losing the key.** There is no account and no reset. The recovery phrase is the only way back.
2. **Sending to the wrong place.** A published transaction is final.
3. **Thinking a note is private when it is public.** A public note is readable by anyone, forever.

Principles, each with the rule it implies:

| Principle | Rule |
|---|---|
| The platform already designed the control | Use the native control. Write a custom view only where the platform has none (QR code, dice keypad, recovery-word grid). A hand-built copy of a native control is rejected. |
| Platform-correct beats identical | Same content, words and flow everywhere. Look, navigation and feedback follow each platform. |
| Viewer first, one main action | A screen shows its content first and has one main action. Everything else is secondary, in a menu, or one level down. |
| Seamless over prompts | Do not ask what the app can decide. A dialog is only for a choice that cannot be undone. Never confirm a safe action. |
| Plain words | Say what happens to the user's note or money, not how. Standard Bitcoin terms stay (coins, PSBT, xpub, descriptor). App-invented and developer terms go. |
| The key is the user's only copy | The backup screen has no Copy and no regenerate. Secret screens are protected from capture. A private key shows only after device authentication, one format at a time. |
| Money moves only after a review | Every publish and send ends on Review, which states in one sentence what will happen, with the destination and cost visible. Nothing is broadcast before its button is pressed. |
| Visibility is never implied | Private or Public is written as a word wherever a note is written, reviewed, listed or read. Review says who can read it ("Only you can read it." / "Anyone can read it, forever."). |
| Layout explains, not paragraphs | One sentence behind an info button at the term. No blocks of grey explanatory text. |
| Explain money where it matters | An empty notebook says a note costs a small network fee and shows how to fund it. Cost is one line that expands. |
| Every error is actionable | An error says what happened and what to do, next to its cause, with the action if one exists. |
| The shell owns shared words | Security copy, statuses and errors come from the shell (`graffito-shell/src/copy.rs`, `graffito-core/`). A front end draws views and sends actions. |

Every screen change is measured against six common tasks: first note from a fresh install, a note to a contact, reading a received note, seeing the recovery phrase again, seeing the balance, and sending all funds out. A newcomer makes no expert choice on the first.

## Words

Use the left column on every platform.

| Use | Never use | Why |
|---|---|---|
| key | identity, seed, wallet (for the secret) | One word for what the user creates, imports and backs up. "Use a different key…", "Replace the saved key?" |
| Create a new key | Create my key | Decided. The welcome screen's main action on every platform. |
| I already have a key | Import a key (as the headline) | Says the user's situation, not the mechanism. The import screen itself can say "key". |
| Continue with saved key | Use it, Restore | The main action when a saved key is found. |
| recovery phrase; its parts are "words" | mnemonic, seed phrase, entropy, RNG | See the recommendation below. |
| Check your backup | Spot check, quiz | Names the purpose. Fields are "Word 3", "Word 7". |
| Review | Sign + review, Build transaction | The screen before anything is published. Watch-only continues to "Sign on another device". |
| Publish note (a note), Send (funds) | Broadcast | Says what happens. "Publishing…" and "Sending…" while busy. |
| Send again | Rebroadcast | Decided. |
| Speed up | Bump, RBF | Text button on a pending note or transaction. |
| Private, Public | encrypted, plaintext | With the Review sentence above. |
| Wallet (the area), coins (what it holds) | Coins (as the area name) | |
| Transactions | Activity | The money view inside Wallet. |
| External wallets | Funding wallets | |
| Combine coins | Consolidate (alone) | "Consolidate" may be the caption. |
| Send all funds out | Sweep (alone) | "Sweep" may be the caption. |
| Quantum key (the object), Quantum protection (the setting) | Post-quantum key | |
| Writing defaults, Transaction details | Compose defaults | |
| Pay from | Pay with | |
| My notebook | Self, an empty To field | The To field's first token and the sender label for the user's own notes. |
| Use a different key… | Switch identity, Reset | Last in Settings, destructive, confirmed. |

**Recommended, pending owner OK: "recovery phrase".** The secret is called the *recovery phrase*; "words" names its parts ("Write down your recovery phrase", "Enter words 3, 7 and 11 of your recovery phrase"). Reason: the shell's copy, DESIGN-REVIEW.md and Android already say it, it is the term other wallets and their help pages use, and a single noun reads as one thing to protect. Apple's title "Write these words down" becomes "Write down your recovery phrase".

Android's Settings sections are current: Key and account, Notes, Connection, Advanced, General. Apple's Settings uses the same groups when it is built. Log names, Rust identifiers and file formats keep their old words; they are not user-facing.

## Structure and navigation

Three areas on every platform: **Notes** (notebooks, a notebook's notes, a note, Write, Review), **Wallet** (balance, receive, coins, Transactions, Combine coins, Send all funds out, External wallets) and **Settings**.

First run has no tabs or sidebar: terms on its own page with its own "I understand and accept", then Welcome, then the recovery phrase and Check your backup, or import, or dice. One decision per page, the main action pinned at the bottom.

The shell owns navigation. A front end derives its stack from the shell's route and sends back as an action; it keeps no navigation state of its own (`apple/Graffito/Navigation.swift`, `android/native/app/src/main/java/com/byteapps/graffito/ui/Navigation.kt`).

| | iPhone | iPad | Mac | Android phone |
|---|---|---|---|---|
| Top level | `TabView`, three tabs, minimises on scroll (`apple/Graffito/RootView_iOS.swift`) | Sidebar, as on Mac (approved mockup) | `NavigationSplitView`: sidebar with Notebooks and a Wallet group (Coins, Transactions, External wallets) (`apple/Graffito/RootView_macOS.swift`) | `ShortNavigationBar`, three items |
| Drill-in | `NavigationStack` per tab, large titles, swipe back | Sidebar, list, reading pane | Sidebar, list, detail; back button in the detail toolbar | `ScreenScaffold` with a collapsing large top bar; system and predictive back |
| Settings | Tab; grouped list, one level of push | Sidebar item | Standard `Settings` scene (⌘,) with tabs | Tab; sectioned list |
| Write | Full-height sheet over the list | Sheet | Sheet on the window; ⌘N, ⌘Return | Full screen from the FAB |
| Review | Pushed inside the Write sheet | Same | Same sheet; Publish is the default button | Pushed screen, button pinned in the bottom bar |
| Create action | Main button in the bottom toolbar | Toolbar button | Toolbar button | FAB on a notebook; extended FAB on Notebooks |
| Terms | Full-screen cover on first run | Same | Sheet | Full screen |
| First run | Full-screen pages | Centred readable column | Whole window, centred column, Return advances | Full-screen pages |

**Recommended, pending owner OK: iPad.** No iPad-specific layout is in code. At regular width use the Mac's `NavigationSplitView`; at compact width (Slide Over, narrow Split View) fall back to the iPhone tabs. Sheets are form sheets. This departs from the approved mockup in one place: the mockup gives iPad a tabbed settings window like the Mac's, but iPadOS has no Settings scene, so Settings is the last sidebar item and opens a grouped list. Reason: one structure for two platforms, and the compact fallback is what the system expects of a split view.

Android tablets and foldables are not designed. The phone layout runs there until they are.

Built today: Android has every screen. Apple has first run (welcome, terms, recovery phrase, backup check, dice, import, account picker, info); every other route shows `apple/Graffito/Screens/PlaceholderScreen.swift`, and the Mac split view has two columns, not yet three.

## Native controls

What each recurring element is on each platform. Android cells describe code. Apple cells end with their state: **built** (in code today), **plan** (decided in the plans or the approved mockup, not built), or **rec.** (**recommended, pending owner OK**, because Android's choice exists and Apple's does not).

| Element | SwiftUI | Compose (Material 3) |
|---|---|---|
| Lists and settings | `Form` with sections: built. `List` for long content: plan | `LazyColumn` of `ListItem`; section headers as text |
| Main action | `primaryButton()` in `apple/Graffito/Theme.swift`, pinned with `bottomAction`: built | Filled `Button`, pinned in the scaffold's `bottomBar`; FAB for create |
| Secondary action | `secondaryButton()` (`.bordered`) and `Menu`: built. Toolbar items: plan | `OutlinedButton` or `FilledTonalButton`; `TextButton` inline; `DropdownMenu` for overflow |
| Destructive action | `Button(role: .destructive)`, last in its group: built (in the replace-key alert) | Row or button in `colorScheme.error`, last in its group |
| Confirm (cannot be undone) | `.alert` for a warning with two outcomes; `.confirmationDialog` for discard: built | `AlertDialog`; the destructive button in the error colour |
| Sheets and pickers | `.sheet`: built (scanner, Mac terms). Detents `.medium` for a picker, `.large` for a task: rec. | `ModalBottomSheet` |
| Options hidden by default | `DisclosureGroup`: built | Expandable `ListItem`, open state remembered; `DropdownMenu` for "More options" |
| Text fields | `TextField` in a `Form`, monospaced for keys: built. `TextEditor` for the note: plan | `OutlinedTextField` through `ui/ShellField.kt`, which keeps typing in step with the shell |
| Secret input | Autocorrection and capitalisation off: built | `ShellField` with `sensitiveClipboard` |
| Toggles and choices | `Toggle`: built. `Picker`: plan | `Switch`, `RadioButton`, `Checkbox`, `FilterChip` |
| Feedback after an action | No toast. The result appears where the user is looking (the note lands in the list as pending; a Copy button reads "Copied" for two seconds), with `.sensoryFeedback` on iPhone and a VoiceOver announcement carrying the shell's message: rec. (the plan says only "inline feedback with a haptic") | `Snackbar`: "Note published." above the FAB, and the shell's toast text (copied, sent again, sped up, failed) |
| Progress | `ProgressView` inside the busy button with a busy label ("Publishing…"); determinate `ProgressView(value:)` for a multi-part scan: rec. | `CircularProgressIndicator` in the busy button; `LinearProgressIndicator` for a multi-part scan |
| Field or form error | Status line under the controls: built. Section footer under the field; the reason a main button is disabled beside that button: rec. | `supportingText` with `isError`; the reason a main button is disabled sits in the bottom bar |
| App cannot continue | `ContentUnavailableView` with "Try again" (`apple/Graffito/Screens/RootOverlays.swift`): built | Full-screen message with a restart action (`FailedScreen` in `ui/GraffitoRoot.kt`) |
| Empty state | `ContentUnavailableView`, saying what belongs here, with one action: rec. | Title, one sentence, one action, centred (External wallets does this; some lists show bare text, see defects) |
| Refresh | `.refreshable`: plan | `PullToRefreshBox` |
| Filter and search | `.searchable` plus a filter `Menu`: plan | One "From" `FilterChip` opening a sheet with search |
| QR scanner | Camera preview in a large sheet (`apple/Graffito/Screens/QRScanner.swift`): built | CameraX in a full-screen window of its own, so it opens above any sheet or dialog |
| QR display | Custom, drawn from the shell's module matrix; tap to enlarge: plan | Same (`ui/QrCode.kt`) |
| Recovery phrase | Custom numbered word grid, capture protection: built. No Copy: see defects | Same, with no Copy |
| Private key export | After device authentication, one format at a time, Copy through the concealed clipboard: plan | Same; the clipboard entry is marked sensitive |
| Addresses, txids, keys | `MonoLine` (monospaced, one line, middle-truncated, selectable): built | `MonoText` in `ui/screens/Common.kt` |
| Back | System back and swipe; `BackButton` carries the id: built | System and predictive back, routed to the shell |

**Recommended, pending owner OK: Android drops its snackbar for Copy.** The system shows its own clipboard confirmation on every supported release, so the app's "Address copied" is a second message for one tap. This reverses the migration plan's "snackbars for Copied". Snackbars stay for results the system does not announce.

Rules that go with the table:

- An error is never an alert. Alerts are for decisions.
- A dialog has one commit button, and it commits every field in the dialog.
- Anything that can open from inside a sheet or dialog (the scanner) opens above it.
- Creating a key while a saved key or wallet file exists asks first ("Replace the saved key?"), on every platform.

## Visual system

Both apps use platform defaults plus one brand colour. Add nothing else without recording it here first.

### Colour

| Token | Today | Where |
|---|---|---|
| Brand orange `#F7931A`, black label (about 9:1; white would be about 2.2:1) | Apple: fill of the main action only. Android: not used | `apple/Graffito/Theme.swift` |
| Tint and selection | Apple: system accent. Android: Material scheme roles | `Theme.swift`; `android/native/app/src/main/java/com/byteapps/graffito/ui/Theme.kt` |
| Android scheme | Dynamic colour on; stock Material baseline when off | `Theme.kt` (`GraffitoTheme(dynamic = true)`) |
| Android status | Confirmed `primary`, pending `tertiary`, dropped or orphaned `error` | `statusColor` in `ui/screens/HomeScreen.kt` |

The migration plan said orange is not used for controls. The Apple code since made it the main action, and that is the better call: the one main action gets the same face everywhere. This guide follows the code.

**Recommended, pending owner OK: orange marks the main action on every platform, and nothing else.** One filled orange button with a black label per screen. Never orange text, icons, selection or status: orange text on a light background fails contrast. Android gets one shared main-button helper with those two colours.

**Recommended, pending owner OK: Android turns dynamic colour off** and ships fixed light and dark schemes generated from the orange seed, written out in `Theme.kt`. Reasons: (1) what design review sees is what every user sees, where dynamic colour gives each phone a palette nobody reviewed; (2) status hues stop depending on the wallpaper; (3) the app matches its icon and the Apple apps. A fixed brand scheme is still fully Material. If the owner keeps dynamic colour, the orange main button and the status table below still apply.

**Recommended, pending owner OK: status colours.** A status is always an icon and a word. Colour goes on the icon; the words stay in the label colour. The normal state is quiet, so a list of healthy notes carries no colour.

| Meaning | Apple | Android | Shown as |
|---|---|---|---|
| Confirmed (normal) | `.secondary` | `onSurfaceVariant` | Word only |
| Pending | `.secondary` | `onSurfaceVariant` | Clock icon and "Pending" |
| Success (a check passed) | `Color.green` | One added `success` colour, light and dark | Checkmark and a word |
| Warning | `.primary` on a filled warning triangle | `tertiary` | Icon and a sentence |
| Error, dropped, destructive | `Color.red`; `role: .destructive` | `colorScheme.error` | Icon, what happened, what to do |

A warning is carried by its icon and sentence, not a hue: yellow fails icon contrast on a light background and orange is taken. Adopting this changes Android's `statusColor` (confirmed and pending become neutral) and adds one `success` colour to `Theme.kt`.

**Dark mode.** Light and dark both ship, following the system. Use semantic colours only (`.primary`, `.secondary`, `.background`; Material roles), no hex values in screens. The orange button is the same in both. Review every screen in both. The old Slint palette (`ui/theme.slint`, dark only) is history, not a source of tokens.

### Type

System text styles only, so text follows the user's size setting. No custom fonts. Emphasis by weight, not colour.

- SwiftUI: `.largeTitle`, `.title2`, `.headline`, `.body`, `.subheadline`, `.footnote`; `.system(.body, design: .monospaced)` for keys and words. `.system(size:)` is for decorative symbols only.
- Compose: `MaterialTheme.typography` roles (`headlineMedium`, `titleMedium`, `bodyLarge`, `bodyMedium`, `bodySmall`, `labelLarge`). No `sp` literal in a screen; a size the roles lack (the note's reading size) is defined once in the theme and named (rec.).

### Spacing and shape

**Recommended, pending owner OK: adopt each platform's own scale, no shared custom one.** Reason: native controls already carry their platform's spacing, and a shared scale would make custom views disagree with the controls beside them.

- SwiftUI: let `Form`, `List`, stacks and `.padding()` use their defaults. Give a number only inside a custom view, from 4, 8, 12, 16, 20, 24. Corners come from the control; a custom shape uses a continuous rounded rectangle.
- Compose: the 4 dp grid (4, 8, 12, 16, 24). Screen margins come from the shared column in `ui/screens/Common.kt`, not from each screen. Corners come from `MaterialTheme.shapes`.
- Glass (iOS and macOS 26) belongs to bars, floating buttons and sheets, never to content.

## Accessibility baseline

- **Labels.** Every control has a VoiceOver or TalkBack label. Icon-only controls always have one; decorative icons have none (`contentDescription = null`). A status read aloud includes its word.
- **Ids.** Every control and screen root has a stable id from the shell's generated list (`graffito-shell/src/ids.rs`, snapshot `graffito-shell/tests/snapshots/ids.txt`). An id is the shell action the control sends, as `<group>.<action>` in kebab case (`onboarding.door-create`, `ui.nav-back`; the Wallet tab is `settings.open-coins`), plus `screen.<route>` on a screen root and `modal.<name>` on a dialog. Apple sets it with `.driverID(...)` (`apple/Graffito/DriverID.swift`); Android with `testTag` from `android/native/app/src/main/java/com/byteapps/graffito/Ids.kt`. Never hand-type an id: add the action to the shell and regenerate.
- **Font scaling.** Every screen works at the largest system size: nothing truncated on a status, date, label or address, nothing unreachable. At accessibility sizes a pinned bottom bar may unpin and rows may stack. One allowed exception: labels inside a pinned bar may stop growing at the largest non-accessibility size, so the bar does not cover the screen (`bottomAction` in `apple/Graffito/Screens/FlowComponents.swift`).
- **Touch targets.** At least 44 pt on Apple and 48 dp on Android, including text buttons and icon buttons.
- **Contrast.** 4.5:1 for text, 3:1 for icons and control outlines, in light and dark. Never colour alone: pair it with an icon or a word.
- **Capture protection on secret screens** (recovery phrase, private keys, a scan of a secret). The "Block screenshots" setting is on by default in release builds and off in debug builds (in code for Android only; see defects).
  - Android: `FLAG_SECURE` while the setting is on (`ui/SecureWindow.kt`); the Recents thumbnail is always blank.
  - Mac: the window is excluded from screenshots and recording while a secret is shown (`apple/Graffito/PlatformHost.swift`).
  - iPhone and iPad: the system offers no way to block a screenshot. The app covers itself in the app switcher, and the screen says to write the words on paper.

## Known defects against this guide

For the design pass. Each is a place where code and guide disagree today.

1. Apple recovery-phrase screen (`apple/Graffito/Screens/BackupWordsScreen.swift`) has a Copy button. Remove it.
2. The same screen has an "Advanced" disclosure with "Generate new words" and text that says "entropy" and "RNG". No regenerate once the words are shown; the randomness option belongs under "More options" on Welcome, as on Android.
3. Apple Welcome (`apple/Graffito/Screens/OnboardingScreen.swift`) says "Create my key". It is "Create a new key".
4. Apple offers a saved key as a "Use it" row. It should be the main action, "Continue with saved key", as on Android.
5. Apple's recovery-phrase title is "Write these words down" (pending the recovery-phrase decision).
6. Apple passes "Block screenshots" off as its default in every build (`apple/Graffito/AppModel.swift`), and the shell's comment says on for Android release builds only. Owner question: does "on by default in release builds" include Apple?
7. Apple shows the shell's toast message nowhere. Build the feedback row of the control table.
8. The Mac sidebar is hand-built rows and the Mac main button is a custom button style, because the test driver's in-process render cannot draw the native ones. Both break "native controls". Fix the driver, then use a sidebar `List` and the system button.
9. Apple's dice count (`apple/Graffito/Screens/DiceScreen.swift`) is fixed 44 pt text; it does not scale.
10. Apple's status line (`apple/Graffito/Screens/FlowComponents.swift`) is red footnote text. Check its light-mode contrast; the status rule puts red on the icon.
11. Android's note body (`ui/screens/NoteScreen.kt`) sets `20.sp` inline. Move it to a named style in the theme.
12. Android has no orange main button and uses dynamic colour (pending the colour decisions).
13. iPad has no layout of its own (pending the iPad decision).
14. "Consolidate to" is the account-picker title on both platforms (`apple/Graffito/Screens/AccountPickerScreen.swift`, `ui/screens/KeyScreens.kt`). It should read "Combine coins into".
15. The shell's toast text still says "Rebroadcast ok", "Rebroadcast failed", "Consolidated" and "Speed-up broadcast failed" (`graffito-shell/src/app/pending.rs`). Use "Sent again", "Coins combined", "Speed up failed", and say what to do on failure.
16. Android empty states for Transactions and Pay from are bare text (`ui/screens/ActivityScreen.kt`, `ui/screens/PayFromScreen.kt`). Give them the title, sentence and action form.

## Changing this guide

- Change it in the same PR as the UI change it describes. A PR that changes a word, a control choice or a colour without touching this file is incomplete.
- Every change to this file goes to the `design-reviewer` agent, with screenshots where the change is visible.
- Replace a "recommended, pending owner OK" mark only with the owner's answer, and say so in the PR.
- When a defect above is fixed, delete its line.
- A lasting rule found in review goes into [DESIGN-REVIEW.md](DESIGN-REVIEW.md), in its learned-checks list, not here.
- Do not edit `docs/plans/` to match. Plans are records.
