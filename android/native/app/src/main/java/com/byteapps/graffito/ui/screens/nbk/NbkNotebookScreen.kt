package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Badge
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.ModalBottomSheetProperties
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.LocalOverlaySecurity
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.MainFab
import com.byteapps.graffito.ui.PublicIcon
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.GroupedAddress
import com.byteapps.graffito.ui.screens.MonoText
import com.byteapps.graffito.ui.screens.rememberRefreshing
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkClosed
import uniffi.graffito_shell.NbkFrom
import uniffi.graffito_shell.NbkGiveUp
import uniffi.graffito_shell.NbkKind
import uniffi.graffito_shell.NbkNotReadable
import uniffi.graffito_shell.NbkNote
import uniffi.graffito_shell.NbkOffer
import uniffi.graffito_shell.NbkPaid
import uniffi.graffito_shell.NbkPlace
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkStops
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWaiting
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.Route

/**
 * One notebook: what it has, what the owner has to look at, and its notes, the newest first, with "Write a note" as the
 * floating button. While a private note is open on it, the page and every dialog over it are kept out of screenshots.
 *
 * [leaving]: the page is animating away. The shell has closed the private texts in [view] by then, so the page draws what
 * it last showed ([rememberDrawn]), and nothing on it does anything. If it was kept out of screenshots, it stays so until it
 * is gone, also when the text goes first: the window would be open again before the frame without the text is on the screen.
 */
