package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.ModalBottomSheetProperties
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.LocalOverlaySecurity
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.screens.DialogText
import com.byteapps.graffito.ui.screens.PinnedBar
import com.byteapps.graffito.ui.screens.PinnedStatus
import com.byteapps.graffito.ui.screens.screenMargin
import com.byteapps.graffito.ui.secureDialogProperties
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAnswer
import uniffi.graffito_shell.NbkAnswerButton
import uniffi.graffito_shell.NbkAsk
import uniffi.graffito_shell.NbkCostKind
import uniffi.graffito_shell.NbkCosts
import uniffi.graffito_shell.NbkFeeSpeed
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkQuestion
import uniffi.graffito_shell.NbkSpeedRate
import uniffi.graffito_shell.NbkSum
import uniffi.graffito_shell.NbkSumLine
import uniffi.graffito_shell.NbkWarning

// What the pages of writing, of the review and of a higher fee have in common.

/** The outlined card of the content of a page. */
@Composable
internal fun NbkOutlined(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    OutlinedCard(modifier.fillMaxWidth().padding(horizontal = screenMargin())) {
        Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp), content = content)
    }
}

/** A line with an icon before it, centred on the first line whatever the font. */
@Composable
internal fun NbkIconLine(icon: ImageVector, text: String, style: TextStyle, modifier: Modifier = Modifier) {
    Row(modifier, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Icon(icon, contentDescription = null, Modifier.size(with(LocalDensity.current) { style.lineHeight.toDp() }), tint = MaterialTheme.colorScheme.onSurface)
        Text(text, Modifier.weight(1f), style = style, color = MaterialTheme.colorScheme.onSurface)
    }
}

/**
 * Every warning, whole, with its title. They stand at the beginning of a page, so that they are seen before its button is.
 * [onChangeFee]: what the button of a warning about the fee opens, on the page where the shell gives it one.
 */
@Composable
internal fun NbkWarnings(warnings: List<NbkWarning>, onChangeFee: () -> Unit = {}) {
    warnings.forEachIndexed { n, warning ->
        NbkCardBox(warning.title, Modifier.testTag(Ids.nbkWarning(n))) {
            NbkBody(warning.text)
            if (warning.button.isNotEmpty()) NbkCardButton(warning.button, Ids.NBK_CHANGE_FEE, onChangeFee)
        }
    }
}

/** What a transaction costs, line by line. Each amount is the shell's text. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun NbkCostCard(costs: NbkCosts, title: String = "") {
    if (costs.lines.isEmpty()) return
    NbkOutlined(Modifier.testTag(Ids.NBK_COST)) {
        if (title.isNotEmpty()) Text(title, style = MaterialTheme.typography.bodyLarge)
        costs.lines.forEachIndexed { n, line ->
            val total = line.kind == NbkCostKind.TOTAL
            if (total) HorizontalDivider()
            val weight = if (total) FontWeight.Bold else null
            // The amount goes under its label where the two do not fit beside each other.
            Column(Modifier.fillMaxWidth().testTag(Ids.nbkCostLine(n)).semantics(mergeDescendants = true) {}) {
                FlowRow(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                    Text(line.label, Modifier.padding(end = 16.dp), style = MaterialTheme.typography.bodyMedium, fontWeight = weight)
                    Text(if (line.fiat.isEmpty()) line.amount else "${line.amount} (${line.fiat})", style = MaterialTheme.typography.bodyMedium, fontWeight = weight)
                }
                if (line.detail.isNotEmpty()) Text(line.detail, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
    }
}

/**
 * The sum before the review of a step, line by line; each amount is the shell's text, and never broken in two. What comes of it stands below a line,
 * as a total does. [stays]: what the line of what stays behind says of itself, with how many coins it is; [detail]: why they stay.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun NbkSumCard(lines: List<NbkSumLine>, stays: String = "", detail: String = "") {
    if (lines.isEmpty()) return
    // Right under what it explains.
    val explained = lines.indexOfFirst { it.sum == NbkSum.STAYS_BEHIND }
    val explanation: @Composable () -> Unit = {
        if (detail.isNotEmpty()) Text(detail, Modifier.testTag(Ids.NBK_STAYS), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    NbkOutlined(Modifier.testTag(Ids.NBK_COST)) {
        lines.forEachIndexed { n, line ->
            val total = line.sum == NbkSum.ADDED_TO_THE_REST || line.sum == NbkSum.ARRIVES
            if (total) HorizontalDivider()
            val weight = if (total) FontWeight.Bold else null
            // "Stays behind: 2 coins · 588 sats": the amount is in its own column.
            val label = if (line.sum == NbkSum.STAYS_BEHIND && stays.isNotEmpty()) stays.substringBeforeLast(" · ") else line.label
            // The amount goes whole under its label where the two do not fit beside each other. Without a weight: one would give it what is left of the
            // line, and break it there.
            FlowRow(Modifier.fillMaxWidth().testTag(Ids.nbkCostLine(n)).semantics(mergeDescendants = true) {}, horizontalArrangement = Arrangement.SpaceBetween) {
                Text(
                    label, Modifier.padding(end = 16.dp), style = MaterialTheme.typography.bodyMedium, fontWeight = weight,
                    color = if (total) LocalContentColor.current else MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Text(line.amount, style = MaterialTheme.typography.bodyMedium, fontWeight = weight)
            }
            if (n == explained) explanation()
        }
        if (explained < 0) explanation()
    }
}

/** A card whose rest is behind a tap on its head. */
@Composable
internal fun NbkMoreCard(title: String, line: String, tag: String, content: @Composable ColumnScope.() -> Unit) {
    var open by rememberSaveable { mutableStateOf(false) }
    OutlinedCard(Modifier.fillMaxWidth().padding(horizontal = screenMargin())) {
        NbkHeadRow(
            title, line, if (open) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown,
            Modifier.clickable { open = !open }.semantics { stateDescription = if (open) "Expanded" else "Collapsed" }.testTag(tag),
        )
        if (open) Column(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 16.dp), verticalArrangement = Arrangement.spacedBy(12.dp), content = content)
    }
}

