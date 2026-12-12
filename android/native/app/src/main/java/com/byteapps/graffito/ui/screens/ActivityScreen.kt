package com.byteapps.graffito.ui.screens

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
    ScreenScaffold(
        Route.ACTIVITY, "Transactions", cb.onBack,
        actions = {
            IconButton(onClick = cb.onRefresh, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.REFRESH_NOTEBOOKS)) {
                Icon(Icons.Filled.Refresh, contentDescription = "Sync")
            }
        },
    ) { pad ->
        PullToRefreshBox(isRefreshing = ui.netBusy, onRefresh = cb.onRefresh, modifier = Modifier.fillMaxSize().padding(pad)) {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
                if (view.activitySummary.isNotEmpty()) item("summary") {
                    Text(
                        view.activitySummary, Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                if (ui.status.isNotEmpty()) item("status") { StatusLine(ui.status, Modifier.padding(horizontal = 16.dp)) }
                if (ui.activity.isEmpty()) item("empty") {
                    Text("No transactions yet.", Modifier.padding(16.dp), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                itemsIndexed(ui.activity, key = { i, a -> "act-$i-${a.refId}-${a.kind}" }) { i, a ->
                    ActivityRow(i, a, cb)
                    HorizontalDivider()
                }
            }
        }
    }
}

@Composable
private fun ActivityRow(index: Int, a: ActivityItem, cb: ActivityCallbacks) {
    var menu by remember { mutableStateOf(false) }
    val hasMenu = a.pending || a.explorer.isNotEmpty() || a.txid.isNotEmpty()
    Box(Modifier.fillMaxWidth().testTag(Ids.activityRow(index))) {
        ListItem(
            overlineContent = { Text(a.kind, maxLines = 2, overflow = TextOverflow.Ellipsis) },
            headlineContent = { Text(a.title, maxLines = 3, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyLarge) },
            supportingContent = {
                Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    // Status first, with the labels that wrap under it at large font sizes.
                    androidx.compose.foundation.layout.FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(4.dp), itemVerticalAlignment = Alignment.CenterVertically) {
                        Text(
                            if (a.busy) "sending…" else a.status, Modifier.testTag(Ids.activityRowStatus(index)),
                            style = MaterialTheme.typography.labelLarge, color = statusColor(a.status),
                        )
                        if (a.notebook.isNotEmpty()) Badge(containerColor = MaterialTheme.colorScheme.surfaceContainerHighest, contentColor = MaterialTheme.colorScheme.onSurfaceVariant) { Text(a.notebook) }
                        if (a.replaced.isNotEmpty()) Badge(containerColor = MaterialTheme.colorScheme.surfaceContainerHighest, contentColor = MaterialTheme.colorScheme.onSurfaceVariant) { Text(a.replaced) }
                        if (a.funded.isNotEmpty()) Badge(containerColor = MaterialTheme.colorScheme.primaryContainer, contentColor = MaterialTheme.colorScheme.onPrimaryContainer) { Text(a.funded) }
                    }
                    if (a.status == "dropped") Text("dropped. Speed up to retry.", color = MaterialTheme.colorScheme.error)
                    Text(a.feeLine, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    MonoText(a.txid, Modifier.fillMaxWidth(), middle = true, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            },
            trailingContent = {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (hasMenu) Box {
                        IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                            Icon(Icons.Filled.MoreVert, contentDescription = "Transaction options")
                        }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            if (a.pending && a.bumpable) DropdownMenuItem(
                                text = { Text("Speed up") }, enabled = !a.busy, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_BUMP_OPEN),
                                onClick = { menu = false; cb.onSpeedUp(a.refId, a.isNote) },
                            )
                            if (a.pending) DropdownMenuItem(
                                text = { Text("Send again") }, enabled = !a.busy, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_RETRY),
                                onClick = { menu = false; cb.onRebroadcast(a.refId, a.isNote) },
                            )
                            if (a.explorer.isNotEmpty()) DropdownMenuItem(
                                text = { Text("Open in explorer") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_EXPLORER),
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
