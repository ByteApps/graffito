package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.SecureWindow
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicInteger
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.UiAction

/** The Google backup fixtures on the real content, with what the screen sends kept. For the GoogleBackup* tests. */
class BackupScreen(private val rule: ComposeTestRule) {
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private val state = mutableStateOf<ScreenViews?>(null)
    private val sent = CopyOnWriteArrayList<Action>()
    /** Taps on "Set screen lock": the phone's own setting is not opened. */
    val lockTaps = AtomicInteger()

    fun close() { scenario?.close(); scenario = null }

    fun fixture(name: String): ScreenViews = GraffitoApp.newFixture(name).let { ScreenViews.of(it).also { _ -> it.close() } }

    /** Starts on [views]; [configured] is what the activity's configuration must say first. */
    fun launch(views: ScreenViews, configured: (android.content.res.Configuration) -> Boolean = { true }) {
        close()
        sent.clear() // what the screen before sent is not this one's
        state.value = views
        val tag = Ids.screen(views.ui.screen)
        scenario = launchComposeAwaiting(
            rule, "the Google backup screen $tag",
            configApplied = { configured(it.resources.configuration) },
            ready = { count(tag) == 1 },
            content = { a ->
                a.enableEdgeToEdge()
                a.setContent {
                    GraffitoTheme {
                        state.value?.let { GraffitoContent(it, sent::add, secureWindow = SecureWindow(), openScreenLock = { lockTaps.incrementAndGet(); true }) }
                    }
                }
            },
        )
        rule.waitForIdle()
    }

    /** The same screen with other views, as after a publish. */
    fun show(views: ScreenViews) {
        state.value = views
        rule.waitUntil(WAIT_MS) { count(Ids.screen(views.ui.screen)) == 1 }
        rule.waitForIdle()
    }

    fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    fun actions(): List<Action> = sent.filterNot { it is Action.Ui && it.v1 is UiAction.SecureScreenChanged }

    /** Taps the one enabled node [tag] (with [text]) and wants exactly [want] sent for it; null: nothing. */
    fun tap(tag: String, want: Action?, text: String? = null) {
        val node = (hasTestTag(tag) and isEnabled()).let { if (text == null) it else it and hasText(text) }
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(node).fetchSemanticsNodes().size == 1 }
        sent.clear()
        rule.onNode(node).settledClick(rule)
        if (want != null) rule.waitUntil(WAIT_MS) { actions().isNotEmpty() }
        rule.waitForIdle()
        assertEquals("$tag ${text.orEmpty()}", listOfNotNull(want), actions())
    }

    fun tapSetScreenLock() {
        val before = lockTaps.get()
        tap(Ids.SET_SCREEN_LOCK, null)
        assertEquals("one tap opens the setting once", before + 1, lockTaps.get())
    }

    /** What [step] makes the screen send, once the system had time to act on it. */
    fun sentBy(want: List<Action>, step: () -> Unit) {
        sent.clear()
        step()
        if (want.isNotEmpty()) rule.waitUntil(WAIT_MS) { actions().isNotEmpty() } else Thread.sleep(1_000)
        rule.waitForIdle()
        assertEquals(want, actions())
    }

    /**
     * Scrolls the one scrolling body in [root] to its end and checks that it got there, with room to read, and that
     * [last] ends inside it.
     */
    fun scrollToTheEnd(root: String, last: String) {
        // By its range: a one-line text field has a scroll action too.
        val body = rule.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange) and hasAnyAncestor(hasTestTag(root)))
        body.performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 100_000f) }
        rule.waitForIdle()
        val range = { body.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange] }
        rule.waitUntil(WAIT_MS) { range().value() >= range().maxValue() }
        val view = body.fetchSemanticsNode().boundsInWindow
        val density = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
        assertTrue("$root leaves ${view.height / density} dp to read", view.height / density >= 48.dp.value)
        val text = rule.onNode(hasText(last) and hasAnyAncestor(hasTestTag(root)), useUnmergedTree = true).fetchSemanticsNode()
        val end = text.positionInWindow.y + text.size.height
        assertTrue("$root: \"$last\" ends at $end, the body at ${view.bottom}", end <= view.bottom + 1f)
    }

    fun assertTagShown(tag: String) = rule.onNodeWithTag(tag).fetchSemanticsNode().let { assertTrue("$tag is in view", it.boundsInWindow.height > 0f) }
}

/** The bodies and titles that a test looks for by their words. */
internal const val BACKUP_LABEL = "Back up to your Google Account"
