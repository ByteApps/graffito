package com.byteapps.graffito.ui.screens

import com.byteapps.graffito.ui.successColor
import com.byteapps.graffito.ui.MainButton
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.ShellTextField
import com.byteapps.graffito.ui.rememberShellField
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.ContactItem
import uniffi.graffito_shell.ModalsView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiView

/** Opened from Settings to edit the list; the other modes ("compose", "sweep") pick somebody. */
private fun managing(ui: UiView): Boolean = ui.pickMode == "manage"

/** The contacts screen's title: the list opened from Settings, the recipient picker of compose, adding a recipient to a multi-recipient note, and the sweep destination picker. */
fun contactsTitle(ui: UiView): String = when {
    managing(ui) -> "Contacts"
    ui.pickingExtra -> "Add recipient"
    ui.pickMode == "sweep" -> "Send all funds to"
    else -> "Send to"
}

class ContactsCallbacks(
    /** `"self"` or an address. */
    val onPick: (String) -> Unit,
    val onAddress: (String) -> Long,
    val onRename: (address: String, name: String, synced: Boolean) -> Unit,
    val onRemove: (address: String, name: String) -> Unit,
    val onBack: () -> Unit,
    /** Open the QR scanner for a recipient address. */
    val onScan: () -> Unit = {},
)

/**
 * Contacts (shell route `Contacts`): the recipient picker. A sectioned list: a note to yourself (not when
 * sweeping or adding an extra recipient), an address to send to (typed or pasted) and the recent
 * recipients, each with an "Edit contact" and Remove menu. "Scan QR code" opens the camera scanner (a scanned address goes
 * straight to Compose); the iCloud "Sync now" button is Apple-only.
 *
 * Opened from Settings it edits the list instead: a tapped row, a typed and a scanned address all open the contact
 * editor (the shell does that for `PickContact`), so a row's menu has only Remove.
 */
@Composable
fun ContactsScreen(ui: UiView, cb: ContactsCallbacks) {
    val sweep = ui.pickMode == "sweep"
    val manage = managing(ui)
    val address = rememberShellField(ui.contactInput, ViewSection.UI, cb.onAddress)
    ScreenScaffold(Route.CONTACTS, contactsTitle(ui), cb.onBack, compact = true) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).imePadding().verticalScroll(rememberScrollState()).padding(horizontal = rowInset()).padding(bottom = 24.dp)) {
            if (!sweep && !manage && !ui.pickingExtra) {
                Section("Note to yourself")
                ListItem(
                    headlineContent = { Text("My notebook", style = MaterialTheme.typography.titleMedium) },
                    supportingContent = { Text("A note in your own notebook.") },
                    modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable { cb.onPick("self") }.testTag(Ids.PICK_CONTACT),
                )
                HorizontalDivider()
            }
            Section(if (manage) "Add a contact" else if (sweep) "Destination address" else "Send to an address")
            // Sweep leaves the wallet: the destination is an external address (moving coins between notebooks is Consolidate).
            if (sweep) {
                Text(
                    "Every notebook's coins go to this address in one transaction. The network fee comes out of the total.",
                    Modifier.padding(horizontal = 16.dp, vertical = 4.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            ExcludeFromAutofill()
            ShellTextField(
                address, Modifier.padding(horizontal = 16.dp, vertical = 4.dp), label = "Bitcoin address", placeholder = "bc1…", singleLine = true,
                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false, imeAction = ImeAction.Done),
                keyboardActions = KeyboardActions(onDone = { cb.onPick(address.text) }),
                isError = ui.status.isNotEmpty(),
                supportingText = ui.status.takeIf { it.isNotEmpty() }?.let { s -> { Text(s, Modifier.testTag(Ids.STATUS)) } },
            )
            MainButton(
                onClick = { cb.onPick(address.text) }, enabled = address.text.isNotBlank(),
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp).heightIn(min = 48.dp).testTag(Ids.PICK_CONTACT),
            ) { Text(if (manage) "Add contact" else if (sweep) "Send all funds here" else "Use this address") }
            androidx.compose.material3.OutlinedButton(
                onClick = cb.onScan,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp).heightIn(min = 48.dp).testTag(Ids.CONTACT_SCAN),
            ) {
                androidx.compose.material3.Icon(com.byteapps.graffito.ui.QrScannerIcon, contentDescription = null)
                Text("Scan QR code", Modifier.padding(start = 8.dp))
            }
            if (ui.contacts.isEmpty()) {
                // Its action is on screen above: the address field and Scan QR code.
                EmptyState("No contacts yet", if (manage) "Add one above. People you write to appear here too." else "People you write to appear here.")
            }
            if (ui.contacts.isNotEmpty()) {
                Section(if (manage) "Your contacts" else "Recent")
                ui.contacts.forEachIndexed { i, c ->
                    ContactRow(i, c, cb, manage)
                    HorizontalDivider()
                }
            }
        }
    }
}

