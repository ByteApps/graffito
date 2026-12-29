package com.byteapps.graffito.ui.screens

import androidx.compose.material3.FilledTonalButton
import com.byteapps.graffito.ui.successColor
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemColors
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.ShellTextField
import com.byteapps.graffito.ui.VisibilityIcon
import com.byteapps.graffito.ui.VisibilityOffIcon
import com.byteapps.graffito.ui.rememberShellField
import com.byteapps.graffito.ui.rememberShellFlag
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.SettingsAction
import uniffi.graffito_shell.SettingsView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

/** The networks Settings offers, in the Slint order. */
private val Networks = listOf("mainnet", "testnet4", "signet", "regtest")

/** The node dropdown rows the shell appends after a network's presets: Bitcoin Core, Electrum server, Custom. */
fun nodeCoreRowSelected(ui: UiView): Boolean = ui.nodeIndex == ui.nodeOptions.size - 3
fun nodeElectrumRowSelected(ui: UiView): Boolean = ui.nodeIndex == ui.nodeOptions.size - 2
fun nodeCustomRowSelected(ui: UiView): Boolean = ui.nodeOptions.isNotEmpty() && ui.nodeIndex == ui.nodeOptions.size - 1

private val FeeTiers = listOf("economy" to "Economy", "normal" to "Normal", "fast" to "Fast", "custom" to "Custom")

/** What the chunk size setting reads as: standard (100000), 80 compat, or custom. */
fun chunkChoice(view: SettingsView): String = when {
    view.chunkCustom -> "custom"
    view.chunkText == "100000" -> "standard"
    view.chunkText == "80" -> "compat"
    else -> "custom"
}

/** The host part of an address or URL: `https://mempool.example/api` -> `mempool.example`. */
fun hostOf(url: String): String = url.trim().substringAfter("://").substringBefore("/").substringBefore("?")

/** What a "Custom…" choice reads as once chosen: its host, or that it is not set yet. */
fun customSummary(value: String): String = if (value.isBlank()) "Custom, not set" else "Custom · ${hostOf(value)}"

/** The first letter capitalised, for a shell summary that starts in lower case. */
private fun String.capitalised(): String = replaceFirstChar { it.uppercase() }

/**
 * Settings (Settings tab root): a sectioned list. Key and account, Notes (Contacts, then the compose defaults),
 * Connection (network, Bitcoin node, block explorer), Advanced (note size, locktime) and General
 * (About and help, then the destructive "Use a different key…" last). Every row sends the shell's own
 * Settings action; nothing here decides policy. Rows for screens built in later waves (private keys,
 * quantum keys) only navigate. The wallet cards (coins, spending wallet, sweep) are not here: they belong to the
 * Wallet tab. The Google backup row shows only when the shell offers it ([GoogleBackupSettings]).
 */
@Composable
fun SettingsScreen(
    ui: UiView,
    view: SettingsView,
    dispatch: (Action) -> Unit,
    input: (ViewInput) -> Long,
    onBack: (() -> Unit)?,
    canAskToUnlock: Boolean = false,
    /** Opens the phone's own screen lock setting. */
    onSetScreenLock: () -> Unit = {},
) {
    val composeOnly = view.settingsComposeOnly
    ScreenScaffold(Route.SETTINGS, if (composeOnly) "Writing defaults" else "Settings", if (composeOnly) onBack else null, bottomBar = { SettingsStatusBar(ui.status) }) { pad ->
        // The status bar rides above the keyboard, so while it shows the keyboard is already in [pad].
        val keyboard = if (ui.status.isEmpty()) Modifier.imePadding() else Modifier
        Column(
            Modifier.fillMaxSize().padding(pad).then(keyboard).verticalScroll(rememberScrollState()).padding(horizontal = rowInset()).padding(bottom = 24.dp),
        ) {
            if (!composeOnly) {
                KeyAndAccountSection(ui, view, dispatch, input, canAskToUnlock, onSetScreenLock)
                NotesSection(ui, view, dispatch, input, header = true)
                ConnectionSection(ui, view, dispatch, input)
                AdvancedSection(view, dispatch, input)
                GeneralSection(dispatch)
            } else {
                NotesSection(ui, view, dispatch, input, header = false)
            }
        }
    }
}

