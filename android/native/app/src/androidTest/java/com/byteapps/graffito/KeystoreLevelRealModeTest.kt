package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import java.io.File
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * Steps 1 and 2 of plans/PLAN-graffito-android-keystore-hardening.md through the app: a phone whose seed key an EARLIER build made. The import stores over that key, a relaunch
 * loads with it, and it must stay the same key at the same level throughout. The level is never read on a launch that
 * only probes. Same safety rules as the other real-mode tests ([RealEnv]).
 */
class KeystoreLevelRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: File? = null

    private val alias = "graffito.identity-key"

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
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

    /** Leaving reads the saved key and reports its level too: wait until those lines are in, so that none counts as the next launch's. */
    private fun close() {
        val from = RealEnv.cbLines().size
        scenario?.close()
        scenario = null
        val end = System.currentTimeMillis() + WAIT_MS
        while (RealEnv.cbLines().drop(from).none { it.startsWith("away seed=") }) {
            assertTrue("no away line after closing", System.currentTimeMillis() < end)
            Thread.sleep(20)
        }
    }

    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.app.route() == r && rule.onAllNodesWithTag(Ids.screen(r)).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) { rule.onNodeWithTag(tag).settledClick(rule) }

    private fun keystoreLines(from: Int) = RealEnv.cbLines().drop(from).filter { it.startsWith("keystore ") }

    /** Opens Settings, which is when the shell works the warning out, and reads it off the screen. Leaves Settings open. */
    private fun assertSettingsWarning(level: String) {
        tap(Ids.TAB_SETTINGS)
        waitRoute(Route.SETTINGS)
        assertEquals("the Settings warning follows the level", level == "software", model.app.settings().keyProtectionDegraded)
        val shown = rule.onAllNodesWithText("Key has less protection on this device").fetchSemanticsNodes().size
        assertEquals("and is on the screen", if (level == "software") 1 else 0, shown)
        // The CI image keeps keys in software: the warning says so, and the line that names a safe place must be absent.
        val lines = rule.onAllNodesWithTag(Ids.KEY_STORAGE, useUnmergedTree = true).fetchSemanticsNodes().size
        assertEquals("the key storage line shows only without the warning", if (level == "software") 0 else 1, lines)
    }

    @Test fun anExistingKeyIsKeptAtItsLevelAndIsReadOnlyWhenItIsUsed() {
        // An existing key, not in StrongBox. There is no blob (requireNoKey), so an alias left over wraps nothing.
        Ks.makeOldStyleKey(alias)
        val level = Ks.level(alias)
        val sealed = Ks.seal(alias, "marker".toByteArray())
        val levelLine = "keystore level=$level account=seed"
        TestEnv.record("existing seed key level=$level")
        assertNotEquals("Android reports a level for this image", "unknown", level)

        fun assertSameKey(whenever: String) {
            assertArrayEquals("$whenever: the same key", "marker".toByteArray(), Ks.open(alias, sealed))
            assertEquals("$whenever: the same level", level, Ks.level(alias))
        }

        // 1. Store over it. It passes its probe, so no "keystore create" line: no new key was made.
        launch()
        waitRoute(Route.ONBOARDING)
        val fromImport = RealEnv.cbLines().size
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.ABANDON)
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        rule.waitUntil(WAIT_MS) { keystoreLines(fromImport).isNotEmpty() }
        assertEquals("the store reported the level and made no key", listOf(levelLine), keystoreLines(fromImport))
        assertSettingsWarning(level)
        assertSameKey("after the store")
        val blob = RealEnv.blob.readBytes()
        assertArrayEquals("the blob opens with that key", RealEnv.ABANDON.toByteArray(), Ks.open(alias, blob))
        close()

        // 2. A launch that only probes makes no keystore line at all.
        val config = File(dataDir, "config.json")
        config.writeText(config.readText().replace("\"auto_unlock\":true", "\"auto_unlock\":false"))
        assertTrue("auto-unlock is off", config.readText().contains("\"auto_unlock\":false"))
        val fromBoot = RealEnv.cbLines().size
        launch()
        waitRoute(Route.ONBOARDING)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.RESTORE_SAVED_KEY).fetchSemanticsNodes().isNotEmpty() }
        rule.waitUntil(WAIT_MS) { RealEnv.cbLines().drop(fromBoot).contains("probe saved-key=1") }
        assertEquals("the boot probe reads no level", emptyList<String>(), keystoreLines(fromBoot))

        // 3. The user's own restore loads with the existing key, and that read reports the level.
        model.host.authenticateStub = true
        tap(Ids.RESTORE_SAVED_KEY)
        waitRoute(Route.NOTEBOOKS)
        rule.waitUntil(WAIT_MS) { keystoreLines(fromBoot).isNotEmpty() }
        assertEquals("the load reported the level", listOf(levelLine), keystoreLines(fromBoot))
        assertSettingsWarning(level)
        assertSameKey("after the load")
        assertArrayEquals("the load leaves the blob alone", blob, RealEnv.blob.readBytes())
    }
}
