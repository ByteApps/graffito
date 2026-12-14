package com.byteapps.graffito.ui.screens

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
import androidx.compose.material3.Badge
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

/** The contacts screen's title: it is the recipient picker of compose, adding a recipient to a multi-recipient note, and the sweep destination picker. */
fun contactsTitle(ui: UiView): String = when {
    ui.pickingExtra -> "Add recipient"
    ui.pickMode == "sweep" -> "Sweep to"
    else -> "Send to"
}

class ContactsCallbacks(
    /** `"self"` or an address. */
    val onPick: (String) -> Unit,
    val onScan: () -> Unit,
    val onAddress: (String) -> Long,
    val onRename: (address: String, name: String, synced: Boolean) -> Unit,
    val onRemove: (address: String, name: String) -> Unit,
    val onBack: () -> Unit,
)

/**
 * Contacts (shell route `Contacts`): the recipient picker. A sectioned list: a note to yourself (not when
 * sweeping or adding an extra recipient), an address to send to (typed, pasted or scanned) and the recent
 * recipients, each with a Rename and Remove menu. The iCloud "Sync now" button is Apple-only and not here.
 */
@Composable
fun ContactsScreen(ui: UiView, cb: ContactsCallbacks) {
    val sweep = ui.pickMode == "sweep"
    val address = rememberShellField(ui.contactInput, ViewSection.UI, cb.onAddress)
    ScreenScaffold(Route.CONTACTS, contactsTitle(ui), cb.onBack, compact = true) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).imePadding().verticalScroll(rememberScrollState()).padding(bottom = 24.dp)) {
            if (!sweep && !ui.pickingExtra) {
                Section("Note to yourself")
                ListItem(
                    headlineContent = { Text("Self — my notebook", style = MaterialTheme.typography.titleMedium) },
                    supportingContent = { Text("A note in your own notebook.") },
                    modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).clickable { cb.onPick("self") }.testTag(Ids.PICK_CONTACT),
                )
                HorizontalDivider()
            }
            Section(if (sweep) "Destination address" else "Send to an address")
            ExcludeFromAutofill()
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                Column(Modifier.weight(1f)) {
                    ShellTextField(
                        address, label = "Taproot or SegWit address", singleLine = true,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, autoCorrectEnabled = false, imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { cb.onPick(address.text) }),
                        isError = ui.status.isNotEmpty(),
                        supportingText = ui.status.takeIf { it.isNotEmpty() }?.let { s -> { Text(s, Modifier.testTag(Ids.STATUS)) } },
                    )
                }
                TextButton(onClick = cb.onScan, modifier = Modifier.heightIn(min = 56.dp).testTag(Ids.CONTACT_SCAN)) { Text("Scan") }
            }
            Button(
                onClick = { cb.onPick(address.text) }, enabled = address.text.isNotBlank(),
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp).heightIn(min = 48.dp).testTag(Ids.PICK_CONTACT),
            ) { Text(if (sweep) "Sweep here" else "Use this address") }
            // Sweep leaves the wallet: the destination is an external address (moving coins between notebooks is Consolidate).
            if (sweep) {
                Text(
                    "The whole wallet, every notebook's coins, goes to this address in one transaction.",
                    Modifier.padding(horizontal = 16.dp, vertical = 8.dp), style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (ui.contacts.isNotEmpty()) {
                Section("Recent")
                ui.contacts.forEachIndexed { i, c ->
                    ContactRow(i, c, cb)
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
private fun ContactRow(index: Int, c: ContactItem, cb: ContactsCallbacks) {
    var menu by remember { mutableStateOf(false) }
    ListItem(
        leadingContent = when (c.syncStatus) {
            // 1 = outcome not known yet, 2 = reached the cloud, 3 = the cloud is unavailable (iCloud, Apple apps). 0 shows nothing.
            1 -> ({ Icon(Icons.Filled.Refresh, contentDescription = "Syncing") })
            2 -> ({ Icon(Icons.Filled.CheckCircle, contentDescription = "Synced", tint = MaterialTheme.colorScheme.primary) })
            3 -> ({ Icon(Icons.Filled.Warning, contentDescription = "Not synced", tint = MaterialTheme.colorScheme.tertiary) })
            else -> null
        },
        headlineContent = {
            if (c.name.isEmpty()) MonoText(c.address, Modifier.testTag(Ids.contactRowName(index)), style = MaterialTheme.typography.bodyMedium, middle = true)
            else Text(c.name, Modifier.testTag(Ids.contactRowName(index)), maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
        },
        supportingContent = if (c.name.isNotEmpty()) ({ MonoText(c.address, middle = true) }) else null,
        trailingContent = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                if (c.pq) Badge(Modifier.padding(end = 4.dp)) { Text("PQ") }
                Box {
                    IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                        Icon(Icons.Filled.MoreVert, contentDescription = "Contact options")
                    }
                    DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                        DropdownMenuItem(
                            text = { Text("Rename") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.START_RENAME),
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
        modifier = Modifier.heightIn(min = 72.dp).clickable { cb.onPick(c.address) }.testTag(Ids.contactRow(index)),
    )
}

/**
 * Name a contact (Modal.RENAME_ADDRESS): the name, and the contact's post-quantum public key (set or removed).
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
    onSave: (String) -> Unit,
    onCancel: () -> Unit,
) {
    val name = rememberShellField(modals.renameInput, ViewSection.MODALS, onName)
    val pq = rememberShellField(modals.renamePqInput, ViewSection.MODALS, onPqText)
    AlertDialog(
        onDismissRequest = onCancel,
        modifier = Modifier.testTag(Ids.MODAL_RENAME_ADDRESS),
        title = { Text("Name this contact") },
        text = {
            ExcludeFromAutofill()
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                MonoText(ui.renameAddress, middle = true)
                ShellTextField(
                    name, Modifier.testTag(Ids.MODAL_RENAME_ADDRESS_FIELD), singleLine = true, label = "Name", placeholder = "Leave empty to clear the name",
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { onSave(name.text) }),
                )
                Text("Quantum key", style = MaterialTheme.typography.titleSmall)
                if (ui.renamePqDisplay.isNotEmpty()) {
                    Text(ui.renamePqDisplay, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    OutlinedButton(onClick = onPqRemove, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CONTACT_PQ_REMOVE)) { Text("Remove quantum key") }
                } else {
                    ShellTextField(
                        pq, singleLine = true, label = "Their quantum public key", placeholder = "Paste it here",
                        keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, imeAction = ImeAction.Done),
                        keyboardActions = KeyboardActions(onDone = { onPqSet(pq.text) }),
                    )
                    OutlinedButton(
                        onClick = { onPqSet(pq.text) }, enabled = pq.text.isNotBlank(),
                        modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CONTACT_PQ_SET),
                    ) { Text("Set quantum key") }
                }
                if (modals.renamePqError.isNotEmpty()) Text(modals.renamePqError, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error)
            }
        },
        confirmButton = { TextButton(onClick = { onSave(name.text) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SAVE_RENAME)) { Text("Save") } },
        dismissButton = { TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CANCEL_RENAME)) { Text("Cancel") } },
    )
}

/** Remove a contact (Modal.CONFIRM_REMOVE_ADDRESS): it only leaves the recents. Cancel is the shell's `CancelRemove`. */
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
                    "Only removes it from recents. Sending to this address again adds it back.",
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
