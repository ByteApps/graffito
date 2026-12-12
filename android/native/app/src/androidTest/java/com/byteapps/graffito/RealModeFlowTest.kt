package com.byteapps.graffito

import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.test.platform.app.InstrumentationRegistry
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

    @Test
    fun f01CreateTwelveWordSeedBackUpAndQuiz() {
        val r = run("F01")
        assertTrue("passed ${r.passed}", r.passed >= 22)
        // Everything up to and including the quiz and the cb: identity line ran; only the
        // notebook-list assertions of a not-yet-built screen are outstanding.
        for ((i, st) in r.results) if (st is StepStatus.Unsupported) {
            assertTrue("step $i: ${st.why}", "notebooks" in st.why || "depends on an earlier unsupported" in st.why)
        }
    }

    @Test
    fun f02ImportMnemonicHexWifXprvAndDice() {
        val r = run("F02")
        assertTrue("passed ${r.passed}", r.passed >= 100)
        for ((i, st) in r.results) if (st is StepStatus.Unsupported) {
            assertTrue("step $i: ${st.why}", "notebooks" in st.why || "depends on an earlier unsupported" in st.why)
        }
    }
}
