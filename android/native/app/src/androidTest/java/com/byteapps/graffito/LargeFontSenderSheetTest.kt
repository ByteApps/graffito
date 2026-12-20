package com.byteapps.graffito

import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.screens.isAddressLabel
import com.byteapps.graffito.ui.screens.shortAddress
import com.byteapps.graffito.ui.screens.shortAddressCompact
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * A shortened address is never ellipsized a second time in the sender sheet. On the real activity
 * with the system's own font scale (a dialog window re-reads the density from the system, so a
 * test-side override would not reach it): the sheet shows the 6 + "…" + 4 form from scale 1.3 up and
 * the standard short form below it, each whole on one line.
 */
class LargeFontSenderSheetTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var previousFontScale: String? = null
    private var saved = false

    @After fun tearDown() {
        scenario?.close()
        if (saved) TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private fun launchAt(scale: Float) {
        previousFontScale = TestEnv.getSetting("system", "font_scale")
        saved = true
        TestEnv.shell("settings put system font_scale $scale")
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent("home-only-filter")).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: waits on model.ready, not a tag
        rule.waitUntil(10_000) { model.ready.value }
        var got = 0f
        scenario!!.onActivity { got = it.resources.configuration.fontScale }
        assertEquals(scale, got, 0.01f)
        rule.onNodeWithTag(Ids.screen(Route.HOME)).assertIsDisplayed()
    }

    private fun addressKey(): String =
        model.views.value!!.ui.senders.first { isAddressLabel(it.label, it.key) }.key

    /** The row's own layout: true when its text was cut with an ellipsis or wrapped. */
    private fun cut(text: String): Boolean {
        rule.waitUntil(10_000) { rule.onAllNodesWithText(text, useUnmergedTree = true).fetchSemanticsNodes().size == 1 }
        val node = rule.onNodeWithText(text, useUnmergedTree = true).fetchSemanticsNode()
        val results = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
        check(node.config[androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult].action!!(results))
        val r = results.first()
        return r.isLineEllipsized(0) || r.lineCount > 1
    }

    @Test fun compactFormIsSixDotsFour() {
        assertEquals("bcrt1p…6wkm", shortAddressCompact("bcrt1pvwabcdefghijkl6wkm"))
        assertEquals("short", shortAddressCompact("short"))
    }

    @Test fun addressRowIsShownWholeAtTheLargestFont() {
        launchAt(2.0f)
        assertFalse("the shortened address is cut a second time", cut(shortAddressCompact(addressKey())))
    }

    @Test fun addressRowKeepsTheLongerFormAtNormalFont() {
        launchAt(1.0f)
        assertFalse(cut(shortAddress(addressKey())))
    }
}
