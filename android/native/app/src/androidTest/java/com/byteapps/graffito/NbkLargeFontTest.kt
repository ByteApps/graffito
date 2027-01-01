package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasSetTextAction
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import com.byteapps.graffito.ui.screens.DIALOG_TEXT_MORE
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule

/**
 * DESIGN.md, "Accessibility baseline": the pages of the new notebooks at 200% font in a 360 x 640 dp window. Each is
 * scrolled to its last element, and each of its enabled buttons is tapped and what it sends checked.
 */
abstract class NbkLargeFontTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    protected val s by lazy { NbkScreen(rule) }
    private var previousFontScale: String? = null

    @Before fun small() {
        previousFontScale = TestEnv.getSetting("system", "font_scale")
        TestEnv.shell("wm size 1080x1920")
        TestEnv.shell("wm density 480")
        TestEnv.setFontScale(2.0f)
    }

    @After fun restore() {
        s.close()
        TestEnv.shell("wm size reset")
        TestEnv.shell("wm density reset")
        TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    protected fun launch(v: NbkShown) = s.launch(v) { Math.abs(it.fontScale - 2.0f) < 0.01f && it.screenWidthDp == 360 }
    protected fun launch(name: String) = s.fixture(name).also { launch(it) }

    protected fun tag(t: String): SemanticsMatcher = hasTestTag(t)
    protected fun tagIn(t: String, ancestor: String) = hasTestTag(t) and hasAnyAncestor(hasTestTag(ancestor))
    protected fun inDialog(t: String) = hasTestTag(t) and hasAnyAncestor(isDialog())
    /** Inside a bottom sheet (its pane title says so, as [TextOverflowCheck] reads it). */
    protected fun inSheet() = hasAnyAncestor(SemanticsMatcher("a bottom sheet") {
        it.config.getOrNull(SemanticsProperties.PaneTitle)?.contains("Sheet", ignoreCase = true) == true
    })
    protected fun cancel() = hasText("Cancel") and hasAnyAncestor(isDialog())
    protected fun menu() = hasContentDescription("Notebook options")

    protected fun type(text: String) {
        rule.onNode(hasSetTextAction() and hasAnyAncestor(isDialog())).performTextInput(text)
        rule.waitForIdle()
    }

    protected fun dialogs() = rule.onAllNodes(isDialog()).fetchSemanticsNodes().size

    /** What the user opened goes with [ended], and does not come back by itself with [again]. */
    protected fun goesForGood(what: String, ended: NbkShown, again: NbkShown, shown: () -> Boolean) {
        assertTrue("$what is open", shown())
        s.show(ended)
        rule.waitUntil(WAIT_MS) { !shown() }
        s.clear()
        s.show(again)
        assertTrue("$what came back by itself", !shown())
        assertTrue("sent ${s.actions()}", s.actions().isEmpty())
    }

    /** DESIGN.md, "Dialogs": text longer than its room shows the arrow, and the arrow goes at the end of the text. */
    protected fun assertDialogScrollsWithItsArrow() {
        val arrow = tag(DIALOG_TEXT_MORE)
        assertEquals("the dialog is cut without a sign", 1, rule.onAllNodes(arrow, useUnmergedTree = true).fetchSemanticsNodes().size)
        val body = SemanticsMatcher.keyIsDefined(SemanticsProperties.VerticalScrollAxisRange) and hasAnyAncestor(isDialog())
        rule.onNode(body).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 100_000f) }
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(arrow, useUnmergedTree = true).fetchSemanticsNodes().isEmpty() }
    }

    /** At the end of the page, [last] is wholly in view and no floating button is over it. */
    protected fun assertLastIsFree(last: SemanticsMatcher, fab: String? = null) {
        s.reach(last)
        s.scrollToTheEnd()
        val node = rule.onNode(last, useUnmergedTree = true).fetchSemanticsNode()
        val shown = node.boundsInWindow
        assertTrue("the end of the last element is cut off: ${shown.height} of ${node.size.height}", node.positionInWindow.y + node.size.height <= shown.bottom + 1.5f)
        if (fab != null && s.count(fab) == 1) {
            val over = rule.onNodeWithTag(fab).fetchSemanticsNode().boundsInWindow
            assertTrue("$fab at $over covers the last element at $shown", !over.overlaps(shown))
        }
    }
}
