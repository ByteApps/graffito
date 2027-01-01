package com.byteapps.graffito.ui.screens

import android.app.admin.DevicePolicyManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.provider.Settings
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.KeyIcon
import com.byteapps.graffito.ui.LocalOverlaySecurity
import com.byteapps.graffito.ui.secureDialogProperties
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.CloudBackupAskAnswer
import uniffi.graffito_shell.OnboardingView
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView

/**
 * The shell's texts (`graffito-shell/src/copy.rs`) that no view field carries. They are copies: GoogleBackupWordsTest
 * compares each with the shell's constant of the same name.
 */
internal object GoogleBackupWords {
    const val GOOGLE_INFO_TITLE = "Google backup"
    const val SET_SCREEN_LOCK = "Set screen lock"
    const val KEEP_GOOGLE_BACKUP_OFF = "Keep Google backup off"
    const val REMOVE_IT = "Remove it"
    const val GOOGLE_NO_LOCK_SNACKBAR = "Google backup turned off: no screen lock"
    const val GOOGLE_ASK_TITLE = "Back up your key to your Google Account?"
    const val GOOGLE_ASK_YES = "Back up"
    const val GOOGLE_ASK_NO = "No thanks"
    const val GOOGLE_REPLACE_TITLE = "Replace the key in Google backup?"
    const val GOOGLE_REPLACE_BODY = "This phone's Google backup holds a different key, or a copy Graffito can't read. Backing up this key removes that one from this phone's Google backup. Make sure you still have its recovery phrase or key backup."
    const val GOOGLE_REPLACE_CONFIRM = "Replace key"
    /** One text in the shell; the dialog shows its first sentence as the title. */
    const val GOOGLE_REMOVE_OTHER_QUESTION = "Remove that copy from this phone's Google backup? Make sure you still have its recovery phrase or key backup."
    const val USE_DIFFERENT_KEY_GOOGLE_ADDS = "Keep Graffito installed until Welcome no longer says it's removing the key. Graffito removes this key's copy from this phone's Google backup if it can; the online copy goes with the phone's next backup. A copy Graffito can't read stays, and so does the copy of a saved key that doesn't open.\n\nYour notes and funds stay on the chain. Import the same key to get them back."
    const val RESTORE_ACCOUNT_REFUSED = "That account number doesn't work. Enter a whole number. If you never chose an account, it is 0."
    const val RESTORE_STORED_NOT_OPENED = "Your key is saved on this phone, but it could not be opened. Tap Continue with saved key to try again."
    const val RESTORE_NETWORK_REFUSED = "This key doesn't work on that network. Choose another one."
}

/**
 * Opens the phone's own screen lock setting; false when the phone has none to open. It names the system's app, so that
 * no other app that answers the same action can stand there and ask for a new PIN. The manifest's `queries` let it be seen.
 */
internal fun openScreenLockSetting(context: Context): Boolean =
    listOf(DevicePolicyManager.ACTION_SET_NEW_PASSWORD, Settings.ACTION_SECURITY_SETTINGS).any { action ->
        val flags = PackageManager.ResolveInfoFlags.of((PackageManager.MATCH_SYSTEM_ONLY or PackageManager.MATCH_DEFAULT_ONLY).toLong())
        val own = context.packageManager.queryIntentActivities(Intent(action), flags).firstOrNull()?.activityInfo ?: return@any false
        val intent = Intent(action).setClassName(own.packageName, own.name)
        try { context.startActivity(intent); true } catch (e: ActivityNotFoundException) { false } catch (e: SecurityException) { false }
    }

/** Whether this build and phone have the switch at all: without its label the shell offers nothing. */
private fun offered(ui: UiView): Boolean = ui.cloudBackupLabel.isNotEmpty()

/**
 * The switch itself, as the shell shows it. Its state is the shell's, not the tap's. The whole row is the target.
 *
 * Not a ListItem: that one moves its title and switch when the text under it goes from one line to two, or away, and
 * here the text changes under the reader's eyes. This row hangs from its top, so only what is under the title changes.
 */
