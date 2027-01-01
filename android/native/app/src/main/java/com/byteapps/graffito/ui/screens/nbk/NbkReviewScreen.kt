package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.PublicIcon
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.GroupedAddress
import com.byteapps.graffito.ui.screens.MonoText
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkLockTime
import uniffi.graffito_shell.NbkReviewView
import uniffi.graffito_shell.NbkTextFrom
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWhat
import uniffi.graffito_shell.Route

/**
 * "Review": what the signed transaction is, read back from its bytes by the shell, before it goes out. Only the button
 * sends, and only the review that is shown ([NbkReviewView.id]), once.
 */
@Composable
fun NbkReviewScreen(view: NbkReviewView, notebook: NbkView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebookIsOpen(notebook, it.number, it.name) }, isPrivate = { it.showsPrivateText }) { drawn ->
        ReviewPage(drawn, notebook, if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
    }

private val SENT_SAVER = OfThisProcess("")

@Composable
private fun ReviewPage(view: NbkReviewView, notebook: NbkView, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    // The review that was sent from here. A second tap, also after a rotation, finds it. If the shell could not send it, it
    // has no id any more, and a new review has another one.
    var sent by rememberSaveable(stateSaver = SENT_SAVER) { mutableStateOf("") }
    val sending = view.id.isNotEmpty() && sent == view.id
    val public = view.what is NbkWhat.Public

    ScreenScaffold(
        Route.NBK_REVIEW, "Review", onBack, compact = true,
        bottomBar = {
            if (view.backButton.isNotEmpty()) NbkBackBar(view.backButton, onBack)
            else if (view.id.isNotEmpty() && view.sendButton.isNotEmpty()) NbkCommitBar(
                view.sendButton, Ids.NBK_SEND, if (public) PublicIcon else Icons.Filled.Lock, enabled = view.canSend, busy = sending,
                reason = view.refusedShort,
            ) {
                if (view.canSend && !sending) { sent = view.id; send(NbkAction.Send(view.id)) }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            // Locked, or nothing is reviewed: the shell has no page.
            if (view.name.isEmpty()) {
                if (!notebook.notice.isEmpty()) NbkNoticeBlock(notebook.notice, Ids.NBK_STATUS, wayOutTag(notebook.notice.wayOut, notebook.number)) {
                    wayOutFromPage(notebook.notice.wayOut, notebook.number)?.let(dispatch)
                }
                return@Column
            }
            NbkReasonCard(view.refusedNotice) { wayOutFromPage(view.refusedNotice.wayOut, view.number)?.let(dispatch) }
            if (view.ofText.isNotEmpty()) NbkInfoCard(view.ofText)
            NbkWarnings(view.warnings)
            if (view.id.isEmpty()) {
                if (view.refused == null) NbkMaking()
                return@Column
            }
            if (public) NbkCardBox("", icon = null) {
                NbkWhatItIs(view, PublicIcon)
                NbkSignedText(view, Modifier)
            } else {
                NbkWhatItIs(view, Icons.Filled.Lock, Modifier.padding(horizontal = screenMargin()))
            }
            if (view.firstNote.text.isNotEmpty()) NbkInfoCard(view.firstNote.text, Ids.NBK_FIRST_NOTE)
            if (!public) NbkSignedText(view, Modifier.padding(horizontal = screenMargin()))
            if (view.bringsCardText.isNotEmpty()) NbkInfoCard(view.bringsCardText)
            NbkCostCard(view.costs)
            NbkStaysCard(view)
            if (view.afterText.isNotEmpty()) NbkInfoCard(view.afterText)
            NbkDetails(view)
        }
    }
    if (!leaving) NbkAskQuestion(view.question, view.id, send)
}

/** What of the bitcoin in the notebook does not go along, and why. */
@Composable
internal fun NbkStaysCard(view: NbkReviewView) {
    if (view.stays.text.isNotEmpty()) NbkOutlined(Modifier.testTag(Ids.NBK_STAYS)) {
        NbkBody(view.stays.text)
        for (coin in view.stays.coins) NbkBody("${satsLine(coin.sats)}: ${whyStaysLabel(coin.why)}")
    }
}

/** The shell signs it, or asks the server for it. */
@Composable
internal fun NbkMaking() = NbkWorking("Preparing…", Ids.NBK_SENDING)

/** A page that waits for the shell, and for what. */
@Composable
internal fun NbkWorking(text: String, tag: String = Ids.NBK_STATUS, spinner: @Composable () -> Unit = { NbkSpinner() }) = Row(
    Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 24.dp).testTag(tag).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite },
    horizontalArrangement = Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally), verticalAlignment = Alignment.CenterVertically,
) {
    spinner()
    Text(text, style = MaterialTheme.typography.bodyLarge)
}

