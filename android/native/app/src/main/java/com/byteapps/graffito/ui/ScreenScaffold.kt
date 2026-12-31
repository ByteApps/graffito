package com.byteapps.graffito.ui

import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.material3.TopAppBar
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExperimentalMaterial3ExpressiveApi
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeFlexibleTopAppBar
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Text
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import uniffi.graffito_shell.Route

/**
 * Snackbars a screen shows above its own floating action button (the publish message). The root
 * provides the state; a screen's scaffold hosts it so the FAB moves up instead of being covered.
 */
val LocalScreenSnackbars = androidx.compose.runtime.staticCompositionLocalOf<androidx.compose.material3.SnackbarHostState?> { null }

/**
 * One screen: a large flexible top app bar that collapses on scroll, an
 * optional back control (`ui.nav-back`), and the `screen.<route>` root tag.
 * Window insets: the bar takes the status bar; the root has consumed the
 * navigation bar's.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalMaterial3ExpressiveApi::class)
@Composable
fun ScreenScaffold(
    route: Route,
    title: String,
    onBack: (() -> Unit)?,
    actions: @Composable RowScope.() -> Unit = {},
    floatingActionButton: @Composable () -> Unit = {},
    /** A small, pinned bar (a detail screen) instead of the large collapsing one. */
    compact: Boolean = false,
    /** A bar pinned at the bottom, outside the scrolling content (the content is padded above it). */
    bottomBar: @Composable () -> Unit = {},
    /** False greys the top-bar back button (a publish in progress cannot be left). */
    backEnabled: Boolean = true,
    /** Whether the title of the [compact] bar is cut off: a screen with a name of the user's there shows it whole in its content. */
    onTitleCut: ((Boolean) -> Unit)? = null,
    content: @Composable (PaddingValues) -> Unit,
) {
    val scroll = if (compact) TopAppBarDefaults.pinnedScrollBehavior() else TopAppBarDefaults.exitUntilCollapsedScrollBehavior()
    val nav: @Composable () -> Unit = {
        if (onBack != null) {
            IconButton(
                onClick = onBack,
                enabled = backEnabled,
                modifier = Modifier.sizeIn(minWidth = 48.dp, minHeight = 48.dp).testTag(Ids.NAV_BACK),
            ) { Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Back") }
        }
    }
    Scaffold(
        modifier = Modifier.testTag(Ids.screen(route)).nestedScroll(scroll.nestedScrollConnection),
        topBar = {
            if (compact) {
                TopAppBar(title = { Text(
            title, maxLines = 1, overflow = if (onTitleCut == null) TextOverflow.Clip else TextOverflow.Ellipsis,
            onTextLayout = { layout -> onTitleCut?.invoke(layout.isLineEllipsized(0)) },
        ) }, navigationIcon = nav, actions = actions, scrollBehavior = scroll)
            } else {
                LargeFlexibleTopAppBar(title = { Text(title) }, navigationIcon = nav, actions = actions, scrollBehavior = scroll)
            }
        },
        bottomBar = bottomBar,
        floatingActionButton = floatingActionButton,
        snackbarHost = { LocalScreenSnackbars.current?.let { host -> androidx.compose.material3.SnackbarHost(host) { data -> androidx.compose.material3.Snackbar(data, Modifier.testTag(Ids.PUBLISHED_NOTICE)) } } },
        content = content,
    )
}
