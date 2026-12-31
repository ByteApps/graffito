# Graffito design guide

How the native Graffito apps look, read and behave: SwiftUI on iPhone, iPad and Mac, Jetpack Compose on Android, over one shared Rust shell ([ARCHITECTURE.md](ARCHITECTURE.md)). Designers and implementers build to this file. The design reviewer checks work against it.

- **Plans are records.** `docs/plans/` ([native-ui-ux.md](plans/native-ui-ux.md), [native-ui-migration.md](plans/native-ui-migration.md)) says how decisions were reached and is not edited to match later changes. Where a plan and this guide differ, this guide is current. Where this guide is silent, the approved mockup as recorded in the migration plan ("Design") holds.
- **[DESIGN-REVIEW.md](DESIGN-REVIEW.md) is the reviewer's checklist**, including the checks learned from past rounds. They are not repeated here.
- **Paths.** Short Kotlin paths (`ui/...`, `Ids.kt`) are under `android/native/app/src/main/java/com/byteapps/graffito/`. The Slint app's `ui/theme.slint` is at the repo root.
- **Every change to this file is reviewed by the `design-reviewer` agent** before it merges, with screenshots where the change is visible.
- An item marked **recommended, pending owner OK** is this guide's proposal. It waits for the owner: do not build it until the owner answers, then replace the mark with the answer. None is open as of 2026-12-19.

## Point of view

The user is a bitcoiner, anywhere from a first-week newcomer to someone who runs a node and signs on a separate device. They write short notes that are published in Bitcoin transactions. A newcomer must be able to write and read a note without meeting Bitcoin machinery. An expert must find every tool where a wallet user would look.

Three mistakes cannot be undone, and the design exists to prevent them:

1. **Losing the key.** There is no account and no reset. The recovery phrase (or the key backup) is the way back. A copy in the Google backup or iCloud backup, where the user has one, is a second one and never replaces it.
2. **Sending to the wrong place.** A published transaction is final.
3. **Thinking a note is private when it is public.** A public note is readable by anyone, forever.

Principles, each with the rule it implies:

| Principle | Rule |
|---|---|
| The platform already designed the control | Use the native control. Write a custom view only where the platform has none (QR code, dice keypad, recovery-word grid). A hand-built copy of a native control is rejected. |
| Platform-correct beats identical | Same content, words and flow everywhere. Look, navigation and feedback follow each platform. |
| Viewer first, one main action | A screen shows its content first and has one main action. Everything else is secondary, in a menu, or one level down. |
| Seamless over prompts | Do not ask what the app can decide. A confirmation dialog is only for a choice that cannot be undone; never confirm a safe action. (A dialog that takes input, such as rename, is a form, not a confirmation.) |
| Plain words | Say what happens to the user's note or money, not how. App-invented and developer terms go. Standard Bitcoin terms (coins, PSBT, xpub, descriptor, sweep and consolidate as captions) stay, but only where a wallet user looks for them: Wallet, External wallets, key export, Advanced. They never appear on the main surface of Notes, Write or Review, or on the default first-run path. Inside those areas they may appear only behind Options → Pay from, inside Transaction details, and in the Sign on another device steps. |
| The key is the user's only copy | The recovery phrase has no Copy and no regenerate, on any screen. Secret screens are protected from capture ([Capture protection](#capture-protection)). A private key shows only after device authentication, one format at a time. |
| Money moves only after a review | Every publish and send ends on Review, which states in one sentence what will happen, with the destination and cost visible. Nothing is broadcast before its button is pressed. |
| Visibility is never implied | Private or Public is written as a word wherever a note is written, reviewed, listed or read. Review says who can read it ("Only you can read it." / "Anyone can read it, forever."). |
| Layout explains, not paragraphs | One sentence behind an info button at the term. No blocks of grey explanatory text. |
| Explain money where it matters | An empty notebook says a note costs a small network fee and shows how to fund it. The cost lines are always shown; Transaction details start collapsed. |
| Every error is actionable | An error says what happened and what to do, next to its cause, with the action if one exists. |
| The shell owns shared words | Security copy, statuses, errors, and the capture setting's label and caption for each platform come from the shell (`graffito-shell/src/copy.rs`, `graffito-core/`). A front end draws views and sends actions. |

Every screen change is measured against six common tasks. Targets are from `native-ui-ux.md` ("The six common tasks"), typing excluded:

| Task | Target |
|---|---|
| First note from a fresh install (create a key; funds arrive from elsewhere) | 7 taps, no expert choice |
| A note to an existing contact | 4 taps |
| Read a newly received note | 1 tap with one notebook, else 2 |
| See the recovery phrase again | 3 taps plus authentication |
| See the balance and coins | 1 tap |
| Send all funds out | About 5 taps |

## Words

