package com.byteapps.graffito

import androidx.compose.ui.semantics.getOrNull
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

    @Test fun onboardingOffersTheDoorsAndDispatchesThem() {
        launch("onboarding", Route.ONBOARDING)
        rule.onNodeWithText("Write notes that live on Bitcoin.").assertIsDisplayed()
        assertEquals("one create control until the word menu is opened", 1, count(Ids.DOOR_CREATE))
        assertEquals("no saved key in this fixture", 0, count(Ids.RESTORE_SAVED_KEY))
        tap(Ids.DOOR_IMPORT)
        tap(Ids.DOOR_CREATE)
        rule.onNodeWithText("More options").performClick()
        rule.onNodeWithText("12 or 18 words").performClick()
        assertEquals(3, count(Ids.DOOR_CREATE))
        rule.onAllNodesWithTag(Ids.DOOR_CREATE).filterToOne(hasText("12 words")).performClick()
        rule.onNodeWithText("12 or 18 words").performClick()
        rule.onAllNodesWithTag(Ids.DOOR_CREATE).filterToOne(hasText("18 words")).performClick()
        rule.onNodeWithText("Roll dice").performClick()
        waitDispatched(listOf(
            Action.Onboarding(OnboardingAction.DoorImport),
            Action.Onboarding(OnboardingAction.DoorCreate(24)),
            Action.Onboarding(OnboardingAction.DoorCreate(12)),
            Action.Onboarding(OnboardingAction.DoorCreate(18)),
            Action.Onboarding(OnboardingAction.DoorCreate(24)),
            Action.EntropySource(EntropySourceAction.PickEntropySource("dice")),
        ))
    }

    @Test fun entropySourceDispatchesBothSourcesAndBack() {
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
        rule.onNodeWithTag(Ids.DICE_CLEAR).performClick()
        waitDispatched(listOf(Action.Ui(UiAction.DiceClear)))
        model.app.clearDispatched()
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Keep rolling")).performClick()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
        model.app.clearDispatched()
        TestEnv.systemBack()
        waitDispatched(listOf(Action.Ui(UiAction.NavBack)))
    }

    @Test fun backupWordsShowTheWordsAndDispatch() {
        launch("backup-words", Route.BACKUP_WORDS)
        val ui = model.views.value!!.ui
        val words = ui.backupWordList.reveal()
        assertEquals(12, words.size)
        val node = rule.onNodeWithTag(Ids.BACKUP_WORDS).fetchSemanticsNode()
        val shown = node.config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.Text)!!.joinToString("") { it.text }
        assertEquals(words.joinToString(" "), shown)
        tap(Ids.COPY_TEXT)
        tap(Ids.BACKUP_CONTINUE)
        waitDispatched(listOf(
            Action.Ui(UiAction.CopyText("backup-words", ui.backupWords)),
            Action.BackupWords(BackupWordsAction.BACKUP_CONTINUE),
        ))
        model.app.clearDispatched()
        // Advanced: the expanded flag and the salt are UI-written inputs.
        rule.onNodeWithText("Advanced").performScrollTo().performClick()
        rule.onNodeWithText("extra entropy (optional)").performScrollTo().performTextInput("dice 4 2 6")
        tap(Ids.REGENERATE_WORDS)
        waitDispatched(listOf(Action.BackupWords(BackupWordsAction.REGENERATE_WORDS)))
        waitInputs(listOf(
            ViewInput.AdvancedExpanded(true),
            ViewInput.EntropySalt(RedactedSecret("dice 4 2 6")),
        ))
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun quizSendsTheAnswerAndVerifies() {
        launch("quiz", Route.QUIZ)
        assertEquals(1, count(Ids.QUIZ_PROMPT))
        rule.onNodeWithTag(Ids.QUIZ_ANSWER).performTextInput("legal winner thank")
        waitInputs(listOf(ViewInput.QuizAnswer(RedactedSecret("legal winner thank"))))
        tap(Ids.QUIZ_SUBMIT)
        waitDispatched(listOf(Action.Quiz(QuizAction.QuizSubmit(RedactedSecret("legal winner thank")))))
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun importKeySendsTextAndDispatchesItsButtons() {
        launch("import-key", Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextInput("abandon")
        waitInputs(listOf(ViewInput.ImportText(RedactedSecret("abandon"))))
        tap(Ids.IMPORT_PASTE)
        tap(Ids.IMPORT_SCAN)
        tap(Ids.IMPORT_FILE)
        tap(Ids.IMPORT_CONFIRM)
        waitDispatched(listOf(
            Action.ImportKey(ImportKeyAction.ImportChanged(RedactedSecret("abandon"))),
            Action.ImportKey(ImportKeyAction.PasteImport),
            Action.ImportKey(ImportKeyAction.ImportScan),
            Action.ImportKey(ImportKeyAction.ImportFile),
            Action.ImportKey(ImportKeyAction.ImportConfirm(RedactedSecret("abandon"))),
        ))
        // Camera scanning is not wired: the build says so instead of doing nothing.
        rule.onNodeWithTag(Ids.MODAL_TOAST_TEXT).assertIsDisplayed()
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun accountPickerRowsPagingAndName() {
        launch("account-picker", Route.ACCOUNT_PICKER)
        for (i in 0..4) assertEquals(1, count(Ids.accountRow(i)))
        // Notebook mode: a slot that already is a notebook cannot be picked.
        rule.onNodeWithTag(Ids.accountRow(0)).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.accountRow(2)).assertIsEnabled()
        tap(Ids.accountRow(2))
        rule.onAllNodesWithTag(Ids.ACCOUNTS_PAGE).filterToOne(hasText("Next", substring = true)).performScrollTo().performClick()
        rule.onAllNodesWithTag(Ids.ACCOUNTS_PAGE).filterToOne(hasText("Prev", substring = true)).performScrollTo().performClick()
        waitDispatched(listOf(
            Action.AccountPicker(AccountPickerAction.PickAccount(2)),
            Action.AccountPicker(AccountPickerAction.AccountsPage(1)),
            Action.AccountPicker(AccountPickerAction.AccountsPage(-1)),
        ))
        assertTrue(model.app.accountPicker().nbCreateName.isNotEmpty())
        rule.onNodeWithText("Reading list").performTextInput("!")
        rule.waitUntil(WAIT_MS) { model.app.inputs().isNotEmpty() }
        assertEquals(ViewInput.NbCreateName("!Reading list"), model.app.inputs().last())
        model.app.clearDispatched()
        backSendsNavBack()
    }
}
