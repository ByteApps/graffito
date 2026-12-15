package com.byteapps.graffito.ui.screens

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.AssistChip
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.ModalBottomSheetProperties
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.LocalOverlaySecurity
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.ShellFieldState
import com.byteapps.graffito.ui.ShellTextField
import com.byteapps.graffito.ui.rememberShellField
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ChangeAction
import uniffi.graffito_shell.ChangeView
import uniffi.graffito_shell.ComposeAction
import uniffi.graffito_shell.ComposeView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

/** The smallest gift the network accepts (a dust output), as the shell's own refusal says. */
const val DUST_SATS = 330

/** Whether the Review button can be pressed: the same rule the Slint button uses, per way of paying. */
fun composeReviewEnabled(ui: UiView, view: ComposeView): Boolean {
    val ready = ui.spendEnough && view.giftValid
    return when {
        view.composeSending -> false
        ui.fundExternal -> if (ui.fundingReady) ready else true // not ready: the button opens the funding wallets
        else -> ready && !ui.walletScanBusy
    }
}

/** What the Review button says (UX plan: "Review"; watch-only and external signing continue to "Sign on another device"). */
fun composeReviewLabel(ui: UiView, view: ComposeView): String = when {
    view.composeSending -> if (ui.composeStage == "broadcasting") "Publishing…" else "Signing…"
    ui.fundExternal -> if (ui.fundingReady) "Sign on another device" else "Choose a funding wallet first"
    ui.walletScanBusy -> "Syncing…"
    ui.watchOnly -> "Sign on another device"
    else -> "Review"
}

/** Which of the shell's compose actions the Review button sends, by way of paying (Slint's four buttons). */
fun composeReviewAction(ui: UiView): Action = when {
    ui.mixedLinkageHint -> Action.Compose(ComposeAction.ComposeSendMixed)
    ui.fundExternal -> if (ui.fundingReady) Action.Compose(ComposeAction.FundBuild) else Action.Ui(UiAction.OpenFunding)
    ui.payFrom == "spending" -> Action.Compose(ComposeAction.SpendingComposeSend)
    else -> Action.Compose(ComposeAction.ComposeSend)
}

private fun composeReviewTag(ui: UiView): String = when {
    ui.mixedLinkageHint -> Ids.COMPOSE_SEND_MIXED
    ui.fundExternal -> if (ui.fundingReady) Ids.FUND_BUILD else Ids.OPEN_FUNDING
    ui.payFrom == "spending" -> Ids.COMPOSE_SEND_SPENDING
    else -> Ids.COMPOSE_SEND
}

