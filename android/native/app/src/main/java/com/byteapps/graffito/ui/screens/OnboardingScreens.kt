package com.byteapps.graffito.ui.screens

import com.byteapps.graffito.ui.MainButton
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.widthIn
import uniffi.graffito_ffi.ViewSection
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Create
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.secureDialogProperties
import com.byteapps.graffito.ui.ShellFieldState
import com.byteapps.graffito.ui.ShellTextField
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_shell.EntropySourceView
import uniffi.graffito_shell.OnboardingView
import uniffi.graffito_shell.Route

/** What the welcome screen does. Every create path is ONE shell action; no entropy-source screen is visited. */
class WelcomeCallbacks(
    val onContinueSaved: () -> Unit,
    val onImport: () -> Unit,
    /** Device randomness, [words] words, straight to the recovery phrase. */
    val onCreateDevice: (words: Int) -> Unit,
    /** The dice sequence for [words] words, from the rolls only. */
    val onCreateDice: (words: Int) -> Unit,
    /** Device randomness mixed with the text sent through `ViewInput::EntropySalt` first. */
    val onCreateWithSalt: (words: Int) -> Unit,
    /** The randomness dialog is about to open: re-read the field it writes (the shell may have cleared it). */
    val onOpenRandomness: () -> Unit = {},
    /**
     * The replace confirmation was accepted: `OnboardingAction.CreateAcknowledgeReplace`. The shell refuses every
     * create while `view.createReplacesSaved` without it, so it is sent BEFORE the create (actions are applied in order).
     */
    val onAcknowledgeReplace: () -> Unit = {},
    /**
     * "Create with dice": `OnboardingAction.DoorCreateDiceMixed`, a 24-word key from the rolls mixed with the
     * device's randomness.
     */
    val onCreateDiceMixed: () -> Unit,
    /** Opens the phone's own screen lock setting (a key in the backup needs a lock to open). */
    val onSetScreenLock: () -> Unit = {},
)

private const val PROGRESS_DELAY_MS = 400L

/** A caption in the menu wraps here: a Material menu is at most 280 dp wide, with 12 dp at each side. */
private val MENU_TEXT_DP = 256.dp

/** A window lower than this is short: Welcome and the dice screen take less room around what matters. */
internal const val SHORT_SCREEN_DP = 700

/**
 * The welcome page (the approved mockup): the app mark, name and tagline at
 * the top; at the bottom the primary action ("Continue with saved key" when
 * the shell found a key, else "Create a new key"), the other door(s) ("Create
 * with dice" on a phone with no key), and a "More options" menu (dice when a key
 * is saved, 12 or 18 words, your own randomness). The page scrolls, so nothing
 * is clipped at the largest font. It is the root: back leaves the app.
 *
 * While the shell reports the saved wallet's key as lost (`view.keyLost`, persistent until a new key is saved), the
 * key-lost card replaces the doors: "Restore from backup" (the import flow) is primary.
 *
 * While a create would replace a saved wallet (`view.createReplacesSaved`: a saved wallet was found, the boot unlock
 * has not answered yet, or key-lost) every create path — "Create a new key" / "Create a new key", each "More
 * options" item and "Add your own randomness" — first asks to confirm, with the shell's title and warning.
 */
