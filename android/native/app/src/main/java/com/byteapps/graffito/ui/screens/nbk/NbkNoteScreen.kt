package com.byteapps.graffito.ui.screens.nbk

import android.text.format.DateFormat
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
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.PublicIcon
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.noteReading
import com.byteapps.graffito.ui.screens.ActionGuard
import com.byteapps.graffito.ui.screens.GroupedAddress
import com.byteapps.graffito.ui.screens.PinnedBar
import com.byteapps.graffito.ui.screens.PinnedStatus
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import com.byteapps.graffito.ui.successColor
import java.time.ZoneId
import java.util.Locale
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkByYou
import uniffi.graffito_shell.NbkCardBehind
import uniffi.graffito_shell.NbkClosed
import uniffi.graffito_shell.NbkContactsView
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkFrom
import uniffi.graffito_shell.NbkKind
import uniffi.graffito_shell.NbkMark
import uniffi.graffito_shell.NbkNotReadable
import uniffi.graffito_shell.NbkNote
import uniffi.graffito_shell.NbkNotePassword
import uniffi.graffito_shell.NbkNoteView
import uniffi.graffito_shell.NbkPlace
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.Route

/**
 * One note: its text, who it is from and whether that is proven, what the owner says of that, and its password. All that is said of the sender is the
 * shell's, and the doubt is always with the name.
 *
 * The page and every sheet over it are kept out of screenshots while the text of a private note is on it or a password can be typed. What is typed is
 * only in memory ([NbkSecretField]); it is gone from here as soon as it was handed over, at a lock, and when the page or the app is left. The shell
 * never gives it back.
 *
 * [status]: what the shell says beside the page: a mark that was not saved, a password that has to be typed again.
 */