@Composable
private fun Section(text: String) {
    Text(
        text, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 20.dp, bottom = 4.dp).semantics { heading() },
    )
}

@Composable
private fun ContactRow(index: Int, c: ContactItem, cb: ContactsCallbacks, manage: Boolean) {
    var menu by remember { mutableStateOf(false) }
    ListItem(
        leadingContent = when (c.syncStatus) {
            // 1 = outcome not known yet, 2 = reached the cloud, 3 = the cloud is unavailable (iCloud, Apple apps). 0 shows nothing.
            1 -> ({ Icon(Icons.Filled.Refresh, contentDescription = "Syncing") })
            2 -> ({ Icon(Icons.Filled.CheckCircle, contentDescription = "Synced", tint = successColor) })
            3 -> ({ Icon(Icons.Filled.Warning, contentDescription = "Not synced", tint = MaterialTheme.colorScheme.onSurface) })
            else -> null
        },
        headlineContent = {
            if (c.name.isEmpty()) MonoText(c.address, Modifier.testTag(Ids.contactRowName(index)), style = MaterialTheme.typography.bodyMedium, middle = true)
            else Text(c.name, Modifier.testTag(Ids.contactRowName(index)), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
        },
        supportingContent = if (c.name.isNotEmpty() || c.pq) ({
            Column {
                if (c.name.isNotEmpty()) MonoText(c.address, middle = true)
                if (c.pq) Text("Quantum key", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }) else null,
        trailingContent = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Box {
                    IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Icon(Icons.Filled.MoreVert, contentDescription = "Contact options")
                    }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        // The tap on the row edits already when the list is there to be edited.
                        if (!manage) DropdownMenuItem(
                            text = { Text("Edit contact") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.START_RENAME),
                            onClick = { menu = false; cb.onRename(c.address, c.name, c.synced) },
                        )
                        DropdownMenuItem(
                            text = { Text("Remove", color = MaterialTheme.colorScheme.error) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CONFIRM_REMOVE),
                            onClick = { menu = false; cb.onRemove(c.address, c.name) },
                        )
                    }
                }
            }
        },
        modifier = Modifier.heightIn(min = 72.dp).clickable(onClickLabel = if (manage) "Edit contact" else null) { cb.onPick(c.address) }.testTag(Ids.contactRow(index)),
    )
}

/**
 * Name a contact (Modal.RENAME_ADDRESS): the name, and the contact's post-quantum public key (set or removed).
 * A key pasted (or read from a file) is applied by Save itself: Save sets the key first, and only when the shell
 * accepted it saves the name and closes. A refused key shows the shell's error under the field and the dialog
 * stays open. An address that is not saved yet (Contacts opened from Settings) is a new contact, added by Save.
 * The iCloud "Save to iCloud" choice is Apple-only. Cancel and dismiss are the shell's `CancelRename`.
 */
