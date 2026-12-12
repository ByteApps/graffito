package com.byteapps.graffito

import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test

/**
 * Wave 1 flows through the REAL shell (`GraffitoApp.newReal`) in the real
 * activity, driven by the flow specs through [ComposeFlowDriver]: F01 (create
 * 12 words, back up, quiz) and F02 (import mnemonic, hex, WIF, xprv, then the
 * dice door). Test hooks only: regtest, a private data dir, the notes store
 * never leaves the device, `authenticate` is a stub, and the key blob and
 * keystore alias the run creates are deleted afterwards ([RealEnv]).
 *
 * The steps after the notebook list (`notebooks.row.0.name`) belong to a
 * screen that is still a placeholder and are reported unsupported, not passed.
 */
class RealModeFlowTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()

    private fun spec(prefix: String): FlowSpec {
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val name = assets.list("flow-specs/flows").orEmpty().single { it.startsWith(prefix) }
        return FlowSpec.parse(assets.open("flow-specs/flows/$name").bufferedReader().use { it.readText() })
    }

    private fun run(prefix: String): FlowReport {
        val d = ComposeFlowDriver(rule)
        try {
            val r = Flows.run(spec(prefix), d)
            val unsupported = r.results.filter { it.second is StepStatus.Unsupported }
            TestEnv.record("flow $prefix passed=${r.passed} unsupported=${r.unsupported} todo=${r.todo} failedAt=${r.failedAt}")
            for ((i, st) in unsupported) TestEnv.record("flow $prefix step $i unsupported: ${(st as StepStatus.Unsupported).why.take(120)}")
            assertNull("first failure: ${r.firstFailure()}", r.failedAt)
            return r
        } finally {
            d.close()
        }
    }

    /**
     * Steps allowed to be unsupported, by flow and step index, each with the reason it must carry
     * (a prefix). Anything else unsupported, or any other count, fails the test.
     */
    private fun assertUnsupported(r: FlowReport, allowed: Map<Int, String>) {
        val got = r.results.filter { it.second is StepStatus.Unsupported }.associate { (i, st) -> i to (st as StepStatus.Unsupported).why }
        assertEquals("unsupported step indexes", allowed.keys, got.keys)
        for ((i, why) in got) assertTrue("step $i: $why", why.contains(allowed.getValue(i)))
        assertEquals("todo steps", 0, r.todo)
    }

    @Test
    fun f01CreateTwelveWordSeedBackUpAndQuiz() {
        val r = run("F01")
        // Everything up to and including the quiz and the cb: identity line ran; only the
        // notebook-list assertion of a screen that is still a placeholder (and the step that
        // follows it) did not.
        assertEquals("passed", 22, r.passed)
        assertUnsupported(r, mapOf(
            22 to "text of notebooks.row.0.name (screen not built yet)",
            23 to "depends on an earlier unsupported step (step 22",
        ))
    }

    @Test
    fun f02ImportMnemonicHexWifXprvAndDice() {
        val r = run("F02")
        // Step 38: the spec expects account-picker after an xprv import, the shell lands on notebooks
        // (graffito-shell import_key.rs): a known stale spec, it does not stop the later steps.
        // Step 104: the notebook-list text of a placeholder screen.
        assertEquals("passed", 103, r.passed)
        assertUnsupported(r, mapOf(
            38 to "known spec mismatch: flow spec expects account-picker after a seed import",
            104 to "text of notebooks.row.0.name (screen not built yet)",
        ))
    }
}