@Composable
private fun BackupSwitch(ui: UiView, dispatch: (Action) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp)
            .selectable(
                selected = ui.icloudBackup, enabled = ui.icloudEnabled, role = Role.Switch,
                onClick = { dispatch(Action.Ui(UiAction.SetIcloudBackup(!ui.icloudBackup))) },
            )
            // TalkBack says "Selected" of a selectable; a switch is on or off.
            .semantics { stateDescription = if (ui.icloudBackup) "On" else "Off" }
            .testTag(Ids.SET_CLOUD_BACKUP).padding(horizontal = 16.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.Top,
    ) {
        Column(Modifier.weight(1f)) {
            // Not available: the title and the switch are dim, the reason under them never is.
            Text(ui.cloudBackupLabel, style = MaterialTheme.typography.bodyLarge, color = if (ui.icloudEnabled) scheme.onSurface else scheme.onSurface.copy(alpha = 0.38f))
            // With more to say, the text is in the hint under the row.
            if (ui.cloudBackupNote.isNotEmpty() && ui.cloudBackupInfo.isEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                if (ui.cloudBackupRemoving) Icon(Icons.Filled.Warning, contentDescription = null, Modifier.size(20.dp), tint = scheme.onSurface)
                Text(ui.cloudBackupNote, style = MaterialTheme.typography.bodyMedium, color = scheme.onSurfaceVariant)
            }
        }
        Switch(checked = ui.icloudBackup, onCheckedChange = null, enabled = ui.icloudEnabled)
    }
}

/**
 * The switch on the recovery phrase and import pages, where the key is not saved yet. It is the last thing on the
 * page, so nothing under it moves when the first answer comes. Its buttons are in Settings only.
 */
@Composable
internal fun GoogleBackupCard(ui: UiView, dispatch: (Action) -> Unit) {
    if (!offered(ui)) return
    Card(Modifier.fillMaxWidth(), colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer)) {
        BackupSwitch(ui, dispatch)
    }
}

/** The switch in Settings, with its hint or its buttons under it, outside the switch's own target. */
@Composable
internal fun GoogleBackupSettings(ui: UiView, dispatch: (Action) -> Unit, onSetScreenLock: () -> Unit) {
    if (!offered(ui)) return
    BackupSwitch(ui, dispatch)
    // The note is the hint's then, and so is its warning icon.
    if (ui.cloudBackupInfo.isNotEmpty()) InfoHint(ui.cloudBackupNote, GoogleBackupWords.GOOGLE_INFO_TITLE, ui.cloudBackupInfo, textBottom = 12.dp, warning = ui.cloudBackupRemoving)
    // The text of a TextButton starts 12 dp inside it: it lines up with the row's own 16.
    Column(Modifier.padding(horizontal = 4.dp)) {
        val button = Modifier.heightIn(min = 48.dp)
        if (ui.cloudBackupCanSetLock) {
            TextButton(onClick = onSetScreenLock, modifier = button.testTag(Ids.SET_SCREEN_LOCK)) { Text(GoogleBackupWords.SET_SCREEN_LOCK) }
        }
        if (ui.cloudBackupCanKeepOff) {
            TextButton(onClick = { dispatch(Action.Ui(UiAction.KeepCloudBackupOff)) }, modifier = button.testTag(Ids.KEEP_CLOUD_BACKUP_OFF)) {
                Text(GoogleBackupWords.KEEP_GOOGLE_BACKUP_OFF)
            }
        }
        if (ui.cloudBackupOtherKey) {
            TextButton(onClick = { dispatch(Action.Ui(UiAction.RemoveOtherCloudBackup)) }, modifier = button.testTag(Ids.REMOVE_OTHER_CLOUD_BACKUP)) {
                Text(GoogleBackupWords.REMOVE_IT, color = MaterialTheme.colorScheme.error)
            }
        }
    }
    HorizontalDivider()
}

// ---- Welcome -----------------------------------------------------------------------------------

