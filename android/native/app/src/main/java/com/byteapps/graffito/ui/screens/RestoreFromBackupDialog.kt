package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.LocalOverlaySecurity
import uniffi.graffito_shell.UiView

/** Under the account field until it is refused. */
internal const val RESTORE_ACCOUNT_HINT = "If you never chose an account, it is 0."

/** Where the shell's reason for a refused restore goes. A text that is not one of the two is never left out. */
internal enum class RestoreRefusal { NONE, NETWORK, ACCOUNT, OTHER }

internal fun restoreRefusal(refused: String): RestoreRefusal = when (refused) {
    "" -> RestoreRefusal.NONE
    GoogleBackupWords.RESTORE_NETWORK_REFUSED -> RestoreRefusal.NETWORK
    GoogleBackupWords.RESTORE_ACCOUNT_REFUSED -> RestoreRefusal.ACCOUNT
    else -> RestoreRefusal.OTHER
}

/**
 * The two questions about a key read from the backup (Modal.RESTORE_FROM_BACKUP), over Welcome. The key is the
 * shell's: nothing about it is here. The shell says where the network starts and keeps no pick, so the picks are this
 * dialog's own until Confirm sends them, and the account goes as typed: the shell alone says what it refuses.
 * A tap outside does nothing, because Cancel throws the key away and it takes another unlock to get back here.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun RestoreFromBackupDialog(ui: UiView, onConfirm: (network: String, account: String) -> Unit, onCancel: () -> Unit) {
    var network by rememberSaveable(ui.restoreNetwork) { mutableStateOf(ui.restoreNetwork) }
    var account by rememberSaveable { mutableStateOf("0") }
    val running = ui.restoreConfirming
    val refusal = restoreRefusal(ui.restoreRefused)
    val networkLine = remember { BringIntoViewRequester() }
    val accountLine = remember { BringIntoViewRequester() }
    val otherLine = remember { BringIntoViewRequester() }
    LaunchedEffect(refusal, running) {
        // A request before the line is placed moves nothing.
        if (!running) withFrameNanos {}
        if (!running) when (refusal) {
            RestoreRefusal.NONE -> {}
            RestoreRefusal.NETWORK -> networkLine.bringIntoView()
            RestoreRefusal.ACCOUNT -> accountLine.bringIntoView()
            RestoreRefusal.OTHER -> otherLine.bringIntoView()
        }
    }
    AlertDialog(
        onDismissRequest = { if (!running) onCancel() },
        properties = DialogProperties(dismissOnClickOutside = false, securePolicy = LocalOverlaySecurity.current.policy()),
        modifier = Modifier.testTag(Ids.MODAL_RESTORE_FROM_BACKUP),
        title = { Text("Open your saved key") },
        text = {
            ExcludeFromAutofill()
            Column(Modifier.verticalScroll(rememberScrollState())) {
                Text("Choose the network and account you used with this key. If you're not sure, keep what is selected.", style = MaterialTheme.typography.bodyMedium)
                Text(
                    "Network", Modifier.padding(top = 16.dp, bottom = 4.dp).semantics { heading() },
                    style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurface,
                )
                Column(Modifier.selectableGroup()) {
                    for (name in ui.restoreNetworks) NetworkRow(name, name == network, enabled = !running) { network = name }
                }
                if (refusal == RestoreRefusal.NETWORK) Refused(ui.restoreRefused, Modifier.bringIntoViewRequester(networkLine))
                OutlinedTextField(
                    value = account, onValueChange = { account = it },
                    modifier = Modifier.fillMaxWidth().padding(top = 16.dp).bringIntoViewRequester(accountLine).testTag(Ids.RESTORE_ACCOUNT_FIELD),
                    enabled = !running, singleLine = true, isError = refusal == RestoreRefusal.ACCOUNT,
                    label = { Text("Account number") },
                    supportingText = { if (refusal == RestoreRefusal.ACCOUNT) Refused(ui.restoreRefused) else Text(RESTORE_ACCOUNT_HINT) },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
                )
                if (refusal == RestoreRefusal.OTHER) Refused(ui.restoreRefused, Modifier.padding(top = 8.dp).bringIntoViewRequester(otherLine))
            }
        },
        confirmButton = {
            // The dialog's own, read in here: the one outside belongs to the window under it and leaves the keyboard up,
            // over the refusal.
            val focus = LocalFocusManager.current
            val live = if (running) Modifier.semantics { liveRegion = LiveRegionMode.Polite } else Modifier
            TextButton(
                onClick = { focus.clearFocus(); onConfirm(network, account) }, enabled = !running,
                modifier = Modifier.heightIn(min = 48.dp).then(live).testTag(Ids.CONFIRM_RESTORE),
            ) {
                if (running) {
                    CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp, color = LocalContentColor.current)
                    Text("One moment…", Modifier.padding(start = 8.dp))
                } else {
                    Text("Open key")
                }
            }
        },
        dismissButton = {
            TextButton(onClick = onCancel, enabled = !running, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CANCEL_RESTORE)) { Text("Cancel") }
        },
    )
}

@Composable
private fun NetworkRow(name: String, selected: Boolean, enabled: Boolean, onPick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp)
            .selectable(selected = selected, enabled = enabled, role = Role.RadioButton, onClick = onPick)
            .testTag(Ids.restoreNetwork(name)),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected = selected, onClick = null, enabled = enabled)
        Text(name, Modifier.padding(start = 16.dp).alpha(if (enabled) 1f else 0.38f), style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurface)
    }
}

/** The shell's reason, right under what it is about, and read out when it appears. */
@Composable
private fun Refused(text: String, modifier: Modifier = Modifier) {
    Text(
        text, modifier.semantics { liveRegion = LiveRegionMode.Polite }.testTag(Ids.RESTORE_REFUSED),
        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.error,
    )
}
