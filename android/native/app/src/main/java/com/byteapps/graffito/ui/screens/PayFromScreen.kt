package com.byteapps.graffito.ui.screens

import androidx.compose.material3.FilledTonalButton
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Card
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ChangeView
import uniffi.graffito_shell.ComposeAction
import uniffi.graffito_shell.PayFromAction
import uniffi.graffito_shell.PayFromView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SpendCoin
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

/** About half a second: how long Pay from follows its layout when it opens at Change. */
private const val OPENING_FRAMES = 30

/** `copy::CHOSEN_COINS_GONE`: the one line of the shell that says more here than "select more coins". */
internal const val CHOSEN_COINS_GONE = "The coins you chose are gone. Choose coins in Pay from."

/** The shell sends a coin's value as bare digits ("35000"); show it with the locale's thousands separators. */
private fun groupedSats(value: String): String =
    value.toLongOrNull()?.let { java.text.NumberFormat.getIntegerInstance().format(it) } ?: value

/** "2 coins · 12,000 sats selected" for the chosen ones of [coins], or null when none is. */
internal fun selectedLine(coins: List<SpendCoin>): String? =
    coins.filter { it.selected }.takeIf { it.isNotEmpty() }?.let { c ->
        "${c.size} ${if (c.size == 1) "coin" else "coins"} · ${groupedSats(c.sumOf { it.value.toLongOrNull() ?: 0L }.toString())} sats selected"
    }

/**
 * A sentence of the shell that ends by sending the user to Pay from, as said on Pay from itself: [coins] is where the
 * coins are from the line, "below" or "above". Any other is unchanged.
 */
internal fun wordsOnPayFrom(said: String, coins: String): String =
    if (said.endsWith(TO_PAY_FROM)) said.removeSuffix(TO_PAY_FROM) + " $coins." else said

private const val TO_PAY_FROM = " in Pay from."

/**
 * Choose the coins a note spends: a summary of what is required against what is selected, then each source
 * (notebook, spending wallet, external wallets) as a section that opens on its own. A coin tap includes or
 * excludes it; a header tap only shows or hides the section. The one insufficiency message sits under the summary.
 * The last section says where the leftover goes ([ChangeSection]).
 * Both of the shell's routes for it, Pay from and Change, draw this one place. The app opens it by Pay from only: the
 * shell reads the coins, repaints after a refresh and answers "Add funds" on that route alone. [atChange] opens it with
 * the last section in view; [onChangeShown] then says that this was done, so a return here starts at the top.
 * [reason] is the sentence for why these coins cannot pay ([whyCoinsCannotPay]), or null; [refused]: more funds would
 * not help (`ComposeView.coinsRefused`). This route is not a secure one, so it gets that line and that answer only,
 * never the whole Compose view.
 */
