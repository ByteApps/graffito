package com.byteapps.graffito

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import com.byteapps.graffito.ui.GraffitoRoot
import com.byteapps.graffito.ui.GraffitoTheme
import uniffi.graffito_ffi.testHooksEnabled

/** Intent extra naming a bridge fixture to start on; honoured only with test hooks. */
const val EXTRA_FIXTURE = "fixture"

/** Test hooks only: app data directory, network override and the `authenticate` answer of a real app. */
const val EXTRA_DATA_DIR = "data_dir"
const val EXTRA_NETWORK = "network"
const val EXTRA_AUTH = "auth_answer"

class MainActivity : ComponentActivity() {
    internal val model: AppViewModel by viewModels {
        AppViewModel.Factory(application, startOptions(intent))
    }

    // Registered in onCreate order, so a recreated activity re-attaches to the
    // same keys; the result completes the host's one pending request.
    private val openDocument = registerForActivityResult(ActivityResultContracts.OpenDocument()) { model.host.onOpenResult(it) }
    private val createDocument = registerForActivityResult(ActivityResultContracts.CreateDocument("application/octet-stream")) {
        model.host.onCreateResult(it)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        // Bound before the first frame, so secure content composed in it flags this window at once.
        model.host.secureWindow.bind(window)
        // Nothing in this app is a login or an address form that autofill could help with, and some fields hold
        // recovery words: the whole window is excluded from autofill, always (not only on secure routes).
        com.byteapps.graffito.ui.excludeFromAutofill(window.decorView)
        setContent {
            GraffitoTheme { GraffitoRoot(model) }
        }
    }

    override fun onStart() {
        super.onStart()
        model.host.attach(this, { types -> openDocument.launch(types) }, { name -> createDocument.launch(name) })
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        // The clipboard is readable again: a secret copy whose time ran out meanwhile is cleared now.
        if (hasFocus) model.host.onWindowFocused()
    }

    override fun onStop() {
        model.host.detach(this)
        super.onStop()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        if (!model.isReal) requestedFixture(intent)?.let { model.loadFixture(it) }
    }

    private fun requestedFixture(intent: Intent?): String? =
        if (testHooksEnabled()) intent?.getStringExtra(EXTRA_FIXTURE) else null

    private fun startOptions(intent: Intent?): StartOptions {
        if (!testHooksEnabled() || intent == null) return StartOptions()
        return StartOptions(
            fixture = intent.getStringExtra(EXTRA_FIXTURE),
            dataDir = intent.getStringExtra(EXTRA_DATA_DIR),
            network = intent.getStringExtra(EXTRA_NETWORK),
            authAnswer = if (intent.hasExtra(EXTRA_AUTH)) intent.getBooleanExtra(EXTRA_AUTH, false) else null,
        )
    }
}
