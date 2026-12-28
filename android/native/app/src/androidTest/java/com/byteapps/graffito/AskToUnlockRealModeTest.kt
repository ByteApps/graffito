package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.AndroidPlatformHost.AuthWords
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route
import java.io.File

/**
 * "Ask to unlock" on the real shell. The answers come from the auth stub, so no prompt is ever shown, with or without a
 * screen lock on the device; that a real prompt opens is [AuthPromptTest]'s. Except where a test says otherwise the
 * app is told that it can ask, as on a phone with a screen lock. Same guards as the other real-mode tests ([RealEnv]).
 */
class AskToUnlockRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: File? = null

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
    }

    @After fun stop() {
        scenario?.close()
        RealEnv.endRun()
        dataDir?.let { RealEnv.deleteTree(it) }
    }

    private fun launch(canAsk: Boolean? = true, auth: Boolean = true) {
        scenario?.close()
        val intent = TestEnv.realIntent(dataDir!!.absolutePath, auth = auth, canAskToUnlock = canAsk)
        scenario = ActivityScenario.launch<MainActivity>(intent).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
        rule.waitUntil(WAIT_MS) { model.ready.value }
    }

    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == r && count(Ids.screen(r)) == 1 }
        rule.waitForIdle()
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun tap(tag: String) {
        val n = rule.onNodeWithTag(tag)
        try { n.performScrollTo() } catch (e: AssertionError) { /* a fixed part of the screen */ }
        n.settledClick(rule)
    }

    private fun importKey() {
        waitRoute(Route.ONBOARDING)
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.ABANDON)
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
    }

    private fun openSettings() {
        tap(Ids.TAB_SETTINGS)
        waitRoute(Route.SETTINGS)
    }

    private fun waitLine(from: Int, line: String) = rule.waitUntil(WAIT_MS) { RealEnv.cbLines().drop(from).contains(line) }

    /** Forced to yes, since the device's own answer is no on an emulator without a screen lock, which is also what a forgotten argument says. */
    @Test fun whatTheAppCanAskReachesTheShellAndIsOnByDefault() {
        launch(canAsk = true)
        assertTrue("on by default where the app can ask", model.app.settings().askToUnlock)
        assertTrue(model.canAskToUnlock.value)
        launch(canAsk = false)
        assertFalse("off where it cannot", model.app.settings().askToUnlock)
        assertFalse(model.canAskToUnlock.value)
    }

    /** No test value: the device's screen lock decides. Nothing is saved, so nothing is asked. */
    @Test fun withoutATestValueTheScreenLockDecides() {
        launch(canAsk = null)
        TestEnv.record("ask to unlock: device secure=${AuthPromptTest.deviceSecure()}")
        assertEquals(AuthPromptTest.deviceSecure(), model.canAskToUnlock.value)
        assertEquals(AuthPromptTest.deviceSecure(), model.app.settings().askToUnlock)
    }

    /** The same extras in a test-hooks build that no test started: they answer nothing, and the phone decides. */
    @Test fun outsideAnInstrumentedRunTheExtrasDoNotAnswer() {
        InstrumentedRun.active = false
        try {
            launch(canAsk = !AuthPromptTest.deviceSecure(), auth = true)
            assertNull("no answer for the screen lock check", model.host.authenticateStub)
            assertEquals("the phone says whether it can ask", AuthPromptTest.deviceSecure(), model.canAskToUnlock.value)
        } finally {
            InstrumentedRun.active = true
        }
    }

    @Test fun openingTheAppAsksAndTheSwitchTurnsItOffOnlyAfterACheck() {
        launch()
        importKey()
        assertNull("an import asks nothing", model.host.lastAuthWords)

        // The next launch asks, in its own words, and opens.
        launch()
        waitRoute(Route.NOTEBOOKS)
        assertEquals(AuthWords("Unlock Graffito", null), model.host.lastAuthWords)

        // Turning it off, refused: still on, and the screen says so.
        openSettings()
        rule.onNodeWithTag(Ids.SET_ASK_TO_UNLOCK).performScrollTo().assertIsSelected()
        model.host.authenticateStub = false
        var from = RealEnv.cbLines().size
        tap(Ids.SET_ASK_TO_UNLOCK)
        waitLine(from, "ask-to-unlock kept")
        assertEquals(AuthWords("Turn off asking to unlock", null), model.host.lastAuthWords)
        rule.waitUntil(WAIT_MS) { model.views.value!!.ui.status.isNotEmpty() }
        rule.onNodeWithText(model.views.value!!.ui.status).assertIsDisplayed()
        rule.onNodeWithTag(Ids.SET_ASK_TO_UNLOCK).assertIsSelected()

        // Passed: off, and the launch after it asks nothing.
        model.host.authenticateStub = true
        from = RealEnv.cbLines().size
        tap(Ids.SET_ASK_TO_UNLOCK)
        waitLine(from, "ask-to-unlock off")
        rule.waitUntil(WAIT_MS) { !model.views.value!!.settings.askToUnlock }
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.SET_ASK_TO_UNLOCK).assertIsNotSelected()
        launch()
        waitRoute(Route.NOTEBOOKS)
        assertNull("off: opens without asking", model.host.lastAuthWords)
    }

    @Test fun aRefusedUnlockLeavesWelcomeWithTheSavedKey() {
        launch()
        importKey()
        val from = RealEnv.cbLines().size
        launch(auth = false)
        waitLine(from, "unlock cancelled")
        waitRoute(Route.ONBOARDING)
        // Welcome is busy until the refusal is in; the restore is offered, and can be tapped, only after it.
        rule.waitUntil(WAIT_MS) {
            rule.onAllNodesWithTag(Ids.RESTORE_SAVED_KEY).fetchSemanticsNodes().singleOrNull()?.config?.contains(SemanticsProperties.Disabled) == false
        }
        assertEquals(AuthWords("Unlock Graffito", null), model.host.lastAuthWords)
        // The saved key opens from there, through the same prompt.
        model.host.authenticateStub = true
        tap(Ids.RESTORE_SAVED_KEY)
        waitRoute(Route.NOTEBOOKS)
    }

    @Test fun aPhoneWithoutAScreenLockOpensWithoutAskingAndHasNoSwitch() {
        launch(canAsk = false)
        importKey()
        launch(canAsk = false)
        waitRoute(Route.NOTEBOOKS)
        assertNull("nothing was asked", model.host.lastAuthWords)
        openSettings()
        rule.onNodeWithTag(Ids.SET_BLOCK_SCREENSHOTS).performScrollTo().assertIsDisplayed()
        assertEquals(0, count(Ids.SET_ASK_TO_UNLOCK))
    }
}
