package com.byteapps.graffito.ui.screens

import com.byteapps.graffito.ui.successColor
import com.byteapps.graffito.ui.MainButton
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import com.byteapps.graffito.ui.FolderIcon
import com.byteapps.graffito.ui.PasteIcon
import com.byteapps.graffito.ui.QrScannerIcon
import com.byteapps.graffito.ui.WithSensitiveToolbar
import com.byteapps.graffito.ui.secureDialogProperties
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.SuggestionChip
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.InputSync
import com.byteapps.graffito.ui.LocalInputApplied
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.ShellTextField
import com.byteapps.graffito.ui.closingOnDone
import com.byteapps.graffito.ui.rememberShellField
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.AccountItem
import uniffi.graffito_shell.AccountPickerView
import uniffi.graffito_shell.BackupWordsView
import uniffi.graffito_shell.DiceView
import uniffi.graffito_shell.ImportFeedbackKind
import uniffi.graffito_shell.ImportKeyView
import uniffi.graffito_shell.OnboardingView
import uniffi.graffito_shell.QuizView
import uniffi.graffito_shell.Route

// ---------------------------------------------------------------- dice

/**
 * The die faces are drawn (no native control draws one): a bordered face with pips on a 72 dp
 * tonal tile (a Material tonal button), one accessibility label per value.
 */
@Composable
private fun DieFace(n: Int, modifier: Modifier, onClick: () -> Unit) {
    val pip = MaterialTheme.colorScheme.onSurface
    val face = MaterialTheme.colorScheme.surface
    FilledTonalButton(
        onClick = onClick,
        modifier = modifier.height(72.dp).testTag(Ids.diceFace(n)).semantics { contentDescription = "Roll $n" },
        shape = RoundedCornerShape(16.dp),
        contentPadding = androidx.compose.foundation.layout.PaddingValues(0.dp),
    ) {
        Canvas(Modifier.size(40.dp).clearAndSetSemantics { }) {
            val w = size.width
            val stroke = 2.dp.toPx()
            drawRoundRect(face, size = Size(w, w), cornerRadius = CornerRadius(w * 0.24f))
            drawRoundRect(pip, topLeft = Offset(stroke / 2, stroke / 2), size = Size(w - stroke, w - stroke), cornerRadius = CornerRadius(w * 0.24f), style = Stroke(stroke))
            val at = listOf(0.28f, 0.5f, 0.72f)
            val spots = when (n) {
                1 -> listOf(1 to 1)
                2 -> listOf(0 to 0, 2 to 2)
                3 -> listOf(0 to 0, 1 to 1, 2 to 2)
                4 -> listOf(0 to 0, 2 to 0, 0 to 2, 2 to 2)
                5 -> listOf(0 to 0, 2 to 0, 1 to 1, 0 to 2, 2 to 2)
                else -> listOf(0 to 0, 2 to 0, 0 to 1, 2 to 1, 0 to 2, 2 to 2)
            }
            for ((c, r) in spots) drawCircle(pip, radius = w * 0.075f, center = Offset(w * at[c], w * at[r]))
        }
    }
}

/** A hash in fixed groups of four, wrapped between groups only (never an orphan character). */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun HashGroups(hash: String, modifier: Modifier = Modifier) {
    val groups = hash.chunked(4)
    FlowRow(
        modifier.clearAndSetSemantics { text = AnnotatedString(hash) },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        for (g in groups) Text(g, style = MaterialTheme.typography.bodyMedium.copy(fontFamily = FontFamily.Monospace), maxLines = 1, softWrap = false)
    }
}

