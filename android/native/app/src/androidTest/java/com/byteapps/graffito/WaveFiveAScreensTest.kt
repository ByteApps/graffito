package com.byteapps.graffito

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTextReplacement
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.screens.satsText
import com.byteapps.graffito.ui.screens.sweepCostIsProblem
import com.byteapps.graffito.ui.screens.sweepCostRows
import com.byteapps.graffito.ui.screens.sweepCostText
import com.byteapps.graffito.ui.screens.sweepDestination
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.CoinsAction
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SettingsAction
import uniffi.graffito_shell.SweepAction
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

/**
 * Wave 5, unit A: the Wallet tab (Coins) and the sweep / consolidate form, through the stateless
 * [GraffitoContent] on the shell's fixture views (`coins`, `coins-spending`, `sweep`, `sweep-ready`,
 * `consolidate-ready`) with a recording dispatch: what is shown, what each control sends, and what the
 * disabled states say. The activity actions (Speed up, Send again) on Transactions and on the note have their
 * own tests (WaveTwoScreensTest, WaveTwoPendingNoteTest); the real-mode test drives them against a node.
 * Every click is a [settledClick].
 */
class WaveFiveAScreensTest {
    @get:Rule val rule = createComposeRule()
    private val apps = mutableListOf<GraffitoApp>()
    private val sent = mutableListOf<Action>()
    private val inputs = mutableListOf<ViewInput>()
    private var views by mutableStateOf<ScreenViews?>(null)

    @After fun close() { apps.forEach { it.close() } }

    private fun fixture(name: String): ScreenViews = ScreenViews.of(GraffitoApp.newFixture(name).also { apps += it })

    private fun show(v: ScreenViews) {
        views = v
        rule.setContent { GraffitoTheme { GraffitoContent(views!!, sent::add, { inputs.add(it); 0L }) } }
    }

    private fun tap(tag: String) = rule.onNodeWithTag(tag).settledClick(rule)
    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun onText(t: String, substring: Boolean = false) = rule.onAllNodesWithText(t, substring = substring).fetchSemanticsNodes().size

    // ---- coins (the Wallet tab) ------------------------------------------------------------------

    @Test fun coinsListsEveryCoinWithItsStatusAndSource() {
        val v = fixture("coins")
        show(v)
        rule.onNodeWithTag(Ids.screen(Route.COINS)).assertIsDisplayed()
        rule.onNodeWithTag(Ids.COINS_SUMMARY).assertIsDisplayed()
        assertEquals(v.ui.coinsSummary, textOf(Ids.COINS_SUMMARY))
        for (i in v.ui.coins.indices) assertEquals("coin row $i", 1, count(Ids.coinsRow(i)))
        // Amounts read in sats with separators; the change-chain tag and an unconfirmed coin say it in words.
        assertTrue(onText("120,000 sats") >= 1)
        assertTrue(onText("Confirmed · Daily notes") >= 1)
        assertTrue(onText("Waiting for a block · Travel log") >= 1)
        assertTrue(onText("Confirmed · Change") >= 1)
        assertEquals("no spending-wallet segment while it is off", 0, count(Ids.SET_COINS_SEGMENT))
    }

    @Test fun combineCoinsIsThePinnedActionAndSendsTheWalletConsolidate() {
        show(fixture("coins"))
        rule.onNodeWithTag(Ids.CONSOLIDATE_WALLET_OPEN).assertIsDisplayed().assertIsEnabled()
        rule.onNodeWithText("Combine coins").assertIsDisplayed()
        tap(Ids.CONSOLIDATE_WALLET_OPEN)
        assertEquals(listOf<Action>(Action.Coins(CoinsAction.CONSOLIDATE_WALLET_OPEN)), sent)
    }

    @Test fun combineIsOffWithFewerThanTwoCoinsAndTheBarSaysWhy() {
        val v = fixture("coins")
        show(v.copy(ui = v.ui.copy(coins = v.ui.coins.take(1))))
        rule.onNodeWithTag(Ids.CONSOLIDATE_WALLET_OPEN).assertIsNotEnabled()
        rule.onNodeWithText("Combining needs at least 2 coins.").assertIsDisplayed()
    }

