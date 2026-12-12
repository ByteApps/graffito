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
        // A snapshot that still holds the old value is a stale echo, not a rewrite (see InputMirror).
        assertNull(m.onShell(false))
        assertNull(m.onShell(true))
    }

    @Test fun anOlderSnapshotAfterFurtherTypingIsAnEchoNotARewrite() {
        val m = InputMirror("")
        m.onUser("a"); m.onUser("ab")
        assertNull("snapshot of 'a' arrives after 'ab' was typed", m.onShell("a"))
        assertEquals("ab", m.lastSent)
        assertNull(m.onShell("ab"))
    }

    @Test fun aThirdKeystrokeIsNotLostBehindStaleEchoes() {
        val m = InputMirror("")
        assertTrue(m.onUser("a")); assertTrue(m.onUser("ab"))
        assertNull(m.onShell("a"))
        assertTrue(m.onUser("abc"))
        assertNull(m.onShell("ab"))
        assertNull(m.onShell("abc"))
        assertEquals("abc", m.lastSent)
    }

    @Test fun aGenuineShellRewriteIsAppliedAndStartsTheHistoryOver() {
        val m = InputMirror("")
        m.onUser("a"); m.onUser("ab")
        assertEquals("pasted", m.onShell("pasted"))
        assertNull("an older snapshot is now stale", m.onShell("pasted"))
        assertTrue(m.onUser("pastedx"))
        assertNull(m.onShell("pasted"))
        assertEquals("pastedx", m.lastSent)
    }
}