@Composable
fun NbkNoteScreen(
    view: NbkNoteView, notebook: NbkView, contacts: NbkContactsView, status: String, dispatch: (Action) -> Unit, secureWindow: SecureWindow,
    onBack: () -> Unit, leaving: Boolean = false,
) = NbkPage(
    view, leaving, secureWindow,
    // The shell empties the page whenever it is left, so the notebook says whether that was a lock or an erase.
    mayStillShow = { last -> notebookIsOpen(notebook, last.number, last.name) && notebook.notes.any { it.id == last.note.id } },
    isPrivate = ::hidesNotePage,
) { drawn ->
    NotePage(drawn, notebook, contacts, status, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
}

@Composable
private fun NotePage(
    view: NbkNoteView, notebook: NbkView, contacts: NbkContactsView, status: String, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean,
) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    val note = view.note
    val guard = rememberActionGuard(ViewSection.NBK_NOTE_PAGE)
    val trying = rememberActionGuard(ViewSection.NBK_NOTE_PAGE)
    // A try takes seconds. Until the shell says so itself it is known here, so nothing is typed or sent a second time.
    val opening = view.passwordState == NbkNotePassword.WORKING || (trying.busy && view.openButton.isNotEmpty())
    // Not saved, on purpose: see [NbkNoteScreen]. Never filled from the view.
    val password = remember(note.id) { NbkSecretField() }
    password.follow(view.fields == NbkFields.TYPING && !opening && !leaving, NO_PASSWORD)
    ClearWhenTheAppIsLeft(password)
    ExcludeFromAutofill()
    // The page of a notebook that cannot be read has nothing to do on it but to unlock.
    val readable = notebook.status !is NbkStatus.NotReadable && note.closed != NbkClosed.LOCKED
    val busy = notebook.status is NbkStatus.Searching || notebook.status == NbkStatus.NotReadable(NbkNotReadable.OPENING)
    val locked = note.id.isNotEmpty() && !readable && !busy && (note.closed == NbkClosed.LOCKED || notebook.notice.wayOut == NbkWayOut.UNLOCK)
    // The button and the keyboard's Done: once, and only with something typed for a note that takes it.
    val open = { if (view.openButton.isNotEmpty() && !locked && !opening && password.value.text.isNotEmpty()) trying.run { val typed = password.secret(); password.clear(); send(NbkAction.OpenWithPassword(note.id, typed)) } }
    val passwordFirst = passwordComesFirst(view, LocalDensity.current.fontScale)

    /** How much of the page is in view, in px: less while the keyboard is up. */
    var room by remember { mutableIntStateOf(0) }

    ScreenScaffold(
        Route.NBK_NOTE_PAGE, "Note", onBack, compact = true,
        bottomBar = {
            when {
                locked -> NoteBar(status, notebook.notice.button.ifEmpty { "Unlock" }, Ids.NBK_UNLOCK) { send(NbkAction.Unlock) }
                opening -> NoteBar(status, "Opening…", Ids.NBK_OPEN_WITH_PASSWORD, enabled = false, busy = true) {}
                view.openButton.isNotEmpty() -> NoteBar(status, view.openButton, Ids.NBK_OPEN_WITH_PASSWORD, enabled = password.value.text.isNotEmpty(), onClick = open)
                view.passwordState == NbkNotePassword.LOOK_AGAIN -> NoteBar(status, "Go back", Ids.NBK_GO_BACK, icon = null, onClick = onBack)
                status.isNotEmpty() -> PinnedBar { NoteStatus(status) }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).onSizeChanged { room = it.height }.verticalScroll(rememberScrollState()).padding(PaddingValues(top = 8.dp, bottom = 24.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            // The notebook is gone, or the page is.
            if (note.id.isEmpty()) return@Column
            NoteHeader(view, asks = readable && hasASender(note)) { send(NbkAction.AboutSender(note.id, true)) }
            HorizontalDivider(side)
            // Why it is not open yet, when that is about the whole notebook.
            val notice = notebook.notice
            if ((!readable || note.closed == NbkClosed.NOT_YET) && !notice.isEmpty() && notice.wayOut != NbkWayOut.UNLOCK) {
                NbkNoticeCard(notice, Ids.NBK_STATUS, wayOutTag(notice.wayOut, view.number), busy) { wayOutFromPage(notice.wayOut, view.number)?.let(dispatch) }
            }
            val sender = @Composable {
                // "Mark who sent it" opens the list of the contacts, so without one it would do nothing.
                val nobody = view.mark == NbkMark.PICK && contacts.rows.isEmpty() && !contacts.empty.isEmpty()
                Sender(view, acts = readable, marks = readable && !nobody, guard, send)
            }
            // What is closed, or was until its password came, has the sender first: so it stands beside the field, and stays where it was.
            val senderFirst = note.closed != null || (note.kind as? NbkKind.Private)?.password == true
            val speaks = speaksOfSender(view)
            if (speaks && senderFirst && !passwordFirst) sender()
            when {
                note.closed == null -> {
                    if (senderFirst) HorizontalDivider(side)
                    Text(note.text, side.padding(vertical = 8.dp).testTag(Ids.NBK_NOTE_TEXT), style = MaterialTheme.typography.noteReading)
                    HorizontalDivider(side)
                }
                view.passwordState == NbkNotePassword.LOOK_AGAIN -> ClosedCard(view.passwordError, "", Icons.Filled.Warning)
                view.passwordTitle.isNotEmpty() -> PasswordCard(view, password, opening, room = { room }, onDone = open)
                else -> ClosedCard(
                    note.text, view.passwordText,
                    if (note.closed == NbkClosed.DAMAGED || note.closed == NbkClosed.NOT_FOR_US) Icons.Filled.Warning else Icons.Filled.Lock,
                )
            }
            if (speaks && (!senderFirst || passwordFirst)) sender()
            if (view.passwordState == NbkNotePassword.OPENED && view.passwordText.isNotEmpty()) NbkIconLine(OpenLockIcon, view.passwordText, MaterialTheme.typography.bodyMedium, side)
            if (view.passwordState != NbkNotePassword.LOOK_AGAIN) blockOf(note)?.let { Text("On Bitcoin · block ${grouped(it)}", side, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
    }
    // Both are the shell's: it opens them and closes them, also at a lock.
    if (leaving || !readable) return
    if (view.picking) PickSheet(view, guard, send)
    else if (view.about.open) AboutSheet(view, send)
}

private val NO_PASSWORD = RedactedSecret("")

private fun blockOf(note: NbkNote): ULong? = when (val at = note.place) {
    is NbkPlace.Waiting -> null
    is NbkPlace.InBlock -> at.height
    is NbkPlace.Final -> at.height
}

/** The shell hears of it a moment later, and a lock may not follow. Nothing is composed then, so it is not left to the views. */
@Composable
private fun ClearWhenTheAppIsLeft(field: NbkSecretField) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle, field) {
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) field.clear() }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer); field.clear() }
    }
}

/** What the shell says beside the page. */
@Composable
private fun NoteStatus(status: String) = PinnedStatus(status, errorIcon = status == MARK_NOT_SAVED)

