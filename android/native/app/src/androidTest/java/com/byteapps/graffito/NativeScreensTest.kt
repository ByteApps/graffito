package com.byteapps.graffito

import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ShellTab
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction

/**
 * The two real Wave 0 screens (info, terms) in the real activity, started on
 * their bridge fixtures through the `fixture` intent extra, plus the
 * navigation bar on a placeholder route. Shell actions are read back from
 * `dispatched()`.
 */
class NativeScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close() }

    private fun launch(fixture: String) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s ->  // bare-launch-ok: waits on model.ready, not a tag
            s.onActivity { model = it.model }
        }
        model.app.clearDispatched()
    }

    private fun waitDispatched(want: List<Action>) {
        rule.waitUntil(WAIT_MS) { model.app.dispatched() == want }
        assertEquals(want, model.app.dispatched())
    }

    private fun tagged(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    @Test
    fun fixtureExtraStartsOnThatFixture() {
        launch("info")
        assertEquals(Route.INFO, model.app.route())
        rule.onNodeWithTag(Ids.screen(Route.INFO)).assertIsDisplayed()
    }

    @Test
    fun infoShowsTitleAndBodyAndSendsBack() {
        val want = GraffitoApp.newFixture("info").info()
        launch("info")
        rule.onNodeWithTag(Ids.screen(Route.INFO)).assertIsDisplayed()
        // The large app bar draws the title in its expanded and collapsed slots.
        assertTrue(rule.onAllNodesWithText(want.infoTitle).fetchSemanticsNodes().isNotEmpty())
        assertEquals(1, rule.onAllNodesWithText(want.infoBody).fetchSemanticsNodes().size)
        assertEquals(0, tagged(Ids.TERMS_ACCEPT))
        rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule)
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test
    fun infoWebAddressIsATappableLink() {
        val want = GraffitoApp.newFixture("info").info()
        launch("info")
        rule.onNodeWithTag(Ids.screen(Route.INFO)).assertIsDisplayed()
        val text = rule.onAllNodesWithText(want.infoBody).fetchSemanticsNodes().single().config
            .getOrNull(androidx.compose.ui.semantics.SemanticsProperties.Text)!!.single()
        val links = text.getLinkAnnotations(0, text.length).map { (it.item as androidx.compose.ui.text.LinkAnnotation.Url).url }
        assertTrue("links: $links", "https://byteapps.com/graffito/companion" in links)
    }

    /**
     * The open-modals flow must follow changes that arrive through the
     * listener's changed(sections) callback (the shell reports a back that
     * closes a modal as a Ui change), not only a fixture load.
     */
    @Test
    fun modalClosesThroughTheChangedCallback() {
        launch("modal-dice-clear-confirm")
        rule.waitUntil(WAIT_MS) { model.views.value!!.modals.isNotEmpty() }
        assertTrue(model.views.value!!.modals.isNotEmpty())
        model.dispatch(Action.Ui(UiAction.NavBack))
        rule.waitUntil(WAIT_MS) { model.views.value!!.modals.isEmpty() }
        assertTrue("modals: ${model.views.value!!.modals}", model.views.value!!.modals.isEmpty())
    }

    /** Coins and Settings are tab roots, but the shell still owns their back (-> notebook list). */
    @Test
    fun coinsTabRootLeavesSystemBackToTheShell() {
        launch("coins")
        TestEnv.systemBack()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test
    fun settingsTabRootLeavesSystemBackToTheShell() {
        launch("settings")
        TestEnv.systemBack()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test
    fun infoSystemBackSendsTheShellsBack() {
        launch("info")
        rule.onNodeWithTag(Ids.screen(Route.INFO)).assertIsDisplayed()
        TestEnv.systemBack()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test
    fun termsReviewShowsDisclaimerAndBackButNoAccept() {
        val want = GraffitoApp.newFixture("terms").terms()
        launch("terms")
        assertTrue("fixture is the re-view mode", !model.views.value!!.ui.termsAcceptMode)
        rule.onNodeWithTag(Ids.screen(Route.TERMS)).assertIsDisplayed()
        assertTrue(rule.onAllNodesWithText("Terms & disclaimer").fetchSemanticsNodes().isNotEmpty())
        assertEquals(1, rule.onAllNodesWithText(want.disclaimerBody).fetchSemanticsNodes().size)
        assertEquals(0, tagged(Ids.TERMS_ACCEPT))
        rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule)
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test
    fun termsReviewSystemBackSendsTheShellsBack() {
        launch("terms")
        rule.onNodeWithTag(Ids.screen(Route.TERMS)).assertIsDisplayed()
        TestEnv.systemBack()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test
    fun navigationBarOnATopLevelRouteSendsTheTabActions() {
        launch("notebooks")
        rule.onNodeWithTag(Ids.screen(Route.NOTEBOOKS)).assertIsDisplayed()
        // Notes is the selected tab: no action. The others send theirs.
        rule.onNodeWithTag(Ids.TAB_NOTES).settledClick(rule)
        rule.onNodeWithTag(Ids.TAB_WALLET).settledClick(rule)
        rule.onNodeWithTag(Ids.TAB_SETTINGS).settledClick(rule)
        waitDispatched(listOf(
            Action.Ui(UiAction.SelectTab(ShellTab.WALLET)),
            Action.Ui(UiAction.SelectTab(ShellTab.SETTINGS)),
        ))
    }

    @Test
    fun pushedRoutesHaveNoNavigationBar() {
        launch("info")
        rule.onNodeWithTag(Ids.screen(Route.INFO)).assertIsDisplayed()
        assertEquals(0, tagged(Ids.TAB_NOTES))
    }
}