/**
 * Write a note: To, the note, a strip of status pills (each opens that setting's per-note sheet), the cost,
 * and a pinned Review button. The gear in the bar opens the options menu (one row per setting, reset, edit
 * defaults). Policy lives in Settings; whatever is changed here dies with the note (the shell resets it).
 * Back asks before it throws a draft away.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun ComposeScreen(
    ui: UiView,
    view: ComposeView,
    change: ChangeView,
    dispatch: (Action) -> Unit,
    input: (ViewInput) -> Long,
    onBack: () -> Unit,
) {
    val text = rememberShellField(view.composeText, ViewSection.COMPOSE) { t ->
        val n = input(ViewInput.ComposeText(t))
        dispatch(Action.Ui(UiAction.ComposeChanged))
        n
    }
    var askDiscard by remember { mutableStateOf(false) }
    val dirty = text.text.isNotBlank()
    val requestBack = { if (dirty) askDiscard = true else onBack() }
    // The gear menu and a sheet are windows of their own and take back themselves.
    BackHandler(enabled = view.sheetKind.isEmpty() && !view.cardOpen) { requestBack() }

    ScreenScaffold(
        Route.COMPOSE, "New note", requestBack, compact = true,
        actions = {
            Box {
                IconButton(onClick = { dispatch(Action.Compose(ComposeAction.CardToggle)) }, modifier = Modifier.size(48.dp).testTag(Ids.CARD_TOGGLE)) {
                    Icon(Icons.Filled.Settings, contentDescription = "Options for this note")
                }
                OptionsMenu(ui, view, change, dispatch, input)
            }
        },
        bottomBar = { ReviewBar(ui, view, text.text.isNotBlank(), dispatch) },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).imePadding().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            ToSection(ui, view, dispatch)
            NoteField(text, view.composePrivate)
            if (ui.watchOnly) {
                Text(
                    "This notebook is watch-only: you can write public notes. Signing happens on your other device.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(0.dp)) {
                if (!ui.watchOnly) Pill(view.pillVisibility, view.ovVisibility, "visibility", false, dispatch)
                if (ui.directed && view.pillQuantumTappable) Pill(view.pillQuantum, view.ovQuantum, "quantum", view.pillQuantumMuted, dispatch)
                if (!ui.watchOnly && ui.payFrom == "notebook") Pill(view.pillPassphrase, view.ovPassphrase, "passphrase", false, dispatch)
                Pill(view.pillFee, view.ovFee, "fee", false, dispatch)
                if (ui.directed) Pill(view.pillGift, view.ovGift, "gift", false, dispatch)
                if (!ui.fundExternal) Pill(view.pillPayfrom, view.ovPayfrom, "payfrom", false, dispatch)
            }
            CostSection(ui, view)
            Problems(ui, view, text.text.isNotBlank(), dispatch)
            Text(
                if (view.composePrivate) "Encrypted forever on-chain: only your key and the recipient can read it."
                else "Public notes are world-readable, forever.",
                style = MaterialTheme.typography.bodySmall,
                color = if (view.composePrivate) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error,
            )
        }
    }

    if (view.sheetKind.isNotEmpty()) OverrideSheet(ui, view, change, dispatch, input)
    if (askDiscard) {
        AlertDialog(
            onDismissRequest = { askDiscard = false },
            title = { Text("Discard this note?") },
            text = { Text("What you have written will be lost.") },
            confirmButton = { TextButton(onClick = { askDiscard = false; onBack() }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Discard") } },
            dismissButton = { TextButton(onClick = { askDiscard = false }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Keep writing") } },
        )
    }
}

@Composable
private fun ToSection(ui: UiView, view: ComposeView, dispatch: (Action) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("To", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        // The first recipient is the one picked on the previous screen ("My notebook" for a note to yourself).
        Card(Modifier.fillMaxWidth().testTag(Ids.COMPOSE_RECIPIENT), colors = CardDefaults.outlinedCardColors()) {
            Text(
                ui.toLabel.ifEmpty { "My notebook" }, Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        for (chip in view.toChips) {
            Card(Modifier.fillMaxWidth(), colors = CardDefaults.outlinedCardColors()) {
                Row(Modifier.padding(start = 16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(chip.name.ifEmpty { chip.address }, Modifier.weight(1f).padding(vertical = 14.dp), style = MaterialTheme.typography.bodyLarge)
                    IconButton(
                        onClick = { dispatch(Action.Compose(ComposeAction.RemoveChip(chip.address))) },
                        modifier = Modifier.size(48.dp).testTag(Ids.REMOVE_CHIP),
                    ) { Icon(Icons.Filled.Close, contentDescription = "Remove ${chip.name.ifEmpty { "recipient" }}") }
                }
            }
        }
        if (ui.directed && !ui.watchOnly) {
            OutlinedButton(
                onClick = { dispatch(Action.Compose(ComposeAction.AddRecipientOpen)) },
                enabled = view.toChips.size + 1 < 255,
                modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ADD_RECIPIENT),
            ) {
                Icon(Icons.Filled.Add, contentDescription = null, Modifier.size(18.dp))
                Text(if (view.toChips.size + 1 >= 255) "Recipient limit reached (255)" else "Add recipient", Modifier.padding(start = 8.dp))
            }
        }
    }
}

/** The note itself. For a private note it is a secret: Copy and Cut write a sensitive clip and the keyboard does not learn from it. */
@Composable
private fun NoteField(text: ShellFieldState, secret: Boolean) {
    ShellTextField(
        text, Modifier.testTag(Ids.COMPOSE_TEXT), label = "Note", minLines = 6, sensitiveClipboard = secret,
        keyboardOptions = KeyboardOptions(autoCorrectEnabled = !secret, imeAction = ImeAction.Default),
    )
}

