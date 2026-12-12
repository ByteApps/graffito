package com.byteapps.graffito

import android.content.Intent
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import com.byteapps.graffito.ui.GraffitoRoot
import com.byteapps.graffito.ui.GraffitoTheme
import uniffi.graffito_ffi.testHooksEnabled

/** Intent extra naming a bridge fixture to start on; honoured only with test hooks. */
const val EXTRA_FIXTURE = "fixture"

class MainActivity : ComponentActivity() {
    internal val model: AppViewModel by viewModels { AppViewModel.Factory(requestedFixture(intent)) }

    override fun onCreate(savedInstanceState: Bundle?) {
        enableEdgeToEdge()
        super.onCreate(savedInstanceState)
        setContent {
            GraffitoTheme { GraffitoRoot(model) }
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        requestedFixture(intent)?.let { model.loadFixture(it) }
    }

    private fun requestedFixture(intent: Intent?): String? =
        if (testHooksEnabled()) intent?.getStringExtra(EXTRA_FIXTURE) else null
}
