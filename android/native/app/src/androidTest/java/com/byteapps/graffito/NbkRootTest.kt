package com.byteapps.graffito

import android.os.SystemClock
import android.view.WindowManager
import androidx.activity.BackEventCompat
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getAllSemanticsNodes
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isRoot
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTouchInput
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import java.lang.ref.WeakReference
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkClosed
import uniffi.graffito_shell.NbkKind
import uniffi.graffito_shell.NbkStatus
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
        for (other in com.byteapps.graffito.ui.screens.nbk.NBK_ROUTES - route) assertEquals("$other", 0, count(Ids.screen(other)))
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
        for ((fixture, route) in listOf(
            "nbk-notebook" to Route.NBK_NOTEBOOK, "nbk-add-bitcoin" to Route.NBK_ADD_BITCOIN, "nbk-write" to Route.NBK_WRITE,
            "nbk-review" to Route.NBK_REVIEW, "nbk-sent" to Route.NBK_SENT, "nbk-faster" to Route.NBK_FASTER,
            "nbk-own-card" to Route.NBK_OWN_CARD, "nbk-record-card" to Route.NBK_RECORD_CARD, "nbk-card-settings" to Route.NBK_CARD_SETTINGS, "nbk-step-review" to Route.NBK_STEP_REVIEW,
            "nbk-contacts" to Route.NBK_CONTACTS, "nbk-add-contact" to Route.NBK_ADD_CONTACT, "nbk-contact" to Route.NBK_CONTACT, "nbk-compare" to Route.NBK_COMPARE,
            "nbk-note-page" to Route.NBK_NOTE_PAGE,
            "nbk-received-sats" to Route.NBK_RECEIVED_SATS, "nbk-close" to Route.NBK_CLOSE, "nbk-bitcoin" to Route.NBK_BITCOIN,
        )) {
            model.loadFixture(fixture)
            awaitOnly(route)
            assertEquals(fixture, 0, count(Ids.TAB_NOTES))
        }
    }

    @Test fun theListShowsTheMessageOfTheShell() {
        val list = views("nbk-list").let { it.copy(ui = it.ui.copy(status = LONG_STATUS)) }
        content = launchComposeAwaiting(
            rule, "the new list at the root", ready = { count(Ids.screen(Route.NBK_LIST)) == 1 },
            content = { a -> a.enableEdgeToEdge(); a.setContent { GraffitoTheme { GraffitoContent(list, {}) } } },
        )
        rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed()
        assertTrue(shows(LONG_STATUS))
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

    /** The real shell's way back from each page of the cards, and of them only the pages that take a card or an address, the review and a private note are kept out of screenshots. */
    @Test fun backFromThePagesOfTheCards() {
        launch("nbk-list", Route.NBK_LIST)
        for ((fixture, routes) in listOf(
            "nbk-card-settings" to listOf(Route.NBK_CARD_SETTINGS, Route.NBK_NOTEBOOK), "nbk-own-card" to listOf(Route.NBK_OWN_CARD, Route.NBK_NOTEBOOK),
            "nbk-step-review" to listOf(Route.NBK_STEP_REVIEW, Route.NBK_RECORD_CARD), "nbk-compare" to listOf(Route.NBK_COMPARE, Route.NBK_CONTACT, Route.NBK_CONTACTS, Route.NBK_LIST),
            "nbk-add-contact" to listOf(Route.NBK_ADD_CONTACT, Route.NBK_CONTACTS), "nbk-received-sats" to listOf(Route.NBK_RECEIVED_SATS, Route.NBK_CARD_SETTINGS),
            "nbk-note-page" to listOf(Route.NBK_NOTE_PAGE, Route.NBK_NOTEBOOK), "nbk-note-page-asks-password" to listOf(Route.NBK_NOTE_PAGE, Route.NBK_NOTEBOOK),
            "nbk-close" to listOf(Route.NBK_CLOSE, Route.NBK_NOTEBOOK), "nbk-bitcoin" to listOf(Route.NBK_BITCOIN, Route.NBK_LIST),
        )) {
            model.loadFixture(fixture)
            awaitOnly(routes.first())
            // The shell hides every review that is not of a public note.
            val hidden = routes.first() in setOf(Route.NBK_ADD_CONTACT, Route.NBK_CLOSE, Route.NBK_STEP_REVIEW, Route.NBK_NOTE_PAGE)
            rule.waitUntil(WAIT_MS) { secure() == hidden }
            for (route in routes.drop(1)) {
                assertTrue("$fixture: back is the shell's before $route", takesBack())
                TestEnv.systemBack()
                awaitOnly(route)
                // The notebook itself has private text, the pages of the cards have none.
                if (route != Route.NBK_NOTEBOOK) rule.waitUntil(WAIT_MS) { !secure() }
            }
        }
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

    /** A rotation keeps what the user opened over the page. */
    @Test fun aNewActivityKeepsTheSheet() {
        launch("nbk-notebook-lost", Route.NBK_NOTEBOOK)
        rule.onNodeWithTag(Ids.NBK_TOLD_OF_LOST).settledClick(rule)
        rule.waitUntil(WAIT_MS) { count(Ids.NBK_TOLD_OF_LOST) == 2 }
        scenario!!.recreate()
        awaitOnly(Route.NBK_NOTEBOOK)
        rule.waitUntil(WAIT_MS) { count(Ids.NBK_TOLD_OF_LOST) == 2 }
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

    private val state = mutableStateOf<ScreenViews?>(null)
    private val sent = CopyOnWriteArrayList<Action>()

    private fun views(name: String) = GraffitoApp.newFixture(name).let { app -> ScreenViews.of(app).also { app.close() } }

    /** What the shell has once the notebook is left: the list, and the private texts closed (`close_private_texts`). A fixture keeps them open. */
    private fun left(v: ScreenViews) = v.copy(ui = v.ui.copy(screen = Route.NBK_LIST), nbk = closed(v.nbk))

    private fun closed(v: NbkView) = v.copy(
        notes = v.notes.map { if (it.kind is NbkKind.Private && it.closed == null) it.copy(closed = NbkClosed.NOT_YET, text = NOT_OPENED) else it },
        showsPrivateText = false,
    )

    private fun contentSecure(): Boolean {
        var on = false
        content!!.onActivity { on = it.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0 }
        return on
    }

    private fun frame() = rule.mainClock.advanceTimeBy(16)

    /** The open notebook at the root, with a shell that answers a back as the real one does; then the clock stands still. */
    private fun openNotebook(): String {
        state.value = views("nbk-notebook")
        content = launchComposeAwaiting(
            rule, "a new notebook at the root", ready = { count(Ids.screen(Route.NBK_NOTEBOOK)) == 1 },
            content = { a ->
                a.enableEdgeToEdge()
                a.setContent {
                    GraffitoTheme {
                        GraffitoContent(state.value!!, { sent.add(it); if (it == BACK) state.value = left(state.value!!) }, blockScreenshots = true)
                    }
                }
            },
        )
        rule.waitUntil(WAIT_MS) { contentSecure() }
        rule.mainClock.autoAdvance = false
        return privateTexts(state.value!!.nbk).first().also { assertTrue(shows(it)) }
    }

    /** The system's back, and then some frames into the way out: both pages are drawn. */
    private fun leaveByBack() {
        TestEnv.systemBack()
        val end = SystemClock.uptimeMillis() + WAIT_MS
        while (BACK !in sent && SystemClock.uptimeMillis() < end) SystemClock.sleep(20)
        assertEquals(1, sent.count { it == BACK })
        repeat(4) { frame() }
        assertTrue("in the middle of the way out", count(Ids.screen(Route.NBK_NOTEBOOK)) == 1 && count(Ids.screen(Route.NBK_LIST)) == 1)
    }

    /** Lets the way out end. How many frames had the page. */
    private fun restOfTheWay(eachFrame: () -> Unit): Int {
        var frames = 0
        while (count(Ids.screen(Route.NBK_NOTEBOOK)) > 0) { assertTrue("the page does not go", ++frames < 120); eachFrame(); frame() }
        return frames
    }

    @Test fun theTextStaysAndIsSecureOnTheWayOut() {
        val text = openNotebook()
        leaveByBack()
        val frames = restOfTheWay {
            assertTrue("the text stays", shows(text))
            assertFalse("a row changed", shows(NOT_OPENED))
            assertTrue("secure", contentSecure())
        }
        assertTrue("$frames frames", frames > 1)
        assertFalse(shows(text))
        rule.mainClock.autoAdvance = true
        rule.waitUntil(WAIT_MS) { !contentSecure() }
    }

    /**
     * One frame after [change] in the middle of the way out the text is gone, and what the shell has later does not bring it
     * back. The window stays secure until the page is gone: the screen can still show the frame before.
     */
    private fun goesAtOnce(change: () -> Unit) {
        val text = openNotebook()
        val before = state.value!!
        leaveByBack()
        assertTrue(shows(text))
        rule.runOnUiThread(change)
        // The write reaches the composition in the first, at the latest.
        repeat(2) { frame(); assertTrue("secure while the text goes", contentSecure()) }
        assertEquals("still on its way out", 1, count(Ids.screen(Route.NBK_NOTEBOOK)))
        assertFalse(shows(text))
        rule.runOnUiThread { state.value = left(before) }
        restOfTheWay { assertFalse("it came back", shows(text)); assertTrue("secure until it is gone", contentSecure()) }
        rule.mainClock.autoAdvance = true
        rule.waitUntil(WAIT_MS) { !contentSecure() }
    }

    /** As one change: no server was asked since, and the texts are closed as after leaving. */
    @Test fun aLockAndTheOpeningAfterItOnTheWayOutTakeTheTextAtOnce() = goesAtOnce {
        state.value = state.value!!.let { it.copy(nbk = it.nbk.copy(status = NbkStatus.NotAsked)) }
    }

    @Test fun aLockOnTheWayOutTakesTheTextAtOnce() = goesAtOnce {
        state.value = state.value!!.copy(nbk = views("nbk-notebook-locked").nbk)
    }

    /** The shell has no notebook then: the page it hands out is an empty one, which is not "locked". */
    @Test fun anEraseOnTheWayOutTakesTheTextAtOnce() = goesAtOnce {
        state.value = state.value!!.copy(nbk = views("nbk-list").nbk)
    }

    /** The app is paused before the shell hears that it left; the page does not wait for the shell. */
    @Test fun leavingTheAppOnTheWayOutTakesTheTextAtOnce() {
        val text = openNotebook()
        leaveByBack()
        assertTrue(shows(text))
        // The rule finds no page in a paused activity, so the page is asked itself.
        val page = rule.onNodeWithTag(Ids.screen(Route.NBK_NOTEBOOK)).fetchSemanticsNode().root as RootForTest
        fun drawn() = page.semanticsOwner.getAllSemanticsNodes(mergingEnabled = false)
        fun drawnText() = drawn().any { n -> n.config.getOrNull(SemanticsProperties.Text)?.any { it.text == text } == true }
        assertTrue(drawnText())
        content!!.moveToState(Lifecycle.State.STARTED)
        content!!.onActivity { rule.mainClock.scheduler.advanceTimeBy(32) }
        assertTrue("still on its way out", drawn().any { it.config.getOrNull(SemanticsProperties.TestTag) == Ids.screen(Route.NBK_NOTEBOOK) })
        assertFalse("paused", drawnText())
        assertTrue("secure after the text went", contentSecure())
        content!!.moveToState(Lifecycle.State.RESUMED)
        restOfTheWay { assertFalse("it came back", shows(text)); assertTrue("secure until it is gone", contentSecure()) }
        rule.mainClock.autoAdvance = true
        rule.waitUntil(WAIT_MS) { !contentSecure() }
    }

    /** A page that stays open is not secure any more once its private text is closed. */
    @Test fun aPageThatStaysIsReleasedWithItsText() {
        val text = openNotebook()
        val open = state.value!!
        rule.runOnUiThread { state.value = open.copy(nbk = closed(open.nbk)) }
        repeat(2) { frame() }
        assertTrue(shows(NOT_OPENED) && !shows(text))
        assertFalse(contentSecure())
        // Back from the way out it is such a page again.
        rule.runOnUiThread { state.value = open }
        repeat(2) { frame() }
        assertTrue(contentSecure())
        leaveByBack()
        rule.runOnUiThread { state.value = open.copy(nbk = closed(open.nbk)) }
        repeat(2) { frame() }
        assertEquals(1, count(Ids.screen(Route.NBK_NOTEBOOK)))
        assertFalse(contentSecure())
    }

    /** A back gesture that is let go changes nothing, and a page that comes back in the middle of the way draws the shell's view. */
    @Test fun aCancelledBackShowsTheLiveView() {
        val text = openNotebook()
        val open = state.value!!
        content!!.onActivity {
            it.onBackPressedDispatcher.dispatchOnBackStarted(BackEventCompat(0f, 500f, 0f, BackEventCompat.EDGE_LEFT))
            it.onBackPressedDispatcher.dispatchOnBackProgressed(BackEventCompat(200f, 500f, 0.5f, BackEventCompat.EDGE_LEFT))
        }
        repeat(4) { frame() }
        rule.runOnUiThread { state.value = open.copy(nbk = closed(open.nbk)) }
        content!!.onActivity { it.onBackPressedDispatcher.dispatchOnBackCancelled() }
        repeat(4) { frame() }
        assertFalse("a cancelled back sends nothing", BACK in sent)
        assertTrue("live after the cancelled gesture", shows(NOT_OPENED) && !shows(text))

        rule.runOnUiThread { state.value = open }
        repeat(4) { frame() }
        assertTrue(shows(text))
        leaveByBack()
        rule.runOnUiThread { state.value = open.copy(nbk = closed(open.nbk)) }
        repeat(2) { frame() }
        assertTrue("live after it came back", shows(NOT_OPENED) && !shows(text))
        rule.onAllNodesWithTag(Ids.NBK_WRITE_NOTE)[0].performClick() // bare-click-ok: the clock of the test stands still, and nothing moves
        frame()
        assertTrue("it takes taps again", Action.Nbk(NbkAction.WriteNote) in sent)
    }

    @Test fun aLeavingPageTakesNoTaps() {
        openNotebook()
        val row = rule.onAllNodesWithTag(Ids.NBK_OPEN_NOTE)[0]
        val at = row.fetchSemanticsNode().boundsInRoot.center
        leaveByBack()
        // An accessibility service acts on the node, a finger on what lies there.
        row.performSemanticsAction(SemanticsActions.OnClick)
        rule.onAllNodes(isRoot())[0].performTouchInput { click(at) }
        assertTrue("$sent", sent.none { it is Action.Nbk && it.v1 is NbkAction.OpenNote })
        restOfTheWay {}
        assertTrue("$sent", sent.none { it is Action.Nbk && it.v1 is NbkAction.OpenNote })
    }

    /** Once the page is gone nothing holds the view with the texts. */
    @Test fun nothingIsKeptAfterTheWayOut() {
        openNotebook()
        val view = WeakReference(state.value!!.nbk)
        leaveByBack()
        restOfTheWay {}
        rule.mainClock.autoAdvance = true
        // Compose and the test's own state let go of what they had before only when they are written again.
        val end = SystemClock.uptimeMillis() + WAIT_MS
        while (view.get() != null && SystemClock.uptimeMillis() < end) {
            rule.runOnUiThread { state.value = state.value!!.copy() }
            rule.waitForIdle()
            Runtime.getRuntime().gc()
            System.runFinalization()
            SystemClock.sleep(100)
        }
        assertNull("the view with the texts is still held", view.get())
    }

    /** The pages of writing at the root, with a shell that goes on to the review and sends as the real one does. */
    private fun openWriting(name: String, change: (ScreenViews) -> ScreenViews = { it }) {
        state.value = change(views(name))
        content = launchComposeAwaiting(
            rule, name, ready = { count(Ids.screen(state.value!!.ui.screen)) == 1 },
            content = { a ->
                a.enableEdgeToEdge()
                a.setContent { GraffitoTheme { GraffitoContent(state.value!!, { sent.add(it); answer(it) }, blockScreenshots = true) } }
            },
        )
        rule.waitUntil(WAIT_MS) { contentSecure() }
    }

    private fun answer(a: Action) {
        val now = state.value!!
        val empty = views("nbk-list")
        state.value = when ((a as? Action.Nbk)?.v1) {
            is NbkAction.ReviewNote -> now.copy(ui = now.ui.copy(screen = Route.NBK_REVIEW), nbkReview = views("nbk-review").nbkReview)
            is NbkAction.Send -> now.copy(ui = now.ui.copy(screen = Route.NBK_SENT), nbkReview = empty.nbkReview, nbkWrite = empty.nbkWrite, nbkSent = views("nbk-sent").nbkSent)
            is NbkAction.OpenNote -> now.copy(ui = now.ui.copy(screen = Route.NBK_NOTE_PAGE), nbkNotePage = views("nbk-note-page").nbkNotePage.let { page ->
                page.copy(note = now.nbk.notes.first { it.id == (a as Action.Nbk).v1.let { o -> (o as NbkAction.OpenNote).v1 } })
            })
            is NbkAction.WriteNote -> now.copy(ui = now.ui.copy(screen = Route.NBK_WRITE), nbkWrite = views("nbk-write-empty").nbkWrite)
            is NbkAction.Open -> now.copy(ui = now.ui.copy(screen = Route.NBK_NOTEBOOK))
            else -> if (a == BACK && now.ui.screen == Route.NBK_WRITE) now.copy(ui = now.ui.copy(screen = Route.NBK_NOTEBOOK), nbkWrite = empty.nbkWrite)
            else if (a == BACK && now.ui.screen == Route.NBK_NOTE_PAGE) now.copy(ui = now.ui.copy(screen = Route.NBK_NOTEBOOK), nbkNotePage = empty.nbkNotePage)
            else if (a == BACK && now.ui.screen == Route.NBK_NOTEBOOK) now.copy(ui = now.ui.copy(screen = Route.NBK_LIST)) else now
        }
    }

    private fun awaitPage(route: Route) {
        rule.waitUntil(WAIT_MS) { state.value!!.ui.screen == route && count(Ids.screen(route)) == 1 && com.byteapps.graffito.ui.screens.nbk.NBK_ROUTES.all { it == route || count(Ids.screen(it)) == 0 } }
        rule.waitForIdle()
    }

    private val notes = androidx.compose.ui.test.SemanticsMatcher.keyIsDefined(SemanticsProperties.IndexForKey)

    /** Back from a note is to the place in the list where it was tapped; a notebook that is opened anew begins at its newest note. */
    @Test fun backFromANoteIsToItsPlaceInTheList() {
        openWriting("nbk-notebook") { v -> v.copy(nbk = v.nbk.copy(notes = (0..5).flatMap { n -> v.nbk.notes.map { it.copy(id = "${it.id}-$n") } })) }
        val note = state.value!!.nbk.notes[20]
        val row = hasTestTag(Ids.NBK_OPEN_NOTE) and hasAnyAncestor(hasTestTag(Ids.nbkNote(note.id)))
        rule.onNode(notes).performScrollToNode(hasTestTag(Ids.nbkNote(note.id)))
        rule.onNode(notes).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, -333f) }
        rule.waitForIdle()
        val before = rule.onNode(row).fetchSemanticsNode().positionInRoot
        rule.onNode(row).settledClick(rule)
        awaitPage(Route.NBK_NOTE_PAGE)
        TestEnv.systemBack()
        awaitPage(Route.NBK_NOTEBOOK)
        val after = rule.onNode(row).fetchSemanticsNode().positionInRoot
        assertEquals("$before $after", before.y, after.y, 1.5f)
        // The place is for the way back from a note alone: from writing the page comes back at the top, where the new note is.
        rule.onNodeWithTag(Ids.NBK_WRITE_NOTE).settledClick(rule)
        awaitPage(Route.NBK_WRITE)
        TestEnv.systemBack()
        awaitPage(Route.NBK_NOTEBOOK)
        assertEquals("at the newest note after writing", 1, count(Ids.nbkNote(state.value!!.nbk.notes.first().id)))
        TestEnv.systemBack()
        awaitPage(Route.NBK_LIST)
        rule.onNode(hasTestTag(Ids.NBK_OPEN) and hasAnyAncestor(hasTestTag(Ids.nbkRow(state.value!!.nbk.number)))).settledClick(rule)
        awaitPage(Route.NBK_NOTEBOOK)
        assertEquals("at the newest note", 1, count(Ids.nbkNote(state.value!!.nbk.notes.first().id)))
    }

    /** Frame by frame from the list into a private note and back out of it. */
    @Test fun aPrivateNoteIsSecureUntilItIsGone() {
        // The notebook has no private text here, so the window is secure for the note alone.
        openWriting("nbk-note-page") { v -> v.copy(nbk = closed(v.nbk)) }
        val text = state.value!!.nbkNotePage.note.text
        assertTrue(shows(text) && contentSecure())
        rule.mainClock.autoAdvance = false
        TestEnv.systemBack()
        val end = SystemClock.uptimeMillis() + WAIT_MS
        while (BACK !in sent && SystemClock.uptimeMillis() < end) SystemClock.sleep(20)
        assertTrue("the note goes out with its text", contentFrames(text) > 1)
        assertFalse(shows(text))
        rule.mainClock.autoAdvance = true
        rule.waitUntil(WAIT_MS) { !contentSecure() }
        awaitPage(Route.NBK_NOTEBOOK)
    }

    private fun contentFrames(text: String): Int {
        var frames = 0
        repeat(60) { frame(); if (shows(text)) { frames++; assertTrue("frame $it shows the text and is not secure", contentSecure()) } }
        return frames
    }

    /** Frame by frame from the draft over the review to "Sent": no frame has the text in a window that can be captured. */
    @Test fun writingAndReviewingAreSecureUntilTheTextIsGone() {
        openWriting("nbk-write")
        val review = views("nbk-review").nbkReview
        val text = review.text.reveal()
        rule.mainClock.autoAdvance = false
        rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).performClick() // bare-click-ok: the clock of the test stands still
        assertTrue("the review shows the text", contentFrames(text) > 1)
        assertEquals(1, count(Ids.screen(Route.NBK_REVIEW)))
        rule.onNodeWithTag(Ids.NBK_SEND).performClick() // bare-click-ok: the clock of the test stands still
        repeat(4) { frame() }
        // The page that goes is asked to send again, as an accessibility service would.
        assertEquals(1, count(Ids.NBK_SEND))
        rule.onNodeWithTag(Ids.NBK_SEND).performSemanticsAction(SemanticsActions.OnClick)
        assertTrue("the review goes out with its text", contentFrames(text) > 1)
        assertFalse(shows(text))
        rule.mainClock.autoAdvance = true
        rule.waitUntil(WAIT_MS) { !contentSecure() }
        assertEquals(1, count(Ids.screen(Route.NBK_SENT)))
        assertEquals(listOf(Action.Nbk(NbkAction.ReviewNote), Action.Nbk(NbkAction.Send(review.id))), sent.toList())
    }

    /** A lock on the page, and in the middle of the way out of the review: one frame later nothing of it is drawn. */
    @Test fun aLockTakesTheReviewAtOnce() {
        for (onTheWay in listOf(false, true)) {
            openWriting("nbk-review")
            val text = state.value!!.nbkReview.text.reveal()
            assertTrue(shows(text))
            rule.mainClock.autoAdvance = false
            if (onTheWay) {
                rule.onNodeWithTag(Ids.NBK_SEND).performClick() // bare-click-ok: the clock of the test stands still
                repeat(4) { frame() }
                assertTrue("in the middle of the way out", shows(text))
            }
            rule.runOnUiThread { state.value = state.value!!.copy(nbk = views("nbk-notebook-locked").nbk, nbkReview = views("nbk-list").nbkReview) }
            repeat(2) { frame() }
            assertFalse("on the way: $onTheWay", shows(text))
            assertEquals(1, count(Ids.screen(Route.NBK_REVIEW)))
            rule.mainClock.autoAdvance = true
            rule.waitForIdle()
            content!!.close()
        }
    }

    /** Each sheet and question over a page with private text has a window of its own, which is secure too. */
    @Test fun whatLiesOverAPrivatePageIsSecure() {
        for ((name, open, shown) in listOf(
            Triple("nbk-write", "To", "Add address"), Triple("nbk-write", "Options", "Network fee"),
            Triple("nbk-write-no-longer-private", null, null), Triple("nbk-review-high-fee", null, null),
        )) {
            openWriting(name)
            if (open != null) rule.onNodeWithText(open).settledClick(rule)
            val what = shown?.takeIf { open != null } ?: state.value!!.let { if (it.ui.screen == Route.NBK_REVIEW) it.nbkReview.question.text else it.nbkWrite.question.text }
            val inDialog = hasText(what) and hasAnyAncestor(isDialog())
            rule.waitUntil(WAIT_MS) { rule.onAllNodes(inDialog).fetchSemanticsNodes().size == 1 }
            val root = rule.onNode(inDialog).fetchSemanticsNode().root as android.view.View
            assertFalse("$name $open is in the window of the page", root.rootView == activityRoot())
            val flags = (root.rootView.layoutParams as WindowManager.LayoutParams).flags
            assertTrue("$name $open", flags and WindowManager.LayoutParams.FLAG_SECURE != 0)
            content!!.close()
        }
    }

    private fun activityRoot(): android.view.View {
        var v: android.view.View? = null
        content!!.onActivity { v = it.window.decorView }
        return v!!
    }

    private companion object {
        val BACK: Action = Action.Ui(UiAction.NavBack)
        const val NOT_OPENED = "Not opened yet."
    }
}