@Composable
fun NbkNotebookScreen(view: NbkView, place: NbkListPlace, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { mayStillShow(it, view) }, isPrivate = { it.showsPrivateText }) { drawn ->
        NotebookPage(drawn, place, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
    }

/**
 * How far the notes of the notebook [number] were scrolled when one was opened: its page is gone meanwhile, and comes back here. It is held above the
 * pages, and has nothing of a note in it. The name of the notebook, which can stand over the list, is not counted: it comes only once the page
 * is drawn.
 */
class NbkListPlace(private var number: UInt? = null, private var item: Int = 0, private var offset: Int = 0) {
    fun keep(number: UInt, item: Int, offset: Int) { this.number = number; this.item = item; this.offset = offset }

    fun forget() { number = null }

    /** The first item in view and how much of it is above. */
    fun of(number: UInt): Pair<Int, Int> = if (this.number == number) item to offset else 0 to 0

    companion object {
        val Saver = listSaver<NbkListPlace, Int>(
            save = { listOf(it.number?.toInt() ?: -1, it.item, it.offset) },
            restore = { (number, item, offset) -> NbkListPlace(number.takeIf { it >= 0 }?.toUInt(), item, offset) },
        )
    }
}

/**
 * Whether a page that is leaving may still draw [last], now that the shell has [live]. The shell's state decides: a lock,
 * and the opening after it, make the notebook one that cannot be read, and after an erase, or with another wallet or
 * network, it is not there. Leaving alone closes the texts of the same notes and changes nothing else.
 *
 * A lock and the opening after it can come as one change. Then the texts are closed as after leaving, but no server was
 * asked since ([NbkStatus.NotAsked]), and without that there was no text to show.
 */
internal fun mayStillShow(last: NbkView, live: NbkView): Boolean {
    val open = last.notes.filter { it.kind is NbkKind.Private && it.closed == null }.map { it.id }
    return live.status !is NbkStatus.NotReadable && live.number == last.number && live.name == last.name &&
        live.notes.map { it.id }.containsAll(last.notes.map { it.id }) &&
        live.notes.filter { it.closed == NbkClosed.NOT_YET }.map { it.id }.containsAll(open) &&
        (open.isEmpty() || live.status !is NbkStatus.NotAsked)
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun NotebookPage(view: NbkView, place: NbkListPlace, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    var menu by remember { mutableStateOf(false) }
    var titleCut by remember(view.name) { mutableStateOf(false) }
    val notes = remember(view.number) { place.of(view.number) }.let { (item, offset) -> rememberLazyListState(item, offset) }
    // Used once: after writing a note the page begins at the top again, where that note is.
    if (!leaving) LaunchedEffect(view.number) { place.forget() }
    val sendFromRow = { a: NbkAction ->
        if (a is NbkAction.OpenNote) {
            val first = notes.firstVisibleItemIndex - (if (titleCut) 1 else 0)
            place.keep(view.number, first.coerceAtLeast(0), if (first < 0) 0 else notes.firstVisibleItemScrollOffset)
        }
        send(a)
    }
    // What a question is about is fixed when it is asked, so the answer is about what was seen.
    val stillWaits = { asked: NbkWaiting -> view.waiting.any { it.id == asked.id } }
    var givingUp by rememberAskedAbout(stillWaits)
    val missing = view.missing
    val canLetGo = { asked: LetGoQuestion -> missing.canLetGo && asked.steps == missing.steps && asked.cards == missing.cards.map { it.key } }
    var lettingGo by rememberAskedAbout(canLetGo)
    val nameCard = view.waitsFor.map { it.notice }.firstOrNull { it.wayOut == NbkWayOut.NAME_CARD }
    var naming by rememberAsked(nameCard != null)
    var lookingAtLost by rememberAsked(view.lost.isNotEmpty())
    val busy = view.status is NbkStatus.Searching
    // Its files are being opened: a bar as while it is searched, but not something a pull would end.
    val working = busy || view.status == NbkStatus.NotReadable(NbkNotReadable.OPENING)
    val (refreshing, startRefresh) = rememberRefreshing(busy)
    val block = if (!view.notice.isEmpty()) view.notice else view.empty
    val centred = view.notes.isEmpty() && !block.isEmpty()
    val blockAdds = centred && block.wayOut == NbkWayOut.ADD_BITCOIN
    // Writing needs a notebook that was read. The button is quiet while nothing can be sent.
    val canWrite = view.sats != null && view.status !is NbkStatus.NotReadable
    val quiet = view.waitsFor.any { it.stops == NbkStops.EVERYTHING } || (view.notes.isEmpty() && view.sats == 0uL)

    fun wayOut(way: NbkWayOut) {
        when (way) {
            NbkWayOut.LOOK_AT_LOST -> lookingAtLost = true
            NbkWayOut.NAME_CARD -> naming = true
            else -> wayOutAction(way, view.number)?.let(dispatch)
        }
    }

    ScreenScaffold(
        Route.NBK_NOTEBOOK, view.name, onBack, compact = true, onTitleCut = { titleCut = it },
        actions = {
            IconButton(onClick = { send(NbkAction.OwnCard) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_OWN_CARD)) {
                Icon(ContactCardIcon, contentDescription = "My contact card")
            }
            Box {
                IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                    Icon(Icons.Filled.MoreVert, contentDescription = "Notebook options")
                }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(
                        text = { Text("Rename") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_RENAME),
                        onClick = { menu = false; send(NbkAction.RenameStart(view.number)) },
                    )
                    DropdownMenuItem(
                        text = { Text("Archive") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_ARCHIVE),
                        onClick = { menu = false; send(NbkAction.Archive(view.number, true)) },
                    )
                    DropdownMenuItem(
                        text = { Text("Close notebook") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_CLOSE_NOTEBOOK),
                        onClick = { menu = false; send(NbkAction.CloseNotebook) },
                    )
                }
            }
        },
        floatingActionButton = {
            if (canWrite) {
                val icon: @Composable () -> Unit = { Icon(Icons.Filled.Edit, contentDescription = "Write a note") }
                if (quiet) FloatingActionButton(
                    onClick = { send(NbkAction.WriteNote) }, modifier = Modifier.testTag(Ids.NBK_WRITE_NOTE),
                    containerColor = MaterialTheme.colorScheme.secondaryContainer, contentColor = MaterialTheme.colorScheme.onSecondaryContainer,
                ) { icon() } else MainFab(onClick = { send(NbkAction.WriteNote) }, modifier = Modifier.testTag(Ids.NBK_WRITE_NOTE)) { icon() }
            }
        },
    ) { pad ->
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = { startRefresh(); send(NbkAction.Refresh) }, modifier = Modifier.fillMaxSize().padding(pad)) {
            LazyColumn(Modifier.fillMaxSize(), state = notes, contentPadding = PaddingValues(bottom = if (canWrite) 104.dp else 24.dp)) {
                if (titleCut) item("name") {
                    Text(view.name, Modifier.padding(horizontal = screenMargin(), vertical = 8.dp), style = MaterialTheme.typography.titleLarge)
                }
                item("bitcoin") { BitcoinCard(view, offersAdd = view.canAddBitcoin && !blockAdds) { send(NbkAction.AddBitcoin) } }
                if (!centred && !view.notice.isEmpty()) item("status") {
                    Box(IN_A_LIST) { NbkNoticeCard(view.notice, Ids.NBK_STATUS, wayOutTag(view.notice.wayOut, view.number), working) { wayOut(view.notice.wayOut) } }
                }
                if (view.goneCards.isNotEmpty()) item("gone-cards") {
                    NbkCardBox(view.goneCardsTitle, IN_A_LIST) {
                        NbkBody(view.goneCardsText)
                        for (card in view.goneCards) NbkBody(card.name.ifEmpty { "Contact card" })
                        val seen = view.goneCards.map { it.key }
                        NbkCardButton("OK", Ids.NBK_TOLD_OF_CARDS) { send(NbkAction.ToldOfCards(seen)) }
                    }
                }
                if (view.missing.text.isNotEmpty()) item("missing") {
                    val missing = view.missing
                    NbkCardBox(missing.title, IN_A_LIST) {
                        NbkBody(missing.text)
                        for (step in missing.stepLines) {
                            // Without a line Graffito no longer knows what it was.
                            if (step.line.isEmpty()) MonoText(step.id, middle = true) else {
                                NbkBody(step.line)
                                PaidLines(step.paid)
                            }
                        }
                        for (card in missing.cards) NbkBody(card.name.ifEmpty { "Contact card" })
                        if (missing.canLetGo) {
                            val question = LetGoQuestion(missing.askTitle, missing.askText, missing.steps, missing.cards.map { it.key })
                            NbkCardButton("Let them go", Ids.NBK_LET_GO_MISSING) { lettingGo = question }
                        }
                    }
                }
                itemsIndexed(view.waitsFor, key = { i, _ -> "waits-$i" }) { i, waits ->
                    val notice = waits.notice
                    Box(IN_A_LIST) { NbkNoticeCard(notice, Ids.nbkWaitsFor(i), wayOutTag(notice.wayOut, view.number)) { wayOut(notice.wayOut) } }
                }
                itemsIndexed(view.waiting, key = { _, w -> "waiting-${w.id}" }) { _, waiting ->
                    WaitingCard(waiting, send) { givingUp = waiting }
                }
                if (centred) item("block") {
                    NbkNoticeBlock(block, Ids.NBK_STATUS, wayOutTag(block.wayOut, view.number), working) { wayOut(block.wayOut) }
                }
                itemsIndexed(view.notes, key = { i, n -> "note-$i-${n.id}" }) { _, note ->
                    NoteRow(note, view.status !is NbkStatus.NotReadable, sendFromRow)
                    HorizontalDivider()
                }
            }
        }
    }

    givingUp?.takeIf(stillWaits)?.let { waiting ->
        NbkQuestionDialog(
            waiting.giveUpTitle, waiting.text, "Give up", Ids.NBK_GIVE_UP, danger = true,
            onConfirm = { givingUp = null; send(NbkAction.GiveUp(waiting.id)) }, onDismiss = { givingUp = null },
        )
    }
    lettingGo?.takeIf(canLetGo)?.let { asked ->
        NbkQuestionDialog(
            asked.title, asked.text, "Let them go", Ids.NBK_LET_GO_MISSING, danger = true,
            onConfirm = { lettingGo = null; send(NbkAction.LetGoMissing(asked.steps, asked.cards)) }, onDismiss = { lettingGo = null },
        )
    }
    if (naming && nameCard != null) NbkNameDialog(
        nameCard.title, nameCard.text, "Save", Ids.NBK_NAME_CARD, allowEmpty = false,
        onConfirm = { naming = false; send(NbkAction.NameCard(it)) }, onDismiss = { naming = false },
    )
    if (lookingAtLost && view.lost.isNotEmpty()) LostSheet(view, onClose = { lookingAtLost = false }) { seen ->
        lookingAtLost = false
        send(NbkAction.ToldOfLost(seen))
    }
}

