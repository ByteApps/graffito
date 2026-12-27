package com.byteapps.graffito

import androidx.compose.ui.test.assertHeightIsAtLeast
import androidx.compose.ui.test.assertIsNotDisplayed
import androidx.compose.ui.test.isHeading
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.SoftwareKeyboardController
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.StateRestorationTester
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performSemanticsAction
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.ui.screens.CHANGE_ADDRESS_EMPTY
import com.byteapps.graffito.ui.screens.COINS_REFUSED
import com.byteapps.graffito.ui.screens.EXTERNAL_CHANGE
import com.byteapps.graffito.ui.screens.OWN_CHANGE
import com.byteapps.graffito.ui.screens.OWN_QUANTUM_KEY_INTRO
import com.byteapps.graffito.ui.screens.PINNED_STATUS_MORE
import com.byteapps.graffito.ui.screens.WATCH_CHANGE
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.AccountPickerAction
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.ChangeAction
import uniffi.graffito_shell.ComposeAction
import uniffi.graffito_shell.ConfirmAction
import uniffi.graffito_shell.ModalsAction
import uniffi.graffito_shell.PayFromAction
import uniffi.graffito_shell.QuantumKeyState
import uniffi.graffito_shell.QuantumMessageKind
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.SettingsAction
import uniffi.graffito_shell.SpendCoin
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.ViewInput

private const val GOOD_ADDRESS = "bcrt1p2caqg0ht8m7dykfrx2lnrcc85kxs09m3vgur9fl6emljxktnu7es6hrewe"

/**
 * Wave 4 screens (compose and its per-note sheets, confirm, pay from, change) through the stateless
 * [GraffitoContent] on the shell's fixture views, with a recording dispatch: what is shown, what each control
 * sends, and what the bad states say. Every click is a [settledClick].
 */
class WaveFourScreensTest {
    @get:Rule val rule = createComposeRule()
    private val apps = mutableListOf<GraffitoApp>()
    private val sent = mutableListOf<Action>()
    private val inputs = mutableListOf<ViewInput>()
    private var views by mutableStateOf<ScreenViews?>(null)

    @After fun close() { apps.forEach { it.close() } }

    private fun fixture(name: String): ScreenViews {
        val a = GraffitoApp.newFixture(name).also { apps += it }
        return ScreenViews.of(a)
    }

    /** The compose fixture is a worst case paying from an external wallet; this is the ordinary notebook note. */
    private fun notebookCompose(): ScreenViews {
        val v = fixture("compose")
        return v.copy(ui = v.ui.copy(fundExternal = false, payFrom = "notebook", spendEnough = true, mixedLinkageHint = false, watchOnly = false, status = ""),
            compose = v.compose.copy(giftValid = true, giftError = "", composeSending = false, sheetKind = "", cardOpen = false))
    }

    private fun show(v: ScreenViews) {
        views = v
        rule.setContent { GraffitoTheme { GraffitoContent(views!!, sent::add, { inputs.add(it); 0L }) } }
    }

    private fun tap(tag: String) = rule.onNodeWithTag(tag).settledClick(rule)
    private fun count(tag: String) = rule.onAllNodesWithTag(tag).fetchSemanticsNodes().size
    private fun onText(t: String) = rule.onAllNodesWithText(t).fetchSemanticsNodes().size

    /** Taps the first node with exactly [text] that is on screen (the bottom bar and the page can both offer the same action). */
    private fun tapDisplayed(text: String) {
        val nodes = rule.onAllNodesWithText(text)
        for (i in 0 until nodes.fetchSemanticsNodes().size) {
            val shown = try { nodes[i].assertIsDisplayed(); true } catch (e: AssertionError) { false }
            if (shown) { nodes[i].settledClick(rule); return }
        }
        throw AssertionError("no displayed node with the text \"$text\"")
    }

    // ---- compose ---------------------------------------------------------------------------------

    @Test fun composeShowsToNoteCostOptionsAndReview() {
        val v = notebookCompose()
        show(v)
        rule.onNodeWithTag(Ids.COMPOSE_RECIPIENT).assertIsDisplayed()
        rule.onNodeWithTag(Ids.COMPOSE_TEXT).assertIsDisplayed()
        // One Options row, no pills and no gear: the settings are read in words and changed in the sheet.
        rule.onNodeWithTag(Ids.CARD_TOGGLE).assertIsDisplayed()
        rule.onNodeWithText("Options").assertIsDisplayed()
        assertEquals("no pills in the page", 0, count(Ids.CARD_ROW))
        assertTrue("the summary reads the settings in words", rule.onAllNodesWithText("Private", substring = true).fetchSemanticsNodes().isNotEmpty())
        rule.onNodeWithText("Costs about", substring = true).assertIsDisplayed()
        rule.onNodeWithTag(Ids.COMPOSE_SEND).assertIsDisplayed().assertIsEnabled()
        rule.onNodeWithText("Review").assertIsDisplayed()
    }

