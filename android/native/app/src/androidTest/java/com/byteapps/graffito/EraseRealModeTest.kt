package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import java.io.File
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.QuantumKeyState
import uniffi.graffito_shell.Route

/**
 * Erasing the wallet through its dialog removes both saved keys, the wallet's and the quantum key: the REAL shell on
 * the real AndroidKeyStore. The shell's own check looks at the files only, so this one looks at the key store entries
 * too. Both keys are made for the run; no message here holds anything of them.
 *
 * Same guards as the other real-mode tests ([RealEnv]).
 */
class EraseRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private lateinit var dataDir: File

    /** `alias()` of `graffito-platform/src/keychain/android.rs` for the two accounts; the files are [RealEnv]'s. */
    private val aliases = listOf("graffito.identity-key", "graffito.pq-imported")

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
    }

    @After fun stop() {
        try {
            scenario?.close()
        } finally {
            RealEnv.endRun()
            RealEnv.deleteTree(dataDir)
        }
    }

    private fun count(tag: String) = rule.onAllNodesWithTag(tag, useUnmergedTree = true).fetchSemanticsNodes().size

    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == r && count(Ids.screen(r)) == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) { rule.onNodeWithTag(tag).settledClick(rule) }

    /** What is saved: the wallet's file and key store entry, then those of the quantum key. */
    private fun saved(): List<Boolean> {
        val store = Ks.store()
        return listOf(RealEnv.blob.exists(), store.containsAlias(aliases[0]), RealEnv.pqBlob.exists(), store.containsAlias(aliases[1]))
    }

    /** A new wallet from Welcome, with its words written down and asked back. */
    private fun create() {
        waitRoute(Route.ONBOARDING)
        rule.waitUntil(WAIT_MS) { !rule.onNodeWithTag(Ids.DOOR_CREATE_DEVICE).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled) }
        tap(Ids.DOOR_CREATE_DEVICE)
        waitRoute(Route.BACKUP_WORDS)
        val words = model.app.ui().backupWordList.reveal()
        tap(Ids.BACKUP_CONTINUE)
        waitRoute(Route.QUIZ)
        model.app.quiz().quizPositions.forEachIndexed { i, p ->
            rule.onNodeWithTag(Ids.quizWordField(i + 1)).performTextInput(words[p - 1])
        }
        rule.waitForIdle()
        tap(Ids.QUIZ_SUBMIT)
        waitRoute(Route.NOTEBOOKS)
    }

    private fun openQuantumKeys() {
        tap(Ids.TAB_SETTINGS)
        waitRoute(Route.SETTINGS)
        rule.onNodeWithTag(Ids.OPEN_PQ_KEYS).performScrollTo()
        tap(Ids.OPEN_PQ_KEYS)
        waitRoute(Route.QUANTUM_KEYS)
    }

    @Test fun erasingTheWalletRemovesBothSavedKeysAndANewWalletHasNoQuantumKey() {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir.absolutePath))  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
        scenario!!.onActivity { model = it.model }
        rule.waitUntil(WAIT_MS) { model.ready.value }
        create()
        assertEquals("only the wallet's key is saved", listOf(true, true, false, false), saved())

        openQuantumKeys()
        if (count(Ids.PQ_GENERATE) == 0) tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_GENERATE) == 1 }
        tap(Ids.PQ_GENERATE)
        rule.waitUntil(30_000) { model.app.ui().pqImportFp.isNotEmpty() && count(Ids.PQ_OPEN_EXPORT) == 1 }
        // The names are the real ones: without this, "gone" below could pass on names that never existed.
        assertEquals("both keys are saved", listOf(true, true, true, true), saved())

        rule.onAllNodesWithTag(Ids.NAV_BACK)[0].settledClick(rule)
        waitRoute(Route.SETTINGS)
        rule.onNodeWithTag(Ids.OPEN_RESET_CONFIRM).performScrollTo()
        tap(Ids.OPEN_RESET_CONFIRM)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_RESET_CONFIRM) == 1 }
        assertEquals("the question alone removes nothing", listOf(true, true, true, true), saved())
        tap(Ids.RESET_IDENTITY)
        waitRoute(Route.ONBOARDING)
        assertEquals("nothing is left of either key", listOf(false, false, false, false), saved())
        assertTrue("no message says that a key may be left", model.app.ui().status.isEmpty())
        assertEquals("no door to a saved wallet", false, model.app.onboarding().savedKeyPresent)

        create()
        openQuantumKeys()
        rule.waitUntil(WAIT_MS) { model.app.quantumKeys().pqKeyState != QuantumKeyState.CHECKING }
        assertEquals("the new wallet has no quantum key", QuantumKeyState.NONE, model.app.quantumKeys().pqKeyState)
        assertTrue("and names none", model.app.ui().pqImportFp.isEmpty())
        assertEquals("nor offers one to export", 0, count(Ids.PQ_OPEN_EXPORT))
        assertEquals("only the new wallet's key is saved", listOf(true, true, false, false), saved())
    }
}