@Composable
fun OnboardingScreen(
    view: OnboardingView,
    status: String,
    callbacks: WelcomeCallbacks,
    salt: ShellFieldState,
) {
    var menu by remember { mutableStateOf(false) }
    var randomness by remember { mutableStateOf(false) }
    // Welcome greys out from the shell's `welcomeBusy` alone: no busy logic of its own here (the shell refuses a door
    // while busy, and seeds busy before boot, so a double tap is safe).
    val busy = view.welcomeBusy
    // Progress shows only once busy has lasted [PROGRESS_DELAY_MS]: a sub-second busy just greys the doors.
    var showProgress by remember { mutableStateOf(false) }
    LaunchedEffect(busy) {
        showProgress = false
        if (busy) { menu = false; kotlinx.coroutines.delay(PROGRESS_DELAY_MS); showProgress = true }
    }
    // A create waiting for the replace confirmation (null: no dialog). Every create path goes through [guardCreate].
    // Keyed on the shell's `createReplacesSaved`, the same predicate its refusal uses.
    var pendingCreate by remember { mutableStateOf<(() -> Unit)?>(null) }
    // A create tapped while the boot check of the saved wallet has not answered (`createGuardPending`): held until it
    // does, then confirmed only if a saved wallet is really there, else run as tapped.
    var heldCreate by remember { mutableStateOf<(() -> Unit)?>(null) }
    val guardCreate: (() -> Unit) -> Unit = { create ->
        when {
            view.createGuardPending -> heldCreate = create
            view.createReplacesSaved -> pendingCreate = create
            else -> create()
        }
    }
    LaunchedEffect(view.createGuardPending, view.createReplacesSaved) {
        val held = heldCreate
        if (held != null && !view.createGuardPending) {
            heldCreate = null
            if (view.createReplacesSaved) pendingCreate = held else held()
        }
    }
    Surface(Modifier.fillMaxSize().testTag(Ids.screen(Route.ONBOARDING))) {
        // The bottom inset is the bar's: its surface runs under the navigation bar.
        BoxWithConstraints(Modifier.fillMaxSize().windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Top + WindowInsetsSides.Horizontal))) {
            val minHeight = maxHeight
            // A short window (360 x 640): a smaller mark close under the top, so the doors fit.
            val short = LocalConfiguration.current.screenHeightDp < SHORT_SCREEN_DP
            Column(
                Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).heightIn(min = minHeight),
                verticalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(
                    Modifier.fillMaxWidth().padding(horizontal = screenMargin()).padding(top = if (short) 16.dp else 24.dp, bottom = 24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    if (!short) Spacer(Modifier.height(48.dp))
                    Box(
                        Modifier.size(if (short) 64.dp else 96.dp).clip(RoundedCornerShape(if (short) 20.dp else 32.dp)).background(MaterialTheme.colorScheme.primaryContainer)
                            .clearAndSetSemantics { },
                        contentAlignment = Alignment.Center,
                    ) {
                        Icon(Icons.Filled.Create, contentDescription = null, tint = MaterialTheme.colorScheme.onPrimaryContainer, modifier = Modifier.size(if (short) 32.dp else 48.dp))
                    }
                    Text("Graffito", style = MaterialTheme.typography.displaySmall, textAlign = TextAlign.Center)
                    Text(
                        "Write notes that live on Bitcoin.", style = MaterialTheme.typography.bodyLarge,
                        color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
                    )
                }
                PinnedBar {
                    Column(
                        Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 16.dp),
                        verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                    StatusLine(status, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
                    if (busy && showProgress) {
                        Row(
                            Modifier.semantics { liveRegion = LiveRegionMode.Polite }.testTag(Ids.WELCOME_PROGRESS),
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                            Text("One moment…", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    val create = Modifier.fillMaxWidth().heightIn(min = 56.dp)
                    if (view.keyLost) {
                        KeyLostCard(view.keyLostTitle, view.keyLostBody)
                        MainButton(onClick = { callbacks.onImport() }, enabled = !busy, modifier = create.testTag(Ids.KEY_LOST_RESTORE)) { Text("Restore from backup") }
                        OutlinedButton(
                            onClick = { guardCreate { callbacks.onCreateDevice(24) } }, enabled = !busy,
                            modifier = create.testTag(Ids.KEY_LOST_CREATE),
                        ) { Text("Create a new key") }
                    } else if (view.savedKeyPresent) {
                        SavedKeyNote(view)
                        val blocked = view.savedKeyBlockedReason
                        if (view.savedKeyDamaged) {
                            // Nothing to continue with: the user's own copy of the key is the way on.
                            MainButton(onClick = { callbacks.onImport() }, enabled = !busy, modifier = create.testTag(Ids.DOOR_IMPORT)) { Text("I already have a key") }
                        } else {
                            if (blocked.isNotEmpty()) {
                                Text(blocked, Modifier.fillMaxWidth(), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            MainButton(
                                onClick = { callbacks.onContinueSaved() }, enabled = !busy && blocked.isEmpty(), modifier = create.testTag(Ids.RESTORE_SAVED_KEY),
                            ) { Text("Continue with saved key") }
                            if (blocked.isNotEmpty()) {
                                TextButton(onClick = callbacks.onSetScreenLock, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SET_SCREEN_LOCK)) {
                                    Text(GoogleBackupWords.SET_SCREEN_LOCK)
                                }
                            }
                        }
                        OutlinedButton(onClick = { guardCreate { callbacks.onCreateDevice(24) } }, enabled = !busy, modifier = create.testTag(Ids.DOOR_CREATE_DEVICE)) { Text("Create a new key") }
                    } else {
                        RemovingPreviousKeyNote(view.savedKeyNote)
                        MainButton(onClick = { guardCreate { callbacks.onCreateDevice(24) } }, enabled = !busy, modifier = create.testTag(Ids.DOOR_CREATE_DEVICE)) { Text("Create a new key") }
                        OutlinedButton(onClick = { guardCreate { callbacks.onCreateDiceMixed() } }, enabled = !busy, modifier = create.testTag(Ids.DOOR_CREATE_DICE_MIXED)) { Text("Create with dice") }
                    }
                    if (!view.keyLost && !(view.savedKeyPresent && view.savedKeyDamaged)) {
                        OutlinedButton(onClick = { callbacks.onImport() }, enabled = !busy, modifier = create.testTag(Ids.DOOR_IMPORT)) { Text("I already have a key") }
                    }
                    // As wide as the buttons: the menu opens at their leading edge, not at the button's, where it met the window's edge.
                    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
                        TextButton(onClick = { menu = true }, enabled = !busy, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.MORE_OPTIONS)) {
                            Text("More options")
                            Icon(Icons.Filled.KeyboardArrowDown, contentDescription = null, modifier = Modifier.padding(start = 4.dp))
                        }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }, modifier = Modifier.testTag(Ids.MORE_OPTIONS_MENU)) {
                            // With a saved (or lost) key the dice have no door of their own: they come first here.
                            if (view.keyLost || view.savedKeyPresent) {
                                DropdownMenuItem(
                                    text = { Text("Create with dice") }, modifier = Modifier.testTag(Ids.DOOR_CREATE_DICE_MIXED),
                                    enabled = !busy, onClick = { menu = false; guardCreate { callbacks.onCreateDiceMixed() } },
                                )
                            }
                            DropdownMenuItem(
                                text = { Text("Create with 12 words") }, modifier = Modifier.testTag(Ids.CREATE_12),
                                enabled = !busy, onClick = { menu = false; guardCreate { callbacks.onCreateDevice(12) } },
                            )
                            DropdownMenuItem(
                                text = { Text("Create with 18 words") }, modifier = Modifier.testTag(Ids.CREATE_18),
                                enabled = !busy, onClick = { menu = false; guardCreate { callbacks.onCreateDevice(18) } },
                            )
                            Text(
                                "12 and 18 words are safe today. 24 leaves more margin.",
                                modifier = Modifier.padding(start = 12.dp, end = 12.dp, bottom = 8.dp).widthIn(max = MENU_TEXT_DP),
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            HorizontalDivider()
                            DropdownMenuItem(
                                text = {
                                    Column(Modifier.padding(vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                                        Text("Add your own randomness…")
                                        Text(
                                            "It can only add to this phone’s randomness.", Modifier.widthIn(max = MENU_TEXT_DP),
                                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                                        )
                                    }
                                },
                                modifier = Modifier.testTag(Ids.OWN_RANDOMNESS),
                                enabled = !busy, onClick = { menu = false; callbacks.onOpenRandomness(); randomness = true },
                            )
                        }
                    }
                    }
                }
            }
        }
    }
    if (randomness) {
        RandomnessDialog(
            salt,
            onCancel = { randomness = false },
            onCreate = { randomness = false; guardCreate { callbacks.onCreateWithSalt(24) } },
        )
    }
    pendingCreate?.let { create ->
        ReplaceKeyDialog(
            title = view.createReplaceTitle,
            warning = view.createReplaceWarning,
            onConfirm = { pendingCreate = null; callbacks.onAcknowledgeReplace(); create() },
            onCancel = { pendingCreate = null },
        )
    }
}