/**
 * The shell's status line, pinned: Settings is a long list, and a message under its last row was never seen. It takes
 * its own space at the bottom (the list ends above it). Gone as soon as the shell clears the status.
 */
@Composable
private fun SettingsStatusBar(status: String) {
    if (status.isEmpty()) return
    PinnedBar { PinnedStatus(status) }
}

// ---- building blocks ---------------------------------------------------------------------------

@Composable
private fun SectionHeader(text: String) {
    Text(
        text, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 24.dp, bottom = 4.dp).semantics { heading() },
    )
}

/**
 * One list row: title, a summary line, an optional trailing control; tappable when [onClick] is set. A tap first takes
 * the focus from a [CommitField], so that its unfinished edit is committed before the row's own action. Left to the
 * screen going away, the commit came after it, and its refusal showed on the next screen.
 */
@Composable
private fun SettingsRow(
    title: String,
    summary: String? = null,
    onClick: (() -> Unit)? = null,
    tag: String? = null,
    summaryTag: String? = null,
    danger: Boolean = false,
    trailing: (@Composable () -> Unit)? = null,
    secondLine: String = "",
    secondLineTag: String = "",
) {
    var mod = Modifier.fillMaxWidth().heightIn(min = 56.dp)
    val focus = LocalFocusManager.current
    if (onClick != null) mod = mod.clickable { focus.clearFocus(); onClick() }
    if (tag != null) mod = mod.testTag(tag)
    ListItem(
        headlineContent = {
            Text(
                title,
                color = if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
            )
        },
        supportingContent = if (summary.isNullOrEmpty() && secondLine.isEmpty()) null else {
            {
                Column {
                    if (!summary.isNullOrEmpty()) Text(summary, modifier = if (summaryTag != null) Modifier.testTag(summaryTag) else Modifier, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (secondLine.isNotEmpty()) Text(secondLine, Modifier.testTag(secondLineTag), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        },
        trailingContent = trailing,
        modifier = mod,
    )
}

/**
 * A row that opens a single-choice dialog (Material's list-preference pattern); [onPick] gets the chosen value.
 * [summary] replaces the chosen option's label (for a "Custom" choice that says what it is set to).
 * [hints] puts a line under an option in the dialog, by the option's value.
 */
@Composable
private fun ChoiceRow(
    title: String,
    options: List<Pair<String, String>>,
    selected: String,
    onPick: (String) -> Unit,
    optionTag: String,
    summaryTag: String? = null,
    rowTag: String? = null,
    summary: String? = null,
    hints: Map<String, String> = emptyMap(),
) {
    var open by rememberSaveable(title) { mutableStateOf(false) }
    SettingsRow(
        title, summary ?: options.firstOrNull { it.first == selected }?.second ?: selected,
        onClick = { open = true }, tag = rowTag, summaryTag = summaryTag,
    )
    if (open) {
        AlertDialog(
            onDismissRequest = { open = false },
            title = { Text(title) },
            text = {
                Column(Modifier.selectableGroup().verticalScroll(rememberScrollState())) {
                    for ((value, label) in options) {
                        Row(
                            Modifier.fillMaxWidth().heightIn(min = 48.dp)
                                .selectable(selected = value == selected, role = Role.RadioButton, onClick = { open = false; if (value != selected) onPick(value) })
                                .testTag(optionTag),
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            RadioButton(selected = value == selected, onClick = null)
                            val hint = hints[value]
                            if (hint == null) Text(label, Modifier.padding(start = 16.dp), style = MaterialTheme.typography.bodyLarge)
                            else Column(Modifier.padding(start = 16.dp, top = 8.dp, bottom = 8.dp)) {
                                Text(label, style = MaterialTheme.typography.bodyLarge)
                                Text(hint, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { open = false }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel") } },
        )
    }
}

/**
 * One switch; the whole row is the target. Not [enabled] dims the title and the switch, never [summary], which then says
 * why. [warning] puts the warning icon before it. [summaryLines] keeps room for that many lines of it.
 */
@Composable
internal fun SwitchRow(
    title: String,
    summary: String?,
    checked: Boolean,
    onChange: (Boolean) -> Unit,
    tag: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    warning: Boolean = false,
    summaryLines: Int = 1,
    colors: ListItemColors = ListItemDefaults.colors(),
) {
    ListItem(
        headlineContent = { if (enabled) Text(title) else Text(title, color = MaterialTheme.colorScheme.onSurface.copy(alpha = 0.38f)) },
        supportingContent = summary?.let {
            {
                val text = @Composable { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant, minLines = summaryLines) }
                if (warning) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Icon(Icons.Filled.Warning, contentDescription = null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurface)
                    text()
                } else text()
            }
        },
        trailingContent = { Switch(checked = checked, onCheckedChange = null, enabled = enabled) },
        colors = colors,
        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = checked, enabled = enabled, role = Role.Switch, onClick = { onChange(!checked) })
            .then(modifier).testTag(tag),
    )
}

/** A text note under a row, in the secondary colour. One sentence; more goes behind an [InfoHint]. */
@Composable
private fun Hint(text: String, color: androidx.compose.ui.graphics.Color = MaterialTheme.colorScheme.onSurfaceVariant) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = color, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp))
}

/** One sentence under a row, and an info button that opens the rest in a dialog. */
@Composable
internal fun InfoHint(text: String, title: String, detail: String) {
    var open by rememberSaveable(text) { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(text, Modifier.weight(1f), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        IconButton(onClick = { open = true }, modifier = Modifier.size(48.dp)) {
            Icon(Icons.Outlined.Info, contentDescription = "More about $title")
        }
    }
    if (open) {
        AlertDialog(
            onDismissRequest = { open = false },
            title = { Text(title) },
            text = { DialogText(detail) },
            confirmButton = { TextButton(onClick = { open = false }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Close") } },
        )
    }
}

/**
 * A text field whose value is committed (one shell action) when the user leaves it or presses Done,
 * not on every keystroke; typing is only the shell's input. It commits only when the user changed the text since
 * the last commit: a value the shell writes into the field (a refused address put back) is not an edit, and the
 * same text entered again after that is one. Only that flag is saved, never the text: it may hold a pasted login.
 */
@Composable
private fun CommitField(
    shellValue: String,
    tag: String,
    label: String,
    keyboardType: KeyboardType,
    onInput: (String) -> Long,
    onCommit: (String) -> Unit,
    error: String = "",
    caption: String? = null,
    vertical: Dp = 4.dp,
) {
    var edited by rememberSaveable { mutableStateOf(false) }
    val field = rememberShellField(shellValue, ViewSection.SETTINGS) { edited = true; onInput(it) }
    var focused by rememberSaveable { mutableStateOf(false) }
    val commit = {
        if (edited) {
            edited = false
            onCommit(field.text)
        }
    }
    val supporting = error.ifEmpty { caption.orEmpty() }
    ShellTextField(
        field,
        Modifier.padding(horizontal = 16.dp, vertical = vertical).testTag(tag).onFocusChanged { f ->
            if (focused && !f.isFocused) commit()
            focused = f.isFocused
        },
        label = label, singleLine = true,
        keyboardOptions = KeyboardOptions(
            keyboardType = keyboardType, imeAction = ImeAction.Done,
            autoCorrectEnabled = keyboardType != KeyboardType.Uri,
        ),
        keyboardActions = KeyboardActions(onDone = { commit() }),
        isError = error.isNotEmpty(),
        supportingText = supporting.takeIf { it.isNotEmpty() }?.let { t -> { Text(t) } },
    )
}

/** The one save button of the three node modes: "Save and check connection". */
@Composable
private fun SaveConnectionButton(enabled: Boolean, tag: String, onClick: () -> Unit) {
    FilledTonalButton(
        onClick = onClick, enabled = enabled,
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp).heightIn(min = 48.dp).testTag(tag),
    ) { Text("Save and check connection") }
}

// ---- Key and account ---------------------------------------------------------------------------

@Composable
private fun KeyAndAccountSection(ui: UiView, view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, canAskToUnlock: Boolean, onSetScreenLock: () -> Unit) {
    SectionHeader("Key and account")
    if (view.keyProtectionDegraded) {
        Card(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
        ) {
            Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Icon(Icons.Filled.Warning, contentDescription = null, tint = MaterialTheme.colorScheme.onSurface)
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text(view.keyWarningTitle, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurface)
                    Text(view.keyWarningBody, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurface)
                }
            }
        }
    }
    // The recovery phrase is the most common task here, so it comes first.
    if (!ui.watchOnly) {
        // The second line says where the phone keeps the key, in the shell's words; empty shows nothing.
        SettingsRow(
            "Recovery phrase", "And private keys. Needs your screen lock.", { dispatch(Action.Settings(SettingsAction.RevealPrivate)) }, Ids.REVEAL_PRIVATE,
            secondLine = view.keyStorageLine, secondLineTag = Ids.KEY_STORAGE,
        )
        HorizontalDivider()
    }
    GoogleBackupSettings(ui, dispatch, onSetScreenLock)
    // Wallet-level on purpose: kind, network and notebook count; the notebooks own their accounts and addresses.
    SettingsRow(
        "Account", view.settingsIdentity.capitalised(),
        onClick = if (view.settingsHierarchical) ({ dispatch(Action.Settings(SettingsAction.OpenAccountPicker)) }) else null,
        tag = Ids.OPEN_ACCOUNT_PICKER,
    )
    HorizontalDivider()
    if (view.revealCanPublic) {
        SettingsRow("Public keys", "For watch-only use in other wallets", { dispatch(Action.Settings(SettingsAction.RevealPublic)) }, Ids.REVEAL_PUBLIC)
        HorizontalDivider()
    }
    if (!ui.watchOnly) {
        SettingsRow("Quantum keys", "Lets others send you notes with quantum protection", { dispatch(Action.Settings(SettingsAction.OpenPqKeys)) }, Ids.OPEN_PQ_KEYS)
        HorizontalDivider()
    }
    val (pqOn, setPq) = rememberShellFlag(view.composeDefaultPqMlkem == "on", ViewSection.SETTINGS) { v ->
        input(ViewInput.ComposeDefaultPqMlkem(if (v) "on" else "off"))
    }
    SwitchRow(
        "Quantum protection", "Protects a note to someone who has a quantum key against future quantum computers.", pqOn,
        { v -> setPq(v); dispatch(Action.Settings(SettingsAction.SetComposeDefaultPqMlkem(if (v) "on" else "off"))) }, Ids.SET_COMPOSE_DEFAULT_PQ_MLKEM,
    )
    HorizontalDivider()
    // App-wide, off by default. The shell owns the value (config.json) and republishes it; the switch shows what it holds.
    SwitchRow(
        "Block screenshots", "Block screenshots and screen recordings of this app.",
        view.blockScreenshots, { v -> dispatch(Action.Settings(SettingsAction.SetBlockScreenshots(v))) }, Ids.SET_BLOCK_SCREENSHOTS,
    )
    // Without a screen lock there is nothing to ask for, so no row. Off counts only once the prompt is passed: the switch
    // shows what the shell holds, not the tap.
    if (canAskToUnlock) {
        HorizontalDivider()
        SwitchRow(
            "Ask to unlock", "Ask for your screen lock when Graffito opens.",
            view.askToUnlock, { v -> dispatch(Action.Settings(SettingsAction.SetAskToUnlock(v))) }, Ids.SET_ASK_TO_UNLOCK,
        )
    }
}

// ---- Notes -------------------------------------------------------------------------------------

@Composable
private fun NotesSection(ui: UiView, view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, header: Boolean) {
    if (header) {
        SectionHeader("Notes")
        // Above the hint, which is about the rows under it. Not in "Writing defaults" (no header), opened from a draft.
        SettingsRow("Contacts", "The people you write to", { dispatch(Action.Settings(SettingsAction.OpenContacts)) }, Ids.OPEN_CONTACTS)
        HorizontalDivider()
    }
    InfoHint("What a new note starts with.", "Writing defaults", "Each of these can be changed for one note while you are writing it.")
    ChoiceRow(
        "New notes", listOf("private" to "Private", "public" to "Public"), view.composeDefaultVisibility,
        { v -> input(ViewInput.ComposeDefaultVisibility(v)); dispatch(Action.Settings(SettingsAction.SetComposeDefaultVisibility(v))) },
        Ids.SET_COMPOSE_DEFAULT_VISIBILITY,
    )
    HorizontalDivider()
    ChoiceRow(
        "Fee", FeeTiers, view.composeDefaultFeeTier,
        { v -> input(ViewInput.ComposeDefaultFeeTier(v)); dispatch(Action.Settings(SettingsAction.SetComposeDefaultFee(v, view.composeDefaultFeeRate))) },
        Ids.SET_COMPOSE_DEFAULT_FEE,
    )
    if (view.composeDefaultFeeTier == "custom") {
        CommitField(
            view.composeDefaultFeeRate, Ids.SET_COMPOSE_DEFAULT_FEE, "Fee rate (sat/vB)", KeyboardType.Decimal,
            { input(ViewInput.ComposeDefaultFeeRate(it)) }, { dispatch(Action.Settings(SettingsAction.SetComposeDefaultFee("custom", it))) },
        )
    }
    HorizontalDivider()
    CommitField(
        view.composeDefaultGift, Ids.SET_COMPOSE_DEFAULT_GIFT, "Gift to recipients (sats)", KeyboardType.Number,
        { input(ViewInput.ComposeDefaultGift(it)) }, { dispatch(Action.Settings(SettingsAction.SetComposeDefaultGift(it))) },
        error = view.composeDefaultGiftError, caption = GIFT_CAPTION, vertical = 8.dp,
    )
    HorizontalDivider()
    ChoiceRow(
        "Pay from",
        buildList {
            add("notebook" to "Notebook")
            if (ui.spendingCapable) add("spending" to "Spending wallet")
            add("ask" to "Ask each time")
        },
        view.composeDefaultPayfrom,
        { v -> input(ViewInput.ComposeDefaultPayfrom(v)); dispatch(Action.Settings(SettingsAction.SetComposeDefaultPayfrom(v))) },
        Ids.SET_COMPOSE_DEFAULT_PAYFROM,
    )
    HorizontalDivider()
    ChoiceRow(
        "Coin selection", listOf("fewest" to COINS_FEWEST, "consolidate" to COINS_SMALLEST), view.composeDefaultCoins,
        { v -> input(ViewInput.ComposeDefaultCoins(v)); dispatch(Action.Settings(SettingsAction.SetComposeDefaultCoins(v))) },
        Ids.SET_COMPOSE_DEFAULT_COINS,
        hints = mapOf("fewest" to COINS_FEWEST_HINT, "consolidate" to COINS_SMALLEST_HINT),
    )
}

// ---- Connection --------------------------------------------------------------------------------

@Composable
private fun ConnectionSection(ui: UiView, view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    SectionHeader("Connection")
    // Which chain. Every network keeps its own notebooks for the same key.
    ChoiceRow(
        "Network", Networks.map { it to it }, view.settingsNetwork,
        { v -> dispatch(Action.Settings(SettingsAction.SetNetwork(v))) },
        Ids.SET_NETWORK, summaryTag = Ids.SETTINGS_NETWORK,
    )
    Hint("Every network keeps its own separate notebook for the same key.")
    HorizontalDivider()
    NodeBlock(ui, view, dispatch, input)
    HorizontalDivider()
    ExplorerBlock(view, dispatch, input)
}

/**
 * The node check: a status line (a check mark when connected, a warning in the error colour when the check
 * failed) and, when the shell sends one, a separate caveat line about a working connection.
 */
@Composable
private fun HealthLine(text: String, caveat: String, warn: Boolean) {
    val connected = text.startsWith("Connected")
    Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Top,
    ) {
        // A failed check (warn with no connection) is an error; "checking" and the rest stay quiet.
        val failed = warn && !connected
        if (failed) Icon(Icons.Filled.Warning, contentDescription = "Warning", tint = MaterialTheme.colorScheme.error, modifier = Modifier.size(20.dp))
        else if (connected) Icon(Icons.Filled.CheckCircle, contentDescription = "Connected", tint = successColor, modifier = Modifier.size(20.dp))
        Text(
            text, Modifier.weight(1f).testTag(Ids.NODE_HEALTH), style = MaterialTheme.typography.bodyMedium,
            color = if (failed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    if (caveat.isNotEmpty()) Row(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Top,
    ) {
        if (warn) Icon(Icons.Filled.Warning, contentDescription = "Warning", tint = MaterialTheme.colorScheme.onSurface, modifier = Modifier.size(20.dp))
        else Spacer(Modifier.size(20.dp))
        Text(
            caveat, Modifier.weight(1f).testTag(Ids.NODE_HEALTH_CAVEAT), style = MaterialTheme.typography.bodyMedium,
            color = if (warn) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun NodeBlock(ui: UiView, view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val core = nodeCoreRowSelected(ui)
    val electrum = nodeElectrumRowSelected(ui)
    val custom = nodeCustomRowSelected(ui)
    // The provider choices come from the shell: the network's presets, then Bitcoin Core, Electrum server, Custom.
    val label = ui.nodeOptions.getOrNull(ui.nodeIndex).orEmpty()
    val backend = ui.nodeBackendLabel.takeIf { (ui.nodeIsCore || ui.nodeIsElectrum) && it.isNotEmpty() && it != label }?.let { " · $it" }.orEmpty()
    ChoiceRow(
        "Bitcoin node",
        ui.nodeOptions.mapIndexed { i, l -> i.toString() to l },
        ui.nodeIndex.toString(),
        { v -> val i = v.toInt(); input(ViewInput.NodeIndex(i)); dispatch(Action.Settings(SettingsAction.SetNodePreset(i))) },
        Ids.SET_NODE_PRESET,
        summary = if (custom) customSummary(view.nodeCustomText) else label + backend,
    )
    InfoHint(
        "This server sees your addresses and IP.", "Bitcoin node",
        "Scans and broadcasts go through this server. Use a provider, your own Esplora or mempool node, an Electrum server (the kind Sparrow uses) or Bitcoin Core. " +
            "Your own node doesn't look up prices, so USD estimates stay hidden while it is active.",
    )
    val address = rememberShellField(ui.nodeAddressText, ViewSection.UI) { input(ViewInput.NodeAddressText(it)) }
    if (core || electrum) {
        val saveAddress = {
            dispatch(Action.Settings(if (core) SettingsAction.SetNodeAddress(address.text) else SettingsAction.SetNodeElectrumAddress(address.text)))
        }
        ShellTextField(
            address, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.NODE_ADDRESS_FIELD),
            label = if (core) "Node address" else "Server address", singleLine = true,
            placeholder = if (core) "192.168.1.10:8332 or umbrel.local" else "192.168.1.10:50001 or umbrel.local",
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { if (address.text.isNotBlank()) saveAddress() }),
        )
        if (electrum) {
            InfoHint(
                "This connection is unencrypted. Use Tailscale, Tor or an SSH tunnel unless the server runs on this device.", "Electrum server",
                "Your own Electrum server, over an unencrypted connection. It doesn't look up prices, so USD estimates stay hidden while it is active.",
            )
            SaveConnectionButton(address.text.isNotBlank(), Ids.SET_NODE_ELECTRUM_ADDRESS) { saveAddress() }
        }
    }
    if (core) CoreCredentials(view, dispatch, input, address)
    if (custom) {
        val url = rememberShellField(view.nodeCustomText, ViewSection.SETTINGS) { input(ViewInput.NodeCustomText(it)) }
        val valid = url.text.trim().let { it.startsWith("https://") && it.length > "https://".length }
        ShellTextField(
            url, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.NODE_ADDRESS_FIELD),
            label = "Server address", singleLine = true, placeholder = "https://mempool.example/api",
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { if (valid) dispatch(Action.Settings(SettingsAction.SetNodeCustom(url.text))) }),
            supportingText = { Text("Starts with https://") },
        )
        SaveConnectionButton(valid, Ids.SET_NODE_CUSTOM) { dispatch(Action.Settings(SettingsAction.SetNodeCustom(url.text))) }
    }
    if (view.nodeHealthText.isNotEmpty()) HealthLine(view.nodeHealthText, view.nodeHealthCaveat, ui.nodeHealthWarn)
}

/**
 * The Core RPC user and password. The password is masked with a show or hide toggle, never offered to
 * autofill or a password manager, and never logged or echoed anywhere else.
 */
@Composable
private fun CoreCredentials(view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, address: com.byteapps.graffito.ui.ShellFieldState) {
    ExcludeFromAutofill()
    val user = rememberShellField(view.nodeCoreUser, ViewSection.SETTINGS) { input(ViewInput.NodeCoreUser(it)) }
    val pass = rememberShellField(view.nodeCorePass.reveal(), ViewSection.SETTINGS) { input(ViewInput.NodeCorePass(RedactedSecret(it))) }
    var show by rememberSaveable { mutableStateOf(false) }
    val save = {
        // The fields' own text, not the last view: what the user sees is what is saved.
        dispatch(Action.Settings(SettingsAction.SetNodeCoreCreds(user.text, RedactedSecret(pass.text))))
        dispatch(Action.Settings(SettingsAction.SetNodeAddress(address.text)))
    }
    InfoHint(
        "The password crosses the network unencrypted. Use Tailscale, Tor or an SSH tunnel unless the node runs on this device.", "RPC credentials",
        "The RPC user name and password are kept on this device only, never in the node address.",
    )
    ShellTextField(
        user, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.NODE_USER_FIELD), label = "RPC user", singleLine = true,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Next),
    )
    ShellTextField(
        pass, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.NODE_PASS_FIELD), label = "RPC password", singleLine = true,
        sensitiveClipboard = true,
        visualTransformation = if (show) VisualTransformation.None else PasswordVisualTransformation(),
        keyboardOptions = secretKeyboard(ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { if (address.text.isNotBlank()) save() }),
        trailingIcon = {
            IconButton(onClick = { show = !show }, modifier = Modifier.heightIn(min = 48.dp)) {
                Icon(if (show) VisibilityOffIcon else VisibilityIcon, contentDescription = if (show) "Hide password" else "Show password")
            }
        },
    )
    val (saveCreds, setSaveCreds) = rememberShellFlag(view.nodeCoreSaveCreds, ViewSection.SETTINGS) { input(ViewInput.NodeCoreSaveCreds(it)) }
    SwitchRow(
        "Remember the password", if (saveCreds) "Stored on this device, protected by the system." else "Kept in memory for this session only. You will enter it again next time.",
        saveCreds, { v -> setSaveCreds(v); dispatch(Action.Settings(SettingsAction.SetNodeCoreSaveCreds(v))) }, Ids.SET_NODE_CORE_SAVE_CREDS,
    )
    SaveConnectionButton(address.text.isNotBlank(), Ids.SET_NODE_CORE_CREDS) { save() }
}

@Composable
private fun ExplorerBlock(view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val custom = view.explorerOptions.isNotEmpty() && view.explorerIndex == view.explorerOptions.size - 1
    ChoiceRow(
        "Block explorer",
        view.explorerOptions.mapIndexed { i, label -> i.toString() to label },
        view.explorerIndex.toString(),
        { v -> val i = v.toInt(); input(ViewInput.ExplorerIndex(i)); dispatch(Action.Settings(SettingsAction.SetExplorerPreset(i))) },
        Ids.SET_EXPLORER_PRESET,
        summary = if (custom) customSummary(view.explorerCustomText) else null,
    )
    InfoHint(
        "Where Explorer links open a transaction.", "Block explorer",
        "The link becomes the site's address followed by /tx/ and the transaction id.",
    )
    if (custom) {
        CommitField(
            view.explorerCustomText, Ids.SET_EXPLORER_CUSTOM, "Explorer address", KeyboardType.Uri,
            { input(ViewInput.ExplorerCustomText(it)) }, { dispatch(Action.Settings(SettingsAction.SetExplorerCustom(it))) },
            caption = "For example https://mempool.space",
        )
    }
}

// ---- Advanced ----------------------------------------------------------------------------------

@Composable
private fun AdvancedSection(view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    SectionHeader("Advanced")
    // Note size: Standard suits modern relays. An older relay takes one 80-byte piece, so Compatible helps a short note only.
    ChoiceRow(
        "Note size",
        listOf("standard" to "Standard", "compat" to "Compatible with older relays", "custom" to "Custom"),
        chunkChoice(view),
        { v ->
            when (v) {
                "standard" -> { input(ViewInput.ChunkCustom(false)); dispatch(Action.Settings(SettingsAction.SetChunk("100000"))) }
                "compat" -> { input(ViewInput.ChunkCustom(false)); dispatch(Action.Settings(SettingsAction.SetChunk("80"))) }
                else -> input(ViewInput.ChunkCustom(true))
            }
        },
        Ids.SET_CHUNK,
        hints = mapOf(
            "standard" to "Up to 100,000 bytes in one piece",
            "compat" to "Split into 80-byte pieces",
            "custom" to "Choose the piece size",
        ),
    )
    if (chunkChoice(view) == "custom") {
        CommitField(
            view.chunkText, Ids.SET_CHUNK, "Bytes per piece (20 to 100000)", KeyboardType.Number,
            { input(ViewInput.ChunkText(it)) }, { dispatch(Action.Settings(SettingsAction.SetChunk(it))) },
        )
    }
    Hint("If a short note is rejected, try Compatible with older relays. Longer notes need a newer relay.")
    HorizontalDivider()
    ChoiceRow(
        "Transaction locktime",
        listOf("tip" to "Chain height", "zero" to "Zero", "custom" to "Custom"),
        view.locktimeMode,
        { v -> input(ViewInput.LocktimeMode(v)); dispatch(Action.Settings(SettingsAction.SetLocktime(v, view.locktimeText))) },
        Ids.SET_LOCKTIME,
    )
    if (view.locktimeMode == "custom") {
        CommitField(
            view.locktimeText, Ids.SET_LOCKTIME, "Block height", KeyboardType.Number,
            { input(ViewInput.LocktimeText(it)) }, { dispatch(Action.Settings(SettingsAction.SetLocktime("custom", it))) },
        )
    }
    if (view.locktimeEffective.isNotEmpty()) Hint(view.locktimeEffective)
}

// ---- General -----------------------------------------------------------------------------------

@Composable
private fun GeneralSection(dispatch: (Action) -> Unit) {
    SectionHeader("General")
    val rows = listOf("About" to "about", "Help" to "help", "Questions and answers" to "faq", "Privacy" to "privacy", "Terms and disclaimer" to "terms")
    for ((label, kind) in rows) {
        SettingsRow(label, null, { dispatch(Action.Settings(SettingsAction.OpenInfo(kind))) }, Ids.OPEN_INFO)
        HorizontalDivider()
    }
    SettingsRow("Source code", "Opens the project page in your browser", { dispatch(Action.Settings(SettingsAction.OpenSource)) }, Ids.OPEN_SOURCE)
    HorizontalDivider()
    // Destructive, so last: the confirmation dialog (Modal.RESET_CONFIRM) is the second step.
    SettingsRow("Use a different key…", null, { dispatch(Action.Ui(UiAction.OpenResetConfirm)) }, Ids.OPEN_RESET_CONFIRM, danger = true)
}

/**
 * The reset confirmation (Modal.RESET_CONFIRM). Cancel is the shell's back; the confirmed step is `ResetIdentity`.
 * The protecting sentences come first. The words are kept short to fit at the largest font (GateSelfTest), and the
 * body scrolls so that nothing is cut off where they do not. With the Google backup on ([googleBackup]) it also says
 * that the copy there goes, and to keep the app until it has.
 */
@Composable
fun ResetConfirmDialog(onConfirm: () -> Unit, onCancel: () -> Unit, googleBackup: Boolean = false) {
    AlertDialog(
        onDismissRequest = onCancel,
        modifier = Modifier.testTag(Ids.MODAL_RESET_CONFIRM),
        title = { Text("Use a different key?") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.Top) {
                    Icon(Icons.Filled.Warning, contentDescription = null, tint = MaterialTheme.colorScheme.error, modifier = Modifier.size(24.dp))
                    Text(
                        "First back up your recovery phrase or private key, and any quantum key. They are deleted from this device for good.",
                        Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurface, style = MaterialTheme.typography.bodyMedium,
                    )
                }
                Text(
                    if (googleBackup) GoogleBackupWords.USE_DIFFERENT_KEY_GOOGLE_ADDS else "Your notes and funds stay on the chain. Import the same keys to get them back.",
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onConfirm, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.RESET_IDENTITY)) {
                Text("Remove keys and start over", color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NAV_BACK)) { Text("Cancel") } },
    )
}
