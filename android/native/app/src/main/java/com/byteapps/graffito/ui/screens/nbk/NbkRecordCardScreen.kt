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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAsk
import uniffi.graffito_shell.NbkCardAsk
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkRecordCardView
import uniffi.graffito_shell.NbkSenderProof
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.Route

/**
 * The page to record an own card: the first one, a new one, the same one again, or the whole card ("Put your card on Bitcoin"). Nothing is sent
 * from here: its button asks for the review.
 */
@Composable
fun NbkRecordCardScreen(view: NbkRecordCardView, notebook: NbkView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.number, it.name) }, isPrivate = { false }) { drawn ->
        RecordCardPage(drawn, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
    }

@Composable
private fun RecordCardPage(view: NbkRecordCardView, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    // Not saved, on purpose: see the class.
    val name = remember { NbkSecretField() }
    val typing = view.fields == NbkFields.TYPING
    name.follow(typing, view.cardName)
    val guard = rememberActionGuard(ViewSection.NBK_RECORD_CARD)
    val scroll = rememberScrollState()
    // The button was tapped, and why it could not be made stands at the head of the page.
    var asked by remember { mutableStateOf(false) }
    LaunchedEffect(view.refused) { if (asked && view.refused != null) { asked = false; scroll.animateScrollTo(0) } }
    val asks = view.question.ask != NbkCardAsk.NOTHING || view.payAgain.ask != NbkAsk.NOTHING
    val busy = typing && !view.canReview && view.refused == null && !asks
    ExcludeFromAutofill()
    val title = view.title.ifEmpty { "My contact card" }
    var cut by remember { mutableStateOf(false) }
    ScreenScaffold(
        Route.NBK_RECORD_CARD, title, onBack, compact = true, onTitleCut = { cut = it },
        bottomBar = {
            if (typing) NbkCommitBar(
                view.reviewButton, Ids.NBK_REVIEW_CARD, null, enabled = view.canReview, busy = busy,
                reason = if (view.refused != null && !view.canReview) shortReason(view.refusedNotice) else "",
            ) { asked = true; guard.run { send(NbkAction.ReviewCard) } }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(scroll).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            // This page records it already, so that way out would lead nowhere.
            val notice = view.refusedNotice.let { if (it.wayOut == NbkWayOut.RECORD_CARD) it.withoutButton() else it }
            val wayOut = { wayOutFromPage(notice.wayOut, view.number)?.let(dispatch); Unit }
            // At a large font the bar has no room for it.
            if (cut) NbkHeadline(title, side)
            if (!typing) {
                if (notice.isEmpty()) NbkWorking("One moment…") else NbkNoticeBlock(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, view.number), onButton = wayOut)
                return@Column
            }
            if (!notice.isEmpty()) NbkNoticeCard(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, view.number), onButton = wayOut)
            NbkLarge(view.intro, side)
            if (view.whatYouGet.isNotEmpty()) NbkOutlined {
                Text("What you get", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
                for (line in view.whatYouGet) NbkBody(line)
            }
            NbkNameField(name, "Name shown on the card", "", side.testTag(Ids.NBK_CARD_NAME), error = notice.title.isNotEmpty() && view.refused is uniffi.graffito_shell.NbkNoCard.Fault) { send(NbkAction.CardName(it)) }
            NbkBody(if (view.senderProof == NbkSenderProof.OFF) "Without sender proof" else "With sender proof", side)
            NbkBody(view.costLine, side.testTag(Ids.NBK_COST))
            if (view.permanent.isNotEmpty()) NbkCardBox("") { NbkBody(view.permanent) }
        }
    }
    if (leaving) return
    NbkAskAboutCard(view.question, view.number, view.senderProof, guard, send, onBack)
    // It can follow the other one in the same place.
    NbkAskQuestion(view.payAgain, "", send, pause = true)
}

internal fun NbkNotice.withoutButton() = copy(button = "", wayOut = NbkWayOut.NOTHING)