/** The persistent key-lost card: the shell's title and explanation (`graffito_shell::copy`), never a status line. */
@Composable
private fun KeyLostCard(title: String, body: String) {
    Card(
        Modifier.fillMaxWidth().testTag(Ids.KEY_LOST_CARD),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
    ) {
        Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.Top) {
            Icon(Icons.Filled.Warning, contentDescription = null, tint = MaterialTheme.colorScheme.onErrorContainer, modifier = Modifier.size(24.dp))
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(title, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onErrorContainer)
                Text(body, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onErrorContainer)
            }
        }
    }
}

/**
 * Before any create or import while a saved wallet is on the phone (key-lost or not): the new key is saved over the old
 * wallet file. Title and warning come from the shell (`graffito_shell::copy`); the tags keep their key-lost names.
 */
@Composable
internal fun ReplaceKeyDialog(title: String, warning: String, onConfirm: () -> Unit, onCancel: () -> Unit) {
    AlertDialog(
        onDismissRequest = onCancel,
        modifier = Modifier.testTag(Ids.KEY_LOST_CONFIRM),
        properties = secureDialogProperties(),
        title = { Text(title.ifEmpty { "Replace the saved key?" }) },
        text = { DialogText(warning) },
        confirmButton = {
            TextButton(onClick = onConfirm, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.KEY_LOST_CONFIRM_CREATE)) {
                Text("Replace key", color = MaterialTheme.colorScheme.error)
            }
        },
        // Cancel carries the back tag, as in ResetConfirmDialog (Welcome has no back control of its own).
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NAV_BACK)) { Text("Cancel") } },
    )
}

/**
 * "Add your own randomness": a text mixed with the device's randomness. The text goes to the
 * shell as `ViewInput::EntropySalt` as it is typed, then Create sends `DoorCreateWithSalt`.
 */
