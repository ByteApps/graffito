package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.LineBreak
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.ScheduleIcon
import com.byteapps.graffito.ui.screens.DialogText
import com.byteapps.graffito.ui.screens.screenMargin
import com.byteapps.graffito.ui.secureDialogProperties
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkWayOut

/** A contact card (the Material "contact_mail"-like glyph of the drafts), which material-icons-core does not ship. */
internal val ContactCardIcon: ImageVector = ImageVector.Builder(
    name = "ContactCard", defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f,
).addPath(
    pathData = addPathNodes(
        "M20,4H4a2,2 0 0 0 -2,2v12a2,2 0 0 0 2,2h16a2,2 0 0 0 2,-2V6a2,2 0 0 0 -2,-2zM8.5,8a2.25,2.25 0 1 1 0,4.5a2.25,2.25 0 0 1 0,-4.5z" +
            "M13,17H4v-0.75c0,-1.5 3,-2.25 4.5,-2.25s4.5,0.75 4.5,2.25V17zM20,14h-5v-1.5h5V14zM20,11h-5V9.5h5V11z",
    ),
    fill = SolidColor(Color.Black),
).build()

internal fun NbkNotice.isEmpty() = title.isEmpty() && text.isEmpty()

/** A small icon beside text: as high as a line of small text, so it grows with the font. */
@Composable
internal fun smallIconSize(): Dp = with(LocalDensity.current) { MaterialTheme.typography.bodySmall.lineHeight.toDp() }

/** The clock of what waits, at [smallIconSize]. The words beside it say it, so no description. */
@Composable
internal fun NbkClock() {
    Icon(ScheduleIcon, contentDescription = null, Modifier.size(smallIconSize()), tint = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** Small text with an icon centred on its first line. */
@Composable
internal fun NbkWarningLine(text: String, icon: ImageVector = Icons.Filled.Warning) {
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        Icon(icon, contentDescription = null, Modifier.size(smallIconSize()), tint = MaterialTheme.colorScheme.onSurface)
        Text(text, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurface)
    }
}

/**
 * The tinted card of something to look at: its title, what it says, and what can be done. Without a title the icon stands beside what it says.
 * The room above and below it is that of the page: a list that has none puts [IN_A_LIST] around it.
 */
@Composable
internal fun NbkCardBox(
    title: String,
    modifier: Modifier = Modifier,
    titleStyle: TextStyle = MaterialTheme.typography.titleSmall,
    icon: (@Composable () -> Unit)? = { Icon(Icons.Filled.Warning, contentDescription = null, Modifier.size(24.dp)) },
    content: @Composable ColumnScope.() -> Unit,
) {
    Card(
        modifier.fillMaxWidth().padding(horizontal = screenMargin()),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
    ) {
        if (title.isEmpty() && icon != null) Row(Modifier.fillMaxWidth().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            icon()
            Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(8.dp), content = content)
        } else Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (title.isNotEmpty()) Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                icon?.invoke()
                Text(title, Modifier.weight(1f), style = titleStyle)
            }
            content()
        }
    }
}

/** The room of a [NbkCardBox] in a list whose items have none between them. */
internal val IN_A_LIST = Modifier.padding(vertical = 8.dp)

/** For a line that is full of names: a long one breaks at a syllable, and no line is left short for it. */
internal fun TextStyle.forNames() = copy(hyphens = Hyphens.Auto, lineBreak = LineBreak.Paragraph)

@Composable
internal fun NbkBody(text: String, modifier: Modifier = Modifier) {
    if (text.isNotEmpty()) Text(text, modifier, style = MaterialTheme.typography.bodyMedium)
}

/** A button of a card. */
@Composable
internal fun NbkCardButton(label: String, tag: String, onClick: () -> Unit) {
    OutlinedButton(onClick, Modifier.heightIn(min = 48.dp).testTag(tag)) { Text(label, textAlign = TextAlign.Center) }
}

/** A notice as a card. [busy]: something runs, shown as a bar. [tag] is the card's, [buttonTag] its button's. */
@Composable
internal fun NbkNoticeCard(notice: NbkNotice, tag: String, buttonTag: String, busy: Boolean = false, onButton: () -> Unit) {
    NbkCardBox(
        notice.title, Modifier.testTag(tag),
        icon = if (busy) null else ({ Icon(if (notice.wayOut == NbkWayOut.UNLOCK) Icons.Filled.Lock else Icons.Filled.Warning, contentDescription = null) }),
    ) {
        NbkBody(notice.text)
        if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        if (notice.button.isNotEmpty()) NbkCardButton(notice.button, buttonTag, onButton)
    }
}

