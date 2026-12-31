package com.byteapps.graffito

import androidx.compose.runtime.saveable.SaverScope
import com.byteapps.graffito.ui.screens.nbk.OfThisProcess
import com.byteapps.graffito.ui.screens.nbk.formatBlockTime
import com.byteapps.graffito.ui.screens.nbk.mayStillShow
import com.byteapps.graffito.ui.screens.nbk.rowStatusLine
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.NbkByYou
import uniffi.graffito_shell.NbkClosed
import uniffi.graffito_shell.NbkFrom
import uniffi.graffito_shell.NbkKind
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkMissing
import uniffi.graffito_shell.NbkNew
import uniffi.graffito_shell.NbkNewest
import uniffi.graffito_shell.NbkNotReadable
import uniffi.graffito_shell.NbkNote
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkPlace
import uniffi.graffito_shell.NbkRow
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWayOut

class NbkLogicTest {
    private val dec2026 = 1_798_400_000_000L

    @Test fun theTimeOfABlockInThePhonesZone() {
        assertEquals("Dec 27, 14:05", formatBlockTime(1_798_380_300uL, dec2026, ZoneOffset.UTC, true, Locale.US))
        assertEquals("Dec 27, 3:05 PM", formatBlockTime(1_798_380_300uL, dec2026, ZoneOffset.ofHours(1), false, Locale.US))
    }

    /** An open dialog and its typed name outlive a rotation, not a restart of the app. */
    @Test fun anotherProcessTakesNothingOver() {
        fun <T : Any> through(value: T, otherwise: T, reader: String): T {
            val saved = with(OfThisProcess(otherwise, "one")) { with(SaverScope { true }) { save(value) } }
            return OfThisProcess(otherwise, reader).restore(saved)
        }
        assertEquals(true, through(true, false, "one"))
        assertEquals("Garden", through("Garden", "", "one"))
        assertEquals(false, through(true, false, "two"))
        assertEquals("", through("Garden", "", "two"))
    }

    @Test fun anotherYearIsNamed() {
        assertEquals("Dec 27, 2026, 14:05", formatBlockTime(1_798_380_300uL, dec2026 + 20L * 86_400_000L, ZoneOffset.UTC, true, Locale.US))
    }

    private fun row(status: NbkStatus) = NbkRow(1u, "Garden", null, null, "", NbkNewest.NO_NOTES, "", null, status, "Says so")

    private fun page(status: NbkStatus, notice: NbkNotice) =
        NbkListView(true, status, notice, emptyList(), emptyList(), "", NbkNew.Ready, "")

    private fun notice(way: NbkWayOut) = NbkNotice("Title", "Text", "", way)

    @Test fun aRowDoesNotRepeatTheStatusOfThePage() {
        val locked = NbkStatus.NotReadable(NbkNotReadable.LOCKED)
        assertEquals("", rowStatusLine(row(locked), page(locked, notice(NbkWayOut.UNLOCK))))
        val first = NbkStatus.Searching(first = true, ownNode = false)
        assertEquals("", rowStatusLine(row(NbkStatus.Searching(first = false, ownNode = false)), page(first, notice(NbkWayOut.NOTHING))))
    }

    @Test fun aRowKeepsAStatusOfItsOwn() {
        val opening = NbkStatus.NotReadable(NbkNotReadable.OPENING)
        val locked = NbkStatus.NotReadable(NbkNotReadable.LOCKED)
        assertEquals("Says so", rowStatusLine(row(opening), page(locked, notice(NbkWayOut.UNLOCK))))
        assertEquals("Says so", rowStatusLine(row(NbkStatus.NeedsOwner), page(NbkStatus.UpToDate, NbkNotice("", "", "", NbkWayOut.NOTHING))))
        // Nothing of the page says it.
        assertEquals("Says so", rowStatusLine(row(locked), page(locked, NbkNotice("", "", "", NbkWayOut.NOTHING))))
        // "Look further" is not about the status.
        assertEquals("Says so", rowStatusLine(row(locked), page(locked, notice(NbkWayOut.LOOK_FURTHER))))
    }

    private fun note(id: String, text: String, closed: NbkClosed?) = NbkNote(
        id, NbkFrom.Myself, null, NbkByYou.Nothing, false, "You", "", NbkKind.Private(false), "Private", closed, text, NbkPlace.Waiting, "Waiting", null, false, "",
    )

    private fun notebook(number: UInt, name: String, status: NbkStatus, notes: List<NbkNote>): NbkView {
        val none = NbkNotice("", "", "", NbkWayOut.NOTHING)
        return NbkView(
            number, name, status, none, null, "", false, notes, none, notes.any { it.closed == null }, false, emptyList(), emptyList(), emptyList(),
            emptyList(), "", NbkMissing(emptyList(), emptyList(), "", "", emptyList(), "", "", false), "",
        )
    }

    @Test fun aLeavingPageKeepsItsTextsOnlyWhileTheNotebookIsOpen() {
        val last = notebook(0u, "Diary", NbkStatus.UpToDate, listOf(note("a", "Secret", null), note("b", "Another", null)))
        val closed = listOf(note("a", "Not opened yet.", NbkClosed.NOT_YET), note("b", "Not opened yet.", NbkClosed.NOT_YET))
        fun live(number: UInt = 0u, name: String = "Diary", status: NbkStatus = NbkStatus.UpToDate, notes: List<NbkNote> = closed) =
            notebook(number, name, status, notes)
        assertTrue("left", mayStillShow(last, live()))
        for (status in listOf(NbkStatus.Searching(false, false), NbkStatus.ServerUnreachable(false), NbkStatus.NeedsOwner))
            assertTrue("$status", mayStillShow(last, live(status = status)))
        assertTrue("a note came meanwhile", mayStillShow(last, live(notes = listOf(note("c", "New", null)) + closed)))
        // A lock and the opening after it as one change: nothing was asked since.
        assertFalse("opened again", mayStillShow(last, live(status = NbkStatus.NotAsked)))
        for (why in NbkClosed.entries - NbkClosed.NOT_YET)
            assertFalse("$why", mayStillShow(last, live(notes = listOf(closed[0], note("b", "Closed", why)))))
        assertFalse("open again", mayStillShow(last, live(notes = last.notes)))
        // What was closed before may be closed in any way, and a public note has no lock.
        val some = notebook(0u, "Diary", NbkStatus.UpToDate, listOf(note("a", "Secret", null), note("b", "Password", NbkClosed.PASSWORD_NEEDED), note("c", "Hello", null).copy(kind = NbkKind.Public)))
        assertTrue("only what was open counts", mayStillShow(some, live(notes = listOf(closed[0]) + some.notes.drop(1))))
        val shut = notebook(0u, "Diary", NbkStatus.NotAsked, closed)
        assertTrue("nothing was open", mayStillShow(shut, live(status = NbkStatus.NotAsked)))
        for (why in NbkNotReadable.values()) assertFalse("$why", mayStillShow(last, live(status = NbkStatus.NotReadable(why))))
        // What the shell has without a wallet: its number is the first notebook's, and it is not "locked".
        assertFalse("erased", mayStillShow(last, live(name = "", status = NbkStatus.NotAsked, notes = emptyList())))
        assertFalse("other notes", mayStillShow(last, live(notes = closed.take(1))))
        assertFalse("another notebook", mayStillShow(last, live(number = 1u)))
        assertFalse("another name", mayStillShow(last, live(name = "Family")))
    }
}
