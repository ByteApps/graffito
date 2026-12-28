package com.byteapps.graffito.platform

import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

/** The rules for waiting, holding and wiping, over a Block Store that reads an array when the store lands. */
class BlockStoreCoreTest {
    private class Fake : BlockStoreClient {
        var play = true
        var entry: ByteArray? = null
        val calls = mutableListOf<String>()

        /** What to do with the next answers instead of giving them at once. */
        val stores = ArrayDeque<(land: () -> Unit, done: (Int) -> Unit) -> Unit>()
        val reads = ArrayDeque<(give: () -> Unit, done: (Int, ByteArray?) -> Unit) -> Unit>()

        /** Every array handed out. */
        val given = mutableListOf<ByteArray>()

        override fun playServices() = play
        override fun screenLock() = true
        override fun endToEnd(done: (Int, Boolean) -> Unit) {
            calls += "endToEnd"
            done(Answer.OK, true)
        }

        override fun store(record: ByteArray, cloud: Boolean, done: (Int) -> Unit) {
            calls += "store"
            val land = { entry = record.copyOf() }
            stores.removeFirstOrNull()?.let { return it(land, done) }
            land()
            done(Answer.OK)
        }

        override fun read(done: (Int, ByteArray?) -> Unit) {
            calls += "read"
            val give = { done(Answer.OK, entry?.copyOf()?.also { given += it }) }
            reads.removeFirstOrNull()?.let { return it(give, done) }
            give()
        }
    }

    private val fake = Fake()
    private var main = false
    private fun core(waitMs: Long = 50) = BlockStoreCore(fake, { main }, waitMs)

    private val zeros = ByteArray(6)
    private fun record() = "record".toByteArray()

    /** Google reads the array after `storeBytes` has returned: it must still be whole then, and is wiped after. */
    @Test fun theArrayOfAStoreIsWhole_untilTheStoreHasEnded() {
        val array = record()
        fake.stores += { land, done -> thread { Thread.sleep(80); land(); done(Answer.OK) } }
        assertEquals(Answer.OK, core(waitMs = 5_000).store(array, true))
        assertArrayEquals(record(), fake.entry)
        assertArrayEquals(zeros, array)
    }

    /** The end of the wait is not the end of the store. */
    @Test fun aStoreWithoutAnAnswerKeepsItsArrayAndHoldsEverything() {
        val core = core()
        val array = record()
        var end: (() -> Unit)? = null
        fake.stores += { land, done -> end = { land(); done(Answer.OK) } }
        assertEquals(Answer.TIMED_OUT, core.store(array, true))
        assertArrayEquals("still to be read", record(), array)
        assertEquals(Answer.LATE_PENDING, core.lateStore())

        fake.calls.clear()
        val second = record()
        assertEquals(Answer.HELD, core.store(second, false))
        assertArrayEquals("not sent, so wiped", zeros, second)
        assertEquals(Answer.HELD, core.peek(ByteArray(16)))
        assertEquals(Answer.HELD, core.endToEnd())
        assertEquals(Answer.HELD, core.screenLock())
        assertEquals(Answer.HELD, core.holds(record()))
        val status = IntArray(1)
        assertNull(core.read(status))
        assertEquals(Answer.HELD, status[0])
        assertEquals(emptyList<String>(), fake.calls)

        end!!()
        assertArrayEquals("whole when it landed", record(), fake.entry)
        assertArrayEquals(zeros, array)
        assertEquals(Answer.LATE_ENDED_WELL, core.lateStore())
        assertEquals(1, core.holds(record()))
        assertEquals(Answer.OK, core.store(record(), true))
        assertEquals("only until the next store", Answer.LATE_NONE, core.lateStore())
    }

    /** A failure or a cancel ends the hold and wipes the array as well. */
    @Test fun aStoreThatFailsLateEndsTheHold() {
        val core = core()
        val array = record()
        var end: (() -> Unit)? = null
        fake.stores += { _, done -> end = { done(Answer.FAILED) } }
        assertEquals(Answer.TIMED_OUT, core.store(array, true))
        end!!()
        assertArrayEquals(zeros, array)
        assertEquals(Answer.LATE_ENDED_BADLY, core.lateStore())
        assertEquals(1, core.endToEnd())
    }

    @Test fun aStoreThatFailsOrIsNotSentWipesItsArray() {
        val core = core()
        for (status in listOf(Answer.SUSPENDED, Answer.NOT_SUPPORTED, Answer.ofStatus(8))) {
            val array = record()
            fake.stores += { _, done -> done(status) }
            assertEquals(status, core.store(array, true))
            assertArrayEquals(zeros, array)
        }
        val thrown = record()
        fake.stores += { _, _ -> throw IllegalStateException() }
        assertEquals(Answer.FAILED, core.store(thrown, true))
        assertArrayEquals(zeros, thrown)
        fake.play = false
        val unsent = record()
        assertEquals(Answer.NO_PLAY_SERVICES, core.store(unsent, true))
        assertArrayEquals(zeros, unsent)
        assertEquals("nothing is held after an answer", Answer.LATE_NONE, core.lateStore())
    }

