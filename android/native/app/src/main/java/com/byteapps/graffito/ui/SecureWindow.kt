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
 * Both sources are gated by the app-wide "Block screenshots" setting
 * ([setBlocking], from `SettingsView.blockScreenshots`; with no saved choice on in a release build, off in a debug / test build): while
 * it is off the window is never flagged, whatever holds it. See [blocksCapture].
 *
 * All methods run on the main thread.
 */
class SecureWindow {
    private var window: Window? = null
    private var holders = 0
    private var shell = false
    private var blocking = false

    fun bind(w: Window?) { window = w; apply() }
    fun setShell(on: Boolean) { shell = on; apply() }
    fun enter() { holders++; apply() }
    fun exit() { holders = (holders - 1).coerceAtLeast(0); apply() }
    /** The "Block screenshots" setting. Off: nothing flags this window. */
    fun setBlocking(on: Boolean) { blocking = on; apply() }

    private fun apply() {
        val w = window ?: return
        if (blocksCapture(blocking, holders > 0 || shell)) w.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        else w.clearFlags(WindowManager.LayoutParams.FLAG_SECURE)
    }

    /** Whether this holder has a window to flag (an unbound one, used to capture secure screens in tests, flags nothing). */
    fun isBound(): Boolean = window != null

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

/**
 * THE capture decision: every FLAG_SECURE / SecureFlagPolicy.SecureOn in the app comes from here.
 * [blockScreenshots] is the app-wide "Block screenshots" setting (release default on, debug default off); [secret] says
 * whether the surface shows something that should be hidden from capture (the rules for which screens,
 * dialogs and sheets do are unchanged). Off means never, whatever the surface holds.
 */
fun blocksCapture(blockScreenshots: Boolean, secret: Boolean): Boolean = blockScreenshots && secret

/**
 * Dialogs (and any menu or sheet) are windows of their own: the activity's flag does not cover them, so
 * the ones shown over a secure screen (or holding secret input) carry the flag themselves.
 * [overSecureScreen] is true while the current route is secure; [windowsBound] is false only when
 * the content is rendered without a window to protect (tests that capture the screen in-process);
 * [blockScreenshots] is the app-wide setting, read once at the root (`GraffitoContent`).
 */
data class OverlaySecurity(
    val overSecureScreen: Boolean = false,
    val windowsBound: Boolean = true,
    val blockScreenshots: Boolean = false,
) {
    /**
     * The policy of an overlay window: SecureOn over a secure screen, or always when [always] (the overlay
     * itself holds a secret), and only while the setting is on and there is a window to protect.
     * Inherit otherwise. Every dialog, sheet and scanner window takes its policy from here.
     */
    fun policy(always: Boolean = false): androidx.compose.ui.window.SecureFlagPolicy =
        if (windowsBound && blocksCapture(blockScreenshots, always || overSecureScreen)) androidx.compose.ui.window.SecureFlagPolicy.SecureOn
        else androidx.compose.ui.window.SecureFlagPolicy.Inherit
}

val LocalOverlaySecurity = androidx.compose.runtime.staticCompositionLocalOf { OverlaySecurity() }

/**
 * The QR scanner's window: full screen, edge to edge, above every sheet and dialog (it opens from inside them, and
 * an activity-window scanner drew under them). Back dismisses it; a touch outside cannot, there is no outside.
 *
 * Gated by the app-wide "Block screenshots" setting like every other surface: while it is off the scanner window is
 * never flagged. While it is on, secure whenever the scan itself is ([scanSecure], `modals.scan_secure`: the
 * import-key route), and never left to [OverlaySecurity.windowsBound] for that case, so it is never weaker than the
 * activity window it replaces (which holds the flag for a secure scan). Otherwise secure over a secure screen, like
 * every other overlay; `Inherit` leaves the platform's default, the parent window's flag at creation.
 */
@Composable
fun scannerWindowProperties(scanSecure: Boolean): androidx.compose.ui.window.DialogProperties {
    val o = LocalOverlaySecurity.current
    val on = blocksCapture(o.blockScreenshots, scanSecure || (o.windowsBound && o.overSecureScreen))
    return androidx.compose.ui.window.DialogProperties(
        dismissOnBackPress = true,
        dismissOnClickOutside = false,
        securePolicy = if (on) androidx.compose.ui.window.SecureFlagPolicy.SecureOn else androidx.compose.ui.window.SecureFlagPolicy.Inherit,
        usePlatformDefaultWidth = false,
        decorFitsSystemWindows = false,
    )
}

/** A dialog's properties: secure over a secure screen, or always when [always] (the dialog itself holds a secret); see [OverlaySecurity.policy]. */
@Composable
fun secureDialogProperties(always: Boolean = false): androidx.compose.ui.window.DialogProperties =
    androidx.compose.ui.window.DialogProperties(securePolicy = LocalOverlaySecurity.current.policy(always))
