package com.byteapps.graffito

import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsFocused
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
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ActivityScenario
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasTestTag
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
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s ->  // bare-launch-ok: waits on model.ready, not a tag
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

    /** A fixture app hears nothing of the phone's screen lock, neither when it is ready nor at a return. */
    @Test fun aReturnSendsAFixtureAppNothing() {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent("onboarding")).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: waits on model.ready, not a tag
        rule.waitUntil(10_000) { model.ready.value }
        fun lockActions() = model.app.dispatched().filter { it is Action.Ui && it.v1 is UiAction.SetCanAskToUnlock }
        scenario!!.moveToState(Lifecycle.State.CREATED)
        scenario!!.moveToState(Lifecycle.State.RESUMED)
        rule.waitForIdle()
        assertEquals(emptyList<Action>(), lockActions())
        assertEquals("nor does the screen change", false, model.canAskToUnlock.value)
        // The log does record it when it is sent.
        model.dispatch(Action.Ui(UiAction.SetCanAskToUnlock(true)))
        rule.waitUntil(WAIT_MS) { lockActions().size == 1 }
    }

    private fun waitInputs(want: List<ViewInput>) {
        rule.waitUntil(WAIT_MS) { model.app.inputs() == want }
        assertEquals(want, model.app.inputs())
    }

    private fun scrolled(n: androidx.compose.ui.test.SemanticsNodeInteraction) =
        try { n.performScrollTo() } catch (e: AssertionError) { n } // a fixed (non-scrolling) part of the screen

    private fun tap(tag: String) { scrolled(rule.onNodeWithTag(tag)).settledClick(rule) }

    private fun hideKeyboard() {
        scenario!!.onActivity {
            androidx.core.view.WindowCompat.getInsetsController(it.window, it.window.decorView)
                .hide(androidx.core.view.WindowInsetsCompat.Type.ime())
        }
        rule.waitForIdle()
        Thread.sleep(500)
    }
    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size

    /** Closing the keyboard over the import field sends an action of its own, which [KeyboardInsetsTest] looks at. */
    private fun backSendsNavBack() {
        val left = Action.ImportKey(ImportKeyAction.ImportFieldLeft)
        fun sent() = model.app.dispatched().filter { it != left }
        fun waitSent(want: List<Action>) {
            rule.waitUntil(WAIT_MS) { sent() == want }
            assertEquals(want, sent())
        }
        hideKeyboard()
        rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule)
        waitSent(listOf(Action.Ui(UiAction.NavBack)))
        model.app.clearDispatched()
        TestEnv.systemBack()
        // A focused text field may spend the first system back on closing the keyboard.
        val want = listOf(Action.Ui(UiAction.NavBack))
        try { rule.waitUntil(WAIT_MS / 2) { sent() == want } } catch (e: Throwable) { TestEnv.systemBack() }
        waitSent(want)
    }

    @Test fun welcomeWithoutASavedKeyMakesCreateThePrimaryAndSendsEveryCreatePathAsOneAction() {
        launch("onboarding", Route.ONBOARDING)
        rule.onNodeWithText("Write notes that live on Bitcoin.").assertIsDisplayed()
        assertEquals("no saved key in this fixture", 0, count(Ids.RESTORE_SAVED_KEY))
        assertEquals("the menu is closed", 0, count(Ids.MORE_OPTIONS_MENU))
        tap(Ids.DOOR_IMPORT)
        waitDispatched(listOf(Action.Onboarding(OnboardingAction.DoorImport)))
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.MORE_OPTIONS_MENU).assertIsDisplayed()
        for (t in listOf(
            "Create with 12 words", "Create with 18 words", "12 and 18 words are safe today. 24 leaves more margin.",
            "Add your own randomness…", "It can only add to this phone’s randomness.",
        )) rule.onNodeWithText(t, useUnmergedTree = true).assertIsDisplayed()
        // A caption wider than a menu can be was cut at its right edge.
        val dp = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().targetContext.resources.displayMetrics.density
        val widest = rule.onNodeWithTag(Ids.MORE_OPTIONS_MENU).fetchSemanticsNode().boundsInWindow.width / dp
        assertTrue("the menu is as wide as Material allows at most: $widest", widest <= 280.5f)
        // On the screen: the menu is a window of its own, so its place in that window says nothing.
        val menu = rule.onNodeWithTag(Ids.MORE_OPTIONS_MENU).fetchSemanticsNode()
        val left = menu.positionOnScreen.x
        val right = left + menu.size.width
        val at = IntArray(2)
        var windowWidth = 0
        scenario!!.onActivity { it.window.decorView.run { getLocationOnScreen(at); windowWidth = width } }
        val gaps = (left - at[0]) / dp to (at[0] + windowWidth - right) / dp
        assertTrue("the menu keeps 8 dp to both edges of the window: $gaps", gaps.first >= 8f && gaps.second >= 8f)
        assertEquals("without a saved key the dice are a door, not a menu item", 1, count(Ids.DOOR_CREATE_DICE_MIXED))
        scenario!!.close()
        // A create runs once and then waits for the screen to change (a fixture never changes it), so each
        // path gets a fresh launch and must dispatch exactly one action.
        val paths: List<Pair<() -> Any, Action>> = listOf(
            ({ tap(Ids.DOOR_CREATE_DEVICE) } to Action.Onboarding(OnboardingAction.DoorCreateDevice(24))),
            ({ rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule); rule.onNodeWithTag(Ids.CREATE_12).settledClick(rule) } to Action.Onboarding(OnboardingAction.DoorCreateDevice(12))),
            ({ rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule); rule.onNodeWithTag(Ids.CREATE_18).settledClick(rule) } to Action.Onboarding(OnboardingAction.DoorCreateDevice(18))),
            ({ tap(Ids.DOOR_CREATE_DICE_MIXED) } to Action.Onboarding(OnboardingAction.DoorCreateDiceMixed)),
        )
        for ((go, want) in paths) {
            launch("onboarding", Route.ONBOARDING)
            go()
            waitDispatched(listOf(want))
            scenario!!.close()
        }
        // Own randomness: Create is off until there is text; the text goes first as an input, then the action.
        launch("onboarding", Route.ONBOARDING)
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        rule.onNodeWithTag(Ids.OWN_RANDOMNESS).settledClick(rule)
        rule.onNodeWithTag(Ids.DOOR_CREATE_WITH_SALT).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.RANDOMNESS_FIELD).performTextInput("dice 4 2 6")
        waitInputs(listOf(ViewInput.EntropySalt(RedactedSecret("dice 4 2 6"))))
        rule.onNodeWithTag(Ids.DOOR_CREATE_WITH_SALT).assertIsEnabled().settledClick(rule)
        waitDispatched(listOf(Action.Onboarding(OnboardingAction.DoorCreateWithSalt(24))))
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

    @Test fun withASavedKeyTheDiceComeFirstUnderMoreOptions() {
        launch("onboarding-saved-key", Route.ONBOARDING)
        assertEquals("no dice door beside the saved key", 0, count(Ids.DOOR_CREATE_DICE_MIXED))
        model.app.clearDispatched()
        rule.onNodeWithTag(Ids.MORE_OPTIONS).settledClick(rule)
        val dice = rule.onNodeWithTag(Ids.DOOR_CREATE_DICE_MIXED).fetchSemanticsNode().boundsInRoot.top
        assertTrue("first in the menu", dice < rule.onNodeWithTag(Ids.CREATE_12).fetchSemanticsNode().boundsInRoot.top)
        rule.onNodeWithTag(Ids.DOOR_CREATE_DICE_MIXED).settledClick(rule)
        rule.onNodeWithTag(Ids.KEY_LOST_CONFIRM_CREATE).settledClick(rule)
        waitDispatched(listOf(Action.Onboarding(OnboardingAction.CreateAcknowledgeReplace), Action.Onboarding(OnboardingAction.DoorCreateDiceMixed)))
    }

    @Test fun diceMixedSaysSoShowsNoFingerprintAndTheSwitchRowSendsDiceOnly() {
        launch("dice-mixed", Route.DICE)
        rule.onNodeWithText("Mixed with this phone’s randomness. Few or odd rolls cannot weaken the key. At 99 the dice alone would be enough.").assertIsDisplayed()
        rule.onNodeWithText("Create key").assertIsDisplayed()
        rule.onNodeWithTag(Ids.DICE_CONTINUE).assertIsEnabled()
        assertEquals(0, count(Ids.DICE_FINGERPRINT))
        assertEquals(0, count(Ids.DICE_WARNING))
        rule.onNodeWithTag(Ids.DICE_ONLY_SWITCH).performScrollTo().assertIsOff()
        // The words are part of the switch: a tap on them flips it.
        rule.onNode(hasText("Dice only") and hasTestTag(Ids.DICE_ONLY_SWITCH)).assertExists()
        model.app.clearDispatched()
        rule.onNodeWithTag(Ids.DICE_ONLY_SWITCH).performTouchInput { click(centerLeft + androidx.compose.ui.geometry.Offset(24f, 0f)) }
        waitDispatched(listOf(Action.Dice(DiceAction.DICE_USE_ONLY)))
    }

    @Test fun diceOnlyWarnsBesideTheButtonAndNeverBlocks() {
        launch("dice-only-pattern", Route.DICE)
        rule.onNodeWithTag(Ids.DICE_WARNING).assertIsDisplayed()
        rule.onNodeWithTag(Ids.DICE_CONTINUE).assertIsDisplayed().assertIsEnabled()
        rule.onNodeWithTag(Ids.DICE_FINGERPRINT).assertExists()
        rule.onNodeWithTag(Ids.DICE_ONLY_SWITCH).performScrollTo().assertIsOn()
        model.app.clearDispatched()
        rule.onNodeWithTag(Ids.DICE_ONLY_SWITCH).settledClick(rule)
        waitDispatched(listOf(Action.Dice(DiceAction.DICE_USE_MIXED)))
    }

    @Test fun diceOnlyShortOfTheMinimumSaysHowManyMore() {
        launch("dice-only", Route.DICE)
        val missing = model.views.value!!.dice.diceMissing
        rule.onNodeWithText("$missing more rolls needed").assertIsDisplayed()
        rule.onNodeWithTag(Ids.DICE_CONTINUE).assertIsNotEnabled()
    }

    /** The count's room is reserved, and the warning is in the bar: nothing above the faces grows. */
    @Test fun theNumberKeysStayPutInEveryState() {
        val tops = listOf("dice-mixed-empty", "dice-mixed", "dice-only", "dice-only-pattern").map { name ->
            launch(name, Route.DICE)
            val top = rule.onNodeWithTag(Ids.diceFace(1)).fetchSemanticsNode().boundsInRoot.top
            scenario!!.close()
            name to top
        }
        assertEquals("$tops", 1, tops.map { it.second }.distinct().size)
    }

    /**
     * Sal, 2026-12-18: with a saved wallet on the phone (`createReplacesSaved`), "Create a new key" first asks to confirm
     * replacing it. Cancel sends nothing; Confirm sends the acknowledgement and then the create, in that order.
     */
    @Test fun withASavedKeyCreateAsksToReplaceTheSavedWalletFirst() {
        launch("onboarding-saved-key", Route.ONBOARDING)
        model.app.clearDispatched()
        tap(Ids.DOOR_CREATE_DEVICE)
        rule.onNodeWithTag(Ids.KEY_LOST_CONFIRM).assertIsDisplayed()
        rule.onNodeWithText("This phone already has a saved key.", substring = true).assertIsDisplayed()
        rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule)
        rule.waitForIdle()
        assertEquals("Cancel sends nothing", 0, count(Ids.KEY_LOST_CONFIRM))
        assertTrue("Cancel sends nothing: ${model.app.dispatched()}", model.app.dispatched().isEmpty())
        tap(Ids.DOOR_CREATE_DEVICE)
        rule.onNodeWithTag(Ids.KEY_LOST_CONFIRM_CREATE).settledClick(rule)
        waitDispatched(listOf(Action.Onboarding(OnboardingAction.CreateAcknowledgeReplace), Action.Onboarding(OnboardingAction.DoorCreateDevice(24))))
    }

    @Test fun entropySourceScreenStillExistsForTheFixtureTour() {
        launch("entropy-source", Route.ENTROPY_SOURCE)
        rule.onAllNodesWithTag(Ids.PICK_ENTROPY_SOURCE).filterToOne(hasText("This device", substring = true)).settledClick(rule)
        rule.onAllNodesWithTag(Ids.PICK_ENTROPY_SOURCE).filterToOne(hasText("Dice rolls", substring = true)).settledClick(rule)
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
        // No rolls yet: Undo and Start over have nothing to act on.
        assertEquals(0, model.views.value!!.ui.diceCount)
        rule.onNodeWithTag(Ids.DICE_UNDO).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.DICE_CLEAR).assertIsNotEnabled()
        for (n in 1..6) tap(Ids.diceFace(n))
        waitDispatched((1..6).map { Action.Ui(UiAction.DiceRoll(it)) })
        // The primary is pinned below the scrolling content, disabled until enough rolls.
        rule.onNodeWithTag(Ids.DICE_CONTINUE).assertIsDisplayed().assertIsNotEnabled()
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun diceWithRollsEnablesUndoAndStartOverAndAsksBeforeClearing() {
        launch("modal-dice-clear-confirm", Route.DICE)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_DICE_CLEAR_CONFIRM) == 1 }
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Cancel")).settledClick(rule)
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.DICE_UNDO).assertIsEnabled().settledClick(rule)
        rule.onNodeWithTag(Ids.OPEN_DICE_CLEAR_CONFIRM).assertIsEnabled().settledClick(rule)
        waitDispatched(listOf(
            Action.Ui(UiAction.NavBack),
            Action.Dice(DiceAction.DICE_UNDO),
            Action.Ui(UiAction.OpenDiceClearConfirm),
        ))
    }

    @Test fun diceClearConfirmDialogDispatchesBothChoices() {
        launch("modal-dice-clear-confirm")
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_DICE_CLEAR_CONFIRM) == 1 }
        rule.onNodeWithText("Start over?").assertIsDisplayed()
        rule.onNodeWithTag(Ids.DICE_CLEAR).settledClick(rule)
        waitDispatched(listOf(Action.Ui(UiAction.DiceClear)))
        model.app.clearDispatched()
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Cancel")).settledClick(rule)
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
        rule.onNodeWithText("Write down your recovery phrase").assertIsDisplayed()
        val node = rule.onNodeWithTag(Ids.BACKUP_WORDS).fetchSemanticsNode()
        val shown = node.config.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.Text)!!.joinToString("") { it.text }
        assertEquals(words.joinToString(" "), shown)
        assertEquals("no Copy action", 0, count(Ids.COPY_TEXT))
        rule.onNodeWithText("This key lives on a phone that's online, so keep only small amounts here. You can see these words again in Settings.").assertExists()
        // The button is pinned: it is displayed without scrolling and below the words.
        rule.onNodeWithTag(Ids.BACKUP_CONTINUE).assertIsDisplayed()
        assertTrue(rule.onNodeWithTag(Ids.BACKUP_CONTINUE).fetchSemanticsNode().boundsInRoot.top >= node.boundsInRoot.bottom)
        // No Regenerate anywhere (Back, then "Create a new key", is how to get new words): no overflow, no menu item.
        assertEquals(0, count(Ids.REGENERATE_WORDS))
        assertEquals(0, rule.onAllNodesWithContentDescription("More").fetchSemanticsNodes().size)
        tap(Ids.BACKUP_CONTINUE)
        waitDispatched(listOf(Action.BackupWords(BackupWordsAction.BACKUP_CONTINUE)))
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
        rule.onNodeWithTag(Ids.QUIZ_SUBMIT).assertIsEnabled().settledClick(rule)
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
        // The per-field message says it; the shell's raw status line is not shown next to it.
        assertTrue(model.views.value!!.ui.status.isNotEmpty())
        assertEquals(0, rule.onAllNodesWithText(model.views.value!!.ui.status, substring = true).fetchSemanticsNodes().size)
    }

    @Test fun importEnablesOnlyWhenReadyAndShowsTheFeedbackKind() {
        launch("import-key", Route.IMPORT_KEY)
        rule.onNodeWithText("Recovery phrase or key").assertExists()
        rule.onNodeWithText("Enter your 12, 18 or 24 recovery words, separated by spaces. Advanced: a private key (xprv, WIF, hex) or an xpub for view-only also works.").assertExists()
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsNotEnabled()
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
        // The scan opens the scanner (ScannerScreensTest); no "not available" notice any more.
        assertEquals(0, rule.onAllNodesWithTag(Ids.MODAL_TOAST_TEXT).fetchSemanticsNodes().size)
        model.app.clearDispatched()
        backSendsNavBack()
    }

    @Test fun importValidIsEnabledAndSendsTheShownText() {
        launch("import-key-valid", Route.IMPORT_KEY)
        val text = model.views.value!!.importKey.importText.reveal()
        rule.onNodeWithTag(Ids.IMPORT_FEEDBACK).assertTextContains("OK", substring = true)
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsEnabled().settledClick(rule)
        waitDispatched(listOf(Action.ImportKey(ImportKeyAction.ImportConfirm(RedactedSecret(text)))))
    }

    /** Import takes the focus from the field, which is how the shell learns that nobody types in it now. */
    @Test fun leavingTheImportFieldIsSentOnceAndNotBeforeItHadTheFocus() {
        launch("import-key-valid", Route.IMPORT_KEY)
        val text = model.views.value!!.importKey.importText.reveal()
        rule.onNodeWithTag(Ids.IMPORT_FIELD).settledClick(rule)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).assertIsFocused()
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).settledClick(rule)
        waitDispatched(listOf(
            Action.ImportKey(ImportKeyAction.ImportFieldLeft),
            Action.ImportKey(ImportKeyAction.ImportConfirm(RedactedSecret(text))),
        ))
    }

    @Test fun importRendersTheCoreKinds() {
        // Incomplete: the core's "N of 12 words", neutral, not an error.
        launch("import-key-incomplete", Route.IMPORT_KEY)
        val incomplete = model.views.value!!.importKey.importFeedbackKind as uniffi.graffito_shell.ImportFeedbackKind.Incomplete
        rule.onNodeWithTag(Ids.IMPORT_FEEDBACK).assertTextContains(incomplete.v1, substring = true)
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsNotEnabled()
        // Invalid: the core's message.
        model.loadFixture("import-key-invalid")
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithText("valid recovery phrase", substring = true).fetchSemanticsNodes().isNotEmpty() }
        val invalid = model.views.value!!.importKey.importFeedbackKind as uniffi.graffito_shell.ImportFeedbackKind.Invalid
        rule.onNodeWithTag(Ids.IMPORT_FEEDBACK).assertTextContains(invalid.v1, substring = true)
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsNotEnabled()
    }

    @Test fun theImportButtonIsPinnedAndTheHelpTextDoesNotJump() {
        launch("import-key", Route.IMPORT_KEY)
        val help = "Enter your 12, 18 or 24 recovery words"
        val before = rule.onNodeWithText(help, substring = true).fetchSemanticsNode().boundsInRoot.top
        val button = rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().boundsInRoot
        assertTrue("Import sits in the bar at the bottom of the screen", button.bottom > rule.onNodeWithTag(Ids.screen(Route.IMPORT_KEY)).fetchSemanticsNode().boundsInRoot.bottom * 0.8f)
        model.loadFixture("import-key-incomplete")
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithText("3 of 12 words", substring = true).fetchSemanticsNodes().isNotEmpty() }
        assertEquals("the line was reserved: the help text stays where it was", before, rule.onNodeWithText(help, substring = true).fetchSemanticsNode().boundsInRoot.top, 1f)
    }

    @Test fun accountPickerShowsMoreAccountsAndTheNotebookNameField() {
        launch("account-picker", Route.ACCOUNT_PICKER)
        for (i in 0..4) assertEquals(1, count(Ids.accountRow(i)))
        // Notebook mode: a slot that already is a notebook cannot be picked.
        rule.onNodeWithTag(Ids.accountRow(0)).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.accountRow(2)).assertIsEnabled()
        // Rows are selectable radio rows, so TalkBack announces the selection.
        val cfg = rule.onNodeWithTag(Ids.accountRow(2)).fetchSemanticsNode().config
        assertEquals(androidx.compose.ui.semantics.Role.RadioButton, cfg.getOrNull(androidx.compose.ui.semantics.SemanticsProperties.Role))
        assertTrue(cfg.contains(androidx.compose.ui.semantics.SemanticsProperties.Selected))
        assertEquals("no Prev / Next paging", 0, count(Ids.ACCOUNTS_PAGE))
        tap(Ids.accountRow(2))
        rule.onNodeWithTag(Ids.ACCOUNTS_SHOW_MORE).performScrollTo().assertIsEnabled().settledClick(rule)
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

    @Test fun accountPickerWhileLoadingShowsAProgressRowInsteadOfTheButton() {
        launch("account-picker-loading", Route.ACCOUNT_PICKER)
        rule.onNodeWithTag(Ids.ACCOUNTS_SHOW_MORE).performScrollTo().assertTextContains("Loading more accounts", substring = true)
        assertEquals(0, rule.onAllNodesWithText("Show more accounts").fetchSemanticsNodes().size)
        assertTrue("no second request can be sent", rule.onNodeWithTag(Ids.ACCOUNTS_SHOW_MORE).fetchSemanticsNode().config.getOrNull(androidx.compose.ui.semantics.SemanticsActions.OnClick) == null)
    }
}
