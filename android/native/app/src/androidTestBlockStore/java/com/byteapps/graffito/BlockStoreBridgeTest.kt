package com.byteapps.graffito

import android.content.Context
import androidx.test.platform.app.InstrumentationRegistry
import com.byteapps.graffito.platform.Answer
import com.byteapps.graffito.platform.BackupRecord
import com.byteapps.graffito.platform.BlockStoreBridge
import com.byteapps.graffito.platform.BlockStoreCore
import com.byteapps.graffito.platform.PlayBlockStore
import com.google.android.gms.auth.blockstore.Blockstore
import com.google.android.gms.auth.blockstore.DeleteBytesRequest
import com.google.android.gms.tasks.Tasks
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.BeforeClass
import org.junit.Test

/**
 * The bridge against the real Google Block Store of an emulator, which needs no Google Account for local calls.
 * Only with `-Pgraffito.blockStore=true`. When the real one reads the array it is given shows here alone. Entries
 * of its own name, and published test keys only; the test of the app's own entry refuses one that is in use.
 */
class BlockStoreBridgeTest {
    private val context: Context = InstrumentationRegistry.getInstrumentation().targetContext
    private val store = PlayBlockStore(context, NAME)
    private fun core() = BlockStoreCore(store, onMainThread = { false })
    private fun record(n: Int) = ByteArray(300) { (it * 7 + n).toByte() }

    /** The first calls after a boot can fail as "not supported" for about 40 s. */
    @Before fun waitUntilItAnswers() {
        val until = System.nanoTime() + 120_000_000_000
        while (core().peek(ByteArray(16)) < 0 && System.nanoTime() < until) Thread.sleep(1_000)
        assertEquals("Block Store does not answer", BackupRecord.NONE, core().peek(ByteArray(16)))
    }

    @After fun removeTheTestEntry() = delete(NAME)

    private fun delete(name: String) {
        Tasks.await(Blockstore.getClient(context).deleteBytes(DeleteBytesRequest.Builder().setKeys(listOf(name)).build()))
    }

    /** Wiped any earlier than the end of the store, nearly all of these would hold zeros. */
    @Test fun twoHundredStoresHoldTheirOwnBytesAndWipeTheirArrays() {
        val core = core()
        for (n in 1..200) {
            val array = record(n)
            assertEquals(Answer.OK, core.store(array, false))
            assertArrayEquals(ByteArray(300), array)
            val status = IntArray(1)
            assertArrayEquals("store $n", record(n), core.read(status))
            assertEquals(1, core.holds(record(n)))
        }
        assertEquals(0, core.holds(record(1)))
        assertEquals(Answer.LATE_NONE, core.lateStore())
    }

    /** `getBytes()` gives the array it holds, or a copy: what was looked at is wiped, and a new read is whole. */
    @Test fun wipingWhatWasReadDoesNotTouchTheEntry() {
        val core = core()
        core.store("graffito-backup-v1\ncleared\n".toByteArray(), false)
        repeat(3) { assertEquals(BackupRecord.CLEARED, core.peek(ByteArray(16))) }
    }

    @Test fun theMainThreadIsRefused() {
        var answer = 0
        InstrumentationRegistry.getInstrumentation().runOnMainSync { answer = BlockStoreBridge.peek(context, ByteArray(16)) }
        assertEquals(Answer.MAIN_THREAD, answer)
    }

    /** Rust, on a thread of its own, through every method of the bridge. */
    @Test fun rustReachesEveryMethod() {
        assumeTrue("needs a bridge built with --test-hooks --block-store", uniffi.graffito_ffi.testHooksEnabled())
        val kind = BlockStoreBridge.peek(context, ByteArray(16))
        assertTrue("the app's own entry is in use: $kind", kind == BackupRecord.NONE || kind == BackupRecord.CLEARED)
        try {
            assertEquals("", nativeCalls(RealEnv.ABANDON))
        } finally {
            delete(BackupRecord.ENTRY)
        }
    }

    companion object {
        private const val NAME = "graffito.test.bridge"

        @JvmStatic external fun nativeCalls(material: String): String

        /** JNA loads the bridge without linking these externals; the app's own load does. */
        @BeforeClass @JvmStatic fun loadLibrary() {
            val bridge: Any = NativeBridge // its init block loads libgraffito_ffi
            check(bridge === NativeBridge)
        }
    }
}
