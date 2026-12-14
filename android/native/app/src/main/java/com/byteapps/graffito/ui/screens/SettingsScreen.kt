package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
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
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextOverflow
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

/**
 * Settings (Settings tab root): a sectioned list. Key and account, Notes (the compose defaults and
 * the note size and locktime policy), Connection (network, Bitcoin node, block explorer) and General
 * (About and help). Every row sends the shell's own Settings action; nothing here decides policy.
 * Rows for screens built in later waves (private keys, quantum keys) only navigate.
 * The iCloud backup row of the Apple apps and the wallet cards (coins, spending wallet, sweep) are
 * not here: the first is Apple-only and the second belong to the Wallet tab.
 */
@Composable
fun SettingsScreen(
    ui: UiView,
    view: SettingsView,
    dispatch: (Action) -> Unit,
    input: (ViewInput) -> Long,
    onBack: (() -> Unit)?,
) {
    val composeOnly = view.settingsComposeOnly
    ScreenScaffold(Route.SETTINGS, if (composeOnly) "Compose defaults" else "Settings", if (composeOnly) onBack else null) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).imePadding().verticalScroll(rememberScrollState()).padding(bottom = 24.dp),
        ) {
            if (!composeOnly) {
                KeyAndAccountSection(ui, view, dispatch, input)
                NotesSection(ui, view, dispatch, input, composeOnly = false)
                ConnectionSection(ui, view, dispatch, input)
                GeneralSection(dispatch)
            } else {
                NotesSection(ui, view, dispatch, input, composeOnly = true)
            }
            if (ui.status.isNotEmpty()) StatusLine(ui.status, Modifier.padding(horizontal = 16.dp, vertical = 12.dp))
        }
    }
}

// ---- building blocks ---------------------------------------------------------------------------

@Composable
private fun SectionHeader(text: String) {
    Text(
        text, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 24.dp, bottom = 4.dp).semantics { heading() },
    )
}

/** One list row: title, a summary line, an optional trailing control; tappable when [onClick] is set. */
@Composable
private fun SettingsRow(
    title: String,
    summary: String? = null,
    onClick: (() -> Unit)? = null,
    tag: String? = null,
    summaryTag: String? = null,
    danger: Boolean = false,
    chevron: Boolean = false,
    trailing: (@Composable () -> Unit)? = null,
) {
    var mod = Modifier.fillMaxWidth().heightIn(min = 56.dp)
    if (onClick != null) mod = mod.clickable(onClick = onClick)
    if (tag != null) mod = mod.testTag(tag)
    ListItem(
        headlineContent = {
            Text(
                title,
                color = if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
            )
        },
        supportingContent = summary?.takeIf { it.isNotEmpty() }?.let { s ->
            { Text(s, modifier = if (summaryTag != null) Modifier.testTag(summaryTag) else Modifier, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        },
        trailingContent = trailing ?: if (chevron) ({ Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null) }) else null,
        modifier = mod,
    )
}

/** A row that opens a single-choice dialog (Material's list-preference pattern); [onPick] gets the chosen value. */
@Composable
private fun ChoiceRow(
    title: String,
    options: List<Pair<String, String>>,
    selected: String,
    onPick: (String) -> Unit,
    optionTag: String,
    summaryTag: String? = null,
    rowTag: String? = null,
) {
    var open by rememberSaveable(title) { mutableStateOf(false) }
    SettingsRow(
        title, options.firstOrNull { it.first == selected }?.second ?: selected,
        onClick = { open = true }, tag = rowTag, summaryTag = summaryTag, chevron = true,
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
                            Text(label, Modifier.padding(start = 16.dp), style = MaterialTheme.typography.bodyLarge)
                        }
                    }
                }
            },
            confirmButton = { TextButton(onClick = { open = false }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel") } },
        )
    }
}

