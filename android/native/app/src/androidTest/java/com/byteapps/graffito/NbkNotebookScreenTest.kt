package com.byteapps.graffito

import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.hasText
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
        s.tapSending(tag(Ids.NAV_BACK), Action.Ui(UiAction.NavBack))
        for (note in v.notes) {
            s.tap(tagIn(Ids.NBK_OPEN_NOTE, Ids.nbkNote(note.id)), NbkAction.OpenNote(note.id))
            if (note.from !is NbkFrom.Myself) {
                s.tap(tagIn(Ids.NBK_ABOUT_SENDER, Ids.nbkNote(note.id)), NbkAction.AboutSender(note.id, true))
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

    @Test fun whatWasLostIsLookedAt() {
        val v = launch("nbk-notebook-lost").notebook
        s.tap(tagIn(Ids.NBK_TOLD_OF_LOST, Ids.nbkWaitsFor(0)))
        s.scrollToTheEnd()
        rule.onNodeWithText(v.lost.last().whatLine).assertExists()
        s.tap(tag(Ids.NBK_TOLD_OF_LOST) and inSheet(), NbkAction.ToldOfLost(v.lost.map { it.id }))
    }

    @Test fun goneAndMissingThings() {
        val gone = launch("nbk-notebook-cards-gone").notebook
        s.tap(tag(Ids.NBK_TOLD_OF_CARDS), NbkAction.ToldOfCards(gone.goneCards.map { it.key }))
        val v = launch("nbk-notebook-missing").notebook
        waitsFor(v)
        s.tap(tag(Ids.NBK_LET_GO_MISSING))
        s.tap(cancel())
        s.tap(tag(Ids.NBK_LET_GO_MISSING))
        s.tap(inDialog(Ids.NBK_LET_GO_MISSING), NbkAction.LetGoMissing(v.missing.steps, v.missing.cards.map { it.key }))
    }

    @Test fun sendersClosedNotesAndLongNames() {
        for (name in listOf("senders", "closed-notes", "long")) {
            val v = launch("nbk-notebook-$name").notebook
            if (name == "closed-notes") assertTrue("unfinished: it asks once", Action.Nbk(NbkAction.Refresh) in s.actions())
            for (note in v.notes) {
                s.reach(tag(Ids.nbkNote(note.id)))
                rule.onNode(tag(Ids.nbkNoteFrom(note.id)), useUnmergedTree = true).assertExists()
            }
            assertLastIsFree(tag(Ids.nbkNote(v.notes.last().id)), fab = Ids.NBK_WRITE_NOTE)
        }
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
