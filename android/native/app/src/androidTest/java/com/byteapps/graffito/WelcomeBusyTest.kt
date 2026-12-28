package com.byteapps.graffito

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithTag
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.After
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action

/**
 * Welcome greys out from the shell's `OnboardingView.welcomeBusy` ALONE: every door is disabled while it is true and
 * enabled when it is false, with no client-side busy logic (no ActionGuard, no timer). Screenshots of both states.
 */
class WelcomeBusyTest {
    @get:Rule val rule = createComposeRule()
    private val apps = mutableListOf<GraffitoApp>()
    private val sent = mutableListOf<Action>()
    private var views by mutableStateOf<ScreenViews?>(null)

    @After fun close() { apps.forEach { it.close() } }

    private fun fixture(name: String): ScreenViews = ScreenViews.of(GraffitoApp.newFixture(name).also { apps += it })

    private fun busy(v: ScreenViews, busy: Boolean) = v.copy(onboarding = v.onboarding.copy(welcomeBusy = busy))

    private fun show(v: ScreenViews, dark: Boolean = false, fontScale: Float = 1f) {
        views = v
        rule.setContent {
            val d = androidx.compose.ui.platform.LocalDensity.current
            androidx.compose.runtime.CompositionLocalProvider(
                androidx.compose.ui.platform.LocalDensity provides androidx.compose.ui.unit.Density(d.density, fontScale),
            ) { GraffitoTheme(dark = dark) { GraffitoContent(views!!, sent::add, { 0L }) } }
        }
        rule.waitForIdle()
    }

    private fun shot(name: String) { rule.waitForIdle(); rule.mainClock.advanceTimeBy(500); Thread.sleep(500); TestEnv.screenshot("welcome-$name.png") }

    private fun assertDoors(tags: List<String>, enabled: Boolean) {
        for (t in tags) rule.onNodeWithTag(t).let { if (enabled) it.assertIsEnabled() else it.assertIsNotEnabled() }
    }

    private fun assertMenu(enabled: Boolean) {
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        assertDoors(listOf(Ids.CREATE_12, Ids.CREATE_18, Ids.OWN_RANDOMNESS), enabled)
    }

    @Test fun everyWelcomeDoorFollowsWelcomeBusyAlone() {
        val idle = fixture("onboarding")
        show(busy(idle, true))
        assertDoors(listOf(Ids.DOOR_CREATE_DEVICE, Ids.DOOR_CREATE_DICE_MIXED, Ids.DOOR_IMPORT), false)
        shot("busy")
        rule.onNodeWithTag(Ids.MORE_OPTIONS).assertIsNotEnabled()
        views = busy(idle, false)
        rule.waitForIdle()
        assertDoors(listOf(Ids.DOOR_CREATE_DEVICE, Ids.DOOR_IMPORT), true)
        assertMenu(true)
        shot("idle-menu")
    }

    @Test fun idleWelcomeScreenshot() {
        show(busy(fixture("onboarding"), false))
        assertDoors(listOf(Ids.DOOR_CREATE_DEVICE, Ids.DOOR_IMPORT), true)
        shot("idle")
    }

    @Test fun theSavedKeyDoorsFollowWelcomeBusyAlone() {
        val idle = fixture("onboarding-saved-key")
        show(busy(idle, true))
        assertDoors(listOf(Ids.RESTORE_SAVED_KEY, Ids.DOOR_CREATE_DEVICE, Ids.DOOR_IMPORT), false)
        shot("saved-busy")
        views = busy(idle, false)
        rule.waitForIdle()
        assertDoors(listOf(Ids.RESTORE_SAVED_KEY, Ids.DOOR_CREATE_DEVICE, Ids.DOOR_IMPORT), true)
    }

    /** A tap does not grey anything by itself: the shell's flag is the only source. */
    @Test fun aTapAloneDoesNotGreyOutWelcome() {
        show(busy(fixture("onboarding"), false))
        rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).settledClick(rule)
        rule.waitForIdle()
        assertDoors(listOf(Ids.DOOR_CREATE_DEVICE, Ids.DOOR_IMPORT), true)
    }

    /** Progress appears only once busy has lasted 400 ms (test clock, no sleeps); idle hides it again. */
    @Test fun progressRowAppearsOnlyAfterFourHundredMs() {
        val idle = fixture("onboarding")
        rule.mainClock.autoAdvance = false
        show(busy(idle, true))
        rule.mainClock.advanceTimeBy(300)
        rule.onNodeWithTag(Ids.WELCOME_PROGRESS).assertDoesNotExist()
        rule.mainClock.advanceTimeBy(150)
        rule.onNodeWithTag(Ids.WELCOME_PROGRESS).assertIsDisplayed()
        views = busy(idle, false)
        rule.mainClock.advanceTimeByFrame()
        rule.onNodeWithTag(Ids.WELCOME_PROGRESS).assertDoesNotExist()
    }

    @Test fun aShortBusyNeverShowsProgress() {
        val idle = fixture("onboarding")
        rule.mainClock.autoAdvance = false
        show(busy(idle, true))
        rule.mainClock.advanceTimeBy(300)
        rule.onNodeWithTag(Ids.WELCOME_PROGRESS).assertDoesNotExist()
        views = busy(idle, false)
        rule.mainClock.advanceTimeBy(600)
        rule.onNodeWithTag(Ids.WELCOME_PROGRESS).assertDoesNotExist()
    }

    @Test fun moreOptionsIsDisabledWhileBusyAndItsOpenMenuCloses() {
        val idle = fixture("onboarding")
        show(busy(idle, false))
        rule.onNodeWithTag(Ids.MORE_OPTIONS).assertIsEnabled()
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.MORE_OPTIONS_MENU).assertIsDisplayed()
        views = busy(idle, true)
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.MORE_OPTIONS).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.MORE_OPTIONS_MENU).assertDoesNotExist()
    }

    @Test fun busyScreenshotsDarkAndLargestFont() {
        show(busy(fixture("onboarding"), true), dark = true)
        shot("busy-dark")
    }

    @Test fun busyLargestFontScreenshot() {
        show(busy(fixture("onboarding"), true), fontScale = 2f)
        shot("busy-font2x")
    }
}
