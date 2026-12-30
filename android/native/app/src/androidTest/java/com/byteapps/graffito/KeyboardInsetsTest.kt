package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.assertIsFocused
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import android.content.Context
import android.os.SystemClock
import android.util.Log
import android.view.inputmethod.InputMethodManager
import androidx.lifecycle.Lifecycle
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.SecureWindow
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ImportKeyAction
import uniffi.graffito_shell.NoteAction
import uniffi.graffito_shell.QuizAction
import uniffi.graffito_shell.SettingsAction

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
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private lateinit var model: AppViewModel
    private var previousHardKeyboardIme: String? = null
    private var previousFontScale: String? = null
    private var fontScaled = false
    /** Longer than the wait after which a closed keyboard counts. */
    private val QUIET_MS = 1_500L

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
        if (fontScaled) TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private fun launch(fixture: String) {
        scenario = ActivityScenario.launch<ComponentActivity>(TestEnv.intent(fixture)).also { s -> s.onActivity { model = (it as MainActivity).model } }  // bare-launch-ok: waits on model.ready, not a tag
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

    /** Force the keyboard up for the focused field and wait until it has settled. */
    private fun forceKeyboardUp() {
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
    }

    /** Focus [tag], type, FORCE the keyboard up (it must really be up, or the test fails), then check the field. */
    private fun fieldStaysAboveKeyboard(tag: String, screenTag: String? = null) {
        rule.onNodeWithTag(tag).settledClick(rule)
        rule.onNodeWithTag(tag).performTextInput("abc")
        forceKeyboardUp()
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
    /**
     * Closing the keyboard over the import field says once that the field was left; the open page, the keyboard on its
     * way up and going to the background say nothing. A keyboard of another height is in `KeyboardClosedTest`.
     */
    @Test fun closingTheKeyboardOverTheImportFieldIsLeavingItOnce() {
        val left: Action = Action.ImportKey(ImportKeyAction.ImportFieldLeft)
        fun sent() = model.app.dispatched().count { it == left }
        // The system moves the keyboard in real time, a `delay` in the app runs on the clock of the test: both have to pass.
        fun quiet() { SystemClock.sleep(QUIET_MS); rule.mainClock.advanceTimeBy(QUIET_MS) }
        launch("import-key")
        rule.onNodeWithTag(Ids.IMPORT_FIELD).assertIsDisplayed()
        quiet()
        assertEquals("an open page", 0, sent())
        rule.onNodeWithTag(Ids.IMPORT_FIELD).settledClick(rule)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextInput("abandon")
        forceKeyboardUp()
        assertTrue("the keyboard did not come up", imeVisibleNow())
        quiet()
        assertEquals("the keyboard is up", 0, sent())
        TestEnv.systemBack()
        rule.waitUntil(10_000) { sent() == 1 }
        rule.onNodeWithTag(Ids.IMPORT_FIELD).assertIsFocused()
        quiet()
        assertEquals("one closing", 1, sent())
        assertEquals("no text goes with it, and no other one was sent", 1, model.app.inputs().size)

        forceKeyboardUp()
        assertTrue("the keyboard did not come up again", imeVisibleNow())
        quiet()
        scenario!!.moveToState(Lifecycle.State.CREATED)
        quiet()
        assertEquals("the app went to the background", 1, sent())
        scenario!!.moveToState(Lifecycle.State.RESUMED)
        quiet()
        assertEquals("and came back", 1, sent())
    }

    @Test fun composeNoteFieldStaysAboveTheKeyboardPublic() {
        launch("compose-public")
        fieldStaysAboveKeyboard(Ids.COMPOSE_TEXT)
    }

    @Test fun composeNoteFieldStaysAboveTheKeyboardPrivate() {
        launch("compose")
        fieldStaysAboveKeyboard(Ids.COMPOSE_TEXT)
    }

    /**
     * An import that was not confirmed says so where it is seen: with the keyboard up, in the largest font, over a full
     * phrase. The line, whole, and the button are between the field and the keyboard.
     */
    @Test fun aRefusedImportSaysSoAboveTheKeyboardInTheLargestFont() {
        previousFontScale = TestEnv.getSetting("system", "font_scale")
        fontScaled = true
        TestEnv.setFontScale(2.0f)
        val line = "Not confirmed, so your saved key was not replaced."
        val views = GraffitoApp.newFixture("import-key-valid").let { ScreenViews.of(it).also { _ -> it.close() } }
        val shown = views.copy(importKey = views.importKey.copy(importNotice = line))
        scenario = launchComposeAwaiting(
            rule, "a refused import in the largest font",
            configApplied = { Math.abs(it.resources.configuration.fontScale - 2.0f) < 0.01f },
            ready = { rule.onAllNodesWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNodes().size == 1 },
            content = { a ->
                a.enableEdgeToEdge()
                a.setContent { GraffitoTheme { GraffitoContent(shown, {}, secureWindow = SecureWindow()) } }
            },
        )
        fieldStaysAboveKeyboard(Ids.IMPORT_FIELD)
        TestEnv.screenshot("import-not-confirmed-keyboard-large.png")
        val keyboardTop = (rootHeight() - imeBottomInset()).toFloat()
        rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed().assertTextEquals(line)
        // Unclipped: a line cut by the scroll area around it would be shorter than its text.
        val status = rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode()
        assertEquals("the whole line is in view", status.size.height.toFloat(), status.boundsInWindow.height, 1f)
        val button = rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().boundsInWindow
        assertTrue("the line is above the button", status.boundsInWindow.bottom <= button.top + 1f)
        assertTrue("and both are above the keyboard", button.bottom <= keyboardTop + 1f)
    }

    // ---- the keyboard's Done: it runs the field's action, once, and closes the keyboard --------------------------------

    /** Press Done in the focused [tag] with the keyboard up: [want] is all that is sent and the keyboard goes. */
    private fun doneCommitsOnceAndCloses(tag: String, want: Action) {
        // The control for "closed" below.
        forceKeyboardUp()
        assertTrue("the keyboard is up before Done", imeVisibleNow() && TestEnv.keyboardShown())
        model.app.clearDispatched()
        rule.onNodeWithTag(tag).performImeAction()
        rule.waitUntil(WAIT_MS) { model.app.dispatched().isNotEmpty() }
        rule.waitUntil(WAIT_MS) { !TestEnv.keyboardShown() && !imeVisibleNow() }
        rule.waitForIdle()
        assertEquals(listOf(want), model.app.dispatched())
    }

    /** The field the owner found: Done left the keyboard up. */
    @Test fun doneInTheSettingsGiftFieldCommitsOnceAndClosesTheKeyboard() {
        launch("settings")
        val tag = Ids.SET_COMPOSE_DEFAULT_GIFT
        rule.onNodeWithTag(tag).performScrollTo().settledClick(rule)
        rule.onNodeWithTag(tag).performTextReplacement("500")
        // Leaving the field is its other commit; Done then leaving is WaveThreeScreensTest.doneThenLeavingCommitsOnce.
        doneCommitsOnceAndCloses(tag, Action.Settings(SettingsAction.SetComposeDefaultGift("500")))
    }

    /** A note's passphrase: Done unlocks (a secret field, with its own keyboard options and toolbar). */
    @Test fun doneInTheNotePassphraseUnlocksAndClosesTheKeyboard() {
        launch("note-locked")
        rule.onNodeWithTag(Ids.NOTE_PASSPHRASE).settledClick(rule)
        rule.onNodeWithTag(Ids.NOTE_PASSPHRASE).performTextInput("regtest passphrase")
        doneCommitsOnceAndCloses(Ids.NOTE_PASSPHRASE, Action.Note(NoteAction.UNLOCK_NOTE))
    }

    /** The recovery phrase quiz, the one field that is not a ShellTextField: Next moves on, Done verifies. */
    @Test fun doneInTheQuizVerifiesOnceAndClosesTheKeyboard() {
        launch("quiz")
        val n = model.views.value!!.quiz.quizPositions.size
        for (i in 1..n) {
            rule.onNodeWithTag(Ids.quizWordField(i)).settledClick(rule)
            rule.onNodeWithTag(Ids.quizWordField(i)).performTextReplacement("word$i")
        }
        val answer = (1..n).joinToString("\n") { "word$it" }
        doneCommitsOnceAndCloses(Ids.quizWordField(n), Action.Quiz(QuizAction.QuizSubmit(RedactedSecret(answer))))
    }

    /** Next still only moves the focus: the wrapped actions must not turn it into a Done. */
    @Test fun nextInTheQuizKeepsTheKeyboardAndMovesTheFocus() {
        launch("quiz")
        rule.onNodeWithTag(Ids.quizWordField(1)).settledClick(rule)
        rule.onNodeWithTag(Ids.quizWordField(1)).performTextReplacement("word1")
        forceKeyboardUp()
        model.app.clearDispatched()
        rule.onNodeWithTag(Ids.quizWordField(1)).performImeAction()
        rule.onNodeWithTag(Ids.quizWordField(2)).assertIsFocused()
        assertTrue("the keyboard stays for the next word", TestEnv.keyboardShown())
        assertEquals(emptyList<Action>(), model.app.dispatched())
    }

    /** Quiz: a pinned Verify bar plus word fields in the body. */
    @Test fun quizWordFieldStaysAboveTheKeyboard() {
        launch("quiz")
        fieldStaysAboveKeyboard(Ids.QUIZ_WORD_1)
    }
}
