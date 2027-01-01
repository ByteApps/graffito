package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.QrCodeFill
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.PinnedStatus
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkCardAsk
import uniffi.graffito_shell.NbkCardForm
import uniffi.graffito_shell.NbkNoCard
import uniffi.graffito_shell.NbkOwnCardState
import uniffi.graffito_shell.NbkOwnCardView
import uniffi.graffito_shell.NbkRefused
import uniffi.graffito_shell.NbkSenderProof
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.NbkWhichCard
import uniffi.graffito_shell.QrMatrix
import uniffi.graffito_shell.Route

/**
 * "My contact card" of the open notebook: its code, its name, its check words, and to share it as a link or a file. Without a card it says why,
 * and what to do. The card is for others to have, so the page is not kept out of screenshots.
 *
 * [status]: what the shell says of saving the file.
 */
@Composable
fun NbkOwnCardScreen(
    view: NbkOwnCardView, notebook: NbkView, status: String, dispatch: (Action) -> Unit, secureWindow: SecureWindow,
    onShare: (String) -> Unit, onBack: () -> Unit, leaving: Boolean = false,
) = NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.number, it.name) }, isPrivate = { false }) { drawn ->
    OwnCardPage(drawn, status, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onShare, if (leaving) ({}) else onBack, leaving)
}

