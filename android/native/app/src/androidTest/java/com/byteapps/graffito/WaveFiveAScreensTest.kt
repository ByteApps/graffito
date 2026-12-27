package com.byteapps.graffito

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.SoftwareKeyboardController
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.WindowInsets
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.DeviceConfigurationOverride
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.ui.GraffitoContent
import androidx.core.view.WindowInsetsCompat
import androidx.core.graphics.Insets
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import com.byteapps.graffito.ui.screens.SweepScreen
import com.byteapps.graffito.ui.screens.satsText
import com.byteapps.graffito.ui.screens.sweepCostIsProblem
import com.byteapps.graffito.ui.screens.groupedAmounts
import com.byteapps.graffito.ui.screens.sweepCostRows
import com.byteapps.graffito.ui.screens.sweepCostText
import com.byteapps.graffito.ui.screens.sweepDestination
import com.byteapps.graffito.ui.screens.walletTotal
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

    // ---- transactions and dice -------------------------------------------------------------------

    @Test fun theEmptyTransactionsScreenRefreshes() {
        val v = fixture("activity")
        show(v.copy(ui = v.ui.copy(activity = emptyList(), netBusy = false, status = "")))
        rule.onNodeWithText("No transactions yet").assertIsDisplayed()
        tap(Ids.REFRESH_NOTEBOOKS)
        assertEquals(listOf<Action>(Action.Ui(UiAction.RefreshNotebooks)), sent)
    }

    @Test fun unevenDiceShowTheWarningAndNoGreenCheck() {
        val warning = "One number is coming up more than 30% of the time — if that's a real die, keep rolling."
        val v = fixture("dice").let { it.copy(ui = it.ui.copy(diceCount = it.dice.diceNeeded), dice = it.dice.copy(diceReady = true, diceWarning = "")) }
        show(v)
        // The check has no semantics of its own; it sits before the count and pushes it in from the margin.
        fun left(node: SemanticsNodeInteraction) = node.fetchSemanticsNode().boundsInRoot.left
        fun countLeft() = left(rule.onNodeWithTag(Ids.DICE_COUNT))
        val margin = left(rule.onNodeWithText("Roll a real die, then tap the number you rolled."))
        assertTrue("even rolls: the check is there", countLeft() > margin)
        val words = textOf(Ids.DICE_COUNT)
        assertEquals(0, onText(warning))
        views = v.copy(dice = v.dice.copy(diceWarning = warning))
        rule.waitForIdle()
        rule.onNodeWithText(warning).assertIsDisplayed()
        assertEquals("uneven rolls: no check before the count", margin, countLeft(), 0.5f)
        assertEquals("the count's words stay", words, textOf(Ids.DICE_COUNT))
        assertTrue("the warning has its icon", left(rule.onNodeWithText(warning)) > margin)
        // It warns and never blocks.
        rule.onNodeWithTag(Ids.DICE_CONTINUE).assertIsEnabled()
    }

    // ---- coins (the Wallet tab) ------------------------------------------------------------------

    @Test fun coinsListsEveryCoinWithItsStatusAndSource() {
        val v = fixture("coins")
        show(v)
        rule.onNodeWithTag(Ids.screen(Route.COINS)).assertIsDisplayed()
        rule.onNodeWithTag(Ids.COINS_SUMMARY).assertIsDisplayed()
        // The total alone is the headline; what holds it reads below.
        assertEquals("287,390 sats", textOf(Ids.COINS_SUMMARY))
        rule.onNodeWithText("5 coins across 3 notebooks").assertIsDisplayed()
        for (i in v.ui.coins.indices) assertEquals("coin row $i", 1, count(Ids.coinsRow(i)))
        // Amounts read in sats with separators; the change-chain tag and an unconfirmed coin say it in words.
        assertTrue(onText("120,000 sats") >= 1)
        assertTrue(onText("Confirmed · Daily notes") >= 1)
        assertTrue(onText("Waiting for a block · Travel log") >= 1)
        assertTrue(onText("Confirmed · Change") >= 1)
        assertEquals("no spending-wallet segment while it is off", 0, count(Ids.SET_COINS_SEGMENT))
    }

    @Test fun combineCoinsIsARowUnderTheBalanceAndSendsTheWalletConsolidate() {
        show(fixture("coins"))
        rule.onNodeWithTag(Ids.CONSOLIDATE_WALLET_OPEN).assertIsDisplayed().assertIsEnabled()
        rule.onNodeWithText("Combine coins").assertIsDisplayed()
        rule.onNodeWithText("Consolidate").assertIsDisplayed()
        rule.onNodeWithText("Sweep").assertIsDisplayed()
        // Not pinned: the balance leads, the row follows it, right above "Send all funds out".
        fun top(tag: String) = rule.onNodeWithTag(tag).fetchSemanticsNode().boundsInRoot.top
        assertTrue(top(Ids.COINS_SUMMARY) < top(Ids.CONSOLIDATE_WALLET_OPEN))
        assertTrue(top(Ids.CONSOLIDATE_WALLET_OPEN) < top(Ids.SWEEP_OPEN))
        assertEquals("no explanation of combining", 0, onText("Combining gathers", substring = true))
        tap(Ids.CONSOLIDATE_WALLET_OPEN)
        assertEquals(listOf<Action>(Action.Coins(CoinsAction.CONSOLIDATE_WALLET_OPEN)), sent)
    }

    @Test fun combineIsOffWithFewerThanTwoCoinsAndTheRowSaysWhy() {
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

    @Test fun anEmptyWalletThatIsSyncingSaysSoAndWhyCombineIsOff() {
        val v = fixture("coins")
        show(v.copy(ui = v.ui.copy(coins = emptyList(), coinsSummary = "No notebook coins yet — fund a notebook's address to add some.", walletScanBusy = true)))
        rule.onNodeWithText("Syncing your coins…").assertIsDisplayed()
        assertEquals("not known to have nothing to send", 0, onText("No coins found to send."))
        rule.onNodeWithText("Syncing your coins. Combine is available when it finishes.").assertIsDisplayed()
        assertEquals("not known to be empty yet", 0, onText("No coins", substring = true))
        assertEquals("not known to be empty yet", 0, onText("No notebook coins", substring = true))
        rule.onNodeWithTag(Ids.CONSOLIDATE_WALLET_OPEN).assertIsNotEnabled()
    }

    @Test fun theShellsSummaryReadsAsATotalAndWhatHoldsIt() {
        assertEquals("100,660 sats" to "3 coins across 2 notebooks", walletTotal("3 coins · 100,660 sats across 2 notebooks"))
        assertEquals("500 sats" to "1 coin across 1 notebook", walletTotal("1 coin · 500 sats across 1 notebook"))
        assertEquals("only change", "500 sats" to "1 coin", walletTotal("1 coin · 500 sats across 0 notebooks"))
        assertEquals("91,500 sats" to "3 coins", walletTotal("91,500 sats · 3 coins"))
        assertEquals(null, walletTotal("not scanned yet — tap refresh"))
        assertEquals(null, walletTotal("No notebook coins yet — fund a notebook's address to add some."))
    }

    @Test fun sendAllFundsOutIsOffOnlyWithNoCoinAndNoSpendingWallet() {
        val v = fixture("coins-spending")
        val none = v.copy(ui = v.ui.copy(coins = emptyList()), coins = v.coins.copy(spendingCoinsList = emptyList()))
        // Opening the form scans the spending wallet again, so an empty list may be out of date.
        show(none.copy(ui = none.ui.copy(coinsSegment = "notebook", spendingBalanceLine = "0 sats · 0 coins")))
        rule.onNodeWithTag(Ids.SWEEP_OPEN).assertIsEnabled()
        // Turned off, its cached coins are not sent.
        views = v.copy(ui = v.ui.copy(coins = emptyList(), coinsSegment = "notebook", spendingEnabled = false))
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.SWEEP_OPEN).assertIsNotEnabled()
        rule.onNodeWithText("No coins found to send.").assertIsDisplayed()
        // The spending wallet's coins are sent too, from either segment.
        for (segment in listOf("notebook", "spending")) {
            views = v.copy(ui = v.ui.copy(coins = emptyList(), coinsSegment = segment))
            rule.waitForIdle()
            rule.onNodeWithTag(Ids.SWEEP_OPEN).assertIsEnabled()
            assertEquals("the money is one segment away, not gone", 0, onText("No coins found"))
            if (segment == "notebook") {
                assertEquals("No coins in your notebooks", textOf(Ids.COINS_SUMMARY))
                rule.onNodeWithText("The spending wallet has coins: choose it below.").assertIsDisplayed()
            }
            views = v.copy(ui = v.ui.copy(coinsSegment = segment), coins = v.coins.copy(spendingCoinsList = emptyList()))
            rule.waitForIdle()
            rule.onNodeWithTag(Ids.SWEEP_OPEN).assertIsEnabled()
        }
        val coins = fixture("coins")
        views = coins.copy(ui = coins.ui.copy(watchOnly = true, spendingCapable = false))
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.SWEEP_OPEN).assertIsEnabled()
        assertEquals(0, onText("No coins found to send."))
    }

    @Test fun theShellsRefusalShowsAboveTheRows() {
        val v = fixture("coins")
        show(v.copy(ui = v.ui.copy(status = "Combining needs at least 2 coins in your notebooks. Refresh, or add funds first.")))
        rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed()
        rule.onNodeWithText("Refresh, or add funds first", substring = true).assertIsDisplayed()
    }

    @Test fun anEmptyWalletSaysHowToFundItAndOffersNoCombine() {
        val v = fixture("coins")
        show(v.copy(ui = v.ui.copy(coins = emptyList(), coinsSummary = "No notebook coins yet — fund a notebook's address to add some.")))
        rule.onNodeWithText("Refresh to check again, or fund a notebook from the Notes tab.").assertIsDisplayed()
        rule.onNodeWithTag(Ids.CONSOLIDATE_WALLET_OPEN).assertIsNotEnabled()
        assertEquals(0, count(Ids.coinsRow(0)))
        assertEquals("the reason is all an empty wallet says about combining", 1, onText("Combining", substring = true))
        val empty = rule.onNodeWithText("Refresh to check again, or fund a notebook from the Notes tab.").fetchSemanticsNode().boundsInRoot.top
        assertTrue("what to do comes before the rows", empty < rule.onNodeWithTag(Ids.OPEN_ACTIVITY).fetchSemanticsNode().boundsInRoot.top)
        assertEquals("No coins found", textOf(Ids.COINS_SUMMARY))
        assertEquals("a failed sync looks the same, so no zero balance", 0, onText("0 sats"))
        assertTrue("the answer leads", rule.onNodeWithTag(Ids.COINS_SUMMARY).fetchSemanticsNode().boundsInRoot.top < empty)
        rule.onNodeWithText("Combining needs at least 2 coins.").assertIsDisplayed()
        rule.onNodeWithTag(Ids.CONSOLIDATE_WALLET_OPEN).assertIsNotEnabled()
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
        assertEquals("91,500 sats", textOf(Ids.COINS_SUMMARY))
        rule.onNodeWithText("3 coins").assertIsDisplayed()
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
        // The chosen segment has a check, the other none.
        val room = listOf("Notebooks", "Spending wallet").map { rule.chipLeadingRoom(Ids.SET_COINS_SEGMENT, it) }
        assertTrue("the check is on the spending wallet: $room", room[1] > room[0] * 1.5f)
        rule.onAllNodesWithTag(Ids.SET_COINS_SEGMENT)[0].settledClick(rule)
        rule.onAllNodesWithTag(Ids.SET_COINS_SEGMENT)[1].settledClick(rule)
        assertEquals(listOf<Action>(Action.Ui(UiAction.SetCoinsSegment("notebook")), Action.Ui(UiAction.SetCoinsSegment("spending"))), sent)
    }

    private fun showAtTheLargestFont(v: ScreenViews) {
        views = v
        rule.setContent {
            CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, fontScale = 2f)) {
                GraffitoTheme { GraffitoContent(views!!, sent::add, { inputs.add(it); 0L }) }
            }
        }
        rule.waitForIdle()
    }

    @Test fun theWalletSegmentsKeepAGapWhenTheyWrap() {
        showAtTheLargestFont(fixture("coins-spending"))
        rule.assertWrappedChipsHaveAGap(Ids.SET_COINS_SEGMENT, listOf("Notebooks", "Spending wallet"))
    }

    @Test fun theChipsOfTheSweepFormKeepAGapWhenTheyWrap() {
        val v = fixture("sweep-ready")
        showAtTheLargestFont(v.copy(sweep = v.sweep.copy(sweepLocktimeExpanded = true)))
        rule.assertWrappedChipsHaveAGap(Ids.SET_SWEEP_TIER, listOf("Economy", "Normal", "Fast", "Custom"))
        rule.assertWrappedChipsHaveAGap(Ids.SET_SWEEP_LOCKTIME, listOf("Chain height", "Zero", "Custom"))
    }

    @Test fun combiningSpendingCoinsNeedsTwoOfThem() {
        val v = fixture("coins-spending")
        show(v.copy(coins = v.coins.copy(spendingCoinsList = v.coins.spendingCoinsList.take(1))))
        rule.onNodeWithTag(Ids.SPENDING_CONSOLIDATE_OPEN).assertIsNotEnabled()
        rule.onNodeWithText("Combining needs at least 2 coins.").assertIsDisplayed()
    }

    @Test fun oneCoinSaysItNeedsTwoEvenWhileFeeRatesLoad() {
        val v = fixture("coins")
        show(v.copy(ui = v.ui.copy(coins = v.ui.coins.take(1), feesPending = true, walletScanBusy = false, coinsSegment = "notebook")))
        rule.onNodeWithText("Combining needs at least 2 coins.").assertIsDisplayed()
        assertEquals("no promise that rates will turn Combine on", 0, onText("Fee rates are loading", substring = true))
        rule.onNodeWithTag(Ids.CONSOLIDATE_WALLET_OPEN).assertIsNotEnabled()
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
        // Before the scan lands the shell sees no coins: that is not known yet, so it is not said.
        views = v.copy(ui = v.ui.copy(walletScanBusy = true), sweep = v.sweep.copy(sweepCostLine = "nothing to sweep — no spendable coins"))
        rule.waitForIdle()
        assertEquals(0, onText("Nothing to sweep", substring = true))
        rule.onNodeWithTag(Ids.SWEEP_SEND).assertIsNotEnabled()
    }

    @Test fun reviewIsOffWhenTheShellSaysTheSendCannotWork() {
        val ready = fixture("sweep-ready")
        // Change coins are in the shell's total, so a problem line turns Review off with them too.
        val change = fixture("coins").ui.coins.first { it.notebook == "change" }
        val v = ready.copy(ui = ready.ui.copy(coins = listOf(change)))
        show(v)
        for (line in PROBLEM_LINES) {
            views = v.copy(sweep = v.sweep.copy(sweepCostLine = line))
            rule.waitForIdle()
            rule.onNodeWithTag(Ids.SWEEP_SEND).assertIsNotEnabled()
            rule.onNodeWithText(sweepCostText(line)).assertIsDisplayed()
        }
        for (line in WORKING_LINES) {
            views = v.copy(sweep = v.sweep.copy(sweepCostLine = line))
            rule.waitForIdle()
            rule.onNodeWithTag(Ids.SWEEP_SEND).assertIsEnabled()
        }
        // Choosing an external wallet stays possible whatever the cost line says.
        views = v.copy(ui = v.ui.copy(watchOnly = true, fundingReady = false), sweep = v.sweep.copy(sweepFundExternal = true, sweepCostLine = PROBLEM_LINES[0]))
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.OPEN_FUNDING).assertIsEnabled()
        // The line is still the one for paying from this wallet, so its advice would be wrong.
        views = views!!.copy(sweep = views!!.sweep.copy(sweepCostLine = PROBLEM_LINES[2]))
        rule.waitForIdle()
        assertEquals(0, onText("can't cover", substring = true))
    }

    @Test fun theDestinationAddressIsShownWholeInGroupsOfFour() {
        val v = fixture("sweep-ready")
        show(v)
        rule.onNodeWithText(v.ui.sweepDest.chunked(4).joinToString(" ")).assertIsDisplayed()
    }

    @Test fun openingTheFormClearsFocusAndHidesTheKeyboard() {
        TestEnv.touchMode() // outside it a cleared focus goes back to the first field
        val v = fixture("sweep-ready")
        var hides = 0
        var focused = false
        var open by mutableStateOf(false)
        val keyboard = object : SoftwareKeyboardController {
            override fun show() {}
            override fun hide() { hides++ }
        }
        val requester = FocusRequester()
        rule.setContent {
            GraffitoTheme {
                CompositionLocalProvider(LocalSoftwareKeyboardController provides keyboard) {
                    Column {
                        BasicTextField("", {}, Modifier.focusRequester(requester).onFocusChanged { focused = it.isFocused })
                        if (open) SweepScreen(v.ui, v.sweep, sent::add, { 0L }, onBack = {})
                    }
                }
            }
        }
        rule.runOnIdle { requester.requestFocus() }
        rule.runOnIdle { assertTrue(focused); hides = 0; open = true }
        rule.runOnIdle {
            assertTrue("the keyboard is hidden", hides > 0)
            assertTrue("nothing keeps focus", !focused)
        }
    }

    /** A rotation restores the form; it must not clear focus and hide the keyboard a second time. */
    @Test fun aRestoredFormLeavesTheKeyboardAlone() {
        val v = fixture("sweep-ready")
        var hides = 0
        val keyboard = object : SoftwareKeyboardController {
            override fun show() {}
            override fun hide() { hides++ }
        }
        val restoration = StateRestorationTester(rule)
        restoration.setContent {
            GraffitoTheme {
                CompositionLocalProvider(LocalSoftwareKeyboardController provides keyboard) {
                    SweepScreen(v.ui, v.sweep, sent::add, { 0L }, onBack = {})
                }
            }
        }
        rule.runOnIdle { assertTrue("hidden on arrival", hides > 0); hides = 0 }
        restoration.emulateSavedInstanceStateRestore()
        rule.runOnIdle { assertEquals("not hidden again", 0, hides) }
    }

    /** A fake keyboard inset: the problem and Review ride above it, and the body does not take it off a second time. */
    @Test fun theProblemAndReviewStayAboveTheKeyboard() {
        val ready = fixture("sweep-ready")
        val line = PROBLEM_LINES[1]
        val v = ready.copy(sweep = ready.sweep.copy(sweepTier = 3, sweepCostLine = line))
        var keyboardPx = 0
        rule.setContent {
            keyboardPx = with(LocalDensity.current) { 300.dp.roundToPx() }
            val insets = WindowInsetsCompat.Builder()
                .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, keyboardPx))
                .build()
            DeviceConfigurationOverride(DeviceConfigurationOverride.WindowInsets(insets)) {
                GraffitoTheme { SweepScreen(v.ui, v.sweep, sent::add, { 0L }, onBack = {}) }
            }
        }
        val keyboardTop = rule.onNodeWithTag(Ids.screen(Route.SWEEP)).fetchSemanticsNode().boundsInWindow.bottom - keyboardPx
        fun bottom(node: SemanticsNodeInteraction) = node.assertIsDisplayed().fetchSemanticsNode().boundsInWindow.bottom
        assertTrue("Review is above the keyboard", bottom(rule.onNodeWithTag(Ids.SWEEP_SEND)) <= keyboardTop + 1f)
        assertTrue("the problem is above the keyboard", bottom(rule.onNodeWithText(sweepCostText(line))) <= keyboardTop + 1f)
        rule.onNodeWithTag(Ids.SWEEP_RATE_FIELD).assertIsDisplayed()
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
        rule.onNodeWithText("Choose an external wallet first").assertIsDisplayed()
        tap(Ids.OPEN_FUNDING)
        assertEquals(listOf<ViewInput>(ViewInput.FundingReturn(Route.SWEEP)), inputs)
        assertEquals(listOf<Action>(Action.Ui(UiAction.OpenFunding)), sent)
        assertEquals("no review until a wallet is chosen", 0, count(Ids.SWEEP_SEND))
    }

    @Test fun locktimeIsADisclosureWithThreeChoices() {
        val v = fixture("sweep-ready")
        show(v)
        rule.onNodeWithText("Advanced: locktime").performScrollTo().assertIsDisplayed()
        assertEquals("closed", 0, count(Ids.SET_SWEEP_LOCKTIME))
        rule.onNodeWithText("Advanced: locktime").settledClick(rule)
        assertEquals(listOf<ViewInput>(ViewInput.SweepLocktimeExpanded(true)), inputs)
        views = v.copy(sweep = v.sweep.copy(sweepLocktimeExpanded = true))
        rule.waitForIdle()
        assertEquals(3, count(Ids.SET_SWEEP_LOCKTIME))
        rule.onNodeWithText("Locktime 146209 (chain height)").performScrollTo().assertIsDisplayed()
        val room = listOf("Chain height", "Zero", "Custom").map { rule.chipLeadingRoom(Ids.SET_SWEEP_LOCKTIME, it) }
        assertTrue("the check is on the chain height: $room", room[0] > maxOf(room[1], room[2]) * 1.5f)
        rule.onAllNodesWithTag(Ids.SET_SWEEP_LOCKTIME)[1].performScrollTo().settledClick(rule)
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
        assertEquals("taproot · bcrt1p23456…6789 · 2 coins · 220,000 sats", groupedAmounts("taproot · bcrt1p23456…6789 · 2 coins · 220000 sats"))
        assertEquals(
            listOf("Sends" to "246,090 sats", "Network fee" to "about 290 sats", "They receive" to "245,800 sats"),
            sweepCostRows("sweeps 246090 sats · fee ~290 sats · destination receives 245800"),
        )
        assertEquals(
            listOf("Combines" to "3 coins into 1", "Network fee" to "about 226 sats", "You keep" to "209,774 sats"),
            sweepCostRows("combines 3 coins → 1 · fee ~226 sats · keeps 209774"),
        )
        assertEquals(
            listOf("Network fee, paid by the external wallet" to "about 300 sats", "Change to the external wallet" to "100 sats", "They receive" to "5,000 sats"),
            sweepCostRows("destination receives 5000 sats in full · fee ~300 sats from the external wallet (100 sats change back)"),
        )
        assertEquals(
            "no change output, no change row", listOf("Network fee, paid by the external wallet", "They receive"),
            sweepCostRows("destination receives 5000 sats in full · fee ~300 sats from the external wallet (0 sats change back)")!!.map { it.first },
        )
        assertEquals(
            "combining pays the user", "You keep" to "5,000 sats",
            sweepCostRows("destination receives 5000 sats in full · fee ~300 sats from the external wallet (100 sats change back)", combine = true)!!.last(),
        )
        assertEquals("Balance 200 sats can't cover the fee of about 290 sats. Add funds or choose a lower fee.", sweepCostText(PROBLEM_LINES[2]))
        assertEquals("Nothing to sweep — no spendable coins. Add funds, or refresh the Wallet tab.", sweepCostText(PROBLEM_LINES[0]))
        assertEquals("External wallet holds 100 sats — fee needs about 300 sats. Choose a lower fee or another external wallet.", sweepCostText(PROBLEM_LINES[3]))
        assertEquals(
            "Balance 1,200 sats leaves less than 546 sats after the fee of about 1,000 sats. Add funds or choose a lower fee.",
            sweepCostText("balance 1200 sats leaves less than 546 sats after the ~1000 sat fee"),
        )
        val renamed = "external wallet holds 100 sats — fee needs ~300"
        assertTrue(renamed, sweepCostIsProblem(renamed))
        assertEquals("External wallet holds 100 sats — fee needs about 300 sats. Choose a lower fee or another external wallet.", sweepCostText(renamed))
        assertEquals(
            listOf("Network fee, paid by the external wallet", "Change to the external wallet", "They receive"),
            sweepCostRows("destination receives 5000 sats in full · fee ~300 sats from the external wallet (100 sats change back)")!!.map { it.first },
        )
        for (line in PROBLEM_LINES) assertTrue(line, sweepCostIsProblem(line))
        for (line in WORKING_LINES) assertTrue(line, !sweepCostIsProblem(line))
        assertEquals("Contact A" to "bcrt1pabc", sweepDestination("Everything to: Contact A · bcrt1pabc"))
        assertEquals("Daily notes" to "bcrt1pxs94…rqmeyu", sweepDestination("Consolidate within Daily notes · bcrt1pxs94…rqmeyu"))
        assertEquals("" to "bcrt1p90h6z3p36n9hrzy7580h5l429uwchyg8uc9sz4jwzhdtuhqdl5eqkcyx0f", sweepDestination("Everything to: bcrt1p90h6z3p36n9hrzy7580h5l429uwchyg8uc9sz4jwzhdtuhqdl5eqkcyx0f"))
    }

    private companion object {
        /** Every line `update_sweep_screen` (graffito-shell `screens/sweep.rs`) can send, by whether Review can work. */
        val PROBLEM_LINES = listOf(
            "nothing to sweep — no spendable coins",
            "enter a fee rate",
            "balance 200 sats can't cover the ~290 sat fee",
            "external wallet holds 100 sats — fee needs ~300",
            "balance 1200 sats leaves less than 546 sats after the ~1000 sat fee",
        )
        val WORKING_LINES = listOf(
            "sweeps 246090 sats · fee ~290 sats · destination receives 245800",
            "combines 3 coins → 1 · fee ~226 sats · keeps 209774",
            "destination receives 5000 sats in full · fee ~300 sats from the external wallet (100 sats change back)",
            // Only while no external wallet is ready, where the button chooses one instead.
            "sweeps 5000 sats in full — pick an external wallet for the fee",
        )
    }

    private fun textOf(tag: String): String =
        rule.onNodeWithTag(tag).fetchSemanticsNode().config
            .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""
}
