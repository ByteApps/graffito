package com.byteapps.graffito

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextInput
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/**
 * The keyboard height must be taken off a screen's body once, not twice. A pinned bottom bar that rides above the
 * keyboard (`imePadding`) already puts the keyboard into the Scaffold's content padding, so a body that pads for the
 * keyboard again has no height left and its children are dropped: on a Pixel 11 Pro XL the Compose note field
 * vanished while typing. Runs the real (edge-to-edge) MainActivity with the soft keyboard forced on.
 *
 * UNVERIFIED: written without a Gradle/emulator run.
 */
class KeyboardInsetsTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var previousHardKeyboardIme: String? = null

    @Before fun forceSoftKeyboard() {
        previousHardKeyboardIme = TestEnv.getSetting("secure", "show_ime_with_hard_keyboard")
        TestEnv.record("pre show_ime_with_hard_keyboard=$previousHardKeyboardIme")
        TestEnv.shell("settings put secure show_ime_with_hard_keyboard 1")
    }

    @After fun restore() {
        scenario?.close()
        TestEnv.restoreSetting("secure", "show_ime_with_hard_keyboard", previousHardKeyboardIme)
    }

    private fun launch(fixture: String) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s -> s.onActivity { model = it.model } }
        rule.waitUntil(10_000) { model.ready.value }
    }

    private fun imeBottomInset(): Int {
        var inset = 0
        scenario!!.onActivity {
            inset = ViewCompat.getRootWindowInsets(it.window.decorView)?.getInsets(WindowInsetsCompat.Type.ime())?.bottom ?: 0
        }
        return inset
    }

    /** Focus [tag], type, wait for the keyboard, and require the field to be on screen above it. */
    private fun fieldStaysAboveKeyboard(tag: String) {
        rule.onNodeWithTag(tag).settledClick(rule)
        rule.onNodeWithTag(tag).performTextInput("abc")
        rule.waitUntil(10_000) { var v = false; scenario!!.onActivity { v = TestEnv.imeVisible(it) }; v }
        // Let the keyboard animation finish: the inset is stable across two reads.
        var last = -1
        rule.waitUntil(5_000) { val now = imeBottomInset(); val same = now == last && now > 0; last = now; same }
        rule.waitForIdle()

        val ime = imeBottomInset()
        assertTrue("the keyboard has a height", ime > 0)
        val node = rule.onNodeWithTag(tag)
        node.assertExists("$tag must stay composed while the keyboard is up")
        node.assertIsDisplayed()
        val b = node.fetchSemanticsNode().boundsInRoot
        val rootHeight = node.fetchSemanticsNode().layoutInfo.coordinates.let {
            var c = it; while (c.parentLayoutCoordinates != null) c = c.parentLayoutCoordinates!!; c.size.height
        }
        assertTrue("$tag has positive height (was ${b.height})", b.height > 0f)
        assertTrue("$tag bottom ${b.bottom} is above the keyboard top ${rootHeight - ime}", b.bottom <= rootHeight - ime + 1f)
    }

    /**
     * The compose fixtures show no "not enough funds" notice, so the bar here is the plain one; the double count did
     * not depend on the bar's height (the keyboard alone, 906 px, was subtracted twice).
     */
    @Test fun composeNoteFieldStaysAboveTheKeyboardPublic() {
        launch("compose-public")
        fieldStaysAboveKeyboard(Ids.COMPOSE_TEXT)
    }

    @Test fun composeNoteFieldStaysAboveTheKeyboardPrivate() {
        launch("compose")
        fieldStaysAboveKeyboard(Ids.COMPOSE_TEXT)
    }

    /** Quiz: a pinned Verify bar plus word fields in the body. */
    @Test fun quizWordFieldStaysAboveTheKeyboard() {
        launch("quiz")
        fieldStaysAboveKeyboard(Ids.QUIZ_WORD_1)
    }
}
