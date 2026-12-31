package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.unit.dp
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.nbk.NbkScreens
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.Assert.assertEquals
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAddBitcoinView
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.Route

/** What a fixture of the new notebooks shows. */
data class NbkShown(val route: Route, val list: NbkListView, val notebook: NbkView, val add: NbkAddBitcoinView, val status: String = "")

/** The fixtures of the new notebooks on their pages, with what the page sends kept. For the Nbk* tests. */
class NbkScreen(private val rule: ComposeTestRule) {
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private val state = mutableStateOf<NbkShown?>(null)
    private val sent = CopyOnWriteArrayList<Action>()
    val shared = CopyOnWriteArrayList<String>()
    private var secure: SecureWindow? = null

    fun fixture(name: String): NbkShown {
        val app = GraffitoApp.newFixture(name)
        return NbkShown(app.ui().screen, app.nbkList(), app.nbk(), app.nbkAddBitcoin(), app.ui().status).also { app.close() }
    }

    /** [blocking]: bind the capture holder to the window with "Block screenshots" on, which makes a private page black. */
    fun launch(shown: NbkShown, blocking: Boolean = false, configured: (android.content.res.Configuration) -> Boolean = { true }) {
        close()
        sent.clear()
        state.value = shown
        val tag = Ids.screen(shown.route)
        scenario = launchComposeAwaiting(
            rule, "the page $tag",
            configApplied = { configured(it.resources.configuration) },
            ready = { count(tag) == 1 },
            content = { a ->
                a.enableEdgeToEdge()
                val holder = SecureWindow().also { secure = it }
                if (blocking) { holder.bind(a.window); holder.setBlocking(true) }
                a.setContent {
                    GraffitoTheme {
                        state.value?.let { v ->
                            androidx.compose.runtime.key(v.route) {
                                NbkScreens(v.route, v.status, v.list, v.notebook, v.add, { sent.add(it) }, holder, onShare = { shared.add(it) })
                            }
                        }
                    }
                }
            },
        )
        rule.waitForIdle()
    }

    /** The same page with another view. */
    fun show(shown: NbkShown) {
        rule.runOnUiThread { state.value = shown }
        rule.waitForIdle()
    }

    fun close() {
        if (scenario != null && TestEnv.keyboardShown()) {
            TestEnv.systemBack()
            rule.waitUntil(WAIT_MS) { !TestEnv.keyboardShown() }
        }
        scenario?.close()
        scenario = null
    }

    /** Whether the window is kept out of screenshots now; read on the main thread. */
    fun isSecure(): Boolean {
        var on = false
        scenario!!.onActivity { on = secure!!.isSecure() }
        return on
    }

    /** How many lines the one Text that is [text] is laid out in. */
    fun lines(text: String): Int = laidOut(text).lineCount

    /** What stands on the first line of the one Text that is [text]. */
    fun firstLine(text: String): String = text.substring(0, laidOut(text).getLineEnd(0)).trim()

