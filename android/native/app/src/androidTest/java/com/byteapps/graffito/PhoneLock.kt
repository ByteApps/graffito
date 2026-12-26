package com.byteapps.graffito

import android.app.KeyguardManager
import android.os.Build
import android.os.SystemClock
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assume.assumeTrue

/** A throwaway screen lock on an emulator: sets a PIN, locks and unlocks, and always takes the PIN away again. */
object PhoneLock {
    private const val PIN = "1111"
    private val guard get() = InstrumentationRegistry.getInstrumentation().targetContext.getSystemService(KeyguardManager::class.java)

    /** Never on a phone: its lock is its owner's. An emulator that already has one is a leftover, and fails. */
    fun requireNoneToStartWith() {
        assumeTrue("changes the screen lock, so an emulator only", Build.HARDWARE == "ranchu" || Build.HARDWARE == "goldfish")
        check(!guard.isDeviceSecure) { "this emulator already has a screen lock" }
    }

    fun withPin(body: () -> Unit) {
        requireNoneToStartWith()
        val failed = runCatching {
            TestEnv.shell("locksettings set-pin $PIN")
            await("the PIN is set") { guard.isDeviceSecure }
            body()
        }.exceptionOrNull()
        val stuck = runCatching { takeAway() }.exceptionOrNull()
        // What went wrong first is the news; a lock that stays is added to it.
        if (failed != null) throw failed.apply { stuck?.let(::addSuppressed) }
        if (stuck != null) throw stuck
    }

    /**
     * Every test after this one needs an open emulator, so it asks until it is open. One dismissal is not enough: when
     * the PIN goes away while the lock screen is still coming up, that screen stays (seen in CI).
     */
    private fun takeAway() {
        fun open() = !guard.isDeviceSecure && !guard.isDeviceLocked && !guard.isKeyguardLocked
        val end = SystemClock.elapsedRealtime() + 2 * LIMIT_MS
        var tries = 0
        while (true) {
            if (guard.isDeviceSecure) TestEnv.shell("locksettings clear --old $PIN")
            // Every third time from the start: screen off, then on.
            if (tries++ % 3 == 2) { TestEnv.shell("input keyevent KEYCODE_SLEEP"); Thread.sleep(1_000) }
            TestEnv.shell("input keyevent KEYCODE_WAKEUP")
            TestEnv.shell("wm dismiss-keyguard")
            val tryEnd = SystemClock.elapsedRealtime() + 3_000
            while (!open() && SystemClock.elapsedRealtime() < tryEnd) Thread.sleep(50)
            // Still open a moment later: a lock screen on its way would show by then.
            if (open()) { Thread.sleep(500); if (open()) return }
            check(SystemClock.elapsedRealtime() < end) {
                "the emulator stays locked: secure=${guard.isDeviceSecure} locked=${guard.isDeviceLocked} keyguard=${guard.isKeyguardLocked}"
            }
        }
    }

    /** The screen goes off as with the power button. */
    fun lock() {
        TestEnv.shell("input keyevent KEYCODE_SLEEP")
        await("locked") { guard.isDeviceLocked }
    }

    fun unlock() {
        val end = SystemClock.elapsedRealtime() + LIMIT_MS
        while (guard.isDeviceLocked) {
            check(SystemClock.elapsedRealtime() < end) { "still locked" }
            TestEnv.shell("input keyevent KEYCODE_WAKEUP")
            TestEnv.shell("wm dismiss-keyguard")
            Thread.sleep(1_000) // the PIN field slides in
            TestEnv.shell("input text $PIN")
            TestEnv.shell("input keyevent KEYCODE_ENTER")
            val tryEnd = SystemClock.elapsedRealtime() + 4_000
            while (guard.isDeviceLocked && SystemClock.elapsedRealtime() < tryEnd) Thread.sleep(50)
        }
        await("the keyguard is gone") { !guard.isKeyguardLocked }
        TestEnv.touchMode()
    }

    private fun await(what: String, ok: () -> Boolean) {
        val end = SystemClock.elapsedRealtime() + LIMIT_MS
        while (!ok()) {
            check(SystemClock.elapsedRealtime() < end) { "$what: not within $LIMIT_MS ms" }
            Thread.sleep(50)
        }
    }

    private const val LIMIT_MS = 30_000L
}
