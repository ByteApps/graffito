package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Badge
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.testTag
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.ShellTextField
import com.byteapps.graffito.ui.rememberLatestText
import com.byteapps.graffito.ui.rememberShellFlag
import uniffi.graffito_shell.AccountItem
import uniffi.graffito_shell.AccountPickerView
import uniffi.graffito_shell.BackupWordsView
import uniffi.graffito_shell.DiceView
import uniffi.graffito_shell.ImportKeyView
import uniffi.graffito_shell.QuizView
import uniffi.graffito_shell.Route

/** The die faces are drawn (no native control draws one): pips on a rounded tile. */
@Composable
private fun DieFace(n: Int, modifier: Modifier, onClick: () -> Unit) {
    val pip = MaterialTheme.colorScheme.onSecondaryContainer
    FilledTonalButton(
        onClick = onClick,
        modifier = modifier.heightIn(min = 64.dp).testTag(Ids.diceFace(n)).semantics { contentDescription = "Roll $n" },
        contentPadding = androidx.compose.foundation.layout.PaddingValues(8.dp),
    ) {
        Canvas(Modifier.size(36.dp).clearAndSetSemantics { }) {
            val w = size.width
            val at = listOf(0.25f, 0.5f, 0.75f)
            val spots = when (n) {
                1 -> listOf(1 to 1)
                2 -> listOf(0 to 0, 2 to 2)
                3 -> listOf(0 to 0, 1 to 1, 2 to 2)
                4 -> listOf(0 to 0, 2 to 0, 0 to 2, 2 to 2)
                5 -> listOf(0 to 0, 2 to 0, 1 to 1, 0 to 2, 2 to 2)
                else -> listOf(0 to 0, 2 to 0, 0 to 1, 2 to 1, 0 to 2, 2 to 2)
            }
            for ((c, r) in spots) drawCircle(pip, radius = w * 0.085f, center = Offset(w * at[c], w * at[r]))
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun DiceScreen(
    view: DiceView,
    count: Int,
    wordCount: Int,
    hash: RedactedSecret,
    onRoll: (Int) -> Unit,
    onUndo: () -> Unit,
    onStartOver: () -> Unit,
    onContinue: () -> Unit,
    onBack: () -> Unit,
) {
    ScreenScaffold(Route.DICE, "Roll the dice", onBack) { pad ->
        ScreenColumn(pad) {
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center, verticalAlignment = Alignment.Bottom) {
                Text(
                    "$count", style = MaterialTheme.typography.displayMedium, fontWeight = FontWeight.Bold,
                    color = if (view.diceReady) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                    modifier = Modifier.testTag(Ids.DICE_COUNT),
                )
                Text(
                    if (count == 1) " roll" else " rolls",
                    style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(bottom = 8.dp),
                )
            }
            Text(
                if (view.diceReady) "Enough for $wordCount words. Keep going if you like — more rolls never hurt."
                else "${view.diceNeeded - count} more needed for $wordCount words",
                style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth(),
                color = if (view.diceReady) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.tertiary,
            )
            if (view.diceWarning.isNotEmpty()) {
                Text(view.diceWarning, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.tertiary, textAlign = TextAlign.Center, modifier = Modifier.fillMaxWidth())
            }
            OutlinedCard(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text("SHA-256 of your rolls so far", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    MonoText(hash.reveal() + view.diceHash2.reveal(), style = MaterialTheme.typography.bodyMedium)
                }
            }
            // Two rows of three faces; a row wraps instead of clipping at large font scales.
            for (row in listOf(listOf(1, 2, 3), listOf(4, 5, 6))) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    for (n in row) DieFace(n, Modifier.weight(1f)) { onRoll(n) }
                }
            }
            FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = onUndo, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.DICE_UNDO)) { Text("Undo") }
                // Slint: more than 5 rolls ask first (the confirmation dialog), fewer clear at once.
                TextButton(
                    onClick = onStartOver,
                    modifier = Modifier.heightIn(min = 48.dp).testTag(if (count > 5) Ids.OPEN_DICE_CLEAR_CONFIRM else Ids.DICE_CLEAR),
                ) { Text("Start over") }
            }
            Button(
                onClick = onContinue, enabled = view.diceReady,
                modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.DICE_CONTINUE),
            ) { Text("Create seed from these rolls") }
            Text(
                "Check it yourself: put the same digits through any SHA-256 tool — the result is the number above, and that number is your seed.",
                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/** The "start over" confirmation (Modal.DICE_CLEAR_CONFIRM). */
@Composable
fun DiceClearConfirmDialog(rolls: Int, onConfirm: () -> Unit, onKeep: () -> Unit) {
    androidx.compose.material3.AlertDialog(
        onDismissRequest = onKeep,
        modifier = Modifier.testTag(Ids.MODAL_DICE_CLEAR_CONFIRM),
        title = { Text("Start over?") },
        text = { Text("This clears all $rolls rolls. The seed is built from them, so they cannot be recovered.") },
        confirmButton = { TextButton(onClick = onConfirm, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.DICE_CLEAR)) { Text("Start over") } },
        dismissButton = { TextButton(onClick = onKeep, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NAV_BACK)) { Text("Keep rolling") } },
    )
}