    private fun laidOut(text: String): androidx.compose.ui.text.TextLayoutResult {
        reach(androidx.compose.ui.test.hasText(text))
        val results = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
        rule.onNode(androidx.compose.ui.test.hasText(text), useUnmergedTree = true).performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(results) }
        return results.single()
    }

    fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    fun actions(): List<Action> = sent.toList()

    fun clear() = sent.clear()

    private val lazyList = SemanticsMatcher.keyIsDefined(SemanticsProperties.IndexForKey)

    private fun inList(n: SemanticsNode) = generateSequence(n.parent) { it.parent }.any { SemanticsProperties.IndexForKey in it.config }

    /**
     * Brings [matcher] into the lazy list, the one that scrolls items into being (the pinned status and a dialog's body
     * scroll too). A node of the list is asked for even when it is there already: an item composed ahead of time has no
     * place yet, and scrolling to it from where it seems to be goes anywhere.
     */
    fun reach(matcher: SemanticsMatcher) {
        val found = rule.onAllNodes(matcher).fetchSemanticsNodes()
        if (found.size == 1 && !inList(found[0])) return
        if (rule.onAllNodes(lazyList).fetchSemanticsNodes().size != 1) return
        try { rule.onNode(lazyList).performScrollToNode(matcher) } catch (e: AssertionError) { /* not in the list */ }
        rule.waitForIdle()
    }

    /** Taps the one enabled node that matches. */
    fun press(matcher: SemanticsMatcher) {
        reach(matcher)
        val node = matcher and isEnabled()
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(node).fetchSemanticsNodes().size == 1 }
        intoTheClear(node)
        rule.onNode(node).settledClick(rule)
        rule.waitForIdle()
    }

    /**
     * A touch goes to the middle of a node, wherever that is: a node of the list is scrolled until its middle is in the
     * list and above the floating button, where the user would tap it.
     */
    private fun intoTheClear(node: SemanticsMatcher) {
        repeat(4) {
            val n = rule.onNode(node).fetchSemanticsNode()
            if (!inList(n)) return
            val view = rule.onNode(lazyList).fetchSemanticsNode().boundsInRoot
            val bottom = clearBottom()
            val middle = n.positionInRoot.y + n.size.height / 2f
            if (middle > view.top + 8f && middle < bottom - 8f) return
            rule.onNode(lazyList).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, middle - (view.top + bottom) / 2f) }
            rule.waitForIdle()
        }
    }

    /** The lower end of what is in the list and above the floating button. */
    private fun clearBottom(): Float {
        val fabs = listOf(Ids.NBK_WRITE_NOTE, Ids.NBK_CREATE).filter { count(it) == 1 }
        val tops = fabs.map { rule.onAllNodesWithTag(it)[0].fetchSemanticsNode().boundsInRoot.top }
        return (tops + rule.onNode(lazyList).fetchSemanticsNode().boundsInRoot.bottom).min()
    }

    /** Scrolls the list until [last], the last text of a card, stands at the lower end, with the edge of its card. */
    fun scrollToTheEndOf(last: SemanticsMatcher) {
        reach(last)
        val node = rule.onNode(last).fetchSemanticsNode()
        val edge = with(node.layoutInfo.density) { 24.dp.toPx() }
        val by = node.positionInRoot.y + node.size.height + edge - clearBottom()
        rule.onNode(lazyList).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, by) }
        rule.waitForIdle()
    }

    /** Where a node and the floating button are, for the message of a tap that sent nothing. */
    private fun where(node: SemanticsMatcher): String {
        val at = rule.onAllNodes(node).fetchSemanticsNodes().map { "${it.positionInRoot} ${it.size} shown ${it.boundsInRoot}" }
        val fabs = listOf(Ids.NBK_WRITE_NOTE, Ids.NBK_CREATE).filter { count(it) == 1 }.map { rule.onAllNodesWithTag(it)[0].fetchSemanticsNode().boundsInRoot }
        return "node $at, floating button $fabs, sent ${actions()}"
    }

    /** [press], and exactly [want] is sent for it; nothing for none. */
    fun tap(matcher: SemanticsMatcher, vararg want: NbkAction) = tapSending(matcher, *want.map { Action.Nbk(it) }.toTypedArray())

    fun tapSending(matcher: SemanticsMatcher, vararg want: Action) {
        sent.clear()
        press(matcher)
        if (want.isNotEmpty()) {
            try {
                rule.waitUntil(WAIT_MS) { sent.isNotEmpty() }
            } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
                throw AssertionError("nothing was sent for ${matcher.description}: ${where(matcher)}", e)
            }
        }
        assertEquals("${matcher.description}: ${where(matcher)}", want.toList(), actions())
    }

    /** Scrolls every scrolling body to its end. True: something moved. */
    fun scrollToTheEnd(): Boolean {
        var moved = false
        val bodies = SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange)
        for (i in 0 until rule.onAllNodes(bodies).fetchSemanticsNodes().size) {
            for (step in 1..30) {
                val node = rule.onAllNodes(bodies)[i]
                val range = node.fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange]
                if (step > 1 && range.value() >= range.maxValue()) break
                val before = range.value()
                node.performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 4000f) }
                rule.waitForIdle()
                if (rule.onAllNodes(bodies)[i].fetchSemanticsNode().config[SemanticsProperties.VerticalScrollAxisRange].value() != before) moved = true
            }
        }
        return moved
    }
}

/** A message as long as the longest that the shell has for a list. */
const val LONG_STATUS = "The last change could not be saved. The list may show an older state until the next refresh, and what you see here may be out of date. Pull down to try again."
