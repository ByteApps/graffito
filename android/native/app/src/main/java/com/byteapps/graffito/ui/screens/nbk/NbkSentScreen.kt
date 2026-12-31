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
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.ScheduleIcon
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.PinnedBar
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkSending
import uniffi.graffito_shell.NbkSentView
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.Route

/** After sending: what became of it, and what can be done. "Send again" and "Speed up" only where the shell has them. */
@Composable
fun NbkSentScreen(view: NbkSentView, notebook: NbkView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.number, it.name) }, isPrivate = { false }) { drawn ->
        SentPage(drawn, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack)
    }

@Composable
private fun SentPage(view: NbkSentView, dispatch: (Action) -> Unit, onBack: () -> Unit) {
    val guard = rememberActionGuard(ViewSection.NBK_SENT)
    fun send(a: NbkAction) = guard.run { dispatch(Action.Nbk(a)) }
    val again = view.againButton.isNotEmpty()
    ScreenScaffold(
        Route.NBK_SENT, view.name, onBack, compact = true,
        bottomBar = {
            PinnedBar {
                Column(Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
                    val wide = Modifier.fillMaxWidth().heightIn(min = 48.dp)
                    if (again) {
                        MainButton({ send(NbkAction.SendAgain(view.id)) }, wide.testTag(Ids.NBK_SEND_AGAIN)) { Text(view.againButton, textAlign = TextAlign.Center) }
                        TextButton(onBack, wide) { Text("Back to notebook", textAlign = TextAlign.Center) }
                    } else MainButton(onBack, wide) { Text("Back to notebook", textAlign = TextAlign.Center) }
                }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 16.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // One node, so a change is read as a whole.
            Column(
                Modifier.fillMaxWidth().padding(horizontal = screenMargin()).testTag(Ids.NBK_SENDING).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite; heading() },
                verticalArrangement = Arrangement.spacedBy(8.dp), horizontalAlignment = Alignment.CenterHorizontally,
            ) {
                when (view.state) {
                    NbkSending.NOTHING -> Unit
                    NbkSending.SENDING -> CircularProgressIndicator(Modifier.size(40.dp))
                    NbkSending.TAKEN -> Icon(ScheduleIcon, contentDescription = null, Modifier.size(40.dp))
                    NbkSending.NOT_SURE, NbkSending.SERVER_REFUSED -> Icon(Icons.Filled.Warning, contentDescription = null, Modifier.size(40.dp))
                }
                Text(view.title, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
                Text(view.text, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
            }
            if (view.what != null || view.paid.isNotEmpty()) NbkOutlined {
                view.what?.let { Text(sentLabel(it), style = MaterialTheme.typography.titleSmall) }
                PaidLines(view.paid)
            }
            if (view.fasterButton.isNotEmpty()) NbkCardBox("Taking too long?", icon = null) {
                NbkBody("You can pay a higher network fee while it waits. The text and who gets it stay the same.")
                NbkCardButton(view.fasterButton, Ids.NBK_FASTER) { send(NbkAction.Faster(view.id)) }
            }
            if (view.state == NbkSending.TAKEN) NbkBody(
                "You can close Graffito now. In “${view.name}” the note shows “Pending” until it is in a block.", Modifier.padding(horizontal = screenMargin()),
            )
        }
    }
}
