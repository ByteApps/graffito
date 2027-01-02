package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.SemanticsNodeInteraction
import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.assertIsEnabled
import androidx.compose.ui.test.assertIsNotEnabled
import androidx.compose.ui.test.assertIsOff
import androidx.compose.ui.test.assertIsOn
import androidx.compose.ui.test.doubleClick
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.performTouchInput
import com.byteapps.graffito.ui.screens.nbk.cardLine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAnswer
import uniffi.graffito_shell.NbkAsk
import uniffi.graffito_shell.NbkCardAnswer
import uniffi.graffito_shell.NbkCardAsk
import uniffi.graffito_shell.NbkCardForm
import uniffi.graffito_shell.NbkCardQuestion
import uniffi.graffito_shell.NbkNoCard
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkOwnCardView
import uniffi.graffito_shell.NbkRecordCardView
import uniffi.graffito_shell.NbkRefused
import uniffi.graffito_shell.NbkSenderProof
import uniffi.graffito_shell.NbkSending
import uniffi.graffito_shell.NbkSent
import uniffi.graffito_shell.NbkStepReviewView
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.NbkWhichCard
import uniffi.graffito_shell.UiAction

fun nbkNoCardQuestion() = NbkCardQuestion(NbkCardAsk.NOTHING, "", "", emptyList(), emptyList())

/** What came of a contact card that was sent, as the shell makes it from the review of a step. */
fun nbkCardSent(v: NbkShown) = v.copy(sent = v.sent.copy(what = NbkSent.Card, whatLine = "", paid = emptyList(), state = NbkSending.TAKEN))

fun NbkShown.own(change: (NbkOwnCardView) -> NbkOwnCardView) = copy(cards = cards.copy(own = change(cards.own)))
fun NbkShown.record(change: (NbkRecordCardView) -> NbkRecordCardView) = copy(cards = cards.copy(record = change(cards.record)))
fun NbkShown.received(change: (uniffi.graffito_shell.NbkReceivedSatsView) -> uniffi.graffito_shell.NbkReceivedSatsView) = copy(cards = cards.copy(received = change(cards.received)))
fun NbkShown.close(change: (uniffi.graffito_shell.NbkCloseView) -> uniffi.graffito_shell.NbkCloseView) = copy(cards = cards.copy(close = change(cards.close)))
fun NbkShown.step(change: (NbkStepReviewView) -> NbkStepReviewView) = copy(cards = cards.copy(step = change(cards.step)))

/** The pages of the own card at the largest font: every fact is there, each button sends its action, and what is asked is answered for what was seen. */
class NbkCardScreensTest : NbkLargeFontTest() {
    private fun sends(vararg want: NbkAction, act: () -> Unit) {
        s.clear()
        act()
        rule.waitForIdle()
        assertEquals(want.map { Action.Nbk(it) }, s.actions())
    }

