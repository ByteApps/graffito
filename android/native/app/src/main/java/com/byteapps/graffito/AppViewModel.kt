package com.byteapps.graffito

import android.util.Log
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.graffito_ffi.AppListener
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_ffi.testHooksEnabled
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.InfoView
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.TermsView
import uniffi.graffito_shell.UiView

/**
 * Owns the one Rust-owned [GraffitoApp] and publishes its views as value
 * types. Rust calls [changed] on its own worker thread (never with a lock
 * held); only the sections named are re-read. Reads and publishes happen
 * under one monitor so snapshots cannot land out of order.
 *
 * [fixture]: start on `GraffitoApp.newFixture(name)` instead of the real
 * state machine. Honoured only when the library was built with test hooks;
 * ignored (a normal app) otherwise.
 */
class AppViewModel(fixture: String?) : ViewModel(), AppListener {
    val app: GraffitoApp = createApp(fixture)

    private val _ui = MutableStateFlow(app.ui())
    private val _modals = MutableStateFlow(app.openModals())
    private val _info = MutableStateFlow(app.info())
    private val _terms = MutableStateFlow(app.terms())

    /** The shell's UI state; `screen` is the current route. */
    val ui: StateFlow<UiView> = _ui
    val openModals: StateFlow<List<Modal>> = _modals
    val info: StateFlow<InfoView> = _info
    val terms: StateFlow<TermsView> = _terms

    init {
        // Subscribe first, then re-pull, so a change between the initial
        // reads and the subscription is not lost.
        app.subscribe(this)
        pull(ViewSection.values().toSet())
    }

    @Synchronized
    override fun changed(sections: List<ViewSection>) = pull(sections.toSet())

    @Synchronized
    private fun pull(s: Set<ViewSection>) {
        if (ViewSection.UI in s) _ui.value = app.ui()
        // The shell derives the open modals from flags on the UI view and may
        // report only Ui, so a Ui change refreshes them too.
        if (ViewSection.UI in s || ViewSection.MODALS in s) _modals.value = app.openModals()
        if (ViewSection.INFO in s) _info.value = app.info()
        if (ViewSection.TERMS in s) _terms.value = app.terms()
    }

    /** Send a user action to the shell. Returns at once. */
    fun dispatch(action: Action) = app.dispatch(action)

    /** Fixture mode only (test hooks): replace the state with a named fixture. */
    @Synchronized
    fun loadFixture(name: String) {
        check(testHooksEnabled()) { "fixtures need a test-hooks build" }
        app.loadFixture(name)
        pull(ViewSection.values().toSet())
    }

    override fun onCleared() {
        app.close()
    }

    class Factory(private val fixture: String?) : ViewModelProvider.Factory {
        @Suppress("UNCHECKED_CAST")
        override fun <T : ViewModel> create(modelClass: Class<T>): T = AppViewModel(fixture) as T
    }

    private companion object {
        fun createApp(fixture: String?): GraffitoApp {
            if (fixture != null && testHooksEnabled()) {
                try {
                    return GraffitoApp.newFixture(fixture)
                } catch (e: Exception) {
                    Log.e("Graffito", "unknown fixture $fixture; starting normally", e)
                }
            }
            return GraffitoApp()
        }
    }
}