@OptIn(ExperimentalLayoutApi::class, androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
fun PayFromScreen(
    ui: UiView, view: PayFromView, change: ChangeView, reason: String?, refused: Boolean,
    dispatch: (Action) -> Unit, input: (ViewInput) -> Long, onBack: () -> Unit,
    route: Route = Route.PAY_FROM, atChange: Boolean = false, onChangeShown: () -> Unit = {},
) {
    val scroll = rememberScrollState()
    val changeSection = remember { BringIntoViewRequester() }
    val changeDetail = remember { BringIntoViewRequester() }
    LaunchedEffect(Unit) {
        if (!atChange) return@LaunchedEffect
        onChangeShown()
        // A request before the page is placed returns at once and moves nothing, and a measured page (maxValue) may not
        // be placed yet; when the window is new its insets come later still and make the page longer. So the page is
        // looked at frame by frame for the time of an opening, and moved again when its length changed. A drag cancels
        // the request, and with it this.
        var length = Int.MAX_VALUE
        repeat(OPENING_FRAMES) {
            withFrameNanos { }
            if (scroll.maxValue == length) return@repeat
            length = scroll.maxValue
            changeSection.bringIntoView()
            if (effectiveChangeChoice(ui, change) == "custom" || change.changeError.isNotEmpty()) changeDetail.bringIntoView()
        }
    }
    // Whatever is used outside the Change section ends the use of that section (it scrolls to its field or its refusal only while in use).
    val changeInUse = remember { mutableStateOf(false) }
    val act = { a: Action -> changeInUse.value = false; dispatch(a) }
    ScreenScaffold(
        route, "Pay from", onBack, compact = true,
        actions = {
            IconButton(onClick = { act(Action.PayFrom(PayFromAction.FundingRefresh)) }, modifier = Modifier.size(48.dp).testTag(Ids.FUNDING_REFRESH)) {
                Icon(Icons.Filled.Refresh, contentDescription = "Refresh balances")
            }
        },
    ) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).imePadding().verticalScroll(scroll).padding(horizontal = screenMargin(), vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            // Drawn only when it has something to say: a line, or funds that fall short.
            if (view.payfromRequiredLine.isNotEmpty() || ui.payfromSelectedLine.isNotEmpty() || !ui.spendEnough) {
                val cardModifier = Modifier.fillMaxWidth()
                val body: @Composable () -> Unit = {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                        if (view.payfromRequiredLine.isNotEmpty()) SummaryLine("Needed", view.payfromRequiredLine)
                        if (ui.payfromSelectedLine.isNotEmpty()) SummaryLine("Selected", ui.payfromSelectedLine)
                        // Why the coins are refused, as in Compose. Too few or none: what to do here (the shell's
                        // line for Compose sends the user to this screen).
                        val shown = reason.takeIf { refused || it == CHOSEN_COINS_GONE }
                        if (!ui.spendEnough) {
                            Text(
                                shown?.let { wordsOnPayFrom(it, "below") } ?: "The selected coins do not cover the note and its fee. Select more coins, or add funds.",
                                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onErrorContainer,
                            )
                            if (!refused) TextButton(
                                onClick = { act(Action.Compose(ComposeAction.AddFunds)) },
                                modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.COMPOSE_ADD_FUNDS),
                            ) { Text("Add funds") }
                        }
                    }
                }
                if (ui.spendEnough) OutlinedCard(cardModifier) { body() }
                else Card(cardModifier, colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer)) { body() }
            }
            if (ui.mixedLinkageHint && !refused) {
                Text(
                    "This note spends coins from more than one wallet: their addresses become publicly linked on-chain.",
                    color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium,
                )
            }
            // The notebook's coins include those of its change chain, so the selected line counts both.
            Source("Notebook", view.fundingNotebookBalance.ifEmpty { "0 sats" }, selectedLine(view.nbPanelCoins), view.nbExpanded, "notebook", act) {
                CoinPanel(view.nbPanelTitle, view.nbPanelCoins, view.coinStrategy, "notebook", act, offerAddFunds = ui.spendEnough || refused)
            }
            if (ui.spendingCapable && ui.spendingEnabled) {
                Source("Spending wallet", view.spendingSummary, selectedLine(view.spPanelCoins), view.spExpanded, "spending", act) {
                    CoinPanel(view.spPanelTitle, view.spPanelCoins, view.coinStrategy, "spending", act)
                }
            }
            for (fw in ui.fundingWallets) {
                Source(fw.label, if (fw.busy) "Scanning…" else walletSubtitle(fw.meta), selectedLine(fw.coins), fw.expanded, "wallet:${fw.id}", act, enabled = !fw.busy) {
                    CoinPanel(fw.coinTitle, fw.coins, view.coinStrategy, "wallet:${fw.id}", act, walletId = fw.id, walletBusy = fw.busy)
                }
            }
            OutlinedButton(
                onClick = { input(ViewInput.FundingReturn(Route.PAY_FROM)); act(Action.Ui(UiAction.OpenFunding)) },
                modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OPEN_FUNDING),
            ) {
                Icon(Icons.Filled.Add, contentDescription = null, Modifier.size(18.dp))
                Text("Add external wallet…", Modifier.padding(start = 8.dp))
            }
            StatusLine(wordsOnPayFrom(statusBesideChange(ui, change), "above")) // under the sources
            ChangeSection(ui, change, changeDetail, changeInUse, dispatch, input, Modifier.padding(top = 12.dp).bringIntoViewRequester(changeSection))
        }
    }
}

/** "funded by X" reads as a sentence of its own, not as the value of a label. */
@Composable
private fun SummaryLine(label: String, value: String) {
    if (value.trimStart().startsWith("funded by", ignoreCase = true)) {
        Text(value.trim().replaceFirstChar { it.uppercase() }.let { if (it.endsWith(".")) it else "$it." }, style = MaterialTheme.typography.bodyMedium)
    } else {
        LineRow(label, value)
    }
}

@Composable
private fun LineRow(label: String, value: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
    }
}

/** The wallet's balance when the shell has scanned it ("12,000 sats"), else that it signs elsewhere. */
private fun walletSubtitle(meta: String): String =
    meta.split(" · ").firstOrNull { it.contains("sats") } ?: "Signs on another device"

