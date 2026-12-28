package com.byteapps.graffito

import android.system.Os
import android.system.OsConstants
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File
import java.io.FileDescriptor
import java.io.FileInputStream
import java.math.BigInteger
import java.security.KeyStore
import java.security.MessageDigest
import java.util.concurrent.CopyOnWriteArrayList

/**
 * Real-mode test plumbing (test hooks only). A real app writes its key to the
 * app's REAL AndroidKeyStore and `filesDir/kc-identity_key.bin` (the Slint
 * app's paths; the bridge has no in-memory keychain on Android), so these
 * tests run only in the dev test app, refuse to start over an existing key,
 * keep the notes store in a private directory of their own, and delete the
 * blob and the keystore alias afterwards.
 */
object RealEnv {
    private val ctx get() = InstrumentationRegistry.getInstrumentation().targetContext
    private const val ALIAS = "graffito.identity-key"

    val blob: File get() = File(ctx.filesDir, "kc-identity_key.bin")

    /** "My quantum key" (the shell's `pq-imported` keychain account), which a real-mode test may generate. */
    val pqBlob: File get() = File(ctx.filesDir, "kc-pq_imported.bin")
    private const val PQ_ALIAS = "graffito.pq-imported"

    /** A fresh private data directory for one test run (not `filesDir` itself, so no real notes are touched). */
    fun newDataDir(): File = File(ctx.filesDir, "w1-test-${System.nanoTime()}").also { it.mkdirs() }

    /**
     * Written by a run once it has checked that no key exists, and removed when the run
     * ends. A key is wiped only while this marker exists, i.e. only a key this run created;
     * a key with no marker (a developer's own) is never touched.
     */
    private val marker: File get() = File(ctx.filesDir, "w1-test-run.marker")

    /**
     * Refuse to run over a key this run did not create, then claim the run. A marker left by
     * a killed run is cleaned together with the blob only when the blob was written after that
     * marker and within [STALE_WINDOW_MS] of it; anything else is refused, never deleted.
     */
    fun requireNoKey() {
        // A quantum key with no identity is never a test's own leftover alone: refuse it like a key.
        if (pqBlob.exists() && !blob.exists()) {
            val stale = marker.exists() && pqBlob.lastModified() >= marker.lastModified() &&
                pqBlob.lastModified() - marker.lastModified() <= STALE_WINDOW_MS
            check(stale) { "refusing to run a real-mode test: ${pqBlob.name} already exists (not created by a test run)" }
            wipeKey()
        }
        if (blob.exists()) {
            val stale = marker.exists() && blob.lastModified() >= marker.lastModified() &&
                blob.lastModified() - marker.lastModified() <= STALE_WINDOW_MS
            check(stale) { "refusing to run a real-mode test: ${blob.name} already exists (not created by a test run)" }
            wipeKey()
        }
        marker.writeText("run")
    }

    /** True while a run owns the key slot (tests). */
    fun runOwnsKey(): Boolean = marker.exists()

    /** The run ends: nothing it created is left and the claim is released. */
    fun endRun() {
        wipeKey()
        marker.delete()
    }

    /** Remove the identity this run created: the blob and the keystore entry. No marker, no wipe. */
    fun wipeKey() {
        if (!marker.exists()) return
        blob.delete()
        pqBlob.delete()
        try {
            val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            if (ks.containsAlias(ALIAS)) ks.deleteEntry(ALIAS)
            if (ks.containsAlias(PQ_ALIAS)) ks.deleteEntry(PQ_ALIAS)
        } catch (e: Exception) {
            android.util.Log.w("GraffitoTest", "keystore wipe: ${e.javaClass.simpleName}")
        }
    }

    private const val STALE_WINDOW_MS = 2 * 60 * 60 * 1000L

    fun deleteTree(d: File) { d.deleteRecursively() }

    fun acceptTerms(dir: File) {
        File(dir, "config.json").writeText("""{"terms_accepted":true}""")
    }

    // ---- the shell's `cb:` lines: native stdout/stderr through a pipe -------------

    private val lines = CopyOnWriteArrayList<String>()
    private var saved1: FileDescriptor? = null
    private var saved2: FileDescriptor? = null
    private var reader: Thread? = null
    private var pipe: PipeInput? = null

    /** The pipe's end. [idle] says that every line written before the call has been taken out and handed on. */
    private class PipeInput(private val fd: FileDescriptor) : java.io.InputStream() {
        private val inner = FileInputStream(fd)
        @Volatile private var waiting = false

        /** The order matters: `waiting` ends before the bytes leave the pipe, so an empty pipe seen first cannot hide them. */
        fun idle() = inner.available() == 0 && waiting

        override fun available() = inner.available()
        override fun read(): Int = ByteArray(1).let { if (read(it, 0, 1) < 0) -1 else it[0].toInt() and 0xff }
        override fun read(b: ByteArray, off: Int, len: Int): Int {
            val poll = arrayOf(android.system.StructPollfd().also { it.fd = fd; it.events = OsConstants.POLLIN.toShort() })
            waiting = true
            while (true) {
                try { Os.poll(poll, -1); break } catch (e: android.system.ErrnoException) { if (e.errno != OsConstants.EINTR) throw e }
            }
            waiting = false
            return inner.read(b, off, len)
        }
    }

