package com.byteapps.graffito.ui.screens.nbk

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.referentialEqualityPolicy
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.byteapps.graffito.ui.HoldSecure
import com.byteapps.graffito.ui.LocalOverlaySecurity
import com.byteapps.graffito.ui.SecureWindow
import uniffi.graffito_shell.Action

/** What a page that is [leaving][NbkPage] does with its taps. */
internal val NOTHING_SENT: (Action) -> Unit = {}

/**
 * A page of the new notebooks that can show a private text. While what is drawn [isPrivate], the page and every dialog over
 * it are kept out of screenshots.
 *
 * [leaving]: the page is animating away. The shell has taken the private texts out of [live] by then, so the page draws what
 * it last showed ([rememberDrawn]). If it was kept out of screenshots, it stays so until it is gone, also when the text goes
 * first: the window would be open again before the frame without the text is on the screen.
 */
@Composable
internal fun <T : Any> NbkPage(
    live: T,
    leaving: Boolean,
    secureWindow: SecureWindow,
    mayStillShow: (T) -> Boolean,
    isPrivate: (T) -> Boolean,
    page: @Composable (T) -> Unit,
) {
    val drawn = rememberDrawn(live, leaving, mayStillShow)
    // By what is drawn, not by what the shell has now.
    val private = isPrivate(drawn)
    // No state, so a write draws nothing again. Right only because all that matters here comes in as a parameter.
    val held = remember { booleanArrayOf(false) }
    val hold = private || (leaving && held[0])
    SideEffect { held[0] = hold }
    if (hold) HoldSecure(secureWindow)
    val security = LocalOverlaySecurity.current
    CompositionLocalProvider(LocalOverlaySecurity provides security.copy(overSecureScreen = security.overSecureScreen || hold)) {
        // One call for both, so that a page that comes back is the same page.
        page(drawn)
    }
}

/**
 * What the page draws: [live], and while it is [leaving] the view it drew last, as long as [mayStillShow] allows it and
 * the app is in front. That view is only in this composition. Once it is dropped it does not come back.
 */
@Composable
private fun <T : Any> rememberDrawn(live: T, leaving: Boolean, mayStillShow: (T) -> Boolean): T {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    var last by remember { mutableStateOf<T?>(null, referentialEqualityPolicy()) }
    var inFront by remember(lifecycle) { mutableStateOf(lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) }
    // Not left to the views: the shell hears of it only when the activity stops, and from then on nothing is composed.
    DisposableEffect(lifecycle) {
        val observer = LifecycleEventObserver { _, event ->
            when (event) {
                Lifecycle.Event.ON_RESUME -> inFront = true
                Lifecycle.Event.ON_PAUSE -> { inFront = false; last = null }
                else -> Unit
            }
        }
        lifecycle.addObserver(observer)
        onDispose { lifecycle.removeObserver(observer); last = null }
    }
    val kept = if (leaving && inFront) last?.takeIf(mayStillShow) else null
    SideEffect { last = if (leaving) kept else live.takeIf { inFront } }
    return kept ?: live
}
