package com.byteapps.graffito

import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.filterToOne
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.assertTextContains
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.AccountPickerAction
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.BackupWordsAction
import uniffi.graffito_shell.DiceAction
import uniffi.graffito_shell.EntropySourceAction
import uniffi.graffito_shell.ImportKeyAction
import uniffi.graffito_shell.OnboardingAction
import uniffi.graffito_shell.QuizAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * The seven Wave 1 screens and the dice-clear dialog in the real activity on
 * their bridge fixtures: the screen renders, its controls exist by tag, each
 * primary action dispatches the expected `Action` (`dispatched()`), text
 * fields send the expected `ViewInput` (`inputs()`), and the back control and
 * system back send `NavBack`.
 */
class WaveOneScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel

    @After fun tearDown() { scenario?.close() }

    private fun launch(fixture: String, route: Route? = null) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s ->
            s.onActivity { model = it.model }
        }
        rule.waitUntil(10_000) { model.ready.value }
        if (route != null) rule.onNodeWithTag(Ids.screen(route)).assertIsDisplayed()
        model.app.clearDispatched()
        model.app.clearInputs()
    }

    private fun waitDispatched(want: List<Action>) {
        rule.waitUntil(WAIT_MS) { model.app.dispatched() == want }
        assertEquals(want, model.app.dispatched())
    }

    private fun waitInputs(want: List<ViewInput>) {
        rule.waitUntil(WAIT_MS) { model.app.inputs() == want }
        assertEquals(want, model.app.inputs())
    }

    private fun scrolled(n: androidx.compose.ui.test.SemanticsNodeInteraction) =
        try { n.performScrollTo() } catch (e: AssertionError) { n } // a fixed (non-scrolling) part of the screen

    private fun tap(tag: String) { scrolled(rule.onNodeWithTag(tag)).performClick() }

    private fun hideKeyboard() {
        scenario!!.onActivity {
            androidx.core.view.WindowCompat.getInsetsController(it.window, it.window.decorView)
                .hide(androidx.core.view.WindowInsetsCompat.Type.ime())
        }
        rule.waitForIdle()
        Thread.sleep(500)
    }
    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    private fun backSendsNavBack() {
        hideKeyboard()
        rule.onNodeWithTag(Ids.NAV_BACK).performClick()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
        model.app.clearDispatched()
        TestEnv.systemBack()
        // A focused text field may spend the first system back on closing the keyboard.
        val want = listOf(Action.Ui(UiAction.NavBack))
        try { rule.waitUntil(WAIT_MS / 2) { model.app.dispatched() == want } } catch (e: Throwable) { TestEnv.systemBack() }
        waitDispatched(want)
    }

    @Test fun welcomeWithoutASavedKeyMakesCreateThePrimaryAndSendsEveryCreatePathAsOneAction() {
        launch("onboarding", Route.ONBOARDING)
        rule.onNodeWithText("Write notes that live on Bitcoin.").assertIsDisplayed()
        assertEquals("no saved key in this fixture", 0, count(Ids.RESTORE_SAVED_KEY))
        assertEquals("the menu is closed", 0, count(Ids.MORE_OPTIONS_MENU))
        tap(Ids.DOOR_CREATE_DEVICE)
        tap(Ids.DOOR_IMPORT)
        rule.onNodeWithTag(Ids.MORE_OPTIONS).performClick()
        rule.onNodeWithTag(Ids.MORE_OPTIONS_MENU).assertIsDisplayed()
        for (t in listOf("Create with 12 words", "Create with 18 words", "Create with dice rolls…", "Add your own randomness…")) rule.onNodeWithText(t).assertIsDisplayed()
        rule.onNodeWithTag(Ids.CREATE_12).performClick()
        rule.onNodeWithTag(Ids.MORE_OPTIONS).performClick()
        rule.onNodeWithTag(Ids.CREATE_18).performClick()
        rule.onNodeWithTag(Ids.MORE_OPTIONS).performClick()
        rule.onNodeWithTag(Ids.CREATE_DICE).performClick()
        // Own randomness: Create is off until there is text; the text goes first as an input, then the action.
        rule.onNodeWithTag(Ids.MORE_OPTIONS).performClick()
        rule.onNodeWithTag(Ids.OWN_RANDOMNESS).performClick()
        rule.onNodeWithTag(Ids.DOOR_CREATE_WITH_SALT).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.RANDOMNESS_FIELD).performTextInput("dice 4 2 6")
        waitInputs(listOf(ViewInput.EntropySalt(RedactedSecret("dice 4 2 6"))))
        rule.onNodeWithTag(Ids.DOOR_CREATE_WITH_SALT).assertIsEnabled().performClick()
        waitDispatched(listOf(
            Action.Onboarding(OnboardingAction.DoorCreateDevice(24)),
            Action.Onboarding(OnboardingAction.DoorImport),
            Action.Onboarding(OnboardingAction.DoorCreateDevice(12)),
            Action.Onboarding(OnboardingAction.DoorCreateDevice(18)),
            Action.Onboarding(OnboardingAction.DoorCreateDice(24)),
            Action.Onboarding(OnboardingAction.DoorCreateWithSalt(24)),
        ))
        assertTrue("no entropy-source pick on any create path", model.app.dispatched().none { it is Action.EntropySource })
    }

    @Test fun welcomeWithASavedKeyMakesContinuePrimaryAndCreateSecondary() {
        launch("onboarding-saved-key", Route.ONBOARDING)
        rule.onNodeWithTag(Ids.SAVED_KEY_NOTICE).assertIsDisplayed()
        rule.onNodeWithText("A saved key was found on this phone.").assertIsDisplayed()
        rule.onNodeWithText("Continue with saved key").assertIsDisplayed()
        rule.onNodeWithText("Create a new key").assertIsDisplayed()
        // The primary is the filled button: it sits above the other two.
        val saved = rule.onNodeWithTag(Ids.RESTORE_SAVED_KEY).fetchSemanticsNode().boundsInRoot.top
        val create = rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).fetchSemanticsNode().boundsInRoot.top
        val import = rule.onNodeWithTag(Ids.DOOR_IMPORT).fetchSemanticsNode().boundsInRoot.top
        assertTrue("continue, create, import in that order", saved < create && create < import)
        tap(Ids.RESTORE_SAVED_KEY)
        waitDispatched(listOf(Action.Onboarding(OnboardingAction.RestoreSavedKey)))
    }

    @Test fun entropySourceScreenStillExistsForTheFixtureTour() {
        launch("entropy-source", Route.ENTROPY_SOURCE)
        rule.onAllNodesWithTag(Ids.PICK_ENTROPY_SOURCE).filterToOne(hasText("This device", substring = true)).performClick()
        rule.onAllNodesWithTag(Ids.PICK_ENTROPY_SOURCE).filterToOne(hasText("Dice rolls", substring = true)).performClick()
        waitDispatched(listOf(
            Action.EntropySource(EntropySourceAction.PickEntropySource("device")),
            Action.EntropySource(EntropySourceAction.PickEntropySource("dice")),
        ))
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun diceFacesUndoStartOverAndBack() {
        launch("dice", Route.DICE)
        rule.onNodeWithTag(Ids.DICE_COUNT).assertIsDisplayed()
        rule.onNodeWithText("Roll a real die, then tap the number you rolled.").assertIsDisplayed()
        rule.onNodeWithText("Last rolls").assertExists()
        rule.onNodeWithText("Fingerprint of your rolls (SHA-256)").assertExists()
        for (n in 1..6) tap(Ids.diceFace(n))
        tap(Ids.DICE_UNDO)
        tap(Ids.DICE_CLEAR)
        waitDispatched(
            (1..6).map { Action.Ui(UiAction.DiceRoll(it)) } + listOf(
                Action.Dice(DiceAction.DICE_UNDO),
                Action.Ui(UiAction.DiceClear),
            ),
        )
        rule.onNodeWithTag(Ids.DICE_CONTINUE).performScrollTo().assertIsNotEnabled()
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun diceClearConfirmDialogDispatchesBothChoices() {
        launch("modal-dice-clear-confirm")
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_DICE_CLEAR_CONFIRM) == 1 }
        rule.onNodeWithText("Start over?").assertIsDisplayed()
        rule.onNodeWithTag(Ids.DICE_CLEAR).performClick()
        waitDispatched(listOf(Action.Ui(UiAction.DiceClear)))
        model.app.clearDispatched()
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Cancel")).performClick()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
        model.app.clearDispatched()
        TestEnv.systemBack()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test fun recoveryPhraseHasNoCopyAndPinsItsButtonOutsideTheScroll() {
        launch("backup-words", Route.BACKUP_WORDS)
        val ui = model.views.value!!.ui
        val words = ui.backupWordList.reveal()
        assertEquals(12, words.size)
        rule.onNodeWithText("Your recovery phrase").assertIsDisplayed()
        val node = rule.onNodeWithTag(Ids.BACKUP_WORDS).fetchSemanticsNode()
        val shown = node.config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.Text)!!.joinToString("") { it.text }
        assertEquals(words.joinToString(" "), shown)
        assertEquals("no Copy action", 0, count(Ids.COPY_TEXT))
        rule.onNodeWithText("This key lives on a phone that's online, so keep only small amounts here. You can see these words again in Settings.").assertExists()
        // The button is pinned: it is displayed without scrolling and below the words.
        rule.onNodeWithTag(Ids.BACKUP_CONTINUE).assertIsDisplayed()
        assertTrue(rule.onNodeWithTag(Ids.BACKUP_CONTINUE).fetchSemanticsNode().boundsInRoot.top >= node.boundsInRoot.bottom)
        // Regenerate is in the overflow menu.
        assertEquals(0, count(Ids.REGENERATE_WORDS))
        rule.onNodeWithContentDescription("More").performClick()
        tap(Ids.REGENERATE_WORDS)
        tap(Ids.BACKUP_CONTINUE)
        waitDispatched(listOf(
            Action.BackupWords(BackupWordsAction.REGENERATE_WORDS),
            Action.BackupWords(BackupWordsAction.BACKUP_CONTINUE),
        ))
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun quizHasThreeLabelledFieldsJoinedWithNewlinesAndVerifyWaitsForAll() {
        launch("quiz", Route.QUIZ)
        rule.onNodeWithText("Check your backup").assertIsDisplayed()
        rule.onNodeWithText("Enter words 3, 7 and 11 of your recovery phrase.").assertIsDisplayed()
        for (w in listOf(3, 7, 11)) rule.onNodeWithText("Word $w").assertExists()
        rule.onNodeWithTag(Ids.QUIZ_SUBMIT).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.QUIZ_WORD_1).performTextInput("legal")
        rule.onNodeWithTag(Ids.QUIZ_WORD_2).performTextInput("winner")
        rule.onNodeWithTag(Ids.QUIZ_SUBMIT).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.QUIZ_WORD_3).performTextInput("thank")
        waitInputs(listOf(
            ViewInput.QuizAnswer(RedactedSecret("legal\n\n")),
            ViewInput.QuizAnswer(RedactedSecret("legal\nwinner\n")),
            ViewInput.QuizAnswer(RedactedSecret("legal\nwinner\nthank")),
        ))
        rule.onNodeWithTag(Ids.QUIZ_SUBMIT).assertIsEnabled().performClick()
        waitDispatched(listOf(Action.Quiz(QuizAction.QuizSubmit(RedactedSecret("legal\nwinner\nthank")))))
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun quizMarksOnlyTheWrongFieldWithItsOwnMessage() {
        launch("quiz-one-wrong", Route.QUIZ)
        val wrong = model.views.value!!.quiz.quizWrongPositions
        assertEquals(1, wrong.size)
        rule.onNodeWithText("Word ${wrong[0]} doesn't match. Check your paper copy.").assertIsDisplayed()
        for (p in model.views.value!!.quiz.quizPositions.filter { it !in wrong }) {
            assertEquals(0, rule.onAllNodesWithText("Word $p doesn't match. Check your paper copy.").fetchSemanticsNodes().size)
        }
    }

    @Test fun importEnablesOnlyWhenReadyAndShowsTheFeedbackKind() {
        launch("import-key", Route.IMPORT_KEY)
        rule.onNodeWithText("Recovery phrase or key").assertExists()
        rule.onNodeWithText("Enter your 12, 18 or 24 recovery words, separated by spaces. Advanced: a private key (xprv, WIF, hex) or an xpub for view-only also works.").assertExists()
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).performScrollTo().assertIsNotEnabled()
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextInput("abandon")
        waitInputs(listOf(ViewInput.ImportText(RedactedSecret("abandon"))))
        tap(Ids.IMPORT_PASTE)
        tap(Ids.IMPORT_SCAN)
        tap(Ids.IMPORT_FILE)
        waitDispatched(listOf(
            Action.ImportKey(ImportKeyAction.ImportChanged(RedactedSecret("abandon"))),
            Action.ImportKey(ImportKeyAction.PasteImport),
            Action.ImportKey(ImportKeyAction.ImportScan),
            Action.ImportKey(ImportKeyAction.ImportFile),
        ))
        // Camera scanning is not wired: the build says so instead of doing nothing.
        rule.onNodeWithTag(Ids.MODAL_TOAST_TEXT).assertIsDisplayed()
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun importValidIsEnabledAndSendsTheShownText() {
        launch("import-key-valid", Route.IMPORT_KEY)
        val text = model.views.value!!.importKey.importText.reveal()
        rule.onNodeWithTag(Ids.IMPORT_FEEDBACK).assertTextContains("OK", substring = true)
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).performScrollTo().assertIsEnabled().performClick()
        waitDispatched(listOf(Action.ImportKey(ImportKeyAction.ImportConfirm(RedactedSecret(text)))))
    }

    @Test fun importInvalidShowsTheMessageAndStaysDisabled() {
        launch("import-key-invalid", Route.IMPORT_KEY)
        val kind = model.views.value!!.importKey.importFeedbackKind as uniffi.graffito_shell.ImportFeedbackKind.Invalid
        rule.onNodeWithText(kind.v1).assertIsDisplayed()
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).performScrollTo().assertIsNotEnabled()
    }

    @Test fun accountPickerShowsMoreAccountsAndTheNotebookNameField() {
        launch("account-picker", Route.ACCOUNT_PICKER)
        for (i in 0..4) assertEquals(1, count(Ids.accountRow(i)))
        // Notebook mode: a slot that already is a notebook cannot be picked.
        rule.onNodeWithTag(Ids.accountRow(0)).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.accountRow(2)).assertIsEnabled()
        assertEquals("no Prev / Next paging", 0, count(Ids.ACCOUNTS_PAGE))
        tap(Ids.accountRow(2))
        rule.onNodeWithTag(Ids.ACCOUNTS_SHOW_MORE).performScrollTo().assertIsEnabled().performClick()
        waitDispatched(listOf(
            Action.AccountPicker(AccountPickerAction.PickAccount(2)),
            Action.AccountPicker(AccountPickerAction.ShowMoreAccounts),
        ))
        assertTrue(model.app.accountPicker().nbCreateName.isNotEmpty())
        rule.onNodeWithTag(Ids.ACCOUNT_NAME_FIELD).performTextInput("!")
        rule.waitUntil(WAIT_MS) { model.app.inputs().isNotEmpty() }
        assertEquals(ViewInput.NbCreateName("!Reading list"), model.app.inputs().last())
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun accountPickerWhileLoadingDisablesShowMore() {
        launch("account-picker-loading", Route.ACCOUNT_PICKER)
        rule.onNodeWithTag(Ids.ACCOUNTS_SHOW_MORE).performScrollTo().assertIsNotEnabled()
    }
}
