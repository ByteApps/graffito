package com.byteapps.graffito

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAnswer
import uniffi.graffito_shell.NbkAsk
import uniffi.graffito_shell.NbkFeeSpeed
import uniffi.graffito_shell.NbkTextFrom
import uniffi.graffito_shell.UiAction

/** "Review", "Sent" and "Speed up" at the largest font: every fact is there, and a note is sent once. */
class NbkReviewScreenTest : NbkLargeFontTest() {
    private fun has(text: String) {
        if (text.isNotEmpty()) assertTrue("missing: $text", rule.onAllNodes(hasText(text), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
    }

    private fun sends(vararg want: NbkAction, act: () -> Unit) {
        s.clear()
        act()
        rule.waitForIdle()
        assertEquals(want.map { Action.Nbk(it) }, s.actions())
    }

    @Test fun aDoubleTapSendsOnce() {
        val v = launch("nbk-review")
        sends(NbkAction.Send(v.review.id)) { rule.onNodeWithTag(Ids.NBK_SEND).performTouchInput { doubleClick() } }
        // It goes on sending: no tap is taken, also not after a new view of the same review.
        rule.onNodeWithTag(Ids.NBK_SEND).assertIsNotEnabled()
        s.show(v.copy(review = v.review.copy(detailsLine = "1 in, 5 out")))
        rule.onNodeWithTag(Ids.NBK_SEND).assertIsNotEnabled()
        // Another review is another note.
        s.show(v.copy(review = v.review.copy(id = "ab".repeat(32))))
        s.tap(tag(Ids.NBK_SEND), NbkAction.Send("ab".repeat(32)))
    }

    @Test fun aRotationDoesNotSendAgain() {
        val v = launch("nbk-review")
        s.tap(tag(Ids.NBK_SEND), NbkAction.Send(v.review.id))
        s.clear()
        val saved = s.rotate()
        assertTrue("which review was sent is saved", v.review.id in saved)
        assertTrue("the text is saved", v.review.text.reveal() !in saved)
        rule.onNodeWithTag(Ids.NBK_SEND).assertIsNotEnabled()
        rule.onNodeWithTag(Ids.NBK_SEND).performTouchInput { doubleClick() }
        assertTrue("${s.actions()}", s.actions().isEmpty())
    }

    @Test fun everyFactIsThere() {
        for (name in listOf(
            "", "-first", "-public", "-public-nobody", "-myself", "-password", "-brings-card", "-waits-own", "-waits-others", "-new-chain", "-locked-until",
            "-send-again", "-higher-fee", "-stays", "-text-not-shown", "-long",
        )) {
            val v = launch("nbk-review$name")
            val r = v.review
            rule.onNodeWithText(r.sendButton).assertIsDisplayed()
            for (fact in listOf(r.ofText, r.whatLine, r.whatText, r.whatDetail, r.textLabel, r.text.reveal(), r.textMissing, r.permanent, r.firstNote.text, r.bringsCardText, r.stays.text, r.afterText, r.detailsLine)) has(fact)
            for (line in r.costs.lines) { has(line.label); has(line.amount); has(line.detail) }
            for (warning in r.warnings) { has(warning.title); has(warning.text) }
            s.press(tag(Ids.NBK_DETAILS))
            for (out in r.outputs) has(out.line)
            assertEquals(r.inputs.size, r.inputs.indices.sumOf { s.count(Ids.nbkInput(it)) })
            assertLastIsFree(hasText(r.id))
        }
        s.tapSending(tag(Ids.NAV_BACK), Action.Ui(UiAction.NavBack))
    }

    /** The first screen, without a scroll, names the first warning, and all of them stand before what is sent. */
    @Test fun warningsComeFirst() {
        for (name in listOf("nbk-review-high-fee", "nbk-review-waits-own", "nbk-review-waits-others", "nbk-review-new-chain", "nbk-review-pay-again", "nbk-review-locked-until")) {
            val v = s.fixture(name).let { it.copy(review = it.review.copy(question = nbkNoQuestion(), canSend = true)) }
            launch(v)
            rule.onNode(hasText(v.review.warnings.first().title) and hasAnyAncestor(tag(Ids.nbkWarning(0))), useUnmergedTree = true).assertIsDisplayed()
            val what = rule.onNodeWithTag(Ids.NBK_WHAT).fetchSemanticsNode().positionInRoot.y
            for (n in v.review.warnings.indices) assertTrue("$name $n", rule.onNodeWithTag(Ids.nbkWarning(n)).fetchSemanticsNode().positionInRoot.y < what)
        }
    }

    /** An answer is about this review and sends nothing by itself; closing the question is "not now". */
    @Test fun questionsBeforeSending() {
        for ((name, ask, yes) in listOf(
            Triple("nbk-review-first-public", NbkAsk.FIRST_PUBLIC_NOTE, NbkAnswer.UNDERSTOOD),
            Triple("nbk-review-high-fee", NbkAsk.HIGH_FEE, NbkAnswer.UNDERSTOOD),
            Triple("nbk-review-pay-again", NbkAsk.PAY_AGAIN, NbkAnswer.PAY_AGAIN),
        )) {
            val v = launch(name)
            rule.onNode(hasText(v.review.question.text) and hasAnyAncestor(isDialog())).assertExists()
            rule.onNodeWithTag(Ids.NBK_SEND).assertIsNotEnabled()
            s.tap(tag(Ids.nbkAnswer(1)), NbkAction.Answer(v.review.id, ask, yes))
            // The dialog is still there, for the shell has not answered: closing it says nothing more.
            sends { TestEnv.systemBack(); rule.waitForIdle() }
            launch(v)
            s.tap(tag(Ids.nbkAnswer(0)), NbkAction.Answer(v.review.id, ask, NbkAnswer.NOT_NOW))
            launch(v)
            sends(NbkAction.Answer(v.review.id, ask, NbkAnswer.NOT_NOW)) {
                TestEnv.systemBack()
                rule.waitUntil(WAIT_MS) { s.actions().isNotEmpty() }
            }
        }
    }

    @Test fun whatWasNotMeantCannotBeSent() {
        val v = launch("nbk-review-problem")
        has(v.review.refusedNotice.title)
        has(v.review.refusedNotice.text)
        assertEquals(0, s.count(Ids.NBK_SEND) + s.count(Ids.NBK_SENDING))
        rule.onNodeWithText("Back to the note").assertIsDisplayed()
        s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
        // Also when it still has something to send: a refusal has only the way back.
        val good = s.fixture("nbk-review").review
        s.show(v.copy(review = good.copy(canSend = false, refused = v.review.refused, refusedNotice = v.review.refusedNotice, backButton = v.review.backButton)))
        assertEquals(0, s.count(Ids.NBK_SEND))
    }

    /** The shell does not let a new note go whose text it could not read back, and the page says why. */
    @Test fun aNewNoteWithoutItsTextCannotBeSent() {
        val v = s.fixture("nbk-review")
        val why = "The text could not be read back. Go back and try again."
        launch(v.copy(review = v.review.copy(textFrom = NbkTextFrom.NOT_SHOWN, text = RedactedSecret(""), textMissing = "It cannot be sent.", refusedShort = why, canSend = false)))
        rule.onNode(tag(Ids.NBK_REFUSED) and hasText(why)).assertIsDisplayed()
        has("It cannot be sent.")
        rule.onNodeWithTag(Ids.NBK_SEND).assertIsNotEnabled()
    }

    @Test fun beforeItIsMadeThereIsNothingToSend() {
        launch(nbkMaking(s.fixture("nbk-review-send-again")))
        rule.onNodeWithTag(Ids.NBK_SENDING).assertIsDisplayed()
        assertEquals(0, s.count(Ids.NBK_SEND))
    }

    @Test fun aLockedReviewShowsOnlyTheLock() {
        val v = s.fixture("nbk-notebook-locked")
        launch(v.copy(route = uniffi.graffito_shell.Route.NBK_REVIEW))
        has(v.notebook.notice.title)
        assertEquals(0, s.count(Ids.NBK_WHAT) + s.count(Ids.NBK_SEND) + s.count(Ids.NBK_SENDING))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
    }

    @Test fun aLeavingReviewSendsNothing() {
        for (name in listOf("nbk-review", "nbk-review-first-public")) {
            val v = s.fixture(name)
            launch(v.copy(leaving = true))
            assertEquals("$name: a question over a page that goes", 0, dialogs())
            sends { rule.onNodeWithTag(Ids.NBK_SEND).performTouchInput { doubleClick() } }
            sends { rule.onNodeWithTag(Ids.NAV_BACK).settledClick(rule) }
        }
    }

    @Test fun whatBecameOfIt() {
        val taken = launch("nbk-sent")
        has(taken.sent.title); has(taken.sent.text)
        for (paid in taken.sent.paid) has(paid.line)
        has("Private note to Ana")
        sends(NbkAction.Faster(taken.sent.id)) {
            s.reach(tag(Ids.NBK_FASTER))
            rule.onNodeWithTag(Ids.NBK_FASTER).settledClick(rule)
        }
        assertLastIsFree(hasText("You can close Graffito now.", substring = true))
        s.tapSending(hasText("Back to notebook"), Action.Ui(UiAction.NavBack))
        val sending = launch("nbk-sent-sending")
        has(sending.sent.title)
        assertEquals(0, s.count(Ids.NBK_SEND_AGAIN) + s.count(Ids.NBK_FASTER))
        for (name in listOf("nbk-sent-not-sure", "nbk-sent-server-refused")) {
            val v = launch(name)
            has(v.sent.title); has(v.sent.text)
            sends(NbkAction.SendAgain(v.sent.id)) { rule.onNodeWithTag(Ids.NBK_SEND_AGAIN).performTouchInput { doubleClick() } }
            s.tapSending(hasText("Back to notebook"), Action.Ui(UiAction.NavBack))
        }
    }

    @Test fun aHigherFee() {
        val v = launch("nbk-faster")
        has("Network fee now: 632 sats (2 sat/vB)")
        for (line in v.faster.costs.lines) has(line.amount)
        has("New cost: 632 sats more")
        // Only what is enough is there.
        assertEquals(v.faster.speeds.size, s.count(Ids.NBK_FEE_SPEED))
        for (no in listOf("Economy", "Normal")) assertEquals(no, 0, rule.onAllNodes(tag(Ids.NBK_FEE_SPEED) and hasText(no)).fetchSemanticsNodes().size)
        s.tap(tag(Ids.NBK_FEE_SPEED) and hasText("Custom"), NbkAction.FeeSpeed(NbkFeeSpeed.CUSTOM))
        assertEquals(1, rule.onAllNodes(tag(Ids.NBK_FEE_SPEED) and hasText("Fast") and hasText("4 sat/vB")).fetchSemanticsNodes().size)
        s.show(v.copy(faster = v.faster.copy(feeSpeed = NbkFeeSpeed.CUSTOM)))
        rule.onNode(tag(Ids.NBK_FEE_SPEED) and hasText("Fast") and hasText("4 sat/vB")).assertExists()
        has("At least 3 sat/vB. It is 2 sat/vB now.")
        sends(NbkAction.FeeRate(6_000uL)) { rule.onNodeWithTag(Ids.NBK_FEE_RATE).performTextReplacement("6") }
        sends(NbkAction.ReviewNote) { rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).performTouchInput { doubleClick() } }
        assertLastIsFree(hasText("The new total replaces the old one. You do not pay both."))
        val low = launch("nbk-faster-too-low")
        assertEquals("it stands at the field and at the button", 0, s.count(Ids.NBK_STATUS))
        rule.onNode(tag(Ids.NBK_REFUSED) and hasText("Choose at least 3 sat/vB.")).assertIsDisplayed()
        rule.onNodeWithTag(Ids.NBK_REVIEW_NOTE).assertIsNotEnabled()
        rule.onNode(tag(Ids.NBK_FEE_RATE) and hasText("2")).assertExists()
        has("At least 3 sat/vB. It is 2 sat/vB now.")
        // What was typed for another note does not stay.
        rule.onNodeWithTag(Ids.NBK_FEE_RATE).performTextReplacement("9")
        s.show(low.copy(faster = low.faster.copy(id = "ab".repeat(32))))
        rule.onNode(tag(Ids.NBK_FEE_RATE) and hasText("2")).assertExists()
        for (name in listOf("nbk-faster-in-a-block", "nbk-faster-not-the-newest")) {
            val no = launch(name)
            has(no.faster.refusedNotice.title); has(no.faster.refusedNotice.text)
            assertEquals("$name: a card with nothing but a title", 0, rule.onAllNodes(hasText(no.faster.whatLine), useUnmergedTree = true).fetchSemanticsNodes().size)
            assertEquals("$name: nothing to choose", 0, s.count(Ids.NBK_FEE_SPEED) + s.count(Ids.NBK_COST) + s.count(Ids.NBK_REVIEW_NOTE))
            rule.onNodeWithText("Back to notebook").assertIsDisplayed()
            s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
        }
    }

    @Test fun theNotebookOffersAHigherFee() {
        val v = launch("nbk-notebook-faster")
        val id = v.notebook.waiting.single().id
        s.tap(tagIn(Ids.NBK_FASTER, Ids.nbkWaiting(id)), NbkAction.Faster(id))
    }
}
