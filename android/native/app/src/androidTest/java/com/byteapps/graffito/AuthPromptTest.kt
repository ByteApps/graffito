package com.byteapps.graffito

import android.Manifest
import android.app.KeyguardManager
import android.content.Context
import android.content.ContextWrapper
import android.content.pm.PackageManager
import android.hardware.biometrics.BiometricPrompt
import android.os.Handler
import android.os.Looper
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import java.util.concurrent.CompletableFuture
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import java.util.concurrent.TimeoutException
import kotlin.concurrent.thread
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_shell.Route

/**
 * The REAL screen lock check, with no stub: every other test answers `authenticate` through `authenticateStub`, so a
 * manifest without USE_BIOMETRIC passed the whole suite while "Recovery phrase" did nothing on a phone.
 *
 * Works with and without a screen lock: without one (CI's emulator) the system refuses with an error, with one the
 * prompt opens and the test cancels it. A successful check needs a person and is not covered.
 */
class AuthPromptTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private var scenario: ActivityScenario<MainActivity>? = null

    companion object {
        /** Long enough for a prompt to be up before the test cancels it. */
        const val PROMPT_UP_MS = 3_000L
        val NOTICES = setOf(
            AndroidPlatformHost.AUTH_NOT_SHOWN,
            AndroidPlatformHost.AUTH_NO_SCREEN_LOCK,
            AndroidPlatformHost.AUTH_NOT_FINISHED,
            AndroidPlatformHost.AUTH_LOCKED_OUT,
            AndroidPlatformHost.AUTH_TIMED_OUT,
        )
        private val target: Context get() = InstrumentationRegistry.getInstrumentation().targetContext

        fun deviceSecure(): Boolean = target.getSystemService(KeyguardManager::class.java).isDeviceSecure
    }

    @After fun stop() { scenario?.close() }

    /** The app's own host, attached to a resumed activity, as a real start leaves it: no stub. */
    private fun liveHost(): AndroidPlatformHost {
        lateinit var host: AndroidPlatformHost
        val route = Route.SETTINGS
        val s = launchMainAwaiting(rule, TestEnv.intent("settings"), Ids.screen(route), "the auth prompt test")
        scenario = s
        s.onActivity { host = it.model.host }
        assertNull("this test must meet the real prompt", host.authenticateStub)
        return host
    }

    /** `authenticate` off the main thread, as the shell calls it. */
    private fun ask(host: AndroidPlatformHost): CompletableFuture<Boolean> =
        CompletableFuture<Boolean>().also { f -> thread(name = "auth-test") { f.complete(host.authenticate("test")) } }

    @Test fun theAppHoldsThePermissionThePromptNeeds() {
        val info = target.packageManager.getPackageInfo(target.packageName, PackageManager.GET_PERMISSIONS)
        assertTrue("the manifest requests USE_BIOMETRIC", Manifest.permission.USE_BIOMETRIC in info.requestedPermissions.orEmpty())
        assertEquals(PackageManager.PERMISSION_GRANTED, target.checkSelfPermission(Manifest.permission.USE_BIOMETRIC))
    }

    @Test fun theRealPromptOpensOrSaysThereIsNoScreenLock() {
        val host = liveHost()
        if (deviceSecure()) {
            val answer = ask(host)
            val early = try { answer.get(PROMPT_UP_MS, TimeUnit.MILLISECONDS) } catch (e: TimeoutException) { null }
            host.cancelPending()
            assertNull("the prompt closed at once, so it was never shown", early)
            assertFalse(answer.get(WAIT_MS, TimeUnit.MILLISECONDS))
        } else {
            lateinit var answer: CompletableFuture<Boolean>
            // The other notice means the call threw (a missing permission does) or failed some other way.
            assertEquals(AndroidPlatformHost.AUTH_NO_SCREEN_LOCK, TestEnv.toastAfter(NOTICES) { answer = ask(host) })
            assertFalse(answer.get(WAIT_MS, TimeUnit.MILLISECONDS))
        }
    }

    /** Which prompt errors speak and what they say; only a cancel by the user or by us, or a cancel or time limit after leaving the app, is quiet. */
    @Test fun eachPromptErrorHasTheRightNotice() {
        fun notice(code: Int, own: Boolean = false, foreground: Boolean = true, secure: Boolean = true) =
            AndroidPlatformHost.authNotice(code, own, foreground, secure)

        val cancelled = BiometricPrompt.BIOMETRIC_ERROR_CANCELED
        assertNull("our own cancel", notice(cancelled, own = true))
        assertNull("the app left the screen", notice(cancelled, foreground = false))
        assertEquals("the system cancelled it", AndroidPlatformHost.AUTH_NOT_FINISHED, notice(cancelled))
        assertEquals(AndroidPlatformHost.AUTH_NO_SCREEN_LOCK, notice(cancelled, secure = false))
        for (own in listOf(false, true)) for (foreground in listOf(false, true)) {
            assertNull("the user cancelled", notice(BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED, own, foreground))
        }
        assertEquals("the system's time limit", AndroidPlatformHost.AUTH_TIMED_OUT, notice(BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT))
        assertNull("timed out away from the app", notice(BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT, foreground = false))
        assertNull("our own time limit has spoken already", notice(BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT, own = true))
        assertEquals(AndroidPlatformHost.AUTH_LOCKED_OUT, notice(BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT))
        assertEquals(AndroidPlatformHost.AUTH_LOCKED_OUT, notice(BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT))
        assertEquals(AndroidPlatformHost.AUTH_NO_SCREEN_LOCK, notice(BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL, secure = false))
        assertEquals(AndroidPlatformHost.AUTH_NO_SCREEN_LOCK, notice(BiometricPrompt.BIOMETRIC_ERROR_NO_BIOMETRICS, secure = false))
        // Can end a prompt that was up: must not say it could not open.
        assertEquals(AndroidPlatformHost.AUTH_NOT_FINISHED, notice(BiometricPrompt.BIOMETRIC_ERROR_UNABLE_TO_PROCESS))
    }

    /**
     * Our own time limit: a check nobody answers is denied and says so. The main thread is held until the limit has
     * passed, so no prompt (or prompt error) can answer first, with or without a screen lock.
     */
    @Test fun aCheckNobodyAnswersIsDeniedAndSaysSo() {
        val host = shortLimitHost(attached = true)
        assertEquals(AndroidPlatformHost.AUTH_TIMED_OUT, noticeOfAnUnansweredCheck(host, WAIT_MS))
    }

    /** The same check with no resumed activity of its own is denied without a word. The app is visible, so a toast would show. */
    @Test fun aCheckNobodyAnswersAwayFromTheAppIsDeniedQuietly() {
        val host = shortLimitHost(attached = false)
        assertThrows(TimeoutException::class.java) { noticeOfAnUnansweredCheck(host, PROMPT_UP_MS) }
    }

    /** [AndroidPlatformHost.checking] while a check waits for its answer, here for the time limit of a held main thread, so no prompt opens. */
    @Test fun aCheckIsReportedWhileItWaitsAndNotAfter() {
        val host = AndroidPlatformHost(target, authTimeoutMs = 2_000)
        assertFalse("nothing asked yet", host.checking.value)
        val release = CountDownLatch(1)
        Handler(Looper.getMainLooper()).post { release.await(WAIT_MS, TimeUnit.MILLISECONDS) }
        try {
            val answer = ask(host)
            val end = System.currentTimeMillis() + 1_500
            while (!host.checking.value && System.currentTimeMillis() < end) Thread.sleep(10)
            assertTrue("a check is up", host.checking.value)
            assertFalse(answer.get(WAIT_MS, TimeUnit.MILLISECONDS))
            assertFalse("and over", host.checking.value)
        } finally {
            release.countDown()
        }
    }

    /** The outcome rules behind the prompt, without one: a real success needs a person. */
    @Test fun nothingAfterTheLimitGrantsAndOnlyOneAnswerSpeaks() {
        fun check() = AndroidPlatformHost.AuthCheck()
        check().run { assertFalse("no answer yet", granted()); succeed(); assertTrue(await(0)); assertTrue("a success in time", granted()) }
        check().run {
            assertFalse("the limit passes", await(1))
            assertTrue("the limit speaks", expire())
            succeed()
            assertFalse("a success after the limit", granted())
            assertFalse("an error after the limit is quiet", end())
        }
        check().run {
            assertFalse(await(1))
            succeed()
            assertTrue("the limit still speaks", expire())
            assertFalse("a success between the limit and the cancel", granted())
        }
        check().run {
            assertFalse(await(1))
            assertTrue("an error between the limit and the cancel speaks", end())
            assertFalse("then the limit is quiet", expire())
            succeed()
            assertFalse("a success after an error", granted())
        }
    }

    /** A host with a 300 ms limit next to the visible app, [attached] to its resumed activity or to none. */
    private fun shortLimitHost(attached: Boolean): AndroidPlatformHost {
        liveHost() // a visible app: the system drops toasts from the background
        val host = AndroidPlatformHost(target, authTimeoutMs = 300)
        if (attached) scenario!!.onActivity { host.attach(it, {}, {}) }
        return host
    }

    /** Holds the main thread past [host]'s limit, requires a denial, then returns the notice; throws when none comes in [noticeMs]. */
    private fun noticeOfAnUnansweredCheck(host: AndroidPlatformHost, noticeMs: Long): String {
        val held = CountDownLatch(1)
        val release = CountDownLatch(1)
        Handler(Looper.getMainLooper()).post { held.countDown(); release.await(WAIT_MS, TimeUnit.MILLISECONDS) }
        lateinit var answer: CompletableFuture<Boolean>
        try {
            assertTrue("the main thread is held", held.await(WAIT_MS, TimeUnit.MILLISECONDS))
            answer = ask(host)
            assertFalse("no answer is a denial", answer.get(WAIT_MS / 2, TimeUnit.MILLISECONDS))
            return TestEnv.toastAfter(NOTICES, noticeMs) { release.countDown() }
        } finally { release.countDown() }
    }

    /** A prompt call that throws, as a missing permission makes it: not authenticated, and the user is told. */
    @Test fun aPromptThatThrowsIsNotAuthenticatedAndSaysSo() {
        liveHost() // a visible app: the system drops toasts from the background
        var thrown = 0
        val refusing = object : ContextWrapper(target) {
            override fun getApplicationContext(): Context = this
            // Only the framework's prompt gets the exception; the toast asks for the package name too.
            override fun getPackageName(): String {
                if (Throwable().stackTrace.any { it.className.startsWith("android.hardware.biometrics.") }) {
                    thrown++
                    throw SecurityException("test")
                }
                return super.getPackageName()
            }
        }
        lateinit var answer: CompletableFuture<Boolean>
        val toast = TestEnv.toastAfter(NOTICES) { answer = ask(AndroidPlatformHost(refusing)) }
        assertFalse(answer.get(WAIT_MS, TimeUnit.MILLISECONDS))
        assertTrue("the prompt call must have thrown", thrown > 0)
        assertEquals(AndroidPlatformHost.AUTH_NOT_SHOWN, toast)
    }
}
