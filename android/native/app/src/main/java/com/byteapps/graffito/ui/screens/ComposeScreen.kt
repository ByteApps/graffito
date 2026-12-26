package com.byteapps.graffito.ui.screens

import androidx.compose.material3.FilledTonalButton
import com.byteapps.graffito.ui.successColor
import androidx.compose.material.icons.filled.CheckCircle
import com.byteapps.graffito.ui.MainButton
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.OutlinedCard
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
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
import com.byteapps.graffito.ui.TuneIcon
import com.byteapps.graffito.ui.rememberShellField
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.QuantumKeyState
import uniffi.graffito_shell.SettingsAction
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ChangeAction
import uniffi.graffito_shell.ChangeView
import uniffi.graffito_shell.ComposeAction
import uniffi.graffito_shell.ComposeView
import uniffi.graffito_shell.ModalsAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

/** The smallest gift the network accepts (a dust output), as the shell's own refusal says. */
const val DUST_SATS = 330

/** Why there is a gift: under the Settings field and in the Gift sheet. */
const val GIFT_CAPTION = "Delivery takes at least $DUST_SATS sats per recipient."

/** Whether the Review button can be pressed: the same rule the Slint button uses, per way of paying. */
fun composeReviewEnabled(ui: UiView, view: ComposeView, hasText: Boolean = true): Boolean {
    val ready = ui.spendEnough && view.giftValid && !composeOversize(view)
    return when {
        view.composeSending -> false
        !hasText -> false // nothing to review: the bar says "Write a note first."
        ui.fundExternal -> if (ui.fundingReady) ready else true // not ready: the button opens the funding wallets
        else -> ready && !ui.walletScanBusy && !ui.feesPending
    }
}

/** The shell reports a note over the size ceiling as the cost line "... too large to broadcast" (and clears the cost card). */
fun composeOversize(view: ComposeView): Boolean = view.costLine.contains("too large", ignoreCase = true)

/** An external wallet is set, but its chosen coins or its change stop Review: the bar says why. */
private fun externalStopsReview(ui: UiView): Boolean = ui.fundExternal && ui.fundingReady && !ui.spendEnough

/** A mix of wallets is too small and the shell has a line that says so: the bar shows it instead of the generic reason. */
private fun mixFallsShort(ui: UiView, view: ComposeView): Boolean =
    !view.coinsRefused && !ui.fundExternal && !ui.spendEnough && ui.mixedLinkageHint && view.costLine.isNotEmpty()

/** `copy::ONE_EXTERNAL_WALLET` and `copy::EXTERNAL_COINS_ONLY`: the cost lines that say why coins are refused. */
internal const val ONE_EXTERNAL_WALLET = "Only one external wallet can pay for a note. Choose coins from only one of them."
internal const val EXTERNAL_COINS_ONLY = "Coins outside the external wallet are chosen too. To sign with that wallet, choose only its coins in Pay from."

/**
 * Said while the coins are refused and the shell's cost line is empty or about something else (a fee estimate, no coin
 * of the active wallet). It also holds for a change coin alone in a watch-only notebook: "change" is its mark in Pay from.
 */
internal const val COINS_REFUSED = "These coins can't pay for a note. Choose coins from one wallet only, and none marked “change”."

/** Why the chosen coins cannot pay, or null: Pay from gives the same reason as the bar here. Never null while they are refused. */
internal fun whyCoinsCannotPay(ui: UiView, view: ComposeView): String? = when {
    view.coinsRefused -> view.costLine.takeIf { it == ONE_EXTERNAL_WALLET || it == EXTERNAL_COINS_ONLY } ?: COINS_REFUSED
    else -> view.costLine.takeIf { it.isNotEmpty() && !composeOversize(view) && (mixFallsShort(ui, view) || externalStopsReview(ui)) }
}

