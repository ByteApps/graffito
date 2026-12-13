package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * The NATIVE controls end to end against the REAL shell (regtest, private data dir, in-memory
 * keychain under test hooks; same guards as the flow tests), and the typed-text rules of Contract 5
 * that only a real shell can break:
 *  - create a key through Welcome, write down, the three quiz fields, Verify, notebooks;
 *  - the first edit after a shell write to a text field is kept (quiz after Back and re-entry,
 *    import after Paste);
 *  - a typed notebook name survives a recreated activity and the shell holds the same text.
 *
 * Nothing here retries: a failure means the app or the core is wrong.
 */
class RealModeNativeFlowTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: java.io.File? = null

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath)).also { s -> s.onActivity { model = it.model } }
        rule.waitUntil(WAIT_MS) { model.ready.value && model.app.route() == Route.ONBOARDING }
    }

    @After fun stop() {
        scenario?.close()
        RealEnv.endRun()
        dataDir?.let { RealEnv.deleteTree(it) }
    }

    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.app.route() == r && rule.onAllNodesWithTag(Ids.screen(r)).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) { rule.onNodeWithTag(tag).performClick() }

    /** What a text field shows (its editable text). */
    private fun shown(tag: String): String =
        rule.onNodeWithTag(tag).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text ?: error("$tag has no editable text")

    /** Welcome, "Create a new key", the recovery phrase screen; returns the words the shell holds. */
    private fun createKey(): List<String> {
        tap(Ids.DOOR_CREATE_DEVICE)
        waitRoute(Route.BACKUP_WORDS)
        return model.app.ui().backupWordList.reveal()
    }

    /** The soft keyboard takes the first back press, so a test hides it first (as a user would). */
    private fun hideKeyboardThenBack() {
        var visible = false
        scenario!!.onActivity { visible = TestEnv.imeVisible(it) }
        if (visible) {
            TestEnv.systemBack()
            rule.waitUntil(WAIT_MS) { var v = true; scenario!!.onActivity { v = TestEnv.imeVisible(it) }; !v }
        }
        TestEnv.systemBack()
    }

    /**
     * Back pressed at the first moment the recovery screen is composed is never dropped. Before the views were
     * published from the main thread only, about one press in seven was lost: the Compose test clock resumed
     * the collector on the shell's thread, the composition's disposals threw off the main thread, and the
     * activity's own back handler took the press (measured: 1 of 7 dropped before, 0 of 30 after).
     */
    @Test fun aBackPressRightAfterTheRecoveryScreenAppearsIsNeverDropped() {
        repeat(15) { n ->
            tap(Ids.DOOR_CREATE_DEVICE)
            waitRoute(Route.BACKUP_WORDS)
            TestEnv.systemBack()
            try { waitRoute(Route.ONBOARDING) } catch (e: Throwable) { throw AssertionError("press $n was dropped", e) }
        }
    }

    @Test fun createAKeyWithTheNativeControlsEndToEnd() {
        val words = createKey()
        assertEquals(24, words.size)
        tap(Ids.BACKUP_CONTINUE)
        waitRoute(Route.QUIZ)
        val positions = model.app.quiz().quizPositions
        assertEquals(3, positions.size)
        positions.forEachIndexed { i, p ->
            rule.onNodeWithTag(Ids.quizWordField(i + 1)).performTextInput(words[p - 1])
        }
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.QUIZ_SUBMIT).assertIsEnabled().performClick()
        waitRoute(Route.NOTEBOOKS)
        assertTrue("the key was created", RealEnv.cbLines().any { it.contains("identity kind=mnemonic") })
    }

    @Test fun theFirstQuizCharacterAfterBackAndReentryIsKept() {
        val words = createKey()
        tap(Ids.BACKUP_CONTINUE)
        waitRoute(Route.QUIZ)
        val p = model.app.quiz().quizPositions
        rule.onNodeWithTag(Ids.QUIZ_WORD_1).performTextInput(words[p[0] - 1])
        rule.onNodeWithTag(Ids.QUIZ_WORD_2).performTextInput(words[p[1] - 1])
        rule.waitUntil(WAIT_MS) { model.app.quiz().quizAnswer.reveal().startsWith(words[p[0] - 1] + "\n" + words[p[1] - 1]) }
        hideKeyboardThenBack()
        waitRoute(Route.BACKUP_WORDS)
        tap(Ids.BACKUP_CONTINUE)
        waitRoute(Route.QUIZ)
        // The shell wrote the quiz answer (cleared it) when the screen was left: the first edit now must not be rejected.
        val first = rule.onNodeWithTag(Ids.QUIZ_WORD_1)
        first.performTextReplacement("")
        first.performTextInput("l")
        rule.waitUntil(WAIT_MS) { model.app.quiz().quizAnswer.reveal().startsWith("l") }
        Thread.sleep(1_000) // a rejected input would show up as the field reverting once the shell re-publishes
        assertEquals("the field keeps the first character", "l", shown(Ids.QUIZ_WORD_1))
        first.performTextInput("e")
        rule.waitUntil(WAIT_MS) { model.app.quiz().quizAnswer.reveal().startsWith("le") }
        assertEquals("le", shown(Ids.QUIZ_WORD_1))
        assertTrue("the shell holds what the field shows", model.app.quiz().quizAnswer.reveal().startsWith("le"))
    }

    private fun setClipboard(text: String) {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        InstrumentationRegistry.getInstrumentation().runOnMainSync {
            val cm = ctx.getSystemService(android.content.Context.CLIPBOARD_SERVICE) as android.content.ClipboardManager
            cm.setPrimaryClip(android.content.ClipData.newPlainText("test", text))
        }
    }

    @Test fun anImportEditAfterPasteIsKeptAndTheImportButtonFollowsTheText() {
        setClipboard(RealEnv.ABANDON)
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        tap(Ids.IMPORT_PASTE)
        rule.waitUntil(WAIT_MS) { shown(Ids.IMPORT_FIELD) == RealEnv.ABANDON }
        rule.waitUntil(WAIT_MS) { model.app.importKey().importReady }
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsEnabled()
        // The first edit after the shell's write.
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextInput("z")
        rule.waitUntil(WAIT_MS) { model.app.importKey().importText.reveal() == RealEnv.ABANDON + "z" }
        Thread.sleep(1_000)
        assertEquals("the field keeps the typed character", RealEnv.ABANDON + "z", shown(Ids.IMPORT_FIELD))
        rule.waitUntil(WAIT_MS) { !model.app.importKey().importReady }
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsNotEnabled()
        // Back to the valid phrase: enabled again, the button matches the field's text.
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.ABANDON)
        rule.waitUntil(WAIT_MS) { model.app.importKey().importReady }
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsEnabled()
        assertEquals(RealEnv.ABANDON, shown(Ids.IMPORT_FIELD))
    }

    @Test fun aTypedNotebookNameSurvivesARecreatedActivityWhileMoreAccountsLoad() {
        val words = createKey()
        tap(Ids.BACKUP_CONTINUE)
        waitRoute(Route.QUIZ)
        model.app.quiz().quizPositions.forEachIndexed { i, p -> rule.onNodeWithTag(Ids.quizWordField(i + 1)).performTextInput(words[p - 1]) }
        rule.onNodeWithTag(Ids.QUIZ_SUBMIT).performClick()
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.CREATE_NOTEBOOK)
        waitRoute(Route.ACCOUNT_PICKER)
        rule.onNodeWithTag(Ids.ACCOUNT_NAME_FIELD).performTextReplacement("Reading list")
        // "Show more accounts" publishes the picker while the name is in flight.
        if (rule.onAllNodesWithTag(Ids.ACCOUNTS_SHOW_MORE).fetchSemanticsNodes().isNotEmpty() && model.app.accountPicker().accountsCanLoadMore) {
            try { tap(Ids.ACCOUNTS_SHOW_MORE) } catch (e: AssertionError) { /* already loading */ }
        }
        rule.waitUntil(WAIT_MS) { model.app.accountPicker().nbCreateName == "Reading list" }
        scenario!!.recreate()
        scenario!!.onActivity { model = it.model }
        rule.waitForIdle()
        waitRoute(Route.ACCOUNT_PICKER)
        assertEquals("the field shows what was typed", "Reading list", shown(Ids.ACCOUNT_NAME_FIELD))
        assertEquals("the shell holds the same", "Reading list", model.app.accountPicker().nbCreateName)
        assertEquals("the model's copy holds the same", "Reading list", model.views.value!!.accountPicker.nbCreateName)
    }
}
