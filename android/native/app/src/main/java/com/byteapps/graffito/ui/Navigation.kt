package com.byteapps.graffito.ui

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.filled.AccountBox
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
import uniffi.graffito_shell.NotebooksAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SettingsAction
import uniffi.graffito_shell.UiAction

/**
 * The three top-level destinations. Each item sends the action the shell
 * already has for reaching it; which route is selected is read from the
 * shell's current route, never held here.
 *
 * Provisional until the UX review's Wallet landing exists in the shell:
 * Wallet reaches `Coins` through `Settings(OpenCoins)`.
 */
enum class Tab(val label: String, val icon: ImageVector, val tag: String, val action: Action, val routes: Set<Route>) {
    Notes("Notes", Icons.AutoMirrored.Filled.List, Ids.TAB_NOTES, Action.Ui(UiAction.OpenNotebooks), setOf(Route.NOTEBOOKS, Route.HOME)),
    Wallet("Wallet", Icons.Filled.AccountBox, Ids.TAB_WALLET, Action.Settings(SettingsAction.OpenCoins), setOf(Route.COINS, Route.ACTIVITY)),
    Settings("Settings", Icons.Filled.Settings, Ids.TAB_SETTINGS, Action.Notebooks(NotebooksAction.SettingsOpen), setOf(Route.SETTINGS));

    companion object {
        /** The tab a route is a top-level destination of; null for pushed and full-screen routes. */
        fun of(route: Route): Tab? = entries.firstOrNull { route in it.routes }
    }
}

@OptIn(ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun GraffitoNavigationBar(selected: Tab, dispatch: (Action) -> Unit) {
    ShortNavigationBar {
        for (t in Tab.entries) {
            ShortNavigationBarItem(
                selected = t == selected,
                onClick = { if (t != selected) dispatch(t.action) },
                icon = { Icon(t.icon, contentDescription = null) },
                label = { Text(t.label) },
                modifier = Modifier.testTag(t.tag),
            )
        }
    }
}
