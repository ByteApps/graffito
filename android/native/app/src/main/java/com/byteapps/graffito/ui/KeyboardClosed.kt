package com.byteapps.graffito.ui

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged

/** [front]: the app's window has the focus. [up]: the keyboard takes some height, whatever height. */
internal data class KeyboardSeen(val front: Boolean, val up: Boolean)

/** How long the keyboard has to stay up, or away, before it counts. */
private const val KEYBOARD_SETTLE_MS = 300L

/**
 * Calls [onClosed] once each time the keyboard closes in front of the user. The system also closes it when the app goes
 * to the background, a little before or after the window loses the focus, or only at the return: so a closing counts when
 * the window still has the focus after [settle], and a keyboard counts as up when it stayed up for [settle].
 */
internal suspend fun Flow<KeyboardSeen>.eachClosing(settle: suspend () -> Unit, onClosed: () -> Unit) {
    var wasUp = false
    distinctUntilChanged().collectLatest { now ->
        when {
            !now.front -> wasUp = false
            now.up -> { settle(); wasUp = true }
            wasUp -> { settle(); wasUp = false; onClosed() }
        }
    }
}

/** [onClosed] each time the user closes the keyboard; see [eachClosing]. */
@Composable
fun OnKeyboardClosed(onClosed: () -> Unit) {
    val ime = WindowInsets.ime
    val density = LocalDensity.current
    val window = LocalWindowInfo.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val closed by rememberUpdatedState(onClosed)
    LaunchedEffect(ime, density, window, lifecycle) {
        snapshotFlow { KeyboardSeen(window.isWindowFocused, ime.getBottom(density) > 0) }
            .eachClosing({ delay(KEYBOARD_SETTLE_MS) }) { if (lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) closed() }
    }
}
