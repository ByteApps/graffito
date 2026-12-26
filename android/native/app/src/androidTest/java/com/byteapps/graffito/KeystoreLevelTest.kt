package com.byteapps.graffito

import android.app.KeyguardManager
import android.os.Build
import android.security.keystore.StrongBoxUnavailableException
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.security.InvalidKeyException
import java.security.ProviderException
import java.util.concurrent.Callable
import java.util.concurrent.CyclicBarrier
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import javax.crypto.AEADBadTagException
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeFalse
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.BeforeClass
import org.junit.Test
import uniffi.graffito_ffi.storageRoundTrip
import uniffi.graffito_ffi.testHooksEnabled

/**
 * Steps 1 and 2 of plans/PLAN-graffito-android-keystore-hardening.md against the REAL AndroidKeyStore: a new key is
 * asked for in StrongBox and made in the TEE where there is none (every emulator), the level is reported, and a
 * failed attempt leaves no key and replaces none. A key is made only when the lookup finds none, never on a keystore
 * error, and one that fails its probe is replaced. Step 3: from API 36 a wallet's new key needs the phone unlocked, and
 * a locked phone is answered as "locked", with nothing lost or replaced. Host tests cover the decisions (graffito-platform `level.rs`).
 */
class KeystoreLevelTest {
    companion object {
        @JvmStatic external fun nativeClassifyGenerate(t: Throwable): String

        /** One StrongBox `generateKey` with no fallback; refuses any account not named `bridge-test-*`. */
        @JvmStatic external fun nativeStrongBoxAttempt(account: String): String

        /** "none", "lookup" (getKey throws), "stand-in" (a TEE key plays the StrongBox one) "probe" (and its probe throws) or "probe-tee" (and so does making the TEE key).
         *  "as-seed": no fault, but a new key gets the parameters a wallet's seed gets; "as-seed-refused": and making one that needs the phone unlocked throws; "as-seed-probe": and its probe does;
         *  "as-seed-late": and the Keystore refuses the first two probes as "locked"; "as-seed-locked": and every probe. */
        @JvmStatic external fun nativeSetFault(word: String): Boolean

        /** The probe text as the key that failed its probe sealed it. */
        @JvmStatic external fun nativeTakeProbeBlob(): ByteArray

        /** The backend's real store; refuses any account not named `bridge-test-*`. */
        @JvmStatic external fun nativeStore(account: String, value: String): Boolean

        /** The same store: "ok", "locked", "key-lost" or "failed". */
        @JvmStatic external fun nativeStoreAnswer(account: String, value: String): String

        /** The backend's real load, with no prompt: "ok:<value>", "not-found", "locked", "key-lost" or "failed". */
        @JvmStatic external fun nativeLoad(account: String): String

        /** Wipes `bytes` as a load or store does, with `pending` thrown first when it is not null. */
        @JvmStatic external fun nativeWipeBytes(bytes: ByteArray, pending: Throwable?)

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

    /**
     * The `keystore create` lines of the one store made since [from], once its last line is in: the level that follows
     * its "keychain store". A load logs a level too, and that of the load before can arrive after [from] (CI, 2026-12-26).
     */
    private fun createLinesOfAStore(from: Int): List<String> {
        fun mine() = RealEnv.cbLines().drop(from)
        fun done(l: List<String>) = l.dropWhile { !it.startsWith("keychain store ") }.any { it.startsWith("keystore level=") && it.contains("account=other") }
        val deadline = System.nanoTime() + 10_000_000_000L
        while (!done(mine()) && System.nanoTime() < deadline) Thread.sleep(20)
        assertTrue("the store logged its level: ${mine()}", done(mine()))
        return mine().filter { it.startsWith("keystore create") && it.contains("account=other") }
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

    /** What a process that died before the probe leaves: a key, and no blob. */
    @Test fun aLeftoverKeyThatFailsItsProbeIsReplacedAndTheSecretLoads() {
        Ks.makeOldStyleKey(alias)
        val sealedByTheLeftover = Ks.seal(alias, "marker".toByteArray())
        assertTrue(nativeSetFault("probe"))
        val from = RealEnv.cbLines().size
        assertTrue(nativeStore(account, "first"))
        assertEquals(listOf("keystore create account=other strongbox=probe-failed"), createLinesOfAStore(from))
        assertTrue("the probe ran", nativeTakeProbeBlob().isNotEmpty())
        assertThrows("the leftover key is gone", AEADBadTagException::class.java) { Ks.open(alias, sealedByTheLeftover) }
        assertNotEquals("strongbox", Ks.level(alias))
        assertArrayEquals("the secret loads", "first".toByteArray(), Ks.open(alias, blob.readBytes()))
    }

    @Test fun aKeyNextToABlobIsNeverProbedOrReplaced() {
        Ks.makeOldStyleKey(alias)
        val before = Ks.seal(alias, "first".toByteArray())
        blob.writeBytes(before)
        assertTrue(nativeSetFault("probe"))
        val from = RealEnv.cbLines().size
        assertTrue(nativeStore(account, "second"))
        assertEquals("no key was made", emptyList<String>(), createLinesOfAStore(from))
        assertEquals("no probe ran", 0, nativeTakeProbeBlob().size)
        assertArrayEquals("the same key", "first".toByteArray(), Ks.open(alias, before))
        assertArrayEquals("second".toByteArray(), Ks.open(alias, blob.readBytes()))
    }

    /** With "probe" set, a StrongBox attempt would log `probe-failed` and leave a probe blob. */
    @Test fun aBlobWhoseKeyIsGoneGetsATeeKeyWithNoStrongBoxAttempt() {
        assertTrue(nativeStore(account, "first"))
        Ks.store().deleteEntry(alias)
        assertTrue(nativeSetFault("probe"))
        val from = RealEnv.cbLines().size
        assertTrue(nativeStore(account, "second"))
        assertEquals(listOf("keystore create account=other strongbox=saved-blob"), createLinesOfAStore(from))
        assertEquals("no probe ran", 0, nativeTakeProbeBlob().size)
        assertNotEquals("strongbox", Ks.level(alias))
        assertArrayEquals("second".toByteArray(), Ks.open(alias, blob.readBytes()))
    }

    @Test fun whenTheTeeKeyFailsTooTheUnprovenKeyIsDeleted() {
        assertTrue(nativeSetFault("probe-tee"))
        val from = RealEnv.cbLines().size
        assertFalse("the store fails", nativeStore(account, "first"))
        assertTrue("the probe ran", nativeTakeProbeBlob().isNotEmpty())
        assertFalse("the key that failed is gone", Ks.store().containsAlias(alias))
        assertFalse("no blob was written", blob.exists())
        fun mine() = RealEnv.cbLines().drop(from).filter { it.startsWith("keystore ") && it.contains("account=other") }
        val deadline = System.nanoTime() + 10_000_000_000L
        while (mine().isEmpty() && System.nanoTime() < deadline) Thread.sleep(20)
        assertEquals("a failure line and no create line", listOf("keystore create-failed account=other"), mine())
    }

    /** Without the store lock both threads find no key, and the second `generateKey` replaces the first's. */
    @Test fun twoStoresAtOnceEndWithASecretThatLoads() {
        val pool = Executors.newFixedThreadPool(2)
        try {
            repeat(20) { round ->
                Ks.store().deleteEntry(alias)
                blob.delete()
                val start = CyclicBarrier(2)
                val stores = listOf("one-$round", "two-$round").map { v ->
                    pool.submit(Callable { start.await(10, TimeUnit.SECONDS); nativeStore(account, v) })
                }
                stores.forEach { assertTrue("round $round: the store succeeds", it.get(60, TimeUnit.SECONDS)) }
                val loaded = String(Ks.open(alias, blob.readBytes()))
                assertTrue("round $round: loaded $loaded", loaded == "one-$round" || loaded == "two-$round")
            }
        } finally {
            pool.shutdownNow()
        }
    }

    // ---- step 3: a wallet's key needs the phone unlocked -----------------------------------------------------------

    private val asked = Build.VERSION.SDK_INT >= 36

    @Test fun aWalletsNewKeyNeedsThePhoneUnlockedFromApi36Only() {
        assertTrue(nativeSetFault("as-seed"))
        val from = RealEnv.cbLines().size
        assertEquals("ok", nativeStoreAnswer(account, "first"))
        val how = (if (Ks.hasStrongBox) "made" else "unavailable") + if (asked) " unlocked-only=yes" else ""
        assertEquals(listOf("keystore create account=other strongbox=$how"), createLinesOfAStore(from))
        assertEquals("ok:first", nativeLoad(account))
    }

    @Test fun aKeyThatCannotBeMadeUnlockedOnlyIsMadeAsBefore() = fallsBack("as-seed-refused")

    @Test fun anUnlockedOnlyKeyThatFailsItsProbeIsReplacedByOneAsBefore() {
        fallsBack("as-seed-probe")
        if (!asked) return
        val sealedByTheBadKey = nativeTakeProbeBlob()
        assertTrue("the probe ran", sealedByTheBadKey.isNotEmpty())
        assertThrows("the key that failed is gone", AEADBadTagException::class.java) { Ks.open(alias, sealedByTheBadKey) }
    }

    /** The Keystore says "locked", the phone says it is not: the same key is probed again, not replaced. */
    @Test fun aKeyRefusedForAMomentOnAnUnlockedPhoneIsKept() {
        assumeTrue("no such key below API 36", asked)
        assertTrue(nativeSetFault("as-seed-late"))
        val from = RealEnv.cbLines().size
        assertEquals("ok", nativeStoreAnswer(account, "first"))
        val how = if (Ks.hasStrongBox) "made" else "unavailable"
        assertEquals(listOf("keystore create account=other strongbox=$how unlocked-only=yes"), createLinesOfAStore(from))
        val sealedWhenRefused = nativeTakeProbeBlob()
        assertTrue("a probe was refused", sealedWhenRefused.isNotEmpty())
        Ks.open(alias, sealedWhenRefused) // throws with any other key
        assertEquals("ok:first", nativeLoad(account))
    }

    @Test fun aLeftoverKeyRefusedForAMomentIsKept() {
        Ks.makeOldStyleKey(alias)
        val sealedByTheLeftover = Ks.seal(alias, "marker".toByteArray())
        assertTrue(nativeSetFault("as-seed-late"))
        val from = RealEnv.cbLines().size
        assertEquals("ok", nativeStoreAnswer(account, "first"))
        assertEquals("no key was made", emptyList<String>(), createLinesOfAStore(from))
        assertTrue("a probe was refused", nativeTakeProbeBlob().isNotEmpty())
        assertArrayEquals("the same key", "marker".toByteArray(), Ks.open(alias, sealedByTheLeftover))
    }

    @Test fun aKeyRefusedForGoodOnAnUnlockedPhoneIsMadeAsBefore() =
        // Every probe is refused, so a key in StrongBox made as before fails its own too.
        fallsBack("as-seed-locked", if (Ks.hasStrongBox) "probe-failed" else "unavailable")

    private fun fallsBack(fault: String, strongbox: String = if (Ks.hasStrongBox) "made" else "unavailable") {
        assertTrue(nativeSetFault(fault))
        val from = RealEnv.cbLines().size
        assertEquals("a wallet can always be saved", "ok", nativeStoreAnswer(account, "first"))
        val flag = if (asked) " unlocked-only=refused" else ""
        assertEquals(listOf("keystore create account=other strongbox=$strongbox$flag"), createLinesOfAStore(from))
        assertEquals("ok:first", nativeLoad(account))
    }

    @Test fun aBlobWhoseKeyIsGoneGetsAnUnlockedOnlyKeyInTheTee() {
        assertTrue(nativeStore(account, "first"))
        Ks.store().deleteEntry(alias)
        assertTrue(nativeSetFault("as-seed"))
        val from = RealEnv.cbLines().size
        assertEquals("ok", nativeStoreAnswer(account, "second"))
        assertEquals(
            listOf("keystore create account=other strongbox=saved-blob" + if (asked) " unlocked-only=yes" else ""),
            createLinesOfAStore(from),
        )
        assertEquals("ok:second", nativeLoad(account))
    }

    /**
     * The whole of step 3 on a really locked phone, with a throwaway PIN. The refusal is also the proof that the key was
     * made with the flag: Android's KeyInfo does not report it. A key made without it answers while locked, and so does
     * a wallet's key below API 36.
     */
    @Test fun aLockedPhoneIsAnsweredAsLockedAndTheSameKeyOpensAfterTheUnlock() {
        PhoneLock.requireNoneToStartWith()
        val plain = "bridge-test-plain"
        val left = "bridge-test-left"
        val fresh = "bridge-test-fresh"
        val lost = "bridge-test-lost"
        fun file(a: String) = File(blob.parentFile, "kc-${a.replace('-', '_')}.bin")
        try {
            PhoneLock.withPin {
                assertEquals("ok", nativeStoreAnswer(plain, "plain"))
                assertTrue(nativeSetFault("as-seed"))
                assertEquals("ok", nativeStoreAnswer(account, "first"))
                // A key with no blob, as a process that died before the write leaves it.
                assertEquals("ok", nativeStoreAnswer(left, "left"))
                val leftBlob = file(left).readBytes()
                assertTrue(file(left).delete())
                // A blob whose key is gone.
                assertEquals("ok", nativeStoreAnswer(lost, "lost"))
                Ks.store().deleteEntry("graffito.$lost")
                val lostBlob = file(lost).readBytes()
                val before = blob.readBytes()

                PhoneLock.lock()
                val from = RealEnv.cbLines().size
                assertEquals("a key without the flag opens while locked", "ok:plain", nativeLoad(plain))
                if (!asked) {
                    assertEquals("below API 36 nothing has changed", "ok:first", nativeLoad(account))
                    assertEquals("ok", nativeStoreAnswer(account, "second"))
                } else {
                    // Seen in one run of five: isDeviceLocked was true already and the key still opened.
                    val t0 = System.nanoTime()
                    while (nativeLoad(account) != "locked" && System.nanoTime() - t0 < 10_000_000_000L) Thread.sleep(20)
                    TestEnv.record("locked: refused ${(System.nanoTime() - t0) / 1_000_000} ms after isDeviceLocked")
                    assertEquals("locked", nativeLoad(account))
                    assertEquals("a store over it", "locked", nativeStoreAnswer(account, "second"))
                    assertEquals("a store with a key that has no blob", "locked", nativeStoreAnswer(left, "again"))
                    assertFalse("no blob was written", file(left).exists())
                    val thrown = assertThrows(InvalidKeyException::class.java) { Ks.seal(alias, ByteArray(1)) }
                    TestEnv.record("locked: ${thrown.javaClass.name} <- ${thrown.cause}")
                    assertEquals("the real exception", "locked", KeystoreFaultClassifierTest.nativeClassify(thrown))
                    assertEquals("a new key", "locked", nativeStoreAnswer(fresh, "fresh"))
                    assertFalse("the key it made is gone again", Ks.store().containsAlias("graffito.$fresh"))
                    assertFalse(file(fresh).exists())
                    assertEquals("a new key next to a blob whose own is gone", "locked", nativeStoreAnswer(lost, "again"))
                    assertFalse("the key it made is gone again", Ks.store().containsAlias("graffito.$lost"))
                    assertArrayEquals("the blob is as it was", lostBlob, file(lost).readBytes())
                    assertEquals("and still says why it does not open", "key-lost", nativeLoad(lost))
                    assertTrue("the key is there", Ks.store().containsAlias(alias))
                    // The lines come through logcat, a little late: the last one says key-lost.
                    fun mine() = RealEnv.cbLines().drop(from).filter { it.startsWith("keystore ") }
                    val end = System.nanoTime() + 10_000_000_000L
                    while (mine().none { it.contains("key-lost") } && System.nanoTime() < end) Thread.sleep(20)
                    val lines = mine()
                    assertTrue("no key was kept, and only the lost one is called lost: $lines", lines.none { it.startsWith("keystore create ") } && lines.count { it.contains("key-lost") } == 1)
                }
                PhoneLock.unlock()

                if (asked) {
                    assertArrayEquals("the blob is unchanged", before, blob.readBytes())
                    assertEquals("ok:first", nativeLoad(account))
                }
                assertArrayEquals("the same key opens the earlier blob", "first".toByteArray(), Ks.open(alias, before))
                assertArrayEquals("and the one with no blob was not replaced", "left".toByteArray(), Ks.open("graffito.$left", leftBlob))
                for (a in listOf(account, left, fresh, lost)) {
                    val from = RealEnv.cbLines().size
                    assertEquals("$a can be saved again", "ok", nativeStoreAnswer(a, "after"))
                    val made = createLinesOfAStore(from)
                    val how = when (a) {
                        fresh -> if (Ks.hasStrongBox) "made" else "unavailable"
                        lost -> "saved-blob"
                        else -> null // it has its key
                    }
                    val flag = if (asked) " unlocked-only=yes" else ""
                    assertEquals("$a", listOfNotNull(how).map { "keystore create account=other strongbox=$it$flag" }, made)
                    assertEquals("ok:after", nativeLoad(a))
                }
            }
            // The PIN is gone again: from API 36 the key outlives it, and below there is none that could go with it.
            assertEquals("ok:after", nativeLoad(account))
        } finally {
            for (a in listOf(plain, left, fresh, lost)) { Ks.store().deleteEntry("graffito.$a"); file(a).delete() }
        }
    }

    /** A test that fails while the phone is locked says why, and leaves an open emulator to the tests after it. */
    @Test fun aFailureOnALockedPhoneIsReportedAndTheLockIsGone() {
        PhoneLock.requireNoneToStartWith() // outside assertThrows: on a phone it skips the test
        val guard = InstrumentationRegistry.getInstrumentation().targetContext.getSystemService(KeyguardManager::class.java)
        repeat(3) { round ->
            val why = assertThrows(IllegalArgumentException::class.java) { PhoneLock.withPin { PhoneLock.lock(); throw IllegalArgumentException("round $round") } }
            assertEquals("round $round", why.message)
            assertTrue("${why.suppressed.toList()}", why.suppressed.isEmpty())
            assertFalse("round $round", guard.isDeviceSecure || guard.isDeviceLocked || guard.isKeyguardLocked)
        }
    }

    /**
     * A wallet saved in the moment of the unlock gets a key that needs the phone unlocked, too. The Keystore could still
     * refuse after isDeviceLocked has turned false; whether it does is measured with a key that is there already, since the
     * store waits it out by itself (`REFUSED_LIMIT` in `level.rs`). On an API 36 emulator it did not, in 6 rounds.
     */
    @Test fun aKeyMadeRightAfterTheUnlockStillNeedsThePhoneUnlocked() {
        assumeTrue("no such key below API 36", asked)
        PhoneLock.requireNoneToStartWith()
        val fresh = "bridge-test-fresh"
        val freshBlob = File(blob.parentFile, "kc-bridge_test_fresh.bin")
        val guard = InstrumentationRegistry.getInstrumentation().targetContext.getSystemService(KeyguardManager::class.java)
        val pool = Executors.newFixedThreadPool(2)
        fun awaitUnlocked(): Long {
            val end = System.nanoTime() + 60_000_000_000L
            while (guard.isDeviceLocked) check(System.nanoTime() < end) { "still locked" }
            return System.nanoTime()
        }
        fun msSince(t0: Long) = (System.nanoTime() - t0) / 1_000_000
        try {
            PhoneLock.withPin {
                assertTrue(nativeSetFault("as-seed"))
                assertEquals("ok", nativeStoreAnswer(account, "first"))
                val sealed = blob.readBytes()
                repeat(6) { round ->
                    Ks.store().deleteEntry("graffito.$fresh")
                    freshBlob.delete()
                    PhoneLock.lock()
                    val from = RealEnv.cbLines().size
                    val store = pool.submit(Callable {
                        val t0 = awaitUnlocked()
                        nativeStoreAnswer(fresh, "fresh-$round") to msSince(t0)
                    })
                    val refused = pool.submit(Callable {
                        val t0 = awaitUnlocked()
                        var times = 0
                        while (true) {
                            try {
                                Ks.open(alias, sealed)
                                break
                            } catch (e: InvalidKeyException) {
                                times++
                                if (msSince(t0) > 30_000) throw e
                                Thread.sleep(5)
                            }
                        }
                        times to msSince(t0)
                    })
                    PhoneLock.unlock()
                    val (times, lag) = refused.get(90, TimeUnit.SECONDS)
                    val (answer, took) = store.get(90, TimeUnit.SECONDS)
                    TestEnv.record("round $round: after isDeviceLocked=false the Keystore refused $times times, opened at $lag ms; the store said $answer at $took ms")
                    assertEquals("round $round", "ok", answer)
                    val how = if (Ks.hasStrongBox) "made" else "unavailable"
                    assertEquals("round $round", listOf("keystore create account=other strongbox=$how unlocked-only=yes"), createLinesOfAStore(from))
                    assertEquals("ok:fresh-$round", nativeLoad(fresh))
                }
            }
        } finally {
            pool.shutdownNow()
            Ks.store().deleteEntry("graffito.$fresh")
            freshBlob.delete()
        }
    }

    /** The array that held a secret is zeros afterwards, also when the cipher threw, and that exception still arrives. */
    @Test fun aSecretsArrayIsWipedAndAPendingExceptionSurvives() {
        val used = ByteArray(200) { 7 }
        nativeWipeBytes(used, null)
        assertArrayEquals(ByteArray(200), used)
        val failed = ByteArray(200) { 7 }
        val thrown = AEADBadTagException("test")
        assertSame(thrown, assertThrows(AEADBadTagException::class.java) { nativeWipeBytes(failed, thrown) })
        assertArrayEquals(ByteArray(200), failed)
    }

    @Test fun theHooksRefuseRealAccounts() {
        assertFalse(nativeStore("identity-key", "x"))
        assertEquals("refused", nativeStoreAnswer("identity-key", "x"))
        assertEquals("refused", nativeLoad("identity-key"))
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