    private fun has(text: String) {
        if (text.isNotEmpty()) assertTrue("missing: $text", rule.onAllNodes(hasText(text), useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty())
    }

    private fun node(t: String): SemanticsNodeInteraction = rule.onNodeWithTag(t)

    private fun systemBack() { TestEnv.systemBack(); rule.waitUntil(WAIT_MS) { s.actions().isNotEmpty() } }

    private fun eightWords(words: List<String>, note: String) {
        assertEquals(8, words.size)
        for ((n, word) in words.withIndex()) rule.onNode(tag(Ids.nbkWord(n + 1)) and hasText("${n + 1}") and hasText(word)).assertExists()
        rule.onNode(tag(Ids.NBK_NOT_A_PHRASE) and hasText(note)).assertExists()
    }

    @Test fun ownCardIsShared() {
        val v = launch("nbk-own-card")
        val own = v.cards.own
        assertEquals("the title is whole on the page", 2, rule.onAllNodes(hasText("My contact card"), useUnmergedTree = true).fetchSemanticsNodes().size)
        for (fact in listOf(own.intro, own.qrText, own.cardName, own.publishButton, own.publishText)) has(fact)
        eightWords(own.words.words, own.words.notAPhrase)
        node(Ids.NBK_CARD_QR).assertExists()
        s.tap(hasText("Share link"))
        assertEquals(listOf(own.link.reveal()), s.shared.toList())
        has("To change the name, make a new card in Card settings.")
        // At this font it stands at the end of the page.
        assertLastIsFree(tag(Ids.NBK_SAVE_CARD_FILE))
        s.tap(tag(Ids.NBK_SAVE_CARD_FILE), NbkAction.SaveCardFile)
        s.tap(tag(Ids.NBK_CARD_SETTINGS), NbkAction.CardSettings)
        s.tap(tag(Ids.NBK_RECORD_CARD), NbkAction.RecordCard(NbkWhichCard.AGAIN, NbkCardForm.WHOLE))
        // Why the file was not saved.
        s.show(v.copy(status = "The card was not saved as a file."))
        rule.onNodeWithText("The card was not saved as a file.").assertIsDisplayed()
        s.tapSending(tag(Ids.NAV_BACK), Action.Ui(UiAction.NavBack))
        // A link that is too long for one code has none, and is shared all the same.
        s.show(v.own { it.copy(qr = emptyList(), qrText = "") })
        assertEquals(0, s.count(Ids.NBK_CARD_QR))
        rule.onNodeWithText("Share link").assertIsEnabled()
    }

    /** Without a card to share there is no word, no code and no button to share, but a way on. */
    @Test fun withoutACardThePageSaysWhatToDo() {
        for ((name, which) in listOf("none" to NbkWhichCard.NEXT, "record-first" to NbkWhichCard.AGAIN, "passed-on" to NbkWhichCard.AGAIN)) {
            val own = launch("nbk-own-card-$name").cards.own
            for (fact in listOf(own.notice.title, own.notice.text, own.chain?.text ?: "", own.recordButton)) has(fact)
            assertEquals("one way to do it", 1, s.count(Ids.NBK_RECORD_CARD))
            s.tap(tag(Ids.NBK_RECORD_CARD), NbkAction.RecordCard(which, NbkCardForm.HASH))
            assertEquals(0, s.count(Ids.NBK_SAVE_CARD_FILE) + s.count(Ids.NBK_CARD_QR) + s.count(Ids.nbkWord(1)))
        }
        has(launch("nbk-own-card-waits").cards.own.notice.text)
        s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
        launch("nbk-own-card-locked")
        assertEquals("the settings are closed too", 0, s.count(Ids.NBK_CARD_SETTINGS))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
    }

    /** A card that was found is shown with its name and its proof, and is shared only after "It is my card" about that one. */
    @Test fun aFoundCardIsAskedAbout() {
        val v = launch("nbk-own-card-found")
        val question = v.cards.own.question
        val keys = question.cards.map { it.key }
        has(question.text)
        for (card in question.cards) has(cardLine(card.number, card.name, false))
        assertEquals(0, s.count(Ids.NBK_SAVE_CARD_FILE))
        s.tap(inDialog(Ids.nbkAnswer(1)), NbkAction.AnswerCard(v.cards.own.number, NbkCardAsk.FOUND_CARD, keys, NbkCardAnswer.IT_IS_MINE))
        // It was not saved: the question is still there and says so, and can be answered again.
        s.show(v.own { it.copy(notice = NbkNotice("Your answer was not saved", "This device did not save it.", "", NbkWayOut.NOTHING)) })
        rule.onNode(hasText("Your answer was not saved") and hasAnyAncestor(isDialog())).assertExists()
        // The guard of a tap that the page heard nothing of opens after a while.
        rule.mainClock.advanceTimeBy(3500)
        s.tap(inDialog(Ids.nbkAnswer(1)), NbkAction.AnswerCard(v.cards.own.number, NbkCardAsk.FOUND_CARD, keys, NbkCardAnswer.IT_IS_MINE))
        // Another card than the one that was seen has another answer.
        launch(v.own { it.copy(question = question.copy(cards = question.cards.map { card -> card.copy(key = "ab".repeat(32), name = "Mia") })) })
        sends(NbkAction.AnswerCard(v.cards.own.number, NbkCardAsk.FOUND_CARD, listOf("ab".repeat(32)), NbkCardAnswer.NOT_NOW)) { systemBack() }
        // Not answered: it is not shared, and nothing publishes it.
        s.show(v.own { it.copy(question = nbkNoCardQuestion()) })
        rule.onNodeWithText("This card is not shared").assertExists()
        assertEquals(0, s.count(Ids.NBK_SAVE_CARD_FILE) + s.count(Ids.NBK_RECORD_CARD))
        node(Ids.NBK_OWN_CARD).assertIsDisplayed()
        s.tap(tag(Ids.NBK_OWN_CARD) and hasText("Is this my card?"), NbkAction.OwnCard)
        assertLastIsFree(tag(Ids.NBK_GO_BACK))
        s.tapSending(tag(Ids.NBK_GO_BACK) and hasText("Back to notebook"), Action.Ui(UiAction.NavBack))
    }

    /** "Try again" asks for what is missing: a look at the notebook alone would leave the page as it is. */
    @Test fun tryAgainAsksForTheCard() {
        val again = NbkNotice("The server did not answer", "Try again.", "Try again", NbkWayOut.TRY_AGAIN)
        val shared = s.fixture("nbk-own-card")
        for (v in listOf(shared, s.fixture("nbk-own-card-waits"))) {
            launch(v.own { it.copy(notice = again) })
            s.tap(hasText("Try again") and androidx.compose.ui.test.hasClickAction(), NbkAction.OwnCard)
        }
        launch(shared.own { it.copy(notice = again.copy(button = "Search again", wayOut = NbkWayOut.SEARCH_AGAIN)) })
        s.tap(tag(Ids.NBK_SEARCH_AGAIN), NbkAction.SearchAgain(shared.cards.own.number))
        val settings = s.fixture("nbk-card-settings")
        launch(settings.copy(cards = settings.cards.copy(settings = settings.cards.settings.copy(canMakeCard = false, refusedNotice = again))))
        s.tap(hasText("Try again") and androidx.compose.ui.test.hasClickAction(), NbkAction.CardSettings)
        launch(s.fixture("nbk-record-card").record { it.copy(refused = NbkNoCard.Refused(NbkRefused.ServerMissing), refusedNotice = again) })
        s.tap(hasText("Try again") and androidx.compose.ui.test.hasClickAction(), NbkAction.ReviewCard)
    }

    /** What was lost and the name are on the page of the notebook, and back from here is not that page. */
    @Test fun fromThePageToRecordACardTheNotebookIsOpened() {
        for ((way, id) in listOf(NbkWayOut.LOOK_AT_LOST to Ids.NBK_TOLD_OF_LOST, NbkWayOut.NAME_CARD to Ids.NBK_NAME_CARD)) {
            val v = s.fixture("nbk-record-card").record { it.copy(refused = NbkNoCard.Refused(NbkRefused.ServerMissing), refusedNotice = NbkNotice("Something", "Look at it.", "Look at it", way)) }
            launch(v)
            s.tap(tag(id), NbkAction.Open(v.cards.record.number))
        }
    }

    @Test fun cardsThatWereFoundAreListed() {
        val own = launch("nbk-own-card-restored").cards.own
        has(own.restoredText); has(own.notMadeHereText)
        for (card in own.restored) has(card.line)
        for (card in own.notMadeHere) has(card.line)
        assertLastIsFree(hasText(own.notMadeHere.last().line))
    }

    @Test fun recording() {
        val v = launch("nbk-record-card")
        val r = v.cards.record
        assertEquals("the title is whole on the page", 2, rule.onAllNodes(hasText(r.title), useUnmergedTree = true).fetchSemanticsNodes().size)
        for (fact in listOf(r.title, r.intro, r.costLine, r.permanent) + r.whatYouGet) has(fact)
        assertLastIsFree(hasText(r.permanent))
        sends(NbkAction.CardName(RedactedSecret("Sam K."))) { node(Ids.NBK_CARD_NAME).performTextReplacement("Sam K.") }
        // An older view does not take it back.
        s.show(v.record { it.copy(costLine = it.costLine + " ") })
        rule.onNode(tag(Ids.NBK_CARD_NAME) and hasText("Sam K.")).assertExists()
        sends(NbkAction.ReviewCard) { node(Ids.NBK_REVIEW_CARD).performTouchInput { doubleClick() } }
        s.show(v.record { it.copy(canReview = false, reviewButton = "Preparing…") })
        node(Ids.NBK_REVIEW_CARD).assertIsNotEnabled()
        assertTrue("no name is saved", "Sam K." !in s.rotate())
        // A page that leaves sends nothing.
        s.show(v.copy(leaving = true))
        s.clear()
        node(Ids.NBK_REVIEW_CARD).performTouchInput { doubleClick() }
        rule.waitForIdle()
        assertTrue("${s.actions()}", s.actions().isEmpty())
    }

    @Test fun whyACardCannotBeRecorded() {
        val long = launch("nbk-record-card-name-too-long").cards.record
        assertEquals("said at the field and not at the head", 0, s.count(Ids.NBK_CARD_NOTICE))
        rule.onNode(tag(Ids.NBK_CARD_NAME) and SemanticsMatcher.keyIsDefined(SemanticsProperties.Error)).assertExists()
        rule.onNode(hasText(long.refusedNotice.text) and androidx.compose.ui.test.hasAnyAncestor(tag(Ids.NBK_CARD_NAME)), useUnmergedTree = true).assertExists()
        node(Ids.NBK_REVIEW_CARD).assertIsNotEnabled()
        rule.onNode(tag(Ids.NBK_REFUSED) and hasText(long.refusedNotice.text)).assertIsDisplayed()
        has(launch("nbk-record-card-pay-first").cards.record.refusedNotice.text)
        // What comes first is the one button, with the reason over it.
        for ((name, button, action) in listOf(
            Triple("no-bitcoin", Ids.NBK_ADD_BITCOIN, NbkAction.AddBitcoin), Triple("sats-first", Ids.NBK_RECEIVED_SATS, NbkAction.ReceivedSats),
        )) {
            val first = launch("nbk-record-card-$name").cards.record
            rule.onNode(tag(Ids.NBK_REFUSED) and hasText(first.refusedNotice.text)).assertIsDisplayed()
            assertEquals(name, 0, s.count(Ids.NBK_REVIEW_CARD) + s.count(Ids.NBK_CARD_NOTICE))
            node(button).assertIsDisplayed()
            s.tap(tag(button), action)
        }
        launch("nbk-record-card-locked")
        assertEquals(0, s.count(Ids.NBK_REVIEW_CARD) + s.count(Ids.NBK_CARD_NAME))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
        // "Record the card again" is this page.
        val v = s.fixture("nbk-record-card-pay-first")
        s.show(v.record { it.copy(refusedNotice = NbkNotice("Your contact card has to be recorded again", "", "Record the card again", NbkWayOut.RECORD_CARD)) })
        assertEquals("a button without an effect", 0, s.count(Ids.NBK_RECORD_CARD))
    }

    /** One question follows the other in the same place: the second half of a double tap on "Go on" does not pay. */
    @Test fun goneCardsThenPayAgain() {
        val v = launch("nbk-record-card-gone-cards")
        val question = v.cards.record.question
        val keys = question.cards.map { it.key }
        for (card in question.cards) has(cardLine(card.number, card.name, null))
        rule.waitUntil(WAIT_MS) { rule.onAllNodes(tag(Ids.nbkAnswer(1)) and androidx.compose.ui.test.isEnabled()).fetchSemanticsNodes().size == 1 }
        sends(NbkAction.AnswerCard(v.cards.record.number, NbkCardAsk.GONE_CARDS, keys, NbkCardAnswer.ALL_THE_SAME)) { node(Ids.nbkAnswer(1)).performTouchInput { doubleClick() } }
        val pay = s.fixture("nbk-review-pay-again").review.question
        val next = v.record { it.copy(question = nbkNoCardQuestion(), payAgain = pay) }
        rule.mainClock.autoAdvance = false
        try {
            rule.runOnUiThread { s.set(next) }
            rule.mainClock.advanceTimeBy(100)
            node(Ids.nbkAnswer(1)).assertIsNotEnabled()
        } finally {
            rule.mainClock.autoAdvance = true
        }
        s.tap(tag(Ids.nbkAnswer(1)), NbkAction.Answer("", NbkAsk.PAY_AGAIN, NbkAnswer.PAY_AGAIN))
        launch(v)
        sends(NbkAction.AnswerCard(v.cards.record.number, NbkCardAsk.GONE_CARDS, keys, NbkCardAnswer.NOT_NOW)) { systemBack() }
    }

    @Test fun settings() {
        val v = launch("nbk-card-settings")
        val c = v.cards.settings
        has(c.proofText); has(c.newCardText)
        node(Ids.NBK_SENDER_PROOF).assertIsOn()
        s.tap(tag(Ids.NBK_SENDER_PROOF), NbkAction.SetSenderProof(false))
        node(Ids.NBK_SENDER_PROOF).assertIsOn() // it only asks
        s.show(v)
        assertLastIsFree(tag(Ids.NBK_RECORD_CARD))
        launch(v)
        s.tap(tag(Ids.NBK_RECORD_CARD), NbkAction.RecordCard(NbkWhichCard.NEXT, NbkCardForm.HASH))
        val off = launch("nbk-card-settings-off")
        has(off.cards.settings.costText)
        node(Ids.NBK_SENDER_PROOF).assertIsOff()
        s.tap(tag(Ids.NBK_SENDER_PROOF), NbkAction.SetSenderProof(true))
        val first = launch("nbk-card-settings-sats-first").cards.settings
        has(first.refusedNotice.text)
        assertEquals("the reason is said once", 1, rule.onAllNodes(hasText(first.refusedNotice.title), useUnmergedTree = true).fetchSemanticsNodes().size)
        assertEquals(0, s.count(Ids.NBK_REFUSED))
        node(Ids.NBK_RECORD_CARD).assertIsNotEnabled()
        s.tap(tag(Ids.NBK_RECEIVED_SATS) and hasText(first.moveReceivedButton), NbkAction.ReceivedSats)
        val without = launch("nbk-card-settings-without-proof").cards.settings
        has(without.recordFirstNotice.text)
        s.tap(tag(Ids.NBK_RECORD_CARD) and hasText(without.recordFirstNotice.button), NbkAction.RecordCard(NbkWhichCard.AGAIN, NbkCardForm.HASH))
        // Locked: the view of the settings does not say so, and the shell would take nothing.
        launch(v.copy(notebook = s.fixture("nbk-notebook-locked").notebook))
        assertEquals(0, s.count(Ids.NBK_SENDER_PROOF) + s.count(Ids.NBK_RECORD_CARD))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
    }

    /** No answer is sent that was not tapped: back from the question after a restore leaves the page, and it comes again. */
    @Test fun turningTheProofOffIsAsked() {
        val off = launch("nbk-card-settings-turn-off")
        val number = off.cards.settings.number
        s.tap(tag(Ids.nbkAnswer(1)), NbkAction.AnswerCard(number, NbkCardAsk.TURN_OFF_PROOF, emptyList(), NbkCardAnswer.TURN_OFF))
        launch(off)
        s.tap(tag(Ids.nbkAnswer(0)), NbkAction.AnswerCard(number, NbkCardAsk.TURN_OFF_PROOF, emptyList(), NbkCardAnswer.KEEP_ON))
        val restored = launch("nbk-card-settings-after-restore")
        assertEquals(NbkSenderProof.ON_ASK_ONCE, restored.cards.settings.senderProof)
        has(restored.cards.settings.question.text)
        assertDialogScrollsWithItsArrow()
        s.tap(tag(Ids.nbkAnswer(1)), NbkAction.AnswerCard(number, NbkCardAsk.PROOF_AFTER_RESTORE, emptyList(), NbkCardAnswer.TURN_OFF))
        launch(restored)
        s.tap(tag(Ids.nbkAnswer(0)), NbkAction.AnswerCard(number, NbkCardAsk.PROOF_AFTER_RESTORE, emptyList(), NbkCardAnswer.KEEP_ON))
        launch(restored)
        s.clear()
        systemBack()
        assertEquals(listOf(Action.Ui(UiAction.NavBack)), s.actions())
    }

    @Test fun receivedSatsMove() {
        val v = launch("nbk-received-sats")
        val r = v.cards.received
        for (fact in listOf(r.title, r.intro, r.warning, r.stays.text, r.detail)) has(fact)
        for (line in r.lines) { has(line.label); has(line.amount) }
        // At this font both buttons stand at the end of the page.
        assertLastIsFree(tag(Ids.NBK_GO_BACK))
        sends(NbkAction.MoveReceived) { node(Ids.NBK_MOVE_RECEIVED).performTouchInput { doubleClick() } }
        s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
        s.tapSending(tag(Ids.NAV_BACK), Action.Ui(UiAction.NavBack))
        s.show(v.received { it.copy(canMove = false) })
        node(Ids.NBK_MOVE_RECEIVED).assertIsNotEnabled()
        // A page that leaves sends nothing.
        launch(v)
        s.show(v.copy(leaving = true))
        s.scrollToTheEnd()
        s.clear()
        node(Ids.NBK_MOVE_RECEIVED).performTouchInput { doubleClick() }
        rule.waitForIdle()
        assertTrue("${s.actions()}", s.actions().isEmpty())
    }

    /** An amount is one piece, beside its label or whole under it, and nothing of it is cut off. */
    @Test fun anAmountIsNeverBroken() {
        for (name in listOf("nbk-received-sats", "nbk-received-sats-more-steps")) {
            val r = launch(name).cards.received
            has(r.intro); has(r.stepsText); has(r.moveButton)
            assertEquals(name, 3, r.lines.size)
            for ((n, line) in r.lines.withIndex()) {
                s.reach(tag(Ids.nbkCostLine(n)))
                fun laidOut(text: String) = rule.onNode(hasText(text) and hasAnyAncestor(tag(Ids.nbkCostLine(n))), useUnmergedTree = true).fetchSemanticsNode()
                val (label, amount) = laidOut(line.label) to laidOut(line.amount)
                val found = mutableListOf<androidx.compose.ui.text.TextLayoutResult>()
                amount.config[androidx.compose.ui.semantics.SemanticsActions.GetTextLayoutResult].action!!(found)
                assertEquals("$name: ${line.amount} is broken", 1, found.single().lineCount)
                // `hasVisualOverflow` is also true of a line that was measured wider than it is drawn.
                val drawn = found.single().getLineRight(0) - found.single().getLineLeft(0)
                assertTrue("$name: ${line.amount} is cut off, $drawn in ${amount.size}", drawn <= amount.size.width + 1f)
                // In its line, and not in what of it is on the screen: a long page is scrolled.
                val row = node(Ids.nbkCostLine(n)).fetchSemanticsNode()
                val (right, bottom) = amount.positionInRoot.x + amount.size.width to amount.positionInRoot.y + amount.size.height
                assertTrue("$name: ${line.amount} leaves its line", right <= row.positionInRoot.x + row.size.width + 1f && bottom <= row.positionInRoot.y + row.size.height + 1f)
                val (l, a) = label.positionInRoot to amount.positionInRoot
                val beside = a.x >= l.x + label.size.width && a.y < l.y + label.size.height
                assertTrue("$name: ${line.amount} at $a, ${line.label} at $l", beside || a.y >= l.y + label.size.height && a.x == l.x)
            }
        }
    }

    /** A box stands as far from the next one as from the sum. */
    @Test fun theBoxesStandEquallyFarApart() {
        val r = launch("nbk-received-sats").cards.received
        val px = rule.density.density
        fun box(text: String): androidx.compose.ui.semantics.SemanticsNode = rule.onNode(hasText(text), useUnmergedTree = true).fetchSemanticsNode()
        s.reach(hasText(r.detail))
        val (sum, warning, detail) = Triple(node(Ids.NBK_COST).fetchSemanticsNode(), box(r.warning), box(r.detail))
        // The text stands 16 dp inside its box, and the tag of the sum is on its margin.
        val first = (warning.positionInRoot.y - 16 * px) - (sum.positionInRoot.y + sum.size.height)
        val second = (detail.positionInRoot.y - 16 * px) - (warning.positionInRoot.y + warning.size.height + 16 * px)
        assertEquals("between the sum and a box, and between two boxes", first, second, 1.5f)
    }

    /** Where nothing can be moved there is the reason and one way, and no button to move. */
    @Test fun receivedSatsThatStay() {
        for (name in listOf("too-small", "nothing")) {
            val r = launch("nbk-received-sats-$name").cards.received
            for (fact in listOf(r.title, r.intro, r.detail)) has(fact)
            assertEquals(name, 0, s.count(Ids.NBK_MOVE_RECEIVED))
            rule.onNode(tag(Ids.NBK_GO_BACK) and hasText(r.leaveButton)).assertIsDisplayed()
            s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
        }
        val waits = launch("nbk-received-sats-wait-for-a-block")
        has(waits.cards.received.refusedNotice.title); has(waits.cards.received.refusedNotice.text)
        assertEquals(0, s.count(Ids.NBK_MOVE_RECEIVED))
        has(launch("nbk-received-sats-not-asked").cards.received.title)
        assertEquals("no amount and no button before the server answered", 0, s.count(Ids.NBK_MOVE_RECEIVED) + s.count(Ids.NBK_COST))
        launch(waits.copy(notebook = s.fixture("nbk-notebook-locked").notebook).received { it.copy(name = "") })
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
        // A lost one that could still arrive is asked about before another is made.
        val again = launch("nbk-received-sats-pay-again")
        has(again.cards.received.payAgain.text)
        rule.onNode(tag(Ids.nbkAnswer(1)) and hasText("Move again")).assertExists()
        s.tap(tag(Ids.nbkAnswer(1)), NbkAction.Answer("", NbkAsk.PAY_AGAIN, NbkAnswer.PAY_AGAIN))
    }

    @Test fun theReviewOfACard() {
        for (name in listOf("", "-hash", "-asked", "-note-and-card", "-end", "-end-address", "-join", "-received")) {
            val step = launch("nbk-step-review$name").cards.step
            val r = step.review
            rule.onNodeWithText(step.sendButton).assertIsDisplayed()
            for (fact in listOf(r.whatLine, r.whatText, r.whatDetail, r.permanent, r.stays.text, r.afterText, step.contactsSeeText, step.arrivesLine)) has(fact)
            for (line in r.costs.lines) { has(line.label); has(line.amount) }
            s.press(tag(Ids.NBK_DETAILS))
            for (out in r.outputs) has(out.line)
            assertLastIsFree(hasText(r.id))
        }
        launch("nbk-step-review")
        has(cardLine(0u, "Sam", true))
    }

    /** Only the review that is shown goes out, once, also after a rotation. */
    @Test fun aCardIsSentOnce() {
        val v = launch("nbk-step-review")
        val id = v.cards.step.review.id
        sends(NbkAction.SendStep(id)) { node(Ids.NBK_SEND_STEP).performTouchInput { doubleClick() } }
        node(Ids.NBK_SEND_STEP).assertIsNotEnabled()
        s.clear()
        s.rotate()
        node(Ids.NBK_SEND_STEP).performTouchInput { doubleClick() }
        assertTrue("${s.actions()}", s.actions().isEmpty())
        val other = "ab".repeat(32)
        s.show(v.step { it.copy(review = it.review.copy(id = other)) })
        s.tap(tag(Ids.NBK_SEND_STEP), NbkAction.SendStep(other))
        // A high fee is asked about first, for this review.
        val ask = s.fixture("nbk-review-high-fee").review.question
        launch(v.step { it.copy(canSend = false, review = it.review.copy(question = ask)) })
        s.tap(tag(Ids.nbkAnswer(1)), NbkAction.Answer(id, NbkAsk.HIGH_FEE, NbkAnswer.UNDERSTOOD))
        node(Ids.NBK_SEND_STEP).assertIsNotEnabled()
        s.show(v.copy(leaving = true))
        s.clear()
        node(Ids.NBK_SEND_STEP).performTouchInput { doubleClick() }
        assertTrue("${s.actions()}", s.actions().isEmpty())
    }

    @Test fun whatWasNotMeantIsNotSent() {
        val step = launch("nbk-step-review-wrong").cards.step
        has(step.review.refusedNotice.title); has(step.review.refusedNotice.text)
        assertEquals(0, s.count(Ids.NBK_SEND_STEP))
        s.tapSending(tag(Ids.NBK_GO_BACK), Action.Ui(UiAction.NavBack))
        launch(s.fixture("nbk-notebook-locked").copy(route = uniffi.graffito_shell.Route.NBK_STEP_REVIEW))
        s.tap(tag(Ids.NBK_UNLOCK), NbkAction.Unlock)
    }

    /** What is said after sending is about a card, not about a note. */
    @Test fun aSentCardIsNoNote() {
        launch(nbkCardSent(s.fixture("nbk-sent")))
        has("Your contact card"); has("You can close Graffito now.")
        assertEquals(0, rule.onAllNodes(hasText("the note shows", substring = true), useUnmergedTree = true).fetchSemanticsNodes().size)
        assertEquals(0, rule.onAllNodes(hasText("The text and who gets it", substring = true), useUnmergedTree = true).fetchSemanticsNodes().size)
    }
}
