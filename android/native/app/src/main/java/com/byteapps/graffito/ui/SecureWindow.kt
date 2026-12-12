package com.byteapps.graffito.ui

import android.view.Window
import android.view.WindowManager
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect

/**
 * The one place that decides whether the window carries FLAG_SECURE. Two
 * independent sources keep it on:
 *  - the UI: [HoldSecure] is composed while secure content (the recovery
 *    words, private keys) is in the composition, which includes the outgoing
 *    screen for the whole exit transition. The flag is set from the
 *    composition's apply phase, on the main thread, before that frame draws.
 *  - the shell: `PlatformHost.set_secure_screen`, which arrives after a
 *    round trip through the shell thread.
 * The flag is cleared only when both are off, so the shell's "off" cannot
 * strip the window while the old secure content is still fading out.
 *
 * All methods run on the main thread.
 */
class SecureWindow {
    private var window: Window? = null
    private var holders = 0
    private var shell = false

    fun bind(w: Window?) { window = w; apply() }
    fun setShell(on: Boolean) { shell = on; apply() }
    fun enter() { holders++; apply() }
    fun exit() { holders = (holders - 1).coerceAtLeast(0); apply() }

    private fun apply() {
        val w = window ?: return
        if (holders > 0 || shell) w.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        else w.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }

    /** Whether the bound window carries FLAG_SECURE right now. */
    fun isSecure(): Boolean = (window?.attributes?.flags ?: 0) and WindowManager.LayoutParams.FLAG_SECURE != 0
}

/** Keeps [secure]'s window flagged for as long as this is in the composition. */
@Composable
fun HoldSecure(secure: SecureWindow) {
    DisposableEffect(secure) {
        secure.enter()
        onDispose { secure.exit() }
    }
}
