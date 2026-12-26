package com.byteapps.graffito.ui.screens

import androidx.compose.material.icons.filled.Warning
import com.byteapps.graffito.ui.MainButton
import android.view.inputmethod.InputMethodManager
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import com.byteapps.graffito.ui.OpenInBrowserIcon
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.ShellTextField
import com.byteapps.graffito.ui.rememberShellField
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SweepAction
import uniffi.graffito_shell.SweepView
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

private val TIER_NAMES = listOf("Economy", "Normal", "Fast", "Custom")

/** Whether this is the combine-coins form (`ui.sweepKind`); anything else is "send all funds out". */
fun isConsolidate(ui: UiView): Boolean = ui.sweepKind == "consolidate"

/**
 * The shell's destination label ("Everything to: Contact A · bcrt1p…", "Consolidate within Daily notes · bcrt1p…",
 * "Everything to: bcrt1p…") as a name and an address. Either may be empty; an unknown shape is returned whole as the name.
 */
fun sweepDestination(label: String): Pair<String, String> {
    val body = label.removePrefix("Everything to: ").removePrefix("Consolidate within ").trim()
    val i = body.lastIndexOf(" · ")
    return when {
        i >= 0 -> body.substring(0, i) to body.substring(i + 3)
        body.length > 20 && body.none { it == ' ' } -> "" to body
        else -> body to ""
    }
}

/** Groups each amount followed by "sats" ("220000 sats" reads "220,000 sats"); digits inside an address stay as they are. */
fun groupedAmounts(line: String): String =
    Regex("\\b\\d{4,}(?= sats\\b)").replace(line) { m -> m.value.toLongOrNull()?.let { java.text.NumberFormat.getIntegerInstance(java.util.Locale.US).format(it) } ?: m.value }

/** The fee-paying wallet cannot cover the fee. */
private fun fundingShort(line: String): Boolean = line.startsWith("external wallet holds")

/**
 * The cost line in words: amounts grouped ("sweeps 246090 sats" reads "Sweeps 246,090 sats"), the first letter capital,
 * a problem's "~290 sat fee" as "about 290 sats", and a next step where the send cannot work.
 */
fun sweepCostText(line: String): String {
    val words = line
        .replace(Regex("the ~(\\d+) sat fee"), "the fee of about $1 sats")
        .replace(Regex("needs ~(\\d+)"), "needs about $1 sats")
    val grouped = Regex("\\d{4,}").replace(words) { m -> m.value.toLongOrNull()?.let { java.text.NumberFormat.getIntegerInstance(java.util.Locale.US).format(it) } ?: m.value }
        .replaceFirstChar { it.uppercase() }
    return when {
        "can't cover" in line || "leaves less than" in line -> "$grouped. Add funds or choose a lower fee."
        line.startsWith("nothing to") -> "$grouped. Add funds, or refresh the Wallet tab."
        fundingShort(line) -> "$grouped. Choose a lower fee or another external wallet."
        else -> grouped
    }
}

/**
 * The cost line as labelled rows ("Sends" / "Network fee" / "They receive"; "Combines" / "Network fee" / "You keep"),
 * every amount ending in "sats"; null when the line has another shape (shown as text then). When an external wallet pays
 * the fee, the full amount arrives, so it comes last and the fee row says who pays; the shell sends the same line for a
 * [combine], where the user keeps the amount.
 */
fun sweepCostRows(line: String, combine: Boolean = false): List<Pair<String, String>>? {
    fun sats(n: String) = "${sweepCostText(n)} sats"
    val parts = line.split(" · ")
    Regex("^destination receives (\\d+) sats in full$").find(parts[0])?.let { full ->
        val fee = parts.getOrNull(1)?.let { Regex("^fee ~(\\d+) sats from the external wallet \\((\\d+) sats change back\\)$").find(it) }
        if (fee == null || parts.size != 2) return null
        return listOfNotNull(
            "Network fee, paid by the external wallet" to "about ${sats(fee.groupValues[1])}",
            ("Change to the external wallet" to sats(fee.groupValues[2])).takeIf { fee.groupValues[2] != "0" },
            (if (combine) "You keep" else "They receive") to sats(full.groupValues[1]),
        )
    }
    val rows = parts.map { part ->
        Regex("^sweeps (\\d+) sats$").find(part)?.let { return@map "Sends" to sats(it.groupValues[1]) }
        Regex("^fee ~(\\d+) sats$").find(part)?.let { return@map "Network fee" to "about ${sats(it.groupValues[1])}" }
        Regex("^destination receives (\\d+)$").find(part)?.let { return@map "They receive" to sats(it.groupValues[1]) }
        Regex("^combines (\\d+) coins → 1$").find(part)?.let { return@map "Combines" to "${it.groupValues[1]} coins into 1" }
        Regex("^keeps (\\d+)$").find(part)?.let { return@map "You keep" to sats(it.groupValues[1]) }
        return null
    }
    return rows.takeIf { it.size >= 2 }
}