@Composable
fun BackupWordsScreen(
    view: BackupWordsView,
    words: List<String>,
    columns: Int,
    onCopy: () -> Unit,
    onAdvanced: (Boolean) -> Unit,
    onSalt: (String) -> Unit,
    onRegenerate: () -> Unit,
    onContinue: () -> Unit,
    onBack: () -> Unit,
) {
    ScreenScaffold(Route.BACKUP_WORDS, "Write these words down", onBack) { pad ->
        ScreenColumn(pad) {
            Card(Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
                Text(
                    "Anyone with these words can spend your funds and read every private note. Write them on paper — never a screenshot.",
                    Modifier.padding(12.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onErrorContainer,
                )
            }
            OutlinedCard(Modifier.fillMaxWidth()) {
                Column(Modifier.padding(horizontal = 14.dp, vertical = 8.dp)) {
                    WordGrid(words, columns)
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                        TextButton(onClick = onCopy, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.COPY_TEXT)) { Text("Copy") }
                    }
                }
            }
            Text(
                if (view.seedFromDice)
                    "Built from your dice rolls alone — this device added nothing. It still lives on an online device, so treat it as a hot wallet and keep only note-fee amounts here. You can view these words again later in Settings."
                else
                    "Generated on this online device, so treat it as a hot wallet — keep only note-fee amounts here. For real savings, use a hardware wallet and import it as watch-only. You can also view these words again later in Settings.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (!view.seedFromDice) AdvancedEntropy(view, onAdvanced, onSalt, onRegenerate)
            Button(onClick = onContinue, modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.BACKUP_CONTINUE)) {
                Text("I wrote them down")
            }
        }
    }
}

@Composable
private fun AdvancedEntropy(view: BackupWordsView, onAdvanced: (Boolean) -> Unit, onSalt: (String) -> Unit, onRegenerate: () -> Unit) {
    val (expanded, setExpanded) = rememberShellFlag(view.advancedExpanded, onAdvanced, snapshot = view)
    OutlinedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(horizontal = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                Modifier.fillMaxWidth().heightIn(min = 48.dp)
                    .clickable(role = androidx.compose.ui.semantics.Role.Button, onClickLabel = if (expanded) "Collapse advanced options" else "Expand advanced options") { setExpanded(!expanded) }
                    .semantics { stateDescription = if (expanded) "Expanded" else "Collapsed" },
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text("Advanced", Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
                Icon(if (expanded) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown, contentDescription = if (expanded) "Collapse" else "Expand")
            }
            if (expanded) {
                Text(
                    "Add extra entropy — dice rolls, random words, anything. It's hashed with the device's secure RNG, so it can only ADD randomness. Press the reroll button or Enter to reroll.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Row(Modifier.padding(bottom = 12.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    ShellTextField(
                        shellValue = view.entropySalt.reveal(), onInput = onSalt, modifier = Modifier.weight(1f),
                        placeholder = "extra entropy (optional)", singleLine = true, snapshot = view,
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { onRegenerate() }),
                    )
                    IconButton(onClick = onRegenerate, modifier = Modifier.size(48.dp).testTag(Ids.REGENERATE_WORDS)) {
                        Icon(Icons.Filled.Refresh, contentDescription = "Generate new words")
                    }
                }
            }
        }
    }
}

/**
 * The recovery words, numbered, read down each column the way a seed is copied
 * from paper. A custom grid because no Material component lays words out this
 * way. The whole grid is one accessibility node whose text is the plain words.
 */