@Composable
private fun RandomnessDialog(salt: ShellFieldState, onCancel: () -> Unit, onCreate: () -> Unit) {
    val ready = salt.text.isNotBlank()
    val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
    AlertDialog(
        onDismissRequest = onCancel,
        // The user's own randomness is key material: this window is capture-proof whatever screen is under it.
        properties = secureDialogProperties(always = true),
        title = { Text("Add your own randomness") },
        text = {
            com.byteapps.graffito.ui.ExcludeFromAutofill()
            Column(verticalArrangement = Arrangement.spacedBy(16.dp), modifier = Modifier.verticalScroll(rememberScrollState())) {
                Text(
                    "Type anything: random words, keyboard mashing. It can only add to this phone’s randomness.",
                    style = MaterialTheme.typography.bodyMedium,
                )
                ShellTextField(
                    state = salt, label = "Your randomness", modifier = Modifier.testTag(Ids.RANDOMNESS_FIELD),
                    keyboardOptions = secretKeyboard(ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { if (ready) { keyboard?.hide(); onCreate() } }),
                    sensitiveClipboard = true,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { keyboard?.hide(); onCreate() }, enabled = ready, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.DOOR_CREATE_WITH_SALT)) { Text("Create key") }
        },
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel") } },
    )
}

/**
 * Guards an action that must not run twice (a create, a confirm) without a timer deciding: after [run] the guard is
 * [busy] (the screen disables or ignores the control) until the shell publishes a change to one of the guard's own
 * [sections] or to the status line (an error, a new state), or until a backstop of [backstopMs] passes for a result
 * that changes nothing the screen can see (the same error twice). A success changes the route: the screen leaves
 * and the guard goes with it. A publish to any other section (the UI section moves for a busy flag or a counter
 * too) does not release it: the shell does not refuse a second create, and a second phrase would replace the first.
 */
class ActionGuard internal constructor(
    private val busyState: androidx.compose.runtime.MutableState<Boolean>,
    private val sentAt: androidx.compose.runtime.MutableState<Pair<Long, String>>,
    private val now: () -> Pair<Long, String>,
) {
    val busy: Boolean get() = busyState.value
    /** The shell answered with something the sections do not carry (the import's question): the control is free again. */
    fun release() { busyState.value = false }
    fun run(action: () -> Unit) {
        if (busyState.value) return
        sentAt.value = now(); busyState.value = true
        action()
    }
}

@Composable
fun rememberActionGuard(vararg sections: ViewSection, backstopMs: Long = 3000): ActionGuard {
    val read = com.byteapps.graffito.ui.LocalSectionChanges.current
    val status = com.byteapps.graffito.ui.LocalUiStatus.current
    val total = sections.sumOf { read(it) }
    val busy = remember { mutableStateOf(false) }
    val sent = remember { mutableStateOf(0L to "") }
    val latest = androidx.compose.runtime.rememberUpdatedState(total to status)
    androidx.compose.runtime.LaunchedEffect(total, status) { if (busy.value && (total to status) != sent.value) busy.value = false }
    androidx.compose.runtime.LaunchedEffect(busy.value) {
        if (busy.value) { kotlinx.coroutines.delay(backstopMs); busy.value = false }
    }
    return remember { ActionGuard(busy, sent) { latest.value } }
}

/**
 * Where the randomness comes from: the device, or the user's own dice. Not on any create path
 * any more (Welcome goes straight to the recovery phrase); the route and this screen stay for
 * the Slint-shaped fixture tour.
 */
@Composable
fun EntropySourceScreen(
    @Suppress("UNUSED_PARAMETER") view: EntropySourceView,
    wordCount: Int,
    onPick: (String) -> Unit,
    onBack: () -> Unit,
) {
    ScreenScaffold(Route.ENTROPY_SOURCE, "New $wordCount-word key", onBack, compact = true) { pad ->
        ScreenColumn(pad) {
            Text(
                "Your key is just a very large random number. Choose where that randomness comes from.",
                style = MaterialTheme.typography.bodyLarge,
            )
            ChoiceCard("This device", "Uses the device's secure random number generator.", { onPick("device") }, Ids.PICK_ENTROPY_SOURCE, highlight = true)
            ChoiceCard(
                "Dice rolls",
                "You roll a real die and enter each result. The key is built from your rolls alone, with nothing from this device mixed in, so you can reproduce it yourself with any SHA-256 tool and check it matches.",
                { onPick("dice") }, Ids.PICK_ENTROPY_SOURCE,
            )
            Text(
                "Dice take a few minutes, and they are more responsibility: the key rests entirely on your rolls rather than on this device's randomness, so a fair die and honest rolls are what keep it strong.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
