package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.statusWord
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.graffito_shell.NoteStatus

/** The one status word of Notes, Activity and a note's own screen. It is plain text there, so a screen reader says the same. */
class StatusWordTest {
    @Test
    fun everyStatusIsInPlainWords() {
        assertEquals(
            mapOf(NoteStatus.PENDING to "Pending", NoteStatus.CONFIRMED to "Confirmed", NoteStatus.ORPHANED to "Can't be published", NoteStatus.DROPPED to "Dropped"),
            NoteStatus.entries.associateWith(::statusWord),
        )
    }
}
