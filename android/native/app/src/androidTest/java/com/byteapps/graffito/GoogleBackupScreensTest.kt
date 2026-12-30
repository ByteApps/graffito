package com.byteapps.graffito

import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.text.TextLayoutResult
import com.byteapps.graffito.ui.ScreenViews
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.CloudBackupAskAnswer
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.OnboardingAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction

/** Every Google backup fixture: what the screen shows of the shell's fields, and what each control sends. */
class GoogleBackupScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private val s = BackupScreen(rule)

    private val previousHardKeyboardIme = TestEnv.getSetting("secure", "show_ime_with_hard_keyboard")

    @After fun stop() {
        s.close()
        TestEnv.restoreSetting("secure", "show_ime_with_hard_keyboard", previousHardKeyboardIme)
    }

    private fun ui(a: UiAction) = Action.Ui(a)
    private fun inside(root: String, text: String) = rule.onNode(hasText(text) and hasAnyAncestor(hasTestTag(root)), useUnmergedTree = true)
    private fun texts(text: String) = rule.onAllNodesWithText(text, useUnmergedTree = true).fetchSemanticsNodes().size
    private fun live(n: SemanticsNode) = n.config.getOrNull(SemanticsProperties.LiveRegion)
    private fun alphaOf(text: String): Float {
        val r = mutableListOf<TextLayoutResult>()
        rule.onNodeWithText(text, useUnmergedTree = true).fetchSemanticsNode().config[SemanticsActions.GetTextLayoutResult].action!!(r)
        return r.first().layoutInput.style.color.alpha
    }

    private val density = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density

    private val switchFixtures = listOf("backup-words-google-checking") + WORDS_SWITCHES + IMPORT_SWITCHES + SETTINGS_SWITCHES

    @Test fun theSwitchShowsWhatTheShellSaysInEveryState() {
        s.launch(s.fixture(switchFixtures.first()))
        for (name in switchFixtures) {
            val v = s.fixture(name)
            s.show(v)
            val row = rule.onNodeWithTag(Ids.SET_CLOUD_BACKUP).performScrollTo()
            val node = row.fetchSemanticsNode()
            assertEquals(name, Role.Switch, node.config[SemanticsProperties.Role])
            assertEquals(name, if (v.ui.icloudBackup) "On" else "Off", node.config[SemanticsProperties.StateDescription])
            if (v.ui.icloudBackup) row.assertIsSelected() else row.assertIsNotSelected()
            assertEquals("$name: the shell's words, once", 1, texts(v.ui.cloudBackupNote))
            // The reason is never dimmed; the title is, with the switch.
            assertEquals(name, 1f, alphaOf(v.ui.cloudBackupNote), 0.01f)
            assertEquals(name, if (v.ui.icloudEnabled) 1f else 0.38f, alphaOf(BACKUP_LABEL), 0.01f)
            // The warning icon (20 dp and a gap of 8) pushes the reason in from the title's edge, only while removing.
            // The same where the reason is the hint's, under the row.
            fun left(t: String) = rule.onNodeWithText(t, useUnmergedTree = true).fetchSemanticsNode().positionInRoot.x
            assertEquals("$name: the icon", if (v.ui.cloudBackupRemoving) 28f else 0f, (left(v.ui.cloudBackupNote) - left(BACKUP_LABEL)) / density, 1f)
            if (v.ui.icloudEnabled) s.tap(Ids.SET_CLOUD_BACKUP, ui(UiAction.SetIcloudBackup(!v.ui.icloudBackup))) else row.assertIsNotEnabled()
            // The buttons are in Settings only, each by its own field.
            val here = v.ui.screen == Route.SETTINGS
            assertEquals(name, if (here && v.ui.cloudBackupCanSetLock) 1 else 0, s.count(Ids.SET_SCREEN_LOCK))
            assertEquals(name, if (here && v.ui.cloudBackupCanKeepOff) 1 else 0, s.count(Ids.KEEP_CLOUD_BACKUP_OFF))
            assertEquals(name, if (here && v.ui.cloudBackupOtherKey) 1 else 0, s.count(Ids.REMOVE_OTHER_CLOUD_BACKUP))
            if (s.count(Ids.SET_SCREEN_LOCK) == 1) s.tapSetScreenLock()
            if (s.count(Ids.KEEP_CLOUD_BACKUP_OFF) == 1) s.tap(Ids.KEEP_CLOUD_BACKUP_OFF, ui(UiAction.KeepCloudBackupOff))
            if (s.count(Ids.REMOVE_OTHER_CLOUD_BACKUP) == 1) s.tap(Ids.REMOVE_OTHER_CLOUD_BACKUP, ui(UiAction.RemoveOtherCloudBackup))
        }
    }

    /** Where the shell offers no backup, as in every build today, nothing of it is on any screen. */
    @Test fun withoutTheShellsFieldsNothingIsShown() {
        s.launch(s.fixture("backup-words"))
        for (name in listOf("backup-words", "import-key", "settings", "notebooks", "onboarding", "onboarding-saved-key", "onboarding-key-lost")) {
            s.show(s.fixture(name))
            for (tag in listOf(
                Ids.SET_CLOUD_BACKUP, Ids.SET_SCREEN_LOCK, Ids.KEEP_CLOUD_BACKUP_OFF, Ids.REMOVE_OTHER_CLOUD_BACKUP, Ids.MODAL_ASK_GOOGLE_BACKUP,
                Ids.MODAL_REPLACE_GOOGLE_BACKUP, Ids.MODAL_REMOVE_OTHER_GOOGLE_BACKUP, Ids.MODAL_RESTORE_FROM_BACKUP,
            )) assertEquals("$name: $tag", 0, s.count(tag))
            assertEquals(name, if (name == "onboarding-saved-key") 1 else 0, s.count(Ids.SAVED_KEY_NOTICE))
            assertEquals(name, if (name == "onboarding-saved-key") 1 else 0, texts("A saved key was found on this phone."))
        }
    }

    /** The first answer brings a longer text and may turn the switch on. Neither the words nor the switch move. */
    @Test fun theFirstAnswerMovesNothing() {
        s.launch(s.fixture("backup-words-google-checking"))
        val words = { rule.onNodeWithTag(Ids.BACKUP_WORDS).fetchSemanticsNode().positionInRoot }
        val before = words()
        s.show(s.fixture("backup-words-google-on"))
        assertEquals(before, words())
        s.assertTheSwitchStays("backup-words-google-on", WORDS_SWITCHES)
    }

    @Test fun noAnswerMovesTheSwitchOnTheImportPageOrInSettings() {
        s.launch(s.fixture("import-google-off"))
        s.assertTheSwitchStays("import-google-off", IMPORT_SWITCHES)
        s.launch(s.fixture("settings-google-off"))
        s.assertTheSwitchStays("settings-google-off", SETTINGS_SWITCHES)
    }

    @Test fun theHintInSettingsOpensTheDetail() {
        val v = s.fixture("settings-google-on")
        s.launch(v)
        val (what, risk) = paragraphs(v.ui.cloudBackupInfo)
        assertTrue(risk, risk.startsWith("If you remove this phone's screen lock"))
        assertEquals("the detail is behind the button", 0, texts(what) + texts(risk))
        rule.onNode(androidx.compose.ui.test.hasContentDescription("More about Google backup")).settledClick(rule)
        // The risk is a paragraph of its own.
        rule.waitUntil(WAIT_MS) { texts(what) == 1 && texts(risk) == 1 }
        val (first, second) = listOf(what, risk).map { rule.onNodeWithText(it, useUnmergedTree = true).fetchSemanticsNode() }
        assertEquals(12f, (second.positionInRoot.y - first.positionInRoot.y - first.size.height) / density, 1f)
        rule.onNodeWithText("Close").settledClick(rule)
        rule.waitUntil(WAIT_MS) { texts(what) + texts(risk) == 0 }
    }

    /** The choice is on while the switch shows off: the risk is said there too. */
    @Test fun theRiskIsSaidWhileTheSwitchShowsOff() {
        val v = s.fixture("settings-google-on-not-ready")
        s.launch(v)
        rule.onNodeWithTag(Ids.SET_CLOUD_BACKUP).assertIsNotSelected()
        s.openBackupInfo()
        for (text in paragraphs(v.ui.cloudBackupInfo)) assertEquals(text, 1, texts(text))
        rule.onNodeWithText("Close").settledClick(rule)
    }

    /** The backup is off for a missing screen lock: its detail does not ask to turn it off, beside a switch that can't be moved. */
    @Test fun theDetailWithoutAScreenLockAsksForNoSwitch() {
        val v = s.fixture("settings-google-removing-no-lock")
        s.launch(v)
        rule.onNodeWithTag(Ids.SET_CLOUD_BACKUP).assertIsNotSelected().assertIsNotEnabled()
        s.openBackupInfo()
        for (text in paragraphs(v.ui.cloudBackupInfo)) assertEquals(text, 1, texts(text))
        assertTrue(v.ui.cloudBackupInfo, "off first" !in v.ui.cloudBackupInfo && "wait until Graffito says the copy was removed" in v.ui.cloudBackupInfo)
        rule.onNodeWithText("Close").settledClick(rule)
    }

    /** An erase that failed has the error icon (20 dp and a gap of 8) before its line; the other two lines have none. */
    @Test fun aFailedEraseHasTheErrorIcon() {
        s.launch(s.fixture("settings-erase-checking"))
        fun left(name: String): Float {
            val v = s.fixture("settings-erase-$name")
            s.show(v)
            rule.onNodeWithText(v.ui.status).assertExists()
            return rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode().positionInRoot.x / density
        }
        val plain = left("checking")
        for ((name, icon) in listOf("too-long" to 28f, "not-saved" to 28f, "not-confirmed" to 0f)) assertEquals(name, icon, left(name) - plain, 1f)
        // By the shell's field, never by the words.
        for (failed in listOf(false, true)) {
            val v = s.fixture("settings-erase-" + if (failed) "checking" else "too-long")
            s.show(v.copy(ui = v.ui.copy(statusEraseFailed = failed)))
            rule.onNodeWithText(v.ui.status).assertExists()
            val at = rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode().positionInRoot.x / density
            assertEquals("${v.ui.status} failed=$failed", if (failed) 28f else 0f, at - plain, 1f)
        }
    }

    @Test fun welcomeShowsTheShellsNoteAndItsDoors() {
        s.launch(s.fixture("welcome-saved-key-from-backup"))
        for (name in listOf("welcome-saved-key-from-backup", "welcome-saved-key-backup-no-lock", "welcome-saved-key-backup-damaged", "welcome-removing-previous-key")) {
            val v = s.fixture(name)
            s.show(v)
            inside(Ids.SAVED_KEY_NOTICE, v.onboarding.savedKeyNote).assertExists()
            assertEquals(name, LiveRegionMode.Polite, live(rule.onNodeWithTag(Ids.SAVED_KEY_NOTICE).fetchSemanticsNode()))
            assertEquals(name, 0, texts("A saved key was found on this phone."))
            val blocked = v.onboarding.savedKeyBlockedReason
            val offers = v.onboarding.savedKeyPresent && !v.onboarding.savedKeyDamaged
            assertEquals(name, if (offers) 1 else 0, s.count(Ids.RESTORE_SAVED_KEY))
            assertEquals(name, 1, s.count(Ids.DOOR_IMPORT))
            assertEquals(name, 1, s.count(Ids.DOOR_CREATE_DEVICE))
            if (offers && blocked.isEmpty()) s.tap(Ids.RESTORE_SAVED_KEY, Action.Onboarding(OnboardingAction.RestoreSavedKey))
            assertEquals(name, if (blocked.isEmpty()) 0 else 1, s.count(Ids.SET_SCREEN_LOCK))
            if (blocked.isNotEmpty()) {
                rule.onNodeWithText(blocked).assertExists()
                rule.onNodeWithTag(Ids.RESTORE_SAVED_KEY).assertIsNotEnabled()
                s.tapSetScreenLock()
            }
            s.tap(Ids.DOOR_IMPORT, Action.Onboarding(OnboardingAction.DoorImport))
        }
    }

    /** With a damaged copy "I already have a key" is the first door, where "Continue with saved key" was. */
    @Test fun aDamagedCopyPutsTheImportFirst() {
        s.launch(s.fixture("welcome-saved-key-backup-damaged"))
        fun top(tag: String) = rule.onNodeWithTag(tag).fetchSemanticsNode().positionInRoot.y
        assertTrue(top(Ids.DOOR_IMPORT) < top(Ids.DOOR_CREATE_DEVICE))
        s.show(s.fixture("welcome-saved-key-from-backup"))
        assertTrue(top(Ids.DOOR_IMPORT) > top(Ids.DOOR_CREATE_DEVICE))
    }

    @Test fun welcomeSaysHowARestoreEnded() {
        s.launch(s.fixture("welcome-restore-ended"))
        for (name in listOf("welcome-restore-ended", "welcome-restore-not-stored", "welcome-restore-stored-not-opened")) {
            val v = s.fixture(name)
            s.show(v)
            rule.onNodeWithText(v.ui.status).assertExists()
            val line = rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode()
            assertEquals(name, LiveRegionMode.Polite, live(line))
            // The warning icon and its gap are before the text: 28 dp in from the button under it.
            val density = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
            val left = rule.onNodeWithTag(Ids.RESTORE_SAVED_KEY).fetchSemanticsNode().positionInRoot.x
            assertEquals("$name: the icon", 28f, (line.positionInRoot.x - left) / density, 1f)
            // Stored: it is this phone's own key from then on.
            assertEquals(name, if (v.onboarding.savedKeyFromBackup) 0 else 1, texts("A saved key was found on this phone."))
            s.tap(Ids.RESTORE_SAVED_KEY, Action.Onboarding(OnboardingAction.RestoreSavedKey))
        }
    }

    /** The warning's two paragraphs are two texts, 12 dp apart; the create goes on only after "Replace key". */
    @Test fun theReplaceWarningWithNoLockHasItsOwnFirstParagraph() {
        val v = s.fixture("modal-replace-saved-key-backup-no-lock")
        s.launch(v)
        rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).settledClick(rule)
        rule.waitUntil(WAIT_MS) { s.count(Ids.KEY_LOST_CONFIRM) == 1 }
        val (first, second) = v.onboarding.createReplaceWarning.split("\n\n").map { inside(Ids.KEY_LOST_CONFIRM, it).fetchSemanticsNode() }
        val density = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
        assertEquals(12f, (second.positionInRoot.y - first.positionInRoot.y - first.size.height) / density, 1f)
        s.tap(Ids.NAV_BACK, null)
    }

    @Test fun theOneQuestionSendsEachAnswer() {
        for (name in listOf("modal-ask-google-backup", "modal-ask-google-backup-copy-there")) {
            val v = s.fixture(name)
            s.launch(v)
            val body = paragraphs(v.ui.cloudBackupAskBody)
            assertEquals("$name: what No thanks removes is a paragraph of its own", if ("copy-there" in name) 2 else 1, body.size)
            for (text in body) inside(Ids.MODAL_ASK_GOOGLE_BACKUP, text).assertExists()
            assertEquals("the question sends nothing by itself", emptyList<Action>(), s.actions())
            s.tap(Ids.ANSWER_CLOUD_BACKUP_ASK, ui(UiAction.AnswerCloudBackupAsk(CloudBackupAskAnswer.BACK_UP)), "Back up")
            s.tap(Ids.ANSWER_CLOUD_BACKUP_ASK, ui(UiAction.AnswerCloudBackupAsk(CloudBackupAskAnswer.NO_THANKS)), "No thanks")
            // The question comes once: a tap outside, meant for the list, is no answer to it.
            s.sentBy(emptyList()) { tapOutside() }
            // Back must never be "No thanks", which can remove the copy.
            s.sentBy(listOf(ui(UiAction.AnswerCloudBackupAsk(CloudBackupAskAnswer.DISMISSED)))) { TestEnv.systemBack() }
        }
    }

    /** The left edge of the window, half way down: beside every dialog. */
    private fun tapOutside() {
        val h = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.heightPixels
        TestEnv.shell("input tap 12 ${h / 2}")
    }

    @Test fun theTwoQuestionsThatTakeAKeyAwaySendTheirAnswers() {
        for ((name, tag, confirm) in listOf(
            Triple("modal-replace-google-backup", Ids.CONFIRM_REPLACE_CLOUD_BACKUP, UiAction.ConfirmReplaceCloudBackup),
            Triple("modal-remove-other-google-backup", Ids.CONFIRM_REMOVE_OTHER_CLOUD_BACKUP, UiAction.ConfirmRemoveOtherCloudBackup),
        )) {
            s.launch(s.fixture(name))
            s.tap(tag, ui(confirm))
            val cancel = ui(UiAction.CancelCloudBackupQuestion)
            s.tap(Ids.CANCEL_CLOUD_BACKUP_QUESTION, cancel)
            s.sentBy(listOf(cancel)) { TestEnv.systemBack() }
            s.sentBy(listOf(cancel)) { tapOutside() }
        }
    }

    /** "Replace key" can open right where "Back up" was tapped. */
    @Test fun aQuestionCannotBeAnsweredAtOnce() {
        s.launch(s.fixture("modal-ask-google-backup"))
        s.tap(Ids.ANSWER_CLOUD_BACKUP_ASK, ui(UiAction.AnswerCloudBackupAsk(CloudBackupAskAnswer.BACK_UP)), "Back up")
        rule.mainClock.autoAdvance = false
        s.show(s.fixture("notebooks").let { it.copy(modals = listOf(Modal.REPLACE_GOOGLE_BACKUP)) })
        repeat(10) { rule.mainClock.advanceTimeByFrame(); rule.waitForIdle() }
        rule.onNodeWithTag(Ids.CONFIRM_REPLACE_CLOUD_BACKUP).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.CANCEL_CLOUD_BACKUP_QUESTION).assertIsEnabled()
        rule.mainClock.advanceTimeBy(600)
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.CONFIRM_REPLACE_CLOUD_BACKUP).assertIsEnabled()
        rule.mainClock.autoAdvance = true
    }

    /** Nor closed at once, by back or beside it. The clock stands still for the last back too, so that one proves the first. */
    @Test fun aQuestionCannotBeDismissedAtOnce() {
        for ((name, dismissal) in listOf(
            "modal-ask-google-backup" to UiAction.AnswerCloudBackupAsk(CloudBackupAskAnswer.DISMISSED),
            "modal-replace-google-backup" to UiAction.CancelCloudBackupQuestion,
            "modal-remove-other-google-backup" to UiAction.CancelCloudBackupQuestion,
        )) {
            val v = s.fixture(name)
            s.launch(v.copy(modals = emptyList()))
            rule.mainClock.autoAdvance = false
            s.show(v)
            repeat(10) { rule.mainClock.advanceTimeByFrame(); rule.waitForIdle() }
            assertEquals("$name is up", 1, rule.onAllNodes(androidx.compose.ui.test.isDialog()).fetchSemanticsNodes().size)
            s.sentBy(emptyList()) { TestEnv.systemBack() }
            s.sentBy(emptyList()) { tapOutside() }
            rule.mainClock.advanceTimeBy(600)
            rule.waitForIdle()
            s.sentBy(listOf(ui(dismissal))) { TestEnv.systemBack() }
            rule.mainClock.autoAdvance = true
        }
    }

    @Test fun theRestoreStartsWithTheShellsNetworkAndSendsThePicks() {
        TestEnv.shell("settings put secure show_ime_with_hard_keyboard 1") // an emulator can have a hard one
        for ((name, start) in listOf("modal-restore-from-backup" to "mainnet", "modal-restore-from-backup-test-key" to "testnet4")) {
            val v = s.fixture(name)
            s.launch(v)
            for (n in v.ui.restoreNetworks) rule.onNodeWithTag(Ids.restoreNetwork(n)).run { if (n == start) assertIsSelected() else assertIsNotSelected() }
            s.tap(Ids.CONFIRM_RESTORE, ui(UiAction.ConfirmRestore(start, "0")))
        }
        s.tap(Ids.restoreNetwork("signet"), null)
        rule.onNodeWithTag(Ids.restoreNetwork("signet")).assertIsSelected()
        // As typed: the shell says what it refuses.
        rule.onNodeWithTag(Ids.RESTORE_ACCOUNT_FIELD).performTextReplacement("007")
        rule.waitUntil(WAIT_MS) { TestEnv.keyboardShown() }
        s.tap(Ids.CONFIRM_RESTORE, ui(UiAction.ConfirmRestore("signet", "007")))
        s.awaitKeyboardGone() // or it covers the refusal
        // The refusal leaves both picks as they are.
        s.show(s.fixture("modal-restore-from-backup-test-key").let { it.copy(ui = it.ui.copy(restoreRefused = s.fixture("modal-restore-from-backup-account-refused").ui.restoreRefused)) })
        rule.onNodeWithTag(Ids.restoreNetwork("signet")).assertIsSelected()
        s.tap(Ids.CONFIRM_RESTORE, ui(UiAction.ConfirmRestore("signet", "007")))
        s.tap(Ids.CANCEL_RESTORE, ui(UiAction.CancelRestore))
    }

    @Test fun aRefusalIsUnderWhatItIsAboutAndReadOut() {
        s.launch(s.fixture("modal-restore-from-backup"))
        fun top(tag: String) = rule.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().positionInRoot.y
        assertEquals(0, rule.onAllNodes(hasTestTag(Ids.RESTORE_REFUSED), useUnmergedTree = true).fetchSemanticsNodes().size)
        for (name in listOf("modal-restore-from-backup-account-refused", "modal-restore-from-backup-network-refused")) {
            val v = s.fixture(name)
            s.show(v)
            rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasTestTag(Ids.RESTORE_REFUSED), useUnmergedTree = true).fetchSemanticsNodes().size == 1 }
            val line = rule.onNodeWithTag(Ids.RESTORE_REFUSED, useUnmergedTree = true)
            line.assertIsDisplayed()
            assertEquals(LiveRegionMode.Polite, live(line.fetchSemanticsNode()))
            inside(Ids.MODAL_RESTORE_FROM_BACKUP, v.ui.restoreRefused).assertExists()
            val account = "account" in name
            assertEquals("$name: the field is in error", account, rule.onNodeWithTag(Ids.RESTORE_ACCOUNT_FIELD).fetchSemanticsNode().config.contains(SemanticsProperties.Error))
            assertTrue(name, if (account) top(Ids.RESTORE_REFUSED) > top(Ids.RESTORE_ACCOUNT_FIELD) else top(Ids.RESTORE_REFUSED) < top(Ids.RESTORE_ACCOUNT_FIELD))
            assertTrue(name, top(Ids.RESTORE_REFUSED) > top(Ids.restoreNetwork("regtest")))
        }
    }

    @Test fun whileTheRestoreRunsNothingCanBeChangedOrLeft() {
        s.launch(s.fixture("modal-restore-from-backup"))
        // Back gives the key up; a tap outside does not.
        s.sentBy(listOf(ui(UiAction.CancelRestore))) { TestEnv.systemBack() }
        s.sentBy(emptyList()) { tapOutside() }
        val v: ScreenViews = s.fixture("modal-restore-from-backup-confirming")
        s.show(v)
        for (tag in v.ui.restoreNetworks.map(Ids::restoreNetwork) + listOf(Ids.RESTORE_ACCOUNT_FIELD, Ids.CONFIRM_RESTORE, Ids.CANCEL_RESTORE)) {
            rule.onNodeWithTag(tag).assertIsNotEnabled()
        }
        rule.onNodeWithTag(Ids.CONFIRM_RESTORE).fetchSemanticsNode().let {
            assertEquals(LiveRegionMode.Polite, live(it))
            assertEquals("One moment…", it.config[SemanticsProperties.Text].joinToString("") { t -> t.text })
        }
        s.sentBy(emptyList()) { TestEnv.systemBack() }
        s.show(s.fixture("welcome-restore-not-stored"))
        assertEquals(0, s.count(Ids.MODAL_RESTORE_FROM_BACKUP))
    }

    /** The shell's own toast closes after a moment; this one keeps its action. Any other toast is as it was. */
    @Test fun theNoLockToastOffersTheScreenLock() {
        val v = s.fixture("settings-google-removing-no-lock")
        s.launch(v)
        val text = "Google backup turned off: no screen lock"
        fun toast(t: String, open: Boolean) = v.copy(ui = v.ui.copy(toastText = t, toastOpen = open, toastNonce = v.ui.toastNonce + 1))
        s.show(toast(text, true))
        rule.waitUntil(WAIT_MS) { texts(text) == 1 }
        s.show(toast(text, false))
        assertEquals(1, texts(text))
        rule.onNode(hasText("Set screen lock") and hasAnyAncestor(hasTestTag(Ids.MODAL_TOAST))).settledClick(rule)
        rule.waitUntil(WAIT_MS) { s.lockTaps.get() == 1 }
        rule.waitUntil(WAIT_MS) { texts(text) == 0 }
        val back = "Google backup is on again."
        s.show(v.copy(ui = v.ui.copy(toastText = back, toastOpen = true, toastNonce = v.ui.toastNonce + 2)))
        assertEquals(1, texts(back))
        assertEquals(0, rule.onAllNodes(hasText("Set screen lock") and hasAnyAncestor(hasTestTag(Ids.MODAL_TOAST))).fetchSemanticsNodes().size)
    }

    @Test fun aDifferentKeySaysMoreWhileACopyCanBeInTheBackup() {
        val on = s.fixture("settings-google-on")
        fun reset(v: ScreenViews) = v.copy(modals = listOf(Modal.RESET_CONFIRM))
        val adds = RESET_WITH_A_COPY
        val plain = "Your notes and funds stay on the chain. Import the same keys to get them back."
        s.launch(reset(on))
        fun inReset(text: String) = rule.onAllNodes(hasText(text) and hasAnyAncestor(hasTestTag(Ids.MODAL_RESET_CONFIRM)), useUnmergedTree = true).fetchSemanticsNodes().size
        fun said() = adds.sumOf(::inReset)
        assertEquals(2, said())
        // It promises no removal that may not happen.
        assertTrue(adds.first(), "if it can" in adds.first() && "can't read stays" in adds.first())
        // The switch shows off, and a copy of this key can be there. By the shell's field alone: three of these offer
        // no "Keep Google backup off".
        for (name in listOf("copy-from-before", "on-no-play-services", "on-not-ready", "removing-no-lock", "removing", "removed", "unreadable")) {
            val v = s.fixture("settings-google-$name")
            assertEquals("$name shows off", false, v.ui.icloudBackup)
            s.show(reset(v))
            assertEquals(name, 2, said())
            assertEquals(name, 0, inReset(plain))
        }
        for (off in listOf(s.fixture("settings-google-off"), s.fixture("settings"), on.copy(ui = on.ui.copy(cloudBackupCopyMayBeThere = false)))) {
            s.show(reset(off))
            assertEquals(0, said())
            assertEquals(1, inReset(plain))
        }
    }
}
