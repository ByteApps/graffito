package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.ui.Alignment
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Warning
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material3.Icon
import com.byteapps.graffito.ui.addressLine
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids

/** The screen margin: 16 dp on a compact-width window, 24 dp from 600 dp. Every screen edge and pinned bar uses it. */
@Composable
fun screenMargin(): androidx.compose.ui.unit.Dp = if (androidx.compose.ui.platform.LocalConfiguration.current.screenWidthDp >= 600) 24.dp else 16.dp

/** For a list of full-width rows: rows bring their own 16 dp, so the list adds only the rest of [screenMargin]. */
@Composable
fun rowInset(): androidx.compose.ui.unit.Dp = screenMargin() - 16.dp

/** A scrolling, keyboard-aware column for a pushed screen's content ([ime] false: a pinned bottom bar of the screen handles the keyboard). */
@Composable
fun ScreenColumn(pad: PaddingValues, ime: Boolean = true, content: @Composable () -> Unit) {
    Column(
        Modifier.fillMaxSize().padding(pad).then(if (ime) Modifier.imePadding() else Modifier).verticalScroll(rememberScrollState())
            .padding(horizontal = screenMargin(), vertical = 12.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) { content() }
}

/**
 * A whole-card choice (a door of the welcome and entropy screens): the card is
 * the 48 dp-plus target, the title and explanation read as one control.
 */
@Composable
fun ChoiceCard(title: String, subtitle: String, onClick: () -> Unit, tag: String, highlight: Boolean = false) {
    val mod = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(tag)
    val body: @Composable () -> Unit = {
        Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                title, style = MaterialTheme.typography.titleMedium,
                color = if (highlight) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurface,
            )
            Text(
                subtitle, style = MaterialTheme.typography.bodyMedium,
                color = if (highlight) MaterialTheme.colorScheme.onPrimaryContainer else MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
    if (highlight) {
        Card(onClick, mod, colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.primaryContainer)) { body() }
    } else {
        OutlinedCard(onClick, mod) { body() }
    }
}

/** An empty list: a title, one sentence and one action, centred. No action when the same one is already on screen. */
@Composable
fun EmptyState(title: String, body: String, modifier: Modifier = Modifier, action: @Composable () -> Unit = {}) {
    Column(
        modifier.fillMaxWidth().padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(8.dp, androidx.compose.ui.Alignment.CenterVertically),
        horizontalAlignment = androidx.compose.ui.Alignment.CenterHorizontally,
    ) {
        Text(title, style = MaterialTheme.typography.titleMedium, textAlign = androidx.compose.ui.text.style.TextAlign.Center)
        Text(
            body, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = androidx.compose.ui.text.style.TextAlign.Center,
        )
        action()
    }
}

/** The shell's status line (`ui.status`): an error-coloured message, absent when empty. */
@Composable
fun StatusLine(status: String, modifier: Modifier = Modifier) {
    if (status.isEmpty()) return
    Text(
        status, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.error,
        modifier = modifier.fillMaxWidth().testTag(Ids.STATUS),
    )
}

/**
 * The shell's message inside a [PinnedBar]: always in view, above the keyboard. It wraps and takes the height it needs,
 * up to 40% of the screen ([PINNED_STATUS_MIN] with the keyboard up, so a large font still leaves room for the field).
 * A longer one scrolls in itself, with an arrow under it while more is below. Nothing without a message.
 * [error]: it is known to be one, and is coloured as [StatusLine] is. [errorIcon]: the same, said by an icon in the error colour before it.
 */
@Composable
fun PinnedStatus(status: String, tag: String = Ids.STATUS, error: Boolean = false, errorIcon: Boolean = false) {
    if (status.isEmpty()) return
    val keyboardUp = WindowInsets.ime.getBottom(LocalDensity.current) > 0
    val share = (LocalConfiguration.current.screenHeightDp * 0.4f).dp
    val max = if (keyboardUp) PINNED_STATUS_MIN else maxOf(PINNED_STATUS_MIN, share)
    val scroll = rememberScrollState()
    Column {
        Row(Modifier.heightIn(max = max).verticalScroll(scroll).padding(horizontal = screenMargin(), vertical = 12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (errorIcon) Icon(Icons.Filled.Warning, contentDescription = null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.error)
            // Not [StatusLine]: that one is error-coloured, and the shell says of few of its messages that they are errors
            // (a sync that finishes while Settings is open is one of them).
            Text(
                status, Modifier.weight(1f).testTag(tag).semantics { liveRegion = LiveRegionMode.Polite },
                style = MaterialTheme.typography.bodyMedium,
                color = if (error) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
            )
        }
        MoreBelow(scroll, PINNED_STATUS_MORE)
    }
}

/** An arrow under a text that scrolls with [scroll], while more of it is below. TalkBack reads the whole text, so it is decoration. */
@Composable
internal fun ColumnScope.MoreBelow(scroll: ScrollState, tag: String) {
    if (scroll.canScrollForward) Icon(
        Icons.Filled.KeyboardArrowDown, contentDescription = null,
        Modifier.align(Alignment.CenterHorizontally).testTag(tag),
        tint = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

private val PINNED_STATUS_MIN = 160.dp

/** The "more below" arrow of [PinnedStatus]; not a control, so it has no shell id. */
const val PINNED_STATUS_MORE = "pinnedStatusMore"

/** Keys, addresses and hashes: monospaced, middle-truncated when [middle] is set. */
@Composable
fun MonoText(text: String, modifier: Modifier = Modifier, style: androidx.compose.ui.text.TextStyle = MaterialTheme.typography.bodySmall, color: androidx.compose.ui.graphics.Color = androidx.compose.ui.graphics.Color.Unspecified, middle: Boolean = false) {
    if (middle) {
        // No BoxWithConstraints: it subcomposes, and a ListItem or dialog may ask for intrinsic sizes.
        val measurer = androidx.compose.ui.text.rememberTextMeasurer()
        val s = style.copy(fontFamily = FontFamily.Monospace)
        var w by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(0) }
        val shown = androidx.compose.runtime.remember(text, w, s) { if (w <= 0) text else middleTruncate(text, w, s, measurer) }
        androidx.compose.foundation.layout.Box(modifier.fillMaxWidth().onSizeChanged { w = it.width }) {
            Text(shown, style = s, color = color, maxLines = 1, softWrap = false, overflow = TextOverflow.Clip)
        }
    } else {
        Text(text, modifier, style = style.copy(fontFamily = FontFamily.Monospace), color = color)
    }
}

/** A whole address in groups of four, so it can be read and checked aloud; it wraps between groups. A shortened one is left alone. */
@Composable
fun GroupedAddress(address: String, modifier: Modifier = Modifier, color: androidx.compose.ui.graphics.Color = androidx.compose.ui.graphics.Color.Unspecified, textAlign: androidx.compose.ui.text.style.TextAlign? = null) {
    Text(
        if ('…' in address) address else address.chunked(4).joinToString(" "), modifier, color = color, textAlign = textAlign,
        style = MaterialTheme.typography.addressLine,
    )
}

private fun middleTruncate(text: String, widthPx: Int, style: androidx.compose.ui.text.TextStyle, m: androidx.compose.ui.text.TextMeasurer): String {
    fun fits(s: String) = m.measure(s, style, maxLines = 1, softWrap = false).size.width <= widthPx
    if (fits(text)) return text
    var keep = text.length / 2
    while (keep > 1) {
        val s = text.take(keep) + "…" + text.takeLast(keep)
        if (fits(s)) return s
        keep--
    }
    return text.take(1) + "…" + text.takeLast(1)
}


/**
 * Pull-to-refresh indicator state that cannot stick. The shell's `netBusy` is the truth while a
 * sync runs, but a refresh that returns at once (no node configured) never raises it. After a pull
 * the indicator is held until `netBusy` has gone true and false again, or [giveUpMs] passes with
 * `netBusy` never rising. Returns (isRefreshing, start); call start() from `onRefresh`.
 */
@Composable
fun rememberRefreshing(netBusy: Boolean, giveUpMs: Long = 1500): Pair<Boolean, () -> Unit> {
    var requested by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
    var sawBusy by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(false) }
    androidx.compose.runtime.LaunchedEffect(requested, netBusy) {
        if (!requested) return@LaunchedEffect
        if (netBusy) sawBusy = true else if (sawBusy) { requested = false; sawBusy = false }
    }
    androidx.compose.runtime.LaunchedEffect(requested, sawBusy) {
        if (requested && !sawBusy) { kotlinx.coroutines.delay(giveUpMs); if (!sawBusy) requested = false }
    }
    return requested to { sawBusy = false; requested = true }
}

/** The clock beside the word "Pending" (DESIGN.md, status colours). The word says it, so no description. */
@Composable
fun PendingClock() {
    Icon(com.byteapps.graffito.ui.ScheduleIcon, contentDescription = null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
}

/** The leading check of a selected choice chip, so selection does not rest on the tint alone. */
fun selectedCheck(selected: Boolean): (@Composable () -> Unit)? =
    if (selected) ({ Icon(Icons.Filled.Check, contentDescription = null, Modifier.size(FilterChipDefaults.IconSize)) }) else null
