package com.byteapps.graffito

import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_ffi.storageProbe
import uniffi.graffito_ffi.storageRoundTrip
import uniffi.graffito_ffi.testHooksEnabled

class StorageTest {
    /**
     * Native-app storage equals what the Slint app (NativeActivity) uses:
     * the data dir is Context.getFilesDir(), the blob is kc-<account>.bin
     * inside it, the Keystore alias is graffito.<account>, and the plain
     * (non-gated) store path round-trips through the real Android keystore.
     */
    @Test
    fun storageMatchesSlintApp() {
        val ctx = InstrumentationRegistry.getInstrumentation().targetContext
        assertTrue("test build must have the test-hooks feature", testHooksEnabled())
        val probe = storageProbe()
        assertNotNull("storage_probe unavailable (test-hooks build?)", probe)
        assertEquals(ctx.filesDir.absolutePath, probe!!.dataDir)
        assertEquals(File(ctx.filesDir, "kc-bridge_probe.bin").path, probe.blobPath)
        assertEquals("graffito.bridge-probe", probe.keystoreAlias)
        assertTrue(storageRoundTrip("bridge-test-roundtrip"))
        // The hook refuses real accounts and must leave no blob behind.
        assertFalse(storageRoundTrip("identity-key"))
        assertFalse(File(ctx.filesDir, "kc-identity_key.bin").exists())
        assertFalse(File(ctx.filesDir, "kc-bridge_test_roundtrip.bin").exists())
    }
}
