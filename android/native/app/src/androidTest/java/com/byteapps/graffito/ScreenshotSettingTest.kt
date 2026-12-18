package com.byteapps.graffito

import android.view.WindowManager
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SettingsAction
import uniffi.graffito_shell.UiAction
import com.byteapps.graffito.ui.RECENTS_SCREENSHOT_API
import com.byteapps.graffito.ui.wipeRevealsOnStop

/**
 * The app-wide "Block screenshots" setting (Settings, OFF by default). Off: no screen, dialog or shell call flags
 * any window, so screenshots work everywhere. On: the same screens and dialogs that were capture-proof before the
 * setting existed are again (ReviewRoundOneTest and ReadPathScreensTest assert the detailed rules with it on).
 * The fixtures carry `settings.blockScreenshots = false`; the test hook forces the value either way.
 */
class ScreenshotSettingTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close() }

    /** [block] null: no test override, the setting comes from the views (the fixture's default, off). */
    private fun launch(fixture: String, block: Boolean?) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture, blockScreenshots = block)).also { s -> s.onActivity { model = it.model } }
        rule.waitUntil(10_000) { model.ready.value }
        rule.waitForIdle()
    }

    private fun secure(): Boolean {
        var on = false
        scenario!!.onActivity { on = it.window.attributes.flags and WindowManager.LayoutParams.FLAG_SECURE != 0 }
        return on
    }

    private fun windowSecure(tag: String): Boolean {
        val root = rule.onNodeWithTag(tag).fetchSemanticsNode().root as android.view.View
        val lp = root.rootView.layoutParams as WindowManager.LayoutParams
        return lp.flags and WindowManager.LayoutParams.FLAG_SECURE != 0
    }

    /** Screens that hold secrets: recovery words, key import, quiz, dice, a private note, an imported quantum private key. */
    private val secretFixtures = listOf("import-key", "quiz", "backup-words", "dice", "note", "modal-pq-imported-private")

    /** The screen each secret fixture lands on (the pq modal sits over the quantum keys screen). */
    private val fixtureRoute = mapOf(
        "import-key" to Route.IMPORT_KEY, "quiz" to Route.QUIZ, "backup-words" to Route.BACKUP_WORDS,
        "dice" to Route.DICE, "note" to Route.NOTE, "modal-pq-imported-private" to Route.QUANTUM_KEYS,
    )

    /** The non-secret fixture loaded between secret ones, so no fixture inherits the previous one's flag. */
    private fun loadNeutral() {
        model.loadFixture("onboarding")
        waitScreen(Route.ONBOARDING)
        rule.waitUntil(5_000) { !secure() }
    }

    /** Waits until [r] is the published screen AND its tagged root is composed, so the assertion is about [r]. */
    private fun waitScreen(r: Route) {
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == r && rule.onAllNodesWithTag(Ids.screen(r)).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
    }

    /** Loads [f] after a neutral screen and waits for its own screen, so a secure() read is about [f] alone. */
    private fun loadSecret(f: String) {
        loadNeutral()
        model.loadFixture(f)
        waitScreen(fixtureRoute.getValue(f))
    }

    /** Gives a wrongly set flag time to land before asserting it is absent. */
    private fun settle() { rule.waitForIdle(); Thread.sleep(500); rule.waitForIdle() }

    @Test fun theFixturesDefaultIsOff() {
        launch("settings", block = null)
        assertFalse("the setting is off by default", model.views.value!!.settings.blockScreenshots)
    }

    @Test fun offByDefaultNoSecretScreenIsFlagged() {
        launch("import-key", block = null)
        settle()
        assertFalse("import-key with the setting off (default)", secure())
        for (f in secretFixtures) {
            // Wait for the fixture's own screen first: a flag that is already clear would otherwise pass before the
            // screen that might set it is even composed.
            loadSecret(f)
            settle()
            assertFalse("$f must not set FLAG_SECURE with the setting off", secure())
        }
    }

    @Test fun offExplicitlyNoSecretScreenIsFlagged() {
        launch("import-key", block = false)
        for (f in secretFixtures) {
            loadSecret(f)
            settle()
            assertFalse("$f must not set FLAG_SECURE with the setting off", secure())
        }
    }

    @Test fun onEverySecretScreenIsFlagged() {
        launch("import-key", block = true)
        for (f in secretFixtures) {
            // Each fixture is proven on its own: the neutral screen clears the previous fixture's flag first, so a
            // fixture that never sets it fails here instead of riding on its predecessor's.
            loadSecret(f)
            try { rule.waitUntil(5_000) { secure() } } catch (e: Throwable) { throw AssertionError("$f never set FLAG_SECURE with the setting on", e) }
            assertTrue("$f sets FLAG_SECURE with the setting on", secure())
        }
        model.loadFixture("onboarding")
        rule.waitUntil(5_000) { !secure() }
        assertFalse("welcome is never secure", secure())
    }

    @Test fun offTheShellsSecureScreenCallFlagsNothing() {
        launch("home", block = false)
        model.host.setSecureScreen(true)
        settle()
        assertFalse("the shell's set_secure_screen is gated by the setting too", secure())
        model.host.setSecureScreen(false)
    }

    @Test fun onTheShellsSecureScreenCallFlagsTheWindow() {
        launch("home", block = true)
        model.host.setSecureScreen(true)
        rule.waitUntil(5_000) { secure() }
        assertTrue(secure())
        model.host.setSecureScreen(false)
        rule.waitUntil(5_000) { !secure() }
    }

    @Test fun offADialogOverASecretScreenIsNotFlagged() {
        launch("modal-dice-clear-confirm", block = false)
        rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.MODAL_DICE_CLEAR_CONFIRM).fetchSemanticsNodes().isNotEmpty() }
        settle()
        assertFalse("the dialog window with the setting off", windowSecure(Ids.MODAL_DICE_CLEAR_CONFIRM))
        assertFalse("the screen under it with the setting off", secure())
    }

    @Test fun onADialogOverASecretScreenIsFlagged() {
        launch("modal-dice-clear-confirm", block = true)
        rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.MODAL_DICE_CLEAR_CONFIRM).fetchSemanticsNodes().isNotEmpty() }
        assertTrue(windowSecure(Ids.MODAL_DICE_CLEAR_CONFIRM))
    }

    @Test fun offTheRandomnessDialogThatHoldsASecretIsNotFlagged() {
        // The one "always secure" dialog (it holds secret input) is gated by the setting like everything else.
        launch("onboarding", block = false)
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.OWN_RANDOMNESS).settledClick(rule)
        rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.RANDOMNESS_FIELD).fetchSemanticsNodes().isNotEmpty() }
        settle()
        assertFalse(windowSecure(Ids.RANDOMNESS_FIELD))
    }

    @Test fun onTheRandomnessDialogIsFlagged() {
        launch("onboarding", block = true)
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.OWN_RANDOMNESS).settledClick(rule)
        rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.RANDOMNESS_FIELD).fetchSemanticsNodes().isNotEmpty() }
        assertTrue(windowSecure(Ids.RANDOMNESS_FIELD))
    }

    @Test fun theSettingsSwitchSendsTheAction() {
        launch("settings", block = null)
        model.app.clearDispatched()
        rule.onNodeWithTag(Ids.SET_BLOCK_SCREENSHOTS).settledClick(rule)
        val want = listOf<Action>(Action.Settings(SettingsAction.SetBlockScreenshots(true)))
        rule.waitUntil(WAIT_MS) { model.app.dispatched() == want }
        assertEquals("off in the fixture, so a tap asks for on", want, model.app.dispatched())
    }

    // ---- Recents thumbnail: always blank (Sal, 2026-12-18) ------------------------------------------------------

    @Test fun onApi33PlusRecentsScreenshotsAreOffWhateverTheSetting() {
        assumeTrue("setRecentsScreenshotEnabled exists from API 33", android.os.Build.VERSION.SDK_INT >= RECENTS_SCREENSHOT_API)
        // There is no public getter for the recents-screenshot state, so this only proves onCreate RAN the call (the
        // activity records that it did); it cannot prove the system honoured it. The blank thumbnail is device-only.
        for (block in listOf(null, false, true)) {
            launch("home", block)
            var off = false
            scenario!!.onActivity { off = it.recentsScreenshotDisabled }
            assertTrue("recents screenshot disabled (setting=$block)", off)
            scenario!!.close(); scenario = null
        }
    }

    @Test fun theStopTimeWipeRuleIsBelowApi33WithTheSettingOffOnly() {
        assertTrue(wipeRevealsOnStop(sdk = 32, blockScreenshots = false, changingConfigurations = false))
        assertTrue(wipeRevealsOnStop(sdk = 26, blockScreenshots = false, changingConfigurations = false))
        assertFalse("on: FLAG_SECURE already blanks it", wipeRevealsOnStop(sdk = 32, blockScreenshots = true, changingConfigurations = false))
        assertFalse("API 33+: the system blanks it", wipeRevealsOnStop(sdk = 33, blockScreenshots = false, changingConfigurations = false))
        assertFalse("a rotation is not leaving", wipeRevealsOnStop(sdk = 32, blockScreenshots = false, changingConfigurations = true))
    }

    @Test fun stoppingTheActivityDispatchesTheWipeExactlyWhenTheRuleSays() {
        val sdk = android.os.Build.VERSION.SDK_INT
        for (block in listOf(false, true)) {
            launch("private-keys", block)
            model.app.clearDispatched()
            scenario!!.moveToState(androidx.lifecycle.Lifecycle.State.CREATED) // runs onStop
            rule.waitForIdle()
            val wiped = model.app.dispatched().contains(Action.Ui(UiAction.AppBackgrounded))
            assertEquals("API $sdk, setting $block", wipeRevealsOnStop(sdk, block, false), wiped)
            scenario!!.close(); scenario = null
        }
    }
}
