package com.byteapps.graffito.ui.screens

import com.byteapps.graffito.ui.MainButton
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.ConfirmView
import uniffi.graffito_shell.PsbtRow
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiView

/** What the button says: notes are "Publish", moving funds is "Send" (the UX plan's wording). */
fun confirmButtonLabel(view: ConfirmView): String = when {
    view.walletTxBusy -> if (view.confirmNote.isNotEmpty()) "Publishing…" else "Sending…"
    view.confirmNote.isNotEmpty() -> "Publish note"
    else -> "Send"
}

private fun kindLabel(kind: String): String = when (kind) {
    "input" -> "From"
    "note" -> "Note"
    "recipient" -> "Recipient"
    "self" -> "Your notebook"
    "change" -> "Change"
    "fee" -> "Fee"
    else -> "Other address"
}

/** Groups an address in fours ("bcrt 1pxs …") so it can be read and compared; a shortened one (ending in an ellipsis) is left alone. */
private fun groupedAddress(a: String): String = if (a.endsWith("…")) a else a.chunked(4).joinToString(" ")

/** How many people the note goes to: distinct addresses, not outputs, because the change can be sent to a recipient too. */
private fun recipientCount(view: ConfirmView): Int =
    view.confirmOutputs.filter { it.kind == "recipient" }.map { it.addressFull.ifEmpty { it.title } }.distinct().size

/**
 * The one sentence that says what pressing the button does, from the shell's decoded facts (never from display
 * text): whether the note is private ([ConfirmView.confirmPrivate]), directed ([ConfirmView.confirmDirected]) and to
 * whom ([ConfirmView.confirmRecipientName]). A gift to a single recipient (more than the dust the note itself
 * carries) is named. Null for anything that is not a note.
 */
fun confirmSentence(ui: UiView, view: ConfirmView): String? {
    if (view.confirmNote.isEmpty()) return null
    val kind = if (view.confirmPrivate) "private" else "public"
    val readers = if (view.confirmPrivate) {
        if (view.confirmDirected) "Only you and they can read it." else "Only you can read it."
    } else "Anyone can read it, forever."
    if (!view.confirmDirected) return "Publish a $kind note${if (view.confirmPrivate) " to your notebook" else ""}. $readers"
    val people = recipientCount(view)
    val who = view.confirmRecipientName.ifEmpty { if (people > 1) "$people recipients" else "the recipient" }
    // The gift row's own amount ([confirmGiftRow]), so the two never differ. With several people it is a total: not named here.
    val gift = view.confirmGiftSats.takeIf { people == 1 && (it.filter(Char::isDigit).toLongOrNull() ?: 0) > DUST_SATS }
    val send = if (gift != null) " and send them $gift sats" else ""
    return "Publish a $kind note to $who$send. $readers"
}

/**
 * What the note gives its reader(s), as the row between Fee and Total: "Gift to Bob" or "Gifts to 3 people", with the
 * shell's amount from the signed transaction. Null when there is no gift (a note to yourself, moving funds).
 */
fun confirmGiftRow(view: ConfirmView): Pair<String, String>? {
    if (view.confirmGiftSats.isEmpty()) return null
    val people = recipientCount(view)
    val label = if (people > 1) "Gifts to $people people" else "Gift to ${view.confirmRecipientName.ifEmpty { "the recipient" }}"
    return label to "${view.confirmGiftSats} sats"
}

/** A test network's coins have no value: say so. Nothing extra on mainnet. */
private fun confirmNetwork(view: ConfirmView): String? =
    view.confirmNetwork.takeIf { it.isNotEmpty() && it != "mainnet" }?.let { "Test network ($it): these coins have no value" }

/**
 * The last look before anything is published: what the signed transaction really contains, decoded from its
 * own bytes by the shell. The sentence and the note come first, a warning is always visible, the technical
 * rows sit in a "Transaction details" disclosure whose open state is remembered. Nothing is broadcast until the
 * button is pressed; back cancels (the shell's own `ConfirmCancel`).
 */
