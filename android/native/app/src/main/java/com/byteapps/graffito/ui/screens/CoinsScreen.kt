package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Surface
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

/** The shell's coin status ("confirmed" / "unconfirmed") as a word. */
private fun coinStatus(status: String): String = if (status.equals("confirmed", ignoreCase = true)) "Confirmed" else "Waiting for a block"

/** A coin's source: the notebook it sits in, or "Change" for what an earlier payment sent back to the wallet. */
private fun coinSource(notebook: String): String = when {
    notebook.isEmpty() -> ""
    notebook == "change" -> "Change"
    else -> notebook
}

/**
 * The Wallet tab: every coin the wallet holds, with the wallet's other places (Transactions, External wallets, sending
 * everything out) as rows above it, and one pinned action, "Combine coins". The list is the point; a notebook's coins
 * and the spending wallet's are two segments when the spending wallet is on. The bar says why it is disabled (fewer
 * than two coins to combine, or a sync in progress) and carries the shell's last message, since a refusal
 * ("nothing to consolidate") lands in the status line.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun CoinsScreen(ui: UiView, view: CoinsView, cb: CoinsCallbacks) {
    val spendingSegment = ui.spendingCapable && ui.spendingEnabled
    val onSpending = spendingSegment && ui.coinsSegment == "spending"
    val count = if (onSpending) view.spendingCoinsList.size else ui.coins.size
    val (refreshing, startRefresh) = rememberRefreshing(ui.netBusy)
    val reason = when {
        ui.walletScanBusy -> "Syncing your coins. Combine is available when it finishes."
        ui.feesPending -> "Fee rates are loading. Combine is available when they arrive."
        count < 2 -> "Combining needs at least 2 coins."
        else -> ""
    }
    ScreenScaffold(
        Route.COINS, "Wallet", null,
        actions = {
            IconButton(onClick = { startRefresh(); cb.onRefresh() }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.REFRESH_COINS)) {
                Icon(Icons.Filled.Refresh, contentDescription = "Refresh coins")
            }
        },
        bottomBar = {
            Surface(tonalElevation = 3.dp, modifier = Modifier.fillMaxWidth().navigationBarsPadding()) {
                Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    StatusLine(ui.status)
                    if (reason.isNotEmpty()) {
                        Text(reason, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                    Button(
                        onClick = { if (onSpending) cb.onCombineSpending() else cb.onCombineWallet() },
                        enabled = reason.isEmpty(),
                        modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp)
                            .testTag(if (onSpending) Ids.SPENDING_CONSOLIDATE_OPEN else Ids.CONSOLIDATE_WALLET_OPEN),
                    ) { Text(if (onSpending) "Combine spending coins" else "Combine coins") }
                }
            }
        },
    ) { pad ->
        PullToRefreshBox(isRefreshing = refreshing, onRefresh = { startRefresh(); cb.onRefresh() }, modifier = Modifier.fillMaxSize().padding(pad)) {
            Column(
                Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                val summary = if (onSpending) ui.spendingBalanceLine else ui.coinsSummary
                if (summary.isNotEmpty()) {
                    Text(summary, Modifier.testTag(Ids.COINS_SUMMARY), style = MaterialTheme.typography.titleMedium)
                }
                Text(
                    if (ui.watchOnly) "Combining gathers your coins into one. You sign it on your other device."
                    else "Combining gathers your coins into one, for a small network fee.",
                    style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                if (spendingSegment) {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        FilterChip(!onSpending, { cb.onSegment("notebook") }, { Text("Notebooks") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SET_COINS_SEGMENT))
                        FilterChip(onSpending, { cb.onSegment("spending") }, { Text("Spending wallet") }, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.SET_COINS_SEGMENT))
                    }
                }
                OutlinedCard(Modifier.fillMaxWidth()) {
                    Column {
                        NavRow("Transactions", "Everything this wallet has sent and received", Ids.OPEN_ACTIVITY, cb.onTransactions)
                        HorizontalDivider()
                        NavRow("External wallets", "Pay for notes from a wallet that signs on another device", Ids.OPEN_FUNDING, cb.onExternalWallets)
                        HorizontalDivider()
                        NavRow("Send all funds out", "Sweep: move everything to an address you choose", Ids.SWEEP_OPEN, cb.onSendAllOut)
                        if (onSpending) {
                            HorizontalDivider()
                            NavRow("Scan for existing funds", "Look further back for coins this key already received", Ids.SPENDING_SCAN_DEEP, cb.onScanDeep)
                        }
                    }
                }
                if (count == 0) {
                    Text(
                        if (onSpending) "The spending wallet has no coins yet." else "No coins yet. Fund a notebook from the Notes tab; a note costs a small network fee.",
                        style = MaterialTheme.typography.bodyLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                } else {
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
private fun NavRow(title: String, caption: String, tag: String, onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(title) },
        supportingContent = { Text(caption) },
        trailingContent = { Icon(Icons.AutoMirrored.Filled.KeyboardArrowRight, contentDescription = null) },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.heightIn(min = 56.dp).clickable(onClick = onClick).testTag(tag),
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
