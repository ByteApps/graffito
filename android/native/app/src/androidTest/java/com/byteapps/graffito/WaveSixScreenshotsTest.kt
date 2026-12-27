package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performScrollTo
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.QuantumKeyState
import uniffi.graffito_shell.QuantumMessageKind
import uniffi.graffito_shell.Route

/**
 * Screenshots of Wave 6 (private keys, quantum keys and the replace dialog), in light, dark, the largest font scale
 * and dark at the largest scale, from the display with the system's own night mode and font scale (restored
 * afterwards). Both routes are capture-proof, so the content is rendered in a test activity with an UNBOUND
 * SecureWindow (the screens still ask for the flag, nothing is flagged), as the onboarding and Wave 4 shots do; the
 * real activity's flag is asserted in [WaveSixScreensTest]. Views are the bridge fixtures with Kotlin-side variants;
 * every secret on them is the existing reveal phrase or an obviously fake placeholder.
 */
class WaveSixScreenshotsTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<ComponentActivity>? = null
    private val state = mutableStateOf<ScreenViews?>(null)
    private val shotNo = mutableIntStateOf(0)
    private var previousNight: String? = null
    private var previousFontScale: String? = null
    private var saved = false

    @After fun restore() {
        scenario?.close()
        if (!saved) return
        previousNight?.let { TestEnv.shell("cmd uimode night $it") }
        TestEnv.restoreSetting("system", "font_scale", previousFontScale)
    }

    private fun fixture(name: String): ScreenViews = GraffitoApp.newFixture(name).let { ScreenViews.of(it).also { _ -> it.close() } }

    private class Shot(val name: String, val route: Route, val views: ScreenViews, val act: (ComposeTestRule) -> Unit = {})

    private fun openAdvanced(scrollTo: String?) = { r: ComposeTestRule ->
        r.onNodeWithTag(Ids.PQ_ADVANCED_TOGGLE).settledClick(r)
        r.waitForIdle()
        if (scrollTo != null) r.onNodeWithTag(scrollTo).performScrollTo()
        Unit
    }

    private fun shots(): List<Shot> {
        val hidden = fixture("private-keys-hidden")
        val recovery = fixture("private-keys-recovery")
        val wif = fixture("private-keys-wif")
        // xprv: the WIF fixture's state with the account-level format picked (no notebook picker), a fake value.
        val fakeXprv = "FIXTURE-NOT-A-KEY-xprv-placeholder-account-level-key"
        val xprv = wif.copy(
            ui = wif.ui.copy(revealPrivateFormat = "xprv"),
            privateKeys = wif.privateKeys.copy(revealPrivateValue = RedactedSecret(fakeXprv)),
        )
        val noKey = fixture("quantum-keys-no-key")
        val hasKey = fixture("quantum-keys-has-key")
        fun importLine(name: String, line: String) =
            Shot(name, Route.QUANTUM_KEYS, noKey.copy(quantumKeys = noKey.quantumKeys.copy(pqImportError = line))) {
                it.onNodeWithTag(Ids.PQ_ERROR).performScrollTo().assertIsDisplayed(); Unit
            }
        return listOf(
            Shot("private-keys-hidden", Route.PRIVATE_KEYS, hidden),
            Shot("private-keys-recovery", Route.PRIVATE_KEYS, recovery),
            Shot("private-keys-seedqr", Route.PRIVATE_KEYS, recovery.copy(privateKeys = recovery.privateKeys.copy(revealShowSeedqr = true))),
            Shot("private-keys-xprv", Route.PRIVATE_KEYS, xprv),
            Shot("private-keys-wif", Route.PRIVATE_KEYS, wif),
            Shot("private-keys-copy-failed", Route.PRIVATE_KEYS, wif.copy(ui = wif.ui.copy(status = "Copy failed"))) {
                it.onNodeWithTag(Ids.STATUS).performScrollTo(); Unit
            },
            Shot("quantum-keys", Route.QUANTUM_KEYS, noKey),
            Shot("quantum-keys-levels", Route.QUANTUM_KEYS, noKey, openAdvanced(Ids.pqLevel("1024"))),
            Shot("quantum-keys-generate", Route.QUANTUM_KEYS, noKey, openAdvanced(Ids.PQ_GENERATE)),
            Shot("quantum-keys-import", Route.QUANTUM_KEYS, noKey, openAdvanced(Ids.PQ_IMPORT_SUBMIT)),
            Shot("quantum-keys-my-key", Route.QUANTUM_KEYS, hasKey, openAdvanced(Ids.PQ_IMPORTED_COPY_PUBLIC)),
            // A refusal is the shell's own string; it opens Advanced by itself.
            Shot(
                "quantum-keys-import-error", Route.QUANTUM_KEYS,
                noKey.copy(quantumKeys = noKey.quantumKeys.copy(pqImportError = "This isn't a quantum key Graffito can read.")),
            ) { it.onNodeWithTag(Ids.PQ_ERROR).performScrollTo(); Unit },
            importLine("quantum-keys-not-saved", "Your quantum key could not be saved. Try again."),
            importLine("quantum-keys-not-saved-locked", "Your quantum key could not be saved because the phone is locked. Unlock your phone, then try again."),
            importLine("quantum-keys-clipboard-empty", "Nothing to paste. Copy your quantum key first."),
            importLine("quantum-keys-file-unreadable", "That file could not be read. Choose another file."),
            // A remove whose prompt was not passed: the user is still at Remove, and sees the line from there.
            Shot(
                "quantum-keys-not-removed", Route.QUANTUM_KEYS,
                hasKey.copy(quantumKeys = hasKey.quantumKeys.copy(pqImportError = "Not confirmed, so your quantum key was not removed.", pqImportErrorKind = QuantumMessageKind.NOTICE)),
            ) {
                it.onNodeWithTag(Ids.PQ_REMOVE_KEY).performScrollTo().assertIsDisplayed()
                it.onNodeWithTag(Ids.PQ_ERROR).assertIsDisplayed()
                Unit
            },
            // The saved key could not be read: no card says so, and the line stays in the bar.
            Shot("quantum-keys-unread", Route.QUANTUM_KEYS, noKey.copy(quantumKeys = noKey.quantumKeys.copy(
                pqImportError = "Could not read your saved quantum key. A new one would replace it.",
                pqImportErrorKind = QuantumMessageKind.KEY_STATE, pqKeyState = QuantumKeyState.UNREAD,
            ))) { it.onNodeWithTag(Ids.PQ_ERROR).assertIsDisplayed(); Unit },
            // A WIF or hex key has none either, and can have a separate one.
            Shot("quantum-keys-none-to-share", Route.QUANTUM_KEYS, noKey.copy(quantumKeys = noKey.quantumKeys.copy(pqKeyFingerprint = ""), ui = noKey.ui.copy(watchOnly = false))),
            // A view-only identity has no seed-derived key: no card, Copy off with its reason.
            Shot("quantum-keys-view-only", Route.QUANTUM_KEYS, noKey.copy(quantumKeys = noKey.quantumKeys.copy(pqKeyFingerprint = ""), ui = noKey.ui.copy(watchOnly = true))),
            Shot("quantum-keys-lost", Route.QUANTUM_KEYS, fixture("quantum-keys-lost")) {
                it.onNodeWithTag(Ids.PQ_REMOVE_KEY).performScrollTo()
                it.onNodeWithTag(Ids.PQ_ERROR).assertDoesNotExist() // the card says it
                Unit
            },
            // Advanced closed by the user: its row still says that the key is lost.
            Shot("quantum-keys-lost-closed", Route.QUANTUM_KEYS, fixture("quantum-keys-lost")) {
                it.onNodeWithTag(Ids.PQ_ADVANCED_TOGGLE).performScrollTo().settledClick(it)
                it.onNodeWithTag(Ids.PQ_REMOVE_KEY).assertDoesNotExist()
                it.onNodeWithTag(Ids.PQ_ADVANCED_TOGGLE).performScrollTo().assertIsDisplayed()
                Unit
            },
            Shot("quantum-keys-replace-dialog", Route.QUANTUM_KEYS, fixture("modal-pq-replace-confirm")),
            Shot("quantum-keys-remove-dialog", Route.QUANTUM_KEYS, hasKey) {
                openAdvanced(Ids.PQ_REMOVE_KEY)(it)
                it.onNodeWithTag(Ids.PQ_REMOVE_KEY).settledClick(it)
                it.onNodeWithTag(Ids.PQ_REMOVE_DIALOG).assertIsDisplayed()
                Unit
            },
        )
    }

    private fun isNight(a: ComponentActivity) =
        (a.resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) ==
            android.content.res.Configuration.UI_MODE_NIGHT_YES

    private fun variant(name: String, night: Boolean, scale: Float) {
        if (!saved) {
            previousNight = TestEnv.nightMode()
            previousFontScale = TestEnv.getSetting("system", "font_scale")
            TestEnv.record("pre night=$previousNight font_scale=$previousFontScale")
            saved = true
        }
        scenario?.close(); scenario = null
        TestEnv.shell("cmd uimode night ${if (night) "yes" else "no"}")
        TestEnv.shell("settings put system font_scale $scale")
        val all = shots()
        state.value = all.first().views
        shotNo.intValue = 0
        scenario = launchComposeAwaiting(
            rule, "$name screenshot pass",
            configApplied = { Math.abs(it.resources.configuration.fontScale - scale) < 0.01f && isNight(it) == night },
            ready = { rule.onAllNodesWithTag(Ids.screen(all.first().route)).fetchSemanticsNodes().size == 1 },
            configTimeoutMs = 10_000, readyTimeoutMs = 10_000,
            content = { a ->
                a.enableEdgeToEdge()
                // key(): each shot starts from fresh composition state (Advanced closed, nothing scrolled).
                // An UNBOUND SecureWindow: the key screens still ask for the flag, nothing is flagged, so the capture
                // shows the screen (the real activity's flag is asserted in WaveSixScreensTest).
                val noWindow = com.byteapps.graffito.ui.SecureWindow()
                a.setContent { GraffitoTheme { state.value?.let { v -> key(shotNo.intValue) { GraffitoContent(v, {}, secureWindow = noWindow) } } } }
            },
        )
        val dedup = ShotDedup.Pass()
        val overflows = ArrayList<String>()
        for ((i, s) in all.withIndex()) {
            state.value = s.views
            shotNo.intValue = i
            rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.screen(s.route)).fetchSemanticsNodes().size == 1 }
            rule.waitForIdle()
            Thread.sleep(if (i == 0) 1800L else 700L)
            s.act(rule)
            rule.waitForIdle()
            // Dialogs animate in.
            Thread.sleep(1000L)
            dedup.record(s.name, TestEnv.screenshot("w6-${s.name}-$name.png"))
            if (scale >= 2.0f) overflows += TextOverflowCheck.findOverflows(rule).map { "${s.name}: $it" }
        }
        assertEquals(SHOT_COUNT, all.size)
        dedup.assertNoDuplicates(name)
        if (overflows.isNotEmpty()) throw AssertionError("Text overflows at the largest font ($name):\n  " + overflows.joinToString("\n  "))
    }

    @Test fun light() = variant("light", night = false, scale = 1.0f)
    @Test fun dark() = variant("dark", night = true, scale = 1.0f)
    @Test fun largestFont() = variant("largest-font", night = false, scale = 2.0f)
    @Test fun darkLargestFont() = variant("dark-largest-font", night = true, scale = 2.0f)

    companion object { const val SHOT_COUNT = 24 }
}
