package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isDialog
import androidx.compose.ui.test.onNodeWithText
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkCardForm
import uniffi.graffito_shell.NbkFrom
import uniffi.graffito_shell.NbkGiveUp
import uniffi.graffito_shell.NbkMissing
import uniffi.graffito_shell.NbkNote
import uniffi.graffito_shell.NbkOffer
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.NbkWhichCard
import uniffi.graffito_shell.UiAction

/** One notebook at the largest font: its states, and every button. */
class NbkNotebookScreenTest : NbkLargeFontTest() {
    @Test fun theBarTheCardTheNotesAndTheWriteButton() {
        val v = launch("nbk-notebook").notebook
        s.tap(tag(Ids.NBK_ADD_BITCOIN), NbkAction.AddBitcoin)
        s.tap(tag(Ids.NBK_OWN_CARD), NbkAction.OwnCard)
        s.tap(tag(Ids.NBK_WRITE_NOTE), NbkAction.WriteNote)
        s.tap(menu())
        s.tap(tag(Ids.NBK_RENAME), NbkAction.RenameStart(v.number))
        s.tap(menu())
        s.tap(tag(Ids.NBK_ARCHIVE), NbkAction.Archive(v.number, true))
        s.press(menu())
        s.tap(tag(Ids.NBK_CLOSE_NOTEBOOK), NbkAction.CloseNotebook)
        s.tapSending(tag(Ids.NAV_BACK), Action.Ui(UiAction.NavBack))
        for (note in v.notes) {
            s.tap(tagIn(Ids.NBK_OPEN_NOTE, Ids.nbkNote(note.id)), NbkAction.OpenNote(note.id))
            if (note.from !is NbkFrom.Myself) {
                // The sheet is on the page of the note, and only for one that is open.
                val opens = NbkAction.OpenNote(note.id)
                if (note.closed == null) s.tap(tagIn(Ids.NBK_ABOUT_SENDER, Ids.nbkNote(note.id)), opens, NbkAction.AboutSender(note.id, true))
                else s.tap(tagIn(Ids.NBK_ABOUT_SENDER, Ids.nbkNote(note.id)), opens)
            }
        }
        assertLastIsFree(tag(Ids.nbkNote(v.notes.last().id)), fab = Ids.NBK_WRITE_NOTE)
    }

    @Test fun theNoticeOfEachStatus() {
        for (name in listOf("empty", "search-stopped", "unreachable", "locked", "file-missing", "file-set-aside")) {
            val v = launch("nbk-notebook-$name").notebook
            val notice = if (v.notice.title.isEmpty() && v.notice.text.isEmpty()) v.empty else v.notice
            val (button, action) = when (notice.wayOut) {
                NbkWayOut.ADD_BITCOIN -> Ids.NBK_ADD_BITCOIN to NbkAction.AddBitcoin
                NbkWayOut.SEARCH_AGAIN -> Ids.NBK_SEARCH_AGAIN to NbkAction.SearchAgain(v.number)
                NbkWayOut.TRY_AGAIN -> Ids.NBK_REFRESH to NbkAction.Refresh
                NbkWayOut.UNLOCK -> Ids.NBK_UNLOCK to NbkAction.Unlock
                NbkWayOut.NOTHING -> null to null
                else -> throw AssertionError("$name: no button expected for ${notice.wayOut}")
            }
            if (button != null) s.tap(tag(button), action!!)
            val last = v.notes.lastOrNull()?.let { tag(Ids.nbkNote(it.id)) } ?: tag(button ?: Ids.NBK_STATUS)
            assertLastIsFree(last, fab = Ids.NBK_WRITE_NOTE)
        }
        for (name in listOf("searching", "server-searching", "node-too-old", "node-deleted-blocks", "opening", "newer-app")) {
            val v = launch("nbk-notebook-$name").notebook
            rule.onNodeWithText(v.notice.title).assertExists()
            if (name == "opening") rule.onNode(SemanticsMatcher.keyIsDefined(SemanticsProperties.ProgressBarRangeInfo)).assertExists()
            val last = v.notes.lastOrNull()?.let { tag(Ids.nbkNote(it.id)) } ?: hasText(v.notice.text)
            assertLastIsFree(last, fab = Ids.NBK_WRITE_NOTE)
        }
    }

