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

/** Test hooks only: app data directory, network override and, in an instrumented run only, the `authenticate` answer of a real app. */
const val EXTRA_DATA_DIR = "data_dir"
const val EXTRA_NETWORK = "network"
const val EXTRA_AUTH = "auth_answer"

/** Test hooks only: forces the "Block screenshots" setting (boolean); absent reads the user's setting. */
const val EXTRA_BLOCK_SCREENSHOTS = "block_screenshots"

/** Test hooks in an instrumented run only: whether the app says it can ask to unlock (boolean); absent asks the device. */
const val EXTRA_CAN_ASK_TO_UNLOCK = "can_ask_to_unlock"

/**
 * Set by the instrumented tests, which run in the app's process: true only in an instrumented run. The extras that
 * answer for the screen lock count only then, so a test-hooks build started from a shell still asks for it.
 */
internal object InstrumentedRun {
    @Volatile var active = false
}

class MainActivity : ComponentActivity() {
    /** Test surface: true once onCreate turned the Recents screenshot off (there is no getter for it). */
    internal var recentsScreenshotDisabled = false
        private set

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
        // The Recents thumbnail is always blank (Sal, 2026-12-18), independent of "Block screenshots". The call
        // exists on every supported version: minSdk is 34 (Sal, 2026-12-18), the API is 33.
        setRecentsScreenshotEnabled(false)
        recentsScreenshotDisabled = true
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
        // Also reads the screen lock again. After attach, so that work let go by the return finds an activity; a picker's result comes after onStart.
        model.enteredForeground()
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        // The clipboard is readable again: a secret copy whose time ran out meanwhile is cleared now.
        if (hasFocus) model.host.onWindowFocused()
    }

    override fun onStop() {
        // Rotation, a theme or a font change starts a new activity at once and is not leaving the app.
        if (!isChangingConfigurations) model.enteredBackground()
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
        val instrumented = InstrumentedRun.active
        return StartOptions(
            fixture = intent.getStringExtra(EXTRA_FIXTURE),
            dataDir = intent.getStringExtra(EXTRA_DATA_DIR),
            network = intent.getStringExtra(EXTRA_NETWORK),
            authAnswer = if (instrumented && intent.hasExtra(EXTRA_AUTH)) intent.getBooleanExtra(EXTRA_AUTH, false) else null,
            blockScreenshots = if (intent.hasExtra(EXTRA_BLOCK_SCREENSHOTS)) intent.getBooleanExtra(EXTRA_BLOCK_SCREENSHOTS, false) else null,
            canAskToUnlock = if (instrumented && intent.hasExtra(EXTRA_CAN_ASK_TO_UNLOCK)) intent.getBooleanExtra(EXTRA_CAN_ASK_TO_UNLOCK, false) else null,
        )
    }
}
