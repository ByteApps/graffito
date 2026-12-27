package com.byteapps.graffito

import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasScrollAction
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
import com.byteapps.graffito.ui.screens.EXTERNAL_CHANGE
import com.byteapps.graffito.ui.screens.OWN_CHANGE
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.Route

/**
 * Screenshots of the Wave 4 write path (compose, its per-note sheets and dialogs, confirm, pay from, change), the
 * good states and every bad one the shell exposes, in light, dark, the largest font scale and dark at the largest
 * scale, from the display with the system's own night mode and font scale (restored afterwards). Views are a
 * fixture's with sample content on top; nothing here is a real address or transaction.
 */
class WaveFourScreenshotsTest {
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
        val c0 = fixture("compose")
        // The ordinary note: paying from the notebook, nothing wrong.
        val base = c0.copy(
            ui = c0.ui.copy(fundExternal = false, payFrom = "notebook", spendEnough = true, mixedLinkageHint = false, watchOnly = false, status = ""),
            compose = c0.compose.copy(giftValid = true, giftError = "", composeSending = false, sheetKind = "", cardOpen = false, composeText = ""),
        )
        val typed = base.copy(compose = base.compose.copy(composeText = "Meet at the usual place on Friday. Bring the spare key."))
        // An external wallet pays and its chosen coins are too few: the shell's sentence (`copy::external_coins_short`).
        val externalShort = typed.copy(
            ui = typed.ui.copy(payFrom = "wallet:aa", fundExternal = true, fundingReady = true, spendEnough = false),
            compose = typed.compose.copy(costSize = "", costFee = "", costLine = "The chosen coins are 1,200 sats short for this note. Choose more coins in Pay from."),
            change = typed.change.copy(changeError = ""),
        )
        val payer = typed.ui.fundingWallets.first()
        fun sheet(kind: String, f: (uniffi.graffito_shell.ComposeView) -> uniffi.graffito_shell.ComposeView = { it }) =
            base.copy(compose = f(base.compose.copy(sheetKind = kind)))
        // A per-setting sheet is reached the way a user reaches it: the Options sheet, then the setting's row. The
        // views here are the shell's, so the row's tap changes nothing by itself; the sheet's own state follows it.
        fun viaOptions(name: String, label: String, kind: String, f: (uniffi.graffito_shell.ComposeView) -> uniffi.graffito_shell.ComposeView = { it }) =
            Shot(name, Route.COMPOSE, base.copy(compose = base.compose.copy(cardOpen = true))) { r ->
                r.onNode(hasTestTag(Ids.CARD_ROW) and hasText(label)).settledClick(r)
                state.value = sheet(kind, f)
                Unit
            }
        val costOpen = { r: ComposeTestRule -> r.onNodeWithText("Costs about", substring = true).settledClick(r); Unit }
        val conf = fixture("confirm")
        val cp = fixture("compose-public")
        val publicDraft = cp.copy(
            ui = cp.ui.copy(fundExternal = false, payFrom = "notebook", spendEnough = true, mixedLinkageHint = false, watchOnly = false, status = ""),
            compose = cp.compose.copy(giftValid = true, giftError = "", composeSending = false, sheetKind = "", cardOpen = false,
                composeText = "Meet at the usual place on Friday. Bring the spare key."),
        )
        val pf = fixture("pay-from")
        val pfCoins = fixture("pay-from-coins")
        val ch = fixture("change")
        // A private note to myself, from the shell's own fixtures; they pay from an external wallet, and this is the
        // ordinary notebook note.
        fun self(state: String): ScreenViews {
            val v = fixture("compose-self-$state")
            return v.copy(
                ui = v.ui.copy(fundExternal = false, spendEnough = true, mixedLinkageHint = false, status = ""),
                compose = v.compose.copy(composeSending = false, sheetKind = "", cardOpen = false),
            )
        }
        fun options(v: ScreenViews) = v.copy(compose = v.compose.copy(cardOpen = true))
        fun quantumSheet(v: ScreenViews) = v.copy(compose = v.compose.copy(sheetKind = "quantum"))
        val selfShots = listOf("ready", "off", "checking", "unread", "lost").flatMap { state ->
            listOf(
                Shot("self-quantum-$state", Route.COMPOSE, self(state)),
                Shot("self-quantum-$state-options", Route.COMPOSE, options(self(state))),
                Shot("self-quantum-$state-sheet", Route.COMPOSE, quantumSheet(self(state))),
            )
        }
        val selfPassphrase = self("ready").let { it.copy(compose = it.compose.copy(sheetKind = "passphrase")) }
        return selfShots + listOf(
            Shot("self-passphrase-sheet", Route.COMPOSE, selfPassphrase),
            Shot("compose-empty", Route.COMPOSE, base),
            Shot("compose-typed", Route.COMPOSE, typed),
            Shot("compose-cost-open", Route.COMPOSE, typed, costOpen),
            // The shell's own public draft (fixture "compose-public"); the typed shot above is the private one.
            Shot("compose-public-draft", Route.COMPOSE, publicDraft),
            Shot("compose-options-sheet", Route.COMPOSE, base.copy(compose = base.compose.copy(cardOpen = true))),
            // Only the place for the leftover was changed: the mark is on its line, not on the payer's.
            Shot("compose-options-leftover-changed", Route.COMPOSE, base.copy(
                ui = base.ui.copy(changeChoice = "wallet:${base.ui.fundingWallets.first().id}"),
                compose = base.compose.copy(cardOpen = true, ovPayfrom = false, ovChange = true, hasOverrides = true),
            )) { r -> r.onNode(hasTestTag(Ids.CARD_ROW) and hasText("Pay from")).performScrollTo(); Unit },
            Shot("compose-external-wallet", Route.COMPOSE, c0),
            Shot("compose-external-short", Route.COMPOSE, externalShort),
            Shot("compose-external-no-coins", Route.COMPOSE, externalShort.copy(compose = externalShort.compose.copy(costLine = ""))),
            Shot("compose-external-passphrase-options", Route.COMPOSE, externalShort.copy(ui = externalShort.ui.copy(spendEnough = true),
                compose = typed.compose.copy(composePrivate = true, pqPassphraseEnabled = true, cardOpen = true,
                    cardPassphraseValue = "Strong", ovPassphrase = true, hasOverrides = true, payfromSourceLabel = "Cold wallet", pillPayfrom = "Cold wallet"))) { r ->
                r.onNode(hasTestTag(Ids.CARD_ROW) and hasText("Passphrase")).performScrollTo(); Unit
            },
            Shot("compose-watch-only", Route.COMPOSE, base.copy(ui = base.ui.copy(watchOnly = true, directed = false))),
            Shot("compose-signing", Route.COMPOSE, typed.copy(compose = typed.compose.copy(composeSending = true), ui = typed.ui.copy(composeStage = "signing"))),
            Shot("compose-broadcasting", Route.COMPOSE, typed.copy(compose = typed.compose.copy(composeSending = true), ui = typed.ui.copy(composeStage = "broadcasting"))),
            // The notebook pays and can; the leftover was sent to an external wallet.
            Shot("compose-change-refused", Route.COMPOSE, typed.copy(
                ui = typed.ui.copy(changeChoice = "wallet:${typed.ui.fundingWallets.first().id}"), change = typed.change.copy(changeError = OWN_CHANGE),
            )),
            Shot("compose-insufficient-funds", Route.COMPOSE, typed.copy(ui = typed.ui.copy(spendEnough = false))),
            Shot("compose-mix-two-wallets", Route.COMPOSE, typed.copy(
                ui = typed.ui.copy(mixedLinkageHint = true, spendEnough = false),
                compose = typed.compose.copy(costSize = "", costFee = "", costLine = "Only one external wallet can pay for a note. Choose coins from only one of them.", coinsRefused = true),
            )),
            // The same without a line of the shell: a watch-only notebook with coins of an external wallet beside its own.
            Shot("compose-refused-watch-only", Route.COMPOSE, typed.copy(
                ui = typed.ui.copy(watchOnly = true, directed = false, mixedLinkageHint = true, spendEnough = false),
                compose = typed.compose.copy(costSize = "", costFee = "", costLine = "", coinsRefused = true),
            )),
            Shot("compose-gift-too-small", Route.COMPOSE, typed.copy(compose = typed.compose.copy(giftSats = "100", giftValid = false, giftError = "below dust (330 sats)"))),
            Shot("compose-too-large", Route.COMPOSE, typed.copy(compose = typed.compose.copy(costSize = "", costFee = "", costLine = "note is too large to broadcast"))),
            Shot("compose-send-failed", Route.COMPOSE, typed.copy(ui = typed.ui.copy(status = "Could not publish: Your node said “400: bad-txns-in-belowout”. Check your node in Settings, then try again."))),
            Shot("compose-discard-dialog", Route.COMPOSE, typed) { it.onNodeWithTag(Ids.NAV_BACK).settledClick(it); Unit },
            Shot("compose-oversize-dialog", Route.COMPOSE, fixture("modal-oversize")),
            viaOptions("sheet-visibility", "Visibility", "visibility"),
            viaOptions("sheet-fee", "Fee", "fee"),
            viaOptions("sheet-fee-bad-rate", "Fee", "fee", { it.copy(feeTier = 3, rateText = "0") }),
            viaOptions("sheet-gift", "Gift", "gift"),
            viaOptions("sheet-gift-error", "Gift", "gift", { it.copy(giftSats = "100", giftValid = false, giftError = "below dust (330 sats)") }),
            viaOptions("sheet-pay-from", "Pay from", "payfrom"),
            // Not from the options: "Fix the change" in the bar opens it.
            Shot("sheet-change", Route.COMPOSE, sheet("change")),
            // The external wallet pays, and the leftover was sent to the notebook.
            Shot("sheet-change-refused", Route.COMPOSE, externalShort.copy(
                ui = externalShort.ui.copy(payFrom = "wallet:${payer.id}"),
                compose = externalShort.compose.copy(sheetKind = "change"), change = externalShort.change.copy(changeError = EXTERNAL_CHANGE, changeDefaultChoice = "wallet:${payer.id}"),
            )) { r -> r.onNode(hasText(walletPays(payer.label)) and hasAnyAncestor(hasScrollAction())).performScrollTo(); Unit },
            viaOptions("sheet-passphrase-off", "Passphrase", "passphrase", { it.copy(pqPassphraseEnabled = false) }),
            viaOptions("sheet-passphrase", "Passphrase", "passphrase", { it.copy(pqPassphraseEnabled = true, pqPassphraseText = RedactedSecret("correct horse battery staple")) }),
            viaOptions("sheet-quantum", "Quantum protection", "quantum"),
            Shot("confirm", Route.CONFIRM, conf),
            Shot("confirm-details", Route.CONFIRM, conf) { it.onNodeWithText("Transaction details").settledClick(it); Unit },
            Shot("confirm-broadcasting", Route.CONFIRM, conf.copy(confirm = conf.confirm.copy(walletTxBusy = true))),
            Shot("confirm-broadcast-failed", Route.CONFIRM, conf.copy(ui = conf.ui.copy(status = "Could not publish: Your node said “400: bad-txns-in-belowout”. Check your node in Settings, then try again."))),
            Shot("pay-from", Route.PAY_FROM, pfCoins),
            Shot("pay-from-empty", Route.PAY_FROM, pfCoins.copy(ui = pfCoins.ui.copy(spendEnough = false, payfromSelectedLine = "0 sats"), payFrom = pfCoins.payFrom.copy(nbExpanded = true, spExpanded = false, nbPanelCoins = emptyList(), fundingNotebookBalance = "0 sats"))),
            Shot("pay-from-external-empty", Route.PAY_FROM, pf.copy(
                ui = pf.ui.copy(spendEnough = true, fundingWallets = pf.ui.fundingWallets.takeLast(1).map { it.copy(expanded = true, busy = false, coins = emptyList()) }),
                payFrom = pf.payFrom.copy(nbExpanded = false, spExpanded = false),
            )) { r -> r.onNodeWithText("Check this wallet again").performScrollTo(); Unit },
            // The external wallet pays with its two coins, and is shut: its row says so.
            Shot("pay-from-collapsed", Route.PAY_FROM, pf.copy(
                ui = pf.ui.copy(fundExternal = true, fundingReady = true, payFrom = "wallet:aa", mixedLinkageHint = false, spendEnough = true, payfromSelectedLine = "220,000 sats", changeChoice = "wallet:aa",
                    fundingWallets = pf.ui.fundingWallets.map { w -> if (w.id == "aa") w.copy(expanded = false, coins = listOf("200000", "20000").mapIndexed { i, sats -> pfCoins.payFrom.nbPanelCoins.first().copy(outpoint = "aa:$i", value = sats, selected = true) }) else w }),
                payFrom = pf.payFrom.copy(nbExpanded = false, spExpanded = false),
                change = pf.change.copy(changeDefaultChoice = "wallet:aa"),
            )) { r -> r.onNodeWithText("2 coins · ", substring = true, useUnmergedTree = true).performScrollTo().assertIsDisplayed(); Unit },
            Shot("pay-from-two-wallets", Route.PAY_FROM, pf.copy(
                ui = pf.ui.copy(fundExternal = false, mixedLinkageHint = true, spendEnough = false, payfromSelectedLine = "35,000 sats"),
                compose = pf.compose.copy(costSize = "", costFee = "", costLine = "Only one external wallet can pay for a note. Choose coins from only one of them.", coinsRefused = true),
            )),
            Shot("pay-from-refused-watch-only", Route.PAY_FROM, pf.copy(
                ui = pf.ui.copy(watchOnly = true, fundExternal = false, mixedLinkageHint = true, spendEnough = false, payfromSelectedLine = "35,000 sats"),
                compose = pf.compose.copy(costSize = "", costFee = "", costLine = "", coinsRefused = true),
            )),
            // Each shut source says how much is selected in it.
            Shot("pay-from-mix-short", Route.PAY_FROM, pf.copy(
                ui = pf.ui.copy(fundExternal = false, mixedLinkageHint = true, spendEnough = false, payfromSelectedLine = "65,000 sats",
                    fundingWallets = pf.ui.fundingWallets.map { w -> if (w.id == "bb") w.copy(coins = listOf(pfCoins.payFrom.nbPanelCoins.first().copy(value = "45000", selected = true))) else w }),
                payFrom = pf.payFrom.copy(nbPanelCoins = pfCoins.payFrom.nbPanelCoins, fundingNotebookBalance = pfCoins.payFrom.fundingNotebookBalance),
                compose = pf.compose.copy(costSize = "", costFee = "", costLine = "The chosen coins are 1,200 sats short for this note. Choose more coins in Pay from."),
            )),
            // The shell's sentence sends the user to Pay from; here it says "below".
            Shot("pay-from-coins-gone", Route.PAY_FROM, pf.copy(
                ui = pf.ui.copy(fundExternal = true, fundingReady = true, mixedLinkageHint = false, spendEnough = false, payfromSelectedLine = "0 sats"),
                compose = pf.compose.copy(costSize = "", costFee = "", costLine = "The coins you chose are gone. Choose coins in Pay from.", coinsRefused = false),
            )),
            Shot("pay-from-insufficient", Route.PAY_FROM, pf.copy(ui = pf.ui.copy(spendEnough = false))),
            // The notebook pays, and the leftover was sent to an external wallet.
            Shot("pay-from-change-refused", Route.PAY_FROM, pfCoins.copy(ui = pfCoins.ui.copy(spendEnough = true, fundExternal = false, payFrom = "notebook", mixedLinkageHint = false, changeChoice = "wallet:${pfCoins.ui.fundingWallets.first().id}"), change = pfCoins.change.copy(changeError = OWN_CHANGE))) { r ->
                r.onNodeWithText(NOTEBOOK_PAYS).performScrollTo(); Unit
            },
            // The external wallet pays, and the leftover was sent to the notebook.
            Shot("pay-from-change-refused-external", Route.PAY_FROM, pfCoins.copy(ui = pfCoins.ui.copy(spendEnough = true, fundExternal = true, fundingReady = true,
                payFrom = "wallet:${pfCoins.ui.fundingWallets.first().id}", mixedLinkageHint = false, watchOnly = false, changeChoice = "notebook"), change = pfCoins.change.copy(changeError = EXTERNAL_CHANGE, changeDefaultChoice = "wallet:${pfCoins.ui.fundingWallets.first().id}"))) { r ->
                r.onNodeWithText(walletPays(pfCoins.ui.fundingWallets.first().label)).performScrollTo(); Unit
            },
            Shot("change", Route.CHANGE, ch),
            Shot("change-custom-invalid", Route.CHANGE, ch.copy(ui = ch.ui.copy(changeChoice = "custom", changeAddress = "bcrt1pnotanaddress"), change = ch.change.copy(changeError = "not a valid regtest address"))),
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
            dedup.record(s.name, TestEnv.screenshot("w4-${s.name}-$name.png"))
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

    companion object { const val SHOT_COUNT = 66 }
}