    @Test fun combineIsOffWhileTheWalletSyncs() {
        val v = fixture("coins")
        show(v.copy(ui = v.ui.copy(walletScanBusy = true)))
        rule.onNodeWithTag(Ids.CONSOLIDATE_WALLET_OPEN).assertIsNotEnabled()
        rule.onNodeWithText("Syncing your coins. Combine is available when it finishes.").assertIsDisplayed()
    }

    @Test fun theShellsRefusalShowsInTheBarNextToTheAction() {
        val v = fixture("coins")
        show(v.copy(ui = v.ui.copy(status = "Combining needs at least 2 coins in your notebooks. Refresh, or add funds first.")))
        rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed()
        rule.onNodeWithText("Refresh, or add funds first", substring = true).assertIsDisplayed()
    }

    @Test fun anEmptyWalletSaysHowToFundItAndOffersNoCombine() {
        val v = fixture("coins")
        show(v.copy(ui = v.ui.copy(coins = emptyList(), coinsSummary = "")))
        rule.onNodeWithText("No coins yet", substring = true).assertIsDisplayed()
        rule.onNodeWithTag(Ids.CONSOLIDATE_WALLET_OPEN).assertIsNotEnabled()
        assertEquals(0, count(Ids.coinsRow(0)))
    }

    @Test fun theWalletRowsOpenTransactionsExternalWalletsAndSendAllFundsOut() {
        show(fixture("coins"))
        tap(Ids.OPEN_ACTIVITY)
        assertEquals(listOf<Action>(Action.Ui(UiAction.OpenActivity)), sent)
        sent.clear()
        tap(Ids.OPEN_FUNDING)
        assertEquals(listOf<Action>(Action.Ui(UiAction.OpenFunding)), sent)
        assertEquals("the external wallets list comes back here", listOf<ViewInput>(ViewInput.FundingReturn(Route.COINS)), inputs)
        sent.clear()
        tap(Ids.SWEEP_OPEN)
        assertEquals(listOf<Action>(Action.Settings(SettingsAction.SweepOpen)), sent)
        rule.onNodeWithText("Send all funds out").assertIsDisplayed()
    }

    @Test fun refreshAsksForTheCoinsAndSaysSoWhileASyncRuns() {
        val v = fixture("coins")
        show(v)
        tap(Ids.REFRESH_COINS)
        assertEquals(listOf<Action>(Action.Ui(UiAction.RefreshCoins)), sent)
        sent.clear()
        views = v.copy(ui = v.ui.copy(netBusy = true))
        rule.waitForIdle()
        tap(Ids.REFRESH_COINS)
        assertEquals(listOf<Action>(Action.Ui(UiAction.SyncBusyToast)), sent)
    }

    @Test fun theSpendingWalletSegmentShowsItsCoinsAndItsOwnActions() {
        val v = fixture("coins-spending")
        show(v)
        assertEquals(2, count(Ids.SET_COINS_SEGMENT))
        assertEquals(v.ui.spendingBalanceLine, textOf(Ids.COINS_SUMMARY))
        for (i in v.coins.spendingCoinsList.indices) assertEquals(1, count(Ids.coinsRow(i)))
        assertTrue(onText("50,000 sats") >= 1)
        assertTrue(onText("Waiting for a block") >= 1)
        // The pinned action combines the spending coins; the notebook one is not offered here.
        rule.onNodeWithText("Combine spending coins").assertIsDisplayed()
        assertEquals(0, count(Ids.CONSOLIDATE_WALLET_OPEN))
        tap(Ids.SPENDING_CONSOLIDATE_OPEN)
        tap(Ids.SPENDING_SCAN_DEEP)
        assertEquals(listOf<Action>(Action.Coins(CoinsAction.SPENDING_CONSOLIDATE_OPEN), Action.Coins(CoinsAction.SPENDING_SCAN_DEEP)), sent)
        sent.clear()
        rule.onAllNodesWithTag(Ids.SET_COINS_SEGMENT)[0].settledClick(rule)
        rule.onAllNodesWithTag(Ids.SET_COINS_SEGMENT)[1].settledClick(rule)
        assertEquals(listOf<Action>(Action.Ui(UiAction.SetCoinsSegment("notebook")), Action.Ui(UiAction.SetCoinsSegment("spending"))), sent)
    }

