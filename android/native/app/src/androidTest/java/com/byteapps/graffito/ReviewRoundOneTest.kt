package com.byteapps.graffito

import android.view.WindowManager
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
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

    private fun launch(fixture: String) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s -> s.onActivity { model = it.model } }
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
        model.loadFixture("onboarding")
        rule.waitUntil(5_000) { !secure() }
        assertFalse("welcome is not secure", secure())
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
