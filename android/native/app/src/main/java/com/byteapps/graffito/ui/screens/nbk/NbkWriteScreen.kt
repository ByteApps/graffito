package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.PublicIcon
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.WithSensitiveToolbar
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAddressRefused
import uniffi.graffito_shell.NbkAsk
import uniffi.graffito_shell.NbkBringCard
import uniffi.graffito_shell.NbkContactsView
import uniffi.graffito_shell.NbkFeeSpeed
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkHasCard
import uniffi.graffito_shell.NbkPasswordCost
import uniffi.graffito_shell.NbkPasswordState
import uniffi.graffito_shell.NbkReaders
import uniffi.graffito_shell.NbkRecipient
import uniffi.graffito_shell.NbkRefused
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWriteView
import uniffi.graffito_shell.Route

/**
 * "New note": who gets it, who can read it, the text, the extra lock, and what it costs. The draft is the shell's; the page
 * keeps only what is typed ([NbkWriteFields]). Nothing is signed for the owner to see before "Review", and nothing is sent.
 */
@Composable
fun NbkWriteScreen(
    view: NbkWriteView,
    contacts: NbkContactsView,
    notebook: NbkView,
    dispatch: (Action) -> Unit,
    secureWindow: SecureWindow,
    onBack: () -> Unit,
    leaving: Boolean = false,
) = NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.number, it.name) }, isPrivate = { it.showsPrivateText }) { drawn ->
    WritePage(drawn, contacts, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
}

@Composable
private fun WritePage(view: NbkWriteView, contacts: NbkContactsView, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: a reference to one is equal to the one before even when [dispatch] is another, so a page that leaves
    // would go on sending from the parts it was handed to.
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    // Not saved, on purpose: see the class.
    val fields = remember { NbkWriteFields() }
    fields.follow(view, leaving)
    val typing = view.fields == NbkFields.TYPING
    var choosing by rememberAsked(typing && !leaving)
    var options by rememberAsked(typing && !leaving)
    val guard = rememberActionGuard(ViewSection.NBK_WRITE)
    val scroll = rememberScrollState()
    // "Review" was tapped, and why it could not be made stands at the head of the page.
    var asked by remember { mutableStateOf(false) }
    LaunchedEffect(view.refused) { if (asked && view.refused != null) { asked = false; scroll.animateScrollTo(0) } }
    // It can go on, but the shell is at it.
    val busy = typing && !view.canReview && view.refused == null && view.question.ask == NbkAsk.NOTHING
    val private = view.readers != NbkReaders.EVERYONE
    val icon = when (view.readers) {
        NbkReaders.NOT_CHOSEN -> null
        NbkReaders.EVERYONE -> PublicIcon
        NbkReaders.CONTACTS, NbkReaders.MYSELF -> Icons.Filled.Lock
    }
    ExcludeFromAutofill()

    ScreenScaffold(
        Route.NBK_WRITE, "New note", onBack, compact = true,
        bottomBar = {
            if (typing) NbkCommitBar(
                view.reviewButton, Ids.NBK_REVIEW_NOTE, icon, enabled = view.canReview, busy = busy,
                reason = view.refusedShort,
            ) { asked = true; guard.run { send(NbkAction.ReviewNote) } }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(scroll).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (!typing) {
                // Locked: nothing of the draft is left.
                NbkNoticeBlock(view.refusedNotice, Ids.NBK_STATUS, wayOutTag(view.refusedNotice.wayOut, view.number)) {
                    wayOutFromPage(view.refusedNotice.wayOut, view.number)?.let(dispatch)
                }
                return@Column
            }
            NbkReasonCard(view.refusedNotice) { wayOutFromPage(view.refusedNotice.wayOut, view.number)?.let(dispatch) }
            NbkWarnings(view.warnings) { options = true }
            ToRow(view.recipients) { choosing = true }
            Readers(view, send)
            NbkNoteField(fields.note, private, Ids.NBK_NOTE_TEXT, Modifier.padding(horizontal = screenMargin())) { send(NbkAction.NoteText(it)) }
            // Only a private note can have a password.
            if (private) PasswordCard(view, fields, send)
            if (view.bringCard !is NbkBringCard.NotOffered) NbkOutlined {
                val chosen = view.bringCard is NbkBringCard.Chosen
                NbkSwitchRow("Send my contact card along", view.bringCardText, chosen, Ids.NBK_BRING_CARD) { send(NbkAction.BringCard(it)) }
            }
            NbkCostCard(view.costs, view.costLine)
            OutlinedCard(Modifier.fillMaxWidth().padding(horizontal = screenMargin())) {
                NbkHeadRow("Options", optionsLine(view.readers, view.feeSpeed), Icons.AutoMirrored.Filled.KeyboardArrowRight, Modifier.clickable { options = true })
            }
        }
    }
    if (leaving) return
    if (choosing) RecipientsSheet(view, contacts, send) { choosing = false }
    if (options) OptionsSheet(view, send) { options = false }
    NbkAskQuestion(view.question, "", send)
}

/** Who gets it, as one row like a mail app. A tap opens the list. */
@Composable
private fun ToRow(recipients: List<NbkRecipient>, onOpen: () -> Unit) {
    Column(Modifier.padding(horizontal = screenMargin())) {
        Row(
            Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(onClickLabel = "Change who gets it", onClick = onOpen).padding(vertical = 12.dp),
            verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(16.dp),
        ) {
            Text("To", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(
                if (recipients.isEmpty()) "Nobody. A note to yourself." else recipients.joinToString(", ") { it.line },
                Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge.forNames(),
            )
        }
        HorizontalDivider()
    }
}

/** Who can read it, whole, over the text. A public note stands out: in a card, with why it is not private. */
@Composable
private fun Readers(view: NbkWriteView, send: (NbkAction) -> Unit) {
    if (view.recipients.isEmpty()) Column(Modifier.fillMaxWidth().padding(horizontal = screenMargin()).selectableGroup()) {
        ReaderChoices(view, NbkReaders.MYSELF, "For you alone", true, send)
    }
    if (view.readers == NbkReaders.EVERYONE) NbkCardBox(view.readersLine, Modifier.testTag(Ids.NBK_READERS), MaterialTheme.typography.titleSmall.forNames(), icon = { Icon(PublicIcon, contentDescription = null) }) {
        NbkBody(view.readersDetail, Modifier.testTag(Ids.NBK_READERS_DETAIL))
        val without = view.recipients.firstOrNull { it.card == NbkHasCard.NO }
        if (view.askCardButton.isNotEmpty() && without != null) NbkCardButton(view.askCardButton, Ids.NBK_ASK_FOR_CARD) { send(NbkAction.AskForCard(without.key)) }
    } else NbkIconLine(
        // No lock beside "Not private yet": somebody of them has no card to lock it for.
        if (view.readers == NbkReaders.NOT_CHOSEN || view.recipients.any { it.card != NbkHasCard.YES }) Icons.Filled.Warning else Icons.Filled.Lock, view.readersLine, MaterialTheme.typography.titleSmall.forNames(),
        Modifier.padding(horizontal = screenMargin()).testTag(Ids.NBK_READERS),
    )
}

@Composable
private fun ReaderChoices(view: NbkWriteView, private: NbkReaders, line: String, canBePrivate: Boolean, send: (NbkAction) -> Unit) {
    NbkChoice("Private", line, view.readers == private, Ids.NBK_SET_READERS, enabled = canBePrivate) { send(NbkAction.SetReaders(private)) }
    NbkChoice("Public", "For everyone", view.readers == NbkReaders.EVERYONE, Ids.NBK_SET_READERS) { send(NbkAction.SetReaders(NbkReaders.EVERYONE)) }
}

@Composable
internal fun NbkSwitchRow(title: String, line: String, on: Boolean, tag: String, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp).toggleable(value = on, role = Role.Switch, onValueChange = onChange).testTag(tag),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            if (line.isNotEmpty()) Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Switch(checked = on, onCheckedChange = null)
    }
}