@Composable
private fun SwitchRow(title: String, summary: String?, checked: Boolean, onChange: (Boolean) -> Unit, tag: String) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = summary?.let { { Text(it, color = MaterialTheme.colorScheme.onSurfaceVariant) } },
        trailingContent = { Switch(checked = checked, onCheckedChange = null) },
        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = checked, role = Role.Switch, onClick = { onChange(!checked) })
            .testTag(tag),
    )
}

/** A text note under a row, in the secondary colour. */
@Composable
private fun Hint(text: String, color: androidx.compose.ui.graphics.Color = MaterialTheme.colorScheme.onSurfaceVariant) {
    Text(text, style = MaterialTheme.typography.bodySmall, color = color, modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp))
}

// ---- Key and account ---------------------------------------------------------------------------

@Composable
private fun KeyAndAccountSection(ui: UiView, view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    SectionHeader("Key and account")
    if (view.keyProtectionDegraded) {
        Card(
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
        ) {
            Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                Icon(Icons.Filled.Warning, contentDescription = null, tint = MaterialTheme.colorScheme.onErrorContainer)
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    Text("Key not protected by this device", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onErrorContainer)
                    Text(
                        "Your key is stored without the operating system's screen-lock protection, so the app is guarding it on its own. " +
                            "This normally means an unsigned development build. If you see this in a store build, move your funds using your recovery phrase and reinstall.",
                        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onErrorContainer,
                    )
                }
            }
        }
    }
    // Wallet-level on purpose: kind, network and notebook count; the notebooks own their accounts and addresses.
    SettingsRow(
        "Account", view.settingsIdentity,
        onClick = if (view.settingsHierarchical) ({ dispatch(Action.Settings(SettingsAction.OpenAccountPicker)) }) else null,
        tag = Ids.OPEN_ACCOUNT_PICKER, chevron = view.settingsHierarchical,
    )
    HorizontalDivider()
    if (view.revealCanPublic) {
        SettingsRow("Public keys", "Account xpub, descriptor and addresses", { dispatch(Action.Settings(SettingsAction.RevealPublic)) }, Ids.REVEAL_PUBLIC, chevron = true)
        HorizontalDivider()
    }
    if (!ui.watchOnly) {
        SettingsRow("Private keys", "Recovery phrase and private keys. Needs your screen lock.", { dispatch(Action.Settings(SettingsAction.RevealPrivate)) }, Ids.REVEAL_PRIVATE, chevron = true)
        HorizontalDivider()
        SettingsRow("Quantum keys", "A post-quantum receive key for this notebook", { dispatch(Action.Settings(SettingsAction.OpenPqKeys)) }, Ids.OPEN_PQ_KEYS, chevron = true)
        HorizontalDivider()
    }
    val (pqOn, setPq) = rememberShellFlag(view.composeDefaultPqMlkem == "on", ViewSection.SETTINGS) { v ->
        input(ViewInput.ComposeDefaultPqMlkem(if (v) "on" else "off"))
    }
    SwitchRow(
        "Quantum protection", "Add post-quantum encryption to a directed note when the recipient has a quantum key.", pqOn,
        { v -> setPq(v); dispatch(Action.Settings(SettingsAction.SetComposeDefaultPqMlkem(if (v) "on" else "off"))) }, Ids.SET_COMPOSE_DEFAULT_PQ_MLKEM,
    )
    HorizontalDivider()
    // Destructive: the confirmation dialog (Modal.RESET_CONFIRM) is the second step.
    SettingsRow("Use a different key…", null, { dispatch(Action.Ui(UiAction.OpenResetConfirm)) }, Ids.OPEN_RESET_CONFIRM, danger = true)
}

// ---- Notes -------------------------------------------------------------------------------------

