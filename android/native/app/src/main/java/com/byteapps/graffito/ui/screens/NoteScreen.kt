package com.byteapps.graffito.ui.screens

import com.byteapps.graffito.ui.noteReading
import com.byteapps.graffito.ui.MainButton
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.ShellTextField
import uniffi.graffito_shell.NoteView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiView

/** What the note screen asks of its host; each maps to one shell action or platform call. */
class NoteCallbacks(
    val onReply: () -> Unit,
    val onReplyAll: () -> Unit,
    val onCopyText: (String) -> Unit,
    val onCopyTxid: (String) -> Unit,
    val onShare: (String) -> Unit,
    val onOpenWeb: () -> Unit,
    val onRebroadcast: () -> Unit,
    val onSpeedUp: () -> Unit,
    val onPassphrase: (String) -> Long,
    val onUnlock: () -> Unit,
    val onBack: () -> Unit,
)

/**
 * Note detail in the approved mockup's shape: a small top bar with Reply and an
 * overflow menu (Copy text, Share, Reply all, Send again, Copy transaction ID, Open in web
 * viewer), a mail-style header, hairline dividers around the body and one status line with
 * "Speed up" as a text button. Send again (`noteCanResend`) and Speed up (`noteBumpable`) are
 * offered exactly when the shell says they would be accepted. Every value is a structured
 * field of the note view (sender, time, status, height, body); nothing is parsed from the
 * shell's combined `note_detail` text.
 */
@Composable
fun NoteScreen(ui: UiView, view: NoteView, notebookTitle: String, cb: NoteCallbacks) {
    // Everything comes from the structured fields; the shell's combined `note_detail` string is not read.
    val canResend = view.noteCanResend
    // Orphaned and Dropped notes offer "Send again" under the status (when the shell accepts it), not in the menu.
    val resendHere = view.noteStatus == uniffi.graffito_shell.NoteStatus.ORPHANED || view.noteStatus == uniffi.graffito_shell.NoteStatus.DROPPED
    val locked = ui.noteLocked
    val body = view.noteBody
    var menu by rememberSaveable { mutableStateOf(false) }
    var confirmShare by rememberSaveable { mutableStateOf(false) }
    ScreenScaffold(
        Route.NOTE, "Note", cb.onBack, compact = true,
        actions = {
            if (view.noteReplyAddress.isNotEmpty()) {
                IconButton(onClick = cb.onReply, enabled = !locked, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NOTE_REPLY)) {
                    Icon(com.byteapps.graffito.ui.ReplyIcon, contentDescription = "Reply")
                }
            }
            Box {
                IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                    Icon(Icons.Filled.MoreVert, contentDescription = "More options")
                }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(
                        text = { Text("Copy text") }, enabled = !locked, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.COPY_TEXT),
                        onClick = { menu = false; cb.onCopyText(body) },
                    )
                    DropdownMenuItem(
                        text = { Text("Share") }, enabled = !locked, modifier = Modifier.heightIn(min = 48.dp),
                        // Share is native-only: a private note's text leaves the app unencrypted, so ask first.
                        onClick = { menu = false; if (view.noteIsPrivate) confirmShare = true else cb.onShare(body) },
                    )
                    if (view.noteReplySet.size > 1) DropdownMenuItem(
                        text = { Text("Reply all") }, enabled = !locked, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NOTE_REPLY_ALL),
                        onClick = { menu = false; cb.onReplyAll() },
                    )
                    if (canResend && !resendHere) DropdownMenuItem(
                        text = { Text("Send again") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_RETRY),
                        onClick = { menu = false; cb.onRebroadcast() },
                    )
                    if (view.noteTxid.isNotEmpty()) DropdownMenuItem(
                        text = { Text("Copy transaction ID") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NOTE_TXID),
                        onClick = { menu = false; cb.onCopyTxid(view.noteTxid) },
                    )
                    if (view.noteWebUrl.isNotEmpty()) DropdownMenuItem(
                        text = { Text(openLinkLabel(LinkTarget.WEB_VIEWER)) }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NOTE_OPEN_WEB),
                        onClick = { menu = false; cb.onOpenWeb() },
                    )
                }
            }
        },
    ) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(horizontal = screenMargin())) {
            Header(view, notebookTitle)
            HorizontalDivider()
            if (!locked) {
                // Selectable so text can be copied by the system toolbar as well as from the menu.
                SelectionContainer {
                    Text(
                        body, Modifier.fillMaxWidth().padding(vertical = 20.dp).testTag(Ids.NOTE_DETAIL),
                        style = MaterialTheme.typography.noteReading,
                    )
                }
                HorizontalDivider()
            }
            if (locked) UnlockCard(ui, view, cb)
            StatusRow(view.noteStatus, view.noteHeight, view.noteBumpable, cb.onSpeedUp, resendHere && canResend, cb.onRebroadcast)
            if (ui.status.isNotEmpty()) StatusLine(ui.status, Modifier.padding(vertical = 8.dp))
        }
    }
    if (confirmShare) AlertDialog(
        onDismissRequest = { confirmShare = false },
        title = { Text("Share this private note?") },
        text = { Text("Its text leaves the app unencrypted.") },
        confirmButton = { TextButton(onClick = { confirmShare = false; cb.onShare(body) }, modifier = Modifier.heightIn(min = 48.dp)) { Text("Share") } },
        dismissButton = { TextButton(onClick = { confirmShare = false }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NAV_BACK)) { Text("Cancel") } },
    )
}