Use the left column on every platform.

| Use | Never use | Why |
|---|---|---|
| key | identity, seed, wallet (for the secret) | One word for what the user creates, imports and backs up. "Use a different key…", "Replace the saved key?" |
| Google backup (Android), iCloud backup (Apple) | backup (alone), cloud backup, Block Store | Names where the key's copy lives. The switch reads "Back up to your Google Account" / "Back up to iCloud". Exception: "your backup" only on Welcome and its replace warning, where the source is not known. |
| Create a new key | Create my key | Decided. The welcome screen's main action on every platform. |
| I already have a key | Import a key (as the headline) | Says the user's situation, not the mechanism. The import screen itself can say "key". |
| Continue with saved key | Use it, Restore | The main action when a saved key is found. |
| recovery phrase; its parts are "words" | mnemonic, seed phrase, entropy, RNG | Decided 2026-12-19, below. |
| Check your backup | Spot check, quiz | Names the purpose. Fields are "Word 3", "Word 7". |
| Review | Sign + review, Build transaction | The screen before anything is published. Watch-only continues to "Sign on another device". |
| Publish note (a note), Send (funds) | Broadcast | Says what happens. "Publishing…" and "Sending…" while busy. |
| Send again | Rebroadcast | Decided. |
| Speed up | Bump, RBF | Text button on a pending note or transaction. |
| Private, Public | encrypted, plaintext | With the Review sentence above. |
| Wallet (the area), coins (what it holds) | Coins (as the area name) | |
| Transactions | Activity | The money view inside Wallet. |
| External wallets | Funding wallets | |
| Combine coins | Consolidate (alone) | "Consolidate" may be the caption, in Wallet only. |
| Fewest coins; Smallest coins first (how coins are picked) | Combine coins, Use all coins | In Settings and Pay from. Neither spends every coin. Each has a hint: "Lowest fee now"; "Tidies up small coins; the fee may be higher". |
| Compatible with older relays; pieces (note size) | Compatibility, chunk, bytes per output | Older relays take one 80-byte piece, so it helps short notes only. |
| Delivery takes at least 330 sats per recipient. | dust | Under the gift field in Settings, above it in the Gift sheet. |
| Send all funds out | Sweep (alone) | "Sweep" may be the caption, in Wallet only. |
| Quantum key (the object), Quantum protection (the setting) | Post-quantum | |
| Writing defaults, Transaction details | Compose defaults | |
| Pay from | Pay with | The place for who pays, which coins, and where the leftover goes. |
| leftover (what remains after the note and its fee); Change (the title of its section and sheet) | leftover funds, left over, remainder | "Leftover" in every sentence and row. "Change" is the name wallets use, so it stays as the title, and in "Fix the change" and "Change address". The section is the last one of Pay from, not a place of its own. |
| My notebook | Self, an empty To field | The To field's first token and the sender label for the user's own notes. |
| Contacts (the row in Settings and its screen); Add a contact, Add contact, New contact, Edit contact, Your contacts | Send to, Recent, recipient (on that screen) | From Settings the list is edited and nothing is sent. "Send to" and "Recent" stay on the screens that pick a recipient. |
| Use a different key… | Switch identity, Reset | Last in Settings, destructive, confirmed. |

**Decided 2026-12-19: "recovery phrase".** The secret is called the *recovery phrase*; "words" names its parts ("Write down your recovery phrase", "Enter words 3, 7 and 11 of your recovery phrase"). Reason: the shell's copy, DESIGN-REVIEW.md and Android already say it, it is the term other wallets and their help pages use, and a single noun reads as one thing to protect.