    @Test fun combiningSpendingCoinsNeedsTwoOfThem() {
        val v = fixture("coins-spending")
        show(v.copy(coins = v.coins.copy(spendingCoinsList = v.coins.spendingCoinsList.take(1))))
        rule.onNodeWithTag(Ids.SPENDING_CONSOLIDATE_OPEN).assertIsNotEnabled()
        rule.onNodeWithText("Combining needs at least 2 coins.").assertIsDisplayed()
    }

    // ---- sweep and consolidate -------------------------------------------------------------------

    @Test fun sweepShowsWhereEverythingGoesTheFeeAndTheCost() {
        show(fixture("sweep-ready"))
        rule.onNodeWithTag(Ids.screen(Route.SWEEP)).assertIsDisplayed()
        rule.onNodeWithText("Send all funds out").assertIsDisplayed()
        rule.onNodeWithText("Every coin goes to").assertIsDisplayed()
        rule.onNodeWithText("Contact A").assertIsDisplayed()
        rule.onNodeWithText("Sends").assertIsDisplayed()
        rule.onNodeWithText("246,090 sats").assertIsDisplayed()
        rule.onNodeWithText("about 290 sats").assertIsDisplayed()
        rule.onNodeWithText("They receive").assertIsDisplayed()
        rule.onNodeWithText("245,800 sats").assertIsDisplayed()
        assertEquals("four fee choices", 4, count(Ids.SET_SWEEP_TIER))
        rule.onNodeWithTag(Ids.SWEEP_SEND).assertIsDisplayed().assertIsEnabled()
        rule.onNodeWithText("Review").assertIsDisplayed()
        assertEquals("no rate field until Custom", 0, count(Ids.SWEEP_RATE_FIELD))
        assertEquals("not watch-only: no fee-wallet switch", 0, count(Ids.TOGGLE_SWEEP_FUND_EXTERNAL))
    }

    @Test fun sweepFeeChoicesAndReviewSendTheirActions() {
        show(fixture("sweep-ready"))
        rule.onAllNodesWithTag(Ids.SET_SWEEP_TIER)[0].settledClick(rule)
        rule.onAllNodesWithTag(Ids.SET_SWEEP_TIER)[2].settledClick(rule)
        rule.onAllNodesWithTag(Ids.SET_SWEEP_TIER)[3].settledClick(rule)
        tap(Ids.SWEEP_SEND)
        assertEquals(
            listOf<Action>(
                Action.Sweep(SweepAction.SetSweepTier(0)), Action.Sweep(SweepAction.SetSweepTier(2)), Action.Sweep(SweepAction.SetSweepTier(3)),
                Action.Sweep(SweepAction.SweepSend),
            ),
            sent,
        )
    }

    @Test fun aCustomRateIsTypedInAFieldAndRecomputesTheCost() {
        val v = fixture("sweep-ready")
        show(v.copy(sweep = v.sweep.copy(sweepTier = 3)))
        rule.onNodeWithTag(Ids.SWEEP_RATE_FIELD).assertIsDisplayed()
        rule.onNodeWithTag(Ids.SWEEP_RATE_FIELD).performTextReplacement("5")
        rule.waitUntil(WAIT_MS) { inputs.any { it is ViewInput.SweepRateText && it.v1 == "5" } }
        rule.waitUntil(WAIT_MS) { sent.contains(Action.Sweep(SweepAction.SweepRateChanged)) }
    }

