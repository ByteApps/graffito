package com.byteapps.graffito.ui.screens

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
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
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

/**
 * The one sentence that says what pressing the button does, from the shell's own fields: the context line
 * ("Directed note · regtest", "Private note · …", "Public note · …"), whether the note shows its text (public) or
 * "Private note (encrypted)", and the recipient the compose screen picked. Null for anything that is not a note.
 */
fun confirmSentence(ui: UiView, view: ConfirmView): String? {
    if (view.confirmNote.isEmpty()) return null
    val ctx = view.confirmContext
    val directed = ctx.startsWith("Directed note")
    val private = ctx.startsWith("Private note") || (directed && view.confirmNote == "Private note (encrypted)")
    if (!directed && !ctx.startsWith("Private note") && !ctx.startsWith("Public note")) return null
    return when {
        directed && private -> "Publish a private note to ${confirmRecipient(ui, view)}. Only you and they can read it."
        directed -> "Publish a public note to ${confirmRecipient(ui, view)}. Anyone can read it, forever."
        private -> "Publish a private note to your notebook. Only you can read it."
        else -> "Publish a public note. Anyone can read it, forever."
    }
}

private fun confirmRecipient(ui: UiView, view: ConfirmView): String =
    ui.toLabel.ifEmpty { view.confirmOutputs.firstOrNull { it.kind == "recipient" }?.title ?: "the recipient" }

/** The network after the context's " · ", when it is not mainnet (a small label; money is not at stake elsewhere). */
private fun confirmNetwork(view: ConfirmView): String? =
    view.confirmContext.substringAfterLast(" · ", "").takeIf { it.isNotEmpty() && it != "mainnet" }

/**
 * The last look before anything is published: what the signed transaction really contains, decoded from its
 * own bytes by the shell. The sentence and the note come first, a warning is always visible, the technical
 * rows sit in a "Transaction details" disclosure whose open state is remembered. Nothing is broadcast until the
 * button is pressed; back cancels (the shell's own `ConfirmCancel`).
 */
@Composable
fun ConfirmScreen(ui: UiView, view: ConfirmView, onBroadcast: () -> Unit, onBack: () -> Unit) {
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
                Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    // Next to the button, not at the end of the page: with the details open, a broadcast failure
                    // at the end sat below the fold and the user never saw it.
                    StatusLine(ui.status)
                    if (view.walletTxBusy) {
                        Text(
                            "Sending to your node. A weak connection can take up to 30 seconds.",
                            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    Button(
                        onClick = { if (!view.walletTxBusy) onBroadcast() },
                        enabled = !view.walletTxBusy,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.CONFIRM_BROADCAST),
                    ) {
                        if (view.walletTxBusy) {
                            CircularProgressIndicator(Modifier.size(20.dp), strokeWidth = 2.dp, color = MaterialTheme.colorScheme.onPrimary)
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
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (sentence != null) {
                Text(sentence, style = MaterialTheme.typography.titleMedium)
                confirmNetwork(view)?.let { Text(it, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            } else if (view.confirmContext.isNotEmpty()) {
                Text(view.confirmContext, style = MaterialTheme.typography.titleMedium)
            }
            if (view.confirmNote.isNotEmpty()) {
                Card(Modifier.fillMaxWidth(), colors = CardDefaults.outlinedCardColors()) {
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
            Card(Modifier.fillMaxWidth().testTag(Ids.CONFIRM_SUMMARY), colors = CardDefaults.outlinedCardColors()) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    SummaryRow("Fee", view.confirmFeeLine)
                }
            }
            Card(Modifier.fillMaxWidth(), colors = CardDefaults.outlinedCardColors()) {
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
                if (r.detail.isNotEmpty()) com.byteapps.graffito.ui.screens.MonoText(r.detail, style = MaterialTheme.typography.labelSmall)
            }
        },
        trailingContent = if (r.amount.isNotEmpty()) { { Text("${r.amount} sats") } } else null,
    )
}
