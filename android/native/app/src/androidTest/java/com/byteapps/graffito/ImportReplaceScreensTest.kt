package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.click
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.SecureWindow
import java.util.concurrent.CopyOnWriteArrayList
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ImportKeyAction
import uniffi.graffito_shell.ImportQuestion
import uniffi.graffito_shell.UiAction

/**
 * The questions the shell raises before an import, and what the import screen sends for them, on fixtures: the states a real
 * run passes through too fast to look at; and Quantum keys while the prompt before a replace or a remove is up. [ReplaceKeyRealModeTest] has the same on the real shell and key store.
 */
class ImportReplaceScreensTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private val state = mutableStateOf<ScreenViews?>(null)
    private val lockCheckUp = mutableStateOf(false)
    private val sent = CopyOnWriteArrayList<Action>()

    @After fun stop() { scenario?.close() }

    private fun fixture(name: String): ScreenViews = GraffitoApp.newFixture(name).let { ScreenViews.of(it).also { _ -> it.close() } }

    private fun launch(views: ScreenViews, ready: String) {
        state.value = views
        scenario = launchComposeAwaiting(
            rule, "the screen with $ready", readyTimeoutMs = WAIT_MS, ready = { count(ready) == 1 },
            content = { a ->
                a.setContent {
                    GraffitoTheme { state.value?.let { GraffitoContent(it, sent::add, secureWindow = SecureWindow(), lockCheckUp = lockCheckUp.value) } }
                }
            },
        )
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun tap(tag: String) { rule.onNodeWithTag(tag).settledClick(rule) }
    private fun fieldText(): String = rule.onNodeWithTag(Ids.IMPORT_FIELD).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text ?: ""
    /** The question's yes, once it can be tapped: it waits a moment after the question opens. */
    private fun yes() {
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasTestTag(Ids.IMPORT_QUESTION_ACCEPT) and isEnabled()).fetchSemanticsNodes().size == 1 }
        tap(Ids.IMPORT_QUESTION_ACCEPT)
    }
    /** Not the ones about the window flag, which every screen sends. */
    private fun keyActions() = sent.filter { it is Action.ImportKey || it is Action.Onboarding || it is Action.Ui && (it.v1 is UiAction.ImportQuestionAccept || it.v1 is UiAction.ImportQuestionCancel) }
    private fun import(text: String) = Action.ImportKey(ImportKeyAction.ImportConfirm(RedactedSecret(text)))

    /** A fixture's question over a phrase that can be imported; [asked] false: the screen before the shell raises it. */
    private fun views(name: String, asked: Boolean = true): ScreenViews {
        val q = fixture(name)
        val base = fixture("import-key-valid")
        return if (!asked) base else base.copy(ui = q.ui, modals = q.modals)
    }

    private fun inDialog(text: String) =
        rule.onNode(hasText(text) and hasAnyAncestor(hasTestTag(Ids.MODAL_IMPORT_QUESTION)), useUnmergedTree = true)

    @Test fun eachQuestionShowsTheShellsWordsAndSendsItsAnswer() {
        for ((name, kind, label) in listOf(
            Triple("modal-import-question", ImportQuestion.PUBLISHED_PHRASE, "Use it anyway"),
            Triple("import-question-repeated", ImportQuestion.REPEATED_WORDS, "Use it anyway"),
            Triple("import-question-replace", ImportQuestion.REPLACE_KEY, "Replace key"),
        )) {
            val v = views(name)
            assertEquals(kind, v.ui.importQuestion)
            sent.clear()
            launch(v, Ids.MODAL_IMPORT_QUESTION)
            assertTrue("the shell gives the words", v.ui.importQuestionTitle.isNotEmpty() && v.ui.importQuestionText.isNotEmpty())
            inDialog(v.ui.importQuestionTitle).assertExists()
            inDialog(v.ui.importQuestionText).assertExists()
            inDialog(label).assertExists()
            assertEquals("the question sends nothing by itself", emptyList<Action>(), keyActions())
            tap(Ids.IMPORT_QUESTION_CANCEL)
            rule.waitUntil(WAIT_MS) { keyActions().size == 1 }
            yes()
            rule.waitUntil(WAIT_MS) { keyActions().size == 2 }
            assertEquals(listOf(Action.Ui(UiAction.ImportQuestionCancel), Action.Ui(UiAction.ImportQuestionAccept(kind))), keyActions())
            scenario!!.close()
        }
    }

    /**
     * "Replace key" opens where "Use it anyway" was (the same spot at the largest font). The second half of a double tap
     * lands on it, and must not give up the saved key.
     */
    @Test fun aDoubleTapOnOneQuestionDoesNotAnswerTheNext() {
        launch(views("import-question-repeated"), Ids.MODAL_IMPORT_QUESTION)
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(hasTestTag(Ids.IMPORT_QUESTION_ACCEPT) and isEnabled()).fetchSemanticsNodes().size == 1 }
        val button = rule.onNodeWithTag(Ids.IMPORT_QUESTION_ACCEPT)
        // Twice on one question is one answer.
        button.performTouchInput { click(); advanceEventTime(80); click() }
        val first = Action.Ui(UiAction.ImportQuestionAccept(ImportQuestion.REPEATED_WORDS))
        rule.waitForIdle()
        assertEquals(listOf(first), keyActions())
        val firstWindow = button.fetchSemanticsNode().root
        // The next question, on a clock that moves only when told to.
        rule.mainClock.autoAdvance = false
        state.value = views("import-question-replace")
        repeat(10) { rule.waitForIdle(); rule.mainClock.advanceTimeByFrame() }
        rule.waitForIdle()
        inDialog("Replace key").assertExists()
        // TalkBack announces a window when it opens: the same window with other words would go unsaid.
        assertNotSame("the next question is a new window", firstWindow, button.fetchSemanticsNode().root)
        button.assertIsNotEnabled().performTouchInput { click() }
        repeat(5) { rule.mainClock.advanceTimeByFrame(); rule.waitForIdle() }
        assertEquals("a tap that comes at once is no answer", listOf(first), keyActions())
        rule.onNodeWithTag(Ids.IMPORT_QUESTION_CANCEL).assertIsEnabled()
        rule.mainClock.autoAdvance = true
        yes()
        rule.waitUntil(WAIT_MS) { keyActions().size == 2 }
        assertEquals(listOf(first, Action.Ui(UiAction.ImportQuestionAccept(ImportQuestion.REPLACE_KEY))), keyActions())
    }

    /** The screen asks nothing of its own, also with a saved key: Import sends the text, and the shell asks. */
    @Test fun importSendsAtOnceAndTheQuestionComesFromTheShell() {
        val v = views("import-question-replace", asked = false).copy(onboarding = fixture("onboarding-saved-key").onboarding)
        launch(v, Ids.IMPORT_CONFIRM)
        val text = v.importKey.importText.reveal()
        tap(Ids.IMPORT_CONFIRM)
        rule.waitUntil(WAIT_MS) { keyActions().isNotEmpty() }
        rule.waitForIdle()
        assertEquals(listOf(import(text)), keyActions())
        assertEquals(0, count(Ids.MODAL_IMPORT_QUESTION))
        assertEquals(0, count(Ids.KEY_LOST_CONFIRM))
        // The shell's question, then its Cancel: the text stays, and Import is free again at once.
        state.value = views("modal-import-question")
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_IMPORT_QUESTION) == 1 }
        state.value = v
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_IMPORT_QUESTION) == 0 }
        assertTrue("the text is kept", fieldText() == text)
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsEnabled()
    }

    @Test fun theQuantumKeyIsNotChangedByASecondTapWhileTheCheckIsUp() {
        val views = fixture("quantum-keys-has-key")
        launch(views.copy(quantumKeys = views.quantumKeys.copy(pqImportText = RedactedSecret("not a key"))), Ids.PQ_ADVANCED_TOGGLE)
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_KEY) == 1 }
        val controls = listOf(Ids.PQ_REMOVE_KEY, Ids.PQ_GENERATE, Ids.PQ_IMPORT_SUBMIT)
        for (up in listOf(false, true, false)) {
            lockCheckUp.value = up
            rule.waitForIdle()
            for (c in controls) rule.onNodeWithTag(c).run { if (up) assertIsNotEnabled() else assertIsEnabled() }
        }
        // The two questions, open when a check comes up.
        rule.onNodeWithTag(Ids.PQ_REMOVE_KEY).performScrollTo()
        tap(Ids.PQ_REMOVE_KEY)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_CONFIRM) == 1 }
        rule.onNodeWithTag(Ids.PQ_REMOVE_CONFIRM).assertIsEnabled()
        lockCheckUp.value = true
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.PQ_REMOVE_CONFIRM).assertIsNotEnabled()
        tap(Ids.PQ_REMOVE_CANCEL)
        state.value = fixture("modal-pq-replace-confirm")
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REPLACE_CONFIRM) == 1 }
        rule.onNodeWithTag(Ids.PQ_REPLACE_CONFIRM).assertIsNotEnabled()
        lockCheckUp.value = false
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.PQ_REPLACE_CONFIRM).assertIsEnabled()
    }

    /** Longer than [com.byteapps.graffito.ui.screens.ActionGuard]'s own limit, as a prompt can be. */
    @Test fun importIsDisabledForAsLongAsTheCheckIsUp() {
        launch(views("import-question-replace"), Ids.MODAL_IMPORT_QUESTION)
        yes()
        lockCheckUp.value = true
        state.value = views("import-question-replace", asked = false)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_IMPORT_QUESTION) == 0 }
        rule.waitForIdle()
        // The guard's limit runs on the test clock, which does not move by itself.
        rule.mainClock.advanceTimeBy(3_500)
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsNotEnabled()
        // The answer alone ends it, whatever it is and whether or not a line comes with it.
        lockCheckUp.value = false
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsEnabled()
    }
}