@Composable
private fun NotesSection(ui: UiView, view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, composeOnly: Boolean) {
    SectionHeader("Notes")
    Hint("What a fresh note starts with. Each of these can be changed for one note while writing it.")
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
        val rate = rememberShellField(view.composeDefaultFeeRate, ViewSection.SETTINGS) { input(ViewInput.ComposeDefaultFeeRate(it)) }
        ShellTextField(
            rate, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.SET_COMPOSE_DEFAULT_FEE), label = "Fee rate (sat/vB)", singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { dispatch(Action.Settings(SettingsAction.SetComposeDefaultFee("custom", rate.text))) }),
        )
    }
    HorizontalDivider()
    // Gift: committed when the field loses focus or Done is pressed, like the Slint field.
    run {
        val gift = rememberShellField(view.composeDefaultGift, ViewSection.SETTINGS) { input(ViewInput.ComposeDefaultGift(it)) }
        var focused by rememberSaveable { mutableStateOf(false) }
        // The last text sent to the shell: losing focus after Done must not send the same value twice.
        var committed by rememberSaveable { mutableStateOf(view.composeDefaultGift) }
        val commit = {
            if (gift.text != committed) {
                committed = gift.text
                dispatch(Action.Settings(SettingsAction.SetComposeDefaultGift(gift.text)))
            }
        }
        ShellTextField(
            gift,
            Modifier.padding(horizontal = 16.dp, vertical = 8.dp).testTag(Ids.SET_COMPOSE_DEFAULT_GIFT)
                .onFocusChanged { f ->
                    if (focused && !f.isFocused) commit()
                    focused = f.isFocused
                },
            label = "Gift to recipients (sats)", singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { commit() }),
            isError = view.composeDefaultGiftError.isNotEmpty(),
            supportingText = { Text(view.composeDefaultGiftError.ifEmpty { "Minimum 330 sats (the dust limit)." }) },
        )
    }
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
        "Coin selection", listOf("fewest" to "Fewest coins", "consolidate" to "Consolidate"), view.composeDefaultCoins,
        { v -> input(ViewInput.ComposeDefaultCoins(v)); dispatch(Action.Settings(SettingsAction.SetComposeDefaultCoins(v))) },
        Ids.SET_COMPOSE_DEFAULT_COINS,
    )
    if (composeOnly) return
    HorizontalDivider()
    // Note size limit: Standard suits modern relays; 80 is the compatibility fallback.
    ChoiceRow(
        "Note size limit",
        listOf("standard" to "Standard", "compat" to "80 compat", "custom" to "Custom"),
        chunkChoice(view),
        { v ->
            when (v) {
                "standard" -> { input(ViewInput.ChunkCustom(false)); dispatch(Action.Settings(SettingsAction.SetChunk("100000"))) }
                "compat" -> { input(ViewInput.ChunkCustom(false)); dispatch(Action.Settings(SettingsAction.SetChunk("80"))) }
                else -> input(ViewInput.ChunkCustom(true))
            }
        },
        Ids.SET_CHUNK,
    )
    if (chunkChoice(view) == "custom") {
        val chunk = rememberShellField(view.chunkText, ViewSection.SETTINGS) { input(ViewInput.ChunkText(it)) }
        ShellTextField(
            chunk, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.SET_CHUNK), label = "Bytes per output (20 to 100000)", singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { dispatch(Action.Settings(SettingsAction.SetChunk(chunk.text))) }),
        )
    }
    Hint("Largest OP_RETURN chunk per output. If a broadcast is rejected, switch to 80 compat and write the note again.")
    HorizontalDivider()
    ChoiceRow(
        "Transaction locktime",
        listOf("tip" to "Chain height", "zero" to "Zero", "custom" to "Custom"),
        view.locktimeMode,
        { v -> input(ViewInput.LocktimeMode(v)); dispatch(Action.Settings(SettingsAction.SetLocktime(v, view.locktimeText))) },
        Ids.SET_LOCKTIME,
    )
    if (view.locktimeMode == "custom") {
        val height = rememberShellField(view.locktimeText, ViewSection.SETTINGS) { input(ViewInput.LocktimeText(it)) }
        ShellTextField(
            height, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.SET_LOCKTIME), label = "Block height", singleLine = true,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { dispatch(Action.Settings(SettingsAction.SetLocktime("custom", height.text))) }),
        )
    }
    if (view.locktimeEffective.isNotEmpty()) Hint(view.locktimeEffective)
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