/** What Welcome says of a saved key: the shell's note about one from the backup, else that it is on this phone. */
@Composable
internal fun SavedKeyNote(view: OnboardingView) {
    val note = view.savedKeyNote
    val live = if (note.isEmpty()) Modifier else Modifier.semantics { liveRegion = LiveRegionMode.Polite }
    Row(
        Modifier.fillMaxWidth().then(live).testTag(Ids.SAVED_KEY_NOTICE),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        if (view.savedKeyDamaged) Icon(Icons.Filled.Warning, contentDescription = null, tint = MaterialTheme.colorScheme.error, modifier = Modifier.size(20.dp))
        else Icon(KeyIcon, contentDescription = null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
        Text(
            note.ifEmpty { "A saved key was found on this phone." }, style = MaterialTheme.typography.bodyMedium,
            color = if (view.savedKeyDamaged) MaterialTheme.colorScheme.onSurface else MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** Welcome's status line, read out when it appears. How a restore from the backup went wrong has the warning icon too. */
@Composable
internal fun WelcomeStatus(view: OnboardingView, status: String) {
    if (status.isEmpty()) return
    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        // Once stored, the key is this phone's own, and only the text tells where it came from.
        if (view.savedKeyFromBackup || status == GoogleBackupWords.RESTORE_STORED_NOT_OPENED) {
            Icon(Icons.Filled.Warning, contentDescription = null, tint = MaterialTheme.colorScheme.error, modifier = Modifier.size(20.dp))
        }
        StatusLine(status, Modifier.semantics { liveRegion = LiveRegionMode.Polite })
    }
}

/** The shell's note on a phone with no saved key: the previous one is still being removed from the backup. */
@Composable
internal fun RemovingPreviousKeyNote(note: String) {
    if (note.isEmpty()) return
    Row(
        Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }.testTag(Ids.SAVED_KEY_NOTICE),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        PendingClock()
        Text(note, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

// ---- dialogs -----------------------------------------------------------------------------------

/** A text of the shell as the body of a dialog: its paragraphs 12 dp apart, and it scrolls, with an arrow under it while more is below. */
@Composable
internal fun DialogText(text: String, style: TextStyle = MaterialTheme.typography.bodyMedium) = DialogText {
    for (paragraph in text.split("\n\n")) Text(paragraph, style = style)
}

/** The same for a body that is more than one text. */
@Composable
internal fun DialogText(body: @Composable ColumnScope.() -> Unit) {
    val scroll = rememberScrollState()
    Column {
        // Measured after the arrow, so that a full dialog still has room for it.
        Column(Modifier.weight(1f, fill = false).verticalScroll(scroll), verticalArrangement = Arrangement.spacedBy(12.dp), content = body)
        MoreBelow(scroll, DIALOG_TEXT_MORE)
    }
}

/** The "more below" arrow of [DialogText]; not a control, so it has no shell id. */
const val DIALOG_TEXT_MORE = "dialogTextMore"

/**
 * True once a question has been up for [QUESTION_PAUSE_MS]. "Replace key" can open where "Back up" was tapped, and the
 * one question opens without a tap: the second half of a double tap, or a tap meant for the list, must not answer it.
 * That goes for a dismissal too.
 */
@Composable
private fun rememberQuestionReady(): Boolean {
    var ready by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) { kotlinx.coroutines.delay(QUESTION_PAUSE_MS); ready = true }
    return ready
}

/**
 * The one question (Modal.ASK_GOOGLE_BACKUP). It is asked once and opens by itself over the list, so a tap outside
 * does nothing at all: it was meant for a row. Back closes it for good, and removes nothing.
 */
@Composable
internal fun AskGoogleBackupDialog(body: String, onAnswer: (CloudBackupAskAnswer) -> Unit) {
    val ready = rememberQuestionReady()
    AlertDialog(
        onDismissRequest = { if (ready) onAnswer(CloudBackupAskAnswer.DISMISSED) },
        properties = DialogProperties(dismissOnClickOutside = false, securePolicy = LocalOverlaySecurity.current.policy()),
        modifier = Modifier.testTag(Ids.MODAL_ASK_GOOGLE_BACKUP),
        title = { Text(GoogleBackupWords.GOOGLE_ASK_TITLE) },
        text = { DialogText(body) },
        confirmButton = {
            TextButton(onClick = { onAnswer(CloudBackupAskAnswer.BACK_UP) }, enabled = ready, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ANSWER_CLOUD_BACKUP_ASK)) {
                Text(GoogleBackupWords.GOOGLE_ASK_YES, color = MaterialTheme.colorScheme.primary)
            }
        },
        dismissButton = {
            TextButton(onClick = { onAnswer(CloudBackupAskAnswer.NO_THANKS) }, enabled = ready, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.ANSWER_CLOUD_BACKUP_ASK)) {
                Text(GoogleBackupWords.GOOGLE_ASK_NO, color = MaterialTheme.colorScheme.primary)
            }
        },
    )
}

/** Backing up this key would replace another one (Modal.REPLACE_GOOGLE_BACKUP). */
@Composable
internal fun ReplaceGoogleBackupDialog(onConfirm: () -> Unit, onCancel: () -> Unit) =
    TakesAKeyAwayDialog(
        Ids.MODAL_REPLACE_GOOGLE_BACKUP, GoogleBackupWords.GOOGLE_REPLACE_TITLE, GoogleBackupWords.GOOGLE_REPLACE_BODY,
        GoogleBackupWords.GOOGLE_REPLACE_CONFIRM, Ids.CONFIRM_REPLACE_CLOUD_BACKUP, onConfirm, onCancel,
    )

/** "Remove it" for the other key (Modal.REMOVE_OTHER_GOOGLE_BACKUP). */
@Composable
internal fun RemoveOtherGoogleBackupDialog(onConfirm: () -> Unit, onCancel: () -> Unit) {
    val question = GoogleBackupWords.GOOGLE_REMOVE_OTHER_QUESTION
    TakesAKeyAwayDialog(
        Ids.MODAL_REMOVE_OTHER_GOOGLE_BACKUP, question.substringBefore("? ") + "?", question.substringAfter("? "),
        GoogleBackupWords.REMOVE_IT, Ids.CONFIRM_REMOVE_OTHER_CLOUD_BACKUP, onConfirm, onCancel,
    )
}

@Composable
private fun TakesAKeyAwayDialog(tag: String, title: String, body: String, confirm: String, confirmTag: String, onConfirm: () -> Unit, onCancel: () -> Unit) {
    val ready = rememberQuestionReady()
    AlertDialog(
        onDismissRequest = { if (ready) onCancel() },
        properties = secureDialogProperties(),
        modifier = Modifier.testTag(tag),
        title = { Text(title) },
        text = { DialogText(body) },
        confirmButton = {
            TextButton(onClick = onConfirm, enabled = ready, modifier = Modifier.heightIn(min = 48.dp).testTag(confirmTag)) {
                Text(confirm, color = MaterialTheme.colorScheme.error)
            }
        },
        dismissButton = {
            TextButton(onClick = onCancel, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.CANCEL_CLOUD_BACKUP_QUESTION)) { Text("Cancel") }
        },
    )
}

// ---- snackbar ----------------------------------------------------------------------------------

/** Whether the shell's toast is the one with an action: [GoogleBackupSnackbar] shows that one. */
internal fun isNoLockToast(ui: UiView): Boolean = ui.toastOpen && ui.toastText == GoogleBackupWords.GOOGLE_NO_LOCK_SNACKBAR

/**
 * The backup was turned off because the screen lock is gone, with "Set screen lock". The shell closes its toast after
 * a second and a half, too short to tap: this one stays as long as Material says for a snackbar with an action.
 */
@Composable
internal fun GoogleBackupSnackbar(ui: UiView, onSetScreenLock: () -> Unit) {
    val host = remember { SnackbarHostState() }
    val setLock by rememberUpdatedState(onSetScreenLock)
    LaunchedEffect(ui.toastNonce) {
        if (isNoLockToast(ui) &&
            host.showSnackbar(GoogleBackupWords.GOOGLE_NO_LOCK_SNACKBAR, GoogleBackupWords.SET_SCREEN_LOCK, duration = SnackbarDuration.Long) == SnackbarResult.ActionPerformed
        ) setLock()
    }
    SnackbarHost(host) { Snackbar(it, Modifier.testTag(Ids.MODAL_TOAST), actionOnNewLine = true) }
}