@Composable
fun WordGrid(words: List<String>, wantedColumns: Int) {
    val numStyle = MaterialTheme.typography.bodyMedium.copy(fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace)
    val wordStyle = MaterialTheme.typography.bodyLarge.copy(fontWeight = FontWeight.SemiBold)
    val measurer = androidx.compose.ui.text.rememberTextMeasurer()
    val density = androidx.compose.ui.platform.LocalDensity.current
    BoxWithConstraints(
        Modifier.fillMaxWidth()
            .clearAndSetSemantics { testTag = Ids.BACKUP_WORDS; text = AnnotatedString(words.joinToString(" ")) },
    ) {
        // A recovery word must never be cut short: widest number + widest word has to fit a column, else one column.
        val numPx = measurer.measure("${words.size}.", numStyle, maxLines = 1).size.width
        val wordPx = words.maxOfOrNull { measurer.measure(it, wordStyle, maxLines = 1).size.width } ?: 0
        val gapPx = with(density) { (6.dp + 12.dp).toPx() }
        fun fits(cols: Int) = (numPx + wordPx + gapPx) * cols + with(density) { 12.dp.toPx() } * (cols - 1) <= with(density) { maxWidth.toPx() }
        val columns = (wantedColumns downTo 1).firstOrNull { fits(it) } ?: 1
        val rows = (words.size + columns - 1) / columns
        val numWidth = with(density) { numPx.toDp() }
        Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            for (r in 0 until rows) {
                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    for (c in 0 until columns) {
                        val i = c * rows + r
                        Row(Modifier.weight(1f), horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            Text(
                                if (i < words.size) "${i + 1}." else "", Modifier.width(numWidth), maxLines = 1, softWrap = false,
                                style = numStyle, color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            Text(if (i < words.size) words[i] else "", maxLines = 1, softWrap = false, style = wordStyle)
                        }
                    }
                }
            }
        }
    }
}

@Composable
fun QuizScreen(view: QuizView, status: String, onAnswer: (String) -> Unit, onSubmit: (String) -> Unit, onBack: () -> Unit) {
    val (answer, typed) = rememberLatestText(view.quizAnswer.reveal(), snapshot = view)
    ScreenScaffold(Route.QUIZ, "Spot check", onBack) { pad ->
        ScreenColumn(pad) {
            Text(view.quizPrompt, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.testTag(Ids.QUIZ_PROMPT))
            ShellTextField(
                shellValue = view.quizAnswer.reveal(), onInput = { typed(it); onAnswer(it) }, modifier = Modifier.testTag(Ids.QUIZ_ANSWER),
                placeholder = "word  word  word", singleLine = true, snapshot = view, sensitiveClipboard = true,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { onSubmit(answer) }),
            )
            Button(
                onClick = { onSubmit(answer) },
                modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.QUIZ_SUBMIT),
            ) { Text("Verify") }
            StatusLine(status)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun ImportKeyScreen(
    view: ImportKeyView,
    onText: (String) -> Unit,
    onPaste: () -> Unit,
    onScan: () -> Unit,
    onFile: () -> Unit,
    onConfirm: (String) -> Unit,
    onBack: () -> Unit,
) {
    val (text, typed) = rememberLatestText(view.importText.reveal(), snapshot = view)
    ScreenScaffold(Route.IMPORT_KEY, "Import key", onBack) { pad ->
        ScreenColumn(pad) {
            Text(
                "Mnemonic (12/18/24 words), xprv, WIF, 32-byte hex — or an account xpub for a watch-only notebook (public notes and balance; private notes stay sealed, no composing).",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            ShellTextField(
                shellValue = view.importText.reveal(), onInput = { typed(it); onText(it) }, modifier = Modifier.testTag(Ids.IMPORT_FIELD),
                label = "Key", minLines = 4, snapshot = view, sensitiveClipboard = true,
                keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password),
                isError = view.importFeedback.isNotEmpty() && !view.importFeedbackOk,
                supportingText = {
                    Column {
                        val hint = view.importSuggestions.reveal()
                        if (hint.isNotEmpty()) Text(hint, color = MaterialTheme.colorScheme.primary)
                        if (view.importFeedback.isNotEmpty()) {
                            Text(view.importFeedback, color = if (view.importFeedbackOk) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.error)
                        }
                    }
                },
            )
            FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = onPaste, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.IMPORT_PASTE)) { Text("Paste") }
                OutlinedButton(onClick = onScan, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.IMPORT_SCAN)) { Text("Scan QR") }
                OutlinedButton(onClick = onFile, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.IMPORT_FILE)) { Text("From file…") }
            }
            Button(
                onClick = { onConfirm(text) },
                modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.IMPORT_CONFIRM),
            ) { Text("Import") }
        }
    }
}