    @Test fun everythingReadIsWiped() {
        val core = core()
        val tombstone = "graffito-backup-v1\ncleared\n".toByteArray()
        fake.entry = tombstone
        assertEquals(BackupRecord.CLEARED, core.peek(ByteArray(16)))
        val expected = tombstone.copyOf()
        assertEquals(1, core.holds(expected))
        assertArrayEquals(ByteArray(tombstone.size), expected)
        for (other in listOf(tombstone + 10, tombstone.copyOf(tombstone.size - 1), ByteArray(0))) {
            assertEquals(0, core.holds(other))
            assertTrue(other.all { it == 0.toByte() })
        }
        assertTrue(fake.given.size == 5 && fake.given.all { a -> a.all { it == 0.toByte() } })
        fake.entry = null
        assertEquals(BackupRecord.NONE, core.peek(ByteArray(16)))
        assertEquals(0, core.holds(tombstone.copyOf()))
    }

    /** Bytes that come after the wait are nobody's. */
    @Test fun aReadThatComesLateIsWiped() {
        val core = core()
        fake.entry = record()
        var give: (() -> Unit)? = null
        fake.reads += { g, _ -> give = g }
        assertEquals(Answer.TIMED_OUT, core.peek(ByteArray(16)))
        assertEquals(0, fake.given.size)
        give!!()
        assertArrayEquals(zeros, fake.given.single())
        assertEquals("a read holds nothing", 1, core.holds(record()))
    }

    /** One unseen read at a time, only while a store is held, and only with Play services. */
    @Test fun aHeldStoreIsNudgedByOneReadAtATime() {
        val core = core()
        core.nudge()
        assertEquals(emptyList<String>(), fake.calls)
        var end: ((Int) -> Unit)? = null
        fake.stores += { _, done -> end = done }
        core.store(record(), true)
        fake.calls.clear()
        fake.entry = record()

        fake.play = false
        core.nudge()
        assertEquals(emptyList<String>(), fake.calls)
        fake.play = true
        var give: (() -> Unit)? = null
        fake.reads += { g, _ -> give = g }
        repeat(3) { core.nudge() }
        assertEquals("one is unanswered", listOf("read"), fake.calls)
        give!!()
        assertArrayEquals(zeros, fake.given.single())
        core.nudge()
        assertEquals(listOf("read", "read"), fake.calls)
        assertTrue(fake.given.all { it.contentEquals(zeros) })
        end!!(Answer.OK)
        core.nudge()
        assertEquals(2, fake.calls.size)
    }

    /** Two threads: the second store is not sent while the first has no answer, waited for or not. */
    @Test fun aStoreIsHeldFromTheMomentItIsSent() {
        val core = core(waitMs = 5_000)
        val sent = CountDownLatch(1)
        var end: ((Int) -> Unit)? = null
        fake.stores += { _, done -> end = done; sent.countDown() }
        var first = Int.MIN_VALUE
        val t = thread { first = core.store(record(), true) }
        assertTrue(sent.await(5, TimeUnit.SECONDS))
        assertEquals(Answer.HELD, core.store(record(), false))
        end!!(Answer.OK)
        t.join(5_000)
        assertEquals(Answer.OK, first)
        assertEquals(1, fake.calls.size)
    }

    @Test fun nothingIsCalledOnTheMainThreadOrWithoutPlayServices() {
        val core = core()
        val status = IntArray(1)
        for ((set, answer) in listOf({ main = true } to Answer.MAIN_THREAD, { main = false; fake.play = false } to Answer.NO_PLAY_SERVICES)) {
            set()
            core.nudge()
            assertEquals(
                List(6) { answer },
                listOf(core.screenLock(), core.endToEnd(), core.peek(ByteArray(16)), core.holds(record()), core.store(record(), true),
                    core.read(status).let { status[0] }),
            )
        }
        assertEquals(emptyList<String>(), fake.calls)
    }

    @Test fun statusCodesKeepTheirMeaning() {
        assertEquals(Answer.SUSPENDED, Answer.ofStatus(20))
        assertEquals(Answer.NOT_SUPPORTED, Answer.ofStatus(40002))
        assertEquals(-1008, Answer.ofStatus(8))
        assertEquals(Answer.FAILED, Answer.ofStatus(-1))
        assertFalse((0..50_000).any { Answer.ofStatus(it) >= 0 })
    }
}
