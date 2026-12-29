package com.byteapps.graffito

import android.content.res.Configuration
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test

/**
 * Screenshots of every Google backup fixture (`gb-<fixture>-<variant>.png`), and of the detail in Settings, in light, dark and both at the largest
 * font, from the display with the system's own settings. The secret screens show on an unbound window, as in
 * [OnboardingScreenshotsTest]. No key is real.
 */
class GoogleBackupScreenshotsTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private val s = BackupScreen(rule)
    private val previousNight = TestEnv.nightMode()
    private val previousFontScale = TestEnv.getSetting("system", "font_scale")

    @After fun restore() {
        s.close()
        TestEnv.shell("cmd uimode night $previousNight")
        TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private val fixtures = listOf(
        "backup-words-google-checking", "backup-words-google-on", "backup-words-google-no-lock", "backup-words-google-not-ready",
        "import-google-no-play-services", "import-google-off", "import-google-not-ready",
        "settings-google-on", "settings-google-on-no-play-services", "settings-google-on-not-ready", "settings-google-off", "settings-google-off-no-lock",
        "settings-google-off-not-ready", "settings-google-copy-from-before", "settings-google-saving", "settings-google-removing",
        "settings-google-removing-unknown", "settings-google-removing-no-lock", "settings-google-removed", "settings-google-different-key",
        "settings-google-unreadable", "settings-erase-checking", "settings-erase-too-long", "settings-erase-not-saved", "settings-erase-not-confirmed",
        "welcome-removing-previous-key", "welcome-saved-key-from-backup", "welcome-saved-key-backup-no-lock", "welcome-saved-key-backup-damaged",
        "modal-replace-saved-key-backup-no-lock",
        "modal-ask-google-backup", "modal-ask-google-backup-copy-there", "modal-replace-google-backup", "modal-remove-other-google-backup",
        "modal-restore-from-backup", "modal-restore-from-backup-test-key", "modal-restore-from-backup-account-refused",
        "modal-restore-from-backup-network-refused", "modal-restore-from-backup-confirming",
        "welcome-restore-ended", "welcome-restore-not-stored", "welcome-restore-stored-not-opened",
    )

    private fun pass(variant: String, night: Boolean, scale: Float) {
        TestEnv.shell("cmd uimode night ${if (night) "yes" else "no"}")
        TestEnv.setFontScale(scale)
        val overflows = mutableListOf<String>()
        for (name in fixtures) {
            // A launch for each: a dialog's own state and the scroll position never come from the one before.
            s.launch(s.fixture(name)) {
                Math.abs(it.fontScale - scale) < 0.01f && ((it.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES) == night
            }
            if (s.count(Ids.SET_CLOUD_BACKUP) == 1 && !name.startsWith("modal-")) rule.onNodeWithTag(Ids.SET_CLOUD_BACKUP).performScrollTo()
            if (name == "modal-replace-saved-key-backup-no-lock") {
                rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).settledClick(rule)
                rule.waitUntil(WAIT_MS) { s.count(Ids.KEY_LOST_CONFIRM) == 1 }
            }
            rule.waitForIdle()
            Thread.sleep(700) // the dialog's fade
            TestEnv.screenshot("gb-$name-$variant.png")
            // What the page shows only after a scroll or a tap.
            if (name == "backup-words-google-on") {
                val v = s.fixture(name)
                s.scrollToTheEnd(Ids.screen(v.ui.screen), v.ui.cloudBackupNote)
                TestEnv.screenshot("gb-$name-end-$variant.png")
            }
            if (name == "settings-google-on") {
                s.openBackupInfo()
                Thread.sleep(700)
                TestEnv.screenshot("gb-$name-info-$variant.png")
                s.scrollToTheEnd(isDialog(), s.fixture(name).ui.cloudBackupInfo)
                TestEnv.screenshot("gb-$name-info-end-$variant.png")
                rule.onNodeWithText("Close").settledClick(rule)
                rule.waitForIdle()
            }
            // These dialogs scroll at the largest font (GoogleBackupLargeFontTest); text cut off in any other way fails.
            if (scale >= 2f) overflows += TextOverflowCheck.findOverflows(rule).filterNot { "partly out of sight" in it }.map { "$name: $it" }
        }
        assertEquals(emptyList<String>(), overflows)
    }

    @Test fun light() = pass("light", night = false, scale = 1.0f)
    @Test fun dark() = pass("dark", night = true, scale = 1.0f)
    @Test fun largestFont() = pass("largest-font", night = false, scale = 2.0f)
    @Test fun darkLargestFont() = pass("dark-largest-font", night = true, scale = 2.0f)
}
