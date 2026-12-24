package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.layout.width
import androidx.compose.material3.FilledTonalButton
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Badge
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.ActivityItem
import uniffi.graffito_shell.ActivityView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiView

/** What the activity list asks of its host; one shell action each. */
class ActivityCallbacks(
    val onSpeedUp: (ref: String, isNote: Boolean) -> Unit,
    val onRebroadcast: (ref: String, isNote: Boolean) -> Unit,
    val onExplorer: (url: String) -> Unit,
    val onCopyTxid: (txid: String) -> Unit,
    val onRefresh: () -> Unit,
    val onBack: () -> Unit,
)

/**
 * Transactions (Wallet tab): every transaction the wallet has seen as a
 * [ListItem] (what it was, its fee line and txid, its status), pull-to-refresh
 * for sync, and a per-row overflow menu for the actions a row supports (Speed up
 * and Send again while pending, Open in explorer, Copy transaction ID).
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun ActivityScreen(ui: UiView, view: ActivityView, cb: ActivityCallbacks) {
    val (refreshing, startRefresh) = rememberRefreshing(ui.netBusy)
    ScreenScaffold(Route.ACTIVITY, "Transactions", cb.onBack) { pad ->
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = { startRefresh(); cb.onRefresh() }, modifier = Modifier.fillMaxSize().padding(pad)) {
            BoxWithConstraints(Modifier.fillMaxSize()) {
            val height = maxHeight
                LazyColumn(Modifier.fillMaxSize().padding(horizontal = rowInset()), contentPadding = PaddingValues(bottom = 24.dp)) {
                    // Empty, the summary is the shell's "No transactions yet.", which the empty state already says.
                    if (view.activitySummary.isNotEmpty() && ui.activity.isNotEmpty()) item("summary") {
                        Text(
                            view.activitySummary, Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                            style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (ui.status.isNotEmpty()) item("status") { StatusLine(ui.status, Modifier.padding(horizontal = 16.dp)) }
                    if (ui.activity.isEmpty()) item("empty") {
                        EmptyState("No transactions yet", "Notes you publish or receive, and funds you send or combine, appear here.", Modifier.heightIn(min = height * 0.8f)) {
                            FilledTonalButton(onClick = { startRefresh(); cb.onRefresh() }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.REFRESH_NOTEBOOKS)) { Text("Refresh") }
                        }
                    }
                    itemsIndexed(ui.activity, key = { i, a -> "act-$i-${a.refId}-${a.kind}" }) { i, a ->
                        ActivityRow(i, a, cb)
                        HorizontalDivider()
                    }
                }
            }
        }
    }
}

/**
 * What the row is called: a note shows its text; a sweep and a consolidation get plain names
 * (the shell's title for them is an address and an amount, which the menu keeps).
 */
fun activityHeadline(a: ActivityItem): String = when {
    a.isNote -> a.title
    a.activityKind == uniffi.graffito_shell.ActivityKind.SWEEP -> "Sent all funds out"
    a.activityKind == uniffi.graffito_shell.ActivityKind.CONSOLIDATE -> "Combined coins"
    else -> a.title
}

/**
 * Two lines: the headline, then "Status . Notebook". The trailing control is the row menu, which also
 * carries what used to crowd the row (fee rate, replacement and funding labels, transaction ID).
 * The signed amount the notebook paid sits at the trailing edge (from `amountSats`), the time after the notebook.
 */
