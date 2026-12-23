package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.toggleable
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
import androidx.compose.foundation.layout.height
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
import androidx.compose.material.icons.filled.Check
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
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
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.FloatingActionButtonDefaults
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
    onShowOnly: (List<String>) -> Unit,
    onFilterOpen: (Boolean) -> Long,
    onCompose: () -> Unit,
    onLoadMore: () -> Unit,
    onRefresh: () -> Unit,
    onCopyAddress: () -> Unit,
    onShareAddress: (String) -> Unit,
    onBack: () -> Unit,
) {
    var receive by rememberSaveable { mutableStateOf(false) }
    val (filterOpen, setFilterOpen) = rememberShellFlag(view.filterExpanded, uniffi.graffito_ffi.ViewSection.HOME, onFilterOpen)
    val list = rememberLazyListState()
    LoadMoreEffect(list, ui.notes.size, view.notesTotal, view.notesMore, onLoadMore)
    val (refreshing, startRefresh) = rememberRefreshing(ui.netBusy)
    val anyExcluded = ui.senders.any { it.excluded }
    // No notes and no money yet: funding comes first, so Receive takes the weight and the write button gives it up.
    val unfunded = !ui.watchOnly && !anyExcluded && ui.notes.isEmpty() && knownEmpty(ui, view.balanceLine) && !otherWalletPays(ui)
    ScreenScaffold(
        Route.HOME, view.notebookTitle.ifEmpty { "Notes" }, onBack,
        floatingActionButton = {
            FloatingActionButton(
                onClick = onCompose, modifier = Modifier.testTag(Ids.COMPOSE_OPEN),
                containerColor = if (unfunded) MaterialTheme.colorScheme.surfaceContainerHigh else FloatingActionButtonDefaults.containerColor,
            ) {
                Icon(Icons.Filled.Edit, contentDescription = "Write a note")
            }
        },
    ) { pad ->
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = { startRefresh(); onRefresh() }, modifier = Modifier.fillMaxSize().padding(pad)) {
            LazyColumn(Modifier.fillMaxSize(), state = list, contentPadding = PaddingValues(bottom = 104.dp)) {
                item("balance") { BalanceCard(ui, view, unfunded, onReceive = { receive = true }) }
                if (ui.status.isNotEmpty()) item("status") { StatusLine(ui.status, Modifier.padding(horizontal = 16.dp)) }
                if (ui.senders.size > 1 || anyExcluded) item("senders") { FromChip(ui.senders, view.filterOnlyMode, ui.address) { setFilterOpen(true) } }
                if (ui.notes.isEmpty()) item("empty") {
                    if (anyExcluded) {
                        Column(Modifier.padding(horizontal = 16.dp, vertical = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                            Text(
                                "No notes to show. Every sender is hidden.",
                                style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                            )
                            FilledTonalButton(
                                onClick = { showAllSenders(ui.senders, onToggleSender) },
                                modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.TOGGLE_SENDER),
                            ) { Text("Show all senders") }
                        }
                    } else {
                        Text(
                            if (ui.watchOnly) "No notes on this address yet." else "No notes yet. Fund the address with Receive, then write one.",
                            Modifier.padding(16.dp), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                val keys = noteKeys(ui.notes)
                itemsIndexed(ui.notes, key = { i, _ -> keys[i] }) { i, n ->
                    NoteRow(i, n, onOpenNote, onOpenWeb)
                    HorizontalDivider()
                }
            }
        }
    }
    if (filterOpen && ui.senders.isNotEmpty()) SenderSheet(ui.senders, view.filterOnlyMode, ui.address, onToggleSender, onShowOnly, onClose = { setFilterOpen(false) })
    if (receive) ReceiveSheet(
        address = ui.address, qr = view.addressQr,
        onCopy = onCopyAddress, onShare = { onShareAddress(ui.address) }, onClose = { receive = false },
    )
}

/** Excluded senders back to shown: one ToggleSender each, none for senders already shown. */
private fun showAllSenders(senders: List<SenderItem>, onToggle: (String, Boolean) -> Unit) {
    for (s in senders) if (s.excluded) onToggle(s.key, false)
}

/**
 * Unique lazy-list keys for the note rows. A row's note id is not unique on its own: the own
 * record and a stale received twin share one until a full scan. The id plus a received/own
 * discriminator is the key; a repeat of that pair gets its index as a last resort.
 */
fun noteKeys(notes: List<NoteItem>): List<String> {
    val seen = HashSet<String>()
    return notes.mapIndexed { i, n ->
        val base = "${if (n.isOwn) "o" else "r"}-${n.id}"
        if (seen.add(base)) base else "$base#$i".also { seen.add(it) }
    }
}

/**
 * Pull in the next page of notes once the list scrolls near its end. One request per
 * (more, total) pair, so a filter change that alters either cannot strand the tail; nothing
 * is requested before the first layout has measured any item.
 */
@Composable
private fun LoadMoreEffect(state: LazyListState, count: Int, total: Int, more: Int, onLoadMore: () -> Unit) {
    var requested by remember { mutableStateOf<Pair<Int, Int>?>(null) }
    val nearEnd by remember {
        derivedStateOf {
            val info = state.layoutInfo
            info.totalItemsCount > 0 && (info.visibleItemsInfo.lastOrNull()?.index ?: 0) >= info.totalItemsCount - 3
        }
    }
    LaunchedEffect(nearEnd, more, total, count) {
        if (more > 0 && nearEnd && requested != (more to total)) { requested = more to total; onLoadMore() }
    }
}

/** The notebook holds nothing, and a scan has said so: before the first one the shell's line is "0 sats · block 0". */
private fun knownEmpty(ui: UiView, balanceLine: String): Boolean =
    !ui.netBusy && !ui.walletScanBusy && balanceLine.startsWith("0 sats · block ") && balanceLine != "0 sats · block 0"

/** Another wallet can pay for a note: an external one is chosen, or the spending wallet has coins or was not scanned yet. */
private fun otherWalletPays(ui: UiView): Boolean =
    ui.fundExternal || (ui.spendingCapable && ui.spendingEnabled && !ui.spendingBalanceLine.startsWith("0 sats"))

@Composable
private fun BalanceCard(ui: UiView, view: HomeView, unfunded: Boolean, onReceive: () -> Unit) {
    // At large font sizes, or when unfunded (Receive is then full width), the amount and the Receive button stack.
    val stacked = unfunded || androidx.compose.ui.platform.LocalDensity.current.fontScale >= 1.5f
    OutlinedCard(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
        val amount: @Composable (Modifier) -> Unit = { m ->
            Column(m, verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text("Balance", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                // The amount only; the shell appends the block height after " · ", which is not shown here.
                Text(view.balanceLine.substringBefore(" · "), Modifier.testTag(Ids.HOME_BALANCE), style = MaterialTheme.typography.headlineSmall)
                if (ui.watchOnly) {
                    Text(
                        "Watch-only: public notes only, signed on your external wallet. Private notes need the key.",
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
        val receive: @Composable (Modifier) -> Unit = { m ->
            val button = m.heightIn(min = 48.dp).testTag(Ids.HOME_ADDRESS)
            if (unfunded) Button(onClick = onReceive, modifier = button) { Text("Receive") }
            else FilledTonalButton(onClick = onReceive, modifier = button) { Text("Receive") }
        }
        if (stacked) {
            Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) { amount(Modifier.fillMaxWidth()); receive(Modifier.fillMaxWidth()) }
        } else {
            Row(Modifier.padding(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp)) { amount(Modifier.weight(1f)); receive(Modifier) }
        }
    }
}

/**
 * The one "From" chip. "From" while every sender is shown, "From: name" when exactly one is,
 * "From: N senders" for any other mix (so a sender that appears after "only Alice" was chosen is
 * counted, not hidden), "From: no senders" when all are excluded. While the shell's only-mode is
 * on ([onlyMode], set by "Only") the notebook's own key is always part of the selection, so it is
 * not counted: "Only: Alice". Opens [SenderSheet].
 */
@Composable
private fun FromChip(senders: List<SenderItem>, onlyMode: Boolean, ownKey: String, onClick: () -> Unit) {
    val hiddenCount = senders.count { it.excluded }
    // In only-mode the shell keeps the notebook's own notes shown, so the closed sheet says so.
    val own = if (onlyMode && hiddenCount > 0) " · your notes shown" else ""
    val hidden = when (hiddenCount) { 0 -> ""; 1 -> "1 sender hidden$own"; else -> "$hiddenCount senders hidden$own" }
    val shown = senders.filter { !it.excluded }
    val chosen = if (onlyMode) shown.filter { it.key != ownKey } else shown
    val label = when {
        shown.size == senders.size -> "From"
        shown.isEmpty() -> "From: no senders"
        onlyMode && chosen.size == 1 -> "Only: ${senderItemName(chosen[0])}"
        onlyMode && chosen.size > 1 -> "Only: ${chosen.size} senders"
        shown.size == 1 -> "From: ${senderItemName(shown[0])}"
        else -> "From: ${shown.size} senders"
    }
    androidx.compose.foundation.layout.FlowRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), itemVerticalAlignment = Alignment.CenterVertically) {
        // The M3 chip is 32 dp tall and brings its own 48 dp touch target.
        FilterChip(
            selected = shown.size != senders.size, onClick = onClick,
            label = { Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
            // An active filter shows the M3 selected look: tint and a leading check.
            leadingIcon = if (shown.size != senders.size) ({ Icon(Icons.Filled.Check, contentDescription = null, Modifier.size(18.dp)) }) else null,
            trailingIcon = { Icon(Icons.Filled.ArrowDropDown, contentDescription = null) },
            modifier = Modifier.testTag(Ids.FROM_CHIP),
        )
        if (hidden.isNotEmpty()) Text(hidden, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/**
 * "Show notes from": a modal bottom sheet with a search field and a checkbox per sender (checked =
 * shown). The first row is a tri-state "All senders" (on when all are shown, indeterminate when
 * some are, off when none; tapping it shows all). Rows do not close the sheet; Done, the scrim or
 * back does. The shell's filter is an exclusion list, so each tap sends one ToggleSender for the
 * sender whose state changes (contract request: a batch action). The checks are held locally as
 * well, because the shell may answer after the sheet has redrawn.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SenderSheet(senders: List<SenderItem>, onlyMode: Boolean, ownKey: String, onToggle: (String, Boolean) -> Unit, onShowOnly: (List<String>) -> Unit, onClose: () -> Unit) {
    var query by rememberSaveable { mutableStateOf("") }
    val excluded = remember { androidx.compose.runtime.mutableStateMapOf<String, Boolean>() }
    LaunchedEffect(senders) { for (s in senders) excluded[s.key] = s.excluded }
    fun isExcluded(s: SenderItem) = excluded[s.key] ?: s.excluded
    fun set(s: SenderItem, exclude: Boolean) { if (isExcluded(s) != exclude) { excluded[s.key] = exclude; onToggle(s.key, exclude) } }
    val shown = senders.count { !isExcluded(it) }
    val all = when (shown) {
        senders.size -> androidx.compose.ui.state.ToggleableState.On
        0 -> androidx.compose.ui.state.ToggleableState.Off
        else -> androidx.compose.ui.state.ToggleableState.Indeterminate
    }
    ModalBottomSheet(onDismissRequest = onClose, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true), modifier = Modifier.testTag(Ids.SENDER_SHEET)) {
        Column(Modifier.fillMaxWidth()) {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text("Show notes from", Modifier.weight(1f).padding(vertical = 8.dp), style = MaterialTheme.typography.headlineSmall)
                TextButton(onClick = onClose, modifier = Modifier.heightIn(min = 48.dp)) { Text("Done") }
            }
            androidx.compose.material3.OutlinedTextField(
                value = query, onValueChange = { query = it }, singleLine = true, placeholder = { Text("Search senders") },
                leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
                shape = androidx.compose.foundation.shape.RoundedCornerShape(28.dp),
                modifier = Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp),
            )
            LazyColumn(Modifier.fillMaxWidth()) {
                if (query.isBlank()) item("all") {
                    ListItem(
                        headlineContent = { Text("All senders") },
                        leadingContent = { androidx.compose.material3.TriStateCheckbox(state = all, onClick = null) },
                        modifier = Modifier.heightIn(min = 56.dp)
                            .clickable(role = androidx.compose.ui.semantics.Role.Checkbox) { if (all != androidx.compose.ui.state.ToggleableState.On) senders.forEach { set(it, false) } }
                            .testTag(Ids.TOGGLE_SENDER),
                    )
                }
                items(senders.filter { query.isBlank() || senderItemName(it).contains(query, ignoreCase = true) }, key = { it.key }) { s ->
                    val on = !isExcluded(s)
                    // In only-mode the shell always keeps the notebook's own notes shown (graffito-shell home.rs on_show_only_senders):
                    // that row is checked and fixed, and says why, so the sheet agrees with the "Only: …" chip and the list.
                    val fixed = onlyMode && s.key == ownKey
                    val addressName = isAddressLabel(s.label, s.key)
                    ListItem(
                        headlineContent = {
                            // A shortened address stays on one line, whatever the font size.
                            // At large font sizes the address is shortened further (6 + "…" + 4) instead of being cut a second time.
                            val large = androidx.compose.ui.platform.LocalDensity.current.fontScale >= 1.3f
                            val name = if (addressName && large) shortAddressCompact(s.key) else senderItemName(s)
                            Text(name, softWrap = !addressName, maxLines = if (addressName) 1 else 2, overflow = TextOverflow.Ellipsis)
                        },
                        supportingContent = if (fixed) ({ Text(if (s.sub.isNotEmpty()) "${s.sub} · always shown with Only" else "Always shown with Only") }) else if (s.sub.isNotEmpty()) ({ Text(s.sub) }) else null,
                        leadingContent = { androidx.compose.material3.Checkbox(checked = on, onCheckedChange = null, enabled = !fixed) },
                        // "Only" shows this sender and hides the rest in one step (the shell keeps the own notes shown).
                        trailingContent = {
                            val name = senderItemName(s)
                            TextButton(
                                onClick = { onShowOnly(listOf(s.key)) },
                                modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SHOW_ONLY_SENDERS).semantics { contentDescription = "Show only $name" },
                            ) { Text("Only") }
                        },
                        modifier = Modifier.heightIn(min = 56.dp)
                            .toggleable(value = on, enabled = !fixed, role = androidx.compose.ui.semantics.Role.Checkbox) { set(s, !it) }
                            .testTag(Ids.TOGGLE_SENDER),
                    )
                }
            }
        }
    }
}

@Composable
private fun NoteRow(index: Int, n: NoteItem, onOpen: (String) -> Unit, onWeb: (String) -> Unit) {
    // Sender and time come from the row's structured fields; then Private or Public. No block number.
    val who = senderName(n.senderKind, n.senderLabel, n.senderAddress)
    val time = formatNoteTime(n.timeUnix)
    val overline = listOf(who, time, if (n.isPrivateNote) "Private" else "Public").filter { it.isNotEmpty() }.joinToString(" · ")
    Box(Modifier.fillMaxWidth().testTag(Ids.homeNoteRow(index))) {
        ListItem(
            // Two lines at most, so the visibility word is never cut at the largest font size.
            overlineContent = { Text(overline, maxLines = 2, overflow = TextOverflow.Ellipsis) },
            headlineContent = {
                if (n.isLockedNote) {
                    // The shell's title for a locked note is a hint; the row shows a lock and "Locked note".
                    Row(Modifier.testTag(Ids.homeNoteText(index)), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        Icon(Icons.Filled.Lock, contentDescription = null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text("Locked note", style = MaterialTheme.typography.bodyLarge)
                    }
                } else {
                    // The one-line preview; the full text is on the note screen.
                    Text(n.bodyPreview.ifEmpty { n.title }, Modifier.testTag(Ids.homeNoteText(index)), maxLines = 3, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.bodyLarge)
                }
            },
            supportingContent = {
                Text(statusWord(n.status), Modifier.testTag(Ids.homeNoteStatus(index)), style = MaterialTheme.typography.labelMedium, color = statusColor(n.status))
            },
            trailingContent = if (n.webUrl.isNotEmpty()) ({
                IconButton(onClick = { onWeb(n.webUrl) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OPEN_NOTE_WEB_URL)) {
                    Icon(com.byteapps.graffito.ui.OpenInBrowserIcon, contentDescription = openLinkLabel(LinkTarget.WEB_VIEWER))
                }
            }) else null,
            modifier = Modifier.heightIn(min = 72.dp).clickable { onOpen(n.id) }.testTag(Ids.OPEN_NOTE),
        )
    }
}

/** The one status colour (note detail dot, list rows, activity): confirmed = primary, pending = tertiary, orphaned or dropped = error. No orange. */
@Composable
fun statusColor(status: uniffi.graffito_shell.NoteStatus) = when (status) {
    uniffi.graffito_shell.NoteStatus.CONFIRMED -> MaterialTheme.colorScheme.primary
    uniffi.graffito_shell.NoteStatus.PENDING -> MaterialTheme.colorScheme.tertiary
    uniffi.graffito_shell.NoteStatus.ORPHANED, uniffi.graffito_shell.NoteStatus.DROPPED -> MaterialTheme.colorScheme.error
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
            QrCode(qr, 248.dp, description = "QR code of your receive address")
            // Copy sends it unspaced.
            GroupedAddress(address, Modifier.fillMaxWidth(), textAlign = androidx.compose.ui.text.style.TextAlign.Center)
            Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                FilledTonalButton(onClick = onCopy, modifier = Modifier.weight(1f).heightIn(min = 48.dp).testTag(Ids.COPY_TEXT)) { Text("Copy") }
                Button(onClick = onShare, modifier = Modifier.weight(1f).heightIn(min = 48.dp)) { Text("Share") }
            }
        }
    }
}
