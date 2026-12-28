package com.byteapps.graffito.platform

import java.security.MessageDigest
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

/**
 * What an answer is: from zero up a result, below it one of these, or `-1000 - <status code>`. The same numbers
 * are in Rust (`error_of` in `block_store_jni.rs`).
 */
internal object Answer {
    const val OK = 0
    const val TIMED_OUT = -1
    const val HELD = -2
    const val NO_PLAY_SERVICES = -3
    const val MAIN_THREAD = -4
    const val FAILED = -5
    const val SUSPENDED = -6
    const val NOT_SUPPORTED = -7

    /** For the status code of an error of Play services. */
    fun ofStatus(code: Int): Int = when (code) {
        20 -> SUSPENDED // CONNECTION_SUSPENDED_DURING_CALL: it may have landed
        40002 -> NOT_SUPPORTED // FEATURE_NOT_SUPPORTED: can pass within a minute
        in 0..1_000_000 -> -1000 - code
        else -> FAILED
    }

    const val LATE_NONE = 0
    const val LATE_PENDING = 1
    const val LATE_ENDED_WELL = 2
    const val LATE_ENDED_BADLY = 3
}

/**
 * The calls themselves. Each `done` is called exactly once when the call has ended, however it ended (well, with
 * an error, cancelled), on any thread, or never. A call that throws has not been made.
 */
internal interface BlockStoreClient {
    fun playServices(): Boolean
    fun screenLock(): Boolean
    fun endToEnd(done: (status: Int, yes: Boolean) -> Unit)

    /** [record] is read at any time until [done]. */
    fun store(record: ByteArray, cloud: Boolean, done: (status: Int) -> Unit)
    fun read(done: (status: Int, record: ByteArray?) -> Unit)
}

/**
 * Waits for the answers, wipes the arrays and holds a store that has no answer yet. Nothing here knows what a
 * record is for, and nothing here is logged.
 *
 * - The array of a store is wiped when the store has ended, never earlier: Block Store reads it after the call has
 *   returned, and would store zeros and say OK. If the store never ends, neither does the array.
 * - The array of a read is wiped as soon as it has been looked at; one that comes after the wait has ended is
 *   wiped unseen.
 * - From the moment a store is sent until it has ended every other call is refused, so no store can land after a
 *   later one of this process.
 *
 * Every call blocks for up to [waitMs] and refuses the main thread.
 */
