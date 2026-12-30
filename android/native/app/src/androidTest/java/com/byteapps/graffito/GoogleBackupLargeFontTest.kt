package com.byteapps.graffito

import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.performTextReplacement
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.screens.DIALOG_TEXT_MORE
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.BackupWordsAction
import uniffi.graffito_shell.CloudBackupAskAnswer
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.ModalsAction
import uniffi.graffito_shell.OnboardingAction
import uniffi.graffito_shell.UiAction

/**
 * DESIGN.md, "Accessibility baseline": the Google backup's screens and dialogs at 200% font in a 360 x 640 dp window.
 * Each is scrolled to its last element, and each of its buttons is tapped.
 */
class GoogleBackupLargeFontTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private val s = BackupScreen(rule)
    private var previousFontScale: String? = null

    @Before fun small() {
        previousFontScale = TestEnv.getSetting("system", "font_scale")
        TestEnv.shell("wm size 1080x1920")
        TestEnv.shell("wm density 480")
        TestEnv.setFontScale(2.0f)
    }

    @After fun restore() {
        s.close()
        TestEnv.shell("wm size reset")
        TestEnv.shell("wm density reset")
        TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private fun launch(name: String) = launch(s.fixture(name))
    private fun launch(v: ScreenViews) = s.launch(v) { Math.abs(it.fontScale - 2.0f) < 0.01f && it.screenWidthDp == 360 }
    private fun ui(a: UiAction) = Action.Ui(a)

    @Test fun noAnswerMovesTheSwitch() {
        for ((first, others) in listOf("backup-words-google-on" to WORDS_SWITCHES, "import-google-off" to IMPORT_SWITCHES, "settings-google-off" to SETTINGS_SWITCHES)) {
            launch(first)
            s.assertTheSwitchStays(first, others)
        }
    }

    @Test fun theSwitchInSettings() {
        launch("settings-google-removing-no-lock")
        s.tapSetScreenLock()
        s.tap(Ids.KEEP_CLOUD_BACKUP_OFF, ui(UiAction.KeepCloudBackupOff))
        rule.onNodeWithTag(Ids.OPEN_RESET_CONFIRM).performScrollTo().assertIsDisplayed()
        s.show(s.fixture("settings-google-different-key"))
        s.tap(Ids.SET_CLOUD_BACKUP, ui(UiAction.SetIcloudBackup(true)))
        s.tap(Ids.REMOVE_OTHER_CLOUD_BACKUP, ui(UiAction.RemoveOtherCloudBackup))
        val unreadable = s.fixture("settings-google-unreadable")
        s.show(unreadable)
        rule.onNodeWithText(unreadable.ui.cloudBackupNote, useUnmergedTree = true).performScrollTo()
        s.assertWhollyShown(unreadable.ui.cloudBackupNote)
        s.tap(Ids.REMOVE_OTHER_CLOUD_BACKUP, ui(UiAction.RemoveOtherCloudBackup))
        val on = s.fixture("settings-google-on")
        s.show(on)
        s.tap(Ids.SET_CLOUD_BACKUP, ui(UiAction.SetIcloudBackup(false)))
        // The hint's last line keeps its distance from the divider over the next row.
        val hint = rule.onNodeWithText(on.ui.cloudBackupNote, useUnmergedTree = true).fetchSemanticsNode()
        val next = rule.onNodeWithTag(Ids.OPEN_ACCOUNT_PICKER).fetchSemanticsNode()
        val density = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
        val gap = (next.positionInRoot.y - hint.positionInRoot.y - hint.size.height) / density
        org.junit.Assert.assertTrue("$gap dp under the hint", gap >= 12f)
        s.openBackupInfo()
        // Its end is the sentence about the risk.
        org.junit.Assert.assertTrue("Google may get the copy without end-to-end encryption" in on.ui.cloudBackupInfo)
        val risk = paragraphs(on.ui.cloudBackupInfo).last()
        s.scrollToTheEnd(isDialog(), risk)
        rule.onNodeWithText("Close").settledClick(rule)
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasText(risk)).fetchSemanticsNodes().isEmpty() }
    }

    /** The choice is on and the switch shows off: the hint, its detail with the risk and the button under it. */
    @Test fun theChoiceIsOnAndNotReady() {
        val v = s.fixture("settings-google-on-not-ready")
        launch(v)
        s.openBackupInfo()
        s.scrollToTheEnd(isDialog(), paragraphs(v.ui.cloudBackupInfo).last())
        rule.onNodeWithText("Close").settledClick(rule)
        s.tap(Ids.KEEP_CLOUD_BACKUP_OFF, ui(UiAction.KeepCloudBackupOff))
    }

    /** A dialog's text that goes on below says so with an arrow, all of it in sight; at the end there is none, and a short text has none. */
    @Test fun aLongDialogTextShowsThatMoreIsBelow() {
        val v = s.fixture("settings-google-removing-no-lock")
        launch(v)
        s.openBackupInfo()
        rule.waitUntil(WAIT_MS) { s.count(DIALOG_TEXT_MORE) == 1 }
        val arrow = rule.onNodeWithTag(DIALOG_TEXT_MORE).fetchSemanticsNode()
        org.junit.Assert.assertEquals("the whole arrow is in sight", arrow.size.height.toFloat(), arrow.boundsInWindow.height, 1f)
        org.junit.Assert.assertTrue("over the button", arrow.boundsInWindow.bottom <= rule.onNodeWithText("Close").fetchSemanticsNode().boundsInWindow.top)
        s.scrollToTheEnd(isDialog(), paragraphs(v.ui.cloudBackupInfo).last())
        rule.waitUntil(WAIT_MS) { s.count(DIALOG_TEXT_MORE) == 0 }
        rule.onNodeWithText("Close").settledClick(rule)
        s.show(v.copy(ui = v.ui.copy(cloudBackupInfo = "Short.")))
        s.openBackupInfo()
        rule.onNodeWithText("Short.").assertIsDisplayed()
        org.junit.Assert.assertEquals(0, s.count(DIALOG_TEXT_MORE))
        rule.onNodeWithText("Close").settledClick(rule)
    }

    /** An erase says each of its lines in the pinned bar, and the list still ends above it. */
    @Test fun theLinesOfAnErase() {
        launch("settings-erase-checking")
        for (name in listOf("checking", "too-long", "not-saved", "not-confirmed").map { "settings-erase-$it" }) {
            val v = s.fixture(name)
            s.show(v)
            s.assertWhollyShown(v.ui.status)
            s.assertEndsAboveTheStatus(Ids.OPEN_ACCOUNT_PICKER)
            s.tap(Ids.OPEN_RESET_CONFIRM, ui(UiAction.OpenResetConfirm))
        }
    }

    /** The card is taller than what is left of the page: scrolled to the end, its last line is all above the pinned bar. */
    @Test fun theBackupCardEndsAboveThePinnedBar() {
        val words = s.fixture("backup-words-google-on")
        launch(words)
        s.scrollToTheEnd(Ids.screen(words.ui.screen), words.ui.cloudBackupNote)
        val bar = rule.onNodeWithTag(Ids.BACKUP_CONTINUE).fetchSemanticsNode().boundsInWindow.top
        val note = rule.onNodeWithText(words.ui.cloudBackupNote, useUnmergedTree = true).fetchSemanticsNode()
        val lines = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
        note.config[androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult].action!!(lines)
        val last = lines.single().lineCount - 1
        val top = note.positionInWindow.y + lines.single().getLineTop(last)
        val bottom = note.positionInWindow.y + lines.single().getLineBottom(last)
        val shown = note.boundsInWindow // what the page cuts off is not in it
        org.junit.Assert.assertTrue("the last line, $top to $bottom, shown to ${shown.bottom}, the bar at $bar", top >= shown.top - 1f && bottom <= shown.bottom + 1f && bottom <= bar)
        val card = rule.onNodeWithTag(Ids.SET_CLOUD_BACKUP).fetchSemanticsNode()
        val end = card.positionInWindow.y + card.size.height
        org.junit.Assert.assertTrue("the card ends at $end, the bar is at $bar", end <= bar)
    }

    @Test fun theSwitchOnTheKeyPages() {
        val words = s.fixture("backup-words-google-on")
        launch(words)
        s.scrollToTheEnd(Ids.screen(words.ui.screen), words.ui.cloudBackupNote)
        s.tap(Ids.SET_CLOUD_BACKUP, ui(UiAction.SetIcloudBackup(false)))
        s.tap(Ids.BACKUP_CONTINUE, Action.BackupWords(BackupWordsAction.BACKUP_CONTINUE))
        val import = s.fixture("import-google-off")
        s.show(import)
        rule.waitUntil(WAIT_MS) { s.count(Ids.IMPORT_FIELD) == 1 && s.count(Ids.BACKUP_WORDS) == 0 }
        rule.onNodeWithTag(Ids.SET_CLOUD_BACKUP).performScrollTo()
        s.tap(Ids.SET_CLOUD_BACKUP, ui(UiAction.SetIcloudBackup(true)))
        rule.onNodeWithText(import.ui.cloudBackupNote, useUnmergedTree = true).performScrollTo().assertIsDisplayed()
    }

    @Test fun welcome() {
        launch("welcome-saved-key-backup-no-lock")
        s.tapSetScreenLock()
        for (name in listOf("welcome-saved-key-backup-no-lock", "welcome-saved-key-backup-damaged", "welcome-removing-previous-key", "welcome-saved-key-from-backup", "welcome-restore-ended")) {
            val v = s.fixture(name)
            s.show(v)
            if (v.onboarding.savedKeyPresent && !v.onboarding.savedKeyDamaged && v.onboarding.savedKeyBlockedReason.isEmpty()) {
                s.tap(Ids.RESTORE_SAVED_KEY, Action.Onboarding(OnboardingAction.RestoreSavedKey))
            }
            s.tap(Ids.DOOR_IMPORT, Action.Onboarding(OnboardingAction.DoorImport))
            rule.onNodeWithTag(Ids.MORE_OPTIONS).performScrollTo().assertIsDisplayed()
        }
    }

    @Test fun theReplaceWarningOnWelcome() {
        val v = s.fixture("modal-replace-saved-key-backup-no-lock")
        launch(v)
        rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).settledClick(rule)
        rule.waitUntil(WAIT_MS) { s.count(Ids.KEY_LOST_CONFIRM) == 1 }
        s.scrollToTheEnd(Ids.KEY_LOST_CONFIRM, v.onboarding.createReplaceWarning.substringAfter("\n\n"))
        s.tap(Ids.NAV_BACK, null)
        rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).settledClick(rule)
        rule.waitUntil(WAIT_MS) { s.count(Ids.KEY_LOST_CONFIRM_CREATE) == 1 }
        rule.onNodeWithTag(Ids.KEY_LOST_CONFIRM_CREATE).settledClick(rule)
        rule.waitUntil(WAIT_MS) { Action.Onboarding(OnboardingAction.DoorCreateDevice(24)) in s.actions() }
    }

    @Test fun theQuestionsAboutTheBackup() {
        for (name in listOf("modal-ask-google-backup", "modal-ask-google-backup-copy-there")) {
            val v = s.fixture(name)
            launch(v)
            // What "No thanks" takes away is read without a scroll.
            if ("copy-there" in name) s.assertWhollyShown(paragraphs(v.ui.cloudBackupAskBody).first())
            s.scrollToTheEnd(Ids.MODAL_ASK_GOOGLE_BACKUP, paragraphs(v.ui.cloudBackupAskBody).last())
            s.tap(Ids.ANSWER_CLOUD_BACKUP_ASK, ui(UiAction.AnswerCloudBackupAsk(CloudBackupAskAnswer.BACK_UP)), "Back up")
            s.tap(Ids.ANSWER_CLOUD_BACKUP_ASK, ui(UiAction.AnswerCloudBackupAsk(CloudBackupAskAnswer.NO_THANKS)), "No thanks")
        }
        launch("modal-replace-google-backup")
        s.scrollToTheEnd(Ids.MODAL_REPLACE_GOOGLE_BACKUP, "This phone's Google backup holds a different key, or a copy Graffito can't read. Backing up this key removes that one from this phone's Google backup. Make sure you still have its recovery phrase or key backup.")
        s.tap(Ids.CONFIRM_REPLACE_CLOUD_BACKUP, ui(UiAction.ConfirmReplaceCloudBackup))
        s.tap(Ids.CANCEL_CLOUD_BACKUP_QUESTION, ui(UiAction.CancelCloudBackupQuestion))
        launch("modal-remove-other-google-backup")
        s.scrollToTheEnd(Ids.MODAL_REMOVE_OTHER_GOOGLE_BACKUP, "Make sure you still have its recovery phrase or key backup.")
        s.tap(Ids.CONFIRM_REMOVE_OTHER_CLOUD_BACKUP, ui(UiAction.ConfirmRemoveOtherCloudBackup))
        s.tap(Ids.CANCEL_CLOUD_BACKUP_QUESTION, ui(UiAction.CancelCloudBackupQuestion))
    }

    @Test fun aDifferentKeyWithACopyAndWithout() {
        for ((name, last) in listOf("settings-google-on" to RESET_WITH_A_COPY.last(), "settings-google-off" to "Your notes and funds stay on the chain. Import the same keys to get them back.")) {
            launch(s.fixture(name).copy(modals = listOf(Modal.RESET_CONFIRM)))
            s.scrollToTheEnd(Ids.MODAL_RESET_CONFIRM, last)
            s.tap(Ids.RESET_IDENTITY, Action.Modals(ModalsAction.ResetIdentity))
            s.tap(Ids.NAV_BACK, ui(UiAction.NavBack), "Cancel")
        }
    }

    /** With the keyboard up as well: the account is typed by a tap on the field. */
    @Test fun theRestore() {
        launch("modal-restore-from-backup")
        s.scrollToTheEnd(Ids.MODAL_RESTORE_FROM_BACKUP, "If you never chose an account, it is 0.")
        s.tap(Ids.CANCEL_RESTORE, ui(UiAction.CancelRestore))
        for (n in listOf("regtest", "signet", "testnet4", "mainnet", "testnet4")) s.tap(Ids.restoreNetwork(n), null)
        rule.onNodeWithTag(Ids.RESTORE_ACCOUNT_FIELD).settledClick(rule)
        rule.onNodeWithTag(Ids.RESTORE_ACCOUNT_FIELD).performTextReplacement("12")
        s.tap(Ids.CONFIRM_RESTORE, ui(UiAction.ConfirmRestore("testnet4", "12")))
        for (name in listOf("modal-restore-from-backup-account-refused", "modal-restore-from-backup-network-refused")) {
            launch(name)
            // The refusal is brought into view by itself.
            rule.waitUntil(WAIT_MS) {
                rule.onAllNodes(androidx.compose.ui.test.hasTestTag(Ids.RESTORE_REFUSED), useUnmergedTree = true).fetchSemanticsNodes().singleOrNull()?.let { it.boundsInRoot.height > 0f } == true
            }
            s.scrollToTheEnd(Ids.MODAL_RESTORE_FROM_BACKUP, if ("account" in name) s.fixture(name).ui.restoreRefused else "If you never chose an account, it is 0.")
            s.tap(Ids.CONFIRM_RESTORE, ui(UiAction.ConfirmRestore(if ("account" in name) "mainnet" else "testnet4", "0")))
            s.tap(Ids.CANCEL_RESTORE, ui(UiAction.CancelRestore))
        }
    }
}
