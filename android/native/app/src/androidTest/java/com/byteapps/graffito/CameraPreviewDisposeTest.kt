package com.byteapps.graffito

import android.os.SystemClock
import androidx.activity.ComponentActivity
import androidx.camera.core.CameraSelector
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.test.platform.app.InstrumentationRegistry
import com.byteapps.graffito.ui.screens.CameraPreview
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_ffi.ScanSession
import java.util.concurrent.TimeUnit

/**
 * The scanner can close before CameraX hands over its provider (a cold init takes a while). The camera must then
 * stay unbound: before the fix, `onDispose` unbound nothing (the provider was not there yet) and the listener bound
 * the camera later, with no scanner on screen.
 *
 * The race is made deterministic, not timed: the preview is composed and disposed in ONE main-thread task, and the
 * provider listener runs on the main executor, which always posts, so it can only run after the dispose. Binding is
 * observed through a test lifecycle owner that nothing else uses: CameraX registers lifecycle observers on the owner
 * it binds to (the LifecycleCamera and its repository's observer), while composing the preview adds none (asserted),
 * so an owner with no observers was never bound to. [theCameraBindsWhenThePreviewStays] is the positive control that
 * makes the zero meaningful (the same owner does get observers when the preview is left up).
 *
 * The dispose detaches the view rather than calling `disposeComposition()` alone: a ComposeView that is still
 * attached recreates its composition from the content it keeps on the next layout pass. The first emulator run did
 * exactly that: a second, live preview bound the camera (2 observers) and failed this test for the wrong reason.
 * [compositions] counts preview compositions, so a resurrected preview fails loudly as itself now.
 *
 * Both cases need a back camera and are skipped (assumption) without one, rather than passing on nothing.
 *
 * UNVERIFIED by the author of this file: written without a Gradle or emulator run; the orchestrator runs it.
 */
class CameraPreviewDisposeTest {
    @get:Rule val rule = createAndroidComposeRule<ComponentActivity>()  // bare-launch-ok: uses rule.activity for its own ComposeView, no tag or content wait to retry
    private val inst get() = InstrumentationRegistry.getInstrumentation()
    private val apps = mutableListOf<GraffitoApp>()
    private val sessions = mutableListOf<ScanSession>()
    private lateinit var owner: TestOwner
    private var view: ComposeView? = null
    /** How many times the preview was composed (read and written on the main thread). */
    private var compositions = 0

    private class TestOwner : LifecycleOwner {
        val registry = LifecycleRegistry(this)
        override val lifecycle: Lifecycle get() = registry
    }

    @Before fun setUp() {
        TestEnv.shell("pm grant ${inst.targetContext.packageName} android.permission.CAMERA")
        val provider = ProcessCameraProvider.getInstance(inst.targetContext).get(WAIT_MS, TimeUnit.MILLISECONDS)
        assumeTrue("no back camera on this device", provider.hasCamera(CameraSelector.DEFAULT_BACK_CAMERA))
        rule.runOnUiThread {
            owner = TestOwner()
            owner.registry.currentState = Lifecycle.State.RESUMED
        }
    }

    @After fun tearDown() {
        rule.runOnUiThread {
            view?.disposeComposition()
            if (::owner.isInitialized) owner.registry.currentState = Lifecycle.State.DESTROYED
        }
        sessions.forEach { it.close() }
        apps.forEach { it.close() }
    }

    private fun newSession(): ScanSession {
        val app = GraffitoApp.newFixture("scanner-psbt-progress").also { apps += it }
        return app.scanSession().also { sessions += it }
    }

    /** Composes [CameraPreview] under [owner] in this main-thread task; disposes it in the same task when [dispose]. */
    private fun composePreview(dispose: Boolean) {
        val session = newSession()
        var composed = false
        var disposedInTask = false
        var observersBefore = -1
        rule.runOnUiThread {
            val v = ComposeView(rule.activity).also { view = it }
            rule.activity.setContentView(v) // attached now, so setContent composes synchronously
            v.setContent {
                CompositionLocalProvider(LocalLifecycleOwner provides owner) {
                    DisposableEffect(Unit) { composed = true; compositions++; onDispose { disposedInTask = true } }
                    CameraPreview({ session }, onProgress = { }, onUnavailable = { })
                }
            }
            observersBefore = owner.registry.observerCount
            if (dispose) {
                // Detached: the default strategy disposes on detach, and a detached view never composes again.
                (v.parent as android.view.ViewGroup).removeView(v)
                v.disposeComposition()
            }
        }
        // Asserted off the main thread. If this fails the race was not set up (composition was deferred past the
        // dispose), and the test would prove nothing.
        assertTrue("the preview composed within that main-thread task", composed)
        assertEquals("nothing bound to the owner before the listener ran", 0, observersBefore)
        if (dispose) assertTrue("the preview was disposed within that main-thread task", disposedInTask)
    }

    /** Lets the provider future complete and its main-executor listener run. */
    private fun letTheListenerRun() {
        ProcessCameraProvider.getInstance(inst.targetContext).get(WAIT_MS, TimeUnit.MILLISECONDS)
        repeat(10) {
            inst.waitForIdleSync()
            SystemClock.sleep(100)
        }
    }

    @Test fun aPreviewDisposedBeforeTheProviderArrivesBindsNoCamera() {
        composePreview(dispose = true)
        letTheListenerRun()
        var observers = -1
        var composedTimes = -1
        rule.runOnUiThread {
            observers = owner.registry.observerCount
            composedTimes = compositions
        }
        assertEquals("the disposed preview was never composed again", 1, composedTimes)
        assertEquals("no camera bound after the scanner closed", 0, observers)
    }

    @Test fun theCameraBindsWhenThePreviewStays() {
        // Positive control for the test above: the same owner, the same waits, and the preview left up.
        composePreview(dispose = false)
        val deadline = SystemClock.uptimeMillis() + WAIT_MS
        var observers = 0
        while (SystemClock.uptimeMillis() < deadline) {
            rule.runOnUiThread { observers = owner.registry.observerCount }
            if (observers > 0) break
            SystemClock.sleep(100)
        }
        assertTrue("the camera bound to the owner while the preview is up", observers > 0)
    }
}
