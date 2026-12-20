package com.byteapps.graffito

import android.view.WindowManager
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/** Review round 1: the secure window flag's timing, input surviving a recreated activity, a single activity instance. */
class ReviewRoundOneTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close() }

    // The secure-flag tests here run with "Block screenshots" ON (the setting is off by default; with it off nothing is
    // flagged, see ScreenshotSettingTest). With it on, the rules asserted here are the ones before the setting existed.
    private fun launch(fixture: String) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture, blockScreenshots = true)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: waits on model.ready, not a tag
        rule.waitUntil(10_000) { model.ready.value }
    }

    private fun secure(): Boolean {
        var on = false
        scenario!!.onActivity { on = it.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0 }
        return on
    }

    private fun backupWordsComposed() = rule.onAllNodesWithTag(Ids.screen(Route.BACKUP_WORDS)).fetchSemanticsNodes().isNotEmpty()

    @Test fun secureFlagCoversBackupWordsContentIncludingTheExitTransition() {
        launch("onboarding")
        rule.waitForIdle()
        assertFalse("not secure on the welcome screen", secure())
        rule.mainClock.autoAdvance = false
        try {
            // In: from the first frame in which the words are composed, the window is secure.
            model.loadFixture("backup-words")
            var composedFrames = 0
            repeat(60) {
                rule.mainClock.advanceTimeBy(16)
                if (backupWordsComposed()) { composedFrames++; assertTrue("secure while backup-words is composed (in), frame $it", secure()) }
            }
            assertTrue("the words were composed", composedFrames > 0)
            // Out: the outgoing screen fades for a while; the flag stays until it is gone.
            model.loadFixture("onboarding")
            var exitFrames = 0
            repeat(60) {
                rule.mainClock.advanceTimeBy(16)
                if (backupWordsComposed()) { exitFrames++; assertTrue("secure while backup-words is composed (exit), frame $it", secure()) }
            }
            assertTrue("the exit transition showed the words for at least a frame", exitFrames > 0)
        } finally {
            rule.mainClock.autoAdvance = true
        }
        rule.waitForIdle()
        rule.waitUntil(5_000) { !secure() }
        assertFalse("cleared once the secure content is gone", secure())
    }

    @Test fun theRealActivityWindowIsSecureOnTheImportAndQuizScreensToo() {
        launch("import-key")
        rule.waitUntil(5_000) { secure() }
        assertTrue("import-key sets FLAG_SECURE", secure())
        model.loadFixture("quiz")
        rule.waitForIdle()
        assertTrue("quiz sets FLAG_SECURE", secure())
        model.loadFixture("backup-words")
        rule.waitForIdle()
        assertTrue("backup-words sets FLAG_SECURE", secure())
        model.loadFixture("dice")
        rule.waitForIdle()
        assertTrue("dice (roll fingerprint, last rolls) sets FLAG_SECURE", secure())
        model.loadFixture("onboarding")
        rule.waitUntil(5_000) { !secure() }
        assertFalse("welcome is not secure", secure())
    }

    /** FLAG_SECURE of the window the node with [tag] lives in (a dialog is a window of its own). */
    private fun windowSecure(tag: String): Boolean {
        val root = rule.onNodeWithTag(tag).fetchSemanticsNode().root as android.view.View
        val lp = root.rootView.layoutParams as WindowManager.LayoutParams
        return lp.flags and WindowManager.LayoutParams.FLAG_SECURE != 0
    }

    @Test fun theStartOverDialogOverTheDiceScreenIsItsOwnSecureWindow() {
        launch("modal-dice-clear-confirm")
        rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.MODAL_DICE_CLEAR_CONFIRM).fetchSemanticsNodes().isNotEmpty() }
        assertTrue("the dialog window carries FLAG_SECURE", windowSecure(Ids.MODAL_DICE_CLEAR_CONFIRM))
        // The screen under it is the activity's window, secure too.
        assertTrue(secure())
    }

    @Test fun theRandomnessDialogIsASecureWindowEvenOverTheWelcomeScreen() {
        launch("onboarding")
        rule.waitForIdle()
        assertFalse("welcome itself is not secure", secure())
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.OWN_RANDOMNESS).settledClick(rule)
        rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.RANDOMNESS_FIELD).fetchSemanticsNodes().isNotEmpty() }
        assertTrue("the randomness dialog window carries FLAG_SECURE", windowSecure(Ids.RANDOMNESS_FIELD))
    }

    @Test fun aTypedNotebookNameSurvivesARecreatedActivity() {
        launch("account-picker")
        rule.onNodeWithTag(Ids.screen(Route.ACCOUNT_PICKER)).fetchSemanticsNode()
        rule.onNodeWithTag(Ids.ACCOUNT_NAME_FIELD).performTextInput("!")
        rule.waitUntil(5_000) { model.app.inputs().isNotEmpty() }
        assertEquals("!Reading list", model.views.value!!.accountPicker.nbCreateName)
        scenario!!.recreate()
        rule.waitForIdle()
        rule.onNodeWithText("!Reading list").assertExists()
    }

    @Test fun theActivityIsSingleTask() {
        val info = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.packageManager
            .getActivityInfo(android.content.ComponentName(androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext, MainActivity::class.java), 0)
        assertEquals(android.content.pm.ActivityInfo.LAUNCH_SINGLE_TASK, info.launchMode)
    }
}
