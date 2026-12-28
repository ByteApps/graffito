package com.byteapps.graffito

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.view.WindowManager
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.filterToOne
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * The Wave 6 gate on the REAL shell (no node needed): the private-key export behind its authentication step, and the
 * backup of "my quantum key" (which is not seed-derived, so its export is its only backup).
 *
 * - A cancelled authentication stays on Settings and reveals nothing.
 * - The revealed recovery words are the imported phrase, and the WIF for the picked notebook is the pinned vector
 *   ([RealEnv.WAVE6_NB1_WIF], cross-checked against rust-bitcoin in graffito-shell); back wipes the shell's value.
 * - "My quantum key": the export shows nothing secret before Reveal, the reveal only after it, a capture-proof
 *   dialog, the shell's value is cleared on back; Copy goes through the sensitive clipboard and expires (shortened
 *   here) without touching a clip that is not ours; Remove asks first and then deletes the key.
 *
 * Same guards as the other real-mode tests ([RealEnv]): regtest, a private data dir, a public BIP-39 test vector as the
 * key, and the identity and quantum key the run created are deleted afterwards (the quantum key is also removed through
 * the UI). The authentication answer is the host's test stub, switched per step.
 */
class WaveSixRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: java.io.File? = null

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
        launch()
        rule.waitUntil(WAIT_MS) { model.ready.value && model.app.route() == Route.ONBOARDING }
    }

    private fun launch() {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath, blockScreenshots = true)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
    }

    @After fun stop() {
        scenario?.close()
        RealEnv.endRun()
        dataDir?.let { RealEnv.deleteTree(it) }
    }

    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == r && rule.onAllNodesWithTag(Ids.screen(r)).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) {
        val n = rule.onNodeWithTag(tag)
        try { n.performScrollTo() } catch (e: AssertionError) { }
        n.settledClick(rule)
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag, useUnmergedTree = true).fetchSemanticsNodes().size

    private fun textOf(tag: String): String = rule.onNodeWithTag(tag, useUnmergedTree = true).fetchSemanticsNode().config
        .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""

    private fun windowSecure(tag: String): Boolean {
        val root = rule.onNodeWithTag(tag).fetchSemanticsNode().root as android.view.View
        val lp = root.rootView.layoutParams as WindowManager.LayoutParams
        return lp.flags and WindowManager.LayoutParams.FLAG_SECURE != 0
    }

    /** The primary clip's text, read on the main thread of the focused activity (Android 10+ allows nothing else). */
    private fun clipText(): String? {
        var text: String? = null
        scenario!!.onActivity {
            val cm = it.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager
            val clip = cm.primaryClip
            text = if (clip != null && clip.itemCount > 0) clip.getItemAt(0).coerceToText(it)?.toString() else null
        }
        return text
    }

    private fun setForeignClip(text: String) {
        scenario!!.onActivity {
            (it.getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager).setPrimaryClip(ClipData.newPlainText("other", text))
        }
    }

    /** Import the Wave 6 phrase, add notebook 2 (index 1) through the picker, and land on Settings. */
    private fun importKeyWithTwoNotebooks() {
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.claimKey("WaveSixRealModeTest", RealEnv.WAVE6_MNEMONIC))
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.CREATE_NOTEBOOK)
        waitRoute(Route.ACCOUNT_PICKER)
        rule.waitUntil(WAIT_MS) { count(Ids.accountRow(1)) == 1 }
        tap(Ids.accountRow(1))
        rule.waitUntil(WAIT_MS) { model.app.route() != Route.ACCOUNT_PICKER }
        rule.waitUntil(WAIT_MS) { RealEnv.cbLines().any { it.startsWith("create-notebook index=1") } }
        rule.waitUntil(WAIT_MS) { count(Ids.TAB_SETTINGS) > 0 }
        tap(Ids.TAB_SETTINGS)
        waitRoute(Route.SETTINGS)
    }

    @Test fun aCancelledAuthenticationStaysOnSettingsAndRevealsNothing() {
        importKeyWithTwoNotebooks()
        model.host.authenticateStub = false
        tap(Ids.REVEAL_PRIVATE)
        rule.waitUntil(WAIT_MS) { RealEnv.cbLines().any { it == "reveal-private cancelled" } }
        rule.waitForIdle()
        assertEquals(Route.SETTINGS, model.app.route())
        assertTrue(model.app.privateKeys().revealPrivateValue.isEmpty())
        assertEquals(0, model.app.privateKeys().revealWordList.size)
        assertFalse(model.app.privateKeys().revealHasRecovery)
        assertEquals("authentication cancelled", model.app.ui().status)
        // Negative control: the same tap with authentication passing does reveal.
        model.host.authenticateStub = true
        tap(Ids.REVEAL_PRIVATE)
        waitRoute(Route.PRIVATE_KEYS)
    }

    /**
     * The real prompt, no stub. With no screen lock (CI's emulator) it cannot be shown: the user is told why, next to
     * nothing revealed. With one (a real phone) the prompt is up and the test cancels it.
     */
    @Test fun withoutTheStubARevealThatCannotAskSaysWhyAndRevealsNothing() {
        importKeyWithTwoNotebooks()
        model.host.authenticateStub = null
        val from = RealEnv.cbLines().size
        if (AuthPromptTest.deviceSecure()) {
            tap(Ids.REVEAL_PRIVATE)
            Thread.sleep(AuthPromptTest.PROMPT_UP_MS)
            assertFalse("the reveal ended before the test cancelled it, so the prompt was not up", RealEnv.cbLines().drop(from).any { it == "reveal-private cancelled" })
            model.host.cancelPending()
        } else {
            val toast = TestEnv.toastAfter(AuthPromptTest.NOTICES) { tap(Ids.REVEAL_PRIVATE) }
            assertEquals(AndroidPlatformHost.AUTH_NO_SCREEN_LOCK, toast)
        }
        rule.waitUntil(WAIT_MS) { RealEnv.cbLines().drop(from).any { it == "reveal-private cancelled" } }
        rule.waitForIdle()
        assertEquals(Route.SETTINGS, model.app.route())
        assertTrue(model.app.privateKeys().revealPrivateValue.isEmpty())
        assertEquals(0, model.app.privateKeys().revealWordList.size)
    }

    @Test fun theRevealedWordsAndThePickedNotebooksWifAreTheVectorsAndBackWipesThem() {
        importKeyWithTwoNotebooks()
        model.host.authenticateStub = true
        tap(Ids.REVEAL_PRIVATE)
        waitRoute(Route.PRIVATE_KEYS)
        assertEquals("nothing is shown before a format is picked", 0, count(Ids.PRIVATE_KEY_VALUE))

        tap(Ids.privateKeyFormat("recovery"))
        rule.waitUntil(WAIT_MS) { count(Ids.PRIVATE_KEY_VALUE) == 1 }
        assertEquals(RealEnv.WAVE6_MNEMONIC, model.app.privateKeys().revealWordList.reveal().joinToString(" "))
        assertEquals(RealEnv.WAVE6_MNEMONIC, textOf(Ids.PRIVATE_KEY_VALUE))

        tap(Ids.privateKeyFormat("wif"))
        rule.waitUntil(WAIT_MS) { count(Ids.privateKeyNotebookRow(1)) == 1 }
        tap(Ids.privateKeyNotebookRow(0))
        rule.waitUntil(WAIT_MS) { model.app.privateKeys().revealNbIndex == 0 }
        val nb0 = model.app.privateKeys().revealPrivateValue.reveal()
        assertTrue(nb0.isNotEmpty())
        assertNotEquals("notebook 0 has its own key", RealEnv.WAVE6_NB1_WIF, nb0)
        tap(Ids.privateKeyNotebookRow(1))
        rule.waitUntil(WAIT_MS) { model.app.privateKeys().revealPrivateValue.reveal() == RealEnv.WAVE6_NB1_WIF }
        rule.waitUntil(WAIT_MS) { textOf(Ids.PRIVATE_KEY_VALUE) == RealEnv.WAVE6_NB1_WIF }
        assertEquals(1, count(Ids.PRIVATE_KEY_QR))

        tap(Ids.NAV_BACK)
        waitRoute(Route.SETTINGS)
        assertTrue("back wipes the shell's revealed value", model.app.privateKeys().revealPrivateValue.isEmpty())
        assertEquals(0, model.app.privateKeys().revealWordList.size)
        assertTrue(model.app.privateKeys().revealPrivateQr.isEmpty())
    }

    @Test fun myQuantumKeyExportsOnlyAfterRevealCopiesWithExpiryAndRemovesAfterAConfirm() {
        importKeyWithTwoNotebooks()
        tap(Ids.OPEN_PQ_KEYS)
        waitRoute(Route.QUANTUM_KEYS)
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_GENERATE) == 1 }
        assertEquals("no key yet: nothing to export or remove", 0, count(Ids.PQ_OPEN_EXPORT))
        tap(Ids.PQ_GENERATE)
        rule.waitUntil(30_000) { model.app.ui().pqImportFp.isNotEmpty() && count(Ids.PQ_OPEN_EXPORT) == 1 }

        // Warning first: nothing secret in the shell's view or on screen.
        tap(Ids.PQ_OPEN_EXPORT)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORT) == 1 }
        assertTrue(model.app.modals().pqImportedPrivateValue.isEmpty())
        assertEquals(0, count(Ids.PQ_EXPORTED_QR))
        // Cancel closes it without revealing anything (the screen's back
        // chevron shares the tag: pick the dialog's Cancel).
        rule.onAllNodesWithTag(Ids.NAV_BACK).filterToOne(hasText("Cancel")).settledClick(rule)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORT) == 0 }
        assertEquals(Route.QUANTUM_KEYS, model.app.route())
        assertTrue(model.app.modals().pqImportedPrivateValue.isEmpty())

        // Reveal: the armor's QR in a capture-proof window.
        tap(Ids.PQ_OPEN_EXPORT)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORT) == 1 }
        tap(Ids.PQ_EXPORT_REVEAL)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORTED) == 1 && count(Ids.PQ_EXPORTED_QR) == 1 }
        val armor = model.app.modals().pqImportedPrivateValue.reveal()
        assertTrue("the shell revealed an armored key", armor.contains("-----BEGIN "))
        assertTrue("the revealed dialog carries FLAG_SECURE", windowSecure(Ids.MODAL_PQ_EXPORTED))

        // Copy: the sensitive clipboard, expiring (shortened from 60 s for the test).
        model.host.secretClipTtlMs = 1_500
        try {
            tap(Ids.PQ_EXPORTED_COPY)
            rule.waitUntil(WAIT_MS) { clipText() == armor }
            // Done: the shell's value is wiped and the dialog is gone.
            tap(Ids.PQ_EXPORTED_DONE)
            rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORTED) == 0 && count(Ids.MODAL_PQ_EXPORT) == 0 }
            assertTrue("Done wipes the revealed armor", model.app.modals().pqImportedPrivateValue.isEmpty())
            assertTrue(model.app.modals().pqImportedPrivateQr.isEmpty())
            rule.waitUntil(10_000) { clipText().isNullOrEmpty() }

            // A clip that is not ours survives the expiry of an earlier secret copy.
            tap(Ids.PQ_OPEN_EXPORT)
            rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORT) == 1 }
            tap(Ids.PQ_EXPORT_REVEAL)
            rule.waitUntil(WAIT_MS) { count(Ids.PQ_EXPORTED_COPY) == 1 }
            tap(Ids.PQ_EXPORTED_COPY)
            rule.waitUntil(WAIT_MS) { clipText() == armor }
            setForeignClip("someone else's text")
            // System back closes the revealed dialog through the shell and wipes it too.
            TestEnv.systemBack()
            rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORTED) == 0 }
            assertTrue("back wipes the revealed armor", model.app.modals().pqImportedPrivateValue.isEmpty())
            Thread.sleep(3_000)
            rule.waitForIdle()
            assertEquals("the expiry leaves a clip that is not ours alone", "someone else's text", clipText())
        } finally {
            model.host.secretClipTtlMs = 60_000
        }

        // Remove asks first; Cancel keeps the key.
        tap(Ids.PQ_REMOVE_KEY)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 1 }
        tap(Ids.PQ_REMOVE_CANCEL)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 0 }
        rule.waitForIdle()
        assertTrue("Cancel keeps the key", model.app.ui().pqImportFp.isNotEmpty())
        tap(Ids.PQ_REMOVE_KEY)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 1 }
        tap(Ids.PQ_REMOVE_CONFIRM)
        rule.waitUntil(WAIT_MS) { RealEnv.cbLines().any { it == "pq-key-remove" } && model.app.ui().pqImportFp.isEmpty() }
        assertEquals(0, count(Ids.PQ_OPEN_EXPORT))
        assertFalse("the key's blob is gone", RealEnv.pqBlob.exists())
    }

    private fun generateQuantumKey() {
        tap(Ids.OPEN_PQ_KEYS)
        waitRoute(Route.QUANTUM_KEYS)
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_GENERATE) == 1 }
        tap(Ids.PQ_GENERATE)
        rule.waitUntil(30_000) { model.app.ui().pqImportFp.isNotEmpty() && count(Ids.PQ_OPEN_EXPORT) == 1 }
    }

    /**
     * Close the app and start it again on the same data: a new view model and a new shell, which holds no quantum key.
     * Then open a note to myself. Returns where this launch's `cb:` lines start.
     */
    private fun relaunchAndComposeToMyself(): Int {
        scenario!!.close()
        scenario = null
        val old = model
        val from = RealEnv.cbLines().size
        launch()
        assertTrue("a new view model", model !== old)
        rule.waitUntil(WAIT_MS) { model.ready.value && model.app.route().let { it == Route.NOTEBOOKS || it == Route.HOME } }
        assertTrue("the new shell has not read the quantum key", model.app.ui().pqImportFp.isEmpty())
        if (model.app.route() == Route.NOTEBOOKS) {
            waitRoute(Route.NOTEBOOKS)
            rule.onAllNodesWithTag(Ids.OPEN_NOTEBOOK)[0].settledClick(rule)
        }
        waitRoute(Route.HOME)
        tap(Ids.COMPOSE_OPEN)
        waitRoute(Route.CONTACTS)
        assertFalse("nothing asked for the key before Compose", RealEnv.cbLines().drop(from).any { it.startsWith("pq-key ask=") })
        rule.onAllNodesWithTag(Ids.PICK_CONTACT)[0].settledClick(rule)  // the first row is myself, the next another notebook
        waitRoute(Route.COMPOSE)
        assertTrue("the note is private", model.app.compose().composePrivate)
        assertFalse("and has no recipient", model.app.ui().directed)
        return from
    }

    // With a quantum key, the options sheet of a note to myself has the quantum row, and it turns the layer off for that note.

    @Test fun aNoteToMyselfReadsTheSavedQuantumKeyOnAFreshStart() {
        importKeyWithTwoNotebooks()
        generateQuantumKey()
        val from = relaunchAndComposeToMyself()
        rule.waitUntil(30_000) { model.app.compose().pillQuantum == "Quantum protection on" }
        assertTrue("read on Compose", RealEnv.cbLines().drop(from).any { it == "pq-key ask=read" })
        val card = model.app.compose()
        assertTrue(card.pqMlkemAvailable)
        assertTrue(card.pqMlkemEnabled)
        assertEquals("on", card.cardQuantumValue)
        assertFalse(card.cardQuantumMuted)

        tap(Ids.CARD_TOGGLE)
        val row = hasTestTag(Ids.CARD_ROW) and hasText("Quantum protection")
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(row).fetchSemanticsNodes().size == 1 }
        rule.onNode(row).performScrollTo().settledClick(rule)
        rule.waitUntil(WAIT_MS) { count(Ids.SET_MLKEM) == 1 }
        tap(Ids.SET_MLKEM)
        rule.waitUntil(WAIT_MS) { !model.app.compose().pqMlkemEnabled }
        tap(Ids.SHEET_DONE)
        rule.waitUntil(WAIT_MS) { model.app.compose().pillQuantum == "Quantum off" }
        assertTrue("off for this note", model.app.compose().ovQuantum)
    }

    @Test fun aNoteToMyselfAfterTheQuantumKeyIsRemovedSaysThereIsNone() {
        importKeyWithTwoNotebooks()
        generateQuantumKey()
        tap(Ids.PQ_REMOVE_KEY)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 1 }
        tap(Ids.PQ_REMOVE_CONFIRM)
        rule.waitUntil(WAIT_MS) { RealEnv.cbLines().any { it == "pq-key-remove" } && model.app.ui().pqImportFp.isEmpty() }
        assertFalse("the key's blob is gone", RealEnv.pqBlob.exists())
        relaunchAndComposeToMyself()
        rule.waitUntil(30_000) { model.app.compose().pillQuantum == "No quantum key" }
        val card = model.app.compose()
        assertFalse(card.pqMlkemAvailable)
        assertFalse(card.pqMlkemEnabled)
        assertEquals("No quantum key", card.cardQuantumValue)
    }
}