    @Test fun whatWaitsIsSentAgainOrGivenUp() {
        val v = launch("nbk-notebook-waiting").notebook
        waitsFor(v)
        for (w in v.waiting) {
            val card = Ids.nbkWaiting(w.id)
            if (w.offer == NbkOffer.SEND_AGAIN) s.tap(tagIn(Ids.NBK_SEND_AGAIN, card), NbkAction.SendAgain(w.id))
            if (w.giveUp == NbkGiveUp.OFFERED) {
                s.tap(tagIn(Ids.NBK_GIVE_UP, card))
                s.tap(cancel())
                s.tap(tagIn(Ids.NBK_GIVE_UP, card))
                inTheDialog(w.giveUpTitle)
                s.tap(inDialog(Ids.NBK_GIVE_UP), NbkAction.GiveUp(w.id))
            }
        }
        // "Speed up" is in no fixture of this page.
        val first = v.waiting.first()
        val base = s.fixture("nbk-notebook-waiting")
        launch(base.copy(notebook = base.notebook.copy(waiting = listOf(first.copy(offer = NbkOffer.FASTER)))))
        s.tap(tag(Ids.NBK_FASTER), NbkAction.Faster(first.id))
    }

    /** Each button of what the notebook waits for. */
    private fun waitsFor(v: uniffi.graffito_shell.NbkView) {
        v.waitsFor.forEachIndexed { i, w ->
            val card = Ids.nbkWaitsFor(i)
            when (w.notice.wayOut) {
                NbkWayOut.TRY_AGAIN -> s.tap(tagIn(Ids.NBK_REFRESH, card), NbkAction.Refresh)
                NbkWayOut.SEARCH_AGAIN -> s.tap(tagIn(Ids.NBK_SEARCH_AGAIN, card), NbkAction.SearchAgain(v.number))
                NbkWayOut.RECORD_CARD -> s.tap(tagIn(Ids.NBK_RECORD_CARD, card), NbkAction.RecordCard(NbkWhichCard.AGAIN, NbkCardForm.HASH))
                NbkWayOut.NAME_CARD -> {
                    s.tap(tagIn(Ids.NBK_NAME_CARD, card))
                    s.tap(cancel())
                    s.tap(tagIn(Ids.NBK_NAME_CARD, card))
                    type("Mia")
                    s.tap(inDialog(Ids.NBK_NAME_CARD), NbkAction.NameCard("Mia"))
                }
                NbkWayOut.NOTHING -> assertTrue(w.notice.button.isEmpty())
                NbkWayOut.LOOK_AT_LOST -> Unit
                else -> throw AssertionError("no fixture waits with ${w.notice.wayOut}")
            }
        }
    }

    @Test fun waitsForASearch() {
        val v = launch("nbk-notebook-waits-search").notebook
        waitsFor(v)
        assertLastIsFree(tag(Ids.nbkNote(v.notes.last().id)), fab = Ids.NBK_WRITE_NOTE)
    }

    @Test fun waitsForACard() = waitsFor(launch("nbk-notebook-waits-cards").notebook)

    @Test fun waitsForTheFile() = waitsFor(launch("nbk-notebook-waits-file").notebook)

    /** A payment to nobody known: its words, and under them the address in groups of four. */
    @Test fun theAddressOfAPaymentIsGrouped() {
        val v = launch("nbk-notebook-waiting").notebook
        val paid = v.waiting.flatMap { it.paid }.filter { it.person == null && it.address.isNotEmpty() }
        assertTrue("a fixture pays an address", paid.isNotEmpty())
        for (p in paid) {
            val grouped = p.address.chunked(4).joinToString(" ")
            s.reach(hasText(grouped))
            rule.onNodeWithText(grouped, useUnmergedTree = true).assertExists()
            rule.onNodeWithText(p.line, useUnmergedTree = true).assertDoesNotExist()
        }
    }

    @Test fun whatWasLostIsLookedAt() {
        val v = launch("nbk-notebook-lost").notebook
        s.tap(tagIn(Ids.NBK_TOLD_OF_LOST, Ids.nbkWaitsFor(0)))
        s.scrollToTheEnd()
        rule.onNodeWithText(v.lost.last().whatLine).assertExists()
        s.tap(tag(Ids.NBK_TOLD_OF_LOST) and inSheet(), NbkAction.ToldOfLost(v.lost.map { it.id }))
    }

