package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.CoinItem
import uniffi.graffito_shell.CoinsView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SpendingCoinItem
import uniffi.graffito_shell.UiView

/** What the Wallet tab asks of its host; one shell action each. */
class CoinsCallbacks(
    val onSegment: (String) -> Unit,
    val onCombineWallet: () -> Unit,
    val onCombineSpending: () -> Unit,
    val onScanDeep: () -> Unit,
    val onSendAllOut: () -> Unit,
    val onTransactions: () -> Unit,
    val onExternalWallets: () -> Unit,
    val onRefresh: () -> Unit,
)

/** A bare-digit or already grouped amount ("120000", "120,000") as "120,000 sats". */
fun satsText(value: String): String {
    val digits = value.filter { it.isDigit() }
    val grouped = digits.toLongOrNull()?.let { java.text.NumberFormat.getIntegerInstance(java.util.Locale.US).format(it) } ?: value
    return "$grouped sats"
}

/**
 * The shell's coin summary as a total and what holds it: "5 coins · 287,390 sats across 3 notebooks" (or "… sats · 3
 * notebooks") is "287,390 sats" over "5 coins across 3 notebooks"; the spending wallet's "91,500 sats · 3 coins" is
 * "91,500 sats" over "3 coins". Change coins are in no notebook, so "0 notebooks" is left out. Null for any other line, which is then shown as it is.
 */
fun walletTotal(summary: String): Pair<String, String>? {
    Regex("^(\\d+ coins?) · ([\\d,]+ sats)(?: across | · )(\\d+ notebooks?)$").find(summary)?.let {
        val (coins, total, notebooks) = it.destructured
        return total to if (notebooks.startsWith("0 ")) coins else "$coins across $notebooks"
    }
    return Regex("^([\\d,]+ sats) · (\\d+ coins?)$").find(summary)?.let { it.groupValues[1] to it.groupValues[2] }
}

/** The shell's coin status ("confirmed" / "unconfirmed") as a word. */
private fun coinStatus(status: String): String = if (status.equals("confirmed", ignoreCase = true)) "Confirmed" else "Waiting for a block"

/** A coin's source: the notebook it sits in, or "Change" for what an earlier payment sent back to the wallet. */
private fun coinSource(notebook: String): String = when {
    notebook.isEmpty() -> ""
    notebook == "change" -> "Change"
    else -> notebook
}