/** The question before "Let them go": its words and what it is about, as they were when it was asked. */
private data class LetGoQuestion(val title: String, val text: String, val steps: List<String>, val cards: List<String>)

@Composable
private fun BitcoinCard(view: NbkView, offersAdd: Boolean, onAdd: () -> Unit) {
    val stacked = LocalDensity.current.fontScale >= 1.5f
    OutlinedCard(Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 8.dp)) {
        val amount: @Composable (Modifier) -> Unit = { m ->
            Column(m.testTag(Ids.NBK_BITCOIN)) {
                Text("Bitcoin in this notebook", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(view.bitcoinLine, style = MaterialTheme.typography.titleMedium)
            }
        }
        val add: @Composable () -> Unit = {
            if (offersAdd) TextButton(onAdd, Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_ADD_BITCOIN)) { Text("Add bitcoin") }
        }
        if (stacked) Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { amount(Modifier); add() }
        else Row(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalAlignment = Alignment.CenterVertically) { amount(Modifier.weight(1f)); add() }
    }
}

@Composable
internal fun PaidLines(paid: List<NbkPaid>) {
    for (p in paid) {
        // An address that ends the shell's line stands under its words, in groups of four.
        if (p.person == null && p.address.isNotEmpty() && p.line.endsWith(p.address)) {
            NbkBody(p.line.removeSuffix(p.address).trimEnd())
            GroupedAddress(p.address)
        } else NbkBody(p.line)
    }
}

