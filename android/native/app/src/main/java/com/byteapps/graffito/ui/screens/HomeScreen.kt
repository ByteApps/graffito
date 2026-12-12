package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import com.byteapps.graffito.ui.rememberShellFlag
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ArrowDropDown
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.DateRange
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Share
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Badge
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeFloatingActionButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.QrCode
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.HomeView
import uniffi.graffito_shell.NoteItem
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SenderItem
import uniffi.graffito_shell.UiView

/**
 * One notebook's notes (Notes tab). Balance card with a Receive button, a row
 * of sender filter chips, the notes as [ListItem]s, pull-to-refresh, a large
 * Compose FAB; Receive opens a [ModalBottomSheet] with the address QR.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HomeScreen(
    ui: UiView,
    view: HomeView,
    onOpenNote: (String) -> Unit,
    onOpenWeb: (String) -> Unit,
    onToggleSender: (String, Boolean) -> Unit,
    onFilterOpen: (Boolean) -> Unit,
    onCompose: () -> Unit,
    onLoadMore: () -> Unit,
    onRefresh: () -> Unit,
    onActivity: () -> Unit,
    onCopyAddress: () -> Unit,
    onShareAddress: (String) -> Unit,
    onBack: () -> Unit,
) {
    var receive by rememberSaveable { mutableStateOf(false) }
    val (filterOpen, setFilterOpen) = rememberShellFlag(view.filterExpanded, onFilterOpen, snapshot = view)
    val list = rememberLazyListState()
    LoadMoreEffect(list, ui.notes.size, view.notesMore, onLoadMore)
    ScreenScaffold(
        Route.HOME, view.notebookTitle.ifEmpty { "Notes" }, onBack,
        actions = {
            IconButton(onClick = onRefresh, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.REFRESH)) {
                Icon(Icons.Filled.Refresh, contentDescription = "Sync")
            }
            IconButton(onClick = onActivity, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OPEN_ACTIVITY)) {
                Icon(Icons.Filled.DateRange, contentDescription = "Transactions")
            }
        },
        floatingActionButton = {
            LargeFloatingActionButton(onClick = onCompose, modifier = Modifier.testTag(Ids.COMPOSE_OPEN)) {
                Icon(Icons.Filled.Edit, contentDescription = "Write a note", modifier = Modifier.size(36.dp))
            }
        },
    ) { pad ->
        PullToRefreshBox(isRefreshing = ui.netBusy, onRefresh = onRefresh, modifier = Modifier.fillMaxSize().padding(pad)) {
            LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(bottom = 120.dp)) {
                item("balance") { BalanceCard(ui, view, onReceive = { receive = true }) }
                if (ui.status.isNotEmpty()) item("status") { StatusLine(ui.status, Modifier.padding(horizontal = 16.dp)) }
                if (ui.senders.size > 1) item("senders") { FromChip(ui.senders, view.hiddenSendersLabel) { setFilterOpen(true) } }
                if (ui.notes.isNotEmpty() && ui.notes.first().badge == "pending" && !ui.notes.first().meta.startsWith("received")) {
                    item("published") { PublishedBanner() }
                }
                if (ui.notes.isEmpty()) item("empty") {
                    Text(
                        if (ui.watchOnly) "No notes on this address yet." else "No notes yet. Fund the address with Receive, then write one.",
                        Modifier.padding(16.dp), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else if (view.notesTotal > ui.notes.size) item("count") {
                    Text(
                        "Notes · ${view.notesTotal}", Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                        style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                itemsIndexed(ui.notes, key = { _, n -> "note-${n.id}" }) { i, n ->
                    NoteRow(i, n, onOpenNote, onOpenWeb)
                    HorizontalDivider()
                }
            }
        }
    }
    if (filterOpen && ui.senders.size > 1) SenderSheet(ui.senders, onToggleSender, onClose = { setFilterOpen(false) })
    if (receive) ReceiveSheet(
        address = ui.address, qr = view.addressQr,
        onCopy = onCopyAddress, onShare = { onShareAddress(ui.address) }, onClose = { receive = false },
    )
}

/** Pull in the next page of notes once the list scrolls near its end, once per `notesMore` value. */
@Composable
private fun LoadMoreEffect(state: LazyListState, count: Int, more: Int, onLoadMore: () -> Unit) {
    var requested by remember { mutableIntStateOf(-1) }
    val nearEnd by remember { derivedStateOf { (state.layoutInfo.visibleItemsInfo.lastOrNull()?.index ?: 0) >= state.layoutInfo.totalItemsCount - 3 } }
    LaunchedEffect(nearEnd, more, count) {
        if (more > 0 && more != requested && nearEnd) { requested = more; onLoadMore() }
    }
}

