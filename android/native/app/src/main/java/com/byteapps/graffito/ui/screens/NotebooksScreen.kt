package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.clickable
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
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.DateRange
import androidx.compose.material3.Badge
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.rememberShellFlag
import uniffi.graffito_shell.NotebookItem
import uniffi.graffito_shell.NotebooksView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiView

/**
 * The notebook list (Notes tab root): one [ListItem] per notebook with a
 * per-row overflow menu (Rename, Archive), an archived section that expands
 * in place, pull-to-refresh for sync and a New notebook FAB.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NotebooksScreen(
    ui: UiView,
    view: NotebooksView,
    onOpen: (Int) -> Unit,
    onRename: (Int, String) -> Unit,
    onArchive: (Int, Boolean) -> Unit,
    onCreate: () -> Unit,
    onShowArchived: (Boolean) -> Unit,
    onRefresh: () -> Unit,
    onActivity: () -> Unit,
) {
    val (showArchived, setShowArchived) = rememberShellFlag(view.showArchived, onShowArchived, snapshot = view)
    ScreenScaffold(
        Route.NOTEBOOKS, "Notebooks", onBack = null,
        actions = {
            IconButton(onClick = onRefresh, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.REFRESH_NOTEBOOKS)) {
                Icon(Icons.Filled.Refresh, contentDescription = "Sync")
            }
            IconButton(onClick = onActivity, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OPEN_ACTIVITY)) {
                Icon(Icons.Filled.DateRange, contentDescription = "Transactions")
            }
        },
        floatingActionButton = {
            if (view.canCreateNotebook) {
                ExtendedFloatingActionButton(
                    onClick = onCreate, icon = { Icon(Icons.Filled.Add, contentDescription = null) },
                    text = { Text("New notebook") }, modifier = Modifier.testTag(Ids.CREATE_NOTEBOOK),
                )
            }
        },
    ) { pad ->
        PullToRefreshBox(isRefreshing = ui.netBusy, onRefresh = onRefresh, modifier = Modifier.fillMaxSize().padding(pad)) {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 96.dp)) {
                if (ui.status.isNotEmpty()) item("status") { StatusLine(ui.status, Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) }
                if (ui.notebooks.isEmpty()) item("empty") {
                    Text(
                        when {
                            view.archivedToggleLabel.isNotEmpty() -> "All notebooks are archived."
                            view.canCreateNotebook -> "No notebooks yet. Create one to start writing."
                            else -> "No notebooks yet."
                        },
                        Modifier.padding(16.dp), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                items(ui.notebooks, key = { "nb-${it.index}" }) { nb ->
                    NotebookRow(nb, onOpen, onRename, onArchive)
                    HorizontalDivider()
                }
                if (view.archivedToggleLabel.isNotEmpty()) item("archived-toggle") {
                    ListItem(
                        headlineContent = { Text(view.archivedToggleLabel) },
                        trailingContent = {
                            Icon(
                                if (showArchived) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
                                contentDescription = if (showArchived) "Hide archived" else "Show archived",
                            )
                        },
                        modifier = Modifier.heightIn(min = 56.dp).clickable { setShowArchived(!showArchived) },
                    )
                }
                if (showArchived) items(view.archivedNotebooks, key = { "arch-${it.index}" }) { nb ->
                    ListItem(
                        headlineContent = { Text(nb.name, maxLines = 1, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant) },
                        supportingContent = { Text(nb.meta, maxLines = 2, overflow = TextOverflow.Ellipsis) },
                        trailingContent = {
                            TextButton(onClick = { onArchive(nb.index, false) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NB_ARCHIVE)) { Text("Restore") }
                        },
                        modifier = Modifier.clickable { onOpen(nb.index) },
                    )
                    HorizontalDivider()
                }
            }
        }
    }
}

@Composable
private fun NotebookRow(nb: NotebookItem, onOpen: (Int) -> Unit, onRename: (Int, String) -> Unit, onArchive: (Int, Boolean) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    Box(Modifier.fillMaxWidth().testTag(Ids.notebookRow(nb.index))) {
        ListItem(
            headlineContent = {
                Text(nb.name, Modifier.testTag(Ids.notebookRowName(nb.index)), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
            },
            supportingContent = {
                Column {
                    if (nb.snippet.isNotEmpty()) Text(nb.snippet, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(
                        nb.meta, Modifier.testTag(Ids.notebookRowBalance(nb.index)), style = MaterialTheme.typography.bodySmall,
                        maxLines = 2, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            },
            trailingContent = {
                Row(verticalAlignment = androidx.compose.ui.Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (nb.unread.isNotEmpty()) Badge { Text(nb.unread) }
                    Box {
                        IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                            Icon(Icons.Filled.MoreVert, contentDescription = "Notebook options")
                        }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            DropdownMenuItem(
                                text = { Text("Rename") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NB_RENAME_START),
                                onClick = { menu = false; onRename(nb.index, nb.name) },
                            )
                            DropdownMenuItem(
                                text = { Text("Archive") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NB_ARCHIVE),
                                onClick = { menu = false; onArchive(nb.index, true) },
                            )
                        }
                    }
                }
            },
            colors = if (nb.active) ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.secondaryContainer) else ListItemDefaults.colors(),
            modifier = Modifier.heightIn(min = 72.dp).clickable { onOpen(nb.index) }.testTag(Ids.OPEN_NOTEBOOK),
        )
    }
}
