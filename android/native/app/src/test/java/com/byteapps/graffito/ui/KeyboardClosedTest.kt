package com.byteapps.graffito.ui

import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.yield
import org.junit.Assert.assertEquals
import org.junit.Test

/** When a closing of the keyboard counts. The test itself says when the wait is over, so no clock is involved. */
class KeyboardClosedTest {
    private val up = KeyboardSeen(front = true, up = true)
    private val down = KeyboardSeen(front = true, up = false)
    private val awayUp = KeyboardSeen(front = false, up = true)
    private val awayDown = KeyboardSeen(front = false, up = false)

    /** The number of closings after [steps]: a [KeyboardSeen] is seen, null lets the running wait end. */
    private fun closings(vararg steps: KeyboardSeen?): Int = runBlocking {
        val seen = Channel<KeyboardSeen>(Channel.UNLIMITED)
        val waits = Channel<Unit>(Channel.RENDEZVOUS)
        var closed = 0
        val job = launch { seen.receiveAsFlow().eachClosing({ waits.receive() }) { closed++ } }
        suspend fun settled() = repeat(20) { yield() }
        for (s in steps) {
            if (s == null) waits.trySend(Unit) else seen.send(s)
            settled()
        }
        job.cancel()
        closed
    }

    @Test fun eachClosingCountsOnce() {
        assertEquals(1, closings(down, up, null, down, null))
        assertEquals("still away", 1, closings(down, up, null, down, null, down, null))
        assertEquals(2, closings(up, null, down, null, up, null, down, null))
    }

    @Test fun aPageWithoutAKeyboardAndAnotherHeightAreNoClosing() {
        assertEquals(0, closings(down, null, down, null))
        assertEquals("the height changes, the keyboard stays up", 0, closings(up, null, up, null, up, null))
        assertEquals("away and back at once, as between two keyboards", 0, closings(up, null, down, up, null))
        assertEquals("and the closing after that counts", 1, closings(up, null, down, up, null, down, null))
    }

    @Test fun goingToTheBackgroundIsNoClosing() {
        assertEquals("the focus goes first", 0, closings(up, null, awayUp, awayDown, null, down, null))
        assertEquals("the keyboard goes first", 0, closings(up, null, down, awayDown, null, down, null))
        assertEquals("the keyboard goes at the return", 0, closings(up, null, awayUp, up, down, null))
        assertEquals("a closing after the return counts", 1, closings(up, null, awayUp, up, null, down, null))
    }
}
