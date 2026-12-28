package com.byteapps.graffito

import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * Screenshots of info and terms (re-view) from the real activity, in light,
 * dark and the largest font scale, via the system's own settings
 * (`cmd uimode night`, `settings put system font_scale`), restored after. The
 * terms accept mode is captured from [GraffitoContent] in the same three
 * variants. Files land in the additionalTestOutput directory.
 */
class ScreenshotsTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null

    private var previousNight: String? = null
    private var previousFontScale: String? = null
    private var saved = false

    private fun saveSettings() {
        if (saved) return
        previousNight = TestEnv.nightMode()
        previousFontScale = TestEnv.getSetting("system", "font_scale")
        TestEnv.record("pre night=$previousNight font_scale=$previousFontScale")
        saved = true
    }

    /** Back to whatever the device had before this test, not fixed defaults. */
    @After fun restore() {
        scenario?.close()
        if (!saved) return
        previousNight?.let { TestEnv.shell("cmd uimode night $it") }
        TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private fun isNight(a: MainActivity) =
        (a.resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
            android.content.res.Configuration.UI_MODE_NIGHT_YES

    private fun shoot(fixture: String, route: Route, variant: String, night: Boolean, scale: Float) {
        saveSettings()
        scenario?.close()
        TestEnv.shell("cmd uimode night ${if (night) "yes" else "no"}")
        TestEnv.setFontScale(scale)
        // Wait until the screen is up AND the activity's configuration has the
        // requested night mode and font scale, then read them (after the wait).
        scenario = launchMainAwaiting(rule, TestEnv.intent(fixture), Ids.screen(route), "fixture '$fixture'",
            exactlyOne = true, also = { configMatches(it, night, scale) })
        var fontScale = 0f
        var nowNight = false
        scenario!!.onActivity { fontScale = it.resources.configuration.fontScale; nowNight = isNight(it) }
        assertEquals(night, nowNight)
        assertEquals(scale, fontScale, 0.01f)
        // Status/navigation bar icons follow the theme: dark icons on light.
        rule.waitUntil(5_000) { lightBarIcons() == !night }
        assertEquals("light status bar icons (dark-on-light) for night=$night", !night, lightBarIcons())
        rule.waitForIdle()
        // SystemUI fades the bar icons to their new tint after the appearance
        // flag changes; a shot taken inside that fade shows pale icons.
        Thread.sleep(1500)
        TestEnv.screenshot("$fixture-$variant.png")
    }

    private fun configMatches(s: ActivityScenario<MainActivity>, night: Boolean, scale: Float): Boolean {
        var ok = false
        s.onActivity {
            ok = Math.abs(it.resources.configuration.fontScale - scale) < 0.01f && isNight(it) == night
        }
        return ok
    }

    private fun lightBarIcons(): Boolean {
        var v = false
        scenario!!.onActivity {
            v = androidx.core.view.WindowCompat.getInsetsController(it.window, it.window.decorView).isAppearanceLightStatusBars
        }
        return v
    }

    @Test
    fun infoAndTermsReviewInLightDarkAndLargestFont() {
        for ((fixture, route) in listOf("info" to Route.INFO, "terms" to Route.TERMS)) {
            shoot(fixture, route, "light", night = false, scale = 1.0f)
            shoot(fixture, route, "dark", night = true, scale = 1.0f)
            shoot(fixture, route, "largest-font", night = false, scale = 2.0f)
            shoot(fixture, route, "dark-largest-font", night = true, scale = 2.0f)
        }
    }
}
