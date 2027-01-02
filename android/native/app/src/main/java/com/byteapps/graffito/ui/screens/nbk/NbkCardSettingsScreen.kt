package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkCardForm
import uniffi.graffito_shell.NbkCardSettingsView
import uniffi.graffito_shell.NbkSenderProof
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWhichCard
import uniffi.graffito_shell.Route

/** "Card settings": whether private notes carry the sender proof, and a new card. Turning the proof off is asked first. */
@Composable
fun NbkCardSettingsScreen(view: NbkCardSettingsView, notebook: NbkView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.number, it.name) }, isPrivate = { false }) { drawn ->
        CardSettingsPage(drawn, notebook, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
    }

@Composable
private fun CardSettingsPage(view: NbkCardSettingsView, notebook: NbkView, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    val guard = rememberActionGuard(ViewSection.NBK_CARD_SETTINGS)
    ScreenScaffold(Route.NBK_CARD_SETTINGS, "Card settings", onBack, compact = true) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            // Locked: the shell takes no change, and its view of the settings does not say so.
            if (notebook.status is NbkStatus.NotReadable) {
                NbkNoticeBlock(notebook.notice, Ids.NBK_STATUS, wayOutTag(notebook.notice.wayOut, notebook.number)) { wayOutFromPage(notebook.notice.wayOut, notebook.number)?.let(dispatch) }
                return@Column
            }
            if (view.name.isEmpty()) {
                NbkWorking("Looking for your card…")
                return@Column
            }
            val refused = view.refusedNotice
            // It is said once: the button below is off for the same reason.
            if (!refused.isEmpty() && view.moveReceivedButton.isNotEmpty()) NbkCardBox(refused.title, Modifier.testTag(Ids.NBK_CARD_NOTICE)) {
                NbkBody(refused.text)
                NbkCardButton(view.moveReceivedButton, Ids.NBK_RECEIVED_SATS) { send(NbkAction.ReceivedSats) }
            } else if (!refused.isEmpty()) NbkNoticeCard(refused, Ids.NBK_CARD_NOTICE, wayOutTag(refused.wayOut, view.number)) {
                dispatchWayOut(refused.wayOut, view.number, NbkAction.CardSettings, dispatch)
            }
            // Its way out records a card, which the shell takes only while a new one can be made.
            val first = if (view.canMakeCard) view.recordFirstNotice else view.recordFirstNotice.withoutButton()
            if (!first.isEmpty()) NbkNoticeCard(first, Ids.NBK_STATUS, wayOutTag(first.wayOut, view.number)) { wayOutFromPage(first.wayOut, view.number)?.let(dispatch) }
            Column(side, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                NbkSwitchRow("Sender proof", "", view.senderProof != NbkSenderProof.OFF, Ids.NBK_SENDER_PROOF) { on -> send(NbkAction.SetSenderProof(on)) }
                NbkBody(view.proofText)
                NbkBody(view.costText)
            }
            HorizontalDivider(Modifier.padding(horizontal = screenMargin(), vertical = 8.dp))
            Column(side, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("New card", Modifier.semantics { heading() }, style = MaterialTheme.typography.bodyLarge)
                NbkBody(view.newCardText)
                if (view.newCardButton.isNotEmpty()) OutlinedButton(
                    { send(NbkAction.RecordCard(NbkWhichCard.NEXT, NbkCardForm.HASH)) }, Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_RECORD_CARD), enabled = view.canMakeCard,
                ) {
                    Icon(ContactCardIcon, contentDescription = null, Modifier.padding(end = ButtonDefaults.IconSpacing).size(ButtonDefaults.IconSize))
                    Text(view.newCardButton, textAlign = TextAlign.Center)
                }
                if (!view.canMakeCard && !refused.isEmpty() && view.moveReceivedButton.isEmpty()) NbkBody(shortReason(refused), Modifier.testTag(Ids.NBK_REFUSED))
            }
        }
    }
    if (!leaving) NbkAskAboutCard(view.question, view.number, view.senderProof, guard, send, onBack)
}