@Composable
private fun Pill(label: String, overridden: Boolean, key: String, muted: Boolean, dispatch: (Action) -> Unit) {
    AssistChip(
        onClick = { dispatch(Action.Compose(ComposeAction.CardRow(key))) },
        label = { Text(label) },
        colors = if (overridden) AssistChipDefaults.assistChipColors(containerColor = MaterialTheme.colorScheme.secondaryContainer) else AssistChipDefaults.assistChipColors(),
        modifier = Modifier
            .testTag(Ids.CARD_ROW)
            .semantics { if (overridden) stateDescription = "Changed for this note"; contentDescription = "$label. Change" },
    )
}

/** The gear's menu: one row per setting with its current value, then Reset and Edit defaults. */
@Composable
private fun OptionsMenu(ui: UiView, view: ComposeView, change: ChangeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    DropdownMenu(expanded = view.cardOpen, onDismissRequest = { input(ViewInput.CardOpen(false)) }) {
        @Composable fun row(title: String, value: String, overridden: Boolean, key: String, muted: Boolean = false) {
            DropdownMenuItem(
                text = {
                    Column {
                        Text(title + if (overridden) " · changed" else "")
                        Text(
                            value, style = MaterialTheme.typography.bodySmall,
                            color = if (muted) MaterialTheme.colorScheme.outline else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                },
                onClick = { dispatch(Action.Compose(ComposeAction.CardRow(key))) },
                modifier = Modifier.heightIn(min = 56.dp).testTag(Ids.CARD_ROW),
            )
        }
        if (!ui.watchOnly) row("New notes", view.cardVisibilityValue, view.ovVisibility, "visibility")
        row("Fee", view.cardFeeValue, view.ovFee, "fee")
        if (ui.directed) row("Gift to recipients", view.pillGift, view.ovGift, "gift")
        if (!ui.fundExternal) row("Pay from", view.pillPayfrom, view.ovPayfrom, "payfrom")
        row("Change", ui.changeDestLabel, view.ovChange, "change")
        if (!ui.watchOnly && ui.payFrom == "notebook") row("Passphrase", view.cardPassphraseValue, view.ovPassphrase, "passphrase")
        if (ui.directed && view.pillQuantumTappable) row("Quantum encryption", view.cardQuantumValue, view.ovQuantum, "quantum", view.cardQuantumMuted)
        HorizontalDivider()
        if (view.hasOverrides) {
            DropdownMenuItem(
                text = { Text("Reset this note to defaults") },
                onClick = { dispatch(Action.Compose(ComposeAction.ComposeResetOverrides)) },
                modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.COMPOSE_RESET),
            )
        }
        DropdownMenuItem(
            text = { Text("Edit writing defaults…") },
            onClick = { dispatch(Action.Compose(ComposeAction.ComposeEditDefaults)) },
            modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.COMPOSE_EDIT_DEFAULTS),
        )
    }
}

