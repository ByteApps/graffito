package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.screens.isAddressLabel
import com.byteapps.graffito.ui.screens.shortAddress
import com.byteapps.graffito.ui.screens.shortAddressCompact
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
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

    private var direct: ActivityScenario<ComponentActivity>? = null

    @After fun tearDown() {
        scenario?.close()
        direct?.close()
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

    /** The fee and unlock cost chips of the compose sheets (windows of their own too) wrap at the largest font. */
    @Test fun theChipsOfTheComposeSheetsKeepAGapWhenTheyWrap() {
        previousFontScale = TestEnv.getSetting("system", "font_scale")
        saved = true
        TestEnv.shell("settings put system font_scale 2.0")
        val v = GraffitoApp.newFixture("compose").let { ScreenViews.of(it).also { _ -> it.close() } }
        fun sheet(kind: String) = v.copy(compose = v.compose.copy(sheetKind = kind, cardOpen = false, composeSending = false, pqPassphraseEnabled = true))
        val views = mutableStateOf(sheet("fee"))
        fun up(tag: String, n: Int) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size == n
        direct = launchComposeAwaiting(
            rule, "the fee sheet at the largest font",
            configApplied = { Math.abs(it.resources.configuration.fontScale - 2.0f) < 0.01f },
            ready = { up(Ids.SET_FEE_TIER, 4) },
            content = { a -> a.setContent { GraffitoTheme { GraffitoContent(views.value, {}) } } },
        )
        rule.waitForIdle()
        rule.assertWrappedChipsHaveAGap(Ids.SET_FEE_TIER, listOf("Economy", "Normal", "Fast", "Custom"))
        views.value = sheet("passphrase")
        rule.waitUntil(10_000) { up(Ids.SET_PW_COST, 3) }
        rule.waitForIdle()
        rule.assertWrappedChipsHaveAGap(Ids.SET_PW_COST, listOf("Standard", "Strong", "Maximum"))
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