@Composable
fun AccountPickerScreen(
    view: AccountPickerView,
    onName: (String) -> Unit,
    onPick: (Int) -> Unit,
    onPage: (Int) -> Unit,
    onBack: () -> Unit,
) {
    val mode = view.accountPickMode
    val notebooks = mode == "notebook" || mode == "wconsol"
    val title = when (mode) { "notebook" -> "New notebook"; "wconsol" -> "Consolidate to"; else -> "Choose account" }
    ScreenScaffold(Route.ACCOUNT_PICKER, title, onBack) { pad ->
        ScreenColumn(pad) {
            Text(
                when (mode) {
                    "notebook" -> "Name it, then pick its address — the account's next receive addresses. Used addresses already have on-chain history — picking one adopts its notes."
                    "wconsol" -> "Where should every coin end up? Pick one of your notebooks, or a used/new address — it becomes a notebook you can name from the list."
                    else -> "One seed holds many BIP-86 accounts — separate wallets with their own notebooks, switchable here. Notebooks live inside an account."
                },
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (mode == "notebook") {
                ShellTextField(
                    shellValue = view.nbCreateName, onInput = onName, singleLine = true, label = "Notebook name", snapshot = view,
                    placeholder = "name (optional — empty = the row's name)",
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                )
            }
            for (a in view.accounts) AccountRow(a, notebooks, mode == "notebook" && a.pill == "notebook") { onPick(a.index) }
            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { onPage(-1) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACCOUNTS_PAGE)) { Text("‹ Prev") }
                val p = view.accountPage
                Text(
                    if (notebooks) "notebooks ${p * 5 + 1} – ${p * 5 + 5}" else "accounts ${p * 5} – ${p * 5 + 4}",
                    Modifier.weight(1f), textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyMedium,
                )
                OutlinedButton(onClick = { onPage(1) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACCOUNTS_PAGE)) { Text("Next ›") }
            }
        }
    }
}

/** One account or notebook slot: a card with the pill, balance and the middle-truncated address. */
@Composable
private fun AccountRow(a: AccountItem, notebooks: Boolean, disabled: Boolean, onClick: () -> Unit) {
    val colors = if (a.active) CardDefaults.outlinedCardColors(containerColor = MaterialTheme.colorScheme.secondaryContainer)
    else CardDefaults.outlinedCardColors()
    OutlinedCard(
        onClick = onClick, enabled = !disabled, colors = colors,
        modifier = Modifier.fillMaxWidth().heightIn(min = 64.dp).testTag(Ids.accountRow(a.index)),
        border = androidx.compose.foundation.BorderStroke(if (a.active) 2.dp else 1.dp, if (a.active) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant),
    ) {
        Column(Modifier.padding(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            androidx.compose.foundation.layout.FlowRow(
                Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp),
                itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    if (notebooks) "Notebook ${a.index + 1}" else "Account ${a.index}",
                    style = MaterialTheme.typography.titleSmall, fontWeight = FontWeight.Bold,
                    // A taken slot is disabled, but its name stays readable (the default disabled tint is ~2:1 on the card).
                    color = if (disabled) MaterialTheme.colorScheme.onSurfaceVariant else androidx.compose.ui.graphics.Color.Unspecified,
                )
                if (a.pill.isNotEmpty()) Pill(a.pill)
                if (a.active) Pill("current", primary = true)
                if (a.balance.isNotEmpty()) Text(a.balance, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            MonoText(a.address, middle = true, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** A small status label: the Material 3 [Badge] (non-interactive, so it sits inside a clickable row). */
@Composable
private fun Pill(label: String, primary: Boolean = false) {
    Badge(
        containerColor = if (primary) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.surfaceContainerHighest,
        contentColor = if (primary) MaterialTheme.colorScheme.onPrimary else MaterialTheme.colorScheme.onSurfaceVariant,
    ) { Text(label, Modifier.padding(horizontal = 4.dp, vertical = 1.dp), style = MaterialTheme.typography.labelSmall) }
}