    @Test fun theCoinsAreHiddenUntilOpenedThenListedWithTheirStatus() {
        val v = fixture("sweep-ready")
        show(v)
        rule.onNodeWithText("4 coins").assertIsDisplayed()
        rule.onNodeWithText("246,090 sats in all", substring = true).assertIsDisplayed()
        assertEquals("closed", 0, onText("9,870 sats"))
        rule.onNodeWithText("4 coins").settledClick(rule)
        assertEquals(listOf<ViewInput>(ViewInput.SweepInputsExpanded(true)), inputs)
        // The shell holds the flag; the view the UI shows follows it.
        views = v.copy(sweep = v.sweep.copy(sweepInputsExpanded = true))
        rule.waitForIdle()
        assertTrue(onText("9,870 sats") >= 1)
        assertTrue(onText("Waiting for a block", substring = true) >= 1)
        assertTrue(onText("120,000 sats") >= 1)
        assertEquals("every coin has an explorer link", 4, count(Ids.ACT_EXPLORER))
        rule.onAllNodesWithTag(Ids.ACT_EXPLORER)[0].settledClick(rule)
        assertEquals(listOf<Action>(Action.Ui(UiAction.ActExplorer(v.sweep.sweepCoins[0].explorer))), sent)
    }

    @Test fun consolidateReadsAsCombiningInsideTheNotebook() {
        val v = fixture("consolidate-ready")
        show(v)
        rule.onNodeWithText("Combine coins").assertIsDisplayed()
        rule.onNodeWithText("Every coin ends up in").assertIsDisplayed()
        rule.onNodeWithText("Daily notes").assertIsDisplayed()
        rule.onNodeWithText("4 coins into 1").assertIsDisplayed()
        rule.onNodeWithText("about 536 sats").assertIsDisplayed()
        rule.onNodeWithText("You keep").assertIsDisplayed()
        rule.onNodeWithText("245,554 sats").assertIsDisplayed()
        tap(Ids.SWEEP_SEND)
        assertEquals(listOf<Action>(Action.Sweep(SweepAction.SweepSend)), sent)
    }

    @Test fun anAddressThatLinksYourNotebooksIsFlagged() {
        val v = fixture("sweep-ready")
        show(v.copy(sweep = v.sweep.copy(sweepDestNote = "Heads up: sweeping between your own notebooks publicly links their addresses on-chain.")))
        rule.onNodeWithText("Heads up: sweeping between your own notebooks", substring = true).assertIsDisplayed()
    }

    @Test fun reviewIsOffWhileSyncingAndTheBarSaysWhy() {
        val v = fixture("sweep-ready")
        show(v.copy(ui = v.ui.copy(walletScanBusy = true)))
        rule.onNodeWithTag(Ids.SWEEP_SEND).assertIsNotEnabled()
        rule.onNodeWithText("Syncing…").assertIsDisplayed()
        rule.onNodeWithText("Syncing your coins. This is available when it finishes.").assertIsDisplayed()
    }

    @Test fun theShellsMessageShowsInTheBarNextToReview() {
        val v = fixture("sweep-ready")
        show(v.copy(ui = v.ui.copy(status = "enter a fee rate")))
        rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed()
    }

    @Test fun aWatchOnlyWalletSignsElsewhereAndCanPayTheFeeFromAnotherWallet() {
        val v = fixture("sweep-ready")
        show(v.copy(ui = v.ui.copy(watchOnly = true)))
        rule.onNodeWithText("Sign on another device").assertIsDisplayed()
        rule.onNodeWithTag(Ids.TOGGLE_SWEEP_FUND_EXTERNAL).assertIsDisplayed()
        tap(Ids.TOGGLE_SWEEP_FUND_EXTERNAL)
        assertEquals(listOf<ViewInput>(ViewInput.SweepFundExternal(true)), inputs)
        assertEquals(listOf<Action>(Action.Sweep(SweepAction.ToggleSweepFundExternal(true))), sent)
    }

