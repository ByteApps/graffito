package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.PasteIcon
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.WithSensitiveToolbar
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAsk
import uniffi.graffito_shell.NbkCloseTo
import uniffi.graffito_shell.NbkCloseView
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkRefused
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.Route

/**
 * "Close notebook": where its bitcoin goes, and what that costs. The amounts are what the shell expects; nothing is signed on this page, and its button
 * asks for the review ([NbkStepReviewScreen]).
 *
 * A key can be pasted into the field for the address by mistake. So the page is always kept out of screenshots and of autofill, and what is typed is
 * only in memory ([NbkSecretField]) and in the shell.
 */
@Composable
fun NbkCloseScreen(view: NbkCloseView, notebook: NbkView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.number, it.name) }, isPrivate = { true }) { drawn ->
        ClosePage(drawn, notebook, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
    }

@Composable
private fun ClosePage(view: NbkCloseView, notebook: NbkView, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    val guard = rememberActionGuard(ViewSection.NBK_CLOSE)
    // Not saved, on purpose: see [NbkSecretField].
    val address = remember { NbkSecretField() }
    ClearWhenTheAppIsLeft(address)
    address.follow(view.fields == NbkFields.TYPING && view.to is NbkCloseTo.Address && !leaving, view.address)
    ExcludeFromAutofill()
    val notice = if (view.name.isEmpty()) notebook.notice else view.refusedNotice
    val closed = view.name.isEmpty() || view.refused is NbkRefused.Locked
    // Nothing to press here helps: the way on is the page of the notebook, which has the button where there is one.
    val onlyBack = !closed && !view.canReview && !canBeReviewed(view.refused) && !notice.isEmpty() && notice.button.isEmpty() && !isMissingHere(view.refused)
    ScreenScaffold(
        Route.NBK_CLOSE, "Close notebook", onBack, compact = true,
        bottomBar = {
            if (onlyBack) {
                NbkCommitBar("Back to notebook", Ids.NBK_GO_BACK, icon = null, enabled = true, busy = false, reason = view.refusedShort, onClick = onBack)
            } else if (!closed) NbkCommitBar(view.reviewButton, Ids.NBK_REVIEW_CLOSE, icon = null, enabled = view.canReview, busy = isWorking(view), reason = if (isWorking(view)) workLine(view) else view.refusedShort) {
                guard.run { send(NbkAction.ReviewClose) }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val wayOut = { wayOutFromPage(notice.wayOut, notebook.number)?.let(dispatch); Unit }
            if (closed) {
                if (notice.isEmpty()) NbkWorking("One moment…") else NbkNoticeBlock(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, notebook.number), onButton = wayOut)
                return@Column
            }
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            NbkHeadline(view.title, side)
            NbkLarge(view.intro, side)
            // What is missing on this page is said where it is missing, and beside the button.
            if (!notice.isEmpty() && !isMissingHere(view.refused)) NbkNoticeCard(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, notebook.number), onButton = wayOut)
            // To choose something here would change nothing.
            if (onlyBack) return@Column
            Text("Move the bitcoin to", side.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
            Column(side.selectableGroup()) {
                for (other in view.notebooks) NbkChoice(other.name, "", view.to == NbkCloseTo.Notebook(other.number), Ids.nbkCloseTo(other.number)) { send(NbkAction.CloseToNotebook(other.number)) }
                NbkChoice("An address", "Paste or type it", view.to is NbkCloseTo.Address, Ids.NBK_CLOSE_TO_ADDRESS) { send(NbkAction.CloseToAddress(RedactedSecret(""))) }
            }
            if (view.to is NbkCloseTo.Address) AddressOfTheRest(address, if (isWrongAddress(view.refused)) view.refusedNotice.text else "", side) { send(NbkAction.CloseToAddress(it)) }
            NbkSumCard(view.lines, view.stays.text, view.staysDetail)
            NbkBody(view.waitingText, side)
            NbkBody(view.arrivingText, side)
            if (view.contactsText.isNotEmpty()) NbkInfoCard(view.contactsText)
        }
    }
    if (!leaving) NbkAskQuestion(view.payAgain, "", send, pause = true)
}

/** The review is being made, or the server was asked what closing costs: the button is off, and nothing is missing. */
internal fun isWorking(view: NbkCloseView): Boolean = !view.canReview && view.payAgain.ask == NbkAsk.NOTHING && canBeReviewed(view.refused)

/** With these there is a review, which can be of the step that comes first; unless it is being made, or a question is open. */
private fun canBeReviewed(why: NbkRefused?) = why == null || why is NbkRefused.JoinFirst || why is NbkRefused.PayToNotebookFirst

/** What the button waits for. Before the server answered there is no fee. */
private fun workLine(view: NbkCloseView) = if (view.refused == null && view.fee == null) "Asking what closing costs…" else "Preparing…"

private fun isWrongAddress(why: NbkRefused?) = why is NbkRefused.Recipients || why is NbkRefused.OtherNetwork
private fun isMissingHere(why: NbkRefused?) = why is NbkRefused.NobodyChosen || isWrongAddress(why)

/** The address that takes the bitcoin. Each change goes to the shell, which says what is [wrong] with it. What is pasted stands here whole, to be compared. */
@Composable
private fun AddressOfTheRest(field: NbkSecretField, wrong: String, modifier: Modifier, onTyped: (RedactedSecret) -> Unit) {
    val context = LocalContext.current
    var nothing by remember { mutableStateOf(false) }
    val type = { v: TextFieldValue -> nothing = false; if (field.type(v)) onTyped(RedactedSecret(v.text.trim())) }
    val why = if (nothing) "Nothing to paste. Copy the address first." else wrong
    Column(modifier, verticalArrangement = Arrangement.spacedBy(4.dp)) {
        WithSensitiveToolbar(true, { field.value }, type) {
            OutlinedTextField(
                field.value, type, Modifier.fillMaxWidth().testTag(Ids.NBK_CLOSE_ADDRESS), label = { Text("Bitcoin address") }, isError = wrong.isNotEmpty(), keyboardOptions = secretKeyboard(),
                supportingText = if (why.isNotEmpty()) ({ Text(why, Modifier.semantics { liveRegion = LiveRegionMode.Polite }) }) else null,
            )
        }
        WithIcon("Paste", PasteIcon) {
            val text = pasted(context)
            if (text.isEmpty()) nothing = true else text.reveal().let { type(TextFieldValue(it, TextRange(it.length))) }
        }
    }
}
