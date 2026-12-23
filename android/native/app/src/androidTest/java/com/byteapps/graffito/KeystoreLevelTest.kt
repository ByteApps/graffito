package com.byteapps.graffito

import android.security.keystore.StrongBoxUnavailableException
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.security.ProviderException
import javax.crypto.AEADBadTagException
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeFalse
import org.junit.Before
import org.junit.BeforeClass
import org.junit.Test
import uniffi.graffito_ffi.storageRoundTrip
import uniffi.graffito_ffi.testHooksEnabled

/**
 * Steps 1 and 2 of plans/PLAN-graffito-android-keystore-hardening.md against the REAL AndroidKeyStore: a new key is
 * asked for in StrongBox and made in the TEE where there is none (every emulator), the level is reported, and a
 * failed attempt leaves no key and replaces none. A key is made only when the lookup finds none, never on a keystore
 * error, and one that fails its probe is replaced. Host tests cover the decisions (graffito-platform `level.rs`).
 */
class KeystoreLevelTest {
    companion object {
        @JvmStatic external fun nativeClassifyGenerate(t: Throwable): String

        /** One StrongBox `generateKey` with no fallback; refuses any account not named `bridge-test-*`. */
        @JvmStatic external fun nativeStrongBoxAttempt(account: String): String

        /** "none", "lookup" (getKey throws), "stand-in" (a TEE key plays the StrongBox one) or "probe" (and its probe throws). */
        @JvmStatic external fun nativeSetFault(word: String): Boolean

        /** The probe text as the key that failed its probe sealed it. */
        @JvmStatic external fun nativeTakeProbeBlob(): ByteArray

        /** The backend's real store; refuses any account not named `bridge-test-*`. */
        @JvmStatic external fun nativeStore(account: String, value: String): Boolean

        @BeforeClass @JvmStatic fun loadLibrary() {
            assertTrue("test build must have the test-hooks feature", testHooksEnabled())
            val bridge: Any = NativeBridge // its init block loads libgraffito_ffi
            check(bridge === NativeBridge)
        }
    }

    private val account = "bridge-test-level"
    private val alias = "graffito.$account"
    private val blob = File(InstrumentationRegistry.getInstrumentation().targetContext.filesDir, "kc-bridge_test_level.bin")

    @Before fun clean() {
        RealEnv.startCapture()
        wipe()
    }

    @After fun wipe() {
        assertTrue(nativeSetFault("none"))
        nativeTakeProbeBlob()
        Ks.store().deleteEntry(alias)
        blob.delete()
    }

    /** The `keystore create` lines after [from], once the level line that follows a finished store is in. */
    private fun createLinesOfAStore(from: Int): List<String> {
        fun mine() = RealEnv.cbLines().drop(from).filter { it.startsWith("keystore ") && it.contains("account=other") }
        val deadline = System.nanoTime() + 10_000_000_000L
        while (mine().none { it.startsWith("keystore level=") } && System.nanoTime() < deadline) Thread.sleep(20)
        assertTrue("the store logged its level: ${mine()}", mine().any { it.startsWith("keystore level=") })
        return mine().filter { it.startsWith("keystore create") }
    }

    @Test fun aNewKeyWorksAndReportsWhereItWasMade() {
        val from = RealEnv.cbLines().size
        assertTrue("store, load and delete round trip", storageRoundTrip(account))
        fun mine() = RealEnv.cbLines().drop(from).filter { it.startsWith("keystore ") && it.contains("account=other") }
        val deadline = System.nanoTime() + 10_000_000_000L
        while (mine().size < 3 && System.nanoTime() < deadline) Thread.sleep(20)
        TestEnv.record("new key: strongbox feature=${Ks.hasStrongBox} lines=${mine()}")
        // The same key made from the test's side, on a device without StrongBox, reports the same level.
        val want = if (Ks.hasStrongBox) "strongbox" else { Ks.makeOldStyleKey(alias); Ks.level(alias) }
        assertNotEquals("Android reports a level for this image", "unknown", want)
        val how = if (Ks.hasStrongBox) "made" else "unavailable"
        assertEquals(
            "one create, then the level at the store and at the load",
            listOf("keystore create account=other strongbox=$how") + List(2) { "keystore level=$want account=other" },
            mine(),
        )
    }

    @Test fun aFailedStrongBoxAttemptLeavesNoKeyBehind() {
        assumeFalse("needs a device without StrongBox", Ks.hasStrongBox)
        assertEquals("unavailable", nativeStrongBoxAttempt(account))
        assertFalse("no half-made alias", Ks.store().containsAlias(alias))
    }

