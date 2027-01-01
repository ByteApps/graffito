package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAsk
import uniffi.graffito_shell.NbkReceived
import uniffi.graffito_shell.NbkReceivedSatsView
import uniffi.graffito_shell.NbkSum
import uniffi.graffito_shell.NbkSumLine
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.Route

/**
 * "Received sats": what came with notes lies on the contact card, and has to move to the rest before the next card is made. The amounts are what
 * the shell expects; nothing is signed on this page, and its button asks for the review ([NbkStepReviewScreen]).
 */
@Composable
fun NbkReceivedSatsScreen(view: NbkReceivedSatsView, notebook: NbkView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.number, it.name) }, isPrivate = { false }) { drawn ->
        ReceivedSatsPage(drawn, notebook, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
    }

@Composable
private fun ReceivedSatsPage(view: NbkReceivedSatsView, notebook: NbkView, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    val guard = rememberActionGuard(ViewSection.NBK_RECEIVED_SATS)
    val large = LocalDensity.current.fontScale >= 1.5f
    val moves = view.state is NbkReceived.CanMove
    val buttons: @Composable () -> Unit = {
        // Off while a question is open and while the review is being made; the label says the second.
        MainButton({ guard.run { send(NbkAction.MoveReceived) } }, Modifier.wideButton(Ids.NBK_MOVE_RECEIVED), enabled = view.canMove) {
            if (!view.canMove && view.payAgain.ask == NbkAsk.NOTHING) NbkSpinner(Modifier.padding(end = ButtonDefaults.IconSpacing))
            Text(view.moveButton, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, textAlign = TextAlign.Center)
        }
        TextButton(onBack, Modifier.wideButton(Ids.NBK_GO_BACK)) { Text(view.leaveButton, textAlign = TextAlign.Center) }
    }
    ScreenScaffold(
        Route.NBK_RECEIVED_SATS, "Received sats", onBack, compact = true,
        bottomBar = {
            // At a large font the two stand at the end of the page: here they would leave no room for what they are about.
            if (moves) { if (!large) NbkButtonsBar { buttons() } }
            else if (view.name.isNotEmpty() && view.state !is NbkReceived.NotAsked && view.refusedNotice.button.isEmpty()) NbkBackBar(view.leaveButton, onBack)
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val notice = if (view.name.isEmpty()) notebook.notice else view.refusedNotice
            if (view.name.isEmpty() || view.state is NbkReceived.Refused) {
                if (notice.isEmpty()) NbkWorking("One moment…")
                else NbkNoticeBlock(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, notebook.number)) { wayOutFromPage(notice.wayOut, notebook.number)?.let(dispatch) }
                return@Column
            }
            if (view.state is NbkReceived.NotAsked) {
                NbkWorking(view.title)
                return@Column
            }
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            NbkHeadline(view.title, side)
            NbkLarge(view.intro, side)
            SumCard(view.lines)
            if (view.stepsText.isNotEmpty()) NbkBody(view.stepsText, side)
            if (view.warning.isNotEmpty()) NbkInfoCard(view.warning, icon = Icons.Filled.Warning)
            if (view.stays.text.isNotEmpty()) NbkBody(view.stays.text, side)
            if (moves && view.detail.isNotEmpty()) NbkInfoCard(view.detail, icon = ContactCardIcon) else if (view.detail.isNotEmpty()) NbkLarge(view.detail, side)
            if (moves && large) Column(side, verticalArrangement = Arrangement.spacedBy(4.dp)) { buttons() }
        }
    }
    if (!leaving) NbkAskQuestion(view.payAgain, "", send, pause = true)
}

/** The sum before the review, line by line; each amount is the shell's text, and never broken in two. What is added to the rest stands below a line, as a total does. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun SumCard(lines: List<NbkSumLine>) {
    if (lines.isEmpty()) return
    NbkOutlined(Modifier.testTag(Ids.NBK_COST)) {
        lines.forEachIndexed { n, line ->
            val total = line.sum == NbkSum.ADDED_TO_THE_REST
            if (total) HorizontalDivider()
            val weight = if (total) FontWeight.Bold else null
            // The amount goes whole under its label where the two do not fit beside each other. Without a weight: one would give it what is left of the
            // line, and break it there.
            FlowRow(Modifier.fillMaxWidth().testTag(Ids.nbkCostLine(n)).semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                    line.label, Modifier.padding(end = 16.dp), style = MaterialTheme.typography.bodyMedium, fontWeight = weight,
                    color = if (total) LocalContentColor.current else MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(line.amount, style = MaterialTheme.typography.bodyMedium, fontWeight = weight)
            }
        }
    }
}