/** One line, "Costs about N sats", that opens the breakdown (the UX plan's decision 10). */
@Composable
private fun CostSection(ui: UiView, view: ComposeView) {
    var open by rememberSaveable { mutableStateOf(false) }
    val structured = view.costSize.isNotEmpty() || view.costFee.isNotEmpty()
    if (structured) {
        val headline = if (ui.costTotal.isNotEmpty()) "Costs about ${ui.costTotal.removePrefix("~")}" else "Costs about ${view.costFee.removePrefix("~")}"
        Card(Modifier.fillMaxWidth(), colors = CardDefaults.outlinedCardColors()) {
            Column {
                ListItem(
                    headlineContent = { Text(headline) },
                    trailingContent = { Icon(if (open) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown, contentDescription = if (open) "Hide the breakdown" else "Show the breakdown") },
                    modifier = Modifier.heightIn(min = 56.dp).clickable { open = !open },
                )
                if (open) {
                    Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (view.costSize.isNotEmpty()) CostRow("Size", view.costSize)
                        if (view.costFee.isNotEmpty()) CostRow("Fee", view.costFee)
                        if (view.costGift.isNotEmpty()) CostRow("To recipients", view.costGift)
                        if (view.costDust.isNotEmpty()) CostRow("Kept in your notebook", view.costDust)
                        if (ui.costFold.isNotEmpty()) CostRow("Too small to return, added to the fee", ui.costFold)
                        if (ui.costTotal.isNotEmpty()) CostRow("Total", ui.costTotal)
                    }
                }
            }
        }
    } else if (view.costLine.isNotEmpty()) {
        val bad = view.costLine.contains("too large", ignoreCase = true)
        Text(
            view.costLine, style = MaterialTheme.typography.bodyMedium,
            color = if (bad) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun CostRow(label: String, value: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, style = MaterialTheme.typography.bodyMedium)
    }
}

/**
 * What stops the note from being reviewed, in words, with the way out: not enough funds, a gift below the
 * dust limit, a coin mix that links wallets. The shell's own refusals reach the user through [StatusLine].
 */
@Composable
private fun Problems(ui: UiView, view: ComposeView, hasText: Boolean, dispatch: (Action) -> Unit) {
    if (!ui.fundExternal && !ui.spendEnough && hasText) {
        Problem(
            "Not enough funds for this note",
            "Publishing costs a small network fee, and the selected coins do not cover it. Add funds to this notebook, or choose other coins.",
            action = "Choose coins" to { dispatch(Action.Compose(ComposeAction.CardRow("payfrom"))) },
        )
    }
    if (ui.directed && !view.giftValid) {
        Problem(
            "The gift is too small",
            view.giftError.ifEmpty { "A gift under $DUST_SATS sats would be rejected by the network." } + " Open Gift and enter $DUST_SATS or more.",
            action = "Fix the gift" to { dispatch(Action.Compose(ComposeAction.CardRow("gift"))) },
        )
    }
    if (ui.mixedLinkageHint) {
        Problem("This note spends coins from more than one wallet", "Their addresses become publicly linked on-chain.", action = null)
    }
}

@Composable
private fun Problem(title: String, detail: String, action: Pair<String, () -> Unit>?) {
    Card(Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
        Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Icon(Icons.Filled.Warning, contentDescription = null, tint = MaterialTheme.colorScheme.onErrorContainer)
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(title, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onErrorContainer)
                Text(detail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onErrorContainer)
                if (action != null) {
                    TextButton(onClick = action.second, modifier = Modifier.heightIn(min = 48.dp)) { Text(action.first) }
                }
            }
        }
    }
}

