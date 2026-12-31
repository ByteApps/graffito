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
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkFasterView
import uniffi.graffito_shell.NbkFeeSpeed
import uniffi.graffito_shell.NbkRefused
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.Route

/** "Speed up": the same note with a higher fee. The review comes after it, as for a new one. */
@Composable
fun NbkFasterScreen(view: NbkFasterView, notebook: NbkView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.number, it.name) }, isPrivate = { false }) { drawn ->
        FasterPage(drawn, notebook, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack)
    }

@Composable
private fun FasterPage(view: NbkFasterView, notebook: NbkView, dispatch: (Action) -> Unit, onBack: () -> Unit) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    val guard = rememberActionGuard(ViewSection.NBK_FASTER)
    val open = view.name.isNotEmpty()
    // It looks at what was paid, or signs the new one.
    val busy = open && !view.canReview && view.refused == null
    ScreenScaffold(
        Route.NBK_FASTER, "Speed up", onBack, compact = true,
        bottomBar = {
            if (view.backButton.isNotEmpty()) NbkBackBar(view.backButton, onBack)
            else if (open) NbkCommitBar(view.reviewButton, Ids.NBK_REVIEW_NOTE, null, enabled = view.canReview, busy = busy, reason = view.refusedShort) {
                guard.run { send(NbkAction.ReviewNote) }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (!open) {
                if (!notebook.notice.isEmpty()) NbkNoticeBlock(notebook.notice, Ids.NBK_STATUS, wayOutTag(notebook.notice.wayOut, notebook.number)) {
                    wayOutFromPage(notebook.notice.wayOut, notebook.number)?.let(dispatch)
                }
                return@Column
            }
            NbkReasonCard(view.refusedNotice) { wayOutFromPage(view.refusedNotice.wayOut, view.number)?.let(dispatch) }
            NbkWarnings(view.warnings)
            // No fee helps: only why, and which note it is.
            if (view.backButton.isNotEmpty()) {
                if (view.whatLine.isNotEmpty()) NbkOutlined { Text(view.whatLine, style = MaterialTheme.typography.titleSmall) }
                return@Column
            }
            NbkOutlined {
                if (view.whatLine.isNotEmpty()) Text(view.whatLine, style = MaterialTheme.typography.titleSmall)
                NbkBody("Network fee now: " + (view.oldFee?.let(::satsLine) ?: "Not known yet") + (view.oldFeePerKvb?.let { " (${rateLine(it)})" } ?: ""))
                NbkBody(view.sameText)
            }
            // Empty while it is not known what the note cost.
            if (view.speeds.isNotEmpty()) Column(Modifier.fillMaxWidth().padding(horizontal = screenMargin()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text("New fee", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleSmall)
                val why = view.refused
                val refusal = if (view.feeSpeed == NbkFeeSpeed.CUSTOM && (why is NbkRefused.FeeTooLow || why is NbkRefused.AmountsTooHigh)) view.refusedNotice.text else ""
                NbkFeeChoice(view.speeds, view.feeSpeed, view.costs.feePerKvb, view.feeHint, refusal, send)
            }
            NbkCostCard(view.costs, view.costsTitle)
            NbkBody("The new total replaces the old one. You do not pay both.", Modifier.padding(horizontal = screenMargin()))
        }
    }
}
