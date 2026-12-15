package com.byteapps.graffito

import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import androidx.compose.ui.semantics.getOrNull
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * Every Welcome create path through the REAL shell: each lands on its screen directly, and the
 * route trace (every route the view model showed, in order) never contains the entropy-source
 * screen. Same safety rules as the flow tests (regtest, private data dir, key blob removed after).
 */
class OnboardingRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: java.io.File? = null

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath)).also { s -> s.onActivity { model = it.model } }
        rule.waitUntil(WAIT_MS) { model.ready.value && model.app.route() == Route.ONBOARDING }
    }

    @After fun stop() {
        scenario?.close()
        RealEnv.endRun()
        dataDir?.let { RealEnv.deleteTree(it) }
    }

    // The shell's route and the composed screen are two steps: wait for both before pressing back.
    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.app.route() == r && rule.onAllNodes(androidx.compose.ui.test.hasTestTag(Ids.screen(r))).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
    }
    private fun words() = model.app.ui().backupWordList.reveal().size
    private fun ime(): Boolean = TestEnv.keyboardShown()
    private fun backToWelcome() {
        // Settle first: the keyboard can be re-shown just after a sample says "hidden" (CI, PR 94: the press then
        // went to the keyboard and only closed it), so read its state only once the input target has held still.
        TestEnv.awaitInputTargetStable()
        // A soft keyboard still up (the randomness dialog's keyboard belongs to the dialog's window, so the activity's
        // own insets do not show it) takes the first back press to close itself. Give it a moment to go by itself,
        // else close it the way a user would, and wait for it to be gone before the press that navigates.
        if (ime()) {
            val goes = try { rule.waitUntil(3_000) { !ime() }; true } catch (e: Throwable) { false }
            TestEnv.record("keyboard still showing after the create: ${if (goes) "went by itself" else "closed with a back press"}")
            if (!goes) { TestEnv.systemBack(); rule.waitUntil(WAIT_MS) { !ime() } }
        }
        TestEnv.systemBack()
        try { waitRoute(Route.ONBOARDING) } catch (e: Throwable) {
            throw AssertionError("back did not reach Welcome: route=${model.app.route()} trace=${model.routeTrace.toList()} tags=${rule.onAllNodes(androidx.compose.ui.test.SemanticsMatcher("screen") { n -> n.config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.TestTag)?.startsWith("screen.") == true }).fetchSemanticsNodes().map { it.config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.TestTag) }}", e)
        }
    }

    @Test fun everyCreatePathGoesStraightToItsScreenWithoutTheEntropySourceScreen() {
        val firstLine = RealEnv.cbLines().size // other tests of this process wrote earlier lines
        // Create a new key: 24 words from device randomness.
        rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).settledClick(rule)
        waitRoute(Route.BACKUP_WORDS)
        assertEquals(24, words())
        backToWelcome()
        // More options: 12 words, then 18.
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.CREATE_12).settledClick(rule)
        waitRoute(Route.BACKUP_WORDS)
        assertEquals(12, words())
        backToWelcome()
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.CREATE_18).settledClick(rule)
        waitRoute(Route.BACKUP_WORDS)
        assertEquals(18, words())
        backToWelcome()
        // Dice rolls: straight to the dice screen, back is Welcome.
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.CREATE_DICE).settledClick(rule)
        waitRoute(Route.DICE)
        backToWelcome()
        // Own randomness, twice: the second create needs new text (the shell cleared the first).
        for (text in listOf("tulip window 4 2 9", "second round 77 apple")) {
            rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
            rule.onNodeWithTag(Ids.OWN_RANDOMNESS).settledClick(rule)
            rule.onNodeWithTag(Ids.RANDOMNESS_FIELD).performTextInput(text)
            rule.waitForIdle()
            rule.onNodeWithTag(Ids.DOOR_CREATE_WITH_SALT).settledClick(rule)
            try { waitRoute(Route.BACKUP_WORDS) } catch (e: Throwable) {
                throw AssertionError("create with '$text' did not reach the words: route=${model.app.route()} status='${model.app.ui().status}' dialog=${rule.onAllNodes(androidx.compose.ui.test.hasTestTag(Ids.DOOR_CREATE_WITH_SALT)).fetchSemanticsNodes().map { it.config }} salt='${model.views.value!!.backupWords.entropySalt.reveal()}' cb=${RealEnv.cbLines().takeLast(4)}", e)
            }
            assertEquals(24, words())
            backToWelcome()
        }
        val trace = model.routeTrace.toList()
        TestEnv.record("onboarding route trace: ${trace.joinToString(",")}")
        assertFalse("entropy-source never appears: $trace", Route.ENTROPY_SOURCE in trace)
        assertTrue("the trace saw the words and the dice screens: $trace", Route.BACKUP_WORDS in trace && Route.DICE in trace)
        val mine = RealEnv.cbLines().drop(firstLine)
        assertEquals("one create line per path, none with an empty salt", 0, mine.count { it.contains("err=") })
        assertEquals(6, mine.count { it.contains("door=create") })
    }
}