/** The pinned primary action. */
@Composable
private fun ReviewBar(ui: UiView, view: ComposeView, hasText: Boolean, dispatch: (Action) -> Unit) {
    val enabled = composeReviewEnabled(ui, view)
    // The reason the button is off (or the shell's refusal) sits next to it: in the page, at large font sizes it
    // was below the fold, and the user saw a dead button with no reason. The full card stays in the page.
    val reason = when {
        ui.status.isNotEmpty() -> ui.status
        !ui.fundExternal && !ui.spendEnough && hasText -> "Not enough funds for this note. See below."
        ui.directed && !view.giftValid -> "The gift is too small. See below."
        else -> ""
    }
    Surface(tonalElevation = 3.dp, modifier = Modifier.fillMaxWidth().imePadding()) {
      Column {
        // Only the shell's own status carries the STATUS tag (flows read it); the local reason is plain text.
        if (ui.status.isNotEmpty()) StatusLine(ui.status, Modifier.padding(start = 16.dp, end = 16.dp, top = 12.dp))
        else if (reason.isNotEmpty()) Text(
            reason, Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 12.dp),
            style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error,
        )
        Button(
            onClick = { if (enabled) dispatch(composeReviewAction(ui)) },
            enabled = enabled,
            modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 12.dp).heightIn(min = 56.dp).testTag(composeReviewTag(ui)),
            contentPadding = PaddingValues(horizontal = 24.dp, vertical = 12.dp),
        ) {
            if (view.composeSending) {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = ButtonDefaults.buttonColors().contentColor)
                Text(composeReviewLabel(ui, view), Modifier.padding(start = 12.dp))
            } else {
                Text(composeReviewLabel(ui, view))
            }
        }
      }
    }
}

// ---- the per-note sheets ---------------------------------------------------------------------------

private val SHEET_TITLES = mapOf(
    "visibility" to "New note", "fee" to "Fee", "gift" to "Gift to recipients", "payfrom" to "Pay from",
    "change" to "Change", "passphrase" to "Passphrase", "quantum" to "Quantum encryption",
)

/** Which sheets offer "Make this my default": every one that has a Settings default. */
private fun hasDefault(kind: String, view: ComposeView): Boolean = when (kind) {
    "visibility", "fee", "gift", "payfrom", "quantum" -> true
    "passphrase" -> view.pqPassphraseEnabled
    else -> false
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun OverrideSheet(ui: UiView, view: ComposeView, change: ChangeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val kind = view.sheetKind
    val overlay = LocalOverlaySecurity.current
    // The passphrase sheet holds a secret; every other sheet sits over the compose screen, which is capture-proof for a private note.
    val secure = overlay.windowsBound && (kind == "passphrase" || overlay.overSecureScreen)
    ModalBottomSheet(
        onDismissRequest = { input(ViewInput.SheetKind("")) },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        properties = ModalBottomSheetProperties(
            securePolicy = if (secure) androidx.compose.ui.window.SecureFlagPolicy.SecureOn else androidx.compose.ui.window.SecureFlagPolicy.Inherit,
        ),
    ) {
        if (kind == "passphrase") ExcludeFromAutofill()
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp).padding(bottom = 16.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(SHEET_TITLES[kind] ?: "", style = MaterialTheme.typography.titleLarge)
            when (kind) {
                "visibility" -> VisibilitySheet(ui, view, dispatch)
                "fee" -> FeeSheet(view, dispatch, input)
                "gift" -> GiftSheet(view, dispatch, input)
                "payfrom" -> PayFromSheet(ui, dispatch, input)
                "change" -> ChangeSheet(ui, change, dispatch, input)
                "passphrase" -> PassphraseSheet(view, dispatch, input)
                "quantum" -> QuantumSheet(view, dispatch)
            }
            if (hasDefault(kind, view)) {
                val label = if (kind == "passphrase") "Make this cost my default" else "Make this my default"
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 48.dp)
                        .selectable(selected = view.promoteDefault, role = Role.Checkbox, onClick = { input(ViewInput.PromoteDefault(!view.promoteDefault)) }),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    Checkbox(checked = view.promoteDefault, onCheckedChange = null)
                    Text(label, Modifier.padding(start = 12.dp))
                }
            }
            Button(
                onClick = { dispatch(Action.Compose(ComposeAction.SheetDone)) },
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.SHEET_DONE),
            ) { Text("Done") }
        }
    }
}

