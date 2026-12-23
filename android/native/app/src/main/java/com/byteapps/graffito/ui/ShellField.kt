package com.byteapps.graffito.ui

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
import uniffi.graffito_ffi.ViewSection

/**
 * The input-sequence rule of Contract 5 ("Input sequence") as a plain class
 * (unit-tested on the JVM). `set_input` returns the number of the input; every
 * published snapshot carries the count of inputs the shell has processed when
 * it was published ("applied"). With `sent` the number of the field's latest
 * input:
 *  - a snapshot with `applied < sent` predates the field's own latest input,
 *    so its value for the field is ignored;
 *  - a snapshot with `applied >= sent` is authoritative: the field adopts the
 *    shell's value whenever it differs from what is shown. This is what makes
 *    a rewrite to a value the user typed earlier visible (typed "appl",
 *    cleared, typed "apple", Verify: the shell clears the answer to "").
 * Values are never compared with a history of what was typed.
 */
class InputSync {
    /** The number `set_input` returned for the field's latest input (0: none yet). */
    var sent: Long = 0L
        private set

    /** The field sent an input; [number] is what `set_input` returned (0 means nothing was queued). */
    fun onSent(number: Long) { if (number > sent) sent = number }

    /** The value the field must show instead of [shown], or null when it keeps its text. */
    fun <T> adopt(applied: Long, shell: T, shown: T): T? =
        if (applied >= sent && shell != shown) shell else null
}

/**
 * The input count ("applied") of the snapshot each section's view was read
 * under, provided by the root. Contract 5, "Input sequence".
 */
/** How many published snapshots have re-read a section (see [ScreenViews.changes]). */
/** The shell's status line (`ui.status`): an action guard releases when it changes (an error). */
val LocalUiStatus = androidx.compose.runtime.staticCompositionLocalOf { "" }
val LocalSectionChanges = androidx.compose.runtime.staticCompositionLocalOf<(ViewSection) -> Long> { { 0L } }
val LocalInputApplied = androidx.compose.runtime.staticCompositionLocalOf<(ViewSection) -> Long> { { 0L } }

/**
 * The text of one field the shell holds. [text] is what the field shows right
 * now (a button that sends the field's text, Verify or Import, reads it, so it
 * never sends a stale view value). Create it with [rememberShellField].
 *
 * The text lives in `remember`, never `rememberSaveable`: a secret must not
 * reach saved instance state.
 */
class ShellFieldState internal constructor(initial: String, private val send: (String) -> Long) {
    internal var value by mutableStateOf(TextFieldValue(initial))
    internal val sync = InputSync()
    private var lastSentText = initial

    val text: String get() = value.text

    /** The user (or a clipboard action) changed the field. */
    internal fun onUser(v: TextFieldValue) {
        value = v
        if (v.text != lastSentText) {
            lastSentText = v.text
            sync.onSent(send(v.text))
        }
    }

    /** Replace the text as if the user typed it (a suggestion chip). */
    fun set(text: String) = onUser(TextFieldValue(text, TextRange(text.length)))

    internal fun onSnapshot(applied: Long, shell: String) {
        sync.adopt(applied, shell, value.text)?.let {
            value = TextFieldValue(it, TextRange(it.length))
            lastSentText = it
        }
    }
}

/**
 * A field that mirrors a text the shell holds (Contract 5, "Inputs vs shell
 * writes" and "Input sequence"). [shellValue] is the view's field, [section]
 * the section it came from (its snapshot's input count is read from
 * [LocalInputApplied]); [send] writes the field to the shell and returns the
 * input's number.
 */
@Composable
fun rememberShellField(shellValue: String, section: ViewSection, send: (String) -> Long): ShellFieldState {
    val applied = LocalInputApplied.current(section)
    val state = remember { ShellFieldState(shellValue, send) }
    // Keyed on the count as well as the string: a rewrite that leaves the string unchanged
    // (the shell cleared "" to "" after the user typed) still has to be looked at.
    LaunchedEffect(shellValue, applied) { state.onSnapshot(applied, shellValue) }
    return state
}

/**
 * [actions] with a Done that runs the caller's action and then closes the keyboard. A custom `onDone` replaces Compose's
 * default, which is what closes it, so without this Done commits and the keyboard stays up. Only the keyboard goes: the
 * field keeps its focus, so a field that also commits when it loses the focus does not commit twice here.
 */
fun closingOnDone(actions: KeyboardActions): KeyboardActions {
    val done = actions.onDone ?: return actions
    return KeyboardActions(
        onDone = { done(); defaultKeyboardAction(androidx.compose.ui.text.input.ImeAction.Done) },
        onGo = actions.onGo, onNext = actions.onNext, onPrevious = actions.onPrevious,
        onSearch = actions.onSearch, onSend = actions.onSend,
    )
}

/** A native Material text field over a [ShellFieldState]. The keyboard's Done always closes the keyboard ([closingOnDone]). */
@Composable
fun ShellTextField(
    state: ShellFieldState,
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
    sensitiveClipboard: Boolean = false,
    trailingIcon: (@Composable () -> Unit)? = null,
    enabled: Boolean = true,
) {
    WithSensitiveToolbar(sensitiveClipboard, { state.value }, state::onUser) {
        OutlinedTextField(
            value = state.value,
            onValueChange = state::onUser,
            modifier = modifier.fillMaxWidth(),
            enabled = enabled,
            label = label?.let { { Text(it) } },
            placeholder = placeholder?.let { { Text(it) } },
            singleLine = singleLine,
            minLines = minLines,
            keyboardOptions = keyboardOptions,
            keyboardActions = closingOnDone(keyboardActions),
            visualTransformation = visualTransformation,
            supportingText = supportingText,
            isError = isError,
            trailingIcon = trailingIcon,
        )
    }
}