    @Test fun reviewSendsTheActionForTheWayOfPaying() {
        show(notebookCompose())
        tap(Ids.COMPOSE_SEND)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.ComposeSend)), sent)
    }

    @Test fun spendingWalletReviewSendsSpendingCompose() {
        val v = notebookCompose()
        show(v.copy(ui = v.ui.copy(payFrom = "spending")))
        tap(Ids.COMPOSE_SEND_SPENDING)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.SpendingComposeSend)), sent)
    }

    @Test fun anExternalWalletOnlyReviewsOnceItsFundingIsReady() {
        val v = fixture("compose")
        show(v.copy(ui = v.ui.copy(fundExternal = true, fundingReady = false), compose = v.compose.copy(composeSending = false)))
        rule.onNodeWithText("Choose an external wallet first").assertIsDisplayed()
        tap(Ids.OPEN_FUNDING)
        assertEquals(listOf<Action>(Action.Ui(UiAction.OpenFunding)), sent)
    }

    @Test fun reviewIsDisabledWhileSigningAndSaysSo() {
        val v = notebookCompose()
        show(v.copy(compose = v.compose.copy(composeSending = true), ui = v.ui.copy(composeStage = "signing")))
        rule.onNodeWithTag(Ids.COMPOSE_SEND).assertIsNotEnabled()
        rule.onNodeWithText("Signing…").assertIsDisplayed()
    }

    /** A private note with a passphrase, paid by [payer] (the shell's own values for each way of paying). */
    private fun layeredNote(payer: String): ScreenViews {
        val v = notebookCompose()
        return v.copy(
            ui = v.ui.copy(payFrom = payer, fundExternal = payer.startsWith("wallet:"), fundingReady = true),
            compose = v.compose.copy(composePrivate = true, pqPassphraseEnabled = true, pillQuantumTappable = true, cardOpen = true),
        )
    }

    private fun optionRow(title: String) = rule.onNode(hasTestTag(Ids.CARD_ROW) and hasText(title))
    private fun optionRows(title: String) = rule.onAllNodes(hasTestTag(Ids.CARD_ROW) and hasText(title)).fetchSemanticsNodes().size

    /** The row is there, opens its sheet, and the sheet's switch turns the passphrase off. */
    private fun thePassphraseSwitchesOff(payer: String) {
        val v = layeredNote(payer)
        show(v)
        rule.waitUntil(WAIT_MS) { optionRows("Passphrase") == 1 }
        assertTrue("the summary names it", rule.onAllNodesWithText(" · Passphrase", substring = true).fetchSemanticsNodes().isNotEmpty())
        optionRow("Quantum protection").performScrollTo().assertIsDisplayed()
        optionRow("Passphrase").performScrollTo().assertIsDisplayed().settledClick(rule)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.CardRow("passphrase"))), sent)
        views = v.copy(compose = v.compose.copy(cardOpen = false, sheetKind = "passphrase"))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_PASSPHRASE_ENABLED) == 1 }
        tap(Ids.SET_PASSPHRASE_ENABLED)
        assertEquals(Action.Compose(ComposeAction.SetPassphraseEnabled(false)), sent.last())
    }

    @Test fun thePassphraseSwitchesOffWhenTheSpendingWalletPays() = thePassphraseSwitchesOff("spending")

    @Test fun thePassphraseSwitchesOffWhenAnExternalWalletPays() = thePassphraseSwitchesOff("wallet:aa")

    @Test fun aPublicOrWatchOnlyNoteHasNoPassphraseRow() {
        val v = layeredNote("notebook")
        show(v)
        rule.waitUntil(WAIT_MS) { optionRows("Passphrase") == 1 }
        for (none in listOf(v.copy(compose = v.compose.copy(composePrivate = false)), v.copy(ui = v.ui.copy(watchOnly = true)))) {
            views = none
            rule.waitForIdle()
            assertEquals(1, optionRows("Fee"))
            assertEquals(0, optionRows("Passphrase"))
        }
    }

    @Test fun anExternalWalletThatCannotPaySaysWhyInTheBar() {
        val short = "The chosen coins are 1,200 sats short for this note. Choose more coins in Pay from."
        val n = notebookCompose()
        val v = n.copy(
            ui = n.ui.copy(payFrom = "wallet:aa", fundExternal = true, fundingReady = true, spendEnough = false),
            compose = n.compose.copy(composeText = "Hello", costSize = "", costFee = "", costLine = short),
            change = n.change.copy(changeError = ""),
        )
        show(v)
        rule.onNodeWithTag(Ids.FUND_BUILD).assertIsNotEnabled()
        // Once, and in the bar: a second copy in the page would make this fail.
        rule.onNodeWithText(short).assertIsDisplayed()
        rule.onNodeWithText("Choose coins").settledClick(rule)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.OpenFundingScreen)), sent)
        // No coin chosen: the shell has no line.
        views = v.copy(compose = v.compose.copy(costLine = ""))
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.FUND_BUILD).assertIsNotEnabled()
        rule.onNodeWithText("Choose coins to pay for this note.").assertIsDisplayed()
        // A change address that cannot be used.
        views = v.copy(ui = v.ui.copy(changeAddress = "bcrt1pnotanaddress"), compose = v.compose.copy(costLine = ""), change = v.change.copy(changeError = "Not a valid regtest address."))
        rule.waitForIdle()
        rule.onNodeWithText(NOT_AN_ADDRESS).assertIsDisplayed()
        rule.onNodeWithText("Fix the change").settledClick(rule)
        assertEquals(Action.Compose(ComposeAction.CardRow("change")), sent.last())
        // The shell's status comes first in the bar; the line is then in the page.
        views = v.copy(ui = v.ui.copy(status = "Refused."))
        rule.waitForIdle()
        rule.onNodeWithText("Refused.").assertIsDisplayed()
        rule.onNodeWithText(short).performScrollTo().assertIsDisplayed()
        // Enough: no reason, and the button is on.
        views = v.copy(ui = v.ui.copy(spendEnough = true), compose = v.compose.copy(costLine = ""))
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.FUND_BUILD).assertIsEnabled()
        assertEquals(0, onText("Choose coins to pay for this note."))
    }

    /** An external wallet pays, coins are chosen, Review is off, and the shell has no line about it. */
    private fun externalStopped(): ScreenViews {
        val v = notebookCompose()
        return v.copy(
            ui = v.ui.copy(payFrom = "wallet:aa", fundExternal = true, fundingReady = true, spendEnough = false, changeAddress = ""),
            compose = v.compose.copy(composeText = "Hello", costSize = "", costFee = "", costLine = "", shortfallSats = ""),
            change = v.change.copy(changeError = ""),
        )
    }

    @Test fun aRefusedPlaceForTheChangeIsNotAProblemOfTheCoins() {
        val v = externalStopped()
        // No coin is chosen, and the place picked for the change is refused too. No address was typed.
        show(v.copy(change = v.change.copy(changeError = EXTERNAL_CHANGE)))
        rule.onNodeWithTag(Ids.FUND_BUILD).assertIsNotEnabled()
        rule.onNodeWithText(EXTERNAL_CHANGE).assertIsDisplayed()
        assertEquals(0, containing("can't pay together"))
        assertEquals(0, containing(PASTE_AGAIN))
        rule.onNodeWithText("Fix the change").settledClick(rule)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.CardRow("change"))), sent)
    }

    /** Each kind of payer, its Review button, and what the shell says of a place it cannot send the change to. */
    private class Payer(val name: String, val button: String, val refusal: String, val note: (ScreenViews) -> ScreenViews)

    private val payers = listOf(
        Payer("the notebook", Ids.COMPOSE_SEND, OWN_CHANGE) { it },
        Payer("the spending wallet", Ids.COMPOSE_SEND_SPENDING, OWN_CHANGE) { it.copy(ui = it.ui.copy(payFrom = "spending")) },
        Payer("a mix", Ids.COMPOSE_SEND_MIXED, OWN_CHANGE) { it.copy(ui = it.ui.copy(mixedLinkageHint = true)) },
        Payer("an external wallet", Ids.FUND_BUILD, EXTERNAL_CHANGE) { it.copy(ui = it.ui.copy(payFrom = "wallet:aa", fundExternal = true, fundingReady = true)) },
        Payer("a watch-only notebook", Ids.COMPOSE_SEND, WATCH_CHANGE) { it.copy(ui = it.ui.copy(watchOnly = true, directed = false), compose = it.compose.copy(composePrivate = false)) },
    )

    /** A note that [p] can pay for. */
    private fun paidBy(p: Payer): ScreenViews {
        val v = notebookCompose()
        return p.note(v.copy(compose = v.compose.copy(composeText = "Hello"), change = v.change.copy(changeError = "")))
    }

    private fun ScreenViews.says(changeError: String, status: String = "") = copy(ui = ui.copy(status = status), change = change.copy(changeError = changeError))

    private fun set(v: ScreenViews) {
        if (views == null) show(v) else views = v
        rule.waitForIdle()
    }

    /** The bar has [text] once, on screen, with "Fix the change", which opens the Change sheet. */
    private fun barOffersTheFix(what: String, text: String) {
        assertEquals("$what: once", 1, containing(text))
        rule.onNodeWithText(text).assertIsDisplayed()
        assertEquals("$what: one way out", 1, onText("Fix the change"))
        sent.clear()
        rule.onNodeWithText("Fix the change").assertIsDisplayed().assertHeightIsAtLeast(48.dp).settledClick(rule)
        assertEquals(what, listOf<Action>(Action.Compose(ComposeAction.CardRow("change"))), sent)
    }

    @Test fun whoeverPaysTheBarSaysThatTheChangeIsRefusedBeforeAndAfterSign() {
        for (p in payers) {
            val v = paidBy(p)
            set(v)
            assertEquals("${p.name}: nothing to fix", 0, onText("Fix the change"))
            rule.onNodeWithTag(p.button).assertIsEnabled()
            set(v.says(p.refusal))
            barOffersTheFix("${p.name}, before the tap", p.refusal)
            // Sign is still there to be tapped: the shell refuses, in the same words.
            rule.onNodeWithTag(p.button).assertIsEnabled()
            set(v.says(p.refusal, status = p.refusal))
            barOffersTheFix("${p.name}, after the tap", p.refusal)
            rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed()
        }
    }

    @Test fun whoeverPaysTheBarSaysThatTheChangeAddressIsWrongOrMissing() {
        for (p in payers) {
            val v = paidBy(p).let { it.copy(ui = it.ui.copy(changeChoice = "custom", changeAddress = "bcrt1pnotanaddress")) }
            val invalid = "Not a valid regtest address."
            set(v.says(invalid))
            barOffersTheFix("${p.name}, before the tap", NOT_AN_ADDRESS)
            val atSign = "change address isn't a valid regtest address"
            set(v.says(invalid, status = atSign))
            barOffersTheFix("${p.name}, after the tap", NOT_AN_ADDRESS)
            assertEquals("${p.name}: as the status", NOT_AN_ADDRESS, rule.onNodeWithTag(Ids.STATUS).fetchSemanticsNode().config[SemanticsProperties.Text].single().text)
            assertEquals("${p.name}: the address is spoken of once", 0, containing(invalid) + containing(atSign))
            // Nothing typed is no error until Sign.
            val empty = v.copy(ui = v.ui.copy(changeAddress = ""))
            set(empty.says(""))
            assertEquals(p.name, 0, onText("Fix the change"))
            set(empty.says("", status = CHANGE_ADDRESS_EMPTY))
            barOffersTheFix("${p.name}, nothing typed", CHANGE_ADDRESS_EMPTY)
        }
    }

    @Test fun aRefusedChangeGoesBeforeAShortageAndAShortageKeepsItsWords() {
        for (p in payers) {
            val v = paidBy(p).let { it.copy(ui = it.ui.copy(spendEnough = false), compose = it.compose.copy(costSize = "", costFee = "", costLine = "", shortfallSats = "1,234")) }
            val short = "Not enough funds for this note. Needs about 1,234 more sats."
            set(v.says(p.refusal))
            barOffersTheFix(p.name, p.refusal)
            assertEquals(p.name, 0, onText(short))
            rule.onNodeWithTag(p.button).assertIsNotEnabled()
            set(v.says(""))
            rule.onNodeWithText(short).assertIsDisplayed()
            assertEquals(p.name, 0, onText("Fix the change"))
        }
        // The shell's line about the coins is not lost: it is in the page while the bar speaks of the change.
        val line = "The chosen coins are 1,200 sats short for this note. Choose more coins in Pay from."
        val v = externalStopped().let { it.copy(compose = it.compose.copy(costLine = line)) }
        set(v.says(EXTERNAL_CHANGE))
        barOffersTheFix("with a line about the coins", EXTERNAL_CHANGE)
        rule.onNodeWithText(line).performScrollTo().assertIsDisplayed()
    }

    /** Sign refused [refused], which is on screen as [words]; then [solved], and the shell still has the old status. */
    private fun isSolved(what: String, p: Payer, refused: ScreenViews, solved: ScreenViews, words: String = refused.ui.status) {
        set(refused)
        barOffersTheFix(what, words)
        set(solved.copy(ui = solved.ui.copy(status = refused.ui.status)))
        assertEquals("$what: the old line is gone", 0, containing(refused.ui.status) + containing(words))
        assertEquals("$what: and its status", 0, count(Ids.STATUS))
        assertEquals("$what: nothing to fix", 0, onText("Fix the change"))
        rule.onNodeWithTag(p.button).assertIsEnabled()
        // What the bar says without a status is there again.
        set(solved.copy(ui = solved.ui.copy(status = refused.ui.status, spendEnough = false),
            compose = solved.compose.copy(costSize = "", costFee = "", costLine = "", shortfallSats = "1,234")))
        rule.onNodeWithText("Not enough funds for this note. Needs about 1,234 more sats.").assertIsDisplayed()
    }

    private fun ScreenViews.changeTo(choice: String, address: String = "") = copy(ui = ui.copy(changeChoice = choice, changeAddress = address))

    @Test fun aChangePutRightByAnAddressTakesItsRefusalAway() {
        for (p in payers) {
            val v = paidBy(p)
            val typed = v.changeTo("custom", GOOD_ADDRESS)
            for (nothing in listOf("", " ", "bitcoin:")) isSolved("${p.name}, \"$nothing\"", p, v.changeTo("custom", nothing).says("", status = CHANGE_ADDRESS_EMPTY), typed)
            isSolved("${p.name}, wrong", p, v.changeTo("custom", "bcrt1pnotanaddress").says("Not a valid regtest address.", status = "change address isn't a valid regtest address"), typed, NOT_AN_ADDRESS)
            if (p.refusal != WATCH_CHANGE) isSolved("${p.name}, place", p, v.changeTo("wallet:bb").says(p.refusal, status = p.refusal), typed)
        }
    }

    @Test fun aChangePutRightByPickingTheNotebookTakesItsRefusalAway() {
        for (p in payers.filter { it.refusal != EXTERNAL_CHANGE }) {
            val v = paidBy(p)
            val notebook = v.changeTo("notebook")
            isSolved("${p.name}, nothing typed", p, v.changeTo("custom").says("", status = CHANGE_ADDRESS_EMPTY), notebook)
            isSolved("${p.name}, refused", p, v.changeTo("custom", GOOD_ADDRESS).says(p.refusal, status = p.refusal), notebook)
        }
    }

    @Test fun anotherRefusalOfTheChangeReplacesTheOldOne() {
        val v = paidBy(payers.first())
        set(v.changeTo("wallet:bb").says(OWN_CHANGE, status = CHANGE_ADDRESS_EMPTY))
        barOffersTheFix("the place now picked", OWN_CHANGE)
        assertEquals(0, containing(CHANGE_ADDRESS_EMPTY))
    }

    @Test fun aStatusAboutSomethingElseStaysWhateverTheChangeIs() {
        val v = paidBy(payers.first())
        for (status in listOf("Refused.", "Could not publish: your node refused the change.", "no Bitcoin node — set one in Settings")) {
            for (change in listOf(v.changeTo("notebook"), v.changeTo("custom"), v.changeTo("custom", GOOD_ADDRESS))) {
                set(change.says("", status = status))
                rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed()
                rule.onNodeWithText(status).assertIsDisplayed()
            }
        }
    }

    /** The shell has one status for all screens: an old refusal does not follow the user to Pay from. */
    @Test fun payFromDoesNotShowARefusalOfTheChangeThatWasSolved() {
        val v = fixture("pay-from").changeTo("notebook")
        set(v.says("", status = "Refused."))
        assertEquals(1, count(Ids.STATUS))
        set(v.says("", status = CHANGE_ADDRESS_EMPTY))
        assertEquals(0, count(Ids.STATUS))
        assertEquals(0, containing(CHANGE_ADDRESS_EMPTY))
    }

    /** Sign refused the change and the user went to Pay from: the Change section says why, so the status does not. */
    @Test fun payFromSaysARefusalOfTheChangeOnce() {
        val v = fixture("pay-from").let { it.copy(ui = it.ui.copy(payFrom = "notebook", fundExternal = false, mixedLinkageHint = false, watchOnly = false)) }
        set(v.changeTo("wallet:bb").says(OWN_CHANGE, status = OWN_CHANGE))
        assertEquals(0, count(Ids.STATUS))
        assertEquals(1, containing(NOTEBOOK_PAYS))
        set(v.changeTo("custom", "bcrt1pnotanaddress").says("Not a valid regtest address.", status = "change address isn't a valid regtest address"))
        assertEquals(0, count(Ids.STATUS))
        assertEquals(1, containing(NOT_AN_ADDRESS))
        // Nothing typed: Change has no reason of its own, so the status stays.
        set(v.changeTo("custom").says("", status = CHANGE_ADDRESS_EMPTY))
        assertEquals(1, count(Ids.STATUS))
        assertEquals(1, containing(CHANGE_ADDRESS_EMPTY))
        // Something else went wrong too: both are said.
        set(v.changeTo("wallet:bb").says(OWN_CHANGE, status = "Refused."))
        assertEquals(1, onText("Refused."))
        assertEquals(1, containing(NOTEBOOK_PAYS))
    }

    @Test fun aStatusAboutSomethingElseDoesNotHideThatTheChangeIsRefused() {
        val v = paidBy(payers.first())
        set(v.says(OWN_CHANGE, status = "Refused."))
        rule.onNodeWithText("Refused.").assertIsDisplayed()
        barOffersTheFix("beside another status", OWN_CHANGE)
        set(v.says("", status = "Refused."))
        assertEquals("the change is fine", 0, onText("Fix the change"))
    }

    @Test fun tooFewCoinsWithAnExternalWalletNamesTheShortfall() {
        val v = externalStopped()
        show(v.copy(compose = v.compose.copy(shortfallSats = "1,234")))
        rule.onNodeWithTag(Ids.FUND_BUILD).assertIsNotEnabled()
        rule.onNodeWithText("Not enough funds for this note. Needs about 1,234 more sats.").assertIsDisplayed()
        assertEquals(0, onText("Choose coins to pay for this note."))
        tapDisplayed("Choose coins")
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.OpenFundingScreen)), sent)
        // No coin chosen: nothing is missing yet, the user is asked to choose.
        views = v
        rule.waitForIdle()
        rule.onNodeWithText("Choose coins to pay for this note.").assertIsDisplayed()
    }

    @Test fun insufficientFundsSaysWhatHappenedAndWhatToDo() {
        val v = notebookCompose()
        show(v.copy(ui = v.ui.copy(spendEnough = false)))
        rule.onNodeWithTag(Ids.COMPOSE_SEND).assertIsNotEnabled()
        // The bottom bar carries the reason and the way out, once: there is no second card in the page.
        rule.onNodeWithText("Not enough funds for this note.").assertIsDisplayed()
        assertEquals("the reason is not repeated in the page", 0, onText("Not enough funds for this note"))
        tapDisplayed("Choose coins")
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.CardRow("payfrom"))), sent)
    }

    @Test fun aMixThatCannotPaySaysTheShellsLineInTheBar() {
        // `copy::ONE_EXTERNAL_WALLET`: the shell's cost line for such a mix.
        val line = "Only one external wallet can pay for a note. Choose coins from only one of them."
        val n = notebookCompose()
        val v = n.copy(
            ui = n.ui.copy(mixedLinkageHint = true, spendEnough = false),
            compose = n.compose.copy(composeText = "Hello", costSize = "", costFee = "", costLine = line, coinsRefused = true),
        )
        show(v)
        rule.onNodeWithTag(Ids.COMPOSE_SEND_MIXED).assertIsNotEnabled()
        // Once, and in the bar.
        rule.onNodeWithText(line).assertIsDisplayed()
        assertEquals(0, onText("Not enough funds for this note."))
        assertEquals("nothing is spent, so nothing gets linked", 0, onText("This note spends coins from more than one wallet"))
        rule.onNodeWithText("Choose coins").settledClick(rule)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.OpenFundingScreen)), sent)
        // Too few coins and no line from the shell: the generic reason.
        views = v.copy(compose = v.compose.copy(costLine = "", coinsRefused = false))
        rule.waitForIdle()
        rule.onNodeWithText("Not enough funds for this note.").assertIsDisplayed()
    }

    /** A watch-only notebook whose chosen coins are refused; the shell's cost line [line] is not about that. */
    private fun watchOnlyRefused(v: ScreenViews, line: String, external: Boolean = false) = v.copy(
        ui = v.ui.copy(watchOnly = true, fundExternal = external, fundingReady = external, mixedLinkageHint = true, spendEnough = false, status = ""),
        compose = v.compose.copy(composeText = "Hello", costSize = "", costFee = "", costLine = line, coinsRefused = true),
    )

    @Test fun refusedCoinsWithoutALineOfTheShellSayWhyInTheBar() {
        val v = notebookCompose()
        // Lines about something else: no coin of the active external wallet, and chosen coins that are gone.
        val none = "no coins selected"
        val gone = "The coins you chose are gone. Choose coins in Pay from."
        for (state in listOf(watchOnlyRefused(v, ""), watchOnlyRefused(v, none, external = true), watchOnlyRefused(v, gone, external = true))) {
            if (views == null) show(state) else views = state
            rule.waitForIdle()
            rule.onNodeWithText(COINS_REFUSED).assertIsDisplayed()
            rule.onNodeWithTag(Ids.COMPOSE_SEND_MIXED).assertIsNotEnabled()
            assertEquals(0, containing("Not enough funds"))
            assertEquals("not said in the page either", 0, onText(none) + onText(gone))
            assertEquals("more funds do not help", 0, count(Ids.COMPOSE_ADD_FUNDS))
            assertEquals("nothing is spent, so nothing gets linked", 0, onText("This note spends coins from more than one wallet"))
        }
        tapDisplayed("Choose coins")
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.OpenFundingScreen)), sent)
    }

    @Test fun aMixThatIsTooSmallSaysSoAndStillWarnsOfTheLink() {
        val short = "The chosen coins are 1,200 sats short for this note. Choose more coins in Pay from."
        val n = notebookCompose()
        show(n.copy(ui = n.ui.copy(mixedLinkageHint = true, spendEnough = false), compose = n.compose.copy(composeText = "Hello", costSize = "", costFee = "", costLine = short)))
        rule.onNodeWithText(short).assertIsDisplayed()
        rule.onNodeWithTag(Ids.COMPOSE_SEND_MIXED).assertIsNotEnabled()
        rule.onNodeWithText("This note spends coins from more than one wallet").performScrollTo().assertIsDisplayed()
    }

    @Test fun theLongestStatusIsWholeInThePinnedBarAtTheLargestFont() {
        // `copy::NODE_FEE_TOO_LOW_SAVED`, the longest fixed sentence the shell puts on the status line.
        val longest = "Your node turned this note down because the fee is too low. The note is saved. If it has Speed up, use that to raise the fee. If not, write it again with a higher fee."
        val v = fixture("settings")
        views = v.copy(ui = v.ui.copy(status = longest))
        rule.setContent {
            val d = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(d.density, fontScale = 2f)) {
                GraffitoTheme { GraffitoContent(views!!, sent::add, { 0L }) }
            }
        }
        val status = rule.onNodeWithTag(Ids.STATUS).assertIsDisplayed().fetchSemanticsNode()
        assertEquals("the whole message is in view", status.size.height.toFloat(), status.boundsInWindow.height, 1f)
        assertEquals("nothing more below", 0, count(PINNED_STATUS_MORE))
        // A message of any length (a node's own words) scrolls, and says so.
        views = v.copy(ui = v.ui.copy(status = List(6) { longest }.joinToString(" ")))
        rule.waitUntil(WAIT_MS) { count(PINNED_STATUS_MORE) == 1 }
        rule.onNodeWithTag(PINNED_STATUS_MORE).assertIsDisplayed()
    }

    @Test fun aLongImportNoticeLeavesTheImportButtonInView() {
        val v = fixture("import-key-valid")
        val long = List(8) { "Not saved: this phone still has its old key. Try again to replace it." }.joinToString(" ")
        views = v.copy(importKey = v.importKey.copy(importNotice = long))
        rule.setContent {
            val d = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(d.density, fontScale = 2f)) {
                GraffitoTheme { GraffitoContent(views!!, sent::add, { 0L }) }
            }
        }
        rule.onNodeWithTag(Ids.IMPORT_CONFIRM).assertIsDisplayed()
        rule.onNodeWithTag(PINNED_STATUS_MORE).assertIsDisplayed()
        val button = rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode()
        assertEquals("the whole button is in view", button.size.height.toFloat(), button.boundsInWindow.height, 1f)
    }

    @Test fun oneTapOnAnAccountRowIsTheWholeChoice() {
        val v = fixture("account-picker-switch")
        val combine = v.copy(accountPicker = v.accountPicker.copy(accountPickMode = "wconsol"))
        show(v)
        for ((title, state) in listOf("Choose account" to v, "Combine coins into" to combine)) {
            views = state
            rule.waitForIdle()
            rule.onNodeWithText(title).assertIsDisplayed()
            assertEquals("the old title is gone", 0, onText("Consolidate to"))
            sent.clear()
            tap(Ids.accountRow(2))
            assertEquals(title, listOf<Action>(Action.AccountPicker(AccountPickerAction.PickAccount(2))), sent)
            // The fixture stays on the picker: nothing on it asks for a second tap.
            val more = listOf("OK", "Done", "Confirm", "Continue", "Choose", "Select").filter { onText(it) > 0 }
            assertEquals("no confirm button", emptyList<String>(), more)
            // The picker lets one pick run until the shell publishes something.
            views = state.copy(changes = state.changes + (uniffi.graffito_ffi.ViewSection.ACCOUNT_PICKER to (state.changes[uniffi.graffito_ffi.ViewSection.ACCOUNT_PICKER] ?: 0L) + 1L))
            rule.waitForIdle()
        }
    }

    @Test fun theChosenCoinStrategyHasACheck() {
        val v = fixture("pay-from-coins")
        show(v.copy(payFrom = v.payFrom.copy(nbExpanded = true)))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_COIN_STRATEGY) >= 2 }
        val room = listOf("Fewest coins", "Smallest coins first").map { rule.chipLeadingRoom(Ids.SET_COIN_STRATEGY, it) }
        assertEquals("one of the two has the check: $room", 1, room.count { it > room.min() * 1.5f })
    }

    @Test fun theCoinStrategyChipsAreTallEnoughToTapAndKeepAGapWhenTheyWrap() {
        val v = fixture("pay-from-coins")
        views = v.copy(payFrom = v.payFrom.copy(nbExpanded = true))
        rule.setContent {
            val d = LocalDensity.current
            CompositionLocalProvider(LocalDensity provides Density(d.density, fontScale = 2f)) {
                GraffitoTheme { GraffitoContent(views!!, sent::add, { 0L }) }
            }
        }
        rule.waitUntil(WAIT_MS) { count(Ids.SET_COIN_STRATEGY) >= 2 }
        val labels = listOf("Fewest coins", "Smallest coins first")
        // Material draws a chip lower than 48 dp and reserves 48 dp for the tap; nothing in the screen asks for it. The
        // node's own size is the drawn chip, so this measures the room: one chip's 48 dp and the 8 dp gap.
        val tops = labels.map { rule.onAllNodes(hasTestTag(Ids.SET_COIN_STRATEGY) and hasText(it))[0].fetchSemanticsNode().boundsInRoot.top }
        val pitch = with(rule.density) { (tops[1] - tops[0]).toDp() }
        assertTrue("wrapped chips are $pitch apart, 48 dp to tap and 8 dp between", pitch >= 55.5.dp)
        rule.assertWrappedChipsHaveAGap(Ids.SET_COIN_STRATEGY, labels)
    }

    @Test fun aGiftBelowDustIsExplainedAndBlocksReview() {
        val v = notebookCompose()
        show(v.copy(compose = v.compose.copy(giftValid = false, giftError = "below dust (330 sats)")))
        rule.onNodeWithText("The gift is too small.").assertIsDisplayed()
        assertEquals("the reason is not repeated in the page", 0, onText("The gift is too small"))
        rule.onNodeWithTag(Ids.COMPOSE_SEND).assertIsNotEnabled()
        tapDisplayed("Fix the gift")
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.CardRow("gift"))), sent)
    }

    @Test fun anEmptyNoteCannotBeReviewedAndTheBarSaysWhy() {
        val v = notebookCompose()
        show(v.copy(compose = v.compose.copy(composeText = "")))
        rule.onNodeWithText("Write a note first.").assertIsDisplayed()
        rule.onNodeWithTag(Ids.COMPOSE_SEND).assertIsNotEnabled()
    }

    @Test fun anOversizeNoteSaysSoInTheBarAndKeepsReviewOff() {
        val v = notebookCompose()
        show(v.copy(
            ui = v.ui.copy(spendEnough = false),
            compose = v.compose.copy(costSize = "", costFee = "", costLine = "3 chunk(s) · ~900 vB — too large to broadcast", composeText = "x"),
        ))
        rule.onNodeWithText("This note is too long to publish. Shorten it.").assertIsDisplayed()
        rule.onNodeWithTag(Ids.COMPOSE_SEND).assertIsNotEnabled()
        assertEquals("not a funds problem", 0, onText("Not enough funds for this note"))
    }

    @Test fun insufficientFundsNamesTheShortfallAndOffersAddFunds() {
        val v = notebookCompose()
        show(v.copy(ui = v.ui.copy(spendEnough = false), compose = v.compose.copy(shortfallSats = "1,234")))
        rule.onNodeWithText("Not enough funds for this note. Needs about 1,234 more sats.").assertIsDisplayed()
        tapDisplayed("Choose coins")
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.CardRow("payfrom"))), sent)
        sent.clear()
        tap(Ids.COMPOSE_ADD_FUNDS)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.AddFunds)), sent)
        // Unknown shortfall: the plain reason, still with both ways out.
        sent.clear()
        views = v.copy(ui = v.ui.copy(spendEnough = false), compose = v.compose.copy(shortfallSats = ""))
        rule.waitForIdle()
        rule.onNodeWithText("Not enough funds for this note.").assertIsDisplayed()
        assertEquals(1, count(Ids.COMPOSE_ADD_FUNDS))
    }

    @Test fun anOversizeNoteThatLargerPiecesFixOffersThemAndSaysHowMuchToCut() {
        val v = notebookCompose()
        val over = v.copy(
            ui = v.ui.copy(spendEnough = false),
            compose = v.compose.copy(costSize = "", costFee = "", costLine = "3 chunk(s) · ~900 vB — too large to broadcast", composeText = "x",
                oversizeOfferBump = true, oversizeOverChars = "1,200"),
        )
        show(over)
        rule.onNodeWithText("This note is too long to publish. Shorten it by 1,200 characters.").assertIsDisplayed()
        tap(Ids.COMPOSE_LARGER_PIECES)
        assertEquals(listOf<Action>(Action.Modals(ModalsAction.OversizeBump)), sent)
        // No offer: only the instruction.
        views = over.copy(compose = over.compose.copy(oversizeOfferBump = false, oversizeOverChars = ""))
        rule.waitForIdle()
        rule.onNodeWithText("This note is too long to publish. Shorten it.").assertIsDisplayed()
        assertEquals(0, count(Ids.COMPOSE_LARGER_PIECES))
    }

    @Test fun payFromInsufficientCardOffersAddFunds() {
        val v = fixture("pay-from")
        show(v.copy(ui = v.ui.copy(spendEnough = false)))
        tap(Ids.COMPOSE_ADD_FUNDS)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.AddFunds)), sent)
    }

    /** Where "Choose coins" of that mix leads: the same reason, and not "select more coins, or add funds". */
    @Test fun payFromSaysTheShellsReasonForAMixThatCannotPay() {
        val line = "Only one external wallet can pay for a note. Choose coins from only one of them."
        val p = fixture("pay-from")
        val v = p.copy(ui = p.ui.copy(payfromSelectedLine = "35,000 sats"), compose = p.compose.copy(costSize = "", costFee = "", costLine = line, coinsRefused = true))
        // The last coin tapped was the notebook's; then an external wallet's.
        val notebookLast = v.copy(ui = v.ui.copy(fundExternal = false, mixedLinkageHint = true, spendEnough = false))
        val externalLast = v.copy(ui = v.ui.copy(fundExternal = true, fundingReady = true, mixedLinkageHint = false, spendEnough = false))
        show(notebookLast)
        for (state in listOf(notebookLast, externalLast)) {
            views = state
            rule.waitForIdle()
            rule.onNodeWithText(line).assertIsDisplayed()
            assertEquals(0, rule.onAllNodesWithText("Select more coins", substring = true).fetchSemanticsNodes().size)
            assertEquals(0, rule.onAllNodesWithText("This note spends coins from more than one wallet", substring = true).fetchSemanticsNodes().size)
            assertEquals("more funds do not help", 0, count(Ids.COMPOSE_ADD_FUNDS))
        }
        // The last coin was tapped off: the shell's line is only a fragment, so the whole sentence stays.
        views = externalLast.copy(ui = externalLast.ui.copy(payfromSelectedLine = "0 sats"), compose = v.compose.copy(costLine = "no coins selected", coinsRefused = false))
        rule.waitForIdle()
        rule.onNodeWithText("Select more coins", substring = true).assertIsDisplayed()
        assertEquals(0, onText("no coins selected"))
        // Nothing is chosen because the chosen coins are gone: that is a reason.
        val gone = "The coins you chose are gone. Choose coins in Pay from."
        views = externalLast.copy(ui = externalLast.ui.copy(payfromSelectedLine = "0 sats"), compose = v.compose.copy(costLine = gone, coinsRefused = false))
        rule.waitForIdle()
        rule.onNodeWithText("The coins you chose are gone. Choose coins below.").assertIsDisplayed()
        assertEquals("the user is in Pay from already", 0, containing("in Pay from"))
        // Coins outside the external wallet; and the same sentence left as the status by Sign.
        val outside = "Coins outside the external wallet are chosen too. To sign with that wallet, choose only its coins in Pay from."
        views = externalLast.copy(compose = v.compose.copy(costLine = outside, coinsRefused = true))
        rule.waitForIdle()
        rule.onNodeWithText("Coins outside the external wallet are chosen too. To sign with that wallet, choose only its coins below.").assertIsDisplayed()
        assertEquals(0, containing("in Pay from"))
        views = v.copy(ui = v.ui.copy(spendEnough = true, mixedLinkageHint = false, status = gone))
        rule.waitForIdle()
        // The status is under the sources.
        rule.onNodeWithText("The coins you chose are gone. Choose coins above.").performScrollTo().assertIsDisplayed()
        assertEquals(0, containing("in Pay from"))
    }

    @Test fun payFromSaysWhyCoinsAreRefusedWithoutALineOfTheShell() {
        val p = fixture("pay-from")
        val refused = watchOnlyRefused(p, "")
        // The fee estimate of an empty note is the cost line of a watch-only notebook: it is no reason.
        val fee = "~154 sats fee minimum"
        val emptyNote = watchOnlyRefused(p, fee).let { it.copy(compose = it.compose.copy(composeText = "")) }
        show(refused)
        for (state in listOf(refused, emptyNote)) {
            views = state
            rule.waitForIdle()
            rule.onNodeWithText(COINS_REFUSED).assertIsDisplayed()
            assertEquals(0, onText(fee))
            assertEquals(0, containing("do not cover"))
            assertEquals(0, count(Ids.COMPOSE_ADD_FUNDS))
            assertEquals(0, containing("This note spends coins from more than one wallet"))
        }
    }

    @Test fun payFromOffersAddFundsAndWarnsOfTheLinkForAMixThatIsTooSmall() {
        val short = "The chosen coins are 1,200 sats short for this note. Choose more coins in Pay from."
        val p = fixture("pay-from")
        show(p.copy(ui = p.ui.copy(fundExternal = false, mixedLinkageHint = true, spendEnough = false), compose = p.compose.copy(costSize = "", costFee = "", costLine = short)))
        // The shell's line is for Compose: here it would send the user to the screen that is open.
        val here = "The selected coins do not cover the note and its fee. Select more coins, or add funds."
        rule.onNodeWithText(here).assertIsDisplayed()
        assertEquals(0, onText(short))
        tap(Ids.COMPOSE_ADD_FUNDS)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.AddFunds)), sent)
        val warning = rule.onNodeWithText("This note spends coins from more than one wallet", substring = true).assertIsDisplayed().fetchSemanticsNode().boundsInRoot
        assertTrue("under the card", warning.top > rule.onNodeWithText("Add funds").fetchSemanticsNode().boundsInRoot.top)
        assertTrue("above the wallets", warning.bottom <= rule.onNodeWithText("Notebook").fetchSemanticsNode().boundsInRoot.top)
        // An external wallet alone that is too small gets the same line from the shell.
        views = p.copy(ui = p.ui.copy(fundExternal = true, fundingReady = true, mixedLinkageHint = false, spendEnough = false), compose = p.compose.copy(costSize = "", costFee = "", costLine = short))
        rule.waitForIdle()
        rule.onNodeWithText(here).assertIsDisplayed()
        assertEquals(0, onText(short))
        assertEquals(1, count(Ids.COMPOSE_ADD_FUNDS))
    }

    @Test fun aShutSourceSaysHowMuchIsSelectedInIt() {
        val v = payFromClosed()
        fun coin(n: Int, value: String, selected: Boolean, tag: String = "") = SpendCoin("$n:0", value, true, selected, "$n", "", tag)
        val chosen = v.copy(
            ui = v.ui.copy(spendingCapable = true, spendingEnabled = true, fundingWallets = v.ui.fundingWallets.mapIndexed { i, w ->
                w.copy(coins = listOf(coin(10 + i, "9500", selected = i == 0)))
            }),
            // A change coin is the notebook's own, and counts there.
            payFrom = v.payFrom.copy(nbPanelCoins = listOf(coin(1, "8000", true), coin(2, "4000", true, "change"), coin(3, "20000", false)), spPanelCoins = listOf(coin(4, "7000", false))),
        )
        fun said(open: Boolean, amount: String): Int {
            views = chosen.copy(payFrom = chosen.payFrom.copy(nbExpanded = open))
            rule.waitForIdle()
            return onText(amount)
        }
        show(chosen)
        val notebook = "${java.text.NumberFormat.getIntegerInstance().format(12_000)} sats selected".let { "2 coins · $it" }
        val wallet = "${java.text.NumberFormat.getIntegerInstance().format(9_500)} sats selected".let { "1 coin · $it" }
        assertEquals(1, said(open = false, amount = notebook))
        assertEquals(1, onText(wallet))
        assertEquals("nothing for a source with no chosen coin", 2, containing("sats selected"))
        // TalkBack reads the header as one node: the name, then the coins and the amount.
        rule.onNode(hasTestTag(Ids.PAYFROM_EXPAND) and hasText("Notebook") and hasText(notebook)).assertExists()
        assertEquals("open, its coins say it", 0, said(open = true, amount = notebook))
        assertEquals("the others stay shut", 1, onText(wallet))
    }

    @Test fun aMixThatCanPayWarnsOfTheLinkOnComposeAndReviewIsOn() {
        val n = notebookCompose()
        show(n.copy(ui = n.ui.copy(mixedLinkageHint = true, spendEnough = true), compose = n.compose.copy(composeText = "Hello", costLine = "")))
        rule.onNodeWithText("This note spends coins from more than one wallet").performScrollTo().assertIsDisplayed()
        rule.onNodeWithTag(Ids.COMPOSE_SEND_MIXED).assertIsDisplayed().assertIsEnabled()
        tap(Ids.COMPOSE_SEND_MIXED)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.ComposeSendMixed)), sent)
    }

    @Test fun aMixThatCanPayWarnsOfTheLinkOnPayFrom() {
        val p = fixture("pay-from")
        show(p.copy(ui = p.ui.copy(fundExternal = false, mixedLinkageHint = true, spendEnough = true), compose = p.compose.copy(costLine = "")))
        rule.onNodeWithText("This note spends coins from more than one wallet", substring = true).performScrollTo().assertIsDisplayed()
        assertEquals("nothing falls short", 0, containing("do not cover"))
    }

    @Test fun aWatchOnlyNotebookWarnsThatItsNotesArePublic() {
        val v = notebookCompose()
        show(v.copy(ui = v.ui.copy(watchOnly = true, directed = false), compose = v.compose.copy(composePrivate = true)))
        rule.onNodeWithText("Public notes are world-readable, forever.").performScrollTo().assertIsDisplayed()
    }

    @Test fun typingTheNoteSendsTheInputThenTheChangeAction() {
        show(notebookCompose())
        rule.onNodeWithTag(Ids.COMPOSE_TEXT).performTextInput("hi")
        rule.waitUntil(WAIT_MS) { inputs.any { it is ViewInput.ComposeText } }
        assertTrue(sent.contains(Action.Ui(UiAction.ComposeChanged)))
    }

    @Test fun theOptionsRowOpensTheSheetAndARowOpensItsSetting() {
        show(notebookCompose())
        tap(Ids.CARD_TOGGLE)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.CardToggle)), sent)
        sent.clear()
        // The shell opens the sheet by setting cardOpen; show that state.
        val v = notebookCompose()
        views = v.copy(compose = v.compose.copy(cardOpen = true))
        rule.waitUntil(WAIT_MS) { count(Ids.CARD_ROW) >= 4 }
        rule.onAllNodesWithTag(Ids.CARD_ROW)[0].settledClick(rule)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.CardRow("visibility"))), sent)
    }

    @Test fun addRecipientAndEditDefaultsDispatch() {
        val v = notebookCompose()
        show(v.copy(ui = v.ui.copy(directed = true), compose = v.compose.copy(cardOpen = true)))
        rule.waitUntil(WAIT_MS) { count(Ids.COMPOSE_EDIT_DEFAULTS) == 1 }
        tap(Ids.COMPOSE_EDIT_DEFAULTS)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.ComposeEditDefaults)), sent)
        // The sheet covers the page; the add button is behind it, so only assert it exists.
        rule.onNodeWithTag(Ids.ADD_RECIPIENT).assertExists()
    }

    @Test fun backAsksBeforeDiscardingAWrittenNote() {
        val v = notebookCompose()
        show(v.copy(compose = v.compose.copy(composeText = "a draft")))
        tap(Ids.NAV_BACK)
        rule.onNodeWithText("Discard this note?").assertIsDisplayed()
        assertTrue("nothing left yet", sent.isEmpty())
        rule.onNodeWithText("Discard").settledClick(rule)
        assertEquals(listOf<Action>(Action.Ui(UiAction.NavBack)), sent)
    }

    @Test fun backWithNothingWrittenLeavesAtOnce() {
        val v = notebookCompose()
        show(v.copy(compose = v.compose.copy(composeText = "")))
        tap(Ids.NAV_BACK)
        assertEquals(listOf<Action>(Action.Ui(UiAction.NavBack)), sent)
    }

    // ---- sheets ----------------------------------------------------------------------------------

    private fun withSheet(kind: String): ScreenViews { val v = notebookCompose(); return v.copy(compose = v.compose.copy(sheetKind = kind)) }

    /** A private note to myself from the shell's own fixtures, paid by the notebook, with a sheet or the options open. */
    private fun selfNote(state: String, sheet: String = ""): ScreenViews {
        val v = fixture("compose-self-$state")
        return v.copy(ui = v.ui.copy(fundExternal = false, spendEnough = true, status = ""),
            compose = v.compose.copy(sheetKind = sheet, cardOpen = sheet.isEmpty()))
    }

    private val selfWarning = "If you lose your quantum key and its backup, you can't read this note"
    private fun quantumRow() = rule.onAllNodes(hasTestTag(Ids.CARD_ROW) and hasText("Quantum protection")).fetchSemanticsNodes().size
    private fun containing(t: String) = rule.onAllNodesWithText(t, substring = true).fetchSemanticsNodes().size

    @Test fun aNoteToMyselfWithAQuantumKeyOffersTheRowAndSaysItInTheSummary() {
        show(selfNote("ready"))
        rule.waitUntil(WAIT_MS) { quantumRow() == 1 }
        assertEquals(1, containing("Quantum protection on"))
        views = selfNote("off")
        rule.waitForIdle()
        assertEquals(1, containing("Quantum protection off"))
        assertEquals("the row reads Off", 1, rule.onAllNodes(hasTestTag(Ids.CARD_ROW) and hasText("Quantum protection") and hasText("Off · changed for this note")).fetchSemanticsNodes().size)
        for ((state, words) in listOf(
            "checking" to "Checking your quantum key…", "unread" to "Quantum key couldn't be read", "lost" to "Quantum key can't be opened",
        )) {
            views = selfNote(state)
            rule.waitForIdle()
            assertEquals("$state: the row and the summary", 2, containing(words))
        }
    }

    @Test fun theQuantumSheetForANoteToMyselfWarnsOnlyWhenTheKeyIsUsed() {
        show(selfNote("ready", sheet = "quantum"))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_MLKEM) == 1 }
        assertEquals("the shell's caption", 1, onText(views!!.compose.pqMlkemCaption))
        assertEquals("said once", 1, containing(selfWarning))
        views = selfNote("off", sheet = "quantum")
        rule.waitForIdle()
        assertEquals(0, containing(selfWarning))
        assertEquals("the layer is off", 1, onText("This note doesn't use your quantum key."))
        for (state in listOf("checking", "unread", "lost")) {
            views = selfNote(state, sheet = "quantum")
            rule.waitForIdle()
            assertEquals(state, if (state == "lost") 0 else 1, containing(selfWarning))
            assertEquals(state, 1, onText(views!!.compose.pqMlkemCaption))
            assertEquals(state, if (state == "lost") 1 else 0, count(Ids.OPEN_PQ_KEYS))
        }
    }

    @Test fun theQuantumSheetSaysHowTheNoteIsSealedOnlyWithARecipient() {
        show(selfNote("ready", sheet = "quantum"))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_MLKEM) == 1 }
        for (state in listOf("ready", "off", "checking", "unread", "lost")) {
            val v = selfNote(state, sheet = "quantum")
            val label = v.compose.pqSecurityLabel
            assertTrue("$state: the shell sends the line", label.isNotEmpty())
            views = v
            rule.waitForIdle()
            assertEquals("$state: to myself", 0, onText(label))
            views = v.copy(ui = v.ui.copy(directed = true))
            rule.waitForIdle()
            assertEquals("$state: with a recipient", 1, onText(label))
        }
    }

    // The way back to the draft is the shell's: WaveThreeRealModeTest drives it.
    @Test fun aLostQuantumKeyOnANoteToMyselfOpensQuantumKeys() {
        show(selfNote("lost", sheet = "quantum"))
        rule.waitUntil(WAIT_MS) { count(Ids.OPEN_PQ_KEYS) == 1 }
        assertEquals(1, onText("Open Quantum keys"))
        tap(Ids.OPEN_PQ_KEYS)
        assertEquals(listOf<Action>(Action.Settings(SettingsAction.OpenPqKeys)), sent)
    }

    @Test fun thePassphraseSheetForANoteToMyselfNamesNoRecipient() {
        show(selfNote("ready", sheet = "passphrase"))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_PASSPHRASE_ENABLED) == 1 }
        for (on in listOf(false, true)) {
            val v = selfNote("ready", sheet = "passphrase")
            views = v.copy(compose = v.compose.copy(pqPassphraseEnabled = on))
            rule.waitForIdle()
            assertEquals("on=$on", 0, containing("the recipient"))
            assertEquals("on=$on", 1, containing(if (on) "Keep a copy" else "as well as your key"))
        }
    }

    @Test fun aLostQuantumKeyCanOnlyBeRemoved() {
        show(fixture("quantum-keys-lost"))
        removeIsInViewAlone()
        tap(Ids.PQ_REMOVE_KEY)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_DIALOG) == 1 }
        assertEquals(1, onText("Notes sealed to this key can't be read unless you have a backup of it. This cannot be undone."))
    }

    @Test fun aLostQuantumKeyOpensAdvancedWithoutAnErrorLineAndItCanBeClosed() {
        // The shell's error line opens Advanced too: without it, only the lost key can.
        val v = fixture("quantum-keys-lost")
        show(v.copy(quantumKeys = v.quantumKeys.copy(pqImportError = "")))
        removeIsInViewAlone()
        rule.onNodeWithTag(Ids.PQ_ADVANCED_TOGGLE).performScrollTo()
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_REMOVE_KEY) == 0 }
    }

    @Test fun aLostQuantumKeyIsSaidByItsCardAlone() {
        val v = fixture("quantum-keys-lost")
        assertEquals(QuantumMessageKind.KEY_STATE, v.quantumKeys.pqImportErrorKind)
        show(v)
        removeIsInViewAlone()
        assertEquals("the card says it", 1, count(Ids.PQ_MY_KEY))
        assertEquals("so the bar does not", 0, count(Ids.PQ_ERROR))
        // What a tap led to is said in the bar, also for a lost key.
        views = v.copy(quantumKeys = v.quantumKeys.copy(pqImportError = "Your quantum key could not be removed.", pqImportErrorKind = QuantumMessageKind.FAILURE))
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.PQ_ERROR).assertIsDisplayed()
    }

    /** A WIF or hex key has nothing that a recovery phrase brings back. */
    @Test fun aKeyWithoutAQuantumKeyToShareHasItsOwnIntro() {
        val v = fixture("quantum-keys-no-key")
        val long = "A quantum receive key for this notebook"
        show(v)
        assertEquals("the control", 1, containing(long))
        val none = v.copy(ui = v.ui.copy(watchOnly = false), quantumKeys = v.quantumKeys.copy(pqKeyFingerprint = ""))
        for ((state, intros) in listOf(none to 1, none.copy(ui = none.ui.copy(watchOnly = true)) to 0)) {
            views = state
            rule.waitForIdle()
            rule.onNodeWithText("This key has no quantum key to share.").assertIsDisplayed()
            assertEquals(0, containing(long))
            assertEquals(0, containing("comes back"))
            assertEquals(intros, onText(OWN_QUANTUM_KEY_INTRO))
        }
    }

    @Test fun theQuantumLineHasTheErrorColourExceptForANotice() {
        val v = fixture("quantum-keys-no-key")
        fun said(line: String, kind: QuantumMessageKind, state: QuantumKeyState = v.quantumKeys.pqKeyState) =
            v.copy(quantumKeys = v.quantumKeys.copy(pqImportError = line, pqImportErrorKind = kind, pqKeyState = state))
        var error = Color.Unspecified
        var normal = Color.Unspecified
        views = v
        rule.setContent {
            GraffitoTheme {
                error = MaterialTheme.colorScheme.error
                normal = MaterialTheme.colorScheme.onSurface
                GraffitoContent(views!!, sent::add, { 0L })
            }
        }
        rule.waitForIdle()
        assertTrue("two colours", error != normal)
        assertEquals("Advanced starts closed", 0, count(Ids.PQ_GENERATE))
        fun colour(): Color {
            val out = mutableListOf<TextLayoutResult>()
            rule.onNodeWithTag(Ids.PQ_ERROR).assertIsDisplayed().performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(out) }
            return out.single().layoutInput.style.color
        }
        for ((state, want) in listOf(
            said("This isn't a quantum key Graffito can read.", QuantumMessageKind.FAILURE) to error,
            said("Not confirmed, so your quantum key was not replaced.", QuantumMessageKind.NOTICE) to normal,
            // No card says that the key could not be read, so this line stays in the bar.
            said("Could not read your saved quantum key. A new one would replace it.", QuantumMessageKind.KEY_STATE, QuantumKeyState.UNREAD) to error,
        )) {
            views = state
            rule.waitForIdle()
            val line = state.quantumKeys.pqImportError
            assertEquals(line, 1, onText(line))
            assertEquals(line, want, colour())
            assertEquals("the line opens Advanced: $line", 1, count(Ids.PQ_GENERATE))
        }
    }

    @Test fun quantumKeysPromisesNoRecoveryPhraseToAKeyWithoutOne() {
        // An imported xprv: a quantum key comes from it, and there is no phrase. The view does not tell the two apart.
        val v = fixture("quantum-keys-no-key")
        show(v)
        fun phrases() = rule.onAllNodesWithText("recovery phrase", substring = true).fetchSemanticsNodes().size
        assertEquals(1, onText("Derived from your key — it comes back whenever you restore that key; backup is optional."))
        assertEquals("nothing says a phrase brings it back", 0, phrases())
        tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_GENERATE) == 1 }
        assertEquals("only that my quantum key does not come from one", 1, phrases())
        assertEquals(1, rule.onAllNodesWithText("does NOT come from your recovery phrase", substring = true).fetchSemanticsNodes().size)
        // A single private key (WIF, hex): no quantum key comes from it, and it is not view-only.
        views = v.copy(ui = v.ui.copy(watchOnly = false), quantumKeys = v.quantumKeys.copy(pqKeyFingerprint = ""))
        rule.waitForIdle()
        rule.onNodeWithText("This key has no quantum key to share.").assertIsDisplayed()
        assertEquals(0, rule.onAllNodesWithText("View-only", substring = true).fetchSemanticsNodes().size)
        rule.onNodeWithTag(Ids.PQ_COPY_PUBLIC).assertIsNotEnabled()
        assertEquals("no backup of a key that is not there", 0, count(Ids.PQ_OPEN_BACKUP))
    }

    @Test fun aKeyStateLineStaysInTheBarWhenNoCardSaysIt() {
        // A key that is shown but could not be read: its card is the ordinary one.
        val has = fixture("quantum-keys-has-key")
        val unread = has.copy(quantumKeys = has.quantumKeys.copy(pqKeyState = QuantumKeyState.UNREAD, pqImportErrorKind = QuantumMessageKind.KEY_STATE,
            pqImportError = "Could not read your saved quantum key. A new one would replace it."))
        show(unread)
        assertEquals(1, count(Ids.PQ_MY_KEY))
        rule.onNodeWithTag(Ids.PQ_ERROR).assertIsDisplayed()
        // A lost key without its line has no card at all.
        val lost = fixture("quantum-keys-lost")
        views = lost.copy(ui = lost.ui.copy(pqImportFp = ""))
        rule.waitForIdle()
        assertEquals(0, count(Ids.PQ_MY_KEY))
        rule.onNodeWithTag(Ids.PQ_ERROR).assertIsDisplayed()
        rule.onNodeWithText(lost.quantumKeys.pqImportError).assertIsDisplayed()
    }

    /** Remove is on screen with nothing tapped or scrolled, and there is nothing to copy or export. */
    private fun removeIsInViewAlone() {
        rule.waitUntil(WAIT_MS) { runCatching { rule.onNodeWithTag(Ids.PQ_REMOVE_KEY).assertIsDisplayed() }.isSuccess }
        assertEquals(1, onText("Notes sealed to this key can't be read on this phone. Removing it lets you add a key again."))
        assertEquals(0, count(Ids.PQ_IMPORTED_COPY_PUBLIC))
        assertEquals(0, count(Ids.PQ_OPEN_EXPORT))
    }

    @Test fun visibilitySheetPicksAndDoneCommits() {
        show(withSheet("visibility"))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_VISIBILITY) > 0 }
        rule.onAllNodesWithTag(Ids.SET_VISIBILITY)[1].settledClick(rule)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.SetComposeVisibility(false))), sent)
        sent.clear()
        tap(Ids.SHEET_DONE)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.SheetDone)), sent)
    }

    @Test fun feeSheetTiersDispatch() {
        show(withSheet("fee"))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_FEE_TIER) == 4 }
        rule.onAllNodesWithTag(Ids.SET_FEE_TIER)[2].settledClick(rule)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.SetFeeTier(2))), sent)
    }

    @Test fun passphraseSheetMasksTheSecretAndOffersShowHide() {
        val v = withSheet("passphrase")
        show(v.copy(compose = v.compose.copy(pqPassphraseEnabled = true, pqPassphraseText = RedactedSecret("correct horse battery"))))
        rule.waitUntil(WAIT_MS) { count(Ids.COMPOSE_PASSPHRASE) == 1 }
        rule.onNodeWithContentDescription("Show passphrase").assertIsDisplayed()
        rule.onNodeWithText("Graffito never stores this passphrase", substring = true).assertIsDisplayed()
        tap(Ids.GENERATE_PASSPHRASE)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.PqGeneratePassphrase)), sent)
    }

    // ---- the keyboard between screens ------------------------------------------------------------

    /** A rotation keeps the keyboard of whoever is typing; another screen still never inherits one (the recovery phrase). */
    @Test fun aRotationLeavesTheKeyboardAloneAndAnotherScreenHidesIt() {
        var hides = 0
        val keyboard = object : SoftwareKeyboardController {
            override fun show() {}
            override fun hide() { hides++ }
        }
        val settings = fixture("settings")
        val phrase = fixture("backup-words")
        assertTrue("two screens", settings.ui.screen != phrase.ui.screen)
        views = settings
        val restoration = StateRestorationTester(rule)
        restoration.setContent {
            CompositionLocalProvider(LocalSoftwareKeyboardController provides keyboard) {
                GraffitoTheme { GraffitoContent(views!!, sent::add, { inputs.add(it); 0L }) }
            }
        }
        rule.runOnIdle { hides = 0 }
        restoration.emulateSavedInstanceStateRestore()
        rule.runOnIdle { assertEquals("not hidden by a rotation", 0, hides); views = phrase }
        rule.runOnIdle { assertTrue("hidden on another screen", hides > 0); hides = 0 }
        restoration.emulateSavedInstanceStateRestore()
        rule.runOnIdle { assertEquals("not hidden by a rotation there", 0, hides); views = settings }
        rule.runOnIdle { assertTrue("hidden on the way back", hides > 0) }
    }

    // ---- confirm ---------------------------------------------------------------------------------

    @Test fun confirmShowsTheNoteWarningAndPublishesOnlyOnTheButton() {
        val v = fixture("confirm")
        show(v)
        assertTrue(onText(v.confirm.confirmNote) >= 1)
        assertTrue("nothing sent before the explicit action", sent.isEmpty())
        rule.onNodeWithText("Publish note").assertIsDisplayed()
        tap(Ids.CONFIRM_BROADCAST)
        assertEquals(listOf<Action>(Action.Confirm(ConfirmAction.CONFIRM_BROADCAST)), sent)
    }

    @Test fun confirmLeadsWithOneSentence() {
        val v = fixture("confirm")
        show(v)
        rule.onNodeWithText("Publish a public note to", substring = true).assertIsDisplayed()
    }

    /** Moving funds shows the shell's headline. Its own "· regtest" ending names the network; a notebook called that does not. */
    @Test fun theNoValueLineIsHiddenOnlyByTheShellsOwnNetworkEnding() {
        val line = "Test network (regtest): these coins have no value"
        val v = fixture("confirm")
        fun headline(context: String) = v.copy(confirm = v.confirm.copy(confirmNote = "", confirmNetwork = "regtest", confirmContext = context))
        show(headline("Combine 2 coins into one in My regtest notes."))
        rule.onNodeWithText(line).assertIsDisplayed()
        views = headline("Combine 2 coins into one in A · regtest. Their addresses become publicly linked.")
        rule.waitForIdle()
        rule.onNodeWithText(line).assertIsDisplayed()
        views = headline("Consolidate · regtest")
        rule.waitForIdle()
        rule.onNodeWithText("Consolidate · regtest").assertIsDisplayed()
        assertEquals("the headline names the network itself", 0, onText(line))
    }

    /** Change sent to the recipient's own address is a second output to one person: the sentence and the gift row agree. */
    @Test fun theSentenceAndTheGiftRowCountPeopleNotOutputs() {
        val v = fixture("confirm")
        val to = v.confirm.confirmOutputs.first { it.kind == "recipient" }.copy(addressFull = "bcrt1pann")
        fun paying(gift: String, vararg rows: uniffi.graffito_shell.PsbtRow) = v.copy(confirm = v.confirm.copy(confirmOutputs = rows.toList(), confirmRecipientName = "", confirmGiftSats = gift))
        show(paying("330", to, to.copy(amount = "5,000")))
        rule.onNodeWithText("Publish a public note to the recipient.", substring = true).assertIsDisplayed()
        assertTrue("one gift", "Gift to the recipient" in summaryRows())
        // The gift above dust, over two outputs: both name the shell's one amount.
        views = paying("5,330", to, to.copy(amount = "5,000"))
        rule.waitForIdle()
        rule.onNodeWithText("Publish a public note to the recipient and send them 5,330 sats.", substring = true).assertIsDisplayed()
        assertTrue("the same amount in the row", summaryRows().let { it.indexOf("5,330 sats") == it.indexOf("Gift to the recipient") + 1 })
        views = paying("5,660", to, to.copy(amount = "5,000"), to.copy(addressFull = "bcrt1pcid"))
        rule.waitForIdle()
        rule.onNodeWithText("Publish a public note to 2 recipients.", substring = true).assertIsDisplayed()
        assertTrue("two gifts", "Gifts to 2 people" in summaryRows())
    }

    /** Review's summary card as read top to bottom: label, value, label, value. */
    private fun summaryRows(): List<String> =
        rule.onNodeWithTag(Ids.CONFIRM_SUMMARY).fetchSemanticsNode().children
            .flatMap { it.config.getOrElse(androidx.compose.ui.semantics.SemanticsProperties.Text) { emptyList() } }.map { it.text }

    @Test fun theSummaryNamesTheGiftBetweenTheFeeAndTheTotal() {
        val v = fixture("confirm")
        show(v)
        assertEquals(listOf("Fee", v.confirm.confirmFeeLine, "Gift to Bob", "330 sats", "Total", "690 sats"), summaryRows())
    }

    @Test fun theSummaryCountsSeveralGiftsAndShowsOtherPayments() {
        val v = fixture("confirm")
        val to = v.confirm.confirmOutputs.first { it.kind == "recipient" }
        val three = v.confirm.confirmOutputs + to.copy(addressFull = "bcrt1pann") + to.copy(addressFull = "bcrt1pcid")
        show(v.copy(confirm = v.confirm.copy(
            confirmOutputs = three, confirmRecipientName = "", confirmGiftSats = "990", confirmOtherSats = "1,000", confirmTotalSats = "2,350")))
        assertEquals(
            listOf("Fee", v.confirm.confirmFeeLine, "Gifts to 3 people", "990 sats", "To other addresses", "1,000 sats", "Total", "2,350 sats"),
            summaryRows(),
        )
    }

    @Test fun theSummaryHasNoGiftRowWithoutAGift() {
        val v = fixture("confirm")
        // Moving funds: a "recipient" output but no gift from the shell. No total when the inputs are unknown.
        show(v.copy(confirm = v.confirm.copy(confirmNote = "", confirmGiftSats = "", confirmTotalSats = "")))
        assertEquals(listOf("Fee", v.confirm.confirmFeeLine), summaryRows())
    }

    @Test fun confirmWhileBroadcastingIsDisabledAndSaysPublishing() {
        val v = fixture("confirm")
        show(v.copy(confirm = v.confirm.copy(walletTxBusy = true)))
        rule.onNodeWithTag(Ids.NAV_BACK).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.CONFIRM_BROADCAST).assertIsNotEnabled()
        rule.onNodeWithText("Publishing…").assertIsDisplayed()
    }

    @Test fun aFeeRefusalOffersChangeFeeOnComposeAndReview() {
        // The shell sets status_fee_too_low with its refusal text; both screens offer the way out next to it.
        val refusal = "Your node turned this note down because the fee is too low. Go back and choose a higher fee."
        val c = notebookCompose()
        show(c.copy(ui = c.ui.copy(status = refusal, statusFeeTooLow = true)))
        rule.onNodeWithText(refusal).assertIsDisplayed()
        tap(Ids.COMPOSE_CHANGE_FEE)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.ChangeFee)), sent)
        sent.clear()
        val r = fixture("confirm")
        views = r.copy(ui = r.ui.copy(status = refusal, statusFeeTooLow = true))
        rule.waitForIdle()
        tap(Ids.COMPOSE_CHANGE_FEE)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.ChangeFee)), sent)
        // Any other status: no Change fee button.
        views = r.copy(ui = r.ui.copy(status = "Could not publish: Inputs missing or already spent — this transaction can't be sent. Refresh to see the latest state.", statusFeeTooLow = false))
        rule.waitForIdle()
        assertEquals(0, count(Ids.COMPOSE_CHANGE_FEE))
    }

    @Test fun confirmBackCancelsAndTheDetailsOpenOnDemand() {
        val v = fixture("confirm")
        show(v)
        rule.onNodeWithText("Transaction details").performScrollTo().settledClick(rule)
        // The note's text shows twice once the details are open ("Your note" and its output row): check the row.
        rule.onAllNodesWithText(v.confirm.confirmOutputs.first().title).onLast().performScrollTo().assertIsDisplayed()
        tap(Ids.NAV_BACK)
        assertEquals(listOf<Action>(Action.Ui(UiAction.NavBack)), sent)
    }

    @Test fun aBroadcastFailureIsShownWithTheShellsReason() {
        val v = fixture("confirm")
        show(v.copy(ui = v.ui.copy(status = "Could not publish: Your node said “400: bad-txns-in-belowout”. Check your node in Settings, then try again.")))
        rule.onNodeWithText("bad-txns-in-belowout", substring = true).assertIsDisplayed()
        rule.onNodeWithTag(Ids.CONFIRM_BROADCAST).assertIsEnabled()
    }

    // ---- pay from --------------------------------------------------------------------------------

    @Test fun payFromTogglesCoinsAndExpandsSources() {
        // The shell's own expanded state with coin rows (the plain "pay-from" fixture lists none).
        val v = fixture("pay-from-coins")
        show(v)
        rule.waitUntil(WAIT_MS) { count(Ids.payFromCoinRow(0)) == 1 }
        rule.onNodeWithTag(Ids.payFromCoinRow(0)).settledClick(rule)
        val coin = v.payFrom.nbPanelCoins[0]
        assertEquals(listOf<Action>(Action.PayFrom(PayFromAction.ToggleCoin("notebook", coin.outpoint))), sent)
        sent.clear()
        rule.onAllNodesWithTag(Ids.PAYFROM_EXPAND)[0].settledClick(rule)
        assertEquals(listOf<Action>(Action.PayFrom(PayFromAction.PayfromExpand("notebook"))), sent)
    }

    @Test fun payFromShowsTheHintOfTheChosenCoinSelection() {
        val fewest = "Lowest fee now"
        val smallest = "Tidies up small coins; the fee may be higher"
        val v = fixture("pay-from-coins").let { it.copy(payFrom = it.payFrom.copy(coinStrategy = 0)) }
        show(v)
        rule.waitUntil(WAIT_MS) { onText(fewest) > 0 }
        assertEquals("only the chosen option's hint", 0, onText(smallest))
        rule.onAllNodesWithText("Smallest coins first")[0].settledClick(rule)
        assertEquals(listOf<Action>(Action.PayFrom(PayFromAction.SetCoinStrategy(1))), sent)
        views = v.copy(payFrom = v.payFrom.copy(coinStrategy = 1))
        rule.waitUntil(WAIT_MS) { onText(smallest) > 0 }
        assertEquals(0, onText(fewest))
    }

    @Test fun theFeeSheetCommitsACustomRateOnce() {
        val v = withSheet("fee").let { it.copy(compose = it.compose.copy(feeTier = 3)) }
        show(v)
        rule.waitUntil(WAIT_MS) { count(Ids.SET_FEE_RATE) == 1 }
        rule.onNodeWithTag(Ids.SET_FEE_RATE).settledClick(rule)
        rule.onNodeWithTag(Ids.SET_FEE_RATE).performTextReplacement("7")
        sent.clear()
        rule.onNodeWithTag(Ids.SET_FEE_RATE).performImeAction()
        // The sheet goes, and the focus with it: Done was the commit.
        views = v.copy(compose = v.compose.copy(sheetKind = ""))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_FEE_RATE) == 0 }
        rule.waitForIdle()
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.SetFeeRate("7"))), sent)
    }

    @Test fun theGiftSheetSaysWhatDeliveryTakesAndCommitsOnce() {
        val v = notebookCompose()
        show(v.copy(compose = v.compose.copy(sheetKind = "gift")))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_GIFT) == 1 }
        rule.onNodeWithText("Delivery takes at least 330 sats per recipient.").assertIsDisplayed()
        rule.onNodeWithTag(Ids.SET_GIFT).settledClick(rule)
        rule.onNodeWithTag(Ids.SET_GIFT).performTextReplacement("500")
        sent.clear()
        rule.onNodeWithTag(Ids.SET_GIFT).performImeAction()
        // The sheet goes, and the focus with it: Done was the commit.
        views = v.copy(compose = v.compose.copy(sheetKind = ""))
        rule.waitUntil(WAIT_MS) { count(Ids.SET_GIFT) == 0 }
        rule.waitForIdle()
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.SetComposeGift("500"))), sent)
    }

    @Test fun payFromInsufficientSelectionSaysSo() {
        val v = fixture("pay-from")
        show(v.copy(ui = v.ui.copy(spendEnough = false)))
        rule.onNodeWithText("do not cover", substring = true).assertIsDisplayed()
    }

    /** Pay from with every source shut and the spending wallet off; each test opens the one it is about. */
    private fun payFromClosed(): ScreenViews {
        val v = fixture("pay-from")
        return v.copy(
            ui = v.ui.copy(spendEnough = true, spendingCapable = false, spendingEnabled = false, fundingWallets = v.ui.fundingWallets.map { it.copy(expanded = false) }),
            payFrom = v.payFrom.copy(nbExpanded = false, spExpanded = false, nbPanelCoins = emptyList(), spPanelCoins = emptyList()),
        )
    }

    @Test fun theEmptyNotebookPanelOffersAddFundsOnlyWhenTheCardAboveDoesNot() {
        val v = payFromClosed().let { it.copy(payFrom = it.payFrom.copy(nbExpanded = true)) }
        show(v)
        rule.onNodeWithText("Funds sent to this notebook appear here.").performScrollTo().assertIsDisplayed()
        tap(Ids.COMPOSE_ADD_FUNDS)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.AddFunds)), sent)
        // Funds fall short: the card offers it, above the panel, and the panel has no button of its own.
        views = v.copy(ui = v.ui.copy(spendEnough = false))
        rule.waitForIdle()
        fun top(text: String) = rule.onNodeWithText(text).fetchSemanticsNode().boundsInRoot.top
        assertEquals(1, onText("Add funds"))
        assertTrue("the one button is the card's", top("Add funds") < top("No coins here yet"))
        assertEquals(0, onText("Refresh balances"))
        // The coins are refused: the card has no such button, so the panel keeps its own.
        sent.clear()
        views = v.copy(ui = v.ui.copy(spendEnough = false), compose = v.compose.copy(coinsRefused = true))
        rule.waitForIdle()
        assertEquals(1, onText("Add funds"))
        assertTrue("the one button is the panel's", top("Add funds") > top("No coins here yet"))
        tap(Ids.COMPOSE_ADD_FUNDS)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.AddFunds)), sent)
    }

    @Test fun theEmptySpendingPanelRefreshesTheBalances() {
        val v = payFromClosed()
        show(v.copy(ui = v.ui.copy(spendingCapable = true, spendingEnabled = true), payFrom = v.payFrom.copy(spExpanded = true)))
        rule.onNodeWithText("Funds sent to this wallet appear here.").performScrollTo().assertIsDisplayed()
        // By its words: the top bar's icon carries the same tag.
        rule.onNodeWithText("Refresh balances").settledClick(rule)
        assertEquals(listOf<Action>(Action.PayFrom(PayFromAction.FundingRefresh)), sent)
        assertEquals(0, count(Ids.COMPOSE_ADD_FUNDS))
    }

    @Test fun anEmptyExternalWalletIsRescannedFromItsPanel() {
        val v = payFromClosed()
        val id = v.ui.fundingWallets.last().id
        fun empty(busy: Boolean) = v.copy(ui = v.ui.copy(fundingWallets = v.ui.fundingWallets.takeLast(1).map { it.copy(expanded = true, busy = busy, coins = emptyList()) }))
        show(empty(busy = false))
        rule.onNodeWithText("No coins here yet").performScrollTo().assertIsDisplayed()
        rule.onNodeWithText("Funds sent to this wallet appear here.").performScrollTo().assertIsDisplayed()
        rule.onNodeWithText("Check this wallet again").performScrollTo().assertIsEnabled().settledClick(rule)
        val rescan = listOf<Action>(Action.PayFrom(PayFromAction.RescanWallet(id)))
        assertEquals(rescan, sent)
        assertEquals("only the top bar's icon refreshes the rest", 1, count(Ids.FUNDING_REFRESH))
        assertEquals(0, count(Ids.COMPOSE_ADD_FUNDS))
        views = empty(busy = true)
        rule.waitForIdle()
        rule.onNodeWithText("Check this wallet again").performScrollTo().assertIsNotEnabled()
        assertEquals("nothing more is sent", rescan, sent)
    }

    // ---- change: the last section of Pay from ----------------------------------------------------

    @Test fun changePicksADestinationAndShowsTheShellsError() {
        val v = fixture("change")
        show(v.copy(ui = v.ui.copy(changeChoice = "custom"), change = v.change.copy(changeError = "not a valid regtest address")))
        // The first screen of a new window: it is measured before it is placed, and the insets come after that. The page
        // still has to get to the field.
        val error = rule.onNodeWithText(NOT_AN_ADDRESS)
        rule.waitForIdle()
        error.assertIsDisplayed()
        rule.onAllNodesWithTag(Ids.CHANGE_PICK)[0].performScrollTo().settledClick(rule)
        assertTrue(sent.single() is Action.Change)
        assertTrue((sent.single() as Action.Change).v1 is ChangeAction.ChangePick)
    }

    private fun changeHeading() = rule.onNode(hasText("Change") and isHeading())
    private fun firstSource() = rule.onAllNodesWithTag(Ids.PAYFROM_EXPAND)[0]

    /** A custom address the shell refuses, on Pay from. */
    private fun payFromCustom(error: String = "Not a valid regtest address."): ScreenViews {
        val v = fixture("pay-from")
        return v.copy(ui = v.ui.copy(changeChoice = "custom", changeAddress = "bcrt1pnotanaddress"), change = v.change.copy(changeError = error))
    }

    /** Pay from, or the short Change sheet over a note, with [pick] in Change and what the shell says of it: an external wallet pays for its own refusal, the notebook for the others. */
    private fun changeIn(sheet: Boolean, pick: String, error: String, address: String = ""): ScreenViews {
        val v = if (sheet) withSheet("change") else fixture("pay-from")
        val external = error == EXTERNAL_CHANGE
        return v.copy(ui = v.ui.copy(changeChoice = pick, changeAddress = address, spendEnough = true, watchOnly = error == WATCH_CHANGE, mixedLinkageHint = false, status = "",
            payFrom = if (external) "wallet:${payingWallet().id}" else "notebook", fundExternal = external, fundingReady = external), change = v.change.copy(changeError = error))
    }

    /** The external wallet that pays in [changeIn]: the first of the fixtures. */
    private fun payingWallet() = fixture("pay-from").ui.fundingWallets.first()

    /** The nodes with [text] in the window of the places: with the sheet open, the bar behind it can say the same. */
    private fun besideThePlaces(text: String): List<Int> {
        val window = rule.onAllNodesWithTag(Ids.CHANGE_PICK)[0].fetchSemanticsNode().root
        val nodes = rule.onAllNodesWithText(text, substring = true, useUnmergedTree = true).fetchSemanticsNodes()
        return nodes.indices.filter { nodes[it].root === window }
    }

    private fun sayError(text: String) = rule.onAllNodesWithText(text, substring = true, useUnmergedTree = true)[besideThePlaces(text).single()]

    private fun colourOf(text: String): Color {
        val out = mutableListOf<TextLayoutResult>()
        sayError(text).performSemanticsAction(SemanticsActions.GetTextLayoutResult) { it(out) }
        return out.single().layoutInput.style.color
    }

    /** Shown for a pick or a field of [changeIn] in both places: once, in the error colour, and in view. */
    private fun changeSays(sheet: Boolean, shown: String, error: Color) {
        val where = "\"$shown\" ${if (sheet) "in the sheet" else "on Pay from"}"
        rule.waitUntil(WAIT_MS) { besideThePlaces(shown).isNotEmpty() }
        assertEquals("$where, once", 1, besideThePlaces(shown).size)
        assertEquals(where, error, colourOf(shown))
    }

    private fun isAnnounced(text: String) = sayError(text).fetchSemanticsNode().config.getOrNull(SemanticsProperties.LiveRegion) == LiveRegionMode.Polite
    private fun fieldIsRed() = SemanticsProperties.Error in rule.onNodeWithTag(Ids.CHANGE_ADDRESS_FIELD).fetchSemanticsNode().config

    @Test fun aRefusedPlaceForTheChangeSaysWhyUnderTheList() {
        var error = Color.Unspecified
        rule.setContent { GraffitoTheme { error = MaterialTheme.colorScheme.error; views?.let { GraffitoContent(it, sent::add, { i -> inputs.add(i); 0L }) } } }
        for (sheet in listOf(false, true)) for ((pick, said, words) in listOf(Triple("notebook", EXTERNAL_CHANGE, walletPays(payingWallet().label)), Triple("wallet:aa", OWN_CHANGE, NOTEBOOK_PAYS))) {
            views = changeIn(sheet, pick, "")
            rule.waitUntil(WAIT_MS) { count(Ids.CHANGE_PICK) > 0 && containing("pays this note") + onText(EXTERNAL_CHANGE) + onText(OWN_CHANGE) == 0 }
            // The tap on the refused place, then what the shell answers: the reason comes into view by itself.
            rule.onAllNodesWithTag(Ids.CHANGE_PICK)[0].performScrollTo().settledClick(rule)
            views = changeIn(sheet, pick, said)
            changeSays(sheet, words, error)
            assertEquals("said once", 0, besideThePlaces(said).size)
            rule.waitForIdle()
            sayError(words).assertIsDisplayed()
            assertTrue("announced", isAnnounced(words))
            assertEquals("no address to paste", 0, containing(PASTE_AGAIN))
            assertEquals(0, count(Ids.CHANGE_ADDRESS_FIELD))
        }
    }

    @Test fun onlyAnAddressThatIsNotOneTurnsTheFieldRed() {
        var error = Color.Unspecified
        rule.setContent { GraffitoTheme { error = MaterialTheme.colorScheme.error; views?.let { GraffitoContent(it, sent::add, { i -> inputs.add(i); 0L }) } } }
        for (sheet in listOf(false, true)) {
            views = changeIn(sheet, "custom", "")
            rule.waitUntil(WAIT_MS) { count(Ids.CHANGE_ADDRESS_FIELD) == 1 }
            assertFalse(fieldIsRed())
            for (invalid in listOf("Not a valid regtest address.", "not a valid regtest address")) {
                views = changeIn(sheet, "custom", invalid, "bcrt1pnotanaddress")
                changeSays(sheet, NOT_AN_ADDRESS, error)
                assertTrue("red for \"$invalid\"", fieldIsRed())
                assertFalse("the red field is what is read out, not the line as well", isAnnounced(NOT_AN_ADDRESS))
            }
            // A good address, which a watch-only notebook cannot use.
            views = changeIn(sheet, "custom", WATCH_CHANGE, GOOD_ADDRESS)
            changeSays(sheet, WATCH_ONLY_PAYS, error)
            assertFalse("nothing is wrong with the address", fieldIsRed())
            assertTrue("announced", isAnnounced(WATCH_ONLY_PAYS))
            assertEquals(0, containing(PASTE_AGAIN))
        }
    }

    @Test fun theChangeSheetHasThePlacesOfPayFrom() {
        fun rows() = rule.onAllNodesWithTag(Ids.CHANGE_PICK).fetchSemanticsNodes().map { n -> n.config[SemanticsProperties.Text].map { it.text } }
        val payFrom = fixture("pay-from")
        val wallets = payFrom.ui.fundingWallets
        assertTrue("an external wallet to offer", wallets.isNotEmpty())
        for (spending in listOf(false, true)) {
            // Several pay, so no place is left out.
            fun same(v: ScreenViews) = v.copy(ui = v.ui.copy(spendingCapable = spending, spendingEnabled = spending, fundingWallets = wallets, mixedLinkageHint = true,
                payFrom = "wallet:${wallets[0].id}", fundExternal = true, fundingReady = true, changeChoice = "notebook"), change = payFrom.change)
            val here = same(payFrom)
            if (views == null) show(here) else views = here
            rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.PAY_FROM)) == 1 && count(Ids.screen(Route.COMPOSE)) == 0 }
            val listed = rows()
            views = same(withSheet("change"))
            rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.PAY_FROM)) == 0 && count(Ids.CHANGE_PICK) > 0 }
            assertEquals(listed, rows())
            val names = (if (spending) listOf("Spending wallet") else emptyList()) + "Back to your notebook (default)" + wallets.map { "Back to ${it.label}" } + "Custom address…"
            assertEquals(names, listed.map { row -> row.firstOrNull { it in names } })
            // Every row picks its own place, in both.
            val keys = (if (spending) listOf("spending") else emptyList()) + "notebook" + wallets.map { "wallet:${it.id}" } + "custom"
            fun tapEachRow() {
                sent.clear()
                for (i in keys.indices) rule.onAllNodesWithTag(Ids.CHANGE_PICK)[i].performScrollTo().settledClick(rule)
                assertEquals(keys.map<String, Action> { Action.Change(ChangeAction.ChangePick(it)) }, sent)
            }
            tapEachRow()
            views = here
            rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.PAY_FROM)) == 1 && count(Ids.screen(Route.COMPOSE)) == 0 }
            tapEachRow()
        }
    }

    @Test fun changeLeavesOutThePlacesThePayerAlwaysRefuses() {
        val from = fixture("pay-from")
        val (aa, bb) = from.ui.fundingWallets
        assertTrue("the first wallet is the one in use", aa.active && !bb.active)
        val notebook = "Back to your notebook"
        val toAa = "Back to ${aa.label}"
        val toBb = "Back to ${bb.label}"
        val names = listOf("Spending wallet", notebook, toAa, toBb, "Custom address…")
        class Case(val payFrom: String, val pick: String, val listed: List<String>, val mixed: Boolean = false, val watchOnly: Boolean = false)
        val cases = listOf(
            Case("notebook", "notebook", listOf(notebook, "Custom address…")),
            Case("spending", "spending", listOf("Spending wallet", "Custom address…")),
            Case("wallet:${aa.id}", "wallet:${aa.id}", listOf(toAa, "Custom address…")),
            Case("notebook", "notebook", listOf(notebook), watchOnly = true),
            // Picked now, so it stays, and the reason under the list has its row.
            Case("notebook", "wallet:${bb.id}", listOf(notebook, toBb, "Custom address…")),
            Case("notebook", "custom", listOf(notebook, "Custom address…"), watchOnly = true),
            // Several pay, or a wallet that the shell does not have in use: nothing is certain.
            Case("notebook", "notebook", names, mixed = true),
            Case("wallet:${bb.id}", "wallet:${bb.id}", names),
        )
        fun rows() = rule.onAllNodesWithTag(Ids.CHANGE_PICK).fetchSemanticsNodes().map { n -> n.config[SemanticsProperties.Text].first().text.removeSuffix(" (default)") }
        for (sheet in listOf(false, true)) for (c in cases) {
            val v = if (sheet) withSheet("change") else from
            val shown = v.copy(
                ui = v.ui.copy(spendingCapable = true, spendingEnabled = true, fundingWallets = listOf(aa, bb), payFrom = c.payFrom, fundExternal = c.payFrom.startsWith("wallet:"), fundingReady = true,
                    mixedLinkageHint = c.mixed, watchOnly = c.watchOnly, changeChoice = c.pick, spendEnough = true, status = ""),
                change = v.change.copy(changeError = ""),
            )
            if (views == null) show(shown) else views = shown
            val route = if (sheet) Route.COMPOSE else Route.PAY_FROM
            rule.waitUntil(WAIT_MS) { count(Ids.screen(route)) == 1 && count(Ids.screen(if (sheet) Route.PAY_FROM else Route.COMPOSE)) == 0 && count(Ids.CHANGE_PICK) > 0 }
            rule.waitForIdle()
            assertEquals("${c.payFrom} pays, ${c.pick} picked, mixed ${c.mixed}, watch-only ${c.watchOnly}, sheet $sheet", c.listed, rows())
        }
    }

    @Test fun theOptionsHaveOneRowForPayFromAndChange() {
        val n = notebookCompose()
        val v = n.copy(compose = n.compose.copy(cardOpen = true, pillPayfrom = "Notebook"))
        show(v)
        rule.waitUntil(WAIT_MS) { optionRows("Pay from") == 1 }
        assertEquals("no row of its own", 0, optionRows("Change"))
        assertEquals("the row says both", 1, containing("Notebook\nLeftover: back to your notebook"))
        optionRow("Pay from").performScrollTo().settledClick(rule)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.CardRow("payfrom"))), sent)
        // Paid by an external wallet: the sheet has no such payer to choose, so the row opens the coins.
        sent.clear(); inputs.clear()
        views = v.copy(ui = v.ui.copy(payFrom = "wallet:aa", fundExternal = true, fundingReady = true), compose = v.compose.copy(payfromSourceLabel = "Cold wallet"))
        rule.waitUntil(WAIT_MS) { containing("Cold wallet\nLeftover: back to your notebook") == 1 }
        optionRow("Pay from").performScrollTo().settledClick(rule)
        assertEquals("the options are not open again on the way back", listOf<ViewInput>(ViewInput.CardOpen(false)), inputs)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.OpenFundingScreen)), sent)
    }

    @Test fun theChangeRowOfTheSheetOpensPayFromAtItsLastSectionOnce() {
        val v = notebookCompose()
        show(v.copy(compose = v.compose.copy(sheetKind = "payfrom")))
        rule.waitUntil(WAIT_MS) { onText("Change where the leftover goes…") == 1 }
        rule.onNodeWithText("Change where the leftover goes…").settledClick(rule)
        assertEquals(listOf<ViewInput>(ViewInput.SheetKind("")), inputs)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.OpenFundingScreen)), sent)
        val payFrom = fixture("pay-from")
        views = payFrom
        rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.PAY_FROM)) == 1 && count(Ids.screen(Route.COMPOSE)) == 0 }
        changeHeading().assertIsDisplayed()
        // Shown once: back from the external wallets it starts at the sources again.
        views = payFrom.copy(ui = payFrom.ui.copy(screen = Route.FUNDING_WALLETS))
        rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.PAY_FROM)) == 0 }
        views = payFrom
        rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.FUNDING_WALLETS)) == 0 }
        firstSource().assertIsDisplayed()
    }

    /** The sheet has the places already, so its way to Pay from is for who pays: the sources, not Change. */
    @Test fun theChangeSheetOpensPayFromAtItsSources() {
        show(withSheet("change"))
        rule.waitUntil(WAIT_MS) { onText("Choose who pays…") == 1 }
        assertEquals(0, onText("More options…"))
        rule.onNodeWithText("Choose who pays…").performScrollTo().settledClick(rule)
        assertEquals(listOf<ViewInput>(ViewInput.SheetKind("")), inputs)
        assertEquals(listOf<Action>(Action.Compose(ComposeAction.OpenFundingScreen)), sent)
        // Opened at Change it would go down to this field.
        views = payFromCustom()
        rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.PAY_FROM)) == 1 && count(Ids.screen(Route.COMPOSE)) == 0 }
        rule.waitForIdle()
        firstSource().assertIsDisplayed()
        rule.onNodeWithTag(Ids.CHANGE_ADDRESS_FIELD).assertIsNotDisplayed()
    }

    @Test fun bothRoutesDrawOnePayFromAndBackIsTheShells() {
        for ((name, route) in listOf("pay-from" to Route.PAY_FROM, "change" to Route.CHANGE)) {
            val v = fixture(name)
            if (views == null) show(v) else views = v
            rule.waitUntil(WAIT_MS) { count(Ids.screen(route)) == 1 && onText("Pay from") == 1 }
            if (route == Route.CHANGE) changeHeading().assertIsDisplayed() else firstSource().assertIsDisplayed()
            // The other end is there too.
            firstSource().performScrollTo().assertIsDisplayed()
            changeHeading().performScrollTo().assertIsDisplayed()
            // A row for each external wallet, the notebook and a custom address, and the spending wallet when it is on.
            val spending = if (v.ui.spendingCapable && v.ui.spendingEnabled) 1 else 0
            assertEquals(v.ui.fundingWallets.size + 2 + spending, count(Ids.CHANGE_PICK))
            assertEquals("the default is marked", 1, onText("Back to your notebook (default)"))
            sent.clear()
            tap(Ids.NAV_BACK)
            assertEquals(listOf<Action>(Action.Ui(UiAction.NavBack)), sent)
        }
    }

    @Test fun aCustomAddressDoesNotTakePayFromAwayFromItsSources() {
        show(payFromCustom())
        rule.waitUntil(WAIT_MS) { count(Ids.CHANGE_ADDRESS_FIELD) == 1 }
        firstSource().assertIsDisplayed()
        rule.onNodeWithTag(Ids.CHANGE_ADDRESS_FIELD).assertIsNotDisplayed()
    }

    @Test fun theCustomAddressAndItsErrorComeIntoViewInTheLargestFont() {
        val v = fixture("pay-from")
        views = v
        rule.setContent {
            androidx.compose.runtime.CompositionLocalProvider(LocalDensity provides Density(LocalDensity.current.density, 2.0f)) {
                GraffitoTheme { GraffitoContent(views!!, sent::add, { inputs.add(it); 0L }) }
            }
        }
        val custom = rule.onNode(hasTestTag(Ids.CHANGE_PICK) and hasText("Custom address…"))
        custom.performScrollTo().settledClick(rule)
        assertEquals(listOf<Action>(Action.Change(ChangeAction.ChangePick("custom"))), sent)
        custom.assertHeightIsAtLeast(48.dp)
        views = payFromCustom(error = "")
        rule.waitUntil(WAIT_MS) { count(Ids.CHANGE_ADDRESS_FIELD) == 1 }
        rule.waitForIdle()
        rule.onNodeWithTag(Ids.CHANGE_ADDRESS_FIELD).assertIsDisplayed()
        views = payFromCustom()
        rule.waitUntil(WAIT_MS) { onText(NOT_AN_ADDRESS) == 1 }
        rule.waitForIdle()
        rule.onNodeWithText(NOT_AN_ADDRESS).assertIsDisplayed()
    }

    @Test fun externalWalletsComeBackToPayFrom() {
        show(fixture("pay-from"))
        tap(Ids.OPEN_FUNDING)
        assertEquals(listOf<ViewInput>(ViewInput.FundingReturn(Route.PAY_FROM)), inputs)
        assertEquals(listOf<Action>(Action.Ui(UiAction.OpenFunding)), sent)
    }

    @Test fun anErrorOfAFieldNotInUseDoesNotMoveThePage() {
        show(payFromCustom(error = ""))
        rule.waitUntil(WAIT_MS) { count(Ids.CHANGE_ADDRESS_FIELD) == 1 }
        fun top() = firstSource().fetchSemanticsNode().positionInRoot.y
        fun staysAt(y: Float, error: String) {
            views = payFromCustom(error)
            rule.waitForIdle()
            assertEquals("the page moved for \"$error\"", y, top(), 0.5f)
        }
        val start = top()
        staysAt(start, "Not a valid regtest address.")
        staysAt(start, "")
        // In use, and then something above it is tapped: the field may keep the focus, but the user is there now.
        rule.onNodeWithTag(Ids.CHANGE_ADDRESS_FIELD).settledClick(rule)
        firstSource().settledClick(rule)
        firstSource().performScrollTo()
        rule.waitForIdle()
        val used = top()
        staysAt(used, "Not a valid regtest address.")
        // In use again, but an error that goes away is nothing to scroll to.
        rule.onNodeWithTag(Ids.CHANGE_ADDRESS_FIELD).performScrollTo().performTextReplacement("bcrt1p")
        firstSource().performScrollTo()
        rule.waitForIdle()
        staysAt(top(), "")
    }

    /** The shell may not open Pay from (a cancelled unlock). The wish for its last section must not wait for the next visit. */
    @Test fun anOpenThatCameToNothingDoesNotDecideWhereTheNextOneStarts() {
        val v = notebookCompose()
        fun sheet() = v.copy(compose = v.compose.copy(sheetKind = "payfrom"))
        show(sheet())
        for (leave in listOf(false, true)) {
            views = sheet()
            rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.COMPOSE)) == 1 && onText("Change where the leftover goes…") == 1 }
            rule.onNodeWithText("Change where the leftover goes…").settledClick(rule)
            assertEquals(Action.Compose(ComposeAction.OpenFundingScreen), sent.last())
            // Still on Compose. Then the way to the coins, or another screen first.
            if (leave) {
                views = fixture("settings")
                rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.SETTINGS)) == 1 && count(Ids.screen(Route.COMPOSE)) == 0 }
            } else {
                tap(Ids.OPEN_FUNDING_SCREEN)
            }
            views = fixture("pay-from")
            rule.waitUntil(WAIT_MS) { count(Ids.screen(Route.PAY_FROM)) == 1 && count(Ids.screen(Route.COMPOSE)) + count(Ids.screen(Route.SETTINGS)) == 0 }
            rule.waitForIdle()
            firstSource().assertIsDisplayed()
        }
    }

    @Test fun thePayFromRowSaysWhichHalfWasChangedForThisNote() {
        val n = notebookCompose()
        show(n)
        val mark = " · changed for this note"
        for (payer in listOf(false, true)) for (place in listOf(false, true)) {
            views = n.copy(compose = n.compose.copy(cardOpen = true, pillPayfrom = "Notebook", ovPayfrom = payer, ovChange = place))
            val text = "Notebook" + (if (payer) mark else "") + "\nLeftover: back to your notebook" + (if (place) mark else "")
            rule.waitUntil(WAIT_MS) { onText(text) == 1 }
        }
        // An external wallet by its name.
        val w = n.ui.fundingWallets.first()
        views = n.copy(ui = n.ui.copy(changeChoice = "wallet:${w.id}"), compose = n.compose.copy(cardOpen = true, pillPayfrom = "Notebook", ovPayfrom = false, ovChange = true))
        rule.waitUntil(WAIT_MS) { onText("Notebook\nLeftover: back to ${w.label}$mark") == 1 }
    }

    /** It saves the payer only (`on_compose_sheet_done`), so it stands with the payers, above the ways to other things. */
    @Test fun thePayFromSheetHasTheDefaultRightUnderThePayers() {
        show(withSheet("payfrom"))
        rule.waitUntil(WAIT_MS) { onText("Make this my default") == 1 }
        fun top(n: androidx.compose.ui.test.SemanticsNodeInteraction) = n.fetchSemanticsNode().boundsInRoot.top
        val payers = rule.onAllNodesWithTag(Ids.SET_PAY_FROM)
        val own = top(rule.onNodeWithText("Make this my default"))
        assertTrue(top(payers.onLast()) < own)
        assertTrue(own < top(rule.onNodeWithText("Manage coins and sources…")))
        assertTrue(top(rule.onNodeWithText("Manage coins and sources…")) < top(rule.onNodeWithText("Change where the leftover goes…")))
        rule.onNodeWithText("Make this my default").settledClick(rule)
        assertEquals(listOf<ViewInput>(ViewInput.PromoteDefault(true)), inputs)
    }

    @Test fun eachPlaceForTheLeftoverHasOneShortLine() {
        val v = fixture("pay-from")
        val wallets = v.ui.fundingWallets.take(2)
        assertEquals("two wallets to compare", 2, wallets.size)
        val shown = v.copy(
            ui = v.ui.copy(spendingCapable = true, spendingEnabled = true, fundingWallets = listOf(wallets[0].copy(changeAddr = "bcrt1p3qkhfe…uhk7"), wallets[1].copy(changeAddr = ""))),
            change = v.change.copy(changeSpendingLine = "bcrt1q8c6fab…w9ds · change #3"),
        )
        show(shown)
        fun row(title: String, line: String) = rule.onNode(hasTestTag(Ids.CHANGE_PICK) and hasText(title) and hasText(line)).assertExists()
        row("Spending wallet", "New address bcrt1q8c6fab…w9ds, keeps your funds unlinked.")
        row("Back to your notebook (default)", "The leftover returns to this notebook.")
        row("Back to ${wallets[0].label}", "New address bcrt1p3qkhfe…uhk7")
        row("Back to ${wallets[1].label}", "The leftover returns to this wallet.")
        views = shown.copy(change = shown.change.copy(changeSpendingLine = ""))
        rule.waitForIdle()
        row("Spending wallet", "A new address keeps your funds unlinked.")
    }
}