@Composable
private fun ChoiceRowItem(title: String, caption: String?, selected: Boolean, tag: String, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = selected, role = Role.RadioButton, onClick = onClick).testTag(tag),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected = selected, onClick = null)
        Column(Modifier.padding(start = 16.dp)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            if (!caption.isNullOrEmpty()) Text(caption, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

@Composable
private fun VisibilitySheet(ui: UiView, view: ComposeView, dispatch: (Action) -> Unit) {
    Column(Modifier.selectableGroup()) {
        if (!ui.watchOnly) {
            ChoiceRowItem("Private", "Encrypted on-chain: only your key and a directed recipient can read it.", view.composePrivate, Ids.SET_VISIBILITY) {
                dispatch(Action.Compose(ComposeAction.SetComposeVisibility(true)))
            }
        }
        ChoiceRowItem("Public", "World-readable, forever.", !view.composePrivate, Ids.SET_VISIBILITY) {
            dispatch(Action.Compose(ComposeAction.SetComposeVisibility(false)))
        }
    }
}

private val FEE_TIERS = listOf("economy", "normal", "fast", "custom")

@Composable
private fun FeeSheet(view: ComposeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    @OptIn(ExperimentalLayoutApi::class)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        FEE_TIERS.forEachIndexed { i, name ->
            FilterChip(
                selected = view.feeTier == i, onClick = { dispatch(Action.Compose(ComposeAction.SetFeeTier(i))) },
                label = { Text(name) }, modifier = Modifier.testTag(Ids.SET_FEE_TIER),
            )
        }
    }
    val rate = rememberShellField(view.rateText, ViewSection.COMPOSE) { input(ViewInput.RateText(it)) }
    var focused by remember { mutableStateOf(false) }
    val bad = rate.text.toDoubleOrNull().let { it == null || it <= 0.0 }
    ShellTextField(
        rate,
        Modifier.testTag(Ids.SET_FEE_RATE).onFocusChanged { f ->
            if (focused && !f.isFocused && !bad) dispatch(Action.Compose(ComposeAction.SetFeeRate(rate.text)))
            focused = f.isFocused
        },
        label = "Fee rate (sat/vB)", singleLine = true, isError = bad,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { if (!bad) dispatch(Action.Compose(ComposeAction.SetFeeRate(rate.text))) }),
        supportingText = { Text(if (bad) "Enter a fee rate above 0. A note below the network's minimum is refused." else "Higher rates are confirmed sooner.") },
    )
}

@Composable
private fun GiftSheet(view: ComposeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    Text(
        "Sats sent to each recipient along with your note. The minimum is $DUST_SATS; the network rejects anything less.",
        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    val gift = rememberShellField(view.giftSats, ViewSection.COMPOSE) { input(ViewInput.GiftSats(it)) }
    var focused by remember { mutableStateOf(false) }
    ShellTextField(
        gift,
        Modifier.testTag(Ids.SET_GIFT).onFocusChanged { f ->
            if (focused && !f.isFocused) dispatch(Action.Compose(ComposeAction.SetComposeGift(gift.text)))
            focused = f.isFocused
        },
        label = "Gift (sats)", singleLine = true, isError = view.giftError.isNotEmpty(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { dispatch(Action.Compose(ComposeAction.SetComposeGift(gift.text))) }),
        supportingText = view.giftError.takeIf { it.isNotEmpty() }?.let { e -> { Text("$e. Enter $DUST_SATS or more.") } },
    )
}

@Composable
private fun PayFromSheet(ui: UiView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    Column(Modifier.selectableGroup()) {
        ChoiceRowItem("Notebook", ui.payFromBalance.takeIf { ui.payFrom == "notebook" }, ui.payFrom == "notebook", Ids.SET_PAY_FROM) {
            dispatch(Action.Ui(UiAction.SetPayFrom("notebook")))
        }
        if (ui.spendingCapable) {
            ChoiceRowItem("Spending wallet", ui.spendingBalanceLine.takeIf { it.isNotEmpty() }, ui.payFrom == "spending", Ids.SET_PAY_FROM) {
                dispatch(Action.Ui(UiAction.SetPayFrom("spending")))
            }
        }
    }
    TextButton(
        onClick = { input(ViewInput.SheetKind("")); dispatch(Action.Compose(ComposeAction.OpenFundingScreen)) },
        modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OPEN_FUNDING_SCREEN),
    ) { Text("Manage coins and sources…") }
}

