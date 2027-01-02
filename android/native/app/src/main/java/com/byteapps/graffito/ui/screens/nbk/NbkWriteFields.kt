package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.VisibilityIcon
import com.byteapps.graffito.ui.VisibilityOffIcon
import com.byteapps.graffito.ui.WithSensitiveToolbar
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkPasswordState
import uniffi.graffito_shell.NbkWriteView

/**
 * A typed secret of the page of writing. It is only here and in the shell: in memory, never in the saved state, so a new
 * activity takes it from the shell's view again. No `toString` says what it is.
 */
internal class NbkSecretField {
    var value by mutableStateOf(TextFieldValue())
        private set
    private var open = false
    private var touched = false

    /**
     * To be called before the field is drawn. While it is not [open] it is empty. Once it is, it starts with what the shell
     * has, and from the first letter on it is the user's: an older view never writes over what was typed since.
     */
    fun follow(open: Boolean, shell: RedactedSecret) {
        if (!open) {
            if (value.text.isNotEmpty()) value = TextFieldValue()
            touched = false
        } else if (!touched) {
            val text = shell.reveal()
            if (text != value.text) value = TextFieldValue(text, TextRange(text.length))
        }
        this.open = open
    }

    /** The user typed. True: the text is another one, which the shell has to hear of. */
    fun type(typed: TextFieldValue): Boolean {
        if (!open) return false // the keyboard is late, and the text is gone
        val changed = typed.text != value.text
        value = typed
        if (changed) touched = true
        return changed
    }

    fun secret() = RedactedSecret(value.text)

    /** What was typed was taken, so it does not stay here. */
    fun clear() {
        value = TextFieldValue()
        touched = false
    }
}

/** The shell hears of it a moment later, and a lock may not follow. Nothing is composed then, so it is not left to the views. */
@Composable
internal fun ClearWhenTheAppIsLeft(field: NbkSecretField) {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    DisposableEffect(lifecycle, field) {
        val observer = LifecycleEventObserver { _, event -> if (event == Lifecycle.Event.ON_STOP) field.clear() }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer); field.clear() }
    }
}

/** The three secrets of the page of writing, and when each of them goes. */
internal class NbkWriteFields {
    val note = NbkSecretField()
    val password = NbkSecretField()
    val again = NbkSecretField()

    /**
     * [NbkFields.CLEAR] (a lock, a sent note) empties all three. The passwords go also when the owner turns the password off
     * or the note becomes public, and as soon as the page is [leaving].
     */
    fun follow(view: NbkWriteView, leaving: Boolean) {
        val typing = view.fields == NbkFields.TYPING
        val locks = typing && !leaving && view.passwordState != NbkPasswordState.OFF
        note.follow(typing, view.text)
        password.follow(locks, view.password)
        again.follow(locks, view.passwordAgain)
    }
}

/** The text of the note. While it is [private], Copy and Cut write a sensitive clip and the keyboard does not learn from it. */
@Composable
internal fun NbkNoteField(field: NbkSecretField, private: Boolean, tag: String, modifier: Modifier = Modifier, onTyped: (RedactedSecret) -> Unit) {
    val type = { v: TextFieldValue -> if (field.type(v)) onTyped(field.secret()) }
    WithSensitiveToolbar(private, { field.value }, type) {
        OutlinedTextField(
            field.value, type, modifier.fillMaxWidth().testTag(tag), label = { Text("Note") }, minLines = 4,
            // Longer than that it scrolls in itself: a field as high as a pasted book cannot be laid out, and the app would end.
            maxLines = 60,
            keyboardOptions = KeyboardOptions(autoCorrectEnabled = !private),
        )
    }
}

/** Why what was handed over did not work: an error icon and normal text, read out when it comes. */
@Composable
private fun FieldNews(text: String) = Row(
    Modifier.testTag(Ids.NBK_PASSWORD_ERROR).semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }.padding(top = 4.dp), horizontalArrangement = Arrangement.spacedBy(8.dp),
) {
    Icon(Icons.Filled.Warning, contentDescription = null, Modifier.size(smallIconSize()), tint = MaterialTheme.colorScheme.error)
    Text(text, color = MaterialTheme.colorScheme.onSurface)
}

/**
 * A password: masked, with a button that shows it, and never offered to the keyboard's memory or to autofill. [error] is said under it, and
 * read out when it comes if it [is news][errorIsNews] and not about what is being typed. [wrong]: it is about what was typed, so the field has the
 * colours of an error. [onDone]: what the keyboard's Done does beside closing the keyboard.
 */
@Composable
internal fun NbkPasswordField(
    field: NbkSecretField, label: String, tag: String, last: Boolean, error: String = "", errorIsNews: Boolean = false, wrong: Boolean = true,
    onDone: (() -> Unit)? = null, onTyped: (RedactedSecret) -> Unit,
) {
    var show by remember { mutableStateOf(false) }
    val type = { v: TextFieldValue -> if (field.type(v)) onTyped(field.secret()) }
    WithSensitiveToolbar(true, { field.value }, type) {
        OutlinedTextField(
            field.value, type, Modifier.fillMaxWidth().testTag(tag), label = { Text(label) }, singleLine = true,
            isError = wrong && error.isNotEmpty(), supportingText = if (error.isEmpty()) null else ({ if (errorIsNews) FieldNews(error) else Text(error) }),
            visualTransformation = if (show) VisualTransformation.None else PasswordVisualTransformation(),
            keyboardOptions = secretKeyboard(if (last) ImeAction.Done else ImeAction.Next),
            keyboardActions = if (onDone == null) KeyboardActions.Default else KeyboardActions(onDone = { defaultKeyboardAction(ImeAction.Done); onDone() }),
            trailingIcon = {
                IconButton(onClick = { show = !show }, modifier = Modifier.heightIn(min = 48.dp)) {
                    Icon(if (show) VisibilityOffIcon else VisibilityIcon, contentDescription = if (show) "Hide ${label.lowercase()}" else "Show ${label.lowercase()}")
                }
            },
        )
    }
}