/** The extra lock. What it means if the password is lost stands over the fields, before anything is typed into them. */
@Composable
private fun PasswordCard(view: NbkWriteView, fields: NbkWriteFields, send: (NbkAction) -> Unit) {
    val state = view.passwordState
    val on = state != NbkPasswordState.OFF
    val differs = state == NbkPasswordState.DIFFERS
    NbkOutlined {
        NbkSwitchRow("Password", if (on) "" else "An extra lock. Whoever reads it needs the password too.", on, Ids.NBK_PASSWORD_ON) { send(NbkAction.PasswordOn(it)) }
        if (!on) return@NbkOutlined
        if (!differs) NbkIconLine(
            if (state == NbkPasswordState.EMPTY) Icons.Filled.Lock else Icons.Filled.Warning, view.passwordText, MaterialTheme.typography.bodyMedium,
            Modifier.testTag(Ids.NBK_PASSWORD_TEXT).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
        )
        NbkPasswordField(fields.password, "Password", Ids.NBK_NOTE_PASSWORD, last = false) { send(NbkAction.NotePassword(it)) }
        NbkPasswordField(fields.again, "Password again", Ids.NBK_NOTE_PASSWORD_AGAIN, last = true, error = if (differs) view.passwordText else "") {
            send(NbkAction.NotePasswordAgain(it))
        }
    }
}

