package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import java.io.File
import java.security.KeyStore
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * Step 0 of plans/PLAN-graffito-android-keystore-hardening.md (finding B4), against the REAL AndroidKeyStore:
 * a saved key whose Keystore alias is gone is reported as "key lost", never papered over with a new key.
 *
 * Import a key (the blob kc-identity_key.bin and the alias graffito.identity-key are written, auto-unlock is
 * opted in), close the app, delete the alias directly through java.security.KeyStore, relaunch on the same data
 * directory. The boot auto-unlock must log `cb: keystore key-lost account=seed`, show the recovery message on
 * Welcome without the "Continue with saved key" door, leave the blob byte-for-byte as it was, and NOT recreate
 * the alias. The last check is what the create-on-load mutant breaks: a load that generates a key puts the
 * alias back (and then fails on the GCM tag with a generic error instead).
 *
 * Same safety rules as the other real-mode tests (regtest, private data dir, refuses to run over a key it did not
 * create, wipes the blob and alias afterwards).
 */
class KeystoreKeyLostTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: File? = null

    private val alias = "graffito.identity-key"

    /** Must equal graffito_shell::copy::KEYSTORE_KEY_LOST. */
    private val keyLostCopy = "Your phone's key store no longer has the key for this wallet. Restore it from your recovery phrase."

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
        launch()
        rule.waitUntil(WAIT_MS) { model.app.route() == Route.ONBOARDING }
    }

    @After fun stop() {
        scenario?.close()
        RealEnv.endRun()
        dataDir?.let { RealEnv.deleteTree(it) }
    }

    private fun launch() {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath)).also { s -> s.onActivity { model = it.model } }
        rule.waitUntil(WAIT_MS) { model.ready.value }
    }

    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.app.route() == r && rule.onAllNodesWithTag(Ids.screen(r)).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) { rule.onNodeWithTag(tag).settledClick(rule) }

    private fun keystore(): KeyStore = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    @Test fun aSavedKeyWhoseKeystoreAliasIsGoneIsReportedLostAndNothingIsRecreatedOrDeleted() {
        // 1. Store: import a public test phrase; that writes the blob and the alias and opts in to auto-unlock.
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.ABANDON)
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        waitRoute(Route.NOTEBOOKS)
        assertTrue("the import wrote the blob", RealEnv.blob.exists())
        assertTrue("the import created the alias", keystore().containsAlias(alias))
        val config = File(dataDir, "config.json")
        assertTrue("auto-unlock is opted in: ${config.readText()}", config.readText().contains("\"auto_unlock\":true"))

        // 2. Close the app, then lose the key the way a Keystore reset or a device transfer does.
        scenario?.close()
        scenario = null
        keystore().deleteEntry(alias)
        assertFalse(keystore().containsAlias(alias))
        val blobBefore = RealEnv.blob.readBytes()
        val from = RealEnv.cbLines().size

        // 3. Relaunch: the boot auto-unlock runs off the launch path and reports the lost key.
        launch()
        try {
            rule.waitUntil(WAIT_MS) { RealEnv.cbLines().drop(from).any { it.startsWith("unlock ") } }
        } catch (e: Throwable) {
            throw AssertionError("no unlock result after relaunch: cb=${RealEnv.cbLines().drop(from).takeLast(8)}", e)
        }
        val mine = RealEnv.cbLines().drop(from)
        TestEnv.record("key-lost relaunch cb lines: ${mine.filter { it.startsWith("keystore") || it.startsWith("unlock") || it.startsWith("boot") }}")
        assertTrue("boot opted in: $mine", mine.contains("boot auto-unlock=1"))
        assertTrue("the backend logged the lost key by class: $mine", mine.contains("keystore key-lost account=seed reason=alias-missing"))
        assertTrue("the shell took the key-lost branch: $mine", mine.contains("unlock key-lost"))
        assertFalse("no generic unlock error: $mine", mine.any { it.startsWith("unlock err=") })

        // The load never created a key (the create-on-load mutant fails here) and never touched the blob.
        assertFalse("a load must not recreate the alias", keystore().containsAlias(alias))
        assertTrue("the blob is still there", RealEnv.blob.exists())
        assertArrayEquals("the blob is unchanged", blobBefore, RealEnv.blob.readBytes())
        assertTrue("auto-unlock stays set: ${config.readText()}", config.readText().contains("\"auto_unlock\":true"))

        // What the user sees: Welcome with the recovery message and no "Continue with saved key" door.
        waitRoute(Route.ONBOARDING)
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.status == keyLostCopy }
        assertEquals(keyLostCopy, model.app.ui().status)
        assertFalse(model.app.onboarding().savedKeyPresent)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.RESTORE_SAVED_KEY).fetchSemanticsNodes().isEmpty() }
        val shown = rule.onAllNodesWithTag(Ids.STATUS, useUnmergedTree = true).fetchSemanticsNodes()
            .flatMap { n -> n.config.getOrNull(SemanticsProperties.Text).orEmpty().map { it.text } }
        assertTrue("the status line shows the message: $shown", shown.any { it.contains(keyLostCopy) })
    }
}
