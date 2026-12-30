package com.byteapps.graffito

import android.os.SystemClock
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.NbkKind
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction

/** The new notebooks' pages at the root of the app: the tab bar, back, and the window over the text of a private note. */
class NbkRootTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private var content: ActivityScenario<ComponentActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close(); content?.close() }

    /** The real activity on [fixture], with "Block screenshots" on. */
    private fun launch(fixture: String, route: Route) {
        scenario = launchMainAwaiting(rule, TestEnv.intent(fixture, blockScreenshots = true), Ids.screen(route), fixture, exactlyOne = true)
        scenario!!.onActivity { model = it.model }
        rule.waitForIdle()
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    /** [route] is what the shell says, and the only page drawn. */
    private fun awaitOnly(route: Route) {
        rule.waitUntil(WAIT_MS) { model.views.value!!.ui.screen == route && count(Ids.screen(route)) == 1 }
        rule.waitForIdle()
        for (other in listOf(Route.NBK_LIST, Route.NBK_NOTEBOOK, Route.NBK_ADD_BITCOIN) - route) assertEquals("$other", 0, count(Ids.screen(other)))
    }

    private fun secure(): Boolean {
        var on = false
        scenario!!.onActivity { on = it.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0 }
        return on
    }

    private fun takesBack(): Boolean {
        var on = false
        scenario!!.onActivity { on = it.onBackPressedDispatcher.hasEnabledCallbacks() }
        return on
    }

    /** The opened texts of private notes in [v]. */
    private fun privateTexts(v: NbkView) = v.notes.filter { it.kind is NbkKind.Private && it.closed == null }.map { it.text }

    private fun shows(text: String) = rule.onAllNodesWithText(text, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty()

    private fun tabSays(tag: String, label: String) =
        rule.onAllNodes(hasText(label) and hasAnyAncestor(hasTestTag(tag)), useUnmergedTree = true).fetchSemanticsNodes().size == 1

    @Test fun theListHasTheTabBarAndItsPagesHaveNone() {
        launch("nbk-list", Route.NBK_LIST)
        rule.onNodeWithTag(Ids.TAB_NOTES).assertIsDisplayed().assertIsSelected()
        assertTrue("the second tab is Bitcoin with the new notebooks", tabSays(Ids.TAB_WALLET, "Bitcoin"))
        rule.waitForIdle()
        TestEnv.screenshot("nbk-root-list-tabs.png")
        for ((fixture, route) in listOf("nbk-notebook" to Route.NBK_NOTEBOOK, "nbk-add-bitcoin" to Route.NBK_ADD_BITCOIN)) {
            model.loadFixture(fixture)
            awaitOnly(route)
            assertEquals(fixture, 0, count(Ids.TAB_NOTES))
        }
    }

    @Test fun withoutTheNewNotebooksTheSecondTabStaysWallet() {
        launch("notebooks", Route.NOTEBOOKS)
        assertFalse(model.views.value!!.nbkList.offered)
        assertTrue(tabSays(Ids.TAB_WALLET, "Wallet"))
        assertFalse(tabSays(Ids.TAB_WALLET, "Bitcoin"))
    }

    /** The system's back, page by page, to the list; there it is the system's, and the app is left. */
    @Test fun backGoesToTheNotebookThenToTheListThenOutOfTheApp() {
        launch("nbk-add-bitcoin", Route.NBK_ADD_BITCOIN)
        model.app.clearDispatched()
        for (route in listOf(Route.NBK_NOTEBOOK, Route.NBK_LIST)) {
            assertTrue("back is the shell's before $route", takesBack())
            TestEnv.systemBack()
            awaitOnly(route)
        }
        assertEquals(2, model.app.dispatched().count { it == Action.Ui(UiAction.NavBack) })
        assertFalse("back on the list is the system's", takesBack())
        TestEnv.systemBack()
        val end = SystemClock.uptimeMillis() + WAIT_MS
        while (scenario!!.state == Lifecycle.State.RESUMED && SystemClock.uptimeMillis() < end) SystemClock.sleep(50)
        assertFalse("still in front after back on the list", scenario!!.state == Lifecycle.State.RESUMED)
    }

    /** Frame by frame: the window is secure as long as the private text is drawn, also while the page fades out after a real back. */
    @Test fun aNotebookWithPrivateTextIsSecureUntilItIsGone() {
        launch("nbk-list", Route.NBK_LIST)
        assertFalse("the list is not secure", secure())
        rule.mainClock.autoAdvance = false
        try {
            model.loadFixture("nbk-notebook")
            val text = privateTexts(model.views.value!!.nbk).first()
            assertTrue("in", framesWith(text) > 0)
            assertTrue("the page has settled", shows(text) && count(Ids.screen(Route.NBK_LIST)) == 0)
            TestEnv.systemBack()
            val end = SystemClock.uptimeMillis() + WAIT_MS
            while (model.views.value!!.ui.screen != Route.NBK_LIST && SystemClock.uptimeMillis() < end) SystemClock.sleep(20)
            assertEquals(Route.NBK_LIST, model.views.value!!.ui.screen)
            assertTrue("the way out drew the text for more than a frame", framesWith(text) > 1)
            assertFalse("the text is gone", shows(text))
        } finally {
            rule.mainClock.autoAdvance = true
        }
        awaitOnly(Route.NBK_LIST)
        rule.waitUntil(WAIT_MS) { !secure() }
    }

    /** Lets a second pass, and wants the window secure in each frame that has [text]. How many had it. */
    private fun framesWith(text: String): Int {
        var frames = 0
        repeat(60) {
            rule.mainClock.advanceTimeBy(16)
            if (shows(text)) { frames++; assertTrue("frame $it shows the text and is not secure", secure()) }
        }
        return frames
    }

    @Test fun aNotebookWithoutPrivateTextIsNotSecure() {
        launch("nbk-notebook-empty", Route.NBK_NOTEBOOK)
        for (fixture in listOf("nbk-notebook-empty", "nbk-notebook-locked")) {
            model.loadFixture(fixture)
            awaitOnly(Route.NBK_NOTEBOOK)
            SystemClock.sleep(500) // a flag that is set wrongly has time to land
            assertFalse(fixture, secure())
        }
        // The same page, so this can tell the two apart.
        model.loadFixture("nbk-notebook")
        rule.waitUntil(WAIT_MS) { secure() }
    }

    /** A new activity draws the page of the shell again, secure from its start; a lock takes the text off the page and out of the model. */
    @Test fun aNewActivityIsSecureAndALockTakesTheTextAway() {
        launch("nbk-notebook", Route.NBK_NOTEBOOK)
        val texts = privateTexts(model.views.value!!.nbk)
        scenario!!.recreate()
        awaitOnly(Route.NBK_NOTEBOOK)
        assertTrue(texts.any(::shows))
        assertTrue(secure())
        model.loadFixture("nbk-notebook-locked")
        rule.waitUntil(WAIT_MS) { !secure() }
        rule.waitForIdle()
        assertTrue(texts.none(::shows))
        assertTrue("the model keeps no text", model.views.value!!.nbk.notes.none { it.text in texts })
    }

    /**
     * The root tells the shell whether the page is secure (only the root does that), and a dialog of the root over the
     * page is in a secure window too. The page holds the window itself as well, which such a dialog can take over.
     */
    @Test fun theRootTellsTheShellAndProtectsItsDialogs() {
        fun fixture(name: String) = GraffitoApp.newFixture(name).let { app -> ScreenViews.of(app).also { app.close() } }
        val told = CopyOnWriteArrayList<Boolean>()
        val page = fixture("nbk-notebook")
        val state = mutableStateOf(fixture("nbk-notebook-empty"))
        content = launchComposeAwaiting(
            rule, "a new notebook at the root", ready = { count(Ids.screen(Route.NBK_NOTEBOOK)) == 1 },
            content = { a ->
                a.enableEdgeToEdge()
                a.setContent { GraffitoTheme { GraffitoContent(state.value, {}, onSecureScreen = { told.add(it) }, blockScreenshots = true) } }
            },
        )
        fun awaitTold(want: Boolean) = rule.waitUntil(WAIT_MS) { told.lastOrNull() == want }
        awaitTold(false)
        state.value = page
        awaitTold(true)
        state.value = page.copy(ui = page.ui.copy(screen = Route.NBK_LIST))
        awaitTold(false)
        for ((views, secure) in listOf(page to true, fixture("nbk-notebook-empty") to false)) {
            state.value = views
            rule.waitUntil(WAIT_MS) { count(Ids.MODAL_NB_RENAME) == 0 && count(Ids.screen(Route.NBK_LIST)) == 0 }
            state.value = views.copy(modals = listOf(Modal.NB_RENAME))
            rule.waitUntil(WAIT_MS) { count(Ids.MODAL_NB_RENAME) == 1 }
            val root = rule.onNodeWithTag(Ids.MODAL_NB_RENAME).fetchSemanticsNode().root as android.view.View
            val flags = (root.rootView.layoutParams as WindowManager.LayoutParams).flags
            assertEquals("the rename dialog, private text $secure", secure, flags and WindowManager.LayoutParams.FLAG_SECURE != 0)
        }
    }
}
