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
 * The key-lost state is PERSISTENT (`OnboardingView.keyLost`): Welcome shows the key-lost card, not a status line.
 * "Restore from backup" opens Import; "Create a new key" first asks to confirm that the saved wallet file is
 * replaced, and nothing is created until that confirmation (no `door=create` line, still on Welcome); Cancel leaves
 * the card. The confirmation sends `CreateAcknowledgeReplace` (formerly `KeyLostAcknowledgeReplace`, kept as an
 * alias) before the create, which the shell requires while key-lost. Starting a create does not end the state: only a saved new key does.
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

    /** Must equal graffito_shell::copy::KEYSTORE_KEY_LOST_TITLE. */
    private val keyLostTitle = "Your saved key can't be opened on this phone"

    private fun shown(tag: String): Boolean = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().isNotEmpty()

    /** Text shown inside the key-lost card. */
    private fun inCard(text: String): Boolean =
        rule.onAllNodes(hasText(text, substring = true) and hasAnyAncestor(hasTestTag(Ids.KEY_LOST_CARD)), useUnmergedTree = true)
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
        rule.useItAnyway()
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

        // 3. Relaunch: the boot auto-unlock runs off the launch path and reports the lost key. Before its result
        //    (and after it, key-lost) every sample of Welcome reports that a create replaces the saved wallet: the
        //    shell guards the pending-unlock window too, without any extra keychain call.
        launch()
        val unguarded = mutableListOf<Int>()
        var samples = 0
        try {
            rule.waitUntil(WAIT_MS) {
                samples++
                // Only views the boot has published: before that the snapshot is the default views (route
                // Onboarding, nothing set). Startup's first publish sets the platform's biometric name.
                if (model.app.ui().biometricName == "biometrics" && model.app.route() == Route.ONBOARDING &&
                    !model.app.onboarding().createReplacesSaved) unguarded += samples
                RealEnv.cbLines().drop(from).any { it.startsWith("unlock ") }
            }
        } catch (e: Throwable) {
            throw AssertionError("no unlock result after relaunch: cb=${RealEnv.cbLines().drop(from).takeLast(8)}", e)
        }
        val mine = RealEnv.cbLines().drop(from)
        TestEnv.record("key-lost relaunch cb lines: ${mine.filter { it.startsWith("keystore") || it.startsWith("unlock") || it.startsWith("boot") }}")
        assertTrue("boot opted in: $mine", mine.contains("boot auto-unlock=1"))
        assertTrue("the backend logged the lost key by class: $mine", mine.contains("keystore key-lost account=seed reason=alias-missing"))
        assertTrue("the shell took the key-lost branch: $mine", mine.contains("unlock key-lost"))
        assertFalse("no generic unlock error: $mine", mine.any { it.startsWith("unlock err=") })
        assertTrue("Welcome was guarded at every sample before the result ($samples samples): $unguarded", unguarded.isEmpty())

        // The load never created a key (the create-on-load mutant fails here) and never touched the blob.
        assertFalse("a load must not recreate the alias", keystore().containsAlias(alias))
        assertTrue("the blob is still there", RealEnv.blob.exists())
        assertArrayEquals("the blob is unchanged", blobBefore, RealEnv.blob.readBytes())
        assertTrue("auto-unlock stays set: ${config.readText()}", config.readText().contains("\"auto_unlock\":true"))

        // What the user sees: Welcome with the persistent key-lost card and no "Continue with saved key" door.
        waitRoute(Route.ONBOARDING)
        rule.waitUntil(WAIT_MS) { model.views.value?.onboarding?.keyLost == true && shown(Ids.KEY_LOST_CARD) }
        val o = model.app.onboarding()
        assertTrue(o.keyLost)
        assertEquals(keyLostTitle, o.keyLostTitle)
        assertFalse(o.savedKeyPresent)
        val status = model.app.ui().status
        assertFalse("the card, not the status line, carries it: $status", status == keyLostTitle || status.contains("key store"))
        rule.waitUntil(WAIT_MS) { !shown(Ids.RESTORE_SAVED_KEY) }
        assertFalse("the plain import door is replaced by Restore from backup", shown(Ids.DOOR_IMPORT))
        assertFalse("the plain create door is replaced by Create a new key", shown(Ids.DOOR_CREATE_DEVICE))
        assertTrue("the card shows the title", inCard(keyLostTitle))
        assertTrue("the card names every backup kind", inCard("WIF, xprv or hex"))

        // "Restore from backup" is the import flow; back returns to the same card.
        tap(Ids.KEY_LOST_RESTORE)
        waitRoute(Route.IMPORT_KEY)
        tap(Ids.NAV_BACK)
        waitRoute(Route.ONBOARDING)
        rule.waitUntil(WAIT_MS) { shown(Ids.KEY_LOST_CARD) }

        // Cancel leg: "Create a new key", then Cancel. Nothing is created and the card stays.
        val beforeCancel = RealEnv.cbLines().size
        tap(Ids.KEY_LOST_CREATE)
        rule.waitUntil(WAIT_MS) { shown(Ids.KEY_LOST_CONFIRM) }
        tap(Ids.NAV_BACK)
        rule.waitUntil(WAIT_MS) { !shown(Ids.KEY_LOST_CONFIRM) }
        rule.waitForIdle()
        assertEquals(Route.ONBOARDING, model.app.route())
        val afterCancel = RealEnv.cbLines().drop(beforeCancel)
        assertFalse("a cancelled confirm creates nothing: $afterCancel", afterCancel.any { it.startsWith("door=create") })
        assertFalse("a cancelled confirm sends no acknowledgement: $afterCancel", afterCancel.any { it.startsWith("key-lost acknowledge-replace") })
        assertTrue("the card is still shown after Cancel", shown(Ids.KEY_LOST_CARD))
        assertTrue(model.app.onboarding().keyLost)

        // "Create a new key" asks first: the dialog, still on Welcome, nothing created.
        val beforeCreate = RealEnv.cbLines().size
        tap(Ids.KEY_LOST_CREATE)
        rule.waitUntil(WAIT_MS) { shown(Ids.KEY_LOST_CONFIRM) }
        rule.waitForIdle()
        assertEquals(Route.ONBOARDING, model.app.route())
        assertFalse("no create before the confirmation", RealEnv.cbLines().drop(beforeCreate).any { it.startsWith("door=create") })
        // Confirmed: the create starts. The key-lost state outlives it until a new key is actually saved.
        tap(Ids.KEY_LOST_CONFIRM_CREATE)
        waitRoute(Route.BACKUP_WORDS)
        val created = RealEnv.cbLines().drop(beforeCreate)
        assertTrue("the confirm acknowledged first: $created", created.contains("key-lost acknowledge-replace"))
        assertFalse("the shell guard was satisfied: $created", created.contains("door-create refused key-lost"))
        assertTrue("the confirmed create ran: $created", created.any { it == "door=create words=24 source=device" })
        assertTrue("a create that saved nothing leaves the state set", model.app.onboarding().keyLost)
        assertArrayEquals("starting a create does not touch the blob", blobBefore, RealEnv.blob.readBytes())
    }
}