/** The bar with the one main button, and over it what the shell says. Why a try failed stands at the field: here it would leave no room for it. */
@Composable
private fun NoteBar(
    status: String, label: String, tag: String, icon: ImageVector? = Icons.Filled.Lock, enabled: Boolean = true, busy: Boolean = false, onClick: () -> Unit,
) = PinnedBar {
    Column {
        NoteStatus(status)
        MainButton(
            onClick = onClick, enabled = enabled,
            modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp).heightIn(min = 48.dp).testTag(tag),
        ) {
            if (busy) NbkSpinner(Modifier.padding(end = ButtonDefaults.IconSpacing))
            else if (icon != null) Icon(icon, contentDescription = null, Modifier.padding(end = ButtonDefaults.IconSpacing).size(ButtonDefaults.IconSize))
            Text(label, textAlign = TextAlign.Center)
        }
    }
}

/** Who it is from, in the shell's one line, which notebook it is in, who can read it, and when. [asks]: it opens "About the sender". */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun NoteHeader(view: NbkNoteView, asks: Boolean, onAbout: () -> Unit) {
    val note = view.note
    val muted = MaterialTheme.colorScheme.onSurfaceVariant
    val opens = if (asks) Modifier.clickable(onClickLabel = "About the sender", role = Role.Button, onClick = onAbout).testTag(Ids.NBK_ABOUT_SENDER) else Modifier
    Row(
        Modifier.fillMaxWidth().then(opens).heightIn(min = 48.dp).padding(horizontal = screenMargin(), vertical = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        SenderCircle(note)
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
            Text(note.fromLine, Modifier.testTag(Ids.NBK_SENDER), style = MaterialTheme.typography.titleMedium.forNames())
            FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp), itemVerticalAlignment = Alignment.CenterVertically) {
                // An own note is in the notebook, and went to others.
                Text("${if (note.from is NbkFrom.Myself) "In" else "To"} ${view.name}", style = MaterialTheme.typography.bodyMedium.forNames(), color = muted)
                if (note.kindLine.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(if (note.kind is NbkKind.Private) Icons.Filled.Lock else PublicIcon, contentDescription = null, Modifier.size(smallIconSize()), tint = muted)
                    Text(note.kindLine, style = MaterialTheme.typography.bodyMedium, color = muted)
                }
            }
            val time = note.blockTime
            if (time != null) Text(
                formatBlockTime(time, System.currentTimeMillis(), ZoneId.systemDefault(), DateFormat.is24HourFormat(LocalContext.current), Locale.getDefault()),
                style = MaterialTheme.typography.bodySmall, color = muted,
            ) else if (note.place is NbkPlace.Waiting) Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                NbkClock()
                Text(note.placeLine, style = MaterialTheme.typography.bodySmall, color = muted)
            }
        }
    }
}


/** The owner's own word on a sender, where nothing of the engine comes before it. */
private fun isByYou(note: NbkNote) = note.byYou !is NbkByYou.Nothing && note.from !is NbkFrom.Contact && note.from !is NbkFrom.NotOpen

/** The title, unless the page has the same words as its head, what there is to say, and the doubt that this leaves out. */
@Composable
private fun SenderFacts(view: NbkNoteView, modifier: Modifier = Modifier) {
    val line = @Composable { text: String, style: androidx.compose.ui.text.TextStyle -> Text(text, style = style) }
    val note = view.note
    val title = view.senderTitle.takeIf { it != note.fromLine }.orEmpty()
    val first = if (title.isEmpty()) MaterialTheme.typography.bodyMedium else MaterialTheme.typography.titleMedium
    Row(modifier.semantics(mergeDescendants = true) {}.testTag(Ids.NBK_SENDER_TEXT), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Icon(
            when { isConfirmed(view) -> Icons.Filled.CheckCircle; isByYou(note) -> ByYouIcon; else -> Icons.Filled.Info }, contentDescription = null,
            Modifier.size(with(LocalDensity.current) { first.lineHeight.toDp() }), tint = if (isConfirmed(view)) successColor else MaterialTheme.colorScheme.onSurface,
        )
        Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            if (title.isNotEmpty()) line(title, first.forNames())
            for (text in listOf(view.senderText, doubtLeftOut(view))) if (text.isNotEmpty()) line(text, MaterialTheme.typography.bodyMedium)
        }
    }
}

/**
 * What is said of the sender, with what the owner can do about it: a doubt that is open is a card. A mark is taken back in the place where it was made, so
 * a double tap would do both: after each change the button waits.
 */
