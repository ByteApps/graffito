package com.byteapps.graffito

import androidx.compose.ui.test.junit4.createEmptyComposeRule
import org.json.JSONObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Rule
import org.junit.Test

/**
 * The real-mode tests wipe the key slot, so they must never wipe a key they did not create:
 * a refused run (a key already exists, no marker) leaves the blob byte for byte as it was.
 * The planted blob is a dummy, removed by the test itself; the test is skipped if a real one exists.
 */
class RealEnvSafetyTest {
    @get:Rule val rule = createEmptyComposeRule()

    @Test
    fun aKeyWithoutAMarkerSurvivesARefusedRun() {
        val blob = RealEnv.blob
        org.junit.Assume.assumeFalse("a key exists already; not touching it", blob.exists())
        val dummy = ByteArray(32) { 7 }
        blob.writeBytes(dummy)
        try {
            assertFalse("no run owns the slot", RealEnv.runOwnsKey())
            val d = ComposeFlowDriver(rule)
            try {
                d.prepare(FlowPreconditions(JSONObject("""{"fresh_identity":true}""")))
                fail("the run must be refused")
            } catch (e: IllegalStateException) {
                assertTrue(e.message.orEmpty(), "refusing" in e.message.orEmpty())
            } finally {
                d.close()
            }
            RealEnv.wipeKey() // even a direct wipe without a marker does nothing
            assertTrue("the planted blob survived", blob.exists())
            assertArrayEquals(dummy, blob.readBytes())
            assertFalse("a refused run claims nothing", RealEnv.runOwnsKey())
        } finally {
            blob.delete()
        }
    }

    @Test
    fun aRunThatPassedTheGuardOwnsAndReleasesTheSlot() {
        org.junit.Assume.assumeFalse("a key exists already; not touching it", RealEnv.blob.exists())
        RealEnv.requireNoKey()
        try {
            assertTrue(RealEnv.runOwnsKey())
            RealEnv.blob.writeBytes(ByteArray(8))
        } finally {
            RealEnv.endRun()
        }
        assertFalse(RealEnv.blob.exists())
        assertFalse(RealEnv.runOwnsKey())
    }
}
