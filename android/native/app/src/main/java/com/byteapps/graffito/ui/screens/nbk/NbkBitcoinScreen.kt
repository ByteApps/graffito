package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.TextAutoSize
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.screens.rememberRefreshing
import com.byteapps.graffito.ui.screens.rowInset
import com.byteapps.graffito.ui.screens.screenMargin
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkBitcoinRow
import uniffi.graffito_shell.NbkBitcoinView
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.Route

/**
 * "Bitcoin": what all notebooks have together, and each of them. The shell says a sum only when it knows all of it; else its notice stands here, with what
 * helps. A tap on a row opens the notebook, also an archived one.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NbkBitcoinScreen(view: NbkBitcoinView, dispatch: (Action) -> Unit, onBack: () -> Unit) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    val (refreshing, startRefresh) = rememberRefreshing(view.isSearching)
    ScreenScaffold(Route.NBK_BITCOIN, "Bitcoin", onBack, compact = true) { pad ->
        // The same action as the one that opens the page: it looks at all of them, the archived ones too.
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = { startRefresh(); send(NbkAction.AllBitcoin) }, modifier = Modifier.fillMaxSize().padding(pad)) {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
                item("total") { Total(view.totalLine) }
                val notice = view.notice
                if (!notice.isEmpty()) item("notice") {
                    val again = notice.wayOut == NbkWayOut.TRY_AGAIN
                    val tag = if (again) Ids.NBK_ALL_BITCOIN else wayOutTag(notice.wayOut, null)
                    val button = { if (again) send(NbkAction.AllBitcoin) else wayOutAction(notice.wayOut, null)?.let(dispatch); Unit }
                    Box(IN_A_LIST) { NbkNoticeCard(notice, Ids.NBK_STATUS, tag, view.isSearching, button) }
                }
                if (view.emptyText.isNotEmpty()) item("empty") {
                    Text(
                        view.emptyText, Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 24.dp), textAlign = TextAlign.Center,
                        style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
                items(view.rows, key = { "nbk-${it.number}" }) { row ->
                    BitcoinRow(row) { send(NbkAction.Open(row.number)) }
                    HorizontalDivider()
                }
            }
        }
    }
}

@Composable
private fun Total(line: String) {
    if (line.isEmpty()) return
    val style = MaterialTheme.typography.headlineSmall
    // As many sats as there can be are wider than a small window at a large font.
    val tight = LocalDensity.current.fontScale >= 1.5f && line.length > 30
    Amount(
        line, style, if (tight) MaterialTheme.typography.titleMedium.copy(fontWeight = style.fontWeight) else style,
        Modifier.fillMaxWidth().padding(horizontal = screenMargin(), vertical = 12.dp).testTag(Ids.NBK_TOTAL).semantics(mergeDescendants = true) { heading(); liveRegion = LiveRegionMode.Polite },
    )
}

/** "All notebooks: 34,345 sats": what stands after the colon goes to the next line as one piece. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Amount(line: String, style: TextStyle, amountStyle: TextStyle, modifier: Modifier = Modifier, after: String = "") {
    val at = line.lastIndexOf(": ")
    FlowRow(modifier, horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        if (at > 0) Text(line.substring(0, at + 1), style = style)
        // One piece also where it is wider than the page at its own size: smaller then, never cut or broken.
        val size = TextAutoSize.StepBased(minFontSize = 9.sp, maxFontSize = amountStyle.fontSize, stepSize = 0.5.sp)
        Text(if (at > 0) line.substring(at + 2) else line, style = amountStyle, autoSize = size, maxLines = 1, softWrap = false)
        if (after.isNotEmpty()) Text(after, style = style)
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
private fun BitcoinRow(row: NbkBitcoinRow, onOpen: () -> Unit) {
    val style = MaterialTheme.typography.bodyMedium
    ListItem(
        supportingContent = { Amount(row.line, style, style, after = if (row.archived) "· Archived" else "") },
        trailingContent = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null) },
        // At the largest font the amount has a line of its own, and the arrow stays in the middle.
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier.clickable(onClick = onOpen).padding(horizontal = rowInset()).heightIn(min = 56.dp).testTag(Ids.nbkBitcoinRow(row.number)),
    ) { Text(row.name, style = MaterialTheme.typography.bodyLarge.forNames()) }
}
