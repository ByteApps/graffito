package com.byteapps.graffito.ui.screens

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
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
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
import androidx.compose.ui.unit.sp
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
    val onPassphrase: (String) -> Unit,
    val onUnlock: () -> Unit,
    val onBack: () -> Unit,
)

/**
 * Note detail in the approved mockup's shape: a small top bar with Reply and an
 * overflow menu (Copy text, Share, Open in web viewer, Reply all, and Send again
 * only while pending), a mail-style header, hairline dividers around the body,
 * the status line with "Speed up" as a text button while pending. No pill row.
 */
@Composable
fun NoteScreen(ui: UiView, view: NoteView, notebookTitle: String, speedUpAvailable: Boolean, cb: NoteCallbacks) {
    val parts = NoteParts.parse(view.noteDetail)
    val pending = view.notePending
    var menu by rememberSaveable { mutableStateOf(false) }
    ScreenScaffold(
        Route.NOTE, "Note", cb.onBack, compact = true,
        actions = {
            if (view.noteReplyAddress.isNotEmpty()) {
                IconButton(onClick = cb.onReply, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NOTE_REPLY)) {
                    Icon(com.byteapps.graffito.ui.ReplyIcon, contentDescription = "Reply")
                }
            }
            Box {
                IconButton(onClick = { menu = true }, modifier = Modifier.heightIn(min = 48.dp)) {
                    Icon(Icons.Filled.MoreVert, contentDescription = "More options")
                }
                DropdownMenu(expanded = menu, onDismissRequest = { menu = false }) {
                    DropdownMenuItem(
                        text = { Text("Copy text") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.COPY_TEXT),
                        onClick = { menu = false; cb.onCopyText(parts.body) },
                    )
                    DropdownMenuItem(
                        text = { Text("Share") }, modifier = Modifier.heightIn(min = 48.dp),
                        onClick = { menu = false; cb.onShare(parts.body) },
                    )
                    if (view.noteReplySet.size > 1) DropdownMenuItem(
                        text = { Text("Reply all") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NOTE_REPLY_ALL),
                        onClick = { menu = false; cb.onReplyAll() },
                    )
                    if (view.noteWebUrl.isNotEmpty()) DropdownMenuItem(
                        text = { Text("Open in web viewer") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.NOTE_OPEN_WEB),
                        onClick = { menu = false; cb.onOpenWeb() },
                    )
                    if (pending) DropdownMenuItem(
                        text = { Text("Send again") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_RETRY),
                        onClick = { menu = false; cb.onRebroadcast() },
                    )
                }
            }
        },
    ) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(horizontal = 24.dp)) {
            Header(parts, notebookTitle)
            HorizontalDivider()
            // Selectable so text can be copied by the system toolbar as well as from the menu.
            SelectionContainer {
                Text(
                    parts.body, Modifier.fillMaxWidth().padding(vertical = 20.dp).testTag(Ids.NOTE_DETAIL),
                    style = MaterialTheme.typography.bodyLarge.copy(fontSize = 20.sp, lineHeight = 30.sp),
                )
            }
            HorizontalDivider()
            if (ui.noteLocked) UnlockCard(ui, view, cb)
            StatusRow(parts, pending, speedUpAvailable, cb.onSpeedUp)
            if (view.noteTxid.isNotEmpty()) {
                Row(
                    Modifier.fillMaxWidth().heightIn(min = 48.dp).clickable { cb.onCopyTxid(view.noteTxid) }.testTag(Ids.NOTE_TXID),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    Text("Transaction", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    MonoText(view.noteTxid, Modifier.weight(1f), middle = true, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            if (ui.status.isNotEmpty()) StatusLine(ui.status, Modifier.padding(vertical = 8.dp))
        }
    }
}

@Composable
private fun Header(p: NoteParts, notebookTitle: String) {
    val sender = if (p.received) p.from.ifEmpty { "Unknown sender" } else "You"
    Row(Modifier.fillMaxWidth().padding(top = 8.dp, bottom = 16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        Box(
            Modifier.size(40.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer),
            contentAlignment = Alignment.Center,
        ) {
            Text(
                (if (p.received) p.from.firstOrNull()?.uppercase() ?: "?" else "Y"), color = MaterialTheme.colorScheme.onPrimaryContainer,
                style = MaterialTheme.typography.titleMedium,
            )
        }
        Column(Modifier.weight(1f)) {
            val time = p.block?.let { "Block $it" } ?: "Unconfirmed"
            val senderText: @Composable (Modifier) -> Unit = { m ->
                if (p.received && p.from.isNotEmpty()) {
                    MonoText(p.from, m, middle = true, style = MaterialTheme.typography.titleMedium.copy(fontWeight = FontWeight.Medium))
                } else {
                    Text(sender, m, style = MaterialTheme.typography.titleMedium, fontWeight = FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            val timeText = @Composable { Text(time, style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            // At large font sizes the time drops under the sender instead of squeezing it to a few letters.
            if (androidx.compose.ui.platform.LocalDensity.current.fontScale > 1.3f) {
                senderText(Modifier.fillMaxWidth()); timeText()
            } else {
                Row(verticalAlignment = Alignment.Top, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    senderText(Modifier.weight(1f)); timeText()
                }
            }
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                Text(
                    "To ${notebookTitle.ifEmpty { "this notebook" }}", Modifier.weight(1f, fill = false), maxLines = 1, overflow = TextOverflow.Ellipsis,
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (p.private) Icon(Icons.Filled.Lock, contentDescription = null, Modifier.size(14.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(if (p.private) "Private" else "Public", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/** The status dot and line; "Speed up" sits at its end while the note is pending and can be bumped. */
@Composable
private fun StatusRow(p: NoteParts, pending: Boolean, speedUpAvailable: Boolean, onSpeedUp: () -> Unit) {
    val color = if (pending) MaterialTheme.colorScheme.onSurfaceVariant else MaterialTheme.colorScheme.tertiary
    Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Box(Modifier.size(8.dp).clip(CircleShape).background(color))
        Text(
            if (pending) "Pending · waiting for confirmation" else "Confirmed" + (p.block?.let { " · block $it" } ?: ""),
            Modifier.weight(1f).testTag(Ids.NOTE_STATUS), style = MaterialTheme.typography.bodyMedium, color = color,
        )
        if (pending && speedUpAvailable) {
            TextButton(onClick = onSpeedUp, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ACT_BUMP_OPEN)) { Text("Speed up") }
        }
    }
}

/** A locked (post-quantum) note: the reason, the passphrase field when one is needed, and Unlock. */
@Composable
private fun UnlockCard(ui: UiView, view: NoteView, cb: NoteCallbacks) {
    OutlinedCard(Modifier.fillMaxWidth().padding(vertical = 12.dp)) {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Icon(Icons.Filled.Lock, contentDescription = null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.tertiary)
                Text(
                    ui.noteUnlockCaption.ifEmpty { "This note is locked. Enter its passphrase to view it." },
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            if (view.noteUnlockNeedsPassword) {
                ShellTextField(
                    shellValue = view.noteUnlockPassphrase.reveal(), onInput = cb.onPassphrase, singleLine = true, label = "Passphrase",
                    modifier = Modifier.testTag(Ids.NOTE_PASSPHRASE), snapshot = view, sensitiveClipboard = true,
                    visualTransformation = PasswordVisualTransformation(),
                    keyboardOptions = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password),
                )
            }
            if (view.noteUnlockNeedsPassword || ui.noteUnlockShowButton) {
                Button(onClick = cb.onUnlock, enabled = !view.noteUnlockBusy, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.NOTE_UNLOCK)) {
                    Text(if (view.noteUnlockBusy) "Unlocking…" else "Unlock")
                }
            }
        }
    }
}
