package com.byteapps.graffito

import uniffi.graffito_ffi.GraffitoAppInterface
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.UiAction

/**
 * Tells the shell that the user left the app, which drops the decrypted key, and that they came back. Main thread
 * only, like the app's shutdown: a late "away" can then never land after a return, and never on a closed app.
 *
 * It also tells the shell, first thing at every return, whether the user can be asked for the screen lock: that can
 * change while the app is away. And it asks for a new look at the cloud backup, which can have changed too.
 *
 * [app] is the app there is now, null before it exists; [canAsk] is whether the phone has a screen lock now, null when
 * that is not known or not to be told, and then the shell keeps what it has; [log] takes one line per signal.
 */
internal class LeavingTheApp(
    private val app: () -> GraffitoAppInterface?,
    private val canAsk: () -> Boolean?,
    private val log: (String) -> Unit,
) {
    /** The activity stopped, and not for a configuration change; false until then. */
    private var away = false

    /** The app that has heard of this stop: the signal waits for the key store, so nobody is told twice. */
    private var told: GraffitoAppInterface? = null

    /** Test surface: how long the last signal held the main thread, about one read of the saved key. */
    @Volatile var lastMs = -1L
        private set

    /**
     * The activity has stopped, not for a configuration change: the shell drops the decrypted key before this
     * returns. It first makes sure that the saved one still opens, so this can take up to half a second.
     */
    fun enteredBackground() {
        away = true
        tell()
    }

    /** The activity is starting. Called on every start, also one with no stop before it: until it is, no tap can unlock. */
    fun enteredForeground() {
        val returns = away
        away = false
        told = null
        // In this order: the unlock that the return may start again goes by the new value.
        tellCanAsk()
        val app = app() ?: return // the one that is being started looks by itself
        app.enteredForeground()
        // Not after a rotation, which is no return. Without the backup in this build the shell does nothing with it.
        if (returns) app.dispatch(Action.Ui(UiAction.RefreshCloudBackup))
    }

    /** An app is ready: one that was being started when the user left, or that replaces a failed one, hears of it here. */
    fun appReady() {
        // The value it was started with is from before it was up, and a return meanwhile had no app to tell.
        tellCanAsk()
        if (away) tell()
    }

    private fun tellCanAsk() {
        val app = app() ?: return
        canAsk()?.let { app.dispatch(Action.Ui(UiAction.SetCanAskToUnlock(it))) }
    }

    private fun tell() {
        val app = app() ?: return // nothing to tell yet: appReady() does it
        if (app === told) return
        val t0 = System.nanoTime()
        app.enteredBackground()
        told = app
        lastMs = (System.nanoTime() - t0) / 1_000_000
        log("background signal took $lastMs ms")
    }
}
