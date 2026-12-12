package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.Route

/**
 * Screenshots of the seven Wave 1 screens (and the dice-clear dialog) in light,
 * dark, and the largest font scale, taken from the display with the system's
 * own night mode and font scale (restored afterwards). The views are a
 * fixture's, with invented content on top so the screens show a realistic
 * state; no key is real.
 */
class WaveOneScreenshotsTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private val state = mutableStateOf<ScreenViews?>(null)
    private var previousNight: String? = null
    private var previousFontScale: String? = null
    private var saved = false

    @After fun restore() {
        scenario?.close()
        if (!saved) return
        previousNight?.let { TestEnv.shell("cmd uimode night $it") }
        TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private fun fixture(name: String): ScreenViews = GraffitoApp.newFixture(name).let { ScreenViews.of(it).also { _ -> it.close() } }

    private fun secret(s: String) = RedactedSecret(s)

    private val words24 = ("legal winner thank year wave sausage worth useful dawn absorb pledge yellow " +
        "abandon ability able about above absent absorb abstract absurd abuse access accident").split(" ")

    private fun shots(): List<Pair<String, ScreenViews>> {
        val onboarding = fixture("onboarding").let { it.copy(onboarding = it.onboarding.copy(savedKeyPresent = true)) }
        val entropy = fixture("entropy-source").let { it.copy(ui = it.ui.copy(newWordCount = 24)) }
        val dice = fixture("dice").let {
            it.copy(
                ui = it.ui.copy(
                    newWordCount = 12, diceCount = 23,
                    diceHash = secret("9f2c41d7a0b83e5c61f4d2a7b9083ce1"),
                ),
                dice = it.dice.copy(diceNeeded = 50, diceReady = false, diceHash2 = secret("4a7e10c5d83b92f6a1e0c47d5b2983fa")),
            )
        }
        val diceDialog = dice.copy(ui = dice.ui.copy(diceCount = 40, showDiceClearConfirm = true), modals = listOf(Modal.DICE_CLEAR_CONFIRM))
        val backup = fixture("backup-words").let { it.copy(ui = it.ui.copy(backupWordList = RedactedSecretList(words24))) }
        val quiz = fixture("quiz").let {
            it.copy(
                ui = it.ui.copy(status = "mismatch — check your written words and try again"),
                quiz = it.quiz.copy(quizPrompt = "Type words #3, #7 and #11 (space separated):", quizAnswer = secret("thank useful")),
            )
        }
        val import = fixture("import-key").let {
            it.copy(importKey = it.importKey.copy(
                importText = secret("abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon ab"),
                importFeedback = "Not a valid mnemonic yet — 11 words so far.", importFeedbackOk = false,
                importSuggestions = secret("about  able  above"),
            ))
        }
        val accounts = fixture("account-picker")
        return listOf(
            "onboarding" to onboarding, "entropy-source" to entropy, "dice" to dice, "dice-clear-confirm" to diceDialog,
            "backup-words" to backup, "quiz" to quiz, "import-key" to import, "account-picker" to accounts,
        )
    }

    private fun isNight(a: ComponentActivity) =
        (a.resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
            android.content.res.Configuration.UI_MODE_NIGHT_YES

    private fun variant(name: String, night: Boolean, scale: Float) {
        if (!saved) {
            previousNight = TestEnv.nightMode()
            previousFontScale = TestEnv.getSetting("system", "font_scale")
            TestEnv.record("pre night=$previousNight font_scale=$previousFontScale")
            saved = true
        }
        scenario?.close()
        TestEnv.shell("cmd uimode night ${if (night) "yes" else "no"}")
        TestEnv.shell("settings put system font_scale $scale")
        state.value = shots().first().second
        scenario = ActivityScenario.launch(ComponentActivity::class.java)
        scenario!!.onActivity { a ->
            a.enableEdgeToEdge()
            a.setContent { GraffitoTheme { state.value?.let { GraffitoContent(it, {}) } } }
        }
        rule.waitUntil(10_000) {
            var ok = false
            scenario!!.onActivity { ok = Math.abs(it.resources.configuration.fontScale - scale) < 0.01f && isNight(it) == night }
            ok
        }
        var shotNo = 0
        for ((n, views) in shots()) {
            state.value = views
            val route = if (n == "dice-clear-confirm") Route.DICE else views.ui.screen
            rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.screen(route)).fetchSemanticsNodes().size == 1 }
            rule.waitForIdle()
            // SystemUI fades the bar icons after a theme change; the dialog needs its own enter animation.
            Thread.sleep(if (shotNo++ == 0) 1800L else 900L)
            TestEnv.screenshot("w1-$n-$name.png")
        }
        assertEquals(8, shotNo)
    }

    @Test fun light() = variant("light", night = false, scale = 1.0f)
    @Test fun dark() = variant("dark", night = true, scale = 1.0f)
    @Test fun largestFont() = variant("largest-font", night = false, scale = 2.0f)
    @Test fun darkLargestFont() = variant("dark-largest-font", night = true, scale = 2.0f)
}
