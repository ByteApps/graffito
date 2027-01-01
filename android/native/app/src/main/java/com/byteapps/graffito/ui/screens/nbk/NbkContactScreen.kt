package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkCompareView
import uniffi.graffito_shell.NbkContactAnswer
import uniffi.graffito_shell.NbkContactAsk
import uniffi.graffito_shell.NbkContactView
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkWordsSaid
import uniffi.graffito_shell.Route

/** "Contact": whose card it is and whether its words were compared, the name, what is wrong with the card, to write to them, and to remove them. */
@Composable
fun NbkContactScreen(view: NbkContactView, list: NbkListView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebooksAreOpen(list) }, isPrivate = { false }) { drawn ->
        ContactPage(drawn, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
    }

@Composable
private fun ContactPage(view: NbkContactView, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    val guard = rememberActionGuard(ViewSection.NBK_CONTACT)
    val person = view.person
    // Not saved, on purpose: see the class. Another contact has another one.
    val name = remember(person?.contact) { NbkSecretField() }
    name.follow(view.fields == NbkFields.TYPING, view.name)
    val large = LocalDensity.current.fontScale >= 1.5f
    // The card cannot be used for a private note any more: the next one is what helps, and "Write to" comes back with it.
    val needsCard = view.writeRefused.isNotEmpty()
    val compare = view.compareButton.isNotEmpty()
    // The words first: until they were compared, it is not known who reads what is written.
    val compareButton: @Composable (Boolean) -> Unit = { main ->
        val tap = { send(NbkAction.CompareWords(person?.contact ?: 0u)) }
        val at = Modifier.wideButton(Ids.NBK_COMPARE_WORDS)
        if (main) MainButton(tap, at) { Text(view.compareButton, textAlign = TextAlign.Center) } else TextButton(tap, at) { Text(view.compareButton, textAlign = TextAlign.Center) }
    }
    val writeButton: @Composable (Boolean) -> Unit = { main ->
        val tap = { send(NbkAction.WriteTo(person?.contact ?: 0u)) }
        val at = Modifier.wideButton(Ids.NBK_WRITE_TO)
        val label = @Composable { Text(view.writeButton, style = MaterialTheme.typography.labelLarge.forNames(), textAlign = TextAlign.Center) }
        if (main) MainButton(tap, at) { label() } else TextButton(tap, at) { label() }
    }
    // At a large font it stands at the end of the page.
    val second: @Composable () -> Unit = { if (compare) { if (needsCard) compareButton(false) else if (view.writeButton.isNotEmpty()) writeButton(false) } }
    ExcludeFromAutofill()
    ScreenScaffold(
        Route.NBK_CONTACT, "Contact", onBack, compact = true,
        bottomBar = {
            if (person != null) NbkButtonsBar {
                if (needsCard) {
                    NbkBody(view.writeRefused, Modifier.testTag(Ids.NBK_REFUSED))
                    MainButton({ send(NbkAction.AddContactCard(person.contact)) }, Modifier.wideButton(Ids.NBK_ADD_CONTACT_CARD)) { Text(view.newCardButton, textAlign = TextAlign.Center) }
                } else if (compare) compareButton(true) else if (view.writeButton.isNotEmpty()) writeButton(true)
                if (!large) second()
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (person == null) {
                NoCardHere(view.notice, dispatch)
                return@Column
            }
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            Row(side, horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
                NbkInitial(person.name)
                Text(person.name, Modifier.weight(1f).semantics { heading() }, style = MaterialTheme.typography.headlineSmall.forNames())
            }
            if (!view.notice.isEmpty()) NbkNoticeCard(view.notice, Ids.NBK_CARD_NOTICE, wayOutTag(view.notice.wayOut, null)) { wayOutAction(view.notice.wayOut, null)?.let(dispatch) }
            // What is wrong with the card, and the way to the next one with it.
            val stopped = view.stoppedNotice
            val newCard: @Composable () -> Unit = {
                if (view.newCardButton.isNotEmpty() && !needsCard) NbkCardButton(view.newCardButton, Ids.NBK_ADD_CONTACT_CARD) { send(NbkAction.AddContactCard(person.contact)) }
            }
            if (!stopped.isEmpty()) NbkCardBox(stopped.title, Modifier.testTag(Ids.NBK_STOPPED)) {
                NbkBody(stopped.text)
                if (view.chainText.isEmpty()) newCard()
            }
            if (view.chainText.isNotEmpty()) {
                val body: @Composable ColumnScope.() -> Unit = { NbkBody(view.chainText); newCard() }
                if (needsCard) NbkCardBox("", content = body) else NbkCardBox("", icon = null, content = body)
            } else if (stopped.isEmpty() && view.newCardButton.isNotEmpty()) Column(side) { newCard() }
            if (view.comparedText.isNotEmpty()) NbkInfoCard(view.comparedText, Ids.NBK_COMPARED)
            if (!view.cardHasProof) NbkBody(NO_PROOF, side)
            Column(side, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                NbkNameField(name, "Name", view.proposedNameText, Modifier.testTag(Ids.NBK_CONTACT_NAME)) { send(NbkAction.ContactName(it)) }
                val typed = name.value.text.trim()
                if (typed.isNotEmpty() && typed != person.name) NbkCardButton("Save name", Ids.NBK_SAVE_CONTACT_NAME) { send(NbkAction.SaveContactName(person.contact)) }
            }
            if (view.removeButton.isNotEmpty()) TextButton(
                { send(NbkAction.RemoveContact(person.contact)) }, Modifier.padding(horizontal = 4.dp).heightIn(min = 48.dp).testTag(Ids.NBK_REMOVE_CONTACT),
                colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error),
            ) { Text(view.removeButton) }
            if (large) Column(side) { second() }
        }
    }
    val question = view.question
    if (leaving || person == null || question.ask == NbkContactAsk.NOTHING) return
    val answer = { with: NbkContactAnswer -> guard.run { send(NbkAction.AnswerContact(person.contact, question.ask, with)) } }
    NbkAnswers(
        question.ask to person.contact, question.title, question.text, emptyList(),
        question.answers.map { NbkAnswerTo(it.label, goesOn = it.answer != NbkContactAnswer.NOT_NOW, danger = it.answer == NbkContactAnswer.REMOVE) { answer(it.answer) } },
        notice = null, outside = true,
    ) { answer(NbkContactAnswer.NOT_NOW) }
}

internal const val NO_PROOF = "This card has no sender proof."

/** Locked: nothing of the contact is left. */
@Composable
private fun NoCardHere(notice: NbkNotice, dispatch: (Action) -> Unit) {
    if (notice.isEmpty()) NbkWorking("One moment…")
    else NbkNoticeBlock(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, null)) { wayOutAction(notice.wayOut, null)?.let(dispatch) }
}

