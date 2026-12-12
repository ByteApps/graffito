package com.byteapps.graffito

import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test

/**
 * F14, the 28-screen tour (graffito-shell/flows/F14-*.json), driven through
 * the REAL activity: each step loads the named fixture in the app's own view
 * model, waits for the `screen.<route>` root of the rendered UI, checks the
 * shell's route and takes a whole-display screenshot. `info` and `terms` are
 * real screens, the other 26 are the generic placeholder.
 */
class NativeFlowTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()

    private fun f14(): FlowSpec {
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val name = assets.list("flow-specs/flows").orEmpty().single { it.startsWith("F14") }
        return FlowSpec.parse(assets.open("flow-specs/flows/$name").bufferedReader().use { it.readText() })
    }

    @Test
    fun tourOfAllScreensThroughTheRealActivity() {
        val d = ComposeFlowDriver(rule)
        try {
            val r = Flows.run(f14(), d)
            assertNull("first failure: ${r.firstFailure()}", r.failedAt)
            assertEquals(112, r.passed)
            assertEquals(0, r.unsupported + r.todo)
            assertEquals(28, d.screenshots.size)
        } finally {
            d.close()
        }
    }
}
