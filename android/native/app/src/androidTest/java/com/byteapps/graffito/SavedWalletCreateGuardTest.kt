package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import java.io.File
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
 * Sal, 2026-12-18: "Create a new key" asks to confirm replacing the saved wallet WHENEVER a saved wallet file is on
 * the phone, not only after its key is reported lost (that flag lives in memory only, so a relaunch forgot it).
 *
 * Against the REAL shell and AndroidKeyStore: import a key (blob + alias written, auto-unlock opted in), then
 * 1. relaunch with auto-unlock ON: until the boot unlock answers, every sample of Welcome reports
 *    `createReplacesSaved` (the shell guards that window without any extra keychain call), and the unlock lands on
 *    the notebook list;
 * 2. turn auto-unlock OFF in config.json and relaunch: the file probe finds the blob, so Welcome shows "Continue
 *    with saved key" and "Create a new key". Create (and a "More options" create) shows the confirmation with the
 *    shell's saved-wallet warning; Cancel creates nothing and leaves the blob and the config byte-for-byte; Confirm
 *    sends `CreateAcknowledgeReplace` and then the create, which the shell runs.
 *
 * Nothing here deletes, re-wraps or generates a key because of the guard: the blob is compared byte-for-byte and the
 * alias must still be there. Same safety rules as the other real-mode tests (regtest, private data dir, refuses to
 * run over a key it did not create, wipes the blob and alias afterwards).
 */
class SavedWalletCreateGuardTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: File? = null

    /** Must equal graffito_shell::copy::SAVED_WALLET_REPLACE_WARNING's first sentence. */
    private val savedWarning = "This phone already has a saved key."

    private fun shown(tag: String): Boolean = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty()

    private fun inDialog(text: String): Boolean =
        rule.onAllNodes(hasText(text, substring = true) and hasAnyAncestor(hasTestTag(Ids.KEY_LOST_CONFIRM)), useUnmergedTree = true)
            .fetchSemanticsNodes().isNotEmpty()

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
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
        rule.waitUntil(WAIT_MS) { model.ready.value }
    }

    private fun close() {
        scenario?.close()
        scenario = null
    }

    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.app.route() == r && rule.onAllNodesWithTag(Ids.screen(r)).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) { rule.onNodeWithTag(tag).settledClick(rule) }

    private fun aliasPresent(): Boolean =
        java.security.KeyStore.getInstance("AndroidKeyStore").apply { load(null) }.containsAlias("graffito.identity-key")

    @Test fun aSavedWalletFileGuardsEveryCreateAfterARelaunchWithOrWithoutAutoUnlock() {
        // Store: import a public test phrase; that writes the blob and the alias and opts in to auto-unlock.
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.ABANDON)
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        val config = File(dataDir, "config.json")
        assertTrue("auto-unlock is opted in: ${config.readText()}", config.readText().contains("\"auto_unlock\":true"))
        close()
        val blob = RealEnv.blob.readBytes()

        // 1. Auto-unlock ON: before the unlock result, Welcome (if shown at all) reports that a create replaces the
        //    saved wallet. Every sample until the notebook list must say so.
        val fromOn = RealEnv.cbLines().size
        launch()
        val unguarded = mutableListOf<String>()
        rule.waitUntil(WAIT_MS) {
            // Only views the boot has published: before that the snapshot is the default views (route Onboarding,
            // nothing set). Startup's first publish sets the platform's biometric name.
            val booted = model.app.ui().biometricName == "biometrics"
            val route = model.app.route()
            if (booted && route == Route.ONBOARDING && !model.app.onboarding().createReplacesSaved) {
                unguarded += "sample ${unguarded.size}: ${RealEnv.cbLines().drop(fromOn).takeLast(4)}"
            }
            route == Route.NOTEBOOKS
        }
        val onLines = RealEnv.cbLines().drop(fromOn)
        TestEnv.record("auto-unlock-on relaunch cb lines: ${onLines.filter { it.startsWith("boot") || it.startsWith("unlock") }}")
        assertTrue("boot opted in: $onLines", onLines.contains("boot auto-unlock=1"))
        assertTrue("Welcome before the unlock result was guarded at every sample: $unguarded", unguarded.isEmpty())
        close()
        assertArrayEquals("the unlock does not touch the blob", blob, RealEnv.blob.readBytes())

        // 2. Auto-unlock OFF: the file probe alone reports the saved wallet.
        config.writeText(config.readText().replace("\"auto_unlock\":true", "\"auto_unlock\":false"))
        val configOff = config.readText()
        assertTrue("auto-unlock is off: $configOff", configOff.contains("\"auto_unlock\":false"))
        val fromOff = RealEnv.cbLines().size
        launch()
        waitRoute(Route.ONBOARDING)
        rule.waitUntil(WAIT_MS) { shown(Ids.RESTORE_SAVED_KEY) && model.views.value?.onboarding?.createReplacesSaved == true }
        val o = model.app.onboarding()
        assertTrue(o.savedKeyPresent)
        assertFalse("not key-lost: the key is fine", o.keyLost)
        assertTrue(o.createReplacesSaved)
        assertTrue("the shell's saved-wallet warning: ${o.createReplaceWarning}", o.createReplaceWarning.startsWith(savedWarning))
        assertTrue("boot did not unlock: ${RealEnv.cbLines().drop(fromOff)}", RealEnv.cbLines().drop(fromOff).contains("boot auto-unlock=0"))

        // Cancel leg, from "Create a new key": the confirmation, then nothing.
        val beforeCancel = RealEnv.cbLines().size
        tap(Ids.DOOR_CREATE_DEVICE)
        rule.waitUntil(WAIT_MS) { shown(Ids.KEY_LOST_CONFIRM) }
        assertTrue("the dialog shows the saved-wallet warning", inDialog(savedWarning))
        assertTrue("the dialog shows the shell's title", inDialog("Replace the saved key?"))
        tap(Ids.NAV_BACK)
        rule.waitUntil(WAIT_MS) { !shown(Ids.KEY_LOST_CONFIRM) }
        // And from a "More options" create.
        tap(Ids.MORE_OPTIONS)
        tap(Ids.CREATE_12)
        rule.waitUntil(WAIT_MS) { shown(Ids.KEY_LOST_CONFIRM) }
        tap(Ids.NAV_BACK)
        rule.waitUntil(WAIT_MS) { !shown(Ids.KEY_LOST_CONFIRM) }
        rule.waitForIdle()
        assertEquals(Route.ONBOARDING, model.app.route())
        val afterCancel = RealEnv.cbLines().drop(beforeCancel)
        assertFalse("a cancelled confirm creates nothing: $afterCancel", afterCancel.any { it.startsWith("door=create") })
        assertFalse("a cancelled confirm sends no acknowledgement: $afterCancel", afterCancel.any { it.startsWith("create acknowledge-replace") })
        assertArrayEquals("Cancel leaves the blob unchanged", blob, RealEnv.blob.readBytes())
        assertEquals("Cancel leaves the config unchanged", configOff, config.readText())
        assertTrue("the alias is still there", aliasPresent())
        assertTrue("the saved-key door is still there", shown(Ids.RESTORE_SAVED_KEY))

        // Confirm leg: the acknowledgement, then the create, which the shell runs.
        val beforeCreate = RealEnv.cbLines().size
        tap(Ids.DOOR_CREATE_DEVICE)
        rule.waitUntil(WAIT_MS) { shown(Ids.KEY_LOST_CONFIRM) }
        rule.waitForIdle()
        assertFalse("no create before the confirmation", RealEnv.cbLines().drop(beforeCreate).any { it.startsWith("door=create") })
        tap(Ids.KEY_LOST_CONFIRM_CREATE)
        waitRoute(Route.BACKUP_WORDS)
        val created = RealEnv.cbLines().drop(beforeCreate)
        assertTrue("the confirm acknowledged first: $created", created.contains("create acknowledge-replace saved-wallet"))
        assertFalse("the shell guard was satisfied: $created", created.any { it.startsWith("door-create refused") })
        assertTrue("the confirmed create ran: $created", created.any { it == "door=create words=24 source=device" })
        val ack = created.indexOf("create acknowledge-replace saved-wallet")
        val door = created.indexOfFirst { it == "door=create words=24 source=device" }
        assertTrue("the acknowledgement precedes the create: $created", ack in 0 until door)
        assertArrayEquals("starting a create does not touch the blob", blob, RealEnv.blob.readBytes())
        assertTrue("starting a create does not touch the alias", aliasPresent())
        assertEquals("starting a create does not touch auto-unlock", configOff.contains("\"auto_unlock\":false"), config.readText().contains("\"auto_unlock\":false"))
    }
}