@Composable
private fun BalanceCard(ui: UiView, view: HomeView, onReceive: () -> Unit) {
    OutlinedCard(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
        Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("BALANCE", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                // One Text node: the amount large, the block height after it small.
                val line = view.balanceLine
                val head = line.substringBefore(" · ")
                Text(
                    buildAnnotatedString {
                        withStyle(SpanStyle(fontSize = 22.sp)) { append(head) }
                        if (line.length > head.length) withStyle(SpanStyle(fontSize = 13.sp, color = MaterialTheme.colorScheme.onSurfaceVariant)) { append(line.substring(head.length)) }
                    },
                    Modifier.testTag(Ids.HOME_BALANCE),
                )
                if (ui.watchOnly) {
                    Text(
                        "Watch-only: public notes only, signed on your external wallet. Private notes need the key.",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            FilledTonalButton(onClick = onReceive, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.HOME_ADDRESS)) { Text("Receive") }
        }
    }
}

/** The one "From" chip: "From" when every sender is shown, "From: name" when one is, opens [SenderSheet]. */
@Composable
private fun FromChip(senders: List<SenderItem>, hidden: String, onClick: () -> Unit) {
    val shown = senders.filter { !it.excluded }
    val label = when {
        shown.size == senders.size -> "From"
        shown.size == 1 -> "From: ${shown[0].label}"
        else -> "From: ${shown.size} senders"
    }
    Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        FilterChip(
            selected = shown.size != senders.size, onClick = onClick,
            label = { Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            trailingIcon = { Icon(Icons.Filled.ArrowDropDown, contentDescription = null) },
            modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.TOGGLE_SENDER),
        )
        if (hidden.isNotEmpty()) Text(hidden, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/**
 * "Show notes from": a modal bottom sheet with a search field and the sender list (All senders first).
 * The shell's filter is an exclusion list per sender; choosing one sender excludes the others.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SenderSheet(senders: List<SenderItem>, onToggle: (String, Boolean) -> Unit, onClose: () -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    fun pick(only: String?) {
        for (s in senders) {
            val exclude = only != null && s.key != only
            if (s.excluded != exclude) onToggle(s.key, exclude)
        }
        onClose()
    }
    val allShown = senders.none { it.excluded }
    val soleShown = senders.singleOrNull { !it.excluded }?.key
    ModalBottomSheet(onDismissRequest = onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), modifier = Modifier.testTag(Ids.SENDER_SHEET)) {
        Column(Modifier.fillMaxWidth()) {
            Text("Show notes from", Modifier.padding(horizontal = 16.dp, vertical = 8.dp), style = MaterialTheme.typography.headlineSmall)
            androidx.compose.material3.OutlinedTextField(
                value = query, onValueChange = { query = it }, singleLine = true, placeholder = { Text("Search senders") },
                leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
                shape = androidx.compose.foundation.shape.RoundedCornerShape(28.dp),
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            )
            LazyColumn(Modifier.fillMaxWidth()) {
                if (query.isBlank()) item("all") {
                    SenderOption("All senders", allShown) { pick(null) }
                }
                items(senders.filter { query.isBlank() || it.label.contains(query, ignoreCase = true) }, key = { it.key }) { s ->
                    SenderOption(s.label, soleShown == s.key, sub = s.sub) { pick(s.key) }
                }
            }
        }
    }
}

@Composable
private fun SenderOption(label: String, selected: Boolean, sub: String = "", onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(label, maxLines = 2, overflow = TextOverflow.Ellipsis) },
        supportingContent = if (sub.isNotEmpty()) ({ Text(sub) }) else null,
        leadingContent = { androidx.compose.material3.RadioButton(selected = selected, onClick = null) },
        modifier = Modifier.heightIn(min = 56.dp).selectable(selected = selected, role = androidx.compose.ui.semantics.Role.RadioButton, onClick = onClick).testTag(Ids.TOGGLE_SENDER),
    )
}

@Composable
private fun PublishedBanner() {
    Surface(
        Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp), shape = RoundedCornerShape(8.dp),
        color = MaterialTheme.colorScheme.inverseSurface, contentColor = MaterialTheme.colorScheme.inverseOnSurface,
    ) { Text("Note published. It's pending until confirmed.", Modifier.padding(horizontal = 16.dp, vertical = 14.dp), style = MaterialTheme.typography.bodyMedium) }
}

@Composable
private fun NoteRow(index: Int, n: NoteItem, onOpen: (String) -> Unit, onWeb: (String) -> Unit) {
    Box(Modifier.fillMaxWidth().testTag(Ids.homeNoteRow(index))) {
        ListItem(
            overlineContent = { Text(n.meta, maxLines = 2, overflow = TextOverflow.Ellipsis) },
            headlineContent = {
                Text(n.title, Modifier.testTag(Ids.homeNoteText(index)), maxLines = 3, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyLarge)
            },
            supportingContent = {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (n.private) Icon(Icons.Filled.Lock, contentDescription = "Private", Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(n.badge, Modifier.testTag(Ids.homeNoteStatus(index)), style = MaterialTheme.typography.labelMedium, color = statusColor(n.badge))
                    if (n.locked) Badge(containerColor = MaterialTheme.colorScheme.tertiaryContainer, contentColor = MaterialTheme.colorScheme.onTertiaryContainer) { Text("locked") }
                }
            },
            trailingContent = if (n.webUrl.isNotEmpty()) ({
                IconButton(onClick = { onWeb(n.webUrl) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OPEN_NOTE_WEB_URL)) {
                    Icon(Icons.Filled.Share, contentDescription = "Open in web viewer")
                }
            }) else null,
            modifier = Modifier.heightIn(min = 72.dp).clickable { onOpen(n.id) }.testTag(Ids.OPEN_NOTE),
        )
    }
}

/** Confirmed reads as the success colour, pending as plain, anything else as an error. */
@Composable
fun statusColor(status: String) = when (status) {
    "confirmed" -> MaterialTheme.colorScheme.tertiary
    "pending", "dropped" -> MaterialTheme.colorScheme.onSurfaceVariant
    else -> MaterialTheme.colorScheme.error
}

/** The Receive bottom sheet: what it is for, the address QR, the address, Copy, Share, Close. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ReceiveSheet(address: String, qr: uniffi.graffito_shell.QrMatrix, onCopy: () -> Unit, onShare: () -> Unit, onClose: () -> Unit) {
    ModalBottomSheet(onDismissRequest = onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), modifier = Modifier.testTag(Ids.MODAL_QR_ZOOM)) {
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp, vertical = 8.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(14.dp),
        ) {
            Text("Receive", Modifier.fillMaxWidth(), style = MaterialTheme.typography.headlineSmall)
            Text(
                "Each note costs a small network fee. Send bitcoin to this address and your balance updates automatically.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            QrCode(qr, 220.dp, Modifier.clip(RoundedCornerShape(16.dp)), description = "QR code of your receive address")
            // The address in groups of four so it can be read and checked aloud; Copy sends it unspaced.
            Text(
                address.chunked(4).joinToString(" "), Modifier.fillMaxWidth(), textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                style = MaterialTheme.typography.bodyMedium.copy(fontFamily = androidx.compose.ui.text.font.FontFamily.Monospace, lineHeight = 22.sp),
            )
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                FilledTonalButton(onClick = onCopy, modifier = Modifier.weight(1f).heightIn(min = 48.dp).testTag(Ids.COPY_TEXT)) { Text("Copy") }
                Button(onClick = onShare, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text("Share") }
            }
        }
    }
}
