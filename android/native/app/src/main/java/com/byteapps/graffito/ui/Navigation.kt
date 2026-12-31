package com.byteapps.graffito.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.ShortNavigationBar
import androidx.compose.material3.ShortNavigationBarItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import com.byteapps.graffito.Ids
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.ShellTab
import uniffi.graffito_shell.UiAction

/**
 * The three top-level destinations. Each item sends `Ui(SelectTab(..))`;
 * which route is selected is read from the shell's current route, never held
 * here.
 */
enum class Tab(val label: String, val icon: ImageVector, val tag: String, val action: Action, val routes: Set<Route>) {
    Notes("Notes", Icons.AutoMirrored.Filled.List, Ids.TAB_NOTES, Action.Ui(UiAction.SelectTab(ShellTab.NOTES)), setOf(Route.NOTEBOOKS, Route.HOME, Route.NBK_LIST)),
    Wallet("Wallet", WalletIcon, Ids.TAB_WALLET, Action.Ui(UiAction.SelectTab(ShellTab.WALLET)), setOf(Route.COINS, Route.ACTIVITY)),
    Settings("Settings", Icons.Filled.Settings, Ids.TAB_SETTINGS, Action.Ui(UiAction.SelectTab(ShellTab.SETTINGS)), setOf(Route.SETTINGS));

    /** [label], but "Bitcoin" on the second tab while the shell offers the new notebooks (`NbkListView.offered`). */
    fun label(newNotebooks: Boolean): String = if (this == Wallet && newNotebooks) "Bitcoin" else label

    companion object {
        /** The tab a route is a top-level destination of; null for pushed and full-screen routes. */
        fun of(route: Route): Tab? = entries.firstOrNull { route in it.routes }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun GraffitoNavigationBar(selected: Tab, newNotebooks: Boolean, dispatch: (Action) -> Unit) {
    ShortNavigationBar {
        for (t in Tab.entries) {
            ShortNavigationBarItem(
                selected = t == selected,
                onClick = { if (t != selected) dispatch(t.action) },
                icon = { Icon(t.icon, contentDescription = null) },
                label = { Text(t.label(newNotebooks)) },
                modifier = Modifier.testTag(t.tag),
            )
        }
    }
}