@Composable
private fun NodeBlock(ui: UiView, view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val core = nodeCoreRowSelected(ui)
    val electrum = nodeElectrumRowSelected(ui)
    val custom = nodeCustomRowSelected(ui)
    // The provider choices come from the shell: the network's presets, then Bitcoin Core, Electrum server, Custom.
    ChoiceRow(
        "Bitcoin node" + if (ui.nodeIsCore || ui.nodeIsElectrum) " · ${ui.nodeBackendLabel}" else "",
        ui.nodeOptions.mapIndexed { i, label -> i.toString() to label },
        ui.nodeIndex.toString(),
        { v -> val i = v.toInt(); input(ViewInput.NodeIndex(i)); dispatch(Action.Settings(SettingsAction.SetNodePreset(i))) },
        Ids.SET_NODE_PRESET,
    )
    Hint("Scans and broadcasts go through this server, which learns your address and IP. Use a provider, your own Esplora or mempool node, an Electrum server (the kind Sparrow uses) or Bitcoin Core.")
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
            keyboardActions = KeyboardActions(onDone = { saveAddress() }),
        )
        if (electrum) {
            Hint("Plain TCP to your electrs. Use Tailscale, Tor or an SSH tunnel unless it is on this network. Your server has no price oracle, so USD estimates stay hidden while it is active.")
            Button(
                onClick = { saveAddress() }, enabled = address.text.isNotBlank(),
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp).heightIn(min = 48.dp).testTag(Ids.SET_NODE_ELECTRUM_ADDRESS),
            ) { Text("Check connection") }
        }
    }
    if (core) CoreCredentials(view, dispatch, input, address)
    if (custom) {
        val url = rememberShellField(view.nodeCustomText, ViewSection.SETTINGS) { input(ViewInput.NodeCustomText(it)) }
        ShellTextField(
            url, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.SET_NODE_CUSTOM),
            label = "Esplora URL", singleLine = true, placeholder = "https://mempool.example/api",
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { dispatch(Action.Settings(SettingsAction.SetNodeCustom(url.text))) }),
        )
        Button(
            onClick = { dispatch(Action.Settings(SettingsAction.SetNodeCustom(url.text))) },
            modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp).heightIn(min = 48.dp),
        ) { Text("Use this URL") }
    }
    if ((core || electrum) && view.nodeHealthText.isNotEmpty()) {
        Text(
            view.nodeHealthText,
            Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp).testTag(Ids.NODE_HEALTH),
            style = MaterialTheme.typography.bodyMedium,
            color = if (ui.nodeHealthWarn) MaterialTheme.colorScheme.tertiary else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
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
    Hint("RPC user name and password. They are kept on this device only and never in the node address.")
    ShellTextField(
        user, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.NODE_USER_FIELD), label = "RPC user", singleLine = true,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Next),
    )
    ShellTextField(
        pass, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.NODE_PASS_FIELD), label = "RPC password", singleLine = true,
        sensitiveClipboard = true,
        visualTransformation = if (show) VisualTransformation.None else PasswordVisualTransformation(),
        keyboardOptions = secretKeyboard(ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { save() }),
        trailingIcon = {
            IconButton(onClick = { show = !show }, modifier = Modifier.heightIn(min = 48.dp)) {
                Icon(if (show) VisibilityOffIcon else VisibilityIcon, contentDescription = if (show) "Hide password" else "Show password")
            }
        },
    )
    Hint("The password crosses the network in plain text over http. Use Tailscale, Tor or an SSH tunnel unless the node is on this device's network.")
    val (saveCreds, setSaveCreds) = rememberShellFlag(view.nodeCoreSaveCreds, ViewSection.SETTINGS) { input(ViewInput.NodeCoreSaveCreds(it)) }
    SwitchRow(
        "Remember the password", if (saveCreds) "Stored on this device, protected by the system." else "Kept in memory for this session only. You will enter it again next time.",
        saveCreds, { v -> setSaveCreds(v); dispatch(Action.Settings(SettingsAction.SetNodeCoreSaveCreds(v))) }, Ids.SET_NODE_CORE_SAVE_CREDS,
    )
    Hint("Your node has no price oracle, so USD estimates stay hidden while it is active and no third-party price lookup happens.")
    Button(
        onClick = { save() }, enabled = address.text.isNotBlank(),
        modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp).heightIn(min = 48.dp).testTag(Ids.SET_NODE_CORE_CREDS),
    ) { Text("Save and check connection") }
}

