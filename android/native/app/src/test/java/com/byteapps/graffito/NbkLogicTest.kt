package com.byteapps.graffito

import com.byteapps.graffito.ui.screens.nbk.formatBlockTime
import com.byteapps.graffito.ui.screens.nbk.rowStatusLine
import java.time.ZoneOffset
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkNew
import uniffi.graffito_shell.NbkNewest
import uniffi.graffito_shell.NbkNotReadable
import uniffi.graffito_shell.NbkNotice
import uniffi.graffito_shell.NbkRow
import uniffi.graffito_shell.NbkStatus
import uniffi.graffito_shell.NbkWayOut

class NbkLogicTest {
    private val dec2026 = 1_798_400_000_000L

    @Test fun theTimeOfABlockInThePhonesZone() {
        assertEquals("Dec 27, 14:05", formatBlockTime(1_798_380_300uL, dec2026, ZoneOffset.UTC, true, Locale.US))
        assertEquals("Dec 27, 3:05 PM", formatBlockTime(1_798_380_300uL, dec2026, ZoneOffset.ofHours(1), false, Locale.US))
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
}