/** What it is and who can read it, whole and first; under it who else could, and what strangers see all the same. */
@Composable
internal fun NbkWhatItIs(view: NbkReviewView, icon: androidx.compose.ui.graphics.vector.ImageVector, modifier: Modifier = Modifier) = Column(modifier, verticalArrangement = Arrangement.spacedBy(8.dp)) {
    NbkIconLine(icon, view.whatLine, MaterialTheme.typography.titleLarge.forNames(), Modifier.testTag(Ids.NBK_WHAT).semantics(mergeDescendants = true) { heading() })
    if (view.whatText.isNotEmpty()) Text(view.whatText, style = MaterialTheme.typography.bodyMedium)
    if (view.whatDetail.isNotEmpty()) Text(view.whatDetail, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** The text as it is in the signed bytes. */
@Composable
internal fun NbkSignedText(view: NbkReviewView, modifier: Modifier) = OutlinedCard(modifier.fillMaxWidth()) {
    Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        if (view.textFrom == NbkTextFrom.NOT_SHOWN) NbkBody(view.textMissing)
        else {
            Text(view.textLabel, style = MaterialTheme.typography.labelMedium)
            Text(view.text.reveal(), Modifier.testTag(Ids.NBK_REVIEW_TEXT), style = MaterialTheme.typography.bodyLarge)
        }
        if (view.permanent.isNotEmpty()) Text(view.permanent, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

@Composable
internal fun NbkInfoCard(text: String, tag: String = "", icon: ImageVector = Icons.Filled.Info) = NbkCardBox("", if (tag.isEmpty()) Modifier else Modifier.testTag(tag), icon = null) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Icon(icon, contentDescription = null)
        Text(text, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
    }
}

/** Every coin that goes in and everything that comes out, in the order of the transaction. */
@Composable
internal fun NbkDetails(view: NbkReviewView) = NbkMoreCard("Transaction details", view.detailsLine, Ids.NBK_DETAILS) {
    Text("Goes in", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleSmall)
    view.inputs.forEachIndexed { n, coin ->
        Column(Modifier.testTag(Ids.nbkInput(n))) {
            NbkBody((coin.sats?.let(::satsLine) ?: "Amount not known") + if (coin.ours) " from this notebook" else ", not yours")
            MonoText("${coin.id}:${coin.output}")
        }
    }
    HorizontalDivider()
    Text("Comes out", Modifier.semantics { heading() }, style = MaterialTheme.typography.titleSmall)
    view.outputs.forEachIndexed { n, out ->
        Column(Modifier.testTag(Ids.nbkOutput(n))) {
            NbkBody(out.line)
            if (out.address.isNotEmpty()) GroupedAddress(out.address)
        }
    }
    HorizontalDivider()
    NbkBody("Size: ${grouped(view.vsize)} vB")
    view.costs.feePerKvb?.let { NbkBody("Fee: ${rateLine(it)}") }
    when (val lock = view.lockTime) {
        is NbkLockTime.Nothing -> Unit
        // The network takes it in the block after it.
        is NbkLockTime.Height -> NbkBody("Lock height: ${grouped(lock.height.toULong())}")
        is NbkLockTime.Time -> NbkBody("Lock time: ${lockTime(lock.time)}")
    }
    NbkBody("Transaction ID")
    MonoText(view.id)
}

@Composable
private fun lockTime(unix: UInt): String = formatBlockTime(
    unix.toULong(), System.currentTimeMillis(), java.time.ZoneId.systemDefault(),
    android.text.format.DateFormat.is24HourFormat(androidx.compose.ui.platform.LocalContext.current), java.util.Locale.getDefault(),
)
