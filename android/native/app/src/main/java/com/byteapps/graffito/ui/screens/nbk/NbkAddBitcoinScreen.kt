package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.QrCode
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.screens.GroupedAddress
import com.byteapps.graffito.ui.screens.PinnedBar
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAddBitcoinView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction

/** "Add bitcoin": the address of the open notebook as a QR code and in words, with "Copy address" pinned. */
@Composable
fun NbkAddBitcoinScreen(view: NbkAddBitcoinView, dispatch: (Action) -> Unit, onShare: (String) -> Unit, onBack: () -> Unit) {
    ScreenScaffold(
        Route.NBK_ADD_BITCOIN, "Add bitcoin", onBack, compact = true,
        bottomBar = {
            if (view.address.isNotEmpty() && view.copyButton.isNotEmpty()) PinnedBar {
                MainButton(
                    onClick = { dispatch(Action.Ui(UiAction.CopyText("address", RedactedSecret(view.address)))) },
                    modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp).heightIn(min = 48.dp).testTag(Ids.COPY_TEXT),
                ) { Text(view.copyButton, textAlign = TextAlign.Center) }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(bottom = 16.dp),
            horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            val notice = view.notice
            // What is on the way to it.
            val incoming: @Composable () -> Unit = {
                for (payment in view.incoming) NbkCardBox("", IN_A_LIST, icon = null) { NbkBody(payment.line) }
            }
            // At a large font they come after the address, so that the QR code is on the first screen.
            val incomingLast = LocalDensity.current.fontScale >= 1.5f
            val button = { wayOutAction(notice.wayOut, view.number)?.let(dispatch); Unit }
            if (view.address.isEmpty()) {
                if (!notice.isEmpty()) NbkNoticeBlock(notice, Ids.NBK_ADDRESS_NOTICE, wayOutTag(notice.wayOut, view.number), onButton = button)
                incoming()
            } else {
                if (!notice.isEmpty()) NbkCardBox(notice.title, IN_A_LIST.testTag(Ids.NBK_ADDRESS_NOTICE)) {
                    NbkBody(notice.text)
                    if (notice.button.isNotEmpty()) NbkCardButton(notice.button, wayOutTag(notice.wayOut, view.number), button)
                    if (view.oldAddressButton.isNotEmpty()) TextButton(
                        onClick = { dispatch(Action.Nbk(NbkAction.UseOldAddress)) },
                        modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NBK_USE_OLD_ADDRESS),
                    ) { Text(view.oldAddressButton) }
                }
                if (!incomingLast) incoming()
                Text(view.intro, side, style = MaterialTheme.typography.bodyLarge)
                QrCode(view.addressQr, 248.dp, Modifier.testTag(Ids.NBK_ADDRESS_QR), description = "QR code of the address")
                // Copy sends it unspaced.
                GroupedAddress(view.address, side.testTag(Ids.NBK_ADDRESS), textAlign = TextAlign.Center)
                if (incomingLast) incoming()
                if (view.addressNote.isNotEmpty()) Text(
                    view.addressNote, side, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                TextButton(onClick = { onShare(view.address) }, modifier = Modifier.widthIn(min = 48.dp).heightIn(min = 48.dp)) { Text("Share address") }
            }
        }
    }
}