internal class BlockStoreCore(
    private val client: BlockStoreClient,
    private val onMainThread: () -> Boolean,
    private val waitMs: Long = 10_000,
) {
    /** An answer that somebody waits for, for a while. What comes later goes to [late]. */
    private class Waiter<T : Any>(private val late: (T) -> Unit) {
        private val given = CountDownLatch(1)
        private var value: T? = null
        private var over = false

        fun give(v: T) {
            synchronized(this) {
                if (!over && value == null) {
                    value = v
                    given.countDown()
                    return
                }
            }
            late(v)
        }

        fun await(ms: Long): T? {
            try {
                given.await(ms, TimeUnit.MILLISECONDS)
            } catch (e: InterruptedException) {
                Thread.currentThread().interrupt()
            }
            return synchronized(this) {
                over = true
                value
            }
        }
    }

    private class Read(val status: Int, val record: ByteArray?)

    private class Store(val record: ByteArray) {
        val ended = CountDownLatch(1)
        var status: Int? = null
        var late = false
    }

    // Guarded by `this`.
    private var held: Store? = null
    private var lateStore = Answer.LATE_NONE
    private var discarding = false

    private fun refusal(): Int? = try {
        when {
            onMainThread() -> Answer.MAIN_THREAD
            synchronized(this) { held != null } -> Answer.HELD
            !client.playServices() -> Answer.NO_PLAY_SERVICES
            else -> null
        }
    } catch (e: Throwable) {
        Answer.FAILED
    }

    /** 1 with a screen lock, 0 without. */
    fun screenLock(): Int = refusal() ?: if (client.screenLock()) 1 else 0

    /** 1 when a backup is end-to-end encrypted, 0 when not. */
    fun endToEnd(): Int {
        refusal()?.let { return it }
        val waiter = Waiter<Int> {}
        try {
            client.endToEnd { status, yes -> waiter.give(if (status != Answer.OK) status else if (yes) 1 else 0) }
        } catch (e: Exception) {
            return Answer.FAILED
        }
        return waiter.await(waitMs) ?: Answer.TIMED_OUT
    }

    private fun fetch(): Read {
        refusal()?.let { return Read(it, null) }
        val waiter = Waiter<Read> { it.record?.fill(0) }
        try {
            client.read { status, record -> waiter.give(Read(status, record)) }
        } catch (e: Exception) {
            waiter.await(0)?.record?.fill(0)
            return Read(Answer.FAILED, null)
        }
        return waiter.await(waitMs) ?: Read(Answer.TIMED_OUT, null)
    }

    /** The kind of the entry ([BackupRecord]), with its id or token in [id]. */
    fun peek(id: ByteArray): Int {
        val read = fetch()
        val record = read.record
        try {
            if (read.status != Answer.OK) return read.status
            return if (record == null) BackupRecord.NONE else BackupRecord.peek(record, id)
        } finally {
            record?.fill(0)
        }
    }

    /** 1 when the entry is exactly [expected], 0 when not. Wipes both. */
    fun holds(expected: ByteArray): Int {
        var record: ByteArray? = null
        try {
            val read = fetch()
            record = read.record
            if (read.status != Answer.OK) return read.status
            return if (record != null && MessageDigest.isEqual(record, expected)) 1 else 0
        } finally {
            record?.fill(0)
            expected.fill(0)
        }
    }

    /** The entry, or null when there is none or `status[0]` is an error. The caller wipes it. */
    fun read(status: IntArray): ByteArray? {
        val read = fetch()
        status[0] = read.status
        if (read.status == Answer.OK) return read.record
        read.record?.fill(0)
        return null
    }

    /** Send ONE store. [record] belongs to this object from now on. */
    fun store(record: ByteArray, cloud: Boolean): Int {
        refusal()?.let {
            record.fill(0) // not sent
            return it
        }
        val store = Store(record)
        synchronized(this) {
            held = store
            lateStore = Answer.LATE_NONE
        }
        try {
            client.store(record, cloud) { ended(store, it) }
        } catch (e: Exception) {
            ended(store, Answer.FAILED)
        }
        try {
            store.ended.await(waitMs, TimeUnit.MILLISECONDS)
        } catch (e: InterruptedException) {
            Thread.currentThread().interrupt()
        }
        return synchronized(this) {
            store.status ?: Answer.TIMED_OUT.also { store.late = true }
        }
    }

    private fun ended(store: Store, status: Int) {
        synchronized(this) {
            if (store.status != null) return
            store.record.fill(0)
            store.status = status
            if (held === store) held = null
            if (store.late) lateStore = if (status == Answer.OK) Answer.LATE_ENDED_WELL else Answer.LATE_ENDED_BADLY
        }
        store.ended.countDown()
    }

    /** What became of a store that had no answer in time. No call. */
    fun lateStore(): Int = synchronized(this) { if (held != null) Answer.LATE_PENDING else lateStore }

    /**
     * While a store is held: one read whose bytes are wiped unseen, because a held store was seen to end only when
     * the process made another call. Never a second one while one is unanswered. Does not wait.
     */
    fun nudge() {
        if (onMainThread()) return
        synchronized(this) {
            if (held == null || discarding) return
            discarding = true
        }
        val over = { synchronized(this) { discarding = false } }
        try {
            if (!client.playServices()) return over()
            client.read { _, record ->
                record?.fill(0)
                over()
            }
        } catch (e: Exception) {
            over()
        }
    }
}