@Composable
private fun ExplorerBlock(view: SettingsView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    ChoiceRow(
        "Block explorer",
        view.explorerOptions.mapIndexed { i, label -> i.toString() to label },
        view.explorerIndex.toString(),
        { v -> val i = v.toInt(); input(ViewInput.ExplorerIndex(i)); dispatch(Action.Settings(SettingsAction.SetExplorerPreset(i))) },
        Ids.SET_EXPLORER_PRESET,
    )
    Hint("Where Explorer links open a transaction: the link becomes the site's address followed by /tx/ and the transaction id.")
    if (view.explorerOptions.isNotEmpty() && view.explorerIndex == view.explorerOptions.size - 1) {
        val custom = rememberShellField(view.explorerCustomText, ViewSection.SETTINGS) { input(ViewInput.ExplorerCustomText(it)) }
        ShellTextField(
            custom, Modifier.padding(horizontal = 16.dp, vertical = 4.dp).testTag(Ids.SET_EXPLORER_CUSTOM),
            label = "Explorer address", singleLine = true, placeholder = "https://your-mempool-host (no trailing /tx)",
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false, imeAction = ImeAction.Done),
            keyboardActions = KeyboardActions(onDone = { dispatch(Action.Settings(SettingsAction.SetExplorerCustom(custom.text))) }),
        )
    }
}

// ---- General -----------------------------------------------------------------------------------

@Composable
private fun GeneralSection(dispatch: (Action) -> Unit) {
    SectionHeader("General")
    val rows = listOf("About" to "about", "Help" to "help", "Questions and answers" to "faq", "Privacy" to "privacy", "Terms and disclaimer" to "terms")
    for ((label, kind) in rows) {
        SettingsRow(label, null, { dispatch(Action.Settings(SettingsAction.OpenInfo(kind))) }, Ids.OPEN_INFO, chevron = true)
        HorizontalDivider()
    }
    SettingsRow("Source code", "Opens the project page in your browser", { dispatch(Action.Settings(SettingsAction.OpenSource)) }, Ids.OPEN_SOURCE)
}

/** The reset confirmation (Modal.RESET_CONFIRM). Cancel is the shell's back; the confirmed step is `ResetIdentity`. */
@Composable
fun ResetConfirmDialog(onConfirm: () -> Unit, onCancel: () -> Unit) {
    AlertDialog(
        onDismissRequest = onCancel,
        modifier = Modifier.testTag(Ids.MODAL_RESET_CONFIRM),
        title = { Text("Use a different key?") },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text("This removes the current key from this device and returns to the start, where you can create a new key or import a different one.")
                Text(
                    "Your notes and funds stay on the chain. Import the same key and account again and everything comes back. " +
                        "Make sure your recovery phrase is written down: without it, this key is gone.",
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = onConfirm, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.RESET_IDENTITY)) {
                Text("Remove key and start over", color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NAV_BACK)) { Text("Cancel") } },
    )
}
