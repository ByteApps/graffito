package com.byteapps.graffito.ui

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Scaffold
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.byteapps.graffito.AppViewModel
import com.byteapps.graffito.ui.screens.InfoScreen
import com.byteapps.graffito.ui.screens.PlaceholderScreen
import com.byteapps.graffito.ui.screens.TermsScreen
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.InfoView
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.TermsAction
import uniffi.graffito_shell.TermsView
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction

/**
 * The shell owns navigation: this renders `ui.screen` and sends actions back.
 * There is no back stack here. System and predictive back become the shell's
 * `NavBack`; what that does (close an overlay, go up a level, refuse at a
 * root) is the shell's `back_step`.
 */
@Composable
fun GraffitoRoot(model: AppViewModel) {
    val ui by model.ui.collectAsStateWithLifecycle()
    val modals by model.openModals.collectAsStateWithLifecycle()
    val info by model.info.collectAsStateWithLifecycle()
    val terms by model.terms.collectAsStateWithLifecycle()
    GraffitoContent(ui, modals, info, terms, model::dispatch)
}

/**
 * The stateless body of [GraffitoRoot]: value-type views in, actions out.
 * Tests and previews can drive it with hand-made views and a recording
 * `dispatch`.
 */
@Composable
fun GraffitoContent(
    ui: UiView,
    modals: List<Modal>,
    info: InfoView,
    terms: TermsView,
    dispatch: (Action) -> Unit,
) {
    val route = ui.screen

    // Roots the shell refuses back on (notebook list, onboarding, the
    // first-run terms gate): leave back to the system (exit the app) unless
    // an overlay is open, which back closes.
    val shellHandlesBack = modals.isNotEmpty() || !(
        route == Route.NOTEBOOKS || route == Route.ONBOARDING ||
            (route == Route.TERMS && ui.termsAcceptMode)
        )
    BackHandler(enabled = shellHandlesBack) { dispatch(Action.Ui(UiAction.NavBack)) }

    val tab = Tab.of(route)
    Scaffold(
        modifier = Modifier.semantics { testTagsAsResourceId = true },
        contentWindowInsets = WindowInsets(0),
        bottomBar = { if (tab != null) GraffitoNavigationBar(tab) { dispatch(it) } },
    ) { inner ->
        AnimatedContent(
            targetState = route,
            modifier = Modifier.padding(inner).consumeWindowInsets(inner),
            transitionSpec = { fadeIn() togetherWith fadeOut() },
            label = "route",
        ) { r ->
            val back = { dispatch(Action.Ui(UiAction.NavBack)) }
            when (r) {
                Route.INFO -> InfoScreen(info, onBack = back)
                Route.TERMS -> {
                    TermsScreen(
                        terms,
                        acceptMode = ui.termsAcceptMode,
                        onAccept = { dispatch(Action.Terms(TermsAction.ACCEPT_TERMS)) },
                        onBack = back,
                    )
                }
                else -> PlaceholderScreen(r, onBack = if (tab == null) back else null)
            }
        }
    }
}
