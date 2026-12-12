package com.byteapps.graffito

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.graffito_ffi.DemoAction
import uniffi.graffito_ffi.DemoListener
import uniffi.graffito_ffi.DemoView
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_ffi.bridgeVersion

/**
 * Bridges the Rust-owned app to Compose. Rust calls [changed] from its own
 * thread; MutableStateFlow is thread-safe, so we pull a fresh snapshot there.
 */
class AppViewModel : ViewModel(), DemoListener {
    private val app = GraffitoApp()
    private val _demo = MutableStateFlow(app.demo())
    val demo: StateFlow<DemoView> = _demo
    val version: String = bridgeVersion()

    init {
        app.subscribeDemo(this)
    }

    /** Pasted key material: memory only (survives rotation, never saved state). */
    var text by mutableStateOf("")
        private set

    // Read and publish together so snapshots cannot land out of order.
    @Synchronized
    override fun changed() {
        _demo.value = app.demo()
    }

    fun increment() = app.dispatchDemo(DemoAction.Increment)
    fun onTextChange(value: String) {
        text = value
        app.dispatchDemo(DemoAction.SetText(value))
    }
}