@Composable
private fun ActivityRow(index: Int, a: ActivityItem, cb: ActivityCallbacks) {
    var menu by remember { mutableStateOf(false) }
    // From 1.3x font scale the amount moves under the title, so the status and date keep the row's width.
    val stacked = androidx.compose.ui.platform.LocalDensity.current.fontScale >= 1.3f
    val status = if (a.busy) "Sending…" else statusWord(a.statusKind)
    val time = formatNoteTime(a.timeUnix)
    // What the notebook's own coins paid, fee included; empty when unknown or paid by another wallet (0 is "unknown", not "free").
    val amount = formatSatsPaid(a.amountSats)
    Box(Modifier.fillMaxWidth().testTag(Ids.activityRow(index))) {
        ListItem(
            headlineContent = { Text(activityHeadline(a), maxLines = 3, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyLarge) },
            // A flow: status, notebook and time are never ellipsized; at a large font the amount joins this line.
            supportingContent = {
                // Each part is its own flow item with its separator attached to its END, so a line never starts with "·";
                // the date's spaces are non-breaking, so it never splits.
                val parts = listOf(a.notebookLabel, time.replace(' ', '\u00A0')).filter { it.isNotEmpty() } + listOfNotNull(amount.takeIf { it.isNotEmpty() && stacked })
                androidx.compose.foundation.layout.FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp), itemVerticalAlignment = Alignment.CenterVertically) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (!a.busy && a.statusKind == uniffi.graffito_shell.NoteStatus.PENDING) {
                            PendingClock()
                            androidx.compose.foundation.layout.Spacer(Modifier.width(4.dp))
                        }
                        Text(status, Modifier.testTag(Ids.activityRowStatus(index)), style = MaterialTheme.typography.bodyMedium, color = statusColor(a.statusKind))
                        if (parts.isNotEmpty()) Text("\u00A0·", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    parts.forEachIndexed { i, p ->
                        val last = i == parts.lastIndex
                        Text(
                            if (last) p else "$p\u00A0·", style = MaterialTheme.typography.bodyMedium,
                            color = if (last && amount.isNotEmpty() && stacked) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            },
            trailingContent = {
                Row(verticalAlignment = Alignment.CenterVertically) {
                if (amount.isNotEmpty() && !stacked) Text(amount, style = MaterialTheme.typography.labelLarge)
                Box {
                    IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Icon(Icons.Filled.MoreVert, contentDescription = "Transaction options")
                    }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        // The fee is a header of the menu, not an item.
                        if (a.feeLine.isNotEmpty()) {
                            Text(
                                feeHeader(a.feeLine), Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
                                style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            HorizontalDivider()
                        }
                        val details = listOfNotNull(
                            a.replaced.takeIf { it.isNotEmpty() }?.let { "Replaced: $it" },
                            a.funded.takeIf { it.isNotEmpty() }?.let { "Funded by $it" },
                            "Dropped. Speed up to retry.".takeIf { a.statusKind == uniffi.graffito_shell.NoteStatus.DROPPED },
                            (if (a.isNote) null else a.title).takeIf { !a.isNote && a.title != activityHeadline(a) },
                        )
                        for (d in details) DropdownMenuItem(text = { Text(d, style = MaterialTheme.typography.bodyMedium) }, enabled = false, onClick = {})
                        if (a.pending && a.bumpable) DropdownMenuItem(
                            text = { Text("Speed up") }, enabled = !a.busy, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_BUMP_OPEN),
                            onClick = { menu = false; cb.onSpeedUp(a.refId, a.isNote) },
                        )
                        if (a.pending) DropdownMenuItem(
                            text = { Text("Send again") }, enabled = !a.busy, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_RETRY),
                            onClick = { menu = false; cb.onRebroadcast(a.refId, a.isNote) },
                        )
                        if (a.explorer.isNotEmpty()) DropdownMenuItem(
                            text = { Text(openLinkLabel(LinkTarget.EXPLORER)) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_EXPLORER),
                            onClick = { menu = false; cb.onExplorer(a.explorer) },
                        )
                        if (a.txid.isNotEmpty()) DropdownMenuItem(
                            text = { Text("Copy transaction ID") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.COPY_VALUE),
                            onClick = { menu = false; cb.onCopyTxid(a.txid) },
                        )
                    }
                }
                }
            },
            modifier = Modifier.heightIn(min = 72.dp),
        )
    }
}

/** "2.0 sat/vB · 396 sats" -> "Fee 396 sats · 2.0 sat/vB". */
fun feeHeader(line: String): String {
    val parts = line.split(" · ")
    return if (parts.size == 2) "Fee ${parts[1]} · ${parts[0]}" else "Fee $line"
}