/** The head of a card that opens something: a title, a line under it, an icon. */
@Composable
internal fun NbkHeadRow(title: String, line: String, icon: ImageVector, modifier: Modifier) {
    Row(modifier.fillMaxWidth().heightIn(min = 56.dp).padding(16.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            if (line.isNotEmpty()) Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Icon(icon, contentDescription = null)
    }
}

/** One of several choices. A tap on the one that is chosen already says nothing. */
@Composable
internal fun NbkChoice(title: String, line: String, chosen: Boolean, tag: String, enabled: Boolean = true, onChoose: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().heightIn(min = 48.dp)
            .selectable(selected = chosen, enabled = enabled, role = Role.RadioButton, onClick = { if (!chosen) onChoose() })
            .testTag(tag).padding(vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        RadioButton(selected = chosen, onClick = null, enabled = enabled)
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.bodyLarge)
            if (line.isNotEmpty()) Text(line, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

private val RATE_SAVER = OfThisProcess("")
private val TOUCHED_SAVER = OfThisProcess(false)

/**
 * How fast, of [speeds], each with what it is now ([rates]), and with "Custom" the fee as typed. [perKvb]: of the choice. Under the field
 * stands the [hint], which says the least that is taken, or without one the [refusal] of what was typed. Until something is typed the field
 * follows the shell. [of]: the note it is about, so that what was typed for another one does not stay.
 */
@Composable
internal fun NbkFeeChoice(speeds: List<NbkFeeSpeed>, speed: NbkFeeSpeed, rates: List<NbkSpeedRate>, perKvb: ULong?, hint: String, refusal: String, send: (NbkAction) -> Unit, of: String = "") {
    Column(Modifier.fillMaxWidth().selectableGroup()) {
        for (one in speeds) {
            val rate = if (one == speed && perKvb != null) perKvb else rates.firstOrNull { it.speed == one }?.perKvb
            NbkChoice(speedLabel(one), rate?.let(::rateLine) ?: "", one == speed, Ids.NBK_FEE_SPEED) { send(NbkAction.FeeSpeed(one)) }
        }
    }
    if (speed == NbkFeeSpeed.CUSTOM) {
        var touched by rememberSaveable(of, stateSaver = TOUCHED_SAVER) { mutableStateOf(false) }
        var typed by rememberSaveable(of, stateSaver = RATE_SAVER) { mutableStateOf("") }
        val shown = if (touched) typed else rateToType(perKvb)
        OutlinedTextField(
            shown, { if (it != shown) { touched = true; typed = it; send(NbkAction.FeeRate(typedRate(it))) } },
            Modifier.fillMaxWidth().testTag(Ids.NBK_FEE_RATE), label = { Text("Fee in sat/vB") }, singleLine = true,
            isError = refusal.isNotEmpty(),
            supportingText = hint.ifEmpty { refusal }.takeIf { it.isNotEmpty() }?.let { { Text(it) } },
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Decimal, imeAction = ImeAction.Done),
        )
    }
}

/**
 * The bar at the bottom: why it does not go on, and the main button. [busy]: it was tapped, and the shell works.
 */
@Composable
internal fun NbkCommitBar(label: String, tag: String, icon: ImageVector?, enabled: Boolean, busy: Boolean, reason: String, onClick: () -> Unit) {
    PinnedBar {
        Column {
            PinnedStatus(reason, tag = Ids.NBK_REFUSED)
            MainButton(
                onClick = onClick, enabled = enabled && !busy,
                modifier = Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp).heightIn(min = 48.dp).testTag(tag),
            ) {
                if (busy) NbkSpinner(Modifier.padding(end = ButtonDefaults.IconSpacing))
                else if (icon != null) Icon(icon, contentDescription = null, Modifier.padding(end = ButtonDefaults.IconSpacing).size(ButtonDefaults.IconSize))
                // Also said when it changes: a note with a password takes seconds.
                Text(label, Modifier.semantics { liveRegion = LiveRegionMode.Polite }, textAlign = TextAlign.Center)
            }
        }
    }
}

/** The bar of a page that has nothing to review or to send: the way back is its main button. */
@Composable
internal fun NbkBackBar(label: String, onBack: () -> Unit) = PinnedBar {
    MainButton(onBack, Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp).heightIn(min = 48.dp).testTag(Ids.NBK_GO_BACK)) {
        Text(label, textAlign = TextAlign.Center)
    }
}