/** Who the note is from and to, and when, from the structured fields. */
@Composable
private fun Header(v: NoteView, notebookTitle: String) {
    val own = v.noteIsOwn
    val kind = v.noteSenderKind
    val name = senderName(kind, v.noteSender.label, v.noteSender.address)
    val recipients = v.noteRecipients.map { it.label.ifEmpty { shortAddress(it.address) } }
    val toLine = when {
        !own || !v.noteIsDirected || recipients.isEmpty() -> "To ${notebookTitle.ifEmpty { "this notebook" }}"
        recipients.size == 1 -> "To ${recipients[0]}"
        else -> "To ${recipients[0]} and ${recipients.size - 1} more"
    }
    val time = formatNoteDateTime(v.noteTimeUnix)
    Row(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 16.dp), verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer),
            contentAlignment = Alignment.Center,
        ) {
            val initial = when (kind) {
                uniffi.graffito_shell.SenderKind.OWN -> "Y"
                uniffi.graffito_shell.SenderKind.CONTACT, uniffi.graffito_shell.SenderKind.SELF_OTHER -> name.firstOrNull { it.isLetterOrDigit() }?.uppercase()
                else -> null
            }
            if (initial != null) {
                Text(initial, color = MaterialTheme.colorScheme.onPrimaryContainer, style = MaterialTheme.typography.titleMedium)
            } else {
                Icon(Icons.Filled.Person, contentDescription = null, tint = MaterialTheme.colorScheme.onPrimaryContainer)
            }
        }
        Column(Modifier.weight(1f)) {
            val medium = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.Medium)
            if (kind == uniffi.graffito_shell.SenderKind.ADDRESS && v.noteSender.address.isNotEmpty()) {
                MonoText(v.noteSender.address, Modifier.fillMaxWidth(), middle = true, style = medium)
            } else {
                Text(name, style = medium, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
            // A flow, so at the largest font the visibility label drops to its own line instead of squeezing the recipients.
            androidx.compose.foundation.layout.FlowRow(
                horizontalArrangement = Arrangement.spacedBy(8.dp), itemVerticalAlignment = Alignment.CenterVertically,
            ) {
                Text(toLine, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (v.noteIsPrivate) Icon(Icons.Filled.Lock, contentDescription = null, Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    if (!v.noteIsPrivate) Icon(com.byteapps.graffito.ui.PublicIcon, contentDescription = null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    Text(if (v.noteIsPrivate) "Private" else "Public", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            // A received note that is still unconfirmed has no time (the shell keeps no first-seen time).
            if (time.isNotEmpty()) Text(time, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/**
 * The status line with its mark; "Speed up" sits at its end while the shell says the note can be bumped.
 * A Dropped note has an error icon, which alone carries the colour, an Orphaned one a warning icon (it may confirm
 * again); both have an explanation under the status. "Send again" is a tonal button under that, only while the shell accepts it ([canResend]; today it accepts it
 * for own pending notes only).
 */
@Composable
private fun StatusRow(
    status: uniffi.graffito_shell.NoteStatus, height: Int, speedUp: Boolean, onSpeedUp: () -> Unit,
    canResend: Boolean = false, onResend: () -> Unit = {},
) {
    val word = statusWord(status)
    val why = statusExplanation(status, canResend)
    val words = if (why != null) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant
    Column(Modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            when (status) {
                uniffi.graffito_shell.NoteStatus.CONFIRMED -> {}
                uniffi.graffito_shell.NoteStatus.PENDING -> PendingClock()
                // The word beside the icon says the status, so no description.
                uniffi.graffito_shell.NoteStatus.ORPHANED -> Icon(Icons.Filled.Warning, contentDescription = null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurface)
                uniffi.graffito_shell.NoteStatus.DROPPED -> Icon(com.byteapps.graffito.ui.ErrorIcon, contentDescription = null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.error)
            }
            Text(
                if (status == uniffi.graffito_shell.NoteStatus.CONFIRMED && height > 0) "Confirmed · block ${groupDigits(height.toString())}" else word,
                Modifier.weight(1f).testTag(Ids.NOTE_STATUS), style = MaterialTheme.typography.bodyMedium, color = words,
            )
            if (speedUp) {
                TextButton(onClick = onSpeedUp, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_BUMP_OPEN)) { Text("Speed up") }
            }
        }
        if (why != null) Text(why, Modifier.padding(bottom = 8.dp), style = MaterialTheme.typography.bodyMedium, color = words)
        if (canResend) {
            FilledTonalButton(onClick = onResend, modifier = Modifier.padding(bottom = 8.dp).heightIn(min = 48.dp).testTag(Ids.ACT_RETRY)) { Text("Send again") }
        }
    }
}

/** Why a note is Orphaned or Dropped; null for the states that need no explanation. "Send it again" is said only with its button ([canResend]). */
fun statusExplanation(status: uniffi.graffito_shell.NoteStatus, canResend: Boolean): String? = when (status) {
    uniffi.graffito_shell.NoteStatus.DROPPED ->
        "The network dropped this note, so it is not on the chain." + if (canResend) " Send it again to publish it." else ""
    uniffi.graffito_shell.NoteStatus.ORPHANED -> "The block that held this note was replaced. It may confirm again."
    else -> null
}

/** A locked (post-quantum) note: the reason, the passphrase field when one is needed, and Unlock. */
@Composable
private fun UnlockCard(ui: UiView, view: NoteView, cb: NoteCallbacks) {
    val passField = com.byteapps.graffito.ui.rememberShellField(view.noteUnlockPassphrase.reveal(), uniffi.graffito_ffi.ViewSection.NOTE, cb.onPassphrase)
    val pass = passField.text
    OutlinedCard(Modifier.fillMaxWidth().padding(vertical = 12.dp)) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Filled.Lock, contentDescription = null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(
                    ui.noteUnlockCaption.ifEmpty { "This note is locked. Enter its passphrase to view it." },
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (view.noteUnlockNeedsPassword) {
                // Hidden by default; the eye shows it. Not offered to autofill or a password manager.
                var show by rememberSaveable { mutableStateOf(false) }
                com.byteapps.graffito.ui.ExcludeFromAutofill()
                val canUnlock = !view.noteUnlockBusy && pass.isNotEmpty()
                ShellTextField(
                    state = passField, singleLine = true, label = "Passphrase",
                    modifier = Modifier.testTag(Ids.NOTE_PASSPHRASE), sensitiveClipboard = true,
                    visualTransformation = if (show) androidx.compose.ui.text.input.VisualTransformation.None else PasswordVisualTransformation(),
                    keyboardOptions = com.byteapps.graffito.ui.secretKeyboard(androidx.compose.ui.text.input.ImeAction.Done),
                    keyboardActions = androidx.compose.foundation.text.KeyboardActions(onDone = { if (canUnlock) cb.onUnlock() }),
                    trailingIcon = {
                        IconButton(onClick = { show = !show }, modifier = Modifier.heightIn(min = 48.dp)) {
                            Icon(
                                if (show) com.byteapps.graffito.ui.VisibilityOffIcon else com.byteapps.graffito.ui.VisibilityIcon,
                                contentDescription = if (show) "Hide passphrase" else "Show passphrase",
                            )
                        }
                    },
                )
            }
            if (view.noteUnlockNeedsPassword || ui.noteUnlockShowButton) {
                MainButton(onClick = cb.onUnlock, enabled = !view.noteUnlockBusy && (!view.noteUnlockNeedsPassword || pass.isNotEmpty()), modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.NOTE_UNLOCK)) {
                    Text(if (view.noteUnlockBusy) "Unlocking…" else "Unlock")
                }
            }
        }
    }
}
