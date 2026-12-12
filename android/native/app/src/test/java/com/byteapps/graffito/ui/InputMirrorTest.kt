package com.byteapps.graffito.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** Contract 5, "Inputs vs shell writes": the shell's value wins on a conflict, even mid-typing. */
class InputMirrorTest {
    @Test fun typingIsSentOnceAndNotEchoedBack() {
        val m = InputMirror("")
        assertTrue(m.onUser("a"))
        assertFalse("same text again sends nothing", m.onUser("a"))
        // The shell's getter returns what the UI last wrote: no conflict.
        assertNull(m.onShell("a"))
    }

    @Test fun aShellWriteReplacesTheFieldEvenWhileTyping() {
        // The UI sent "abc"; the shell pasted "seed words" before it applied it and rejected the input.
        val m = InputMirror("")
        m.onUser("abc")
        assertEquals("seed words", m.onShell("seed words"))
        // The user then types on top of the replacement; that is a new input.
        assertTrue(m.onUser("seed wordsx"))
    }

    @Test fun anInputNewerThanTheSnapshotIsNotRevertedWhenTheShellValueIsWhatWasSent() {
        val m = InputMirror("")
        m.onUser("ab")
        m.onUser("abc")
        // A late re-read that still carries "abc" (the last sent) changes nothing.
        assertNull(m.onShell("abc"))
    }

    @Test fun theShellClearingTheFieldIsAChange() {
        val m = InputMirror("x")
        assertEquals("", m.onShell(""))
        assertFalse(m.onUser(""))
    }

    @Test fun flagsFollowTheSameRule() {
        val m = InputMirror(false)
        assertTrue(m.onUser(true))
        assertEquals(false, m.onShell(false))
    }
}
