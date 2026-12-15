package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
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
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.PayFromAction
import uniffi.graffito_shell.PayFromView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SpendCoin
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

/** The shell sends a coin's value as bare digits ("35000"); show it with the locale's thousands separators. */
private fun groupedSats(value: String): String =
    value.toLongOrNull()?.let { java.text.NumberFormat.getIntegerInstance().format(it) } ?: value

/**
 * Choose the coins a note spends: a summary of what is required against what is selected, then each source
 * (notebook, spending wallet, external wallets) as a section that opens on its own. A coin tap includes or
 * excludes it; a header tap only shows or hides the section. The one insufficiency message sits under the summary.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun PayFromScreen(ui: UiView, view: PayFromView, dispatch: (Action) -> Unit, input: (ViewInput) -> Long, onBack: () -> Unit) {
    ScreenScaffold(
        Route.PAY_FROM, "Pay from", onBack, compact = true,
        actions = {
            IconButton(onClick = { dispatch(Action.PayFrom(PayFromAction.FundingRefresh)) }, modifier = Modifier.size(48.dp).testTag(Ids.FUNDING_REFRESH)) {
                Icon(Icons.Filled.Refresh, contentDescription = "Refresh balances")
            }
        },
    ) { pad ->
        Column(Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
            Card(
                Modifier.fillMaxWidth(),
                colors = if (ui.spendEnough) CardDefaults.outlinedCardColors() else CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
            ) {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (view.payfromRequiredLine.isNotEmpty()) LineRow("Required", view.payfromRequiredLine)
                    if (ui.payfromSelectedLine.isNotEmpty()) LineRow("Selected", ui.payfromSelectedLine)
                    if (!ui.spendEnough) {
                        Text(
                            "The selected coins do not cover the note and its fee. Select more coins, or add funds.",
                            style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onErrorContainer,
                        )
                    }
                }
            }
            Source("Notebook", view.fundingNotebookBalance, view.nbExpanded, "notebook", dispatch) {
                CoinPanel(view.nbPanelTitle, view.nbPanelCoins, view.coinStrategy, "notebook", dispatch)
            }
            if (ui.spendingCapable && ui.spendingEnabled) {
                Source("Spending wallet", view.spendingSummary, view.spExpanded, "spending", dispatch) {
                    CoinPanel(view.spPanelTitle, view.spPanelCoins, view.coinStrategy, "spending", dispatch)
                }
            }
            for (fw in ui.fundingWallets) {
                Source(fw.label, "watch-only", fw.expanded, "wallet:${fw.id}", dispatch) {
                    CoinPanel(fw.coinTitle, fw.coins, view.coinStrategy, "wallet:${fw.id}", dispatch)
                }
            }
            OutlinedButton(
                onClick = { input(ViewInput.FundingReturn(Route.PAY_FROM)); dispatch(Action.Ui(UiAction.OpenFunding)) },
                modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.OPEN_FUNDING),
            ) {
                Icon(Icons.Filled.Add, contentDescription = null, Modifier.size(18.dp))
                Text("External wallet…", Modifier.padding(start = 8.dp))
            }
            if (ui.mixedLinkageHint) {
                Text(
                    "This note spends coins from more than one wallet: their addresses become publicly linked on-chain.",
                    color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodyMedium,
                )
            }
            StatusLine(ui.status)
        }
    }
}

@Composable
private fun LineRow(label: String, value: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text(value, Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
    }
}

/** One source: a header that shows or hides its coins, never selects. */
@Composable
private fun Source(title: String, summary: String, expanded: Boolean, key: String, dispatch: (Action) -> Unit, content: @Composable () -> Unit) {
    Card(Modifier.fillMaxWidth(), colors = CardDefaults.outlinedCardColors()) {
        Column {
            ListItem(
                headlineContent = { Text(title) },
                supportingContent = summary.takeIf { it.isNotEmpty() }?.let { s -> { Text(s) } },
                trailingContent = { Icon(if (expanded) Icons.Filled.KeyboardArrowUp else Icons.Filled.KeyboardArrowDown, contentDescription = if (expanded) "Hide coins" else "Show coins") },
                modifier = Modifier.heightIn(min = 56.dp).clickable { dispatch(Action.PayFrom(PayFromAction.PayfromExpand(key))) }.testTag(Ids.PAYFROM_EXPAND),
            )
            if (expanded) {
                HorizontalDivider()
                content()
            }
        }
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CoinPanel(title: String, coins: List<SpendCoin>, strategy: Int, source: String, dispatch: (Action) -> Unit) {
    Column(Modifier.padding(bottom = 8.dp)) {
        if (title.isNotEmpty()) Text(title, Modifier.padding(horizontal = 16.dp, vertical = 8.dp), style = MaterialTheme.typography.titleSmall)
        Text(
            "Tap a coin to include or exclude it. The note spends exactly what is selected.",
            Modifier.padding(horizontal = 16.dp), style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        FlowRow(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            FilterChip(strategy == 0, { dispatch(Action.PayFrom(PayFromAction.SetCoinStrategy(0))) }, { Text("Fewest coins") }, modifier = Modifier.testTag(Ids.SET_COIN_STRATEGY))
            FilterChip(strategy == 1, { dispatch(Action.PayFrom(PayFromAction.SetCoinStrategy(1))) }, { Text("Use all coins") }, modifier = Modifier.testTag(Ids.SET_COIN_STRATEGY))
        }
        if (coins.isEmpty()) Text("No coins here yet.", Modifier.padding(16.dp), style = MaterialTheme.typography.bodyMedium)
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