/**
 * Shows [content] with a selection toolbar whose Copy and Cut write a SENSITIVE clip (when [sensitive]);
 * [value] reads the field's current value and [onChange] applies a cut.
 */
@Composable
fun WithSensitiveToolbar(sensitive: Boolean, value: () -> TextFieldValue, onChange: (TextFieldValue) -> Unit, content: @Composable () -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val baseToolbar = androidx.compose.ui.platform.LocalTextToolbar.current
    val current = androidx.compose.runtime.rememberUpdatedState(value)
    val change = androidx.compose.runtime.rememberUpdatedState(onChange)
    val toolbar = remember(baseToolbar, sensitive) {
        if (!sensitive) baseToolbar else SensitiveClipToolbar(
            baseToolbar,
            selected = { val v = current.value(); v.text.substring(v.selection.min, v.selection.max) },
            cut = {
                val v = current.value()
                change.value(TextFieldValue(v.text.removeRange(v.selection.min, v.selection.max), TextRange(v.selection.min)))
            },
            write = { SensitiveClip.put(context, it) },
        )
    }
    androidx.compose.runtime.CompositionLocalProvider(androidx.compose.ui.platform.LocalTextToolbar provides toolbar) {
        // A field with a sensitive clipboard is a secret field: its keyboard does not learn from it either.
        if (sensitive) NoPersonalizedLearning(content) else content()
    }
}

/**
 * Adds IME_FLAG_NO_PERSONALIZED_LEARNING to the EditorInfo of the text fields inside [content]:
 * Compose's public KeyboardOptions has no such flag (PlatformImeOptions carries only the private IME
 * option string), so the input-method request is intercepted before it reaches the keyboard.
 */
@Composable
fun NoPersonalizedLearning(content: @Composable () -> Unit) =
    androidx.compose.ui.platform.InterceptPlatformTextInput(NoLearningInterceptor, content)

private object NoLearningInterceptor : androidx.compose.ui.platform.PlatformTextInputInterceptor {
    override suspend fun interceptStartInputMethod(
        request: androidx.compose.ui.platform.PlatformTextInputMethodRequest,
        nextHandler: androidx.compose.ui.platform.PlatformTextInputSession,
    ): Nothing = nextHandler.startInputMethod(
        object : androidx.compose.ui.platform.PlatformTextInputMethodRequest {
            override fun createInputConnection(outAttributes: android.view.inputmethod.EditorInfo): android.view.inputmethod.InputConnection {
                val connection = request.createInputConnection(outAttributes)
                outAttributes.imeOptions = outAttributes.imeOptions or android.view.inputmethod.EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING
                // The password variation implies "no suggestions" for most keyboards; the explicit bit says it to all of them.
                outAttributes.inputType = outAttributes.inputType or android.text.InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
                return connection
            }
        },
    )
}

/**
 * Keyboard options for a field that holds key material or a recovery word: the password input
 * type (keyboards offer no suggestions and do not learn from it) with NO visual transformation, so
 * the text stays readable; no autocorrect, no capitals, and the personalised-learning private IME
 * option. What the keyboard actually receives is asserted in `KeyboardFlagsTest`.
 */
fun secretKeyboard(ime: androidx.compose.ui.text.input.ImeAction = androidx.compose.ui.text.input.ImeAction.Default) = KeyboardOptions(
    capitalization = androidx.compose.ui.text.input.KeyboardCapitalization.None,
    autoCorrectEnabled = false,
    keyboardType = androidx.compose.ui.text.input.KeyboardType.Password,
    imeAction = ime,
    platformImeOptions = androidx.compose.ui.text.input.PlatformImeOptions("flagNoPersonalizedLearning"),
)

/** Writes text to the system clipboard marked sensitive (`ClipDescription.EXTRA_IS_SENSITIVE`, API 33; minSdk 34). */
object SensitiveClip {
    fun put(context: android.content.Context, text: String) {
        val cm = context.getSystemService(android.content.Context.CLIPBOARD_SERVICE) as? android.content.ClipboardManager ?: return
        val clip = android.content.ClipData.newPlainText("Graffito", text)
        clip.description.extras = android.os.PersistableBundle().apply { putBoolean(android.content.ClipDescription.EXTRA_IS_SENSITIVE, true) }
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
 * [rememberShellField]: a snapshot older than the flag's own latest input is
 * ignored, a newer one wins when it differs.
 */
@Composable
fun rememberShellFlag(shellValue: Boolean, section: ViewSection, onInput: (Boolean) -> Long): Pair<Boolean, (Boolean) -> Unit> {
    val applied = LocalInputApplied.current(section)
    var value by remember { mutableStateOf(shellValue) }
    val sync = remember { InputSync() }
    LaunchedEffect(shellValue, applied) { sync.adopt(applied, shellValue, value)?.let { value = it } }
    return value to { v: Boolean -> if (v != value) { value = v; sync.onSent(onInput(v)) } }
}

/**
 * Keeps the window this is composed in (an activity's or a dialog's) out of autofill and password managers: a
 * recovery word or a passphrase is never offered to, or saved by, an autofill service.
 */
@Composable
fun ExcludeFromAutofill() {
    val view = androidx.compose.ui.platform.LocalView.current
    androidx.compose.runtime.SideEffect { excludeFromAutofill(view.rootView) }
}

fun excludeFromAutofill(root: android.view.View) {
    root.importantForAutofill = android.view.View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
}
