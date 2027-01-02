package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Badge
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.sp
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.MainExtendedFab
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.WalletIcon
import com.byteapps.graffito.ui.screens.PinnedBar
import com.byteapps.graffito.ui.screens.PinnedStatus
import com.byteapps.graffito.ui.screens.StatusLine
import com.byteapps.graffito.ui.screens.rememberRefreshing
import com.byteapps.graffito.ui.screens.rowInset
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkNew
import uniffi.graffito_shell.NbkNotReadable
import uniffi.graffito_shell.NbkRow
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkWhyNoNew
import uniffi.graffito_shell.Route

/**
 * "Notebooks": a row for each notebook, the archived ones under a row that opens them, and "New notebook" as the main
 * action. While there can be none, the button is off in a pinned bar, under the reason; at a large font the reason is
 * the last item of the list instead, so that the bar does not take the screen.
 *
 * [status]: the shell's message for this screen, over the notice of the list itself.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NbkListScreen(status: String, view: NbkListView, dispatch: (Action) -> Unit) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    // Sent whenever the list is shown.
    LaunchedEffect(Unit) { send(NbkAction.RefreshList) }
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    var showArchived by rememberSaveable { mutableStateOf(false) }
    val list = rememberLazyListState()
    // The list keeps its first row in place, so a message that comes over it would be out of sight.
    // No state, so a write draws nothing again. Right only because [status] comes in as a parameter.
    val shown = remember { arrayOf("") }
    SideEffect {
        val atTop = list.firstVisibleItemIndex == 0 && list.firstVisibleItemScrollOffset == 0
        if (status != shown[0] && status.isNotEmpty() && atTop) list.requestScrollToItem(0)
        shown[0] = status
    }
    val busy = view.status is NbkStatus.Searching
    val (refreshing, startRefresh) = rememberRefreshing(busy)
    val ready = view.newNotebook is NbkNew.Ready
    // The shell makes one only while it is ready. A search makes it wait, as after each rotation; all else ends the question.
    val soon = view.newNotebook == NbkNew.Refused(NbkWhyNoNew.STILL_SEARCHING)
    var naming by rememberAsked(ready || soon)
    val large = LocalDensity.current.fontScale >= 1.5f
    val compactFab = list.canScrollBackward || large
    val rows = view.rows.filter { it.name.contains(query, ignoreCase = true) || it.snippet.contains(query, ignoreCase = true) }
    ScreenScaffold(
        Route.NBK_LIST, "Notebooks", onBack = null, compact = true,
        actions = {
            IconButton(onClick = { send(NbkAction.AllBitcoin) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_ALL_BITCOIN)) {
                Icon(WalletIcon, contentDescription = "Bitcoin of all notebooks")
            }
            IconButton(onClick = { searching = !searching; if (!searching) query = "" }, modifier = Modifier.heightIn(min = 48.dp)) {
                Icon(Icons.Filled.Search, contentDescription = "Search notebooks")
            }
        },
        floatingActionButton = {
            if (ready) MainExtendedFab(
                onClick = { naming = true }, icon = { Icon(Icons.Filled.Add, contentDescription = if (compactFab) "New notebook" else null) },
                text = { Text("New notebook") }, expanded = !compactFab, modifier = Modifier.testTag(Ids.NBK_CREATE),
            )
        },
        bottomBar = { if (!ready) NewNotebookBar(view, showsReason = !large) },
    ) { pad ->
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = { startRefresh(); send(NbkAction.RefreshList) }, modifier = Modifier.fillMaxSize().padding(pad)) {
            LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(bottom = if (ready) 96.dp else 8.dp)) {
                if (searching) item("search") {
                    OutlinedTextField(
                        value = query, onValueChange = { query = it }, singleLine = true, placeholder = { Text("Search notebooks") },
                        leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
                        shape = androidx.compose.foundation.shape.CircleShape,
                        modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 8.dp),
                    )
                }
                if (status.isNotEmpty()) item("status") {
                    StatusLine(status, Modifier.padding(horizontal = screenMargin(), vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite })
                }
                val notice = view.notice
                if (!notice.isEmpty()) item("notice") {
                    val button = { wayOutAction(notice.wayOut, null)?.let(dispatch); Unit }
                    if (view.rows.isEmpty()) NbkNoticeBlock(notice, Ids.NBK_STATUS, wayOutTag(notice.wayOut, null), busy, button)
                    else Box(IN_A_LIST) { NbkNoticeCard(notice, Ids.NBK_STATUS, wayOutTag(notice.wayOut, null), busy, button) }
                }
                val none = if (view.rows.isEmpty()) view.emptyText else if (rows.isEmpty()) "No notebook matches that search." else ""
                if (none.isNotEmpty()) item("empty") {
                    Text(
                        none, Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 24.dp), textAlign = TextAlign.Center,
                        style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                items(rows, key = { "nbk-${it.number}" }) { row ->
                    NbkListRow(row, rowStatusLine(row, view), archived = false, send)
                    HorizontalDivider()
                }
                if (view.archived.isNotEmpty()) item("archived") {
                    ListItem(
                        headlineContent = { Text("Archived") },
                        trailingContent = {
                            Icon(
                                if (showArchived) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
                                contentDescription = if (showArchived) "Hide archived" else "Show archived",
                            )
                        },
                        modifier = Modifier.padding(horizontal = rowInset()).heightIn(min = 56.dp).clickable { showArchived = !showArchived },
                    )
                }
                if (showArchived) items(view.archived, key = { "arch-${it.number}" }) { row ->
                    NbkListRow(row, rowStatusLine(row, view), archived = true, send)
                    HorizontalDivider()
                }
                if (!ready && large && view.newText.isNotEmpty()) item("new-reason") {
                    Text(
                        view.newText, Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 8.dp).testTag(Ids.NBK_NEW_REASON),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
        }
    }
    if (naming && (ready || soon)) NbkNameDialog(
        "New notebook", if (soon) view.newText else "", "Create", Ids.NBK_CREATE, allowEmpty = true, waits = soon,
        onConfirm = { naming = false; send(NbkAction.Create(it)) }, onDismiss = { naming = false },
    )
}

@Composable
private fun NewNotebookBar(view: NbkListView, showsReason: Boolean) {
    PinnedBar {
        Column {
            if (showsReason) PinnedStatus(view.newText, tag = Ids.NBK_NEW_REASON)
            MainButton(
                onClick = {}, enabled = false,
                modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp).heightIn(min = 48.dp).testTag(Ids.NBK_CREATE),
            ) {
                if (view.newNotebook is NbkNew.Making) CircularProgressIndicator(Modifier.padding(end = 8.dp).size(with(LocalDensity.current) { 18.sp.toDp() }), color = LocalContentColor.current, strokeWidth = with(LocalDensity.current) { 2.sp.toDp() })
                Text("New notebook", textAlign = TextAlign.Center)
            }
        }
    }
}

/** "24,300 sats · 12 notes": at a large font it breaks between the two, and the highest amount also before "sats", not inside a number. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun BitcoinAndNotes(line: String) {
    val parts = line.split(" · ")
    FlowRow(horizontalArrangement = Arrangement.spacedBy(with(LocalDensity.current) { 4.sp.toDp() })) {
        parts.forEachIndexed { i, part -> Text(if (i < parts.lastIndex) "$part ·" else part, style = MaterialTheme.typography.bodySmall) }
    }
}

/** One notebook. A long name and the preview of the newest note are cut short; the rest wraps. */
@Composable
private fun NbkListRow(row: NbkRow, statusLine: String, archived: Boolean, send: (NbkAction) -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val unread = row.unread ?: 0u
    val badge: @Composable () -> Unit = {
        if (unread > 0u) Badge(Modifier.semantics { contentDescription = "$unread unread" }) { Text(if (unread > 999u) "999+" else "$unread") }
    }
    // At a large font the badge stands beside the name, so that the lines under it reach to the menu.
    val large = LocalDensity.current.fontScale >= 1.5f
    Box(Modifier.fillMaxWidth().padding(horizontal = rowInset()).testTag(Ids.nbkRow(row.number))) {
        ListItem(
            headlineContent = {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    Text(row.name, Modifier.weight(1f), style = MaterialTheme.typography.titleMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    if (large) badge()
                }
            },
            supportingContent = {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    if (row.snippet.isNotEmpty()) Text(row.snippet, maxLines = 2, overflow = TextOverflow.Ellipsis)
                    BitcoinAndNotes(row.line)
                    if (statusLine.isNotEmpty()) NbkWarningLine(
                        statusLine, if (row.status == NbkStatus.NotReadable(NbkNotReadable.LOCKED)) Icons.Filled.Lock else Icons.Filled.Warning,
                    )
                    if (archived) TextButton(
                        onClick = { send(NbkAction.Archive(row.number, false)) },
                        modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_ARCHIVE),
                        contentPadding = PaddingValues(0.dp),
                    ) { Text("Restore") }
                }
            },
            trailingContent = {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                    if (!large) badge()
                    if (!archived) Box {
                        IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                            Icon(Icons.Filled.MoreVert, contentDescription = "Notebook options")
                        }
                        DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                            DropdownMenuItem(
                                text = { Text("Rename") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_RENAME),
                                onClick = { menu = false; send(NbkAction.RenameStart(row.number)) },
                            )
                            DropdownMenuItem(
                                text = { Text("Archive") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_ARCHIVE),
                                onClick = { menu = false; send(NbkAction.Archive(row.number, true)) },
                            )
                        }
                    }
                }
            },
            modifier = Modifier.heightIn(min = 72.dp).clickable { send(NbkAction.Open(row.number)) }.testTag(Ids.NBK_OPEN),
        )
    }
}
