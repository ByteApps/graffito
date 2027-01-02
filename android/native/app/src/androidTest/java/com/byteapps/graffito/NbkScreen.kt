package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.LocalSaveableStateRegistry
import androidx.compose.runtime.saveable.SaveableStateRegistry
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
import com.byteapps.graffito.ui.LocalOverlaySecurity
import com.byteapps.graffito.ui.OverlaySecurity
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.screens.nbk.NbkCardViews
import com.byteapps.graffito.ui.screens.nbk.NbkScreens
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.Assert.assertEquals
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAddBitcoinView
import uniffi.graffito_shell.NbkContactsView
import uniffi.graffito_shell.NbkFasterView
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkNoteView
import uniffi.graffito_shell.NbkReviewView
import uniffi.graffito_shell.NbkSentView
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWriteView
import uniffi.graffito_shell.Route

/** What a fixture of the new notebooks shows. */
data class NbkShown(
    val route: Route, val list: NbkListView, val notebook: NbkView, val add: NbkAddBitcoinView, val status: String,
    val write: NbkWriteView, val contacts: NbkContactsView, val review: NbkReviewView, val sent: NbkSentView, val faster: NbkFasterView,
    val cards: NbkCardViews, val note: NbkNoteView, val leaving: Boolean = false,
)

/** The fixtures of the new notebooks on their pages, with what the page sends kept. For the Nbk* tests. */
class NbkScreen(private val rule: ComposeTestRule) {
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private val state = mutableStateOf<NbkShown?>(null)
    private val sent = CopyOnWriteArrayList<Action>()
    val shared = CopyOnWriteArrayList<String>()
    private var secure: SecureWindow? = null
    private val place = com.byteapps.graffito.ui.screens.nbk.NbkListPlace()

    fun fixture(name: String): NbkShown {
        val app = GraffitoApp.newFixture(name)
        return NbkShown(app.ui().screen, app.nbkList(), app.nbk(), app.nbkAddBitcoin(), app.ui().status, app.nbkWrite(), app.nbkContacts(), app.nbkReview(), app.nbkSent(), app.nbkFaster(),
            NbkCardViews(app.nbkOwnCard(), app.nbkRecordCard(), app.nbkCardSettings(), app.nbkStepReview(), app.nbkAddContact(), app.nbkContact(), app.nbkCompare(), app.nbkReceivedSats(), app.nbkClose(), app.nbkBitcoin()), app.nbkNotePage(),
        ).also { app.close() }
    }

    /** [blocking]: bind the capture holder to the window with "Block screenshots" on, which makes a private page black.
     * [overlays]: the rule for a window over it. */
    fun launch(shown: NbkShown, blocking: Boolean = false, overlays: OverlaySecurity = OverlaySecurity(), configured: (android.content.res.Configuration) -> Boolean = { true }) {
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
                        val had = activity.value
                        if (had != null) state.value?.let { v ->
                            val saved = remember { SaveableStateRegistry(had) { true }.also { registry = it } }
                            androidx.compose.runtime.key(v.route) { CompositionLocalProvider(LocalSaveableStateRegistry provides saved, LocalOverlaySecurity provides overlays) {
                                NbkScreens(
                                    v.route, v.status, v.list, v.notebook, v.add, v.write, v.contacts, v.review, v.sent, v.faster, v.cards, v.note, place, { sent.add(it) }, holder,
                                    onShare = { shared.add(it) }, leaving = v.leaving,
                                )
                            } }
                        }
                    }
                }
            },
        )
        rule.waitForIdle()
    }

    /** What the activity before this one saved; `null` between the two. */
    private val activity = mutableStateOf<Map<String, List<Any?>>?>(emptyMap())
    private var registry: SaveableStateRegistry? = null

    /** The page anew, as after a rotation: only what was saved is taken over. Says what was saved. */
    fun rotate(): String {
        var saved = emptyMap<String, List<Any?>>()
        // A sheet and a dialog are saved by the activity itself.
        val overlays = android.os.Bundle()
        scenario!!.onActivity {
            androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().callActivityOnSaveInstanceState(it, overlays)
            // Saving takes the activity out of front, and nothing would be composed any more.
            (it.lifecycle as androidx.lifecycle.LifecycleRegistry).currentState = androidx.lifecycle.Lifecycle.State.RESUMED
        }
        rule.runOnUiThread { saved = registry!!.performSave(); activity.value = null }
        rule.waitForIdle()
        rule.runOnUiThread { activity.value = saved }
        rule.waitForIdle()
        return written(saved) + "\n" + inParcel(overlays)
    }

    /** The bytes that Android keeps, as the UTF-16 that strings are in there. */
    private fun inParcel(b: android.os.Bundle): String {
        val parcel = android.os.Parcel.obtain()
        try { parcel.writeBundle(b); return String(parcel.marshall(), Charsets.UTF_16LE) } finally { parcel.recycle() }
    }

    /** Each value of what was saved, also of a state or a list inside it: a `toString` of the whole can be a mere object id. */
    private fun written(v: Any?): String = when (v) {
        is Map<*, *> -> v.entries.joinToString("\n") { written(it.value) }
        is Iterable<*> -> v.joinToString("\n") { written(it) }
        is Array<*> -> v.joinToString("\n") { written(it) }
        is androidx.compose.runtime.State<*> -> written(v.value)
        else -> v.toString()
    }

    /** Another view, on the main thread, without waiting for it to be drawn. */
    fun set(shown: NbkShown) { state.value = shown }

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

    /** Takes the keyboard away, if typing brought it: it comes at its own time, and the page has another height with it. */
    fun hideKeyboard() {
        scenario!!.onActivity {
            androidx.core.view.WindowCompat.getInsetsController(it.window, it.window.decorView).hide(androidx.core.view.WindowInsetsCompat.Type.ime())
        }
        rule.waitUntil(WAIT_MS) { !TestEnv.keyboardShown() }
        rule.waitForIdle()
    }

    /** Waits until the keyboard is up for the field that was entered, and stands still. Needs `show_ime_with_hard_keyboard`. */
    fun awaitKeyboard() {
        var last = -1
        rule.waitUntil(15_000) {
            var ime = 0
            var window = 0
            scenario!!.onActivity {
                androidx.core.view.WindowCompat.getInsetsController(it.window, it.window.decorView).show(androidx.core.view.WindowInsetsCompat.Type.ime())
                ime = androidx.core.view.ViewCompat.getRootWindowInsets(it.window.decorView)?.getInsets(androidx.core.view.WindowInsetsCompat.Type.ime())?.bottom ?: 0
                window = it.window.decorView.height
            }
            (ime > window * 0.3 && ime == last).also { last = ime; if (!it) Thread.sleep(250) }
        }
        rule.waitForIdle()
    }

    /** The app goes out of sight, and comes back. */
    fun leaveTheApp() {
        scenario!!.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
        scenario!!.moveToState(androidx.lifecycle.Lifecycle.State.RESUMED)
        rule.waitForIdle()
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
        val fabs = listOf(Ids.NBK_WRITE_NOTE, Ids.NBK_CREATE, Ids.NBK_ADD_CONTACT_CARD).filter { count(it) == 1 }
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