@Composable
fun ConfirmScreen(ui: UiView, view: ConfirmView, onBroadcast: () -> Unit, onBack: () -> Unit, onChangeFee: () -> Unit = {}) {
    val context = LocalContext.current
    val prefs = remember { context.getSharedPreferences("graffito-ui", android.content.Context.MODE_PRIVATE) }
    var details by remember { mutableStateOf(prefs.getBoolean("confirm-details-open", false)) }
    // A publish in progress cannot be cancelled from here: the system back is swallowed and the bar's is greyed.
    BackHandler(enabled = view.walletTxBusy) { }
    val sentence = confirmSentence(ui, view)
    ScreenScaffold(
        Route.CONFIRM, "Review", onBack, compact = true, backEnabled = !view.walletTxBusy,
        bottomBar = {
            Surface(tonalElevation = 3.dp, modifier = Modifier.fillMaxWidth().navigationBarsPadding()) {
                Column(Modifier.padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    // Next to the button, not at the end of the page: with the details open, a broadcast failure
                    // at the end sat below the fold and the user never saw it.
                    StatusLine(ui.status)
                    // Publishing again would be refused the same way: offer the fee choice (back to the note, fee open).
                    if (ui.statusFeeTooLow && !view.walletTxBusy) OutlinedButton(
                        onClick = { onChangeFee() },
                        modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.COMPOSE_CHANGE_FEE),
                    ) { Text("Change fee") }
                    if (view.walletTxBusy) {
                        Text(
                            "Sending to your node. A weak connection can take up to 30 seconds.",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    MainButton(
                        onClick = { if (!view.walletTxBusy) onBroadcast() },
                        enabled = !view.walletTxBusy,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.CONFIRM_BROADCAST),
                    ) {
                        if (view.walletTxBusy) {
                            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = LocalContentColor.current)
                            Text(confirmButtonLabel(view), Modifier.padding(start = 12.dp))
                        } else {
                            Text(confirmButtonLabel(view))
                        }
                    }
                }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(horizontal = screenMargin(), vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (sentence != null) {
                Text(sentence, style = MaterialTheme.typography.titleMedium)
                confirmNetwork(view)?.let { Text(it, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            } else if (view.confirmContext.isNotEmpty()) {
                Text(view.confirmContext, style = MaterialTheme.typography.titleMedium)
                // Some of the shell's headlines end in "· <network>" already. Only that ending counts: a notebook's name in the headline can contain the network's.
                confirmNetwork(view)?.takeIf { !view.confirmContext.endsWith("· ${view.confirmNetwork}") }
                    ?.let { Text(it, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
            if (view.confirmNote.isNotEmpty()) {
                OutlinedCard(Modifier.fillMaxWidth()) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                        Text("Your note", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(view.confirmNote, style = MaterialTheme.typography.bodyLarge)
                        Text(
                            "Publishing is permanent: once it is in a block nobody can take it back.",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
            if (ui.confirmWarn.isNotEmpty()) {
                Card(Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) {
                    Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        Icon(Icons.Filled.Warning, contentDescription = "Warning", tint = MaterialTheme.colorScheme.onErrorContainer)
                        Text(ui.confirmWarn, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onErrorContainer)
                    }
                }
            }
            OutlinedCard(Modifier.fillMaxWidth().testTag(Ids.CONFIRM_SUMMARY)) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    SummaryRow("Fee", view.confirmFeeLine)
                    confirmGiftRow(view)?.let { (label, amount) -> SummaryRow(label, amount) }
                    // Payments that are not a gift, so a note's rows add up to its total.
                    if (view.confirmOtherSats.isNotEmpty()) SummaryRow("To other addresses", "${view.confirmOtherSats} sats")
                    if (view.confirmTotalSats.isNotEmpty()) SummaryRow("Total", "${view.confirmTotalSats} sats")
                }
            }
            OutlinedCard(Modifier.fillMaxWidth()) {
                Column {
                    ListItem(
                        headlineContent = { Text("Transaction details") },
                        supportingContent = { Text("${view.confirmInputs.size} in, ${view.confirmOutputs.size} out") },
                        trailingContent = {
                            Icon(
                                if (details) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
                                contentDescription = if (details) "Hide the details" else "Show the details",
                            )
                        },
                        modifier = Modifier.heightIn(min = 56.dp).clickable {
                            details = !details
                            prefs.edit().putBoolean("confirm-details-open", details).apply()
                        },
                    )
                    if (details) {
                        HorizontalDivider()
                        if (view.confirmLocktimeLine.isNotEmpty() || view.confirmTxid.isNotEmpty()) {
                            Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                if (view.confirmLocktimeLine.isNotEmpty()) SummaryRow("Locktime", view.confirmLocktimeLine.removePrefix("Locktime ").trim())
                                if (view.confirmTxid.isNotEmpty()) {
                                    Text("Transaction id", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    com.byteapps.graffito.ui.screens.MonoText(view.confirmTxid, middle = true)
                                }
                            }
                            HorizontalDivider()
                        }
                        for (r in view.confirmInputs) PsbtItem(r)
                        for (r in view.confirmOutputs) PsbtItem(r)
                    }
                }
            }
        }
    }
}

@Composable
private fun SummaryRow(label: String, value: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(label, Modifier.padding(end = 4.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
    }
}

@Composable
private fun PsbtItem(r: PsbtRow) {
    val foreign = r.kind == "other"
    ListItem(
        overlineContent = { Text(kindLabel(r.kind), color = if (foreign) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant) },
        headlineContent = {
            // The shell sends a recipient, notebook or change address in full when it fits: show it grouped and monospaced.
            if (r.kind == "recipient" || r.kind == "self" || r.kind == "change") com.byteapps.graffito.ui.screens.MonoText(groupedAddress(r.title), style = MaterialTheme.typography.bodyMedium)
            else Text(r.title)
        },
        supportingContent = {
            Column {
                if (r.subtitle.isNotEmpty()) Text(r.subtitle)
                // The whole address, wrapping and selectable, under the shortened headline.
                if (r.addressFull.isNotEmpty() && r.addressFull != r.title.replace(" ", "")) {
                    androidx.compose.foundation.text.selection.SelectionContainer {
                        com.byteapps.graffito.ui.screens.MonoText(groupedAddress(r.addressFull), style = MaterialTheme.typography.labelSmall)
                    }
                }
                if (r.detail.isNotEmpty()) com.byteapps.graffito.ui.screens.MonoText(r.detail, style = MaterialTheme.typography.labelSmall)
            }
        },
        trailingContent = if (r.amount.isNotEmpty()) { { Text("${r.amount} sats") } } else null,
    )
}