Settings groups, on every platform: Key and account, Notes, Connection, Advanced, General (Android has them; Apple's are not built). "Contacts" is the first row of Notes, above the writing defaults: it is about who notes go to, not about the key. It is not in the Writing defaults opened from a draft. On its screen a tap on a row edits the contact, so the row's menu has only Remove; an address that is not saved yet opens as "New contact". Log names, Rust identifiers and file formats keep their old words; they are not user-facing.

## Structure and navigation

Three areas on every platform: **Notes** (notebooks, a notebook's notes, a note, Write, Review), **Wallet** (balance, receive, coins, Transactions, Combine coins, Send all funds out, External wallets) and **Settings**.

First run has no tabs or sidebar: terms on its own page with its own "I understand and accept", then Welcome. "Create a new key" goes straight to the recovery phrase (24 words, this device's randomness), then Check your backup. "Create with dice" is a door of Welcome on a phone with no key; with a saved or lost key it is the first item under "More options", where 12 or 18 words (with the line "12 and 18 words are safe today. 24 leaves more margin.") and "Add your own randomness…" always sit ("It can only add to this phone’s randomness."). There is no separate page asking where randomness comes from. "I already have a key" goes to import. One decision per page, the main action pinned at the bottom.

The shell owns navigation. A front end derives its stack from the shell's route and sends back as an action; it keeps no navigation state of its own (`apple/Graffito/Navigation.swift`, `ui/Navigation.kt`).

Android cells describe code. Apple cells end with **built**, **plan** (decided in the plans or the mockup, not built) or **guide** (this guide's choice where the plans are silent, not built).

| | iPhone | iPad | Mac | Android phone |
|---|---|---|---|---|
| Top level | `TabView`, three tabs, minimises on scroll (`apple/Graffito/RootView_iOS.swift`): built | Sidebar, as on Mac: plan | `NavigationSplitView`, sidebar with Notebooks and a Wallet group (Coins, Transactions, External wallets) (`apple/Graffito/RootView_macOS.swift`): built | `ShortNavigationBar`, three items |
| Drill-in | `NavigationStack` per tab, swipe back: built. Large titles: plan | Sidebar, list, reading pane: plan | Sidebar and detail with a back button: built. Third (list) column: plan | `ScreenScaffold` with a collapsing large top bar; system and predictive back |
| Settings | Tab: built. Grouped list, one level of push: plan | Last sidebar item, grouped list: plan | `Settings` scene (⌘,): built, with a placeholder General tab and About. One tab per Settings group, About inside General: guide | Tab; sectioned list |
| Write | Full-height sheet over the list: plan | Form sheet: plan | Sheet on the window; ⌘N, ⌘Return: plan | Full screen from the FAB |
| Review | Pushed inside the Write sheet: plan | Same: plan | Same sheet; Publish is the default button: plan | Pushed screen, button pinned in the bottom bar |
| Create action | Main button in the bottom toolbar: plan | Toolbar button: plan | Toolbar button: plan | FAB on a notebook, tonal while it is empty and nothing can pay for a note (Receive is the main button then); extended FAB on Notebooks |
| Terms | Full-screen cover on first run: built | Same: built | Sheet: built | Full screen |
| First run | Full-screen pages: built | Centred readable column: built | Whole window, centred column: built. Return advances: plan | Full-screen pages |

**Pay from is one place** (Android; not built on Apple): the summary, the sources with their coins, then Change as the last section. The options of a note have one row for it, with a line for who pays and a line for the leftover ("Leftover: back to your notebook"); each line says for itself when it was changed for this note. The row opens a short Pay from sheet: the payers, "Make this my default" right under them because it saves the payer only, then "Manage coins and sources…" and "Change where the leftover goes…". When an external wallet pays there is no payer to choose, so the row opens Pay from itself. "Change where the leftover goes…" opens Pay from with Change in view. Each place for the leftover has one short line. One short sheet is left beside this, the Change sheet. "Fix the change" opens it over the note, with the same places as Pay from and the address field. That button is next to Review, tonal so that it is seen, with the reason, whenever the typed address or the picked place is refused, whoever pays. When no address was typed, it is there after Sign. The sheet's "Choose who pays…" opens Pay from at its sources. Change is always there, as every note may have a leftover. A place that cannot be used has the reason right under the list, in the error colour: who pays, and where that payer can send the leftover. For a custom address it is under the field, and the field is red only when the address itself is not valid. Picking a place for the leftover stays on Pay from, as picking a coin does; Back ends in the note being written.

**Decided 2026-12-19: iPad.** No iPad-specific layout is in code. The root switches on `horizontalSizeClass`: regular width shows the Mac's `NavigationSplitView`, compact width (Slide Over, narrow Split View) shows the iPhone `TabView`. A split view left alone would collapse to a single stack, not tabs, which is why the root switches. Both roots are derived from the shell's route, so resizing loses nothing. Sheets are form sheets. One departure from the approved mockup: the mockup gives iPad a tabbed settings window like the Mac's, but iPadOS has no Settings scene, so Settings is the last sidebar item and opens a grouped list.

Android tablets and foldables are not designed. The phone layout runs there until they are.

Built today: Android has every screen. Apple has first run (welcome, terms, entropy source, recovery phrase, backup check, dice, import, account picker, info); every other route shows `apple/Graffito/Screens/PlaceholderScreen.swift`.

## Native controls

What each recurring element is on each platform. Android cells describe code. Apple cells end with their state: **built** (in code today), **plan** (decided in the plans or the mockup, not built), **decided** (an owner answer of 2026-12-19, not built), or **guide** (this guide's choice where the plans are silent, not built).

| Element | SwiftUI | Compose (Material 3) |
|---|---|---|
| Lists and settings | `Form` with sections: built. `List` for long content: plan | `LazyColumn` of `ListItem`; section headers as text |
| Main action | `primaryButton()` in `apple/Graffito/Theme.swift`, pinned with `bottomAction` (`apple/Graffito/Screens/FlowComponents.swift`): built | The shared main-button helper (see Colour), pinned in the scaffold's `bottomBar`; FAB or extended FAB where the main action is create |
| Secondary action | `secondaryButton()` (`.bordered`) and `Menu`: built. Toolbar items: plan | `OutlinedButton` or `FilledTonalButton`; `TextButton` inline; `DropdownMenu` for overflow |
| Destructive action | `Button(role: .destructive)`, last in its group: built (in the replace-key alert) | Row or button in `colorScheme.error`, last in its group |
| Confirm (cannot be undone) | `.alert` for a warning with two outcomes; `.confirmationDialog` for discard: built | `AlertDialog`; the destructive button in the error colour |
| Sheets and pickers | `.sheet`: built (scanner, Mac terms). Detents `.medium` for a picker, `.large` for a task: guide | `ModalBottomSheet` |
| Options hidden by default | `DisclosureGroup`: built | Expandable `ListItem`, open state remembered; `DropdownMenu` for "More options" |
| Text fields | `TextField` in a `Form`, monospaced for keys: built. `TextEditor` for the note: plan | `OutlinedTextField` through `ui/ShellField.kt`, which keeps typing in step with the shell |
| Secret input | Autocorrection and capitalisation off: built | `ShellField` with `sensitiveClipboard` |
| Toggles and choices | `Toggle`: built. `Picker`: plan | `Switch`, `RadioButton`, `Checkbox`, `FilterChip`. A switch that cannot be used dims its title and the switch only; the text under it says why, at full strength |
| Feedback after an action | No toast. The result appears where the user is looking (the note lands in the list as pending; a Copy button reads "Copied" for two seconds), with `.sensoryFeedback` on iPhone and a VoiceOver announcement carrying the shell's message: decided | `Snackbar` for "Note published." (above the FAB) and for the shell's result and failure messages (sent again, sped up, failed, "Copy failed"). None for a successful Copy. A failure snackbar carries its action (for example "Send again") and stays until dismissed; the failure also remains as the status line on the screen the user lands on |
| Progress | `ProgressView` inside the busy button with a busy label ("Publishing…"); determinate `ProgressView(value:)` for a multi-part scan: guide | `CircularProgressIndicator` in the busy button; `LinearProgressIndicator` for a multi-part scan |
| Field or form error | Status line under the controls: built. Section footer under the field; the reason a main button is disabled beside that button: guide | `supportingText` with `isError`; the reason a main button is disabled sits in the bottom bar; a refused or failed action on a screen with a pinned bar says so in that bar, above the main button (`PinnedStatus`) |
| App cannot continue | `ContentUnavailableView` with "Try again" (`apple/Graffito/Screens/RootOverlays.swift`): built | Full-screen message with a restart action (`FailedScreen` in `ui/GraffitoRoot.kt`) |
| Empty state | `ContentUnavailableView`, saying what belongs here, with one action: guide | Title, one sentence, one action, centred; the action is omitted when the same action is already on screen |
| Refresh | `.refreshable`: plan | `PullToRefreshBox` |
| Filter and search | `.searchable` plus a filter `Menu`: plan | One "From" `FilterChip` opening a sheet with search |
| QR scanner | Camera preview in a large sheet (`apple/Graffito/Screens/QRScanner.swift`): built | CameraX in a full-screen window of its own, so it opens above any sheet or dialog |
| QR display | Custom, drawn from the shell's module matrix; tap to enlarge: plan | Same (`ui/QrCode.kt`) |
| Recovery phrase (backup and key export) | Custom numbered word grid, filled down each column as the words are copied from paper; the column count is the platform's (two on iPhone, three on Mac, one at accessibility sizes): built. No Copy on the backup screen or on key export: built (Apple's key export is not built; the Slint backup screen still has one, D1). No text selection; SeedQR is the way to move it to another device: guide | Same order; three columns, fewer as the font grows. |
| Private key export, other formats (xprv, WIF, hex) | After device authentication, one format at a time; Copy through the concealed clipboard: plan | Same; pinned Copy, clipboard entry marked sensitive |
| Addresses, txids, keys | `MonoLine` (monospaced, one line, middle-truncated, selectable): built | `MonoText` in `ui/screens/Common.kt` |
| Back | System back and swipe; `BackButton` carries the id: built | System and predictive back, routed to the shell |

**Decided 2026-12-19: Android drops its snackbar for a successful Copy.** The system shows its own clipboard confirmation on every supported release, so "Address copied" is a second message for one tap. This reverses the migration plan's "snackbars for Copied". To make it buildable, the shell marks each toast with its kind (copied, result, failure), so a front end tells a successful copy from "Copy failed" without matching strings. Snackbars stay for results the system does not announce.

Rules that go with the table:

- An error is never an alert. Alerts are for decisions.
- A dialog has one commit button, and it commits every field in the dialog.
- Android: the order of a dialog's buttons is Material's own, also when they do not fit side by side. In a row the confirm button is last; stacked, it is on top and the other one is under it. The confirm button is the one that goes on ("Use it anyway", "Replace key"), except in the published-phrase question, where it is Cancel. Do not build a stack by hand to change this.
- Android: a dialog with an icon has its title centred, every line of it. The warning icon is in `onSurface`.
- Android: the Google backup switch shows only where the shell offers it. On the recovery phrase and import pages it is the last thing in the scroll, so that its text can grow without moving anything; its buttons ("Set screen lock", "Keep Google backup off", "Remove it") are in Settings only, under the row and outside its target. While the copy is being removed because the screen lock is gone, the warning icon comes before the text, in the row or in the hint under it.
- Android: a line in the pinned bar about an erase that failed (its check took too long, or the change could not be saved) is an error: the icon in `colorScheme.error` comes before it, the words stay in `onSurface`. The shell says which line is one (`status_erase_failed`); a check in progress or one not confirmed has none.
- Android: the text of a dialog that is longer than its room scrolls, with the arrow of the pinned bar under it while more is below (`DialogText`, `PinnedStatus`).
- Android: a restore from the backup asks for the network and the account in one dialog over Welcome. A refusal is under the field it is about. A tap outside does not close it, because closing it gives the key up; Cancel and back do.
- Anything that can open from inside a sheet or dialog (the scanner) opens above it.
- **Decided 2026-12-27: dice.** The dice mix with the phone's randomness unless the "Dice only" switch is on. It is off at first, keeps the rolls when flipped, and its whole row is the target. The screen always says whether the rolls alone recover the key: mixed requires no minimum; its count is shown against the number at which the dice alone would be enough ("12 of 99 rolls"), and from that number on the title says so ("99 rolls · Enough for 24 words"). It has no fingerprint, and its button is "Create key". Dice only shows the count as its title before the minimum is met ("12 of 99 rolls"), the minimum ("N more rolls needed" by the button, "1 more roll needed" for one), the fingerprint and how to check it, and "Create key from these rolls". The green check before the title is only for dice only, with enough rolls and no warning. In dice only, a pattern, or one number coming up too often, is a warning by the button; it never blocks. Mixed has no warning. The number keys do not move as rolls come in or as a warning appears: the room over them is reserved with fixed longest wordings, never with the live count's. On a window under 700 dp high, or with text at 1.3 times or larger, only the current mode's wordings are reserved, so there flipping the switch may move the keys; rolls and warnings still may not. On the low window the text of the pinned bar stops growing at 1.3 times.
- **Decided 2026-12-27: questions before an import.** A published example phrase, or one with many repeated words, is asked about with the shell's words; "Use it anyway" goes on and Cancel keeps the text. For a published phrase Cancel is the button that stands out and "Use it anyway" is in the error colour. The yes of each question waits half a second after it opens, so a double tap on one question cannot answer the next. The replace question follows as a second one. The front end asks nothing of its own before an import. No screen claims to measure how strong a phrase is.
- Creating or importing a key while a saved key or wallet file exists asks first ("Replace the saved key?"), then asks for device authentication (fingerprint, face, PIN or passcode), on every platform. There is no device authentication when the device has no screen lock or the saved key can no longer be opened; the question is still asked. Replacing or removing the quantum key, and "Use a different key…", follow the same order.
- The no-Copy rule for the recovery phrase wins over "Copy on key export": on the export screen the recovery-phrase format has no Copy; the other formats keep it. The phrase is for paper; xprv, WIF and hex are machine formats nobody copies by hand. The shell decides: the view's picked format says whether Copy is offered (`recovery`, as words or SeedQR: no button), and the shell refuses a copy of the phrase whatever a front end sends (`on_copy_secret`).
- When the chosen coins can never pay together, the message says why and what to choose instead, and offers "Choose coins" but never "Add funds": more money cannot fix it. A selection that is only too small keeps "Add funds".

## Visual system

Both apps use platform defaults plus one brand colour and one success colour. Add nothing else without recording it here first.

### Colour

**Decided 2026-12-19: the brand pair marks the main action on every platform, and nothing else.** The brand pair is the literal `#F7931A` fill with a black label (about 9:1; the fill is about 2.3:1 against white, so a white label would fail). It is used only by each platform's shared main-button helper: `primaryButton()` on Apple (`apple/Graffito/Theme.swift`, built), and on Android `MainButton`, `MainFab` and `MainExtendedFab` (`ui/Theme.kt`, built), used by the screen's main button and by the FAB and extended FAB, because create is that screen's main action (except an empty notebook nothing can pay for, where Receive takes the pair and the FAB is tonal). One per screen. The literal orange is never text, an icon, a selection or a status. This reverses the migration plan's "orange is not used for controls". Screens use no plain filled `Button`.

**Decided 2026-12-19: Android turns dynamic colour off** and ships fixed light and dark schemes. Reasons: what design review sees is what every user sees; status hues stop depending on the wallpaper; the app matches its icon and the Apple apps.

- The schemes are generated with Material Color Utilities, `SchemeTonalSpot`, seed `#F7931A`, standard contrast. Tonal Spot is Material's default variant and keeps surfaces calm, so the brand button stands out.
- The scheme's roles (`primary`, `primaryContainer`, `secondary`, `tertiary`, the surfaces and their `on` colours) are tonal derivatives of the seed, not the brand pair. They are used wherever Material uses them (text buttons, switches, selection, tonal buttons), always in their generated pairing, which meets the contrast rule below.
- Every role's light and dark value is written out in `ui/Theme.kt`, not computed at run time. The full tables are in `Theme.kt`, generated with `@material/material-color-utilities` 0.4.0. Summary:
- Apple keeps the system accent for tint and selection.

| Role | Light | on, light | Dark | on, dark |
|---|---|---|---|---|
| `primary` | `#86521A` | `#FFFFFF` | `#FEB876` | `#4B2800` |
| `secondary` | `#735943` | `#FFFFFF` | `#E2C0A4` | `#412C18` |
| `tertiary` | `#596239` | `#FFFFFF` | `#C1CC99` | `#2C340F` |
| `error` | `#BA1A1A` | `#FFFFFF` | `#FFB4AB` | `#690005` |
| `surface` | `#FFF8F5` | `#221A14` | `#19120C` | `#EFE0D5` |

**Decided 2026-12-19: status colours.** Every status has its word. Every status except the normal one also has an icon. Colour goes on the icon; the words stay in the label colour. The normal state is quiet, so a list of healthy notes carries no colour.

| Meaning | Apple | Android | Shown as |
|---|---|---|---|
| Confirmed (normal) | `.secondary` | `onSurfaceVariant` | Word only |
| Pending | `.secondary` | `onSurfaceVariant` | Clock icon and "Pending" |
| Success (a check passed) | Named colour asset `success`: light `#248A3D`, dark `#30D158` | `success`, added to `Theme.kt`: the tonal palette of `#248A3D`, tone 40 in light (`#006E28`), tone 80 in dark (`#79DC84`) | Checkmark and a word |
| Warning | `exclamationmark.triangle.fill` in `.primary` | Warning icon in `onSurface` | Icon and a sentence |
| Error, dropped, destructive | `Color.red`; `role: .destructive` | `colorScheme.error` | Icon, what happened, what to do |

A notice says nothing changed because the user cancelled or did not confirm; it uses the normal colour, no icon. Anything that failed, was refused, or cannot be read or opened is an error. The shell says which; front ends never guess from the words.

A warning is carried by its icon and sentence, not a hue: yellow fails icon contrast on a light background, the system green (`Color.green`) fails it too, and orange is taken.

**Dark mode.** Light and dark both ship, following the system. Use semantic colours only (`.primary`, `.secondary`, `.background`; Material roles), no hex values in screens. The brand pair is the same in both. Review every screen in both. The old Slint palette (`ui/theme.slint`, dark only) is history, not a source of tokens.

### Type

System text styles only, so text follows the user's size setting. No custom fonts. Emphasis by weight, not colour.

- SwiftUI: `.largeTitle`, `.title2`, `.headline`, `.body`, `.subheadline`, `.footnote`; `.system(.body, design: .monospaced)` for keys and words. `.system(size:)` is for decorative symbols only.
- Compose: `MaterialTheme.typography` roles (`headlineMedium`, `titleMedium`, `bodyLarge`, `bodyMedium`, `bodySmall`, `labelLarge`). No `sp` literal in a screen, for size or line height. **Decided 2026-12-19:** a style the roles lack (the note's reading size, the monospaced address line) is defined once in the theme and named.

### Spacing and shape

**Decided 2026-12-19: adopt each platform's own scale, no shared custom one.** Reason: native controls already carry their platform's spacing, and a shared scale would make custom views disagree with the controls beside them.

- SwiftUI: let `Form`, `List`, stacks and `.padding()` use their defaults. Give a number only inside a custom view, from 4, 8, 12, 16, 20, 24. Corners come from the control; a custom shape uses a continuous rounded rectangle.
- Compose: the 4 dp grid (4, 8, 12, 16, 24). The screen margin is Material's: 16 dp on a compact-width window, 24 dp at a window width of 600 dp or more (medium and expanded), set once (`screenMargin()` in `ui/screens/Common.kt`, used by the shared column `ScreenColumn`) and used by every screen and pinned bar; none sets its own horizontal padding. Full-width rows keep their own 16 dp, so a list of them adds `rowInset()`, the rest of the margin. Corners come from `MaterialTheme.shapes`.
- Glass (iOS and macOS 26) belongs to bars, floating buttons and sheets, never to content.

## Accessibility baseline

- **Labels.** Every control has a VoiceOver or TalkBack label. Icon-only controls always have one; decorative icons have none (`contentDescription = null`). A status read aloud includes its word.
- **Ids.** Every control and screen root has a stable id from the shell's generated list (`graffito-shell/src/ids.rs`, snapshot `graffito-shell/tests/snapshots/ids.txt`). An id is the shell action the control sends, as `<group>.<action>` in kebab case (`onboarding.door-create`, `ui.nav-back`; the Wallet tab is `settings.open-coins`), plus `screen.<route>` on a screen root and `modal.<name>` on a dialog. Apple sets it with `.driverID(...)` (`apple/Graffito/DriverID.swift`); Android with `testTag` from `Ids.kt`. Never hand-type an id: add the action to the shell and regenerate.
- **Font scaling.** Every screen works at the largest system size: nothing truncated on a status, date, label or address, nothing unreachable. At accessibility sizes a pinned bottom bar may unpin and rows may stack. One allowed exception: labels inside a pinned bar may stop growing at the largest non-accessibility size, so the bar does not cover the screen (`bottomAction`). A second exception: the recovery-phrase warning stops growing at the second accessibility size, so the words start on the first screen.
- **Every new or changed screen and dialog scrolls at the largest font.** On Android an emulator test shows it at 200% font in a 360 x 640 dp window, scrolls to its last element and taps each of its buttons (`GoogleBackupLargeFontTest`).
- **Touch targets.** At least 44 pt on Apple and 48 dp on Android, including text buttons and icon buttons.
- **Contrast.** 4.5:1 for text, 3:1 for icons and control outlines, in light and dark. Never colour alone: pair it with an icon or a word. The brand fill is about 2.3:1 against white; that is allowed because a filled button is identified by its label (about 9:1), not by its edge.

### Capture protection

A secret screen is hidden from capture as far as each platform allows. The setting defaults to **on in release builds, off in debug and test builds**, on every platform (decided 2026-12-19; a saved choice wins).

| Platform | Always on | Setting: label and what it controls |
|---|---|---|
| Android | The Recents thumbnail is blank | "Block screenshots". `FLAG_SECURE` on the window, and on dialog and scanner windows, while a secret screen is shown: no screenshots, recording or casting (`ui/SecureWindow.kt`) |
| iPhone, iPad | Nothing | "Hide in App Switcher", captioned "iPhone can't block screenshots. This hides secret screens in the App Switcher and while the screen is recorded or mirrored." ("iPad" on iPad). An opaque cover while the app is not active (`SecureCover`), and while the scene reports it is being captured (recording, AirPlay mirroring) |
| Mac | Nothing | "Block screenshots". The window is excluded from screenshots and screen recording while a secret screen is shown (`apple/Graffito/PlatformHost.swift`) |

The shell supplies the setting's label and caption for each platform; a front end does not write its own.

**Decided 2026-12-19:** on iPhone and iPad, secret screens are also covered while the screen is recorded or mirrored, under the same setting. On the Mac a private note counts as a secret screen like on Android, so the window leaves screenshots and screen sharing while one is open.

Which screens are secret. "Android" and "Apple" say what code protects today.

| Screen (route) | Secret | Android | Apple |
|---|---|---|---|
| Recovery phrase (backup words) | yes | yes | yes |
| Check your backup (quiz) | yes | yes | no |
| Import a key | yes | yes | no |
| Dice (the rolls are the key, or part of it) | yes | yes | no |
| Scanner, when scanning a key | yes | yes | no |
| Private keys export | yes | yes | yes (route listed; screen not built) |
| Quantum keys, and its private-key dialog | yes | yes | not built |
| Sign on another device (export and import of the transaction) | yes | yes | not built |
| A private note: reading it, writing it, and Review showing its text | yes | yes | not built |
| Everything else, including a public note | no | no | no |

On Apple, protection is driven by the route alone and ignores the setting (`apple/Graffito/AppModel.swift`); see D8.

## Known defects against this guide

For the design pass. Each is a place where code and guide disagree today. Each has a label, D and a number, that stays with it until it is fixed and is never reused, so a reference in code, a PR or a test keeps pointing at the same defect. A new defect takes the next unused label, and whoever adds it raises the number here by one. The number never goes down, even when the highest defect is fixed. When a defect is fixed, delete its item and add its label to the retired list. Next unused label: D37. Retired labels: D2, D6, D7, D15, D16, D17, D18, D20, D21, D24, D26, D27, D28, D30, D31, D33.

- **D1.** Apple's recovery-phrase Copy is gone, but the shell still has its "Recovery phrase copied" wording and routes a `backup-words` copy to the concealed clipboard (`graffito-shell/src/app/screens/ui.rs`), because the Slint app still has a Copy button (`ui/screens/backup-words.slint:45`). Remove that button first; then remove the wording and the routing, and only then can the shell refuse a `backup-words` copy.
- **D3.** Apple Welcome (`apple/Graffito/Screens/OnboardingScreen.swift`) says "Create my key". It is "Create a new key".
- **D4.** Apple Welcome's main action opens the entropy-source page (`apple/Graffito/Screens/EntropySourceScreen.swift`) before the recovery phrase. It goes straight to the phrase: Apple sends the create action Android uses (`DoorCreateDevice`), and that page leaves the flow. Apple's dice door goes through the same route today (it sends the create action, then picks "dice"); it sends `DoorCreateDice` instead.
- **D5.** Apple offers a saved key as a "Use it" row. It is the main action, "Continue with saved key", as on Android.
- **D8.** Apple capture protection: the default is off in every build (`apple/Graffito/AppModel.swift`), protection ignores the setting, and only backup words and private keys are covered. Wire the setting and its default, and add the routes in the table above. On iPhone and iPad, also show the cover while the scene reports it is being captured.
- **D9.** Apple shows the shell's toast message nowhere. Build the feedback row of the control table.
- **D10.** The Mac sidebar is hand-built rows and the Mac main button is a custom button style, because the test driver's in-process render cannot draw the native ones. Both break "native controls". Fix the driver, then use a sidebar `List` and the system button.
- **D11.** The Mac split view has two columns, not three, and its Settings tabs are a placeholder.
- **D12.** Apple's dice count (`apple/Graffito/Screens/DiceScreen.swift`) is fixed 44 pt text; it does not scale.
- **D13.** Apple's status line (`apple/Graffito/Screens/FlowComponents.swift`) is red footnote text. Put red on the icon and the words in the label colour.
- **D14.** iPad has no layout of its own. Build the size-class root.
- **D19.** Android shows a snackbar for "Address copied", "Txid copied" and "Note copied" (`ui/GraffitoRoot.kt`, text from `graffito-shell/src/app/screens/ui.rs`). Add the toast kind to the shell and drop the snackbar for a successful copy.
- **D22.** Apple's account-picker title is "Consolidate to" (`apple/Graffito/Screens/AccountPickerScreen.swift`). It reads "Combine coins into", as on Android.
- **D23.** The shell's success messages (`graffito-shell/src/app/pending.rs`) use old words. Replace them as in the table. (The failure messages were replaced on 2026-12-23.)

    | Today | Becomes |
    |---|---|
    | "Rebroadcast ok · …" | "Sent again · …" |
    | "Consolidated · …" | "Coins combined · …" |

- **D25.** Apple Welcome's More options lacks "Add your own randomness…" (Android has it).
- **D29.** The security label for a note to myself (`pq_security_label` in `graffito-core/src/seclabel.rs`) says "seed"; it should say "recovery phrase".
- **D32.** On Android, an Orphaned or Dropped note in a notebook's list and in Transactions has its word in the error colour and no icon (`statusColor` in `ui/screens/HomeScreen.kt`, used by `ActivityScreen.kt`). As on the note's own screen, the word is in the label colour and an error icon has the error colour.
- **D34.** Apple has none of the 2026-12-27 weak-key screens: no "Create with dice" door, no "Dice only" switch or mixed mode on the dice screen, no line about 12 and 18 words, and no question before an import (it does not set `asksImportQuestions`).
- **D35.** The dice screen shows nothing when Create is refused by the shell (`on_dice_continue` in `graffito-shell/src/app/screens/dice.rs`; `DiceScreen` does not draw `status`).
- **D36.** Android `StatusLine` (`ui/screens/Common.kt`) is red words with no icon. Error icon in `colorScheme.error` before it and words in `onSurface` when the shell says it is an error; `onSurface` and no icon otherwise. The shell saying which it is comes as its own contract change.

## Changing this guide

- Change it in the same PR as the UI change it describes. A PR that changes a word, a control choice or a colour without touching this file is incomplete.
- Replace a "recommended, pending owner OK" mark only with the owner's answer, dated, and say so in the PR.
- When a defect above is fixed, delete its line. Its label is retired and no other label changes. Keep the list bulleted, never numbered.
- A lasting rule found in review goes into [DESIGN-REVIEW.md](DESIGN-REVIEW.md), in its learned-checks list, not here.
- Do not edit `docs/plans/` to match. Plans are records.