/** A cost line that is a problem, not a cost (the shell gives no flag): nothing to send, no rate, a balance below the fee. */
fun sweepCostIsProblem(line: String): Boolean =
    line.startsWith("nothing to") || line.startsWith("enter a fee") || line.startsWith("balance ") || fundingShort(line)

/**
 * The form shared by "Send all funds out" (sweep, after its destination step) and "Combine coins" (consolidate): where
 * the money goes, the fee (a choice of three speeds or a rate), what it costs, the coins it spends (fixed: both spend
 * everything), and a locktime disclosure. The one action is pinned in the bar with the reason it is unavailable and the
 * shell's last message. A watch-only wallet signs elsewhere, optionally with the fee paid from another wallet.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun SweepScreen(ui: UiView, view: SweepView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, onBack: () -> Unit) {
    val consolidate = isConsolidate(ui)
    val title = if (consolidate) "Combine coins" else "Send all funds out"
    val needsFunding = view.sweepFundExternal && !ui.fundingReady
    val label = when {
        ui.walletScanBusy -> "Syncing…"
        ui.feesPending -> "Loading fee rates…"
        needsFunding -> "Choose an external wallet first"
        ui.watchOnly || view.sweepFundExternal -> "Sign on another device"
        else -> "Review"
    }
    // A send the shell says cannot work turns Review off; choosing an external wallet stays possible.
    val problem = sweepCostIsProblem(view.sweepCostLine)
    // Not shown while it may still change: a sync can find coins, rates are on their way, and until an external wallet
    // is chosen the shell keeps the line for paying the fee from this one.
    val showProblem = problem && !needsFunding && !ui.walletScanBusy && !(ui.feesPending && view.sweepCostLine.startsWith("enter a fee"))
    // The destination step's keyboard must not follow the user here (it stayed up on a real phone, nothing focused).
    val focus = LocalFocusManager.current
    val keyboard = LocalSoftwareKeyboardController.current
    val window = LocalView.current
    // Once per visit: this must not take the keyboard from a rate being typed when the screen is restored.
    var cleared by rememberSaveable { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        if (!cleared) {
            cleared = true
            focus.clearFocus(force = true)
            keyboard?.hide()
            window.context.getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(window.windowToken, 0)
        }
    }
    val reason = when {
        ui.walletScanBusy -> "Syncing your coins. This is available when it finishes."
        ui.feesPending -> "Fee rates are loading. Enter your own rate to continue now."
        else -> ""
    }
    ScreenScaffold(
        Route.SWEEP, title, onBack, compact = true,
        bottomBar = {
            Surface(tonalElevation = 3.dp, modifier = Modifier.fillMaxWidth().navigationBarsPadding().imePadding()) {
                Column(Modifier.padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    StatusLine(ui.status)
                    if (reason.isNotEmpty()) Text(reason, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (showProblem) Text(sweepCostText(view.sweepCostLine), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
                    MainButton(
                        onClick = {
                            if (needsFunding) { input(ViewInput.FundingReturn(Route.SWEEP)); dispatch(Action.Ui(UiAction.OpenFunding)) }
                            else dispatch(Action.Sweep(SweepAction.SweepSend))
                        },
                        enabled = !ui.walletScanBusy && !ui.feesPending && (needsFunding || !problem),
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(if (needsFunding) Ids.OPEN_FUNDING else Ids.SWEEP_SEND),
                    ) { Text(label) }
                }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(horizontal = screenMargin(), vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Destination(consolidate, view, ui.sweepDest)
            if (view.sweepDestNote.isNotEmpty()) {
                OutlinedCard(Modifier.fillMaxWidth()) {
                    Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Icon(Icons.Filled.Warning, contentDescription = "Warning", tint = MaterialTheme.colorScheme.onSurface)
                        Text(view.sweepDestNote, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurface)
                    }
                }
            }
            FeeCard(view, dispatch, input)
            // A problem line is in the bar, beside the button it turns off.
            if (view.sweepCostLine.isNotEmpty() && !problem) {
                val rows = sweepCostRows(view.sweepCostLine, consolidate)
                if (rows != null) {
                    OutlinedCard(Modifier.fillMaxWidth()) {
                        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            rows.forEachIndexed { i, (label, value) ->
                                val last = i == rows.lastIndex
                                Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                                    Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    Text(value, style = if (last) MaterialTheme.typography.titleMedium else MaterialTheme.typography.bodyLarge)
                                }
                            }
                        }
                    }
                } else {
                    Text(sweepCostText(view.sweepCostLine), style = MaterialTheme.typography.bodyLarge)
                }
            }
            if (ui.watchOnly) FundFromAnother(ui, view, dispatch, input)
            InputsCard(view, dispatch, input)
            LocktimeCard(view, dispatch, input)
        }
    }
}

@Composable
private fun Destination(consolidate: Boolean, view: SweepView, destination: String) {
    // The label's address may be shortened by the shell; `ui.sweepDest` is the whole one.
    val (name, labelAddress) = sweepDestination(view.sweepToLabel)
    val address = destination.ifEmpty { labelAddress }
    OutlinedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(if (consolidate) "Combine" else "Sweep", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(if (consolidate) "Every coin ends up in" else "Every coin goes to", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (name.isNotEmpty()) Text(name, style = MaterialTheme.typography.titleMedium)
            if (address.isNotEmpty()) GroupedAddress(address, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun FeeCard(view: SweepView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    OutlinedCard(Modifier.fillMaxWidth()) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Text("Network fee", style = MaterialTheme.typography.titleSmall)
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                TIER_NAMES.forEachIndexed { i, name ->
                    FilterChip(
                        view.sweepTier == i, { dispatch(Action.Sweep(SweepAction.SetSweepTier(i))) }, { Text(name) },
                        leadingIcon = selectedCheck(view.sweepTier == i), modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SET_SWEEP_TIER),
                    )
                }
            }
            if (view.sweepTier == 3) {
                com.byteapps.graffito.ui.ExcludeFromAutofill()
                ShellTextField(
                    rememberShellField(view.sweepRateText, ViewSection.SWEEP) { t -> input(ViewInput.SweepRateText(t)).also { dispatch(Action.Sweep(SweepAction.SweepRateChanged)) } },
                    Modifier.testTag(Ids.SWEEP_RATE_FIELD), label = "Rate (sat/vB)", singleLine = true,
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done),
                )
            }
        }
    }
}

@Composable
private fun FundFromAnother(ui: UiView, view: SweepView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    OutlinedCard(Modifier.fillMaxWidth()) {
        Column {
            val toggle = { on: Boolean -> input(ViewInput.SweepFundExternal(on)); dispatch(Action.Sweep(SweepAction.ToggleSweepFundExternal(on))) }
            ListItem(
                headlineContent = { Text("Pay the fee from another wallet") },
                supportingContent = { Text("The full balance arrives at the destination. The fee comes out of the external wallet, and its change returns there.") },
                trailingContent = { Switch(checked = view.sweepFundExternal, onCheckedChange = null) },
                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                modifier = Modifier.heightIn(min = 56.dp).clickable { toggle(!view.sweepFundExternal) }.testTag(Ids.TOGGLE_SWEEP_FUND_EXTERNAL),
            )
            if (view.sweepFundExternal) {
                HorizontalDivider()
                ListItem(
                    headlineContent = { Text(groupedAmounts(view.fundingSummary).ifEmpty { "No external wallet chosen" }) },
                    supportingContent = { Text(if (ui.fundingReady) "Use a different external wallet" else "Choose an external wallet to continue") },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.heightIn(min = 56.dp).clickable { input(ViewInput.FundingReturn(Route.SWEEP)); dispatch(Action.Ui(UiAction.OpenFunding)) },
                )
            }
        }
    }
}

@Composable
private fun InputsCard(view: SweepView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val total = view.sweepCoins.sumOf { it.value.filter(Char::isDigit).toLongOrNull() ?: 0L }
    val n = view.sweepCoins.size
    OutlinedCard(Modifier.fillMaxWidth()) {
        Column {
            ListItem(
                headlineContent = { Text(if (n == 1) "1 coin" else "$n coins") },
                supportingContent = { Text("${satsText(total.toString())} in all. Every coin is spent, so the choice is fixed.") },
                trailingContent = {
                    Icon(
                        if (view.sweepInputsExpanded) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
                        contentDescription = if (view.sweepInputsExpanded) "Hide the coins" else "Show the coins",
                    )
                },
                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                modifier = Modifier.heightIn(min = 56.dp).clickable { input(ViewInput.SweepInputsExpanded(!view.sweepInputsExpanded)) },
            )
            if (view.sweepInputsExpanded) {
                view.sweepCoins.forEachIndexed { i, c ->
                    HorizontalDivider()
                    ListItem(
                        headlineContent = { Text(satsText(c.value)) },
                        supportingContent = { Text((if (c.confirmed) "Confirmed" else "Waiting for a block") + " · " + c.txidShort) },
                        trailingContent = if (c.explorer.isEmpty()) null else {
                            { Icon(OpenInBrowserIcon, contentDescription = "Open in explorer", Modifier.size(20.dp)) }
                        },
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        modifier = Modifier.heightIn(min = 56.dp).let { m ->
                            if (c.explorer.isEmpty()) m else m.clickable { dispatch(Action.Ui(UiAction.ActExplorer(c.explorer))) }.testTag(Ids.ACT_EXPLORER)
                        },
                    )
                }
            }
        }
    }
}

private fun lockModeWords(mode: String, height: String): String = when (mode) {
    "zero" -> "zero"
    "custom" -> if (height.isEmpty()) "a block height you choose" else "block $height"
    else -> "the current chain height"
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun LocktimeCard(view: SweepView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    OutlinedCard(Modifier.fillMaxWidth()) {
        Column {
            ListItem(
                headlineContent = { Text("Advanced: locktime") },
                supportingContent = { Text("Locktime: ${lockModeWords(view.sweepLocktimeMode, view.sweepLocktimeHeight)}") },
                trailingContent = {
                    Icon(
                        if (view.sweepLocktimeExpanded) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
                        contentDescription = if (view.sweepLocktimeExpanded) "Hide the locktime" else "Show the locktime",
                    )
                },
                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                modifier = Modifier.heightIn(min = 56.dp).clickable { input(ViewInput.SweepLocktimeExpanded(!view.sweepLocktimeExpanded)) },
            )
            if (view.sweepLocktimeExpanded) {
                HorizontalDivider()
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        for ((mode, name) in listOf("tip" to "Chain height", "zero" to "Zero", "custom" to "Custom")) {
                            FilterChip(
                                view.sweepLocktimeMode == mode, { dispatch(Action.Sweep(SweepAction.SetSweepLocktime(mode, view.sweepLocktimeHeight))) }, { Text(name) },
                                leadingIcon = selectedCheck(view.sweepLocktimeMode == mode), modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SET_SWEEP_LOCKTIME),
                            )
                        }
                    }
                    if (view.sweepLocktimeMode == "custom") {
                        val field = rememberShellField(view.sweepLocktimeHeight, ViewSection.SWEEP) { t -> input(ViewInput.SweepLocktimeHeight(t)) }
                        ShellTextField(
                            field, label = "Block height", singleLine = true,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
                            keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { dispatch(Action.Sweep(SweepAction.SetSweepLocktime("custom", field.text))) }),
                        )
                        TextButton(
                            onClick = { dispatch(Action.Sweep(SweepAction.SetSweepLocktime("custom", field.text))) },
                            modifier = Modifier.heightIn(min = 48.dp),
                        ) { Text("Apply") }
                    }
                    if (view.sweepLocktimeEffective.isNotEmpty()) Text(view.sweepLocktimeEffective, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (view.sweepLocktimeWarn.isNotEmpty()) Text(view.sweepLocktimeWarn, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }
}