    /** Redirect fd 1 and 2 (where the Rust core prints `cb:` lines) into a pipe a thread drains. Idempotent. */
    @Synchronized fun startCapture() {
        if (reader != null) return
        val (r, w) = Os.pipe().let { it[0] to it[1] }
        saved1 = Os.dup(FileDescriptor.out)
        saved2 = Os.dup(FileDescriptor.err)
        Os.dup2(w, OsConstants.STDOUT_FILENO)
        Os.dup2(w, OsConstants.STDERR_FILENO)
        val input = PipeInput(r).also { pipe = it }
        reader = Thread({
            val driver = DriverText()
            input.bufferedReader().useLines { seq ->
                // Every line also goes to logcat (tag GraffitoCore): CI saves the device log when the suite fails, which
                // is the only record of what the shell said in a failed run there.
                for (l in seq) {
                    android.util.Log.i("GraffitoCore", l)
                    for (whole in driver.take(l)) if (whole.startsWith("cb: ")) lines += whole.removePrefix("cb: ")
                }
            }
        }, "cb-capture").apply { isDaemon = true; start() }
    }

    /**
     * Every line the shell wrote before this call. A thread takes them out of the pipe, so without the wait a test that
     * counts "the lines from here on" could still get lines of the step before.
     */
    fun cbLines(): List<String> {
        val deadline = System.nanoTime() + 10_000_000_000L
        while (pipe?.idle() == false && System.nanoTime() < deadline) Thread.sleep(2)
        return lines.toList()
    }

    // ---- public test material (invented keys; nothing here is a real wallet) ------

    const val ABANDON = "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon about"

    // One key per real-mode test class (public BIP-39 test vectors). The regtest node keeps its state for the
    // whole run, so two classes on one key see each other's coins: Wave 5B's note marker (330 sats) on the
    // shared address broke Wave 4's exact-balance wait in CI, where the full suite runs both.
    const val WAVE4_MNEMONIC = "legal winner thank year wave sausage worth useful legal winner thank yellow"
    const val WAVE5A_MNEMONIC = "letter advice cage absurd amount doctor acoustic avoid letter advice cage above"
    const val WAVE5B_MNEMONIC = "zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo zoo wrong"
    /** Wave 6 (key export, no node). Its notebook-1 regtest WIF is pinned in graffito-shell (`WAVE6_NB1_WIF`). */
    const val WAVE6_MNEMONIC = "scheme spot photo card baby mountain device kick cradle pact join borrow"
    /** [PayFromRealModeTest] (no node). */
    const val PAY_FROM_MNEMONIC = "ozone drill grab fiber curtain grace pudding thank cruise elder eight picnic"
    /** m/86'/1'/0'/0/1 of [WAVE6_MNEMONIC], regtest WIF; cross-checked against rust-bitcoin in graffito-shell. */
    const val WAVE6_NB1_WIF = "cPQhPePrcLHM9NvYrJj6F7S9hsSq91kq6u6CxrsNJTg5Qg8NLhWU"

    private val claimed = java.util.concurrent.ConcurrentHashMap<String, String>()

    /**
     * The key [owner] (a real-mode test class) imports, claimed for the whole run: a second class claiming the same
     * key fails here, by name, instead of later as a balance that is off by another test's coins.
     */
    fun claimKey(owner: String, mnemonic: String): String {
        val prev = claimed.putIfAbsent(mnemonic, owner)
        check(prev == null || prev == owner) { "$owner imports the key $prev already uses on this run's node: give it its own" }
        return mnemonic
    }
    private val key32 = ByteArray(32) { 0x11 }

    fun material(format: String): String = when (format) {
        "mnemonic" -> ABANDON
        "hex" -> key32.joinToString("") { "%02x".format(it) }
        // Regtest WIF: 0xEF, the 32 key bytes, 0x01 (compressed).
        "wif" -> base58check(byteArrayOf(0xEF.toByte()) + key32 + byteArrayOf(1))
        // A master tprv: version 0x04358394, depth 0, no parent, index 0, chain code 0x22.., 0x00 + key.
        "xprv" -> base58check(
            byteArrayOf(0x04, 0x35, 0x83.toByte(), 0x94.toByte(), 0, 0, 0, 0, 0, 0, 0, 0, 0) +
                ByteArray(32) { 0x22 } + byteArrayOf(0) + key32,
        )
        else -> error("unknown material format $format")
    }

    private const val B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"

    private fun base58check(payload: ByteArray): String {
        val sha = MessageDigest.getInstance("SHA-256")
        val sum = sha.digest(sha.digest(payload)).copyOf(4)
        val data = payload + sum
        var n = BigInteger(1, data)
        val sb = StringBuilder()
        val base = BigInteger.valueOf(58)
        while (n.signum() > 0) { val (q, r) = n.divideAndRemainder(base); sb.append(B58[r.toInt()]); n = q }
        for (b in data) { if (b.toInt() == 0) sb.append('1') else break }
        return sb.reverse().toString()
    }
}
