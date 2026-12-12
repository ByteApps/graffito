package com.byteapps.graffito.ui

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation

/**
 * The conflict rule of Contract 5 as a plain class (unit-tested on the JVM).
 * The UI writes a field; the shell does not echo that write, but the views the
 * UI re-reads on `changed` are snapshots that may predate the latest
 * keystrokes (type "a", "ab": a snapshot holding "a" can still arrive after
 * "ab" was sent). So the mirror keeps the ordered values the UI has sent,
 * starting with the last value the shell is known to hold:
 *  - a shell value that is one of them is an echo or a stale snapshot, never a
 *    rewrite: nothing changes on screen (the cursor never moves), and the
 *    values before it are forgotten;
 *  - any other value is a genuine shell write (a paste, a clear, a rejected
 *    input): it wins, [onShell] returns it, and the history restarts from it.
 * One ambiguity is accepted: a shell rewrite back to a value the user has just
 * typed past looks like a stale snapshot and is ignored.
 */
class InputMirror<T>(initial: T) {
    private val seen = ArrayDeque<T>().apply { add(initial) }

    /** The value the UI last told the shell. */
    val lastSent: T get() = seen.last()

    /** The value to show instead of the field's own, or null when the field keeps its text. */
    fun onShell(shell: T): T? {
        val i = seen.indexOf(shell)
        if (i >= 0) {
            repeat(i) { seen.removeFirst() }
            return null
        }
        seen.clear()
        seen.add(shell)
        return shell
    }

    /** The user changed the field; true when it must be sent to the shell. */
    fun onUser(value: T): Boolean {
        if (value == seen.last()) return false
        seen.add(value)
        if (seen.size > MAX_PENDING) seen.removeFirst()
        return true
    }

    private companion object { const val MAX_PENDING = 256 }
}

/**
 * A text field whose text mirrors a field the shell holds (Contract 5, "Inputs
 * vs shell writes"). The user's keystrokes are shown at once and sent through
 * [onInput]; when the shell's value is not what this field last sent (a paste,
 * a scan, a clear, or the shell rejecting an input), the shell's value wins and
 * replaces the text, even mid-typing. The caller passes the value it just
 * re-read from the section's getter on every `changed`.
 *
 * The text lives in `remember`, never `rememberSaveable`: a secret must not
 * reach saved instance state.
 */
@Composable
fun ShellTextField(
    shellValue: String,
    onInput: (String) -> Unit,
    modifier: Modifier = Modifier,
    label: String? = null,
    placeholder: String? = null,
    singleLine: Boolean = false,
    minLines: Int = 1,
    keyboardOptions: KeyboardOptions = KeyboardOptions.Default,
    keyboardActions: KeyboardActions = KeyboardActions.Default,
    visualTransformation: VisualTransformation = VisualTransformation.None,
    supportingText: (@Composable () -> Unit)? = null,
    isError: Boolean = false,
    snapshot: Any? = null,
    sensitiveClipboard: Boolean = false,
) {
    var value by remember { mutableStateOf(TextFieldValue(shellValue)) }
    val mirror = remember { InputMirror(shellValue) }
    // Keyed on the whole view snapshot as well as the string, so a shell rewrite that leaves
    // the string unchanged is still looked at; an echo never touches the text or the cursor.
    LaunchedEffect(shellValue, snapshot) {
        mirror.onShell(shellValue)?.let { value = TextFieldValue(it, TextRange(it.length)) }
    }
    val change = { it: TextFieldValue ->
        value = it
        if (mirror.onUser(it.text)) onInput(it.text)
    }
    val context = androidx.compose.ui.platform.LocalContext.current
    val baseToolbar = androidx.compose.ui.platform.LocalTextToolbar.current
    val toolbar = remember(baseToolbar, sensitiveClipboard) {
        if (!sensitiveClipboard) baseToolbar else SensitiveClipToolbar(
            baseToolbar,
            selected = { value.text.substring(value.selection.min, value.selection.max) },
            cut = {
                val v = value
                change(TextFieldValue(v.text.removeRange(v.selection.min, v.selection.max), TextRange(v.selection.min)))
            },
            write = { SensitiveClip.put(context, it) },
        )
    }
    androidx.compose.runtime.CompositionLocalProvider(androidx.compose.ui.platform.LocalTextToolbar provides toolbar) {
    OutlinedTextField(
        value = value,
        onValueChange = change,
        modifier = modifier.fillMaxWidth(),
        label = label?.let { { Text(it) } },
        placeholder = placeholder?.let { { Text(it) } },
        singleLine = singleLine,
        minLines = minLines,
        keyboardOptions = keyboardOptions,
        keyboardActions = keyboardActions,
        visualTransformation = visualTransformation,
        supportingText = supportingText,
        isError = isError,
    )
    }
}

