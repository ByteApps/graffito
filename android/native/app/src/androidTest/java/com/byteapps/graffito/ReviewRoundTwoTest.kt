package com.byteapps.graffito

import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.OnboardingAction
import uniffi.graffito_shell.Route

/** Review round 2: an accepted input survives another section's snapshot, and an action guard ignores unrelated publishes. */
class ReviewRoundTwoTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close() }

    private fun launch(fixture: String) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: waits on model.ready, not a tag
        rule.waitUntil(10_000) { model.ready.value }
    }

    /** Input in section X, the shell applies it (no echo), then a snapshot that covers only section Y arrives. */
    @Test fun anAcceptedInputSurvivesASnapshotOfAnotherSectionAlsoAfterARecreate() {
        launch("account-picker")
        val before = model.app.accountPicker().nbCreateName
        rule.onNodeWithTag(Ids.ACCOUNT_NAME_FIELD).performTextInput("!")
        rule.waitUntil(5_000) { model.app.inputs().isNotEmpty() }
        val typed = model.views.value!!.accountPicker.nbCreateName
        assertEquals("!$before", typed)
        // The shell holds the input as applied and does not echo it into a re-read of its own section.
        rule.waitUntil(5_000) { model.app.inputsApplied().toLong() >= 1L }
        assertEquals("the fixture does not echo the input", before, model.app.accountPicker().nbCreateName)
        // A snapshot of the HOME section alone (applied now covers the input).
        model.changed(listOf(ViewSection.HOME))
        rule.waitUntil(5_000) { (model.views.value!!.changes[ViewSection.HOME] ?: 0L) >= 1L }
        assertEquals("the typed value is kept", typed, model.views.value!!.accountPicker.nbCreateName)
        scenario!!.recreate()
        rule.waitForIdle()
        rule.onNodeWithText(typed).assertExists()
    }
}
