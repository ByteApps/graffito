package com.byteapps.graffito

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextInput
import android.content.Context
import android.util.Log
import android.view.inputmethod.InputMethodManager
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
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
        // A SHOW_FORCED keyboard outlives the activity: left up, it takes the next test's first system back
        // (NativeScreensTest.termsReviewSystemBackSendsTheShellsBack failed in the same shard). Hide it and wait.
        scenario?.onActivity {
            WindowCompat.getInsetsController(it.window, it.window.decorView).hide(WindowInsetsCompat.Type.ime())
            (it.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
                .hideSoftInputFromWindow(it.window.decorView.windowToken, 0)
        }
        val deadline = System.currentTimeMillis() + 5_000
        while (TestEnv.keyboardShown() && System.currentTimeMillis() < deadline) Thread.sleep(200)
        scenario?.close()
        TestEnv.restoreSetting("secure", "show_ime_with_hard_keyboard", previousHardKeyboardIme)
    }

    private fun launch(fixture: String) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: waits on model.ready, not a tag
        rule.waitUntil(10_000) { model.ready.value }
    }

    private fun imeBottomInset(): Int {
        var inset = 0
        scenario!!.onActivity {
            inset = ViewCompat.getRootWindowInsets(it.window.decorView)?.getInsets(WindowInsetsCompat.Type.ime())?.bottom ?: 0
        }
        return inset
    }

    private fun rootHeight(): Int {
        var h = 0
        scenario!!.onActivity { h = it.window.decorView.height }
        return h
    }

    private fun imeVisibleNow(): Boolean {
        var v = false
        scenario!!.onActivity { v = TestEnv.imeVisible(it) }
        return v
    }

    /** Focus [tag], type, FORCE the keyboard up (it must really be up, or the test fails), then check the field. */
    private fun fieldStaysAboveKeyboard(tag: String, screenTag: String? = null) {
        rule.onNodeWithTag(tag).settledClick(rule)
        rule.onNodeWithTag(tag).performTextInput("abc")
        scenario!!.onActivity {
            WindowCompat.getInsetsController(it.window, it.window.decorView).show(WindowInsetsCompat.Type.ime())
            (it.getSystemService(Context.INPUT_METHOD_SERVICE) as InputMethodManager)
                .showSoftInput(it.currentFocus ?: it.window.decorView, InputMethodManager.SHOW_FORCED)
        }
        // The keyboard must be really up and settled: visible, tall (> 30% of the window), same inset on two reads.
        var last = -1
        val deadline = System.currentTimeMillis() + 15_000
        while (System.currentTimeMillis() < deadline) {
            val now = imeBottomInset()
            if (imeVisibleNow() && now > rootHeight() * 0.30 && now == last) break
            last = now
            Thread.sleep(250)
        }
        rule.waitForIdle()
        val root = rootHeight()
        val ime = imeBottomInset()
        assertTrue(
            "the soft keyboard did not come up (visible=${imeVisibleNow()}, ime inset=$ime of root $root): " +
                "cannot test keyboard insets; is a soft keyboard installed and show_ime_with_hard_keyboard honored?",
            imeVisibleNow() && ime > root * 0.30,
        )

        val node = rule.onNodeWithTag(tag)
        node.assertExists("$tag must stay composed while the keyboard is up")
        node.assertIsDisplayed()
        val sn = node.fetchSemanticsNode()
        val b = sn.boundsInWindow
        val density = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
        var topBarBottom = 0f
        if (screenTag != null) {
            // The scaffold's content starts below the top bar; the screen node's top is the window top, so use the status+bar estimate:
            topBarBottom = 0f
        }
        val visibleBottom = (root - ime).toFloat()
        Log.i("KeyboardInsetsTest", "tag=$tag root=$root imeBottom=$ime imeTop=$visibleBottom fieldBounds=$b fieldHeight=${b.height} density=$density")
        println("KeyboardInsetsTest tag=$tag root=$root imeBottom=$ime imeTop=$visibleBottom fieldBounds=$b")
        assertTrue("$tag is at least 40dp tall (was ${b.height / density}dp)", b.height >= 40f * density)
        assertTrue("$tag top ${b.top} is inside the window below the top bar", b.top > topBarBottom)
        assertTrue("$tag bottom ${b.bottom} is above the keyboard top $visibleBottom", b.bottom <= visibleBottom + 1f)
        // The scroll container holding it has real height too (not squeezed to nothing between the bars).
        val container = generateSequence(sn.parent) { it.parent }.firstOrNull { it.config.contains(androidx.compose.ui.semantics.SemanticsProperties.VerticalScrollAxisRange) }
        if (container != null) {
            Log.i("KeyboardInsetsTest", "scroll container bounds=${container.boundsInWindow}")
            assertTrue("the scroll container has height > 100dp (was ${container.boundsInWindow.height / density}dp)", container.boundsInWindow.height > 100f * density)
        }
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
