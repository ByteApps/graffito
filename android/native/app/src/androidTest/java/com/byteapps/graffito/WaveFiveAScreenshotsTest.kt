package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.onFirst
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
 * Screenshots of the Wave 5 wallet screens (Coins, the sweep and consolidate form) and the activity actions on
 * Transactions and the note (Speed up, Send again), the good states and every bad one the shell exposes, in light,
 * dark, the largest font scale and dark at the largest scale, from the display with the system's own night mode and
 * font scale (restored afterwards). Views are a fixture's with sample content on top; nothing here is a real address
 * or transaction.
 */
class WaveFiveAScreenshotsTest {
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

    private fun shots(): List<Shot> {
        val coins = fixture("coins")
        val spending = fixture("coins-spending")
        val sweep = fixture("sweep-ready")
        val consolidate = fixture("consolidate-ready")
        val activity = fixture("activity")
        val pendingNote = fixture("note-own-pending")
        val bump = fixture("modal-bump-dialog")
        val menu = { r: ComposeTestRule -> r.onNodeWithContentDescription("More options").settledClick(r); Unit }
        val rowMenu = { r: ComposeTestRule -> r.onAllNodesWithContentDescription("Transaction options")[0].settledClick(r); Unit }
        return listOf(
            Shot("coins", Route.COINS, coins),
            Shot("coins-one-coin", Route.COINS, coins.copy(ui = coins.ui.copy(coins = coins.ui.coins.take(1), coinsSummary = "1 coin \u00b7 120,000 sats \u00b7 1 notebook"))),
            Shot("coins-syncing", Route.COINS, coins.copy(ui = coins.ui.copy(walletScanBusy = true, netBusy = true))),
            Shot("coins-empty", Route.COINS, coins.copy(ui = coins.ui.copy(coins = emptyList(), coinsSummary = "No notebook coins yet \u2014 fund a notebook's address to add some."))),
            Shot("coins-refused", Route.COINS, coins.copy(ui = coins.ui.copy(status = "Combining needs at least 2 coins in your notebooks. Refresh, or add funds first."))),
            Shot("coins-spending", Route.COINS, spending),
            Shot("sweep", Route.SWEEP, sweep),
            Shot("sweep-custom-rate", Route.SWEEP, sweep.copy(sweep = sweep.sweep.copy(sweepTier = 3, sweepRateText = "7"))),
            Shot("sweep-coins-open", Route.SWEEP, sweep.copy(sweep = sweep.sweep.copy(sweepInputsExpanded = true))) { r ->
                r.onAllNodesWithTag(Ids.ACT_EXPLORER).onFirst().performScrollTo()
            },
            Shot("sweep-locktime-open", Route.SWEEP, sweep.copy(sweep = sweep.sweep.copy(sweepLocktimeExpanded = true))) { r ->
                // The open section sits below the fold at the largest font: show it, or the shot equals "sweep".
                r.onAllNodesWithTag(Ids.SET_SWEEP_LOCKTIME).onFirst().performScrollTo()
            },
            Shot("sweep-own-notebook", Route.SWEEP, sweep.copy(sweep = sweep.sweep.copy(
                sweepDestNote = "Heads up: sweeping between your own notebooks publicly links their addresses on-chain."))),
            Shot("sweep-cant-cover-fee", Route.SWEEP, sweep.copy(sweep = sweep.sweep.copy(
                sweepCoins = sweep.sweep.sweepCoins.take(1).map { it.copy(value = "200 sats") }, sweepCostLine = "balance 200 sats can't cover the ~290 sat fee"))),
            Shot("sweep-syncing", Route.SWEEP, sweep.copy(ui = sweep.ui.copy(walletScanBusy = true))),
            Shot("sweep-send-failed", Route.SWEEP, sweep.copy(ui = sweep.ui.copy(status = "There are no coins to send. Add funds, or refresh the Wallet tab."))),
            Shot("sweep-watch-only", Route.SWEEP, sweep.copy(ui = sweep.ui.copy(watchOnly = true))),
            Shot("sweep-fee-from-wallet", Route.SWEEP, sweep.copy(ui = sweep.ui.copy(watchOnly = true, fundingReady = true), sweep = sweep.sweep.copy(sweepFundExternal = true,
                fundingSummary = "taproot \u00b7 bcrt1p2caq\u20266hrewe \u00b7 2 coins \u00b7 220000 sats",
                sweepCostLine = "destination receives 246090 sats in full \u00b7 fee ~412 sats from the external wallet (219588 sats change back)"))) { r ->
                r.onNodeWithText("Use a different external wallet").performScrollTo()
            },
            Shot("sweep-needs-funding-wallet", Route.SWEEP, sweep.copy(ui = sweep.ui.copy(watchOnly = true, fundingReady = false), sweep = sweep.sweep.copy(sweepFundExternal = true,
                fundingSummary = "Set an external wallet",
                sweepCostLine = "sweeps 246090 sats in full \u2014 pick an external wallet for the fee"))),
            Shot("consolidate", Route.SWEEP, consolidate),
            Shot("consolidate-coins-open", Route.SWEEP, consolidate.copy(sweep = consolidate.sweep.copy(sweepInputsExpanded = true))) { r ->
                r.onAllNodesWithTag(Ids.ACT_EXPLORER).onFirst().performScrollTo()
            },
            Shot("transactions", Route.ACTIVITY, activity),
            Shot("transactions-row-menu", Route.ACTIVITY, activity, rowMenu),
            Shot("transactions-empty", Route.ACTIVITY, activity.copy(ui = activity.ui.copy(activity = emptyList()), activity = activity.activity.copy(activitySummary = "No transactions yet."))),
            Shot("speed-up-dialog", Route.ACTIVITY, bump),
            Shot("note-pending", Route.NOTE, pendingNote),
            Shot("note-pending-menu", Route.NOTE, pendingNote, menu),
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

    companion object { const val SHOT_COUNT = 25 }
}