/** An own transaction that is in no block: what it is, whom it pays, and what can be done. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun WaitingCard(waiting: NbkWaiting, send: (NbkAction) -> Unit, onGiveUp: () -> Unit) {
    NbkCardBox(waiting.whatLine, IN_A_LIST.testTag(Ids.nbkWaiting(waiting.id)), icon = {
        val line = with(LocalDensity.current) { MaterialTheme.typography.titleSmall.lineHeight.toDp() }
        Box(Modifier.height(line), contentAlignment = Alignment.Center) { NbkClock() }
    }) {
        PaidLines(waiting.paid)
        NbkBody(waiting.text)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            when (waiting.offer) {
                NbkOffer.NOTHING -> Unit
                NbkOffer.SEND_AGAIN -> NbkCardButton("Send again", Ids.NBK_SEND_AGAIN) { send(NbkAction.SendAgain(waiting.id)) }
                NbkOffer.FASTER -> NbkCardButton("Speed up", Ids.NBK_FASTER) { send(NbkAction.Faster(waiting.id)) }
            }
            if (waiting.giveUp == NbkGiveUp.OFFERED) TextButton(onGiveUp, Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_GIVE_UP)) { Text("Give up") }
        }
    }
}

/** What was lost, to be looked at. Only its button says that it was seen; closing it says nothing. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun LostSheet(view: NbkView, onClose: () -> Unit, onSeen: (List<String>) -> Unit) {
    val title = view.waitsFor.map { it.notice }.firstOrNull { it.wayOut == NbkWayOut.LOOK_AT_LOST }?.title.orEmpty()
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        properties = ModalBottomSheetProperties(securePolicy = LocalOverlaySecurity.current.policy()),
    ) {
        Column(Modifier.fillMaxWidth().navigationBarsPadding()) {
            Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
                if (title.isNotEmpty()) Text(title, Modifier.padding(horizontal = screenMargin(), vertical = 8.dp), style = MaterialTheme.typography.titleLarge)
                for (lost in view.lost) NbkCardBox(lost.whatLine, IN_A_LIST.testTag(Ids.nbkLost(lost.id))) {
                    PaidLines(lost.paid)
                    NbkBody(lost.text)
                }
            }
            val seen = view.lost.map { it.id }
            MainButton(
                onClick = { onSeen(seen) },
                modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp).heightIn(min = 48.dp).testTag(Ids.NBK_TOLD_OF_LOST),
            ) { Text("OK") }
        }
    }
}

/**
 * One note. A sender is named by the shell's line alone, with what the row has against them under the note; the round
 * picture has a letter only for a sender who is proven. Only the note's own text is cut short.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun NoteRow(note: NbkNote, readable: Boolean, send: (NbkAction) -> Unit) {
    val context = LocalContext.current
    val time = note.blockTime?.let {
        formatBlockTime(it, System.currentTimeMillis(), java.time.ZoneId.systemDefault(), android.text.format.DateFormat.is24HourFormat(context), java.util.Locale.getDefault())
    } ?: note.placeLine
    val weight = if (note.unread) FontWeight.Bold else null
    // The note's id is on a box of its own: the row is one control, which would merge it away.
    Box(Modifier.fillMaxWidth().testTag(Ids.nbkNote(note.id))) { Row(
        Modifier.fillMaxWidth().clickable { send(NbkAction.OpenNote(note.id)) }.testTag(Ids.NBK_OPEN_NOTE)
            .padding(horizontal = screenMargin(), vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        SenderPicture(note, readable, send)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), itemVerticalAlignment = Alignment.CenterVertically) {
                val label = MaterialTheme.typography.labelLarge
                val muted = MaterialTheme.colorScheme.onSurfaceVariant
                Text(note.fromLine, Modifier.testTag(Ids.nbkNoteFrom(note.id)), style = label, color = muted, fontWeight = weight)
                if (note.kindLine.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(if (note.kind is NbkKind.Private) Icons.Filled.Lock else PublicIcon, contentDescription = null, Modifier.size(smallIconSize()), tint = muted)
                    Text(note.kindLine, style = label, color = muted)
                }
                if (note.unread) Badge(Modifier.semantics { contentDescription = "Unread" })
            }
            Text(note.text, style = MaterialTheme.typography.bodyLarge, maxLines = 3, overflow = TextOverflow.Ellipsis)
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                if (note.place is NbkPlace.Waiting) NbkClock()
                Text(time, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            // Only what the from line does not say; the whole of it is on the note's page.
            if (note.rowDetail.isNotEmpty()) NbkWarningLine(note.rowDetail, if (namesAnotherCard(note)) Icons.Filled.Info else Icons.Filled.Warning)
        }
    } }
}

/**
 * The round picture: it opens "About the sender" for a note of somebody else. The sheet is on the page of the note, so that is opened first. While
 * nothing can be asked about the sender, the page alone says why.
 */