@Composable
internal fun NbkSpinner(modifier: Modifier = Modifier) {
    val line = with(LocalDensity.current) { MaterialTheme.typography.bodySmall.lineHeight.toDp() }
    CircularProgressIndicator(modifier.size(line), color = LocalContentColor.current, strokeWidth = 2.dp)
}

/** The notice at the head of a page, with its way out. Only one with a title: a short one stands beside the button alone. */
@Composable
internal fun NbkReasonCard(notice: NbkNotice, onButton: () -> Unit) {
    if (notice.title.isNotEmpty()) NbkNoticeCard(notice, Ids.NBK_STATUS, wayOutTag(notice.wayOut, 0u), onButton = onButton)
}

/** Everything over a page that is more than a question: its [content] scrolls, and the capture rules of the page hold for it. [secret]: a key could
 * be typed or pasted into it, so it is hidden from capture over every page, and from autofill. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun NbkSheet(title: String, onClose: () -> Unit, tag: String = "", secret: Boolean = false, content: @Composable ColumnScope.() -> Unit) {
    ModalBottomSheet(
        onDismissRequest = onClose,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        properties = ModalBottomSheetProperties(securePolicy = LocalOverlaySecurity.current.policy(always = secret)),
    ) {
        // The window of the sheet, not that of the page.
        if (secret) ExcludeFromAutofill()
        Column(
            Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).navigationBarsPadding().padding(horizontal = screenMargin()).padding(bottom = 16.dp)
                .then(if (tag.isEmpty()) Modifier else Modifier.testTag(tag)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
            content()
        }
    }
}

/**
 * The question of the shell, on the page or on the review [id]. Closing it is "not now". One question gets one answer,
 * so a tap on a button and the closing after it do not say two things. No answer sends the note. [pause]: another question can have
 * stood in the same place, so what goes on waits [QUESTION_PAUSE_MS], and a double tap does not answer what nobody has read.
 */
@Composable
internal fun NbkAskQuestion(question: NbkQuestion, id: String, send: (NbkAction) -> Unit, pause: Boolean = false) {
    if (question.ask == NbkAsk.NOTHING) return
    var answered by remember(question.ask, id) { mutableStateOf(false) }
    val ready = !pause || rememberPaused(question.ask, id)
    fun answer(with: NbkAnswer) {
        if (answered) return
        // Asking for a card does not end the question.
        answered = with != NbkAnswer.ASK_FOR_CARD
        send(NbkAction.Answer(id, question.ask, with))
    }
    val close = { answer(NbkAnswer.NOT_NOW) }
    if (question.ask == NbkAsk.NO_LONGER_PRIVATE) {
        NbkSheet(question.title, close, Ids.NBK_QUESTION) {
            Text(question.text, style = MaterialTheme.typography.bodyLarge)
            question.answers.forEachIndexed { n, button ->
                val tagged = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(Ids.nbkAnswer(n))
                when (button.answer) {
                    NbkAnswer.KEEP_PRIVATE -> MainButton({ answer(button.answer) }, tagged) {
                        Icon(Icons.Filled.Lock, contentDescription = null, Modifier.padding(end = ButtonDefaults.IconSpacing).size(ButtonDefaults.IconSize))
                        Text(button.label, textAlign = TextAlign.Center)
                    }
                    NbkAnswer.ASK_FOR_CARD -> OutlinedButton({ answer(button.answer) }, tagged) { Text(button.label, textAlign = TextAlign.Center) }
                    else -> TextButton({ answer(button.answer) }, tagged) { Text(button.label, textAlign = TextAlign.Center) }
                }
            }
        }
        return
    }
    val button: @Composable (Int, NbkAnswerButton) -> Unit = { n, it ->
        TextButton({ answer(it.answer) }, Modifier.heightIn(min = 48.dp).testTag(Ids.nbkAnswer(n)), enabled = ready || it.answer == NbkAnswer.NOT_NOW) { Text(it.label) }
    }
    val all = question.answers.withIndex()
    AlertDialog(
        onDismissRequest = close, modifier = Modifier.testTag(Ids.NBK_QUESTION), properties = secureDialogProperties(),
        title = { Text(question.title) },
        text = { DialogText { Text(question.text) } },
        confirmButton = { all.filter { it.value.answer != NbkAnswer.NOT_NOW }.forEach { (n, it) -> button(n, it) } },
        dismissButton = { all.filter { it.value.answer == NbkAnswer.NOT_NOW }.forEach { (n, it) -> button(n, it) } },
    )
}
