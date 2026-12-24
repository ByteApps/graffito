package com.byteapps.graffito.ui.screens

import com.byteapps.graffito.ui.MainExtendedFab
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
import androidx.compose.material.icons.filled.Search
import androidx.compose.runtime.saveable.rememberSaveable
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
    onShowArchived: (Boolean) -> Long,
    onRefresh: () -> Unit,
) {
    val (showArchived, setShowArchived) = rememberShellFlag(view.showArchived, uniffi.graffito_ffi.ViewSection.NOTEBOOKS, onShowArchived)
    val (refreshing, startRefresh) = rememberRefreshing(ui.netBusy)
    val list = androidx.compose.foundation.lazy.rememberLazyListState()
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    // The extended FAB shrinks to its icon once the list scrolls or the font is large, so it never covers a row.
    val compactFab = list.canScrollBackward || androidx.compose.ui.platform.LocalDensity.current.fontScale >= 1.5f
    val shownNotebooks = if (query.isBlank()) ui.notebooks else ui.notebooks.filter { it.name.contains(query, ignoreCase = true) || it.snippet.contains(query, ignoreCase = true) }
    ScreenScaffold(
        Route.NOTEBOOKS, "Notebooks", onBack = null,
        actions = {
            // Search filters the notebook names here; pull down to sync.
            IconButton(onClick = { searching = !searching; if (!searching) query = "" }, modifier = Modifier.heightIn(min = 48.dp)) {
                Icon(Icons.Filled.Search, contentDescription = "Search notebooks")
            }
        },
        floatingActionButton = {
            if (view.canCreateNotebook) {
                MainExtendedFab(
                    onClick = onCreate, icon = { Icon(Icons.Filled.Add, contentDescription = "New notebook") },
                    text = { Text("New notebook") }, expanded = !compactFab, modifier = Modifier.testTag(Ids.CREATE_NOTEBOOK),
                )
            }
        },
    ) { pad ->
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = { startRefresh(); onRefresh() }, modifier = Modifier.fillMaxSize().padding(pad)) {
            LazyColumn(Modifier.fillMaxSize().padding(horizontal = rowInset()), state = list, contentPadding = PaddingValues(bottom = 88.dp)) {
                if (searching) item("search") {
                    androidx.compose.material3.OutlinedTextField(
                        value = query, onValueChange = { query = it }, singleLine = true, placeholder = { Text("Search notebooks") },
                        leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
                        shape = androidx.compose.foundation.shape.RoundedCornerShape(28.dp),
                        modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
                    )
                }
                if (ui.status.isNotEmpty()) item("status") { StatusLine(ui.status, Modifier.padding(horizontal = 16.dp, vertical = 8.dp)) }
                if (shownNotebooks.isEmpty()) item("empty") {
                    Text(
                        when {
                            query.isNotBlank() -> "No notebook matches that search."
                            view.archivedToggleLabel.isNotEmpty() -> "All notebooks are archived."
                            view.canCreateNotebook -> "No notebooks yet. Create one to start writing."
                            else -> "No notebooks yet."
                        },
                        Modifier.padding(16.dp), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                items(shownNotebooks, key = { "nb-${it.index}" }) { nb ->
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
                        supportingContent = { Text(notebookStats(nb.meta), maxLines = 2, overflow = TextOverflow.Ellipsis) },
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
                    if (nb.snippet.isNotEmpty()) Text(notebookPreview(nb.snippet), maxLines = 2, overflow = TextOverflow.Ellipsis)
                    Text(
                        notebookStats(nb.meta), Modifier.testTag(Ids.notebookRowBalance(nb.index)), style = MaterialTheme.typography.bodySmall,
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
            modifier = Modifier.heightIn(min = 72.dp).clickable { onOpen(nb.index) }.testTag(Ids.OPEN_NOTEBOOK),
        )
    }
}

/** "bcrt1qabc…f4d2 · 184,220 sats · 6 notes" -> "184,220 sats · 6 notes": the address is not shown on the list. */
fun notebookStats(meta: String): String {
    val parts = meta.split(" · ")
    return if (parts.size >= 3) parts.drop(1).joinToString(" · ") else meta
}

/** The shell's placeholder for an unreadable latest note reads as plain words. */
fun notebookPreview(snippet: String): String = if (snippet == "(encrypted)") "Private note" else snippet
