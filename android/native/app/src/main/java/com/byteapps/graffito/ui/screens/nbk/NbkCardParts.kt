package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.LocalOverlaySecurity
import com.byteapps.graffito.ui.WithSensitiveToolbar
import com.byteapps.graffito.ui.screens.ActionGuard
import com.byteapps.graffito.ui.screens.PinnedBar
import com.byteapps.graffito.ui.screens.QUESTION_PAUSE_MS
import com.byteapps.graffito.ui.screens.screenMargin
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkCardAnswer
import uniffi.graffito_shell.NbkCardAsk
import uniffi.graffito_shell.NbkCardQuestion
import uniffi.graffito_shell.NbkCheckWords
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkSenderProof

// What the pages of the own card and of the contacts have in common.

/** The check words of a card, all eight with their numbers, and that they are no recovery phrase. Not one of them without the others. */
@Composable
internal fun ColumnScope.NbkWords(words: NbkCheckWords) {
    if (words.words.size != 8) return
    val large = LocalDensity.current.fontScale >= 1.5f
    words.words.withIndex().chunked(2).forEach { pair ->
        Row(Modifier.fillMaxWidth().height(IntrinsicSize.Min), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            for ((n, word) in pair) Surface(
                Modifier.weight(1f).fillMaxHeight().testTag(Ids.nbkWord(n + 1)).semantics(mergeDescendants = true) {},
                shape = MaterialTheme.shapes.small, color = MaterialTheme.colorScheme.surfaceContainer,
            ) {
                val number = @Composable { Text("${n + 1}", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant) }
                // Never broken in two: a half word is not what the other person reads.
                val itself = @Composable { Text(word, style = MaterialTheme.typography.bodyLarge, softWrap = false) }
                if (large) Column(Modifier.padding(horizontal = 6.dp, vertical = 4.dp)) { number(); itself() }
                else Row(Modifier.padding(horizontal = 12.dp, vertical = 10.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) { number(); itself() }
            }
        }
    }
    NbkBody(words.notAPhrase, Modifier.testTag(Ids.NBK_NOT_A_PHRASE))
}

/** The round mark with the first letter of a name. The name stands beside it, so it says nothing. */
@Composable
internal fun NbkInitial(name: String) {
    val style = MaterialTheme.typography.titleMedium
    val size = with(LocalDensity.current) { style.lineHeight.toDp() } * 1.5f
    Surface(Modifier.size(size).clearAndSetSemantics {}, shape = CircleShape, color = MaterialTheme.colorScheme.primaryContainer) {
        Box(contentAlignment = Alignment.Center) { Text(initialOf(name), style = style, softWrap = false) }
    }
}

/** The pinned bar with more than one button. */
@Composable
internal fun NbkButtonsBar(content: @Composable ColumnScope.() -> Unit) = PinnedBar {
    Column(Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(4.dp), content = content)
}

/** A button over the whole width of such a bar. */
internal fun Modifier.wideButton(tag: String = "") = fillMaxWidth().heightIn(min = 48.dp).then(if (tag.isEmpty()) Modifier else Modifier.testTag(tag))

/** The headline of a page that says one thing. */
@Composable
internal fun NbkHeadline(text: String, modifier: Modifier = Modifier) {
    if (text.isNotEmpty()) Text(text, modifier.semantics { heading(); liveRegion = LiveRegionMode.Polite }, style = MaterialTheme.typography.headlineSmall)
}

@Composable
internal fun NbkLarge(text: String, modifier: Modifier = Modifier) {
    if (text.isNotEmpty()) Text(text, modifier, style = MaterialTheme.typography.bodyLarge)
}

/**
 * A name that is typed. A phrase or a key can be pasted into it by mistake, so it is a secret as the other fields are. One line: it scrolls in
 * itself, and the shell says when it is too long.
 */
@Composable
internal fun NbkNameField(field: NbkSecretField, label: String, note: String, modifier: Modifier = Modifier, error: Boolean = false, onTyped: (RedactedSecret) -> Unit) {
    val type = { v: TextFieldValue -> if (field.type(v)) onTyped(field.secret()) }
    WithSensitiveToolbar(true, { field.value }, type) {
        OutlinedTextField(
            field.value, type, modifier.fillMaxWidth(), label = { Text(label) }, singleLine = true, isError = error,
            supportingText = note.takeIf { it.isNotEmpty() }?.let { { Text(it) } }, keyboardOptions = secretKeyboard(ImeAction.Done),
        )
    }
}

/** Whether a question about [keys] is up long enough for what goes on: see [QUESTION_PAUSE_MS]. */
@Composable
internal fun rememberPaused(vararg keys: Any?): Boolean {
    var ready by remember(*keys) { mutableStateOf(false) }
    LaunchedEffect(*keys) { kotlinx.coroutines.delay(QUESTION_PAUSE_MS); ready = true }
    return ready
}

/** One button of [NbkAnswers]. [goesOn]: it is not the one that changes nothing, so it waits. [danger]: it takes something away. */
internal class NbkAnswerTo(val label: String, val goesOn: Boolean, val danger: Boolean, val onTap: () -> Unit)

/**
 * A question of the shell with its answers, in its order; the first changes nothing. [lines]: what it is about, one below the other. [notice]:
 * why the last answer did not hold. [outside]: whether a tap beside it closes it.
 */
@Composable
internal fun NbkAnswers(about: Any, title: String, text: String, lines: List<String>, answers: List<NbkAnswerTo>, notice: NbkNotice?, outside: Boolean, onClose: () -> Unit) = key(about) {
    val ready = rememberPaused(about)
    val button: @Composable (Int) -> Unit = { n ->
        val one = answers[n]
        TextButton(
            one.onTap, Modifier.heightIn(min = 48.dp).testTag(Ids.nbkAnswer(n)), enabled = ready || !one.goesOn,
            colors = if (one.danger) ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error) else ButtonDefaults.textButtonColors(),
        ) { Text(one.label) }
    }
    AlertDialog(
        onDismissRequest = onClose, modifier = Modifier.testTag(Ids.NBK_QUESTION),
        properties = DialogProperties(dismissOnClickOutside = outside, securePolicy = LocalOverlaySecurity.current.policy()),
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (notice != null && !notice.isEmpty()) {
                    Text(notice.title, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.error)
                    Text(notice.text)
                }
                Text(text)
                for (line in lines) Text(line, style = MaterialTheme.typography.titleSmall.forNames())
            }
        },
        confirmButton = { for (n in answers.indices) if (answers[n].goesOn) button(n) },
        dismissButton = { for (n in answers.indices) if (!answers[n].goesOn) button(n) },
    )
}