@Composable
private fun ChangeSheet(ui: UiView, change: ChangeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    Column(Modifier.selectableGroup()) {
        if (ui.spendingCapable && ui.spendingEnabled) {
            ChoiceRowItem("Spending wallet · fresh change", null, ui.changeChoice == "spending", Ids.CHANGE_PICK) {
                dispatch(Action.Change(ChangeAction.ChangePick("spending")))
            }
        }
        ChoiceRowItem("Notebook", null, ui.changeChoice == "notebook", Ids.CHANGE_PICK) { dispatch(Action.Change(ChangeAction.ChangePick("notebook"))) }
        ChoiceRowItem("Custom address…", null, ui.changeChoice == "custom", Ids.CHANGE_PICK) { dispatch(Action.Change(ChangeAction.ChangePick("custom"))) }
    }
    if (ui.changeChoice == "custom") ChangeAddressField(ui, change, dispatch, input)
    Text("Now: ${ui.changeDestLabel}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    if (ui.fundingWallets.isNotEmpty()) {
        TextButton(
            onClick = { input(ViewInput.SheetKind("")); dispatch(Action.Compose(ComposeAction.ChangeOpen)) },
            modifier = Modifier.heightIn(min = 48.dp),
        ) { Text("More options…") }
    }
}

/** The custom change address: edits go to the shell, which validates and says why in [ChangeView.changeError]. */
@Composable
fun ChangeAddressField(ui: UiView, change: ChangeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val address = rememberShellField(ui.changeAddress, ViewSection.UI) { t ->
        val n = input(ViewInput.ChangeAddress(t))
        dispatch(Action.Ui(UiAction.ComposeChanged))
        n
    }
    ShellTextField(
        address, Modifier.testTag(Ids.CHANGE_ADDRESS_FIELD), label = "Change address", singleLine = true,
        isError = change.changeError.isNotEmpty(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false, imeAction = ImeAction.Done),
        supportingText = {
            Text(change.changeError.ifEmpty { "Leaves this wallet: the coin will not be tracked here." })
        },
    )
}