@Composable
fun RenameContactDialog(
    ui: UiView,
    modals: ModalsView,
    onName: (String) -> Long,
    onPqText: (String) -> Long,
    onPqSet: (String) -> Unit,
    onPqRemove: () -> Unit,
    onPqFile: () -> Unit,
    onSave: (String) -> Unit,
    onCancel: () -> Unit,
) {
    val initialName = remember { modals.renameInput }
    // Decided when the editor opens: a key the shell accepts adds the contact while the dialog is still up. The shell
    // sends a saved contact's address as the list spells it, so an exact comparison is right.
    val isNew = remember(ui.renameAddress) { ui.contacts.none { it.address == ui.renameAddress } }
    val name = rememberShellField(modals.renameInput, ViewSection.MODALS, onName)
    // Editing the key cancels a Save that is still waiting for the shell's answer about the previous text.
    var waiting by remember { mutableStateOf(false) }
    val pq = rememberShellField(modals.renamePqInput, ViewSection.MODALS) { waiting = false; onPqText(it) }
    val hasKey = ui.renamePqDisplay.isNotEmpty()
    // The shell took the key (it now shows as set): finish the Save.
    LaunchedEffect(waiting, ui.renamePqDisplay) {
        if (waiting && ui.renamePqDisplay.isNotEmpty()) { waiting = false; onSave(name.text) }
    }
    // "Remove quantum key" takes effect on Save, like a pasted key does; Cancel drops it.
    var removeKey by remember { mutableStateOf(false) }
    val save = {
        if (hasKey && removeKey) { onPqRemove(); onSave(name.text) }
        else if (!hasKey && pq.text.isNotBlank()) { waiting = true; onPqSet(pq.text) } else onSave(name.text)
    }
    val optional: (@Composable () -> Unit)? = if (isNew) ({ Text("Optional") }) else null
    AlertDialog(
        onDismissRequest = onCancel,
        modifier = Modifier.testTag(Ids.MODAL_RENAME_ADDRESS),
        title = { Text(if (isNew) "New contact" else if (managing(ui) || initialName.isNotEmpty()) "Edit contact" else "Name this contact") },
        text = {
            ExcludeFromAutofill()
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                // Nobody has checked a new address yet: it is shown whole, so that a scan can be compared.
                if (isNew) GroupedAddress(ui.renameAddress) else MonoText(ui.renameAddress, middle = true)
                ShellTextField(
                    name, Modifier.testTag(Ids.MODAL_RENAME_ADDRESS_FIELD), singleLine = true, label = "Name", placeholder = if (isNew) null else "Leave empty to clear the name",
                    supportingText = optional,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Next),
                )
                // A new contact has only the field, whose label says it: without the heading "From file…" stays in sight at 200 %.
                if (!isNew) Text("Quantum key", style = MaterialTheme.typography.titleSmall)
                if (hasKey) {
                    Text(ui.renamePqDisplay, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (removeKey) {
                        Text("The key is removed when you save.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
                        TextButton(onClick = { removeKey = false }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Keep the key") }
                    } else {
                        OutlinedButton(onClick = { removeKey = true }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CONTACT_PQ_REMOVE)) { Text("Remove quantum key") }
                    }
                } else {
                    ShellTextField(
                        pq, singleLine = true, label = "Quantum public key", placeholder = "Paste it here",
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { save() }),
                        isError = modals.renamePqError.isNotEmpty(),
                        supportingText = modals.renamePqError.takeIf { it.isNotEmpty() }?.let { e -> { Text(e) } } ?: optional,
                    )
                    TextButton(onClick = onPqFile, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CONTACT_PQ_FILE)) { Text("From file…") }
                }
            }
        },
        confirmButton = { TextButton(onClick = { save() }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SAVE_RENAME)) { Text("Save") } },
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CANCEL_RENAME)) { Text("Cancel") } },
    )
}

/** Remove a contact (Modal.CONFIRM_REMOVE_ADDRESS): its name and quantum key go with it. Cancel is the shell's `CancelRemove`. */
@Composable
fun RemoveContactDialog(ui: UiView, modals: ModalsView, onRemove: (String) -> Unit, onCancel: () -> Unit) {
    AlertDialog(
        onDismissRequest = onCancel,
        modifier = Modifier.testTag(Ids.MODAL_CONFIRM_REMOVE),
        title = { Text("Remove this contact?") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (modals.confirmRemoveName.isNotEmpty()) Text(modals.confirmRemoveName, style = MaterialTheme.typography.titleMedium)
                MonoText(ui.confirmRemoveAddress, middle = true)
                Text(
                    "Any name or quantum key saved with it is deleted. Sending to this address again adds it back without them.",
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { onRemove(ui.confirmRemoveAddress) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.REMOVE_CONTACT)) {
                Text("Remove", color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CANCEL_REMOVE)) { Text("Cancel") } },
    )
}