@Composable
private fun SenderPicture(note: NbkNote, readable: Boolean, send: (NbkAction) -> Unit) {
    val opens = if (note.from is NbkFrom.Myself) Modifier else Modifier.clickable(onClickLabel = "About the sender") {
        send(NbkAction.OpenNote(note.id))
        if (readable && hasASender(note)) send(NbkAction.AboutSender(note.id, true))
    }.semantics { contentDescription = "About the sender" }.testTag(Ids.NBK_ABOUT_SENDER)
    Box(Modifier.size(48.dp).then(opens), contentAlignment = Alignment.Center) { SenderCircle(note) }
}

/** A letter only for a sender who is proven. It says nothing: who it is stands beside it. */
@Composable
internal fun SenderCircle(note: NbkNote) {
    val from = note.from
    Box(Modifier.size(40.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape).clearAndSetSemantics {}, contentAlignment = Alignment.Center) {
        val tint = MaterialTheme.colorScheme.onPrimaryContainer
        val initial = letterOf(note)
        if (initial.isNotEmpty()) Text(
            // The picture does not grow with the font, so its letter is sized to it.
            initial, color = tint, textAlign = TextAlign.Center,
            style = MaterialTheme.typography.titleMedium.let { it.copy(fontSize = it.fontSize / LocalDensity.current.fontScale, lineHeight = it.lineHeight / LocalDensity.current.fontScale) },
        ) else Icon(if (from is NbkFrom.Myself) Icons.Filled.Edit else Icons.Filled.Person, contentDescription = null, tint = tint)
    }
}