@Composable
private fun PassphraseSheet(view: ComposeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val on = view.pqPassphraseEnabled
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = on, role = Role.Switch, onClick = { dispatch(Action.Compose(ComposeAction.SetPassphraseEnabled(!on))) })
            .testTag(Ids.SET_PASSPHRASE_ENABLED),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Ask for a passphrase", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        Switch(checked = on, onCheckedChange = null)
    }
    if (!on) {
        Text(
            "Adds a second lock: the recipient needs the passphrase as well as their key.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        return
    }
    // A secret: masked with show or hide, held in `remember` only, sent as a RedactedSecret, never offered to autofill.
    val pass = rememberShellField(view.pqPassphraseText.reveal(), ViewSection.COMPOSE) { t ->
        val n = input(ViewInput.PqPassphraseText(RedactedSecret(t)))
        dispatch(Action.Compose(ComposeAction.PqPassphraseChanged(RedactedSecret(t))))
        n
    }
    var show by remember { mutableStateOf(false) }
    ShellTextField(
        pass, Modifier.testTag(Ids.COMPOSE_PASSPHRASE), label = "Passphrase", singleLine = true, sensitiveClipboard = true,
        visualTransformation = if (show) VisualTransformation.None else PasswordVisualTransformation(),
        keyboardOptions = secretKeyboard(ImeAction.Done),
        trailingIcon = {
            IconButton(onClick = { show = !show }, modifier = Modifier.heightIn(min = 48.dp)) {
                Icon(if (show) com.byteapps.graffito.ui.VisibilityOffIcon else com.byteapps.graffito.ui.VisibilityIcon, contentDescription = if (show) "Hide passphrase" else "Show passphrase")
            }
        },
    )
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        OutlinedButton(
            onClick = { dispatch(Action.Compose(ComposeAction.PqGeneratePassphrase)) },
            modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.GENERATE_PASSPHRASE),
        ) { Text("Generate") }
        OutlinedButton(
            onClick = { dispatch(Action.Compose(ComposeAction.PqPassphraseCopy)) },
            enabled = pass.text.isNotEmpty(),
            modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.COPY_PASSPHRASE),
        ) { Text("Copy") }
    }
    if (view.pqPassphraseStrengthLine.isNotEmpty()) {
        Text(
            view.pqPassphraseStrengthLine, style = MaterialTheme.typography.bodyMedium,
            color = when {
                view.pqPassphraseVerified -> MaterialTheme.colorScheme.primary
                view.pqPassphraseWeak -> MaterialTheme.colorScheme.error
                else -> MaterialTheme.colorScheme.onSurfaceVariant
            },
        )
    }
    Text(
        "Graffito never stores this passphrase. Share it with the recipient another way and keep a copy: without it nobody, including you, can read the note.",
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error,
    )
    Text("Unlock cost", style = MaterialTheme.typography.labelLarge)
    @OptIn(ExperimentalLayoutApi::class)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        for ((id, label) in listOf("standard" to "Standard", "strong" to "Strong", "maximum" to "Maximum")) {
            FilterChip(
                selected = view.pqPwCost == id, onClick = { dispatch(Action.Compose(ComposeAction.PqPwCostChanged(id))) },
                label = { Text(label) }, modifier = Modifier.testTag(Ids.SET_PW_COST),
            )
        }
    }
    if (view.pqPwCostCaption.isNotEmpty()) Text(view.pqPwCostCaption, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun QuantumSheet(view: ComposeView, dispatch: (Action) -> Unit) {
    val on = view.pqMlkemEnabled
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = on, enabled = view.pqMlkemAvailable, role = Role.Switch, onClick = { dispatch(Action.Compose(ComposeAction.PqMlkemToggled(!on))) })
            .testTag(Ids.SET_MLKEM),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Quantum encryption (ML-KEM)", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        Switch(checked = on, onCheckedChange = null, enabled = view.pqMlkemAvailable)
    }
    if (view.pqMlkemCaption.isNotEmpty()) {
        Text(
            view.pqMlkemCaption, style = MaterialTheme.typography.bodyMedium,
            color = if (view.pqMlkemAvailable) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.error,
        )
    }
    if (view.pqSecurityLabel.isNotEmpty()) Text(view.pqSecurityLabel, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** "Note too large" (Modal.OVERSIZE): the shell's reason, and when it can be fixed, the switch that does it. */
@Composable
fun OversizeDialog(modals: uniffi.graffito_shell.ModalsView, onSwitch: () -> Unit, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.testTag(Ids.MODAL_OVERSIZE),
        title = { Text("This note is too large") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(modals.oversizeMessage)
                Text(
                    if (modals.oversizeOfferBump) "Switch to the standard note size to publish it in fewer, larger pieces, or shorten the note."
                    else "Shorten the note and try again.",
                )
            }
        },
        confirmButton = {
            if (modals.oversizeOfferBump) {
                TextButton(onClick = onSwitch, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OVERSIZE_BUMP)) { Text("Switch to standard size") }
            } else {
                TextButton(onClick = onDismiss, modifier = Modifier.heightIn(min = 48.dp)) { Text("OK") }
            }
        },
        dismissButton = if (modals.oversizeOfferBump) { { TextButton(onClick = onDismiss, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel") } } } else null,
    )
}