@Composable
private fun Sender(view: NbkNoteView, acts: Boolean, marks: Boolean, guard: ActionGuard, send: (NbkAction) -> Unit) {
    val note = view.note
    // "You" says it all.
    if (view.senderText.isEmpty() && doubtLeftOut(view).isEmpty()) return
    val changes = remember(note.id) { intArrayOf(-1) }
    val change = remember(note.id, view.mark) { ++changes[0] }
    val paused = rememberPaused(change)
    val contact = namedIn(note)
    val content = @Composable {
        SenderFacts(view)
        val mark = when (view.mark) {
            NbkMark.NOTHING -> null
            NbkMark.VERIFY -> contact?.let { Ids.NBK_MARK_VERIFIED to NbkAction.MarkVerified(note.id, it) }
            NbkMark.PICK -> Ids.NBK_PICK_SENDER to NbkAction.PickSender(note.id, true)
            NbkMark.UNDO -> Ids.NBK_UNMARK to NbkAction.Unmark(note.id)
        }
        if (marks && mark != null) OutlinedButton(
            { guard.run { send(mark.second) } }, Modifier.heightIn(min = 48.dp).testTag(mark.first), enabled = change == 0 || paused,
        ) { Text(view.markButton, textAlign = TextAlign.Center) }
        if (acts && view.compareButton.isNotEmpty() && contact != null) NbkCardButton(view.compareButton, Ids.NBK_COMPARE_WORDS) { send(NbkAction.CompareWords(contact)) }
        // The same as a tap on the head of the page, which does not look like a button.
        if (acts && hasASender(note)) TextButton({ send(NbkAction.AboutSender(note.id, true)) }, Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_ABOUT_SENDER_BUTTON)) { Text("About the sender", textAlign = TextAlign.Center) }
    }
    if (note.proven || note.closed != null) Column(Modifier.fillMaxWidth().padding(horizontal = screenMargin()), verticalArrangement = Arrangement.spacedBy(12.dp)) { content() }
    else NbkCardBox("", icon = null) { content() }
}

/** Why a note is not open, in the place of its text. */
@Composable
private fun ClosedCard(title: String, text: String, icon: ImageVector) = NbkOutlined {
    NbkIconLine(icon, title, MaterialTheme.typography.titleMedium)
    NbkBody(text)
}

/**
 * The field of the password and the [error] under it. Both are brought into view when the error comes, when the field is entered and when the keyboard
 * leaves less [room]. Where they do not fit, the field is at the top of the room and the error goes on below it.
 */
@Composable
private fun KeptInView(error: String, room: () -> Int, field: @Composable () -> Unit) {
    val view = remember { BringIntoViewRequester() }
    var height by remember { mutableIntStateOf(0) }
    var entered by remember { mutableStateOf(false) }
    val bring = suspend {
        withFrameNanos {} // Measured with what it says now.
        // No higher than the room: of something higher, the end could be brought into view.
        view.bringIntoView(Rect(0f, 0f, 1f, minOf(height, room()).toFloat()))
    }
    LaunchedEffect(error) { if (error.isNotEmpty()) bring() }
    LaunchedEffect(entered, room()) { if (entered) bring() }
    Box(Modifier.bringIntoViewRequester(view).onSizeChanged { height = it.height }.onFocusChanged { entered = it.hasFocus }) { field() }
}

/** The field for the password. While a try runs there is none: what was typed is gone, and the shell says what it does. */
@Composable
private fun PasswordCard(view: NbkNoteView, password: NbkSecretField, opening: Boolean, room: () -> Int, onDone: () -> Unit) = NbkOutlined {
    NbkIconLine(Icons.Filled.Lock, if (opening) "Opening…" else view.passwordTitle, MaterialTheme.typography.titleMedium, Modifier.semantics(mergeDescendants = true) { heading() })
    if (!opening) {
        KeptInView(view.passwordError, room) {
            NbkPasswordField(
                password, "Password", Ids.NBK_NOTE_PASSWORD, last = true, error = view.passwordError, errorIsNews = true,
                // Too little memory says nothing against what was typed.
                wrong = view.passwordState != NbkNotePassword.NOT_ENOUGH_MEMORY, onDone = onDone,
            ) {}
        }
        NbkBody(view.passwordText)
    } else if (view.passwordState == NbkNotePassword.WORKING) Row(
        Modifier.fillMaxWidth().testTag(Ids.NBK_SENDING).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
    ) {
        NbkSpinner()
        Text(view.passwordText, style = MaterialTheme.typography.bodyMedium)
    }
}