/** A notice in the middle of a page that has nothing else to show: its button is the page's main action. */
@Composable
internal fun NbkNoticeBlock(notice: NbkNotice, tag: String, buttonTag: String, busy: Boolean = false, onButton: () -> Unit) {
    // Tighter at a large font, so that the button stands above the floating one without a scroll.
    val tight = LocalDensity.current.fontScale >= 1.5f
    Column(
        Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = if (tight) 8.dp else 24.dp).testTag(tag),
        verticalArrangement = Arrangement.spacedBy(if (tight) 8.dp else 16.dp), horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (busy) LinearProgressIndicator(Modifier.fillMaxWidth())
        Text(notice.title, style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
        if (notice.text.isNotEmpty()) Text(
            notice.text, style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
        )
        if (notice.button.isNotEmpty()) MainButton(onClick = onButton, modifier = Modifier.fillMaxWidth().heightIn(min = 48.dp).testTag(buttonTag)) {
            if (notice.wayOut == NbkWayOut.ADD_BITCOIN) Icon(Icons.Filled.Add, contentDescription = null, Modifier.padding(end = ButtonDefaults.IconSpacing).size(ButtonDefaults.IconSize))
            Text(notice.button, textAlign = TextAlign.Center)
        }
    }
}

/** A question with one commit button. [danger]: what it does cannot be undone. */
@Composable
internal fun NbkQuestionDialog(
    title: String,
    text: String,
    confirm: String,
    tag: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
    danger: Boolean = false,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        properties = secureDialogProperties(),
        title = if (title.isEmpty()) null else ({ Text(title) }),
        text = { DialogText { Text(text) } },
        confirmButton = {
            TextButton(
                onConfirm, Modifier.heightIn(min = 48.dp).testTag(tag),
                colors = if (danger) ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.error) else ButtonDefaults.textButtonColors(),
            ) { Text(confirm) }
        },
        dismissButton = { TextButton(onDismiss, Modifier.heightIn(min = 48.dp)) { Text("Cancel") } },
    )
}

/**
 * Whether the user opened a dialog that can only be there while [possible]. It is closed for good when that ends, so it
 * does not come back by itself later, for something else. A rotation keeps it, a new process does not.
 */
@Composable
internal fun rememberAsked(possible: Boolean): MutableState<Boolean> {
    val asked = rememberSaveable(stateSaver = ASKED_SAVER) { mutableStateOf(false) }
    SideEffect { if (!possible) asked.value = false }
    return asked
}

/**
 * The same for a question about one thing, as it was when it was asked. It is closed for good when [possible] does not
 * hold for it any more, as after a lock. A page that is leaving draws its last view, and its question with it.
 */
@Composable
internal fun <T : Any> rememberAskedAbout(possible: (T) -> Boolean): MutableState<T?> {
    val asked = remember { mutableStateOf<T?>(null) }
    SideEffect { if (asked.value?.let(possible) == false) asked.value = null }
    return asked
}

/**
 * Saves a value for this process alone; in another one it is [otherwise]. After a restart the app starts on another page,
 * and what was saved would wait until the page of the dialog is opened again.
 */
internal class OfThisProcess<T : Any>(private val otherwise: T, private val process: String = PROCESS) : Saver<T, Any> {
    override fun SaverScope.save(value: T): Any = arrayListOf(process, value)

    @Suppress("UNCHECKED_CAST")
    override fun restore(value: Any): T = (value as List<Any>).let { (from, kept) -> if (from == process) kept as T else otherwise }
}

private val PROCESS = java.util.UUID.randomUUID().toString()
private val ASKED_SAVER = OfThisProcess(false)
private val NAME_SAVER = OfThisProcess("")

/** A dialog that takes a name. [allowEmpty]: the shell has a name of its own for an empty one. [waits]: it cannot be used just now. */
@Composable
internal fun NbkNameDialog(
    title: String,
    text: String,
    confirm: String,
    tag: String,
    allowEmpty: Boolean,
    onConfirm: (String) -> Unit,
    onDismiss: () -> Unit,
    waits: Boolean = false,
) {
    var name by rememberSaveable(stateSaver = NAME_SAVER) { mutableStateOf("") }
    val usable = !waits && (allowEmpty || name.isNotBlank())
    AlertDialog(
        onDismissRequest = onDismiss,
        properties = secureDialogProperties(),
        title = { Text(title) },
        text = {
            DialogText {
                if (text.isNotEmpty()) Text(text)
                OutlinedTextField(name, { name = it }, label = { Text("Name") }, singleLine = true, modifier = Modifier.fillMaxWidth())
            }
        },
        confirmButton = { TextButton({ onConfirm(name) }, Modifier.heightIn(min = 48.dp).testTag(tag), enabled = usable) { Text(confirm) } },
        dismissButton = { TextButton(onDismiss, Modifier.heightIn(min = 48.dp)) { Text("Cancel") } },
    )
}