    @Test fun theSheetOfLostThingsGoesWithThem() {
        val v = launch("nbk-notebook-lost")
        s.tap(tagIn(Ids.NBK_TOLD_OF_LOST, Ids.nbkWaitsFor(0)))
        val none = v.copy(notebook = v.notebook.copy(lost = emptyList(), waitsFor = v.notebook.waitsFor.filter { it.notice.wayOut != NbkWayOut.LOOK_AT_LOST }))
        val other = v.copy(notebook = v.notebook.copy(lost = listOf(v.notebook.lost.first().copy(id = "ff".repeat(32), whatLine = "Another one"))))
        goesForGood("the sheet", none, other) { rule.onAllNodes(tag(Ids.NBK_TOLD_OF_LOST) and inSheet()).fetchSemanticsNodes().isNotEmpty() }
    }

    @Test fun theQuestionForTheCardsNameGoesWithItsNotice() {
        val v = launch("nbk-notebook-waits-cards")
        val i = v.notebook.waitsFor.indexOfFirst { it.notice.wayOut == NbkWayOut.NAME_CARD }
        s.tap(tagIn(Ids.NBK_NAME_CARD, Ids.nbkWaitsFor(i)))
        type("Mia")
        val none = v.copy(notebook = v.notebook.copy(waitsFor = v.notebook.waitsFor.filterIndexed { at, _ -> at != i }))
        goesForGood("the question for the card's name", none, v) { dialogs() > 0 }
    }

    /** A lock takes the payment off the page, and the question about it: a tap would only ask for the unlock. */
    @Test fun theQuestionToGiveUpGoesWithItsPayment() {
        val v = launch("nbk-notebook-waiting")
        val asked = v.notebook.waiting.first { it.giveUp == NbkGiveUp.OFFERED }
        val others = v.copy(notebook = v.notebook.copy(waiting = v.notebook.waiting.filter { it.id != asked.id }))
        for (ended in listOf(s.fixture("nbk-notebook-locked"), others)) {
            s.tap(tagIn(Ids.NBK_GIVE_UP, Ids.nbkWaiting(asked.id)))
            goesForGood("the question to give up", ended, v) { dialogs() > 0 }
        }
    }

    /** Also when it is about other steps or cards by now: the answer would be about what is not shown any more. */
    @Test fun theQuestionToLetGoGoesWhenNothingCanBe() {
        val v = launch("nbk-notebook-missing")
        val missing = v.notebook.missing
        fun with(other: NbkMissing) = v.copy(notebook = v.notebook.copy(missing = other))
        val unsure = with(missing.copy(canLetGo = false))
        assertTrue("one of each is left", missing.steps.size > 1 && missing.cards.size > 1)
        val fewerSteps = with(missing.copy(steps = missing.steps.drop(1), stepLines = missing.stepLines.drop(1)))
        val fewerCards = with(missing.copy(cards = missing.cards.drop(1)))
        for (ended in listOf(s.fixture("nbk-notebook-locked"), unsure, fewerSteps, fewerCards)) {
            s.tap(tag(Ids.NBK_LET_GO_MISSING))
            goesForGood("the question to let go", ended, v) { dialogs() > 0 }
        }
    }

    @Test fun goneAndMissingThings() {
        val gone = launch("nbk-notebook-cards-gone").notebook
        rule.onNodeWithText(gone.goneCardsTitle).assertExists()
        s.tap(tag(Ids.NBK_TOLD_OF_CARDS), NbkAction.ToldOfCards(gone.goneCards.map { it.key }))
        val v = launch("nbk-notebook-missing").notebook
        waitsFor(v)
        s.reach(hasText(v.missing.title))
        rule.onNodeWithText(v.missing.title).assertExists()
        for (step in v.missing.stepLines) {
            // A step that is not known any more is its id.
            if (step.line.isNotEmpty()) rule.onNodeWithText(step.line).assertExists()
            for (paid in step.paid) rule.onNodeWithText(paid.line).assertExists()
        }
        assertTrue("one step is not known", v.missing.stepLines.any { it.line.isEmpty() })
        s.tap(tag(Ids.NBK_LET_GO_MISSING))
        s.tap(cancel())
        s.tap(tag(Ids.NBK_LET_GO_MISSING))
        inTheDialog(v.missing.askTitle)
        inTheDialog(v.missing.askText)
        s.tap(inDialog(Ids.NBK_LET_GO_MISSING), NbkAction.LetGoMissing(v.missing.steps, v.missing.cards.map { it.key }))
    }

