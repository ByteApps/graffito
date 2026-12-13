package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import androidx.compose.foundation.layout.fillMaxWidth
import com.byteapps.graffito.ui.QrCode
import com.byteapps.graffito.ui.QrCodeFill
import com.byteapps.graffito.ui.ShellTextField
import uniffi.graffito_shell.ModalsView
import uniffi.graffito_shell.QrMatrix

/** Rename a notebook (Modal.NB_RENAME): one native field, Save and Cancel. Dismiss = the shell's back (cancel). */
@Composable
fun NbRenameDialog(modals: ModalsView, onInput: (String) -> Long, onSave: (String) -> Unit, onCancel: () -> Unit, onDismiss: () -> Unit) {
    val field = com.byteapps.graffito.ui.rememberShellField(modals.nbRenameInput, uniffi.graffito_ffi.ViewSection.MODALS, onInput)
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.testTag(Ids.MODAL_NB_RENAME),
        title = { Text("Rename notebook") },
        text = {
            com.byteapps.graffito.ui.ExcludeFromAutofill()
            ShellTextField(
                state = field, singleLine = true, label = "Name",
                modifier = Modifier.testTag(Ids.MODAL_NB_RENAME_FIELD),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { onSave(field.text) }),
            )
        },
        confirmButton = { TextButton(onClick = { onSave(field.text) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NB_RENAME_SAVE)) { Text("Save") } },
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NB_RENAME_CANCEL)) { Text("Cancel") } },
    )
}

/** Speed up (RBF bump, Modal.BUMP_DIALOG): the new rate, the fee it implies, the minimum and any error. */
@Composable
fun BumpDialog(modals: ModalsView, onRate: (String) -> Long, onConfirm: () -> Unit, onCancel: () -> Unit) {
    AlertDialog(
        onDismissRequest = onCancel,
        modifier = Modifier.testTag(Ids.MODAL_BUMP),
        title = { Text(modals.bumpKind.ifEmpty { "Speed up" }) },
        text = {
            com.byteapps.graffito.ui.ExcludeFromAutofill()
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(modals.bumpCurrent, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                ShellTextField(
                    state = com.byteapps.graffito.ui.rememberShellField(modals.bumpRate, uniffi.graffito_ffi.ViewSection.MODALS, onRate),
                    singleLine = true, label = "New rate (sat/vB)",
                    modifier = Modifier.testTag(Ids.MODAL_BUMP_RATE),
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done),
                )
                Text(modals.bumpNewFee, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurface)
                Text(modals.bumpMin, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                if (modals.bumpError.isNotEmpty()) Text(modals.bumpError, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = { TextButton(onClick = onConfirm, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_BUMP_CONFIRM)) { Text("Review") } },
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NAV_BACK)) { Text("Cancel") } },
    )
}

/** The enlarged QR (Modal.QR_ZOOM). The shell does not say which QR was tapped; the host passes the one it knows (the tapped public-key row's, or the address). */
@Composable
fun QrZoomDialog(qr: QrMatrix?, description: String, title: String, onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        modifier = Modifier.testTag(Ids.MODAL_QR_ZOOM),
        title = { Text(title) },
        text = { if (qr != null) QrCodeFill(qr, Modifier.fillMaxWidth(), description) else Text("No QR code to show.") },
        confirmButton = { TextButton(onClick = onDismiss, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NAV_BACK)) { Text("Close") } },
    )
}
