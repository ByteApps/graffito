package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertTextEquals
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.AndroidPlatformHost.AuthWords
import java.io.File
import androidx.compose.ui.test.onNodeWithText
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * An import or a create over a saved key: first the question, then the system prompt, and only then the saved key is
 * another one. The REAL shell on the real AndroidKeyStore; what is saved is read from the app's file with the key store's
 * own key, not taken from the screen. The same for the saved quantum key, replaced or removed. The prompt's answers come from the auth stub. Every key is a public test one or
 * made for the run, and no message holds any of it (hence `assertTrue(a == b)`).
 *
 * Same guards as the other real-mode tests ([RealEnv]).
 */
class ReplaceKeyRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private lateinit var dataDir: File

    private val alias = "graffito.identity-key"
    private val old = RealEnv.ABANDON
    private val new = RealEnv.material("xprv")

    /** Must equal graffito_shell::copy::KEY_NOT_REPLACED. */
    private val notReplaced = "Not confirmed, so your saved key was not replaced."
    private val replaceWords = AuthWords("Replace your saved key", null)

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
    }

    @After fun stop() {
        scenario?.close()
        RealEnv.endRun()
        RealEnv.deleteTree(dataDir)
    }

    private fun launch(canAsk: Boolean = true, auth: Boolean = true) {
        scenario?.close()
        val intent = TestEnv.realIntent(dataDir.absolutePath, auth = auth, canAskToUnlock = canAsk)
        scenario = ActivityScenario.launch<MainActivity>(intent).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
        rule.waitUntil(WAIT_MS) { model.ready.value }
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun enabled(tag: String) =
        rule.onAllNodesWithTag(tag).fetchSemanticsNodes().singleOrNull()?.config?.contains(SemanticsProperties.Disabled) == false

    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == r && count(Ids.screen(r)) == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) {
        rule.waitUntil(WAIT_MS) { enabled(tag) }
        rule.onNodeWithTag(tag).settledClick(rule)
    }

    private fun mark() = RealEnv.cbLines().size
    private fun since(from: Int) = RealEnv.cbLines().drop(from)
    private fun asked(from: Int) = since(from).count { it.startsWith("person ask=") }

    // ---- what is saved -----------------------------------------------------------------------------------------

    /** The file opens with the key in the key store and holds [text]. */
    private fun savedIs(text: String): Boolean =
        RealEnv.blob.exists() && Ks.store().containsAlias(alias) && String(Ks.open(alias, RealEnv.blob.readBytes())) == text

    /** The saved key and its file are as they were, to the byte. */
    private fun assertOldKeyStays(what: String, blob: ByteArray) {
        assertArrayEquals("$what: the file is untouched", blob, RealEnv.blob.readBytes())
        assertTrue("$what: it still opens, as the old key", savedIs(old))
    }

    // ---- the screens -------------------------------------------------------------------------------------------

    private fun type(text: String) {
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(text)
        rule.waitUntil(WAIT_MS) { enabled(Ids.IMPORT_CONFIRM) }
    }

    private fun fieldText(): String = rule.onNodeWithTag(Ids.IMPORT_FIELD).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text ?: ""

    /** The old key saved, by an import that has nothing to ask. Returns its file and its address. */
    private fun saveOldKey(canAsk: Boolean = true): Pair<ByteArray, String> {
        launch(canAsk)
        waitRoute(Route.ONBOARDING)
        val from = mark()
        tap(Ids.DOOR_IMPORT)
        type(old)
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        assertEquals("nothing was saved, so nothing was asked", 0, asked(from))
        assertTrue("the old key is saved", savedIs(old))
        return RealEnv.blob.readBytes() to openAddress()
    }

    /** Welcome with the old key saved and not open: the unlock at launch was refused. Every prompt goes on being refused. */
    private fun welcomeWithASavedKey() {
        launch(auth = false)
        waitRoute(Route.ONBOARDING)
        rule.waitUntil(WAIT_MS) { enabled(Ids.RESTORE_SAVED_KEY) }
        assertTrue(model.app.onboarding().createReplacesSaved)
    }

    private fun question(tag: String) {
        tap(tag)
        rule.waitUntil(WAIT_MS) { count(Ids.KEY_LOST_CONFIRM) == 1 }
        rule.waitForIdle()
    }

    /** The shell's replace question for an import. */
    private fun importQuestion() {
        tap(Ids.IMPORT_CONFIRM)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_IMPORT_QUESTION) == 1 }
        rule.waitForIdle()
    }

    private fun cancelImportQuestion() {
        tap(Ids.IMPORT_QUESTION_CANCEL)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_IMPORT_QUESTION) == 0 }
        rule.waitForIdle()
    }

    /** The question's own Cancel: the import screen under it has a back button of the same id. */
    private fun cancelQuestion() {
        rule.onNode(hasTestTag(Ids.NAV_BACK) and hasAnyAncestor(hasTestTag(Ids.KEY_LOST_CONFIRM))).settledClick(rule)
        rule.waitUntil(WAIT_MS) { count(Ids.KEY_LOST_CONFIRM) == 0 }
        rule.waitForIdle()
    }

    private fun assertLineShown(line: String) {
        rule.waitUntil(WAIT_MS) { count(Ids.STATUS) == 1 }
        val n = rule.onNodeWithTag(Ids.STATUS)
        try { n.performScrollTo() } catch (e: AssertionError) { /* pinned */ }
        n.assertIsDisplayed().assertTextEquals(line)
    }

    /** The address of the wallet opened last, from the shell's own line: the views have one only inside a notebook. */
    private fun openAddress(): String =
        RealEnv.cbLines().last { it.startsWith("identity kind=") }.substringAfter(" address=").also { assertTrue("the line has an address", it.startsWith("bcrt1p")) }

    /** The new key is saved, open now, and what the next launch opens. */
    private fun assertNewKey(text: String, oldAddress: String, canAsk: Boolean = true) {
        assertTrue("the new key is saved", savedIs(text))
        val address = openAddress()
        assertTrue("and open, with an address of its own", address != oldAddress)
        val from = mark()
        launch(canAsk)
        waitRoute(Route.NOTEBOOKS)
        assertTrue("the next launch opens a wallet: ${since(from)}", since(from).any { it.startsWith("identity kind=") })
        assertTrue("the same one", openAddress() == address)
    }

    // ---- import ------------------------------------------------------------------------------------------------

    /** A published phrase over a saved key: two questions, the phrase's first, each once. */
    @Test fun aPublishedPhraseOverASavedKeyIsAskedAboutAndThenTheReplace() {
        val (blob, _) = saveOldKey()
        welcomeWithASavedKey()
        model.host.authenticateStub = true
        tap(Ids.DOOR_IMPORT)
        type(RealEnv.WAVE4_MNEMONIC)
        val from = mark()
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_IMPORT_QUESTION) == 1 }
        rule.onNodeWithText("Replace key").assertIsDisplayed()
        assertOldKeyStays("the first answer alone", blob)
        assertEquals("nobody is asked to unlock before the second answer", 0, asked(from))
        tap(Ids.IMPORT_QUESTION_ACCEPT)
        waitRoute(Route.NOTEBOOKS)
        assertEquals("asked once", 1, asked(from))
        assertEquals(0, count(Ids.MODAL_IMPORT_QUESTION))
        assertTrue("the new key is saved", savedIs(RealEnv.WAVE4_MNEMONIC))
    }

    @Test fun anImportOverASavedKeyNeedsTheQuestionAndThenThePrompt() {
        val (blob, address) = saveOldKey()
        welcomeWithASavedKey()
        tap(Ids.DOOR_IMPORT)
        type(new)

        // Cancelled at the question.
        var from = mark()
        importQuestion()
        assertOldKeyStays("the question", blob)
        cancelImportQuestion()
        assertFalse("a cancelled question is no answer: ${since(from)}", since(from).any { it.startsWith("create acknowledge-replace") })
        assertEquals("and asks for nobody", 0, asked(from))
        assertEquals(Route.IMPORT_KEY, model.app.route())
        assertTrue("the text is kept", fieldText() == new)
        assertOldKeyStays("a cancelled question", blob)

        // Answered, and the prompt refused.
        from = mark()
        importQuestion()
        tap(Ids.IMPORT_QUESTION_ACCEPT)
        rule.waitUntil(WAIT_MS) { since(from).contains("person not-confirmed") }
        assertEquals(replaceWords, model.host.lastAuthWords)
        assertEquals("asked once", 1, asked(from))
        assertLineShown(notReplaced)
        assertEquals(Route.IMPORT_KEY, model.app.route())
        assertTrue("the text is kept", fieldText() == new)
        assertOldKeyStays("a refused prompt", blob)

        // Again: the question comes back, and this time the prompt is passed.
        model.host.authenticateStub = true
        from = mark()
        importQuestion()
        assertEquals("the earlier answer does not count", 0, asked(from))
        assertOldKeyStays("the second question", blob)
        tap(Ids.IMPORT_QUESTION_ACCEPT)
        waitRoute(Route.NOTEBOOKS)
        val order = since(from).filter { it.startsWith("create acknowledge-replace saved") || it.startsWith("person ") || it.startsWith("import ") }
        assertEquals(listOf("import question", "import question yes", "create acknowledge-replace saved-wallet", "person ask=ReplaceKey", "person ok", "import ok"), order)
        assertNewKey(new, address)
    }

    /** No screen lock: there is nobody to ask, and the question is enough. */
    @Test fun anImportOnAPhoneWithoutAScreenLockNeedsTheQuestionOnly() {
        val (blob, address) = saveOldKey(canAsk = false)
        // Without the ask, the wallet would simply open: leave it closed at the next launch.
        scenario?.close()
        val config = File(dataDir, "config.json")
        config.writeText(config.readText().replace("\"auto_unlock\":true", "\"auto_unlock\":false"))
        launch(canAsk = false)
        waitRoute(Route.ONBOARDING)
        val from = mark()
        tap(Ids.DOOR_IMPORT)
        type(new)
        importQuestion()
        assertOldKeyStays("the question", blob)
        tap(Ids.IMPORT_QUESTION_ACCEPT)
        waitRoute(Route.NOTEBOOKS)
        assertEquals("nobody was asked", 0, asked(from))
        assertNull(model.host.lastAuthWords)
        assertTrue("the new key is saved", savedIs(new))
        assertTrue("and open", openAddress() != address)
    }

    /** "Restore from backup": the saved key can no longer be opened, so a prompt would protect nothing. */
    @Test fun aRestoreFromTheKeyLostCardAsksTheQuestionAndShowsNoPrompt() {
        val (blob, address) = saveOldKey()
        scenario?.close()
        scenario = null
        Ks.store().deleteEntry(alias)
        launch()
        waitRoute(Route.ONBOARDING)
        rule.waitUntil(WAIT_MS) { model.app.onboarding().keyLost && count(Ids.KEY_LOST_CARD) == 1 }
        // Any prompt from here on is refused, so an import that went through needed none.
        model.host.authenticateStub = false
        val from = mark()
        tap(Ids.KEY_LOST_RESTORE)
        type(new)
        importQuestion()
        cancelImportQuestion()
        assertTrue("the text is kept", fieldText() == new)
        assertArrayEquals("the file is untouched", blob, RealEnv.blob.readBytes())
        assertFalse("and no key was made for it", Ks.store().containsAlias(alias))
        importQuestion()
        tap(Ids.IMPORT_QUESTION_ACCEPT)
        waitRoute(Route.NOTEBOOKS)
        assertTrue("the question was answered: ${since(from)}", since(from).contains("key-lost acknowledge-replace"))
        assertEquals("no prompt", 0, asked(from))
        assertFalse("the card is gone", model.app.onboarding().keyLost)
        assertNewKey(new, address)
    }

    // ---- the quantum key ---------------------------------------------------------------------------------------

    private val pqAlias = "graffito.pq-imported"

    private fun scrollTap(tag: String) {
        rule.waitUntil(WAIT_MS) { enabled(tag) }
        rule.onNodeWithTag(tag).performScrollTo()
        tap(tag)
    }

    private fun openQuantumKeys() {
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.TAB_SETTINGS)
        waitRoute(Route.SETTINGS)
        scrollTap(Ids.OPEN_PQ_KEYS)
        waitRoute(Route.QUANTUM_KEYS)
        if (count(Ids.PQ_GENERATE) == 0) scrollTap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_GENERATE) == 1 }
    }

    private fun quantumFp() = model.app.ui().pqImportFp

    /** A quantum key made with none saved, so nothing is asked. Returns its file and its fingerprint. */
    private fun saveQuantumKey(): Pair<ByteArray, String> {
        saveOldKey()
        openQuantumKeys()
        val from = mark()
        scrollTap(Ids.PQ_GENERATE)
        rule.waitUntil(30_000) { quantumFp().isNotEmpty() && count(Ids.PQ_OPEN_EXPORT) == 1 }
        assertEquals("none was saved, so nothing was asked", 0, asked(from))
        return RealEnv.pqBlob.readBytes() to quantumFp()
    }

    /** Refused: the line is in view from where the tap was, and the key is as it was, also for the next launch. */
    private fun assertQuantumKeyStays(line: String, blob: ByteArray, fp: String) {
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_ERROR) == 1 }
        rule.onNodeWithTag(Ids.PQ_ERROR).assertIsDisplayed().assertTextEquals(line)
        assertEquals(Route.QUANTUM_KEYS, model.app.route())
        assertArrayEquals("the file is untouched", blob, RealEnv.pqBlob.readBytes())
        assertTrue("and still opens", Ks.open(pqAlias, blob).isNotEmpty())
        assertEquals(fp, quantumFp())
        launch()
        openQuantumKeys()
        rule.waitUntil(WAIT_MS) { quantumFp() == fp && count(Ids.PQ_OPEN_EXPORT) == 1 }
    }

    private fun replaceQuantumKey() {
        scrollTap(Ids.PQ_GENERATE)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_REPLACE) == 1 }
        tap(Ids.PQ_REPLACE_CONFIRM)
    }

    private fun removeQuantumKey() {
        scrollTap(Ids.PQ_REMOVE_KEY)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 1 }
        tap(Ids.PQ_REMOVE_CONFIRM)
    }

    @Test fun theQuantumKeyIsReplacedOnlyAfterTheQuestionAndThePrompt() {
        val (blob, fp) = saveQuantumKey()
        model.host.authenticateStub = false
        var from = mark()
        replaceQuantumKey()
        rule.waitUntil(WAIT_MS) { since(from).contains("person not-confirmed") }
        assertEquals(AuthWords("Replace your quantum key", null), model.host.lastAuthWords)
        assertEquals("asked once", listOf("person ask=ReplaceQuantum"), since(from).filter { it.startsWith("person ask=") })
        assertQuantumKeyStays("Not confirmed, so your quantum key was not replaced.", blob, fp)

        model.host.authenticateStub = true
        from = mark()
        replaceQuantumKey()
        rule.waitUntil(30_000) { quantumFp().isNotEmpty() && quantumFp() != fp }
        assertEquals("asked once", listOf("person ask=ReplaceQuantum"), since(from).filter { it.startsWith("person ask=") })
        assertFalse("another key is saved", blob.contentEquals(RealEnv.pqBlob.readBytes()))
        assertTrue("and opens", Ks.open(pqAlias, RealEnv.pqBlob.readBytes()).isNotEmpty())
        assertEquals("no line is left", 0, count(Ids.PQ_ERROR))
        assertTrue("the wallet's own key is not touched", savedIs(old))
    }

    @Test fun theQuantumKeyIsRemovedOnlyAfterTheQuestionAndThePrompt() {
        val (blob, fp) = saveQuantumKey()
        model.host.authenticateStub = false
        var from = mark()
        removeQuantumKey()
        rule.waitUntil(WAIT_MS) { since(from).contains("person not-confirmed") }
        assertEquals(AuthWords("Remove your quantum key", null), model.host.lastAuthWords)
        assertEquals("asked once", listOf("person ask=RemoveQuantum"), since(from).filter { it.startsWith("person ask=") })
        assertQuantumKeyStays("Not confirmed, so your quantum key was not removed.", blob, fp)

        model.host.authenticateStub = true
        from = mark()
        removeQuantumKey()
        rule.waitUntil(WAIT_MS) { quantumFp().isEmpty() && count(Ids.PQ_REMOVE_KEY) == 0 }
        assertEquals("asked once", listOf("person ask=RemoveQuantum"), since(from).filter { it.startsWith("person ask=") })
        assertFalse("its file is gone", RealEnv.pqBlob.exists())
        assertFalse("and its key", Ks.store().containsAlias(pqAlias))
        assertTrue("the wallet's own key is not touched", savedIs(old))
    }

    // ---- create ------------------------------------------------------------------------------------------------

    @Test fun aCreateOverASavedKeyNeedsTheQuestionAndThenThePrompt() {
        val (blob, address) = saveOldKey()
        welcomeWithASavedKey()

        var from = mark()
        question(Ids.DOOR_CREATE_DEVICE)
        tap(Ids.KEY_LOST_CONFIRM_CREATE)
        rule.waitUntil(WAIT_MS) { since(from).contains("person not-confirmed") }
        assertEquals(replaceWords, model.host.lastAuthWords)
        assertLineShown(notReplaced)
        assertEquals(Route.ONBOARDING, model.app.route())
        assertFalse("no words were made: ${since(from)}", since(from).any { it.startsWith("door=create") })
        assertOldKeyStays("a refused prompt", blob)

        model.host.authenticateStub = true
        from = mark()
        question(Ids.DOOR_CREATE_DEVICE)
        tap(Ids.KEY_LOST_CONFIRM_CREATE)
        waitRoute(Route.BACKUP_WORDS)
        assertEquals("asked once, before the words", 1, asked(from))
        val words = model.app.ui().backupWordList.reveal()
        assertOldKeyStays("the new words alone", blob)
        tap(Ids.BACKUP_CONTINUE)
        waitRoute(Route.QUIZ)
        model.app.quiz().quizPositions.forEachIndexed { i, p ->
            rule.onNodeWithTag(Ids.quizWordField(i + 1)).performTextInput(words[p - 1])
        }
        rule.waitForIdle()
        assertOldKeyStays("the quiz before its end", blob)
        tap(Ids.QUIZ_SUBMIT)
        waitRoute(Route.NOTEBOOKS)
        assertEquals("the end of the quiz asks nothing more", 1, asked(from))
        assertNewKey(words.joinToString(" "), address)
    }
}
