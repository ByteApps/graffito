package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.PublicIcon
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkStepReviewView
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWhat
import uniffi.graffito_shell.Route

/**
 * The review of a step that is no note, as the record of a contact card: what the signed transaction is, read back from its bytes by the shell.
 * Only the button sends, and only the review that is shown, once.
 */
@Composable
fun NbkStepReviewScreen(view: NbkStepReviewView, notebook: NbkView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.review.number, it.review.name) }, isPrivate = { it.review.showsPrivateText }) { drawn ->
        StepReviewPage(drawn, notebook, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
    }

private val STEP_SENT_SAVER = OfThisProcess("")

@Composable
private fun StepReviewPage(view: NbkStepReviewView, notebook: NbkView, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    val review = view.review
    // As on the review of a note: a second tap, also after a rotation, finds the one that was sent.
    var sent by rememberSaveable(stateSaver = STEP_SENT_SAVER) { mutableStateOf("") }
    val sending = review.id.isNotEmpty() && sent == review.id
    ScreenScaffold(
        Route.NBK_STEP_REVIEW, "Review", onBack, compact = true,
        bottomBar = {
            if (review.name.isEmpty()) Unit
            // What was refused has only the way back, whatever else is in the view.
            else if (review.refused != null) NbkBackBar(review.backButton.ifEmpty { "Go back" }, onBack)
            else if (review.id.isNotEmpty() && view.sendButton.isNotEmpty()) NbkCommitBar(
                view.sendButton, Ids.NBK_SEND_STEP, PublicIcon, enabled = view.canSend, busy = sending, reason = review.refusedShort,
            ) {
                if (view.canSend && !sending) { sent = review.id; send(NbkAction.SendStep(review.id)) }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Locked, or nothing is reviewed: the shell has no page.
            if (review.name.isEmpty()) {
                if (!notebook.notice.isEmpty()) NbkNoticeBlock(notebook.notice, Ids.NBK_STATUS, wayOutTag(notebook.notice.wayOut, notebook.number)) {
                    wayOutFromPage(notebook.notice.wayOut, notebook.number)?.let(dispatch)
                }
                return@Column
            }
            NbkReasonCard(review.refusedNotice.withoutButton()) {}
            if (review.ofText.isNotEmpty()) NbkInfoCard(review.ofText)
            NbkWarnings(review.warnings)
            if (review.id.isEmpty()) {
                if (review.refused == null) NbkMaking()
                return@Column
            }
            val side = Modifier.padding(horizontal = screenMargin())
            NbkWhatItIs(review, PublicIcon, side)
            // Whose card it is, as the signed bytes say it.
            (review.what as? NbkWhat.Card)?.let { card ->
                Text(cardLine(card.number, card.name, card.senderProof), side.fillMaxWidth(), style = MaterialTheme.typography.titleMedium.forNames())
            }
            if (review.textLabel.isNotEmpty() || review.textMissing.isNotEmpty()) NbkSignedText(review, side)
            else if (review.permanent.isNotEmpty()) NbkBody(review.permanent, side)
            if (view.contactsSeeText.isNotEmpty()) NbkInfoCard(view.contactsSeeText, Ids.NBK_CONTACTS_SEE)
            if (view.arrivesLine.isNotEmpty()) NbkBody(view.arrivesLine, side.testTag(Ids.NBK_ARRIVES))
            if (review.bringsCardText.isNotEmpty()) NbkInfoCard(review.bringsCardText)
            NbkCostCard(review.costs)
            NbkStaysCard(review)
            if (review.afterText.isNotEmpty()) NbkInfoCard(review.afterText)
            NbkDetails(review)
        }
    }
    if (!leaving) NbkAskQuestion(review.question, review.id, send, pause = true)
}
