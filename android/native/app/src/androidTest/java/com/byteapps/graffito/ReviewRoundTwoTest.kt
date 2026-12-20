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

    /** A publish that moves only the UI section (no route change, no status) must not free a create tap. */
    @Test fun aUiOnlyPublishLeavesTheCreateButtonDisabledUntilTheBackstop() {
        launch("onboarding")
        model.app.clearDispatched()
        rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).assertIsEnabled().settledClick(rule)
        rule.waitUntil(5_000) { model.app.dispatched().isNotEmpty() }
        val route = model.views.value!!.ui.screen
        val status = model.views.value!!.ui.status
        val uiBefore = model.views.value!!.changes[ViewSection.UI] ?: 0L
        repeat(3) { model.changed(listOf(ViewSection.UI)); Thread.sleep(150) }
        rule.waitUntil(5_000) { (model.views.value!!.changes[ViewSection.UI] ?: 0L) >= uiBefore + 3 }
        assertEquals(Route.ONBOARDING, route)
        assertEquals(route, model.views.value!!.ui.screen)
        assertEquals(status, model.views.value!!.ui.status)
        rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).assertIsNotEnabled().settledClick(rule)
        assertEquals("a second tap sends nothing", listOf<Action>(Action.Onboarding(OnboardingAction.DoorCreateDevice(24))), model.app.dispatched())
        // The backstop (3 s) frees it.
        rule.waitUntil(6_000) { runCatching { rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).assertIsEnabled() }.isSuccess }
    }
}