/** What the Review button says (UX plan: "Review"; watch-only and external signing continue to "Sign on another device"). */
fun composeReviewLabel(ui: UiView, view: ComposeView): String = when {
    view.composeSending -> if (ui.composeStage == "broadcasting") "Publishing…" else "Signing…"
    ui.fundExternal -> if (ui.fundingReady) "Sign on another device" else "Choose an external wallet first"
    ui.walletScanBusy -> "Syncing…"
    ui.feesPending -> "Loading fee rates…"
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
 * Write a note: To, the note, one cost line, and ONE Options row that opens a sheet (one row per setting, reset,
 * edit defaults), with a pinned Review button. Policy lives in Settings; whatever is changed here dies with the
 * note (the shell resets it). Back asks before it throws a draft away.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ComposeScreen(
    ui: UiView,
    view: ComposeView,
    change: ChangeView,
    dispatch: (Action) -> Unit,
    input: (ViewInput) -> Long,
    /** Opens Pay from with its last section, Change, in view. */
    onOpenChange: () -> Unit,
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
    // The options sheet and a per-setting sheet are windows of their own and take back themselves.
    BackHandler(enabled = view.sheetKind.isEmpty() && !view.cardOpen) { requestBack() }

    ScreenScaffold(
        Route.COMPOSE, "New note", requestBack, compact = true,
        bottomBar = { ReviewBar(ui, view, change, text.text.isNotBlank(), dispatch) },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(horizontal = screenMargin(), vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            ToSection(ui, view, dispatch)
            NoteField(text, view.composePrivate)
            if (ui.watchOnly) {
                Text(
                    "This notebook can't sign here. You can write public notes and sign them on your other device.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            CostSection(ui, view, change, text.text.isNotBlank())
            OptionsRow(ui, view, dispatch)
            Problems(ui, view)
            // A watch-only notebook builds public notes only, whatever the (private) draft flag says.
            val publicNote = ui.watchOnly || !view.composePrivate
            Text(
                if (publicNote) "Public notes are world-readable, forever."
                else if (!ui.directed) "Encrypted forever on-chain: only you can read it."
                else "Encrypted forever on-chain: only your key and the recipient can read it.",
                style = MaterialTheme.typography.bodySmall,
                color = if (publicNote) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }

    if (view.cardOpen && view.sheetKind.isEmpty()) OptionsSheet(ui, view, change, dispatch, input)
    if (view.sheetKind.isNotEmpty()) OverrideSheet(ui, view, change, dispatch, input, onOpenChange)
    if (askDiscard) {
        AlertDialog(
            onDismissRequest = { askDiscard = false },
            title = { Text("Discard this note?") },
            text = { Text("What you have written will be lost.") },
            confirmButton = {
                TextButton(
                    onClick = { askDiscard = false; onBack() },
                    modifier = Modifier.heightIn(min = 48.dp),
                    colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error),
                ) { Text("Discard") }
            },
            dismissButton = { TextButton(onClick = { askDiscard = false }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Keep writing") } },
        )
    }
}

@Composable
private fun ToSection(ui: UiView, view: ComposeView, dispatch: (Action) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
        Text("To", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
        // The first recipient is the one picked on the previous screen ("My notebook" for a note to yourself).
        OutlinedCard(Modifier.fillMaxWidth().testTag(Ids.COMPOSE_RECIPIENT)) {
            Text(
                ui.toLabel.ifEmpty { "My notebook" }, Modifier.padding(horizontal = 16.dp, vertical = 14.dp),
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        for (chip in view.toChips) {
            OutlinedCard(Modifier.fillMaxWidth()) {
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

private val FEE_NAMES = listOf("Economy", "Normal", "Fast", "Custom")

/** The shell's quantum pill/row wording ("Quantum off", "Quantum protection 768+1024", "No quantum key") as On/Off. */
private fun quantumWords(s: String): String = when {
    s == "None" -> "Off" // the row's value when the layer is turned off
    s.contains("no quantum key", ignoreCase = true) -> "No quantum key"
    s.contains("off", ignoreCase = true) -> "Off"
    s.startsWith("Quantum protection", ignoreCase = true) || s.startsWith("on", ignoreCase = true) -> "On"
    else -> cap(s)
}

private fun cap(s: String): String = s.replaceFirstChar { it.uppercase() }

/** The fee row's value without the rate ("normal · 2 sat/vB · ~360 sats" reads "Normal · ~360 sats"); the rate lives in the Fee sheet. */
private fun feeValue(s: String): String = cap(s.split(" · ").filterNot { it.contains("sat/vB") }.joinToString(" · "))

/** Where the leftover goes, after "Leftover: ". */
private fun leftoverPlace(ui: UiView, change: ChangeView): String {
    val choice = effectiveChangeChoice(ui, change)
    if (choice == "notebook") return "back to your notebook"
    return ui.fundingWallets.firstOrNull { choice == "wallet:${it.id}" }?.let { "back to ${it.label}" } ?: ui.changeDestLabel
}

// Whoever pays: the shell refuses a layer the payer cannot carry, so its row must be there to turn it off.
private fun passphraseOffered(ui: UiView, view: ComposeView) = !ui.watchOnly && view.composePrivate
// A note to myself has the choice unless the shell knows there is no quantum key.
private fun quantumOffered(ui: UiView, view: ComposeView) =
    view.pillQuantumTappable && (ui.directed || view.pqKeyState != QuantumKeyState.NONE)

/** The layer's value for this note. For a note to myself the key's state decides; the shell's words are shown as they are. */
private fun quantumValue(ui: UiView, view: ComposeView, shellText: String): String = when {
    ui.directed -> quantumWords(shellText)
    !view.pqMlkemEnabled -> "Off"
    view.pqKeyState == QuantumKeyState.READY || view.pqKeyState == QuantumKeyState.SAVED -> "On"
    else -> shellText
}

/** The value says that the saved key can't be opened, so it is shown as an error. */
private fun quantumKeyLost(view: ComposeView) = view.pqKeyState == QuantumKeyState.LOST && view.pqMlkemEnabled

// The shell's Ready caption is this sentence; its Saved caption is not, so it is said here for a saved key.

private fun anyOverride(view: ComposeView) =
    view.hasOverrides || view.ovVisibility || view.ovFee || view.ovGift || view.ovPayfrom || view.ovChange || view.ovPassphrase || view.ovQuantum

/** "Private · Normal fee · Quantum off": this note's settings in words, from the shell's own strings. */
private fun optionsSummary(ui: UiView, view: ComposeView, error: Color): AnnotatedString {
    val parts = ArrayList<String>()
    parts += if (ui.watchOnly) "Public" else view.cardVisibilityValue.ifEmpty { if (view.composePrivate) "Private" else "Public" }
    parts += (FEE_NAMES.getOrElse(view.feeTier) { "Normal" }) + " fee"
    if (ui.directed && view.giftSats.isNotEmpty()) parts += "Gift ${view.giftSats} sats"
    if (passphraseOffered(ui, view) && view.pqPassphraseEnabled) parts += "Passphrase"
    var problem = ""
    if (quantumOffered(ui, view)) {
        val q = quantumValue(ui, view, view.pillQuantum)
        val part = if (q == "On" || q == "Off") "Quantum protection ${q.lowercase()}" else q
        parts += part
        if (quantumKeyLost(view)) problem = part
    }
    val summary = parts.joinToString(" · ")
    return buildAnnotatedString {
        append(summary)
        if (problem.isNotEmpty()) addStyle(SpanStyle(color = error), summary.length - problem.length, summary.length)
    }
}

/** The one Options row: what this note's settings are, and a way to change them. A dot says one differs from the defaults. */
@Composable
private fun OptionsRow(ui: UiView, view: ComposeView, dispatch: (Action) -> Unit) {
    val changed = anyOverride(view)
    OutlinedCard(Modifier.fillMaxWidth()) {
        ListItem(
            leadingContent = {
                if (changed) BadgedBox(badge = { Badge() }) { Icon(TuneIcon, contentDescription = null) } else Icon(TuneIcon, contentDescription = null)
            },
            headlineContent = { Text("Options") },
            supportingContent = { Text(optionsSummary(ui, view, MaterialTheme.colorScheme.error)) },
            trailingContent = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null) },
            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
            modifier = Modifier
                .heightIn(min = 56.dp)
                .clickable(role = Role.Button) { dispatch(Action.Compose(ComposeAction.CardToggle)) }
                .testTag(Ids.CARD_TOGGLE)
                .semantics { if (changed) stateDescription = "Changed for this note" },
        )
    }
}

private fun changedNote(overridden: Boolean) = if (overridden) " · changed for this note" else ""

/** The options sheet: one row per setting with its current value (each opens that setting's sheet), then Reset and Edit defaults. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun OptionsSheet(ui: UiView, view: ComposeView, change: ChangeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val overlay = LocalOverlaySecurity.current
    ModalBottomSheet(
        onDismissRequest = { input(ViewInput.CardOpen(false)) },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        properties = ModalBottomSheetProperties(securePolicy = overlay.policy()),
    ) {
        // The rows scroll; the two actions stay pinned under them, so at large font sizes they are never pushed
        // below the sheet's edge.
        Column(Modifier.fillMaxWidth().padding(bottom = 16.dp)) {
        Column(Modifier.fillMaxWidth().weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            Text("Options for this note", Modifier.padding(horizontal = 16.dp, vertical = 8.dp), style = MaterialTheme.typography.titleLarge)
            @Composable fun row(title: String, value: String, overridden: Boolean, key: String, muted: Boolean = false, error: Boolean = false, open: (() -> Unit)? = null) {
                ListItem(
                    headlineContent = { Text(title) },
                    supportingContent = {
                        Text(
                            value + changedNote(overridden),
                            color = when {
                                error -> MaterialTheme.colorScheme.error
                                muted -> MaterialTheme.colorScheme.outline
                                else -> MaterialTheme.colorScheme.onSurfaceVariant
                            },
                        )
                    },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.heightIn(min = 56.dp).clickable(role = Role.Button) { if (open != null) open() else dispatch(Action.Compose(ComposeAction.CardRow(key))) }.testTag(Ids.CARD_ROW),
                )
            }
            if (!ui.watchOnly) row("Visibility", view.cardVisibilityValue, view.ovVisibility, "visibility")
            row("Fee", feeValue(view.cardFeeValue), view.ovFee, "fee")
            if (ui.directed) row("Gift", view.pillGift.removePrefix("Gift ").let { if (it.isNotEmpty() && it.all(Char::isDigit)) "$it sats" else it }, view.ovGift, "gift")
            // One row for who pays and where the leftover goes. An external wallet has no choice of payer in the sheet,
            // so its row opens the coins themselves.
            // Each line says for itself whether it was changed for this note.
            val payer = if (ui.fundExternal) view.payfromSourceLabel.ifEmpty { view.payFromLabel } else view.pillPayfrom
            row(
                "Pay from", payer + changedNote(view.ovPayfrom) + "\nLeftover: " + leftoverPlace(ui, change) + changedNote(view.ovChange),
                false, "payfrom",
                open = if (ui.fundExternal) ({ input(ViewInput.CardOpen(false)); dispatch(Action.Compose(ComposeAction.OpenFundingScreen)) }) else null,
            )
            if (passphraseOffered(ui, view)) row("Passphrase", view.cardPassphraseValue, view.ovPassphrase, "passphrase")
            if (quantumOffered(ui, view)) {
                row(
                    "Quantum protection", quantumValue(ui, view, view.cardQuantumValue), view.ovQuantum, "quantum",
                    muted = ui.directed && view.cardQuantumMuted, error = quantumKeyLost(view),
                )
            }
        }
            HorizontalDivider(Modifier.padding(vertical = 8.dp))
            if (view.hasOverrides) {
                TextButton(
                    onClick = { dispatch(Action.Compose(ComposeAction.ComposeResetOverrides)) },
                    modifier = Modifier.padding(horizontal = 8.dp).heightIn(min = 48.dp).testTag(Ids.COMPOSE_RESET),
                ) { Text("Reset to defaults") }
            }
            TextButton(
                onClick = { dispatch(Action.Compose(ComposeAction.ComposeEditDefaults)) },
                modifier = Modifier.padding(horizontal = 8.dp).heightIn(min = 48.dp).testTag(Ids.COMPOSE_EDIT_DEFAULTS),
            ) { Text("Edit writing defaults…") }
        }
    }
}

/** One line, "Costs about N sats", that opens the breakdown (the UX plan's decision 10). */
@Composable
private fun CostSection(ui: UiView, view: ComposeView, change: ChangeView, hasText: Boolean) {
    var open by rememberSaveable { mutableStateOf(false) }
    val structured = view.costSize.isNotEmpty() || view.costFee.isNotEmpty()
    if (structured) {
        // What leaves the wallet: the fee plus any gift (the shell's own total), else the fee (with folded dust).
        val withGift = view.giftRecipientCount > 0 && view.costTotalWithGift.isNotEmpty()
        val total = if (withGift) view.costTotalWithGift else ui.costTotal
        val headline = "Costs about " + (if (withGift) view.costTotalWithGift else ui.costTotal.ifEmpty { view.costFee }).removePrefix("~")
        OutlinedCard(Modifier.fillMaxWidth()) {
            Column {
                ListItem(
                    headlineContent = { Text(headline) },
                    trailingContent = { Icon(if (open) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown, contentDescription = if (open) "Hide the breakdown" else "Show the breakdown") },
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    modifier = Modifier.heightIn(min = 56.dp).clickable { open = !open },
                )
                if (open) {
                    Column(Modifier.padding(start = 16.dp, end = 16.dp, bottom = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (view.costSize.isNotEmpty()) CostRow("Size", view.costSize)
                        // Money that leaves the wallet carries a minus; what comes back to the notebook has no sign.
                        if (view.costFee.isNotEmpty()) CostRow("Network fee", leaving(view.costFee))
                        if (ui.costFold.isNotEmpty()) CostRow("Too small to return, added to the fee", leaving(ui.costFold))
                        if (view.costGift.isNotEmpty()) CostRow(if (view.giftRecipientCount > 1) "Gifts to recipients" else "Gift to recipient", leaving(view.costGift))
                        if (view.costDust.isNotEmpty()) CostRow("Stays in your notebook", view.costDust.removePrefix("+"))
                        if (total.isNotEmpty()) CostRow("Total leaving your wallet", total)
                    }
                }
            }
        }
    } else if (view.costLine.isNotEmpty() && !composeOversize(view) &&
        !((externalStopsReview(ui) || (hasText && (view.coinsRefused || mixFallsShort(ui, view)))) && liveStatus(ui, change).isEmpty() && change.changeError.isEmpty())
    ) {
        // What stops Review (an oversize note, an external wallet's coins, a mix that cannot pay) is said in the bottom
        // bar, next to the button. While the bar speaks of something else, a status or the change, the line is here.
        Text(view.costLine, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** "+330 sats" / "~360 sats (~$0.26)" as money that leaves: "−330 sats" / "−360 sats (~$0.26)". */
private fun leaving(s: String): String = "−" + s.removePrefix("+").removePrefix("~")

@Composable
private fun CostRow(label: String, value: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(label, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, style = MaterialTheme.typography.bodyMedium)
    }
}

/**
 * Page-level warnings: a coin mix that links wallets. What stops Review (funds, gift, size) is in the bar. The shell's own refusals reach the user through [StatusLine].
 */
@Composable
private fun Problems(ui: UiView, view: ComposeView) {
    // Not enough funds and a too-small gift are reasons for the bottom bar (with their action), not page cards.
    // Not while these coins are refused: the bar says so, and the two would contradict. More coins can fix a shortfall.
    if (ui.mixedLinkageHint && !view.coinsRefused) {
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

/** A way out offered beside the reason in the bar. [strong]: a tonal button, so that it is seen beside a Review that is on. */
private class BarAction(val label: String, val tag: String?, val strong: Boolean = false, val onClick: () -> Unit)

/**
 * The pinned primary action, with the reason it is off (and the way out) next to it. A refused change does not turn it
 * off, but Sign would refuse the note: the bar says so before the tap, whoever pays, and ahead of any other reason.
 */
@Composable
private fun ReviewBar(ui: UiView, view: ComposeView, change: ChangeView, hasText: Boolean, dispatch: (Action) -> Unit) {
    val enabled = composeReviewEnabled(ui, view, hasText)
    // The reason the button is off (or the shell's refusal) sits next to it: in the page, at large font sizes it
    // was below the fold, and the user saw a dead button with no reason. The full card stays in the page.
    val chooseCoins = BarAction("Choose coins", null) { dispatch(Action.Compose(ComposeAction.CardRow("payfrom"))) }
    val addFunds = BarAction("Add funds", Ids.COMPOSE_ADD_FUNDS) { dispatch(Action.Compose(ComposeAction.AddFunds)) }
    val useLarger = BarAction("Use larger pieces", Ids.COMPOSE_LARGER_PIECES) { dispatch(Action.Modals(ModalsAction.OversizeBump)) }
    // The Options sheet has no Pay from choice for an external wallet, so this opens the coins themselves.
    val chooseWalletCoins = BarAction("Choose coins", Ids.OPEN_FUNDING_SCREEN) { dispatch(Action.Compose(ComposeAction.OpenFundingScreen)) }
    val fixChange = BarAction("Fix the change", null, strong = true) { dispatch(Action.Compose(ComposeAction.CardRow("change"))) }
    val fixGift = BarAction("Fix the gift", null) { dispatch(Action.Compose(ComposeAction.CardRow("gift"))) }
    val over = if (view.oversizeOverChars.isNotEmpty()) " by ${view.oversizeOverChars} characters" else ""
    val needs = if (view.shortfallSats.isNotEmpty()) " Needs about ${view.shortfallSats} more sats." else ""
    val (reason: String, actions: List<BarAction>) = when {
        change.changeError.isNotEmpty() -> changeErrorWords(change.changeError) to listOf(fixChange)
        !hasText -> "Write a note first." to emptyList()
        composeOversize(view) -> "This note is too long to publish. Shorten it$over." to listOfNotNull(useLarger.takeIf { view.oversizeOfferBump })
        // No amount of funds helps, so Add funds is not offered.
        view.coinsRefused -> whyCoinsCannotPay(ui, view).orEmpty() to listOf(chooseWalletCoins)
        // The shell's own sentence about the mix first; the generic one only when it has none.
        mixFallsShort(ui, view) -> view.costLine to listOf(chooseWalletCoins)
        !ui.fundExternal && !ui.spendEnough && hasText -> "Not enough funds for this note.$needs" to listOf(chooseCoins, addFunds)
        ui.directed && !view.giftValid -> "The gift is too small." to listOf(fixGift)
        // The shell's own sentence says what is wrong with the chosen coins; it has none when no coin is chosen.
        externalStopsReview(ui) && view.costLine.isNotEmpty() -> view.costLine to listOf(chooseWalletCoins)
        // Coins are chosen, but too few.
        externalStopsReview(ui) && needs.isNotEmpty() -> "Not enough funds for this note.$needs" to listOf(chooseWalletCoins)
        externalStopsReview(ui) -> "Choose coins to pay for this note." to listOf(chooseWalletCoins)
        else -> "" to emptyList()
    }
    // After Sign the status says it, so the reason does not; beside a status about something else it stays.
    val status = liveStatus(ui, change)
    val changeInStatus = isChangeRefusal(status, change.changeError, ui.changeChoice, ui.changeAddress)
    val showReason = if (status.isEmpty()) reason.isNotEmpty() else change.changeError.isNotEmpty() && !changeInStatus
    Surface(tonalElevation = 3.dp, modifier = Modifier.fillMaxWidth().navigationBarsPadding().imePadding()) {
      Column {
        // Only the shell's own status carries the STATUS tag (flows read it); the local reason is plain text.
        if (status.isNotEmpty()) {
            StatusLine(if (changeInStatus) changeErrorWords(status) else status, Modifier.padding(start = screenMargin(), end = screenMargin(), top = 12.dp))
            // The node refused the fee: the way out is the fee choice, one tap away.
            if (ui.statusFeeTooLow) TextButton(
                onClick = { dispatch(Action.Compose(ComposeAction.ChangeFee)) },
                modifier = Modifier.padding(horizontal = screenMargin() - 8.dp).heightIn(min = 48.dp).testTag(Ids.COMPOSE_CHANGE_FEE),
            ) { Text("Change fee") }
            if (changeInStatus) Row(Modifier.padding(horizontal = screenMargin())) { BarActions(listOf(fixChange)) }
        }
        if (showReason) Column(Modifier.fillMaxWidth().padding(start = screenMargin(), end = screenMargin() - 8.dp, top = 8.dp)) {
            // The column's end is 8 dp short for the text buttons; the message keeps the full margin.
            Text(reason, Modifier.padding(end = 8.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
            if (actions.isNotEmpty()) Row { BarActions(actions) }
        }
        MainButton(
            onClick = { if (enabled) dispatch(composeReviewAction(ui)) },
            enabled = enabled,
            modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp).heightIn(min = 56.dp).testTag(composeReviewTag(ui)),
            contentPadding = PaddingValues(horizontal = 24.dp, vertical = 12.dp),
        ) {
            if (view.composeSending) {
                CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = LocalContentColor.current)
                Text(composeReviewLabel(ui, view), Modifier.padding(start = 12.dp))
            } else {
                Text(composeReviewLabel(ui, view))
            }
        }
      }
    }
}

@Composable
private fun BarActions(actions: List<BarAction>) {
    for (a in actions) {
        val tagged = if (a.tag != null) Modifier.testTag(a.tag) else Modifier
        if (a.strong) FilledTonalButton(onClick = a.onClick, modifier = Modifier.padding(top = 8.dp).heightIn(min = 48.dp).then(tagged)) { Text(a.label) }
        else TextButton(onClick = a.onClick, modifier = Modifier.heightIn(min = 48.dp).then(tagged)) { Text(a.label) }
    }
}

// ---- the per-note sheets ---------------------------------------------------------------------------

private val SHEET_TITLES = mapOf(
    "visibility" to "Visibility", "fee" to "Fee", "gift" to "Gift to recipients", "payfrom" to "Pay from",
    "change" to "Change", "passphrase" to "Passphrase", "quantum" to "Quantum protection",
)

/** Which sheets offer "Make this my default": every one that has a Settings default. */
private fun hasDefault(kind: String, view: ComposeView): Boolean = when (kind) {
    "visibility", "fee", "gift", "payfrom", "quantum" -> true
    "passphrase" -> view.pqPassphraseEnabled
    else -> false
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun OverrideSheet(ui: UiView, view: ComposeView, change: ChangeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, onOpenChange: () -> Unit) {
    val kind = view.sheetKind
    val overlay = LocalOverlaySecurity.current
    // The passphrase sheet holds a secret; every other sheet sits over the compose screen, which is capture-proof for a private note.
    ModalBottomSheet(
        onDismissRequest = { input(ViewInput.SheetKind("")) },
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        properties = ModalBottomSheetProperties(securePolicy = overlay.policy(always = kind == "passphrase")),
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
                "payfrom" -> PayFromSheet(ui, view, dispatch, input, onOpenChange)
                "change" -> ChangeSheet(ui, change, dispatch, input)
                "passphrase" -> PassphraseSheet(view, ui.directed, dispatch, input)
                "quantum" -> QuantumSheet(view, ui.directed, dispatch)
            }
            // Pay from has it right under the payers, the only thing it saves.
            if (kind != "payfrom" && hasDefault(kind, view)) PromoteDefault(if (kind == "passphrase") "Make this cost my default" else "Make this my default", view, input)
            FilledTonalButton(
                onClick = { dispatch(Action.Compose(ComposeAction.SheetDone)) },
                modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.SHEET_DONE),
            ) { Text("Done") }
        }
    }
}

@Composable
private fun PromoteDefault(label: String, view: ComposeView, input: (ViewInput) -> Long) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp)
            .selectable(selected = view.promoteDefault, role = Role.Checkbox, onClick = { input(ViewInput.PromoteDefault(!view.promoteDefault)) }),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Checkbox(checked = view.promoteDefault, onCheckedChange = null)
        Text(label, Modifier.padding(start = 12.dp))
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
            val readers = if (ui.directed) "only your key and a directed recipient" else "only you"
            ChoiceRowItem("Private", "Encrypted on-chain: $readers can read it.", view.composePrivate, Ids.SET_VISIBILITY) {
                dispatch(Action.Compose(ComposeAction.SetComposeVisibility(true)))
            }
        }
        ChoiceRowItem("Public", "World-readable, forever.", !view.composePrivate, Ids.SET_VISIBILITY) {
            dispatch(Action.Compose(ComposeAction.SetComposeVisibility(false)))
        }
    }
}

private val FEE_TIERS = FEE_NAMES

@Composable
private fun FeeSheet(view: ComposeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    @OptIn(ExperimentalLayoutApi::class)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        FEE_TIERS.forEachIndexed { i, name ->
            FilterChip(
                selected = view.feeTier == i, onClick = { dispatch(Action.Compose(ComposeAction.SetFeeTier(i))) },
                label = { Text(name) }, leadingIcon = selectedCheck(view.feeTier == i), modifier = Modifier.testTag(Ids.SET_FEE_TIER),
            )
        }
    }
    // True from a commit with Done to the next edit: leaving the field then sends nothing more.
    var committed by remember { mutableStateOf(false) }
    val rate = rememberShellField(view.rateText, ViewSection.COMPOSE) { committed = false; input(ViewInput.RateText(it)) }
    var focused by remember { mutableStateOf(false) }
    val bad = rate.text.toDoubleOrNull().let { it == null || it <= 0.0 }
    // The rate is the tier's own unless Custom is picked; only then is it the user's to type.
    val custom = view.feeTier == 3
    ShellTextField(
        rate,
        Modifier.testTag(Ids.SET_FEE_RATE).onFocusChanged { f ->
            if (focused && !f.isFocused && !bad && !committed) dispatch(Action.Compose(ComposeAction.SetFeeRate(rate.text)))
            focused = f.isFocused
        },
        label = "Fee rate (sat/vB)", singleLine = true, isError = bad && custom, enabled = custom,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { if (!bad) { committed = true; dispatch(Action.Compose(ComposeAction.SetFeeRate(rate.text))) } }),
        supportingText = { Text(if (!custom) "Pick Custom to set your own rate." else if (bad) "Enter a fee rate above 0. A note below the network's minimum is refused." else "Higher rates are confirmed sooner.") },
    )
}

@Composable
private fun GiftSheet(view: ComposeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    Text(
        GIFT_CAPTION,
        style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
    // As in [FeeSheet]: Done and then leaving is one commit.
    var committed by remember { mutableStateOf(false) }
    val gift = rememberShellField(view.giftSats, ViewSection.COMPOSE) { committed = false; input(ViewInput.GiftSats(it)) }
    var focused by remember { mutableStateOf(false) }
    ShellTextField(
        gift,
        Modifier.testTag(Ids.SET_GIFT).onFocusChanged { f ->
            if (focused && !f.isFocused && !committed) dispatch(Action.Compose(ComposeAction.SetComposeGift(gift.text)))
            focused = f.isFocused
        },
        label = "Gift (sats)", singleLine = true, isError = view.giftError.isNotEmpty(),
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
        keyboardActions = KeyboardActions(onDone = { committed = true; dispatch(Action.Compose(ComposeAction.SetComposeGift(gift.text))) }),
        supportingText = view.giftError.takeIf { it.isNotEmpty() }?.let { e -> { Text("$e. Enter $DUST_SATS or more.") } },
    )
}

@Composable
private fun PayFromSheet(ui: UiView, view: ComposeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, onOpenChange: () -> Unit) {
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
    PromoteDefault("Make this my default", view, input)
    TextButton(
        onClick = { input(ViewInput.SheetKind("")); dispatch(Action.Compose(ComposeAction.OpenFundingScreen)) },
        modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OPEN_FUNDING_SCREEN),
    ) { Text("Manage coins and sources…") }
    TextButton(
        onClick = { input(ViewInput.SheetKind("")); onOpenChange() },
        modifier = Modifier.heightIn(min = 48.dp),
    ) { Text("Change where the leftover goes…") }
}

/** The short Change sheet, opened by "Fix the change": the places and the field of [ChangeSection], over the note. */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun ChangeSheet(ui: UiView, change: ChangeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val picked = effectiveChangeChoice(ui, change)
    val detail = remember { BringIntoViewRequester() }
    // In a large font the refusal of a pick is below the end of the sheet. A frame first: it is placed by then.
    LaunchedEffect(picked, change.changeError) {
        if (picked != "custom" && change.changeError.isNotEmpty()) {
            withFrameNanos { }
            detail.bringIntoView()
        }
    }
    ChangeCard(ui, change, detail, dispatch, input)
    if (ui.fundingWallets.isNotEmpty()) {
        TextButton(
            // The places are here already; what Pay from adds is its sources, at the top.
            onClick = { input(ViewInput.SheetKind("")); dispatch(Action.Compose(ComposeAction.OpenFundingScreen)) },
            modifier = Modifier.heightIn(min = 48.dp),
        ) { Text("Choose who pays…") }
    }
}

/**
 * The custom change address: edits go to the shell, which validates and says why in [ChangeView.changeError]. The field
 * is red, which TalkBack reads out, only when the address itself is wrong. A refusal of a good address (a watch-only
 * notebook) has the error colour in its line alone, and is announced by it.
 */
@Composable
fun ChangeAddressField(ui: UiView, change: ChangeView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val address = rememberShellField(ui.changeAddress, ViewSection.UI) { t ->
        val n = input(ViewInput.ChangeAddress(t))
        dispatch(Action.Ui(UiAction.ComposeChanged))
        n
    }
    val error = change.changeError
    val invalid = isChangeAddressInvalid(error)
    ShellTextField(
        address, Modifier.testTag(Ids.CHANGE_ADDRESS_FIELD), label = "Change address", singleLine = true,
        isError = invalid,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false, imeAction = ImeAction.Done),
        supportingText = {
            if (error.isEmpty()) Text("Leaves this wallet: the coin will not be tracked here.")
            else Text(
                changeErrorInChange(ui, error), if (invalid) Modifier else Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                color = MaterialTheme.colorScheme.error,
            )
        },
    )
    OutlinedButton(
        onClick = { dispatch(Action.Change(ChangeAction.ChangeScan)) },
        modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CHANGE_SCAN),
    ) {
        androidx.compose.material3.Icon(com.byteapps.graffito.ui.QrScannerIcon, contentDescription = null)
        Text("Scan QR code", Modifier.padding(start = 8.dp))
    }
}

@Composable
private fun PassphraseSheet(view: ComposeView, directed: Boolean, dispatch: (Action) -> Unit, input: (ViewInput) -> Long) {
    val on = view.pqPassphraseEnabled
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = on, role = Role.Switch, onClick = { dispatch(Action.Compose(ComposeAction.SetPassphraseEnabled(!on))) })
            .testTag(Ids.SET_PASSPHRASE_ENABLED),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Lock with a passphrase", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        Switch(checked = on, onCheckedChange = null)
    }
    if (!on) {
        Text(
            if (directed) "Adds a second lock: the recipient needs the passphrase as well as their key."
            else "Adds a second lock: you need the passphrase as well as your key.",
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
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (view.pqPassphraseVerified) Icon(Icons.Filled.CheckCircle, contentDescription = null, Modifier.size(20.dp), tint = successColor)
            Text(
                view.pqPassphraseStrengthLine, style = MaterialTheme.typography.bodyMedium,
                color = when {
                    view.pqPassphraseVerified -> MaterialTheme.colorScheme.onSurface
                    view.pqPassphraseWeak -> MaterialTheme.colorScheme.error
                    else -> MaterialTheme.colorScheme.onSurfaceVariant
                },
            )
        }
    }
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Icon(Icons.Filled.Warning, contentDescription = null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurface)
        Text(
            if (directed) "Graffito never stores this passphrase. Share it with the recipient another way and keep a copy: without it nobody, including you, can read the note."
            else "Graffito never stores this passphrase. Keep a copy: without it nobody, including you, can read the note.",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurface,
        )
    }
    Text("Unlock cost", style = MaterialTheme.typography.labelLarge)
    @OptIn(ExperimentalLayoutApi::class)
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        for ((id, label) in listOf("standard" to "Standard", "strong" to "Strong", "maximum" to "Maximum")) {
            FilterChip(
                selected = view.pqPwCost == id, onClick = { dispatch(Action.Compose(ComposeAction.PqPwCostChanged(id))) },
                label = { Text(label) }, leadingIcon = selectedCheck(view.pqPwCost == id), modifier = Modifier.testTag(Ids.SET_PW_COST),
            )
        }
    }
    if (view.pqPwCostCaption.isNotEmpty()) Text(view.pqPwCostCaption, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

@Composable
private fun QuantumSheet(view: ComposeView, directed: Boolean, dispatch: (Action) -> Unit) {
    val on = view.pqMlkemEnabled
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(selected = on, enabled = view.pqMlkemAvailable, role = Role.Switch, onClick = { dispatch(Action.Compose(ComposeAction.PqMlkemToggled(!on))) })
            .testTag(Ids.SET_MLKEM),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Text("Quantum protection", Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        Switch(checked = on, onCheckedChange = null, enabled = view.pqMlkemAvailable)
    }
    // The shell's caption as it is: for a note to myself with the layer off it says the note does not use the key.
    if (view.pqMlkemCaption.isNotEmpty()) {
        val bad = if (directed) !view.pqMlkemAvailable else view.pqKeyState == QuantumKeyState.LOST
        Text(
            view.pqMlkemCaption, style = MaterialTheme.typography.bodyMedium,
            color = if (bad) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
    // How the note is sealed: only for a note with a recipient. A note to myself says what matters in the caption above.
    if (directed && view.pqSecurityLabel.isNotEmpty()) Text(view.pqSecurityLabel, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    // A lost key is removed on Quantum keys; the shell closes this sheet and Back returns to the draft.
    if (!directed && view.pqKeyState == QuantumKeyState.LOST) {
        TextButton(
            onClick = { dispatch(Action.Settings(SettingsAction.OpenPqKeys)) },
            modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OPEN_PQ_KEYS),
        ) { Text("Open Quantum keys") }
    }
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
                    if (modals.oversizeOfferBump) "Publish it in fewer, larger pieces, or shorten the note."
                    else "Shorten the note and try again.",
                )
            }
        },
        confirmButton = {
            if (modals.oversizeOfferBump) {
                TextButton(onClick = onSwitch, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OVERSIZE_BUMP)) { Text("Use larger pieces") }
            } else {
                TextButton(onClick = onDismiss, modifier = Modifier.heightIn(min = 48.dp)) { Text("OK") }
            }
        },
        dismissButton = if (modals.oversizeOfferBump) { { TextButton(onClick = onDismiss, modifier = Modifier.heightIn(min = 48.dp)) { Text("Cancel") } } } else null,
    )
}
