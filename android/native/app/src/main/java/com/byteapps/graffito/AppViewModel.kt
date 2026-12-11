package com.byteapps.graffito

import androidx.lifecycle.ViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.graffito_ffi.Action
import uniffi.graffito_ffi.AppListener
import uniffi.graffito_ffi.DemoView
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_ffi.bridgeVersion

/**
 * Bridges the Rust-owned app to Compose. Rust calls [changed] from its own
 * thread; MutableStateFlow is thread-safe, so we pull a fresh snapshot there.
 */
class AppViewModel : ViewModel(), AppListener {
    private val app = GraffitoApp()
    private val _demo = MutableStateFlow(app.demo())
    val demo: StateFlow<DemoView> = _demo
    val version: String = bridgeVersion()

    init {
        app.subscribe(this)
    }

    override fun changed() {
        _demo.value = app.demo()
    }

    fun increment() = app.dispatch(Action.Increment)
    fun setText(text: String) = app.dispatch(Action.SetText(text))
}
