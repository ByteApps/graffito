package com.byteapps.graffito

import android.content.Intent
import android.graphics.Bitmap
import androidx.test.platform.app.InstrumentationRegistry
import java.io.File

/** Shared helpers of the instrumented UI tests. */
object TestEnv {
    private val inst get() = InstrumentationRegistry.getInstrumentation()

    fun intent(fixture: String?): Intent =
        Intent(inst.targetContext, MainActivity::class.java)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            .apply { if (fixture != null) putExtra(EXTRA_FIXTURE, fixture) }

    /** Where AGP pulls files from after the run (additionalTestOutput). */
    private fun outDir(): File? =
        InstrumentationRegistry.getArguments().getString("additionalTestOutputDir")?.let { File(it).apply { mkdirs() } }

    /** Whole display (system bars included), as a user sees it. */
    fun screenshot(name: String) {
        val dir = outDir() ?: return
        val bmp = inst.uiAutomation.takeScreenshot() ?: return
        File(dir, name).outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    fun saveBitmap(name: String, bmp: Bitmap) {
        val dir = outDir() ?: return
        File(dir, name).outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    /** The system back button as a key event, injected like a real press. */
    fun systemBack() {
        inst.sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK)
    }

    /**
     * A system "X isn't responding" dialog (the emulator's Google Play
     * services does this on a freshly wiped image) takes focus: it covers
     * the screenshots and swallows back. Suppress those dialogs for a test.
     */
    class HideErrorDialogs : org.junit.rules.ExternalResource() {
        override fun before() { shell("settings put global hide_error_dialogs 1") }
        override fun after() { shell("settings put global hide_error_dialogs 0") }
    }

    fun shell(cmd: String): String {
        val pfd = inst.uiAutomation.executeShellCommand(cmd)
        return android.os.ParcelFileDescriptor.AutoCloseInputStream(pfd).bufferedReader().use { it.readText() }
    }
}
