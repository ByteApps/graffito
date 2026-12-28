package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isHeading
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ChangeAction
import uniffi.graffito_shell.ContactsAction
import uniffi.graffito_shell.HomeAction
import uniffi.graffito_shell.Route

/**
 * Pay from, with Change as its last section, on the REAL shell (no node needed): both ways in from the note being
 * written, and that every way out ends in that note with its text. Every step is the app's own row or button. The key
 * is a public BIP-39 test vector and is deleted afterwards ([RealEnv]).
 */
class PayFromRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private var dataDir: java.io.File? = null

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath)).also { s -> s.onActivity { model = it.model } }  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
        rule.waitUntil(WAIT_MS) { model.ready.value && model.app.route() == Route.ONBOARDING }
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.claimKey("PayFromRealModeTest", RealEnv.PAY_FROM_MNEMONIC))
        rule.waitUntil(WAIT_MS) { rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.notebookRow(0))
        waitRoute(Route.HOME)
        rule.waitUntil(WAIT_MS) { model.app.ui().address.isNotEmpty() }
        model.dispatch(Action.Home(HomeAction.ComposeOpen))
        waitRoute(Route.CONTACTS)
        model.dispatch(Action.Contacts(ContactsAction.PickContact("self")))
        waitRoute(Route.COMPOSE)
        rule.onNodeWithTag(Ids.COMPOSE_TEXT).performTextInput(DRAFT)
        rule.waitUntil(WAIT_MS) { model.app.compose().composeText == DRAFT }
    }

    @After fun stop() {
        scenario?.close()
        RealEnv.endRun()
        dataDir?.let { RealEnv.deleteTree(it) }
    }

    /** On [r], and nothing else is drawn (the screen before it has faded out). */
    private fun waitRoute(r: Route) {
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == r && rule.onAllNodesWithTag(Ids.screen(r)).fetchSemanticsNodes().size == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) {
        val n = rule.onNodeWithTag(tag)
        try { n.performScrollTo() } catch (e: AssertionError) { }
        n.settledClick(rule)
    }

    private fun openPayFromSheet() {
        tap(Ids.CARD_TOGGLE)
        val row = hasTestTag(Ids.CARD_ROW) and hasText("Pay from")
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(row).fetchSemanticsNodes().size == 1 }
        rule.onNode(row).performScrollTo().settledClick(rule)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.OPEN_FUNDING_SCREEN).fetchSemanticsNodes().size == 1 }
    }

    private fun openAtTheCoins() { openPayFromSheet(); tap(Ids.OPEN_FUNDING_SCREEN); waitRoute(Route.PAY_FROM) }

    private fun openAtChange() {
        openPayFromSheet()
        rule.onNodeWithText("Change where the leftover goes…").settledClick(rule)
        waitRoute(Route.PAY_FROM)
    }

    private fun changeHeading() = rule.onNode(hasText("Change") and isHeading())
    private fun pick(title: String) = rule.onNode(hasTestTag(Ids.CHANGE_PICK) and hasText(title, substring = true)).performScrollTo().settledClick(rule)

    private fun theNoteIsAsItWas() {
        waitRoute(Route.COMPOSE)
        assertEquals(DRAFT, model.app.compose().composeText)
        rule.onNodeWithTag(Ids.COMPOSE_TEXT).performScrollTo().assertIsDisplayed()
        rule.onNode(hasTestTag(Ids.COMPOSE_TEXT) and hasText(DRAFT)).assertExists()
        assertEquals("no sheet is left open", 0, rule.onAllNodesWithTag(Ids.CARD_ROW).fetchSemanticsNodes().size + rule.onAllNodesWithTag(Ids.SHEET_DONE).fetchSemanticsNodes().size)
    }

    @Test fun bothWaysInEndInTheNote() {
        openAtTheCoins()
        rule.onAllNodesWithTag(Ids.PAYFROM_EXPAND)[0].assertIsDisplayed()
        tap(Ids.NAV_BACK)
        theNoteIsAsItWas()

        openAtChange()
        changeHeading().assertIsDisplayed()
        tap(Ids.NAV_BACK)
        theNoteIsAsItWas()

        // A place picked stays here, as a coin does; Back is the way to the note.
        openAtChange()
        pick("Custom address…")
        rule.waitUntil(WAIT_MS) { model.app.ui().changeChoice == "custom" }
        pick("Back to your notebook")
        rule.waitUntil(WAIT_MS) { model.app.ui().changeChoice == "notebook" }
        waitRoute(Route.PAY_FROM)
        rule.onNode(hasTestTag(Ids.CHANGE_PICK) and hasText("Back to your notebook", substring = true)).assertIsSelected()
        tap(Ids.NAV_BACK)
        theNoteIsAsItWas()
    }

    /** The shell answers "Add funds" on its Pay from route only, so the way in by Change has to be on that one. */
    @Test fun addFundsWorksHoweverPayFromWasOpened() {
        openAtChange()
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.COMPOSE_ADD_FUNDS).fetchSemanticsNodes().isNotEmpty() }
        rule.onAllNodesWithTag(Ids.COMPOSE_ADD_FUNDS)[0].performScrollTo().settledClick(rule)
        rule.waitUntil(WAIT_MS) { model.app.ui().qrZoomOpen }
        TestEnv.shell("input keyevent 4")
        TestEnv.touchMode()
        rule.waitUntil(WAIT_MS) { !model.app.ui().qrZoomOpen }
        waitRoute(Route.PAY_FROM)
        tap(Ids.NAV_BACK)
        theNoteIsAsItWas()
    }

    @Test fun aVisitToTheExternalWalletsKeepsTheChoices() {
        openAtChange()
        pick("Custom address…")
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.CHANGE_ADDRESS_FIELD).fetchSemanticsNodes().size == 1 }
        rule.onNodeWithTag(Ids.CHANGE_ADDRESS_FIELD).performScrollTo().performTextReplacement(BAD_ADDRESS)
        rule.waitUntil(WAIT_MS) { model.app.change().changeError.isNotEmpty() }
        val error = model.app.change().changeError
        val open = model.app.payFrom().nbExpanded
        rule.onAllNodesWithTag(Ids.PAYFROM_EXPAND)[0].performScrollTo().settledClick(rule)
        rule.waitUntil(WAIT_MS) { model.app.payFrom().nbExpanded != open }

        tap(Ids.OPEN_FUNDING)
        waitRoute(Route.FUNDING_WALLETS)
        tap(Ids.NAV_BACK)
        waitRoute(Route.PAY_FROM)
        assertEquals("custom", model.app.ui().changeChoice)
        assertEquals(BAD_ADDRESS, model.app.ui().changeAddress)
        assertEquals(error, model.app.change().changeError)
        assertEquals("the section is as it was left", !open, model.app.payFrom().nbExpanded)
        rule.onNode(hasTestTag(Ids.CHANGE_ADDRESS_FIELD) and hasText(BAD_ADDRESS)).performScrollTo().assertIsDisplayed()
        assertEquals(1, shown(NOT_AN_ADDRESS))

        tap(Ids.NAV_BACK)
        theNoteIsAsItWas()
    }

    /** The notebook pays, so its change cannot go to an external wallet: the reason is under the list, naming the payer, and in the bar in the shell's words, once each, until it is put right. */
    @Test fun aPlaceThePayerCannotUseSaysWhyUntilItIsPutRight() {
        openAtChange()
        tap(Ids.OPEN_FUNDING)
        waitRoute(Route.FUNDING_WALLETS)
        tap(Ids.FUNDING_ADD)
        waitRoute(Route.FUNDING_WALLET)
        rule.onNodeWithTag(Ids.FUNDING_DESCRIPTOR_FIELD).performTextInput(DESCRIPTOR)
        waitForTheWallet("not taken as a wallet") { model.app.fundingWalletScreen().fundingValid }
        // The model knows before the button on screen does.
        waitForTheWallet("Save stays off") { rule.onNodeWithTag(Ids.FUNDING_SAVE).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled).not() }
        tap(Ids.FUNDING_SAVE)
        // Regtest has no node of its own, so the shell saves the wallet, says that it cannot scan it, and stays here. It
        // draws the list again only when that is opened, which Back does.
        waitForTheWallet("Save was not answered") { !model.app.fundingWalletScreen().fundingBusy && model.app.ui().status.isNotEmpty() }
        tap(Ids.NAV_BACK)
        waitRoute(Route.FUNDING_WALLETS)
        waitForTheWallet("not in the list") { model.app.ui().fundingWallets.size == 1 }
        val wallet = model.app.ui().fundingWallets.single()
        while (model.app.route() != Route.PAY_FROM) {
            val from = model.app.route()
            tap(Ids.NAV_BACK)
            rule.waitUntil(WAIT_MS) { model.app.route() != from }
            waitRoute(model.app.route())
        }

        // The notebook pays, so the wallet is no place to pick. A pick can be older than the payer (chosen while the
        // wallet paid); there are no coins here to change the payer with, so the shell is given that pick.
        fun toTheWallet() = rule.onAllNodes(hasTestTag(Ids.CHANGE_PICK) and hasText("Back to ${wallet.label}", substring = true)).fetchSemanticsNodes().size
        changeHeading().performScrollTo().assertIsDisplayed()
        assertEquals("not offered", 0, toTheWallet())
        model.dispatch(Action.Change(ChangeAction.ChangePick("wallet:${wallet.id}")))
        rule.waitUntil(WAIT_MS) { model.app.ui().changeChoice == "wallet:${wallet.id}" && model.app.change().changeError.isNotEmpty() }
        val why = model.app.change().changeError
        rule.waitUntil(WAIT_MS) { shown(NOTEBOOK_PAYS) == 1 }
        assertEquals("picked, so it is there with its reason", 1, toTheWallet())
        rule.onNodeWithText(NOTEBOOK_PAYS, substring = true).performScrollTo().assertIsDisplayed()
        assertEquals("said once", 0, shown(why))
        assertEquals("no address was typed", 0, shown(PASTE_AGAIN))

        tap(Ids.NAV_BACK)
        waitRoute(Route.COMPOSE)
        rule.waitUntil(WAIT_MS) { shown(why) == 1 }
        rule.onNodeWithText("Fix the change").settledClick(rule)
        rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(Ids.CHANGE_PICK).fetchSemanticsNodes().isNotEmpty() }
        pick("Back to your notebook")
        rule.waitUntil(WAIT_MS) { model.app.ui().changeChoice == "notebook" && model.app.change().changeError.isEmpty() }
        rule.waitUntil(WAIT_MS) { shown(why) + shown(NOTEBOOK_PAYS) == 0 }
        rule.waitUntil(WAIT_MS) { toTheWallet() == 0 }
    }

    /** Waits for [done] while a wallet is added; on a timeout says [what] and where the app is. */
    private fun waitForTheWallet(what: String, done: () -> Boolean) {
        try {
            rule.waitUntil(WAIT_MS, done)
        } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
            val v = model.app.fundingWalletScreen()
            val ui = model.app.ui()
            throw AssertionError("$what: on ${model.app.route()}, status '${ui.status}', busy ${v.fundingBusy}, valid ${v.fundingValid}, '${v.fundingFeedback}', " +
                "${v.fundingDescriptor.length} of ${DESCRIPTOR.length} characters, ${ui.fundingWallets.size} wallets", e)
        }
    }

    private fun shown(text: String) = rule.onAllNodesWithText(text, substring = true).fetchSemanticsNodes().size

    private companion object {
        /** Of a public test vector, as in the shell's fixtures. */
        const val DESCRIPTOR = "tr([73c5da0a/86h/1h/0h]tpubDDfvzhdVV4unsoKt5aE6dcsNsfeWbTgmLZPi8LQDYU2xixrYemMfWJ3BaVneH3u7DBQePdTwhpybaKRU95pi6PMUtLPBJLVQRpzEnjfjZzX/<0;1>/*)"
        const val DRAFT = "a draft that has to stay"
        const val BAD_ADDRESS = "bcrt1pnotanaddress"
    }
}
