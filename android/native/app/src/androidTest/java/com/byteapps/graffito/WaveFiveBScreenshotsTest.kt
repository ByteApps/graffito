package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.Route

/**
 * Screenshots of the Wave 5B screens (external wallets, add a wallet, sign on another device, bring the signed copy
 * back), the good states and every bad one the shell exposes, in light, dark, the largest font scale and dark at the
 * largest scale, from the display with the system's own night mode and font scale (restored afterwards). Views are a
 * fixture's; nothing here is a real address, key or transaction. Names are `w5-<state>-<variant>.png`.
 */
class WaveFiveBScreenshotsTest {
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

    private val firstLabel = "Signer · bc1p5cyxnux…"

    private fun shots(): List<Shot> {
        val list = fixture("funding-wallets")
        val menu = { r: ComposeTestRule -> r.onNodeWithContentDescription("Options for $firstLabel").settledClick(r); Unit }
        return listOf(
            Shot("wallets", Route.FUNDING_WALLETS, list),
            Shot("wallets-empty", Route.FUNDING_WALLETS, fixture("funding-wallets-empty")),
            Shot("wallets-menu", Route.FUNDING_WALLETS, list, menu),
            Shot("wallets-remove-ask", Route.FUNDING_WALLETS, list) { r -> menu(r); r.onNodeWithText("Remove").settledClick(r) },
            Shot("wallets-rename", Route.FUNDING_WALLETS, fixture("modal-fund-rename")),
            Shot("wallet-add-blank", Route.FUNDING_WALLET, fixture("funding-wallet-blank")),
            Shot("wallet-add-valid", Route.FUNDING_WALLET, fixture("funding-wallet")),
            Shot("wallet-add-invalid", Route.FUNDING_WALLET, fixture("funding-wallet-invalid")),
            Shot("sign", Route.EXPORT_PSBT, fixture("export-psbt")),
            Shot("sign-text", Route.EXPORT_PSBT, fixture("export-psbt")) { r -> r.onNodeWithText("Transaction text").performScrollTo().settledClick(r); Unit },
            Shot("sign-too-large-for-qr", Route.EXPORT_PSBT, fixture("export-psbt-multiframe")),
            Shot("signed-blank", Route.IMPORT_SIGNED_PSBT, fixture("import-signed-psbt")),
            Shot("signed-typed", Route.IMPORT_SIGNED_PSBT, fixture("import-signed-psbt")) { r ->
                r.onNodeWithTag(Ids.PSBT_IMPORT_FIELD).performTextInput("cHNidP8BAFICAAAAAZn4MOCKPREVIEWSIGNEDCOPYTEXT")
                Unit
            },
            Shot("signed-refused", Route.IMPORT_SIGNED_PSBT, fixture("import-signed-psbt-error")),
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
                // key(): each shot starts from fresh composition state (no menu or sheet left open).
                // An UNBOUND SecureWindow: a private note still asks for the flag, nothing is flagged, so the capture shows
                // the screen (the real activity's flag is asserted in ReadPathScreensTest).
                val noWindow = com.byteapps.graffito.ui.SecureWindow()
                a.setContent { GraffitoTheme { state.value?.let { v -> key(shotNo.intValue) { GraffitoContent(v, {}, secureWindow = noWindow) } } } }
            },
        )
        val dedup = ShotDedup.Pass()
        val overflows = ArrayList<String>()
        for ((i, s) in all.withIndex()) {
            // Remembered UI choices (the open "Transaction details") live in prefs and outlive key(): clear them, or
            // one shot's tap shows up in the next (confirm-details leaked into confirm-broadcast-failed).
            scenario!!.onActivity { it.getSharedPreferences("graffito-ui", android.content.Context.MODE_PRIVATE).edit().clear().commit() }
            state.value = s.views
            shotNo.intValue = i
            rule.waitUntil(5_000) { rule.onAllNodesWithTag(Ids.screen(s.route)).fetchSemanticsNodes().size == 1 }
            rule.waitForIdle()
            Thread.sleep(if (i == 0) 1800L else 700L)
            s.act(rule)
            rule.waitForIdle()
            // Sheets and dialogs animate in; menus pop.
            Thread.sleep(1000L)
            dedup.record(s.name, TestEnv.screenshot("w5-${s.name}-$name.png"))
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

    companion object { const val SHOT_COUNT = 14 }
}