    @Test fun withTheFeeWalletOnButNotChosenTheBarSendsYouToChooseOne() {
        val v = fixture("sweep-ready")
        show(v.copy(ui = v.ui.copy(watchOnly = true, fundingReady = false), sweep = v.sweep.copy(sweepFundExternal = true)))
        rule.onNodeWithText("Choose a funding wallet first").assertIsDisplayed()
        tap(Ids.OPEN_FUNDING)
        assertEquals(listOf<ViewInput>(ViewInput.FundingReturn(Route.SWEEP)), inputs)
        assertEquals(listOf<Action>(Action.Ui(UiAction.OpenFunding)), sent)
        assertEquals("no review until a wallet is chosen", 0, count(Ids.SWEEP_SEND))
    }

    @Test fun locktimeIsADisclosureWithThreeChoices() {
        val v = fixture("sweep-ready")
        show(v)
        rule.onNodeWithText("Advanced: locktime").assertIsDisplayed()
        assertEquals("closed", 0, count(Ids.SET_SWEEP_LOCKTIME))
        rule.onNodeWithText("Advanced: locktime").settledClick(rule)
        assertEquals(listOf<ViewInput>(ViewInput.SweepLocktimeExpanded(true)), inputs)
        views = v.copy(sweep = v.sweep.copy(sweepLocktimeExpanded = true))
        rule.waitForIdle()
        assertEquals(3, count(Ids.SET_SWEEP_LOCKTIME))
        rule.onNodeWithText("Locktime 146209 (chain height)").assertIsDisplayed()
        rule.onAllNodesWithTag(Ids.SET_SWEEP_LOCKTIME)[1].settledClick(rule)
        assertEquals(listOf<Action>(Action.Sweep(SweepAction.SetSweepLocktime("zero", ""))), sent)
    }

    @Test fun backReturnsFromTheForm() {
        show(fixture("sweep-ready"))
        tap(Ids.NAV_BACK)
        assertEquals(listOf<Action>(Action.Ui(UiAction.NavBack)), sent)
    }

    // ---- the words the screens build from the shell's strings ------------------------------------

    @Test fun satsAndCostWordsAreGroupedAndPlain() {
        assertEquals("120,000 sats", satsText("120000"))
        assertEquals("120,000 sats", satsText("120,000"))
        assertEquals("9 sats", satsText("9"))
        assertEquals("Sweeps 246,090 sats · fee ~290 sats", sweepCostText("sweeps 246090 sats · fee ~290 sats"))
        assertEquals(
            listOf("Sends" to "246,090 sats", "Network fee" to "about 290 sats", "They receive" to "245,800 sats"),
            sweepCostRows("sweeps 246090 sats · fee ~290 sats · destination receives 245800"),
        )
        assertEquals(
            listOf("Combines" to "3 coins into 1", "Network fee" to "about 226 sats", "You keep" to "209,774 sats"),
            sweepCostRows("combines 3 coins → 1 · fee ~226 sats · keeps 209774"),
        )
        assertEquals(null, sweepCostRows("destination receives 5000 sats in full · fee ~300 sats from the funding wallet (100 sats change back)"))
        assertTrue(sweepCostIsProblem("nothing to sweep — no spendable coins"))
        assertTrue(sweepCostIsProblem("balance 100 sats can't cover the ~290 sat fee"))
        assertTrue(!sweepCostIsProblem("sweeps 246090 sats · fee ~290 sats"))
        assertEquals("Contact A" to "bcrt1pabc", sweepDestination("Everything to: Contact A · bcrt1pabc"))
        assertEquals("Daily notes" to "bcrt1pxs94…rqmeyu", sweepDestination("Consolidate within Daily notes · bcrt1pxs94…rqmeyu"))
        assertEquals("" to "bcrt1p90h6z3p36n9hrzy7580h5l429uwchyg8uc9sz4jwzhdtuhqdl5eqkcyx0f", sweepDestination("Everything to: bcrt1p90h6z3p36n9hrzy7580h5l429uwchyg8uc9sz4jwzhdtuhqdl5eqkcyx0f"))
    }

    private fun textOf(tag: String): String =
        rule.onNodeWithTag(tag).fetchSemanticsNode().config
            .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""
}