/** "Compare words" with a contact. The answer is about the card whose words stand here ([NbkCompareView.card]). */
@Composable
fun NbkCompareScreen(view: NbkCompareView, list: NbkListView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebooksAreOpen(list) }, isPrivate = { false }) { drawn ->
        ComparePage(drawn, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack)
    }

@Composable
private fun ComparePage(view: NbkCompareView, dispatch: (Action) -> Unit, onBack: () -> Unit) {
    val guard = rememberActionGuard(ViewSection.NBK_COMPARE)
    val person = view.person
    // Without all eight there is nothing to compare.
    val can = person != null && view.words.words.size == 8
    val said = { what: NbkWordsSaid -> if (person != null) guard.run { dispatch(Action.Nbk(NbkAction.WordsSaid(person.contact, view.card, what))) } }
    val large = LocalDensity.current.fontScale >= 1.5f
    val differ: @Composable () -> Unit = {
        TextButton({ said(NbkWordsSaid.DIFFER) }, Modifier.wideButton(Ids.NBK_WORDS_SAID)) { Text(view.differButton, textAlign = TextAlign.Center) }
    }
    ScreenScaffold(
        Route.NBK_COMPARE, "Compare words", onBack, compact = true,
        bottomBar = {
            if (can) NbkButtonsBar {
                MainButton({ said(NbkWordsSaid.MATCH) }, Modifier.wideButton(Ids.NBK_WORDS_SAID)) { Text(view.matchButton, textAlign = TextAlign.Center) }
                if (!large) differ()
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (!can) {
                NoCardHere(view.notice, dispatch)
                return@Column
            }
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            if (!view.notice.isEmpty()) NbkNoticeCard(view.notice, Ids.NBK_CARD_NOTICE, wayOutTag(view.notice.wayOut, null)) { wayOutAction(view.notice.wayOut, null)?.let(dispatch) }
            NbkLarge(view.text, side)
            NbkOutlined { NbkWords(view.words) }
            NbkLarge(view.ifDifferent, side)
            // What to do then, beside it.
            if (large) Column(side) { differ() }
        }
    }
}