private val SATS_SAVER = OfThisProcess("")

/** Who gets it: those who are chosen with what they get, the contacts, and an address. Each change is the shell's at once. */
@Composable
private fun RecipientsSheet(view: NbkWriteView, contacts: NbkContactsView, send: (NbkAction) -> Unit, onClose: () -> Unit) = NbkSheet("To", onClose, secret = true) {
    if (view.recipients.isEmpty()) Text("Nobody. A note to yourself.", style = MaterialTheme.typography.bodyLarge)
    for (one in view.recipients) key(one.key) { ChosenRecipient(one, send) }
    val why = view.refused
    if (why is NbkRefused.Recipients || why is NbkRefused.TooLittle || why is NbkRefused.AmountsTooHigh) NbkIconLine(
        Icons.Filled.Warning, view.refusedNotice.text, MaterialTheme.typography.bodyMedium, Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
    )
    HorizontalDivider()
    Text("Contacts", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleSmall)
    val chosen = view.recipients.mapNotNull { it.person?.contact }
    if (contacts.rows.isEmpty()) NbkBody(contacts.empty.title.ifEmpty { "No contacts yet." })
    for (row in contacts.rows.filter { it.person.contact !in chosen }) Column(Modifier.testTag(Ids.nbkContact(row.person.contact))) {
        Column(
            Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable(onClickLabel = "Add") { send(NbkAction.AddContact(row.person.contact)) }.testTag(Ids.NBK_ADD_CONTACT).padding(vertical = 8.dp),
            verticalArrangement = Arrangement.Center,
        ) {
            Text(row.person.name, style = MaterialTheme.typography.bodyLarge)
            if (row.toLine.isNotEmpty()) Text(row.toLine, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
    HorizontalDivider()
    AddressField(view.recipients, view.addressRefused, send)
    TextButton(onClose, Modifier.align(Alignment.End).heightIn(min = 48.dp)) { Text("Done") }
}

@Composable
private fun ChosenRecipient(one: NbkRecipient, send: (NbkAction) -> Unit) = Column(Modifier.fillMaxWidth().testTag(Ids.nbkTo(one.key)), verticalArrangement = Arrangement.spacedBy(4.dp)) {
    var typed by rememberSaveable(stateSaver = SATS_SAVER) { mutableStateOf(one.sats.toString()) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Text(one.line, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
        IconButton({ send(NbkAction.RemoveRecipient(one.key)) }, Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_REMOVE_RECIPIENT)) {
            Icon(Icons.Filled.Close, contentDescription = "Remove ${one.line}")
        }
    }
    NbkBody(one.cardText)
    OutlinedTextField(
        typed, { text -> if (text != typed && text.all { it in '0'..'9' }) { typed = text; send(NbkAction.RecipientSats(one.key, typedSats(text))) } },
        Modifier.fillMaxWidth().testTag(Ids.NBK_RECIPIENT_SATS), label = { Text("Sats they get") }, singleLine = true,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
    )
}

/**
 * An address. What is typed or pasted here can be a key by mistake, so it is kept as a secret, and goes once it was
 * taken. [refused] is of the one that was given last: it stands here until what is typed changes, and not after the sheet was closed.
 */
@Composable
private fun AddressField(recipients: List<NbkRecipient>, refused: NbkAddressRefused, send: (NbkAction) -> Unit) {
    var typed by remember { mutableStateOf(TextFieldValue()) }
    // Who was there when what stands here was given: only another address than theirs shows that it was taken. Null once it was changed.
    var before by remember { mutableStateOf<Set<String>?>(null) }
    var seen by remember { mutableStateOf(refused.count) }
    // Not a function: see [NbkWriteScreen].
    val type = { value: TextFieldValue ->
        if (value.text != typed.text) { seen = refused.count; before = null }
        typed = value
    }
    LaunchedEffect(recipients) {
        val there = before ?: return@LaunchedEffect
        if (recipients.any { it.person == null && it.key !in there }) type(TextFieldValue())
    }
    val why = if (refused.count != seen) refused.text else ""
    WithSensitiveToolbar(true, { typed }, type) {
        OutlinedTextField(
            typed, type, Modifier.fillMaxWidth(), label = { Text("Bitcoin address") }, maxLines = 4,
            isError = why.isNotEmpty(), supportingText = why.takeIf { it.isNotEmpty() }?.let { { Text(it, Modifier.semantics { liveRegion = LiveRegionMode.Polite }) } },
            keyboardOptions = secretKeyboard(),
        )
    }
    OutlinedButton(
        { before = recipients.map { it.key }.toSet(); send(NbkAction.AddAddress(RedactedSecret(typed.text.trim()))) }, Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_ADD_ADDRESS), enabled = typed.text.isNotBlank(),
    ) { Text("Add address") }
}

/** What is seldom changed: who can read it when there are recipients, the fee, and how strong the lock of a password is. */
@Composable
private fun OptionsSheet(view: NbkWriteView, send: (NbkAction) -> Unit, onClose: () -> Unit) = NbkSheet("Options", onClose) {
    if (view.recipients.isNotEmpty()) {
        Text("Who can read it", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleSmall)
        Column(Modifier.selectableGroup()) {
            ReaderChoices(view, NbkReaders.CONTACTS, view.privateOff.ifEmpty { "Only you and who gets it" }, view.privateOff.isEmpty(), send)
        }
    }
    Text("Network fee", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleSmall)
    val why = view.refused
    val refusal = if (why is NbkRefused.FeeTooLow || why is NbkRefused.AmountsTooHigh) view.refusedNotice.text else ""
    NbkFeeChoice(NbkFeeSpeed.entries, view.feeSpeed, view.speedRates, view.costs.feePerKvb, "", refusal, send)
    if (view.passwordState != NbkPasswordState.OFF) {
        Text("Strength of the password lock", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleSmall)
        Column(Modifier.selectableGroup()) {
            for (cost in NbkPasswordCost.entries) NbkChoice(strengthLabel(cost), "", cost == view.passwordCost, Ids.NBK_PASSWORD_COST) { send(NbkAction.PasswordCost(cost)) }
        }
        NbkBody("A stronger one takes longer to open, also for whoever guesses.")
    }
    TextButton(onClose, Modifier.align(Alignment.End).heightIn(min = 48.dp)) { Text("Done") }
}