@Composable
private fun OwnCardPage(view: NbkOwnCardView, status: String, dispatch: (Action) -> Unit, onShare: (String) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    // Only for what does something twice when it is tapped twice: the shell takes a way to another page once, and a tap that changes nothing here must
    // not hold up the other buttons.
    val saving = rememberActionGuard(ViewSection.NBK_OWN_CARD)
    val guard = rememberActionGuard(ViewSection.NBK_OWN_CARD)
    val locked = view.refused == NbkNoCard.Refused(NbkRefused.Locked)
    val ready = view.state == NbkOwnCardState.READY
    // "Try again" asks for the card. A look at the notebook alone ends without an answer about it.
    val wayOut = { way: NbkWayOut -> dispatchWayOut(way, view.number, NbkAction.OwnCard, dispatch) }
    val large = LocalDensity.current.fontScale >= 1.5f
    val save: @Composable () -> Unit = {
        TextButton({ saving.run { send(NbkAction.SaveCardFile) } }, Modifier.wideButton(Ids.NBK_SAVE_CARD_FILE)) { Text("Save as file", textAlign = TextAlign.Center) }
    }
    // A card that was found, and nobody said yet whose it is.
    val asksWhose = ready && !view.canShare && view.question.ask == NbkCardAsk.NOTHING
    // The same way out twice would be two buttons with one meaning.
    val notice = if (view.recordButton.isEmpty()) view.notice else view.notice.copy(button = "", wayOut = NbkWayOut.NOTHING)
    var cut by remember { mutableStateOf(false) }
    ScreenScaffold(
        Route.NBK_OWN_CARD, TITLE, onBack, compact = true, onTitleCut = { cut = it },
        actions = {
            if (!locked) IconButton({ send(NbkAction.CardSettings) }, Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_CARD_SETTINGS)) {
                Icon(Icons.Filled.Settings, contentDescription = "Card settings")
            }
        },
        bottomBar = {
            if (view.canShare) NbkButtonsBar {
                PinnedStatus(status, error = true)
                val link = view.link.reveal()
                if (link.isNotEmpty()) MainButton({ onShare(link) }, Modifier.wideButton()) { Text("Share link", textAlign = TextAlign.Center) }
                if (!large || link.isEmpty()) save()
            } else if (view.recordButton.isNotEmpty()) NbkButtonsBar {
                // The first card of the notebook, or the present one once more.
                val which = if (view.refused == NbkNoCard.NoCardYet) NbkWhichCard.NEXT else NbkWhichCard.AGAIN
                MainButton({ send(NbkAction.RecordCard(which, NbkCardForm.HASH)) }, Modifier.wideButton(Ids.NBK_RECORD_CARD)) { Text(view.recordButton, textAlign = TextAlign.Center) }
            } else if (asksWhose) NbkButtonsBar {
                // The shell asks again each time the page is opened.
                MainButton({ send(NbkAction.OwnCard) }, Modifier.wideButton(Ids.NBK_OWN_CARD)) { Text("Is this my card?", textAlign = TextAlign.Center) }
                TextButton(onBack, Modifier.wideButton(Ids.NBK_GO_BACK)) { Text(BACK, textAlign = TextAlign.Center) }
            } else if (view.state != NbkOwnCardState.NOT_KNOWN && notice.button.isEmpty()) NbkBackBar(BACK, onBack)
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            if (cut) NbkHeadline(TITLE, side)
            if (view.state == NbkOwnCardState.NOT_KNOWN) NbkWorking("Looking for your card…")
            view.chain?.text?.takeIf { it.isNotEmpty() }?.let { NbkCardBox("") { NbkBody(it) } }
            if (!ready) {
                if (!notice.isEmpty()) NbkNoticeBlock(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, view.number)) { wayOut(notice.wayOut) }
                return@Column
            }
            // While the question is up, the notice is about its answer and stands in it.
            if (view.question.ask == NbkCardAsk.NOTHING && !notice.isEmpty()) {
                NbkNoticeCard(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, view.number)) { wayOut(notice.wayOut) }
            }
            if (view.canShare) {
                NbkLarge(view.intro, side)
                CardCode(view.qr)
                if (view.qrText.isNotEmpty()) Text(view.qrText, side, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center)
            } else if (asksWhose) NbkCardBox("This card is not shared") { NbkBody("It was not made on this device. Say whether it is yours before you share it.") }
            Column(side) {
                Text("Name shown on the card", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(view.cardName.ifEmpty { "No name" }, style = MaterialTheme.typography.bodyLarge.forNames())
                Text("To change the name, make a new card in Card settings.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (view.words.words.isNotEmpty()) NbkOutlined {
                Text("Your check words, to read to the other person", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
                NbkWords(view.words)
            }
            // Only of a card that is the owner's: this publishes it.
            if (view.canShare && view.publishButton.isNotEmpty()) OutlinedCard(side) {
                NbkHeadRow(
                    view.publishButton, view.publishText, Icons.AutoMirrored.Filled.KeyboardArrowRight,
                    Modifier.clickable(role = Role.Button) { send(NbkAction.RecordCard(NbkWhichCard.AGAIN, NbkCardForm.WHOLE)) }.testTag(Ids.NBK_RECORD_CARD),
                )
            }
            Listed(view.restoredText, view.restored.map { it.line })
            Listed(view.notMadeHereText, view.notMadeHere.map { it.line })
            // At a large font the bar has room for one button.
            if (large && view.canShare && !view.link.isEmpty()) Column(side) { save() }
        }
    }
    if (!leaving) NbkAskAboutCard(view.question, view.number, NbkSenderProof.ON, guard, send, onBack, view.senderProof, view.notice)
}

/** The code of the card. One in parts moves: the other phone takes them one after the other. */
@Composable
private fun CardCode(parts: List<QrMatrix>) {
    if (parts.isEmpty()) return
    var shown by remember(parts) { mutableIntStateOf(0) }
    if (parts.size > 1) LaunchedEffect(parts) {
        while (true) { kotlinx.coroutines.delay(PART_MS); shown = (shown + 1) % parts.size }
    }
    // As large as the page is wide: the whole card is a dense code.
    QrCodeFill(parts[shown % parts.size], Modifier.padding(horizontal = screenMargin()).widthIn(max = 360.dp).fillMaxWidth().testTag(Ids.NBK_CARD_QR), description = "QR code of your contact card")
}

private const val BACK = "Back to notebook"
private const val TITLE = "My contact card"
private const val PART_MS = 300L

/** Cards that were found, with what to know about them first. */
@Composable
private fun Listed(text: String, lines: List<String>) {
    if (lines.isNotEmpty()) NbkCardBox("") {
        NbkBody(text)
        for (line in lines) Text(line, style = MaterialTheme.typography.titleSmall.forNames())
    }
}