/** One source: a header that shows or hides its coins, never selects. Shut, it says how many coins and how much is [selected] in it. */
@Composable
private fun Source(title: String, summary: String, selected: String?, expanded: Boolean, key: String, dispatch: (Action) -> Unit, enabled: Boolean = true, content: @Composable () -> Unit) {
    OutlinedCard(Modifier.fillMaxWidth()) {
        Column {
            ListItem(
                headlineContent = { Text(title) },
                supportingContent = listOfNotNull(summary.takeIf { it.isNotEmpty() }, selected.takeIf { !expanded }).takeIf { it.isNotEmpty() }
                    ?.let { lines -> { Column { for (line in lines) Text(line) } } },
                trailingContent = { Icon(if (expanded) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown, contentDescription = if (expanded) "Hide coins" else "Show coins") },
                modifier = Modifier.heightIn(min = 56.dp).clickable(enabled = enabled) { dispatch(Action.PayFrom(PayFromAction.PayfromExpand(key))) }
                    .semantics { heading() }.testTag(Ids.PAYFROM_EXPAND),
            )
            if (expanded) {
                HorizontalDivider()
                content()
            }
        }
    }
}

// How coins are picked, in the words Settings and Pay from share. The shell's values stay "fewest"/0 and "consolidate"/1.
internal const val COINS_FEWEST = "Fewest coins"
internal const val COINS_FEWEST_HINT = "Lowest fee now"
internal const val COINS_SMALLEST = "Smallest coins first"
internal const val COINS_SMALLEST_HINT = "Tidies up small coins; the fee may be higher"

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CoinPanel(title: String, coins: List<SpendCoin>, strategy: Int, source: String, dispatch: (Action) -> Unit, offerAddFunds: Boolean = false, walletId: String? = null, walletBusy: Boolean = false) {
    Column(Modifier.padding(bottom = 8.dp)) {
        if (coins.isNotEmpty()) {
            if (title.isNotEmpty()) Text(title, Modifier.padding(horizontal = 16.dp, vertical = 8.dp), style = MaterialTheme.typography.titleSmall)
            Text(
                "Tap a coin to include or exclude it. The note spends exactly what is selected.",
                Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            FlowRow(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                FilterChip(strategy == 0, { dispatch(Action.PayFrom(PayFromAction.SetCoinStrategy(0))) }, { Text(COINS_FEWEST) }, leadingIcon = selectedCheck(strategy == 0), modifier = Modifier.testTag(Ids.SET_COIN_STRATEGY))
                FilterChip(strategy == 1, { dispatch(Action.PayFrom(PayFromAction.SetCoinStrategy(1))) }, { Text(COINS_SMALLEST) }, leadingIcon = selectedCheck(strategy == 1), modifier = Modifier.testTag(Ids.SET_COIN_STRATEGY))
            }
            val hint = when (strategy) { 0 -> COINS_FEWEST_HINT; 1 -> COINS_SMALLEST_HINT; else -> null }
            if (hint != null) Text(hint, Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        if (coins.isEmpty()) {
            // Add funds shows the notebook's own address, so only the notebook offers it (and not twice with the card above).
            // The top bar's refresh does not rescan an external wallet, so its button names the wallet.
            val notebook = source == "notebook"
            EmptyState("No coins here yet", if (notebook) "Funds sent to this notebook appear here." else "Funds sent to this wallet appear here.") {
                if (source == "spending") FilledTonalButton(
                    onClick = { dispatch(Action.PayFrom(PayFromAction.FundingRefresh)) },
                    modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.FUNDING_REFRESH),
                ) { Text("Refresh balances") }
                else if (walletId != null) FilledTonalButton(
                    onClick = { dispatch(Action.PayFrom(PayFromAction.RescanWallet(walletId))) }, enabled = !walletBusy,
                    modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.FUNDING_REFRESH_WALLET),
                ) { Text("Check this wallet again") }
                else if (notebook && offerAddFunds) FilledTonalButton(
                    onClick = { dispatch(Action.Compose(ComposeAction.AddFunds)) },
                    modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.COMPOSE_ADD_FUNDS),
                ) { Text("Add funds") }
            }
        }
        coins.forEachIndexed { i, c ->
            ListItem(
                leadingContent = { Checkbox(checked = c.selected, onCheckedChange = null) },
                headlineContent = { Text("${groupedSats(c.value)} sats") },
                supportingContent = {
                    Text(
                        (if (c.confirmed) "Confirmed" else "Unconfirmed") + (if (c.tag.isNotEmpty()) " · ${c.tag}" else "") + " · ${c.txidShort}",
                    )
                },
                modifier = Modifier.heightIn(min = 56.dp)
                    .toggleable(value = c.selected, role = Role.Checkbox, onValueChange = { dispatch(Action.PayFrom(PayFromAction.ToggleCoin(source, c.outpoint))) })
                    .testTag(Ids.payFromCoinRow(i)),
            )
        }
    }
}