/** "Who sent this note?": a tap on a contact marks this one note. The sheet opens under the finger, so its rows wait for a moment. */
@Composable
private fun PickSheet(view: NbkNoteView, guard: ActionGuard, send: (NbkAction) -> Unit) = NbkSheet(view.pickTitle, { send(NbkAction.PickSender(view.note.id, false)) }) {
    val ready = rememberPaused(view.note.id)
    NbkBody(view.pickText)
    Column {
        for (person in view.pick) Row(
            Modifier.fillMaxWidth().clickable(enabled = ready, role = Role.Button) { guard.run { send(NbkAction.MarkFrom(view.note.id, person.contact)) } }
                .heightIn(min = 56.dp).padding(vertical = 8.dp).testTag(Ids.nbkPick(person.contact)),
            horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically,
        ) {
            NbkInitial(person.name)
            Text(person.name, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge.forNames())
        }
    }
}

/** "About the sender": the same words as on the page, the card behind a note of somebody unknown, and a letter to somebody who is proven. */
@Composable
private fun AboutSheet(view: NbkNoteView, send: (NbkAction) -> Unit) {
    val (note, about) = view.note to view.about
    NbkSheet(note.fromLine, { send(NbkAction.AboutSender(note.id, false)) }) {
        SenderFacts(view)
        // It is looked for when the sheet opens, and only for an unknown sender.
        if (note.from is NbkFrom.Unknown) OutlinedCard(Modifier.fillMaxWidth()) {
            Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("The card behind this note", Modifier.semantics { heading() }, style = MaterialTheme.typography.labelLarge, fontWeight = FontWeight.Medium)
                val looking = about.behind == NbkCardBehind.NOT_ASKED
                Row(
                    Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
                    horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically,
                ) {
                    if (looking) NbkSpinner()
                    NbkBody(if (looking) "Looking for it…" else about.behindText)
                }
                if (about.behindButton.isNotEmpty()) OutlinedButton({ send(NbkAction.LookAtSenderCard(note.id)) }, Modifier.wideButton(Ids.NBK_LOOK_AT_SENDER_CARD)) {
                    Icon(ContactCardIcon, contentDescription = null, Modifier.padding(end = ButtonDefaults.IconSpacing).size(ButtonDefaults.IconSize))
                    Text(about.behindButton, textAlign = TextAlign.Center)
                }
            }
        }
        about.address?.let { address ->
            Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(about.addressLabel, style = MaterialTheme.typography.labelLarge)
                GroupedAddress(address, Modifier.testTag(Ids.NBK_SENDER_ADDRESS))
            }
            NbkBody(about.addressNote)
        }
        val contact = namedIn(note)
        if (about.writeButton.isNotEmpty() && contact != null) MainButton({ send(NbkAction.WriteTo(contact)) }, Modifier.wideButton(Ids.NBK_WRITE_TO)) {
            Icon(Icons.Filled.Edit, contentDescription = null, Modifier.padding(end = ButtonDefaults.IconSpacing).size(ButtonDefaults.IconSize))
            Text(about.writeButton, style = MaterialTheme.typography.labelLarge.forNames(), textAlign = TextAlign.Center)
        }
    }
}

/** A person with a check mark (the Material "how_to_reg" of the drafts), which material-icons-core does not ship: the owner said so, and nobody proved it. */
private val ByYouIcon: ImageVector = ImageVector.Builder(
    name = "ByYou", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f,
).addPath(
    pathData = addPathNodes(
        "M11,12c2.21,0 4,-1.79 4,-4s-1.79,-4 -4,-4s-4,1.79 -4,4s1.79,4 4,4zM9,17l3,-2.94c-0.39,-0.04 -0.68,-0.06 -1,-0.06c-2.67,0 -8,1.34 -8,4v2h9L9,17z" +
            "M15.47,20.5L12,17l1.4,-1.41l2.07,2.08l5.13,-5.17l1.4,1.41L15.47,20.5z",
    ),
    fill = SolidColor(Color.Black),
).build()

/** An open lock (the Material "lock_open"), which material-icons-core does not ship: the note was closed, and is open now. */
private val OpenLockIcon: ImageVector = ImageVector.Builder(
    name = "OpenLock", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f,
).addPath(
    pathData = addPathNodes(
        "M12,17c1.1,0 2,-0.9 2,-2s-0.9,-2 -2,-2s-2,0.9 -2,2s0.9,2 2,2zM18,8h-1V6c0,-2.76 -2.24,-5 -5,-5S7,3.24 7,6h1.9c0,-1.71 1.39,-3.1 3.1,-3.1" +
            "s3.1,1.39 3.1,3.1v2H6c-1.1,0 -2,0.9 -2,2v10c0,1.1 0.9,2 2,2h12c1.1,0 2,-0.9 2,-2V10c0,-1.1 -0.9,-2 -2,-2zM18,20H6V10h12v10z",
    ),
    fill = SolidColor(Color.Black),
).build()
