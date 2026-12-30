package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasAnyDescendant
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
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

    /**
     * Closes the screen, its keyboard first: a keyboard still up when its activity goes leaves its own back handler with
     * the next window, which then takes that window's first Back (the log says `ImeBackAnimationController`).
     */
    fun close() {
        if (scenario != null && TestEnv.keyboardShown()) {
            TestEnv.systemBack()
            awaitKeyboardGone()
        }
        scenario?.close()
        scenario = null
    }

    fun awaitKeyboardGone() = rule.waitUntil(WAIT_MS) { !TestEnv.keyboardShown() }

    /** Where the switch is on the page, to the pixel, wherever the page is scrolled to: the row, and the title in it. */
    fun switchPlaces() = listOf(
        rule.onNodeWithTag(Ids.SET_CLOUD_BACKUP), rule.onNodeWithText(BACKUP_LABEL, useUnmergedTree = true),
    ).map { it.fetchSemanticsNode().positionInRoot }

    /**
     * Shows "Checking Google backup…" and then every other state of the same page, at the top and with the switch
     * scrolled into view: neither the row nor its title moves.
     */
    fun assertTheSwitchStays(first: String, others: List<String>) {
        val checking = fixture("backup-words-google-checking").ui
        val before = fixture(first).let {
            it.copy(ui = it.ui.copy(cloudBackupNote = checking.cloudBackupNote, cloudBackupInfo = "", icloudEnabled = checking.icloudEnabled, icloudBackup = checking.icloudBackup, cloudBackupRemoving = false))
        }
        for (scrolled in listOf(false, true)) for (name in others) {
            show(before)
            if (scrolled) rule.onNodeWithTag(Ids.SET_CLOUD_BACKUP).performScrollTo()
            rule.waitForIdle()
            val places = switchPlaces()
            show(fixture(name))
            assertEquals("$name, scrolled: $scrolled", places, switchPlaces())
        }
    }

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
    fun scrollToTheEnd(root: String, last: String) = scrollToTheEnd(hasTestTag(root), last)

    fun scrollToTheEnd(root: SemanticsMatcher, last: String) {
        // By its range: a one-line text field has a scroll action too.
        val body = rule.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange) and hasAnyAncestor(root))
        body.performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 100_000f) }
        rule.waitForIdle()
        val range = { body.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange] }
        rule.waitUntil(WAIT_MS) { range().value() >= range().maxValue() }
        val view = body.fetchSemanticsNode().boundsInWindow
        val density = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
        assertTrue("${root.description} leaves ${view.height / density} dp to read", view.height / density >= 48.dp.value)
        val text = rule.onNode(hasText(last) and hasAnyAncestor(root), useUnmergedTree = true).fetchSemanticsNode()
        val end = text.positionInWindow.y + text.size.height
        assertTrue("${root.description}: \"$last\" ends at $end, the body at ${view.bottom}", end <= view.bottom + 1f)
    }

    /**
     * Scrolls the page until [tag] ends where the page does, or higher up at the top of the page, and checks that the page ends above the pinned status line:
     * all of the row's end can be read, however small the page is under a large title and over a long line.
     */
    fun assertEndsAboveTheStatus(tag: String) {
        // By the row in it: the status line scrolls in itself too.
        val page = rule.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange) and hasAnyDescendant(hasTestTag(tag)))
        val row = { rule.onNodeWithTag(tag).fetchSemanticsNode() }
        val end = { row().let { it.positionInWindow.y + it.size.height } }
        val bottom = { page.fetchSemanticsNode().boundsInWindow.bottom }
        val at = { page.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].value() }
        // Measured again after each step: a large title that folds takes a part of it. A row that ends higher up on a page
        // that is at its top stays there: all of it is in sight.
        for (step in 1..5) {
            val by = end() - bottom()
            if (Math.abs(by) <= 1.5f || (by < 0f && at() <= 0f)) break
            page.performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, by) }
            rule.waitForIdle()
        }
        val status = rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode().boundsInWindow
        assertTrue("$tag ends at ${end()}, the page at ${bottom()}, scrolled by ${at()}, the status line starts at ${status.top}", end() <= bottom() + 1.5f && bottom() <= status.top)
        val shown = row().boundsInWindow
        assertEquals("the end of $tag is in sight", end(), shown.bottom, 1.5f)
        val density = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
        assertTrue("$tag shows ${shown.height / density} dp", shown.height / density >= 48.dp.value)
    }

    /** The dialog with the detail of the switch, by its hint. It has no id of its own. */
    fun openBackupInfo() {
        rule.onNode(hasContentDescription("More about Google backup")).performScrollTo()
        rule.onNode(hasContentDescription("More about Google backup")).settledClick(rule)
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasScrollAction() and hasAnyAncestor(isDialog())).fetchSemanticsNodes().size == 1 }
    }

    /** All of [text] is in sight: nothing around it cuts it off. */
    fun assertWhollyShown(text: String) {
        val node = rule.onNodeWithText(text, useUnmergedTree = true).fetchSemanticsNode()
        assertEquals("all of \"$text\" is in sight", node.size.height.toFloat(), node.boundsInWindow.height, 1f)
    }

    fun assertTagShown(tag: String) = rule.onNodeWithTag(tag).fetchSemanticsNode().let { assertTrue("$tag is in view", it.boundsInWindow.height > 0f) }
}

/** The bodies and titles that a test looks for by their words. */
internal const val BACKUP_LABEL = "Back up to your Google Account"

/** What the question before an erase adds where a copy may be in the backup, by its paragraphs. */
internal val RESET_WITH_A_COPY = listOf(
    "Keep Graffito installed until Welcome no longer says it's removing the key. Graffito removes this key's copy from this phone's Google backup if it can; the online copy goes with the phone's next backup. A copy Graffito can't read stays, and so does the copy of a saved key that doesn't open.",
    "Your notes and funds stay on the chain. Import the same key to get them back.",
)

/** A shell text's paragraphs, each a text of its own on the screen. */
internal fun paragraphs(text: String) = text.split("\n\n")

internal val WORDS_SWITCHES = listOf("on", "no-lock", "not-ready").map { "backup-words-google-$it" }
internal val IMPORT_SWITCHES = listOf("no-play-services", "off", "not-ready").map { "import-google-$it" }
internal val SETTINGS_SWITCHES = listOf(
    "on", "on-no-play-services", "on-not-ready", "off", "off-no-lock", "off-not-ready", "copy-from-before", "saving", "removing", "removing-unknown",
    "removing-no-lock", "removed", "different-key", "unreadable",
).map { "settings-google-$it" }