    @Test fun aFailedStrongBoxAttemptDoesNotTouchAnExistingKey() {
        assumeFalse("needs a device without StrongBox", Ks.hasStrongBox)
        Ks.makeOldStyleKey(alias)
        val sealed = Ks.seal(alias, "marker".toByteArray())
        assertEquals("unavailable", nativeStrongBoxAttempt(account))
        assertArrayEquals("the key is still the same one", "marker".toByteArray(), Ks.open(alias, sealed))
    }

    @Test fun aStoreOverALiveAliasKeepsTheKey() {
        assertTrue(nativeStore(account, "first"))
        val before = blob.readBytes()
        val from = RealEnv.cbLines().size
        assertTrue(nativeStore(account, "second"))
        assertArrayEquals("the blob from before still opens", "first".toByteArray(), Ks.open(alias, before))
        assertArrayEquals("and so does the new one", "second".toByteArray(), Ks.open(alias, blob.readBytes()))
        assertEquals("no key was made", emptyList<String>(), createLinesOfAStore(from))
    }

    @Test fun aKeystoreErrorOnTheLookupFailsTheStoreAndTouchesNothing() {
        assertTrue(nativeStore(account, "first"))
        val before = blob.readBytes()
        assertTrue(nativeSetFault("lookup"))
        assertFalse("the store fails", nativeStore(account, "second"))
        assertArrayEquals("the blob is unchanged", before, blob.readBytes())
        assertArrayEquals("the key is still the same one", "first".toByteArray(), Ks.open(alias, before))
    }

    /** An error is not absence: a lookup by `containsAlias` would make a key here. */
    @Test fun aKeystoreErrorOnTheLookupNeverMakesAKey() {
        assertTrue(nativeSetFault("lookup"))
        assertFalse("the store fails", nativeStore(account, "first"))
        assertFalse("no key was made", Ks.store().containsAlias(alias))
        assertFalse("no blob was written", blob.exists())
    }

    @Test fun aNewKeyThatPassesTheProbeIsKept() {
        assertTrue(nativeSetFault("stand-in"))
        val from = RealEnv.cbLines().size
        assertTrue(nativeStore(account, "first"))
        assertEquals(listOf("keystore create account=other strongbox=made"), createLinesOfAStore(from))
        assertArrayEquals("first".toByteArray(), Ks.open(alias, blob.readBytes()))
    }

    @Test fun aNewKeyThatFailsTheProbeIsReplacedAndTheStoreSucceeds() {
        assertTrue(nativeSetFault("probe"))
        val from = RealEnv.cbLines().size
        assertTrue("the store goes on with the TEE key", nativeStore(account, "first"))
        assertEquals(listOf("keystore create account=other strongbox=probe-failed"), createLinesOfAStore(from))
        assertArrayEquals("the blob opens", "first".toByteArray(), Ks.open(alias, blob.readBytes()))
        val sealedByTheBadKey = nativeTakeProbeBlob()
        assertTrue("the probe ran", sealedByTheBadKey.isNotEmpty())
        assertThrows("the key that failed is gone", AEADBadTagException::class.java) { Ks.open(alias, sealedByTheBadKey) }

        // The key is an existing one now: a second store neither probes nor replaces it, fault still set.
        val first = blob.readBytes()
        val again = RealEnv.cbLines().size
        assertTrue(nativeStore(account, "second"))
        assertEquals("no key was made", emptyList<String>(), createLinesOfAStore(again))
        assertEquals("no probe ran", 0, nativeTakeProbeBlob().size)
        assertArrayEquals("the same key", "first".toByteArray(), Ks.open(alias, first))
    }

    @Test fun theHooksRefuseRealAccounts() {
        assertFalse(nativeStore("identity-key", "x"))
        assertEquals("refused", nativeStrongBoxAttempt("identity-key"))
    }

    /** The class names the Rust side looks up are the real ones, and only provider failures are retried. */
    @Test fun generateFailuresAreToldApartByClass() {
        assertEquals("unavailable", nativeClassifyGenerate(StrongBoxUnavailableException()))
        assertEquals("provider-error", nativeClassifyGenerate(ProviderException("StrongBoxUnavailableException")))
        assertEquals("failed", nativeClassifyGenerate(IllegalStateException("test")))
        assertEquals("failed", nativeClassifyGenerate(RuntimeException("wrapper", StrongBoxUnavailableException())))
    }
}
