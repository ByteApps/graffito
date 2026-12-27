package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.test.performSemanticsAction
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasScrollAction
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performScrollToNode
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.SecureWindow
import androidx.compose.ui.test.assertIsDisplayed
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.ImportFeedbackKind
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.Route

/**
 * Screenshots of every onboarding state (`ob-<state>-<variant>.png`) in light, dark, the largest font
 * scale, and dark with the largest font scale, taken from the display with the system's own night mode
 * and font scale (restored afterwards). The key screens are also taken in a 360 x 640 dp window at the
 * largest font (`-small-large`), with the display's size and density set for that pass and reset after.
 *
 * With "Block screenshots" on, the recovery phrase, import and quiz screens set FLAG_SECURE in the real activity, which turns a
 * screenshot black. Here the production composables are rendered by [GraffitoContent] in a plain
 * test activity with an UNBOUND [SecureWindow] (the content still asks for the flag, but the flag has
 * no window to land on), so the capture shows the screen. The real activity's flag is asserted in
 * ReviewRoundOneTest. Views are a fixture's with invented content; no key is real.
 */
class OnboardingScreenshotsTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private val state = mutableStateOf<ScreenViews?>(null)
    private var previousNight: String? = null
    private var previousFontScale: String? = null
    private var saved = false
    private var resized = false

    @After fun restore() {
        scenario?.close()
        if (resized) { TestEnv.shell("wm size reset"); TestEnv.shell("wm density reset") }
        if (!saved) return
        previousNight?.let { TestEnv.shell("cmd uimode night $it") }
        TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private fun fixture(name: String): ScreenViews = GraffitoApp.newFixture(name).let { ScreenViews.of(it).also { _ -> it.close() } }
    private fun secret(s: String) = RedactedSecret(s)

    private val words24 = ("legal winner thank year wave sausage worth useful dawn absorb pledge yellow " +
        "abandon ability able about above absent absorb abstract absurd abuse access accident").split(" ")

    private val phrase = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"

    private val captures = HashMap<String, android.graphics.Bitmap>()
    /** Largest-font gate: every shot of a fontScale >= 2.0 pass also checks no Text overflows (see [TextOverflowCheck]). */
    private var checkOverflow = false
    private val overflows = ArrayList<String>()
    private fun shot(n: String, name: String) {
        TestEnv.screenshot("ob-$n-$name.png")?.let { captures[n] = it }
        if (checkOverflow) overflows += TextOverflowCheck.findOverflows(rule).map { "$n: $it" }
    }

    /** The feedback node's text and a crop of capture [n] over its bounds. */
    private fun feedbackArea(n: String): Pair<String, android.graphics.Bitmap> {
        val node = rule.onNodeWithTag(Ids.IMPORT_FEEDBACK).fetchSemanticsNode()
        val text = node.config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""
        val b = node.boundsInWindow
        val src = captures[n]!!
        val l = b.left.toInt().coerceIn(0, src.width - 1); val t = b.top.toInt().coerceIn(0, src.height - 1)
        val w = b.width.toInt().coerceIn(1, src.width - l); val h = b.height.toInt().coerceIn(1, src.height - t)
        return text to android.graphics.Bitmap.createBitmap(src, l, t, w, h)
    }

    private fun settle(route: Route) {
        rule.waitUntil(8_000) { rule.onAllNodesWithTag(Ids.screen(route)).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
        Thread.sleep(700) // enter animations and the dialog/menu fade
    }

    private fun show(views: ScreenViews) { state.value = views; settle(views.ui.screen) }

    private fun isNight(a: ComponentActivity) =
        (a.resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
            android.content.res.Configuration.UI_MODE_NIGHT_YES

    private fun variant(name: String, night: Boolean, scale: Float) {
        checkOverflow = scale >= 2.0f
        overflows.clear()
        if (!saved) {
            previousNight = TestEnv.nightMode()
            previousFontScale = TestEnv.getSetting("system", "font_scale")
            TestEnv.record("pre night=$previousNight font_scale=$previousFontScale")
            saved = true
        }
        scenario?.close(); scenario = null
        TestEnv.shell("cmd uimode night ${if (night) "yes" else "no"}")
        TestEnv.shell("settings put system font_scale $scale")
        state.value = fixture("onboarding")
        scenario = launchComposeAwaiting(
            rule, "$name onboarding screenshot pass",
            configApplied = { Math.abs(it.resources.configuration.fontScale - scale) < 0.01f && isNight(it) == night },
            ready = { rule.onAllNodesWithTag(Ids.screen(Route.ONBOARDING)).fetchSemanticsNodes().size == 1 },
            configTimeoutMs = 10_000, readyTimeoutMs = 10_000,
            content = { a ->
                a.enableEdgeToEdge()
                // An unbound SecureWindow: secure content still asks for the flag, nothing is flagged.
                val noWindow = SecureWindow()
                a.setContent { GraffitoTheme { state.value?.let { GraffitoContent(it, {}, secureWindow = noWindow) } } }
            },
        )
        settle(Route.ONBOARDING)
        Thread.sleep(1500) // SystemUI fades the bar icons after a theme change
        var n = 0
        fun snap(state: String) { shot(state, name); n++ }

        // Welcome, no saved key; then the menu and the dialog opened through the real controls.
        val welcome = fixture("onboarding")
        snap("welcome")
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule); rule.waitForIdle(); Thread.sleep(700)
        snap("more-options-menu")
        TestEnv.systemBack(); rule.waitForIdle(); Thread.sleep(400)
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule); rule.waitForIdle()
        rule.onNodeWithTag(Ids.OWN_RANDOMNESS).settledClick(rule); rule.waitForIdle()
        rule.onNodeWithTag(Ids.RANDOMNESS_FIELD).performTextInput("tulip window 4 2 9")
        rule.waitForIdle(); Thread.sleep(700)
        snap("own-randomness-dialog")
        // Cancel by its button: a back press would leave the app if the keyboard were not up to absorb it.
        rule.onNodeWithText("Cancel").settledClick(rule); rule.waitForIdle(); Thread.sleep(400)
        show(fixture("onboarding-saved-key"))
        snap("welcome-saved-key")
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule); rule.waitForIdle(); Thread.sleep(700)
        snap("more-options-saved-key")
        TestEnv.systemBack(); rule.waitForIdle(); Thread.sleep(400)

        show(fixture("onboarding-key-lost"))
        snap("welcome-key-lost")
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule); rule.waitForIdle(); Thread.sleep(700)
        snap("more-options-key-lost")
        TestEnv.systemBack(); rule.waitForIdle(); Thread.sleep(400)

        // Recovery phrase: 12 and 24 words.
        show(fixture("backup-words").let { it.copy(ui = it.ui.copy(backupWordList = RedactedSecretList(words24.take(12)))) })
        snap("recovery-12")
        show(fixture("backup-words").let { it.copy(ui = it.ui.copy(backupWordList = RedactedSecretList(words24))) })
        snap("recovery-24")

        // Quiz: empty, filled (typed through the fields), one wrong.
        show(fixture("quiz"))
        snap("quiz-empty")
        for ((i, w) in listOf("legal", "winner", "thank").withIndex()) rule.onNodeWithTag(Ids.quizWordField(i + 1)).performTextInput(w)
        rule.waitForIdle(); Thread.sleep(500)
        snap("quiz-filled")
        scenario!!.onActivity { androidx.core.view.WindowCompat.getInsetsController(it.window, it.window.decorView).hide(androidx.core.view.WindowInsetsCompat.Type.ime()) }
        rule.waitForIdle(); Thread.sleep(800)
        show(fixture("quiz-one-wrong").let { it.copy(quiz = it.quiz.copy(quizAnswer = secret("thank\nwinner\npledge"))) })
        snap("quiz-one-wrong")

        // Import.
        show(fixture("import-key").let { it.copy(importKey = it.importKey.copy(importText = secret(""), importReady = false, importFeedbackKind = ImportFeedbackKind.Empty, importNotice = "", importSuggestions = secret(""))) })
        snap("import-empty")
        show(fixture("import-key-valid"))
        snap("import-valid")
        show(fixture("import-key-invalid"))
        snap("import-invalid")
        val invalid = feedbackArea("import-invalid")
        show(fixture("import-key").let { it.copy(importKey = it.importKey.copy(importText = secret(""), importReady = false, importFeedbackKind = ImportFeedbackKind.Empty, importNotice = "Nothing to paste. Copy your recovery phrase or key first.", importSuggestions = secret(""))) })
        snap("import-notice")

        // The shell's questions before an import.
        val valid = fixture("import-key-valid")
        fun question(name: String) = fixture(name).let { q -> valid.copy(ui = q.ui, modals = q.modals) }
        for ((fixtureName, shotName) in listOf(
            "modal-import-question" to "import-question-published",
            "import-question-repeated" to "import-question-repeated",
            "import-question-replace" to "import-question-replace",
        )) {
            show(question(fixtureName))
            rule.waitUntil(8_000) { rule.onAllNodesWithTag(Ids.MODAL_IMPORT_QUESTION).fetchSemanticsNodes().size == 1 }
            rule.waitForIdle(); Thread.sleep(700)
            snap(shotName)
            show(valid)
        }
        // The lines after a question and a prompt that did not end in an import.
        val over = valid.copy(onboarding = fixture("onboarding-saved-key").onboarding)
        show(over.copy(importKey = over.importKey.copy(importNotice = "Not confirmed, so your saved key was not replaced.")))
        snap("import-not-confirmed")
        show(over.copy(importKey = over.importKey.copy(importNotice = "Not saved: this phone still has its old key. Try again to replace it.")))
        snap("import-not-saved")
        // A message longer than its share of the screen: it scrolls, the arrow says so, and Import stays.
        show(over.copy(importKey = over.importKey.copy(importNotice = List(8) { "Not saved: this phone still has its old key. Try again to replace it." }.joinToString(" "))))
        snap("import-notice-more")

        // Import: a phrase still being typed is neutral, not an error: the core says "N of 12 words".
        show(fixture("import-key-incomplete"))
        snap("import-incomplete")
        // Only the feedback area is compared (its text and its pixels): a whole-screen compare could pass on a clock or a cursor.
        val incomplete = feedbackArea("import-incomplete")
        assertFalse("the incomplete and invalid feedback texts must differ: ${incomplete.first}", incomplete.first == invalid.first)
        assertFalse("the incomplete and invalid feedback areas must differ in pixels", incomplete.second.sameAs(invalid.second))
        // Keyboard up over the import screen: the pinned Import button stays visible above it.
        rule.onNodeWithTag(Ids.IMPORT_FIELD).settledClick(rule); rule.waitForIdle(); Thread.sleep(900)
        snap("import-keyboard")
        scenario!!.onActivity { androidx.core.view.WindowCompat.getInsetsController(it.window, it.window.decorView).hide(androidx.core.view.WindowInsetsCompat.Type.ime()) }
        rule.waitForIdle(); Thread.sleep(800)

        // Account picker: new notebook, and the resting "Choose account" (switch) state. The fixture reuses
        // five addresses; give every row its own so the screenshot reads like a real list.
        fun distinct(v: ScreenViews) = v.copy(accountPicker = v.accountPicker.copy(
            accounts = v.accountPicker.accounts.mapIndexed { i, a -> a.copy(address = "bcrt1p" + "%02d".format(i) + "q4x7vhk0m9d2ft8nj5w3c6ye0usg4rl2z8a7p9k3d5h6j8f2m4t6w9x0c3v5b7n1l") },
        ))
        show(distinct(fixture("account-picker")))
        snap("account-picker")
        show(distinct(fixture("account-picker-switch")))
        snap("account-picker-switch")
        show(distinct(fixture("account-picker-switch")).let { it.copy(accountPicker = it.accountPicker.copy(accountPickMode = "wconsol")) })
        snap("account-picker-combine")
        show(distinct(fixture("account-picker-loading")))
        rule.onNode(androidx.compose.ui.test.hasScrollAction()).performScrollToNode(androidx.compose.ui.test.hasTestTag(Ids.ACCOUNTS_SHOW_MORE))
        rule.waitForIdle(); Thread.sleep(500)
        snap("account-picker-loading")

        // Dice: empty, then real taps on the faces (the shell count follows each tap), then the dialog.
        fun dice(count: Int, ready: Boolean) = fixture("dice").let {
            it.copy(
                ui = it.ui.copy(
                    newWordCount = 24, diceCount = count,
                    diceHash = secret(if (count == 0) "" else "9f2c41d7a0b83e5c61f4d2a7b9083ce1"),
                ),
                dice = it.dice.copy(diceNeeded = 99, diceGoal = 99, diceMissing = 99 - count, diceReady = ready, diceHash2 = secret(if (count == 0) "" else "4a7e10c5d83b92f6a1e0c47d5b2983fa")),
            )
        }
        show(dice(0, false))
        snap("dice-empty")
        val faces = listOf(3, 1, 6, 2, 5, 4)
        for (k in 1..12) { rule.onNodeWithTag(Ids.diceFace(faces[k % 6])).settledClick(rule); state.value = dice(k, false); rule.waitForIdle() }
        Thread.sleep(500)
        snap("dice-mid")
        for (k in 13..99) { rule.onNodeWithTag(Ids.diceFace(faces[k % 6])).settledClick(rule); state.value = dice(k, k >= 99); rule.waitForIdle() }
        Thread.sleep(500)
        snap("dice-ready")
        val ready = dice(99, true)
        state.value = ready.copy(ui = ready.ui.copy(showDiceClearConfirm = true), modals = listOf(Modal.DICE_CLEAR_CONFIRM))
        rule.waitUntil(8_000) { rule.onAllNodesWithTag(Ids.MODAL_DICE_CLEAR_CONFIRM).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle(); Thread.sleep(900)
        snap("dice-start-over-dialog")
        // Mixed with the phone's randomness, and dice only short of the minimum and with a pattern.
        for ((name, views) in listOf(
            "dice-mixed-empty" to fixture("dice-mixed-empty"), "dice-mixed" to fixture("dice-mixed"),
            "dice-mixed-enough" to rolled(100, only = false),
            "dice-only" to fixture("dice-only"), "dice-only-pattern" to fixture("dice-only-pattern"),
            "dice-only-mid-warning" to rolled(46, only = true, warning = patternWarning),
        )) {
            showRolled(views)
            snap("$name-state")
            if (name in listOf("dice-mixed-enough", "dice-only-mid-warning")) { startAgain(); continue }
            rule.onNodeWithTag(Ids.DICE_ONLY_SWITCH).performScrollTo(); rule.waitForIdle(); Thread.sleep(400)
            if (scale >= 2.0f) snap("$name-switch")
            if (name == "dice-only-pattern") {
                rule.onNode(hasScrollAction()).performSemanticsAction(SemanticsActions.ScrollBy) { it(0f, 100_000f) }
                rule.waitForIdle(); Thread.sleep(400)
                snap("$name-end")
                assertHashRows()
            }
            startAgain()
        }
        diceKeysStayPut(acrossModes = scale < 1.3f, bothRowsInView = true)
        assertEquals(if (scale >= 2.0f) 43 else 39, n)
        // Collected over the whole pass so one run names every offender, not only the first.
        if (overflows.isNotEmpty()) throw AssertionError("Text overflows at the largest font ($name):\n  " + overflows.joinToString("\n  "))
    }

    private val patternWarning by lazy { fixture("dice-only-pattern").dice.diceWarning }

    /** The dice screen for 24 words at [count] rolls. */
    private fun rolled(count: Int, only: Boolean, warning: String = "") = fixture(if (only) "dice-only" else "dice-mixed").let {
        it.copy(
            ui = it.ui.copy(diceCount = count),
            dice = it.dice.copy(diceReady = !only || count >= 99, diceMissing = if (only) (99 - count).coerceAtLeast(0) else 0, diceWarning = warning),
        )
    }

    /** Off the dice screen, so the next state starts at the top of it. */
    private fun startAgain() { state.value = fixture("onboarding"); settle(Route.ONBOARDING) }

    /**
     * No roll and no warning moves the number keys: their places at 0, 1, 98, 99 and 100 rolls, in both modes. The room
     * over them was once reserved with the live count's own words, which wrapped to one more line on the 99th roll.
     * [acrossModes]: nor does the switch. [bothRowsInView]: all six are in full view, over the bar, whatever it says.
     */
    private fun diceKeysStayPut(acrossModes: Boolean, bothRowsInView: Boolean, scrollTo: String? = null) {
        val oneNumber = "One number is coming up more than 30% of the time — if that's a real die, keep rolling."
        val places = LinkedHashMap<String, List<androidx.compose.ui.geometry.Offset>>()
        for ((only, warnings) in listOf(false to listOf(""), true to listOf("", patternWarning, oneNumber))) {
            if (!acrossModes) places.clear()
            startAgain()
            show(rolled(0, only))
            if (scrollTo != null) { rule.onNodeWithTag(scrollTo).performScrollTo(); rule.waitForIdle() }
            for (count in listOf(0, 1, 46, 98, 99, 100)) for (warning in warnings) {
                // One real tap, so the row of last rolls has its dash at first and then a number.
                if (count == 1 && warning.isEmpty()) rule.onNodeWithTag(Ids.diceFace(1)).performSemanticsAction(SemanticsActions.OnClick)
                state.value = rolled(count, only, warning)
                rule.waitForIdle()
                val what = "$count rolls, ${if (only) "dice only" else "mixed"}, warning \"${warning.take(12)}\""
                assertEquals(what, if (warning.isEmpty()) 0 else 1, rule.onAllNodesWithTag(Ids.DICE_WARNING).fetchSemanticsNodes().size)
                val keys = (1..6).map { rule.onNodeWithTag(Ids.diceFace(it)).fetchSemanticsNode() }
                places[what] = keys.map { it.positionInRoot }
                // The bounds are clipped to what is in view, the size is not.
                if (bothRowsInView) for ((i, k) in keys.withIndex()) assertEquals("$what: key ${i + 1} is in full view", k.size.height.toFloat(), k.boundsInRoot.height, 0.6f)
            }
            assertEquals("the keys moved: $places", 1, places.values.distinct().size)
        }
        startAgain()
    }

    /** The fingerprint in rows of eight groups, or of four: never six and two. */
    private fun assertHashRows() {
        val group = androidx.compose.ui.test.SemanticsMatcher("a group of the hash") { n ->
            n.config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.Text)?.singleOrNull()?.text?.matches(Regex("[0-9a-f]{4}")) == true
        }
        val rows = rule.onAllNodes(group, useUnmergedTree = true).fetchSemanticsNodes().groupBy { it.positionInRoot.y }.values.map { it.size }
        assertEquals("$rows", 16, rows.sum())
        assertEquals("$rows", 1, rows.distinct().size)
        assertEquals("$rows", true, rows[0] == 8 || rows[0] == 4)
    }

    /**
     * A dice state with its rolls tapped first: the screen lists only the rolls it saw itself, so a fixture
     * shown on its own reads "–" there. 1, 2, 3 over and over, the drafts' rolls.
     */
    private fun showRolled(name: String) = showRolled(fixture(name))
    private fun showRolled(target: ScreenViews) {
        show(target.copy(ui = target.ui.copy(diceCount = 0)))
        repeat(target.ui.diceCount) { rule.onNodeWithTag(Ids.diceFace(it % 3 + 1)).performSemanticsAction(SemanticsActions.OnClick) }
        rule.waitForIdle()
        show(target)
    }

    /** 360 x 640 dp at the largest font: Welcome, and the dice with a warning (the count, then the faces; then mid-roll). */
    @Test fun smallWindowLargestFont() {
        resized = true
        TestEnv.shell("wm size 1080x1920")
        TestEnv.shell("wm density 480")
        checkOverflow = true
        overflows.clear()
        previousNight = TestEnv.nightMode()
        previousFontScale = TestEnv.getSetting("system", "font_scale")
        saved = true
        TestEnv.shell("cmd uimode night no")
        TestEnv.shell("settings put system font_scale 2.0")
        state.value = fixture("onboarding")
        scenario = launchComposeAwaiting(
            rule, "the small window pass",
            configApplied = { Math.abs(it.resources.configuration.fontScale - 2.0f) < 0.01f && it.resources.configuration.screenWidthDp == 360 },
            ready = { rule.onAllNodesWithTag(Ids.screen(Route.ONBOARDING)).fetchSemanticsNodes().size == 1 },
            configTimeoutMs = 10_000, readyTimeoutMs = 10_000,
            content = { a ->
                a.enableEdgeToEdge()
                val noWindow = SecureWindow()
                a.setContent { GraffitoTheme { state.value?.let { GraffitoContent(it, {}, secureWindow = noWindow) } } }
            },
        )
        settle(Route.ONBOARDING)
        Thread.sleep(1500)
        shot("welcome", "small-large")
        showRolled("dice-only-pattern")
        rule.onNodeWithTag(Ids.DICE_WARNING).assertIsDisplayed()
        shot("dice-only-pattern-state", "small-large")
        val warning = rule.onNodeWithTag(Ids.DICE_WARNING).fetchSemanticsNode().boundsInWindow
        rule.onNodeWithTag(Ids.DICE_UNDO).performScrollTo(); rule.waitForIdle(); Thread.sleep(500)
        // The faces are reached with the warning still in view, and it has not moved.
        rule.onNodeWithTag(Ids.DICE_WARNING).assertIsDisplayed()
        assertEquals(warning, rule.onNodeWithTag(Ids.DICE_WARNING).fetchSemanticsNode().boundsInWindow)
        rule.onNodeWithTag(Ids.diceFace(4)).assertIsDisplayed()
        shot("dice-only-pattern-keys", "small-large")
        startAgain()
        // The tallest bar: the warning and the rolls still needed.
        showRolled(rolled(46, only = true, warning = patternWarning))
        rule.onNodeWithTag(Ids.DICE_WARNING).assertIsDisplayed()
        rule.onNodeWithText("53 more rolls needed").assertIsDisplayed()
        shot("dice-only-mid-warning", "small-large")
        startAgain()
        showRolled("dice-mixed")
        shot("dice-mixed-state", "small-large")
        // The switch, as it is flipped: the scroll position is the user's.
        rule.onNodeWithTag(Ids.DICE_ONLY_SWITCH).performScrollTo(); rule.waitForIdle(); Thread.sleep(400)
        shot("dice-switch-off", "small-large")
        rule.onNodeWithTag(Ids.DICE_ONLY_SWITCH).settledClick(rule)
        state.value = rolled(12, only = true)
        rule.waitForIdle(); Thread.sleep(700)
        rule.onNodeWithTag(Ids.DICE_ONLY_SWITCH).assertIsDisplayed()
        shot("dice-switch-on", "small-large")
        diceKeysStayPut(acrossModes = false, bothRowsInView = false)
        diceKeysStayPut(acrossModes = false, bothRowsInView = false, scrollTo = Ids.DICE_UNDO)
        val q = fixture("modal-import-question")
        show(fixture("import-key-valid").copy(ui = q.ui, modals = q.modals))
        rule.waitUntil(8_000) { rule.onAllNodesWithTag(Ids.MODAL_IMPORT_QUESTION).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle(); Thread.sleep(700)
        shot("import-question-published", "small-large")
        if (overflows.isNotEmpty()) throw AssertionError("Text overflows (small window):\n  " + overflows.joinToString("\n  "))
    }

    @Test fun light() = variant("light", night = false, scale = 1.0f)
    @Test fun dark() = variant("dark", night = true, scale = 1.0f)
    @Test fun largestFont() = variant("large", night = false, scale = 2.0f)
    @Test fun darkLargestFont() = variant("dark-large", night = true, scale = 2.0f)
}