/**
 * The question about an own card. The answer says which notebook, which question and which cards the owner SAW: the ones that are drawn here.
 * [senderProof]: of the card it is about, where the page knows it. [onLeave]: see [answerOfClosing].
 */
@Composable
internal fun NbkAskAboutCard(
    question: NbkCardQuestion, number: UInt, proof: NbkSenderProof, guard: ActionGuard, send: (NbkAction) -> Unit, onLeave: () -> Unit,
    senderProof: Boolean? = null, notice: NbkNotice? = null,
) {
    if (question.ask == NbkCardAsk.NOTHING) return
    val keys = question.cards.map { it.key }
    val answer = { with: NbkCardAnswer -> guard.run { send(NbkAction.AnswerCard(number, question.ask, keys, with)) } }
    val closing = answerOfClosing(question, proof)
    NbkAnswers(
        question.ask to keys, question.title, question.text, question.cards.map { cardLine(it.number, it.name, senderProof) },
        question.answers.map {
            val stays = it.answer == NbkCardAnswer.NOT_NOW || it.answer == NbkCardAnswer.KEEP_ON
            NbkAnswerTo(it.label, goesOn = !stays, danger = it.answer == NbkCardAnswer.TURN_OFF && question.ask == NbkCardAsk.TURN_OFF_PROOF) { answer(it.answer) }
        },
        notice, outside = closing != null,
    ) { if (closing == null) onLeave() else answer(closing) }
}