@Composable
fun DiceScreen(
    view: DiceView,
    count: Int,
    wordCount: Int,
    hash: RedactedSecret,
    recentRolls: String,
    onRoll: (Int) -> Unit,
    onUndo: () -> Unit,
    onStartOver: () -> Unit,
    onContinue: () -> Unit,
    onBack: () -> Unit,
    /** Changes when the shell publishes a status (an error): a create tap is possible again. */
    status: String = "",
) {
    val once = rememberActionGuard(ViewSection.DICE)
    ScreenScaffold(
        Route.DICE, "Roll the dice", onBack, compact = true,
        bottomBar = {
            PinnedBar {
                MainButton(
                    onClick = { once.run(onContinue) }, enabled = view.diceReady && !once.busy,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 16.dp).heightIn(min = 56.dp).testTag(Ids.DICE_CONTINUE),
                ) { Text("Create key from these rolls", textAlign = TextAlign.Center) }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            Text("Roll a real die, then tap the number you rolled.", style = MaterialTheme.typography.bodyLarge)
            val needed = view.diceNeeded
            val line = when {
                view.diceReady -> "$count rolls · Enough for $wordCount words"
                else -> "$count of $needed · ${(needed - count).coerceAtLeast(0)} more needed"
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                // No green check over uneven rolls: the shell only warns, so the warning below must not be contradicted.
                if (view.diceReady && view.diceWarning.isEmpty()) Icon(Icons.Filled.CheckCircle, contentDescription = null, Modifier.size(20.dp), tint = successColor)
                Text(
                    line, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.testTag(Ids.DICE_COUNT),
                )
            }
            if (view.diceWarning.isNotEmpty()) {
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Icon(Icons.Filled.Warning, contentDescription = null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurface)
                    Text(view.diceWarning, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurface)
                }
            }
            OutlinedCard(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text("Fingerprint of your rolls (SHA-256)", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    // The hash is a verification aid, not prose: its text stops growing at 1.3x so two lines stay two lines.
                    val d = LocalDensity.current
                    androidx.compose.runtime.CompositionLocalProvider(LocalDensity provides Density(d.density, minOf(d.fontScale, 1.3f))) {
                        val h1 = hash.reveal()
                        val h2 = view.diceHash2.reveal()
                        if (h1.isEmpty() && h2.isEmpty()) {
                            Text("No rolls yet", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        } else {
                            HashGroups(h1, Modifier.fillMaxWidth())
                            if (h2.isNotEmpty()) HashGroups(h2, Modifier.fillMaxWidth())
                        }
                    }
                }
            }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Text("Last rolls", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                val d = LocalDensity.current
                androidx.compose.runtime.CompositionLocalProvider(LocalDensity provides Density(d.density, minOf(d.fontScale, 1.3f))) {
                    Text(
                        recentRolls, Modifier.weight(1f), textAlign = TextAlign.End, maxLines = 1,
                        style = MaterialTheme.typography.titleMedium.copy(fontFamily = FontFamily.Monospace),
                    )
                }
            }
            for (row in listOf(listOf(1, 2, 3), listOf(4, 5, 6))) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    for (n in row) DieFace(n, Modifier.weight(1f)) { onRoll(n) }
                }
            }
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                TextButton(onClick = onUndo, enabled = count > 0, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.DICE_UNDO)) { Text("Undo") }
                // More than 5 rolls ask first (the confirmation dialog), fewer clear at once.
                TextButton(
                    onClick = onStartOver, enabled = count > 0,
                    modifier = Modifier.heightIn(min = 48.dp).testTag(if (count > 5) Ids.OPEN_DICE_CLEAR_CONFIRM else Ids.DICE_CLEAR),
                ) { Text("Start over") }
            }
            Text(
                "Check it yourself: put the same digits through any SHA-256 tool. The result is the number above, and that number is your key.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** The "start over" confirmation (Modal.DICE_CLEAR_CONFIRM). */
@Composable
fun DiceClearConfirmDialog(rolls: Int, onConfirm: () -> Unit, onKeep: () -> Unit) {
    AlertDialog(
        onDismissRequest = onKeep,
        properties = secureDialogProperties(),
        modifier = Modifier.testTag(Ids.MODAL_DICE_CLEAR_CONFIRM),
        title = { Text("Start over?") },
        text = { Text("This clears all $rolls rolls. You can't undo this.") },
        confirmButton = {
            TextButton(onClick = onConfirm, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.DICE_CLEAR)) {
                Text("Start over", color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = { TextButton(onClick = onKeep, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NAV_BACK)) { Text("Cancel") } },
    )
}

// ------------------------------------------------------ recovery phrase

/**
 * The recovery phrase: headline, a tonal warning, the numbered words (down each column, as they
 * are copied from paper), a footnote. The primary button is pinned at the bottom outside the
 * scroll area. No Copy action and no Regenerate: Back, then "Create a new key" gives new words.
 */
@Composable
fun BackupWordsScreen(
    @Suppress("UNUSED_PARAMETER") view: BackupWordsView,
    words: List<String>,
    onContinue: () -> Unit,
    onBack: () -> Unit,
) {
    // Continue re-picks the quiz words at random, so a double tap must not run it twice.
    val guard = rememberActionGuard(ViewSection.QUIZ)
    // Say that screenshots are blocked only while they are: the "Block screenshots" setting may be off.
    val security = com.byteapps.graffito.ui.LocalOverlaySecurity.current
    val capture = if (security.windowsBound && security.blockScreenshots) "Screenshots are blocked on this screen." else "Don't take a screenshot of them."
    ScreenScaffold(
        Route.BACKUP_WORDS, "", onBack, compact = true,
        bottomBar = {
            PinnedBar {
                MainButton(
                    onClick = { guard.run(onContinue) }, enabled = !guard.busy,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 16.dp).heightIn(min = 56.dp).testTag(Ids.BACKUP_CONTINUE),
                ) { Text("I wrote them down") }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            Text("Write down your recovery phrase", style = MaterialTheme.typography.headlineMedium)
            Surface(shape = RoundedCornerShape(12.dp), color = MaterialTheme.colorScheme.errorContainer, modifier = Modifier.fillMaxWidth()) {
                Text(
                    "Anyone with these words can spend your funds and read every private note. Write them on paper. $capture",
                    Modifier.padding(horizontal = 16.dp, vertical = 12.dp), style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onErrorContainer,
                )
            }
            WordGrid(words)
            Text(
                "This key lives on a phone that's online, so keep only small amounts here. You can see these words again in Settings.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/**
 * A tonal bar pinned at the bottom of a screen, over a divider, outside the scroll area. It keeps clear of the
 * navigation bar (the tonal surface runs under it, the content stays above it) and rides above the keyboard.
 */
@Composable
fun PinnedBar(content: @Composable () -> Unit) {
    Surface(tonalElevation = 3.dp, modifier = Modifier.fillMaxWidth()) {
        Column(Modifier.navigationBarsPadding().imePadding()) {
            HorizontalDivider()
            content()
        }
    }
}

/** How many word columns fit: 3, fewer as the font grows (one at 2.0). */
fun wordColumns(fontScale: Float): Int = when {
    fontScale >= 1.75f -> 1
    fontScale >= 1.3f -> 2
    else -> 3
}

/**
 * The recovery words, numbered, read down each column. The whole grid is one accessibility node
 * whose text is the plain words (tag [tag], `backup-words.words` by default).
 */
@Composable
fun WordGrid(words: List<String>, tag: String = Ids.BACKUP_WORDS) {
    val columns = wordColumns(LocalDensity.current.fontScale)
    val rows = (words.size + columns - 1) / columns
    Row(
        Modifier.fillMaxWidth().clearAndSetSemantics { testTag = tag; text = AnnotatedString(words.joinToString(" ")) },
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        for (c in 0 until columns) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                for (r in 0 until rows) {
                    val i = c * rows + r
                    if (i >= words.size) break
                    Surface(shape = RoundedCornerShape(8.dp), color = MaterialTheme.colorScheme.surfaceContainerHigh, modifier = Modifier.fillMaxWidth()) {
                        Row(Modifier.padding(horizontal = 8.dp, vertical = 8.dp), horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text("${i + 1}", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            Text(words[i], style = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.SemiBold), maxLines = 1, softWrap = false)
                        }
                    }
                }
            }
        }
    }
}

// ----------------------------------------------------------------- quiz

/**
 * The quiz answer as the per-position fields of the screen, and the rule that joins them with "\n".
 * A field never holds a line break or edge spaces (a paste of several words stays in the field it
 * went into, as one line), so [split] of the joined answer gives the same fields back.
 */
class QuizFields(private val n: Int, initial: String, private val send: (String) -> Long) {
    val values = mutableStateListOf<TextFieldValue>().apply { addAll(split(initial, n).map { TextFieldValue(it) }) }
    private val sync = InputSync()
    private var lastSent = initial

    val texts: List<String> get() = values.map { it.text }
    val joined: String get() = texts.joinToString("\n")
    val complete: Boolean get() = values.size == n && values.all { it.text.isNotBlank() }

    fun set(i: Int, text: String) = setValue(i, TextFieldValue(text, TextRange(text.length)))

    fun setValue(i: Int, v: TextFieldValue) {
        val clean = sanitize(v.text)
        values[i] = if (clean == v.text) v else TextFieldValue(clean, TextRange(clean.length))
        val j = joined
        if (j != lastSent) { lastSent = j; sync.onSent(send(j)) }
    }

    fun onSnapshot(applied: Long, shell: String) {
        sync.adopt(applied, shell, joined)?.let {
            values.clear(); values.addAll(split(it, n).map { t -> TextFieldValue(t) }); lastSent = it
        }
    }

    companion object {
        /** One line, no edge spaces: line breaks become spaces, then the ends are trimmed. */
        fun sanitize(text: String): String = text.replace("\r\n", " ").replace('\n', ' ').replace('\r', ' ').trim()

        /** Field k is position k: split on "\n", padded or cut to [n] fields. */
        fun split(answer: String, n: Int): List<String> {
            val parts = answer.split("\n")
            return List(n) { parts.getOrElse(it) { "" } }
        }
    }
}

@Composable
fun QuizScreen(view: QuizView, status: String, onAnswer: (String) -> Long, onSubmit: (String) -> Unit, onBack: () -> Unit) {
    val positions = view.quizPositions
    val n = positions.size
    val applied = LocalInputApplied.current(ViewSection.QUIZ)
    val shell = view.quizAnswer.reveal()
    val fields = remember(n) { QuizFields(n, shell, onAnswer) }
    LaunchedEffect(shell, applied) { fields.onSnapshot(applied, shell) }
    // The answer each position had when Verify last ran: a wrong mark stays only while its text is unchanged.
    var submitted by remember { mutableStateOf<List<String>?>(null) }
    val submit = { if (fields.complete) { submitted = fields.texts; onSubmit(fields.joined) } }
    ScreenScaffold(
        Route.QUIZ, "", onBack, compact = true,
        // Pinned above the keyboard: Verify stays reachable at any font size.
        bottomBar = {
            PinnedBar {
                Column(Modifier.padding(horizontal = screenMargin(), vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    MainButton(
                        onClick = { submit() }, enabled = fields.complete,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.QUIZ_SUBMIT),
                    ) { Text("Verify") }
                    // The per-field errors say what is wrong; the shell's raw line is only for a message that is not about the words.
                    if (view.quizWrongPositions.isEmpty()) StatusLine(status)
                }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            Text("Check your backup", style = MaterialTheme.typography.headlineMedium)
            val list = positions.joinToString(", ").let { s -> if (n > 1) s.substringBeforeLast(", ") + " and " + positions.last() else s }
            Text(
                "Enter words $list of your recovery phrase.",
                style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.testTag(Ids.QUIZ_PROMPT),
            )
            for (i in 0 until n) {
                val pos = positions[i]
                val wrong = pos in view.quizWrongPositions && (submitted == null || submitted!!.getOrNull(i) == fields.texts[i])
                WithSensitiveToolbar(true, { fields.values[i] }, { fields.setValue(i, it) }) {
                    OutlinedTextField(
                        value = fields.values[i], onValueChange = { fields.setValue(i, it) },
                        modifier = Modifier.fillMaxWidth().testTag(Ids.quizWordField(i + 1)),
                        label = { Text("Word $pos") }, singleLine = true, isError = wrong,
                        supportingText = if (wrong) ({ Text("Word $pos doesn't match. Check your paper copy.") }) else null,
                        keyboardOptions = secretKeyboard(if (i == n - 1) ImeAction.Done else ImeAction.Next),
                        keyboardActions = closingOnDone(KeyboardActions(onDone = { submit() })),
                    )
                }
            }
        }
    }
}

// --------------------------------------------------------------- import

/** The text with its last (partial) word replaced by [suggestion] and a space after it. */
fun applySuggestion(text: String, suggestion: String): String {
    val head = if (text.isEmpty() || text.last().isWhitespace()) text else text.dropLastWhile { !it.isWhitespace() }
    return "$head$suggestion "
}

/**
 * While a saved wallet would be written over (`onboarding.createReplacesSaved`), Import first asks, with the dialog the
 * create doors use; Cancel leaves everything as it is. The answer goes to the shell before the import does, and the
 * shell then shows the system prompt ([lockCheckUp]) unless the saved key is lost or the phone has no screen lock.
 */
@Composable
fun ImportKeyScreen(
    view: ImportKeyView,
    onboarding: OnboardingView,
    /** A screen lock check is up (`AndroidPlatformHost.checking`): the import is waiting for its answer. */
    lockCheckUp: Boolean,
    onText: (String) -> Long,
    onPaste: () -> Unit,
    onScan: () -> Unit,
    onFile: () -> Unit,
    /** The question was answered: `OnboardingAction.CreateAcknowledgeReplace`. */
    onAcknowledgeReplace: () -> Unit,
    onConfirm: (String) -> Unit,
    onBack: () -> Unit,
) {
    val field = rememberShellField(view.importText.reveal(), ViewSection.IMPORT_KEY, onText)
    // Confirm activates the key and then leaves the screen: a second tap before that must not run it again.
    val guard = rememberActionGuard(ViewSection.IMPORT_KEY)
    // The question is up. Only that: the text stays in its field until it is sent.
    var asking by remember { mutableStateOf(false) }
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    val confirm = {
        // Before the boot check has answered, the shell does not take an answer; it refuses the import and says why.
        if (onboarding.createReplacesSaved && !onboarding.createGuardPending) {
            // Closes the keyboard, for the dialog and for the line that may follow it.
            focus.clearFocus()
            asking = true
        } else {
            guard.run { onConfirm(field.text) }
        }
    }
    val kind = view.importFeedbackKind
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    ScreenScaffold(
        Route.IMPORT_KEY, "Import key", onBack, compact = true,
        bottomBar = {
            PinnedBar {
                // Above the button and the keyboard, not under the field, which a long phrase in a large font scrolls away.
                PinnedStatus(view.importNotice)
                MainButton(
                    onClick = confirm, enabled = view.importReady && !guard.busy && !lockCheckUp,
                    modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 16.dp).heightIn(min = 56.dp).testTag(Ids.IMPORT_CONFIRM),
                ) { Text("Import") }
            }
        },
    ) { pad ->
        ScreenColumn(pad, ime = false) {
            ShellTextField(
                state = field, modifier = Modifier.testTag(Ids.IMPORT_FIELD),
                label = "Recovery phrase or key", minLines = 4, sensitiveClipboard = true,
                keyboardOptions = secretKeyboard(),
                isError = kind is ImportFeedbackKind.Invalid,
                supportingText = {
                    // One line is always reserved, so the help text below does not jump as the feedback comes and goes.
                    Box(Modifier.testTag(Ids.IMPORT_FEEDBACK).semantics(mergeDescendants = true) {}) {
                        Text("\u00A0", style = MaterialTheme.typography.bodySmall)
                        when (kind) {
                            // Not wrong, just not finished: the core's "N of 12 words", in the neutral colour.
                            is ImportFeedbackKind.Incomplete -> Text(kind.v1, color = muted)
                            is ImportFeedbackKind.Valid -> Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                Icon(Icons.Filled.CheckCircle, contentDescription = null, Modifier.size(16.dp), tint = successColor)
                                Text("${kind.v1} · OK", color = muted)
                            }
                            is ImportFeedbackKind.Invalid -> Text(kind.v1, color = MaterialTheme.colorScheme.error)
                            else -> {}
                        }
                    }
                },
            )
            // Neutral help text: the field's supporting slot turns red with the field on an error.
            Text(
                "Enter your 12, 18 or 24 recovery words, separated by spaces. Advanced: a private key (xprv, WIF, hex) or an xpub for view-only also works.",
                modifier = Modifier.padding(horizontal = 16.dp),
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            // The shell's structured list: one BIP-39 word per element, never the Slint display line
            // (its "…" and "·" would become chips that type themselves into the phrase).
            val suggestions = view.importSuggestionWords.reveal()
            if (suggestions.isNotEmpty()) {
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    suggestions.forEachIndexed { i, s ->
                        SuggestionChip(onClick = { field.set(applySuggestion(field.text, s)) }, label = { Text(s) }, modifier = Modifier.testTag(Ids.importSuggestion(i)))
                    }
                }
            }
            Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer), modifier = Modifier.fillMaxWidth()) {
                val none = ListItemDefaults.colors(containerColor = Color.Transparent)
                ListItem(headlineContent = { Text("Paste") }, leadingContent = { RowIcon(PasteIcon) }, colors = none, modifier = Modifier.heightIn(min = 56.dp).clickable(role = Role.Button) { onPaste() }.testTag(Ids.IMPORT_PASTE))
                HorizontalDivider(Modifier.padding(horizontal = 16.dp))
                ListItem(headlineContent = { Text("Scan QR code") }, leadingContent = { RowIcon(QrScannerIcon) }, colors = none, modifier = Modifier.heightIn(min = 56.dp).clickable(role = Role.Button) { onScan() }.testTag(Ids.IMPORT_SCAN))
                HorizontalDivider(Modifier.padding(horizontal = 16.dp))
                ListItem(headlineContent = { Text("From file…") }, leadingContent = { RowIcon(FolderIcon) }, colors = none, modifier = Modifier.heightIn(min = 56.dp).clickable(role = Role.Button) { onFile() }.testTag(Ids.IMPORT_FILE))
            }
        }
    }
    if (asking) {
        ReplaceKeyDialog(
            title = onboarding.createReplaceTitle,
            warning = onboarding.createReplaceWarning,
            onConfirm = { asking = false; guard.run { onAcknowledgeReplace(); onConfirm(field.text) } },
            onCancel = { asking = false },
        )
    }
}

/** The 24 dp leading glyph of a list row, in the secondary colour. */
@Composable
private fun RowIcon(icon: androidx.compose.ui.graphics.vector.ImageVector) {
    Icon(icon, contentDescription = null, Modifier.size(24.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
}

// ------------------------------------------------------- account picker

@Composable
fun AccountPickerScreen(
    view: AccountPickerView,
    onName: (String) -> Long,
    onPick: (Int) -> Unit,
    onShowMore: () -> Unit,
    onBack: () -> Unit,
) {
    val mode = view.accountPickMode
    val notebooks = mode == "notebook" || mode == "wconsol"
    val title = when (mode) { "notebook" -> "New notebook"; "wconsol" -> "Combine coins into"; else -> "Choose account" }
    // A pick activates or creates something; it runs once until the shell publishes a change.
    val pick = rememberActionGuard(ViewSection.ACCOUNT_PICKER)
    val loading = view.accountsLoading
    val name = if (mode == "notebook") rememberShellField(view.nbCreateName, ViewSection.ACCOUNT_PICKER, onName) else null
    ScreenScaffold(Route.ACCOUNT_PICKER, title, onBack, compact = true) { pad ->
        LazyColumn(Modifier.fillMaxSize().padding(pad).imePadding().padding(horizontal = rowInset())) {
            item {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(
                        when (mode) {
                            "notebook" -> "Name your notebook, then pick the account it uses. An account that already has notes brings them with it."
                            "wconsol" -> "Where should every coin end up? Pick one of your notebooks or an address. It becomes a notebook you can name from the list."
                            else -> "Your key can hold several accounts. Each has its own balance and notebook."
                        },
                        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                    if (name != null) {
                        ShellTextField(state = name, singleLine = true, label = "Notebook name", modifier = Modifier.testTag(Ids.ACCOUNT_NAME_FIELD),
                            keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = ImeAction.Done))
                    }
                }
            }
            items(view.accounts, key = { it.index }) { a ->
                AccountRow(a, notebooks, disabled = mode == "notebook" && a.pill == "notebook") { pick.run { onPick(a.index) } }
            }
            if (view.accountsCanLoadMore) {
                item {
                    // The shell de-duplicates a repeated request; while one runs the row says so instead of offering another.
                    if (loading) {
                        Row(
                            Modifier.fillMaxWidth().heightIn(min = 48.dp).padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.ACCOUNTS_SHOW_MORE)
                                .semantics(mergeDescendants = true) {},
                            verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.Center,
                        ) {
                            CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
                            Text("Loading more accounts…", Modifier.padding(start = 12.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    } else {
                        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp, vertical = 4.dp)) {
                            TextButton(onClick = onShowMore, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACCOUNTS_SHOW_MORE)) { Text("Show more accounts") }
                        }
                    }
                }
            }
        }
    }
}

/**
 * One account or notebook slot: a radio row (selectable, so TalkBack announces the selection) with the
 * name, the middle-truncated address and plain secondary text; the radio sits centred against the text.
 */
@Composable
private fun AccountRow(a: AccountItem, notebooks: Boolean, disabled: Boolean, onClick: () -> Unit) {
    val secondary = listOf(a.pill, a.balance, if (a.active) "current" else "").filter { it.isNotEmpty() }.joinToString(" · ")
    val off = if (disabled) 0.38f else 1f
    Row(
        Modifier.fillMaxWidth().heightIn(min = 64.dp)
            .selectable(selected = a.active, enabled = !disabled, role = Role.RadioButton, onClick = onClick)
            .padding(horizontal = 16.dp, vertical = 8.dp)
            .testTag(Ids.accountRow(a.index)),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        RadioButton(selected = a.active, onClick = null, enabled = !disabled)
        Column(Modifier.weight(1f).alpha(off)) {
            Text(if (notebooks) "Notebook ${a.index + 1}" else "Account ${a.index}", style = MaterialTheme.typography.bodyLarge)
            MonoText(a.address, middle = true, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (secondary.isNotEmpty()) Text(secondary, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