/**
 * The Wallet tab: the balance, the wallet's places and actions (Transactions, External wallets, combining coins, sending
 * everything out) as rows, then every coin the wallet holds. A notebook's coins and the spending wallet's are two
 * segments when the spending wallet is on. The "Combine coins" row says why it is off (fewer than two coins, or a sync
 * in progress), and "Send all funds out" is off when there is no coin and no spending wallet to look in; the shell's last message, where a refusal ("nothing to consolidate") lands, sits above the rows.
 * With no coins it says none were found and to refresh, never "0 sats": the view does not say whether a sync
 * has ever worked; while a sync runs it says it is syncing instead.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun CoinsScreen(ui: UiView, view: CoinsView, cb: CoinsCallbacks) {
    val spendingSegment = ui.spendingCapable && ui.spendingEnabled
    val onSpending = spendingSegment && ui.coinsSegment == "spending"
    val count = if (onSpending) view.spendingCoinsList.size else ui.coins.size
    val (refreshing, startRefresh) = rememberRefreshing(ui.netBusy)
    val canCombine = !ui.walletScanBusy && !ui.feesPending && count >= 2
    val reason = when {
        ui.walletScanBusy -> "Syncing your coins. Combine is available when it finishes."
        count < 2 -> "Combining needs at least 2 coins."
        ui.feesPending -> "Fee rates are loading. Combine is available when they arrive."
        else -> ""
    }
    // A spending wallet not scanned yet may hold coins, so it does not count as empty.
    val spendingUnknown = spendingSegment && ui.spendingBalanceLine.startsWith("not scanned")
    // With a spending wallet the row stays on: opening it scans that wallet again, and coins may have arrived since.
    val nothingToSend = !ui.walletScanBusy && !spendingSegment && ui.coins.isEmpty()
    ScreenScaffold(
        Route.COINS, "Wallet", null,
        actions = {
            IconButton(onClick = { startRefresh(); cb.onRefresh() }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.REFRESH_COINS)) {
                Icon(Icons.Filled.Refresh, contentDescription = "Refresh coins")
            }
        },
    ) { pad ->
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = { startRefresh(); cb.onRefresh() }, modifier = Modifier.fillMaxSize().padding(pad)) {
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = screenMargin(), vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                if (count == 0 && ui.walletScanBusy) {
                    Text("Syncing your coins…", style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                val summary = if (onSpending) ui.spendingBalanceLine else ui.coinsSummary
                val empty = count == 0 && !ui.walletScanBusy && !(onSpending && spendingUnknown)
                val total = when {
                    empty && onSpending -> "No coins in the spending wallet" to "Refresh to check again."
                    // With a spending wallet the headline names the notebooks: the money may be one segment away.
                    empty -> (if (spendingSegment) "No coins in your notebooks" else "No coins found") to
                        (if (spendingSegment && view.spendingCoinsList.isNotEmpty()) "The spending wallet has coins: choose it below." else "Refresh to check again, or fund a notebook from the Notes tab.")
                    count == 0 && ui.walletScanBusy -> null
                    else -> walletTotal(summary)
                }
                if (total != null) {
                    Column {
                        Text(total.first, Modifier.testTag(Ids.COINS_SUMMARY), style = MaterialTheme.typography.headlineSmall)
                        if (total.second.isNotEmpty()) Text(total.second, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                } else if (summary.isNotEmpty() && !(count == 0 && ui.walletScanBusy)) {
                    Text(summary, Modifier.testTag(Ids.COINS_SUMMARY), style = MaterialTheme.typography.titleMedium)
                }
                StatusLine(ui.status)
                if (spendingSegment) {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(!onSpending, { cb.onSegment("notebook") }, { Text("Notebooks") }, leadingIcon = selectedCheck(!onSpending), modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SET_COINS_SEGMENT))
                        FilterChip(onSpending, { cb.onSegment("spending") }, { Text("Spending wallet") }, leadingIcon = selectedCheck(onSpending), modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SET_COINS_SEGMENT))
                    }
                }
                OutlinedCard(Modifier.fillMaxWidth()) {
                    Column {
                        NavRow("Transactions", "Everything this wallet has sent and received", Ids.OPEN_ACTIVITY, cb.onTransactions)
                        HorizontalDivider()
                        NavRow("External wallets", "Pay for notes from a wallet that signs on another device", Ids.OPEN_FUNDING, cb.onExternalWallets)
                        HorizontalDivider()
                        NavRow(
                            if (onSpending) "Combine spending coins" else "Combine coins", "Consolidate",
                            if (onSpending) Ids.SPENDING_CONSOLIDATE_OPEN else Ids.CONSOLIDATE_WALLET_OPEN,
                            if (onSpending) cb.onCombineSpending else cb.onCombineWallet,
                            enabled = canCombine, reason = reason,
                        )
                        HorizontalDivider()
                        NavRow(
                            "Send all funds out", "Sweep", Ids.SWEEP_OPEN, cb.onSendAllOut,
                            enabled = !nothingToSend, reason = if (nothingToSend) "No coins found to send." else "",
                        )
                        if (onSpending) {
                            HorizontalDivider()
                            NavRow("Scan for existing funds", "Look further back for coins this key already received", Ids.SPENDING_SCAN_DEEP, cb.onScanDeep)
                        }
                    }
                }
                if (count > 0) {
                    OutlinedCard(Modifier.fillMaxWidth()) {
                        Column {
                            if (onSpending) view.spendingCoinsList.forEachIndexed { i, c -> SpendingCoinRow(i, c); if (i < count - 1) HorizontalDivider() }
                            else ui.coins.forEachIndexed { i, c -> CoinRow(i, c); if (i < count - 1) HorizontalDivider() }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun NavRow(title: String, caption: String, tag: String, onClick: () -> Unit, enabled: Boolean = true, reason: String = "") {
    val defaults = ListItemDefaults.colors()
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = {
            Column {
                Text(caption)
                if (reason.isNotEmpty()) Text(reason)
            }
        },
        trailingContent = if (enabled) ({ Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null) }) else null,
        colors = ListItemDefaults.colors(containerColor = Color.Transparent, contentColor = if (enabled) defaults.contentColor else defaults.disabledContentColor),
        modifier = Modifier.heightIn(min = 56.dp).clickable(enabled = enabled, onClick = onClick).testTag(tag),
    )
}

@Composable
private fun CoinRow(index: Int, c: CoinItem) {
    ListItem(
        headlineContent = { Text(satsText(c.value)) },
        supportingContent = {
            Column {
                Text(listOf(coinStatus(c.status), coinSource(c.notebook)).filter { it.isNotEmpty() }.joinToString(" · "))
                MonoText(c.outpoint, middle = true, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.heightIn(min = 56.dp).testTag(Ids.coinsRow(index)),
    )
}

@Composable
private fun SpendingCoinRow(index: Int, c: SpendingCoinItem) {
    ListItem(
        headlineContent = { Text(satsText(c.value)) },
        supportingContent = {
            Column {
                Text(coinStatus(c.status))
                MonoText(c.address, middle = true, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.heightIn(min = 56.dp).testTag(Ids.coinsRow(index)),
    )
}
