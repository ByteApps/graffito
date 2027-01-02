package com.byteapps.graffito

import android.content.ClipData
import android.content.ClipboardManager
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsNotSelected
import androidx.compose.ui.test.assertIsSelected
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAnswer
import uniffi.graffito_shell.NbkAsk
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.ShellTab
import uniffi.graffito_shell.UiAction

/** "Close notebook" and "Bitcoin" at the largest font: what is shown of a sum, what each button sends, and that what is typed stays in memory. */
class NbkCloseScreensTest : NbkLargeFontTest() {
    /** A phrase that belongs to nobody: the first vector of BIP-39. */
    private val phrase = "abandon ".repeat(11) + "about"

    private fun has(text: String) {
        if (text.isNotEmpty()) assertTrue("missing: $text", rule.onAllNodes(hasText(text), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
    }

    private fun hasNot(text: String) = assertEquals("there: $text", 0, rule.onAllNodes(hasText(text, substring = true), useUnmergedTree = true).fetchSemanticsNodes().size)

    private fun node(t: String): SemanticsNodeInteraction = rule.onNodeWithTag(t)

    private fun inField(): String = node(Ids.NBK_CLOSE_ADDRESS).fetchSemanticsNode().config[SemanticsProperties.EditableText].text

    private val back = Action.Ui(UiAction.NavBack)

    /** The amount is one piece: one line, not cut off. */
    private fun isWhole(text: String, inTag: String) {
        val found = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
        val amount = rule.onNode(hasText(text) and hasAnyAncestor(tag(inTag)), useUnmergedTree = true).fetchSemanticsNode()
        amount.config[SemanticsActions.GetTextLayoutResult].action!!(found)
        assertEquals("$text is broken", 1, found.single().lineCount)
        val drawn = found.single().getLineRight(0) - found.single().getLineLeft(0)
        assertTrue("$text is cut off, $drawn in ${amount.size}", drawn <= amount.size.width + 1f)
    }

    // --- closing ---

    @Test fun closingIsReviewed() {
        val v = launch("nbk-close")
        val c = v.cards.close
        for (fact in listOf(c.title, c.intro, c.staysDetail, c.arrivingText, c.contactsText)) has(fact)
        for ((n, line) in c.lines.withIndex()) isWhole(line.amount, Ids.nbkCostLine(n))
        has(c.stays.text.substringBeforeLast(" · "))
        node(Ids.nbkCloseTo(1u)).assertIsSelected()
        node(Ids.nbkCloseTo(2u)).assertIsNotSelected()
        assertEquals("no field for an address that nobody asked for", 0, s.count(Ids.NBK_CLOSE_ADDRESS))
        s.tap(tag(Ids.nbkCloseTo(1u)))
        s.tap(tag(Ids.nbkCloseTo(2u)), NbkAction.CloseToNotebook(2u))
        s.tap(tag(Ids.NBK_CLOSE_TO_ADDRESS), NbkAction.CloseToAddress(RedactedSecret("")))
        assertLastIsFree(hasText(c.contactsText))
        // Once, however often it is tapped.
        s.clear()
        node(Ids.NBK_REVIEW_CLOSE).performTouchInput { doubleClick() }
        rule.waitForIdle()
        assertEquals(listOf<Action>(Action.Nbk(NbkAction.ReviewClose)), s.actions())
        s.tapSending(tag(Ids.NAV_BACK), back)
        // A page that leaves sends nothing.
        launch(v)
        s.show(v.copy(leaving = true))
        s.clear()
        node(Ids.NBK_REVIEW_CLOSE).performTouchInput { doubleClick() }
        rule.waitForIdle()
        assertTrue("${s.actions()}", s.actions().isEmpty())
    }

    /** What stays behind, and what waits, is said, and every amount is whole also where it is long. */
    @Test fun whatStaysBehindIsSaid() {
        for (name in listOf("nbk-close-waiting", "nbk-close-long")) {
            val c = launch(name).cards.close
            has(c.waitingText); has(c.staysDetail)
            for (choice in c.notebooks) s.reach(tag(Ids.nbkCloseTo(choice.number)))
            assertLastIsFree(hasText(c.contactsText))
            if (name == "nbk-close-waiting") for ((n, line) in c.lines.withIndex()) isWhole(line.amount, Ids.nbkCostLine(n))
            node(Ids.NBK_REVIEW_CLOSE).assertIsEnabled()
        }
    }

    /** Whatever blocks it: the button is off, beside it stands what to do, and the notice has the way out. */
    @Test fun whatBlocksClosingIsSaid() {
        for ((name, want) in listOf(
            "not-chosen" to null, "nothing-known" to null, "only-address" to null,
            "wait-for-a-block" to NbkAction.Refresh, "no-bitcoin" to NbkAction.Refresh, "search-first" to NbkAction.SearchAgain(0u),
        )) {
            val c = launch("nbk-close-$name").cards.close
            node(Ids.NBK_REVIEW_CLOSE).assertIsNotEnabled()
            assertTrue(name, c.refusedShort.isNotEmpty())
            rule.onNode(tag(Ids.NBK_REFUSED) and hasText(c.refusedShort)).assertIsDisplayed()
            assertEquals("$name: an amount before the server said it", null, c.fee)
            if (want == null) assertEquals(name, 0, rule.onAllNodes(hasText("Try again") or hasText("Search again")).fetchSemanticsNodes().size)
            else { has(c.refusedNotice.title); has(c.refusedNotice.text); s.tap(hasText(c.refusedNotice.button), want) }
        }
        // What helps is on the page of the notebook: the way there stands where the review was.
        val waits = launch("nbk-close-waits").cards.close
        has(waits.refusedNotice.title); has(waits.refusedNotice.text); has(waits.refusedShort)
        assertEquals(0, rule.onAllNodes(tag(Ids.NBK_REVIEW_CLOSE)).fetchSemanticsNodes().size)
        assertEquals("a choice that changes nothing", 0, s.count(Ids.NBK_COST) + s.count(Ids.NBK_CLOSE_TO_ADDRESS) + s.count(Ids.nbkCloseTo(1u)))
        s.tapSending(tag(Ids.NBK_GO_BACK), back)
        // These can be tried all the same: the review is of the step that comes first, or what failed is over by now.
        for (name in listOf("join-first", "server-missing")) {
            val c = launch("nbk-close-$name").cards.close
            has(c.refusedShort)
            s.tap(tag(Ids.NBK_REVIEW_CLOSE), NbkAction.ReviewClose)
        }
        // With one choice it is made, and its field is there.
        launch("nbk-close-only-address")
        node(Ids.NBK_CLOSE_TO_ADDRESS).assertIsSelected()
        assertEquals("", inField())
        // While the shell works nothing is missing, and the button is off.
        for ((name, line) in listOf("preparing" to "Preparing…", "join-preparing" to "Preparing…", "estimating" to "Asking what closing costs…")) {
            val c = launch("nbk-close-$name").cards.close
            rule.onNode(tag(Ids.NBK_REVIEW_CLOSE) and hasText(c.reviewButton)).assertIsNotEnabled()
            rule.onNode(tag(Ids.NBK_REFUSED) and hasText(line)).assertIsDisplayed()
            assertEquals("$name: said twice", 1, rule.onAllNodes(hasText(line), useUnmergedTree = true).fetchSemanticsNodes().size)
            assertEquals(name, "Review", c.reviewButton)
            assertEquals("$name: the way back instead of the work", 0, s.count(Ids.NBK_GO_BACK))
        }
        val locked = launch("nbk-close-locked")
        assertEquals(0, s.count(Ids.NBK_REVIEW_CLOSE) + s.count(Ids.NBK_COST))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
        assertEquals(NbkWayOut.UNLOCK, locked.cards.close.refusedNotice.wayOut)
    }

    /** A lost payment that could still arrive is asked about before another is made, and "not now" makes none. */
    @Test fun aLostPaymentIsAskedAbout() {
        val v = launch("nbk-close-pay-again")
        val question = v.cards.close.payAgain
        has(question.text)
        for ((n, answer) in question.answers.withIndex()) {
            launch(v)
            s.tap(tag(Ids.nbkAnswer(n)), NbkAction.Answer("", NbkAsk.PAY_AGAIN, answer.answer))
        }
        assertEquals(setOf(NbkAnswer.NOT_NOW, NbkAnswer.PAY_AGAIN), question.answers.map { it.answer }.toSet())
        launch(v)
        s.clear()
        TestEnv.systemBack()
        rule.waitUntil(WAIT_MS) { s.actions().isNotEmpty() }
        assertEquals(listOf<Action>(Action.Nbk(NbkAction.Answer("", NbkAsk.PAY_AGAIN, NbkAnswer.NOT_NOW))), s.actions())
    }

    @Test fun anAddressIsTypedOrPasted() {
        val v = launch("nbk-close-address")
        assertEquals("the shell's address stands there", v.cards.close.address.reveal(), inField())
        val empty = v.close { it.copy(address = RedactedSecret("")) }
        launch(empty)
        s.clear()
        node(Ids.NBK_CLOSE_ADDRESS).performTextInput("bcrt1qx")
        rule.waitForIdle()
        assertEquals(listOf<Action>(Action.Nbk(NbkAction.CloseToAddress(RedactedSecret("bcrt1qx")))), s.actions())
        launch(empty)
        val clipboard = InstrumentationRegistry.getInstrumentation().targetContext.getSystemService(ClipboardManager::class.java)
        InstrumentationRegistry.getInstrumentation().runOnMainSync { clipboard.setPrimaryClip(ClipData.newPlainText("", " bcrt1qpasted ")) }
        s.tap(hasText("Paste"), NbkAction.CloseToAddress(RedactedSecret("bcrt1qpasted")))
        assertEquals("what is pasted can be compared", "bcrt1qpasted", inField())
        InstrumentationRegistry.getInstrumentation().runOnMainSync { clipboard.clearPrimaryClip() }
        s.tap(hasText("Paste"))
        has("Nothing to paste. Copy the address first.")
        val bad = launch("nbk-close-bad-address").cards.close
        has(bad.refusedNotice.text); has(bad.refusedShort)
        node(Ids.NBK_REVIEW_CLOSE).assertIsNotEnabled()
    }

    /** A phrase by mistake: it is not in what Android saves, and a lock, another choice and a page that leaves take it away. */
    @Test fun whatIsTypedIsOnlyInMemory() {
        val v = s.fixture("nbk-close-address").close { it.copy(address = RedactedSecret("")) }
        launch(v)
        node(Ids.NBK_CLOSE_ADDRESS).performTextInput(phrase)
        assertEquals("it was typed", phrase, inField())
        val saved = s.rotate()
        assertFalse("the text is saved", phrase in saved)
        assertEquals("", inField())
        for (without in listOf(s.fixture("nbk-close-locked"), s.fixture("nbk-close"), v.copy(leaving = true))) {
            node(Ids.NBK_CLOSE_ADDRESS).performTextInput(phrase)
            s.show(without)
            hasNot(phrase)
            s.show(v)
            assertEquals("", inField())
        }
    }

    /** The app is left: the field is empty before a lock is heard of. */
    @Test fun leavingTheAppEmptiesTheField() {
        launch(s.fixture("nbk-close-address").close { it.copy(address = RedactedSecret("")) })
        node(Ids.NBK_CLOSE_ADDRESS).performTextInput(phrase)
        assertEquals("it was typed", phrase, inField())
        s.leaveTheApp()
        assertEquals("", inField())
        hasNot(phrase)
    }

    /** Kept out of screenshots and of autofill whatever was chosen: a key can be pasted into it. */
    @Test fun closingIsSecret() {
        for (name in listOf("nbk-close", "nbk-close-address", "nbk-close-locked")) {
            s.launch(s.fixture(name), blocking = true) { it.screenWidthDp == 360 }
            assertTrue(name, s.isSecure())
            val root = (rule.onNodeWithTag(Ids.NAV_BACK).fetchSemanticsNode().root as android.view.View).rootView
            assertEquals(name, android.view.View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS, root.importantForAutofill)
        }
    }

    // --- the bitcoin of all notebooks ---

    @Test fun theSumOfAllNotebooks() {
        val b = launch("nbk-bitcoin").cards.bitcoin
        isWhole(b.totalLine.substringAfter(": "), Ids.NBK_TOTAL)
        for (row in b.rows) s.tap(tag(Ids.nbkBitcoinRow(row.number)) and hasText(row.line.substringAfter(": ")), NbkAction.Open(row.number))
        assertLastIsFree(tag(Ids.nbkBitcoinRow(b.rows.last().number)))
        s.tapSending(tag(Ids.NAV_BACK), back)
        val long = launch("nbk-bitcoin-long").cards.bitcoin
        isWhole(long.totalLine.substringAfter(": "), Ids.NBK_TOTAL)
        for (row in long.rows) {
            s.reach(tag(Ids.nbkBitcoinRow(row.number)))
            isWhole(row.line.substringAfter(": "), Ids.nbkBitcoinRow(row.number))
        }
        has(launch("nbk-bitcoin-empty").cards.bitcoin.emptyText)
    }

    /** Where something is not known there is no sum: that is said, with why, and with what helps. */
    @Test fun anUnknownSumIsSaid() {
        val settings = Action.Ui(UiAction.SelectTab(ShellTab.SETTINGS))
        for ((name, want) in listOf(
            "not-known" to Action.Nbk(NbkAction.AllBitcoin), "unreachable" to Action.Nbk(NbkAction.AllBitcoin), "not-asked" to Action.Nbk(NbkAction.AllBitcoin),
            "more" to Action.Nbk(NbkAction.LookFurther), "locked" to Action.Nbk(NbkAction.Unlock), "searching" to null, "first-search" to null, "end-not-seen" to settings, "none-found" to settings,
        )) {
            val b = launch("nbk-bitcoin-$name").cards.bitcoin
            assertEquals(name, null, b.total)
            rule.onNode(hasText("Not known yet") and hasAnyAncestor(tag(Ids.NBK_TOTAL)), useUnmergedTree = true).assertIsDisplayed()
            hasNot("No notebooks yet")
            s.reach(tag(Ids.NBK_STATUS))
            has(b.notice.title); has(b.notice.text)
            if (want == null) assertEquals(name, "", b.notice.button) else s.tapSending(hasText(b.notice.button), want)
            for (row in b.rows) {
                s.reach(tag(Ids.nbkBitcoinRow(row.number)))
                assertTrue("$name: ${row.line}", row.isSure || row.line == "Not known yet" || row.line.startsWith("Last seen: "))
                has(row.line.substringAfter(": "))
            }
        }
    }

    @Test fun theListLeadsToTheBitcoinOfAll() {
        launch("nbk-list")
        s.tap(tag(Ids.NBK_ALL_BITCOIN), NbkAction.AllBitcoin)
    }
}