/** Writes text to the system clipboard marked sensitive (`EXTRA_IS_SENSITIVE`, honoured from API 33). */
object SensitiveClip {
    private const val EXTRA_IS_SENSITIVE = "android.content.extra.IS_SENSITIVE"

    fun put(context: android.content.Context, text: String) {
        val cm = context.getSystemService(android.content.Context.CLIPBOARD_SERVICE) as? android.content.ClipboardManager ?: return
        val clip = android.content.ClipData.newPlainText("Graffito", text)
        clip.description.extras = android.os.PersistableBundle().apply { putBoolean(EXTRA_IS_SENSITIVE, true) }
        try { cm.setPrimaryClip(clip) } catch (e: Exception) { /* a refused write copies nothing */ }
    }
}

/**
 * The system selection toolbar for a field that holds key material: the
 * field stays the native Material text field, but Copy and Cut write the
 * selected text as a sensitive clip (a plain clip would show in the clipboard
 * preview). Paste and Select all pass through to the platform toolbar.
 */
private class SensitiveClipToolbar(
    private val base: androidx.compose.ui.platform.TextToolbar,
    private val selected: () -> String,
    private val cut: () -> Unit,
    private val write: (String) -> Unit,
) : androidx.compose.ui.platform.TextToolbar {
    override val status get() = base.status
    override fun hide() = base.hide()

    private fun copyThenHide(): () -> Unit = { write(selected()); base.hide() }
    private fun cutThenHide(): () -> Unit = { write(selected()); cut(); base.hide() }

    override fun showMenu(
        rect: androidx.compose.ui.geometry.Rect,
        onCopyRequested: (() -> Unit)?,
        onPasteRequested: (() -> Unit)?,
        onCutRequested: (() -> Unit)?,
        onSelectAllRequested: (() -> Unit)?,
    ) = base.showMenu(
        rect, if (onCopyRequested != null) copyThenHide() else null, onPasteRequested,
        if (onCutRequested != null) cutThenHide() else null, onSelectAllRequested,
    )

    override fun showMenu(
        rect: androidx.compose.ui.geometry.Rect,
        onCopyRequested: (() -> Unit)?,
        onPasteRequested: (() -> Unit)?,
        onCutRequested: (() -> Unit)?,
        onSelectAllRequested: (() -> Unit)?,
        onAutofillRequested: (() -> Unit)?,
    ) = base.showMenu(
        rect, if (onCopyRequested != null) copyThenHide() else null, onPasteRequested,
        if (onCutRequested != null) cutThenHide() else null, onSelectAllRequested, onAutofillRequested,
    )
}

/**
 * A boolean the shell holds and the UI writes (an expanded flag). Same rule as
 * [ShellTextField]: the shell's value wins when it is not what was last sent.
 */
@Composable
fun rememberShellFlag(shellValue: Boolean, onInput: (Boolean) -> Unit, snapshot: Any? = null): Pair<Boolean, (Boolean) -> Unit> {
    var value by remember { mutableStateOf(shellValue) }
    val mirror = remember { InputMirror(shellValue) }
    LaunchedEffect(shellValue, snapshot) { mirror.onShell(shellValue)?.let { value = it } }
    return value to { v: Boolean -> value = v; if (mirror.onUser(v)) onInput(v) }
}

/**
 * The text a field shows right now: what the user last typed, until the shell
 * writes the field (then the shell's value). Used where a button sends the
 * field's text (Verify, Import) so it never sends a stale view value.
 */
@Composable
fun rememberLatestText(shellValue: String, snapshot: Any? = null): Pair<String, (String) -> Unit> {
    var typed by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(shellValue, snapshot) { typed = null }
    return (typed ?: shellValue) to { t: String -> typed = t }
}
