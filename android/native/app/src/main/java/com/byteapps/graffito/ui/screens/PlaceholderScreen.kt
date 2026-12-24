package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.ListItem
import androidx.compose.ui.platform.testTag
import com.byteapps.graffito.Ids
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.Route

/** `ENTROPY_SOURCE` to `Entropy source`. */
fun routeTitle(route: Route): String =
    route.name.lowercase().replace('_', ' ').replaceFirstChar { it.uppercase() }

/**
 * The one stand-in for every screen that is not built yet: the route name
 * and the `screen.<route>` tag, so the 28-screen tour works from day one.
 * It renders nothing from the views.
 */
@Composable
fun PlaceholderScreen(route: Route, onBack: (() -> Unit)?, onTransactions: (() -> Unit)? = null) {
    val title = routeTitle(route)
    ScreenScaffold(route, title, onBack) { pad ->
        Column(Modifier.fillMaxSize().padding(pad)) {
            if (onTransactions != null) {
                ListItem(
                    headlineContent = { Text("Transactions") },
                    supportingContent = { Text("Every transaction this wallet has seen") },
                    modifier = Modifier.heightIn(min = 56.dp).clickable(onClick = onTransactions).testTag(Ids.OPEN_ACTIVITY),
                )
                HorizontalDivider()
            }
            Box(Modifier.fillMaxSize().padding(horizontal = screenMargin(), vertical = 24.dp), contentAlignment = Alignment.Center) {
                Text(
                    "$title\nnot built yet",
                    style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}