    /** While nobody can say that they are gone, the text says what helps and nothing is offered. */
    @Test fun missingThingsThatMayStillBeThereAreNotLetGo() {
        val v = launch("nbk-notebook-missing-unsure").notebook
        assertFalse(v.missing.canLetGo)
        s.reach(hasText(v.missing.text))
        rule.onNodeWithText(v.missing.title).assertExists()
        rule.onNodeWithText(v.missing.text).assertExists()
        rule.onNode(tag(Ids.NBK_LET_GO_MISSING), useUnmergedTree = true).assertDoesNotExist()
        // The same page has the button once it can.
        val base = s.fixture("nbk-notebook-missing-unsure")
        launch(base.copy(notebook = base.notebook.copy(missing = base.notebook.missing.copy(canLetGo = true))))
        s.reach(tag(Ids.NBK_LET_GO_MISSING))
        rule.onNode(tag(Ids.NBK_LET_GO_MISSING)).assertExists()
    }

    @Test fun sendersClosedNotesAndLongNames() {
        for (name in listOf("senders", "closed-notes", "long")) {
            val v = launch("nbk-notebook-$name").notebook
            // The shell goes on by itself with the notes that are left ("closed-notes").
            assertEquals("the page asks for nothing by itself", emptyList<Action>(), s.actions())
            for (note in v.notes) {
                s.reach(tag(Ids.nbkNote(note.id)))
                rule.onNode(tag(Ids.nbkNoteFrom(note.id)), useUnmergedTree = true).assertExists()
            }
            assertLastIsFree(tag(Ids.nbkNote(v.notes.last().id)), fab = Ids.NBK_WRITE_NOTE)
        }
    }

    private fun inTheDialog(text: String) {
        assertTrue("no words to look for", text.isNotEmpty())
        rule.onNode(hasText(text) and hasAnyAncestor(isDialog()), useUnmergedTree = true).assertExists()
    }

    /** The row has what the from line does not say, and nothing of the longer text of the note's page. */
    @Test fun aRowSaysOnlyWhatTheFromLineDoesNot() {
        val base = s.fixture("nbk-notebook")
        val note = base.notebook.notes.first().copy(fromDetail = "The whole detail, for the page of the note", rowDetail = "")
        fun shown(n: NbkNote) = base.copy(notebook = base.notebook.copy(notes = listOf(n)))
        fun says(text: String) = rule.onAllNodes(hasText(text), useUnmergedTree = true).fetchSemanticsNodes().size
        launch(shown(note))
        s.reach(tag(Ids.nbkNote(note.id)))
        assertEquals(0, says(note.fromDetail))
        val named = note.copy(rowDetail = "Another card is named")
        launch(shown(named))
        s.reach(hasText(named.rowDetail))
        assertEquals(1, says(named.rowDetail))
        assertEquals(0, says(named.fromDetail))
    }

    @Test fun aLongNoteIsThreeLinesAndItsOtherLinesAreWhole() {
        val base = s.fixture("nbk-notebook")
        val note = base.notebook.notes.first().let {
            it.copy(text = "A very long note ".repeat(30), fromLine = "From somebody with a very long name ".repeat(4), rowDetail = "A long detail of the row ".repeat(6))
        }
        launch(base.copy(notebook = base.notebook.copy(notes = listOf(note))))
        assertEquals(3, s.lines(note.text))
        assertTrue(s.lines(note.fromLine) > 3)
        assertTrue(s.lines(note.rowDetail) > 3)
    }

    /** A private note open on the page keeps it out of screenshots; without one it does not. */
    @Test fun aPrivatePageIsNotCaptured() {
        for ((name, secure) in listOf("nbk-notebook" to true, "nbk-notebook-empty" to false, "nbk-notebook-locked" to false)) {
            val v = s.fixture(name)
            assertEquals(name, secure, v.notebook.showsPrivateText)
            s.launch(v, blocking = true)
            if (secure) assertTrue(name, s.isSecure()) else assertFalse(name, s.isSecure())
        }
        s.launch(s.fixture("nbk-notebook-empty"), blocking = true)
        assertFalse(s.isSecure())
    }
}
